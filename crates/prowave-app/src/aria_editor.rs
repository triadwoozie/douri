//! Docked vocal editor. The setup window and render workers live in `aria_track`.
//!
//! Pitch curve, vibrato envelope/handles, timing markers (`preutterance` / `overlap`), and
//! inline lyric/phoneme workflows are adapted from `stakira/OpenUtau` (MIT) and
//! `cadencii/cadencii` (kbinani, GPL-3.0).

use crate::aria_track;
use crate::daw_knob::{self, DawKnobConfig, DawKnobStyle};
use crate::i18n::{tr, trf};
use crate::model::{Note, Project, Region, TrackKind};
use crate::piano_tools::{self, Tool as PianoTool};
use crate::snap_grid::{self, NoteGrid};
use crate::tracks_area::{self, Snap};
use crate::{theme, Bottom, UiState};
use egui::{pos2, vec2, Align2, FontId, Id, Pos2, Rect, Sense, Stroke, StrokeKind, Ui};
use prowave_project::aria::{NoteData, Parameter, Phonemizer};
use std::collections::BTreeSet;
use std::sync::Arc;

const TAB_HEIGHT: f32 = 26.0;
const TICKS: f32 = 480.0;
const MIN_NOTE: f32 = 1.0 / TICKS;

type Target = (usize, usize);

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum Tool {
    #[default]
    Pointer,
    Pencil,
    Scissors,
    Curve,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum DrawMode {
    #[default]
    Nodes,
    Freehand,
}

struct Drag {
    anchor: Pos2,
    snap_anchor: f32,
    notes: Vec<(usize, Note)>,
    resize: bool,
}

pub struct AriaDock {
    active: Option<(usize, Option<Target>)>,
    target: Option<Target>,
    linked: bool,
    catch: bool,
    catch_jump: bool,
    selected: BTreeSet<usize>,
    focus: Option<usize>,
    inline: Option<usize>,
    drag: Option<Drag>,
    tool: Tool,
    draw_mode: DrawMode,
    parameter: Parameter,
    batch: String,
    show_timing: bool,
    show_pitch: bool,
    pub show_inspector: bool,
    pub audition: bool,
    ghost_track: Option<usize>,
    beat_px: f32,
    key_h: f32,
    scroll: f32,
    center_pitch: Option<f32>,
}

impl Default for AriaDock {
    fn default() -> Self {
        Self {
            active: None,
            target: None,
            linked: true,
            catch: false,
            catch_jump: false,
            selected: BTreeSet::new(),
            focus: None,
            inline: None,
            drag: None,
            tool: Tool::Pointer,
            draw_mode: DrawMode::Nodes,
            parameter: Parameter::Velocity,
            batch: String::new(),
            show_timing: true,
            show_pitch: true,
            show_inspector: false,
            audition: true,
            ghost_track: None,
            beat_px: 84.0,
            key_h: 16.0,
            scroll: 0.0,
            center_pitch: None,
        }
    }
}

impl AriaDock {
    pub(crate) fn stage_for_capture(&mut self) {
        self.select(3, false);
        self.parameter = Parameter::PitchBend;
        self.center_pitch = Some(66.5);
        self.key_h = 19.0;
        self.beat_px = 66.0;
    }

    pub fn reset_notes(&mut self) {
        self.selected.clear();
        self.focus = None;
        self.inline = None;
        self.drag = None;
        self.center_pitch = None;
    }

    pub(crate) fn select(&mut self, index: usize, additive: bool) {
        if additive {
            if !self.selected.insert(index) {
                self.selected.remove(&index);
            }
        } else {
            self.selected.clear();
            self.selected.insert(index);
        }
        self.focus = if self.selected.contains(&index) {
            Some(index)
        } else {
            self.selected.last().copied()
        };
    }

    pub fn target(&self, p: &Project) -> Option<Target> {
        self.target.filter(|&(t, r)| {
            p.tracks
                .get(t)
                .filter(|track| track.kind == TrackKind::Aria)
                .and_then(|track| track.regions.get(r))
                .is_some_and(|region| !region.is_audio())
        })
    }

    pub fn forget_target(&mut self) {
        self.target = None;
        self.active = None;
        self.reset_notes();
    }
}

pub fn route(p: &Project, s: &mut UiState) {
    let current = aria_track::selected(p, s);
    let active = aria_track::active_track(p, s).map(|track| (track, current));
    let dock = &mut s.aria_dock;
    if active.is_some()
        && active != dock.active
        && !matches!(s.bottom, Bottom::Score | Bottom::Lists)
    {
        s.bottom = Bottom::Aria;
    } else if active.is_none() && s.bottom == Bottom::Aria {
        s.bottom = Bottom::PianoRoll;
    }
    dock.active = active;
    if (dock.linked || dock.target(p).is_none()) && dock.target != current {
        dock.target = current;
        dock.reset_notes();
        dock.scroll = 0.0;
    }
}

fn tab_rects(ui: &Ui, area: Rect) -> [(&'static str, Rect); 3] {
    let labels = [tr("Piano Roll"), tr("Step Sequencer"), tr("Aria")];
    let widths = labels.map(|label| {
        ui.painter()
            .layout_no_wrap(label.into(), FontId::proportional(12.5), theme::TEXT)
            .size()
            .x
            + 28.0
    });
    // Preserve the existing Piano Roll/Step Sequencer switcher's positions.
    let mut x = area.center().x - (widths[0] + widths[1]) * 0.5;
    std::array::from_fn(|i| {
        let rect =
            Rect::from_min_size(pos2(x, area.top() + 3.0), vec2(widths[i], TAB_HEIGHT - 6.0));
        x += widths[i];
        (labels[i], rect)
    })
}

fn tab(ui: &Ui, label: &str, rect: Rect, selected: bool) -> bool {
    let response = ui.interact(
        rect,
        ui.scope_id().with(("aria_tab", label)),
        Sense::click(),
    );
    if selected || response.hovered() {
        ui.painter().rect_filled(
            rect,
            4,
            if selected {
                theme::accent()
            } else {
                theme::active_tokens().card_hover
            },
        );
    }
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.5),
        if selected {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        },
    );
    response.clicked()
}

pub fn tab_from_piano(ui: &Ui, area: Rect, p: &Project, s: &mut UiState) {
    if aria_track::active_track(p, s).is_none() {
        return;
    }
    let (label, rect) = tab_rects(ui, area)[2];
    if tab(ui, label, rect, false) {
        s.bottom = Bottom::Aria;
    }
}

fn label(parameter: Parameter) -> &'static str {
    match parameter {
        Parameter::Velocity => tr("Velocity"),
        Parameter::Expression => tr("Expression"),
        Parameter::Air => tr("Air"),
        Parameter::Character => tr("Character"),
        Parameter::Attack => tr("Attack"),
        Parameter::PitchBend => tr("Pitch Bend"),
    }
}

fn short_label(parameter: Parameter) -> &'static str {
    match parameter {
        Parameter::Velocity => "Vel",
        Parameter::Expression => "EXP",
        Parameter::Air => "AIR",
        Parameter::Character => "CHA",
        Parameter::Attack => "ATK",
        Parameter::PitchBend => "PITD",
    }
}

fn phonemizer_label(mode: Phonemizer) -> &'static str {
    match mode {
        Phonemizer::Auto => tr("Auto"),
        Phonemizer::JaVcv => "JA VCV",
        Phonemizer::JaCvvc => "JA CVVC",
        Phonemizer::EnArpasing => "EN Arpasing",
    }
}

fn batch_lyrics(region: &mut Region, dock: &AriaDock) -> bool {
    let mut order: Vec<_> = (0..region.notes.len())
        .filter(|i| dock.selected.is_empty() || dock.selected.contains(i))
        .collect();
    order.sort_by(|&a, &b| region.notes[a].start.total_cmp(&region.notes[b].start));
    let mut changed = false;
    for (i, word) in order.into_iter().zip(dock.batch.split_whitespace()) {
        let note = &mut region.notes[i];
        let lyric = crate::lyrics::Lyric::new(word);
        if note.lyric != lyric {
            note.lyric = lyric;
            note.phoneme = Default::default();
            changed = true;
        }
    }
    changed
}

enum InspectorAction {
    None,
    Setup,
    Bank(Option<std::path::PathBuf>),
}

fn inspector(
    ui: &mut Ui,
    dock: &mut AriaDock,
    state: &aria_track::AriaState,
    target: Target,
    track_name: &str,
    region: &mut Region,
    changed: &mut bool,
) -> InspectorAction {
    let part = region.aria.get_or_insert_with(Default::default);
    let mut action = InspectorAction::None;
    let mut apply = false;
    let mut edits = [None; 4];
    let bank = state.bank(part.voicebank.as_deref());
    let bank_name = bank.map_or_else(|| tr("No Voicebank"), |bank| bank.name.as_str());
    let (status, detail) = state.render_status(target, part);
    ui.horizontal(|ui| {
        ui.add(
            egui::Label::new(
                egui::RichText::new(format!("{track_name} — {}", tr("Voice Engine")))
                    .strong()
                    .color(theme::TEXT),
            )
            .truncate(),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.small_button(tr("Setup…")).clicked() {
                action = InspectorAction::Setup;
            }
            let badge_color = if bank.is_none() {
                theme::TEXT_MUTED
            } else if detail.is_some() {
                theme::ACCENT_AMBER
            } else {
                theme::ACCENT_EMERALD
            };
            let badge = egui::Frame::new()
                .fill(theme::active_tokens().chrome_bg)
                .stroke(Stroke::new(1.0, badge_color))
                .corner_radius(4)
                .inner_margin(egui::Margin::symmetric(6, 1))
                .show(ui, |ui| {
                    ui.label(
                        egui::RichText::new(if bank.is_none() {
                            tr("No Bank")
                        } else {
                            status
                        })
                        .size(10.0)
                        .color(badge_color),
                    );
                });
            if let Some(detail) = detail {
                badge.response.on_hover_text(detail);
            }
        });
    });
    ui.separator();
    let width = (ui.available_width() * 0.58).max(120.0);
    egui::Grid::new("vocal_choices")
        .num_columns(2)
        .spacing(vec2(8.0, 4.0))
        .show(ui, |ui| {
            ui.label(tr("Voicebank"));
            egui::ComboBox::from_id_salt("bank")
                .width(width)
                .selected_text(bank_name)
                .show_ui(ui, |ui| {
                    if ui
                        .selectable_label(part.voicebank.is_none(), tr("No Voicebank"))
                        .clicked()
                    {
                        action = InspectorAction::Bank(None);
                    }
                    for (path, bank) in state.banks() {
                        let active = part.voicebank.as_deref() == Some(path);
                        if ui
                            .selectable_label(active, &bank.name)
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            action = InspectorAction::Bank(Some(path.to_path_buf()));
                        }
                    }
                });
            ui.end_row();
            ui.label(tr("Voice Color"));
            let colors = bank.map(|bank| bank.colors()).unwrap_or_default();
            let voice = &mut part.settings.voice_color;
            ui.add_enabled_ui(!colors.is_empty(), |ui| {
                egui::ComboBox::from_id_salt("voice_color")
                    .width(width)
                    .selected_text(if voice.is_empty() {
                        tr("Default")
                    } else {
                        voice.as_str()
                    })
                    .show_ui(ui, |ui| {
                        if ui
                            .selectable_label(voice.is_empty(), tr("Default"))
                            .clicked()
                            && !voice.is_empty()
                        {
                            voice.clear();
                            *changed = true;
                        }
                        for color in colors {
                            if ui.selectable_label(*voice == color, color).clicked()
                                && *voice != color
                            {
                                *voice = color.into();
                                *changed = true;
                            }
                        }
                    });
            });
            ui.end_row();
            ui.label(tr("Phonemizer"));
            let mode = &mut part.settings.phonemizer;
            egui::ComboBox::from_id_salt("phonemizer")
                .width(width)
                .selected_text(phonemizer_label(*mode))
                .show_ui(ui, |ui| {
                    for value in [
                        Phonemizer::Auto,
                        Phonemizer::JaVcv,
                        Phonemizer::JaCvvc,
                        Phonemizer::EnArpasing,
                    ] {
                        *changed |= ui
                            .selectable_value(mode, value, phonemizer_label(value))
                            .changed();
                    }
                });
            ui.end_row();
        });
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.label(tr("Batch Lyrics"));
        let width = (ui.available_width() - 62.0).max(70.0);
        let text = ui.add(
            egui::TextEdit::singleline(&mut dock.batch)
                .desired_width(width)
                .char_limit(crate::aria_voice::MAX_LYRIC_CHARS),
        );
        apply = ui.small_button(tr("Apply")).clicked()
            || (text.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)));
    });
    ui.separator();
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 72.0), Sense::hover());
    let g = ui.painter_at(rect);
    let col_w = rect.width() / 4.0;
    for (i, &param) in Parameter::EXPRESSION.iter().enumerate() {
        let cell = Rect::from_min_size(
            rect.min + vec2(i as f32 * col_w, 0.0),
            vec2(col_w, rect.height()),
        );
        let (min, max) = param.range();
        let current = dock
            .focus
            .and_then(|idx| region.notes.get(idx))
            .and_then(|note| part.data(note))
            .and_then(|data| data.expressions[i])
            .map_or_else(|| part.settings.value(param), |value| param.clamp(value));
        let result = daw_knob::draw_with_readout(
            ui,
            &g,
            cell,
            DawKnobConfig {
                id: ui.scope_id().with(("vocal_expression", i)),
                label: short_label(param),
                help_id: "aria",
                style: DawKnobStyle::Continuous,
                min,
                max,
                default: param.default_value(),
                log: false,
                bipolar: min < 0.0,
                accent: true,
                unit: "%",
                diameter: 32.0,
            },
            current,
            |value| format!("{value:.0}%"),
        );
        if result.changed {
            edits[i] = Some(result.value);
        }
    }
    for (i, value) in edits
        .into_iter()
        .enumerate()
        .filter_map(|(i, v)| Some((i, v?)))
    {
        if dock.selected.is_empty() {
            if let Some(part) = &mut region.aria {
                part.settings.expressions[i] = Some(value);
            }
        } else {
            for &note in &dock.selected {
                if let Some(data) = aria_track::edit_data(region, note) {
                    data.expressions[i] = Some(value);
                }
            }
        }
        *changed = true;
    }
    *changed |= apply && batch_lyrics(region, dock);
    action
}

#[derive(Default)]
struct Actions {
    delete: bool,
    select_all: bool,
    batch: bool,
    vibrato: bool,
    clear_curve: bool,
    undo: Option<crate::undo::UndoCmd>,
    bank: Option<Option<std::path::PathBuf>>,
}

fn toolbar(
    ui: &mut Ui,
    dock: &mut AriaDock,
    snap: &mut Snap,
    grid: &mut snap_grid::Grid,
    undo: (bool, bool),
    tracks: &[crate::model::Track],
    current_track: usize,
    state: &aria_track::AriaState,
    active_bank: Option<&std::path::Path>,
) -> Actions {
    let mut actions = Actions::default();
    let bank_name = state
        .bank(active_bank)
        .map_or_else(|| tr("No Voicebank"), |bank| bank.name.as_str());
    egui::Frame::new()
        .fill(theme::active_tokens().menu_bar_bg)
        .inner_margin(egui::Margin::symmetric(8, 4))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                ui.menu_button(tr("Edit"), |ui| {
                    crate::widgets::undo_items(ui, undo.0, undo.1, &mut actions.undo);
                    if ui.button(tr("Select All")).clicked() {
                        actions.select_all = true;
                        ui.close();
                    }
                    if ui.button(tr("Delete")).clicked() {
                        actions.delete = true;
                        ui.close();
                    }
                });
                ui.menu_button(tr("Functions"), |ui| {
                    for (name, action) in [
                        (tr("Batch Lyrics"), &mut actions.batch),
                        (tr("Vibrato"), &mut actions.vibrato),
                        (tr("Clear Curve"), &mut actions.clear_curve),
                    ] {
                        if ui.button(name).clicked() {
                            *action = true;
                            ui.close();
                        }
                    }
                });
                ui.menu_button(tr("View"), |ui| {
                    ui.checkbox(&mut dock.show_timing, tr("Voicebank Timing"));
                    ui.checkbox(&mut dock.show_pitch, tr("Pitch Bend"));
                    ui.menu_button(tr("Ghost Track"), |ui| {
                        if ui
                            .selectable_label(dock.ghost_track.is_none(), tr("None"))
                            .clicked()
                        {
                            dock.ghost_track = None;
                            ui.close();
                        }
                        for (ti, track) in tracks.iter().enumerate() {
                            if ti == current_track
                                || track.regions.iter().all(|r| r.notes.is_empty())
                            {
                                continue;
                            }
                            let selected = dock.ghost_track == Some(ti);
                            if ui.selectable_label(selected, &track.name).clicked() {
                                dock.ghost_track = Some(ti);
                                ui.close();
                            }
                        }
                    });
                    if ui.button(tr("Reset Zoom")).clicked() {
                        dock.beat_px = 84.0;
                        dock.key_h = 16.0;
                        dock.center_pitch = None;
                        dock.scroll = 0.0;
                        ui.close();
                    }
                });
                ui.separator();
                for (tool, icon, name) in [
                    (Tool::Pointer, PianoTool::Pointer, tr("Pointer Tool")),
                    (Tool::Pencil, PianoTool::Pencil, tr("Pencil Tool")),
                    (Tool::Scissors, PianoTool::Scissors, tr("Scissors Tool")),
                    (Tool::Curve, PianoTool::Pointer, tr("Curve Tool")),
                ] {
                    let (rect, response) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::click());
                    if dock.tool == tool || response.hovered() {
                        ui.painter().rect_filled(
                            rect,
                            4,
                            if dock.tool == tool {
                                theme::accent()
                            } else {
                                theme::active_tokens().card_hover
                            },
                        );
                    }
                    if tool == Tool::Curve {
                        crate::icons::paint_regular(
                            ui.painter(),
                            rect,
                            crate::icons::WAVEFORM,
                            14.0,
                            theme::TEXT,
                        );
                    } else {
                        piano_tools::draw_icon(ui.painter(), rect.center(), icon, theme::TEXT);
                    }
                    if response.on_hover_text(name).clicked() {
                        dock.tool = tool;
                    }
                }
                ui.separator();
                ui.toggle_value(&mut dock.audition, tr("Audition"));
                let (rect, link) = ui.allocate_exact_size(vec2(24.0, 20.0), Sense::click());
                if dock.linked || link.hovered() {
                    ui.painter().rect_filled(
                        rect,
                        4,
                        if dock.linked {
                            theme::accent()
                        } else {
                            theme::active_tokens().card_hover
                        },
                    );
                }
                crate::icons::paint_regular(
                    ui.painter(),
                    rect,
                    crate::icons::LINK,
                    13.0,
                    theme::TEXT,
                );
                if link.on_hover_text(tr("Link")).clicked() {
                    dock.linked = !dock.linked;
                }
                if ui.toggle_value(&mut dock.catch, tr("Catch")).clicked() {
                    dock.catch_jump = dock.catch;
                }
                ui.separator();
                ui.toggle_value(&mut grid.on, tr("Snap to Grid"));
                ui.label(tr("Snap:"));
                egui::ComboBox::from_id_salt("aria_snap")
                    .selected_text(snap.label())
                    .width(70.0)
                    .show_ui(ui, |ui| {
                        for mode in Snap::ALL {
                            ui.selectable_value(snap, mode, mode.label());
                        }
                    });
                egui::ComboBox::from_id_salt("aria_grid_division")
                    .selected_text(snap_grid::division_label(grid.division))
                    .width(49.0)
                    .show_ui(ui, |ui| {
                        for division in snap_grid::DIVISIONS {
                            if ui
                                .selectable_value(
                                    &mut grid.division,
                                    division,
                                    snap_grid::division_label(division),
                                )
                                .changed()
                            {
                                *snap = Snap::Division;
                            }
                        }
                    })
                    .response
                    .on_hover_text(tr("Grid Division"));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.toggle_value(&mut dock.show_inspector, tr("Inspector"));
                    egui::ComboBox::from_id_salt("aria_toolbar_bank")
                        .selected_text(bank_name)
                        .width(124.0)
                        .show_ui(ui, |ui| {
                            if ui
                                .selectable_label(active_bank.is_none(), tr("No Voicebank"))
                                .clicked()
                            {
                                actions.bank = Some(None);
                            }
                            for (path, bank) in state.banks() {
                                let active = active_bank == Some(path);
                                if ui
                                    .selectable_label(active, &bank.name)
                                    .on_hover_text(path.display().to_string())
                                    .clicked()
                                {
                                    actions.bank = Some(Some(path.to_path_buf()));
                                }
                            }
                        });
                });
            });
        });
    actions
}

fn note_property(ui: &mut Ui, label: &str, width: f32, control: Option<impl egui::Widget>) -> bool {
    let mut changed = false;
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 2.0;
        ui.set_width(width);
        ui.with_layout(egui::Layout::top_down(egui::Align::Center), |ui| {
            ui.add(
                egui::Label::new(
                    egui::RichText::new(label)
                        .size(10.5)
                        .color(theme::TEXT_MUTED),
                )
                .truncate(),
            )
            .on_hover_text(label);
            if let Some(control) = control {
                changed = ui.add_sized(vec2(width - 6.0, 20.0), control).changed();
            } else {
                ui.add_sized(
                    vec2(width - 6.0, 20.0),
                    egui::Label::new(egui::RichText::new("--").color(theme::TEXT_MUTED)),
                );
            }
        });
    });
    let rect = ui.min_rect();
    ui.painter().vline(
        rect.right(),
        rect.y_range(),
        Stroke::new(1.0, theme::active_tokens().grid_line),
    );
    changed
}

fn note_strip(
    ui: &mut Ui,
    mut region: Option<&mut Region>,
    focus: Option<usize>,
    len: f32,
) -> bool {
    let mut changed = false;
    let enabled = focus.and_then(|i| region.as_ref()?.notes.get(i)).is_some();
    let mut note = focus
        .and_then(|i| region.as_ref()?.notes.get(i).copied())
        .unwrap_or_default();
    let mut pre_ms = focus
        .and_then(|i| region.as_ref()?.notes.get(i))
        .and_then(|n| n.aria_id)
        .and_then(|id| {
            region
                .as_ref()?
                .aria
                .as_ref()?
                .note_data
                .get(&id)?
                .preutterance
        })
        .unwrap_or(0.0);
    let mut ovl_ms = focus
        .and_then(|i| region.as_ref()?.notes.get(i))
        .and_then(|n| n.aria_id)
        .and_then(|id| region.as_ref()?.aria.as_ref()?.note_data.get(&id)?.overlap)
        .unwrap_or(0.0);
    let mut cons = focus
        .and_then(|i| region.as_ref()?.notes.get(i))
        .and_then(|n| n.aria_id)
        .and_then(|id| {
            region
                .as_ref()?
                .aria
                .as_ref()?
                .note_data
                .get(&id)?
                .consonant_velocity
        })
        .unwrap_or(100.0);
    let mut tune = focus
        .and_then(|i| region.as_ref()?.notes.get(i))
        .and_then(|n| n.aria_id)
        .and_then(|id| Some(region.as_ref()?.aria.as_ref()?.note_data.get(&id)?.tuning))
        .unwrap_or(0.0);
    let mut note_changed = false;
    let mut pre_changed = false;
    let mut ovl_changed = false;
    let mut cons_changed = false;
    let mut tune_changed = false;
    egui::Frame::new()
        .fill(theme::active_tokens().well_bg)
        .inner_margin(egui::Margin::symmetric(8, 5))
        .show(ui, |ui| {
            let text_width = ((ui.available_width() - 602.0) * 0.5).clamp(64.0, 128.0);
            ui.set_min_width(ui.available_width());
            ui.horizontal_wrapped(|ui| {
                let mut number = |label, field: &mut f32, min, max| {
                    note_property(
                        ui,
                        label,
                        60.0,
                        enabled.then(|| {
                            egui::DragValue::new(field)
                                .range(min..=max)
                                .clamp_existing_to_range(false)
                                .speed(0.02)
                                .max_decimals(3)
                        }),
                    )
                };
                let start_max = (len - note.len).max(0.0);
                note_changed |= number(tr("Start"), &mut note.start, 0.0, start_max);
                let mut end = note.start + note.len;
                let end_min = note.start + MIN_NOTE;
                if number(tr("End"), &mut end, end_min, len.max(end_min)) {
                    note.len = end - note.start;
                    note_changed = true;
                }
                let length_max = (len - note.start).max(MIN_NOTE);
                note_changed |= number(tr("Length"), &mut note.len, MIN_NOTE, length_max);
                note_changed |= note_property(
                    ui,
                    tr("Pitch"),
                    62.0,
                    enabled.then(|| egui::DragValue::new(&mut note.pitch).range(0..=127)),
                );
                note_changed |= note_property(
                    ui,
                    tr("Velocity"),
                    68.0,
                    enabled.then(|| {
                        egui::DragValue::new(&mut note.vel)
                            .range(1..=127)
                            .clamp_existing_to_range(false)
                    }),
                );
                for (label, field) in [
                    (tr("Lyric"), &mut note.lyric),
                    (tr("Phoneme"), &mut note.phoneme),
                ] {
                    let mut text = field.as_str().to_owned();
                    if note_property(
                        ui,
                        label,
                        text_width,
                        enabled.then(|| {
                            egui::TextEdit::singleline(&mut text)
                                .desired_width(text_width)
                                .char_limit(crate::aria_voice::MAX_LYRIC_CHARS)
                        }),
                    ) {
                        *field = crate::lyrics::Lyric::new(&text);
                        note_changed = true;
                    }
                }
                pre_changed = note_property(
                    ui,
                    tr("Pre"),
                    54.0,
                    enabled.then(|| {
                        egui::DragValue::new(&mut pre_ms)
                            .speed(1.0)
                            .range(0.0..=2000.0)
                            .suffix("ms")
                    }),
                );
                ovl_changed = note_property(
                    ui,
                    tr("Ovl"),
                    54.0,
                    enabled.then(|| {
                        egui::DragValue::new(&mut ovl_ms)
                            .speed(1.0)
                            .range(-1000.0..=1000.0)
                            .suffix("ms")
                    }),
                );
                cons_changed = note_property(
                    ui,
                    tr("Cons"),
                    52.0,
                    enabled.then(|| {
                        egui::DragValue::new(&mut cons)
                            .speed(0.5)
                            .range(0.0..=200.0)
                            .max_decimals(0)
                    }),
                );
                tune_changed = note_property(
                    ui,
                    tr("Tune"),
                    56.0,
                    enabled.then(|| {
                        egui::DragValue::new(&mut tune)
                            .speed(1.0)
                            .range(-1200.0..=1200.0)
                            .suffix("ct")
                            .max_decimals(0)
                    }),
                );
            });
        });
    if enabled {
        if let (Some(reg), Some(i)) = (region.as_deref_mut(), focus) {
            if note_changed {
                if let Some(dst) = reg.notes.get_mut(i) {
                    *dst = note;
                    changed = true;
                }
            }
            if pre_changed || ovl_changed || cons_changed || tune_changed {
                if let Some(data) = aria_track::edit_data(reg, i) {
                    if pre_changed {
                        data.preutterance = Some(pre_ms);
                    }
                    if ovl_changed {
                        data.overlap = Some(ovl_ms);
                    }
                    if cons_changed {
                        data.consonant_velocity = Some(cons);
                    }
                    if tune_changed {
                        data.tuning = tune;
                    }
                    changed = true;
                }
            }
        }
    }
    changed
}

struct Grid<'a> {
    rect: Rect,
    beat_px: f32,
    scroll: f32,
    key_h: f32,
    top_pitch: f32,
    origin: f64,
    length: f32,
    snap: NoteGrid<'a>,
    tempo: &'a prowave_engine::TempoMap,
}

impl Grid<'_> {
    fn x(&self, beat: f32) -> f32 {
        self.rect.left() + beat * self.beat_px - self.scroll
    }

    fn y(&self, pitch: f32) -> f32 {
        self.rect.top() + (self.top_pitch - pitch) * self.key_h
    }

    fn beat(&self, x: f32) -> f32 {
        (x - self.rect.left() + self.scroll) / self.beat_px
    }

    fn pitch(&self, y: f32) -> f32 {
        self.top_pitch - (y - self.rect.top()) / self.key_h
    }

    fn quantize(&self, beat: f32) -> f32 {
        self.snap.nearest(beat)
    }

    fn seconds(&self, beat: f32) -> f64 {
        self.tempo.seconds_at(self.origin + f64::from(beat))
    }

    fn beat_at_seconds(&self, seconds: f64) -> f32 {
        (self.tempo.beat_at(seconds) - self.origin) as f32
    }

    fn phase(&self, note: Note, beat: f32) -> f32 {
        let start = self.seconds(note.start);
        let end = self.seconds(note.start + note.len);
        ((self.seconds(beat) - start) / (end - start).max(f64::EPSILON)) as f32
    }

    fn note_rect(&self, note: Note) -> Rect {
        let x = self.x(note.start);
        let y = self.y(f32::from(note.pitch));
        Rect::from_min_size(
            pos2(x, y - 0.5 * self.key_h + 1.0),
            vec2(
                (note.len * self.beat_px - 1.0).max(2.0),
                (self.key_h - 2.0).max(2.0),
            ),
        )
    }
}

fn add_note(region: &mut Region, grid: &Grid<'_>, pos: Pos2) -> Option<usize> {
    let start = grid.quantize(grid.beat(pos.x)).max(0.0);
    if grid.length - start < MIN_NOTE {
        return None;
    }
    let i = region.notes.len();
    region.notes.push(Note {
        start,
        len: (0.5_f32.max(grid.snap.next(start) - start)).min(grid.length - start),
        pitch: grid.pitch(pos.y).round().clamp(0.0, 127.0) as u8,
        vel: 100,
        lyric: crate::lyrics::Lyric::new("a"),
        ..Note::default()
    });
    Some(i)
}

fn split_note(region: &mut Region, index: usize, cut: f32, grid: &Grid<'_>) -> Option<usize> {
    let mut tail = region.notes[index];
    let left = cut - tail.start;
    let right = tail.len - left;
    if left < MIN_NOTE || right < MIN_NOTE {
        return None;
    }
    let phase = grid.phase(tail, cut).clamp(0.0, 1.0);
    if let Some((part, data)) = region.aria.as_mut().and_then(|part| {
        let data = part.data(&tail)?.clone();
        Some((part, data))
    }) {
        let mut head_data = data.clone();
        let mut tail_data = data;
        head_data.crop(0.0, phase);
        tail_data.crop(phase, 1.0);
        region.notes[index].aria_id = Some(part.insert_data(Arc::new(head_data)));
        tail.aria_id = Some(part.insert_data(Arc::new(tail_data)));
    }
    region.notes[index].len = left;
    tail.start = cut;
    tail.len = right;
    let i = region.notes.len();
    region.notes.push(tail);
    Some(i)
}

fn curve_point(
    region: &mut Region,
    i: usize,
    parameter: Parameter,
    grid: &Grid<'_>,
    x: f32,
    value: f32,
) {
    let note = region.notes[i];
    let tick = (grid.beat(x) * TICKS).round() / TICKS;
    let phase = grid.phase(note, tick).clamp(0.0, 1.0);
    if let Some(data) = aria_track::edit_data(region, i) {
        data.put_point(parameter, phase, value);
    }
}

fn grid_input(ui: &Ui, grid: &Grid<'_>, region: &mut Region, dock: &mut AriaDock) -> bool {
    let response = ui.interact(
        grid.rect,
        ui.scope_id().with("notes"),
        Sense::click_and_drag(),
    );
    if response.hovered() {
        let cursor = match dock.tool {
            Tool::Pointer => egui::CursorIcon::Default,
            _ => egui::CursorIcon::Crosshair,
        };
        ui.ctx().set_cursor_icon(cursor);
    }
    let Some(pos) = response.interact_pointer_pos() else {
        if response.drag_stopped() {
            dock.drag = None;
        }
        return false;
    };
    let hit = |pos| {
        region
            .notes
            .iter()
            .rposition(|&n| grid.note_rect(n).contains(pos))
    };
    let mut changed = false;
    if response.double_clicked() && matches!(dock.tool, Tool::Pointer | Tool::Pencil) {
        if let Some(i) = hit(pos) {
            dock.select(i, false);
            dock.inline = Some(i);
            ui.memory_mut(|m| m.request_focus(inline_id(ui, i, false)));
        }
    } else if response.clicked() {
        let i = hit(pos);
        dock.inline = None;
        match (dock.tool, i) {
            (Tool::Pointer | Tool::Pencil, Some(i)) => {
                dock.select(i, ui.input(|i| i.modifiers.shift || i.modifiers.command));
            }
            (Tool::Pointer, None) => {
                dock.selected.clear();
                dock.focus = None;
            }
            (Tool::Pencil, None) => {
                if let Some(i) = add_note(region, grid, pos) {
                    dock.select(i, false);
                    changed = true;
                }
            }
            (Tool::Scissors, Some(i)) => {
                if let Some(i) = split_note(region, i, grid.quantize(grid.beat(pos.x)), grid) {
                    dock.select(i, false);
                    changed = true;
                }
            }
            (Tool::Curve, Some(i)) => {
                dock.select(i, false);
                changed = true;
                let cents = (grid.pitch(pos.y) - f32::from(region.notes[i].pitch)) * 100.0;
                curve_point(region, i, Parameter::PitchBend, grid, pos.x, cents);
            }
            _ => {}
        }
    }
    if response.drag_started() {
        let anchor = ui.input(|i| i.pointer.press_origin()).unwrap_or(pos);
        let start_note = region
            .notes
            .iter()
            .rposition(|&n| grid.note_rect(n).contains(anchor));
        dock.inline = None;
        match dock.tool {
            Tool::Pointer => {
                if let Some(i) = start_note {
                    if !dock.selected.contains(&i) {
                        dock.select(i, false);
                    }
                    let resize = grid.note_rect(region.notes[i]).right() - anchor.x < 6.0;
                    let note = region.notes[i];
                    dock.drag = Some(Drag {
                        anchor,
                        snap_anchor: if resize {
                            note.start + note.len
                        } else {
                            note.start
                        },
                        notes: if resize {
                            vec![(i, note)]
                        } else {
                            dock.selected
                                .iter()
                                .map(|&j| (j, region.notes[j]))
                                .collect()
                        },
                        resize,
                    });
                }
            }
            Tool::Pencil => {
                if let Some(i) = start_note.or_else(|| add_note(region, grid, anchor)) {
                    dock.select(i, false);
                    let note = region.notes[i];
                    dock.drag = Some(Drag {
                        anchor,
                        snap_anchor: note.start + note.len,
                        notes: vec![(i, note)],
                        resize: true,
                    });
                    changed |= start_note.is_none();
                }
            }
            Tool::Curve => {
                if let Some(i) = start_note {
                    dock.select(i, false);
                    let note = region.notes[i];
                    let cents = (grid.pitch(anchor.y) - f32::from(note.pitch)) * 100.0;
                    curve_point(region, i, Parameter::PitchBend, grid, anchor.x, cents);
                    changed = true;
                    if dock.draw_mode == DrawMode::Freehand {
                        dock.drag = Some(Drag {
                            anchor,
                            snap_anchor: note.start,
                            notes: vec![(i, note)],
                            resize: false,
                        });
                    }
                }
            }
            Tool::Scissors => {}
        }
    }
    if let Some(drag) = dock
        .drag
        .as_ref()
        .filter(|_| response.dragged() || response.drag_stopped())
    {
        if dock.tool == Tool::Curve {
            let (i, note) = drag.notes[0];
            let cents = (grid.pitch(pos.y) - f32::from(note.pitch)) * 100.0;
            curve_point(region, i, Parameter::PitchBend, grid, pos.x, cents);
            changed = true;
        } else {
            let beats = grid.snap.drag_delta(
                drag.snap_anchor,
                (pos.x - drag.anchor.x) / grid.beat_px,
                false,
            );
            let semitones = ((drag.anchor.y - pos.y) / grid.key_h).round() as i16;
            let min_beat = drag
                .notes
                .iter()
                .map(|(_, note)| note.start)
                .fold(f32::INFINITY, f32::min);
            let max_end = drag
                .notes
                .iter()
                .map(|(_, note)| note.start + note.len)
                .fold(0.0, f32::max);
            for &(i, original) in &drag.notes {
                let note = &mut region.notes[i];
                let before = *note;
                if drag.resize {
                    note.len = (original.len + beats)
                        .clamp(MIN_NOTE, (grid.length - original.start).max(MIN_NOTE));
                } else {
                    note.start = original.start
                        + beats.clamp(-min_beat, (grid.length - max_end).max(-min_beat));
                    note.pitch = (i16::from(original.pitch) + semitones).clamp(0, 127) as u8;
                }
                changed |= before != *note;
            }
        }
    }
    if response.drag_stopped() {
        dock.drag = None;
    }
    changed
}

fn inline_id(ui: &Ui, i: usize, alias: bool) -> Id {
    ui.scope_id().with(("aria_inline", i, alias))
}

fn inline_text(ui: &mut Ui, grid: &Grid<'_>, dock: &mut AriaDock, region: &mut Region) -> bool {
    let Some(i) = dock.inline else { return false };
    let note = &mut region.notes[i];
    let r = grid.note_rect(*note);
    let width = grid.rect.width().min(342.0);
    let area = Rect::from_min_size(
        pos2(
            r.left().clamp(grid.rect.left(), grid.rect.right() - width),
            r.top().clamp(
                grid.rect.top(),
                (grid.rect.bottom() - 36.0).max(grid.rect.top()),
            ),
        ),
        vec2(width, 36.0),
    );
    let mut changed = false;
    let mut close = false;
    let mut advance: Option<isize> = None;
    let ids = [inline_id(ui, i, false), inline_id(ui, i, true)];
    let mut child = ui.new_child(egui::UiBuilder::new().id_salt("inline_aria").max_rect(area));
    child.set_clip_rect(ui.clip_rect().intersect(grid.rect));
    egui::Frame::new()
        .fill(theme::active_tokens().chrome_bg)
        .stroke(theme::BORDER_STROKE)
        .corner_radius(4)
        .inner_margin(5)
        .show(&mut child, |ui| {
            ui.horizontal(|ui| {
                for ((field, label), id) in [
                    (&mut note.lyric, tr("Lyric")),
                    (&mut note.phoneme, tr("Phoneme")),
                ]
                .into_iter()
                .zip(ids)
                {
                    let mut text = field.as_str().to_owned();
                    let response = ui.add(
                        egui::TextEdit::singleline(&mut text)
                            .id(id)
                            .hint_text(label)
                            .desired_width(((width - 24.0) * 0.5).max(24.0)),
                    );
                    if response.changed() {
                        *field = crate::lyrics::Lyric::new(&text);
                        changed = true;
                    }
                    let (tab_pressed, shift_held, enter_or_esc) = ui.input(|inp| {
                        (
                            inp.key_pressed(egui::Key::Tab),
                            inp.modifiers.shift,
                            inp.key_pressed(egui::Key::Enter) || inp.key_pressed(egui::Key::Escape),
                        )
                    });
                    if (response.has_focus() || response.lost_focus()) && tab_pressed {
                        advance = Some(if shift_held { -1 } else { 1 });
                    }
                    close |= (response.has_focus() || response.lost_focus()) && enter_or_esc;
                }
            });
        });
    let outside = ui.input(|i| {
        i.pointer.primary_pressed()
            && i.pointer
                .interact_pos()
                .is_some_and(|pos| !area.contains(pos))
    });
    if let Some(step) = advance {
        if !region.notes.is_empty() {
            let len = region.notes.len() as isize;
            let next = (i as isize + step).clamp(0, len - 1) as usize;
            dock.inline = Some(next);
            dock.select(next, false);
            ui.memory_mut(|m| m.request_focus(inline_id(ui, next, false)));
        }
    } else if close || outside {
        dock.inline = None;
    }
    changed
}

fn next_curve_shape(shape: prowave_project::aria::Shape) -> prowave_project::aria::Shape {
    use prowave_project::aria::Shape;
    match shape {
        Shape::EaseInOut => Shape::Linear,
        Shape::Linear => Shape::EaseIn,
        Shape::EaseIn => Shape::EaseOut,
        Shape::EaseOut => Shape::EaseInOut,
    }
}

fn paint_waveform_ghost(ui: &Ui, grid: &Grid<'_>, region: &Region, length: f32) {
    let Some(audio) = region.audio.as_ref() else {
        return;
    };
    let Some(all_peaks) = audio.peaks.get() else {
        return;
    };
    let peaks = audio.peaks_part(all_peaks);
    if peaks.is_empty() || length <= 0.0 {
        return;
    }
    let g = ui.painter_at(grid.rect);
    let mid_y = grid.rect.center().y;
    let half_h = (grid.rect.height() * 0.28).max(8.0);
    let color = theme::TEXT_MUTED.gamma_multiply(0.20);
    let n = peaks.len();
    for (idx, &(lo, hi)) in peaks.iter().enumerate() {
        let b0 = (idx as f32 / n as f32) * length;
        let b1 = ((idx + 1) as f32 / n as f32) * length;
        let x = grid.x((b0 + b1) * 0.5);
        if x < grid.rect.left() || x > grid.rect.right() {
            continue;
        }
        let y0 = mid_y - hi.clamp(-1.0, 1.0) * half_h;
        let y1 = mid_y - lo.clamp(-1.0, 1.0) * half_h;
        g.vline(x, y0.min(y1)..=y0.max(y1), Stroke::new(1.0, color));
    }
}

fn paint_ghost_track(
    ui: &Ui,
    grid: &Grid<'_>,
    p: &Project,
    current_track: usize,
    ghost_track: Option<usize>,
) {
    let Some(gt) = ghost_track.filter(|&t| t != current_track) else {
        return;
    };
    let Some(track) = p.tracks.get(gt) else {
        return;
    };
    let g = ui.painter_at(grid.rect);
    let fill = theme::TEXT_MUTED.gamma_multiply(0.14);
    let stroke = Stroke::new(1.0, theme::active_tokens().border);
    for region in &track.regions {
        let reg_start = p.region_start_beats(region) as f32;
        for &note in &region.notes {
            let local_start = reg_start + note.start - grid.origin as f32;
            let x0 = grid.x(local_start);
            let x1 = grid.x(local_start + note.len);
            if x1 < grid.rect.left() || x0 > grid.rect.right() {
                continue;
            }
            let top = grid.y(f32::from(note.pitch) + 0.5);
            let rect = Rect::from_min_max(pos2(x0, top), pos2(x1.max(x0 + 2.0), top + grid.key_h));
            if rect.intersects(grid.rect) {
                g.rect_filled(rect, 2, fill);
                g.rect_stroke(rect, 2, stroke, StrokeKind::Inside);
            }
        }
    }
}

fn paint_notes(
    ui: &Ui,
    grid: &Grid<'_>,
    dock: &AriaDock,
    region: &mut Region,
    middle_c: crate::project_settings::MiddleCDisplay,
) -> bool {
    let mut changed = false;
    let g = ui.painter_at(grid.rect);
    let mut pending_vib_len: Option<(usize, f32)> = None;
    let mut pending_vib_depth: Option<(usize, f32)> = None;
    let mut pending_vib_period: Option<(usize, f32)> = None;
    let mut pending_pitch_move: Option<(usize, usize, f32, f32)> = None;
    let mut pending_pitch_shape: Option<(usize, usize)> = None;

    for i in 0..region.notes.len() {
        let note = region.notes[i];
        let rect = grid.note_rect(note);
        if !rect.intersects(grid.rect) {
            continue;
        }
        let selected = dock.selected.contains(&i);
        let is_focused = dock.focus == Some(i);
        let fill = if note.mute {
            theme::active_tokens().well_bg
        } else if selected {
            theme::accent().lerp_to_gamma(theme::active_tokens().canvas_bg, 0.26)
        } else {
            theme::ACCENT_VIOLET.lerp_to_gamma(theme::active_tokens().canvas_bg, 0.42)
        };
        g.rect_filled(rect, 3, fill);
        if selected {
            g.rect_stroke(rect, 3, Stroke::new(1.0, theme::TEXT), StrokeKind::Inside);
        }

        // Visual vibrato envelope overlay inside the note bar.
        if let Some(data) = region.aria.as_ref().and_then(|part| part.data(&note)) {
            let vib = data.vibrato;
            if vib.length > 0.0 && vib.depth > 0.0 {
                let vib_frac = (vib.length * 0.01).clamp(0.0, 1.0);
                let vib_start = 1.0 - vib_frac;
                let x_start = egui::lerp(rect.x_range(), vib_start);
                let x_end = rect.right();
                let amp_px =
                    ((vib.depth / 100.0) * grid.key_h * 0.45).clamp(2.0, rect.height() * 0.48);
                let mid_y = rect.center().y;
                let env_pts: Vec<Pos2> = (0..=12)
                    .map(|k| {
                        let u = k as f32 / 12.0;
                        let x = egui::lerp(x_start..=x_end, u);
                        let fi = (vib.fade_in * 0.01).max(0.001);
                        let fo = (vib.fade_out * 0.01).max(0.001);
                        let env = (u / fi).min((1.0 - u) / fo).clamp(0.0, 1.0);
                        pos2(x, mid_y - amp_px * env)
                    })
                    .chain((0..=12).rev().map(|k| {
                        let u = k as f32 / 12.0;
                        let x = egui::lerp(x_start..=x_end, u);
                        let fi = (vib.fade_in * 0.01).max(0.001);
                        let fo = (vib.fade_out * 0.01).max(0.001);
                        let env = (u / fi).min((1.0 - u) / fo).clamp(0.0, 1.0);
                        pos2(x, mid_y + amp_px * env)
                    }))
                    .collect();
                g.add(egui::Shape::convex_polygon(
                    env_pts,
                    theme::ACCENT_CYAN.gamma_multiply(0.14),
                    Stroke::NONE,
                ));
                let ms = (vib.length * 0.01) as f64
                    * (grid.seconds(note.start + note.len) - grid.seconds(note.start))
                    * 1000.0;

                if is_focused && rect.width() > 16.0 {
                    let start_handle =
                        Rect::from_center_size(pos2(x_start, rect.top() + 4.0), vec2(8.0, 8.0));
                    g.circle_filled(start_handle.center(), 3.0, theme::ACCENT_CYAN);
                    let start_resp = ui
                        .interact(
                            start_handle,
                            ui.scope_id().with(("aria_vib_len", i)),
                            Sense::drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if start_resp.dragged() {
                        if let Some(pos) = start_resp.interact_pointer_pos() {
                            let frac =
                                ((rect.right() - pos.x) / rect.width().max(1.0)).clamp(0.0, 1.0);
                            pending_vib_len = Some((i, frac * 100.0));
                        }
                    }
                    start_resp.on_hover_text(trf(
                        "Vibrato Length: {}% ({} ms of the note)",
                        &[&format!("{:.0}", vib.length), &ms],
                    ));

                    let x_mid = (x_start + x_end) * 0.5;
                    let depth_handle = Rect::from_center_size(
                        pos2(x_mid, (mid_y - amp_px).max(rect.top() + 2.0)),
                        vec2(8.0, 8.0),
                    );
                    g.circle_filled(depth_handle.center(), 3.0, theme::ACCENT_AMBER);
                    let depth_resp = ui
                        .interact(
                            depth_handle,
                            ui.scope_id().with(("aria_vib_depth", i)),
                            Sense::drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeVertical);
                    if depth_resp.dragged() {
                        if let Some(pos) = depth_resp.interact_pointer_pos() {
                            let cents = (((mid_y - pos.y).abs() / (grid.key_h * 0.45).max(1.0))
                                * 100.0)
                                .clamp(0.0, 200.0);
                            pending_vib_depth = Some((i, cents));
                        }
                    }
                    depth_resp.on_hover_text(trf(
                        "Vibrato Depth: {} cents",
                        &[&format!("{:.0}", vib.depth)],
                    ));
                    // The period dot sits inside the envelope; drag it to retime the cycle.
                    let period_handle = Rect::from_center_size(
                        pos2(egui::lerp(x_start..=x_end, 0.3), mid_y),
                        vec2(8.0, 8.0),
                    );
                    g.circle_filled(period_handle.center(), 2.5, theme::ACCENT_CYAN);
                    let period_resp = ui
                        .interact(
                            period_handle,
                            ui.scope_id().with(("aria_vib_period", i)),
                            Sense::drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::ResizeHorizontal);
                    if period_resp.dragged() {
                        let dx = period_resp.drag_delta().x;
                        if dx != 0.0 {
                            pending_vib_period =
                                Some((i, (vib.period + dx * 2.0).clamp(20.0, 400.0)));
                        }
                    }
                    period_resp.on_hover_text(trf(
                        "Vibrato Period: {} ms",
                        &[&format!("{:.0}", vib.period)],
                    ));
                }
            }
        }

        let pitch = crate::piano_roll::key_label(i32::from(note.pitch), middle_c);
        let lyric = note.lyric.as_str();
        let phoneme = note.phoneme.as_str();
        let text = match (lyric.is_empty(), phoneme.is_empty()) {
            (true, true) => pitch,
            (_, true) => format!("{pitch} \"{lyric}\""),
            _ => format!("{pitch} \"{lyric}[{phoneme}]\""),
        };
        if grid.key_h >= 12.0 && rect.width() > 13.0 {
            g.with_clip_rect(g.clip_rect().intersect(rect.shrink(1.0)))
                .text(
                    rect.left_center() + vec2(4.0, 0.0),
                    Align2::LEFT_CENTER,
                    text,
                    FontId::proportional(11.0),
                    theme::TEXT,
                );
        }
        if dock.show_pitch {
            let Some(data) = region.aria.as_ref().and_then(|part| part.data(&note)) else {
                continue;
            };
            let pitch_points = data.points(Parameter::PitchBend);
            if !pitch_points.is_empty() || data.vibrato.length > 0.0 || data.tuning != 0.0 {
                let visible = rect.intersect(grid.rect);
                let count = ((visible.width() / 3.0).ceil() as usize).clamp(2, 512);
                let duration =
                    (grid.seconds(note.start + note.len) - grid.seconds(note.start)) as f32;
                let points = (0..=count)
                    .map(|j| {
                        let x = egui::lerp(visible.x_range(), j as f32 / count as f32);
                        let phase = grid.phase(note, grid.beat(x)).clamp(0.0, 1.0);
                        pos2(
                            x,
                            grid.y(f32::from(note.pitch) + data.cents(phase, duration) / 100.0),
                        )
                    })
                    .collect();
                g.add(egui::Shape::line(
                    points,
                    Stroke::new(1.35, theme::ACCENT_CYAN),
                ));
            }
            // Interactive portamento control nodes on the focused note.
            if is_focused && !pitch_points.is_empty() {
                let at_s = grid.seconds(note.start);
                let end_s = grid.seconds(note.start + note.len);
                for (pi, pt) in pitch_points.iter().enumerate() {
                    let px =
                        grid.x(grid.beat_at_seconds(egui::lerp(at_s..=end_s, f64::from(pt.at))));
                    let py = grid.y(f32::from(note.pitch) + pt.value / 100.0);
                    let node_rect = Rect::from_center_size(pos2(px, py), vec2(9.0, 9.0));
                    g.circle_filled(pos2(px, py), 3.2, theme::ACCENT_CYAN);
                    g.circle_stroke(pos2(px, py), 3.2, Stroke::new(1.0, theme::TEXT));
                    let node_resp = ui
                        .interact(
                            node_rect,
                            ui.scope_id().with(("aria_pitch_node", i, pi)),
                            Sense::click_and_drag(),
                        )
                        .on_hover_cursor(egui::CursorIcon::Move);
                    if node_resp.secondary_clicked() {
                        pending_pitch_shape = Some((i, pi));
                    } else if node_resp.dragged() {
                        if let Some(pos) = node_resp.interact_pointer_pos() {
                            // Keep the dragged node's index stable while egui owns its ID.
                            let min = pi
                                .checked_sub(1)
                                .map_or(-1.0, |previous| pitch_points[previous].at.next_up())
                                .min(pt.at);
                            let max = pitch_points
                                .get(pi + 1)
                                .map_or(1.0, |next| next.at.next_down())
                                .max(pt.at);
                            let new_phase = grid
                                .phase(note, grid.beat(pos.x))
                                .clamp(-1.0, 1.0)
                                .clamp(min, max);
                            let new_cents = ((grid.pitch(pos.y) - f32::from(note.pitch)) * 100.0)
                                .clamp(-2400.0, 2400.0);
                            pending_pitch_move = Some((i, pi, new_phase, new_cents));
                        }
                    }
                }
            }
        }
    }

    if let Some((i, len)) = pending_vib_len {
        if let Some(data) = aria_track::edit_data(region, i) {
            data.vibrato.length = len;
            changed = true;
        }
    }
    if let Some((i, depth)) = pending_vib_depth {
        if let Some(data) = aria_track::edit_data(region, i) {
            data.vibrato.depth = depth;
            changed = true;
        }
    }
    if let Some((i, period)) = pending_vib_period {
        if let Some(data) = aria_track::edit_data(region, i) {
            data.vibrato.period = period;
            changed = true;
        }
    }
    if let Some((i, pi)) = pending_pitch_shape {
        if let Some(data) = aria_track::edit_data(region, i) {
            if let Some(pt) = data.curves[Parameter::PitchBend as usize].get_mut(pi) {
                pt.shape = next_curve_shape(pt.shape);
                changed = true;
            }
        }
    }
    if let Some((i, pi, at, val)) = pending_pitch_move {
        if let Some(data) = aria_track::edit_data(region, i) {
            if let Some(pt) = data.curves[Parameter::PitchBend as usize].get_mut(pi) {
                pt.at = at;
                pt.value = val;
                changed = true;
            }
        }
    }
    changed
}

fn expression_lane(
    ui: &mut Ui,
    rect: Rect,
    grid: &Grid<'_>,
    dock: &mut AriaDock,
    region: &mut Region,
) -> bool {
    let g = ui.painter_at(rect);
    g.rect_filled(rect, 0, theme::active_tokens().chrome_bg);
    let (min, max) = dock.parameter.range();
    let y = |value: f32| rect.bottom() - ((value - min) / (max - min)) * rect.height();
    let response = ui.interact(
        rect,
        ui.scope_id().with("expression_curve"),
        Sense::click_and_drag(),
    );
    let mut changed = false;
    if let Some(pos) = response.interact_pointer_pos() {
        let pos = if response.drag_started() && dock.draw_mode == DrawMode::Nodes {
            ui.input(|i| i.pointer.press_origin()).unwrap_or(pos)
        } else {
            pos
        };
        let beat = grid.beat(pos.x);
        if let Some(i) = region
            .notes
            .iter()
            .rposition(|n| n.start <= beat && beat <= n.start + n.len)
        {
            if response.clicked()
                || (response.dragged() && dock.draw_mode == DrawMode::Freehand)
                || (response.drag_started() && dock.draw_mode == DrawMode::Nodes)
            {
                if response.clicked() || response.drag_started() {
                    dock.select(i, false);
                }
                let value = egui::lerp(
                    min..=max,
                    ((rect.bottom() - pos.y) / rect.height()).clamp(0.0, 1.0),
                );
                curve_point(region, i, dock.parameter, grid, pos.x, value);
                changed = true;
            } else if response.secondary_clicked() {
                let phase = grid.phase(region.notes[i], beat);
                let shift = ui.input(|inp| inp.modifiers.shift);
                if let Some(data) = aria_track::edit_data(region, i) {
                    let points = &mut data.curves[dock.parameter as usize];
                    if let Some((j, _)) = points.iter().enumerate().min_by(|(_, a), (_, b)| {
                        (a.at - phase).abs().total_cmp(&(b.at - phase).abs())
                    }) {
                        if shift {
                            points[j].shape = next_curve_shape(points[j].shape);
                        } else {
                            points.remove(j);
                        }
                        changed = true;
                    }
                }
            }
        }
    }
    g.hline(
        rect.x_range(),
        y(dock.parameter.default_value()),
        Stroke::new(1.0, theme::active_tokens().grid_line),
    );
    let Some(part) = &region.aria else {
        return changed;
    };
    for (i, &note) in region.notes.iter().enumerate() {
        let x0 = grid.x(note.start).max(rect.left());
        let x1 = grid.x(note.start + note.len).min(rect.right());
        if x1 <= x0 {
            continue;
        }
        let color = if dock.selected.contains(&i) {
            theme::accent()
        } else {
            theme::TEXT_MUTED
        };
        let base = if dock.parameter == Parameter::Velocity {
            f32::from(note.vel)
        } else {
            part.settings.value(dock.parameter)
        };
        let base_y = y(dock.parameter.clamp(base));
        let stem_x = grid.x(note.start);
        if (rect.left()..=rect.right()).contains(&stem_x) {
            let stem_base = y(dock.parameter.default_value()).min(rect.bottom() - 2.0);
            g.vline(stem_x, base_y..=stem_base, Stroke::new(2.0, color));
            g.circle_filled(pos2(stem_x, base_y), 3.0, color);
        }
        if let Some(data) = part.data(&note) {
            let count = (((x1 - x0) / 5.0).ceil() as usize).clamp(1, 256);
            let points = (0..=count)
                .map(|j| {
                    let x = egui::lerp(x0..=x1, j as f32 / count as f32);
                    let phase = grid.phase(note, grid.beat(x));
                    pos2(x, y(data.value(dock.parameter, phase, base)))
                })
                .collect();
            g.add(egui::Shape::line(points, Stroke::new(1.5, color)));
            let at = grid.seconds(note.start);
            let end = grid.seconds(note.start + note.len);
            for p in data.points(dock.parameter) {
                let x = grid.x(grid.beat_at_seconds(egui::lerp(at..=end, f64::from(p.at))));
                if (x0..=x1).contains(&x) {
                    g.circle_filled(pos2(x, y(p.value)), 2.5, color);
                }
            }
        } else {
            g.hline(
                x0..=x1,
                y(dock.parameter.clamp(base)),
                Stroke::new(1.5, color),
            );
        }
    }
    changed
}

fn paint_grid(
    ui: &Ui,
    grid: &Grid<'_>,
    keys: Rect,
    ruler: Rect,
    middle_c: crate::project_settings::MiddleCDisplay,
    focused_pitch: Option<u8>,
) {
    let g = ui.painter_at(grid.rect);
    let k = ui.painter_at(keys);
    let r = ui.painter_at(ruler);
    let hairline = Stroke::new(1.0, theme::active_tokens().grid_line);
    g.rect_filled(grid.rect, 0, theme::active_tokens().canvas_bg);
    k.rect_filled(keys, 0, theme::active_tokens().chrome_bg);
    r.rect_filled(ruler, 0, theme::active_tokens().well_bg);
    for pitch in 0..=127 {
        let y = grid.y(pitch as f32);
        if y < grid.rect.top() - grid.key_h || y > grid.rect.bottom() + grid.key_h {
            continue;
        }
        let top = y - grid.key_h * 0.5;
        let bottom = top + grid.key_h;
        let black = crate::piano_roll::is_black(pitch);
        let is_focused = focused_pitch == Some(pitch as u8);
        if black {
            g.rect_filled(
                Rect::from_x_y_ranges(grid.rect.x_range(), top..=bottom),
                0,
                theme::active_tokens().chrome_bg,
            );
        }
        g.hline(grid.rect.x_range(), bottom, hairline);
        let right = if black {
            keys.right() - 14.0
        } else {
            keys.right()
        };
        k.rect_filled(
            Rect::from_min_max(pos2(keys.left(), top), pos2(right, bottom - 1.0)),
            1,
            if is_focused {
                theme::accent()
            } else if black {
                theme::active_tokens().well_bg
            } else {
                theme::BONE2
            },
        );
        if pitch % 12 == 0 && grid.key_h >= 11.0 {
            k.text(
                pos2(keys.right() - 5.0, y),
                Align2::RIGHT_CENTER,
                crate::piano_roll::c_label_for(pitch, middle_c),
                FontId::proportional(10.0),
                if is_focused { theme::TEXT } else { theme::INK },
            );
        }
    }
    let start = (grid.origin + f64::from(grid.beat(grid.rect.left()))).max(0.0);
    let end = grid.origin + f64::from(grid.beat(grid.rect.right()));
    let measure = |text: &str, size: f32| {
        r.layout_no_wrap(
            text.to_owned(),
            FontId::proportional(size),
            theme::TEXT_MUTED,
        )
        .size()
        .x
    };
    let bars =
        crate::ruler_marks::BarLayout::new(grid.snap.sigs, start, end, grid.beat_px, &measure);
    for bar in &bars.grid_bars {
        if bars.has_subdivisions() {
            for beat in grid.snap.visual_subdivisions(bar) {
                let x = grid.x((beat - grid.origin) as f32);
                g.vline(x, grid.rect.y_range(), hairline);
            }
        }
        let x = grid.x((bar.start - grid.origin) as f32);
        let stroke = if bars.is_ruler_bar(bar.bar0) {
            theme::BORDER_STROKE
        } else {
            hairline
        };
        g.vline(x, grid.rect.y_range(), stroke);
    }
    for bar in bars.ruler_bars() {
        let x = grid.x((bar.start - grid.origin) as f32);
        r.vline(x, ruler.y_range(), theme::BORDER_STROKE);
        let label = (bar.bar0 + 1).to_string();
        let beat_px = bar.unit as f32 * grid.beat_px;
        let beat_labels = bars.has_ruler_subdivisions()
            && beat_px >= 28.0
            && measure(&label, 11.0) + 7.0 <= beat_px;
        r.text(
            pos2(x + 4.0, ruler.center().y),
            Align2::LEFT_CENTER,
            label,
            FontId::proportional(11.0),
            theme::TEXT_MUTED,
        );
        if beat_labels {
            for beat in 1..bar.num.max(1) {
                let bx = grid.x((bar.start - grid.origin + f64::from(beat) * bar.unit) as f32);
                r.vline(bx, (ruler.bottom() - 5.0)..=ruler.bottom(), hairline);
                let label = format!("{}.{}", bar.bar0 + 1, beat + 1);
                if measure(&label, 9.5) + 7.0 <= beat_px {
                    r.text(
                        pos2(bx + 3.0, ruler.center().y),
                        Align2::LEFT_CENTER,
                        label,
                        FontId::proportional(9.5),
                        theme::TEXT_MUTED,
                    );
                }
            }
        }
    }
}

fn paint_timing(
    ui: &Ui,
    grid: &Grid<'_>,
    p: &mut Project,
    state: &aria_track::AriaState,
    target: Target,
    focus: Option<usize>,
) -> bool {
    let mut changed = false;
    let region = &p.tracks[target.0].regions[target.1];
    let Some(part) = &region.aria else {
        return false;
    };
    let Some(bank) = state.bank(part.voicebank.as_deref()) else {
        return false;
    };
    let g = ui.painter_at(grid.rect);
    let origin = grid.seconds(0.0);
    let notes = aria_track::line_of(p, target.0, region, part);
    let mut pending_pre: Option<(usize, f32)> = None;
    let mut pending_ovl: Option<(usize, f32)> = None;
    let mut pending_vel: Option<(usize, f32)> = None;
    for (i, note) in notes.iter().enumerate() {
        let onset = origin + note.start;
        let x = grid.x(grid.beat_at_seconds(onset));
        if x < grid.rect.left() || x > grid.rect.right() + grid.beat_px {
            continue;
        }
        let Some((pre, overlap)) = bank.timing(&notes, i) else {
            continue;
        };
        let scale = note.stretch_scale();
        let y = grid.y(f32::from(note.pitch)) + grid.key_h * 0.35;
        let pre_x = grid.x(grid.beat_at_seconds(onset - pre));
        let overlap_x = grid.x(grid.beat_at_seconds(onset - pre + overlap));
        let is_focused = focus == Some(i);
        let col = if is_focused {
            theme::accent()
        } else {
            theme::TEXT_MUTED
        };
        g.hline(pre_x..=x, y, Stroke::new(1.0, col));
        if is_focused {
            // The timing marks can be on the same pixel at the default zoom.
            g.vline(pre_x, y..=y + 8.0, Stroke::new(2.0, col));
            g.vline(overlap_x, y - 8.0..=y, Stroke::new(2.0, theme::ACCENT_CYAN));
            let pre_rect =
                Rect::from_center_size(pos2(pre_x, y + 5.0), vec2(8.0, 10.0)).intersect(grid.rect);
            let pre_resp = ui
                .interact(pre_rect, ui.scope_id().with(("aria_pre", i)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text(tr("Pre"));
            if pre_resp.dragged() {
                if let Some(pos) = pre_resp.interact_pointer_pos() {
                    let sec = grid.seconds(grid.beat(pos.x));
                    // Handles show the stretched timing; store the base value.
                    let new_pre_ms = ((onset - sec) * 1000.0 / scale).clamp(0.0, 2000.0) as f32;
                    pending_pre = Some((i, new_pre_ms));
                }
            }
            let ovl_rect = Rect::from_center_size(pos2(overlap_x, y - 5.0), vec2(8.0, 10.0))
                .intersect(grid.rect);
            let ovl_resp = ui
                .interact(ovl_rect, ui.scope_id().with(("aria_ovl", i)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
                .on_hover_text(tr("Ovl"));
            if ovl_resp.dragged() {
                if let Some(pos) = ovl_resp.interact_pointer_pos() {
                    let sec = grid.seconds(grid.beat(pos.x));
                    let new_ovl_ms =
                        ((sec - (onset - pre)) * 1000.0 / scale).clamp(-1000.0, 1000.0) as f32;
                    pending_ovl = Some((i, new_ovl_ms));
                }
            }
            let vel_y = grid.y(f32::from(note.pitch)) - grid.key_h * 0.35;
            let vel_rect = Rect::from_center_size(pos2(x, vel_y), vec2(8.0, 10.0));
            g.circle_filled(vel_rect.center(), 3.0, theme::ACCENT_AMBER);
            let vel_resp = ui
                .interact(vel_rect, ui.scope_id().with(("aria_vel", i)), Sense::drag())
                .on_hover_cursor(egui::CursorIcon::ResizeVertical)
                .on_hover_text(tr("Consonant Velocity"));
            if vel_resp.dragged() {
                let dy = vel_resp.drag_delta().y;
                if dy.abs() > 0.0 {
                    let cur = note.consonant_velocity();
                    pending_vel = Some((i, (cur - dy * 1.5).clamp(0.0, 200.0)));
                }
            }
        } else {
            g.vline(pre_x, y - 5.0..=y + 3.0, Stroke::new(1.0, col));
            g.vline(
                overlap_x,
                y - 3.0..=y + 3.0,
                Stroke::new(1.0, theme::ACCENT_CYAN),
            );
        }
    }
    if pending_pre.is_some() || pending_ovl.is_some() || pending_vel.is_some() {
        let reg = &mut p.tracks[target.0].regions[target.1];
        if let Some((i, v)) = pending_pre {
            if let Some(data) = aria_track::edit_data(reg, i) {
                data.preutterance = Some(v);
                changed = true;
            }
        }
        if let Some((i, v)) = pending_ovl {
            if let Some(data) = aria_track::edit_data(reg, i) {
                data.overlap = Some(v);
                changed = true;
            }
        }
        if let Some((i, v)) = pending_vel {
            if let Some(data) = aria_track::edit_data(reg, i) {
                data.consonant_velocity = Some(v);
                changed = true;
            }
        }
    }
    changed
}

fn canvas(ui: &mut Ui, p: &mut Project, s: &mut UiState, target: Target, length: f32) -> bool {
    let region = &p.tracks[target.0].regions[target.1];
    let origin = p.region_start_beats(region);
    let tempo = p.tempo_map();
    let sigs = p.sigs().to_owned();
    let dock = &mut s.aria_dock;
    let (area, _) = ui.allocate_exact_size(ui.available_size().max(vec2(1.0, 1.0)), Sense::hover());
    let left = area.left() + area.width().min(60.0);
    let y = area.top() + 22.0;
    let lane_h = (area.height() * 0.24).clamp(36.0, 92.0);
    let grid_bottom = (area.bottom() - lane_h - 27.0).max(y + 1.0);
    let rect = Rect::from_min_max(pos2(left, y), pos2(area.right(), grid_bottom));
    let keys = Rect::from_min_max(pos2(area.left(), y), pos2(left, grid_bottom));
    let ruler = Rect::from_min_max(pos2(left, area.top()), pos2(area.right(), y));
    let lane = Rect::from_min_max(pos2(left, grid_bottom + 27.0), area.right_bottom());
    let fallback_pitch = || {
        region.notes.iter().map(|n| f32::from(n.pitch)).sum::<f32>()
            / region.notes.len().max(1) as f32
    };
    let mut center = dock.center_pitch.unwrap_or_else(|| {
        if region.notes.is_empty() {
            64.0
        } else {
            fallback_pitch()
        }
    });
    let max_scroll = (length * dock.beat_px - rect.width()).max(0.0);
    let (delta, zoom_delta, mods, hover, middle_down, middle) = ui.input(|i| {
        (
            i.smooth_scroll_delta,
            i.zoom_delta(),
            i.modifiers,
            i.pointer.hover_pos().or_else(|| i.pointer.interact_pos()),
            i.pointer.middle_down(),
            if i.pointer.middle_down() {
                i.pointer.delta()
            } else {
                egui::Vec2::ZERO
            },
        )
    });
    if hover.is_some_and(|pt| area.contains(pt)) {
        if middle_down {
            ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
        }
        let is_ctrl = mods.ctrl || mods.command;
        let is_alt = mods.alt;
        let z_factor = crate::widgets::wheel_zoom_factor(delta.y, zoom_delta);
        if (is_alt || (is_ctrl && mods.shift)) && (z_factor - 1.0).abs() > 1e-4 {
            let pointer_y = hover.map_or(rect.center().y, |pt| pt.y);
            let pitch_under_cursor = center + (rect.center().y - pointer_y) / dock.key_h;
            let new_key_h = (dock.key_h * z_factor).clamp(7.0, 28.0);
            center = pitch_under_cursor - (rect.center().y - pointer_y) / new_key_h;
            dock.key_h = new_key_h;
        } else if (is_ctrl || (zoom_delta - 1.0).abs() > 1e-4) && (z_factor - 1.0).abs() > 1e-4 {
            let pointer_x = hover.map_or(rect.left(), |pt| pt.x);
            let (new_scroll, new_beat_px) = crate::widgets::cursor_anchored_zoom(
                rect.left(),
                pointer_x,
                dock.scroll,
                dock.beat_px,
                z_factor,
                12.0,
                400.0,
            );
            dock.catch = false;
            dock.catch_jump = false;
            dock.beat_px = new_beat_px;
            dock.scroll = new_scroll;
        } else if ui.rect_contains_pointer(rect) {
            let x = if mods.shift && delta.x == 0.0 {
                delta.y
            } else {
                delta.x
            };
            let y = if mods.shift { 0.0 } else { delta.y };
            if x != 0.0 || middle.x != 0.0 {
                dock.catch = false;
                dock.catch_jump = false;
            }
            dock.scroll -= x + middle.x;
            center += (y + middle.y) / dock.key_h;
        }
    }
    let position = (p.position_beats - origin) as f32;
    if (dock.catch_jump || (dock.catch && (p.playing || p.recording)))
        && (0.0..=length).contains(&position)
    {
        dock.scroll =
            crate::piano_roll::follow_scroll(dock.scroll, rect.width(), position * dock.beat_px);
    }
    dock.catch_jump = false;
    let half_rows = (rect.height() / (2.0 * dock.key_h)).min(64.0);
    center = center.clamp(half_rows - 0.5, 127.5 - half_rows);
    dock.center_pitch = Some(center);
    dock.scroll = dock.scroll.clamp(0.0, max_scroll);
    let grid = Grid {
        rect,
        beat_px: dock.beat_px,
        scroll: dock.scroll,
        key_h: dock.key_h,
        top_pitch: center + half_rows,
        origin,
        length,
        snap: NoteGrid {
            sigs: sigs.as_ref(),
            settings: s.tracks.grid,
            mode: s.tracks.snap,
            beat_px: dock.beat_px,
            origin,
        },
        tempo: &tempo,
    };
    let focused_pitch = dock
        .focus
        .and_then(|i| region.notes.get(i))
        .map(|n| n.pitch);
    paint_grid(
        ui,
        &grid,
        keys,
        ruler,
        s.app_settings.display_middle_c,
        focused_pitch,
    );
    let response = ui
        .interact(
            ruler,
            ui.scope_id().with("aria_ruler"),
            Sense::click_and_drag(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    // Resolve the note under the pointer before the playhead drag borrows the project.
    let note_under_pointer = response
        .interact_pointer_pos()
        .map(|pos| grid.beat(pos.x).max(0.0))
        .and_then(|beat| {
            region
                .notes
                .iter()
                .position(|n| (n.start..n.start + n.len).contains(&beat))
        });
    if response.drag_started() {
        tracks_area::begin_playhead_drag(p);
    }
    if let Some(pos) = response
        .interact_pointer_pos()
        .filter(|_| response.clicked() || response.dragged())
    {
        let beat = grid.beat(pos.x);
        let beat = if ui.input(|i| i.modifiers.alt) {
            beat
        } else {
            grid.quantize(beat)
        };
        let position = (origin + f64::from(beat)).max(0.0);
        if response.dragged() {
            tracks_area::update_playhead_drag(p, position);
        } else {
            p.position_beats = position;
            if let Some(i) = note_under_pointer {
                if dock.focus != Some(i) {
                    dock.select(i, false);
                }
            }
        }
    }
    if response.drag_stopped()
        || (p.is_playhead_dragging && !ui.input(|i| i.pointer.primary_down()))
    {
        tracks_area::end_playhead_drag(p);
    }
    let ghost_track = dock.ghost_track;
    paint_ghost_track(ui, &grid, p, target.0, ghost_track);
    let region = &mut p.tracks[target.0].regions[target.1];
    paint_waveform_ghost(ui, &grid, region, length);
    let prev_focus = dock.focus;
    let prev_count = region.notes.len();
    let mut changed = grid_input(ui, &grid, region, dock);
    let new_focus = dock.focus;
    let new_count = region.notes.len();
    changed |= paint_notes(ui, &grid, dock, region, s.app_settings.display_middle_c);
    changed |= inline_text(ui, &grid, dock, region);
    let header = Rect::from_min_max(
        pos2(keys.right(), grid_bottom),
        pos2(area.right(), lane.top()),
    );
    ui.painter_at(header)
        .rect_filled(header, 0, theme::active_tokens().menu_bar_bg);
    let lane_keys = Rect::from_min_max(
        pos2(keys.left(), grid_bottom),
        pos2(keys.right(), lane.bottom()),
    );
    let lane_chrome = ui.painter_at(lane_keys);
    lane_chrome.rect_filled(lane_keys, 0, theme::active_tokens().chrome_bg);
    lane_chrome.vline(
        lane_keys.right() - 1.0,
        lane_keys.y_range(),
        theme::BORDER_STROKE,
    );
    let param_box = Rect::from_min_max(
        pos2(keys.left(), grid_bottom),
        pos2(keys.right() - 1.0, lane.top()),
    );
    ui.painter_at(param_box)
        .rect_filled(param_box, 0, theme::active_tokens().menu_bar_bg);
    let mut param_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("expression_param_box")
            .max_rect(param_box.shrink2(vec2(1.0, 2.0))),
    );
    param_ui.set_clip_rect(ui.clip_rect().intersect(param_box));
    param_ui.centered_and_justified(|ui| {
        egui::ComboBox::from_id_salt("expression_parameter")
            .selected_text(short_label(dock.parameter))
            .width((param_box.width() - 2.0).max(54.0))
            .show_ui(ui, |ui| {
                for parameter in Parameter::ALL {
                    ui.selectable_value(&mut dock.parameter, parameter, label(parameter));
                }
            });
    });
    let mut header_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("expression_header")
            .max_rect(header.shrink2(vec2(6.0, 3.0))),
    );
    header_ui.set_clip_rect(ui.clip_rect().intersect(header));
    header_ui.horizontal(|ui| {
        let freehand = dock.draw_mode == DrawMode::Freehand;
        if ui.selectable_label(!freehand, tr("Nodes")).clicked() {
            dock.draw_mode = DrawMode::Nodes;
        }
        if ui.selectable_label(freehand, tr("Freehand")).clicked() {
            dock.draw_mode = DrawMode::Freehand;
        }
        if max_scroll > 0.0 {
            ui.style_mut().spacing.slider_width = 96.0;
            ui.add(egui::Slider::new(&mut dock.scroll, 0.0..=max_scroll).show_value(false))
                .on_hover_text(tr("Scroll Horizontally"));
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 3.0;
            ui.style_mut().spacing.slider_width = 56.0;
            if ui
                .small_button("+")
                .on_hover_text(tr("Vertical Zoom"))
                .clicked()
            {
                dock.key_h = (dock.key_h + 2.0).min(28.0);
            }
            ui.add(egui::Slider::new(&mut dock.key_h, 7.0..=28.0).show_value(false))
                .on_hover_text(tr("Vertical Zoom"));
            if ui
                .small_button("-")
                .on_hover_text(tr("Vertical Zoom"))
                .clicked()
            {
                dock.key_h = (dock.key_h - 2.0).max(7.0);
            }
            ui.separator();
            if ui
                .small_button("+")
                .on_hover_text(tr("Horizontal Zoom"))
                .clicked()
            {
                dock.beat_px = (dock.beat_px * 1.15).min(400.0);
            }
            ui.add(
                egui::Slider::new(&mut dock.beat_px, 12.0..=400.0)
                    .logarithmic(true)
                    .show_value(false),
            )
            .on_hover_text(tr("Horizontal Zoom"));
            if ui
                .small_button("-")
                .on_hover_text(tr("Horizontal Zoom"))
                .clicked()
            {
                dock.beat_px = (dock.beat_px / 1.15).max(12.0);
            }
        });
    });
    let focus_for_timing = dock.focus;
    let show_timing = dock.show_timing;
    let audition = dock.audition;
    changed |= expression_lane(ui, lane, &grid, dock, region);
    if show_timing {
        changed |= paint_timing(ui, &grid, p, &s.aria, target, focus_for_timing);
    }
    if audition && (new_focus != prev_focus || new_count > prev_count) {
        if let Some(idx) = new_focus {
            aria_track::preview_note_audition(p, s, target.0, target.1, idx);
        }
    }
    let x = grid.x((p.position_beats - origin) as f32);
    if x >= rect.left() && x <= rect.right() {
        let stroke = Stroke::new(1.0, theme::TEXT);
        ui.painter_at(ruler).vline(x, ruler.y_range(), stroke);
        ui.painter_at(rect).vline(x, rect.y_range(), stroke);
        ui.painter_at(lane).vline(x, lane.y_range(), stroke);
    }
    changed
}

pub fn show(ui: &mut Ui, p: &mut Project, s: &mut UiState) {
    let area = ui.available_rect_before_wrap();
    let (tab_bar, _) = ui.allocate_exact_size(vec2(area.width(), TAB_HEIGHT), Sense::hover());
    ui.painter().rect_filled(tab_bar, 0, theme::active_tokens().chrome_bg);
    for (i, (label, rect)) in tab_rects(ui, tab_bar).into_iter().enumerate() {
        if tab(ui, label, rect, i == 2) && i != 2 {
            s.score_tab = i == 1;
            s.bottom = Bottom::PianoRoll;
        }
    }
    s.note_editor_hovered(ui, area);
    let Some(target) = s.aria_dock.target(p) else {
        note_strip(ui, None, None, 0.0);
        let create = aria_track::active_track(p, s).map(|_| tr("+ Create Aria Region"));
        let setup = tr("Import / Setup…");
        ui.vertical_centered(|ui| {
            ui.add_space(16.0);
            ui.label(tr("Select an Aria region to edit its notes."));
            let font = egui::TextStyle::Button.resolve(ui.style());
            let spacing = ui.spacing();
            let width = create
                .into_iter()
                .chain([setup])
                .map(|label| {
                    ui.painter()
                        .layout_no_wrap(label.into(), font.clone(), theme::TEXT)
                        .size()
                        .x
                        + 2.0 * spacing.button_padding.x
                })
                .sum::<f32>()
                + create.map_or(0.0, |_| spacing.item_spacing.x);
            ui.horizontal(|ui| {
                ui.add_space(((ui.available_width() - width) * 0.5).max(0.0));
                if create.is_some_and(|label| ui.button(label).clicked()) {
                    aria_track::create_region(p, s);
                }
                if ui.button(setup).clicked() {
                    s.aria.open = true;
                }
            });
        });
        return;
    };
    let dock = &mut s.aria_dock;
    let region = &p.tracks[target.0].regions[target.1];
    let length = p.region_len_beats(region) as f32;
    let count = region.notes.len();
    dock.selected.retain(|&i| i < count);
    dock.focus = dock
        .focus
        .filter(|&i| dock.selected.contains(&i))
        .or_else(|| dock.selected.last().copied());
    dock.inline = dock.inline.filter(|&i| i < count);
    if dock
        .drag
        .as_ref()
        .is_some_and(|drag| drag.notes.iter().any(|(i, _)| *i >= count))
    {
        dock.drag = None;
    }
    let active_bank = region.aria.as_ref().and_then(|part| part.voicebank.clone());
    let mut actions = toolbar(
        ui,
        dock,
        &mut s.tracks.snap,
        &mut s.tracks.grid,
        (s.can_undo, s.can_redo),
        &p.tracks,
        target.0,
        &s.aria,
        active_bank.as_deref(),
    );
    if s.piano_focus && !ui.ctx().egui_wants_keyboard_input() {
        ui.input_mut(|input| {
            actions.delete |= input.consume_key(egui::Modifiers::NONE, egui::Key::Delete)
                || input.consume_key(egui::Modifiers::NONE, egui::Key::Backspace);
            actions.select_all |= input.consume_key(egui::Modifiers::COMMAND, egui::Key::A);
        });
    }
    if actions.undo.is_some() {
        s.undo_cmd = actions.undo;
        dock.reset_notes();
    }
    if actions.select_all {
        dock.selected = (0..count).collect();
        dock.focus = dock.selected.first().copied();
    }
    let track = &mut p.tracks[target.0];
    let region = &mut track.regions[target.1];
    let mut changed = false;
    if actions.delete && !dock.selected.is_empty() {
        let mut i = 0;
        region.notes.retain(|_| {
            let keep = !dock.selected.contains(&i);
            i += 1;
            keep
        });
        if let Some(part) = &mut region.aria {
            part.retain_notes(&region.notes);
        }
        dock.reset_notes();
        changed = true;
    }
    changed |= actions.batch && batch_lyrics(region, dock);
    if actions.vibrato || actions.clear_curve {
        for &i in &dock.selected {
            if let Some(data) = aria_track::edit_data(region, i) {
                if actions.vibrato {
                    data.vibrato.length = if data.vibrato.length > 0.0 { 0.0 } else { 65.0 };
                }
                if actions.clear_curve {
                    data.curves[dock.parameter as usize].clear();
                }
                changed = true;
            }
        }
    }
    if let Some(path) = actions.bank {
        aria_track::set_bank(p, target, path);
    }
    let body = ui.available_rect_before_wrap();
    let region = &mut p.tracks[target.0].regions[target.1];
    let mut editor_ui = ui.new_child(egui::UiBuilder::new().id_salt("aria_canvas").max_rect(body));
    editor_ui.set_clip_rect(ui.clip_rect().intersect(body));
    changed |= note_strip(&mut editor_ui, Some(region), s.aria_dock.focus, length);
    if editor_ui.available_height() >= 100.0 {
        changed |= canvas(&mut editor_ui, p, s, target, length);
    }
    ui.allocate_rect(body, Sense::hover());
    if s.aria_dock.show_inspector {
        let mut inspector_action = InspectorAction::None;
        let track_name = p.tracks[target.0].name.clone();
        egui::Area::new(ui.scope_id().with("aria_voice_inspector"))
            .order(egui::Order::Foreground)
            .fixed_pos(body.min + vec2(60.0, 44.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::new()
                    .fill(theme::active_tokens().well_bg)
                    .stroke(theme::BORDER_STROKE)
                    .corner_radius(8)
                    .inner_margin(egui::Margin::same(10))
                    .show(ui, |ui| {
                        ui.set_width(360.0);
                        let region = &mut p.tracks[target.0].regions[target.1];
                        inspector_action = inspector(
                            ui,
                            &mut s.aria_dock,
                            &s.aria,
                            target,
                            &track_name,
                            region,
                            &mut changed,
                        );
                    });
            });
        match inspector_action {
            InspectorAction::Setup => s.aria.open = true,
            InspectorAction::Bank(path) => aria_track::set_bank(p, target, path),
            InspectorAction::None => {}
        }
    }
    if changed {
        p.song_rev += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn aria_dock_opens_only_in_a_vocal_context_even_when_unlinked() {
        let mut project = Project::empty();
        let vocal = project.add_track(TrackKind::Aria);
        let midi = project.add_track(TrackKind::Instrument);
        project.selected_track = vocal;
        project.position_beats = 4.0;
        let mut ui = UiState::new();
        route(&project, &mut ui);
        assert!(ui.bottom == Bottom::Aria);
        assert_eq!(ui.aria_dock.target(&project), None);
        assert_eq!(
            aria_track::create_region(&mut project, &mut ui),
            Some((vocal, 0))
        );
        assert_eq!(project.tracks[vocal].regions[0].start_bar, 2.0);
        route(&project, &mut ui);
        assert!(ui.bottom == Bottom::Aria);
        assert_eq!(ui.aria_dock.target(&project), Some((vocal, 0)));
        ui.aria_dock.linked = false;
        project.selected_track = midi;
        ui.tracks.clear_selection();
        route(&project, &mut ui);
        assert!(ui.bottom == Bottom::PianoRoll);
        assert_eq!(aria_track::active_track(&project, &ui), None);
        assert_eq!(ui.aria_dock.target(&project), Some((vocal, 0)));
        ui.tracks.select_only(vocal, 0);
        route(&project, &mut ui);
        assert!(ui.bottom == Bottom::Aria);
        ui.aria_dock.linked = true;
        ui.tracks.clear_selection();
        route(&project, &mut ui);
        assert_eq!(ui.aria_dock.target(&project), None);
    }
}
