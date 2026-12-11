// SPDX-License-Identifier: GPL-3.0-or-later
//! Original fixed-size models. Circuit topology and tape modeling references:
//! Chowdhury-DSP/BYOD and jatinchowdhury18/AnalogTapeModel (GPL-3.0).

#[derive(Clone, Debug, Default)]
pub(crate) struct DiodeClip {
    reflected: [f32; 2],
    input_weight: f32,
    diode_scale: f32,
}

impl DiodeClip {
    pub fn retune(&mut self, rate: f32) {
        let source_conductance = 1.0 / 4_700.0;
        let capacitor_conductance = 2.0 * rate * 4.7e-9;
        let conductance = source_conductance + capacitor_conductance;
        self.input_weight = source_conductance / conductance;
        self.diode_scale = 2.0 * 2.5e-9 / conductance;
    }

    pub fn reset(&mut self) {
        self.reflected.fill(0.0);
    }

    pub fn tick(&mut self, channel: usize, input: f32, amount: f32) -> f32 {
        if amount <= 0.0 {
            return input;
        }
        let drive = 1.0 + 6.0 * amount;
        let wave = &mut self.reflected[channel];
        let incident =
            input.clamp(-8.0, 8.0) * drive * self.input_weight + *wave * (1.0 - self.input_weight);
        // Adapted capacitor port; solve the antiparallel Shockley junction inside its
        // monotone bracket. The reflected wave becomes the capacitor's next state.
        let a = incident.abs();
        let (mut lo, mut hi) = (0.0, a.min(2.0));
        for _ in 0..14 {
            let v = (lo + hi) * 0.5;
            if v + self.diode_scale * (v / 0.052).sinh() > a {
                hi = v;
            } else {
                lo = v;
            }
        }
        let v = ((lo + hi) * 0.5).copysign(incident);
        *wave = 2.0 * v - *wave;
        input + amount * (v - input)
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct Tape {
    play: [[f32; 3]; 2],
    dc: [f32; 2],
    dc_step: f32,
}

impl Tape {
    pub fn retune(&mut self, rate: f32) {
        self.dc_step = 1.0 - (-std::f32::consts::TAU * 8.0 / rate).exp();
    }

    pub fn reset(&mut self) {
        self.play = [[0.0; 3]; 2];
        self.dc.fill(0.0);
    }

    fn magnetize(state: &mut [f32; 3], field: f32, amount: f32) -> f32 {
        let mut result = 0.5 * field.tanh();
        // Three coercive thresholds model different domains. Each retains its
        // magnetization inside its dead band and slides once the field overcomes it.
        for (last, (width, weight)) in
            state
                .iter_mut()
                .zip([(0.035, 0.23), (0.09, 0.17), (0.2, 0.10)])
        {
            let width = width * amount;
            *last = last.clamp(field - width, field + width);
            result += last.tanh() * weight;
        }
        result
    }

    pub fn tick(&mut self, channel: usize, input: f32, amount: f32) -> f32 {
        if amount <= 0.0 {
            return input;
        }
        let field = input.clamp(-8.0, 8.0) * (1.0 + 3.0 * amount);
        let magnetization = Self::magnetize(&mut self.play[channel], field, amount);
        let dc = &mut self.dc[channel];
        *dc += self.dc_step * (magnetization - *dc);
        input + amount * (magnetization - *dc - input)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn diode_junction_is_bounded_symmetric_and_bypasses_cleanly() {
        let mut clip = DiodeClip::default();
        clip.retune(48_000.0);
        assert_no_alloc::assert_no_alloc(|| {
            assert_eq!(clip.tick(0, 0.42, 0.0), 0.42);
            for _ in 0..256 {
                let p = clip.tick(0, 4.0, 1.0);
                let n = clip.tick(1, -4.0, 1.0);
                assert!((0.0..1.2).contains(&p));
                assert!((p + n).abs() < 1e-6);
            }
            clip.reset();
            assert_eq!(clip.tick(0, 0.0, 1.0), 0.0);
        });
    }

    #[test]
    fn tape_has_remanence_after_a_field_reversal() {
        let mut positive = [0.0; 3];
        let mut negative = [0.0; 3];
        assert_no_alloc::assert_no_alloc(|| {
            Tape::magnetize(&mut positive, 1.0, 1.0);
            Tape::magnetize(&mut negative, -1.0, 1.0);
            let a = Tape::magnetize(&mut positive, 0.0, 1.0);
            let b = Tape::magnetize(&mut negative, 0.0, 1.0);
            assert!(a > 0.03 && (a + b).abs() < 1e-6);
        });
    }
}
