// Copyright (C) 2026 Bramble Office (bramble-apps/echoes-pro-studio), GPL-3.0.
// Adapted for Dōri from `bramble-apps/echoes-pro-studio` (`crates/lg-fx/src/pedalboard.rs`).
// SPDX-License-Identifier: GPL-3.0-or-later

//! Real-time Stomp Board / Amp-Cabinet dual-bus split and mix routing.
//!
//! Models a parallel or frequency-crossover two-bus router (Bus A and Bus B) with fixed-size
//! pre-allocated buffers so it executes without heap allocations on the audio thread.

use core::f32::consts::FRAC_1_SQRT_2;

/// Maximum block size supported by [`SplitBusRouter`].
pub const MAX_SPLIT_BLOCK: usize = 1024;

/// How the splitter feeds Bus A and Bus B.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SplitMode {
    /// Both buses receive the full-bandwidth input signal.
    #[default]
    Parallel,
    /// Linkwitz-Riley 4th-order crossover: lows go to Bus A, highs go to Bus B.
    Crossover,
}

/// Which buses the mixer outputs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BusMixMode {
    /// Output Bus A only (scaled by `1.0 - mix` or `mix`).
    AOnly,
    /// Crossfade between Bus A and Bus B according to `mix`.
    #[default]
    AB,
    /// Output Bus B only.
    BOnly,
}

/// Transposed direct-form II biquad stage (allocation-free).
#[derive(Clone, Copy, Debug, Default)]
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
    #[inline]
    fn run(&mut self, x: f32) -> f32 {
        let y = self.b0 * x + self.z1;
        self.z1 = self.b1 * x - self.a1 * y + self.z2;
        self.z2 = self.b2 * x - self.a2 * y;
        y
    }

    fn set_lowpass(&mut self, sample_rate: f32, freq_hz: f32) {
        let freq = freq_hz.clamp(20.0, (sample_rate * 0.45).max(20.0));
        let w0 = 2.0 * core::f32::consts::PI * freq / sample_rate.max(1.0);
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 / (2.0 * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let b1 = (1.0 - cos_w0) / a0;
        self.b0 = 0.5 * b1;
        self.b1 = b1;
        self.b2 = self.b0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn set_highpass(&mut self, sample_rate: f32, freq_hz: f32) {
        let freq = freq_hz.clamp(20.0, (sample_rate * 0.45).max(20.0));
        let w0 = 2.0 * core::f32::consts::PI * freq / sample_rate.max(1.0);
        let (sin_w0, cos_w0) = w0.sin_cos();
        let alpha = sin_w0 / (2.0 * FRAC_1_SQRT_2);
        let a0 = 1.0 + alpha;
        let b0 = (1.0 + cos_w0) * 0.5 / a0;
        self.b0 = b0;
        self.b1 = -(1.0 + cos_w0) / a0;
        self.b2 = b0;
        self.a1 = (-2.0 * cos_w0) / a0;
        self.a2 = (1.0 - alpha) / a0;
    }

    fn reset(&mut self) {
        self.z1 = 0.0;
        self.z2 = 0.0;
    }
}

/// Parameters controlling [`SplitBusRouter::process`].
#[derive(Clone, Copy, Debug)]
pub struct SplitConfig {
    pub split_mode: SplitMode,
    pub crossover_hz: f32,
    pub mix_mode: BusMixMode,
    /// `0.0` = all Bus A, `1.0` = all Bus B.
    pub mix: f32,
    /// Pan for Bus A (`-1.0..=1.0`).
    pub pan_a: f32,
    /// Pan for Bus B (`-1.0..=1.0`).
    pub pan_b: f32,
}

impl Default for SplitConfig {
    fn default() -> Self {
        Self {
            split_mode: SplitMode::Parallel,
            crossover_hz: 800.0,
            mix_mode: BusMixMode::AB,
            mix: 0.5,
            pan_a: 0.0,
            pan_b: 0.0,
        }
    }
}

/// Fixed-buffer dual-bus splitter and mixer for Stomp Board / Amp-Cabinet routing.
#[derive(Clone, Debug)]
pub struct SplitBusRouter {
    sample_rate: f32,
    crossover_hz: f32,
    /// Per-channel `[LP1, LP2, HP1, HP2]` Linkwitz-Riley 4th-order filters.
    filters: [[Biquad; 4]; 2],
    bus_a: [[f32; MAX_SPLIT_BLOCK]; 2],
    bus_b: [[f32; MAX_SPLIT_BLOCK]; 2],
}

impl SplitBusRouter {
    /// Creates a new router initialized at `sample_rate`.
    pub fn new(sample_rate: f32) -> Self {
        let mut router = Self {
            sample_rate: sample_rate.max(1.0),
            crossover_hz: 800.0,
            filters: [[Biquad::default(); 4]; 2],
            bus_a: [[0.0; MAX_SPLIT_BLOCK]; 2],
            bus_b: [[0.0; MAX_SPLIT_BLOCK]; 2],
        };
        router.update_crossover(800.0);
        router
    }

    /// Updates the crossover frequency when it changes.
    pub fn update_crossover(&mut self, freq_hz: f32) {
        self.crossover_hz = freq_hz;
        for ch in &mut self.filters {
            ch[0].set_lowpass(self.sample_rate, freq_hz);
            ch[1].set_lowpass(self.sample_rate, freq_hz);
            ch[2].set_highpass(self.sample_rate, freq_hz);
            ch[3].set_highpass(self.sample_rate, freq_hz);
        }
    }

    /// Clears all filter states.
    pub fn reset(&mut self) {
        for ch in &mut self.filters {
            for bq in ch {
                bq.reset();
            }
        }
    }

    pub(crate) fn split_frame(
        &mut self,
        l: f32,
        r: f32,
        mode: SplitMode,
    ) -> ((f32, f32), (f32, f32)) {
        if mode == SplitMode::Parallel {
            return ((l, r), (l, r));
        }
        let [[l1, l2, h1, h2], [l3, l4, h3, h4]] = &mut self.filters;
        (
            (l2.run(l1.run(l)), l4.run(l3.run(r))),
            (h2.run(h1.run(l)), h4.run(h3.run(r))),
        )
    }

    /// Splits `(left, right)` into Bus A and Bus B, runs `process_a` and `process_b` on each bus,
    /// and mixes them back into `(left, right)`.
    pub fn process<FA, FB>(
        &mut self,
        left: &mut [f32],
        right: &mut [f32],
        cfg: SplitConfig,
        mut process_a: FA,
        mut process_b: FB,
    ) where
        FA: FnMut(&mut [f32], &mut [f32]),
        FB: FnMut(&mut [f32], &mut [f32]),
    {
        if (cfg.crossover_hz - self.crossover_hz).abs() > 0.1 {
            self.update_crossover(cfg.crossover_hz);
        }

        let total = left.len().min(right.len());
        let mut offset = 0;
        while offset < total {
            let n = (total - offset).min(MAX_SPLIT_BLOCK);
            let l_chunk = &mut left[offset..offset + n];
            let r_chunk = &mut right[offset..offset + n];

            let [al, ar] = &mut self.bus_a;
            let [bl, br] = &mut self.bus_b;

            match cfg.split_mode {
                SplitMode::Parallel => {
                    al[..n].copy_from_slice(l_chunk);
                    ar[..n].copy_from_slice(r_chunk);
                    bl[..n].copy_from_slice(l_chunk);
                    br[..n].copy_from_slice(r_chunk);
                }
                SplitMode::Crossover => {
                    for i in 0..n {
                        let xl = l_chunk[i];
                        let lo_l = self.filters[0][0].run(xl);
                        let lo_l = self.filters[0][1].run(lo_l);
                        let hi_l = self.filters[0][2].run(xl);
                        let hi_l = self.filters[0][3].run(hi_l);
                        al[i] = lo_l;
                        bl[i] = hi_l;

                        let xr = r_chunk[i];
                        let lo_r = self.filters[1][0].run(xr);
                        let lo_r = self.filters[1][1].run(lo_r);
                        let hi_r = self.filters[1][2].run(xr);
                        let hi_r = self.filters[1][3].run(hi_r);
                        ar[i] = lo_r;
                        br[i] = hi_r;
                    }
                }
            }

            process_a(&mut al[..n], &mut ar[..n]);
            process_b(&mut bl[..n], &mut br[..n]);

            for i in 0..n {
                (l_chunk[i], r_chunk[i]) = mix_frame((al[i], ar[i]), (bl[i], br[i]), cfg);
            }

            offset += n;
        }
    }
}

pub(crate) fn mix_frame(a: (f32, f32), b: (f32, f32), cfg: SplitConfig) -> (f32, f32) {
    let pan = |p: f32| {
        let p = p.clamp(-1.0, 1.0);
        ((1.0 - p).min(1.0), (1.0 + p).min(1.0))
    };
    let (al, ar) = pan(cfg.pan_a);
    let (bl, br) = pan(cfg.pan_b);
    let mix = cfg.mix.clamp(0.0, 1.0);
    let (ga, gb) = match cfg.mix_mode {
        BusMixMode::AOnly => (mix, 0.0),
        BusMixMode::AB if cfg.split_mode == SplitMode::Crossover => {
            ((2.0 * (1.0 - mix)).min(1.0), (2.0 * mix).min(1.0))
        }
        BusMixMode::AB => (1.0 - mix, mix),
        BusMixMode::BOnly => (0.0, mix),
    };
    (a.0 * ga * al + b.0 * gb * bl, a.1 * ga * ar + b.1 * gb * br)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_dry_pass_is_allocation_free_and_finite() {
        let mut router = SplitBusRouter::new(48_000.0);
        let mut l = [0.5_f32; 256];
        let mut r = [-0.25_f32; 256];
        assert_no_alloc::assert_no_alloc(|| {
            router.process(
                &mut l,
                &mut r,
                SplitConfig::default(),
                |_al, _ar| {},
                |_bl, _br| {},
            );
        });
        assert!((l[128] - 0.5).abs() < 1e-6);
        assert!((r[128] + 0.25).abs() < 1e-6);
    }

    #[test]
    fn crossover_splits_without_nan_or_inf() {
        let mut router = SplitBusRouter::new(48_000.0);
        let mut l = [0.0_f32; 512];
        let mut r = [0.0_f32; 512];
        for i in 0..512 {
            let s = (2.0 * core::f32::consts::PI * 440.0 * i as f32 / 48_000.0).sin();
            l[i] = s;
            r[i] = s;
        }
        let cfg = SplitConfig {
            split_mode: SplitMode::Crossover,
            crossover_hz: 800.0,
            ..SplitConfig::default()
        };
        router.process(&mut l, &mut r, cfg, |_, _| {}, |_, _| {});
        assert!(l.iter().all(|v| v.is_finite()));
        assert!(r.iter().all(|v| v.is_finite()));
        let rms = |s: &[f32]| (s.iter().map(|x| x * x).sum::<f32>() / s.len() as f32).sqrt();
        assert!((rms(&l[128..]) - FRAC_1_SQRT_2).abs() < 0.02);
    }
}
