//! The native, bundled user manual and its in-session navigation state.

mod artwork;
mod document;
mod markdown;

use crate::{
    i18n::{self, tr, Lang},
    icons, theme,
};
use artwork::Images;
use document::{Hit, Location, Manual, Page};
use egui::{
    pos2, vec2, Align, Align2, Button, Color32, Context, FontId, Frame, Id, Key, Label, Layout,
    Margin, Modifiers, Rect, Response, RichText, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder,
    Vec2, WidgetInfo, Window,
};
use pulldown_cmark::HeadingLevel;

pub(crate) use markdown::install_fonts;
pub(crate) const COMMAND: &str = "User Manual";
const ACCENT: Color32 = theme::MIDI_OUT_ARROW;
const WIDTH: f32 = 1120.0;
const HEIGHT: f32 = 720.0;
const NAVBAR_HEIGHT: f32 = 50.0;
const SIDEBAR_WIDTH: f32 = 260.0;
const CONTENT_MAX_WIDTH: f32 = 760.0;

fn window_id() -> Id {
    Id::unique("douri-user-manual")
}

fn search_id() -> Id {
    window_id().with("search")
}

#[derive(Clone, Copy, Default)]
struct Visit {
    location: Location,
    offset: Option<f32>,
}

struct History {
    visits: Vec<Visit>,
    cursor: usize,
}

impl Default for History {
    fn default() -> Self {
        Self {
            visits: vec![Visit::default()],
            cursor: 0,
        }
    }
}

impl History {
    fn current(&self) -> Visit {
        self.visits[self.cursor]
    }

    fn open(&mut self, location: Location) {
        if self.current().location != location {
            self.visits.truncate(self.cursor + 1);
            self.visits.push(Visit {
                location,
                offset: None,
            });
            self.cursor += 1;
        }
    }

    fn index(&self, step: isize) -> Option<usize> {
        self.cursor
            .checked_add_signed(step)
            .filter(|&i| i < self.visits.len())
    }

    fn step(&mut self, step: isize) -> Option<Visit> {
        self.cursor = self.index(step)?;
        Some(self.current())
    }

    fn save_offset(&mut self, offset: f32) {
        self.visits[self.cursor].offset = Some(offset);
    }
}

enum Action {
    Open(Location),
    About,
    Close,
}

enum Scroll {
    Jump { reset: bool },
    Restore(f32),
}

#[derive(Default)]
pub(crate) struct ManualViewer {
    open: bool,
    raise: bool,
    history: History,
    scroll: Option<Scroll>,
    query: String,
    hits: Vec<Hit>,
    search_language: Option<Lang>,
    search_open: bool,
    images: Images,
}

impl ManualViewer {
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.raise = true;
    }

    pub(crate) fn set_preview_state(
        &mut self,
        open: Option<bool>,
        page: Option<&str>,
        query: Option<&str>,
    ) {
        if let Some(open) = open {
            self.open = open;
            if open {
                self.raise = true;
            }
        }
        if let Some(href) = page {
            if let Some(loc) = markdown::target(Manual::embedded(), href) {
                self.open_location(loc);
            }
        }
        if let Some(q) = query {
            self.query = q.to_owned();
            self.hits = Manual::embedded().search(&self.query);
            self.search_open = !q.trim().is_empty();
        }
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn handle_escape(&mut self, ctx: &Context) {
        if !self.open {
            return;
        }
        let top = ctx
            .top_layer_id()
            .is_some_and(|layer| layer.id == window_id());
        if top
            && ctx.memory(|memory| memory.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            if self.search_open {
                self.search_open = false;
                ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
            } else {
                self.open = false;
                ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
            }
        }
    }

    pub(crate) fn show(&mut self, ctx: &Context, show_about: &mut bool) {
        if !self.open {
            return;
        }
        let manual = Manual::embedded();
        let bounds = ctx.content_rect().shrink(8.0);
        let size = bounds.size();
        let frame = Frame::new()
            .fill(theme::active_tokens().chrome_bg)
            .stroke(theme::BORDER_STROKE)
            .corner_radius(9);
        let mut open = self.open;
        let response = Window::new("Dōri User Manual")
            .id(window_id())
            .open(&mut open)
            .title_bar(false)
            .frame(frame)
            .collapsible(false)
            .resizable(true)
            .pivot(Align2::CENTER_CENTER)
            .default_pos(bounds.center())
            .default_size(vec2(WIDTH, HEIGHT).min(size - vec2(2.0, 42.0)))
            .min_size(vec2(660.0, 360.0).min(size * 0.75))
            .constrain_to(bounds)
            .show(ctx, |ui| self.layout(ui, manual));
        if std::mem::take(&mut self.raise) {
            ctx.move_to_top(egui::LayerId::new(egui::Order::Middle, window_id()));
        }
        self.open = open;
        if !self.open {
            self.search_open = false;
            ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
        } else if let Some(action) = response.and_then(|r| r.inner.flatten()) {
            match action {
                Action::Open(location) => {
                    self.open_location(location);
                    self.search_open = false;
                }
                Action::About => *show_about = true,
                Action::Close => {
                    self.open = false;
                    self.search_open = false;
                    ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
                }
            }
            ctx.request_repaint();
        }
    }

    fn open_location(&mut self, location: Location) {
        let previous = self.history.current().location.page;
        self.history.open(location);
        self.scroll = Some(Scroll::Jump {
            reset: previous != location.page,
        });
    }

    #[cfg(test)]
    fn step_history(&mut self, step: isize) {
        let previous = self.history.current().location.page;
        if let Some(visit) = self.history.step(step) {
            self.scroll = Some(visit.offset.map_or(
                Scroll::Jump {
                    reset: previous != visit.location.page,
                },
                Scroll::Restore,
            ));
        }
    }

    fn layout(&mut self, ui: &mut Ui, manual: &Manual) -> Option<Action> {
        apply_style(ui);
        let size = ui.available_size();
        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());

        let navbar_rect = Rect::from_min_max(
            rect.min,
            pos2(
                rect.right(),
                (rect.top() + NAVBAR_HEIGHT).min(rect.bottom()),
            ),
        );
        let body_top = (navbar_rect.bottom() + 1.0).min(rect.bottom());
        let sidebar_width = SIDEBAR_WIDTH.min(size.x * 0.34);
        let split = (rect.left() + sidebar_width).round();
        let sidebar_rect =
            Rect::from_min_max(pos2(rect.left(), body_top), pos2(split, rect.bottom()));
        let canvas_rect = Rect::from_min_max(pos2(split + 1.0, body_top), rect.max);

        ui.painter().rect_filled(navbar_rect, 0, theme::active_tokens().menu_bar_bg);
        ui.painter()
            .hline(rect.x_range(), navbar_rect.bottom(), theme::BORDER_STROKE);
        ui.painter().rect_filled(sidebar_rect, 0, theme::active_tokens().canvas_bg);
        ui.painter().rect_filled(canvas_rect, 0, theme::active_tokens().chrome_bg);
        ui.painter()
            .vline(split, body_top..=rect.bottom(), theme::BORDER_STROKE);

        let mut action = None;
        let mut nav = pane(ui, "navbar", navbar_rect.shrink2(vec2(16.0, 6.0)));
        self.navbar(&mut nav, manual, &mut action);

        let mut toc = pane(ui, "contents", sidebar_rect);
        self.sidebar(&mut toc, manual, &mut action);

        let mut reading = pane(ui, "reading", canvas_rect);
        self.reading(&mut reading, manual, &mut action);

        action
    }

    fn navbar(&mut self, ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
        if !ui.ctx().egui_wants_keyboard_input()
            && ui.input_mut(|i| {
                i.consume_key(Modifiers::NONE, Key::Slash)
                    || i.consume_key(Modifiers::COMMAND, Key::K)
            })
        {
            ui.ctx().memory_mut(|m| m.request_focus(search_id()));
            self.search_open = true;
        }

        let mut pill_rect = Rect::NOTHING;
        let mut changed = false;
        let language = i18n::current();

        ui.horizontal_centered(|ui| {
            let brand = ui
                .horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    if let Some(mark) = self.images.texture(ui.ctx(), "mark") {
                        ui.add(egui::Image::new(mark).fit_to_exact_size(vec2(24.0, 24.0)));
                    }
                    ui.add(
                        Button::new(
                            RichText::new(tr("Dōri User Manual"))
                                .font(markdown::bold(16.0))
                                .color(theme::TEXT),
                        )
                        .frame(false),
                    )
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                })
                .inner;
            if brand.clicked() {
                *action = Some(Action::Open(Location::top(Page::Home)));
            }

            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 12.0;

                if icon_button(ui, icons::regular::X, tr("Close"), true).clicked() {
                    *action = Some(Action::Close);
                }

                if top_link(ui, tr("About"), false).clicked() {
                    *action = Some(Action::About);
                }
                let active_location = self.history.current().location;
                for (label, href) in [
                    (tr("Formats"), SUPPORTED_FORMATS),
                    (tr("Shortcuts"), KEYBOARD_SHORTCUTS),
                ] {
                    let target = markdown::target(manual, href);
                    let active = target.is_some_and(|loc| loc == active_location);
                    if top_link(ui, label, active).clicked() {
                        *action = target.map(Action::Open);
                    }
                }

                let pill_frame = Frame::new()
                    .fill(theme::active_tokens().canvas_bg)
                    .stroke(theme::BORDER_STROKE)
                    .corner_radius(15)
                    .inner_margin(Margin::symmetric(10, 4))
                    .show(ui, |ui| {
                        ui.set_width(220.0);
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            ui.label(
                                RichText::new(icons::regular::MAGNIFYING_GLASS)
                                    .size(13.0)
                                    .color(theme::TEXT_MUTED),
                            );
                            let has_clear = !self.query.is_empty();
                            let input_w = if has_clear { 168.0 } else { 190.0 };
                            let field = ui.add(
                                egui::TextEdit::singleline(&mut self.query)
                                    .id(search_id())
                                    .desired_width(input_w)
                                    .frame(Frame::NONE)
                                    .font(FontId::proportional(13.0))
                                    .hint_text(
                                        RichText::new(tr("Search…")).color(theme::TEXT_MUTED),
                                    ),
                            );
                            if field.gained_focus() {
                                self.search_open = true;
                            }
                            if has_clear {
                                let clear = ui
                                    .add(
                                        Button::new(
                                            RichText::new(icons::regular::X)
                                                .size(12.0)
                                                .color(theme::TEXT_MUTED),
                                        )
                                        .frame(false),
                                    )
                                    .on_hover_text(tr("Clear manual search"))
                                    .on_hover_cursor(egui::CursorIcon::PointingHand);
                                if clear.clicked() {
                                    self.query.clear();
                                    field.request_focus();
                                    changed = true;
                                }
                            }
                            if field.changed() {
                                changed = true;
                                self.search_open = true;
                            }
                        });
                    });
                pill_rect = pill_frame.response.rect;
            });
        });

        if changed || self.search_language != Some(language) {
            self.search_language = Some(language);
            self.hits = manual.search(&self.query);
        }

        if self.search_open && !self.query.trim().is_empty() && pill_rect.is_positive() {
            let dropdown_w = 380.0;
            let pos = pos2(
                (pill_rect.right() - dropdown_w).max(8.0),
                pill_rect.bottom() + 6.0,
            );
            let area_resp = egui::Area::new(window_id().with("search-dropdown"))
                .order(egui::Order::Foreground)
                .fixed_pos(pos)
                .show(ui.ctx(), |ui| {
                    Frame::new()
                        .fill(theme::active_tokens().well_bg)
                        .stroke(theme::BORDER_STROKE)
                        .corner_radius(8)
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            ui.set_width(dropdown_w);
                            ScrollArea::vertical()
                                .id_salt("manual-search-dropdown")
                                .max_height(420.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    self.search_results(ui, action);
                                });
                        });
                });
            if ui.input(|i| i.pointer.any_click()) {
                if let Some(click_pos) = ui.input(|i| i.pointer.interact_pos()) {
                    if !pill_rect.contains(click_pos)
                        && !area_resp.response.rect.contains(click_pos)
                    {
                        self.search_open = false;
                    }
                }
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
        let active = self.history.current().location;
        ScrollArea::vertical()
            .id_salt("manual-tree")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                Frame::new()
                    .inner_margin(Margin {
                        left: 0,
                        right: 12,
                        top: 12,
                        bottom: 16,
                    })
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 2.0;
                        for (group_idx, &pages) in Page::GROUPS.iter().enumerate() {
                            if group_idx > 0 {
                                ui.add_space(14.0);
                            }
                            ui.horizontal(|ui| {
                                ui.add_space(16.0);
                                ui.label(
                                    RichText::new(Page::group_label(group_idx))
                                        .font(markdown::bold(13.0))
                                        .color(theme::TEXT),
                                );
                            });
                            ui.add_space(4.0);
                            for &page in pages {
                                let is_active_page = active.page == page;
                                if sidebar_page_row(ui, page.label(), is_active_page).clicked() {
                                    *action = Some(Action::Open(Location::top(page)));
                                }
                                if is_active_page {
                                    let doc = manual.document(page);
                                    for heading in
                                        doc.headings.iter().filter(|h| h.level == HeadingLevel::H2)
                                    {
                                        let target = heading.location(page);
                                        let is_active_heading = active == target;
                                        if sidebar_heading_row(
                                            ui,
                                            &heading.title,
                                            is_active_heading,
                                        )
                                        .clicked()
                                        {
                                            *action = Some(Action::Open(target));
                                        }
                                    }
                                }
                            }
                        }
                    });
            });
    }

    fn search_results(&self, ui: &mut Ui, action: &mut Option<Action>) {
        ui.spacing_mut().item_spacing.y = 4.0;
        if self.hits.is_empty() {
            ui.label(RichText::new(tr("No results")).color(theme::TEXT_MUTED));
            return;
        }
        for hit in &self.hits {
            let width = ui.available_width();
            let mut frame = Frame::new()
                .inner_margin(Margin::symmetric(10, 8))
                .corner_radius(6)
                .begin(ui);
            frame.content_ui.set_width((width - 20.0).max(1.0));
            frame.content_ui.spacing_mut().item_spacing.y = 2.0;
            frame.content_ui.label(
                RichText::new(hit.location.page.label())
                    .size(11.0)
                    .color(theme::TEXT_MUTED),
            );
            frame
                .content_ui
                .add(Label::new(markdown::highlight(&hit.title, 13.0, true)).wrap());
            if !hit.excerpt.text.is_empty() {
                frame
                    .content_ui
                    .add(Label::new(markdown::highlight(&hit.excerpt, 12.0, false)).wrap());
            }
            let allocated = frame.allocate_space(ui);
            let response = ui
                .interact(
                    allocated.rect,
                    allocated.id.with("manual-search-hit"),
                    Sense::click(),
                )
                .on_hover_cursor(egui::CursorIcon::PointingHand);
            frame.frame.fill = if response.hovered() || response.has_focus() {
                theme::active_tokens().card_hover
            } else {
                theme::active_tokens().chrome_bg
            };
            frame.paint(ui);
            if response.clicked() {
                *action = Some(Action::Open(hit.location));
            }
        }
    }

    fn reading(&mut self, ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
        let location = self.history.current().location;
        let scroll = self.scroll.take();
        let mut area = ScrollArea::vertical()
            .id_salt(("manual-page", location.page))
            .auto_shrink([false, false]);
        match scroll {
            Some(Scroll::Restore(offset)) => area = area.vertical_scroll_offset(offset),
            Some(Scroll::Jump { reset: true }) => area = area.vertical_scroll_offset(0.0),
            _ => {}
        }
        let jump = matches!(scroll, Some(Scroll::Jump { .. }));
        let output = area.show(ui, |ui| {
            if jump && location.heading.is_none() {
                let top = Rect::from_min_size(ui.available_rect_before_wrap().min, Vec2::ZERO);
                ui.scroll_to_rect(top, Some(Align::Min));
            }
            let outer_w = ui.available_width();
            let h_pad = ((outer_w - CONTENT_MAX_WIDTH) * 0.5).max(36.0);
            let content_w = (outer_w - 2.0 * h_pad).max(120.0);
            Frame::new()
                .inner_margin(Margin {
                    left: h_pad as i8,
                    right: h_pad as i8,
                    top: 32,
                    bottom: 36,
                })
                .show(ui, |ui| {
                    ui.set_width(content_w);
                    ui.spacing_mut().item_spacing.y = 12.0;
                    markdown::Renderer {
                        manual,
                        page: location.page,
                        images: &mut self.images,
                        action,
                        list_depth: 0,
                    }
                    .document(ui, 0, location.heading.filter(|_| jump));

                    prev_next_footer(ui, location.page, action);
                });
        });
        self.history.save_offset(output.state.clamped_offset().y);
    }
}

fn prev_next_footer(ui: &mut Ui, page: Page, action: &mut Option<Action>) {
    let prev = page.prev();
    let next = page.next();
    if prev.is_none() && next.is_none() {
        return;
    }
    ui.add_space(20.0);
    markdown::rule(ui);
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        if let Some(prev_page) = prev {
            let label = format!("<- {}", prev_page.label());
            if ui
                .add(Button::new(RichText::new(label).size(13.5).color(ACCENT)).frame(false))
                .on_hover_cursor(egui::CursorIcon::PointingHand)
                .clicked()
            {
                *action = Some(Action::Open(Location::top(prev_page)));
            }
        }
        if let Some(next_page) = next {
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let label = format!("{} ->", next_page.label());
                if ui
                    .add(Button::new(RichText::new(label).size(13.5).color(ACCENT)).frame(false))
                    .on_hover_cursor(egui::CursorIcon::PointingHand)
                    .clicked()
                {
                    *action = Some(Action::Open(Location::top(next_page)));
                }
            });
        }
    });
}

fn top_link(ui: &mut Ui, label: &str, active: bool) -> Response {
    let color = if active { ACCENT } else { theme::TEXT_MUTED };
    let resp = ui
        .add(Button::new(RichText::new(label).size(13.0).color(color)).frame(false))
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    if resp.hovered() && !active {
        ui.painter().hline(
            resp.rect.x_range(),
            resp.rect.bottom() - 2.0,
            Stroke::new(1.0, theme::TEXT),
        );
    }
    resp
}

fn sidebar_page_row(ui: &mut Ui, label: &str, active: bool) -> Response {
    let width = ui.available_width();
    let mut frame = Frame::new()
        .inner_margin(Margin {
            left: 16,
            right: 8,
            top: 5,
            bottom: 5,
        })
        .begin(ui);
    frame.content_ui.set_width((width - 24.0).max(1.0));
    frame.content_ui.add(
        Label::new(RichText::new(label).size(13.5).color(if active {
            ACCENT
        } else {
            theme::TEXT
        }))
        .wrap(),
    );
    let allocated = frame.allocate_space(ui);
    let response = ui
        .interact(
            allocated.rect,
            allocated.id.with("manual-toc-page"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    frame.paint(ui);
    if active {
        ui.painter().vline(
            allocated.rect.left() + 1.5,
            allocated.rect.y_range().shrink(2.0),
            Stroke::new(3.0, ACCENT),
        );
    } else if response.hovered() {
        ui.painter().vline(
            allocated.rect.left() + 1.5,
            allocated.rect.y_range().shrink(4.0),
            Stroke::new(2.0, theme::TEXT_MUTED),
        );
    }
    response
}

fn sidebar_heading_row(ui: &mut Ui, title: &str, active: bool) -> Response {
    let width = ui.available_width();
    let mut frame = Frame::new()
        .inner_margin(Margin {
            left: 32,
            right: 8,
            top: 3,
            bottom: 3,
        })
        .begin(ui);
    frame.content_ui.set_width((width - 40.0).max(1.0));
    frame.content_ui.add(
        Label::new(RichText::new(title).size(12.5).color(if active {
            ACCENT
        } else {
            theme::TEXT_MUTED
        }))
        .wrap(),
    );
    let allocated = frame.allocate_space(ui);
    let response = ui
        .interact(
            allocated.rect,
            allocated.id.with("manual-toc-h2"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, title));
    frame.paint(ui);
    response
}

fn pane(ui: &mut Ui, id: &str, rect: Rect) -> Ui {
    let mut pane = ui.new_child(
        UiBuilder::new()
            .id_salt(id)
            .max_rect(rect)
            .layout(Layout::top_down(Align::Min)),
    );
    pane.set_clip_rect(ui.clip_rect().intersect(rect));
    pane
}

fn apply_style(ui: &mut Ui) {
    let style = ui.style_mut();
    style.interaction.selectable_labels = false;
    style.spacing.item_spacing = vec2(6.0, 5.0);
    let v = &mut style.visuals;
    v.override_text_color = None;
    v.extreme_bg_color = theme::active_tokens().chrome_bg;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = theme::ALLOY_BLUE;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    for (widget, fill, text) in [
        (&mut v.widgets.noninteractive, theme::active_tokens().chrome_bg, theme::TEXT),
        (&mut v.widgets.inactive, theme::active_tokens().well_bg, theme::TEXT),
        (&mut v.widgets.hovered, theme::active_tokens().card_hover, theme::TEXT),
        (&mut v.widgets.active, theme::TRACK_COBALT, theme::TEXT),
        (&mut v.widgets.open, theme::active_tokens().card_hover, theme::TEXT),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = theme::BORDER_STROKE;
        widget.fg_stroke = Stroke::new(1.0, text);
    }
}

fn icon_button(ui: &mut Ui, glyph: &str, label: &str, enabled: bool) -> Response {
    let response = ui
        .add_enabled(
            enabled,
            Button::new(RichText::new(glyph).size(13.0))
                .min_size(vec2(28.0, 25.0))
                .frame_when_inactive(false),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    response.on_hover_text(label)
}

const KEYBOARD_SHORTCUTS: &str = "shortcuts-and-formats.md#default-keyboard-shortcuts";
const SUPPORTED_FORMATS: &str = "shortcuts-and-formats.md#supported-formats";

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{key_commands, menus, model::Project, ui_test::Harness, UiState};
    use document::{Link, Node};
    use pulldown_cmark::Tag;
    use std::collections::HashSet;

    const FIRST_SESSION: &str = "getting-started.md#create-or-open-a-project";
    const WORKSPACE_TOUR: &str = "getting-started.md#tour-the-workspace";
    const SMART_TEMPO: &str = "recording-and-arrangement.md#smart-tempo";
    const COMMAND_FINDER: &str = "getting-started.md#command-finder";

    fn location(href: &str) -> Location {
        match Manual::embedded().link(Page::Home, href) {
            Link::Internal(location) => location,
            _ => panic!("bad manual target: {href}"),
        }
    }

    fn manual_harness() -> Harness {
        let harness = Harness::new(1600.0, 980.0);
        let mut fonts = egui::FontDefinitions::default();
        icons::install_fonts(&mut fonts);
        install_fonts(&mut fonts);
        harness.ctx.set_fonts(fonts);
        harness
    }

    #[test]
    fn manual_shortcut_opens_a_centered_window_and_escape_dismisses_it() {
        let mut harness = manual_harness();
        let mut state = UiState::new();
        let mut project = Project::empty();
        let mut frame = |ui: &mut Ui| {
            let ctx = ui.ctx();
            if key_commands::manual_requested(ctx) {
                menus::apply(COMMAND, &mut project, &mut state);
            }
            state.manual_viewer.handle_escape(ctx);
            state.manual_viewer.show(ctx, &mut state.show_about);
        };

        harness.key(Key::F1, &mut frame);
        harness.settle(&mut frame);
        let rect = harness.ctx.memory(|m| m.area_rect(window_id())).unwrap();
        assert!(
            (rect.center() - egui::pos2(800.0, 490.0)).length() <= 2.0,
            "{rect:?}"
        );
        assert!(rect.width() >= 1100.0 && rect.height() >= 690.0, "{rect:?}");
        let search = harness.ctx.read_response(search_id()).unwrap();
        assert!(rect.contains_rect(search.interact_rect));

        harness.key(Key::Escape, frame);
        assert!(!state.manual_viewer.is_open());
    }

    #[test]
    fn manual_history_restores_scroll_across_guides_of_different_lengths() {
        let mut harness = manual_harness();
        let mut viewer = ManualViewer::default();
        viewer.open();
        let settle = |harness: &mut Harness, viewer: &mut ManualViewer| {
            let mut about = false;
            let mut draw = |ui: &mut Ui| viewer.show(ui.ctx(), &mut about);
            harness.settle(&mut draw);
            harness.time_passes(1.0);
            harness.settle(draw);
            viewer.history.current().offset.unwrap()
        };

        viewer.open_location(location(SUPPORTED_FORMATS));
        let formats_offset = settle(&mut harness, &mut viewer);
        viewer.open_location(location(FIRST_SESSION));
        let projects_offset = settle(&mut harness, &mut viewer);
        assert!(projects_offset > 0.0 && formats_offset > projects_offset);

        viewer.step_history(-1);
        assert_eq!(settle(&mut harness, &mut viewer), formats_offset);
        viewer.step_history(1);
        assert_eq!(settle(&mut harness, &mut viewer), projects_offset);

        viewer.open_location(Location::top(Page::Home));
        assert_eq!(settle(&mut harness, &mut viewer), 0.0);
    }

    #[test]
    fn bundled_guides_have_valid_internal_links_and_images() {
        fn inspect(manual: &Manual, page: Page, nodes: &[Node], images: &mut HashSet<String>) {
            for node in nodes {
                if let Node::Element(tag, children) = node {
                    match tag {
                        Tag::Link { dest_url, .. } => assert!(
                            !matches!(manual.link(page, dest_url), Link::Unavailable),
                            "{page:?}: {dest_url}"
                        ),
                        Tag::Image { dest_url, .. } => {
                            if images.insert(dest_url.to_string()) {
                                let image = Images::bytes(dest_url).expect("image must be bundled");
                                assert!(image::load_from_memory(image).is_ok(), "{dest_url}");
                            }
                        }
                        _ => {}
                    }
                    inspect(manual, page, children, images);
                }
            }
        }
        let manual = Manual::embedded();
        assert_eq!(manual.documents.len(), 9);
        let mut images = HashSet::new();
        for doc in &manual.documents {
            assert_eq!(manual.document(doc.page).file, doc.file);
            assert!(doc.headings.len() > 1, "{}", doc.file);
            assert!(
                matches!(
                    doc.blocks.first(),
                    Some(Node::Element(
                        Tag::Heading {
                            level: HeadingLevel::H1,
                            ..
                        },
                        _
                    ))
                ),
                "{}",
                doc.file
            );
            inspect(manual, doc.page, &doc.blocks, &mut images);
        }
        assert!(!images.is_empty());
        for jump in [
            KEYBOARD_SHORTCUTS,
            SUPPORTED_FORMATS,
            FIRST_SESSION,
            WORKSPACE_TOUR,
            SMART_TEMPO,
            COMMAND_FINDER,
            "recording-and-arrangement.md#comp-takes-in-a-take-folder",
            "recording-and-arrangement.md#chord-track-and-session-players",
            "recording-and-arrangement.md#launch-live-loops-cells",
            "midi-and-instruments.md#built-in-synths-and-studio-instruments",
            "midi-and-instruments.md#inspect-midi-events-or-read-a-score",
            "mixing-and-effects.md#write-automation-during-playback",
            "mixing-and-effects.md#mastering-assistant",
            "file-browser-and-export.md#use-tagged-loops-with-smart-tempo",
            "file-browser-and-export.md#exchange-timelines",
            "file-browser-and-export.md#import-sample-packs",
            "file-browser-and-export.md#export-an-arrangement-or-score",
            "file-browser-and-export.md#osc",
            "file-browser-and-export.md#midi-controller-profiles",
        ] {
            assert!(location(jump).heading.is_some(), "{jump}");
        }
        assert!(matches!(
            manual.link(Page::Recording, "./recording-and-arrangement.md#smart-tempo"),
            Link::Internal(target) if target == location(SMART_TEMPO)
        ));
        assert!(matches!(
            manual.link(Page::Recording, "#smart-tempo"),
            Link::Internal(target) if target == location(SMART_TEMPO)
        ));
        assert!(matches!(
            manual.link(Page::Recording, "#absent"),
            Link::Unavailable
        ));
    }

    #[test]
    fn manual_search_matches_titles_prose_and_table_keys() {
        let manual = Manual::embedded();
        let title_hits = manual.search("  SMART  tempo ");
        assert_eq!(title_hits[0].location, location(SMART_TEMPO));
        let title = &title_hits[0].title;
        assert_eq!(&title.text[title.highlights[0].clone()], "Smart");
        let page_hits = manual.search("Creating vocals with Aria");
        assert_eq!(page_hits[0].location, Location::top(Page::Aria));
        let body_hits = manual.search("amber consonant velocity");
        assert!(body_hits.iter().any(|hit| hit.location
            == location("aria-vocals.md#shape-pitch-vibrato-and-timing")
            && hit
                .excerpt
                .highlights
                .iter()
                .any(|r| &hit.excerpt.text[r.clone()] == "Consonant")));
        let key_hits = manual.search("Ctrl+Shift+Z");
        assert_eq!(
            key_hits[0].location,
            location("shortcuts-and-formats.md#tracks-regions-and-notes")
        );
        assert!(manual.search("  ").is_empty());
        assert!(manual.search("unmatched xyz-keyword").is_empty());
    }

    #[test]
    fn history_restores_previous_scroll_positions_and_drops_old_forward_branch() {
        let mut history = History::default();
        let home = Location::top(Page::Home);
        let workspace = location(WORKSPACE_TOUR);
        let finder = location(COMMAND_FINDER);
        assert!(history.step(-1).is_none());
        history.save_offset(24.0);
        history.open(workspace);
        history.save_offset(148.0);
        history.open(finder);
        history.save_offset(390.0);

        let visit = history.step(-1).unwrap();
        assert_eq!((visit.location, visit.offset), (workspace, Some(148.0)));
        let visit = history.step(1).unwrap();
        assert_eq!((visit.location, visit.offset), (finder, Some(390.0)));
        assert!(history.step(1).is_none());
        history.open(finder);
        assert_eq!(history.step(-1).unwrap().location, workspace);
        history.open(location(SUPPORTED_FORMATS));
        assert!(history.step(1).is_none());
        assert_eq!(history.step(-1).unwrap().location, workspace);
        let visit = history.step(-1).unwrap();
        assert_eq!((visit.location, visit.offset), (home, Some(24.0)));
    }
}
