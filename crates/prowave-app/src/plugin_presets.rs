// SPDX-License-Identifier: GPL-3.0-or-later

//! Shareable JSON preset file format for built-in effects and instruments.
//!
//! Presets are stored as human-readable `.json` files under
//! `<config_dir>/presets/<plugin_id>/<name>.json` so users can back up,
//! diff, and share them across machines.

use std::collections::BTreeMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Current JSON schema version for [`PluginPreset`].
pub const PRESET_SCHEMA_VERSION: u32 = 1;

/// File extension used for shareable presets.
const PRESET_EXT: &str = "json";

/// Serializable plugin preset document.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PluginPreset {
    /// Schema version (must equal [`PRESET_SCHEMA_VERSION`]).
    pub schema: u32,
    /// Stable identifier of the effect or instrument (e.g. `"channel_eq"`).
    pub plugin_id: String,
    /// Display name of the preset.
    pub name: String,
    /// Parameter key/value pairs sorted deterministically for clean diffs.
    pub params: BTreeMap<String, f32>,
}

impl PluginPreset {
    /// Constructs a new preset with the current schema version.
    pub fn new(
        plugin_id: impl Into<String>,
        name: impl Into<String>,
        params: BTreeMap<String, f32>,
    ) -> Self {
        Self {
            schema: PRESET_SCHEMA_VERSION,
            plugin_id: plugin_id.into(),
            name: name.into(),
            params,
        }
    }
}

/// Directory holding saved presets for `plugin_id`, or `None` when config dir is unavailable.
pub fn presets_dir(plugin_id: &str) -> Option<PathBuf> {
    let safe_id = sanitize_name(plugin_id);
    crate::recent_files::config_dir().map(|d| d.join("presets").join(safe_id))
}

/// Reduces an arbitrary preset or plugin name to a filesystem-safe ASCII stem.
pub fn sanitize_name(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|c: char| c == '_' || c == '.');
    if trimmed.is_empty() {
        "Preset".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Writes `preset` as pretty-printed JSON inside `dir`, returning the written path.
pub fn save_preset(dir: &Path, preset: &PluginPreset) -> io::Result<PathBuf> {
    fs::create_dir_all(dir)?;
    let path = dir
        .join(sanitize_name(&preset.name))
        .with_extension(PRESET_EXT);
    let json = serde_json::to_string_pretty(preset)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    fs::write(&path, json)?;
    Ok(path)
}

/// Reads and validates a [`PluginPreset`] from `path`.
pub fn load_preset(path: &Path) -> io::Result<PluginPreset> {
    let raw = fs::read_to_string(path)?;
    let preset: PluginPreset = serde_json::from_str(&raw)
        .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
    if preset.schema != PRESET_SCHEMA_VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported preset schema {}", preset.schema),
        ));
    }
    Ok(preset)
}

/// Lists every `.json` preset in `dir` as `(stem, path)` sorted case-insensitively.
pub fn list_presets(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(String, PathBuf)> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()) == Some(PRESET_EXT))
        .filter_map(|p| {
            let stem = p.file_stem()?.to_str()?.to_string();
            Some((stem, p))
        })
        .collect();
    out.sort_by(|a, b| a.0.to_lowercase().cmp(&b.0.to_lowercase()).then(a.1.cmp(&b.1)));
    out
}

/// Deletes `path` only if its canonical parent matches `allowed_dir`.
pub fn delete_preset_in(allowed_dir: &Path, path: &Path) -> io::Result<()> {
    let dir_canon = fs::canonicalize(allowed_dir).unwrap_or_else(|_| allowed_dir.to_path_buf());
    let path_canon = match fs::canonicalize(path) {
        Ok(p) => p,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(()),
        Err(e) => return Err(e),
    };
    if path_canon.parent() != Some(dir_canon.as_path()) {
        return Err(io::Error::new(
            io::ErrorKind::PermissionDenied,
            "preset path is outside the presets directory",
        ));
    }
    fs::remove_file(path_canon)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static COUNTER: AtomicU64 = AtomicU64::new(0);

    struct TempDir(PathBuf);
    impl TempDir {
        fn new(tag: &str) -> Self {
            let id = COUNTER.fetch_add(1, Ordering::Relaxed);
            let p = std::env::temp_dir().join(format!(
                "douri_plugin_presets_{tag}_{}_{id}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&p);
            fs::create_dir_all(&p).expect("create temp dir");
            Self(p)
        }
    }
    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn round_trips_json_preset() {
        let dir = TempDir::new("roundtrip");
        let mut params = BTreeMap::new();
        params.insert("cutoff".to_string(), 1200.5);
        params.insert("resonance".to_string(), 0.35);
        let preset = PluginPreset::new("channel_eq", "Warm Vocal", params);
        let path = save_preset(&dir.0, &preset).expect("save");
        assert_eq!(path.file_name().and_then(|n| n.to_str()), Some("Warm_Vocal.json"));
        let loaded = load_preset(&path).expect("load");
        assert_eq!(loaded, preset);
    }

    #[test]
    fn rejects_unsupported_schema_and_traversal() {
        let dir = TempDir::new("guards");
        let bad_path = dir.0.join("bad.json");
        fs::write(&bad_path, r#"{"schema":99,"plugin_id":"x","name":"y","params":{}}"#)
            .expect("write");
        assert!(load_preset(&bad_path).is_err());

        let other = TempDir::new("other");
        let victim = other.0.join("victim.json");
        fs::write(&victim, "{}").expect("write");
        let err = delete_preset_in(&dir.0, &victim).expect_err("must reject escape");
        assert_eq!(err.kind(), io::ErrorKind::PermissionDenied);
        assert!(victim.exists());
    }

    #[test]
    fn list_sorts_case_insensitively_and_filters() {
        let dir = TempDir::new("list");
        save_preset(&dir.0, &PluginPreset::new("eq", "zeta", BTreeMap::new())).expect("save");
        save_preset(&dir.0, &PluginPreset::new("eq", "Alpha", BTreeMap::new())).expect("save");
        fs::write(dir.0.join("ignore.txt"), "nope").expect("write");
        let names: Vec<String> = list_presets(&dir.0).into_iter().map(|(s, _)| s).collect();
        assert_eq!(names, vec!["Alpha", "zeta"]);
    }
}
