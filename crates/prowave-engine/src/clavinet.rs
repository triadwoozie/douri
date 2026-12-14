// SPDX-License-Identifier: GPL-3.0-or-later

//! Clavinet physical model: struck-string waveguide synthesizer with `#![forbid(alloc)]`-safe
//! fixed-size delay lines, tangent key-release damping, adjustable mute bar, and classic
//! rocker switches (`Brilliant`, `Treble`, `Medium`, `Soft`, `Pickup A/B`).

use crate::plugin_track::BlockProcessor;
use std::f32::consts::PI;

pub const MAX_VOICES: usize = 16;
const MAX_DELAY_SAMPLES: usize = 2048;

/// Classic Clavinet pickup selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ClavinetPickup {
    /// Bridge-side pickup: brighter, sharper attack.
    #[default]
    PickupA,
    /// Neck-side pickup: fuller fundamental, warmer comb notch.
    PickupB,
}

/// Parameters for the Clavinet waveguide model.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ClavinetParams {
    /// Adjustable felt mute bar engagement (`0.0` = open sustain, `1.0` = heavily muted).
    pub mute_bar: f32,
    /// Brilliant rocker switch (presence/air boost).
    pub brilliant: bool,
    /// Treble rocker switch (upper-mid/high boost).
    pub treble: bool,
    /// Medium rocker switch (midrange punch).
    pub medium: bool,
    /// Soft rocker switch (warm high-frequency roll-off).
    pub soft: bool,
    /// Pickup A/B rocker switch.
    pub pickup: ClavinetPickup,
    /// Output level (`0.0..=2.0`).
    pub level: f32,
}

impl Default for ClavinetParams {
    fn default() -> Self {
        Self {
            mute_bar: 0.15,
            brilliant: true,
            treble: true,
            medium: false,
            soft: false,
            pickup: ClavinetPickup::PickupA,
            level: 0.85,
        }
    }
}

#[derive(Debug, Clone, Copy)]
struct BiquadFilter {
    b0: f32,
    b1: f32,
    b2: f32,
    a1: f32,
    a2: f32,
    z1: f32,
    z2: f32,
}

impl Default for BiquadFilter {
    fn default() -> Self {
        Self::unity()
    }
}

impl BiquadFilter {
    const fn unity() -> Self {
        Self {
            b0: 1.0,
            b1: 0.0,
            b2: 0.0,
            a1: 0.0,
            a2: 0.0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn low_pass(freq: f32, q: f32, sr: f32) -> Self {
        let w0 = 2.0 * PI * (freq.clamp(20.0, sr * 0.45) / sr);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha;
        Self {
            b0: ((1.0 - cos_w0) * 0.5) / a0,
            b1: (1.0 - cos_w0) / a0,
            b2: ((1.0 - cos_w0) * 0.5) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn peak(freq: f32, q: f32, gain_db: f32, sr: f32) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::unity();
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq.clamp(20.0, sr * 0.45) / sr);
        let cos_w0 = w0.cos();
        let alpha = w0.sin() / (2.0 * q.max(0.1));
        let a0 = 1.0 + alpha / a;
        Self {
            b0: (1.0 + alpha * a) / a0,
            b1: (-2.0 * cos_w0) / a0,
            b2: (1.0 - alpha * a) / a0,
            a1: (-2.0 * cos_w0) / a0,
            a2: (1.0 - alpha / a) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    fn high_shelf(freq: f32, gain_db: f32, sr: f32) -> Self {
        if gain_db.abs() < 0.01 {
            return Self::unity();
        }
        let a = 10.0f32.powf(gain_db / 40.0);
        let w0 = 2.0 * PI * (freq.clamp(20.0, sr * 0.45) / sr);
        let cos_w0 = w0.cos();
        let sin_w0 = w0.sin();
        let sqrt_a_2_alpha = 2.0 * a.sqrt() * (sin_w0 / 2.0 * 2.0f32.sqrt());
        let a0 = (a + 1.0) - (a - 1.0) * cos_w0 + sqrt_a_2_alpha;
        Self {
            b0: (a * ((a + 1.0) + (a - 1.0) * cos_w0 + sqrt_a_2_alpha)) / a0,
            b1: (-2.0 * a * ((a - 1.0) + (a + 1.0) * cos_w0)) / a0,
            b2: (a * ((a + 1.0) + (a - 1.0) * cos_w0 - sqrt_a_2_alpha)) / a0,
            a1: (2.0 * ((a - 1.0) - (a + 1.0) * cos_w0)) / a0,
            a2: ((a + 1.0) - (a - 1.0) * cos_w0 - sqrt_a_2_alpha) / a0,
            z1: 0.0,
            z2: 0.0,
        }
    }

    #[inline]
    fn set_coeffs(&mut self, other: Self) {
        self.b0 = other.b0;
        self.b1 = other.b1;
        self.b2 = other.b2;
        self.a1 = other.a1;
        self.a2 = other.a2;
    }

    #[inline]
    fn tick(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }
}

#[derive(Debug, Clone, Copy)]
struct ClavVoice {
    active: bool,
    note: u8,
    released: bool,
    delay: [f32; MAX_DELAY_SAMPLES],
    write_pos: usize,
    delay_len: f32,
    lp_state: f32,
    dc_prev_x: f32,
    dc_prev_y: f32,
    excite_rem: usize,
    excite_amp: f32,
    rng_state: u32,
    age: u64,
    release_thump: f32,
}

impl Default for ClavVoice {
    fn default() -> Self {
        Self {
            active: false,
            note: 0,
            released: false,
            delay: [0.0; MAX_DELAY_SAMPLES],
            write_pos: 0,
            delay_len: 100.0,
            lp_state: 0.0,
            dc_prev_x: 0.0,
            dc_prev_y: 0.0,
            excite_rem: 0,
            excite_amp: 0.0,
            rng_state: 0x1234_5678,
            age: 0,
            release_thump: 0.0,
        }
    }
}

impl ClavVoice {
    #[inline]
    fn next_noise(&mut self) -> f32 {
        let mut x = self.rng_state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.rng_state = x;
        (x as f32 / u32::MAX as f32) * 2.0 - 1.0
    }

    #[inline]
    fn read_delay(&self, tap_samples: f32) -> f32 {
        let len = tap_samples.clamp(2.0, (MAX_DELAY_SAMPLES - 2) as f32);
        let idx_f = self.write_pos as f32 - len;
        let idx_wrapped = if idx_f < 0.0 {
            idx_f + MAX_DELAY_SAMPLES as f32
        } else {
            idx_f
        };
        let i0 = (idx_wrapped as usize) % MAX_DELAY_SAMPLES;
        let i1 = (i0 + 1) % MAX_DELAY_SAMPLES;
        let frac = idx_wrapped.fract();
        self.delay[i0] + (self.delay[i1] - self.delay[i0]) * frac
    }
}

/// Allocation-free struck-string waveguide Clavinet synthesizer.
pub struct Clavinet {
    rate: f32,
    voices: [ClavVoice; MAX_VOICES],
    params: ClavinetParams,
    eq_brilliant: BiquadFilter,
    eq_treble: BiquadFilter,
    eq_medium: BiquadFilter,
    eq_soft: BiquadFilter,
    note_counter: u64,
    bend_semitones: f32,
}

impl Clavinet {
    pub fn new(rate: u32) -> Self {
        let sr = rate.max(8_000) as f32;
        let mut inst = Self {
            rate: sr,
            voices: [ClavVoice::default(); MAX_VOICES],
            params: ClavinetParams::default(),
            eq_brilliant: BiquadFilter::unity(),
            eq_treble: BiquadFilter::unity(),
            eq_medium: BiquadFilter::unity(),
            eq_soft: BiquadFilter::unity(),
            note_counter: 0,
            bend_semitones: 0.0,
        };
        inst.retune_eq();
        inst
    }

    pub fn params(&self) -> ClavinetParams {
        self.params
    }

    pub fn set_params(&mut self, params: ClavinetParams) {
        self.params = ClavinetParams {
            mute_bar: params.mute_bar.clamp(0.0, 1.0),
            level: params.level.clamp(0.0, 2.0),
            ..params
        };
        self.retune_eq();
    }

    fn retune_eq(&mut self) {
        let sr = self.rate;
        self.eq_brilliant.set_coeffs(if self.params.brilliant {
            BiquadFilter::high_shelf(4_200.0, 5.5, sr)
        } else {
            BiquadFilter::unity()
        });
        self.eq_treble.set_coeffs(if self.params.treble {
            BiquadFilter::high_shelf(2_100.0, 4.0, sr)
        } else {
            BiquadFilter::unity()
        });
        self.eq_medium.set_coeffs(if self.params.medium {
            BiquadFilter::peak(850.0, 1.1, 4.5, sr)
        } else {
            BiquadFilter::unity()
        });
        self.eq_soft.set_coeffs(if self.params.soft {
            BiquadFilter::low_pass(1_800.0, 0.707, sr)
        } else {
            BiquadFilter::unity()
        });
    }

    pub fn note_on(&mut self, note: u8, velocity: u8) {
        if velocity == 0 {
            self.note_off(note);
            return;
        }
        self.note_counter += 1;
        let slot = self
            .voices
            .iter()
            .position(|v| !v.active)
            .unwrap_or_else(|| {
                self.voices
                    .iter()
                    .enumerate()
                    .min_by_key(|(_, v)| v.age)
                    .map_or(0, |(idx, _)| idx)
            });

        let freq = 440.0 * ((f32::from(note) - 69.0 + self.bend_semitones) / 12.0).exp2();
        let delay_len = (self.rate / freq.max(20.0)).clamp(4.0, (MAX_DELAY_SAMPLES - 4) as f32);
        let vel = f32::from(velocity) / 127.0;

        let v = &mut self.voices[slot];
        v.active = true;
        v.note = note;
        v.released = false;
        v.delay.fill(0.0);
        v.write_pos = 0;
        v.delay_len = delay_len;
        v.lp_state = 0.0;
        v.dc_prev_x = 0.0;
        v.dc_prev_y = 0.0;
        // Tangent strike burst duration (~1.5 ms)
        v.excite_rem = ((0.0015 * self.rate) as usize).clamp(4, 128);
        v.excite_amp = 0.35 + 0.65 * vel;
        v.rng_state = 0x9E37_79B9 ^ (u32::from(note) << 16) ^ (self.note_counter as u32);
        v.age = self.note_counter;
        v.release_thump = 0.0;
    }

    pub fn note_off(&mut self, note: u8) {
        for v in &mut self.voices {
            if v.active && v.note == note && !v.released {
                v.released = true;
                // Subtle mechanical tangent lift thump
                v.release_thump = 0.025;
            }
        }
    }

    #[inline]
    pub fn render_sample(&mut self) -> (f32, f32) {
        let mute = self.params.mute_bar;
        let pickup_ratio = match self.params.pickup {
            ClavinetPickup::PickupA => 0.14,
            ClavinetPickup::PickupB => 0.34,
        };
        let bend_factor = (self.bend_semitones / 12.0).exp2();

        let mut sum = 0.0f32;
        for v in &mut self.voices {
            if !v.active {
                continue;
            }
            let effective_len =
                (v.delay_len / bend_factor).clamp(4.0, (MAX_DELAY_SAMPLES - 4) as f32);
            let delayed = v.read_delay(effective_len);

            // Tangent key-release damping engages yarn damper strongly on release.
            let loop_gain = if v.released {
                0.86
            } else {
                0.9965 - mute * 0.055
            };
            let lp_coeff = if v.released { 0.35 } else { 0.55 - mute * 0.32 };
            v.lp_state += (delayed - v.lp_state) * lp_coeff;

            let mut excite = 0.0f32;
            if v.excite_rem > 0 {
                excite = v.next_noise() * v.excite_amp;
                v.excite_rem -= 1;
            }
            if v.release_thump > 1e-5 {
                excite -= v.release_thump;
                v.release_thump *= 0.85;
            }

            let next_sample = (v.lp_state * loop_gain + excite).clamp(-2.0, 2.0);
            v.delay[v.write_pos] = next_sample;

            // Pickup comb tap: difference between string wave at pickup and reflection
            let pickup_tap = v.read_delay(effective_len * pickup_ratio);
            let raw_pickup = next_sample - 0.65 * pickup_tap;

            // DC blocker
            let dc_y = raw_pickup - v.dc_prev_x + 0.995 * v.dc_prev_y;
            v.dc_prev_x = raw_pickup;
            v.dc_prev_y = dc_y;

            v.write_pos = (v.write_pos + 1) % MAX_DELAY_SAMPLES;
            sum += dc_y;

            if v.released && v.lp_state.abs() < 1e-5 && excite.abs() < 1e-5 {
                v.active = false;
            }
        }

        let mut eq = self.eq_brilliant.tick(sum);
        eq = self.eq_treble.tick(eq);
        eq = self.eq_medium.tick(eq);
        eq = self.eq_soft.tick(eq);

        let out = (eq * self.params.level * 0.5).clamp(-1.0, 1.0);
        (out, out)
    }
}

impl BlockProcessor for Clavinet {
    fn midi(&mut self, status: u8, data1: u8, data2: u8, _offset: u32) {
        match status & 0xF0 {
            0x90 => {
                if data2 > 0 {
                    self.note_on(data1, data2);
                } else {
                    self.note_off(data1);
                }
            }
            0x80 => self.note_off(data1),
            0xE0 => {
                let raw = (i32::from(data2) << 7) | i32::from(data1);
                self.bend_semitones = ((raw - 8192) as f32 / 8192.0) * 2.0;
            }
            0xB0 if data1 == 120 || data1 == 123 => {
                for v in &mut self.voices {
                    v.active = false;
                }
            }
            _ => {}
        }
    }

    fn process(&mut self, _input: (&[f32], &[f32]), out: (&mut [f32], &mut [f32])) {
        let n = out.0.len().min(out.1.len());
        for i in 0..n {
            let (l, r) = self.render_sample();
            out.0[i] = l;
            out.1[i] = r;
        }
    }

    fn latency_seconds(&self) -> f64 {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clavinet_waveguide_renders_and_damps_on_release() {
        let mut clav = Clavinet::new(48_000);
        clav.note_on(60, 110);
        let mut l = [0.0f32; 512];
        let mut r = [0.0f32; 512];
        clav.process((&[], &[]), (&mut l, &mut r));
        assert!(l.iter().all(|x| x.is_finite()));
        let peak_on = l.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(peak_on > 0.01);

        clav.note_off(60);
        for _ in 0..20 {
            clav.process((&[], &[]), (&mut l, &mut r));
        }
        let peak_released = l.iter().fold(0.0f32, |m, &x| m.max(x.abs()));
        assert!(peak_released < peak_on * 0.25);
    }

    #[test]
    fn clavinet_mute_bar_and_rocker_switches_change_output() {
        let mut open = Clavinet::new(48_000);
        open.set_params(ClavinetParams {
            mute_bar: 0.0,
            pickup: ClavinetPickup::PickupA,
            ..Default::default()
        });
        let mut muted = Clavinet::new(48_000);
        muted.set_params(ClavinetParams {
            mute_bar: 1.0,
            soft: true,
            brilliant: false,
            pickup: ClavinetPickup::PickupB,
            ..Default::default()
        });

        open.note_on(64, 100);
        muted.note_on(64, 100);
        let mut l_open = [0.0f32; 2048];
        let mut r_open = [0.0f32; 2048];
        let mut l_muted = [0.0f32; 2048];
        let mut r_muted = [0.0f32; 2048];
        open.process((&[], &[]), (&mut l_open, &mut r_open));
        muted.process((&[], &[]), (&mut l_muted, &mut r_muted));

        let tail_open: f32 = l_open[1500..].iter().map(|x| x.abs()).sum();
        let tail_muted: f32 = l_muted[1500..].iter().map(|x| x.abs()).sum();
        assert!(tail_muted < tail_open);
    }
}
