// SPDX-License-Identifier: GPL-3.0-or-later
//! Physical-modeling piano adapter: a zero-dependency engine adapted from
//! mgth/unsampled-piano (GPL-3.0-or-later) wrapped for Dōri's audio thread.
//!
//! The public parameter table drives the Studio Piano view. Structural changes
//! (preset, quality, felt, strike point, inharmonicity, soundboard/frame/rim,
//! lid, room, sympathetic gain) are built off the audio thread; live changes
//! (faders, main volume, mechanics and resonance, una corda, half-blow,
//! repetition, EQ) go through `PianoSlot::set_parameter`. When a rebuilt engine
//! arrives it is adopted without cutting notes: the previous engine keeps its
//! ringing voices in a retiring slot and fades out.

use lg_dsp::{Instrument, Param, Plugin, Unit};
use prowave_piano::eq::Eq;
use prowave_piano::mics::{Mic, Mics};
use prowave_piano::params::PianoModel;
use prowave_piano::room::RoomParams;
use prowave_piano::soundboard::SoundboardParams;
use prowave_piano::{Engine, EngineConfig, Event, LiveParam, Quality, TimedEvent};
use std::collections::BTreeMap;

pub const PRESET: u32 = 0;
pub const QUALITY: u32 = 1;
pub const MAIN_VOLUME: u32 = 2;
pub const MIC_A_GAIN: u32 = 3;
pub const MIC_A_ON: u32 = 4;
pub const MIC_B_GAIN: u32 = 5;
pub const MIC_B_ON: u32 = 6;
pub const MIC_C_GAIN: u32 = 7;
pub const MIC_C_ON: u32 = 8;
pub const PEDAL_NOISE: u32 = 9;
pub const KEY_NOISE: u32 = 10;
pub const DAMPER_RELEASE: u32 = 11;
pub const SYMPATHETIC: u32 = 12;
pub const FELT_HAMMER: u32 = 13;
pub const STRIKE_POINT: u32 = 14;
pub const INHARMONICITY: u32 = 15;
pub const UNA_CORDA_SHIFT: u32 = 16;
pub const HALF_BLOW: u32 = 17;
pub const REPETITION_TIME: u32 = 18;
pub const SOUNDBOARD_ON: u32 = 19;
pub const FRAME_ON: u32 = 20;
pub const RIM_ON: u32 = 21;
pub const LID: u32 = 22;
pub const ROOM: u32 = 23;
pub const EQ_LOW: u32 = 24;
pub const EQ_B1: u32 = 25;
pub const EQ_B2: u32 = 26;
pub const EQ_B3: u32 = 27;
pub const EQ_B4: u32 = 28;
pub const EQ_HIGH: u32 = 29;
/// Tuning stretch macro (-100% strict equal temperament to +100% wider octaves).
pub const STRETCH_TUNING: u32 = 30;
pub const PARAM_COUNT: usize = 31;

pub const PRESET_NAMES: [&str; 4] = [
    "Studio Grand",
    "Concert Grand",
    "Vintage Upright",
    "Studio Grand Mono",
];

/// Stable parameter table for the physical piano. IDs 0..=29 are contiguous.
pub const PARAMS: &[Param] = &[
    Param::menu(PRESET, "Instrument Preset", &PRESET_NAMES, 0.0),
    Param::menu(QUALITY, "Quality", &["Light", "Balanced", "Full"], 1.0),
    Param::new(MAIN_VOLUME, "Main Volume", -24.0, 12.0, 0.0, Unit::Db),
    Param::new(MIC_A_GAIN, "Stereo Mic A", -60.0, 12.0, 0.0, Unit::Db),
    Param::new(MIC_A_ON, "Mic A On", 0.0, 1.0, 1.0, Unit::OnOff),
    Param::new(MIC_B_GAIN, "Stereo Mic B", -60.0, 12.0, 0.0, Unit::Db),
    Param::new(MIC_B_ON, "Mic B On", 0.0, 1.0, 1.0, Unit::OnOff),
    Param::new(MIC_C_GAIN, "Mono Mic", -60.0, 12.0, 0.0, Unit::Db),
    Param::new(MIC_C_ON, "Mono Mic On", 0.0, 1.0, 1.0, Unit::OnOff),
    Param::new(PEDAL_NOISE, "Pedal Noise", 0.0, 200.0, 100.0, Unit::Percent),
    Param::new(KEY_NOISE, "Key Noise", 0.0, 200.0, 100.0, Unit::Percent),
    Param::new(
        DAMPER_RELEASE,
        "Damper Release",
        0.0,
        200.0,
        100.0,
        Unit::Percent,
    ),
    Param::new(
        SYMPATHETIC,
        "Sympathetic Resonance",
        0.0,
        200.0,
        100.0,
        Unit::Percent,
    ),
    Param::new(
        FELT_HAMMER,
        "Felt / Hammer",
        25.0,
        200.0,
        100.0,
        Unit::Percent,
    ),
    Param::new(STRIKE_POINT, "Strike Point", 0.05, 0.30, 0.12, Unit::Ratio),
    Param::new(
        INHARMONICITY,
        "Inharmonicity",
        50.0,
        200.0,
        100.0,
        Unit::Percent,
    ),
    Param::new(
        UNA_CORDA_SHIFT,
        "Una Corda Shift",
        0.0,
        100.0,
        100.0,
        Unit::Percent,
    ),
    Param::new(HALF_BLOW, "Half Blow", 0.0, 100.0, 0.0, Unit::Percent),
    Param::new(
        REPETITION_TIME,
        "Repetition Time",
        0.0,
        0.5,
        0.0,
        Unit::Seconds,
    ),
    Param::new(SOUNDBOARD_ON, "Soundboard", 0.0, 1.0, 1.0, Unit::OnOff),
    Param::new(FRAME_ON, "Frame", 0.0, 1.0, 1.0, Unit::OnOff),
    Param::new(RIM_ON, "Rim", 0.0, 1.0, 1.0, Unit::OnOff),
    Param::menu(LID, "Lid", &["Open", "Half", "Closed", "Removed"], 0.0),
    Param::menu(
        ROOM,
        "Room",
        &["Concert Hall", "Studio", "Small Hall", "Dry"],
        0.0,
    ),
    Param::new(EQ_LOW, "Low", -12.0, 12.0, 0.0, Unit::Db),
    Param::new(EQ_B1, "Low Mid 1", -12.0, 12.0, 0.0, Unit::Db),
    Param::new(EQ_B2, "Low Mid 2", -12.0, 12.0, 0.0, Unit::Db),
    Param::new(EQ_B3, "High Mid 1", -12.0, 12.0, 0.0, Unit::Db),
    Param::new(EQ_B4, "High Mid 2", -12.0, 12.0, 0.0, Unit::Db),
    Param::new(EQ_HIGH, "High", -12.0, 12.0, 0.0, Unit::Db),
    Param::new(
        STRETCH_TUNING,
        "Tuning Stretch",
        -100.0,
        100.0,
        0.0,
        Unit::Percent,
    ),
];

pub fn parameter(id: u32) -> Option<&'static Param> {
    PARAMS.iter().find(|p| p.id == id)
}

/// Live-safe parameters update the playing engine; the rest rebuild it off-thread.
pub fn live_parameter(id: u32) -> bool {
    matches!(
        id,
        MAIN_VOLUME
            | MIC_A_GAIN
            | MIC_A_ON
            | MIC_B_GAIN
            | MIC_B_ON
            | MIC_C_GAIN
            | MIC_C_ON
            | PEDAL_NOISE
            | KEY_NOISE
            | DAMPER_RELEASE
            | UNA_CORDA_SHIFT
            | HALF_BLOW
            | REPETITION_TIME
            | EQ_LOW
            | EQ_B1
            | EQ_B2
            | EQ_B3
            | EQ_B4
            | EQ_HIGH
    )
}

fn pget(params: Option<&BTreeMap<u32, f32>>, id: u32) -> Option<f32> {
    let raw = params.and_then(|p| p.get(&id).copied())?;
    let p = parameter(id)?;
    raw.is_finite().then(|| raw.clamp(p.min, p.max))
}

fn pval(params: Option<&BTreeMap<u32, f32>>, id: u32) -> f32 {
    pget(params, id).unwrap_or_else(|| parameter(id).map_or(0.0, |p| p.default))
}

fn quality_for(params: Option<&BTreeMap<u32, f32>>) -> Quality {
    match pval(params, QUALITY).round() as i32 {
        0 => Quality::Light,
        1 => Quality::Balanced,
        _ => Quality::Full,
    }
}

fn studio_room() -> RoomParams {
    RoomParams {
        enabled: true,
        size: [8.0, 6.0, 3.5],
        piano: [2.5, 2.0, 0.9],
        absorption_low: 0.45,
        absorption_high: 0.6,
        order: 3,
        tail_gain: 1.0,
        directivity: 0.0,
    }
}

fn studio_mics() -> Mics {
    let close = &SoundboardParams::CLOSE_MICS;
    let ab = &SoundboardParams::AB_MICS;
    let mono = Mic::DEFAULT;
    Mics::new(&[
        close[0],
        close[1],
        Mic {
            gain_db: 7.8,
            ..ab[0]
        },
        Mic {
            gain_db: 7.8,
            ..ab[1]
        },
        mono,
    ])
}

fn apply_mics(sb: &mut SoundboardParams) {
    sb.mics = studio_mics();
    sb.mics_relative = true;
    sb.outputs_per_mic = true;
    sb.mic_gain_db = -9.8;
    sb.radiate = true;
}

fn preset_model(preset: i32) -> PianoModel {
    let mut m = PianoModel::default();
    match preset {
        1 => {
            // Concert grand: darker, harder top felt over a hard core, wider board voicing.
            m.hardness = 1.2;
            m.core_hardness = 8.0;
            m.core_depth_bass = 0.3;
            m.core_depth_mid = 0.5;
            m.strike_ratio = 0.1215;
            m.strike_ratio_top = 0.0625;
            m.strike_ratio_spread = 0.0007;
            m.hardness_slope = -0.07;
            m.hardness_slope_top = 0.25;
            m.hardness_slope_bass = 0.0318;
            m.shank_freq_mid = 460.0;
            m.hammer_mass_scale = 1.003;
            m.hammer_mass_slope = 0.00078;
            m.room = RoomParams::CONCERT_HALL;
        }
        2 => {
            // Vintage upright: vertical board, soft pedal moves the hammers closer, slower
            // action repetition, wider unison and a lively small hall.
            m.hardness *= 0.9;
            m.una_corda_shift = 0.0;
            m.half_blow = 0.25;
            m.repetition_time = 0.08;
            m.unison.width_mid = 8.0;
            m.unison.width_treble = 10.0;
            m.unison.width_curve = 2.0;
            m.room = RoomParams::HALL;
            if let Some(sb) = m.soundboard.as_mut() {
                sb.vertical = true;
                sb.lid_angle = 0.0;
                sb.wall_distance = 0.04;
            }
        }
        _ => {
            m.room = studio_room();
        }
    }
    m
}

fn model_for(params: Option<&BTreeMap<u32, f32>>) -> PianoModel {
    let preset = pval(params, PRESET).round() as i32;
    let mut m = preset_model(preset);
    if let Some(v) = pget(params, MAIN_VOLUME) {
        m.output_gain_db = f64::from(v);
    }
    if let Some(v) = pget(params, PEDAL_NOISE) {
        m.noise.pedal = 0.1472 * f64::from(v) / 100.0;
    }
    if let Some(v) = pget(params, KEY_NOISE) {
        m.noise.keybed = 0.1051 * f64::from(v) / 100.0;
    }
    if let Some(v) = pget(params, DAMPER_RELEASE) {
        m.noise.damper_mass = 0.002943 * f64::from(v) / 100.0;
    }
    if let Some(v) = pget(params, SYMPATHETIC) {
        let gain = f64::from(v) / 100.0;
        m.sympathetic.gain = gain;
        m.sympathetic.enabled = gain > 0.0;
    }
    if let Some(v) = pget(params, FELT_HAMMER) {
        m.hardness *= f64::from(v) / 100.0;
    }
    if let Some(v) = pget(params, STRIKE_POINT) {
        m.strike_ratio = f64::from(v);
    }
    if let Some(v) = pget(params, INHARMONICITY) {
        let scale = (f64::from(v) / 100.0).max(0.01);
        let ln = scale.ln();
        m.inharmonicity.b_bass += ln;
        m.inharmonicity.b_treble += ln;
    }
    if let Some(v) = pget(params, STRETCH_TUNING) {
        m.macros.stretch = (f64::from(v) / 100.0).clamp(-1.0, 1.0);
    }
    if let Some(v) = pget(params, UNA_CORDA_SHIFT) {
        m.una_corda_shift = f64::from(v) / 100.0;
    }
    if let Some(v) = pget(params, HALF_BLOW) {
        m.half_blow = f64::from(v) / 100.0;
    }
    if let Some(v) = pget(params, REPETITION_TIME) {
        m.repetition_time = f64::from(v);
    }
    if let Some(v) = pget(params, SOUNDBOARD_ON) {
        if v < 0.5 {
            m.soundboard = None;
        } else if m.soundboard.is_none() {
            m.soundboard = Some(SoundboardParams::DEFAULT);
        }
    }
    if let Some(v) = pget(params, FRAME_ON) {
        m.frame.enabled = v >= 0.5;
    }
    if let Some(v) = pget(params, RIM_ON) {
        m.rim.enabled = v >= 0.5;
    }
    if let Some(sb) = m.soundboard.as_mut() {
        if let Some(v) = pget(params, LID) {
            match v.round() as i32 {
                0 => {
                    sb.lid_angle = 35.0;
                    sb.lid_removed = false;
                }
                1 => {
                    sb.lid_angle = 2.5;
                    sb.lid_removed = false;
                }
                2 => {
                    sb.lid_angle = 0.0;
                    sb.lid_removed = false;
                }
                _ => {
                    sb.lid_angle = 0.0;
                    sb.lid_removed = true;
                }
            }
        }
        if let Some(v) = pget(params, ROOM) {
            m.room = match v.round() as i32 {
                1 => studio_room(),
                2 => RoomParams::HALL,
                3 => RoomParams {
                    enabled: false,
                    ..RoomParams::CONCERT_HALL
                },
                _ => RoomParams::CONCERT_HALL,
            };
        }
        apply_mics(sb);
    }
    let mut eq = Eq::FLAT;
    for (band, id) in [
        (&mut eq.low, EQ_LOW),
        (&mut eq.b1, EQ_B1),
        (&mut eq.b2, EQ_B2),
        (&mut eq.b3, EQ_B3),
        (&mut eq.b4, EQ_B4),
        (&mut eq.high, EQ_HIGH),
    ] {
        if let Some(v) = pget(params, id) {
            band.gain_db = f64::from(v);
        }
    }
    m.eq = eq;
    m
}

const BLOCK: usize = 16;
const MICS: usize = 5;
const MAX_PENDING: usize = 256;
const SLOTS: usize = 3;
const KEEP: usize = 2;
const RETIRE_AFTER_S: f64 = 2.0;
const FADE_S: f64 = 0.1;
const FAST_FADE_S: f64 = 0.01;
const QUIET_LEVEL: f32 = 1e-5;
const QUIET_S: f64 = 0.1;
const MIX_CENTER: f32 = 0.707_106_77;

fn mic_gain_targets(params: Option<&BTreeMap<u32, f32>>) -> [f32; 3] {
    let db = [
        pval(params, MIC_A_GAIN),
        pval(params, MIC_B_GAIN),
        pval(params, MIC_C_GAIN),
    ];
    let on = [
        pval(params, MIC_A_ON) >= 0.5,
        pval(params, MIC_B_ON) >= 0.5,
        pval(params, MIC_C_ON) >= 0.5,
    ];
    std::array::from_fn(|g| {
        if on[g] {
            10.0_f32.powf(db[g] / 20.0)
        } else {
            0.0
        }
    })
}

struct VoiceEngine {
    engine: Box<Engine>,
    pending: [Event; MAX_PENDING],
    pending_len: usize,
    block_events: [TimedEvent; MAX_PENDING],
    block_event_len: usize,
    mic_out: [[f32; BLOCK]; MICS],
    left: [f32; BLOCK],
    right: [f32; BLOCK],
    gain: [f32; 3],
    gain_target: [f32; 3],
    frame: usize,
    last_peak: f32,
}

impl VoiceEngine {
    fn new(engine: Box<Engine>, params: Option<&BTreeMap<u32, f32>>) -> Self {
        let target = mic_gain_targets(params);
        Self {
            engine,
            pending: [Event::AllNotesOff; MAX_PENDING],
            pending_len: 0,
            block_events: [TimedEvent {
                frame: 0,
                event: Event::AllNotesOff,
            }; MAX_PENDING],
            block_event_len: 0,
            mic_out: [[0.0; BLOCK]; MICS],
            left: [0.0; BLOCK],
            right: [0.0; BLOCK],
            gain: target,
            gain_target: target,
            frame: BLOCK,
            last_peak: 0.0,
        }
    }

    fn push(&mut self, event: Event) {
        if self.pending_len < MAX_PENDING {
            self.pending[self.pending_len] = event;
            self.pending_len += 1;
        }
    }

    fn render_block(&mut self) {
        let n = self.pending_len;
        for (dst, &event) in self.block_events.iter_mut().zip(&self.pending[..n]) {
            *dst = TimedEvent { frame: 0, event };
        }
        self.block_event_len = n;
        self.pending_len = 0;
        {
            let Self {
                engine,
                block_events,
                block_event_len,
                mic_out,
                ..
            } = self;
            let [m0, m1, m2, m3, m4] = mic_out;
            let mut outs: [&mut [f32]; MICS] = [
                &mut m0[..BLOCK],
                &mut m1[..BLOCK],
                &mut m2[..BLOCK],
                &mut m3[..BLOCK],
                &mut m4[..BLOCK],
            ];
            engine.process_into(&block_events[..*block_event_len], &mut outs, true);
        }
        let start = self.gain;
        let target = self.gain_target;
        let step: [f32; 3] = std::array::from_fn(|g| (target[g] - start[g]) / BLOCK as f32);
        let mut peak = 0.0f32;
        for i in 0..BLOCK {
            let g: [f32; 3] = std::array::from_fn(|k| start[k] + step[k] * (i + 1) as f32);
            let m = &self.mic_out;
            let a = m[0][i] * g[0];
            let b = m[1][i] * g[0];
            let c = m[2][i] * g[1];
            let d = m[3][i] * g[1];
            let e = m[4][i] * g[2] * MIX_CENTER;
            let l = a + c + e;
            let r = b + d + e;
            self.left[i] = l;
            self.right[i] = r;
            peak = peak.max(l.abs()).max(r.abs());
        }
        self.gain = target;
        self.last_peak = peak;
        self.frame = 0;
    }

    fn next_sample(&mut self) -> (f32, f32) {
        if self.frame >= BLOCK {
            self.render_block();
        }
        let i = self.frame;
        self.frame += 1;
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        (clean(self.left[i]), clean(self.right[i]))
    }
}

struct Retiring {
    voice: VoiceEngine,
    age: usize,
    fade: Option<(usize, usize)>,
    quiet: usize,
}

impl Retiring {
    fn for_retiring(event: Event) -> Option<Event> {
        match event {
            Event::NoteOn { velocity: 0, .. } => None,
            Event::NoteOn { note, .. } => Some(Event::KeyDown { note }),
            other => Some(other),
        }
    }

    fn push(&mut self, event: Event) {
        if let Some(event) = Self::for_retiring(event) {
            self.voice.push(event);
        }
    }
}

pub struct PhysicalPiano {
    current: Option<VoiceEngine>,
    retiring: [Option<Retiring>; SLOTS],
    retired: [Option<Box<Engine>>; 8],
    values: [f32; PARAM_COUNT],
    sample_rate: f64,
    mic_db: [f32; 3],
    mic_on: [bool; 3],
    pedals: [Option<u8>; 3],
}

impl PhysicalPiano {
    pub fn build(rate: u32, params: &BTreeMap<u32, f32>) -> Self {
        Self::make(rate, Some(params))
    }

    pub fn build_default(rate: u32) -> Self {
        Self::make(rate, None)
    }

    fn make(rate: u32, params: Option<&BTreeMap<u32, f32>>) -> Self {
        let model = model_for(params);
        let quality = quality_for(params);
        let sr = f64::from(rate.max(16_000));
        let cfg = EngineConfig {
            sample_rate: sr,
            max_block: BLOCK,
            polyphony: 96,
            model: quality.apply(&model),
            threads: 1,
            worker_init: None,
            quality,
        };
        let inst = std::sync::Arc::new(quality.instrument(&model, sr));
        let engine = Box::new(Engine::with_instrument(cfg, inst));
        let mut values = [0.0f32; PARAM_COUNT];
        for p in PARAMS {
            if let Some(slot) = values.get_mut(p.id as usize) {
                *slot = p.default;
            }
        }
        if let Some(map) = params {
            for (&id, &v) in map {
                if let Some(slot) = usize::try_from(id).ok().and_then(|i| values.get_mut(i)) {
                    if v.is_finite() {
                        *slot = parameter(id).map_or(v, |p| v.clamp(p.min, p.max));
                    }
                }
            }
        }
        let mic_db = [
            pval(params, MIC_A_GAIN),
            pval(params, MIC_B_GAIN),
            pval(params, MIC_C_GAIN),
        ];
        let mic_on = [
            pval(params, MIC_A_ON) >= 0.5,
            pval(params, MIC_B_ON) >= 0.5,
            pval(params, MIC_C_ON) >= 0.5,
        ];
        Self {
            current: Some(VoiceEngine::new(engine, params)),
            retiring: std::array::from_fn(|_| None),
            retired: std::array::from_fn(|_| None),
            values,
            sample_rate: sr,
            mic_db,
            mic_on,
            pedals: [None; 3],
        }
    }

    pub fn sample_rate(&self) -> f64 {
        self.sample_rate
    }

    fn gain_targets(&self) -> [f32; 3] {
        std::array::from_fn(|g| {
            if self.mic_on[g] {
                10.0_f32.powf(self.mic_db[g] / 20.0)
            } else {
                0.0
            }
        })
    }

    /// Applies a live-safe parameter without allocating. Structural IDs are ignored here
    /// (the loading thread rebuilds the engine for them).
    pub fn set_parameter(&mut self, id: u32, value: f32) {
        if !value.is_finite() {
            return;
        }
        let Some(p) = parameter(id) else {
            return;
        };
        if !live_parameter(id) {
            return;
        }
        let value = value.clamp(p.min, p.max);
        if let Some(slot) = self.values.get_mut(id as usize) {
            *slot = value;
        }
        let Some(cur) = self.current.as_mut() else {
            return;
        };
        match id {
            MAIN_VOLUME => cur.push(Event::Param {
                id: LiveParam::OutputGainDb,
                value,
            }),
            MIC_A_GAIN => self.mic_db[0] = value,
            MIC_B_GAIN => self.mic_db[1] = value,
            MIC_C_GAIN => self.mic_db[2] = value,
            MIC_A_ON => self.mic_on[0] = value >= 0.5,
            MIC_B_ON => self.mic_on[1] = value >= 0.5,
            MIC_C_ON => self.mic_on[2] = value >= 0.5,
            PEDAL_NOISE => cur.push(Event::Param {
                id: LiveParam::NoisePedal,
                value: 0.1472 * value / 100.0,
            }),
            KEY_NOISE => cur.push(Event::Param {
                id: LiveParam::NoiseKeybed,
                value: 0.1051 * value / 100.0,
            }),
            DAMPER_RELEASE => cur.push(Event::Param {
                id: LiveParam::NoiseDamperMass,
                value: 0.002943 * value / 100.0,
            }),
            UNA_CORDA_SHIFT => cur.push(Event::Param {
                id: LiveParam::UnaCordaShift,
                value: value / 100.0,
            }),
            HALF_BLOW => cur.push(Event::Param {
                id: LiveParam::HalfBlow,
                value: value / 100.0,
            }),
            REPETITION_TIME => cur.push(Event::Param {
                id: LiveParam::RepetitionTime,
                value,
            }),
            EQ_LOW | EQ_B1 | EQ_B2 | EQ_B3 | EQ_B4 | EQ_HIGH => {
                cur.push(Event::Param {
                    id: LiveParam::EqEnabled,
                    value: 1.0,
                });
                let band = match id {
                    EQ_LOW => LiveParam::EqLowGainDb,
                    EQ_B1 => LiveParam::EqB1GainDb,
                    EQ_B2 => LiveParam::EqB2GainDb,
                    EQ_B3 => LiveParam::EqB3GainDb,
                    EQ_B4 => LiveParam::EqB4GainDb,
                    _ => LiveParam::EqHighGainDb,
                };
                cur.push(Event::Param { id: band, value });
            }
            _ => return,
        }
        let target = self.gain_targets();
        if let Some(cur) = self.current.as_mut() {
            cur.gain_target = target;
        }
    }

    /// Adopts `old`'s playing engine as a retiring voice and carries its pedals and pending
    /// events into this engine, so active notes are not cut when structural settings rebuild.
    pub fn adopt(&mut self, old: &mut PhysicalPiano) {
        // Pedals: keep the controller values that were down and replay them to the new engine.
        self.pedals = old.pedals;
        if let Some(cur) = self.current.as_mut() {
            let mut replay = [Event::AllNotesOff; 6];
            let mut n = 0usize;
            for (i, &cc) in [64u8, 66, 67].iter().enumerate() {
                if let Some(value) = old.pedals[i] {
                    replay[n] = Event::Control { cc, value };
                    n += 1;
                }
            }
            for event in &replay[..n] {
                cur.push(*event);
            }
        }
        // Anything old queued but did not render belongs to the new engine as a strike.
        if let (Some(cur), Some(old_cur)) = (self.current.as_mut(), old.current.as_mut()) {
            for i in 0..old_cur.pending_len {
                cur.push(old_cur.pending[i]);
            }
            old_cur.pending_len = 0;
        }
        if let Some(old_cur) = old.current.take() {
            self.retire(old_cur);
        }
        for slot in &mut old.retiring {
            if let Some(r) = slot.take() {
                self.retire(r.voice);
            }
        }
        // `old.retired` is left for the off-thread drop of the old player.
    }

    fn retire(&mut self, voice: VoiceEngine) {
        let playing = self
            .retiring
            .iter()
            .flatten()
            .filter(|r| r.fade.is_none())
            .count();
        if playing >= KEEP {
            let fast = (FAST_FADE_S * self.sample_rate) as usize;
            if let Some(oldest) = self
                .retiring
                .iter_mut()
                .flatten()
                .filter(|r| r.fade.is_none())
                .max_by_key(|r| r.age)
            {
                oldest.fade = Some((fast, fast));
            }
        }
        let slot = match self.retiring.iter().position(Option::is_none) {
            Some(i) => i,
            None => {
                // Every slot is busy fading: finish the one closest to its end now.
                let i = (0..SLOTS)
                    .min_by_key(|&i| {
                        self.retiring[i]
                            .as_ref()
                            .and_then(|r| r.fade)
                            .map_or(usize::MAX, |f| f.0)
                    })
                    .unwrap_or(0);
                if let Some(r) = self.retiring[i].take() {
                    self.retired_box(r.voice.engine);
                }
                i
            }
        };
        self.retiring[slot] = Some(Retiring {
            voice,
            age: 0,
            fade: None,
            quiet: 0,
        });
    }

    /// Parks a finished engine box for the UI-thread drop (never frees on the audio thread).
    fn retired_box(&mut self, engine: Box<Engine>) {
        if let Some(slot) = self.retired.iter_mut().find(|s| s.is_none()) {
            *slot = Some(engine);
        } else {
            // Unreachable while `flush` runs every sample; keep it out of the audio thread's
            // deallocator by parking it in the last slot (the old box leaves via the sink).
            self.retired[7] = Some(engine);
        }
    }

    /// Moves finished engines into `out` for the caller to push off-thread.
    pub fn drain_retired(&mut self, out: &mut [Option<Box<Engine>>]) {
        for dst in out.iter_mut() {
            if dst.is_some() {
                continue;
            }
            let Some(src) = self.retired.iter_mut().find(|s| s.is_some()) else {
                break;
            };
            *dst = src.take();
        }
    }

    pub fn requeue_retired(&mut self, engine: Box<Engine>) {
        if let Some(slot) = self.retired.iter_mut().find(|s| s.is_none()) {
            *slot = Some(engine);
        }
    }

    pub fn note_on(&mut self, pitch: u8, velocity: u8) {
        let pitch = pitch.min(127);
        let velocity = velocity.clamp(1, 127);
        if let Some(cur) = self.current.as_mut() {
            cur.push(Event::NoteOn {
                note: pitch,
                velocity,
            });
        }
        for r in self.retiring.iter_mut().flatten() {
            r.push(Event::NoteOn {
                note: pitch,
                velocity,
            });
        }
    }

    pub fn note_off(&mut self, pitch: u8) {
        let pitch = pitch.min(127);
        let event = Event::NoteOff {
            note: pitch,
            velocity: 64,
        };
        if let Some(cur) = self.current.as_mut() {
            cur.push(event);
        }
        for r in self.retiring.iter_mut().flatten() {
            r.push(event);
        }
    }

    pub fn control(&mut self, number: u8, value: u16) {
        let event = match number {
            64 | 66 | 67 => {
                let v = value.min(127) as u8;
                if let Some(i) = [64u8, 66, 67].iter().position(|&c| c == number) {
                    self.pedals[i] = Some(v);
                }
                Event::Control {
                    cc: number,
                    value: v,
                }
            }
            120 | 123 => Event::AllNotesOff,
            _ => return,
        };
        if let Some(cur) = self.current.as_mut() {
            cur.push(event);
        }
        for r in self.retiring.iter_mut().flatten() {
            r.push(event);
        }
    }

    pub fn all_notes_off(&mut self) {
        if let Some(cur) = self.current.as_mut() {
            cur.push(Event::AllNotesOff);
        }
        for r in self.retiring.iter_mut().flatten() {
            r.push(Event::AllNotesOff);
        }
    }

    pub fn render(&mut self) -> (f32, f32) {
        let (mut l, mut r) = match self.current.as_mut() {
            Some(cur) => cur.next_sample(),
            None => (0.0, 0.0),
        };
        let len = BLOCK;
        let quiet_after = (QUIET_S * self.sample_rate) as usize;
        let retire_after = (RETIRE_AFTER_S * self.sample_rate) as usize;
        let fade_len = (FADE_S * self.sample_rate) as usize;
        let mut finished = [false; SLOTS];
        for (i, slot) in self.retiring.iter_mut().enumerate() {
            let Some(ret) = slot.as_mut() else { continue };
            let was_block_start = ret.voice.frame >= BLOCK;
            let (rl, rr) = ret.voice.next_sample();
            let block_rendered = was_block_start && ret.voice.frame == 1;
            let g = match ret.fade.as_mut() {
                Some((left_n, total)) => {
                    let gain = if *total > 0 {
                        *left_n as f32 / *total as f32
                    } else {
                        0.0
                    };
                    if *left_n > 0 {
                        *left_n -= 1;
                    }
                    if *left_n == 0 {
                        finished[i] = true;
                    }
                    gain
                }
                None => 1.0,
            };
            l += rl * g;
            r += rr * g;
            if ret.fade.is_none() {
                ret.age += 1;
                // Quiet detection uses the block that just completed, sampled once per block.
                if block_rendered {
                    if ret.voice.last_peak < QUIET_LEVEL && ret.voice.engine.sounding_voices() == 0
                    {
                        ret.quiet += len;
                    } else {
                        ret.quiet = 0;
                    }
                }
                if ret.age >= retire_after {
                    ret.fade = Some((fade_len, fade_len));
                }
                if ret.quiet >= quiet_after {
                    finished[i] = true;
                }
            }
        }
        for i in 0..SLOTS {
            if finished[i] {
                if let Some(ret) = self.retiring[i].take() {
                    self.retired_box(ret.voice.engine);
                }
            }
        }
        let clean = |v: f32| if v.is_finite() { v } else { 0.0 };
        (clean(l), clean(r))
    }
}

impl Plugin for PhysicalPiano {
    fn params(&self) -> &[Param] {
        PARAMS
    }

    fn get(&self, id: u32) -> f32 {
        self.values
            .get(id as usize)
            .copied()
            .unwrap_or_else(|| parameter(id).map_or(0.0, |p| p.default))
    }

    fn set(&mut self, id: u32, value: f32) {
        self.set_parameter(id, value);
    }

    fn reset(&mut self) {
        self.all_notes_off();
    }
}

impl Instrument for PhysicalPiano {
    fn note_on(&mut self, pitch: u8, velocity: u8) {
        PhysicalPiano::note_on(self, pitch, velocity);
    }

    fn note_off(&mut self, pitch: u8) {
        PhysicalPiano::note_off(self, pitch);
    }

    fn controller(&mut self, cc: u8, value: u8) {
        PhysicalPiano::control(self, cc, u16::from(value));
    }

    fn render(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (x, y) = PhysicalPiano::render(self);
            *l += x;
            *r += y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_piano_renders_without_allocating() {
        let mut piano = PhysicalPiano::build_default(48_000);
        let peak = assert_no_alloc::assert_no_alloc(|| {
            piano.set_parameter(PRESET, 0.0);
            piano.note_on(60, 100);
            piano.control(64, 127);
            piano.control(66, 64);
            piano.control(67, 100);
            piano.set_parameter(MAIN_VOLUME, -6.0);
            piano.set_parameter(MIC_A_GAIN, -3.0);
            piano.set_parameter(MIC_B_ON, 0.0);
            piano.set_parameter(EQ_B2, 3.0);
            let mut peak = 0.0f32;
            for _ in 0..8192 {
                let (l, r) = piano.render();
                peak = peak.max(l.abs()).max(r.abs());
            }
            piano.note_off(60);
            piano.all_notes_off();
            peak
        });
        assert!(peak > 1e-4 && peak.is_finite());
    }

    #[test]
    fn physical_piano_parameters_have_distinct_ids() {
        for (i, p) in PARAMS.iter().enumerate() {
            assert_eq!(p.id as usize, i);
        }
        assert!(live_parameter(MAIN_VOLUME));
        assert!(!live_parameter(FELT_HAMMER));
    }

    #[test]
    fn physical_piano_adopts_old_engine_without_cutting_notes() {
        let mut old = PhysicalPiano::build(48_000, &BTreeMap::new());
        old.note_on(60, 110);
        let mut energy = 0.0f32;
        for _ in 0..2048 {
            let (l, r) = old.render();
            energy += l * l + r * r;
        }
        assert!(energy > 0.0);
        let mut new = PhysicalPiano::build(48_000, &BTreeMap::from([(FELT_HAMMER, 120.0)]));
        new.adopt(&mut old);
        let mut peak = 0.0f32;
        for _ in 0..2048 {
            let (l, r) = new.render();
            peak = peak.max(l.abs()).max(r.abs());
        }
        assert!(peak > 1e-4);
    }
}
