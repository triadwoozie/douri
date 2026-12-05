// Adapted from Eddy by Fabio and the Pro-Wave contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{i18n::tr, model::Project, theme};
use egui::{pos2, CursorIcon, Id, PointerButton, Rect, Sense, Stroke, StrokeKind, Ui};

pub struct Drag {
    region: (usize, usize),
    offset: f64,
    end: f64,
}

#[allow(clippy::too_many_arguments)]
pub fn show(
    ui: &Ui,
    p: &mut Project,
    at: (usize, usize),
    full: Rect,
    lanes: Rect,
    id: Id,
    x_of: &impl Fn(f64) -> f32,
    beat_of: &impl Fn(f32) -> f64,
    snap: &impl Fn(f64) -> f64,
    can_drag: bool,
    active: &mut Option<Drag>,
) -> bool {
    let (t, r) = at;
    let region = &p.tracks[t].regions[r];
    let len = p.region_len_beats(region);
    if len < 1.0 / 960.0 {
        return false;
    }
    let start = p.region_end_beats(region);
    let stop = p.region_loop_end_beats(region);
    let x = x_of(stop);
    let handle_width = (full.width() * 0.5).min(8.0);
    let grip = Rect::from_min_max(pos2(x - handle_width, full.top()), pos2(x, full.center().y))
        .intersect(lanes);
    let owns_drag = active.as_ref().is_some_and(|drag| drag.region == at);
    let mut end = stop;
    let mut changed = false;
    if (can_drag && grip.is_positive()) || owns_drag {
        let response = ui.interact(grip, id, Sense::drag());
        if response.hovered() || owns_drag {
            ui.ctx().set_cursor_icon(CursorIcon::Alias);
        }
        if response.drag_started_by(PointerButton::Primary) {
            if let Some(origin) = ui.input(|input| input.pointer.press_origin()) {
                *active = Some(Drag {
                    region: at,
                    offset: beat_of(origin.x) - stop,
                    end: stop,
                });
            }
        }
        if let Some(drag) = active.as_mut().filter(|drag| drag.region == at) {
            if let Some(pointer) = ui.input(|input| input.pointer.latest_pos()) {
                let limit = start + len * Project::MAX_LOOP_REPEATS as f64;
                drag.end = snap(beat_of(pointer.x) - drag.offset).clamp(start, limit);
            }
            end = drag.end;
            if response.drag_stopped() {
                *active = None;
                if (end - stop).abs() > 1e-6 {
                    p.tracks[t].regions[r].params.loop_beats = (end - start) as f32;
                    changed = true;
                }
            }
        }
        if response.hovered() {
            response.on_hover_text(tr("Loop"));
        }
    }

    let painter = ui.painter_at(lanes);
    let repeats = Rect::from_min_max(
        pos2(x_of(start), full.top()),
        pos2(x_of(end), full.bottom()),
    );
    if end > start + 1e-6 && repeats.intersect(lanes).is_positive() {
        let ink = theme::ACCENT_BLUE;
        painter.rect_filled(repeats, 2.0, ink.gamma_multiply(0.18));
        painter.rect_stroke(repeats, 2.0, Stroke::new(1.0, ink), StrokeKind::Inside);
        let first = ((beat_of(lanes.left()) - start) / len).ceil().max(0.0) as usize;
        for i in first..Project::MAX_LOOP_REPEATS {
            let beat = start + i as f64 * len;
            let x = x_of(beat);
            if beat >= end - 1e-6 || x > lanes.right() {
                break;
            }
            painter.vline(x, repeats.y_range(), Stroke::new(1.0, ink));
        }
    }
    changed
}
