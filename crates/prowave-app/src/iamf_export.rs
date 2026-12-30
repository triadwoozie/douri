// crates/prowave-app/src/iamf_export.rs
// SPDX-License-Identifier: GPL-3.0-or-later

//! Minimal IAMF (Immersive Audio Model and Formats) OBU container writer.
//!
//! This module produces a syntactically valid, intentionally minimal IAMF
//! stream: a sequence header OBU followed by a single audio frame OBU. It is
//! a stub intended for pipeline plumbing and round-trip testing; full codec
//! configuration and mix presentation OBUs are out of scope.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;

/// IAMF OBU type codes.
#[repr(u8)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ObuType {
    CodecConfig = 0,
    AudioElement = 1,
    MixPresentation = 2,
    ParameterBlock = 3,
    TemporalDelimiter = 4,
    AudioFrame = 5,
    SequenceHeader = 31,
}

/// Encode a non-negative integer as unsigned LEB128.
pub fn encode_leb128(mut v: u64) -> Vec<u8> {
    let mut out = Vec::with_capacity(10);
    loop {
        let byte = (v & 0x7f) as u8;
        v >>= 7;
        if v == 0 {
            out.push(byte);
            break;
        }
        out.push(byte | 0x80);
    }
    out
}

/// Write a single OBU: one header byte, the LEB128 payload size, then the
/// payload itself.
pub fn write_obu(obu_type: ObuType, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 11);
    out.push((obu_type as u8) << 3);
    out.extend_from_slice(&encode_leb128(payload.len() as u64));
    out.extend_from_slice(payload);
    out
}

/// A single point in a spatial automation lane.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SpatialPoint {
    pub beat: f64,
    pub azimuth_deg: f32,
    pub elevation_deg: f32,
    pub distance: f32,
}

/// A beat-ordered lane of spatial points with linear interpolation.
#[derive(Clone, Debug, Default)]
pub struct SpatialLane {
    pub points: Vec<SpatialPoint>,
}

impl SpatialLane {
    /// Insert a point, clamping its angular and distance ranges, keeping the
    /// lane sorted by beat.
    pub fn push(&mut self, mut pt: SpatialPoint) {
        pt.azimuth_deg = clamp_f32(pt.azimuth_deg, -180.0, 180.0);
        pt.elevation_deg = clamp_f32(pt.elevation_deg, -90.0, 90.0);
        pt.distance = clamp_f32(pt.distance, 0.1, 10.0);

        let idx = self
            .points
            .binary_search_by(|p| p.beat.partial_cmp(&pt.beat).unwrap_or(std::cmp::Ordering::Equal))
            .unwrap_or_else(|i| i);
        self.points.insert(idx, pt);
    }

    /// Linearly interpolate the lane at `beat`. Returns the nearest stored
    /// point when the lane is empty or the query lies outside its range.
    pub fn sample_at(&self, beat: f64) -> SpatialPoint {
        match self.points.len() {
            0 => SpatialPoint {
                beat: 0.0,
                azimuth_deg: 0.0,
                elevation_deg: 0.0,
                distance: 1.0,
            },
            1 => self.points[0],
            _ => {
                if beat <= self.points[0].beat {
                    return self.points[0];
                }
                if beat >= self.points[self.points.len() - 1].beat {
                    return self.points[self.points.len() - 1];
                }

                let mut hi = 1usize;
                let mut lo = 0usize;
                while hi < self.points.len() {
                    if self.points[hi].beat > beat {
                        break;
                    }
                    lo = hi;
                    hi += 1;
                }

                let a = self.points[lo];
                let b = self.points[hi];
                let span = b.beat - a.beat;
                let t = if span > 0.0 { (beat - a.beat) / span } else { 0.0 };

                SpatialPoint {
                    beat,
                    azimuth_deg: lerp_f32(a.azimuth_deg, b.azimuth_deg, t),
                    elevation_deg: lerp_f32(a.elevation_deg, b.elevation_deg, t),
                    distance: lerp_f32(a.distance, b.distance, t),
                }
            }
        }
    }
}

/// Build the IAMF sequence header OBU for the given profile.
pub fn build_iamf_sequence_header(profile: u8) -> Vec<u8> {
    let mut payload = Vec::with_capacity(5);
    payload.extend_from_slice(b"iamf");
    payload.push(profile);
    payload.push(profile);
    write_obu(ObuType::SequenceHeader, &payload)
}

/// Write a minimal IAMF stub file to `path`, returning the number of bytes
/// written.
pub fn export_iamf_stub_file(path: &Path, channels: u8, sample_rate: u32) -> std::io::Result<usize> {
    let mut header = build_iamf_sequence_header(1);

    let mut frame = Vec::with_capacity(6);
    frame.push(channels);
    frame.extend_from_slice(&sample_rate.to_be_bytes());
    let frame_obu = write_obu(ObuType::AudioFrame, &frame);

    let file = File::create(path)?;
    let mut writer = BufWriter::new(file);
    writer.write_all(&header)?;
    writer.write_all(&frame_obu)?;
    writer.flush()?;

    let written = header.len() + frame_obu.len();
    Ok(written)
}

fn clamp_f32(v: f32, lo: f32, hi: f32) -> f32 {
    if v < lo {
        lo
    } else if v > hi {
        hi
    } else {
        v
    }
}

fn lerp_f32(a: f32, b: f32, t: f64) -> f32 {
    let t = clamp_f32(t as f32, 0.0, 1.0);
    a + (b - a) * t
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn leb128_small_values() {
        assert_eq!(encode_leb128(0), vec![0]);
        assert_eq!(encode_leb128(1), vec![1]);
        assert_eq!(encode_leb128(127), vec![127]);
    }

    #[test]
    fn leb128_multibyte_values() {
        assert_eq!(encode_leb128(128), vec![0x80, 0x01]);
        assert_eq!(encode_leb128(300), vec![0xac, 0x02]);
        assert_eq!(encode_leb128(u64::MAX), vec![0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0xff, 0x01]);
    }

    #[test]
    fn sequence_header_contains_fourcc() {
        let obu = build_iamf_sequence_header(7);
        assert_eq!(obu[0], (ObuType::SequenceHeader as u8) << 3);
        let size = obu[1] as usize;
        assert_eq!(size, 6);
        assert_eq!(&obu[2..6], b"iamf");
        assert_eq!(obu[6], 7);
        assert_eq!(obu[7], 7);
    }

    #[test]
    fn lane_sorts_and_clamps() {
        let mut lane = SpatialLane::default();
        lane.push(SpatialPoint { beat: 4.0, azimuth_deg: 999.0, elevation_deg: -200.0, distance: 99.0 });
        lane.push(SpatialPoint { beat: 0.0, azimuth_deg: 0.0, elevation_deg: 0.0, distance: 1.0 });

        assert_eq!(lane.points.len(), 2);
        assert_eq!(lane.points[0].beat, 0.0);
        assert_eq!(lane.points[1].beat, 4.0);
        assert_eq!(lane.points[1].azimuth_deg, 180.0);
        assert_eq!(lane.points[1].elevation_deg, -90.0);
        assert_eq!(lane.points[1].distance, 10.0);
    }

    #[test]
    fn sample_at_interpolates() {
        let mut lane = SpatialLane::default();
        lane.push(SpatialPoint { beat: 0.0, azimuth_deg: 0.0, elevation_deg: 0.0, distance: 1.0 });
        lane.push(SpatialPoint { beat: 8.0, azimuth_deg: 90.0, elevation_deg: 30.0, distance: 5.0 });

        let mid = lane.sample_at(4.0);
        assert_eq!(mid.beat, 4.0);
        assert!((mid.azimuth_deg - 45.0).abs() < 1e-4);
        assert!((mid.elevation_deg - 15.0).abs() < 1e-4);
        assert!((mid.distance - 3.0).abs() < 1e-4);

        let before = lane.sample_at(-10.0);
        assert_eq!(before.azimuth_deg, 0.0);
        let after = lane.sample_at(100.0);
        assert_eq!(after.azimuth_deg, 90.0);
    }

    #[test]
    fn sample_at_empty_lane() {
        let lane = SpatialLane::default();
        let pt = lane.sample_at(2.0);
        assert_eq!(pt.beat, 0.0);
        assert_eq!(pt.distance, 1.0);
    }
}
