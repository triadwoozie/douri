//! Browser filesystem snapshots. The UI submits generations; obsolete scans stop between entries.

use crate::{apple_loops, import, midi_file};
use std::cmp::Ordering;
use std::fs::{self, Metadata};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::{Duration, SystemTime};

const MAX_ROWS: usize = 24_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Place {
    Computer,
    Folder { path: PathBuf, root: PathBuf },
    Bookmarks,
}

impl Place {
    pub fn folder(path: PathBuf) -> Self {
        Self::Folder {
            root: path.clone(),
            path,
        }
    }

    pub fn directory(&self) -> Option<&Path> {
        match self {
            Self::Folder { path, .. } => Some(path),
            _ => None,
        }
    }
}

pub(super) struct History {
    visits: Vec<Place>,
    index: usize,
}

impl History {
    pub fn new(initial: Place) -> Self {
        Self {
            visits: vec![initial],
            index: 0,
        }
    }

    pub fn place(&self) -> &Place {
        &self.visits[self.index]
    }

    pub fn visit(&mut self, place: Place) {
        if &place != self.place() {
            self.visits.truncate(self.index + 1);
            self.visits.push(place);
            self.index += 1;
        }
    }

    pub fn can_step(&self, delta: isize) -> bool {
        self.index
            .checked_add_signed(delta)
            .is_some_and(|i| i < self.visits.len())
    }

    pub fn step(&mut self, delta: isize) {
        if self.can_step(delta) {
            self.index = self.index.saturating_add_signed(delta);
        }
    }
}

#[derive(Clone, Default)]
pub(super) struct Bookmarks(pub Vec<PathBuf>);

impl Bookmarks {
    pub fn load(path: &Path) -> io::Result<Self> {
        match fs::read(path) {
            Ok(data) => serde_json::from_slice(&data)
                .map(Self)
                .map_err(io::Error::other),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(Self::default()),
            Err(e) => Err(e),
        }
    }

    pub fn save(&self, path: &Path) -> io::Result<()> {
        let dir = path
            .parent()
            .ok_or_else(|| io::Error::other("bookmark file has no parent"))?;
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        serde_json::to_writer(file.as_file_mut(), &self.0).map_err(io::Error::other)?;
        file.persist(path).map_err(|e| e.error)?;
        Ok(())
    }

    pub fn add(&mut self, path: &Path) -> bool {
        if self.0.iter().any(|p| p == path) {
            return false;
        }
        self.0.push(path.to_owned());
        true
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Kind {
    Folder,
    Audio,
    Midi,
    Project,
    Vocal,
    Instrument,
    Loop,
    PackedSample,
    Other,
}

impl Kind {
    pub fn of(path: &Path, user_loop: bool) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match ext.as_str() {
            "logicx" | "band" => Self::Project,
            "ust" | "ustx" => Self::Vocal,
            "sfz" | "exs" | "sf2" | "sf3" | "sbk" | "ebk" | "akp" | "pgm" | "xpm" | "gig" => {
                Self::Instrument
            }
            "json" if user_loop => Self::Loop,
            _ if prowave_project::EXTENSIONS.contains(&ext.as_str()) => Self::Project,
            _ if import::is_audio_path(path) || crate::rex_import::is_supported_path(path) => {
                Self::Audio
            }
            _ if midi_file::is_midi_path(path) => Self::Midi,
            _ if crate::score_import::is_supported_path(path) => Self::Other,
            _ => return None,
        })
    }
}

#[derive(Clone, Debug, Hash, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Key {
    Path(PathBuf),
    Midi(usize, usize),
}

impl Key {
    pub fn path(&self) -> Option<&Path> {
        match self {
            Self::Path(path) => Some(path),
            Self::Midi(..) => None,
        }
    }
}

#[derive(Clone)]
pub(super) struct Row {
    pub key: Key,
    pub name: String,
    folded: String,
    pub location: String,
    pub kind: Kind,
    pub bytes: Option<u64>,
    pub modified: Option<SystemTime>,
    pub uses: Option<usize>,
    pub missing: bool,
    pub tags: Option<apple_loops::LoopTags>,
    pub audition: Option<PathBuf>,
}

impl Row {
    pub fn file(path: PathBuf, kind: Kind) -> Self {
        let location = path
            .parent()
            .map_or_else(String::new, |p| p.to_string_lossy().into_owned());
        let name = path
            .file_name()
            .unwrap_or(path.as_os_str())
            .to_string_lossy()
            .into_owned();
        Self::new(Key::Path(path), name, location, kind)
    }

    pub fn new(key: Key, name: String, location: String, kind: Kind) -> Self {
        Self {
            key,
            folded: name.to_lowercase(),
            name,
            location,
            kind,
            bytes: None,
            modified: None,
            uses: None,
            missing: false,
            tags: None,
            audition: None,
        }
    }

    fn metadata(&mut self, metadata: &Metadata) {
        self.bytes = metadata.is_file().then(|| metadata.len());
        self.modified = metadata.modified().ok();
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) enum Column {
    #[default]
    Name,
    Path,
    Date,
    Size,
    Uses,
    Status,
    Bpm,
    Key,
    Beats,
    Tags,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Sort {
    pub column: Column,
    pub descending: bool,
}

impl Sort {
    fn rows(self, rows: &mut [Row]) {
        rows.sort_by(|a, b| {
            let folders = (b.kind == Kind::Folder).cmp(&(a.kind == Kind::Folder));
            if folders != Ordering::Equal {
                return folders;
            }
            let value = match self.column {
                Column::Name => a.folded.cmp(&b.folded),
                Column::Path => a.location.cmp(&b.location),
                Column::Date => a.modified.cmp(&b.modified),
                Column::Size => a.bytes.cmp(&b.bytes),
                Column::Uses => a.uses.cmp(&b.uses),
                Column::Status => {
                    (a.missing, a.uses == Some(0)).cmp(&(b.missing, b.uses == Some(0)))
                }
                Column::Bpm => match (
                    a.tags.as_ref().and_then(|t| t.tempo),
                    b.tags.as_ref().and_then(|t| t.tempo),
                ) {
                    (Some(a), Some(b)) => a.total_cmp(&b),
                    (a, b) => a.is_some().cmp(&b.is_some()),
                },
                Column::Key => {
                    fn key(row: &Row) -> Option<(&str, &str)> {
                        row.tags
                            .as_ref()
                            .map(|t| (t.key.as_str(), t.key_type.as_str()))
                    }
                    key(a).cmp(&key(b))
                }
                Column::Beats => a
                    .tags
                    .as_ref()
                    .and_then(|t| t.beats)
                    .cmp(&b.tags.as_ref().and_then(|t| t.beats)),
                Column::Tags => {
                    fn key(row: &Row) -> Option<(&str, &str, &str, &[String])> {
                        row.tags.as_ref().map(|t| {
                            (
                                t.category.as_str(),
                                t.subcategory.as_str(),
                                t.genre.as_str(),
                                t.descriptors.as_slice(),
                            )
                        })
                    }
                    key(a).cmp(&key(b))
                }
            };
            (if self.descending {
                value.reverse()
            } else {
                value
            })
            .then_with(|| a.folded.cmp(&b.folded))
            .then_with(|| a.key.cmp(&b.key))
        });
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Field {
    Kind,
    Name,
    Path,
    Extension,
    Size,
    Date,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Op {
    Contains,
    Starts,
    Ends,
    Greater,
    Less,
    Within,
    Before,
    After,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Rule {
    pub field: Field,
    pub op: Op,
    pub kind: Option<Kind>,
    pub text: String,
}

impl Rule {
    pub fn new(field: Field) -> Self {
        Self {
            field,
            op: match field {
                Field::Size => Op::Greater,
                Field::Date => Op::Within,
                _ => Op::Contains,
            },
            kind: None,
            text: String::new(),
        }
    }

    fn compile(&self, now: SystemTime) -> Option<Test> {
        let text = self.text.trim().to_lowercase();
        if self.field != Field::Kind && text.is_empty() {
            return None;
        }
        Some(match self.field {
            Field::Kind => Test::Kind(self.kind),
            Field::Name | Field::Path => Test::Text(self.field, self.op, text),
            Field::Extension => Test::Extension(text.trim_start_matches('.').to_owned()),
            Field::Size => text
                .parse::<u64>()
                .ok()
                .and_then(|kb| kb.checked_mul(1024))
                .map_or(Test::Invalid, |bytes| Test::Size(self.op, bytes)),
            Field::Date => {
                let date = if self.op == Op::Within {
                    text.parse::<u64>()
                        .ok()
                        .and_then(|days| days.checked_mul(86_400))
                        .and_then(|secs| now.checked_sub(Duration::from_secs(secs)))
                } else {
                    parse_date(&text)
                };
                date.map_or(Test::Invalid, |date| Test::Date(self.op, date))
            }
        })
    }

    pub fn invalid(&self) -> bool {
        matches!(self.compile(SystemTime::now()), Some(Test::Invalid))
    }
}

fn parse_date(text: &str) -> Option<SystemTime> {
    let mut parts = text.split('-');
    let year = parts.next()?;
    let month = parts.next()?;
    let day = parts.next()?;
    if year.len() != 4 || month.len() != 2 || day.len() != 2 || parts.next().is_some() {
        return None;
    }
    let date = time::Date::from_calendar_date(
        year.parse().ok()?,
        time::Month::try_from(month.parse::<u8>().ok()?).ok()?,
        day.parse().ok()?,
    )
    .ok()?;
    Some(date.midnight().assume_utc().into())
}

pub(super) fn date_text(time: SystemTime) -> Option<String> {
    let seconds = match time.duration_since(SystemTime::UNIX_EPOCH) {
        Ok(duration) => i64::try_from(duration.as_secs()).ok()?,
        Err(e) => -i64::try_from(e.duration().as_secs()).ok()?,
    };
    let date = time::OffsetDateTime::from_unix_timestamp(seconds)
        .ok()?
        .date();
    Some(format!(
        "{:04}-{:02}-{:02}",
        date.year(),
        date.month() as u8,
        date.day()
    ))
}

enum Test {
    Kind(Option<Kind>),
    Text(Field, Op, String),
    Extension(String),
    Size(Op, u64),
    Date(Op, SystemTime),
    Invalid,
}

impl Test {
    fn matches(&self, row: &Row) -> bool {
        match self {
            Self::Kind(kind) => row.kind != Kind::Folder && kind.is_none_or(|k| row.kind == k),
            Self::Text(field, op, needle) => {
                let path;
                let text = if *field == Field::Path {
                    path = row.key.path().map_or_else(
                        || row.location.to_lowercase(),
                        |p| p.to_string_lossy().to_lowercase(),
                    );
                    &path
                } else {
                    &row.folded
                };
                match op {
                    Op::Contains => text.contains(needle),
                    Op::Starts => text.starts_with(needle),
                    Op::Ends => text.ends_with(needle),
                    _ => false,
                }
            }
            Self::Extension(ext) => row
                .key
                .path()
                .and_then(Path::extension)
                .and_then(|s| s.to_str())
                .is_some_and(|s| s.eq_ignore_ascii_case(ext)),
            Self::Size(op, size) => row.bytes.is_some_and(|n| {
                if *op == Op::Greater {
                    n > *size
                } else {
                    n < *size
                }
            }),
            Self::Date(op, date) => row.modified.is_some_and(|modified| match op {
                Op::Before => modified < *date,
                Op::After => date
                    .checked_add(Duration::from_secs(86_400))
                    .is_some_and(|next| modified >= next),
                _ => modified >= *date,
            }),
            Self::Invalid => false,
        }
    }
}

#[derive(Clone, Default, PartialEq, Eq)]
pub(super) struct Search {
    pub text: String,
    pub any: bool,
    pub rules: Vec<Rule>,
}

impl Search {
    pub fn active(&self) -> bool {
        !self.text.trim().is_empty()
            || self
                .rules
                .iter()
                .any(|r| r.field == Field::Kind || !r.text.trim().is_empty())
    }

    fn compile(&self) -> Query {
        let now = SystemTime::now();
        Query {
            text: self.text.trim().to_lowercase(),
            any: self.any,
            tests: self
                .rules
                .iter()
                .filter_map(|rule| rule.compile(now))
                .collect(),
        }
    }
}

struct Query {
    text: String,
    any: bool,
    tests: Vec<Test>,
}

impl Query {
    fn matches(&self, row: &Row) -> bool {
        (self.text.is_empty()
            || row.folded.contains(&self.text)
            || row.location.to_lowercase().contains(&self.text)
            || row
                .tags
                .as_ref()
                .is_some_and(|tags| tags.matches(&self.text)))
            && (self.tests.is_empty()
                || if self.any {
                    self.tests.iter().any(|test| test.matches(row))
                } else {
                    self.tests.iter().all(|test| test.matches(row))
                })
    }
}

fn hidden_name(name: &str) -> bool {
    name.starts_with('.')
        || [
            "__pycache__",
            "node_modules",
            "target",
            "$recycle.bin",
            "system volume information",
        ]
        .iter()
        .any(|n| name.eq_ignore_ascii_case(n))
}

fn hidden_attributes(_metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        return _metadata.file_attributes() & (0x2 | 0x4) != 0;
    }
    #[cfg(not(windows))]
    false
}

fn linked(metadata: &Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        if metadata.file_attributes() & 0x400 != 0 {
            return true;
        }
    }
    metadata.file_type().is_symlink()
}

pub(super) enum Source {
    Computer,
    Bookmarks(Vec<PathBuf>),
    Directories(Vec<PathBuf>),
    Project(Vec<Row>),
}

pub(super) struct Request {
    pub source: Source,
    pub search: Search,
    pub sort: Sort,
    pub hidden: bool,
    pub loops_only: bool,
    pub loops_dir: PathBuf,
}

#[derive(Default)]
pub(super) struct Listing {
    pub columns: Vec<(Option<PathBuf>, Vec<Row>)>,
    pub error: Option<String>,
    pub incomplete: bool,
    pub limited: bool,
}

pub(super) struct Worker {
    generation: Arc<AtomicU64>,
    tx: mpsc::Sender<(u64, Request)>,
    rx: mpsc::Receiver<(u64, Listing)>,
}

impl Worker {
    pub fn new(ctx: &egui::Context) -> io::Result<Self> {
        let generation = Arc::new(AtomicU64::new(0));
        let latest = Arc::clone(&generation);
        let (tx, jobs) = mpsc::channel::<(u64, Request)>();
        let (done, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::Builder::new()
            .name("browser-catalog".into())
            .spawn(move || {
                while let Ok((id, job)) = jobs.recv() {
                    let cancelled = || latest.load(Relaxed) != id;
                    if cancelled() {
                        continue;
                    }
                    let listing = scan(job, cancelled);
                    if !cancelled() {
                        if done.send((id, listing)).is_err() {
                            break;
                        }
                        ctx.request_repaint();
                    }
                }
            })?;
        Ok(Self { generation, tx, rx })
    }

    pub fn submit(&self, request: Request) -> io::Result<()> {
        let generation = self.generation.fetch_add(1, Relaxed) + 1;
        self.tx
            .send((generation, request))
            .map_err(io::Error::other)
    }

    pub fn cancel(&self) {
        self.generation.fetch_add(1, Relaxed);
    }

    pub fn poll(&self) -> Option<Listing> {
        self.rx
            .try_iter()
            .find_map(|(id, listing)| (id == self.generation.load(Relaxed)).then_some(listing))
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.cancel();
    }
}

pub(super) fn scan(request: Request, cancelled: impl Fn() -> bool) -> Listing {
    let mut listing = Listing::default();
    let query = request.search.compile();
    let recursive = request.search.active();
    let mut add_paths = |paths: Vec<PathBuf>, listing: &mut Listing| {
        if recursive {
            let mut rows = Vec::new();
            for path in paths {
                directory(&path, &request, &query, &cancelled, &mut rows, listing);
                if listing.limited || cancelled() {
                    break;
                }
            }
            request.sort.rows(&mut rows);
            listing.columns.push((None, rows));
        } else {
            let mut rows = Vec::new();
            for path in paths {
                if cancelled() {
                    break;
                }
                let mut row = Row::file(path.clone(), Kind::Folder);
                match fs::metadata(&path) {
                    Ok(meta) => row.metadata(&meta),
                    Err(_) => row.missing = true,
                }
                rows.push(row);
            }
            listing.columns.push((None, rows));
        }
    };
    match &request.source {
        Source::Computer => add_paths(drives(), &mut listing),
        Source::Bookmarks(paths) => add_paths(paths.clone(), &mut listing),
        Source::Directories(paths) => {
            for path in paths {
                let mut rows = Vec::new();
                directory(path, &request, &query, &cancelled, &mut rows, &mut listing);
                if cancelled() {
                    break;
                }
                request.sort.rows(&mut rows);
                listing.columns.push((Some(path.clone()), rows));
            }
        }
        Source::Project(_) => {
            if let Source::Project(mut rows) = request.source {
                rows.retain_mut(|row| {
                    if cancelled() {
                        return false;
                    }
                    if let Some(path) = row.key.path() {
                        match fs::metadata(path) {
                            Ok(meta) => {
                                if row.kind == Kind::Audio {
                                    row.tags = apple_loops::read_file(path);
                                }
                                row.metadata(&meta);
                            }
                            Err(_) => row.missing = true,
                        }
                    }
                    query.matches(row)
                });
                request.sort.rows(&mut rows);
                listing.columns.push((None, rows));
            }
        }
    }
    listing
}

fn directory(
    path: &Path,
    request: &Request,
    query: &Query,
    cancelled: &impl Fn() -> bool,
    rows: &mut Vec<Row>,
    listing: &mut Listing,
) {
    let recursive = request.search.active();
    let read = match fs::read_dir(path) {
        Ok(read) => read,
        Err(e) if path == request.loops_dir && e.kind() == io::ErrorKind::NotFound => return,
        Err(e) => {
            listing
                .error
                .get_or_insert_with(|| format!("{}: {e}", path.display()));
            return;
        }
    };
    let mut pending = vec![read];
    while let Some(read) = pending.last_mut() {
        if cancelled() {
            break;
        }
        let Some(entry) = read.next() else {
            pending.pop();
            continue;
        };
        let entry = match entry {
            Ok(entry) => entry,
            Err(_) => {
                listing.incomplete = true;
                continue;
            }
        };
        if !request.hidden && hidden_name(&entry.file_name().to_string_lossy()) {
            continue;
        }
        let path = entry.path();
        let user_loop = path.parent() == Some(request.loops_dir.as_path());
        let packed =
            path.strip_prefix(&request.loops_dir)
                .ok()
                .is_some_and(|relative| {
                    let mut components = relative.components();
                    components.next().is_some_and(|c| {
                        crate::user_loops::is_pack_folder(Path::new(c.as_os_str()))
                    }) && components
                        .next()
                        .is_some_and(|c| c.as_os_str() == "loops" || c.as_os_str() == "one-shots")
                        && components.count() == 1
                });
        let supported = Kind::of(&path, user_loop || packed).map(|kind| {
            if packed && kind == Kind::Loop {
                Kind::PackedSample
            } else {
                kind
            }
        });
        let Ok(file_type) = entry.file_type() else {
            listing.incomplete = true;
            continue;
        };
        if file_type.is_file() && supported.is_none() {
            continue;
        }
        let Ok(link_meta) = entry.metadata() else {
            listing.incomplete = true;
            continue;
        };
        if !request.hidden && hidden_attributes(&link_meta) {
            continue;
        }
        let is_link = linked(&link_meta);
        let metadata = if is_link {
            let Ok(meta) = fs::metadata(&path) else {
                continue;
            };
            meta
        } else {
            link_meta
        };
        let kind = if metadata.is_dir() {
            if supported == Some(Kind::Project) {
                Kind::Project
            } else if recursive {
                if !is_link && !virtual_root(&path) {
                    match fs::read_dir(&path) {
                        Ok(read) => pending.push(read),
                        Err(_) => listing.incomplete = true,
                    }
                }
                continue;
            } else {
                Kind::Folder
            }
        } else if metadata.is_file() {
            let Some(kind) = supported else {
                continue;
            };
            kind
        } else {
            continue;
        };
        if request.loops_only
            && !matches!(
                kind,
                Kind::Folder | Kind::Audio | Kind::Loop | Kind::PackedSample
            )
        {
            continue;
        }
        let mut row = Row::file(path, kind);
        row.metadata(&metadata);
        if matches!(kind, Kind::Loop | Kind::PackedSample) {
            let Some(entry) = row.key.path().and_then(crate::user_loops::read_entry) else {
                listing.incomplete = true;
                continue;
            };
            row.name = entry.name;
            row.folded = row.name.to_lowercase();
            let imported = entry.apple_tags.is_some();
            let mut tags = entry.apple_tags.unwrap_or_else(|| apple_loops::LoopTags {
                category: entry.descriptors.first().cloned().unwrap_or_default(),
                genre: entry.genre,
                subcategory: entry.pack.clone().unwrap_or_default(),
                descriptors: entry.descriptors,
                key: entry.key,
                key_type: match entry.scale {
                    crate::user_loops::ScaleKind::Any => "",
                    crate::user_loops::ScaleKind::Major => "major",
                    crate::user_loops::ScaleKind::Minor => "minor",
                }
                .into(),
                tempo: (entry.tempo > 0.0).then_some(entry.tempo),
                ..Default::default()
            });
            if let Some(pack) = entry.pack.filter(|pack| *pack != tags.subcategory) {
                tags.descriptors.push(pack);
            }
            row.tags = Some(tags);
            row.audition = entry.source_audio;
            if kind == Kind::Loop && imported && row.audition.is_some() {
                row.kind = Kind::PackedSample;
            }
        } else if kind == Kind::Audio {
            row.tags = row.key.path().and_then(apple_loops::read_file);
        }
        if query.matches(&row) {
            if rows.len() >= MAX_ROWS {
                listing.limited = true;
                break;
            }
            rows.push(row);
        }
    }
}

fn virtual_root(path: &Path) -> bool {
    cfg!(target_os = "linux")
        && ["/dev", "/proc", "/sys", "/run"]
            .iter()
            .any(|root| path == Path::new(root))
}

fn drives() -> Vec<PathBuf> {
    #[cfg(windows)]
    {
        // SAFETY: this Win32 call has no arguments and returns a bit mask of drive letters.
        let mask = unsafe { windows_sys::Win32::Storage::FileSystem::GetLogicalDrives() };
        (0..26)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| PathBuf::from(format!("{}:\\", char::from(b'A' + i))))
            .collect()
    }
    #[cfg(not(windows))]
    {
        let mut paths = vec![PathBuf::from("/")];
        #[cfg(target_os = "macos")]
        if let Ok(volumes) = fs::read_dir("/Volumes") {
            paths.extend(volumes.filter_map(Result::ok).map(|entry| entry.path()));
        }
        #[cfg(target_os = "linux")]
        if let Ok(mounts) = fs::read_to_string("/proc/self/mountinfo") {
            for line in mounts.lines() {
                let Some((prefix, suffix)) = line.split_once(" - ") else {
                    continue;
                };
                let Some(mount) = prefix.split_whitespace().nth(4) else {
                    continue;
                };
                let source = suffix.split_whitespace().nth(1).unwrap_or_default();
                if !source.starts_with("/dev/")
                    && !["/media/", "/run/media/", "/mnt/"]
                        .iter()
                        .any(|root| mount.starts_with(root))
                {
                    continue;
                }
                let mount = mount
                    .replace("\\040", " ")
                    .replace("\\011", "\t")
                    .replace("\\134", "\\");
                if !(mount == "/" || mount.starts_with("/var/lib/") || mount.starts_with("/boot")) {
                    paths.push(PathBuf::from(mount));
                }
            }
        }
        paths.sort();
        paths.dedup();
        paths
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn history_revisits_places_and_discards_forward_on_a_new_branch() {
        let mut h = History::new(Place::Computer);
        assert!(!h.can_step(-1));
        h.visit(Place::folder("/Music".into()));
        h.visit(Place::Bookmarks);
        h.step(-1);
        assert_eq!(h.place().directory(), Some(Path::new("/Music")));
        assert!(h.can_step(1));
        h.step(1);
        assert_eq!(h.place(), &Place::Bookmarks);
        h.step(-1);
        h.visit(Place::folder("/Samples".into()));
        assert!(!h.can_step(1));
    }

    #[test]
    fn bookmarks_preserve_order_after_reorder_and_remove() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("new/config.json");
        let mut b = Bookmarks::load(&path).unwrap();
        for name in ["Samples A", "Samples B", "Samples C"] {
            assert!(b.add(Path::new(name)));
        }
        assert!(!b.add(Path::new("Samples A")));
        b.save(&path).unwrap();
        let mut b = Bookmarks::load(&path).unwrap();
        b.0.swap(0, 1);
        b.0.remove(2);
        b.save(&path).unwrap();
        assert_eq!(
            Bookmarks::load(&path).unwrap().0,
            [PathBuf::from("Samples B"), "Samples A".into()]
        );
    }

    #[test]
    fn recursive_search_hides_noise_and_treats_project_bundles_as_files() {
        let temp = tempfile::tempdir().unwrap();
        for folder in [
            "Drums",
            ".stash",
            "target",
            "node_modules",
            "__pycache__",
            "Song.logicx",
        ] {
            let path = temp.path().join(folder);
            fs::create_dir(&path).unwrap();
            fs::write(path.join("Kick.WAV"), b"sample").unwrap();
        }
        let run = |hidden| {
            scan(
                Request {
                    source: Source::Directories(vec![temp.path().into()]),
                    search: Search {
                        text: "kick".into(),
                        ..Default::default()
                    },
                    sort: Sort::default(),
                    hidden,
                    loops_only: false,
                    loops_dir: PathBuf::new(),
                },
                || false,
            )
        };
        let shown = run(false);
        assert_eq!(shown.columns[0].1.len(), 1);
        assert!(shown.columns[0].1[0].location.ends_with("Drums"));
        assert_eq!(run(true).columns[0].1.len(), 5);
    }

    #[test]
    fn scans_caf_and_aiff_tags_and_sorts_matches_by_tempo() {
        use crate::apple_loops::tests::{legacy_loop, pcm_loop};

        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("A.caf"), pcm_loop(4, true)).unwrap();
        fs::write(dir.path().join("Z.aiff"), legacy_loop(0)).unwrap();
        fs::write(dir.path().join("Hit.wav"), b"untagged").unwrap();
        let listing = scan(
            Request {
                source: Source::Directories(vec![dir.path().into()]),
                search: Search {
                    text: "dry".into(),
                    ..Default::default()
                },
                sort: Sort {
                    column: Column::Bpm,
                    descending: false,
                },
                hidden: false,
                loops_only: false,
                loops_dir: PathBuf::new(),
            },
            || false,
        );
        let rows = &listing.columns[0].1;
        assert_eq!(
            rows.iter().map(|r| r.name.as_str()).collect::<Vec<_>>(),
            ["Z.aiff", "A.caf"]
        );
        let aiff = rows[0].tags.as_ref().unwrap();
        assert_eq!(aiff.tempo, Some(90.0));
        assert_eq!(aiff.beats, Some(3));
        assert_eq!(aiff.key_text(), "Am");
        assert_eq!(aiff.genre, "Funk");
        assert_eq!(rows[1].tags.as_ref().unwrap().tempo, Some(120.0));
    }

    #[test]
    fn imported_sample_matches_tags_and_previews_the_managed_audio() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join("pack-Breaks-1/one-shots");
        let audio = dir.join(".media/00000.wav");
        fs::create_dir_all(audio.parent().unwrap()).unwrap();
        fs::write(&audio, b"fixture").unwrap();
        let entry = dir.join("00000.json");
        fs::write(
            &entry,
            serde_json::to_vec(&serde_json::json!({
                "id": "1-00000", "name": "Vintage Hit",
                "loop_type": crate::user_loops::LoopKind::OneShot,
                "scale": crate::user_loops::ScaleKind::Minor, "genre": "", "key": "D", "tempo": 120.0,
                "descriptors": ["Snare"], "characters": [], "length_beats": 2.0,
                "notes": [], "source_audio": audio, "slice_frames": [], "pack": "Breaks"
            }))
            .unwrap(),
        )
        .unwrap();
        let listing = scan(
            Request {
                source: Source::Directories(vec![temp.path().into()]),
                search: Search {
                    text: "snare".into(),
                    ..Default::default()
                },
                sort: Sort::default(),
                hidden: false,
                loops_only: true,
                loops_dir: temp.path().into(),
            },
            || false,
        );
        let rows = &listing.columns[0].1;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].kind, Kind::PackedSample);
        assert_eq!(rows[0].key.path(), Some(entry.as_path()));
        assert_eq!(rows[0].audition.as_ref(), Some(&audio));
        assert_eq!(
            rows[0].tags.as_ref().unwrap().summary(),
            "120 BPM · Dm · Snare"
        );
    }

    #[test]
    fn condition_groups_apply_all_or_any_without_bypassing_search_text() {
        let mut row = Row::file("/Drums/Dry Kick.WAV".into(), Kind::Audio);
        row.bytes = Some(6 * 1024);
        row.modified = parse_date("2025-04-18");
        let mut search = Search {
            text: "kick".into(),
            rules: vec![
                Rule {
                    text: ".wav".into(),
                    ..Rule::new(Field::Extension)
                },
                Rule {
                    text: "10".into(),
                    ..Rule::new(Field::Size)
                },
                Rule {
                    text: "2025-04-18".into(),
                    op: Op::Before,
                    ..Rule::new(Field::Date)
                },
            ],
            ..Default::default()
        };
        assert!(!search.compile().matches(&row));
        search.any = true;
        assert!(search.compile().matches(&row));
        search.text = "snare".into();
        assert!(!search.compile().matches(&row));
        assert!(Rule {
            text: "2025-02-29".into(),
            op: Op::After,
            ..Rule::new(Field::Date)
        }
        .invalid());
    }
}
