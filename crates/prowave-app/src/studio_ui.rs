// SPDX-License-Identifier: GPL-3.0-or-later
//! Studio Matte controls for the bramble-apps/echoes-pro-studio engines (GPL-3.0).

use crate::daw_knob::{self, DawKnobConfig, DawKnobStyle};
use crate::i18n::{tr, trf};
use crate::model::{Project, Track, TrackKind};
use crate::{theme, widgets, UiState};
use egui::{
    pos2, vec2, Align2, Context, FontId, Pos2, Rect, RichText, Sense, Shape, Stroke, StrokeKind, Ui,
};
use prowave_engine::physical_piano as piano;
use prowave_engine::studio_instrument::{self as instrument, Kind, Unit};
use prowave_project::StudioInstrumentDoc;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};

pub fn name(kind: Kind) -> &'static str {
    match kind {
        Kind::Alchemist => tr("Alchemist"),
        Kind::Sculptor => tr("Sculptor"),
        Kind::RetroPoly => tr("Retro Poly"),
        Kind::MonoOne => tr("Mono One"),
        Kind::Trio => tr("Trio Synth"),
        Kind::Ensemble => tr("Ensemble Synth"),
        Kind::BassMono => tr("Bass Mono"),
        Kind::PolySix => tr("Poly Six"),
        Kind::FmTwo => tr("FM Two"),
        Kind::ElectricKeys => tr("Vintage Electric Keys"),
        Kind::Clav => tr("Pickup Clav"),
        Kind::Tonewheel => tr("Tonewheel Organ"),
        Kind::TapeKeys => tr("Tape Keys"),
        Kind::Piano => tr("Studio Piano"),
        Kind::Strings => tr("Studio Strings"),
        Kind::Horns => tr("Studio Horns"),
        Kind::Bass => tr("Studio Bass"),
        Kind::PhysicalPiano => tr("Physical Piano"),
    }
}

pub fn kind(track: &Track) -> Option<Kind> {
    track
        .studio_inst
        .as_ref()
        .and_then(|doc| Kind::from_id(&doc.id))
}

pub fn select(track: &mut Track, next: Kind) {
    if kind(track) != Some(next) {
        track.studio_inst = Some(StudioInstrumentDoc {
            id: next.id().to_owned(),
            ..Default::default()
        });
    }
    track.instrument = None;
    track.soundfont = None;
    track.sampler = None;
    track.epiano = None;
    track.deepwater = None;
    track.drums = None;
    track.bass808 = None;
    track.marbble_inst = None;
    track.hosted_instrument = 0;
    track.instrument_bypass = false;
}

pub fn menu(ui: &mut Ui, track: &mut Track) -> bool {
    if track.kind != TrackKind::Instrument {
        return false;
    }
    let mut picked = false;
    ui.menu_button(tr("Built-in Instruments"), |ui| {
        let current = kind(track);
        for (header, kinds) in [
            (tr("Synthesizers"), &Kind::ALL[..9]),
            (tr("Vintage Keys"), &Kind::ALL[9..13]),
            (tr("Studio Instruments"), &Kind::ALL[13..]),
        ] {
            ui.label(RichText::new(header).small().color(theme::TEXT_MUTED));
            for &k in kinds {
                if ui.selectable_label(current == Some(k), name(k)).clicked() {
                    select(track, k);
                    picked = true;
                    ui.close_kind(egui::UiKind::Menu);
                }
            }
        }
    });
    picked
}

struct Patch {
    title: String,
    values: BTreeMap<u32, f32>,
}

fn read_patches(path: &Path) -> Result<Vec<Patch>, String> {
    let bundle = prowave_logicx_import::read_full(path).map_err(|e| e.to_string())?;
    let mut patches = Vec::new();
    let mut unread = false;
    for (i, track) in bundle.tracks.iter().enumerate() {
        for slot in track
            .plugins
            .iter()
            .filter(|slot| crate::logicx::is_alchemist(slot))
        {
            match slot.state.as_deref().and_then(instrument::alchemist_patch) {
                Some(values) => patches.push(Patch {
                    title: format!("{} · {}", i + 1, track.name),
                    values,
                }),
                None => unread = true,
            }
        }
    }
    if patches.is_empty() {
        return Err(if unread {
            tr("The Alchemist patch could not be read")
        } else {
            tr("No Alchemist patch found in the active alternative")
        }
        .to_owned());
    }
    Ok(patches)
}

#[derive(Default)]
pub struct Editor {
    owner: Option<u64>,
    source: u32,
    matrix: bool,
    patches: Vec<Patch>,
    job: Option<Receiver<Result<Vec<Patch>, String>>>,
    status: Option<String>,
    capture_details: bool,
}

impl Editor {
    pub fn show_details_for_capture(&mut self) {
        self.capture_details = true;
    }

    pub fn show_matrix_for_capture(&mut self, track: &mut Track) {
        self.matrix = true;
        if let Some(doc) = &mut track.studio_inst {
            let [target, source, on, depth] = instrument::mod_route(0);
            doc.params.extend([
                (target, 85.0),
                (
                    source,
                    instrument::mod_source(instrument::MOD_PERFORMANCE, 8),
                ),
                (on, 1.0),
                (depth, 0.4),
            ]);
        }
    }

    pub fn owner(&self) -> Option<u64> {
        self.owner
    }

    pub fn open(&mut self, track: &Track) {
        let owner = track.live_cells.id();
        if self.owner != Some(owner) {
            *self = Self {
                owner: Some(owner),
                ..Default::default()
            };
        }
    }

    fn load(&mut self, ctx: &Context, path: PathBuf) {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        let worker = std::thread::Builder::new()
            .name("studio-patch".into())
            .spawn(move || {
                let _ = tx.send(read_patches(&path));
                ctx.request_repaint();
            });
        match worker {
            Ok(_) => {
                self.job = Some(rx);
                self.status = None;
                self.patches.clear();
            }
            Err(e) => self.status = Some(trf("Patch import failed: {}", &[&e])),
        }
    }
}

pub fn show(ctx: &Context, project: &mut Project, s: &mut UiState) {
    let pedals = s.studio_pedals;
    let editor = &mut s.studio_editor;
    let Some(owner) = editor.owner else { return };
    let Some(track_idx) = project
        .tracks
        .iter()
        .position(|t| t.live_cells.id() == owner)
    else {
        *editor = Editor::default();
        return;
    };
    let track = &mut project.tracks[track_idx];
    let Some((kind, doc)) = kind(track).zip(track.studio_inst.as_mut()) else {
        *editor = Editor::default();
        return;
    };
    if let Some(job) = &editor.job {
        let result = match job.try_recv() {
            Ok(result) => Some(result),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err(tr("Patch reader stopped").to_owned())),
        };
        if let Some(result) = result {
            editor.job = None;
            if kind == Kind::Alchemist {
                match result {
                    Ok(mut patches) if patches.len() == 1 => {
                        if let Some(patch) = patches.pop() {
                            doc.params = patch.values;
                            editor.status = Some(tr("Alchemist patch imported").to_owned());
                        }
                    }
                    Ok(patches) => editor.patches = patches,
                    Err(e) => editor.status = Some(trf("Patch import failed: {}", &[&e])),
                }
            }
        }
    }
    let mut open = true;
    let is_alchemist = kind == Kind::Alchemist;
    let is_physical = kind == Kind::PhysicalPiano;
    let view = if is_alchemist {
        crate::website_shots::Window::Alchemist
    } else {
        crate::website_shots::Window::Retro
    };
    let window = crate::website_shots::position(
        ctx,
        egui::Window::new(format!("{} · {}", name(kind), track.name)),
        view,
    );
    // Windows sized to their content: a viewport with room opens every section with no
    // vertical scrollbar; window_place::floating clamps to smaller viewports, where the
    // sections compact and scroll as a fallback.
    let preferred = if is_alchemist && crate::website_shots::is_scene(ctx, "alchemist") {
        vec2(872.0, 650.0)
    } else if is_alchemist {
        vec2(900.0, 710.0)
    } else if is_physical {
        vec2(1020.0, 610.0)
    } else if kind == Kind::Ensemble {
        vec2(660.0, 300.0)
    } else if kind == Kind::Clav {
        vec2(820.0, 560.0)
    } else {
        vec2(640.0, 640.0)
    };
    let win_frame = if is_physical {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(0x10, 0x16, 0x26))
            .stroke(Stroke::new(1.0, egui::Color32::from_rgb(0x2c, 0x3b, 0x5c)))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::same(10))
    } else if kind == Kind::Clav {
        egui::Frame::NONE
            .fill(egui::Color32::from_rgb(0x17, 0x16, 0x15))
            .stroke(Stroke::new(1.0, egui::Color32::from_rgb(0x30, 0x2b, 0x26)))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::same(6))
    } else {
        crate::fx_ui::studio_window(ctx)
    };
    crate::window_place::floating(ctx, window, preferred, vec2(270.0, 190.0))
        .id(egui::Id::unique(("studio-instrument", owner)))
        .open(&mut open)
        .frame(win_frame)
        .show(ctx, |ui| {
            // Physical Piano and Pickup Clav integrate Bypass & Reset directly inside
            // their own hardware header bars instead of floating a stray row above.
            if !is_physical && kind != Kind::Clav {
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .selectable_label(track.instrument_bypass, tr("Bypass"))
                        .clicked()
                    {
                        track.instrument_bypass = !track.instrument_bypass;
                    }
                    if ui.button(tr("Reset")).clicked() {
                        doc.params.clear();
                    }
                    if kind == Kind::Alchemist {
                        if ui
                            .add_enabled(
                                editor.job.is_none(),
                                egui::Button::new(tr("Import .logicx Patch…")),
                            )
                            .on_hover_text(tr(
                                "Imports patch controls only; referenced samples are not copied.",
                            ))
                            .clicked()
                        {
                            if let Some(path) = rfd::FileDialog::new()
                                .set_title(tr("Choose a .logicx project bundle"))
                                .pick_folder()
                            {
                                editor.load(ctx, path);
                            }
                        }
                        if editor.job.is_some() {
                            ui.spinner();
                        }
                    }
                });
            }
            if kind == Kind::Alchemist && !editor.patches.is_empty() {
                egui::ComboBox::from_id_salt("studio-patch-select")
                    .selected_text(tr("Choose a saved patch"))
                    .show_ui(ui, |ui| {
                        let pick = editor
                            .patches
                            .iter()
                            .position(|p| ui.button(&p.title).clicked());
                        if let Some(pick) = pick {
                            doc.params = editor.patches.remove(pick).values;
                            editor.patches.clear();
                            editor.status = Some(tr("Alchemist patch imported").to_owned());
                        }
                    });
            }
            if let Some(status) = &editor.status {
                ui.label(RichText::new(status).color(theme::TEXT_MUTED));
            }
            if kind == Kind::Alchemist {
                alchemist(ui, editor, doc);
            } else if kind == Kind::PhysicalPiano {
                if let Some((cc, val)) = physical_piano(
                    ui,
                    doc,
                    pedals,
                    editor.capture_details,
                    &mut track.instrument_bypass,
                ) {
                    s.audition.push(crate::piano_roll::Audition::Control {
                        track: track_idx.min(usize::from(u16::MAX)) as u16,
                        number: cc,
                        value: u16::from(val),
                    });
                }
            } else if kind == Kind::Ensemble {
                ensemble_synth(ui, doc);
            } else if kind == Kind::Clav {
                pickup_clav(ui, doc, &mut track.instrument_bypass);
            } else if kind.accepts_sample_map()
                && sample_source(
                    ui,
                    doc,
                    kind,
                    &mut s.show_sound_library_manager,
                    &mut s.sample_packs,
                )
            {
                section(ui, tr("Sample Controls"), |ui| {
                    knobs(
                        ui,
                        doc,
                        kind,
                        &[
                            (instrument::SAMPLE_PARAM, tr("Volume")),
                            (instrument::SAMPLE_PARAM + 1, tr("Attack")),
                            (instrument::SAMPLE_PARAM + 2, tr("Decay")),
                            (instrument::SAMPLE_PARAM + 3, tr("Sustain")),
                            (instrument::SAMPLE_PARAM + 4, tr("Release")),
                            (instrument::SAMPLE_PARAM + 5, tr("Filter")),
                            (instrument::SAMPLE_PARAM + 6, tr("Cutoff")),
                            (instrument::SAMPLE_PARAM + 7, tr("Resonance")),
                            (instrument::SAMPLE_PARAM + 9, tr("Velocity Sensitivity")),
                            (instrument::SAMPLE_PARAM + 10, tr("Transpose")),
                        ],
                    );
                });
            } else {
                modeled(ui, doc, kind);
            }
        });
    if !open {
        *editor = Editor::default();
    }
}

fn sample_source(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    manager: &mut bool,
    packs: &mut crate::sound_packs::Panel,
) -> bool {
    let factory = kind.factory_sample().is_some() && instrument_recordings_present();
    section(ui, tr("Sound Source"), |ui| {
        ui.horizontal_wrapped(|ui| {
            if ui
                .selectable_label(
                    doc.sample_map.is_none() && (!factory || doc.model_only),
                    tr("Modeled"),
                )
                .clicked()
            {
                doc.sample_map = None;
                doc.model_only = true;
            }
            if kind.factory_sample().is_some() {
                if ui
                    .add_enabled(
                        factory,
                        egui::Button::selectable(
                            doc.sample_map.is_none() && !doc.model_only && factory,
                            tr("Studio Recordings"),
                        ),
                    )
                    .clicked()
                {
                    doc.sample_map = None;
                    doc.model_only = false;
                }
                if !factory && ui.button(tr("Sound Library Manager")).clicked() {
                    *manager = true;
                    packs.open();
                }
            }
            if ui.button(tr("Load SFZ Instrument…")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter("SFZ", &["sfz"])
                    .pick_file()
                {
                    doc.sample_map = Some(path);
                }
            }
        });
        if let Some(path) = &doc.sample_map {
            ui.label(
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy(),
            );
        }
    });
    doc.sample_map.is_some() || factory && !doc.model_only
}

fn instrument_recordings_present() -> bool {
    crate::sound_packs::studio_samples_root().is_some()
}

fn section(ui: &mut Ui, title: &str, body: impl FnOnce(&mut Ui)) {
    let compact = compact(ui);
    egui::Frame::new()
        .fill(theme::active_tokens().chrome_bg)
        .stroke(theme::BORDER_STROKE)
        .corner_radius(6.0)
        .inner_margin(if compact { 6.0 } else { 10.0 })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.label(RichText::new(title).strong().color(theme::TEXT));
            ui.add_space(if compact { 2.0 } else { 4.0 });
            body(ui);
        });
}

fn compact(ui: &Ui) -> bool {
    ui.ctx().content_rect().height() < 640.0
}

pub(crate) fn value(doc: &StudioInstrumentDoc, kind: Kind, id: u32) -> f32 {
    kind.parameter(id).map_or(0.0, |p| {
        doc.params
            .get(&id)
            .copied()
            .filter(|v| v.is_finite())
            .unwrap_or(p.default)
            .clamp(p.min, p.max)
    })
}

pub(crate) fn set(doc: &mut StudioInstrumentDoc, kind: Kind, id: u32, v: f32) {
    if let Some(p) = kind.parameter(id) {
        let v = v.clamp(p.min, p.max);
        if v == p.default {
            doc.params.remove(&id);
        } else {
            doc.params.insert(id, v);
        }
    }
}

fn knob(ui: &mut Ui, doc: &mut StudioInstrumentDoc, kind: Kind, id: u32, title: &str) {
    knob_with_help(ui, doc, kind, id, title, None);
}

fn knob_with_help(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    id: u32,
    title: &str,
    help: Option<&str>,
) {
    let Some(param) = kind.parameter(id) else {
        return;
    };
    let current = value(doc, kind, id);
    if param.unit == Unit::OnOff && param.max == 1.0 {
        if ui
            .add(egui::Button::selectable(current >= 0.5, title))
            .clicked()
        {
            set(doc, kind, id, if current >= 0.5 { 0.0 } else { 1.0 });
        }
        return;
    }
    let compact = compact(ui);
    let width = (daw_knob::caption_width(ui.painter(), title) + 12.0).max(if compact {
        68.0
    } else {
        86.0
    });
    let (rect, _) = ui.allocate_exact_size(
        vec2(width, if compact { 58.0 } else { 77.0 }),
        Sense::hover(),
    );
    let painter = ui.painter().clone();
    let unit = match param.unit {
        Unit::Db => "dB",
        Unit::Hz => "Hz",
        Unit::Ms => "ms",
        Unit::Seconds => "s",
        Unit::Percent => "%",
        _ => "",
    };
    let config = DawKnobConfig {
        id: ui.scope_id().with(id),
        label: title,
        help_id: "",
        style: match param.unit {
            Unit::Menu | Unit::OnOff => DawKnobStyle::Stepped {
                steps: (param.max - param.min) as usize + 1,
            },
            _ => DawKnobStyle::Continuous,
        },
        min: param.min,
        max: param.max,
        default: param.default,
        log: param.unit == Unit::Hz && param.min > 0.0 && param.max > 30.0,
        bipolar: param.min < 0.0 && param.max > 0.0,
        accent: true,
        unit,
        diameter: if compact { 28.0 } else { 36.0 },
    };
    let result = daw_knob::draw_with_readout(ui, &painter, rect, config, current, |v| {
        if param.unit == Unit::Menu && !param.choices.is_empty() {
            let idx = (v.round() as isize - param.min.round() as isize)
                .clamp(0, param.choices.len() as isize - 1) as usize;
            return tr(param.choices[idx]).to_string();
        }
        // Retro Poly Analog/Sync oscillator waveform names matching lg-synth retro.rs wave_of:
        // 0 = Triangle, 1 = Saw, 2 = Pulse (variable PW), 3 = Pulse (fixed 50% PW / Square).
        if kind == Kind::RetroPoly && (id == 28 || id == 30) && value(doc, kind, 19).round() as u32 <= 1 {
            const WAVES: [&str; 4] = ["Tri", "Saw", "Pulse", "Square"];
            let span = (param.max - param.min).max(1e-6);
            let t = ((v - param.min) / span).clamp(0.0, 0.999);
            let idx = (t * WAVES.len() as f32) as usize;
            return tr(WAVES[idx.min(WAVES.len() - 1)]).to_string();
        }
        daw_knob::format_value(unit, v)
    });
    if result.changed {
        set(doc, kind, id, result.value);
    }
    let tip = match (param.unit, help) {
        (Unit::Ratio, Some(help)) => format!("{title}\n{help}"),
        (_, Some(help)) => {
            let unit = match param.unit {
                Unit::Percent => "%",
                Unit::Db => "dB",
                Unit::Seconds => "s",
                Unit::Hz => "Hz",
                Unit::Ms => "ms",
                _ => "",
            };
            format!("{title} ({}): {help}", unit)
        }
        (Unit::Ratio, None) => format!("{title} (ratio)"),
        (_, None) => title.to_owned(),
    };
    result.response.on_hover_text(tip);
}

fn knobs(ui: &mut Ui, doc: &mut StudioInstrumentDoc, kind: Kind, controls: &[(u32, &str)]) {
    ui.horizontal_wrapped(|ui| {
        for &(id, title) in controls {
            knob(ui, doc, kind, id, title);
        }
    });
}

fn choices(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    id: u32,
    title: &str,
    options: &[&str],
) {
    let current = value(doc, kind, id).round() as usize;
    ui.horizontal(|ui| {
        ui.label(title);
        egui::ComboBox::from_id_salt(id)
            .selected_text(options.get(current).copied().unwrap_or_else(|| tr("Other")))
            .show_ui(ui, |ui| {
                for (i, option) in options.iter().enumerate() {
                    if ui.selectable_label(current == i, *option).clicked() {
                        set(doc, kind, id, i as f32);
                    }
                }
            });
    });
}

fn capture_scopes_id() -> egui::Id {
    egui::Id::unique("alchemist-capture-scopes")
}

pub(crate) fn set_capture_scopes(
    ctx: &Context,
    [spectral, granular]: [Vec<f32>; 2],
    response: Vec<f32>,
) {
    ctx.data_mut(|data| {
        data.insert_temp(
            capture_scopes_id(),
            std::sync::Arc::new([spectral, granular, response]),
        )
    });
}

fn capture_scopes(ui: &mut Ui) {
    let Some(curves) =
        ui.data(|d| d.get_temp::<std::sync::Arc<[Vec<f32>; 3]>>(capture_scopes_id()))
    else {
        return;
    };
    ui.columns(3, |cols| {
        for (i, title) in [tr("Spectral"), tr("Granular"), tr("Filter")]
            .into_iter()
            .enumerate()
        {
            let ui = &mut cols[i];
            ui.label(title);
            let (rect, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), 64.0), Sense::hover());
            if i < 2 {
                widgets::daw_phosphor_scope(ui.painter(), rect, &curves[i]);
            } else {
                let db = &curves[i];
                let g = ui.painter_at(rect);
                g.rect_filled(rect, 6, theme::active_tokens().canvas_bg);
                let plot = rect.shrink(4.0);
                let y_of = |db| egui::remap_clamp(db, -30.0..=12.0, plot.bottom()..=plot.top());
                g.hline(plot.x_range(), y_of(0.0), theme::BORDER_STROKE);
                let points = db
                    .iter()
                    .enumerate()
                    .map(|(i, &level)| {
                        egui::pos2(
                            egui::lerp(plot.x_range(), i as f32 / (db.len() - 1) as f32),
                            y_of(level),
                        )
                    })
                    .collect();
                g.add(egui::Shape::line(
                    points,
                    egui::Stroke::new(1.5, theme::ACCENT_VIOLET),
                ));
            }
        }
    });
}

pub(crate) fn alchemist(ui: &mut Ui, editor: &mut Editor, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::Alchemist;
    ui.horizontal(|ui| {
        ui.selectable_value(&mut editor.matrix, false, tr("Sources"));
        ui.selectable_value(&mut editor.matrix, true, tr("Modulation Matrix"));
    });
    if editor.matrix {
        matrix(ui, doc);
        return;
    }
    section(ui, tr("Sources"), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (i, letter) in ["A", "B", "C", "D"].into_iter().enumerate() {
                ui.selectable_value(&mut editor.source, i as u32, trf("Source {}", &[&letter]));
            }
            if ui.button(tr("Load .wt Wavetable…")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .add_filter(tr("Wavetable"), &["wt", "WT"])
                    .pick_file()
                {
                    match std::fs::read(&path) {
                        Ok(bytes) => {
                            match prowave_engine::wt_loader::WavetableData::parse(&bytes) {
                                Ok(wt) => {
                                    let name = path
                                        .file_stem()
                                        .and_then(|s| s.to_str())
                                        .unwrap_or("Wavetable")
                                        .to_string();
                                    let source = editor.source.min(3);
                                    let fingerprint =
                                        prowave_project::WavetableDoc::fingerprint_frames(
                                            &wt.frames,
                                        );
                                    doc.wavetable = Some(prowave_project::WavetableDoc {
                                        name: name.clone(),
                                        path: Some(path),
                                        sample_count: wt.sample_count as u32,
                                        frames: wt.frames,
                                        selected_frame: 0,
                                        source,
                                        fingerprint,
                                    });
                                    // Route the table through the Sampler element of the
                                    // active Alchemist source, looping it continuously.
                                    set(doc, kind, 277 + source, 1.0);
                                    set(doc, kind, 32_000 + source, 1.0);
                                    set(doc, kind, 32_016 + source, 1.0);
                                    editor.status = Some(trf("Loaded wavetable: {}", &[&name]));
                                }
                                Err(e) => {
                                    editor.status = Some(e.to_string());
                                }
                            }
                        }
                        Err(e) => {
                            editor.status = Some(e.to_string());
                        }
                    }
                }
            }
            if let Some(ref mut wt) = doc.wavetable {
                let frame_count = wt.frames.len().max(1);
                ui.label(trf("{} ({} frames)", &[&wt.name, &frame_count.to_string()]));
                if frame_count > 1 {
                    let mut frame_idx = wt.selected_frame.min(frame_count - 1);
                    if ui
                        .add(
                            egui::DragValue::new(&mut frame_idx)
                                .range(0..=frame_count - 1)
                                .prefix("Frame "),
                        )
                        .changed()
                    {
                        wt.selected_frame = frame_idx;
                        let pos = frame_idx as f32 / (frame_count - 1) as f32;
                        set(doc, kind, 35 + editor.source, pos);
                    }
                }
            }
        });
        let n = editor.source;
        capture_scopes(ui);
        ui.horizontal_wrapped(|ui| {
            for (id, label) in [
                (277, tr("Enabled")),
                (297, tr("Virtual Analog")),
                (293, tr("Additive")),
                (309, tr("Spectral")),
                (313, tr("Granular")),
            ] {
                knob(ui, doc, kind, id + n, label);
            }
        });
        knobs(
            ui,
            doc,
            kind,
            &[
                (19 + n, tr("Volume")),
                (23 + n, tr("Pan")),
                (27 + n, tr("Transpose")),
                (301 + n, tr("Waveform")),
                (35 + n, tr("Position")),
                (39 + n, tr("Speed")),
                (47 + n, tr("Grain Density")),
                (51 + n, tr("Cutoff")),
                (55 + n, tr("Resonance")),
            ],
        );
    });
    // With room in the window, Performance and Envelope share one row so the editor
    // opens fully fitted; a narrow window stacks them and falls back to scrolling.
    let gap = ui.spacing().item_spacing.x;
    if ui.available_width() >= 700.0 {
        let half = (ui.available_width() - gap) / 2.0;
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.set_width(half);
                section(ui, tr("Performance"), |ui| performance_section(ui, doc));
            });
            ui.vertical(|ui| {
                ui.set_width(half);
                section(ui, tr("Envelope"), |ui| envelope_section(ui, doc));
            });
        });
    } else {
        section(ui, tr("Performance"), |ui| performance_section(ui, doc));
        section(ui, tr("Envelope"), |ui| envelope_section(ui, doc));
    }
}

/// The X/Y morph pads and the 8 macro knobs, as the Alchemist's Performance section.
fn performance_section(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::Alchemist;
    let gap = ui.spacing().item_spacing.x;
    let pad_width = ((ui.available_width() - gap) / 2.0).clamp(74.0, 230.0);
    let pad_height = if compact(ui) { 74.0 } else { 104.0 };
    ui.horizontal(|ui| {
        for (i, color) in [theme::accent(), theme::ACCENT_VIOLET]
            .into_iter()
            .enumerate()
        {
            let x_id = 9 + i as u32 * 2;
            ui.vertical(|ui| {
                ui.label(trf("X/Y Pad {}", &[&(i + 1)]));
                xy(
                    ui,
                    doc,
                    kind,
                    x_id,
                    x_id + 1,
                    color,
                    vec2(pad_width, pad_height),
                    ["X", "Y"],
                );
            });
        }
    });
    ui.horizontal_wrapped(|ui| {
        for id in 1..=8 {
            knob(ui, doc, kind, id, &trf("Macro {}", &[&id]));
        }
    });
}

/// The amp/filter envelope knobs, as the Alchemist's Envelope section.
fn envelope_section(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    knobs(
        ui,
        doc,
        Kind::Alchemist,
        &[
            (13, tr("Attack")),
            (14, tr("Decay")),
            (15, tr("Sustain")),
            (16, tr("Release")),
            (85, tr("Cutoff")),
            (86, tr("Resonance")),
            (99, tr("Volume")),
        ],
    );
}

#[allow(clippy::too_many_arguments)]
fn xy(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    x_id: u32,
    y_id: u32,
    color: egui::Color32,
    size: egui::Vec2,
    labels: [&str; 2],
) {
    let (rect, response) = ui.allocate_exact_size(size, Sense::hover());
    let (mut x, mut y) = (value(doc, kind, x_id), value(doc, kind, y_id));
    if widgets::daw_xy_pad(
        ui,
        rect,
        response.id.with("xy"),
        &mut x,
        &mut y,
        labels[0],
        labels[1],
        color,
    ) {
        set(doc, kind, x_id, x);
        set(doc, kind, y_id, y);
    }
}

fn matrix(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::Alchemist;
    let mut targets = vec![
        (85.0, tr("Cutoff").to_owned()),
        (86.0, tr("Resonance").to_owned()),
        (94.0, tr("Volume").to_owned()),
    ];
    for (i, letter) in ["A", "B", "C", "D"].into_iter().enumerate() {
        for (id, label) in [
            (19, tr("Volume")),
            (27, tr("Transpose")),
            (35, tr("Position")),
            (51, tr("Cutoff")),
        ] {
            targets.push(((id + i) as f32, format!("{letter} · {label}")));
        }
    }
    let mut sources = vec![
        (
            instrument::mod_source(instrument::MOD_NOTE, 0),
            tr("Velocity").to_owned(),
        ),
        (
            instrument::mod_source(instrument::MOD_NOTE, 1),
            tr("Key Follow").to_owned(),
        ),
        (
            instrument::mod_source(instrument::MOD_MIDI, 1),
            tr("Mod Wheel").to_owned(),
        ),
        (
            instrument::mod_source(instrument::MOD_ENVELOPE, 0),
            tr("Envelope").to_owned(),
        ),
    ];
    for i in 0..8 {
        sources.push((
            instrument::mod_source(instrument::MOD_PERFORMANCE, i),
            trf("Macro {}", &[&(i + 1)]),
        ));
    }
    for i in 0..4 {
        let axis = ["X", "Y"][i % 2];
        sources.push((
            instrument::mod_source(instrument::MOD_PERFORMANCE, 8 + i),
            format!("{} · {axis}", trf("X/Y Pad {}", &[&(i / 2 + 1)])),
        ));
        sources.push((
            instrument::mod_source(instrument::MOD_LFO, i),
            trf("LFO {}", &[&(i + 1)]),
        ));
    }
    section(ui, tr("Modulation Matrix"), |ui| {
        let mut empty = None;
        egui::Grid::new("studio-modulation")
            .num_columns(5)
            .striped(true)
            .show(ui, |ui| {
                for label in [
                    tr("Enabled"),
                    tr("Source"),
                    tr("Destination"),
                    tr("Depth"),
                    "",
                ] {
                    ui.label(label);
                }
                ui.end_row();
                for i in 0..instrument::MOD_ROUTES {
                    let [target, source, on, depth] = instrument::mod_route(i);
                    if [target, source, on, depth]
                        .into_iter()
                        .all(|id| !doc.params.contains_key(&id))
                    {
                        empty = empty.or(Some(i));
                        continue;
                    }
                    let mut active = value(doc, kind, on) >= 0.5;
                    if ui.checkbox(&mut active, "").changed() {
                        set(doc, kind, on, u8::from(active) as f32);
                    }
                    route_choice(ui, doc, source, &sources);
                    route_choice(ui, doc, target, &targets);
                    let mut amount = value(doc, kind, depth);
                    if ui
                        .add(
                            egui::DragValue::new(&mut amount)
                                .range(-1.0..=1.0)
                                .speed(0.01),
                        )
                        .changed()
                    {
                        set(doc, kind, depth, amount);
                    }
                    if ui.button(tr("Remove")).clicked() {
                        for id in instrument::mod_route_params(i) {
                            doc.params.remove(&id);
                        }
                    }
                    ui.end_row();
                }
            });
        if let Some(i) = empty {
            if ui.button(tr("Add Route")).clicked() {
                let [target, source, on, depth] = instrument::mod_route(i);
                set(doc, kind, target, targets[0].0);
                set(doc, kind, source, sources[0].0);
                set(doc, kind, on, 1.0);
                set(doc, kind, depth, 0.25);
            }
        }
        knobs(
            ui,
            doc,
            kind,
            &[
                (100, &trf("LFO {}", &[&1])),
                (101, &trf("LFO {}", &[&2])),
                (102, &trf("LFO {}", &[&3])),
                (103, &trf("LFO {}", &[&4])),
            ],
        );
    });
}

fn route_choice(ui: &mut Ui, doc: &mut StudioInstrumentDoc, id: u32, options: &[(f32, String)]) {
    let current = value(doc, Kind::Alchemist, id).round();
    let label = options.iter().find(|(v, _)| *v == current).map_or_else(
        || trf("Parameter {}", &[&current]),
        |(_, label)| label.clone(),
    );
    egui::ComboBox::from_id_salt(id)
        .width(116.0)
        .selected_text(label)
        .show_ui(ui, |ui| {
            for (v, label) in options {
                if ui.selectable_label(current == *v, label).clicked() {
                    set(doc, Kind::Alchemist, id, *v);
                }
            }
        });
}

const LID_LABELS: [&str; 4] = ["Open", "Half", "Closed", "Removed"];
const ROOM_LABELS: [&str; 4] = ["Concert Hall", "Studio", "Small Hall", "Dry"];
const PRESET_LABELS: [&str; 4] = [
    "Studio Grand",
    "Concert Grand",
    "Vintage Upright",
    "Studio Grand Mono",
];

/// Loads one of the four compact starting presets into the document. The preset id stays
/// stored so the header shows the current character; the upright and mono presets also set
/// their characterful parameter overrides, while the underlying model presets carry the rest.
pub(crate) fn apply_physical_preset(doc: &mut StudioInstrumentDoc, index: usize) {
    let kind = Kind::PhysicalPiano;
    doc.params.clear();
    if index == 0 {
        return;
    }
    set(doc, kind, piano::PRESET, index as f32);
    match index {
        2 => {
            set(doc, kind, piano::UNA_CORDA_SHIFT, 0.0);
            set(doc, kind, piano::HALF_BLOW, 25.0);
            set(doc, kind, piano::REPETITION_TIME, 0.08);
            set(doc, kind, piano::ROOM, 2.0);
        }
        3 => {
            set(doc, kind, piano::MIC_A_ON, 0.0);
            set(doc, kind, piano::MIC_B_ON, 0.0);
            set(doc, kind, piano::MIC_C_ON, 1.0);
        }
        _ => {}
    }
}

fn physical_piano(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    pedals: [u8; 3],
    capture_details: bool,
    bypass: &mut bool,
) -> Option<(u8, u8)> {
    let kind = Kind::PhysicalPiano;
    let mode_id = ui.scope_id().with("physical-piano-details");
    let mut details: bool = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_insert_with(mode_id, || capture_details));

    let accent = PIANO_BLUE;
    let accent_dim = PIANO_BLUE_ACTIVE;
    let panel_dark = egui::Color32::from_rgb(0x16, 0x20, 0x36);
    let border = egui::Color32::from_rgb(0x2d, 0x41, 0x6a);
    let text_hi = PIANO_TEXT;
    let muted = PIANO_MUTED;

    ui.horizontal_wrapped(|ui| {
        // Integrated single top header bar: Bypass | Reset | Preset | Main/Details | Quality.
        let bypass_btn = egui::Button::new(
            RichText::new(tr("Bypass"))
                .small()
                .color(if *bypass { text_hi } else { muted }),
        )
        .fill(if *bypass { accent_dim } else { panel_dark })
        .stroke(Stroke::new(1.0, if *bypass { accent } else { border }))
        .min_size(vec2(54.0, 22.0));
        if ui.add(bypass_btn).clicked() {
            *bypass = !*bypass;
        }
        let reset_btn = egui::Button::new(RichText::new(tr("Reset")).small().color(text_hi))
            .fill(panel_dark)
            .stroke(Stroke::new(1.0, border))
            .min_size(vec2(48.0, 22.0));
        if ui.add(reset_btn).clicked() {
            doc.params.clear();
        }
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Instrument Preset")).small().color(muted));
        let current = value(doc, kind, piano::PRESET).round() as usize;
        ui.scope(|ui| {
            let v = ui.visuals_mut();
            v.widgets.inactive.bg_fill = panel_dark;
            v.widgets.inactive.weak_bg_fill = panel_dark;
            v.widgets.inactive.fg_stroke = Stroke::new(1.0, text_hi);
            v.widgets.hovered.bg_fill = egui::Color32::from_rgb(0x1f, 0x2d, 0x4d);
            v.widgets.hovered.weak_bg_fill = egui::Color32::from_rgb(0x1f, 0x2d, 0x4d);
            v.widgets.hovered.fg_stroke = Stroke::new(1.0, accent);
            v.selection.bg_fill = accent_dim;
            v.selection.stroke = Stroke::new(1.0, accent);
            egui::ComboBox::from_id_salt(ui.scope_id().with("physical-preset"))
                .selected_text(
                    RichText::new(tr(PRESET_LABELS
                        .get(current)
                        .copied()
                        .unwrap_or("Studio Grand")))
                    .color(text_hi),
                )
                .show_ui(ui, |ui| {
                    for (i, label) in PRESET_LABELS.iter().enumerate() {
                        if ui.selectable_label(current == i, tr(label)).clicked() {
                            apply_physical_preset(doc, i);
                        }
                    }
                });
        });
        ui.add_space(6.0);
        ui.menu_button(
            RichText::new(tr("Presets")).small().color(text_hi),
            |ui| {
                ui.set_min_width(180.0);
                if let Some(dir) = crate::plugin_presets::presets_dir(kind.id()) {
                    if ui.button(tr("Save Preset")).clicked() {
                        let name = PRESET_LABELS
                            .get(current)
                            .copied()
                            .unwrap_or("Piano Preset");
                        let existing = crate::plugin_presets::list_presets(&dir).len();
                        let preset_name = format!("{name} {}", existing + 1);
                        let params: std::collections::BTreeMap<String, f32> = doc
                            .params
                            .iter()
                            .map(|(&k, &v)| (k.to_string(), v))
                            .collect();
                        let preset =
                            crate::plugin_presets::PluginPreset::new(kind.id(), preset_name, params);
                        let _ = crate::plugin_presets::save_preset(&dir, &preset);
                        ui.close();
                    }
                    ui.separator();
                    let list = crate::plugin_presets::list_presets(&dir);
                    if list.is_empty() {
                        ui.label(RichText::new(tr("No saved presets")).small().color(muted));
                    } else {
                        egui::ScrollArea::vertical()
                            .max_height(260.0)
                            .show(ui, |ui| {
                                for (stem, path) in list {
                                    if ui.button(stem).clicked() {
                                        if let Ok(loaded) =
                                            crate::plugin_presets::load_preset(&path)
                                        {
                                            if loaded.plugin_id == kind.id() {
                                                doc.params = loaded
                                                    .params
                                                    .into_iter()
                                                    .filter_map(|(k, v)| k.parse::<u32>().ok().map(|id| (id, v)))
                                                    .collect();
                                            }
                                        }
                                        ui.close();
                                    }
                                }
                            });
                    }
                }
            },
        );
        ui.add_space(6.0);
        for (is_det, lbl) in [(false, tr("Main")), (true, tr("Details"))] {
            let active = details == is_det;
            let btn = egui::Button::new(
                RichText::new(lbl)
                    .small()
                    .color(if active { text_hi } else { muted }),
            )
            .fill(if active { accent_dim } else { panel_dark })
            .stroke(Stroke::new(1.0, if active { accent } else { border }))
            .min_size(vec2(54.0, 22.0));
            if ui.add(btn).clicked() {
                details = is_det;
            }
        }
        ui.add_space(6.0);
        ui.label(RichText::new(tr("Quality")).small().color(muted));
        let quality = value(doc, kind, piano::QUALITY).round() as i32;
        for (i, label) in ["Light", "Balanced", "Full"].iter().enumerate() {
            let active = quality == i as i32;
            let btn = egui::Button::new(
                RichText::new(tr(label))
                    .small()
                    .color(if active { text_hi } else { muted }),
            )
            .fill(if active { accent_dim } else { panel_dark })
            .stroke(Stroke::new(1.0, if active { accent } else { border }))
            .min_size(vec2(54.0, 22.0));
            if ui.add(btn).clicked() {
                set(doc, kind, piano::QUALITY, i as f32);
            }
        }
    });
    ui.ctx().data_mut(|d| d.insert_temp(mode_id, details));
    ui.add_space(4.0);
    if details {
        physical_details(ui, doc);
        None
    } else {
        physical_main(ui, doc, pedals)
    }
}

// ---------------------------------------------------------------------------
// Pickup Clav — 1:1 warm walnut woodgrain + dark leatherette + ivory hardware
// Theme-independent by explicit request.
// ---------------------------------------------------------------------------

const CLAV_WOOD_BG: egui::Color32 = egui::Color32::from_rgb(0xb8, 0x77, 0x42);
const CLAV_INK: egui::Color32 = egui::Color32::from_rgb(0x27, 0x1a, 0x10);
const CLAV_INK_SOFT: egui::Color32 = egui::Color32::from_rgb(0x3a, 0x26, 0x16);
const CLAV_AMBER: egui::Color32 = egui::Color32::from_rgb(0xf4, 0x9b, 0x26);
const CLAV_AMBER_DIM: egui::Color32 = egui::Color32::from_rgb(0x52, 0x3b, 0x24);
const CLAV_IVORY: egui::Color32 = egui::Color32::from_rgb(0xeb, 0xe7, 0xde);
const CLAV_IVORY_HI: egui::Color32 = egui::Color32::from_rgb(0xf8, 0xf5, 0xef);
const CLAV_IVORY_SHADE: egui::Color32 = egui::Color32::from_rgb(0xc3, 0xbe, 0xb3);
const CLAV_IVORY_RIM: egui::Color32 = egui::Color32::from_rgb(0x88, 0x82, 0x76);

fn clav_wood_texture(ctx: &Context) -> egui::TextureHandle {
    let key = egui::Id::unique("clav-walnut-wood-tex-v1");
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return tex;
    }
    let w = 512usize;
    let h = 256usize;
    let mut pixels = vec![0u8; w * h * 4];
    for y in 0..h {
        let yf = y as f32 / h as f32;
        // Gentle horizontal board tone shift (warmer honey mid, slightly deeper walnut edges).
        let board_shade = 1.0 - 0.10 * ((yf - 0.48) * 2.0).powi(2);
        for x in 0..w {
            let xf = x as f32 / w as f32;
            // Multi-octave wavy horizontal woodgrain.
            let warp = (xf * 5.2 + yf * 2.0).sin() * 0.018
                + (xf * 11.7 - yf * 3.1).sin() * 0.008;
            let g1 = ((yf + warp) * 78.0).sin();
            let g2 = ((yf + warp * 1.4) * 195.0 + (xf * 7.0).sin() * 0.8).sin();
            let g3 = ((yf * 420.0 + xf * 13.0).sin()) * 0.5;
            // Deterministic fine fiber hash.
            let hval = (x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263)))
                .wrapping_mul(1274126177);
            let grain_noise = (((hval >> 20) & 0xff) as f32 / 255.0 - 0.5) * 0.055;
            // Subtle darker cathedral patch near upper-left & lower-right.
            let knot_l = ((xf - 0.12).powi(2) * 3.5 + (yf - 0.45).powi(2) * 12.0).exp_neg();
            let shade = (board_shade
                + g1 * 0.058
                + g2 * 0.036
                + g3 * 0.022
                + grain_noise
                - knot_l * 0.11)
                .clamp(0.62, 1.18);
            let r = (CLAV_WOOD_BG.r() as f32 * shade).clamp(0.0, 255.0) as u8;
            let g = (CLAV_WOOD_BG.g() as f32 * (shade * 0.96)).clamp(0.0, 255.0) as u8;
            let b = (CLAV_WOOD_BG.b() as f32 * (shade * 0.90)).clamp(0.0, 255.0) as u8;
            let i = (y * w + x) * 4;
            pixels[i] = r;
            pixels[i + 1] = g;
            pixels[i + 2] = b;
            pixels[i + 3] = 255;
        }
    }
    let color = egui::ColorImage::from_rgba_unmultiplied([w, h], &pixels);
    let tex = ctx.load_texture("clav-walnut-wood", color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    tex
}

trait ExpNeg {
    fn exp_neg(self) -> Self;
}
impl ExpNeg for f32 {
    fn exp_neg(self) -> Self {
        (-self).exp()
    }
}

fn draw_power_glyph(painter: &egui::Painter, center: Pos2, r: f32, color: egui::Color32, width: f32) {
    let steps = 20;
    let start = -std::f32::consts::FRAC_PI_2 + 0.52;
    let end = std::f32::consts::FRAC_PI_2 * 3.0 - 0.52;
    let pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let t = i as f32 / steps as f32;
            let a = start + (end - start) * t;
            pos2(center.x + a.cos() * r, center.y + a.sin() * r)
        })
        .collect();
    painter.add(egui::Shape::line(pts, Stroke::new(width, color)));
    painter.line_segment(
        [pos2(center.x, center.y - r * 1.18), pos2(center.x, center.y - r * 0.05)],
        Stroke::new(width, color),
    );
}

fn clav_amber_power_btn(ui: &mut Ui, id: egui::Id, center: Pos2, radius: f32, on: bool) -> bool {
    let rect = Rect::from_center_size(center, vec2(radius * 2.4, radius * 2.4));
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    let p = ui.painter();
    // Outer dark recessed bezel + soft shadow.
    p.circle_filled(pos2(center.x, center.y + 1.5), radius + 2.5, egui::Color32::from_rgba_unmultiplied(0, 0, 0, 125));
    p.circle_filled(center, radius + 1.8, egui::Color32::from_rgb(0x1f, 0x16, 0x0e));
    if on {
        p.circle_filled(center, radius + 4.5, CLAV_AMBER.gamma_multiply(0.16));
        p.circle_filled(center, radius, egui::Color32::from_rgb(0xd4, 0x7c, 0x18));
        p.circle_filled(pos2(center.x, center.y - radius * 0.14), radius * 0.80, CLAV_AMBER);
        p.circle_stroke(center, radius, Stroke::new(1.0, egui::Color32::from_rgb(0x88, 0x4b, 0x0e)));
        draw_power_glyph(p, center, radius * 0.44, egui::Color32::from_rgb(0x2c, 0x18, 0x06), 1.6);
    } else {
        p.circle_filled(center, radius, CLAV_AMBER_DIM);
        p.circle_filled(pos2(center.x, center.y - radius * 0.12), radius * 0.78, egui::Color32::from_rgb(0x6b, 0x4e, 0x32));
        p.circle_stroke(center, radius, Stroke::new(1.0, egui::Color32::from_rgb(0x2a, 0x1d, 0x12)));
        draw_power_glyph(p, center, radius * 0.44, egui::Color32::from_rgb(0x1e, 0x14, 0x0c), 1.5);
    }
    if resp.hovered() {
        p.circle_stroke(center, radius + 1.2, Stroke::new(1.0, CLAV_IVORY_HI.gamma_multiply(0.55)));
    }
    resp.clicked()
}

fn clav_ivory_knob(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    id: u32,
    center: Pos2,
    radius: f32,
    label: &str,
    show_arc: bool,
) {
    let Some(param) = kind.parameter(id) else {
        return;
    };
    let current = value(doc, kind, id);
    let mut norm = ((current - param.min) / (param.max - param.min).max(1e-6)).clamp(0.0, 1.0);
    let hit = Rect::from_center_size(center, vec2(radius * 2.5, radius * 2.5));
    let resp = ui
        .interact(hit, ui.scope_id().with(("clav-knob", id)), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical);
    if resp.double_clicked() {
        set(doc, kind, id, param.default);
        norm = ((param.default - param.min) / (param.max - param.min).max(1e-6)).clamp(0.0, 1.0);
    } else if resp.dragged() {
        let sens = if ui.input(|i| i.modifiers.shift) { 0.0018 } else { 0.0058 };
        norm = (norm - resp.drag_delta().y * sens).clamp(0.0, 1.0);
        set(doc, kind, id, param.min + norm * (param.max - param.min));
    }
    let p = ui.painter();
    // Label engraved above knob.
    p.text(
        pos2(center.x, center.y - radius - 14.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(10.0),
        CLAV_INK,
    );
    // Optional open dark arc above (used on VOLUME knob like the reference).
    let a_start = std::f32::consts::PI * 0.78;
    let a_sweep = std::f32::consts::PI * 1.44;
    if show_arc {
        // Thick tapered dark open arc above the VOLUME knob matching the hardware faceplate.
        let steps = 28;
        let arc_r = radius + 6.5;
        let top_start = std::f32::consts::PI * 1.12;
        let top_sweep = std::f32::consts::PI * 0.76;
        let pts: Vec<Pos2> = (0..=steps)
            .map(|i| {
                let t = i as f32 / steps as f32;
                let a = top_start + top_sweep * t;
                pos2(center.x + a.cos() * arc_r, center.y + a.sin() * arc_r)
            })
            .collect();
        p.add(egui::Shape::line(pts, Stroke::new(3.2, egui::Color32::from_rgb(0x1f, 0x16, 0x0e))));
    } else {
        // Engraved 11 radial dark tick marks around the knob.
        for i in 0..11 {
            let t = i as f32 / 10.0;
            let a = a_start + a_sweep * t;
            let r0 = radius + 4.0;
            let r1 = radius + if i % 5 == 0 { 8.5 } else { 6.8 };
            p.line_segment(
                [
                    pos2(center.x + a.cos() * r0, center.y + a.sin() * r0),
                    pos2(center.x + a.cos() * r1, center.y + a.sin() * r1),
                ],
                Stroke::new(1.2, CLAV_INK.gamma_multiply(0.84)),
            );
        }
    }
    // Soft cast drop shadow down-right.
    p.circle_filled(
        pos2(center.x + 1.5, center.y + 4.0),
        radius + 1.0,
        egui::Color32::from_rgba_unmultiplied(15, 10, 4, 120),
    );
    // Outer metallic/ivory skirt.
    p.circle_filled(center, radius, CLAV_IVORY_SHADE);
    p.circle_stroke(center, radius, Stroke::new(1.0, CLAV_IVORY_RIM));
    // Concave cream face highlight.
    p.circle_filled(pos2(center.x - 0.5, center.y - 1.0), radius * 0.88, CLAV_IVORY);
    p.circle_filled(
        pos2(center.x - radius * 0.14, center.y - radius * 0.16),
        radius * 0.66,
        CLAV_IVORY_HI,
    );
    p.circle_stroke(center, radius * 0.86, Stroke::new(0.8, CLAV_IVORY_HI.gamma_multiply(0.65)));
    // Recessed circular dimple indicator.
    let angle = a_start + a_sweep * norm;
    let dimple = pos2(
        center.x + angle.cos() * (radius * 0.62),
        center.y + angle.sin() * (radius * 0.62),
    );
    p.circle_filled(dimple, (radius * 0.115).max(2.2), egui::Color32::from_rgb(0x6e, 0x6a, 0x62));
    p.circle_filled(
        pos2(dimple.x + 0.5, dimple.y + 0.5),
        (radius * 0.08).max(1.5),
        egui::Color32::from_rgb(0x9b, 0x97, 0x8e),
    );
    if resp.hovered() || resp.dragged() {
        let unit = match param.unit {
            Unit::Db => " dB",
            Unit::Hz => " Hz",
            Unit::Ms => " ms",
            Unit::Seconds => " s",
            Unit::Percent => "%",
            _ => "",
        };
        resp.on_hover_text(format!("{label}: {current:.1}{unit}"));
    }
}

fn draw_clav_dropdown_pill(
    ui: &mut Ui,
    id: egui::Id,
    rect: Rect,
    selected: &str,
    options: &[&str],
    cur_idx: usize,
) -> Option<usize> {
    let mut picked = None;
    let p = ui.painter();
    p.rect_filled(rect, rect.height() * 0.5, egui::Color32::from_rgb(0x9f, 0x67, 0x37));
    p.rect_stroke(
        rect,
        rect.height() * 0.5,
        Stroke::new(1.0, egui::Color32::from_rgb(0x52, 0x33, 0x18)),
        StrokeKind::Inside,
    );
    p.text(
        rect.center(),
        Align2::CENTER_CENTER,
        selected,
        FontId::proportional(9.5),
        CLAV_INK,
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
        let resp = ui
            .interact(rect, id, Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::from_toggle_button_response(&resp).show(|ui| {
            for (i, label) in options.iter().enumerate() {
                if ui.selectable_label(cur_idx == i, *label).clicked() {
                    picked = Some(i);
                }
            }
        });
    });
    picked
}

fn draw_clav_note_sync_btn(ui: &mut Ui, id: egui::Id, center: Pos2, on: bool) -> bool {
    let r = 8.5;
    let rect = Rect::from_center_size(center, vec2(22.0, 22.0));
    let resp = ui
        .interact(rect, id, Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("Sync"));
    let p = ui.painter();
    p.circle_filled(pos2(center.x, center.y + 1.5), r + 0.5, egui::Color32::from_rgba_unmultiplied(0, 0, 0, 100));
    p.circle_filled(center, r, if on { CLAV_AMBER } else { CLAV_IVORY });
    p.circle_stroke(center, r, Stroke::new(1.0, if on { egui::Color32::from_rgb(0x7e, 0x45, 0x0c) } else { CLAV_IVORY_RIM }));
    // Crisp vector beamed eighth note.
    let col = CLAV_INK;
    p.circle_filled(pos2(center.x - 1.5, center.y + 2.8), 2.1, col);
    p.line_segment([pos2(center.x + 0.3, center.y + 2.6), pos2(center.x + 0.3, center.y - 4.0)], Stroke::new(1.3, col));
    p.line_segment([pos2(center.x + 0.3, center.y - 4.0), pos2(center.x + 3.6, center.y - 2.3)], Stroke::new(1.5, col));
    resp.clicked()
}

fn draw_rotated_label(painter: &egui::Painter, center: Pos2, text: &str, font: FontId, color: egui::Color32) {
    let galley = painter.layout_no_wrap(text.to_owned(), font, color);
    let size = galley.size();
    // Rotating by -FRAC_PI_2 maps local (+x, +y) to screen (+y, -x).
    let pos = pos2(center.x - size.y * 0.5, center.y + size.x * 0.5);
    painter.add(egui::Shape::Text(egui::epaint::TextShape {
        pos,
        galley,
        underline: Stroke::NONE,
        fallback_color: color,
        override_text_color: None,
        opacity_factor: 1.0,
        angle: -std::f32::consts::FRAC_PI_2,
    }));
}

fn pickup_clav(ui: &mut Ui, doc: &mut StudioInstrumentDoc, bypass: &mut bool) {
    let kind = Kind::Clav;
    let tab_id = ui.scope_id().with("pickup-clav-tab");
    let mut tab: u8 = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_insert_with(tab_id, || 0u8));

    const CLAV_MODELS: &[&str] = &[
        "Bell", "Classic 1", "Classic 2", "Dulcimer", "Funk", "Harpsi 1", "Harpsi 2",
        "Mellow", "Plectrum 1", "Plectrum 2", "Sitar", "Worn 1", "Worn 2", "Wood",
    ];
    const WAH_MODES: &[&str] = &[
        "Classic Wah", "Retro Wah", "Modern Wah", "Opto Wah 1",
        "Opto Wah 2", "Resonant LP", "Resonant HP", "Peak",
    ];
    const MOD_MODES: &[&str] = &["Phaser", "Flanger", "Chorus"];
    const ORDERS: &[&str] = &[
        "Dist-Mod-Wah", "Dist-Wah-Mod", "Mod-Dist-Wah",
        "Mod-Wah-Dist", "Wah-Dist-Mod", "Wah-Mod-Dist",
    ];

    let total_w = ui.available_width().max(720.0);
    let total_h = 492.0;
    let (frame_rect, _) = ui.allocate_exact_size(vec2(total_w, total_h), Sense::hover());
    let p = ui.painter().clone();

    // Outer dark leatherette bezel.
    p.rect_filled(frame_rect, 4.0, egui::Color32::from_rgb(0x1b, 0x1a, 0x19));
    p.rect_stroke(frame_rect, 4.0, Stroke::new(1.0, egui::Color32::from_rgb(0x3a, 0x35, 0x30)), StrokeKind::Inside);

    // Header bar (48px tall): dark brushed top strip with preset badge & ivory tabs.
    let bezel = 6.0;
    let header_rect = Rect::from_min_max(
        pos2(frame_rect.left() + bezel, frame_rect.top() + bezel),
        pos2(frame_rect.right() - bezel, frame_rect.top() + bezel + 46.0),
    );
    p.rect_filled(header_rect, 2.0, egui::Color32::from_rgb(0x25, 0x25, 0x24));
    p.line_segment(
        [header_rect.left_top(), header_rect.right_top()],
        Stroke::new(1.0, egui::Color32::from_rgb(0x45, 0x45, 0x43)),
    );
    p.line_segment(
        [header_rect.left_bottom(), header_rect.right_bottom()],
        Stroke::new(1.5, egui::Color32::from_rgb(0x0c, 0x0b, 0x0a)),
    );

    // Left brushed preset badge ("Classic 1").
    let cur_model = (value(doc, kind, 23).round() as usize).min(CLAV_MODELS.len() - 1);
    let badge_rect = Rect::from_min_size(
        pos2(header_rect.left() + 10.0, header_rect.top() + 7.0),
        vec2(215.0, 32.0),
    );
    p.rect_filled(badge_rect, 4.0, egui::Color32::from_rgb(0x36, 0x36, 0x35));
    p.rect_filled(
        Rect::from_min_max(badge_rect.left_top(), pos2(badge_rect.right(), badge_rect.center().y)),
        egui::CornerRadius { nw: 4, ne: 4, sw: 0, se: 0 },
        egui::Color32::from_rgb(0x43, 0x43, 0x41),
    );
    p.rect_stroke(badge_rect, 4.0, Stroke::new(1.0, egui::Color32::from_rgb(0x14, 0x14, 0x13)), StrokeKind::Inside);
    p.text(
        badge_rect.center(),
        Align2::CENTER_CENTER,
        CLAV_MODELS[cur_model],
        FontId::proportional(17.0),
        egui::Color32::from_rgb(0xdc, 0xd8, 0xd0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(badge_rect), |ui| {
        let resp = ui
            .interact(badge_rect, ui.scope_id().with("clav-model-badge"), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        egui::Popup::from_toggle_button_response(&resp).show(|ui| {
            for (i, label) in CLAV_MODELS.iter().enumerate() {
                if ui.selectable_label(cur_model == i, *label).clicked() {
                    set(doc, kind, 23, i as f32);
                }
            }
        });
    });

    // Integrated Bypass & Reset buttons inside the dark brushed leatherette header bar.
    let mut hx = badge_rect.right() + 12.0;
    for (lbl, is_bypass, active) in [
        (tr("Bypass"), true, *bypass),
        (tr("Reset"), false, false),
    ] {
        let br = Rect::from_min_size(pos2(hx, header_rect.top() + 11.0), vec2(62.0, 24.0));
        let resp = ui
            .interact(br, ui.scope_id().with(("clav-hdr-btn", is_bypass)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            if is_bypass {
                *bypass = !*bypass;
            } else {
                doc.params.clear();
            }
        }
        p.rect_filled(
            br,
            4.0,
            if active {
                egui::Color32::from_rgb(0x5a, 0x3f, 0x22)
            } else if resp.hovered() {
                egui::Color32::from_rgb(0x3a, 0x39, 0x37)
            } else {
                egui::Color32::from_rgb(0x2f, 0x2f, 0x2d)
            },
        );
        p.rect_stroke(
            br,
            4.0,
            Stroke::new(
                1.0,
                if active {
                    CLAV_AMBER
                } else {
                    egui::Color32::from_rgb(0x4d, 0x4b, 0x47)
                },
            ),
            StrokeKind::Inside,
        );
        p.text(
            br.center(),
            Align2::CENTER_CENTER,
            lbl,
            FontId::proportional(10.0),
            if active {
                CLAV_IVORY_HI
            } else {
                egui::Color32::from_rgb(0xc8, 0xc3, 0xba)
            },
        );
        hx += 70.0;
    }

    // Right raised ivory segmented tabs: MAIN | EFFECTS | DETAILS.
    let tabs_w = 246.0;
    let tabs_rect = Rect::from_min_size(
        pos2(header_rect.right() - tabs_w - 14.0, header_rect.top() + 10.0),
        vec2(tabs_w, 26.0),
    );
    p.rect_filled(tabs_rect, 4.0, egui::Color32::from_rgb(0x12, 0x12, 0x11));
    let seg_w = tabs_w / 3.0;
    for (idx, lbl) in [(0u8, "MAIN"), (1u8, "EFFECTS"), (2u8, "DETAILS")] {
        let r = Rect::from_min_size(pos2(tabs_rect.left() + idx as f32 * seg_w, tabs_rect.top()), vec2(seg_w, tabs_rect.height()));
        let active = tab == idx;
        let fill = if active { egui::Color32::from_rgb(0xb2, 0xac, 0xa2) } else { CLAV_IVORY_HI };
        let cr = egui::CornerRadius {
            nw: if idx == 0 { 4 } else { 0 },
            sw: if idx == 0 { 4 } else { 0 },
            ne: if idx == 2 { 4 } else { 0 },
            se: if idx == 2 { 4 } else { 0 },
        };
        p.rect_filled(r.shrink(0.5), cr, fill);
        p.rect_stroke(r, cr, Stroke::new(1.0, egui::Color32::from_rgb(0x64, 0x60, 0x58)), StrokeKind::Inside);
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            lbl,
            FontId::proportional(10.0),
            egui::Color32::from_rgb(0x22, 0x1d, 0x17),
        );
        if ui
            .interact(r, ui.scope_id().with(("clav-tab", idx)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .clicked()
        {
            tab = idx;
        }
    }
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));

    // Main warm walnut/maple woodgrain faceplate.
    let wood_rect = Rect::from_min_max(
        pos2(frame_rect.left() + bezel, header_rect.bottom()),
        pos2(frame_rect.right() - bezel, frame_rect.bottom() - bezel),
    );
    let wood_tex = clav_wood_texture(ui.ctx());
    p.image(
        wood_tex.id(),
        wood_rect,
        Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
        egui::Color32::WHITE,
    );
    // Top warm specular bevel + bottom dark edge shadow.
    p.line_segment(
        [pos2(wood_rect.left(), wood_rect.top() + 0.5), pos2(wood_rect.right(), wood_rect.top() + 0.5)],
        Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 220, 175, 80)),
    );
    p.rect_stroke(wood_rect, 0.0, Stroke::new(1.0, egui::Color32::from_rgb(0x3a, 0x22, 0x10)), StrokeKind::Inside);

    if tab == 2 {
        // Details tab styled in the exact same walnut & ivory hardware palette.
        let top_y = wood_rect.top() + 34.0;
        p.text(pos2(wood_rect.left() + 26.0, top_y - 12.0), Align2::LEFT_CENTER, tr("String & Pickup Modeling"), FontId::proportional(11.0), CLAV_INK);
        let row1: [(u32, &str); 8] = [
            (5, tr("Decay")), (6, tr("Release")), (8, tr("Stiffness")), (31, tr("Brilliance")),
            (10, tr("Click Intensity")), (9, tr("Velocity Sensitivity")), (46, tr("Inharmonicity")), (51, tr("Warmth")),
        ];
        let step_x = (wood_rect.width() - 60.0) / 4.0;
        for (i, (pid, lbl)) in row1.iter().enumerate() {
            let cx = wood_rect.left() + 30.0 + step_x * ((i % 4) as f32 + 0.5);
            let cy = wood_rect.top() + 86.0 + (i / 4) as f32 * 102.0;
            clav_ivory_knob(ui, doc, kind, *pid, pos2(cx, cy), 22.0, lbl, false);
        }
        let div_y = wood_rect.top() + 244.0;
        p.line_segment([pos2(wood_rect.left() + 18.0, div_y), pos2(wood_rect.right() - 18.0, div_y)], Stroke::new(1.0, CLAV_INK.gamma_multiply(0.45)));
        p.text(pos2(wood_rect.left() + 26.0, div_y + 18.0), Align2::LEFT_CENTER, tr("Pickup Geometry"), FontId::proportional(11.0), CLAV_INK);
        let row2: [(u32, &str); 7] = [
            (24, tr("Upper Pos")), (25, tr("Upper Angle")), (26, tr("Lower Pos")), (27, tr("Lower Angle")),
            (28, tr("Key Spread")), (29, tr("Pickup Spread")), (49, tr("Tune")),
        ];
        for (i, (pid, lbl)) in row2.iter().enumerate() {
            let cx = wood_rect.left() + 30.0 + step_x * ((i % 4) as f32 + 0.5);
            let cy = div_y + 68.0 + (i / 4) as f32 * 96.0;
            clav_ivory_knob(ui, doc, kind, *pid, pos2(cx, cy), 20.0, lbl, false);
        }
        return;
    }

    // Upper FX Deck: master glowing amber power button + 4 beveled module boxes.
    let deck_top = wood_rect.top() + 10.0;
    let deck_bot = wood_rect.top() + 262.0;
    let fx_master = value(doc, kind, 33) >= 0.5;
    let master_c = pos2(wood_rect.left() + 42.0, deck_top + 28.0);
    if clav_amber_power_btn(ui, ui.scope_id().with("clav-fx-master"), master_c, 12.5, fx_master) {
        set(doc, kind, 33, if fx_master { 0.0 } else { 1.0 });
    }
    p.text(
        pos2(master_c.x, master_c.y + 26.0),
        Align2::CENTER_CENTER,
        tr("FX"),
        FontId::proportional(9.5),
        CLAV_INK,
    );
    if tab == 1 {
        let ord = (value(doc, kind, 36).round() as usize).min(ORDERS.len() - 1);
        let ord_r = Rect::from_center_size(pos2(wood_rect.left() + 42.0, deck_top + 96.0), vec2(74.0, 22.0));
        p.text(pos2(ord_r.center().x, ord_r.top() - 9.0), Align2::CENTER_CENTER, tr("Effect Order"), FontId::proportional(8.5), CLAV_INK);
        if let Some(i) = draw_clav_dropdown_pill(ui, ui.scope_id().with("clav-fx-order"), ord_r, ORDERS[ord], ORDERS, ord) {
            set(doc, kind, 36, i as f32);
        }
    }

    let mods_left = wood_rect.left() + 86.0;
    let mods_right = wood_rect.right() - 10.0;
    let mod_w = (mods_right - mods_left) / 4.0;
    let mod_titles = [
        tr("Wah").to_uppercase(),
        tr("Compressor").to_uppercase(),
        tr("Distortion").to_uppercase(),
        tr("Modulation").to_uppercase(),
    ];
    let mod_pwr_ids = [11u32, 34u32, 13u32, 15u32];

    for m in 0..4 {
        let mr = Rect::from_min_max(
            pos2(mods_left + m as f32 * mod_w + 1.0, deck_top),
            pos2(mods_left + (m + 1) as f32 * mod_w - 1.0, deck_bot),
        );
        // Subtle recessed wood panel bevel.
        p.rect_filled(mr, 5.0, egui::Color32::from_rgba_unmultiplied(255, 220, 170, 14));
        p.rect_stroke(mr, 5.0, Stroke::new(1.2, egui::Color32::from_rgb(0x49, 0x2c, 0x16)), StrokeKind::Inside);
        p.rect_stroke(mr.shrink(1.2), 4.0, Stroke::new(0.8, egui::Color32::from_rgba_unmultiplied(255, 224, 184, 58)), StrokeKind::Inside);

        let on = value(doc, kind, mod_pwr_ids[m]) >= 0.5;
        let pc = pos2(mr.left() + 26.0, mr.top() + 26.0);
        if clav_amber_power_btn(ui, ui.scope_id().with(("clav-mod-pwr", m)), pc, 11.5, on) {
            set(doc, kind, mod_pwr_ids[m], if on { 0.0 } else { 1.0 });
        }
        p.text(
            pos2(pc.x + 19.0, pc.y),
            Align2::LEFT_CENTER,
            &mod_titles[m],
            FontId::proportional(13.0),
            CLAV_INK_SOFT,
        );

        let cx = mr.center().x;
        let k1y = mr.top() + 114.0;
        let k2y = mr.top() + 200.0;
        match m {
            0 => {
                // Wah
                let wm = (value(doc, kind, 39).round() as usize).min(WAH_MODES.len() - 1);
                let pill = Rect::from_center_size(pos2(cx, mr.top() + 55.0), vec2(92.0, 18.0));
                if let Some(i) = draw_clav_dropdown_pill(ui, ui.scope_id().with("clav-wah-mode"), pill, WAH_MODES[wm], WAH_MODES, wm) {
                    set(doc, kind, 39, i as f32);
                }
                clav_ivory_knob(ui, doc, kind, 12, pos2(cx, k1y), 23.0, &tr("Range").to_uppercase(), false);
                clav_ivory_knob(ui, doc, kind, 40, pos2(cx, k2y), 23.0, &tr("Envelope").to_uppercase(), false);
            }
            1 => {
                // Compressor
                clav_ivory_knob(ui, doc, kind, 35, pos2(cx, k1y), 23.0, &tr("Ratio").to_uppercase(), false);
            }
            2 => {
                // Distortion
                clav_ivory_knob(ui, doc, kind, 14, pos2(cx, k1y), 23.0, &tr("Gain").to_uppercase(), false);
                clav_ivory_knob(ui, doc, kind, 38, pos2(cx, k2y), 23.0, &tr("Tone").to_uppercase(), false);
            }
            _ => {
                // Modulation
                let mm = (value(doc, kind, 30).round() as usize).min(MOD_MODES.len() - 1);
                let pill = Rect::from_center_size(pos2(cx, mr.top() + 55.0), vec2(84.0, 18.0));
                if let Some(i) = draw_clav_dropdown_pill(ui, ui.scope_id().with("clav-mod-mode"), pill, MOD_MODES[mm], MOD_MODES, mm) {
                    set(doc, kind, 30, i as f32);
                }
                clav_ivory_knob(ui, doc, kind, 17, pos2(cx, k1y), 23.0, &tr("Intensity").to_uppercase(), false);
                clav_ivory_knob(ui, doc, kind, 16, pos2(cx, k2y), 23.0, &tr("Rate").to_uppercase(), false);
                let sync = value(doc, kind, 32) >= 0.5;
                if draw_clav_note_sync_btn(ui, ui.scope_id().with("clav-mod-sync"), pos2(cx + 38.0, k2y - 31.0), sync) {
                    set(doc, kind, 32, if sync { 0.0 } else { 1.0 });
                }
            }
        }
    }

    // Horizontal beveled wood seam separating FX deck and lower control deck.
    let seam_y = deck_bot + 10.0;
    p.line_segment([pos2(wood_rect.left(), seam_y), pos2(wood_rect.right(), seam_y)], Stroke::new(2.0, egui::Color32::from_rgb(0x3a, 0x20, 0x0d)));
    p.line_segment([pos2(wood_rect.left(), seam_y + 2.0), pos2(wood_rect.right(), seam_y + 2.0)], Stroke::new(1.0, egui::Color32::from_rgba_unmultiplied(255, 224, 180, 70)));

    // Lower deck: FILTER | PICKUP recessed rocker bank, VOLUME knob, DAMPER slim fader.
    let wiring = (value(doc, kind, 0).round() as u8).min(3);
    let is_upper = (wiring & 1) != 0; // A/B
    let is_diff_or_sum = (wiring & 2) != 0; // C/D

    let bank_rect = Rect::from_min_size(pos2(wood_rect.left() + 48.0, seam_y + 42.0), vec2(278.0, 108.0));
    // Etched header lines for FILTER and PICKUP.
    let hy = bank_rect.top() - 14.0;
    p.line_segment([pos2(bank_rect.left() + 8.0, hy), pos2(bank_rect.left() + 68.0, hy)], Stroke::new(1.0, CLAV_INK.gamma_multiply(0.5)));
    p.text(pos2(bank_rect.left() + 96.0, hy), Align2::CENTER_CENTER, tr("Filter").to_uppercase(), FontId::proportional(9.5), CLAV_INK);
    p.line_segment([pos2(bank_rect.left() + 124.0, hy), pos2(bank_rect.left() + 178.0, hy)], Stroke::new(1.0, CLAV_INK.gamma_multiply(0.5)));
    p.line_segment([pos2(bank_rect.left() + 190.0, hy), pos2(bank_rect.left() + 204.0, hy)], Stroke::new(1.0, CLAV_INK.gamma_multiply(0.5)));
    p.text(pos2(bank_rect.left() + 229.0, hy), Align2::CENTER_CENTER, tr("Pickup").to_uppercase(), FontId::proportional(9.5), CLAV_INK);
    p.line_segment([pos2(bank_rect.left() + 254.0, hy), pos2(bank_rect.right() - 8.0, hy)], Stroke::new(1.0, CLAV_INK.gamma_multiply(0.5)));

    // Deep black recessed switch bezel.
    p.rect_filled(bank_rect, 3.0, egui::Color32::from_rgb(0x18, 0x18, 0x17));
    p.rect_stroke(bank_rect, 3.0, Stroke::new(1.5, egui::Color32::from_rgb(0x3a, 0x36, 0x30)), StrokeKind::Inside);
    p.rect_stroke(bank_rect.shrink(3.0), 2.0, Stroke::new(1.0, egui::Color32::from_rgb(0x0b, 0x0b, 0x0a)), StrokeKind::Inside);

    let sw_top = bank_rect.top() + 12.0;
    let sw_h = 84.0;
    let sw_w = 38.0;
    let gap = 4.0;
    let x0 = bank_rect.left() + 14.0;
    for (i, (pid, lbl)) in [
        (1u32, "BRILLIANT"),
        (2u32, "TREBLE"),
        (3u32, "MEDIUM"),
        (4u32, "SOFT"),
    ]
    .into_iter()
    .enumerate()
    {
        let on = value(doc, kind, pid) >= 0.5;
        let r = Rect::from_min_size(pos2(x0 + i as f32 * (sw_w + gap), sw_top), vec2(sw_w, sw_h));
        let resp = ui
            .interact(r, ui.scope_id().with(("clav-rocker", pid)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            set(doc, kind, pid, if on { 0.0 } else { 1.0 });
        }
        // Sculpted 3D ivory vertical rocker.
        p.rect_filled(r, 2.0, if on { CLAV_IVORY_HI } else { CLAV_IVORY_SHADE });
        let top_h = if on { r.height() * 0.72 } else { r.height() * 0.28 };
        p.rect_filled(
            Rect::from_min_size(r.left_top(), vec2(r.width(), top_h)),
            2.0,
            if on { CLAV_IVORY_HI } else { CLAV_IVORY },
        );
        let shade_y = if on { r.bottom() - 10.0 } else { r.top() };
        p.rect_filled(
            Rect::from_min_size(pos2(r.left(), shade_y), vec2(r.width(), 10.0)),
            1.0,
            egui::Color32::from_rgba_unmultiplied(40, 36, 30, if on { 58 } else { 42 }),
        );
        p.rect_stroke(r, 2.0, Stroke::new(1.0, egui::Color32::from_rgb(0x4c, 0x48, 0x42)), StrokeKind::Inside);
        draw_rotated_label(&p, r.center(), lbl, FontId::proportional(9.0), egui::Color32::from_rgb(0x28, 0x24, 0x20));
    }

    // 2 Dual-position pickup rockers: C/D and A/B.
    let px0 = x0 + 4.0 * (sw_w + gap) + 3.0;
    for (j, (top_lbl, bot_lbl, top_on, bit)) in [
        ("D", "C", is_diff_or_sum, 2u8),
        ("B", "A", is_upper, 1u8),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_min_size(pos2(px0 + j as f32 * (sw_w + gap), sw_top), vec2(sw_w, sw_h));
        let resp = ui
            .interact(r, ui.scope_id().with(("clav-pickup", j)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand);
        if resp.clicked() {
            set(doc, kind, 0, f32::from(wiring ^ bit));
        }
        let top_r = Rect::from_min_max(r.left_top(), pos2(r.right(), r.center().y));
        let bot_r = Rect::from_min_max(pos2(r.left(), r.center().y), r.right_bottom());
        p.rect_filled(top_r, egui::CornerRadius { nw: 2, ne: 2, sw: 0, se: 0 }, if top_on { CLAV_IVORY_HI } else { CLAV_IVORY_SHADE });
        p.rect_filled(bot_r, egui::CornerRadius { nw: 0, ne: 0, sw: 2, se: 2 }, if !top_on { CLAV_IVORY_HI } else { CLAV_IVORY_SHADE });
        p.rect_stroke(r, 2.0, Stroke::new(1.0, egui::Color32::from_rgb(0x4c, 0x48, 0x42)), StrokeKind::Inside);
        draw_rotated_label(
            &p,
            top_r.center(),
            top_lbl,
            FontId::proportional(9.5),
            if top_on { CLAV_INK } else { egui::Color32::from_rgb(0x7a, 0x76, 0x70) },
        );
        draw_rotated_label(
            &p,
            bot_r.center(),
            bot_lbl,
            FontId::proportional(9.5),
            if !top_on { CLAV_INK } else { egui::Color32::from_rgb(0x7a, 0x76, 0x70) },
        );
    }

    // Center VOLUME rotary knob with open curved black arc.
    let vol_c = pos2(wood_rect.center().x + 28.0, seam_y + 98.0);
    clav_ivory_knob(ui, doc, kind, 20, vol_c, 28.0, &tr("Volume").to_uppercase(), true);
    let _vol_tip = ui
        .interact(
            Rect::from_center_size(vol_c, vec2(60.0, 60.0)),
            ui.scope_id().with("clav-vol-tip"),
            Sense::hover(),
        )
        .on_hover_text(tr("Master output level (-40 to +12 dB)."));

    // Right DAMPER slim recessed vertical fader slot with elongated ivory pill cap.
    let damper_x = wood_rect.right() - 126.0;
    let damper_top = seam_y + 44.0;
    let damper_h = 104.0;
    let thumb_h = 34.0;
    p.text(pos2(damper_x, damper_top - 16.0), Align2::CENTER_CENTER, "DAMPER", FontId::proportional(9.5), CLAV_INK);
    let slot = Rect::from_center_size(pos2(damper_x, damper_top + damper_h * 0.5), vec2(5.0, damper_h));
    p.rect_filled(slot, 2.5, egui::Color32::from_rgb(0x1f, 0x16, 0x0e));
    p.rect_stroke(slot, 2.5, Stroke::new(0.8, egui::Color32::from_rgba_unmultiplied(255, 224, 180, 50)), StrokeKind::Outside);
    let mut damper = value(doc, kind, 7).clamp(0.0, 1.0);
    let travel_top = slot.top() + thumb_h * 0.5;
    let travel_bot = slot.bottom() - thumb_h * 0.5;
    let hit = Rect::from_center_size(slot.center(), vec2(32.0, damper_h + 10.0));
    let resp = ui
        .interact(hit, ui.scope_id().with("clav-damper"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical);
    if resp.dragged() || resp.clicked() {
        if let Some(pt) = resp.interact_pointer_pos() {
            damper = (1.0 - (pt.y - travel_top) / (travel_bot - travel_top).max(1.0)).clamp(0.0, 1.0);
            set(doc, kind, 7, damper);
        }
    }
    let thumb_y = travel_bot - damper * (travel_bot - travel_top);
    let thumb = Rect::from_center_size(pos2(damper_x, thumb_y), vec2(15.0, thumb_h));
    p.rect_filled(thumb.translate(vec2(1.5, 2.5)), 7.5, egui::Color32::from_rgba_unmultiplied(15, 10, 4, 110));
    p.rect_filled(thumb, 7.5, CLAV_IVORY_SHADE);
    p.rect_filled(thumb.shrink(1.2), 6.5, CLAV_IVORY_HI);
    p.rect_stroke(thumb, 7.5, Stroke::new(1.0, CLAV_IVORY_RIM), StrokeKind::Inside);
}

fn ensemble_synth(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::Ensemble;
    ui.label(
        RichText::new(tr(
            "Polyphonic ensemble synthesizer for pads, strings, brass, and organ textures.",
        ))
        .small()
        .color(theme::TEXT_MUTED),
    );
    ui.add_space(4.0);

    // Quick voice rocker strip modeled after classic hardware ensemble synths.
    // (label, wave, cutoff, resonance, attack, release, volume)
    let voices: [(&str, [f32; 6]); 6] = [
        (tr("Organ"), [0.10, 0.82, 0.10, 0.02, 0.08, 0.72]),
        (tr("Chorus"), [0.35, 0.68, 0.18, 0.18, 0.42, 0.70]),
        (tr("Brass"), [0.62, 0.56, 0.28, 0.14, 0.22, 0.74]),
        (tr("Strings"), [0.48, 0.62, 0.12, 0.52, 0.68, 0.68]),
        (tr("Pad"), [0.80, 0.44, 0.22, 0.72, 0.82, 0.66]),
        (tr("Lead"), [0.95, 0.88, 0.40, 0.04, 0.16, 0.76]),
    ];
    let cur_wave = value(doc, kind, 0);
    section(ui, tr("Voice Presets"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            for (lbl, vals) in voices {
                let active = (cur_wave - vals[0]).abs() < 0.04;
                let btn = egui::Button::new(
                    RichText::new(lbl)
                        .small()
                        .color(if active { theme::TEXT } else { theme::TEXT_MUTED }),
                )
                .fill(if active {
                    theme::active_tokens().accent_tint
                } else {
                    theme::active_tokens().well_bg
                })
                .stroke(Stroke::new(
                    1.0,
                    if active {
                        theme::active_tokens().accent_highlight
                    } else {
                        theme::active_tokens().border
                    },
                ))
                .min_size(vec2(76.0, 26.0));
                if ui.add(btn).clicked() {
                    for (id, v) in [(0, vals[0]), (4, vals[1]), (5, vals[2]), (8, vals[3]), (9, vals[4]), (10, vals[5])] {
                        set(doc, kind, id, v);
                    }
                }
            }
        });
    });

    ui.add_space(6.0);
    ui.columns(3, |cols| {
        section(&mut cols[0], tr("Oscillator"), |ui| {
            knobs(ui, doc, kind, &[(0, tr("Waveform"))]);
        });
        section(&mut cols[1], tr("Filter"), |ui| {
            knobs(ui, doc, kind, &[(4, tr("Cutoff")), (5, tr("Resonance"))]);
        });
        section(&mut cols[2], tr("Envelope & Output"), |ui| {
            knobs(
                ui,
                doc,
                kind,
                &[(8, tr("Attack")), (9, tr("Release")), (10, tr("Volume"))],
            );
        });
    });
}

const PHYSICAL_PIANO_BG: &[u8] = include_bytes!("../assets/physical-piano-bg.png");

fn physical_piano_texture(ctx: &Context) -> Option<egui::TextureHandle> {
    let key = egui::Id::unique("physical-piano-bg-tex");
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(tex);
    }
    let img = image::load_from_memory(PHYSICAL_PIANO_BG).ok()?.to_rgba8();
    let size = [img.width() as usize, img.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, img.as_raw());
    let tex = ctx.load_texture("physical-piano-bg", color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    Some(tex)
}

fn physical_piano_blurred_texture(ctx: &Context) -> Option<egui::TextureHandle> {
    let key = egui::Id::unique("physical-piano-bg-blur-tex-v1");
    if let Some(tex) = ctx.data(|d| d.get_temp::<egui::TextureHandle>(key)) {
        return Some(tex);
    }
    let img = image::load_from_memory(PHYSICAL_PIANO_BG).ok()?;
    // Fast downsampled separable blur (cached once per session, zero per-frame cost).
    let blurred = img.thumbnail(216, 136).blur(5.0).to_rgba8();
    let size = [blurred.width() as usize, blurred.height() as usize];
    let color = egui::ColorImage::from_rgba_unmultiplied(size, blurred.as_raw());
    let tex = ctx.load_texture("physical-piano-bg-blur", color, egui::TextureOptions::LINEAR);
    ctx.data_mut(|d| d.insert_temp(key, tex.clone()));
    Some(tex)
}

fn draw_frosted_card(
    ui: &mut Ui,
    rect: Rect,
    stage_rect: Rect,
    stage_uv: Rect,
    blurred: Option<&egui::TextureHandle>,
    radius: u8,
) {
    let cr = egui::CornerRadius::same(radius);
    if let Some(tex) = blurred {
        let u0 = stage_uv.left()
            + ((rect.left() - stage_rect.left()) / stage_rect.width().max(1.0)) * stage_uv.width();
        let u1 = stage_uv.left()
            + ((rect.right() - stage_rect.left()) / stage_rect.width().max(1.0)) * stage_uv.width();
        let v0 = stage_uv.top()
            + ((rect.top() - stage_rect.top()) / stage_rect.height().max(1.0)) * stage_uv.height();
        let v1 = stage_uv.top()
            + ((rect.bottom() - stage_rect.top()) / stage_rect.height().max(1.0)) * stage_uv.height();
        let card_uv = Rect::from_min_max(pos2(u0, v0), pos2(u1, v1));
        egui::Image::new(tex)
            .uv(card_uv)
            .corner_radius(cr)
            .paint_at(ui, rect);
    }
    let p = ui.painter();
    // Seamless uniform frosted glass tint + crisp 1px outer border (no header band).
    p.rect_filled(rect, cr, PIANO_GLASS_TINT);
    p.rect_stroke(rect, cr, Stroke::new(1.0, PIANO_GLASS_BORDER), StrokeKind::Inside);
}

// ---------------------------------------------------------------------------
// Physical Piano — Full starry sky backdrop + frosted-blur glass control
// boxes + matching cobalt/ice-blue hardware palette.
// Theme-independent by explicit request.
// ---------------------------------------------------------------------------

const PIANO_BLUE: egui::Color32 = egui::Color32::from_rgb(0x88, 0xb8, 0xff);
const PIANO_BLUE_HI: egui::Color32 = egui::Color32::from_rgb(0xc6, 0xde, 0xff);
const PIANO_BLUE_DIM: egui::Color32 = egui::Color32::from_rgb(0x4a, 0x67, 0x99);
const PIANO_BLUE_ACTIVE: egui::Color32 = egui::Color32::from_rgb(0x23, 0x3b, 0x70);
const PIANO_GLASS_TINT: egui::Color32 = egui::Color32::from_rgba_premultiplied(7, 12, 27, 148);
const PIANO_GLASS_BORDER: egui::Color32 = egui::Color32::from_rgba_premultiplied(51, 65, 86, 86);
const PIANO_TEXT: egui::Color32 = egui::Color32::from_rgb(0xee, 0xf4, 0xff);
const PIANO_MUTED: egui::Color32 = egui::Color32::from_rgb(0xb0, 0xc3, 0xe8);

fn piano_gold_fader(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    gain_id: u32,
    on_id: u32,
    rect: Rect,
    label: &str,
    help: &str,
) {
    let Some(param) = kind.parameter(gain_id) else {
        return;
    };
    let current = value(doc, kind, gain_id);
    let mut norm = ((current - param.min) / (param.max - param.min).max(1e-6)).clamp(0.0, 1.0);
    let on = value(doc, kind, on_id) >= 0.5;
    let p = ui.painter();

    // Label & percentage readout on top.
    p.text(
        pos2(rect.center().x, rect.top() + 8.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.5),
        PIANO_MUTED,
    );
    let pct = (norm * 100.0).round() as i32;
    p.text(
        pos2(rect.center().x, rect.top() + 24.0),
        Align2::CENTER_CENTER,
        format!("{pct} %"),
        FontId::proportional(11.5),
        if on { PIANO_TEXT } else { PIANO_MUTED },
    );

    // Thin vertical starlight-blue fader rail with brushed pill cap.
    let rail_top = rect.top() + 42.0;
    let rail_bot = rect.bottom() - 42.0;
    let rail_rect = Rect::from_min_max(
        pos2(rect.center().x - 1.5, rail_top),
        pos2(rect.center().x + 1.5, rail_bot),
    );
    let hit = Rect::from_min_max(
        pos2(rect.center().x - 18.0, rail_top - 8.0),
        pos2(rect.center().x + 18.0, rail_bot + 8.0),
    );
    let resp = ui
        .interact(hit, ui.scope_id().with(("piano-gold-fader", gain_id)), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text(help);
    if resp.double_clicked() {
        set(doc, kind, gain_id, param.default);
        norm = ((param.default - param.min) / (param.max - param.min).max(1e-6)).clamp(0.0, 1.0);
    } else if resp.dragged() || resp.clicked() {
        if let Some(pt) = resp.interact_pointer_pos() {
            norm = (1.0 - (pt.y - rail_top) / (rail_bot - rail_top).max(1.0)).clamp(0.0, 1.0);
            set(doc, kind, gain_id, param.min + norm * (param.max - param.min));
        }
    }
    p.rect_filled(rail_rect, 1.5, if on { PIANO_BLUE_HI } else { PIANO_BLUE_DIM });

    let cap_y = rail_bot - norm * (rail_bot - rail_top);
    let cap = Rect::from_center_size(pos2(rect.center().x, cap_y), vec2(28.0, 11.0));
    p.rect_filled(cap.translate(vec2(0.0, 1.5)), 5.5, egui::Color32::from_rgba_unmultiplied(0, 0, 0, 120));
    p.rect_filled(cap, 5.5, if on { PIANO_BLUE } else { PIANO_BLUE_DIM });
    p.rect_filled(
        Rect::from_min_max(cap.left_top() + vec2(2.0, 1.0), pos2(cap.right() - 2.0, cap.center().y)),
        3.0,
        if on { PIANO_BLUE_HI.gamma_multiply(0.65) } else { egui::Color32::from_rgba_unmultiplied(255, 255, 255, 24) },
    );
    p.line_segment(
        [pos2(cap.center().x - 4.0, cap.center().y), pos2(cap.center().x + 4.0, cap.center().y)],
        Stroke::new(1.2, egui::Color32::from_rgb(0x10, 0x1b, 0x36)),
    );

    // Circular power toggle below the rail.
    let pwr_c = pos2(rect.center().x, rect.bottom() - 16.0);
    let pwr_r = 11.5;
    let pwr_hit = Rect::from_center_size(pwr_c, vec2(28.0, 28.0));
    let pwr_resp = ui
        .interact(pwr_hit, ui.scope_id().with(("piano-mic-pwr", on_id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr("Enable or mute this microphone"));
    if pwr_resp.clicked() {
        set(doc, kind, on_id, if on { 0.0 } else { 1.0 });
    }
    p.circle_filled(pwr_c, pwr_r, if on { PIANO_BLUE } else { egui::Color32::from_rgba_unmultiplied(20, 32, 62, 190) });
    p.circle_stroke(
        pwr_c,
        pwr_r,
        Stroke::new(
            1.0,
            if pwr_resp.hovered() { PIANO_BLUE_HI } else if on { PIANO_BLUE_HI } else { PIANO_GLASS_BORDER },
        ),
    );
    draw_power_glyph(
        p,
        pwr_c,
        4.6,
        if on { egui::Color32::from_rgb(0x0c, 0x16, 0x2e) } else { PIANO_TEXT },
        1.5,
    );
}

fn piano_gold_knob(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    id: u32,
    center: Pos2,
    radius: f32,
    label: &str,
    help: &str,
    solid_face: bool,
) {
    let Some(param) = kind.parameter(id) else {
        return;
    };
    let current = value(doc, kind, id);
    let mut norm = ((current - param.min) / (param.max - param.min).max(1e-6)).clamp(0.0, 1.0);
    let hit = Rect::from_center_size(center, vec2(radius * 2.5, radius * 2.5));
    let resp = ui
        .interact(hit, ui.scope_id().with(("piano-gold-knob", id)), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::ResizeVertical)
        .on_hover_text(help);
    if resp.double_clicked() {
        set(doc, kind, id, param.default);
        norm = ((param.default - param.min) / (param.max - param.min).max(1e-6)).clamp(0.0, 1.0);
    } else if resp.dragged() {
        let sens = if ui.input(|i| i.modifiers.shift) { 0.0018 } else { 0.0055 };
        norm = (norm - resp.drag_delta().y * sens).clamp(0.0, 1.0);
        set(doc, kind, id, param.min + norm * (param.max - param.min));
    }
    let p = ui.painter();
    let unit_txt = match param.unit {
        Unit::Db => format!("{:.1} dB", current),
        Unit::Percent => format!("{} %", current.round() as i32),
        _ => format!("{:.0} %", norm * 100.0),
    };
    p.text(
        pos2(center.x, center.y - radius - 34.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(if solid_face { 10.5 } else { 9.0 }),
        PIANO_MUTED,
    );
    p.text(
        pos2(center.x, center.y - radius - 18.0),
        Align2::CENTER_CENTER,
        unit_txt,
        FontId::proportional(if solid_face { 12.5 } else { 10.5 }),
        PIANO_TEXT,
    );

    // Outer travel arc: muted midnight track + bright starlight-blue active sweep.
    let a_start = std::f32::consts::PI * 0.75;
    let a_sweep = std::f32::consts::PI * 1.50;
    let arc_r = radius + 5.5;
    let steps = 32;
    let bg_pts: Vec<Pos2> = (0..=steps)
        .map(|i| {
            let a = a_start + a_sweep * (i as f32 / steps as f32);
            pos2(center.x + a.cos() * arc_r, center.y + a.sin() * arc_r)
        })
        .collect();
    p.add(egui::Shape::line(bg_pts, Stroke::new(if solid_face { 3.5 } else { 2.5 }, egui::Color32::from_rgba_unmultiplied(120, 155, 225, 58))));
    let active_steps = ((steps as f32 * norm).round() as usize).max(1);
    let fg_pts: Vec<Pos2> = (0..=active_steps)
        .map(|i| {
            let a = a_start + a_sweep * (i as f32 / steps as f32);
            pos2(center.x + a.cos() * arc_r, center.y + a.sin() * arc_r)
        })
        .collect();
    p.add(egui::Shape::line(fg_pts, Stroke::new(if solid_face { 3.5 } else { 2.5 }, PIANO_BLUE_HI)));

    let angle = a_start + a_sweep * norm;
    if solid_face {
        // Large luminous ice-blue Main Volume dial.
        p.circle_filled(pos2(center.x, center.y + 2.0), radius, egui::Color32::from_rgba_unmultiplied(4, 8, 22, 140));
        p.circle_filled(center, radius, PIANO_BLUE);
        p.circle_filled(pos2(center.x - 1.5, center.y - 2.0), radius * 0.88, PIANO_BLUE_HI.gamma_multiply(0.35));
        p.circle_stroke(center, radius, Stroke::new(1.0, egui::Color32::from_rgb(0x28, 0x42, 0x76)));
        p.line_segment(
            [
                pos2(center.x + angle.cos() * (radius * 0.35), center.y + angle.sin() * (radius * 0.35)),
                pos2(center.x + angle.cos() * (radius * 0.96), center.y + angle.sin() * (radius * 0.96)),
            ],
            Stroke::new(2.0, egui::Color32::from_rgb(0x0c, 0x16, 0x2e)),
        );
    } else {
        // Compact frosted dark-blue dial with crisp ice-blue pointer.
        p.circle_filled(center, radius, egui::Color32::from_rgba_unmultiplied(16, 26, 52, 200));
        p.circle_stroke(center, radius, Stroke::new(1.0, PIANO_GLASS_BORDER));
        p.line_segment(
            [
                pos2(center.x + angle.cos() * (radius * 0.25), center.y + angle.sin() * (radius * 0.25)),
                pos2(center.x + angle.cos() * (radius * 0.85), center.y + angle.sin() * (radius * 0.85)),
            ],
            Stroke::new(2.0, PIANO_BLUE_HI),
        );
    }
}

fn draw_piano_glass_select(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    id: u32,
    label_rect: Rect,
    pill_rect: Rect,
    label: &str,
    options: &[&str],
) {
    let cur = (value(doc, kind, id).round() as usize).min(options.len().saturating_sub(1));
    let selected = options.get(cur).copied().unwrap_or("");
    let p = ui.painter();
    p.text(
        pos2(label_rect.left(), label_rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(10.5),
        PIANO_MUTED,
    );
    let resp = ui
        .interact(pill_rect, ui.scope_id().with(("piano-glass-sel", id)), Sense::click())
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    p.rect_filled(
        pill_rect,
        5.0,
        if resp.hovered() {
            egui::Color32::from_rgba_unmultiplied(30, 48, 92, 220)
        } else {
            egui::Color32::from_rgba_unmultiplied(15, 25, 52, 200)
        },
    );
    p.rect_stroke(
        pill_rect,
        5.0,
        Stroke::new(1.0, if resp.hovered() { PIANO_BLUE_HI } else { PIANO_GLASS_BORDER }),
        StrokeKind::Inside,
    );
    p.text(
        pos2(pill_rect.left() + 10.0, pill_rect.center().y),
        Align2::LEFT_CENTER,
        selected,
        FontId::proportional(10.5),
        PIANO_TEXT,
    );
    // Crisp vector chevron aligned neatly inside the right edge.
    let cx = pill_rect.right() - 12.0;
    let cy = pill_rect.center().y + 0.5;
    p.add(egui::Shape::line(
        vec![pos2(cx - 3.5, cy - 1.8), pos2(cx, cy + 1.8), pos2(cx + 3.5, cy - 1.8)],
        Stroke::new(1.3, PIANO_MUTED),
    ));
    egui::Popup::from_toggle_button_response(&resp).show(|ui| {
        for (i, opt) in options.iter().enumerate() {
            if ui.selectable_label(cur == i, *opt).clicked() {
                set(doc, kind, id, i as f32);
            }
        }
    });
}

fn physical_main(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    pedals: [u8; 3],
) -> Option<(u8, u8)> {
    let kind = Kind::PhysicalPiano;
    let mut toggled = None;

    let stage_w = ui.available_width().max(860.0);
    let stage_h = 520.0;
    let (stage_rect, _) = ui.allocate_exact_size(vec2(stage_w, stage_h), Sense::hover());

    // Paint the entire stage background with the crisp unblurred starry piano image,
    // mathematically centered on the piano silhouette (measured bbox/mean center ~0.470, 0.455)
    // with strict aspect-preserving UVs (zero stretching, zero letterbox bars).
    let mut stage_uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    if let Some(tex) = physical_piano_texture(ui.ctx()) {
        let tex_size = tex.size_vec2();
        let zoom = 1.04;
        let scale = (stage_rect.width() / tex_size.x).max(stage_rect.height() / tex_size.y) * zoom;
        let uv_w = (stage_rect.width() / (tex_size.x * scale)).min(1.0);
        let uv_h = (stage_rect.height() / (tex_size.y * scale)).min(1.0);
        let cx = 0.472_f32;
        let cy = 0.512_f32;
        let u0 = (cx - uv_w * 0.5).clamp(0.0, 1.0 - uv_w);
        let v0 = (cy - uv_h * 0.5).clamp(0.0, 1.0 - uv_h);
        stage_uv = Rect::from_min_max(pos2(u0, v0), pos2(u0 + uv_w, v0 + uv_h));
        egui::Image::new(&tex)
            .uv(stage_uv)
            .corner_radius(egui::CornerRadius::same(10))
            .paint_at(ui, stage_rect);
    }
    let blurred = physical_piano_blurred_texture(ui.ctx());

    // Three strictly non-overlapping columns so frosted control boxes sit cleanly
    // outside the centered floating grand piano silhouette.
    let gap = 14.0;
    let wing_w = 248.0;
    let left_rect = Rect::from_min_max(
        pos2(stage_rect.left() + 12.0, stage_rect.top() + 12.0),
        pos2(stage_rect.left() + 12.0 + wing_w, stage_rect.bottom() - 12.0),
    );
    let right_rect = Rect::from_min_max(
        pos2(stage_rect.right() - 12.0 - wing_w, stage_rect.top() + 12.0),
        pos2(stage_rect.right() - 12.0, stage_rect.bottom() - 12.0),
    );
    let center_rect = Rect::from_min_max(
        pos2(left_rect.right() + gap, stage_rect.top() + 12.0),
        pos2(right_rect.left() - gap, stage_rect.bottom() - 12.0),
    );

    // Draw seamless frosted-blur glass surfaces first.
    let pedal_bar_h = 44.0;
    let pedal_bar = Rect::from_center_size(
        pos2(center_rect.center().x, center_rect.bottom() - pedal_bar_h * 0.5),
        vec2((center_rect.width() - 24.0).clamp(270.0, 348.0), pedal_bar_h),
    );
    draw_frosted_card(ui, left_rect, stage_rect, stage_uv, blurred.as_ref(), 10);
    draw_frosted_card(ui, right_rect, stage_rect, stage_uv, blurred.as_ref(), 10);
    draw_frosted_card(ui, pedal_bar, stage_rect, stage_uv, blurred.as_ref(), 10);

    let p = ui.painter().clone();
    p.rect_stroke(stage_rect, 10.0, Stroke::new(1.0, PIANO_GLASS_BORDER), StrokeKind::Inside);

    // Bottom-center pedals bar (strictly below the floating piano).
    let soft = pedals[2] >= 64;
    let sost = pedals[1] >= 64;
    let sustain = pedals[0] >= 64;
    let btn_w = (pedal_bar.width() - 24.0) / 3.0;
    for (i, (lit, name, cc, tip)) in [
        (soft, tr("Soft"), 67u8, tr("Soft Pedal (CC67) — click to toggle")),
        (sost, tr("Sost."), 66u8, tr("Sostenuto Pedal (CC66) — click to toggle")),
        (sustain, tr("Sustain"), 64u8, tr("Sustain Pedal (CC64) — click to toggle")),
    ]
    .into_iter()
    .enumerate()
    {
        let r = Rect::from_center_size(
            pos2(pedal_bar.left() + 12.0 + btn_w * (i as f32 + 0.5), pedal_bar.center().y),
            vec2(btn_w - 6.0, 28.0),
        );
        let resp = ui
            .interact(r, ui.scope_id().with(("piano-pedal-btn", cc)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        if resp.clicked() {
            toggled = Some((cc, if lit { 0 } else { 127 }));
        }
        p.rect_filled(
            r,
            5.0,
            if lit {
                PIANO_BLUE_ACTIVE
            } else {
                egui::Color32::from_rgba_unmultiplied(18, 28, 56, 175)
            },
        );
        p.rect_stroke(
            r,
            5.0,
            Stroke::new(1.0, if lit { PIANO_BLUE_HI } else if resp.hovered() { PIANO_BLUE } else { PIANO_GLASS_BORDER }),
            StrokeKind::Inside,
        );
        p.text(
            r.center(),
            Align2::CENTER_CENTER,
            format!("{name} (CC{cc})"),
            FontId::proportional(10.0),
            if lit { PIANO_BLUE_HI } else { PIANO_TEXT },
        );
    }

    // Left Wing: Mic Mixer (3 tall blue faders + ice-blue Main Volume dial).
    p.text(
        pos2(left_rect.center().x, left_rect.top() + 24.0),
        Align2::CENTER_CENTER,
        tr("Mic Mixer"),
        FontId::proportional(11.5),
        PIANO_BLUE_HI,
    );
    let fader_w = (left_rect.width() - 20.0) / 3.0;
    let fader_top = left_rect.top() + 48.0;
    let fader_bot = left_rect.top() + 306.0;
    for (i, (gain_id, on_id, label, help)) in [
        (
            piano::MIC_A_GAIN,
            piano::MIC_A_ON,
            tr("Stereo Mic A"),
            tr("Close stereo pair, hard left and right, after room and EQ."),
        ),
        (
            piano::MIC_B_GAIN,
            piano::MIC_B_ON,
            tr("Stereo Mic B"),
            tr("Room stereo pair, hard left and right, after room and EQ."),
        ),
        (
            piano::MIC_C_GAIN,
            piano::MIC_C_ON,
            tr("Mono Mic"),
            tr("Mono omni microphone panned to the centre, after room and EQ."),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let fr = Rect::from_min_max(
            pos2(left_rect.left() + 10.0 + i as f32 * fader_w, fader_top),
            pos2(left_rect.left() + 10.0 + (i + 1) as f32 * fader_w, fader_bot),
        );
        piano_gold_fader(ui, doc, kind, gain_id, on_id, fr, label, help);
    }
    p.line_segment(
        [pos2(left_rect.left() + 20.0, fader_bot + 16.0), pos2(left_rect.right() - 20.0, fader_bot + 16.0)],
        Stroke::new(1.0, PIANO_GLASS_BORDER.gamma_multiply(0.45)),
    );
    piano_gold_knob(
        ui,
        doc,
        kind,
        piano::MAIN_VOLUME,
        pos2(left_rect.center().x, fader_bot + 122.0),
        34.0,
        tr("Main Volume"),
        tr("Post-room, post-EQ output level (dB)."),
        true,
    );

    // Right Wing: Mechanics & Resonance (2x2 starlight-blue dials) + Body & Room.
    p.text(
        pos2(right_rect.center().x, right_rect.top() + 24.0),
        Align2::CENTER_CENTER,
        tr("Mechanics & Resonance"),
        FontId::proportional(11.5),
        PIANO_BLUE_HI,
    );
    let mech_defs = [
        (piano::PEDAL_NOISE, tr("Pedal Noise"), tr("Mechanical pedal and damper-bar noise, % of the modeled level (0-200%).")),
        (piano::KEY_NOISE, tr("Key Noise"), tr("Keybed and action noise, % of the modeled level (0-200%).")),
        (piano::DAMPER_RELEASE, tr("Damper Release"), tr("Damper landing mass and release thump, % of the modeled level (0-200%).")),
        (piano::SYMPATHETIC, tr("Sympathetic Resonance"), tr("Undamped strings answering sympathetically, % of the modeled level (0-200%).")),
    ];
    for (i, (id, lbl, help)) in mech_defs.into_iter().enumerate() {
        let col = i % 2;
        let row = i / 2;
        let cx = right_rect.left() + 62.0 + col as f32 * 124.0;
        let cy = right_rect.top() + 112.0 + row as f32 * 116.0;
        piano_gold_knob(ui, doc, kind, id, pos2(cx, cy), 22.0, lbl, help, false);
    }

    let body_y = right_rect.top() + 294.0;
    p.line_segment(
        [pos2(right_rect.left() + 20.0, body_y), pos2(right_rect.right() - 20.0, body_y)],
        Stroke::new(1.0, PIANO_GLASS_BORDER.gamma_multiply(0.45)),
    );
    p.text(
        pos2(right_rect.center().x, body_y + 24.0),
        Align2::CENTER_CENTER,
        tr("Body & Room"),
        FontId::proportional(11.5),
        PIANO_BLUE_HI,
    );

    let toggle_y = body_y + 46.0;
    let tw = (right_rect.width() - 40.0) / 3.0;
    for (i, (id, lbl, help)) in [
        (piano::SOUNDBOARD_ON, tr("Soundboard"), tr("Soundboard radiation and bridge coupling.")),
        (piano::FRAME_ON, tr("Frame"), tr("Cast-iron frame modes and bridge support.")),
        (piano::RIM_ON, tr("Rim"), tr("Rim and case reflections.")),
    ]
    .into_iter()
    .enumerate()
    {
        let on = value(doc, kind, id) >= 0.5;
        let r = Rect::from_min_size(pos2(right_rect.left() + 14.0 + i as f32 * (tw + 6.0), toggle_y), vec2(tw, 26.0));
        let resp = ui
            .interact(r, ui.scope_id().with(("piano-body-tog", id)), Sense::click())
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(help);
        if resp.clicked() {
            set(doc, kind, id, if on { 0.0 } else { 1.0 });
        }
        p.rect_filled(r, 5.0, if on { PIANO_BLUE_ACTIVE } else { egui::Color32::from_rgba_unmultiplied(15, 25, 52, 200) });
        p.rect_stroke(r, 5.0, Stroke::new(1.0, if on { PIANO_BLUE } else { PIANO_GLASS_BORDER }), StrokeKind::Inside);
        p.text(r.center(), Align2::CENTER_CENTER, lbl, FontId::proportional(9.5), if on { PIANO_BLUE_HI } else { PIANO_MUTED });
    }

    // Aligned, uniform-width frosted glass dropdown selectors for Lid & Room.
    let sel_x = right_rect.left() + 14.0;
    let label_w = 54.0;
    let pill_w = right_rect.width() - 28.0 - label_w;
    let lid_y = toggle_y + 44.0;
    let room_y = lid_y + 38.0;
    draw_piano_glass_select(
        ui,
        doc,
        kind,
        piano::LID,
        Rect::from_min_size(pos2(sel_x, lid_y), vec2(label_w, 28.0)),
        Rect::from_min_size(pos2(sel_x + label_w, lid_y), vec2(pill_w, 28.0)),
        tr("Lid"),
        &[tr("Open"), tr("Half"), tr("Closed"), tr("Removed")],
    );
    draw_piano_glass_select(
        ui,
        doc,
        kind,
        piano::ROOM,
        Rect::from_min_size(pos2(sel_x, room_y), vec2(label_w, 28.0)),
        Rect::from_min_size(pos2(sel_x + label_w, room_y), vec2(pill_w, 28.0)),
        tr("Room"),
        &[tr("Concert Hall"), tr("Studio"), tr("Small Hall"), tr("Dry")],
    );

    toggled
}

fn physical_body_and_room(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::PhysicalPiano;
    section(ui, tr("Body & Room"), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (id, title, help) in [
                (
                    piano::SOUNDBOARD_ON,
                    tr("Soundboard"),
                    tr("Soundboard radiation and bridge coupling."),
                ),
                (
                    piano::FRAME_ON,
                    tr("Frame"),
                    tr("Cast-iron frame modes and bridge support."),
                ),
                (piano::RIM_ON, tr("Rim"), tr("Rim and case reflections.")),
            ] {
                knob_with_help(ui, doc, kind, id, title, Some(help));
            }
        });
        ui.add_space(4.0);
        choices(
            ui,
            doc,
            kind,
            piano::LID,
            tr("Lid"),
            &[tr("Open"), tr("Half"), tr("Closed"), tr("Removed")],
        );
        choices(
            ui,
            doc,
            kind,
            piano::ROOM,
            tr("Room"),
            &[
                tr("Concert Hall"),
                tr("Studio"),
                tr("Small Hall"),
                tr("Dry"),
            ],
        );
    });
}

fn physical_mechanics(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::PhysicalPiano;
    section(ui, tr("Mechanics & Resonance"), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (id, title, help) in [
                (
                    piano::PEDAL_NOISE,
                    tr("Pedal Noise"),
                    tr("Mechanical pedal and damper-bar noise, % of the modeled level (0-200%)."),
                ),
                (
                    piano::KEY_NOISE,
                    tr("Key Noise"),
                    tr("Keybed and action noise, % of the modeled level (0-200%)."),
                ),
                (
                    piano::DAMPER_RELEASE,
                    tr("Damper Release"),
                    tr("Damper landing mass and release thump, % of the modeled level (0-200%)."),
                ),
                (
                    piano::SYMPATHETIC,
                    tr("Sympathetic Resonance"),
                    tr("Undamped strings answering sympathetically, % of the modeled level (0-200%)."),
                ),
                (
                    piano::STRETCH_TUNING,
                    tr("Tuning Stretch"),
                    tr("Octave tuning stretch from strict equal temperament (-100%) to wider octaves (+100%)."),
                ),
            ] {
                knob_with_help(ui, doc, kind, id, title, Some(help));
            }
        });
    });
}

fn physical_mic_mixer(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::PhysicalPiano;
    section(ui, tr("Mic Mixer"), |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.vertical(|ui| {
                ui.set_width(78.0);
                piano_fader(
                    ui,
                    doc,
                    kind,
                    piano::MAIN_VOLUME,
                    tr("Main Volume"),
                    Some(tr("Post-room, post-EQ output level (dB).")),
                );
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(8.0);
            for (gain_id, on_id, label, help) in [
                (
                    piano::MIC_A_GAIN,
                    piano::MIC_A_ON,
                    tr("Stereo Mic A"),
                    tr("Close stereo pair, hard left and right, after room and EQ."),
                ),
                (
                    piano::MIC_B_GAIN,
                    piano::MIC_B_ON,
                    tr("Stereo Mic B"),
                    tr("Room stereo pair, hard left and right, after room and EQ."),
                ),
                (
                    piano::MIC_C_GAIN,
                    piano::MIC_C_ON,
                    tr("Mono Mic"),
                    tr("Mono omni microphone panned to the centre, after room and EQ."),
                ),
            ] {
                ui.vertical(|ui| {
                    ui.set_width(84.0);
                    piano_fader(ui, doc, kind, gain_id, label, Some(help));
                    let on = value(doc, kind, on_id) >= 0.5;
                    let text = if on { tr("On") } else { tr("Off") };
                    if ui
                        .add(egui::Button::selectable(on, text))
                        .on_hover_text(tr("Enable or mute this microphone"))
                        .clicked()
                    {
                        set(doc, kind, on_id, if on { 0.0 } else { 1.0 });
                    }
                });
            }
        });
    });
}

fn physical_details(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::PhysicalPiano;
    section(ui, tr("Hammer & Action"), |ui| {
        ui.horizontal_wrapped(|ui| {
            for (id, title, help) in [
                (
                    piano::FELT_HAMMER,
                    tr("Felt / Hammer"),
                    tr("Hammer felt hardness, % of the modeled level (25-200%)."),
                ),
                (
                    piano::STRIKE_POINT,
                    tr("Strike Point"),
                    tr("String strike position as a fraction of speaking length (0.05-0.30)."),
                ),
                (
                    piano::INHARMONICITY,
                    tr("Inharmonicity"),
                    tr("String stiffness/inharmonicity, % of the modeled level (50-200%)."),
                ),
                (
                    piano::UNA_CORDA_SHIFT,
                    tr("Una Corda Shift"),
                    tr("Una corda hammer shift, % of full shift (0-100%)."),
                ),
                (
                    piano::HALF_BLOW,
                    tr("Half Blow"),
                    tr("Half-blow lost action motion, % (0-100%)."),
                ),
                (
                    piano::REPETITION_TIME,
                    tr("Repetition Time"),
                    tr("Minimum repetition time in seconds (0-0.5 s)."),
                ),
            ] {
                knob_with_help(ui, doc, kind, id, title, Some(help));
            }
        });
    });
    ui.add_space(4.0);
    section(ui, tr("Output EQ"), |ui| {
        let bands = [
            (piano::EQ_LOW, tr("Low")),
            (piano::EQ_B1, tr("Low Mid 1")),
            (piano::EQ_B2, tr("Low Mid 2")),
            (piano::EQ_B3, tr("High Mid 1")),
            (piano::EQ_B4, tr("High Mid 2")),
            (piano::EQ_HIGH, tr("High")),
        ];
        ui.columns(2, |cols| {
            for (col_index, col) in cols.iter_mut().enumerate() {
                col.horizontal_wrapped(|ui| {
                    for &(id, title) in &bands[col_index * 3..col_index * 3 + 3] {
                        knob_with_help(
                            ui,
                            doc,
                            kind,
                            id,
                            title,
                            Some(tr("Six-band output EQ gain in dB (-12 to +12 dB).")),
                        );
                    }
                });
            }
        });
    });
}

fn piano_fader(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    kind: Kind,
    id: u32,
    label: &str,
    help: Option<&str>,
) {
    let Some(param) = kind.parameter(id) else {
        return;
    };
    let value_now = value(doc, kind, id);
    let width = 78.0;
    let height = if compact(ui) { 132.0 } else { 152.0 };
    let (rect, _) = ui.allocate_exact_size(vec2(width, height), Sense::hover());
    let painter = ui.painter().clone();
    painter.text(
        pos2(rect.center().x, rect.top() + 8.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(9.0),
        theme::TEXT_MUTED,
    );
    let track = Rect::from_center_size(
        pos2(rect.center().x, rect.top() + 26.0 + (height - 62.0) * 0.5),
        vec2(6.0, height - 62.0),
    );
    painter.rect_filled(track, 3.0, theme::active_tokens().canvas_bg);
    painter.rect_stroke(track, 3.0, theme::BORDER_STROKE, StrokeKind::Inside);
    let norm = ((value_now - param.min) / (param.max - param.min)).clamp(0.0, 1.0);
    let y = track.bottom() - norm * track.height();
    let fill = Rect::from_min_max(pos2(track.left(), y), track.max);
    painter.rect_filled(fill, 3.0, theme::accent().gamma_multiply(0.75));
    let zero_norm = ((0.0 - param.min) / (param.max - param.min)).clamp(0.0, 1.0);
    let zero_y = track.bottom() - zero_norm * track.height();
    if param.min < 0.0 && param.max > 0.0 {
        painter.line_segment(
            [
                pos2(track.left() - 5.0, zero_y),
                pos2(track.right() + 5.0, zero_y),
            ],
            Stroke::new(1.0, theme::TEXT_MUTED),
        );
    }
    let thumb = Rect::from_center_size(pos2(track.center().x, y), vec2(18.0, 7.0));
    painter.rect_filled(thumb, 2.0, theme::TEXT);
    painter.rect_stroke(thumb, 2.0, theme::BORDER_STROKE, StrokeKind::Inside);
    painter.text(
        pos2(rect.center().x, rect.bottom() - 10.0),
        Align2::CENTER_CENTER,
        format!("{:+.1} dB", value_now),
        FontId::monospace(9.0),
        theme::TEXT,
    );
    let resp = ui.interact(
        track.expand2(vec2(14.0, 8.0)),
        ui.scope_id().with(("piano-fader", id)),
        Sense::click_and_drag(),
    );
    if resp.double_clicked() {
        set(doc, kind, id, param.default);
    } else if resp.dragged() || resp.clicked() {
        if let Some(p) = resp.interact_pointer_pos() {
            let n = ((track.bottom() - p.y) / track.height()).clamp(0.0, 1.0);
            set(doc, kind, id, param.min + n * (param.max - param.min));
        }
    }
    if let Some(help) = help {
        resp.on_hover_text(format!("{label}: {:+.1} dB\n{help}", value_now));
    }
}

fn physical_silhouette(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    pedals: [u8; 3],
) -> Option<(u8, u8)> {
    let kind = Kind::PhysicalPiano;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 156.0), Sense::hover());
    let painter = ui.painter().clone();
    painter.rect_filled(rect, 6.0, theme::active_tokens().canvas_bg);
    painter.rect_stroke(rect, 6.0, theme::BORDER_STROKE, StrokeKind::Inside);

    let preset = value(doc, kind, piano::PRESET).round() as usize;
    let upright = preset == 2;
    let lid = value(doc, kind, piano::LID).round() as usize;
    let area = rect.shrink2(vec2(14.0, 10.0));
    let p = |x: f32, y: f32| -> Pos2 {
        pos2(
            area.left() + x * area.width(),
            area.top() + y * area.height(),
        )
    };
    let wood = theme::active_tokens().well_bg;
    let wood_edge = theme::active_tokens().border;
    let key_ivory = theme::BONE2;
    let key_ink = theme::INK;
    let lid_fill = theme::active_tokens().card_hover;

    if upright {
        // Cabinet, fallboard and keybed.
        let cabinet = Rect::from_min_max(p(0.25, 0.16), p(0.68, 0.72));
        painter.rect_filled(cabinet, 4.0, wood);
        painter.rect_stroke(
            cabinet,
            4.0,
            Stroke::new(1.2, wood_edge),
            StrokeKind::Inside,
        );
        painter.rect_filled(
            Rect::from_min_max(p(0.23, 0.68), p(0.70, 0.78)),
            2.0,
            theme::BONE2,
        );
        for i in 0..14 {
            let x = 0.245 + i as f32 * (0.45 / 14.0);
            let line_x = area.left() + x * area.width();
            painter.line_segment(
                [
                    pos2(line_x, area.top() + 0.69 * area.height()),
                    pos2(line_x, area.top() + 0.775 * area.height()),
                ],
                Stroke::new(0.8, key_ink),
            );
            if i % 2 == 1 && i < 13 {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(line_x + 2.0, area.top() + 0.69 * area.height()),
                        pos2(line_x + 6.0, area.top() + 0.74 * area.height()),
                    ),
                    1.0,
                    key_ink,
                );
            }
        }
        // Legs and pedal lyre.
        for x in [0.30, 0.63] {
            painter.rect_filled(
                Rect::from_min_max(p(x, 0.78), p(x + 0.025, 0.88)),
                1.0,
                wood_edge,
            );
        }
        painter.rect_filled(
            Rect::from_min_max(p(0.455, 0.78), p(0.48, 0.86)),
            1.0,
            wood_edge,
        );
        match lid {
            0 => {
                // Top lid hinged open.
                let flap = vec![p(0.25, 0.16), p(0.28, 0.02), p(0.64, 0.05), p(0.68, 0.16)];
                painter.add(Shape::convex_polygon(
                    flap,
                    lid_fill,
                    Stroke::new(1.0, wood_edge),
                ));
                painter.line_segment([p(0.36, 0.16), p(0.31, 0.05)], Stroke::new(1.0, wood_edge));
            }
            1 => {
                let flap = vec![p(0.25, 0.16), p(0.27, 0.11), p(0.65, 0.12), p(0.68, 0.16)];
                painter.add(Shape::convex_polygon(
                    flap,
                    lid_fill,
                    Stroke::new(1.0, wood_edge),
                ));
            }
            2 => {
                painter.rect_filled(
                    Rect::from_min_max(p(0.25, 0.14), p(0.68, 0.17)),
                    1.0,
                    lid_fill,
                );
            }
            _ => {
                // Lid removed: exposed top rim.
                painter.line_segment([p(0.25, 0.16), p(0.68, 0.16)], Stroke::new(1.0, wood_edge));
            }
        }
    } else {
        // Grand body and curved tail.
        let body = Rect::from_min_max(p(0.08, 0.42), p(0.70, 0.68));
        painter.rect_filled(body, 6.0, wood);
        painter.rect_stroke(body, 6.0, Stroke::new(1.2, wood_edge), StrokeKind::Inside);
        let tail = vec![p(0.70, 0.42), p(0.86, 0.54), p(0.80, 0.68), p(0.70, 0.68)];
        painter.add(Shape::convex_polygon(
            tail,
            wood,
            Stroke::new(1.2, wood_edge),
        ));
        // Keybed.
        painter.rect_filled(
            Rect::from_min_max(p(0.06, 0.66), p(0.74, 0.76)),
            2.0,
            theme::BONE2,
        );
        for i in 0..18 {
            let x = 0.075 + i as f32 * (0.65 / 18.0);
            let line_x = area.left() + x * area.width();
            painter.line_segment(
                [
                    pos2(line_x, area.top() + 0.67 * area.height()),
                    pos2(line_x, area.top() + 0.755 * area.height()),
                ],
                Stroke::new(0.8, key_ink),
            );
            if i % 2 == 1 && i < 17 {
                painter.rect_filled(
                    Rect::from_min_max(
                        pos2(line_x + 2.0, area.top() + 0.67 * area.height()),
                        pos2(line_x + 6.0, area.top() + 0.72 * area.height()),
                    ),
                    1.0,
                    key_ink,
                );
            }
        }
        // Legs.
        for x in [0.13, 0.64] {
            painter.rect_filled(
                Rect::from_min_max(p(x, 0.76), p(x + 0.025, 0.88)),
                1.0,
                wood_edge,
            );
        }
        // String line inside the open body.
        if lid != 3 {
            for i in 0..5 {
                let y = 0.46 + i as f32 * 0.035;
                painter.line_segment(
                    [p(0.14, y), p(0.66, y)],
                    Stroke::new(0.6, theme::TEXT_MUTED),
                );
            }
        }
        match lid {
            0 => {
                // Open lid raised on its prop stick.
                let flap = vec![p(0.09, 0.42), p(0.15, 0.16), p(0.86, 0.28), p(0.86, 0.54)];
                painter.add(Shape::convex_polygon(
                    flap,
                    lid_fill,
                    Stroke::new(1.0, wood_edge),
                ));
                painter.line_segment([p(0.48, 0.42), p(0.31, 0.27)], Stroke::new(1.2, wood_edge));
            }
            1 => {
                let flap = vec![p(0.09, 0.42), p(0.12, 0.34), p(0.86, 0.44), p(0.86, 0.54)];
                painter.add(Shape::convex_polygon(
                    flap,
                    lid_fill,
                    Stroke::new(1.0, wood_edge),
                ));
            }
            2 => {
                painter.add(Shape::convex_polygon(
                    vec![p(0.09, 0.42), p(0.86, 0.42), p(0.86, 0.54)],
                    lid_fill,
                    Stroke::new(1.0, wood_edge),
                ));
            }
            _ => {}
        }
    }

    // Three interactive pedals below the case: soft (CC67), sostenuto (CC66), sustain (CC64).
    // They light while their CC is held and can be clicked directly to toggle the live engine CC.
    let soft = pedals[2] >= 64;
    let sost = pedals[1] >= 64;
    let sustain = pedals[0] >= 64;
    let mut toggled = None;
    for (i, (lit, name, cc, tip)) in [
        (
            soft,
            tr("Soft"),
            67u8,
            tr("Soft Pedal (CC67) — click to toggle"),
        ),
        (
            sost,
            tr("Sost."),
            66u8,
            tr("Sostenuto Pedal (CC66) — click to toggle"),
        ),
        (
            sustain,
            tr("Sustain"),
            64u8,
            tr("Sustain Pedal (CC64) — click to toggle"),
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let x = 0.43 + i as f32 * 0.055;
        let pedal_rect = Rect::from_min_max(p(x, 0.885), p(x + 0.038, 0.925));
        let hit = pedal_rect.expand2(vec2(3.0, 5.0));
        let resp = ui
            .interact(
                hit,
                ui.scope_id().with(("physical-pedal", cc)),
                Sense::click(),
            )
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(tip);
        if resp.clicked() {
            toggled = Some((cc, if lit { 0 } else { 127 }));
        }
        let color = if lit {
            theme::accent()
        } else if resp.hovered() {
            theme::active_tokens().card_hover
        } else {
            theme::active_tokens().border
        };
        painter.rect_filled(pedal_rect, 2.0, color);
        painter.rect_stroke(
            pedal_rect,
            2.0,
            if lit || resp.hovered() {
                Stroke::new(1.0, theme::highlight())
            } else {
                theme::BORDER_STROKE
            },
            StrokeKind::Inside,
        );
        painter.text(
            pos2(pedal_rect.center().x, area.bottom() - 2.0),
            Align2::CENTER_BOTTOM,
            name,
            FontId::proportional(7.5),
            if lit {
                theme::accent()
            } else {
                theme::TEXT_MUTED
            },
        );
    }

    // Lid and character readout in the upper right.
    let lid_text = tr(LID_LABELS.get(lid).copied().unwrap_or("Open"));
    let title = if upright {
        tr("Vintage Upright")
    } else {
        tr("Grand Piano")
    };
    painter.text(
        p(0.80, 0.12),
        Align2::RIGHT_CENTER,
        title,
        FontId::proportional(11.0),
        theme::TEXT,
    );
    painter.text(
        p(0.80, 0.22),
        Align2::RIGHT_CENTER,
        format!("{}: {}", tr("Lid"), lid_text),
        FontId::proportional(9.0),
        theme::TEXT_MUTED,
    );
    let preset_name = tr(PRESET_LABELS.get(preset).copied().unwrap_or("Studio Grand"));
    painter.text(
        p(0.80, 0.31),
        Align2::RIGHT_CENTER,
        preset_name,
        FontId::proportional(9.0),
        theme::accent(),
    );
    toggled
}

fn modeled(ui: &mut Ui, doc: &mut StudioInstrumentDoc, kind: Kind) {
    use Kind::*;
    let attack = tr("Attack");
    let decay = tr("Decay");
    let sustain = tr("Sustain");
    let release = tr("Release");
    let volume = tr("Volume");
    let cutoff = tr("Cutoff");
    let resonance = tr("Resonance");
    let wave = tr("Waveform");
    let mix = tr("Mix");
    let tone = tr("Tone");
    if kind == Sculptor {
        section(ui, tr("String Material"), |ui| {
            let pad_width = ui.available_width().clamp(74.0, 230.0);
            let pad_height = if compact(ui) { 74.0 } else { 112.0 };
            xy(
                ui,
                doc,
                kind,
                10,
                9,
                theme::accent(),
                vec2(pad_width, pad_height),
                [tr("Stiffness"), tr("Inner Loss")],
            );
            knobs(
                ui,
                doc,
                kind,
                &[
                    (11, tr("Damping")),
                    (12, tr("Tension")),
                    (26, tr("Pickup A")),
                    (27, tr("Pickup B")),
                    (37, cutoff),
                    (38, resonance),
                ],
            );
        });
        section(ui, tr("Exciter"), |ui| {
            choices(
                ui,
                doc,
                kind,
                201,
                tr("Exciter Type"),
                &[
                    tr("Impulse"),
                    tr("Strike"),
                    tr("Gravity Strike"),
                    tr("Pick"),
                    tr("Bow"),
                    tr("Wide Bow"),
                    tr("Noise"),
                    tr("Blow"),
                ],
            );
            knobs(
                ui,
                doc,
                kind,
                &[
                    (200, tr("Enabled")),
                    (203, tr("Strength")),
                    (204, tr("Timbre")),
                    (207, tr("Position")),
                    (41, attack),
                    (43, decay),
                    (44, sustain),
                    (45, release),
                ],
            );
        });
        return;
    }
    if kind == RetroPoly {
        section(ui, tr("Oscillators"), |ui| {
            choices(
                ui,
                doc,
                kind,
                19,
                tr("Oscillator Type"),
                &[tr("Analog"), tr("Sync"), tr("Wavetable"), tr("FM")],
            );
            let mode = value(doc, kind, 19).round() as u32;
            match mode {
                2 => knobs(
                    ui,
                    doc,
                    kind,
                    &[
                        (96, tr("Wavetable")),
                        (28, tr("Shape")),
                        (30, tr("Shape 2")),
                        (26, mix),
                    ],
                ),
                3 => knobs(
                    ui,
                    doc,
                    kind,
                    &[
                        (77, tr("Harmonic")),
                        (78, tr("Inharmonic")),
                        (79, tr("Shape")),
                        (80, mix),
                    ],
                ),
                _ => knobs(
                    ui,
                    doc,
                    kind,
                    &[
                        (28, wave),
                        (30, tr("Waveform 2")),
                        (26, mix),
                        (33, tr("Detune")),
                    ],
                ),
            }
        });
        section(ui, tr("Filter and Envelope"), |ui| {
            knobs(
                ui,
                doc,
                kind,
                &[
                    (36, cutoff),
                    (37, resonance),
                    (61, attack),
                    (62, decay),
                    (63, sustain),
                    (64, release),
                    (4, volume),
                ],
            )
        });
        return;
    }
    if kind == Tonewheel {
        section(ui, tr("Voicing"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (lbl, drawbars) in [
                    (tr("Tonewheel Organ"), [8u8, 8, 8, 0, 0, 0, 0, 0, 0]),
                    (tr("Pipe Organ"), [8, 6, 8, 8, 4, 6, 4, 3, 6]),
                    (tr("Reed Organ"), [8, 0, 8, 6, 4, 2, 2, 0, 0]),
                ] {
                    if ui.button(lbl).clicked() {
                        for (id, level) in drawbars.into_iter().enumerate() {
                            if let Some(p) = kind.parameter(id as u32) {
                                let v = p.min + (p.max - p.min) * (f32::from(level) / 8.0);
                                set(doc, kind, id as u32, v);
                            }
                        }
                    }
                }
            });
        });
        section(ui, tr("Drawbars"), |ui| {
            ui.horizontal_wrapped(|ui| {
                for (id, length) in [
                    "16'", "5 1/3'", "8'", "4'", "2 2/3'", "2'", "1 3/5'", "1 1/3'", "1'",
                ]
                .into_iter()
                .enumerate()
                {
                    knob(ui, doc, kind, id as u32, length);
                }
            });
        });
    }
    let controls: Vec<_> = match kind {
        MonoOne => vec![
            (0, wave),
            (3, mix),
            (4, cutoff),
            (5, resonance),
            (7, tr("Drive")),
            (14, attack),
            (15, decay),
            (16, sustain),
            (17, release),
        ],
        Trio => vec![
            (15, wave),
            (20, tr("Waveform 2")),
            (25, tr("Waveform 3")),
            (12, tr("Transpose")),
            (13, tr("Detune")),
            (32, cutoff),
            (33, resonance),
            (109, attack),
            (110, decay),
            (112, sustain),
            (113, release),
        ],
        Ensemble => vec![
            (0, wave),
            (4, cutoff),
            (5, resonance),
            (8, attack),
            (9, release),
            (10, volume),
        ],
        BassMono => vec![
            (0, mix),
            (3, cutoff),
            (4, resonance),
            (8, decay),
            (10, volume),
        ],
        PolySix => vec![
            (0, wave),
            (9, cutoff),
            (10, resonance),
            (14, attack),
            (15, decay),
            (16, sustain),
            (17, release),
            (18, volume),
        ],
        FmTwo => vec![
            (5, tr("Modulator Harmonic")),
            (7, wave),
            (8, tr("Carrier Harmonic")),
            (11, tr("FM Intensity")),
            (12, attack),
            (13, decay),
            (14, sustain),
            (15, release),
            (17, tr("Depth")),
        ],
        ElectricKeys => vec![
            (1, decay),
            (2, release),
            (3, tr("Bell Volume")),
            (4, tr("Damper Volume")),
            (7, tr("Stereo")),
            (10, tr("Warmth")),
            (11, tr("Treble")),
            (12, tr("Bass")),
            (13, tr("Drive")),
        ],
        Clav => vec![
            (1, tr("Bright")),
            (2, tr("Treble")),
            (3, tr("Mid")),
            (4, tr("Soft")),
            (5, decay),
            (6, release),
            (7, tr("Damper")),
            (8, tr("Stiffness")),
            (9, tr("Velocity Sensitivity")),
        ],
        Tonewheel => vec![
            (9, tr("Percussion")),
            (11, decay),
            (12, volume),
            (16, tr("Leakage")),
            (17, tr("Drive")),
        ],
        TapeKeys => vec![
            (1, volume),
            (2, tone),
            (4, mix),
            (5, attack),
            (6, release),
            (9, tr("Transpose")),
            (11, tr("Tape Speed")),
        ],
        Piano => vec![
            (1, tr("Stereo Mic A")),
            (4, tr("Mic A")),
            (2, tr("Stereo Mic B")),
            (5, tr("Mic B")),
            (3, tr("Mono Mic")),
            (6, tr("Mono Mic On")),
            (7, volume),
            (8, tr("Pedal Noise")),
            (9, tr("Key Noise")),
            (11, tr("Sympathetic Resonance")),
        ],
        Strings => vec![
            (1, attack),
            (2, release),
            (3, cutoff),
            (4, resonance),
            (10, volume),
            (13, tr("Articulation")),
        ],
        Horns => vec![
            (1, attack),
            (2, release),
            (5, tr("Vibrato")),
            (6, tr("Humanize")),
            (7, tr("Key Click")),
            (10, volume),
            (13, tr("Articulation")),
        ],
        Bass => vec![
            (1, tr("Playing Style")),
            (2, tr("Mute")),
            (3, tr("Definition")),
            (4, volume),
            (10, tr("Pickup Volume")),
            (11, tone),
            (20, tr("Bass")),
            (21, tr("Treble")),
            (44, tr("Articulation")),
        ],
        Alchemist | Sculptor | RetroPoly | PhysicalPiano => Vec::new(),
    };
    section(ui, tr("Instrument Controls"), |ui| {
        knobs(ui, doc, kind, &controls)
    });
}
