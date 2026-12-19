//! Two-bus stomp routing adapted from bramble-apps/echoes-pro-studio (GPL-3.0).

use crate::fx::{Biquad, Fx, FxKind, Shape, MAX_FX_PARAMS};
use crate::guitar_saturation::{DiodeClip, Tape};
use crate::slew_glitch::{HalfCycleGlitch, SlewDistortion};
use crate::split_routing::{SplitBusRouter, SplitConfig, SplitMode};

pub const PEDALS: [&str; 10] = [
    "Fuzz",
    "Overdrive",
    "Wah",
    "Chorus",
    "Phaser",
    "Delay",
    "Circuit Clip",
    "Tape Saturation",
    "Slew Distortion",
    "Half-Cycle Glitch",
];
pub const CONFIG: usize = 5;
pub const STRIDE: usize = 3;
pub const ROUTE: usize = 1;
pub const ORDER: usize = 2;
/// Extra parameters appended after the pedal slots so existing indices `0..=28` never move.
pub const EXTRA_PARAMS: usize = 5;
pub const SLEW_LIMIT: usize = CONFIG + PEDALS.len() * STRIDE;
pub const SLEW_TONE: usize = SLEW_LIMIT + 1;
pub const SLEW_MIX: usize = SLEW_LIMIT + 2;
pub const GLITCH_MULT: usize = SLEW_LIMIT + 3;
pub const GLITCH_MIX: usize = SLEW_LIMIT + 4;

pub fn pedal_order(params: &[f32; MAX_FX_PARAMS]) -> [usize; PEDALS.len()] {
    let mut order = core::array::from_fn(|i| i);
    order.sort_unstable_by_key(|&i| (params[CONFIG + i * STRIDE + ORDER] as u8, i));
    order
}

#[derive(Clone, Debug)]
pub(crate) struct GuitarBoard {
    order: [usize; PEDALS.len()],
    routes: [u8; PEDALS.len()],
    config: SplitConfig,
    split: bool,
    router: SplitBusRouter,
    stomp: [Fx; 4],
    fuzz: f32,
    fuzz_dc: [f32; 2],
    wah: [Biquad; 2],
    clip: DiodeClip,
    tape: Tape,
    saturation: [f32; 2],
    slew: SlewDistortion,
    glitch: HalfCycleGlitch,
}

impl GuitarBoard {
    pub(crate) fn new(sr: f32) -> Self {
        Self {
            order: core::array::from_fn(|i| i),
            routes: [0; PEDALS.len()],
            config: SplitConfig::default(),
            split: false,
            router: SplitBusRouter::new(sr),
            stomp: [
                FxKind::Overdrive,
                FxKind::Chorus,
                FxKind::Phaser,
                FxKind::Delay,
            ]
            .map(|kind| Fx::new(kind, kind.defaults(), false, sr)),
            fuzz: 1.0,
            fuzz_dc: [0.0; 2],
            wah: [Biquad::unity(); 2],
            clip: DiodeClip::default(),
            tape: Tape::default(),
            saturation: [0.0; 2],
            slew: SlewDistortion::new(sr),
            glitch: HalfCycleGlitch::default(),
        }
    }

    pub(crate) fn retune(&mut self, p: &[f32; MAX_FX_PARAMS], sr: f32) {
        let mode = p[0].round() as u8;
        self.split = mode != 0;
        self.config.split_mode = if mode == 2 {
            SplitMode::Crossover
        } else {
            SplitMode::Parallel
        };
        if self.config.crossover_hz != p[1] {
            self.router.update_crossover(p[1]);
            self.config.crossover_hz = p[1];
        }
        self.config.mix = p[2];
        self.config.pan_a = p[3];
        self.config.pan_b = p[4];
        self.order = pedal_order(p);
        self.routes = core::array::from_fn(|i| p[CONFIG + i * STRIDE + ROUTE].round() as u8);
        self.fuzz = 10.0_f32.powf(p[CONFIG] / 20.0);
        self.stomp[0].set_param(0, p[CONFIG + STRIDE]);
        let hz = 330.0 * 7.5_f32.powf(p[CONFIG + 2 * STRIDE]);
        let filter = Biquad::make(Shape::Band, hz, 2.2, 0.0, sr);
        for wah in &mut self.wah {
            *wah = wah.retuned(filter);
        }
        self.stomp[1].set_param(2, p[CONFIG + 3 * STRIDE]);
        self.stomp[2].set_param(3, p[CONFIG + 4 * STRIDE]);
        self.stomp[3].set_param(0, p[CONFIG + 5 * STRIDE]);
        self.clip.retune(sr);
        self.tape.retune(sr);
        self.saturation = [p[CONFIG + 6 * STRIDE] * 0.01, p[CONFIG + 7 * STRIDE] * 0.01];
        self.slew.retune(
            sr,
            p[CONFIG + 8 * STRIDE],
            p[SLEW_LIMIT] * 0.01,
            p[SLEW_TONE],
            p[SLEW_MIX] * 0.01,
        );
        self.glitch.retune(
            p[CONFIG + 9 * STRIDE] * 0.01,
            p[GLITCH_MULT],
            p[GLITCH_MIX] * 0.01,
        );
    }

    fn pedal(&mut self, i: usize, (l, r): (f32, f32)) -> (f32, f32) {
        match i {
            0 => {
                let out = [l, r].map(|x| {
                    let x = self.fuzz * x + 0.16;
                    ((1.8 * x).clamp(-1.0, 1.0) - 1.8 * 0.16) * 0.72
                });
                let out = core::array::from_fn::<_, 2, _>(|c| {
                    self.fuzz_dc[c] += 0.002 * (out[c] - self.fuzz_dc[c]);
                    out[c] - self.fuzz_dc[c]
                });
                (out[0], out[1])
            }
            1 => self.stomp[0].process(l, r),
            2 => (
                l * 0.30 + self.wah[0].tick(l) * 1.3,
                r * 0.30 + self.wah[1].tick(r) * 1.3,
            ),
            3..=5 => self.stomp[i - 2].process(l, r),
            6 => (
                self.clip.tick(0, l, self.saturation[0]),
                self.clip.tick(1, r, self.saturation[0]),
            ),
            7 => (
                self.tape.tick(0, l, self.saturation[1]),
                self.tape.tick(1, r, self.saturation[1]),
            ),
            8 => (self.slew.tick(0, l), self.slew.tick(1, r)),
            9 => (self.glitch.tick(0, l), self.glitch.tick(1, r)),
            _ => (l, r),
        }
    }

    pub(crate) fn process(&mut self, l: f32, r: f32) -> (f32, f32) {
        if !self.split {
            let mut stereo = (l, r);
            for i in self.order {
                if self.routes[i] != 0 {
                    stereo = self.pedal(i, stereo);
                }
            }
            return stereo;
        }
        let (mut a, mut b) = self.router.split_frame(l, r, self.config.split_mode);
        for i in self.order {
            match self.routes[i] {
                1 => a = self.pedal(i, a),
                2 => b = self.pedal(i, b),
                _ => (),
            }
        }
        crate::split_routing::mix_frame(a, b, self.config)
    }

    pub(crate) fn reset(&mut self) {
        self.router.reset();
        self.stomp.iter_mut().for_each(Fx::reset);
        self.fuzz_dc.fill(0.0);
        self.wah = self.wah.map(Biquad::cleared);
        self.clip.reset();
        self.tape.reset();
        self.slew.reset();
        self.glitch.reset();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parallel_board_solos_dry_and_processed_paths_and_does_not_allocate() {
        let kind = FxKind::GuitarBoard;
        let mut p = kind.defaults();
        p[0] = 1.0;
        p[CONFIG + ROUTE] = 1.0;
        p[2] = 1.0;
        let mut fx = Fx::new(kind, p, false, 48_000.0);
        assert_no_alloc::assert_no_alloc(|| {
            for _ in 0..64 {
                assert_eq!(fx.process(0.1, -0.2), (0.1, -0.2));
            }
            p[2] = 0.0;
            fx.set(p, false);
            fx.reset();
            let (l, r) = fx.process(0.1, -0.2);
            assert!((l - 0.1).abs() > 0.1 && r.is_finite());
        });
    }
}
