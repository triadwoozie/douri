use super::{
    artwork::Images,
    document::{Link, Location, Manual, Node, Page, Snippet},
    Action, ACCENT,
};
use crate::{i18n::tr, theme};
use egui::{
    pos2,
    text::{CharIndex, LayoutJob, TextFormat},
    vec2, Align, Color32, FontDefinitions, FontFamily, FontId, Frame, Image, Layout, Margin, Rect,
    Response, RichText, Role, Sense, Stroke, StrokeKind, Ui, WidgetInfo,
};
use pulldown_cmark::{HeadingLevel, Tag};
use std::ops::Range;

const BOLD: &str = "manual-bold";

pub(crate) fn install_fonts(fonts: &mut FontDefinitions) {
    let mut family = fonts.families[&FontFamily::Proportional].clone();
    family.insert(0, BOLD.to_owned());
    fonts.families.insert(FontFamily::Name(BOLD.into()), family);
    fonts.font_data.insert(
        BOLD.into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Inter-Bold.ttf")).into(),
    );
}

pub(super) fn bold(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(BOLD.into()))
}

pub(super) fn rule(ui: &mut Ui) {
    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 1.0));
    ui.painter()
        .hline(rect.x_range(), rect.center().y, theme::BORDER_STROKE);
}

#[derive(Clone, Copy)]
struct TextStyle {
    size: f32,
    line: f32,
    strong: bool,
    italic: bool,
    mono: bool,
    color: Color32,
    underline: Stroke,
}

impl TextStyle {
    const BODY: Self = Self {
        size: 14.0,
        line: 22.4,
        strong: false,
        italic: false,
        mono: false,
        color: theme::TEXT,
        underline: Stroke::NONE,
    };

    fn format(self) -> TextFormat {
        TextFormat {
            font_id: if self.mono {
                FontId::monospace(self.size)
            } else if self.strong {
                bold(self.size)
            } else {
                FontId::proportional(self.size)
            },
            color: self.color,
            italics: self.italic,
            line_height: Some(self.line),
            underline: self.underline,
            valign: Align::Center,
            ..Default::default()
        }
    }
}

pub(super) fn highlight(snippet: &Snippet, size: f32, strong: bool) -> LayoutJob {
    let mut job = LayoutJob::default();
    let base = TextStyle {
        size,
        line: size + 5.0,
        strong,
        color: if strong {
            theme::TEXT
        } else {
            theme::TEXT_MUTED
        },
        ..TextStyle::BODY
    }
    .format();
    let mut at = 0;
    for part in &snippet.highlights {
        job.append(&snippet.text[at..part.start], 0.0, base.clone());
        job.append(
            &snippet.text[part.clone()],
            0.0,
            TextFormat {
                color: theme::TEXT,
                background: theme::ALLOY_BLUE,
                ..base.clone()
            },
        );
        at = part.end;
    }
    job.append(&snippet.text[at..], 0.0, base);
    job
}

struct InteractiveRun<'a> {
    chars: Range<usize>,
    href: &'a str,
}

#[derive(Default)]
struct LineLayout<'a> {
    job: LayoutJob,
    len: usize,
    badges: Vec<Range<usize>>,
    links: Vec<InteractiveRun<'a>>,
}

impl<'a> LineLayout<'a> {
    fn append(&mut self, text: &str, style: TextStyle) {
        self.job.append(text, 0.0, style.format());
        self.len += text.chars().count();
    }

    fn build(&mut self, manual: &Manual, page: Page, nodes: &'a [Node], style: TextStyle) {
        for node in nodes {
            match node {
                Node::Text(text) => self.append(text, style),
                Node::Code(text) => {
                    let start = self.len;
                    let code = TextStyle {
                        size: style.size - 1.0,
                        mono: true,
                        ..style
                    };
                    self.append("\u{a0}", code);
                    self.append(text, code);
                    self.append("\u{a0}", code);
                    self.badges.push(start..self.len);
                }
                Node::SoftBreak => self.append(" ", style),
                Node::HardBreak => self.append("\n", style),
                Node::Element(Tag::Strong, children) => {
                    self.build(
                        manual,
                        page,
                        children,
                        TextStyle {
                            strong: true,
                            ..style
                        },
                    );
                }
                Node::Element(Tag::Emphasis, children) => {
                    self.build(
                        manual,
                        page,
                        children,
                        TextStyle {
                            italic: true,
                            ..style
                        },
                    );
                }
                Node::Element(Tag::Link { dest_url, .. }, children) => {
                    let start = self.len;
                    let color = if matches!(manual.link(page, dest_url), Link::Unavailable) {
                        theme::TEXT_MUTED
                    } else {
                        ACCENT
                    };
                    self.build(
                        manual,
                        page,
                        children,
                        TextStyle {
                            color,
                            underline: Stroke::NONE,
                            ..style
                        },
                    );
                    self.links.push(InteractiveRun {
                        chars: start..self.len,
                        href: dest_url,
                    });
                }
                Node::Element(_, children) => self.build(manual, page, children, style),
                Node::Rule => {}
            }
        }
    }
}

pub(super) struct Renderer<'a> {
    pub manual: &'a Manual,
    pub page: Page,
    pub images: &'a mut Images,
    pub action: &'a mut Option<Action>,
    pub list_depth: usize,
}

impl Renderer<'_> {
    pub(super) fn document(&mut self, ui: &mut Ui, skip: usize, jump: Option<usize>) {
        let doc = self.manual.document(self.page);
        for (i, node) in doc.blocks.iter().enumerate().skip(skip) {
            ui.push_id(i, |ui| {
                let response = self.block(ui, node);
                if jump == Some(i) {
                    response.scroll_to_me(Some(Align::Min));
                }
            });
        }
    }

    fn block(&mut self, ui: &mut Ui, node: &Node) -> Response {
        ui.scope(|ui| match node {
            Node::Element(Tag::Heading { level, .. }, children) => {
                let (size, line, top_margin, bottom_margin) = match level {
                    HeadingLevel::H1 => (26.0, 34.0, 0.0, 20.0),
                    HeadingLevel::H2 => (19.0, 26.0, 18.0, 12.0),
                    HeadingLevel::H3 => (15.5, 22.0, 14.0, 4.0),
                    _ => (14.5, 21.0, 8.0, 2.0),
                };
                ui.add_space(top_margin);
                self.text(
                    ui,
                    children,
                    TextStyle {
                        size,
                        line,
                        strong: true,
                        ..TextStyle::BODY
                    },
                );
                if matches!(level, HeadingLevel::H2) {
                    ui.add_space(4.0);
                    rule(ui);
                }
                ui.add_space(bottom_margin);
            }
            Node::Element(Tag::Paragraph, children) => self.paragraph(ui, children),
            Node::Element(Tag::List(start), items) => self.list(ui, *start, items),
            Node::Element(Tag::BlockQuote(_), children) => {
                let response = Frame::new()
                    .fill(theme::active_tokens().well_bg)
                    .stroke(theme::BORDER_STROKE)
                    .corner_radius(5)
                    .inner_margin(Margin::symmetric(13, 10))
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        self.blocks(ui, children);
                    })
                    .response;
                let rect = response.rect.shrink(1.0);
                ui.painter().vline(
                    rect.left() + 2.0,
                    rect.y_range().shrink(4.0),
                    Stroke::new(2.0, ACCENT),
                );
            }
            Node::Element(Tag::CodeBlock(_), children) => {
                Frame::new()
                    .fill(theme::active_tokens().canvas_bg)
                    .stroke(theme::BORDER_STROKE)
                    .inner_margin(10)
                    .corner_radius(5)
                    .show(ui, |ui| {
                        self.text(
                            ui,
                            children,
                            TextStyle {
                                mono: true,
                                ..TextStyle::BODY
                            },
                        )
                    });
            }
            Node::Element(Tag::Table(columns), rows) => self.table(ui, columns.len(), rows),
            Node::Rule => rule(ui),
            node => self.text(ui, std::slice::from_ref(node), TextStyle::BODY),
        })
        .response
    }

    fn blocks(&mut self, ui: &mut Ui, nodes: &[Node]) {
        // In a tight list, Markdown emits inline nodes directly instead of a paragraph tag.
        let mut start = 0;
        for (i, node) in nodes.iter().enumerate() {
            if matches!(
                node,
                Node::Element(
                    Tag::Paragraph
                        | Tag::List(_)
                        | Tag::BlockQuote(_)
                        | Tag::Heading { .. }
                        | Tag::CodeBlock(_)
                        | Tag::Table(_),
                    _
                ) | Node::Rule
            ) {
                self.paragraph(ui, &nodes[start..i]);
                self.block(ui, node);
                start = i + 1;
            }
        }
        self.paragraph(ui, &nodes[start..]);
    }

    fn paragraph(&mut self, ui: &mut Ui, nodes: &[Node]) {
        let mut start = 0;
        for (i, node) in nodes.iter().enumerate() {
            if let Node::Element(Tag::Image { dest_url, .. }, alt) = node {
                self.text(ui, &nodes[start..i], TextStyle::BODY);
                self.image(ui, dest_url, Node::plain(alt));
                start = i + 1;
            }
        }
        self.text(ui, &nodes[start..], TextStyle::BODY);
    }

    fn list(&mut self, ui: &mut Ui, start: Option<u64>, items: &[Node]) {
        let bullet = if self.list_depth == 0 { "•" } else { "▪" };
        self.list_depth += 1;
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing.y = 6.0;
            for (i, item) in items.iter().enumerate() {
                let Node::Element(Tag::Item, children) = item else {
                    continue;
                };
                ui.horizontal_top(|ui| {
                    let marker = start.map_or_else(
                        || bullet.to_owned(),
                        |n| format!("{}.", n.saturating_add(i as u64)),
                    );
                    ui.allocate_ui_with_layout(
                        vec2(20.0, 22.4),
                        Layout::top_down(Align::Max),
                        |ui| {
                            ui.add_space(1.0);
                            ui.label(RichText::new(marker).font(bold(13.0)).color(ACCENT));
                        },
                    );
                    ui.vertical(|ui| self.blocks(ui, children));
                });
            }
        });
        self.list_depth -= 1;
    }

    fn table(&mut self, ui: &mut Ui, columns: usize, rows: &[Node]) {
        let width = ui.available_width();
        let fractions: Vec<f32> = match columns {
            2 if self.page == Page::Reference => vec![0.48, 0.52],
            2 => vec![0.30, 0.70],
            3 => vec![0.21, 0.38, 0.41],
            _ => vec![1.0 / columns.max(1) as f32; columns],
        };
        ui.scope(|ui| {
            ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
            rule(ui);
            for row in rows {
                let Node::Element(tag, cells) = row else {
                    continue;
                };
                let head = matches!(tag, Tag::TableHead);
                Frame::new()
                    .fill(if head {
                        theme::active_tokens().well_bg
                    } else {
                        Color32::TRANSPARENT
                    })
                    .inner_margin(Margin::symmetric(0, 7))
                    .show(ui, |ui| {
                        ui.set_min_width(width);
                        ui.horizontal_top(|ui| {
                            for (cell, fraction) in cells.iter().zip(&fractions) {
                                let Node::Element(Tag::TableCell, children) = cell else {
                                    continue;
                                };
                                let col_width = (width * fraction).max(1.0);
                                ui.allocate_ui_with_layout(
                                    vec2(col_width, 0.0),
                                    Layout::top_down(Align::Min),
                                    |ui| {
                                        let pad = (col_width * 0.08).min(12.0) as i8;
                                        Frame::new().inner_margin(Margin::symmetric(pad, 0)).show(
                                            ui,
                                            |ui| {
                                                ui.set_width(
                                                    (col_width - 2.0 * f32::from(pad)).max(1.0),
                                                );
                                                self.text(
                                                    ui,
                                                    children,
                                                    TextStyle {
                                                        size: 13.5,
                                                        line: 21.5,
                                                        strong: head,
                                                        ..TextStyle::BODY
                                                    },
                                                );
                                            },
                                        );
                                    },
                                );
                            }
                        });
                    });
                rule(ui);
            }
        });
    }

    fn image(&mut self, ui: &mut Ui, name: &str, alt: String) {
        Frame::new()
            .fill(theme::active_tokens().canvas_bg)
            .stroke(theme::BORDER_STROKE)
            .inner_margin(7)
            .corner_radius(6)
            .show(ui, |ui| {
                let width = ui.available_width();
                ui.set_min_width(width);
                ui.vertical_centered(|ui| {
                    if let Some(texture) = self.images.texture(ui.ctx(), name) {
                        ui.add(
                            Image::new(texture)
                                .max_size(vec2(width, 340.0))
                                .corner_radius(4)
                                .alt_text(&alt),
                        );
                    } else {
                        ui.label(RichText::new(tr("Image unavailable")).color(theme::TEXT_MUTED));
                    }
                    if !alt.is_empty() {
                        ui.label(
                            RichText::new(alt)
                                .color(theme::TEXT_MUTED)
                                .size(12.5)
                                .italics(),
                        );
                    }
                });
            });
    }

    fn text(&mut self, ui: &mut Ui, nodes: &[Node], style: TextStyle) {
        let mut layout = LineLayout::default();
        layout.build(self.manual, self.page, nodes, style);
        if layout.len == 0 {
            return;
        }
        layout.job.wrap.max_width = ui.available_width().max(1.0);
        let galley = ui.painter().layout_job(layout.job);
        let (rect, response) = ui.allocate_exact_size(galley.size(), Sense::hover());
        response.widget_info(|| WidgetInfo::labeled(Role::Label, true, &galley.job.text));
        if !ui.is_rect_visible(rect) {
            return;
        }

        let mut offset = 0;
        for (i, row) in galley.rows.iter().enumerate() {
            let end = offset + row.char_count_excluding_newline().0;
            let bounds = |chars: &Range<usize>| {
                let start = chars.start.max(offset);
                let stop = chars.end.min(end);
                if start >= stop {
                    return None;
                }
                let x = |n| rect.left() + row.pos.x + row.x_offset(CharIndex(n - offset));
                let y = rect.top() + row.pos.y;
                Some(Rect::from_min_max(
                    pos2(x(start), y),
                    pos2(x(stop), y + row.height()),
                ))
            };
            for run in &layout.badges {
                if let Some(rect) = bounds(run) {
                    let badge = rect.shrink2(vec2(0.0, 2.0));
                    ui.painter().rect_filled(badge, 4, theme::active_tokens().well_bg);
                    ui.painter()
                        .rect_stroke(badge, 4, theme::BORDER_STROKE, StrokeKind::Inside);
                }
            }
            for (j, link) in layout.links.iter().enumerate() {
                if let Some(rect) = bounds(&link.chars) {
                    let first_row = link.chars.start >= offset;
                    let id =
                        response
                            .id
                            .with(("manual-link", j, if first_row { 0 } else { i + 1 }));
                    let sense = if first_row {
                        Sense::click()
                    } else {
                        Sense::CLICK
                    };
                    let target = self.manual.link(self.page, link.href);
                    let response = ui.interact(rect, id, sense);
                    if first_row {
                        let label: String = galley
                            .job
                            .text
                            .chars()
                            .skip(link.chars.start)
                            .take(link.chars.len())
                            .collect();
                        response.widget_info(|| WidgetInfo::labeled(Role::Link, true, &label));
                    }
                    let response = match target {
                        Link::External(_) => {
                            response.on_hover_text(tr("Open in browser (requires internet)"))
                        }
                        Link::Unavailable => response.on_hover_text(tr("Link unavailable")),
                        Link::Internal(_) => response,
                    };
                    let response = response.on_hover_cursor(egui::CursorIcon::PointingHand);
                    if response.hovered() && !matches!(target, Link::Unavailable) {
                        ui.painter().hline(
                            rect.x_range(),
                            rect.bottom() - 2.0,
                            Stroke::new(1.0, ACCENT),
                        );
                    }
                    if response.has_focus() {
                        ui.painter().rect_stroke(
                            rect,
                            2,
                            Stroke::new(1.0, ACCENT),
                            StrokeKind::Inside,
                        );
                    }
                    if response.clicked() {
                        match target {
                            Link::Internal(location) => *self.action = Some(Action::Open(location)),
                            Link::External(url) => ui.ctx().open_url(egui::OpenUrl::new_tab(url)),
                            Link::Unavailable => {
                                tracing::warn!(page = ?self.page, href = link.href, "unavailable manual link")
                            }
                        }
                    }
                }
            }
            offset += row.char_count_including_newline().0;
        }
        ui.painter().galley(rect.min, galley, style.color);
    }
}

pub(super) fn target(manual: &Manual, href: &str) -> Option<Location> {
    match manual.link(Page::Home, href) {
        Link::Internal(location) => Some(location),
        _ => {
            tracing::warn!(href, "unavailable manual navigation target");
            None
        }
    }
}
