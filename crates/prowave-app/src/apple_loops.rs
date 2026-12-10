//! Streaming CAF and AIFF loop tags. Only headers and bounded metadata are read.
//! Extends fabox-os/Pro-Wave's CAF reader (GPL-3.0-or-later).
//! Layout references: geoffmyers/apple-loops-scripts and bramble-apps/echoes-pro-studio
//! (GPL-3.0), and libsndfile's published AIFF `basc` field layout.

use serde::{Deserialize, Serialize};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The identifier of the Apple Loop metadata `uuid` chunk.
const LOOP_UUID: [u8; 16] = [
    0x29, 0x81, 0x92, 0x73, 0xb5, 0xbf, 0x4a, 0xef, 0xb7, 0x8d, 0x62, 0xd1, 0xef, 0x90, 0xbb, 0x2c,
];
/// The largest metadata chunk read. Real ones are a few hundred bytes.
const MAX_TAG_CHUNK: u64 = 64 * 1024;
/// Key/value pairs read from the metadata chunk.
const MAX_PAIRS: usize = 64;
/// Chunks looked at before giving up on a file.
const MAX_CHUNKS: usize = 512;
/// Tempos outside this range are not shown (a wrong beat count would give one).
const TEMPO_RANGE: std::ops::RangeInclusive<f32> = 20.0..=400.0;

/// What the metadata of an Apple Loop says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct LoopTags {
    /// Instrument category, such as "Bass", and its subcategory, such as "Electric Bass".
    pub category: String,
    pub subcategory: String,
    pub genre: String,
    pub descriptors: Vec<String>,
    /// The beat count in quarter notes, independent of the time signature.
    pub beats: Option<u32>,
    pub looped: bool,
    pub time_signature: String,
    /// The root note, such as "A" or "F#", and the scale ("major", "minor", "both", ...).
    pub key: String,
    pub key_type: String,
    /// Beats per minute, from the beat count and the duration, when both are known.
    pub tempo: Option<f32>,
    pub title: String,
    pub annotation: String,
}

impl LoopTags {
    pub fn quarter_beats(&self) -> Option<f64> {
        self.beats.filter(|&n| n > 0 && self.looped).map(f64::from)
    }

    /// The key as the browser shows it: "Am" for A minor, "A" for A major or either scale.
    pub fn key_text(&self) -> String {
        if self.key.is_empty() {
            return String::new();
        }
        if self.key_type == "minor" {
            format!("{}m", self.key)
        } else {
            self.key.clone()
        }
    }

    pub fn category_text(&self) -> String {
        [&self.category, &self.subcategory, &self.genre]
            .into_iter()
            .chain(&self.descriptors)
            .filter(|s| !s.is_empty())
            .map(String::as_str)
            .collect::<Vec<_>>()
            .join(", ")
    }

    /// One line for the browser: tempo, key and category, for example "128 BPM · Am · Bass".
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if let Some(tempo) = self.tempo {
            parts.push(format!(
                "{} {}",
                Self::tempo_text(tempo),
                crate::i18n::tr("BPM")
            ));
        }
        let key = self.key_text();
        if !key.is_empty() {
            parts.push(key);
        }
        if !self.category.is_empty() {
            parts.push(self.category.clone());
        }
        parts.join(" · ")
    }

    pub(crate) fn tempo_text(bpm: f32) -> String {
        format!("{bpm:.2}")
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_owned()
    }

    /// Whether `needle` (lower case) appears in the tags: category, subcategory, genre,
    /// descriptors, key, time signature or tempo.
    pub fn matches(&self, needle: &str) -> bool {
        let text = |s: &str| s.to_lowercase().contains(needle);
        text(&self.category)
            || text(&self.subcategory)
            || text(&self.genre)
            || text(&self.title)
            || text(&self.annotation)
            || text(&self.time_signature)
            || text(&self.key_text())
            || text(&self.key_type)
            || self.beats.is_some_and(|n| text(&n.to_string()))
            || self.descriptors.iter().any(|d| text(d))
            || self.tempo.is_some_and(|t| {
                text(&format!("{} bpm", Self::tempo_text(t))) || text(&format!("{t:.0} bpm"))
            })
    }
}

/// Read tags from a supported loop file without decoding any audio.
pub fn read_file(path: &Path) -> Option<LoopTags> {
    let supported = path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "caf" | "aif" | "aiff" | "aifc"
        )
    });
    if !supported {
        return None;
    }
    read_tags(&mut File::open(path).ok()?)
}

/// The audio format of the loop, as far as the duration needs it.
struct Desc {
    bytes_per_packet: u32,
    frames_per_packet: u32,
}

fn bytes<const N: usize>(b: &[u8], at: usize) -> Option<[u8; N]> {
    b.get(at..at.checked_add(N)?)?.try_into().ok()
}

/// Reads loop metadata, seeking over samples, packet entries and waveform overviews.
pub fn read_tags<R: Read + Seek>(r: &mut R) -> Option<LoopTags> {
    let len = r.seek(SeekFrom::End(0)).ok()?;
    r.seek(SeekFrom::Start(0)).ok()?;
    let mut head = [0u8; 8];
    r.read_exact(&mut head).ok()?;
    let (caf, mut pos, limit, hdr) = match &head[..4] {
        b"caff" if head[4..6] == [0, 1] => (true, 8, len, 12),
        b"FORM" => {
            let mut kind = [0; 4];
            r.read_exact(&mut kind).ok()?;
            let end = 8 + u64::from(u32::from_be_bytes(bytes(&head, 4)?));
            if !matches!(&kind, b"AIFF" | b"AIFC") || !(12..=len).contains(&end) {
                return None;
            }
            (false, 12, end, 8)
        }
        _ => return None,
    };
    let mut rate = 0.0;
    let mut desc = None;
    let mut valid_frames = None;
    let mut data_bytes = None;
    let mut tags = LoopTags::default();
    let mut fallback = LoopTags::default();
    let mut marked = false;
    let mut legacy_loop = None;
    for _ in 0..MAX_CHUNKS {
        if pos == limit {
            break;
        }
        let body = pos + hdr;
        if body > limit {
            return None;
        }
        r.seek(SeekFrom::Start(pos)).ok()?;
        let mut h = [0u8; 12];
        r.read_exact(&mut h[..hdr as usize]).ok()?;
        let kind: [u8; 4] = bytes(&h, 0)?;
        let size = if caf {
            let raw = i64::from_be_bytes(bytes(&h, 4)?);
            if raw == -1 && &kind == b"data" {
                limit - body
            } else {
                u64::try_from(raw).ok()?
            }
        } else {
            u64::from(u32::from_be_bytes(bytes(&h, 4)?))
        };
        pos = body
            .checked_add(size)?
            .checked_add(if caf { 0 } else { size & 1 })?;
        if pos > limit {
            return None;
        }
        match &kind {
            b"desc" if caf && size >= 32 => {
                let mut b = [0u8; 32];
                r.read_exact(&mut b).ok()?;
                rate = f64::from_be_bytes(bytes(&b, 0)?);
                desc = Some(Desc {
                    bytes_per_packet: u32::from_be_bytes(bytes(&b, 16)?),
                    frames_per_packet: u32::from_be_bytes(bytes(&b, 20)?),
                });
            }
            b"pakt" if caf && size >= 24 => {
                let mut b = [0u8; 16];
                r.read_exact(&mut b).ok()?;
                valid_frames = u64::try_from(i64::from_be_bytes(bytes(&b, 8)?))
                    .ok()
                    .filter(|&n| n > 0);
            }
            b"data" if caf => data_bytes = size.checked_sub(4),
            b"COMM" if !caf && size >= 18 => {
                let mut b = [0u8; 18];
                r.read_exact(&mut b).ok()?;
                let exponent = u16::from_be_bytes(bytes(&b, 8)?);
                if (1..0x7fff).contains(&exponent) {
                    let mantissa = u64::from_be_bytes(bytes(&b, 10)?);
                    rate = mantissa as f64 * 2.0f64.powi(i32::from(exponent) - 16_383 - 63);
                }
                valid_frames = Some(u64::from(u32::from_be_bytes(bytes(&b, 2)?)));
            }
            b"SSND" if !caf && size >= 8 => {
                let mut b = [0u8; 8];
                r.read_exact(&mut b).ok()?;
                data_bytes = (size - 8).checked_sub(u64::from(u32::from_be_bytes(bytes(&b, 0)?)));
            }
            b"uuid" if caf && (20..=MAX_TAG_CHUNK).contains(&size) => {
                let mut uuid = [0; 16];
                r.read_exact(&mut uuid).ok()?;
                if uuid == LOOP_UUID {
                    let mut b = vec![0u8; size as usize - uuid.len()];
                    r.read_exact(&mut b).ok()?;
                    parse_pairs(&b, &mut tags);
                    marked = true;
                }
            }
            b"basc" if !caf && size >= 16 => {
                let mut b = [0; 18];
                let count = size.min(b.len() as u64) as usize;
                r.read_exact(&mut b[..count]).ok()?;
                legacy_loop = Some(read_basic(&b[..count], &mut tags)?);
                marked = true;
            }
            b"cate" | b"info" | b"NAME" | b"ANNO" if (1..=MAX_TAG_CHUNK).contains(&size) => {
                let mut b = vec![0u8; size as usize];
                r.read_exact(&mut b).ok()?;
                match &kind {
                    b"info" => parse_pairs(&b, &mut fallback),
                    b"cate" => {
                        read_categories(&b, &mut tags);
                        marked |= !tags.category.is_empty();
                    }
                    b"NAME" => fallback.title = text(&b),
                    b"ANNO" => {
                        fallback.annotation = text(&b);
                        let words = fallback.annotation.clone();
                        for line in words.lines() {
                            if let Some((key, value)) = line.split_once(['=', ':']) {
                                tag(&mut fallback, key, value.trim().to_owned());
                            }
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
    }
    if !marked && fallback.beats.is_none() && fallback.tempo.is_none() {
        return None;
    }
    tags.fill_missing(fallback);
    tags.looped = legacy_loop.unwrap_or(tags.beats.is_some());
    let frames = valid_frames
        .filter(|_| caf || data_bytes.is_some())
        .or_else(|| {
            let d = desc?;
            data_bytes?
                .checked_div(u64::from(d.bytes_per_packet))?
                .checked_mul(u64::from(d.frames_per_packet))
        });
    let derived = tags.quarter_beats().and_then(|beats| {
        let frames = frames? as f64;
        if !(rate.is_finite() && rate > 0.0 && frames > 0.0) {
            return None;
        }
        let tempo = (beats * 60.0 * rate / frames) as f32;
        TEMPO_RANGE.contains(&tempo).then_some(tempo)
    });
    tags.tempo = derived.or(tags.tempo);
    Some(tags)
}

/// The key/value pairs of the metadata chunk: a big-endian count, then `key\0value\0` pairs.
fn parse_pairs(payload: &[u8], tags: &mut LoopTags) {
    let Some(count) = bytes(payload, 0).map(u32::from_be_bytes) else {
        return;
    };
    let mut strings = payload[4..].split(|&b| b == 0);
    for _ in 0..(count as usize).min(MAX_PAIRS) {
        let (Some(key), Some(value)) = (strings.next(), strings.next()) else {
            break;
        };
        if let Ok(key) = std::str::from_utf8(key) {
            tag(tags, key, text(value));
        }
    }
}

fn text(bytes: &[u8]) -> String {
    let decoded = std::str::from_utf8(bytes).map_or_else(
        |_| encoding_rs::MACINTOSH.decode_without_bom_handling(bytes).0,
        std::borrow::Cow::Borrowed,
    );
    decoded
        .trim_matches(|c: char| c == '\0' || c.is_whitespace())
        .to_owned()
}

fn tag(tags: &mut LoopTags, key: &str, value: String) {
    match key.trim().to_ascii_lowercase().as_str() {
        "category" => tags.category = value,
        "subcategory" => tags.subcategory = value,
        "genre" => tags.genre = value,
        "time signature" => tags.time_signature = value,
        "key signature" | "key" => tags.key = value,
        "key type" | "scale" => tags.key_type = value.to_ascii_lowercase(),
        "beat count" | "beats" => tags.beats = value.parse().ok().filter(|&b| b > 0),
        "tempo" | "bpm" => tags.tempo = value.parse().ok().filter(|b| TEMPO_RANGE.contains(b)),
        "name" | "title" => tags.title = value,
        "annotation" | "comment" => tags.annotation = value,
        "descriptors" => tags.descriptors = descriptors(&value).collect(),
        _ => {}
    }
}

fn descriptors(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(',')
        .map(str::trim)
        .filter(|d| !d.is_empty())
        .map(str::to_owned)
}

fn read_basic(body: &[u8], tags: &mut LoopTags) -> Option<bool> {
    let word = |at| bytes(body, at).map(u16::from_be_bytes);
    tags.beats = Some(u32::from_be_bytes(bytes(body, 4)?)).filter(|&n| n > 0);
    let root = word(8)?;
    if (1..=127).contains(&root) {
        const KEYS: [&str; 12] = [
            "C", "Db", "D", "Eb", "E", "F", "Gb", "G", "Ab", "A", "Bb", "B",
        ];
        tags.key = KEYS[usize::from(root % 12)].to_owned();
        tags.key_type = match word(10)? {
            1 => "minor",
            2 => "major",
            4 => "both",
            _ => "neither",
        }
        .to_owned();
    }
    let (top, bottom) = (word(12)?, word(14)?);
    if top > 0 && bottom > 0 {
        tags.time_signature = format!("{top}/{bottom}");
    }
    Some(match word(16) {
        Some(kind) => kind == 0,
        None => u32::from_be_bytes(bytes(body, 0)?) == 1,
    })
}

fn read_categories(body: &[u8], tags: &mut LoopTags) {
    let mut fields = body
        .split(|&b| b.is_ascii_control())
        .filter(|s| !s.is_empty())
        .map(text)
        .filter(|s| !s.is_empty())
        .take(MAX_PAIRS);
    tags.category = fields.next().unwrap_or_default();
    tags.subcategory = fields.next().unwrap_or_default();
    tags.genre = fields.next().unwrap_or_default();
    tags.descriptors = fields
        .flat_map(|s| descriptors(&s).collect::<Vec<_>>())
        .collect();
}

impl LoopTags {
    fn fill_missing(&mut self, other: Self) {
        for (dst, src) in [
            (&mut self.category, other.category),
            (&mut self.subcategory, other.subcategory),
            (&mut self.genre, other.genre),
            (&mut self.time_signature, other.time_signature),
            (&mut self.key, other.key),
            (&mut self.key_type, other.key_type),
            (&mut self.title, other.title),
            (&mut self.annotation, other.annotation),
        ] {
            if dst.is_empty() {
                *dst = src;
            }
        }
        if self.descriptors.is_empty() {
            self.descriptors = other.descriptors;
        }
        self.beats = self.beats.or(other.beats);
        self.tempo = self.tempo.or(other.tempo);
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;
    use std::io::Cursor;

    fn chunk(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = kind.to_vec();
        v.extend_from_slice(&(body.len() as i64).to_be_bytes());
        v.extend_from_slice(body);
        v
    }

    fn desc(rate: f64, format: &[u8; 4], bytes_per_packet: u32, frames_per_packet: u32) -> Vec<u8> {
        let mut b = rate.to_be_bytes().to_vec();
        b.extend_from_slice(format);
        b.extend_from_slice(&0u32.to_be_bytes());
        b.extend_from_slice(&bytes_per_packet.to_be_bytes());
        b.extend_from_slice(&frames_per_packet.to_be_bytes());
        b.extend_from_slice(&2u32.to_be_bytes());
        b.extend_from_slice(&16u32.to_be_bytes());
        chunk(b"desc", &b)
    }

    fn pakt(valid_frames: i64) -> Vec<u8> {
        let mut b = 100i64.to_be_bytes().to_vec();
        b.extend_from_slice(&valid_frames.to_be_bytes());
        b.extend_from_slice(&[0u8; 8]);
        chunk(b"pakt", &b)
    }

    fn meta(pairs: &[(&str, &str)]) -> Vec<u8> {
        let mut b = LOOP_UUID.to_vec();
        b.extend_from_slice(&(pairs.len() as u32).to_be_bytes());
        for (k, v) in pairs {
            b.extend_from_slice(k.as_bytes());
            b.push(0);
            b.extend_from_slice(v.as_bytes());
            b.push(0);
        }
        chunk(b"uuid", &b)
    }

    fn caf(chunks: &[Vec<u8>]) -> Vec<u8> {
        let mut v = b"caff".to_vec();
        v.extend_from_slice(&[0, 1, 0, 0]);
        for c in chunks {
            v.extend_from_slice(c);
        }
        v
    }

    fn read(bytes: Vec<u8>) -> Option<LoopTags> {
        read_tags(&mut Cursor::new(bytes))
    }

    pub(crate) fn pcm_loop(beats: u32, eof_size: bool) -> Vec<u8> {
        let mut samples = vec![0; 4];
        for n in 0..16_000 {
            let value: i16 = if n % 2 == 0 { 8_192 } else { -16_384 };
            samples.extend_from_slice(&value.to_be_bytes());
        }
        let tags = meta(&[
            ("beat count", &beats.to_string()),
            ("key signature", "A"),
            ("key type", "minor"),
            ("category", "Bass"),
            ("descriptors", "Grooving,Dry"),
        ]);
        let mut data = chunk(b"data", &samples);
        if eof_size {
            data[4..12].copy_from_slice(&(-1i64).to_be_bytes());
        }
        let mut header = desc(8_000.0, b"lpcm", 2, 1);
        header[36..40].copy_from_slice(&1u32.to_be_bytes()); // Mono.
        let chunks = if eof_size {
            [header, tags, data]
        } else {
            [header, data, tags]
        };
        caf(&chunks)
    }

    fn aiff_chunk(out: &mut Vec<u8>, kind: &[u8; 4], bytes: &[u8]) {
        out.extend_from_slice(kind);
        out.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
        out.extend_from_slice(bytes);
        if bytes.len() % 2 != 0 {
            out.push(0);
        }
    }

    pub(crate) fn legacy_loop(loop_type: u16) -> Vec<u8> {
        let mut out = b"FORM\0\0\0\0AIFF".to_vec();
        let mut comm = 1u16.to_be_bytes().to_vec();
        comm.extend_from_slice(&16_000u32.to_be_bytes());
        comm.extend_from_slice(&16u16.to_be_bytes());
        comm.extend_from_slice(&(16_383u16 + 12).to_be_bytes());
        comm.extend_from_slice(&(8_000u64 << 51).to_be_bytes());
        aiff_chunk(&mut out, b"COMM", &comm);
        aiff_chunk(&mut out, b"NAME", b"Groove \x8e");
        let mut sound = vec![0; 11];
        sound[..4].copy_from_slice(&3u32.to_be_bytes());
        for _ in 0..16_000 {
            sound.extend_from_slice(&(-8192i16).to_be_bytes());
        }
        aiff_chunk(&mut out, b"SSND", &sound);
        let mut basic = 1u32.to_be_bytes().to_vec();
        basic.extend_from_slice(&3u32.to_be_bytes());
        for word in [57u16, 1, 6, 8, loop_type] {
            basic.extend_from_slice(&word.to_be_bytes());
        }
        aiff_chunk(&mut out, b"basc", &basic);
        aiff_chunk(
            &mut out,
            b"cate",
            b"\0\0\0\x01Bass\0Electric Bass\0Funk\0Dry,Clean\0",
        );
        aiff_chunk(&mut out, b"ANNO", b"tempo: 123\nSession take");
        let len = (out.len() - 8) as u32;
        out[4..8].copy_from_slice(&len.to_be_bytes());
        out
    }

    #[test]
    fn big_endian_pcm_plays_and_eof_caf_has_exact_tempo() {
        let temp = tempfile::tempdir().unwrap();
        for eof_size in [false, true] {
            let path = temp.path().join("Glass.CAF");
            std::fs::write(&path, pcm_loop(3, eof_size)).unwrap();
            let tags = read_file(&path).unwrap();
            assert_eq!(tags.quarter_beats(), Some(3.0));
            assert_eq!(tags.tempo, Some(90.0));
            assert_eq!(tags.key_text(), "Am");
            let file = prowave_engine::AudioFile::open(&path).unwrap();
            assert_eq!((file.frames, file.channels), (16_000, 1));
            let stereo = file.read_stereo().unwrap();
            assert_eq!(&stereo[..4], &[0.25, 0.25, -0.5, -0.5]);
        }
    }

    #[test]
    fn legacy_loop_reads_padded_chunks_text_and_loop_type() {
        let path = tempfile::NamedTempFile::with_suffix(".aif").unwrap();
        std::fs::write(path.path(), legacy_loop(0)).unwrap();
        let tags = read_file(path.path()).unwrap();
        assert_eq!(tags.beats, Some(3));
        assert_eq!(tags.quarter_beats(), Some(3.0));
        assert_eq!(tags.tempo, Some(90.0));
        assert_eq!(tags.time_signature, "6/8");
        assert_eq!(tags.key_text(), "Am");
        assert_eq!(tags.title, "Groove é");
        assert_eq!(
            (tags.subcategory.as_str(), tags.genre.as_str()),
            ("Electric Bass", "Funk")
        );
        assert!(tags.annotation.contains("Session take"));
        assert_eq!(tags.descriptors, ["Dry", "Clean"]);
        let pcm = prowave_engine::AudioFile::open(path.path()).unwrap();
        assert_eq!(pcm.read_stereo().unwrap()[..2], [-0.25, -0.25]);
        let shot = read(legacy_loop(1)).unwrap();
        assert_eq!(shot.quarter_beats(), None);
        assert_eq!(shot.tempo, Some(123.0));
    }

    #[test]
    fn seeks_past_audio_to_metadata() {
        struct NoPcm(Cursor<Vec<u8>>, std::ops::Range<u64>);
        impl Read for NoPcm {
            fn read(&mut self, b: &mut [u8]) -> std::io::Result<usize> {
                let start = self.0.position();
                assert!(start >= self.1.end || start + b.len() as u64 <= self.1.start);
                self.0.read(b)
            }
        }
        impl Seek for NoPcm {
            fn seek(&mut self, pos: SeekFrom) -> std::io::Result<u64> {
                self.0.seek(pos)
            }
        }
        let mut file = NoPcm(Cursor::new(pcm_loop(3, false)), 68..32_068);
        assert_eq!(read_tags(&mut file).unwrap().tempo, Some(90.0));
    }

    const BASS: [(&str, &str); 8] = [
        ("category", "Bass"),
        ("subcategory", "Electric Bass"),
        ("genre", "Funk"),
        ("beat count", "8"),
        ("time signature", "4/4"),
        ("key signature", "A"),
        ("key type", "minor"),
        ("descriptors", "Grooving, Electric,Dry"),
    ];

    #[test]
    fn a_compressed_loop_gets_its_tags_and_a_tempo_from_the_packet_table() {
        // Eight beats in four seconds (176400 frames at 44100 Hz) is 120 BPM.
        let tags = read(caf(&[
            desc(44_100.0, b"aac ", 0, 1024),
            pakt(176_400),
            chunk(b"data", &[0u8; 64]),
            meta(&BASS),
        ]))
        .unwrap();
        assert_eq!(tags.category, "Bass");
        assert_eq!(tags.subcategory, "Electric Bass");
        assert_eq!(tags.genre, "Funk");
        assert_eq!(tags.beats, Some(8));
        assert_eq!(tags.time_signature, "4/4");
        assert_eq!((tags.key.as_str(), tags.key_type.as_str()), ("A", "minor"));
        assert_eq!(tags.descriptors, ["Grooving", "Electric", "Dry"]);
        assert_eq!(tags.tempo.map(|t| t.round()), Some(120.0));
        assert_eq!(tags.summary(), "120 BPM · Am · Bass");
    }

    #[test]
    fn a_pcm_loop_gets_its_tempo_from_the_size_of_its_data() {
        // 16-bit stereo: 4 bytes a frame. Four beats in two seconds is 120 BPM.
        let mut audio = vec![0u8; 4]; // the edit count
        audio.extend(vec![0u8; 4 * 88_200]);
        let tags = read(caf(&[
            desc(44_100.0, b"lpcm", 4, 1),
            chunk(b"data", &audio),
            meta(&[("beat count", "4")]),
        ]))
        .unwrap();
        assert_eq!(tags.tempo.map(|t| t.round()), Some(120.0));
    }

    #[test]
    fn a_one_shot_has_tags_but_no_tempo() {
        let tags = read(caf(&[
            desc(44_100.0, b"aac ", 0, 1024),
            pakt(44_100),
            meta(&[("category", "Drums"), ("subcategory", "Kick")]),
        ]))
        .unwrap();
        assert_eq!(tags.beats, None);
        assert_eq!(tags.tempo, None);
        assert_eq!(tags.summary(), "Drums");
    }

    #[test]
    fn a_tempo_that_makes_no_sense_is_not_shown() {
        // Two beats in a minute is 2 BPM: a wrong beat count, not music.
        let tags = read(caf(&[
            desc(44_100.0, b"aac ", 0, 1024),
            pakt(44_100 * 60),
            meta(&[("beat count", "2")]),
        ]))
        .unwrap();
        assert_eq!(tags.beats, Some(2));
        assert_eq!(tags.tempo, None);
    }

    #[test]
    fn files_that_are_not_apple_loops_give_no_tags() {
        // A plain CAF without the metadata chunk.
        assert_eq!(read(caf(&[desc(44_100.0, b"lpcm", 4, 1)])), None);
        // Another uuid chunk (the beat markers, say) is not the metadata.
        let mut other = [7u8; 16].to_vec();
        other.extend_from_slice(&[0u8; 8]);
        assert_eq!(read(caf(&[chunk(b"uuid", &other)])), None);
        // Other formats, and bytes that are nothing at all.
        assert_eq!(read(b"RIFF....WAVE".to_vec()), None);
        assert_eq!(read(b"FORM\0\0\0\0AIFF".to_vec()), None);
        assert_eq!(read(Vec::new()), None);
        assert_eq!(read(vec![0xff; 200]), None);
        // A CAF version we do not know.
        let mut v = caf(&[meta(&BASS)]);
        v[5] = 9;
        assert_eq!(read(v), None);
    }

    #[test]
    fn damaged_files_never_panic() {
        let whole = caf(&[
            desc(44_100.0, b"aac ", 0, 1024),
            pakt(176_400),
            chunk(b"data", &[0u8; 32]),
            meta(&BASS),
        ]);
        // Every truncation reads without a panic, and the whole file reads.
        for n in 0..whole.len() {
            let _ = read(whole[..n].to_vec());
        }
        assert!(read(whole.clone()).is_some());
        // Every single wrong byte reads without a panic too.
        for i in 0..whole.len() {
            let mut bad = whole.clone();
            bad[i] ^= 0xff;
            let _ = read(bad);
        }
        // A chunk that claims more than the file holds, or a negative size.
        let mut huge = caf(&[meta(&BASS)]);
        huge[8 + 4..8 + 12].copy_from_slice(&i64::MAX.to_be_bytes());
        assert_eq!(read(huge), None);
        let mut negative = caf(&[meta(&BASS)]);
        negative[8 + 4..8 + 12].copy_from_slice(&(-5i64).to_be_bytes());
        assert_eq!(read(negative), None);
        // A pair count far larger than the data, and more pairs than the limit.
        let mut lying = LOOP_UUID.to_vec();
        lying.extend_from_slice(&u32::MAX.to_be_bytes());
        lying.extend_from_slice(b"category\0Bass\0");
        let tags = read(caf(&[chunk(b"uuid", &lying)])).unwrap();
        assert_eq!(tags.category, "Bass");
    }

    #[test]
    fn the_browser_line_and_search_use_the_tags() {
        let tags = LoopTags {
            category: "Bass".into(),
            subcategory: "Electric Bass".into(),
            genre: "Funk".into(),
            descriptors: vec!["Grooving".into()],
            key: "F#".into(),
            key_type: "major".into(),
            tempo: Some(127.6),
            ..LoopTags::default()
        };
        assert_eq!(tags.key_text(), "F#");
        assert_eq!(tags.summary(), "127.6 BPM · F# · Bass");
        for hit in [
            "bass",
            "electric",
            "funk",
            "groov",
            "f#",
            "127.6 bpm",
            "128 bpm",
        ] {
            assert!(tags.matches(hit), "{hit}");
        }
        assert!(!tags.matches("drums"));
        assert_eq!(LoopTags::default().summary(), "");
        assert!(!LoopTags::default().matches("x"));
    }

    #[test]
    fn only_caf_and_aiff_extensions_are_read_from_disk() {
        let dir = tempfile::tempdir().unwrap();
        let bytes = caf(&[meta(&BASS)]);
        let loop_file = dir.path().join("Funk Bass.CAF");
        std::fs::write(&loop_file, &bytes).unwrap();
        assert_eq!(
            read_file(&loop_file).map(|t| t.category),
            Some("Bass".into())
        );
        let wav = dir.path().join("x.wav");
        std::fs::write(&wav, &bytes).unwrap();
        assert_eq!(read_file(&wav), None, "the extension decides");
        assert_eq!(read_file(&dir.path().join("missing.caf")), None);
    }
}
