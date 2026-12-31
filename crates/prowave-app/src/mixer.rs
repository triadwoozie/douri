//! Mixer (Logic Pro: Mixer in the main window): local toolbar, row labels and channel strips
//! with Setting, Gain Reduction, EQ, Input, Audio FX, Sends, Output, Group, Automation, Pan,
//! dB readouts, fader with scale, stereo meter, M/S and the coloured name label.
//!
//! Works today: fader, pan, mute, solo (all reach the engine), real post-fader meters with
//! peak hold, strip selection, Single/Tracks/All, the strip-type filters, scrolling; the Audio
//! FX slots (pick an effect, open its window, bypass, reorder), the Gain Reduction meter and
//! the EQ curve, Sends to buses (with Sends on Faders) and the Aux strips that play them, and
//! the Automation modes (Read, Touch, Latch, Write) with the Automation editor. Groups are
//! drawn but not functional yet.
//!
//! [`channel_strip`] is also used by the Inspector's two strips.
use crate::i18n::{tr, trf};
use crate::model::{AutoMode, AutoTarget, Insert, Project, SendSlot, TrackKind, MAX_SENDS};
use crate::widgets::{back_chevron, menu_title, popup_button, stroke, todo_item, TEXT, TEXT_DIM};
use crate::{theme, UiState};
use egui::{
    pos2, vec2, Align2, Color32, CornerRadius, FontId, Painter, Pos2, Rect, Sense, Shape, Stroke,
    StrokeKind, Ui,
};
use std::collections::HashMap;

#[path = "hw_mixer.rs"]
pub(crate) mod hw_mixer;

const TOOLBAR_H: f32 = 30.0;
/// The buses the Output menu lists (Logic's 256 are in the project; the menu shows the first).
const MENU_BUSES: u16 = 32;
const LABEL_W: f32 = 96.0;
const GAP: f32 = 2.0;
/// The strip's bottom block: 2pt inset, 30pt Name plate, 6pt gap, 18pt M/S row, 6pt gap above M/S.
const NAME_H: f32 = 30.0;
const MS_H: f32 = 18.0;
const MS_GAP: f32 = 6.0;
const STRIP_FOOTER_H: f32 = NAME_H + MS_GAP + MS_H + 6.0;
/// The shortest fader that still shows its scale and has a useful travel. A shorter one is
/// what a too-short Mixer panel left on screen (see [`min_panel_height`]).
const MIN_FADER_H: f32 = 72.0;

const TOOLBAR_BG: Color32 = crate::theme::CHROME_BG;
const MIXER_BG: Color32 = Color32::from_rgb(0x1c, 0x1c, 0x1e);
const STRIP_BG: Color32 = Color32::from_rgb(0x21, 0x21, 0x23);
const STRIP_SEL: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2e);
const SLOT_EMPTY: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2e);
const SLOT_GRAY: Color32 = Color32::from_rgb(0x2b, 0x2b, 0x2e);
/// A plug-in in a project that is not installed here: its slot keeps its name and passes the
/// sound through, and the orange says so.
pub const PLUGIN_NOT_FOUND: Color32 = Color32::from_rgb(0xe0, 0x8a, 0x1c);
/// A strip that makes no sound (muted, or another track is soloed): instruments, plug-ins
/// and sends turn grey, and so do the meters.
const PLUGIN_OFF: Color32 = Color32::from_rgb(0x25, 0x25, 0x27);
const METER_OFF: Color32 = Color32::from_rgb(0x40, 0x40, 0x44);
const READ_GREEN: Color32 = Color32::from_rgb(0x2e, 0xbd, 0x6b);
const MUTE_ON: Color32 = crate::theme::MUTE_ON;
const SOLO_ON: Color32 = Color32::from_rgb(0xe5, 0xa9, 0x3b);
const OUT_PURPLE: Color32 = Color32::from_rgb(0x8a, 0x3f, 0xc8);
const MASTER_PINK: Color32 = Color32::from_rgb(0xb0, 0x3c, 0x9a);

/// Fader/meter scale marks in dB, top to bottom (Logic's channel strip scale).
const SCALE: [f32; 11] = [
    6.0, 3.0, 0.0, -3.0, -6.0, -10.0, -15.0, -20.0, -30.0, -40.0, -60.0,
];
pub(crate) const FILTERS: [&str; 8] = [
    "Audio",
    "Inst",
    "Aux",
    "Bus",
    "Input",
    "Output",
    "Master/VCA",
    "MIDI",
];

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum MixerMode {
    Single,
    Tracks,
    All,
}

pub struct MixerView {
    pub mode: MixerMode,
    /// Visibility per strip type, in `FILTERS` order.
    pub filters: [bool; 8],
    pub wide: bool,
    /// When false (default), strips hide upper routing racks (EQ, Input, Audio FX, Sends, Output)
    /// and focus on rotary Pan, numeric dB readout, and tall fader + segmented meter.
    pub show_slots: bool,
    pub scroll_x: f32,
    /// Peak hold per strip (linear), shared with the Inspector strips.
    pub peak_hold: HashMap<StripKey, f32>,
    /// The effect whose window is open: (track, slot).
    pub fx_window: Option<(usize, usize)>,
    /// The instrument whose window is open: (track).
    pub inst_window: Option<usize>,
    /// Requests opening the Drum Machine editor window for a track.
    pub show_drum_machine: Option<usize>,
    /// Requests opening the 808 Bass editor window for a track.
    pub show_bass808: Option<usize>,
    /// Requests opening the Marbble Synth / Sampler editor window for a track.
    pub show_marbble_inst: Option<usize>,
    pub show_studio_inst: Option<usize>,
    pub show_deepwater: Option<usize>,
    /// Requests opening the Sampler / Quick Sampler editor window for a track.
    pub show_sampler: Option<usize>,
    pub simple_instrument: Option<u64>,
    /// The Automation editor window.
    pub auto_editor: crate::automation::AutoEditor,
    /// Sends on Faders: the bus whose send levels the faders set.
    pub sends_on_faders: Option<u16>,
    /// Edit > Copy Channel Strip.
    pub copied: Option<CopiedStrip>,
    /// The audio input device that the Input slots choose from.
    pub inputs: crate::audio_rec::InputChoice,
    /// The text in the Audio FX plug-in picker's search field (see `plugin_picker`).
    pub picker_search: String,
    /// The text in a hosted plug-in window's parameter search field (see `fx_ui`).
    pub plugin_search: String,
    /// A hosted plug-in is shown as its Controls (the sliders) and not in its own window:
    /// Logic's View > Controls instead of View > Editor.
    pub plugin_controls: bool,
    /// Active FX insert drag `(strip_index, slot_index)` for move or Alt-drag duplication.
    pub fx_drag: Option<(usize, usize)>,
    /// The hosted plug-in whose own window was asked for (see `fx_ui`).
    pub plugin_editor: Option<crate::fx_ui::EditorWindow>,
    /// Per-plugin A/B state snapshots for hosted VST3/CLAP/AU plugins.
    pub plugin_ab: std::collections::HashMap<u32, crate::fx_ui::PluginAbState>,
    /// Bounce project/section dialog triggered from the Stereo Out channel strip.
    pub bounce_cmd: bool,
    /// Open plug-in window automatically when an insert is added (synced from Project Settings > Appearance).
    pub open_plugin_on_insert: bool,
    /// Show numeric dB readout above channel faders (synced from Project Settings > Appearance).
    pub show_fader_db: bool,
}

/// A channel strip's effects, sends, level and pan, as Copy Channel Strip keeps them.
#[derive(Clone)]
pub struct CopiedStrip {
    pub inserts: Vec<Insert>,
    pub sends: Vec<SendSlot>,
    pub volume_db: f32,
    pub pan: f32,
}

impl Default for MixerView {
    fn default() -> Self {
        Self {
            mode: MixerMode::Tracks,
            filters: [true; 8],
            wide: false,
            show_slots: false,
            scroll_x: 0.0,
            peak_hold: HashMap::new(),
            fx_window: None,
            inst_window: None,
            show_drum_machine: None,
            show_bass808: None,
            show_marbble_inst: None,
            show_studio_inst: None,
            show_deepwater: None,
            show_sampler: None,
            simple_instrument: None,
            auto_editor: Default::default(),
            sends_on_faders: None,
            copied: None,
            inputs: crate::audio_rec::InputChoice::default(),
            picker_search: String::new(),
            plugin_search: String::new(),
            plugin_controls: false,
            fx_drag: None,
            plugin_editor: None,
            plugin_ab: std::collections::HashMap::new(),
            bounce_cmd: false,
            open_plugin_on_insert: true,
            show_fader_db: true,
        }
    }
}

/// Live meter values handed in by the app each frame.
pub struct Meters {
    pub tracks: Vec<(f32, f32)>,
    /// Gain reduction in dB of each track's compressors.
    pub reduction: Vec<f32>,
    /// Level going into each track's Space Designer (linear).
    pub fx_input: Vec<f32>,
    /// What each track's pitch corrector last heard, made and aimed at (MIDI notes; NaN: none).
    pub pitch: Vec<[f32; 3]>,
    /// Gain reduction in dB and Space Designer input level of the Stereo Out strip's effects.
    pub master_reduction: f32,
    pub master_fx_input: f32,
    pub master: (f32, f32),
    pub master_lufs_momentary: f32,
    pub master_lufs_short: f32,
    pub master_lufs_integrated: f32,
    pub master_true_peak_db: f32,
    pub master_k_average_db: [f32; 2],
}

impl Default for Meters {
    fn default() -> Self {
        use prowave_engine::meter::MIN_DB;
        Self {
            tracks: Vec::new(),
            reduction: Vec::new(),
            fx_input: Vec::new(),
            pitch: Vec::new(),
            master_reduction: 0.0,
            master_fx_input: 0.0,
            master: (0.0, 0.0),
            master_lufs_momentary: MIN_DB,
            master_lufs_short: MIN_DB,
            master_lufs_integrated: MIN_DB,
            master_true_peak_db: MIN_DB,
            master_k_average_db: [MIN_DB; 2],
        }
    }
}

impl Meters {
    /// Zero every live reading (keeping the entries) when the audio device has stopped calling
    /// back, so the meters fall to silence instead of holding the last block's levels forever.
    /// Integrated loudness and true peak stay as measured. Adapted from SoundCraft (PR #1826;
    /// MIT OR Apache-2.0).
    pub fn silence(&mut self) {
        use prowave_engine::meter::MIN_DB;
        self.tracks.fill((0.0, 0.0));
        self.reduction.fill(0.0);
        self.fx_input.fill(0.0);
        self.pitch.fill([f32::NAN; 3]);
        self.master_reduction = 0.0;
        self.master_fx_input = 0.0;
        self.master = (0.0, 0.0);
        self.master_lufs_momentary = MIN_DB;
        self.master_lufs_short = MIN_DB;
        self.master_k_average_db = [MIN_DB; 2];
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum StripKey {
    Track(usize),
    StereoOut,
    Master,
}

fn id(ns: &'static str, key: impl std::hash::Hash + std::fmt::Debug) -> egui::Id {
    egui::Id::unique((ns, key))
}

/// 0 (bottom, -60 dB and below) .. 1 (top, +6 dB).
pub(crate) fn db_to_frac(db: f32) -> f32 {
    if db >= SCALE[0] {
        return 1.0;
    }
    let n = SCALE.len() - 1;
    for i in 0..n {
        let (hi, lo) = (SCALE[i], SCALE[i + 1]);
        if db <= hi && db >= lo {
            let idx = i as f32 + (hi - db) / (hi - lo);
            return 1.0 - idx / n as f32;
        }
    }
    0.0
}

pub(crate) fn frac_to_db(f: f32) -> f32 {
    let n = SCALE.len() - 1;
    let idx = ((1.0 - f.clamp(0.0, 1.0)) * n as f32).min(n as f32 - 1e-4);
    let i = idx.floor() as usize;
    SCALE[i] + (SCALE[i + 1] - SCALE[i]) * (idx - i as f32)
}

pub(crate) fn lin_to_db(x: f32) -> f32 {
    if x <= 1e-6 {
        -120.0
    } else {
        20.0 * x.log10()
    }
}

/// Shortens `text` with a trailing "…" so it fits in `max_w` (Logic truncates strip names).
pub fn elide(g: &Painter, text: &str, font: &FontId, max_w: f32) -> String {
    let width = |t: &str| {
        g.layout_no_wrap(t.to_string(), font.clone(), Color32::WHITE)
            .size()
            .x
    };
    if width(text) <= max_w {
        return text.to_string();
    }
    let mut chars: Vec<char> = text.chars().collect();
    while !chars.is_empty() {
        chars.pop();
        let candidate: String = chars.iter().collect::<String>() + "…";
        if width(&candidate) <= max_w {
            return candidate;
        }
    }
    String::new()
}

fn slot(g: &Painter, r: Rect, text: &str, fill: Color32, color: Color32) {
    let fill = if fill == crate::theme::active_tokens().well_bg {
        crate::theme::active_tokens().well_bg
    } else {
        fill
    };
    g.rect_filled(r, 4.0, fill);
    if !text.is_empty() {
        let font = FontId::proportional(10.5);
        let shown = elide(g, text, &font, r.width() - 6.0);
        g.text(r.center(), Align2::CENTER_CENTER, shown, font, color);
    }
}

/// The name of an empty slot, as Logic writes it in the inspector's channel strips ("Audio FX",
/// "Sends", "Group"): the Mixer has these in its label column, the inspector has no column.
fn caption(g: &Painter, r: Rect, text: &str) {
    g.text(
        r.center(),
        Align2::CENTER_CENTER,
        text,
        FontId::proportional(10.0),
        TEXT_DIM,
    );
}

fn small_button(
    ui: &Ui,
    g: &Painter,
    r: Rect,
    id: egui::Id,
    label: &str,
    on: bool,
    on_col: Color32,
) -> bool {
    let resp = ui.interact(r, id, Sense::click());
    if let Some(text) = crate::tooltips::button_tip(label) {
        resp.clone().on_hover_text(tr(text));
    }
    if let Some(hid) = match label {
        "M" => Some("M"),
        "S" => Some("S"),
        "R" => Some("R"),
        "I" => Some("I"),
        _ => None,
    } {
        crate::quick_help::hover(ui.ctx(), &resp, hid);
    }
    let tokens = crate::theme::active_tokens();
    let pill_r = (r.height() * 0.25).min(3.5);
    if on {
        g.rect_filled(r, pill_r, on_col);
    } else {
        let bg = if resp.hovered() {
            tokens.well_bg.lerp_to_gamma(tokens.text_primary, 0.14)
        } else {
            tokens.well_bg.lerp_to_gamma(tokens.text_primary, 0.06)
        };
        g.rect_filled(r, pill_r, bg);
    }
    let txt = if on && on_col == SOLO_ON {
        Color32::BLACK
    } else if on {
        Color32::WHITE
    } else {
        tokens.text_primary.gamma_multiply(if resp.hovered() { 1.0 } else { 0.90 })
    };
    g.text(
        r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.5),
        txt,
    );
    resp.clicked()
}

/// The strip's EQ thumbnail: the curve of its Channel EQ (`params`), or just "EQ" without one.
fn eq_thumb(
    g: &Painter,
    r: Rect,
    eq: Option<(prowave_engine::FxKind, [f32; prowave_engine::MAX_FX_PARAMS])>,
    hovered: bool,
) {
    let bg = if hovered {
        Color32::from_rgb(0x32, 0x32, 0x36)
    } else {
        crate::theme::active_tokens().well_bg
    };
    g.rect_filled(r, 4.0, bg);
    if let Some((kind, params)) = eq {
        // Faint zero-dB centerline
        g.line_segment(
            [
                pos2(r.left() + 3.0, r.center().y),
                pos2(r.right() - 3.0, r.center().y),
            ],
            Stroke::new(0.8, Color32::from_rgb(0x38, 0x38, 0x3c)),
        );
        let n = 24;
        let freqs: Vec<f32> = (0..=n)
            .map(|i| 20.0 * 1000f32.powf(i as f32 / n as f32))
            .collect();
        let curve = prowave_engine::response_db(kind, params, &freqs, 48_000.0);
        let pts: Vec<_> = curve
            .iter()
            .enumerate()
            .map(|(i, db)| {
                pos2(
                    r.left() + 3.0 + i as f32 / n as f32 * (r.width() - 6.0),
                    r.center().y - db.clamp(-18.0, 18.0) / 18.0 * (r.height() / 2.0 - 3.0),
                )
            })
            .collect();
        g.add(Shape::line(
            pts,
            Stroke::new(1.4, Color32::from_rgb(0x8a, 0xb8, 0xf0)),
        ));
    } else {
        g.text(
            r.center(),
            Align2::CENTER_CENTER,
            "EQ",
            FontId::proportional(10.0),
            TEXT_DIM,
        );
    }
}

/// What a fader or knob did this frame.
#[derive(Default, Clone, Copy)]
struct Moved {
    /// The new value, when it was dragged or double-clicked.
    value: Option<f32>,
    /// The gesture began / ended (a double click is both).
    started: bool,
    stopped: bool,
}

/// The pan knob at `c` showing `value` (-1..1); drag it, or double-click for the centre. Not
/// moved when `editable` is false (the strip plays its automation, or has no pan).
fn pan_knob(
    ui: &Ui,
    g: &Painter,
    c: egui::Pos2,
    id: egui::Id,
    value: f32,
    editable: bool,
) -> Moved {
    let r = Rect::from_center_size(c, vec2(26.0, 26.0));
    let mut out = Moved::default();
    if editable {
        let resp = ui.interact(r, id, Sense::click_and_drag());
        if resp.dragged() {
            out.value = Some((value - resp.drag_delta().y * 0.01).clamp(-1.0, 1.0));
        }
        if resp.double_clicked() {
            out.value = Some(0.0);
            out.started = true;
            out.stopped = true;
        }
        out.started |= resp.drag_started();
        out.stopped |= resp.drag_stopped();
        let shown = out.value.unwrap_or(value);
        if let Some(value) = crate::hw::accessible_slider(&resp, shown, -1.0..=1.0, 0.01, tr("Pan"))
        {
            out.value = Some(value);
            out.started = true;
            out.stopped = true;
        }
    }
    crate::widgets::draw_radial_pan(g, c, 12.5, value);
    if value.abs() > 0.01 {
        let pan_num = if value < 0.0 {
            (value * 64.0).round() as i32
        } else {
            (value * 63.0).round() as i32
        };
        g.text(
            pos2(c.x + 17.0, c.y),
            Align2::LEFT_CENTER,
            format!("{pan_num:+}"),
            FontId::monospace(8.5),
            Color32::from_rgb(0xb8, 0xba, 0xc2),
        );
    }
    out
}

/// Smooth console meter gradient: true emerald -> lime -> yellow-green -> warm yellow -> amber/orange tip.
pub(crate) fn meter_colour(db: f32) -> Color32 {
    const STOPS: &[(f32, [u8; 3])] = &[
        (-60.0, [0x1c, 0xa8, 0x4a]),
        (-24.0, [0x28, 0xc4, 0x48]),
        (-15.0, [0x6a, 0xd4, 0x32]),
        (-9.0, [0xb8, 0xdf, 0x28]),
        (-3.0, [0xf2, 0xc9, 0x1c]),
        (0.0, [0xf0, 0x80, 0x18]),
        (3.0, [0xef, 0x44, 0x44]),
    ];
    if db <= STOPS[0].0 {
        let [r, g, b] = STOPS[0].1;
        return Color32::from_rgb(r, g, b);
    }
    for w in STOPS.windows(2) {
        let ((d0, c0), (d1, c1)) = (w[0], w[1]);
        if db <= d1 {
            let t = ((db - d0) / (d1 - d0)).clamp(0.0, 1.0);
            let mix = |a: u8, b: u8| (f32::from(a) + (f32::from(b) - f32::from(a)) * t).round() as u8;
            return Color32::from_rgb(mix(c0[0], c1[0]), mix(c0[1], c1[1]), mix(c0[2], c1[2]));
        }
    }
    let [r, g, b] = STOPS[STOPS.len() - 1].1;
    Color32::from_rgb(r, g, b)
}

/// Piecewise meter axis: 0 dB sits at the very top (1.0, level with fader +6),
/// 0..-24 use even spacing across the top 64%, -24..-60 occupy the bottom 36%.
fn meter_db_to_frac(db: f32) -> f32 {
    if db <= -60.0 {
        0.0
    } else if db >= 0.0 {
        1.0
    } else if db >= -24.0 {
        0.36 + (db + 24.0) / 24.0 * 0.64
    } else {
        (db + 60.0) / 36.0 * 0.36
    }
}

/// Fader scale stops shared by both the left gutter and every strip's internal ticks.
const FADER_TICKS: [f32; 11] = [
    6.0, 3.0, 0.0, -3.0, -6.0, -10.0, -15.0, -20.0, -30.0, -40.0, -50.0,
];

/// Decoupled meter scale stops: 0 sits at the very top, even spacing down to -24, tighter below.
const METER_TICKS: [f32; 15] = [
    0.0, -3.0, -6.0, -9.0, -12.0, -15.0, -18.0, -21.0, -24.0, -30.0, -35.0, -40.0, -45.0, -50.0,
    -60.0,
];

/// Fader (scale + slot + cap) and stereo meter with peak-hold lines, laid out like Logic's
/// channel strip: fader scale on the left, the cap, the meter scale numbers, then L/R bars.
/// Returns the new fader value in dB when it was dragged or double-clicked.
/// Draws one channel strip in `strip` and applies its edits to the project.
/// `ns` keeps widget ids unique when the same strip is shown in two places.
#[allow(clippy::too_many_arguments)]
fn fader_and_meter(
    ui: &Ui,
    g: &Painter,
    area: Rect,
    id: egui::Id,
    db: f32,
    editable: bool,
    peaks: (f32, f32),
    inactive: bool,
) -> Moved {
    let tokens = crate::theme::active_tokens();
    let g = g.with_clip_rect(area);
    let top = area.top() + 6.0;
    let bottom = area.bottom() - 4.0;
    let h = (bottom - top).max(MIN_FADER_H);
    let fader_y_of = |db_val: f32| bottom - db_to_frac(db_val) * h;
    let meter_y_of = |db_val: f32| bottom - meter_db_to_frac(db_val) * h;
    let w = area.width();
    let scale_col = tokens.text_muted.gamma_multiply(0.9);
    let tiny = FontId::proportional(7.5);

    // Tight hardware columns: fader left-of-center, meter scale hugging the L/R well.
    let fader_x = area.left() + (w * 0.25).max(16.0);
    let bar_w = if w >= 80.0 { 5.0 } else { 4.5 };
    let meter_left = (area.right() - 2.0 * bar_w - 4.0).max(fader_x + 28.0);
    let meter_num_x = meter_left - 3.0;

    // Decoupled meter scale: 0 at the very top (level with fader +6), piecewise spacing below.
    let mut last_y = f32::NEG_INFINITY;
    for mark in METER_TICKS {
        let y = meter_y_of(mark);
        if (y - last_y).abs() >= 8.5 {
            g.text(
                pos2(meter_num_x, y),
                Align2::RIGHT_CENTER,
                format!("{}", mark.abs() as i32),
                tiny.clone(),
                scale_col,
            );
            last_y = y;
        }
    }

    // Internal fader ticks use the EXACT same FADER_TICKS stops as the left gutter (+6..=-50).
    for mark in FADER_TICKS {
        let y = fader_y_of(mark);
        let is_zero = mark == 0.0;
        let tick_w = if is_zero { 8.0 } else { 4.5 };
        let tick_col = if is_zero {
            tokens.text_primary
        } else {
            tokens.text_muted.gamma_multiply(0.6)
        };
        g.line_segment(
            [pos2(fader_x - 2.5 - tick_w, y), pos2(fader_x - 2.5, y)],
            Stroke::new(if is_zero { 1.4 } else { 1.0 }, tick_col),
        );
    }

    // Thin solid dark recessed fader slot (2.5px wide).
    let slot_r = Rect::from_min_max(pos2(fader_x - 1.25, top), pos2(fader_x + 1.25, bottom));
    g.rect_filled(slot_r, 1.0, Color32::BLACK);

    // Meter bars with peak-hold lines (hold falls back at 12 dB/s).
    let hold_id = id.with("hold");
    let dt = ui.input(|i| i.stable_dt).min(0.1);
    let mut hold: (f32, f32) = ui
        .ctx()
        .data(|d| d.get_temp(hold_id).unwrap_or((-120.0, -120.0)));
    let levels = (lin_to_db(peaks.0), lin_to_db(peaks.1));
    hold.0 = levels.0.max(hold.0 - 12.0 * dt);
    hold.1 = levels.1.max(hold.1 - 12.0 * dt);
    ui.ctx().data_mut(|d| d.insert_temp(hold_id, hold));
    // Flush full-height dark well holding L & R bars side by side.
    let housing = Rect::from_min_max(
        pos2(meter_left - 1.5, top - 1.0),
        pos2(meter_left + 2.0 * bar_w + 2.5, bottom + 1.0),
    );
    g.rect_filled(housing, 1.5, Color32::BLACK.gamma_multiply(0.85));
    for (i, (lvl, hd)) in [(levels.0, hold.0), (levels.1, hold.1)]
        .into_iter()
        .enumerate()
    {
        let x0 = meter_left + i as f32 * (bar_w + 1.0);
        let bar = Rect::from_min_max(pos2(x0, top), pos2(x0 + bar_w, bottom));
        g.rect_filled(bar, 0.5, tokens.canvas_bg);
        let top_db = lvl.clamp(-60.0, 0.0);
        if lvl > -60.0 {
            let steps = 18usize;
            for s in 0..steps {
                let d0 = -60.0 + (top_db + 60.0) * (s as f32 / steps as f32);
                let d1 = -60.0 + (top_db + 60.0) * ((s + 1) as f32 / steps as f32);
                let y0 = meter_y_of(d1);
                let y1 = meter_y_of(d0) + 0.5;
                if y1 <= y0 {
                    continue;
                }
                let col = if inactive {
                    METER_OFF
                } else {
                    meter_colour((d0 + d1) * 0.5)
                };
                let seg = Rect::from_min_max(pos2(bar.left(), y0), pos2(bar.right(), y1));
                g.rect_filled(seg, 0.0, col);
                g.rect_filled(
                    Rect::from_min_max(seg.min, pos2(seg.left() + bar_w * 0.32, seg.bottom())),
                    0.0,
                    col.lerp_to_gamma(Color32::WHITE, 0.24),
                );
            }
        }
        if hd > -60.0 {
            let y = meter_y_of(hd.min(0.0));
            g.line_segment(
                [pos2(bar.left(), y), pos2(bar.right(), y)],
                Stroke::new(
                    1.5,
                    if inactive {
                        METER_OFF
                    } else {
                        meter_colour(hd)
                    }
                    .lerp_to_gamma(Color32::WHITE, 0.3),
                ),
            );
        }
    }
    if levels.0 > -60.0 || levels.1 > -60.0 || hold.0 > -60.0 || hold.1 > -60.0 {
        crate::redraw::next_frame(ui.ctx());
    }

    // Tall translucent frosted-grey fader cap (14×34) so the slot & 0 dB line softly show through.
    let cap_y = fader_y_of(db);
    let cap = Rect::from_center_size(pos2(fader_x, cap_y), vec2(14.0, 34.0));
    let mut out = Moved::default();
    if editable {
        let hit = Rect::from_min_max(
            pos2(fader_x - 14.0, top - 17.0),
            pos2(fader_x + 14.0, bottom + 17.0),
        );
        let resp = ui.interact(hit, id, Sense::click_and_drag());
        if resp.dragged() {
            let f = db_to_frac(db) - resp.drag_delta().y / h;
            out.value = Some(frac_to_db(f).clamp(-60.0, 6.0));
        }
        crate::drag_feedback::drag_feedback(ui.ctx(), &resp, || {
            crate::drag_feedback::volume_text(out.value.unwrap_or(db))
        });
        if resp.double_clicked() {
            out.value = Some(0.0);
            out.started = true;
            out.stopped = true;
        }
        out.started |= resp.drag_started();
        out.stopped |= resp.drag_stopped();
        let shown = out.value.unwrap_or(db);
        if let Some(value) =
            crate::hw::accessible_slider(&resp, shown, -60.0..=6.0, 0.5, tr("Volume dB"))
        {
            out.value = Some(value);
            out.started = true;
            out.stopped = true;
        }
    }
    // Frosted translucent rounded cap: uniform light-grey veil so the slot & 0 line show through.
    let cap_fill = tokens
        .well_bg
        .lerp_to_gamma(tokens.text_primary, 0.46)
        .gamma_multiply(0.74);
    let cap_edge = tokens.text_primary.gamma_multiply(0.24);
    g.rect_filled(
        cap.translate(vec2(0.5, 1.5)),
        2.5,
        Color32::from_black_alpha(110),
    );
    g.rect_filled(cap, 2.5, cap_fill);
    g.rect_stroke(cap, 2.5, Stroke::new(0.8, cap_edge), StrokeKind::Inside);
    // Crisp bright white horizontal center line across the full cap width.
    g.line_segment(
        [
            pos2(cap.left() + 0.5, cap_y),
            pos2(cap.right() - 0.5, cap_y),
        ],
        Stroke::new(1.8, tokens.text_primary),
    );
    out
}

/// Vertical positions of the strip rows (shared by every strip so rows line up).
#[derive(Clone, Copy, Debug)]
pub struct Rows {
    pub setting: f32,
    pub gain_red: f32,
    pub eq: f32,
    pub input: f32,
    pub fx: f32,
    pub fx_rows: usize,
    pub sends: f32,
    pub send_rows: usize,
    pub output: f32,
    pub group: f32,
    pub automation: f32,
    pub pan: f32,
    pub db: f32,
    pub fader_top: f32,
    pub show_slots: bool,
}

pub fn rows(top: f32, fx_rows: usize, send_rows: usize) -> Rows {
    rows_with_slots(top, fx_rows, send_rows, true)
}

pub fn rows_with_slots(top: f32, fx_rows: usize, send_rows: usize, show_slots: bool) -> Rows {
    if !show_slots {
        // Compact stack (routing slots hidden): Pan, its dB readout, then the fader. The gaps
        // leave room for the Pan's numeric readout pill and keep the stack tight.
        let pan = top + 8.0;
        let db = pan + 32.0;
        let fader_top = db + 20.0;
        return Rows {
            setting: top,
            gain_red: top,
            eq: top,
            input: top,
            fx: top,
            fx_rows: 0,
            sends: top,
            send_rows: 0,
            output: top,
            group: top,
            automation: top,
            pan,
            db,
            fader_top,
            show_slots: false,
        };
    }
    let fx_rows = fx_rows.max(2);
    let send_rows = send_rows.clamp(1, MAX_SENDS);
    let setting = top + 6.0;
    let gain_red = setting + 20.0;
    let eq = gain_red + 12.0;
    let input = eq + 28.0;
    let fx = input + 22.0;
    let sends = fx + fx_rows as f32 * 17.0 + 4.0;
    let output = sends + send_rows as f32 * 17.0 + 3.0;
    let group = output + 28.0;
    let automation = group + 20.0;
    let pan = automation + 22.0;
    let db = pan + 30.0;
    Rows {
        setting,
        gain_red,
        eq,
        input,
        fx,
        fx_rows,
        sends,
        send_rows,
        output,
        group,
        automation,
        pan,
        db,
        fader_top: db + 18.0,
        show_slots: true,
    }
}

/// Audio FX rows needed so every strip in `keys` fits (inserts + one empty slot).
pub fn fx_rows_for(p: &Project, keys: &[StripKey]) -> usize {
    keys.iter()
        .map(|k| match k {
            StripKey::Track(i) => p.tracks.get(*i).map_or(0, |t| t.inserts.len()),
            StripKey::StereoOut => p.master_inserts.len(),
            StripKey::Master => 0,
        })
        .max()
        .unwrap_or(0)
        + 1
}

/// Send slots needed so every strip in `keys` fits (its sends + one empty slot).
pub fn send_rows_for(p: &Project, keys: &[StripKey]) -> usize {
    keys.iter()
        .map(|k| match k {
            StripKey::Track(i) => p.tracks.get(*i).map_or(0, |t| t.sends.len()),
            _ => 0,
        })
        .max()
        .unwrap_or(0)
        + 1
}

/// The strips the mixer shows, in order: the tracks (or only the selected one), then the
/// Stereo Out and the Master when their filter buttons are on.
fn strip_keys(p: &Project, v: &MixerView) -> Vec<StripKey> {
    let mut keys: Vec<StripKey> = if p.tracks.is_empty() {
        Vec::new()
    } else {
        match v.mode {
            MixerMode::Single => vec![StripKey::Track(p.selected_track.min(p.tracks.len() - 1))],
            MixerMode::Tracks | MixerMode::All => (0..p.tracks.len())
                .filter(|i| strip_visible(p.tracks[*i].kind, &v.filters))
                .map(StripKey::Track)
                .collect(),
        }
    };
    if v.filters[5] {
        keys.push(StripKey::StereoOut);
    }
    if v.filters[6] && v.mode != MixerMode::Single {
        keys.push(StripKey::Master);
    }
    keys
}

/// How tall the Mixer's bottom panel must be for its channel strips to be whole: the toolbar,
/// the rows from Setting to dB, a fader of at least [`MIN_FADER_H`], and the M/S buttons and
/// name label at the bottom. A shorter panel cuts the fader off (issue #36).
pub fn min_panel_height(p: &Project, v: &MixerView) -> f32 {
    let keys = strip_keys(p, v);
    let r = rows(0.0, fx_rows_for(p, &keys), send_rows_for(p, &keys));
    TOOLBAR_H + r.fader_top + STRIP_FOOTER_H + MIN_FADER_H
}

/// The height of the Mixer's bottom panel when `room` points are left under the control bar:
/// about half the room, 500 at most (a taller panel would only stretch the faders and meters),
/// but never less than a whole strip needs. The panel never takes more than the room there is.
pub fn panel_height(room: f32, p: &Project, v: &MixerView) -> f32 {
    let usual = (room * 0.48).clamp(160.0, 500.0);
    usual.max(min_panel_height(p, v)).min(room.max(0.0))
}

/// The strip's send slots, one per row: the sends it has, then one empty slot to add another.
/// `x`, `w` and `top` place the rows (see [`Rows`]).
#[allow(clippy::too_many_arguments)]
fn send_slots(
    ui: &Ui,
    g: &Painter,
    area: Rect,
    top: f32,
    rows: usize,
    sends: &mut Vec<SendSlot>,
    uid: egui::Id,
    inactive: bool,
) -> Option<u16> {
    let mut remove = None;
    let mut chosen_bus = None;
    for k in 0..rows {
        let r = Rect::from_min_size(
            pos2(area.left(), top + k as f32 * 17.0),
            vec2(area.width(), 16.0),
        );
        if k < sends.len() {
            let (keep, ch_bus) = send_slot(ui, g, r, &mut sends[k], uid.with(k), inactive);
            if !keep {
                remove = Some(k);
            }
            if let Some(b) = ch_bus {
                chosen_bus = Some(b);
            }
        } else if k == sends.len() && sends.len() < MAX_SENDS {
            let resp = ui.interact(r, uid.with(("empty", k)), Sense::click());
            slot(g, r, "", crate::theme::active_tokens().well_bg, TEXT);
            let mut picked = None;
            egui::Popup::menu(&resp).show(|ui| {
                ui.set_min_width(110.0);
                for b in 1..=8u16 {
                    if ui.button(trf("Bus {}", &[&b])).clicked() {
                        picked = Some(b);
                        ui.close();
                    }
                }
            });
            if let Some(bus) = picked {
                sends.push(SendSlot {
                    bus: Some(bus),
                    level: 0.5,
                    pre: false,
                });
                chosen_bus = Some(bus);
            }
        }
    }
    if let Some(k) = remove {
        sends.remove(k);
    }
    chosen_bus
}

/// Logic's send slot: a blue "Bus N" button with a round level knob beside it. Click the slot
/// to pick a bus; the eye marks a pre-fader send. The engine copies the strip's signal to the
/// bus, where the Aux strip that listens to it plays it. Returns false when the user chose
/// "No Send".
fn send_slot(
    ui: &Ui,
    g: &Painter,
    r: Rect,
    send: &mut crate::model::SendSlot,
    uid: egui::Id,
    inactive: bool,
) -> (bool, Option<u16>) {
    let Some(bus) = send.bus else {
        return (false, None);
    };
    let mut keep = true;
    let mut chosen_bus = None;
    let knob_c = pos2(r.right() - 10.0, r.center().y);
    let slot_r = Rect::from_min_max(r.min, pos2(r.right() - 22.0, r.bottom()));
    let resp = ui.interact(slot_r, uid, Sense::click());
    slot(
        g,
        slot_r,
        &trf("Bus {}", &[&bus]),
        if inactive {
            crate::theme::active_tokens().panel_fill
        } else {
            crate::theme::accent()
        },
        if inactive { TEXT_DIM } else { Color32::WHITE },
    );
    if send.pre {
        // The eye icon Logic shows on pre-fader sends.
        let c = pos2(slot_r.left() + 9.0, slot_r.center().y);
        g.circle_stroke(c, 4.5, Stroke::new(1.0, Color32::WHITE));
        g.circle_filled(c, 1.6, Color32::WHITE);
    }
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(130.0);
        for b in 1..=8u16 {
            if ui
                .selectable_label(send.bus == Some(b), trf("Bus {}", &[&b]))
                .clicked()
            {
                send.bus = Some(b);
                chosen_bus = Some(b);
                ui.close();
            }
        }
        ui.separator();
        if ui.selectable_label(send.pre, tr("Pre Fader")).clicked() {
            send.pre = !send.pre;
            ui.close();
        }
        if ui.button(tr("No Send")).clicked() {
            keep = false;
            ui.close();
        }
    });
    // Inline mini rotary knob (18px circular send-level knob)
    let kresp = ui.interact(
        Rect::from_center_size(knob_c, vec2(18.0, 18.0)),
        uid.with("level"),
        Sense::click_and_drag(),
    );
    if kresp.dragged() {
        send.level = (send.level - kresp.drag_delta().y * 0.01).clamp(0.0, 1.0);
    }
    if kresp.double_clicked() {
        send.level = 0.0;
    }
    let send_label = send
        .bus
        .map_or_else(|| tr("Send").to_string(), |b| trf("Bus {} Send", &[&b]));
    if let Some(level) =
        crate::hw::accessible_slider(&kresp, send.level, 0.0..=1.0, 0.01, &send_label)
    {
        send.level = level;
    }

    g.circle_filled(knob_c, 8.0, Color32::from_rgb(0x28, 0x29, 0x2e));
    g.circle_stroke(
        knob_c,
        8.0,
        Stroke::new(1.0, Color32::from_rgb(0x38, 0x38, 0x3c)),
    );

    let start_a = -std::f32::consts::FRAC_PI_2 - 2.35;
    let end_a = -std::f32::consts::FRAC_PI_2 + 2.35;
    let cur_a = start_a + send.level * (end_a - start_a);
    let n_steps = 14;
    let track_pts: Vec<Pos2> = (0..=n_steps)
        .map(|step| {
            let a = start_a + (end_a - start_a) * (step as f32 / n_steps as f32);
            knob_c + vec2(a.cos(), a.sin()) * 6.5
        })
        .collect();
    g.add(Shape::line(
        track_pts,
        Stroke::new(1.2, Color32::from_rgb(0x40, 0x42, 0x48)),
    ));

    if send.level > 0.01 {
        let active_steps = (n_steps as f32 * send.level).ceil() as usize;
        let active_pts: Vec<Pos2> = (0..=active_steps)
            .map(|step| {
                let a = (start_a + (end_a - start_a) * (step as f32 / n_steps as f32)).min(cur_a);
                knob_c + vec2(a.cos(), a.sin()) * 6.5
            })
            .collect();
        g.add(Shape::line(
            active_pts,
            Stroke::new(1.4, crate::theme::accent()),
        ));
    }

    g.line_segment(
        [
            knob_c + vec2(cur_a.cos(), cur_a.sin()) * 2.0,
            knob_c + vec2(cur_a.cos(), cur_a.sin()) * 6.5,
        ],
        Stroke::new(1.4, Color32::WHITE),
    );
    (keep, chosen_bus)
}

/// What the user chose in an Audio FX slot's menu.
enum InsertAct {
    Add(Insert),
    Replace(Insert),
    Remove,
    Bypass,
    Open,
    /// A hosted plug-in as its sliders (Logic: View > Controls) instead of its own window.
    Controls,
    Move(isize),
}

/// The number the effect window and the Audio FX menus use for the Stereo Out strip (no track
/// has it): its effects are `Project::master_inserts`.
pub const MASTER_STRIP: usize = usize::MAX;

impl MixerView {
    pub(crate) fn request_instrument_editor(&mut self, project: &Project, i: usize) -> bool {
        let Some(track) = project.tracks.get(i) else {
            return false;
        };
        if crate::studio_ui::kind(track).is_some() {
            self.show_studio_inst = Some(i);
        } else if track.hosted_instrument != 0 {
            self.inst_window = Some(i);
            self.fx_window = None;
            self.plugin_controls = false;
        } else if track.marbble_inst.is_some() {
            self.show_marbble_inst = Some(i);
        } else if track.drums.is_some() {
            self.show_drum_machine = Some(i);
        } else if track.deepwater.is_some() {
            self.show_deepwater = Some(i);
        } else if track.bass808.is_some() {
            self.show_bass808 = Some(i);
        } else if track.epiano.is_some() || track.soundfont.is_some() {
            self.simple_instrument = Some(track.live_cells.id());
        } else if track.sampler.is_some() {
            self.show_sampler = Some(i);
        } else {
            return false;
        }
        true
    }
}

pub(crate) fn picker_shot_id() -> egui::Id {
    egui::Id::unique("shot_fx_picker")
}

/// The effects of strip `i` (a track, or [`MASTER_STRIP`]).
fn strip_inserts(p: &Project, i: usize) -> &[Insert] {
    if i == MASTER_STRIP {
        &p.master_inserts
    } else {
        p.tracks.get(i).map_or(&[], |t| &t.inserts)
    }
}

/// The fill of a filled Audio FX slot. Bypass or silence wins over a missing plug-in: a slot
/// that makes no sound is grey whether or not its plug-in is installed.
fn insert_fill(off: bool, missing: bool) -> Color32 {
    if off {
        crate::theme::active_tokens().panel_fill
    } else if missing {
        PLUGIN_NOT_FOUND
    } else {
        crate::theme::accent()
    }
}

/// What the hover text of a slot whose plug-in is not installed says: that, and what the
/// project knows of the plug-in (its manufacturer and format).
fn missing_note(plugin: u32) -> String {
    let mut note = tr("Plug-in not found").to_string();
    if let Some(info) = crate::hosted_plugins::info(plugin) {
        let known: Vec<&str> = [info.vendor.as_str(), info.format.name()]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect();
        note.push('\n');
        note.push_str(&known.join(" \u{b7} "));
    }
    note
}

/// One Audio FX slot of track `i`: the effect in it (blue, grey when bypassed or silenced),
/// or the empty slot after the last. Click for the menu, double-click for the effect's window.
#[allow(clippy::too_many_arguments)]
fn insert_slot(
    ui: &Ui,
    g: &Painter,
    r: Rect,
    p: &mut Project,
    v: &mut MixerView,
    i: usize,
    k: usize,
    uid: egui::Id,
    inactive: bool,
) {
    let have = strip_inserts(p, i).get(k).copied();
    let count = strip_inserts(p, i).len();
    if k > count || (have.is_none() && count >= prowave_engine::MAX_INSERTS) {
        return;
    }

    let Some(fx) = have else {
        g.rect_filled(r, CornerRadius::same(4), theme::active_tokens().well_bg);
        let font = FontId::proportional(10.0);
        let label = elide(g, tr("Audio FX"), &font, r.width() - 6.0);
        g.text(
            r.center(),
            Align2::CENTER_CENTER,
            label,
            font,
            theme::TEXT_MUTED,
        );
        let resp = ui.interact(r, uid, Sense::click());
        if v.fx_drag.is_some() && ui.rect_contains_pointer(r) {
            let copy = ui.input(|inp| inp.modifiers.alt);
            if copy {
                ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
            }
            g.rect_stroke(
                r,
                CornerRadius::same(4),
                Stroke::new(
                    1.5,
                    if copy {
                        crate::theme::ALLOY_CYAN
                    } else {
                        crate::theme::selection()
                    },
                ),
                StrokeKind::Inside,
            );
            if ui.input(|inp| inp.pointer.any_released()) {
                if let Some((src_i, src_k)) = v.fx_drag.take() {
                    drop_insert(p, v, src_i, src_k, i, k, copy);
                }
                return;
            }
        }
        let mut act = None;
        if k == 0 && ui.ctx().data(|d| d.get_temp::<usize>(picker_shot_id())) == Some(i) {
            egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&resp));
        }
        crate::plugin_picker::popup(&resp).show(|ui| {
            ui.set_min_width(196.0);
            ui.set_max_width(210.0);
            if let Some(pick) =
                crate::plugin_picker::show(ui, &mut v.picker_search, i == MASTER_STRIP)
            {
                act = Some(InsertAct::Add(pick_insert(pick)));
                v.picker_search.clear();
                ui.close();
            }
        });
        if let Some(act) = act {
            apply_insert(p, v, i, k, act);
        }
        return;
    };

    let off = inactive || fx.bypass;
    let missing = fx.hosted != 0 && crate::hosted_plugins::missing(fx.hosted);
    let bg = insert_fill(off, missing);
    let stroke = if off {
        Stroke::new(1.0, crate::theme::active_tokens().border)
    } else {
        Stroke::new(1.0, crate::theme::highlight().gamma_multiply(0.75))
    };

    g.rect_filled(r, CornerRadius::same(4), bg);
    g.rect_stroke(r, CornerRadius::same(4), stroke, StrokeKind::Inside);

    // Three-zone Logic Pro style slot layout (hover-only power/chevron, always show power if bypassed):
    let slot_hovered = ui.rect_contains_pointer(r);
    let show_power = slot_hovered || off;
    let show_chev = slot_hovered;

    let power_w = if show_power { 16.0 } else { 0.0 };
    let chev_w = if show_chev { 14.0 } else { 0.0 };
    let power_r = Rect::from_min_size(r.min, vec2(power_w, r.height()));
    let chev_r = Rect::from_min_size(pos2(r.right() - chev_w, r.top()), vec2(chev_w, r.height()));
    let center_r = Rect::from_min_max(
        pos2(power_r.right(), r.top()),
        pos2(chev_r.left(), r.bottom()),
    );

    if show_power {
        let power_resp = ui.interact(power_r, uid.with("power"), Sense::click());
        if power_resp.clicked() {
            apply_insert(p, v, i, k, InsertAct::Bypass);
        }
        let p_col = if off {
            crate::theme::TEXT_MUTED
        } else if power_resp.hovered() {
            Color32::from_rgb(0xcc, 0xe0, 0xff)
        } else {
            Color32::WHITE
        };
        g.text(
            power_r.center(),
            Align2::CENTER_CENTER,
            phosphor_egui::regular::POWER,
            FontId::proportional(10.0),
            p_col,
        );
    }

    if show_chev {
        let chev_col = if off {
            crate::theme::TEXT_MUTED
        } else {
            Color32::WHITE
        };
        g.text(
            chev_r.center(),
            Align2::CENTER_CENTER,
            phosphor_egui::regular::CARET_UP_DOWN,
            FontId::proportional(9.0),
            chev_col,
        );
    }

    // 3. Center plugin name label
    let text_ink = if off {
        crate::theme::TEXT_MUTED
    } else {
        Color32::WHITE
    };
    let font_label = FontId::proportional(10.0);
    let fitted = elide(
        g,
        fx.name(),
        &font_label,
        (center_r.width() - 2.0).max(10.0),
    );
    g.text(
        center_r.center(),
        Align2::CENTER_CENTER,
        fitted,
        font_label,
        text_ink,
    );

    let center_resp = ui.interact(center_r, uid.with("center"), Sense::click_and_drag());
    if center_resp.drag_started() || center_resp.dragged() {
        v.fx_drag = Some((i, k));
        if ui.input(|inp| inp.modifiers.alt) {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
        }
    }
    if v.fx_drag.is_some_and(|src| src != (i, k)) && ui.rect_contains_pointer(r) {
        let copy = ui.input(|inp| inp.modifiers.alt);
        if copy {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Copy);
        }
        g.rect_stroke(
            r,
            CornerRadius::same(4),
            Stroke::new(
                1.5,
                if copy {
                    crate::theme::ALLOY_CYAN
                } else {
                    crate::theme::selection()
                },
            ),
            StrokeKind::Inside,
        );
        if ui.input(|inp| inp.pointer.any_released()) {
            if let Some((src_i, src_k)) = v.fx_drag.take() {
                drop_insert(p, v, src_i, src_k, i, k, copy);
            }
            return;
        }
    }
    if center_resp.double_clicked() || (center_resp.clicked() && !off) {
        v.fx_window = Some((i, k));
        v.plugin_controls = false;
    }
    if missing {
        center_resp.clone().on_hover_text(missing_note(fx.hosted));
    }

    let chev_resp = ui.interact(chev_r, uid.with("chev"), Sense::click());
    let mut act = None;
    crate::plugin_picker::popup(&chev_resp).show(|ui| {
        ui.set_min_width(150.0);
        if ui.button(tr("Open")).clicked() {
            act = Some(InsertAct::Open);
            ui.close();
        }
        if fx.hosted != 0 && ui.button(tr("Controls")).clicked() {
            act = Some(InsertAct::Controls);
            ui.close();
        }
        if ui.selectable_label(fx.bypass, tr("Bypass")).clicked() {
            act = Some(InsertAct::Bypass);
            ui.close();
        }
        ui.add_enabled_ui(k > 0, |ui| {
            if ui.button(tr("Move Up")).clicked() {
                act = Some(InsertAct::Move(-1));
                ui.close();
            }
        });
        ui.add_enabled_ui(k + 1 < count, |ui| {
            if ui.button(tr("Move Down")).clicked() {
                act = Some(InsertAct::Move(1));
                ui.close();
            }
        });
        ui.separator();
        ui.menu_button(tr("Replace With"), |ui| {
            if let Some(pick) =
                crate::plugin_picker::show(ui, &mut v.picker_search, i == MASTER_STRIP)
            {
                act = Some(InsertAct::Replace(pick_insert(pick)));
                v.picker_search.clear();
                ui.close();
            }
        });
        if ui.button(tr("Remove")).clicked() {
            act = Some(InsertAct::Remove);
            ui.close();
        }
        if act.is_some() {
            ui.close();
        }
    });

    if let Some(act) = act {
        apply_insert(p, v, i, k, act);
    }
}

/// A new effect for a picker choice: one of Pro Wave's own, or a hosted plug-in, which joins
/// the session's rack (`crate::hosted_plugins`).
fn pick_insert(pick: crate::plugin_picker::Pick) -> Insert {
    match pick {
        crate::plugin_picker::Pick::Effect(kind) => Insert::new(kind),
        crate::plugin_picker::Pick::Hosted(info) => {
            Insert::new_hosted(crate::hosted_plugins::add(&info, None))
        }
    }
}

/// Moves or Alt-duplicates an FX insert from `(src_strip, src_slot)` to `(dst_strip, dst_slot)`.
pub fn drop_insert(
    p: &mut Project,
    v: &mut MixerView,
    src_strip: usize,
    src_slot: usize,
    dst_strip: usize,
    dst_slot: usize,
    copy: bool,
) {
    let Some(src_fx) = strip_inserts(p, src_strip).get(src_slot).copied() else {
        return;
    };
    if copy {
        let dst = if dst_strip == MASTER_STRIP {
            &mut p.master_inserts
        } else {
            let Some(t) = p.tracks.get_mut(dst_strip) else {
                return;
            };
            &mut t.inserts
        };
        if dst_slot < dst.len() {
            dst[dst_slot] = src_fx;
            v.fx_window = Some((dst_strip, dst_slot));
        } else if dst.len() < prowave_engine::MAX_INSERTS {
            dst.push(src_fx);
            v.fx_window = Some((dst_strip, dst.len() - 1));
        }
        p.song_rev = p.song_rev.wrapping_add(1);
        return;
    }

    if src_strip == dst_strip {
        let inserts = if src_strip == MASTER_STRIP {
            &mut p.master_inserts
        } else {
            let Some(t) = p.tracks.get_mut(src_strip) else {
                return;
            };
            &mut t.inserts
        };
        if src_slot < inserts.len() && dst_slot < inserts.len() && src_slot != dst_slot {
            inserts.swap(src_slot, dst_slot);
            if src_strip != MASTER_STRIP {
                if let Some(t) = p.tracks.get_mut(src_strip) {
                    t.auto.insert_swapped(src_slot, dst_slot);
                }
            }
            p.song_rev = p.song_rev.wrapping_add(1);
        }
        return;
    }

    // Cross-strip move: insert into destination, then remove from source.
    let added = {
        let dst = if dst_strip == MASTER_STRIP {
            &mut p.master_inserts
        } else {
            let Some(t) = p.tracks.get_mut(dst_strip) else {
                return;
            };
            &mut t.inserts
        };
        if dst_slot < dst.len() {
            dst[dst_slot] = src_fx;
            true
        } else if dst.len() < prowave_engine::MAX_INSERTS {
            dst.push(src_fx);
            true
        } else {
            false
        }
    };
    if added {
        apply_insert(p, v, src_strip, src_slot, InsertAct::Remove);
        p.song_rev = p.song_rev.wrapping_add(1);
    }
}

/// Carries out what the user chose in the menu of Audio FX slot `k` of track `i`. Choices that
/// do not fit (a slot that is not there) do nothing.
fn apply_insert(p: &mut Project, v: &mut MixerView, i: usize, k: usize, act: InsertAct) {
    // The Stereo Out strip has effects but no automation lanes.
    let (inserts, mut auto) = if i == MASTER_STRIP {
        (&mut p.master_inserts, None)
    } else {
        let Some(t) = p.tracks.get_mut(i) else {
            return;
        };
        (&mut t.inserts, Some(&mut t.auto))
    };
    let filled = k < inserts.len();
    match act {
        InsertAct::Add(insert) => {
            if inserts.len() < prowave_engine::MAX_INSERTS {
                inserts.push(insert);
                if v.open_plugin_on_insert {
                    v.fx_window = Some((i, inserts.len() - 1));
                }
            }
        }
        InsertAct::Replace(insert) if filled => {
            inserts[k] = insert;
            if let Some(a) = auto.as_mut() {
                a.insert_replaced(k);
            }
        }
        InsertAct::Remove if filled => {
            inserts.remove(k);
            if let Some(a) = auto.as_mut() {
                a.insert_removed(k);
            }
            v.fx_window = match v.fx_window {
                Some((t, s)) if t == i && s == k => None,
                Some((t, s)) if t == i && s > k => Some((t, s - 1)),
                other => other,
            };
        }
        InsertAct::Bypass if filled => inserts[k].bypass = !inserts[k].bypass,
        InsertAct::Open | InsertAct::Controls if filled => {
            v.fx_window = Some((i, k));
            v.plugin_controls = matches!(act, InsertAct::Controls);
        }
        InsertAct::Move(d) if filled => {
            let to = k as isize + d;
            if to < 0 || to as usize >= inserts.len() {
                return;
            }
            let to = to as usize;
            inserts.swap(k, to);
            if let Some(a) = auto.as_mut() {
                a.insert_swapped(k, to);
            }
            if v.fx_window == Some((i, k)) {
                v.fx_window = Some((i, to));
            } else if v.fx_window == Some((i, to)) {
                v.fx_window = Some((i, k));
            }
        }
        _ => {}
    }
}

/// The colour of an automation mode's label in the strip.
fn mode_colour(mode: AutoMode, held: bool) -> Color32 {
    match mode {
        AutoMode::Off => TEXT_DIM,
        AutoMode::Read => READ_GREEN,
        AutoMode::Touch | AutoMode::Latch if held => Color32::from_rgb(0xff, 0xa8, 0x3c),
        AutoMode::Touch | AutoMode::Latch => Color32::from_rgb(0xe6, 0x9a, 0x2e),
        AutoMode::Write => Color32::from_rgb(0xff, 0x5a, 0x4a),
    }
}

/// The strip's Automation slot: the mode, in its colour. Click to pick the mode or open the
/// Automation editor.
fn automation_slot(
    ui: &Ui,
    g: &Painter,
    r: Rect,
    p: &mut Project,
    v: &mut MixerView,
    i: usize,
    uid: egui::Id,
) {
    let (mode, held) = (p.tracks[i].auto.mode, p.tracks[i].auto.held.is_some());
    slot(g, r, tr(mode.label()), crate::theme::active_tokens().well_bg, mode_colour(mode, held));
    let has_lane = !p.tracks[i].auto.volume.is_empty() || !p.tracks[i].auto.pan.is_empty();
    if has_lane {
        // A small dot: this strip has automation.
        g.circle_filled(
            pos2(r.left() + 7.0, r.center().y),
            2.0,
            mode_colour(mode, held),
        );
    }
    let resp = ui.interact(r, uid, Sense::click());
    let mut picked = None;
    let mut open_editor = false;
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(150.0);
        for m in AutoMode::ALL {
            if ui.selectable_label(m == mode, tr(m.label())).clicked() {
                picked = Some(m);
                ui.close();
            }
        }
        ui.separator();
        if ui.button(tr("Show Automation")).clicked() {
            open_editor = true;
            ui.close();
        }
    });
    if let Some(m) = picked {
        let beat = p.position_beats;
        crate::automation::set_mode(&mut p.tracks[i], m, beat);
    }
    if open_editor {
        v.auto_editor.track = Some(i);
    }
}

/// How the strip's name is shown at the bottom.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum NameStyle {
    /// Coloured label (Mixer).
    Coloured,
    /// Plain text (Inspector).
    Plain,
}

pub(crate) fn capture_surround_panner(ctx: &egui::Context) {
    ctx.data_mut(|d| d.insert_temp(egui::Id::unique("surround-capture"), true));
}

fn surround_panner(ui: &Ui, rect: Rect, id: egui::Id, p: &mut Project, track: Option<usize>) {
    use prowave_engine::surround::{Layout as Surround, FRONT};
    let layout = p.surround.layout;
    let label = match layout {
        Surround::Stereo => "2.0",
        Surround::Surround51 if track.is_none() => "5.1",
        Surround::Surround71 if track.is_none() => "7.1",
        _ => "XY",
    };
    let response = ui
        .interact(rect, id, Sense::click())
        .on_hover_text(tr("Surround Panner"));
    let color = if layout == Surround::Stereo {
        theme::TEXT_MUTED
    } else {
        theme::accent()
    };
    ui.painter().rect_filled(
        rect,
        4.0,
        if response.hovered() {
            theme::active_tokens().well_bg
        } else {
            theme::active_tokens().canvas_bg
        },
    );
    ui.painter()
        .rect_stroke(rect, 4.0, theme::BORDER_STROKE, StrokeKind::Inside);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(11.0),
        color,
    );
    if track.is_none()
        && ui
            .ctx()
            .data_mut(|d| d.remove_temp::<bool>(egui::Id::unique("surround-capture")))
            .unwrap_or(false)
    {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
    }
    let popup = egui::Popup::from_toggle_button_response(&response);
    let popup = if track.is_none() && crate::website_shots::is_scene(ui.ctx(), "mixer") {
        popup.anchor(ui.ctx().content_rect().right_bottom() - vec2(300.0, 340.0))
    } else {
        popup
    };
    popup
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .show(|ui| {
            ui.set_min_width(198.0);
            ui.label(egui::RichText::new(tr("Surround Panner")).strong());
            if track.is_none() {
                ui.horizontal(|ui| {
                    for (layout, label) in
                        Surround::ALL.into_iter().zip([tr("Stereo"), "5.1", "7.1"])
                    {
                        ui.selectable_value(&mut p.surround.layout, layout, label);
                    }
                });
                ui.checkbox(&mut p.surround.binaural, tr("Binaural"));
            }
            if p.surround.layout != Surround::Stereo {
                let (point, default) = track.map_or((p.surround.offset, [0.0; 2]), |i| {
                    (p.tracks[i].surround_pan.unwrap_or(FRONT), FRONT)
                });
                let [mut x, mut y] = point.map(|v| v * 0.5 + 0.5);
                let (pad, _) = ui.allocate_exact_size(vec2(196.0, 118.0), Sense::hover());
                let changed = crate::widgets::daw_xy_pad(
                    ui,
                    pad,
                    id.with("xy"),
                    &mut x,
                    &mut y,
                    tr("Pan"),
                    tr("Depth"),
                    theme::accent(),
                );
                let reset = ui.button(tr("Reset")).clicked();
                if changed || reset {
                    let position = if reset {
                        default
                    } else {
                        [2.0 * x - 1.0, 2.0 * y - 1.0]
                    };
                    if let Some(i) = track {
                        p.tracks[i].surround_pan = (!reset).then_some(position);
                    } else {
                        p.surround.offset = position;
                    }
                }
            }
        });
}

pub fn channel_strip(
    ui: &Ui,
    g: &Painter,
    strip: Rect,
    key: StripKey,
    p: &mut Project,
    v: &mut MixerView,
    meters: &Meters,
    r: &Rows,
    ns: &'static str,
    name_style: NameStyle,
) {
    let g_strip = g.with_clip_rect(strip.intersect(g.clip_rect()));
    let g = &g_strip;
    let selected = matches!(key, StripKey::Track(i) if i == p.selected_track);
    let inactive = matches!(key, StripKey::Track(i)
        if p.is_muted(i) || crate::tracks_area::silenced_by_solo(p, i));
    let (plug, plug_text) = if inactive {
        (crate::theme::active_tokens().panel_fill, TEXT_DIM)
    } else {
        (crate::theme::accent(), Color32::WHITE)
    };
    // Whole-strip click selects (registered first so the controls on top win).
    if let StripKey::Track(i) = key {
        if ui
            .interact(strip, id(ns, (key, "strip")), Sense::click())
            .clicked()
        {
            p.selected_track = i;
        }
    }
    let (bg, corner_r) = if name_style == NameStyle::Plain {
        (crate::theme::active_tokens().panel_fill, 0.0)
    } else if selected {
        (crate::theme::active_tokens().well_bg, 0.0)
    } else {
        (crate::theme::active_tokens().panel_fill, 0.0)
    };
    g.rect_filled(strip, corner_r, bg);
    if name_style == NameStyle::Coloured {
        // Flush vertical hairline separator instead of boxed card outline.
        g.line_segment(
            [strip.right_top(), strip.right_bottom()],
            Stroke::new(1.0, crate::theme::active_tokens().canvas_bg),
        );
    }
    let inner_w = strip.width() - 8.0;
    let sx = strip.left() + 4.0;
    let row = |y: f32, h: f32| Rect::from_min_size(pos2(sx, y), vec2(inner_w, h));

    let (name, color, inserts, kind, instrument) = match key {
        StripKey::Track(i) => {
            let t = &p.tracks[i];
            let inst = if let Some(kind) = crate::studio_ui::kind(t) {
                Some(crate::studio_ui::name(kind))
            } else if t.hosted_instrument != 0 {
                Some(crate::hosted_plugins::name(t.hosted_instrument))
            } else if let Some(m) = t.marbble_inst.as_ref() {
                prowave_engine::marbble_dsp::instrument::find(&m.id).map(|inf| inf.name)
            } else if t.drums.is_some() {
                Some("Drum Machine")
            } else if t.deepwater.is_some() {
                Some("Deepwater")
            } else if t.bass808.is_some() {
                Some("808 Bass")
            } else if t.sampler.is_some() {
                Some("Sampler")
            } else if t.epiano.is_some() {
                Some("Electric Piano")
            } else if t.soundfont.is_some() {
                Some("SoundFont")
            } else {
                match t.instrument {
                    Some("ES2" | "Synthesizer") => Some(tr("Synthesizer")),
                    Some("Q-Sampler" | "Sample Player") => Some(tr("Sample Player")),
                    other => other,
                }
            };
            (
                t.name.clone(),
                t.color,
                t.inserts
                    .iter()
                    .map(|x| (x.name(), x.bypass))
                    .collect::<Vec<_>>(),
                Some(t.kind),
                inst,
            )
        }
        StripKey::StereoOut => (
            tr("Stereo Out").to_string(),
            OUT_PURPLE,
            p.master_inserts
                .iter()
                .map(|x| (x.name(), x.bypass))
                .collect(),
            None,
            None,
        ),
        StripKey::Master => (tr("Master").to_string(), MASTER_PINK, vec![], None, None),
    };
    let beat = p.position_beats;
    let eq_params = match key {
        StripKey::Track(i) => p.tracks[i]
            .inserts
            .iter()
            .find(|x| {
                matches!(
                    x.kind,
                    prowave_engine::FxKind::ChannelEq | prowave_engine::FxKind::MultiEq
                ) && !x.bypass
            })
            .map(|x| (x.kind, x.params)),
        StripKey::StereoOut => p
            .master_inserts
            .iter()
            .find(|x| {
                matches!(
                    x.kind,
                    prowave_engine::FxKind::ChannelEq | prowave_engine::FxKind::MultiEq
                ) && !x.bypass
            })
            .map(|x| (x.kind, x.params)),
        _ => None,
    };
    let reduction = match key {
        StripKey::Track(i) => meters.reduction.get(i).copied().unwrap_or(0.0),
        StripKey::StereoOut => meters.master_reduction,
        _ => 0.0,
    };

    // A VCA strip is a fader with Mute and Solo: none of the channel strip's slots.
    let vca_strip = kind == Some(TrackKind::Vca);
    if vca_strip && r.show_slots {
        g.text(
            pos2(strip.center().x, r.setting + 8.0),
            Align2::CENTER_CENTER,
            tr("VCA"),
            FontId::proportional(12.0),
            TEXT_DIM,
        );
    }
    let strip_latency_samples: usize = match key {
        StripKey::Track(i) => p.tracks[i]
            .inserts
            .iter()
            .filter(|x| !x.bypass)
            .map(|x| x.kind.latency_samples(48_000.0))
            .sum(),
        StripKey::StereoOut => p
            .master_inserts
            .iter()
            .filter(|x| !x.bypass)
            .map(|x| x.kind.latency_samples(48_000.0))
            .sum(),
        _ => 0,
    };
    if !vca_strip && r.show_slots {
        let setting_rect = row(r.setting, 16.0);
        if strip_latency_samples > 0 {
            let ms = strip_latency_samples as f32 / 48.0;
            let lat_text = format!("{ms:.1}ms");
            let font_lat = FontId::proportional(8.5);
            let font_set = FontId::proportional(10.0);
            slot(g, setting_rect, "", crate::theme::active_tokens().well_bg, TEXT);
            let lat_w = g
                .layout_no_wrap(lat_text.clone(), font_lat.clone(), Color32::WHITE)
                .size()
                .x
                + 4.0;
            let left_w = (setting_rect.width() - lat_w - 6.0).max(0.0);
            if left_w >= 14.0 {
                g.text(
                    pos2(setting_rect.left() + 4.0, setting_rect.center().y),
                    Align2::LEFT_CENTER,
                    elide(g, tr("Setting"), &font_set, left_w),
                    font_set,
                    TEXT,
                );
            }
            g.text(
                pos2(setting_rect.right() - 4.0, setting_rect.center().y),
                Align2::RIGHT_CENTER,
                lat_text,
                font_lat,
                crate::theme::highlight(),
            );
        } else {
            slot(g, setting_rect, tr("Setting"), crate::theme::active_tokens().well_bg, TEXT);
        }
        setting_menu(ui, setting_rect, p, v, key, id(ns, (key, "setting")));
        let is_inst_track = matches!(kind, Some(TrackKind::Instrument | TrackKind::Drummer));
        let compact_inst_top = is_inst_track && eq_params.is_none() && reduction <= 0.05;
        if !compact_inst_top {
            let gr_bar = row(r.gain_red + 1.0, 6.0);
            g.rect_filled(gr_bar, 1.0, crate::theme::active_tokens().well_bg);
            if reduction > 0.05 {
                // Gain reduction grows from the right, in orange.
                let w = gr_bar.width() * (reduction / 24.0).min(1.0);
                g.rect_filled(
                    Rect::from_min_max(pos2(gr_bar.right() - w, gr_bar.top()), gr_bar.max),
                    1.0,
                    if inactive {
                        METER_OFF
                    } else {
                        Color32::from_rgb(0xe6, 0xa0, 0x2a)
                    },
                );
            }
            let eq_r = row(r.eq, 24.0);
            let eq_resp = ui.interact(eq_r, id(ns, (key, "eq_thumb")), Sense::click());
            crate::quick_help::hover(ui.ctx(), &eq_resp, "eq_thumb");
            if eq_resp.hovered() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
            }
            eq_thumb(g, eq_r, eq_params, eq_resp.hovered());
            if eq_resp.clicked() {
                let ti = match key {
                    StripKey::Track(i) => i,
                    StripKey::StereoOut => MASTER_STRIP,
                    _ => usize::MAX - 1,
                };
                if ti != usize::MAX - 1 {
                    let ins = strip_inserts(p, ti);
                    if let Some(pos) = ins.iter().position(|x| {
                        matches!(
                            x.kind,
                            prowave_engine::FxKind::ChannelEq | prowave_engine::FxKind::MultiEq
                        )
                    }) {
                        if v.fx_window == Some((ti, pos)) {
                            v.fx_window = None;
                        } else {
                            v.fx_window = Some((ti, pos));
                            v.inst_window = None;
                            v.plugin_controls = false;
                        }
                    } else {
                        let inserts = if ti == MASTER_STRIP {
                            &mut p.master_inserts
                        } else if let Some(t) = p.tracks.get_mut(ti) {
                            &mut t.inserts
                        } else {
                            &mut p.master_inserts
                        };
                        if inserts.len() < prowave_engine::MAX_INSERTS {
                            inserts.insert(0, Insert::new(prowave_engine::FxKind::ChannelEq));
                            if let Some((t, s)) = v.fx_window {
                                if t == ti {
                                    v.fx_window = Some((t, s + 1));
                                }
                            }
                            v.fx_window = Some((ti, 0));
                            v.inst_window = None;
                            v.plugin_controls = false;
                        }
                    }
                }
            }
        }
        let input_r = if compact_inst_top {
            row(r.gain_red + 2.0, 18.0)
        } else {
            row(r.input, 16.0)
        };
        if compact_inst_top {
            let div_y = (r.fx - 4.0).max(input_r.bottom() + 4.0);
            g.line_segment(
                [pos2(input_r.left(), div_y), pos2(input_r.right(), div_y)],
                Stroke::new(1.0, crate::theme::active_tokens().border),
            );
        }
        match (kind, instrument) {
            (Some(TrackKind::Instrument | TrackKind::Drummer), inst_opt) => {
                let is_populated = inst_opt.is_some();
                let bypassed = match key {
                    StripKey::Track(i) => p.tracks[i].instrument_bypass,
                    _ => false,
                };
                let (label, bg, border, fg) = if let Some(inst) = inst_opt {
                    (
                        inst,
                        if bypassed || inactive {
                            crate::theme::active_tokens().panel_fill
                        } else {
                            Color32::from_rgb(0x14, 0x4d, 0x5c)
                        },
                        if bypassed || inactive {
                            Color32::from_rgb(0x3a, 0x3a, 0x40)
                        } else {
                            Color32::from_rgb(0x3a, 0x9b, 0xb5)
                        },
                        if bypassed || inactive {
                            TEXT_DIM
                        } else {
                            Color32::WHITE
                        },
                    )
                } else {
                    (
                        tr("Instrument"),
                        Color32::from_rgb(0x20, 0x26, 0x2b),
                        Color32::from_rgb(0x2f, 0x45, 0x4f),
                        TEXT_DIM,
                    )
                };
                g.rect_filled(input_r, CornerRadius::same(3), bg);
                g.rect_stroke(
                    input_r,
                    CornerRadius::same(3),
                    Stroke::new(1.0, border),
                    StrokeKind::Inside,
                );
                let inst_resp = ui.interact(input_r, id(ns, (key, "inst_slot")), Sense::click());
                let hov = inst_resp.hovered();
                let left_zone = Rect::from_min_max(
                    input_r.min,
                    pos2(
                        (input_r.left() + 14.0).min(input_r.right()),
                        input_r.bottom(),
                    ),
                );
                let right_zone = Rect::from_min_max(
                    pos2((input_r.right() - 16.0).max(input_r.left()), input_r.top()),
                    input_r.max,
                );
                let label_font = FontId::proportional(10.0);
                let pad_w = if is_populated && (hov || bypassed) {
                    30.0
                } else {
                    8.0
                };
                g.text(
                    input_r.center(),
                    Align2::CENTER_CENTER,
                    elide(g, label, &label_font, (input_r.width() - pad_w).max(0.0)),
                    label_font,
                    fg,
                );
                if is_populated && (hov || bypassed) {
                    g.circle_stroke(
                        left_zone.center(),
                        3.5,
                        Stroke::new(
                            1.2,
                            if bypassed {
                                Color32::from_rgb(0x88, 0x88, 0x90)
                            } else {
                                Color32::from_rgb(0x70, 0xe0, 0xf8)
                            },
                        ),
                    );
                }
                if is_populated && hov {
                    g.text(
                        right_zone.center(),
                        Align2::CENTER_CENTER,
                        "▾",
                        FontId::proportional(9.5),
                        Color32::from_rgb(0xd0, 0xe8, 0xf0),
                    );
                }
                if hov {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::PointingHand);
                }
                let popup_id = id(ns, (key, "inst_menu"));
                let mut open_menu = inst_resp.secondary_clicked();
                if inst_resp.clicked() {
                    let pt = inst_resp.interact_pointer_pos();
                    if !is_populated {
                        open_menu = true;
                    } else if let Some(pt) = pt {
                        if left_zone.contains(pt) {
                            if let StripKey::Track(i) = key {
                                p.tracks[i].instrument_bypass = !p.tracks[i].instrument_bypass;
                            }
                        } else if right_zone.contains(pt) {
                            open_menu = true;
                        } else if let StripKey::Track(i) = key {
                            open_menu |= !v.request_instrument_editor(p, i);
                        }
                    }
                }
                if open_menu {
                    egui::Popup::open_id(ui.ctx(), popup_id);
                }
                if let StripKey::Track(i) = key {
                    egui::Popup::from_toggle_button_response(&inst_resp)
                        .id(popup_id)
                        .open_memory(None)
                        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
                        .show(|ui| {
                            if ui.button(tr("No Plug-in")).clicked() {
                                p.tracks[i].studio_inst = None;
                                p.tracks[i].marbble_inst = None;
                                p.tracks[i].soundfont = None;
                                p.tracks[i].sampler = None;
                                p.tracks[i].epiano = None;
                                p.tracks[i].drums = None;
                                p.tracks[i].bass808 = None;
                                p.tracks[i].hosted_instrument = 0;
                                p.tracks[i].instrument = None;
                                p.tracks[i].instrument_bypass = false;
                                ui.close();
                            }
                            ui.separator();
                            if crate::studio_ui::menu(ui, &mut p.tracks[i]) {
                                v.show_studio_inst = Some(i);
                                ui.close();
                            }
                            for info in prowave_engine::marbble_dsp::instrument::registry() {
                                let active = p.tracks[i]
                                    .marbble_inst
                                    .as_ref()
                                    .is_some_and(|m| m.id == info.id);
                                if ui.selectable_label(active, info.name).clicked() {
                                    p.tracks[i].studio_inst = None;
                                    p.tracks[i].marbble_inst =
                                        Some(crate::model::MarbbleInstUse::new(info.id));
                                    p.tracks[i].soundfont = None;
                                    p.tracks[i].sampler = None;
                                    p.tracks[i].epiano = None;
                                    p.tracks[i].drums = None;
                                    p.tracks[i].bass808 = None;
                                    p.tracks[i].hosted_instrument = 0;
                                    p.tracks[i].instrument_bypass = false;
                                    v.show_marbble_inst = Some(i);
                                    ui.close();
                                }
                            }
                            ui.separator();
                            if ui.button(tr("Electric Piano")).clicked() {
                                p.tracks[i].studio_inst = None;
                                p.tracks[i].epiano = Some(crate::model::EPianoUse::default());
                                p.tracks[i].marbble_inst = None;
                                p.tracks[i].soundfont = None;
                                p.tracks[i].sampler = None;
                                p.tracks[i].drums = None;
                                p.tracks[i].bass808 = None;
                                p.tracks[i].hosted_instrument = 0;
                                p.tracks[i].instrument_bypass = false;
                                ui.close();
                            }
                            if ui.button("808 Bass").clicked() {
                                p.tracks[i].studio_inst = None;
                                p.tracks[i].bass808 = Some(prowave_engine::Bass808Spec::default());
                                p.tracks[i].marbble_inst = None;
                                p.tracks[i].soundfont = None;
                                p.tracks[i].sampler = None;
                                p.tracks[i].epiano = None;
                                p.tracks[i].drums = None;
                                p.tracks[i].hosted_instrument = 0;
                                p.tracks[i].instrument_bypass = false;
                                v.show_bass808 = Some(i);
                                ui.close();
                            }
                            if ui.button(tr("Drum Machine")).clicked() {
                                p.tracks[i].studio_inst = None;
                                p.tracks[i].drums = Some(crate::drum_kit::DrumsUse::default_for_user());
                                p.tracks[i].marbble_inst = None;
                                p.tracks[i].sampler = None;
                                p.tracks[i].epiano = None;
                                p.tracks[i].soundfont = None;
                                p.tracks[i].bass808 = None;
                                p.tracks[i].hosted_instrument = 0;
                                p.tracks[i].instrument_bypass = false;
                                v.show_drum_machine = Some(i);
                                ui.close();
                            }
                        });
                }
            }
            // An aux strip's input is the bus it listens to: Aux 1 takes Bus 1, and so on.
            (Some(TrackKind::Aux), _) => {
                let n = match key {
                    StripKey::Track(i) => p.aux_bus_of(i),
                    _ => 1,
                };
                let text = if n == 0 {
                    String::new()
                } else {
                    trf("Bus {}", &[&n])
                };
                slot(g, input_r, &text, plug, plug_text);
            }
            // An external MIDI strip shows where its notes go: the port and the channel.
            (Some(TrackKind::ExternalMidi), _) => {
                let text = match key {
                    StripKey::Track(i) => {
                        let t = &p.tracks[i];
                        let port = t
                            .midi_port
                            .clone()
                            .unwrap_or_else(|| tr("No Port").to_string());
                        format!("{port} · {}", t.midi_channel)
                    }
                    _ => String::new(),
                };
                let fitted = elide(g, &text, &FontId::proportional(10.5), input_r.width() - 8.0);
                slot(g, input_r, &fitted, plug, plug_text);
            }
            (Some(TrackKind::Audio), _) => {
                if let StripKey::Track(i) = key {
                    let slot_id = id(ns, (key, "input"));
                    input_slot(ui, g, input_r, p, &mut v.inputs, i, slot_id);
                }
            }
            _ => slot(g, input_r, "", crate::theme::active_tokens().well_bg, TEXT),
        }
        for k in 0..r.fx_rows {
            let rr = row(r.fx + k as f32 * 17.0, 15.0);
            match key {
                StripKey::Track(i) => {
                    insert_slot(ui, g, rr, p, v, i, k, id(ns, (key, "fx", k)), inactive)
                }
                StripKey::StereoOut => insert_slot(
                    ui,
                    g,
                    rr,
                    p,
                    v,
                    MASTER_STRIP,
                    k,
                    id(ns, (key, "fx", k)),
                    inactive,
                ),
                _ => match inserts.get(k) {
                    Some((fx, _)) => slot(g, rr, fx, plug, plug_text),
                    None if k == inserts.len() => slot(g, rr, "", crate::theme::active_tokens().well_bg, TEXT),
                    None => {}
                },
            }
        }
        let captions = name_style == NameStyle::Plain;
        match key {
            // An Aux strip takes its signal from a bus: it has no sends of its own.
            StripKey::Track(i) if p.tracks[i].kind != TrackKind::Aux => {
                let area = row(r.sends, 16.0);
                if let Some(bus) = send_slots(
                    ui,
                    g,
                    area,
                    r.sends,
                    r.send_rows,
                    &mut p.tracks[i].sends,
                    id(ns, (key, "send")),
                    inactive,
                ) {
                    p.ensure_aux_for_bus(bus);
                }
            }
            StripKey::StereoOut => slot(g, row(r.sends, 16.0), "", crate::theme::active_tokens().well_bg, TEXT),
            _ => {}
        }
        if captions {
            match key {
                StripKey::Track(i) if p.tracks[i].kind != TrackKind::Aux => {
                    let used = p.tracks[i].sends.len();
                    if used < r.send_rows {
                        caption(g, row(r.sends + used as f32 * 17.0, 16.0), tr("Sends"));
                    }
                }
                // Logic's output strip has a Group slot too; it stays empty here (the Stereo
                // Out strip belongs to no group).
                StripKey::StereoOut => {
                    slot(g, row(r.group, 16.0), "", crate::theme::active_tokens().well_bg, TEXT);
                    caption(g, row(r.group, 16.0), tr("Group"));
                }
                _ => {}
            }
        }
        if let StripKey::Track(_) = key {
            let out = if name_style == NameStyle::Plain {
                tr("Stereo Out")
            } else {
                tr("St Out")
            };
            if let StripKey::Track(i) = key {
                output_slot(
                    ui,
                    g,
                    row(r.output, 16.0),
                    p,
                    i,
                    out,
                    id(ns, (key, "output")),
                );
                group_slot(ui, g, row(r.group, 16.0), p, i, id(ns, (key, "vca")));
                let grouped =
                    p.tracks[i].group.is_some_and(|g| g < p.groups.len()) || p.vca_of(i).is_some();
                if name_style == NameStyle::Plain && !grouped {
                    caption(g, row(r.group, 16.0), tr("Group"));
                }
            }
        }
        if matches!(key, StripKey::StereoOut | StripKey::Master) {
            let rr = row(r.automation, 16.0);
            slot(
                g,
                rr,
                tr("Read"),
                crate::theme::active_tokens().well_bg,
                Color32::from_rgb(0xa8, 0x9c, 0xf2),
            );
            g.rect_stroke(
                rr,
                3.0,
                Stroke::new(1.0, Color32::from_rgb(0x6a, 0x5a, 0xc0)),
                StrokeKind::Inside,
            );
        } else if let StripKey::Track(i) = key {
            automation_slot(
                ui,
                g,
                row(r.automation, 16.0),
                p,
                v,
                i,
                id(ns, (key, "auto")),
            );
        }
    }
    let pan_c = pos2(strip.center().x, r.pan + 13.0);
    let surround_rect = Rect::from_center_size(pan_c, vec2(strip.width().min(46.0) - 4.0, 22.0));
    match key {
        _ if vca_strip => {}
        StripKey::StereoOut => {
            surround_panner(ui, surround_rect, id(ns, (key, "pan")), p, None);
        }
        StripKey::Track(i) if p.surround.layout != prowave_engine::surround::Layout::Stereo => {
            surround_panner(ui, surround_rect, id(ns, (key, "pan")), p, Some(i));
        }
        StripKey::Track(i) => {
            let t = &p.tracks[i];
            let shown = crate::automation::shown_value(t, AutoTarget::Pan, beat);
            let editable = crate::automation::editable(t, AutoTarget::Pan);
            let m = pan_knob(ui, g, pan_c, id(ns, (key, "pan")), shown, editable);
            if let Some(value) = m.value {
                let delta = value - shown;
                crate::automation::moved(&mut p.tracks[i], AutoTarget::Pan, value);
                for j in p.group_mates(i, |g| g.pan) {
                    let to = p.tracks[j].pan + delta;
                    crate::automation::moved(&mut p.tracks[j], AutoTarget::Pan, to);
                }
            }
            if m.stopped {
                let playing = p.playing;
                for j in std::iter::once(i).chain(p.group_mates(i, |g| g.pan)) {
                    crate::automation::released(&mut p.tracks[j], AutoTarget::Pan, beat, playing);
                }
            }
        }
        _ => {
            pan_knob(ui, g, pan_c, id(ns, (key, "pan")), 0.0, false);
        }
    }

    // Volume (dB) and peak-hold readouts.
    // Sends on Faders: the fader sets the strip's send to that bus instead of its level.
    let send_bus = match key {
        StripKey::Track(i) if !matches!(p.tracks[i].kind, TrackKind::Aux | TrackKind::Vca) => {
            v.sends_on_faders
        }
        _ => None,
    };
    let send_db = |sends: &[SendSlot], bus: u16| {
        let level = sends
            .iter()
            .find(|s| s.bus == Some(bus))
            .map_or(0.0, |s| s.level);
        lin_to_db(prowave_engine::send_gain(level)).max(-60.0)
    };
    let vol_db = match key {
        StripKey::Track(i) => match send_bus {
            Some(bus) => send_db(&p.tracks[i].sends, bus),
            None => crate::automation::shown_value(&p.tracks[i], AutoTarget::Volume, beat),
        },
        StripKey::StereoOut => lin_to_db(p.master_vol).max(-60.0),
        StripKey::Master => 0.0,
    };
    let peaks = match key {
        StripKey::Track(i) => meters.tracks.get(i).copied().unwrap_or((0.0, 0.0)),
        _ => meters.master,
    };
    let hold = v.peak_hold.entry(key).or_insert(0.0);
    *hold = hold.max(peaks.0.max(peaks.1));
    let is_master = matches!(key, StripKey::StereoOut | StripKey::Master);
    let gap = 4.0;
    let half = ((inner_w - gap) / 2.0).floor();
    let vol_r = Rect::from_min_size(pos2(sx, r.db), vec2(half, 16.0));
    let pk_r = Rect::from_min_size(pos2(sx + half + gap, r.db), vec2(half, 16.0));

    let tokens = crate::theme::active_tokens();
    let vol_text = format!("{vol_db:.1}");
    let font_mono = FontId::monospace(9.5);
    // Always draw both balanced dark readout pills so the row never leaves a lopsided hole.
    let show_vol = v.show_fader_db;
    let hold_db = lin_to_db(*hold);
    let (pk_text, pk_col) = if *hold <= 1e-5 {
        ("--".to_string(), tokens.text_muted.gamma_multiply(0.5))
    } else {
        (format!("{hold_db:.1}"), meter_colour(hold_db))
    };
    if show_vol {
        g.rect_filled(vol_r, CornerRadius::same(2), tokens.canvas_bg);
        g.text(
            vol_r.center(),
            Align2::CENTER_CENTER,
            &vol_text,
            font_mono.clone(),
            tokens.text_primary,
        );
        g.rect_filled(pk_r, CornerRadius::same(2), tokens.canvas_bg);
        g.text(
            pk_r.center(),
            Align2::CENTER_CENTER,
            &pk_text,
            font_mono,
            pk_col,
        );
    } else if *hold > 1e-5 {
        let single_r = Rect::from_min_size(pos2(sx, r.db), vec2(inner_w, 16.0));
        g.rect_filled(single_r, CornerRadius::same(2), tokens.canvas_bg);
        g.text(
            single_r.center(),
            Align2::CENTER_CENTER,
            &pk_text,
            font_mono,
            pk_col,
        );
    }
    let pk_resp = ui.interact(pk_r, id(ns, (key, "peak")), Sense::click());
    if pk_resp.clicked() {
        *hold = 0.0;
    }
    if is_master {
        let lufs_str = if meters.master_lufs_integrated > -100.0 {
            format!("{:.1} LUFS", meters.master_lufs_integrated)
        } else {
            "-∞ LUFS".to_string()
        };
        let tp_str = if meters.master_true_peak_db > -100.0 {
            format!("{:.1} dB TP", meters.master_true_peak_db)
        } else {
            "-∞ dB TP".to_string()
        };
        pk_resp.on_hover_ui(|ui| {
            ui.set_max_width(220.0);
            ui.label(format!(
                "Master Loudness:\n• Integrated: {lufs_str}\n• True Peak: {tp_str}\n(Click peak pill to reset)"
            ));
        });
    }

    // Fader + scale + meter + M/S + Name (all anchored off strip.bottom() with 0.0px drift).
    let name_h = NAME_H;
    let name_top = strip.bottom() - name_h;
    let by = name_top - MS_GAP - MS_H;
    let min_fader_top = r.fader_top;
    let max_fader_bottom = by - 6.0;
    let fader_bottom = max_fader_bottom.max(min_fader_top + MIN_FADER_H);
    let fader_area = Rect::from_min_max(
        pos2(sx, min_fader_top),
        pos2(strip.right() - 4.0, fader_bottom),
    );
    let fader_free = match key {
        StripKey::Track(i) => {
            send_bus.is_some() || crate::automation::editable(&p.tracks[i], AutoTarget::Volume)
        }
        StripKey::StereoOut => true,
        StripKey::Master => false,
    };
    let moved = fader_and_meter(
        ui,
        g,
        fader_area,
        id(ns, (key, "fader")),
        vol_db,
        fader_free,
        peaks,
        inactive,
    );
    if let Some(db) = moved.value {
        match key {
            StripKey::Track(i) => match send_bus {
                Some(bus) => {
                    set_send_level(&mut p.tracks[i].sends, bus, db);
                    p.ensure_aux_for_bus(bus);
                }
                None => {
                    let delta = db - vol_db;
                    crate::automation::moved(&mut p.tracks[i], AutoTarget::Volume, db);
                    for j in p.group_mates(i, |g| g.volume) {
                        let to = p.tracks[j].volume_db + delta;
                        crate::automation::moved(&mut p.tracks[j], AutoTarget::Volume, to);
                    }
                }
            },
            StripKey::StereoOut => p.master_vol = 10f32.powf(db / 20.0).min(2.0),
            StripKey::Master => {}
        }
    }
    if let (true, StripKey::Track(i), None) = (moved.stopped, key, send_bus) {
        let playing = p.playing;
        for j in std::iter::once(i).chain(p.group_mates(i, |g| g.volume)) {
            crate::automation::released(&mut p.tracks[j], AutoTarget::Volume, beat, playing);
        }
    }

    // M / S row aligned mathematically with the left margin "Mute / Solo" label.
    let bw = (inner_w - 6.0) / 2.0;
    let m_r = Rect::from_min_size(pos2(sx, by), vec2(bw, MS_H));
    let s_r = Rect::from_min_size(pos2(sx + bw + 6.0, by), vec2(bw, MS_H));
    match key {
        StripKey::Track(i) => {
            let mute = p.tracks[i].mute;
            let solo = p.tracks[i].solo;
            if small_button(ui, g, m_r, id(ns, (key, "m")), "M", mute, MUTE_ON) {
                p.set_mute(i, !mute);
            }
            if small_button(ui, g, s_r, id(ns, (key, "s")), "S", solo, SOLO_ON) {
                p.set_solo(i, !solo);
            }
        }
        _ => {
            slot(g, m_r, "M", crate::theme::active_tokens().well_bg, TEXT_DIM);
            if key == StripKey::StereoOut {
                if small_button(
                    ui,
                    g,
                    s_r,
                    id(ns, (key, "bnc")),
                    tr("Bnc"),
                    false,
                    Color32::from_rgb(0x38, 0x38, 0x3c),
                ) {
                    v.bounce_cmd = true;
                }
            }
        }
    }

    // Name: taller full-width colored track name plate with 2-line wrapped centered text.
    let name_r = Rect::from_min_max(pos2(strip.left(), strip.bottom() - name_h), strip.max);
    let font = FontId::proportional(10.0);
    let corner = egui::CornerRadius {
        nw: 0,
        ne: 0,
        sw: 3,
        se: 3,
    };
    let (plate_fill, plate_edge, text_col) = match name_style {
        NameStyle::Coloured => (
            color.lerp_to_gamma(tokens.canvas_bg, 0.22),
            color.lerp_to_gamma(tokens.text_primary, 0.22),
            tokens.text_primary,
        ),
        NameStyle::Plain => (
            tokens.chrome_bg,
            tokens.text_muted.gamma_multiply(0.25),
            tokens.text_primary,
        ),
    };
    g.rect_filled(name_r, corner, plate_fill);
    g.line_segment(
        [name_r.left_top(), name_r.right_top()],
        Stroke::new(1.2, plate_edge),
    );
    let mut job =
        egui::text::LayoutJob::simple(name.clone(), font, text_col, (name_r.width() - 10.0).max(10.0));
    job.halign = egui::Align::Center;
    job.wrap = egui::text::TextWrapping {
        max_width: (name_r.width() - 10.0).max(10.0),
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    let galley = g.layout_job(job);
    let text_pos = pos2(name_r.center().x, name_r.center().y - galley.size().y * 0.5);
    g.with_clip_rect(name_r)
        .galley(text_pos, galley, text_col);
    if key == StripKey::StereoOut && name_style == NameStyle::Coloured {
        g.rect_stroke(
            strip,
            2.0,
            Stroke::new(1.0, tokens.accent_highlight.gamma_multiply(0.55)),
            StrokeKind::Inside,
        );
    }
    if selected && name_style == NameStyle::Coloured {
        g.rect_stroke(
            strip,
            2.0,
            Stroke::new(1.0, Color32::from_gray(0x8a)),
            StrokeKind::Inside,
        );
    }
}

/// Sets the send to `bus` from a fader position in dB (a new send is made when needed, and
/// one turned right down is taken away).
fn set_send_level(sends: &mut Vec<SendSlot>, bus: u16, db: f32) {
    let level = if db <= -59.5 {
        0.0
    } else {
        (10f32.powf(db / 20.0) / 2.0).sqrt().clamp(0.0, 1.0)
    };
    match sends.iter().position(|s| s.bus == Some(bus)) {
        Some(k) => sends[k].level = level,
        None if level > 0.0 && sends.len() < MAX_SENDS => sends.push(SendSlot {
            bus: Some(bus),
            level,
            pre: false,
        }),
        None => {}
    }
}

/// The strip's Group slot: the mix group of the track, else the VCA track that moves its level
/// (empty for none). Click to pick a mix group, make a new one, change what the group moves
/// together, or pick one of the project's VCA tracks.
/// A strip's Setting slot: copy, paste or clear what is on the strip.
fn setting_menu(ui: &Ui, r: Rect, p: &mut Project, v: &mut MixerView, key: StripKey, id: egui::Id) {
    let resp = ui.interact(r, id, Sense::click());
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(180.0);
        let can_copy = match key {
            StripKey::Track(i) => i < p.tracks.len(),
            StripKey::StereoOut => true,
            _ => false,
        };
        if ui
            .add_enabled(can_copy, egui::Button::new(tr("Copy Channel Strip")))
            .clicked()
        {
            match key {
                StripKey::Track(i) => {
                    let t = &p.tracks[i];
                    v.copied = Some(CopiedStrip {
                        inserts: t.inserts.clone(),
                        sends: t.sends.clone(),
                        volume_db: t.volume_db,
                        pan: t.pan,
                    });
                }
                StripKey::StereoOut => {
                    v.copied = Some(CopiedStrip {
                        inserts: p.master_inserts.clone(),
                        sends: Vec::new(),
                        volume_db: lin_to_db(p.master_vol),
                        pan: 0.0,
                    });
                }
                _ => {}
            }
            ui.close();
        }
        let paste = egui::Button::new(tr("Paste Channel Strip"));
        if ui.add_enabled(v.copied.is_some(), paste).clicked() {
            if let Some(c) = v.copied.clone() {
                match key {
                    StripKey::Track(i) => {
                        let t = &mut p.tracks[i];
                        t.inserts = c.inserts;
                        t.sends = c.sends;
                        t.volume_db = c.volume_db;
                        t.pan = c.pan;
                    }
                    StripKey::StereoOut => {
                        p.master_inserts = c.inserts;
                        p.master_vol = 10f32.powf(c.volume_db / 20.0).min(2.0);
                    }
                    _ => {}
                }
            }
            ui.close();
        }
        ui.separator();
        if ui.button(tr("Reset Channel Strip")).clicked() {
            match key {
                StripKey::Track(i) => {
                    let t = &mut p.tracks[i];
                    t.inserts.clear();
                    t.sends.clear();
                    t.volume_db = 0.0;
                    t.pan = 0.0;
                }
                StripKey::StereoOut => {
                    p.master_inserts.clear();
                    p.master_vol = 1.0;
                }
                _ => {}
            }
            ui.close();
        }
        ui.separator();
        ui.menu_button("Channel Strip Presets", |ui| {
            let presets = [
                (
                    "Clean Vocal",
                    vec![
                        Insert::new(prowave_engine::FxKind::ChannelEq),
                        Insert::new(prowave_engine::FxKind::Compressor),
                    ],
                ),
                (
                    "Acoustic Guitar",
                    vec![
                        Insert::new(prowave_engine::FxKind::ChannelEq),
                        Insert::new(prowave_engine::FxKind::Chorus),
                    ],
                ),
                (
                    "Punchy Drums",
                    vec![
                        Insert::new(prowave_engine::FxKind::ChannelEq),
                        Insert::new(prowave_engine::FxKind::Compressor),
                        Insert::new(prowave_engine::FxKind::Overdrive),
                    ],
                ),
                (
                    "Bass DI",
                    vec![
                        Insert::new(prowave_engine::FxKind::ChannelEq),
                        Insert::new(prowave_engine::FxKind::Compressor),
                    ],
                ),
                (
                    "Mastering Chain",
                    vec![
                        Insert::new(prowave_engine::FxKind::ChannelEq),
                        Insert::new(prowave_engine::FxKind::Compressor),
                        Insert::new(prowave_engine::FxKind::Limiter),
                    ],
                ),
            ];
            for (name, inserts) in presets {
                if ui.button(name).clicked() {
                    match key {
                        StripKey::Track(i) => {
                            let t = &mut p.tracks[i];
                            t.inserts = inserts;
                            t.volume_db = 0.0;
                            t.pan = 0.0;
                        }
                        StripKey::StereoOut => {
                            p.master_inserts = inserts;
                            p.master_vol = 1.0;
                        }
                        _ => {}
                    }
                    ui.close();
                }
            }
        });
    });
}

/// A strip's Output slot: Stereo Out or a bus (an Aux strip plays that bus). An Aux strip
/// always goes to Stereo Out.
fn output_slot(
    ui: &Ui,
    g: &Painter,
    r: Rect,
    p: &mut Project,
    i: usize,
    stereo_out: &str,
    id: egui::Id,
) {
    let current = p.tracks[i].output;
    let text = if current == 0 {
        stereo_out.to_string()
    } else {
        trf("Bus {}", &[&current])
    };
    slot(g, r, &text, crate::theme::active_tokens().well_bg, TEXT);
    if p.tracks[i].kind == TrackKind::Aux {
        return;
    }
    let resp = ui.interact(r, id, Sense::click());
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(120.0);
        if ui
            .selectable_label(current == 0, tr("Stereo Out"))
            .clicked()
        {
            p.tracks[i].output = 0;
            ui.close();
        }
        // The first buses (a bus past them is set from the project or the send menus).
        for bus in 1..=MENU_BUSES {
            if ui
                .selectable_label(current == bus, trf("Bus {}", &[&bus]))
                .clicked()
            {
                p.tracks[i].output = bus;
                p.ensure_aux_for_bus(bus);
                ui.close();
            }
        }
    });
}

/// An audio strip's Input slot: which inputs the track records, and from which device.
fn input_slot(
    ui: &Ui,
    g: &Painter,
    r: Rect,
    p: &mut Project,
    inputs: &mut crate::audio_rec::InputChoice,
    i: usize,
    id: egui::Id,
) {
    use crate::audio_rec::input_label;
    use prowave_engine::InputSource;
    let source = p.tracks[i].input;
    slot(g, r, "", crate::theme::active_tokens().well_bg, TEXT);
    // One ring for a mono input, two for a stereo pair; keep label strictly right of the rings.
    let stereo = matches!(source, InputSource::Stereo(_));
    let ring = pos2(r.left() + 9.0, r.center().y);
    g.circle_stroke(ring, 3.5, stroke(TEXT));
    if stereo {
        g.circle_stroke(ring + vec2(3.5, 0.0), 3.5, stroke(TEXT));
    }
    let text_left = r.left() + if stereo { 20.0 } else { 16.0 };
    let text_r = Rect::from_min_max(pos2(text_left, r.top()), pos2(r.right() - 3.0, r.bottom()));
    if text_r.width() > 6.0 {
        let font = FontId::proportional(10.0);
        g.text(
            text_r.center(),
            Align2::CENTER_CENTER,
            elide(g, &input_label(source), &font, text_r.width()),
            font,
            TEXT,
        );
    }
    let resp = ui.interact(r, id, Sense::click());
    if resp.clicked() {
        inputs.refresh();
    }
    let channels = inputs.channels();
    let (mut picked, mut device) = (None, None);
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(150.0);
        let mut item = |ui: &mut Ui, s: InputSource| {
            if ui.selectable_label(s == source, input_label(s)).clicked() {
                picked = Some(s);
                ui.close();
            }
        };
        for c in 0..channels {
            item(ui, InputSource::Mono(c));
        }
        ui.separator();
        for c in (0..channels.saturating_sub(1)).step_by(2) {
            item(ui, InputSource::Stereo(c));
        }
        ui.separator();
        ui.menu_button(tr("Input Device"), |ui| {
            if ui
                .selectable_label(inputs.device.is_none(), tr("System Default"))
                .clicked()
            {
                device = Some(None);
                ui.close();
            }
            for d in &inputs.devices {
                let on = inputs.device.as_deref() == Some(d.id.as_str());
                if ui.selectable_label(on, &d.name).clicked() {
                    device = Some(Some(d.id.clone()));
                    ui.close();
                }
            }
            if inputs.devices.is_empty() {
                ui.label(tr("No audio input found"));
            }
        });
    });
    if let Some(s) = picked {
        p.tracks[i].input = s;
    }
    if let Some(d) = device {
        inputs.pick(d);
    }
}

fn group_slot(ui: &Ui, g: &Painter, r: Rect, p: &mut Project, i: usize, id: egui::Id) {
    let group = p.tracks[i].group.filter(|g| *g < p.groups.len());
    let name = match group {
        Some(g) => p.groups[g].name.clone(),
        None => p.vca_of(i).map(|v| v.name.clone()).unwrap_or_default(),
    };
    let fill = if name.is_empty() {
        crate::theme::active_tokens().well_bg
    } else {
        crate::theme::active_tokens().well_bg
    };
    slot(
        g,
        r,
        &elide(g, &name, &FontId::proportional(10.5), r.width() - 8.0),
        fill,
        TEXT,
    );
    let vcas: Vec<(usize, String)> = p
        .tracks
        .iter()
        .enumerate()
        .filter(|(_, t)| t.kind == TrackKind::Vca)
        .map(|(j, t)| (j, t.name.clone()))
        .collect();
    let resp = ui.interact(r, id, Sense::click());
    let current = p.tracks[i].vca;
    let mut picked = None;
    let mut group_pick: Option<Option<usize>> = None;
    let mut new_group = false;
    let mut delete = None;
    let names: Vec<String> = p.groups.iter().map(|g| g.name.clone()).collect();
    egui::Popup::menu(&resp).show(|ui| {
        ui.set_min_width(150.0);
        if ui
            .selectable_label(group.is_none(), tr("No Group"))
            .clicked()
        {
            group_pick = Some(None);
            ui.close();
        }
        for (k, name) in names.iter().enumerate() {
            if ui.selectable_label(group == Some(k), name).clicked() {
                group_pick = Some(Some(k));
                ui.close();
            }
        }
        if ui.button(tr("New Group")).clicked() {
            new_group = true;
            ui.close();
        }
        if let Some(k) = group {
            ui.menu_button(tr("Group Settings"), |ui| {
                let grp = &mut p.groups[k];
                ui.checkbox(&mut grp.volume, tr("Volume"));
                ui.checkbox(&mut grp.pan, tr("Pan"));
                ui.checkbox(&mut grp.mute, tr("Mute"));
                ui.checkbox(&mut grp.solo, tr("Solo"));
            });
            if ui.button(tr("Delete Group")).clicked() {
                delete = Some(k);
                ui.close();
            }
        }
        if !vcas.is_empty() {
            ui.separator();
            if ui
                .selectable_label(current.is_none(), tr("No VCA"))
                .clicked()
            {
                picked = Some(None);
                ui.close();
            }
            for (j, name) in &vcas {
                if ui.selectable_label(current == Some(*j), name).clicked() {
                    picked = Some(Some(*j));
                    ui.close();
                }
            }
        }
    });
    if let Some(vca) = picked {
        p.assign_vca(i, vca);
    }
    if let Some(pick) = group_pick {
        p.assign_group(i, pick);
    }
    if new_group {
        let n = p.groups.len() + 1;
        if let Some(k) = p.add_group(&format!("Group {n}")) {
            p.assign_group(i, Some(k));
        }
    }
    if let Some(k) = delete {
        p.delete_group(k);
    }
}

fn toolbar(ui: &Ui, p: &mut Project, s: &mut UiState, bar: Rect) {
    const NS: &str = "mixer_toolbar";
    let g = ui.painter_at(bar);
    g.rect_filled(bar, 0.0, crate::theme::active_tokens().chrome_bg);
    g.line_segment(
        [bar.left_bottom(), bar.right_bottom()],
        Stroke::new(1.0, Color32::from_gray(0x24)),
    );
    let cy = bar.center().y;
    back_chevron(&g, pos2(bar.left() + 16.0, cy));
    let (can_undo, can_redo) = (s.can_undo, s.can_redo);
    let mut undo_pick = None;
    let v = &mut s.mixer;
    v.open_plugin_on_insert = s.app_settings.open_plugin_on_insert;
    v.show_fader_db = s.app_settings.show_fader_db;

    let mut x = bar.left() + 32.0;
    let (edit, w) = menu_title(ui, &g, x, cy, tr("Edit"), id(NS, "Edit"));
    x += w + 2.0;
    egui::Popup::menu(&edit).show(|ui| {
        ui.set_min_width(220.0);
        crate::widgets::undo_items(ui, can_undo, can_redo, &mut undo_pick);
        if ui.button(tr("Copy Channel Strip")).clicked() {
            if let Some(t) = p.tracks.get(p.selected_track) {
                v.copied = Some(CopiedStrip {
                    inserts: t.inserts.clone(),
                    sends: t.sends.clone(),
                    volume_db: t.volume_db,
                    pan: t.pan,
                });
            }
            ui.close();
        }
        let can_paste = v.copied.is_some() && !p.tracks.is_empty();
        if ui
            .add_enabled(can_paste, egui::Button::new(tr("Paste Channel Strip")))
            .clicked()
        {
            if let (Some(c), Some(t)) = (v.copied.clone(), p.tracks.get_mut(p.selected_track)) {
                t.inserts = c.inserts;
                t.sends = c.sends;
                t.volume_db = c.volume_db;
                t.pan = c.pan;
            }
            ui.close();
        }
        todo_item(ui, tr("Select Audio Channel Strips"));
    });
    if undo_pick.is_some() {
        s.undo_cmd = undo_pick;
    }
    let (options, w) = menu_title(ui, &g, x, cy, tr("Options"), id(NS, "Options"));
    x += w + 2.0;
    egui::Popup::menu(&options).show(|ui| {
        ui.set_min_width(220.0);
        if ui
            .button(tr("Create New Auxiliary Channel Strip"))
            .clicked()
        {
            p.add_track(TrackKind::Aux);
            ui.close();
        }
        todo_item(ui, tr("Create New Output Channel Strip"));
        if ui.button(tr("Create New VCA")).clicked() {
            p.add_track(TrackKind::Vca);
            ui.close();
        }
        if ui.button(tr("Create Group…")).clicked() {
            let n = p.groups.len() + 1;
            if let Some(k) = p.add_group(&format!("Group {n}")) {
                let sel = p.selected_track;
                p.assign_group(sel, Some(k));
            }
            ui.close();
        }
    });
    let (view, w) = menu_title(ui, &g, x, cy, tr("View"), id(NS, "View"));
    x += w + 12.0;
    egui::Popup::menu(&view).show(|ui| {
        ui.set_min_width(220.0);
        if ui
            .selectable_label(v.wide, tr("Wide Channel Strips"))
            .clicked()
        {
            v.wide = !v.wide;
            ui.close();
        }
        if ui
            .selectable_label(v.show_slots, tr("Show Routing Slots"))
            .clicked()
        {
            v.show_slots = !v.show_slots;
            ui.close();
        }
        todo_item(ui, tr("Show Signal Flow Channel Strips"));
    });

    let menus_end = x;
    // Right-hand side first (strip width buttons, then filters), so the rest can be fitted
    // into what is left.
    let mut rx = bar.right() - 8.0;
    for (wide, key) in [(true, "wide"), (false, "narrow")] {
        let r = Rect::from_min_size(pos2(rx - 26.0, cy - 10.0), vec2(26.0, 20.0));
        let resp = ui.interact(r, id(NS, key), Sense::click());
        if v.wide == wide {
            g.rect_filled(r, 4.0, crate::theme::active_tokens().card_hover);
        } else {
            g.rect_filled(
                r,
                4.0,
                if resp.hovered() {
                    crate::theme::active_tokens().card_hover
                } else {
                    crate::theme::active_tokens().well_bg
                },
            );
        }
        g.rect_stroke(
            r,
            4.0,
            Stroke::new(1.0, crate::theme::active_tokens().border),
            StrokeKind::Inside,
        );
        let c = r.center();
        let iw = if wide { 13.0 } else { 9.0 };
        g.rect_stroke(
            Rect::from_center_size(c, vec2(iw, 11.0)),
            1.5,
            stroke(TEXT),
            StrokeKind::Middle,
        );
        g.line_segment([c + vec2(0.0, -5.5), c + vec2(0.0, 5.5)], stroke(TEXT));
        if resp.clicked() {
            v.wide = wide;
        }
        rx = r.left() - 4.0;
    }

    // Detach / Dock toggle button for multi-monitor Mixer window.
    let det_w = 50.0;
    let r_det = Rect::from_min_size(pos2(rx - det_w, cy - 10.0), vec2(det_w, 20.0));
    let resp_det = ui.interact(r_det, id(NS, "toggle_detach"), Sense::click());
    if s.mixer_detached {
        g.rect_filled(r_det, 4.0, crate::theme::accent());
    } else {
        g.rect_filled(
            r_det,
            4.0,
            if resp_det.hovered() {
                crate::theme::active_tokens().card_hover
            } else {
                crate::theme::active_tokens().well_bg
            },
        );
    }
    g.rect_stroke(
        r_det,
        4.0,
        Stroke::new(1.0, crate::theme::active_tokens().border),
        StrokeKind::Inside,
    );
    g.text(
        r_det.center(),
        Align2::CENTER_CENTER,
        if s.mixer_detached {
            tr("Dock")
        } else {
            tr("Detach")
        },
        FontId::proportional(11.0),
        if s.mixer_detached {
            Color32::WHITE
        } else {
            TEXT
        },
    );
    if resp_det.clicked() {
        s.mixer_detached = !s.mixer_detached;
    }
    rx = r_det.left() - 6.0;

    // Slots toggle button
    let slots_w = 48.0;
    let r_slots = Rect::from_min_size(pos2(rx - slots_w, cy - 10.0), vec2(slots_w, 20.0));
    let resp_slots = ui.interact(r_slots, id(NS, "toggle_slots"), Sense::click());
    if v.show_slots {
        g.rect_filled(r_slots, 4.0, crate::theme::accent());
    } else {
        g.rect_filled(
            r_slots,
            4.0,
            if resp_slots.hovered() {
                crate::theme::active_tokens().card_hover
            } else {
                crate::theme::active_tokens().well_bg
            },
        );
    }
    g.rect_stroke(
        r_slots,
        4.0,
        Stroke::new(1.0, crate::theme::active_tokens().border),
        StrokeKind::Inside,
    );
    g.text(
        r_slots.center(),
        Align2::CENTER_CENTER,
        tr("Slots"),
        FontId::proportional(11.5),
        if v.show_slots { Color32::WHITE } else { TEXT },
    );
    if resp_slots.clicked() {
        v.show_slots = !v.show_slots;
    }
    rx = r_slots.left() - 6.0;

    rx -= 10.0;
    let filter_widths: Vec<f32> = FILTERS
        .iter()
        .map(|label| {
            g.layout_no_wrap(tr(label).into(), FontId::proportional(12.5), TEXT)
                .size()
                .x
                + 16.0
        })
        .collect();
    let filters_w = filter_widths.iter().map(|w| w + 3.0).sum::<f32>();
    let fit = fit_toolbar(menus_end, bar.center().x, rx, filters_w);

    if fit.filters_inline {
        let all_on = v.filters.iter().all(|&b| b);
        for (i, label) in FILTERS.iter().enumerate().rev() {
            let w = filter_widths[i];
            let r = Rect::from_min_size(pos2(rx - w, cy - 10.0), vec2(w, 20.0));
            let resp = ui.interact(r, id(NS, ("filter", i)), Sense::click());
            let active = !all_on && v.filters[i];
            g.rect_filled(
                r,
                4.0,
                if active {
                    crate::theme::accent()
                } else if resp.hovered() {
                    crate::theme::active_tokens().card_hover
                } else {
                    Color32::from_rgb(0x22, 0x23, 0x27)
                },
            );
            g.rect_stroke(
                r,
                4.0,
                Stroke::new(
                    1.0,
                    if active {
                        crate::theme::accent()
                    } else {
                        crate::theme::active_tokens().border
                    },
                ),
                StrokeKind::Inside,
            );
            g.text(
                r.center(),
                Align2::CENTER_CENTER,
                tr(label),
                FontId::proportional(12.0),
                if active { Color32::WHITE } else { TEXT_DIM },
            );
            if resp.clicked() {
                if all_on {
                    v.filters = [false; 8];
                    v.filters[i] = true;
                } else {
                    v.filters[i] = !v.filters[i];
                    if v.filters.iter().all(|&b| !b) {
                        v.filters = [true; 8];
                    }
                }
            }
            rx = r.left() - 3.0;
        }
    } else {
        // Not enough room for a button per strip type: one menu with a check for each.
        let r = Rect::from_min_size(
            pos2(rx - FILTER_MENU_W, cy - 10.0),
            vec2(FILTER_MENU_W, 20.0),
        );
        let resp = popup_button(ui, &g, r, id(NS, "filters_menu"), tr("Show"));
        egui::Popup::menu(&resp).show(|ui| {
            ui.set_min_width(160.0);
            for (i, label) in FILTERS.iter().enumerate() {
                if ui.checkbox(&mut v.filters[i], tr(label)).clicked() {
                    ui.close();
                }
            }
        });
    }

    if fit.show_sends {
        draw_sends_on_faders(ui, &g, menus_end, cy, &mut v.sends_on_faders);
        let total_tracks = p.tracks.len();
        if total_tracks > crate::control_bank::BANK_SIZE {
            let bx = menus_end + SENDS_W + 10.0;
            if bx + 86.0 <= fit.modes_left - 6.0 {
                draw_fader_bank(ui, &g, bx, cy, &mut s.control_bank, total_tracks, v);
            }
        }
    }
    let left = fit.modes_left;

    // Single | Tracks | All
    let modes = [
        (MixerMode::Single, tr("Single")),
        (MixerMode::Tracks, tr("Tracks")),
        (MixerMode::All, tr("All")),
    ];
    let seg_w = MODE_W / 3.0;
    for (i, (m, label)) in modes.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(left + i as f32 * seg_w, cy - 10.0),
            vec2(seg_w - 2.0, 20.0),
        );
        let resp = ui.interact(r, id(NS, ("mode", *label)), Sense::click());
        let on = v.mode == *m;
        g.rect_filled(
            r,
            4.0,
            if on {
                crate::theme::accent()
            } else if resp.hovered() {
                crate::theme::active_tokens().card_hover
            } else {
                crate::theme::active_tokens().well_bg
            },
        );
        g.rect_stroke(
            r,
            4.0,
            Stroke::new(
                1.0,
                if on {
                    crate::theme::highlight()
                } else {
                    crate::theme::active_tokens().border
                },
            ),
            StrokeKind::Inside,
        );
        g.text(
            r.center(),
            Align2::CENTER_CENTER,
            *label,
            FontId::proportional(12.0),
            if on { Color32::WHITE } else { TEXT },
        );
        if resp.clicked() {
            v.mode = *m;
        }
    }
}

/// Width of the Single | Tracks | All switch, of the "Sends on Faders" group and of the
/// "Show" menu that replaces the filter buttons when they do not fit.
const MODE_W: f32 = 174.0;
const SENDS_W: f32 = 236.0;
const FILTER_MENU_W: f32 = 70.0;
const TOOLBAR_GAP: f32 = 10.0;

/// Where the Mixer toolbar's groups go so that none overlaps another: the mode switch at the
/// centre when there is room, else just left of the filters; the filters as buttons when they
/// fit, else as one menu; "Sends on Faders" only in the room left over.
#[derive(Clone, Copy, PartialEq, Debug)]
struct ToolbarFit {
    modes_left: f32,
    filters_inline: bool,
    show_sends: bool,
}

fn fit_toolbar(menus_end: f32, center: f32, right_end: f32, filters_w: f32) -> ToolbarFit {
    let place = |filters_left: f32| {
        let centred = center - MODE_W / 2.0;
        centred.min(filters_left - TOOLBAR_GAP - MODE_W)
    };
    let mut filters_inline = true;
    let mut modes_left = place(right_end - filters_w);
    if modes_left < menus_end + TOOLBAR_GAP {
        filters_inline = false;
        modes_left = place(right_end - FILTER_MENU_W);
    }
    // When even that is too tight, the modes stay just after the menus (the panel has a
    // minimum width, so this only happens in very narrow windows).
    modes_left = modes_left.max(menus_end + TOOLBAR_GAP);
    let show_sends = menus_end + SENDS_W + TOOLBAR_GAP <= modes_left;
    ToolbarFit {
        modes_left,
        filters_inline,
        show_sends,
    }
}

fn draw_fader_bank(
    ui: &Ui,
    g: &egui::Painter,
    x: f32,
    cy: f32,
    bank: &mut crate::control_bank::FaderBank,
    total_tracks: usize,
    v: &mut MixerView,
) {
    const NS: &str = "mixer_toolbar";
    let range = bank.visible_range(total_tracks);
    let label = format!("{}-{}", range.start + 1, range.end);
    let prev_r = Rect::from_min_size(pos2(x, cy - 10.0), vec2(18.0, 20.0));
    let lbl_r = Rect::from_min_size(pos2(x + 20.0, cy - 10.0), vec2(44.0, 20.0));
    let next_r = Rect::from_min_size(pos2(x + 66.0, cy - 10.0), vec2(18.0, 20.0));
    let strip_w = if v.wide { 92.0 } else { 78.0 };
    let tokens = crate::theme::active_tokens();

    let prev = ui
        .interact(prev_r, id(NS, "bank_left"), Sense::click())
        .on_hover_text(tr("Previous 8-channel bank"));
    let next = ui
        .interact(next_r, id(NS, "bank_right"), Sense::click())
        .on_hover_text(tr("Next 8-channel bank"));

    for (r, resp, sym) in [(prev_r, &prev, "<"), (next_r, &next, ">")] {
        g.rect_filled(
            r,
            3.0,
            if resp.hovered() {
                tokens.card_hover
            } else {
                tokens.well_bg
            },
        );
        g.text(
            r.center(),
            Align2::CENTER_CENTER,
            sym,
            FontId::proportional(11.0),
            TEXT,
        );
    }
    g.text(
        lbl_r.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::monospace(10.5),
        TEXT_DIM,
    );

    if prev.clicked() {
        bank.bank_left(total_tracks);
        v.scroll_x = bank.offset as f32 * (strip_w + GAP);
    }
    if next.clicked() {
        bank.bank_right(total_tracks);
        v.scroll_x = bank.offset as f32 * (strip_w + GAP);
    }
}

fn draw_sends_on_faders(ui: &Ui, g: &egui::Painter, x: f32, cy: f32, bus: &mut Option<u16>) {
    const NS: &str = "mixer_toolbar";
    // Sends on Faders: the faders set the sends to a bus.
    g.text(
        pos2(x, cy),
        Align2::LEFT_CENTER,
        tr("Sends on Faders:"),
        FontId::proportional(12.5),
        TEXT_DIM,
    );
    let pw_r = Rect::from_center_size(pos2(x + 112.0, cy), vec2(16.0, 16.0));
    let pw_resp = ui.interact(pw_r, id(NS, "sends_on_faders_power"), Sense::click());
    if pw_resp.clicked() {
        if bus.is_some() {
            *bus = None;
        } else {
            *bus = Some(1);
        }
    }
    g.circle_filled(
        pw_r.center(),
        8.0,
        if bus.is_some() {
            Color32::from_rgb(0x28, 0xb4, 0x46)
        } else if pw_resp.hovered() {
            crate::theme::active_tokens().card_hover
        } else {
            crate::theme::active_tokens().well_bg
        },
    );
    crate::icons::paint_regular(
        g,
        pw_r,
        crate::icons::POWER,
        13.0,
        if bus.is_some() {
            Color32::WHITE
        } else {
            TEXT_DIM
        },
    );
    let sof = Rect::from_min_size(pos2(x + 126.0, cy - 10.0), vec2(110.0, 20.0));
    let label = match bus {
        Some(b) => trf("Bus {}", &[b]),
        None => tr("Off").to_string(),
    };
    let resp = popup_button(ui, g, sof, id(NS, "sends_on_faders"), &label);
    egui::Popup::menu(&resp).show(|ui| {
        if ui.selectable_label(bus.is_none(), tr("Off")).clicked() {
            *bus = None;
            ui.close();
        }
        for b in 1..=8u16 {
            if ui
                .selectable_label(*bus == Some(b), trf("Bus {}", &[&b]))
                .clicked()
            {
                *bus = Some(b);
                ui.close();
            }
        }
    });
}

/// Whether a strip of `kind` is shown with the toolbar's filter buttons set as `filters`
/// (Audio, Inst, Aux, Bus, Input, Output, Master/VCA, MIDI).
fn strip_visible(kind: TrackKind, filters: &[bool; 8]) -> bool {
    match kind {
        TrackKind::Audio => filters[0],
        TrackKind::Instrument | TrackKind::Drummer | TrackKind::Aria => filters[1],
        TrackKind::Aux => filters[2],
        TrackKind::Bus => filters[3],
        TrackKind::Output => filters[5],
        TrackKind::Vca => filters[6],
        TrackKind::ExternalMidi => filters[7],
        // A folder is only a way to group tracks; it has no channel strip.
        TrackKind::Folder => false,
    }
}

pub fn show(ui: &mut Ui, p: &mut Project, s: &mut UiState, meters: &Meters) {
    let area = ui.available_rect_before_wrap();
    ui.allocate_rect(area, Sense::hover());
    let bar = Rect::from_min_size(area.min, vec2(area.width(), TOOLBAR_H));
    toolbar(ui, p, s, bar);
    let v = &mut s.mixer;
    v.open_plugin_on_insert = s.app_settings.open_plugin_on_insert;
    v.show_fader_db = s.app_settings.show_fader_db;

    let body = Rect::from_min_max(pos2(area.left(), bar.bottom()), area.max);
    let labels = Rect::from_min_max(body.min, pos2(body.left() + LABEL_W, body.bottom()));
    let strips_area = Rect::from_min_max(pos2(labels.right(), body.top()), body.max);
    let g = ui.painter_at(body);
    g.rect_filled(body, 0.0, crate::theme::active_tokens().canvas_bg);

    // Which strips, in order.
    let keys = strip_keys(p, v);

    let strip_w = if v.wide { 92.0 } else { 78.0 };
    let total_w = keys.len() as f32 * (strip_w + GAP);
    if ui
        .input(|i| i.pointer.hover_pos())
        .is_some_and(|pt| strips_area.contains(pt))
    {
        let d = ui.input(|i| i.smooth_scroll_delta);
        v.scroll_x -= d.x + d.y;
    }
    v.scroll_x = v
        .scroll_x
        .clamp(0.0, (total_w - strips_area.width() + 8.0).max(0.0));
    let r = rows_with_slots(
        body.top(),
        fx_rows_for(p, &keys),
        send_rows_for(p, &keys),
        v.show_slots,
    );

    // Row labels. Right-aligned to the column's inner edge and elided to its width so a wide
    // translation ("Gain Reduction", "Automation") cannot spill past the left edge and clip.
    let gl = ui.painter_at(labels);
    let lx = labels.right() - 6.0;
    let label_font = FontId::proportional(10.5);
    let label_max_w = (labels.width() - 10.0).max(0.0);
    let label_at = |y: f32, h: f32, t: &str| {
        let shown = elide(&gl, t, &label_font, label_max_w);
        gl.text(
            pos2(lx, y + h / 2.0),
            Align2::RIGHT_CENTER,
            shown,
            label_font.clone(),
            TEXT_DIM,
        );
    };
    if r.show_slots {
        label_at(r.setting, 16.0, tr("Setting"));
        label_at(r.gain_red, 8.0, tr("Gain Reduction"));
        label_at(r.eq, 24.0, "EQ");
        label_at(r.input, 16.0, tr("Input"));
        label_at(r.fx, 15.0, tr("Audio FX"));
        label_at(r.sends, 16.0, tr("Sends"));
        label_at(r.output, 16.0, tr("Output"));
        label_at(r.group, 16.0, tr("Group"));
        label_at(r.automation, 16.0, tr("Automation"));
    }
    // Lower labels anchored to the exact same geometry constants as channel_strip().
    let strip_bottom = body.bottom() - 2.0;
    let name_top = strip_bottom - NAME_H;
    let ms_top = name_top - MS_GAP - MS_H;
    label_at(r.pan, 26.0, tr("Pan"));
    label_at(r.db, 16.0, "dB");
    label_at(ms_top, MS_H, tr("Mute / Solo"));
    label_at(name_top, NAME_H, tr("Name"));

    // Left-of-fader scale shares EXACT FADER_TICKS and top/bottom offsets with fader_and_meter().
    let tokens = crate::theme::active_tokens();
    let f_top = r.fader_top + 6.0;
    let f_bot = (ms_top - 6.0).max(r.fader_top + MIN_FADER_H) - 4.0;
    let f_h = (f_bot - f_top).max(MIN_FADER_H);
    let scale_x = labels.right() - 6.0;
    let scale_font = FontId::proportional(7.5);
    let mut last_scale_y = f32::NEG_INFINITY;
    for mark in FADER_TICKS {
        let y = f_bot - db_to_frac(mark) * f_h;
        let is_zero = mark == 0.0;
        let col = if is_zero {
            tokens.text_primary
        } else {
            tokens.text_muted.gamma_multiply(0.75)
        };
        gl.line_segment(
            [pos2(scale_x - if is_zero { 8.0 } else { 4.5 }, y), pos2(scale_x, y)],
            Stroke::new(if is_zero { 1.4 } else { 1.0 }, col),
        );
        if (y - last_scale_y).abs() >= 8.5 || is_zero {
            gl.text(
                pos2(scale_x - 10.0, y),
                Align2::RIGHT_CENTER,
                format!("{}", mark as i32),
                scale_font.clone(),
                col,
            );
            last_scale_y = y;
        }
    }

    let gs = ui.painter_at(strips_area);
    for (n, key) in keys.iter().enumerate() {
        let x = strips_area.left() + 4.0 + n as f32 * (strip_w + GAP) - v.scroll_x;
        let strip = Rect::from_min_max(
            pos2(x, body.top() + 2.0),
            pos2(x + strip_w, body.bottom() - 2.0),
        );
        if strip.right() < strips_area.left() || strip.left() > strips_area.right() {
            continue;
        }
        channel_strip(
            ui,
            &gs,
            strip,
            *key,
            p,
            v,
            meters,
            &r,
            "mixer",
            NameStyle::Coloured,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn double_clicking_a_populated_instrument_slot_requests_its_editor() {
        let mut p = Project::empty();
        p.tracks[0] = crate::model::Track::new("Electric piano", TrackKind::Instrument);
        p.tracks[0].epiano = Some(crate::model::EPianoUse::default());
        let owner = p.tracks[0].live_cells.id();
        let rows = rows_with_slots(40.0, 1, 1, true);
        let strip = Rect::from_min_max(pos2(30.0, 40.0), pos2(112.0, 660.0));
        let center = pos2(strip.center().x, rows.gain_red + 11.0);
        let mut h = crate::ui_test::Harness::new(840.0, 700.0);
        let mut v = MixerView::default();
        let mut draw = |ui: &mut Ui| {
            channel_strip(
                ui,
                ui.painter(),
                strip,
                StripKey::Track(0),
                &mut p,
                &mut v,
                &Meters::default(),
                &rows,
                "test",
                NameStyle::Coloured,
            );
        };
        h.settle(&mut draw);
        h.click(center, &mut draw);
        h.click(center, &mut draw);
        assert_eq!(v.simple_instrument, Some(owner));
        assert!(!h.ctx.any_popup_open());
    }

    #[test]
    fn empty_fx_slot_paints_only_one_turkish_caption() {
        crate::i18n::set(crate::i18n::Lang::Tr);
        let mut p = Project::empty();
        let mut v = MixerView::default();
        let mut output = egui::Context::default().run_ui(egui::RawInput::default(), |ui| {
            insert_slot(
                ui,
                ui.painter(),
                Rect::from_min_size(pos2(20.0, 20.0), vec2(120.0, 18.0)),
                &mut p,
                &mut v,
                0,
                0,
                egui::Id::unique("empty-fx"),
                false,
            );
        });
        output.textures_delta.clear();
        let labels: Vec<_> = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect();
        assert_eq!(labels, ["Ses Efektleri"]);
    }

    #[test]
    fn mixer_output_and_group_rows_have_a_clear_gap() {
        let rows = rows_with_slots(0.0, 2, 1, true);
        assert!(rows.group - rows.output >= 28.0);
    }
    use egui::PointerButton;
    use prowave_engine::FxKind;

    /// A project with an audio-style track and an Aux track, and its mixer drawn in a window
    /// 1400 by 700 points.
    fn mixer_project() -> Project {
        let mut p = Project::empty();
        p.add_track(TrackKind::Aux);
        p.selected_track = 0;
        p
    }

    /// Where the fader cap of the first strip sits at `db`, and the rows of the mixer.
    fn fader_at(p: &Project, db: f32) -> egui::Pos2 {
        let keys: Vec<StripKey> = (0..p.tracks.len())
            .map(StripKey::Track)
            .chain([StripKey::StereoOut, StripKey::Master])
            .collect();
        let r = rows(TOOLBAR_H, fx_rows_for(p, &keys), send_rows_for(p, &keys));
        let strip_bottom = 700.0 - 2.0;
        let top = r.fader_top + 8.0;
        let bottom = strip_bottom - 26.0 - 22.0 - 6.0;
        let sx = LABEL_W + 4.0 + 4.0;
        pos2(sx + 22.0, bottom - db_to_frac(db) * (bottom - top))
    }

    fn run(h: &mut crate::ui_test::Harness, p: &mut Project, s: &mut UiState, n: usize) {
        for _ in 0..n {
            h.frame(vec![], |ui| show(ui, p, s, &Meters::default()));
        }
    }

    #[test]
    fn the_fader_moves_the_level_unless_the_strip_plays_its_automation() {
        let mut h = crate::ui_test::Harness::new(1400.0, 700.0);
        let mut s = UiState::new();
        let mut p = mixer_project();
        run(&mut h, &mut p, &mut s, 2);
        let cap = fader_at(&p, 0.0);
        let up = cap - vec2(0.0, 40.0);
        let frame = |h: &mut crate::ui_test::Harness, p: &mut Project, s: &mut UiState| {
            h.drag(
                &[cap, cap - vec2(0.0, 20.0), up],
                PointerButton::Primary,
                |ui| show(ui, p, s, &Meters::default()),
            )
        };
        frame(&mut h, &mut p, &mut s);
        assert!(p.tracks[0].volume_db > 0.5, "{}", p.tracks[0].volume_db);

        // Read mode with a lane: the fader shows the lane and cannot be moved.
        p.tracks[0].volume_db = -6.0;
        p.tracks[0].auto.mode = AutoMode::Read;
        p.tracks[0].auto.set_point(AutoTarget::Volume, 0.0, -6.0);
        let cap = fader_at(&p, -6.0);
        h.drag(
            &[cap, cap - vec2(0.0, 40.0)],
            PointerButton::Primary,
            |ui| show(ui, &mut p, &mut s, &Meters::default()),
        );
        assert_eq!(p.tracks[0].volume_db, -6.0);

        // Touch: the same drag holds the control for its length and lets go after.
        p.tracks[0].auto.mode = AutoMode::Touch;
        h.press(cap, PointerButton::Primary, |ui| {
            show(ui, &mut p, &mut s, &Meters::default())
        });
        h.frame(
            vec![egui::Event::PointerMoved(cap - vec2(0.0, 30.0))],
            |ui| show(ui, &mut p, &mut s, &Meters::default()),
        );
        assert_eq!(p.tracks[0].auto.held, Some(AutoTarget::Volume));
        assert!(p.tracks[0].volume_db > -6.0);
        h.release(cap - vec2(0.0, 30.0), PointerButton::Primary, |ui| {
            show(ui, &mut p, &mut s, &Meters::default())
        });
        run(&mut h, &mut p, &mut s, 2);
        assert_eq!(p.tracks[0].auto.held, None);
    }

    #[test]
    fn sends_on_faders_set_the_send_to_the_bus_and_a_fader_at_the_bottom_takes_it_away() {
        let mut h = crate::ui_test::Harness::new(1400.0, 700.0);
        let mut s = UiState::new();
        let mut p = mixer_project();
        s.mixer.sends_on_faders = Some(2);
        run(&mut h, &mut p, &mut s, 2);
        let bottom = fader_at(&p, -60.0);
        let top = fader_at(&p, 0.0);
        h.drag(
            &[bottom, bottom - vec2(0.0, 20.0), top],
            PointerButton::Primary,
            |ui| show(ui, &mut p, &mut s, &Meters::default()),
        );
        let sends = &p.tracks[0].sends;
        assert_eq!(sends.len(), 1);
        assert_eq!(sends[0].bus, Some(2));
        assert!(sends[0].level > 0.3, "{}", sends[0].level);
        // The track's own level was not touched.
        assert_eq!(p.tracks[0].volume_db, 0.0);
        // The conversions agree both ways, and the bottom of the scale removes the send.
        let mut list = vec![];
        set_send_level(&mut list, 3, 0.0);
        assert!((prowave_engine::send_gain(list[0].level) - 1.0).abs() < 0.01);
        set_send_level(&mut list, 3, -60.0);
        assert_eq!(list[0].level, 0.0);
        set_send_level(&mut list, 4, -60.0);
        assert_eq!(list.len(), 1, "nothing to add for a silent send");
    }

    #[test]
    fn a_fader_moves_its_whole_group_by_the_same_amount() {
        let mut h = crate::ui_test::Harness::new(1400.0, 700.0);
        let mut s = UiState::new();
        let mut p = mixer_project();
        // Track 0 (the instrument) and a new second track are one group; the aux is not.
        let second = p.add_track(TrackKind::Instrument);
        let g = p.add_group("Keys").unwrap_or(0);
        p.assign_group(0, Some(g));
        p.assign_group(second, Some(g));
        p.tracks[second].volume_db = -10.0;
        run(&mut h, &mut p, &mut s, 2);
        let cap = fader_at(&p, 0.0);
        let up = cap - vec2(0.0, 30.0);
        h.drag(
            &[cap, cap - vec2(0.0, 15.0), up],
            PointerButton::Primary,
            |ui| show(ui, &mut p, &mut s, &Meters::default()),
        );
        let moved = p.tracks[0].volume_db;
        assert!(moved > 0.5, "{moved}");
        assert!(
            (p.tracks[second].volume_db - (-10.0 + moved)).abs() < 0.01,
            "{} vs {}",
            p.tracks[second].volume_db,
            moved
        );
        assert_eq!(
            p.tracks[1].volume_db, 0.0,
            "the Aux strip is not in the group"
        );
        // With Volume off in the group the others stay.
        p.groups[g].volume = false;
        let cap = fader_at(&p, moved);
        let before = p.tracks[second].volume_db;
        h.drag(
            &[cap, cap + vec2(0.0, 10.0), cap + vec2(0.0, 20.0)],
            PointerButton::Primary,
            |ui| show(ui, &mut p, &mut s, &Meters::default()),
        );
        assert!(p.tracks[0].volume_db < moved);
        assert_eq!(p.tracks[second].volume_db, before);
    }

    #[test]
    fn the_slot_menus_add_replace_move_bypass_and_remove_effects() {
        let mut p = mixer_project();
        let mut v = MixerView::default();
        for kind in [FxKind::ChannelEq, FxKind::Compressor, FxKind::Reverb] {
            apply_insert(&mut p, &mut v, 0, 99, InsertAct::Add(Insert::new(kind)));
        }
        let kinds = |p: &Project| {
            p.tracks[0]
                .inserts
                .iter()
                .map(|x| x.kind)
                .collect::<Vec<_>>()
        };
        assert_eq!(
            kinds(&p),
            [FxKind::ChannelEq, FxKind::Compressor, FxKind::Reverb]
        );
        assert_eq!(v.fx_window, Some((0, 2)), "a new effect opens its window");
        apply_insert(&mut p, &mut v, 0, 2, InsertAct::Move(-1));
        assert_eq!(
            kinds(&p),
            [FxKind::ChannelEq, FxKind::Reverb, FxKind::Compressor]
        );
        assert_eq!(v.fx_window, Some((0, 1)), "the window follows its effect");
        apply_insert(&mut p, &mut v, 0, 0, InsertAct::Move(-1));
        apply_insert(&mut p, &mut v, 0, 2, InsertAct::Move(1));
        assert_eq!(kinds(&p).len(), 3, "moving past an end does nothing");
        apply_insert(&mut p, &mut v, 0, 1, InsertAct::Bypass);
        assert!(p.tracks[0].inserts[1].bypass);
        apply_insert(
            &mut p,
            &mut v,
            0,
            1,
            InsertAct::Replace(Insert::new(FxKind::Delay)),
        );
        assert_eq!(p.tracks[0].inserts[1], Insert::new(FxKind::Delay));
        apply_insert(&mut p, &mut v, 0, 0, InsertAct::Remove);
        assert_eq!(
            v.fx_window,
            Some((0, 0)),
            "the window moved up with the others"
        );
        apply_insert(&mut p, &mut v, 0, 0, InsertAct::Remove);
        assert_eq!(v.fx_window, None, "its effect is gone");
        apply_insert(&mut p, &mut v, 0, 5, InsertAct::Remove);
        apply_insert(&mut p, &mut v, 9, 0, InsertAct::Open);
        for _ in 0..20 {
            apply_insert(
                &mut p,
                &mut v,
                0,
                0,
                InsertAct::Add(Insert::new(FxKind::Chorus)),
            );
        }
        assert_eq!(p.tracks[0].inserts.len(), prowave_engine::MAX_INSERTS);
    }

    #[test]
    fn the_stereo_out_strip_takes_the_audio_fx_menu_like_a_track() {
        let mut p = Project::empty();
        let mut v = MixerView::default();
        apply_insert(
            &mut p,
            &mut v,
            MASTER_STRIP,
            0,
            InsertAct::Add(Insert::new(FxKind::Reverb)),
        );
        apply_insert(
            &mut p,
            &mut v,
            MASTER_STRIP,
            1,
            InsertAct::Add(Insert::new(FxKind::Compressor)),
        );
        assert_eq!(p.master_inserts.len(), 2);
        assert!(p.tracks[0].inserts.is_empty(), "no track was touched");
        assert_eq!(
            v.fx_window,
            Some((MASTER_STRIP, 1)),
            "the new effect's window opens"
        );
        apply_insert(&mut p, &mut v, MASTER_STRIP, 0, InsertAct::Bypass);
        assert!(p.master_inserts[0].bypass);
        apply_insert(&mut p, &mut v, MASTER_STRIP, 0, InsertAct::Move(1));
        assert_eq!(p.master_inserts[1].kind, FxKind::Reverb);
        assert_eq!(
            v.fx_window,
            Some((MASTER_STRIP, 0)),
            "the window follows its effect"
        );
        apply_insert(
            &mut p,
            &mut v,
            MASTER_STRIP,
            0,
            InsertAct::Replace(Insert::new(FxKind::Delay)),
        );
        assert_eq!(p.master_inserts[0], Insert::new(FxKind::Delay));
        apply_insert(&mut p, &mut v, MASTER_STRIP, 0, InsertAct::Remove);
        assert_eq!(p.master_inserts.len(), 1);
        assert_eq!(
            fx_rows_for(&p, &[StripKey::StereoOut]),
            2,
            "one effect and an empty slot"
        );
    }

    #[test]
    fn rows_make_room_for_every_send_and_the_strip_draws_with_all_of_it() {
        let mut p = mixer_project();
        p.tracks[0].sends = vec![
            SendSlot {
                bus: Some(1),
                level: 0.5,
                pre: true,
            },
            SendSlot {
                bus: Some(2),
                level: 0.7,
                pre: false,
            },
        ];
        p.tracks[0].inserts = vec![
            Insert::new(FxKind::ChannelEq),
            Insert::new(FxKind::Compressor),
        ];
        p.tracks[0].auto.mode = AutoMode::Latch;
        p.tracks[0].auto.set_point(AutoTarget::Pan, 0.0, 0.5);
        let keys = [StripKey::Track(0), StripKey::Track(1)];
        assert_eq!(send_rows_for(&p, &keys), 3);
        assert_eq!(send_rows_for(&Project::empty(), &[StripKey::Track(0)]), 1);
        let r = rows(0.0, 3, 3);
        assert!(r.output - r.sends >= 3.0 * 17.0);
        let mut h = crate::ui_test::Harness::new(1400.0, 700.0);
        let mut s = UiState::new();
        let meters = Meters {
            tracks: vec![(0.5, 0.4), (0.0, 0.0)],
            reduction: vec![6.0, 0.0],
            pitch: Vec::new(),
            fx_input: vec![],
            master_reduction: 0.0,
            master_fx_input: 0.0,
            master: (0.3, 0.3),
            ..Default::default()
        };
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui, &mut p, &mut s, &meters));
        }
    }

    #[test]
    fn the_mixer_panel_keeps_a_whole_strip_visible_on_a_short_screen() {
        let mut p = mixer_project();
        let s = UiState::new();

        // A 768-point screen leaves about 600 points under the control bar. Half of it (288)
        // cut the fader off: only the Pan knob and the top of the fader showed (issue #36).
        let room = 600.0;
        let height = panel_height(room, &p, &s.mixer);
        let keys = strip_keys(&p, &s.mixer);
        let r = rows(0.0, fx_rows_for(&p, &keys), send_rows_for(&p, &keys));
        assert!(
            height - TOOLBAR_H - STRIP_FOOTER_H - r.fader_top >= MIN_FADER_H,
            "a {height}-point panel left no fader"
        );
        // It never takes more than the room there is, however short the window.
        assert!(panel_height(300.0, &p, &s.mixer) <= 300.0);
        // A tall window keeps the familiar half-the-room panel, 500 at most.
        assert_eq!(panel_height(2000.0, &p, &s.mixer), 500.0);
        // More sends make the strips taller, and the panel grows with them.
        let before = min_panel_height(&p, &s.mixer);
        p.tracks[0].sends = vec![
            SendSlot {
                bus: Some(1),
                level: 0.5,
                pre: false,
            },
            SendSlot {
                bus: Some(2),
                level: 0.5,
                pre: false,
            },
        ];
        assert!(min_panel_height(&p, &s.mixer) > before);
    }

    #[test]
    fn meter_axis_is_decoupled_and_gradient_warms_upward() {
        // 0 dB sits at the very top of the meter (level with fader +6), -60 at the bottom.
        assert_eq!(meter_db_to_frac(0.0), 1.0);
        assert_eq!(meter_db_to_frac(-60.0), 0.0);
        // Piecewise spacing keeps 0..-24 well spaced above -24..-60.
        assert!((meter_db_to_frac(-24.0) - 0.36).abs() < 1e-4);
        assert!(meter_db_to_frac(-12.0) > 0.65);
        // Gradient warms from rich emerald (-24) through lime/yellow-green (-9) to amber (0).
        let c_low = meter_colour(-24.0);
        let c_mid = meter_colour(-9.0);
        let c_hot = meter_colour(0.0);
        assert!(c_low.g() > c_low.b() * 2, "low green should not be cyan-mint: {c_low:?}");
        assert!(c_mid.r() > c_low.r() + 80, "mid should warm toward yellow-green: {c_mid:?}");
        assert!(c_hot.r() > 220 && c_hot.g() > 100 && c_hot.b() < 60, "0 dB should be amber: {c_hot:?}");
    }

    #[test]
    fn toolbar_groups_never_overlap_and_give_way_in_order() {
        // Wide panel: modes centred, every filter a button, Sends on Faders shown.
        let f = fit_toolbar(200.0, 1200.0, 2300.0, 520.0);
        assert!(f.filters_inline && f.show_sends);
        assert_eq!(f.modes_left, 1200.0 - MODE_W / 2.0);

        // Narrower: the modes move left of the filters, Sends on Faders goes first.
        let f = fit_toolbar(200.0, 700.0, 1100.0, 520.0);
        assert!(f.filters_inline && !f.show_sends);
        assert!(f.modes_left + MODE_W + TOOLBAR_GAP <= 1100.0 - 520.0);
        assert!(f.modes_left >= 200.0 + TOOLBAR_GAP);

        // Narrower still: the filters fold into one menu.
        let f = fit_toolbar(200.0, 500.0, 700.0, 520.0);
        assert!(!f.filters_inline);
        assert!(f.modes_left + MODE_W + TOOLBAR_GAP <= 700.0 - FILTER_MENU_W);
    }

    #[test]
    fn strips_follow_the_filter_buttons_and_folders_have_none() {
        let all = [true; 8];
        let mut only_aux = [false; 8];
        only_aux[2] = true;
        assert!(strip_visible(TrackKind::Aux, &all));
        assert!(strip_visible(TrackKind::Aux, &only_aux));
        assert!(!strip_visible(TrackKind::Audio, &only_aux));
        assert!(!strip_visible(TrackKind::Instrument, &only_aux));
        assert!(!strip_visible(TrackKind::Aux, &[false; 8]));
        assert!(
            !strip_visible(TrackKind::Folder, &all),
            "a folder has no channel strip"
        );
    }

    #[test]
    fn a_plug_in_that_is_not_installed_is_orange_unless_it_is_silent() {
        assert_eq!(insert_fill(false, false), crate::theme::accent());
        assert_eq!(insert_fill(false, true), PLUGIN_NOT_FOUND);
        assert_eq!(
            (
                PLUGIN_NOT_FOUND.r(),
                PLUGIN_NOT_FOUND.g(),
                PLUGIN_NOT_FOUND.b()
            ),
            (0xe0, 0x8a, 0x1c)
        );
        assert_eq!(insert_fill(true, true), crate::theme::active_tokens().panel_fill, "bypass wins");
        assert_eq!(insert_fill(true, false), crate::theme::active_tokens().panel_fill);
    }

    #[test]
    fn copied_strip_copy_paste_reset_track_and_stereo_out() {
        let mut p = mixer_project();
        let mut v = MixerView::default();
        p.tracks[0].inserts = vec![
            Insert::new(FxKind::ChannelEq),
            Insert::new(FxKind::Compressor),
        ];
        p.tracks[0].volume_db = -3.0;
        p.tracks[0].pan = 0.25;

        // Copy track 0
        v.copied = Some(CopiedStrip {
            inserts: p.tracks[0].inserts.clone(),
            sends: p.tracks[0].sends.clone(),
            volume_db: p.tracks[0].volume_db,
            pan: p.tracks[0].pan,
        });

        // Paste to track 1
        if let Some(c) = v.copied.clone() {
            p.tracks[1].inserts = c.inserts;
            p.tracks[1].volume_db = c.volume_db;
            p.tracks[1].pan = c.pan;
        }
        assert_eq!(p.tracks[1].inserts.len(), 2);
        assert_eq!(p.tracks[1].volume_db, -3.0);
        assert_eq!(p.tracks[1].pan, 0.25);

        // Reset track 1
        p.tracks[1].inserts.clear();
        p.tracks[1].volume_db = 0.0;
        p.tracks[1].pan = 0.0;
        assert!(p.tracks[1].inserts.is_empty());
        assert_eq!(p.tracks[1].volume_db, 0.0);

        // Stereo out copy/paste/reset
        p.master_inserts = vec![Insert::new(FxKind::Limiter)];
        p.master_vol = 0.8;
        v.copied = Some(CopiedStrip {
            inserts: p.master_inserts.clone(),
            sends: Vec::new(),
            volume_db: lin_to_db(p.master_vol),
            pan: 0.0,
        });
        p.master_inserts.clear();
        p.master_vol = 1.0;
        assert!(p.master_inserts.is_empty());

        if let Some(c) = v.copied.clone() {
            p.master_inserts = c.inserts;
            p.master_vol = 10f32.powf(c.volume_db / 20.0);
        }
        assert_eq!(p.master_inserts.len(), 1);
        assert!((p.master_vol - 0.8).abs() < 1e-4);
    }

    #[test]
    fn ensure_aux_for_bus_creates_aux_track() {
        let mut p = Project::empty();
        p.tracks.clear();
        assert_eq!(p.tracks.len(), 0);
        let idx1 = p.ensure_aux_for_bus(2);
        assert_eq!(p.tracks.len(), 1);
        assert_eq!(p.tracks[idx1].kind, TrackKind::Aux);
        assert_eq!(p.aux_bus_of(idx1), 2);

        // Calling again reuses the existing Aux track
        let idx2 = p.ensure_aux_for_bus(2);
        assert_eq!(idx1, idx2);
        assert_eq!(p.tracks.len(), 1);
    }

    #[test]
    fn group_mute_and_solo_propagate() {
        let mut p = Project::empty();
        p.tracks
            .push(crate::model::Track::new("Track 1", TrackKind::Audio));
        p.tracks
            .push(crate::model::Track::new("Track 2", TrackKind::Audio));
        let g = p.add_group("Drums").unwrap();
        p.assign_group(0, Some(g));
        p.assign_group(1, Some(g));

        // Mute propagation
        p.set_mute(0, true);
        assert!(p.tracks[0].mute);
        assert!(p.tracks[1].mute);

        p.set_mute(0, false);
        assert!(!p.tracks[0].mute);
        assert!(!p.tracks[1].mute);

        // Solo propagation
        p.set_solo(1, true);
        assert!(p.tracks[0].solo);
        assert!(p.tracks[1].solo);
    }

    #[test]
    fn alt_drag_insert_duplication_preserves_params_and_bypass() {
        let mut p = Project::empty();
        p.tracks
            .push(crate::model::Track::new("Track 2", TrackKind::Audio));
        let mut ins = Insert::new(prowave_engine::FxKind::PitchCorrection);
        ins.params[0] = 2.0; // C#
        ins.params[2] = 35.0; // Response ms
        ins.bypass = true;
        p.tracks[0].inserts.push(ins);

        let mut v = MixerView::default();
        let rev_before = p.song_rev;
        drop_insert(&mut p, &mut v, 0, 0, 1, 0, true);
        assert_ne!(p.song_rev, rev_before);
        // Source insert remains untouched.
        assert_eq!(p.tracks[0].inserts.len(), 1);
        assert_eq!(p.tracks[1].inserts.len(), 1);
        assert_eq!(p.tracks[1].inserts[0], p.tracks[0].inserts[0]);
        assert!(p.tracks[1].inserts[0].bypass);
    }

    #[test]
    fn instrument_slot_renders_cleanly_with_marbble_synth() {
        let mut p = Project::empty();
        let mut t1 = crate::model::Track::new("Lead Synth", TrackKind::Instrument);
        t1.marbble_inst = Some(crate::model::MarbbleInstUse::new("builtin:tre"));
        t1.inserts
            .push(Insert::new(prowave_engine::FxKind::MarbbleCompressor));
        let t2 = crate::model::Track::new("Empty Inst", TrackKind::Instrument);
        p.tracks.push(t1);
        p.tracks.push(t2);
        let mut s = UiState::new();
        s.show_mixer = true;
        s.mixer.show_slots = true;
        p.selected_track = 1; // "Lead Synth" (Track 0 is default Inst 1)
        s.show_marbble_inst = Some(1);
        let out = std::env::var_os("PROWAVE_UI_PNG_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("shot_instrument_slot.png");
        crate::ui_test::render_png(
            1160.0,
            720.0,
            1.0,
            crate::theme::active_tokens().canvas_bg,
            |ui| {
                let h = ui.available_height();
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(
                        egui::pos2(0.0, 0.0),
                        egui::pos2(236.0, h),
                    )),
                    |ui| {
                        crate::inspector::show(ui, &mut p, &mut s, &Meters::default());
                    },
                );
                ui.scope_builder(
                    egui::UiBuilder::new().max_rect(egui::Rect::from_min_max(
                        egui::pos2(244.0, 0.0),
                        egui::pos2(624.0, h),
                    )),
                    |ui| {
                        show(ui, &mut p, &mut s, &Meters::default());
                    },
                );
                crate::marbble_panel_host::show_track_instrument_window(ui.ctx(), &mut p, &mut s);
            },
            &out,
        )
        .unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 5_000);
    }
}
