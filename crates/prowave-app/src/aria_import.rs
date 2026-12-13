//! Converts sequence files to an editable Aria region, without importing executable settings.
//!
//! `.ust` / `.ustx` parsing and export follow `stakira/OpenUtau` (MIT) and
//! `cadencii/cadencii` (kbinani, GPL-3.0).

use crate::aria_voice::{decode_text, read_metadata};
use prowave_engine::{TempoCurve, TempoEvent, TempoMap};
use prowave_project::aria::{NoteData, Parameter, Phonemizer, Point, Shape, Tempo, Vibrato};
use serde::Deserialize;
use std::collections::BTreeMap;
use std::path::Path;

const PPQ: f64 = 480.0;
const MAX_NOTES: usize = 16_384;

#[derive(Debug)]
pub struct Sequence {
    pub notes: Vec<SequenceNote>,
    pub tempos: Vec<Tempo>,
    pub length: f64,
    pub phonemizer: Option<Phonemizer>,
}

#[derive(Debug)]
pub struct SequenceNote {
    pub start: f64,
    pub end: f64,
    pub pitch: u8,
    pub velocity: u8,
    pub lyric: String,
    pub alias: String,
    pub data: NoteData,
}

impl Sequence {
    fn new() -> Self {
        Self {
            notes: Vec::new(),
            tempos: Vec::new(),
            length: 0.0,
            phonemizer: None,
        }
    }

    pub fn map(&self) -> TempoMap {
        TempoMap::new(
            self.tempos
                .iter()
                .map(|t| TempoEvent {
                    beat: t.beat,
                    bpm: t.bpm as f32,
                    curve: TempoCurve::Step,
                })
                .collect(),
            Vec::new(),
        )
    }

    fn tempo(&mut self, beat: f64, bpm: f64) -> Result<(), String> {
        if !(1.0..=1000.0).contains(&bpm) || !beat.is_finite() || beat < 0.0 {
            return Err(format!("invalid sequence tempo {bpm} at beat {beat}"));
        }
        self.tempos.push(Tempo { beat, bpm });
        Ok(())
    }

    fn finish(&mut self, initial: f64) -> Result<(), String> {
        if self.notes.is_empty() {
            return Err("the sequence contains no sung notes".into());
        }
        if self.notes.len() > MAX_NOTES {
            return Err(format!("the sequence has more than {MAX_NOTES} notes"));
        }
        self.notes.sort_by(|a, b| a.start.total_cmp(&b.start));
        self.tempos.sort_by(|a, b| a.beat.total_cmp(&b.beat));
        self.tempos.dedup_by(|a, b| {
            if a.beat == b.beat {
                *b = *a;
                true
            } else {
                false
            }
        });
        if !self.tempos.first().is_some_and(|t| t.beat == 0.0) {
            if !(1.0..=1000.0).contains(&initial) {
                return Err(format!("invalid initial tempo {initial}"));
            }
            self.tempos.insert(
                0,
                Tempo {
                    beat: 0.0,
                    bpm: initial,
                },
            );
        }
        Ok(())
    }
}

pub fn is_sequence(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ust") || ext.eq_ignore_ascii_case("ustx"))
}

pub fn load(path: &Path) -> Result<Sequence, String> {
    let bytes = read_metadata(path)?;
    if path
        .extension()
        .is_some_and(|e| e.eq_ignore_ascii_case("ustx"))
    {
        let text = decode_text(path, &bytes, Some(encoding_rs::UTF_8))?;
        ustx(&text)
    } else {
        let text = decode_text(path, &bytes, None)?;
        ust(&text)
    }
    .map_err(|e| format!("{}: {e}", path.display()))
}

fn lyric_and_alias(text: &str) -> (String, String) {
    let text = text.trim();
    if let Some((lyric, alias)) = text.strip_suffix(']').and_then(|s| s.rsplit_once('[')) {
        (lyric.trim().into(), alias.trim().into())
    } else {
        (text.into(), String::new())
    }
}

type Fields<'a> = BTreeMap<&'a str, &'a str>;

fn ust(text: &str) -> Result<Sequence, String> {
    let mut result = Sequence::new();
    let mut initial = 120.0;
    let mut cursor = 0.0;
    let mut starts_at = 0.0;
    let mut pending_pitch = Vec::new();
    for block in text.split("[#").skip(1) {
        let Some((section, body)) = block.split_once(']') else {
            return Err("unterminated UST section".into());
        };
        let fields: Fields<'_> = body
            .lines()
            .filter_map(|line| line.split_once('='))
            .map(|(key, value)| (key.trim(), value.trim()))
            .collect();
        if section == "SETTING" {
            if let Some(value) = fields.get("Tempo") {
                initial = value.parse().map_err(|_| "invalid UST setting Tempo")?;
            }
            continue;
        }
        if section.eq_ignore_ascii_case("TRACKEND") {
            break;
        }
        if section.parse::<u32>().is_err() {
            continue;
        }
        let ticks = |key: &str| -> Result<Option<u32>, String> {
            fields
                .get(key)
                .map(|v| {
                    v.parse()
                        .map_err(|_| format!("UST note {section}: invalid {key}"))
                })
                .transpose()
        };
        let n = ticks("Duration")?
            .or(ticks("Length")?)
            .filter(|&n| n > 0)
            .ok_or_else(|| format!("UST note {section}: missing note length"))?;
        starts_at = ticks("Delta")?.map_or(cursor, |d| starts_at + f64::from(d) / PPQ);
        let end = starts_at + f64::from(n) / PPQ;
        cursor = end;
        result.length = result.length.max(end);
        if let Some(value) = fields.get("Tempo") {
            let bpm = value
                .parse()
                .map_err(|_| format!("UST note {section}: invalid Tempo"))?;
            result.tempo(starts_at, bpm)?;
        }
        let text = fields.get("Lyric").copied().unwrap_or_default();
        if text.eq_ignore_ascii_case("R") {
            continue;
        }
        let pitch = ticks("NoteNum")?
            .filter(|&value| value <= 127)
            .ok_or_else(|| format!("UST note {section}: expected a MIDI note number"))?
            as u8;
        let (lyric, alias) = lyric_and_alias(text);
        let mut data = NoteData {
            consonant_velocity: number(&fields, "Velocity"),
            modulation: number(&fields, "Modulation"),
            preutterance: number(&fields, "PreUtterance"),
            overlap: number(&fields, "VoiceOverlap"),
            ..NoteData::default()
        };
        data.expressions[0] = number(&fields, "Intensity");
        if let Some(flags) = fields.get("Flags") {
            data.expressions[1] = ust_flag(flags, 'B');
            data.expressions[2] = ust_flag(flags, 'g');
        }
        if let Some(vbr) = fields.get("VBR") {
            let mut values = numbers(vbr);
            let mut vibrato = Vibrato::default();
            for field in [
                &mut vibrato.length,
                &mut vibrato.period,
                &mut vibrato.depth,
                &mut vibrato.fade_in,
                &mut vibrato.fade_out,
                &mut vibrato.phase,
                &mut vibrato.drift,
            ] {
                if let Some(Some(n)) = values.next() {
                    *field = n;
                }
            }
            data.vibrato = vibrato;
        }
        pending_pitch.push(mode2(&fields));
        result.notes.push(SequenceNote {
            start: starts_at,
            end,
            pitch,
            velocity: 100,
            lyric,
            alias,
            data,
        });
    }
    result.finish(initial)?;
    let map = result.map();
    for (note, points) in result.notes.iter_mut().zip(pending_pitch) {
        add_pitch(note, &map, points);
    }
    Ok(result)
}

fn number(fields: &Fields<'_>, key: &str) -> Option<f32> {
    fields
        .get(key)?
        .parse::<f32>()
        .ok()
        .filter(|v| v.is_finite())
}

fn numbers(text: &str) -> impl Iterator<Item = Option<f32>> + '_ {
    text.split([',', ';'])
        .map(|s| s.trim().parse::<f32>().ok().filter(|v| v.is_finite()))
}

fn ust_flag(flags: &str, flag: char) -> Option<f32> {
    let (_, value) = flags.rsplit_once(flag)?;
    let end = value
        .find(|c: char| !c.is_ascii_digit() && c != '-')
        .unwrap_or(value.len());
    value[..end].parse::<f32>().ok().filter(|f| f.is_finite())
}

#[derive(Deserialize)]
struct PitchPoint {
    x: f32,
    y: f32,
    #[serde(default)]
    shape: Shape,
}

fn mode2(fields: &Fields<'_>) -> Vec<PitchPoint> {
    let Some(pbs) = fields.get("PBS") else {
        return Vec::new();
    };
    let mut first = numbers(pbs);
    let mut x = first.next().flatten().unwrap_or_default();
    let mut points = vec![PitchPoint {
        x,
        y: first.next().flatten().unwrap_or_default(),
        shape: Shape::EaseInOut,
    }];
    let mut heights = fields.get("PBY").into_iter().flat_map(|s| numbers(s));
    let widths = fields.get("PBW").into_iter().flat_map(|s| numbers(s));
    let mut shapes = fields.get("PBM").into_iter().flat_map(|s| s.split(','));
    for width in widths {
        if let Some(previous) = points.last_mut() {
            previous.shape = match shapes.next().map(str::trim) {
                Some("s") => Shape::Linear,
                Some("r") => Shape::EaseIn,
                Some("j") => Shape::EaseOut,
                _ => Shape::EaseInOut,
            };
        }
        x += width.unwrap_or_default();
        points.push(PitchPoint {
            x,
            y: heights.next().flatten().unwrap_or_default(),
            shape: Shape::Linear,
        });
    }
    points
}

fn add_pitch(note: &mut SequenceNote, map: &TempoMap, points: Vec<PitchPoint>) {
    let seconds = (map.seconds_at(note.end) - map.seconds_at(note.start)) as f32;
    note.data.curves[Parameter::PitchBend as usize].extend(points.into_iter().map(|p| Point {
        at: p.x / (1000.0 * seconds),
        value: p.y * 10.0,
        shape: p.shape,
    }));
    note.data.normalize();
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Ustx {
    resolution: Option<u32>,
    bpm: Option<f64>,
    tempos: Vec<UstxTempo>,
    tracks: Vec<UstxTrack>,
    voice_parts: Vec<UstxPart>,
}

#[derive(Deserialize)]
struct UstxTempo {
    position: u32,
    bpm: f64,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UstxTrack {
    phonemizer: String,
    voice_color_names: Vec<String>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UstxPart {
    position: u32,
    duration: u32,
    track_no: usize,
    notes: Vec<UstxNote>,
    curves: Vec<UstxCurve>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UstxNote {
    position: u32,
    duration: u32,
    tone: u8,
    lyric: String,
    tuning: f32,
    pitch: UstxPitch,
    vibrato: Vibrato,
    phoneme_expressions: Vec<UstxExpression>,
    phoneme_overrides: Vec<UstxOverride>,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct UstxPitch {
    data: Vec<PitchPoint>,
}

#[derive(Deserialize)]
struct UstxExpression {
    index: Option<usize>,
    abbr: String,
    value: f32,
}

#[derive(Deserialize)]
struct UstxOverride {
    index: Option<usize>,
    phoneme: Option<String>,
}

#[derive(Deserialize)]
struct UstxCurve {
    abbr: String,
    xs: Vec<u32>,
    ys: Vec<f32>,
}

fn source_parameter(abbr: &str) -> Option<Parameter> {
    match abbr.to_ascii_lowercase().as_str() {
        "exp" | "vol" | "dyn" => Some(Parameter::Expression),
        "air" | "bre" | "brec" => Some(Parameter::Air),
        "cha" | "gen" | "genc" => Some(Parameter::Character),
        "atk" => Some(Parameter::Attack),
        "pitd" => Some(Parameter::PitchBend),
        _ => None,
    }
}

fn source_value(abbr: &str, value: f32) -> f32 {
    if abbr.eq_ignore_ascii_case("dyn") {
        100.0 * 10_f32.powf(value / 200.0)
    } else {
        value
    }
}

fn ustx(text: &str) -> Result<Sequence, String> {
    let doc: Ustx = serde_saphyr::from_str(text).map_err(|e| e.to_string())?;
    let ppq = f64::from(doc.resolution.unwrap_or(PPQ as u32));
    if ppq <= 0.0 {
        return Err("USTX resolution must be positive".into());
    }
    let tracks = doc.voice_parts.iter().filter(|part| !part.notes.is_empty());
    let track_no = tracks
        .clone()
        .next()
        .ok_or("USTX contains no voice parts")?
        .track_no;
    if tracks.into_iter().any(|p| p.track_no != track_no) {
        return Err(
            "select a USTX with one vocal track when importing into a single region".into(),
        );
    }
    let mut seq = Sequence::new();
    for t in doc.tempos {
        seq.tempo(f64::from(t.position) / ppq, t.bpm)?;
    }
    if !seq.tempos.iter().any(|t| t.beat == 0.0) {
        seq.tempo(0.0, doc.bpm.unwrap_or(120.0))?;
    }
    let track = doc.tracks.get(track_no);
    if let Some(track) = track {
        let id = track.phonemizer.to_ascii_lowercase();
        seq.phonemizer = [
            ("japanesevcv", Phonemizer::JaVcv),
            ("japanesecvvc", Phonemizer::JaCvvc),
            ("arpasing", Phonemizer::EnArpasing),
        ]
        .into_iter()
        .find_map(|(key, mode)| id.contains(key).then_some(mode));
    }
    let map = seq.map();
    for part in doc.voice_parts {
        let origin = f64::from(part.position);
        seq.length = seq.length.max((origin + f64::from(part.duration)) / ppq);
        for source in part.notes {
            let start = (origin + f64::from(source.position)) / ppq;
            let end = start + f64::from(source.duration) / ppq;
            if source.duration == 0 || source.tone > 127 {
                return Err(format!("invalid USTX note at tick {}", source.position));
            }
            seq.length = seq.length.max(end);
            let (lyric, mut alias) = lyric_and_alias(&source.lyric);
            if let Some(override_alias) = source
                .phoneme_overrides
                .into_iter()
                .filter(|o| o.index.unwrap_or_default() == 0)
                .find_map(|o| o.phoneme.filter(|a| !a.is_empty()))
            {
                alias = override_alias;
            }
            let mut data = NoteData {
                vibrato: source.vibrato,
                tuning: source.tuning,
                ..NoteData::default()
            };
            for expression in source.phoneme_expressions {
                if expression.index.unwrap_or_default() != 0 || !expression.value.is_finite() {
                    continue;
                }
                let value = expression.value;
                match expression.abbr.as_str() {
                    "vel" => data.consonant_velocity = Some(value),
                    "mod" => data.modulation = Some(value),
                    "pre" => data.preutterance = Some(value),
                    "ovl" => data.overlap = Some(value),
                    "clr" => {
                        data.voice_color = track
                            .and_then(|t| t.voice_color_names.get(value.max(0.0) as usize))
                            .cloned();
                    }
                    abbr => {
                        if let Some(i) =
                            source_parameter(abbr).and_then(Parameter::expression_index)
                        {
                            data.expressions[i] = Some(source_value(abbr, value));
                        }
                    }
                }
            }
            let mut note = SequenceNote {
                start,
                end,
                pitch: source.tone,
                velocity: 100,
                lyric,
                alias,
                data,
            };
            add_pitch(&mut note, &map, source.pitch.data);
            for curve in &part.curves {
                apply_curve(&mut note, &map, origin, ppq, curve);
            }
            note.data.normalize();
            seq.notes.push(note);
        }
    }
    seq.finish(120.0)?;
    Ok(seq)
}

fn apply_curve(note: &mut SequenceNote, map: &TempoMap, origin: f64, ppq: f64, curve: &UstxCurve) {
    let Some(parameter) = source_parameter(&curve.abbr) else {
        return;
    };
    let from = map.seconds_at(note.start);
    let span = map.seconds_at(note.end) - from;
    let value = |y| source_value(&curve.abbr, y);
    let lo = (note.start * ppq - origin).round() as u32;
    let hi = (note.end * ppq - origin).round() as u32;
    let source = curve.xs.iter().copied().zip(curve.ys.iter().copied());
    let interpolate = |tick: u32| -> Option<f32> {
        let i = curve.xs.partition_point(|&x| x < tick);
        match (
            i.checked_sub(1)
                .and_then(|i| curve.xs.get(i).zip(curve.ys.get(i))),
            curve.xs.get(i).zip(curve.ys.get(i)),
        ) {
            (Some((&a, &x)), Some((&b, &y))) if a != b => {
                Some(value(x + (y - x) * ((tick - a) as f32 / (b - a) as f32)))
            }
            (Some((_, &v)), _) | (_, Some((_, &v))) => Some(value(v)),
            _ => None,
        }
    };
    let mut base = NoteData::default();
    let index = parameter as usize;
    if parameter == Parameter::PitchBend {
        base.curves[index] = std::mem::take(&mut note.data.curves[index]);
        note.data.curves[index].extend(base.curves[index].iter().map(|p| {
            let beat = map.beat_at(from + f64::from(p.at) * span);
            let delta = interpolate((beat * ppq - origin).round() as u32).unwrap_or(0.0);
            Point {
                value: p.value + delta,
                ..*p
            }
        }));
    }
    let update = |tick: u32, v: f32| Point {
        at: ((map.seconds_at((origin + f64::from(tick)) / ppq) - from) / span) as f32,
        value: v,
        shape: Shape::Linear,
    };
    let lo_idx = curve.xs.partition_point(|&x| x <= lo);
    let hi_idx = curve.xs.partition_point(|&x| x < hi);
    let samples = source
        .skip(lo_idx)
        .take(hi_idx.saturating_sub(lo_idx))
        .map(|(x, y)| (x, value(y)));
    for (tick, v) in interpolate(lo)
        .map(|v| (lo, v))
        .into_iter()
        .chain(samples)
        .chain(interpolate(hi).map(|v| (hi, v)))
    {
        let mut point = update(tick, v);
        if parameter == Parameter::PitchBend {
            point.value += base.value(parameter, point.at, 0.0);
        }
        note.data.curves[index].push(point);
    }
}

/// The project's tempo changes inside a region, as beats from the region start.
fn local_tempos(p: &crate::model::Project, region: &crate::model::Region) -> Vec<(f64, f32)> {
    let origin = p.region_start_beats(region);
    let len = p.region_len_beats(region);
    let mut points: Vec<(f64, f32)> = p
        .tempo_points()
        .into_iter()
        .filter_map(|t| {
            let local = t.beat - origin;
            (local >= 0.0 && local <= len).then_some((local, t.bpm))
        })
        .collect();
    let at_origin = p.tempo_map().tempo_at(origin);
    match points.first_mut() {
        Some(first) if first.0 == 0.0 => first.1 = at_origin,
        Some(_) => points.insert(0, (0.0, at_origin)),
        None => points.push((0.0, at_origin)),
    }
    points
}

/// Exports an Aria region as a standard UTAU `.ust` sequence (480 TPQN).
pub fn export_ust(p: &crate::model::Project, ti: usize, ri: usize) -> Result<String, String> {
    use std::fmt::Write as _;
    let track = p.tracks.get(ti).ok_or("track out of range")?;
    let region = track.regions.get(ri).ok_or("region out of range")?;
    let part = region.aria.as_ref();
    let map = p.tempo_map();
    let origin = p.region_start_beats(region);
    let seconds = |beat: f64| map.seconds_at(origin + beat) - map.seconds_at(origin);
    let tempos = local_tempos(p, region);
    let mut out = String::new();
    let _ = writeln!(out, "[#SETTING]");
    let _ = writeln!(out, "Tempo={:.2}", tempos[0].1);
    let _ = writeln!(out, "Tracks=1");
    let _ = writeln!(out, "ProjectName={}", region.name);
    let mut notes = region.notes.clone();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    let mut cursor_ticks = 0i64;
    let mut idx = 0usize;
    for note in &notes {
        let start_ticks = (f64::from(note.start) * 480.0).round().max(0.0) as i64;
        if start_ticks > cursor_ticks {
            let _ = writeln!(out, "[#{idx:04}]");
            let _ = writeln!(out, "Length={}", start_ticks - cursor_ticks);
            let _ = writeln!(out, "Lyric=R");
            let _ = writeln!(out, "NoteNum=60");
            idx += 1;
        }
        let dur_ticks = (f64::from(note.len) * 480.0).round().max(15.0) as i64;
        let _ = writeln!(out, "[#{idx:04}]");
        let _ = writeln!(out, "Length={dur_ticks}");
        let lyric = if note.lyric.as_str().trim().is_empty() {
            "a"
        } else {
            note.lyric.as_str().trim()
        };
        let _ = writeln!(out, "Lyric={lyric}");
        let _ = writeln!(out, "NoteNum={}", note.pitch.min(127));
        if let Some((_, bpm)) = tempos
            .iter()
            .find(|(beat, _)| (f64::from(note.start) - beat).abs() < 1.0 / 960.0)
        {
            let _ = writeln!(out, "Tempo={bpm:.2}");
        }
        let data = note
            .aria_id
            .and_then(|id| part.and_then(|pt| pt.note_data.get(&id)));
        let vel = data.and_then(|d| d.consonant_velocity).unwrap_or(100.0);
        let _ = writeln!(out, "Velocity={vel:.0}");
        if let Some(pre) = data.and_then(|d| d.preutterance) {
            let _ = writeln!(out, "PreUtterance={pre:.1}");
        }
        if let Some(ovl) = data.and_then(|d| d.overlap) {
            let _ = writeln!(out, "VoiceOverlap={ovl:.1}");
        }
        if let Some(d) = data {
            let pitch = d.points(Parameter::PitchBend);
            if !pitch.is_empty() {
                let dur_ms = (seconds(f64::from(note.start + note.len))
                    - seconds(f64::from(note.start)))
                    * 1000.0;
                let pbs_x = f64::from(pitch[0].at) * dur_ms;
                let pbs_y = pitch[0].value * 0.1;
                let _ = writeln!(out, "PBS={pbs_x:.1};{pbs_y:.1}");
                if pitch.len() > 1 {
                    let pbw: Vec<String> = pitch
                        .windows(2)
                        .map(|w| format!("{:.1}", (f64::from(w[1].at - w[0].at) * dur_ms).max(1.0)))
                        .collect();
                    let pby: Vec<String> = pitch[1..]
                        .iter()
                        .map(|pt| format!("{:.1}", pt.value * 0.1))
                        .collect();
                    let _ = writeln!(out, "PBW={}", pbw.join(","));
                    let _ = writeln!(out, "PBY={}", pby.join(","));
                }
            }
            if d.vibrato.length > 0.0 {
                let v = d.vibrato;
                let _ = writeln!(
                    out,
                    "VBR={:.1},{:.1},{:.1},{:.1},{:.1},{:.1},{:.1}",
                    v.length, v.period, v.depth, v.fade_in, v.fade_out, v.phase, v.drift
                );
            }
        }
        cursor_ticks = start_ticks + dur_ticks;
        idx += 1;
    }
    let _ = writeln!(out, "[#TRACKEND]");
    Ok(out)
}

/// Exports an Aria region as an OpenUTAU `.ustx` YAML sequence (480 TPQN).
pub fn export_ustx(p: &crate::model::Project, ti: usize, ri: usize) -> Result<String, String> {
    use std::fmt::Write as _;
    let track = p.tracks.get(ti).ok_or("track out of range")?;
    let region = track.regions.get(ri).ok_or("region out of range")?;
    let part = region.aria.as_ref();
    let phonemizer = match part.map(|pt| pt.settings.phonemizer).unwrap_or_default() {
        Phonemizer::JaVcv => "JapaneseVCVPhonemizer",
        Phonemizer::JaCvvc => "JapaneseCVVCPhonemizer",
        Phonemizer::EnArpasing => "EnglishArpasingPhonemizer",
        Phonemizer::Auto => "DefaultPhonemizer",
    };
    let mut out = String::new();
    let map = p.tempo_map();
    let origin = p.region_start_beats(region);
    let seconds = |beat: f64| map.seconds_at(origin + beat) - map.seconds_at(origin);
    let tempos = local_tempos(p, region);
    let _ = writeln!(out, "name: {}", region.name);
    let _ = writeln!(out, "ustx_version: '0.6'");
    let _ = writeln!(out, "resolution: 480");
    let _ = writeln!(out, "bpm: {:.2}", tempos[0].1);
    let _ = writeln!(out, "tempos:");
    for (beat, bpm) in &tempos {
        let _ = writeln!(out, "- position: {}", (beat * 480.0).round() as i64);
        let _ = writeln!(out, "  bpm: {bpm:.2}");
    }
    let _ = writeln!(out, "time_signatures:");
    let _ = writeln!(out, "- bar_position: 0");
    let _ = writeln!(out, "  beat_per_bar: {}", p.sig.0);
    let _ = writeln!(out, "  beat_unit: {}", p.sig.1);
    let _ = writeln!(out, "tracks:");
    let _ = writeln!(out, "- phonemizer: {phonemizer}");
    if let Some(color) = part
        .map(|pt| pt.settings.voice_color.trim())
        .filter(|c| !c.is_empty())
    {
        let _ = writeln!(out, "  voice_color_names: [{color}]");
    }
    let _ = writeln!(out, "voice_parts:");
    let _ = writeln!(out, "- name: {}", region.name);
    let _ = writeln!(out, "  position: 0");
    let part_dur = (f64::from(region.len_bars) * f64::from(p.sig.0) * 480.0).round() as i64;
    let _ = writeln!(out, "  duration: {}", part_dur.max(480));
    let _ = writeln!(out, "  notes:");
    let mut notes = region.notes.clone();
    notes.sort_by(|a, b| a.start.total_cmp(&b.start));
    for note in &notes {
        let pos = (f64::from(note.start) * 480.0).round().max(0.0) as i64;
        let dur = (f64::from(note.len) * 480.0).round().max(15.0) as i64;
        let lyric = if note.lyric.as_str().trim().is_empty() {
            "a"
        } else {
            note.lyric.as_str().trim()
        };
        let _ = writeln!(out, "  - position: {pos}");
        let _ = writeln!(out, "    duration: {dur}");
        let _ = writeln!(out, "    tone: {}", note.pitch.min(127));
        let _ = writeln!(out, "    lyric: '{lyric}'");
        if let Some(d) = note
            .aria_id
            .and_then(|id| part.and_then(|pt| pt.note_data.get(&id)))
        {
            if d.tuning != 0.0 {
                let _ = writeln!(out, "    tuning: {:.1}", d.tuning);
            }
            let pitch = d.points(Parameter::PitchBend);
            if !pitch.is_empty() {
                let dur_ms = (seconds(f64::from(note.start + note.len))
                    - seconds(f64::from(note.start)))
                    * 1000.0;
                let _ = writeln!(out, "    pitch:");
                let _ = writeln!(out, "      data:");
                for pt in pitch {
                    let shape = match pt.shape {
                        prowave_project::aria::Shape::Linear => "l",
                        prowave_project::aria::Shape::EaseIn => "i",
                        prowave_project::aria::Shape::EaseOut => "o",
                        prowave_project::aria::Shape::EaseInOut => "io",
                    };
                    let _ = writeln!(
                        out,
                        "      - {{x: {:.2}, y: {:.2}, shape: {shape}}}",
                        f64::from(pt.at) * dur_ms,
                        pt.value * 0.1
                    );
                }
            }
            if d.vibrato.length > 0.0 {
                let v = d.vibrato;
                let _ = writeln!(out, "    vibrato:");
                let _ = writeln!(out, "      length: {:.1}", v.length);
                let _ = writeln!(out, "      period: {:.1}", v.period);
                let _ = writeln!(out, "      depth: {:.1}", v.depth);
                let _ = writeln!(out, "      in: {:.1}", v.fade_in);
                let _ = writeln!(out, "      out: {:.1}", v.fade_out);
                let _ = writeln!(out, "      shift: {:.1}", v.phase);
                let _ = writeln!(out, "      drift: {:.1}", v.drift);
            }
        }
        let expressions: Vec<(&str, f32)> = note
            .aria_id
            .and_then(|id| part.and_then(|pt| pt.note_data.get(&id)))
            .map(|d| {
                [
                    ("vel", d.consonant_velocity),
                    ("mod", d.modulation),
                    ("pre", d.preutterance),
                    ("ovl", d.overlap),
                    ("exp", d.expressions[0]),
                    ("air", d.expressions[1]),
                    ("cha", d.expressions[2]),
                    ("atk", d.expressions[3]),
                ]
                .into_iter()
                .filter_map(|(abbr, value)| value.map(|value| (abbr, value)))
                .collect()
            })
            .unwrap_or_default();
        if !expressions.is_empty() {
            let _ = writeln!(out, "    phoneme_expressions:");
            for (abbr, value) in expressions {
                let _ = writeln!(out, "    - {{index: 0, abbr: {abbr}, value: {value:.2}}}");
            }
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ust_rest_quantities_tempo_and_pitch_are_preserved() {
        let sequence = ust("[#SETTING]\nTempo=120\n[#0000]\nLength=480\nLyric=R\n\
             [#0001]\nLength=480\nLyric=か\nNoteNum=62\nTempo=60\n\
             PBS=-20;0\nPBW=520\nPBY=10\nVBR=60,150,25,10,10,0,0\n[#TRACKEND]\n")
        .unwrap();
        assert_eq!(sequence.notes[0].start, 1.0);
        assert!((sequence.map().seconds_at(sequence.length) - 1.5).abs() < 0.001);
        assert_eq!(sequence.notes[0].data.vibrato.length, 60.0);
        let pitch = sequence.notes[0].data.points(Parameter::PitchBend);
        assert!(pitch[0].at < 0.0);
        assert_eq!(pitch[1].value, 100.0);
    }

    #[test]
    fn ustx_keeps_part_offsets_colors_and_explicit_aliases() {
        let sequence = ustx(
            r"resolution: 480
tempos: [{position: 0, bpm: 90}]
tracks: [{phonemizer: JapaneseVCVPhonemizer, voice_color_names: [Soft]}]
voice_parts:
- position: 480
  duration: 960
  notes:
  - position: 240
    duration: 480
    tone: 65
    lyric: ka
    phoneme_overrides: [{index: 0, phoneme: 'a か'}]
    phoneme_expressions: [{index: 0, abbr: clr, value: 0}]
",
        )
        .unwrap();
        assert_eq!(sequence.notes[0].start, 1.5);
        assert_eq!(sequence.length, 3.0);
        assert_eq!(sequence.phonemizer, Some(Phonemizer::JaVcv));
        assert_eq!(sequence.notes[0].alias, "a か");
        assert_eq!(sequence.notes[0].data.voice_color.as_deref(), Some("Soft"));
    }

    #[test]
    fn ust_and_ustx_export_round_trip() {
        let mut p = crate::model::Project::empty();
        let ti = p.add_track(crate::model::TrackKind::Aria);
        let mut data = NoteData::default();
        data.vibrato.length = 55.0;
        data.preutterance = Some(30.0);
        data.overlap = Some(12.0);
        let mut part = crate::aria_voice::AriaPart::default();
        let id = part.insert_data(std::sync::Arc::new(data));
        p.tracks[ti].regions.push(crate::model::Region {
            name: "Verse".into(),
            start_bar: 1.0,
            len_bars: 2.0,
            notes: vec![crate::model::Note {
                start: 1.0,
                len: 1.0,
                pitch: 64,
                vel: 100,
                lyric: crate::lyrics::Lyric::new("か"),
                aria_id: Some(id),
                expression: Default::default(),
                ..Default::default()
            }],
            aria: Some(part),
            controls: Vec::new(),
            folder: None,
            generated: None,
            audio: None,
            missing: None,
            params: crate::model::RegionParams::default(),
        });

        let ust_text = export_ust(&p, ti, 0).unwrap();
        let seq_ust = ust(&ust_text).unwrap();
        assert_eq!(seq_ust.notes.len(), 1);
        assert_eq!(seq_ust.notes[0].lyric, "か");
        assert_eq!(seq_ust.notes[0].pitch, 64);
        assert_eq!(seq_ust.notes[0].data.vibrato.length, 55.0);

        let ustx_text = export_ustx(&p, ti, 0).unwrap();
        let seq_ustx = ustx(&ustx_text).unwrap();
        assert_eq!(seq_ustx.notes.len(), 1);
        assert_eq!(seq_ustx.notes[0].lyric, "か");
        assert_eq!(seq_ustx.notes[0].data.vibrato.length, 55.0);
    }

    #[test]
    fn sequence_exports_keep_tempo_changes_and_timing_overrides() {
        let mut p = crate::model::Project::empty();
        p.tempo = 90.0;
        p.tempo_changes.push(crate::model::TempoPoint {
            beat: 3.0,
            bpm: 150.0,
            ramp: false,
        });
        let ti = p.add_track(crate::model::TrackKind::Aria);
        let mut data = NoteData {
            preutterance: Some(28.0),
            overlap: Some(6.0),
            consonant_velocity: Some(80.0),
            ..NoteData::default()
        };
        data.expressions[1] = Some(35.0);
        let mut part = crate::aria_voice::AriaPart::default();
        let id = part.insert_data(std::sync::Arc::new(data));
        p.tracks[ti].regions.push(crate::model::Region {
            name: "Chorus".into(),
            start_bar: 1.0,
            len_bars: 2.0,
            notes: vec![
                crate::model::Note {
                    start: 0.0,
                    len: 1.5,
                    pitch: 60,
                    vel: 100,
                    lyric: crate::lyrics::Lyric::new("a"),
                    aria_id: Some(id),
                    expression: Default::default(),
                    ..Default::default()
                },
                crate::model::Note {
                    start: 3.0,
                    len: 1.0,
                    pitch: 62,
                    vel: 100,
                    lyric: crate::lyrics::Lyric::new("i"),
                    expression: Default::default(),
                    ..Default::default()
                },
            ],
            aria: Some(part),
            controls: Vec::new(),
            folder: None,
            generated: None,
            audio: None,
            missing: None,
            params: crate::model::RegionParams::default(),
        });

        let seq = ust(&export_ust(&p, ti, 0).unwrap()).unwrap();
        assert_eq!(seq.tempos[0].bpm, 90.0);
        assert!(seq.tempos.iter().any(|t| t.beat == 3.0 && t.bpm == 150.0));
        let sung = seq
            .notes
            .iter()
            .find(|n| n.lyric == "a")
            .expect("the sung note survives");
        assert_eq!(sung.data.preutterance, Some(28.0));
        assert_eq!(sung.data.overlap, Some(6.0));
        assert_eq!(sung.data.consonant_velocity, Some(80.0));

        let seq = ustx(&export_ustx(&p, ti, 0).unwrap()).unwrap();
        assert!(seq.tempos.iter().any(|t| t.beat == 3.0 && t.bpm == 150.0));
        let sung = seq
            .notes
            .iter()
            .find(|n| n.lyric == "a")
            .expect("the sung note survives");
        assert_eq!(sung.data.preutterance, Some(28.0));
        assert_eq!(sung.data.overlap, Some(6.0));
        assert_eq!(sung.data.consonant_velocity, Some(80.0));
        assert_eq!(sung.data.expressions[1], Some(35.0));
    }
}
