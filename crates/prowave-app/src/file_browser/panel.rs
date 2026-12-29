use super::catalog::{Field, Kind, Op, Place, Rule, Search};
use super::table::{self, RowAction};
use super::{BrowserView, Layout, Media, Mode, Tab};
use crate::i18n::{tr, trf};
use crate::model::Project;
use crate::piano_roll::Audition;
use crate::{icons, theme};
use egui::{pos2, vec2, Align, Align2, Button, Rect, Response, RichText, Sense, Ui};
use icons::regular as glyph;
use std::path::{Path, PathBuf};

const CONTROL: f32 = 26.0;
const MAX_RULES: usize = 10;

fn icon(ui: &mut Ui, symbol: &str, label: &str, enabled: bool, selected: bool) -> Response {
    let response = ui.add_enabled(
        enabled,
        Button::new("")
            .min_size(vec2(CONTROL, CONTROL))
            .selected(selected),
    );
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, enabled, selected, label));
    icons::paint_regular(
        ui.painter(),
        response.rect,
        symbol,
        16.0,
        if enabled {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        },
    );
    if enabled {
        response.on_hover_text(label)
    } else {
        response.on_disabled_hover_text(label)
    }
}

fn chrome(fill: egui::Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::symmetric(8, 6))
}

pub(super) fn show(
    ui: &mut Ui,
    v: &mut BrowserView,
    project: &mut Project,
    project_folder: Option<&Path>,
    events: &mut Vec<Audition>,
    audio_available: bool,
) {
    ui.spacing_mut().item_spacing = vec2(4.0, 4.0);
    let loops = v.open == Some(Tab::Loops);
    chrome(theme::active_tokens().chrome_bg).show(ui, |ui| {
        ui.set_width(ui.available_width());
        mode_bar(ui, v, project, loops);
        if !v.is_project() {
            navigation(ui, v, project_folder);
        }
        breadcrumbs(ui, v, project_folder);
        search(ui, v);
    });

    egui::Panel::bottom("file-browser-footer")
        .frame(chrome(theme::active_tokens().chrome_bg))
        .default_size(44.0)
        .show(ui, |ui| footer(ui, v, events, audio_available));

    let project_mode = v.is_project();
    let columns = v.column_view();
    let old_sort = v.sort;
    let action = if v.listing.columns.is_empty() {
        table::empty(
            ui,
            if v.loading {
                tr("Loading…")
            } else {
                tr("No items")
            },
        );
        None
    } else if columns {
        table::columns(
            ui,
            &v.listing.columns,
            v.selected.as_ref(),
            std::mem::take(&mut v.scroll_columns),
            loops,
        )
    } else {
        table::list(
            ui,
            &v.listing.columns[0].1,
            v.selected.as_ref(),
            project_mode,
            loops,
            &mut v.sort,
            &mut v.table,
        )
    };
    if old_sort != v.sort {
        v.rescan(false, false);
    }
    match action {
        Some(RowAction::Select(key)) => v.select(key),
        Some(RowAction::Open(key)) => v.open_row(key),
        Some(RowAction::Drag(key)) => v.drag_row(key),
        None => {}
    }
    dialogs(ui.ctx(), v);
}

fn mode_bar(ui: &mut Ui, v: &mut BrowserView, p: &mut Project, loops: bool) {
    ui.horizontal(|ui| {
        if loops {
            ui.strong(tr("Loops"));
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                if ui.button(tr("Choose Folder…")).clicked() {
                    v.choose_loop_folder();
                }
            });
            return;
        }
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 0.0;
            for (mode, label, corner) in [
                (
                    Mode::Project,
                    tr("Project"),
                    egui::CornerRadius {
                        nw: 5,
                        sw: 5,
                        ne: 0,
                        se: 0,
                    },
                ),
                (
                    Mode::Files,
                    tr("All Files"),
                    egui::CornerRadius {
                        nw: 0,
                        sw: 0,
                        ne: 5,
                        se: 5,
                    },
                ),
            ] {
                let active = v.mode == mode;
                let button = Button::new(label)
                    .min_size(vec2(76.0, CONTROL))
                    .selected(active)
                    .corner_radius(corner);
                if ui.add(button).clicked() && !active {
                    v.mode = mode;
                    v.sort = Default::default();
                    v.navigation_changed();
                }
            }
        });
        if v.is_project() {
            ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
                let tip = tr("Remove unused project entries without deleting files.");
                let button = Button::new(tr("Remove Unused Entries")).truncate();
                let response = ui.add_enabled(!p.media_pool.is_empty(), button);
                if response
                    .on_hover_text(tip)
                    .on_disabled_hover_text(tip)
                    .clicked()
                {
                    v.remove_unused(p);
                }
            });
        }
    });
}

fn navigation(ui: &mut Ui, v: &mut BrowserView, project_folder: Option<&Path>) {
    ui.horizontal(|ui| {
        for (delta, symbol, label) in [
            (-1, glyph::CARET_LEFT, tr("Back")),
            (1, glyph::CARET_RIGHT, tr("Forward")),
        ] {
            if icon(
                ui,
                symbol,
                label,
                v.history().is_some_and(|h| h.can_step(delta)),
                false,
            )
            .clicked()
            {
                v.step(delta);
            }
        }
        ui.separator();
        let locations = [
            (
                glyph::HARD_DRIVES,
                tr("Computer / Drives"),
                Some(Place::Computer),
            ),
            (
                glyph::HOUSE,
                tr("Home"),
                Some(Place::folder(v.home.clone())),
            ),
            (
                glyph::FOLDER_OPEN,
                tr("Current Project Folder"),
                project_folder.map(|p| Place::folder(p.to_owned())),
            ),
            (
                glyph::MUSIC_NOTES,
                tr("User Loops"),
                Some(Place::folder(v.loops_dir.clone())),
            ),
            (glyph::BOOKMARKS, tr("Bookmarks"), Some(Place::Bookmarks)),
        ];
        for (glyph, label, place) in locations {
            let active = place.as_ref() == Some(v.place());
            if icon(ui, glyph, label, place.is_some(), active).clicked() {
                if let Some(place) = place {
                    v.go(place);
                }
            }
        }
        ui.with_layout(egui::Layout::right_to_left(Align::Center), |ui| {
            let in_folder = matches!(v.place(), Place::Folder { .. });
            let available = in_folder && !v.search().active();
            let column_hint = if available {
                tr("Miller Column View")
            } else {
                tr("Column view is available when browsing a folder without filters.")
            };
            if icon(ui, glyph::COLUMNS, column_hint, available, v.column_view()).clicked()
                && v.layout != Layout::Columns
            {
                v.layout = Layout::Columns;
                v.scroll_columns = true;
                v.rescan(false, true);
            }
            if icon(
                ui,
                glyph::LIST_DASHES,
                tr("List View"),
                true,
                !v.column_view(),
            )
            .clicked()
                && v.layout != Layout::List
            {
                v.layout = Layout::List;
                v.rescan(false, true);
            }
        });
    });
}

fn breadcrumbs(ui: &mut Ui, v: &mut BrowserView, project_folder: Option<&Path>) {
    let place = v.place().clone();
    let reveal_current = std::mem::take(&mut v.scroll_breadcrumb);
    let count = v.listing.columns.last().map_or(0, |(_, rows)| rows.len());
    let summary = if v.loading {
        tr("Loading…").to_owned()
    } else if count == 1 {
        tr("1 item").to_owned()
    } else {
        trf("{} items", &[&count])
    };
    let height = 24.0;
    let mut jump = None;
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
    ui.painter().rect_filled(rect, 4.0, theme::active_tokens().canvas_bg);
    ui.painter()
        .rect_stroke(rect, 4.0, theme::BORDER_STROKE, egui::StrokeKind::Inside);
    let count_w = (ui
        .painter()
        .layout_no_wrap(
            summary.clone(),
            egui::FontId::proportional(11.0),
            theme::TEXT_MUTED,
        )
        .size()
        .x
        + 16.0)
        .min(rect.width() * 0.4);
    let count_rect = Rect::from_min_max(
        pos2(rect.right() - count_w, rect.top()),
        rect.right_bottom() - vec2(8.0, 0.0),
    );
    table::draw_text(
        ui,
        count_rect,
        &summary,
        11.0,
        theme::TEXT_MUTED,
        Align::Max,
        false,
    );
    let path_rect = Rect::from_min_max(
        rect.min + vec2(4.0, 1.0),
        pos2(rect.right() - count_w, rect.bottom() - 1.0),
    );
    let mut path_ui = ui.new_child(
        egui::UiBuilder::new()
            .id_salt("breadcrumb")
            .max_rect(path_rect),
    );
    path_ui.set_clip_rect(path_ui.clip_rect().intersect(path_rect));
    egui::ScrollArea::horizontal()
        .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
        .show(&mut path_ui, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                ui.spacing_mut().button_padding = vec2(4.0, 1.0);
                if v.is_project() {
                    ui.small(tr("Project Assets"));
                    return;
                }
                match &place {
                    Place::Computer => {
                        ui.small(tr("Computer / Drives"));
                    }
                    Place::Bookmarks => {
                        ui.small(tr("Bookmarks"));
                    }
                    Place::Folder { path, root } => {
                        let crumbs: Vec<_> = path
                            .ancestors()
                            .take_while(|dir| dir.starts_with(root))
                            .collect();
                        for (i, dir) in crumbs.into_iter().rev().enumerate() {
                            if i > 0 {
                                let (arrow, _) =
                                    ui.allocate_exact_size(vec2(11.0, 18.0), Sense::hover());
                                icons::paint_regular(
                                    ui.painter(),
                                    arrow,
                                    glyph::CARET_RIGHT,
                                    10.0,
                                    theme::TEXT_MUTED,
                                );
                            }
                            let label = if dir == v.home {
                                tr("Home").into()
                            } else if dir == v.loops_dir {
                                tr("User Loops").into()
                            } else if Some(dir) == project_folder {
                                tr("Current Project Folder").into()
                            } else {
                                dir.file_name().unwrap_or(dir.as_os_str()).to_string_lossy()
                            };
                            let button = Button::new(RichText::new(label).size(11.0))
                                .frame_when_inactive(false)
                                .min_size(vec2(0.0, 20.0))
                                .wrap_mode(egui::TextWrapMode::Extend);
                            let resp = ui.add(button).on_hover_text(dir.display().to_string());
                            if reveal_current && dir == path {
                                ui.scroll_to_rect(resp.rect, Some(Align::Max));
                            }
                            if resp.clicked() && dir != path {
                                jump = Some(dir.to_owned());
                            }
                        }
                    }
                }
            });
        });
    if let Some(path) = jump {
        v.drill(path);
    }
}

fn search(ui: &mut Ui, v: &mut BrowserView) {
    let was_columns = v.column_view();
    let previous = v.search().clone();
    ui.horizontal(|ui| {
        let (rect, _) = ui.allocate_exact_size(vec2(20.0, CONTROL), Sense::hover());
        icons::paint_regular(
            ui.painter(),
            rect,
            glyph::MAGNIFYING_GLASS,
            15.0,
            theme::TEXT_MUTED,
        );
        let width =
            (ui.available_width() - 2.0 * (CONTROL + ui.spacing().item_spacing.x)).max(40.0);
        let search = ui.add_sized(
            [width, CONTROL],
            egui::TextEdit::singleline(&mut v.search_mut().text).hint_text(tr("Search")),
        );
        if icon(
            ui,
            glyph::X,
            tr("Clear Search"),
            !v.search().text.is_empty(),
            false,
        )
        .clicked()
        {
            v.search_mut().text.clear();
            search.request_focus();
        }
        if icon(
            ui,
            if v.conditions_open {
                glyph::MINUS
            } else {
                glyph::PLUS
            },
            if v.conditions_open {
                tr("Hide Search Conditions")
            } else {
                tr("Show Search Conditions")
            },
            true,
            v.conditions_open || !v.search().rules.is_empty(),
        )
        .clicked()
        {
            v.conditions_open = !v.conditions_open;
            if v.conditions_open && v.search().rules.is_empty() {
                v.search_mut().rules.push(Rule::new(Field::Name));
            }
        }
    });
    if v.open == Some(Tab::Loops) && !v.capture_tags.is_empty() {
        let mut filter = None;
        ui.horizontal_wrapped(|ui| {
            for tag in &v.capture_tags {
                let selected = v.search().text == *tag;
                if ui.selectable_label(selected, tag).clicked() {
                    filter = Some(if selected { String::new() } else { tag.clone() });
                }
            }
        });
        if let Some(filter) = filter {
            v.search_mut().text = filter;
        }
    }
    if v.conditions_open {
        conditions(ui, v.search_mut());
    }
    if v.search() != &previous {
        v.scroll_columns = true;
        v.rescan(true, was_columns != v.column_view());
    }
}

fn conditions(ui: &mut Ui, search: &mut Search) {
    ui.horizontal_wrapped(|ui| {
        let label = tr("Match {} of the following conditions:");
        let (prefix, suffix) = label.split_once("{}").unwrap_or((label, ""));
        ui.label(prefix.trim());
        let all = tr("all");
        let any = tr("any");
        choose(
            ui,
            "match",
            &mut search.any,
            &[(false, all), (true, any)],
            64.0,
        );
        ui.label(suffix.trim());
    });
    let mut remove = None;
    let mut add = false;
    let len = search.rules.len();
    let max_h = (ui.available_height() * 0.32).clamp(32.0, 142.0);
    egui::ScrollArea::vertical()
        .id_salt("rules")
        .max_height(max_h)
        .show(ui, |ui| {
            for (index, rule) in search.rules.iter_mut().enumerate() {
                ui.push_id(index, |ui| {
                    ui.horizontal(|ui| {
                        rule_fields(ui, rule);
                        if icon(ui, glyph::MINUS, tr("Remove Condition"), true, false).clicked() {
                            remove = Some(index);
                        }
                        if icon(ui, glyph::PLUS, tr("Add Condition"), len < MAX_RULES, false)
                            .clicked()
                        {
                            add = true;
                        }
                    });
                });
            }
            if len == 0 {
                add = ui.button(tr("Add Condition")).clicked();
            }
        });
    if let Some(i) = remove {
        search.rules.remove(i);
    }
    if add {
        search.rules.push(Rule::new(Field::Name));
    }
}

fn choose<T: Copy + PartialEq>(
    ui: &mut Ui,
    id: &str,
    value: &mut T,
    items: &[(T, &str)],
    width: f32,
) {
    if let Some((_, label)) = items.iter().find(|(item, _)| item == value) {
        egui::ComboBox::from_id_salt(id)
            .width(width)
            .truncate()
            .selected_text(*label)
            .show_ui(ui, |ui| {
                for &(item, label) in items {
                    ui.selectable_value(value, item, label);
                }
            })
            .response
            .on_hover_text(*label);
    }
}

fn rule_fields(ui: &mut Ui, rule: &mut Rule) {
    let fields = [
        (Field::Kind, tr("Kind")),
        (Field::Name, tr("Name")),
        (Field::Path, tr("Path")),
        (Field::Extension, tr("Extension")),
        (Field::Size, tr("Size")),
        (Field::Date, tr("Modified Date")),
    ];
    let width = (ui.available_width() - 2.0 * (CONTROL + ui.spacing().item_spacing.x)).max(94.0);
    let old = rule.field;
    choose(
        ui,
        "field",
        &mut rule.field,
        &fields,
        (width * 0.27).min(134.0),
    );
    if old != rule.field {
        *rule = Rule::new(rule.field);
    }
    let kinds = [
        (None, tr("Any File")),
        (Some(Kind::Audio), tr("Audio")),
        (Some(Kind::Midi), tr("MIDI")),
        (Some(Kind::Project), tr("Project")),
        (Some(Kind::Instrument), tr("Instrument")),
        (Some(Kind::Vocal), tr("Vocal")),
        (Some(Kind::Loop), tr("Loops")),
        (Some(Kind::Other), tr("Other")),
    ];
    let texts = [
        (Op::Contains, tr("Contains")),
        (Op::Starts, tr("Starts With")),
        (Op::Ends, tr("Ends With")),
    ];
    let sizes = [
        (Op::Greater, tr("Larger Than")),
        (Op::Less, tr("Smaller Than")),
    ];
    let dates = [
        (Op::Within, tr("Within Last")),
        (Op::Before, tr("Before")),
        (Op::After, tr("After")),
    ];
    let ops: &[_] = match rule.field {
        Field::Kind => {
            choose(
                ui,
                "kind",
                &mut rule.kind,
                &kinds,
                (ui.available_width() - 2.0 * (CONTROL + ui.spacing().item_spacing.x)).max(40.0),
            );
            return;
        }
        Field::Name | Field::Path => &texts,
        Field::Extension => &[],
        Field::Size => &sizes,
        Field::Date => &dates,
    };
    if !ops.is_empty() {
        choose(ui, "op", &mut rule.op, ops, (width * 0.28).min(134.0));
    }
    let hint = match rule.field {
        Field::Extension => "wav",
        Field::Size => tr("Size in KiB"),
        Field::Date if rule.op == Op::Within => tr("Days"),
        Field::Date => "YYYY-MM-DD",
        _ => "",
    };
    let available =
        (ui.available_width() - 2.0 * (CONTROL + ui.spacing().item_spacing.x)).max(36.0);
    let color = if rule.invalid() {
        theme::ACCENT_AMBER
    } else {
        theme::TEXT
    };
    let response = ui.add_sized(
        [available, CONTROL],
        egui::TextEdit::singleline(&mut rule.text)
            .hint_text(hint)
            .text_color(color),
    );
    if rule.invalid() {
        response.on_hover_text(if rule.field == Field::Date && rule.op != Op::Within {
            tr("Enter a valid date in YYYY-MM-DD format.")
        } else {
            tr("Enter a non-negative whole number.")
        });
    }
}

fn footer(ui: &mut Ui, v: &mut BrowserView, events: &mut Vec<Audition>, audio_available: bool) {
    let note = v.notice.clone().or_else(|| {
        if let Some(error) = &v.listing.error {
            Some(trf("Cannot read folder: {}", &[error]))
        } else if v.listing.limited {
            Some(tr("Too many results. Narrow your search.").to_owned())
        } else if v.listing.incomplete {
            Some(tr("Some locations could not be read.").to_owned())
        } else {
            None
        }
    });
    if let Some(note) = note {
        ui.add(
            egui::Label::new(RichText::new(&note).size(11.0).color(theme::ACCENT_AMBER)).truncate(),
        )
        .on_hover_text(note);
    }
    ui.horizontal(|ui| {
        let playing = v.preview.playing();
        let play_label = if !audio_available {
            tr("Audio output unavailable")
        } else if playing {
            tr("Stop Preview")
        } else {
            tr("Play Preview")
        };
        if icon(
            ui,
            if playing { glyph::STOP } else { glyph::PLAY },
            play_label,
            audio_available && v.preview.selected(),
            playing,
        )
        .clicked()
        {
            if let Some(error) = v.preview.toggle(events, ui.ctx()) {
                v.notice = Some(error);
            }
        }
        let auto = tr("Auto-Preview");
        let auto_button = Button::new(auto).selected(v.preview.auto).truncate();
        if ui
            .add_enabled(audio_available, auto_button)
            .on_hover_text(auto)
            .clicked()
        {
            v.preview.auto = !v.preview.auto;
        }
        let more = icon(ui, glyph::DOTS_THREE, tr("Browser Actions"), true, false);
        egui::Popup::menu(&more).show(|ui| actions(ui, v));

        let selected = v.selected().filter(|row| Media::can_open(row));
        let open = selected.is_some_and(|row| matches!(row.kind, Kind::Project | Kind::Folder));
        let action = if open { tr("Open") } else { tr("Import") };
        let action_width = (ui
            .painter()
            .layout_no_wrap(action.into(), egui::FontId::proportional(12.5), theme::TEXT)
            .size()
            .x
            + 22.0)
            .max(70.0);
        let key = selected.map(|r| r.key.clone());
        let wave_width =
            (ui.available_width() - action_width - ui.spacing().item_spacing.x).max(12.0);
        waveform(ui, v, events, wave_width);
        let button = Button::new(action)
            .min_size(vec2(action_width, CONTROL))
            .truncate();
        let button = if key.is_some() {
            button.fill(theme::ALLOY_BLUE)
        } else {
            button
        };
        if ui.add_enabled(key.is_some(), button).clicked() {
            if let Some(key) = key {
                v.open_row(key);
            }
        }
    });
}

fn waveform(ui: &mut Ui, v: &mut BrowserView, events: &mut Vec<Audition>, width: f32) {
    let ready = v.preview.peaks().is_some();
    let (rect, response) = ui.allocate_exact_size(
        vec2(width, CONTROL),
        if ready {
            Sense::click_and_drag()
        } else {
            Sense::hover()
        },
    );
    if response.clicked() || response.dragged() || response.drag_stopped() {
        if let Some(pos) = response.interact_pointer_pos() {
            v.preview.seek((pos.x - rect.left()) / rect.width(), events);
        }
    }
    let painter = ui.painter();
    painter.rect_filled(rect, 4.0, theme::active_tokens().canvas_bg);
    painter.rect_stroke(rect, 4.0, theme::BORDER_STROKE, egui::StrokeKind::Inside);
    if let Some(peaks) = v.preview.peaks() {
        let inner = rect.shrink2(vec2(4.0, 4.0));
        let center = inner.center().y;
        let progress = v.preview.position();
        let bins = (inner.width() as usize).clamp(1, peaks.len());
        let painter = ui.painter_at(inner);
        for bin in 0..bins {
            let start = bin * peaks.len() / bins;
            let end = (bin + 1) * peaks.len() / bins;
            let (low, high) = peaks[start..end]
                .iter()
                .fold((0.0_f32, 0.0_f32), |(l, h), &(a, b)| (l.min(a), h.max(b)));
            let fraction = (bin as f32 + 0.5) / bins as f32;
            let x = egui::lerp(inner.x_range(), fraction);
            let half_height = inner.height() * 0.48;
            painter.vline(
                x,
                center - (high.clamp(0.0, 1.0) * half_height).max(0.6)
                    ..=center + (-low.clamp(-1.0, 0.0) * half_height).max(0.6),
                egui::Stroke::new(
                    1.0,
                    if fraction <= progress {
                        theme::ALLOY_CYAN
                    } else {
                        theme::TEXT_MUTED
                    },
                ),
            );
        }
        let x = egui::lerp(inner.x_range(), progress);
        painter.vline(x, inner.y_range(), egui::Stroke::new(1.0, theme::accent()));
        response
            .on_hover_cursor(egui::CursorIcon::ResizeHorizontal)
            .on_hover_text(tr("Scrub Preview"));
    } else if v.preview.loading {
        table::draw_text(
            ui,
            rect.shrink(3.0),
            tr("Loading…"),
            11.0,
            theme::TEXT_MUTED,
            Align::Center,
            false,
        );
    } else {
        painter.hline(
            rect.shrink(6.0).x_range(),
            rect.center().y,
            theme::BORDER_STROKE,
        );
    }
}

fn actions(ui: &mut Ui, v: &mut BrowserView) {
    let current = if v.is_project() {
        None
    } else {
        v.place().directory().map(Path::to_owned)
    };
    let can_add = current
        .as_ref()
        .is_some_and(|path| !v.bookmarks.0.contains(path));
    if ui
        .add_enabled(can_add, Button::new(tr("Bookmark Current Folder")))
        .clicked()
    {
        if let Some(path) = &current {
            v.update_bookmarks(|bookmarks| bookmarks.add(path));
        }
        ui.close();
    }
    if ui.button(tr("Manage Bookmarks…")).clicked() {
        v.manage_bookmarks = true;
        ui.close();
    }
    if ui
        .add_enabled(current.is_some(), Button::new(tr("New Folder")))
        .clicked()
    {
        v.new_folder = Some(String::new());
        ui.close();
    }
    let selected = v
        .selected()
        .filter(|row| !row.missing)
        .and_then(|row| row.key.path());
    if ui
        .add_enabled(
            current.is_some() || selected.is_some(),
            Button::new(tr("Show in System File Manager")),
        )
        .clicked()
    {
        let result = match (selected, current.as_deref()) {
            (Some(path), _) => crate::file_commands::reveal(path),
            (None, Some(path)) => open_directory(path),
            (None, None) => Ok(()),
        };
        if let Err(e) = result {
            v.notice = Some(trf("Cannot show location: {}", &[&e]));
        }
        ui.close();
    }
    ui.add_enabled_ui(!v.is_project(), |ui| {
        if ui
            .checkbox(&mut v.hidden, tr("Show Hidden & System Files"))
            .changed()
        {
            v.rescan(false, false);
        }
    });
    if ui.button(tr("Refresh")).clicked() {
        v.notice = None;
        v.rescan(false, false);
        ui.close();
    }
}

fn open_directory(path: &Path) -> std::io::Result<()> {
    let program = if cfg!(target_os = "windows") {
        "explorer"
    } else if cfg!(target_os = "macos") {
        "open"
    } else {
        "xdg-open"
    };
    std::process::Command::new(program)
        .arg(path)
        .spawn()
        .map(|_| ())
}

enum BookmarkEdit {
    Visit(PathBuf),
    Shift(usize, usize),
    Remove(usize),
}

fn dialogs(ctx: &egui::Context, v: &mut BrowserView) {
    if v.manage_bookmarks {
        let mut open = true;
        let mut change = None;
        egui::Window::new(tr("Manage Bookmarks…"))
            .id(egui::Id::unique("file-browser-bookmarks"))
            .default_width(460.0)
            .open(&mut open)
            .show(ctx, |ui| {
                if v.bookmarks.0.is_empty() {
                    ui.label(tr("No bookmarks"));
                }
                egui::ScrollArea::vertical()
                    .max_height(290.0)
                    .show(ui, |ui| {
                        for (i, path) in v.bookmarks.0.iter().enumerate() {
                            ui.horizontal(|ui| {
                                let width = (ui.available_width()
                                    - 3.0 * (CONTROL + ui.spacing().item_spacing.x))
                                    .max(70.0);
                                let text = path.to_string_lossy();
                                let button = Button::new(text.as_ref()).truncate();
                                if ui
                                    .add_sized([width, CONTROL], button)
                                    .on_hover_text(text.as_ref())
                                    .clicked()
                                {
                                    change = Some(BookmarkEdit::Visit(path.clone()));
                                }
                                if icon(ui, glyph::ARROW_UP, tr("Move Bookmark Up"), i > 0, false)
                                    .clicked()
                                {
                                    change = Some(BookmarkEdit::Shift(i, i.saturating_sub(1)));
                                }
                                if icon(
                                    ui,
                                    glyph::ARROW_DOWN,
                                    tr("Move Bookmark Down"),
                                    i + 1 < v.bookmarks.0.len(),
                                    false,
                                )
                                .clicked()
                                {
                                    change = Some(BookmarkEdit::Shift(i, i + 1));
                                }
                                if icon(ui, glyph::X, tr("Remove Bookmark"), true, false).clicked()
                                {
                                    change = Some(BookmarkEdit::Remove(i));
                                }
                            });
                        }
                    });
            });
        match change {
            Some(BookmarkEdit::Visit(path)) => {
                if v.is_project() {
                    v.mode = Mode::Files;
                    v.navigation_changed();
                }
                v.go(Place::folder(path));
                open = false;
            }
            Some(BookmarkEdit::Shift(i, j)) => v.update_bookmarks(|bookmarks| {
                bookmarks.0.swap(i, j);
                true
            }),
            Some(BookmarkEdit::Remove(i)) => v.update_bookmarks(|bookmarks| {
                bookmarks.0.remove(i);
                true
            }),
            None => {}
        }
        v.manage_bookmarks = open;
    }
    if let Some(mut name) = v.new_folder.take() {
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new(tr("New Folder"))
            .id(egui::Id::unique("file-browser-new-folder"))
            .resizable(false)
            .open(&mut open)
            .show(ctx, |ui| {
                let edit =
                    ui.add(egui::TextEdit::singleline(&mut name).hint_text(tr("Folder Name")));
                if !edit.has_focus() && name.is_empty() {
                    edit.request_focus();
                }
                let has_name = !name.trim().is_empty();
                submit =
                    has_name && edit.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                ui.horizontal(|ui| {
                    cancel = ui.button(tr("Cancel")).clicked();
                    submit |= ui
                        .add_enabled(has_name, Button::new(tr("Create")))
                        .clicked();
                });
            });
        if submit {
            v.create_folder(name.trim());
        } else if open && !cancel {
            v.new_folder = Some(name);
        }
    }
}

pub(super) fn drag_badge(ctx: &egui::Context, name: &str) {
    if let Some(pos) = ctx.input(|i| i.pointer.latest_pos()) {
        ctx.set_cursor_icon(egui::CursorIcon::Grabbing);
        egui::Area::new(egui::Id::unique("file-browser-drag"))
            .interactable(false)
            .order(egui::Order::Tooltip)
            .fixed_pos(pos + vec2(14.0, 14.0))
            .show(ctx, |ui| {
                chrome(theme::active_tokens().well_bg)
                    .stroke(egui::Stroke::new(1.0, theme::highlight()))
                    .corner_radius(5)
                    .show(ui, |ui| {
                        ui.set_max_width(240.0);
                        ui.add(egui::Label::new(name).truncate());
                    });
            });
    }
}
