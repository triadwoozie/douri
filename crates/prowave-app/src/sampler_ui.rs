// SPDX-License-Identifier: GPL-3.0-or-later
// Portions adapted from transit-audio/transit (MIT OR Apache-2.0, Copyright (c) 2024 transit contributors).

//! Transient-Slicing Sampler UI: 3-tab dark layout (`Pads`, `Slices`, `Instrument`).
//!
//! Provides interactive editing of drum pad grids, transient loop slicing, and pitched chromatic zones.

use prowave_engine::sampler::{detect_transients, slice_into_zones, LoopMode, SamplerMode, Zone};
use std::sync::Arc;

use crate::i18n::tr;
use crate::theme;

pub const DRUM_PAD_NAMES: [&str; 16] = [
    "Pad 1 (C1: Kick)",
    "Pad 2 (C#1: Side Stick)",
    "Pad 3 (D1: Snare)",
    "Pad 4 (D#1: Clap)",
    "Pad 5 (E1: Snare 2)",
    "Pad 6 (F1: Low Tom)",
    "Pad 7 (F#1: Closed Hat)",
    "Pad 8 (G1: Low Tom 2)",
    "Pad 9 (G#1: Pedal Hat)",
    "Pad 10 (A1: Mid Tom)",
    "Pad 11 (A#1: Open Hat)",
    "Pad 12 (B1: Mid Tom 2)",
    "Pad 13 (C2: High Tom)",
    "Pad 14 (C#2: Crash 1)",
    "Pad 15 (D2: High Tom 2)",
    "Pad 16 (D#2: Ride 1)",
];

/// The view state of the Sampler editor window.
#[derive(Debug, Clone, PartialEq)]
pub struct SamplerUiState {
    pub mode: SamplerMode,
    pub sensitivity: f32,
    pub selected_pad: usize,
    pub detected_slices: Vec<usize>,
    pub slice_preview_key: Option<u8>,
}

impl Default for SamplerUiState {
    fn default() -> Self {
        Self {
            mode: SamplerMode::Instrument,
            sensitivity: 0.65,
            selected_pad: 0,
            detected_slices: Vec::new(),
            slice_preview_key: None,
        }
    }
}

/// Renders the three-tab Sampler user interface.
pub fn show_sampler_ui(
    ui: &mut egui::Ui,
    state: &mut SamplerUiState,
    zones: &mut Vec<Zone>,
    active_audition: &mut Option<(u8, u8)>, // (pitch, vel)
) {
    ui.horizontal(|ui| {
        for (m, title, icon) in [
            (SamplerMode::Pads, "Pads", "▦"),
            (SamplerMode::Slices, "Slices", "✂"),
            (
                SamplerMode::Instrument,
                "Instrument",
                crate::icons::PIANO_KEYS,
            ),
        ] {
            let active = state.mode == m;
            let (bg, text_color) = if active {
                (
                    egui::Color32::from_rgb(0x32, 0x36, 0x42),
                    egui::Color32::WHITE,
                )
            } else {
                (
                    egui::Color32::from_rgb(0x20, 0x22, 0x26),
                    egui::Color32::from_rgb(0x8A, 0x8E, 0x99),
                )
            };

            let btn = egui::Button::new(format!("{icon}  {title}"))
                .fill(bg)
                .corner_radius(egui::CornerRadius::same(6))
                .min_size(egui::vec2(90.0, 26.0));

            if ui.add(btn).clicked() {
                state.mode = m;
            }
        }
    });

    ui.add_space(8.0);

    match state.mode {
        SamplerMode::Pads => show_pads_tab(ui, state, zones, active_audition),
        SamplerMode::Slices => show_slices_tab(ui, state, zones, active_audition),
        SamplerMode::Instrument => show_instrument_tab(ui, zones),
    }
}

/// 4x4 Drum pad grid tab.
fn show_pads_tab(
    ui: &mut egui::Ui,
    state: &mut SamplerUiState,
    zones: &[Zone],
    active_audition: &mut Option<(u8, u8)>,
) {
    ui.label(
        egui::RichText::new("4×4 Drum Trigger Grid (MIDI Notes 36–51)")
            .color(egui::Color32::from_rgb(0x8E, 0x92, 0x9C))
            .small(),
    );
    ui.add_space(6.0);

    let grid_size = 4;
    egui::Grid::new("sampler_pads_4x4_grid")
        .spacing([8.0, 8.0])
        .show(ui, |ui| {
            for row in 0..grid_size {
                for col in 0..grid_size {
                    // Standard drum pad mapping: row 3 is C1..D#1, row 0 is C2..D#2
                    let pad_idx = (3 - row) * 4 + col;
                    let midi_key = 36 + pad_idx as u8;
                    let is_selected = state.selected_pad == pad_idx;
                    let has_zone = zones.iter().any(|z| z.plays(midi_key, 100));

                    let (bg, stroke, text_col) = if is_selected {
                        (
                            egui::Color32::from_rgb(0x42, 0x58, 0x7E),
                            egui::Stroke::new(1.5, egui::Color32::from_rgb(0x60, 0x85, 0xC4)),
                            egui::Color32::WHITE,
                        )
                    } else if has_zone {
                        (
                            egui::Color32::from_rgb(0x28, 0x2C, 0x36),
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x3E, 0x43, 0x52)),
                            egui::Color32::from_rgb(0xE6, 0xE8, 0xEE),
                        )
                    } else {
                        (
                            egui::Color32::from_rgb(0x1C, 0x1E, 0x22),
                            egui::Stroke::new(1.0, egui::Color32::from_rgb(0x28, 0x2B, 0x32)),
                            egui::Color32::from_rgb(0x66, 0x6A, 0x75),
                        )
                    };

                    let pad_name = DRUM_PAD_NAMES.get(pad_idx).unwrap_or(&"Pad");
                    let btn = egui::Button::new(
                        egui::RichText::new(format!("Pad {}\n{}", pad_idx + 1, pad_name))
                            .color(text_col)
                            .strong(),
                    )
                    .fill(bg)
                    .stroke(stroke)
                    .corner_radius(egui::CornerRadius::same(8))
                    .min_size(egui::vec2(95.0, 60.0));

                    let resp = ui.add(btn);
                    if resp.clicked() {
                        state.selected_pad = pad_idx;
                        *active_audition = Some((midi_key, 100));
                    }

                    if col == grid_size - 1 {
                        ui.end_row();
                    }
                }
            }
        });
}

/// Transient-detection loop slicer tab.
fn show_slices_tab(
    ui: &mut egui::Ui,
    state: &mut SamplerUiState,
    zones: &mut Vec<Zone>,
    active_audition: &mut Option<(u8, u8)>,
) {
    ui.horizontal(|ui| {
        ui.label("Transient Sensitivity:");
        if ui
            .add(egui::Slider::new(&mut state.sensitivity, 0.05..=1.0).text("Threshold"))
            .changed()
        {
            if let Some(first) = zones.first() {
                let mono_frames: Vec<f32> = first
                    .sample
                    .frames
                    .iter()
                    .map(|[l, r]| (l + r) * 0.5)
                    .collect();
                state.detected_slices =
                    detect_transients(&mono_frames, first.sample.sample_rate, state.sensitivity);
            }
        }

        let slice_btn = egui::Button::new("Slice Loop to Pads")
            .fill(egui::Color32::from_rgb(0x2E, 0x44, 0x66))
            .corner_radius(egui::CornerRadius::same(6));
        if ui.add(slice_btn).clicked() {
            if let Some(first) = zones.first() {
                let sample_arc = first.sample.clone();
                let mono_frames: Vec<f32> = sample_arc
                    .frames
                    .iter()
                    .map(|[l, r]| (l + r) * 0.5)
                    .collect();
                let slices =
                    detect_transients(&mono_frames, sample_arc.sample_rate, state.sensitivity);
                *zones = slice_into_zones(sample_arc, &slices, 36);
                state.detected_slices = slices;
            }
        }
    });

    ui.add_space(8.0);
    ui.label(format!(
        "Detected Slices: {}",
        state.detected_slices.len().max(zones.len())
    ));

    // Horizontal slice trigger strip
    ui.horizontal_wrapped(|ui| {
        let count = state.detected_slices.len().max(zones.len()).min(16);
        for i in 0..count {
            let key = 36 + i as u8;
            let btn = egui::Button::new(format!("Slice {}", i + 1))
                .fill(egui::Color32::from_rgb(0x25, 0x28, 0x30))
                .corner_radius(egui::CornerRadius::same(4));
            if ui.add(btn).clicked() {
                *active_audition = Some((key, 100));
            }
        }
    });
}

#[derive(Clone)]
struct Capture {
    name: String,
    zone: Zone,
    slices: Arc<[Zone]>,
    stereo: Arc<[[[f32; 2]; 2]]>,
}

fn capture_id() -> egui::Id {
    egui::Id::unique("website-sampler")
}

pub(crate) fn stage_website(ctx: &egui::Context, path: &std::path::Path) -> Result<(), String> {
    let sample = Arc::new(prowave_engine::sample_file::read_sample(path)?);
    let frame_count = sample.frames.len();
    if frame_count == 0 {
        return Err("sampler fixture contains no frames".into());
    }
    let mut zone = Zone::new(sample.clone());
    zone.loop_mode = LoopMode::Sustain;
    zone.loop_start = frame_count / 4;
    zone.loop_end = frame_count * 3 / 4;
    zone.attack = 0.017;
    zone.decay = 0.14;
    zone.sustain = 0.64;
    zone.release = 0.31;
    let offsets = crate::track_drop_slice::detect_slices_adaptive(&sample, 16);
    let slices = slice_into_zones(sample.clone(), &offsets, 36).into();
    let stereo = sample
        .frames
        .chunks(frame_count.div_ceil(640))
        .map(|block| {
            block.iter().fold([[0.0f32; 2]; 2], |mut out, frame| {
                for ch in 0..2 {
                    out[ch][0] = out[ch][0].min(frame[ch]);
                    out[ch][1] = out[ch][1].max(frame[ch]);
                }
                out
            })
        })
        .collect();
    let name = path
        .file_stem()
        .ok_or("sampler fixture has no name")?
        .to_string_lossy()
        .into_owned();
    ctx.data_mut(|d| {
        d.insert_temp(
            capture_id(),
            Capture {
                name,
                zone,
                slices,
                stereo,
            },
        )
    });
    Ok(())
}

pub(crate) fn show_website(ctx: &egui::Context) {
    use egui::{pos2, vec2, Align2, FontId, Rect, Sense, Stroke};
    let Some(mut capture) = ctx.data(|d| d.get_temp::<Capture>(capture_id())) else {
        return;
    };
    let window = crate::website_shots::position(
        ctx,
        egui::Window::new(format!("{} · {}", tr("Sampler"), capture.name)),
        crate::website_shots::Window::Sampler,
    );
    let colors = [
        theme::ACCENT_CYAN,
        theme::ACCENT_VIOLET,
        theme::TRACK_ROSE,
        theme::TRACK_TEAL,
    ];
    crate::window_place::floating(ctx, window, vec2(800.0, 585.0), vec2(560.0, 430.0))
        .frame(crate::fx_ui::studio_window(ctx))
        .show(ctx, |ui| {
            ui.label(egui::RichText::new(tr("Waveform")).strong());
            let (rect, _) = ui
                .allocate_exact_size(vec2(ui.available_width().max(250.0), 198.0), Sense::hover());
            let frames = capture.zone.sample.frames.len() as f32;
            let x_of = |frame: usize| egui::lerp(rect.x_range(), frame as f32 / frames);
            let g = ui.painter_at(rect);
            g.rect_filled(rect, 4, theme::CANVAS_BG);
            let loop_range = Rect::from_min_max(
                pos2(x_of(capture.zone.loop_start), rect.top() + 14.0),
                pos2(x_of(capture.zone.loop_end), rect.bottom()),
            );
            g.rect_filled(loop_range, 0, theme::ACCENT_AMBER.gamma_multiply(0.065));
            for ch in 0..2 {
                let mid = rect.top() + rect.height() * (0.31 + 0.43 * ch as f32);
                g.hline(rect.x_range(), mid, theme::BORDER_STROKE);
                for (i, peak) in capture.stereo.iter().enumerate() {
                    let x = egui::lerp(
                        rect.x_range(),
                        (i as f32 + 0.5) / capture.stereo.len() as f32,
                    );
                    let h = rect.height() * 0.70;
                    g.line_segment(
                        [
                            pos2(x, mid - peak[ch][1] * h),
                            pos2(x, mid - peak[ch][0] * h),
                        ],
                        Stroke::new(1.1, colors[ch]),
                    );
                }
                g.text(
                    pos2(rect.left() + 8.0, mid - 5.0),
                    Align2::LEFT_BOTTOM,
                    ["L", "R"][ch],
                    FontId::monospace(10.0),
                    theme::TEXT,
                );
            }
            for (i, slice) in capture.slices.iter().enumerate() {
                let x = x_of(slice.start);
                let color = colors[i % colors.len()];
                g.vline(x, rect.y_range(), Stroke::new(1.0, color));
                g.text(
                    pos2(x + 4.0, rect.top() + 8.0),
                    Align2::LEFT_CENTER,
                    format!("{:02}", i + 1),
                    FontId::monospace(10.0),
                    color,
                );
            }
            g.hline(
                loop_range.x_range(),
                loop_range.top(),
                Stroke::new(2.0, theme::ACCENT_AMBER),
            );
            for (i, frame) in [capture.zone.loop_start, capture.zone.loop_end]
                .into_iter()
                .enumerate()
            {
                let x = x_of(frame);
                let handle =
                    Rect::from_center_size(pos2(x, loop_range.top() + 6.0), vec2(8.0, 16.0));
                let response = ui.interact(
                    handle,
                    ui.scope_id().with(("loop-handle", i)),
                    Sense::drag(),
                );
                if response.dragged() {
                    if let Some(pos) = response.interact_pointer_pos() {
                        let at = ((pos.x - rect.left()) / rect.width()).clamp(0.0, 1.0) * frames;
                        if i == 0 {
                            capture.zone.loop_start =
                                (at as usize).min(capture.zone.loop_end.saturating_sub(1));
                        } else {
                            capture.zone.loop_end = (at as usize).max(capture.zone.loop_start + 1);
                        }
                    }
                }
                g.rect_filled(handle, 1, theme::ACCENT_AMBER);
            }
            ui.add_space(9.0);
            ui.label(egui::RichText::new(tr("Envelope")).strong());
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 115.0), Sense::hover());
            let zone = &mut capture.zone;
            crate::widgets::daw_adsr_envelope(
                ui,
                ui.scope_id().with("sample-envelope"),
                rect,
                &mut zone.attack,
                &mut zone.decay,
                &mut zone.sustain,
                &mut zone.release,
                0.25,
                0.5,
                1.0,
            );
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                ui.strong(tr("Chromatic"));
                ui.label(format!(
                    "{} {}",
                    tr("Root Key:"),
                    crate::step_editor::note_name(zone.root_key)
                ));
            });
            let (keys, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 58.0), Sense::hover());
            let g = ui.painter_at(keys);
            let n = capture.slices.len().max(12);
            for i in 0..n {
                let rect = Rect::from_min_max(
                    pos2(egui::lerp(keys.x_range(), i as f32 / n as f32), keys.top()),
                    pos2(
                        egui::lerp(keys.x_range(), (i + 1) as f32 / n as f32),
                        keys.bottom(),
                    ),
                )
                .shrink(1.0);
                let key = 36 + i as u8;
                let zone = capture
                    .slices
                    .iter()
                    .position(|z| (z.key_low..=z.key_high).contains(&key));
                let fill = zone.map_or(theme::CARD_BG, |i| {
                    colors[i % colors.len()].gamma_multiply(0.28)
                });
                g.rect_filled(rect, 3, fill);
                g.text(
                    rect.center_bottom() - vec2(0.0, 8.0),
                    Align2::CENTER_BOTTOM,
                    crate::step_editor::note_name(key),
                    FontId::monospace(10.0),
                    theme::TEXT,
                );
            }
        });
    ctx.data_mut(|d| d.insert_temp(capture_id(), capture));
}

/// Pitched chromatic instrument tab.
fn show_instrument_tab(ui: &mut egui::Ui, zones: &mut [Zone]) {
    if zones.is_empty() {
        ui.label("No sample zones loaded in this instrument.");
        return;
    }

    ui.label(
        egui::RichText::new("Chromatic Multi-Zone Instrument Map")
            .color(egui::Color32::from_rgb(0x8E, 0x92, 0x9C))
            .small(),
    );
    ui.add_space(6.0);

    let sel_id = egui::Id::unique("sampler_selected_zone");
    let mut selected_zone: usize = ui
        .ctx()
        .data(|d| d.get_temp(sel_id).unwrap_or(0))
        .min(zones.len().saturating_sub(1));

    if zones.len() > 1 {
        ui.horizontal_wrapped(|ui| {
            for (i, z) in zones.iter().enumerate().take(8) {
                if ui
                    .selectable_label(
                        selected_zone == i,
                        format!("Zone {} (K{})", i + 1, z.root_key),
                    )
                    .clicked()
                {
                    selected_zone = i;
                }
            }
        });
        ui.add_space(4.0);
    }
    ui.ctx().data_mut(|d| d.insert_temp(sel_id, selected_zone));

    if let Some(zone) = zones.get_mut(selected_zone) {
        let (env_rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width().max(260.0), 108.0),
            egui::Sense::hover(),
        );
        crate::widgets::daw_adsr_envelope(
            ui,
            egui::Id::unique(("sampler_adsr", selected_zone)),
            env_rect,
            &mut zone.attack,
            &mut zone.decay,
            &mut zone.sustain,
            &mut zone.release,
            2.0,
            2.0,
            5.0,
        );
        ui.add_space(6.0);
    }

    for (i, zone) in zones.iter_mut().enumerate().take(8) {
        ui.horizontal(|ui| {
            ui.label(format!("Zone {}: Root Key {}", i + 1, zone.root_key));
            ui.add(egui::Slider::new(&mut zone.tune_cents, -1200.0..=1200.0).text("Tune"));
            ui.add(egui::Slider::new(&mut zone.attack, 0.001..=2.0).text("Attack"));
            ui.add(egui::Slider::new(&mut zone.release, 0.01..=5.0).text("Release"));

            let loop_text = match zone.loop_mode {
                LoopMode::NoLoop => "No Loop",
                LoopMode::OneShot => "One-Shot",
                LoopMode::Continuous => "Continuous",
                LoopMode::Sustain => "Sustain Loop",
            };
            egui::ComboBox::from_id_salt(format!("zone_loop_{i}"))
                .selected_text(loop_text)
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut zone.loop_mode, LoopMode::NoLoop, "No Loop");
                    ui.selectable_value(&mut zone.loop_mode, LoopMode::OneShot, "One-Shot");
                    ui.selectable_value(&mut zone.loop_mode, LoopMode::Continuous, "Continuous");
                    ui.selectable_value(&mut zone.loop_mode, LoopMode::Sustain, "Sustain Loop");
                });
        });
    }
}
