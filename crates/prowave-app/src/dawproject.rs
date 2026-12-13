//! DAWproject import and export (File > Import > DAWproject…, File > Export > Project as
//! DAWproject…). A `.dawproject` is a ZIP holding `project.xml`: tracks, clips, notes,
//! automation, tempo and mixer levels, in an open XML format. Dōri reads and writes the
//! format itself; no code from another program is used.
//!
//! Times are quarter notes ("beats") and the transport holds the tempo and signature. A MIDI
//! clip becomes a [`Region`]; an audio clip keeps its `<File>` reference and becomes an audio
//! region. Volume is written as a linear gain and pan as -1..1; Dōri's volume lanes are dB, so
//! the two are converted on the way in and out. Effects, instruments and sends are not part of
//! the exchange: the format has no portable description for them here.

use crate::model::{Note, Project, Region, Track, TrackKind};
use prowave_engine::{AudioFile, AutoPoint};
use std::fmt::Write as _;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipArchive, ZipWriter};

/// Writes `p` to a `.dawproject` at `path`. Returns the number of tracks written.
pub fn export(p: &Project, path: &Path) -> Result<usize, String> {
    let xml = project_xml(p);
    let file = std::fs::File::create(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut zip = ZipWriter::new(file);
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("project.xml", options)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    zip.write_all(xml.as_bytes())
        .map_err(|e| format!("{}: {e}", path.display()))?;
    zip.finish()
        .map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(p.tracks.len())
}

/// Reads a `.dawproject` at `path` into a new project. Audio clips are opened (their waveform
/// overview is made in the background); a missing file keeps the region and its path.
pub fn import(path: &Path, ctx: &egui::Context) -> Result<Project, String> {
    let file = std::fs::File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut zip = ZipArchive::new(file).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut xml = String::new();
    zip.by_name("project.xml")
        .map_err(|_| "the file has no project.xml".to_string())?
        .read_to_string(&mut xml)
        .map_err(|e| e.to_string())?;
    import_xml(&xml, path, ctx)
}

/// The DAWproject document for `p`.
pub fn project_xml(p: &Project) -> String {
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<Project version=\"1.0\">\n");
    let _ = writeln!(
        out,
        "  <Application name=\"Dōri\" version=\"{}\"/>",
        esc(env!("CARGO_PKG_VERSION"))
    );
    out.push_str("  <Transport>\n");
    let _ = writeln!(
        out,
        "    <Tempo unit=\"bpm\" value=\"{:.6}\"/>",
        p.tempo.max(1.0)
    );
    let _ = writeln!(
        out,
        "    <TimeSignature numerator=\"{}\" denominator=\"{}\"/>",
        p.sig.0.max(1),
        p.sig.1.max(1)
    );
    out.push_str("  </Transport>\n");
    out.push_str("  <Structure>\n");
    for (i, track) in p.tracks.iter().enumerate() {
        track_xml(&mut out, p, track, i);
    }
    out.push_str("  </Structure>\n");
    out.push_str("</Project>\n");
    out
}

fn track_xml(out: &mut String, p: &Project, track: &Track, index: usize) {
    let audio = track.kind == TrackKind::Audio;
    let _ = writeln!(
        out,
        "    <Track contentType=\"{}\" loaded=\"true\" id=\"track-{index}\" color=\"#{:02x}{:02x}{:02x}\">",
        if audio { "audio" } else { "notes" },
        track.color.r(),
        track.color.g(),
        track.color.b()
    );
    let _ = writeln!(out, "      <Name>{}</Name>", esc(&track.name));
    let _ = writeln!(
        out,
        "      <Channel role=\"regular\" solo=\"{}\" mute=\"{}\">",
        track.solo, track.mute
    );
    // Dōri keeps the fader in dB; DAWproject wants a linear gain.
    let _ = writeln!(
        out,
        "        <Volume unit=\"linear\" value=\"{:.6}\"/>",
        10f32.powf(track.volume_db / 20.0)
    );
    let _ = writeln!(
        out,
        "        <Pan unit=\"normalized\" value=\"{:.6}\"/>",
        track.pan.clamp(-1.0, 1.0)
    );
    fn to_linear(db: f32) -> f32 {
        10f32.powf(db / 20.0)
    }
    fn same(value: f32) -> f32 {
        value
    }
    for (id, points, to_value) in [
        ("volume", &track.auto.volume, to_linear as fn(f32) -> f32),
        ("pan", &track.auto.pan, same as fn(f32) -> f32),
    ] {
        if points.is_empty() {
            continue;
        }
        let unit = if id == "volume" {
            "linear"
        } else {
            "normalized"
        };
        let _ = writeln!(
            out,
            "        <AutomationParameter id=\"{id}\" unit=\"{unit}\">"
        );
        out.push_str("          <Points>\n");
        for point in points {
            let value = to_value(point.value);
            let _ = writeln!(
                out,
                "            <RealPoint time=\"{:.6}\" value=\"{:.6}\"/>",
                point.beat.max(0.0),
                value
            );
        }
        out.push_str("          </Points>\n");
        out.push_str("        </AutomationParameter>\n");
    }
    out.push_str("      </Channel>\n");
    out.push_str("      <Lanes>\n");
    let _ = writeln!(
        out,
        "        <Lanes id=\"lanes-{index}\" timeUnit=\"beats\">"
    );
    out.push_str("          <Clips>\n");
    for region in &track.regions {
        let start = p.region_start_beats(region).max(0.0);
        let len = p.region_len_beats(region).max(0.0);
        let _ = writeln!(
            out,
            "            <Clip time=\"{start:.6}\" duration=\"{len:.6}\">"
        );
        let _ = writeln!(out, "              <Name>{}</Name>", esc(&region.name));
        if let Some(audio) = &region.audio {
            let _ = writeln!(
                out,
                "              <File path=\"{}\"/>",
                esc(&audio.file.path.display().to_string())
            );
        }
        if !region.notes.is_empty() {
            out.push_str("              <Notes>\n");
            for note in &region.notes {
                if note.mute {
                    continue;
                }
                let _ = writeln!(
                    out,
                    "                <Note time=\"{:.6}\" duration=\"{:.6}\" key=\"{}\" velocity=\"{:.4}\"/>",
                    note.start.max(0.0),
                    note.len.max(0.0),
                    note.pitch.min(127),
                    f32::from(note.vel.min(127)) / 127.0
                );
            }
            out.push_str("              </Notes>\n");
        }
        out.push_str("            </Clip>\n");
    }
    out.push_str("          </Clips>\n");
    out.push_str("        </Lanes>\n");
    out.push_str("      </Lanes>\n");
    out.push_str("    </Track>\n");
}

fn esc(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

/// Reads a project document. `path` names the `.dawproject`, so relative `<File>` paths and
/// the project's name are taken from it.
pub fn import_xml(xml: &str, path: &Path, ctx: &egui::Context) -> Result<Project, String> {
    let doc = roxmltree::Document::parse(xml).map_err(|e| e.to_string())?;
    let root = doc.root_element();
    if !root.has_tag_name("Project") {
        return Err("not a DAWproject project".to_string());
    }
    let mut p = Project::empty();
    p.tracks.clear();
    p.name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("DAWproject")
        .to_string();
    if let Some(transport) = root.children().find(|n| n.has_tag_name("Transport")) {
        if let Some(tempo) = transport.children().find(|n| n.has_tag_name("Tempo")) {
            if let Some(value) = number(tempo, "value") {
                p.tempo = value.clamp(1.0, 999.0);
            }
        }
        if let Some(sig) = transport
            .children()
            .find(|n| n.has_tag_name("TimeSignature"))
        {
            let num = number(sig, "numerator").unwrap_or(4.0) as u8;
            let den = number(sig, "denominator").unwrap_or(4.0) as u8;
            if num > 0 && matches!(den, 1 | 2 | 4 | 8 | 16 | 32) {
                p.sig = (num, den);
            }
        }
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let structure = root
        .children()
        .find(|n| n.has_tag_name("Structure"))
        .ok_or_else(|| "the project has no structure".to_string())?;
    for node in structure.children().filter(|n| n.has_tag_name("Track")) {
        if node.attribute("loaded") == Some("false") {
            continue;
        }
        let audio = node.attribute("contentType") == Some("audio");
        let kind = if audio {
            TrackKind::Audio
        } else {
            TrackKind::Instrument
        };
        let index = p.add_track(kind);
        let track = &mut p.tracks[index];
        if let Some(name) = child_text(node, "Name") {
            track.name = name.to_string();
        }
        if let Some(color) = node.attribute("color").and_then(parse_color) {
            track.color = color;
        }
        if let Some(channel) = node.children().find(|n| n.has_tag_name("Channel")) {
            track.solo = channel.attribute("solo") == Some("true");
            track.mute = channel.attribute("mute") == Some("true");
            if let Some(value) = channel
                .children()
                .find(|n| n.has_tag_name("Volume"))
                .and_then(|n| number(n, "value"))
            {
                track.volume_db = linear_to_db(value);
            }
            if let Some(value) = channel
                .children()
                .find(|n| n.has_tag_name("Pan"))
                .and_then(|n| number(n, "value"))
            {
                track.pan = value.clamp(-1.0, 1.0);
            }
            for parameter in channel
                .children()
                .filter(|n| n.has_tag_name("AutomationParameter"))
            {
                let id = parameter.attribute("id").unwrap_or_default();
                let volume = id == "volume";
                if !volume && id != "pan" {
                    continue;
                }
                let points: Vec<AutoPoint> = parameter
                    .descendants()
                    .filter(|n| n.has_tag_name("RealPoint"))
                    .filter_map(|n| {
                        let beat = number(n, "time")?;
                        let raw = number(n, "value")?;
                        let value = if volume { linear_to_db(raw) } else { raw };
                        Some(AutoPoint::new(f64::from(beat.max(0.0)), value))
                    })
                    .collect();
                if volume {
                    track.auto.volume = points;
                } else {
                    track.auto.pan = points;
                }
            }
        }
        let dir = dir.to_path_buf();
        for clip in node.descendants().filter(|n| n.has_tag_name("Clip")) {
            let start = number(clip, "time").unwrap_or(0.0).max(0.0);
            let len = number(clip, "duration").unwrap_or(0.0).max(0.0);
            if len <= 0.0 {
                continue;
            }
            let start_bar = p.beats_to_bar(f64::from(start)) + 1.0;
            let len_bars = p.beats_to_bar(f64::from(start + len)) - (start_bar - 1.0);
            let mut region = Region::new_midi(
                child_text(clip, "Name").unwrap_or("Clip").to_string(),
                start_bar as f32,
                len_bars.max(1.0 / 64.0) as f32,
            );
            for note in clip.descendants().filter(|n| n.has_tag_name("Note")) {
                let time = number(note, "time").unwrap_or(0.0).max(0.0) as f32;
                let duration = number(note, "duration").unwrap_or(0.0).max(0.0) as f32;
                let key = number(note, "key").unwrap_or(60.0);
                let velocity = number(note, "velocity").unwrap_or(1.0);
                let vel = if velocity <= 1.5 {
                    (velocity * 127.0).round()
                } else {
                    velocity.round()
                };
                region.notes.push(Note {
                    start: time,
                    len: duration,
                    pitch: (key.round() as i32).clamp(0, 127) as u8,
                    vel: (vel as i32).clamp(1, 127) as u8,
                    ..Note::default()
                });
            }
            if let Some(file) = clip
                .children()
                .find(|n| n.has_tag_name("File"))
                .and_then(|n| n.attribute("path"))
            {
                let file = PathBuf::from(file);
                let file = if file.is_absolute() {
                    file
                } else {
                    dir.join(file)
                };
                match AudioFile::open(&file) {
                    Ok(open) => {
                        region.audio = Some(crate::import::audio_region(open, ctx));
                    }
                    Err(error) => {
                        tracing::warn!("dawproject audio {}: {error}", file.display());
                    }
                }
            }
            p.tracks[index].regions.push(region);
        }
    }
    if p.tracks.is_empty() {
        return Err("the project has no tracks".to_string());
    }
    p.selected_track = 0;
    Ok(p)
}

fn child_text<'a, 'input>(node: roxmltree::Node<'a, 'input>, name: &str) -> Option<&'a str> {
    node.children()
        .find(|n| n.has_tag_name(name))
        .and_then(|n| n.text())
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn number(node: roxmltree::Node<'_, '_>, name: &str) -> Option<f32> {
    node.attribute(name)?.trim().parse::<f32>().ok()
}

fn parse_color(text: &str) -> Option<egui::Color32> {
    let hex = text.trim().strip_prefix('#')?;
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some(egui::Color32::from_rgb(r, g, b))
}

fn linear_to_db(value: f32) -> f32 {
    if value <= 1e-6 {
        -120.0
    } else {
        20.0 * value.log10()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Note;

    fn demo() -> Project {
        let mut p = Project::empty();
        p.name = "Song".into();
        p.tempo = 128.0;
        p.sig = (7, 8);
        p.tracks.clear();
        let ti = p.add_track(TrackKind::Instrument);
        p.tracks[ti].name = "Keys <&>".into();
        p.tracks[ti].volume_db = -6.0;
        p.tracks[ti].pan = 0.25;
        let mut region = Region::new_midi("Verse", 2.0, 4.0);
        region.notes.push(Note {
            start: 0.5,
            len: 1.0,
            pitch: 64,
            vel: 100,
            ..Note::default()
        });
        region.notes.push(Note {
            start: 2.0,
            len: 0.25,
            pitch: 67,
            vel: 55,
            ..Note::default()
        });
        p.tracks[ti].regions.push(region);
        p.tracks[ti].auto.volume.push(AutoPoint::new(0.0, -3.0));
        p.tracks[ti].auto.volume.push(AutoPoint::new(4.0, -12.0));
        p
    }

    #[test]
    fn the_document_holds_the_tracks_clips_notes_tempo_and_levels() {
        let xml = project_xml(&demo());
        assert!(xml.contains("<Tempo unit=\"bpm\" value=\"128.000000\"/>"));
        assert!(xml.contains("<TimeSignature numerator=\"7\" denominator=\"8\"/>"));
        assert!(xml.contains("Keys &lt;&amp;&gt;"));
        assert!(xml.contains(
            "<Note time=\"0.500000\" duration=\"1.000000\" key=\"64\" velocity=\"0.7874\"/>"
        ));
        assert!(xml.contains("<AutomationParameter id=\"volume\" unit=\"linear\">"));
    }

    #[test]
    fn a_saved_project_reads_back_with_its_timing_and_notes() {
        let p = demo();
        let ctx = egui::Context::default();
        let q = import_xml(&project_xml(&p), Path::new("/tmp/song.dawproject"), &ctx).unwrap();
        assert_eq!(q.name, "song");
        assert_eq!(q.tempo, 128.0);
        assert_eq!(q.sig, (7, 8));
        assert_eq!(q.tracks.len(), 1);
        let t = &q.tracks[0];
        assert_eq!(t.name, "Keys <&>");
        assert!((t.volume_db - -6.0).abs() < 1e-4);
        assert!((t.pan - 0.25).abs() < 1e-4);
        assert_eq!(t.regions.len(), 1);
        let r = &t.regions[0];
        assert_eq!(r.name, "Verse");
        assert!((q.region_start_beats(r) - q.bar_to_beats(1.0)).abs() < 1e-6);
        assert_eq!(r.notes.len(), 2);
        assert_eq!(r.notes[0].pitch, 64);
        assert_eq!(r.notes[0].vel, 100);
        assert!((r.notes[1].start - 2.0).abs() < 1e-6);
        assert_eq!(t.auto.volume.len(), 2);
        assert!((t.auto.volume[1].value - -12.0).abs() < 1e-3);
    }

    #[test]
    fn the_zip_holds_project_xml() {
        let dir = std::env::temp_dir().join("douri-dawproject-test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("song.dawproject");
        export(&demo(), &path).unwrap();
        let mut zip = ZipArchive::new(std::fs::File::open(&path).unwrap()).unwrap();
        let mut xml = String::new();
        zip.by_name("project.xml")
            .unwrap()
            .read_to_string(&mut xml)
            .unwrap();
        assert!(xml.contains("<Project version=\"1.0\">"));
        let p = import(&path, &egui::Context::default()).unwrap();
        assert_eq!(p.tracks[0].regions[0].notes.len(), 2);
        std::fs::remove_dir_all(dir).ok();
    }
}
