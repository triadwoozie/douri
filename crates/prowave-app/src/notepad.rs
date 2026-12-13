//! The Project Note Pad's Markdown preview, `[Chord]` notation and OpenDocument (`.odt`)
//! exchange. The pad's text is saved with the project; this module only reads it for display
//! and converts it to and from an `.odt` file (a ZIP holding `content.xml`).
//!
//! Markdown is rendered lightly: headings, bold, italic, inline code, quotes, bullet and
//! numbered lists, rules and fenced code. A bracket token that names a chord — `[Cmaj7]`,
//! `[F#m]`, `[Bb7sus4]` — is drawn as a chord chip rather than as a link, so a chord chart can
//! be written in the same text as the session notes.

use std::io::{Read, Write};
use std::path::Path;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// What the Note Pad's buttons asked for this frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoteCmd {
    ImportOdt,
    ExportOdt,
}

/// One run of inline text and how Markdown draws it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum RunKind {
    Text,
    Bold,
    Italic,
    Code,
    Chord,
}

/// A run of text with its style.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub text: String,
    pub kind: RunKind,
}

/// Whether `token` (without its brackets) names a chord: a root A-G with an optional sharp or
/// flat, a chord quality from a small vocabulary, and an optional slash bass. The vocabulary is
/// what tells `[Cmaj7]` and `[D7sus4/G]` apart from section labels such as `[Bridge]`.
pub fn is_chord(token: &str) -> bool {
    let token = token.trim();
    let mut chars = token.chars();
    let Some(root) = chars.next() else {
        return false;
    };
    if !matches!(root.to_ascii_uppercase(), 'A'..='G') {
        return false;
    }
    let rest = &token[root.len_utf8()..];
    let rest = rest.strip_prefix(['#', 'b', '♯', '♭']).unwrap_or(rest);
    let (quality, bass) = match rest.split_once('/') {
        Some((quality, bass)) => (quality, Some(bass)),
        None => (rest, None),
    };
    if bass.is_some_and(|bass| {
        let mut bass = bass.chars();
        let Some(note) = bass.next() else {
            return false;
        };
        !matches!(note.to_ascii_uppercase(), 'A'..='G')
            || !matches!(bass.next(), None | Some('#' | 'b' | '♯' | '♭'))
            || bass.next().is_some()
    }) {
        return false;
    }
    quality_is_chord(quality)
}

/// Chord qualities and extensions: `maj`, `min`, `dim`, `aug`, `sus`, `add`, `alt`, `omit`,
/// `no`, `m`, `M` and `o`, next to digits and accidentals.
fn quality_is_chord(quality: &str) -> bool {
    const WORDS: [&str; 12] = [
        "maj", "min", "dim", "aug", "sus", "add", "alt", "omit", "no", "m", "M", "o",
    ];
    let mut word = String::new();
    let mut saw_word = false;
    for c in quality.chars() {
        if c.is_ascii_alphabetic() {
            word.push(c);
            continue;
        }
        if !word.is_empty() {
            if !WORDS.contains(&word.as_str()) {
                return false;
            }
            saw_word = true;
            word.clear();
        }
        if !matches!(
            c,
            '#' | 'b' | '♯' | '♭' | '+' | '-' | '^' | '°' | 'ø' | 'Δ' | '(' | ')' | '0'..='9'
        ) {
            return false;
        }
    }
    if !word.is_empty() && !WORDS.contains(&word.as_str()) {
        return false;
    }
    saw_word || !word.is_empty() || quality.chars().all(|c| c.is_ascii_digit())
}

/// The runs of one line: Markdown emphasis, code and `[Chord]` tokens.
pub fn inline_runs(line: &str) -> Vec<Run> {
    let mut runs = Vec::new();
    let mut plain = String::new();
    let mut rest = line;
    while let Some(start) = rest.find('[') {
        plain.push_str(&rest[..start]);
        let after = &rest[start + 1..];
        let Some(end) = after.find(']') else {
            plain.push('[');
            rest = after;
            continue;
        };
        let token = &after[..end];
        if is_chord(token) {
            push_plain(&mut runs, &mut plain);
            runs.push(Run {
                text: token.trim().to_string(),
                kind: RunKind::Chord,
            });
        } else {
            plain.push('[');
            plain.push_str(token);
            plain.push(']');
        }
        rest = &after[end + 1..];
    }
    plain.push_str(rest);
    push_plain(&mut runs, &mut plain);
    // Emphasis inside the plain runs, left to right, so `**` wins over `*`.
    let mut styled = Vec::new();
    for run in runs {
        if run.kind != RunKind::Text {
            styled.push(run);
            continue;
        }
        styled.extend(emphasis(&run.text));
    }
    styled
}

fn push_plain(runs: &mut Vec<Run>, plain: &mut String) {
    if !plain.is_empty() {
        runs.push(Run {
            text: std::mem::take(plain),
            kind: RunKind::Text,
        });
    }
}

/// Splits plain text on `**bold**`, `*italic*` and `` `code` ``.
fn emphasis(text: &str) -> Vec<Run> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut i = 0;
    let mut plain = String::new();
    while i < bytes.len() {
        let rest = &text[i..];
        let (marker, kind, skip) = if rest.starts_with("**") {
            ("**", RunKind::Bold, 2)
        } else if rest.starts_with('`') {
            ("`", RunKind::Code, 1)
        } else if rest.starts_with('*') {
            ("*", RunKind::Italic, 1)
        } else {
            plain.push(rest.chars().next().unwrap_or_default());
            i += rest.chars().next().map_or(0, char::len_utf8);
            continue;
        };
        let after = &rest[skip..];
        let Some(end) = after.find(marker) else {
            plain.push_str(rest);
            break;
        };
        push_plain(&mut out, &mut plain);
        if !after[..end].is_empty() {
            out.push(Run {
                text: after[..end].to_string(),
                kind,
            });
        }
        i += skip + end + skip;
    }
    push_plain(&mut out, &mut plain);
    out
}

/// The `.odt` file for `text`: a ZIP with the stored `mimetype` first, `content.xml` and the
/// manifest.
pub fn odt_bytes(text: &str) -> Result<Vec<u8>, String> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    {
        let mut zip = ZipWriter::new(&mut buffer);
        let stored = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
        zip.start_file("mimetype", stored)
            .map_err(|e| e.to_string())?;
        zip.write_all(b"application/vnd.oasis.opendocument.text")
            .map_err(|e| e.to_string())?;
        let deflated = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
        zip.start_file("content.xml", deflated)
            .map_err(|e| e.to_string())?;
        zip.write_all(content_xml(text).as_bytes())
            .map_err(|e| e.to_string())?;
        zip.start_file("META-INF/manifest.xml", deflated)
            .map_err(|e| e.to_string())?;
        zip.write_all(manifest_xml().as_bytes())
            .map_err(|e| e.to_string())?;
        zip.finish().map_err(|e| e.to_string())?;
    }
    Ok(buffer.into_inner())
}

/// Writes `text` as an `.odt` at `path`.
pub fn export_odt(text: &str, path: &Path) -> Result<(), String> {
    std::fs::write(path, odt_bytes(text)?).map_err(|e| format!("{}: {e}", path.display()))
}

/// Reads the text of the `.odt` at `path`. Paragraphs become lines, line breaks newlines.
pub fn import_odt(path: &Path) -> Result<String, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut xml = String::new();
    zip.by_name("content.xml")
        .map_err(|_| "the file has no content.xml".to_string())?
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;
    odt_text(&xml)
}

fn content_xml(text: &str) -> String {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
         <office:document-content \
         xmlns:office=\"urn:oasis:names:tc:opendocument:xmlns:office:1.0\" \
         xmlns:text=\"urn:oasis:names:tc:opendocument:xmlns:text:1.0\" \
         office:version=\"1.2\">\n<office:body><office:text>\n",
    );
    let mut lines = text.split('\n').peekable();
    while let Some(line) = lines.next() {
        out.push_str("<text:p>");
        out.push_str(&xml_text(line));
        out.push_str("</text:p>\n");
        if lines.peek().is_none() {
            break;
        }
    }
    out.push_str("</office:text></office:body></office:document-content>\n");
    out
}

fn manifest_xml() -> String {
    "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n\
     <manifest:manifest \
     xmlns:manifest=\"urn:oasis:names:tc:opendocument:xmlns:manifest:1.0\" \
     manifest:version=\"1.2\">\n\
     <manifest:file-entry manifest:full-path=\"/\" \
     manifest:media-type=\"application/vnd.oasis.opendocument.text\"/>\n\
     <manifest:file-entry manifest:full-path=\"content.xml\" \
     manifest:media-type=\"text/xml\"/>\n\
     </manifest:manifest>\n"
        .to_string()
}

fn xml_text(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(c),
        }
    }
    out
}

/// The text of an OpenDocument `content.xml`.
pub fn odt_text(xml: &str) -> Result<String, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let mut out = String::new();
    if let Some(body) = doc
        .descendants()
        .find(|n| n.is_element() && n.tag_name().name() == "text")
    {
        collect_odt(body, &mut out);
    }
    Ok(out.trim_end_matches('\n').to_string())
}

fn collect_odt(node: roxmltree::Node<'_, '_>, out: &mut String) {
    for child in node.children() {
        if child.is_text() {
            let text = child.text().unwrap_or_default();
            // Formatting newlines between `<text:p>` elements are not user text.
            if !text.trim().is_empty() {
                out.push_str(text);
            }
            continue;
        }
        if !child.is_element() {
            continue;
        }
        match child.tag_name().name() {
            "p" | "h" => {
                collect_odt(child, out);
                out.push('\n');
            }
            "line-break" => out.push('\n'),
            "tab" => out.push('\t'),
            "s" => {
                let count = child
                    .attribute("c")
                    .and_then(|c| c.parse::<usize>().ok())
                    .unwrap_or(1)
                    .min(64);
                for _ in 0..count {
                    out.push(' ');
                }
            }
            "annotation" => {}
            _ => collect_odt(child, out),
        }
    }
}

/// The Note Pad's Markdown preview. A chord token is drawn as an amber chip so a chart stands
/// out from the prose.
pub fn preview(ui: &mut egui::Ui, text: &str) {
    egui::ScrollArea::vertical().show(ui, |ui| {
        ui.set_width(ui.available_width());
        let mut code = false;
        for line in text.lines() {
            if line.trim_start().starts_with("```") {
                code = !code;
                continue;
            }
            if code {
                ui.label(egui::RichText::new(line).monospace().size(11.0));
                continue;
            }
            let trimmed = line.trim_start();
            if trimmed.is_empty() {
                ui.add_space(6.0);
                continue;
            }
            if trimmed == "---" || trimmed == "***" || trimmed == "___" {
                ui.separator();
                continue;
            }
            let (marker, size, body) = if let Some(rest) = trimmed.strip_prefix("### ") {
                (None, Some(12.5), rest)
            } else if let Some(rest) = trimmed.strip_prefix("## ") {
                (None, Some(14.0), rest)
            } else if let Some(rest) = trimmed.strip_prefix("# ") {
                (None, Some(16.0), rest)
            } else if let Some(rest) = trimmed.strip_prefix("> ") {
                (Some("│ "), None, rest)
            } else if let Some(rest) = trimmed
                .strip_prefix("- ")
                .or_else(|| trimmed.strip_prefix("* "))
            {
                (Some("• "), None, rest)
            } else if let Some((prefix, rest)) = numbered(trimmed) {
                (Some(prefix), None, rest)
            } else {
                (None, None, trimmed)
            };
            ui.horizontal_wrapped(|ui| {
                if let Some(marker) = marker {
                    ui.label(egui::RichText::new(marker).color(crate::theme::TEXT_MUTED));
                }
                for run in inline_runs(body) {
                    let mut rich = egui::RichText::new(run.text).color(match run.kind {
                        RunKind::Chord => crate::theme::ACCENT_AMBER,
                        RunKind::Code => crate::theme::TEXT_MUTED,
                        _ => ui.visuals().text_color(),
                    });
                    if let Some(size) = size {
                        rich = rich.size(size).strong();
                    }
                    match run.kind {
                        RunKind::Bold => rich = rich.strong(),
                        RunKind::Italic => rich = rich.italics(),
                        RunKind::Code => rich = rich.monospace(),
                        RunKind::Chord => rich = rich.strong(),
                        RunKind::Text => {}
                    }
                    ui.label(rich);
                }
            });
        }
    });
}

/// The `12.` of a numbered list item, and the text after it.
fn numbered(line: &str) -> Option<(&str, &str)> {
    let digits = line.chars().take_while(char::is_ascii_digit).count();
    if digits == 0 || !line[digits..].starts_with(". ") {
        return None;
    }
    Some((&line[..digits + 1], &line[digits + 2..]))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chord_tokens_are_told_from_links() {
        assert!(is_chord("C"));
        assert!(is_chord("F#m7"));
        assert!(is_chord("Bbmaj7"));
        assert!(is_chord("D7sus4/G"));
        assert!(!is_chord("a link"));
        assert!(!is_chord("see https://x.y"));
        assert!(!is_chord("Bridge"), "a section label is not a chord");
        assert!(!is_chord("Chorus"), "a section label is not a chord");
        assert!(is_chord("Am"), "a bare minor chord");
        assert!(is_chord("C/G"));
    }

    #[test]
    fn inline_runs_style_markdown_and_chords() {
        let runs = inline_runs("**loud** [Cmaj7] a *soft* `C4` note");
        assert_eq!(
            runs.iter()
                .map(|r| (r.text.as_str(), r.kind.clone()))
                .collect::<Vec<_>>(),
            vec![
                ("loud", RunKind::Bold),
                (" ", RunKind::Text),
                ("Cmaj7", RunKind::Chord),
                (" a ", RunKind::Text),
                ("soft", RunKind::Italic),
                (" ", RunKind::Text),
                ("C4", RunKind::Code),
                (" note", RunKind::Text),
            ]
        );
    }

    #[test]
    fn an_odt_round_trip_keeps_the_lines_and_the_chords() {
        let text = "# Session\n\n[Am] slow intro\n[Cmaj7] lift <&>";
        let xml = content_xml(text);
        assert_eq!(odt_text(&xml).unwrap(), text.replace('\n', "\n"));
        let dir = std::env::temp_dir().join("douri-notepad-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("notes.odt");
        export_odt(text, &path).unwrap();
        assert_eq!(import_odt(&path).unwrap(), text);
        std::fs::remove_dir_all(dir).ok();
    }
}
