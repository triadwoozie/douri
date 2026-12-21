//! Where the window goes on the screen.
//!
//! Windows remembers a window's position per program, and it remembers a minimized window as
//! -32000, -32000 (the value Win32 uses for "minimized"). Restoring that on the next start puts
//! the window off every monitor: it looks as if Dōri opened nothing at all and closed again,
//! which is one of the ways a start on Windows 10 ends without a window. The position is only
//! used when a wide-enough part of the window lands on a monitor; otherwise the window is
//! centred on the one the pointer is on.
use egui::{pos2, Rect, Vec2};

/// Win32's coordinates for a minimized window. Some drivers and DPI setups also report
/// -32000 + border for a window that is really off-screen.
pub const MINIMIZED: f32 = -32_000.0;
/// How much of the window's width and height must be on a monitor to use that position: its
/// title bar and its corners, so it can be dragged and resized back.
const VISIBLE: f32 = 0.25;

/// Fits a floating editor inside the current viewport, including its title and resize handles.
pub fn floating<'a>(
    ctx: &egui::Context,
    window: egui::Window<'a>,
    preferred: Vec2,
    minimum: Vec2,
) -> egui::Window<'a> {
    floating_scrolled(ctx, window, preferred, minimum, [true, true])
}

/// Like [`floating`], for a window whose face reflows to its width and so must never scroll
/// sideways; only the height scrolls when a small viewport cannot fit the whole face.
pub fn floating_no_hscroll<'a>(
    ctx: &egui::Context,
    window: egui::Window<'a>,
    preferred: Vec2,
    minimum: Vec2,
) -> egui::Window<'a> {
    floating_scrolled(ctx, window, preferred, minimum, [false, true])
}

fn floating_scrolled<'a>(
    ctx: &egui::Context,
    window: egui::Window<'a>,
    preferred: Vec2,
    minimum: Vec2,
    scroll: [bool; 2],
) -> egui::Window<'a> {
    let viewport = ctx.content_rect();
    let bounds = viewport.shrink(16.0_f32.min(viewport.size().min_elem() * 0.25));
    window
        .constrain_to(bounds)
        .max_size(bounds.size())
        .min_size(minimum.min(bounds.size()))
        .default_size(preferred.min(bounds.size()))
        .scroll(scroll)
}

/// Keeps the position of a previous run when enough of the window is on a monitor, and centres
/// it on `monitor` when it is not. `monitor` is the size of the screen the window opens on and
/// `monitor_origin` its top-left corner (zero for the primary monitor).
pub fn restored(
    saved: Option<(f32, f32)>,
    size: Vec2,
    monitor: Vec2,
    monitor_origin: (f32, f32),
) -> egui::Pos2 {
    let centered = pos2(
        monitor_origin.0 + ((monitor.x - size.x) / 2.0).max(0.0),
        monitor_origin.1 + ((monitor.y - size.y) / 2.0).max(0.0),
    );
    let Some((x, y)) = saved else {
        return centered;
    };
    let window = Rect::from_min_size(pos2(x, y), size);
    let screen = Rect::from_min_size(
        pos2(monitor_origin.0, monitor_origin.1),
        Vec2::new(monitor.x.max(1.0), monitor.y.max(1.0)),
    );
    // A window remembered as minimized (or dragged far off) is not somewhere the user can see.
    if x <= MINIMIZED + 8.0 || y <= MINIMIZED + 8.0 {
        return centered;
    }
    let on_screen = window.intersect(screen);
    if on_screen.width() >= size.x * VISIBLE && on_screen.height() >= size.y * VISIBLE {
        pos2(x, y)
    } else {
        centered
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn floating_editor_clamps_saved_position_and_size_after_viewport_shrinks() {
        let mut h = crate::ui_test::Harness::new(1_200.0, 900.0);
        let mut rect = Rect::NOTHING;
        let mut show = |ui: &mut egui::Ui| {
            if let Some(out) = floating(
                ui.ctx(),
                egui::Window::new("Floating Editor").default_pos(pos2(550.0, 400.0)),
                Vec2::new(610.0, 570.0),
                Vec2::new(310.0, 220.0),
            )
            .show(ui.ctx(), |ui| {
                ui.allocate_space(Vec2::splat(900.0));
            }) {
                rect = out.response.rect;
            }
        };
        h.settle(&mut show);
        h.size = Vec2::new(300.0, 200.0);
        h.settle(&mut show);
        let inside = Rect::from_min_size(egui::Pos2::ZERO, h.size).shrink(16.0);
        assert!(inside.expand(1.0).contains_rect(rect), "{rect:?}");
        assert!((rect.width() - inside.width()).abs() <= 1.0, "{rect:?}");
    }

    #[test]
    fn a_minimized_window_is_centred_instead_of_restored_off_screen() {
        let size = Vec2::new(1600.0, 980.0);
        let at = restored(
            Some((-32_000.0, -32_000.0)),
            size,
            Vec2::new(1920.0, 1080.0),
            (0.0, 0.0),
        );
        assert_eq!(at, pos2(160.0, 50.0));
    }

    #[test]
    fn a_monitor_left_of_the_primary_one_has_a_negative_origin() {
        let size = Vec2::new(1280.0, 800.0);
        let monitor = Vec2::new(1920.0, 1080.0);
        // The same position is off the primary monitor (centred) and on the one to its left.
        assert_eq!(
            restored(Some((-1920.0, 0.0)), size, monitor, (0.0, 0.0)),
            pos2(320.0, 140.0)
        );
        assert_eq!(
            restored(Some((-1920.0, 0.0)), size, monitor, (-1920.0, 0.0)),
            pos2(-1920.0, 0.0)
        );
    }

    #[test]
    fn a_position_that_is_off_every_monitor_is_centred() {
        let size = Vec2::new(1600.0, 980.0);
        let monitor = Vec2::new(1920.0, 1080.0);
        let at = restored(Some((4000.0, 200.0)), size, monitor, (0.0, 0.0));
        assert_eq!(at, pos2(160.0, 50.0));
    }

    #[test]
    fn a_window_still_partly_on_screen_is_kept() {
        let size = Vec2::new(1600.0, 980.0);
        let at = restored(
            Some((-400.0, 300.0)),
            size,
            Vec2::new(1920.0, 1080.0),
            (0.0, 0.0),
        );
        assert_eq!(at, pos2(-400.0, 300.0));
    }

    #[test]
    fn no_saved_position_centres_the_window() {
        let at = restored(
            None,
            Vec2::new(760.0, 520.0),
            Vec2::new(1920.0, 1080.0),
            (0.0, 0.0),
        );
        assert_eq!(at, pos2(580.0, 280.0));
    }
}
