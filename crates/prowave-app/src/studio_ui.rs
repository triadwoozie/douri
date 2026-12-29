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
        vec2(900.0, 610.0)
    } else if kind == Kind::Ensemble {
        vec2(660.0, 300.0)
    } else if kind == Kind::Clav {
        vec2(760.0, 560.0)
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
            } else if kind == Kind::PhysicalPiano {
                if let Some((cc, val)) =
                    physical_piano(ui, doc, pedals, editor.capture_details)
                {
                    s.audition.push(crate::piano_roll::Audition::Control {
                        track: track_idx.min(usize::from(u16::MAX)) as u16,
                        number: cc,
                        value: u16::from(val),
                    });
                }
            } else if kind == Kind::Ensemble {
                ensemble_synth(ui, doc);
            } else if kind == Kind::Clav {
                pickup_clav(ui, doc);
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
) -> Option<(u8, u8)> {
    let kind = Kind::PhysicalPiano;
    let mode_id = ui.scope_id().with("physical-piano-details");
    let mut details: bool = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_insert_with(mode_id, || capture_details));

    ui.horizontal_wrapped(|ui| {
        // Header: instrument preset, Main | Details toggle, and quality.
        ui.label(RichText::new(tr("Instrument Preset")).color(theme::TEXT_MUTED));
        let current = value(doc, kind, piano::PRESET).round() as usize;
        egui::ComboBox::from_id_salt(ui.scope_id().with("physical-preset"))
            .selected_text(tr(PRESET_LABELS
                .get(current)
                .copied()
                .unwrap_or("Studio Grand")))
            .show_ui(ui, |ui| {
                for (i, label) in PRESET_LABELS.iter().enumerate() {
                    if ui.selectable_label(current == i, tr(label)).clicked() {
                        apply_physical_preset(doc, i);
                    }
                }
            });
        ui.separator();
        if ui.selectable_label(!details, tr("Main")).clicked() {
            details = false;
        }
        if ui.selectable_label(details, tr("Details")).clicked() {
            details = true;
        }
        ui.separator();
        ui.label(RichText::new(tr("Quality")).color(theme::TEXT_MUTED));
        let quality = value(doc, kind, piano::QUALITY).round() as i32;
        for (i, label) in ["Light", "Balanced", "Full"].iter().enumerate() {
            if ui
                .selectable_label(quality == i as i32, tr(label))
                .clicked()
            {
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

fn pickup_clav(ui: &mut Ui, doc: &mut StudioInstrumentDoc) {
    let kind = Kind::Clav;
    let tokens = theme::active_tokens();
    let tab_id = ui.scope_id().with("pickup-clav-tab");
    let mut tab: u8 = ui
        .ctx()
        .data_mut(|d| *d.get_temp_mut_or_insert_with(tab_id, || 0u8));

    // Top bar: Model selector badge on the left, Main | Effects | Details tabs on the right.
    const CLAV_MODELS: &[&str] = &[
        "Bell", "Classic 1", "Classic 2", "Dulcimer", "Funk", "Harpsi 1", "Harpsi 2",
        "Mellow", "Plectrum 1", "Plectrum 2", "Sitar", "Worn 1", "Worn 2", "Wood",
    ];
    let cur_model = (value(doc, kind, 23).round() as usize).min(CLAV_MODELS.len() - 1);
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt(ui.scope_id().with("clav-model"))
            .selected_text(RichText::new(CLAV_MODELS[cur_model]).strong().size(14.0))
            .width(170.0)
            .show_ui(ui, |ui| {
                for (i, label) in CLAV_MODELS.iter().enumerate() {
                    if ui.selectable_label(cur_model == i, *label).clicked() {
                        set(doc, kind, 23, i as f32);
                    }
                }
            });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            for (idx, lbl) in [(2u8, tr("Details")), (1u8, tr("Effects")), (0u8, tr("Main"))] {
                let active = tab == idx;
                let btn = egui::Button::new(
                    RichText::new(lbl)
                        .small()
                        .color(if active { tokens.text_primary } else { tokens.text_muted }),
                )
                .fill(if active { tokens.accent_tint } else { tokens.well_bg })
                .stroke(Stroke::new(
                    1.0,
                    if active { tokens.accent_highlight } else { theme::BORDER },
                ))
                .min_size(vec2(68.0, 24.0));
                if ui.add(btn).clicked() {
                    tab = idx;
                }
            }
        });
    });
    ui.ctx().data_mut(|d| d.insert_temp(tab_id, tab));
    ui.add_space(6.0);

    if tab == 2 {
        section(ui, tr("String & Pickup Modeling"), |ui| {
            ui.horizontal_wrapped(|ui| {
                knobs(
                    ui,
                    doc,
                    kind,
                    &[
                        (5, tr("Decay")),
                        (6, tr("Release")),
                        (8, tr("Stiffness")),
                        (31, tr("Brilliance")),
                        (10, tr("Click Intensity")),
                        (9, tr("Velocity Sensitivity")),
                        (46, tr("Inharmonicity")),
                        (51, tr("Warmth")),
                    ],
                );
            });
        });
        ui.add_space(6.0);
        section(ui, tr("Pickup Geometry"), |ui| {
            ui.horizontal_wrapped(|ui| {
                knobs(
                    ui,
                    doc,
                    kind,
                    &[
                        (24, tr("Upper Pos")),
                        (25, tr("Upper Angle")),
                        (26, tr("Lower Pos")),
                        (27, tr("Lower Angle")),
                        (28, tr("Key Spread")),
                        (29, tr("Pickup Spread")),
                        (49, tr("Tune")),
                    ],
                );
            });
        });
        return;
    }

    // Upper 4-module Effects rack (Wah, Compressor, Distortion, Modulation) with master power.
    const WAH_MODES: &[&str] = &[
        "Classic Wah", "Retro Wah", "Modern Wah", "Opto Wah 1",
        "Opto Wah 2", "Resonant LP", "Resonant HP", "Peak",
    ];
    const MOD_MODES: &[&str] = &["Phaser", "Flanger", "Chorus"];
    const ORDERS: &[&str] = &[
        "Dist-Mod-Wah", "Dist-Wah-Mod", "Mod-Dist-Wah",
        "Mod-Wah-Dist", "Wah-Dist-Mod", "Wah-Mod-Dist",
    ];

    let fx_master = value(doc, kind, 33) >= 0.5;
    ui.horizontal(|ui| {
        let pwr = egui::Button::new(
            RichText::new(tr("FX"))
                .small()
                .strong()
                .color(if fx_master { tokens.text_primary } else { tokens.text_muted }),
        )
        .fill(if fx_master { tokens.accent_active } else { tokens.well_bg })
        .stroke(Stroke::new(
            1.0,
            if fx_master { tokens.accent_highlight } else { theme::BORDER },
        ))
        .min_size(vec2(32.0, 22.0));
        if ui.add(pwr).clicked() {
            set(doc, kind, 33, if fx_master { 0.0 } else { 1.0 });
        }
        if tab == 1 {
            let ord = (value(doc, kind, 36).round() as usize).min(ORDERS.len() - 1);
            ui.label(RichText::new(tr("Effect Order")).small().color(tokens.text_muted));
            egui::ComboBox::from_id_salt(ui.scope_id().with("clav-fx-order"))
                .selected_text(ORDERS[ord])
                .width(120.0)
                .show_ui(ui, |ui| {
                    for (i, label) in ORDERS.iter().enumerate() {
                        if ui.selectable_label(ord == i, *label).clicked() {
                            set(doc, kind, 36, i as f32);
                        }
                    }
                });
        }
    });
    ui.add_space(4.0);

    ui.columns(4, |cols| {
        for col in cols.iter_mut() {
            col.set_min_height(216.0);
        }
        // Wah
        section(&mut cols[0], tr("Wah"), |ui| {
            let on = value(doc, kind, 11) >= 0.5;
            if ui.add(egui::Button::selectable(on, tr("On"))).clicked() {
                set(doc, kind, 11, if on { 0.0 } else { 1.0 });
            }
            let wm = (value(doc, kind, 39).round() as usize).min(WAH_MODES.len() - 1);
            egui::ComboBox::from_id_salt(ui.scope_id().with("clav-wah-mode"))
                .selected_text(WAH_MODES[wm])
                .width(ui.available_width().max(72.0))
                .show_ui(ui, |ui| {
                    for (i, label) in WAH_MODES.iter().enumerate() {
                        if ui.selectable_label(wm == i, *label).clicked() {
                            set(doc, kind, 39, i as f32);
                        }
                    }
                });
            ui.add_space(4.0);
            knobs(ui, doc, kind, &[(12, tr("Range")), (40, tr("Envelope"))]);
        });
        // Compressor
        section(&mut cols[1], tr("Compressor"), |ui| {
            let on = value(doc, kind, 34) >= 0.5;
            if ui.add(egui::Button::selectable(on, tr("On"))).clicked() {
                set(doc, kind, 34, if on { 0.0 } else { 1.0 });
            }
            ui.add_space(4.0);
            knobs(ui, doc, kind, &[(35, tr("Ratio"))]);
        });
        // Distortion
        section(&mut cols[2], tr("Distortion"), |ui| {
            let on = value(doc, kind, 13) >= 0.5;
            if ui.add(egui::Button::selectable(on, tr("On"))).clicked() {
                set(doc, kind, 13, if on { 0.0 } else { 1.0 });
            }
            ui.add_space(4.0);
            knobs(ui, doc, kind, &[(14, tr("Gain")), (38, tr("Tone"))]);
        });
        // Modulation
        section(&mut cols[3], tr("Modulation"), |ui| {
            ui.horizontal(|ui| {
                let on = value(doc, kind, 15) >= 0.5;
                if ui.add(egui::Button::selectable(on, tr("On"))).clicked() {
                    set(doc, kind, 15, if on { 0.0 } else { 1.0 });
                }
                let sync = value(doc, kind, 32) >= 0.5;
                if ui.add(egui::Button::selectable(sync, tr("Sync"))).clicked() {
                    set(doc, kind, 32, if sync { 0.0 } else { 1.0 });
                }
            });
            let mm = (value(doc, kind, 30).round() as usize).min(MOD_MODES.len() - 1);
            egui::ComboBox::from_id_salt(ui.scope_id().with("clav-mod-mode"))
                .selected_text(MOD_MODES[mm])
                .width(ui.available_width().max(72.0))
                .show_ui(ui, |ui| {
                    for (i, label) in MOD_MODES.iter().enumerate() {
                        if ui.selectable_label(mm == i, *label).clicked() {
                            set(doc, kind, 30, i as f32);
                        }
                    }
                });
            ui.add_space(4.0);
            knobs(ui, doc, kind, &[(17, tr("Intensity")), (16, tr("Rate"))]);
        });
    });

    ui.add_space(8.0);

    // Lower hardware strip: FILTER (Brilliant, Treble, Medium, Soft) | PICKUP (C/D, A/B) | VOLUME | DAMPER.
    let wiring = (value(doc, kind, 0).round() as u8).min(3);
    // 0: Lower (AC), 1: Upper (BC), 2: Lower - Upper (AD), 3: Lower + Upper (BD)
    let is_upper = (wiring & 1) != 0; // false = A, true = B
    let is_diff_or_sum = (wiring & 2) != 0; // false = C, true = D

    section(ui, tr("Controls"), |ui| {
        ui.horizontal(|ui| {
            // Recessed Filter & Pickup rocker switch bank.
            let bank_w = 276.0;
            let bank_h = 98.0;
            let (bank_rect, _) = ui.allocate_exact_size(vec2(bank_w, bank_h), Sense::hover());
            let painter = ui.painter().clone();
            painter.rect_filled(bank_rect, 5.0, tokens.canvas_bg);
            painter.rect_stroke(bank_rect, 5.0, theme::BORDER_STROKE, StrokeKind::Inside);

            painter.text(
                pos2(bank_rect.left() + 92.0, bank_rect.top() + 9.0),
                Align2::CENTER_CENTER,
                tr("Filter"),
                FontId::proportional(9.5),
                tokens.text_muted,
            );
            painter.text(
                pos2(bank_rect.left() + 226.0, bank_rect.top() + 9.0),
                Align2::CENTER_CENTER,
                tr("Pickup"),
                FontId::proportional(9.5),
                tokens.text_muted,
            );

            let sw_top = bank_rect.top() + 20.0;
            let sw_h = 68.0;
            let sw_w = 36.0;
            let gap = 6.0;
            let x0 = bank_rect.left() + 14.0;

            let filter_defs: [(u32, &str); 4] = [
                (1, "BRILL."),
                (2, "TREBLE"),
                (3, "MEDIUM"),
                (4, "SOFT"),
            ];
            for (i, (pid, lbl)) in filter_defs.iter().enumerate() {
                let on = value(doc, kind, *pid) >= 0.5;
                let r = Rect::from_min_size(pos2(x0 + i as f32 * (sw_w + gap), sw_top), vec2(sw_w, sw_h));
                let resp = ui
                    .interact(r, ui.scope_id().with(("clav-rocker", *pid)), Sense::click())
                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                if resp.clicked() {
                    set(doc, kind, *pid, if on { 0.0 } else { 1.0 });
                }
                let fill = if on {
                    tokens.well_bg.lerp_to_gamma(tokens.text_primary, 0.24)
                } else {
                    tokens.panel_fill
                };
                painter.rect_filled(r, 3.0, fill);
                painter.rect_stroke(
                    r,
                    3.0,
                    if on {
                        Stroke::new(1.0, tokens.accent_highlight)
                    } else if resp.hovered() {
                        Stroke::new(1.0, tokens.text_muted)
                    } else {
                        theme::BORDER_STROKE
                    },
                    StrokeKind::Inside,
                );
                // Active top bevel strip.
                let bar_y = if on { r.top() + 3.0 } else { r.bottom() - 6.0 };
                painter.rect_filled(
                    Rect::from_min_size(pos2(r.left() + 5.0, bar_y), vec2(r.width() - 10.0, 3.0)),
                    1.0,
                    if on { tokens.accent_active } else { theme::BORDER },
                );
                painter.text(
                    r.center(),
                    Align2::CENTER_CENTER,
                    *lbl,
                    FontId::proportional(8.0),
                    if on { tokens.text_primary } else { tokens.text_muted },
                );
            }

            // Pickup dual-position rocker switches: C/D and A/B.
            let px0 = x0 + 4.0 * (sw_w + gap) + 12.0;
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
                    let next = wiring ^ bit;
                    set(doc, kind, 0, f32::from(next));
                }
                painter.rect_filled(
                    r,
                    3.0,
                    tokens.well_bg.lerp_to_gamma(tokens.text_primary, 0.14),
                );
                painter.rect_stroke(
                    r,
                    3.0,
                    if resp.hovered() {
                        Stroke::new(1.0, tokens.accent_highlight)
                    } else {
                        theme::BORDER_STROKE
                    },
                    StrokeKind::Inside,
                );
                let mid_y = r.center().y;
                painter.line_segment(
                    [pos2(r.left() + 4.0, mid_y), pos2(r.right() - 4.0, mid_y)],
                    Stroke::new(1.0, tokens.canvas_bg),
                );
                painter.text(
                    pos2(r.center().x, r.top() + 17.0),
                    Align2::CENTER_CENTER,
                    top_lbl,
                    FontId::proportional(10.0),
                    if top_on { tokens.accent_highlight } else { tokens.text_muted },
                );
                painter.text(
                    pos2(r.center().x, r.bottom() - 17.0),
                    Align2::CENTER_CENTER,
                    bot_lbl,
                    FontId::proportional(10.0),
                    if !top_on { tokens.accent_highlight } else { tokens.text_muted },
                );
            }

            ui.add_space(28.0);
            // Center Volume knob (param 20).
            ui.vertical(|ui| {
                ui.add_space(14.0);
                knob_with_help(
                    ui,
                    doc,
                    kind,
                    20,
                    tr("Volume"),
                    Some(tr("Master output level (-40 to +12 dB).")),
                );
            });

            ui.add_space(36.0);
            // Right vertical Damper slider (param 7).
            ui.vertical(|ui| {
                ui.label(RichText::new(tr("Damper")).small().color(tokens.text_muted));
                let mut damper = value(doc, kind, 7).clamp(0.0, 1.0);
                let (track_r, resp) = ui.allocate_exact_size(vec2(26.0, 76.0), Sense::click_and_drag());
                if resp.dragged() || resp.clicked() {
                    if let Some(pt) = resp.interact_pointer_pos() {
                        damper = (1.0 - (pt.y - track_r.top()) / track_r.height()).clamp(0.0, 1.0);
                        set(doc, kind, 7, damper);
                    }
                }
                let p = ui.painter();
                let slot = Rect::from_center_size(track_r.center(), vec2(4.0, track_r.height() - 6.0));
                p.rect_filled(slot, 2.0, tokens.canvas_bg);
                let thumb_y = slot.bottom() - damper * slot.height();
                let thumb = Rect::from_center_size(pos2(slot.center().x, thumb_y), vec2(14.0, 22.0));
                p.rect_filled(
                    thumb,
                    3.0,
                    tokens.well_bg.lerp_to_gamma(tokens.text_primary, 0.36),
                );
                p.rect_stroke(
                    thumb,
                    3.0,
                    Stroke::new(1.0, tokens.text_primary.gamma_multiply(0.32)),
                    StrokeKind::Inside,
                );
                p.line_segment(
                    [pos2(thumb.left() + 2.0, thumb_y), pos2(thumb.right() - 2.0, thumb_y)],
                    Stroke::new(1.2, tokens.accent_highlight),
                );
            });
        });
    });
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
                        theme::BORDER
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

fn physical_main(
    ui: &mut Ui,
    doc: &mut StudioInstrumentDoc,
    pedals: [u8; 3],
) -> Option<(u8, u8)> {
    let kind = Kind::PhysicalPiano;
    let tokens = theme::active_tokens();
    let mut toggled = None;

    let stage_w = ui.available_width().max(640.0);
    let stage_h = (stage_w * 0.56).clamp(390.0, 495.0);
    let (stage_rect, _) = ui.allocate_exact_size(vec2(stage_w, stage_h), Sense::hover());

    // Paint centered hero image with slight Gaussian blur on the left/right edges.
    let painter = ui.painter_at(stage_rect);
    painter.rect_filled(stage_rect, 8.0, tokens.canvas_bg);
    if let Some(tex) = physical_piano_texture(ui.ctx()) {
        let tex_size = tex.size_vec2();
        let scale = (stage_rect.width() / tex_size.x).max(stage_rect.height() / tex_size.y);
        let draw_size = tex_size * scale;
        let dx = ((draw_size.x - stage_rect.width()) * 0.5) / draw_size.x;
        let dy = ((draw_size.y - stage_rect.height()) * 0.5) / draw_size.y;
        let uv = Rect::from_min_max(pos2(dx, dy), pos2(1.0 - dx, 1.0 - dy));
        painter.image(tex.id(), stage_rect, uv, egui::Color32::WHITE);
    }
    painter.rect_stroke(stage_rect, 8.0, theme::BORDER_STROKE, StrokeKind::Inside);

    let pad = 12.0;
    let side_w = ((stage_w * 0.31).clamp(220.0, 278.0)).floor();
    let glass_frame = egui::Frame::NONE
        .fill(tokens.canvas_bg.gamma_multiply(0.68))
        .stroke(Stroke::new(1.0, tokens.text_primary.gamma_multiply(0.14)))
        .corner_radius(egui::CornerRadius::same(8))
        .inner_margin(egui::Margin::same(10));

    // Left column: Mic Mixer (Stereo Mic A, Stereo Mic B, Mono Mic) + Main Volume knob.
    let left_rect = Rect::from_min_max(
        pos2(stage_rect.left() + pad, stage_rect.top() + pad),
        pos2(stage_rect.left() + pad + side_w, stage_rect.bottom() - pad),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(left_rect), |ui| {
        glass_frame.show(ui, |ui| {
            ui.set_width((side_w - 20.0).max(160.0));
            ui.label(
                RichText::new(tr("Mic Mixer"))
                    .small()
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let col_w = ((side_w - 32.0) / 3.0).max(52.0);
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
                        ui.set_width(col_w);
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
            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.vertical_centered(|ui| {
                knob_with_help(
                    ui,
                    doc,
                    kind,
                    piano::MAIN_VOLUME,
                    tr("Main Volume"),
                    Some(tr("Post-room, post-EQ output level (dB).")),
                );
            });
        });
    });

    // Right column: Mechanics & Resonance + Body & Room.
    let right_rect = Rect::from_min_max(
        pos2(stage_rect.right() - pad - side_w, stage_rect.top() + pad),
        pos2(stage_rect.right() - pad, stage_rect.bottom() - pad),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(right_rect), |ui| {
        glass_frame.show(ui, |ui| {
            ui.set_width((side_w - 20.0).max(160.0));
            ui.label(
                RichText::new(tr("Mechanics & Resonance"))
                    .small()
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(6.0);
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
                ] {
                    knob_with_help(ui, doc, kind, id, title, Some(help));
                }
            });
            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(
                RichText::new(tr("Body & Room"))
                    .small()
                    .strong()
                    .color(tokens.text_primary),
            );
            ui.add_space(4.0);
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
    });

    // Bottom-center floating Pedals bar (clear of the centered grand piano artwork).
    let pedal_bar_w = 300.0;
    let pedal_bar_h = 44.0;
    let pedal_rect = Rect::from_center_size(
        pos2(stage_rect.center().x, stage_rect.bottom() - pad - pedal_bar_h * 0.5),
        vec2(pedal_bar_w, pedal_bar_h),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(pedal_rect), |ui| {
        glass_frame.show(ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                let soft = pedals[2] >= 64;
                let sost = pedals[1] >= 64;
                let sustain = pedals[0] >= 64;
                for (lit, name, cc, tip) in [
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
                ] {
                    let label = format!("{name} (CC{cc})");
                    if ui
                        .add(egui::Button::selectable(lit, label))
                        .on_hover_text(tip)
                        .clicked()
                    {
                        toggled = Some((cc, if lit { 0 } else { 127 }));
                    }
                }
            });
        });
    });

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
    painter.rect_filled(track, 3.0, theme::CANVAS_BG);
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
    painter.rect_filled(rect, 6.0, theme::CANVAS_BG);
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
    let wood = theme::CARD_BG;
    let wood_edge = theme::BORDER;
    let key_ivory = theme::BONE2;
    let key_ink = theme::INK;
    let lid_fill = theme::CARD_HOVER;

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
            theme::CARD_HOVER
        } else {
            theme::BORDER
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
