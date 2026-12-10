//! Seekable view of PCM CAF data. The CAF layout is documented by
//! geoffmyers/apple-loops-scripts (GPL-3.0).
use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use symphonia::core::io::MediaSource;

pub(super) fn source(mut file: File) -> io::Result<Box<dyn MediaSource>> {
    let len = file.metadata()?.len();
    let patch = eof_data_size(&mut file, len)?;
    file.rewind()?;
    if let Some((offset, size)) = patch {
        Ok(Box::new(EofData {
            file,
            offset,
            size: size.to_be_bytes(),
            len,
            pos: 0,
        }))
    } else {
        Ok(Box::new(file))
    }
}

// Symphonia 0.5 treats the samples after a -1 size as more chunk headers.
// A seekable file has a known length; present that size without copying its payload.
fn eof_data_size(file: &mut File, len: u64) -> io::Result<Option<(u64, i64)>> {
    if len < 20 {
        return Ok(None);
    }
    let mut header = [0; 8];
    file.read_exact(&mut header)?;
    if &header[..6] != b"caff\0\x01" {
        return Ok(None);
    }
    let mut pos = 8;
    let mut pcm = false;
    for _ in 0..512 {
        if len.saturating_sub(pos) < 12 {
            break;
        }
        file.seek(SeekFrom::Start(pos))?;
        let mut chunk = [0; 12];
        file.read_exact(&mut chunk)?;
        let size = i64::from_be_bytes(
            *chunk[4..]
                .first_chunk::<8>()
                .ok_or(io::ErrorKind::InvalidData)?,
        );
        let body = pos + 12;
        match &chunk[..4] {
            b"data" => {
                return Ok(if pcm && size == -1 && len - body >= 4 {
                    i64::try_from(len - body).ok().map(|size| (pos + 4, size))
                } else {
                    None
                });
            }
            b"desc" if size >= 32 && len - body >= 32 => {
                file.seek(SeekFrom::Current(8))?;
                let mut format = [0; 4];
                file.read_exact(&mut format)?;
                pcm = &format == b"lpcm";
            }
            _ => {}
        }
        let Some(next) = u64::try_from(size).ok().and_then(|n| body.checked_add(n)) else {
            break;
        };
        pos = next;
    }
    Ok(None)
}

struct EofData {
    file: File,
    offset: u64,
    size: [u8; 8],
    len: u64,
    pos: u64,
}

impl Read for EofData {
    fn read(&mut self, out: &mut [u8]) -> io::Result<usize> {
        let n = self.file.read(out)?;
        let end = self.pos + n as u64;
        let start = self.offset.max(self.pos);
        let stop = (self.offset + 8).min(end);
        if start < stop {
            out[(start - self.pos) as usize..(stop - self.pos) as usize].copy_from_slice(
                &self.size[(start - self.offset) as usize..(stop - self.offset) as usize],
            );
        }
        self.pos = end;
        Ok(n)
    }
}

impl Seek for EofData {
    fn seek(&mut self, seek: SeekFrom) -> io::Result<u64> {
        self.pos = self.file.seek(seek)?;
        Ok(self.pos)
    }
}

impl MediaSource for EofData {
    fn is_seekable(&self) -> bool {
        true
    }

    fn byte_len(&self) -> Option<u64> {
        Some(self.len)
    }
}
