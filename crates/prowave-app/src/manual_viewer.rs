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
    vec2, Align, Align2, Button, Color32, Context, FontId, Frame, Id, Key, Label, Layout, Margin,
    Modifiers, Rect, Response, RichText, Role, ScrollArea, Sense, Stroke, Ui, UiBuilder, Vec2,
    WidgetInfo, Window,
};
use pulldown_cmark::HeadingLevel;
use std::collections::HashSet;

pub(crate) use markdown::install_fonts;
pub(crate) const COMMAND: &str = "User Manual";
const ACCENT: Color32 = theme::MIDI_OUT_ARROW;
const WIDTH: f32 = 1120.0;
const HEIGHT: f32 = 720.0;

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
    Step(isize),
    About,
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
    expanded: HashSet<Page>,
    query: String,
    hits: Vec<Hit>,
    search_language: Option<Lang>,
    images: Images,
}

impl ManualViewer {
    pub(crate) fn open(&mut self) {
        self.open = true;
        self.raise = true;
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn handle_escape(&mut self, ctx: &Context) {
        if self.open
            && ctx
                .top_layer_id()
                .is_some_and(|layer| layer.id == window_id())
            && ctx.memory(|memory| memory.top_modal_layer().is_none())
            && !egui::Popup::is_any_open(ctx)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.open = false;
            ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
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
            .fill(theme::CHROME_BG)
            .stroke(theme::BORDER_STROKE)
            .corner_radius(9);
        let mut open = self.open;
        let response = Window::new(
            RichText::new(tr("Dōri User Manual"))
                .font(markdown::bold(14.0))
                .color(theme::TEXT),
        )
        .id(window_id())
        .open(&mut open)
        .frame(frame)
        .title_frame(
            frame
                .fill(theme::MENU_BAR_BG)
                .inner_margin(Margin::symmetric(10, 8)),
        )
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
        if !open {
            ctx.memory_mut(|memory| memory.surrender_focus(search_id()));
        } else if let Some(action) = response.and_then(|r| r.inner.flatten()) {
            match action {
                Action::Open(location) => self.open_location(location),
                Action::Step(step) => self.step_history(step),
                Action::About => *show_about = true,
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
        if location.heading.is_some() {
            self.expanded.insert(location.page);
        }
    }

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
        let sidebar_width = 248.0_f32.min(size.x * 0.34);
        let split = (rect.left() + sidebar_width).round();
        let sidebar = Rect::from_min_max(rect.min, egui::pos2(split, rect.bottom()));
        let canvas = Rect::from_min_max(egui::pos2(split + 1.0, rect.top()), rect.max);

        ui.painter().rect_filled(sidebar, 0, theme::CANVAS_BG);
        ui.painter().rect_filled(canvas, 0, theme::CHROME_BG);
        ui.painter()
            .vline(split, rect.y_range(), theme::BORDER_STROKE);

        let mut action = None;
        let mut nav = pane(ui, "contents", sidebar.shrink2(vec2(12.0, 12.0)));
        self.sidebar(&mut nav, manual, &mut action);
        let mut reading = pane(ui, "reading", canvas);
        self.reading(&mut reading, manual, &mut action);
        action
    }

    fn sidebar(&mut self, ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
        let title = tr("Dōri User Manual");
        ui.horizontal(|ui| {
            if let Some(mark) = self.images.texture(ui.ctx(), "mark") {
                ui.add(egui::Image::new(mark).fit_to_exact_size(vec2(32.0, 32.0)));
            }
            ui.add(Label::new(RichText::new(title).font(markdown::bold(14.0))).wrap());
        });
        ui.add_space(8.0);
        let language = i18n::current();
        let changed = ui
            .horizontal(|ui| {
                let width = (ui.available_width() - 30.0 - ui.spacing().item_spacing.x).max(32.0);
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .id(search_id())
                        .desired_width(width)
                        .font(FontId::proportional(13.0))
                        .margin(Margin::symmetric(7, 6))
                        .hint_text(RichText::new(tr("Search manual…")).color(theme::TEXT_MUTED)),
                );
                let clear = icon_button(
                    ui,
                    icons::regular::X,
                    tr("Clear manual search"),
                    !self.query.is_empty(),
                );
                if clear.clicked() {
                    self.query.clear();
                    field.request_focus();
                }
                field.changed() || clear.clicked()
            })
            .inner;
        if changed || self.search_language != Some(language) {
            self.search_language = Some(language);
            self.hits = manual.search(&self.query);
        }
        ui.add_space(8.0);

        egui::Panel::bottom("manual-shortcuts")
            .resizable(false)
            .frame(Frame::NONE)
            .show(ui, |ui| {
                markdown::rule(ui);
                for (label, href) in [
                    (tr("Keyboard Shortcuts"), KEYBOARD_SHORTCUTS),
                    (tr("Supported Formats"), SUPPORTED_FORMATS),
                ] {
                    if nav_button(ui, label, false, theme::TEXT_MUTED, 23.0).clicked() {
                        *action = markdown::target(manual, href).map(Action::Open);
                    }
                }
                if nav_button(ui, tr("About Dōri"), false, theme::TEXT_MUTED, 23.0).clicked() {
                    *action = Some(Action::About);
                }
            });
        let searching = !self.query.trim().is_empty();
        ui.label(
            RichText::new(if searching {
                tr("Search results")
            } else {
                tr("Contents")
            })
            .font(markdown::bold(11.5))
            .color(theme::TEXT_MUTED),
        );
        ui.add_space(3.0);
        let mut scroll = ScrollArea::vertical()
            .id_salt(if searching {
                "manual-search-hits"
            } else {
                "manual-tree"
            })
            .auto_shrink([false, false]);
        if changed && searching {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show(ui, |ui| {
            if searching {
                self.search_results(ui, action);
            } else {
                self.tree(ui, manual, action);
            }
        });
    }

    fn tree(&mut self, ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
        let active = self.history.current().location;
        ui.spacing_mut().item_spacing.y = 2.0;
        for doc in &manual.documents {
            let page = doc.page;
            let expanded = self.expanded.contains(&page);
            let row = ui
                .horizontal(|ui| {
                    let (caret, label) = if expanded {
                        (icons::regular::CARET_DOWN, tr("Collapse sections"))
                    } else {
                        (icons::regular::CARET_RIGHT, tr("Expand sections"))
                    };
                    ui.spacing_mut().item_spacing.x = 2.0;
                    let toggled = icon_button(ui, caret, label, true).clicked();
                    let clicked =
                        nav_button(ui, page.label(), active.page == page, theme::TEXT, 29.0)
                            .clicked();
                    (toggled, clicked)
                })
                .inner;
            if row.0 {
                if expanded {
                    self.expanded.remove(&page);
                } else {
                    self.expanded.insert(page);
                }
            }
            if row.1 {
                *action = Some(Action::Open(Location::top(page)));
            }
            if self.expanded.contains(&page) {
                ui.indent(page, |ui| {
                    for heading in doc.headings.iter().filter(|h| h.level == HeadingLevel::H2) {
                        let target = heading.location(page);
                        if nav_button(
                            ui,
                            &heading.title,
                            active == target,
                            theme::TEXT_MUTED,
                            22.0,
                        )
                        .clicked()
                        {
                            *action = Some(Action::Open(target));
                        }
                    }
                });
            }
        }
    }

    fn search_results(&self, ui: &mut Ui, action: &mut Option<Action>) {
        if self.hits.is_empty() {
            ui.label(RichText::new(tr("No results")).color(theme::TEXT_MUTED));
        }
        for hit in &self.hits {
            let response = tile(
                ui,
                &hit.title.text,
                false,
                theme::CHROME_BG,
                Margin::symmetric(8, 6),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 2.0;
                    ui.label(
                        RichText::new(hit.location.page.label())
                            .size(11.0)
                            .color(theme::TEXT_MUTED),
                    );
                    ui.add(Label::new(markdown::highlight(&hit.title, 13.0, true)).wrap());
                    if !hit.excerpt.text.is_empty() {
                        ui.add(Label::new(markdown::highlight(&hit.excerpt, 12.0, false)).wrap());
                    }
                },
            );
            if response.clicked() {
                *action = Some(Action::Open(hit.location));
            }
        }
    }

    fn reading(&mut self, ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
        let location = self.history.current().location;
        let home = location.page == Page::Home;
        Frame::new()
            .fill(theme::MENU_BAR_BG)
            .inner_margin(Margin::symmetric(16, 6))
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal(|ui| {
                    for (step, caret, label) in [
                        (-1, icons::regular::CARET_LEFT, tr("Back")),
                        (1, icons::regular::CARET_RIGHT, tr("Forward")),
                    ] {
                        if icon_button(ui, caret, label, self.history.index(step).is_some())
                            .clicked()
                        {
                            *action = Some(Action::Step(step));
                        }
                    }
                    ui.add_space(8.0);
                    for page in std::iter::once(Page::Home).chain((!home).then_some(location.page))
                    {
                        let label = if page == Page::Home {
                            tr("Dōri Manual")
                        } else {
                            ui.label(RichText::new(">").color(theme::TEXT_MUTED));
                            page.label()
                        };
                        if ui
                            .add(
                                Button::new(RichText::new(label).color(ACCENT))
                                    .frame(false)
                                    .wrap(),
                            )
                            .on_hover_cursor(egui::CursorIcon::PointingHand)
                            .clicked()
                        {
                            *action = Some(Action::Open(Location::top(page)));
                        }
                    }
                });
            });
        markdown::rule(ui);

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
            let pad = (ui.available_width() * 0.035).clamp(12.0, 28.0) as i8;
            Frame::new()
                .inner_margin(Margin {
                    left: pad,
                    right: pad,
                    top: 15,
                    bottom: 22,
                })
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    if home {
                        landing(ui, manual, action);
                        ui.add_space(32.0);
                        markdown::rule(ui);
                    }
                    markdown::Renderer {
                        manual,
                        page: location.page,
                        images: &mut self.images,
                        action,
                    }
                    .document(
                        ui,
                        usize::from(home),
                        location.heading.filter(|_| jump),
                    );
                });
        });
        self.history.save_offset(output.state.clamped_offset().y);
    }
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
    v.extreme_bg_color = theme::CHROME_BG;
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = theme::ALLOY_BLUE;
    v.selection.stroke = Stroke::new(1.0, ACCENT);
    for (widget, fill, text) in [
        (&mut v.widgets.noninteractive, theme::CHROME_BG, theme::TEXT),
        (&mut v.widgets.inactive, theme::CARD_BG, theme::TEXT),
        (&mut v.widgets.hovered, theme::CARD_HOVER, theme::TEXT),
        (&mut v.widgets.active, theme::TRACK_COBALT, theme::TEXT),
        (&mut v.widgets.open, theme::CARD_HOVER, theme::TEXT),
    ] {
        widget.bg_fill = fill;
        widget.weak_bg_fill = fill;
        widget.bg_stroke = theme::BORDER_STROKE;
        widget.fg_stroke = Stroke::new(1.0, text);
    }
}

fn tile(
    ui: &mut Ui,
    label: &str,
    active: bool,
    fill: Color32,
    margin: Margin,
    content: impl FnOnce(&mut Ui),
) -> Response {
    let width = ui.available_width();
    let mut frame = Frame::new().inner_margin(margin).corner_radius(6).begin(ui);
    frame
        .content_ui
        .set_width((width - margin.sum().x).max(1.0));
    content(&mut frame.content_ui);
    let allocated = frame.allocate_space(ui);
    let response = ui
        .interact(
            allocated.rect,
            allocated.id.with("manual-tile"),
            Sense::click(),
        )
        .on_hover_cursor(egui::CursorIcon::PointingHand);
    response.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
    let highlighted = response.hovered() || response.has_focus();
    frame.frame.fill = if active {
        theme::TRACK_COBALT
    } else if highlighted {
        theme::CARD_HOVER
    } else {
        fill
    };
    frame.paint(ui);
    if active || response.has_focus() || (highlighted && fill == theme::CARD_BG) {
        ui.painter().rect_stroke(
            allocated.rect,
            6,
            Stroke::new(1.0, ACCENT),
            egui::StrokeKind::Inside,
        );
    } else if fill == theme::CARD_BG {
        ui.painter().rect_stroke(
            allocated.rect,
            6,
            theme::BORDER_STROKE,
            egui::StrokeKind::Inside,
        );
    }
    response
}

fn nav_button(ui: &mut Ui, label: &str, active: bool, color: Color32, height: f32) -> Response {
    tile(
        ui,
        label,
        active,
        theme::CANVAS_BG,
        Margin::symmetric(7, 3),
        |ui| {
            ui.set_min_height(height - 6.0);
            ui.add(
                Label::new(RichText::new(label).size(13.0).color(if active {
                    ACCENT
                } else {
                    color
                }))
                .wrap(),
            );
        },
    )
}

fn icon_button(ui: &mut Ui, glyph: &str, label: &str, enabled: bool) -> Response {
    let response = ui.add_enabled(
        enabled,
        Button::new(RichText::new(glyph).size(13.0))
            .min_size(vec2(28.0, 25.0))
            .frame_when_inactive(false),
    );
    response.widget_info(|| WidgetInfo::labeled(Role::Button, enabled, label));
    response.on_hover_text(label)
}

const KEYBOARD_SHORTCUTS: &str = "shortcuts-and-formats.md#default-keyboard-shortcuts";
const SUPPORTED_FORMATS: &str = "shortcuts-and-formats.md#supported-formats";
const FIRST_SESSION: &str = "getting-started.md#create-or-open-a-project";
const WORKSPACE_TOUR: &str = "getting-started.md#tour-the-workspace";
const SMART_TEMPO: &str = "recording-and-arrangement.md#smart-tempo";
const COMMAND_FINDER: &str = "getting-started.md#command-finder";

fn landing(ui: &mut Ui, manual: &Manual, action: &mut Option<Action>) {
    ui.add(Label::new(RichText::new(tr("Dōri User Manual")).font(markdown::bold(32.0))).wrap());
    ui.horizontal(|ui| {
        let (_, rect) = ui.allocate_space(vec2(8.0, 8.0));
        ui.painter()
            .circle_filled(rect.center(), 3.0, theme::ACCENT_EMERALD);
        ui.add(
            Label::new(
                RichText::new(tr("Available offline"))
                    .size(12.5)
                    .color(theme::TEXT_MUTED),
            )
            .wrap(),
        );
    });
    ui.add(Label::new(RichText::new(tr(
        "Learn to record, arrange, and mix in Dōri. Start with your first session or choose a guide below.",
    )).size(14.0)).wrap());
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Getting Started")).font(markdown::bold(18.0)));
    let links = [
        (tr("First Session"), FIRST_SESSION, icons::NOTE_BLANK),
        (tr("Workspace Tour"), WORKSPACE_TOUR, icons::APP_WINDOW),
        (tr("Smart Tempo"), SMART_TEMPO, icons::METRONOME),
        (
            tr("Command Finder"),
            COMMAND_FINDER,
            icons::MAGNIFYING_GLASS,
        ),
    ];
    for row in links.chunks_exact(2) {
        ui.columns(2, |cols| {
            for (ui, &(label, href, icon)) in cols.iter_mut().zip(row) {
                if tile(
                    ui,
                    label,
                    false,
                    theme::CARD_BG,
                    Margin::symmetric(11, 8),
                    |ui| {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(icon).size(16.0).color(ACCENT));
                            ui.add(
                                Label::new(
                                    RichText::new(label)
                                        .font(markdown::bold(13.0))
                                        .color(theme::TEXT),
                                )
                                .wrap(),
                            );
                        });
                    },
                )
                .clicked()
                {
                    *action = markdown::target(manual, href).map(Action::Open);
                }
            }
        });
    }
    landing_cards(ui, action);
}

fn landing_cards(ui: &mut Ui, action: &mut Option<Action>) {
    ui.add_space(6.0);
    ui.label(RichText::new(tr("Sections")).font(markdown::bold(18.0)));
    let cards = [
        (
            Page::Recording,
            tr("Record takes, edit regions, and build an arrangement."),
        ),
        (
            Page::Midi,
            tr("Write MIDI notes, program drums, and load instruments."),
        ),
        (
            Page::Aria,
            tr("Write lyrics and shape pitch, vibrato, and timing."),
        ),
        (
            Page::Mixing,
            tr("Balance tracks, route signals, and shape your mix."),
        ),
        (
            Page::Plugins,
            tr("Scan, load, and use third-party instruments and effects."),
        ),
        (
            Page::Files,
            tr("Find sounds, manage projects, and export mixes or stems."),
        ),
    ];
    for row in cards.chunks_exact(2) {
        ui.columns(2, |cols| {
            for (ui, &(page, description)) in cols.iter_mut().zip(row) {
                let label = page.label();
                if tile(
                    ui,
                    label,
                    false,
                    theme::CARD_BG,
                    Margin::symmetric(10, 9),
                    |ui| {
                        let thumb = (ui.available_width() * 0.29).clamp(52.0, 106.0);
                        ui.spacing_mut().item_spacing.x = 11.0;
                        ui.horizontal(|ui| {
                            let (_, rect) = ui.allocate_space(vec2(thumb, 58.0));
                            artwork::thumbnail(ui.painter(), rect, page);
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 4.0;
                                ui.add(
                                    Label::new(
                                        RichText::new(label)
                                            .font(markdown::bold(14.0))
                                            .color(ACCENT),
                                    )
                                    .wrap(),
                                );
                                ui.add(
                                    Label::new(
                                        RichText::new(description)
                                            .size(13.0)
                                            .color(theme::TEXT_MUTED),
                                    )
                                    .wrap(),
                                );
                            });
                        });
                    },
                )
                .clicked()
                {
                    *action = Some(Action::Open(Location::top(page)));
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{key_commands, menus, model::Project, ui_test::Harness, UiState};
    use document::{Link, Node};
    use pulldown_cmark::Tag;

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
            "file-browser-and-export.md#use-apple-loops-with-smart-tempo",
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
