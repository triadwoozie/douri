//! XPM waveform programs: format identifiers cross-checked against
//! https://github.com/git-moss/ConvertWithMoss. The reader is local and does not resolve XML DTDs.

use super::{riff, Loader};
use prowave_engine::sampler::{LoopMode, Zone, MAX_ZONES};
use roxmltree::Node;
use std::io::Read;
use std::path::{Path, PathBuf};

const MAX_XML_BYTES: u64 = 16 * 1024 * 1024;

fn child<'a, 'i>(node: Node<'a, 'i>, name: &str) -> Option<Node<'a, 'i>> {
    node.children().find(|child| child.has_tag_name(name))
}

fn text<'a>(node: Node<'a, '_>, name: &str) -> Option<&'a str> {
    child(node, name)
        .and_then(|c| c.text())
        .filter(|s| !s.trim().is_empty())
}

fn value<T: std::str::FromStr>(node: Node<'_, '_>, name: &str, default: T) -> Result<T, String> {
    text(node, name).map_or(Ok(default), |s| {
        s.trim()
            .parse()
            .map_err(|_| format!("invalid program field {name}: {s}"))
    })
}

fn safe_sample(dir: &Path, layer: Node<'_, '_>, name: &str) -> Option<PathBuf> {
    text(layer, "SampleFile")
        .and_then(|p| riff::local_sample(dir, p))
        .or_else(|| riff::sample_by_name(dir, name))
}

pub(super) fn zones(path: &Path) -> Result<Vec<Zone>, String> {
    let mut xml = String::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(MAX_XML_BYTES + 1).read_to_string(&mut xml))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    if xml.len() as u64 > MAX_XML_BYTES {
        return Err("program XML exceeds the instrument size limit".into());
    }
    let doc = roxmltree::Document::parse(xml.trim_start_matches('\u{feff}'))
        .map_err(|e| format!("{}: {e}", path.display()))?;
    let root = doc.root_element();
    let program = if root.has_tag_name("Program") {
        Some(root)
    } else {
        child(root, "Program")
    }
    .ok_or("missing program")?;
    let drums = match program.attribute("type") {
        Some("Drum") => true,
        Some("Keygroup") => false,
        _ => return Err("expected a Drum or Keygroup program".into()),
    };
    let instruments = child(program, "Instruments").ok_or("missing program instruments")?;
    let keygroups = value(program, "KeygroupNumKeygroups", usize::MAX)?;
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut pad_notes = [None; 128];
    if let Some(map) = child(program, "PadNoteMap") {
        for entry in map.children().filter(|n| n.has_tag_name("PadNote")) {
            if let Some(note) = entry
                .attribute("number")
                .and_then(|n| n.parse::<usize>().ok())
                .and_then(|n| n.checked_sub(1))
                .and_then(|n| pad_notes.get_mut(n))
            {
                *note = Some(value(entry, "Note", 36u8)?.min(127));
            }
        }
    }
    let mut loader = Loader::new();
    let mut zones = Vec::new();
    for (i, instrument) in instruments
        .children()
        .filter(|n| n.has_tag_name("Instrument"))
        .enumerate()
    {
        if !drums && i >= keygroups {
            break;
        }
        let Some(layers) = child(instrument, "Layers") else {
            continue;
        };
        for layer in layers.children().filter(|n| n.has_tag_name("Layer")) {
            let Some(name) = text(layer, "SampleName") else {
                continue;
            };
            if text(layer, "Active").is_some_and(|s| s.trim().eq_ignore_ascii_case("false")) {
                continue;
            }
            if zones.len() >= MAX_ZONES {
                return Err("program exceeds the sampler zone limit".into());
            }
            let linked = safe_sample(dir, layer, name)
                .ok_or_else(|| format!("missing program sample: {name}"))?;
            let sample = loader
                .get(&linked)
                .ok_or_else(|| format!("cannot load program sample: {}", linked.display()))?;
            let mut zone = Zone::new(sample);
            let number = instrument
                .attribute("number")
                .and_then(|n| n.parse::<usize>().ok())
                .unwrap_or(i);
            (zone.key_low, zone.key_high) = if drums {
                let mapped = pad_notes
                    .get(number)
                    .copied()
                    .flatten()
                    .unwrap_or(number.min(127) as u8);
                (mapped, mapped)
            } else {
                (
                    value(instrument, "LowNote", 0)?,
                    value(instrument, "HighNote", 127)?,
                )
            };
            zone.vel_low = value(layer, "VelStart", 0)?;
            zone.vel_high = value(layer, "VelEnd", 127)?;
            zone.root_key = value(layer, "RootNote", 61u8)?.saturating_sub(1);
            zone.pitch_track =
                text(layer, "KeyTrack").map_or(!drums, |s| s.trim().eq_ignore_ascii_case("true"));
            let coarse = value(layer, "TuneCoarse", 0.0f32)?;
            let fine = value(layer, "TuneFine", 0.0f32)?;
            let pitch = value(layer, "Pitch", coarse + fine)?;
            let pan = value(layer, "Pan", 0.5f32)?;
            if !pitch.is_finite() || !pan.is_finite() {
                return Err(format!("non-finite sample tuning or pan: {name}"));
            }
            zone.tune_cents = (pitch * 100.0).clamp(-4800.0, 4800.0);
            zone.pan = (pan * 2.0 - 1.0).clamp(-1.0, 1.0);
            let length = zone.end;
            zone.start = value(layer, "SliceStart", value(layer, "SampleStart", 0)?)?;
            zone.end = value(layer, "SliceEnd", value(layer, "SampleEnd", length)?)?.min(length);
            if zone.key_low > zone.key_high
                || zone.key_high > 127
                || zone.vel_low > zone.vel_high
                || zone.vel_high > 127
                || zone.root_key > 127
                || zone.start >= zone.end
            {
                return Err(format!(
                    "invalid key, velocity or frame range for sample {name}"
                ));
            }
            let trigger = value(instrument, "TriggerMode", 2)?;
            if trigger == 1 {
                return Err(format!(
                    "release-triggered sample layers are not supported: {name}"
                ));
            }
            let loop_kind = value(layer, "SliceLoop", 0)?;
            if loop_kind > 0 && loop_kind != 1 {
                return Err(format!(
                    "reverse or alternating sample loops are not supported: {name}"
                ));
            }
            if trigger == 0
                || text(instrument, "OneShot")
                    .is_some_and(|s| s.trim().eq_ignore_ascii_case("true"))
            {
                zone.loop_mode = LoopMode::OneShot;
            } else if loop_kind == 1 {
                zone.loop_start = value(layer, "SliceLoopStart", zone.start)?;
                zone.loop_end = value(layer, "LoopEnd", zone.end)?;
                if zone.loop_start < zone.start
                    || zone.loop_end > zone.end
                    || zone.loop_start >= zone.loop_end
                {
                    return Err(format!("invalid loop range for sample {name}"));
                }
                zone.loop_mode = LoopMode::Continuous;
            }
            zones.push(zone);
        }
    }
    if zones.is_empty() {
        return Err("program has no playable layers".into());
    }
    Ok(zones)
}
