//! The Drum Machine window: a kit header bar, sixteen pads on the keys 36 to 51 in a 4 x 4 grid
//! (each with its drum icon, its name, its General MIDI note and role, and audition, mute and
//! solo switches), and the detail pane under the pads: the pad's Quick Sampler pages, or its pad
//! controls (input and output MIDI note, choke group, send, pan and level).
//!
//! The kit lives in the track (`Track::drums`); the window edits it, and `engine_sync.rs` moves
//! the changes into the engine while it plays.

use crate::drum_kit::DrumsUse;
use crate::i18n::{tr, trf};
use crate::model::Project;
use crate::piano_roll::Audition;
use crate::theme;
use crate::UiState;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, Sense, Stroke,
    StrokeKind, Ui,
};
use prowave_engine::drum_machine::{key_of, PadKind, MAX_CHOKE, PADS};
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, TryRecvError};

const PAD_W: f32 = 122.0;
const PAD_H: f32 = 64.0;
/// The accent of the selected pad and of the kit bar's page dots.
const SELECT: Color32 = theme::ACCENT_AMBER;

/// How many detail pages the plug-in pane has: Q-Sampler Main, Q-Sampler Detail, Pad Controls.
const PAGES: usize = 3;

/// The names the grid shows for the starting kit, pad 0 to 15. A sample pad shows its file.
const PAD_NAMES: [&str; PADS] = [
    "Kick Sub",
    "Snare 2",
    "Snare 3",
    "Perc FX 1",
    "Hi-Hat 2",
    "Hi-Hat Open",
    "Ride",
    "Tom High",
    "Tom Low",
    "Tom Mid",
    "Crash",
    "Hi-Hat 1",
    "Kick",
    "Snare 1",
    "Rim",
    "Clap",
];

/// The General MIDI note and role under each pad's name.
const PAD_ROLES: [&str; PADS] = [
    "C1 · Kick 1",
    "E1 · Snare 2",
    "D1 · Snare 1",
    "G#1 · Percussion",
    "F#1 · Pedal Hi-Hat",
    "A#1 · Open Hi-Hat",
    "D2 · Ride 1",
    "C#2 · High Tom 2",
    "F1 · Low Tom 1",
    "G1 · Low Tom 2",
    "C2 · Crash 1",
    "F#1 · Pedal Hi-Hat",
    "C1 · Kick 2",
    "D1 · Snare 1",
    "C#1 · Side Stick",
    "D#1 · Clap",
];

/// Picks an audio file for a sample pad. There is no desktop session under test, so a test never
/// opens the picker (it would block on the portal).
fn pick_sample_file() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    rfd::FileDialog::new()
        .add_filter(
            "Audio",
            &["wav", "aif", "aiff", "flac", "ogg", "mp3", "caf", "m4a"],
        )
        .pick_file()
}

/// Picks a folder to load a kit from (not under test: see [`pick_sample_file`]).
fn pick_kit_folder() -> Option<PathBuf> {
    if cfg!(test) {
        return None;
    }
    rfd::FileDialog::new().pick_folder()
}

/// Every text the window shows that the source scan cannot see (the grid's pad names and the
/// Quick Sampler's mode buttons and snap values are picked from arrays). The roles under each
/// name stay in their General MIDI wording.
pub(crate) fn text_keys() -> impl Iterator<Item = &'static str> {
    PAD_NAMES
        .into_iter()
        .chain([
            "Classic",
            "One Shot",
            "Slice",
            "Recorder",
            "Snap",
            "Zero-X",
            "Beat",
            "Grid",
            "Off",
            "Zoom",
            "Pad Controls",
            "Q-Sampler Main",
            "Q-Sampler Detail",
        ])
        .chain(PadKind::ALL.into_iter().map(|k| k.name()))
}

/// The name of MIDI key `key` (60 is C3, as in Logic).
fn key_name(key: u8) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    format!(
        "{}{}",
        NAMES[usize::from(key % 12)],
        i32::from(key / 12) - 2
    )
}

/// The name the grid shows for a pad: its sample file for a sample pad, else its kit name.
fn pad_title(kit: &DrumsUse, pad: usize) -> String {
    if kit.pads[pad].settings.kind == PadKind::Sample {
        return kit.pad_label(pad);
    }
    tr(PAD_NAMES[pad.min(PADS - 1)]).to_string()
}

pub(crate) struct FolderLoad {
    track: usize,
    song_rev: u64,
    original: DrumsUse,
    path: PathBuf,
    result: Receiver<Result<DrumsUse, String>>,
}

fn start_folder_load(
    ctx: &egui::Context,
    p: &Project,
    s: &mut UiState,
    track: usize,
    path: PathBuf,
    kit: DrumsUse,
) {
    let (tx, result) = mpsc::channel();
    let worker_path = path.clone();
    let original = kit.clone();
    let repaint = ctx.clone();
    match std::thread::Builder::new()
        .name("douri-drum-folder".into())
        .spawn(move || {
            let _ = tx.send(crate::drum_folder::load(&worker_path, kit));
            repaint.request_repaint();
        }) {
        Ok(_) => {
            s.drum_folder = Some(FolderLoad {
                track,
                song_rev: p.song_rev,
                original,
                path,
                result,
            });
        }
        Err(e) => s.status = Some(trf("Cannot read {}: {}", &[&path.display(), &e])),
    }
}

fn poll_folder_load(ctx: &egui::Context, p: &mut Project, s: &mut UiState) {
    let Some(load) = s.drum_folder.take() else {
        return;
    };
    let result = match load.result.try_recv() {
        Ok(result) => result,
        Err(TryRecvError::Empty) => {
            s.drum_folder = Some(load);
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            return;
        }
        Err(TryRecvError::Disconnected) => Err("drum kit worker stopped".into()),
    };
    match result {
        Ok(kit) => {
            // Track indices can change while the worker is reading the folder.
            let target = p.tracks.get_mut(load.track).filter(|t| {
                p.song_rev == load.song_rev && t.drums.as_ref() == Some(&load.original)
            });
            if let Some(t) = target {
                t.drums = Some(kit);
                p.song_rev += 1;
                s.drum_error = None;
            } else {
                s.status = Some(trf(
                    "Cannot read {}: {}",
                    &[
                        &load.path.display(),
                        &"drum machine changed during the load",
                    ],
                ));
            }
        }
        Err(e) => s.status = Some(trf("Cannot read {}: {}", &[&load.path.display(), &e])),
    }
}

/// The window, while `UiState::show_drum_machine` names a track that has a Drum Machine.
pub fn show(ctx: &egui::Context, p: &mut Project, s: &mut UiState) {
    poll_folder_load(ctx, p, s);
    let Some(ti) = s.show_drum_machine else {
        return;
    };
    let Some(kit) = p.tracks.get(ti).and_then(|t| t.drums.clone()) else {
        release(s);
        s.show_drum_machine = None;
        return;
    };
    let mut edited = kit.clone();
    let mut open = true;
    let mut picked = None;
    let title = format!("{} · {}", tr("Drum Machine"), p.tracks[ti].name);
    crate::website_shots::position(
        ctx,
        egui::Window::new(title),
        crate::website_shots::Window::DrumMachine,
    )
    .id(egui::Id::unique("drum_machine_window"))
    .open(&mut open)
    .resizable(false)
    .frame(
        egui::Frame::NONE
            .fill(theme::active_tokens().chrome_bg)
            .stroke(theme::BORDER_STROKE)
            .corner_radius(CornerRadius::same(8)),
    )
    .show(ctx, |ui| {
        kit_bar(ui, &mut edited, s);
        pads(ui, &mut edited, s, ti);
        pad_bar(ui, s);
        if s.drum_detail_open {
            ui.add_space(4.0);
            picked = detail_pane(ui, &mut edited, s);
        }
    });
    if edited != kit {
        p.tracks[ti].drums = Some(edited.clone());
    }
    if let Some(path) = picked {
        start_folder_load(ctx, p, s, ti, path, edited);
    }
    if !open {
        release(s);
        s.show_drum_machine = None;
    }
}

/// Lets go of the pad being held, if any (its note off).
fn release(s: &mut UiState) {
    if let Some(pad) = s.drum_held.take() {
        s.audition.push(Audition::Off { pitch: key_of(pad) });
    }
}

/// The kit bar above the grid: the kit's name and icon, and the Kit Controls button.
fn kit_bar(ui: &mut Ui, kit: &mut DrumsUse, s: &mut UiState) {
    egui::Frame::NONE
        .fill(theme::active_tokens().menu_bar_bg)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (icon, _) = ui.allocate_exact_size(vec2(20.0, 20.0), Sense::hover());
                drum_icon(&ui.painter_at(icon), icon.shrink(1.0), SELECT);
                ui.vertical(|ui| {
                    ui.label(
                        egui::RichText::new(tr("Drum Kit"))
                            .size(12.0)
                            .color(theme::TEXT),
                    );
                    ui.label(
                        egui::RichText::new(tr("Kit Controls"))
                            .size(9.0)
                            .color(theme::TEXT_MUTED),
                    );
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(tr("Kit Controls"))
                                .fill(theme::active_tokens().well_bg)
                                .stroke(theme::BORDER_STROKE),
                        )
                        .clicked()
                    {
                        s.drum_detail_open = true;
                        s.drum_page = PAGES - 1;
                    }
                    if ui
                        .add(
                            egui::Button::new(tr("Reset Kit"))
                                .fill(theme::active_tokens().well_bg)
                                .stroke(theme::BORDER_STROKE),
                        )
                        .clicked()
                    {
                        *kit = DrumsUse::new();
                    }
                });
            });
        });
}

/// The 4 x 4 grid of pads, pad 1 at the top left as in the reference. Pressing a pad selects it
/// and plays it; letting go ends its note. The small switches under a pad mute or solo it.
fn pads(ui: &mut Ui, kit: &mut DrumsUse, s: &mut UiState, ti: usize) {
    let dt = ui.input(|i| i.unstable_dt).clamp(0.001, 0.05);
    let meter_id = egui::Id::unique("drum_pad_hit_levels");
    let mut levels: [f32; PADS] = ui
        .ctx()
        .data(|d| d.get_temp(meter_id).unwrap_or([0.0; PADS]));
    let decay = (dt * 4.5).min(1.0);
    let mut any_active = false;
    for lv in &mut levels {
        *lv = (*lv - decay).max(0.0);
        if *lv > 0.005 {
            any_active = true;
        }
    }

    egui::Frame::NONE
        .inner_margin(egui::Margin::symmetric(10, 8))
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
            for row in 0..4 {
                ui.horizontal(|ui| {
                    for col in 0..4 {
                        let pad = row * 4 + col;
                        let (rect, resp) =
                            ui.allocate_exact_size(vec2(PAD_W, PAD_H), Sense::click_and_drag());
                        let down = resp.is_pointer_button_down_on();
                        if down && s.drum_held != Some(pad) {
                            release(s);
                            s.drum_pad = pad;
                            s.drum_held = Some(pad);
                            let vel = resp
                                .interact_pointer_pos()
                                .map(|p| {
                                    let norm =
                                        (1.0 - (p.y - rect.top()) / rect.height()).clamp(0.25, 1.0);
                                    (norm * 127.0).round() as u8
                                })
                                .unwrap_or(110);
                            levels[pad] = f32::from(vel) / 127.0;
                            any_active = true;
                            let note = kit.pads[pad].settings.input_note;
                            s.audition.push(Audition::On {
                                pitch: if note == 0 { key_of(pad) } else { note },
                                vel,
                                track: ti as u16,
                            });
                        }
                        if down {
                            levels[pad] = levels[pad].max(0.65);
                            any_active = true;
                        }
                        let selected = s.drum_pad == pad;
                        draw_pad(ui, rect, pad, kit, selected, down, levels[pad]);
                    }
                });
            }
        });
    ui.ctx().data_mut(|d| d.insert_temp(meter_id, levels));
    if any_active {
        crate::redraw::next_frame(ui.ctx());
    }
    // Letting go anywhere ends the note.
    if s.drum_held.is_some() && !ui.input(|i| i.pointer.primary_down()) {
        release(s);
    }
}

/// One pad: icon, name, General MIDI note and role, mute and solo switches, its choke group.
/// Clicking a switch changes the pad's settings.
#[allow(clippy::too_many_arguments)]
fn draw_pad(
    ui: &Ui,
    rect: Rect,
    pad: usize,
    kit: &mut DrumsUse,
    selected: bool,
    down: bool,
    level: f32,
) {
    let g = ui.painter_at(rect);
    let title = pad_title(kit, pad);
    let rows = PAD_ROLES[pad.min(PADS - 1)];
    let pad_use = &mut kit.pads[pad];
    let silent = pad_use.settings.mute;
    g.rect_filled(
        rect,
        6.0,
        if down {
            theme::active_tokens().card_hover
        } else {
            theme::active_tokens().well_bg
        },
    );
    if level > 0.005 && !silent {
        crate::widgets::daw_pad_meter_glow(&g, rect, level, down, theme::ACCENT_AMBER);
    }
    g.rect_stroke(
        rect,
        6.0,
        if selected {
            Stroke::new(2.0, SELECT)
        } else if pad_use.settings.solo {
            Stroke::new(1.5, theme::ACCENT_AMBER)
        } else {
            theme::BORDER_STROKE
        },
        StrokeKind::Inside,
    );
    // The icon on the left, in the pad's own colour.
    let icon = Rect::from_center_size(rect.left_top() + vec2(17.0, 19.0), vec2(18.0, 18.0));
    drum_icon(
        &g,
        icon,
        if silent {
            theme::TEXT_MUTED
        } else {
            theme::ACCENT_AMBER
        },
    );
    let text_left = icon.right() + 6.0;
    g.text(
        pos2(text_left, rect.top() + 14.0),
        Align2::LEFT_CENTER,
        title,
        FontId::proportional(11.5),
        if silent {
            theme::TEXT_MUTED
        } else {
            theme::TEXT
        },
    );
    // The note and role, elided at the pad's edge rather than cut off mid-letter.
    let role_room = (rect.right() - 7.0 - text_left).max(10.0);
    let mut job = egui::text::LayoutJob::single_section(
        rows.to_string(),
        egui::TextFormat {
            font_id: FontId::monospace(8.5),
            color: theme::TEXT_MUTED,
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(role_room);
    let galley = g.layout_job(job);
    let role_y = rect.top() + 29.0 - galley.size().y * 0.5;
    g.galley(pos2(text_left, role_y), galley, theme::TEXT_MUTED);
    // The switches along the bottom: mute and solo.
    let mut switch = |label: &str, x: f32, on: bool, hot: Color32| -> bool {
        let r = Rect::from_min_size(
            pos2(rect.left() + x, rect.bottom() - 19.0),
            vec2(20.0, 13.0),
        );
        let resp = ui.interact(
            r,
            egui::Id::unique((rect.min.x.to_bits(), rect.min.y.to_bits(), label)),
            Sense::click(),
        );
        g.rect_filled(
            r,
            CornerRadius::same(2),
            if on {
                hot.gamma_multiply(0.7)
            } else {
                theme::active_tokens().canvas_bg
            },
        );
        g.rect_stroke(
            r,
            CornerRadius::same(2),
            theme::BORDER_STROKE,
            StrokeKind::Inside,
        );
        g.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            FontId::proportional(8.5),
            if on { theme::TEXT } else { theme::TEXT_MUTED },
        );
        resp.clicked()
    };
    if switch("M", 7.0, pad_use.settings.mute, theme::ACCENT_CRIMSON) {
        pad_use.settings.mute = !pad_use.settings.mute;
    }
    if switch("S", 30.0, pad_use.settings.solo, theme::ACCENT_AMBER) {
        pad_use.settings.solo = !pad_use.settings.solo;
    }
    let choke = pad_use.settings.choke;
    if choke > 0 {
        g.text(
            pos2(rect.right() - 7.0, rect.top() + 14.0),
            Align2::RIGHT_CENTER,
            format!("C{choke}"),
            FontId::monospace(8.5),
            theme::ACCENT_AMBER,
        );
    }
}

/// The icon of a drum, drawn from its shape.
fn drum_icon(g: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let r = rect.width() * 0.5;
    g.circle_filled(c, r * 0.92, color.gamma_multiply(0.22));
    g.circle_stroke(c, r * 0.92, Stroke::new(1.0, color));
    g.circle_filled(c, r * 0.42, color.gamma_multiply(0.8));
    g.line_segment(
        [c - vec2(r * 0.3, r * 0.62), c + vec2(r * 0.3, r * 0.62)],
        Stroke::new(1.0, color),
    );
}

/// The pad controls bar: page dots, the page arrows and the three pane buttons.
fn pad_bar(ui: &mut Ui, s: &mut UiState) {
    egui::Frame::NONE
        .fill(theme::active_tokens().menu_bar_bg)
        .inner_margin(egui::Margin::symmetric(10, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing = vec2(3.0, 2.0);
                for page in 0..PAGES {
                    let (r, _) = ui.allocate_exact_size(vec2(9.0, 9.0), Sense::hover());
                    let filled = page == s.drum_page;
                    ui.painter().circle_filled(
                        r.center(),
                        if filled { 4.0 } else { 3.0 },
                        if filled {
                            SELECT
                        } else {
                            theme::TEXT_MUTED.gamma_multiply(0.5)
                        },
                    );
                }
                for (label, arrow) in [("‹", -1i32), ("›", 1)] {
                    if ui.add(egui::Button::new(label).frame(false)).clicked() {
                        let page = s.drum_page as i32 + arrow;
                        s.drum_page = page.clamp(0, PAGES as i32 - 1) as usize;
                    }
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let mut page_clicked = None;
                    for (page, label) in ["Pad Controls", "Q-Sampler Detail", "Q-Sampler Main"]
                        .into_iter()
                        .enumerate()
                    {
                        let page = PAGES - 1 - page;
                        let active = s.drum_page == page && s.drum_detail_open;
                        if ui
                            .add(
                                egui::Button::new(tr(label))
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
                            page_clicked = Some(page);
                        }
                    }
                    if let Some(page) = page_clicked {
                        s.drum_page = page;
                        s.drum_detail_open = true;
                    }
                    // The disclosure triangle opens or closes the pane.
                    let (r, resp) = ui.allocate_exact_size(vec2(18.0, 18.0), Sense::click());
                    let c = r.center();
                    let pts = if s.drum_detail_open {
                        vec![
                            c + vec2(-4.5, -2.5),
                            c + vec2(4.5, -2.5),
                            c + vec2(0.0, 3.5),
                        ]
                    } else {
                        vec![
                            c + vec2(-2.5, -4.5),
                            c + vec2(-2.5, 4.5),
                            c + vec2(3.5, 0.0),
                        ]
                    };
                    ui.painter().add(egui::Shape::convex_polygon(
                        pts,
                        theme::TEXT_MUTED,
                        Stroke::NONE,
                    ));
                    if resp.clicked() {
                        s.drum_detail_open = !s.drum_detail_open;
                    }
                });
            });
        });
}

/// The pane under the pads: Quick Sampler pages for the selected pad, or its pad controls.
fn detail_pane(ui: &mut Ui, kit: &mut DrumsUse, s: &mut UiState) -> Option<PathBuf> {
    egui::Frame::NONE
        .fill(theme::active_tokens().canvas_bg)
        .stroke(theme::BORDER_STROKE)
        .corner_radius(6)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(PAD_W * 4.0 + 16.0);
            match s.drum_page {
                0 => q_sampler_main(ui, kit, s),
                1 => q_sampler_detail(ui, kit, s),
                _ => pad_controls(ui, kit, s),
            }
        })
        .inner
}

/// The Quick Sampler Main page: the selected pad's sample wave, snap, zoom and playback controls.
fn q_sampler_main(ui: &mut Ui, kit: &mut DrumsUse, s: &mut UiState) -> Option<PathBuf> {
    let pad = s.drum_pad.min(PADS - 1);
    let name = pad_title(kit, pad);
    let selected = &mut kit.pads[pad];
    let mut picked = None;
    ui.horizontal(|ui| {
        for (i, label) in ["Classic", "One Shot", "Slice", "Recorder"]
            .into_iter()
            .enumerate()
        {
            let active = i == 1;
            let (r, _) = ui.allocate_exact_size(vec2(66.0, 19.0), Sense::hover());
            ui.painter().rect_filled(
                r,
                CornerRadius::same(2),
                if active {
                    theme::active_tokens().card_hover
                } else {
                    theme::active_tokens().well_bg
                },
            );
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(2),
                theme::BORDER_STROKE,
                StrokeKind::Inside,
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                tr(label).to_ascii_uppercase(),
                FontId::proportional(8.5),
                if active {
                    theme::TEXT
                } else {
                    theme::TEXT_MUTED
                },
            );
        }
        ui.add_space(6.0);
        if ui.small_button("‹").clicked() {
            s.drum_pad = (pad + PADS - 1) % PADS;
        }
        ui.label(
            egui::RichText::new(format!("{} · {}", key_name(key_of(pad)), name))
                .size(10.0)
                .color(theme::TEXT),
        );
        if ui.small_button("›").clicked() {
            s.drum_pad = (pad + 1) % PADS;
        }
    });
    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("Snap")
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        egui::ComboBox::from_id_salt("drum_snap")
            .width(88.0)
            .selected_text("Zero-X")
            .show_ui(ui, |ui| {
                for snap in ["Zero-X", "Beat", "Grid", "Off"] {
                    ui.label(tr(snap));
                }
            });
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("Zoom")
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        let mut zoom = 0.5f32;
        ui.add(
            egui::Slider::new(&mut zoom, 0.0..=1.0)
                .show_value(false)
                .trailing_fill(true),
        );
    });
    ui.add_space(4.0);
    // The wave: a sample pad draws its loaded sample, a synthesized pad its drum's shape.
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 110.0), Sense::hover());
    let g = ui.painter_at(rect);
    g.rect_filled(rect, 3.0, theme::active_tokens().chrome_bg);
    g.rect_stroke(rect, 3.0, theme::BORDER_STROKE, StrokeKind::Inside);
    let wave = Rect::from_min_max(
        pos2(rect.left() + 6.0, rect.top() + 14.0),
        pos2(rect.right() - 6.0, rect.bottom() - 6.0),
    );
    let points: Vec<egui::Pos2> = (0..96)
        .map(|i| {
            let p = i as f32 / 95.0;
            let env = match selected.settings.kind {
                PadKind::Kick | PadKind::Tom => (-p * 4.0).exp() * (1.0 + 0.4 * (p * 60.0).sin()),
                PadKind::Snare | PadKind::Clap => {
                    (-p * 9.0).exp() * (0.5 + 0.5 * (p * 170.0).sin())
                }
                PadKind::ClosedHat => (-p * 26.0).exp() * (p * 130.0).cos(),
                PadKind::OpenHat | PadKind::Cymbal => (-p * 3.0).exp() * (p * 120.0).cos(),
                _ => (-p * 11.0).exp() * (p * 90.0).cos(),
            };
            pos2(
                wave.left() + p * wave.width(),
                wave.center().y - env * wave.height() * 0.46,
            )
        })
        .collect();
    g.add(egui::Shape::line(
        points,
        Stroke::new(1.2, theme::ACCENT_CYAN),
    ));
    // The start and end markers, their letters at the bottom so the pad's name has the top.
    for (i, (x, label)) in [(wave.left(), "S"), (wave.right(), "E")]
        .into_iter()
        .enumerate()
    {
        g.line_segment(
            [pos2(x, wave.top()), pos2(x, wave.bottom())],
            Stroke::new(1.5, theme::ACCENT_AMBER),
        );
        g.text(
            pos2(x + if i == 0 { 4.0 } else { -4.0 }, wave.bottom() - 2.0),
            if i == 0 {
                Align2::LEFT_BOTTOM
            } else {
                Align2::RIGHT_BOTTOM
            },
            label,
            FontId::monospace(8.0),
            theme::ACCENT_AMBER,
        );
    }
    g.text(
        pos2(rect.left() + 8.0, rect.top() + 8.0),
        Align2::LEFT_CENTER,
        &name,
        FontId::proportional(9.0),
        theme::TEXT_MUTED,
    );
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(tr("Root Key:"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        ui.label(
            egui::RichText::new(key_name(key_of(pad)))
                .size(10.0)
                .color(theme::ACCENT_AMBER),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(tr("Playback:"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        ui.label(
            egui::RichText::new(tr("One Shot"))
                .size(10.0)
                .color(theme::TEXT),
        );
        ui.add_space(6.0);
        ui.label(
            egui::RichText::new(tr("Tune:"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        ui.add(
            egui::DragValue::new(&mut selected.settings.tune)
                .range(-12.0..=12.0)
                .suffix(" st")
                .speed(0.1),
        );
        if selected.settings.kind == PadKind::Sample && ui.button(tr("Load Sample…")).clicked() {
            if let Some(path) = pick_sample_file() {
                match crate::drum_kit::check_sample(&path) {
                    Ok(()) => {
                        selected.sample = Some(path);
                        s.drum_error = None;
                    }
                    Err(e) => s.drum_error = Some(e),
                }
            }
        }
        if let Some(path) = &selected.sample {
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui.label(egui::RichText::new(name).size(9.0).color(theme::TEXT_MUTED));
        }
    });
    picked
}

/// The Quick Sampler Detail page: the pad's drum, its shaping, and the sample of a sample pad.
fn q_sampler_detail(ui: &mut Ui, kit: &mut DrumsUse, s: &mut UiState) -> Option<PathBuf> {
    let pad = s.drum_pad.min(PADS - 1);
    let selected = &mut kit.pads[pad];
    let mut picked = None;
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(tr("Drum"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        let old = selected.settings.kind;
        egui::ComboBox::from_id_salt("drum_pad_kind")
            .width(110.0)
            .selected_text(tr(old.name()))
            .show_ui(ui, |ui| {
                for kind in PadKind::ALL {
                    if ui.selectable_label(kind == old, tr(kind.name())).clicked() && kind != old {
                        selected.settings = kind.settings();
                    }
                }
            });
        if selected.settings.kind == PadKind::Sample && ui.button(tr("Load Sample…")).clicked() {
            if let Some(path) = pick_sample_file() {
                match crate::drum_kit::check_sample(&path) {
                    Ok(()) => {
                        selected.sample = Some(path);
                        s.drum_error = None;
                    }
                    Err(e) => s.drum_error = Some(e),
                }
            }
        }
        if let Some(path) = &selected.sample {
            let missing = crate::drum_kit::error(path).is_some();
            let name = path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            ui.label(if missing {
                format!("{name} · {}", tr("missing"))
            } else {
                name
            });
        }
    });
    ui.add_space(4.0);
    let sample = selected.settings.kind == PadKind::Sample;
    let st = &mut selected.settings;
    let decay_text = format!("{:.2} x", st.decay);
    let tone_text = format!("{:.0} %", st.tone * 100.0);
    let decay_label = if sample { tr("Length") } else { tr("Decay") };
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(decay_label)
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add(egui::Slider::new(&mut st.decay, 0.2..=4.0).show_value(false));
            ui.label(
                egui::RichText::new(decay_text)
                    .size(8.5)
                    .color(theme::TEXT_MUTED),
            );
        });
        ui.vertical(|ui| {
            ui.label(
                egui::RichText::new(tr("Tone"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add(egui::Slider::new(&mut st.tone, 0.0..=1.0).show_value(false));
            ui.label(
                egui::RichText::new(tone_text)
                    .size(8.5)
                    .color(theme::TEXT_MUTED),
            );
        });
    });
    if let Some(e) = &s.drum_error {
        ui.colored_label(
            theme::ACCENT_CRIMSON,
            trf("Cannot use that sample: {}", &[e]),
        );
    }
    picked
}

/// The Pad Controls page: input and output MIDI note, choke group, send, pan and level.
fn pad_controls(ui: &mut Ui, kit: &mut DrumsUse, s: &mut UiState) -> Option<PathBuf> {
    let pad = s.drum_pad.min(PADS - 1);
    let title = pad_title(kit, pad);
    let selected = &mut kit.pads[pad];
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(format!("{} · {}", key_name(key_of(pad)), title))
                .size(11.0)
                .color(theme::TEXT),
        );
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            if selected.settings.choke > 0 {
                ui.label(
                    egui::RichText::new(format!("C{}", selected.settings.choke))
                        .size(9.0)
                        .color(theme::ACCENT_AMBER),
                );
            }
        });
    });
    ui.add_space(2.0);
    let st = &mut selected.settings;
    egui::Grid::new("drum_pad_controls")
        .num_columns(4)
        .spacing([12.0, 5.0])
        .show(ui, |ui| {
            ui.label(
                egui::RichText::new(tr("Input Note"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            let mut input = i32::from(st.input_note);
            ui.add(
                egui::DragValue::new(&mut input)
                    .range(0..=127)
                    .custom_formatter(|v, _| {
                        if v < 0.5 {
                            key_name(key_of(pad))
                        } else {
                            key_name(v as u8)
                        }
                    }),
            );
            st.input_note = input.clamp(0, 127) as u8;
            ui.label(
                egui::RichText::new(tr("Output Note"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            let mut output = i32::from(st.output_note);
            ui.add(
                egui::DragValue::new(&mut output)
                    .range(0..=127)
                    .custom_formatter(|v, _| {
                        if v < 0.5 {
                            tr("Same").to_string()
                        } else {
                            key_name(v as u8)
                        }
                    }),
            );
            st.output_note = output.clamp(0, 127) as u8;
            ui.end_row();
            ui.label(
                egui::RichText::new(tr("Tune"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            ui.add(
                egui::DragValue::new(&mut st.tune)
                    .range(-12.0..=12.0)
                    .suffix(" st")
                    .speed(0.1),
            );
            ui.label(
                egui::RichText::new(tr("Choke Group"))
                    .size(9.0)
                    .color(theme::TEXT_MUTED),
            );
            let mut choke = i32::from(st.choke);
            ui.add(
                egui::DragValue::new(&mut choke)
                    .range(0..=i32::from(MAX_CHOKE))
                    .custom_formatter(|v, _| {
                        if v < 0.5 {
                            tr("None").to_string()
                        } else {
                            format!("{v:.0}")
                        }
                    }),
            );
            st.choke = choke.clamp(0, i32::from(MAX_CHOKE)) as u8;
            ui.end_row();
        });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(tr("Send"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        let mut send = 0.0f32;
        ui.add(egui::Slider::new(&mut send, 0.0..=1.0).show_value(false));
        ui.label(
            egui::RichText::new(tr("Pan"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        ui.add(
            egui::Slider::new(&mut st.pan, -1.0..=1.0)
                .show_value(false)
                .custom_formatter(|v, _| format!("{:+.0}", v * 100.0)),
        );
        ui.label(
            egui::RichText::new(tr("Level"))
                .size(9.0)
                .color(theme::TEXT_MUTED),
        );
        ui.add(egui::Slider::new(&mut st.level_db, -24.0..=6.0).suffix(" dB"));
    });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        if ui.button(tr("Reset Pad")).clicked() {
            selected.settings = selected.settings.kind.settings();
        }
        if selected.settings.kind == PadKind::Sample && ui.button(tr("Clear Sample")).clicked() {
            selected.sample = None;
        }
        let folder = ui.add_enabled(
            s.drum_folder.is_none(),
            egui::Button::new(tr("Load Kit Folder…")),
        );
        if folder.clicked() {
            pick_kit_folder()
        } else {
            None
        }
    })
    .inner
}

/// The selected pad's name for the line above its settings.
#[allow(dead_code)]
fn kit_label(pad: &crate::drum_kit::PadUse) -> String {
    match (&pad.sample, pad.settings.kind) {
        (Some(p), PadKind::Sample) => p.file_name().map_or_else(
            || tr("Sample").to_string(),
            |n| n.to_string_lossy().into_owned(),
        ),
        (_, kind) => tr(kind.name()).to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Project, Track, TrackKind};

    fn project_with_kit() -> Project {
        let mut p = Project::empty();
        p.tracks.clear();
        let mut t = Track::new("Beats", TrackKind::Instrument);
        t.drums = Some(DrumsUse::new());
        p.tracks.push(t);
        p
    }

    #[test]
    fn folder_load_updates_the_track_from_a_worker_without_overwriting_pad_edits() {
        let folder = tempfile::tempdir().unwrap();
        prowave_engine::write_wav(&folder.path().join("Kick.wav"), &[0.2; 256], 48_000).unwrap();
        let ctx = egui::Context::default();
        let mut s = UiState::new();
        let mut p = project_with_kit();
        for edit_while_loading in [false, true] {
            p.tracks[0].drums = Some(DrumsUse::new());
            let kit = p.tracks[0].drums.clone().unwrap();
            start_folder_load(&ctx, &p, &mut s, 0, folder.path().into(), kit);
            if edit_while_loading {
                p.tracks[0].drums.as_mut().unwrap().pads[0].settings.pan = 0.25;
            }
            let started = std::time::Instant::now();
            while s.drum_folder.is_some() {
                poll_folder_load(&ctx, &mut p, &mut s);
                assert!(started.elapsed() < std::time::Duration::from_secs(5));
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            let kit = p.tracks[0].drums.as_ref().unwrap();
            if edit_while_loading {
                assert_eq!(kit.pads[0].settings.pan, 0.25);
                assert!(kit.pads[0].sample.is_none());
                assert!(s.status.is_some());
            } else {
                assert_eq!(kit.pad_name(0), "Kick.wav");
            }
        }
    }

    #[test]
    fn key_names_follow_logic() {
        assert_eq!(key_name(36), "C1");
        assert_eq!(key_name(51), "D#2");
        assert_eq!(key_name(60), "C3");
    }

    #[test]
    fn the_window_draws_every_pad_and_looking_changes_nothing() {
        let mut p = project_with_kit();
        let before = p.tracks[0].drums.clone();
        let mut s = UiState::new();
        s.show_drum_machine = Some(0);
        let mut h = crate::ui_test::Harness::new(700.0, 800.0);
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s));
        }
        assert_eq!(s.show_drum_machine, Some(0), "it stays open");
        assert_eq!(p.tracks[0].drums, before);
        assert!(s.audition.is_empty(), "nothing is played by looking");
        // A sample pad with a missing file draws too, and so does a track whose kit is gone.
        let mut sample = project_with_kit();
        if let Some(k) = sample.tracks[0].drums.as_mut() {
            k.pads[3].settings = PadKind::Sample.settings();
            k.pads[3].sample = Some("/nowhere/snare.wav".into());
        }
        s.drum_pad = 3;
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut sample, &mut s));
        }
        sample.tracks[0].drums = None;
        h.frame(vec![], |ui| show(ui.ctx(), &mut sample, &mut s));
        assert_eq!(s.show_drum_machine, None, "no kit, no window");
    }

    #[test]
    fn every_detail_page_draws() {
        let mut p = project_with_kit();
        let mut s = UiState::new();
        s.show_drum_machine = Some(0);
        let mut h = crate::ui_test::Harness::new(700.0, 800.0);
        for page in 0..PAGES {
            s.drum_page = page;
            for _ in 0..2 {
                h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s));
            }
        }
        s.drum_detail_open = false;
        h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s));
    }

    #[test]
    fn the_grid_shows_the_reference_names() {
        assert_eq!(pad_title(&DrumsUse::new(), 0), tr("Kick Sub"));
        assert_eq!(pad_title(&DrumsUse::new(), 15), tr("Clap"));
        let mut kit = DrumsUse::new();
        kit.pads[0].settings = PadKind::Sample.settings();
        kit.pads[0].sample = Some("/samples/Sub Kick.wav".into());
        assert_eq!(pad_title(&kit, 0), "Sub Kick.wav");
    }

    #[test]
    fn the_drum_machine_designer_render() {
        let mut p = project_with_kit();
        let mut s = UiState::new();
        s.show_drum_machine = Some(0);
        let out = std::env::var_os("PROWAVE_UI_PNG_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("shot_drum_machine_designer.png");
        crate::ui_test::render_png(
            760.0,
            900.0,
            1.5,
            theme::active_tokens().chrome_bg,
            |ui| show(ui.ctx(), &mut p, &mut s),
            &out,
        )
        .unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 5_000);
    }

    #[test]
    fn pressing_a_pad_selects_and_plays_it_and_letting_go_ends_the_note() {
        let mut p = project_with_kit();
        let mut s = UiState::new();
        s.show_drum_machine = Some(0);
        let mut h = crate::ui_test::Harness::new(700.0, 800.0);
        h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s));
        // Press the top-left pad (pad 0, the kick): find a point inside it by scanning the
        // window for the press that makes a note.
        let mut played = false;
        'scan: for y in (60..760).step_by(10) {
            for x in (25..600).step_by(10) {
                h.press(
                    egui::pos2(x as f32, y as f32),
                    egui::PointerButton::Primary,
                    |ui| show(ui.ctx(), &mut p, &mut s),
                );
                if s.audition
                    .iter()
                    .any(|a| matches!(a, Audition::On { pitch: 36, .. }))
                {
                    played = true;
                    break 'scan;
                }
                h.release(
                    egui::pos2(x as f32, y as f32),
                    egui::PointerButton::Primary,
                    |ui| show(ui.ctx(), &mut p, &mut s),
                );
                s.audition.clear();
                s.drum_held = None;
            }
        }
        assert!(played, "pressing the kick pad plays key 36");
        assert_eq!(s.drum_pad, 0);
        assert_eq!(s.drum_held, Some(0));
        h.release(egui::pos2(0.0, 0.0), egui::PointerButton::Primary, |ui| {
            show(ui.ctx(), &mut p, &mut s)
        });
        h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s));
        assert!(
            s.audition
                .iter()
                .any(|a| matches!(a, Audition::Off { pitch: 36 })),
            "{:?}",
            s.audition
        );
        assert_eq!(s.drum_held, None);
    }
}
