// SPDX-License-Identifier: GPL-3.0-or-later
//
// Model architecture and `.namb` binary container specification adapted from:
// - tone-3000/nam-a2-engine (MIT License, Copyright (c) 2026 TONE3000)
// - tone-3000/nam-binary-loader (MIT License, Copyright (c) 2026 TONE3000)
//
// Pure-Rust scalar implementation with zero C/C++ linkage and allocation-free `process_sample`.

use std::fmt;

pub const NUM_LAYERS: usize = 23;
pub const HEAD_KERNEL: usize = 16;
pub const MAX_CHANNELS: usize = 8;
pub const MAX_KERNEL: usize = 15;
pub const LITE_CHANNELS: usize = 3;
pub const FULL_CHANNELS: usize = 8;
pub const LITE_WEIGHTS: usize = 1_871;
pub const FULL_WEIGHTS: usize = 12_146;
pub const PREWARM_SAMPLES: usize = 6_347;
pub const MAX_NAM_FILE_BYTES: usize = 16 * 1024 * 1024;
const LEAKY_SLOPE: f32 = 0.01;

const NAMB_MAGIC: u32 = 0x4E41_4D42; // "NAMB"
const NAMB_FORMAT_VERSION: u16 = 1;
const NAMB_HEADER_SIZE: usize = 32;
const NAMB_METADATA_SIZE: usize = 48;
const NAMB_MODEL_BLOCK_OFF: usize = NAMB_HEADER_SIZE + NAMB_METADATA_SIZE;
const NAMB_ARCH_WAVENET: u8 = 3;

pub const KERNEL_SIZES: [usize; NUM_LAYERS] = [
    6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 6, 15, 15, 6, 6, 6, 6, 6, 6, 6,
];
pub const DILATIONS: [usize; NUM_LAYERS] = [
    1, 3, 7, 17, 41, 101, 239, 1, 3, 7, 17, 41, 101, 239, 1, 13, 1, 3, 7, 17, 41, 101, 239,
];

/// Errors returned when parsing or validating a `.nam` / `.namb` capture.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NamError {
    TooLarge,
    TooShort,
    InvalidMagic,
    UnsupportedVersion(u16),
    Truncated,
    BadCrc,
    UnsupportedArchitecture(String),
    InvalidSampleRate(u32),
    InvalidWeightCount { expected: usize, actual: usize },
    NonFiniteWeight,
}

impl fmt::Display for NamError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLarge => write!(f, "capture file exceeds 16 MB limit"),
            Self::TooShort => write!(f, "capture file is too short"),
            Self::InvalidMagic => write!(f, "invalid .namb magic header"),
            Self::UnsupportedVersion(v) => write!(f, "unsupported .namb format version {v}"),
            Self::Truncated => write!(f, "capture file is truncated"),
            Self::BadCrc => write!(f, ".namb CRC32 checksum mismatch"),
            Self::UnsupportedArchitecture(msg) => write!(f, "unsupported capture: {msg}"),
            Self::InvalidSampleRate(sr) => write!(f, "unsupported sample rate {sr} Hz"),
            Self::InvalidWeightCount { expected, actual } => {
                write!(f, "expected {expected} weights, found {actual}")
            }
            Self::NonFiniteWeight => write!(f, "capture contains NaN or Inf weight"),
        }
    }
}

impl std::error::Error for NamError {}

/// Expected float32 weight count for A2-Lite (3 ch) or A2-Full (8 ch).
pub fn expected_weight_count(channels: usize) -> Option<usize> {
    match channels {
        LITE_CHANNELS => Some(LITE_WEIGHTS),
        FULL_CHANNELS => Some(FULL_WEIGHTS),
        _ => None,
    }
}

#[inline]
fn crc32_byte(crc: u32, b: u8) -> u32 {
    let mut c = (crc ^ u32::from(b)) & 0xFF;
    for _ in 0..8 {
        c = if (c & 1) != 0 {
            (c >> 1) ^ 0xEDB8_8320
        } else {
            c >> 1
        };
    }
    c ^ (crc >> 8)
}

fn verify_namb_crc(bytes: &[u8], total_size: usize) -> Result<(), NamError> {
    if bytes.len() < NAMB_HEADER_SIZE || total_size < NAMB_HEADER_SIZE || total_size > bytes.len() {
        return Err(NamError::Truncated);
    }
    let stored = u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]);
    let mut crc = 0xFFFF_FFFFu32;
    for (i, &b) in bytes[..total_size].iter().enumerate() {
        if (24..28).contains(&i) {
            continue;
        }
        crc = crc32_byte(crc, b);
    }
    if (!crc) != stored {
        return Err(NamError::BadCrc);
    }
    Ok(())
}

#[inline]
fn rd_u16(bytes: &[u8], off: usize) -> Result<u16, NamError> {
    let s = bytes.get(off..off + 2).ok_or(NamError::Truncated)?;
    Ok(u16::from_le_bytes([s[0], s[1]]))
}

#[inline]
fn rd_u32(bytes: &[u8], off: usize) -> Result<u32, NamError> {
    let s = bytes.get(off..off + 4).ok_or(NamError::Truncated)?;
    Ok(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

#[inline]
fn rd_f64(bytes: &[u8], off: usize) -> Result<f64, NamError> {
    let s = bytes.get(off..off + 8).ok_or(NamError::Truncated)?;
    Ok(f64::from_le_bytes([
        s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7],
    ]))
}

#[derive(Clone, Debug)]
struct Layer {
    kernel_size: usize,
    dilation: usize,
    history_len: usize,
    pos: usize,
    history: Vec<f32>,
    conv: Vec<f32>, // [k][i][j] sized MAX_KERNEL * C * C or kernel_size * C * C
    conv_bias: [f32; MAX_CHANNELS],
    mixin: [f32; MAX_CHANNELS],
    layer1x1: [f32; MAX_CHANNELS * MAX_CHANNELS], // [i * C + j]
    layer1x1_bias: [f32; MAX_CHANNELS],
}

/// Pre-allocated pure-Rust NAM A2-Lite / A2-Full inference engine.
/// All memory is allocated in constructors off the audio thread; `process_sample` never allocates.
#[derive(Clone, Debug)]
pub struct NamModel {
    channels: usize,
    sample_rate: u32,
    rechannel: [f32; MAX_CHANNELS],
    layers: Vec<Layer>,
    head: [[f32; MAX_CHANNELS]; HEAD_KERNEL],
    head_bias: f32,
    head_scale: f32,
    head_history: [[f32; MAX_CHANNELS]; HEAD_KERNEL],
    head_pos: usize,
}

impl NamModel {
    /// Builds an A2-Lite (`channels = 3`) or A2-Full (`channels = 8`) model from validated weights.
    /// Allocates history/weight buffers off-thread.
    pub fn from_weights(
        channels: usize,
        sample_rate: u32,
        weights: &[f32],
    ) -> Result<Self, NamError> {
        let expected = expected_weight_count(channels)
            .ok_or_else(|| NamError::UnsupportedArchitecture(format!("{channels} channels")))?;
        if weights.len() != expected {
            return Err(NamError::InvalidWeightCount {
                expected,
                actual: weights.len(),
            });
        }
        if sample_rate != 0 && !(44_100..=96_000).contains(&sample_rate) {
            return Err(NamError::InvalidSampleRate(sample_rate));
        }
        if weights.iter().any(|w| !w.is_finite()) {
            return Err(NamError::NonFiniteWeight);
        }

        let mut wi = 0usize;
        let mut take = || -> f32 {
            let v = weights[wi];
            wi += 1;
            v
        };

        let mut rechannel = [0.0f32; MAX_CHANNELS];
        for r in &mut rechannel[..channels] {
            *r = take();
        }

        let mut layers = Vec::with_capacity(NUM_LAYERS);
        for l in 0..NUM_LAYERS {
            let kernel_size = KERNEL_SIZES[l];
            let dilation = DILATIONS[l];
            let history_len = (kernel_size - 1) * dilation + 1;
            let mut conv = vec![0.0f32; kernel_size * channels * channels];
            // Weight stream order: out channel i, in channel j, tap k.
            for i in 0..channels {
                for j in 0..channels {
                    for k in 0..kernel_size {
                        conv[(k * channels + i) * channels + j] = take();
                    }
                }
            }
            let mut conv_bias = [0.0f32; MAX_CHANNELS];
            for b in &mut conv_bias[..channels] {
                *b = take();
            }
            let mut mixin = [0.0f32; MAX_CHANNELS];
            for m in &mut mixin[..channels] {
                *m = take();
            }
            let mut layer1x1 = [0.0f32; MAX_CHANNELS * MAX_CHANNELS];
            for i in 0..channels {
                for j in 0..channels {
                    layer1x1[i * channels + j] = take();
                }
            }
            let mut layer1x1_bias = [0.0f32; MAX_CHANNELS];
            for b in &mut layer1x1_bias[..channels] {
                *b = take();
            }
            layers.push(Layer {
                kernel_size,
                dilation,
                history_len,
                pos: 0,
                history: vec![0.0f32; history_len * channels],
                conv,
                conv_bias,
                mixin,
                layer1x1,
                layer1x1_bias,
            });
        }

        let mut head = [[0.0f32; MAX_CHANNELS]; HEAD_KERNEL];
        for j in 0..channels {
            for k in 0..HEAD_KERNEL {
                head[k][j] = take();
            }
        }
        let head_bias = take();
        let head_scale = take();

        Ok(Self {
            channels,
            sample_rate: if sample_rate == 0 {
                48_000
            } else {
                sample_rate
            },
            rechannel,
            layers,
            head,
            head_bias,
            head_scale,
            head_history: [[0.0f32; MAX_CHANNELS]; HEAD_KERNEL],
            head_pos: 0,
        })
    }

    /// Parses and validates a binary `.namb` capture file (with IEEE 802.3 CRC32 verification).
    pub fn from_namb_bytes(bytes: &[u8]) -> Result<Self, NamError> {
        if bytes.len() > MAX_NAM_FILE_BYTES {
            return Err(NamError::TooLarge);
        }
        if bytes.len() < NAMB_MODEL_BLOCK_OFF {
            return Err(NamError::TooShort);
        }
        if rd_u32(bytes, 0)? != NAMB_MAGIC {
            return Err(NamError::InvalidMagic);
        }
        let version = rd_u16(bytes, 4)?;
        if version != NAMB_FORMAT_VERSION {
            return Err(NamError::UnsupportedVersion(version));
        }
        let total_size = rd_u32(bytes, 8)? as usize;
        let weights_off = rd_u32(bytes, 12)? as usize;
        let weight_count = rd_u32(bytes, 16)? as usize;

        if total_size < NAMB_MODEL_BLOCK_OFF || total_size > bytes.len() {
            return Err(NamError::Truncated);
        }
        verify_namb_crc(bytes, total_size)?;

        let weights_bytes = weight_count.checked_mul(4).ok_or(NamError::Truncated)?;
        let weights_end = weights_off
            .checked_add(weights_bytes)
            .ok_or(NamError::Truncated)?;
        if weights_end > total_size {
            return Err(NamError::Truncated);
        }

        let sr_f64 = rd_f64(bytes, NAMB_HEADER_SIZE + 4)?;
        let sample_rate = if sr_f64.is_finite() && sr_f64 > 0.0 {
            sr_f64.round() as u32
        } else {
            48_000
        };

        let arch = *bytes.get(NAMB_MODEL_BLOCK_OFF).ok_or(NamError::Truncated)?;
        if arch != NAMB_ARCH_WAVENET {
            return Err(NamError::UnsupportedArchitecture(format!("arch id {arch}")));
        }

        let wn = NAMB_MODEL_BLOCK_OFF + 4;
        if wn + 4 > total_size {
            return Err(NamError::Truncated);
        }
        let in_channels = bytes[wn];
        let num_layer_arrays = bytes[wn + 2];
        let has_condition_dsp = bytes[wn + 3];
        if in_channels != 1 || num_layer_arrays != 1 || has_condition_dsp != 0 {
            return Err(NamError::UnsupportedArchitecture(
                "only A2-Lite / A2-Full single-array WaveNet captures are supported".into(),
            ));
        }

        let la = wn + 4;
        if la + 18 > total_size {
            return Err(NamError::Truncated);
        }
        let channels = rd_u16(bytes, la + 6)? as usize;
        let head_ks = rd_u16(bytes, la + 10)? as usize;
        let num_layers = bytes[la + 13] as usize;
        if num_layers != NUM_LAYERS || head_ks != HEAD_KERNEL {
            return Err(NamError::UnsupportedArchitecture(format!(
                "expected {NUM_LAYERS} layers & head kernel {HEAD_KERNEL}, got {num_layers} / {head_ks}"
            )));
        }

        let mut weights = Vec::with_capacity(weight_count);
        let mut off = weights_off;
        for _ in 0..weight_count {
            let s = &bytes[off..off + 4];
            weights.push(f32::from_le_bytes([s[0], s[1], s[2], s[3]]));
            off += 4;
        }
        Self::from_weights(channels, sample_rate, &weights)
    }

    pub fn channels(&self) -> usize {
        self.channels
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn architecture_name(&self) -> &'static str {
        if self.channels == LITE_CHANNELS {
            "A2-Lite (3ch)"
        } else {
            "A2-Full (8ch)"
        }
    }

    /// Clears all delay-line history deterministically.
    pub fn reset(&mut self) {
        for layer in &mut self.layers {
            layer.history.fill(0.0);
            layer.pos = 0;
        }
        self.head_history = [[0.0; MAX_CHANNELS]; HEAD_KERNEL];
        self.head_pos = 0;
    }

    /// Settles the internal state with silence off-thread to prevent startup transients.
    pub fn prewarm(&mut self) {
        for _ in 0..PREWARM_SAMPLES {
            let _ = self.process_sample(0.0);
        }
    }

    /// Processes a single mono sample with zero heap allocation and no panics.
    #[inline]
    pub fn process_sample(&mut self, input: f32) -> f32 {
        let c = self.channels;
        let x = if input.is_finite() { input } else { 0.0 };
        let mut h = [0.0f32; MAX_CHANNELS];
        let mut head_sum = [0.0f32; MAX_CHANNELS];

        for i in 0..c {
            h[i] = self.rechannel[i] * x;
        }

        for layer in &mut self.layers {
            let h_off = layer.pos * c;
            layer.history[h_off..h_off + c].copy_from_slice(&h[..c]);

            let mut a = [0.0f32; MAX_CHANNELS];
            for i in 0..c {
                let mut z = layer.conv_bias[i] + layer.mixin[i] * x;
                for k in 0..layer.kernel_size {
                    let ago = (layer.kernel_size - 1 - k) * layer.dilation;
                    let at = (layer.pos + layer.history_len - ago) % layer.history_len;
                    let past = &layer.history[at * c..at * c + c];
                    let w_row = &layer.conv[(k * c + i) * c..(k * c + i) * c + c];
                    for j in 0..c {
                        z += w_row[j] * past[j];
                    }
                }
                a[i] = if z >= 0.0 { z } else { LEAKY_SLOPE * z };
            }

            for i in 0..c {
                head_sum[i] += a[i];
                let mut r = layer.layer1x1_bias[i];
                for j in 0..c {
                    r += layer.layer1x1[i * c + j] * a[j];
                }
                h[i] += r;
            }
            layer.pos = (layer.pos + 1) % layer.history_len;
        }

        self.head_history[self.head_pos][..c].copy_from_slice(&head_sum[..c]);
        let mut y = self.head_bias;
        for k in 0..HEAD_KERNEL {
            let ago = HEAD_KERNEL - 1 - k;
            let at = (self.head_pos + HEAD_KERNEL - ago) % HEAD_KERNEL;
            let past = &self.head_history[at];
            for j in 0..c {
                y += self.head[k][j] * past[j];
            }
        }
        self.head_pos = (self.head_pos + 1) % HEAD_KERNEL;
        let out = y * self.head_scale;
        if out.is_finite() && out.abs() >= 1e-20 {
            out.clamp(-8.0, 8.0)
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weight_counts_match_a2_spec() {
        assert_eq!(expected_weight_count(LITE_CHANNELS), Some(1_871));
        assert_eq!(expected_weight_count(FULL_CHANNELS), Some(12_146));
        assert_eq!(expected_weight_count(5), None);
    }

    #[test]
    fn rejects_malformed_namb_inputs() {
        assert_eq!(
            NamModel::from_namb_bytes(b"tiny").unwrap_err(),
            NamError::TooShort
        );
        let mut bad = vec![0u8; 128];
        bad[0..4].copy_from_slice(b"NOPE");
        assert_eq!(
            NamModel::from_namb_bytes(&bad).unwrap_err(),
            NamError::InvalidMagic
        );
        assert!(matches!(
            NamModel::from_weights(LITE_CHANNELS, 48_000, &[0.0; 10]),
            Err(NamError::InvalidWeightCount { .. })
        ));
    }

    #[test]
    fn synthetic_a2_lite_is_deterministic_finite_and_no_alloc() {
        let mut weights = vec![0.0f32; LITE_WEIGHTS];
        weights[0] = 1.0;
        weights[LITE_WEIGHTS - 1] = 1.0; // head_scale
        let mut m = NamModel::from_weights(LITE_CHANNELS, 48_000, &weights).expect("valid");
        assert_eq!(m.architecture_name(), "A2-Lite (3ch)");
        assert_no_alloc::assert_no_alloc(|| {
            for i in 0..64 {
                let x = if i == 0 { 0.5 } else { 0.0 };
                let y = m.process_sample(x);
                assert!(y.is_finite());
            }
        });
        m.reset();
        let out1 = m.process_sample(0.25);
        m.reset();
        let out2 = m.process_sample(0.25);
        assert_eq!(out1, out2);
    }

    #[test]
    fn loads_reference_namb_fixture_if_present() {
        let path = std::path::Path::new(
            "/home/triadwoozie/Documents/Douri/nam-a2-engine/weights/a2lite.namb",
        );
        if let Ok(bytes) = std::fs::read(path) {
            let mut m = NamModel::from_namb_bytes(&bytes).expect("valid a2lite.namb");
            assert_eq!(m.channels(), LITE_CHANNELS);
            m.prewarm();
            let mut energy = 0.0f32;
            for i in 0..128 {
                let x = (i as f32 * 0.1).sin() * 0.2;
                let y = m.process_sample(x);
                assert!(y.is_finite());
                energy += y * y;
            }
            assert!(energy > 0.0);
        }
    }
}
