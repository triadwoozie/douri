// SPDX-License-Identifier: GPL-3.0-or-later

//! Pure-Rust, bounds-checked parser for Surge XT `.wt` wavetable files (`vawt` format).
//!
//! Format specification (little-endian):
//! - Bytes 0..4:  Magic `"vawt"`
//! - Bytes 4..8:  `u32` samples per frame
//! - Bytes 8..10: `u16` number of frames
//! - Bytes 10..12: `u16` flags (`0x0004` = 16-bit signed integer PCM; otherwise 32-bit IEEE float)
//! - Bytes 12..:  Interleaved frames (`frame_count * sample_count` samples)

use std::fmt;

/// Magic header for Surge XT `.wt` wavetable files.
pub const WT_MAGIC: &[u8; 4] = b"vawt";
/// Header size in bytes.
pub const WT_HEADER_LEN: usize = 12;
/// Flag bit indicating 16-bit signed integer PCM samples instead of 32-bit float.
pub const WT_FLAG_INT16: u16 = 0x0004;
/// Upper bound on samples per frame to guard against malformed headers.
pub const MAX_SAMPLES_PER_FRAME: usize = 65_536;
/// Upper bound on frame count to guard against malformed headers.
pub const MAX_FRAMES: usize = 2_048;

/// Errors returned when parsing a `.wt` wavetable file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WtError {
    TooShort,
    InvalidMagic,
    InvalidDimensions {
        sample_count: u32,
        frame_count: u16,
    },
    TruncatedPayload {
        expected_bytes: usize,
        actual_bytes: usize,
    },
}

impl fmt::Display for WtError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooShort => write!(f, "wavetable file is shorter than 12-byte header"),
            Self::InvalidMagic => write!(f, "invalid wavetable magic (expected 'vawt')"),
            Self::InvalidDimensions {
                sample_count,
                frame_count,
            } => write!(
                f,
                "invalid wavetable dimensions: {sample_count} samples x {frame_count} frames"
            ),
            Self::TruncatedPayload {
                expected_bytes,
                actual_bytes,
            } => write!(
                f,
                "wavetable payload truncated: expected {expected_bytes} bytes, got {actual_bytes}"
            ),
        }
    }
}

impl std::error::Error for WtError {}

/// Decoded `.wt` wavetable frames normalized to `[-1.0, 1.0]`.
#[derive(Debug, Clone, PartialEq)]
pub struct WavetableData {
    pub sample_count: usize,
    pub frame_count: usize,
    pub is_int16: bool,
    pub frames: Vec<Vec<f32>>,
}

impl WavetableData {
    /// Parses a binary `.wt` (`vawt`) wavetable buffer with strict bounds checking.
    pub fn parse(bytes: &[u8]) -> Result<Self, WtError> {
        if bytes.len() < WT_HEADER_LEN {
            return Err(WtError::TooShort);
        }
        if &bytes[0..4] != WT_MAGIC {
            return Err(WtError::InvalidMagic);
        }

        let sample_count_u32 = u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let frame_count_u16 = u16::from_le_bytes([bytes[8], bytes[9]]);
        let flags = u16::from_le_bytes([bytes[10], bytes[11]]);

        let sample_count = sample_count_u32 as usize;
        let frame_count = frame_count_u16 as usize;
        if sample_count == 0
            || sample_count > MAX_SAMPLES_PER_FRAME
            || frame_count == 0
            || frame_count > MAX_FRAMES
        {
            return Err(WtError::InvalidDimensions {
                sample_count: sample_count_u32,
                frame_count: frame_count_u16,
            });
        }

        let is_int16 = (flags & WT_FLAG_INT16) != 0;
        let bytes_per_sample = if is_int16 { 2usize } else { 4usize };
        let total_samples =
            sample_count
                .checked_mul(frame_count)
                .ok_or(WtError::InvalidDimensions {
                    sample_count: sample_count_u32,
                    frame_count: frame_count_u16,
                })?;
        let payload_bytes =
            total_samples
                .checked_mul(bytes_per_sample)
                .ok_or(WtError::InvalidDimensions {
                    sample_count: sample_count_u32,
                    frame_count: frame_count_u16,
                })?;
        let expected_bytes =
            WT_HEADER_LEN
                .checked_add(payload_bytes)
                .ok_or(WtError::InvalidDimensions {
                    sample_count: sample_count_u32,
                    frame_count: frame_count_u16,
                })?;

        if bytes.len() < expected_bytes {
            return Err(WtError::TruncatedPayload {
                expected_bytes,
                actual_bytes: bytes.len(),
            });
        }

        let mut frames = Vec::with_capacity(frame_count);
        let payload = &bytes[WT_HEADER_LEN..expected_bytes];
        let mut offset = 0usize;

        for _ in 0..frame_count {
            let mut frame = Vec::with_capacity(sample_count);
            for _ in 0..sample_count {
                let sample = if is_int16 {
                    let raw = i16::from_le_bytes([payload[offset], payload[offset + 1]]);
                    offset += 2;
                    (f32::from(raw) / 32_768.0).clamp(-1.0, 1.0)
                } else {
                    let raw = f32::from_le_bytes([
                        payload[offset],
                        payload[offset + 1],
                        payload[offset + 2],
                        payload[offset + 3],
                    ]);
                    offset += 4;
                    if raw.is_finite() {
                        raw.clamp(-1.0, 1.0)
                    } else {
                        0.0
                    }
                };
                frame.push(sample);
            }
            frames.push(frame);
        }

        Ok(Self {
            sample_count,
            frame_count,
            is_int16,
            frames,
        })
    }

    /// Resamples `frame_idx` into `out` using linear interpolation without allocating.
    pub fn resample_into(&self, frame_idx: usize, out: &mut [f32]) {
        if out.is_empty() || self.frames.is_empty() {
            return;
        }
        let frame = &self.frames[frame_idx.min(self.frames.len() - 1)];
        let src_len = frame.len();
        if src_len == 0 {
            out.fill(0.0);
            return;
        }
        let dst_len = out.len();
        for (i, slot) in out.iter_mut().enumerate() {
            let pos = (i as f32 / dst_len as f32) * src_len as f32;
            let idx0 = (pos as usize) % src_len;
            let idx1 = (idx0 + 1) % src_len;
            let frac = pos.fract();
            *slot = frame[idx0] + (frame[idx1] - frame[idx0]) * frac;
        }
    }

    /// Resamples `frame_idx` to a new `Vec<f32>` of length `out_len`.
    pub fn resample_frame(&self, frame_idx: usize, out_len: usize) -> Vec<f32> {
        let mut out = vec![0.0f32; out_len];
        self.resample_into(frame_idx, &mut out);
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_wt_header(sample_count: u32, frame_count: u16, flags: u16) -> Vec<u8> {
        let mut buf = Vec::with_capacity(12);
        buf.extend_from_slice(WT_MAGIC);
        buf.extend_from_slice(&sample_count.to_le_bytes());
        buf.extend_from_slice(&frame_count.to_le_bytes());
        buf.extend_from_slice(&flags.to_le_bytes());
        buf
    }

    #[test]
    fn parses_float32_wt_and_resamples() {
        let mut bytes = build_wt_header(4, 2, 0);
        for v in [0.0f32, 0.5, 0.0, -0.5, 1.0, 1.0, -1.0, -1.0] {
            bytes.extend_from_slice(&v.to_le_bytes());
        }
        let wt = WavetableData::parse(&bytes).expect("valid float32 wt");
        assert_eq!(wt.sample_count, 4);
        assert_eq!(wt.frame_count, 2);
        assert!(!wt.is_int16);
        assert_eq!(wt.frames[0], vec![0.0, 0.5, 0.0, -0.5]);
        assert_eq!(wt.frames[1], vec![1.0, 1.0, -1.0, -1.0]);

        let resampled = wt.resample_frame(0, 8);
        assert_eq!(resampled.len(), 8);
        assert!((resampled[0] - 0.0).abs() < 1e-6);
        assert!((resampled[2] - 0.5).abs() < 1e-6);
    }

    #[test]
    fn parses_int16_wt() {
        let mut bytes = build_wt_header(2, 1, WT_FLAG_INT16);
        bytes.extend_from_slice(&16384i16.to_le_bytes());
        bytes.extend_from_slice(&(-32768i16).to_le_bytes());
        let wt = WavetableData::parse(&bytes).expect("valid int16 wt");
        assert!(wt.is_int16);
        assert!((wt.frames[0][0] - 0.5).abs() < 1e-4);
        assert!((wt.frames[0][1] - (-1.0)).abs() < 1e-4);
    }

    #[test]
    fn rejects_invalid_and_truncated_wt() {
        assert_eq!(WavetableData::parse(b"short"), Err(WtError::TooShort));
        assert_eq!(
            WavetableData::parse(b"RIFF00000000"),
            Err(WtError::InvalidMagic)
        );
        let zero_dim = build_wt_header(0, 1, 0);
        assert_eq!(
            WavetableData::parse(&zero_dim),
            Err(WtError::InvalidDimensions {
                sample_count: 0,
                frame_count: 1
            })
        );
        let trunc = build_wt_header(16, 2, 0);
        assert!(matches!(
            WavetableData::parse(&trunc),
            Err(WtError::TruncatedPayload { .. })
        ));
    }
}
