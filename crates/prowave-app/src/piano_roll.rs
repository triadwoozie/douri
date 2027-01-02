//! Piano Roll (Logic Pro: Piano Roll editor): editor tabs, local toolbar, the left inspector
//! (Time Quantize, Scale Quantize, Velocity), piano keys, ruler with the region strip, and
//! the note grid.
//!
//! Works today: select (click, Shift-click, marquee), move (time and pitch, with Snap),
//! resize from either edge, create with the pencil, audition in note order, drag-select, delete
//! (Del or right-click), Time Quantize
//! with Strength and Swing, Scale Quantize, velocity editing, zoom and scrolling. Edits go to
//! the project and reach the engine when the mouse is released. Score, Step Sequencer and
//! Smart Tempo are not implemented yet and show dimmed.
use crate::i18n::{tr, trf};
use crate::model::{Note, Project, TrackKind};
use crate::note_edit::{self, NoteHitZone, GRIDS, MODES, ROOTS};
use crate::snap_grid::{self, NoteGrid};
use crate::tracks_area::Snap;
use crate::widgets::{
    back_chevron, menu_title, popup_button, slider_h, todo_item, BTN_BG, TEXT, TEXT_DIM,
};
use crate::{theme, UiState};
use egui::{
    pos2, vec2, Align2, Color32, FontId, Key, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui,
};

const TAB_H: f32 = 26.0;
const TOOLBAR_H: f32 = 30.0;
const INSPECTOR_W: f32 = 240.0;
const KEYS_W: f32 = 48.0;
const RULER_H: f32 = 22.0;
const REGION_H: f32 = 18.0;
const SB_H: f32 = 12.0;
const VEL_H: f32 = 72.0;
const MIN_NOTE: f32 = snap_grid::TICK as f32;

const PANEL_BG: Color32 = crate::theme::CHROME_BG;
const TOOLBAR_BG: Color32 = crate::theme::MENU_BAR_BG;
const ROW_WHITE: Color32 = Color32::from_rgb(0x1d, 0x1e, 0x21);
const ROW_BLACK: Color32 = Color32::from_rgb(0x18, 0x19, 0x1c);
const NOTE_SEL: Color32 = Color32::from_rgb(0xe4, 0xff, 0xb0);
/// Logic's velocity colours for a note: green when soft, yellow, then red when hard.
pub(crate) fn velocity_color(vel: u8) -> Color32 {
    let t = (vel as f32 / 127.0).clamp(0.0, 1.0);
    let green = Color32::from_rgb(60, 185, 70);
    let yellow = Color32::from_rgb(232, 200, 40);
    let red = Color32::from_rgb(216, 43, 40);
    if t < 0.5 {
        green.lerp_to_gamma(yellow, t / 0.5)
    } else {
        yellow.lerp_to_gamma(red, ((t - 0.5) / 0.37).min(1.0))
    }
}

/// The bright bar colour Logic gives a region in the editor (a yellow track: 253, 197, 0).
fn region_bar_color(c: Color32) -> Color32 {
    let max = c.r().max(c.g()).max(c.b()).max(1) as f32;
    let s = |v: u8| v as f32 * 253.0 / max;
    let (r, g, b) = (s(c.r()), s(c.g()), s(c.b()));
    let lum = 0.3 * r + 0.59 * g + 0.11 * b;
    let k = |v: f32| (lum + (v - lum) * 1.3).clamp(0.0, 253.0) as u8;
    Color32::from_rgb(k(r), k(g), k(b))
}

/// Live notes the Piano Roll wants to play; `main` forwards them to the engine.
#[derive(Clone, Debug, PartialEq)]
pub enum Audition {
    On {
        pitch: u8,
        vel: u8,
        track: u16,
    },
    Off {
        pitch: u8,
    },
    /// A controller played live on a track: its number (128 is the pitch bend) and value.
    Control {
        track: u16,
        number: u8,
        value: u16,
    },
    /// Live sample audition player (Sound Library previewer).
    StartSample(Box<prowave_engine::AuditionPlayer>),
    /// Stop live sample audition.
    StopSample,
    StartFilePreview(Box<prowave_engine::AuditionPlayer>),
    StopFilePreview,
    SeekFilePreview(f32),
    /// Live sample audition parameter update.
    SampleParams {
        gain: f32,
        speed: f64,
        is_stereo: bool,
        is_looping: bool,
        pos_norm: Option<f32>,
    },
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Pointer,
    Pencil,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Lane {
    #[default]
    Velocity,
    Pitch,
    Slide,
    Pressure,
}

impl Lane {
    const ALL: [Self; 4] = [Self::Velocity, Self::Pitch, Self::Slide, Self::Pressure];

    fn label(self) -> &'static str {
        match self {
            Self::Velocity => tr("Velocity"),
            Self::Pitch => tr("Pitch Glide"),
            Self::Slide => tr("Slide (CC74)"),
            Self::Pressure => tr("Pressure"),
        }
    }

    const fn axis(self) -> Option<usize> {
        match self {
            Self::Velocity => None,
            Self::Pitch => Some(0),
            Self::Slide => Some(1),
            Self::Pressure => Some(2),
        }
    }
}

enum Drag {
    None,
    /// Pencil: a note was just created; dragging sets its length.
    Create {
        index: usize,
    },
    Move {
        anchor_beat: f32,
        anchor_pitch: i32,
        primary: usize,
        start: f32,
        orig: Vec<(usize, f32, u8)>,
    },
    ResizeRight {
        anchor_beat: f32,
        end: f32,
        orig: Vec<(usize, f32)>,
    },
    ResizeLeft {
        anchor_beat: f32,
        start: f32,
        orig: Vec<(usize, f32, f32)>,
    },
    Marquee {
        from: Pos2,
    },
}

pub struct PianoView {
    tool: Tool,
    /// Pitch currently sounding because of the mouse (key press or note edit).
    held: Option<u8>,
    /// Fit the region to the width of the editor on the next frame.
    fit: bool,
    /// Note whose velocity stem is being dragged in the velocity lane.
    vel_drag: Option<usize>,
    lane: Lane,
    /// Keep `held` sounding until this time even if the mouse is up (click-created notes).
    release_at: Option<f64>,
    pub beat_px: f32,
    pub key_h: f32,
    scroll_x: f32,
    scroll_y: f32,
    pub selected: Vec<usize>,
    grid: usize,
    strength: f32,
    swing: f32,
    pub(crate) scale_root: Option<u8>,
    pub(crate) scale_mode: usize,
    new_velocity: u8,
    snap_relative: bool,
    drag: Drag,
    centered_for: Option<(usize, usize)>,
    /// Edits waiting for the mouse to be released before the engine song is rebuilt.
    dirty: bool,
    pub catch_playhead: bool,
    was_playing: bool,
    catch_jump: bool,
}

impl PianoView {
    pub(crate) fn pitch_expression_for_capture(&mut self) {
        self.key_h = 12.0;
        self.catch_playhead = false;
    }

    pub(crate) fn tool_menu_open(&self) -> bool {
        false
    }
}

impl Default for PianoView {
    fn default() -> Self {
        Self {
            tool: Tool::Pointer,
            held: None,
            fit: true,
            vel_drag: None,
            lane: Lane::Velocity,
            release_at: None,
            beat_px: 64.0,
            key_h: 12.0,
            scroll_x: 0.0,
            scroll_y: 0.0,
            selected: Vec::new(),
            grid: 3,
            strength: 1.0,
            swing: 0.0,
            scale_root: None,
            scale_mode: 0,
            new_velocity: 100,
            snap_relative: false,
            drag: Drag::None,
            centered_for: None,
            dirty: false,
            catch_playhead: true,
            was_playing: false,
            catch_jump: false,
        }
    }
}

/// Starts, switches or stops the audition note; `pitch = None` releases.
fn audition(
    out: &mut Vec<Audition>,
    held: &mut Option<u8>,
    pitch: Option<u8>,
    vel: u8,
    track: u16,
) {
    if *held == pitch {
        return;
    }
    if let Some(old) = *held {
        out.push(Audition::Off { pitch: old });
    }
    if let Some(pitch) = pitch {
        out.push(Audition::On { pitch, vel, track });
    }
    *held = pitch;
}

fn audition_step(notes: &[Note], selected: Option<usize>, forward: bool) -> Option<usize> {
    let mut order: Vec<_> = (0..notes.len()).collect();
    order.sort_by(|&a, &b| {
        notes[a]
            .start
            .total_cmp(&notes[b].start)
            .then_with(|| notes[a].pitch.cmp(&notes[b].pitch))
    });
    let step = selected.and_then(|i| order.iter().position(|&j| j == i));
    match (step, forward) {
        (None, true) => order.first().copied(),
        (None, false) => order.last().copied(),
        (Some(i), true) => order.get(i + 1).copied(),
        (Some(i), false) => i.checked_sub(1).map(|j| order[j]),
    }
}

fn pencil_note(
    v: &PianoView,
    snap: NoteGrid<'_>,
    beat: f32,
    pitch: i32,
    region_len: f32,
) -> Option<Note> {
    if v.tool != Tool::Pencil || !(0.0..region_len).contains(&beat) {
        return None;
    }
    let start = snap.floor(beat).max(0.0);
    let end = if snap.settings.free(snap.mode) {
        start + GRIDS[v.grid].1
    } else {
        snap.next(start)
    };
    Some(Note {
        start,
        len: (end.min(region_len) - start).max(MIN_NOTE),
        pitch: pitch as u8,
        vel: v.new_velocity,
        ..Note::default()
    })
}

/// Pixels a page-follow leaves between the view's left edge and the playhead.
const FOLLOW_MARGIN: f32 = 8.0;

/// The horizontal scroll that keeps the playhead on screen while the transport plays or records.
/// `playhead_px` is the playhead in content pixels (beats times the beat width). While it is in
/// the view, the scroll is unchanged; once it leaves the view on either side, the view pages so
/// the playhead sits near its left edge, as Logic's Page follow does. The caller clamps the result
/// to the content.
pub fn follow_scroll(scroll_x: f32, view_w: f32, playhead_px: f32) -> f32 {
    if !(scroll_x.is_finite() && view_w.is_finite() && playhead_px.is_finite()) {
        return scroll_x;
    }
    if playhead_px >= scroll_x && playhead_px <= scroll_x + view_w {
        scroll_x
    } else {
        (playhead_px - FOLLOW_MARGIN).max(0.0)
    }
}

/// Shortest a scrollbar thumb is drawn, so it stays easy to grab.
const MIN_THUMB: f32 = 24.0;

/// Length of a scrollbar thumb on a bar `track` long, for a `view` of `content`. Never shorter
/// than [`MIN_THUMB`] unless the bar itself is, and never longer than the bar: a panel dragged
/// very small must not crash the editor.
pub(crate) fn thumb_len(track: f32, view: f32, content: f32) -> f32 {
    let track = track.max(0.0);
    let share = if content > 0.0 { view / content } else { 1.0 };
    let len = track * share;
    if len.is_finite() {
        len.clamp(MIN_THUMB.min(track), track)
    } else {
        track
    }
}

fn id(key: impl std::hash::Hash + std::fmt::Debug) -> egui::Id {
    egui::Id::unique(("piano_roll", key))
}

pub(crate) fn is_black(pitch: i32) -> bool {
    matches!(pitch.rem_euclid(12), 1 | 3 | 6 | 8 | 10)
}

/// Octave naming respecting Project Settings > Appearance > Display Middle C.
pub(crate) fn key_label(pitch: i32, middle_c: crate::project_settings::MiddleCDisplay) -> String {
    const NAMES: [&str; 12] = [
        "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
    ];
    let offset = match middle_c {
        crate::project_settings::MiddleCDisplay::C4LogicApple => 1,
        crate::project_settings::MiddleCDisplay::C3YamahaRoland => 2,
    };
    format!(
        "{}{}",
        NAMES[pitch.rem_euclid(12) as usize],
        pitch.div_euclid(12) - offset
    )
}

pub(crate) fn c_label_for(pitch: i32, middle_c: crate::project_settings::MiddleCDisplay) -> String {
    key_label(pitch, middle_c)
}

/// The region the editor shows: the selected MIDI region, else the first one of the track.
pub(crate) fn target_region(p: &Project, s: &UiState) -> Option<(usize, usize)> {
    if let Some((t, r)) = s.tracks.selected {
        if p.tracks
            .get(t)
            .is_some_and(|tr| tr.kind != TrackKind::Audio && r < tr.regions.len())
        {
            return Some((t, r));
        }
    }
    let t = p.selected_track.min(p.tracks.len().checked_sub(1)?);
    let tr = &p.tracks[t];
    (tr.kind != TrackKind::Audio && !tr.regions.is_empty()).then_some((t, 0))
}

/// The editor tabs: Piano Roll and Step Sequencer.
/// Returns the tab clicked.
fn tabs(ui: &Ui, g: &Painter, bar: Rect, active: usize, switch: bool) -> Option<usize> {
    let mut clicked = None;
    g.rect_filled(bar, 0.0, crate::theme::active_tokens().chrome_bg);
    let tabs = [tr("Piano Roll"), tr("Step Sequencer")];
    let font = FontId::proportional(12.5);
    let widths: Vec<f32> = tabs
        .iter()
        .map(|t| g.layout_no_wrap((*t).into(), font.clone(), TEXT).size().x + 28.0)
        .collect();
    let total: f32 = widths.iter().sum();
    let mut x = bar.center().x - total / 2.0;
    for (i, (t, w)) in tabs.iter().zip(&widths).enumerate() {
        let r = Rect::from_min_size(pos2(x, bar.top() + 3.0), vec2(*w, TAB_H - 6.0));
        if switch {
            let resp = ui.interact(r, egui::Id::unique(("editor_tab", i)), Sense::click());
            if resp.hovered() && i != active {
                g.rect_filled(r, 4.0, Color32::from_white_alpha(14));
            }
            if resp.clicked() {
                clicked = Some(i);
            }
        }
        if i == active {
            g.rect_filled(r, 4.0, theme::accent());
            g.text(
                r.center(),
                Align2::CENTER_CENTER,
                *t,
                font.clone(),
                Color32::WHITE,
            );
        } else {
            g.text(
                r.center(),
                Align2::CENTER_CENTER,
                *t,
                font.clone(),
                TEXT_DIM,
            );
        }
        x += *w;
    }
    clicked
}

struct Actions {
    delete: bool,
    select_all: bool,
    quantize: bool,
    scale: bool,
    /// Open the MIDI Transform window, with this preset (or as it was left).
    transform: Option<Option<crate::transform::Preset>>,
    /// Whether there is something to undo / redo, and the one picked in the Edit menu.
    can_undo: bool,
    can_redo: bool,
    undo: Option<crate::undo::UndoCmd>,
}

fn toolbar(
    ui: &Ui,
    bar: Rect,
    v: &mut PianoView,
    has_sel: bool,
    grid: (&mut Snap, &mut snap_grid::Grid),
    settings: &mut crate::project_settings::AppSettings,
    detached: &mut bool,
    act: &mut Actions,
) {
    const NS: &str = "piano_toolbar";
    const BUTTON_GAP: f32 = 6.0;
    let (snap, grid) = grid;
    let g = ui.painter_at(bar);
    g.rect_filled(bar, 0.0, crate::theme::active_tokens().menu_bar_bg);
    g.line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, Color32::from_gray(0x24)),
    );
    let cy = bar.center().y;
    back_chevron(&g, pos2(bar.left() + 16.0, cy));
    let mut x = bar.left() + 32.0;
    let uid = |k: &str| egui::Id::unique((NS, k.to_string()));

    let (edit, w) = menu_title(ui, &g, x, cy, tr("Edit"), uid("Edit"));
    x += w + 2.0;
    egui::Popup::menu(&edit).show(|ui| {
        ui.set_min_width(230.0);
        crate::widgets::undo_items(ui, act.can_undo, act.can_redo, &mut act.undo);
        ui.separator();
        if ui
            .add_enabled(
                has_sel,
                egui::Button::new(tr("Delete")).shortcut_text(tr("Del")),
            )
            .clicked()
        {
            act.delete = true;
            ui.close();
        }
        let sc = crate::key_commands::format_shortcut(
            &egui::KeyboardShortcut::new(egui::Modifiers::COMMAND, Key::A),
            crate::key_commands::is_mac_keyboard(),
        );
        if ui
            .add(egui::Button::new(tr("Select All")).shortcut_text(sc))
            .clicked()
        {
            act.select_all = true;
            ui.close();
        }
        ui.separator();
        if ui
            .add(egui::Button::new(tr("Quantize")).shortcut_text("Q"))
            .clicked()
        {
            act.quantize = true;
            ui.close();
        }
    });
    let (func, w) = menu_title(ui, &g, x, cy, tr("Functions"), uid("Functions"));
    x += w + 2.0;
    egui::Popup::menu(&func).show(|ui| {
        ui.set_min_width(230.0);
        if ui
            .add_enabled(
                v.scale_root.is_some(),
                egui::Button::new(tr("Scale Quantize")),
            )
            .clicked()
        {
            act.scale = true;
            ui.close();
        }
        ui.separator();
        use crate::transform::Preset;
        for (label, preset) in [
            (tr("MIDI Transform…"), None),
            (tr("Transpose…"), Some(Preset::Transpose)),
            (tr("Legato"), Some(Preset::Legato)),
            (tr("Humanize…"), Some(Preset::Humanize)),
            (tr("Fixed Velocity…"), Some(Preset::FixedVelocity)),
        ] {
            if ui.button(label).clicked() {
                act.transform = Some(preset);
                ui.close();
            }
        }
        todo_item(ui, tr("Note Repeat…"));
    });
    let (view, w) = menu_title(ui, &g, x, cy, tr("View"), uid("View"));
    x += w + 14.0;
    egui::Popup::menu(&view).show(|ui| {
        ui.set_min_width(230.0);
        if ui.button(tr("Zoom In")).clicked() {
            v.beat_px = (v.beat_px * 1.25).min(400.0);
            ui.close();
        }
        if ui.button(tr("Zoom Out")).clicked() {
            v.beat_px = (v.beat_px / 1.25).max(12.0);
            ui.close();
        }
        ui.separator();
        if ui.button(tr("Zoom to Fit")).clicked() {
            v.fit = true;
            ui.close();
        }
        todo_item(ui, tr("Note Colors"));
        ui.menu_button(tr("Note Expression"), |ui| {
            for lane in Lane::ALL {
                if ui
                    .selectable_value(&mut v.lane, lane, lane.label())
                    .clicked()
                {
                    v.vel_drag = None;
                    ui.close();
                }
            }
        });
        if ui
            .checkbox(&mut settings.piano_key_names, tr("Show Note Names on Keys"))
            .changed()
        {
            settings.save();
        }
        ui.separator();
        if ui
            .button(if *detached { tr("Dock") } else { tr("Detach") })
            .clicked()
        {
            *detached = !*detached;
            ui.close();
        }
    });

    // Tool buttons: Pointer / Pencil (shortcuts: Esc and P).
    for (i, tool) in [Tool::Pointer, Tool::Pencil].into_iter().enumerate() {
        let r = Rect::from_min_size(pos2(x, cy - 10.0), vec2(26.0, 20.0));
        x = r.right() + BUTTON_GAP;
        let resp = ui.interact(
            r,
            uid(if i == 0 {
                "tool_pointer"
            } else {
                "tool_pencil"
            }),
            Sense::click(),
        );
        let on = v.tool == tool;
        if on {
            g.rect_filled(r, 4.0, theme::accent());
        } else if resp.hovered() {
            g.rect_filled(r, 4.0, Color32::from_white_alpha(14));
        }
        let col = if on { Color32::WHITE } else { TEXT };
        if i == 0 {
            crate::icons::paint_regular(&g, r, crate::icons::CURSOR, 13.0, col);
        } else {
            crate::icons::paint_regular(&g, r, crate::icons::PENCIL_SIMPLE, 13.0, col);
        }
        if resp.clicked() {
            v.tool = tool;
        }
    }
    // Catch Playhead toggle button
    let catch_r = Rect::from_min_size(pos2(x, cy - 10.0), vec2(52.0, 20.0));
    let catch_resp = ui.interact(catch_r, uid("catch"), Sense::click());
    g.rect_filled(
        catch_r,
        4.0,
        if v.catch_playhead {
            theme::selection()
        } else if catch_resp.hovered() {
            Color32::from_rgb(0x3a, 0x3b, 0x42)
        } else {
            Color32::from_rgb(0x2c, 0x2e, 0x34)
        },
    );
    g.text(
        catch_r.center(),
        Align2::CENTER_CENTER,
        tr("Catch"),
        FontId::proportional(11.0),
        if v.catch_playhead {
            Color32::WHITE
        } else {
            TEXT_DIM
        },
    );
    if catch_resp.clicked() {
        v.catch_playhead = !v.catch_playhead;
        if v.catch_playhead {
            v.catch_jump = true;
        }
    }

    // Fit the right-hand controls without covering the tools or Catch.
    let left_end = catch_r.right() + BUTTON_GAP;
    let (lo, hi) = (12f32.ln(), 400f32.ln());
    let hz = Rect::from_min_size(pos2(bar.right() - 76.0, cy - 6.0), vec2(64.0, 12.0));
    if hz.left() < left_end {
        return;
    }
    let t = ((v.beat_px.ln() - lo) / (hi - lo)).clamp(0.0, 1.0);
    if let Some(n) = slider_h(ui, &g, hz, uid("hz"), t, true) {
        v.beat_px = (lo + n * (hi - lo)).exp();
    }
    let vz = Rect::from_min_size(hz.min - vec2(86.0, 0.0), vec2(54.0, 12.0));
    if vz.left() < left_end {
        return;
    }
    let t = (v.key_h - 6.0) / 18.0;
    if let Some(n) = slider_h(ui, &g, vz, uid("vz"), t, true) {
        v.key_h = 6.0 + n * 18.0;
    }
    let snap_label = g.layout_no_wrap(tr("Snap:").into(), FontId::proportional(12.5), TEXT_DIM);
    let snap_left = (vz.left() - 190.0).max(left_end + snap_label.size().x + BUTTON_GAP);
    let snap_width = (vz.left() - BUTTON_GAP - snap_left).min(150.0);
    if snap_width < 80.0 {
        return;
    }
    let snap_r = Rect::from_min_size(pos2(snap_left, cy - 10.0), vec2(snap_width, 20.0));
    let resp = popup_button(ui, &g, snap_r, uid("snap"), snap.label());
    egui::Popup::menu(&resp).show(|ui| {
        ui.checkbox(&mut grid.on, tr("Snap to Grid"));
        ui.separator();
        for m in Snap::ALL {
            if ui.selectable_label(*snap == m, m.label()).clicked() {
                *snap = m;
                ui.close();
            }
        }
        ui.menu_button(tr("Grid Division"), |ui| {
            for division in snap_grid::DIVISIONS {
                if ui
                    .selectable_value(
                        &mut grid.division,
                        division,
                        snap_grid::division_label(division),
                    )
                    .clicked()
                {
                    *snap = Snap::Division;
                    ui.close();
                }
            }
        });
        ui.separator();
        ui.checkbox(&mut v.snap_relative, tr("Snap Notes to Relative Value"));
    });
    g.galley(
        pos2(snap_r.left() - BUTTON_GAP, cy) - vec2(snap_label.size().x, snap_label.size().y / 2.0),
        snap_label,
        TEXT_DIM,
    );
}

fn small_q(ui: &Ui, g: &Painter, r: Rect, key: &str, enabled: bool) -> bool {
    let resp = enabled.then(|| ui.interact(r, id(("q", key)), Sense::click()));
    let hovered = resp.as_ref().is_some_and(|r| r.hovered());
    g.rect_filled(
        r,
        4.0,
        if hovered {
            Color32::from_gray(0x62)
        } else {
            BTN_BG
        },
    );
    g.text(
        r.center(),
        Align2::CENTER_CENTER,
        "Q",
        FontId::proportional(12.0),
        if enabled {
            TEXT
        } else {
            Color32::from_gray(0x78)
        },
    );
    resp.is_some_and(|r| r.clicked())
}

pub fn show(ui: &mut Ui, p: &mut Project, s: &mut UiState) {
    let area = ui.available_rect_before_wrap();
    let hovered = s.note_editor_hovered(ui, area);
    ui.allocate_rect(area, Sense::hover());
    let g = ui.painter_at(area);
    g.rect_filled(area, 0.0, crate::theme::active_tokens().chrome_bg);
    let tab_bar = Rect::from_min_size(area.min, vec2(area.width(), TAB_H));
    let region = target_region(p, s);
    // A Pattern or Drummer region has its own editor.
    let generated = region.and_then(|(t, r)| {
        p.tracks[t].regions[r]
            .generated
            .as_ref()
            .map(|g| matches!(g.source, crate::model::Generator::Drummer(_)))
    });
    // Ordinary MIDI regions can be shown in Piano Roll or Step Sequencer
    let is_step = generated.is_some() || s.score_tab;
    let active = if is_step { 1 } else { 0 };
    if let Some(i) = tabs(ui, &g, tab_bar, active, true) {
        match i {
            0 => {
                s.score_tab = false;
            }
            1 => {
                s.score_tab = true;
            }
            _ => {}
        }
    }
    if active == 1 {
        let body = Rect::from_min_max(pos2(area.left(), tab_bar.bottom()), area.max);
        let ti = p.selected_track.min(p.tracks.len().saturating_sub(1));
        let ri = region.map(|(_, r)| r);
        crate::step_editor::show(ui, p, s, ti, ri, body);
        return;
    }

    let bar = Rect::from_min_size(
        pos2(area.left(), tab_bar.bottom()),
        vec2(area.width(), TOOLBAR_H),
    );
    let body = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max);
    let has_sel = !s.piano.selected.is_empty();
    let mut act = Actions {
        delete: false,
        select_all: false,
        quantize: false,
        scale: false,
        transform: None,
        can_undo: s.can_undo,
        can_redo: s.can_redo,
        undo: None,
    };
    toolbar(
        ui,
        bar,
        &mut s.piano,
        has_sel,
        (&mut s.tracks.snap, &mut s.tracks.grid),
        &mut s.app_settings,
        &mut s.piano_roll_detached,
        &mut act,
    );
    if let Some(preset) = act.transform {
        s.transform.open_with(preset);
    }
    if act.undo.is_some() {
        s.undo_cmd = act.undo;
    }

    let Some((ti, ri)) = region else {
        let center = body.center();
        g.text(
            pos2(center.x, center.y - 20.0),
            Align2::CENTER_CENTER,
            "No MIDI Region Selected",
            FontId::proportional(14.0),
            TEXT,
        );
        g.text(
            pos2(center.x, center.y + 4.0),
            Align2::CENTER_CENTER,
            tr("Select a MIDI region to edit its notes"),
            FontId::proportional(12.0),
            TEXT_DIM,
        );
        let btn_r = Rect::from_center_size(pos2(center.x, center.y + 36.0), vec2(170.0, 26.0));
        let resp = ui.interact(
            btn_r,
            egui::Id::unique("empty_piano_roll_create"),
            Sense::click(),
        );
        let hov = resp.hovered();
        g.rect_filled(
            btn_r,
            5.0,
            if hov {
                crate::theme::active_tokens().card_hover
            } else {
                crate::theme::active_tokens().well_bg
            },
        );
        g.rect_stroke(
            btn_r,
            5.0,
            Stroke::new(1.0, crate::theme::active_tokens().border),
            StrokeKind::Inside,
        );
        let trk = p.selected_track;
        let btn_label = if trk < p.tracks.len() && p.tracks[trk].kind == TrackKind::Drummer {
            "+ Create Pattern Region"
        } else {
            "+ Create MIDI Region"
        };
        g.text(
            btn_r.center(),
            Align2::CENTER_CENTER,
            btn_label,
            FontId::proportional(12.0),
            Color32::WHITE,
        );
        if resp.clicked() {
            let at_bar = (p.beats_to_bar(p.position_beats) + 1.0).max(1.0) as f32;
            let new_ri = if trk < p.tracks.len() && p.tracks[trk].kind == TrackKind::Drummer {
                p.add_generated_region(trk, true, at_bar)
            } else {
                p.add_empty_region(trk, at_bar)
            };
            if let Some(ri) = new_ri {
                s.tracks.select_only(trk, ri);
                p.song_rev += 1;
            }
        }
        return;
    };
    // A take folder's notes are its comp: they are edited after it is flattened.
    if p.tracks[ti].regions[ri].folder.is_some() {
        g.text(
            body.center(),
            Align2::CENTER_CENTER,
            tr("This is a take folder: flatten it to edit its notes"),
            FontId::proportional(13.0),
            TEXT_DIM,
        );
        return;
    }
    let origin = p.region_start_beats(&p.tracks[ti].regions[ri]);
    let sigs = p.sigs().to_owned();
    let (region_name, len_beats) = {
        let r = &p.tracks[ti].regions[ri];
        (r.name.clone(), p.region_len_beats(r) as f32)
    };
    let track_name = p.tracks[ti].name.clone();
    let region_color = region_bar_color(p.tracks[ti].color);
    let position = p.position_beats - origin;

    // Layout.
    let insp = Rect::from_min_size(body.min, vec2(INSPECTOR_W, body.height()));
    let editor = Rect::from_min_max(pos2(insp.right(), body.top()), body.max);
    let lower = editor.bottom() - SB_H - VEL_H - 4.0;
    let keys = Rect::from_min_max(
        pos2(editor.left(), editor.top() + RULER_H + REGION_H),
        pos2(editor.left() + KEYS_W, lower),
    );
    let grid = Rect::from_min_max(
        pos2(keys.right(), keys.top()),
        pos2(editor.right() - SB_H, lower),
    );
    let hbar = Rect::from_min_max(
        pos2(grid.left(), grid.bottom()),
        pos2(grid.right(), grid.bottom() + SB_H),
    );
    let vbar = Rect::from_min_max(
        pos2(grid.right(), grid.top()),
        pos2(editor.right(), grid.bottom()),
    );
    let vel_rect = Rect::from_min_max(
        pos2(grid.left(), hbar.bottom() + 4.0),
        pos2(grid.right(), editor.bottom()),
    );
    let vel_label = Rect::from_min_max(
        pos2(keys.left(), vel_rect.top()),
        pos2(keys.right(), vel_rect.bottom()),
    );
    let ruler = Rect::from_min_max(
        pos2(grid.left(), editor.top()),
        pos2(editor.right(), editor.top() + RULER_H),
    );
    let region_bar = Rect::from_min_max(
        pos2(grid.left(), ruler.bottom()),
        pos2(editor.right(), grid.top()),
    );

    let v = &mut s.piano;
    let (down, now) = ui.input(|i| (i.pointer.primary_down(), i.time));
    if v.held.is_some() && !down {
        match v.release_at {
            Some(t) if now < t => ui
                .ctx()
                .request_repaint_after(std::time::Duration::from_millis(30)),
            _ => {
                audition(&mut s.audition, &mut v.held, None, 0, 0);
                v.release_at = None;
            }
        }
    }
    let track_u8 = ti.min(u16::MAX as usize) as u16;
    let notes_len = p.tracks[ti].regions[ri].notes.len();
    v.selected.retain(|i| *i < notes_len);

    // Centre on the notes when a different region is opened.
    if v.centered_for != Some((ti, ri)) {
        v.centered_for = Some((ti, ri));
        v.fit = true;
        let notes = &p.tracks[ti].regions[ri].notes;
        let (lo, hi) = notes
            .iter()
            .fold((127u8, 0u8), |(a, b), n| (a.min(n.pitch), b.max(n.pitch)));
        let mid = if notes.is_empty() {
            60.0
        } else {
            (lo as f32 + hi as f32) / 2.0
        };
        v.scroll_y = (127.0 - mid) * v.key_h - grid.height() / 2.0;
        v.scroll_x = 0.0;
        v.selected.clear();
    }

    if v.fit {
        v.fit = false;
        v.beat_px = ((grid.width() - 16.0) / len_beats.max(1.0)).clamp(12.0, 400.0);
        v.scroll_x = 0.0;
    }

    let content_w = ((len_beats + 2.0) * v.beat_px).max(grid.width());
    let content_h = 128.0 * v.key_h;

    // Middle-click 2D Panning
    let (middle_down, middle_delta, hover) = ui.input(|i| {
        (
            i.pointer.middle_down(),
            i.pointer.delta(),
            i.pointer.hover_pos(),
        )
    });
    let pointer_in_editor = hover
        .or_else(|| ui.input(|i| i.pointer.interact_pos()))
        .is_some_and(|pt| editor.contains(pt));
    let is_running = p.playing || p.recording;
    if !v.was_playing && is_running {
        v.catch_playhead = true;
    }
    v.was_playing = is_running;

    if middle_down && pointer_in_editor {
        ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        if middle_delta.x != 0.0 && is_running {
            v.catch_playhead = false;
        }
        v.scroll_x = (v.scroll_x - middle_delta.x).clamp(0.0, (content_w - grid.width()).max(0.0));
        v.scroll_y = (v.scroll_y - middle_delta.y).clamp(0.0, (content_h - grid.height()).max(0.0));
    }

    // Wheel: vertical scroll; Shift = horizontal; Ctrl/Cmd = horizontal zoom; Alt/Ctrl+Shift = vertical zoom
    if hover.is_some_and(|pt| editor.contains(pt)) {
        let (delta, zoom_delta, mods) =
            ui.input(|i| (i.smooth_scroll_delta, i.zoom_delta(), i.modifiers));
        let is_ctrl = mods.ctrl || mods.command;
        let is_alt = mods.alt;
        let z_factor = crate::widgets::wheel_zoom_factor(delta.y, zoom_delta);
        if (is_alt || (is_ctrl && mods.shift)) && (z_factor - 1.0).abs() > 1e-4 {
            // Vertical pitch height zoom anchored at pointer Y
            let pointer_y = hover.map_or(grid.center().y, |p| p.y);
            let (new_scroll_y, new_key_h) = crate::widgets::cursor_anchored_zoom(
                grid.top(),
                pointer_y,
                v.scroll_y,
                v.key_h,
                z_factor,
                6.0,
                48.0,
            );
            v.key_h = new_key_h;
            v.scroll_y = new_scroll_y.clamp(0.0, (128.0 * v.key_h - grid.height()).max(0.0));
        } else if (is_ctrl || (zoom_delta - 1.0).abs() > 1e-4) && (z_factor - 1.0).abs() > 1e-4 {
            // Horizontal beat_px zoom anchored at pointer X
            let pointer_x = hover.map_or(grid.left(), |p| p.x);
            let (new_scroll_x, new_beat_px) = crate::widgets::cursor_anchored_zoom(
                grid.left(),
                pointer_x,
                v.scroll_x,
                v.beat_px,
                z_factor,
                12.0,
                400.0,
            );
            v.beat_px = new_beat_px;
            let new_content_w = ((len_beats + 2.0) * v.beat_px).max(grid.width());
            v.scroll_x = new_scroll_x.clamp(0.0, (new_content_w - grid.width()).max(0.0));
        } else if mods.shift || delta.x != 0.0 {
            let dx = if mods.shift && delta.x == 0.0 {
                delta.y
            } else {
                delta.x
            };
            if dx != 0.0 && is_running {
                v.catch_playhead = false;
            }
            v.scroll_x = (v.scroll_x - dx).clamp(0.0, (content_w - grid.width()).max(0.0));
        } else if delta.y != 0.0 {
            v.scroll_y = (v.scroll_y - delta.y).clamp(0.0, (content_h - grid.height()).max(0.0));
        }
    }
    v.scroll_y = v
        .scroll_y
        .clamp(0.0, (128.0 * v.key_h - grid.height()).max(0.0));
    let content_w = ((len_beats + 2.0) * v.beat_px).max(grid.width());
    let content_h = 128.0 * v.key_h;
    {
        let gs = ui.painter_at(Rect::from_min_max(hbar.min, vbar.max));
        gs.rect_filled(hbar, 0.0, Color32::from_gray(0x2a));
        gs.rect_filled(vbar, 0.0, Color32::from_gray(0x2a));
        let tw = hbar.width().max(0.0);
        let thumb_w = thumb_len(tw, grid.width(), content_w);
        let max_x = (content_w - grid.width()).max(1.0);
        let thumb_x = hbar.left() + (tw - thumb_w) * (v.scroll_x / max_x).clamp(0.0, 1.0);
        let thumb = Rect::from_min_size(
            pos2(thumb_x, hbar.top() + 2.0),
            vec2(thumb_w, (hbar.height() - 4.0).max(0.0)),
        );
        let r = ui.interact(thumb, id("hthumb"), Sense::drag());
        if r.dragged() {
            if is_running && r.drag_delta().x != 0.0 {
                v.catch_playhead = false;
            }
            v.scroll_x += r.drag_delta().x * max_x / (tw - thumb_w).max(1.0);
        }
        gs.rect_filled(
            thumb,
            4.0,
            Color32::from_gray(if r.hovered() || r.dragged() {
                0x88
            } else {
                0x66
            }),
        );

        let th = vbar.height().max(0.0);
        let thumb_h = thumb_len(th, grid.height(), content_h);
        let max_y = (content_h - grid.height()).max(1.0);
        let thumb_y = vbar.top() + (th - thumb_h) * (v.scroll_y / max_y).clamp(0.0, 1.0);
        let thumb = Rect::from_min_size(
            pos2(vbar.left() + 2.0, thumb_y),
            vec2((vbar.width() - 4.0).max(0.0), thumb_h),
        );
        let r = ui.interact(thumb, id("vthumb"), Sense::drag());
        if r.dragged() {
            v.scroll_y += r.drag_delta().y * max_y / (th - thumb_h).max(1.0);
        }
        gs.rect_filled(
            thumb,
            4.0,
            Color32::from_gray(if r.hovered() || r.dragged() {
                0x88
            } else {
                0x66
            }),
        );
    }
    // While the transport plays or records, the view follows the playhead when Catch is active.
    if (v.catch_jump || (v.catch_playhead && is_running))
        && (0.0..=f64::from(len_beats)).contains(&position)
    {
        v.scroll_x = follow_scroll(v.scroll_x, grid.width(), position as f32 * v.beat_px);
    }
    v.catch_jump = false;
    v.scroll_y = v.scroll_y.clamp(0.0, (content_h - grid.height()).max(0.0));
    v.scroll_x = v.scroll_x.clamp(0.0, (content_w - grid.width()).max(0.0));
    let (beat_px, key_h, scroll_x, scroll_y) = (v.beat_px, v.key_h, v.scroll_x, v.scroll_y);
    let x_of = |beat: f32| grid.left() + beat * beat_px - scroll_x;
    let y_of = |pitch: i32| grid.top() + (127 - pitch) as f32 * key_h - scroll_y;
    let beat_at = |x: f32| (x - grid.left() + scroll_x) / beat_px;
    let pitch_at =
        |y: f32| (127 - ((y - grid.top() + scroll_y) / key_h).floor() as i32).clamp(0, 127);
    let snap = NoteGrid {
        sigs: sigs.as_ref(),
        settings: s.tracks.grid,
        mode: s.tracks.snap,
        beat_px,
        origin,
    };
    let ruler_painter = ui.painter_at(ruler);
    let bars = crate::ruler_marks::BarLayout::new(
        snap.sigs,
        origin + f64::from(scroll_x / beat_px),
        origin + f64::from((scroll_x + grid.width()) / beat_px),
        beat_px,
        &|text, size| {
            ruler_painter
                .layout_no_wrap(text.to_owned(), FontId::proportional(size), TEXT)
                .size()
                .x
        },
    );

    // Ruler interaction: click & drag scrubs playhead with snapping (or free-scrub with Alt)
    let ruler_resp = ui.interact(ruler, id("piano_ruler"), Sense::click_and_drag());
    if ruler_resp.hovered() || ruler_resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
    }
    if ruler_resp.drag_started() {
        crate::tracks_area::begin_playhead_drag(p);
    }
    if ruler_resp.clicked() || ruler_resp.dragged() {
        if let Some(pt) = ruler_resp.interact_pointer_pos() {
            let raw = beat_at(pt.x);
            let alt = ui.input(|i| i.modifiers.alt);
            let scrub_beat =
                (origin + f64::from(if alt { raw } else { snap.nearest(raw) })).max(0.0);
            if ruler_resp.dragged() {
                crate::tracks_area::update_playhead_drag(p, scrub_beat);
            } else {
                p.position_beats = scrub_beat;
            }
            v.dirty = true;
        }
    }
    if ruler_resp.drag_stopped()
        || (p.is_playhead_dragging && !ui.input(|i| i.pointer.primary_down()))
    {
        crate::tracks_area::end_playhead_drag(p);
    }

    // ---- Grid background
    let gg = ui.painter_at(grid);
    gg.rect_filled(grid, 0.0, ROW_WHITE);
    let top_pitch = pitch_at(grid.top());
    let bottom_pitch = pitch_at(grid.bottom());
    for pitch in bottom_pitch..=top_pitch {
        let y = y_of(pitch);
        let row = Rect::from_min_size(pos2(grid.left(), y), vec2(grid.width(), key_h));
        gg.rect_filled(
            row,
            0.0,
            if is_black(pitch) {
                ROW_BLACK
            } else {
                ROW_WHITE
            },
        );
        if pitch % 12 == 0 {
            gg.line_segment(
                [row.left_bottom(), row.right_bottom()],
                Stroke::new(1.0, Color32::from_gray(0x44)),
            );
        }
    }
    for bar in &bars.grid_bars {
        if bars.has_subdivisions() {
            for beat in snap.visual_subdivisions(bar) {
                let x = x_of((beat - origin) as f32);
                gg.vline(x, grid.y_range(), Stroke::new(1.0, theme::active_tokens().grid_line));
            }
        }
        gg.vline(
            x_of((bar.start - origin) as f32),
            grid.y_range(),
            if bars.is_ruler_bar(bar.bar0) {
                theme::BORDER_STROKE
            } else {
                Stroke::new(1.0, theme::active_tokens().grid_line)
            },
        );
    }
    // Outside the region: dim.
    let (rx0, rx1) = (x_of(0.0), x_of(len_beats));
    if rx0 > grid.left() {
        gg.rect_filled(
            Rect::from_min_max(grid.min, pos2(rx0.min(grid.right()), grid.bottom())),
            0.0,
            Color32::from_black_alpha(70),
        );
    }
    if rx1 < grid.right() {
        gg.rect_filled(
            Rect::from_min_max(pos2(rx1.max(grid.left()), grid.top()), grid.max),
            0.0,
            Color32::from_black_alpha(70),
        );
    }

    // ---- Piano keys: press to play, drag to glissando
    let kresp = ui.interact(keys, id("keys"), Sense::click_and_drag());
    if kresp.is_pointer_button_down_on() {
        if let Some(pt) = kresp.interact_pointer_pos() {
            audition(
                &mut s.audition,
                &mut v.held,
                Some(pitch_at(pt.y) as u8),
                100,
                track_u8,
            );
            v.release_at = None;
        }
    }

    // ---- Interaction
    let resp = ui.interact(grid, id("grid"), Sense::click_and_drag());
    let shift = ui.input(|i| i.modifiers.shift);
    let alt = ui.input(|i| i.modifiers.alt);
    let edge_beats = (6.0 / beat_px).max(0.04);
    let notes = &mut p.tracks[ti].regions[ri].notes;
    // Right-click deletes the note under the pointer.
    let (secondary, hover, down_now) = ui.input(|i| {
        (
            i.pointer.button_pressed(egui::PointerButton::Secondary),
            i.pointer.hover_pos(),
            i.pointer.primary_down(),
        )
    });
    if let Some(pt) = hover.filter(|pt| grid.contains(*pt) && resp.hovered()) {
        let (beat, pitch) = (beat_at(pt.x), pitch_at(pt.y));
        let over_note = note_edit::hit_note_edges(notes, beat, pitch as u8, edge_beats);
        if let Some((_, zone)) = &over_note {
            if matches!(zone, NoteHitZone::LeftEdge | NoteHitZone::RightEdge)
                || matches!(v.drag, Drag::ResizeRight { .. } | Drag::ResizeLeft { .. })
            {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
            }
        } else if matches!(v.drag, Drag::ResizeRight { .. } | Drag::ResizeLeft { .. }) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
        }
        if secondary {
            if let Some((i, _)) = over_note {
                notes.remove(i);
                v.selected.clear();
                v.dirty = true;
            }
        }
    }
    if resp.drag_started_by(egui::PointerButton::Primary) && !matches!(v.drag, Drag::Create { .. })
    {
        let origin = ui.input(|i| i.pointer.press_origin());
        if let Some(pt) = origin.or(resp.interact_pointer_pos()) {
            let (beat, pitch) = (beat_at(pt.x), pitch_at(pt.y));
            match note_edit::hit_note_edges(notes, beat, pitch as u8, edge_beats) {
                Some((i, zone)) => {
                    audition(
                        &mut s.audition,
                        &mut v.held,
                        Some(notes[i].pitch),
                        notes[i].vel,
                        track_u8,
                    );
                    v.release_at = None;
                    if !v.selected.contains(&i) {
                        if shift {
                            v.selected.push(i);
                        } else {
                            v.selected = vec![i];
                        }
                    }
                    match zone {
                        NoteHitZone::RightEdge => {
                            v.drag = Drag::ResizeRight {
                                anchor_beat: beat,
                                end: notes[i].start + notes[i].len,
                                orig: v.selected.iter().map(|&k| (k, notes[k].len)).collect(),
                            };
                        }
                        NoteHitZone::LeftEdge => {
                            v.drag = Drag::ResizeLeft {
                                anchor_beat: beat,
                                start: notes[i].start,
                                orig: v
                                    .selected
                                    .iter()
                                    .map(|&k| (k, notes[k].start, notes[k].len))
                                    .collect(),
                            };
                        }
                        NoteHitZone::Body => {
                            let start = notes[i].start;
                            let mut primary = i;
                            // If Alt is held, duplicate selected notes before moving
                            if alt {
                                let mut new_indices = Vec::new();
                                for &k in &v.selected {
                                    let copy = notes[k].clone();
                                    notes.push(copy);
                                    if k == i {
                                        primary = notes.len() - 1;
                                    }
                                    new_indices.push(notes.len() - 1);
                                }
                                v.selected = new_indices;
                            }
                            v.drag = Drag::Move {
                                anchor_beat: beat,
                                anchor_pitch: pitch,
                                primary,
                                start,
                                orig: v
                                    .selected
                                    .iter()
                                    .map(|&k| (k, notes[k].start, notes[k].pitch))
                                    .collect(),
                            };
                        }
                    }
                }
                None => {
                    if let Some(n) = pencil_note(v, snap, beat, pitch, len_beats).filter(|_| !shift)
                    {
                        let index = notes.len();
                        notes.push(n);
                        v.selected = vec![index];
                        v.drag = Drag::Create { index };
                        audition(&mut s.audition, &mut v.held, Some(n.pitch), n.vel, track_u8);
                        v.release_at = None;
                        v.dirty = true;
                    } else {
                        if !shift {
                            v.selected.clear();
                        }
                        v.drag = Drag::Marquee { from: pt };
                    }
                }
            }
        }
    }
    if resp.dragged_by(egui::PointerButton::Primary) {
        if let Some(pt) = resp.interact_pointer_pos() {
            let (beat, pitch) = (beat_at(pt.x), pitch_at(pt.y));
            match &v.drag {
                Drag::Move {
                    anchor_beat,
                    anchor_pitch,
                    start,
                    orig,
                    primary,
                } => {
                    let min_start = orig.iter().map(|note| note.1).fold(f32::INFINITY, f32::min);
                    let delta = snap
                        .drag_delta(*start, beat - anchor_beat, v.snap_relative)
                        .max(-min_start);
                    let dp = pitch - anchor_pitch;
                    for &(i, start, pc) in orig {
                        notes[i].start = start + delta;
                        notes[i].pitch = (pc as i32 + dp).clamp(0, 127) as u8;
                    }
                    let n = &notes[*primary];
                    audition(&mut s.audition, &mut v.held, Some(n.pitch), n.vel, track_u8);
                }
                Drag::ResizeRight {
                    anchor_beat,
                    end,
                    orig,
                } => {
                    let delta = snap.drag_delta(*end, beat - anchor_beat, v.snap_relative);
                    for &(i, len) in orig {
                        notes[i].len = (len + delta).max(MIN_NOTE.min(len));
                    }
                }
                Drag::ResizeLeft {
                    anchor_beat,
                    start,
                    orig,
                } => {
                    let delta = snap.drag_delta(*start, beat - anchor_beat, v.snap_relative);
                    for &(i, start, len) in orig {
                        let end = start + len;
                        let new_start =
                            (start + delta).clamp(0.0, (end - MIN_NOTE.min(len)).max(0.0));
                        notes[i].start = new_start;
                        notes[i].len = end - new_start;
                    }
                }
                Drag::Marquee { from } => {
                    let (b0, p0) = (beat_at(from.x), pitch_at(from.y));
                    v.selected = note_edit::marquee(notes, b0, beat, p0 as u8, pitch as u8);
                }
                Drag::Create { index } => {
                    if let Some(n) = notes.get_mut(*index) {
                        let end = snap.nearest(beat).min(len_beats);
                        let shortest = if snap.settings.free(snap.mode) {
                            MIN_NOTE
                        } else {
                            (snap.next(n.start).min(len_beats) - n.start).max(MIN_NOTE)
                        };
                        n.len = (end - n.start).max(shortest);
                    }
                }
                Drag::None => {}
            }
        }
    }
    if resp.drag_stopped() {
        if matches!(
            v.drag,
            Drag::Move { .. }
                | Drag::ResizeRight { .. }
                | Drag::ResizeLeft { .. }
                | Drag::Create { .. }
        ) {
            v.dirty = true;
        }
        v.drag = Drag::None;
    }
    if resp.clicked() && !down_now {
        if let Some(pt) = resp.interact_pointer_pos() {
            match note_edit::hit_note(notes, beat_at(pt.x), pitch_at(pt.y) as u8, 0.0) {
                Some((i, _)) if shift => {
                    if let Some(k) = v.selected.iter().position(|x| *x == i) {
                        v.selected.remove(k);
                    } else {
                        v.selected.push(i);
                    }
                }
                Some((i, _)) => {
                    v.selected = vec![i];
                    audition(
                        &mut s.audition,
                        &mut v.held,
                        Some(notes[i].pitch),
                        notes[i].vel,
                        track_u8,
                    );
                    v.release_at = Some(now + 0.25);
                }
                None if !shift => {
                    let (beat, pitch) = (beat_at(pt.x), pitch_at(pt.y));
                    if let Some(n) = pencil_note(v, snap, beat, pitch, len_beats) {
                        notes.push(n);
                        v.selected = vec![notes.len() - 1];
                        audition(&mut s.audition, &mut v.held, Some(n.pitch), n.vel, track_u8);
                        v.release_at = Some(now + 0.25);
                        v.dirty = true;
                    } else {
                        v.selected.clear();
                    }
                }
                None => {}
            }
        }
    }
    // ---- Velocity lane (FL Studio style): drag a stem up or down to set that note's velocity.
    let vresp = (v.lane == Lane::Velocity)
        .then(|| ui.interact(vel_rect, id("vel_lane"), Sense::click_and_drag()));
    if let Some(vresp) = vresp.filter(|r| {
        r.drag_started_by(egui::PointerButton::Primary)
            || (r.clicked() && ui.input(|i| i.pointer.primary_clicked()))
    }) {
        let origin = ui.input(|i| i.pointer.press_origin());
        if let Some(pt) = origin.or(vresp.interact_pointer_pos()) {
            let near = |n: &Note| (x_of(n.start) - pt.x).abs();
            let best = notes
                .iter()
                .enumerate()
                .filter(|(_, n)| near(n) <= 7.0)
                .min_by(|a, b| near(a.1).total_cmp(&near(b.1)))
                .map(|(i, _)| i);
            v.vel_drag = best;
            if let Some(i) = best {
                if !v.selected.contains(&i) {
                    v.selected = vec![i];
                }
            }
        }
    }
    if let Some(i) = v.vel_drag {
        match (down_now, hover) {
            (true, Some(pt)) => {
                let nv = (((vel_rect.bottom() - pt.y) / vel_rect.height()) * 127.0)
                    .round()
                    .clamp(1.0, 127.0) as i32;
                if let Some(cur) = notes.get(i).map(|n| n.vel as i32) {
                    let delta = nv - cur;
                    let targets = if v.selected.contains(&i) {
                        v.selected.clone()
                    } else {
                        vec![i]
                    };
                    for k in targets {
                        if let Some(n) = notes.get_mut(k) {
                            n.vel = (n.vel as i32 + delta).clamp(1, 127) as u8;
                        }
                    }
                    v.dirty = true;
                }
            }
            (true, None) => {}
            (false, _) => v.vel_drag = None,
        }
    }

    // ---- Keyboard (only while the pointer is over the editor)
    if hovered && !ui.ctx().egui_wants_keyboard_input() {
        let (del, all, q, audition_direction, nudge) = ui.input_mut(|i| {
            let modifiers = i.modifiers;
            let arrows = [
                Key::ArrowUp,
                Key::ArrowDown,
                Key::ArrowLeft,
                Key::ArrowRight,
            ];
            let [up, down, left, right] = if modifiers.is_none()
                || (modifiers.alt && !modifiers.command && !modifiers.ctrl)
            {
                arrows.map(|key| i.consume_key(modifiers, key))
            } else {
                [false; 4]
            };
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                i.modifiers.command && i.key_pressed(Key::A),
                !i.modifiers.command && i.key_pressed(Key::Q),
                if modifiers.is_none() && (right || up) {
                    Some(true)
                } else if modifiers.is_none() && (left || down) {
                    Some(false)
                } else {
                    None
                },
                modifiers.alt.then_some((
                    (up as i32 - down as i32) * if modifiers.shift { 12 } else { 1 },
                    right as i32 - left as i32,
                )),
            )
        });
        if ui.input(|i| i.key_pressed(Key::P) && !i.modifiers.command) {
            v.tool = Tool::Pencil;
        }
        if ui.input(|i| i.key_pressed(Key::Escape)) {
            v.tool = Tool::Pointer;
        }
        act.delete |= del;
        act.select_all |= all;
        act.quantize |= q;
        if let Some(forward) = audition_direction {
            if let Some(i) = audition_step(notes, v.selected.last().copied(), forward) {
                let n = &notes[i];
                v.selected = vec![i];
                audition(&mut s.audition, &mut v.held, None, 0, track_u8);
                audition(&mut s.audition, &mut v.held, Some(n.pitch), n.vel, track_u8);
                v.release_at = Some(now + 0.25);
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(250));
            }
        } else if let Some((pitch_delta, time_delta)) = nudge {
            if (pitch_delta != 0 || time_delta != 0) && !v.selected.is_empty() {
                for &i in &v.selected {
                    let n = &mut notes[i];
                    n.pitch = (i32::from(n.pitch) + pitch_delta).clamp(0, 127) as u8;
                    if time_delta != 0 {
                        let at = origin + f64::from(n.start);
                        let step = snap.step(snap.sigs.bar_len_at(at), snap.sigs.beat_unit_at(at));
                        n.start = (n.start
                            + snap.drag_delta(
                                n.start,
                                time_delta as f32 * step as f32,
                                v.snap_relative,
                            ))
                        .max(0.0);
                    }
                }
                v.dirty = true;
            }
        }
    }
    if act.select_all {
        v.selected = (0..notes.len()).collect();
    }

    // ---- Inspector (left): quantize, scale quantize, velocity
    let gi = ui.painter_at(insp);
    gi.rect_filled(insp, 0.0, crate::theme::active_tokens().chrome_bg);
    gi.line_segment(
        [insp.right_top(), insp.right_bottom()],
        Stroke::new(1.0, Color32::from_gray(0x24)),
    );
    let ix = insp.left() + 12.0;
    let iw = insp.width() - 24.0;
    let mut y = insp.top() + 10.0;
    let n_sel = v.selected.len();
    // Region header: icon, name and track, like Logic's MIDI region inspector.
    let icon = Rect::from_min_size(pos2(ix, y - 2.0), vec2(26.0, 22.0));
    crate::track_icons::draw_icon(&gi, icon, crate::track_icons::IconKind::Note);
    let font = FontId::proportional(12.0);
    let name = crate::mixer::elide(&gi, &region_name, &font, iw - 70.0);
    gi.text(
        pos2(insp.center().x, y + 2.0),
        Align2::CENTER_CENTER,
        name,
        font,
        TEXT,
    );
    let font = FontId::proportional(10.0);
    let sub = crate::mixer::elide(&gi, &trf("on Track {}", &[&track_name]), &font, iw - 70.0);
    gi.text(
        pos2(insp.center().x, y + 16.0),
        Align2::CENTER_CENTER,
        sub,
        font,
        TEXT_DIM,
    );
    let box_r = Rect::from_min_size(pos2(ix + iw - 24.0, y), vec2(24.0, 18.0));
    gi.rect_filled(box_r, 3.0, Color32::from_gray(0x4a));
    gi.rect_stroke(
        Rect::from_center_size(box_r.center(), vec2(10.0, 8.0)),
        1.5,
        Stroke::new(1.0, Color32::from_gray(0xc0)),
        StrokeKind::Inside,
    );
    y += 46.0;

    gi.text(
        pos2(ix, y),
        Align2::LEFT_TOP,
        tr("Time Quantize (classic)"),
        FontId::proportional(11.5),
        TEXT_DIM,
    );
    y += 18.0;
    let grid_r = Rect::from_min_size(pos2(ix, y), vec2(iw - 38.0, 20.0));
    let gresp = popup_button(ui, &gi, grid_r, id("grid_popup"), tr(GRIDS[v.grid].0));
    egui::Popup::menu(&gresp).show(|ui| {
        for (i, (label, _)) in GRIDS.iter().enumerate() {
            if ui.selectable_label(v.grid == i, tr(label)).clicked() {
                v.grid = i;
                ui.close();
            }
        }
    });
    if small_q(
        ui,
        &gi,
        Rect::from_min_size(pos2(ix + iw - 30.0, y), vec2(30.0, 20.0)),
        "time",
        true,
    ) {
        act.quantize = true;
    }
    y += 34.0;
    for (label, key, value) in [
        (tr("Strength"), "strength", &mut v.strength),
        (tr("Swing"), "swing", &mut v.swing),
    ] {
        gi.text(
            pos2(ix, y),
            Align2::LEFT_TOP,
            label,
            FontId::proportional(11.5),
            TEXT_DIM,
        );
        gi.text(
            pos2(ix + iw, y),
            Align2::RIGHT_TOP,
            format!("{}", (*value * 100.0).round() as i32),
            FontId::proportional(11.5),
            TEXT,
        );
        y += 18.0;
        let r = Rect::from_min_size(pos2(ix, y), vec2(iw, 14.0));
        if let Some(n) = slider_h(ui, &gi, r, id(key), *value, true) {
            *value = n;
        }
        y += 28.0;
    }
    gi.line_segment(
        [
            pos2(insp.left() + 6.0, y - 8.0),
            pos2(insp.right() - 6.0, y - 8.0),
        ],
        Stroke::new(1.0, Color32::from_gray(0x2c)),
    );
    y += 4.0;

    gi.text(
        pos2(ix, y),
        Align2::LEFT_TOP,
        tr("Scale Quantize"),
        FontId::proportional(11.5),
        TEXT_DIM,
    );
    y += 18.0;
    let root_r = Rect::from_min_size(pos2(ix, y), vec2(70.0, 20.0));
    let root_text = v.scale_root.map_or(tr("Off"), |r| ROOTS[r as usize]);
    let rresp = popup_button(ui, &gi, root_r, id("root_popup"), root_text);
    egui::Popup::menu(&rresp).show(|ui| {
        if ui
            .selectable_label(v.scale_root.is_none(), tr("Off"))
            .clicked()
        {
            v.scale_root = None;
            ui.close();
        }
        for (i, r) in ROOTS.iter().enumerate() {
            if ui
                .selectable_label(v.scale_root == Some(i as u8), *r)
                .clicked()
            {
                v.scale_root = Some(i as u8);
                ui.close();
            }
        }
    });
    let mode_r = Rect::from_min_size(pos2(ix + 76.0, y), vec2(iw - 76.0 - 38.0, 20.0));
    let mresp = popup_button(ui, &gi, mode_r, id("mode_popup"), tr(MODES[v.scale_mode].0));
    egui::Popup::menu(&mresp).show(|ui| {
        for (i, (label, _)) in MODES.iter().enumerate() {
            if ui.selectable_label(v.scale_mode == i, tr(label)).clicked() {
                v.scale_mode = i;
                ui.close();
            }
        }
    });
    if small_q(
        ui,
        &gi,
        Rect::from_min_size(pos2(ix + iw - 30.0, y), vec2(30.0, 20.0)),
        "scale",
        v.scale_root.is_some(),
    ) {
        act.scale = true;
    }
    y += 28.0;
    gi.line_segment(
        [
            pos2(insp.left() + 6.0, y - 8.0),
            pos2(insp.right() - 6.0, y - 8.0),
        ],
        Stroke::new(1.0, Color32::from_gray(0x2c)),
    );

    // Velocity of the selection (average), or the velocity for new notes.
    let vel = if n_sel == 0 {
        v.new_velocity as f32
    } else {
        v.selected.iter().map(|&i| notes[i].vel as f32).sum::<f32>() / n_sel as f32
    };
    gi.text(
        pos2(ix, y),
        Align2::LEFT_TOP,
        tr("Velocity"),
        FontId::proportional(11.5),
        TEXT_DIM,
    );
    gi.text(
        pos2(ix + iw, y),
        Align2::RIGHT_TOP,
        format!("{}", vel.round() as i32),
        FontId::proportional(11.5),
        TEXT,
    );
    y += 18.0;
    if let Some(n) = slider_h(
        ui,
        &gi,
        Rect::from_min_size(pos2(ix, y), vec2(iw, 14.0)),
        id("velocity"),
        vel / 127.0,
        true,
    ) {
        let new = (n * 127.0).round().clamp(1.0, 127.0) as u8;
        if n_sel == 0 {
            v.new_velocity = new;
        } else {
            let d = new as i32 - vel.round() as i32;
            for &i in &v.selected {
                notes[i].vel = (notes[i].vel as i32 + d).clamp(1, 127) as u8;
            }
            v.dirty = true;
        }
    }

    // Automation / MIDI: what the lane under the notes shows (Note Velocity).
    let ay = insp.bottom() - 92.0;
    if ay > y + 24.0 {
        gi.text(
            pos2(ix, ay),
            Align2::LEFT_TOP,
            tr("Automation/MIDI"),
            FontId::proportional(11.5),
            TEXT_DIM,
        );
        let power = Rect::from_min_size(pos2(ix, ay + 18.0), vec2(26.0, 20.0));
        gi.rect_filled(power, 3.0, Color32::from_rgb(0x2a, 0x5a, 0xb0));
        gi.circle_stroke(power.center(), 5.0, Stroke::new(1.3, Color32::WHITE));
        let region_btn =
            Rect::from_min_size(pos2(ix + 28.0, ay + 18.0), vec2(iw - 28.0 - 34.0, 20.0));
        gi.rect_filled(region_btn, 0.0, theme::accent());
        gi.text(
            region_btn.center(),
            Align2::CENTER_CENTER,
            tr("Region"),
            FontId::proportional(11.5),
            Color32::WHITE,
        );
        let curve = Rect::from_min_size(pos2(ix + iw - 30.0, ay + 18.0), vec2(30.0, 20.0));
        gi.rect_filled(curve, 3.0, Color32::from_gray(0x4a));
        let box_r = Rect::from_min_size(pos2(ix, ay + 42.0), vec2(iw, 44.0));
        gi.rect_filled(box_r, 3.0, Color32::from_gray(0x30));
        gi.text(
            pos2(box_r.center().x, box_r.top() + 10.0),
            Align2::CENTER_CENTER,
            tr("Note Velocity"),
            FontId::proportional(11.5),
            Color32::from_rgb(0x4c, 0xe0, 0x4c),
        );
    }

    // ---- Apply toolbar/inspector actions
    let targets: Vec<usize> = if v.selected.is_empty() {
        (0..notes.len()).collect()
    } else {
        v.selected.clone()
    };
    if act.quantize {
        note_edit::quantize(notes, &targets, GRIDS[v.grid].1, v.strength, v.swing);
        v.dirty = true;
    }
    if act.scale {
        if let Some(root) = v.scale_root {
            note_edit::scale_quantize(notes, &targets, root, MODES[v.scale_mode].1);
            v.dirty = true;
        }
    }
    if act.delete && !v.selected.is_empty() {
        let mut sel = std::mem::take(&mut v.selected);
        sel.sort_unstable_by(|a, b| b.cmp(a));
        for i in sel {
            if i < notes.len() {
                notes.remove(i);
            }
        }
        v.dirty = true;
    }

    // ---- Draw keys, notes, ruler, playhead (after edits so they show immediately)
    let notes = &p.tracks[ti].regions[ri].notes;
    let gk = ui.painter_at(keys);
    gk.rect_filled(keys, 0.0, Color32::from_gray(0x20));
    for pitch in bottom_pitch..=top_pitch {
        let y = y_of(pitch);
        let row = Rect::from_min_size(pos2(keys.left(), y), vec2(KEYS_W, key_h));
        if is_black(pitch) {
            gk.rect_filled(
                Rect::from_min_size(row.min, vec2(KEYS_W * 0.62, key_h)),
                0.0,
                Color32::from_gray(0x14),
            );
            gk.rect_filled(
                Rect::from_min_max(pos2(row.left() + KEYS_W * 0.62, row.top()), row.max),
                0.0,
                Color32::from_gray(0xe2),
            );
        } else {
            gk.rect_filled(row, 0.0, Color32::from_gray(0xee));
            gk.line_segment(
                [row.left_bottom(), row.right_bottom()],
                Stroke::new(1.0, Color32::from_gray(0x9a)),
            );
        }
        if let Some(root) = v.scale_root {
            let offsets = MODES.get(v.scale_mode).map_or(MODES[0].1, |m| m.1);
            let pc = (pitch - root as i32).rem_euclid(12) as u8;
            if offsets.contains(&pc) {
                gk.circle_filled(
                    pos2(keys.right() - 4.0, row.center().y),
                    2.0,
                    Color32::from_rgb(0x3b, 0x82, 0xf6),
                );
            }
        }
        if v.held == Some(pitch as u8) {
            let held = theme::selection();
            gk.rect_filled(
                row,
                0.0,
                Color32::from_rgba_unmultiplied(held.r(), held.g(), held.b(), 200),
            );
        }
        if pitch % 12 == 0 || s.app_settings.piano_key_names {
            let black = is_black(pitch);
            let inset = if black { KEYS_W * 0.38 + 4.0 } else { 8.0 };
            gk.text(
                pos2(keys.right() - inset, y + key_h / 2.0),
                Align2::RIGHT_CENTER,
                key_label(pitch, s.app_settings.display_middle_c),
                FontId::proportional(key_h.clamp(6.0, 10.0)),
                if black || v.held == Some(pitch as u8) {
                    theme::TEXT
                } else {
                    theme::INK
                },
            );
        }
    }
    let show_expression = crate::website_shots::is_scene(ui.ctx(), "retro");
    for (i, n) in notes.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(x_of(n.start), y_of(n.pitch as i32) + 1.0),
            vec2((n.len * beat_px).max(3.0), key_h - 2.0),
        );
        if r.right() < grid.left()
            || r.left() > grid.right()
            || r.bottom() < grid.top()
            || r.top() > grid.bottom()
        {
            continue;
        }
        let selected = v.selected.contains(&i);
        // Logic draws a note with a light edge of its velocity colour around a deeper body.
        let color = if n.mute || n.start < 0.0 || n.start >= len_beats {
            Color32::from_gray(0x44)
        } else {
            velocity_color(n.vel)
        };
        let (fill, edge) = if selected {
            (NOTE_SEL, Color32::WHITE)
        } else {
            (
                color.lerp_to_gamma(Color32::from_gray(0x80), 0.3),
                color.lerp_to_gamma(Color32::WHITE, 0.65),
            )
        };
        gg.rect_filled(r, 1.5, fill);
        gg.rect_stroke(r, 1.5, Stroke::new(1.0, edge), StrokeKind::Inside);
        if show_expression && !n.expression.is_empty() {
            let [pitch, slide, _] = n.expression.points();
            let rect = r.shrink2(vec2(2.0, 1.0));
            for (points, color, range) in [
                (pitch, theme::active_tokens().canvas_bg, -135.0..=160.0),
                (slide, theme::ACCENT_CYAN, 0.0..=127.0),
            ] {
                let curve = points
                    .into_iter()
                    .enumerate()
                    .map(|(i, value)| {
                        pos2(
                            egui::lerp(rect.x_range(), i as f32 / 3.0),
                            egui::lerp(
                                rect.bottom()..=rect.top(),
                                egui::remap_clamp(value as f32, range.clone(), 0.0..=1.0),
                            ),
                        )
                    })
                    .collect();
                gg.add(egui::Shape::line(curve, Stroke::new(0.95, color)));
            }
        }
    }
    if let Drag::Move { primary, .. } = v.drag {
        if let (Some(note), Some(pointer)) = (notes.get(primary), hover) {
            let galley = gg.layout_no_wrap(
                key_label(i32::from(note.pitch), s.app_settings.display_middle_c),
                FontId::proportional(12.0),
                theme::TEXT,
            );
            let size = galley.size() + vec2(12.0, 6.0);
            let pos = (pointer + vec2(12.0, 12.0))
                .min(grid.max - size)
                .max(grid.min);
            let tag = Rect::from_min_size(pos, size);
            gg.rect(
                tag,
                4,
                theme::active_tokens().chrome_bg,
                theme::BORDER_STROKE,
                StrokeKind::Inside,
            );
            gg.galley(pos + vec2(6.0, 3.0), galley, theme::TEXT);
        }
    }
    if let Drag::Marquee { from } = &v.drag {
        if let Some(now) = ui.input(|i| i.pointer.hover_pos()) {
            let r = Rect::from_two_pos(*from, now);
            gg.rect_filled(r, 0.0, Color32::from_white_alpha(22));
            gg.rect_stroke(
                r,
                0.0,
                Stroke::new(1.0, Color32::from_white_alpha(150)),
                StrokeKind::Inside,
            );
        }
    }

    if let Some(axis) = v.lane.axis() {
        let panel = Rect::from_min_max(vel_label.min, vel_rect.max);
        let painter = ui.painter_at(panel);
        painter.rect_filled(panel, 0.0, theme::active_tokens().well_bg);
        painter.text(
            panel.left_top() + vec2(8.0, 3.0),
            Align2::LEFT_TOP,
            v.lane.label(),
            FontId::proportional(11.0),
            theme::TEXT,
        );
        let curve = Rect::from_min_max(panel.min + vec2(4.0, 18.0), panel.max - vec2(4.0, 4.0));
        let note = match v.selected.as_slice() {
            [index] => p.tracks[ti].regions[ri]
                .notes
                .get_mut(*index)
                .map(|note| (*index, note)),
            _ => None,
        };
        if let Some((index, note)) = note {
            use prowave_engine::note_expression::NoteExpression;
            let mut points = note.expression.points();
            if crate::daw_knob::draw_curve(
                ui,
                id(("expression", ti, ri, index, axis)),
                curve,
                &mut points[axis],
                NoteExpression::RANGES[axis],
                NoteExpression::default().points()[axis][0],
            ) {
                note.expression = NoteExpression::new(points);
                v.dirty = true;
            }
        } else {
            painter.text(
                curve.center(),
                Align2::CENTER_CENTER,
                tr("Select one note to edit its expression"),
                FontId::proportional(11.0),
                theme::TEXT_MUTED,
            );
        }
    } else {
        // Velocity lane.
        let gv = ui.painter_at(Rect::from_min_max(vel_label.min, vel_rect.max));
        gv.rect_filled(vel_label, 0.0, Color32::from_gray(0x2c));
        gv.text(
            vel_label.center(),
            Align2::CENTER_CENTER,
            tr("Velocity"),
            FontId::proportional(10.5),
            TEXT_DIM,
        );
        gv.rect_filled(vel_rect, 0.0, ROW_WHITE);
        for f in [0.25f32, 0.5, 0.75] {
            let y = vel_rect.bottom() - f * vel_rect.height();
            gv.line_segment(
                [pos2(vel_rect.left(), y), pos2(vel_rect.right(), y)],
                Stroke::new(1.0, Color32::from_gray(0x36)),
            );
        }
        for bar in &bars.grid_bars {
            let bx = x_of((bar.start - origin) as f32);
            gv.line_segment(
                [pos2(bx, vel_rect.top()), pos2(bx, vel_rect.bottom())],
                Stroke::new(1.0, Color32::from_gray(0x44)),
            );
        }
        for (i, n) in p.tracks[ti].regions[ri].notes.iter().enumerate() {
            let x = x_of(n.start);
            if x < vel_rect.left() - 4.0 || x > vel_rect.right() + 4.0 {
                continue;
            }
            let top = vel_rect.bottom() - n.vel as f32 / 127.0 * (vel_rect.height() - 6.0);
            let col = if v.selected.contains(&i) {
                NOTE_SEL
            } else {
                theme::ACCENT_EMERALD.gamma_multiply(0.85)
            };
            let end = x_of(n.start + n.len);
            gv.line_segment(
                [pos2(x, top), pos2(end.max(x + 2.0), top)],
                Stroke::new(1.5, col),
            );
            gv.circle_filled(pos2(x, top), 2.5, theme::ACCENT_EMERALD);
        }
    }

    // Ruler (absolute bar numbers) and region strip.
    let gr = ui.painter_at(Rect::from_min_max(
        pos2(keys.left(), editor.top()),
        editor.max,
    ));
    gr.rect_filled(
        Rect::from_min_max(
            pos2(keys.left(), editor.top()),
            pos2(editor.right(), grid.top()),
        ),
        0.0,
        Color32::from_gray(0x1f),
    );
    // The part of the ruler over the region is gold, as in Logic.
    let ruler_gold = Color32::from_rgb(
        (region_color.r() as f32 * 0.66) as u8,
        (region_color.g() as f32 * 0.64) as u8,
        (region_color.b() as f32 * 0.64) as u8,
    );
    let gold = Rect::from_min_max(
        pos2(rx0.max(grid.left()), ruler.top()),
        pos2(rx1.min(grid.right()), ruler.bottom()),
    );
    if gold.width() > 0.0 {
        gr.rect_filled(gold, 0.0, ruler_gold);
    }
    for bar in bars.ruler_bars() {
        let x = x_of((bar.start - origin) as f32);
        ruler_painter.line_segment(
            [pos2(x, ruler.top() + 3.0), pos2(x, ruler.bottom())],
            Stroke::new(1.0, Color32::from_gray(0x78)),
        );
        ruler_painter.text(
            pos2(x + 3.0, ruler.top() + 4.0),
            Align2::LEFT_TOP,
            (bar.bar0 + 1).to_string(),
            FontId::proportional(11.0),
            TEXT,
        );
    }
    let strip = Rect::from_min_max(
        pos2(rx0.max(region_bar.left()), region_bar.top() + 1.0),
        pos2(rx1.min(region_bar.right()), region_bar.bottom()),
    );
    if strip.width() > 0.0 {
        gr.rect_filled(strip, 0.0, region_color);
        gr.rect_stroke(
            strip,
            0.0,
            Stroke::new(1.0, Color32::from_rgb(27, 21, 14)),
            StrokeKind::Inside,
        );
        gr.text(
            pos2(strip.left() + 6.0, strip.center().y),
            Align2::LEFT_CENTER,
            &region_name,
            FontId::proportional(10.5),
            Color32::from_gray(0x20),
        );
    }
    gr.line_segment(
        [
            pos2(keys.left(), grid.top()),
            pos2(editor.right(), grid.top()),
        ],
        Stroke::new(1.0, Color32::from_gray(0x20)),
    );
    let px = x_of(position as f32);
    if px >= grid.left() && px <= grid.right() {
        gg.line_segment(
            [pos2(px, grid.top()), pos2(px, grid.bottom())],
            Stroke::new(1.0, crate::tracks_area::playhead_colors(p.recording).0),
        );
        gr.add(Shape::convex_polygon(
            vec![
                pos2(px - 5.0, ruler.top() + 2.0),
                pos2(px + 5.0, ruler.top() + 2.0),
                pos2(px, ruler.top() + 10.0),
            ],
            crate::tracks_area::playhead_colors(p.recording).1,
            Stroke::NONE,
        ));
    }

    // Rebuild the engine song once per gesture, not on every frame of a drag.
    if v.dirty && !ui.input(|i| i.pointer.any_down()) {
        v.dirty = false;
        p.song_rev += 1;
    }
}

#[allow(dead_code)]
fn _reserved_i18n() {
    let _ = tr("Score");
    let _ = tr("Drummer Editor");
    let _ = tr("Save…");
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_test::Harness;

    #[test]
    fn catch_has_its_own_hit_target_after_the_tools() {
        use crate::i18n::{self, Lang};

        let previous = i18n::current();
        for (lang, width) in [(Lang::En, 950.0), (Lang::De, 800.0)] {
            i18n::set(lang);
            let mut h = Harness::new(width, 420.0);
            let mut p = Project::empty();
            let mut s = UiState::new();
            h.settle(|ui| show(ui, &mut p, &mut s));
            let rect = |key: &str| {
                h.ctx
                    .read_response(egui::Id::unique(("piano_toolbar", key.to_string())))
                    .unwrap()
                    .rect
            };
            let pencil = rect("tool_pencil");
            let catch = rect("catch");
            assert!(catch.left() - pencil.right() >= 6.0);
            assert!(rect("snap").left() > catch.right());

            h.click(pencil.right_center() - vec2(2.0, 0.0), |ui| {
                show(ui, &mut p, &mut s);
            });
            assert!(s.piano.tool == Tool::Pencil);
            assert!(s.piano.catch_playhead);
            h.click(catch.center(), |ui| show(ui, &mut p, &mut s));
            assert!(!s.piano.catch_playhead);
        }
        i18n::set(previous);
    }

    #[test]
    fn pointer_deselects_instead_of_adding_notes_to_blank_space() {
        let (mut p, mut s, mut h, ti) = roll();
        let pt = grid_rect(&h).left_center() + vec2(44.0, 0.0);
        h.click(pt, |ui| show(ui, &mut p, &mut s));
        assert!(p.tracks[ti].regions[0].notes.is_empty());
        h.time_passes(0.5);
        h.key(Key::P, |ui| show(ui, &mut p, &mut s));
        h.click(pt, |ui| show(ui, &mut p, &mut s));
        assert_eq!(p.tracks[ti].regions[0].notes.len(), 1);
        h.key(Key::Escape, |ui| show(ui, &mut p, &mut s));
        h.click(pt + vec2(0.0, 45.0), |ui| show(ui, &mut p, &mut s));
        assert_eq!(p.tracks[ti].regions[0].notes.len(), 1);
        assert!(s.piano.selected.is_empty());
    }

    #[test]
    fn dragging_off_grid_notes_obeys_the_project_bar_grid_and_snap_toggle() {
        for (snap_on, relative, expected) in
            [(true, false, 3.0), (true, true, 4.4), (false, false, 2.57)]
        {
            let (mut p, mut s, mut h, ti) = roll();
            let r = &mut p.tracks[ti].regions[0];
            r.start_bar = 1.25;
            r.len_bars = 3.0;
            r.notes.push(Note {
                start: 0.4,
                len: 0.5,
                pitch: 60,
                vel: 80,
                ..Note::default()
            });
            s.tracks.grid.on = snap_on;
            s.tracks.snap = Snap::Bar;
            s.piano.snap_relative = relative;
            h.settle(|ui| show(ui, &mut p, &mut s));
            let grid = grid_rect(&h);
            let v = &s.piano;
            let pt = grid.min + vec2(0.65 * v.beat_px - v.scroll_x, 67.5 * v.key_h - v.scroll_y);
            let dx = 2.17 * v.beat_px;
            h.drag(
                &[pt, pt + vec2(dx * 0.5, 0.0), pt + vec2(dx, 0.0)],
                egui::PointerButton::Primary,
                |ui| {
                    show(ui, &mut p, &mut s);
                },
            );
            let start = p.tracks[ti].regions[0].notes[0].start;
            assert!(
                (start - expected).abs() < 0.001,
                "Snap {snap_on}, relative {relative}: {start}"
            );
        }
    }

    #[test]
    fn arrows_audition_in_start_order_and_retrigger_the_same_pitch() {
        let (mut p, mut s, mut h, ti) = roll();
        let notes =
            [(2.0, 64, 100), (0.0, 60, 72), (1.0, 60, 84)].map(|(start, pitch, vel)| Note {
                start,
                pitch,
                vel,
                len: 0.5,
                ..Note::default()
            });
        p.tracks[ti].regions[0].notes = notes.to_vec();
        s.bottom = crate::Bottom::PianoRoll;
        let pt = grid_rect(&h).center();
        for (key, i, previous) in [
            (Key::ArrowRight, 1, None),
            (Key::ArrowRight, 2, Some(60)),
            (Key::ArrowUp, 0, Some(60)),
            (Key::ArrowLeft, 2, Some(64)),
        ] {
            h.frame(
                vec![
                    egui::Event::PointerMoved(pt),
                    egui::Event::Key {
                        key,
                        physical_key: None,
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                |ui| {
                    let ctx = ui.ctx().clone();
                    crate::key_commands::begin_frame(&ctx);
                    s.refresh_note_editor_focus(&ctx);
                    assert!(s.piano_focus);
                    crate::key_commands::handle(&ctx, &mut p, &mut s);
                    show(ui, &mut p, &mut s);
                },
            );
            assert_eq!(p.selected_track, ti);
            assert_eq!(s.piano.selected, [i]);
            let mut expected: Vec<_> = previous
                .into_iter()
                .map(|pitch| Audition::Off { pitch })
                .collect();
            expected.push(Audition::On {
                pitch: notes[i].pitch,
                vel: notes[i].vel,
                track: ti as u16,
            });
            assert_eq!(std::mem::take(&mut s.audition), expected);
        }
        assert_eq!(p.tracks[ti].regions[0].notes, notes);
    }

    fn roll() -> (Project, UiState, Harness, usize) {
        let mut p = Project::empty();
        let ti = p.add_track(TrackKind::Instrument);
        let ri = p.add_empty_region(ti, 1.0).unwrap();
        p.selected_track = ti;
        let mut s = UiState::new();
        s.tracks.select_only(ti, ri);
        let mut h = Harness::new(1160.0, 510.0);
        h.settle(|ui| show(ui, &mut p, &mut s));
        (p, s, h, ti)
    }

    fn grid_rect(h: &Harness) -> Rect {
        h.ctx.read_response(id("grid")).unwrap().rect
    }

    #[test]
    fn follow_keeps_the_view_while_the_playhead_is_visible() {
        // Visible range is [100, 500]; a playhead inside it changes nothing.
        assert_eq!(follow_scroll(100.0, 400.0, 300.0), 100.0);
        assert_eq!(follow_scroll(100.0, 400.0, 100.0), 100.0);
        assert_eq!(follow_scroll(100.0, 400.0, 500.0), 100.0);
    }

    #[test]
    fn follow_pages_forward_when_the_playhead_leaves_the_right_edge() {
        // Issue 150: once the playhead passes the visible range the view must page to it.
        let scroll = follow_scroll(100.0, 400.0, 900.0);
        assert_eq!(scroll, 900.0 - FOLLOW_MARGIN);
        // And the playhead is then on screen.
        assert!((scroll..=scroll + 400.0).contains(&900.0));
    }

    #[test]
    fn follow_pages_back_when_the_playhead_is_before_the_view() {
        // A loop back or a locate to the left.
        assert_eq!(
            follow_scroll(800.0, 400.0, 50.0),
            (50.0 - FOLLOW_MARGIN).max(0.0)
        );
        assert_eq!(follow_scroll(800.0, 400.0, 2.0), 0.0);
    }

    #[test]
    fn follow_ignores_a_non_finite_playhead() {
        assert_eq!(follow_scroll(120.0, 400.0, f32::NAN), 120.0);
        assert_eq!(follow_scroll(120.0, f32::INFINITY, 300.0), 120.0);
    }

    #[test]
    fn a_scrollbar_shorter_than_its_thumb_does_not_crash() {
        // The crash report: a 23 px scrollbar, thumb at least 24 px.
        assert_eq!(thumb_len(23.0, 100.0, 2000.0), 23.0);
        assert_eq!(thumb_len(0.0, 100.0, 2000.0), 0.0);
        assert_eq!(thumb_len(-5.0, 100.0, 2000.0), 0.0);
        // Normal sizes: proportional, with the minimum, never past the bar.
        assert_eq!(thumb_len(400.0, 100.0, 200.0), 200.0);
        assert_eq!(thumb_len(400.0, 1.0, 10_000.0), MIN_THUMB);
        assert_eq!(thumb_len(400.0, 500.0, 200.0), 400.0);
        // Nothing to scroll, or no size yet.
        assert_eq!(thumb_len(400.0, 0.0, 0.0), 400.0);
        assert_eq!(thumb_len(400.0, f32::NAN, 200.0), 400.0);
    }
}
