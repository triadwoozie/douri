//! Two-handle cubic Bezier controls for an automation stretch in the Automation editor.
//!
//! A Shift-drag on a stretch's diamond creates two handles starting from its current bend;
//! dragging either handle reshapes the curve, and a double-click or right-click on a handle
//! removes them so the stretch reverts to its single-bend curve.
//!
//! Ported from PR #294 (`crates/prowave-app/src/automation_bezier.rs`, GPL-3.0-or-later)
//! and re-themed to Dōri's `theme::*` tokens.

use egui::{pos2, Color32, Painter, Pos2, Stroke};
use prowave_engine::Handles;

use crate::model::AutoPoint;

/// Where handle `which` (0: by the first point, 1: by the second) of the stretch `a`..`b` is,
/// in lane beats and values.
pub fn handle_at(a: &AutoPoint, b: &AutoPoint, which: u8) -> Option<(f64, f32)> {
    let h = a.handles?;
    let (x, y) = if which == 0 {
        (h.x1, h.y1)
    } else {
        (h.x2, h.y2)
    };
    Some((
        a.beat + (b.beat - a.beat) * f64::from(x),
        a.value + (b.value - a.value) * y,
    ))
}

/// Draws the handles of the stretch: a line from each point to its handle.
pub fn draw(
    g: &Painter,
    a: &AutoPoint,
    b: &AutoPoint,
    to_pos: &dyn Fn(f64, f32) -> Pos2,
    color: Color32,
    held: Option<u8>,
) {
    for which in 0..2u8 {
        let Some((beat, value)) = handle_at(a, b, which) else {
            return;
        };
        let at = to_pos(beat, value);
        let end = if which == 0 { a } else { b };
        g.line_segment([to_pos(end.beat, end.value), at], Stroke::new(1.0, color));
        let fill = if held == Some(which) {
            crate::theme::TEXT
        } else {
            color
        };
        g.rect_filled(
            egui::Rect::from_center_size(pos2(at.x, at.y), egui::vec2(6.0, 6.0)),
            1.0,
            fill,
        );
    }
}

/// The handle of the stretch within `reach` pixels of `pos`.
pub fn near(
    a: &AutoPoint,
    b: &AutoPoint,
    to_pos: &dyn Fn(f64, f32) -> Pos2,
    pos: Pos2,
    reach: f32,
) -> Option<u8> {
    (0..2u8).find(|&which| {
        handle_at(a, b, which).is_some_and(|(beat, v)| to_pos(beat, v).distance(pos) <= reach)
    })
}

/// Moves handle `which` of the stretch `a`..`b` to lane beat and value `(beat, value)`.
pub fn move_to(a: &mut AutoPoint, b: &AutoPoint, which: u8, beat: f64, value: f32) {
    let Some(mut h) = a.handles else {
        return;
    };
    let span = b.beat - a.beat;
    let rise = b.value - a.value;
    if span <= 0.0 || rise == 0.0 {
        return;
    }
    let x = ((beat - a.beat) / span) as f32;
    let y = (value - a.value) / rise;
    if which == 0 {
        (h.x1, h.y1) = (x, y);
    } else {
        (h.x2, h.y2) = (x, y);
    }
    a.handles = Some(h.sanitized());
}

/// Gives the stretch handles that keep the bend it has: they start where the bent curve is at
/// a third and two thirds of its time.
pub fn from_bend(a: &AutoPoint) -> Handles {
    let at = |t: f32| a.shape(t);
    Handles {
        x1: 1.0 / 3.0,
        y1: at(1.0 / 3.0),
        x2: 2.0 / 3.0,
        y2: at(2.0 / 3.0),
    }
    .sanitized()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handles_are_moved_in_the_stretchs_own_box_and_stay_inside_it() {
        let mut a = AutoPoint::new(2.0, -20.0);
        let b = AutoPoint::new(4.0, 0.0);
        a.handles = Some(from_bend(&a));
        assert_eq!(a.handles, Some(Handles::LINE));
        move_to(&mut a, &b, 0, 3.0, -5.0);
        let h = a.handles.unwrap_or(Handles::LINE);
        assert!((h.x1 - 0.5).abs() < 1e-5 && (h.y1 - 0.75).abs() < 1e-5);
        assert_eq!(handle_at(&a, &b, 0), Some((3.0, -5.0)));
        // Dragged outside the box, it stays on its edge.
        move_to(&mut a, &b, 1, 9.0, 30.0);
        let h = a.handles.unwrap_or(Handles::LINE);
        assert_eq!((h.x2, h.y2), (1.0, 1.0));
    }

    #[test]
    fn s_curve_handles_stay_monotonic_and_match_endpoints() {
        let s = Handles {
            x1: 0.6,
            y1: 0.0,
            x2: 0.4,
            y2: 1.0,
        };
        assert!(s.shape(0.2) < 0.1);
        assert!((s.shape(0.5) - 0.5).abs() < 1e-3);
        assert!(s.shape(0.8) > 0.9);
        let mut prev = 0.0;
        for i in 0..=100 {
            let v = s.shape(i as f32 / 100.0);
            assert!(v >= prev - 1e-6);
            prev = v;
        }
    }

    #[test]
    fn from_bend_preserves_existing_curve_and_handles_nan() {
        let mut a = AutoPoint::new(0.0, 0.0);
        a.curve = 0.5;
        let h = from_bend(&a);
        assert!(h.y1 < 1.0 / 3.0);
        assert!(h.y2 < 2.0 / 3.0);
        let broken = Handles {
            x1: f32::NAN,
            y1: 5.0,
            x2: -2.0,
            y2: f32::INFINITY,
        }
        .sanitized();
        assert_eq!((broken.y1, broken.x2), (1.0, 0.0));
        assert!(broken.x1.is_finite() && broken.y2.is_finite());
    }
}
