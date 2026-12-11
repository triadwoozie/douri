//! SoundFont 1 bank reader. Layout cross-checked against the public format notes at
//! https://github.com/turican0/AWE32Emu/blob/main/docs/re-notes/soundfont1_sbk.md.

use super::{riff::*, MAX_TOTAL_FRAMES};
use prowave_engine::sample_file::SampleData;
use prowave_engine::sampler::{LoopMode, Zone, MAX_ZONES};
use std::{collections::HashMap, path::Path, sync::Arc};

const GEN_COUNT: usize = 61;
type Generators = [Option<i16>; GEN_COUNT];

fn required<'a>(data: &'a [u8], id: &[u8; 4]) -> Result<&'a [u8], String> {
    find(data, id)?
        .ok_or_else(|| format!("missing SoundFont chunk {}", String::from_utf8_lossy(id)))
}

struct Banks<'a> {
    headers: &'a [u8],
    bags: &'a [u8],
    generators: &'a [u8],
    stride: usize,
    bag_offset: usize,
}

impl<'a> Banks<'a> {
    fn layers(
        &self,
        index: usize,
        terminal: usize,
        mut visit: impl FnMut(usize, &Generators) -> Result<(), String>,
    ) -> Result<(), String> {
        let header = |index: usize| {
            index
                .checked_mul(self.stride)
                .and_then(|v| v.checked_add(self.bag_offset))
                .ok_or_else(|| "SoundFont header offset overflow".to_owned())
        };
        let start = usize::from(u16_at(self.headers, header(index)?)?);
        let end = usize::from(u16_at(self.headers, header(index + 1)?)?);
        if start > end || end >= self.bags.len() / 4 {
            return Err("invalid SoundFont bank zone range".into());
        }
        let mut global = [None; GEN_COUNT];
        for bag in start..end {
            let first = usize::from(u16_at(self.bags, bag * 4)?) * 4;
            let next = usize::from(u16_at(self.bags, (bag + 1) * 4)?) * 4;
            let chunk = self
                .generators
                .get(first..next)
                .ok_or("invalid SoundFont generator range")?;
            let mut values = global;
            let mut target = None;
            for item in chunk.chunks_exact(4) {
                let op = usize::from(u16_at(item, 0)?);
                if op == terminal {
                    target = Some(usize::from(u16_at(item, 2)?));
                } else if let Some(slot) = values.get_mut(op) {
                    *slot = Some(i16_at(item, 2)?);
                }
            }
            if let Some(target) = target {
                visit(target, &values)?;
            } else if bag == start {
                global = values;
            } else {
                return Err("SoundFont zone has no instrument or sample index".into());
            }
        }
        Ok(())
    }
}

fn range(inst: &Generators, preset: &Generators, op: usize) -> (u8, u8) {
    let split = |g: &Generators| g[op].map_or([0, 127], i16::to_le_bytes);
    let a = split(inst);
    let b = split(preset);
    (a[0].max(b[0]), a[1].min(b[1]).min(127))
}

pub(super) fn zones(path: &Path) -> Result<Vec<Zone>, String> {
    let bytes = read_bounded(path, 128 << 20)?;
    let data = body(&bytes, b"sfbk", false)?;
    let info = list(data, b"INFO")?.ok_or("missing SoundFont INFO")?;
    let version = u16_at(required(info, b"ifil")?, 0)?;
    if version == 2 {
        return prowave_engine::SoundFontBank::load(&bytes)?.sampler_zones(None, MAX_TOTAL_FRAMES);
    }
    if version != 1 {
        return Err(format!("unsupported SoundFont bank version {version}"));
    }
    let pdta = list(data, b"pdta")?.ok_or("missing SoundFont definitions")?;
    let sdta = list(data, b"sdta")?.ok_or("missing SoundFont audio pool")?;
    let pcm = required(sdta, b"smpl")?;
    let names = find(sdta, b"snam")?
        .or(find(pdta, b"snam")?)
        .unwrap_or_default();
    let headers = required(pdta, b"shdr")?;
    let presets = Banks {
        headers: required(pdta, b"phdr")?,
        bags: required(pdta, b"pbag")?,
        generators: required(pdta, b"pgen")?,
        stride: 38,
        bag_offset: 24,
    };
    let instruments = Banks {
        headers: required(pdta, b"inst")?,
        bags: required(pdta, b"ibag")?,
        generators: required(pdta, b"igen")?,
        stride: 22,
        bag_offset: 20,
    };
    if pcm.len() % 2 != 0
        || headers.len() % 16 != 0
        || presets.headers.len() % 38 != 0
        || instruments.headers.len() % 22 != 0
    {
        return Err("invalid SoundFont 1 table sizes".into());
    }
    let headers = headers.chunks_exact(16).collect::<Vec<_>>();
    let rom = find(info, b"irom")?.is_some();
    let rom_end = if rom {
        headers
            .iter()
            .position(|record| record[..4] == [0; 4])
            .unwrap_or(headers.len())
    } else {
        0
    };
    let mut samples = HashMap::new();
    let mut loaded_frames = 0;
    for p in 0..(presets.headers.len() / 38).saturating_sub(1) {
        let mut zones = Vec::new();
        let mut missing_rom = false;
        presets.layers(p, 41, |index, pre| {
            instruments.layers(index, 53, |i, ins| {
                let key = range(ins, pre, 43);
                let vel = range(ins, pre, 44);
                if key.0 > key.1 || vel.0 > vel.1 {
                    return Ok(());
                }
                if zones.len() >= MAX_ZONES {
                    return Err("SoundFont bank preset exceeds the sampler zone limit".into());
                }
                let h = *headers
                    .get(i)
                    .ok_or("SoundFont zone refers to an absent sample")?;
                if i < rom_end || names.get(i * 20) == Some(&b'*') {
                    missing_rom = true;
                    return Ok(());
                }
                let start = u32_at(h, 0)? as usize;
                let end = u32_at(h, 4)? as usize;
                if start >= end || end > pcm.len() / 2 {
                    return Err("SoundFont 1 sample points outside its audio data".into());
                }
                let sample = if let Some(s) = samples.get(&i) {
                    Arc::clone(s)
                } else {
                    let count = end - start;
                    if count > MAX_TOTAL_FRAMES - loaded_frames {
                        return Err("SoundFont 1 samples exceed the sampler memory limit".into());
                    }
                    let frames = pcm[start * 2..end * 2]
                        .chunks_exact(2)
                        .map(|s| [f32::from(i16::from_le_bytes([s[0], s[1]])) / 32768.0; 2])
                        .collect();
                    let sample = Arc::new(SampleData::new(frames, 44_100));
                    samples.insert(i, Arc::clone(&sample));
                    loaded_frames += count;
                    sample
                };
                let sum =
                    |op: usize| f32::from(ins[op].unwrap_or(0)) + f32::from(pre[op].unwrap_or(0));
                let mut zone = Zone::new(sample);
                (zone.key_low, zone.key_high) = key;
                (zone.vel_low, zone.vel_high) = vel;
                let root = ins[58].unwrap_or(60).clamp(0, 127);
                zone.root_key = root as u8;
                zone.tune_cents = 100.0 * sum(51) + sum(52);
                if let Some(cents) = ins[55] {
                    zone.tune_cents += f32::from(root) * 100.0 - f32::from(cents);
                }
                zone.pan = (sum(17) / 500.0).clamp(-1.0, 1.0);
                zone.volume_db = [ins, pre]
                    .iter()
                    .filter_map(|g| g[48])
                    .map(|v| -0.375 * (127.0 - f32::from(v.clamp(0, 127))))
                    .sum::<f32>()
                    .max(-60.0);
                zone.attack = sum(34).clamp(0.0, 60_000.0) * 0.001;
                zone.hold = sum(35).clamp(0.0, 60_000.0) * 0.001;
                zone.decay = sum(36).clamp(0.0, 60_000.0) * 0.001;
                zone.release = sum(38).clamp(0.0, 60_000.0) * 0.001;
                zone.group = u32::from(ins[57].unwrap_or(0).max(0) as u16);
                zone.off_by = zone.group;
                if ins[54].unwrap_or(0) & 1 != 0 {
                    let lo = u32_at(h, 8)? as usize;
                    let hi = u32_at(h, 12)? as usize;
                    if lo < start || hi > end || hi <= lo {
                        return Err("SoundFont 1 loop points outside its sample".into());
                    }
                    zone.loop_mode = LoopMode::Continuous;
                    zone.loop_start = lo - start;
                    zone.loop_end = hi - start;
                }
                zones.push(zone);
                Ok(())
            })
        })?;
        if !zones.is_empty() {
            if missing_rom {
                tracing::warn!("SoundFont 1: skipped zones that require hardware ROM samples");
            }
            return Ok(zones);
        }
    }
    Err("SoundFont bank has no playable preset with embedded samples".into())
}
