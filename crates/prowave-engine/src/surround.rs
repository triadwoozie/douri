//! Fixed-size speaker panning and headphone monitoring for the master bus.

pub const MAX_SPEAKERS: usize = 8;
pub const FRONT: [f32; 2] = [0.0, 1.0];

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Layout {
    #[default]
    Stereo,
    Surround51,
    Surround71,
}

impl Layout {
    pub const ALL: [Self; 3] = [Self::Stereo, Self::Surround51, Self::Surround71];

    pub fn channels(self) -> usize {
        match self {
            Self::Stereo => 2,
            Self::Surround51 => 6,
            Self::Surround71 => 8,
        }
    }

    pub fn from_channels(channels: u8) -> Self {
        match channels {
            6 => Self::Surround51,
            8 => Self::Surround71,
            _ => Self::Stereo,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Config {
    pub layout: Layout,
    pub binaural: bool,
    /// Offset applied to every panner, not a second panner on the stereo downmix.
    pub offset: [f32; 2],
}

pub fn sanitize(point: [f32; 2]) -> [f32; 2] {
    point.map(|v| {
        if v.is_finite() {
            v.clamp(-1.0, 1.0)
        } else {
            0.0
        }
    })
}

// Engine/monitor order: FL, FR, FC, LFE, RL, RR, SL, SR.
fn gains(layout: Layout, [x, y]: [f32; 2], side: f32) -> [f64; MAX_SPEAKERS] {
    let x = f64::from(x + side * (1.0 - x.abs()));
    let y = f64::from(y);
    let lr = (0.5 + 0.5 * x).clamp(0.0, 1.0);
    let (front, rear, middle) = if layout == Layout::Surround71 {
        (y.max(0.0), (-y).max(0.0), 1.0 - y.abs())
    } else {
        (0.5 + 0.5 * y, 0.5 - 0.5 * y, 0.0)
    };
    [
        (front * (-x).max(0.0)).sqrt(),
        (front * x.max(0.0)).sqrt(),
        (front * (1.0 - x.abs())).sqrt(),
        0.0,
        (rear * (1.0 - lr)).sqrt(),
        (rear * lr).sqrt(),
        (middle * (1.0 - lr)).sqrt(),
        (middle * lr).sqrt(),
    ]
}

type Matrix = [[f64; MAX_SPEAKERS]; 2];

struct Strip {
    pan: Option<[f32; 2]>,
    current: Matrix,
    target: Matrix,
}

impl Strip {
    fn target(&mut self, config: Config, immediate: bool) {
        let origin = self.pan.unwrap_or(FRONT);
        let position = sanitize([
            origin[0] + config.offset[0],
            origin[1] + 2.0 * config.offset[1],
        ]);
        // Preserve the front stereo pair on strips that have not been explicitly panned.
        let width = if self.pan.is_some() { 0.35 } else { 1.0 };
        self.target = [
            gains(config.layout, position, -width),
            gains(config.layout, position, width),
        ];
        if immediate {
            self.current = self.target;
        }
    }
}

const ITD_CAP: usize = 128;

pub(crate) struct Bus {
    config: Config,
    strips: Vec<Strip>,
    sum: [f64; MAX_SPEAKERS],
    smoothing: f64,
    delay: [[f64; 2]; ITD_CAP],
    delay_frames: usize,
    delay_head: usize,
    rear: [f64; 2],
}

impl Bus {
    pub fn new(sr: f32) -> Self {
        Self {
            config: Config::default(),
            strips: (0..crate::MAX_TRACKS)
                .map(|_| Strip {
                    pan: None,
                    current: [[0.0; MAX_SPEAKERS]; 2],
                    target: [[0.0; MAX_SPEAKERS]; 2],
                })
                .collect(),
            sum: [0.0; MAX_SPEAKERS],
            smoothing: 1.0 - (-1.0 / (f64::from(sr) * 0.006)).exp(),
            delay: [[0.0; 2]; ITD_CAP],
            delay_frames: ((sr * 0.00038) as usize).clamp(1, ITD_CAP - 1),
            delay_head: 0,
            rear: [0.0; 2],
        }
    }

    pub fn config(&self) -> Config {
        self.config
    }

    pub fn set_config(&mut self, mut config: Config) {
        config.offset = sanitize(config.offset);
        let changed_layout = config.layout != self.config.layout;
        if changed_layout || config.binaural != self.config.binaural {
            self.delay.fill([0.0; 2]);
            self.rear = [0.0; 2];
        }
        self.config = config;
        for strip in &mut self.strips {
            strip.target(config, changed_layout);
        }
    }

    pub fn set_pan(&mut self, track: usize, pan: Option<[f32; 2]>) {
        let strip = &mut self.strips[track];
        strip.pan = pan.map(sanitize);
        strip.target(self.config, false);
    }

    #[inline]
    pub fn add_strip(&mut self, track: usize, l: f64, r: f64) {
        let strip = &mut self.strips[track];
        for ((gains, target), input) in strip.current.iter_mut().zip(&strip.target).zip([l, r]) {
            for ((gain, goal), sum) in gains.iter_mut().zip(target).zip(&mut self.sum) {
                *gain += self.smoothing * (*goal - *gain);
                *sum += *gain * input;
            }
        }
    }

    pub fn take(&mut self) -> [f64; MAX_SPEAKERS] {
        std::mem::replace(&mut self.sum, [0.0; MAX_SPEAKERS])
    }

    pub fn stereo(&mut self, [fl, fr, fc, _, rl, rr, sl, sr]: [f64; MAX_SPEAKERS]) -> (f64, f64) {
        if !self.config.binaural {
            let k = std::f64::consts::FRAC_1_SQRT_2;
            return (fl + k * (fc + rl + sl), fr + k * (fc + rr + sr));
        }
        let rear = [rl + sl, rr + sr];
        let mut near = [fl, fr];
        for i in 0..2 {
            self.rear[i] += 0.24 * (rear[i] - self.rear[i]);
            near[i] += 0.64 * self.rear[i];
        }
        let delayed = self.delay[(self.delay_head + ITD_CAP - self.delay_frames) % ITD_CAP];
        self.delay[self.delay_head] = near;
        self.delay_head = (self.delay_head + 1) % ITD_CAP;
        let center = fc * std::f64::consts::FRAC_1_SQRT_2;
        (
            0.8 * near[0] + 0.2 * delayed[1] + center,
            0.8 * near[1] + 0.2 * delayed[0] + center,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speaker_matrix_preserves_power_and_differentiates_side_and_rear() {
        for layout in [Layout::Surround51, Layout::Surround71] {
            for x in [-1.0, -0.3, 0.0, 0.7, 1.0] {
                for y in [-1.0, -0.2, 0.0, 0.5, 1.0] {
                    let g = gains(layout, [x, y], 0.0);
                    assert!((g.iter().map(|v| v * v).sum::<f64>() - 1.0).abs() < 1e-12);
                    assert!(g[layout.channels()..].iter().all(|v| *v == 0.0));
                }
            }
        }
        assert_eq!(gains(Layout::Surround71, [-1.0, 0.0], 0.0)[6], 1.0);
        assert_eq!(gains(Layout::Surround71, [-1.0, -1.0], 0.0)[4], 1.0);
        assert_eq!(gains(Layout::Surround51, [0.0, 1.0], 0.0)[2], 1.0);
    }

    #[test]
    fn binaural_crossfeed_is_delayed() {
        let mut bus = Bus::new(48_000.0);
        bus.set_config(Config {
            layout: Layout::Surround51,
            binaural: true,
            ..Config::default()
        });
        let (l, r) = bus.stereo([1.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]);
        assert_eq!((l, r), (0.8, 0.0));
        for _ in 1..bus.delay_frames {
            assert_eq!(bus.stereo([0.0; MAX_SPEAKERS]), (0.0, 0.0));
        }
        assert_eq!(bus.stereo([0.0; MAX_SPEAKERS]), (0.0, 0.2));
    }
}
