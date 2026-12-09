//! Master-bus tonal analysis adapted from bramble-apps/echoes-pro-studio (GPL-3.0).

use crate::fx::{Biquad, Shape, MAX_FX_PARAMS};
use crate::meter::{self, LoudnessMeter, TP_PHASES, TP_TAPS};

pub const BANDS: [f32; 10] = [
    31.5, 63.0, 125.0, 250.0, 500.0, 1000.0, 2000.0, 4000.0, 8000.0, 16000.0,
];
const TARGET: [f32; 10] = [1.5, 3.0, 2.5, 1.0, 0.0, 0.0, -2.0, -4.0, -6.5, -11.0];
pub const BAND_START: usize = 5;
pub const LEVEL: usize = 4;
pub const WIDTH: usize = 1;
const AMOUNT: usize = 3;

#[derive(Clone, Debug)]
pub struct Analysis {
    pub eq: [f32; BANDS.len()],
    pub lufs: f32,
    pub width_percent: f32,
}

fn eq_coeffs(sr: f32, eq: [f32; BANDS.len()], amount: f32) -> [Biquad; BANDS.len()] {
    core::array::from_fn(|i| {
        let gain = eq[i] * amount;
        if gain.abs() < 0.001 || BANDS[i] >= sr * 0.45 {
            Biquad::unity()
        } else {
            Biquad::make(Shape::Peak, BANDS[i], 1.41, gain, sr)
        }
    })
}

fn shape(filters: &mut [[Biquad; BANDS.len()]; 2], width: f32, l: f32, r: f32) -> [f32; 2] {
    let m = (l + r) * 0.5;
    let s = (l - r) * (0.5 * width);
    let [left, right] = filters;
    [
        left.iter_mut().fold(m + s, |x, f| f.tick(x)),
        right.iter_mut().fold(m - s, |x, f| f.tick(x)),
    ]
}

/// Offline stereo analysis. The target is a neutral tonal curve, or another stereo render.
pub fn analyze(
    samples: &[f32],
    sr: f32,
    reference: Option<(&[f32], f32)>,
    amount: f32,
    cancelled: impl Fn() -> bool,
) -> Option<Analysis> {
    let (measured, width_percent) = profile(samples, sr, &cancelled)?;
    let desired = match reference {
        Some((samples, sr)) => profile(samples, sr, &cancelled)?.0,
        None => TARGET,
    };
    let raw = core::array::from_fn::<_, { BANDS.len() }, _>(|i| {
        if BANDS[i] >= sr * 0.45 || measured[i] < -45.0 {
            0.0
        } else {
            (0.6 * (desired[i] - measured[i])).clamp(-4.0, 4.0)
        }
    });
    let eq = core::array::from_fn(|i| {
        0.25 * raw[i.saturating_sub(1)] + 0.5 * raw[i] + 0.25 * raw[(i + 1).min(raw.len() - 1)]
    });
    let mut filters = [eq_coeffs(sr, eq, amount.clamp(0.0, 1.0)); 2];
    let mut meter = LoudnessMeter::new(sr, 2);
    for (i, &[left, right]) in samples.as_chunks::<2>().0.iter().enumerate() {
        if i % 4096 == 0 && cancelled() {
            return None;
        }
        let [l, r] = shape(&mut filters, width_percent * 0.01, left, right);
        meter.process_sample(l, r);
    }
    let lufs = meter.integrated_lufs();
    (lufs > -70.0 && lufs.is_finite()).then_some(Analysis {
        eq,
        lufs,
        width_percent,
    })
}

fn profile(
    samples: &[f32],
    sr: f32,
    cancelled: &impl Fn() -> bool,
) -> Option<([f32; BANDS.len()], f32)> {
    if !(8_000.0..=384_000.0).contains(&sr) || samples.len() < 2 {
        return None;
    }
    let mut energy = [0.0_f64; BANDS.len()];
    let mut filters = BANDS.map(|hz| [Biquad::make(Shape::Band, hz, 1.41, 0.0, sr); 2]);
    let (mut mid, mut side) = (0.0_f64, 0.0_f64);
    for (i, &[l, r]) in samples.as_chunks::<2>().0.iter().enumerate() {
        if i % 4096 == 0 && cancelled() {
            return None;
        }
        if !l.is_finite() || !r.is_finite() {
            return None;
        }
        mid += (f64::from(l) + f64::from(r)).powi(2);
        side += (f64::from(l) - f64::from(r)).powi(2);
        for (i, [a, b]) in filters.iter_mut().enumerate() {
            if BANDS[i] < sr * 0.45 {
                energy[i] += f64::from(a.tick(l)).powi(2) + f64::from(b.tick(r)).powi(2);
            }
        }
    }
    if mid + side < 1e-10 {
        return None;
    }
    let levels = energy.map(|v| (10.0 * (v / samples.len() as f64).max(1e-20).log10()) as f32);
    let centre = (levels[4] + levels[5]) * 0.5;
    let ratio = side / (mid + side);
    let width = if ratio < 0.03 && ratio > 1e-8 {
        120.0
    } else if ratio > 0.33 {
        75.0
    } else {
        100.0
    };
    Some((levels.map(|v| v - centre), width))
}

pub(crate) fn latency(sr: f32) -> usize {
    (0.003 * sr.clamp(8_000.0, 384_000.0)).round() as usize
}

#[derive(Clone, Debug)]
struct Minimum {
    entries: Vec<(usize, f32)>,
    head: usize,
    len: usize,
}

impl Minimum {
    fn new(capacity: usize) -> Self {
        Self {
            entries: vec![(0, 0.0); capacity],
            head: 0,
            len: 0,
        }
    }

    fn push(&mut self, now: usize, value: f32) -> f32 {
        let cap = self.entries.len();
        if self.len != 0 && now.wrapping_sub(self.entries[self.head].0) >= cap {
            self.head = (self.head + 1) % cap;
            self.len -= 1;
        }
        while self.len != 0 && self.entries[(self.head + self.len - 1) % cap].1 >= value {
            self.len -= 1;
        }
        self.entries[(self.head + self.len) % cap] = (now, value);
        self.len += 1;
        self.entries[self.head].1
    }
}

#[derive(Clone, Debug)]
pub(crate) struct Mastering {
    filters: [[Biquad; BANDS.len()]; 2],
    width: f32,
    trim: f32,
    ceiling: f32,
    gain: f32,
    release: f32,
    coefs: [[f32; TP_PHASES]; TP_TAPS],
    history: [[f32; TP_TAPS]; 2],
    delay: Vec<[f32; 2]>,
    pos: usize,
    frame: usize,
    minimum: Minimum,
}

impl Mastering {
    pub(crate) fn new(sr: f32) -> Self {
        let len = latency(sr);
        Self {
            filters: [[Biquad::unity(); BANDS.len()]; 2],
            width: 1.0,
            trim: 1.0,
            ceiling: 1.0,
            gain: 1.0,
            release: 1.0 - (-1.0 / (0.095 * sr)).exp(),
            coefs: meter::true_peak_kernel(),
            history: [[0.0; TP_TAPS]; 2],
            delay: vec![[0.0; 2]; len],
            pos: 0,
            frame: 0,
            minimum: Minimum::new(len + 1),
        }
    }

    pub(crate) fn retune(&mut self, p: &[f32; MAX_FX_PARAMS], sr: f32) {
        self.width = p[WIDTH] * 0.01;
        self.trim = if p[LEVEL] > -80.0 {
            meter::db_to_gain((p[0] - p[LEVEL]).clamp(-24.0, 24.0))
        } else {
            1.0
        };
        self.ceiling = meter::db_to_gain(p[2] - 0.15);
        let eq = core::array::from_fn(|i| p[BAND_START + i]);
        let filters = eq_coeffs(sr, eq, p[AMOUNT] * 0.01);
        for ch in &mut self.filters {
            for (old, new) in ch.iter_mut().zip(filters) {
                *old = old.retuned(new);
            }
        }
    }

    pub(crate) fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        let frame = shape(&mut self.filters, self.width, l, r).map(|s| s * self.trim);
        let mut peak = 0.0f32;
        for (h, input) in self.history.iter_mut().zip(frame) {
            h.copy_within(..TP_TAPS - 1, 1);
            h[0] = input;
            peak = peak.max(meter::true_peak_4x(&self.coefs, h));
        }
        let need = if peak > self.ceiling {
            self.ceiling / peak
        } else {
            1.0
        };
        let len = self.delay.len();
        let gain = self.minimum.push(self.frame, need);
        if gain < self.gain {
            self.gain = gain;
        } else {
            self.gain += (gain - self.gain) * self.release;
        }
        let [l, r] = std::mem::replace(&mut self.delay[self.pos], frame);
        self.pos = (self.pos + 1) % len;
        self.frame = self.frame.wrapping_add(1);
        (l * self.gain, r * self.gain)
    }

    pub(crate) fn gain(&self) -> f32 {
        self.gain
    }

    pub(crate) fn reset(&mut self) {
        self.pos = 0;
        self.frame = 0;
        self.gain = 1.0;
        self.delay.fill([0.0; 2]);
        self.minimum.len = 0;
        self.history.fill([0.0; TP_TAPS]);
        self.filters = self.filters.map(|ch| ch.map(Biquad::cleared));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fx::{Fx, FxKind};

    #[test]
    fn silence_is_not_analyzed_and_reference_matching_recovers_the_same_curve() {
        assert!(analyze(&[0.0; 128], 48_000.0, None, 1.0, || false).is_none());
        let mix: Vec<f32> = (0..48_000)
            .flat_map(|n| {
                let a = (core::f32::consts::TAU * 880.0 * n as f32 / 48_000.0).sin() * 0.13;
                let b = (core::f32::consts::TAU * 220.0 * n as f32 / 48_000.0).sin() * 0.10;
                [a + b, a]
            })
            .collect();
        assert!(analyze(&mix, 48_000.0, None, 1.0, || true).is_none());
        let Some(profile) = analyze(&mix, 48_000.0, Some((&mix, 48_000.0)), 1.0, || false) else {
            panic!("a one-second stereo tone should be measurable");
        };
        assert_eq!(profile.eq, [0.0; BANDS.len()]);
        let kind = FxKind::MasteringAssistant;
        let mut p = kind.defaults();
        p[LEVEL] = profile.lufs;
        p[WIDTH] = profile.width_percent;
        let mut fx = Fx::new(kind, p, false, 48_000.0).clone();
        let mut m = LoudnessMeter::new(48_000.0, 2);
        for &[left, right] in mix.as_chunks::<2>().0 {
            let (l, r) = fx.process(left, right);
            m.process_sample(l, r);
        }
        assert!((m.integrated_lufs() - p[0]).abs() < 0.2);
    }

    #[test]
    fn true_peak_limiter_does_not_allocate_and_limits_intersample_peaks() {
        let kind = FxKind::MasteringAssistant;
        let p = kind.defaults();
        let mut fx = Fx::new(kind, p, false, 48_000.0);
        let mut m = LoudnessMeter::new(48_000.0, 2);
        assert_no_alloc::assert_no_alloc(|| {
            for n in 0..12_000 {
                let t =
                    core::f32::consts::FRAC_PI_2 * (n % 4) as f32 + core::f32::consts::FRAC_PI_4;
                let (l, r) = fx.process(t.sin() * 1.2, t.sin() * -1.1);
                m.process_sample(l, r);
            }
        });
        assert!(m.true_peak_db() < p[2] && m.true_peak_db() > p[2] - 1.0);
    }
}
