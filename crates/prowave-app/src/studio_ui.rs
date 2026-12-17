// SPDX-License-Identifier: GPL-3.0-or-later
//! Studio Matte controls for the bramble-apps/echoes-pro-studio engines (GPL-3.0).

use crate::daw_knob::{self, DawKnobConfig, DawKnobStyle};
use crate::i18n::{tr, trf};
use crate::model::{Project, Track, TrackKind};
use crate::{theme, widgets, UiState};
use egui::{vec2, Context, RichText, Sense, Ui};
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
}

impl Editor {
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
    let editor = &mut s.studio_editor;
    let Some(owner) = editor.owner else { return };
    let Some(track) = project
        .tracks
        .iter_mut()
        .find(|t| t.live_cells.id() == owner)
    else {
        *editor = Editor::default();
        return;
    };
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
    } else {
        vec2(640.0, 640.0)
    };
    crate::window_place::floating(ctx, window, preferred, vec2(270.0, 190.0))
        .id(egui::Id::unique(("studio-instrument", owner)))
        .open(&mut open)
        .frame(crate::fx_ui::studio_window(ctx))
        .show(ctx, |ui| {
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
        .fill(theme::CHROME_BG)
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
        daw_knob::format_value(unit, v)
    });
    if result.changed {
        set(doc, kind, id, result.value);
    }
    result.response.on_hover_text(title);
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
                g.rect_filled(rect, 6, theme::CANVAS_BG);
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
        Alchemist | Sculptor | RetroPoly => Vec::new(),
    };
    section(ui, tr("Instrument Controls"), |ui| {
        knobs(ui, doc, kind, &controls)
    });
}
