//! Build Sampler zones from an instrument file or map one audio file across the keyboard.
//!
//! Reading the instrument and decoding its samples takes a while, so it runs on a background
//! thread (see `engine_sync.rs`); the finished [`Sampler`] is handed to the engine. A sample
//! that is missing is skipped (and counted in the error text when none could be loaded); an
//! instrument that names more audio than [`MAX_TOTAL_FRAMES`] stops there, so a wrong file
//! cannot use unbounded memory. SFZ and EXS parsing is done by `prowave-sfz` and `prowave-exs`;
//! EXS samples are found by file name under the instrument folder and its sibling `Samples`
//! folder (see `ExsSampleIndex`).

use prowave_engine::sample_file::{read_sample, SampleData};
use prowave_engine::sampler::{LoopMode, Zone};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

#[path = "sampler_akai.rs"]
mod akai;
#[path = "sampler_gig.rs"]
mod gig;
#[path = "sampler_program.rs"]
mod program;
#[path = "sampler_riff.rs"]
mod riff;
#[path = "sampler_sbk.rs"]
mod sbk;

pub const MULTISAMPLE_EXTS: &[&str] = &[
    "sf2", "sbk", "ebk", "akp", "pgm", "xpm", "gig", "SF2", "SBK", "EBK", "AKP", "PGM", "XPM",
    "GIG",
];

/// The most sample frames one instrument may load in all. At 8 bytes per stereo
/// f32 frame this bounds decoded sample memory at 4 GiB: large enough for heavily
/// sampled instruments, small enough that a wrong or hostile file cannot allocate
/// without limit. Once the cap is reached the loader stops decoding further files.
pub const MAX_TOTAL_FRAMES: usize = 512 * 1024 * 1024;

/// Where a track's Sampler gets its sounds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SamplerSource {
    /// An SFZ instrument file (its samples are in its folder).
    Sfz(PathBuf),
    /// An EXS instrument file (its samples are found by file name in its folder, or the
    /// `Samples` folder next to it).
    Exs(PathBuf),
    SoundFont {
        path: PathBuf,
        preset: Option<(u16, u8)>,
    },
    /// A drum/keygroup program or a bank with embedded waveform data.
    Multisample { path: PathBuf, format: Multisample },
    /// One audio file played on every key: `root` is the key it sounds at, `looped` repeats it
    /// for as long as the key is held.
    Audio {
        path: PathBuf,
        root: u8,
        looped: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Multisample {
    Sbk,
    Ebk,
    Akp,
    Pgm,
    Xpm,
    Gig,
}

impl Multisample {
    fn from_extension(ext: &str) -> Option<Self> {
        Some(match ext.to_ascii_lowercase().as_str() {
            "sbk" => Self::Sbk,
            "ebk" => Self::Ebk,
            "akp" => Self::Akp,
            "pgm" => Self::Pgm,
            "xpm" => Self::Xpm,
            "gig" => Self::Gig,
            _ => return None,
        })
    }
    const fn extension(self) -> &'static str {
        match self {
            Self::Sbk => "sbk",
            Self::Ebk => "ebk",
            Self::Akp => "akp",
            Self::Pgm => "pgm",
            Self::Xpm => "xpm",
            Self::Gig => "gig",
        }
    }
}

impl SamplerSource {
    pub fn multisample(path: PathBuf) -> Option<Self> {
        let ext = path.extension()?.to_str()?;
        if ext.eq_ignore_ascii_case("sf2") {
            Some(Self::SoundFont { path, preset: None })
        } else {
            let format = Multisample::from_extension(ext)?;
            Some(Self::Multisample { path, format })
        }
    }

    pub fn program_of_kind(path: PathBuf, kind: &str) -> Option<Self> {
        Some(Self::Multisample {
            path,
            format: Multisample::from_extension(kind)?,
        })
    }

    /// The file the sounds come from.
    pub fn path(&self) -> &Path {
        match self {
            Self::Sfz(p) | Self::Exs(p) => p,
            Self::Audio { path, .. }
            | Self::SoundFont { path, .. }
            | Self::Multisample { path, .. } => path,
        }
    }

    /// A name for the Inspector: the file's name.
    pub fn name(&self) -> String {
        self.path()
            .file_name()
            .map_or_else(String::new, |n| n.to_string_lossy().into_owned())
    }

    /// The kind as the project file writes it.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Sfz(_) => "sfz",
            Self::Exs(_) => "exs",
            Self::SoundFont { .. } => "sf2",
            Self::Multisample { format, .. } => format.extension(),
            Self::Audio { .. } => "audio",
        }
    }
}

/// Reads decoded samples once each, within the memory limit.
struct Loader {
    cache: HashMap<PathBuf, Option<Arc<SampleData>>>,
    frames: usize,
    missing: usize,
    /// Set once a sample would pass [`MAX_TOTAL_FRAMES`]: nothing further is decoded.
    exhausted: bool,
}

impl Loader {
    fn new() -> Self {
        Self {
            cache: HashMap::new(),
            frames: 0,
            missing: 0,
            exhausted: false,
        }
    }

    /// The sample at `path`, or `None` (counted as missing) when it cannot be read or the
    /// memory limit is reached.
    fn get(&mut self, path: &Path) -> Option<Arc<SampleData>> {
        if let Some(known) = self.cache.get(path) {
            return known.clone();
        }
        // Past the cap there is nothing more to take: do not decode the remaining
        // files (a sampled piano names hundreds) just to discard them.
        let loaded = if self.exhausted {
            None
        } else {
            match read_sample(path) {
                Ok(s) if self.frames + s.frames.len() <= MAX_TOTAL_FRAMES => {
                    self.frames += s.frames.len();
                    Some(Arc::new(s))
                }
                Ok(_) => {
                    self.exhausted = true;
                    tracing::warn!(
                        "sampler: {} would pass the memory limit; further samples of this instrument are skipped",
                        path.display()
                    );
                    None
                }
                Err(e) => {
                    tracing::warn!("sampler: {e}");
                    None
                }
            }
        };
        if loaded.is_none() {
            self.missing += 1;
        }
        self.cache.insert(path.to_path_buf(), loaded.clone());
        loaded
    }
}

/// The zones for `source`. An error (the instrument cannot be read, or none of its samples
/// could be loaded) is returned as text; it is also remembered for [`error`].
pub fn build_zones(source: &SamplerSource) -> Result<Vec<Zone>, String> {
    let result = match source {
        SamplerSource::Sfz(path) => zones_from_sfz(path),
        SamplerSource::Exs(path) => zones_from_exs(path),
        SamplerSource::SoundFont { path, preset } => path
            .to_str()
            .ok_or_else(|| crate::i18n::tr("This instrument path is not valid text").to_owned())
            .and_then(crate::soundfonts::load)
            .and_then(|bank| bank.sampler_zones(*preset, MAX_TOTAL_FRAMES)),
        SamplerSource::Multisample { path, format } => match format {
            Multisample::Sbk | Multisample::Ebk => sbk::zones(path),
            Multisample::Akp => akai::zones(path, true),
            Multisample::Pgm => akai::zones(path, false),
            Multisample::Xpm => program::zones(path),
            Multisample::Gig => gig::zones(path),
        },
        SamplerSource::Audio { path, root, looped } => zone_from_audio(path, *root, *looped),
    };
    set_error(source.path(), result.as_ref().err().cloned());
    result
}

fn zone_from_audio(path: &Path, root: u8, looped: bool) -> Result<Vec<Zone>, String> {
    let sample = Arc::new(read_sample(path)?);
    let mut zone = Zone::new(sample);
    zone.root_key = root.min(127);
    if looped {
        zone.loop_mode = LoopMode::Continuous;
    }
    // A short fade-out when the key is let go; the Release dial adds to it.
    zone.release = 0.02;
    Ok(vec![zone])
}

fn zones_from_sfz(path: &Path) -> Result<Vec<Zone>, String> {
    let instrument = prowave_sfz::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    let mut loader = Loader::new();
    let mut zones = Vec::new();
    for r in &instrument.regions {
        // SFZ's built-in generators (`*sine`) name no file.
        if r.sample.starts_with('*') {
            continue;
        }
        let Some(sample) = loader.get(&dir.join(&r.sample)) else {
            continue;
        };
        let len = sample.frames.len();
        let mut z = Zone::new(sample);
        z.key_low = r.key_low;
        z.key_high = r.key_high;
        z.vel_low = r.vel_low;
        z.vel_high = r.vel_high;
        z.root_key = r.root_key;
        z.tune_cents = f32::from(r.transpose) * 100.0 + r.tune_cents;
        z.volume_db = r.volume_db;
        z.pan = r.pan_percent / 100.0;
        z.loop_mode = match r.loop_mode {
            prowave_sfz::LoopMode::NoLoop => LoopMode::NoLoop,
            prowave_sfz::LoopMode::OneShot => LoopMode::OneShot,
            prowave_sfz::LoopMode::Continuous => LoopMode::Continuous,
            prowave_sfz::LoopMode::Sustain => LoopMode::Sustain,
        };
        z.loop_start = r.loop_start.map_or(0, |v| v as usize).min(len);
        z.loop_end = r
            .loop_end
            .map_or(len, |v| (v as usize).saturating_add(1))
            .min(len);
        z.attack = r.amp.attack;
        z.hold = r.amp.hold;
        z.decay = r.amp.decay;
        z.sustain = r.amp.sustain;
        z.release = r.amp.release;
        z.seq_length = r.seq_length;
        z.seq_position = r.seq_position;
        z.group = r.group;
        z.off_by = r.off_by;
        zones.push(z);
    }
    finish(zones, &loader, path)
}

fn zones_from_exs(path: &Path) -> Result<Vec<Zone>, String> {
    let instrument = prowave_exs::load(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let dir = path.parent().map_or_else(PathBuf::new, Path::to_path_buf);
    let samples = ExsSampleIndex::build(&dir);
    let mut loader = Loader::new();
    let mut zones = Vec::new();
    for z in &instrument.zones {
        let Some(sample) = z.sample.and_then(|i| instrument.samples.get(i)) else {
            continue;
        };
        if !sample.file_name_is_safe() {
            continue;
        }
        // EXS stores an absolute path of the machine it was made on: look for the file by
        // name under the instrument folder and its sibling `Samples` folder, then fall
        // back to the configured Sound Library.
        let found = samples
            .find(sample)
            .or_else(|| crate::sound_library::resolve_exs_sample(&sample.file_name, &dir));
        let Some(found) = found else {
            loader.missing += 1;
            continue;
        };
        let Some(data) = loader.get(&found) else {
            continue;
        };
        let group = z.group.and_then(|g| instrument.groups.get(g));
        zones.push(exs_zone(z, group, data));
    }
    finish(zones, &loader, path)
}

/// Where an EXS instrument's samples actually live. EXS records the absolute path from
/// the machine that saved it, which says nothing here; kits keep the audio in a
/// `Samples` folder (often beside the `Instruments` folder the `.exs` sits in, nested
/// by drum or articulation). The index walks the instrument folder, its `Samples`
/// folder and the sibling `Samples` folder once, by file name.
struct ExsSampleIndex {
    by_name: HashMap<String, PathBuf>,
    paths: Vec<PathBuf>,
}

impl ExsSampleIndex {
    fn build(dir: &Path) -> Self {
        let mut index = Self {
            by_name: HashMap::new(),
            paths: Vec::new(),
        };
        let mut roots = vec![dir.to_path_buf(), dir.join("Samples")];
        if let Some(parent) = dir.parent() {
            roots.push(parent.join("Samples"));
        }
        let mut seen: Vec<PathBuf> = Vec::new();
        for root in roots {
            if !seen.contains(&root) {
                seen.push(root.clone());
                index.walk(&root, 0);
            }
        }
        index
    }

    fn walk(&mut self, dir: &Path, depth: usize) {
        const MAX_DEPTH: usize = 6;
        const MAX_ENTRIES: usize = 20_000;
        if depth > MAX_DEPTH || self.paths.len() >= MAX_ENTRIES {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            if self.paths.len() >= MAX_ENTRIES {
                return;
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            // AppleDouble sidecars and macOS archive junk are not samples.
            if name.starts_with("._") {
                continue;
            }
            let path = entry.path();
            if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
                if name != "__MACOSX" {
                    self.walk(&path, depth + 1);
                }
            } else if entry.file_type().is_ok_and(|kind| kind.is_file()) {
                self.by_name
                    .entry(name.to_lowercase())
                    .or_insert_with(|| path.clone());
                self.paths.push(path);
            }
        }
    }

    fn find(&self, sample: &prowave_exs::Sample) -> Option<PathBuf> {
        // The author's own absolute path, when it still exists and names this file.
        let stored = Path::new(&sample.file_path);
        if stored.is_file()
            && stored.file_name().is_some_and(|found| {
                found
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&sample.file_name)
            })
        {
            return Some(stored.to_path_buf());
        }
        if let Some(found) = self.by_name.get(&sample.file_name.to_lowercase()) {
            return Some(found.clone());
        }
        // Logic truncates long sample names to `prefix#HASH.ext` in the block; match
        // the prefix and extension against what is actually on disk.
        let (prefix, _) = sample.file_name.split_once('#')?;
        let extension = Path::new(&sample.file_name)
            .extension()
            .map(|ext| ext.to_string_lossy().into_owned())
            .unwrap_or_default();
        let mut candidates: Vec<&PathBuf> = self
            .paths
            .iter()
            .filter(|path| {
                let name = path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                name.starts_with(prefix)
                    && Path::new(&name)
                        .extension()
                        .is_some_and(|ext| ext.to_string_lossy().eq_ignore_ascii_case(&extension))
            })
            .collect();
        candidates.sort();
        candidates.first().map(|path| (*path).clone())
    }
}

/// One EXS zone as a Sampler zone (the sample is already loaded).
fn exs_zone(
    z: &prowave_exs::Zone,
    group: Option<&prowave_exs::Group>,
    sample: Arc<SampleData>,
) -> Zone {
    let len = sample.frames.len();
    let mut out = Zone::new(sample);
    out.key_low = z.key_low;
    out.key_high = z.key_high;
    out.vel_low = z.vel_low;
    out.vel_high = z.vel_high;
    out.root_key = z.root_key;
    out.tune_cents = f32::from(z.coarse_tuning) * 100.0 + f32::from(z.fine_tuning);
    out.volume_db = f32::from(z.volume_adjust);
    out.pan = f32::from(z.pan) / 64.0;
    // Zones that do not follow the keyboard's pitch play every key at the root's pitch.
    out.pitch_track = z.pitch_tracking;
    out.start = (z.sample_start as usize).min(len);
    out.end = if z.sample_end == 0 {
        len
    } else {
        (z.sample_end as usize).min(len)
    };
    if out.end <= out.start {
        out.end = len;
        out.start = 0;
    }
    out.loop_mode = if z.one_shot {
        LoopMode::OneShot
    } else if z.loop_enabled {
        if z.loop_play_to_end_on_release {
            LoopMode::Sustain
        } else {
            LoopMode::Continuous
        }
    } else {
        LoopMode::NoLoop
    };
    out.loop_start = (z.loop_start as usize).min(len);
    out.loop_end = if z.loop_end == 0 {
        out.end
    } else {
        (z.loop_end as usize).saturating_add(1).min(len)
    };
    // An exclusive group is a choke group: a new note cuts the others of its group.
    if let Some(g) = group {
        if g.exclusive > 0 {
            out.group = u32::from(g.exclusive);
            out.off_by = u32::from(g.exclusive);
        }
    }
    out.release = 0.02;
    out
}

/// The zones, or an error saying why there are none.
fn finish(zones: Vec<Zone>, loader: &Loader, path: &Path) -> Result<Vec<Zone>, String> {
    if zones.is_empty() {
        return Err(if loader.missing > 0 {
            format!(
                "{}: none of its {} samples could be loaded",
                path.display(),
                loader.missing
            )
        } else {
            format!("{}: the instrument has no samples", path.display())
        });
    }
    Ok(zones)
}

// ---------------------------------------------------------------------------------------------
// What went wrong, for the Inspector.

fn errors() -> MutexGuard<'static, HashMap<PathBuf, String>> {
    static ERRORS: OnceLock<Mutex<HashMap<PathBuf, String>>> = OnceLock::new();
    ERRORS
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner())
}

fn set_error(path: &Path, error: Option<String>) {
    let mut map = errors();
    match error {
        Some(e) => {
            map.insert(path.to_path_buf(), e);
        }
        None => {
            map.remove(path);
        }
    }
}

/// Why the instrument at `path` could not be loaded the last time it was tried.
pub fn error(path: &Path) -> Option<String> {
    errors().get(path).cloned()
}

/// What the Sampler window draws of a sample: its peaks (folded into [`PREVIEW_PEAKS`] bars)
/// and its length.
pub struct Preview {
    pub sample: Arc<SampleData>,
    pub peaks: Vec<f32>,
    pub frames: usize,
    pub sample_rate: u32,
}

/// The peaks a preview keeps: enough for a window's wave at any width.
pub const PREVIEW_PEAKS: usize = 2048;

/// The most previews kept, so opening many samples does not grow without end.
const PREVIEW_CACHE: usize = 8;

/// The sample at `path`, read once and kept for the window (a few of them; the oldest goes).
pub fn preview(path: &Path) -> Option<Arc<Preview>> {
    static PREVIEWS: OnceLock<Mutex<Vec<(PathBuf, Arc<Preview>)>>> = OnceLock::new();
    let cache = PREVIEWS.get_or_init(|| Mutex::new(Vec::new()));
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, preview)) = cache.iter().find(|(p, _)| p == path) {
        return Some(preview.clone());
    }
    let sample = match read_sample(path) {
        Ok(s) => s,
        Err(e) => {
            tracing::warn!("sampler: {e}");
            return None;
        }
    };
    let frames = sample.frames.len();
    let per = frames.div_ceil(PREVIEW_PEAKS).max(1);
    let peaks = sample
        .frames
        .chunks(per)
        .map(|chunk| {
            chunk
                .iter()
                .fold(0.0f32, |m, f| m.max(f[0].abs().max(f[1].abs())))
        })
        .collect();
    let preview = Arc::new(Preview {
        sample_rate: sample.sample_rate,
        frames,
        peaks,
        sample: Arc::new(sample),
    });
    if cache.len() >= PREVIEW_CACHE {
        cache.remove(0);
    }
    cache.push((path.to_path_buf(), preview.clone()));
    Some(preview)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    fn wav(frames: usize, level: f32) -> Vec<u8> {
        let data = frames as u32 * 4;
        let mut v = b"RIFF".to_vec();
        v.extend_from_slice(&(36 + data).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&3u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&48_000u32.to_le_bytes());
        v.extend_from_slice(&(48_000u32 * 4).to_le_bytes());
        v.extend_from_slice(&4u16.to_le_bytes());
        v.extend_from_slice(&32u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data.to_le_bytes());
        for _ in 0..frames {
            v.extend_from_slice(&level.to_le_bytes());
        }
        v
    }

    fn chunk(id: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let mut out = id.to_vec();
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        if data.len() % 2 != 0 {
            out.push(0);
        }
        out
    }

    fn container(id: &[u8; 4], form: &[u8; 4], chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut data = form.to_vec();
        data.extend(chunks.iter().flatten().copied());
        chunk(id, &data)
    }

    pub(crate) fn keygroup_fixture(dir: &Path) -> SamplerSource {
        std::fs::write(dir.join("Tine.wav"), wav(64, 0.5)).unwrap();
        let path = dir.join("keys.xpm");
        std::fs::write(
            &path,
            r#"<MPCVObject><Program type="Keygroup"><Instruments>
                <Instrument number="0"><LowNote>30</LowNote><HighNote>52</HighNote><Layers>
                <Layer number="0"><SampleName>Tine</SampleName><VelStart>5</VelStart><VelEnd>90</VelEnd>
                <RootNote>44</RootNote><SliceStart>2</SliceStart><SliceEnd>63</SliceEnd>
                <SliceLoop>1</SliceLoop><SliceLoopStart>14</SliceLoopStart><LoopEnd>60</LoopEnd></Layer>
                </Layers></Instrument></Instruments></Program></MPCVObject>"#,
        )
        .unwrap();
        SamplerSource::multisample(path).unwrap()
    }

    #[test]
    fn sampler_fixture_keygroup_and_expression_round_trip_in_project_archive() {
        use crate::model::{Note, Project, SamplerUse};
        use prowave_engine::note_expression::NoteExpression;
        let dir = tempfile::tempdir().unwrap();
        let source = keygroup_fixture(dir.path());
        let mut project = Project::demo();
        let track = &mut project.tracks[0];
        track.sampler = Some(SamplerUse::new(source.clone()));
        let curve = NoteExpression::new([[0, 100, 200, -100], [0, 64, 32, 0], [0, 32, 96, 0]]);
        track.regions[0].notes.push(Note {
            start: 0.0,
            len: 0.5,
            pitch: 43,
            vel: 80,
            expression: curve,
            ..Default::default()
        });
        let saved = crate::project_io::save_project(&project, &dir.path().join("Sampler")).unwrap();
        let (loaded, warnings) =
            crate::project_io::open_project(&saved, &egui::Context::default()).unwrap();
        assert!(warnings.is_empty(), "{warnings:?}");
        let track = &loaded.tracks[0];
        assert_eq!(track.regions[0].notes.last().unwrap().expression, curve);
        let sampler = track.sampler.as_ref().unwrap();
        assert_eq!(sampler.source, source);
        let zones = build_zones(&sampler.source).unwrap();
        assert_eq!(zones.len(), 1);
        let z = &zones[0];
        assert_eq!(
            (z.key_low, z.key_high, z.vel_low, z.vel_high, z.root_key),
            (30, 52, 5, 90, 43)
        );
        assert_eq!((z.start, z.end, z.loop_start, z.loop_end), (2, 63, 14, 60));
        assert_eq!(z.loop_mode, LoopMode::Continuous);
    }

    #[test]
    fn sampler_fixture_soundfont_1_preserves_embedded_pcm_ranges_and_loop() {
        let mut phdr = [0; 76];
        phdr[38 + 24] = 1;
        let mut inst = [0; 44];
        inst[22 + 20] = 1;
        let mut shdr = [0; 32];
        shdr[4] = 16;
        shdr[8] = 2;
        shdr[12] = 12;
        let bank = container(
            b"RIFF",
            b"sfbk",
            &[
                container(b"LIST", b"INFO", &[chunk(b"ifil", &[1, 0, 0, 0])]),
                container(b"LIST", b"sdta", &[chunk(b"smpl", &[0, 64].repeat(16))]),
                container(
                    b"LIST",
                    b"pdta",
                    &[
                        chunk(b"phdr", &phdr),
                        chunk(b"pbag", &[0, 0, 0, 0, 1, 0, 0, 0]),
                        chunk(b"pgen", &[41, 0, 0, 0]),
                        chunk(b"inst", &inst),
                        chunk(b"ibag", &[0, 0, 0, 0, 5, 0, 0, 0]),
                        chunk(
                            b"igen",
                            &[
                                43, 0, 49, 72, 44, 0, 8, 102, 58, 0, 55, 0, 54, 0, 1, 0, 53, 0, 0,
                                0,
                            ],
                        ),
                        chunk(b"shdr", &shdr),
                    ],
                ),
            ],
        );
        let dir = tempfile::tempdir().unwrap();
        for ext in ["sbk", "ebk"] {
            let path = dir.path().join(format!("bank.{ext}"));
            std::fs::write(&path, &bank).unwrap();
            let zones = build_zones(&SamplerSource::multisample(path).unwrap()).unwrap();
            assert_eq!(zones.len(), 1);
            let z = &zones[0];
            assert_eq!(
                (z.key_low, z.key_high, z.vel_low, z.vel_high, z.root_key),
                (49, 72, 8, 102, 55)
            );
            assert_eq!(
                (z.loop_mode, z.loop_start, z.loop_end),
                (LoopMode::Continuous, 2, 12)
            );
            assert_eq!(z.sample.frames[0], [0.5, 0.5]);
        }
    }

    #[test]
    fn sampler_fixture_akai_programs_map_keys_pads_and_linked_sample_loops() {
        let dir = tempfile::tempdir().unwrap();
        let mut audio = wav(64, 0.5);
        let mut smpl = [0; 60];
        smpl[12] = 55;
        smpl[28] = 1;
        smpl[44] = 4;
        smpl[48] = 30;
        audio.extend_from_slice(&chunk(b"smpl", &smpl));
        let size = (audio.len() as u32 - 8).to_le_bytes();
        audio[4..8].copy_from_slice(&size);
        let sample = dir.path().join("Pulse.WAV");
        std::fs::write(&sample, audio).unwrap();

        let mut kloc = [0; 16];
        kloc[4..6].copy_from_slice(&[40, 59]);
        let mut layer = [0; 46];
        layer[..7].copy_from_slice(&[1, 5, b'p', b'u', b'l', b's', b'e']);
        layer[34..36].copy_from_slice(&[1, 63]);
        layer[40] = 3;
        layer[43] = 1;
        let low = chunk(b"zone", &layer);
        layer[34..36].copy_from_slice(&[64, 127]);
        let high = chunk(b"zone", &layer);
        let riff = container(
            b"RIFF",
            b"APRG",
            &[
                chunk(b"prg ", &[0, 0, 1]),
                chunk(b"kgrp", &[chunk(b"kloc", &kloc), low, high].concat()),
            ],
        );
        let path = dir.path().join("lead.akp");
        std::fs::write(&path, riff).unwrap();
        let source = SamplerSource::multisample(path).unwrap();
        let zones = build_zones(&source).unwrap();
        assert_eq!(zones.len(), 2);
        let z = &zones[0];
        assert_eq!(
            (z.key_low, z.key_high, z.vel_high, zones[1].vel_low),
            (40, 59, 63, 64)
        );
        assert_eq!(
            (z.root_key, z.loop_mode, z.loop_start, z.loop_end),
            (55, LoopMode::Sustain, 4, 31)
        );
        assert!(Arc::ptr_eq(&z.sample, &zones[1].sample));

        let mut pad = vec![0; 0x2a04];
        pad[..2].copy_from_slice(&0x2a04u16.to_le_bytes());
        pad[4..20].copy_from_slice(b"MPC1000 PGM 1.00");
        pad[24..29].copy_from_slice(b"Pulse");
        pad[24 + 17..24 + 20].copy_from_slice(&[100, 30, 90]);
        pad[24 + 0x8f] = 100;
        pad[24 + 0x90] = 50;
        pad[0x2918] = 43;
        let path = dir.path().join("kit.pgm");
        std::fs::write(&path, &pad).unwrap();
        let pads = SamplerSource::multisample(path.clone()).unwrap();
        let zones = build_zones(&pads).unwrap();
        assert_eq!(zones.len(), 1);
        let z = &zones[0];
        assert_eq!(
            (z.key_low, z.key_high, z.vel_low, z.vel_high, z.loop_mode),
            (43, 43, 30, 90, LoopMode::OneShot)
        );
        assert!(!z.pitch_track);

        std::fs::remove_file(sample).unwrap();
        assert!(build_zones(&source)
            .unwrap_err()
            .contains("missing program sample"));
        std::fs::write(path, &pad[..pad.len() - 1]).unwrap();
        assert!(build_zones(&pads).is_err());
    }

    #[test]
    fn sampler_fixture_gig_velocity_dimension_uses_one_pcm_wave_with_forward_loop() {
        let mut fmt = [0u8; 16];
        fmt[..4].copy_from_slice(&[1, 0, 1, 0]);
        fmt[4..8].copy_from_slice(&44_100u32.to_le_bytes());
        fmt[8..12].copy_from_slice(&88_200u32.to_le_bytes());
        fmt[12..].copy_from_slice(&[2, 0, 16, 0]);
        let mut setup = [0; 36];
        setup[0] = 20;
        setup[4] = 52;
        setup[16] = 1;
        setup[20] = 16;
        setup[28] = 2;
        setup[32] = 7;
        let wave = container(
            b"LIST",
            b"wave",
            &[chunk(b"fmt ", &fmt), chunk(b"data", &[0, 32].repeat(16))],
        );
        let mut link = [0; 172];
        link[0] = 2;
        link[4..8].copy_from_slice(&[0x82, 1, 0, 0]);
        let mut env = [0; 125];
        env[124] = 79;
        let low = container(
            b"LIST",
            b"3ewl",
            &[chunk(b"wsmp", &setup), chunk(b"3ewa", &env)],
        );
        let high = container(b"LIST", b"3ewl", &[chunk(b"wsmp", &setup)]);
        let region = container(
            b"LIST",
            b"rgn2",
            &[
                chunk(b"rgnh", &[42, 0, 70, 0, 1, 0, 127, 0, 0, 0, 0, 0]),
                chunk(b"3lnk", &link),
                container(b"LIST", b"3prg", &[low, high]),
            ],
        );
        let inst = container(b"LIST", b"ins ", &[container(b"LIST", b"lrgn", &[region])]);
        let bytes = container(
            b"RIFF",
            b"DLS ",
            &[
                chunk(b"ptbl", &[8, 0, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0]),
                container(b"LIST", b"wvpl", &[wave]),
                container(b"LIST", b"lins", &[inst]),
            ],
        );
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("strings.gig");
        std::fs::write(&path, bytes).unwrap();
        let zones = build_zones(&SamplerSource::multisample(path).unwrap()).unwrap();
        assert_eq!(zones.len(), 2);
        assert_eq!((zones[0].vel_high, zones[1].vel_low), (79, 80));
        assert!(Arc::ptr_eq(&zones[0].sample, &zones[1].sample));
        let z = &zones[1];
        assert_eq!(
            (z.key_low, z.key_high, z.root_key, z.loop_start, z.loop_end),
            (42, 70, 52, 2, 9)
        );
        assert_eq!(z.sample.frames[0], [0.25, 0.25]);
    }

    #[test]
    fn an_audio_file_becomes_one_zone_on_every_key_rooted_where_asked() {
        let dir = tempfile::tempdir().expect("temp dir");
        let file = dir.path().join("pad.wav");
        std::fs::write(&file, wav(4_800, 0.5)).expect("write");
        let zones = build_zones(&SamplerSource::Audio {
            path: file.clone(),
            root: 48,
            looped: true,
        })
        .expect("zones");
        assert_eq!(zones.len(), 1);
        let z = &zones[0];
        assert_eq!(
            (z.key_low, z.key_high, z.vel_low, z.vel_high),
            (0, 127, 0, 127)
        );
        assert_eq!(z.root_key, 48);
        assert_eq!(z.loop_mode, LoopMode::Continuous);
        let plain = build_zones(&SamplerSource::Audio {
            path: file,
            root: 200,
            looped: false,
        })
        .expect("zones");
        assert_eq!(
            plain[0].root_key, 127,
            "a root past the keyboard is the top key"
        );
        assert_eq!(plain[0].loop_mode, LoopMode::NoLoop);
        // A file that is not audio is an error, remembered for the Inspector.
        let junk = dir.path().join("junk.wav");
        std::fs::write(&junk, b"no").expect("write");
        let src = SamplerSource::Audio {
            path: junk.clone(),
            root: 60,
            looped: false,
        };
        assert!(build_zones(&src).is_err());
        assert!(error(&junk).is_some());
    }

    #[test]
    fn an_sfz_instrument_becomes_zones_with_its_ranges_loops_envelope_and_round_robin() {
        let dir = tempfile::tempdir().expect("temp dir");
        std::fs::write(dir.path().join("a.wav"), wav(4_800, 0.4)).expect("write");
        std::fs::write(dir.path().join("b.wav"), wav(2_400, 0.2)).expect("write");
        let sfz = "<group> ampeg_attack=0.1 ampeg_release=0.5 seq_length=2\n\
                   <region> sample=a.wav lokey=36 hikey=47 pitch_keycenter=40 transpose=2 tune=10 \
                   volume=-3 pan=-50 loop_mode=loop_sustain loop_start=100 loop_end=999 seq_position=1\n\
                   <region> sample=a.wav lokey=36 hikey=47 pitch_keycenter=40 seq_position=2\n\
                   <region> sample=b.wav key=60 lovel=80 loop_mode=one_shot group=3 off_by=4\n\
                   <region> sample=*sine key=70\n\
                   <region> sample=missing.wav key=71\n";
        let path = dir.path().join("kit.sfz");
        std::fs::write(&path, sfz).expect("write");
        let zones = build_zones(&SamplerSource::Sfz(path)).expect("zones");
        assert_eq!(
            zones.len(),
            3,
            "the generator and the missing sample are skipped"
        );
        let z = &zones[0];
        assert_eq!((z.key_low, z.key_high, z.root_key), (36, 47, 40));
        assert_eq!(
            z.tune_cents, 210.0,
            "transpose 2 semitones and tune 10 cents"
        );
        assert_eq!((z.volume_db, z.pan), (-3.0, -0.5));
        assert_eq!(z.loop_mode, LoopMode::Sustain);
        assert_eq!(
            (z.loop_start, z.loop_end),
            (100, 1000),
            "SFZ's loop_end is the last frame"
        );
        assert_eq!((z.attack, z.release), (0.1, 0.5));
        assert_eq!((z.seq_length, z.seq_position), (2, 1));
        assert_eq!(zones[1].seq_position, 2);
        assert!(
            std::sync::Arc::ptr_eq(&zones[0].sample, &zones[1].sample),
            "one decode for a sample used twice"
        );
        let drum = &zones[2];
        assert_eq!(
            (drum.vel_low, drum.loop_mode, drum.group, drum.off_by),
            (80, LoopMode::OneShot, 3, 4)
        );
        // Nothing loadable is an error that says why.
        let empty = dir.path().join("empty.sfz");
        std::fs::write(&empty, "<region> sample=nothing.wav key=60\n").expect("write");
        let e = build_zones(&SamplerSource::Sfz(empty)).unwrap_err();
        assert!(e.contains("none of its"), "{e}");
        // An instrument that leaves its folder is refused by the reader.
        let sneaky = dir.path().join("sneaky.sfz");
        std::fs::write(&sneaky, "<region> sample=../../etc/passwd key=60\n").expect("write");
        assert!(build_zones(&SamplerSource::Sfz(sneaky)).is_err());
        assert!(build_zones(&SamplerSource::Sfz(dir.path().join("none.sfz"))).is_err());
    }

    fn exs_zone_literal() -> prowave_exs::Zone {
        prowave_exs::Zone {
            key_low: 36,
            key_high: 72,
            vel_low: 1,
            vel_high: 127,
            root_key: 48,
            fine_tuning: 12,
            coarse_tuning: -2,
            pan: 32,
            volume_adjust: -6,
            one_shot: false,
            pitch_tracking: true,
            reverse: false,
            sample_start: 100,
            sample_end: 0,
            loop_start: 10,
            loop_end: 50,
            loop_enabled: true,
            loop_equal_power: false,
            loop_play_to_end_on_release: false,
            loop_direction: prowave_exs::LoopDirection::Forward,
            group: Some(0),
            sample: Some(0),
        }
    }

    #[test]
    fn an_exs_zone_maps_its_tuning_pan_loop_trim_and_exclusive_group() {
        let sample = Arc::new(SampleData::new(vec![[0.1, 0.1]; 1000], 48_000));
        let group = prowave_exs::Group {
            volume: 0,
            pan: 0,
            polyphony: 0,
            exclusive: 5,
            vel_low: 0,
            vel_high: 127,
            release_trigger_time: 0,
            round_robin_position: None,
            start_note: 0,
            end_note: 127,
        };
        let z = exs_zone(&exs_zone_literal(), Some(&group), sample.clone());
        assert_eq!((z.key_low, z.key_high, z.root_key), (36, 72, 48));
        assert_eq!(z.tune_cents, -188.0, "-2 semitones and +12 cents");
        assert_eq!((z.volume_db, z.pan), (-6.0, 0.5));
        assert_eq!(
            (z.start, z.end),
            (100, 1000),
            "an end of 0 is the whole sample"
        );
        assert_eq!(z.loop_mode, LoopMode::Continuous);
        assert_eq!((z.loop_start, z.loop_end), (10, 51));
        assert_eq!((z.group, z.off_by), (5, 5));
        assert!(z.pitch_track);
        // One-shot and play-to-end-on-release; a bad trim falls back to the whole sample.
        let mut odd = exs_zone_literal();
        odd.one_shot = true;
        odd.sample_start = 900;
        odd.sample_end = 20;
        let o = exs_zone(&odd, None, sample.clone());
        assert_eq!(o.loop_mode, LoopMode::OneShot);
        assert_eq!((o.start, o.end), (0, 1000));
        assert_eq!((o.group, o.off_by), (0, 0));
        let mut tail = exs_zone_literal();
        tail.loop_play_to_end_on_release = true;
        assert_eq!(exs_zone(&tail, None, sample).loop_mode, LoopMode::Sustain);
    }

    #[test]
    fn a_missing_exs_is_an_error_and_names_come_from_the_file() {
        let dir = tempfile::tempdir().expect("temp dir");
        assert!(build_zones(&SamplerSource::Exs(dir.path().join("none.exs"))).is_err());
        let junk = dir.path().join("junk.exs");
        std::fs::write(&junk, b"this is not an exs file at all").expect("write");
        assert!(build_zones(&SamplerSource::Exs(junk.clone())).is_err());
        let src = SamplerSource::Exs(junk);
        assert_eq!(src.name(), "junk.exs");
        assert_eq!(src.kind(), "exs");
        assert_eq!(SamplerSource::Sfz("/x/a.sfz".into()).kind(), "sfz");
    }

    #[test]
    fn an_sfz_instrument_plays_end_to_end_through_the_sampler_at_the_right_pitch() {
        use prowave_engine::sampler::{defaults, Sampler};
        let dir = tempfile::tempdir().expect("temp dir");
        // A 440 Hz sine, 1 second at 48 kHz, as the sample of the instrument.
        let mut data = Vec::new();
        for i in 0..48_000 {
            let v = (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.8;
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut w = wav(0, 0.0);
        w.truncate(44);
        w[4..8].copy_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w[40..44].copy_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        std::fs::write(dir.path().join("tone.wav"), w).expect("write");
        let path = dir.path().join("tone.sfz");
        std::fs::write(
            &path,
            "<region> sample=tone.wav pitch_keycenter=69 lokey=0 hikey=127\n",
        )
        .expect("write");
        let zones = build_zones(&SamplerSource::Sfz(path)).expect("zones");
        let mut sampler = Sampler::new(zones, 48_000.0, defaults());
        sampler.note_on(81, 100); // an octave above the root
        let x: Vec<f32> = (0..24_000).map(|_| sampler.render().0).collect();
        // Count rising zero crossings: 880 Hz over 0.5 s is about 440 cycles.
        let cycles = x[2_000..]
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count() as f32
            / (22_000.0 / 48_000.0);
        assert!((cycles - 880.0).abs() < 12.0, "{cycles} Hz");
    }

    #[test]
    fn an_exs_instrument_plays_end_to_end_through_the_sampler_with_sound_library_resolution() {
        use prowave_engine::sampler::{defaults, Sampler};
        let dir = tempfile::tempdir().expect("temp dir");
        let samples_dir = dir.path().join("Samples");
        std::fs::create_dir_all(&samples_dir).expect("create dir");

        // Generate 440 Hz sine wave
        let mut data = Vec::new();
        for i in 0..48_000 {
            let v = (std::f32::consts::TAU * 440.0 * i as f32 / 48_000.0).sin() * 0.8;
            data.extend_from_slice(&v.to_le_bytes());
        }
        let mut w = wav(0, 0.0);
        w.truncate(44);
        w[4..8].copy_from_slice(&(36 + data.len() as u32).to_le_bytes());
        w[40..44].copy_from_slice(&(data.len() as u32).to_le_bytes());
        w.extend_from_slice(&data);
        std::fs::write(samples_dir.join("tone.wav"), w).expect("write");

        // Build a synthetic EXS file
        let mut exs = Vec::new();
        let make_block = |sig: u32, name: &str, data: &[u8]| -> Vec<u8> {
            let mut h = vec![0u8; 84];
            h[0..4].copy_from_slice(&sig.to_le_bytes());
            h[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
            h[8..12].copy_from_slice(&1u32.to_le_bytes());
            let n = name.as_bytes();
            h[20..20 + n.len().min(63)].copy_from_slice(&n[..n.len().min(63)]);
            h.extend_from_slice(data);
            h
        };

        // Header block
        exs.extend(make_block(0x0000_0101, "TestEXS", &[]));

        // Zone block (96 bytes)
        let mut z = vec![0u8; 96];
        z[1] = 69; // root key A4
        z[6] = 0; // key low
        z[7] = 127; // key high
        z[9] = 0; // vel low
        z[10] = 127; // vel high
        z[16..20].copy_from_slice(&48000u32.to_le_bytes()); // sample end
        z[92..96].copy_from_slice(&0u32.to_le_bytes()); // sample index 0
        exs.extend(make_block(0x0100_0101, "zone", &z));

        // Sample block (592 bytes)
        let mut s = vec![0u8; 592];
        s[4..8].copy_from_slice(&48000u32.to_le_bytes()); // length
        s[8..12].copy_from_slice(&48000u32.to_le_bytes()); // sample rate
        s[12..16].copy_from_slice(&24u32.to_le_bytes()); // bit depth
        s[16..20].copy_from_slice(&1u32.to_le_bytes()); // channels
        s[28..32].copy_from_slice(b"WAVE");
        let name = b"tone.wav";
        s[336..336 + name.len()].copy_from_slice(name);
        exs.extend(make_block(0x0300_0101, "sample", &s));

        let exs_path = dir.path().join("test.exs");
        std::fs::write(&exs_path, exs).expect("write exs");

        let zones = build_zones(&SamplerSource::Exs(exs_path)).expect("load exs");
        assert_eq!(zones.len(), 1);
        assert_eq!(zones[0].root_key, 69);

        let mut sampler = Sampler::new(zones, 48_000.0, defaults());
        sampler.note_on(81, 100); // 880 Hz
        let x: Vec<f32> = (0..24_000)
            .map(|_| assert_no_alloc::assert_no_alloc(|| sampler.render().0))
            .collect();

        let cycles = x[2_000..]
            .windows(2)
            .filter(|w| w[0] <= 0.0 && w[1] > 0.0)
            .count() as f32
            / (22_000.0 / 48_000.0);
        assert!((cycles - 880.0).abs() < 12.0, "{cycles} Hz");
    }
    /// A minimal strict-magic EXS file naming one sample, for resolver tests.
    fn exs_bytes(file_name: &str) -> Vec<u8> {
        fn block(type_byte: u8, name: &str, data: &[u8]) -> Vec<u8> {
            let mut header = [0u8; 84];
            header[0] = 1;
            header[1] = 1;
            header[3] = type_byte;
            header[4..8].copy_from_slice(&(data.len() as u32).to_le_bytes());
            header[16..20].copy_from_slice(b"TBOS");
            let name = name.as_bytes();
            let len = name.len().min(63);
            header[20..20 + len].copy_from_slice(&name[..len]);
            let mut out = header.to_vec();
            out.extend_from_slice(data);
            out
        }
        let mut zone = vec![0u8; 96];
        zone[9] = 1;
        zone[10] = 127;
        let mut sample = vec![0u8; 592];
        sample[4..8].copy_from_slice(&4_800u32.to_le_bytes());
        sample[8..12].copy_from_slice(&48_000u32.to_le_bytes());
        sample[12..16].copy_from_slice(&16u32.to_le_bytes());
        sample[16..20].copy_from_slice(&1u32.to_le_bytes());
        sample[28..32].copy_from_slice(b"WAVE");
        let stored = format!("/Users/author/Samples/{file_name}");
        sample[80..80 + stored.len()].copy_from_slice(stored.as_bytes());
        sample[336..336 + file_name.len()].copy_from_slice(file_name.as_bytes());
        let mut bytes = block(0x00, "Kit", &[0u8; 88]);
        bytes.extend_from_slice(&block(0x01, file_name, &zone));
        bytes.extend_from_slice(&block(0x03, file_name, &sample));
        bytes
    }

    #[test]
    fn exs_samples_are_found_in_the_sibling_samples_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        // Instruments/kit.exs, Samples/<nested>/Kick.wav.
        let instruments = dir.path().join("Instruments");
        let nested = dir.path().join("Samples/Kick (SN)/Deep");
        std::fs::create_dir_all(&instruments).expect("instruments dir");
        std::fs::create_dir_all(&nested).expect("samples dir");
        std::fs::write(nested.join("Kick.wav"), wav(4_800, 0.5)).expect("write kick");
        let kit = instruments.join("kit.exs");
        std::fs::write(&kit, exs_bytes("Kick.wav")).expect("write kit");
        let zones = build_zones(&SamplerSource::Exs(kit)).expect("zones");
        assert_eq!(zones.len(), 1, "the nested sibling Samples file is found");
    }

    #[test]
    fn exs_truncated_sample_names_match_by_prefix() {
        let dir = tempfile::tempdir().expect("temp dir");
        let samples = dir.path().join("Samples");
        std::fs::create_dir_all(&samples).expect("samples dir");
        std::fs::write(samples.join("Piano_Long_Name#A1B2C3.wav"), wav(4_800, 0.5))
            .expect("write sample");
        let kit = dir.path().join("kit.exs");
        std::fs::write(&kit, exs_bytes("Piano_Long#FF00FF.wav")).expect("write kit");
        let zones = build_zones(&SamplerSource::Exs(kit)).expect("zones");
        assert_eq!(
            zones.len(),
            1,
            "the truncated #HASH name is matched by prefix"
        );
    }

    #[test]
    fn an_sfz_sample_path_with_backslash_and_unquoted_space_loads() {
        let dir = tempfile::tempdir().expect("temp dir");
        let samples = dir.path().join("samples");
        std::fs::create_dir_all(&samples).expect("samples dir");
        std::fs::write(samples.join("wurly_el_piano up32_b0.wav"), wav(4_800, 0.5))
            .expect("write sample");
        let path = dir.path().join("Wurlitzer.sfz");
        std::fs::write(
            &path,
            "<region>\nsample=samples\\wurly_el_piano up32_b0.wav\nlokey=33 hikey=35\n",
        )
        .expect("write kit");
        let zones = build_zones(&SamplerSource::Sfz(path)).expect("zones");
        assert_eq!(zones.len(), 1, "the backslash-and-space sample is found");
    }

    #[test]
    fn an_sfz_instrument_finds_samples_in_a_sibling_folder() {
        let dir = tempfile::tempdir().expect("temp dir");
        let instruments = dir.path().join("Instruments");
        let samples = dir.path().join("Samples");
        std::fs::create_dir_all(&instruments).expect("instruments dir");
        std::fs::create_dir_all(&samples).expect("samples dir");
        std::fs::write(samples.join("Kick.wav"), wav(4_800, 0.5)).expect("write kick");
        let path = instruments.join("kit.sfz");
        std::fs::write(
            &path,
            "<control> default_path=..\\Samples\\ <region> sample=Kick.wav key=36\n",
        )
        .expect("write kit");
        let zones = build_zones(&SamplerSource::Sfz(path)).expect("zones");
        assert_eq!(zones.len(), 1, "the sibling Samples file is found");
    }
}
