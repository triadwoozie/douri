//! OpenTimelineIO JSON interchange. Times are evaluated in seconds before being mapped to
//! arrangement beats so a tempo change cannot move a cut off its editorial frame.
//!
//! The `.otio` schema is the public OpenTimelineIO interchange format
//! (https://github.com/AcademySoftwareFoundation/OpenTimelineIO, Apache-2.0). The reader and
//! writer here are original Rust implementations; no upstream source code is copied.

use crate::i18n::{tr, trf};
use crate::model::{Marker, Project, Region, TempoPoint, Track, TrackKind};
use crate::{import, theme};
use egui::{Color32, Context};
use prowave_engine::{AudioFile, SmpteRate};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_BYTES: usize = 32 * 1024 * 1024;
const TOLERANCE: f64 = 1e-7;

pub(crate) const IMPORT_MARKERS: &str = "OpenTimelineIO Markers…";
pub(crate) const IMPORT_AUDIO: &str = "OpenTimelineIO Markers and Audio…";
pub(crate) const EXPORT: &str = "OpenTimelineIO Timeline…";

#[derive(Clone, Copy, Debug)]
pub(crate) enum FileCommand {
    Import { audio: bool },
    Export,
}

enum FileOutcome {
    Import(Prepared),
    Export,
}

#[derive(Default)]
pub(crate) struct FileIo {
    pub queued: Option<FileCommand>,
    job: Option<std::sync::mpsc::Receiver<Result<FileOutcome, String>>>,
}

impl FileIo {
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    pub fn update(&mut self, project: &mut Project, ctx: &Context) -> Option<(bool, String)> {
        use std::sync::mpsc::TryRecvError;
        if let Some(job) = &self.job {
            let result = match job.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => return None,
                Err(TryRecvError::Disconnected) => {
                    self.job = None;
                    return Some(failed("OTIO worker disconnected"));
                }
            };
            self.job = None;
            return Some(match result {
                Ok(FileOutcome::Import(prepared)) => match prepared.apply(project, ctx, false) {
                    Ok(count) => (true, trf("Imported {} editorial markers", &[&count])),
                    Err(error) => failed(&error),
                },
                Ok(FileOutcome::Export) => (false, tr("OpenTimelineIO timeline exported").into()),
                Err(error) => failed(&error),
            });
        }
        let command = self.queued.take()?;
        let dialog = rfd::FileDialog::new().add_filter("OpenTimelineIO", &["otio"]);
        let (path, export) = match command {
            FileCommand::Import { .. } => (dialog.pick_file()?, None),
            FileCommand::Export => (
                dialog
                    .set_file_name(format!("{}.otio", project.name))
                    .save_file()?,
                Some(project.clone()),
            ),
        };
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let repaint = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("otio-file".into())
            .spawn(move || {
                let result = match (command, export) {
                    (FileCommand::Import { audio }, _) => {
                        read(&path, audio).map(FileOutcome::Import)
                    }
                    (FileCommand::Export, Some(project)) => from_project(&project, true)
                        .and_then(|timeline| write(&path, &timeline))
                        .map(|()| FileOutcome::Export),
                    _ => Err("no project to export".into()),
                };
                let _ = tx.send(result);
                repaint.request_repaint();
            });
        match worker {
            Ok(_) => {
                self.job = Some(rx);
                None
            }
            Err(error) => Some(failed(&error.to_string())),
        }
    }
}

fn failed(error: &str) -> (bool, String) {
    (false, trf("OpenTimelineIO: {}", &[&error]))
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct RationalTime {
    #[serde(rename = "OTIO_SCHEMA")]
    schema: TimeSchema,
    rate: f64,
    value: f64,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
enum TimeSchema {
    #[serde(rename = "RationalTime.1")]
    RationalTime,
    #[serde(rename = "TimeRange.1")]
    TimeRange,
}

impl RationalTime {
    fn new(value: f64, rate: f64) -> Self {
        Self {
            schema: TimeSchema::RationalTime,
            rate,
            value,
        }
    }

    fn seconds(self) -> Result<f64, String> {
        let seconds = self.value / self.rate;
        if matches!(self.schema, TimeSchema::RationalTime)
            && self.rate.is_finite()
            && self.rate > 0.0
            && seconds.is_finite()
        {
            Ok(seconds)
        } else {
            Err("invalid OTIO RationalTime".into())
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
struct TimeRange {
    #[serde(rename = "OTIO_SCHEMA")]
    schema: TimeSchema,
    start_time: RationalTime,
    duration: RationalTime,
}

impl TimeRange {
    fn new(start: f64, duration: f64, rate: f64) -> Self {
        Self {
            schema: TimeSchema::TimeRange,
            start_time: RationalTime::new(start, rate),
            duration: RationalTime::new(duration, rate),
        }
    }

    fn seconds(self) -> Result<(f64, f64), String> {
        let start = self.start_time.seconds()?;
        let duration = self.duration.seconds()?;
        if matches!(self.schema, TimeSchema::TimeRange)
            && duration >= 0.0
            && (start + duration).is_finite()
        {
            Ok((start, duration))
        } else {
            Err("invalid OTIO TimeRange".into())
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct OtioMarker {
    #[serde(rename = "OTIO_SCHEMA")]
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    color: String,
    #[serde(default)]
    metadata: Map<String, Value>,
    #[serde(alias = "range")]
    marked_range: TimeRange,
}

impl OtioMarker {
    fn color(&self) -> Color32 {
        self.metadata
            .get("douri_rgba")
            .and_then(|v| serde_json::from_value::<[u8; 4]>(v.clone()).ok())
            .map(|[r, g, b, a]| Color32::from_rgba_unmultiplied(r, g, b, a))
            .unwrap_or_else(|| {
                marker_colors()
                    .iter()
                    .find(|(name, _)| name.eq_ignore_ascii_case(&self.color))
                    .map_or_else(theme::accent, |(_, color)| *color)
            })
    }
}

/// The marker colour names the exchange uses. `BLUE` follows the selected preset like the rest
/// of the interface's accent.
fn marker_colors() -> [(&'static str, Color32); 11] {
    [
        ("BLUE", theme::accent()),
        ("RED", theme::ACCENT_CRIMSON),
        ("GREEN", theme::ACCENT_EMERALD),
        ("YELLOW", theme::ACCENT_AMBER),
        ("CYAN", theme::ACCENT_CYAN),
        ("PURPLE", theme::ACCENT_VIOLET),
        ("ORANGE", crate::model::MARKER_COLORS[3]),
        ("MAGENTA", crate::model::MARKER_COLORS[5]),
        ("PINK", crate::model::MARKER_COLORS[6]),
        ("WHITE", theme::TEXT),
        ("BLACK", theme::active_tokens().canvas_bg),
    ]
}

fn standard_color(color: Color32) -> &'static str {
    let distance = |candidate: Color32| {
        color
            .to_array()
            .into_iter()
            .zip(candidate.to_array())
            .take(3)
            .map(|(a, b)| (i32::from(a) - i32::from(b)).pow(2))
            .sum::<i32>()
    };
    marker_colors()
        .iter()
        .min_by_key(|(_, c)| distance(*c))
        .map_or("BLUE", |(name, _)| *name)
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct MediaReference {
    #[serde(rename = "OTIO_SCHEMA")]
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    metadata: Map<String, Value>,
    #[serde(default)]
    available_range: Option<TimeRange>,
    #[serde(default)]
    target_url: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
struct Item {
    #[serde(rename = "OTIO_SCHEMA")]
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    metadata: Map<String, Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    kind: Option<String>,
    #[serde(default)]
    source_range: Option<TimeRange>,
    #[serde(default)]
    children: Vec<Item>,
    #[serde(default)]
    markers: Vec<OtioMarker>,
    #[serde(default)]
    effects: Vec<Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media_reference: Option<MediaReference>,
    #[serde(default, skip_serializing_if = "HashMap::is_empty")]
    media_references: HashMap<String, MediaReference>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    active_media_reference_key: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    transition_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    in_offset: Option<RationalTime>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    out_offset: Option<RationalTime>,
}

impl Item {
    fn new(schema: &str, name: String) -> Self {
        Self {
            schema: schema.into(),
            name,
            ..Self::default()
        }
    }

    fn media(&self) -> Option<&MediaReference> {
        self.media_reference.as_ref().or_else(|| {
            self.active_media_reference_key
                .as_ref()
                .and_then(|key| self.media_references.get(key))
        })
    }

    fn trimmed(&self) -> Result<(f64, f64), String> {
        if let Some(range) = self.source_range {
            return range.seconds();
        }
        match self.schema.as_str() {
            "Stack.1" | "Track.1" => {
                let mut extent: f64 = 0.0;
                for item in &self.children {
                    let (_, duration) = item.trimmed()?;
                    extent = if self.schema == "Stack.1" {
                        extent.max(duration)
                    } else {
                        extent + duration
                    };
                }
                if !extent.is_finite() {
                    return Err("OTIO track duration overflow".into());
                }
                Ok((0.0, extent))
            }
            "Clip.1" | "Clip.2" => self
                .media()
                .and_then(|m| m.available_range)
                .ok_or_else(|| format!("OTIO clip has no duration: {}", self.name))?
                .seconds(),
            "Transition.1" => {
                for offset in [self.in_offset, self.out_offset] {
                    if offset
                        .ok_or("OTIO transition is missing an offset")?
                        .seconds()?
                        < 0.0
                    {
                        return Err("OTIO transition has a negative offset".into());
                    }
                }
                // Transitions overlap their adjacent items; they do not advance the track.
                Ok((0.0, 0.0))
            }
            _ => Err(format!(
                "unsupported or incomplete OTIO item: {}",
                self.schema
            )),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct Timeline {
    #[serde(rename = "OTIO_SCHEMA")]
    schema: String,
    #[serde(default)]
    name: String,
    #[serde(default)]
    metadata: Map<String, Value>,
    #[serde(default)]
    global_start_time: Option<RationalTime>,
    tracks: Item,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Tempo {
    beat: f64,
    bpm: f32,
    ramp: bool,
}

#[derive(Serialize, Deserialize)]
struct ProjectMeta {
    tempo: Vec<Tempo>,
    fps: String,
}

impl Timeline {
    fn rate(&self, meta: Option<&ProjectMeta>) -> Option<SmpteRate> {
        meta.and_then(|m| {
            SmpteRate::ALL
                .into_iter()
                .find(|r| crate::project_io::smpte_rate_name(*r) == m.fps)
        })
        .or_else(|| {
            let rate = self.global_start_time?.rate;
            SmpteRate::ALL
                .into_iter()
                .find(|r| !r.is_drop_frame() && (r.frames_per_second() - rate).abs() < 0.006)
        })
    }

    pub fn prepare(self, audio_base: Option<&Path>) -> Result<Prepared, String> {
        if self.schema != "Timeline.1" || self.tracks.schema != "Stack.1" {
            return Err("expected an OTIO Timeline containing a Stack".into());
        }
        let meta = self
            .metadata
            .get("douri")
            .cloned()
            .map(serde_json::from_value::<ProjectMeta>)
            .transpose()
            .map_err(|e| e.to_string())?;
        let mut result = Prepared {
            rate: self.rate(meta.as_ref()),
            origin: self
                .global_start_time
                .map(RationalTime::seconds)
                .transpose()?,
            tempo: meta.map(|meta| meta.tempo),
            markers: Vec::new(),
            tracks: Vec::new(),
        };
        let mut walk = Walker {
            prepared: &mut result,
            audio_base,
            files: HashMap::new(),
        };
        walk.item(&self.tracks, 0.0, (0.0, f64::INFINITY), Lane::Video)?;
        Ok(result)
    }
}

#[derive(Clone, Copy)]
enum Lane {
    Video,
    Audio(Option<usize>),
}

struct EditorialMark {
    seconds: f64,
    name: String,
    color: Color32,
}

struct AudioCut {
    position: f64,
    name: String,
    frame: u64,
    frames: u64,
    file: AudioFile,
}

pub(crate) struct Prepared {
    rate: Option<SmpteRate>,
    origin: Option<f64>,
    tempo: Option<Vec<Tempo>>,
    markers: Vec<EditorialMark>,
    tracks: Vec<(String, Vec<AudioCut>)>,
}

struct Walker<'a> {
    prepared: &'a mut Prepared,
    audio_base: Option<&'a Path>,
    files: HashMap<PathBuf, AudioFile>,
}

impl Walker<'_> {
    fn item(
        &mut self,
        node: &Item,
        position: f64,
        window: (f64, f64),
        lane: Lane,
    ) -> Result<(), String> {
        let (start, duration) = node.trimmed()?;
        let zero = position - start;
        let visible = if node.source_range.is_some() {
            (window.0.max(position), window.1.min(position + duration))
        } else {
            window
        };
        for marker in &node.markers {
            if !matches!(marker.schema.as_str(), "Marker.1" | "Marker.2") {
                return Err(format!("unsupported OTIO marker: {}", marker.schema));
            }
            let (at, _) = marker.marked_range.seconds()?;
            let seconds = zero + at;
            if seconds >= visible.0 - TOLERANCE && seconds <= visible.1 + TOLERANCE {
                self.prepared.markers.push(EditorialMark {
                    seconds: seconds.max(0.0),
                    name: marker.name.clone(),
                    color: marker.color(),
                });
            }
        }

        match node.schema.as_str() {
            "Track.1" => {
                let lane = match node.kind.as_deref() {
                    Some("Audio") => {
                        let index = self.audio_base.map(|_| {
                            let index = self.prepared.tracks.len();
                            self.prepared.tracks.push((node.name.clone(), Vec::new()));
                            index
                        });
                        Lane::Audio(index)
                    }
                    Some("Video") => Lane::Video,
                    _ => lane,
                };
                let mut cursor = zero;
                for item in &node.children {
                    self.item(item, cursor, visible, lane)?;
                    cursor += item.trimmed()?.1;
                }
            }
            "Stack.1" => {
                for item in &node.children {
                    self.item(item, zero, visible, lane)?;
                }
            }
            "Clip.1" | "Clip.2" => {
                let from = visible.0.max(position);
                let to = visible.1.min(position + duration);
                if to - from > TOLERANCE {
                    match lane {
                        Lane::Video => {
                            for seconds in [from, to] {
                                self.prepared.markers.push(EditorialMark {
                                    seconds,
                                    name: node.name.clone(),
                                    color: theme::ACCENT_CYAN,
                                });
                            }
                        }
                        Lane::Audio(Some(track)) => {
                            let cut = self.audio(node, from, (from - zero, to - from))?;
                            self.prepared.tracks[track].1.push(cut);
                        }
                        Lane::Audio(None) => {}
                    }
                }
            }
            "Gap.1" | "Transition.1" => {}
            _ => return Err(format!("unsupported OTIO item: {}", node.schema)),
        }
        Ok(())
    }

    fn audio(
        &mut self,
        clip: &Item,
        position: f64,
        (start, length): (f64, f64),
    ) -> Result<AudioCut, String> {
        let reference = clip
            .media()
            .filter(|m| m.schema == "ExternalReference.1")
            .ok_or_else(|| format!("OTIO audio clip has no external file: {}", clip.name))?;
        let base = self.audio_base.ok_or("no OTIO media directory")?;
        let path = media_path(base, &reference.target_url)?;
        let file = if let Some(file) = self.files.get(&path) {
            file.clone()
        } else {
            let file = AudioFile::open(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            self.files.insert(path, file.clone());
            file
        };
        let available_start = reference
            .available_range
            .map(TimeRange::seconds)
            .transpose()?
            .map_or(0.0, |(start, _)| start);
        let rate = f64::from(file.sample_rate);
        let start = ((start - available_start) * rate).round();
        let frames = (length * rate).round();
        if start < 0.0 || frames <= 0.0 || start + frames > file.frames as f64 + 1.0 {
            return Err(format!(
                "OTIO audio trim falls outside its source: {}",
                clip.name
            ));
        }
        let frame = start as u64;
        Ok(AudioCut {
            position,
            name: clip.name.clone(),
            frame,
            frames: (frames as u64).min(file.frames - frame),
            file,
        })
    }
}

fn media_path(base: &Path, target: &str) -> Result<PathBuf, String> {
    let path = Path::new(target);
    if path.is_absolute() {
        return Ok(path.to_owned());
    }
    if let Ok(url) = url::Url::parse(target) {
        return url
            .to_file_path()
            .map_err(|()| format!("not a local OTIO media reference: {target}"));
    }
    if target.is_empty() {
        return Err("empty OTIO media reference".into());
    }
    Ok(base.join(path))
}

impl Prepared {
    /// `replace` is for a live editorial snapshot; it leaves media and the project clock alone.
    pub(crate) fn apply(
        self,
        project: &mut Project,
        ctx: &Context,
        replace: bool,
    ) -> Result<usize, String> {
        let mut edited = project.clone();
        if !replace
            && edited.markers.is_empty()
            && edited.tracks.iter().all(|t| t.regions.is_empty())
        {
            if let Some(rate) = self.rate {
                edited.smpte_rate = rate;
            }
            if let Some(origin) = self.origin {
                let t = edited.smpte_rate.smpte_of_frames(
                    (origin * edited.smpte_rate.frames_per_second() + TOLERANCE).floor(),
                );
                edited.smpte_start = [t.h, t.m, t.s, t.f];
            }
            if let Some(points) = self.tempo {
                let (first, rest) = points.split_first().ok_or("empty OTIO tempo map")?;
                if first.beat != 0.0
                    || points.iter().any(|p| {
                        !p.beat.is_finite()
                            || p.beat < 0.0
                            || !(crate::model::MIN_BPM..=crate::model::MAX_BPM).contains(&p.bpm)
                    })
                    || points.windows(2).any(|w| w[0].beat >= w[1].beat)
                {
                    return Err("invalid OTIO tempo map".into());
                }
                edited.tempo = first.bpm;
                edited.tempo_ramp = first.ramp;
                edited.tempo_changes = rest
                    .iter()
                    .map(|p| TempoPoint {
                        beat: p.beat,
                        bpm: p.bpm,
                        ramp: p.ramp,
                    })
                    .collect();
            }
        }
        let destination =
            edited.smpte_offset_frames() as f64 / edited.smpte_rate.frames_per_second();
        let offset = self.origin.map_or(0.0, |source| source - destination);
        let to_project = |seconds: f64| {
            let start = seconds + offset;
            if start < -TOLERANCE || !start.is_finite() {
                return Err("OTIO edit falls before the project's start timecode".to_owned());
            }
            Ok(start.max(0.0))
        };
        let clock = edited.tempo_map();
        let mut markers = if replace {
            Vec::new()
        } else {
            std::mem::take(&mut edited.markers)
        };
        let imported = self.markers.len();
        for mark in self.markers {
            markers.push(Marker {
                beat: clock.beat_at(to_project(mark.seconds)?),
                name: mark.name,
                color: mark.color,
            });
        }
        edited.markers = markers;
        edited.tidy_markers();
        for (name, clips) in self.tracks {
            if clips.is_empty() {
                continue;
            }
            let mut track = Track::new(&name, TrackKind::Audio);
            for clip in clips {
                let seconds = to_project(clip.position)?;
                let end = seconds + clip.frames as f64 / f64::from(clip.file.sample_rate);
                let start_bar = edited.beats_to_bar(clock.beat_at(seconds));
                let end_bar = edited.beats_to_bar(clock.beat_at(end));
                let mut audio = import::audio_region(clip.file, ctx);
                audio.start_frame = clip.frame;
                audio.len_frames = Some(clip.frames);
                let mut region = Region::new_midi(clip.name, start_bar as f32 + 1.0, 1.0);
                region.len_bars = (end_bar - start_bar) as f32;
                region.audio = Some(audio);
                track.regions.push(region);
            }
            edited.tracks.push(track);
        }
        if edited.markers != project.markers || !replace {
            edited.song_rev += 1;
            *project = edited;
        }
        Ok(imported)
    }
}

pub(crate) fn read(path: &Path, include_audio: bool) -> Result<Prepared, String> {
    let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
    let mut bytes = Vec::new();
    file.take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > MAX_BYTES {
        return Err("OTIO document exceeds the 32 MiB limit".into());
    }
    let timeline: Timeline = serde_json::from_slice(&bytes).map_err(|e| e.to_string())?;
    let base = include_audio.then(|| path.parent().unwrap_or(Path::new(".")));
    timeline.prepare(base)
}

pub(crate) fn from_project(project: &Project, include_audio: bool) -> Result<Timeline, String> {
    let clock = project.tempo_map();
    let fps = project.smpte_rate.frames_per_second();
    let meta = ProjectMeta {
        tempo: project
            .tempo_points()
            .into_iter()
            .map(|p| Tempo {
                beat: p.beat,
                bpm: p.bpm,
                ramp: p.ramp,
            })
            .collect(),
        fps: crate::project_io::smpte_rate_name(project.smpte_rate).into(),
    };
    let mut tracks = Item::new("Stack.1", String::new());
    tracks.markers = project
        .markers
        .iter()
        .map(|marker| OtioMarker {
            schema: "Marker.2".into(),
            name: marker.name.clone(),
            color: standard_color(marker.color).into(),
            metadata: Map::from_iter([(
                "douri_rgba".into(),
                json!(marker.color.to_srgba_unmultiplied()),
            )]),
            marked_range: TimeRange::new(clock.seconds_at(marker.beat) * fps, 0.0, fps),
        })
        .collect();
    if include_audio {
        for track in &project.tracks {
            let mut regions: Vec<_> = track
                .regions
                .iter()
                .filter_map(|r| r.audio.as_ref().map(|audio| (r, audio)))
                .collect();
            regions.sort_by(|(a, _), (b, _)| a.start_bar.total_cmp(&b.start_bar));
            let mut lanes: Vec<(f64, Item)> = Vec::new();
            for (region, audio) in regions {
                let start =
                    clock.seconds_at(project.bar_to_beats(f64::from(region.start_bar) - 1.0));
                let end =
                    clock.seconds_at(project.bar_to_beats(
                        f64::from(region.start_bar) + f64::from(region.len_bars) - 1.0,
                    ));
                let (first, frames) = audio.part();
                let rate = f64::from(audio.file.sample_rate);
                let frames = ((end - start) * rate).round().min(frames as f64);
                if frames <= 0.0 {
                    continue;
                }
                let index = lanes
                    .iter()
                    .position(|(cursor, _)| start >= *cursor - TOLERANCE)
                    .unwrap_or_else(|| {
                        let mut lane = Item::new("Track.1", track.name.clone());
                        lane.kind = Some("Audio".into());
                        lanes.push((0.0, lane));
                        lanes.len() - 1
                    });
                let (cursor, lane) = &mut lanes[index];
                if start > *cursor + TOLERANCE {
                    let mut gap = Item::new("Gap.1", String::new());
                    gap.source_range = Some(TimeRange::new(0.0, (start - *cursor) * fps, fps));
                    lane.children.push(gap);
                }
                let path = &audio.file.path;
                let absolute = if path.is_absolute() {
                    path.clone()
                } else {
                    std::env::current_dir()
                        .map_err(|e| e.to_string())?
                        .join(path)
                };
                let target_url = url::Url::from_file_path(&absolute)
                    .map_err(|()| format!("invalid OTIO media path: {}", path.display()))?;
                let mut clip = Item::new("Clip.2", region.name.clone());
                clip.source_range = Some(TimeRange::new(first as f64, frames, rate));
                clip.media_references.insert(
                    "DEFAULT_MEDIA".into(),
                    MediaReference {
                        schema: "ExternalReference.1".into(),
                        name: String::new(),
                        metadata: Map::new(),
                        available_range: Some(TimeRange::new(0.0, audio.file.frames as f64, rate)),
                        target_url: target_url.to_string(),
                    },
                );
                clip.active_media_reference_key = Some("DEFAULT_MEDIA".into());
                lane.children.push(clip);
                *cursor = start + frames / rate;
            }
            tracks
                .children
                .extend(lanes.into_iter().map(|(_, lane)| lane));
        }
    }
    Ok(Timeline {
        schema: "Timeline.1".into(),
        name: project.name.clone(),
        metadata: Map::from_iter([("douri".into(), json!(meta))]),
        global_start_time: Some(RationalTime::new(project.smpte_offset_frames() as f64, fps)),
        tracks,
    })
}

pub(crate) fn write(path: &Path, timeline: &Timeline) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    serde_json::to_writer_pretty(file, timeline).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cue_colors_and_exact_editorial_times_round_trip_through_tempo_changes() {
        let mut source = Project::empty();
        source.smpte_rate = SmpteRate::Fps23_976;
        source.smpte_start = [1, 0, 0, 8];
        source.tempo = 100.0;
        source.tempo_ramp = true;
        source.tempo_changes.push(TempoPoint {
            beat: 16.0,
            bpm: 75.0,
            ramp: false,
        });
        source.markers.push(Marker {
            beat: 24.123,
            name: "Slate".into(),
            color: theme::ACCENT_CRIMSON,
        });
        let bytes = serde_json::to_vec(&from_project(&source, false).unwrap()).unwrap();
        let decoded: Timeline = serde_json::from_slice(&bytes).unwrap();
        let mut destination = Project::empty();
        assert_eq!(
            decoded
                .prepare(None)
                .unwrap()
                .apply(&mut destination, &Context::default(), false)
                .unwrap(),
            1
        );
        assert_eq!(destination.smpte_rate, source.smpte_rate);
        assert_eq!(destination.smpte_start, source.smpte_start);
        assert_eq!(destination.tempo_changes, source.tempo_changes);
        let cue = &destination.markers[0];
        assert_eq!(
            (&cue.name, cue.color),
            (&source.markers[0].name, source.markers[0].color)
        );
        assert!((cue.beat - 24.123).abs() < 1e-6);
    }

    #[test]
    fn video_trims_and_transitions_do_not_shift_adjacent_cuts() {
        let timeline: Timeline = serde_json::from_value(json!({
            "OTIO_SCHEMA": "Timeline.1",
            "tracks": {
                "OTIO_SCHEMA": "Stack.1",
                "children": [{
                    "OTIO_SCHEMA": "Track.1", "kind": "Video",
                    "children": [
                        {"OTIO_SCHEMA": "Gap.1", "source_range": TimeRange::new(0.0, 25.0, 25.0)},
                        {"OTIO_SCHEMA": "Clip.1", "name": "A", "source_range": TimeRange::new(100.0, 60.0, 30.0),
                         "markers": [{"OTIO_SCHEMA": "Marker.2", "name": "Flash", "color": "RED",
                                      "marked_range": TimeRange::new(115.0, 0.0, 30.0)}]},
                        {"OTIO_SCHEMA": "Transition.1", "in_offset": RationalTime::new(4.0, 25.0),
                         "out_offset": RationalTime::new(5.0, 25.0)},
                        {"OTIO_SCHEMA": "Clip.2", "name": "B", "source_range": TimeRange::new(0.0, 75.0, 25.0)}
                    ]
                }]
            }
        })).unwrap();
        let edits = timeline.prepare(None).unwrap();
        assert!(edits.markers.iter().any(|m| m.name == "Flash"
            && (m.seconds - 1.5).abs() < 1e-8
            && m.color == theme::ACCENT_CRIMSON));
        let offsets: Vec<_> = edits
            .markers
            .iter()
            .filter(|m| m.name == "B")
            .map(|m| m.seconds)
            .collect();
        assert_eq!(offsets, [3.0, 6.0]);
    }

    #[test]
    fn trimmed_audio_and_colocated_cues_survive_file_interchange() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("trimmed.otio");
        let file =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../prowave-engine/tests/fixtures/tone.mka");
        let ctx = Context::default();
        let mut project = Project::empty();
        project.tempo = 120.0;
        project.markers.extend([
            Marker {
                beat: 2.0,
                name: "Cut".into(),
                color: theme::ACCENT_CYAN,
            },
            Marker {
                beat: 2.0,
                name: "Music".into(),
                color: theme::ACCENT_AMBER,
            },
        ]);
        let mut track = Track::new("Music", TrackKind::Audio);
        let mut region = Region::new_midi("Trimmed tone", 1.5, 0.05);
        let mut audio = import::audio_region(AudioFile::open(file).unwrap(), &ctx);
        audio.start_frame = 2_400;
        audio.len_frames = Some(4_800);
        region.audio = Some(audio);
        track.regions.push(region);
        project.tracks = vec![track];
        let exported = from_project(&project, true).unwrap();
        write(&path, &exported).unwrap();
        let mut imported = Project::empty();
        assert_eq!(
            read(&path, true)
                .unwrap()
                .apply(&mut imported, &ctx, false)
                .unwrap(),
            2
        );
        let region = &imported.tracks.last().unwrap().regions[0];
        assert_eq!(region.start_bar, 1.5);
        assert_eq!(region.audio.as_ref().unwrap().part(), (2_400, 4_800));
        assert_eq!(imported.markers, project.markers);
        if let Some(verification) = std::env::var_os("DOURI_OTIO_VERIFY_DIR") {
            write(&PathBuf::from(verification).join("trimmed.otio"), &exported).unwrap();
        }
    }
}
