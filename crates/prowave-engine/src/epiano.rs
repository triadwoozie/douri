//! Electric Piano: a modelled reed piano built on the OpenWurli reed model, as a track instrument
//! (Logic Pro equivalent: the Vintage Electric Piano, reed model).
//!
//! The DSP is a port of the OpenWurli plug-in (`crates/openwurli-dsp`, GPL-3.0, Copyright (C)
//! OpenWurli contributors; <https://github.com/hal0zer0/openwurli>). Its stages and the tables
//! come from that project: the reed's seven bending modes with a tip-mass cantilever, the
//! hammer's felt dwell and onset ramp, the electrostatic pickup whose capacitance-versus-position
//! law is a 2D field solve, quadratic air drag on the fundamental, the progressive damper, and
//! the register scaling that levels the keyboard. The preamp, tremolo and speaker are this
//! project's own stages; the port is the reed, the hammer, the pickup and the levelling.
//!
//! 1. **Reed:** a struck steel reed is a cantilever beam with a solder tip mass, so it rings in
//!    seven modes whose frequencies are not harmonic. A soft blow is dulled more than a hard one
//!    (the felt's contact dwell filters the upper modes), and the modes start with a short ramp.
//! 2. **Pickup:** the reed swings in an electrostatic pickup; its capacitance rises with how far
//!    the reed enters the finger band, and the charge that injects into the nearly linear plate
//!    network makes the harmonics. Its corner is at 880 Hz, so the bass is rich and the treble
//!    thin, as on the instrument.
//! 3. **Preamp:** a share of the pickup signal goes through an asymmetric saturator whose drive
//!    is the Bark dial, and the tremolo moves that drive, so it changes the timbre as well as the
//!    volume.
//! 4. **Speaker:** a small cabinet: a 30 Hz high pass, a 5.5 kHz low pass, mild odd and even
//!    harmonics and a slow thermal compression.
//!
//! Everything runs on the audio thread without allocating: a fixed array of voices, each with
//! seven quadrature oscillators and a handful of one-pole filters, and constant-size tables.
//!
//! The Mechanics dial adds a fixed pool of key/action and damper noise events; every reed also
//! carries a deterministic per-key tuning, brightness and level spread, and low notes bend sharp
//! on hard blows.

use std::f32::consts::TAU;

use crate::epiano_laws;

/// Number of notes that can sound at once; a new note steals the oldest.
pub const VOICES: usize = 32;
/// Reed modes per note (the OpenWurli model's seven).
pub const MODES: usize = 7;
/// Number of dials.
pub const PARAMS: usize = 10;

/// Dial numbers.
pub mod dial {
    /// Tremolo depth, 0 to 1 (0: off).
    pub const TREMOLO_DEPTH: usize = 0;
    /// Tremolo speed in Hz.
    pub const TREMOLO_RATE: usize = 1;
    /// How hard the pickup and preamp are driven, 0 to 1: the bark.
    pub const BARK: usize = 2;
    /// The speaker's tone, 0 (dark) to 1 (bright).
    pub const TONE: usize = 3;
    /// How long notes ring, as a multiple of the normal time (0.5 to 2).
    pub const DECAY: usize = 4;
    /// Output level in dB.
    pub const LEVEL: usize = 5;
    /// How hard the felt hammers are, 0 (soft) to 1 (hard): a harder hammer is brighter.
    pub const HAMMER: usize = 6;
    /// Where the virtual microphone sits across the cone: 0 (edge) to 1 (centre).
    pub const MIC: usize = 7;
    /// How far the virtual microphone is from the cone: 0 (close) to 1 (far).
    pub const MIC_DISTANCE: usize = 8;
    /// Key/action and damper mechanical noise, 0 (clean) to 1 (prominent).
    pub const MECHANICS: usize = 9;
}

/// One dial: name, least, most, start value, unit.
#[derive(Clone, Copy, Debug)]
pub struct DialInfo {
    pub name: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub unit: &'static str,
}

/// The dials, in the order of [`dial`].
pub const DIALS: [DialInfo; PARAMS] = [
    DialInfo {
        name: "Tremolo",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
    },
    DialInfo {
        name: "Tremolo Rate",
        min: 1.0,
        max: 10.0,
        default: 5.5,
        unit: "Hz",
    },
    DialInfo {
        name: "Bark",
        min: 0.0,
        max: 1.0,
        default: 0.5,
        unit: "",
    },
    DialInfo {
        name: "Tone",
        min: 0.0,
        max: 1.0,
        default: 0.6,
        unit: "",
    },
    DialInfo {
        name: "Decay",
        min: 0.5,
        max: 2.0,
        default: 1.0,
        unit: "x",
    },
    DialInfo {
        name: "Level",
        min: -12.0,
        max: 6.0,
        default: 0.0,
        unit: "dB",
    },
    DialInfo {
        name: "Hammer",
        min: 0.0,
        max: 1.0,
        default: 0.5,
        unit: "",
    },
    DialInfo {
        name: "Mic",
        min: 0.0,
        max: 1.0,
        default: 0.5,
        unit: "",
    },
    DialInfo {
        name: "Mic Distance",
        min: 0.0,
        max: 1.0,
        default: 0.0,
        unit: "",
    },
    DialInfo {
        name: "Mechanics",
        min: 0.0,
        max: 1.0,
        default: 0.3,
        unit: "",
    },
];

/// The start values of all dials.
pub fn defaults() -> [f32; PARAMS] {
    let mut v = [0.0; PARAMS];
    for (slot, d) in v.iter_mut().zip(DIALS) {
        *slot = d.default;
    }
    v
}

/// `values` with each dial put into its range (not finite: its start value).
pub fn clamp(values: [f32; PARAMS]) -> [f32; PARAMS] {
    let mut v = [0.0; PARAMS];
    for ((slot, d), x) in v.iter_mut().zip(DIALS).zip(values) {
        *slot = if x.is_finite() {
            x.clamp(d.min, d.max)
        } else {
            d.default
        };
    }
    v
}

// ─── The model's tables (from OpenWurli's `tables.rs`) ────────────────────────────────────────

/// Base amplitude of each mode, calibrated there against recordings of the instrument.
const BASE_MODE_AMPLITUDES: [f32; MODES] = [1.0, 0.005, 0.0035, 0.0018, 0.0011, 0.0007, 0.0005];
/// Cantilever eigenvalues by tip-mass ratio, from the beam equation.
const EIGENVALUES: [(f32, [f32; MODES]); 8] = [
    (
        0.00,
        [1.8751, 4.6941, 7.8548, 10.9955, 14.1372, 17.2788, 20.4204],
    ),
    (
        0.01,
        [1.8584, 4.6849, 7.8504, 10.9930, 14.1356, 17.2776, 20.4195],
    ),
    (
        0.05,
        [1.7920, 4.6477, 7.8316, 10.9830, 14.1288, 17.2726, 20.4158],
    ),
    (
        0.10,
        [1.7227, 4.6024, 7.8077, 10.9700, 14.1198, 17.2660, 20.4110],
    ),
    (
        0.15,
        [1.6625, 4.5618, 7.7859, 10.9580, 14.1114, 17.2598, 20.4065],
    ),
    (
        0.20,
        [1.6097, 4.5254, 7.7659, 10.9470, 14.1036, 17.2540, 20.4023],
    ),
    (
        0.30,
        [1.5201, 4.4620, 7.7310, 10.9280, 14.0894, 17.2434, 20.3946],
    ),
    (
        0.50,
        [1.3853, 4.3601, 7.6745, 10.8970, 14.0650, 17.2252, 20.3814],
    ),
];
/// The provisional swing at the pickup for a hard blow, mm, by note: `(midi, central)`.
const SWING_MM: [(u8, f32); 24] = [
    (33, 2.46),
    (36, 2.44),
    (39, 2.40),
    (42, 2.33),
    (45, 2.23),
    (48, 2.25),
    (51, 2.05),
    (52, 1.98),
    (53, 1.16),
    (54, 1.16),
    (57, 1.14),
    (60, 1.11),
    (63, 1.06),
    (66, 0.99),
    (69, 0.90),
    (72, 0.77),
    (75, 0.67),
    (78, 0.57),
    (81, 0.48),
    (84, 0.42),
    (87, 0.35),
    (90, 0.30),
    (93, 0.25),
    (96, 0.21),
];
/// Quadratic air drag on the fundamental, dB/s per mm of swing, by note.
const AIR_DRAG_DB_PER_MM: [(u8, f32); 24] = [
    (33, 0.259),
    (36, 0.356),
    (39, 0.485),
    (42, 0.651),
    (45, 0.863),
    (48, 1.125),
    (51, 1.417),
    (52, 1.519),
    (53, 0.664),
    (54, 0.756),
    (57, 1.114),
    (60, 1.633),
    (63, 2.381),
    (66, 3.446),
    (69, 4.863),
    (72, 5.921),
    (75, 7.116),
    (78, 8.562),
    (81, 10.32),
    (84, 12.45),
    (87, 15.05),
    (90, 18.24),
    (93, 22.16),
    (96, 27.02),
];
/// Level trim by register, dB, so the keyboard is even.
const REGISTER_TRIM_DB: [(f32, f32); 13] = [
    (36.0, -2.6),
    (40.0, -0.2),
    (44.0, -1.6),
    (48.0, 1.3),
    (52.0, 0.5),
    (56.0, -2.0),
    (60.0, 0.0),
    (64.0, 0.7),
    (68.0, 0.8),
    (72.0, -0.6),
    (76.0, 1.4),
    (80.0, 2.1),
    (84.0, 3.6),
];
/// Last reed of the bass section; the tables never interpolate across it.
const BASS_TOP_MIDI: u8 = 52;
/// The pickup's small-signal corner, Hz.
const PICKUP_FC: f32 = 880.5;
/// Polarising voltage and the moving reed's share of the plate node.
const V_POLARIZING: f32 = 147.0;
const C_REED0: f32 = 3.0e-12;
const C_TOTAL: f32 = 240.0e-12;
/// The pickup's high-frequency gain, `V_pol * C_REED0 / C_TOTAL`.
const PICKUP_SENSITIVITY: f32 = V_POLARIZING * C_REED0 / C_TOTAL;
/// How much of the plate node the moving reed modulates.
const C_REED_RATIO: f32 = C_REED0 / C_TOTAL;
/// Treble balance of the levelling, dB per semitone above C4.
const VOICING_SLOPE: f32 = -0.04;
/// The gain from the pickup's output to this preamp's input: the instrument's own preamp and
/// power amp, which the reference model leaves to its host. It puts a normal note in the
/// preamp's soft region, so the Bark dial and a hard blow can push it into saturation.
const STAGE_GAIN: f32 = 12.0;
/// The speaker cabinet's high pass and low pass, Hz and Q.
const SPEAKER_HP_HZ: f32 = 30.0;
const SPEAKER_LP_HZ: f32 = 5_500.0;
/// The pickup's one-pole, in the deformed (Bark) part of the preamp.
const BARK_HP_HZ: f32 = 180.0;

/// The pickup law of a keyboard section (0: reeds 1-14, 1: 15-20, 2: 21-42, 3: 43-64).
#[inline]
fn law_for_section(section: usize) -> &'static epiano_laws::Law {
    match section {
        0 => &epiano_laws::R01_14,
        1 => &epiano_laws::R15_20,
        2 => &epiano_laws::R21_42,
        _ => &epiano_laws::R43_64,
    }
}

/// The frequency of a note, Hz (A 440).
fn note_hz(key: u8) -> f32 {
    440.0 * 2.0_f32.powf((f32::from(key) - 69.0) / 12.0)
}

/// A deterministic value in [0, 1) for a note and a seed: each reed differs a little.
fn hash01(key: u8, seed: u32) -> f32 {
    let mut h = 2_166_136_261u32;
    h ^= u32::from(key);
    h = h.wrapping_mul(16_777_619);
    h ^= seed;
    h = h.wrapping_mul(16_777_619);
    h ^= h >> 16;
    h = h.wrapping_mul(2_654_435_769);
    (h & 0x00FF_FFFF) as f32 / 16_777_216.0
}

/// Linear-in-log interpolation of a per-note table on one side of the bass/treble break.
fn log_interp(key: u8, table: &[(u8, f32)]) -> f32 {
    let bass = key <= BASS_TOP_MIDI;
    let mut prev: Option<(u8, f32)> = None;
    for &(k, v) in table.iter().filter(|k| (k.0 <= BASS_TOP_MIDI) == bass) {
        if k >= key {
            return match prev {
                Some((pk, pv)) if k > key => {
                    let t = f32::from(key - pk) / f32::from(k - pk);
                    (pv.ln() * (1.0 - t) + v.ln() * t).exp()
                }
                _ => v,
            };
        }
        prev = Some((k, v));
    }
    prev.map_or(1.0, |p| p.1)
}

/// Linear interpolation of a float table.
fn lin_interp(key: f32, table: &[(f32, f32)]) -> f32 {
    let mut prev: Option<(f32, f32)> = None;
    for &(k, v) in table {
        if k >= key {
            return match prev {
                Some((pk, pv)) if k > key => pv + (v - pv) * (key - pk) / (k - pk),
                _ => v,
            };
        }
        prev = Some((k, v));
    }
    prev.map_or(0.0, |p| p.1)
}

/// The tip-mass ratio for a note (solder on the reed).
fn tip_mass(key: u8) -> f32 {
    lin_interp(
        f32::from(key),
        &[
            (33.0, 0.10),
            (52.0, 0.0),
            (62.0, 0.0),
            (74.0, 0.02),
            (96.0, 0.01),
        ],
    )
}

/// Mode frequency ratios: the beam's eigenvalues squared over the fundamental's.
fn mode_ratios(key: u8) -> [f32; MODES] {
    let mu = tip_mass(key).clamp(0.0, 0.5);
    let mut lo = 0;
    for (i, row) in EIGENVALUES.iter().enumerate() {
        if row.0 <= mu {
            lo = i;
        }
    }
    let hi = (lo + 1).min(EIGENVALUES.len() - 1);
    let (mlo, blo) = (EIGENVALUES[lo].0, EIGENVALUES[lo].1);
    let (mhi, bhi) = (EIGENVALUES[hi].0, EIGENVALUES[hi].1);
    let t = if mhi > mlo {
        (mu - mlo) / (mhi - mlo)
    } else {
        0.0
    };
    let b: [f32; MODES] = std::array::from_fn(|i| blo[i] + t * (bhi[i] - blo[i]));
    let b1 = b[0] * b[0];
    b.map(|x| x * x / b1)
}

/// Reed length, mm, for a note.
fn reed_len_mm(key: u8) -> f32 {
    let n = (f32::from(key) - 32.0).clamp(1.0, 64.0);
    let inches = if n <= 20.0 {
        3.0 - n / 20.0
    } else {
        2.0 - (n - 20.0) / 44.0
    };
    inches * 25.4
}

/// A cantilever mode shape under a tip mass, at `x` of the reed's length.
fn mode_shape(beta: f32, x: f32) -> f32 {
    let sigma = (beta.cosh() + beta.cos()) / (beta.sinh() + beta.sin());
    let bx = beta * x;
    bx.cosh() - bx.cos() - sigma * (bx.sinh() - bx.sin())
}

/// How much less the pickup senses each mode, relative to the fundamental (the plate is short).
fn spatial_coupling(key: u8) -> [f32; MODES] {
    let ratios = mode_ratios(key);
    let beta: [f32; MODES] = ratios.map(f32::sqrt);
    let ell = (6.0 / reed_len_mm(key)).clamp(0.0, 1.0);
    let start = 1.0 - ell;
    let mut raw = [0.0f32; MODES];
    for (m, &b) in beta.iter().enumerate() {
        let tip = mode_shape(b, 1.0);
        if tip.abs() < 1e-30 || ell < 1e-12 {
            raw[m] = 1.0;
            continue;
        }
        // Simpson's rule over the plate's length.
        let h = ell / 32.0;
        let mut sum = mode_shape(b, start) + tip;
        for j in 1..32 {
            let coeff = if j % 2 == 1 { 4.0 } else { 2.0 };
            sum += coeff * mode_shape(b, start + j as f32 * h);
        }
        raw[m] = ((sum * h / 3.0) / (ell * tip)).abs().clamp(0.0, 1.0);
    }
    let k1 = raw[0];
    if k1 > 1e-30 {
        raw.map(|k| (k / k1).clamp(0.0, 1.0))
    } else {
        [1.0; MODES]
    }
}

/// The felt's contact with the reed, in seconds, for a velocity (0 soft to 1 hard) and note.
fn dwell_time(velocity: f32, hz: f32, contact: f32) -> f32 {
    ((0.75 + 0.25 * (1.0 - velocity)) * contact / hz).clamp(0.0003, 0.020)
}

/// How much a firm blow starts each mode with: soft blows are dulled more by the long contact.
fn dwell_attenuation(velocity: f32, hz: f32, ratios: &[f32; MODES], contact: f32) -> [f32; MODES] {
    let t = dwell_time(velocity, hz, contact);
    let mut atten: [f32; MODES] =
        std::array::from_fn(|i| (-(hz * ratios[i] * t).powi(2) / 128.0).exp());
    let a0 = atten[0];
    if a0 > 1e-30 {
        for a in &mut atten {
            *a /= a0;
        }
    }
    atten
}

/// How long the reed takes to reach full swing after the hammer, in seconds.
fn onset_time(velocity: f32, hz: f32, contact: f32) -> f32 {
    ((1.0 + (1.0 - velocity)) * contact / hz).max(0.002)
}

/// The sigmoid the velocity goes through before it scales the reed.
fn velocity_scurve(v: f32) -> f32 {
    let k = 1.5;
    let s = 1.0 / (1.0 + (-k * (v - 0.5)).exp());
    let s0 = 1.0 / (1.0 + (k * 0.5).exp());
    let s1 = 1.0 / (1.0 + (-k * 0.5).exp());
    (s - s0) / (s1 - s0)
}

/// The dynamic range of a note: wide in the middle, narrow at the ends.
fn velocity_exponent(key: u8) -> f32 {
    let m = f32::from(key);
    let t = (-0.5 * ((m - 62.0) / 15.0).powi(2)).exp();
    let min = if m < 62.0 { 0.55 } else { 1.3 };
    min + t * (1.7 - min)
}

/// The fundamental's decay, dB/s.
fn fundamental_decay(key: u8) -> f32 {
    (0.005 * note_hz(key).powf(1.22)).max(3.0)
}

/// The swing a hard blow gives the reed at the pickup, mm.
fn swing_mm(key: u8) -> f32 {
    log_interp(key, &SWING_MM).max(0.02)
}

/// The pickup's own loudness at a velocity for a note (its harmonic sum through the pickup's
/// high pass), so the keyboard is levelled and the level follows the drive.
fn pickup_level(key: u8, velocity: f32, felt: f32) -> f32 {
    let law = epiano_laws::for_note(key);
    let rest = epiano_laws::eval(law, -epiano_laws::REST_OFFSET_MM);
    let sign = epiano_laws::band_sign(key);
    let amp = swing_mm(key) * felt * velocity_scurve(velocity).powf(velocity_exponent(key));
    let f0 = note_hz(key);
    let mut sum = 0.0f32;
    for n in 1..=8u32 {
        let (mut re, mut im) = (0.0f32, 0.0f32);
        for i in 0..64usize {
            let phase = TAU * i as f32 / 64.0;
            let source =
                epiano_laws::eval(law, sign * amp * phase.sin() - epiano_laws::REST_OFFSET_MM)
                    - rest;
            let p = TAU * (n * i as u32) as f32 / 64.0;
            re += source * p.cos();
            im -= source * p.sin();
        }
        let c = 2.0 * (re * re + im * im).sqrt() / 64.0;
        let nf = n as f32 * f0;
        let hp = nf / (nf * nf + PICKUP_FC * PICKUP_FC).sqrt();
        sum += (c * hp) * (c * hp);
    }
    sum.sqrt().max(1e-9)
}

// ─── Voices ──────────────────────────────────────────────────────────────────────────────────

/// One damped quadrature oscillator, with its own envelope.
#[derive(Clone, Copy)]
struct Mode {
    /// Sine and cosine of the phase, turned every sample.
    s: f32,
    c: f32,
    cos_inc: f32,
    sin_inc: f32,
    amplitude: f32,
    decay: f32,
    envelope: f32,
    damper_rate: f32,
    damper_mult: f32,
}

impl Mode {
    const IDLE: Mode = Mode {
        s: 0.0,
        c: 1.0,
        cos_inc: 1.0,
        sin_inc: 0.0,
        amplitude: 0.0,
        decay: 1.0,
        envelope: 1.0,
        damper_rate: 0.0,
        damper_mult: 1.0,
    };
}

/// The pickup: its incoming charge, the plate node's deformation and its one-pole lag.
#[derive(Clone, Copy)]
struct Pickup {
    /// The lagged plate voltage, in normalised units.
    w: f32,
    /// The reed's charge last sample.
    s_prev: f32,
    /// `1 + C_REED_RATIO * s` last sample.
    m_prev: f32,
    /// The trapezoidal coefficient, `pi * f_c / rate`.
    beta: f32,
    /// `band_sign * swing` in mm.
    scale: f32,
    /// The charged capacitance with the reed at rest.
    rest: f32,
    /// Which law this reed uses (0-3).
    section: usize,
}

impl Pickup {
    const IDLE: Pickup = Pickup {
        w: 0.0,
        s_prev: 0.0,
        m_prev: 1.0,
        beta: 0.0,
        scale: 0.0,
        rest: 0.0,
        section: 2,
    };
}

#[derive(Clone, Copy)]
struct Voice {
    active: bool,
    released: bool,
    key: u8,
    /// Samples since the note began, for stealing the oldest.
    age: u32,
    modes: [Mode; MODES],
    /// Samples of the onset ramp, the ramp's step and how far through it the voice is.
    ramp_len: u32,
    ramp_inc: f32,
    ramp_sample: u32,
    ramp_exp: f32,
    /// The damper: whether it is falling, how fast it comes in and how far through it is.
    damping: bool,
    damper_ramp: f32,
    damper_count: f32,
    damper_ramp_done: bool,
    /// The air drag on the fundamental.
    drag: f32,
    pickup: Pickup,
    /// The levelling gain of this note.
    gain: f32,
    /// A cheap level estimate, to know when the voice is over.
    level: f32,
    level_decay: f32,
}

impl Voice {
    const IDLE: Voice = Voice {
        active: false,
        released: false,
        key: 0,
        age: 0,
        modes: [Mode::IDLE; MODES],
        ramp_len: 0,
        ramp_inc: 0.0,
        ramp_sample: 0,
        ramp_exp: 1.0,
        damping: false,
        damper_ramp: 0.0,
        damper_count: 0.0,
        damper_ramp_done: false,
        drag: 0.0,
        pickup: Pickup::IDLE,
        gain: 1.0,
        level: 0.0,
        level_decay: 1.0,
    };
}

/// A one-pole low pass, and its high pass complement.
#[derive(Clone, Copy, Default)]
struct OnePole {
    lp: f32,
}

impl OnePole {
    #[inline]
    fn low(&mut self, x: f32, k: f32) -> f32 {
        self.lp += (x - self.lp) * k;
        self.lp
    }
    #[inline]
    fn high(&mut self, x: f32, k: f32) -> f32 {
        x - self.low(x, k)
    }
}

/// The one-pole coefficient for a corner of `hz` at `sr`.
fn corner(hz: f32, sr: f32) -> f32 {
    1.0 - (-TAU * hz.min(sr * 0.45) / sr).exp()
}

/// One biquad, transposed direct form II.
#[derive(Clone, Copy)]
struct Biquad {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Biquad {
    /// A low or high pass with corner `hz` and quality `q` (RBJ's cookbook).
    fn pass(high: bool, hz: f32, q: f32, sr: f32) -> Self {
        let w = TAU * hz.clamp(10.0, sr * 0.49) / sr;
        let (sn, cs) = (w.sin(), w.cos());
        let alpha = sn / (2.0 * q.max(0.05));
        let a0 = 1.0 + alpha;
        let (b0, b1, b2) = if high {
            ((1.0 + cs) * 0.5, -(1.0 + cs), (1.0 + cs) * 0.5)
        } else {
            ((1.0 - cs) * 0.5, 1.0 - cs, (1.0 - cs) * 0.5)
        };
        Self {
            b0: b0 / a0,
            b1: b1 / a0,
            b2: b2 / a0,
            a1: -2.0 * cs / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    /// This filter's coefficients with another's, keeping the state (a moving knob does not click).
    fn retuned(self, n: Biquad) -> Self {
        Biquad {
            z1: self.z1,
            z2: self.z2,
            ..n
        }
    }

    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

/// ln(cosh(u)), the antiderivative of tanh, without overflow.
#[inline]
fn ln_cosh(u: f32) -> f32 {
    let a = u.abs();
    a + (1.0 + (-2.0 * a).exp()).ln() - std::f32::consts::LN_2
}

/// The asymmetry of the preamp.
const BIAS: f32 = 0.12;

/// One mechanical noise event: key/action click or damper thump.
#[derive(Clone, Copy)]
struct MechEvent {
    env: f32,
    decay: f32,
    /// 0: key/action click, 1: damper thud.
    kind: u8,
    active: bool,
}

impl MechEvent {
    const IDLE: MechEvent = MechEvent {
        env: 0.0,
        decay: 1.0,
        kind: 0,
        active: false,
    };
}

/// How many overlapping mechanical noise events can sound.
const MECH_EVENTS: usize = 8;

/// The electric piano: 32 reeds and the chain after them. Make it off the audio thread with
/// [`EPiano::new`]; the audio thread calls only the other methods, which never allocate.
pub struct EPiano {
    sr: f32,
    params: [f32; PARAMS],
    voices: [Voice; VOICES],
    lfo: f32,
    /// The pickup's own one-pole (the deformed part's high pass).
    pickup_hp: OnePole,
    k_pickup: f32,
    /// The preamp's saturation memory (antiderivative anti-aliasing) and its DC blocker.
    u1: f32,
    f1: f32,
    dc_in: f32,
    dc_out: f32,
    /// The speaker.
    speaker_hp: Biquad,
    speaker_lp: Biquad,
    kabinet_lp: OnePole,
    k_kabinet: f32,
    thermal: f32,
    thermal_alpha: f32,
    level_gain: f32,
    /// Cached dial-derived values: how much the floor is driven, the Bark drive and the mic.
    bark: f32,
    tone: f32,
    mic: f32,
    mic_distance: f32,
    /// The Mechanics dial.
    mechanics: f32,
    /// Fixed pool of key/action and damper noise events.
    mech_events: [MechEvent; MECH_EVENTS],
    /// Deterministic PRNG for the mechanical noise floor.
    noise_state: u32,
    /// Two one-pole filtered noise sources: one bright click, one dull damper thud.
    click_lp: f32,
    click_hp: f32,
    thud_lp: f32,
}

impl EPiano {
    /// A piano at `sample_rate` Hz with the dials at `params`. Allocation free, but call it off
    /// the audio thread all the same (it is made with the other instruments).
    pub fn new(sample_rate: f32, params: [f32; PARAMS]) -> Self {
        let sr = if sample_rate.is_finite() {
            sample_rate.clamp(8_000.0, 384_000.0)
        } else {
            48_000.0
        };
        let mut p = Self {
            sr,
            params: defaults(),
            voices: [Voice::IDLE; VOICES],
            lfo: 0.0,
            pickup_hp: OnePole::default(),
            k_pickup: corner(BARK_HP_HZ, sr),
            u1: BIAS,
            f1: ln_cosh(BIAS),
            dc_in: 0.0,
            dc_out: 0.0,
            speaker_hp: Biquad::pass(true, SPEAKER_HP_HZ, 0.75, sr),
            speaker_lp: Biquad::pass(false, SPEAKER_LP_HZ, 0.707, sr),
            kabinet_lp: OnePole::default(),
            k_kabinet: corner(9_000.0, sr),
            thermal: 0.0,
            thermal_alpha: 1.0 / (5.0 * sr),
            level_gain: 1.0,
            bark: 0.5,
            tone: 0.6,
            mic: 0.5,
            mic_distance: 0.0,
            mechanics: 0.3,
            mech_events: [MechEvent::IDLE; MECH_EVENTS],
            noise_state: 0x9E37_79B9,
            click_lp: 0.0,
            click_hp: 0.0,
            thud_lp: 0.0,
        };
        p.set_params(params);
        p
    }

    /// New dial values (put into range). Allocation free: dials can move while notes ring.
    pub fn set_params(&mut self, params: [f32; PARAMS]) {
        self.params = clamp(params);
        self.level_gain = 10f32.powf(self.params[dial::LEVEL] / 20.0);
        self.bark = self.params[dial::BARK];
        self.tone = self.params[dial::TONE];
        self.mic = self.params[dial::MIC];
        self.mic_distance = self.params[dial::MIC_DISTANCE];
        self.mechanics = self.params[dial::MECHANICS];
        // The tone dial opens the cabinet's low pass from 1.2 kHz to 9 kHz.
        let lp = (1_200.0 + 7_800.0 * self.tone) * (1.0 - 0.5 * self.mic_distance);
        self.k_kabinet = corner(lp, self.sr);
        // Towards the cone's centre the microphone hears more top; farther, less of it.
        let top = (self.mic - 0.5) * 2.0;
        self.speaker_lp = self.speaker_lp.retuned(Biquad::pass(
            false,
            SPEAKER_LP_HZ + 1_800.0 * top,
            0.707,
            self.sr,
        ));
        self.speaker_hp = self
            .speaker_hp
            .retuned(Biquad::pass(true, SPEAKER_HP_HZ, 0.75, self.sr));
    }

    /// The dial values now.
    pub fn params(&self) -> [f32; PARAMS] {
        self.params
    }

    /// Starts a mechanical noise event in the fixed pool.
    fn trigger_mech(&mut self, env: f32, decay_s: f32, kind: u8) {
        let decay = (-1.0 / (decay_s.max(1e-4) * self.sr)).exp();
        let slot = self
            .mech_events
            .iter()
            .position(|e| !e.active || e.env < 0.002)
            .or_else(|| {
                self.mech_events
                    .iter()
                    .enumerate()
                    .min_by(|a, b| a.1.env.total_cmp(&b.1.env))
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        self.mech_events[slot] = MechEvent {
            env: env.max(0.0),
            decay,
            kind,
            active: env > 0.0,
        };
    }

    /// Starts `key` (MIDI note number) at `velocity` (1 to 127; 0 counts as 1).
    pub fn note_on(&mut self, key: u8, velocity: u8) {
        let key = key.min(127);
        let v = (f32::from(velocity.clamp(1, 127)) / 127.0).clamp(0.0, 1.0);
        // The same key again restarts its reed; else a free voice; else the oldest.
        let slot = self
            .voices
            .iter()
            .position(|x| x.active && x.key == key)
            .or_else(|| self.voices.iter().position(|x| !x.active))
            .or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .max_by_key(|(_, x)| (x.released, x.age))
                    .map(|(i, _)| i)
            })
            .unwrap_or(0);
        // Each reed is a little different: tuning within +-3 cents, mode levels within +-8 %,
        // brightness within +-12 % and level within +-1.5 dB (all deterministic per key). Low
        // notes also bend sharp on hard blows as the reed swings further into the pickup.
        let mut detune = 1.0 + (hash01(key, 0xDEAD) * 2.0 - 1.0) * 0.00173;
        let low = ((52.0 - f32::from(key)) / 20.0).clamp(0.0, 1.0);
        let excursion_cents = low * v.powf(1.5) * 7.0;
        detune *= 2.0_f32.powf(excursion_cents / 1_200.0);
        let f0 = note_hz(key) * detune;
        let brightness = 1.0 + (hash01(key, 0xCA11) * 2.0 - 1.0) * 0.12;
        let level_spread_db = (hash01(key, 0x1E7E1) * 2.0 - 1.0) * 1.5;
        // A harder felt rebounds sooner, and leaves the reed swinging further into the
        // pickup's nonlinear field; soft felt absorbs some of the blow and lingers.
        let hammer = self.params[dial::HAMMER];
        let contact = 1.35 - 0.7 * hammer;
        let felt = 0.55 + 0.9 * hammer;
        let ratios = mode_ratios(key);
        let coupling = spatial_coupling(key);
        let dwell = dwell_attenuation(v, f0, &ratios, contact);
        let vel_scale = velocity_scurve(v).powf(velocity_exponent(key));
        let decay_base = fundamental_decay(key);
        let mut voice = Voice::IDLE;
        voice.active = true;
        voice.key = key;
        let mut decayed = 0.0f32;
        for n in 0..MODES {
            let f = f0 * ratios[n];
            if f >= self.sr * 0.45 {
                break;
            }
            let wobble = 1.0 + (hash01(key, 0xBEEF + n as u32) * 2.0 - 1.0) * 0.08;
            // A harder felt puts more energy into every mode, the upper ones included.
            let amplitude = BASE_MODE_AMPLITUDES[n]
                * coupling[n]
                * dwell[n]
                * wobble
                * brightness.powf(0.5 * n as f32)
                * vel_scale
                * v.powf(0.5 * n as f32);
            // The upper modes die much faster (the ratio squared).
            let decay_db_s = decay_base * ratios[n] * ratios[n];
            let decay = (-decay_db_s / 8.686 / self.sr).exp();
            let w = TAU * f / self.sr;
            voice.modes[n] = Mode {
                s: 0.0,
                c: 1.0,
                cos_inc: w.cos(),
                sin_inc: w.sin(),
                amplitude,
                decay,
                envelope: 1.0,
                damper_rate: 0.0,
                damper_mult: 1.0,
            };
            decayed += amplitude;
        }
        // The reed's onset ramp (its mechanical inertia), shaped by the velocity.
        let ramp = (onset_time(v, f0, contact) * self.sr).round() as u32;
        voice.ramp_len = ramp;
        voice.ramp_inc = if ramp > 0 {
            std::f32::consts::PI / ramp as f32
        } else {
            0.0
        };
        voice.ramp_exp = 2.0 - v.max(0.0).min(1.0);
        // The pickup and the reed's air drag.
        let swing = swing_mm(key) * felt;
        let section = match key.saturating_sub(32) {
            0..=14 => 0,
            15..=20 => 1,
            21..=42 => 2,
            _ => 3,
        };
        let law = epiano_laws::for_note(key);
        voice.pickup = Pickup {
            w: 0.0,
            s_prev: 0.0,
            m_prev: 1.0,
            beta: std::f32::consts::PI * PICKUP_FC / self.sr,
            scale: epiano_laws::band_sign(key) * swing,
            rest: epiano_laws::eval(law, -epiano_laws::REST_OFFSET_MM),
            section,
        };
        let beta_db = log_interp(key, &AIR_DRAG_DB_PER_MM) / 8.686;
        voice.drag = beta_db * decayed.abs() * swing / self.sr;
        // The level varies with the drive: a harder strike that reaches further into the pickup's
        // nonlinear region is louder. Level it the way the reference model does, from the pickup's
        // own harmonic sum at this swing.
        let trim = lin_interp(f32::from(key), &REGISTER_TRIM_DB);
        let voicing = VOICING_SLOPE * (f32::from(key) - 60.0).max(0.0);
        let reference = pickup_level(60, 0.78, 1.0);
        voice.gain = STAGE_GAIN * pickup_level(key, v, felt) / reference
            * 10f32.powf((trim + voicing + level_spread_db) / 20.0);
        voice.level = 1.0;
        voice.level_decay = (-(0.5 * decay_base) / 8.686 / self.sr).exp();
        self.voices[slot] = voice;
        // The key lands on the action rail: a short bright click proportional to velocity.
        let click = self.mechanics * (0.05 + 0.10 * v);
        self.trigger_mech(click, 0.004 + 0.006 * (1.0 - hammer), 0);
    }

    /// Releases `key`: the damper falls on the reed.
    pub fn note_off(&mut self, key: u8) {
        let key = key.min(127);
        let mut damped = false;
        for v in self.voices.iter_mut().filter(|v| v.active && v.key == key) {
            v.released = true;
            // The top keys have no damper pads (they ring as the rest sounds).
            if key >= 92 {
                continue;
            }
            let base = (55.0 * 2.0_f32.powf((f32::from(key) - 60.0) / 24.0)).max(0.5);
            for (m, mode) in v.modes.iter_mut().enumerate() {
                let rate = (base * 3.0_f32.powi(m as i32)).min(2_000.0);
                mode.damper_rate = rate / self.sr;
                mode.damper_mult = (-mode.damper_rate).exp();
            }
            v.damper_ramp = if key < 48 {
                0.050
            } else if key < 72 {
                0.025
            } else {
                0.008
            } * self.sr;
            v.damping = true;
            v.damper_count = 0.0;
            v.damper_ramp_done = false;
            damped = true;
        }
        if damped {
            // The damper pad meets the reed: a soft low thud, independent of the key click.
            let thud = self.mechanics * (0.04 + 0.04 * self.params[dial::HAMMER]);
            self.trigger_mech(thud, 0.018, 1);
        }
    }

    /// Releases every note.
    pub fn all_notes_off(&mut self) {
        for key in 0..=127u8 {
            self.note_off(key);
        }
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.released = true;
        }
    }

    /// How many notes are sounding.
    pub fn active_voices(&self) -> usize {
        self.voices.iter().filter(|v| v.active).count()
    }

    /// One frame of the piano, `(left, right)` (the speaker is mono). Does not allocate.
    pub fn render(&mut self) -> (f32, f32) {
        let mut sum = 0.0f32;
        for v in self.voices.iter_mut().filter(|v| v.active) {
            // The damper: its front edge comes in over a few milliseconds, higher modes first.
            if v.damping {
                v.damper_count += 1.0;
                if !v.damper_ramp_done {
                    if v.damper_count > v.damper_ramp {
                        v.damper_ramp_done = true;
                    } else {
                        let t = v.damper_count / v.damper_ramp.max(1.0);
                        for m in &mut v.modes {
                            m.envelope *= (-(m.damper_rate * t)).exp();
                        }
                    }
                }
                if v.damper_ramp_done {
                    for m in &mut v.modes {
                        m.envelope *= m.damper_mult;
                    }
                }
            }
            // The reed's onset ramp (a raised cosine over the contact).
            let onset = if v.ramp_sample < v.ramp_len {
                let c = 0.5 * (1.0 - (v.ramp_sample as f32 * v.ramp_inc).cos());
                v.ramp_sample += 1;
                if v.ramp_exp <= 1.001 {
                    c
                } else if v.ramp_exp >= 1.999 {
                    c * c
                } else {
                    c.powf(v.ramp_exp)
                }
            } else {
                1.0
            };
            // Seven quadrature oscillators, then the pickup's source.
            let mut d = 0.0f32;
            for m in v.modes.iter_mut() {
                d += m.amplitude * m.s * onset * m.envelope;
                let (s, c) = (m.s, m.c);
                m.s = s * m.cos_inc + c * m.sin_inc;
                m.c = c * m.cos_inc - s * m.sin_inc;
                m.envelope *= m.decay;
            }
            if v.drag > 0.0 {
                let e = v.modes[0].envelope;
                v.modes[0].envelope = e * (1.0 - v.drag * e);
            }
            // Re-square the quadrature radius so floating-point drift cannot swell it.
            if v.age & 1023 == 0 && v.age > 0 {
                for m in &mut v.modes {
                    let r = (m.s * m.s + m.c * m.c).sqrt().max(1e-20);
                    m.s /= r;
                    m.c /= r;
                }
            }
            // The pickup: the reed's charge into the plate node, then the node's lag.
            let law = law_for_section(v.pickup.section);
            let u = v.pickup.scale * d - epiano_laws::REST_OFFSET_MM;
            let s = epiano_laws::eval(law, u) - v.pickup.rest;
            let m = 1.0 + C_REED_RATIO * s;
            let m_avg = 0.5 * (m + v.pickup.m_prev);
            v.pickup.w = (v.pickup.w * (m_avg - v.pickup.beta) - (s - v.pickup.s_prev))
                / (m_avg + v.pickup.beta).max(1e-9);
            v.pickup.s_prev = s;
            v.pickup.m_prev = m;
            let pickup = v.pickup.w * PICKUP_SENSITIVITY * v.gain;
            sum += pickup;
            v.age = v.age.saturating_add(1);
            // The voice is over when every mode has died away.
            v.level = v
                .modes
                .iter()
                .fold(0.0f32, |m, mode| m.max(mode.amplitude * mode.envelope));
            if v.level < 1e-5 {
                v.active = false;
            }
        }
        // Tremolo: a slow oscillator that moves the preamp's drive (and a little of the level).
        self.lfo += self.params[dial::TREMOLO_RATE] / self.sr;
        if self.lfo >= 1.0 {
            self.lfo -= 1.0;
        }
        let lfo = (self.lfo * TAU).sin();
        let depth = self.params[dial::TREMOLO_DEPTH];
        // The pickup's one-pole: it lifts the top and keeps the plate's DC out.
        let x = self.pickup_hp.high(sum, self.k_pickup);
        let gain = (1.0 + 5.0 * self.bark) * (1.0 + 0.6 * depth * lfo).max(0.05);
        // Preamp: asymmetric tanh with first-order antiderivative anti-aliasing.
        let u = gain * x + BIAS;
        let f = ln_cosh(u);
        let du = u - self.u1;
        let y = if du.abs() > 1e-4 {
            (f - self.f1) / du
        } else {
            (0.5 * (u + self.u1)).tanh()
        };
        self.u1 = u;
        self.f1 = f;
        let y = (y - BIAS.tanh()) / (1.0 + 2.0 * self.bark).sqrt();
        // The Bark dial also puts a share of the pickup's own signal through the drive, where it
        // makes harmonics that grow with the reed's swing.
        let y = y + self.bark * (gain * x).tanh() * 0.5;
        let out = y - self.dc_in + 0.9993 * self.dc_out;
        self.dc_in = y;
        self.dc_out = out;
        let y = out * (1.0 + 0.25 * depth * lfo);
        // The microphone's position across the cone brightens or dulls it; its distance tilts the
        // top down and echoes a little of the cabinet's low end.
        let edge = 0.65 + 0.35 * self.mic;
        // The cabinet: a high pass, the tone low pass, then a little odd and even harmonics.
        let y = self.speaker_hp.run(y);
        let y = self.speaker_lp.run(y);
        let y = (self.kabinet_lp.low(y, self.k_kabinet)) * edge;
        let shaped = (y + 0.2 * self.tone * y * y + 0.6 * self.tone * y * y * y)
            / (1.0 + 0.2 * self.tone + 0.6 * self.tone);
        let limited = shaped.tanh();
        // The voice coil warms up and compresses a loud signal slowly.
        self.thermal += (y * y - self.thermal) * self.thermal_alpha;
        let thermal_gain = 1.0 / (1.0 + 2.0 * self.tone * self.thermal.sqrt());
        let y = limited * thermal_gain * (1.0 - 0.35 * self.mic_distance);
        let y = (y - 0.05 * y * y * y) * self.level_gain * 1.2;
        // Mechanical noise: a deterministic white source shaped into a bright action click and
        // a dull damper thud, driven by the fixed event pool. It is independent of the tone,
        // pickup and amplifier stages and scales only with the Mechanics dial.
        self.noise_state ^= self.noise_state << 13;
        self.noise_state ^= self.noise_state >> 17;
        self.noise_state ^= self.noise_state << 5;
        let white = (self.noise_state as f32 / u32::MAX as f32) * 2.0 - 1.0;
        let click_k = 1.0 - (-TAU * 2_400.0 / self.sr).exp();
        let thud_k = 1.0 - (-TAU * 320.0 / self.sr).exp();
        self.click_lp += (white - self.click_lp) * click_k;
        self.click_hp += (self.click_lp - self.click_hp) * (1.0 - (-TAU * 180.0 / self.sr).exp());
        self.thud_lp += (white - self.thud_lp) * thud_k;
        let click = self.click_lp - self.click_hp;
        let mut mech = 0.0f32;
        for e in &mut self.mech_events {
            if !e.active {
                continue;
            }
            mech += e.env
                * if e.kind == 0 {
                    click * 2.5
                } else {
                    self.thud_lp * 0.9
                };
            e.env *= e.decay;
            if e.env < 1e-5 {
                e.active = false;
            }
        }
        let y = y + mech.clamp(-0.5, 0.5);
        let y = if y.is_finite() {
            y.clamp(-4.0, 4.0)
        } else {
            0.0
        };
        (y, y)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SR: f32 = 48_000.0;

    fn render(p: &mut EPiano, seconds: f32) -> Vec<f32> {
        (0..(seconds * SR) as usize).map(|_| p.render().0).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|v| v * v).sum::<f32>() / x.len().max(1) as f32).sqrt()
    }

    /// The level of `x` at `hz` (a Goertzel-style single-bin DFT, normalised).
    fn bin(x: &[f32], hz: f32) -> f32 {
        let (mut re, mut im) = (0f64, 0f64);
        for (i, v) in x.iter().enumerate() {
            let w = f64::from(TAU * hz * i as f32 / SR);
            re += f64::from(*v) * w.cos();
            im += f64::from(*v) * w.sin();
        }
        ((re * re + im * im).sqrt() / x.len() as f64) as f32
    }

    /// The frequency in `lo..hi` where `x` is strongest.
    fn peak_hz(x: &[f32], lo: f32, hi: f32) -> f32 {
        let mut best = (0.0, lo);
        let mut f = lo;
        while f <= hi {
            let b = bin(x, f);
            if b > best.0 {
                best = (b, f);
            }
            f += 0.5;
        }
        best.1
    }

    fn piano(set: &[(usize, f32)]) -> EPiano {
        let mut v = defaults();
        for (i, x) in set {
            v[*i] = *x;
        }
        EPiano::new(SR, v)
    }

    #[test]
    fn it_is_silent_until_a_note_is_played() {
        let mut p = piano(&[]);
        assert!(render(&mut p, 0.2).iter().all(|x| *x == 0.0));
        assert_eq!(p.active_voices(), 0);
    }

    #[test]
    fn a_note_sounds_at_its_pitch_and_an_octave_up_doubles_it() {
        let mut p = piano(&[]);
        p.note_on(57, 100); // A3, 220 Hz
        let x = render(&mut p, 1.0);
        let hz = peak_hz(&x[4_800..], 200.0, 240.0);
        assert!((hz - 220.0).abs() < 1.5, "A3 sounded at {hz} Hz");
        let mut p = piano(&[]);
        p.note_on(69, 100);
        let x = render(&mut p, 1.0);
        let hz = peak_hz(&x[4_800..], 420.0, 460.0);
        assert!((hz - 440.0).abs() < 3.0, "A4 sounded at {hz} Hz");
    }

    #[test]
    fn the_reed_rings_down_and_the_damper_ends_it_when_the_key_comes_up() {
        let mut p = piano(&[]);
        p.note_on(57, 100);
        let x = render(&mut p, 4.0);
        let early = rms(&x[(0.2 * SR) as usize..(0.4 * SR) as usize]);
        let late = rms(&x[(3.0 * SR) as usize..(3.2 * SR) as usize]);
        assert!(early > 0.01, "the note is audible ({early})");
        assert!(late < early * 0.9, "it decays ({late} vs {early})");
        p.note_off(57);
        let after = render(&mut p, 0.6);
        assert!(
            rms(&after[(0.4 * SR) as usize..]) < late * 0.1,
            "the damper stops it"
        );
        assert_eq!(p.active_voices(), 0, "the voice is free again");
    }

    #[test]
    fn a_harder_blow_is_louder_and_brighter() {
        let bright = |vel: u8| {
            let mut p = piano(&[]);
            p.note_on(45, vel);
            let x = render(&mut p, 0.5);
            let x = &x[2_400..];
            let hi: f32 = [1_000.0, 1_320.0, 1_760.0, 2_200.0]
                .iter()
                .map(|f| bin(x, *f))
                .sum();
            (rms(x), hi / bin(x, 220.0).max(1e-9))
        };
        let (soft_level, soft_bright) = bright(25);
        let (hard_level, hard_bright) = bright(127);
        assert!(
            hard_level > soft_level * 2.0,
            "{hard_level} vs {soft_level}"
        );
        assert!(
            hard_bright > soft_bright * 1.2,
            "{hard_bright} vs {soft_bright}"
        );
    }

    #[test]
    fn a_firm_hammer_is_brighter_than_a_soft_one() {
        // A short contact filters the upper modes; the felt setting moves that contact.
        let bright = |hammer: f32| {
            let mut p = piano(&[(dial::HAMMER, hammer)]);
            p.note_on(45, 110);
            let x = render(&mut p, 0.4);
            let x = &x[2_400..];
            let f0 = 110.0;
            let hi: f32 = (3..=10).map(|k| bin(x, f0 * k as f32)).sum();
            hi / bin(x, f0).max(1e-9)
        };
        let (hard, soft) = (bright(1.0), bright(0.0));
        assert!(hard > soft * 1.05, "{hard} vs {soft}");
    }

    #[test]
    fn bark_adds_harmonics_and_the_tone_dial_darkens_the_sound() {
        let upper = |set: &[(usize, f32)]| {
            let mut p = piano(set);
            p.note_on(52, 110);
            let x = render(&mut p, 0.6);
            let x = &x[4_800..];
            let f0 = 164.81;
            // Above the reed's own modes: these bins are the pickup's distortion products.
            let harmonics: f32 = (5..=8).map(|k| bin(x, f0 * k as f32)).sum();
            harmonics / bin(x, f0).max(1e-9)
        };
        let (hi, lo) = (upper(&[(dial::BARK, 1.0)]), upper(&[(dial::BARK, 0.0)]));
        assert!(hi > lo * 1.3, "{hi} vs {lo}");
        let treble = |tone: f32| {
            let mut p = piano(&[(dial::TONE, tone), (dial::BARK, 1.0)]);
            p.note_on(52, 120);
            let x = render(&mut p, 0.4);
            let x = &x[4_800..];
            // The sound's first difference weighs the highs: its level next to the plain level.
            let diff: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
            rms(&diff) / rms(x)
        };
        assert!(
            treble(1.0) > treble(0.0) * 1.2,
            "{} vs {}",
            treble(1.0),
            treble(0.0)
        );
    }

    #[test]
    fn the_microphone_position_and_distance_change_the_top() {
        let top = |mic: f32, distance: f32| {
            let mut p = piano(&[(dial::MIC, mic), (dial::MIC_DISTANCE, distance)]);
            p.note_on(52, 120);
            let x = render(&mut p, 0.4);
            let x = &x[4_800..];
            let diff: Vec<f32> = x.windows(2).map(|w| w[1] - w[0]).collect();
            rms(&diff) / rms(x)
        };
        let (c, e) = (top(1.0, 0.0), top(0.0, 0.0));
        assert!(c > e * 1.05, "centre {c} vs edge {e}");
        let (near, far) = (top(0.5, 0.0), top(0.5, 1.0));
        assert!(near > far * 1.05, "near {near} vs far {far}");
    }

    #[test]
    fn the_tremolo_moves_the_level_and_off_it_does_not() {
        let swing = |depth: f32| {
            let mut p = piano(&[(dial::TREMOLO_DEPTH, depth), (dial::DECAY, 2.0)]);
            p.note_on(45, 100);
            let x = render(&mut p, 2.0);
            // The level in 20 ms windows over one second, once the attack is over.
            let win = (0.02 * SR) as usize;
            let levels: Vec<f32> = (0..50)
                .map(|i| rms(&x[SR as usize + i * win..][..win]))
                .collect();
            let hi = levels.iter().cloned().fold(f32::MIN, f32::max);
            let lo = levels.iter().cloned().fold(f32::MAX, f32::min);
            (hi - lo) / hi
        };
        let (still, moving) = (swing(0.0), swing(1.0));
        assert!(moving > still + 0.1, "tremolo {moving} vs none {still}");
    }

    #[test]
    fn the_tremolo_changes_the_timbre_and_not_only_the_volume() {
        let mut p = piano(&[
            (dial::TREMOLO_DEPTH, 1.0),
            (dial::TREMOLO_RATE, 2.0),
            (dial::BARK, 0.9),
        ]);
        p.note_on(45, 120);
        let x = render(&mut p, 2.0);
        let win = (0.1 * SR) as usize;
        let ratio = |start: f32| {
            let w = &x[(start * SR) as usize..][..win];
            let f0 = 110.0;
            let harm: f32 = (3..8).map(|k| bin(w, f0 * k as f32)).sum();
            harm / bin(w, f0).max(1e-9)
        };
        // At 2 Hz the swing's peaks are a quarter period (0.125 s) and three quarters apart.
        let (a, b) = (ratio(0.6), ratio(0.85));
        assert!((a - b).abs() / a.max(b) > 0.01, "{a} vs {b}");
    }

    #[test]
    fn the_longest_ringing_low_notes_and_the_shortest_high_ones_differ() {
        let ring = |key: u8| {
            let mut p = piano(&[]);
            p.note_on(key, 100);
            let x = render(&mut p, 3.0);
            rms(&x[(2.0 * SR) as usize..]) / rms(&x[(0.1 * SR) as usize..(0.5 * SR) as usize])
        };
        assert!(ring(36) > ring(90) * 2.0);
    }

    #[test]
    fn many_notes_steal_the_oldest_voice_and_stay_bounded() {
        let mut p = piano(&[(dial::BARK, 1.0), (dial::LEVEL, 6.0)]);
        for k in 0..60u8 {
            p.note_on(36 + k, 127);
            for _ in 0..200 {
                let (l, _) = p.render();
                assert!(l.is_finite() && l.abs() <= 4.0);
            }
        }
        assert_eq!(p.active_voices(), VOICES);
        let x = render(&mut p, 0.3);
        assert!(x.iter().all(|v| v.is_finite() && v.abs() <= 4.0));
        // A chord of six hard notes keeps its head room at the normal level.
        let mut q = piano(&[]);
        for k in [48u8, 52, 55, 59, 62, 67] {
            q.note_on(k, 127);
        }
        let x = render(&mut q, 1.0);
        let peak = x.iter().fold(0f32, |m, v| m.max(v.abs()));
        assert!(peak > 0.01 && peak < 1.5, "chord peak {peak}");
    }

    #[test]
    fn all_notes_off_and_stray_note_offs_are_harmless() {
        let mut p = piano(&[]);
        p.note_off(60);
        p.note_on(60, 100);
        p.note_on(64, 100);
        p.all_notes_off();
        let x = render(&mut p, 1.0);
        assert!(rms(&x[(0.8 * SR) as usize..]) < 1e-3);
        assert_eq!(p.active_voices(), 0);
    }

    #[test]
    fn the_tables_are_the_model_s_own() {
        // The fundamental is always ratio 1, and the ratios rise with the mode.
        for key in [33u8, 48, 60, 72, 96] {
            let r = mode_ratios(key);
            assert!((r[0] - 1.0).abs() < 1e-6);
            for pair in r.windows(2) {
                assert!(pair[1] > pair[0]);
            }
        }
        // The pickup's law is the field solve's: it rises towards the band and falls past it.
        let law = epiano_laws::for_note(60);
        let at = |u: f32| epiano_laws::eval(law, u);
        assert!(at(0.0) > at(-0.085), "the reed enters the band");
        assert!(at(1.0) > at(0.0));
        assert!(at(-5.0) <= at(-4.0));
    }

    #[test]
    fn mechanics_adds_independent_key_and_damper_noise() {
        // Mechanics changes only the mechanical noise, so the sample-wise difference between
        // two otherwise identical renders isolates the key click and the damper thud.
        let render_case = |mechanics: f32| {
            let mut p = piano(&[(dial::MECHANICS, mechanics), (dial::LEVEL, -12.0)]);
            p.note_on(60, 100);
            let on = render(&mut p, 0.02);
            let _ = render(&mut p, 0.1);
            p.note_off(60);
            let off = render(&mut p, 0.05);
            (on, off)
        };
        let rms_diff =
            |a: &[f32], b: &[f32]| rms(&a.iter().zip(b).map(|(x, y)| x - y).collect::<Vec<_>>());
        let (on_off, off_off) = render_case(0.0);
        let (on_on, off_on) = render_case(1.0);
        let click = rms_diff(&on_on, &on_off);
        let damper = rms_diff(&off_on, &off_off);
        assert!(click > 0.01, "key click {click}");
        assert!(damper > 0.001, "damper {damper}");
    }

    #[test]
    fn per_key_spread_and_low_note_velocity_excursion_are_deterministic() {
        // Tuning spread is deterministic: a second piano matches the first.
        let pitch = |p: &mut EPiano, key: u8, vel: u8| {
            p.note_on(key, vel);
            let x = render(p, 0.5);
            peak_hz(&x[4_800..], 50.0, 200.0)
        };
        let mut a = piano(&[(dial::MECHANICS, 0.0)]);
        let mut b = piano(&[(dial::MECHANICS, 0.0)]);
        let fa = pitch(&mut a, 40, 70);
        let fb = pitch(&mut b, 40, 70);
        assert!((fa - fb).abs() < 0.01, "{fa} vs {fb}");
        // A hard blow on a low note bends sharp against a soft one.
        let mut soft = piano(&[(dial::MECHANICS, 0.0)]);
        let mut hard = piano(&[(dial::MECHANICS, 0.0)]);
        let fs = pitch(&mut soft, 36, 30);
        let fh = pitch(&mut hard, 36, 127);
        assert!(fh > fs + 0.05, "hard {fh} vs soft {fs}");
    }

    #[test]
    fn hostile_dials_and_extreme_notes_never_make_nan() {
        for bad in [f32::NAN, f32::INFINITY, -1e30, 1e30] {
            let mut p = EPiano::new(SR, [bad; PARAMS]);
            for k in [0u8, 12, 60, 127, 200] {
                p.note_on(k, if k % 2 == 0 { 0 } else { 255 });
            }
            for _ in 0..20_000 {
                let (l, r) = p.render();
                assert!(l.is_finite() && r.is_finite() && l.abs() <= 4.0);
            }
        }
        // Silly sample rates are put into range.
        for sr in [f32::NAN, 1.0, 1e9] {
            let mut p = EPiano::new(sr, defaults());
            p.note_on(60, 100);
            assert!((0..5_000).all(|_| p.render().0.is_finite()));
        }
    }

    #[test]
    fn rendering_does_not_allocate() {
        let mut p = piano(&[(dial::TREMOLO_DEPTH, 0.5)]);
        assert_no_alloc::assert_no_alloc(|| {
            for k in 40..80u8 {
                p.note_on(k, 100);
            }
            for _ in 0..4_800 {
                p.render();
            }
            p.note_off(50);
            p.all_notes_off();
            p.set_params(defaults());
        });
    }

    #[test]
    fn the_dials_are_clamped_and_named() {
        assert_eq!(clamp([f32::NAN; PARAMS]), defaults());
        let c = clamp([9.0, 99.0, 9.0, 9.0, 9.0, 99.0, 9.0, 9.0, 9.0, 9.0]);
        assert_eq!(c, [1.0, 10.0, 1.0, 1.0, 2.0, 6.0, 1.0, 1.0, 1.0, 1.0]);
        assert_eq!(DIALS[dial::BARK].name, "Bark");
        assert_eq!(DIALS[dial::MIC].name, "Mic");
    }
}
