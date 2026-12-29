// SPDX-License-Identifier: GPL-3.0-or-later
// Portions adapted from transit-audio/transit (MIT OR Apache-2.0, Copyright (c) 2024 transit contributors).

//! The Sampler and Quick Sampler windows.
//!
//! The window follows the reference's Quick Sampler: the four mode buttons (`Classic`,
//! `One Shot`, `Slice`, `Recorder`) above the sample, the sample's name with `<` and `>` arrows,
//! `Snap` and `Zoom`, an editable waveform (start and end, fades, loop, slices and a playhead),
//! `Main`/`Detail` sub-views under it, and the strip below the wave with the root key, cents,
//! playback direction, `Follow Tempo` and `Speed`.
//!
//! A track's Sampler is `Track::sampler` (`SamplerUse`). The zones are built off the audio
//! thread by `sampler_load.rs` from the source and `model::SamplerView::apply`; this window
//! edits the view (and the dials), and `engine_sync.rs` passes the changes on.

use prowave_engine::sampler::{detect_transients, slice_into_zones, LoopMode, SamplerMode, Zone};
use std::sync::Arc;

use crate::i18n::{tr, trf};
use crate::model::{Project, SamplerUse, SamplerView};
use crate::theme;
use crate::UiState;
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, Ui,
};

/// The mode buttons, in the reference's order.
pub const MODES: [(&str, SamplerMode); 4] = [
    ("Classic", SamplerMode::Classic),
    ("One Shot", SamplerMode::OneShot),
    ("Slice", SamplerMode::Slice),
    ("Recorder", SamplerMode::Recorder),
];

/// The Snap menu, in the reference's order (0 Off, 1 Zero-X, 2 Beat, 3 Grid).
pub const SNAPS: [&str; 4] = ["Off", "Zero-X", "Beat", "Grid"];

/// The loop modes the Detail page offers (the engine's [`LoopMode`], as the reference names
/// them).
const LOOP_MODES: [(&str, LoopMode); 4] = [
    ("No Loop", LoopMode::NoLoop),
    ("Forward", LoopMode::Continuous),
    ("Sustain", LoopMode::Sustain),
    ("One Shot", LoopMode::OneShot),
];

/// Every text the window shows that the source scan cannot see (names taken from arrays).
pub(crate) fn text_keys() -> impl Iterator<Item = &'static str> {
    MODES
        .into_iter()
        .map(|(name, _)| name)
        .chain(SNAPS)
        .chain(LOOP_MODES.into_iter().map(|(name, _)| name))
        .chain(["Forward", "Reverse"])
}

/// The view state of the Sampler editor window (kept in `UiState`, not in the project).
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SamplerUiState {
    /// The zone the Detail page edits.
    pub selected_zone: usize,
    /// The slice starts the Slice page found, in frames.
    pub detected_slices: Vec<usize>,
    /// The file `detected_slices` were found in.
    pub slices_of: Option<std::path::PathBuf>,
}

/// The window, while `UiState::show_sampler` names a track that has a Sampler.
pub fn show(ctx: &egui::Context, p: &mut Project, s: &mut UiState) {
    let Some(ti) = s.show_sampler else {
        return;
    };
    let Some(sampler) = p.tracks.get(ti).and_then(|t| t.sampler.clone()) else {
        s.show_sampler = None;
        return;
    };
    let mut edited = sampler.clone();
    let mut open = true;
    let title = format!("{} · {}", tr("Sampler"), p.tracks[ti].name);
    let window = crate::website_shots::position(
        ctx,
        egui::Window::new(title),
        crate::website_shots::Window::Sampler,
    )
    .id(egui::Id::unique("sampler_window"))
    .open(&mut open)
    .resizable(false)
    .frame(
        egui::Frame::NONE
            .fill(theme::active_tokens().chrome_bg)
            .stroke(theme::BORDER_STROKE)
            .corner_radius(CornerRadius::same(8)),
    );
    let mut picked = None;
    let mut play = false;
    crate::window_place::floating(ctx, window, vec2(700.0, 470.0), vec2(550.0, 360.0)).show(
        ctx,
        |ui| {
            mode_bar(ui, &mut edited);
            // The body rows keep the same side margin as the mode bar and the bottom strip.
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(8, 0))
                .show(ui, |ui| {
                    sample_bar(ui, &mut edited, &mut picked);
                    ui.add_space(4.0);
                    waveform(ui, &mut edited, s, &mut play);
                    ui.add_space(6.0);
                    sub_view(ui, &mut edited, s);
                    ui.add_space(6.0);
                });
            bottom_strip(ui, &mut edited, p.tempo_at(0.0));
        },
    );
    if let Some(path) = picked {
        let source = crate::sampler_load::SamplerSource::Audio {
            path,
            root: edited.view.root_key,
            looped: edited.view.loop_mode != LoopMode::NoLoop,
        };
        edited = SamplerUse::new(source);
        s.sampler_state.detected_slices.clear();
        s.sampler_state.slices_of = None;
    }
    if play {
        // The window plays the sample itself: the note on and off of its root key.
        s.audition.push(crate::piano_roll::Audition::On {
            pitch: edited.view.root_key,
            vel: 100,
            track: ti as u16,
        });
        s.audition.push(crate::piano_roll::Audition::Off {
            pitch: edited.view.root_key,
        });
    }
    if edited != sampler {
        p.tracks[ti].sampler = Some(edited);
    }
    if !open {
        s.show_sampler = None;
    }
}

/// Picks an audio file for the sample (not under test: the portal would block).
fn pick_sample() -> Option<std::path::PathBuf> {
    if cfg!(test) {
        return None;
    }
    rfd::FileDialog::new()
        .add_filter(
            "Audio",
            &[
                "wav", "aif", "aiff", "flac", "ogg", "mp3", "caf", "m4a", "alac",
            ],
        )
        .pick_file()
}

/// The four mode buttons. The mode decides how the sample's zones are built: Classic loops
/// across the keys, One Shot plays to its end, Slice maps the transients to the keys, Recorder
/// plays a recording.
fn mode_bar(ui: &mut Ui, sampler: &mut SamplerUse) {
    egui::Frame::NONE
        .fill(theme::active_tokens().menu_bar_bg)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 3.0);
                for (label, mode) in MODES {
                    let active = sampler.view.mode == mode;
                    if ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(tr(label).to_ascii_uppercase()).size(9.0),
                            )
                            .min_size(vec2(72.0, 20.0))
                            .fill(if active {
                                theme::active_tokens().card_hover
                            } else {
                                theme::active_tokens().well_bg
                            })
                            .stroke(if active {
                                Stroke::new(1.0, theme::TEXT_MUTED)
                            } else {
                                theme::BORDER_STROKE
                            }),
                        )
                        .clicked()
                    {
                        sampler.view.mode = mode;
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if let Some(error) = crate::sampler_load::error(sampler.source.path()) {
                        ui.label(
                            egui::RichText::new(error)
                                .size(9.0)
                                .color(theme::ACCENT_AMBER),
                        );
                    }
                });
            });
        });
}

/// The sample's name with the `<` and `>` arrows, the Load button, `Snap` and `Zoom`.
fn sample_bar(ui: &mut Ui, sampler: &mut SamplerUse, picked: &mut Option<std::path::PathBuf>) {
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        if ui.small_button("‹").clicked() {
            picked_from_history(sampler, picked, -1);
        }
        let name = sampler.source.name();
        let shown = if name.is_empty() {
            tr("Sample").to_string()
        } else {
            name
        };
        ui.label(egui::RichText::new(shown).size(11.0).color(theme::TEXT));
        if ui.small_button("›").clicked() {
            picked_from_history(sampler, picked, 1);
        }
        if ui.button(tr("Load Sample…")).clicked() {
            if let Some(path) = pick_sample() {
                *picked = Some(path);
            }
        }
    });
    // `Snap` and `Zoom` sit on their own row, right-aligned, so they never crowd the file name.
    ui.horizontal(|ui| {
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            // Right to left, so a control is added before its label to read `label · control`.
            ui.spacing_mut().slider_width = 110.0;
            ui.add(
                egui::Slider::new(&mut sampler.view.zoom, 0.0..=1.0)
                    .show_value(false)
                    .trailing_fill(true),
            );
            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(tr("Zoom"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add_space(10.0);
            egui::ComboBox::from_id_salt("sampler_snap")
                .width(80.0)
                .selected_text(tr(SNAPS[sampler.view.snap.min(3)]))
                .show_ui(ui, |ui| {
                    for (i, snap) in SNAPS.into_iter().enumerate() {
                        ui.selectable_value(&mut sampler.view.snap, i, tr(snap));
                    }
                });
            ui.add_space(2.0);
            ui.label(
                egui::RichText::new(tr("Snap"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
        });
    });
}

/// The previous or next audio file in the sample's folder (`<` and `>`).
fn picked_from_history(
    sampler: &mut SamplerUse,
    picked: &mut Option<std::path::PathBuf>,
    step: i32,
) {
    let Some(folder) = sampler.source.path().parent().map(ToOwned::to_owned) else {
        return;
    };
    let Ok(entries) = std::fs::read_dir(&folder) else {
        return;
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                matches!(
                    e.to_ascii_lowercase().as_str(),
                    "wav" | "aif" | "aiff" | "flac" | "ogg" | "mp3" | "caf" | "m4a"
                )
            })
        })
        .collect();
    files.sort();
    if files.len() < 2 {
        return;
    }
    let here = sampler.source.path();
    let at = files.iter().position(|p| p == here).unwrap_or(0) as i32;
    let next = (at + step).rem_euclid(files.len() as i32) as usize;
    *picked = files.get(next).cloned();
}

/// The waveform: the sample's peaks, the start and end markers (blue), the fades (grey), the
/// loop (yellow), the slices in Slice mode, and the playhead once the sample plays.
fn waveform(ui: &mut Ui, sampler: &mut SamplerUse, s: &mut UiState, play: &mut bool) {
    let height = 194.0;
    let (rect, _) = ui.allocate_exact_size(
        vec2(ui.available_width().max(300.0), height),
        Sense::hover(),
    );
    let g = ui.painter_at(rect);
    g.rect_filled(rect, CornerRadius::same(4), theme::active_tokens().canvas_bg);
    g.rect_stroke(
        rect,
        CornerRadius::same(4),
        theme::BORDER_STROKE,
        StrokeKind::Inside,
    );
    // A row of markers over the top of the wave, the time ruler under it.
    let wave = Rect::from_min_max(
        pos2(rect.left() + 1.0, rect.top() + 14.0),
        pos2(rect.right() - 1.0, rect.bottom() - 14.0),
    );
    let preview = crate::sampler_load::preview(sampler.source.path());
    let (frames, sample_rate) = preview
        .as_ref()
        .map_or((0usize, 48_000u32), |p| (p.frames, p.sample_rate));
    // The slices are found before the view is borrowed (the finding only needs the mode).
    let cuts = if sampler.view.mode == SamplerMode::Slice {
        slices(sampler, s)
    } else {
        Vec::new()
    };
    let view = &mut sampler.view;

    // The peaks, one bar per two pixels, tall with Zoom.
    let mid = wave.center().y;
    let tall = 0.5 + 0.46 * view.zoom;
    g.hline(wave.x_range(), mid, Stroke::new(1.0, theme::active_tokens().grid_line));
    if let Some(preview) = &preview {
        let bars = (wave.width() as usize / 2).clamp(16, 1024);
        let count = preview.peaks.len().max(1);
        for i in 0..bars {
            let from = i * count / bars;
            let to = ((i + 1) * count / bars).max(from + 1).min(count);
            let peak = preview.peaks[from..to]
                .iter()
                .fold(0.0f32, |m, p| m.max(*p));
            let x = egui::lerp(wave.x_range(), i as f32 / bars as f32);
            let half = peak * wave.height() * tall * 0.5;
            g.line_segment(
                [pos2(x, mid - half), pos2(x, mid + half)],
                Stroke::new(1.0, theme::ACCENT_CYAN),
            );
        }
    }
    let at_x = |f: f32| egui::lerp(wave.x_range(), f.clamp(0.0, 1.0));
    let to_frac = |p: egui::Pos2| ((p.x - wave.left()) / wave.width().max(1.0)).clamp(0.0, 1.0);

    // The loop's shaded span and the slice markers.
    let looped = !matches!(view.mode, SamplerMode::OneShot | SamplerMode::Recorder);
    if looped {
        let loop_rect = Rect::from_min_max(
            pos2(at_x(view.loop_start), wave.top()),
            pos2(at_x(view.loop_end), wave.bottom()),
        );
        g.rect_filled(
            loop_rect,
            CornerRadius::ZERO,
            theme::ACCENT_AMBER.gamma_multiply(0.07),
        );
    }
    if view.mode == SamplerMode::Slice {
        for (i, cut) in cuts.iter().enumerate() {
            let x = at_x(*cut as f32 / frames.max(1) as f32);
            g.vline(x, wave.y_range(), Stroke::new(1.0, theme::ACCENT_VIOLET));
            g.text(
                pos2(x + 3.0, wave.top() + 1.0),
                Align2::LEFT_TOP,
                format!("{}", i + 1),
                FontId::monospace(7.5),
                theme::ACCENT_VIOLET,
            );
        }
    }

    // The markers: the start and end (accent), and the loop's (yellow).
    let blue = theme::accent();
    let amber = theme::ACCENT_AMBER;
    for (i, (mut f, color)) in [(view.start, blue), (view.end, blue)]
        .into_iter()
        .enumerate()
    {
        let x = at_x(f);
        let handle = Rect::from_center_size(pos2(x, wave.top() + 5.0), vec2(9.0, 12.0));
        let resp = ui.interact(
            handle.expand(3.0),
            ui.scope_id().with(("sampler_marker", i)),
            Sense::click_and_drag(),
        );
        if resp.dragged() {
            if let Some(p) = resp.interact_pointer_pos() {
                f = to_frac(p);
                if i == 0 {
                    view.start = f.min(view.end - 0.005).max(0.0);
                } else {
                    view.end = f.max(view.start + 0.005).min(1.0);
                }
            }
        }
        paint_marker(
            &g,
            at_x(f),
            wave,
            handle,
            color,
            if i == 0 { "S" } else { "E" },
            i == 0,
        );
    }
    if looped {
        for (i, mut f) in [view.loop_start, view.loop_end].into_iter().enumerate() {
            let x = at_x(f);
            let handle = Rect::from_center_size(pos2(x, wave.bottom() - 5.0), vec2(9.0, 12.0));
            let resp = ui.interact(
                handle.expand(3.0),
                ui.scope_id().with(("sampler_loop", i)),
                Sense::click_and_drag(),
            );
            if resp.dragged() {
                if let Some(p) = resp.interact_pointer_pos() {
                    f = to_frac(p);
                    if i == 0 {
                        view.loop_start = f.min(view.loop_end - 0.005).max(0.0);
                    } else {
                        view.loop_end = f.max(view.loop_start + 0.005).min(1.0);
                    }
                }
            }
            paint_marker(
                &g,
                at_x(f),
                wave,
                handle,
                amber,
                if i == 0 { "L" } else { "L" },
                i == 0,
            );
        }
    }

    // The playhead follows the note's start toward the end while it sounds.
    if crate::website_shots::is_scene(ui.ctx(), "sampler") || playhead_moving(ui) {
        let phase = (ui.input(|i| i.time) * 0.5).fract() as f32;
        let x = at_x(view.start + (view.end - view.start) * phase);
        g.vline(x, wave.y_range(), Stroke::new(1.5, theme::TEXT));
    }

    // The sample's name in the corner, and the time ruler under the wave.
    let name = sampler.source.name();
    if !name.is_empty() {
        g.text(
            pos2(rect.left() + 6.0, rect.top() + 7.0),
            Align2::LEFT_CENTER,
            &name,
            FontId::proportional(9.0),
            theme::TEXT_MUTED,
        );
    }
    let seconds = frames as f32 / sample_rate as f32;
    for i in 0..=4 {
        let x = egui::lerp(wave.x_range(), i as f32 / 4.0);
        g.text(
            pos2(x, rect.bottom() - 2.0),
            match i {
                0 => Align2::LEFT_BOTTOM,
                4 => Align2::RIGHT_BOTTOM,
                _ => Align2::CENTER_BOTTOM,
            },
            format!("{:.2}", seconds * i as f32 / 4.0),
            FontId::monospace(7.5),
            theme::TEXT_MUTED,
        );
    }

    // Clicking the wave plays the sample; double-clicking resets the markers.
    let click = ui.interact(wave, ui.scope_id().with("sampler_wave"), Sense::click());
    if click.double_clicked() {
        view.start = 0.0;
        view.end = 1.0;
        view.fade_in = 0.0;
        view.fade_out = 0.0;
    } else if click.clicked() {
        *play = true;
    }
    if click.hovered() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
}

/// Whether a note is being heard (the window draws its playhead then).
fn playhead_moving(ui: &Ui) -> bool {
    ui.ctx()
        .data(|d| d.get_temp::<bool>(egui::Id::unique("sampler_playhead")))
        .unwrap_or(false)
}

/// One marker: its line through the wave, its handle, and its letter.
fn paint_marker(
    g: &egui::Painter,
    x: f32,
    wave: Rect,
    handle: Rect,
    color: Color32,
    letter: &str,
    left: bool,
) {
    g.vline(x, wave.y_range(), Stroke::new(1.4, color));
    g.rect_filled(handle, CornerRadius::same(2), color);
    g.text(
        pos2(x + if left { 5.0 } else { -5.0 }, wave.bottom() - 1.0),
        if left {
            Align2::LEFT_BOTTOM
        } else {
            Align2::RIGHT_BOTTOM
        },
        letter,
        FontId::monospace(8.0),
        color,
    );
}

/// The slice starts for the Slice page: found once per file and kept in the window's state.
fn slices(sampler: &SamplerUse, s: &mut UiState) -> Vec<usize> {
    let path = sampler.source.path().to_path_buf();
    if s.sampler_state.slices_of.as_ref() != Some(&path)
        || s.sampler_state.detected_slices.is_empty()
    {
        let mut found = crate::sampler_load::preview(&path)
            .map(|preview| {
                let mono: Vec<f32> = preview
                    .sample
                    .frames
                    .iter()
                    .map(|[l, r]| 0.5 * (l + r))
                    .collect();
                detect_transients(&mono, preview.sample_rate, sampler.view.sensitivity)
            })
            .unwrap_or_default();
        if found.is_empty() {
            found.push(0);
        }
        s.sampler_state.detected_slices = found;
        s.sampler_state.slices_of = Some(path);
    }
    s.sampler_state.detected_slices.clone()
}

/// The `Main` and `Detail` sub-views: Main is the wave's markers, Detail the envelope, loop and
/// tuning of the selected zone.
fn sub_view(ui: &mut Ui, sampler: &mut SamplerUse, s: &mut UiState) {
    ui.horizontal(|ui| {
        for (detail, label) in [(false, "Main"), (true, "Detail")] {
            let active = sampler.view.detail == detail;
            if ui
                .add(
                    egui::Button::selectable(active, egui::RichText::new(tr(label)).size(9.5))
                        .min_size(vec2(56.0, 18.0)),
                )
                .clicked()
            {
                sampler.view.detail = detail;
            }
        }
        ui.add_space(8.0);
        if sampler.view.detail && sampler.view.mode == SamplerMode::Slice {
            ui.label(
                egui::RichText::new(trf("{} Slices", &[&s.sampler_state.detected_slices.len()]))
                    .size(9.5)
                    .color(theme::TEXT_MUTED),
            );
        } else if sampler.view.detail {
            ui.label(
                egui::RichText::new(trf("Zone {}", &[&(s.sampler_state.selected_zone + 1)]))
                    .size(9.5)
                    .color(theme::TEXT_MUTED),
            );
            for (arrow, label) in [(-1i32, "‹"), (1, "›")] {
                if ui.small_button(label).clicked() {
                    let next = s.sampler_state.selected_zone as i32 + arrow;
                    s.sampler_state.selected_zone = next.clamp(0, 7) as usize;
                }
            }
        }
    });
    ui.add_space(3.0);
    if sampler.view.detail {
        detail_controls(ui, sampler, s);
    } else {
        main_controls(ui, sampler);
    }
}

/// Main: the start, end, fades and the loop, each as a slider with a readout.
fn main_controls(ui: &mut Ui, sampler: &mut SamplerUse) {
    let view = &mut sampler.view;
    ui.horizontal_wrapped(|ui| {
        percent(ui, "Start", &mut view.start);
        percent(ui, "End", &mut view.end);
        percent(ui, "Fade In", &mut view.fade_in);
        percent(ui, "Fade Out", &mut view.fade_out);
    });
    ui.add_space(2.0);
    let looped = !matches!(view.mode, SamplerMode::OneShot | SamplerMode::Recorder);
    ui.add_enabled_ui(looped, |ui| {
        ui.horizontal_wrapped(|ui| {
            percent(ui, "Loop Start", &mut view.loop_start);
            percent(ui, "Loop End", &mut view.loop_end);
        });
    });
}

/// One 0–100 % slider with its name and readout.
fn percent(ui: &mut Ui, label: &'static str, value: &mut f32) {
    ui.label(
        egui::RichText::new(tr(label))
            .size(9.0)
            .color(theme::TEXT_MUTED),
    );
    ui.add(
        egui::Slider::new(value, 0.0..=1.0)
            .show_value(false)
            .trailing_fill(true),
    );
    ui.label(
        egui::RichText::new(format!("{:.0} %", *value * 100.0))
            .size(9.0)
            .monospace()
            .color(theme::TEXT),
    );
    ui.add_space(6.0);
}

/// Detail: the loop mode and the envelope dials, or in Slice mode the transient sensitivity,
/// the first slice's key and the button that finds the slices.
fn detail_controls(ui: &mut Ui, sampler: &mut SamplerUse, s: &mut UiState) {
    use prowave_engine::sampler::dial;
    if sampler.view.mode == SamplerMode::Slice {
        slice_detail(ui, sampler, s);
        return;
    }
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(tr("Loop"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        let selected = LOOP_MODES
            .iter()
            .find(|(_, mode)| *mode == sampler.view.loop_mode)
            .map_or("No Loop", |(name, _)| *name);
        egui::ComboBox::from_id_salt("sampler_loop_mode")
            .width(110.0)
            .selected_text(tr(selected))
            .show_ui(ui, |ui| {
                for (name, mode) in LOOP_MODES {
                    ui.selectable_value(&mut sampler.view.loop_mode, mode, tr(name));
                }
            });
        ui.add_space(12.0);
        dial_slider(
            ui,
            "Level",
            &mut sampler.params[dial::LEVEL],
            -48.0,
            24.0,
            "dB",
        );
    });
    ui.add_space(2.0);
    ui.horizontal_wrapped(|ui| {
        dial_slider(
            ui,
            "Attack",
            &mut sampler.params[dial::ATTACK],
            0.0,
            4000.0,
            "ms",
        );
        dial_slider(
            ui,
            "Release",
            &mut sampler.params[dial::RELEASE],
            0.0,
            4000.0,
            "ms",
        );
        dial_slider(
            ui,
            "Tune",
            &mut sampler.view.tune_cents,
            -1200.0,
            1200.0,
            "¢",
        );
    });
    sampler.params = prowave_engine::sampler::clamp(sampler.params);
    let _ = s;
}

/// One dial as a slider with the reference's name and unit.
fn dial_slider(ui: &mut Ui, label: &'static str, value: &mut f32, min: f32, max: f32, unit: &str) {
    ui.label(
        egui::RichText::new(tr(label))
            .size(9.0)
            .color(theme::TEXT_MUTED),
    );
    ui.add(
        egui::Slider::new(value, min..=max)
            .show_value(true)
            .suffix(format!(" {unit}")),
    );
    ui.add_space(8.0);
}

/// The Slice page: the sensitivity that finds the slices, the key the first one plays, and
/// the slices' keys as buttons.
fn slice_detail(ui: &mut Ui, sampler: &mut SamplerUse, s: &mut UiState) {
    ui.horizontal_wrapped(|ui| {
        ui.label(
            egui::RichText::new(tr("Sensitivity"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        if ui
            .add(
                egui::Slider::new(&mut sampler.view.sensitivity, 0.05..=1.0)
                    .show_value(false)
                    .trailing_fill(true),
            )
            .changed()
        {
            // The next draw finds the slices again with the new sensitivity.
            s.sampler_state.slices_of = None;
        }
        ui.add_space(10.0);
        ui.label(
            egui::RichText::new(tr("Root Key"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        let mut key = i32::from(sampler.view.slice_key);
        if ui
            .add(egui::DragValue::new(&mut key).range(0..=127).speed(0.25))
            .changed()
        {
            sampler.view.slice_key = key.clamp(0, 127) as u8;
        }
        ui.label(
            egui::RichText::new(crate::step_editor::note_name(sampler.view.slice_key))
                .size(10.0)
                .color(theme::ACCENT_AMBER),
        );
    });
    let count = s.sampler_state.detected_slices.len().clamp(1, 16);
    ui.horizontal_wrapped(|ui| {
        for i in 0..count {
            let key = sampler.view.slice_key.saturating_add(i as u8).min(127);
            if ui
                .small_button(crate::step_editor::note_name(key))
                .clicked()
            {
                s.audition.push(crate::piano_roll::Audition::On {
                    pitch: key,
                    vel: 100,
                    track: 0,
                });
            }
        }
    });
}

/// The strip under the wave: the root key, cents, playback direction, Follow Tempo and Speed.
fn bottom_strip(ui: &mut Ui, sampler: &mut SamplerUse, tempo: f32) {
    egui::Frame::NONE
        .fill(theme::active_tokens().menu_bar_bg)
        .inner_margin(egui::Margin::symmetric(8, 6))
        .corner_radius(CornerRadius::same(4))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.label(
                    egui::RichText::new(tr("Root Key"))
                        .size(9.0)
                        .color(theme::TEXT_MUTED),
                );
                let name = crate::step_editor::note_name(sampler.view.root_key);
                egui::ComboBox::from_id_salt("sampler_root_key")
                    .width(58.0)
                    .selected_text(name)
                    .show_ui(ui, |ui| {
                        for key in (21u8..=108).step_by(1) {
                            ui.selectable_value(
                                &mut sampler.view.root_key,
                                key,
                                crate::step_editor::note_name(key),
                            );
                        }
                    });
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(tr("Cents"))
                        .size(9.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add(
                    egui::DragValue::new(&mut sampler.view.tune_cents)
                        .range(-1200.0..=1200.0)
                        .suffix(" ¢")
                        .speed(1.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(tr("Playback"))
                        .size(9.0)
                        .color(theme::TEXT_MUTED),
                );
                for (reverse, label) in [(false, "Forward"), (true, "Reverse")] {
                    let on = sampler.view.reverse == reverse;
                    if ui
                        .selectable_label(on, egui::RichText::new(tr(label)).size(9.0))
                        .clicked()
                    {
                        sampler.view.reverse = reverse;
                    }
                }
                ui.add_space(10.0);
                ui.checkbox(
                    &mut sampler.view.follow_tempo,
                    egui::RichText::new(tr("Follow Tempo")).size(9.0),
                );
                ui.add_space(10.0);
                ui.label(
                    egui::RichText::new(tr("Speed"))
                        .size(9.0)
                        .color(theme::TEXT_MUTED),
                );
                ui.add(
                    egui::DragValue::new(&mut sampler.view.speed)
                        .range(0.25..=4.0)
                        .speed(0.01)
                        .suffix("x"),
                );
                if sampler.view.follow_tempo {
                    // The project tempo the loop is retuned to (the loop being one bar).
                    ui.label(
                        egui::RichText::new(format!("{tempo:.1} BPM"))
                            .size(9.0)
                            .monospace()
                            .color(theme::ACCENT_AMBER),
                    );
                }
            });
        });
}

// ---------------------------------------------------------------------------------------------
// The website-shots fixture: a sample staged for the site's Sampler picture.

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
            g.rect_filled(rect, CornerRadius::same(4), theme::active_tokens().canvas_bg);
            let loop_range = Rect::from_min_max(
                pos2(x_of(capture.zone.loop_start), rect.top() + 14.0),
                pos2(x_of(capture.zone.loop_end), rect.bottom()),
            );
            g.rect_filled(
                loop_range,
                CornerRadius::ZERO,
                theme::ACCENT_AMBER.gamma_multiply(0.065),
            );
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
                g.rect_filled(handle, CornerRadius::same(2), theme::ACCENT_AMBER);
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
                let fill = zone.map_or(theme::active_tokens().well_bg, |i| {
                    colors[i % colors.len()].gamma_multiply(0.28)
                });
                g.rect_filled(rect, CornerRadius::same(3), fill);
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
