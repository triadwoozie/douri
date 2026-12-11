//! Original readers for binary waveform programs. Format tables:
//! git-moss/ConvertWithMoss, documentation/design (LGPL-3.0).

use super::{riff::*, Loader};
use prowave_engine::sampler::{LoopMode, Zone, MAX_ZONES};
use std::path::Path;

pub(super) fn zones(path: &Path, akp: bool) -> Result<Vec<Zone>, String> {
    let data = read_bounded(path, 16 << 20)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    let mut loader = Loader::new();
    let zones = if akp {
        keygroups(&data, dir, &mut loader)?
    } else {
        pads(&data, dir, &mut loader)?
    };
    if zones.is_empty() {
        return Err("program has no playable layers".into());
    }
    Ok(zones)
}

fn gain(value: u8) -> f32 {
    20.0 * (f32::from(value.min(100)) / 100.0).max(0.001).log10()
}

fn signed(value: u8) -> f32 {
    f32::from(value as i8)
}

fn named_zone(
    dir: &Path,
    name: &[u8],
    loader: &mut Loader,
) -> Result<(Zone, Option<[u8; 60]>), String> {
    let name = std::str::from_utf8(name)
        .map_err(|_| "invalid program sample name")?
        .trim();
    let path =
        sample_by_name(dir, name).ok_or_else(|| format!("missing program sample: {name}"))?;
    let sample = loader
        .get(&path)
        .ok_or_else(|| format!("cannot load program sample: {name}"))?;
    let meta = wave_sampler(&path)?;
    let mut zone = Zone::new(sample);
    if let Some(meta) = meta {
        zone.root_key = u32_at(&meta, 12)?.min(127) as u8;
        zone.tune_cents = u32_at(&meta, 16)? as f32 * (100.0 / 4_294_967_296.0);
    }
    Ok((zone, meta))
}

fn append(zones: &mut Vec<Zone>, zone: Zone) -> Result<(), String> {
    if zones.len() >= MAX_ZONES {
        return Err("program exceeds the sampler zone limit".into());
    }
    if zone.key_low > zone.key_high
        || zone.key_high > 127
        || zone.vel_low > zone.vel_high
        || zone.vel_high > 127
    {
        return Err("invalid key or velocity range in program".into());
    }
    zones.push(zone);
    Ok(())
}

fn set_loop(zone: &mut Zone, meta: Option<[u8; 60]>, mode: u8) -> Result<(), String> {
    zone.loop_mode = match mode {
        0 => LoopMode::NoLoop,
        1 => LoopMode::OneShot,
        2..=4 | 6 => {
            let Some(meta) = meta.filter(|m| m[28..32] != [0; 4]) else {
                return Ok(());
            };
            if u32_at(&meta, 28)? != 1 || u32_at(&meta, 40)? != 0 {
                return Err("only a single forward WAV sample loop is supported".into());
            }
            let start = u32_at(&meta, 44)? as usize;
            let end = (u32_at(&meta, 48)? as usize)
                .checked_add(1)
                .ok_or("sample loop overflow")?;
            if start >= end || end > zone.end {
                return Err("WAV sample loop is outside the audio".into());
            }
            zone.loop_start = start;
            zone.loop_end = end;
            if mode == 3 {
                LoopMode::Sustain
            } else {
                LoopMode::Continuous
            }
        }
        _ => return Err(format!("unsupported program playback mode {mode}")),
    };
    Ok(())
}

fn keygroups(data: &[u8], dir: &Path, loader: &mut Loader) -> Result<Vec<Zone>, String> {
    let data = body(data, b"APRG", true)?;
    let prg = find(data, b"prg ")?
        .and_then(|p| p.get(2))
        .copied()
        .ok_or("missing program header")?;
    let program_tune = find(data, b"tune")?
        .and_then(|p| p.get(1..3))
        .map_or(0.0, |t| 100.0 * signed(t[0]) + signed(t[1]));
    let mut count = 0;
    let mut zones = Vec::new();
    for item in chunks(data) {
        let item = item?;
        if item.id != *b"kgrp" {
            continue;
        }
        count += 1;
        let loc = find(item.data, b"kloc")?
            .filter(|l| l.len() >= 16)
            .ok_or("missing keygroup range")?;
        for sub in chunks(item.data) {
            let sub = sub?;
            if sub.id != *b"zone" {
                continue;
            }
            let z = sub.data;
            if z.len() < 46 || z[1] > 20 || !(1..=3).contains(&z[0]) {
                return Err("invalid program zone record".into());
            }
            if z[1] == 0 {
                continue;
            }
            let (mut zone, meta) = named_zone(dir, &z[2..2 + usize::from(z[1])], loader)?;
            (zone.key_low, zone.key_high) = (loc[4], loc[5]);
            (zone.vel_low, zone.vel_high) = (z[34], z[35]);
            zone.pitch_track = z[43] != 0;
            zone.tune_cents += program_tune
                + 100.0 * (signed(loc[6]) + signed(z[37]))
                + signed(loc[7])
                + signed(z[36]);
            zone.pan = (signed(z[39]) / 50.0).clamp(-1.0, 1.0);
            zone.volume_db = signed(z[42]).clamp(-60.0, 12.0);
            zone.group = u32::from(loc[14]);
            zone.off_by = zone.group;
            set_loop(&mut zone, meta, z[40])?;
            append(&mut zones, zone)?;
        }
    }
    if count != usize::from(prg) {
        return Err("program keygroup count does not match its header".into());
    }
    Ok(zones)
}

fn pads(data: &[u8], dir: &Path, loader: &mut Loader) -> Result<Vec<Zone>, String> {
    if data.len() != 0x2a04
        || u16_at(data, 0)? != 0x2a04
        || !matches!(&data[4..20], b"MPC1000 PGM 1.00" | b"MPC1000 PGM 1.01")
    {
        return Err("expected a 64-pad program in the 1.00 or 1.01 layout".into());
    }
    let mut zones = Vec::new();
    for (pad, &note) in data[24..0x2918]
        .chunks_exact(164)
        .zip(&data[0x2918..0x2958])
    {
        for layer in pad[..96].chunks_exact(24) {
            let name = layer[..16].split(|&b| b == 0).next().unwrap_or_default();
            if name.is_empty() || layer[17] == 0 || pad[0x8f] == 0 {
                continue;
            }
            let (mut zone, meta) = named_zone(dir, name, loader)?;
            (zone.key_low, zone.key_high) = (note, note);
            (zone.vel_low, zone.vel_high) = (layer[18], layer[19]);
            zone.pitch_track = false;
            zone.tune_cents += f32::from(i16_at(layer, 20)?);
            zone.volume_db = gain(layer[17]) + gain(pad[0x8f]);
            zone.pan = (f32::from(pad[0x90]) / 50.0 - 1.0).clamp(-1.0, 1.0);
            zone.group = u32::from(pad[0x63]);
            zone.off_by = zone.group;
            match layer[22] {
                0 => zone.loop_mode = LoopMode::OneShot,
                1 => set_loop(&mut zone, meta, 4)?,
                _ => return Err("unknown pad playback mode".into()),
            }
            append(&mut zones, zone)?;
        }
    }
    Ok(zones)
}
