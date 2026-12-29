//! Drag feedback for volume, send, and pan controls: hides the mouse pointer while dragging
//! and displays a small screen-clamped readout above the control using `theme::*` tokens.
//!
//! Adapted from fabox-os/Pro-Wave PR #294 (`drag_feedback.rs`, by Claude / Maxime Randazzo),
//! re-themed to Dōri's semantic palette tokens.

use crate::i18n::tr;
use crate::mixer::lin_to_db;
use crate::theme;
use egui::{pos2, vec2, Context, CursorIcon, FontId, Id, LayerId, Order, Rect, Response, Stroke};

const GAP: f32 = 4.0;
const PAD_X: f32 = 6.0;
const PAD_Y: f32 = 3.0;

/// While `response` is dragged, hides the mouse pointer and draws `text()` above the control,
/// clamped to the window (flipping below when there is no room above).
pub fn drag_feedback(ctx: &Context, response: &Response, text: impl FnOnce() -> String) {
    if !response.dragged() {
        return;
    }
    ctx.set_cursor_icon(CursorIcon::None);
    let painter = ctx.layer_painter(LayerId::new(Order::Tooltip, Id::unique("drag_feedback")));
    let galley = painter.layout_no_wrap(text(), FontId::proportional(11.0), theme::TEXT);
    let size = galley.size() + vec2(2.0 * PAD_X, 2.0 * PAD_Y);
    let screen = ctx.content_rect();
    let rect = clamped_tooltip_rect(response.rect, size, screen);
    painter.rect_filled(rect, 4.0, theme::active_tokens().chrome_bg.gamma_multiply(0.92));
    painter.rect_stroke(
        rect,
        4.0,
        Stroke::new(1.0, theme::active_tokens().border),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(PAD_X, PAD_Y), galley, theme::TEXT);
}

/// Computes a screen-clamped tooltip rectangle above `anchor`, flipping below if near the top.
pub fn clamped_tooltip_rect(anchor: Rect, size: egui::Vec2, screen: Rect) -> Rect {
    let mut top = anchor.top() - GAP - size.y;
    if top < screen.top() {
        top = anchor.bottom() + GAP;
    }
    let left = (anchor.center().x - size.x / 2.0)
        .clamp(screen.left(), (screen.right() - size.x).max(screen.left()));
    Rect::from_min_size(pos2(left, top), size)
}

fn db_number(db: f32) -> String {
    let shown = format!("{:.1}", db.clamp(-60.0, 6.0));
    if shown == "-0.0" {
        "0.0".to_string()
    } else {
        shown
    }
}

fn db_text(label: &str, db: f32) -> String {
    format!("{label}: {} dB", db_number(db))
}

pub fn volume_text(db: f32) -> String {
    db_text(tr("Volume"), db)
}

pub fn send_db_text(db: f32) -> String {
    db_text(tr("Send"), db)
}

pub fn send_text(level: f32) -> String {
    send_db_text(lin_to_db(prowave_engine::send_gain(level)))
}

/// Maps normalized pan (`-1.0..=1.0`) to integer display scale (`-64..=63`, `0` = center).
pub fn pan_number(pan: f32) -> i32 {
    (pan * 64.0).round().clamp(-64.0, 63.0) as i32
}

pub fn pan_text(pan: f32) -> String {
    format!("{}: {}", tr("Pan"), pan_number(pan))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_volume_shows_one_decimal_in_db() {
        assert_eq!(volume_text(-0.4), "Volume: -0.4 dB");
        assert_eq!(volume_text(0.0), "Volume: 0.0 dB");
        assert_eq!(volume_text(-12.26), "Volume: -12.3 dB");
        assert_eq!(volume_text(-0.04), "Volume: 0.0 dB");
        assert_eq!(volume_text(-120.0), "Volume: -60.0 dB");
        assert_eq!(volume_text(9.0), "Volume: 6.0 dB");
    }

    #[test]
    fn a_pan_shows_integer_scale() {
        assert_eq!(pan_text(-7.0 / 64.0), "Pan: -7");
        assert_eq!(pan_text(0.0), "Pan: 0");
        assert_eq!(pan_text(0.5), "Pan: 32");
        assert_eq!(pan_number(0.5 / 64.0), 1);
        assert_eq!(pan_number(-0.5 / 64.0), -1);
        assert_eq!(pan_number(0.4 / 64.0), 0);
        assert_eq!(pan_text(-1.0), "Pan: -64");
        assert_eq!(pan_text(1.0), "Pan: 63");
        assert_eq!(pan_number(-3.0), -64);
        assert_eq!(pan_number(3.0), 63);
    }

    #[test]
    fn a_send_shows_the_gain_it_sends_in_db() {
        assert_eq!(send_text(1.0), "Send: 6.0 dB");
        assert_eq!(send_text(0.5), "Send: -6.0 dB");
        assert_eq!(send_text(0.0), "Send: -60.0 dB");
        assert_eq!(send_db_text(-3.0), "Send: -3.0 dB");
    }

    #[test]
    fn tooltip_clamps_to_screen_edges_and_flips_below_top() {
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 300.0));
        let size = vec2(80.0, 20.0);
        // Near top edge -> flips below anchor.
        let top_anchor = Rect::from_min_size(pos2(160.0, 2.0), vec2(20.0, 40.0));
        let r_top = clamped_tooltip_rect(top_anchor, size, screen);
        assert!(r_top.top() >= top_anchor.bottom());
        // Near left edge -> clamped to screen.left().
        let left_anchor = Rect::from_min_size(pos2(2.0, 120.0), vec2(20.0, 40.0));
        assert_eq!(clamped_tooltip_rect(left_anchor, size, screen).left(), 0.0);
        // Near right edge -> clamped to screen.right().
        let right_anchor = Rect::from_min_size(pos2(385.0, 120.0), vec2(20.0, 40.0));
        assert_eq!(
            clamped_tooltip_rect(right_anchor, size, screen).right(),
            400.0
        );
    }
}
