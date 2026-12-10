use crate::i18n::{self, tr, Lang};
use pulldown_cmark::{CowStr, Event, HeadingLevel, Options, Parser, Tag};
use std::{collections::HashSet, ops::Range, sync::OnceLock};

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) enum Page {
    #[default]
    Home,
    GettingStarted,
    Recording,
    Midi,
    Aria,
    Mixing,
    Plugins,
    Files,
    Reference,
}

macro_rules! sources {
    ($($page:ident => $file:literal),+ $(,)?) => {
        const SOURCES: &[(Page, &str, &str)] = &[
            $((Page::$page, $file, include_str!(concat!("../../../../docs/", $file)))),+
        ];
    };
}

sources! {
    Home => "README.md",
    GettingStarted => "getting-started.md",
    Recording => "recording-and-arrangement.md",
    Midi => "midi-and-instruments.md",
    Aria => "aria-vocals.md",
    Mixing => "mixing-and-effects.md",
    Plugins => "plugins.md",
    Files => "file-browser-and-export.md",
    Reference => "shortcuts-and-formats.md",
}

impl Page {
    pub(super) const ORDER: [Self; 9] = [
        Self::Home,
        Self::GettingStarted,
        Self::Recording,
        Self::Midi,
        Self::Aria,
        Self::Mixing,
        Self::Plugins,
        Self::Files,
        Self::Reference,
    ];

    pub(super) fn group_label(index: usize) -> &'static str {
        match index {
            0 => tr("Introduction"),
            1 => tr("Workflow & Editing"),
            2 => tr("Mixing & Plugins"),
            _ => tr("Files & Reference"),
        }
    }

    pub(super) const GROUPS: [&'static [Self]; 4] = [
        &[Self::Home, Self::GettingStarted],
        &[Self::Recording, Self::Midi, Self::Aria],
        &[Self::Mixing, Self::Plugins],
        &[Self::Files, Self::Reference],
    ];

    pub(super) fn label(self) -> &'static str {
        match self {
            Self::Home if i18n::current() == Lang::En => "Welcome",
            Self::Home => tr("Welcome"),
            Self::GettingStarted => tr("Getting Started"),
            Self::Recording => tr("Recording & Arrangement"),
            Self::Midi => tr("Piano Roll & Instruments"),
            Self::Aria => tr("Creating Vocals with Aria"),
            Self::Mixing => tr("Mixing, Routing & Effects"),
            Self::Plugins => tr("Using VST3, CLAP, LV2 & LADSPA Plugins"),
            Self::Files => tr("File Browser & Export"),
            Self::Reference => tr("Shortcuts & Formats"),
        }
    }

    pub(super) fn prev(self) -> Option<Self> {
        let idx = Self::ORDER.iter().position(|&p| p == self)?;
        idx.checked_sub(1).map(|i| Self::ORDER[i])
    }

    pub(super) fn next(self) -> Option<Self> {
        let idx = Self::ORDER.iter().position(|&p| p == self)?;
        Self::ORDER.get(idx + 1).copied()
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Hash, PartialEq)]
pub(super) struct Location {
    pub page: Page,
    pub heading: Option<usize>,
}

impl Location {
    pub(super) fn top(page: Page) -> Self {
        Self {
            page,
            heading: None,
        }
    }
}

pub(super) struct Document {
    pub page: Page,
    pub file: &'static str,
    pub blocks: Vec<Node>,
    pub headings: Vec<Heading>,
    sections: Vec<Section>,
}

pub(super) struct Heading {
    pub block: usize,
    pub level: HeadingLevel,
    pub title: String,
    slug: String,
}

#[derive(Debug)]
pub(super) enum Node {
    Element(Tag<'static>, Vec<Node>),
    Text(CowStr<'static>),
    Code(CowStr<'static>),
    SoftBreak,
    HardBreak,
    Rule,
}

impl Node {
    pub(super) fn plain(nodes: &[Self]) -> String {
        let mut text = String::new();
        fn append(nodes: &[Node], text: &mut String) {
            for node in nodes {
                match node {
                    Node::Element(tag, children) => {
                        append(children, text);
                        if matches!(
                            tag,
                            Tag::Paragraph
                                | Tag::TableCell
                                | Tag::TableRow
                                | Tag::TableHead
                                | Tag::Item
                                | Tag::Heading { .. }
                                | Tag::CodeBlock(_)
                        ) {
                            text.push(' ');
                        }
                    }
                    Node::Text(s) | Node::Code(s) => text.push_str(s),
                    Node::SoftBreak | Node::HardBreak | Node::Rule => text.push(' '),
                }
            }
        }
        append(nodes, &mut text);
        text.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

fn parse_nodes(parser: &mut Parser<'static>) -> Vec<Node> {
    let mut nodes = Vec::new();
    while let Some(event) = parser.next() {
        nodes.push(match event {
            Event::Start(tag) => Node::Element(tag, parse_nodes(parser)),
            Event::End(_) => break,
            Event::Text(text) | Event::InlineHtml(text) | Event::Html(text) => Node::Text(text),
            Event::Code(text) => Node::Code(text),
            Event::SoftBreak => Node::SoftBreak,
            Event::HardBreak => Node::HardBreak,
            Event::Rule => Node::Rule,
            other => {
                tracing::warn!(?other, "unsupported event in bundled manual");
                continue;
            }
        });
    }
    nodes
}

fn slug(title: &str) -> String {
    title
        .chars()
        .flat_map(char::to_lowercase)
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            c if c.is_alphanumeric() => Some(c),
            _ => None,
        })
        .collect()
}

impl Document {
    fn parse(page: Page, file: &'static str, source: &'static str) -> Self {
        let options = Options::ENABLE_TABLES | Options::ENABLE_GFM;
        let blocks = parse_nodes(&mut Parser::new_ext(source, options));
        let mut used = HashSet::new();
        let headings: Vec<_> = blocks
            .iter()
            .enumerate()
            .filter_map(|(block, node)| {
                let Node::Element(Tag::Heading { level, .. }, children) = node else {
                    return None;
                };
                let title = Node::plain(children);
                let base = slug(&title);
                let mut slug = base.clone();
                let mut suffix = 1;
                while !used.insert(slug.clone()) {
                    slug = format!("{base}-{suffix}");
                    suffix += 1;
                }
                Some(Heading {
                    block,
                    level: *level,
                    title,
                    slug,
                })
            })
            .collect();
        let sections = headings
            .iter()
            .enumerate()
            .map(|(i, heading)| {
                let end = headings.get(i + 1).map_or(blocks.len(), |h| h.block);
                Section {
                    location: if i == 0 {
                        Location::top(page)
                    } else {
                        heading.location(page)
                    },
                    title: heading.title.to_lowercase(),
                    body: IndexedText::new(Node::plain(&blocks[heading.block + 1..end])),
                }
            })
            .collect();
        Self {
            page,
            file,
            blocks,
            headings,
            sections,
        }
    }
}

impl Heading {
    pub(super) fn location(&self, page: Page) -> Location {
        Location {
            page,
            heading: (self.level != HeadingLevel::H1 || self.block != 0).then_some(self.block),
        }
    }
}

pub(super) enum Link<'a> {
    Internal(Location),
    External(&'a str),
    Unavailable,
}

pub(super) struct Manual {
    pub documents: Vec<Document>,
}

impl Manual {
    pub(super) fn embedded() -> &'static Self {
        static MANUAL: OnceLock<Manual> = OnceLock::new();
        MANUAL.get_or_init(|| Manual {
            documents: SOURCES
                .iter()
                .map(|&(page, file, source)| Document::parse(page, file, source))
                .collect(),
        })
    }

    pub(super) fn document(&self, page: Page) -> &Document {
        &self.documents[page as usize]
    }

    pub(super) fn link<'a>(&self, from: Page, href: &'a str) -> Link<'a> {
        if href.starts_with("https://") || href.starts_with("http://") {
            return Link::External(href);
        }
        let (file, fragment) = href.split_once('#').unwrap_or((href, ""));
        let doc = if file.is_empty() {
            self.document(from)
        } else if let Some(doc) = self
            .documents
            .iter()
            .find(|d| d.file == file.trim_start_matches("./"))
        {
            doc
        } else {
            return Link::Unavailable;
        };
        if fragment.is_empty() {
            Link::Internal(Location::top(doc.page))
        } else if let Some(heading) = doc.headings.iter().find(|h| h.slug == fragment) {
            Link::Internal(heading.location(doc.page))
        } else {
            Link::Unavailable
        }
    }

    pub(super) fn search(&self, query: &str) -> Vec<Hit> {
        let phrase = query
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_lowercase();
        if phrase.is_empty() {
            return Vec::new();
        }
        let terms: Vec<_> = phrase.split_whitespace().collect();
        let mut hits = Vec::new();
        for doc in &self.documents {
            let label = doc.page.label();
            let localized = label.to_lowercase();
            for (heading, section) in doc.headings.iter().zip(&doc.sections) {
                let page_hit = section.location.heading.is_none();
                if !terms.iter().all(|term| {
                    section.title.contains(term)
                        || section.body.lower.contains(term)
                        || page_hit && localized.contains(term)
                }) {
                    continue;
                }
                let match_label = page_hit && terms.iter().any(|term| localized.contains(term));
                let title = if match_label { label } else { &heading.title };
                let rank =
                    if section.title.contains(&phrase) || page_hit && localized.contains(&phrase) {
                        0
                    } else if section.body.lower.contains(&phrase) {
                        1
                    } else {
                        2
                    };
                hits.push((
                    rank,
                    Hit {
                        location: section.location,
                        title: IndexedText::new(title.to_owned()).snippet(
                            &phrase,
                            &terms,
                            usize::MAX,
                        ),
                        excerpt: section.body.snippet(&phrase, &terms, 100),
                    },
                ));
            }
        }
        hits.sort_by_key(|(rank, _)| *rank);
        hits.into_iter().map(|(_, hit)| hit).collect()
    }
}

struct Section {
    location: Location,
    title: String,
    body: IndexedText,
}

pub(super) struct Hit {
    pub location: Location,
    pub title: Snippet,
    pub excerpt: Snippet,
}

pub(super) struct Snippet {
    pub text: String,
    pub highlights: Vec<Range<usize>>,
}

struct IndexedText {
    text: String,
    lower: String,
}

impl IndexedText {
    fn new(text: String) -> Self {
        let lower = text.chars().flat_map(char::to_lowercase).collect();
        Self { text, lower }
    }

    fn snippet(&self, phrase: &str, terms: &[&str], max_chars: usize) -> Snippet {
        // Case folding can expand a character. Map folded byte offsets back to whole original characters.
        let original_bytes = self
            .text
            .char_indices()
            .flat_map(|(i, c)| {
                c.to_lowercase().flat_map(move |lower| {
                    std::iter::repeat_n(i..i + c.len_utf8(), lower.len_utf8())
                })
            })
            .collect::<Vec<_>>();
        let mut matches: Vec<_> = terms
            .iter()
            .flat_map(|term| {
                self.lower.match_indices(term).map(|(i, text)| {
                    original_bytes[i].start..original_bytes[i + text.len() - 1].end
                })
            })
            .collect();
        matches.sort_by_key(|range| range.start);
        let mut highlights: Vec<Range<usize>> = Vec::new();
        for range in matches {
            if let Some(last) = highlights.last_mut().filter(|last| range.start < last.end) {
                last.end = last.end.max(range.end);
            } else {
                highlights.push(range);
            }
        }
        let first = self.lower.find(phrase).map_or_else(
            || highlights.first().map_or(0, |range| range.start),
            |i| original_bytes[i].start,
        );
        let chars = self.text.chars().count();
        let (start, end) = if chars <= max_chars {
            (0, self.text.len())
        } else {
            let before = self.text[..first].chars().count();
            let start_char = before.saturating_sub(max_chars / 4).min(chars - max_chars);
            let mut offsets = self.text.char_indices().map(|(i, _)| i).skip(start_char);
            let start = offsets.next().unwrap_or(0);
            let end = offsets.nth(max_chars - 1).unwrap_or(self.text.len());
            (start, end)
        };
        let before = if start > 0 { "…" } else { "" };
        let after = if end < self.text.len() { "…" } else { "" };
        Snippet {
            text: format!("{before}{}{after}", &self.text[start..end]),
            highlights: highlights
                .into_iter()
                .filter(|r| r.start < end && r.end > start)
                .map(|r| {
                    r.start.max(start) - start + before.len()..r.end.min(end) - start + before.len()
                })
                .collect(),
        }
    }
}
