// SPDX-License-Identifier: GPL-3.0-or-later

//! Original, allocation-free nonlinear distortion and half-cycle glitch DSP processors
//! implemented from first-principles math.

/// Sample-rate-normalized per-sample slew-rate limiter distortion with smoothed limit
/// updates, optional 1-pole tone low-pass, and wet/dry mix.
#[derive(Clone, Debug)]
pub struct SlewDistortion {
    sr: f32,
    drive: f32,
    target_max_slew: f32,
    current_max_slew: f32,
    smooth_coeff: f32,
    tone_coeff: f32,
    mix: f32,
    prev_out: [f32; 2],
    tone_state: [f32; 2],
}

impl Default for SlewDistortion {
    fn default() -> Self {
        Self::new(48_000.0)
    }
}

impl SlewDistortion {
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let mut s = Self {
            sr,
            drive: 1.0,
            target_max_slew: 0.25,
            current_max_slew: 0.25,
            smooth_coeff: 1.0 - (-1.0 / (0.005 * sr)).exp(),
            tone_coeff: 1.0,
            mix: 1.0,
            prev_out: [0.0; 2],
            tone_state: [0.0; 2],
        };
        s.retune(sr, 0.0, 0.5, 6_000.0, 1.0);
        s.current_max_slew = s.target_max_slew;
        s
    }

    /// Updates parameters (no allocation).
    /// - `drive_db`: input gain in dB (`0.0..=36.0`)
    /// - `slew_norm`: normalized slew limit (`0.0` = heavy slew limiting, `1.0` = nearly open)
    /// - `tone_hz`: 1-pole low-pass cutoff in Hz (`200.0..=16_000.0`)
    /// - `mix`: wet/dry ratio (`0.0..=1.0`)
    pub fn retune(
        &mut self,
        sample_rate: f32,
        drive_db: f32,
        slew_norm: f32,
        tone_hz: f32,
        mix: f32,
    ) {
        self.sr = sample_rate.max(8_000.0);
        self.smooth_coeff = 1.0 - (-1.0 / (0.005 * self.sr)).exp();
        self.drive = 10.0_f32.powf(drive_db.clamp(0.0, 36.0) / 20.0);
        // Scale rate per second by sample rate so grit stays consistent across 44.1/48/96 kHz.
        let s = slew_norm.clamp(0.0, 1.0);
        let units_per_sec = 800.0 * (40.0_f32).powf(s); // 800 .. 32_000 units/sec
        self.target_max_slew = (units_per_sec / self.sr).max(1e-5);
        let fc = tone_hz.clamp(200.0, (self.sr * 0.45).max(200.0));
        self.tone_coeff = 1.0 - (-core::f32::consts::TAU * fc / self.sr).exp();
        self.mix = mix.clamp(0.0, 1.0);
    }

    #[inline]
    pub fn tick(&mut self, ch: usize, input: f32) -> f32 {
        let dry = if input.is_finite() { input } else { 0.0 };
        let ch = ch & 1;
        // Smooth slew limit to prevent zipper noise.
        self.current_max_slew += (self.target_max_slew - self.current_max_slew) * self.smooth_coeff;
        let max_slew = self.current_max_slew;

        let driven = (dry * self.drive).clamp(-8.0, 8.0);
        let prev = self.prev_out[ch];
        let delta = (driven - prev).clamp(-max_slew, max_slew);
        let mut y = prev + delta;
        if y.abs() < 1e-20 || !y.is_finite() {
            y = 0.0;
        }
        self.prev_out[ch] = y;

        // 1-pole tone low-pass filter
        let mut t = self.tone_state[ch] + (y - self.tone_state[ch]) * self.tone_coeff;
        if t.abs() < 1e-20 || !t.is_finite() {
            t = 0.0;
        }
        self.tone_state[ch] = t;

        dry * (1.0 - self.mix) + t.clamp(-2.0, 2.0) * self.mix
    }

    pub fn reset(&mut self) {
        self.prev_out = [0.0; 2];
        self.tone_state = [0.0; 2];
        self.current_max_slew = self.target_max_slew;
    }
}

/// Deterministic zero-crossing half-cycle glitch processor.
/// On each zero crossing, a fast xorshift32 PRNG decides (using `probability`) whether to
/// multiply the upcoming half-cycle by `multiplier` (`0.0` = dropout, `0.5` = soften,
/// `-1.0` = polarity inversion).
#[derive(Clone, Debug)]
pub struct HalfCycleGlitch {
    probability: f32,
    multiplier: f32,
    mix: f32,
    seed: u32,
    rng: [u32; 2],
    prev_sign: [bool; 2],
    active_gain: [f32; 2],
}

impl Default for HalfCycleGlitch {
    fn default() -> Self {
        Self::new(0x5A17_9E37)
    }
}

impl HalfCycleGlitch {
    pub fn new(seed: u32) -> Self {
        let s = if seed == 0 { 0x6D2B_79F5 } else { seed };
        Self {
            probability: 0.0,
            multiplier: -1.0,
            mix: 1.0,
            seed: s,
            rng: [s, s ^ 0x9E37_79B9],
            prev_sign: [false; 2],
            active_gain: [1.0; 2],
        }
    }

    pub fn retune(&mut self, probability: f32, multiplier: f32, mix: f32) {
        self.probability = probability.clamp(0.0, 1.0);
        self.multiplier = multiplier.clamp(-1.0, 1.0);
        self.mix = mix.clamp(0.0, 1.0);
    }

    #[inline]
    fn next_unit_f32(&mut self, ch: usize) -> f32 {
        let mut x = self.rng[ch];
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        if x == 0 {
            x = self.seed;
        }
        self.rng[ch] = x;
        (x as f32) / (u32::MAX as f32)
    }

    #[inline]
    pub fn tick(&mut self, ch: usize, input: f32) -> f32 {
        let dry = if input.is_finite() { input } else { 0.0 };
        let ch = ch & 1;
        let sign = dry >= 0.0;
        if sign != self.prev_sign[ch] {
            self.prev_sign[ch] = sign;
            let roll = self.next_unit_f32(ch);
            self.active_gain[ch] = if roll < self.probability {
                self.multiplier
            } else {
                1.0
            };
        }
        let wet = dry * self.active_gain[ch];
        dry * (1.0 - self.mix) + wet * self.mix
    }

    pub fn reset(&mut self) {
        self.rng = [self.seed, self.seed ^ 0x9E37_79B9];
        self.prev_sign = [false; 2];
        self.active_gain = [1.0; 2];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slew_distortion_clamps_slope_and_scales_with_sample_rate() {
        let mut s48 = SlewDistortion::new(48_000.0);
        s48.retune(48_000.0, 0.0, 0.0, 16_000.0, 1.0);
        s48.reset();
        let mut s96 = SlewDistortion::new(96_000.0);
        s96.retune(96_000.0, 0.0, 0.0, 16_000.0, 1.0);
        s96.reset();

        let y48_step = s48.tick(0, 1.0);
        let y96_step = s96.tick(0, 1.0);
        assert!(y48_step.is_finite() && y96_step.is_finite());
        assert!(y48_step > 0.0 && y48_step < 0.1);
        // At double the sample rate, the per-sample slew step is smaller.
        assert!(y96_step < y48_step);

        // Silence produces finite zero.
        s48.reset();
        for _ in 0..32 {
            assert_eq!(s48.tick(0, 0.0), 0.0);
        }
    }

    #[test]
    fn half_cycle_glitch_handles_dropout_polarity_flip_and_deterministic_reset() {
        let mut g_drop = HalfCycleGlitch::new(12345);
        g_drop.retune(1.0, 0.0, 1.0);
        assert_eq!(g_drop.tick(0, 0.5), 0.0);
        assert_eq!(g_drop.tick(0, -0.5), 0.0);

        let mut g_flip = HalfCycleGlitch::new(12345);
        g_flip.retune(1.0, -1.0, 1.0);
        assert_eq!(g_flip.tick(0, 0.5), -0.5);
        assert_eq!(g_flip.tick(0, -0.5), 0.5);

        let mut g_det = HalfCycleGlitch::new(42);
        g_det.retune(0.5, -1.0, 1.0);
        let wave: Vec<f32> = (0..64).map(|i| (i as f32 * 0.4).sin()).collect();
        let run1: Vec<f32> = wave.iter().map(|&x| g_det.tick(0, x)).collect();
        g_det.reset();
        let run2: Vec<f32> = wave.iter().map(|&x| g_det.tick(0, x)).collect();
        assert_eq!(run1, run2);
        assert!(run1.iter().all(|v| v.is_finite()));
    }
}
