//! Per-note expression curves use four equally spaced control points.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NoteExpression([[i16; 4]; 3]);

impl Default for NoteExpression {
    fn default() -> Self {
        Self([[0; 4], [64; 4], [0; 4]])
    }
}

impl NoteExpression {
    pub const RANGES: [(i16, i16); 3] = [(-4800, 4800), (0, 127), (0, 127)];

    pub fn new(points: [[i16; 4]; 3]) -> Self {
        Self(std::array::from_fn(|axis| {
            let (lo, hi) = Self::RANGES[axis];
            points[axis].map(|value| value.clamp(lo, hi))
        }))
    }

    pub fn points(self) -> [[i16; 4]; 3] {
        self.0
    }

    pub fn is_empty(self) -> bool {
        self == Self::default()
    }

    pub(crate) fn at(self, progress: f64) -> [i16; 3] {
        let x = progress.clamp(0.0, 1.0) * 3.0;
        let i = (x as usize).min(2);
        self.0.map(|curve| {
            let a = f64::from(curve[i]);
            (a + (f64::from(curve[i + 1]) - a) * (x - i as f64)).round() as i16
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn interpolates_all_axes_without_extrapolating() {
        let expression = NoteExpression::new([[0, 200, 400, 600], [0, 60, 100, 160], [0; 4]]);
        assert_eq!(expression.at(-0.5), [0, 0, 0]);
        assert_eq!(expression.at(0.5), [300, 80, 0]);
        assert_eq!(expression.at(1.2), [600, 127, 0]);
    }
}
