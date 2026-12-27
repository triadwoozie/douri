//! Project model. UI never mutates the engine directly (see AGENTS.md: Command pattern);
//! this is the UI-side view model until `prowave-engine` lands.
// Some fields (pan, instrument, Bus/Output kinds) are reserved for upcoming mixer/instrument work.
#![allow(dead_code)]
use crate::pattern::{drummer_notes, BarSpec, DrumStyle, DrummerParams, PatternParams};
use egui::Color32;
use prowave_engine::sampler::{LoopMode, Zone};
use prowave_engine::AudioFile;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TrackKind {
    Instrument,
    Audio,
    Drummer,
    /// Aria: vocal regions play background renders of their notes and voicebank.
    Aria,
    Bus,
    Output,
    /// Auxiliary channel strip: gets its sound from a bus, so it has no regions.
    Aux,
    /// Folder (track stack): holds the tracks nested under it and makes no sound itself.
    Folder,
    /// VCA: a fader with Mute and Solo that moves the level of the tracks assigned to it. It
    /// has no sound or regions of its own.
    Vca,
    /// External MIDI: its regions play on a MIDI port and channel (a synthesizer outside the
    /// app) instead of on a software instrument.
    ExternalMidi,
}

impl TrackKind {
    /// Whether tracks of this kind hold regions (Aux and Folder tracks do not).
    pub fn has_regions(self) -> bool {
        matches!(
            self,
            Self::Instrument | Self::Audio | Self::Drummer | Self::ExternalMidi | Self::Aria
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Note {
    pub start: f32, // beats from region start
    pub len: f32,
    pub pitch: u8,
    pub vel: u8,
    /// Muted in the Piano Roll (Logic: Mute tool, Control-M): drawn grey and not played.
    pub mute: bool,
    /// The word or syllable sung on this note, its lyric (see `lyrics.rs`).
    pub lyric: crate::lyrics::Lyric,
    /// Explicit voicebank alias, carried with the note through edits.
    pub phoneme: crate::lyrics::Lyric,
    /// Key into the region's Aria note data; ordinary MIDI notes have no key.
    pub aria_id: Option<std::num::NonZeroU32>,
    pub expression: prowave_engine::note_expression::NoteExpression,
}

/// One pass of a cycle recording.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Take {
    pub notes: Vec<Note>,
    pub controls: Vec<Control>,
    pub audio: Vec<crate::takes::AudioTake>,
}

/// A stretch of a take folder (beats from the region start) that plays this take.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CompSegment {
    pub start: f32,
    pub end: f32,
    pub take: usize,
}

/// Logic's take folder: several takes of the same passage and the comp that plays one of
/// them in each stretch. See `takes.rs`.
#[derive(Clone, Debug, PartialEq)]
pub struct TakeFolder {
    pub takes: Vec<Take>,
    /// Sorted, without gaps or overlaps, covering `0..len`.
    pub comp: Vec<CompSegment>,
    /// Length of the folder in beats.
    pub len: f32,
    /// Shown opened, with a row for each take (not saved).
    pub open: bool,
}

/// A MIDI event in a region: a controller (the sustain pedal is controller 64), pitch bend,
/// channel pressure, or one byte of a System Exclusive message (see the constants below).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Control {
    pub start: f32, // beats from region start
    /// What the event is: a controller number 0-127, or one of the reserved kinds below.
    pub num: u8,
    /// The value: 0-127 for a controller and for channel pressure, 0-16383 (centre 8192) for
    /// pitch bend, one byte (0-255) of a System Exclusive message for [`SYSEX_BYTE`].
    pub val: u16,
}

/// Reserved event kinds (`Control::num` above 127): pitch bend, channel pressure, and one byte of
/// a System Exclusive message. The bytes of one message are consecutive events at the same start,
/// in order: the first is 0xF0 and the last 0xF7.
pub const PITCH_BEND: u8 = 128;
pub const CHANNEL_PRESSURE: u8 = 129;
pub const SYSEX_BYTE: u8 = 130;

#[derive(Clone)]
pub struct Region {
    pub name: String,
    pub start_bar: f32,
    pub len_bars: f32,
    pub notes: Vec<Note>,
    /// Controller events recorded with the notes.
    pub controls: Vec<Control>,
    /// A take folder: the takes of a cycle recording and the comp that picks among them. The
    /// region's own `notes` and `controls` are then the comp, kept up to date by
    /// [`TakeFolder::apply`].
    pub folder: Option<TakeFolder>,
    /// Set for audio regions backed by a file on disk.
    pub audio: Option<AudioRegion>,
    /// Set for an audio region whose file could not be read when the project was opened.
    pub missing: Option<MissingAudio>,
    /// Region inspector parameters (non-destructive, applied when the song is built).
    pub params: RegionParams,
    /// A Pattern or Drummer region: the settings its `notes` are made from.
    pub generated: Option<Generated>,
    /// A region of an Aria track: the words and the voice that sing its notes.
    pub aria: Option<crate::aria_voice::AriaPart>,
}

impl Region {
    /// A new MIDI region without take folders, generator or audio.
    pub fn new_midi(name: impl Into<String>, start_bar: f32, len_bars: f32) -> Self {
        Self {
            name: name.into(),
            start_bar: start_bar.max(1.0),
            len_bars: len_bars.max(1.0 / 64.0),
            notes: Vec::new(),
            controls: Vec::new(),
            folder: None,
            audio: None,
            missing: None,
            params: RegionParams::default(),
            generated: None,
            aria: None,
        }
    }

    /// Recorded or imported audio. Aria's audio is a cache; its notes stay editable.
    pub fn is_audio(&self) -> bool {
        self.aria.is_none()
            && (self.audio.is_some()
                || self.missing.is_some()
                || self.folder.as_ref().is_some_and(TakeFolder::has_audio))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MissingAudio {
    pub source: std::path::PathBuf,
    pub flex: Option<prowave_project::FlexDoc>,
}

impl MissingAudio {
    pub fn shown(&self) -> String {
        crate::project_io::shown_media(&self.source)
    }
}

/// What makes the notes of a Pattern or Drummer region (see `pattern.rs`).
#[derive(Clone, Debug, PartialEq)]
pub enum Generator {
    Pattern(PatternParams),
    Drummer(DrummerParams),
    Session(crate::session_player::SessionPlayerParams),
}

/// A region whose notes are made from settings. The notes are made again whenever the
/// settings, the length of the region or the bars under it change.
#[derive(Clone, Debug, PartialEq)]
pub struct Generated {
    pub source: Generator,
    /// What the notes were last made for: the bars the region covers (see
    /// [`Project::generated_key`]).
    pub made_for: u64,
    /// The region's start, length and the song revision when `made_for` was last compared with
    /// the bars, so a frame in which none changed does not look at the bars again.
    pub seen: (u32, u32, u64),
}

impl Generated {
    pub fn new(source: Generator) -> Self {
        Self {
            source,
            made_for: 0,
            seen: (0, 0, 0),
        }
    }
}

/// Most bars the notes of a generated region are made for.
const MAX_GENERATED_BARS: usize = 1024;

/// Logic Pro Region Inspector values.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum PitchSource {
    #[default]
    Off,
    Scale,
    Root,
}

impl PitchSource {
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Scale => "Scale",
            Self::Root => "Root",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum DefaultRegionType {
    #[default]
    Select,
    Midi,
    Pattern,
    Audio,
}

impl DefaultRegionType {
    pub fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Midi => "MIDI",
            Self::Pattern => "Pattern",
            Self::Audio => "Audio",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum FreezeMode {
    #[default]
    PreFader,
    SourceOnly,
}

impl FreezeMode {
    pub fn label(self) -> &'static str {
        match self {
            Self::PreFader => "Pre Fader",
            Self::SourceOnly => "Source Only",
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct RegionParams {
    /// Edit-session identity for an imported placement; not a playback parameter.
    pub(crate) bundle_id: u64,
    pub mute: bool,
    /// Playback quantize grid in beats (`None` = Off).
    pub quantize: Option<f32>,
    /// Semitones.
    pub transpose: i8,
    /// Added to every note velocity.
    pub velocity: i8,
    /// Audio regions (Logic: Region Inspector Gain, Fade In / Out, Curve, Reverse), applied
    /// non-destructively by the engine. Gain in dB; fades in quarter-note beats.
    pub gain_db: f32,
    pub fade_in: f32,
    pub fade_out: f32,
    pub fade_curve: prowave_engine::FadeCurve,
    pub reverse: bool,
    /// Audio regions: where in the file the region starts, in seconds.
    pub offset_secs: f64,
    /// Crossfade with the audio region this one overlaps (Logic: Drag > X-Fade): it fades in
    /// over the overlap while the earlier region fades out, with the region's curve.
    pub crossfade: bool,
    /// Loop length in quarter notes; 0 = no loop.
    pub loop_beats: f32,
    /// Playback quantize swing (0% to 100%).
    pub q_swing: f32,
    /// The region's own colour, or `None` for its track's colour.
    pub color: Option<egui::Color32>,
    /// Locked to SMPTE / timeline position (Logic: Lock SMPTE Position). Locked clips are protected
    /// against split, marquee cuts, and cycle clear operations.
    pub locked: bool,
    /// Velocity scaling (Logic: Dynamics, 100% is normal, 1..=800).
    pub dynamics: u16,
    /// Note length scaling (Logic: Gate Time, 100% is normal, 10..=400).
    pub gate_time: u16,
    /// Truncate notes at region boundary (Logic: Clip Length).
    pub clip_length: bool,
    /// Blends note velocities toward the quantized grid velocity (0% to 100%).
    pub q_velocity: f32,
    /// Blends note durations toward the quantized grid step length (0% to 100%).
    pub q_length: f32,
    /// Spreads simultaneous chord notes sequentially by pitch order (-50 ms to +50 ms).
    pub q_flam: i16,
    /// Restricts quantization only to notes within threshold distance of the grid (0 to 127 ticks / 0% to 100%).
    pub q_range: u8,
    /// Scales how far notes move toward quantized grid position (0% to 100%, default 100%).
    pub q_strength: f32,
    /// Region timing offset in ticks (-480 to +480 tk at 480 PPQ).
    pub delay_ticks: i16,
    /// Pitch transposition reference source (`Off`, `Scale`, `Root`).
    pub pitch_source: PitchSource,
}

impl Default for RegionParams {
    fn default() -> Self {
        Self {
            bundle_id: 0,
            mute: false,
            quantize: None,
            transpose: 0,
            velocity: 0,
            gain_db: 0.0,
            fade_in: 0.0,
            fade_out: 0.0,
            fade_curve: prowave_engine::FadeCurve::EqualPower,
            reverse: false,
            offset_secs: 0.0,
            crossfade: false,
            loop_beats: 0.0,
            q_swing: 0.0,
            color: None,
            locked: false,
            dynamics: 100,
            gate_time: 100,
            clip_length: true,
            q_velocity: 0.0,
            q_length: 0.0,
            q_flam: 0,
            q_range: 0,
            q_strength: 100.0,
            delay_ticks: 0,
            pitch_source: PitchSource::Off,
        }
    }
}

/// Project Settings > Metronome: the click's level range in dB, and where it starts (the
/// engine's own, about -10.5 dB).
pub const MIN_CLICK_DB: f32 = -60.0;
pub const DEFAULT_CLICK_DB: f32 = -10.5;
/// Project Settings > Recording: the most bars of count-in.
pub const MAX_COUNT_IN_BARS: u8 = 4;
/// Project Settings > Tuning: Logic's range for A4 in Hz.
pub const MIN_TUNING_HZ: f32 = 427.0;
pub const MAX_TUNING_HZ: f32 = 453.0;

/// Logic Pro's region gain range, in dB.
pub const MIN_REGION_GAIN: f32 = -96.0;
pub const MAX_REGION_GAIN: f32 = 24.0;

impl RegionParams {
    /// The audio edits as the engine applies them.
    pub fn clip_edit(&self) -> prowave_engine::ClipEdit {
        prowave_engine::ClipEdit {
            gain_db: self.gain_db,
            fade_in_beats: self.fade_in as f64,
            fade_out_beats: self.fade_out as f64,
            fade_curve: self.fade_curve,
            reverse: self.reverse,
        }
    }

    /// Region gain that brings a file whose loudest sample is `peak` (0..1) to 0 dBFS
    /// (Logic: Normalize Region Gain). `None` for a silent file.
    pub fn normalize_gain(peak: f32) -> Option<f32> {
        (peak.is_finite() && peak > 1e-6)
            .then(|| (-20.0 * peak.log10()).clamp(MIN_REGION_GAIN, MAX_REGION_GAIN))
    }
}

/// One send slot of a channel strip (Logic: "Bus 1" with a level knob). The engine copies the
/// strip's signal to the bus; the Aux strip that listens to the bus plays it.
#[derive(Clone, Copy, PartialEq, Default, Debug)]
pub struct SendSlot {
    /// Bus number 1..=[`prowave_engine::MAX_BUSES`], or `None` for an empty slot.
    pub bus: Option<u16>,
    /// 0..=1 send level (the knob; see `prowave_engine::send_gain`).
    pub level: f32,
    /// Pre-fader send (shown with the "eye" icon).
    pub pre: bool,
}

/// Most sends in one channel strip.
pub const MAX_SENDS: usize = prowave_engine::MAX_SENDS;

/// One effect in a channel strip's Audio FX slot (Logic: a plug-in): what it is, whether it is
/// bypassed, and its settings in the units of `FxKind::params`.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Insert {
    pub kind: prowave_engine::FxKind,
    pub bypass: bool,
    pub params: [f32; prowave_engine::MAX_FX_PARAMS],
    /// For a Space Designer set to `IR Type` 2: the impulse-response file it plays.
    pub ir_file: Option<crate::ir_files::IrFileId>,
    /// For Amp Designer in Capture mode: the `.nam` / `.namb` capture file.
    pub nam_file: Option<crate::nam_files::NamFileId>,
    /// For a legacy LADSPA insert: its plug-in id (`params` stores normalized controls).
    pub plugin: Option<crate::plugins::PluginId>,
    /// A hosted plug-in: its number in `crate::hosted_plugins`, or 0 for anything else.
    /// The plug-in keeps its own settings; `params` is unused.
    pub hosted: u32,
}

impl Insert {
    /// A new effect of `kind` with its default settings.
    pub fn new(kind: prowave_engine::FxKind) -> Self {
        Self {
            kind,
            bypass: false,
            params: kind.defaults(),
            ir_file: None,
            nam_file: None,
            plugin: None,
            hosted: 0,
        }
    }

    /// A legacy LADSPA insert with the plug-in's default settings, for project tests.
    #[cfg(test)]
    pub fn new_plugin(plugin: crate::plugins::PluginId) -> Self {
        Self {
            kind: prowave_engine::FxKind::Plugin,
            bypass: false,
            params: crate::plugins::default_params(plugin),
            ir_file: None,
            nam_file: None,
            plugin: Some(plugin),
            hosted: 0,
        }
    }

    /// The hosted plug-in with number `hosted` in `crate::hosted_plugins`.
    pub fn new_hosted(hosted: u32) -> Self {
        Self {
            hosted,
            ..Self::new(prowave_engine::FxKind::Plugin)
        }
    }

    /// The effect's kind name; for a plug-in see [`Insert::label`].
    pub fn name(&self) -> &'static str {
        if self.hosted != 0 {
            crate::hosted_plugins::name(self.hosted)
        } else {
            self.kind.name()
        }
    }

    /// What the strip's slot and the effect window show: the plug-in's own name for a plug-in.
    pub fn label(&self) -> String {
        match self.plugin {
            Some(id) => crate::plugins::name(id),
            None if self.hosted != 0 => crate::hosted_plugins::name(self.hosted).to_string(),
            None => crate::fx_ui::effect_name(self.kind).to_string(),
        }
    }
}

/// The effects a Library patch names (names that are no effect here are left out).
pub fn inserts_from_names(names: &[&str]) -> Vec<Insert> {
    names
        .iter()
        .filter_map(|n| prowave_engine::FxKind::from_name(n))
        .map(Insert::new)
        .take(prowave_engine::MAX_INSERTS)
        .collect()
}

/// Logic's automation modes of a channel strip.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum AutoMode {
    Off,
    /// Plays the automation back.
    #[default]
    Read,
    /// Plays it back until the control is touched, writes while it is held, and returns to
    /// the automation when it is let go.
    Touch,
    /// Like Touch, but keeps writing after the control is let go, until playback stops.
    Latch,
    /// Writes the control's value all the time while playing.
    Write,
}

impl AutoMode {
    pub const ALL: [AutoMode; 5] = [
        AutoMode::Off,
        AutoMode::Read,
        AutoMode::Touch,
        AutoMode::Latch,
        AutoMode::Write,
    ];

    pub fn label(self) -> &'static str {
        match self {
            AutoMode::Off => "Off",
            AutoMode::Read => "Read",
            AutoMode::Touch => "Touch",
            AutoMode::Latch => "Latch",
            AutoMode::Write => "Write",
        }
    }
}

/// What an automation lane moves and its points (the engine's own types).
pub use prowave_engine::{AutoPoint, AutoTarget};

/// The automation of one effect parameter: slot and parameter number, and the points, whose
/// values are positions 0..=1 along the parameter's range.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct FxLane {
    pub slot: u8,
    pub param: u8,
    pub points: Vec<AutoPoint>,
}

/// The automation of one send level: the send slot (0..MAX_SENDS), and the points, whose values
/// are knob positions 0..=1.
#[derive(Clone, PartialEq, Debug, Default)]
pub struct SendLane {
    pub slot: u8,
    pub points: Vec<AutoPoint>,
}

/// Automation of one channel strip: a lane for the fader (dB), one for the pan knob, one for
/// each effect parameter and one for each send level, as points in order of beat, and what the
/// strip is doing with them.
#[derive(Clone, Default, PartialEq, Debug)]
pub struct Automation {
    pub mode: AutoMode,
    pub volume: Vec<AutoPoint>,
    pub pan: Vec<AutoPoint>,
    pub fx: Vec<FxLane>,
    pub sends: Vec<SendLane>,
    /// The gesture's recording target. Touch clears it on release; Latch and Write clear
    /// it at stop. Not saved.
    pub held: Option<AutoTarget>,
    /// The displayed lane, and the Write target until a control moves. Not saved.
    pub shown: AutoTarget,
    /// The beat and value last written in this pass, so the next write replaces what lies
    /// between. Not saved.
    pub last: Option<(f64, f32)>,
}

/// Points closer than this (in beats) are written as one unless the value moves.
const WRITE_STEP: f64 = 0.125;

impl Automation {
    /// The points of the lane of `target` (none if it has no lane).
    pub fn lane(&self, target: AutoTarget) -> &[AutoPoint] {
        match target {
            AutoTarget::Volume => &self.volume,
            AutoTarget::Pan => &self.pan,
            AutoTarget::Fx { slot, param } => self
                .fx
                .iter()
                .find(|l| l.slot == slot && l.param == param)
                .map_or(&[], |l| &l.points),
            AutoTarget::Send { slot } => self
                .sends
                .iter()
                .find(|l| l.slot == slot)
                .map_or(&[], |l| &l.points),
        }
    }

    /// The points of the lane of `target`, made if it had none (see [`Automation::prune`]).
    pub fn lane_mut(&mut self, target: AutoTarget) -> &mut Vec<AutoPoint> {
        match target {
            AutoTarget::Volume => &mut self.volume,
            AutoTarget::Pan => &mut self.pan,
            AutoTarget::Fx { slot, param } => {
                let i = match self
                    .fx
                    .iter()
                    .position(|l| l.slot == slot && l.param == param)
                {
                    Some(i) => i,
                    None => {
                        self.fx.push(FxLane {
                            slot,
                            param,
                            points: Vec::new(),
                        });
                        self.fx.len() - 1
                    }
                };
                &mut self.fx[i].points
            }
            AutoTarget::Send { slot } => {
                let i = match self.sends.iter().position(|l| l.slot == slot) {
                    Some(i) => i,
                    None => {
                        self.sends.push(SendLane {
                            slot,
                            points: Vec::new(),
                        });
                        self.sends.len() - 1
                    }
                };
                &mut self.sends[i].points
            }
        }
    }

    /// Every lane (the fader's and the pan's first), with its points; for walking over them
    /// without making a list.
    pub fn lanes(&self) -> impl Iterator<Item = (AutoTarget, &[AutoPoint])> {
        [
            (AutoTarget::Volume, &self.volume[..]),
            (AutoTarget::Pan, &self.pan[..]),
        ]
        .into_iter()
        .chain(self.fx.iter().map(|l| {
            (
                AutoTarget::Fx {
                    slot: l.slot,
                    param: l.param,
                },
                &l.points[..],
            )
        }))
        .chain(
            self.sends
                .iter()
                .map(|l| (AutoTarget::Send { slot: l.slot }, &l.points[..])),
        )
    }

    /// Whether any lane has points.
    pub fn has_lane(&self) -> bool {
        self.lanes().any(|(_, pts)| !pts.is_empty())
    }

    /// Takes away the effect and send lanes that have no points.
    pub fn prune(&mut self) {
        self.fx.retain(|l| !l.points.is_empty());
        self.sends.retain(|l| !l.points.is_empty());
    }

    /// Whether the engine plays the lane of `target` (rather than the fader or knob).
    pub fn follows(&self, target: AutoTarget) -> bool {
        match self.mode {
            AutoMode::Off | AutoMode::Write => false,
            AutoMode::Read => true,
            AutoMode::Touch | AutoMode::Latch => self.held != Some(target),
        }
    }

    /// The lane's value at `beat`, if the strip plays the lane and it has points.
    pub fn played(&self, target: AutoTarget, beat: f64) -> Option<f32> {
        if !self.follows(target) {
            return None;
        }
        prowave_engine::lane_value(self.lane(target), beat)
    }

    /// The most points one lane keeps.
    pub const MAX_POINTS: usize = prowave_engine::MAX_AUTO_POINTS;

    /// Sets the point at `beat` (adds it, or moves the value of the one already there),
    /// keeping the lane in order.
    pub fn set_point(&mut self, target: AutoTarget, beat: f64, value: f32) {
        if !beat.is_finite() || !value.is_finite() || beat < 0.0 {
            return;
        }
        let (lo, hi) = Self::range(target);
        let value = value.clamp(lo, hi);
        let pts = self.lane_mut(target);
        let i = pts.partition_point(|p| p.beat < beat);
        if i < pts.len() && (pts[i].beat - beat).abs() < 1e-9 {
            pts[i].value = value;
        } else if pts.len() < Self::MAX_POINTS {
            pts.insert(i, AutoPoint::new(beat, value));
        }
        self.prune();
    }

    /// The range of a lane's values (an effect's lane holds positions 0..=1).
    pub fn range(target: AutoTarget) -> (f32, f32) {
        match target {
            AutoTarget::Volume => (-60.0, 6.0),
            AutoTarget::Pan => (-1.0, 1.0),
            AutoTarget::Fx { .. } | AutoTarget::Send { .. } => (0.0, 1.0),
        }
    }

    /// Writes the control's value while playing: the points between the last write of this
    /// pass and `beat` are replaced by the new one. Writes close together are skipped unless
    /// the value moved, or `force` (the end of a pass).
    pub fn write(&mut self, target: AutoTarget, beat: f64, value: f32, force: bool) {
        if !beat.is_finite() || !value.is_finite() {
            return;
        }
        let moved = match target {
            AutoTarget::Volume => 0.1,
            AutoTarget::Pan => 0.01,
            AutoTarget::Fx { .. } | AutoTarget::Send { .. } => 0.004,
        };
        let last = self.last.filter(|(b, _)| beat >= *b);
        if let Some((lb, lv)) = last {
            if !force && beat - lb < WRITE_STEP && (value - lv).abs() < moved {
                return;
            }
            self.lane_mut(target)
                .retain(|p| p.beat <= lb || p.beat > beat);
        }
        self.set_point(target, beat, value);
        self.last = Some((beat, value));
    }

    /// Ends the pass: the next write starts a new one.
    pub fn end_pass(&mut self) {
        self.last = None;
    }

    /// Removes every point of every lane.
    pub fn clear(&mut self) {
        self.volume.clear();
        self.pan.clear();
        self.fx.clear();
        self.sends.clear();
        self.last = None;
    }

    /// The effect in `slot` was taken away: its lanes go, those of later effects move up.
    pub fn insert_removed(&mut self, slot: usize) {
        self.fx.retain(|l| l.slot as usize != slot);
        for l in self.fx.iter_mut().filter(|l| l.slot as usize > slot) {
            l.slot -= 1;
        }
        self.drop_stale_state();
    }

    /// The effects in slots `a` and `b` changed places.
    pub fn insert_swapped(&mut self, a: usize, b: usize) {
        for l in self.fx.iter_mut() {
            if l.slot as usize == a {
                l.slot = b as u8;
            } else if l.slot as usize == b {
                l.slot = a as u8;
            }
        }
        self.drop_stale_state();
    }

    /// The effect in `slot` was replaced by another kind: its lanes mean nothing now.
    pub fn insert_replaced(&mut self, slot: usize) {
        self.fx.retain(|l| l.slot as usize != slot);
        self.drop_stale_state();
    }

    /// Forget what was written or held about a lane that moved or went.
    fn drop_stale_state(&mut self) {
        self.last = None;
        if matches!(self.held, Some(AutoTarget::Fx { .. })) {
            self.held = None;
        }
        if matches!(self.shown, AutoTarget::Fx { .. }) {
            self.shown = AutoTarget::Volume;
        }
    }
}

/// A mix group (Logic: Group): tracks whose controls move together. The attributes say which.
#[derive(Clone, PartialEq, Debug)]
pub struct MixGroup {
    pub name: String,
    /// Moving one fader moves the others by the same number of dB.
    pub volume: bool,
    pub pan: bool,
    pub mute: bool,
    pub solo: bool,
}

/// Most mix groups in a project.
pub const MAX_GROUPS: usize = 64;

impl MixGroup {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            volume: true,
            pan: true,
            mute: true,
            solo: true,
        }
    }
}

/// Logic Pro Track Inspector values for instrument tracks.
#[derive(Clone, Copy, PartialEq)]
pub struct TrackParams {
    pub transpose: i8,
    pub velocity: i8,
    /// Lowest/highest MIDI note that plays (Key Limit).
    pub key_limit: (u8, u8),
    /// Lowest/highest velocity that plays (Vel Limit).
    pub vel_limit: (u8, u8),
    /// Track playback delay in milliseconds (-99 to +99 ms).
    pub delay_ms: i16,
    /// Ignores region/global transpose when true.
    pub no_transpose: bool,
    /// Ignores controller reset commands when true.
    pub no_reset: bool,
    /// The Groove Track: the one whose timing the following tracks take (see `groove.rs`).
    pub groove: bool,
    /// Plays with the Groove Track's timing.
    pub follow_groove: bool,
    /// Default region type created on this track.
    pub default_region_type: DefaultRegionType,
    /// Internal MIDI input routing from another track index (`None` = Off).
    pub internal_midi_in: Option<usize>,
    /// Track freeze mode (`Pre Fader` or `Source Only`).
    pub freeze_mode: FreezeMode,
    /// Whether Flex Time/Pitch is enabled on this track.
    pub flex_enabled: bool,
    /// Active Flex algorithm for this track (`None` = Off).
    pub flex_mode: Option<prowave_engine::FlexMode>,
    /// Flex Pitch Formant Track ratio (`0.0..=1.0`).
    pub formant_track: f32,
    /// Flex Pitch Formant Shift in semitones (`-12.0..=12.0`).
    pub formant_shift: f32,
    /// Flex Pitch Formants mode (`Keep Unvoiced Formants` / `Process Always`).
    pub formants_mode: prowave_engine::FormantMode,
}

impl Default for TrackParams {
    fn default() -> Self {
        Self {
            transpose: 0,
            velocity: 0,
            key_limit: (0, 127),
            vel_limit: (1, 127),
            delay_ms: 0,
            no_transpose: false,
            no_reset: false,
            groove: false,
            follow_groove: false,
            default_region_type: DefaultRegionType::Select,
            internal_midi_in: None,
            freeze_mode: FreezeMode::PreFader,
            flex_enabled: false,
            flex_mode: None,
            formant_track: 0.0,
            formant_shift: 0.0,
            formants_mode: prowave_engine::FormantMode::KeepUnvoicedFormants,
        }
    }
}

#[derive(Clone)]
pub struct AudioRegion {
    pub file: AudioFile,
    /// Min/max overview, filled by a background thread after import.
    pub peaks: Arc<OnceLock<Vec<(f32, f32)>>>,
    /// Flex Time and Flex Pitch: when set, `file` is the sound made from this edit.
    pub flex: Option<crate::flex_edit::FlexEdit>,
    /// Where the region's sound starts in `file`, in the file's own frames: 0 for a region
    /// that plays its file from the start. Split puts the right-hand piece further in.
    pub start_frame: u64,
    /// How many frames of the file the region plays from `start_frame`; `None` plays to the
    /// end of the file (the case of every region that was not split).
    pub len_frames: Option<u64>,
}

impl AudioRegion {
    /// A region that plays `file` from its start to its end.
    pub fn whole(file: AudioFile, peaks: Arc<OnceLock<Vec<(f32, f32)>>>) -> Self {
        Self {
            file,
            peaks,
            flex: None,
            start_frame: 0,
            len_frames: None,
        }
    }

    /// The frames of the file the region plays: where it starts and how many (to the end of the
    /// file when it is not cut short), kept inside the file.
    pub fn part(&self) -> (u64, u64) {
        let frames = self.file.frames;
        let start = self.start_frame.min(frames);
        (
            start,
            self.len_frames
                .unwrap_or(frames - start)
                .min(frames - start),
        )
    }

    /// Whether the region plays only a piece of its file (as the parts of a split do).
    pub fn plays_part(&self) -> bool {
        self.part() != (0, self.file.frames)
    }

    /// The part of the file the engine streams for this region.
    pub fn span(&self) -> prowave_engine::FileSpan {
        prowave_engine::FileSpan {
            start: self.start_frame,
            len: self.len_frames,
        }
    }

    /// The part of the file's overview (`peaks`, one entry per slice of the whole file) that
    /// the region plays. The whole overview when the region plays the whole file.
    pub fn peaks_part<'a>(&self, peaks: &'a [(f32, f32)]) -> &'a [(f32, f32)] {
        let (start, len) = self.part();
        let frames = self.file.frames.max(1) as f64;
        let n = peaks.len() as f64;
        let hi = (((start + len) as f64 / frames) * n).ceil() as usize;
        let hi = hi.min(peaks.len());
        let lo = ((start as f64 / frames) * n).floor() as usize;
        &peaks[lo.min(hi)..hi]
    }
}

/// A Marbble synthesizer (`builtin:tre`..`builtin:onda`) or `builtin:sampler` attached to a track.
#[derive(Clone, Debug, PartialEq)]
pub struct MarbbleInstUse {
    pub id: String,
    pub params: std::collections::BTreeMap<u32, f32>,
}

impl MarbbleInstUse {
    pub fn new(id: &str) -> Self {
        let mut params = std::collections::BTreeMap::new();
        if let Some(info) = prowave_engine::marbble_dsp::instrument::find(id) {
            for p in info.params {
                params.insert(p.id, p.default);
            }
        }
        Self {
            id: id.to_string(),
            params,
        }
    }
}

#[derive(Clone)]
pub struct Track {
    pub(crate) bundle_id: u64,
    pub name: String,
    pub kind: TrackKind,
    pub color: Color32,
    pub mute: bool,
    pub solo: bool,
    pub rec: bool,
    /// Input monitoring ("I" button, audio tracks only).
    pub monitor: bool,
    /// The input an audio track records.
    pub input: prowave_engine::InputSource,
    /// The bus the strip plays into; 0 is Stereo Out (the mixer's Output slot).
    pub output: u16,
    /// For an Aux strip made to listen to one bus (Logic makes one when a send goes to a bus
    /// nothing listens to): that bus. 0 for the others, which listen to the bus of their rank
    /// (the first Aux to Bus 1, and so on).
    pub aux_bus: u16,
    pub volume_db: f32,
    pub pan: f32,
    pub surround_pan: Option<[f32; 2]>,
    pub inserts: Vec<Insert>,
    pub instrument: Option<&'static str>,
    pub regions: Vec<Region>,
    pub(crate) live_cells: crate::live_grid::Cells,
    pub params: TrackParams,
    /// Sends to buses, in slot order (up to [`MAX_SENDS`]; an emptied slot is removed).
    pub sends: Vec<SendSlot>,
    pub auto: Automation,
    /// The mix group (index into `Project::groups`) the track belongs to.
    pub group: Option<usize>,
    /// Library category of the loaded patch (drives the track icon), if any.
    pub category: Option<&'static str>,
    /// Individual track height as a factor of the global track zoom (Logic: drag the lower
    /// edge of a track). 1.0 = the zoom slider's height.
    pub height: f32,
    /// Folder nesting level, 0 at the top. A track belongs to the closest `Folder` track above
    /// it with a lower level.
    pub indent: u8,
    /// A `Folder` track whose tracks are hidden in the Tracks area.
    pub folded: bool,
    /// Hidden in the Tracks area (Logic: the track header's Hide key, Control-H); it still plays.
    pub hidden: bool,
    /// The `Vca` track (its index in the project) that moves this track's level, if any.
    pub vca: Option<usize>,
    /// External MIDI tracks: the MIDI output port (by name) and the channel, 1-16.
    pub midi_port: Option<String>,
    pub midi_channel: u8,
    /// External MIDI tracks: the program (sound) and bank sent when the track is routed; `None`
    /// leaves the device as it is.
    pub midi_program: Option<u8>,
    pub midi_bank: Option<u16>,
    /// MIDI FX: effects that change the notes the track plays (see `midi_fx.rs`).
    pub midi_fx: Vec<crate::midi_fx::FxSlot>,
    pub macro_midi_cc: [Option<u8>; 8],
    /// A SoundFont (`.sf2`) instrument the track plays instead of its synth patch.
    pub soundfont: Option<SoundFontUse>,
    /// The Sampler the track plays instead of its synth patch or SoundFont (it wins over a
    /// SoundFont): an SFZ or EXS instrument, or one audio file across the keyboard.
    pub sampler: Option<SamplerUse>,
    /// The physically modelled Electric Piano the track plays instead of its synth patch or
    /// SoundFont (it wins over a SoundFont).
    pub epiano: Option<EPianoUse>,
    /// Deepwater, the sub bass the track plays (it wins over a Sampler, an Electric Piano and a
    /// SoundFont).
    pub deepwater: Option<DeepwaterUse>,
    /// The Drum Machine the track plays: sixteen pads on the keys 36 to 51 (it wins over the
    /// Sampler and a SoundFont).
    pub drums: Option<crate::drum_kit::DrumsUse>,
    /// The tuned 808 Bass synthesizer or sample player.
    pub bass808: Option<prowave_engine::Bass808Spec>,
    /// A Marbble synthesizer or sampler (`Tre`, `Sei`, `Cinque`, `Uno`, `Sedici`, `Onda`, `Sampler`).
    pub marbble_inst: Option<MarbbleInstUse>,
    pub studio_inst: Option<prowave_project::StudioInstrumentDoc>,
    /// Whether the track's Software Instrument slot is bypassed without unloading it.
    pub instrument_bypass: bool,
    /// A hosted CLAP, VST3 or Audio Unit instrument plug-in: its slot in `hosted_plugins`, or 0.
    pub hosted_instrument: u32,
    /// Software instrument / MIDI input port filter (`None` = All).
    pub midi_in_port: Option<String>,
    /// Software instrument / MIDI input channel filter (`None` = All, or 1..=16).
    pub midi_in_channel: Option<u8>,
    /// The icon the user picked (Track > Assign Track Icon); `None` is the automatic one.
    pub icon: Option<crate::track_icons::IconKind>,
    /// The parent of a Summing Stack (Track > Create Track Stack > Summing Stack): an Aux strip
    /// that listens to the bus its children send their output to. Its children are the tracks
    /// indented under it, as in a folder stack.
    pub summing_stack: bool,
    /// Plug-in instrument slot (AU / Singer).
    pub au_instrument: Option<crate::plugins::PluginSlot>,
    /// Plug-in effect slots.
    pub au_effects: Vec<crate::plugins::PluginSlot>,
}

/// The Sampler on a track: where its sounds come from, and its dials (see
/// `prowave_engine::sampler::dial`).
#[derive(Clone, Debug, PartialEq)]
pub struct SamplerUse {
    pub source: crate::sampler_load::SamplerSource,
    pub params: [f32; prowave_engine::sampler::PARAMS],
    /// What the Sampler window's wave and controls say about the zones (see [`SamplerView`]).
    pub view: SamplerView,
}

impl SamplerUse {
    /// A Sampler for `source` with the dials at their start values.
    pub fn new(source: crate::sampler_load::SamplerSource) -> Self {
        let mut view = SamplerView::default();
        if let crate::sampler_load::SamplerSource::Audio { root, looped, .. } = &source {
            view.root_key = (*root).min(127);
            view.loop_mode = if *looped {
                LoopMode::Continuous
            } else {
                LoopMode::NoLoop
            };
        }
        Self {
            source,
            params: prowave_engine::sampler::defaults(),
            view,
        }
    }
}

/// How a track's Sampler plays its zones: the Quick Sampler window's upper section and the
/// controls under it. The zones themselves are built by `sampler_load.rs` from `SamplerUse`;
/// these are the few choices that overlay them (see `sampler_ui::apply`).
#[derive(Clone, Debug, PartialEq)]
pub struct SamplerView {
    /// The four modes above the waveform: Classic, One Shot, Slice, Recorder.
    pub mode: prowave_engine::sampler::SamplerMode,
    /// The key the sample sounds at in Classic and One Shot mode.
    pub root_key: u8,
    /// Tuning of the root key, in cents.
    pub tune_cents: f32,
    /// The start and end of the part that plays, as fractions of the sample.
    pub start: f32,
    pub end: f32,
    /// Fade in and fade out lengths, 0 to 1 of the part that plays.
    pub fade_in: f32,
    pub fade_out: f32,
    /// The loop, as fractions of the sample, and its mode.
    pub loop_start: f32,
    pub loop_end: f32,
    pub loop_mode: prowave_engine::sampler::LoopMode,
    /// The Snap menu: 0 Off, 1 Zero-X, 2 Beat, 3 Grid.
    pub snap: usize,
    /// The waveform's vertical zoom, 0 (default) to 1 (tallest).
    pub zoom: f32,
    /// The Sub view under the wave buttons: Main or Detail.
    pub detail: bool,
    /// The slice key the first slice is mapped to in Slice mode.
    pub slice_key: u8,
    /// The top of the Slice page's transient sensitivity.
    pub sensitivity: f32,
    /// Plays the part from its end back to its start (the Playback button's Reverse).
    pub reverse: bool,
    /// Retunes the sample's rate to the project tempo (the Follow Tempo button).
    pub follow_tempo: bool,
    /// The playback rate multiplier (the Speed field).
    pub speed: f32,
}

impl Default for SamplerView {
    fn default() -> Self {
        Self {
            mode: prowave_engine::sampler::SamplerMode::Classic,
            root_key: 60,
            tune_cents: 0.0,
            start: 0.0,
            end: 1.0,
            fade_in: 0.0,
            fade_out: 0.0,
            loop_start: 0.0,
            loop_end: 1.0,
            loop_mode: prowave_engine::sampler::LoopMode::NoLoop,
            snap: 1,
            zoom: 0.0,
            detail: false,
            slice_key: 36,
            sensitivity: 0.65,
            reverse: false,
            follow_tempo: false,
            speed: 1.0,
        }
    }
}

impl SamplerView {
    /// The view of `source`'s zones as they were built (an audio source's root and loop, and
    /// the start, end and loop of its first zone).
    pub fn from_source(source: &crate::sampler_load::SamplerSource, zones: &[Zone]) -> Self {
        let mut view = Self::default();
        if let crate::sampler_load::SamplerSource::Audio { root, looped, .. } = source {
            view.root_key = (*root).min(127);
            if *looped {
                view.loop_mode = LoopMode::Continuous;
            }
        }
        if let Some(z) = zones.first() {
            let frames = z.sample.frames.len().max(1) as f32;
            view.start = z.start as f32 / frames;
            view.end = z.end as f32 / frames;
            view.loop_start = z.loop_start as f32 / frames;
            view.loop_end = z.loop_end as f32 / frames;
            view.root_key = z.root_key;
            view.tune_cents = z.tune_cents;
            view.loop_mode = z.loop_mode;
        }
        view
    }

    /// `view` clamped into what the window allows (a project file can hold anything).
    pub fn clamped(mut self) -> Self {
        let frac = |x: f32| {
            if x.is_finite() {
                x.clamp(0.0, 1.0)
            } else {
                0.0
            }
        };
        self.root_key = self.root_key.min(127);
        self.tune_cents = if self.tune_cents.is_finite() {
            self.tune_cents.clamp(-4800.0, 4800.0)
        } else {
            0.0
        };
        self.start = frac(self.start);
        self.end = frac(self.end).max(self.start);
        self.fade_in = frac(self.fade_in).min(1.0 - self.start);
        self.fade_out = frac(self.fade_out).min(1.0 - self.end.max(self.start));
        self.loop_start = frac(self.loop_start);
        self.loop_end = frac(self.loop_end).max(self.loop_start);
        self.snap = self.snap.min(3);
        self.zoom = frac(self.zoom);
        self.slice_key = self.slice_key.min(127);
        self.sensitivity = if self.sensitivity.is_finite() {
            self.sensitivity.clamp(0.05, 1.0)
        } else {
            0.65
        };
        self.speed = if self.speed.is_finite() {
            self.speed.clamp(0.25, 4.0)
        } else {
            1.0
        };
        self
    }

    /// Applies the view's choices to the zones an instrument was built with: the mode's loop
    /// and one-shot behaviour, the root key and tuning, the start, end, fades and loop.
    pub fn apply(&self, zones: &mut [Zone]) {
        self.apply_with_tempo(zones, 0.0);
    }

    /// [`SamplerView::apply`], with the project tempo for a view that follows it (the sample's
    /// loop is taken as one bar, so its speed is the project tempo over the sample's own).
    pub fn apply_with_tempo(&self, zones: &mut [Zone], tempo: f32) {
        for z in zones.iter_mut() {
            let frames = z.sample.frames.len();
            // A single zone across the whole keyboard is the one the view's sample markers
            // describe; a multisampled instrument keeps its own start, end and root.
            let whole = z.key_low == 0 && z.key_high == 127;
            if frames > 2 && whole {
                let at = |f: f32| ((f.clamp(0.0, 1.0) * frames as f32) as usize).min(frames - 1);
                z.start = at(self.start);
                z.end = at(self.end).max(z.start + 1).min(frames);
                // A fade is an envelope: the attack and release of the part that plays.
                if z.end > z.start {
                    let sr = z.sample.sample_rate.max(1) as f32;
                    let fade = |f: f32| (f.clamp(0.0, 1.0) * (z.end - z.start) as f32) / sr;
                    z.attack = z.attack.max(fade(self.fade_in));
                    z.release = z.release.max(fade(self.fade_out));
                }
                z.root_key = self.root_key;
                z.tune_cents = self.tune_cents;
                z.reverse = self.reverse;
                // Follow Tempo retunes the sample to the project: it is taken as being at the
                // project's own audio rate of 120 BPM, so the speed scales with the tempo.
                z.speed = if self.follow_tempo && tempo > 0.0 {
                    (tempo / 120.0).clamp(0.25, 4.0)
                } else {
                    self.speed.clamp(0.25, 4.0)
                };
                z.loop_mode = match self.mode {
                    prowave_engine::sampler::SamplerMode::Classic => self.loop_mode,
                    prowave_engine::sampler::SamplerMode::OneShot
                    | prowave_engine::sampler::SamplerMode::Slice
                    | prowave_engine::sampler::SamplerMode::Recorder => LoopMode::OneShot,
                };
                if matches!(z.loop_mode, LoopMode::Continuous | LoopMode::Sustain) {
                    let lo = ((self.loop_start * frames as f32) as usize).min(frames - 1);
                    let hi = (((self.loop_end * frames as f32) as usize).max(lo + 2)).min(frames);
                    if hi > lo + 1 {
                        z.loop_start = lo;
                        z.loop_end = hi;
                    }
                }
            }
        }
    }
}

/// Deepwater on a track: the one-shot it plays (none: the synthesized voice) and its dials (see
/// `prowave_engine::deepwater::DEEPWATER_PARAMS`).
#[derive(Clone, Debug, PartialEq)]
pub struct DeepwaterUse {
    pub sample: Option<String>,
    pub params: [f32; prowave_engine::deepwater::PARAMS],
}

impl Default for DeepwaterUse {
    fn default() -> Self {
        Self {
            sample: None,
            params: prowave_engine::deepwater::defaults(),
        }
    }
}

/// The Electric Piano on a track: its dials (see `prowave_engine::epiano::dial`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EPianoUse {
    pub params: [f32; prowave_engine::epiano::PARAMS],
}

impl Default for EPianoUse {
    fn default() -> Self {
        Self {
            params: prowave_engine::epiano::defaults(),
        }
    }
}
/// The colour of a track stack's parent row (purple, as Logic draws stacks).
pub const STACK_COLOR: Color32 = Color32::from_rgb(0x8f, 0x78, 0xb8);

/// A SoundFont instrument on a track: the `.sf2` file and the preset played from it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundFontUse {
    /// The file's path, as the user picked it.
    pub path: String,
    /// The preset's bank (128 for drum kits) and program number.
    pub bank: u16,
    pub program: u8,
}

impl Track {
    pub(crate) fn clear_studio_instrument(&mut self) {
        if self.studio_inst.take().is_some() {
            self.instrument_bypass = false;
        }
    }

    /// Smallest and largest individual height factor.
    pub const MIN_HEIGHT: f32 = 0.5;
    pub const MAX_HEIGHT: f32 = 6.0;

    /// A new track of `kind` with default settings and no regions: software instruments get
    /// the Sampler, and every kind its own colour.
    pub fn new(name: impl Into<String>, kind: TrackKind) -> Self {
        let (color, instrument) = match kind {
            TrackKind::Instrument => (crate::theme::TRACK_PALETTE[6], Some("Sampler")),
            TrackKind::Drummer => (crate::theme::TRACK_PALETTE[9], Some("Drum Kit")),
            TrackKind::Audio => (crate::theme::TRACK_PALETTE[2], None),
            TrackKind::Aux => (crate::theme::TRACK_PALETTE[0], None),
            TrackKind::Folder => (Color32::from_rgb(0x88, 0x8c, 0x98), None),
            TrackKind::Vca => (crate::theme::TRACK_PALETTE[15], None),
            TrackKind::ExternalMidi => (crate::theme::TRACK_PALETTE[13], None),
            TrackKind::Aria => (crate::theme::TRACK_ROSE, None),
            TrackKind::Bus | TrackKind::Output => (crate::theme::TRACK_PALETTE[11], None),
        };
        Self {
            bundle_id: 0,
            name: name.into(),
            kind,
            color,
            mute: false,
            solo: false,
            rec: false,
            monitor: false,
            input: prowave_engine::InputSource::Mono(0),
            output: 0,
            aux_bus: 0,
            volume_db: 0.0,
            pan: 0.0,
            surround_pan: None,
            inserts: vec![],
            instrument,
            regions: vec![],
            live_cells: Default::default(),
            params: TrackParams::default(),
            sends: Vec::new(),
            auto: Automation::default(),
            group: None,
            category: None,
            height: 1.0,
            indent: 0,
            folded: false,
            hidden: false,
            vca: None,
            midi_port: None,
            soundfont: None,
            sampler: None,
            epiano: None,
            deepwater: None,
            drums: None,
            bass808: None,
            marbble_inst: None,
            studio_inst: None,
            instrument_bypass: false,
            hosted_instrument: 0,
            midi_in_port: None,
            midi_in_channel: None,
            icon: (kind == TrackKind::Aria).then_some(crate::track_icons::IconKind::Mic),
            midi_channel: 1,
            midi_program: None,
            midi_bank: None,
            midi_fx: Vec::new(),
            macro_midi_cc: [None; 8],
            summing_stack: false,
            au_instrument: None,
            au_effects: Vec::new(),
        }
    }

    /// Whether this track is the parent of a track stack: a folder stack (a `Folder` track) or a
    /// Summing Stack (an Aux strip). The tracks indented under it are its children.
    pub fn is_stack_parent(&self) -> bool {
        self.kind == TrackKind::Folder || self.summing_stack
    }
}

/// A tempo change on the Tempo track (Logic: a tempo point): `bpm` from `beat` (quarter notes
/// from the start) until the next change, or, with `ramp`, moving in a straight line to the
/// next change's tempo (a tempo curve).
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct TempoPoint {
    pub beat: f64,
    pub bpm: f32,
    pub ramp: bool,
}

/// A marker on the Marker track (Logic: Intro, Verse, Chorus...): from `beat` (quarter notes
/// from the start) until the next marker.
#[derive(Clone, PartialEq, Debug)]
pub struct Marker {
    pub beat: f64,
    pub name: String,
    pub color: Color32,
}

/// Colours offered for markers, in the order new markers take them.
/// The parts of a track header Track > Configure Track Header can hide.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderPart {
    /// The track number.
    Number,
    /// The track's icon.
    Icon,
    /// The track's name.
    Name,
    /// The M, S, R and I buttons.
    Buttons,
    /// The volume slider and its meter.
    Volume,
    /// The pan knob.
    Pan,
}

impl HeaderPart {
    pub const ALL: [HeaderPart; 6] = [
        HeaderPart::Number,
        HeaderPart::Icon,
        HeaderPart::Name,
        HeaderPart::Buttons,
        HeaderPart::Volume,
        HeaderPart::Pan,
    ];

    /// The name the project file stores this part under.
    pub fn name(self) -> &'static str {
        match self {
            HeaderPart::Number => "number",
            HeaderPart::Icon => "icon",
            HeaderPart::Name => "name",
            HeaderPart::Buttons => "buttons",
            HeaderPart::Volume => "volume",
            HeaderPart::Pan => "pan",
        }
    }

    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|p| p.name() == name)
    }
}

pub const MARKER_COLORS: [Color32; 8] = [
    Color32::from_rgb(0x3f, 0x8f, 0xd8),
    Color32::from_rgb(0x4e, 0xb0, 0x4a),
    Color32::from_rgb(0xd9, 0xaa, 0x2a),
    Color32::from_rgb(0xd8, 0x6a, 0x2c),
    Color32::from_rgb(0xc8, 0x3c, 0x3c),
    Color32::from_rgb(0xb0, 0x4f, 0xb8),
    Color32::from_rgb(0x7a, 0x4f, 0xc0),
    Color32::from_rgb(0x3c, 0xa8, 0xa0),
];

/// Logic Pro's tempo range.
pub const MIN_BPM: f32 = 5.0;
pub const MAX_BPM: f32 = 990.0;

#[derive(Clone)]
pub struct Project {
    pub name: String,
    /// Tempo at the start of the song (the first point of the Tempo track).
    pub tempo: f32,
    pub loop_tempo_mode: prowave_project::LoopTempoMode,
    pub osc_bindings: std::collections::BTreeMap<String, prowave_project::OscTarget>,
    /// Whether the start tempo ramps to the first of `tempo_changes` (a tempo curve).
    pub tempo_ramp: bool,
    /// The hits of an audio Groove Track, in beats (found in the background, not saved).
    pub groove_onsets: std::sync::Arc<Vec<f64>>,
    /// What `groove_onsets` were found for (see `groove::poll`).
    pub groove_key: u64,
    /// Later tempo changes, sorted by beat, all after the start (see [`Project::tidy_tempo`]).
    pub tempo_changes: Vec<TempoPoint>,
    /// Marker track, sorted by beat (see [`Project::tidy_markers`]).
    pub markers: Vec<Marker>,
    /// Time signature of the first bar. Later changes are in `sig_changes`.
    pub sig: (u8, u8),
    /// Signature track: signature changes after bar 1, sorted by bar (see
    /// [`Project::tidy_signatures`]).
    pub sig_changes: Vec<SigChange>,
    /// Frame rate of the SMPTE display and of MIDI Time Code (Logic: Project Settings >
    /// Synchronization > Frame Rate).
    pub smpte_rate: prowave_engine::SmpteRate,
    /// SMPTE time of the project start: hours, minutes, seconds, frames.
    pub smpte_start: [u8; 4],
    /// MIDI output port (by name) that sends MIDI Time Code while the project plays.
    pub mtc_out: Option<String>,
    /// MIDI input port (by name) the transport chases MIDI Time Code from.
    pub mtc_in: Option<String>,
    /// Metronome click level in dB (Project Settings > Metronome), `MIN_CLICK_DB..=0`.
    pub click_volume_db: f32,
    /// The first beat of each bar clicks higher.
    pub click_accent: bool,
    /// Bars of count-in before recording, `1..=MAX_COUNT_IN_BARS`.
    pub count_in_bars: u8,
    /// Frequency of A4 in Hz (Project Settings > Tuning), Logic's 427 to 453.
    pub tuning_hz: f32,
    /// MIDI input port (by name) that plays live notes; `None` picks the first keyboard.
    pub midi_in_port: Option<String>,
    /// MIDI output port (by name) that sends MIDI Clock while the song plays, if any.
    pub midi_clock_out: Option<String>,
    /// MIDI input port (by name) whose clock the song follows, if any.
    pub midi_clock_in: Option<String>,
    pub key: &'static str,
    pub key_root: u8,
    pub key_scale: u8,
    pub tracks: Vec<Track>,
    /// Arrangement audio retained after its last region is removed.
    pub(crate) media_pool: Vec<std::path::PathBuf>,
    pub(crate) media_pool_revision: Option<u64>,
    pub playing: bool,
    pub recording: bool,
    pub cycle: bool,
    pub metronome: bool,
    /// Count-in before recording (the purple "1234" button).
    pub count_in: bool,
    /// The count-in is running: Play is on, the song has not started yet. Not saved.
    pub counting_in: bool,
    /// The Note Pad's text.
    pub notes: String,
    /// Cycle (left/right) locators, in beats.
    pub cycle_start: f64,
    pub cycle_end: f64,
    pub position_beats: f64, // 0-based
    /// True while the user is dragging a ruler/playhead. Not saved.
    pub is_playhead_dragging: bool,
    /// Whether transport was playing when the playhead drag began. Not saved.
    pub playhead_drag_was_playing: bool,
    pub selected_track: usize,
    pub master_vol: f32,
    pub surround: prowave_engine::surround::Config,
    /// The effects on the Stereo Out strip, in order (they process the whole mix).
    pub master_inserts: Vec<Insert>,
    /// Mix groups; a track's `group` is an index into this list.
    pub groups: Vec<MixGroup>,
    /// Bumped whenever tracks/regions change so the engine song is rebuilt.
    pub song_rev: u64,
    /// Track > Show Master Track: the master strip under the tracks.
    pub show_master_track: bool,
    /// Parts hidden from every track header (Track > Configure Track Header). Empty: all shown.
    pub header_hidden: Vec<HeaderPart>,
    /// Global chord track chord blocks.
    pub chords: Vec<ChordBlock>,
    /// Master track automation.
    pub master_auto: Automation,
    /// The region (track, region) the Solo tool is held on: the only one heard meanwhile
    /// (`region_solo.rs`). Not saved.
    pub region_solo: Option<(usize, usize)>,
    /// Default MIDI region parameters (Logic Pro: Region Inspector when no region is selected).
    pub midi_defaults: RegionParams,
    /// Project spatial / surround format (`Stereo`, `5.1`, `7.1.2`, `EclipsaAudio`).
    pub spatial_format: prowave_engine::eclipsa::SpatialFormat,
    /// Eclipsa Audio master spatial renderer configuration.
    pub eclipsa_master: EclipsaMasterConfig,
    /// Per-track Eclipsa Audio 3D Object / Surround Panner configuration keyed by track index.
    pub eclipsa_tracks: std::collections::BTreeMap<usize, EclipsaTrackConfig>,
    /// Control Bar Varispeed active state, percentage (`-50..=100`), mode, and display unit.
    pub varispeed: bool,
    pub varispeed_pct: f32,
    pub varispeed_mode: prowave_engine::VarispeedMode,
    pub varispeed_unit: prowave_engine::VarispeedUnit,
}

/// How a track participates in Eclipsa Spatial Audio mixing.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EclipsaTrackRole {
    #[default]
    SurroundBed,
    Object3D,
    Off,
}

/// Per-track Eclipsa spatial configuration (3D Object Panner + Surround Panner).
#[derive(Clone, Debug, PartialEq)]
pub struct EclipsaTrackConfig {
    pub role: EclipsaTrackRole,
    pub object: prowave_engine::eclipsa::EclipsaObjectParams,
    pub surround: prowave_engine::eclipsa::SurroundPannerParams,
}

impl Default for EclipsaTrackConfig {
    fn default() -> Self {
        Self {
            role: EclipsaTrackRole::SurroundBed,
            object: prowave_engine::eclipsa::EclipsaObjectParams::default(),
            surround: prowave_engine::eclipsa::SurroundPannerParams::default(),
        }
    }
}

/// Master Eclipsa Audio renderer state.
#[derive(Clone, Debug, PartialEq)]
pub struct EclipsaMasterConfig {
    pub enabled: bool,
    pub monitoring: prowave_engine::eclipsa::MonitoringFormat,
    pub bed_binaural: [prowave_engine::eclipsa::BinauralMode; 10],
}

impl Default for EclipsaMasterConfig {
    fn default() -> Self {
        use prowave_engine::eclipsa::BinauralMode;
        Self {
            enabled: false,
            monitoring: prowave_engine::eclipsa::MonitoringFormat::Binaural,
            bed_binaural: [
                BinauralMode::Mid, // Left
                BinauralMode::Mid, // Right
                BinauralMode::Mid, // Center
                BinauralMode::Off, // LFE
                BinauralMode::Mid, // Left Mid
                BinauralMode::Mid, // Right Mid
                BinauralMode::Mid, // Left Surround
                BinauralMode::Mid, // Right Surround
                BinauralMode::Mid, // Left Top Mid
                BinauralMode::Mid, // Right Top Mid
            ],
        }
    }
}

pub use prowave_project::ChordDoc as ChordBlock;

/// Deterministic pseudo-random so demo content is stable across runs.
fn lcg(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
    *seed >> 8
}

pub(crate) fn demo_notes(seed: u32, bars: f32, lo: u8, hi: u8) -> Vec<Note> {
    let mut s = seed;
    let mut out = Vec::new();
    let mut t = 0.0;
    while t < bars * 4.0 {
        let len = [0.5, 0.75, 1.0, 1.5, 0.25][(lcg(&mut s) % 5) as usize];
        let pitch = lo + (lcg(&mut s) % (hi - lo) as u32) as u8;
        out.push(Note {
            start: t,
            len: len * 0.9,
            pitch,
            vel: 70 + (lcg(&mut s) % 50) as u8,
            ..Default::default()
        });
        t += [0.5, 1.0, 0.25, 0.75][(lcg(&mut s) % 4) as usize];
    }
    out
}

impl Project {
    /// A new, empty project with one software instrument track (File > New).
    pub fn empty() -> Self {
        let mut p = Self::demo();
        p.name = "Untitled".into();
        p.tracks = vec![Track {
            bundle_id: 0,
            name: "Inst 1".into(),
            kind: TrackKind::Instrument,
            color: Color32::from_rgb(0x4e, 0xb0, 0x4a),
            mute: false,
            solo: false,
            rec: false,
            monitor: false,
            input: prowave_engine::InputSource::Mono(0),
            output: 0,
            aux_bus: 0,
            volume_db: 0.0,
            pan: 0.0,
            surround_pan: None,
            inserts: vec![],
            instrument: Some("Sampler"),
            regions: vec![],
            live_cells: Default::default(),
            params: TrackParams::default(),
            category: None,
            sends: Vec::new(),
            auto: Automation::default(),
            group: None,
            height: 1.0,
            indent: 0,
            folded: false,
            hidden: false,
            vca: None,
            midi_port: None,
            soundfont: None,
            sampler: None,
            epiano: None,
            deepwater: None,
            drums: None,
            bass808: None,
            marbble_inst: None,
            studio_inst: None,
            instrument_bypass: false,
            hosted_instrument: 0,
            midi_in_port: None,
            midi_in_channel: None,
            icon: None,
            summing_stack: false,
            au_instrument: None,
            au_effects: Vec::new(),
            midi_channel: 1,
            midi_program: None,
            midi_bank: None,
            midi_fx: Vec::new(),
            macro_midi_cc: [None; 8],
        }];
        p.position_beats = 0.0;
        p.cycle = false;
        p.selected_track = 0;
        p
    }

    pub fn demo() -> Self {
        let green = Color32::from_rgb(0x4e, 0xb0, 0x4a);
        let blue = Color32::from_rgb(0x3f, 0x5f, 0xc0);
        let yellow = Color32::from_rgb(0xd9, 0xaa, 0x2a);
        let purple = Color32::from_rgb(0x7a, 0x4f, 0xc0);
        let mk = |name: &str,
                  kind,
                  color,
                  inst: Option<&'static str>,
                  ins: Vec<&'static str>,
                  seed,
                  vol| Track {
            bundle_id: 0,
            name: name.into(),
            kind,
            color,
            mute: false,
            solo: false,
            rec: false,
            monitor: false,
            input: prowave_engine::InputSource::Mono(0),
            output: 0,
            aux_bus: 0,
            volume_db: vol,
            pan: 0.0,
            surround_pan: None,
            inserts: inserts_from_names(&ins),
            instrument: inst,
            live_cells: Default::default(),
            regions: vec![Region {
                name: name.into(),
                start_bar: 1.0,
                len_bars: 12.0,
                notes: if matches!(kind, TrackKind::Audio) {
                    vec![]
                } else {
                    demo_notes(seed, 12.0, 50, 76)
                },
                controls: Vec::new(),
                folder: None,
                generated: None,
                aria: None,
                audio: None,
                missing: None,
                params: RegionParams::default(),
            }],
            params: TrackParams::default(),
            category: None,
            sends: Vec::new(),
            auto: Automation::default(),
            group: None,
            height: 1.0,
            indent: 0,
            folded: false,
            hidden: false,
            vca: None,
            midi_port: None,
            soundfont: None,
            sampler: None,
            epiano: None,
            deepwater: None,
            drums: None,
            bass808: None,
            marbble_inst: None,
            studio_inst: None,
            instrument_bypass: false,
            hosted_instrument: 0,
            midi_in_port: None,
            midi_in_channel: None,
            icon: None,
            summing_stack: false,
            au_instrument: None,
            au_effects: Vec::new(),
            midi_channel: 1,
            midi_program: None,
            midi_bank: None,
            midi_fx: Vec::new(),
            macro_midi_cc: [None; 8],
        };
        let tracks = vec![
            mk(
                "Classic Electric Piano",
                TrackKind::Instrument,
                green,
                Some("E-Piano"),
                vec!["Tape Delay", "Channel EQ"],
                1,
                -3.2,
            ),
            mk(
                "Steinway Grand Piano",
                TrackKind::Instrument,
                green,
                Some("Sampler"),
                vec!["Channel EQ", "Compressor"],
                2,
                -2.7,
            ),
            mk(
                "Analog Pad",
                TrackKind::Instrument,
                green,
                Some("Alchemist"),
                vec!["Chorus", "Convolution Reverb"],
                3,
                -5.6,
            ),
            mk(
                "Drummer",
                TrackKind::Drummer,
                yellow,
                Some("Drum Kit"),
                vec!["Compressor"],
                4,
                -4.0,
            ),
            mk(
                "Electric Bass",
                TrackKind::Audio,
                blue,
                None,
                vec!["Channel EQ"],
                5,
                -8.2,
            ),
            mk(
                "Lead Vocal",
                TrackKind::Audio,
                purple,
                None,
                vec!["Channel EQ", "Compressor", "Convolution Reverb"],
                6,
                -7.8,
            ),
        ];
        let mut tracks = tracks;
        for (t, bus) in tracks
            .iter_mut()
            .zip([Some(1u16), Some(3), Some(3), Some(3)])
        {
            t.sends = vec![SendSlot {
                bus,
                level: 0.0,
                pre: false,
            }];
        }
        Self {
            name: "Untitled".into(),
            tempo: 120.0,
            loop_tempo_mode: prowave_project::LoopTempoMode::default(),
            osc_bindings: Default::default(),
            sig: (4, 4),
            key: "Cmaj",
            key_root: 0,
            key_scale: 0,
            tracks,
            media_pool: Vec::new(),
            media_pool_revision: None,
            playing: false,
            recording: false,
            cycle: false,
            metronome: false,
            count_in: false,
            counting_in: false,
            notes: String::new(),
            cycle_start: 8.0,
            cycle_end: 88.0,
            position_beats: 0.0,
            is_playhead_dragging: false,
            playhead_drag_was_playing: false,
            selected_track: 0,
            master_vol: 1.0,
            surround: prowave_engine::surround::Config::default(),
            master_inserts: Vec::new(),
            groups: Vec::new(),
            song_rev: 0,
            show_master_track: false,
            header_hidden: Vec::new(),
            chords: Vec::new(),
            master_auto: Automation::default(),
            region_solo: None,
            tempo_ramp: false,
            groove_onsets: Default::default(),
            groove_key: 0,
            tempo_changes: Vec::new(),
            markers: Vec::new(),
            sig_changes: Vec::new(),
            smpte_rate: prowave_engine::SmpteRate::Fps25,
            smpte_start: [1, 0, 0, 0],
            mtc_out: None,
            mtc_in: None,
            click_volume_db: DEFAULT_CLICK_DB,
            click_accent: true,
            count_in_bars: 1,
            tuning_hz: 440.0,
            midi_in_port: None,
            midi_clock_out: None,
            midi_clock_in: None,
            midi_defaults: RegionParams::default(),
            spatial_format: prowave_engine::eclipsa::SpatialFormat::Stereo,
            eclipsa_master: EclipsaMasterConfig::default(),
            eclipsa_tracks: std::collections::BTreeMap::new(),
            varispeed: false,
            varispeed_pct: 0.0,
            varispeed_mode: prowave_engine::VarispeedMode::SpeedAndPitch,
            varispeed_unit: prowave_engine::VarispeedUnit::Percentage,
        }
    }

    /// Adds a marker at `beat` named "Marker <n>" (or replaces the name of one already there).
    /// Returns its index.
    pub fn add_marker(&mut self, beat: f64) -> usize {
        let beat = beat.max(0.0);
        if let Some(i) = self
            .markers
            .iter()
            .position(|m| (m.beat - beat).abs() <= 1e-6)
        {
            return i;
        }
        let n = (1..)
            .find(|n| !self.markers.iter().any(|m| m.name == format!("Marker {n}")))
            .unwrap_or(1);
        let i = self.markers.partition_point(|m| m.beat < beat);
        let color = MARKER_COLORS[self.markers.len() % MARKER_COLORS.len()];
        self.markers.insert(
            i,
            Marker {
                beat,
                name: format!("Marker {n}"),
                color,
            },
        );
        i
    }

    /// The marker the playhead at `beat` is in (the last one at or before it).
    pub fn marker_at(&self, beat: f64) -> Option<usize> {
        let n = self.markers.partition_point(|m| m.beat <= beat + 1e-6);
        n.checked_sub(1)
    }

    /// Start of the first marker after `beat`.
    pub fn next_marker(&self, beat: f64) -> Option<f64> {
        self.markers
            .iter()
            .map(|m| m.beat)
            .find(|b| *b > beat + 1e-6)
    }

    /// Start of the last marker before `beat`.
    pub fn previous_marker(&self, beat: f64) -> Option<f64> {
        self.markers
            .iter()
            .rev()
            .map(|m| m.beat)
            .find(|b| *b < beat - 1e-6)
    }

    /// Sorts markers and drops invalid or identical entries. Editorial cuts and cues can share
    /// a frame without representing the same marker.
    pub fn tidy_markers(&mut self) {
        self.markers.retain(|m| m.beat.is_finite() && m.beat >= 0.0);
        self.markers.sort_by(|a, b| {
            a.beat
                .total_cmp(&b.beat)
                .then_with(|| a.name.cmp(&b.name))
                .then_with(|| a.color.to_array().cmp(&b.color.to_array()))
        });
        self.markers.dedup();
    }

    /// The Tempo track as (beat, bpm, ramps to the next) points; the first is the start tempo.
    pub fn tempo_points(&self) -> Vec<TempoPoint> {
        std::iter::once(TempoPoint {
            beat: 0.0,
            bpm: self.tempo,
            ramp: self.tempo_ramp,
        })
        .chain(self.tempo_changes.iter().copied())
        .collect()
    }

    /// The tempo in effect at `beat`: a point's own tempo until the next one, or, on a tempo
    /// curve, the straight line from its tempo to the next point's.
    pub fn tempo_at(&self, beat: f64) -> f32 {
        let i = self.tempo_changes.partition_point(|t| t.beat <= beat);
        let (from, ramp) = match i.checked_sub(1) {
            Some(j) => (self.tempo_changes[j], self.tempo_changes[j].ramp),
            None => (
                TempoPoint {
                    beat: 0.0,
                    bpm: self.tempo,
                    ramp: self.tempo_ramp,
                },
                self.tempo_ramp,
            ),
        };
        match self.tempo_changes.get(i) {
            Some(next) if ramp && next.beat > from.beat => {
                let t = ((beat - from.beat) / (next.beat - from.beat)).clamp(0.0, 1.0) as f32;
                from.bpm + (next.bpm - from.bpm) * t
            }
            _ => from.bpm,
        }
    }

    /// Sets the tempo in effect at `beat`, as dragging the tempo in the control bar does in
    /// Logic: the change before it (or the start tempo) takes the new tempo; on a tempo curve
    /// that change moves by as much as the displayed tempo did.
    pub fn set_tempo_at(&mut self, beat: f64, bpm: f32) {
        let shown = self.tempo_at(beat);
        let bpm = bpm.clamp(MIN_BPM, MAX_BPM);
        let moved = |own: f32| (own + (bpm - shown)).clamp(MIN_BPM, MAX_BPM);
        match self.tempo_changes.iter_mut().rev().find(|t| t.beat <= beat) {
            Some(t) if t.ramp => t.bpm = moved(t.bpm),
            Some(t) => t.bpm = bpm,
            None if self.tempo_ramp => self.tempo = moved(self.tempo),
            None => self.tempo = bpm,
        }
    }

    /// Adds a tempo change at `beat` (replacing one already there). Returns its index. A change
    /// inside a tempo curve keeps the curve going.
    pub fn add_tempo_change(&mut self, beat: f64, bpm: f32) -> usize {
        let beat = beat.max(0.0);
        let bpm = bpm.clamp(MIN_BPM, MAX_BPM);
        if beat <= 0.0 {
            self.tempo = bpm;
            return usize::MAX;
        }
        self.tempo_changes.retain(|t| (t.beat - beat).abs() > 1e-6);
        let i = self.tempo_changes.partition_point(|t| t.beat < beat);
        // Inside a curve (a point before and another after it) the new point continues it.
        let ramp = i < self.tempo_changes.len()
            && match i.checked_sub(1) {
                Some(j) => self.tempo_changes[j].ramp,
                None => self.tempo_ramp,
            };
        self.tempo_changes.insert(i, TempoPoint { beat, bpm, ramp });
        i
    }

    /// Makes the tempo point `i` (0 is the start tempo) ramp to the next point, or hold. The
    /// last point has nothing to ramp to.
    pub fn set_tempo_ramp(&mut self, i: usize, ramp: bool) {
        if i >= self.tempo_changes.len() {
            // Nothing follows the last point: a flag there would only surprise the next point
            // added.
            return;
        }
        if i == 0 {
            self.tempo_ramp = ramp;
        } else {
            self.tempo_changes[i - 1].ramp = ramp;
        }
    }

    /// Sorts the tempo changes and drops invalid ones: at or before the start, duplicates of a
    /// beat (the last one wins) and non-finite values.
    pub fn tidy_tempo(&mut self) {
        self.tempo_changes
            .retain(|t| t.beat.is_finite() && t.beat > 1e-6 && t.bpm.is_finite());
        for t in &mut self.tempo_changes {
            t.bpm = t.bpm.clamp(MIN_BPM, MAX_BPM);
        }
        self.tempo_changes.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        let mut out: Vec<TempoPoint> = Vec::with_capacity(self.tempo_changes.len());
        for t in self.tempo_changes.drain(..) {
            match out.last_mut() {
                Some(last) if (last.beat - t.beat).abs() <= 1e-6 => *last = t,
                _ => out.push(t),
            }
        }
        self.tempo_changes = out;
        // The last point has nothing to ramp to.
        match self.tempo_changes.last_mut() {
            Some(last) => last.ramp = false,
            None => self.tempo_ramp = false,
        }
    }

    pub fn resize_region_start(&mut self, ti: usize, ri: usize, at: f64) -> bool {
        let Some(r) = self.tracks.get(ti).and_then(|t| t.regions.get(ri)) else {
            return false;
        };
        if r.folder.is_some() || r.generated.is_some() || r.params.reverse || r.params.locked {
            return false;
        }
        let (start, end) = (self.region_start_beats(r), self.region_end_beats(r));
        let audio = r.audio.is_some() || r.missing.is_some();
        let base_offset_secs = r.audio.as_ref().map_or(r.params.offset_secs, |a| {
            let sr = f64::from(a.file.sample_rate.max(1));
            r.params.offset_secs.max(a.start_frame as f64 / sr)
        });
        let map = self.tempo_map();
        let earliest = if audio {
            map.beat_at((map.seconds_at(start) - base_offset_secs).max(0.0))
        } else {
            0.0
        };
        let at = at.max(earliest).max(0.0).min(end - 1.0 / 64.0);
        if (at - start).abs() < 1e-9 {
            return false;
        }
        let new_bar = self.beats_to_bar(at) as f32 + 1.0;
        let actual_new_start = self.bar_to_beats(new_bar as f64 - 1.0);
        let rel = (actual_new_start - start) as f32;
        let secs = map.seconds_at(actual_new_start) - map.seconds_at(start);
        let mut out = r.clone();
        out.len_bars = (r.start_bar + r.len_bars - new_bar).max(1.0 / 64.0);
        out.start_bar = new_bar;
        out.notes = r
            .notes
            .iter()
            .map(|n| Note {
                start: n.start - rel,
                ..n.clone()
            })
            .collect();
        out.controls = r
            .controls
            .iter()
            .map(|c| Control {
                start: c.start - rel,
                ..*c
            })
            .collect();
        if audio {
            let new_offset = (base_offset_secs + secs).max(0.0);
            out.params.offset_secs = new_offset;
            if let Some(ref mut a) = out.audio {
                let sr = f64::from(a.file.sample_rate.max(1));
                let clamped_start = ((new_offset * sr).round() as u64).min(a.file.frames);
                if let Some(len) = a.len_frames {
                    let old_end = a.start_frame.saturating_add(len);
                    a.len_frames = Some(old_end.saturating_sub(clamped_start));
                }
                a.start_frame = clamped_start;
            }
        }
        self.tracks[ti].regions[ri] = out;
        self.song_rev += 1;
        true
    }

    /// Whether region `ri` of track `ti` can be cut at beat `at`.
    pub fn can_split_region(&self, ti: usize, ri: usize, at: f64) -> bool {
        let Some(r) = self.tracks.get(ti).and_then(|t| t.regions.get(ri)) else {
            return false;
        };
        let (start, end) = (self.region_start_beats(r), self.region_end_beats(r));
        at > start + 1e-6
            && at < end - 1e-6
            && !r.params.reverse
            && !r.params.locked
    }

    /// Seconds between two positions in quarter notes, through the tempo map.
    pub fn seconds_between(&self, from: f64, to: f64) -> f64 {
        let map = self.tempo_map();
        map.seconds_at(to) - map.seconds_at(from)
    }

    /// Cuts region `ri` of track `ti` at `at` (quarter notes) into two.
    pub fn split_region(&mut self, ti: usize, ri: usize, at: f64) -> bool {
        let Some(r) = self.tracks.get(ti).and_then(|t| t.regions.get(ri)) else {
            return false;
        };
        if !self.can_split_region(ti, ri, at) {
            return false;
        }
        let start = self.region_start_beats(r);
        let cut_bar = self.beats_to_bar(at) as f32 + 1.0;
        let rel = (at - start) as f32;
        let map = self.tempo_map();
        let secs = map.seconds_at(at) - map.seconds_at(start);
        let mut left = r.clone();
        let mut right = r.clone();
        left.len_bars = cut_bar - r.start_bar;
        right.start_bar = cut_bar;
        right.len_bars = r.start_bar + r.len_bars - cut_bar;
        left.notes = r
            .notes
            .iter()
            .filter(|n| n.start < rel)
            .map(|n| Note {
                len: n.len.min(rel - n.start),
                ..*n
            })
            .collect();
        right.notes = r
            .notes
            .iter()
            .filter(|n| n.start >= rel)
            .map(|n| Note {
                start: n.start - rel,
                ..*n
            })
            .collect();
        left.controls = r
            .controls
            .iter()
            .filter(|c| c.start < rel)
            .copied()
            .collect();
        right.controls = r
            .controls
            .iter()
            .filter(|c| c.start >= rel)
            .map(|c| Control {
                start: c.start - rel,
                ..*c
            })
            .collect();
        if r.aria.is_some() {
            for region in [&mut left, &mut right] {
                region.audio = None;
                if let Some(part) = &mut region.aria {
                    part.rendered = None;
                    part.retain_notes(&region.notes);
                }
            }
        } else if let Some(a) = &r.audio {
            let (part_start, total_frames) = a.part();
            let sample_rate = a.file.sample_rate.max(1) as f64;
            let before_frames = (secs * sample_rate).round().min(total_frames as f64) as u64;
            left.audio = Some(AudioRegion {
                start_frame: part_start,
                len_frames: Some(before_frames),
                ..a.clone()
            });
            right.audio = Some(AudioRegion {
                start_frame: part_start + before_frames,
                len_frames: Some(total_frames.saturating_sub(before_frames)),
                ..a.clone()
            });
            left.params.fade_out = 0.0;
            right.params.fade_in = 0.0;
            right.params.crossfade = false;
            right.params.offset_secs = r.params.offset_secs + secs;
        }
        if r.generated.is_some() {
            // Convert cut Pattern/Drummer halves into editable MIDI regions keeping all sliced
            // notes and controllers at their exact positions.
            left.generated = None;
            right.generated = None;
        }
        if let Some(folder) = &r.folder {
            let right_len = (folder.len - rel).max(0.0);
            let mut left_takes = Vec::with_capacity(folder.takes.len());
            let mut right_takes = Vec::with_capacity(folder.takes.len());
            for t in &folder.takes {
                left_takes.push(Take {
                    notes: t
                        .notes
                        .iter()
                        .filter(|n| n.start < rel)
                        .map(|n| Note {
                            len: n.len.min(rel - n.start),
                            ..*n
                        })
                        .collect(),
                    controls: t.controls.iter().filter(|c| c.start < rel).copied().collect(),
                    audio: Vec::new(),
                });
                right_takes.push(Take {
                    notes: t
                        .notes
                        .iter()
                        .filter(|n| n.start >= rel)
                        .map(|n| Note {
                            start: n.start - rel,
                            ..*n
                        })
                        .collect(),
                    controls: t
                        .controls
                        .iter()
                        .filter(|c| c.start >= rel)
                        .map(|c| Control {
                            start: c.start - rel,
                            ..*c
                        })
                        .collect(),
                    audio: Vec::new(),
                });
            }
            let mut left_comp = Vec::new();
            let mut right_comp = Vec::new();
            for seg in &folder.comp {
                if seg.start < rel {
                    left_comp.push(CompSegment {
                        start: seg.start,
                        end: seg.end.min(rel),
                        take: seg.take,
                    });
                }
                if seg.end > rel {
                    right_comp.push(CompSegment {
                        start: (seg.start - rel).max(0.0),
                        end: (seg.end - rel).min(right_len),
                        take: seg.take,
                    });
                }
            }
            left.folder = Some(TakeFolder {
                takes: left_takes,
                comp: left_comp,
                len: rel,
                open: folder.open,
            });
            right.folder = Some(TakeFolder {
                takes: right_takes,
                comp: right_comp,
                len: right_len,
                open: folder.open,
            });
        }
        left.params.loop_beats = 0.0;
        let regions = &mut self.tracks[ti].regions;
        regions[ri] = left;
        regions.insert(ri + 1, right);
        self.song_rev += 1;
        true
    }

    /// The Join tool: joins region `ri` of track `ti` with the next region on the track (see
    /// [`Project::join_group`]). Returns whether they were joined.
    pub fn join_regions(&mut self, ti: usize, ri: usize) -> bool {
        let Some(t) = self.tracks.get(ti) else {
            return false;
        };
        let Some(a) = t.regions.get(ri) else {
            return false;
        };
        let a_start = self.region_start_beats(a);
        // The region that starts next at or after this one's start.
        let Some(bi) = t
            .regions
            .iter()
            .enumerate()
            .filter(|(j, r)| *j != ri && self.region_start_beats(r) >= a_start)
            .min_by(|x, y| {
                self.region_start_beats(x.1)
                    .total_cmp(&self.region_start_beats(y.1))
            })
            .map(|(j, _)| j)
        else {
            return false;
        };
        self.join_group(ti, &[ri, bi]).is_some()
    }

    /// Whether regions `group` of track `ti` (two or more) can be joined into one: MIDI regions
    /// always (each keeps its notes in place); audio regions only when, in start order, each is
    /// the part of the same file that comes right after the one before (as a cut left them).
    /// Take folders, Pattern and Drummer regions, and reversed audio are never joined.
    pub fn can_join_group(&self, ti: usize, group: &[usize]) -> bool {
        self.join_order(ti, group).is_some()
    }

    /// `group` in start order, if it can be joined (see [`Project::can_join_group`]).
    fn join_order(&self, ti: usize, group: &[usize]) -> Option<Vec<usize>> {
        let t = self.tracks.get(ti)?;
        let mut order: Vec<usize> = group.to_vec();
        order.sort_unstable();
        order.dedup();
        if order.len() < 2 || order.iter().any(|&r| r >= t.regions.len()) {
            return None;
        }
        order.sort_by(|&x, &y| {
            self.region_start_beats(&t.regions[x])
                .total_cmp(&self.region_start_beats(&t.regions[y]))
        });
        let plain = |r: &Region| {
            r.folder.is_none() && r.generated.is_none() && !r.params.reverse && r.missing.is_none()
        };
        if !order.iter().all(|&r| plain(&t.regions[r])) {
            return None;
        }
        let first = &t.regions[order[0]];
        let audio = first.is_audio();
        let voice = first.aria.as_ref().map(|a| (&a.voicebank, &a.settings));
        if order.iter().any(|&r| {
            let region = &t.regions[r];
            region.is_audio() != audio
                || region.aria.as_ref().map(|a| (&a.voicebank, &a.settings)) != voice
        }) {
            return None;
        }
        if audio {
            for w in order.windows(2) {
                let (a, b) = (&t.regions[w[0]], &t.regions[w[1]]);
                let (Some(fa), Some(fb)) = (&a.audio, &b.audio) else {
                    return None;
                };
                let (a_start, a_end) = (self.region_start_beats(a), self.region_end_beats(a));
                let same_file =
                    fa.file.path == fb.file.path && fa.flex.is_none() && fb.flex.is_none();
                let touching = (self.region_start_beats(b) - a_end).abs() < 1e-3;
                let continues = (b.params.offset_secs
                    - (a.params.offset_secs + self.seconds_between(a_start, a_end)))
                .abs()
                    < 0.002;
                if !(same_file && touching && continues) {
                    return None;
                }
            }
        }
        Some(order)
    }

    /// Joins regions `group` of track `ti` into one region that spans them all, with the
    /// earliest one's name and settings (see [`Project::can_join_group`] for what can be
    /// joined). The joined region takes the place of the lowest index; returns its index.
    pub fn join_group(&mut self, ti: usize, group: &[usize]) -> Option<usize> {
        let order = self.join_order(ti, group)?;
        let regions = &self.tracks[ti].regions;
        let first = &regions[order[0]];
        let base = self.region_start_beats(first);
        let end = order
            .iter()
            .map(|&r| self.region_end_beats(&regions[r]))
            .fold(f64::MIN, f64::max);
        let mut joined = first.clone();
        if first.is_audio() {
            if let Some(&last) = order.last() {
                joined.params.fade_out = regions[last].params.fade_out;
            }
        } else {
            joined.notes.clear();
            joined.controls.clear();
            if let Some(part) = &mut joined.aria {
                joined.audio = None;
                part.rendered = None;
                part.note_data.clear();
            }
            for &r in &order {
                let reg = &regions[r];
                let shift = (self.region_start_beats(reg) - base) as f32;
                for note in &reg.notes {
                    let mut note = Note {
                        start: note.start + shift,
                        ..*note
                    };
                    if let Some(target) = &mut joined.aria {
                        let data = reg
                            .aria
                            .as_ref()
                            .and_then(|part| part.note_data.get(&note.aria_id?));
                        note.aria_id = data.map(|data| target.insert_data(data.clone()));
                    }
                    joined.notes.push(note);
                }
                joined.controls.extend(reg.controls.iter().map(|c| Control {
                    start: c.start + shift,
                    ..*c
                }));
            }
            joined.notes.sort_by(|x, y| x.start.total_cmp(&y.start));
            joined.controls.sort_by(|x, y| x.start.total_cmp(&y.start));
        }
        let end_bar = self.beats_to_bar(end) as f32 + 1.0;
        joined.len_bars = end_bar - joined.start_bar;
        let mut sorted = order;
        sorted.sort_unstable();
        let regions = &mut self.tracks[ti].regions;
        for &r in sorted.iter().rev() {
            regions.remove(r);
        }
        let at = sorted[0];
        regions.insert(at, joined);
        self.song_rev += 1;
        Some(at)
    }

    /// The tempo and signature as the engine's tempo map.
    pub fn tempo_map(&self) -> prowave_engine::TempoMap {
        use prowave_engine::{SignatureEvent, TempoCurve, TempoEvent};
        let curve = |ramp: bool| {
            if ramp {
                TempoCurve::Linear
            } else {
                TempoCurve::Step
            }
        };
        let tempos = self
            .tempo_points()
            .into_iter()
            .map(|t| TempoEvent {
                beat: t.beat,
                bpm: t.bpm,
                curve: curve(t.ramp),
            })
            .collect();
        let sigs = std::iter::once(SignatureEvent {
            bar: 0,
            num: self.sig.0,
            den: self.sig.1,
        })
        .chain(self.sig_changes.iter().map(|c| SignatureEvent {
            bar: c.bar - 1,
            num: c.num,
            den: c.den,
        }))
        .collect();
        prowave_engine::TempoMap::new(tempos, sigs)
    }

    /// The signature track as a borrowed view with the bar maths on it.
    pub fn sigs(&self) -> SigRef<'_> {
        SigRef {
            first: self.sig,
            changes: &self.sig_changes,
        }
    }

    /// Time signature of the 0-based bar `bar0`.
    pub fn signature_of_bar(&self, bar0: u32) -> (u8, u8) {
        self.sigs().signature_of_bar(bar0)
    }

    /// Quarter notes in the 0-based bar `bar0`: 4 for 4/4, 3 for 6/8 and 3/4, 3.5 for 7/8.
    pub fn bar_len(&self, bar0: u32) -> f64 {
        self.sigs().bar_len(bar0)
    }

    /// Quarter notes from the start of the song to the start of the 0-based bar `bar0`, which
    /// may be fractional (half a bar in is `bar0 = n + 0.5`). Positions ("beats" elsewhere in
    /// the app) are quarter notes, as in the engine's tempo map and Logic, whatever the
    /// signature.
    pub fn bar_to_beats(&self, bar0: f64) -> f64 {
        self.sigs().bar_to_beats(bar0)
    }

    /// The 0-based bar (with a fraction) that the position `beats` is in; the inverse of
    /// [`Project::bar_to_beats`].
    pub fn beats_to_bar(&self, beats: f64) -> f64 {
        self.sigs().beats_to_bar(beats)
    }

    /// Every bar that overlaps `from..=to` (quarter notes), in order. At most 4096 are given,
    /// so a huge range cannot hang a screen redraw.
    pub fn bars_in(&self, from: f64, to: f64) -> Vec<BarInfo> {
        self.sigs().bars_in(from, to)
    }

    /// The fades region `ri` of track `ti` really has, in quarter notes: its own, or longer
    /// where it crosses another audio region. A region with `crossfade` that starts inside an
    /// earlier region fades in over the overlap, and that earlier region fades out over it
    /// (when the later one reaches at least as far).
    pub fn effective_fades(&self, ti: usize, ri: usize) -> (f32, f32) {
        let Some(track) = self.tracks.get(ti) else {
            return (0.0, 0.0);
        };
        let Some(r) = track.regions.get(ri) else {
            return (0.0, 0.0);
        };
        let (mut fade_in, mut fade_out) = (r.params.fade_in as f64, r.params.fade_out as f64);
        if track.kind == TrackKind::Audio {
            let (s, e) = (self.region_start_beats(r), self.region_end_beats(r));
            for (j, o) in track.regions.iter().enumerate() {
                if j == ri || o.params.mute || o.audio.is_none() {
                    continue;
                }
                let (os, oe) = (self.region_start_beats(o), self.region_end_beats(o));
                if r.params.crossfade && os < s && s < oe {
                    fade_in = fade_in.max(oe.min(e) - s);
                }
                if o.params.crossfade && s < os && os < e && oe >= e {
                    fade_out = fade_out.max(e - os);
                }
            }
        }
        (fade_in as f32, fade_out as f32)
    }

    /// The audio edits of region `ri` of track `ti` as the engine applies them: the region's
    /// own plus its crossfades.
    pub fn clip_edit_of(&self, ti: usize, ri: usize) -> prowave_engine::ClipEdit {
        let mut edit = self.tracks[ti].regions[ri].params.clip_edit();
        let (fade_in, fade_out) = self.effective_fades(ti, ri);
        edit.fade_in_beats = fade_in as f64;
        edit.fade_out_beats = fade_out as f64;
        edit
    }

    /// Where a region starts, in quarter notes.
    pub fn region_start_beats(&self, r: &Region) -> f64 {
        self.bar_to_beats(r.start_bar as f64 - 1.0)
    }

    /// Where a region ends, in quarter notes.
    pub fn region_end_beats(&self, r: &Region) -> f64 {
        self.bar_to_beats(r.start_bar as f64 - 1.0 + r.len_bars as f64)
    }

    /// How long a region is, in quarter notes.
    pub fn region_len_beats(&self, r: &Region) -> f64 {
        self.region_end_beats(r) - self.region_start_beats(r)
    }

    /// Most repeats one looped region plays (a guard against a tiny region looped for hours).
    pub const MAX_LOOP_REPEATS: usize = 4096;

    pub fn region_loop_end_beats(&self, r: &Region) -> f64 {
        let len = self.region_len_beats(r);
        let limit = if len >= 1.0 / 960.0 {
            len * Self::MAX_LOOP_REPEATS as f64
        } else {
            0.0
        };
        self.region_end_beats(r) + f64::from(r.params.loop_beats.max(0.0)).min(limit)
    }

    /// The repeats of a looped region after its end (Logic: Loop), each as (start, how long it
    /// plays) in quarter notes. Every repeat is the region again; the last one is cut where the
    /// loop ends. Empty when the region does not loop.
    pub fn loop_repeats(&self, r: &Region) -> impl Iterator<Item = (f64, f64)> {
        let len = self.region_len_beats(r);
        let stop = self.region_loop_end_beats(r);
        let end = self.region_end_beats(r);
        (0..Self::MAX_LOOP_REPEATS)
            .map(move |i| end + i as f64 * len)
            .take_while(move |&at| at < stop - 1e-6)
            .map(move |at| (at, (stop - at).min(len)))
    }

    /// Length of one signature beat (in quarter notes) at the position `beats`: 1 in x/4, 0.5
    /// in x/8, 2 in x/2.
    pub fn beat_unit_at(&self, beats: f64) -> f64 {
        self.sigs().beat_unit_at(beats)
    }

    /// Quarter notes in the bar the position `beats` is in.
    pub fn bar_len_at(&self, beats: f64) -> f64 {
        self.sigs().bar_len_at(beats)
    }

    /// Start of the bar that holds `beats`.
    pub fn bar_start(&self, beats: f64) -> f64 {
        self.sigs().bar_start(beats)
    }

    /// Start of the bar after the one that holds `beats`.
    pub fn next_bar_start(&self, beats: f64) -> f64 {
        self.sigs().next_bar_start(beats)
    }

    /// Sets the signature from the 1-based `bar` on and returns whether anything changed. Bar 1
    /// is the song's own signature. Regions sit on bars, so this moves them in time: the song
    /// revision is bumped to have the engine reposition them.
    pub fn set_signature_from(&mut self, bar: u32, sig: (u8, u8)) -> bool {
        let bar = bar.clamp(1, MAX_SIG_BAR);
        let sig = (sig.0.clamp(1, 99), valid_denominator(sig.1));
        let before = (self.sig, self.sig_changes.clone());
        if bar == 1 {
            self.sig = sig;
        } else {
            match self.sig_changes.binary_search_by_key(&bar, |c| c.bar) {
                Ok(i) => {
                    self.sig_changes[i].num = sig.0;
                    self.sig_changes[i].den = sig.1;
                }
                Err(i) => {
                    let prev_key = self.key_at_bar(bar);
                    self.sig_changes.insert(
                        i,
                        SigChange {
                            bar,
                            num: sig.0,
                            den: sig.1,
                            key_root: Some(prev_key.0),
                            key_scale: Some(prev_key.1),
                        },
                    );
                }
            }
        }
        self.tidy_signatures();
        let changed = (self.sig, self.sig_changes.clone()) != before;
        if changed {
            self.song_rev += 1;
        }
        changed
    }

    /// Sets the key signature (root and scale) from the 1-based `bar` on and returns whether
    /// anything changed. Bar 1 updates the project's base key signature.
    pub fn set_key_at(&mut self, bar: u32, root: u8, scale: u8) -> bool {
        let bar = bar.clamp(1, MAX_SIG_BAR);
        let root = root.min(11);
        let scale = scale.min(11);
        let before = (self.key_root, self.key_scale, self.sig_changes.clone());
        if bar == 1 {
            self.key_root = root;
            self.key_scale = scale;
            self.key = legacy_key_str(root, scale);
        } else {
            match self.sig_changes.binary_search_by_key(&bar, |c| c.bar) {
                Ok(i) => {
                    self.sig_changes[i].key_root = Some(root);
                    self.sig_changes[i].key_scale = Some(scale);
                }
                Err(i) => {
                    let (num, den) = self.signature_of_bar(bar - 1);
                    self.sig_changes.insert(
                        i,
                        SigChange {
                            bar,
                            num,
                            den,
                            key_root: Some(root),
                            key_scale: Some(scale),
                        },
                    );
                }
            }
        }
        self.tidy_signatures();
        let changed = (self.key_root, self.key_scale, self.sig_changes.clone()) != before;
        if changed {
            self.song_rev += 1;
        }
        changed
    }

    /// Key signature (root 0..=11, scale 0..=11) in effect at `beats` (quarter notes from song start).
    pub fn key_at(&self, beats: f64) -> (u8, u8) {
        let bar = (self.beats_to_bar(beats).floor() as u32 + 1).max(1);
        self.key_at_bar(bar)
    }

    /// Key signature (root 0..=11, scale 0..=11) in effect at the 1-based `bar`.
    pub fn key_at_bar(&self, bar: u32) -> (u8, u8) {
        let mut root = self.key_root;
        let mut scale = self.key_scale;
        for c in &self.sig_changes {
            if c.bar <= bar {
                if let Some(r) = c.key_root {
                    root = r;
                }
                if let Some(s) = c.key_scale {
                    scale = s;
                }
            } else {
                break;
            }
        }
        (root, scale)
    }

    /// Removes the signature change that starts at the 1-based `bar` (not bar 1 itself).
    pub fn remove_signature_at(&mut self, bar: u32) -> bool {
        let before = self.sig_changes.len();
        self.sig_changes.retain(|c| c.bar != bar);
        let changed = self.sig_changes.len() != before;
        if changed {
            self.song_rev += 1;
        }
        changed
    }

    /// Sorts the signature changes, fixes invalid values, and drops any at bar 1 or beyond
    /// [`MAX_SIG_BAR`] or a second one on the same bar.
    pub fn tidy_signatures(&mut self) {
        self.sig = (self.sig.0.clamp(1, 99), valid_denominator(self.sig.1));
        self.sig_changes
            .retain(|c| (2..=MAX_SIG_BAR).contains(&c.bar));
        self.sig_changes.sort_by_key(|c| c.bar);
        self.sig_changes.dedup_by_key(|c| c.bar);
        for c in &mut self.sig_changes {
            c.num = c.num.clamp(1, 99);
            c.den = valid_denominator(c.den);
            c.key_root = c.key_root.map(|r| r.min(11));
            c.key_scale = c.key_scale.map(|s| s.min(11));
        }
    }

    /// Appends a new track of `kind` (named "Aux 1", "Inst 3"...), selects it and tells the
    /// engine the song changed. Returns its index.
    pub fn add_track(&mut self, kind: TrackKind) -> usize {
        let n = self.tracks.iter().filter(|t| t.kind == kind).count() + 1;
        let name = match kind {
            TrackKind::Instrument => format!("Inst {n}"),
            TrackKind::Audio => format!("Audio {n}"),
            TrackKind::Drummer => format!("Drummer {n}"),
            TrackKind::Aux => format!("Aux {n}"),
            TrackKind::Folder => format!("Folder {n}"),
            TrackKind::Vca => format!("VCA {n}"),
            TrackKind::ExternalMidi => format!("External MIDI {n}"),
            TrackKind::Aria => format!("Aria {n}"),
            TrackKind::Bus => format!("Bus {n}"),
            TrackKind::Output => format!("Output {n}"),
        };
        self.tracks.push(Track::new(name, kind));
        self.selected_track = self.tracks.len() - 1;
        self.song_rev += 1;
        self.selected_track
    }

    /// The bars `r` covers, for making the notes of a generated region: each one's length in
    /// quarter notes and signature, the last cut off where the region ends.
    pub fn region_bars(&self, r: &Region) -> Vec<BarSpec> {
        let len = self.region_len_beats(r);
        let (mut at, mut covered) = (self.region_start_beats(r), 0.0f64);
        let mut bars = Vec::new();
        while covered < len - 1e-9 && bars.len() < MAX_GENERATED_BARS {
            let bar0 = self.beats_to_bar(at + 1e-9).floor().max(0.0) as u32;
            let (num, den) = self.signature_of_bar(bar0);
            let full = self.bar_len(bar0);
            bars.push(BarSpec {
                beats: full.min(len - covered),
                num,
                den,
            });
            covered += full;
            at += full;
        }
        bars
    }

    /// What a generated region's notes are made for: a number that changes with the bars the
    /// region covers (their lengths and signatures), and so with its length.
    pub fn generated_key(&self, r: &Region) -> u64 {
        let mut hash = 0xcbf2_9ce4_8422_2325u64;
        let mut mix = |word: u64| {
            hash = (hash ^ word).wrapping_mul(0x0000_0100_0000_01b3);
        };
        for bar in self.region_bars(r) {
            mix(bar.beats.to_bits());
            mix(u64::from(bar.num) << 8 | u64::from(bar.den));
        }
        mix(u64::from(self.key_root));
        if matches!(
            r.generated.as_ref().map(|g| &g.source),
            Some(Generator::Session(sp)) if sp.follow_chords
        ) {
            mix(self.region_start_beats(r).to_bits());
            mix(self.chords.len() as u64);
            for c in &self.chords {
                mix(c.start_beat.to_bits());
                mix(c.len_beats.to_bits());
                for b in c.name.as_bytes() {
                    mix(u64::from(*b));
                }
            }
        }
        hash
    }

    /// Makes the notes of the generated region `ri` of track `ti` again from its settings and
    /// tells the engine.
    pub fn regenerate(&mut self, ti: usize, ri: usize) {
        let Some(r) = self.tracks.get(ti).and_then(|t| t.regions.get(ri)) else {
            return;
        };
        let Some(generated) = &r.generated else {
            return;
        };
        let (notes, controls) = match &generated.source {
            Generator::Pattern(p) => (p.notes(self.region_len_beats(r)), None),
            Generator::Drummer(d) => (drummer_notes(d, &self.region_bars(r)), None),
            Generator::Session(sp) => {
                let (n, c) = crate::session_player::generate_session_region(
                    sp,
                    &self.region_bars(r),
                    &self.chords,
                    self.region_start_beats(r),
                    self.key_root,
                );
                (n, Some(c))
            }
        };
        let key = self.generated_key(r);
        let region = &mut self.tracks[ti].regions[ri];
        region.notes = notes;
        if let Some(c) = controls {
            region.controls = c;
        }
        if let Some(g) = region.generated.as_mut() {
            g.made_for = key;
        }
        self.song_rev += 1;
    }

    /// Makes the notes of every generated region whose bars changed (it was lengthened, or a
    /// signature changed under it). Returns whether any was.
    pub fn refresh_generated(&mut self) -> bool {
        let rev = self.song_rev;
        let (mut stale, mut fresh) = (Vec::new(), Vec::new());
        for (ti, t) in self.tracks.iter().enumerate() {
            for (ri, r) in t.regions.iter().enumerate() {
                let Some(g) = &r.generated else {
                    continue;
                };
                // The bars under a region only change when it is moved or resized (its own
                // numbers) or a signature changes (the song revision).
                let seen = (r.start_bar.to_bits(), r.len_bars.to_bits(), rev);
                if g.seen == seen {
                    continue;
                }
                if g.made_for != self.generated_key(r) {
                    stale.push((ti, ri));
                } else {
                    fresh.push((ti, ri, seen));
                }
            }
        }
        for (ti, ri, seen) in fresh {
            if let Some(g) = self.tracks[ti].regions[ri].generated.as_mut() {
                g.seen = seen;
            }
        }
        for &(ti, ri) in &stale {
            self.regenerate(ti, ri);
        }
        !stale.is_empty()
    }

    /// Notes the keys of the generated regions as they are, without making the notes again (a
    /// project was opened with the notes it was saved with).
    pub fn stamp_generated(&mut self) {
        let keys: Vec<(usize, usize, u64)> = self
            .tracks
            .iter()
            .enumerate()
            .flat_map(|(ti, t)| {
                t.regions
                    .iter()
                    .enumerate()
                    .filter(|(_, r)| r.generated.is_some())
                    .map(move |(ri, r)| (ti, ri, r))
            })
            .map(|(ti, ri, r)| (ti, ri, self.generated_key(r)))
            .collect();
        for (ti, ri, key) in keys {
            if let Some(g) = self.tracks[ti].regions[ri].generated.as_mut() {
                g.made_for = key;
            }
        }
    }

    /// Adds a Pattern or Drummer region of 4 bars to track `ti`, starting at the bar `at_bar`
    /// (1-based), with the notes its settings make. Returns its index; `None` for a track that
    /// holds no MIDI regions.
    pub fn add_generated_region(&mut self, ti: usize, drummer: bool, at_bar: f32) -> Option<usize> {
        let track = self.tracks.get_mut(ti)?;
        if !track.kind.has_regions() || track.kind == TrackKind::Audio {
            return None;
        }
        let drums = track.kind == TrackKind::Drummer
            || track.instrument.is_some_and(|i| i.contains("Drum"));
        let (name, source) = if drummer {
            (
                "Drummer",
                Generator::Drummer(DrummerParams::new(DrumStyle::Rock)),
            )
        } else if drums {
            ("Pattern", Generator::Pattern(PatternParams::drums()))
        } else {
            ("Pattern", Generator::Pattern(PatternParams::melodic()))
        };
        track.regions.push(Region {
            name: name.into(),
            start_bar: at_bar.max(1.0),
            len_bars: 4.0,
            notes: Vec::new(),
            controls: Vec::new(),
            folder: None,
            audio: None,
            missing: None,
            params: RegionParams::default(),
            generated: Some(Generated::new(source)),
            aria: None,
        });
        let ri = track.regions.len() - 1;
        self.regenerate(ti, ri);
        Some(ri)
    }

    /// Synchronizes a track's kind and built-in instrument with the active Session Player kind/style
    /// so switching between Drummer, Bass, and Keyboard immediately produces the right sound.
    pub fn sync_session_track(
        &mut self,
        ti: usize,
        params: &crate::session_player::SessionPlayerParams,
    ) {
        let Some(track) = self.tracks.get_mut(ti) else {
            return;
        };
        match params.kind {
            crate::session_player::SessionPlayerKind::Drummer => {
                track.kind = TrackKind::Drummer;
                track.instrument = None;
                track.bass808 = None;
            }
            crate::session_player::SessionPlayerKind::Bass => {
                track.kind = TrackKind::Instrument;
                if params.bass_style == crate::session_player::BassStyle::Bass808 {
                    if track.bass808.is_none() {
                        track.bass808 = Some(prowave_engine::Bass808Spec::default());
                    }
                    track.instrument = None;
                } else {
                    track.bass808 = None;
                    track.instrument = Some("Retro Bass");
                }
            }
            crate::session_player::SessionPlayerKind::Keyboard => {
                track.kind = TrackKind::Instrument;
                track.bass808 = None;
                track.instrument = Some(if params.keyboard_style.is_pad() {
                    "Warm Pad"
                } else {
                    "Electric Piano"
                });
            }
        }
    }

    /// Adds a 4-bar Session Player region (`Keyboard`, `Bass`, or `Drummer`) at `at_bar`.
    pub fn add_session_region(
        &mut self,
        ti: usize,
        params: crate::session_player::SessionPlayerParams,
        at_bar: f32,
    ) -> Option<usize> {
        let track = self.tracks.get_mut(ti)?;
        if !track.kind.has_regions() || track.kind == TrackKind::Audio {
            return None;
        }
        let name = params.kind.label().to_string();
        track.regions.push(Region {
            name,
            start_bar: at_bar.max(1.0),
            len_bars: 4.0,
            notes: Vec::new(),
            controls: Vec::new(),
            folder: None,
            audio: None,
            missing: None,
            params: RegionParams::default(),
            generated: Some(Generated::new(Generator::Session(params))),
            aria: None,
        });
        let ri = track.regions.len() - 1;
        self.regenerate(ti, ri);
        Some(ri)
    }

    /// Adds an empty MIDI region at `at_bar` (Logic: Create > MIDI Region), ready for the
    /// Piano Roll. Inherits default parameters from `midi_defaults`.
    pub fn add_empty_region(&mut self, ti: usize, at_bar: f32) -> Option<usize> {
        let track = self.tracks.get_mut(ti)?;
        if !track.kind.has_regions() || track.kind == TrackKind::Audio {
            return None;
        }
        track.regions.push(Region {
            name: "MIDI".into(),
            start_bar: at_bar.max(1.0),
            len_bars: 4.0,
            notes: Vec::new(),
            controls: Vec::new(),
            folder: None,
            audio: None,
            missing: None,
            params: self.midi_defaults,
            generated: None,
            aria: None,
        });
        self.song_rev += 1;
        Some(track.regions.len() - 1)
    }

    /// Adds an empty MIDI region of `len_bars` bars to track `ti`, starting at the bar
    /// `start_bar` (1-based). This is what the Pencil tool draws on a MIDI track (Logic: Pencil
    /// tool, click or drag on an empty stretch of a software or external MIDI track); the notes
    /// are then drawn in the Piano Roll. Returns its index; `None` for a track that holds no
    /// MIDI regions or for a region with no length.
    pub fn add_midi_region(&mut self, ti: usize, start_bar: f32, len_bars: f32) -> Option<usize> {
        let track = self.tracks.get_mut(ti)?;
        if !track.kind.has_regions() || track.kind == TrackKind::Audio || len_bars <= 0.0 {
            return None;
        }
        track.regions.push(Region {
            name: track.name.clone(),
            start_bar: start_bar.max(1.0),
            len_bars,
            notes: Vec::new(),
            controls: Vec::new(),
            folder: None,
            audio: None,
            missing: None,
            params: self.midi_defaults,
            generated: None,
            aria: None,
        });
        let ri = track.regions.len() - 1;
        self.song_rev += 1;
        Some(ri)
    }

    /// Turns a generated region into an ordinary MIDI region with the notes it has now, which
    /// can then be edited note by note.
    pub fn convert_to_midi_region(&mut self, ti: usize, ri: usize) {
        if let Some(r) = self.tracks.get_mut(ti).and_then(|t| t.regions.get_mut(ri)) {
            if r.generated.take().is_some() {
                self.song_rev += 1;
            }
        }
    }

    /// The channel name the Inspector shows for track `i`: "Audio 2", "Aux 1" or "Inst 3",
    /// counting the tracks of the same class up to and including it.
    pub fn channel_name(&self, i: usize) -> String {
        let class = |k: TrackKind| match k {
            TrackKind::Audio => 0,
            TrackKind::Aux => 1,
            _ => 2,
        };
        let c = class(self.tracks[i].kind);
        let nth = self.tracks[..=i]
            .iter()
            .filter(|t| class(t.kind) == c)
            .count();
        let label = ["Audio", "Aux", "Inst"][c];
        format!("{label} {nth}")
    }

    /// Index just past the last track inside folder `i` (a track with a higher nesting level
    /// than the folder, directly after it). For a track that is not a folder this is `i + 1`.
    pub fn folder_end(&self, i: usize) -> usize {
        let level = self.tracks[i].indent;
        let mut end = i + 1;
        while end < self.tracks.len() && self.tracks[end].indent > level {
            end += 1;
        }
        end
    }

    /// Whether track `i` is hidden because a folder around it is folded.
    pub fn hidden_by_fold(&self, i: usize) -> bool {
        let mut level = self.tracks[i].indent;
        for j in (0..i).rev() {
            let t = &self.tracks[j];
            if t.indent < level {
                if t.is_stack_parent() && t.folded {
                    return true;
                }
                level = t.indent;
            }
        }
        false
    }

    /// Track > Create Track Stack: puts the tracks `picked` into a new stack. The parent goes
    /// above the first of them, at the nesting level they had, and each picked track (with the
    /// tracks nested under it) moves in under the parent, one level deeper. A picked track that
    /// lies inside another picked one moves with it. A folder stack (`summing` false) is a
    /// `Folder` track. A Summing Stack is an Aux strip that listens to a bus no other strip
    /// uses, and the picked tracks send their output to that bus. Returns the parent's index
    /// and selects it, or `None` (changing nothing) when no track is picked or no bus is free.
    pub fn create_track_stack(&mut self, picked: &[usize], summing: bool) -> Option<usize> {
        let mut sel: Vec<usize> = picked
            .iter()
            .copied()
            .filter(|&i| i < self.tracks.len())
            .collect();
        sel.sort_unstable();
        sel.dedup();
        let mut blocks: Vec<(usize, usize)> = Vec::new();
        for i in sel {
            if blocks.last().is_some_and(|&(_, end)| i < end) {
                continue;
            }
            blocks.push((i, self.folder_end(i)));
        }
        let at = blocks.first()?.0;
        let level = blocks.iter().map(|&(s, _)| self.tracks[s].indent).min()?;
        let bus = if summing {
            Some(self.free_bus()?)
        } else {
            None
        };
        let len = self.tracks.len();
        let mut in_block = vec![false; len];
        let mut block_root = vec![false; len];
        // How far each block's tracks move in nesting: its first track ends one level under the parent.
        let mut moved_by = vec![0i32; len];
        for &(s, e) in &blocks {
            block_root[s] = true;
            let delta = i32::from(level) + 1 - i32::from(self.tracks[s].indent);
            for j in s..e {
                in_block[j] = true;
                moved_by[j] = delta;
            }
        }
        // The new order: what is before the first block, the parent (None), the blocks, the rest.
        let mut order: Vec<Option<usize>> = (0..at).map(Some).collect();
        order.push(None);
        for &(s, e) in &blocks {
            order.extend((s..e).map(Some));
        }
        order.extend((at..len).filter(|&j| !in_block[j]).map(Some));
        let mut new_index = vec![0usize; len];
        for (k, o) in order.iter().enumerate() {
            if let Some(j) = *o {
                new_index[j] = k;
            }
        }

        // Numbered among the stacks of the same type.
        let n = self
            .tracks
            .iter()
            .filter(|t| {
                if summing {
                    t.summing_stack
                } else {
                    t.kind == TrackKind::Folder
                }
            })
            .count()
            + 1;
        let mut parent = if summing {
            Track::new(format!("Sub {n}"), TrackKind::Aux)
        } else {
            Track::new(format!("Folder {n}"), TrackKind::Folder)
        };
        parent.indent = level;
        parent.color = STACK_COLOR;
        parent.summing_stack = summing;
        parent.aux_bus = bus.unwrap_or(0);

        let mut old: Vec<Option<Track>> = std::mem::take(&mut self.tracks)
            .into_iter()
            .map(Some)
            .collect();
        let mut tracks: Vec<Track> = Vec::with_capacity(len + 1);
        let mut parent = Some(parent);
        for o in order {
            match o {
                None => tracks.extend(parent.take()),
                Some(j) => {
                    let Some(mut t) = old[j].take() else {
                        continue;
                    };
                    t.indent = (i32::from(t.indent) + moved_by[j]).clamp(0, 255) as u8;
                    t.vca = t.vca.and_then(|v| new_index.get(v).copied());
                    // The children of a summing stack play into its bus. Only strips have an
                    // output to send there: a track stack has no sound of its own.
                    if let (Some(bus), true) = (bus, block_root[j]) {
                        if !matches!(t.kind, TrackKind::Folder | TrackKind::Vca) {
                            t.output = bus;
                        }
                    }
                    tracks.push(t);
                }
            }
        }
        self.tracks = tracks;
        self.remap_osc_tracks(|track| new_index.get(track).copied());
        self.selected_track = at;
        self.normalize_nesting();
        self.song_rev += 1;
        Some(at)
    }

    /// A bus number nothing uses yet: no Aux strip listens to it, no track plays into it and no
    /// send goes to it. The highest such number, so the low numbers stay free for the user's own
    /// sends. `None` when every bus is in use.
    pub fn free_bus(&self) -> Option<u16> {
        (1..=prowave_engine::MAX_BUSES as u16).rev().find(|&b| {
            !self.bus_has_aux(b)
                && self
                    .tracks
                    .iter()
                    .all(|t| t.output != b && t.sends.iter().all(|s| s.bus != Some(b)))
        })
    }

    /// Track > Release Track Stack: removes the stack parent `i` (a folder or a Summing Stack) and
    /// lifts the tracks inside it one level. A child of a Summing Stack goes back to Stereo Out.
    /// Returns false (and changes nothing) when `i` is not a stack parent.
    pub fn release_track_stack(&mut self, i: usize) -> bool {
        if self.tracks.get(i).is_none_or(|t| !t.is_stack_parent()) {
            return false;
        }
        let bus = self.aux_bus_of(i);
        let end = self.folder_end(i);
        for t in &mut self.tracks[i + 1..end] {
            t.indent = t.indent.saturating_sub(1);
            if bus != 0 && t.output == bus {
                t.output = 0;
            }
        }
        self.tracks.remove(i);
        self.track_index_removed(i);
        if self.selected_track > i {
            self.selected_track -= 1;
        }
        self.selected_track = self.selected_track.min(self.tracks.len().saturating_sub(1));
        self.song_rev += 1;
        true
    }

    /// Keeps indexed references pointing at the same tracks after inserting a track.
    pub fn track_index_inserted(&mut self, at: usize) {
        for t in &mut self.tracks {
            if let Some(v) = t.vca.as_mut() {
                if *v >= at {
                    *v += 1;
                }
            }
        }
        self.remap_osc_tracks(|track| track.checked_add(usize::from(track >= at)));
    }

    /// Drops references to a removed track and shifts references to later tracks.
    pub fn track_index_removed(&mut self, removed: usize) {
        for t in &mut self.tracks {
            t.vca = match t.vca {
                Some(v) if v == removed => None,
                Some(v) if v > removed => Some(v - 1),
                other => other,
            };
        }
        self.remap_osc_tracks(|track| {
            (track != removed).then(|| track - usize::from(track > removed))
        });
    }

    pub(crate) fn remap_osc_tracks(&mut self, index: impl Fn(usize) -> Option<usize>) {
        use prowave_project::OscTarget;
        self.osc_bindings.retain(|_, binding| {
            let (OscTarget::Macro { track, .. } | OscTarget::Fx { track, .. }) = binding;
            if let Some(next) = index(*track) {
                *track = next;
                true
            } else {
                false
            }
        });
    }

    /// The VCA track that controls track `i`, if it has one.
    pub fn vca_of(&self, i: usize) -> Option<&Track> {
        let t = self.tracks.get(i)?;
        let vca = self.tracks.get(t.vca?)?;
        (vca.kind == TrackKind::Vca && t.kind != TrackKind::Vca).then_some(vca)
    }

    /// Assigns track `i` to the VCA track `vca` (or to none). Only a track that is not a VCA
    /// itself can be assigned, and only to a VCA track; returns whether it changed.
    pub fn assign_vca(&mut self, i: usize, vca: Option<usize>) -> bool {
        let valid =
            vca.is_none_or(|v| self.tracks.get(v).is_some_and(|t| t.kind == TrackKind::Vca));
        match self.tracks.get(i) {
            Some(t) if valid && t.kind != TrackKind::Vca && t.vca != vca => {
                self.tracks[i].vca = vca;
                true
            }
            _ => false,
        }
    }

    /// Makes a mix group named `name` (with every attribute on) and returns its index, or
    /// `None` at the limit.
    pub fn add_group(&mut self, name: &str) -> Option<usize> {
        if self.groups.len() >= MAX_GROUPS {
            return None;
        }
        self.groups.push(MixGroup::new(name));
        Some(self.groups.len() - 1)
    }

    /// Puts track `i` in group `g` (or in none). Folders and VCA tracks have no strip to group.
    pub fn assign_group(&mut self, i: usize, g: Option<usize>) -> bool {
        let valid = g.is_none_or(|g| g < self.groups.len());
        match self.tracks.get_mut(i) {
            Some(t) if valid && !matches!(t.kind, TrackKind::Folder | TrackKind::Vca) => {
                let changed = t.group != g;
                t.group = g;
                changed
            }
            _ => false,
        }
    }

    /// Takes group `g` away; its tracks are left without one, and the groups after it move up.
    pub fn delete_group(&mut self, g: usize) {
        if g >= self.groups.len() {
            return;
        }
        self.groups.remove(g);
        for t in self.tracks.iter_mut() {
            t.group = match t.group {
                Some(x) if x == g => None,
                Some(x) if x > g => Some(x - 1),
                other => other,
            };
        }
    }

    /// The other tracks of track `i`'s group, when the group has the attribute `attr` (a
    /// function of the group).
    pub fn group_mates(&self, i: usize, attr: impl Fn(&MixGroup) -> bool) -> Vec<usize> {
        let Some(g) = self.tracks.get(i).and_then(|t| t.group) else {
            return Vec::new();
        };
        if !self.groups.get(g).is_some_and(attr) {
            return Vec::new();
        }
        (0..self.tracks.len())
            .filter(|j| *j != i && self.tracks[*j].group == Some(g))
            .collect()
    }

    /// Sets Mute on track `i` and on the tracks of its group, if the group has Mute.
    pub fn set_mute(&mut self, i: usize, on: bool) {
        for j in std::iter::once(i).chain(self.group_mates(i, |g| g.mute)) {
            if let Some(t) = self.tracks.get_mut(j) {
                t.mute = on;
            }
        }
    }

    /// Sets Solo on track `i` and on the tracks of its group, if the group has Solo.
    pub fn set_solo(&mut self, i: usize, on: bool) {
        for j in std::iter::once(i).chain(self.group_mates(i, |g| g.solo)) {
            if let Some(t) = self.tracks.get_mut(j) {
                t.solo = on;
            }
        }
    }

    /// The bus an Aux strip listens to: an Aux strip made for a bus says which, the others
    /// take the bus of their rank among them (Aux 1 takes Bus 1, the next Aux Bus 2, and so on
    /// up to [`prowave_engine::MAX_BUSES`]). 0 for any other strip, and for an Aux strip past
    /// that.
    pub fn aux_bus_of(&self, i: usize) -> u16 {
        match self.tracks.get(i) {
            Some(t) if t.kind == TrackKind::Aux && t.aux_bus != 0 => t.aux_bus,
            Some(t) if t.kind == TrackKind::Aux => {
                let n = self.tracks[..=i]
                    .iter()
                    .filter(|t| t.kind == TrackKind::Aux && t.aux_bus == 0)
                    .count();
                if n <= prowave_engine::MAX_BUSES {
                    n as u16
                } else {
                    0
                }
            }
            _ => 0,
        }
    }

    /// Whether an Aux strip listens to `bus`.
    pub fn bus_has_aux(&self, bus: u16) -> bool {
        bus != 0 && (0..self.tracks.len()).any(|i| self.aux_bus_of(i) == bus)
    }

    /// Ensures an Aux track exists that listens to `bus`. If none exists, creates one and returns its index.
    pub fn ensure_aux_for_bus(&mut self, bus: u16) -> usize {
        if bus == 0 {
            return 0;
        }
        if let Some(i) = (0..self.tracks.len()).find(|&i| self.aux_bus_of(i) == bus) {
            return i;
        }
        let mut aux = Track::new(format!("Aux {bus}"), TrackKind::Aux);
        aux.aux_bus = bus;
        self.tracks.push(aux);
        self.song_rev += 1;
        self.tracks.len() - 1
    }

    /// Whether track `i` is muted, by its own Mute or by its VCA's.
    pub fn is_muted(&self, i: usize) -> bool {
        self.tracks.get(i).is_some_and(|t| t.mute) || self.vca_of(i).is_some_and(|v| v.mute)
    }

    /// Whether track `i` is soloed, by its own Solo or by its VCA's. A VCA track is never
    /// soloed itself: it makes no sound, its Solo reaches the tracks assigned to it.
    pub fn is_soloed(&self, i: usize) -> bool {
        self.tracks
            .get(i)
            .is_some_and(|t| t.kind != TrackKind::Vca && t.solo)
            || self.vca_of(i).is_some_and(|v| v.solo)
    }

    /// Whether any track is soloed (the others then fall silent).
    pub fn any_solo(&self) -> bool {
        (0..self.tracks.len()).any(|i| self.is_soloed(i))
    }

    /// What the engine mixes track `i` with: its level plus its VCA's, and Mute and Solo from
    /// the track or its VCA. A VCA track itself is left at unity: it has no sound.
    pub fn track_mix_of(&self, i: usize) -> (f32, bool, bool) {
        let Some(t) = self.tracks.get(i) else {
            return (0.0, false, false);
        };
        if t.kind == TrackKind::Vca {
            return (0.0, false, false);
        }
        let vca_db = self.vca_of(i).map_or(0.0, |v| v.volume_db);
        let folder_db = self.folder_db_of(i);
        (
            t.volume_db + vca_db + folder_db,
            self.is_muted(i),
            self.is_soloed(i),
        )
    }

    /// The level the folder tracks around track `i` add to it: the volume of each folder track
    /// (Logic: a folder's fader scales everything inside it). A Summing Stack's fader is the
    /// level of its own bus, so it adds nothing here.
    pub fn folder_db_of(&self, i: usize) -> f32 {
        let Some(t) = self.tracks.get(i) else {
            return 0.0;
        };
        let mut level = t.indent;
        let mut db = 0.0;
        for j in (0..i).rev() {
            if level == 0 {
                break;
            }
            let u = &self.tracks[j];
            if u.indent < level {
                if u.kind == TrackKind::Folder {
                    db += u.volume_db;
                }
                level = u.indent;
            }
        }
        db
    }

    /// Track > Delete Track: removes track `i` with its regions. Deleting a folder keeps the
    /// tracks inside it (as Release Track Stack does). The last track cannot be deleted, so
    /// there is always a selected track; returns false then and when `i` does not exist.
    pub fn delete_track(&mut self, i: usize) -> bool {
        if i >= self.tracks.len() || self.tracks.len() == 1 {
            return false;
        }
        if self.tracks[i].is_stack_parent() {
            return self.release_track_stack(i);
        }
        self.tracks.remove(i);
        self.track_index_removed(i);
        if self.selected_track > i {
            self.selected_track -= 1;
        }
        self.selected_track = self.selected_track.min(self.tracks.len() - 1);
        self.normalize_nesting();
        self.song_rev += 1;
        true
    }

    /// Sets Mute and/or Solo on folder `i` and on every track inside it, as a folder's M and S
    /// buttons do.
    pub fn set_folder_flags(&mut self, i: usize, mute: Option<bool>, solo: Option<bool>) {
        let end = self.folder_end(i);
        for t in &mut self.tracks[i..end] {
            t.mute = mute.unwrap_or(t.mute);
            t.solo = solo.unwrap_or(t.solo);
        }
    }

    /// Repairs folder nesting: a track can sit at most one level below the track before it,
    /// and only when that one is a `Folder`. Run after loading a file that may be hand-edited.
    pub fn normalize_nesting(&mut self) {
        let mut allowed = 0u8;
        for t in &mut self.tracks {
            t.indent = t.indent.min(allowed);
            allowed = t.indent + u8::from(t.is_stack_parent());
        }
    }

    /// Moves one half of the time signature by `steps` (up is positive) and returns whether it
    /// changed. The numerator runs 1-99, the denominator through the powers of two 1-64; both
    /// stop at their ends. Regions sit on bars, so a change moves them in time: the song
    /// revision is bumped to have the engine reposition them.
    pub fn step_signature(&mut self, part: SigPart, steps: i32) -> bool {
        self.set_signature_from(1, stepped_signature(self.sig, part, steps))
    }

    /// [`Project::step_signature`] for the signature in force at the 0-based bar `bar0`: the
    /// change that holds there (or the song's own) is the one that moves.
    pub fn step_signature_at(&mut self, bar0: u32, part: SigPart, steps: i32) -> bool {
        let from = self
            .sig_changes
            .iter()
            .rev()
            .find(|c| c.bar <= bar0 + 1)
            .map_or(1, |c| c.bar);
        let now = self.signature_of_bar(bar0);
        self.set_signature_from(from, stepped_signature(now, part, steps))
    }

    /// Logic-style position for a beat: (bar, beat, division, tick), all 1-based, where
    /// "beat" is the signature's beat (an eighth in 6/8), divisions are 16th notes and there
    /// are 240 ticks per division.
    pub fn bbdt(&self, beats: f64) -> (u32, u32, u32, u32) {
        let beats = beats.max(0.0);
        let bar0 = self.beats_to_bar(beats) as u32;
        let unit = unit_of(self.signature_of_bar(bar0).1);
        let bar = bar0 + 1;
        let in_beats = (beats - self.bar_to_beats(bar0 as f64)).max(0.0) / unit;
        let beat = in_beats as u32 + 1;
        let divs = (unit * 4.0).max(1.0);
        let sixteenths = in_beats.fract() * divs;
        let div = sixteenths as u32 + 1;
        let tick = (sixteenths.fract() * 240.0) as u32 + 1;
        (bar, beat, div, tick)
    }

    pub fn bar_beat_tick(&self) -> (u32, u32, u32) {
        let beats = self.position_beats.max(0.0);
        let bar0 = self.beats_to_bar(beats) as u32;
        let unit = unit_of(self.signature_of_bar(bar0).1);
        let bar = bar0 + 1;
        let in_beats = (beats - self.bar_to_beats(bar0 as f64)).max(0.0) / unit;
        let beat = in_beats as u32 + 1;
        let tick = (in_beats.fract() * 960.0) as u32;
        (bar, beat, tick)
    }

    /// The project start time, in frames of the SMPTE frame rate.
    pub fn smpte_offset_frames(&self) -> i64 {
        let [h, m, s, f] = self.smpte_start;
        self.smpte_rate.frames_of(prowave_engine::Smpte {
            h,
            m,
            s,
            f,
            subframe: 0,
        })
    }

    /// The SMPTE time of `beat` as Logic's display shows it: `hh:mm:ss:ff.ss`, 80 subframes
    /// to a frame, with a `;` before the frames in drop frame. It follows every tempo change
    /// and curve.
    pub fn timecode_at(&self, beat: f64) -> String {
        let rate = self.smpte_rate;
        let frames =
            self.tempo_map()
                .smpte_frames_at(beat.max(0.0), rate, self.smpte_offset_frames());
        let t = rate.smpte_of_frames(frames);
        // The same rounding the label got, so a position on a frame shows `.00`.
        let whole = (frames * 1e6).round() / 1e6;
        let sub = ((whole - whole.floor()) * 80.0) as u32;
        let sep = if rate.is_drop_frame() { ';' } else { ':' };
        format!("{:02}:{:02}:{:02}{sep}{:02}.{sub:02}", t.h, t.m, t.s, t.f)
    }

    /// [`Project::timecode_at`] the playhead.
    pub fn timecode(&self) -> String {
        self.timecode_at(self.position_beats)
    }
}

/// `sig` with one half moved by `steps`: the numerator runs 1-99, the denominator through the
/// powers of two 1-64; both stop at their ends.
fn stepped_signature(sig: (u8, u8), part: SigPart, steps: i32) -> (u8, u8) {
    match part {
        SigPart::Numerator => ((i32::from(sig.0) + steps).clamp(1, 99) as u8, sig.1),
        SigPart::Denominator => {
            let at = SIGNATURE_DENOMINATORS
                .iter()
                .position(|d| *d == sig.1)
                .unwrap_or(2);
            let last = SIGNATURE_DENOMINATORS.len() as i32 - 1;
            let to = (at as i32 + steps).clamp(0, last) as usize;
            (sig.0, SIGNATURE_DENOMINATORS[to])
        }
    }
}

/// A time-signature change on the Signature track: `num/den` from the start of the 1-based
/// `bar` (always 2 or later; bar 1 is [`Project::sig`]).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct SigChange {
    pub bar: u32,
    pub num: u8,
    pub den: u8,
    pub key_root: Option<u8>,
    pub key_scale: Option<u8>,
}

/// Returns the legacy static string for a given root note (0..11) and scale mode (0..11).
pub fn legacy_key_str(root: u8, scale: u8) -> &'static str {
    const LEGACY_KEYS: [[&str; 12]; 12] = [
        // 0: Major
        [
            "Cmaj", "C#maj", "Dmaj", "Ebmaj", "Emaj", "Fmaj", "F#maj", "Gmaj", "Abmaj", "Amaj",
            "Bbmaj", "Bmaj",
        ],
        // 1: Natural Minor
        [
            "Cmin", "C#min", "Dmin", "Ebmin", "Emin", "Fmin", "F#min", "Gmin", "Abmin", "Amin",
            "Bbmin", "Bmin",
        ],
        // 2: Harmonic Minor
        [
            "Charmmin",
            "C#harmmin",
            "Dharmmin",
            "Ebharmmin",
            "Eharmmin",
            "Fharmmin",
            "F#harmmin",
            "Gharmmin",
            "Abharmmin",
            "Aharmmin",
            "Bbharmmin",
            "Bharmmin",
        ],
        // 3: Melodic Minor
        [
            "Cmelmin", "C#melmin", "Dmelmin", "Ebmelmin", "Emelmin", "Fmelmin", "F#melmin",
            "Gmelmin", "Abmelmin", "Amelmin", "Bbmelmin", "Bmelmin",
        ],
        // 4: Dorian
        [
            "Cdor", "C#dor", "Ddor", "Ebdor", "Edor", "Fdor", "F#dor", "Gdor", "Abdor", "Ador",
            "Bbdor", "Bdor",
        ],
        // 5: Phrygian
        [
            "Cphr", "C#phr", "Dphr", "Ebphr", "Ephr", "Fphr", "F#phr", "Gphr", "Abphr", "Aphr",
            "Bbphr", "Bphr",
        ],
        // 6: Lydian
        [
            "Clyd", "C#lyd", "Dlyd", "Eblyd", "Elyd", "Flyd", "F#lyd", "Glyd", "Ablyd", "Alyd",
            "Bblyd", "Blyd",
        ],
        // 7: Mixolydian
        [
            "Cmix", "C#mix", "Dmix", "Ebmix", "Emix", "Fmix", "F#mix", "Gmix", "Abmix", "Amix",
            "Bbmix", "Bmix",
        ],
        // 8: Locrian
        [
            "Cloc", "C#loc", "Dloc", "Ebloc", "Eloc", "Floc", "F#loc", "Gloc", "Abloc", "Aloc",
            "Bbloc", "Bloc",
        ],
        // 9: Major Pentatonic
        [
            "Cmajpent",
            "C#majpent",
            "Dmajpent",
            "Ebmajpent",
            "Emajpent",
            "Fmajpent",
            "F#majpent",
            "Gmajpent",
            "Abmajpent",
            "Amajpent",
            "Bbmajpent",
            "Bmajpent",
        ],
        // 10: Minor Pentatonic
        [
            "Cminpent",
            "C#minpent",
            "Dminpent",
            "Ebminpent",
            "Eminpent",
            "Fminpent",
            "F#minpent",
            "Gminpent",
            "Abminpent",
            "Aminpent",
            "Bbminpent",
            "Bminpent",
        ],
        // 11: Chromatic
        [
            "Cchrom", "C#chrom", "Dchrom", "Ebchrom", "Echrom", "Fchrom", "F#chrom", "Gchrom",
            "Abchrom", "Achrom", "Bbchrom", "Bchrom",
        ],
    ];
    LEGACY_KEYS[(scale as usize).min(11)][(root as usize).min(11)]
}

/// Parses a legacy key signature string (e.g. "Cmaj", "Ebmin") into root and scale indices (0..11).
pub fn parse_key_str(s: &str) -> (u8, u8) {
    let s = s.trim();
    if s.is_empty() {
        return (0, 0);
    }
    let (root_part, scale_part) = if s.len() >= 4 && (s.ends_with("maj") || s.ends_with("min")) {
        s.split_at(s.len() - 3)
    } else {
        (s, "maj")
    };
    let root = match root_part {
        "C" => 0,
        "C#" | "Db" => 1,
        "D" => 2,
        "D#" | "Eb" => 3,
        "E" => 4,
        "F" => 5,
        "F#" | "Gb" => 6,
        "G" => 7,
        "G#" | "Ab" => 8,
        "A" => 9,
        "A#" | "Bb" => 10,
        "B" | "Cb" => 11,
        _ => 0,
    };
    let scale = if scale_part == "min" { 1 } else { 0 };
    (root, scale)
}

/// The signature track seen from outside the [`Project`]: the first bar's signature and the
/// changes after it, with the bar maths. Copy it from [`Project::sigs`]; [`SigRef::to_owned`]
/// gives a copy that does not borrow the project.
#[derive(Clone, Copy)]
pub struct SigRef<'a> {
    pub first: (u8, u8),
    pub changes: &'a [SigChange],
}

/// [`SigRef`] that owns its changes, to move into closures while the project is edited.
#[derive(Clone, Debug, PartialEq)]
pub struct SigOwned {
    pub first: (u8, u8),
    pub changes: Vec<SigChange>,
}

impl SigOwned {
    pub fn as_ref(&self) -> SigRef<'_> {
        SigRef {
            first: self.first,
            changes: &self.changes,
        }
    }
}

impl SigRef<'_> {
    pub fn to_owned(self) -> SigOwned {
        SigOwned {
            first: self.first,
            changes: self.changes.to_vec(),
        }
    }

    pub fn signature_of_bar(self, bar0: u32) -> (u8, u8) {
        let n = self.changes.partition_point(|c| c.bar <= bar0 + 1);
        n.checked_sub(1)
            .map_or(self.first, |i| (self.changes[i].num, self.changes[i].den))
    }

    pub fn bar_len(self, bar0: u32) -> f64 {
        let (num, den) = self.signature_of_bar(bar0);
        num.max(1) as f64 * unit_of(den)
    }

    pub fn bar_to_beats(self, bar0: f64) -> f64 {
        let bar0 = bar0.max(0.0);
        let (mut beats, mut at, mut len) = (0.0, 0.0, self.bar_len(0));
        for c in self.changes {
            let start = (c.bar - 1) as f64;
            if start >= bar0 {
                break;
            }
            beats += (start - at) * len;
            at = start;
            len = c.num.max(1) as f64 * unit_of(c.den);
        }
        beats + (bar0 - at) * len
    }

    pub fn beats_to_bar(self, beats: f64) -> f64 {
        let beats = beats.max(0.0);
        let (mut at_beats, mut at, mut len) = (0.0, 0.0, self.bar_len(0));
        for c in self.changes {
            let start = (c.bar - 1) as f64;
            let start_beats = at_beats + (start - at) * len;
            if start_beats > beats {
                break;
            }
            at_beats = start_beats;
            at = start;
            len = c.num.max(1) as f64 * unit_of(c.den);
        }
        at + (beats - at_beats) / len
    }

    pub fn beat_unit_at(self, beats: f64) -> f64 {
        unit_of(self.signature_of_bar(self.beats_to_bar(beats) as u32).1)
    }

    pub fn bar_len_at(self, beats: f64) -> f64 {
        self.bar_len(self.beats_to_bar(beats) as u32)
    }

    pub fn bar_start(self, beats: f64) -> f64 {
        self.bar_to_beats(self.beats_to_bar(beats).floor())
    }

    pub fn next_bar_start(self, beats: f64) -> f64 {
        self.bar_to_beats(self.beats_to_bar(beats).floor() + 1.0)
    }

    /// The bar line nearest to `beats`.
    pub fn nearest_bar_line(self, beats: f64) -> f64 {
        self.bar_to_beats(self.beats_to_bar(beats).round())
    }

    pub(crate) fn bar_info(self, bar0: u32) -> BarInfo {
        let (num, den) = self.signature_of_bar(bar0);
        BarInfo {
            bar0,
            start: self.bar_to_beats(f64::from(bar0)),
            num,
            unit: unit_of(den),
        }
    }

    pub fn bars_in(self, from: f64, to: f64) -> Vec<BarInfo> {
        let first = self.beats_to_bar(from.max(0.0)).floor() as u32;
        let mut out = Vec::new();
        for bar0 in first..first.saturating_add(4096) {
            let bar = self.bar_info(bar0);
            if bar.start > to {
                break;
            }
            out.push(bar);
        }
        out
    }
}

/// One bar of the song, for drawing grids and rulers.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BarInfo {
    /// 0-based bar number.
    pub bar0: u32,
    /// Where it starts, in quarter notes.
    pub start: f64,
    /// Beats in the bar (the signature's numerator).
    pub num: u8,
    /// Quarter notes in one beat of the bar.
    pub unit: f64,
}

/// The last bar a signature change may start at.
pub const MAX_SIG_BAR: u32 = 9999;

/// Length of one signature beat in quarter notes: 1 for x/4, 0.5 for x/8, 2 for x/2. An
/// invalid denominator counts as 4.
fn unit_of(den: u8) -> f64 {
    match den {
        d @ (1 | 2 | 4 | 8 | 16 | 32 | 64) => 4.0 / d as f64,
        _ => 1.0,
    }
}

/// `den` if a time signature can have it, else 4.
fn valid_denominator(den: u8) -> u8 {
    if SIGNATURE_DENOMINATORS.contains(&den) {
        den
    } else {
        4
    }
}

/// The beat lengths a time signature can have (its denominator), as Logic offers them.
pub const SIGNATURE_DENOMINATORS: [u8; 7] = [1, 2, 4, 8, 16, 32, 64];

/// One half of a time signature.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SigPart {
    Numerator,
    Denominator,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn signature_parts_step_and_stop_at_their_ends() {
        let mut p = Project::demo();
        assert_eq!(p.sig, (4, 4));
        assert!(p.step_signature(SigPart::Numerator, 2));
        assert!(p.step_signature(SigPart::Denominator, 1));
        assert_eq!(p.sig, (6, 8), "the denominator steps through powers of two");
        assert!(p.step_signature(SigPart::Denominator, 3));
        assert_eq!(p.sig, (6, 64));
        assert!(!p.step_signature(SigPart::Denominator, 5), "stops at 64");
        assert!(p.step_signature(SigPart::Denominator, -9));
        assert_eq!(p.sig.1, 1, "and at 1");
        p.step_signature(SigPart::Numerator, 500);
        assert_eq!(p.sig.0, 99);
        p.step_signature(SigPart::Numerator, -500);
        assert_eq!(p.sig.0, 1);
    }

    #[test]
    fn a_changed_signature_moves_bars_and_asks_the_engine_to_follow() {
        let mut p = Project::demo();
        let rev = p.song_rev;
        assert_eq!(p.bar_len(0), 4.0);
        assert!(p.step_signature(SigPart::Numerator, -1));
        assert!(p.step_signature(SigPart::Denominator, 1));
        assert_eq!(p.sig, (3, 8));
        assert_eq!(p.bar_len(0), 1.5);
        assert_eq!(p.song_rev, rev + 2);

        // Nothing changes at an end stop, so there is nothing to resend.
        let mut q = Project::demo();
        let rev = q.song_rev;
        assert!(!q.step_signature(SigPart::Numerator, 0));
        assert_eq!(q.song_rev, rev);
    }

    /// 4/4 for two bars, 3/4 for two, 6/8 for two, then 7/8: bars 3, 5 and 7 (1-based).
    fn mixed_signatures() -> Project {
        let mut p = Project::demo();
        assert!(p.set_signature_from(3, (3, 4)));
        assert!(p.set_signature_from(5, (6, 8)));
        assert!(p.set_signature_from(7, (7, 8)));
        p
    }

    #[test]
    fn bars_have_the_length_of_their_signature() {
        let p = mixed_signatures();
        let lens: Vec<f64> = (0..8).map(|b| p.bar_len(b)).collect();
        assert_eq!(lens, [4.0, 4.0, 3.0, 3.0, 3.0, 3.0, 3.5, 3.5]);
        assert_eq!(p.signature_of_bar(1), (4, 4));
        assert_eq!(p.signature_of_bar(2), (3, 4));
        assert_eq!(p.signature_of_bar(4), (6, 8));
        assert_eq!(p.signature_of_bar(99), (7, 8));
        // Quarter notes at the start of each bar.
        let starts: Vec<f64> = (0..9).map(|b| p.bar_to_beats(b as f64)).collect();
        assert_eq!(starts, [0.0, 4.0, 8.0, 11.0, 14.0, 17.0, 20.0, 23.5, 27.0]);
        // Half way through the 3/4 bar.
        assert_eq!(p.bar_to_beats(2.5), 9.5);
        assert_eq!(p.beats_to_bar(9.5), 2.5);
    }

    #[test]
    fn beats_and_bars_convert_back_and_forth() {
        let p = mixed_signatures();
        for i in 0..400 {
            let beats = i as f64 * 0.37;
            let back = p.bar_to_beats(p.beats_to_bar(beats));
            assert!((back - beats).abs() < 1e-9, "{beats} -> {back}");
        }
        assert_eq!(p.bar_start(12.0), 11.0);
        assert_eq!(p.next_bar_start(12.0), 14.0);
        assert_eq!(p.next_bar_start(14.0), 17.0);
        assert_eq!(p.beat_unit_at(1.0), 1.0, "x/4 beat");
        assert_eq!(p.beat_unit_at(15.0), 0.5, "x/8 beat");
    }

    #[test]
    fn positions_read_in_the_signature_of_their_bar() {
        let mut p = mixed_signatures();
        // 6/8: bar 5 starts at 14; one eighth in is 14.5 -> bar 5, beat 2.
        assert_eq!(p.bbdt(14.5), (5, 2, 1, 1));
        // 3/4: bar 3 starts at 8; beat 3 of that bar is at 10.
        assert_eq!(p.bbdt(10.0), (3, 3, 1, 1));
        p.position_beats = 10.0;
        assert_eq!(p.bar_beat_tick(), (3, 3, 0));
        p.position_beats = 23.5;
        assert_eq!(p.bar_beat_tick(), (8, 1, 0));
    }

    #[test]
    fn regions_sit_on_bars_whatever_the_signatures() {
        let p = mixed_signatures();
        let mut r = p.tracks[0].regions[0].clone();
        r.start_bar = 4.0;
        r.len_bars = 2.0;
        assert_eq!(p.region_start_beats(&r), 11.0);
        assert_eq!(p.region_end_beats(&r), 17.0);
        assert_eq!(p.region_len_beats(&r), 6.0);
    }

    #[test]
    fn signature_changes_are_kept_in_order_and_edited_in_place() {
        let mut p = Project::demo();
        let rev = p.song_rev;
        assert!(p.set_signature_from(9, (5, 4)));
        assert!(p.set_signature_from(3, (3, 4)));
        assert!(
            !p.set_signature_from(3, (3, 4)),
            "the same again changes nothing"
        );
        assert!(
            p.set_signature_from(3, (3, 8)),
            "edits the change on that bar"
        );
        let bars: Vec<u32> = p.sig_changes.iter().map(|c| c.bar).collect();
        assert_eq!(bars, [3, 9]);
        assert_eq!(
            p.sig_changes[0],
            SigChange {
                bar: 3,
                num: 3,
                den: 8,
                key_root: Some(0),
                key_scale: Some(0),
            }
        );
        assert!(p.song_rev > rev, "the engine is asked to follow");
        // Bar 1 is the song's own signature.
        assert!(p.set_signature_from(1, (6, 8)));
        assert_eq!(p.sig, (6, 8));
        assert_eq!(p.sig_changes.len(), 2);
        // Bad values are fixed; a change can be removed, bar 1's cannot.
        assert!(p.set_signature_from(20, (0, 5)));
        assert_eq!(p.signature_of_bar(25), (1, 4));
        assert!(p.remove_signature_at(20));
        assert!(!p.remove_signature_at(20));
        assert!(!p.remove_signature_at(1));
    }

    #[test]
    fn stepping_edits_the_signature_in_force_at_a_bar() {
        let mut p = Project::demo();
        p.set_signature_from(5, (3, 4));
        // Bar 7 (0-based 6) is in the 3/4 block: that block changes, not the first.
        assert!(p.step_signature_at(6, SigPart::Numerator, 1));
        assert_eq!(p.sig, (4, 4));
        assert_eq!(
            p.sig_changes[0],
            SigChange {
                bar: 5,
                num: 4,
                den: 4,
                key_root: Some(0),
                key_scale: Some(0),
            }
        );
        // Bar 2 is in the first block.
        assert!(p.step_signature_at(1, SigPart::Denominator, 1));
        assert_eq!(p.sig, (4, 8));
        assert_eq!(p.sig_changes.len(), 1);
    }

    #[test]
    fn key_signature_updates_and_lookup_at_playhead() {
        let mut p = Project::demo();
        assert_eq!(p.key_at(0.0), (0, 0)); // C Major at start
        assert_eq!(p.key_at_bar(1), (0, 0));

        // Update Project Key at Bar 1 to D Dorian (root 2, scale 4)
        assert!(p.set_key_at(1, 2, 4));
        assert_eq!(p.key_root, 2);
        assert_eq!(p.key_scale, 4);
        assert_eq!(p.key, "Ddor");
        assert_eq!(p.key_at(0.0), (2, 4));
        assert_eq!(p.key_at_bar(1), (2, 4));
        assert_eq!(p.key_at_bar(4), (2, 4));

        // Set Key at Bar 5 to Eb Natural Minor (root 3, scale 1)
        assert!(p.set_key_at(5, 3, 1));
        assert_eq!(p.sig_changes.len(), 1);
        assert_eq!(p.sig_changes[0].bar, 5);
        assert_eq!(p.sig_changes[0].key_root, Some(3));
        assert_eq!(p.sig_changes[0].key_scale, Some(1));

        // Before Bar 5 stays D Dorian
        assert_eq!(p.key_at_bar(1), (2, 4));
        assert_eq!(p.key_at_bar(4), (2, 4));
        assert_eq!(p.key_at(0.0), (2, 4));
        assert_eq!(p.key_at(15.9), (2, 4));

        // At and after Bar 5 is Eb Natural Minor
        assert_eq!(p.key_at_bar(5), (3, 1));
        assert_eq!(p.key_at_bar(10), (3, 1));
        assert_eq!(p.key_at(16.0), (3, 1)); // bar 5 starts at beat 16 in 4/4
        assert_eq!(p.key_at(32.0), (3, 1));

        // Updating Bar 5 again updates the existing signature event without duplicating
        assert!(p.set_key_at(5, 9, 0)); // A Major
        assert_eq!(p.sig_changes.len(), 1);
        assert_eq!(p.sig_changes[0].key_root, Some(9));
        assert_eq!(p.sig_changes[0].key_scale, Some(0));
        assert_eq!(p.key_at_bar(5), (9, 0));
    }

    #[test]
    fn bars_in_a_range_are_listed_with_their_signature() {
        let p = mixed_signatures();
        let bars = p.bars_in(9.0, 15.0);
        let got: Vec<(u32, f64, u8)> = bars.iter().map(|b| (b.bar0, b.start, b.num)).collect();
        // Bar 3 holds beat 9 (it starts at 8); bar 5 starts at 14 and is the last one at 15.
        assert_eq!(got, [(2, 8.0, 3), (3, 11.0, 3), (4, 14.0, 6)]);
        assert_eq!(bars[2].unit, 0.5);
    }

    /// An audio track with regions at the given (start bar, length in bars), 1-based, each
    /// with a file-less audio marker so they count as audio regions.
    fn audio_regions(spans: &[(f32, f32)]) -> Project {
        let mut p = Project::empty();
        p.tracks.clear();
        let mut t = Track::new("Audio 1", TrackKind::Audio);
        for &(start_bar, len_bars) in spans {
            t.regions.push(Region {
                name: "r".into(),
                start_bar,
                len_bars,
                notes: Vec::new(),
                controls: Vec::new(),
                folder: None,
                generated: None,
                aria: None,
                audio: Some(test_audio()),
                missing: None,
                params: RegionParams::default(),
            });
        }
        p.tracks.push(t);
        p
    }

    fn test_audio() -> AudioRegion {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../prowave-engine/tests/fixtures");
        AudioRegion::whole(
            prowave_engine::AudioFile::open(dir.join("tone.caf")).unwrap(),
            Default::default(),
        )
    }

    #[test]
    fn left_edge_trim_advances_audio_start_frame_and_keeps_media_stationary() {
        let mut p = audio_regions(&[(1.0, 2.0)]);
        p.tempo = 120.0; // 2 beats/sec -> 4 beats = 2.0 sec
        let total_frames = p.tracks[0].regions[0].audio.as_ref().unwrap().file.frames;
        let sr = p.tracks[0].regions[0]
            .audio
            .as_ref()
            .unwrap()
            .file
            .sample_rate;

        // Trim left edge forward by 1 beat (0.5 sec at 120 BPM).
        assert!(p.resize_region_start(0, 0, 1.0));
        let r = &p.tracks[0].regions[0];
        let a = r.audio.as_ref().unwrap();
        assert!((r.params.offset_secs - 0.5).abs() < 1e-6);
        let expected_start = ((0.5 * f64::from(sr)).round() as u64).min(total_frames);
        assert_eq!(a.start_frame, expected_start);
        assert_eq!(a.span().start, expected_start);

        // Extending back to beat 0 restores start_frame and offset_secs to 0.
        assert!(p.resize_region_start(0, 0, 0.0));
        let r = &p.tracks[0].regions[0];
        let a = r.audio.as_ref().unwrap();
        assert!(r.params.offset_secs.abs() < 1e-9);
        assert_eq!(a.start_frame, 0);
    }

    #[test]
    fn overlapping_regions_crossfade_over_the_overlap_when_asked() {
        // Region 0 plays bars 1-3, region 1 bars 3-5: one bar (4 quarter notes) overlaps.
        let mut p = audio_regions(&[(1.0, 3.0), (3.0, 3.0)]);
        assert_eq!(
            p.effective_fades(0, 0),
            (0.0, 0.0),
            "no crossfade unless asked"
        );
        assert_eq!(p.effective_fades(0, 1), (0.0, 0.0));
        p.tracks[0].regions[1].params.crossfade = true;
        assert_eq!(
            p.effective_fades(0, 0),
            (0.0, 4.0),
            "the earlier one fades out"
        );
        assert_eq!(
            p.effective_fades(0, 1),
            (4.0, 0.0),
            "the later one fades in"
        );
        // The engine gets the same.
        let edit = p.clip_edit_of(0, 1);
        assert_eq!((edit.fade_in_beats, edit.fade_out_beats), (4.0, 0.0));
        // A fade the region already had stays when it is longer.
        p.tracks[0].regions[1].params.fade_in = 10.0;
        p.tracks[0].regions[0].params.fade_out = 12.0;
        assert_eq!(p.effective_fades(0, 0).1, 12.0);
        assert_eq!(p.effective_fades(0, 1).0, 10.0);
    }

    #[test]
    fn crossfades_follow_the_signatures() {
        let mut p = audio_regions(&[(1.0, 3.0), (3.0, 3.0)]);
        p.set_signature_from(3, (3, 4));
        p.tracks[0].regions[1].params.crossfade = true;
        // The overlap is bar 3, which is 3 quarter notes now.
        assert_eq!(p.effective_fades(0, 1).0, 3.0);
    }

    #[test]
    fn regions_that_do_not_overlap_or_are_muted_do_not_crossfade() {
        let mut p = audio_regions(&[(1.0, 2.0), (3.0, 2.0)]);
        p.tracks[0].regions[1].params.crossfade = true;
        assert_eq!(p.effective_fades(0, 1), (0.0, 0.0), "they only touch");
        let mut p = audio_regions(&[(1.0, 3.0), (3.0, 3.0)]);
        p.tracks[0].regions[1].params.crossfade = true;
        p.tracks[0].regions[0].params.mute = true;
        assert_eq!(
            p.effective_fades(0, 1),
            (0.0, 0.0),
            "a muted region is not heard"
        );
        // A region wholly inside another one does not cut it short with a fade out.
        let mut p = audio_regions(&[(1.0, 6.0), (3.0, 1.0)]);
        p.tracks[0].regions[1].params.crossfade = true;
        assert_eq!(p.effective_fades(0, 0).1, 0.0);
    }

    /// Instrument tracks 0 and 1, a VCA at 2 and an instrument at 3; 0 and 1 follow the VCA.
    fn with_vca() -> Project {
        let mut p = Project::empty();
        p.tracks.clear();
        for n in 0..2 {
            p.tracks
                .push(Track::new(format!("Inst {n}"), TrackKind::Instrument));
        }
        p.tracks.push(Track::new("VCA 1", TrackKind::Vca));
        p.tracks.push(Track::new("Inst 3", TrackKind::Instrument));
        assert!(p.assign_vca(0, Some(2)));
        assert!(p.assign_vca(1, Some(2)));
        p
    }

    #[test]
    fn a_vca_moves_the_level_of_its_tracks() {
        let mut p = with_vca();
        p.tracks[0].volume_db = -3.0;
        p.tracks[2].volume_db = -6.0;
        assert_eq!(p.track_mix_of(0), (-9.0, false, false), "track + VCA");
        assert_eq!(p.track_mix_of(1), (-6.0, false, false));
        assert_eq!(p.track_mix_of(3), (0.0, false, false), "not assigned");
        assert_eq!(
            p.track_mix_of(2),
            (0.0, false, false),
            "the VCA itself makes no sound"
        );
        assert!(p.vca_of(0).is_some() && p.vca_of(3).is_none());
    }

    #[test]
    fn a_vcas_mute_and_solo_reach_its_tracks() {
        let mut p = with_vca();
        p.tracks[2].mute = true;
        assert!(p.is_muted(0) && p.is_muted(1) && !p.is_muted(3));
        assert!(p.track_mix_of(0).1);
        assert!(
            !p.track_mix_of(2).1,
            "the VCA track is not muted in the engine"
        );
        p.tracks[2].mute = false;
        p.tracks[2].solo = true;
        assert!(p.is_soloed(0) && p.is_soloed(1) && !p.is_soloed(3));
        assert!(p.any_solo(), "the others fall silent");
        assert!(
            !p.track_mix_of(2).2,
            "the VCA itself is not soloed in the engine"
        );
        // A VCA with nobody assigned solos nothing.
        let mut q = Project::empty();
        q.tracks.clear();
        q.tracks.push(Track::new("VCA 1", TrackKind::Vca));
        q.tracks.push(Track::new("Inst", TrackKind::Instrument));
        q.tracks[0].solo = true;
        assert!(!q.any_solo());
    }

    #[test]
    fn only_a_non_vca_track_can_be_assigned_to_a_vca_track() {
        let mut p = with_vca();
        assert!(!p.assign_vca(2, Some(2)), "a VCA cannot follow a VCA");
        assert!(!p.assign_vca(3, Some(1)), "the target must be a VCA");
        assert!(!p.assign_vca(3, Some(9)), "and it must exist");
        assert!(!p.assign_vca(0, Some(2)), "already assigned");
        assert!(p.assign_vca(0, None));
        assert_eq!(p.tracks[0].vca, None);
    }

    #[test]
    fn assignments_follow_the_tracks_when_tracks_come_and_go() {
        let mut p = with_vca();
        // A track is deleted before the VCA: the VCA moves up one place, and so do the links.
        assert!(p.delete_track(0));
        assert_eq!(p.tracks[1].kind, TrackKind::Vca);
        assert_eq!(p.tracks[0].vca, Some(1));
        // A folder is created in front: everything shifts down.
        p.create_track_stack(&[0], false);
        assert_eq!(
            p.tracks[1].vca,
            Some(2),
            "{:?}",
            p.tracks.iter().map(|t| t.vca).collect::<Vec<_>>()
        );
        // Deleting the VCA frees its tracks.
        let vca = p
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Vca)
            .unwrap();
        assert!(p.delete_track(vca));
        assert!(p.tracks.iter().all(|t| t.vca.is_none()));
    }

    #[test]
    fn new_tracks_have_the_defaults_of_their_kind() {
        let inst = Track::new("Inst 1", TrackKind::Instrument);
        assert_eq!((inst.instrument, inst.regions.len()), (Some("Sampler"), 0));
        for kind in [TrackKind::Aux, TrackKind::Folder] {
            let t = Track::new("x", kind);
            assert!(t.instrument.is_none() && !kind.has_regions());
            assert_eq!(
                (t.indent, t.folded, t.volume_db, t.height),
                (0, false, 0.0, 1.0)
            );
        }
        assert!(TrackKind::Audio.has_regions() && TrackKind::Drummer.has_regions());
    }

    #[test]
    fn deleting_tracks_keeps_the_selection_valid_and_never_empties_the_project() {
        let mut p = Project::demo();
        let n = p.tracks.len();
        p.selected_track = n - 1;
        let rev = p.song_rev;
        assert!(p.delete_track(1));
        assert_eq!(p.tracks.len(), n - 1);
        assert_eq!(p.selected_track, n - 2, "the selection follows its track");
        assert_ne!(p.song_rev, rev);
        assert!(!p.delete_track(99));

        // A folder goes, the tracks inside it stay.
        let stacked = p.tracks[0].name.clone();
        p.create_track_stack(&[0], false);
        assert!(p.delete_track(0));
        assert_eq!(
            (p.tracks[0].name.as_str(), p.tracks[0].indent),
            (stacked.as_str(), 0)
        );

        while p.tracks.len() > 1 {
            assert!(p.delete_track(0));
        }
        assert!(!p.delete_track(0), "the last track stays");
        assert_eq!(p.selected_track, 0);
    }

    #[test]
    fn nesting_is_repaired_to_what_the_folders_allow() {
        let mut p = Project::demo();
        let (inst, folder) = (TrackKind::Instrument, TrackKind::Folder);
        let at = |k, indent| {
            let mut t = Track::new("t", k);
            t.indent = indent;
            t
        };
        p.tracks = vec![
            at(inst, 5), // first track: nothing above it
            at(folder, 0),
            at(inst, 9), // right under a folder: at most one level
            at(folder, 1),
            at(inst, 2), // nested folder: two levels is fine
            at(inst, 7), // after a plain track: no deeper than it
        ];
        p.normalize_nesting();
        let got: Vec<u8> = p.tracks.iter().map(|t| t.indent).collect();
        assert_eq!(got, [0, 0, 1, 1, 2, 2]);
    }
    #[test]
    fn added_tracks_are_named_per_kind_selected_and_announced() {
        let mut p = Project::demo();
        let (n, rev) = (p.tracks.len(), p.song_rev);
        let aux = p.add_track(TrackKind::Aux);
        assert_eq!((aux, p.selected_track, p.tracks.len()), (n, n, n + 1));
        assert_eq!(p.tracks[aux].name, "Aux 1");
        assert_eq!(p.tracks[aux].kind, TrackKind::Aux);
        assert!(p.tracks[aux].regions.is_empty());
        assert_ne!(p.song_rev, rev, "the engine is told the track list changed");

        p.add_track(TrackKind::Aux);
        assert_eq!(p.tracks.last().unwrap().name, "Aux 2");
        p.add_track(TrackKind::Instrument);
        assert_eq!(
            p.tracks.last().unwrap().name,
            "Inst 4",
            "the demo has 3 instruments"
        );
    }

    #[test]
    fn channel_names_count_within_their_class() {
        let mut p = Project::demo();
        let a1 = p.add_track(TrackKind::Aux);
        let a2 = p.add_track(TrackKind::Aux);
        let audio = p
            .tracks
            .iter()
            .position(|t| t.kind == TrackKind::Audio)
            .unwrap();
        assert_eq!(p.channel_name(a1), "Aux 1");
        assert_eq!(p.channel_name(a2), "Aux 2");
        assert_eq!(p.channel_name(audio), "Audio 1");
        assert_eq!(p.channel_name(0), "Inst 1");
    }

    /// Tracks "a b c d e": b and c in a folder (a), d outside, e in a nested folder inside d.
    fn stack_fixture() -> Project {
        let mut p = Project::demo();
        let k = |name: &str, kind, indent| {
            let mut t = Track::new(name, kind);
            t.indent = indent;
            t
        };
        let (inst, folder) = (TrackKind::Instrument, TrackKind::Folder);
        p.tracks = vec![
            k("F", folder, 0),
            k("b", inst, 1),
            k("c", inst, 1),
            k("d", inst, 0),
            k("G", folder, 0),
            k("e", inst, 1),
        ];
        p
    }

    #[test]
    fn folders_own_the_deeper_tracks_after_them() {
        let p = stack_fixture();
        assert_eq!(p.folder_end(0), 3);
        assert_eq!(p.folder_end(4), 6);
        assert_eq!(p.folder_end(3), 4, "a plain track is its own range");
    }

    #[test]
    fn folding_hides_exactly_the_tracks_inside() {
        let mut p = stack_fixture();
        let hidden = |p: &Project| {
            (0..p.tracks.len())
                .filter(|i| p.hidden_by_fold(*i))
                .collect::<Vec<_>>()
        };
        assert!(hidden(&p).is_empty());
        p.tracks[0].folded = true;
        assert_eq!(hidden(&p), [1, 2], "the folder itself and the others stay");
        p.tracks[4].folded = true;
        assert_eq!(hidden(&p), [1, 2, 5]);
        // A folded outer folder hides an open inner one's tracks as well.
        let mut p = stack_fixture();
        p.tracks[0].folded = false;
        p.create_track_stack(&[0], false);
        p.tracks[0].folded = true;
        assert_eq!((1..4).filter(|i| p.hidden_by_fold(*i)).count(), 3);
    }

    #[test]
    fn a_track_stack_wraps_the_track_and_can_be_released_again() {
        let mut p = stack_fixture();
        let (rev, names) = (p.song_rev, |p: &Project| {
            p.tracks
                .iter()
                .map(|t| (t.name.clone(), t.indent))
                .collect::<Vec<_>>()
        });
        let before = names(&p);

        // Wrap the plain track "d" (index 3).
        let at = p.create_track_stack(&[3], false);
        assert_eq!(
            (at, p.selected_track, p.tracks[3].kind),
            (Some(3), 3, TrackKind::Folder)
        );
        assert_eq!(p.tracks[3].name, "Folder 3");
        assert_eq!((p.tracks[4].name.as_str(), p.tracks[4].indent), ("d", 1));
        assert_ne!(p.song_rev, rev);

        assert!(p.release_track_stack(3));
        assert_eq!(names(&p), before, "release undoes create");
        assert!(!p.release_track_stack(3), "d is not a folder");

        // Wrapping a folder takes everything inside it one level deeper.
        p.create_track_stack(&[0], false);
        let nested: Vec<u8> = p.tracks[..4].iter().map(|t| t.indent).collect();
        assert_eq!(nested, [0, 1, 2, 2]);
        assert_eq!(p.folder_end(0), 4);
    }

    #[test]
    fn a_folders_mute_and_solo_reach_every_track_inside_it() {
        let mut p = stack_fixture();
        p.set_folder_flags(0, Some(true), None);
        let muted: Vec<bool> = p.tracks.iter().map(|t| t.mute).collect();
        assert_eq!(muted, [true, true, true, false, false, false]);
        p.set_folder_flags(0, None, Some(true));
        assert!(p.tracks[..3].iter().all(|t| t.solo && t.mute));
        assert!(!p.tracks[3].solo, "tracks outside the folder are untouched");
        p.set_folder_flags(0, Some(false), Some(false));
        assert!(p.tracks.iter().all(|t| !t.mute && !t.solo));
    }

    #[test]
    fn an_invalid_denominator_steps_from_quarter_notes() {
        let mut p = Project::demo();
        p.sig = (4, 3);
        assert!(p.step_signature(SigPart::Denominator, 1));
        assert_eq!(p.sig.1, 8);
    }

    #[test]
    fn tempo_changes_hold_until_the_next_one() {
        let mut p = Project::empty();
        p.tempo = 120.0;
        p.add_tempo_change(16.0, 90.0);
        p.add_tempo_change(8.0, 100.0);
        assert_eq!(p.tempo_at(0.0), 120.0);
        assert_eq!(p.tempo_at(8.0), 100.0);
        assert_eq!(p.tempo_at(15.9), 100.0);
        assert_eq!(p.tempo_at(400.0), 90.0);
        // Adding at the same beat replaces; at the start sets the start tempo.
        p.add_tempo_change(8.0, 110.0);
        assert_eq!(p.tempo_changes.len(), 2);
        p.add_tempo_change(0.0, 60.0);
        assert_eq!((p.tempo, p.tempo_changes.len()), (60.0, 2));
        // Dragging the LCD tempo edits the change in effect at the playhead.
        p.set_tempo_at(20.0, 95.0);
        assert_eq!(p.tempo_changes[1].bpm, 95.0);
        p.set_tempo_at(3.0, 70.0);
        assert_eq!(p.tempo, 70.0);
    }

    #[test]
    fn the_engine_tempo_map_follows_the_tempo_track() {
        let mut p = Project::empty();
        p.tempo = 120.0;
        p.add_tempo_change(8.0, 60.0);
        let map = p.tempo_map();
        // 8 beats at 120 = 4 s, then 4 beats at 60 = 4 s.
        assert!((map.seconds_at(8.0) - 4.0).abs() < 1e-9);
        assert!((map.seconds_at(12.0) - 8.0).abs() < 1e-9);
        assert_eq!(map.tempo_at(10.0), 60.0);
    }

    #[test]
    fn an_empty_midi_region_is_editable_and_audio_tracks_refuse_one() {
        let mut p = Project::empty();
        let ri = p.add_empty_region(0, 3.0).expect("a MIDI region");
        let region = &p.tracks[0].regions[ri];
        assert!(region.generated.is_none(), "it is a plain MIDI region");
        assert!(region.notes.is_empty());
        assert_eq!(region.start_bar, 3.0);
        p.tracks[0].kind = TrackKind::Audio;
        assert!(p.add_empty_region(0, 4.0).is_none());
    }

    fn a_drummer_region_makes_notes_and_follows_its_length_and_the_bars_under_it() {
        let mut p = Project::empty();
        let ti = p.add_track(TrackKind::Drummer);
        let ri = p.add_generated_region(ti, true, 3.0).unwrap();
        let r = &p.tracks[ti].regions[ri];
        assert!(r.generated.is_some() && !r.notes.is_empty());
        assert!(r.notes.iter().all(|n| n.start < 16.0), "four bars of 4/4");
        assert_eq!((r.start_bar, r.len_bars), (3.0, 4.0));
        let rev = p.song_rev;
        assert!(!p.refresh_generated(), "nothing has changed");
        assert_eq!(p.song_rev, rev);

        // Lengthened to eight bars: more notes, and the engine is told.
        let four = p.tracks[ti].regions[ri].notes.len();
        p.tracks[ti].regions[ri].len_bars = 8.0;
        assert!(p.refresh_generated());
        assert!(p.song_rev > rev);
        let notes = &p.tracks[ti].regions[ri].notes;
        assert!(notes.len() > four && notes.iter().all(|n| n.start < 32.0));
        // Moved: the bars under it are the same, so the notes are left alone.
        p.tracks[ti].regions[ri].start_bar = 10.0;
        assert!(!p.refresh_generated());
        // A signature change under it makes the bars shorter: 3/4 from bar 12.
        p.set_signature_from(12, (3, 4));
        let lens: Vec<f64> = p
            .region_bars(&p.tracks[ti].regions[ri])
            .iter()
            .map(|b| b.beats)
            .collect();
        assert_eq!(lens, [4.0, 4.0, 3.0, 3.0, 3.0, 3.0, 3.0, 3.0]);
        assert!(p.refresh_generated());
        let notes = &p.tracks[ti].regions[ri].notes;
        assert!(notes.iter().all(|n| n.start < 26.0), "26 beats long now");
        // A region cut short in the middle of a bar ends with a short bar.
        p.tracks[ti].regions[ri].len_bars = 2.5;
        let region = &p.tracks[ti].regions[ri];
        let total: f64 = p.region_bars(region).iter().map(|b| b.beats).sum();
        assert!((total - p.region_len_beats(region)).abs() < 1e-9);
        // Made an ordinary region, it keeps its notes and is left alone from then on.
        p.refresh_generated();
        let kept = p.tracks[ti].regions[ri].notes.clone();
        p.convert_to_midi_region(ti, ri);
        assert!(p.tracks[ti].regions[ri].generated.is_none());
        p.tracks[ti].regions[ri].len_bars = 6.0;
        assert!(!p.refresh_generated());
        assert_eq!(p.tracks[ti].regions[ri].notes, kept);
    }

    #[test]
    fn a_pattern_region_starts_with_the_rows_of_its_instrument() {
        let mut p = Project::empty();
        let drums = p.add_track(TrackKind::Drummer);
        let r = p.add_generated_region(drums, false, 1.0).unwrap();
        let notes = &p.tracks[drums].regions[r].notes;
        assert!(notes.iter().any(|n| n.pitch == 36) && notes.iter().any(|n| n.pitch == 38));
        let synth = p.add_track(TrackKind::Instrument);
        let r = p.add_generated_region(synth, false, 1.0).unwrap();
        assert!(
            p.tracks[synth].regions[r].notes.is_empty(),
            "an empty grid to draw in"
        );
        // Audio, Aux and VCA tracks hold no such regions.
        for kind in [
            TrackKind::Audio,
            TrackKind::Aux,
            TrackKind::Vca,
            TrackKind::Folder,
        ] {
            let t = p.add_track(kind);
            assert!(p.add_generated_region(t, true, 1.0).is_none(), "{kind:?}");
        }
    }

    #[test]
    fn the_pencil_draws_an_empty_midi_region_on_a_midi_track_only() {
        let mut p = Project::empty();
        let synth = p.add_track(TrackKind::Instrument);
        let rev = p.song_rev;
        let r = p
            .add_midi_region(synth, 3.0, 2.0)
            .expect("a MIDI track takes a region");
        let region = &p.tracks[synth].regions[r];
        assert!(region.notes.is_empty() && region.generated.is_none() && region.audio.is_none());
        assert_eq!((region.start_bar, region.len_bars), (3.0, 2.0));
        assert_eq!(region.name, p.tracks[synth].name);
        assert_ne!(p.song_rev, rev, "the engine is told about the new region");

        // Audio and bus tracks take no MIDI region, and an empty region is no region.
        let audio = p.add_track(TrackKind::Audio);
        assert!(p.add_midi_region(audio, 1.0, 1.0).is_none());
        let aux = p.add_track(TrackKind::Aux);
        assert!(p.add_midi_region(aux, 1.0, 1.0).is_none());
        assert!(p.add_midi_region(synth, 1.0, 0.0).is_none());
    }

    #[test]
    fn a_tempo_curve_moves_in_a_straight_line_to_the_next_change() {
        let mut p = Project::empty();
        p.tempo = 100.0;
        p.add_tempo_change(16.0, 140.0);
        p.add_tempo_change(32.0, 80.0);
        p.set_tempo_ramp(0, true);
        assert_eq!(p.tempo_at(0.0), 100.0);
        assert_eq!(p.tempo_at(8.0), 120.0);
        assert_eq!(p.tempo_at(15.99).round(), 140.0);
        assert_eq!(p.tempo_at(16.0), 140.0, "the second segment holds");
        assert_eq!(p.tempo_at(40.0), 80.0);
        // The engine integrates the same curve: 16 beats from 100 to 140 BPM.
        let map = p.tempo_map();
        let secs = 60.0 * 16.0 / 40.0 * (140.0f64 / 100.0).ln();
        assert!((map.seconds_at(16.0) - secs).abs() < 1e-9);
        assert!((map.tempo_at(8.0) - 120.0).abs() < 1e-4);
        // The last change has nothing to ramp to.
        let last = p.tempo_changes.len();
        p.set_tempo_ramp(last, true);
        assert!(!p.tempo_changes[last - 1].ramp);
        // Dragging the tempo on a curve moves the curve's start by as much as the display.
        p.set_tempo_at(8.0, 130.0);
        assert_eq!(p.tempo, 110.0);
        assert_eq!(p.tempo_at(8.0), 125.0);
    }

    #[test]
    fn the_smpte_display_follows_the_tempo_map_rate_and_start() {
        use prowave_engine::SmpteRate;
        let mut p = Project::empty();
        p.tempo = 120.0;
        p.position_beats = 0.0;
        assert_eq!(p.timecode(), "01:00:00:00.00", "the default start");
        p.position_beats = 2.0;
        assert_eq!(p.timecode(), "01:00:01:00.00");
        // A slower tempo after beat 4 stretches the seconds: 4 beats at 120 = 2 s, then 2
        // beats at 60 = 2 s.
        p.add_tempo_change(4.0, 60.0);
        p.position_beats = 6.0;
        assert_eq!(p.timecode(), "01:00:04:00.00");
        // A half frame (40 ms at 25 fps is a frame; 20 ms is half of one = subframe 40).
        p.position_beats = 0.04;
        assert_eq!(p.timecode(), "01:00:00:00.40");
        // Another start and rate.
        p.smpte_start = [0, 0, 0, 0];
        p.smpte_rate = SmpteRate::Fps30;
        p.position_beats = 2.0;
        assert_eq!(p.timecode(), "00:00:01:00.00");
        p.smpte_rate = SmpteRate::Fps29_97Drop;
        p.smpte_start = [0, 1, 0, 2];
        assert_eq!(p.smpte_offset_frames(), 1800);
        p.position_beats = 0.0;
        assert_eq!(p.timecode(), "00:01:00;02.00", "drop frame has a semicolon");
        // A tempo curve: 100 -> 200 BPM over 16 beats takes 60 * 16 / 100 * ln 2 seconds.
        let mut c = Project::empty();
        c.smpte_start = [0, 0, 0, 0];
        c.smpte_rate = SmpteRate::Fps24;
        c.tempo = 100.0;
        c.add_tempo_change(16.0, 200.0);
        c.set_tempo_ramp(0, true);
        c.position_beats = 16.0;
        let secs = 60.0 * 16.0 / 100.0 * 2f64.ln();
        let frames = (secs * 24.0).floor() as u32;
        let expect = format!("00:00:{:02}:{:02}", frames / 24, frames % 24);
        assert!(
            c.timecode().starts_with(&expect),
            "{} vs {expect}",
            c.timecode()
        );
    }

    #[test]
    fn a_tempo_change_inside_a_curve_keeps_the_curve_going() {
        let mut p = Project::empty();
        p.tempo = 60.0;
        p.add_tempo_change(32.0, 120.0);
        p.set_tempo_ramp(0, true);
        let i = p.add_tempo_change(16.0, 90.0);
        assert!(p.tempo_ramp && p.tempo_changes[i].ramp);
        assert_eq!(p.tempo_at(8.0), 75.0);
        assert_eq!(p.tempo_at(24.0), 105.0);
        // Deleting the end of the curve leaves a point with nothing to ramp to.
        p.tempo_changes.pop();
        p.tidy_tempo();
        assert!(!p.tempo_changes[0].ramp);
        assert_eq!(p.tempo_at(100.0), 90.0);
        p.tempo_changes.clear();
        p.tidy_tempo();
        assert!(!p.tempo_ramp);
    }

    #[test]
    fn markers_are_named_kept_in_order_and_navigable() {
        let mut p = Project::empty();
        assert_eq!(p.add_marker(16.0), 0);
        assert_eq!(p.add_marker(4.0), 0, "sorted by position");
        assert_eq!(p.add_marker(16.0), 1, "one marker per position");
        let names: Vec<&str> = p.markers.iter().map(|m| m.name.as_str()).collect();
        assert_eq!(names, ["Marker 2", "Marker 1"]);
        assert_ne!(p.markers[0].color, p.markers[1].color);
        assert_eq!(p.marker_at(2.0), None);
        assert_eq!(p.marker_at(4.0), Some(0));
        assert_eq!(p.marker_at(30.0), Some(1));
        assert_eq!(p.next_marker(4.0), Some(16.0));
        assert_eq!(p.next_marker(16.0), None);
        assert_eq!(p.previous_marker(16.0), Some(4.0));
        assert_eq!(p.previous_marker(4.0), None);
        // A deleted name is reused.
        p.markers.remove(1);
        p.add_marker(32.0);
        assert_eq!(p.markers[1].name, "Marker 1");
    }

    #[test]
    fn tidy_markers_sorts_and_drops_bad_or_doubled_ones() {
        let mut p = Project::empty();
        for b in [8.0, -1.0, f64::NAN, 2.0, 8.0] {
            p.markers.push(Marker {
                beat: b,
                name: format!("{b}"),
                color: MARKER_COLORS[0],
            });
        }
        p.tidy_markers();
        let beats: Vec<f64> = p.markers.iter().map(|m| m.beat).collect();
        assert_eq!(beats, [2.0, 8.0]);
    }

    #[test]
    fn normalize_brings_the_peak_to_full_scale() {
        let g = RegionParams::normalize_gain(0.5).unwrap();
        assert!((g - 6.0206).abs() < 1e-3, "half scale needs +6 dB, got {g}");
        assert_eq!(RegionParams::normalize_gain(1.0), Some(0.0));
        assert_eq!(RegionParams::normalize_gain(0.0), None, "silence");
        assert_eq!(RegionParams::normalize_gain(f32::NAN), None);
        assert_eq!(
            RegionParams::normalize_gain(1e-5),
            Some(MAX_REGION_GAIN),
            "never past +24 dB"
        );
        let edit = RegionParams {
            gain_db: -2.0,
            fade_in: 1.5,
            reverse: true,
            ..RegionParams::default()
        }
        .clip_edit();
        assert_eq!(
            (edit.gain_db, edit.fade_in_beats, edit.reverse),
            (-2.0, 1.5, true)
        );
    }

    #[test]
    fn a_frame_in_which_nothing_changed_does_not_look_at_the_bars_again() {
        let mut p = Project::empty();
        let ti = p.add_track(TrackKind::Drummer);
        let ri = p.add_generated_region(ti, true, 1.0).unwrap();
        assert!(!p.refresh_generated());
        let g = p.tracks[ti].regions[ri].generated.as_ref().unwrap();
        let r = &p.tracks[ti].regions[ri];
        assert_eq!(
            g.seen,
            (r.start_bar.to_bits(), r.len_bars.to_bits(), p.song_rev)
        );
        // Break the stored key on purpose: while the fingerprint matches, it is not looked at...
        p.tracks[ti].regions[ri]
            .generated
            .as_mut()
            .unwrap()
            .made_for ^= 1;
        assert!(!p.refresh_generated(), "same bars, same song: no look");
        // ...and a change of the region or the song brings the comparison (and the new notes).
        p.tracks[ti].regions[ri].len_bars = 6.0;
        assert!(p.refresh_generated());
        p.tracks[ti].regions[ri]
            .generated
            .as_mut()
            .unwrap()
            .made_for ^= 1;
        p.song_rev += 1;
        assert!(p.refresh_generated());
    }
}

#[cfg(test)]
mod stack_tests {
    use super::*;
    use crate::tracks_area::TracksView;

    /// Four instrument tracks named a, b, c, d.
    fn four() -> Project {
        let mut p = Project::empty();
        p.tracks = ["a", "b", "c", "d"]
            .iter()
            .map(|n| Track::new(*n, TrackKind::Instrument))
            .collect();
        p
    }

    fn names(p: &Project) -> Vec<(String, u8)> {
        p.tracks
            .iter()
            .map(|t| (t.name.clone(), t.indent))
            .collect()
    }

    #[test]
    fn a_folder_stack_gathers_the_picked_tracks_under_a_parent() {
        let mut p = four();
        assert_eq!(p.create_track_stack(&[0, 2], false), Some(0));
        assert_eq!(
            names(&p),
            [
                ("Folder 1".to_string(), 0),
                ("a".to_string(), 1),
                ("c".to_string(), 1),
                ("b".to_string(), 0),
                ("d".to_string(), 0),
            ],
            "the picked tracks move in under the parent, the others keep their order"
        );
        assert_eq!(p.tracks[0].kind, TrackKind::Folder);
        assert!(!p.tracks[0].summing_stack && p.tracks[0].aux_bus == 0);
        assert_eq!((p.selected_track, p.tracks[0].color), (0, STACK_COLOR));
        assert_eq!(p.folder_end(0), 3);
    }

    #[test]
    fn a_folder_stack_needs_a_track_and_numbers_its_parents() {
        let mut p = four();
        assert_eq!(p.create_track_stack(&[], false), None);
        assert_eq!(p.create_track_stack(&[9], true), None, "no such track");
        assert_eq!(p.tracks.len(), 4, "nothing changed");
        p.create_track_stack(&[1], false);
        p.create_track_stack(&[3], false);
        assert_eq!(
            p.tracks[3].name, "Folder 2",
            "after the first stack, c is at 3"
        );
    }

    #[test]
    fn picking_a_track_inside_another_pick_moves_it_with_that_one() {
        let mut p = four();
        p.create_track_stack(&[0, 2], false);
        // The stack and its child are both picked: one block, so the stack goes under a new parent.
        let at = p.create_track_stack(&[0, 1], false);
        assert_eq!(at, Some(0));
        assert_eq!(p.tracks[1].kind, TrackKind::Folder);
        assert_eq!(p.tracks[1].indent, 1, "the old stack is one level deeper");
        assert_eq!(
            p.tracks
                .iter()
                .filter(|t| t.name == "a")
                .map(|t| t.indent)
                .collect::<Vec<_>>(),
            [2]
        );
    }

    #[test]
    fn folding_a_folder_stack_hides_its_children_only() {
        let mut p = four();
        p.create_track_stack(&[0, 2], false);
        let hidden = |p: &Project| {
            (0..p.tracks.len())
                .filter(|&i| p.hidden_by_fold(i))
                .collect::<Vec<_>>()
        };
        assert!(hidden(&p).is_empty());
        p.tracks[0].folded = true;
        assert_eq!(
            hidden(&p),
            [1, 2],
            "a and c are hidden; the parent and b, d stay"
        );
    }

    #[test]
    fn the_level_of_a_folder_stack_scales_its_children_only() {
        let mut p = four();
        p.create_track_stack(&[0, 2], false);
        p.tracks[0].volume_db = -6.0;
        assert_eq!(p.track_mix_of(1).0, -6.0, "a is inside the folder");
        assert_eq!(p.track_mix_of(2).0, -6.0, "c is inside the folder");
        assert_eq!(p.track_mix_of(3).0, 0.0, "b is outside it");
        p.tracks[1].volume_db = -3.0;
        assert_eq!(
            p.track_mix_of(1).0,
            -9.0,
            "the track's own fader adds to the folder's"
        );
    }

    #[test]
    fn a_summing_stack_is_an_aux_strip_that_its_children_send_to() {
        let mut p = four();
        let at = p.create_track_stack(&[1, 2], true).expect("a bus is free");
        assert_eq!(at, 1);
        let parent = &p.tracks[1];
        assert_eq!(
            (parent.kind, parent.name.as_str()),
            (TrackKind::Aux, "Sub 1")
        );
        assert!(parent.summing_stack && parent.is_stack_parent());
        let bus = prowave_engine::MAX_BUSES as u16;
        assert_eq!(parent.aux_bus, bus, "the highest free bus");
        assert_eq!(p.aux_bus_of(1), bus, "the Aux strip listens to it");
        assert_eq!((p.tracks[2].indent, p.tracks[3].indent), (1, 1));
        assert_eq!((p.tracks[2].output, p.tracks[3].output), (bus, bus));
        assert_eq!(
            p.tracks[0].output, 0,
            "a track outside the stack keeps Stereo Out"
        );
        assert_eq!(p.tracks[4].output, 0);
    }

    #[test]
    fn the_summing_bus_skips_buses_in_use() {
        let mut p = four();
        let top = prowave_engine::MAX_BUSES as u16;
        assert_eq!(p.free_bus(), Some(top));
        // A send to the top bus takes it.
        p.tracks[3].sends.push(SendSlot {
            bus: Some(top),
            level: 0.5,
            pre: false,
        });
        assert_eq!(p.free_bus(), Some(top - 1));
        // An output to the next one takes that too.
        p.tracks[0].output = top - 1;
        assert_eq!(p.free_bus(), Some(top - 2));
        // An Aux strip that listens to a bus takes it.
        let aux = p.add_track(TrackKind::Aux);
        p.tracks[aux].aux_bus = top - 2;
        assert_eq!(p.free_bus(), Some(top - 3));
    }

    #[test]
    fn releasing_a_summing_stack_sends_its_children_back_to_stereo_out() {
        let mut p = four();
        let before = names(&p);
        p.create_track_stack(&[1, 2], true);
        assert!(p.release_track_stack(1));
        assert_eq!(names(&p), before, "release undoes the grouping");
        assert_eq!(p.tracks[1].output, 0);
        assert_eq!(p.tracks[2].output, 0, "the children are back on Stereo Out");
        assert!(p.tracks.iter().all(|t| !t.summing_stack));
    }

    #[test]
    fn deleting_a_summing_parent_deletes_only_the_parent() {
        let mut p = four();
        p.create_track_stack(&[1, 2], true);
        assert!(p.delete_track(1));
        assert_eq!(
            names(&p),
            [
                ("a".to_string(), 0),
                ("b".to_string(), 0),
                ("c".to_string(), 0),
                ("d".to_string(), 0)
            ]
        );
        assert!(
            p.tracks.iter().all(|t| t.output == 0),
            "the children play to Stereo Out"
        );
    }

    #[test]
    fn a_folder_stack_wrapping_the_selection_keeps_its_children_playing_the_same() {
        let mut p = four();
        p.create_track_stack(&[0], false);
        // Wrapping the stack and what it holds: the old stack goes one level deeper.
        p.create_track_stack(&[0, 1, 2], false);
        assert_eq!(p.tracks[0].indent, 0);
        assert_eq!(p.tracks[1].indent, 1);
        assert_eq!(
            p.tracks[2].indent, 2,
            "the track under the old stack is two levels down"
        );
    }

    #[test]
    fn track_selection_by_click_shift_and_command() {
        let mut p = four();
        let mut v = TracksView::default();
        v.click_track(&mut p, 1, false, false);
        assert_eq!((p.selected_track, v.selected_tracks(&p)), (1, vec![1]));
        v.click_track(&mut p, 3, true, false);
        assert_eq!(
            v.selected_tracks(&p),
            vec![1, 2, 3],
            "Shift selects the range"
        );
        v.click_track(&mut p, 2, false, true);
        assert_eq!(v.selected_tracks(&p), vec![1, 3], "Command takes one out");
        v.click_track(&mut p, 0, false, true);
        assert_eq!(v.selected_tracks(&p), vec![0, 1, 3], "Command adds one");
        v.click_track(&mut p, 0, false, false);
        assert_eq!(
            v.selected_tracks(&p),
            vec![0],
            "a plain click selects one track"
        );
    }

    #[test]
    fn a_stack_is_made_from_the_selected_tracks_in_order() {
        let mut p = four();
        let mut v = TracksView::default();
        v.click_track(&mut p, 0, false, false);
        v.click_track(&mut p, 3, false, true);
        let picked = v.selected_tracks(&p);
        assert_eq!(picked, [0, 3]);
        p.create_track_stack(&picked, false);
        assert_eq!(
            names(&p)
                .iter()
                .map(|(n, _)| n.as_str())
                .collect::<Vec<_>>(),
            ["Folder 1", "a", "d", "b", "c"]
        );
    }
}
