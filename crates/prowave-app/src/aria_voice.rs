//! OpenUtau-compatible voicebank metadata and offline rendering for Aria.
//!
//! The voicebank formats and render snapshots follow `stakira/OpenUtau` (MIT License;
//! Copyright (c) 2014 StAkira / OpenUtau contributors) and `cadencii/cadencii`
//! (`UtauVoiceDB`, kbinani, GPL-3.0).
//!
//! Workers resolve aliases, resample each phoneme, and stitch the phrase for playback.
use prowave_project::aria::{NoteData, Parameter, Phonemizer, Settings, Tempo};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{self, Read};
use std::num::NonZeroU32;
use std::ops::RangeInclusive;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;

#[path = "aria_phoneme.rs"]
mod phoneme;
#[path = "aria_render.rs"]
mod worker;

pub const RATE: u32 = 48_000;
pub const MAX_LYRIC_CHARS: usize = 20_000;
const MAX_METADATA_BYTES: u64 = 4 * 1024 * 1024;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct AriaPart {
    pub voicebank: Option<PathBuf>,
    pub legacy_lyrics: String,
    pub rendered: Option<u64>,
    pub settings: Settings,
    pub source_tempos: Vec<Tempo>,
    pub note_data: BTreeMap<NonZeroU32, Arc<NoteData>>,
}

impl AriaPart {
    pub fn insert_data(&mut self, data: Arc<NoteData>) -> NonZeroU32 {
        let next = self
            .note_data
            .last_key_value()
            .and_then(|(id, _)| id.checked_add(1))
            .unwrap_or_else(|| {
                (1..=u32::MAX)
                    .filter_map(NonZeroU32::new)
                    .find(|id| !self.note_data.contains_key(id))
                    .expect("Aria note data indices fit in 32 bits")
            });
        self.note_data.insert(next, data);
        next
    }

    pub fn data(&self, note: &crate::model::Note) -> Option<&NoteData> {
        self.note_data.get(&note.aria_id?).map(Arc::as_ref)
    }

    pub fn retain_notes(&mut self, notes: &[crate::model::Note]) {
        let ids: BTreeSet<_> = notes.iter().filter_map(|n| n.aria_id).collect();
        self.note_data.retain(|id, _| ids.contains(id));
    }
}

#[derive(Clone, Debug, Default)]
pub struct AriaNote {
    pub start: f64,
    pub duration: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub lyric: String,
    pub phoneme: String,
    pub voice_color: Option<String>,
    pub expression_defaults: [Option<f32>; 4],
    pub data: Option<Arc<NoteData>>,
    pub phonemizer: Phonemizer,
    pub tempo: f32,
}

impl AriaNote {
    fn value(&self, parameter: Parameter, progress: f32) -> f32 {
        let base = if parameter == Parameter::Velocity {
            f32::from(self.velocity)
        } else {
            parameter
                .expression_index()
                .and_then(|i| self.expression_defaults[i])
                .unwrap_or_else(|| parameter.default_value())
        };
        self.data.as_ref().map_or_else(
            || parameter.clamp(base),
            |d| d.value(parameter, progress, base),
        )
    }

    fn has_curve(&self, parameter: Parameter) -> bool {
        self.data
            .as_ref()
            .is_some_and(|d| !d.points(parameter).is_empty())
    }

    fn cents(&self, progress: f32) -> f32 {
        self.data
            .as_ref()
            .map_or(0.0, |d| d.cents(progress, self.duration as f32))
    }

    fn vibrato_gain(&self, progress: f32) -> f32 {
        self.data
            .as_ref()
            .map_or(1.0, |d| d.vibrato.gain(progress, self.duration as f32))
    }

    pub(crate) fn consonant_velocity(&self) -> f32 {
        self.data
            .as_ref()
            .and_then(|d| d.consonant_velocity)
            .unwrap_or_else(|| self.value(Parameter::Velocity, 0.0))
            .clamp(0.0, 200.0)
    }

    /// How far the consonant velocity stretches the `oto.ini` preutterance and overlap.
    pub(crate) fn stretch_scale(&self) -> f64 {
        2.0_f64.powf(1.0 - f64::from(self.consonant_velocity()) / 100.0)
    }

    /// The note's preutterance and overlap in milliseconds before consonant stretching.
    fn timing_base(&self, oto: &OtoEntry) -> (f64, f64) {
        let data = self.data.as_deref();
        (
            data.and_then(|d| d.preutterance)
                .map_or(oto.preutterance, f64::from),
            data.and_then(|d| d.overlap).map_or(oto.overlap, f64::from),
        )
    }

    fn tempo(&self) -> f32 {
        if (1.0..=1000.0).contains(&self.tempo) {
            self.tempo
        } else {
            120.0
        }
    }

    fn modulation(&self) -> f32 {
        self.data
            .as_ref()
            .and_then(|d| d.modulation)
            .unwrap_or(0.0)
            .clamp(0.0, 100.0)
    }
}

pub fn midi_name(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(pitch % 12)],
        i16::from(pitch / 12) - 1
    )
}

#[derive(Clone, Debug, Default, serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct Resampler {
    pub executable: Option<PathBuf>,
    pub flags: String,
}

#[derive(Debug)]
pub struct OtoEntry {
    wav: PathBuf,
    offset: f64,
    consonant: f64,
    cutoff: f64,
    preutterance: f64,
    overlap: f64,
}

impl OtoEntry {
    fn hash_into(&self, hash: &mut impl Hasher) {
        self.wav.hash(hash);
        [
            self.offset,
            self.consonant,
            self.cutoff,
            self.preutterance,
            self.overlap,
        ]
        .map(f64::to_bits)
        .hash(hash);
    }
}

/// A voicebank alias prefix/suffix and the MIDI note range where they apply.
#[derive(Debug, serde::Deserialize)]
pub struct VoiceColor {
    color: Option<String>,
    prefix: Option<String>,
    suffix: Option<String>,
    #[serde(default, deserialize_with = "deserialize_tone_ranges")]
    tone_ranges: Vec<RangeInclusive<u8>>,
}

impl VoiceColor {
    fn matches(&self, color: &str, pitch: u8) -> bool {
        self.color.as_deref().unwrap_or_default() == color
            && (self.tone_ranges.is_empty()
                || self.tone_ranges.iter().any(|range| range.contains(&pitch)))
    }
}

#[derive(Default, serde::Deserialize)]
struct CharacterConfig {
    name: Option<String>,
    author: Option<String>,
    version: Option<serde_json::Value>,
    image: Option<String>,
    portrait: Option<String>,
    text_file_encoding: Option<String>,
    subbanks: Option<Vec<VoiceColor>>,
}

/// OpenUTAU DiffSinger voicebank configuration (`dsconfig.yaml`).
#[derive(Clone, Debug, Default, PartialEq, serde::Deserialize)]
#[serde(default)]
pub struct DiffSingerConfig {
    pub acoustic: String,
    pub vocoder: String,
    pub variance: Option<String>,
    pub dur: Option<String>,
    pub phonemes: String,
    pub sample_rate: u32,
    pub hop_size: u32,
    pub win_size: u32,
    pub num_mel_bins: u32,
    pub speakers: Vec<String>,
}

impl DiffSingerConfig {
    pub fn parse_yaml(text: &str) -> Result<Self, String> {
        let cfg: Option<Self> = serde_saphyr::from_str(text).map_err(|e| e.to_string())?;
        let mut cfg = cfg.unwrap_or_default();
        if cfg.sample_rate == 0 {
            cfg.sample_rate = 44_100;
        }
        if cfg.hop_size == 0 {
            cfg.hop_size = 512;
        }
        if cfg.win_size == 0 {
            cfg.win_size = 2048;
        }
        if cfg.num_mel_bins == 0 {
            cfg.num_mel_bins = 128;
        }
        Ok(cfg)
    }
}

#[derive(Debug)]
pub struct Voicebank {
    pub name: String,
    pub author: String,
    pub version: String,
    pub image: Option<PathBuf>,
    pub diffsinger: Option<DiffSingerConfig>,
    subbanks: Vec<VoiceColor>,
    aliases: BTreeMap<String, OtoEntry>,
    arpasing: BTreeMap<String, Vec<String>>,
    revision: u64,
}

impl Voicebank {
    pub fn load(dir: &Path) -> Result<Self, String> {
        let root = dir
            .canonicalize()
            .map_err(|e| format!("{}: {e}", dir.display()))?;
        let yaml = root.join("character.yaml");
        let yaml_text = read_optional_metadata(&yaml)?
            .map(|bytes| decode_text(&yaml, &bytes, Some(encoding_rs::UTF_8)))
            .transpose()?;
        let config: CharacterConfig = match &yaml_text {
            Some(text) => serde_saphyr::from_str::<Option<CharacterConfig>>(text)
                .map_err(|e| format!("{}: {e}", yaml.display()))?
                .unwrap_or_default(),
            None => CharacterConfig::default(),
        };
        let encoding = config
            .text_file_encoding
            .as_deref()
            .map(|label| parse_encoding(&yaml, label))
            .transpose()?;
        let mut bank = Self {
            name: root
                .file_name()
                .unwrap_or(root.as_os_str())
                .to_string_lossy()
                .into_owned(),
            author: String::new(),
            version: String::new(),
            image: None,
            diffsinger: None,
            subbanks: config.subbanks.unwrap_or_default(),
            aliases: BTreeMap::new(),
            arpasing: phoneme::dictionary(&root)?,
            revision: 0,
        };
        let character = root.join("character.txt");
        if let Some(bytes) = read_optional_metadata(&character)? {
            for line in decode_text(&character, &bytes, encoding)?.lines() {
                let Some((key, value)) = line.split_once('=') else {
                    continue;
                };
                let value = value.trim();
                match key.trim().to_ascii_lowercase().as_str() {
                    "name" if !value.is_empty() => bank.name = value.to_owned(),
                    "author" => bank.author = value.to_owned(),
                    "version" => bank.version = value.to_owned(),
                    "image" if !value.is_empty() => {
                        bank.image = relative_asset(value).map(|p| root.join(p))
                    }
                    _ => {}
                }
            }
        }
        if let Some(name) = config.name.filter(|name| !name.trim().is_empty()) {
            bank.name = name;
        }
        if let Some(author) = config.author {
            bank.author = author;
        }
        match config.version {
            Some(serde_json::Value::String(value)) => bank.version = value,
            Some(serde_json::Value::Number(value)) => bank.version = value.to_string(),
            _ => {}
        }
        if let Some(image) = config.portrait.or(config.image) {
            bank.image = relative_asset(&image).map(|p| root.join(p));
        }

        let ds_path = root.join("dsconfig.yaml");
        let ds_bytes = read_optional_metadata(&ds_path)?;
        let ds_text = ds_bytes
            .as_deref()
            .map(|b| decode_text(&ds_path, b, Some(encoding_rs::UTF_8)))
            .transpose()?;
        if let Some(ref text) = ds_text {
            let ds_cfg = DiffSingerConfig::parse_yaml(text)
                .map_err(|e| format!("{}: {e}", ds_path.display()))?;
            bank.diffsinger = Some(ds_cfg);
        }

        let mut files = Vec::new();
        find_otos(&root, &mut files, 0).map_err(|e| format!("{}: {e}", root.display()))?;
        files.sort();
        let mut hash = DefaultHasher::new();
        if let Some(ref text) = ds_text {
            text.hash(&mut hash);
        }
        root.hash(&mut hash);
        yaml_text.hash(&mut hash);
        bank.arpasing.hash(&mut hash);
        Self::load_prefix_maps(&root, encoding, &mut bank.subbanks, &mut hash)?;
        for ini in files {
            let bytes = read_metadata(&ini)?;
            let declared = oto_charset(&ini, &bytes)?;
            let text = decode_text(&ini, &bytes, declared.or(encoding))?;
            ini.hash(&mut hash);
            let parent = ini.parent().unwrap_or(&root);
            for (idx, line) in text.lines().enumerate() {
                let line = line.trim();
                if line.is_empty() || line.starts_with([';', '#']) {
                    continue;
                }
                match parse_oto(line, &root, parent) {
                    Ok((alias, oto)) => {
                        alias.hash(&mut hash);
                        oto.hash_into(&mut hash);
                        if let Ok(meta) = fs::metadata(&oto.wav) {
                            meta.len().hash(&mut hash);
                            meta.modified().ok().hash(&mut hash);
                        }
                        bank.aliases.entry(alias).or_insert(oto);
                    }
                    Err(message) => tracing::warn!("{}:{}: {message}", ini.display(), idx + 1),
                }
            }
        }
        if bank.aliases.is_empty() && bank.diffsinger.is_none() {
            return Err(format!("{}: no usable oto.ini entries", root.display()));
        }
        bank.revision = hash.finish();
        Ok(bank)
    }

    pub fn aliases(&self) -> impl ExactSizeIterator<Item = &str> {
        self.aliases.keys().map(String::as_str)
    }

    pub fn subbank_count(&self) -> usize {
        self.subbanks
            .iter()
            .map(|bank| {
                (
                    bank.color.as_deref().unwrap_or_default(),
                    bank.prefix.as_deref().unwrap_or_default(),
                    bank.suffix.as_deref().unwrap_or_default(),
                )
            })
            .collect::<BTreeSet<_>>()
            .len()
    }

    pub fn preview_note(&self) -> Result<AriaNote, String> {
        let alias = ["a", "あ", "- a", "- あ"]
            .into_iter()
            .find(|v| self.aliases.contains_key(*v))
            .or_else(|| self.aliases().next())
            .ok_or("voicebank has no previewable alias")?;
        Ok(AriaNote {
            duration: 0.65,
            pitch: 60,
            velocity: 90,
            lyric: alias.into(),
            phoneme: alias.into(),
            tempo: 120.0,
            ..AriaNote::default()
        })
    }

    pub fn colors(&self) -> BTreeSet<&str> {
        self.subbanks
            .iter()
            .filter_map(|b| b.color.as_deref())
            .filter(|name| !name.is_empty())
            .collect()
    }

    pub fn timing(&self, line: &[AriaNote], index: usize) -> Option<(f64, f64)> {
        let note = line.get(index)?;
        let (oto, _) = phoneme::resolve(self, line, index)
            .ok()?
            .into_iter()
            .next()?;
        let scale = note.stretch_scale() * 0.001;
        let (pre, ovl) = note.timing_base(oto);
        Some((pre * scale, ovl * scale))
    }

    #[cfg(test)]
    fn oto_for(&self, note: &AriaNote) -> Result<&OtoEntry, String> {
        phoneme::resolve(self, std::slice::from_ref(note), 0)?
            .into_iter()
            .next()
            .map(|(oto, _)| oto)
            .ok_or_else(|| "unknown phoneme alias".into())
    }

    fn load_prefix_maps(
        root: &Path,
        encoding: Option<&'static encoding_rs::Encoding>,
        subbanks: &mut Vec<VoiceColor>,
        hash: &mut impl Hasher,
    ) -> Result<(), String> {
        let mut files = vec![(root.join("prefix.map"), None)];
        let colors = root.join("prefix");
        match fs::symlink_metadata(&colors) {
            Ok(meta) if meta.is_dir() => {
                for entry in
                    fs::read_dir(&colors).map_err(|e| format!("{}: {e}", colors.display()))?
                {
                    let path = entry
                        .map_err(|e| format!("{}: {e}", colors.display()))?
                        .path();
                    if path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("map"))
                    {
                        let color = path.file_stem().map(|s| s.to_string_lossy().into_owned());
                        files.push((path, color));
                    }
                }
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("{}: {e}", colors.display())),
            Ok(_) => {}
        }
        files.sort();
        for (path, color) in files {
            let Some(bytes) = read_optional_metadata(&path)? else {
                continue;
            };
            let text = decode_text(&path, &bytes, encoding)?;
            text.hash(hash);
            color.hash(hash);
            for (line_no, line) in text.lines().enumerate() {
                if line.trim().is_empty() || line.trim_start().starts_with(['#', ';']) {
                    continue;
                }
                let mut columns = line.splitn(3, '\t');
                let pitch = columns.next().and_then(midi_tone);
                let (Some(pitch), Some(prefix), Some(suffix)) =
                    (pitch, columns.next(), columns.next())
                else {
                    tracing::warn!("{}:{}: invalid prefix.map row", path.display(), line_no + 1);
                    continue;
                };
                subbanks.push(VoiceColor {
                    color: color.clone(),
                    prefix: Some(prefix.to_owned()),
                    suffix: Some(format!("{}{suffix}", color.as_deref().unwrap_or_default())),
                    tone_ranges: std::iter::once(pitch..=pitch).collect(),
                });
            }
        }
        Ok(())
    }

    fn mapped_oto(&self, alias: &str, note: &AriaNote) -> Option<&OtoEntry> {
        self.mapped_oto_aliases(&[alias], note)
    }

    fn mapped_oto_aliases(&self, aliases: &[&str], note: &AriaNote) -> Option<&OtoEntry> {
        let lookup = |color| {
            self.subbanks
                .iter()
                .filter(|bank| bank.matches(color, note.pitch))
                .find_map(|bank| {
                    let prefix = bank.prefix.as_deref().unwrap_or_default();
                    let suffix = bank.suffix.as_deref().unwrap_or_default();
                    aliases
                        .iter()
                        .find_map(|alias| self.aliases.get(&format!("{prefix}{alias}{suffix}")))
                })
        };
        note.voice_color
            .as_deref()
            .and_then(lookup)
            .or_else(|| lookup(""))
            .or_else(|| aliases.iter().find_map(|&alias| self.aliases.get(alias)))
    }
}

fn read_optional_metadata(path: &Path) -> Result<Option<Vec<u8>>, String> {
    match fs::symlink_metadata(path) {
        Ok(meta) if meta.is_file() => read_metadata(path).map(Some),
        Ok(_) => Err(format!("{} is not a regular file", path.display())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

pub(crate) fn read_metadata(path: &Path) -> Result<Vec<u8>, String> {
    let err = |e: io::Error| format!("{}: {e}", path.display());
    let mut bytes = Vec::new();
    fs::File::open(path)
        .map_err(err)?
        .take(MAX_METADATA_BYTES + 1)
        .read_to_end(&mut bytes)
        .map_err(err)?;
    if bytes.len() as u64 > MAX_METADATA_BYTES {
        return Err(format!("{}: metadata file is too large", path.display()));
    }
    Ok(bytes)
}

fn parse_encoding(path: &Path, label: &str) -> Result<&'static encoding_rs::Encoding, String> {
    encoding_rs::Encoding::for_label(label.trim().as_bytes())
        .filter(|e| {
            std::ptr::eq(*e, encoding_rs::UTF_8) || std::ptr::eq(*e, encoding_rs::SHIFT_JIS)
        })
        .ok_or_else(|| format!("{}: unsupported text encoding {label}", path.display()))
}

fn oto_charset(
    path: &Path,
    bytes: &[u8],
) -> Result<Option<&'static encoding_rs::Encoding>, String> {
    bytes
        .strip_prefix(b"\xef\xbb\xbf")
        .unwrap_or(bytes)
        .split(|&b| b == b'\n')
        .take(10)
        .find_map(|line| line.trim_ascii().strip_prefix(b"#Charset:"))
        .map(|label| parse_encoding(path, &String::from_utf8_lossy(label)))
        .transpose()
}

pub(crate) fn decode_text(
    path: &Path,
    bytes: &[u8],
    encoding: Option<&'static encoding_rs::Encoding>,
) -> Result<String, String> {
    let (bytes, encoding) = match bytes.strip_prefix(b"\xef\xbb\xbf") {
        Some(utf8) => (utf8, Some(encoding_rs::UTF_8)),
        None => (bytes, encoding),
    };
    if encoding.is_none() {
        if let Ok(utf8) = std::str::from_utf8(bytes) {
            return Ok(utf8.to_owned());
        }
    }
    encoding
        .unwrap_or(encoding_rs::SHIFT_JIS)
        .decode_without_bom_handling_and_without_replacement(bytes)
        .map(std::borrow::Cow::into_owned)
        .ok_or_else(|| format!("{}: expected UTF-8 or Shift-JIS", path.display()))
}

fn midi_tone(text: &str) -> Option<u8> {
    let mut chars = text.trim().chars();
    let semitone = match chars.next()?.to_ascii_uppercase() {
        'C' => 0,
        'D' => 2,
        'E' => 4,
        'F' => 5,
        'G' => 7,
        'A' => 9,
        'B' => 11,
        _ => return None,
    };
    let (octave, accidental) = match chars.as_str() {
        s if s.starts_with('#') => (&s[1..], 1),
        s if s.starts_with(['b', 'B']) => (&s[1..], -1),
        s => (s, 0),
    };
    let note = (i32::from(octave.parse::<i16>().ok()?) + 1) * 12 + semitone + accidental;
    (0..128).contains(&note).then_some(note as u8)
}

fn parse_tone_range(text: &str) -> Option<RangeInclusive<u8>> {
    midi_tone(text).map(|n| n..=n).or_else(|| {
        // A minus sign can be part of an octave, e.g. C-1-F#0.
        text.match_indices('-').find_map(|(i, _)| {
            let low = midi_tone(&text[..i])?;
            let high = midi_tone(&text[i + 1..])?;
            (low <= high).then_some(low..=high)
        })
    })
}

fn deserialize_tone_ranges<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Vec<RangeInclusive<u8>>, D::Error> {
    let ranges: Option<Vec<String>> = serde::Deserialize::deserialize(deserializer)?;
    ranges
        .unwrap_or_default()
        .iter()
        .map(|text| {
            parse_tone_range(text).ok_or_else(|| {
                serde::de::Error::custom(format!("invalid subbank tone range {text}"))
            })
        })
        .collect()
}

fn find_otos(dir: &Path, files: &mut Vec<PathBuf>, depth: usize) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() && depth < 8 {
            find_otos(&entry.path(), files, depth + 1)?;
        } else if kind.is_file() && entry.file_name().eq_ignore_ascii_case("oto.ini") {
            files.push(entry.path());
        }
    }
    Ok(())
}

fn relative_asset(text: &str) -> Option<PathBuf> {
    let path = PathBuf::from(text.replace('\\', "/"));
    (!path.as_os_str().is_empty()
        && !text.contains(':')
        && path
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir)))
    .then_some(path)
}

fn parse_oto(line: &str, root: &Path, dir: &Path) -> Result<(String, OtoEntry), String> {
    let (name, settings) = line.split_once('=').ok_or("expected a WAV and its alias")?;
    let wav = relative_asset(name.trim()).ok_or("expected a relative WAV path")?;
    let fallback = wav
        .file_stem()
        .ok_or("missing WAV name")?
        .to_string_lossy()
        .into_owned();
    let wav = dir
        .join(&wav)
        .canonicalize()
        .map_err(|e| format!("{name}: {e}"))?;
    if !wav.starts_with(root)
        || !wav.is_file()
        || !wav
            .extension()
            .is_some_and(|s| s.eq_ignore_ascii_case("wav"))
    {
        return Err(format!("{name}: expected a WAV inside the voicebank"));
    }
    let mut parts = settings.split(',').map(str::trim);
    let alias = parts
        .next()
        .filter(|s| !s.is_empty())
        .map_or(fallback, str::to_owned);
    let mut number = || match parts.next().filter(|x| !x.is_empty()) {
        None => Ok(0.0),
        Some(text) => text
            .parse::<f64>()
            .ok()
            .filter(|n| n.is_finite())
            .ok_or("invalid oto.ini timing"),
    };
    let offset = number()?.max(0.0);
    let consonant = number()?.max(0.0);
    let cutoff = number()?;
    let preutterance = number()?.max(0.0);
    let overlap = number()?;
    Ok((
        alias,
        OtoEntry {
            wav,
            offset,
            consonant,
            cutoff,
            preutterance,
            overlap,
        },
    ))
}

/// An immutable phrase snapshot. The editor can key its cache before sending it to a worker.
pub struct AriaRenderJob {
    bank: Arc<Voicebank>,
    resampler: Resampler,
    notes: Vec<AriaNote>,
}

impl AriaRenderJob {
    pub fn new(bank: Arc<Voicebank>, resampler: Resampler, notes: Vec<AriaNote>) -> Self {
        Self {
            bank,
            resampler,
            notes,
        }
    }

    pub fn cache_key(&self) -> u64 {
        fingerprint(&self.bank, &self.resampler, &self.notes)
    }

    pub fn render(&self) -> Result<Vec<f32>, String> {
        worker::render(&self.bank, &self.resampler, &self.notes)
    }
}

fn fingerprint(bank: &Voicebank, resampler: &Resampler, line: &[AriaNote]) -> u64 {
    let mut hash = DefaultHasher::new();
    (3_u32, bank.revision, &resampler.executable).hash(&mut hash);
    if resampler.executable.is_some() {
        resampler.flags.hash(&mut hash);
    }
    for note in line {
        (
            note.start.to_bits(),
            note.duration.to_bits(),
            note.pitch,
            note.velocity,
            &note.lyric,
            &note.phoneme,
            &note.voice_color,
            note.phonemizer,
            note.tempo.to_bits(),
            note.expression_defaults.map(|v| v.map(f32::to_bits)),
        )
            .hash(&mut hash);
        if let Some(data) = &note.data {
            data.expressions
                .map(|v| v.map(f32::to_bits))
                .hash(&mut hash);
            data.consonant_velocity.map(f32::to_bits).hash(&mut hash);
            data.preutterance.map(f32::to_bits).hash(&mut hash);
            data.overlap.map(f32::to_bits).hash(&mut hash);
            data.modulation.map(f32::to_bits).hash(&mut hash);
            data.tuning.to_bits().hash(&mut hash);
            let v = data.vibrato;
            [
                v.length,
                v.period,
                v.depth,
                v.fade_in,
                v.fade_out,
                v.phase,
                v.drift,
                v.volume_link,
            ]
            .map(f32::to_bits)
            .hash(&mut hash);
            for points in &data.curves {
                points.len().hash(&mut hash);
                for p in points {
                    (p.at.to_bits(), p.value.to_bits(), p.shape).hash(&mut hash);
                }
            }
        }
    }
    hash.finish()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::worker::render;
    use super::*;

    pub(crate) fn fixture(dir: &Path) {
        let stereo: Vec<f32> = (0..RATE / 8)
            .flat_map(|k| [0.3 * (std::f32::consts::TAU * k as f32 / 120.0).sin(); 2])
            .collect();
        prowave_engine::write_wav(&dir.join("a.wav"), &stereo, RATE).unwrap();
        fs::write(dir.join("oto.ini"), b"a.wav=a,0,20,-100,10,0\n").unwrap();
    }

    #[test]
    fn loads_shift_jis_character_and_nested_oto_with_utf8_support() {
        let dir = tempfile::tempdir().unwrap();
        let samples = dir.path().join("voice");
        fs::create_dir(&samples).unwrap();
        fixture(&samples);
        let (character, ..) =
            encoding_rs::SHIFT_JIS.encode("name=うた\nauthor=作者\nimage=portrait.png\n");
        fs::write(dir.path().join("character.txt"), character).unwrap();
        fs::write(samples.join("oto.ini"), "\u{feff}a.wav=あ,0,20,-100,10,0\n").unwrap();
        fs::copy(samples.join("a.wav"), dir.path().join("a.wav")).unwrap();
        let (oto, ..) = encoding_rs::SHIFT_JIS.encode("a.wav=い,0,20,-100,10,0\n");
        fs::write(dir.path().join("oto.ini"), oto).unwrap();
        let bank = Voicebank::load(dir.path()).unwrap();
        assert_eq!((bank.name.as_str(), bank.author.as_str()), ("うた", "作者"));
        assert!(bank
            .image
            .as_deref()
            .is_some_and(|image| image.ends_with("portrait.png")));
        assert_eq!(bank.aliases().collect::<Vec<_>>(), ["あ", "い"]);
    }

    #[test]
    fn yaml_metadata_and_charset_map_aliases_by_color_and_pitch() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        fs::write(
            dir.path().join("character.txt"),
            "name=Legacy\nauthor=Recorder\n",
        )
        .unwrap();
        fs::write(
            dir.path().join("character.yaml"),
            r#"name: "Ember: Soft"
image: cover.png
text_file_encoding: utf-8
subbanks:
  - suffix: _low
    tone_ranges: [C-1-B3]
  - color: Airy
    prefix: 'soft '
    suffix: _upper
    tone_ranges: [C4-F#4]
"#,
        )
        .unwrap();
        let (bytes, ..) = encoding_rs::SHIFT_JIS.encode(
            "#Charset: shift_jis\na.wav=あ,0,20,-100,10,3\na.wav=あ_low,0,20,-100,10,-2\na.wav=soft あ_upper,0,20,-100,10,7\n",
        );
        fs::write(dir.path().join("oto.ini"), bytes).unwrap();
        let bank = Voicebank::load(dir.path()).unwrap();
        assert_eq!(
            (bank.name.as_str(), bank.author.as_str()),
            ("Ember: Soft", "Recorder")
        );
        assert!(bank
            .image
            .as_deref()
            .is_some_and(|p| p.ends_with("cover.png")));
        let mut note = AriaNote {
            pitch: 60,
            lyric: "あ".to_owned(),
            voice_color: Some("Airy".to_owned()),
            ..AriaNote::default()
        };
        assert_eq!(bank.oto_for(&note).unwrap().overlap, 7.0);
        note.pitch = 0;
        assert_eq!(bank.oto_for(&note).unwrap().overlap, -2.0);
        note.pitch = 67;
        assert_eq!(bank.oto_for(&note).unwrap().overlap, 3.0);
        note.pitch = 60;
        note.phoneme = "あ".to_owned();
        assert_eq!(bank.oto_for(&note).unwrap().overlap, 3.0);
    }

    #[test]
    fn classic_prefix_maps_and_the_builtin_arpasing_lexicon_use_local_aliases() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        fs::write(dir.path().join("prefix.map"), "C4\thigh_\t\n").unwrap();
        let mut rows = String::from("a.wav=a,0,20,-100,10,0\na.wav=high_あ,0,20,-100,10,2\n");
        for (i, alias) in ["- hh", "hh eh", "eh l", "l ow", "ow -"]
            .into_iter()
            .enumerate()
        {
            rows.push_str(&format!("a.wav={alias},0,20,-100,10,{}\n", i + 3));
        }
        fs::write(dir.path().join("oto.ini"), rows).unwrap();
        let bank = Voicebank::load(dir.path()).unwrap();
        let mut note = AriaNote {
            pitch: 60,
            duration: 0.5,
            lyric: "a".into(),
            ..AriaNote::default()
        };
        assert_eq!(bank.oto_for(&note).unwrap().overlap, 2.0);
        note.lyric = "hello".into();
        note.phonemizer = Phonemizer::EnArpasing;
        let diphones = phoneme::resolve(&bank, &[note], 0).unwrap();
        assert_eq!(
            diphones
                .iter()
                .map(|(entry, _)| entry.overlap as u8)
                .collect::<Vec<_>>(),
            [3, 4, 5, 6, 7]
        );
        assert!(
            diphones[1].1 > diphones[0].1,
            "vowels get the sustained portion"
        );
    }

    #[test]
    fn timing_handles_show_the_stretched_value_rendering_uses() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        let bank = Voicebank::load(dir.path()).unwrap();
        // The fixture's `oto.ini` row is `a,0,20,-100,10,0`: preutterance 10 ms, overlap 0.
        let mut note = AriaNote {
            duration: 0.4,
            lyric: "a".into(),
            data: Some(Arc::new(NoteData {
                consonant_velocity: Some(100.0),
                ..NoteData::default()
            })),
            ..AriaNote::default()
        };
        let line = [note.clone()];
        let (pre, ovl) = bank.timing(&line, 0).unwrap();
        assert!((pre - 0.010).abs() < 1e-6, "{pre}");
        assert!(ovl.abs() < 1e-6, "{ovl}");
        // At 150 consonant velocity the consonant shortens: 2^(1 - 1.5) = 0.7071.
        note.data = Some(Arc::new(NoteData {
            consonant_velocity: Some(150.0),
            ..NoteData::default()
        }));
        let line = [note.clone()];
        let (pre, ovl) = bank.timing(&line, 0).unwrap();
        assert!((pre - 0.010 * 0.7071).abs() < 1e-6, "{pre}");
        assert!(ovl.abs() < 1e-6, "{ovl}");
        assert!((note.stretch_scale() - 0.7071).abs() < 1e-4);
        // A note override is stored unstretched, so the same stretch applies once.
        note.data = Some(Arc::new(NoteData {
            consonant_velocity: Some(100.0),
            preutterance: Some(40.0),
            overlap: Some(20.0),
            ..NoteData::default()
        }));
        let line = [note];
        let (pre, ovl) = bank.timing(&line, 0).unwrap();
        assert!((pre - 0.040).abs() < 1e-6, "{pre}");
        assert!((ovl - 0.020).abs() < 1e-6, "{ovl}");
    }

    #[test]
    fn expression_overrides_invalidate_the_phrase_cache_key() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        let bank = Arc::new(Voicebank::load(dir.path()).unwrap());
        let key = |expressions| {
            let note = AriaNote {
                duration: 0.1,
                lyric: "a".to_owned(),
                data: Some(Arc::new(NoteData {
                    expressions,
                    ..NoteData::default()
                })),
                ..AriaNote::default()
            };
            AriaRenderJob::new(Arc::clone(&bank), Resampler::default(), vec![note]).cache_key()
        };
        let neutral = [None; 4];
        for i in 0..neutral.len() {
            let mut edited = neutral;
            edited[i] = Some(0.5);
            assert_ne!(key(neutral), key(edited));
        }
    }

    #[test]
    fn native_psola_aligns_the_attack_and_sustains_at_the_target_pitch() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        let bank = Voicebank::load(dir.path()).unwrap();
        let mut line = [AriaNote {
            start: 0.1,
            duration: 0.3,
            pitch: 69,
            velocity: 95,
            lyric: "not an alias".into(),
            phoneme: "a".into(),
            ..AriaNote::default()
        }];
        let output = render(&bank, &Resampler::default(), &line).unwrap();
        assert!(output[..8400].iter().all(|x| *x == 0.0));
        assert!(output[8800..9600].iter().any(|x| x.abs() > 0.02));
        let held: Vec<_> = output[25000..33192].iter().step_by(2).copied().collect();
        let hz = prowave_engine::audio_cleanup::aubio_yin_fast_pitch(&held, RATE, 0.2)
            .unwrap()
            .0;
        assert!((hz - 440.0).abs() < 15.0, "held at {hz} Hz");
        line[0].phoneme.clear();
        assert!(render(&bank, &Resampler::default(), &line)
            .unwrap_err()
            .contains("unknown phoneme alias"));
    }

    #[cfg(unix)]
    #[test]
    fn a_selected_resampler_gets_the_note_and_flags_and_produces_audio() {
        use std::os::unix::fs::PermissionsExt;

        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        let executable = dir.path().join("test resampler");
        fs::write(
            &executable,
            b"#!/bin/sh\n[ \"$3\" = A4 ] && [ \"$5\" = 'g-4 B20' ] && cp \"$1\" \"$2\"\n",
        )
        .unwrap();
        fs::set_permissions(&executable, fs::Permissions::from_mode(0o700)).unwrap();
        let bank = Voicebank::load(dir.path()).unwrap();
        let audio = render(
            &bank,
            &Resampler {
                executable: Some(executable),
                flags: "g-4 B20".into(),
            },
            &[AriaNote {
                start: 0.0,
                duration: 0.1,
                pitch: 69,
                velocity: 127,
                lyric: "a".into(),
                ..AriaNote::default()
            }],
        )
        .unwrap();
        assert!(audio.iter().any(|x| x.abs() > 0.1));
    }

    #[test]
    fn dsconfig_yaml_parses_diffsinger_layout() {
        let yaml = r#"
acoustic: acoustic.onnx
vocoder: vocoder.onnx
variance: variance.onnx
dur: dur.onnx
phonemes: phonemes.txt
sample_rate: 44100
hop_size: 512
win_size: 2048
num_mel_bins: 128
speakers:
  - Normal
  - Soft
"#;
        let cfg = DiffSingerConfig::parse_yaml(yaml).unwrap();
        assert_eq!(cfg.acoustic, "acoustic.onnx");
        assert_eq!(cfg.vocoder, "vocoder.onnx");
        assert_eq!(cfg.variance.as_deref(), Some("variance.onnx"));
        assert_eq!(cfg.dur.as_deref(), Some("dur.onnx"));
        assert_eq!(cfg.sample_rate, 44100);
        assert_eq!(cfg.hop_size, 512);
        assert_eq!(cfg.speakers, vec!["Normal", "Soft"]);
    }

    #[test]
    fn preutterance_and_overlap_overrides_update_timing_and_fingerprint() {
        let dir = tempfile::tempdir().unwrap();
        fixture(dir.path());
        let bank = Voicebank::load(dir.path()).unwrap();
        let mut note = AriaNote {
            start: 0.0,
            duration: 0.5,
            pitch: 60,
            velocity: 100,
            lyric: "a".into(),
            ..AriaNote::default()
        };
        let base_key = fingerprint(&bank, &Resampler::default(), std::slice::from_ref(&note));
        let (base_pre, base_ovl) = bank.timing(std::slice::from_ref(&note), 0).unwrap();
        assert!((base_pre - 0.01).abs() < 1e-6);
        assert!(base_ovl.abs() < 1e-6);

        let mut data = NoteData::default();
        data.preutterance = Some(45.0);
        data.overlap = Some(18.0);
        note.data = Some(Arc::new(data));
        let (new_pre, new_ovl) = bank.timing(std::slice::from_ref(&note), 0).unwrap();
        assert!((new_pre - 0.045).abs() < 1e-6);
        assert!((new_ovl - 0.018).abs() < 1e-6);
        let new_key = fingerprint(&bank, &Resampler::default(), std::slice::from_ref(&note));
        assert_ne!(base_key, new_key);
    }

    #[test]
    fn shift_jis_oto_decodes_cleanly_and_pitch_or_lyric_changes_invalidate_hash() {
        let dir = tempfile::tempdir().unwrap();
        let wav_path = dir.path().join("ka.wav");
        prowave_engine::write_wav(&wav_path, &vec![0.1; 44_100], 44_100).unwrap();
        let oto_line = "ka.wav=か,10,20,-50,15,5\n";
        let (encoded, _, had_errors) = encoding_rs::SHIFT_JIS.encode(oto_line);
        assert!(!had_errors);
        fs::write(dir.path().join("oto.ini"), encoded).unwrap();

        let bank = Voicebank::load(dir.path()).unwrap();
        let note = AriaNote {
            start: 0.0,
            duration: 0.5,
            pitch: 60,
            velocity: 100,
            lyric: "か".into(),
            ..AriaNote::default()
        };
        assert!(bank.timing(std::slice::from_ref(&note), 0).is_some());
        let h0 = fingerprint(&bank, &Resampler::default(), std::slice::from_ref(&note));
        let mut pitched = note.clone();
        pitched.pitch = 62;
        assert_ne!(
            h0,
            fingerprint(&bank, &Resampler::default(), std::slice::from_ref(&pitched))
        );
        let mut lyric_changed = note;
        lyric_changed.lyric = "a".into();
        assert_ne!(
            h0,
            fingerprint(
                &bank,
                &Resampler::default(),
                std::slice::from_ref(&lyric_changed)
            )
        );
    }
}
