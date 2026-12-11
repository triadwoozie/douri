//! Bounded RIFF access for sampler formats, used only by loading threads.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

pub(super) fn read_bounded(path: &Path, limit: u64) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|file| file.take(limit + 1).read_to_end(&mut bytes))
        .map_err(|err| format!("{}: {err}", path.display()))?;
    if bytes.len() as u64 > limit {
        return Err(format!(
            "{} exceeds the instrument size limit",
            path.display()
        ));
    }
    Ok(bytes)
}

fn word<const N: usize>(data: &[u8], at: usize) -> Result<[u8; N], String> {
    data.get(at..)
        .and_then(|d| d.first_chunk())
        .copied()
        .ok_or_else(|| "truncated RIFF field".into())
}

pub(super) fn u16_at(data: &[u8], at: usize) -> Result<u16, String> {
    word(data, at).map(u16::from_le_bytes)
}

pub(super) fn i16_at(data: &[u8], at: usize) -> Result<i16, String> {
    word(data, at).map(i16::from_le_bytes)
}

pub(super) fn u32_at(data: &[u8], at: usize) -> Result<u32, String> {
    word(data, at).map(u32::from_le_bytes)
}

pub(super) fn body<'a>(
    bytes: &'a [u8],
    kind: &[u8; 4],
    allow_zero: bool,
) -> Result<&'a [u8], String> {
    if bytes.get(..4) != Some(b"RIFF") || bytes.get(8..12) != Some(kind) {
        return Err(format!("expected RIFF {}", String::from_utf8_lossy(kind)));
    }
    let declared = u32_at(bytes, 4)? as usize;
    if declared == 0 && allow_zero {
        return Ok(&bytes[12..]);
    }
    let end = declared.checked_add(8).ok_or("RIFF size overflow")?;
    bytes
        .get(12..end)
        .ok_or_else(|| "truncated RIFF container".into())
}

#[derive(Clone, Copy)]
pub(super) struct Chunk<'a> {
    pub id: [u8; 4],
    pub offset: usize,
    pub data: &'a [u8],
}

impl<'a> Chunk<'a> {
    pub fn list(self, kind: &[u8; 4]) -> Option<&'a [u8]> {
        (self.id == *b"LIST" && self.data.starts_with(kind)).then(|| &self.data[4..])
    }
}

pub(super) fn chunks(data: &[u8]) -> impl Iterator<Item = Result<Chunk<'_>, String>> {
    let mut offset = 0usize;
    std::iter::from_fn(move || {
        if offset >= data.len() {
            return None;
        }
        let result = (|| {
            let head = data.get(offset..).ok_or("invalid RIFF offset")?;
            let id = word(head, 0)?;
            let size = u32_at(head, 4)? as usize;
            let end = size.checked_add(8).ok_or("RIFF chunk size overflow")?;
            let content = head.get(8..end).ok_or("truncated RIFF chunk")?;
            let start = offset;
            offset = offset
                .checked_add(end)
                .and_then(|n| n.checked_add(size % 2))
                .filter(|&n| n <= data.len())
                .ok_or("missing RIFF chunk padding")?;
            Ok(Chunk {
                id,
                offset: start,
                data: content,
            })
        })();
        if result.is_err() {
            offset = data.len();
        }
        Some(result)
    })
}

pub(super) fn find<'a>(data: &'a [u8], id: &[u8; 4]) -> Result<Option<&'a [u8]>, String> {
    for item in chunks(data) {
        let item = item?;
        if item.id == *id {
            return Ok(Some(item.data));
        }
    }
    Ok(None)
}

pub(super) fn list<'a>(data: &'a [u8], id: &[u8; 4]) -> Result<Option<&'a [u8]>, String> {
    for item in chunks(data) {
        if let Some(contents) = item?.list(id) {
            return Ok(Some(contents));
        }
    }
    Ok(None)
}

pub(super) fn local_sample(dir: &Path, relative: &str) -> Option<PathBuf> {
    if relative.is_empty()
        || relative.contains(['\\', ':'])
        || !Path::new(relative)
            .components()
            .all(|c| matches!(c, Component::Normal(_) | Component::CurDir))
    {
        return None;
    }
    let base = dir.canonicalize().ok()?;
    let candidate = base.join(relative).canonicalize().ok()?;
    (candidate.starts_with(base) && candidate.is_file()).then_some(candidate)
}

pub(super) fn sample_by_name(dir: &Path, name: &str) -> Option<PathBuf> {
    if name.contains(['/', '\\', ':']) || matches!(name, "." | ".." | "") {
        return None;
    }
    let wav = if name.to_ascii_lowercase().ends_with(".wav") {
        name.to_owned()
    } else {
        format!("{name}.wav")
    };
    for folder in [Path::new(""), Path::new("Samples")] {
        if let Some(path) = local_sample(dir, folder.join(&wav).to_str()?) {
            return Some(path);
        }
        if let Ok(files) = std::fs::read_dir(dir.join(folder)) {
            for entry in files.filter_map(Result::ok) {
                if entry
                    .file_name()
                    .to_string_lossy()
                    .eq_ignore_ascii_case(&wav)
                {
                    return local_sample(dir, folder.join(entry.file_name()).to_str()?);
                }
            }
        }
    }
    None
}

/// Reads just the sampler header of a linked WAV, without copying its PCM.
pub(super) fn wave_sampler(path: &Path) -> Result<Option<[u8; 60]>, String> {
    let read = || -> std::io::Result<Option<[u8; 60]>> {
        let mut file = std::fs::File::open(path)?;
        let mut header = [0; 12];
        file.read_exact(&mut header)?;
        if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
            return Ok(None);
        }
        let mut left = file.metadata()?.len().saturating_sub(12);
        while left >= 8 {
            let mut head = [0; 8];
            file.read_exact(&mut head)?;
            let size = u64::from(u32::from_le_bytes([head[4], head[5], head[6], head[7]]));
            let stride = size + (size & 1);
            if stride > left - 8 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::InvalidData,
                    "truncated WAV",
                ));
            }
            if &head[..4] == b"smpl" {
                if size < 36 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "truncated WAV sampler header",
                    ));
                }
                let mut sample = [0; 60];
                file.read_exact(&mut sample[..size.min(60) as usize])?;
                if sample[28..32] != [0; 4] && size < 60 {
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::InvalidData,
                        "truncated WAV loop",
                    ));
                }
                return Ok(Some(sample));
            }
            file.seek(SeekFrom::Current(stride as i64))?;
            left -= 8 + stride;
        }
        Ok(None)
    };
    read().map_err(|err| format!("{}: {err}", path.display()))
}
