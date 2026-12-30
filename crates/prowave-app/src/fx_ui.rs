//! The window of an effect in a channel strip's Audio FX slot (Logic: the plug-in window).
//!
//! Each window has the same chrome: the effect's name, a family chip (EQ, Dynamics, Space,
//! Time, Drive, Filter), Bypass and Reset, one bespoke visualization, and a rack of knobs.
//! Every control is automatable: moving one while the project plays writes it, and it moves by
//! itself when its lane is played.
use crate::automation;
use crate::i18n::{tr, trf};
use crate::mixer::Meters;
use crate::model::{AutoTarget, Insert, Project, Track};
use crate::theme;
use crate::UiState;
use egui::{
    pos2, vec2, Align, Align2, Color32, CornerRadius, FontId, Layout, Painter, Pos2, Rect,
    RichText, Sense, Shape, Stroke, StrokeKind, Ui,
};
use prowave_engine::{
    eq_band_response_db, eq_idx, eq_response_db, response_db, FxKind, ParamInfo, AMP_CABS,
    AMP_MODELS, AMP_TONESTACKS, EQ_BANDS,
};

/// Sample rate the curve of the EQs is drawn for.
const CURVE_RATE: f32 = 48_000.0;

pub(crate) fn effect_name(kind: FxKind) -> &'static str {
    match kind {
        FxKind::GuitarBoard => tr("Guitar Board"),
        FxKind::MasteringAssistant => tr("Mastering Assistant"),
        _ => kind.name(),
    }
}

/// Width of the amp faceplate.
const AMP_W: f32 = 470.0;

// The window palette: a warm charcoal rack, one signal accent per effect family.
const WIN_BG: Color32 = Color32::from_rgb(0x1a, 0x1b, 0x1e);
const HEAD_BG: Color32 = Color32::from_rgb(0x23, 0x25, 0x2a);
const INSET: Color32 = Color32::from_rgb(0x12, 0x13, 0x16);
const LINE: Color32 = Color32::from_rgb(0x30, 0x33, 0x3a);
const TXT: Color32 = Color32::from_rgb(0xe8, 0xe6, 0xe1);
const DIM: Color32 = Color32::from_rgb(0x96, 0x9d, 0xa8);
const FAINT: Color32 = Color32::from_rgb(0x5f, 0x66, 0x70);

const EQ_BLUE: Color32 = Color32::from_rgb(0x6f, 0xb2, 0xff);
const DYN_AMBER: Color32 = Color32::from_rgb(0xe8, 0xb4, 0x5a);
const SPACE_VIOLET: Color32 = Color32::from_rgb(0xa9, 0x8b, 0xf5);
const TIME_BLUE: Color32 = Color32::from_rgb(0x8f, 0x9c, 0xff);
const DRIVE_RUST: Color32 = Color32::from_rgb(0xe0, 0x7a, 0x5f);
const FILTER_TEAL: Color32 = Color32::from_rgb(0x5f, 0xd1, 0xc5);

/// A slider the user moved: parameter number, new value, and whether the gesture ended.
pub(crate) struct Edit {
    pub(crate) param: usize,
    pub(crate) value: f32,
    pub(crate) ended: bool,
}

/// The family an effect belongs to; it chooses the accent and the copy in the header.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Eq,
    Dynamics,
    Space,
    Time,
    Drive,
    Filter,
    Pitch,
}

fn family(kind: FxKind) -> (Family, &'static str, Color32) {
    match kind {
        // A plug-in has its own window (a LADSPA one `plugin_rack`, a hosted one `plugin_window`).
        FxKind::Plugin => (Family::Filter, "Plug-in", FILTER_TEAL),
        FxKind::ChannelEq => (Family::Eq, "EQ", theme::accent()),
        FxKind::MultiEq | FxKind::PultEq | FxKind::KestrelEq => (Family::Eq, "EQ", EQ_BLUE),
        FxKind::Compressor
        | FxKind::MultiComp
        | FxKind::Gate
        | FxKind::Limiter
        | FxKind::LemonLimiter
        | FxKind::LemonClip
        | FxKind::LemonTransient
        | FxKind::FetComp
        | FxKind::VortexPulse => (Family::Dynamics, "Dynamics", DYN_AMBER),
        FxKind::MasteringAssistant => (Family::Dynamics, tr("Dynamics"), theme::ACCENT_CYAN),
        FxKind::Reverb | FxKind::LemonReverb => (Family::Space, "Space", SPACE_VIOLET),
        FxKind::Delay => (Family::Time, "Time", theme::accent()),
        FxKind::Chorus | FxKind::Phaser | FxKind::LemonDelay => (Family::Time, "Time", TIME_BLUE),
        FxKind::Overdrive | FxKind::LemonDist | FxKind::Decimator | FxKind::LoFi => {
            (Family::Drive, "Drive", DRIVE_RUST)
        }
        FxKind::Amp | FxKind::GuitarBoard => {
            (Family::Drive, tr("Amps and Pedals"), theme::ACCENT_AMBER)
        }
        FxKind::MarbbleChannelEq | FxKind::MarbbleLinearPhaseEq => (Family::Eq, "EQ", EQ_BLUE),
        FxKind::MarbbleCompressor
        | FxKind::MarbbleLimiter
        | FxKind::MarbbleGate
        | FxKind::MarbbleDeEsser => (Family::Dynamics, "Dynamics", DYN_AMBER),
        FxKind::MarbbleReverb => (Family::Space, "Space", SPACE_VIOLET),
        FxKind::MarbbleDelay
        | FxKind::MarbbleChorus
        | FxKind::MarbbleFlanger
        | FxKind::MarbblePhaser
        | FxKind::MarbbleTremolo => (Family::Time, "Time", TIME_BLUE),
        FxKind::MarbbleOverdrive | FxKind::MarbbleDistortion => {
            (Family::Drive, "Drive", DRIVE_RUST)
        }
        FxKind::MarbbleGain | FxKind::MarbbleTuner | FxKind::MarbbleLoudness => {
            (Family::Filter, "Marbble", FILTER_TEAL)
        }
        FxKind::Filter | FxKind::FreqShifter | FxKind::AutoPan | FxKind::PitchCorrection => {
            (Family::Filter, "Pitch / Mod", FILTER_TEAL)
        }
        FxKind::Plumbline => (Family::Pitch, tr("Pitch"), theme::accent()),
    }
}

fn window_width(kind: FxKind) -> f32 {
    match kind {
        FxKind::ChannelEq => 780.0,
        FxKind::MultiEq | FxKind::PultEq | FxKind::KestrelEq => 632.0,
        FxKind::Amp => AMP_W + 28.0,
        FxKind::GuitarBoard => 780.0,
        FxKind::MasteringAssistant => 514.0,
        FxKind::MultiComp => 604.0,
        FxKind::Plumbline => 872.0,
        FxKind::FreqShifter => 580.0,
        _ => 560.0,
    }
}

/// The smallest floating Channel EQ window that still fits all 8 band buttons, the mode
/// buttons, the master gain fader, the full 20 Hz-20 kHz graph and the 8 band cards.
pub(crate) fn channel_eq_min_window_size() -> egui::Vec2 {
    egui::vec2(744.0, 520.0)
}

/// Draws the effect window for the insert the Mixer opened, if any.
pub fn show(ctx: &egui::Context, p: &mut Project, s: &mut UiState, meters: &Meters) {
    if let Some(ti) = s.mixer.inst_window {
        if let Some(track) = p.tracks.get(ti) {
            if track.hosted_instrument != 0 {
                let insert = Insert::new_hosted(track.hosted_instrument);
                forget_editor(p, s, Some(track.hosted_instrument));
                plugin_window(ctx, p, s, ti, 999, insert);
                return;
            }
        }
        s.mixer.inst_window = None;
    }
    let Some((ti, slot)) = s.mixer.fx_window else {
        forget_editor(p, s, None);
        return;
    };
    // The Stereo Out strip has effects but no automation lanes: a stand-in track with none.
    let master = ti == crate::mixer::MASTER_STRIP;
    let found = if master {
        p.master_inserts.get(slot)
    } else {
        p.tracks.get(ti).and_then(|t| t.inserts.get(slot))
    };
    let Some(insert) = found.copied() else {
        s.mixer.fx_window = None;
        forget_editor(p, s, None);
        return;
    };
    // One plug-in window at a time, as in Logic with its Link button on: another slot's
    // window takes the place of the one that was open.
    forget_editor(p, s, (insert.hosted != 0).then_some(insert.hosted));
    if insert.hosted != 0 {
        plugin_window(ctx, p, s, ti, slot, insert);
        return;
    }
    native_window(ctx, p, s, meters, ti, slot, insert);
    if let Some((track, slot)) = crate::website_shots::companion(ctx) {
        if let Some(insert) = p
            .tracks
            .get(track)
            .and_then(|t| t.inserts.get(slot))
            .copied()
        {
            native_window(ctx, p, s, meters, track, slot, insert);
        }
    }
}

fn native_window(
    ctx: &egui::Context,
    p: &mut Project,
    s: &mut UiState,
    meters: &Meters,
    ti: usize,
    slot: usize,
    insert: Insert,
) {
    let master = ti == crate::mixer::MASTER_STRIP;
    let stand_in;
    let track: &Track = if master {
        stand_in = Project::empty().tracks[0].clone();
        &stand_in
    } else {
        &p.tracks[ti]
    };
    let (reduction, input_level) = if master {
        (meters.master_reduction, meters.master_fx_input)
    } else {
        (
            meters.reduction.get(ti).copied().unwrap_or(0.0),
            meters.fx_input.get(ti).copied().unwrap_or(0.0),
        )
    };
    if insert.kind == FxKind::Reverb {
        #[allow(deprecated)]
        let id = egui::Id::new(("space_designer", ti, slot));
        let (edited, edits, open) = crate::space_designer_ui::window(
            ctx,
            &insert,
            track,
            slot,
            p.position_beats,
            id,
            input_level,
        );
        finish(p, s, ti, slot, insert, edited, edits, open);
        return;
    }
    if insert.kind == FxKind::VortexPulse {
        // Vortex Pulse is a pedal: its window is the pedal's face.
        #[allow(deprecated)]
        let id = egui::Id::new(("vortex_window", ti, slot));
        let out =
            crate::vortex_ui::window(ctx, &insert, track, slot, p.position_beats, id, reduction);
        finish(p, s, ti, slot, insert, out.edited, out.edits, out.open);
        return;
    }
    if insert.kind == FxKind::FetComp {
        // Hornet Compressor has its own faceplate.
        let name = if master {
            tr("Stereo Out").to_string()
        } else {
            p.tracks[ti].name.clone()
        };
        #[allow(deprecated)]
        let id = egui::Id::new(("hornet_window", ti, slot));
        let out = crate::hornet_ui::window(
            ctx,
            &insert,
            track,
            slot,
            p.position_beats,
            id,
            &name,
            reduction,
        );
        finish(p, s, ti, slot, insert, out.edited, out.edits, out.open);
        return;
    }
    let plumbline = (insert.kind == FxKind::Plumbline).then(|| {
        #[allow(deprecated)]
        let id = egui::Id::new(("plumbline_window", ti, slot));
        let pitch = meters
            .pitch
            .get(ti)
            .copied()
            .filter(|_| !master)
            .unwrap_or([f32::NAN; 3]);
        (id, crate::plumbline_ui::history(ctx, id, pitch))
    });
    let mut open = true;
    let title = if master {
        format!("{} · {}", tr("Stereo Out"), insert.label())
    } else {
        format!("{} · {}", p.tracks[ti].name, insert.label())
    };
    let beat = p.position_beats;
    let mut edited = insert;
    let mut edits: Vec<Edit> = Vec::new();
    let mut analyze_master = false;
    let (_, family_name, accent) = family(edited.kind);
    let (fill, stroke) = if uses_obsidian(edited.kind) {
        (theme::active_tokens().chrome_bg, theme::BORDER_STROKE)
    } else {
        (WIN_BG, Stroke::new(1.0, LINE))
    };
    let frame = egui::Frame::NONE
        .fill(fill)
        .stroke(stroke)
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::ZERO);
    use crate::website_shots::{is_scene, paired_face_width, position, Window};
    let paired = match edited.kind {
        FxKind::ChannelEq | FxKind::GuitarBoard => is_scene(ctx, "effects"),
        FxKind::MasteringAssistant => is_scene(ctx, "mastering"),
        _ => false,
    };
    let width = window_width(edited.kind);
    let width = if paired {
        paired_face_width(ctx, width, 26.0)
    } else {
        width
    };
    let window = egui::Window::new(title);
    let window = match edited.kind {
        FxKind::ChannelEq => position(ctx, window, Window::Eq),
        FxKind::GuitarBoard => position(ctx, window, Window::Pedalboard),
        FxKind::MasteringAssistant => position(ctx, window, Window::Mastering),
        _ => window,
    };
    let default_id = if crate::website_shots::companion(ctx).is_some() {
        egui::Id::unique(("fx_window", ti, slot))
    } else {
        egui::Id::unique("fx_window")
    };
    let window =
        // Tall enough for the faceplate and knob rack on standard desktop viewports;
        // window_place::floating clamps smaller viewports, where the window scrolls instead.
        if edited.kind == FxKind::ChannelEq {
            crate::window_place::floating_no_hscroll(
                ctx,
                window,
                vec2(width + 26.0, 640.0),
                channel_eq_min_window_size(),
            )
        } else {
            crate::window_place::floating(ctx, window, vec2(width + 26.0, 640.0), vec2(270.0, 170.0))
        };
    let window = if paired {
        window.max_width(width + 26.0)
    } else {
        window
    };
    window
        .id(plumbline.as_ref().map_or(default_id, |(id, _)| *id))
        .open(&mut open)
        .frame(frame)
        .show(ctx, |ui| {
            header(ui, &mut edited, family_name, accent);
            egui::Frame::NONE
                .inner_margin(egui::Margin::symmetric(12, 10))
                .show(ui, |ui| {
                    let face_width = match edited.kind {
                        FxKind::Amp | FxKind::GuitarBoard => {
                            ui.available_width().clamp(220.0, width)
                        }
                        // The Channel EQ face reflows to the window width so nothing clips
                        // or scrolls sideways when the window is resized.
                        FxKind::ChannelEq => ui.available_width(),
                        _ => width,
                    };
                    ui.set_width(face_width);
                    if edited.kind == FxKind::ChannelEq {
                        channel_eq_window(
                            ui,
                            &mut edited,
                            track,
                            slot,
                            beat,
                            input_level,
                            &mut edits,
                        );
                    } else if edited.kind == FxKind::PitchCorrection {
                        pitch_correction_window(
                            ui,
                            &mut edited,
                            track,
                            slot,
                            beat,
                            accent,
                            &mut edits,
                        );
                    } else if let Some((_, hist)) = &plumbline {
                        crate::plumbline_ui::face(ui, &edited, track, slot, beat, hist, &mut edits);
                    } else if matches!(
                        edited.kind,
                        FxKind::Amp
                            | FxKind::GuitarBoard
                            | FxKind::MasteringAssistant
                            | FxKind::FreqShifter
                    ) {
                        let mut face = RigFace {
                            insert: &edited,
                            track,
                            slot,
                            beat,
                            edits: &mut edits,
                        };
                        match edited.kind {
                            FxKind::Amp => {
                                let mut ir_file = edited.ir_file;
                                let mut nam_file = edited.nam_file;
                                amp_faceplate(ui, &mut face, &mut ir_file, &mut nam_file);
                                if ir_file != edited.ir_file {
                                    edited.ir_file = ir_file;
                                }
                                if nam_file != edited.nam_file {
                                    edited.nam_file = nam_file;
                                }
                            }
                            FxKind::GuitarBoard => guitar_board_face(ui, &mut face),
                            FxKind::FreqShifter => freq_shifter_face(ui, &mut face),
                            FxKind::MasteringAssistant => {
                                mastering_face(ui, &mut face, reduction);
                                if master {
                                    analyze_master = s.mastering.controls(ui);
                                }
                            }
                            _ => (),
                        }
                    } else {
                        let mut displayed = edited;
                        if edited.kind == FxKind::Delay {
                            for (param, info) in edited.kind.params().iter().enumerate() {
                                let target = AutoTarget::Fx {
                                    slot: slot as u8,
                                    param: param as u8,
                                };
                                if let Some(norm) = track.auto.played(target, beat) {
                                    displayed.params[param] = info.from_norm(norm);
                                }
                            }
                        }
                        visual(ui, &displayed, reduction, beat, accent);
                        ui.add_space(10.0);
                        if edited.kind == FxKind::Plugin {
                            plugin_rack(ui, &edited, track, slot, beat, accent, &mut edits);
                        } else {
                            knob_rack(ui, &mut edited, track, slot, beat, accent, &mut edits);
                        }
                    }
                });
        });
    finish(p, s, ti, slot, insert, edited, edits, open);
    if analyze_master {
        if let Some(error) = s.mastering.analyze(p, slot) {
            s.status = Some(error);
        }
        ctx.request_repaint();
    }
}

/// The colour of a plug-in that is on (its power button, its slot in the Mixer).
fn power_blue() -> Color32 {
    crate::theme::accent()
}

/// The power button at the left of a plug-in window's header (Logic: Bypass): blue while the
/// plug-in is on, grey while it is bypassed. Returns whether it was clicked.
fn power_button(ui: &mut Ui, on: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(22.0, 20.0), Sense::click());
    let painter = ui.painter();
    let fill = if on {
        power_blue()
    } else {
        Color32::from_gray(0x2f)
    };
    painter.rect_filled(rect, CornerRadius::same(4), fill);
    let ink = if on { Color32::WHITE } else { DIM };
    let c = rect.center();
    painter.circle_stroke(c + vec2(0.0, 1.0), 4.5, Stroke::new(1.4, ink));
    // The gap at the top of the ring, and the bar through it.
    painter.rect_filled(
        egui::Rect::from_center_size(c - vec2(0.0, 3.5), vec2(4.0, 4.0)),
        0.0,
        fill,
    );
    painter.line_segment(
        [c - vec2(0.0, 5.5), c - vec2(0.0, 0.5)],
        Stroke::new(1.4, ink),
    );
    response.on_hover_text(tr("Bypass")).clicked()
}

/// A/B state snapshot for a hosted third-party plug-in.
#[derive(Clone, Default)]
pub struct PluginAbState {
    pub active_b: bool,
    pub slot_a: Option<Vec<u8>>,
    pub slot_b: Option<Vec<u8>>,
}

/// A hosted plug-in's own window, as this side follows it: the window belongs to the plug-in's
/// process.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct EditorWindow {
    /// The plug-in's number in `crate::plugins`.
    plugin: u32,
    /// When it was asked for (egui's clock), and whether it has been seen on screen since.
    asked: f64,
    seen: bool,
    gesture: Option<usize>,
}

/// How long a plug-in has to put its own window on screen before its Controls are shown
/// instead.
const EDITOR_GRACE: f64 = 2.0;

/// Closes the plug-in window that is not the one the Mixer has open any more.
fn forget_editor(p: &mut Project, s: &mut UiState, keep: Option<u32>) {
    if let Some(ref editor) = s.mixer.plugin_editor {
        let plugin = editor.plugin;
        if keep != Some(plugin) {
            if let Some(instance) = crate::hosted_plugins::instance(plugin) {
                instance.close_editor();
                instance.take_gestures();
            }
            for t in &mut p.tracks {
                if let Some(target @ AutoTarget::Fx { slot, .. }) = t.auto.held {
                    if t.inserts
                        .get(usize::from(slot))
                        .is_some_and(|i| i.hosted == plugin)
                    {
                        crate::automation::hosted_released(t, target);
                    }
                }
            }
            s.mixer.plugin_editor = None;
        }
    }
}

/// A hosted plug-in (CLAP, VST3, Audio Unit) the Mixer opened. As in Logic it has two views:
/// **Editor**, the plug-in's own window (shown by the plug-in's process, see
/// `prowave-plugin-host`), and **Controls**, drawn here: the header with the power button,
/// then every parameter as a row with its name, a slider, and the value in the plug-in's own
/// wording. Double-click a slider for its default. Controls is also what shows for a plug-in
/// without a window of its own, and for one that stopped working, with Reload.
fn plugin_window(
    ctx: &egui::Context,
    p: &mut Project,
    s: &mut UiState,
    ti: usize,
    slot: usize,
    insert: Insert,
) {
    let master = ti == crate::mixer::MASTER_STRIP;
    let owner = if master {
        tr("Stereo Out").to_string()
    } else {
        p.tracks[ti].name.clone()
    };
    let instance = crate::hosted_plugins::instance(insert.hosted);
    let info = crate::hosted_plugins::info(insert.hosted);
    let crashed = crate::hosted_plugins::crashed(insert.hosted);
    let mut open = true;
    let mut bypass = insert.bypass;
    let mut reload = false;
    let now = ctx.input(|i| i.time);

    // The Editor view: the plug-in's own window, until it is closed there.
    let wants_editor =
        !s.mixer.plugin_controls && !crashed && instance.as_ref().is_some_and(|i| i.has_editor());
    if let (true, Some(instance)) = (wants_editor, &instance) {
        if instance.take_power_click() {
            bypass = !bypass;
            instance.open_editor(&owner, bypass);
        }
        let editor = s.mixer.plugin_editor.get_or_insert_with(|| {
            instance.open_editor(&owner, bypass);
            EditorWindow {
                plugin: insert.hosted,
                asked: now,
                seen: false,
                gesture: None,
            }
        });
        if instance.editor_open() {
            editor.seen = true;
        } else if editor.seen {
            // Closed in its own window: the plug-in is no longer open here either.
            open = false;
        }
        let waiting = !editor.seen && now - editor.asked < EDITOR_GRACE;
        if editor.seen || waiting {
            let gestures = instance.take_gestures();
            let (beat, playing) = (p.position_beats, p.playing);
            if let (Ok(slot), Some(track)) = (u8::try_from(slot), p.tracks.get_mut(ti)) {
                editor_gestures(track, slot, &mut editor.gesture, gestures, beat, playing);
            }
            // The window is in another process: look again soon for its close or power button.
            ctx.request_repaint_after(std::time::Duration::from_millis(30));
            apply_plugin_window(p, s, ti, slot, insert, bypass, open, false);
            return;
        }

        fn editor_gestures(
            track: &mut Track,
            slot: u8,
            active: &mut Option<usize>,
            events: Vec<prowave_plugin_host::ParamGesture>,
            beat: f64,
            playing: bool,
        ) {
            use prowave_plugin_host::ParamGesture;
            let target = |i| {
                u8::try_from(i)
                    .ok()
                    .map(|param| AutoTarget::Fx { slot, param })
            };
            for event in events {
                match event {
                    ParamGesture::Begin(i) => *active = Some(i),
                    ParamGesture::Move(i, value) => {
                        if let Some(target) = target(i) {
                            crate::automation::hosted_moved(track, target, value, beat, playing);
                            if *active != Some(i) {
                                crate::automation::hosted_released(track, target);
                            }
                        }
                    }
                    ParamGesture::End(i) => {
                        if *active == Some(i) {
                            *active = None;
                        }
                        if let Some(target) = target(i) {
                            crate::automation::hosted_released(track, target);
                        }
                    }
                }
            }
        }
    }

    let frame = egui::Frame::NONE
        .fill(WIN_BG)
        .stroke(Stroke::new(1.0, LINE))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(egui::Margin::ZERO);
    let mut edits: Vec<Edit> = Vec::new();
    let mut to_editor = false;
    crate::window_place::floating(
        ctx,
        egui::Window::new(format!("{owner} · {}", insert.name())),
        vec2(522.0, 420.0),
        vec2(290.0, 190.0),
    )
    .id(egui::Id::unique("plugin_window"))
    .open(&mut open)
    .frame(frame)
    .show(ctx, |ui| {
        ui.set_width(ui.available_width().min(520.0));
        egui::Frame::NONE
            .fill(HEAD_BG)
            .inner_margin(egui::Margin::symmetric(14, 7))
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    if power_button(ui, !bypass) {
                        bypass = !bypass;
                    }
                    ui.label(RichText::new(insert.name()).size(13.5).color(TXT));
                    if let Some(info) = &info {
                        let about = format!("{} · {}", info.vendor, info.format.name());
                        ui.label(RichText::new(about).size(9.5).color(DIM));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        // Logic's View menu: Controls is this window, Editor the plug-in's.
                        let has_editor =
                            !crashed && instance.as_ref().is_some_and(|i| i.has_editor());
                        if has_editor {
                            let label = RichText::new(tr("Editor")).size(10.5);
                            if ui.add(egui::Button::new(label)).clicked() {
                                to_editor = true;
                            }
                        }
                        if let Some(inst) = &instance {
                            let ext = match info.as_ref().map(|i| i.format) {
                                Some(prowave_plugin_host::Format::Clap) => "clappreset",
                                _ => "vstpreset",
                            };
                            if ui
                                .add(egui::Button::new(RichText::new(tr("Save…")).size(10.5)))
                                .clicked()
                            {
                                if let Some(blob) = crate::hosted_plugins::state(insert.hosted) {
                                    if let Some(path) = rfd::FileDialog::new()
                                        .add_filter("Preset", &[ext])
                                        .set_file_name(format!("{}.{ext}", insert.name()))
                                        .save_file()
                                    {
                                        let _ = std::fs::write(path, blob);
                                    }
                                }
                            }
                            if ui
                                .add(egui::Button::new(RichText::new(tr("Open…")).size(10.5)))
                                .clicked()
                            {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("Preset", &[ext, "vstpreset", "clappreset"])
                                    .pick_file()
                                {
                                    if let Ok(blob) = std::fs::read(path) {
                                        inst.load_state(&blob);
                                    }
                                }
                            }
                            let ab = s.mixer.plugin_ab.entry(insert.hosted).or_default();
                            let active_b = ab.active_b;
                            let ab_label = if active_b { "B" } else { "A" };
                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new(format!("A/B: {ab_label}")).size(10.5).color(
                                            if active_b {
                                                theme::highlight()
                                            } else {
                                                theme::accent()
                                            },
                                        ),
                                    )
                                    .fill(theme::active_tokens().well_bg),
                                )
                                .on_hover_text(tr("Toggle A/B plug-in state"))
                                .clicked()
                            {
                                let current = crate::hosted_plugins::state(insert.hosted);
                                if active_b {
                                    ab.slot_b = current;
                                    if let Some(ref saved_a) = ab.slot_a {
                                        inst.load_state(saved_a);
                                    }
                                    ab.active_b = false;
                                } else {
                                    ab.slot_a = current;
                                    if let Some(ref saved_b) = ab.slot_b {
                                        inst.load_state(saved_b);
                                    }
                                    ab.active_b = true;
                                }
                            }
                        }
                        ui.label(RichText::new(tr("Controls")).size(10.5).color(DIM));
                    });
                });
            });
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
        ui.painter().rect_filled(rect, 0.0, LINE);
        egui::Frame::NONE
            .inner_margin(egui::Margin::symmetric(12, 10))
            .show(ui, |ui| {
                if crashed {
                    ui.label(
                        RichText::new(tr(
                            "The plug-in stopped working. The sound passes through its slot.",
                        ))
                        .color(TXT),
                    );
                    ui.add_space(6.0);
                    reload = ui.button(tr("Reload")).clicked();
                    return;
                }
                let Some(instance) = &instance else {
                    // Loaded by the engine's next sync, or not at all: say which.
                    let text = crate::hosted_plugins::error(insert.hosted)
                        .unwrap_or_else(|| tr("Loading…").to_string());
                    ui.label(RichText::new(text).color(DIM));
                    return;
                };
                ui.add(
                    egui::TextEdit::singleline(&mut s.mixer.plugin_search)
                        .hint_text(tr("Search"))
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);
                let track = (!master).then(|| &p.tracks[ti]);
                let search = s.mixer.plugin_search.clone();
                let beat = p.position_beats;
                plugin_controls(ui, instance, &search, track, slot, beat, &mut edits);
            });
    });
    if to_editor {
        s.mixer.plugin_controls = false;
        s.mixer.plugin_editor = None;
    }
    // A slider move goes through the strip's automation, as a built-in effect's knob does: it
    // sets the plug-in, and in Touch, Latch and Write it is written to the lane.
    if !master {
        let (beat, playing) = (p.position_beats, p.playing);
        for e in &edits {
            let target = AutoTarget::Fx {
                slot: slot as u8,
                param: e.param as u8,
            };
            automation::moved(&mut p.tracks[ti], target, e.value);
            if e.ended {
                automation::released(&mut p.tracks[ti], target, beat, playing);
            }
        }
    }
    apply_plugin_window(p, s, ti, slot, insert, bypass, open, reload);
}

/// What a frame of a hosted plug-in's window changed in the project: Bypass, the window
/// closing, and Reload, which puts a fresh copy of a plug-in that stopped working in its slot.
#[allow(clippy::too_many_arguments)]
fn apply_plugin_window(
    p: &mut Project,
    s: &mut UiState,
    ti: usize,
    slot: usize,
    insert: Insert,
    bypass: bool,
    open: bool,
    reload: bool,
) {
    if slot == 999 {
        if let Some(t) = p.tracks.get_mut(ti) {
            if reload {
                if let Some(fresh) = crate::hosted_plugins::again(insert.hosted) {
                    t.hosted_instrument = fresh;
                }
            }
        }
        if !open {
            s.mixer.inst_window = None;
            forget_editor(p, s, None);
        }
        return;
    }
    let inserts = if ti == crate::mixer::MASTER_STRIP {
        Some(&mut p.master_inserts)
    } else {
        p.tracks.get_mut(ti).map(|t| &mut t.inserts)
    };
    if let Some(found) = inserts.and_then(|list| list.get_mut(slot)) {
        found.bypass = bypass;
        if reload {
            if let Some(fresh) = crate::hosted_plugins::again(insert.hosted) {
                found.hosted = fresh;
            }
        }
    }
    if !open {
        s.mixer.fx_window = None;
        forget_editor(p, s, None);
    }
}

/// The rows of Logic's Controls view for the parameters whose name has `search` in it: the
/// name, right-aligned as Logic sets it, a slider, and the value in a dark field. A parameter
/// the strip is playing a lane for shows the lane's value and cannot be moved (as a built-in
/// effect's knob); moves of the others are added to `edits`, or go straight to the plug-in when
/// they cannot be automated (the Stereo Out strip, a parameter past the 256th).
fn plugin_controls(
    ui: &mut Ui,
    instance: &crate::hosted_plugins::Instance,
    search: &str,
    track: Option<&Track>,
    slot: usize,
    beat: f64,
    edits: &mut Vec<Edit>,
) {
    const NAME_W: f32 = 170.0;
    const VALUE_W: f32 = 104.0;
    let query = search.trim().to_lowercase();
    let rows: Vec<usize> = instance
        .params()
        .iter()
        .enumerate()
        .filter(|(_, param)| query.is_empty() || param.name.to_lowercase().contains(&query))
        .map(|(index, _)| index)
        .collect();
    if rows.is_empty() {
        ui.label(RichText::new(tr("No plug-ins match")).color(FAINT));
        return;
    }

    // Use Obsidian Studio Matte knobs for compact parameter sets (<= 32 visible params),
    // and virtualized slider rows for large parameter banks.
    if rows.len() <= 32 {
        let cols = 4usize;
        let cell_w = ((ui.available_width() - 24.0) / cols as f32).clamp(96.0, 124.0);
        let cell_h = 84.0;
        egui::ScrollArea::vertical()
            .auto_shrink(false)
            .show(ui, |ui| {
                for chunk in rows.chunks(cols) {
                    ui.horizontal(|ui| {
                        for &index in chunk {
                            let param = &instance.params()[index];
                            let lane = track.filter(|_| index < 256).map(|t| {
                                let target = AutoTarget::Fx {
                                    slot: slot as u8,
                                    param: index as u8,
                                };
                                (t, target)
                            });
                            let free =
                                lane.is_none_or(|(t, target)| automation::editable(t, target));
                            let value = match lane {
                                Some((t, target)) => automation::shown_value(t, target, beat),
                                None => instance.param(index),
                            };
                            let text = instance.param_text(index);
                            let (cell, _) =
                                ui.allocate_exact_size(vec2(cell_w, cell_h), Sense::hover());
                            if free {
                                let cfg = crate::daw_knob::DawKnobConfig {
                                    id: ui.make_persistent_id(("hosted_knob", index)),
                                    label: &param.name,
                                    help_id: "",
                                    style: crate::daw_knob::DawKnobStyle::Continuous,
                                    min: 0.0,
                                    max: 1.0,
                                    default: param.default,
                                    log: false,
                                    bipolar: false,
                                    accent: true,
                                    unit: "",
                                    diameter: 34.0,
                                };
                                let g = ui.painter().clone();
                                let res = crate::daw_knob::draw_with_finish(
                                    ui,
                                    &g,
                                    cell,
                                    cfg,
                                    value,
                                    None,
                                    crate::daw_knob::DawKnobFinish::StudioMatte,
                                );
                                let ended = res.response.drag_stopped();
                                if res.changed {
                                    match lane {
                                        None => instance.set_param(index, res.value),
                                        Some(_) => edits.push(Edit {
                                            param: index,
                                            value: res.value,
                                            ended,
                                        }),
                                    }
                                } else if ended && lane.is_some() {
                                    edits.push(Edit {
                                        param: index,
                                        value,
                                        ended: true,
                                    });
                                }
                                let _ = text;
                            } else {
                                ui.painter().rect_filled(cell, 4.0, theme::active_tokens().well_bg);
                                ui.painter().text(
                                    cell.center(),
                                    egui::Align2::CENTER_CENTER,
                                    format!("{}\n{}", param.name, text),
                                    egui::FontId::proportional(10.0),
                                    FAINT,
                                );
                            }
                        }
                    });
                }
            });
        return;
    }

    let height = 20.0;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(
        ui,
        height,
        rows.len(),
        |ui, range| {
            for &index in &rows[range] {
                let param = &instance.params()[index];
                let lane = track.filter(|_| index < 256).map(|t| {
                    let target = AutoTarget::Fx {
                        slot: slot as u8,
                        param: index as u8,
                    };
                    (t, target)
                });
                let free = lane.is_none_or(|(t, target)| automation::editable(t, target));
                ui.horizontal(|ui| {
                    ui.allocate_ui_with_layout(
                        vec2(NAME_W, height),
                        Layout::right_to_left(Align::Center),
                        |ui| {
                            ui.add(
                                egui::Label::new(RichText::new(&param.name).size(11.0).color(TXT))
                                    .truncate(),
                            );
                        },
                    );
                    let mut value = match lane {
                        Some((t, target)) => automation::shown_value(t, target, beat),
                        None => instance.param(index),
                    };
                    ui.spacing_mut().slider_width =
                        (ui.available_width() - VALUE_W - 16.0).max(60.0);
                    let slider = ui.add_enabled(
                        free,
                        egui::Slider::new(&mut value, 0.0..=1.0).show_value(false),
                    );
                    let moved = if slider.double_clicked() {
                        Some(param.default)
                    } else if slider.changed() {
                        Some(value)
                    } else {
                        None
                    };
                    let ended = slider.drag_stopped() || slider.double_clicked();
                    match (moved, lane) {
                        (Some(value), None) => instance.set_param(index, value),
                        (moved, Some(_)) if moved.is_some() || ended => edits.push(Edit {
                            param: index,
                            value: moved.unwrap_or(value),
                            ended,
                        }),
                        _ => {}
                    }
                    egui::Frame::NONE
                        .fill(INSET)
                        .corner_radius(CornerRadius::same(3))
                        .inner_margin(egui::Margin::symmetric(6, 1))
                        .show(ui, |ui| {
                            ui.set_width(VALUE_W - 12.0);
                            ui.add(
                                egui::Label::new(
                                    RichText::new(instance.param_text(index))
                                        .size(10.5)
                                        .color(TXT),
                                )
                                .truncate(),
                            );
                        });
                });
            }
        },
    );
}

fn uses_obsidian(kind: FxKind) -> bool {
    matches!(
        kind,
        FxKind::ChannelEq
            | FxKind::Plumbline
            | FxKind::Delay
            | FxKind::Amp
            | FxKind::GuitarBoard
            | FxKind::MasteringAssistant
    )
}

/// The title strip: the effect's family, Bypass, Reset and any presets.
pub(crate) fn studio_window(ctx: &egui::Context) -> egui::Frame {
    egui::Frame::window(&ctx.global_style())
        .fill(theme::active_tokens().well_bg)
        .stroke(theme::BORDER_STROKE)
}

fn header(ui: &mut Ui, edited: &mut Insert, family_name: &str, accent: Color32) {
    let plumbline = edited.kind == FxKind::Plumbline;
    let (fill, border, ink, muted) = if uses_obsidian(edited.kind) {
        (
            theme::active_tokens().menu_bar_bg,
            theme::active_tokens().border,
            theme::TEXT,
            theme::TEXT_MUTED,
        )
    } else {
        (HEAD_BG, LINE, TXT, FAINT)
    };
    egui::Frame::NONE
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(14, 7))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let toggle = if plumbline {
                    ui.add(
                        egui::Button::selectable(
                            edited.bypass,
                            RichText::new(tr("Bypass")).size(10.5),
                        )
                        .min_size(vec2(48.0, 20.0)),
                    )
                    .clicked()
                } else {
                    let (sw_rect, _) = ui.allocate_exact_size(vec2(26.0, 22.0), Sense::hover());
                    crate::widgets::daw_rocker_switch(
                        ui,
                        sw_rect,
                        ui.make_persistent_id(("fx_pwr", edited.label())),
                        !edited.bypass,
                        false,
                    )
                };
                if toggle {
                    edited.bypass = !edited.bypass;
                }
                ui.add_space(6.0);
                ui.label(RichText::new(family_name).size(9.5).color(accent));
                ui.label(RichText::new("·").size(10.0).color(muted));
                ui.label(RichText::new(edited.label()).size(13.5).color(ink));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .add(
                            egui::Button::new(RichText::new(tr("Reset")).size(10.5))
                                .min_size(vec2(48.0, 20.0)),
                        )
                        .clicked()
                    {
                        edited.params = edited.kind.defaults();
                    }
                    if plumbline {
                        crate::plumbline_ui::preset(ui, edited);
                    }
                });
            });
        });
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, border);
}

/// The bespoke visualization of each effect.
fn visual(ui: &mut Ui, insert: &Insert, reduction: f32, beat: f64, accent: Color32) {
    let params = insert.kind.clamp_params(insert.params);
    match insert.kind {
        FxKind::ChannelEq | FxKind::MultiEq | FxKind::PultEq | FxKind::KestrelEq => {
            eq_curve(ui, insert.kind, &params, accent)
        }
        FxKind::Compressor => compressor_panel(ui, &params, reduction, accent),
        FxKind::Gate => gate_panel(ui, &params, reduction, accent),
        FxKind::Limiter | FxKind::FetComp | FxKind::VortexPulse => {
            transfer_curve(ui, insert.kind, &params, reduction, accent)
        }
        FxKind::MultiComp => multicomp(ui, &params, reduction, accent),
        FxKind::Delay => tape_delay_panel(ui, &params, accent),
        FxKind::Chorus => chorus_panel(ui, &params, accent),
        FxKind::Phaser => phaser_panel(ui, &params, beat, accent),
        FxKind::Overdrive => drive_panel(ui, &params, accent),
        FxKind::Filter => filter_panel(ui, &params, accent),
        FxKind::LemonLimiter => lemon_limiter_panel(ui, &params, reduction, accent),
        FxKind::LemonDelay => delay_panel(ui, &params, accent),
        FxKind::LemonDist => drive_panel(ui, &params, accent),
        FxKind::AutoPan => autopan_panel(ui, &params, beat, accent),
        FxKind::LemonClip => lemon_clip_panel(ui, &params, accent),
        FxKind::LemonTransient => lemon_transient_panel(ui, &params, accent),
        FxKind::LemonReverb => lemon_reverb_panel(ui, &params, accent),
        FxKind::VortexPulse | FxKind::FreqShifter => {}
        FxKind::Plumbline
        | FxKind::PitchCorrection
        | FxKind::Amp
        | FxKind::GuitarBoard
        | FxKind::MasteringAssistant
        | FxKind::Reverb
        | FxKind::Plugin
        | FxKind::Decimator
        | FxKind::LoFi
        | FxKind::MarbbleChannelEq
        | FxKind::MarbbleLinearPhaseEq
        | FxKind::MarbbleCompressor
        | FxKind::MarbbleLimiter
        | FxKind::MarbbleGate
        | FxKind::MarbbleDeEsser
        | FxKind::MarbbleReverb
        | FxKind::MarbbleDelay
        | FxKind::MarbbleChorus
        | FxKind::MarbbleFlanger
        | FxKind::MarbblePhaser
        | FxKind::MarbbleTremolo
        | FxKind::MarbbleOverdrive
        | FxKind::MarbbleDistortion
        | FxKind::MarbbleGain
        | FxKind::MarbbleTuner
        | FxKind::MarbbleLoudness => {}
    }
}

/// The knob rack: every parameter as a knob, in rows that fit the window.
fn knob_rack(
    ui: &mut Ui,
    insert: &mut Insert,
    track: &Track,
    slot: usize,
    beat: f64,
    accent: Color32,
    edits: &mut Vec<Edit>,
) {
    use prowave_engine::multicomp_idx::FOUR_BANDS;
    let cells = insert.kind.params().len();
    // Hardware auxiliary controls for specific built-in FX engines.
    if insert.kind == FxKind::Filter && cells >= 3 {
        ui.horizontal(|ui| {
            let (sel_rect, _) = ui.allocate_exact_size(vec2(128.0, 76.0), Sense::hover());
            let mode = insert.params[2].round().clamp(0.0, 2.0) as usize;
            if let Some(next) = crate::widgets::daw_radial_selector(
                ui,
                sel_rect,
                ui.make_persistent_id(("filter_mode", slot)),
                &["LP", "HP", "BP"],
                mode,
            ) {
                edits.push(Edit {
                    param: 2,
                    value: next as f32,
                    ended: true,
                });
            }
        });
        ui.add_space(4.0);
    } else if insert.kind == FxKind::LemonDist && cells >= 3 {
        let infos = insert.kind.params();
        let mut norm_vals = [
            infos[0].to_norm(insert.params[0]),
            infos[1].to_norm(insert.params[1]),
            infos[2].to_norm(insert.params[2]),
        ];
        ui.horizontal(|ui| {
            let (xyz_rect, _) = ui.allocate_exact_size(vec2(150.0, 82.0), Sense::hover());
            if crate::widgets::daw_xyz_sliders(
                ui,
                xyz_rect,
                ui.make_persistent_id(("drive_xyz", slot)),
                &["DRIVE", "TONE", "MIX"],
                &mut norm_vals,
                true,
            ) {
                for (k, &nv) in norm_vals.iter().enumerate() {
                    edits.push(Edit {
                        param: k,
                        value: infos[k].from_norm(nv),
                        ended: false,
                    });
                }
            }
            let (led_rect, _) = ui.allocate_exact_size(vec2(26.0, 26.0), Sense::hover());
            let boosted = insert.params[0] > infos[0].default + 1.0;
            if crate::widgets::daw_led_button(
                ui,
                led_rect.center(),
                9.0,
                ui.make_persistent_id(("drive_led", slot)),
                boosted,
                true,
            ) {
                let target_v = if boosted {
                    infos[0].default
                } else {
                    (infos[0].max * 0.6).max(infos[0].default + 6.0)
                };
                edits.push(Edit {
                    param: 0,
                    value: target_v.clamp(infos[0].min, infos[0].max),
                    ended: true,
                });
            }
        });
        ui.add_space(4.0);
    } else if matches!(
        insert.kind,
        FxKind::Compressor | FxKind::MultiComp | FxKind::Limiter
    ) {
        ui.horizontal(|ui| {
            let (led_rect, _) = ui.allocate_exact_size(vec2(24.0, 24.0), Sense::hover());
            let on = !insert.bypass;
            if crate::widgets::daw_led_button(
                ui,
                led_rect.center(),
                8.5,
                ui.make_persistent_id(("dyn_led", slot)),
                on,
                false,
            ) {
                insert.bypass = !insert.bypass;
            }
            ui.label(RichText::new("ENGAGE").size(9.5).color(DIM));
            if insert.kind == FxKind::MultiComp {
                let target = AutoTarget::Fx {
                    slot: slot as u8,
                    param: FOUR_BANDS as u8,
                };
                let played = track.auto.played(target, beat);
                let mut four = played.unwrap_or(insert.params[FOUR_BANDS]) >= 0.5;
                if ui
                    .add_enabled(
                        played.is_none() && automation::editable(track, target),
                        egui::Checkbox::new(&mut four, tr("Four Bands")),
                    )
                    .changed()
                {
                    edits.push(Edit {
                        param: FOUR_BANDS,
                        value: u8::from(four) as f32,
                        ended: true,
                    });
                }
            }
        });
        ui.add_space(2.0);
    }
    ui.horizontal_wrapped(|ui| {
        for k in 0..cells {
            if insert.kind == FxKind::Filter && k == 2 {
                continue;
            }
            if insert.kind == FxKind::LemonDist && k < 3 {
                continue;
            }
            if insert.kind == FxKind::MultiComp && k == FOUR_BANDS {
                continue;
            }
            let info = &insert.kind.params()[k];
            let target = AutoTarget::Fx {
                slot: slot as u8,
                param: k as u8,
            };
            let played = track.auto.played(target, beat);
            let value = played
                .map(|n| info.from_norm(n))
                .unwrap_or(insert.params[k]);
            let locked = played.is_some() || !automation::editable(track, target);
            let automated = !track.auto.lane(target).is_empty();
            let change = param_knob(
                ui,
                info,
                value,
                locked,
                automated,
                accent,
                insert.kind,
                None,
            );
            if let Some((value, ended)) = change {
                edits.push(Edit {
                    param: k,
                    value,
                    ended,
                });
            }
        }
    });
}

/// The names of a plug-in's controls as `&'static str`, for [`ParamInfo`]: each distinct name is
/// kept once for the life of the program (a plug-in has a few dozen at most).
fn static_name(name: &str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static NAMES: OnceLock<Mutex<HashMap<String, &'static str>>> = OnceLock::new();
    let mut map = NAMES
        .get_or_init(|| Mutex::new(HashMap::new()))
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(known) = map.get(name) {
        return known;
    }
    let leaked: &'static str = Box::leak(name.to_string().into_boxed_str());
    map.insert(name.to_string(), leaked);
    leaked
}

/// The knobs of a LADSPA effect: one for each control input, in the plug-in's own name and
/// range (a toggle shows On or Off, a whole-number control steps). The settings are kept as
/// positions from 0 to 1, so automation lanes work like those of the built-in effects.
fn plugin_rack(
    ui: &mut Ui,
    insert: &Insert,
    track: &Track,
    slot: usize,
    beat: f64,
    accent: Color32,
    edits: &mut Vec<Edit>,
) {
    let Some(id) = insert.plugin else {
        return;
    };
    let Some(info) = crate::plugins::info(id) else {
        ui.label(tr(
            "This plug-in is not on this computer; the sound passes through.",
        ));
        return;
    };
    if info.controls.is_empty() {
        ui.label(tr("This plug-in has no settings."));
        return;
    }
    ui.horizontal_wrapped(|ui| {
        for (k, c) in info.controls.iter().enumerate() {
            let target = AutoTarget::Fx {
                slot: slot as u8,
                param: k as u8,
            };
            let played = track.auto.played(target, beat);
            let norm = played.unwrap_or(insert.params[k]);
            let value = c.at_norm(norm);
            let locked = played.is_some() || !automation::editable(track, target);
            let automated = !track.auto.lane(target).is_empty();
            let (lo, hi) = c.range();
            let knob = ParamInfo {
                name: static_name(&c.name),
                min: lo,
                max: hi,
                default: c.clamp(c.default),
                unit: "",
                log: c.log && lo > 0.0,
            };
            let text = |v: f32| c.text(c.clamp(v));
            let change = param_knob(
                ui,
                &knob,
                value,
                locked,
                automated,
                accent,
                FxKind::Plugin,
                Some(&text),
            );
            if let Some((v, ended)) = change {
                edits.push(Edit {
                    param: k,
                    value: c.to_norm(v),
                    ended,
                });
            }
        }
    });
}

/// One knob cell: label, knob, value. Returns a change when the user moves it.
#[allow(clippy::too_many_arguments)]
fn param_knob(
    ui: &mut Ui,
    info: &ParamInfo,
    value: f32,
    locked: bool,
    automated: bool,
    accent: Color32,
    kind: FxKind,
    text: Option<&dyn Fn(f32) -> String>,
) -> Option<(f32, bool)> {
    let (cell, _) = ui.allocate_exact_size(vec2(94.0, 86.0), Sense::hover());
    let g = ui.painter_at(cell);
    if automated {
        g.circle_filled(pos2(cell.left() + 6.0, cell.top() + 6.0), 2.5, accent);
    }
    if locked {
        let norm = info.to_norm(value);
        let c = pos2(cell.center().x, cell.center().y + 2.0);
        g.text(
            pos2(cell.center().x, cell.top() + 8.0),
            Align2::CENTER_CENTER,
            info.name,
            FontId::proportional(9.5),
            FAINT,
        );
        arc(
            &g,
            c,
            19.0,
            -225f32.to_radians(),
            (-225.0 + 270.0 * norm).to_radians(),
            FAINT,
            2.2,
        );
        crate::widgets::draw_knob(&g, c, 15.0, norm * 2.0 - 1.0);
        let formatted = match text {
            Some(f) => f(value),
            None => param_text(kind, info, value),
        };
        g.text(
            pos2(cell.center().x, cell.bottom() - 8.0),
            Align2::CENTER_CENTER,
            formatted,
            FontId::monospace(9.5),
            FAINT,
        );
        return None;
    }

    let style = if kind == FxKind::Filter && info.name == "Mode" {
        crate::daw_knob::DawKnobStyle::Stepped { steps: 3 }
    } else if kind == FxKind::KestrelEq {
        match info.name {
            "Mode" => crate::daw_knob::DawKnobStyle::Stepped { steps: 4 },
            "Phase" => crate::daw_knob::DawKnobStyle::Stepped { steps: 2 },
            "HPF" | "Low Freq" => crate::daw_knob::DawKnobStyle::Stepped { steps: 5 },
            "Mid Freq" => crate::daw_knob::DawKnobStyle::Stepped { steps: 7 },
            _ => crate::daw_knob::DawKnobStyle::Continuous,
        }
    } else {
        crate::daw_knob::DawKnobStyle::Continuous
    };
    let finish = match kind {
        FxKind::PultEq | FxKind::KestrelEq | FxKind::Reverb | FxKind::LemonReverb => {
            crate::daw_knob::DawKnobFinish::VintageFluted
        }
        FxKind::Overdrive | FxKind::Filter => crate::daw_knob::DawKnobFinish::MiniMoog,
        FxKind::LemonDist
        | FxKind::LemonClip
        | FxKind::LemonTransient
        | FxKind::LemonLimiter
        | FxKind::LemonDelay => crate::daw_knob::DawKnobFinish::Jp8000,
        _ => crate::daw_knob::DawKnobFinish::StudioMatte,
    };
    let res = crate::daw_knob::draw_with_finish(
        ui,
        &g,
        cell,
        crate::daw_knob::DawKnobConfig {
            id: ui.scope_id().with(("fx_knob", kind as u8, info.name)),
            label: info.name,
            help_id: "",
            style,
            min: info.min,
            max: info.max,
            default: info.default,
            log: info.log && info.min > 0.0,
            bipolar: info.min < 0.0 && info.max > 0.0,
            accent: accent == theme::ALLOY_CYAN || accent == theme::ACCENT_CYAN,
            unit: info.unit,
            diameter: 40.0,
        },
        value,
        None,
        finish,
    );
    let stopped = res.response.drag_stopped();
    let dragged = res.response.dragged();
    if automated {
        res.response.on_hover_text(tr("Automated"));
    }
    if res.changed {
        Some((res.value, stopped || !dragged))
    } else if stopped {
        Some((value, true))
    } else {
        None
    }
}

/// A parameter's value with the units the effect uses (and names for mode switches).
pub(crate) fn param_text(kind: FxKind, info: &ParamInfo, v: f32) -> String {
    if kind == FxKind::Filter && info.name == "Mode" {
        return ["Low Pass", "High Pass", "Band Pass"][(v.round() as usize).min(2)].to_string();
    }
    if kind == FxKind::PultEq {
        if let Some(text) = pult_text(info.name, v) {
            return text;
        }
    }
    if kind == FxKind::KestrelEq {
        if let Some(text) = kestrel_text(info.name, v) {
            return text;
        }
    }
    if kind == FxKind::VortexPulse && info.name == "VCA" {
        return prowave_engine::vortex_pulse::VCA_NAMES[usize::from(v >= 0.5)].to_string();
    }
    if kind == FxKind::FetComp {
        if let Some(text) = hornet_text(info.name, v) {
            return text;
        }
    }
    if kind == FxKind::VortexPulse && info.name == "VCA" {
        return prowave_engine::vortex_pulse::VCA_NAMES[usize::from(v >= 0.5)].to_string();
    }
    if kind == FxKind::Plumbline {
        if let Some(i) = FxKind::Plumbline
            .params()
            .iter()
            .position(|q| q.name == info.name)
        {
            return prowave_engine::plumbline::mixer_value_text(i, v);
        }
    }
    if kind == FxKind::Decimator && info.name == "Bits" {
        return if v >= 23.5 {
            "24 bit (off)".into()
        } else {
            format!("{v:.1} bit")
        };
    }
    if matches!(kind, FxKind::Decimator | FxKind::LoFi) && info.unit == "Hz" {
        return if v >= 1000.0 {
            format!("{:.1} kHz", v / 1000.0)
        } else {
            format!("{v:.0} Hz")
        };
    }
    if matches!(info.name, "Amp" | "Cabinet") {
        return format!("{:.0}", v + 1.0);
    }
    if info.name == "Reverse" {
        return if v >= 0.5 { "On".into() } else { "Off".into() };
    }
    knob_text(info, v)
}

/// Pult EQ's selectors by name (the knob stops at whole positions): the mode, and the frequency
/// of each selector; its dials run 0 to 10 like the hardware's.
fn pult_text(name: &str, v: f32) -> Option<String> {
    use prowave_engine::pult_eq::{atten_freq_hz, high_freq_hz, low_freq_hz, mode_name};
    let hz = |f: f32| {
        if f >= 1000.0 {
            format!("{} kHz", f / 1000.0)
        } else {
            format!("{f} Hz")
        }
    };
    match name {
        "Mode" => Some(tr(mode_name(v)).to_string()),
        "Low Freq" => Some(hz(low_freq_hz(v))),
        "High Freq" => Some(hz(high_freq_hz(v))),
        "Atten Freq" => Some(hz(atten_freq_hz(v))),
        "Input" | "Output" => None,
        _ => Some(format!("{v:.1}")),
    }
}

/// Hornet Compressor's dials by name: Attack and Release show the dial position (1 to 7, 7
/// the fastest) with the time it gives, Ratio its setting and Stereo Link on or off.
fn hornet_text(name: &str, v: f32) -> Option<String> {
    use prowave_engine::hornet::{attack_us, ratio_name, release_ms};
    match name {
        "Attack" => {
            let us = attack_us(v);
            Some(if us >= 1000.0 {
                format!("{v:.1} ({:.1} ms)", us / 1000.0)
            } else {
                format!("{v:.1} ({us:.0} µs)")
            })
        }
        "Release" => {
            let ms = release_ms(v);
            Some(if ms >= 1000.0 {
                format!("{v:.1} ({:.2} s)", ms / 1000.0)
            } else {
                format!("{v:.1} ({ms:.0} ms)")
            })
        }
        "Ratio" => Some(ratio_name(v).to_string()),
        "Stereo Link" => Some(if v >= 0.5 { "On" } else { "Off" }.to_string()),
        _ => None,
    }
}

/// Kestrel EQ's selectors by name (the knob stops at whole positions): the mode, the switched
/// frequencies (position 0 is Off) and the polarity switch.
fn kestrel_text(name: &str, v: f32) -> Option<String> {
    use prowave_engine::kestrel_eq::{hpf_hz, low_freq_hz, mid_freq_hz, mode_name};
    let hz = |f: Option<f32>| match f {
        None => tr("Off").to_string(),
        Some(f) if f >= 1000.0 => format!("{} kHz", f / 1000.0),
        Some(f) => format!("{f} Hz"),
    };
    match name {
        "Mode" => Some(tr(mode_name(v)).to_string()),
        "HPF" => Some(hz(hpf_hz(v))),
        "Low Freq" => Some(hz(low_freq_hz(v))),
        "Mid Freq" => Some(hz(mid_freq_hz(v))),
        "Phase" => Some(if v >= 0.5 { "180°" } else { "0°" }.to_string()),
        _ => None,
    }
}

/// Draws an arc between two angles (radians, screen space) around `c`.
fn arc(g: &egui::Painter, c: Pos2, r: f32, from: f32, to: f32, color: Color32, width: f32) {
    let n = 28;
    let mut pts = Vec::with_capacity(n + 1);
    for i in 0..=n {
        let a = from + (to - from) * i as f32 / n as f32;
        pts.push(c + vec2(a.cos(), a.sin()) * r);
    }
    g.add(Shape::line(pts, Stroke::new(width, color)));
}

/// A panel with the window's inset background and a hairline border.
fn inset(ui: &mut Ui, height: f32, add: impl FnOnce(&egui::Painter, Rect)) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    let g = ui.painter_at(rect);
    g.rect_filled(rect, CornerRadius::same(5), INSET);
    g.rect_stroke(
        rect,
        CornerRadius::same(5),
        Stroke::new(1.0, LINE),
        StrokeKind::Inside,
    );
    add(&g, rect.shrink(1.0));
}

fn graph_grid(g: &egui::Painter, rect: Rect, xs: &[f32], ys: &[f32], color: Color32) {
    for x in xs {
        let x = rect.left() + rect.width() * x;
        g.line_segment(
            [pos2(x, rect.top()), pos2(x, rect.bottom())],
            Stroke::new(1.0, color),
        );
    }
    for y in ys {
        let y = rect.top() + rect.height() * y;
        g.line_segment(
            [pos2(rect.left(), y), pos2(rect.right(), y)],
            Stroke::new(1.0, color),
        );
    }
}

/// Puts an edited effect and the setting moves of its window into the project (and the
/// automation), and closes the window when it was closed.
#[allow(clippy::too_many_arguments)]
fn finish(
    p: &mut Project,
    s: &mut UiState,
    ti: usize,
    slot: usize,
    insert: Insert,
    mut edited: Insert,
    edits: Vec<Edit>,
    open: bool,
) {
    let beat = p.position_beats;
    if edited != insert {
        edited.params = edited.kind.clamp_params(edited.params);
        if ti == crate::mixer::MASTER_STRIP {
            if let Some(i) = p.master_inserts.get_mut(slot) {
                *i = edited;
            }
        } else {
            p.tracks[ti].inserts[slot] = edited;
        }
    }
    if ti == crate::mixer::MASTER_STRIP {
        // No automation lanes on the Stereo Out strip: a knob moves the setting itself.
        if let Some(ins) = p.master_inserts.get_mut(slot) {
            for e in &edits {
                if let Some(info) = ins.kind.params().get(e.param) {
                    if e.value.is_finite() {
                        ins.params[e.param] = e.value.clamp(info.min, info.max);
                    }
                }
            }
        }
        if !open {
            s.mixer.fx_window = None;
        }
        return;
    }
    let playing = p.playing;
    for e in edits {
        let target = AutoTarget::Fx {
            slot: slot as u8,
            param: e.param as u8,
        };
        automation::moved(&mut p.tracks[ti], target, e.value);
        if e.ended {
            automation::released(&mut p.tracks[ti], target, beat, playing);
        }
    }
    if !open {
        s.mixer.fx_window = None;
    }
}

/// What a control of the amplifier shows at `beat`: its lane's value while the strip plays
/// one, else the setting the user made.
fn shown(insert: &Insert, track: &Track, slot: usize, param: usize, beat: f64) -> f32 {
    let info = &insert.kind.params()[param];
    let target = AutoTarget::Fx {
        slot: slot as u8,
        param: param as u8,
    };
    track
        .auto
        .played(target, beat)
        .map(|n| info.from_norm(n))
        .unwrap_or(insert.params[param])
}

/// A setting under a knob, in its own units.
fn knob_text(info: &ParamInfo, v: f32) -> String {
    if info.unit == "dB" {
        format!("{v:+.1} dB")
    } else if info.unit.is_empty() && info.min >= 0.0 && info.max <= 10.0 {
        format!("{v:.1}")
    } else if info.unit.is_empty() {
        format!("{:.0} %", v * 100.0)
    } else {
        format!("{v:.1} {}", info.unit)
    }
}

struct RigFace<'a> {
    insert: &'a Insert,
    track: &'a Track,
    slot: usize,
    beat: f64,
    edits: &'a mut Vec<Edit>,
}

impl RigFace<'_> {
    fn value(&self, param: usize) -> f32 {
        shown(self.insert, self.track, self.slot, param, self.beat)
    }

    fn target(&self, param: usize) -> AutoTarget {
        AutoTarget::Fx {
            slot: self.slot as u8,
            param: param as u8,
        }
    }

    fn editable(&self, param: usize) -> bool {
        automation::editable(self.track, self.target(param))
    }

    fn edit(&mut self, param: usize, value: f32, ended: bool) {
        self.edits.push(Edit {
            param,
            value,
            ended,
        });
    }

    fn knob(&mut self, ui: &mut Ui, param: usize, label: &'static str) {
        let info = ParamInfo {
            name: label,
            ..self.insert.kind.params()[param]
        };
        let automated = !self.track.auto.lane(self.target(param)).is_empty();
        if let Some((v, ended)) = ui
            .push_id(param, |ui| {
                param_knob(
                    ui,
                    &info,
                    self.value(param),
                    !self.editable(param),
                    automated,
                    theme::accent(),
                    self.insert.kind,
                    None,
                )
            })
            .inner
        {
            self.edit(param, v, ended);
        }
    }

    fn choose(&mut self, ui: &mut Ui, param: usize, names: &[&str], width: f32) {
        let active = (self.value(param).round() as usize).min(names.len() - 1);
        ui.add_enabled_ui(self.editable(param), |ui| {
            let widget_id = ui.make_persistent_id(("rig", self.slot, param));
            if param == 12 && std::env::var_os("PROWAVE_SHOT_OPEN_TONESTACK").is_some() {
                let popup_id = widget_id.with("popup");
                if !egui::Popup::is_id_open(ui.ctx(), popup_id) {
                    egui::Popup::open_id(ui.ctx(), popup_id);
                }
            }
            let mut combo = egui::ComboBox::from_id_salt(("rig", self.slot, param))
                .width(width)
                .selected_text(names[active]);
            if param == 12 {
                combo = combo.height(470.0);
            }
            combo.show_ui(ui, |ui| {
                for (i, name) in names.iter().enumerate() {
                    if ui.selectable_label(i == active, *name).clicked() && i != active {
                        self.edit(param, i as f32, true);
                    }
                }
            });
        });
    }
}

fn rig_card() -> egui::Frame {
    egui::Frame::new()
        .fill(theme::active_tokens().well_bg)
        .stroke(theme::BORDER_STROKE)
        .corner_radius(6)
        .inner_margin(egui::Margin::same(8))
}

fn cab_ir_siblings(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut wavs: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| e.eq_ignore_ascii_case("wav"))
        })
        .collect();
    wavs.sort();
    wavs
}

fn cab_ir_curve(
    ctx: &egui::Context,
    id: crate::ir_files::IrFileId,
) -> Option<std::sync::Arc<Vec<f32>>> {
    let key = egui::Id::unique(("cab_ir_curve", id.number()));
    if let Some(cached) = ctx.data(|d| d.get_temp::<Option<std::sync::Arc<Vec<f32>>>>(key)) {
        return cached;
    }
    let rx_key = egui::Id::unique(("cab_ir_curve_rx", id.number()));
    if let Some(rx) = ctx.data(|d| {
        d.get_temp::<std::sync::Arc<std::sync::Mutex<std::sync::mpsc::Receiver<Option<Vec<f32>>>>>>(
            rx_key,
        )
    }) {
        if let Ok(guard) = rx.lock() {
            match guard.try_recv() {
                Ok(res) => {
                    let out = res.map(std::sync::Arc::new);
                    ctx.data_mut(|d| {
                        d.remove::<std::sync::Arc<
                            std::sync::Mutex<std::sync::mpsc::Receiver<Option<Vec<f32>>>>,
                        >>(rx_key);
                        d.insert_temp(key, out.clone());
                    });
                    return out;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint();
                    return None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    ctx.data_mut(|d| {
                        d.remove::<std::sync::Arc<
                            std::sync::Mutex<std::sync::mpsc::Receiver<Option<Vec<f32>>>>,
                        >>(rx_key);
                        d.insert_temp(key, None::<std::sync::Arc<Vec<f32>>>);
                    });
                    return None;
                }
            }
        }
        return None;
    }
    let (tx, rx) = std::sync::mpsc::channel();
    let _ = std::thread::Builder::new()
        .name("cab-ir-curve".into())
        .spawn(move || {
            let curve = crate::ir_files::load(id).ok().map(|ir| {
                let frames = prowave_engine::ir_file::prepare_cab_ir(&ir, 48_000);
                prowave_engine::ir_file::cab_ir_magnitude_curve(&frames, 48_000, 64)
            });
            let _ = tx.send(curve);
        });
    ctx.data_mut(|d| d.insert_temp(rx_key, std::sync::Arc::new(std::sync::Mutex::new(rx))));
    ctx.request_repaint();
    None
}

fn draw_cab_ir_curve(ui: &mut Ui, curve: Option<&[f32]>, width: f32, height: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 4.0, theme::active_tokens().canvas_bg);
    painter.rect_stroke(
        rect,
        4.0,
        egui::Stroke::new(1.0, theme::active_tokens().border),
        egui::StrokeKind::Inside,
    );
    // Horizontal dB grid lines (-24, -12, 0 dB)
    for db in [-24.0f32, -12.0, 0.0] {
        let t = (12.0 - db) / 48.0;
        let y = rect.top() + t * rect.height();
        painter.line_segment(
            [pos2(rect.left() + 1.0, y), pos2(rect.right() - 1.0, y)],
            egui::Stroke::new(1.0, theme::active_tokens().grid_line),
        );
    }
    let Some(points) = curve.filter(|c| c.len() >= 2) else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            tr("Load a .wav IR to view response"),
            egui::FontId::proportional(10.5),
            theme::TEXT_MUTED,
        );
        return;
    };
    let n = (points.len() - 1) as f32;
    let line: Vec<egui::Pos2> = points
        .iter()
        .enumerate()
        .map(|(i, &db)| {
            let x = rect.left() + 4.0 + (i as f32 / n) * (rect.width() - 8.0);
            let t = (12.0 - db.clamp(-36.0, 12.0)) / 48.0;
            let y = rect.top() + 4.0 + t * (rect.height() - 8.0);
            pos2(x, y)
        })
        .collect();
    painter.add(egui::Shape::line(
        line,
        egui::Stroke::new(1.75, theme::accent()),
    ));
}

fn nam_siblings(path: &std::path::Path) -> Vec<std::path::PathBuf> {
    let Some(dir) = path.parent() else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut files: Vec<std::path::PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension().and_then(|e| e.to_str()).is_some_and(|e| {
                    e.eq_ignore_ascii_case("nam") || e.eq_ignore_ascii_case("namb")
                })
        })
        .collect();
    files.sort();
    files
}

fn amp_faceplate(
    ui: &mut Ui,
    face: &mut RigFace<'_>,
    ir_file: &mut Option<crate::ir_files::IrFileId>,
    nam_file: &mut Option<crate::nam_files::NamFileId>,
) {
    let amps = AMP_MODELS.map(tr);
    let cabs = AMP_CABS.map(tr);
    let tonestacks = AMP_TONESTACKS.map(tr);
    let narrow = ui.available_width() < 420.0;

    // -----------------------------------------------------------------
    // Top — Amp Head Unit
    // -----------------------------------------------------------------
    let mut capture_mode = face.value(17) >= 0.5;
    rig_card().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(tr("AMP HEAD"))
                    .size(10.0)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.separator();
            if ui.selectable_label(!capture_mode, tr("Modeled")).clicked() && capture_mode {
                capture_mode = false;
                face.edit(17, 0.0, true);
            }
            if ui.selectable_label(capture_mode, tr("Capture")).clicked() && !capture_mode {
                capture_mode = true;
                face.edit(17, 1.0, true);
            }
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);
        if !capture_mode {
            ui.horizontal_wrapped(|ui| {
                ui.horizontal(|ui| {
                    ui.label(tr("Amp"));
                    face.choose(ui, 0, &amps, if narrow { 112.0 } else { 136.0 });
                });
                ui.horizontal(|ui| {
                    ui.label(tr("Tonestack"));
                    face.choose(ui, 12, &tonestacks, if narrow { 128.0 } else { 164.0 });
                });
            });
            ui.add_space(4.0);
        }
        if capture_mode {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Load Capture (.nam)…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(tr("NAM Capture"), &["nam", "namb", "NAM", "NAMB"])
                        .pick_file()
                    {
                        let id = crate::nam_files::intern(&path);
                        crate::nam_files::forget(id);
                        *nam_file = Some(id);
                    }
                }
                if let Some(current_id) = *nam_file {
                    let current_path = crate::nam_files::path(current_id);
                    let siblings = current_path
                        .as_deref()
                        .map(nam_siblings)
                        .unwrap_or_default();
                    let cur_idx = current_path
                        .as_ref()
                        .and_then(|cp| siblings.iter().position(|s| s == cp));
                    let can_step = siblings.len() > 1 && cur_idx.is_some();
                    if ui
                        .add_enabled(can_step, egui::Button::new("◀"))
                        .on_hover_text(tr("Previous capture in folder"))
                        .clicked()
                    {
                        if let Some(idx) = cur_idx {
                            let prev = if idx == 0 {
                                siblings.len() - 1
                            } else {
                                idx - 1
                            };
                            *nam_file = Some(crate::nam_files::intern(&siblings[prev]));
                        }
                    }
                    if ui
                        .add_enabled(can_step, egui::Button::new("▶"))
                        .on_hover_text(tr("Next capture in folder"))
                        .clicked()
                    {
                        if let Some(idx) = cur_idx {
                            let next = (idx + 1) % siblings.len();
                            *nam_file = Some(crate::nam_files::intern(&siblings[next]));
                        }
                    }
                    if ui.button(tr("Clear")).clicked() {
                        *nam_file = None;
                    }
                }
            });
            if let Some(current_id) = *nam_file {
                let filename = crate::nam_files::name(current_id);
                match crate::nam_files::peek_meta(current_id) {
                    Some(Ok(meta)) => {
                        ui.label(
                            egui::RichText::new(format!(
                                "{filename} · {} · {} Hz",
                                meta.arch, meta.sample_rate
                            ))
                            .size(11.0)
                            .color(theme::TEXT),
                        );
                    }
                    Some(Err(err)) => {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} ({err})",
                                tr("Unsupported or missing capture — using Modeled head")
                            ))
                            .size(10.5)
                            .color(theme::ACCENT_AMBER),
                        );
                    }
                    None => {
                        ui.label(
                            egui::RichText::new(format!("{filename} · {}", tr("Loading…")))
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                }
            } else {
                ui.label(
                    egui::RichText::new(tr("No capture loaded — using Modeled head fallback."))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
            }
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                face.knob(ui, 18, tr("Input"));
                face.knob(ui, 19, tr("Level"));
            });
        } else if narrow {
            ui.horizontal_wrapped(|ui| {
                for (idx, label) in [
                    (1, tr("Gain")),
                    (2, tr("Bass")),
                    (3, tr("Mid")),
                    (4, tr("Treble")),
                    (5, tr("Presence")),
                    (6, tr("Master")),
                    (10, tr("Circuit Clip")),
                    (11, tr("Tape Saturation")),
                ] {
                    face.knob(ui, idx, label);
                }
            });
        } else {
            ui.vertical(|ui| {
                for row in [
                    [
                        (1, tr("Gain")),
                        (2, tr("Bass")),
                        (3, tr("Mid")),
                        (4, tr("Treble")),
                    ],
                    [
                        (5, tr("Presence")),
                        (6, tr("Master")),
                        (10, tr("Circuit Clip")),
                        (11, tr("Tape Saturation")),
                    ],
                ] {
                    ui.horizontal_wrapped(|ui| {
                        for (idx, name) in row {
                            face.knob(ui, idx, name);
                        }
                    });
                }
            });
        }
    });

    ui.add_space(6.0);

    // -----------------------------------------------------------------
    // Bottom — Unified Cabinet Unit
    // -----------------------------------------------------------------
    let mut custom_ir = face.value(13) >= 0.5;
    rig_card().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(tr("CABINET"))
                    .size(10.0)
                    .strong()
                    .color(theme::TEXT_MUTED),
            );
            ui.separator();
            if ui.selectable_label(!custom_ir, tr("Modeled")).clicked() && custom_ir {
                custom_ir = false;
                face.edit(13, 0.0, true);
            }
            if ui.selectable_label(custom_ir, tr("Custom IR")).clicked() && !custom_ir {
                custom_ir = true;
                face.edit(13, 1.0, true);
            }
            if !custom_ir {
                ui.separator();
                ui.horizontal(|ui| {
                    ui.label(tr("Cabinet"));
                    face.choose(ui, 7, &cabs, if narrow { 120.0 } else { 150.0 });
                });
            }
        });
        ui.add_space(4.0);
        ui.separator();
        ui.add_space(4.0);

        if custom_ir {
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Load IR (.wav)…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter(tr("Impulse Response"), &["wav", "WAV"])
                        .pick_file()
                    {
                        let id = crate::ir_files::intern(&path);
                        crate::ir_files::forget(id);
                        *ir_file = Some(id);
                    }
                }
                if let Some(current_id) = *ir_file {
                    let current_path = crate::ir_files::path(current_id);
                    let siblings = current_path
                        .as_deref()
                        .map(cab_ir_siblings)
                        .unwrap_or_default();
                    let cur_idx = current_path
                        .as_ref()
                        .and_then(|cp| siblings.iter().position(|s| s == cp));
                    let can_step = siblings.len() > 1 && cur_idx.is_some();
                    if ui
                        .add_enabled(can_step, egui::Button::new("◀"))
                        .on_hover_text(tr("Previous IR in folder"))
                        .clicked()
                    {
                        if let Some(idx) = cur_idx {
                            let prev = if idx == 0 {
                                siblings.len() - 1
                            } else {
                                idx - 1
                            };
                            let id = crate::ir_files::intern(&siblings[prev]);
                            *ir_file = Some(id);
                        }
                    }
                    if ui
                        .add_enabled(can_step, egui::Button::new("▶"))
                        .on_hover_text(tr("Next IR in folder"))
                        .clicked()
                    {
                        if let Some(idx) = cur_idx {
                            let next = (idx + 1) % siblings.len();
                            let id = crate::ir_files::intern(&siblings[next]);
                            *ir_file = Some(id);
                        }
                    }
                    if ui.button(tr("Clear")).clicked() {
                        *ir_file = None;
                    }
                }
            });

            if let Some(current_id) = *ir_file {
                let filename = crate::ir_files::name(current_id);
                match crate::ir_files::peek(current_id) {
                    Some(Ok(ir)) => {
                        ui.label(
                            egui::RichText::new(format!(
                                "{filename} · {} Hz · {:.0} ms",
                                ir.sample_rate,
                                ir.seconds()
                                    .min(prowave_engine::ir_file::MAX_CAB_IR_SECONDS)
                                    * 1000.0
                            ))
                            .size(11.0)
                            .color(theme::TEXT),
                        );
                    }
                    Some(Err(err)) => {
                        ui.label(
                            egui::RichText::new(format!(
                                "{} ({err})",
                                tr("Missing or unreadable IR — using Modeled cabinet")
                            ))
                            .size(10.5)
                            .color(theme::ACCENT_AMBER),
                        );
                    }
                    None => {
                        ui.label(
                            egui::RichText::new(format!("{filename} · {}", tr("Loading…")))
                                .size(11.0)
                                .color(theme::TEXT_MUTED),
                        );
                    }
                }
            } else {
                ui.label(
                    egui::RichText::new(tr("No IR loaded — using Modeled cabinet fallback."))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
            }

            ui.add_space(4.0);
            let curve = (*ir_file).and_then(|id| cab_ir_curve(ui.ctx(), id));
            let draw_controls = |ui: &mut Ui, face: &mut RigFace<'_>| {
                ui.horizontal_wrapped(|ui| {
                    face.knob(ui, 14, tr("Level"));
                    face.knob(ui, 15, tr("Low Cut"));
                    face.knob(ui, 16, tr("High Cut"));
                });
            };
            if narrow {
                draw_cab_ir_curve(
                    ui,
                    curve.as_deref().map(Vec::as_slice),
                    ui.available_width().max(160.0),
                    72.0,
                );
                ui.add_space(4.0);
                draw_controls(ui, face);
            } else {
                ui.horizontal(|ui| {
                    draw_controls(ui, face);
                    ui.add_space(8.0);
                    let w = ui.available_width().max(160.0);
                    draw_cab_ir_curve(ui, curve.as_deref().map(Vec::as_slice), w, 74.0);
                });
            }
            return;
        }

        let mut x = face.value(8).clamp(0.0, 1.0);
        let mut y = (face.value(9) / 100.0).clamp(0.0, 1.0);
        let pad_w = if narrow { 132.0 } else { 164.0 };
        let pad_h = 116.0;

        let mut draw_xy = |ui: &mut Ui, x: &mut f32, y: &mut f32| {
            let (rect, _) = ui.allocate_exact_size(vec2(pad_w, pad_h), Sense::hover());
            let editable = face.editable(8) && face.editable(9);
            let id = ui.scope_id().with(("amp_mic", face.slot));
            let dragging = ui.ctx().data(|d| d.get_temp::<bool>(id)).unwrap_or(false);
            let changed = ui
                .add_enabled_ui(editable, |ui| {
                    ui.scope(|ui| {
                        crate::widgets::daw_xy_pad(
                            ui,
                            rect,
                            id,
                            x,
                            y,
                            tr("Mic"),
                            tr("Mic Distance"),
                            theme::accent(),
                        )
                    })
                    .inner
                })
                .inner;
            let released = ui.input(|i| i.pointer.any_released());
            let ended = released && (changed || dragging);
            if changed || ended {
                face.edit(8, *x, ended);
                face.edit(9, *y * 100.0, ended);
            }
            if changed && !released {
                ui.ctx().data_mut(|d| d.insert_temp(id, true));
            } else if ended {
                ui.ctx().data_mut(|d| d.insert_temp(id, false));
            }
        };

        let draw_readouts = |ui: &mut Ui, mic_x: f32, mic_y: f32| {
            ui.vertical(|ui| {
                ui.add_space(6.0);
                let pos_pct = (mic_x * 100.0).round() as i32;
                let dist_pct = (mic_y * 100.0).round() as i32;
                let pos_desc = if mic_x < 0.35 {
                    tr("Cone Edge")
                } else if mic_x > 0.65 {
                    tr("Dust Cap")
                } else {
                    tr("Mid Cone")
                };
                let dist_desc = if mic_y < 0.35 {
                    tr("Close")
                } else if mic_y > 0.65 {
                    tr("Far")
                } else {
                    tr("Mid Room")
                };
                ui.label(
                    egui::RichText::new(tr("Mic Position"))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
                ui.label(
                    egui::RichText::new(format!("{pos_pct}% · {pos_desc}"))
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add(
                    egui::ProgressBar::new(mic_x)
                        .desired_height(4.0)
                        .fill(theme::accent()),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(tr("Mic Distance"))
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                );
                ui.label(
                    egui::RichText::new(format!("{dist_pct}% · {dist_desc}"))
                        .size(12.0)
                        .strong()
                        .color(theme::TEXT),
                );
                ui.add(
                    egui::ProgressBar::new(mic_y)
                        .desired_height(4.0)
                        .fill(theme::highlight()),
                );
                ui.add_space(8.0);
                ui.label(
                    egui::RichText::new(tr("Drag puck to position mic across speaker cone."))
                        .size(10.0)
                        .color(theme::TEXT_MUTED),
                );
            });
        };

        if narrow {
            ui.vertical(|ui| {
                draw_xy(ui, &mut x, &mut y);
                draw_readouts(ui, x, y);
            });
        } else {
            ui.horizontal(|ui| {
                draw_xy(ui, &mut x, &mut y);
                ui.add_space(12.0);
                draw_readouts(ui, x, y);
            });
        }
    });
}

fn guitar_board_face(ui: &mut Ui, face: &mut RigFace<'_>) {
    use prowave_engine::guitar_board::{pedal_order, CONFIG, ORDER, PEDALS, ROUTE, STRIDE};

    let mode = face.value(0).round() as usize;
    rig_card().show(ui, |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Routing"));
            face.choose(
                ui,
                0,
                &[tr("Serial"), tr("Parallel"), tr("Crossover")],
                102.0,
            );
            if mode > 0 {
                ui.add_enabled_ui(mode == 2, |ui| face.knob(ui, 1, tr("Crossover")));
                face.knob(ui, 2, tr("Mix"));
                face.knob(ui, 3, tr("Bus A"));
                face.knob(ui, 4, tr("Bus B"));
            }
        });
    });
    ui.add_space(8.0);
    let mut displayed = face.insert.params;
    for (i, _) in PEDALS.iter().enumerate() {
        let p = CONFIG + i * STRIDE + ORDER;
        displayed[p] = face.value(p);
    }
    let order = pedal_order(&displayed);
    let label = [
        tr("Fuzz"),
        tr("Overdrive"),
        tr("Wah"),
        tr("Chorus"),
        tr("Phaser"),
        tr("Delay"),
        tr("Circuit Clip"),
        tr("Tape Saturation"),
        tr("Slew Distortion"),
        tr("Half-Cycle Glitch"),
    ];
    let draw_pedal_card = |ui: &mut Ui, face: &mut RigFace<'_>, j: usize, n: usize| {
        let base = CONFIG + n * STRIDE;
        ui.push_id(n, |ui| {
            rig_card().show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    for (delta, icon) in [(-1, "<"), (1, ">")] {
                        let swap = j
                            .checked_add_signed(delta)
                            .and_then(|index| order.get(index))
                            .map(|i| CONFIG + i * STRIDE + ORDER);
                        let enabled =
                            swap.is_some_and(|i| face.editable(i)) && face.editable(base + ORDER);
                        if ui.add_enabled(enabled, egui::Button::new(icon)).clicked() {
                            if let Some(other) = swap {
                                face.edit(base + ORDER, face.value(other), true);
                                face.edit(other, face.value(base + ORDER), true);
                            }
                        }
                    }
                    if mode == 0 {
                        let enabled = face.value(base + ROUTE) > 0.0;
                        if ui
                            .add_enabled(
                                face.editable(base + ROUTE),
                                egui::Button::selectable(
                                    enabled,
                                    if enabled { tr("On") } else { tr("Off") },
                                ),
                            )
                            .clicked()
                        {
                            face.edit(base + ROUTE, f32::from(!enabled), true);
                        }
                    } else {
                        face.choose(
                            ui,
                            base + ROUTE,
                            &[tr("Off"), tr("Bus A"), tr("Bus B")],
                            68.0,
                        );
                    }
                });
                if n == 8 {
                    ui.horizontal_wrapped(|ui| {
                        face.knob(ui, base, label[n]);
                        face.knob(
                            ui,
                            prowave_engine::guitar_board::SLEW_LIMIT,
                            tr("Slew Limit"),
                        );
                        face.knob(ui, prowave_engine::guitar_board::SLEW_TONE, tr("Tone"));
                        face.knob(ui, prowave_engine::guitar_board::SLEW_MIX, tr("Mix"));
                    });
                } else if n == 9 {
                    ui.horizontal_wrapped(|ui| {
                        face.knob(ui, base, label[n]);
                        face.knob(
                            ui,
                            prowave_engine::guitar_board::GLITCH_MULT,
                            tr("Multiplier"),
                        );
                        face.knob(ui, prowave_engine::guitar_board::GLITCH_MIX, tr("Mix"));
                    });
                } else {
                    ui.vertical_centered(|ui| face.knob(ui, base, label[n]));
                }
            });
        });
    };

    let (simple, multi): (Vec<(usize, usize)>, Vec<(usize, usize)>) =
        order.iter().copied().enumerate().partition(|&(_, n)| n < 8);
    let simple_cols = if ui.available_width() >= 680.0 {
        4
    } else if ui.available_width() >= 420.0 {
        2
    } else {
        1
    };
    for row in simple.chunks(simple_cols) {
        ui.columns(simple_cols, |cols| {
            for (col_idx, &(j, n)) in row.iter().enumerate() {
                draw_pedal_card(&mut cols[col_idx], face, j, n);
            }
        });
        ui.add_space(4.0);
    }
    let multi_cols = if ui.available_width() >= 520.0 { 2 } else { 1 };
    for row in multi.chunks(multi_cols) {
        ui.columns(multi_cols, |cols| {
            for (col_idx, &(j, n)) in row.iter().enumerate() {
                draw_pedal_card(&mut cols[col_idx], face, j, n);
            }
        });
        ui.add_space(4.0);
    }
}

fn mastering_face(ui: &mut Ui, face: &mut RigFace<'_>, reduction: f32) {
    use prowave_engine::master_assist::{BANDS, BAND_START, LEVEL};
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 118.0), Sense::hover());
    let g = ui.painter_at(rect);
    g.rect_filled(rect, 5.0, theme::active_tokens().canvas_bg);
    g.rect_stroke(rect, 5.0, theme::BORDER_STROKE, StrokeKind::Inside);
    let plot = rect.shrink2(vec2(14.0, 25.0));
    let y = plot.center().y;
    g.line_segment(
        [pos2(plot.left(), y), pos2(plot.right(), y)],
        theme::BORDER_STROKE,
    );
    let points: Vec<_> = (0..BANDS.len())
        .map(|i| {
            pos2(
                egui::lerp(plot.x_range(), i as f32 / (BANDS.len() - 1) as f32),
                y - face.value(BAND_START + i) * face.value(3) * plot.height() / 800.0,
            )
        })
        .collect();
    g.add(Shape::line(points, Stroke::new(1.5, theme::ACCENT_CYAN)));
    g.text(
        rect.left_top() + vec2(12.0, 11.0),
        Align2::LEFT_TOP,
        tr("Auto EQ"),
        FontId::proportional(11.0),
        theme::TEXT_MUTED,
    );
    g.text(
        rect.right_top() + vec2(-12.0, 11.0),
        Align2::RIGHT_TOP,
        format!("-{reduction:.1} dB"),
        FontId::monospace(11.0),
        theme::TEXT,
    );
    let level = face.value(LEVEL);
    if level > -80.0 {
        g.text(
            rect.left_bottom() + vec2(12.0, -8.0),
            Align2::LEFT_BOTTOM,
            format!("{}: {level:.1}", tr("Measured LUFS")),
            FontId::proportional(11.0),
            theme::TEXT_MUTED,
        );
    }
    ui.columns(4, |columns| {
        for (i, (ui, title)) in columns
            .iter_mut()
            .zip([
                tr("Target LUFS"),
                tr("Stereo Width"),
                tr("Ceiling"),
                tr("Auto EQ"),
            ])
            .enumerate()
        {
            ui.vertical_centered(|ui| face.knob(ui, i, title));
        }
    });
}

/// The EQ's gain over 20 Hz to 20 kHz, ±18 dB, with a node for each band.
fn eq_curve(
    ui: &mut Ui,
    kind: FxKind,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    accent: Color32,
) {
    inset(ui, 150.0, |g, rect| {
        let x_of = |hz: f32| rect.left() + (hz / 20.0).log10() / 3.0 * rect.width();
        let y_of = |db: f32| rect.center().y - db / 18.0 * rect.height() / 2.0;
        graph_grid(
            g,
            rect,
            &[
                x_of(50.0),
                x_of(100.0),
                x_of(200.0),
                x_of(500.0),
                x_of(1_000.0),
                x_of(2_000.0),
                x_of(5_000.0),
                x_of(10_000.0),
            ]
            .iter()
            .map(|x| (x - rect.left()) / rect.width())
            .collect::<Vec<_>>(),
            &[0.1667, 0.3333, 0.5, 0.6667, 0.8333],
            Color32::from_gray(0x25),
        );
        // The 0 dB line is brighter.
        g.line_segment(
            [pos2(rect.left(), y_of(0.0)), pos2(rect.right(), y_of(0.0))],
            Stroke::new(1.0, Color32::from_gray(0x44)),
        );
        let n = 180;
        let freqs: Vec<f32> = (0..=n)
            .map(|i| 20.0 * 1000f32.powf(i as f32 / n as f32))
            .collect();
        let curve = prowave_engine::response_db(kind, *params, &freqs, CURVE_RATE);
        let pts: Vec<_> = freqs
            .iter()
            .zip(&curve)
            .map(|(f, db)| pos2(x_of(*f), y_of(db.clamp(-18.0, 18.0))))
            .collect();
        // A soft fill under the curve, then the line itself.
        if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
            let mut shape = pts.clone();
            shape.push(pos2(last.x, y_of(0.0)));
            shape.push(pos2(first.x, y_of(0.0)));
            g.add(Shape::convex_polygon(
                shape,
                accent.gamma_multiply(0.10),
                Stroke::NONE,
            ));
        }
        g.add(Shape::line(pts, Stroke::new(1.8, accent)));
        let (low, mid, high) = if kind == FxKind::ChannelEq {
            (
                params[eq_idx::LOW_SHELF_GAIN],
                params[eq_idx::MID_GAIN],
                params[eq_idx::HIGH_SHELF_GAIN],
            )
        } else {
            (params[0], params[6], params[12])
        };
        let mid_f = if kind == FxKind::ChannelEq {
            params[eq_idx::MID_FREQ]
        } else {
            1_000.0
        };
        for (hz, db) in [(70.0, low), (mid_f, mid), (11_000.0, high)] {
            let c = pos2(x_of(hz), y_of(db.clamp(-18.0, 18.0)));
            g.circle_filled(c, 4.5, accent);
            g.circle_stroke(c, 4.5, Stroke::new(1.2, Color32::from_black_alpha(180)));
        }
        g.text(
            pos2(rect.left() + 6.0, rect.top() + 8.0),
            Align2::LEFT_TOP,
            "20 Hz",
            FontId::monospace(9.0),
            FAINT,
        );
        g.text(
            pos2(rect.right() - 6.0, rect.top() + 8.0),
            Align2::RIGHT_TOP,
            "20 kHz",
            FontId::monospace(9.0),
            FAINT,
        );
        g.text(
            pos2(rect.right() - 6.0, rect.bottom() - 6.0),
            Align2::RIGHT_BOTTOM,
            "±18 dB",
            FontId::monospace(9.0),
            FAINT,
        );
    });
}

struct EqBandMeta {
    name: &'static str,
    short: &'static str,
    color: Color32,
    on_idx: usize,
    freq_idx: usize,
    gain_idx: usize, // slope for HPF/LPF
    q_idx: usize,
    is_cut: bool,
}

const EQ_BANDS_META: [EqBandMeta; 8] = [
    EqBandMeta {
        name: "High Pass Filter",
        short: "HP",
        color: Color32::from_rgb(0xe0, 0x53, 0x38), // Orange
        on_idx: eq_idx::HPF_ON,
        freq_idx: eq_idx::HPF_FREQ,
        gain_idx: eq_idx::HPF_SLOPE,
        q_idx: eq_idx::HPF_Q,
        is_cut: true,
    },
    EqBandMeta {
        name: "Low Shelf",
        short: "Low Shelf",
        color: Color32::from_rgb(0xd9, 0x77, 0x06), // Amber
        on_idx: eq_idx::LOW_SHELF_ON,
        freq_idx: eq_idx::LOW_SHELF_FREQ,
        gain_idx: eq_idx::LOW_SHELF_GAIN,
        q_idx: eq_idx::LOW_SHELF_Q,
        is_cut: false,
    },
    EqBandMeta {
        name: "Low-Mid Bell",
        short: "L-Mid",
        color: Color32::from_rgb(0x84, 0xcc, 0x16), // Lime
        on_idx: eq_idx::LOW_MID_ON,
        freq_idx: eq_idx::LOW_MID_FREQ,
        gain_idx: eq_idx::LOW_MID_GAIN,
        q_idx: eq_idx::LOW_MID_Q,
        is_cut: false,
    },
    EqBandMeta {
        name: "Mid Bell",
        short: "Mid",
        color: Color32::from_rgb(0x22, 0xc5, 0x5e), // Green
        on_idx: eq_idx::MID_ON,
        freq_idx: eq_idx::MID_FREQ,
        gain_idx: eq_idx::MID_GAIN,
        q_idx: eq_idx::MID_Q,
        is_cut: false,
    },
    EqBandMeta {
        name: "High-Mid Bell",
        short: "H-Mid",
        color: crate::theme::ACCENT_CYAN, // Cyan
        on_idx: eq_idx::HIGH_MID_ON,
        freq_idx: eq_idx::HIGH_MID_FREQ,
        gain_idx: eq_idx::HIGH_MID_GAIN,
        q_idx: eq_idx::HIGH_MID_Q,
        is_cut: false,
    },
    EqBandMeta {
        name: "Upper-Mid Bell",
        short: "U-Mid",
        color: Color32::from_rgb(0x3b, 0x82, 0xf6), // Blue
        on_idx: eq_idx::UPPER_MID_ON,
        freq_idx: eq_idx::UPPER_MID_FREQ,
        gain_idx: eq_idx::UPPER_MID_GAIN,
        q_idx: eq_idx::UPPER_MID_Q,
        is_cut: false,
    },
    EqBandMeta {
        name: "High Shelf",
        short: "Hi Shelf",
        color: crate::theme::ACCENT_VIOLET, // Violet
        on_idx: eq_idx::HIGH_SHELF_ON,
        freq_idx: eq_idx::HIGH_SHELF_FREQ,
        gain_idx: eq_idx::HIGH_SHELF_GAIN,
        q_idx: eq_idx::HIGH_SHELF_Q,
        is_cut: false,
    },
    EqBandMeta {
        name: "Low Pass Filter",
        short: "LP",
        color: Color32::from_rgb(0xec, 0x48, 0x99), // Magenta
        on_idx: eq_idx::LPF_ON,
        freq_idx: eq_idx::LPF_FREQ,
        gain_idx: eq_idx::LPF_SLOPE,
        q_idx: eq_idx::LPF_Q,
        is_cut: true,
    },
];

const EQ_SLOPES: [&str; 6] = [
    "6 dB/Oct",
    "12 dB/Oct",
    "18 dB/Oct",
    "24 dB/Oct",
    "36 dB/Oct",
    "48 dB/Oct",
];

const PROCESSING_MODES: [&str; 5] = ["Stereo", "Left Only", "Right Only", "Mid Only", "Side Only"];
// Analyzer mode labels now live in `crate::channel_eq_graph::Analyzer`.

fn format_hz(hz: f32) -> String {
    if hz >= 1000.0 {
        format!("{:.2} kHz", hz / 1000.0)
    } else {
        format!("{:.0} Hz", hz)
    }
}

fn format_gain(db: f32) -> String {
    if db.abs() < 0.05 {
        "0.0 dB".to_string()
    } else {
        format!("{:+.1} dB", db)
    }
}

fn format_q(q: f32) -> String {
    format!("{:.2}", q)
}

fn draw_filter_icon(g: &Painter, r: Rect, band_idx: usize, stroke: Stroke) {
    let c = r.center();
    let left = r.left() + 7.0;
    let right = r.right() - 7.0;
    let top = r.top() + 6.0;
    let bottom = r.bottom() - 6.0;
    let mid_y = c.y;

    match band_idx {
        0 => {
            g.add(Shape::line(
                vec![
                    pos2(left, bottom),
                    pos2(left + (right - left) * 0.35, bottom),
                    pos2(left + (right - left) * 0.65, top + 2.0),
                    pos2(right, top + 2.0),
                ],
                stroke,
            ));
        }
        1 => {
            g.add(Shape::line(
                vec![
                    pos2(left, bottom - 2.0),
                    pos2(c.x - 4.0, bottom - 2.0),
                    pos2(c.x + 4.0, mid_y),
                    pos2(right, mid_y),
                ],
                stroke,
            ));
        }
        2 | 3 | 4 | 5 => {
            g.add(Shape::line(
                vec![
                    pos2(left, mid_y + 4.0),
                    pos2(c.x - 5.0, mid_y + 4.0),
                    pos2(c.x, top + 1.0),
                    pos2(c.x + 5.0, mid_y + 4.0),
                    pos2(right, mid_y + 4.0),
                ],
                stroke,
            ));
        }
        6 => {
            g.add(Shape::line(
                vec![
                    pos2(left, mid_y),
                    pos2(c.x - 4.0, mid_y),
                    pos2(c.x + 4.0, bottom - 2.0),
                    pos2(right, bottom - 2.0),
                ],
                stroke,
            ));
        }
        _ => {
            g.add(Shape::line(
                vec![
                    pos2(left, top + 2.0),
                    pos2(left + (right - left) * 0.35, top + 2.0),
                    pos2(left + (right - left) * 0.65, bottom),
                    pos2(right, bottom),
                ],
                stroke,
            ));
        }
    }
}

/// Matrix parameter scrubber with vertical cursor and hover border highlight.
fn eq_matrix_scrubber(
    ui: &mut Ui,
    r: Rect,
    id: egui::Id,
    val_text: &str,
    is_active: bool,
) -> egui::Response {
    let resp = ui.interact(r, id, Sense::click_and_drag());
    if resp.hovered() || resp.dragged() {
        ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
    }
    let (bg, stroke_col) = if resp.dragged() {
        (crate::theme::active_tokens().well_bg, theme::selection())
    } else if resp.hovered() {
        (
            crate::theme::active_tokens().well_bg,
            Color32::from_rgb(0x58, 0x58, 0x5e),
        )
    } else {
        (
            crate::theme::active_tokens().chrome_bg,
            crate::theme::active_tokens().card_hover,
        )
    };
    let g = ui.painter();
    g.rect_filled(r, CornerRadius::same(3), bg);
    g.rect_stroke(
        r,
        CornerRadius::same(3),
        Stroke::new(1.0, stroke_col),
        StrokeKind::Inside,
    );
    let text_col = if is_active {
        Color32::from_rgb(0xe0, 0xe2, 0xe8)
    } else {
        Color32::from_rgb(0x71, 0x71, 0x7a)
    };
    g.text(
        r.center(),
        Align2::CENTER_CENTER,
        val_text,
        FontId::monospace(10.0),
        text_col,
    );
    resp
}

fn eq_set_param(
    track: Option<&Track>,
    slot: usize,
    insert: &mut Insert,
    edits: &mut Vec<Edit>,
    param: usize,
    val: f32,
    ended: bool,
) {
    let target = AutoTarget::Fx {
        slot: slot as u8,
        param: param as u8,
    };
    if track.is_none_or(|t| automation::editable(t, target)) {
        insert.params[param] = val;
        edits.push(Edit {
            param,
            value: val,
            ended,
        });
    }
}

fn capture_spectrum_id() -> egui::Id {
    egui::Id::unique("capture-channel-eq-spectrum")
}

pub(crate) fn set_capture_spectrum(
    ctx: &egui::Context,
    samples: &[f32],
    rate: u32,
) -> Result<(), String> {
    let n = 8192;
    let mut frames = vec![0.0; n];
    for (i, (out, &[l, r])) in frames
        .iter_mut()
        .zip(samples.as_chunks::<2>().0)
        .enumerate()
    {
        let w = 0.5 - 0.5 * (std::f32::consts::TAU * i as f32 / (n - 1) as f32).cos();
        *out = (l + r) * 0.5 * w;
    }
    let levels = crate::website_shots::spectrum(&mut frames, rate, 160)?
        .into_iter()
        .map(|bin| {
            let db = 20.0 * (bin * 4.0 / n as f32).max(1e-6).log10();
            ((db + 85.0) / 78.0).clamp(0.0, 1.0)
        })
        .collect::<std::sync::Arc<[f32]>>();
    ctx.data_mut(|d| d.insert_temp(capture_spectrum_id(), levels));
    Ok(())
}

fn channel_eq_window(
    ui: &mut Ui,
    insert: &mut Insert,
    track: &Track,
    slot: usize,
    _beat: f64,
    input_level: f32,
    edits: &mut Vec<Edit>,
) {
    render_channel_eq_editor(ui, insert, Some(track), slot, input_level, edits, false);
}

/// Shared 8-band Channel EQ editor used by both the floating Channel EQ window and the
/// compact Macro Controls `EQ` tab.
pub(crate) fn render_channel_eq_editor(
    ui: &mut Ui,
    insert: &mut Insert,
    track: Option<&Track>,
    slot: usize,
    input_level: f32,
    edits: &mut Vec<Edit>,
    compact: bool,
) {
    let sel_id = ui.scope_id().with("selected_eq_band");
    let mut selected_band: usize = ui
        .data_mut(|d| *d.get_temp_mut_or_insert_with(sel_id, || 3))
        .min(7);

    let narrow = ui.available_width() < 636.0;
    let band_btn_size = if compact || narrow {
        vec2(32.0, 22.0)
    } else {
        vec2(38.0, 26.0)
    };
    let ctrl_btn_h = if compact { 22.0 } else { 24.0 };
    let gap_v = if compact { 4.0 } else { 8.0 };
    let matrix_h = if compact { 76.0 } else { 98.0 };
    let scrub_h = if compact { 16.0 } else { 18.0 };
    let row_step = if compact { 18.0 } else { 22.0 };
    let hdr_step = if compact { 15.0 } else { 18.0 };

    // -------------------------------------------------------------
    // Top Filter Icon Strip & Global Toolbar
    // -------------------------------------------------------------
    ui.horizontal_wrapped(|ui| {
        ui.spacing_mut().item_spacing = vec2(4.0, 0.0);

        // 8 Band Filter Buttons
        for (i, meta) in EQ_BANDS_META.iter().enumerate() {
            let is_on = insert.params[meta.on_idx] > 0.5;
            let is_selected = i == selected_band;
            let (rect, resp) = ui.allocate_exact_size(band_btn_size, Sense::click());
            let g = ui.painter();

            let fill = if is_selected {
                crate::theme::active_tokens().well_bg
            } else if resp.hovered() {
                crate::theme::active_tokens().well_bg
            } else {
                crate::theme::active_tokens().panel_fill
            };
            g.rect_filled(rect, CornerRadius::same(4), fill);

            let stroke_border = if is_selected {
                Stroke::new(1.2, Color32::WHITE)
            } else if resp.hovered() {
                Stroke::new(1.0, Color32::from_rgb(0x50, 0x50, 0x55))
            } else {
                Stroke::new(1.0, crate::theme::active_tokens().card_hover)
            };
            g.rect_stroke(
                rect,
                CornerRadius::same(4),
                stroke_border,
                StrokeKind::Inside,
            );

            let icon_stroke = Stroke::new(
                if is_on { 1.6 } else { 1.0 },
                if is_on {
                    meta.color
                } else {
                    Color32::from_rgb(0x55, 0x55, 0x5a)
                },
            );
            draw_filter_icon(g, rect, i, icon_stroke);

            if resp.double_clicked() {
                eq_set_param(
                    track,
                    slot,
                    insert,
                    edits,
                    meta.on_idx,
                    if is_on { 0.0 } else { 1.0 },
                    true,
                );
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            } else if resp.clicked() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            }
            resp.on_hover_text(format!("{} (double-click to toggle)", tr(meta.name)));
        }

        if narrow {
            ui.end_row();
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            // Processing mode selector
            let proc_mode = insert.params[eq_idx::PROCESSING].clamp(0.0, 4.0).round() as usize;
            let proc_label = PROCESSING_MODES[proc_mode.min(4)];
            let proc_resp = ui.add(
                egui::Button::new(RichText::new(proc_label).size(10.0))
                    .fill(crate::theme::active_tokens().well_bg)
                    .stroke(Stroke::new(1.0, crate::theme::active_tokens().border))
                    .min_size(vec2(80.0, ctrl_btn_h)),
            );
            egui::Popup::menu(&proc_resp).show(|ui| {
                for (idx, name) in PROCESSING_MODES.iter().enumerate() {
                    if ui.selectable_label(idx == proc_mode, *name).clicked() {
                        eq_set_param(
                            track,
                            slot,
                            insert,
                            edits,
                            eq_idx::PROCESSING,
                            idx as f32,
                            true,
                        );
                        ui.close();
                    }
                }
            });

            // Analyzer mode selector (Off | Pre | Post) using theme::* tokens
            let ana_mode = insert.params[eq_idx::ANALYZER].clamp(0.0, 2.0).round() as usize;
            let mut analyzer = match ana_mode {
                1 => crate::channel_eq_graph::Analyzer::Pre,
                2 => crate::channel_eq_graph::Analyzer::Post,
                _ => crate::channel_eq_graph::Analyzer::Off,
            };
            if crate::channel_eq_graph::analyzer_toggle(ui, &mut analyzer) {
                let idx = match analyzer {
                    crate::channel_eq_graph::Analyzer::Off => 0.0,
                    crate::channel_eq_graph::Analyzer::Pre => 1.0,
                    crate::channel_eq_graph::Analyzer::Post => 2.0,
                };
                eq_set_param(track, slot, insert, edits, eq_idx::ANALYZER, idx, true);
            }

            // HQ Toggle
            let hq_on = insert.params[eq_idx::HQ] > 0.5;
            if ui
                .add(
                    egui::Button::new(RichText::new("HQ").size(10.0).color(if hq_on {
                        Color32::WHITE
                    } else {
                        DIM
                    }))
                    .fill(if hq_on {
                        theme::selection()
                    } else {
                        crate::theme::active_tokens().well_bg
                    })
                    .stroke(Stroke::new(1.0, crate::theme::active_tokens().border))
                    .min_size(vec2(34.0, ctrl_btn_h)),
                )
                .clicked()
            {
                eq_set_param(
                    track,
                    slot,
                    insert,
                    edits,
                    eq_idx::HQ,
                    if hq_on { 0.0 } else { 1.0 },
                    true,
                );
            }

            // Q-Couple Toggle
            let q_couple_on = insert.params[eq_idx::Q_COUPLE] > 0.5;
            if ui
                .add(
                    egui::Button::new(RichText::new("Q-Couple").size(10.0).color(if q_couple_on {
                        Color32::WHITE
                    } else {
                        DIM
                    }))
                    .fill(if q_couple_on {
                        theme::selection()
                    } else {
                        crate::theme::active_tokens().well_bg
                    })
                    .stroke(Stroke::new(1.0, crate::theme::active_tokens().border))
                    .min_size(vec2(68.0, ctrl_btn_h)),
                )
                .clicked()
            {
                eq_set_param(
                    track,
                    slot,
                    insert,
                    edits,
                    eq_idx::Q_COUPLE,
                    if q_couple_on { 0.0 } else { 1.0 },
                    true,
                );
            }
        });
    });

    if !compact {
        let styles = [tr("Modern"), tr("Vintage"), tr("Passive")];
        let curve = (insert.params[eq_idx::CURVE].round() as usize).min(styles.len() - 1);
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("EQ Curve"));
            egui::ComboBox::from_id_salt("channel_eq_curve")
                .selected_text(styles[curve])
                .show_ui(ui, |ui| {
                    for (i, style) in styles.into_iter().enumerate() {
                        if ui.selectable_label(i == curve, style).clicked() {
                            eq_set_param(track, slot, insert, edits, eq_idx::CURVE, i as f32, true);
                        }
                    }
                });
        });

        let knob = |ui: &mut Ui, insert: &mut Insert, edits: &mut Vec<Edit>, param| {
            let info = &FxKind::ChannelEq.params()[param];
            let target = AutoTarget::Fx {
                slot: slot as u8,
                param: param as u8,
            };
            if let Some((value, ended)) = param_knob(
                ui,
                info,
                insert.params[param],
                track.is_some_and(|t| !automation::editable(t, target)),
                track.is_some_and(|t| !t.auto.lane(target).is_empty()),
                theme::accent(),
                FxKind::ChannelEq,
                None,
            ) {
                eq_set_param(track, slot, insert, edits, param, value, ended);
            }
        };
        if curve == 2 {
            ui.horizontal_wrapped(|ui| {
                for param in [eq_idx::LOW_ATTEN, eq_idx::HIGH_ATTEN] {
                    knob(ui, insert, edits, param);
                }
            });
        }
        egui::CollapsingHeader::new(tr("Dynamic EQ")).show(ui, |ui| {
            let bus = insert.params[eq_idx::SIDECHAIN].round() as u16;
            let label = |n| {
                if n == 0 {
                    tr("Internal").to_owned()
                } else {
                    trf("Bus {}", &[&n])
                }
            };
            ui.horizontal_wrapped(|ui| {
                ui.label(tr("Side Chain"));
                egui::ComboBox::from_id_salt("dynamic_key")
                    .selected_text(label(bus))
                    .height(180.0)
                    .show_ui(ui, |ui| {
                        for n in 0..=prowave_engine::MAX_BUSES as u16 {
                            if ui.selectable_label(n == bus, label(n)).clicked() {
                                eq_set_param(
                                    track,
                                    slot,
                                    insert,
                                    edits,
                                    eq_idx::SIDECHAIN,
                                    f32::from(n),
                                    true,
                                );
                            }
                        }
                    });
            });
            ui.horizontal_wrapped(|ui| {
                // Long names ("Dynamic Low Shelf") are wider than a knob cell; space the row
                // so neighbouring labels never touch.
                ui.spacing_mut().item_spacing.x = 16.0;
                for param in eq_idx::DYNAMIC..=eq_idx::DYNAMIC_THRESHOLD {
                    knob(ui, insert, edits, param);
                }
            });
        });
    }

    ui.add_space(gap_v);

    // -------------------------------------------------------------
    // Center Frequency Graph + Master Gain Fader
    // -------------------------------------------------------------
    let full_w = ui.available_width();
    let fader_w = 42.0;
    let graph_w = (full_w - fader_w - 8.0).max(100.0);
    // The graph takes whatever height the window leaves after the pinned strips and the
    // bottom band cards, shrinking to a readable minimum at compact heights and growing
    // to fill a tall window (including when the Dynamic EQ panel is open).
    let viewport_bottom = ui.clip_rect().bottom();
    let cursor_top = ui.cursor().top();
    let reserved_h = matrix_h + gap_v * 2.0 + 4.0;
    let avail_graph_h = (viewport_bottom - cursor_top - reserved_h).max(0.0);
    let graph_h = if compact {
        avail_graph_h.clamp(72.0, 210.0)
    } else {
        avail_graph_h.clamp(96.0, 1200.0)
    };

    let node_ids = ui.scope_id().with("eq_node");
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 8.0;
        // Log Frequency Plot Rect (with a left gutter for the draggable dB scale)
        let (plot_rect, _) = ui.allocate_exact_size(vec2(graph_w, graph_h), Sense::hover());
        let g = ui.painter().with_clip_rect(plot_rect);
        let axis_w = 34.0;
        let plot = Rect::from_min_max(
            pos2(plot_rect.left() + axis_w, plot_rect.top()),
            plot_rect.max,
        );

        g.rect_filled(plot_rect, CornerRadius::same(6), theme::active_tokens().canvas_bg);
        g.rect_stroke(
            plot_rect,
            CornerRadius::same(6),
            theme::BORDER_STROKE,
            StrokeKind::Inside,
        );
        g.line_segment(
            [plot.left_top(), plot.left_bottom()],
            Stroke::new(1.0, theme::active_tokens().grid_line),
        );

        // The dB scale axis can be dragged to offset the displayed dB range; double-click
        // recentres it on 0 dB.
        let db_id = ui.scope_id().with("eq_db_center");
        let mut db_center: f32 = ui.data_mut(|d| *d.get_temp_mut_or_insert_with(db_id, || 0.0));
        let axis_rect = Rect::from_min_max(plot_rect.min, pos2(plot.left(), plot_rect.bottom()));
        let axis_resp = ui.interact(
            axis_rect,
            ui.scope_id().with("eq_db_axis"),
            Sense::click_and_drag(),
        );
        if axis_resp.hovered() || axis_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if axis_resp.double_clicked() {
            db_center = 0.0;
            ui.data_mut(|d| d.insert_temp(db_id, db_center));
        }
        if axis_resp.dragged() {
            let dy = axis_resp.drag_delta().y;
            db_center = (db_center + dy / (plot.height().max(1.0) * 0.5) * 24.0).clamp(-48.0, 48.0);
            ui.data_mut(|d| d.insert_temp(db_id, db_center));
        }
        let _ = axis_resp.on_hover_text(tr(
            "Drag the dB scale to shift the range; double-click to reset",
        ));

        let db_span_half = 24.0f32;
        let x_of =
            |hz: f32| plot.left() + (hz.clamp(20.0, 20000.0) / 20.0).log10() / 3.0 * plot.width();
        let hz_of =
            |x: f32| 20.0 * 10.0f32.powf(((x - plot.left()) / plot.width()).clamp(0.0, 1.0) * 3.0);
        let y_of = |db: f32| {
            let t = ((db - db_center) / db_span_half).clamp(-1.0, 1.0);
            plot.center().y - t * (plot.height() * 0.5)
        };
        let db_of =
            |y: f32| db_center - ((y - plot.center().y) / (plot.height() * 0.5)) * db_span_half;

        // Vertical Frequency Grid Lines (full 20 Hz - 20 kHz span)
        let grid_freqs = [
            20.0, 50.0, 100.0, 200.0, 500.0, 1000.0, 2000.0, 5000.0, 10000.0, 20000.0,
        ];
        let sparse = plot.width() < 420.0;
        for f in grid_freqs {
            let x = x_of(f);
            g.line_segment(
                [pos2(x, plot.top()), pos2(x, plot.bottom())],
                Stroke::new(1.0, theme::active_tokens().grid_line),
            );
            if sparse && !matches!(f, 20.0 | 100.0 | 1000.0 | 10000.0 | 20000.0) {
                continue;
            }
            let lbl = if f >= 1000.0 {
                format!("{:.0}k", f / 1000.0)
            } else {
                format!("{:.0}", f)
            };
            let (anchor, at) = if f <= 20.0 {
                (Align2::LEFT_BOTTOM, pos2(x + 3.0, plot.bottom() - 6.0))
            } else if f >= 20000.0 {
                (Align2::RIGHT_BOTTOM, pos2(x - 3.0, plot.bottom() - 6.0))
            } else {
                (Align2::CENTER_BOTTOM, pos2(x, plot.bottom() - 6.0))
            };
            g.text(at, anchor, lbl, FontId::monospace(8.5), theme::TEXT_MUTED);
        }

        // Horizontal dB Grid Lines: fewer lines when the plot is compact so labels never crowd.
        let db_step = if plot.height() < 110.0 { 12.0 } else { 6.0 };
        let db_lo = db_center - db_span_half;
        let db_hi = db_center + db_span_half;
        let mut db = (db_lo / db_step).ceil() * db_step;
        while db <= db_hi + 0.001 {
            let y = y_of(db);
            let stroke_grid = if db.abs() < 0.01 {
                theme::BORDER_STROKE
            } else {
                Stroke::new(1.0, theme::active_tokens().grid_line)
            };
            g.line_segment([pos2(plot.left(), y), pos2(plot.right(), y)], stroke_grid);
            if y > plot.top() + 5.0 && y < plot.bottom() - 5.0 {
                let label = if db.abs() < 0.01 {
                    "0 dB".to_string()
                } else {
                    format!("{:+.0}", db)
                };
                g.text(
                    pos2(plot_rect.left() + 4.0, y),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::monospace(8.0),
                    theme::TEXT_MUTED,
                );
            }
            db += db_step;
        }

        // Q-Bandwidth Highlight for Selected Band
        if selected_band < EQ_BANDS_META.len() {
            let meta = &EQ_BANDS_META[selected_band];
            if insert.params[meta.on_idx] > 0.5 {
                let f0 = insert.params[meta.freq_idx];
                let q = insert.params[meta.q_idx].max(0.1);
                let gain = if meta.is_cut {
                    0.0
                } else {
                    insert.params[meta.gain_idx]
                };
                if gain.abs() > 0.1 || meta.is_cut {
                    let bw_ratio = 1.0 + 0.35 / q;
                    let x_lo = x_of(f0 / bw_ratio);
                    let x_hi = x_of(f0 * bw_ratio);
                    let bw_rect =
                        Rect::from_min_max(pos2(x_lo, plot.top()), pos2(x_hi, plot.bottom()));
                    g.rect_filled(bw_rect, 0.0, meta.color.gamma_multiply(0.07));
                }
            }
        }

        let measured = ui.data(|d| d.get_temp::<std::sync::Arc<[f32]>>(capture_spectrum_id()));
        if let Some(measured) = measured.filter(|_| insert.params[eq_idx::ANALYZER] > 0.5) {
            let points: Vec<_> = measured
                .iter()
                .enumerate()
                .map(|(i, &level)| {
                    let t = i as f32 / (measured.len() - 1) as f32;
                    pos2(
                        egui::lerp(plot.x_range(), t),
                        plot.bottom() - plot.height() * level,
                    )
                })
                .collect();
            g.add(egui::Shape::line(
                points,
                Stroke::new(1.1, theme::ACCENT_CYAN.gamma_multiply(0.82)),
            ));
        } else if insert.params[eq_idx::ANALYZER] > 0.5 && input_level > 0.001 {
            let bars = 48;
            for b in 0..bars {
                let frac = b as f32 / bars as f32;
                let hz = 20.0 * 1000.0f32.powf(frac);
                let x = x_of(hz);
                // Spectral tilt simulation based on input level
                let tilt = 1.0 - frac * 0.5;
                let mag =
                    (input_level * tilt * (1.0 + 0.3 * (b as f32 * 1.7).sin())).clamp(0.0, 1.0);
                let h = mag * (plot.height() * 0.7);
                let bar_rect = Rect::from_min_max(
                    pos2(x - 2.0, plot.bottom() - h),
                    pos2(x + 2.0, plot.bottom()),
                );
                g.rect_filled(bar_rect, 1.0, theme::accent().gamma_multiply(0.16));
            }
        }

        // Composite 8-Band Frequency Response Curve
        let n_pts = 200;
        let freqs: Vec<f32> = (0..=n_pts)
            .map(|i| 20.0 * 1000f32.powf(i as f32 / n_pts as f32))
            .collect();
        let curve_dbs = response_db(FxKind::ChannelEq, insert.params, &freqs, CURVE_RATE);
        let pts: Vec<Pos2> = freqs
            .iter()
            .zip(&curve_dbs)
            .map(|(f, db)| pos2(x_of(*f), y_of(*db)))
            .collect();

        // Curve polygon fill
        if let (Some(first), Some(last)) = (pts.first(), pts.last()) {
            let base_y = y_of(0.0).clamp(plot.top(), plot.bottom());
            let mut shape = pts.clone();
            shape.push(pos2(last.x, base_y));
            shape.push(pos2(first.x, base_y));
            let fill_col = if insert.bypass {
                theme::TEXT_MUTED.gamma_multiply(0.07)
            } else {
                theme::accent().gamma_multiply(0.18)
            };
            g.add(Shape::convex_polygon(shape, fill_col, Stroke::NONE));
        }

        // Curve stroke
        let curve_stroke_col = if insert.bypass {
            theme::TEXT_MUTED
        } else {
            theme::accent()
        };
        g.add(Shape::line(pts, Stroke::new(2.0, curve_stroke_col)));

        // Interactive Draggable Node Handles (8 Bands)
        for (i, meta) in EQ_BANDS_META.iter().enumerate() {
            let is_on = insert.params[meta.on_idx] > 0.5;
            let f = insert.params[meta.freq_idx];
            let gain_or_slope = insert.params[meta.gain_idx];
            let gain = if meta.is_cut { 0.0 } else { gain_or_slope };
            let q = insert.params[meta.q_idx];
            let node_center = pos2(x_of(f), y_of(gain));
            let handle_r = Rect::from_center_size(node_center, vec2(18.0, 18.0));

            let id = node_ids.with(i);
            let handle_rect = handle_r.intersect(plot);
            let handle_resp = ui.interact(handle_rect, id, Sense::click_and_drag());

            if handle_resp.hovered() || handle_resp.dragged() {
                ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
            }
            if handle_resp.clicked() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            }
            if handle_resp.double_clicked() {
                if !meta.is_cut {
                    eq_set_param(track, slot, insert, edits, meta.gain_idx, 0.0, true);
                } else {
                    eq_set_param(track, slot, insert, edits, meta.gain_idx, 1.0, true);
                    // 12 dB/Oct default
                }
            }
            let drag_id = id.with("drag");
            if handle_resp.drag_started() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
                if let Some(press) = ui.input(|input| input.pointer.press_origin()) {
                    ui.data_mut(|d| d.insert_temp(drag_id, (press, node_center, gain_or_slope)));
                }
            }
            let ended = handle_resp.drag_stopped();
            if handle_resp.dragged() || ended {
                let drag = ui.data_mut(|d| {
                    let drag = d.get_temp::<(Pos2, Pos2, f32)>(drag_id);
                    if ended {
                        d.remove::<(Pos2, Pos2, f32)>(drag_id);
                    }
                    drag
                });
                if let Some((press, center, initial)) = drag {
                    // Use the full gesture, including the grab offset and the release frame.
                    let (hz, gain) =
                        handle_resp
                            .interact_pointer_pos()
                            .map_or((f, gain_or_slope), |pointer| {
                                let delta = pointer - press;
                                let hz = hz_of(center.x + delta.x);
                                let gain = if meta.is_cut {
                                    (initial - (delta.y / 24.0).round()).clamp(0.0, 5.0)
                                } else {
                                    db_of(center.y + delta.y).clamp(-24.0, 24.0)
                                };
                                (hz, gain)
                            });
                    eq_set_param(track, slot, insert, edits, meta.freq_idx, hz, ended);
                    eq_set_param(track, slot, insert, edits, meta.gain_idx, gain, ended);
                }
            }

            // Scroll wheel adjusts Q
            if handle_resp.hovered() {
                let scroll = ui.input(|inp| inp.smooth_scroll_delta.y);
                if scroll.abs() > 0.1 {
                    let new_q = (q * (1.0 + scroll * 0.005)).clamp(0.1, 10.0);
                    eq_set_param(track, slot, insert, edits, meta.q_idx, new_q, true);
                }
            }

            // Draw Node Handle
            let is_sel = i == selected_band;
            let radius = if handle_resp.hovered() || handle_resp.dragged() || is_sel {
                6.5
            } else {
                5.0
            };
            let fill_color = if is_on { meta.color } else { theme::active_tokens().card_hover };
            g.circle_filled(node_center, radius, fill_color);
            let ring_stroke = if is_sel || handle_resp.dragged() {
                Stroke::new(1.8, theme::TEXT)
            } else if handle_resp.hovered() {
                Stroke::new(1.2, theme::TEXT)
            } else {
                theme::BORDER_STROKE
            };
            g.circle_stroke(node_center, radius, ring_stroke);

            // Floating Tooltip Badge
            if handle_resp.hovered() || handle_resp.dragged() {
                let gain_str = if meta.is_cut {
                    let s_idx = insert.params[meta.gain_idx].clamp(0.0, 5.0).round() as usize;
                    EQ_SLOPES[s_idx.min(5)].to_string()
                } else {
                    format_gain(gain)
                };
                handle_resp.on_hover_ui(|ui| {
                    ui.label(
                        RichText::new(format!("{}: {}", tr(meta.name), format_hz(f)))
                            .size(11.0)
                            .strong(),
                    );
                    ui.label(RichText::new(format!("Gain: {} · Q: {:.2}", gain_str, q)).size(10.5));
                });
            }
        }

        // Master Output Gain Fader (Right Side)
        let (fader_rect, _) = ui.allocate_exact_size(vec2(fader_w, graph_h), Sense::hover());
        let gf = ui.painter().with_clip_rect(fader_rect);
        gf.rect_filled(fader_rect, CornerRadius::same(6), INSET);
        gf.rect_stroke(
            fader_rect,
            CornerRadius::same(6),
            Stroke::new(1.0, LINE),
            StrokeKind::Inside,
        );

        let master_gain = insert.params[eq_idx::MASTER_GAIN];
        let f_top = fader_rect.top() + 18.0;
        let f_bottom = fader_rect.bottom() - 22.0;
        let f_h = (f_bottom - f_top).max(20.0);
        let f_center_x = fader_rect.center().x;

        // Fader track
        gf.rect_filled(
            Rect::from_center_size(pos2(f_center_x, (f_top + f_bottom) * 0.5), vec2(4.0, f_h)),
            2.0,
            crate::theme::active_tokens().well_bg,
        );

        // 0 dB tick
        let mid_y = (f_top + f_bottom) * 0.5;
        gf.line_segment(
            [pos2(f_center_x - 7.0, mid_y), pos2(f_center_x + 7.0, mid_y)],
            Stroke::new(1.0, Color32::from_gray(0x60)),
        );

        let fader_y = mid_y - (master_gain / 24.0) * (f_h * 0.5);
        let cap_rect = Rect::from_center_size(pos2(f_center_x, fader_y), vec2(24.0, 14.0));
        let cap_resp = ui.interact(
            cap_rect.expand(4.0),
            ui.scope_id().with("master_gain_cap"),
            Sense::click_and_drag(),
        );
        if cap_resp.hovered() || cap_resp.dragged() {
            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeVertical);
        }
        if cap_resp.double_clicked() {
            eq_set_param(track, slot, insert, edits, eq_idx::MASTER_GAIN, 0.0, true);
        }
        if cap_resp.dragged() {
            let delta = cap_resp.drag_delta().y;
            let new_gain = (master_gain - delta / (f_h * 0.5) * 24.0).clamp(-24.0, 24.0);
            eq_set_param(
                track,
                slot,
                insert,
                edits,
                eq_idx::MASTER_GAIN,
                new_gain,
                false,
            );
        }
        if cap_resp.drag_stopped() {
            eq_set_param(
                track,
                slot,
                insert,
                edits,
                eq_idx::MASTER_GAIN,
                master_gain,
                true,
            );
        }

        // Draw fader cap
        gf.rect_filled(
            cap_rect,
            CornerRadius::same(3),
            if cap_resp.dragged() {
                theme::selection()
            } else if cap_resp.hovered() {
                Color32::from_rgb(0x48, 0x4a, 0x52)
            } else {
                crate::theme::active_tokens().border
            },
        );
        gf.rect_stroke(
            cap_rect,
            CornerRadius::same(3),
            Stroke::new(1.0, Color32::from_rgb(0x5a, 0x5c, 0x64)),
            StrokeKind::Inside,
        );
        gf.line_segment(
            [
                pos2(cap_rect.left() + 4.0, cap_rect.center().y),
                pos2(cap_rect.right() - 4.0, cap_rect.center().y),
            ],
            Stroke::new(1.2, Color32::WHITE),
        );

        gf.text(
            pos2(f_center_x, fader_rect.top() + 8.0),
            Align2::CENTER_CENTER,
            "Gain",
            FontId::proportional(8.5),
            DIM,
        );
        gf.text(
            pos2(f_center_x, fader_rect.bottom() - 8.0),
            Align2::CENTER_CENTER,
            format_gain(master_gain),
            FontId::monospace(8.0),
            TXT,
        );
    });

    ui.add_space(gap_v);

    // -------------------------------------------------------------
    // Bottom 8-Column Parameter Matrix
    // -------------------------------------------------------------
    let matrix_w = ui.available_width();
    let col_w = ((matrix_w - 4.0) / 8.0).floor().max(56.0);

    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);

        for (i, meta) in EQ_BANDS_META.iter().enumerate() {
            let (col_rect, col_resp) =
                ui.allocate_exact_size(vec2(col_w, matrix_h), Sense::click());

            let is_on = insert.params[meta.on_idx] > 0.5;
            let is_sel = i == selected_band;

            let col_bg = if is_sel {
                crate::theme::active_tokens().well_bg
            } else if col_resp.hovered() {
                crate::theme::active_tokens().panel_fill
            } else {
                crate::theme::active_tokens().chrome_bg
            };
            ui.painter()
                .rect_filled(col_rect, CornerRadius::same(4), col_bg);
            if is_sel {
                ui.painter().rect_filled(
                    Rect::from_min_size(col_rect.min, vec2(col_rect.width(), 2.0)),
                    0.0,
                    meta.color,
                );
            }
            ui.painter().rect_stroke(
                col_rect,
                CornerRadius::same(4),
                Stroke::new(1.0, crate::theme::active_tokens().card_hover),
                StrokeKind::Inside,
            );

            if col_resp.clicked() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            }

            let pad = 4.0;
            let row_w = col_rect.width() - pad * 2.0;
            let x0 = col_rect.left() + pad;
            let mut y = col_rect.top() + if compact { 4.0 } else { 6.0 };

            // Column Header: Power Toggle + Short Name
            let p_center = pos2(x0 + 6.0, y + 6.0);
            let p_resp = ui.interact(
                Rect::from_center_size(p_center, vec2(12.0, 12.0)),
                ui.scope_id().with(("pwr", i)),
                Sense::click(),
            );
            if p_resp.clicked() {
                eq_set_param(
                    track,
                    slot,
                    insert,
                    edits,
                    meta.on_idx,
                    if is_on { 0.0 } else { 1.0 },
                    true,
                );
            }
            ui.painter().circle_filled(
                p_center,
                4.0,
                if is_on {
                    meta.color
                } else {
                    crate::theme::active_tokens().border
                },
            );

            ui.painter().text(
                pos2(x0 + 15.0, y + 6.0),
                Align2::LEFT_CENTER,
                meta.short,
                FontId::proportional(10.0),
                if is_on { TXT } else { FAINT },
            );
            y += hdr_step;

            // Row 1: Frequency Scrubber
            let freq_r = Rect::from_min_size(pos2(x0, y), vec2(row_w, scrub_h));
            let f = insert.params[meta.freq_idx];
            let f_resp = eq_matrix_scrubber(
                ui,
                freq_r,
                ui.scope_id().with(("scrub_f", i)),
                &format_hz(f),
                is_on,
            );
            if f_resp.clicked() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            }
            if f_resp.double_clicked() {
                let def = insert.kind.defaults()[meta.freq_idx];
                eq_set_param(track, slot, insert, edits, meta.freq_idx, def, true);
            }
            if f_resp.dragged() {
                let delta = f_resp.drag_delta().y;
                let new_f = (f * (1.0 - delta * 0.015)).clamp(20.0, 20000.0);
                eq_set_param(track, slot, insert, edits, meta.freq_idx, new_f, false);
            }
            if f_resp.drag_stopped() {
                eq_set_param(track, slot, insert, edits, meta.freq_idx, f, true);
            }
            y += row_step;

            // Row 2: Gain / Slope Scrubber
            let gain_r = Rect::from_min_size(pos2(x0, y), vec2(row_w, scrub_h));
            let gain_val = insert.params[meta.gain_idx];
            let gain_text = if meta.is_cut {
                let s_idx = gain_val.clamp(0.0, 5.0).round() as usize;
                EQ_SLOPES[s_idx.min(5)].to_string()
            } else {
                format_gain(gain_val)
            };
            let g_resp = eq_matrix_scrubber(
                ui,
                gain_r,
                ui.scope_id().with(("scrub_g", i)),
                &gain_text,
                is_on,
            );
            if g_resp.clicked() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            }
            if g_resp.double_clicked() {
                let def = insert.kind.defaults()[meta.gain_idx];
                eq_set_param(track, slot, insert, edits, meta.gain_idx, def, true);
            }
            if g_resp.dragged() {
                let delta = g_resp.drag_delta().y;
                if !meta.is_cut {
                    let new_g = (gain_val - delta * 0.3).clamp(-24.0, 24.0);
                    eq_set_param(track, slot, insert, edits, meta.gain_idx, new_g, false);
                } else {
                    let s_delta = (delta / 12.0).round() as i32;
                    if s_delta != 0 {
                        let new_s = (gain_val - s_delta as f32).clamp(0.0, 5.0);
                        eq_set_param(track, slot, insert, edits, meta.gain_idx, new_s, false);
                    }
                }
            }
            if g_resp.drag_stopped() {
                eq_set_param(track, slot, insert, edits, meta.gain_idx, gain_val, true);
            }
            y += row_step;

            // Row 3: Q Scrubber
            let q_r = Rect::from_min_size(pos2(x0, y), vec2(row_w, scrub_h));
            let q_val = insert.params[meta.q_idx];
            let q_resp = eq_matrix_scrubber(
                ui,
                q_r,
                ui.scope_id().with(("scrub_q", i)),
                &format_q(q_val),
                is_on,
            );
            if q_resp.clicked() {
                selected_band = i;
                ui.data_mut(|d| d.insert_temp(sel_id, i));
            }
            if q_resp.double_clicked() {
                let def = insert.kind.defaults()[meta.q_idx];
                eq_set_param(track, slot, insert, edits, meta.q_idx, def, true);
            }
            if q_resp.dragged() {
                let delta = q_resp.drag_delta().y;
                let new_q = (q_val * (1.0 - delta * 0.015)).clamp(0.1, 10.0);
                eq_set_param(track, slot, insert, edits, meta.q_idx, new_q, false);
            }
            if q_resp.drag_stopped() {
                eq_set_param(track, slot, insert, edits, meta.q_idx, q_val, true);
            }
        }
    });
}

/// Compressor: circuit model selector + Meter (VU gain-reduction needle) / Graph toggle,
/// matching `docs/logic-pro-mac-effects-user-guide.pdf` (p. 90).
fn compressor_panel(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    reduction: f32,
    accent: Color32,
) {
    let circuit_id = ui.make_persistent_id("comp_circuit");
    let graph_id = ui.make_persistent_id("comp_graph_mode");
    let mut circuit = ui
        .ctx()
        .data_mut(|d| d.get_temp::<usize>(circuit_id).unwrap_or(0));
    let mut show_graph = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(graph_id).unwrap_or(false));

    let circuits = [
        "Platinum Digital",
        "Studio VCA",
        "Studio FET",
        "Classic VCA",
        "Vintage Opto",
    ];
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
        for (idx, name) in circuits.iter().enumerate() {
            let active = circuit == idx;
            let (r, resp) = ui.allocate_exact_size(vec2(84.0, 20.0), Sense::click());
            let fill = if active {
                theme::selection()
            } else {
                crate::theme::active_tokens().well_bg
            };
            ui.painter().rect_filled(r, CornerRadius::same(4), fill);
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(4),
                Stroke::new(1.0, crate::theme::active_tokens().border),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                *name,
                FontId::proportional(9.0),
                if active { Color32::WHITE } else { DIM },
            );
            if resp.clicked() {
                circuit = idx;
                ui.ctx().data_mut(|d| d.insert_temp(circuit_id, circuit));
            }
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (is_graph, label) in [(true, tr("Graph")), (false, tr("Meter"))] {
                let active = show_graph == is_graph;
                let (r, resp) = ui.allocate_exact_size(vec2(48.0, 20.0), Sense::click());
                let fill = if active {
                    theme::selection()
                } else {
                    crate::theme::active_tokens().well_bg
                };
                ui.painter().rect_filled(r, CornerRadius::same(4), fill);
                ui.painter().text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    label,
                    FontId::proportional(9.5),
                    if active { Color32::WHITE } else { DIM },
                );
                if resp.clicked() {
                    show_graph = is_graph;
                    ui.ctx().data_mut(|d| d.insert_temp(graph_id, show_graph));
                }
            }
        });
    });
    ui.add_space(6.0);

    if show_graph {
        transfer_curve(ui, FxKind::Compressor, params, reduction, accent);
    } else {
        inset(ui, 132.0, |g, rect| {
            let pivot = pos2(rect.center().x, rect.bottom() + 26.0);
            let radius = 112.0;
            let start_ang = -132.0f32.to_radians();
            let end_ang = -48.0f32.to_radians();
            let ticks = [
                (0.0, "-50"),
                (0.25, "-30"),
                (0.5, "-20"),
                (0.7, "-10"),
                (0.85, "-5"),
                (1.0, "0"),
            ];
            let arc_pts: Vec<Pos2> = (0..=48)
                .map(|i| {
                    let t = i as f32 / 48.0;
                    let a = start_ang + (end_ang - start_ang) * t;
                    pos2(pivot.x + radius * a.cos(), pivot.y + radius * a.sin())
                })
                .collect();
            g.add(Shape::line(
                arc_pts,
                Stroke::new(1.5, Color32::from_gray(0x4a)),
            ));
            for &(t, label) in &ticks {
                let a = start_ang + (end_ang - start_ang) * t;
                let p0 = pos2(
                    pivot.x + (radius - 6.0) * a.cos(),
                    pivot.y + (radius - 6.0) * a.sin(),
                );
                let p1 = pos2(
                    pivot.x + (radius + 2.0) * a.cos(),
                    pivot.y + (radius + 2.0) * a.sin(),
                );
                g.line_segment([p0, p1], Stroke::new(1.0, DIM));
                let tp = pos2(
                    pivot.x + (radius + 14.0) * a.cos(),
                    pivot.y + (radius + 14.0) * a.sin(),
                );
                g.text(
                    tp,
                    Align2::CENTER_CENTER,
                    label,
                    FontId::monospace(8.5),
                    DIM,
                );
            }
            let gr = reduction.clamp(0.0, 24.0);
            let needle_t = 1.0 - (gr / 24.0);
            let na = start_ang + (end_ang - start_ang) * needle_t;
            let tip = pos2(
                pivot.x + (radius - 4.0) * na.cos(),
                pivot.y + (radius - 4.0) * na.sin(),
            );
            g.line_segment(
                [pos2(pivot.x, rect.bottom() - 2.0), tip],
                Stroke::new(2.0, crate::theme::ALLOY_CYAN),
            );
            g.text(
                pos2(rect.left() + 12.0, rect.bottom() - 6.0),
                Align2::LEFT_BOTTOM,
                trf("Gain Reduction: {} dB", &[&format!("{gr:.1}")]),
                FontId::monospace(8.5),
                accent,
            );
            g.text(
                pos2(rect.right() - 12.0, rect.bottom() - 6.0),
                Align2::RIGHT_BOTTOM,
                circuits[circuit],
                FontId::proportional(9.0),
                DIM,
            );
        });
    }
}

/// Compressor, gate and limiter: the static transfer curve plus live gain reduction.
fn transfer_curve(
    ui: &mut Ui,
    kind: FxKind,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    reduction: f32,
    accent: Color32,
) {
    inset(ui, 150.0, |g, rect| {
        let plot = Rect::from_min_max(
            pos2(rect.left() + 10.0, rect.top() + 12.0),
            pos2(rect.right() - 58.0, rect.bottom() - 12.0),
        );
        graph_grid(
            g,
            plot,
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            Color32::from_gray(0x25),
        );
        // The unity diagonal, faint.
        g.line_segment(
            [plot.left_bottom(), plot.right_top()],
            Stroke::new(1.0, Color32::from_gray(0x38)),
        );
        // A gate's threshold can sit at -80 dB, so it gets the wider scale.
        let span = if kind == FxKind::Gate { 80.0 } else { 60.0 };
        let db_x = |x: f32| plot.left() + ((x.clamp(-span, 0.0) + span) / span) * plot.width();
        let db_y = |y: f32| plot.bottom() - ((y.clamp(-span, 0.0) + span) / span) * plot.height();
        let curve: Vec<Pos2> = (0..=120)
            .map(|i| {
                let x = -span + span * i as f32 / 120.0;
                let y = match kind {
                    FxKind::Compressor => {
                        let threshold = params[0];
                        let ratio = params[1].max(1.0);
                        let makeup = params[4];
                        let y = if x <= threshold {
                            x
                        } else {
                            threshold + (x - threshold) / ratio
                        };
                        y + makeup
                    }
                    FxKind::FetComp => prowave_engine::hornet::static_out_db(x, params),
                    FxKind::Gate => {
                        let threshold = params[0];
                        let range = params[1];
                        if x >= threshold {
                            x
                        } else {
                            x + range
                        }
                    }
                    _ => (x + params[0]).min(params[1]),
                };
                pos2(db_x(x), db_y(y))
            })
            .collect();
        g.add(Shape::line(curve, Stroke::new(2.0, accent)));
        // The threshold (dynamics) or ceiling (limiter) that shapes the curve.
        match kind {
            FxKind::Compressor | FxKind::Gate | FxKind::FetComp => {
                // Hornet's threshold is fixed; Input moves the sound towards it.
                let threshold = if kind == FxKind::FetComp {
                    prowave_engine::hornet::THRESHOLD_DB
                        - params[prowave_engine::hornet::idx::INPUT]
                } else {
                    params[0]
                }
                .clamp(-span, 0.0);
                let x = db_x(threshold);
                g.line_segment(
                    [pos2(x, plot.top()), pos2(x, plot.bottom())],
                    Stroke::new(1.0, accent.gamma_multiply(0.35)),
                );
                g.text(
                    pos2(x + 3.0, plot.top() + 2.0),
                    Align2::LEFT_TOP,
                    format!("{threshold:.0} dB"),
                    FontId::monospace(8.0),
                    accent,
                );
            }
            _ => {
                let ceiling = params[1].clamp(-span, 0.0);
                let y = db_y(ceiling);
                g.line_segment(
                    [pos2(plot.left(), y), pos2(plot.right(), y)],
                    Stroke::new(1.0, accent.gamma_multiply(0.35)),
                );
                g.text(
                    pos2(plot.right() - 2.0, y - 2.0),
                    Align2::RIGHT_BOTTOM,
                    format!("{ceiling:.1} dB"),
                    FontId::monospace(8.0),
                    accent,
                );
            }
        }
        // The live gain-reduction meter on the right.
        let meter = Rect::from_min_max(
            pos2(rect.right() - 34.0, plot.top()),
            pos2(rect.right() - 18.0, plot.bottom()),
        );
        g.rect_filled(meter, CornerRadius::same(2), Color32::from_gray(0x0c));
        let amount = reduction.clamp(0.0, 24.0) / 24.0;
        let fill = Rect::from_min_max(
            pos2(meter.left(), meter.top()),
            pos2(meter.right(), meter.top() + meter.height() * amount),
        );
        g.rect_filled(fill, CornerRadius::same(2), accent);
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            trf(
                "Gain Reduction: {} dB",
                &[&format!("{:.1}", reduction.clamp(0.0, 24.0))],
            ),
            FontId::monospace(8.5),
            accent,
        );
        g.text(
            pos2(plot.left(), plot.top() - 10.0),
            Align2::LEFT_BOTTOM,
            "IN",
            FontId::monospace(8.5),
            FAINT,
        );
        g.text(
            pos2(plot.right(), plot.top() - 10.0),
            Align2::RIGHT_BOTTOM,
            "OUT",
            FontId::monospace(8.5),
            FAINT,
        );
    });
}

/// Crossover frequencies and band settings.
fn multicomp(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    reduction: f32,
    accent: Color32,
) {
    inset(ui, 150.0, |g, rect| {
        use prowave_engine::multicomp_idx as idx;
        let plot = rect.shrink2(vec2(12.0, 18.0));
        let low_mid = params[3].clamp(20.0, 20_000.0);
        let mid_high = params[7].clamp(low_mid, 20_000.0);
        let four = params[idx::FOUR_BANDS] >= 0.5;
        let high_top = params[idx::UPPER_CROSSOVER].clamp(mid_high, 20_000.0);
        let x = |hz: f32| plot.left() + (hz / 20.0).log10() / 3.0 * plot.width();
        let bands = [
            (plot.left(), x(low_mid), "1", params[0], params[1]),
            (x(low_mid), x(mid_high), "2", params[4], params[5]),
            (
                x(mid_high),
                if four { x(high_top) } else { plot.right() },
                "3",
                params[8],
                params[9],
            ),
            (
                x(high_top),
                plot.right(),
                "4",
                params[idx::TOP_THRESHOLD],
                params[idx::TOP_RATIO],
            ),
        ];
        for (a, b, name, threshold, ratio) in bands.into_iter().take(if four { 4 } else { 3 }) {
            let band = Rect::from_x_y_ranges(a..=b, plot.top()..=plot.bottom());
            g.rect_filled(
                band.shrink(2.0),
                CornerRadius::same(4),
                accent.gamma_multiply(0.08),
            );
            g.rect_stroke(
                band.shrink(2.0),
                CornerRadius::same(4),
                Stroke::new(1.0, accent.gamma_multiply(0.35)),
                StrokeKind::Inside,
            );
            g.text(
                band.center() - vec2(0.0, 12.0),
                Align2::CENTER_CENTER,
                name,
                FontId::monospace(10.0),
                accent,
            );
            g.text(
                band.center() + vec2(0.0, 6.0),
                Align2::CENTER_CENTER,
                format!("{:.0} dB  {:.1}:1", threshold, ratio),
                FontId::monospace(8.5),
                DIM,
            );
        }
        for crossover in [low_mid, mid_high, high_top]
            .into_iter()
            .take(if four { 3 } else { 2 })
        {
            let cx = x(crossover);
            g.line_segment(
                [pos2(cx, plot.top()), pos2(cx, plot.bottom())],
                theme::BORDER_STROKE,
            );
            g.text(
                pos2(cx, plot.top() - 4.0),
                Align2::CENTER_BOTTOM,
                format!("{crossover:.0} Hz"),
                FontId::monospace(8.0),
                FAINT,
            );
        }
        let meter = Rect::from_min_max(
            pos2(rect.right() - 16.0, plot.top()),
            pos2(rect.right() - 6.0, plot.bottom()),
        );
        g.rect_filled(meter, CornerRadius::same(2), theme::active_tokens().canvas_bg);
        let amount = reduction.clamp(0.0, 24.0) / 24.0;
        g.rect_filled(
            Rect::from_min_max(
                pos2(meter.left(), meter.top()),
                pos2(meter.right(), meter.top() + meter.height() * amount),
            ),
            CornerRadius::same(2),
            accent,
        );
    });
}

/// Noise Gate: Open/Close LEDs + threshold transfer curve (from `noise_gate-106.png`).
fn gate_panel(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    reduction: f32,
    accent: Color32,
) {
    ui.horizontal(|ui| {
        let open = reduction < 1.0;
        for (lbl, lit, col) in [
            ("OPEN", open, Color32::from_rgb(0x4a, 0xd8, 0x70)),
            ("CLOSE", !open, Color32::from_rgb(0xe8, 0x90, 0x38)),
        ] {
            let (lr, _) = ui.allocate_exact_size(vec2(14.0, 14.0), Sense::hover());
            ui.painter().circle_filled(
                lr.center(),
                4.0,
                if lit { col } else { Color32::from_gray(0x2e) },
            );
            ui.label(
                RichText::new(lbl)
                    .size(9.0)
                    .color(if lit { col } else { DIM }),
            );
            ui.add_space(6.0);
        }
    });
    ui.add_space(4.0);
    transfer_curve(ui, FxKind::Gate, params, reduction, accent);
}

/// Lemon Limiter: Input / Reduction / Output vertical meters + brickwall ceiling curve (from `limiter-088.png`).
fn lemon_limiter_panel(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    reduction: f32,
    accent: Color32,
) {
    inset(ui, 150.0, |g, rect| {
        let plot = Rect::from_min_max(
            pos2(rect.left() + 86.0, rect.top() + 14.0),
            pos2(rect.right() - 14.0, rect.bottom() - 20.0),
        );
        // Left triple meters: IN, GR, OUT
        let gr = reduction.clamp(0.0, 24.0);
        let in_lvl = ((params[0] + 24.0) / 48.0).clamp(0.15, 0.95);
        let out_lvl = ((params[1] + 24.0) / 24.0).clamp(0.1, 1.0);
        for (idx, (lbl, frac, col)) in [
            ("IN", in_lvl, Color32::from_rgb(0x4a, 0xd8, 0x70)),
            (
                "GR",
                (gr / 24.0).clamp(0.0, 1.0),
                Color32::from_rgb(0xe8, 0x90, 0x38),
            ),
            ("OUT", out_lvl, crate::theme::ALLOY_CYAN),
        ]
        .iter()
        .enumerate()
        {
            let x = rect.left() + 14.0 + idx as f32 * 22.0;
            let bar = Rect::from_min_max(pos2(x, plot.top()), pos2(x + 12.0, plot.bottom()));
            g.rect_filled(bar, CornerRadius::same(2), Color32::from_gray(0x0c));
            let fill = if idx == 1 {
                Rect::from_min_max(bar.min, pos2(bar.right(), bar.top() + bar.height() * *frac))
            } else {
                Rect::from_min_max(
                    pos2(bar.left(), bar.bottom() - bar.height() * *frac),
                    bar.max,
                )
            };
            g.rect_filled(fill, CornerRadius::same(2), *col);
            g.text(
                pos2(bar.center().x, bar.bottom() + 4.0),
                Align2::CENTER_TOP,
                *lbl,
                FontId::monospace(8.0),
                DIM,
            );
        }

        graph_grid(
            g,
            plot,
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            Color32::from_gray(0x25),
        );
        let span = 48.0;
        let db_x = |x: f32| plot.left() + ((x.clamp(-span, 0.0) + span) / span) * plot.width();
        let db_y = |y: f32| plot.bottom() - ((y.clamp(-span, 0.0) + span) / span) * plot.height();
        let gain = params[0];
        let ceil = params[1];
        let thr = params[2];
        let ratio = params[3].max(1.0);
        let pts: Vec<Pos2> = (0..=100)
            .map(|i| {
                let x = -span + span * i as f32 / 100.0;
                let comp = if x <= thr { x } else { thr + (x - thr) / ratio };
                let y = (comp + gain).min(ceil);
                pos2(db_x(x), db_y(y))
            })
            .collect();
        g.add(Shape::line(pts, Stroke::new(2.0, accent)));
        let cy = db_y(ceil);
        g.line_segment(
            [pos2(plot.left(), cy), pos2(plot.right(), cy)],
            Stroke::new(1.0, crate::theme::ALLOY_CYAN.gamma_multiply(0.5)),
        );
        g.text(
            pos2(plot.right() - 4.0, rect.bottom() - 5.0),
            Align2::RIGHT_BOTTOM,
            format!(
                "Gain {:+.1} dB · Ceiling {:.1} dB · GR {:.1} dB",
                gain, ceil, gr
            ),
            FontId::monospace(8.5),
            accent,
        );
    });
}

/// The first echo and its feedback repeats on a millisecond axis.
fn tape_delay_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], accent: Color32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 136.0), Sense::hover());
    let g = ui.painter_at(rect);
    g.rect(
        rect,
        8,
        theme::active_tokens().canvas_bg,
        theme::BORDER_STROKE,
        StrokeKind::Inside,
    );
    let plot = rect.shrink2(vec2(20.0, 18.0));
    let time = params[0].max(1.0);
    let feedback = params[1].clamp(0.0, 1.0);
    let mix = params[4].clamp(0.0, 1.0);
    let span = 1500.0_f32.max(2.0 * time);
    let baseline = plot.bottom() - 14.0;
    g.hline(plot.x_range(), baseline, Stroke::new(1.0, theme::active_tokens().border));
    let mut last_label = None;
    for n in 0..=64 {
        let ms = time * n as f32;
        if ms > span {
            break;
        }
        let strength = if n == 0 {
            1.0 - mix
        } else {
            mix * feedback.powi(n - 1)
        };
        if n > 0 && strength < 0.01 {
            break;
        }
        let x = plot.left() + ms / span * plot.width();
        let tip = pos2(x, baseline - (baseline - plot.top()) * strength.max(0.04));
        let color = if n == 0 { theme::TEXT_MUTED } else { accent };
        g.line_segment([pos2(x, baseline), tip], Stroke::new(1.5, color));
        g.circle_filled(tip, 2.5, color);
        if last_label.is_none_or(|last| x - last >= 55.0) {
            let label_x = x.clamp(plot.left() + 6.0, plot.right() - 6.0);
            g.text(
                pos2(label_x, baseline + 7.0),
                Align2::CENTER_TOP,
                format!("{ms:.0} ms"),
                FontId::monospace(9.5),
                theme::TEXT_MUTED,
            );
            last_label = Some(x);
        }
    }
}

/// Auto-Pan: dual L/R stereo modulation LFO scope (from `tremolo-260.png`).
fn autopan_panel(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    beat: f64,
    accent: Color32,
) {
    inset(ui, 124.0, |g, rect| {
        let rate = params[0].max(0.1);
        let width = params[1].clamp(0.0, 1.0);
        let wave = params[2].round().clamp(0.0, 4.0) as usize;
        let out_db = params[3];
        let phase = ((beat * f64::from(rate)) as f32).fract() * std::f32::consts::TAU;
        let l_rect = Rect::from_min_max(
            pos2(rect.left() + 26.0, rect.top() + 10.0),
            pos2(rect.right() - 12.0, rect.center().y - 4.0),
        );
        let r_rect = Rect::from_min_max(
            pos2(rect.left() + 26.0, rect.center().y + 2.0),
            pos2(rect.right() - 12.0, rect.bottom() - 22.0),
        );
        let eval_wave = |a: f32| -> f32 {
            let t = (a / std::f32::consts::TAU).rem_euclid(1.0);
            match wave {
                0 => a.sin(),
                1 => 1.0 - 4.0 * (t - 0.5).abs(),
                2 => {
                    if t < 0.5 {
                        1.0
                    } else {
                        -1.0
                    }
                }
                3 => 2.0 * t - 1.0,
                _ => {
                    if (t * 4.0) as i32 % 2 == 0 {
                        0.8
                    } else {
                        -0.8
                    }
                }
            }
        };
        for (ch_rect, lbl, offset, col) in [
            (l_rect, "L", 0.0f32, Color32::from_rgb(0x4a, 0xd8, 0x70)),
            (r_rect, "R", std::f32::consts::PI, accent),
        ] {
            g.rect_filled(ch_rect, CornerRadius::same(3), Color32::from_gray(0x0c));
            g.text(
                pos2(ch_rect.left() - 8.0, ch_rect.center().y),
                Align2::RIGHT_CENTER,
                lbl,
                FontId::monospace(9.0),
                col,
            );
            let pts: Vec<Pos2> = (0..=80)
                .map(|i| {
                    let frac = i as f32 / 80.0;
                    let yv = eval_wave(phase + offset + frac * std::f32::consts::TAU * 2.0) * width;
                    pos2(
                        ch_rect.left() + frac * ch_rect.width(),
                        ch_rect.center().y - yv * (ch_rect.height() * 0.4),
                    )
                })
                .collect();
            g.add(Shape::line(pts, Stroke::new(1.8, col)));
        }
        let wname = ["Sine", "Triangle", "Square", "Saw", "S&H"][wave];
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            format!(
                "{:.2} Hz · {} · Width {:.0}% · Out {:+.1} dB",
                rate,
                wname,
                width * 100.0,
                out_db
            ),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Frequency Shifter / Ring Modulator: the faceplate of the reference's six sections, in the
/// same places: the mode buttons and the oscillator at the top left, the Frequency dial in the
/// middle, the delay and the output at the right, and the envelope follower and the LFO along
/// the bottom.
fn freq_shifter_face(ui: &mut Ui, face: &mut RigFace<'_>) {
    use prowave_engine::freq_shifter_idx as fs;
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(132.0, 336.0), Layout::top_down(Align::LEFT), |ui| {
            mode_buttons(ui, face);
            ui.add_space(4.0);
            rig_card().show(ui, |ui| {
                section_label(ui, tr("Oscillator"));
                ui.horizontal(|ui| {
                    face_slider(
                        ui,
                        face,
                        fs::ENV_TO_FREQ,
                        tr("Env Follow"),
                        170.0,
                        true,
                        &|v| format!("{v:.3}"),
                    );
                    face_slider(ui, face, fs::LFO_TO_FREQ, tr("LFO"), 170.0, true, &|v| {
                        format!("{v:.3}")
                    });
                });
            });
        });
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(vec2(208.0, 336.0), Layout::top_down(Align::Center), |ui| {
            frequency_dial(ui, face);
        });
        ui.add_space(8.0);
        ui.allocate_ui_with_layout(vec2(188.0, 336.0), Layout::top_down(Align::LEFT), |ui| {
            rig_card().show(ui, |ui| {
                section_label(ui, tr("Delay"));
                ui.horizontal(|ui| {
                    freq_knob(ui, face, fs::DELAY_TIME, tr("Time"), 36.0);
                    ui.vertical(|ui| {
                        ui.add_space(20.0);
                        sync_button(ui, face, fs::DELAY_SYNC);
                    });
                    freq_knob(ui, face, fs::DELAY_LEVEL, tr("Level"), 36.0);
                });
                ui.horizontal(|ui| {
                    face_slider(
                        ui,
                        face,
                        fs::DELAY_LOW_CUT,
                        tr("Low Cut"),
                        42.0,
                        false,
                        &|v| format!("{v:.0} Hz"),
                    );
                    face_slider(
                        ui,
                        face,
                        fs::DELAY_HIGH_CUT,
                        tr("High Cut"),
                        42.0,
                        false,
                        &|v| {
                            if v >= 1000.0 {
                                format!("{:.1} kHz", v / 1000.0)
                            } else {
                                format!("{v:.0} Hz")
                            }
                        },
                    );
                });
            });
            ui.add_space(4.0);
            rig_card().show(ui, |ui| {
                section_label(ui, tr("Output"));
                ui.horizontal(|ui| {
                    freq_knob(ui, face, fs::DRY_WET, tr("Dry/Wet"), 36.0);
                    ui.vertical(|ui| {
                        face_slider(ui, face, fs::FEEDBACK, tr("Feedback"), 40.0, false, &|v| {
                            format!("{:.0} %", v)
                        });
                    });
                });
                ui.horizontal(|ui| {
                    face_slider(
                        ui,
                        face,
                        fs::STEREO_WIDTH,
                        tr("Stereo Width"),
                        40.0,
                        false,
                        &|v| format!("{v:.2}"),
                    );
                    face_slider(
                        ui,
                        face,
                        fs::ENV_TO_MIX,
                        tr("Env Follow"),
                        40.0,
                        true,
                        &|v| format!("{v:.2}"),
                    );
                    face_slider(ui, face, fs::LFO_TO_MIX, tr("LFO"), 40.0, true, &|v| {
                        format!("{v:.2}")
                    });
                });
            });
        });
    });
    ui.add_space(6.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(vec2(204.0, 136.0), Layout::top_down(Align::LEFT), |ui| {
            rig_card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    section_label(ui, tr("Envelope Follower"));
                    face_power(ui, face, fs::ENV_POWER);
                });
                ui.horizontal(|ui| {
                    let on = face.value(fs::ENV_POWER) >= 0.5;
                    ui.add_enabled_ui(on, |ui| {
                        face_slider(ui, face, fs::ENV_SENS, tr("Sens"), 66.0, false, &|v| {
                            format!("{v:+.1} dB")
                        });
                        face_slider(ui, face, fs::ENV_ATTACK, tr("Attack"), 66.0, false, &|v| {
                            format!("{v:.2} ms")
                        });
                        face_slider(ui, face, fs::ENV_DECAY, tr("Decay"), 66.0, false, &|v| {
                            format!("{v:.2} ms")
                        });
                    });
                });
            });
        });
        ui.add_space(6.0);
        ui.allocate_ui_with_layout(vec2(340.0, 136.0), Layout::top_down(Align::LEFT), |ui| {
            rig_card().show(ui, |ui| {
                ui.horizontal(|ui| {
                    section_label(ui, tr("LFO"));
                    face_power(ui, face, fs::LFO_POWER);
                });
                ui.horizontal_top(|ui| {
                    let on = face.value(fs::LFO_POWER) >= 0.5;
                    ui.add_enabled_ui(on, |ui| {
                        face_slider(
                            ui,
                            face,
                            fs::LFO_SYMMETRY,
                            tr("Symmetry"),
                            52.0,
                            true,
                            &|v| format!("{v:.2}"),
                        );
                        lfo_display(ui, face);
                        face_slider(ui, face, fs::LFO_SMOOTH, tr("Smooth"), 52.0, false, &|v| {
                            format!("{v:.2}")
                        });
                        freq_knob(ui, face, fs::LFO_RATE, tr("Rate"), 38.0);
                        ui.vertical(|ui| {
                            ui.add_space(6.0);
                            sync_button(ui, face, fs::LFO_SYNC);
                        });
                    });
                });
            });
        });
    });
}

/// A section title in the faceplate's small caps.
fn section_label(ui: &mut Ui, text: &str) {
    ui.label(
        RichText::new(text.to_ascii_uppercase())
            .size(10.0)
            .color(DIM),
    );
}

/// The four mode buttons: Freq Shift (Single / Dual) and Ring Mod (OSC / Side Chain). The
/// side-chain bus is chosen under the Ring Mod row while Side Chain is the mode.
fn mode_buttons(ui: &mut Ui, face: &mut RigFace<'_>) {
    use prowave_engine::freq_shifter::{
        MODE_DUAL, MODE_OSC_RING, MODE_SIDECHAIN_RING, MODE_SINGLE,
    };
    let current = face.value(0).round().clamp(0.0, 3.0) as usize;
    ui.horizontal_top(|ui| {
        ui.spacing_mut().item_spacing = vec2(2.0, 1.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(tr("Freq Shift")).size(9.0).color(FAINT));
            ui.horizontal(|ui| {
                mode_button(ui, face, MODE_SINGLE, tr("Single"), current);
                mode_button(ui, face, MODE_DUAL, tr("Dual"), current);
            });
            ui.add_space(2.0);
            ui.label(RichText::new(tr("Ring Mod")).size(9.0).color(FAINT));
            ui.horizontal(|ui| {
                mode_button(ui, face, MODE_OSC_RING, tr("OSC"), current);
                mode_button(ui, face, MODE_SIDECHAIN_RING, tr("Side Chain"), current);
            });
            if current == MODE_SIDECHAIN_RING {
                let bus = face.value(prowave_engine::freq_shifter_idx::SIDE_CHAIN);
                let bus = bus.round().clamp(0.0, 256.0) as u16;
                let label = |n: u16| {
                    if n == 0 {
                        tr("Internal").to_owned()
                    } else {
                        trf("Bus {}", &[&n])
                    }
                };
                ui.add_space(2.0);
                ui.add_enabled_ui(
                    face.editable(prowave_engine::freq_shifter_idx::SIDE_CHAIN),
                    |ui| {
                        egui::ComboBox::from_id_salt("fs_side_chain")
                            .width(130.0)
                            .selected_text(label(bus))
                            .height(180.0)
                            .show_ui(ui, |ui| {
                                for n in 0..=prowave_engine::MAX_BUSES as u16 {
                                    if ui.selectable_label(n == bus, label(n)).clicked() {
                                        face.edit(
                                            prowave_engine::freq_shifter_idx::SIDE_CHAIN,
                                            f32::from(n),
                                            true,
                                        );
                                    }
                                }
                            });
                    },
                );
            }
        });
    });
}

fn mode_button(ui: &mut Ui, face: &mut RigFace<'_>, mode: usize, label: &str, current: usize) {
    let active = current == mode;
    let width = 30.0 + label.len() as f32 * 4.6;
    let (rect, resp) = ui.allocate_exact_size(vec2(width, 21.0), Sense::click());
    let g = ui.painter();
    let fill = if active {
        FILTER_TEAL.gamma_multiply(0.55)
    } else {
        theme::active_tokens().well_bg
    };
    g.rect_filled(rect, CornerRadius::same(3), fill);
    g.rect_stroke(
        rect,
        CornerRadius::same(3),
        theme::BORDER_STROKE,
        StrokeKind::Inside,
    );
    g.text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.5),
        if active { TXT } else { DIM },
    );
    if resp.clicked() && !active && face.editable(0) {
        face.edit(0, mode as f32, true);
    }
}

/// A small power switch for the envelope follower or the LFO.
fn face_power(ui: &mut Ui, face: &mut RigFace<'_>, param: usize) {
    let on = face.value(param) >= 0.5;
    let (rect, resp) = ui.allocate_exact_size(vec2(20.0, 18.0), Sense::click());
    let g = ui.painter();
    g.rect_filled(
        rect,
        CornerRadius::same(3),
        if on { FILTER_TEAL } else { theme::active_tokens().well_bg },
    );
    g.rect_stroke(
        rect,
        CornerRadius::same(3),
        theme::BORDER_STROKE,
        StrokeKind::Inside,
    );
    let c = rect.center();
    g.circle_stroke(
        c + vec2(0.0, 1.0),
        4.0,
        Stroke::new(1.3, if on { TXT } else { DIM }),
    );
    g.line_segment(
        [c - vec2(0.0, 4.5), c - vec2(0.0, 0.5)],
        Stroke::new(1.3, if on { TXT } else { DIM }),
    );
    if resp.clicked() && face.editable(param) {
        face.edit(param, if on { 0.0 } else { 1.0 }, true);
    }
    resp.on_hover_text(tr("Power"));
}

/// A square Sync toggle.
fn sync_button(ui: &mut Ui, face: &mut RigFace<'_>, param: usize) {
    let on = face.value(param) >= 0.5;
    let (rect, resp) = ui.allocate_exact_size(vec2(12.0, 12.0), Sense::click());
    let g = ui.painter();
    g.rect_filled(
        rect,
        CornerRadius::same(2),
        if on { FILTER_TEAL } else { theme::active_tokens().well_bg },
    );
    g.rect_stroke(
        rect,
        CornerRadius::same(2),
        theme::BORDER_STROKE,
        StrokeKind::Inside,
    );
    if resp.clicked() && face.editable(param) {
        face.edit(param, if on { 0.0 } else { 1.0 }, true);
    }
    resp.on_hover_text(tr("Sync"));
}

/// One vertical faceplate slider: label above, track, and the value below.
fn face_slider(
    ui: &mut Ui,
    face: &mut RigFace<'_>,
    param: usize,
    label: &str,
    height: f32,
    bipolar: bool,
    text: &dyn Fn(f32) -> String,
) {
    let info = &face.insert.kind.params()[param];
    let value = face.value(param);
    let editable = face.editable(param);
    let (rect, _) = ui.allocate_exact_size(vec2(50.0, height + 30.0), Sense::hover());
    let g = ui.painter_at(rect);
    let proxy = ui.scope_id().with(("fs_slider", param));
    g.text(
        pos2(rect.center().x, rect.top() + 7.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(8.5),
        if editable { DIM } else { FAINT },
    );
    let track = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 14.0 + height * 0.5),
        vec2(4.0, height),
    );
    g.rect_filled(track, 2.0, INSET);
    let norm = info.to_norm(value);
    let y = track.bottom() - norm * track.height();
    let active = Rect::from_min_max(pos2(track.left(), y), track.max);
    g.rect_filled(
        active,
        2.0,
        FILTER_TEAL.gamma_multiply(if editable { 0.7 } else { 0.3 }),
    );
    let thumb = Rect::from_center_size(pos2(track.center().x, y), vec2(14.0, 6.0));
    g.rect_filled(thumb, 1.5, if editable { theme::TEXT } else { DIM });
    g.rect_stroke(thumb, 1.5, theme::BORDER_STROKE, StrokeKind::Inside);
    if bipolar {
        let zero = track.bottom() - info.to_norm(0.0) * track.height();
        g.line_segment(
            [
                pos2(track.left() - 3.0, zero),
                pos2(track.right() + 3.0, zero),
            ],
            Stroke::new(1.0, FAINT),
        );
    }
    g.text(
        pos2(rect.center().x, rect.bottom() - 7.0),
        Align2::CENTER_CENTER,
        text(value),
        FontId::monospace(8.0),
        if editable { TXT } else { FAINT },
    );
    if !editable {
        return;
    }
    let resp = ui.interact(
        track.expand2(vec2(12.0, 6.0)),
        proxy,
        Sense::click_and_drag(),
    );
    if resp.dragged() {
        if let Some(p) = resp.interact_pointer_pos() {
            let n = ((track.bottom() - p.y) / track.height()).clamp(0.0, 1.0);
            face.edit(param, info.from_norm(n), !resp.drag_stopped());
        }
    }
    if resp.drag_stopped() {
        face.edit(param, value, true);
    }
    crate::quick_help::hover(ui.ctx(), &resp, "");
}

/// A compact faceplate knob with its label and value.
fn freq_knob(ui: &mut Ui, face: &mut RigFace<'_>, param: usize, label: &str, diameter: f32) {
    let info = &face.insert.kind.params()[param];
    let cell = Rect::from_min_size(ui.cursor().min, vec2(diameter + 22.0, diameter + 40.0));
    ui.allocate_rect(cell, Sense::hover());
    let g = ui.painter_at(cell);
    let cfg = crate::daw_knob::DawKnobConfig {
        id: ui.scope_id().with(("fs_knob", param)),
        label,
        help_id: "",
        style: crate::daw_knob::DawKnobStyle::Continuous,
        min: info.min,
        max: info.max,
        default: info.default,
        log: info.log && info.min > 0.0,
        bipolar: info.min < 0.0 && info.max > 0.0,
        accent: true,
        unit: info.unit,
        diameter,
    };
    let value = face.value(param);
    let res = crate::daw_knob::draw_with_finish(
        ui,
        &g,
        cell,
        cfg,
        value,
        None,
        crate::daw_knob::DawKnobFinish::StudioMatte,
    );
    if !face.editable(param) {
        return;
    }
    if res.changed {
        face.edit(param, res.value, !res.response.dragged());
    }
}

/// The large Frequency dial with its tick ring, its hertz readout and the Lin/Exp switch.
fn frequency_dial(ui: &mut Ui, face: &mut RigFace<'_>) {
    use prowave_engine::freq_shifter_idx as fs;
    let (rect, _) = ui.allocate_exact_size(vec2(212.0, 232.0), Sense::hover());
    let g = ui.painter_at(rect);
    let centre = pos2(rect.center().x, rect.top() + 112.0);
    let ring = 88.0;
    for i in 0..=36 {
        let frac = i as f32 / 36.0f32;
        let a = (-225.0 + frac * 270.0).to_radians();
        let d = vec2(a.cos(), a.sin());
        let long = i % 6 == 0;
        g.line_segment(
            [
                centre + d * (ring - if long { 8.0 } else { 4.0 }),
                centre + d * ring,
            ],
            Stroke::new(1.0, if long { DIM } else { FAINT }),
        );
    }
    for (frac, label) in [
        (0.0, "-5k"),
        (0.125, "-1k"),
        (0.25, "-100"),
        (0.5, "0"),
        (0.75, "100"),
        (0.875, "1k"),
        (1.0, "5k"),
    ] {
        let a = (-225.0f32 + frac * 270.0).to_radians();
        let p = centre + vec2(a.cos(), a.sin()) * (ring + 13.0);
        g.text(p, Align2::CENTER_CENTER, label, FontId::monospace(8.0), DIM);
    }
    let norm = face.insert.kind.params()[fs::FREQUENCY].to_norm(face.value(fs::FREQUENCY));
    let a = (-225.0 + norm * 270.0).to_radians();
    let d = vec2(a.cos(), a.sin());
    g.line_segment(
        [centre + d * 56.0, centre + d * (ring - 9.0)],
        Stroke::new(2.5, FILTER_TEAL),
    );
    let info = face.insert.kind.params()[fs::FREQUENCY];
    let cell = Rect::from_center_size(centre + vec2(0.0, 6.0), vec2(140.0, 96.0));
    let cfg = crate::daw_knob::DawKnobConfig {
        id: ui.scope_id().with(("fs_frequency",)),
        label: "",
        help_id: "",
        style: crate::daw_knob::DawKnobStyle::Continuous,
        min: info.min,
        max: info.max,
        default: info.default,
        log: false,
        bipolar: true,
        accent: true,
        unit: "",
        diameter: 56.0,
    };
    let value = face.value(fs::FREQUENCY);
    let res = crate::daw_knob::draw_with_readout(ui, &g, cell, cfg, value, |v| {
        if v.abs() >= 1000.0 {
            format!("{:+.2} kHz", v / 1000.0)
        } else {
            format!("{:+.1} Hz", v)
        }
    });
    if face.editable(fs::FREQUENCY) && res.changed {
        face.edit(fs::FREQUENCY, res.value, !res.response.dragged());
    }
    g.text(
        pos2(centre.x, rect.top() + 8.0),
        Align2::CENTER_TOP,
        tr("Frequency"),
        FontId::proportional(10.0),
        DIM,
    );
    // Lin / Exp.
    let seg = 60.0;
    let y = rect.bottom() - 26.0;
    for (i, name) in [tr("Lin"), tr("Exp")].into_iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(rect.center().x - seg + i as f32 * seg, y),
            vec2(seg, 21.0),
        );
        let active = (face.value(fs::EXP) >= 0.5) == (i == 1);
        let resp = ui.interact(r, ui.scope_id().with(("fs_exp", i)), Sense::click());
        ui.painter().rect_filled(
            r,
            CornerRadius::same(3),
            if active {
                FILTER_TEAL.gamma_multiply(0.55)
            } else {
                theme::active_tokens().well_bg
            },
        );
        ui.painter().rect_stroke(
            r,
            CornerRadius::same(3),
            theme::BORDER_STROKE,
            StrokeKind::Inside,
        );
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            name,
            FontId::proportional(9.5),
            if active { TXT } else { DIM },
        );
        if resp.clicked() && !active && face.editable(fs::EXP) {
            face.edit(fs::EXP, i as f32, true);
        }
    }
}

/// The LFO waveform as Symmetry and Smooth shape it.
fn lfo_display(ui: &mut Ui, face: &mut RigFace<'_>) {
    use prowave_engine::freq_shifter_idx as fs;
    let (rect, _) = ui.allocate_exact_size(vec2(116.0, 66.0), Sense::hover());
    let g = ui.painter_at(rect);
    g.rect_filled(rect, 3.0, theme::active_tokens().canvas_bg);
    g.rect_stroke(rect, 3.0, theme::BORDER_STROKE, StrokeKind::Inside);
    let symmetry = face.value(fs::LFO_SYMMETRY);
    let smooth = face.value(fs::LFO_SMOOTH);
    let pts: Vec<Pos2> = (0..=72)
        .map(|i| {
            let p = i as f32 / 72.0;
            let p = (p * 2.0).fract();
            let rise = (1.0 + symmetry) * 0.5;
            let t = if p < rise {
                p / rise.max(1.0e-6)
            } else {
                1.0 - (p - rise) / (1.0 - rise).max(1.0e-6)
            };
            let tri = 2.0 * t.clamp(0.0, 1.0) - 1.0;
            let sine = (std::f32::consts::TAU * p).sin();
            let v = tri + (sine - tri) * smooth;
            pos2(
                rect.left() + rect.width() * i as f32 / 72.0,
                rect.center().y - v * rect.height() * 0.38,
            )
        })
        .collect();
    g.line_segment(
        [
            pos2(rect.left(), rect.center().y),
            pos2(rect.right(), rect.center().y),
        ],
        Stroke::new(1.0, theme::active_tokens().grid_line),
    );
    g.add(Shape::line(pts, Stroke::new(1.6, theme::ACCENT_CYAN)));
}

/// Lemon Soft Clipper: soft-clipping knee transfer curve + clipped sine scope.
fn lemon_clip_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], accent: Color32) {
    inset(ui, 130.0, |g, rect| {
        let thr = (params[0] / 127.0).clamp(0.05, 1.0);
        let post = (params[1] / 128.0).clamp(0.0, 1.25);
        let plot = Rect::from_min_max(
            pos2(rect.left() + 16.0, rect.top() + 12.0),
            pos2(rect.center().x - 10.0, rect.bottom() - 22.0),
        );
        let scope = Rect::from_min_max(
            pos2(rect.center().x + 10.0, rect.top() + 12.0),
            pos2(rect.right() - 16.0, rect.bottom() - 22.0),
        );
        graph_grid(
            g,
            plot,
            &[0.0, 0.5, 1.0],
            &[0.0, 0.5, 1.0],
            Color32::from_gray(0x25),
        );
        let pts: Vec<Pos2> = (0..=80)
            .map(|i| {
                let x = -1.0 + 2.0 * i as f32 / 80.0;
                let y = ((x / thr).tanh() * thr * post).clamp(-1.0, 1.0);
                pos2(
                    plot.center().x + x * plot.width() * 0.48,
                    plot.center().y - y * plot.height() * 0.48,
                )
            })
            .collect();
        g.add(Shape::line(pts, Stroke::new(2.0, accent)));
        let samples: Vec<f32> = (0..64)
            .map(|i| {
                let ph = i as f32 / 63.0 * std::f32::consts::TAU * 2.0;
                ((ph.sin() / thr).tanh() * thr * post).clamp(-1.0, 1.0)
            })
            .collect();
        crate::widgets::daw_phosphor_scope(g, scope, &samples);
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            format!(
                "Threshold {:.0}% · Post Gain {:.0}%",
                thr * 100.0,
                post * 100.0
            ),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Lemon Transient: transient attack/sustain envelope shaper display.
fn lemon_transient_panel(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    accent: Color32,
) {
    inset(ui, 128.0, |g, rect| {
        let plot = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.top() + 12.0),
            pos2(rect.right() - 14.0, rect.bottom() - 22.0),
        );
        g.rect_filled(plot, CornerRadius::same(4), Color32::from_gray(0x0c));
        let att = params[0] / 160.0;
        let rel = params[2] / 160.0;
        let dry_pts: Vec<Pos2> = (0..=90)
            .map(|i| {
                let t = i as f32 / 90.0;
                let env = (-t * 6.0).exp();
                pos2(
                    plot.left() + t * plot.width(),
                    plot.bottom() - 4.0 - env * (plot.height() * 0.6),
                )
            })
            .collect();
        g.add(Shape::line(
            dry_pts,
            Stroke::new(1.2, Color32::from_gray(0x4a)),
        ));
        let shaped_pts: Vec<Pos2> = (0..=90)
            .map(|i| {
                let t = i as f32 / 90.0;
                let attack_boost = (0.5 + att) * (-t * 18.0).exp();
                let sustain_boost = (0.5 + rel) * (-t * 3.5).exp() * 0.5;
                let env = (attack_boost + sustain_boost).clamp(0.0, 1.0);
                pos2(
                    plot.left() + t * plot.width(),
                    plot.bottom() - 4.0 - env * (plot.height() * 0.85),
                )
            })
            .collect();
        g.add(Shape::line(shaped_pts, Stroke::new(2.0, accent)));
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            format!(
                "Attack {:.0} · Drive {:.0} · Release {:.0}",
                params[0], params[1], params[2]
            ),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Lemon Reverb: predelay gap + exponential room decay & damping envelope.
fn lemon_reverb_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], accent: Color32) {
    inset(ui, 128.0, |g, rect| {
        let decay = params[0].clamp(0.1, 10.0);
        let damp = params[1];
        let width = params[2];
        let predelay = params[3].clamp(0.0, 200.0);
        let mix = params[4];
        let plot = Rect::from_min_max(
            pos2(rect.left() + 14.0, rect.top() + 12.0),
            pos2(rect.right() - 14.0, rect.bottom() - 22.0),
        );
        g.rect_filled(plot, CornerRadius::same(4), Color32::from_gray(0x0c));
        let pre_frac = (predelay / 200.0) * 0.25;
        let pre_x = plot.left() + pre_frac * plot.width();
        g.line_segment(
            [
                pos2(plot.left() + 2.0, plot.top() + 6.0),
                pos2(plot.left() + 2.0, plot.bottom() - 4.0),
            ],
            Stroke::new(2.0, Color32::WHITE),
        );
        let pts: Vec<Pos2> = (0..=80)
            .map(|i| {
                let t = i as f32 / 80.0;
                let env = (-t * (4.5 / (decay * 0.4 + 0.4))).exp();
                pos2(
                    pre_x + t * (plot.right() - pre_x),
                    plot.bottom() - 4.0 - env * (plot.height() * 0.8),
                )
            })
            .collect();
        g.add(Shape::line(pts, Stroke::new(2.0, accent)));
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            format!(
                "Decay {:.1} s · Damp {:.0} Hz · Width {:.0}% · Mix {:.0}%",
                decay,
                damp,
                width * 100.0,
                mix * 100.0
            ),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// The delay line: taps at multiples of the delay, with feedback fading them out.
fn delay_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], accent: Color32) {
    inset(ui, 150.0, |g, rect| {
        let time = params[0].max(1.0);
        let feedback = params[1].clamp(0.0, 0.95);
        let ping = params[3] >= 0.5;
        let mix = params[4].clamp(0.0, 1.0);
        let mid = rect.center().y;
        g.line_segment(
            [
                pos2(rect.left() + 16.0, mid),
                pos2(rect.right() - 16.0, mid),
            ],
            Stroke::new(1.0, Color32::from_gray(0x3a)),
        );
        g.text(
            pos2(rect.left() + 16.0, mid - 10.0),
            Align2::LEFT_BOTTOM,
            "dry",
            FontId::monospace(8.5),
            DIM,
        );
        let span = rect.width() - 52.0;
        let last = 4.0f32;
        for n in 1..=4 {
            let frac = (time * n as f32 / 1000.0 / (time * last / 1000.0)).min(1.0);
            let x = rect.left() + 26.0 + span * frac;
            let level = feedback.powi(n - 1) * mix.max(0.1);
            let y = if ping && n % 2 == 0 {
                mid - 26.0
            } else {
                mid + 12.0
            };
            let alpha = (40.0 + 180.0 * level).min(220.0) as u8;
            g.circle_filled(pos2(x, y), 5.5, accent.gamma_multiply(alpha as f32 / 255.0));
            g.line_segment(
                [pos2(x, mid), pos2(x, y)],
                Stroke::new(1.0, accent.gamma_multiply(0.25)),
            );
            g.text(
                pos2(x, y + 9.0),
                Align2::CENTER_TOP,
                format!("{:.0}", time * n as f32),
                FontId::monospace(8.0),
                DIM,
            );
        }
        g.text(
            pos2(rect.right() - 16.0, mid - 10.0),
            Align2::RIGHT_BOTTOM,
            format!("{:.0} ms · fb {:.0}%", time, feedback * 100.0),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Chorus: compact phosphor dual-phase LFO scope.
fn chorus_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], _accent: Color32) {
    inset(ui, 118.0, |g, rect| {
        let rate = params[0].max(0.01);
        let depth = params[1].clamp(0.0, 8.0) / 8.0;
        let scope_rect = Rect::from_min_max(
            pos2(rect.left() + 10.0, rect.top() + 8.0),
            pos2(rect.right() - 10.0, rect.bottom() - 22.0),
        );
        let samples: Vec<f32> = (0..96)
            .map(|i| {
                let t = i as f32 / 95.0;
                let a = t * rate * std::f32::consts::TAU;
                ((a.sin() * 0.7 + (a + std::f32::consts::FRAC_PI_2).sin() * 0.3) * depth)
                    .clamp(-1.0, 1.0)
            })
            .collect();
        crate::widgets::daw_phosphor_scope(g, scope_rect, &samples);
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            format!("{:.2} Hz · depth {:.1} ms", rate, params[1]),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Phaser: compact phosphor LFO notch sweep scope; `beat` drives the animation.
fn phaser_panel(
    ui: &mut Ui,
    params: &[f32; prowave_engine::MAX_FX_PARAMS],
    beat: f64,
    _accent: Color32,
) {
    inset(ui, 118.0, |g, rect| {
        let rate = params[0].max(0.01);
        let depth = params[1].clamp(0.0, 1.0);
        let phase = ((beat * f64::from(rate)) as f32).fract() * std::f32::consts::TAU;
        let scope_rect = Rect::from_min_max(
            pos2(rect.left() + 10.0, rect.top() + 8.0),
            pos2(rect.right() - 10.0, rect.bottom() - 22.0),
        );
        let samples: Vec<f32> = (0..96)
            .map(|i| {
                let t = i as f32 / 95.0;
                let hz = 20.0 * 1000f32.powf(t);
                let mut gain = 0.0f32;
                for notch in 0..4 {
                    let center = 180.0 * 2.4f32.powi(notch) * (1.0 + 0.35 * depth * phase.sin());
                    let d = (hz / center.max(1.0)).ln().abs();
                    gain -= 0.85 * depth * (-(d * d) / 0.08).exp();
                }
                (0.4 + gain).clamp(-1.0, 1.0)
            })
            .collect();
        crate::widgets::daw_phosphor_scope(g, scope_rect, &samples);
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 6.0),
            Align2::LEFT_BOTTOM,
            format!("{:.2} Hz · feedback {:.0}%", rate, params[2] * 100.0),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Overdrive: the waveshaper's transfer curve, from the drive and tone.
fn drive_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], accent: Color32) {
    inset(ui, 150.0, |g, rect| {
        let plot = rect.shrink2(vec2(24.0, 14.0));
        graph_grid(
            g,
            plot,
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            Color32::from_gray(0x25),
        );
        g.line_segment(
            [plot.left_bottom(), plot.right_top()],
            Stroke::new(1.0, Color32::from_gray(0x38)),
        );
        let drive = 10f32.powf(params[0].clamp(0.0, 40.0) / 20.0);
        let norm = drive.tanh().max(1e-3);
        let pts: Vec<Pos2> = (0..=140)
            .map(|i| {
                let x = -1.0 + 2.0 * i as f32 / 140.0;
                let y = (x * drive).tanh() / norm;
                pos2(
                    plot.center().x + x * plot.width() / 2.0,
                    plot.center().y - y * plot.height() / 2.0,
                )
            })
            .collect();
        g.add(Shape::line(pts, Stroke::new(2.0, accent)));
        let scope_rect = Rect::from_min_max(
            pos2(rect.right() - 124.0, rect.top() + 10.0),
            pos2(rect.right() - 10.0, rect.top() + 58.0),
        );
        let scope_samples: Vec<f32> = (0..48)
            .map(|i| {
                let ph = i as f32 / 47.0 * std::f32::consts::TAU * 2.0;
                ((ph.sin() * drive).tanh() / norm).clamp(-1.0, 1.0)
            })
            .collect();
        crate::widgets::daw_phosphor_scope(g, scope_rect, &scope_samples);
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            format!("drive {:.0} dB · tone {:.0} Hz", params[0], params[1]),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

/// Pitch Correction window: matches `docs/logic-pro-mac-effects-user-guide.pdf` (p. 300).
/// Top row: Root Note / Scale/Chord / Show Pitch | Edit Scale / Bypass Notes / Bypass All +
/// procedural 1-octave piano keyboard | Correction live readout + vertical cent meter.
/// Bottom row: Settings (Neural Pitch Detection, Pitch Range, Response, Tolerance) | Tuning
/// (Global Tuning, Reference, Detune, Mix).
fn pitch_correction_window(
    ui: &mut Ui,
    insert: &mut Insert,
    track: &Track,
    slot: usize,
    beat: f64,
    accent: Color32,
    edits: &mut Vec<Edit>,
) {
    let params = insert.kind.clamp_params(insert.params);
    let keys = [
        "Project", "C", "C#", "D", "Eb", "E", "F", "F#", "G", "Ab", "A", "Bb", "B",
    ];
    let scales = [
        "Project",
        "Major",
        "Minor",
        "Harmonic Minor",
        "Major Pentatonic",
        "Minor Pentatonic",
        "Blues",
        "Chromatic",
        "Custom",
    ];
    let mut cur_key = (params[0].round() as usize).min(keys.len() - 1);
    let mut cur_scale = (params[1].round() as usize).min(scales.len() - 1);
    let mut notes_mask = (params[5].round() as u16) & 0x0fff;
    let mut bypass_mask = (params[7].round() as u16) & 0x0fff;
    let bypass_all = params[8] >= 0.5;
    let neural_pitch = params[9] >= 0.5;
    let mut pitch_range = (params[10].round() as usize).min(1);
    let global_tuning = params[11] >= 0.5;
    let show_output = params[12] >= 0.5;

    let mode_id = ui.make_persistent_id(("pc_kbd_mode", slot));
    let mut bypass_mode = ui
        .ctx()
        .data_mut(|d| d.get_temp::<bool>(mode_id).unwrap_or(false));

    let seg_btn =
        |ui: &mut Ui, label: &str, active: bool, active_fill: Color32, width: f32| -> bool {
            let (r, resp) = ui.allocate_exact_size(vec2(width, 22.0), Sense::click());
            let fill = if active {
                active_fill
            } else {
                crate::theme::active_tokens().well_bg
            };
            ui.painter().rect_filled(r, CornerRadius::same(4), fill);
            ui.painter().rect_stroke(
                r,
                CornerRadius::same(4),
                Stroke::new(1.0, crate::theme::active_tokens().border),
                egui::StrokeKind::Inside,
            );
            ui.painter().text(
                r.center(),
                Align2::CENTER_CENTER,
                label,
                FontId::proportional(10.0),
                if active { Color32::WHITE } else { DIM },
            );
            resp.clicked()
        };

    let push_edit = |edits: &mut Vec<Edit>, param: usize, value: f32, ended: bool| {
        edits.push(Edit {
            param,
            value,
            ended,
        });
    };

    // --- Top section: Left controls | Center Piano | Right Correction Meter ---
    ui.horizontal_top(|ui| {
        // Left Column: Root Note, Scale/Chord, Show Pitch
        ui.allocate_ui_with_layout(
            vec2(132.0, 148.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.label(RichText::new(tr("Root Note")).size(10.0).color(DIM));
                egui::ComboBox::from_id_salt(("pc_key", slot))
                    .width(124.0)
                    .selected_text(keys[cur_key])
                    .show_ui(ui, |ui| {
                        for (ki, kname) in keys.iter().enumerate() {
                            if ui.selectable_value(&mut cur_key, ki, *kname).changed() {
                                push_edit(edits, 0, ki as f32, true);
                            }
                        }
                    });
                ui.add_space(6.0);
                ui.label(RichText::new(tr("Scale/Chord")).size(10.0).color(DIM));
                egui::ComboBox::from_id_salt(("pc_scale", slot))
                    .width(124.0)
                    .selected_text(scales[cur_scale])
                    .show_ui(ui, |ui| {
                        for (si, sname) in scales.iter().enumerate() {
                            if ui.selectable_value(&mut cur_scale, si, *sname).changed() {
                                push_edit(edits, 1, si as f32, true);
                            }
                        }
                    });
                ui.add_space(16.0);
                ui.label(RichText::new(tr("Show Pitch")).size(10.0).color(DIM));
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(2.0, 0.0);
                    let active_blue = theme::selection();
                    if seg_btn(ui, &tr("Input"), !show_output, active_blue, 58.0) {
                        push_edit(edits, 12, 0.0, true);
                    }
                    if seg_btn(ui, &tr("Output"), show_output, active_blue, 62.0) {
                        push_edit(edits, 12, 1.0, true);
                    }
                });
            },
        );

        ui.add_space(8.0);

        // Center Column: Mode switches + Procedural 1-octave Piano Keyboard
        ui.allocate_ui_with_layout(
            vec2(316.0, 148.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing = vec2(3.0, 0.0);
                    let active_blue = theme::selection();
                    let orange = Color32::from_rgb(0xd9, 0x7b, 0x24);
                    if seg_btn(ui, &tr("Edit Scale"), !bypass_mode, active_blue, 78.0) {
                        bypass_mode = false;
                        ui.ctx().data_mut(|d| d.insert_temp(mode_id, false));
                    }
                    if seg_btn(ui, &tr("Bypass Notes"), bypass_mode, orange, 88.0) {
                        bypass_mode = true;
                        ui.ctx().data_mut(|d| d.insert_temp(mode_id, true));
                    }
                    ui.add_space(64.0);
                    if seg_btn(ui, &tr("Bypass All"), bypass_all, orange, 78.0) {
                        push_edit(edits, 8, if bypass_all { 0.0 } else { 1.0 }, true);
                    }
                });
                ui.add_space(8.0);

                let (kbd_rect, kbd_resp) =
                    ui.allocate_exact_size(vec2(312.0, 114.0), Sense::click());
                let g = ui.painter();
                g.rect_filled(
                    kbd_rect,
                    CornerRadius::same(6),
                    crate::theme::active_tokens().canvas_bg,
                );
                g.rect_stroke(
                    kbd_rect,
                    CornerRadius::same(6),
                    Stroke::new(1.0, crate::theme::active_tokens().border),
                    egui::StrokeKind::Inside,
                );

                // White keys: C(0), D(2), E(4), F(5), G(7), A(9), B(11)
                let white_pcs = [0u16, 2, 4, 5, 7, 9, 11];
                let white_names = ["C", "D", "E", "F", "G", "A", "B"];
                let inner = kbd_rect.shrink(4.0);
                let wk_w = inner.width() / 7.0;
                let mut white_rects = [Rect::NOTHING; 7];
                for i in 0..7 {
                    let r = Rect::from_min_max(
                        pos2(inner.left() + i as f32 * wk_w + 1.0, inner.top()),
                        pos2(inner.left() + (i + 1) as f32 * wk_w - 1.0, inner.bottom()),
                    );
                    white_rects[i] = r;
                    let pc = white_pcs[i];
                    let bit = 1u16 << pc;
                    let in_scale = (notes_mask & bit) != 0;
                    let bypassed = (bypass_mask & bit) != 0;
                    let fill = if bypassed {
                        Color32::from_rgb(0xc8, 0x72, 0x20)
                    } else if in_scale {
                        Color32::from_rgb(0x2a, 0x76, 0xb8)
                    } else {
                        crate::theme::active_tokens().well_bg
                    };
                    g.rect_filled(r, CornerRadius::same(3), fill);
                    if in_scale && !bypassed {
                        g.rect_stroke(
                            r,
                            CornerRadius::same(3),
                            Stroke::new(
                                1.0,
                                crate::theme::ALLOY_CYAN.gamma_multiply(0.5),
                            ),
                            egui::StrokeKind::Inside,
                        );
                    }
                    g.text(
                        pos2(r.center().x, r.bottom() - 8.0),
                        Align2::CENTER_BOTTOM,
                        white_names[i],
                        FontId::proportional(10.0),
                        if in_scale || bypassed {
                            Color32::WHITE
                        } else {
                            FAINT
                        },
                    );
                }

                // Black keys: C#(1), D#(3), F#(6), G#(8), A#(10)
                let black_defs: [(u16, f32, &str); 5] = [
                    (1, 1.0, "C#"),
                    (3, 2.0, "D#"),
                    (6, 4.0, "F#"),
                    (8, 5.0, "G#"),
                    (10, 6.0, "A#"),
                ];
                let bk_w = wk_w * 0.62;
                let bk_h = inner.height() * 0.62;
                let mut black_rects = [(0u16, Rect::NOTHING); 5];
                for (bi, &(pc, boundary, bname)) in black_defs.iter().enumerate() {
                    let cx = inner.left() + boundary * wk_w;
                    let r = Rect::from_min_max(
                        pos2(cx - bk_w * 0.5, inner.top()),
                        pos2(cx + bk_w * 0.5, inner.top() + bk_h),
                    );
                    black_rects[bi] = (pc, r);
                    let bit = 1u16 << pc;
                    let in_scale = (notes_mask & bit) != 0;
                    let bypassed = (bypass_mask & bit) != 0;
                    let fill = if bypassed {
                        Color32::from_rgb(0xd9, 0x7b, 0x24)
                    } else if in_scale {
                        Color32::from_rgb(0x1b, 0x4f, 0x80)
                    } else {
                        crate::theme::active_tokens().chrome_bg
                    };
                    g.rect_filled(r, CornerRadius::same(3), fill);
                    g.rect_stroke(
                        r,
                        CornerRadius::same(3),
                        Stroke::new(
                            1.0,
                            if in_scale && !bypassed {
                                crate::theme::ALLOY_CYAN.gamma_multiply(0.6)
                            } else {
                                crate::theme::active_tokens().border
                            },
                        ),
                        egui::StrokeKind::Inside,
                    );
                    g.text(
                        pos2(r.center().x, r.bottom() - 6.0),
                        Align2::CENTER_BOTTOM,
                        bname,
                        FontId::proportional(9.0),
                        if in_scale || bypassed {
                            Color32::WHITE
                        } else {
                            FAINT
                        },
                    );
                }

                // Hit-test black keys first, then white keys.
                if kbd_resp.clicked() {
                    if let Some(pos) = kbd_resp.interact_pointer_pos() {
                        let mut hit_pc: Option<u16> = None;
                        for &(pc, r) in &black_rects {
                            if r.contains(pos) {
                                hit_pc = Some(pc);
                                break;
                            }
                        }
                        if hit_pc.is_none() {
                            for (i, r) in white_rects.iter().enumerate() {
                                if r.contains(pos) {
                                    hit_pc = Some(white_pcs[i]);
                                    break;
                                }
                            }
                        }
                        if let Some(pc) = hit_pc {
                            let bit = 1u16 << pc;
                            if bypass_mode {
                                bypass_mask ^= bit;
                                push_edit(edits, 7, f32::from(bypass_mask), true);
                            } else {
                                notes_mask ^= bit;
                                if notes_mask == 0 {
                                    notes_mask = bit;
                                }
                                push_edit(edits, 5, f32::from(notes_mask), true);
                                push_edit(edits, 1, 8.0, true);
                            }
                        }
                    }
                }
            },
        );

        ui.add_space(8.0);

        // Right Column: Correction readout + vertical bipolar cent deviation meter (+100..-100)
        ui.allocate_ui_with_layout(
            vec2(76.0, 148.0),
            egui::Layout::top_down(egui::Align::Center),
            |ui| {
                ui.label(RichText::new(tr("Correction")).size(10.0).color(DIM));
                let cents = params[3];
                ui.label(
                    RichText::new(format!("{cents:+.0} {}", tr("Cent")))
                        .size(11.0)
                        .monospace()
                        .color(crate::theme::ALLOY_CYAN),
                );
                ui.add_space(4.0);
                let (m_rect, _) = ui.allocate_exact_size(vec2(66.0, 108.0), Sense::hover());
                let g = ui.painter();
                g.rect_filled(
                    m_rect,
                    CornerRadius::same(4),
                    crate::theme::active_tokens().canvas_bg,
                );
                let bar = Rect::from_min_max(
                    pos2(m_rect.right() - 18.0, m_rect.top() + 8.0),
                    pos2(m_rect.right() - 8.0, m_rect.bottom() - 8.0),
                );
                g.rect_filled(
                    bar,
                    CornerRadius::same(2),
                    crate::theme::active_tokens().well_bg,
                );
                let cy = bar.center().y;
                let frac = (cents / 100.0).clamp(-1.0, 1.0);
                let fill_y = cy - frac * (bar.height() * 0.5);
                let fill_rect = Rect::from_min_max(
                    pos2(bar.left(), fill_y.min(cy)),
                    pos2(bar.right(), fill_y.max(cy).max(fill_y.min(cy) + 2.0)),
                );
                g.rect_filled(
                    fill_rect,
                    CornerRadius::same(1),
                    crate::theme::ALLOY_CYAN,
                );
                for (val, label) in [
                    (1.0, "+100"),
                    (0.5, "50"),
                    (0.0, "0 -"),
                    (-0.5, "50"),
                    (-1.0, "-100"),
                ] {
                    let y = cy - val * (bar.height() * 0.5);
                    g.text(
                        pos2(bar.left() - 6.0, y),
                        Align2::RIGHT_CENTER,
                        label,
                        FontId::monospace(8.5),
                        DIM,
                    );
                }
            },
        );
    });

    ui.add_space(8.0);
    let sep_rect = ui.available_rect_before_wrap();
    ui.painter().line_segment(
        [
            pos2(sep_rect.left(), sep_rect.top()),
            pos2(sep_rect.right(), sep_rect.top()),
        ],
        Stroke::new(1.0, LINE),
    );
    ui.add_space(8.0);

    // --- Bottom Split Section: Settings | Tuning ---
    let infos = insert.kind.params();
    let draw_pc_knob = |ui: &mut Ui, param_idx: usize, edits: &mut Vec<Edit>| {
        let info = &infos[param_idx];
        let target = AutoTarget::Fx {
            slot: slot as u8,
            param: param_idx as u8,
        };
        let played = track.auto.played(target, beat);
        let value = played
            .map(|n| info.from_norm(n))
            .unwrap_or(insert.params[param_idx]);
        let locked = played.is_some() || !automation::editable(track, target);
        let automated = !track.auto.lane(target).is_empty();
        if let Some((v, ended)) = param_knob(
            ui,
            info,
            value,
            locked,
            automated,
            accent,
            insert.kind,
            None,
        ) {
            edits.push(Edit {
                param: param_idx,
                value: v,
                ended,
            });
        }
    };

    ui.horizontal_top(|ui| {
        // Left: Settings
        ui.allocate_ui_with_layout(
            vec2(304.0, 114.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.label(
                    RichText::new(tr("Settings"))
                        .size(11.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(120.0);
                        let active_blue = theme::selection();
                        if seg_btn(
                            ui,
                            &tr("Neural Pitch Detection"),
                            neural_pitch,
                            active_blue,
                            118.0,
                        ) {
                            push_edit(edits, 9, if neural_pitch { 0.0 } else { 1.0 }, true);
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(tr("Pitch Range")).size(10.0).color(DIM));
                        ui.add_enabled_ui(!neural_pitch, |ui| {
                            let ranges = [tr("Normal"), tr("Low")];
                            egui::ComboBox::from_id_salt(("pc_range", slot))
                                .width(114.0)
                                .selected_text(ranges[pitch_range])
                                .show_ui(ui, |ui| {
                                    for (ri, rname) in ranges.iter().enumerate() {
                                        if ui
                                            .selectable_value(&mut pitch_range, ri, *rname)
                                            .changed()
                                        {
                                            push_edit(edits, 10, ri as f32, true);
                                        }
                                    }
                                });
                        });
                    });
                    ui.add_space(8.0);
                    draw_pc_knob(ui, 2, edits); // Response
                    draw_pc_knob(ui, 6, edits); // Tolerance
                });
            },
        );

        // Vertical divider
        let (div_r, _) = ui.allocate_exact_size(vec2(12.0, 108.0), Sense::hover());
        ui.painter().line_segment(
            [
                pos2(div_r.center().x, div_r.top() + 4.0),
                pos2(div_r.center().x, div_r.bottom() - 4.0),
            ],
            Stroke::new(1.0, LINE),
        );

        // Right: Tuning
        ui.allocate_ui_with_layout(
            vec2(228.0, 114.0),
            egui::Layout::top_down(egui::Align::LEFT),
            |ui| {
                ui.label(
                    RichText::new(tr("Tuning"))
                        .size(11.0)
                        .strong()
                        .color(Color32::WHITE),
                );
                ui.add_space(4.0);
                ui.horizontal_top(|ui| {
                    ui.vertical(|ui| {
                        ui.set_width(86.0);
                        let active_blue = theme::selection();
                        if seg_btn(ui, &tr("Global Tuning"), global_tuning, active_blue, 84.0) {
                            push_edit(edits, 11, if global_tuning { 0.0 } else { 1.0 }, true);
                        }
                        ui.add_space(8.0);
                        ui.label(RichText::new(tr("Reference")).size(10.0).color(DIM));
                        ui.label(
                            RichText::new("0 ct · 440 Hz")
                                .size(10.0)
                                .monospace()
                                .color(FAINT),
                        );
                    });
                    ui.add_space(4.0);
                    draw_pc_knob(ui, 3, edits); // Detune
                    draw_pc_knob(ui, 4, edits); // Mix
                });
            },
        );
    });
}

/// Filter: the magnitude response of the selected mode, with a marker at the cutoff.
fn filter_panel(ui: &mut Ui, params: &[f32; prowave_engine::MAX_FX_PARAMS], accent: Color32) {
    inset(ui, 150.0, |g, rect| {
        let plot = rect.shrink2(vec2(10.0, 12.0));
        let cutoff = params[0].clamp(20.0, 20_000.0);
        let resonance = params[1].clamp(0.5, 10.0);
        let mode = params[2].round().clamp(0.0, 2.0) as usize;
        graph_grid(
            g,
            plot,
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            &[0.0, 0.25, 0.5, 0.75, 1.0],
            Color32::from_gray(0x25),
        );
        let x_of = |hz: f32| plot.left() + (hz / 20.0).log10() / 3.0 * plot.width();
        let pts: Vec<Pos2> = (0..=160)
            .map(|i| {
                let hz = 20.0 * 1000f32.powf(i as f32 / 160.0);
                let x = hz / cutoff;
                let (mut db, peak) = match mode {
                    0 => (-10.0 * (1.0 + x.powi(4)).log10(), 12.0),
                    1 => (-10.0 * (1.0 + (1.0 / x).powi(4)).log10(), 12.0),
                    _ => (-10.0 * (1.0 + ((x - 1.0 / x) * 2.0).powi(2)).log10(), 9.0),
                };
                db += peak * (resonance - 0.5) / 9.5 * (-((hz / cutoff).ln() * 4.0).powi(2)).exp();
                let y = plot.center().y - db.clamp(-36.0, 18.0) / 36.0 * plot.height() / 2.0;
                pos2(x_of(hz), y)
            })
            .collect();
        g.add(Shape::line(pts, Stroke::new(2.0, accent)));
        let cx = x_of(cutoff);
        g.line_segment(
            [pos2(cx, plot.top()), pos2(cx, plot.bottom())],
            Stroke::new(1.0, accent.gamma_multiply(0.35)),
        );
        let mode_name = ["Low Pass", "High Pass", "Band Pass"][mode];
        g.text(
            pos2(rect.left() + 12.0, rect.bottom() - 8.0),
            Align2::LEFT_BOTTOM,
            format!("{mode_name} · {cutoff:.0} Hz · Q {resonance:.1}"),
            FontId::monospace(8.5),
            DIM,
        );
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Insert;

    #[test]
    fn channel_eq_cut_node_accumulates_small_drag_moves() {
        let mut h = crate::ui_test::Harness::new(850.0, 480.0);
        let mut insert = Insert::new(FxKind::ChannelEq);
        let node = std::cell::Cell::new(egui::Id::NULL);
        let mut edits = Vec::new();
        let mut draw = |ui: &mut Ui| {
            ui.set_width(window_width(FxKind::ChannelEq));
            node.set(ui.scope_id().with("eq_node").with(0usize));
            render_channel_eq_editor(ui, &mut insert, None, 0, 0.0, &mut edits, false);
        };
        h.settle(&mut draw);
        let press = h.ctx.read_response(node.get()).unwrap().rect.center() + vec2(3.0, 2.0);
        h.drag(
            &[
                press,
                press - vec2(0.0, 7.0),
                press - vec2(0.0, 14.0),
                press - vec2(0.0, 21.0),
            ],
            egui::PointerButton::Primary,
            &mut draw,
        );
        assert_eq!(insert.params[eq_idx::HPF_SLOPE], 2.0);
        assert!((insert.params[eq_idx::HPF_FREQ] - 50.0).abs() < 0.01);
        assert!(edits
            .iter()
            .any(|edit| edit.param == eq_idx::HPF_SLOPE && edit.ended));
    }

    #[test]
    fn channel_eq_min_size_fits_all_bands_and_scales_its_plot() {
        let min = channel_eq_min_window_size();
        // 8 band cards of 56 points plus gaps and margins, and enough height for the
        // toolbar, graph, and bottom parameter strip.
        assert!(min.x >= 8.0 * 56.0 + 7.0 * 4.0 + 16.0, "{}", min.x);
        assert!(min.y >= 480.0);
        let dir = std::env::var_os("PROWAVE_UI_PNG_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir);
        for (name, w, h, dynamic) in [
            ("shot_channel_eq_compact.png", 820.0, 520.0, false),
            ("shot_channel_eq_tall.png", 980.0, 860.0, false),
            ("shot_channel_eq_dynamic.png", 980.0, 900.0, true),
        ] {
            let mut insert = Insert::new(FxKind::ChannelEq);
            for (i, on) in [
                eq_idx::HPF_ON,
                eq_idx::LOW_SHELF_ON,
                eq_idx::LOW_MID_ON,
                eq_idx::MID_ON,
                eq_idx::HIGH_MID_ON,
                eq_idx::UPPER_MID_ON,
                eq_idx::HIGH_SHELF_ON,
                eq_idx::LPF_ON,
            ]
            .into_iter()
            .enumerate()
            {
                insert.params[on] = 1.0;
                let gain_idx = [
                    0,
                    eq_idx::LOW_SHELF_GAIN,
                    eq_idx::LOW_MID_GAIN,
                    eq_idx::MID_GAIN,
                    eq_idx::HIGH_MID_GAIN,
                    eq_idx::UPPER_MID_GAIN,
                    eq_idx::HIGH_SHELF_GAIN,
                    0,
                ][i];
                if gain_idx != 0 {
                    insert.params[gain_idx] = [-3.0, 4.0, -5.0, 3.0, -4.0, 2.0][i.min(5)];
                }
            }
            let mut edits = Vec::new();
            let out = dir.join(name);
            crate::ui_test::render_png(
                w,
                h,
                1.0,
                WIN_BG,
                |ui| {
                    egui::CentralPanel::default()
                        .frame(
                            egui::Frame::NONE
                                .fill(WIN_BG)
                                .inner_margin(egui::Margin::same(8)),
                        )
                        .show(ui, |ui| {
                            if dynamic {
                                // CollapsingHeader::show wraps its content in a child `ui.vertical`,
                                // so its persistent id lives under one more "child" salt.
                                let id = ui
                                    .scope_id()
                                    .with(egui::IdSalt::new("child"))
                                    .with(egui::IdSalt::new(tr("Dynamic EQ")));
                                let mut state =
                                    egui::collapsing_header::CollapsingState::load_with_default_open(
                                        ui.ctx(),
                                        id,
                                        false,
                                    );
                                state.set_open(true);
                                state.store(ui.ctx());
                            }
                            render_channel_eq_editor(
                                ui,
                                &mut insert,
                                None,
                                0,
                                0.0,
                                &mut edits,
                                false,
                            );
                        });
                },
                &out,
            )
            .unwrap();
            assert!(std::fs::metadata(&out).unwrap().len() > 5_000, "{name}");
        }
    }

    #[test]
    fn plumbline_shows_its_notes_and_its_settings_in_words() {
        let kind = FxKind::Plumbline;
        let text = |name: &str, v: f32| {
            let info = kind.params().iter().find(|q| q.name == name).unwrap();
            param_text(kind, info, v)
        };
        assert_eq!(text("Key", 10.0), "A");
        assert_eq!(text("Scale", 2.0), "Minor");
        assert_eq!(text("Retune Speed", 35.0), "35 ms");
        assert_eq!(text("Flex-Tune", 0.0), "Off");
        assert_eq!(text("Formant", -300.0), "-3.0 st");
    }

    #[test]
    fn every_effect_window_draws_without_changing_its_insert() {
        let kinds = [
            FxKind::ChannelEq,
            FxKind::MultiEq,
            FxKind::Compressor,
            FxKind::MultiComp,
            FxKind::Delay,
            FxKind::Chorus,
            FxKind::Phaser,
            FxKind::Overdrive,
            FxKind::Filter,
            FxKind::Gate,
            FxKind::Limiter,
            FxKind::Amp,
            FxKind::Reverb,
            FxKind::Plumbline,
            FxKind::FreqShifter,
        ];
        let mut p = Project::empty();
        p.tracks[0].inserts = kinds.iter().copied().map(Insert::new).collect();
        let mut s = UiState::new();
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 860.0);
        for (slot, kind) in kinds.iter().enumerate() {
            s.mixer.fx_window = Some((0, slot));
            for _ in 0..3 {
                h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
            }
            assert_eq!(
                p.tracks[0].inserts[slot],
                Insert::new(*kind),
                "{} changed while it was only looked at",
                kind.name()
            );
            assert_eq!(s.mixer.fx_window, Some((0, slot)));
        }
    }

    #[test]
    fn the_frequency_shifter_window_draws_its_six_sections() {
        let mut p = Project::empty();
        p.tracks[0].inserts = vec![Insert::new(FxKind::FreqShifter)];
        p.tracks[0].inserts[0].params[prowave_engine::freq_shifter_idx::MODE] = 3.0;
        p.tracks[0].inserts[0].params[prowave_engine::freq_shifter_idx::EXP] = 1.0;
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let out = std::env::var_os("PROWAVE_UI_PNG_DIR")
            .map(std::path::PathBuf::from)
            .unwrap_or_else(std::env::temp_dir)
            .join("shot_frequency_shifter.png");
        crate::ui_test::render_png(
            980.0,
            1000.0,
            1.5,
            WIN_BG,
            |ui| show(ui.ctx(), &mut p, &mut s, &meters),
            &out,
        )
        .unwrap();
        assert!(std::fs::metadata(&out).unwrap().len() > 5_000);
        assert_eq!(p.tracks[0].inserts[0].params[0], 3.0);
    }

    #[test]
    fn the_window_edits_the_insert_and_closes_with_it() {
        let mut p = Project::empty();
        p.tracks[0].inserts = vec![
            Insert::new(FxKind::Compressor),
            Insert::new(FxKind::ChannelEq),
            Insert::new(FxKind::MultiEq),
            Insert::new(FxKind::Limiter),
            Insert::new(FxKind::Gate),
        ];
        let mut s = UiState::new();
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(800.0, 700.0);
        for slot in 0..5 {
            s.mixer.fx_window = Some((0, slot));
            for _ in 0..3 {
                h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
            }
            assert_eq!(s.mixer.fx_window, Some((0, slot)));
        }
        // Nothing was changed by looking.
        assert_eq!(p.tracks[0].inserts[0], Insert::new(FxKind::Compressor));
        assert_eq!(p.tracks[0].inserts[2], Insert::new(FxKind::MultiEq));
        // The insert goes away: the window closes.
        p.tracks[0].inserts.clear();
        h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        assert_eq!(s.mixer.fx_window, None);
    }

    #[test]
    fn the_space_designer_window_draws_and_changes_nothing_by_looking() {
        let mut p = Project::empty();
        p.tracks[0].inserts = vec![Insert::new(FxKind::Reverb)];
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        for _ in 0..4 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(s.mixer.fx_window, Some((0, 0)));
        assert_eq!(p.tracks[0].inserts[0], Insert::new(FxKind::Reverb));
    }

    #[test]
    fn a_knob_of_a_stereo_out_effect_moves_its_setting() {
        let mut p = Project::empty();
        p.master_inserts = vec![Insert::new(FxKind::Compressor)];
        let mut s = UiState::new();
        let insert = p.master_inserts[0];
        let edit = |param, value| Edit {
            param,
            value,
            ended: true,
        };
        finish(
            &mut p,
            &mut s,
            crate::mixer::MASTER_STRIP,
            0,
            insert,
            insert,
            // Out of range, not finite, or a parameter the effect does not have.
            vec![
                edit(0, -30.0),
                edit(1, 1000.0),
                edit(2, f32::NAN),
                edit(30, 1.0),
            ],
            true,
        );
        let infos = FxKind::Compressor.params();
        let after = p.master_inserts[0];
        assert_eq!(after.params[0], -30.0);
        assert_eq!(after.params[1], infos[1].max);
        assert_eq!(after.params[2], insert.params[2]);
    }

    #[test]
    fn a_ladspa_effect_window_draws_a_missing_plugin_and_a_real_one() {
        let mut p = Project::empty();
        let gone = crate::plugins::intern(&crate::plugins::PluginRef {
            library: "/nowhere/ui.so".into(),
            label: "gone".into(),
            unique_id: 1,
            name: "Gone Plugin".into(),
        });
        p.tracks[0].inserts = vec![Insert::new_plugin(gone)];
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(s.mixer.fx_window, Some((0, 0)), "it stays open");
        assert_eq!(p.tracks[0].inserts[0].label(), "Gone Plugin");
        // A plug-in the catalogue knows draws its controls.
        let known = crate::plugins::PluginInfo {
            library: "/plugins/ui_known.so".into(),
            index: 0,
            unique_id: 2,
            label: "known".into(),
            name: "Known Plugin".into(),
            maker: "m".into(),
            audio_in: 1,
            audio_out: 1,
            controls: vec![crate::plugins::ControlInfo {
                name: "Drive".into(),
                port: 0,
                min: 0.0,
                max: 10.0,
                default: 5.0,
                toggled: false,
                integer: false,
                log: false,
            }],
            latency_port: None,
        };
        let id = crate::plugins::intern(&known.plugin_ref());
        crate::plugins::set_catalog(crate::plugins::Catalog {
            plugins: vec![known],
            scanned: true,
            ..Default::default()
        });
        p.tracks[0].inserts = vec![Insert::new_plugin(id)];
        assert_eq!(
            p.tracks[0].inserts[0].params[0], 0.5,
            "the default is half way"
        );
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(p.tracks[0].inserts[0].label(), "Known Plugin");
    }

    #[test]
    fn the_pult_eq_window_draws_names_its_selectors_and_survives_a_save() {
        let mut p = Project::empty();
        let mut ins = Insert::new(FxKind::PultEq);
        ins.params[prowave_engine::pult_eq::idx::LOW_BOOST] = 6.0;
        ins.params[prowave_engine::pult_eq::idx::HIGH_FREQ] = 6.0;
        p.tracks[0].inserts = vec![ins];
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(s.mixer.fx_window, Some((0, 0)));
        assert_eq!(pult_text("Mode", 1.0).as_deref(), Some("Stereo"));
        assert_eq!(pult_text("Low Freq", 3.0).as_deref(), Some("100 Hz"));
        assert_eq!(pult_text("High Freq", 6.0).as_deref(), Some("16 kHz"));
        assert_eq!(pult_text("Low Boost", 6.0).as_deref(), Some("6.0"));
        assert_eq!(pult_text("Output", 1.0), None);
        // It is saved by name and opens again with the same settings.
        let (doc, _) = crate::project_io::to_doc(&p);
        assert_eq!(doc.tracks[0].fx[0].kind, "Pult EQ");
        let (back, _) =
            crate::project_io::from_doc(&doc, std::path::Path::new("."), &egui::Context::default());
        assert_eq!(back.tracks[0].inserts, p.tracks[0].inserts);
    }

    #[test]
    fn the_kestrel_eq_window_draws_names_its_selectors_and_survives_a_save() {
        let mut p = Project::empty();
        let mut ins = Insert::new(FxKind::KestrelEq);
        ins.params[prowave_engine::kestrel_eq::idx::MID_GAIN] = 9.0;
        ins.params[prowave_engine::kestrel_eq::idx::MID_FREQ] = 3.0;
        ins.params[prowave_engine::kestrel_eq::idx::HPF] = 2.0;
        p.tracks[0].inserts = vec![ins];
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(s.mixer.fx_window, Some((0, 0)));
        assert_eq!(kestrel_text("Mode", 1.0).as_deref(), Some("Stereo"));
        assert_eq!(kestrel_text("HPF", 0.0).as_deref(), Some("Off"));
        assert_eq!(kestrel_text("HPF", 2.0).as_deref(), Some("80 Hz"));
        assert_eq!(kestrel_text("Low Freq", 4.0).as_deref(), Some("220 Hz"));
        assert_eq!(kestrel_text("Mid Freq", 1.0).as_deref(), Some("360 Hz"));
        assert_eq!(kestrel_text("Mid Freq", 3.0).as_deref(), Some("1.6 kHz"));
        assert_eq!(kestrel_text("Mid Freq", 6.0).as_deref(), Some("7.2 kHz"));
        assert_eq!(kestrel_text("Phase", 1.0).as_deref(), Some("180°"));
        assert_eq!(kestrel_text("Mid Gain", 9.0), None);
        let (doc, _) = crate::project_io::to_doc(&p);
        assert_eq!(doc.tracks[0].fx[0].kind, "Kestrel EQ");
        let (back, _) =
            crate::project_io::from_doc(&doc, std::path::Path::new("."), &egui::Context::default());
        assert_eq!(back.tracks[0].inserts, p.tracks[0].inserts);
    }

    #[test]
    fn the_hornet_window_draws_names_its_dials_and_survives_a_save() {
        use prowave_engine::hornet::idx;
        let mut p = Project::empty();
        let mut hornet = Insert::new(FxKind::FetComp);
        hornet.params[idx::RATIO] = 4.0;
        hornet.params[idx::INPUT] = 12.0;
        p.tracks[0].inserts = vec![hornet];
        let mut s = UiState::new();
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        s.mixer.fx_window = Some((0, 0));
        for _ in 0..3 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(s.mixer.fx_window, Some((0, 0)));
        let info = |i: usize| &FxKind::FetComp.params()[i];
        assert_eq!(
            param_text(FxKind::FetComp, info(idx::ATTACK), 7.0),
            "7.0 (20 µs)"
        );
        assert_eq!(
            param_text(FxKind::FetComp, info(idx::ATTACK), 1.0),
            "1.0 (800 µs)"
        );
        assert_eq!(
            param_text(FxKind::FetComp, info(idx::RELEASE), 1.0),
            "1.0 (1.10 s)"
        );
        assert_eq!(
            param_text(FxKind::FetComp, info(idx::RELEASE), 7.0),
            "7.0 (50 ms)"
        );
        assert_eq!(param_text(FxKind::FetComp, info(idx::RATIO), 2.0), "12:1");
        assert_eq!(param_text(FxKind::FetComp, info(idx::RATIO), 4.0), "All");
        assert_eq!(param_text(FxKind::FetComp, info(idx::LINK), 0.0), "Off");
        assert_eq!(crate::plugin_picker::category(FxKind::FetComp), "Dynamics");
        let (doc, _) = crate::project_io::to_doc(&p);
        assert_eq!(doc.tracks[0].fx[0].kind, "Hornet Compressor");
        let (back, _) =
            crate::project_io::from_doc(&doc, std::path::Path::new("."), &egui::Context::default());
        assert_eq!(back.tracks[0].inserts, p.tracks[0].inserts);
    }

    #[test]
    fn the_mosaic_and_dustbowl_windows_draw_show_their_values_and_survive_a_save() {
        let mut p = Project::empty();
        let mut mosaic = Insert::new(FxKind::Decimator);
        mosaic.params[prowave_engine::mosaic::idx::BITS] = 8.0;
        mosaic.params[prowave_engine::mosaic::idx::RATE] = 11_025.0;
        let mut dust = Insert::new(FxKind::LoFi);
        dust.params[prowave_engine::dustbowl::idx::CRACKLE] = 40.0;
        p.tracks[0].inserts = vec![mosaic, dust];
        let mut s = UiState::new();
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        for slot in 0..2 {
            s.mixer.fx_window = Some((0, slot));
            for _ in 0..3 {
                h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
            }
            assert_eq!(s.mixer.fx_window, Some((0, slot)));
        }
        let bits = &FxKind::Decimator.params()[prowave_engine::mosaic::idx::BITS];
        let rate = &FxKind::Decimator.params()[prowave_engine::mosaic::idx::RATE];
        assert_eq!(param_text(FxKind::Decimator, bits, 24.0), "24 bit (off)");
        assert_eq!(param_text(FxKind::Decimator, bits, 8.0), "8.0 bit");
        assert_eq!(param_text(FxKind::Decimator, rate, 11_025.0), "11.0 kHz");
        assert_eq!(param_text(FxKind::Decimator, rate, 800.0), "800 Hz");
        let low = &FxKind::LoFi.params()[prowave_engine::dustbowl::idx::LOW_CUT];
        assert_eq!(param_text(FxKind::LoFi, low, 90.0), "90 Hz");
        // They are saved by their names and open again with the same settings.
        let (doc, _) = crate::project_io::to_doc(&p);
        assert_eq!(doc.tracks[0].fx[0].kind, "Mosaic Decimator");
        assert_eq!(doc.tracks[0].fx[1].kind, "Dustbowl Lo-Fi");
        let (back, _) =
            crate::project_io::from_doc(&doc, std::path::Path::new("."), &egui::Context::default());
        assert_eq!(back.tracks[0].inserts, p.tracks[0].inserts);
    }

    #[test]
    fn the_stereo_out_effect_window_opens_edits_and_closes() {
        let mut p = Project::empty();
        p.master_inserts = vec![Insert::new(FxKind::Reverb), Insert::new(FxKind::Compressor)];
        let mut s = UiState::new();
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(1000.0, 800.0);
        for slot in 0..2 {
            s.mixer.fx_window = Some((crate::mixer::MASTER_STRIP, slot));
            for _ in 0..3 {
                h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
            }
            assert_eq!(s.mixer.fx_window, Some((crate::mixer::MASTER_STRIP, slot)));
        }
        assert_eq!(
            p.master_inserts[0],
            Insert::new(FxKind::Reverb),
            "looking changes nothing"
        );
        // The effect goes away: the window closes.
        p.master_inserts.clear();
        h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        assert_eq!(s.mixer.fx_window, None);
    }

    #[test]
    fn the_amp_designer_window_draws_and_locks_its_automated_knobs() {
        use crate::model::AutoMode;
        let mut p = Project::empty();
        p.tracks[0].inserts = vec![Insert::new(FxKind::Amp)];
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(900.0, 760.0);
        for _ in 0..4 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        // Looking at the faceplate changes nothing.
        assert_eq!(s.mixer.fx_window, Some((0, 0)));
        assert_eq!(p.tracks[0].inserts[0], Insert::new(FxKind::Amp));
        // A played Gain lane locks the knob in Read mode, as the sliders are locked.
        let gain = AutoTarget::Fx { slot: 0, param: 1 };
        p.tracks[0].auto.mode = AutoMode::Read;
        p.tracks[0].auto.set_point(gain, 0.0, 0.25);
        assert!(!automation::editable(&p.tracks[0], gain));
        for _ in 0..4 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        assert_eq!(p.tracks[0].inserts[0].params[1], 12.0);
        assert_eq!(p.tracks[0].auto.lane(gain).len(), 1);
    }

    #[test]
    fn a_played_lane_moves_the_slider_and_locks_it_in_read_mode() {
        use crate::model::AutoMode;
        let mut p = Project::empty();
        p.tracks[0].inserts = vec![Insert::new(FxKind::Compressor)];
        let thr = AutoTarget::Fx { slot: 0, param: 0 };
        p.tracks[0].auto.mode = AutoMode::Read;
        p.tracks[0].auto.set_point(thr, 0.0, 0.25);
        let mut s = UiState::new();
        s.mixer.fx_window = Some((0, 0));
        let meters = Meters::default();
        let mut h = crate::ui_test::Harness::new(800.0, 600.0);
        for _ in 0..4 {
            h.frame(vec![], |ui| show(ui.ctx(), &mut p, &mut s, &meters));
        }
        // Looking at a played lane changes neither the setting nor the lane.
        assert_eq!(p.tracks[0].inserts[0].params[0], -18.0);
        assert_eq!(p.tracks[0].auto.lane(thr).len(), 1);
        assert_eq!(p.tracks[0].auto.held, None);
        assert!(!automation::editable(&p.tracks[0], thr));
    }
}
