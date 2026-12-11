// Copyright (c) 2026 ArtCraft Team and the SoundCraft contributors
// SPDX-License-Identifier: MIT OR Apache-2.0

//! MultiMeter: ITU-R BS.1770 / EBU R128 Loudness and True Peak Analyzer.
//!
//! Provides real-time momentary (400 ms), short-term (3 s), and gated integrated LUFS
//! measurements alongside 4× polyphase oversampled True Peak (dBTP) detection. The optional
//! K-System scale modes (K-12, K-14, K-20) follow the reference scales described in
//! mzuther/K-Meter (https://github.com/mzuther/K-Meter, GPL-3.0).

use egui::{pos2, vec2, Color32, CornerRadius, Rect, RichText, Sense, Stroke, Ui};

use crate::engine_sync::EngineSync;
use crate::i18n::tr;
use crate::mixer::Meters;
use crate::theme::{
    ACCENT_AMBER, ACCENT_BLUE, ACCENT_CRIMSON, ACCENT_EMERALD, BORDER, CANVAS_BG, CARD_BG,
    CHROME_BG, TEXT, TEXT_MUTED,
};
use crate::widgets::{daw_goniometer, linear_to_db, PpmBallistics, VuBallistics, METER_FLOOR_DB};

const K_SCALES: [u8; 3] = [12, 14, 20];

fn k_scale_id() -> egui::Id {
    egui::Id::unique("multimeter_k_scale")
}

pub(crate) fn set_k_scale(ctx: &egui::Context, scale: u8) {
    ctx.data_mut(|data| data.insert_temp(k_scale_id(), Some(scale)));
}

/// Renders the MultiMeter analyzer window.
pub fn show(ctx: &egui::Context, open: &mut bool, meters: &Meters, sync: &mut Option<EngineSync>) {
    if !*open {
        return;
    }

    let frame = egui::Frame::NONE
        .fill(CHROME_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(10))
        .inner_margin(egui::Margin::symmetric(16, 14));

    let paired = crate::website_shots::is_scene(ctx, "mastering");
    let width = if paired {
        crate::website_shots::paired_face_width(ctx, 440.0, 34.0)
    } else {
        440.0
    };
    let window = crate::website_shots::position(
        ctx,
        crate::liquid_glass::glass_window(tr("MultiMeter · Loudness & True Peak")),
        crate::website_shots::Window::Multimeter,
    );
    let window = if paired {
        window.max_width(width)
    } else {
        window
    };
    window
        .id(egui::Id::unique("multimeter_window"))
        .open(open)
        .default_width(width)
        .min_width(width.min(400.0))
        .resizable(true)
        .frame(frame)
        .show(ctx, |ui| {
            render_content(ui, meters, sync);
        });
}

fn render_content(ui: &mut Ui, meters: &Meters, sync: &mut Option<EngineSync>) {
    ui.columns(2, |columns| {
        let tp = meters.master_true_peak_db;
        let is_clipped = tp > 0.0;
        card(&mut columns[0], |ui| {
            ui.label(RichText::new(tr("True Peak")).size(11.0).color(TEXT_MUTED));
            let tp_text = if tp <= -100.0 {
                "-∞ dBTP".to_string()
            } else {
                format!("{tp:+.1} dBTP")
            };
            let tp_col = if is_clipped { ACCENT_CRIMSON } else { TEXT };
            ui.label(RichText::new(tp_text).size(20.0).strong().color(tp_col));
            if is_clipped {
                ui.label(
                    RichText::new(tr("Clip detected"))
                        .size(10.0)
                        .color(ACCENT_CRIMSON),
                );
            } else {
                ui.label(
                    RichText::new(tr("Inter-sample peak (4×)"))
                        .size(10.0)
                        .color(TEXT_MUTED),
                );
            }
        });

        let lufs_i = meters.master_lufs_integrated;
        card(&mut columns[1], |ui| {
            ui.label(
                RichText::new(tr("Integrated Loudness"))
                    .size(11.0)
                    .color(TEXT_MUTED),
            );
            let lufs_text = if lufs_i <= -100.0 {
                "-∞ LUFS".to_string()
            } else {
                format!("{lufs_i:.1} LUFS")
            };
            ui.label(
                RichText::new(lufs_text)
                    .size(20.0)
                    .strong()
                    .color(ACCENT_BLUE),
            );
            ui.label(
                RichText::new(tr("Target: -14 (stream) · -23 (EBU)"))
                    .size(10.0)
                    .color(TEXT_MUTED),
            );
        });
    });

    ui.add_space(12.0);

    meter_bar(
        ui,
        tr("Momentary (400 ms)"),
        meters.master_lufs_momentary,
        -14.0,
    );
    ui.add_space(6.0);
    meter_bar(ui, tr("Short-term (3 s)"), meters.master_lufs_short, -14.0);

    ui.add_space(12.0);
    let mut scale = ui.data(|data| data.get_temp::<Option<u8>>(k_scale_id()).flatten());
    ui.horizontal_wrapped(|ui| {
        ui.label(RichText::new(tr("K-Scale")).color(TEXT_MUTED));
        let mut changed = ui.selectable_value(&mut scale, None, tr("Off")).changed();
        for k in K_SCALES {
            changed |= ui
                .selectable_value(&mut scale, Some(k), format!("K-{k}"))
                .changed();
        }
        if changed {
            ui.data_mut(|data| data.insert_temp(k_scale_id(), scale));
        }
    });
    ui.add_space(6.0);
    render_stereo_and_ballistics(ui, meters, scale);

    ui.add_space(14.0);

    ui.horizontal_wrapped(|ui| {
        if ui.button(tr("Reset")).clicked() {
            if let Some(s) = sync.as_mut() {
                s.reset_loudness_meter();
            }
        }
        ui.label(
            RichText::new(tr("EBU R128: -70 LUFS absolute, -10 LU relative"))
                .size(10.0)
                .color(TEXT_MUTED),
        );
    });
}

fn card(ui: &mut Ui, add_contents: impl FnOnce(&mut Ui)) {
    let frame = egui::Frame::NONE
        .fill(CARD_BG)
        .stroke(Stroke::new(1.0, BORDER))
        .corner_radius(CornerRadius::same(6))
        .inner_margin(egui::Margin::symmetric(10, 8));

    frame.show(ui, |ui| {
        ui.set_min_size(vec2(ui.available_width(), 72.0));
        add_contents(ui);
    });
}

fn meter_bar(ui: &mut Ui, label: &str, lufs: f32, target: f32) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(10.5).color(TEXT));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let val = if lufs <= -100.0 {
                "-∞".to_string()
            } else {
                format!("{lufs:.1} LUFS")
            };
            ui.label(RichText::new(val).size(10.5).monospace().color(TEXT_MUTED));
        });
    });

    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 16.0), Sense::hover());
    let g = ui.painter();

    // Background track
    g.rect_filled(rect, CornerRadius::same(3), CANVAS_BG);
    g.rect_stroke(
        rect,
        CornerRadius::same(3),
        Stroke::new(1.0, BORDER),
        egui::StrokeKind::Inside,
    );

    // Scale mapping: -60 LUFS .. 0 LUFS -> 0.0 .. 1.0
    let norm = ((lufs + 60.0) / 60.0).clamp(0.0, 1.0);
    if norm > 0.005 {
        let bar_w = rect.width() * norm;
        let fill_rect = Rect::from_min_size(rect.min, vec2(bar_w, rect.height()));
        let fill_col = if lufs > 0.0 {
            ACCENT_CRIMSON
        } else if lufs > -9.0 {
            ACCENT_AMBER
        } else {
            ACCENT_EMERALD
        };
        g.rect_filled(fill_rect, CornerRadius::same(3), fill_col);
    }

    // Target marker line (e.g. -14 LUFS)
    let target_norm = ((target + 60.0) / 60.0).clamp(0.0, 1.0);
    let target_x = rect.left() + rect.width() * target_norm;
    g.line_segment(
        [pos2(target_x, rect.top()), pos2(target_x, rect.bottom())],
        Stroke::new(1.5, ACCENT_BLUE),
    );
}

#[derive(Clone, Default)]
struct BallisticsState {
    vu_l: VuBallistics,
    vu_r: VuBallistics,
    ppm_l: PpmBallistics,
    ppm_r: PpmBallistics,
    trail: Vec<(f32, f32)>,
}

fn render_stereo_and_ballistics(ui: &mut Ui, meters: &Meters, scale: Option<u8>) {
    let dt = ui.input(|i| i.unstable_dt).clamp(0.001, 0.05);
    let (l, r) = meters.master;
    let l_db = linear_to_db(l);
    let r_db = linear_to_db(r);

    let state_id = egui::Id::unique("multimeter_ballistics_state");
    let mut state = ui
        .ctx()
        .data_mut(|d| d.get_temp::<BallisticsState>(state_id))
        .unwrap_or_default();

    state.vu_l.step(l_db, dt);
    state.vu_r.step(r_db, dt);
    state.ppm_l.step(l_db, dt);
    state.ppm_r.step(r_db, dt);

    let width = ui.available_width() - 134.0 - ui.spacing().item_spacing.x * 2.0;
    ui.horizontal_top(|ui| {
        let (gonio_rect, _) = ui.allocate_exact_size(vec2(124.0, 124.0), Sense::hover());
        daw_goniometer(ui, gonio_rect, l, r, &mut state.trail);

        ui.add_space(10.0);

        ui.vertical(|ui| {
            ui.set_width(width.max(120.0));
            // Keep Reset in place when the meter stack switches between two and four bars.
            ui.set_min_height(160.0);
            if let Some(k) = scale {
                for (label, (average, peak)) in ["L", "R"]
                    .into_iter()
                    .zip(meters.master_k_average_db.into_iter().zip([l_db, r_db]))
                {
                    k_bar(ui, label, average, peak, k);
                    ui.add_space(6.0);
                }
                return;
            }
            ballistic_bar(
                ui,
                "VU L (300 ms)",
                state.vu_l.db(),
                state.vu_l.norm(),
                ACCENT_EMERALD,
            );
            ui.add_space(4.0);
            ballistic_bar(
                ui,
                "VU R (300 ms)",
                state.vu_r.db(),
                state.vu_r.norm(),
                ACCENT_EMERALD,
            );
            ui.add_space(6.0);
            ballistic_bar(
                ui,
                "PPM L (5 ms)",
                state.ppm_l.db(),
                state.ppm_l.norm(),
                ACCENT_BLUE,
            );
            ui.add_space(4.0);
            ballistic_bar(
                ui,
                "PPM R (5 ms)",
                state.ppm_r.db(),
                state.ppm_r.norm(),
                ACCENT_BLUE,
            );
        });
    });

    if l > 0.001
        || r > 0.001
        || state.ppm_l.db() > METER_FLOOR_DB + 0.5
        || state.ppm_r.db() > METER_FLOOR_DB + 0.5
    {
        crate::redraw::next_frame(ui.ctx());
    }

    ui.ctx().data_mut(|d| d.insert_temp(state_id, state));
}

fn level_label(ui: &mut Ui, label: &str, formatted: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(label).size(10.0).color(TEXT_MUTED));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(RichText::new(formatted).size(10.0).monospace().color(TEXT));
        });
    });
}

fn ballistic_bar(ui: &mut Ui, label: &str, db: f32, norm: f32, color: Color32) {
    let value = if db <= METER_FLOOR_DB + 0.1 {
        "-∞ dB".to_string()
    } else {
        format!("{db:+.1} dB")
    };
    level_label(ui, label, &value);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 8.0), Sense::hover());
    let g = ui.painter();
    g.rect_filled(rect, CornerRadius::same(2), CANVAS_BG);
    if norm > 0.005 {
        let fill_col = if db > -3.0 {
            ACCENT_CRIMSON
        } else if db > -12.0 {
            ACCENT_AMBER
        } else {
            color
        };
        g.rect_filled(
            Rect::from_min_size(rect.min, vec2(rect.width() * norm, rect.height())),
            CornerRadius::same(2),
            fill_col,
        );
    }
}

fn k_fraction(level_db: f32, scale: u8) -> f32 {
    ((level_db + f32::from(scale) + 40.0) / 52.0).clamp(0.0, 1.0)
}

fn k_bar(ui: &mut Ui, side: &str, average: f32, peak: f32, scale: u8) {
    let zero = -f32::from(scale);
    let value = if average < -100.0 {
        "-∞ dB".to_string()
    } else {
        format!("{:+.1} dB", average - zero)
    };
    level_label(ui, side, &value);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    let g = ui.painter();
    g.rect_filled(rect, 2.0, CANVAS_BG);
    let x = |db| rect.left() + rect.width() * k_fraction(db, scale);
    for (lo, hi, fill) in [
        (zero - 40.0, zero, ACCENT_EMERALD),
        (zero, zero + 4.0, ACCENT_AMBER),
        (zero + 4.0, zero + 12.0, ACCENT_CRIMSON),
    ] {
        if average > lo {
            g.rect_filled(
                Rect::from_min_max(
                    pos2(x(lo), rect.top()),
                    pos2(x(average.min(hi)), rect.bottom()),
                ),
                0.0,
                fill,
            );
        }
    }
    g.vline(x(zero), rect.y_range(), Stroke::new(1.0, TEXT_MUTED));
    if peak > METER_FLOOR_DB {
        g.vline(x(peak), rect.y_range(), Stroke::new(2.0, TEXT));
    }
}
