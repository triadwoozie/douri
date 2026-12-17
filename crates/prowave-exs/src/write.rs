//! Original encoder based on the field layout referenced by the reader. An embedded update
//! replaces only the mapping blocks and retains the original header and parameter data.

use super::{
    read_u32, ByteOrder, Instrument, LoopDirection, BLOCK_HEADER, MAX_FILE_BYTES, MAX_GROUPS,
    MAX_SAMPLES, MAX_ZONES, TYPE_GROUP, TYPE_INSTRUMENT, TYPE_SAMPLE, TYPE_ZONE, ZONE_BYTES,
};

/// The documented group and sample data sizes the encoder writes.
const GROUP_BYTES: usize = 92;
const SAMPLE_BYTES: usize = 592;
/// The parameters block type old writers emitted after the mapping.
const TYPE_PARAMETERS: u8 = 4;

type Result<T> = std::result::Result<T, &'static str>;

fn field(out: &mut [u8], text: &str) -> Result<()> {
    if text.len() >= out.len() || text.contains('\0') {
        return Err("sampler text exceeds its field or contains NUL");
    }
    out[..text.len()].copy_from_slice(text.as_bytes());
    Ok(())
}

fn word(out: &mut [u8], at: usize, value: u32) {
    out[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn block(
    out: &mut Vec<u8>,
    form: u32,
    kind: u32,
    id: usize,
    name: &str,
    data: &[u8],
) -> Result<()> {
    let mut header = [0; BLOCK_HEADER];
    header[0] = 1;
    header[1] = 1;
    header[3] = kind as u8 | (form >> 24) as u8;
    word(&mut header, 4, data.len() as u32);
    word(&mut header, 8, id as u32);
    header[16..20].copy_from_slice(b"TBOS");
    field(&mut header[20..], name)?;
    if out.len() + header.len() + data.len() > MAX_FILE_BYTES {
        return Err("sampler mapping exceeds the instrument size limit");
    }
    out.extend_from_slice(&header);
    out.extend_from_slice(data);
    Ok(())
}

fn mapping(out: &mut Vec<u8>, form: u32, instrument: &Instrument) -> Result<()> {
    if instrument.zones.is_empty()
        || instrument.zones.len() > MAX_ZONES
        || instrument.groups.len() > MAX_GROUPS
        || instrument.samples.len() > MAX_SAMPLES
    {
        return Err("sampler mapping has an invalid zone, group, or sample count");
    }
    for (i, z) in instrument.zones.iter().enumerate() {
        let sample = z
            .sample
            .filter(|&s| s < instrument.samples.len())
            .ok_or("zone is missing a sample")?;
        let length = instrument.samples[sample].length;
        if z.root_key > 127
            || z.key_low > z.key_high
            || z.key_high > 127
            || z.vel_low > z.vel_high
            || z.vel_high > 127
            || z.sample_start >= z.sample_end
            || z.sample_end > length
            || (z.loop_enabled
                && (z.loop_start < z.sample_start
                    || z.loop_start > z.loop_end
                    || z.loop_end >= z.sample_end))
        {
            return Err("zone has invalid note, velocity, sample, or loop bounds");
        }
        let group = match z.group {
            Some(g) if g < instrument.groups.len() => g as u32,
            Some(_) => return Err("zone refers to an absent group"),
            None => u32::MAX,
        };
        let mut x = [0; ZONE_BYTES];
        x[0] = u8::from(z.one_shot)
            | (u8::from(!z.pitch_tracking) << 1)
            | (u8::from(z.reverse) << 2)
            | 8;
        x[1] = z.root_key;
        x[2] = z.fine_tuning as u8;
        x[3] = z.pan as u8;
        x[4] = z.volume_adjust as u8;
        x[6] = z.key_low;
        x[7] = z.key_high;
        x[9] = z.vel_low;
        x[10] = z.vel_high;
        word(&mut x, 12, z.sample_start);
        word(&mut x, 16, z.sample_end);
        word(&mut x, 20, z.loop_start);
        word(&mut x, 24, z.loop_end);
        x[33] = u8::from(z.loop_enabled)
            | (u8::from(z.loop_equal_power) << 1)
            | (u8::from(z.loop_play_to_end_on_release) << 2);
        x[34] = match z.loop_direction {
            LoopDirection::Forward => 0,
            LoopDirection::Backward => 1,
            LoopDirection::PingPong => 2,
        };
        x[80] = z.coarse_tuning as u8;
        x[82] = u8::MAX;
        word(&mut x, 88, group);
        word(&mut x, 92, sample as u32);
        block(out, form, 1, i, &instrument.samples[sample].name, &x)?;
    }
    for (i, g) in instrument.groups.iter().enumerate() {
        let mut x = [0; GROUP_BYTES];
        x[0..7].copy_from_slice(&[
            g.volume,
            g.pan,
            g.polyphony,
            0,
            g.exclusive,
            g.vel_low,
            g.vel_high,
        ]);
        x[16..18].copy_from_slice(&g.release_trigger_time.to_le_bytes());
        word(&mut x, 80, g.round_robin_position.unwrap_or(u32::MAX));
        x[88] = g.start_note;
        x[89] = g.end_note;
        block(out, form, 2, i, &format!("Group {}", i + 1), &x)?;
    }
    for (i, s) in instrument.samples.iter().enumerate() {
        if !s.file_name_is_safe()
            || s.file_type.len() != 4
            || s.length == 0
            || s.sample_rate == 0
            || !(1..=2).contains(&s.channels)
        {
            return Err("invalid sampler waveform reference");
        }
        let mut x = [0; SAMPLE_BYTES];
        word(&mut x, 4, s.length);
        word(&mut x, 8, s.sample_rate);
        word(&mut x, 12, s.bit_depth);
        word(&mut x, 16, s.channels);
        x[28..32].copy_from_slice(s.file_type.as_bytes());
        field(&mut x[80..336], &s.file_path)?;
        field(&mut x[336..592], &s.file_name)?;
        block(out, form, 3, i, &s.name, &x)?;
    }
    Ok(())
}

/// Encodes the zones, groups and sample references of an instrument as little-endian EXS.
pub fn encode(instrument: &Instrument) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    block(&mut out, 0x4000_0000, 0, 0, &instrument.name, &[])?;
    mapping(&mut out, 0x4000_0000, instrument)?;
    Ok(out)
}

/// Replaces a little-endian embedded map with a new map while retaining the surrounding state.
/// Returns `None` for a payload that does not already contain a recognized embedded instrument.
pub fn replace_embedded_mapping(state: &[u8], instrument: &Instrument) -> Result<Option<Vec<u8>>> {
    let order = ByteOrder::Little;
    let Some(start) = state.windows(4).enumerate().find_map(|(at, marker)| {
        let start = at.checked_sub(16)?;
        (marker == b"TBOS"
            && state.len() - start >= BLOCK_HEADER
            && state[start + 3] & 0x0F == TYPE_INSTRUMENT)
            .then_some(start)
    }) else {
        return Ok(None);
    };
    let end = |at: usize| {
        at.checked_add(BLOCK_HEADER)
            .and_then(|p| p.checked_add(read_u32(state, at + 4, order) as usize))
            .filter(|&p| p <= state.len())
            .ok_or("truncated embedded sampler instrument")
    };
    let head = end(start)?;
    let mut tail = head;
    while state.len() - tail >= BLOCK_HEADER && &state[tail + 16..tail + 20] == b"TBOS" {
        match state[tail + 3] & 0x0F {
            TYPE_ZONE | TYPE_GROUP | TYPE_SAMPLE => tail = end(tail)?,
            TYPE_PARAMETERS => break,
            _ => return Ok(None),
        }
    }
    if tail == head {
        return Ok(None);
    }
    let mut map = Vec::new();
    mapping(
        &mut map,
        read_u32(state, start, order) & 0x4000_0000,
        instrument,
    )?;
    let mut bytes = Vec::with_capacity(state.len() - (tail - head) + map.len());
    bytes.extend_from_slice(&state[..head]);
    bytes.extend_from_slice(&map);
    bytes.extend_from_slice(&state[tail..]);
    Ok(Some(bytes))
}
