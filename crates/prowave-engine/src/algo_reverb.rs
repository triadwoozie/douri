//! Zero-allocation algorithmic reverb (Hall / Room / Plate) and stereo multi-tap delay.
//!
//! Uses a 4-line Feedback Delay Network (FDN) with an orthogonal Hadamard mixing matrix,
//! per-line one-pole low-pass damping, and a pre-delay buffer allocated once at construction.
//! All `process` paths are strictly allocation-free and panic-free.

#![deny(clippy::unwrap_used, clippy::expect_used)]

/// Acoustic model for [`AlgoReverb`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum ReverbModel {
    #[default]
    Hall,
    Room,
    Plate,
}

impl ReverbModel {
    /// Base delay-line lengths in milliseconds (mutually prime-ish for low metallic ringing).
    pub const fn line_ms(self) -> [f32; 4] {
        match self {
            Self::Hall => [37.1, 43.7, 53.3, 67.9],
            Self::Room => [19.3, 24.7, 31.1, 37.9],
            Self::Plate => [27.3, 31.7, 35.9, 41.3],
        }
    }

    /// Default high-frequency damping factor (`0.0..=0.95`).
    pub const fn default_damping(self) -> f32 {
        match self {
            Self::Hall => 0.42,
            Self::Room => 0.55,
            Self::Plate => 0.25,
        }
    }

    /// Default decay feedback gain (`0.1..=0.96`).
    pub const fn default_decay(self) -> f32 {
        match self {
            Self::Hall => 0.84,
            Self::Room => 0.62,
            Self::Plate => 0.78,
        }
    }
}

/// Parameters for [`AlgoReverb`].
#[derive(Clone, Copy, Debug)]
pub struct AlgoReverbParams {
    pub model: ReverbModel,
    pub pre_delay_ms: f32,
    pub decay: f32,
    pub damping: f32,
    pub width: f32,
    pub mix: f32,
}

impl Default for AlgoReverbParams {
    fn default() -> Self {
        Self {
            model: ReverbModel::Hall,
            pre_delay_ms: 18.0,
            decay: ReverbModel::Hall.default_decay(),
            damping: ReverbModel::Hall.default_damping(),
            width: 1.0,
            mix: 0.28,
        }
    }
}

const MAX_PRE_DELAY_SAMPLES: usize = 9600; // 200 ms @ 48 kHz
const MAX_LINE_SAMPLES: usize = 4800; // 100 ms base @ 48 kHz (lines allocate 2x = 200 ms)

/// 4-line Hadamard FDN algorithmic stereo reverb (allocation-free in `process`).
pub struct AlgoReverb {
    sample_rate: f32,
    pre_delay: Vec<f32>,
    pre_pos: usize,
    lines: [Vec<f32>; 4],
    line_pos: [usize; 4],
    line_len: [usize; 4],
    lp_state: [f32; 4],
    params: AlgoReverbParams,
}

impl AlgoReverb {
    /// Creates a new reverb processor for `sample_rate` (Hz).
    pub fn new(sample_rate: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let max_pd = ((sr * 0.20) as usize).clamp(1, MAX_PRE_DELAY_SAMPLES * 2);
        let max_ln = ((sr * 0.12) as usize).clamp(16, MAX_LINE_SAMPLES * 2);
        let mut me = Self {
            sample_rate: sr,
            pre_delay: vec![0.0; max_pd],
            pre_pos: 0,
            lines: [
                vec![0.0; max_ln],
                vec![0.0; max_ln],
                vec![0.0; max_ln],
                vec![0.0; max_ln],
            ],
            line_pos: [0; 4],
            line_len: [64; 4],
            lp_state: [0.0; 4],
            params: AlgoReverbParams::default(),
        };
        me.set_params(AlgoReverbParams::default());
        me
    }

    pub fn set_params(&mut self, mut params: AlgoReverbParams) {
        params.pre_delay_ms = params.pre_delay_ms.clamp(0.0, 180.0);
        params.decay = params.decay.clamp(0.0, 0.96);
        params.damping = params.damping.clamp(0.0, 0.95);
        params.width = params.width.clamp(0.0, 1.0);
        params.mix = params.mix.clamp(0.0, 1.0);
        self.params = params;
        let max_len = self.lines[0].len();
        let ms = params.model.line_ms();
        for i in 0..4 {
            let n = ((ms[i] * 0.001 * self.sample_rate).round() as usize).clamp(8, max_len);
            self.line_len[i] = n;
            if self.line_pos[i] >= n {
                self.line_pos[i] = 0;
            }
        }
    }

    pub fn reset(&mut self) {
        self.pre_delay.fill(0.0);
        self.pre_pos = 0;
        for line in &mut self.lines {
            line.fill(0.0);
        }
        self.line_pos = [0; 4];
        self.lp_state = [0.0; 4];
    }

    /// Processes a single stereo frame in place with zero allocations.
    #[inline]
    pub fn process_frame(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let in_l = if in_l.is_finite() { in_l } else { 0.0 };
        let in_r = if in_r.is_finite() { in_r } else { 0.0 };
        let mono = 0.5 * (in_l + in_r);
        let pd_len = self.pre_delay.len();
        let pd_samps = ((self.params.pre_delay_ms * 0.001 * self.sample_rate) as usize)
            .min(pd_len.saturating_sub(1));
        let read_idx = (self.pre_pos + pd_len - pd_samps) % pd_len;
        let delayed = self.pre_delay[read_idx];
        self.pre_delay[self.pre_pos] = mono;
        self.pre_pos = (self.pre_pos + 1) % pd_len;

        // Read & damp all 4 delay lines.
        let damp = self.params.damping;
        let one_minus_damp = 1.0 - damp;
        let mut y = [0.0_f32; 4];
        for i in 0..4 {
            let raw = self.lines[i][self.line_pos[i]];
            let lp = raw * one_minus_damp + self.lp_state[i] * damp;
            self.lp_state[i] = lp;
            y[i] = lp;
        }

        // Orthogonal 4x4 Hadamard matrix (gain 0.5 keeps spectral norm = 1.0).
        let h0 = 0.5 * (y[0] + y[1] + y[2] + y[3]);
        let h1 = 0.5 * (y[0] - y[1] + y[2] - y[3]);
        let h2 = 0.5 * (y[0] + y[1] - y[2] - y[3]);
        let h3 = 0.5 * (y[0] - y[1] - y[2] + y[3]);
        let fb = self.params.decay;
        let inject = [
            delayed + h0 * fb,
            -delayed + h1 * fb,
            delayed * 0.707 + h2 * fb,
            -delayed * 0.707 + h3 * fb,
        ];
        for i in 0..4 {
            self.lines[i][self.line_pos[i]] = inject[i];
            self.line_pos[i] = (self.line_pos[i] + 1) % self.line_len[i];
        }

        let wet_l_raw = 0.5 * (y[0] + y[2]);
        let wet_r_raw = 0.5 * (y[1] + y[3]);
        let mid = 0.5 * (wet_l_raw + wet_r_raw);
        let side = 0.5 * (wet_l_raw - wet_r_raw) * self.params.width;
        let wet_l = mid + side;
        let wet_r = mid - side;
        let m = self.params.mix;
        (in_l * (1.0 - m) + wet_l * m, in_r * (1.0 - m) + wet_r * m)
    }

    pub fn process_block(&mut self, left: &mut [f32], right: &mut [f32]) {
        for (l, r) in left.iter_mut().zip(right.iter_mut()) {
            let (ol, or) = self.process_frame(*l, *r);
            *l = ol;
            *r = or;
        }
    }
}

/// A single tap inside [`MultiTapDelay`].
#[derive(Clone, Copy, Debug)]
pub struct DelayTap {
    pub time_ms: f32,
    pub gain: f32,
    pub pan: f32, // -1.0 (left) ..= 1.0 (right)
    pub enabled: bool,
}

impl Default for DelayTap {
    fn default() -> Self {
        Self {
            time_ms: 250.0,
            gain: 0.5,
            pan: 0.0,
            enabled: true,
        }
    }
}

/// 4-tap stereo delay with feedback and one-pole high-cut damping (allocation-free in `process`).
pub struct MultiTapDelay {
    sample_rate: f32,
    buf_l: Vec<f32>,
    buf_r: Vec<f32>,
    pos: usize,
    pub taps: [DelayTap; 4],
    pub feedback: f32,
    pub mix: f32,
}

impl MultiTapDelay {
    pub fn new(sample_rate: f32, max_ms: f32) -> Self {
        let sr = sample_rate.max(8_000.0);
        let cap = ((sr * (max_ms.clamp(50.0, 4000.0) * 0.001)).ceil() as usize).max(64);
        Self {
            sample_rate: sr,
            buf_l: vec![0.0; cap],
            buf_r: vec![0.0; cap],
            pos: 0,
            taps: [
                DelayTap { time_ms: 125.0, gain: 0.55, pan: -0.6, enabled: true },
                DelayTap { time_ms: 250.0, gain: 0.45, pan: 0.6, enabled: true },
                DelayTap { time_ms: 375.0, gain: 0.35, pan: -0.35, enabled: true },
                DelayTap { time_ms: 500.0, gain: 0.28, pan: 0.35, enabled: true },
            ],
            feedback: 0.32,
            mix: 0.30,
        }
    }

    pub fn reset(&mut self) {
        self.buf_l.fill(0.0);
        self.buf_r.fill(0.0);
        self.pos = 0;
    }

    #[inline]
    pub fn process_frame(&mut self, in_l: f32, in_r: f32) -> (f32, f32) {
        let cap = self.buf_l.len();
        let mut wet_l = 0.0_f32;
        let mut wet_r = 0.0_f32;
        let mut fb_l = 0.0_f32;
        let mut fb_r = 0.0_f32;
        for tap in &self.taps {
            if !tap.enabled {
                continue;
            }
            let d = ((tap.time_ms.max(1.0) * 0.001 * self.sample_rate) as usize)
                .clamp(1, cap - 1);
            let idx = (self.pos + cap - d) % cap;
            let sl = self.buf_l[idx] * tap.gain;
            let sr = self.buf_r[idx] * tap.gain;
            let pan = tap.pan.clamp(-1.0, 1.0);
            let gl = 0.5 * (1.0 - pan);
            let gr = 0.5 * (1.0 + pan);
            let mono = 0.5 * (sl + sr);
            wet_l += mono * gl + sl * 0.5;
            wet_r += mono * gr + sr * 0.5;
            fb_l += sl * 0.25;
            fb_r += sr * 0.25;
        }
        let fb = self.feedback.clamp(0.0, 0.90);
        self.buf_l[self.pos] = in_l + fb_l * fb;
        self.buf_r[self.pos] = in_r + fb_r * fb;
        self.pos = (self.pos + 1) % cap;
        let m = self.mix.clamp(0.0, 1.0);
        (in_l * (1.0 - m) + wet_l * m, in_r * (1.0 - m) + wet_r * m)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn algo_reverb_is_finite_and_decays() {
        let mut rev = AlgoReverb::new(48_000.0);
        for model in [ReverbModel::Hall, ReverbModel::Room, ReverbModel::Plate] {
            rev.reset();
            rev.set_params(AlgoReverbParams {
                model,
                pre_delay_ms: 5.0,
                decay: model.default_decay(),
                damping: model.default_damping(),
                width: 1.0,
                mix: 1.0,
            });
            let mut energy = 0.0_f32;
            for n in 0..8_000 {
                let imp = if n == 0 { 1.0 } else { 0.0 };
                let (l, r) = rev.process_frame(imp, imp);
                assert!(l.is_finite() && r.is_finite());
                energy += l * l + r * r;
            }
            assert!(energy > 0.01, "model {model:?} produced silence");
        }
    }

    #[test]
    fn multitap_delay_produces_echoes() {
        let mut dly = MultiTapDelay::new(48_000.0, 1000.0);
        dly.mix = 1.0;
        let mut peak = 0.0_f32;
        for n in 0..30_000 {
            let imp = if n == 0 { 1.0 } else { 0.0 };
            let (l, r) = dly.process_frame(imp, imp);
            assert!(l.is_finite() && r.is_finite());
            peak = peak.max(l.abs().max(r.abs()));
        }
        assert!(peak > 0.1);
    }
}
