// SPDX-License-Identifier: GPL-3.0-or-later
//! Interned cache and off-thread loader for `.nam` (JSON) and `.namb` (binary) NAM A2 captures.
//! Mirrors `ir_files.rs` so `Insert` stays `Copy` and all disk/JSON parsing stays off the audio
//! and UI threads.
//!
//! Format specifications adapted from:
//! - tone-3000/nam-a2-engine (MIT License, Copyright (c) 2026 TONE3000)
//! - tone-3000/nam-binary-loader (MIT License, Copyright (c) 2026 TONE3000)

use prowave_engine::nam_a2::{
    NamError, NamModel, DILATIONS, HEAD_KERNEL, KERNEL_SIZES, MAX_NAM_FILE_BYTES, NUM_LAYERS,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NamFileId(u32);

impl NamFileId {
    pub fn number(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Debug)]
pub struct NamMeta {
    pub arch: &'static str,
    pub sample_rate: u32,
}

#[derive(Default)]
struct State {
    paths: Vec<PathBuf>,
    loaded: HashMap<u32, Result<(Arc<NamModel>, NamMeta), String>>,
}

fn state() -> MutexGuard<'static, State> {
    static STATE: OnceLock<Mutex<State>> = OnceLock::new();
    let m = STATE.get_or_init(|| Mutex::new(State::default()));
    m.lock().unwrap_or_else(|e| e.into_inner())
}

pub fn intern(path: &Path) -> NamFileId {
    let mut s = state();
    if let Some(i) = s.paths.iter().position(|p| p == path) {
        return NamFileId(i as u32);
    }
    s.paths.push(path.to_path_buf());
    NamFileId((s.paths.len() - 1) as u32)
}

pub fn path(id: NamFileId) -> Option<PathBuf> {
    state().paths.get(id.0 as usize).cloned()
}

pub fn name(id: NamFileId) -> String {
    path(id)
        .and_then(|p| p.file_name().map(|n| n.to_string_lossy().into_owned()))
        .unwrap_or_default()
}

pub fn to_doc(id: NamFileId) -> Option<String> {
    path(id).map(|p| p.to_string_lossy().into_owned())
}

pub fn from_doc(raw: &str) -> Option<NamFileId> {
    let trimmed = raw.trim();
    (!trimmed.is_empty()).then(|| intern(Path::new(trimmed)))
}

pub fn peek_meta(id: NamFileId) -> Option<Result<NamMeta, String>> {
    state()
        .loaded
        .get(&id.0)
        .map(|res| res.as_ref().map(|(_, m)| m.clone()).map_err(Clone::clone))
}

pub fn forget(id: NamFileId) {
    state().loaded.remove(&id.0);
}

/// Parses a standard `.nam` JSON document if it matches the A2-Lite or A2-Full WaveNet shape.
pub fn parse_nam_json(bytes: &[u8]) -> Result<NamModel, String> {
    if bytes.len() > MAX_NAM_FILE_BYTES {
        return Err(NamError::TooLarge.to_string());
    }
    let v: serde_json::Value =
        serde_json::from_slice(bytes).map_err(|e| format!("invalid .nam JSON: {e}"))?;
    let arch = v
        .get("architecture")
        .and_then(|a| a.as_str())
        .unwrap_or_default();
    if arch != "WaveNet" {
        return Err(NamError::UnsupportedArchitecture(format!(
            "architecture '{arch}' (only A2-Lite / A2-Full WaveNet supported)"
        ))
        .to_string());
    }
    let sr = v
        .get("sample_rate")
        .and_then(|s| s.as_f64())
        .filter(|s| s.is_finite() && *s > 0.0)
        .map_or(48_000u32, |s| s.round() as u32);
    let layers = v
        .get("config")
        .and_then(|c| c.get("layers"))
        .and_then(|l| l.as_array())
        .ok_or_else(|| "missing config.layers in .nam file".to_string())?;
    if layers.len() != 1 {
        return Err(NamError::UnsupportedArchitecture(format!(
            "{} layer arrays (only single-array A2 WaveNet supported)",
            layers.len()
        ))
        .to_string());
    }
    let la = &layers[0];
    let channels = la.get("channels").and_then(|x| x.as_u64()).unwrap_or(0) as usize;
    let head_ks = la
        .get("head")
        .and_then(|h| h.get("kernel_size"))
        .and_then(|x| x.as_u64())
        .unwrap_or(0) as usize;
    let dilations: Vec<usize> = la
        .get("dilations")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_u64().map(|n| n as usize))
                .collect()
        })
        .unwrap_or_default();
    let kernel_sizes: Vec<usize> = la
        .get("kernel_sizes")
        .and_then(|d| d.as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|x| x.as_u64().map(|n| n as usize))
                .collect()
        })
        .unwrap_or_else(|| {
            la.get("kernel_size")
                .and_then(|x| x.as_u64())
                .map(|k| vec![k as usize; dilations.len()])
                .unwrap_or_default()
        });
    if dilations.len() != NUM_LAYERS
        || head_ks != HEAD_KERNEL
        || dilations != DILATIONS
        || kernel_sizes != KERNEL_SIZES
    {
        return Err(NamError::UnsupportedArchitecture(
            "layer shape does not match A2-Lite / A2-Full".into(),
        )
        .to_string());
    }
    let weights_arr = v
        .get("weights")
        .and_then(|w| w.as_array())
        .ok_or_else(|| "missing weights array in .nam file".to_string())?;
    let mut weights = Vec::with_capacity(weights_arr.len());
    for w in weights_arr {
        let f = w
            .as_f64()
            .ok_or_else(|| "non-numeric weight in .nam file".to_string())? as f32;
        weights.push(f);
    }
    let mut model = NamModel::from_weights(channels, sr, &weights).map_err(|e| e.to_string())?;
    model.prewarm();
    Ok(model)
}

/// Reads and parses a `.nam` or `.namb` file off the audio/UI threads.
pub fn load(id: NamFileId) -> Result<Box<NamModel>, String> {
    let p = {
        let s = state();
        if let Some(known) = s.loaded.get(&id.0) {
            return known
                .as_ref()
                .map(|(m, _)| Box::new((**m).clone()))
                .map_err(Clone::clone);
        }
        s.paths.get(id.0 as usize).cloned()
    };
    let res = match p {
        None => Err("unknown capture file".to_string()),
        Some(path) => (|| {
            let meta = std::fs::metadata(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            if meta.len() > MAX_NAM_FILE_BYTES as u64 {
                return Err(NamError::TooLarge.to_string());
            }
            let bytes = std::fs::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
            let mut model = if path
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("namb"))
                || bytes.starts_with(b"NAMB")
            {
                let mut m = NamModel::from_namb_bytes(&bytes).map_err(|e| e.to_string())?;
                m.prewarm();
                m
            } else {
                parse_nam_json(&bytes)?
            };
            let info = NamMeta {
                arch: model.architecture_name(),
                sample_rate: model.sample_rate(),
            };
            model.reset();
            model.prewarm();
            Ok((Arc::new(model), info))
        })(),
    };
    let out = res
        .as_ref()
        .map(|(m, _)| Box::new((**m).clone()))
        .map_err(Clone::clone);
    state().loaded.insert(id.0, res);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsupported_nam_json() {
        let json = br#"{"architecture":"LSTM","sample_rate":48000,"config":{},"weights":[]}"#;
        assert!(parse_nam_json(json).is_err());
        assert!(parse_nam_json(b"not json").is_err());
    }
}
