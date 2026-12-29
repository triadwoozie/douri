//! Channel EQ analyzer mode selector (`Off` / `Pre` / `Post`) and plot coordinate helpers,
//! extracted from `fx_ui.rs` and styled strictly with `theme::*` tokens.
//!
//! Adapted from fabox-os/Pro-Wave PR #294 (`channel_eq_graph.rs`, by Claude / Maxime Randazzo).

use crate::i18n::tr;
use crate::theme;
use egui::{CornerRadius, Stroke, Ui};

/// What the Channel EQ spectrum analyzer displays.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
#[allow(dead_code)]
pub(crate) enum Analyzer {
    #[default]
    Off,
    /// Spectrum of the signal entering the EQ.
    Pre,
    /// Spectrum of the signal leaving the EQ.
    Post,
}

#[allow(dead_code)]
impl Analyzer {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Off => tr("Off"),
            Self::Pre => tr("Pre"),
            Self::Post => tr("Post"),
        }
    }

    pub(crate) fn all() -> [Self; 3] {
        [Self::Off, Self::Pre, Self::Post]
    }
}

/// Renders compact `Off | Pre | Post` analyzer toggle buttons using `theme::*` tokens only.
#[allow(dead_code)]
pub(crate) fn analyzer_toggle(ui: &mut Ui, analyzer: &mut Analyzer) -> bool {
    let mut changed = false;
    egui::Frame::NONE
        .fill(theme::active_tokens().canvas_bg)
        .stroke(Stroke::new(1.0, theme::active_tokens().border))
        .corner_radius(CornerRadius::same(4))
        .inner_margin(2.0)
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                for mode in Analyzer::all() {
                    let selected = *analyzer == mode;
                    let text_col = if selected {
                        theme::TEXT
                    } else {
                        theme::TEXT_MUTED
                    };
                    let fill = if selected {
                        theme::ACCENT_TINT
                    } else {
                        theme::active_tokens().canvas_bg
                    };
                    let btn = egui::Button::new(
                        egui::RichText::new(mode.label()).small().color(text_col),
                    )
                    .fill(fill)
                    .stroke(if selected {
                        Stroke::new(1.0, theme::ACCENT_HIGHLIGHT)
                    } else {
                        Stroke::NONE
                    });
                    if ui.add(btn).clicked() && *analyzer != mode {
                        *analyzer = mode;
                        changed = true;
                    }
                }
            });
        });
    changed
}

/// Maps a frequency in `[20.0, 20_000.0]` Hz to normalized `[0.0, 1.0]` log-x plot space.
#[allow(dead_code)]
pub(crate) fn freq_to_norm_x(hz: f32) -> f32 {
    let lo = 20.0f32.ln();
    let hi = 20_000.0f32.ln();
    ((hz.clamp(20.0, 20_000.0).ln() - lo) / (hi - lo)).clamp(0.0, 1.0)
}

/// Maps a gain in `[-range_db, +range_db]` to normalized `[0.0, 1.0]` (top = 0.0, bottom = 1.0).
#[allow(dead_code)]
pub(crate) fn db_to_norm_y(db: f32, range_db: f32) -> f32 {
    let r = range_db.max(1.0);
    (0.5 - (db.clamp(-r, r) / (2.0 * r))).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn freq_and_db_mapping_endpoints_and_center() {
        assert!((freq_to_norm_x(20.0) - 0.0).abs() < 1e-6);
        assert!((freq_to_norm_x(20_000.0) - 1.0).abs() < 1e-6);
        let mid = freq_to_norm_x((20.0f32 * 20_000.0).sqrt());
        assert!((mid - 0.5).abs() < 1e-4, "geometric mean at center: {mid}");
        assert!((db_to_norm_y(24.0, 24.0) - 0.0).abs() < 1e-6);
        assert!((db_to_norm_y(0.0, 24.0) - 0.5).abs() < 1e-6);
        assert!((db_to_norm_y(-24.0, 24.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn analyzer_labels_and_default() {
        assert_eq!(Analyzer::default(), Analyzer::Off);
        assert_eq!(Analyzer::all().map(Analyzer::label), ["Off", "Pre", "Post"]);
    }
}
