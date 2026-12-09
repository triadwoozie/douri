//! Compatibility for LADSPA inserts saved with port settings in their project documents.
//! Discovery and playback of new inserts use the common hosted plug-in rack. The old
//! `--scan-ladspa` worker is retained for detailed control metadata on legacy inserts.

use crate::hosted_plugins::{self, Format};
use prowave_engine::BlockEffect;
pub use prowave_ladspa::ControlInfo;
use prowave_ladspa::{Library, PortKind};
use std::collections::{BTreeMap, HashMap};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// The most control inputs shown for a plug-in: the engine's effect parameters.
pub const MAX_CONTROLS: usize = prowave_engine::MAX_FX_PARAMS;
/// A library that fails this many scans is left alone.
pub const MAX_FAILURES: u32 = 3;
/// How long a child process may take to read one library.
pub const SCAN_TIMEOUT: Duration = Duration::from_secs(15);
/// The most output taken from a scanning child.
const MAX_OUTPUT: u64 = 8 * 1024 * 1024;

/// A plug-in the project uses: a number into this module's table. It is `Copy`, so a channel
/// strip's insert stays a plain value; [`lookup`] gives the plug-in back.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct PluginId(u32);

/// Which plug-in an insert uses, as the project file keeps it.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct PluginRef {
    /// The library file when the project was saved.
    pub library: PathBuf,
    pub label: String,
    pub unique_id: u64,
    /// For display when the plug-in is missing.
    pub name: String,
}

/// One plug-in in a track's slot.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PluginSlot {
    pub id: String,
    pub name: String,
    pub state: Option<Vec<u8>>,
    pub bypass: bool,
    pub uid: u64,
}

impl PluginSlot {
    pub fn new(id: impl Into<String>, name: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            name: name.into(),
            state: None,
            bypass: false,
            uid: new_uid(),
        }
    }
}

static UID_GEN: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub fn new_uid() -> u64 {
    UID_GEN.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
}

/// Settings bytes as a project stores them (hex), and back.
pub fn encode_state(state: &Option<Vec<u8>>) -> String {
    use std::fmt::Write;
    state
        .as_ref()
        .map(|bytes| {
            bytes.iter().fold(String::new(), |mut out, b| {
                let _ = write!(out, "{b:02x}");
                out
            })
        })
        .unwrap_or_default()
}

pub fn decode_state(text: &str) -> Option<Vec<u8>> {
    if !text.is_ascii() || !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len() / 2)
        .map(|i| u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok())
        .collect()
}

pub fn format_label(id: &str) -> &'static str {
    if id.starts_with("vst3:") {
        "VST3"
    } else if id.starts_with("au:") || id.starts_with("aufx:") || id.starts_with("aumu:") {
        "AU"
    } else {
        ""
    }
}

#[derive(Default)]
pub struct PluginHost {}

impl PluginHost {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn open_effects_offline(
        &mut self,
        _p: &crate::model::Project,
        _track: usize,
        _rate: u32,
        _block: usize,
        _failed: &mut Vec<String>,
    ) -> Vec<Box<dyn prowave_engine::BlockProcessor>> {
        Vec::new()
    }

    pub fn states_into(&self, _copy: &mut crate::model::Project) {}

    pub fn save_states(&mut self, _p: &mut crate::model::Project) {}
}

/// Everything the app needs to know about one LADSPA plug-in.
#[derive(Clone, Debug, PartialEq)]
pub struct PluginInfo {
    pub library: PathBuf,
    /// The plug-in's number in its library.
    pub index: usize,
    pub unique_id: u64,
    pub label: String,
    pub name: String,
    pub maker: String,
    pub audio_in: usize,
    pub audio_out: usize,
    /// The control inputs, in port order, at most [`MAX_CONTROLS`].
    pub controls: Vec<ControlInfo>,
    /// The control output that reports latency in samples, if the plug-in has one.
    pub latency_port: Option<usize>,
}

impl PluginInfo {
    /// The reference saved in a project.
    #[cfg(test)]
    pub fn plugin_ref(&self) -> PluginRef {
        PluginRef {
            library: self.library.clone(),
            label: self.label.clone(),
            unique_id: self.unique_id,
            name: self.name.clone(),
        }
    }

    /// The default value of every control as a position 0 to 1: what a new insert starts with.
    #[cfg(test)]
    pub fn default_norms(&self) -> Vec<f32> {
        self.controls.iter().map(|c| c.to_norm(c.default)).collect()
    }
}

/// What a library has, as [`PluginInfo`]s.
fn infos_of(library: &Library, path: &Path) -> Vec<PluginInfo> {
    library
        .plugins()
        .iter()
        .enumerate()
        .map(|(index, p)| {
            let mut controls = Vec::new();
            let mut latency_port = None;
            let (mut audio_in, mut audio_out) = (0, 0);
            for port in &p.ports {
                match port.kind {
                    PortKind::AudioInput => audio_in += 1,
                    PortKind::AudioOutput => audio_out += 1,
                    PortKind::ControlInput if controls.len() < MAX_CONTROLS => {
                        controls.push(ControlInfo {
                            name: port.name.clone(),
                            port: port.index,
                            min: port.min,
                            max: port.max,
                            default: port.default,
                            toggled: port.toggled,
                            integer: port.integer,
                            log: port.logarithmic,
                        });
                    }
                    PortKind::ControlOutput
                        if port.name.to_ascii_lowercase().contains("latency") =>
                    {
                        latency_port = Some(port.index);
                    }
                    _ => {}
                }
            }
            PluginInfo {
                library: path.to_path_buf(),
                index,
                unique_id: p.unique_id,
                label: p.label.clone(),
                name: p.name.clone(),
                maker: p.maker.clone(),
                audio_in,
                audio_out,
                controls,
                latency_port,
            }
        })
        .collect()
}

// ---------------------------------------------------------------------------------------------
// Where plug-ins are.

/// The file `plugin` lives in now: the saved path if it exists, else the same file name in one
/// of the search folders.
pub fn resolve_library(plugin: &PluginRef) -> Option<PathBuf> {
    if plugin.library.is_file() {
        return Some(plugin.library.clone());
    }
    if plugin.unique_id != 0 {
        let id = prowave_plugin_host::ladspa_id(plugin.unique_id, &plugin.label);
        if let Some(found) = hosted_plugins::find(Format::Ladspa, &id).filter(|p| p.path.is_file())
        {
            return Some(found.path);
        }
    }
    let name = plugin.library.file_name()?;
    prowave_ladspa::search_paths()
        .into_iter()
        .chain(hosted_plugins::custom_paths())
        .map(|dir| dir.join(name))
        .find(|p| p.is_file())
}

// ---------------------------------------------------------------------------------------------
// The text a scanning child prints.

fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            '\t' => out.push_str("\\t"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            c => out.push(c),
        }
    }
    out
}

fn unescape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut chars = s.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('t') => out.push('\t'),
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some(other) => out.push(other),
            None => out.push('\\'),
        }
    }
    out
}

const HEADER: &str = "PW-LADSPA 1";
const FOOTER: &str = "PW-END";

/// `infos` as lines of text (a `P` line for a plug-in, a `C` line for each control).
pub fn encode_infos(infos: &[PluginInfo]) -> String {
    let mut out = format!("{HEADER}\n");
    for i in infos {
        out.push_str(&format!(
            "P\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\n",
            escape(&i.library.to_string_lossy()),
            i.index,
            i.unique_id,
            escape(&i.label),
            escape(&i.name),
            escape(&i.maker),
            i.audio_in,
            i.audio_out,
            i.latency_port.map_or(-1i64, |p| p as i64),
            0,
        ));
        for c in &i.controls {
            let flags: String = [(c.toggled, 't'), (c.integer, 'i'), (c.log, 'l')]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, ch)| *ch)
                .collect();
            out.push_str(&format!(
                "C\t{}\t{}\t{}\t{}\t{}\t{}\n",
                escape(&c.name),
                c.port,
                c.min,
                c.max,
                c.default,
                if flags.is_empty() { "-".into() } else { flags },
            ));
        }
    }
    out.push_str(FOOTER);
    out.push('\n');
    out
}

/// What [`encode_infos`] wrote. Lines before the header are ignored (a plug-in may print while
/// it loads); a missing footer means the writer died and is an error.
pub fn decode_infos(text: &str) -> Result<Vec<PluginInfo>, String> {
    let bad = |what: &str| format!("unreadable scan output: {what}");
    let mut lines = text.lines().skip_while(|l| *l != HEADER);
    if lines.next().is_none() {
        return Err(bad("no header"));
    }
    let float = |s: &str| s.parse::<f32>().map_err(|_| bad("a number"));
    let int = |s: &str| s.parse::<i64>().map_err(|_| bad("a number"));
    let mut out: Vec<PluginInfo> = Vec::new();
    let mut finished = false;
    for line in lines {
        if line == FOOTER {
            finished = true;
            break;
        }
        let f: Vec<&str> = line.split('\t').collect();
        match f.first().copied() {
            Some("P") if f.len() == 11 => out.push(PluginInfo {
                library: PathBuf::from(unescape(f[1])),
                index: int(f[2])?.max(0) as usize,
                unique_id: int(f[3])?.max(0) as u64,
                label: unescape(f[4]),
                name: unescape(f[5]),
                maker: unescape(f[6]),
                audio_in: int(f[7])?.max(0) as usize,
                audio_out: int(f[8])?.max(0) as usize,
                latency_port: usize::try_from(int(f[9])?).ok(),
                controls: Vec::new(),
            }),
            Some("C") if f.len() == 7 => {
                let plugin = out
                    .last_mut()
                    .ok_or_else(|| bad("a control with no plug-in"))?;
                plugin.controls.push(ControlInfo {
                    name: unescape(f[1]),
                    port: int(f[2])?.max(0) as usize,
                    min: float(f[3])?,
                    max: float(f[4])?,
                    default: float(f[5])?,
                    toggled: f[6].contains('t'),
                    integer: f[6].contains('i'),
                    log: f[6].contains('l'),
                });
            }
            // Anything else is noise printed by a plug-in.
            _ => {}
        }
    }
    if finished {
        Ok(out)
    } else {
        Err(bad("it stops early"))
    }
}

/// The child side of an isolated scan: `prowave --scan-ladspa <file>` prints what is in the
/// library. Returns the process exit code.
pub fn scan_main(path: &Path) -> i32 {
    match Library::load(path) {
        Ok(library) => {
            print!("{}", encode_infos(&infos_of(&library, path)));
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// Reads the library at `path` in a child process (`exe --scan-ladspa <path>`) with a time
/// limit. A crash, a hang or a library that cannot be read is an error.
pub fn scan_library_isolated(
    exe: &Path,
    path: &Path,
    timeout: Duration,
) -> Result<Vec<PluginInfo>, String> {
    let mut child = Command::new(exe)
        .arg("--scan-ladspa")
        .arg(path)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("cannot start {}: {e}", exe.display()))?;
    let Some(stdout) = child.stdout.take() else {
        return Err("no output pipe".into());
    };
    // Read on another thread so a chatty plug-in cannot fill the pipe and stall the child.
    let reader = std::thread::spawn(move || {
        let mut bytes = Vec::new();
        let _ = stdout.take(MAX_OUTPUT).read_to_end(&mut bytes);
        String::from_utf8_lossy(&bytes).into_owned()
    });
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() > timeout => {
                let _ = child.kill();
                let _ = child.wait();
                // Not joined: a grandchild the plug-in started may still hold the pipe open,
                // and the reader ends by itself when the pipe closes.
                drop(reader);
                return Err(format!(
                    "{} did not answer in {} s",
                    path.display(),
                    timeout.as_secs()
                ));
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(5)),
            Err(e) => return Err(e.to_string()),
        }
    };
    let text = reader.join().unwrap_or_default();
    if !status.success() {
        return Err(format!("{} stopped the scan ({status})", path.display()));
    }
    decode_infos(&text)
}

// ---------------------------------------------------------------------------------------------
// Quarantine.

/// The libraries that failed to scan, with how many times: stored in `quarantine.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Quarantine {
    failures: BTreeMap<String, u32>,
}

impl Quarantine {
    /// Reads the list from `file` (a missing or damaged file: an empty list).
    pub fn load(file: &Path) -> Self {
        let failures = std::fs::read(file)
            .ok()
            .and_then(|b| serde_json::from_slice::<BTreeMap<String, u32>>(&b).ok())
            .unwrap_or_default();
        Self { failures }
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        if let Some(dir) = file.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let json = serde_json::to_vec_pretty(&self.failures).map_err(std::io::Error::other)?;
        std::fs::write(file, json)
    }

    fn key(library: &Path) -> String {
        library.to_string_lossy().into_owned()
    }

    /// Counts one more failed scan of `library`.
    pub fn record_failure(&mut self, library: &Path) {
        let n = self.failures.entry(Self::key(library)).or_insert(0);
        *n = n.saturating_add(1);
    }

    /// A scan worked: the library's failures are forgotten.
    pub fn record_success(&mut self, library: &Path) {
        self.failures.remove(&Self::key(library));
    }

    /// Whether `library` has failed [`MAX_FAILURES`] times and is no longer tried.
    pub fn is_blocked(&self, library: &Path) -> bool {
        self.failures
            .get(&Self::key(library))
            .is_some_and(|n| *n >= MAX_FAILURES)
    }

    /// The blocked libraries.
    pub fn blocked(&self) -> Vec<PathBuf> {
        self.failures
            .iter()
            .filter(|(_, n)| **n >= MAX_FAILURES)
            .map(|(p, _)| PathBuf::from(p))
            .collect()
    }

    /// Lets the user try `library` again.
    pub fn release(&mut self, library: &Path) {
        self.failures.remove(&Self::key(library));
    }
}

/// What the scan found so far.
#[cfg(test)]
#[derive(Clone, Debug, Default)]
pub struct Catalog {
    pub plugins: Vec<PluginInfo>,
    pub scanned: bool,
    pub scanning: bool,
}

// ---------------------------------------------------------------------------------------------
// The registry: the project's plug-ins, the catalogue, and what was learnt about each.

#[derive(Default)]
struct State {
    table: Vec<PluginRef>,
    #[cfg(test)]
    catalog: Catalog,
    /// The description of each plug-in a project uses, once asked for (`None`: unreadable).
    described: HashMap<u32, Option<PluginInfo>>,
    /// The delay each effect reported when it started, in samples.
    latency: HashMap<u32, usize>,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    let m = STATE.get_or_init(|| Mutex::new(State::default()));
    // A panic while the lock was held leaves plain data behind: carry on with it.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// The id for `plugin` (the same one every time for the same plug-in).
pub fn intern(plugin: &PluginRef) -> PluginId {
    let mut s = state();
    if let Some(i) = s
        .table
        .iter()
        .position(|r| r.label == plugin.label && r.library == plugin.library)
    {
        return PluginId(i as u32);
    }
    s.table.push(plugin.clone());
    PluginId((s.table.len() - 1) as u32)
}

/// The plug-in `id` stands for.
pub fn lookup(id: PluginId) -> Option<PluginRef> {
    state().table.get(id.0 as usize).cloned()
}

/// The name to show for `id` (its saved name when the plug-in cannot be found).
pub fn name(id: PluginId) -> String {
    if let Some(info) = info(id) {
        return info.name;
    }
    lookup(id).map_or_else(|| "Plug-in".to_string(), |r| r.name)
}

/// Supplies LADSPA control metadata to a test without running the app's scanner.
#[cfg(test)]
pub fn set_catalog(catalog: Catalog) {
    let mut s = state();
    s.catalog = catalog;
    s.described.clear();
}

#[cfg(not(test))]
pub(crate) fn quarantine_file() -> Option<PathBuf> {
    crate::recent_files::config_dir().map(|dir| dir.join("quarantine.json"))
}

// ---------------------------------------------------------------- hidden plug-ins
//
// Plug-ins left out of every menu and list that offers them: the ids in the settings file
// `plugin-hidden` (one per line; built-in instruments/effects, Audio Units, CLAP, VST3),
// and Apple's Audio Units (maker code `appl`) unless `plugin-hide-apple` holds `0`.
// A project that already uses a hidden plug-in still opens and plays it. The files are read
// again at most once a second, so a change another program makes shows the next time a menu
// opens.

/// What is hidden: the listed ids, and whether Apple's Audio Units are.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hidden {
    pub ids: Vec<String>,
    pub show_apple: bool,
}

impl Hidden {
    /// Whether the plug-in `id` (made by `maker`) is left out of menus and lists.
    pub fn hides(&self, id: &str, maker: &str) -> bool {
        (!self.show_apple && is_apple(id, maker)) || self.ids.iter().any(|h| h == id)
    }

    /// Reads the two settings texts (`None`: the file is not there).
    pub fn parse(hidden: Option<&str>, hide_apple: Option<&str>) -> Self {
        Self {
            ids: hidden
                .unwrap_or("")
                .lines()
                .map(str::trim)
                .filter(|l| !l.is_empty())
                .map(String::from)
                .collect(),
            show_apple: hide_apple.is_some_and(|t| t.trim() == "0"),
        }
    }
}

/// The id `plugin-hidden` and `plugin-ratings.json` give built-in effect `kind` ("builtin:Space D").
pub fn builtin_fx_id(kind: prowave_engine::FxKind) -> String {
    format!("builtin:{}", kind.name())
}

/// One of the Audio Units macOS comes with (manufacturer code `appl`, or maker "Apple").
pub fn is_apple(id: &str, maker: &str) -> bool {
    let is_au = id.starts_with("au:") || id.starts_with("aufx:") || id.starts_with("aumu:");
    (is_au && id.rsplit(':').next() == Some("appl")) || maker == "Apple"
}

fn setting_path(name: &str) -> Option<PathBuf> {
    crate::recent_files::config_dir().map(|d| d.join(name))
}

static HIDDEN: Mutex<Option<(Instant, Hidden)>> = Mutex::new(None);

/// What is hidden now (the settings files, read again at most once a second).
pub fn hidden() -> Hidden {
    let Ok(mut h) = HIDDEN.lock() else {
        return Hidden::default();
    };
    if let Some((at, now)) = h.as_ref() {
        if cfg!(test) || at.elapsed() < Duration::from_secs(1) {
            return now.clone();
        }
    }
    let read = |name| setting_path(name).and_then(|f| std::fs::read_to_string(f).ok());
    let now = if cfg!(test) {
        Hidden::default()
    } else {
        Hidden::parse(
            read("plugin-hidden").as_deref(),
            read("plugin-hide-apple").as_deref(),
        )
    };
    *h = Some((Instant::now(), now.clone()));
    now
}

/// Shows (`true`) or hides Apple's Audio Units in the menus.
#[allow(dead_code)]
pub fn set_show_apple(on: bool) {
    if let Ok(mut h) = HIDDEN.lock() {
        if let Some((_, now)) = h.as_mut() {
            now.show_apple = on;
        }
    }
    if cfg!(test) {
        return;
    }
    if let Some(f) = setting_path("plugin-hide-apple") {
        if let Some(dir) = f.parent() {
            let _ = std::fs::create_dir_all(dir)
                .and_then(|_| std::fs::write(f, if on { "0" } else { "1" }));
        }
    }
}

#[cfg(not(test))]
pub(crate) fn invalidate_descriptions() {
    state().described.clear();
}

/// What is known about plug-in `id`: from the catalogue, else read from its library (in a child
/// process) the first time it is asked for.
pub fn info(id: PluginId) -> Option<PluginInfo> {
    let reference = lookup(id)?;
    {
        let s = state();
        #[cfg(test)]
        if s.catalog.scanned && !s.catalog.scanning {
            if let Some(i) = s
                .catalog
                .plugins
                .iter()
                .find(|i| i.label == reference.label && i.library == reference.library)
            {
                return Some(i.clone());
            }
        }
        if let Some(known) = s.described.get(&id.0) {
            return known.clone();
        }
    }
    // Not in the catalogue (a project from another machine, a library outside the search
    // folders): read it once, in a child process.
    let described = resolve_library(&reference).and_then(|path| {
        let exe = std::env::current_exe().ok()?;
        scan_library_isolated(&exe, &path, SCAN_TIMEOUT)
            .ok()?
            .into_iter()
            .find(|i| {
                i.label == reference.label
                    && (reference.unique_id == 0 || i.unique_id == reference.unique_id)
            })
    });
    state().described.insert(id.0, described.clone());
    described
}

/// The settings a new effect starts with: each control's default, as a position 0 to 1.
#[cfg(test)]
pub fn default_params(id: PluginId) -> [f32; prowave_engine::MAX_FX_PARAMS] {
    let mut params = prowave_engine::FxKind::Plugin.defaults();
    if let Some(info) = info(id) {
        for (slot, norm) in params.iter_mut().zip(info.default_norms()) {
            *slot = norm;
        }
    }
    params
}

/// The delay the effect reported when it started, in samples (0 before it started).
pub fn reported_latency(id: PluginId) -> usize {
    state().latency.get(&id.0).copied().unwrap_or(0)
}

/// The plug-in reference saved in a project file.
pub fn to_doc(id: PluginId) -> Option<prowave_project::PluginDoc> {
    let r = lookup(id)?;
    Some(prowave_project::PluginDoc {
        format: "LADSPA".to_string(),
        library: r.library.to_string_lossy().into_owned(),
        label: r.label,
        unique_id: r.unique_id,
        name: r.name,
        ..Default::default()
    })
}

/// The plug-in a project file names (nothing for a format or label that makes no sense).
pub fn from_doc(doc: &prowave_project::PluginDoc) -> Option<PluginId> {
    if !doc.format.eq_ignore_ascii_case("ladspa")
        || doc.label.trim().is_empty()
        || doc.library.trim().is_empty()
    {
        return None;
    }
    Some(intern(&PluginRef {
        library: PathBuf::from(&doc.library),
        label: doc.label.clone(),
        unique_id: doc.unique_id,
        name: doc.name.chars().take(128).collect(),
    }))
}

// ---------------------------------------------------------------------------------------------
// Running a plug-in as an Audio FX effect.

/// Starts a legacy insert in the same isolated host as a newly inserted plug-in. Its port
/// order and the normalized settings stored in the channel strip continue to drive it.
pub fn load_effect(id: PluginId, sample_rate: f32) -> Result<Box<dyn BlockEffect>, String> {
    state().latency.remove(&id.0);
    let reference = lookup(id).ok_or("unknown plug-in")?;
    let path = resolve_library(&reference)
        .ok_or_else(|| format!("{} was not found", reference.library.display()))?;
    let info = hosted_plugins::PluginInfo {
        format: Format::Ladspa,
        id: prowave_plugin_host::ladspa_id(reference.unique_id, &reference.label),
        name: reference.name,
        vendor: String::new(),
        path,
        category: hosted_plugins::PluginCategory::Effect,
    };
    let instance = hosted_plugins::load(&info, sample_rate).map_err(|e| e.to_string())?;
    state().latency.insert(id.0, instance.latency_samples());
    Ok(Box::new(hosted_plugins::Hosted(instance.processor(), true)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use prowave_engine::PLUGIN_BLOCK;

    fn control(min: f32, max: f32, default: f32) -> ControlInfo {
        ControlInfo {
            name: "c".into(),
            port: 0,
            min,
            max,
            default,
            toggled: false,
            integer: false,
            log: false,
        }
    }

    fn sample_info(label: &str, audio_in: usize, audio_out: usize) -> PluginInfo {
        PluginInfo {
            library: PathBuf::from(format!("/plugins/{label}.so")),
            index: 0,
            unique_id: 7,
            label: label.into(),
            name: format!("Name of {label}"),
            maker: "maker".into(),
            audio_in,
            audio_out,
            controls: vec![control(0.0, 4.0, 1.0)],
            latency_port: None,
        }
    }

    #[test]
    fn positions_map_to_values_and_back_and_odd_values_are_put_into_range() {
        let c = control(-12.0, 12.0, 0.0);
        assert_eq!(c.at_norm(0.0), -12.0);
        assert_eq!(c.at_norm(1.0), 12.0);
        assert_eq!(c.at_norm(0.5), 0.0);
        assert!((c.to_norm(6.0) - 0.75).abs() < 1e-6);
        assert_eq!(c.at_norm(7.0), 12.0);
        assert_eq!(c.at_norm(f32::NAN), -12.0);
        assert_eq!(c.clamp(f32::INFINITY), -12.0);
        // A broken range is 0 to 1.
        assert_eq!(control(5.0, 1.0, 0.0).range(), (0.0, 1.0));
        assert_eq!(control(f32::NAN, 1.0, 0.0).range(), (0.0, 1.0));
        let mut log = control(20.0, 20_000.0, 1000.0);
        log.log = true;
        assert!((log.at_norm(0.5) - 632.45).abs() < 0.5);
        let mut int = control(0.0, 4.0, 0.0);
        int.integer = true;
        assert_eq!(int.at_norm(0.4), 2.0);
        assert_eq!(int.text(2.0), "2");
        let mut toggle = control(0.0, 0.0, 0.0);
        toggle.toggled = true;
        assert_eq!(toggle.at_norm(0.49), 0.0);
        assert_eq!(toggle.at_norm(0.5), 1.0);
        assert_eq!(toggle.text(1.0), "On");
    }

    #[test]
    fn a_new_effect_starts_at_the_plugins_defaults() {
        let info = sample_info("pw_unit_defaults", 1, 1);
        assert_eq!(info.default_norms(), vec![0.25]);
        let id = intern(&info.plugin_ref());
        set_catalog(Catalog {
            plugins: vec![info],
            scanned: true,
            ..Catalog::default()
        });
        assert_eq!(default_params(id)[0], 0.25);
        assert_eq!(name(id), "Name of pw_unit_defaults");
    }

    #[test]
    fn the_same_plugin_gets_the_same_id_and_a_project_document_round_trips_it() {
        let r = sample_info("pw_unit_doc", 1, 1).plugin_ref();
        let id = intern(&r);
        assert_eq!(intern(&r), id);
        assert_eq!(lookup(id), Some(r));
        let doc = to_doc(id).expect("doc");
        assert_eq!(doc.format, "LADSPA");
        assert_eq!(from_doc(&doc), Some(id));
        let mut bad = doc.clone();
        bad.format = "vst3".into();
        assert_eq!(from_doc(&bad), None);
        bad = doc.clone();
        bad.label = " ".into();
        assert_eq!(from_doc(&bad), None);
        bad = doc;
        bad.library.clear();
        assert_eq!(from_doc(&bad), None);
    }

    #[test]
    fn an_unknown_plugin_has_no_description_keeps_its_name_and_will_not_load() {
        let id = intern(&PluginRef {
            library: PathBuf::from("/nowhere/at/all.so"),
            label: "gone".into(),
            unique_id: 1,
            name: "Saved Name".into(),
        });
        assert!(info(id).is_none());
        assert_eq!(name(id), "Saved Name");
        assert_eq!(
            default_params(id),
            prowave_engine::FxKind::Plugin.defaults()
        );
        assert!(load_effect(id, 48_000.0).is_err());
    }

    #[test]
    fn a_scan_survives_the_text_round_trip_with_odd_characters() {
        let mut info = sample_info("delay", 1, 1);
        info.library = PathBuf::from("/usr/lib/ladspa/we\tird\\name.so");
        info.name = "Simple Delay\nLine".into();
        info.latency_port = Some(3);
        info.controls.push(ControlInfo {
            name: "On".into(),
            port: 1,
            min: 0.0,
            max: 1.0,
            default: 1.0,
            toggled: true,
            integer: true,
            log: true,
        });
        let infos = vec![info.clone(), PluginInfo { index: 3, ..info }];
        assert_eq!(decode_infos(&encode_infos(&infos)), Ok(infos));
    }

    #[test]
    fn scan_noise_is_ignored_but_a_missing_footer_or_a_bad_line_is_an_error() {
        let text = format!(
            "plugin says hello\n{}",
            encode_infos(&[sample_info("a", 1, 1)])
        );
        assert_eq!(decode_infos(&text).map(|v| v.len()), Ok(1));
        assert!(decode_infos(&text.replace("PW-END\n", "")).is_err());
        assert!(decode_infos("nothing here").is_err());
        assert!(decode_infos("PW-LADSPA 1\nC\tx\t0\t0\t1\t0\t-\nPW-END\n").is_err());
        assert!(
            decode_infos("PW-LADSPA 1\nP\t/x.so\tzz\t1\ta\tb\tc\t1\t1\t-1\t0\nPW-END\n").is_err()
        );
    }

    #[test]
    fn the_quarantine_blocks_after_three_failures_and_is_kept_in_a_json_file() {
        let mut q = Quarantine::default();
        let lib = Path::new("/x/bad.so");
        q.record_failure(lib);
        q.record_failure(lib);
        assert!(!q.is_blocked(lib));
        q.record_failure(lib);
        assert!(q.is_blocked(lib));
        assert_eq!(q.blocked(), vec![lib.to_path_buf()]);
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("sub").join("quarantine.json");
        q.save(&file).expect("save");
        assert_eq!(Quarantine::load(&file), q);
        q.release(lib);
        assert!(!q.is_blocked(lib));
        q.record_failure(lib);
        q.record_success(lib);
        q.record_failure(lib);
        assert!(!q.is_blocked(lib));
        std::fs::write(&file, b"{not json").expect("write");
        assert_eq!(Quarantine::load(&file), Quarantine::default());
        assert_eq!(
            Quarantine::load(&dir.path().join("missing.json")),
            Quarantine::default()
        );
    }

    #[test]
    fn only_libraries_of_this_system_are_listed_and_a_missing_folder_is_empty() {
        use prowave_ladspa::library_files;
        let dir = tempfile::tempdir().expect("temp dir");
        for name in ["b.so", "a.so", "c.txt", "d.dll", "e.dylib"] {
            std::fs::write(dir.path().join(name), b"x").expect("write");
        }
        std::fs::create_dir(dir.path().join("sub.so")).expect("dir");
        let names: Vec<String> = library_files(dir.path())
            .iter()
            .map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
            .collect();
        #[cfg(target_os = "linux")]
        assert_eq!(names, vec!["a.so", "b.so"]);
        #[cfg(target_os = "macos")]
        assert_eq!(names, vec!["a.so", "b.so", "e.dylib"]);
        #[cfg(windows)]
        assert_eq!(names, vec!["d.dll"]);
        assert!(library_files(&dir.path().join("nope")).is_empty());
    }

    #[test]
    fn a_moved_library_is_found_by_file_name_when_it_is_on_the_search_path() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("amp.so");
        std::fs::write(&file, b"x").expect("write");
        let mut r = PluginRef {
            library: file.clone(),
            label: "amp".into(),
            unique_id: 1,
            name: "Amp".into(),
        };
        assert_eq!(resolve_library(&r), Some(file));
        r.library = PathBuf::from("/definitely/not/here/amp.so");
        assert!(resolve_library(&r).is_none_or(|p| p.ends_with("amp.so")));
    }

    #[test]
    fn a_child_that_crashes_hangs_or_prints_nonsense_is_a_failed_scan() {
        // The "program" is a shell script, so this runs on Unix only.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let dir = tempfile::tempdir().expect("temp dir");
            let script = |name: &str, body: &str| {
                let path = dir.path().join(name);
                std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).expect("write script");
                std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
                    .expect("chmod");
                path
            };
            let lib = Path::new("/x.so");
            let long = Duration::from_secs(20);
            assert!(
                scan_library_isolated(&script("crash.sh", "kill -SEGV $$"), lib, long).is_err()
            );
            assert!(scan_library_isolated(&script("noise.sh", "echo hello"), lib, long).is_err());
            assert!(
                scan_library_isolated(&script("half.sh", "echo 'PW-LADSPA 1'"), lib, long).is_err()
            );
            let start = Instant::now();
            let hung = scan_library_isolated(
                &script("hang.sh", "sleep 30"),
                lib,
                Duration::from_millis(300),
            );
            assert!(hung.is_err());
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "killed at the limit"
            );
            // A child that prints a good scan works.
            let good = encode_infos(&[sample_info("ok", 1, 1)]);
            let body = format!("cat <<'EOF'\n{good}EOF");
            let infos = scan_library_isolated(&script("ok.sh", &body), lib, long).expect("scan");
            assert_eq!(infos.len(), 1);
        }
    }

    // ----- a real LADSPA library (the C plug-in of the prowave-ladspa tests)

    fn fixture_id(label: &str) -> Option<PluginId> {
        let path = prowave_ladspa::test_fixture_path()?;
        let library = Library::load(path).ok()?;
        let info = infos_of(&library, Path::new(path))
            .into_iter()
            .find(|i| i.label == label)?;
        Some(intern(&info.plugin_ref()))
    }

    #[test]
    fn a_real_plugin_loads_runs_and_takes_its_gain_as_a_position() {
        let Some(id) = fixture_id("gain") else {
            return; // no C compiler in this build
        };
        let mut effect = load_effect(id, 48_000.0).expect("load");
        let run = |e: &mut Box<dyn BlockEffect>, l: f32, r: f32| {
            let (in_l, in_r) = ([l; PLUGIN_BLOCK], [r; PLUGIN_BLOCK]);
            let (mut out_l, mut out_r) = ([9.0; PLUGIN_BLOCK], [9.0; PLUGIN_BLOCK]);
            e.process(&in_l, &in_r, &mut out_l, &mut out_r);
            (out_l[PLUGIN_BLOCK - 1], out_r[PLUGIN_BLOCK - 1])
        };
        // The plug-in's default gain is 0: silence, on both sides.
        assert_eq!(run(&mut effect, 0.5, -0.25), (0.0, 0.0));
        effect.set_param(0, 0.5);
        assert_eq!(run(&mut effect, 0.5, -0.25), (0.25, -0.125));
        effect.set_param(0, 1.0);
        assert_eq!(run(&mut effect, 0.5, -0.25), (0.5, -0.25));
        effect.reset();
        assert_eq!(
            run(&mut effect, 0.5, -0.25),
            (0.5, -0.25),
            "reset keeps the settings"
        );
        assert_eq!(reported_latency(id), 0);
    }

    #[test]
    fn a_real_generator_plays_without_an_input_and_a_real_effect_works_in_the_engines_chain() {
        let Some(id) = fixture_id("constant") else {
            return;
        };
        let mut effect = load_effect(id, 48_000.0).expect("load");
        effect.set_param(0, 1.0);
        let silence = [0.0f32; PLUGIN_BLOCK];
        let (mut l, mut r) = ([0.0; PLUGIN_BLOCK], [0.0; PLUGIN_BLOCK]);
        effect.process(&silence, &silence, &mut l, &mut r);
        assert!(
            l[0] != 0.0 && l[0] == r[0],
            "a generator makes sound: {}",
            l[0]
        );

        use prowave_engine::{Chain, Fx, FxKind};
        let Some(gain) = fixture_id("gain") else {
            return;
        };
        let mut params = FxKind::Plugin.defaults();
        params[0] = 1.0; // full gain
        let mut fx = Fx::new(FxKind::Plugin, params, false, 48_000.0);
        assert!(!fx.has_plugin());
        fx.set_plugin(load_effect(gain, 48_000.0).expect("load"));
        assert!(fx.has_plugin());
        let mut chain = Chain::new(vec![fx]);
        let mut last = (0.0, 0.0);
        for _ in 0..PLUGIN_BLOCK * 3 {
            last = chain.process(0.25, -0.25);
        }
        assert_eq!(last, (0.25, -0.25));
        assert_eq!(chain.latency_samples(), PLUGIN_BLOCK);
    }

    #[test]
    fn legacy_metadata_round_trips_a_real_library() {
        // The test program is not a scanner, so only the in-process read is checked here; the
        // child protocol is covered by the script tests above and by `scan_main`.
        let Some(path) = prowave_ladspa::test_fixture_path() else {
            return;
        };
        let library = Library::load(path).expect("load");
        let infos = infos_of(&library, Path::new(path));
        assert_eq!(infos.len(), 2);
        let gain = infos.iter().find(|i| i.label == "gain").expect("gain");
        assert_eq!((gain.audio_in, gain.audio_out), (1, 1));
        assert_eq!(gain.controls.len(), 1);
        assert_eq!(gain.controls[0].name, "Gain");
        assert_eq!(gain.controls[0].range(), (0.0, 1.0));
        assert_eq!(decode_infos(&encode_infos(&infos)), Ok(infos));
    }

    #[test]
    fn hidden_leaves_out_apple_and_listed_plugins() {
        let none = Hidden::parse(None, None);
        assert!(none.hides("aufx:dely:appl", "Apple"));
        assert!(none.hides("aumu:dls :appl", "Apple"));
        assert!(!none.hides("aufx:Pro3:FbFt", "FabFilter"));

        let show_apple = Hidden::parse(Some("aufx:Pro3:FbFt\n# comment\n"), Some("0\n"));
        assert!(!show_apple.hides("aufx:dely:appl", "Apple"));
        assert!(show_apple.hides("aufx:Pro3:FbFt", "FabFilter"));
        assert_eq!(
            builtin_fx_id(prowave_engine::FxKind::ChannelEq),
            "builtin:Channel EQ"
        );
    }
}
