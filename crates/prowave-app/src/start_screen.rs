//! Project Chooser, shown by File > New from Template… and on startup:
//! start an empty project, reopen a recent one or start from a template, as in Logic.
//! Choosing queues a File command (`UiState::file_cmd`), so unsaved changes are asked about.

use crate::file_commands::FileCmd;
use crate::i18n::tr;
use crate::model::{Project, Track, TrackKind};
use crate::track_icons::{draw_icon, IconKind};
use crate::UiState;
use egui::{pos2, vec2, Align2, Color32, FontId, Key, Rect, Sense, Stroke, StrokeKind};
use std::path::PathBuf;

pub use crate::template::Template;

/// Sidebar sections of the chooser.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Section {
    NewProject,
    Recent,
    DemoProjects,
    MyTemplates,
}

impl Section {
    pub const ALL: [Section; 4] = [
        Section::NewProject,
        Section::Recent,
        Section::DemoProjects,
        Section::MyTemplates,
    ];

    fn label(self) -> &'static str {
        match self {
            Section::NewProject => tr("New Project"),
            Section::Recent => tr("Recent"),
            Section::DemoProjects => tr("Demo Projects"),
            Section::MyTemplates => tr("My Templates"),
        }
    }
}

/// Working project configuration details chosen in the collapsible section.
#[derive(Clone, Debug, PartialEq)]
pub struct ChooserDetails {
    pub show_details: bool,
    pub use_musical_grid: bool,
    pub tempo: f64,
    pub tap_history: Vec<std::time::Instant>,
    pub key_idx: usize,
    pub is_major: bool,
    pub sig_idx: usize,
    pub sample_rate_idx: usize,
    pub frame_rate_idx: usize,
    pub surround_idx: usize,
    pub input_device: Option<String>,
    pub output_device: Option<String>,
}

impl Default for ChooserDetails {
    fn default() -> Self {
        Self {
            show_details: true,
            use_musical_grid: true,
            tempo: 120.0,
            tap_history: Vec::new(),
            key_idx: 0,
            is_major: true,
            sig_idx: 0,
            sample_rate_idx: 1, // 48 kHz
            frame_rate_idx: 1,  // 24 fps
            surround_idx: 0,    // Stereo
            input_device: None,
            output_device: None,
        }
    }
}

impl ChooserDetails {
    pub fn apply(&self, p: &mut Project) {
        p.tempo = self.tempo as f32;
        p.sig = self.time_signature();
        p.key = self.key_str();
        p.smpte_rate = self.smpte_rate();
        p.spatial_format = match self.surround_idx {
            1 => prowave_engine::eclipsa::SpatialFormat::Surround51,
            2 => prowave_engine::eclipsa::SpatialFormat::EclipsaAudio,
            _ => prowave_engine::eclipsa::SpatialFormat::Stereo,
        };
        if p.spatial_format == prowave_engine::eclipsa::SpatialFormat::EclipsaAudio {
            p.eclipsa_master.enabled = true;
            p.smpte_rate = prowave_engine::SmpteRate::Fps24;
        }
        p.song_rev += 1;
    }

    pub fn key_str(&self) -> &'static str {
        const MAJOR_KEYS: [&str; 12] = [
            "Cmaj", "C#maj", "Dmaj", "D#maj", "Emaj", "Fmaj", "F#maj", "Gmaj", "G#maj", "Amaj",
            "A#maj", "Bmaj",
        ];
        const MINOR_KEYS: [&str; 12] = [
            "Cmin", "C#min", "Dmin", "D#min", "Emin", "Fmin", "F#min", "Gmin", "G#min", "Amin",
            "A#min", "Bmin",
        ];
        if self.is_major {
            MAJOR_KEYS[self.key_idx.min(11)]
        } else {
            MINOR_KEYS[self.key_idx.min(11)]
        }
    }

    pub fn smpte_rate(&self) -> prowave_engine::SmpteRate {
        match self.frame_rate_idx {
            0 => prowave_engine::SmpteRate::Fps24,
            1 => prowave_engine::SmpteRate::Fps24,
            2 => prowave_engine::SmpteRate::Fps25,
            3 => prowave_engine::SmpteRate::Fps29_97NonDrop,
            4 => prowave_engine::SmpteRate::Fps30,
            _ => prowave_engine::SmpteRate::Fps24,
        }
    }

    pub fn time_signature(&self) -> (u8, u8) {
        match self.sig_idx {
            0 => (4, 4),
            1 => (3, 4),
            2 => (2, 4),
            3 => (6, 8),
            4 => (12, 8),
            _ => (4, 4),
        }
    }

    pub fn tap(&mut self) {
        let now = std::time::Instant::now();
        if let Some(&last) = self.tap_history.last() {
            if now.duration_since(last).as_secs_f64() > 2.5 {
                self.tap_history.clear();
            }
        }
        self.tap_history.push(now);
        if self.tap_history.len() > 6 {
            self.tap_history.remove(0);
        }
        if self.tap_history.len() >= 2 {
            let mut sum = 0.0;
            for i in 1..self.tap_history.len() {
                sum += self.tap_history[i]
                    .duration_since(self.tap_history[i - 1])
                    .as_secs_f64();
            }
            let avg = sum / (self.tap_history.len() - 1) as f64;
            if avg > 0.0 {
                let bpm = (60.0 / avg).clamp(40.0, 300.0);
                self.tempo = (bpm * 10.0).round() / 10.0;
            }
        }
    }
}

/// State of the open chooser.
#[derive(Clone, Debug, PartialEq)]
pub struct Chooser {
    pub section: Section,
    /// Highlighted tile or row in the section.
    pub selected: usize,
    /// Detailed project options.
    pub details: ChooserDetails,
}

impl Default for Chooser {
    fn default() -> Self {
        Self {
            section: Section::NewProject,
            selected: 0,
            details: ChooserDetails::default(),
        }
    }
}

impl Chooser {
    /// File > New from Template…: over the open project, which Cancel goes back to.
    pub fn templates() -> Self {
        Self {
            section: Section::NewProject,
            selected: 0,
            details: ChooserDetails::default(),
        }
    }

    /// Opens the chooser straight on the user's saved templates directory.
    pub fn my_templates() -> Self {
        Self {
            section: Section::MyTemplates,
            selected: 0,
            details: ChooserDetails::default(),
        }
    }
}

/// Dynamically calculates the Project Chooser viewport size based on monitor dimensions.
pub fn chooser_viewport_size(mon: Option<egui::Vec2>) -> egui::Vec2 {
    let m = mon.unwrap_or(egui::vec2(1600.0, 960.0));
    let w = (m.x * 0.62).clamp(780.0, 1180.0);
    let h = (m.y * 0.68).clamp(520.0, 780.0);
    egui::vec2(w, h)
}

/// What the highlighted item does when chosen.
fn choice(c: &Chooser, recent: &[PathBuf]) -> Option<Choice> {
    match c.section {
        Section::NewProject => {
            if c.selected == 0 {
                Some(Choice::Template(Template::Empty))
            } else {
                Template::FACTORY
                    .get(c.selected - 1)
                    .copied()
                    .map(Choice::Template)
            }
        }
        Section::Recent => recent.get(c.selected).cloned().map(Choice::Recent),
        Section::DemoProjects => Some(Choice::Template(Template::Electronic)),
        Section::MyTemplates => {
            let list = crate::template_store::templates_dir()
                .map(|d| crate::template_store::list_templates_in(&d))
                .unwrap_or_default();
            list.get(c.selected).map(|(_, path)| Choice::Recent(path.clone()))
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
enum Choice {
    Template(Template),
    Recent(PathBuf),
}

/// Queues the File command for `choice`.
fn choose(choice: Choice, c: &Chooser, s: &mut UiState) {
    s.chooser = None;
    match choice {
        Choice::Template(t) => {
            s.chooser_details = c.details.clone();
            s.file_cmd = Some(FileCmd::NewFrom(t));
        }
        Choice::Recent(path) => {
            s.recent_pick = Some(path);
            s.file_cmd = Some(FileCmd::OpenRecent);
        }
    }
}

const BG: Color32 = Color32::from_rgb(0x1e, 0x1e, 0x21);
const SIDEBAR: Color32 = crate::theme::CHROME_BG;
const TEXT: Color32 = Color32::from_rgb(0xea, 0xee, 0xf4);
const DIM: Color32 = Color32::from_rgb(0x9a, 0x9a, 0xa2);
const ACCENT: Color32 = Color32::from_rgb(0x38, 0x39, 0x3e);
const TILE: Color32 = crate::theme::CARD_BG;
const BORDER: Color32 = crate::theme::BORDER;

/// A tile in the New Project grid. Returns (clicked, double-clicked).
fn tile(ui: &egui::Ui, r: Rect, t: Template, selected: bool, key: usize) -> (bool, bool) {
    let resp = ui.interact(r, egui::Id::unique(("chooser_tile", key)), Sense::click());
    let g = ui.painter();
    let fill = if resp.hovered() {
        crate::theme::active_tokens().card_hover
    } else {
        crate::theme::active_tokens().well_bg
    };
    g.rect_filled(r, 6.0, fill);
    g.rect_stroke(
        r,
        6.0,
        Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected {
                Color32::from_rgba_unmultiplied(255, 255, 255, 89)
            } else {
                crate::theme::active_tokens().border
            },
        ),
        StrokeKind::Inside,
    );

    // Compact 36x36px icon container with 24px Phosphor glyph
    let icon_box = Rect::from_center_size(pos2(r.center().x, r.top() + 28.0), vec2(36.0, 36.0));
    g.rect_filled(icon_box, 6.0, crate::theme::active_tokens().panel_fill);
    g.rect_stroke(
        icon_box,
        6.0,
        Stroke::new(1.0, crate::theme::active_tokens().border),
        StrokeKind::Inside,
    );
    draw_icon(g, icon_box.shrink(6.0), t.icon());

    g.text(
        pos2(r.center().x, r.top() + 56.0),
        Align2::CENTER_CENTER,
        tr(t.name()),
        FontId::proportional(12.5),
        if selected { Color32::WHITE } else { TEXT },
    );
    let about = g.layout(
        tr(t.about()).to_string(),
        FontId::proportional(10.5),
        DIM,
        r.width() - 14.0,
    );
    let at = pos2(r.center().x - about.size().x / 2.0, r.top() + 72.0);
    g.galley(at, about, DIM);
    (resp.clicked(), resp.double_clicked())
}

/// Primary Empty Project card
fn empty_project_card(ui: &egui::Ui, r: Rect, selected: bool) -> (bool, bool) {
    let resp = ui.interact(r, egui::Id::unique("empty_project_tile"), Sense::click());
    let g = ui.painter();
    let fill = if resp.hovered() {
        crate::theme::active_tokens().card_hover
    } else {
        crate::theme::active_tokens().well_bg
    };
    g.rect_filled(r, 6.0, fill);
    g.rect_stroke(
        r,
        6.0,
        Stroke::new(
            if selected { 1.5 } else { 1.0 },
            if selected {
                Color32::from_rgba_unmultiplied(255, 255, 255, 89)
            } else {
                crate::theme::active_tokens().border
            },
        ),
        StrokeKind::Inside,
    );

    // Compact 36x36px icon container with 22px Phosphor PLUS glyph
    let icon_box = Rect::from_center_size(pos2(r.center().x, r.top() + 28.0), vec2(36.0, 36.0));
    g.rect_filled(icon_box, 6.0, crate::theme::active_tokens().panel_fill);
    g.rect_stroke(
        icon_box,
        6.0,
        Stroke::new(1.0, crate::theme::active_tokens().border),
        StrokeKind::Inside,
    );
    crate::icons::paint_regular(
        g,
        icon_box,
        crate::icons::PLUS,
        22.0,
        Color32::from_rgb(0xf0, 0xf0, 0xf4),
    );

    g.text(
        pos2(r.center().x, r.top() + 56.0),
        Align2::CENTER_CENTER,
        tr("Empty Project"),
        FontId::proportional(13.0),
        if selected { Color32::WHITE } else { TEXT },
    );
    let about = g.layout(
        tr("One software instrument track.").to_string(),
        FontId::proportional(10.5),
        DIM,
        r.width() - 14.0,
    );
    let at = pos2(r.center().x - about.size().x / 2.0, r.top() + 72.0);
    g.galley(at, about, DIM);

    (resp.clicked(), resp.double_clicked())
}

/// Draws the chooser over the whole window.
pub fn show(ui: &mut egui::Ui, s: &mut UiState) {
    let Some(mut c) = s.chooser.clone() else {
        return;
    };
    let full = ui.available_rect_before_wrap();
    ui.allocate_rect(full, Sense::hover());
    let g = ui.painter().clone();

    // Standalone dialog window (or startup chooser) fills the frame 100% edge-to-edge
    let standalone = !s.has_path || (full.width() <= 920.0 && full.height() <= 620.0);
    let area = if standalone {
        full
    } else {
        let modal_w = 840.0f32.min(full.width() - 32.0);
        let modal_h = 540.0f32.min(full.height() - 32.0);
        g.rect_filled(full, 0.0, Color32::from_black_alpha(160));
        Rect::from_center_size(full.center(), vec2(modal_w, modal_h))
    };
    // Modal card with smooth 10px rounded corners
    let cr = 10.0;
    g.rect_filled(area, cr, crate::theme::active_tokens().canvas_bg);
    g.rect_stroke(
        area,
        cr,
        Stroke::new(1.0, crate::theme::active_tokens().border),
        StrokeKind::Inside,
    );

    // Sidebar: width 170px with rounded left corners matching dialog card
    let side_w = 170.0f32;
    let side = Rect::from_min_size(area.min, vec2(side_w, area.height()));
    let side_cr = egui::CornerRadius {
        nw: 10,
        ne: 0,
        sw: 10,
        se: 0,
    };
    g.rect_filled(side, side_cr, crate::theme::active_tokens().chrome_bg);
    g.line_segment(
        [side.right_top(), side.right_bottom()],
        Stroke::new(1.0, crate::theme::active_tokens().border),
    );

    g.text(
        side.left_top() + vec2(18.0, 24.0),
        Align2::LEFT_CENTER,
        "Dōri",
        FontId::proportional(18.0),
        TEXT,
    );

    for (k, sec) in Section::ALL.into_iter().enumerate() {
        let r = Rect::from_min_size(
            side.left_top() + vec2(8.0, 52.0 + k as f32 * 32.0),
            vec2(side.width() - 16.0, 28.0),
        );
        let resp = ui.interact(r, egui::Id::unique(("chooser_section", k)), Sense::click());
        if c.section == sec {
            g.rect_filled(r, 6.0, crate::theme::active_tokens().accent_active);
        } else if resp.hovered() {
            g.rect_filled(r, 6.0, Color32::from_white_alpha(10));
        }
        g.text(
            r.left_center() + vec2(10.0, 0.0),
            Align2::LEFT_CENTER,
            sec.label(),
            FontId::proportional(12.5),
            TEXT,
        );
        if resp.clicked() && c.section != sec {
            c.section = sec;
            c.selected = 0;
        }
    }

    // Content area.
    let main = Rect::from_min_max(pos2(side.right(), area.top()), area.max);
    let footer_h = 50.0;
    let body = Rect::from_min_max(
        main.min + vec2(20.0, 16.0),
        pos2(main.right() - 20.0, main.bottom() - footer_h),
    );

    let recent: Vec<PathBuf> = s.recent.paths().to_vec();
    let mut chosen = None;
    let mut cancel = false;

    // Top drag handles for standalone borderless window
    if standalone {
        let side_drag_rect = Rect::from_min_size(side.left_top(), vec2(side.width(), 48.0));
        let s_drag = ui.interact(
            side_drag_rect,
            egui::Id::unique("chooser_side_drag"),
            Sense::drag(),
        );
        if s_drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
        let top_drag_rect = Rect::from_min_size(main.left_top(), vec2(main.width() - 40.0, 40.0));
        let t_drag = ui.interact(
            top_drag_rect,
            egui::Id::unique("chooser_top_drag"),
            Sense::drag(),
        );
        if t_drag.drag_started() {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    // Top-right clean unified window controls
    let is_max = ui.ctx().input(|i| i.viewport().maximized.unwrap_or(false));
    let controls_w = 3.0 * 28.0 + 2.0 * 4.0;
    let controls_rect = Rect::from_min_size(
        pos2(area.right() - controls_w - 12.0, area.top() + 6.0),
        vec2(controls_w, 26.0),
    );
    let mut child_ui = ui.new_child(egui::UiBuilder::new().max_rect(controls_rect));
    let action = crate::ui_chrome::draw_window_controls(&mut child_ui, is_max);
    match action {
        crate::ui_chrome::WindowControlAction::Minimize => {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Minimized(true));
        }
        crate::ui_chrome::WindowControlAction::Maximize => {
            ui.ctx()
                .send_viewport_cmd(egui::ViewportCommand::Maximized(!is_max));
        }
        crate::ui_chrome::WindowControlAction::Close => {
            cancel = true;
        }
        crate::ui_chrome::WindowControlAction::None => {}
    }

    match c.section {
        Section::NewProject => {
            let cols = if body.width() >= 640.0 { 4 } else { 2 };
            let tgap = 14.0f32;
            let tw =
                ((body.width() - (cols as f32 - 1.0) * tgap) / cols as f32).clamp(146.0, 190.0);
            let th = 114.0f32;

            // Header / Primary tile: Empty Project
            let top_card = Rect::from_min_size(body.left_top(), vec2(tw, th));
            let (clicked_empty, dbl_empty) = empty_project_card(ui, top_card, c.selected == 0);
            if clicked_empty {
                c.selected = 0;
            }
            if dbl_empty {
                chosen = Some(Choice::Template(Template::Empty));
            }

            // Factory Templates section
            let f_top = body.top() + th + 12.0;
            g.text(
                pos2(body.left(), f_top + 4.0),
                Align2::LEFT_TOP,
                tr("Factory Templates"),
                FontId::proportional(12.0),
                DIM,
            );

            let t_y = f_top + 22.0;
            for (k, t) in Template::FACTORY.iter().enumerate() {
                let col = k % cols;
                let row = k / cols;
                let r = Rect::from_min_size(
                    pos2(
                        body.left() + col as f32 * (tw + tgap),
                        t_y + row as f32 * (th + tgap),
                    ),
                    vec2(tw, th),
                );
                let (clicked, double) = tile(ui, r, *t, c.selected == k + 1, k + 1);
                if clicked {
                    c.selected = k + 1;
                }
                if double {
                    chosen = Some(Choice::Template(*t));
                }
            }

            // Collapsible Details section
            let num_rows = (Template::FACTORY.len() + cols - 1) / cols;
            let d_top = t_y + num_rows as f32 * th + (num_rows as f32 - 1.0).max(0.0) * tgap + 14.0;
            let d_rect =
                Rect::from_min_max(pos2(body.left(), d_top), pos2(body.right(), body.bottom()));
            let d_resp = ui.interact(
                Rect::from_min_size(pos2(d_rect.left(), d_rect.top()), vec2(100.0, 20.0)),
                egui::Id::unique("chooser_details_toggle"),
                Sense::click(),
            );
            if d_resp.clicked() {
                c.details.show_details = !c.details.show_details;
            }
            let glyph = if c.details.show_details { "▼" } else { "▶" };
            g.text(
                pos2(d_rect.left(), d_rect.top() + 10.0),
                Align2::LEFT_CENTER,
                format!("{glyph} {}", tr("Details")),
                FontId::proportional(12.5),
                TEXT,
            );

            if c.details.show_details {
                let inner = d_rect.translate(vec2(0.0, 24.0));
                ui.scope_builder(egui::UiBuilder::new().max_rect(inner), |ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 6.0);

                    // Row 1: Grid, Tempo, Tap Tempo
                    ui.horizontal(|ui| {
                        ui.checkbox(&mut c.details.use_musical_grid, tr("Use musical grid"));
                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(tr("Tempo:")).color(DIM));
                        ui.add(
                            egui::DragValue::new(&mut c.details.tempo)
                                .range(40.0..=300.0)
                                .speed(0.5),
                        );
                        if ui.button(tr("Tap Tempo")).clicked() {
                            c.details.tap();
                        }
                    });

                    // Row 2: Key Signature & Major/Minor & Time Signature
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("Key Signature:")).color(DIM));
                        const KEYS: [&str; 12] = [
                            "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
                        ];
                        egui::ComboBox::from_id_salt("chooser_key")
                            .selected_text(KEYS[c.details.key_idx])
                            .show_ui(ui, |ui| {
                                for (i, k) in KEYS.iter().enumerate() {
                                    ui.selectable_value(&mut c.details.key_idx, i, *k);
                                }
                            });
                        ui.radio_value(&mut c.details.is_major, true, tr("Major"));
                        ui.radio_value(&mut c.details.is_major, false, tr("Minor"));

                        ui.add_space(8.0);
                        ui.label(egui::RichText::new(tr("Time Signature:")).color(DIM));
                        const SIGS: [&str; 5] = ["4/4", "3/4", "2/4", "6/8", "12/8"];
                        egui::ComboBox::from_id_salt("chooser_sig")
                            .selected_text(SIGS[c.details.sig_idx])
                            .show_ui(ui, |ui| {
                                for (i, s) in SIGS.iter().enumerate() {
                                    ui.selectable_value(&mut c.details.sig_idx, i, *s);
                                }
                            });
                    });

                    // Row 3: Audio Devices
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("Input Device:")).color(DIM));
                        let in_text = c
                            .details
                            .input_device
                            .clone()
                            .unwrap_or_else(|| tr("Default").to_string());
                        egui::ComboBox::from_id_salt("chooser_in_dev")
                            .selected_text(in_text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut c.details.input_device,
                                    None,
                                    tr("Default"),
                                );
                                for dev in &s.mixer.inputs.devices {
                                    ui.selectable_value(
                                        &mut c.details.input_device,
                                        Some(dev.name.clone()),
                                        &dev.name,
                                    );
                                }
                            });

                        ui.label(egui::RichText::new(tr("Output Device:")).color(DIM));
                        let out_text = c
                            .details
                            .output_device
                            .clone()
                            .unwrap_or_else(|| tr("Default").to_string());
                        egui::ComboBox::from_id_salt("chooser_out_dev")
                            .selected_text(out_text)
                            .show_ui(ui, |ui| {
                                ui.selectable_value(
                                    &mut c.details.output_device,
                                    None,
                                    tr("Default"),
                                );
                                for dev in &s.audio_devices {
                                    ui.selectable_value(
                                        &mut c.details.output_device,
                                        Some(dev.name.clone()),
                                        &dev.name,
                                    );
                                }
                            });
                    });

                    // Row 4: Sample Rate, Frame Rate, Surround
                    ui.horizontal(|ui| {
                        ui.label(egui::RichText::new(tr("Sample Rate:")).color(DIM));
                        const RATES: [&str; 3] = ["44.1 kHz", "48 kHz", "96 kHz"];
                        egui::ComboBox::from_id_salt("chooser_sample_rate")
                            .selected_text(RATES[c.details.sample_rate_idx])
                            .show_ui(ui, |ui| {
                                for (i, r) in RATES.iter().enumerate() {
                                    ui.selectable_value(&mut c.details.sample_rate_idx, i, *r);
                                }
                            });

                        ui.label(egui::RichText::new(tr("Frame Rate:")).color(DIM));
                        const FRAMES: [&str; 5] =
                            ["23.976 fps", "24 fps", "25 fps", "29.97 fps", "30 fps"];
                        egui::ComboBox::from_id_salt("chooser_frame_rate")
                            .selected_text(FRAMES[c.details.frame_rate_idx])
                            .show_ui(ui, |ui| {
                                for (i, f) in FRAMES.iter().enumerate() {
                                    ui.selectable_value(&mut c.details.frame_rate_idx, i, *f);
                                }
                            });

                        ui.label(egui::RichText::new(tr("Surround Format:")).color(DIM));
                        const SURR: [&str; 3] =
                            ["Stereo", "5.1 Surround", "Eclipsa Audio (7.1.2 IAMF)"];
                        let sel_idx = c.details.surround_idx.min(SURR.len() - 1);
                        egui::ComboBox::from_id_salt("chooser_surround")
                            .selected_text(SURR[sel_idx])
                            .show_ui(ui, |ui| {
                                for (i, sr) in SURR.iter().enumerate() {
                                    if ui
                                        .selectable_value(&mut c.details.surround_idx, i, *sr)
                                        .clicked()
                                        && i == 2
                                    {
                                        // Eclipsa Spatial Audio recommends 48 kHz and 24 fps
                                        if c.details.sample_rate_idx == 0 {
                                            c.details.sample_rate_idx = 1;
                                        }
                                        c.details.frame_rate_idx = 1;
                                    }
                                }
                            });
                    });
                });
            }
        }
        Section::Recent => {
            if recent.is_empty() {
                g.text(
                    pos2(body.left(), body.top() + 20.0),
                    Align2::LEFT_TOP,
                    tr("No recent projects."),
                    FontId::proportional(13.0),
                    DIM,
                );
            }
            for (k, path) in recent.iter().enumerate() {
                let r = Rect::from_min_size(
                    pos2(body.left(), body.top() + k as f32 * 40.0),
                    vec2(body.width(), 36.0),
                );
                let resp = ui.interact(r, egui::Id::unique(("chooser_recent", k)), Sense::click());
                if c.selected == k {
                    g.rect_filled(r, 6.0, crate::theme::active_tokens().accent_active);
                } else if resp.hovered() {
                    g.rect_filled(r, 6.0, Color32::from_white_alpha(10));
                }
                let name = path.file_stem().and_then(|n| n.to_str()).unwrap_or("?");
                let folder = path.parent().map(|d| d.display().to_string());
                g.text(
                    r.left_center() + vec2(12.0, -7.0),
                    Align2::LEFT_CENTER,
                    name,
                    FontId::proportional(13.5),
                    TEXT,
                );
                g.text(
                    r.left_center() + vec2(12.0, 9.0),
                    Align2::LEFT_CENTER,
                    folder.unwrap_or_default(),
                    FontId::proportional(11.0),
                    if c.selected == k { TEXT } else { DIM },
                );
                if resp.clicked() {
                    c.selected = k;
                }
                if resp.double_clicked() {
                    chosen = Some(Choice::Recent(path.clone()));
                }
            }
        }
        Section::DemoProjects => {
            g.text(
                pos2(body.left(), body.top() + 20.0),
                Align2::LEFT_TOP,
                format!("No {} found.", c.section.label()),
                FontId::proportional(13.0),
                DIM,
            );
        }
        Section::MyTemplates => {
            let templates_dir = crate::template_store::templates_dir();
            let templates = templates_dir
                .as_ref()
                .map(|d| crate::template_store::list_templates_in(d))
                .unwrap_or_default();
            if templates.is_empty() {
                g.text(
                    pos2(body.left(), body.top() + 20.0),
                    Align2::LEFT_TOP,
                    format!("No {} found.", c.section.label()),
                    FontId::proportional(13.0),
                    DIM,
                );
            } else {
                let clip_g = ui.painter_at(body);
                let confirm_id = egui::Id::unique("chooser_my_template_confirm");
                let mut armed: Option<PathBuf> = ui.data(|d| d.get_temp(confirm_id));
                let mut to_delete: Option<PathBuf> = None;
                let tokens = crate::theme::active_tokens();
                for (k, (stem, path)) in templates.iter().enumerate() {
                    let y = body.top() + k as f32 * 40.0;
                    if y > body.bottom() {
                        break;
                    }
                    let r = Rect::from_min_size(
                        pos2(body.left(), y),
                        vec2(body.width() - 78.0, 36.0),
                    );
                    let resp = ui.interact(
                        r,
                        egui::Id::unique(("chooser_my_template", k)),
                        Sense::click(),
                    );
                    if c.selected == k {
                        clip_g.rect_filled(r, 6.0, tokens.accent_active);
                    } else if resp.hovered() {
                        clip_g.rect_filled(r, 6.0, tokens.card_hover);
                    }
                    let folder = path
                        .parent()
                        .map(|d| d.display().to_string())
                        .unwrap_or_default();
                    clip_g.text(
                        r.left_center() + vec2(12.0, -7.0),
                        Align2::LEFT_CENTER,
                        stem,
                        FontId::proportional(13.5),
                        TEXT,
                    );
                    clip_g.text(
                        r.left_center() + vec2(12.0, 9.0),
                        Align2::LEFT_CENTER,
                        folder,
                        FontId::proportional(11.0),
                        if c.selected == k { TEXT } else { DIM },
                    );
                    if resp.clicked() {
                        c.selected = k;
                    }
                    if resp.double_clicked() {
                        chosen = Some(Choice::Recent(path.clone()));
                    }
                    let is_armed = armed.as_deref() == Some(path.as_path());
                    let del_r = Rect::from_min_size(
                        pos2(r.right() + 8.0, r.top() + 6.0),
                        vec2(68.0, 24.0),
                    );
                    let del_resp = ui.interact(
                        del_r,
                        egui::Id::unique(("chooser_my_template_del", k)),
                        Sense::click(),
                    );
                    clip_g.rect_filled(
                        del_r,
                        4.0,
                        if is_armed {
                            tokens.accent_active
                        } else if del_resp.hovered() {
                            tokens.card_hover
                        } else {
                            tokens.well_bg
                        },
                    );
                    clip_g.text(
                        del_r.center(),
                        Align2::CENTER_CENTER,
                        if is_armed { tr("Confirm") } else { tr("Delete") },
                        FontId::proportional(11.0),
                        if is_armed || del_resp.hovered() {
                            TEXT
                        } else {
                            DIM
                        },
                    );
                    if del_resp.clicked() {
                        if is_armed {
                            to_delete = Some(path.clone());
                            armed = None;
                        } else {
                            armed = Some(path.clone());
                        }
                    }
                }
                if let (Some(dir), Some(path)) = (templates_dir.as_ref(), to_delete) {
                    match crate::template_store::delete_template_in(dir, &path) {
                        Ok(()) => {
                            let new_len = templates.len().saturating_sub(1);
                            if c.selected >= new_len {
                                c.selected = new_len.saturating_sub(1);
                            }
                        }
                        Err(err) => {
                            s.status = Some(format!("Failed to delete template: {err}"));
                        }
                    }
                }
                ui.data_mut(|d| match armed {
                    Some(p) => {
                        d.insert_temp(confirm_id, p);
                    }
                    None => d.remove::<PathBuf>(confirm_id),
                });
            }
        }
    }

    // Footer: Open… on the left; Cancel and Choose on the right.
    let footer = Rect::from_min_max(pos2(side.right(), area.bottom() - footer_h), area.max);
    g.line_segment(
        [footer.left_top(), footer.right_top()],
        Stroke::new(1.0, crate::theme::active_tokens().border),
    );
    let footer_bg = Rect::from_min_max(pos2(side.right(), area.bottom() - footer_h), area.max);
    let footer_cr = egui::CornerRadius {
        nw: 0,
        ne: 0,
        sw: 0,
        se: 10,
    };
    g.rect_filled(footer_bg, footer_cr, crate::theme::active_tokens().chrome_bg);
    // Ensure the 1px #38383c outer border is crisp over all edges
    g.rect_stroke(
        area,
        cr,
        Stroke::new(1.0, crate::theme::active_tokens().border),
        StrokeKind::Inside,
    );

    let footer_ui = footer.shrink2(vec2(20.0, 10.0));
    ui.scope_builder(egui::UiBuilder::new().max_rect(footer_ui), |ui| {
        ui.horizontal_centered(|ui| {
            if ui.button(tr("Open an existing project…")).clicked() {
                s.chooser = None;
                s.file_cmd = Some(FileCmd::Open);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let can_choose = choice(&c, &recent).is_some();
                let choose_btn = egui::Button::new(
                    egui::RichText::new(tr("Choose"))
                        .color(if can_choose {
                            Color32::from_rgb(0x11, 0x12, 0x15)
                        } else {
                            Color32::from_rgb(0x80, 0x82, 0x8a)
                        })
                        .strong(),
                )
                .fill(if can_choose {
                    Color32::from_rgb(0xf2, 0xf3, 0xf5)
                } else {
                    crate::theme::active_tokens().border
                })
                .stroke(Stroke::new(
                    1.0,
                    if can_choose {
                        Color32::from_rgb(0xe0, 0xe2, 0xe8)
                    } else {
                        Color32::from_rgb(0x40, 0x41, 0x46)
                    },
                ))
                .corner_radius(6.0)
                .min_size(vec2(80.0, 26.0));
                if ui.add_enabled(can_choose, choose_btn).clicked() {
                    chosen = choice(&c, &recent);
                }
                let cancel_btn = egui::Button::new(tr("Cancel"))
                    .corner_radius(6.0)
                    .min_size(vec2(80.0, 26.0));
                if ui.add(cancel_btn).clicked() {
                    cancel = true;
                }
            });
        });
    });

    // Return chooses, Escape goes back to the open project.
    if !ui.ctx().egui_wants_keyboard_input() {
        if ui.input(|i| i.key_pressed(Key::Enter)) {
            chosen = chosen.or_else(|| choice(&c, &recent));
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
    }

    if cancel {
        s.chooser = None;
        if !s.has_path {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        return;
    }
    if let Some(choice) = chosen {
        choose(choice, &c, s);
    } else {
        s.chooser = Some(c.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_start_untitled_projects_with_their_tracks() {
        for t in Template::ALL {
            let p = t.project();
            assert_eq!(p.name, "Untitled", "{t:?}");
            assert!(!p.tracks.is_empty(), "{t:?}");
            assert_eq!(p.selected_track, 0);
        }
        assert_eq!(Template::Empty.project().tracks.len(), 1);
        let electronic = Template::Electronic.project();
        assert!(electronic.tracks.iter().any(|t| t.kind == TrackKind::Aux));
        assert!(electronic
            .tracks
            .iter()
            .any(|t| t.kind == TrackKind::Instrument && t.drums.is_some()));
    }

    #[test]
    fn choosing_queues_the_matching_file_command() {
        let recent = vec![PathBuf::from("/music/Night Drive.prowave")];
        let mut c = Chooser::templates();
        c.selected = 1;
        assert_eq!(
            choice(&c, &recent),
            Some(Choice::Template(Template::HipHop))
        );
        c.section = Section::Recent;
        c.selected = 0;
        let mut s = UiState::new();
        choose(choice(&c, &recent).unwrap(), &c, &mut s);
        assert_eq!(s.file_cmd, Some(FileCmd::OpenRecent));
        assert_eq!(s.recent_pick, Some(recent[0].clone()));

        c.selected = 3;
        assert_eq!(choice(&c, &recent), None, "nothing to choose past the list");
        c.section = Section::NewProject;
        c.selected = 0;
        choose(choice(&c, &[]).unwrap(), &c, &mut s);
        assert_eq!(s.file_cmd, Some(FileCmd::NewFrom(Template::Empty)));
        assert!(s.chooser.is_none(), "chooser must be dismissed on choose");
    }

    #[test]
    fn chooser_show_sets_none_and_queues_command_on_choose() {
        let mut s = UiState::new();
        s.chooser = Some(Chooser::default());
        // Simulating choose button click by calling choose
        let c = s.chooser.clone().unwrap();
        let ch = choice(&c, &[]).unwrap();
        choose(ch, &c, &mut s);
        assert!(s.chooser.is_none());
        assert_eq!(s.file_cmd, Some(FileCmd::NewFrom(Template::Empty)));
    }

    #[test]
    fn chooser_eclipsa_surround_enables_spatial_and_24fps() {
        let mut details = ChooserDetails::default();
        details.surround_idx = 2;
        let mut p = Project::empty();
        details.apply(&mut p);
        assert_eq!(
            p.spatial_format,
            prowave_engine::eclipsa::SpatialFormat::EclipsaAudio
        );
        assert!(p.eclipsa_master.enabled);
        assert_eq!(p.smpte_rate, prowave_engine::SmpteRate::Fps24);
    }
}
