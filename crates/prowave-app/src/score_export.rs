//! MusicXML export of the score (File > Export > Score as MusicXML…): every track's MIDI notes
//! as measures, with the project's time and key signatures and tempo, so another program can
//! print or edit them.
//!
//! One `<part>` per track that has notes. Notes are split at bar lines and tied across them,
//! rests fill the gaps, notes that start and end together are written as chords, and notes that
//! overlap otherwise are written in further voices. Durations are exact
//! in ticks (`divisions` per quarter note); the display-only `<type>` is left out.

use crate::model::{Project, Track};
use std::fmt::Write as _;
use std::path::Path;

/// Ticks per quarter note in the file.
const DIVISIONS: i64 = 480;

/// Writes the score of `p` to `path`. Returns the number of notes written.
pub fn export(p: &Project, path: &Path) -> Result<usize, String> {
    let (xml, notes) = score_xml(p)?;
    std::fs::write(path, xml).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(notes)
}

/// The MusicXML document for `p`, and how many notes it holds.
pub fn score_xml(p: &Project) -> Result<(String, usize), String> {
    let tracks = tracks_with_notes(p);
    let parts: Vec<Vec<(i64, i64, u8)>> = tracks.iter().map(|t| ticks(t, p)).collect();
    let notes: usize = parts.iter().map(|notes| notes.len()).sum();
    if notes == 0 {
        return Err("there are no notes to export".to_string());
    }
    let measures = measures(p, &parts);
    let mut out = String::new();
    out.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    out.push_str("<!DOCTYPE score-partwise PUBLIC \"-//Recordare//DTD MusicXML 4.0 Partwise//EN\" \"http://www.musicxml.org/dtds/partwise.dtd\">\n");
    out.push_str("<score-partwise version=\"4.0\">\n");
    let _ = writeln!(
        out,
        "  <work><work-title>{}</work-title></work>",
        xml_text(&p.name)
    );
    out.push_str("  <part-list>\n");
    for (i, track) in tracks.iter().enumerate() {
        let _ = writeln!(
            out,
            "    <score-part id=\"P{}\"><part-name>{}</part-name></score-part>",
            i + 1,
            xml_text(&track.name)
        );
    }
    out.push_str("  </part-list>\n");
    for (i, notes) in parts.iter().enumerate() {
        let _ = writeln!(out, "  <part id=\"P{}\">", i + 1);
        write_part(&mut out, p, notes, &measures);
        out.push_str("  </part>\n");
    }
    out.push_str("</score-partwise>\n");
    Ok((out, notes))
}

/// The tracks that have notes, in the order their parts are written.
fn tracks_with_notes(p: &Project) -> Vec<&Track> {
    p.tracks
        .iter()
        .filter(|t| t.regions.iter().any(|r| !r.notes.is_empty()))
        .collect()
}

/// A track's notes in project ticks: (start, end, pitch).
fn ticks(track: &Track, p: &Project) -> Vec<(i64, i64, u8)> {
    let mut notes: Vec<(i64, i64, u8)> = Vec::new();
    for region in &track.regions {
        let origin = p.region_start_beats(region);
        for note in &region.notes {
            let start = origin + f64::from(note.start);
            let end = start + f64::from(note.len);
            if !(start.is_finite() && end.is_finite()) || end <= start {
                continue;
            }
            notes.push((
                (start * DIVISIONS as f64).round() as i64,
                (end * DIVISIONS as f64).round() as i64,
                note.pitch,
            ));
        }
    }
    notes.sort_by_key(|n| (n.0, n.2));
    notes
}

/// One bar of the score.
struct Measure {
    start: i64,
    end: i64,
    num: u8,
    den: u8,
}

/// The bars covered by `parts`, from the first to the one the last note ends in.
fn measures(p: &Project, parts: &[Vec<(i64, i64, u8)>]) -> Vec<Measure> {
    let end = parts
        .iter()
        .flat_map(|notes| notes.iter().map(|n| n.1))
        .max()
        .unwrap_or(0);
    let last_bar = p
        .beats_to_bar(end as f64 / DIVISIONS as f64)
        .ceil()
        .max(1.0) as u32;
    let mut out = Vec::new();
    for bar in 0..last_bar {
        let (num, den) = p.signature_of_bar(bar);
        let start = (p.bar_to_beats(bar as f64) * DIVISIONS as f64).round() as i64;
        let len = f64::from(num) * 4.0 / f64::from(den.max(1));
        let end = start + (len * DIVISIONS as f64).round() as i64;
        out.push(Measure {
            start,
            end,
            num,
            den,
        });
    }
    out
}

/// One part: its measures, their attributes, rests, notes, chords and ties.
fn write_part(out: &mut String, p: &Project, notes: &[(i64, i64, u8)], measures: &[Measure]) {
    let mut previous_signature = (0u8, 0u8);
    for (i, measure) in measures.iter().enumerate() {
        let _ = writeln!(out, "    <measure number=\"{}\">", i + 1);
        if i == 0 {
            let _ = writeln!(
                out,
                "      <attributes><divisions>{DIVISIONS}</divisions><key><fifths>{}</fifths></key>{}</attributes>",
                crate::score::fifths(p.key),
                time_signature(measure)
            );
            let tempo = p.tempo_at(0.0);
            let _ = writeln!(
                out,
                "      <direction placement=\"above\"><direction-type><metronome><beat-unit>quarter</beat-unit><per-minute>{:.0}</per-minute></metronome></direction-type><sound tempo=\"{:.2}\"/></direction>",
                tempo, tempo
            );
        } else if (measure.num, measure.den) != previous_signature {
            let _ = writeln!(
                out,
                "      <attributes>{}</attributes>",
                time_signature(measure)
            );
        }
        previous_signature = (measure.num, measure.den);
        write_measure(out, notes, measure);
        out.push_str("    </measure>\n");
    }
}

fn time_signature(measure: &Measure) -> String {
    format!(
        "<time><beats>{}</beats><beat-type>{}</beat-type></time>",
        measure.num, measure.den
    )
}

/// A measure's contents: the notes that sound in it, split at its ends and tied, with rests
/// filling what is left.
fn write_measure(out: &mut String, notes: &[(i64, i64, u8)], measure: &Measure) {
    // The notes are in the order they start, not the order they end.
    let last = notes.partition_point(|n| n.0 < measure.end);
    let mut segments: Vec<Segment> = notes[..last]
        .iter()
        .filter(|n| n.1 > measure.start)
        .map(|&(start, end, pitch)| {
            (
                start.max(measure.start) - measure.start,
                end.min(measure.end) - measure.start,
                start,
                end,
                pitch,
            )
        })
        .collect();
    // A chord is notes that start and end together. Notes that overlap otherwise go to further
    // voices, so that none is lost.
    segments.sort_by_key(|s| (s.0, s.1, s.4));
    let length = measure.end - measure.start;
    // Each voice: how far it is filled, and its chords.
    let mut voices: Vec<(i64, Vec<&[Segment]>)> = Vec::new();
    for chord in segments.chunk_by(|a, b| (a.0, a.1) == (b.0, b.1)) {
        let (onset, end) = (chord[0].0, chord[0].1.max(chord[0].0 + 1));
        match voices.iter_mut().find(|(filled, _)| *filled <= onset) {
            Some((filled, chords)) => {
                *filled = end;
                chords.push(chord);
            }
            None => voices.push((end, vec![chord])),
        }
    }
    if voices.is_empty() {
        write_rest(out, length);
    }
    for (number, (_, chords)) in voices.iter().enumerate() {
        let voice = number + 1;
        if number > 0 {
            let _ = writeln!(
                out,
                "      <backup><duration>{length}</duration></backup>"
            );
        }
        let mut at = 0i64;
        for chord in chords {
            let onset = chord[0].0;
            if onset > at {
                skip(out, onset - at, voice);
            }
            let duration = chord[0].1.max(onset + 1) - onset;
            for (i, &(_, _, start, abs_end, pitch)) in chord.iter().enumerate() {
                write_note(
                    out,
                    pitch,
                    (voice, duration),
                    i > 0,
                    start < measure.start,
                    abs_end > measure.end,
                );
            }
            at = onset + duration;
        }
        if length > at {
            skip(out, length - at, voice);
        }
    }
}

/// (start in the measure, end in the measure, the note's own start and end, pitch)
type Segment = (i64, i64, i64, i64, u8);

/// Time without notes: a rest in the first voice, unwritten in the others.
fn skip(out: &mut String, duration: i64, voice: usize) {
    if voice == 1 {
        write_rest(out, duration);
    } else {
        let _ = writeln!(
            out,
            "      <forward><duration>{duration}</duration><voice>{voice}</voice></forward>"
        );
    }
}

fn write_rest(out: &mut String, duration: i64) {
    let _ = writeln!(
        out,
        "      <note><rest/><duration>{duration}</duration><voice>1</voice></note>"
    );
}

fn write_note(
    out: &mut String,
    pitch: u8,
    (voice, duration): (usize, i64),
    chord: bool,
    tie_stop: bool,
    tie_start: bool,
) {
    let (step, alter, octave) = pitch_name(pitch);
    let mut ties = String::new();
    if tie_stop {
        ties.push_str("<tie type=\"stop\"/>");
    }
    if tie_start {
        ties.push_str("<tie type=\"start\"/>");
    }
    let mut notations = String::new();
    if tie_stop || tie_start {
        notations.push_str("<notations>");
        if tie_stop {
            notations.push_str("<tied type=\"stop\"/>");
        }
        if tie_start {
            notations.push_str("<tied type=\"start\"/>");
        }
        notations.push_str("</notations>");
    }
    let alter = if alter == 0 {
        String::new()
    } else {
        format!("<alter>{alter}</alter>")
    };
    let _ = writeln!(
        out,
        "      <note>{chord}<pitch><step>{step}</step>{alter}<octave>{octave}</octave></pitch><duration>{duration}</duration>{ties}<voice>{voice}</voice>{notations}</note>",
        chord = if chord { "<chord/>" } else { "" },
    );
}

/// A MIDI note as a MusicXML pitch: step, alteration and octave.
fn pitch_name(pitch: u8) -> (&'static str, i8, i32) {
    const STEPS: [&str; 12] = ["C", "C", "D", "D", "E", "F", "F", "G", "G", "A", "A", "B"];
    const ALTERS: [i8; 12] = [0, 1, 0, 1, 0, 0, 1, 0, 1, 0, 1, 0];
    let pc = usize::from(pitch % 12);
    (STEPS[pc], ALTERS[pc], i32::from(pitch / 12) - 1)
}

/// Text for an XML document: the five characters that must be escaped.
fn xml_text(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Writes the score as a LilyPond file (File > Export > Score as LilyPond…). Every track with
/// notes becomes a staff; the file also holds a MIDI block so LilyPond can play it. Returns the
/// number of notes written.
pub fn export_lilypond(p: &Project, path: &Path) -> Result<usize, String> {
    let (ly, notes) = lilypond(p)?;
    std::fs::write(path, ly).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(notes)
}

/// The LilyPond document for `p`, and how many notes it holds.
pub fn lilypond(p: &Project) -> Result<(String, usize), String> {
    let tracks = tracks_with_notes(p);
    let parts: Vec<Vec<(i64, i64, u8)>> = tracks.iter().map(|t| ticks(t, p)).collect();
    let notes: usize = parts.iter().map(|n| n.len()).sum();
    if notes == 0 {
        return Err("there are no notes to export".to_string());
    }
    let mut out = String::new();
    out.push_str("\\version \"2.24.0\"\n");
    out.push_str("\\header {\n");
    let _ = writeln!(out, "  title = \"{}\"", ly_text(&p.name));
    let _ = writeln!(out, "  tagline = \"Dōri\"");
    out.push_str("}\n");
    out.push_str("\\score {\n  <<\n");
    for (i, notes) in parts.iter().enumerate() {
        let _ = writeln!(
            out,
            "    \\new Staff \\with {{ instrumentName = \"{}\" }} {{",
            ly_text(&tracks[i].name)
        );
        let _ = writeln!(out, "      \\clef treble");
        let _ = writeln!(out, "      \\time {}/{}", p.sig.0.max(1), p.sig.1.max(1));
        let _ = writeln!(out, "      \\tempo 4 = {:.0}", p.tempo_at(0.0));
        ly_notes(&mut out, notes);
        out.push_str("    }\n");
    }
    out.push_str("  >>\n  \\layout { }\n  \\midi { }\n}\n");
    Ok((out, notes))
}

fn ly_text(text: &str) -> String {
    text.replace('\\', "\\\\").replace('"', "\\\"")
}

/// A staff's notes: rests fill the gaps, notes that start together become a chord.
fn ly_notes(out: &mut String, notes: &[(i64, i64, u8)]) {
    let mut at = 0i64;
    let mut k = 0usize;
    while k < notes.len() {
        let onset = notes[k].0;
        let mut group = Vec::new();
        while k < notes.len() && notes[k].0 == onset {
            group.push(notes[k]);
            k += 1;
        }
        if onset < at {
            continue;
        }
        if onset > at {
            let _ = writeln!(out, "      r{}", ly_duration(onset - at));
            at = onset;
        }
        let length = group.iter().map(|n| n.1).max().unwrap_or(onset) - onset;
        let length = length.max(1);
        let duration = ly_duration(length);
        if group.len() == 1 {
            let _ = writeln!(out, "      {}{}", ly_pitch(group[0].2), duration);
        } else {
            out.push_str("      <");
            for (i, note) in group.iter().enumerate() {
                if i > 0 {
                    out.push(' ');
                }
                out.push_str(&ly_pitch(note.2));
            }
            let _ = writeln!(out, ">{duration}");
        }
        at += length;
    }
    // LilyPond wants the staff to end on a full bar; a bar check is enough for this export.
    let _ = writeln!(out, "      \\bar \"|.\"");
}

/// A duration token for `ticks`, rounded to the nearest note value LilyPond writes plainly.
fn ly_duration(ticks: i64) -> &'static str {
    const VALUES: [(i64, &str); 8] = [
        (1920, "1"),
        (960, "2"),
        (480, "4"),
        (240, "8"),
        (120, "16"),
        (60, "32"),
        (30, "64"),
        (15, "128"),
    ];
    VALUES
        .iter()
        .min_by_key(|(value, _)| (value - ticks).abs())
        .map_or("4", |(_, name)| *name)
}

/// A MIDI pitch in LilyPond's note names: `c'` is middle C.
fn ly_pitch(pitch: u8) -> String {
    const NAMES: [&str; 12] = [
        "c", "cis", "d", "dis", "e", "f", "fis", "g", "gis", "a", "ais", "b",
    ];
    let pc = usize::from(pitch % 12);
    // LilyPond's unmarked `c` is C3, so middle C (C4) is `c'`.
    let octave = i32::from(pitch / 12) - 1;
    let mut out = NAMES[pc].to_string();
    let shifts = octave - 3;
    if shifts > 0 {
        out.push_str(&"'".repeat(shifts as usize));
    } else {
        out.push_str(&",".repeat((-shifts) as usize));
    }
    out
}

/// Writes an ASCII guitar tab (File > Export > Guitar Tab (ASCII)…): one line per string,
/// standard tuning, notes placed by pitch. The text opens in tab readers and editors.
pub fn export_tab(p: &Project, path: &Path) -> Result<usize, String> {
    let (tab, notes) = ascii_tab(p)?;
    std::fs::write(path, tab).map_err(|e| format!("{}: {e}", path.display()))?;
    Ok(notes)
}

/// The ASCII tab for `p` and how many notes it holds.
pub fn ascii_tab(p: &Project) -> Result<(String, usize), String> {
    let tracks = tracks_with_notes(p);
    if tracks.is_empty() {
        return Err("there are no notes to export".to_string());
    }
    let mut out = String::new();
    out.push_str(&format!("{} - {}\n", p.name, "guitar tab"));
    out.push_str("Tuning: E A D G B E\n\n");
    let mut total = 0usize;
    // Highest string first, as tab is written.
    const OPEN: [u8; 6] = [64, 59, 55, 50, 45, 40];
    const NAMES: [&str; 6] = ["e", "B", "G", "D", "A", "E"];
    for track in tracks {
        let notes = ticks(track, p);
        if notes.is_empty() {
            continue;
        }
        total += notes.len();
        let _ = writeln!(out, "Track: {}", track.name);
        let end = notes.iter().map(|n| n.1).max().unwrap_or(0);
        let step = (DIVISIONS / 4).max(1);
        let columns = ((end + step - 1) / step).max(1) as usize;
        let mut rows = vec![String::new(); 6];
        for row in &mut rows {
            row.push_str("|");
        }
        for column in 0..columns {
            let from = column as i64 * step;
            let to = from + step;
            let mut cell = [None; 6];
            for &(start, _, pitch) in &notes {
                if start < from || start >= to {
                    continue;
                }
                if let Some((string, fret)) = tab_position(pitch, &OPEN) {
                    if cell[string].is_none() {
                        cell[string] = Some(fret);
                    }
                }
            }
            for (row, fret) in rows.iter_mut().zip(cell) {
                match fret {
                    Some(fret) => row.push_str(&format!("{fret:>2}-")),
                    None => row.push_str("---"),
                }
            }
        }
        for row in &mut rows {
            row.push('|');
        }
        for (name, row) in NAMES.iter().zip(rows) {
            let _ = writeln!(out, "{name}{row}");
        }
        out.push('\n');
    }
    Ok((out, total))
}

/// The string (0 is the high E) and fret for `pitch`, if it fits the neck.
fn tab_position(pitch: u8, open: &[u8; 6]) -> Option<(usize, u8)> {
    let mut best: Option<(usize, u8)> = None;
    for (string, &open_pitch) in open.iter().enumerate() {
        if pitch < open_pitch {
            continue;
        }
        let fret = pitch - open_pitch;
        if fret > 16 {
            continue;
        }
        if best.is_none_or(|(_, f)| fret < f) {
            best = Some((string, fret));
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Note, Region, RegionParams, TrackKind};

    fn note(start: f32, len: f32, pitch: u8) -> Note {
        Note {
            start,
            len,
            pitch,
            vel: 100,
            mute: false,
            lyric: crate::lyrics::Lyric::default(),
            phoneme: crate::lyrics::Lyric::NONE,
            aria_id: None,
            expression: Default::default(),
        }
    }

    /// One instrument track named Piano with a one-bar-scale region holding `notes`.
    fn with_notes(notes: Vec<Note>) -> Project {
        let mut project = Project::empty();
        project.name = "Test Song".to_string();
        project.tracks[0].name = "Piano".to_string();
        project.tracks[0].kind = TrackKind::Instrument;
        project.tracks[0].regions.push(Region {
            name: "Chorus".to_string(),
            start_bar: 1.0,
            len_bars: 4.0,
            notes,
            controls: Vec::new(),
            folder: None,
            generated: None,
            aria: None,
            audio: None,
            missing: None,
            params: RegionParams::default(),
        });
        project
    }

    fn score(project: &Project) -> String {
        score_xml(project).unwrap_or_else(|e| panic!("{e}")).0
    }

    #[test]
    fn the_score_is_musicxml_with_measures_notes_and_rests() {
        let project = with_notes(vec![note(0.0, 1.0, 60), note(1.0, 2.0, 64)]);
        let (xml, count) = score_xml(&project).unwrap_or_else(|e| panic!("{e}"));
        assert_eq!(count, 2);
        assert!(xml.starts_with("<?xml"), "{xml}");
        assert!(xml.contains("<score-partwise version=\"4.0\">"));
        assert!(xml.contains("<part-name>Piano</part-name>"));
        assert!(xml.contains("<fifths>0</fifths>"));
        assert!(xml.contains("<beats>4</beats><beat-type>4</beat-type>"));
        assert!(xml.contains("<step>C</step><octave>4</octave>"), "C4");
        assert!(xml.contains("<step>E</step><octave>4</octave>"), "E4");
        // A quarter note and a half note in 4/4 leave one beat, written as a rest.
        assert!(xml.contains("<rest/><duration>480</duration>"), "{xml}");
        assert!(xml.contains("<measure number=\"1\">"));
    }

    #[test]
    fn notes_across_a_bar_line_are_tied() {
        let project = with_notes(vec![note(3.0, 2.0, 60)]);
        let xml = score(&project);
        assert!(xml.contains("<tie type=\"start\"/>"), "{xml}");
        assert!(xml.contains("<tie type=\"stop\"/>"), "{xml}");
        assert!(xml.contains("<measure number=\"2\">"), "{xml}");
    }

    #[test]
    fn the_project_key_is_written_and_an_empty_score_is_an_error() {
        let mut project = with_notes(vec![note(0.0, 1.0, 61)]);
        project.key = "Ebmin";
        let xml = score(&project);
        assert!(xml.contains("<fifths>-6</fifths>"), "{xml}");
        assert!(xml.contains("<alter>1</alter>"), "C sharp: {xml}");
        assert!(score_xml(&Project::empty()).is_err());
    }

    #[test]
    fn lilypond_names_the_notes_with_their_octaves_and_the_tempo() {
        let mut project = with_notes(vec![
            note(0.0, 1.0, 60),
            note(1.0, 1.0, 64),
            note(2.0, 1.0, 67),
        ]);
        project.tempo = 120.0;
        let (ly, n) = lilypond(&project).unwrap();
        assert_eq!(n, 3);
        assert!(ly.contains("\\version \"2.24.0\""), "{ly}");
        assert!(ly.contains("\\time 4/4"), "{ly}");
        assert!(ly.contains("\\tempo 4 = 120"), "{ly}");
        assert!(ly.contains("c'4"), "{ly}");
        assert!(ly.contains("e'4"), "{ly}");
        assert!(ly.contains("g'4"), "{ly}");
        assert!(lilypond(&Project::empty()).is_err());
    }

    #[test]
    fn ascii_tab_places_the_notes_on_the_six_strings() {
        let project = with_notes(vec![note(0.0, 1.0, 64), note(1.0, 1.0, 45)]);
        let (tab, n) = ascii_tab(&project).unwrap();
        assert_eq!(n, 2);
        assert!(tab.contains("Tuning: E A D G B E"), "{tab}");
        // Open high E on the first string, open A on the fifth.
        assert!(
            tab.starts_with("Test Song - guitar tab\nTuning: E A D G B E\n\nTrack: Piano\ne|"),
            "{tab}"
        );
        assert!(tab.contains(" 0-"), "{tab}");
        assert!(ascii_tab(&Project::empty()).is_err());
    }

    #[test]
    fn overlapping_notes_go_to_further_voices_and_none_is_lost() {
        // A long C, an E held shorter from the same start, and a G that begins inside both.
        let project = with_notes(vec![
            note(0.0, 3.0, 60),
            note(0.0, 1.0, 64),
            note(0.5, 1.0, 67),
        ]);
        let xml = score(&project);
        assert_eq!(xml.matches("<pitch>").count(), 3, "{xml}");
        assert!(xml.contains("<voice>2</voice>") && xml.contains("<voice>3</voice>"));
        // Two returns to the start of the bar, none of them as a chord of unequal notes.
        assert_eq!(xml.matches("<backup><duration>1920</duration></backup>").count(), 2);
        assert!(!xml.contains("<chord/>"), "{xml}");
    }

    #[test]
    fn our_own_reader_gets_every_overlapping_note_back() {
        let notes = [
            (0.0, 3.0, 60),
            (0.0, 1.0, 64),
            (0.5, 1.0, 67),
            (3.5, 1.0, 72),
            (3.75, 0.25, 48),
        ];
        let project = with_notes(notes.iter().map(|n| note(n.0, n.1, n.2)).collect());
        let dir = tempfile::tempdir().unwrap_or_else(|e| panic!("{e}"));
        let path = dir.path().join("overlaps.musicxml");
        export(&project, &path).unwrap_or_else(|e| panic!("{e}"));
        let mut read = Project::empty();
        crate::score_import::import_musicxml(&mut read, &path).unwrap_or_else(|e| panic!("{e}"));
        let mut back: Vec<(f32, f32, u8)> = read
            .tracks
            .iter()
            .flat_map(|t| &t.regions)
            .flat_map(|r| {
                let origin = read.region_start_beats(r) as f32;
                r.notes.iter().map(move |n| (origin + n.start, n.len, n.pitch))
            })
            .collect();
        back.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        let mut wrote = notes.map(|n| (n.0, n.1, n.2)).to_vec();
        wrote.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.2.cmp(&b.2)));
        assert_eq!(back, wrote);
    }

    #[test]
    fn a_three_four_bar_holds_three_beats() {
        let mut project = with_notes(vec![
            note(0.0, 1.0, 60),
            note(1.0, 1.0, 62),
            note(2.0, 1.0, 64),
        ]);
        project.sig = (3, 4);
        let xml = score(&project);
        assert!(
            xml.contains("<beats>3</beats><beat-type>4</beat-type>"),
            "{xml}"
        );
        // No rest: the three quarter notes fill the bar.
        assert!(!xml.contains("<rest/>"), "{xml}");
        assert!(xml.contains("<measure number=\"1\">"));
    }
}
