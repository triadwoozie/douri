// SPDX-License-Identifier: MIT OR Apache-2.0
// Copyright (c) 2026 SoundCraft contributors (https://github.com/storytold/soundcraft)
//
// Frequency shifter and ring modulator. The frequency shifter moves every frequency in the
// signal by the same number of hertz (a pitch shifter multiplies them instead, so harmonic
// sounds stay harmonic while a frequency shifter makes them inharmonic). The signal goes through
// two chains of allpass filters whose outputs differ in phase by 90° (the in-phase and quadrature
// parts of the analytic signal). Multiplying them by a cosine and a sine at the shift frequency
// and adding or subtracting the products keeps only one sideband (single-sideband modulation).
// The allpass filters run in `f64`.
//
// A ring modulator multiplies the input by a sine (or by a side-chain signal), which puts the sum
// and the difference of the two spectra in the output. The effect signal then goes through a
// feedback delay, and an envelope follower and an LFO can move the oscillator frequency and the
// dry/wet balance. Everything runs without allocating.

use crate::fx::Line;
use std::f64::consts::{PI, TAU};

/// Number of allpass sections in each branch.
pub const SECTIONS: usize = 10;
const QUADRATURE_LOW_HZ: f64 = 20.0;
/// The most feedback, in percent.
pub const MAX_FEEDBACK: f32 = 70.0;
/// The longest delay, in milliseconds.
pub const MAX_DELAY_MS: f32 = 2_000.0;
/// How far the envelope follower and the LFO can move the oscillator frequency, in hertz.
const MOD_RANGE_HZ: f64 = 2_000.0;

/// The modes, in the order of the parameter: a frequency shifter in one or both channels, or a
/// ring modulator driven by the oscillator or by a side-chain signal.
pub const MODE_SINGLE: usize = 0;
pub const MODE_DUAL: usize = 1;
pub const MODE_OSC_RING: usize = 2;
pub const MODE_SIDECHAIN_RING: usize = 3;

/// The note divisions of a synced delay and LFO, in beats.
const SYNC_BEATS: [f32; 13] = [
    1.0 / 32.0,
    1.0 / 24.0, // 1/16 triplet
    1.0 / 16.0,
    1.0 / 12.0, // 1/8 triplet
    3.0 / 32.0, // 1/16 dotted
    1.0 / 8.0,
    1.0 / 6.0,  // 1/4 triplet
    3.0 / 16.0, // 1/8 dotted
    1.0 / 4.0,
    1.0 / 3.0, // 1/2 triplet
    3.0 / 8.0, // 1/4 dotted
    1.0 / 2.0,
    1.0,
];

/// The names of [`SYNC_BEATS`], for readouts.
pub const SYNC_NAMES: [&str; 13] = [
    "1/32", "1/16T", "1/16", "1/8T", "1/16D", "1/8", "1/4T", "1/8D", "1/4", "1/2T", "1/4D", "1/2",
    "1/1",
];

/// The division chosen by a knob at `norm` (0..=1).
pub fn sync_index(norm: f32) -> usize {
    ((norm.clamp(0.0, 1.0) * SYNC_BEATS.len() as f32) as usize).min(SYNC_BEATS.len() - 1)
}

/// The length of division `index` at `tempo` beats per minute, in seconds.
pub fn sync_seconds(index: usize, tempo: f32) -> f64 {
    let beats = f64::from(SYNC_BEATS[index.min(SYNC_BEATS.len() - 1)]);
    beats * 60.0 / f64::from(tempo.clamp(20.0, 300.0))
}

/// Arithmetic-geometric mean of `a` and `b`.
fn agm(mut a: f64, mut b: f64) -> f64 {
    for _ in 0..64 {
        let (m, g) = (0.5 * (a + b), (a * b).sqrt());
        a = m;
        b = g;
        if (a - b).abs() <= 1.0e-15 * a {
            break;
        }
    }
    a
}

/// Allpass coefficients for a 90° phase-difference network at `sr`.
fn design_quadrature(sr: f64) -> Option<[f64; 2 * SECTIONS]> {
    let tb = 2.0 * QUADRATURE_LOW_HZ / sr;
    if !tb.is_finite() || tb <= 0.0 || tb >= 0.25 {
        return None;
    }
    let k = ((1.0 - 2.0 * tb) * PI / 4.0).tan().powi(2);
    let kc = ((1.0 - k) * (1.0 + k)).sqrt();
    let q = (-PI * agm(1.0, kc) / agm(1.0, k)).exp();
    let order = (4 * SECTIONS + 1) as f64;
    let mut coefs = [0.0f64; 2 * SECTIONS];
    for (idx, coef) in coefs.iter_mut().enumerate() {
        let i = (idx + 1) as f64;
        let mut num = 0.0;
        for m in 0..64i32 {
            let sign = if m % 2 == 0 { 1.0 } else { -1.0 };
            let term = sign * q.powi(m * (m + 1)) * ((2 * m + 1) as f64 * i * PI / order).sin();
            num += term;
            if term.abs() < 1.0e-30 {
                break;
            }
        }
        let mut den = 0.5;
        for m in 1..64i32 {
            let sign = if m % 2 == 0 { 1.0 } else { -1.0 };
            let term = sign * q.powi(m * m) * (2.0 * f64::from(m) * i * PI / order).cos();
            den += term;
            if term.abs() < 1.0e-30 {
                break;
            }
        }
        let w = q.powf(0.25) * num / den;
        let w2 = w * w;
        let x = ((1.0 - w2 * k) * (1.0 - w2 / k)).max(0.0).sqrt() / (1.0 + w2);
        *coef = (1.0 - x) / (1.0 + x);
    }
    coefs
        .iter()
        .all(|a| a.is_finite() && (0.0..1.0).contains(a))
        .then_some(coefs)
}

fn quadrature_coefs(sr: f64) -> [f64; 2 * SECTIONS] {
    design_quadrature(sr)
        .or_else(|| design_quadrature(48_000.0))
        .unwrap_or([0.0; 2 * SECTIONS])
}

#[inline]
fn flush64(x: f64) -> f64 {
    if x.abs() > 1.0e-30 && x.is_finite() {
        x
    } else {
        0.0
    }
}

/// One `(a - z⁻²) / (1 - a z⁻²)` allpass section.
#[derive(Debug, Clone, Copy, Default)]
pub struct Section {
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Section {
    #[inline]
    pub fn tick(&mut self, a: f64, x: f64) -> f64 {
        let y = flush64(a * (x + self.y2) - self.x2);
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

#[inline]
fn chain(sections: &mut [Section; SECTIONS], coefs: &[f64; SECTIONS], x: f64) -> f64 {
    sections
        .iter_mut()
        .zip(coefs.iter())
        .fold(x, |v, (s, &a)| s.tick(a, v))
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ChannelState {
    pub in_phase: [Section; SECTIONS],
    pub quadrature: [Section; SECTIONS],
    pub delayed: f64,
    pub last: f64,
}

/// A one-pole state for the delay's feedback filters.
#[derive(Debug, Clone, Copy, Default)]
struct OnePole(f32);

impl OnePole {
    #[inline]
    fn low(&mut self, x: f32, k: f32) -> f32 {
        self.0 += (x - self.0) * k;
        self.0
    }
}

/// Frequency shifter and ring modulator DSP node. Zero allocations during processing.
#[derive(Debug, Clone)]
pub struct FreqShifterNode {
    sr: f64,
    in_phase_coefs: [f64; SECTIONS],
    quadrature_coefs: [f64; SECTIONS],
    channels: [ChannelState; 2],
    phase: f64,
    lfo_phase: f64,
    /// The envelope follower's value, 0..1.
    env: f32,
    delay: [Line; 2],
    delay_low: [OnePole; 2],
    delay_high: [OnePole; 2],
    tempo: f32,
}

impl FreqShifterNode {
    pub fn new(sample_rate: f32) -> Self {
        let sr = (sample_rate as f64).clamp(8_000.0, 384_000.0);
        let mut node = Self {
            sr,
            in_phase_coefs: [0.0; SECTIONS],
            quadrature_coefs: [0.0; SECTIONS],
            channels: [ChannelState::default(); 2],
            phase: 0.0,
            lfo_phase: 0.0,
            env: 0.0,
            delay: [
                Line::new((f64::from(MAX_DELAY_MS) * 0.001 * sr) as usize + 4),
                Line::new((f64::from(MAX_DELAY_MS) * 0.001 * sr) as usize + 4),
            ],
            delay_low: [OnePole::default(); 2],
            delay_high: [OnePole::default(); 2],
            tempo: 120.0,
        };
        let coefs = quadrature_coefs(sr);
        for (i, a) in coefs.iter().enumerate() {
            let side = if i % 2 == 0 {
                &mut node.in_phase_coefs
            } else {
                &mut node.quadrature_coefs
            };
            if let Some(slot) = side.get_mut(i / 2) {
                *slot = *a;
            }
        }
        node
    }

    /// The project tempo, for a synced delay and LFO.
    pub fn set_tempo(&mut self, tempo: f32) {
        if tempo.is_finite() {
            self.tempo = tempo.clamp(20.0, 300.0);
        }
    }

    /// Clears the filters, the delay and the envelope follower.
    pub fn reset(&mut self) {
        self.channels = [ChannelState::default(); 2];
        self.phase = 0.0;
        self.lfo_phase = 0.0;
        self.env = 0.0;
        self.delay_low = [OnePole::default(); 2];
        self.delay_high = [OnePole::default(); 2];
        for line in &mut self.delay {
            line.reset();
        }
    }

    /// The oscillator frequency a knob at `value` hertz means, with exponential scaling when
    /// `exponential` is set (fine around zero, as for slow phasing effects).
    fn frequency(&self, value: f32, exponential: bool) -> f64 {
        let v = f64::from(value.clamp(-5_000.0, 5_000.0));
        if !exponential {
            return v;
        }
        let sign = if v < 0.0 { -1.0 } else { 1.0 };
        let norm = (v.abs() / 5_000.0).clamp(0.0, 1.0);
        sign * 5_000.0 * ((10.0f64.powf(norm) - 1.0) / 9.0)
    }

    /// One frame of the LFO, -1..1, shaped by Symmetry and Smooth.
    fn lfo(&mut self, symmetry: f32, smooth: f32, rate_hz: f64) -> f64 {
        self.lfo_phase = (self.lfo_phase + rate_hz / self.sr).fract();
        if self.lfo_phase < 0.0 {
            self.lfo_phase += 1.0;
        }
        // A triangle whose peak moves with the symmetry; Smooth rounds its corners towards a
        // sine.
        let p = self.lfo_phase;
        let sym = f64::from(symmetry.clamp(-1.0, 1.0));
        let rise = (1.0 + sym) * 0.5;
        let t = if p < rise {
            p / rise.max(1.0e-6)
        } else {
            1.0 - (p - rise) / (1.0 - rise).max(1.0e-6)
        };
        let tri = 2.0 * t.clamp(0.0, 1.0) - 1.0;
        let sine = (TAU * p).sin();
        tri + (sine - tri) * f64::from(smooth.clamp(0.0, 1.0))
    }

    /// The envelope follower's new value for an input peak.
    fn follow(&mut self, peak: f32, sens_db: f32, attack_ms: f32, decay_ms: f32) -> f32 {
        let gain = 10f32.powf(sens_db.clamp(-40.0, 24.0) / 20.0);
        let x = (peak * gain).clamp(0.0, 4.0);
        let ms = if x > self.env { attack_ms } else { decay_ms };
        let k = 1.0 - (-1.0 / (ms.max(0.1) * 0.001 * self.sr as f32)).exp();
        self.env += (x - self.env) * k;
        self.env.clamp(0.0, 1.0)
    }

    /// Process a stereo frame. `pr` is the effect's parameter list (see `FREQ_SHIFTER_PARAMS`),
    /// `key` the side-chain signal (0 when there is none). Zero allocations.
    #[inline]
    pub fn process_frame(&mut self, l: f32, r: f32, key: [f32; 2], pr: &[f32]) -> (f32, f32) {
        let get = |i: usize| pr.get(i).copied().unwrap_or(0.0);
        let mode = (get(0).round() as usize).min(MODE_SIDECHAIN_RING);
        let exponential = get(2) >= 0.5;
        let base_hz = self.frequency(get(1), exponential);

        // The modulation sources.
        let env_on = get(10) >= 0.5;
        let env_depth = if env_on { get(3) } else { 0.0 };
        let peak = l.abs().max(r.abs()).max(0.0);
        let env = if env_on {
            self.follow(peak, get(11), get(12), get(13))
        } else {
            self.env = 0.0;
            0.0
        };
        let lfo_on = get(14) >= 0.5;
        let lfo_depth = if lfo_on { get(4) } else { 0.0 };
        let rate = if get(18) >= 0.5 {
            1.0 / sync_seconds(sync_index(get(17) / 20.0), self.tempo)
        } else {
            f64::from(get(17).clamp(0.05, 20.0))
        };
        let lfo = if lfo_on {
            self.lfo(get(15), get(16), rate)
        } else {
            self.lfo_phase = 0.0;
            0.0
        };

        let mod_hz =
            (f64::from(env_depth) * f64::from(env) + f64::from(lfo_depth) * lfo) * MOD_RANGE_HZ;
        let shift_hz = (base_hz + mod_hz).clamp(-20_000.0, 20_000.0);

        // The oscillator phase moves by the (modulated) frequency.
        self.phase = (self.phase + shift_hz / self.sr).fract();
        if self.phase < 0.0 {
            self.phase += 1.0;
        }
        let (sin, cos) = (TAU * self.phase).sin_cos();

        let feedback = f64::from(get(20).clamp(0.0, MAX_FEEDBACK) / 100.0);
        let width = get(21).clamp(0.0, 1.0);
        let delay_level = get(7).clamp(0.0, 1.0);
        let delay_time = if get(6) >= 0.5 {
            sync_seconds(sync_index(get(5) / MAX_DELAY_MS), self.tempo)
        } else {
            f64::from(get(5).clamp(0.0, MAX_DELAY_MS)) * 0.001
        };
        let delay_samples = (delay_time * self.sr)
            .clamp(1.0, 0.001 * f64::from(self.sr) * f64::from(MAX_DELAY_MS))
            .max(1.0) as f32;
        let low_k = 1.0 - (-TAU as f32 * get(8).clamp(20.0, 20_000.0) / self.sr as f32).exp();
        let high_k = 1.0 - (-TAU as f32 * get(9).clamp(20.0, 20_000.0) / self.sr as f32).exp();

        // The delay's repeat, filtered in the feedback path, for this frame.
        let (dl, dr) = (
            self.delay[0].read(delay_samples),
            self.delay[1].read(delay_samples),
        );
        let dl = filtered_delay(
            &mut self.delay_low[0],
            &mut self.delay_high[0],
            dl,
            low_k,
            high_k,
        );
        let dr = filtered_delay(
            &mut self.delay_low[1],
            &mut self.delay_high[1],
            dr,
            low_k,
            high_k,
        );

        let dry_l = if l.is_finite() { l } else { 0.0 };
        let dry_r = if r.is_finite() { r } else { 0.0 };
        let input_l = f64::from(dry_l) + feedback * f64::from(dl);
        let input_r = f64::from(dry_r) + feedback * f64::from(dr);

        let (side_l, side_r) = if mode == MODE_DUAL {
            (-1.0f64, 1.0f64)
        } else {
            let side = if shift_hz < 0.0 { -1.0 } else { 1.0 };
            (side, side)
        };

        let wet_l = match mode {
            MODE_OSC_RING => input_l * sin * 2.0,
            MODE_SIDECHAIN_RING => input_l * f64::from(key[0]).clamp(-8.0, 8.0),
            _ => self.shift(0, input_l, cos, side_l, sin),
        };
        let wet_r = match mode {
            MODE_OSC_RING => input_r * sin * 2.0,
            MODE_SIDECHAIN_RING => input_r * f64::from(key[1]).clamp(-8.0, 8.0),
            _ => self.shift(1, input_r, cos, side_r, sin),
        };

        // The delay follows the oscillator.
        self.delay[0].push(wet_l as f32);
        self.delay[1].push(wet_r as f32);

        let wet_l = wet_l + f64::from(delay_level) * f64::from(dl);
        let wet_r = wet_r + f64::from(delay_level) * f64::from(dr);

        // Stereo width applies to the effect signal only.
        let mid = (wet_l + wet_r) * 0.5;
        let side = (wet_l - wet_r) * 0.5 * f64::from(width);
        let (wet_l, wet_r) = (mid + side, mid - side);

        let out_mix = (f32::from(get(19).clamp(0.0, 1.0)) + get(22) * env + get(23) * lfo as f32)
            .clamp(0.0, 1.0);
        let mix = f64::from(out_mix);

        let out_l = f64::from(dry_l) * (1.0 - mix) + wet_l * mix;
        let out_r = f64::from(dry_r) * (1.0 - mix) + wet_r * mix;
        (
            if out_l.is_finite() {
                (out_l as f32).clamp(-16.0, 16.0)
            } else {
                0.0
            },
            if out_r.is_finite() {
                (out_r as f32).clamp(-16.0, 16.0)
            } else {
                0.0
            },
        )
    }

    /// One channel of the frequency shifter: the allpass network and the sideband sum.
    #[inline]
    fn shift(&mut self, ch: usize, input: f64, cos: f64, side: f64, sin: f64) -> f64 {
        let i = chain(&mut self.channels[ch].in_phase, &self.in_phase_coefs, input);
        let q = chain(
            &mut self.channels[ch].quadrature,
            &self.quadrature_coefs,
            self.channels[ch].delayed,
        );
        self.channels[ch].delayed = input;
        let wet = i * cos - side * q * sin;
        self.channels[ch].last = flush64(wet);
        self.channels[ch].last
    }
}

/// One delay repeat through the Low Cut and High Cut filters.
#[inline]
fn filtered_delay(low: &mut OnePole, high: &mut OnePole, x: f32, low_k: f32, high_k: f32) -> f32 {
    let x = if x.is_finite() { x } else { 0.0 };
    let highpassed = x - high.low(x, low_k);
    highpassed - low.low(highpassed, high_k)
}
