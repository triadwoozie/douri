//! Output strip automation lane targets and serializable two-handle cubic Bezier curve data.

/// Automation target for output strips (`Stereo Out` and `Master`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum OutputAutoTarget {
    StereoOutVolume,
    StereoOutPan,
    StereoOutInsert { slot: u8, param: u16 },
    MasterVolume,
    MasterInsert { slot: u8, param: u16 },
}

/// Serializable two-handle cubic Bezier control pair for an automation segment.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct BezierHandlesDoc {
    pub t1: f32,
    pub v1: f32,
    pub t2: f32,
    pub v2: f32,
}

impl Default for BezierHandlesDoc {
    fn default() -> Self {
        Self {
            t1: 0.33,
            v1: 0.0,
            t2: 0.67,
            v2: 1.0,
        }
    }
}

impl BezierHandlesDoc {
    /// Converts to `prowave_engine::Handles` with safe clamping.
    pub fn to_engine(self) -> prowave_engine::Handles {
        prowave_engine::Handles {
            x1: self.t1.clamp(0.0, 1.0),
            y1: self.v1.clamp(0.0, 1.0),
            x2: self.t2.clamp(0.0, 1.0),
            y2: self.v2.clamp(0.0, 1.0),
        }
    }

    /// Converts from `prowave_engine::Handles`.
    pub fn from_engine(h: prowave_engine::Handles) -> Self {
        Self {
            t1: h.x1,
            v1: h.y1,
            t2: h.x2,
            v2: h.y2,
        }
    }
}

/// A single automation point on an output strip lane with optional two-handle Bezier curve.
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OutputAutoPoint {
    pub beat: f64,
    pub value: f32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub handles: Option<BezierHandlesDoc>,
}

/// Automation lane stored for `Stereo Out` or `Master`.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct OutputAutoLane {
    pub target: OutputAutoTarget,
    pub points: Vec<OutputAutoPoint>,
}

impl OutputAutoLane {
    /// Evaluates the lane at `beat` with linear or cubic-Bezier interpolation.
    pub fn value_at(&self, beat: f64) -> Option<f32> {
        let first = self.points.first()?;
        if beat <= first.beat {
            return Some(first.value);
        }
        for pair in self.points.windows(2) {
            let (a, b) = (pair[0], pair[1]);
            if beat <= b.beat {
                let span = (b.beat - a.beat).max(1e-9);
                let t = ((beat - a.beat) / span).clamp(0.0, 1.0) as f32;
                let eased = match a.handles {
                    Some(h) => eval_bezier_y(h, t),
                    None => t,
                };
                return Some(a.value + (b.value - a.value) * eased);
            }
        }
        self.points.last().map(|p| p.value)
    }
}

fn eval_bezier_y(h: BezierHandlesDoc, t: f32) -> f32 {
    let u = 1.0 - t;
    let y = 3.0 * u * u * t * h.v1.clamp(0.0, 1.0)
        + 3.0 * u * t * t * h.v2.clamp(0.0, 1.0)
        + t * t * t;
    y.clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_output_automation_lane_json() {
        let lane = OutputAutoLane {
            target: OutputAutoTarget::MasterVolume,
            points: vec![
                OutputAutoPoint {
                    beat: 0.0,
                    value: 0.0,
                    handles: Some(BezierHandlesDoc {
                        t1: 0.25,
                        v1: 0.5,
                        t2: 0.75,
                        v2: 0.9,
                    }),
                },
                OutputAutoPoint {
                    beat: 4.0,
                    value: 1.0,
                    handles: None,
                },
            ],
        };
        let json = serde_json::to_string(&lane).expect("serialize");
        let back: OutputAutoLane = serde_json::from_str(&json).expect("deserialize");
        assert_eq!(lane, back);
        let mid = back.value_at(2.0).expect("mid value");
        assert!(mid > 0.5 && mid < 1.0);
    }
}
