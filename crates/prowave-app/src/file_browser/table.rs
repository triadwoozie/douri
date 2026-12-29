use super::catalog::{date_text, Column, Key, Kind, Row, Sort};
use super::Media;
use crate::{i18n::tr, icons, theme};
use egui::{
    pos2, vec2, Align, Align2, Color32, FontId, Layout, Rect, Response, RichText, Sense, Ui,
};
use std::path::Path;

const FILE_COLS: [Column; 4] = [Column::Name, Column::Path, Column::Date, Column::Size];
const PROJECT_COLS: [Column; 6] = [
    Column::Name,
    Column::Path,
    Column::Date,
    Column::Size,
    Column::Uses,
    Column::Status,
];
const LOOP_COLS: [Column; 8] = [
    Column::Name,
    Column::Bpm,
    Column::Key,
    Column::Beats,
    Column::Tags,
    Column::Path,
    Column::Date,
    Column::Size,
];
const ROW_H: f32 = 26.0;
const HEADER_H: f32 = 25.0;

pub(super) struct TableState {
    files: [f32; 4],
    project: [f32; 6],
    loops: [f32; 8],
    capture_loops: [f32; 5],
    pub(super) capture: bool,
}

impl Default for TableState {
    fn default() -> Self {
        Self {
            files: [0.43, 0.40, 0.10, 0.07],
            project: [0.33, 0.25, 0.12, 0.06, 0.06, 0.18],
            loops: [0.36, 0.0, 0.0, 0.0, 0.36, 0.28, 0.0, 0.0],
            capture_loops: [0.51, 0.03, 0.03, 0.03, 0.4],
            capture: false,
        }
    }
}

pub(super) enum RowAction {
    Select(Key),
    Open(Key),
    Drag(Key),
}

fn column_label(col: Column) -> &'static str {
    match col {
        Column::Name => tr("Name"),
        Column::Path => tr("Path"),
        Column::Date => tr("Date"),
        Column::Size => tr("Size"),
        Column::Uses => tr("Uses"),
        Column::Status => tr("Status"),
        Column::Bpm => tr("BPM"),
        Column::Key => tr("Key"),
        Column::Beats => tr("Beats"),
        Column::Tags => tr("Tags"),
    }
}

fn minimum(col: Column) -> f32 {
    match col {
        Column::Name => 100.0,
        Column::Path => 65.0,
        Column::Date => 73.0,
        Column::Size => 54.0,
        Column::Uses | Column::Key => 50.0,
        Column::Bpm | Column::Beats => 56.0,
        Column::Status => 56.0,
        Column::Tags => 118.0,
    }
}

fn cells(rect: Rect, widths: &[f32]) -> impl Iterator<Item = Rect> + '_ {
    widths.iter().scan(rect.left(), move |left, &width| {
        let cell = Rect::from_min_size(pos2(*left, rect.top()), vec2(width, rect.height()));
        *left += width;
        Some(cell)
    })
}

pub(super) fn list(
    ui: &mut Ui,
    rows: &[Row],
    selected: Option<&Key>,
    project: bool,
    loops: bool,
    sort: &mut Sort,
    state: &mut TableState,
) -> Option<RowAction> {
    let (columns, proportions): (&[_], &mut [f32]) = if project {
        (&PROJECT_COLS, &mut state.project)
    } else if loops && state.capture {
        (&LOOP_COLS[..5], &mut state.capture_loops)
    } else if loops || rows.iter().any(|row| row.tags.is_some()) {
        (&LOOP_COLS, &mut state.loops)
    } else {
        (&FILE_COLS, &mut state.files)
    };
    let show_summary = loops && !columns.contains(&Column::Bpm);
    let count = columns.len();
    let min_width: f32 = columns.iter().copied().map(minimum).sum();
    let width = ui.available_width().max(min_width);
    let extra = width - min_width;
    let widths: Vec<_> = columns
        .iter()
        .copied()
        .zip(proportions.iter())
        .map(|(col, frac)| minimum(col) + extra * frac)
        .collect();
    let height = ui.available_height();
    egui::ScrollArea::horizontal()
        .id_salt("table-width")
        .auto_shrink([false; 2])
        .show(ui, |ui| {
            ui.set_width(width);
            ui.spacing_mut().item_spacing.y = 0.0;
            let (header, _) = ui.allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
            ui.painter().rect_filled(header, 0.0, theme::active_tokens().menu_bar_bg);
            let body = Rect::from_min_size(
                header.left_bottom(),
                vec2(width, (height - HEADER_H).max(0.0)),
            );
            ui.painter().rect_filled(body, 0.0, theme::active_tokens().canvas_bg);

            for (i, (cell, &col)) in cells(header, &widths).zip(columns).enumerate() {
                let label = column_label(col);
                let active = sort.column == col;
                let button = ui.interact(
                    cell.shrink2(vec2(3.0, 0.0)),
                    ui.scope_id().with(("sort", i)),
                    Sense::click(),
                );
                button.widget_info(|| {
                    egui::WidgetInfo::selected(egui::Role::Button, true, active, label)
                });
                if button.hovered() {
                    ui.painter().rect_filled(cell, 0.0, theme::active_tokens().card_hover);
                }
                let mut label_rect = cell.shrink2(vec2(7.0, 0.0));
                if active {
                    label_rect.max.x -= 11.0;
                    let icon = if sort.descending {
                        icons::regular::CARET_DOWN
                    } else {
                        icons::regular::CARET_UP
                    };
                    let rect = Rect::from_center_size(
                        pos2(cell.right() - 11.0, cell.center().y),
                        vec2(12.0, 12.0),
                    );
                    icons::paint_regular(ui.painter(), rect, icon, 11.0, theme::TEXT);
                }
                draw_text(ui, label_rect, label, 11.0, theme::TEXT, Align::Min, false);
                if button.clicked() {
                    *sort = Sort {
                        column: col,
                        descending: active && !sort.descending,
                    };
                }
                button.on_hover_text(label);
            }
            let response = scroll_rows(
                ui,
                width,
                (height - HEADER_H).max(0.0),
                rows.len(),
                show_summary,
                |ui, i, rect| {
                    let row = &rows[i];
                    let selected = selected == Some(&row.key);
                    let response = row_widget(ui, rect, i, row, selected);
                    for (cell, &col) in cells(rect, &widths).zip(columns) {
                        paint_cell(ui, cell, row, col, show_summary, selected);
                    }
                    row_action(response, row, false)
                },
            );
            if rows.is_empty() {
                draw_text(
                    ui,
                    body.shrink2(vec2(12.0, 0.0)),
                    tr("No items"),
                    12.0,
                    theme::TEXT_MUTED,
                    Align::Center,
                    false,
                );
            }
            for (i, cell) in cells(header, &widths).take(count - 1).enumerate() {
                let x = cell.right();
                let handle =
                    Rect::from_center_size(pos2(x, header.center().y), vec2(6.0, header.height()));
                let response =
                    ui.interact(handle, ui.scope_id().with(("resize", i)), Sense::drag());
                let active = extra > 0.0 && (response.hovered() || response.dragged());
                if active {
                    ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeColumn);
                    let delta = (response.drag_delta().x / extra)
                        .clamp(-proportions[i], proportions[i + 1]);
                    proportions[i] += delta;
                    proportions[i + 1] -= delta;
                }
                ui.painter().vline(
                    x,
                    header.top()..=body.bottom(),
                    if active {
                        egui::Stroke::new(1.0, theme::TEXT_MUTED)
                    } else {
                        theme::BORDER_STROKE
                    },
                );
            }
            ui.painter()
                .hline(header.x_range(), header.bottom(), theme::BORDER_STROKE);
            response
        })
        .inner
}

pub(super) fn columns(
    ui: &mut Ui,
    panes: &[(Option<std::path::PathBuf>, Vec<Row>)],
    selected: Option<&Key>,
    scroll: bool,
    loops: bool,
) -> Option<RowAction> {
    let height = ui.available_height();
    let width = (ui.available_width() / panes.len().clamp(1, 3) as f32).max(158.0);
    let mut strip = egui::ScrollArea::horizontal()
        .id_salt("directory-strip")
        .auto_shrink([false; 2]);
    if scroll {
        strip = strip
            .horizontal_scroll_offset((panes.len() as f32 * width - ui.available_width()).max(0.0));
    }
    strip
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            let mut action = None;
            ui.horizontal(|ui| {
                for (i, (path, rows)) in panes.iter().enumerate() {
                    let Some(path) = path else { continue };
                    let next = panes.get(i + 1).and_then(|(path, _)| path.as_deref());
                    let frame = Rect::from_min_size(ui.next_widget_position(), vec2(width, height));
                    ui.painter().rect_filled(frame, 0.0, theme::active_tokens().canvas_bg);
                    let response = ui
                        .push_id(path, |ui| {
                            ui.allocate_ui_with_layout(
                                vec2(width, height),
                                Layout::top_down(Align::Min),
                                |ui| {
                                    ui.set_width(width);
                                    let (head, _) = ui
                                        .allocate_exact_size(vec2(width, HEADER_H), Sense::hover());
                                    ui.painter().rect_filled(head, 0.0, theme::active_tokens().menu_bar_bg);
                                    ui.painter().hline(
                                        head.x_range(),
                                        head.bottom(),
                                        theme::BORDER_STROKE,
                                    );
                                    let title = path
                                        .file_name()
                                        .unwrap_or(path.as_os_str())
                                        .to_string_lossy();
                                    draw_text(
                                        ui,
                                        head.shrink2(vec2(8.0, 0.0)),
                                        &title,
                                        11.0,
                                        theme::TEXT,
                                        Align::Min,
                                        false,
                                    );
                                    let height = (height - HEADER_H).max(0.0);
                                    if rows.is_empty() {
                                        empty(ui, tr("No items"));
                                        return None;
                                    }
                                    let pane = egui::ScrollArea::vertical()
                                        .id_salt("pane")
                                        .auto_shrink([false; 2])
                                        .max_height(height);
                                    let active = |row: &Row| {
                                        selected == Some(&row.key)
                                            || next.is_some_and(|p| row.key.path() == Some(p))
                                    };
                                    let pane = if scroll {
                                        if let Some(index) = rows.iter().position(active) {
                                            pane.vertical_scroll_offset(
                                                (index as f32 * row_height(loops) - height * 0.5)
                                                    .max(0.0),
                                            )
                                        } else {
                                            pane
                                        }
                                    } else {
                                        pane
                                    };
                                    virtual_rows(
                                        pane,
                                        ui,
                                        width,
                                        rows.len(),
                                        loops,
                                        |ui, index, rect| {
                                            let row = &rows[index];
                                            let response =
                                                row_widget(ui, rect, index, row, active(row));
                                            let name_rect = if row.kind == Kind::Folder {
                                                let arrow = Rect::from_center_size(
                                                    pos2(rect.right() - 12.0, rect.center().y),
                                                    vec2(12.0, 12.0),
                                                );
                                                icons::paint_regular(
                                                    ui.painter(),
                                                    arrow,
                                                    icons::regular::CARET_RIGHT,
                                                    11.0,
                                                    theme::TEXT_MUTED,
                                                );
                                                Rect::from_min_max(
                                                    rect.min,
                                                    pos2(arrow.left(), rect.bottom()),
                                                )
                                            } else {
                                                rect
                                            };
                                            paint_cell(
                                                ui,
                                                name_rect,
                                                row,
                                                Column::Name,
                                                loops,
                                                active(row),
                                            );
                                            row_action(response, row, true)
                                        },
                                    )
                                },
                            )
                            .inner
                        })
                        .inner;
                    if response.is_some() {
                        action = response;
                    }
                    ui.painter()
                        .vline(frame.right(), frame.y_range(), theme::BORDER_STROKE);
                }
            });
            action
        })
        .inner
}

fn row_height(loops: bool) -> f32 {
    if loops {
        37.0
    } else {
        ROW_H
    }
}

fn scroll_rows(
    ui: &mut Ui,
    width: f32,
    height: f32,
    count: usize,
    loops: bool,
    draw: impl FnMut(&mut Ui, usize, Rect) -> Option<RowAction>,
) -> Option<RowAction> {
    let scroll = egui::ScrollArea::vertical()
        .id_salt("rows")
        .max_height(height)
        .auto_shrink([false; 2]);
    virtual_rows(scroll, ui, width, count, loops, draw)
}

fn virtual_rows(
    scroll: egui::ScrollArea,
    ui: &mut Ui,
    width: f32,
    count: usize,
    loops: bool,
    mut draw: impl FnMut(&mut Ui, usize, Rect) -> Option<RowAction>,
) -> Option<RowAction> {
    scroll
        .show_rows(ui, row_height(loops), count, |ui, range| {
            let mut action = None;
            for i in range {
                let (rect, _) =
                    ui.allocate_exact_size(vec2(width, row_height(loops)), Sense::hover());
                action = draw(ui, i, rect).or(action);
            }
            action
        })
        .inner
}

fn row_widget(ui: &Ui, rect: Rect, i: usize, row: &Row, selected: bool) -> Response {
    let sense = if Media::can_drag(row) {
        Sense::click_and_drag()
    } else {
        Sense::click()
    };
    let response = ui.interact(rect, ui.scope_id().with(&row.key), sense);
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::Role::ListItem, true, selected, &row.name)
    });
    let fill = if selected {
        theme::accent().gamma_multiply(0.28)
    } else if response.hovered() {
        theme::active_tokens().card_hover
    } else if i % 2 == 0 {
        theme::active_tokens().canvas_bg
    } else {
        theme::active_tokens().chrome_bg
    };
    let g = ui.painter();
    g.rect_filled(rect, 0.0, fill);
    if selected {
        g.rect_filled(
            Rect::from_min_size(rect.min, vec2(2.0, rect.height())),
            0.0,
            theme::accent(),
        );
    }
    response
}

fn row_action(response: Response, row: &Row, enter_on_click: bool) -> Option<RowAction> {
    if response.drag_started_by(egui::PointerButton::Primary) {
        Some(RowAction::Drag(row.key.clone()))
    } else if response.double_clicked()
        || enter_on_click && row.kind == Kind::Folder && response.clicked()
    {
        Some(RowAction::Open(row.key.clone()))
    } else if response.clicked() {
        Some(RowAction::Select(row.key.clone()))
    } else {
        response.on_hover_ui(|ui| {
            let mut text = row
                .key
                .path()
                .map_or_else(|| row.name.clone(), |p| p.display().to_string());
            if let Some(tags) = &row.tags {
                let scale = match tags.key_type.as_str() {
                    "major" => tr("Major").into(),
                    "minor" => tr("Minor").into(),
                    "both" => format!("{} / {}", tr("Major"), tr("Minor")),
                    "neither" => String::new(),
                    label => label.to_owned(),
                };
                for part in [
                    tags.title.clone(),
                    tags.summary(),
                    scale,
                    tags.beats
                        .map_or_else(String::new, |beats| format!("{}: {beats}", tr("Beats"))),
                    tags.category_text(),
                    tags.time_signature.clone(),
                    tags.annotation.clone(),
                ] {
                    if !part.is_empty() {
                        text.push('\n');
                        text.push_str(&part);
                    }
                }
            }
            ui.label(text);
        });
        None
    }
}

fn format_size(bytes: u64) -> String {
    let (scale, unit) = if bytes >= 1024 * 1024 * 1024 {
        (1024 * 1024 * 1024, "GiB")
    } else if bytes >= 1024 * 1024 {
        (1024 * 1024, "MiB")
    } else if bytes >= 1024 {
        (1024, "KiB")
    } else {
        return format!("{bytes} B");
    };
    format!("{:.1} {unit}", bytes as f64 / f64::from(scale))
}

fn paint_cell(ui: &Ui, rect: Rect, row: &Row, col: Column, loops: bool, selected: bool) {
    let mut rect = rect.shrink2(vec2(7.0, 0.0));
    let color = if selected {
        theme::TEXT
    } else {
        theme::TEXT_MUTED
    };
    let text = match col {
        Column::Name => {
            let (glyph, tint) = match row.kind {
                Kind::Folder => (icons::regular::FOLDER_SIMPLE, theme::accent()),
                Kind::Audio => (icons::WAVEFORM, theme::ACCENT_CYAN),
                Kind::Midi => (icons::MUSIC_NOTES, theme::ACCENT_EMERALD),
                Kind::Project => (icons::regular::FILE, theme::TEXT),
                Kind::Vocal => (icons::MICROPHONE_STAGE, theme::ACCENT_VIOLET),
                Kind::Instrument => (icons::PIANO_KEYS, theme::ACCENT_AMBER),
                Kind::Loop => (icons::REPEAT, theme::ACCENT_CYAN),
                Kind::PackedSample => (icons::WAVEFORM, theme::ACCENT_CYAN),
                Kind::Other => (icons::regular::FILE, theme::TEXT_MUTED),
            };
            let glyph_rect = Rect::from_min_size(rect.left_top(), vec2(17.0, rect.height()));
            let tint = if row.missing {
                theme::ACCENT_AMBER
            } else {
                tint
            };
            icons::paint_regular(
                ui.painter(),
                glyph_rect,
                if row.missing {
                    icons::regular::WARNING_CIRCLE
                } else {
                    glyph
                },
                15.0,
                tint,
            );
            rect.min.x += 23.0;
            if loops {
                if let Some(tags) = row
                    .tags
                    .as_ref()
                    .map(crate::apple_loops::LoopTags::summary)
                    .filter(|s| !s.is_empty())
                {
                    let tag_rect = Rect::from_min_max(pos2(rect.left(), rect.center().y), rect.max);
                    draw_text(ui, tag_rect, &tags, 10.0, color, Align::Min, false);
                    rect.max.y = rect.center().y + 3.0;
                }
            }
            draw_text(ui, rect, &row.name, 12.0, theme::TEXT, Align::Min, false);
            return;
        }
        Column::Path => {
            draw_text(ui, rect, &row.location, 11.0, color, Align::Min, true);
            return;
        }
        Column::Date => row.modified.and_then(date_text),
        Column::Size => row.bytes.map(format_size),
        Column::Uses => row.uses.map(|n| n.to_string()),
        Column::Bpm => row
            .tags
            .as_ref()
            .and_then(|t| t.tempo)
            .map(crate::apple_loops::LoopTags::tempo_text),
        Column::Key => row
            .tags
            .as_ref()
            .map(crate::apple_loops::LoopTags::key_text),
        Column::Beats => row
            .tags
            .as_ref()
            .and_then(|t| t.beats)
            .map(|n| n.to_string()),
        Column::Tags => row
            .tags
            .as_ref()
            .map(crate::apple_loops::LoopTags::category_text),
        Column::Status => {
            let (text, color) = if row.missing {
                (tr("Missing"), theme::ACCENT_AMBER)
            } else if row.uses == Some(0) {
                (tr("Unused"), theme::TEXT_MUTED)
            } else {
                return;
            };
            draw_text(ui, rect, text, 11.0, color, Align::Min, false);
            return;
        }
    };
    if let Some(text) = text {
        if !text.is_empty() && matches!(col, Column::Bpm | Column::Key | Column::Beats) {
            let chip = rect.shrink2(vec2((rect.width() * 0.13).min(6.0), 4.0));
            ui.painter().rect_filled(chip, 4.0, theme::active_tokens().card_hover);
            draw_text(ui, chip, &text, 11.0, theme::TEXT, Align::Center, false);
            return;
        }
        let align = if matches!(
            col,
            Column::Size | Column::Uses | Column::Bpm | Column::Beats
        ) {
            Align::Max
        } else {
            Align::Min
        };
        draw_text(ui, rect, &text, 11.0, color, align, false);
    }
}

pub(super) fn draw_text(
    ui: &Ui,
    rect: Rect,
    text: &str,
    size: f32,
    color: Color32,
    align: Align,
    middle: bool,
) {
    if text.is_empty() || rect.width() <= 0.0 || !ui.is_rect_visible(rect) {
        return;
    }
    let font = FontId::proportional(size);
    let painter = ui.painter_at(rect);
    let max_width = rect.width();
    let text = if middle {
        middle_elide(text, max_width, |s| {
            painter
                .layout_no_wrap(s.to_owned(), font.clone(), color)
                .size()
                .x
        })
    } else {
        text.to_owned()
    };
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap.max_width = max_width;
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    let galley = painter.layout_job(job);
    let x = align
        .align_size_within_range(galley.size().x, rect.x_range())
        .min;
    painter.galley(
        pos2(x, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}

fn middle_elide(text: &str, max: f32, width: impl Fn(&str) -> f32) -> String {
    if width(text) <= max {
        return text.to_owned();
    }
    const ELLIPSIS: &str = "…";
    if width(ELLIPSIS) > max {
        return String::new();
    }
    let bounds: Vec<_> = text
        .char_indices()
        .map(|(i, _)| i)
        .chain([text.len()])
        .collect();
    let len = bounds.len() - 1;
    let candidate = |n: usize| {
        format!(
            "{}{ELLIPSIS}{}",
            &text[..bounds[n / 2]],
            &text[bounds[len - n.div_ceil(2)]..]
        )
    };
    let mut lo = 0;
    let mut hi = len;
    while lo + 1 < hi {
        let mid = usize::midpoint(lo, hi);
        if width(&candidate(mid)) <= max {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    candidate(lo)
}

pub(super) fn empty(ui: &mut Ui, message: &str) {
    let rect = ui.available_rect_before_wrap();
    let (_, _) = ui.allocate_exact_size(rect.size(), Sense::hover());
    ui.painter().rect_filled(rect, 0.0, theme::active_tokens().canvas_bg);
    let font = FontId::proportional(12.0);
    let job = egui::text::LayoutJob::simple(
        message.to_owned(),
        font,
        theme::TEXT_MUTED,
        (rect.width() - 24.0).max(0.0),
    );
    let galley = ui.painter().layout_job(job);
    let at = Align2::CENTER_CENTER
        .anchor_size(rect.center(), galley.size())
        .min;
    ui.painter_at(rect).galley(at, galley, theme::TEXT_MUTED);
}

#[cfg(test)]
mod tests {
    use super::middle_elide;

    #[test]
    fn middle_elision_keeps_both_ends_and_utf8_boundaries() {
        let width = |s: &str| s.chars().count() as f32;
        assert_eq!(middle_elide("/音楽/長い/録音", 6.0, width), "/音…/録音");
        assert_eq!(middle_elide("/home", 7.0, width), "/home");
    }
}
