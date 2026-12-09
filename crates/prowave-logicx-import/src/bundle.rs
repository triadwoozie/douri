//! Bounded project-bundle writeback using bramble-apps/echoes-pro-studio (GPL-3.0).
//! The keyed-archive adapter is adapted from its `lg-core/src/bandsave.rs`.

use crate::{
    locate_bundle, project_information, read_project_data, MAX_PLIST_BYTES, MAX_PROJECT_DATA_BYTES,
};
use plist::{Dictionary, Value};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

pub use lg_core::{events, markers, mixer, project};

type Result<T> = std::result::Result<T, String>;

const MAX_ARCHIVE_BYTES: usize = MAX_PROJECT_DATA_BYTES * 2;

/// The active native arrangement and the exact file revision it came from.
pub struct Bundle {
    pub root: PathBuf,
    pub arrangement: project::Project,
    relative: PathBuf,
    raw: Vec<u8>,
    data: Vec<u8>,
    metadata: Option<(PathBuf, Vec<u8>)>,
    slot: Option<(usize, bool)>,
}

/// An encoded save, not yet written to the bundle.
pub struct Save {
    pub model: project::Project,
    pub report: lg_core::save::Saved,
    pub raw: Vec<u8>,
    metadata: Option<Vec<u8>>,
}

impl Save {
    pub fn summary_bytes(&self) -> &[u8] {
        self.metadata.as_deref().unwrap_or_default()
    }
}

impl Bundle {
    pub fn open(path: &Path) -> Result<Self> {
        let keyed = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("band"))
            && !path.join("Alternatives").is_dir();
        let root = if keyed {
            path.to_path_buf()
        } else {
            locate_bundle(path).map_err(|e| e.to_string())?
        };
        let root = root.canonicalize().map_err(|e| message(&root, e))?;
        let (relative, meta) = if keyed {
            (
                PathBuf::from("projectData"),
                PathBuf::from("Output/metadata.plist"),
            )
        } else {
            let (alt, _) = project_information(&root).map_err(|e| e.to_string())?;
            let dir = PathBuf::from("Alternatives").join(format!("{alt:03}"));
            (dir.join("ProjectData"), dir.join("MetaData.plist"))
        };
        let target = root.join(&relative);
        let (raw, data, slot) = if keyed {
            let raw = bounded(&root, &relative, MAX_ARCHIVE_BYTES)?;
            let archive: Value = plist::from_bytes(&raw).map_err(|e| message(&target, e))?;
            let (index, inline) = model_slot(&archive)
                .ok_or_else(|| message(&target, "no writable arrangement in the archive"))?;
            let data = lg_core::project::band_logic_model(&archive)
                .filter(|bytes| bytes.len() <= MAX_PROJECT_DATA_BYTES)
                .ok_or_else(|| message(&target, "missing or oversized arrangement"))?;
            (raw, data, Some((index, inline)))
        } else {
            direct_path(&root, &relative)?;
            let data = read_project_data(&root, &target).map_err(|e| e.to_string())?;
            (data.clone(), data, None)
        };
        let metadata = match root.join(&meta).symlink_metadata() {
            Ok(_) => Some((meta.clone(), bounded(&root, &meta, MAX_PLIST_BYTES)?)),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => None,
            Err(e) => return Err(message(&root.join(meta), e)),
        };
        let mut arrangement = project::read_project_data(&data).map_err(|e| message(&target, e))?;
        if let Some((_, bytes)) = &metadata {
            let values: Dictionary = plist::from_bytes(bytes).map_err(|e| message(&target, e))?;
            read_summary(&mut arrangement, &values, keyed);
        }
        arrangement.name = root
            .file_stem()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        arrangement.path = root.clone();
        Ok(Self {
            root,
            arrangement,
            relative,
            raw,
            data,
            metadata,
            slot,
        })
    }

    pub fn revision(&self) -> &[u8] {
        &self.raw
    }

    pub fn summary_bytes(&self) -> &[u8] {
        self.metadata.as_ref().map_or(&[], |(_, bytes)| bytes)
    }

    pub fn arrangement_file(&self) -> &Path {
        &self.relative
    }

    pub fn can_add_audio(&self) -> bool {
        let Ok(chunks) = lg_core::chunks::walk(&self.data) else {
            return false;
        };
        let file = chunks
            .iter()
            .rev()
            .find(|c| c.is("AuFl") && c.layout_known());
        let region = chunks.iter().any(|c| c.is("AuRg") && c.layout_known());
        region
            && file.is_some_and(|c| lg_core::project::audio_file_format(c.payload).is_some())
            && self
                .arrangement
                .tracks
                .iter()
                .flat_map(|t| &t.regions)
                .any(|r| r.source.is_some() && r.audio.is_some())
    }

    pub fn prepare(&self, edited: &project::Project) -> Result<Save> {
        let inner = project::read_project_data(&self.data).map_err(|e| e.to_string())?;
        let mut p = edited.clone();
        if (p.tempo - self.arrangement.tempo).abs() < 1e-6
            && p.tempo_map == self.arrangement.tempo_map
        {
            p.tempo = inner.tempo;
            p.tempo_map = inner.tempo_map;
        }
        if p.key == self.arrangement.key {
            p.key = inner.key;
        }
        if p.signature == self.arrangement.signature {
            p.signature = inner.signature;
        }
        let report = lg_core::save::save(&p, &self.data).map_err(|e| e.to_string())?;
        if report.data.len() > MAX_PROJECT_DATA_BYTES {
            return Err("encoded arrangement exceeds the size limit".into());
        }
        let model = project::read_project_data(&report.data).map_err(|e| e.to_string())?;
        let raw = if report.data == self.data {
            self.raw.clone()
        } else if let Some((index, inline)) = self.slot {
            let mut archive: Value = plist::from_bytes(&self.raw).map_err(|e| e.to_string())?;
            let object = archive
                .as_dictionary_mut()
                .and_then(|d| d.get_mut("$objects"))
                .and_then(Value::as_array_mut)
                .and_then(|a| a.get_mut(index))
                .ok_or("invalid arrangement reference")?;
            let data = Value::Data(report.data.clone());
            if inline {
                object
                    .as_dictionary_mut()
                    .ok_or("invalid arrangement container")?
                    .insert("NS.data".into(), data);
            } else {
                *object = data;
            }
            encode(&archive, self.raw.starts_with(b"bplist00"))?
        } else {
            report.data.clone()
        };
        if raw.len() > MAX_ARCHIVE_BYTES {
            return Err("encoded archive exceeds the size limit".into());
        }
        let metadata = self
            .metadata
            .as_ref()
            .map(|(_, bytes)| {
                let mut values: Dictionary = plist::from_bytes(bytes).map_err(|e| e.to_string())?;
                if update_summary(&mut values, edited, &self.arrangement, self.slot.is_some()) {
                    encode(&Value::Dictionary(values), bytes.starts_with(b"bplist00"))
                } else {
                    Ok(bytes.clone())
                }
            })
            .transpose()?;
        Ok(Save {
            model,
            report,
            raw,
            metadata,
        })
    }

    /// Replace files in place only when the opened revision still matches on disk.
    pub fn commit(&self, save: &Save) -> Result<()> {
        self.check_revision()?;
        let data = (save.raw != self.raw)
            .then(|| stage(&self.root, &self.relative, &save.raw))
            .transpose()?;
        let meta = match (&self.metadata, &save.metadata) {
            (Some((path, old)), Some(new)) if old != new => Some((
                path,
                stage(&self.root, path, new)?,
                stage(&self.root, path, old)?,
            )),
            _ => None,
        };
        self.check_revision()?;
        let rollback = if let Some((path, updated, rollback)) = meta {
            replace(updated, &self.root.join(path))?;
            Some((path, rollback))
        } else {
            None
        };
        if let Some(data) = data {
            if let Err(e) = replace(data, &self.root.join(&self.relative)) {
                if let Some((path, rollback)) = rollback {
                    replace(rollback, &self.root.join(path))
                        .map_err(|restore| format!("{e}; cannot restore summary: {restore}"))?;
                }
                return Err(e);
            }
        }
        Ok(())
    }

    pub fn check_revision(&self) -> Result<()> {
        if (self.slot.is_none()
            && crate::project_information(&self.root)
                .map_err(|e| e.to_string())?
                .0
                != self
                    .relative
                    .parent()
                    .and_then(Path::file_name)
                    .and_then(|s| s.to_str())
                    .and_then(|s| s.parse().ok())
                    .unwrap_or(u32::MAX))
            || bounded(&self.root, &self.relative, MAX_ARCHIVE_BYTES)? != self.raw
        {
            return Err("the arrangement changed on disk; reopen the bundle before saving".into());
        }
        if let Some((path, data)) = &self.metadata {
            if bounded(&self.root, path, MAX_PLIST_BYTES)? != *data {
                return Err(
                    "the bundle summary changed on disk; reopen the bundle before saving".into(),
                );
            }
        }
        Ok(())
    }
}

fn model_slot(archive: &Value) -> Option<(usize, bool)> {
    fn index(v: &Value) -> Option<usize> {
        let i = match v {
            Value::Uid(u) => u.get(),
            Value::Dictionary(d) if d.len() == 1 => d.get("CF$UID")?.as_unsigned_integer()?,
            _ => return None,
        };
        usize::try_from(i).ok()
    }
    let d = archive.as_dictionary()?;
    let objects = d.get("$objects")?.as_array()?;
    let mut i = index(
        d.get("$top")?
            .as_dictionary()?
            .get("DfDocument logic model")?,
    )?;
    if let Some(v) = objects
        .get(i)?
        .as_dictionary()
        .and_then(|d| d.get("DfLogicModelLogicSong"))
    {
        i = index(v)?;
    }
    match objects.get(i)? {
        Value::Data(_) => Some((i, false)),
        Value::Dictionary(d) => match d.get("NS.data")? {
            Value::Data(_) => Some((i, true)),
            v => Some((index(v)?, false)),
        },
        _ => None,
    }
}

fn fields(keyed: bool) -> [&'static str; 5] {
    if keyed {
        [
            "com_apple_garageband_metadata_songTempo",
            "com_apple_garageband_metadata_songSignatureNominator",
            "com_apple_garageband_metadata_songSignatureDeNominator",
            "com_apple_garageband_metadata_songKey",
            "com_apple_garageband_metadata_songGender",
        ]
    } else {
        [
            "BeatsPerMinute",
            "SongSignatureNumerator",
            "SongSignatureDenominator",
            "SongKey",
            "SongGenderKey",
        ]
    }
}

fn read_summary(p: &mut project::Project, values: &Dictionary, keyed: bool) {
    let [t, n, d, k, g] = fields(keyed);
    if p.tempo <= 0.0 || keyed {
        if let Some(tempo) = crate::number(values, t).filter(|v| v.is_finite() && *v > 0.0) {
            p.tempo = tempo;
            if p.tempo_map.len() == 1 {
                p.tempo_map[0].1 = tempo;
            }
        }
    }
    if let (Some(n), Some(d)) = (crate::integer(values, n), crate::integer(values, d)) {
        if let (Ok(n), Ok(d)) = (u8::try_from(n), u8::try_from(d)) {
            if n > 0 && d.is_power_of_two() {
                p.signature = (n, d);
            }
        }
    }
    if let (Some(k), Some(g)) = (crate::string(values, k), crate::string(values, g)) {
        p.key = format!("{k} {g}");
    }
}

fn update_summary(
    values: &mut Dictionary,
    p: &project::Project,
    old: &project::Project,
    keyed: bool,
) -> bool {
    let [t, n, d, k, g] = fields(keyed);
    let mut changed = false;
    if (p.tempo - old.tempo).abs() >= 1e-6 {
        values.insert(t.into(), Value::Real(p.tempo));
        changed = true;
    }
    if p.signature != old.signature {
        values.insert(n.into(), Value::Integer(u64::from(p.signature.0).into()));
        values.insert(d.into(), Value::Integer(u64::from(p.signature.1).into()));
        changed = true;
    }
    if p.key != old.key {
        if let Some((root, mode)) = p.key.split_once(' ') {
            values.insert(k.into(), Value::String(root.to_string()));
            values.insert(g.into(), Value::String(mode.to_string()));
            if !keyed && values.contains_key("SignatureKey") {
                if let Some(key) = events::key_byte(&p.key) {
                    values.insert("SignatureKey".into(), Value::Integer(i64::from(key).into()));
                }
            }
            changed = true;
        }
    }
    changed
}

fn encode(value: &Value, binary: bool) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if binary {
        value.to_writer_binary(&mut bytes)
    } else {
        value.to_writer_xml(&mut bytes)
    }
    .map_err(|e| e.to_string())?;
    Ok(bytes)
}

fn message(path: &Path, error: impl std::fmt::Display) -> String {
    format!("{}: {error}", path.display())
}

fn direct_path(root: &Path, relative: &Path) -> Result<PathBuf> {
    let path = root.join(relative);
    let resolved = path.canonicalize().map_err(|e| message(&path, e))?;
    if resolved != path || !resolved.is_file() {
        return Err(message(&path, "expected a regular file inside the bundle"));
    }
    Ok(path)
}

fn bounded(root: &Path, relative: &Path, cap: usize) -> Result<Vec<u8>> {
    let path = direct_path(root, relative)?;
    let mut data = Vec::new();
    File::open(&path)
        .and_then(|f| f.take(cap as u64 + 1).read_to_end(&mut data))
        .map_err(|e| message(&path, e))?;
    if data.len() > cap {
        return Err(message(&path, format_args!("file exceeds {cap} bytes")));
    }
    Ok(data)
}

fn stage(root: &Path, relative: &Path, data: &[u8]) -> Result<tempfile::NamedTempFile> {
    let path = direct_path(root, relative)?;
    let dir = path.parent().ok_or("arrangement has no parent directory")?;
    let permissions = fs::metadata(&path)
        .map_err(|e| message(&path, e))?
        .permissions();
    let mut tmp = tempfile::NamedTempFile::new_in(dir).map_err(|e| message(dir, e))?;
    tmp.write_all(data)
        .and_then(|()| tmp.as_file().set_permissions(permissions))
        .and_then(|()| tmp.as_file().sync_all())
        .map_err(|e| message(&path, e))?;
    Ok(tmp)
}

fn replace(tmp: tempfile::NamedTempFile, path: &Path) -> Result<()> {
    tmp.persist(path).map_err(|e| message(path, e.error))?;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn fixture(path: &Path) {
        let data = lg_core::genproj::project_data(1);
        let p = project::read_project_data(&data).unwrap();
        let t = &p.tracks[0];
        let (data, _) = lg_core::newproj::with_region_model(&data, t.channel, t.row).unwrap();
        if path.extension().unwrap() == "band" {
            lg_core::bandsave::make_band(path, &data).unwrap();
        } else {
            let dir = path.join("Alternatives/000");
            fs::create_dir_all(&dir).unwrap();
            fs::write(dir.join("ProjectData"), data).unwrap();
            fs::write(dir.join("MetaData.plist"), lg_core::genproj::meta_plist()).unwrap();
        }
    }

    #[test]
    fn native_packages_round_trip_note_and_tempo_edits() {
        let dir = tempfile::tempdir().unwrap();
        for file in ["Session.logicx", "Session.band"] {
            let path = dir.path().join(file);
            fixture(&path);
            let opened = Bundle::open(&path).unwrap();
            let mut p = opened.arrangement.clone();
            let t = p.tracks.iter().position(|t| !t.regions.is_empty()).unwrap();
            let r = &mut p.tracks[t].regions[0];
            r.start = events::PPQ * 4;
            r.notes = vec![events::Note {
                pos: r.start + 240,
                len: 480,
                pitch: 76,
                velocity: 87,
                channel: 0,
                muted: false,
            }];
            p.tempo = 123.0;
            p.tempo_map = vec![(0, 123.0)];
            let planned = opened.prepare(&p).unwrap();
            assert!(planned.report.unsaved.is_empty(), "{file}");
            opened.commit(&planned).unwrap();
            let reread = Bundle::open(&path).unwrap();
            let r2 = &reread.arrangement.tracks[t].regions[0];
            let r = &p.tracks[t].regions[0];
            assert_eq!(r2.start, r.start, "{file}");
            assert_eq!(r2.notes, r.notes, "{file}");
            assert_eq!(reread.arrangement.tempo, 123.0, "{file}");
        }
    }

    #[test]
    fn a_concurrent_change_refuses_the_save_without_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Session.logicx");
        fixture(&path);
        let opened = Bundle::open(&path).unwrap();
        let save = opened.prepare(&opened.arrangement).unwrap();
        let file = path.join(opened.arrangement_file());
        fs::write(&file, b"new revision").unwrap();
        assert!(opened.commit(&save).is_err());
        assert_eq!(fs::read(file).unwrap(), b"new revision");
    }
}
