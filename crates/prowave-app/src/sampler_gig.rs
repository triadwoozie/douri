//! GIG/DLS layouts checked against git-moss/ConvertWithMoss
//! (LGPL-3.0, documentation/design/GIGASTUDIO_GIG_FORMAT.md).

use super::{riff::*, MAX_TOTAL_FRAMES};
use prowave_engine::sample_file::SampleData;
use prowave_engine::sampler::{LoopMode, Zone, MAX_ZONES};
use std::{collections::HashMap, path::Path, sync::Arc};

struct Pool<'a> {
    table: &'a [u8],
    waves: HashMap<usize, &'a [u8]>,
    loaded: HashMap<usize, Arc<SampleData>>,
    entry_size: usize,
    frames: usize,
}

impl<'a> Pool<'a> {
    fn new(data: &'a [u8], major: u16) -> Result<Self, String> {
        let pool = find(data, b"ptbl")?.ok_or("missing wave pool table")?;
        let head = u32_at(pool, 0)? as usize;
        let count = u32_at(pool, 4)? as usize;
        let entry_size = if major >= 3 { 8 } else { 4 };
        let end = count
            .checked_mul(entry_size)
            .and_then(|n| head.checked_add(n))
            .ok_or("wave pool size overflow")?;
        let table = pool
            .get(head..end)
            .filter(|_| head >= 8)
            .ok_or("truncated wave pool table")?;
        let mut waves = HashMap::new();
        let wavepool = list(data, b"wvpl")?.ok_or("missing wave pool")?;
        for item in chunks(wavepool) {
            let item = item?;
            if let Some(wave) = item.list(b"wave") {
                if waves.len() >= 65536 {
                    return Err("GIG wave count exceeds the instrument limit".into());
                }
                waves.insert(item.offset, wave);
            }
        }
        Ok(Self {
            table,
            waves,
            loaded: HashMap::new(),
            entry_size,
            frames: 0,
        })
    }

    fn zone(&mut self, index: u32, wsmp: Option<&[u8]>) -> Result<Zone, String> {
        let i = (index as usize)
            .checked_mul(self.entry_size)
            .ok_or("wave offset overflow")?;
        let entry = self
            .table
            .get(i..)
            .and_then(|t| t.get(..self.entry_size))
            .ok_or("missing GIG wave index")?;
        if self.entry_size == 8 && u32_at(entry, 0)? != 0 {
            return Err("GIG wave is stored in an external extension file".into());
        }
        let offset = u32_at(entry, self.entry_size - 4)? as usize;
        let wave = self
            .waves
            .get(&offset)
            .copied()
            .ok_or("GIG wave table points outside the wave pool")?;
        let sample = if let Some(sample) = self.loaded.get(&offset) {
            Arc::clone(sample)
        } else {
            if find(wave, b"ewav")?.is_some() {
                return Err("compressed GIG waves are not supported".into());
            }
            let format = find(wave, b"fmt ")?.ok_or("missing GIG wave format")?;
            let channels = u16_at(format, 2)? as usize;
            let rate = u32_at(format, 4)?;
            let bits = u16_at(format, 14)?;
            let align = u16_at(format, 12)? as usize;
            if u16_at(format, 0)? != 1
                || !(1..=2).contains(&channels)
                || !matches!(bits, 16 | 24)
                || align != channels * usize::from(bits / 8)
                || !(8_000..=384_000).contains(&rate)
            {
                return Err("GIG waves must be mono or stereo 16-bit or 24-bit PCM".into());
            }
            let data = find(wave, b"data")?.ok_or("missing GIG PCM data")?;
            let count = data.len() / align;
            if count == 0 || data.len() % align != 0 || count > MAX_TOTAL_FRAMES - self.frames {
                return Err("invalid GIG frame count or sampler memory limit exceeded".into());
            }
            let read = |x: &[u8]| {
                if bits == 16 {
                    f32::from(i16::from_le_bytes([x[0], x[1]])) / 32768.0
                } else {
                    (i32::from_le_bytes([0, x[0], x[1], x[2]]) >> 8) as f32 / 8_388_608.0
                }
            };
            let frames = data
                .chunks_exact(align)
                .map(|frame| {
                    let l = read(frame);
                    [
                        l,
                        if channels == 2 {
                            read(&frame[align / 2..])
                        } else {
                            l
                        },
                    ]
                })
                .collect();
            self.frames += count;
            let sample = Arc::new(SampleData::new(frames, rate));
            self.loaded.insert(offset, Arc::clone(&sample));
            sample
        };
        let mut zone = Zone::new(sample);
        if let Some(wsmp) = wsmp.or(find(wave, b"wsmp")?) {
            let head = u32_at(wsmp, 0)? as usize;
            if head < 20 || head > wsmp.len() {
                return Err("invalid GIG wave sampler header".into());
            }
            zone.root_key = u16_at(wsmp, 4)?.min(127) as u8;
            zone.tune_cents = f32::from(i16_at(wsmp, 6)?);
            zone.volume_db =
                (-f64::from(u32_at(wsmp, 8)? as i32) / 655_360.0).clamp(-60.0, 12.0) as f32;
            let loops = u32_at(wsmp, 16)?;
            if loops != 0 {
                let bytes = &wsmp[head..];
                let wav_loop = find(wave, b"smpl")?.map_or(Ok(0), |smpl| {
                    if u32_at(smpl, 28)? == 0 {
                        Ok(0)
                    } else {
                        u32_at(smpl, 40)
                    }
                })?;
                if loops != 1 || u32_at(bytes, 0)? < 16 || u32_at(bytes, 4)? != 0 || wav_loop != 0 {
                    return Err("GIG supports importing one forward loop per zone".into());
                }
                let start = u32_at(bytes, 8)? as usize;
                let end = start
                    .checked_add(u32_at(bytes, 12)? as usize)
                    .filter(|&end| end > start && end <= zone.end)
                    .ok_or("invalid GIG loop range")?;
                zone.loop_mode = LoopMode::Continuous;
                zone.loop_start = start;
                zone.loop_end = end;
            }
        } else if let Some(smpl) = find(wave, b"smpl")? {
            zone.root_key = u32_at(smpl, 12)?.min(127) as u8;
        }
        Ok(zone)
    }
}

#[derive(Clone, Copy)]
struct Axis {
    index: usize,
    code: u8,
    pos: u8,
    mask: usize,
    count: usize,
}

fn expand(region: &[u8], pool: &mut Pool<'_>, output: &mut Vec<Zone>) -> Result<(), String> {
    let hdr = find(region, b"rgnh")?.ok_or("missing key region header")?;
    let key = (u16_at(hdr, 0)?, u16_at(hdr, 2)?);
    let vel = (u16_at(hdr, 4)?, u16_at(hdr, 6)?);
    let group = u32::from(u16_at(hdr, 10)?);
    if key.0 > key.1 || key.1 > 127 || vel.0 > vel.1 || vel.1 > 127 {
        return Err("invalid GIG key or velocity range".into());
    }
    let wsmp = find(region, b"wsmp")?;
    let mut push = |mut zone: Zone| {
        if output.len() >= MAX_ZONES {
            return Err("GIG instrument exceeds the sampler zone limit".to_owned());
        }
        (zone.key_low, zone.key_high) = (key.0 as u8, key.1 as u8);
        zone.group = group;
        zone.off_by = group;
        output.push(zone);
        Ok(())
    };
    let Some(link) = find(region, b"3lnk")? else {
        let index = u32_at(find(region, b"wlnk")?.ok_or("missing wave link")?, 8)?;
        let mut zone = pool.zone(index, wsmp)?;
        (zone.vel_low, zone.vel_high) = (vel.0 as u8, vel.1 as u8);
        return push(zone);
    };
    let (num_axes, v3) = match link.len() {
        172 => (5, false),
        1092 => (8, true),
        _ => return Err("unsupported GIG dimension layout".into()),
    };
    let count = u32_at(link, 0)? as usize;
    if count == 0 || count > 1 << num_axes {
        return Err("invalid GIG dimension region count".into());
    }
    let mut used = 0;
    let mut axes = Vec::new();
    for (index, axis) in link[4..4 + 8 * num_axes].chunks_exact(8).enumerate() {
        if axis[0] == 0 {
            continue;
        }
        let (bits, pos) = (axis[1], axis[2]);
        if bits == 0 || usize::from(bits) + usize::from(pos) > num_axes {
            return Err("invalid GIG dimension bits".into());
        }
        let capacity = 1 << bits;
        let mask = (capacity - 1) << pos;
        let zones = if v3 && axis[4] != 0 {
            usize::from(axis[4])
        } else {
            capacity
        };
        if used & mask != 0 || zones > capacity {
            return Err("overlapping GIG dimensions or too many sub-zones".into());
        }
        used |= mask;
        axes.push(Axis {
            index,
            code: axis[0],
            pos,
            mask,
            count: zones,
        });
    }
    if axes.iter().any(|a| !matches!(a.code, 0x80..=0x82 | 0x86)) {
        tracing::warn!(
            "GIG: unsupported controller, release, or keyswitch dimension; using its initial layer"
        );
    }
    let prg = list(region, b"3prg")?.ok_or("missing GIG dimension regions")?;
    let mut programs = Vec::new();
    for item in chunks(prg) {
        if let Some(dim) = item?.list(b"3ewl") {
            if programs.len() == count {
                return Err("too many GIG dimension regions".into());
            }
            programs.push((find(dim, b"wsmp")?, find(dim, b"3ewa")?));
        }
    }
    if programs.len() != count {
        return Err("GIG dimension count does not match its regions".into());
    }
    let index_of = |sub| u32_at(link, 4 + 8 * num_axes + 4 * sub);
    for (i, &(setup, env)) in programs.iter().enumerate() {
        let index = index_of(i)?;
        if index == u32::MAX || i & !used != 0 {
            continue;
        }
        let mut stereo_pan = None;
        let mut velocity = (0, 127);
        let mut round_robin = (1, 1);
        let mut reachable = true;
        for a in &axes {
            let sub = (i & a.mask) >> a.pos;
            if sub >= a.count {
                reachable = false;
                break;
            }
            match a.code {
                0x80 if a.count == 2 => {
                    let peer = i ^ (1 << a.pos);
                    if peer < count && index_of(peer)? == index {
                        reachable &= sub == 0;
                    } else {
                        stereo_pan = Some(if sub == 0 { -1.0 } else { 1.0 });
                    }
                }
                0x81 => {}
                0x82 => {
                    let upper = |sub: usize| -> u8 {
                        if sub + 1 == a.count {
                            return 127;
                        }
                        let offset = if v3 { 140 + a.index } else { 124 };
                        programs
                            .get((i & !a.mask) | (sub << a.pos))
                            .and_then(|p| p.1)
                            .and_then(|e| e.get(offset))
                            .copied()
                            .filter(|&val| val > 0 && val < 127)
                            .unwrap_or_else(|| {
                                (((sub + 1) * 128 / a.count).saturating_sub(1)) as u8
                            })
                    };
                    velocity = (if sub == 0 { 0 } else { upper(sub - 1) + 1 }, upper(sub));
                    if velocity.0 > velocity.1 {
                        return Err("GIG velocity limits are not ordered".into());
                    }
                }
                0x86 if a.count <= 128 => round_robin = (a.count as u8, (sub + 1) as u8),
                _ => reachable &= sub == 0,
            }
        }
        if !reachable {
            continue;
        }
        let mut zone = pool.zone(index, setup.or(wsmp))?;
        zone.vel_low = velocity.0;
        zone.vel_high = velocity.1;
        (zone.seq_length, zone.seq_position) = round_robin;
        if let Some(e) = env.filter(|e| e.len() >= 110) {
            let seconds = |offset| {
                u32_at(e, offset).map(|v| {
                    if v == 0x8000_0000 {
                        0.0
                    } else {
                        (f64::from(v as i32) * 8.813_822e-9).exp().min(60.0) as f32
                    }
                })
            };
            zone.attack = seconds(28)?;
            zone.decay = seconds(32)?;
            zone.sustain = f32::from(u16_at(e, 38)?.min(1000)) / 1000.0;
            zone.release = seconds(40)?;
            zone.start = usize::from(u16_at(e, 104)?);
            if zone.start >= zone.end {
                return Err("GIG zone starts beyond its sample".into());
            }
            zone.pitch_track = e[108] & 1 == 0;
            let p = e[109] & 127;
            zone.pan = if p < 64 {
                f32::from(p) / 63.0
            } else {
                -f32::from(p - 63) / 64.0
            };
        }
        zone.pan = stereo_pan.unwrap_or(zone.pan);
        push(zone)?;
    }
    Ok(())
}

pub(super) fn zones(path: &Path) -> Result<Vec<Zone>, String> {
    let bytes = read_bounded(path, 256 << 20)?;
    let data = body(&bytes, b"DLS ", false)?;
    let major = find(data, b"vers")?.map_or(Ok(1), |v| u16_at(v, 2))?;
    if !(1..=3).contains(&major) {
        return Err("unsupported GIG version".into());
    }
    let instruments = list(data, b"lins")?.ok_or("missing GIG instrument list")?;
    let mut pool = Pool::new(data, major)?;
    for item in chunks(instruments) {
        let Some(inst) = item?.list(b"ins ") else {
            continue;
        };
        let regions = list(inst, b"lrgn")?.ok_or("missing GIG regions")?;
        let mut out = Vec::new();
        for region in chunks(regions) {
            let region = region?;
            if let Some(region) = region.list(b"rgn2").or_else(|| region.list(b"rgn ")) {
                expand(region, &mut pool, &mut out)?;
            }
        }
        if !out.is_empty() {
            return Ok(out);
        }
    }
    Err("GIG bank has no playable instrument".into())
}
