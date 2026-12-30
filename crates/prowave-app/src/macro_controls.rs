//! Macro Controls bottom panel and floating window (`B` shortcut).
//! Features a 30px top menu bar (`Track`/`Master`, `Compare`, `Controls`/`EQ`, `Tuner`/`Arpeggiator`),
//! a parameter mapping drawer, a full-width draggable 8-band Channel EQ view, and a modern
//! patch faceplate with grouped section cards and vector DAW rotary knobs.
use crate::daw_knob::{self, DawKnobConfig, DawKnobStyle};
use crate::i18n::tr;
use crate::model::{AutoTarget, Insert, Project, SendSlot, Track, TrackKind};
use crate::widgets::{TEXT, TEXT_DIM};
use crate::UiState;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke,
    StrokeKind, Ui,
};
use prowave_engine::{eq_idx, FxKind};

const BAR_BG: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1e);
const BAR_BORDER: Color32 = Color32::from_rgb(0x2c, 0x2c, 0x2e);
const PILL_INACTIVE: Color32 = Color32::from_rgb(0x28, 0x28, 0x2b);
fn card_border() -> Color32 {
    Color32::from_rgba_unmultiplied(255, 255, 255, 45)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PatchKind {
    Synth,
    Keys,
    Drums,
    AudioOrMaster,
    Studio(prowave_engine::studio_instrument::Kind),
    Guitar,
}

#[derive(Clone, Copy)]
struct MacroSpec {
    label: &'static str,
    target_desc: &'static str,
    help_id: &'static str,
    style: DawKnobStyle,
    min: f32,
    max: f32,
    default: f32,
    log: bool,
    unit: &'static str,
    kind: MacroParamKind,
}

#[derive(Clone, Copy)]
enum MacroParamKind {
    Studio(prowave_engine::studio_instrument::Kind, u32),
    Guitar(usize),
    EqLpfFreq,
    EqLpfQ,
    EqLowGain,
    EqMidGain,
    EqHighGain,
    EqAirGain,
    CompAttack,
    CompRelease,
    CompThreshold,
    Drive,
    DelayWet,
    ReverbWet,
    Send1,
    OutputDb,
}

#[derive(Clone, PartialEq)]
struct MacroSnapshot {
    inserts: Vec<Insert>,
    sends: Vec<SendSlot>,
    studio: Option<(String, std::collections::BTreeMap<u32, f32>)>,
    volume_db: f32,
    master_vol: f32,
}

#[derive(Clone)]
pub struct MacroControlsView {
    pub master_mode: bool,
    pub target_bus: Option<u16>,
    pub eq_tab: bool,
    pub show_mapping: bool,
    pub show_utility: bool,
    pub arp_rate: usize,
    pub arp_pattern: usize,
    pub arp_octaves: u8,
    pub compare_active: bool,
    snapshot_track: Option<(bool, usize)>,
    snapshot: Option<MacroSnapshot>,
    master_midi_cc: [Option<u8>; 8],
    /// Track identity (or master), then knob.
    learning: Option<(Option<u64>, usize)>,
}

impl Default for MacroControlsView {
    fn default() -> Self {
        Self {
            master_mode: false,
            target_bus: None,
            eq_tab: false,
            show_mapping: false,
            show_utility: false,
            arp_rate: 2,
            arp_pattern: 0,
            arp_octaves: 1,
            compare_active: false,
            snapshot_track: None,
            snapshot: None,
            master_midi_cc: [None; 8],
            learning: None,
        }
    }
}

fn detect_patch_kind(p: &Project, ti: usize, master: bool) -> PatchKind {
    use prowave_engine::studio_instrument::Kind;
    if master {
        return PatchKind::AudioOrMaster;
    }
    let Some(t) = p.tracks.get(ti) else {
        return PatchKind::AudioOrMaster;
    };
    if let Some(kind @ (Kind::Alchemist | Kind::Sculptor | Kind::RetroPoly)) =
        crate::studio_ui::kind(t)
    {
        return PatchKind::Studio(kind);
    }
    if find_insert(&t.inserts, FxKind::GuitarBoard).is_some() {
        return PatchKind::Guitar;
    }
    if t.kind == TrackKind::Audio || t.kind == TrackKind::Aux || t.kind == TrackKind::Vca {
        return PatchKind::AudioOrMaster;
    }
    if t.drums.is_some() {
        return PatchKind::Drums;
    }
    let cat = t.category.unwrap_or("").to_ascii_lowercase();
    let name = t.name.to_ascii_lowercase();
    let inst = t.instrument.unwrap_or("").to_ascii_lowercase();
    let combined = format!("{cat} {name} {inst}");
    if combined.contains("drum") || combined.contains("perc") || combined.contains("kit") {
        PatchKind::Drums
    } else if combined.contains("piano")
        || combined.contains("key")
        || combined.contains("organ")
        || combined.contains("string")
        || combined.contains("mallet")
        || t.epiano.is_some()
    {
        PatchKind::Keys
    } else {
        PatchKind::Synth
    }
}

fn studio_macros(kind: prowave_engine::studio_instrument::Kind) -> [MacroSpec; 8] {
    use prowave_engine::studio_instrument::{Kind, Unit};
    let (ids, labels) = match kind {
        Kind::Alchemist => (
            [85, 86, 19, 23, 13, 14, 15, 16],
            [
                tr("Cutoff"),
                tr("Resonance"),
                tr("Volume"),
                tr("Pan"),
                tr("Attack"),
                tr("Decay"),
                tr("Sustain"),
                tr("Release"),
            ],
        ),
        Kind::Sculptor => (
            [10, 9, 11, 12, 203, 204, 37, 38],
            [
                tr("Stiffness"),
                tr("Inner Loss"),
                tr("Damping"),
                tr("Tension"),
                tr("Strength"),
                tr("Timbre"),
                tr("Cutoff"),
                tr("Resonance"),
            ],
        ),
        Kind::PhysicalPiano => (
            [2, 9, 10, 11, 12, 13, 14, 15],
            [
                tr("Volume"),
                tr("Pedal Noise"),
                tr("Key Noise"),
                tr("Damper Release"),
                tr("Sympathetic Resonance"),
                tr("Felt / Hammer"),
                tr("Strike Point"),
                tr("Inharmonicity"),
            ],
        ),
        _ => (
            [36, 37, 26, 33, 61, 62, 63, 64],
            [
                tr("Cutoff"),
                tr("Resonance"),
                tr("Mix"),
                tr("Detune"),
                tr("Attack"),
                tr("Decay"),
                tr("Sustain"),
                tr("Release"),
            ],
        ),
    };
    std::array::from_fn(|i| {
        let id = ids[i];
        let param = kind.parameter(id);
        let unit = match param.map(|p| p.unit) {
            Some(Unit::Hz) => "Hz",
            Some(Unit::Ms) => "ms",
            Some(Unit::Seconds) => "s",
            Some(Unit::Db) => "dB",
            Some(Unit::Percent) => "%",
            Some(Unit::Seconds) => "s",
            _ => "",
        };
        MacroSpec {
            label: labels[i],
            target_desc: crate::studio_ui::name(kind),
            help_id: "",
            style: DawKnobStyle::Continuous,
            min: param.map_or(0.0, |p| p.min),
            max: param.map_or(1.0, |p| p.max),
            default: param.map_or(0.0, |p| p.default),
            log: param.is_some_and(|p| p.unit == Unit::Hz && p.min > 0.0 && p.max > 30.0),
            unit,
            kind: MacroParamKind::Studio(kind, id),
        }
    })
}

fn guitar_macros() -> [MacroSpec; 8] {
    use prowave_engine::guitar_board::{CONFIG, PEDALS, STRIDE};
    std::array::from_fn(|i| {
        let (index, title) = match i {
            6 => (0, tr("Routing")),
            7 => (2, tr("Mix")),
            n => (CONFIG + n * STRIDE, tr(PEDALS[n])),
        };
        let p = &FxKind::GuitarBoard.params()[index];
        MacroSpec {
            label: title,
            target_desc: tr("Guitar Board"),
            help_id: "",
            style: if i == 6 {
                DawKnobStyle::Stepped { steps: 3 }
            } else {
                DawKnobStyle::Continuous
            },
            min: p.min,
            max: p.max,
            default: p.default,
            log: false,
            unit: p.unit,
            kind: MacroParamKind::Guitar(index),
        }
    })
}

fn patch_layout(kind: PatchKind) -> (&'static str, &'static str, [MacroSpec; 8]) {
    match kind {
        PatchKind::Studio(kind) => (tr("Tone"), tr("Performance"), studio_macros(kind)),
        PatchKind::Guitar => (tr("Guitar Board"), tr("Routing"), guitar_macros()),
        PatchKind::Synth => (
            "TONE & FILTER",
            "ENVELOPE & SPACE",
            [
                MacroSpec {
                    label: "FILTER CUTOFF",
                    target_desc: "Channel EQ LPF Freq",
                    help_id: "sc_cutoff",
                    style: DawKnobStyle::Continuous,
                    min: 120.0,
                    max: 20000.0,
                    default: 20000.0,
                    log: true,
                    unit: "Hz",
                    kind: MacroParamKind::EqLpfFreq,
                },
                MacroSpec {
                    label: "RESONANCE",
                    target_desc: "Channel EQ LPF Q",
                    help_id: "sc_res",
                    style: DawKnobStyle::Continuous,
                    min: 0.1,
                    max: 10.0,
                    default: 0.71,
                    log: true,
                    unit: "",
                    kind: MacroParamKind::EqLpfQ,
                },
                MacroSpec {
                    label: "DRIVE",
                    target_desc: "Overdrive Gain",
                    help_id: "sc_drive",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 24.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::Drive,
                },
                MacroSpec {
                    label: "SUB / TONE",
                    target_desc: "Low Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqLowGain,
                },
                MacroSpec {
                    label: "ATTACK",
                    target_desc: "Compressor Attack",
                    help_id: "sc_attack",
                    style: DawKnobStyle::Continuous,
                    min: 0.1,
                    max: 100.0,
                    default: 10.0,
                    log: true,
                    unit: "ms",
                    kind: MacroParamKind::CompAttack,
                },
                MacroSpec {
                    label: "RELEASE",
                    target_desc: "Compressor Release",
                    help_id: "sc_release",
                    style: DawKnobStyle::Continuous,
                    min: 10.0,
                    max: 1000.0,
                    default: 120.0,
                    log: true,
                    unit: "ms",
                    kind: MacroParamKind::CompRelease,
                },
                MacroSpec {
                    label: "REVERB / SEND",
                    target_desc: "Bus 1 Send Level",
                    help_id: "sc_send1",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 100.0,
                    default: 0.0,
                    log: false,
                    unit: "%",
                    kind: MacroParamKind::Send1,
                },
                MacroSpec {
                    label: "OUTPUT",
                    target_desc: "Channel Strip Volume",
                    help_id: "sc_output",
                    style: DawKnobStyle::Continuous,
                    min: -60.0,
                    max: 6.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::OutputDb,
                },
            ],
        ),
        PatchKind::Keys => (
            "TONE & BODY",
            "SPACE & OUTPUT",
            [
                MacroSpec {
                    label: "BRIGHTNESS",
                    target_desc: "High Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqHighGain,
                },
                MacroSpec {
                    label: "BODY",
                    target_desc: "Low Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqLowGain,
                },
                MacroSpec {
                    label: "DYNAMICS",
                    target_desc: "Compressor Threshold",
                    help_id: "fx_comp",
                    style: DawKnobStyle::Continuous,
                    min: -48.0,
                    max: 0.0,
                    default: -18.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::CompThreshold,
                },
                MacroSpec {
                    label: "AIR",
                    target_desc: "Upper-Mid Air Band",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqAirGain,
                },
                MacroSpec {
                    label: "ATTACK",
                    target_desc: "Compressor Attack",
                    help_id: "sc_attack",
                    style: DawKnobStyle::Continuous,
                    min: 0.1,
                    max: 100.0,
                    default: 10.0,
                    log: true,
                    unit: "ms",
                    kind: MacroParamKind::CompAttack,
                },
                MacroSpec {
                    label: "RELEASE",
                    target_desc: "Compressor Release",
                    help_id: "sc_release",
                    style: DawKnobStyle::Continuous,
                    min: 10.0,
                    max: 1000.0,
                    default: 120.0,
                    log: true,
                    unit: "ms",
                    kind: MacroParamKind::CompRelease,
                },
                MacroSpec {
                    label: "AMBIENCE",
                    target_desc: "Bus 1 Send Level",
                    help_id: "sc_send1",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 100.0,
                    default: 0.0,
                    log: false,
                    unit: "%",
                    kind: MacroParamKind::Send1,
                },
                MacroSpec {
                    label: "OUTPUT",
                    target_desc: "Channel Strip Volume",
                    help_id: "sc_output",
                    style: DawKnobStyle::Continuous,
                    min: -60.0,
                    max: 6.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::OutputDb,
                },
            ],
        ),
        PatchKind::Drums => (
            "PUNCH & TONE",
            "ROOM & OUTPUT",
            [
                MacroSpec {
                    label: "PUNCH",
                    target_desc: "Compressor Threshold",
                    help_id: "fx_comp",
                    style: DawKnobStyle::Continuous,
                    min: -48.0,
                    max: 0.0,
                    default: -18.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::CompThreshold,
                },
                MacroSpec {
                    label: "LOW",
                    target_desc: "Low Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqLowGain,
                },
                MacroSpec {
                    label: "HIGH",
                    target_desc: "High Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqHighGain,
                },
                MacroSpec {
                    label: "DRIVE",
                    target_desc: "Overdrive Gain",
                    help_id: "sc_drive",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 24.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::Drive,
                },
                MacroSpec {
                    label: "ATTACK",
                    target_desc: "Compressor Attack",
                    help_id: "sc_attack",
                    style: DawKnobStyle::Continuous,
                    min: 0.1,
                    max: 100.0,
                    default: 10.0,
                    log: true,
                    unit: "ms",
                    kind: MacroParamKind::CompAttack,
                },
                MacroSpec {
                    label: "DECAY",
                    target_desc: "Compressor Release",
                    help_id: "sc_release",
                    style: DawKnobStyle::Continuous,
                    min: 10.0,
                    max: 1000.0,
                    default: 120.0,
                    log: true,
                    unit: "ms",
                    kind: MacroParamKind::CompRelease,
                },
                MacroSpec {
                    label: "ROOM SEND",
                    target_desc: "Bus 1 Send Level",
                    help_id: "sc_send1",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 100.0,
                    default: 0.0,
                    log: false,
                    unit: "%",
                    kind: MacroParamKind::Send1,
                },
                MacroSpec {
                    label: "OUTPUT",
                    target_desc: "Channel Strip Volume",
                    help_id: "sc_output",
                    style: DawKnobStyle::Continuous,
                    min: -60.0,
                    max: 6.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::OutputDb,
                },
            ],
        ),
        PatchKind::AudioOrMaster => (
            "EQ & DYNAMICS",
            "SPACE & OUTPUT",
            [
                MacroSpec {
                    label: "LOW",
                    target_desc: "Low Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqLowGain,
                },
                MacroSpec {
                    label: "MID",
                    target_desc: "Mid Bell Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqMidGain,
                },
                MacroSpec {
                    label: "HIGH",
                    target_desc: "High Shelf Gain",
                    help_id: "sc_tone",
                    style: DawKnobStyle::Continuous,
                    min: -12.0,
                    max: 12.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::EqHighGain,
                },
                MacroSpec {
                    label: "COMPRESS",
                    target_desc: "Compressor Threshold",
                    help_id: "fx_comp",
                    style: DawKnobStyle::Continuous,
                    min: -48.0,
                    max: 0.0,
                    default: -18.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::CompThreshold,
                },
                MacroSpec {
                    label: "DRIVE / LIMIT",
                    target_desc: "Overdrive Gain",
                    help_id: "sc_drive",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 24.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::Drive,
                },
                MacroSpec {
                    label: "DELAY",
                    target_desc: "Tape Delay Mix",
                    help_id: "cs_fx",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 100.0,
                    default: 0.0,
                    log: false,
                    unit: "%",
                    kind: MacroParamKind::DelayWet,
                },
                MacroSpec {
                    label: "REVERB",
                    target_desc: "Space D Wet",
                    help_id: "sc_send1",
                    style: DawKnobStyle::Continuous,
                    min: 0.0,
                    max: 100.0,
                    default: 0.0,
                    log: false,
                    unit: "%",
                    kind: MacroParamKind::ReverbWet,
                },
                MacroSpec {
                    label: "OUTPUT",
                    target_desc: "Output Volume",
                    help_id: "sc_output",
                    style: DawKnobStyle::Continuous,
                    min: -60.0,
                    max: 6.0,
                    default: 0.0,
                    log: false,
                    unit: "dB",
                    kind: MacroParamKind::OutputDb,
                },
            ],
        ),
    }
}

fn target_inserts(p: &Project, ti: usize, master: bool) -> &[Insert] {
    if master {
        &p.master_inserts
    } else {
        p.tracks
            .get(ti)
            .map(|t| t.inserts.as_slice())
            .unwrap_or(&[])
    }
}

fn ensure_target_insert(p: &mut Project, ti: usize, master: bool, kind: FxKind) -> Option<usize> {
    let inserts = if master {
        &mut p.master_inserts
    } else {
        &mut p.tracks.get_mut(ti)?.inserts
    };
    if let Some(pos) = inserts.iter().position(|x| x.kind == kind) {
        return Some(pos);
    }
    if inserts.len() < prowave_engine::MAX_INSERTS {
        inserts.push(Insert::new(kind));
        return Some(inserts.len() - 1);
    }
    None
}

fn find_insert(inserts: &[Insert], kind: FxKind) -> Option<usize> {
    inserts.iter().position(|x| x.kind == kind)
}

fn macro_target(t: &Track, kind: MacroParamKind) -> Option<AutoTarget> {
    let (fx, param) = match kind {
        MacroParamKind::Studio(..) => return None,
        MacroParamKind::Guitar(param) => (FxKind::GuitarBoard, param),
        MacroParamKind::EqLpfFreq => (FxKind::ChannelEq, eq_idx::LPF_FREQ),
        MacroParamKind::EqLpfQ => (FxKind::ChannelEq, eq_idx::LPF_Q),
        MacroParamKind::EqLowGain => (FxKind::ChannelEq, eq_idx::LOW_SHELF_GAIN),
        MacroParamKind::EqMidGain => (FxKind::ChannelEq, eq_idx::MID_GAIN),
        MacroParamKind::EqHighGain => (FxKind::ChannelEq, eq_idx::HIGH_SHELF_GAIN),
        MacroParamKind::EqAirGain => (FxKind::ChannelEq, eq_idx::UPPER_MID_GAIN),
        MacroParamKind::CompAttack => (FxKind::Compressor, 2),
        MacroParamKind::CompRelease => (FxKind::Compressor, 3),
        MacroParamKind::CompThreshold => (FxKind::Compressor, 0),
        MacroParamKind::Drive => (FxKind::Overdrive, 0),
        MacroParamKind::DelayWet => (FxKind::Delay, 3),
        MacroParamKind::ReverbWet | MacroParamKind::Send1 => {
            return (!t.sends.is_empty()).then_some(AutoTarget::Send { slot: 0 });
        }
        MacroParamKind::OutputDb => return Some(AutoTarget::Volume),
    };
    Some(AutoTarget::Fx {
        slot: find_insert(&t.inserts, fx)? as u8,
        param: param as u8,
    })
}

fn surface_spec(p: &Project, track: usize, knob: u8) -> Option<MacroSpec> {
    p.tracks.get(track)?;
    patch_layout(detect_patch_kind(p, track, false))
        .2
        .get(usize::from(knob))
        .copied()
}

pub(crate) fn surface_value(p: &Project, track: usize, knob: u8) -> Option<f32> {
    let spec = surface_spec(p, track, knob)?;
    let t = &p.tracks[track];
    let val = macro_target(t, spec.kind)
        .and_then(|target| t.auto.played(target, p.position_beats).map(|v| (target, v)))
        .map_or_else(
            || read_param(p, track, false, spec.kind),
            |(target, v)| {
                let v = crate::automation::natural(t, target, v);
                match spec.kind {
                    MacroParamKind::DelayWet
                    | MacroParamKind::Send1
                    | MacroParamKind::ReverbWet => v * 100.0,
                    _ => v,
                }
            },
        );
    Some(daw_knob::to_norm(spec.min, spec.max, spec.log, val))
}

pub(crate) fn surface_move(
    p: &mut Project,
    track: usize,
    knob: u8,
    norm: f32,
) -> Option<AutoTarget> {
    let spec = surface_spec(p, track, knob)?;
    let existing = macro_target(&p.tracks[track], spec.kind);
    if existing.is_some_and(|target| !crate::automation::editable(&p.tracks[track], target)) {
        return None;
    }
    write_param(
        p,
        track,
        false,
        spec.kind,
        daw_knob::from_norm(spec.min, spec.max, spec.log, norm),
    );
    let t = &mut p.tracks[track];
    let target = macro_target(t, spec.kind)?;
    crate::automation::arm_gesture(t, target);
    Some(target)
}

pub(crate) fn midi_control(
    p: &mut Project,
    view: &mut MacroControlsView,
    track: usize,
    cc: u8,
    value: u8,
) -> [Option<crate::control_surface::Target>; 8] {
    if let Some((owner, knob)) = view.learning.take() {
        let bindings = match owner {
            Some(id) => p
                .tracks
                .iter_mut()
                .find(|t| t.live_cells.id() == id)
                .map(|t| &mut t.macro_midi_cc),
            None => Some(&mut view.master_midi_cc),
        };
        if let Some(bindings) = bindings {
            for binding in bindings.iter_mut().filter(|b| **b == Some(cc)) {
                *binding = None;
            }
            bindings[knob] = Some(cc);
        }
        return [None; 8];
    }
    if view.master_mode {
        let specs = patch_layout(PatchKind::AudioOrMaster).2;
        for (i, spec) in specs.iter().enumerate() {
            if view.master_midi_cc[i] == Some(cc) {
                write_param(
                    p,
                    track,
                    true,
                    spec.kind,
                    daw_knob::from_norm(spec.min, spec.max, spec.log, f32::from(value) / 127.0),
                );
            }
        }
        return [None; 8];
    }
    std::array::from_fn(|i| {
        (p.tracks.get(track)?.macro_midi_cc[i] == Some(cc))
            .then_some(crate::control_surface::Target::Macro(track, i as u8))
    })
}

fn read_param(p: &Project, ti: usize, master: bool, kind: MacroParamKind) -> f32 {
    let ins = target_inserts(p, ti, master);
    match kind {
        MacroParamKind::Studio(kind, id) => p.tracks[ti]
            .studio_inst
            .as_ref()
            .map_or(0.0, |doc| crate::studio_ui::value(doc, kind, id)),
        MacroParamKind::Guitar(param) => find_insert(ins, FxKind::GuitarBoard)
            .map_or(FxKind::GuitarBoard.params()[param].default, |i| {
                ins[i].params[param]
            }),
        MacroParamKind::EqLpfFreq => find_insert(ins, FxKind::ChannelEq)
            .filter(|&i| ins[i].params[eq_idx::LPF_ON] >= 0.5)
            .map(|i| ins[i].params[eq_idx::LPF_FREQ])
            .unwrap_or(20000.0),
        MacroParamKind::EqLpfQ => find_insert(ins, FxKind::ChannelEq)
            .map(|i| ins[i].params[eq_idx::LPF_Q])
            .unwrap_or(0.71),
        MacroParamKind::EqLowGain => find_insert(ins, FxKind::ChannelEq)
            .map(|i| ins[i].params[eq_idx::LOW_SHELF_GAIN])
            .unwrap_or(0.0),
        MacroParamKind::EqMidGain => find_insert(ins, FxKind::ChannelEq)
            .map(|i| ins[i].params[eq_idx::MID_GAIN])
            .unwrap_or(0.0),
        MacroParamKind::EqHighGain => find_insert(ins, FxKind::ChannelEq)
            .map(|i| ins[i].params[eq_idx::HIGH_SHELF_GAIN])
            .unwrap_or(0.0),
        MacroParamKind::EqAirGain => find_insert(ins, FxKind::ChannelEq)
            .map(|i| ins[i].params[eq_idx::UPPER_MID_GAIN])
            .unwrap_or(0.0),
        MacroParamKind::CompAttack => find_insert(ins, FxKind::Compressor)
            .map(|i| ins[i].params[2])
            .unwrap_or(10.0),
        MacroParamKind::CompRelease => find_insert(ins, FxKind::Compressor)
            .map(|i| ins[i].params[3])
            .unwrap_or(120.0),
        MacroParamKind::CompThreshold => find_insert(ins, FxKind::Compressor)
            .map(|i| ins[i].params[0])
            .unwrap_or(-18.0),
        MacroParamKind::Drive => find_insert(ins, FxKind::Overdrive)
            .filter(|&i| !ins[i].bypass)
            .map(|i| ins[i].params[0])
            .unwrap_or(0.0),
        MacroParamKind::DelayWet => find_insert(ins, FxKind::Delay)
            .filter(|&i| !ins[i].bypass)
            .map(|i| ins[i].params[3] * 100.0)
            .unwrap_or(0.0),
        MacroParamKind::ReverbWet => {
            if !master {
                if let Some(s) = p.tracks.get(ti).and_then(|t| t.sends.first()) {
                    return s.level * 100.0;
                }
            }
            find_insert(ins, FxKind::Reverb)
                .filter(|&i| !ins[i].bypass)
                .map(|i| ((ins[i].params[7] + 96.0) / 102.0 * 100.0).clamp(0.0, 100.0))
                .unwrap_or(0.0)
        }
        MacroParamKind::Send1 => p
            .tracks
            .get(ti)
            .and_then(|t| t.sends.first())
            .map(|s| s.level * 100.0)
            .unwrap_or(0.0),
        MacroParamKind::OutputDb => {
            if master {
                (p.master_vol * 66.0 - 60.0).clamp(-60.0, 6.0)
            } else {
                p.tracks.get(ti).map(|t| t.volume_db).unwrap_or(0.0)
            }
        }
    }
}

fn write_param(p: &mut Project, ti: usize, master: bool, kind: MacroParamKind, val: f32) {
    match kind {
        MacroParamKind::Studio(kind, id) => {
            if let Some(doc) = p.tracks[ti].studio_inst.as_mut() {
                crate::studio_ui::set(doc, kind, id, val);
            }
        }
        MacroParamKind::Guitar(param) => {
            use prowave_engine::guitar_board::{CONFIG, PEDALS, ROUTE, STRIDE};
            if let Some(i) = find_insert(&p.tracks[ti].inserts, FxKind::GuitarBoard) {
                let board = &mut p.tracks[ti].inserts[i];
                board.params[param] = if param == 0 { val.round() } else { val };
                if (0..PEDALS.len()).any(|i| CONFIG + i * STRIDE == param)
                    && board.params[param + ROUTE] == 0.0
                {
                    board.params[param + ROUTE] = 1.0;
                }
            }
        }
        MacroParamKind::EqLpfFreq => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[eq_idx::LPF_FREQ] = val.clamp(20.0, 20000.0);
                ins.params[eq_idx::LPF_ON] = if val < 19500.0 { 1.0 } else { 0.0 };
                ins.bypass = false;
            }
        }
        MacroParamKind::EqLpfQ => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[eq_idx::LPF_Q] = val.clamp(0.1, 10.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::EqLowGain => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[eq_idx::LOW_SHELF_ON] = 1.0;
                ins.params[eq_idx::LOW_SHELF_GAIN] = val.clamp(-24.0, 24.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::EqMidGain => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[eq_idx::MID_ON] = 1.0;
                ins.params[eq_idx::MID_GAIN] = val.clamp(-24.0, 24.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::EqHighGain => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[eq_idx::HIGH_SHELF_ON] = 1.0;
                ins.params[eq_idx::HIGH_SHELF_GAIN] = val.clamp(-24.0, 24.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::EqAirGain => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[eq_idx::UPPER_MID_ON] = 1.0;
                ins.params[eq_idx::UPPER_MID_GAIN] = val.clamp(-24.0, 24.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::CompAttack => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::Compressor) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[2] = val.clamp(0.1, 100.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::CompRelease => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::Compressor) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[3] = val.clamp(10.0, 1000.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::CompThreshold => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::Compressor) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[0] = val.clamp(-60.0, 0.0);
                ins.bypass = false;
            }
        }
        MacroParamKind::Drive => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::Overdrive) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[0] = val.clamp(0.0, 40.0);
                ins.bypass = val <= 0.01;
            }
        }
        MacroParamKind::DelayWet => {
            if let Some(i) = ensure_target_insert(p, ti, master, FxKind::Delay) {
                let ins = if master {
                    &mut p.master_inserts[i]
                } else {
                    &mut p.tracks[ti].inserts[i]
                };
                ins.params[3] = (val / 100.0).clamp(0.0, 1.0);
                ins.bypass = val <= 0.1;
            }
        }
        MacroParamKind::ReverbWet => {
            if !master {
                write_param(p, ti, false, MacroParamKind::Send1, val);
                return;
            }
            if let Some(i) = ensure_target_insert(p, ti, true, FxKind::Reverb) {
                let ins = &mut p.master_inserts[i];
                ins.params[7] = ((val / 100.0) * 102.0 - 96.0).clamp(-96.0, 6.0);
                ins.bypass = val <= 0.1;
            }
        }
        MacroParamKind::Send1 => {
            if let Some(t) = p.tracks.get_mut(ti) {
                let level = (val / 100.0).clamp(0.0, 1.0);
                if t.sends.is_empty() {
                    if level > 0.001 {
                        t.sends.push(SendSlot {
                            bus: Some(1),
                            level,
                            pre: false,
                        });
                    }
                } else {
                    if t.sends[0].bus.is_none() && level > 0.001 {
                        t.sends[0].bus = Some(1);
                    }
                    t.sends[0].level = level;
                }
            }
        }
        MacroParamKind::OutputDb => {
            if master {
                p.master_vol = ((val + 60.0) / 66.0).clamp(0.0, 1.0);
            } else if let Some(t) = p.tracks.get_mut(ti) {
                t.volume_db = val.clamp(-60.0, 6.0);
            }
        }
    }
}

fn capture_snapshot(p: &Project, ti: usize, master: bool) -> MacroSnapshot {
    MacroSnapshot {
        inserts: target_inserts(p, ti, master).to_vec(),
        sends: if master {
            Vec::new()
        } else {
            p.tracks
                .get(ti)
                .map(|t| t.sends.clone())
                .unwrap_or_default()
        },
        studio: (!master)
            .then(|| p.tracks.get(ti)?.studio_inst.as_ref())
            .flatten()
            .map(|doc| (doc.id.clone(), doc.params.clone())),
        volume_db: p.tracks.get(ti).map(|t| t.volume_db).unwrap_or(0.0),
        master_vol: p.master_vol,
    }
}

fn swap_snapshot(p: &mut Project, ti: usize, master: bool, snap: &mut MacroSnapshot) {
    let cur = capture_snapshot(p, ti, master);
    if master {
        p.master_inserts = snap.inserts.clone();
        p.master_vol = snap.master_vol;
    } else if let Some(t) = p.tracks.get_mut(ti) {
        t.inserts = snap.inserts.clone();
        t.sends = snap.sends.clone();
        t.volume_db = snap.volume_db;
        if let (Some(doc), Some((id, params))) = (&mut t.studio_inst, &snap.studio) {
            if doc.id == *id {
                doc.params.clone_from(params);
            }
        }
    }
    *snap = cur;
}

/// Renders the Macro Controls UI inside `ui` (used both by the bottom pane and the floating window).
pub fn show(ui: &mut Ui, p: &mut Project, s: &mut UiState, floating: bool) {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let g = ui.painter_at(area);
    g.rect_filled(area, 0.0, BAR_BG);

    let ti = if let Some(bus) = s.macro_controls.target_bus {
        p.tracks
            .iter()
            .position(|t| t.kind == TrackKind::Aux && t.aux_bus == bus)
            .unwrap_or_else(|| p.selected_track.min(p.tracks.len().saturating_sub(1)))
    } else {
        p.selected_track.min(p.tracks.len().saturating_sub(1))
    };
    let master = s.macro_controls.master_mode;

    // Ensure Compare snapshot tracks the current target
    let target_key = (master, ti);
    if s.macro_controls.snapshot_track != Some(target_key) {
        s.macro_controls.snapshot_track = Some(target_key);
        s.macro_controls.snapshot = Some(capture_snapshot(p, ti, master));
        s.macro_controls.compare_active = false;
    }

    // 1. Dedicated 30px Top Menu Bar with 3 explicit anchored regions
    let bar_h = 30.0;
    let bar = Rect::from_min_size(area.min, vec2(area.width(), bar_h));
    g.rect_filled(bar, 0.0, BAR_BG);
    g.line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, BAR_BORDER),
    );

    let center_pill_w = 116.0_f32;
    let center_rect = Rect::from_center_size(bar.center(), vec2(center_pill_w, 22.0));
    let left_rect = Rect::from_min_max(
        pos2(bar.left() + 8.0, bar.top() + 3.0),
        pos2(
            (center_rect.left() - 8.0).max(bar.left() + 8.0),
            bar.bottom() - 3.0,
        ),
    );
    let right_rect = Rect::from_min_max(
        pos2(
            (center_rect.right() + 8.0).min(bar.right() - 8.0),
            bar.top() + 3.0,
        ),
        pos2(bar.right() - 8.0, bar.bottom() - 3.0),
    );

    let mut bar_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(left_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    bar_ui.spacing_mut().item_spacing.x = 6.0;

    // Left Group: Mapping Drawer + Track|Master + Target Selector + Compare
    let map_btn = bar_ui.add(
        egui::Button::new(RichText::new("Mapping").size(11.0).color(TEXT))
            .fill(if s.macro_controls.show_mapping {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius::same(4)),
    );
    if map_btn.clicked() {
        s.macro_controls.show_mapping = !s.macro_controls.show_mapping;
    }

    // Track | Master segmented pill
    let track_btn = bar_ui.add(
        egui::Button::new(RichText::new(tr("Track")).size(11.0).color(TEXT))
            .fill(if !master {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            }),
    );
    let master_btn = bar_ui.add(
        egui::Button::new(RichText::new(tr("Master")).size(11.0).color(TEXT))
            .fill(if master {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius {
                nw: 0,
                sw: 0,
                ne: 4,
                se: 4,
            }),
    );
    if track_btn.clicked() {
        s.macro_controls.master_mode = false;
        s.macro_controls.target_bus = None;
    }
    if master_btn.clicked() {
        s.macro_controls.master_mode = true;
        s.macro_controls.target_bus = None;
    }

    // Target selector dropdown
    let target_name = if master {
        tr("Stereo Out").to_string()
    } else {
        p.tracks
            .get(ti)
            .map(|t| t.name.clone())
            .unwrap_or_else(|| tr("Track").to_string())
    };
    egui::ComboBox::from_id_salt("macro_target_sel")
        .selected_text(RichText::new(target_name).size(11.0))
        .width(120.0)
        .show_ui(&mut bar_ui, |ui| {
            let sel_name = p
                .tracks
                .get(p.selected_track)
                .map(|t| t.name.clone())
                .unwrap_or_else(|| tr("Track").to_string());
            if ui
                .selectable_label(
                    !s.macro_controls.master_mode && s.macro_controls.target_bus.is_none(),
                    sel_name,
                )
                .clicked()
            {
                s.macro_controls.master_mode = false;
                s.macro_controls.target_bus = None;
            }
            if ui
                .selectable_label(s.macro_controls.master_mode, tr("Stereo Out"))
                .clicked()
            {
                s.macro_controls.master_mode = true;
                s.macro_controls.target_bus = None;
            }
            for t in &p.tracks {
                if t.kind == TrackKind::Aux && t.aux_bus > 0 {
                    if ui
                        .selectable_label(
                            !s.macro_controls.master_mode
                                && s.macro_controls.target_bus == Some(t.aux_bus),
                            format!("{} (Bus {})", t.name, t.aux_bus),
                        )
                        .clicked()
                    {
                        s.macro_controls.master_mode = false;
                        s.macro_controls.target_bus = Some(t.aux_bus);
                    }
                }
            }
        });

    // Compare toggle
    let cmp_btn = bar_ui.add(
        egui::Button::new(RichText::new(tr("Compare")).size(11.0).color(TEXT))
            .fill(if s.macro_controls.compare_active {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius::same(4)),
    );
    if cmp_btn.clicked() {
        if let Some(snap) = s.macro_controls.snapshot.as_mut() {
            swap_snapshot(p, ti, master, snap);
            s.macro_controls.compare_active = !s.macro_controls.compare_active;
        }
    }

    // Center Group: Controls | EQ strictly centered at bar.center().x
    let mut center_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(center_rect)
            .layout(egui::Layout::left_to_right(egui::Align::Center)),
    );
    center_ui.spacing_mut().item_spacing.x = 0.0;
    let half_w = center_pill_w * 0.5;
    let ctrl_btn = center_ui.add_sized(
        vec2(half_w, 22.0),
        egui::Button::new(RichText::new(tr("Controls")).size(11.0).color(TEXT))
            .fill(if !s.macro_controls.eq_tab {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius {
                nw: 4,
                sw: 4,
                ne: 0,
                se: 0,
            }),
    );
    let eq_btn = center_ui.add_sized(
        vec2(half_w, 22.0),
        egui::Button::new(RichText::new("EQ").size(11.0).color(TEXT))
            .fill(if s.macro_controls.eq_tab {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius {
                nw: 0,
                sw: 0,
                ne: 4,
                se: 4,
            }),
    );
    if ctrl_btn.clicked() {
        s.macro_controls.eq_tab = false;
    }
    if eq_btn.clicked() {
        s.macro_controls.eq_tab = true;
    }

    // Right Group: Context utility (Tuner on Audio, Arpeggiator on Instrument/MIDI) + Pop-out
    let is_audio = !master && p.tracks.get(ti).is_some_and(|t| t.kind == TrackKind::Audio);
    let mut right_ui = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(right_rect)
            .layout(egui::Layout::right_to_left(egui::Align::Center)),
    );
    right_ui.spacing_mut().item_spacing.x = 6.0;
    if !floating {
        let pop_btn = right_ui.add(
            egui::Button::new(RichText::new("Open Window").size(10.5).color(TEXT))
                .fill(PILL_INACTIVE)
                .corner_radius(CornerRadius::same(4)),
        );
        if pop_btn.clicked() {
            s.show_macro_window = !s.show_macro_window;
        }
    }
    let util_label = if is_audio {
        tr("Tuner")
    } else {
        tr("Arpeggiator")
    };
    let util_btn = right_ui.add(
        egui::Button::new(RichText::new(util_label).size(11.0).color(TEXT))
            .fill(if s.macro_controls.show_utility {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius::same(4)),
    );
    if util_btn.clicked() {
        s.macro_controls.show_utility = !s.macro_controls.show_utility;
    }
    right_ui.add_space(4.0);
    let mod_btn = right_ui.add(
        egui::Button::new(RichText::new(tr("Modulation")).size(11.0).color(TEXT))
            .fill(if s.modulation_drawer.open {
                crate::theme::accent()
            } else {
                PILL_INACTIVE
            })
            .corner_radius(CornerRadius::same(4)),
    );
    if mod_btn
        .on_hover_text("Toggle Modulation Matrix & LFO/Env Drawer")
        .clicked()
    {
        s.modulation_drawer.open = !s.modulation_drawer.open;
    }

    // Main body below the 30px top bar
    let mut body = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max);
    if body.width() < 160.0 || body.height() < 60.0 {
        return;
    }

    let patch_kind = detect_patch_kind(p, ti, master);
    let (card1_title, card2_title, specs) = patch_layout(patch_kind);

    // Optional Left Parameter Mapping Drawer
    if s.macro_controls.show_mapping {
        let drawer_w = 210.0_f32.min(body.width() * 0.32);
        let drawer = Rect::from_min_max(body.min, pos2(body.left() + drawer_w, body.max.y));
        body.min.x = drawer.right();
        g.rect_filled(drawer, 0.0, crate::theme::active_tokens().chrome_bg);
        g.line_segment(
            [drawer.right_top(), drawer.right_bottom()],
            Stroke::new(1.0, BAR_BORDER),
        );
        let mut d_ui = ui.new_child(egui::UiBuilder::new().max_rect(drawer.shrink(8.0)));
        d_ui.label(
            RichText::new(tr("Parameter Mapping"))
                .strong()
                .size(11.5)
                .color(TEXT),
        );
        d_ui.separator();
        egui::ScrollArea::vertical().show(&mut d_ui, |ui| {
            for (idx, sp) in specs.iter().enumerate() {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("{}. {}", idx + 1, sp.label))
                            .strong()
                            .size(10.5)
                            .color(TEXT),
                    );
                });
                ui.label(
                    RichText::new(format!(
                        "{} ({} .. {})",
                        sp.target_desc,
                        daw_knob::format_value(sp.unit, sp.min),
                        daw_knob::format_value(sp.unit, sp.max)
                    ))
                    .size(10.0)
                    .color(TEXT_DIM),
                );
                ui.add_space(3.0);
            }
        });
    }

    // Optional Right Utility Strip (Arpeggiator or Tuner)
    if s.macro_controls.show_utility {
        let util_h = 30.0;
        let util_rect = Rect::from_min_size(body.min, vec2(body.width(), util_h));
        body.min.y = util_rect.bottom();
        g.rect_filled(util_rect, 0.0, crate::theme::active_tokens().panel_fill);
        g.line_segment(
            [util_rect.left_bottom(), util_rect.right_bottom()],
            Stroke::new(1.0, BAR_BORDER),
        );
        let mut u_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(util_rect.shrink2(vec2(12.0, 4.0)))
                .layout(egui::Layout::left_to_right(egui::Align::Center)),
        );
        if is_audio {
            u_ui.label(
                RichText::new(format!("{}  -  A4 = {:.1} Hz", tr("Tuner"), p.tuning_hz))
                    .size(11.5)
                    .color(TEXT),
            );
        } else {
            u_ui.label(
                RichText::new(tr("Arpeggiator"))
                    .strong()
                    .size(11.5)
                    .color(TEXT),
            );
            u_ui.separator();
            let rates = ["1/4", "1/8", "1/16", "1/32", "1/8T"];
            u_ui.label(RichText::new(tr("Rate:")).size(11.0).color(TEXT_DIM));
            for (ri, r) in rates.iter().enumerate() {
                if u_ui
                    .selectable_label(s.macro_controls.arp_rate == ri, *r)
                    .clicked()
                {
                    s.macro_controls.arp_rate = ri;
                }
            }
            u_ui.separator();
            let patterns = ["Up", "Down", "Up/Down", "Random"];
            u_ui.label(RichText::new(tr("Pattern:")).size(11.0).color(TEXT_DIM));
            for (pi, pat) in patterns.iter().enumerate() {
                if u_ui
                    .selectable_label(s.macro_controls.arp_pattern == pi, *pat)
                    .clicked()
                {
                    s.macro_controls.arp_pattern = pi;
                }
            }
            u_ui.separator();
            u_ui.label(RichText::new(tr("Octaves:")).size(11.0).color(TEXT_DIM));
            for oct in 1..=4_u8 {
                if u_ui
                    .selectable_label(s.macro_controls.arp_octaves == oct, format!("{oct}"))
                    .clicked()
                {
                    s.macro_controls.arp_octaves = oct;
                }
            }
        }
    }

    // EQ View vs Skinned Patch Faceplate
    if s.macro_controls.eq_tab {
        let eq_slot_opt = find_insert(target_inserts(p, ti, master), FxKind::ChannelEq);
        let slot = eq_slot_opt.unwrap_or(0);
        let mut eq_insert = eq_slot_opt
            .map(|i| target_inserts(p, ti, master)[i])
            .unwrap_or_else(|| Insert::new(FxKind::ChannelEq));
        let mut edits = Vec::new();
        let track_clone = if master {
            None
        } else {
            p.tracks.get(ti).cloned()
        };
        let mut eq_ui =
            ui.new_child(egui::UiBuilder::new().max_rect(body.shrink2(vec2(10.0, 6.0))));
        crate::fx_ui::render_channel_eq_editor(
            &mut eq_ui,
            &mut eq_insert,
            track_clone.as_ref(),
            slot,
            0.0,
            &mut edits,
            true,
        );
        if !edits.is_empty() {
            if let Some(real_slot) = ensure_target_insert(p, ti, master, FxKind::ChannelEq) {
                let target_ins = if master {
                    &mut p.master_inserts[real_slot]
                } else {
                    &mut p.tracks[ti].inserts[real_slot]
                };
                target_ins.params = eq_insert.params;
                target_ins.bypass = false;
            }
        }
        return;
    }

    // Skinned Patch Faceplate vertical gradient
    let (top_col, bot_col) = if master {
        (
            Color32::from_rgb(0x23, 0x29, 0x3a),
            Color32::from_rgb(0x18, 0x1c, 0x26),
        )
    } else if patch_kind == PatchKind::Drums || patch_kind == PatchKind::AudioOrMaster {
        (
            crate::theme::active_tokens().well_bg,
            crate::theme::active_tokens().panel_fill,
        )
    } else {
        (
            Color32::from_rgb(0x25, 0x3c, 0x54),
            Color32::from_rgb(0x1a, 0x2b, 0x3c),
        )
    };
    paint_vertical_gradient(&g, body, top_col, bot_col);

    // 2 grouped section cards side-by-side
    let inner = body.shrink(12.0);
    let gap = 12.0;
    let card_w = ((inner.width() - gap) * 0.5).max(80.0);
    let card1 = Rect::from_min_size(inner.min, vec2(card_w, inner.height()));
    let card2 = Rect::from_min_size(
        pos2(card1.right() + gap, inner.top()),
        vec2(card_w, inner.height()),
    );

    for (card_idx, (card_rect, title, slice)) in [
        (card1, card1_title, &specs[0..4]),
        (card2, card2_title, &specs[4..8]),
    ]
    .into_iter()
    .enumerate()
    {
        g.rect_filled(
            card_rect,
            CornerRadius::same(8),
            Color32::from_rgba_unmultiplied(12, 14, 18, 85),
        );
        g.rect_stroke(
            card_rect,
            CornerRadius::same(8),
            Stroke::new(1.0, card_border()),
            StrokeKind::Inside,
        );
        g.text(
            pos2(card_rect.left() + 12.0, card_rect.top() + 12.0),
            Align2::LEFT_CENTER,
            title,
            FontId::proportional(10.5),
            Color32::from_rgb(0xb8, 0xc4, 0xd4),
        );

        let grid = Rect::from_min_max(
            pos2(card_rect.left() + 8.0, card_rect.top() + 24.0),
            pos2(card_rect.right() - 8.0, card_rect.bottom() - 6.0),
        );
        let two_rows = grid.height() >= 150.0 && grid.width() < 460.0;
        let cols = if two_rows { 2 } else { 4 };
        let rows = if two_rows { 2 } else { 1 };
        let cw = grid.width() / cols as f32;
        let ch = grid.height() / rows as f32;
        let diameter = (ch * 0.52).clamp(42.0, 56.0);

        for (local_i, spec) in slice.iter().enumerate() {
            let global_i = card_idx * 4 + local_i;
            let col = local_i % cols;
            let row = local_i / cols;
            let cell = Rect::from_min_size(
                pos2(grid.left() + col as f32 * cw, grid.top() + row as f32 * ch),
                vec2(cw, ch),
            );
            let cur_val = read_param(p, ti, master, spec.kind);
            let res = daw_knob::draw(
                ui,
                &g,
                cell,
                DawKnobConfig {
                    id: ui.scope_id().with(("macro_knob", global_i)),
                    label: spec.label,
                    help_id: spec.help_id,
                    style: spec.style,
                    min: spec.min,
                    max: spec.max,
                    default: spec.default,
                    log: spec.log,
                    bipolar: spec.min < 0.0 && spec.max > 0.0,
                    accent: false,
                    unit: spec.unit,
                    diameter,
                },
                cur_val,
                if master {
                    s.macro_controls.master_midi_cc[global_i]
                } else {
                    p.tracks[ti].macro_midi_cc[global_i]
                },
            );
            if res.changed {
                write_param(p, ti, master, spec.kind, res.value);
            }
            if res.midi_learn_clicked {
                let (owner, cc) = if master {
                    (None, &mut s.macro_controls.master_midi_cc[global_i])
                } else {
                    (
                        Some(p.tracks[ti].live_cells.id()),
                        &mut p.tracks[ti].macro_midi_cc[global_i],
                    )
                };
                let target = (owner, global_i);
                if cc.take().is_none() && s.macro_controls.learning != Some(target) {
                    s.macro_controls.learning = Some(target);
                    s.status = Some(tr("Move a MIDI control to assign this knob").into());
                } else {
                    s.macro_controls.learning = None;
                }
            }
        }
    }
}

fn paint_vertical_gradient(g: &egui::Painter, rect: Rect, top: Color32, bot: Color32) {
    let steps = 16;
    let h = rect.height() / steps as f32;
    for i in 0..steps {
        let t = i as f32 / (steps - 1) as f32;
        let col = top.lerp_to_gamma(bot, t);
        let r = Rect::from_min_size(
            pos2(rect.left(), rect.top() + i as f32 * h),
            vec2(rect.width(), h + 0.5),
        );
        g.rect_filled(r, 0.0, col);
    }
}

/// Floating pop-out Macro Controls window (`Window > Open Macro Controls`).
pub fn show_window(ctx: &egui::Context, p: &mut Project, s: &mut UiState) {
    if !s.show_macro_window {
        return;
    }
    let mut open = s.show_macro_window;
    crate::liquid_glass::glass_window(tr("Macro Controls"))
        .open(&mut open)
        .resizable(true)
        .default_size(vec2(760.0, 290.0))
        .show(ctx, |ui| {
            show(ui, p, s, true);
        });
    s.show_macro_window = open;
}
