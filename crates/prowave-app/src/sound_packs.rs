// SPDX-License-Identifier: GPL-3.0-or-later
//! Sample-pack classification and release installation adapted from
//! bramble-apps/echoes-pro-studio (GPL-3.0).

use crate::i18n::{tr, trf};
use crate::user_loops::{LoopKind, ScaleKind, UserLoopEntry};
use crate::{theme, UiState};
use lg_core::packname;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{mpsc, Arc};
use std::time::Duration;

const MAX_ENTRIES: usize = 20_000;
const MAX_SAMPLE: u64 = 512 * 1024 * 1024;
const MAX_UNPACKED: u64 = 8 * 1024 * 1024 * 1024;
pub(crate) const PACK_PREFIX: &str = "pack-";
const RECORDINGS_DIR: &str = "studio-recordings-v2";
const RELEASE: &str =
    "https://github.com/bramble-apps/echoes-pro-studio/releases/download/v0.1.1-alpha";
const PARTS: [Asset; 2] = [
    Asset {
        name: "bramble-sounds-2.tar.part1",
        bytes: 1_900_000_000,
        sha256: "096b22dcd0f4fb94e8ffae88177d2f97ef2d5d412319f0e920889c8905b3f940",
    },
    Asset {
        name: "bramble-sounds-2.tar.part2",
        bytes: 272_559_360,
        sha256: "a2f97cf128b31c567a039b457974b80f71a42f96949416c942fc7bc58e4be187",
    },
];
const ARCHIVE: Asset = Asset {
    name: "bramble-sounds-2.tar",
    bytes: 2_172_559_360,
    sha256: "9ba213b9ad40cf2a17f6715eec019479fc91e4418d66e14d4bf4a38967d9ae95",
};

struct Asset {
    name: &'static str,
    bytes: u64,
    sha256: &'static str,
}

#[derive(Default)]
struct Work {
    cancelled: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
}

impl Work {
    fn check(&self) -> io::Result<()> {
        if self.cancelled.load(Relaxed) {
            Err(io::Error::other(tr("Sample pack operation cancelled")))
        } else {
            Ok(())
        }
    }
}

fn invalid(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn safe_name(name: &str) -> bool {
    !name.is_empty()
        && !name.starts_with('/')
        && !name.contains(['\\', ':'])
        && !name.chars().any(char::is_control)
        && !name.split('/').any(|part| part == ".." || part == ".")
}

pub fn is_zip(path: &Path) -> bool {
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("zip"))
}

pub fn take_zips(ctx: &egui::Context, s: &mut UiState, paths: Vec<PathBuf>) -> Vec<PathBuf> {
    let (zips, rest): (Vec<_>, Vec<_>) = paths.into_iter().partition(|path| is_zip(path));
    if !zips.is_empty() {
        s.show_sound_library_manager = true;
        s.sample_packs.zip(ctx, zips);
    }
    rest
}

fn copy_exact(
    from: impl Read,
    mut into: impl Write,
    bytes: u64,
    work: &Work,
    mut received: impl FnMut(&[u8]),
) -> io::Result<()> {
    let mut from = from.take(bytes + 1);
    let mut buffer = [0; 64 * 1024];
    let mut count = 0;
    loop {
        work.check()?;
        let n = from.read(&mut buffer)?;
        if n == 0 {
            break;
        }
        count += n as u64;
        if count > bytes {
            return Err(invalid(tr("Sample pack file size does not match")));
        }
        into.write_all(&buffer[..n])?;
        received(&buffer[..n]);
    }
    if count != bytes {
        return Err(invalid(tr("Sample pack file size does not match")));
    }
    Ok(())
}

#[derive(Default)]
struct Imported {
    loops: usize,
    shots: usize,
}

impl std::ops::AddAssign for Imported {
    fn add_assign(&mut self, rhs: Self) {
        self.loops += rhs.loops;
        self.shots += rhs.shots;
    }
}

fn import_zip(path: &Path, library: &Path, work: &Work) -> io::Result<Imported> {
    let mut zip = zip::ZipArchive::new(File::open(path)?)?;
    if zip.len() > MAX_ENTRIES {
        return Err(invalid(tr("Sample pack exceeds the import limits")));
    }
    work.total.store(zip.len() as u64, Relaxed);
    work.done.store(0, Relaxed);
    fs::create_dir_all(library)?;
    let stage = tempfile::Builder::new()
        .prefix(".sample-pack-")
        .tempdir_in(library)?;
    let name: String = packname::pack_name(path.file_stem().and_then(|s| s.to_str()).unwrap_or(""))
        .chars()
        .filter(|c| !c.is_control())
        .take(54)
        .collect();
    let unique = stage
        .path()
        .file_name()
        .and_then(|s| s.to_str())
        .and_then(|s| s.strip_prefix(".sample-pack-"))
        .ok_or_else(|| invalid(tr("Invalid sample pack path")))?;
    let dest = std::path::absolute(library.join(format!("{PACK_PREFIX}{name}-{unique}")))?;
    let mut imported = Imported::default();
    let mut unpacked = 0u64;
    for index in 0..zip.len() {
        work.check()?;
        work.done.store(index as u64, Relaxed);
        let entry = zip.by_index(index)?;
        let name_in_zip = entry.name()?;
        if !safe_name(&name_in_zip) || entry.enclosed_name().is_none() || entry.is_symlink() {
            return Err(invalid(tr("Unsafe path in sample pack")));
        }
        let relative = Path::new(&*name_in_zip);
        if !entry.is_file()
            || packname::is_junk(&name_in_zip)
            || !crate::import::is_audio_path(relative)
        {
            continue;
        }
        let bytes = entry.size();
        unpacked = unpacked.saturating_add(bytes);
        if bytes > MAX_SAMPLE || unpacked > MAX_UNPACKED {
            return Err(invalid(tr("Sample pack exceeds the import limits")));
        }
        let stem = relative
            .file_stem()
            .and_then(|s| s.to_str())
            .ok_or_else(|| invalid(tr("Invalid sample pack path")))?;
        let folders: Vec<_> = relative
            .parent()
            .into_iter()
            .flat_map(Path::iter)
            .filter_map(|part| part.to_str())
            .collect();
        let parsed = packname::parse(stem, &folders);
        let display = stem.to_owned();
        let ext = relative
            .extension()
            .and_then(|s| s.to_str())
            .unwrap_or_default()
            .to_owned();
        let id = format!("{index:05}");
        let temporary = stage.path().join(format!("{id}.{ext}"));
        copy_exact(entry, File::create_new(&temporary)?, bytes, work, |_| ())?;
        let audio = prowave_engine::AudioFile::open(&temporary)
            .map_err(|e| io::Error::other(format!("{display}: {e}")))?;
        if audio.frames == 0 {
            return Err(invalid(&trf(
                "Empty audio file in sample pack: {}",
                &[&display],
            )));
        }
        let seconds = audio.duration_secs();
        let wav_tags = crate::apple_loops::read_file(&temporary);
        let bpm = parsed
            .bpm
            .map(|bpm| bpm as f32)
            .or_else(|| wav_tags.as_ref().and_then(|tags| tags.tempo));
        let is_loop = match parsed.kind {
            Some(packname::Kind::Loop) => true,
            Some(packname::Kind::OneShot) => false,
            None => wav_tags.as_ref().map_or(bpm.is_some(), |tags| tags.looped),
        };
        let (folder, loop_type) = if is_loop {
            imported.loops += 1;
            ("loops", LoopKind::Loop)
        } else {
            imported.shots += 1;
            ("one-shots", LoopKind::OneShot)
        };
        let sample = Path::new(folder).join(".media").join(format!("{id}.{ext}"));
        fs::create_dir_all(stage.path().join(folder).join(".media"))?;
        fs::rename(temporary, stage.path().join(&sample))?;
        let scale = if parsed.key.is_some() {
            if parsed.minor {
                ScaleKind::Minor
            } else {
                ScaleKind::Major
            }
        } else {
            match wav_tags.as_ref().map(|tags| tags.key_type.as_str()) {
                Some("minor") => ScaleKind::Minor,
                Some("major") => ScaleKind::Major,
                _ => ScaleKind::Any,
            }
        };
        let mut descriptors: Vec<_> = parsed.tags.into_iter().map(str::to_owned).collect();
        let (key, genre) = if let Some(tags) = &wav_tags {
            for tag in [&tags.category, &tags.subcategory]
                .into_iter()
                .chain(&tags.descriptors)
            {
                if !tag.is_empty() && !descriptors.iter().any(|d| d.eq_ignore_ascii_case(tag)) {
                    descriptors.push(tag.clone());
                }
            }
            (
                parsed.key.unwrap_or_else(|| tags.key.clone()),
                tags.genre.clone(),
            )
        } else {
            (parsed.key.unwrap_or_default(), String::new())
        };
        let data = UserLoopEntry {
            id: format!("{unique}-{id}"),
            name: display,
            loop_type,
            scale,
            genre,
            key,
            tempo: bpm.unwrap_or(0.0),
            descriptors,
            characters: vec![],
            length_beats: wav_tags
                .as_ref()
                .and_then(crate::apple_loops::LoopTags::quarter_beats)
                .or_else(|| bpm.map(|bpm| seconds * f64::from(bpm) / 60.0))
                .unwrap_or_default() as f32,
            notes: vec![],
            source_audio: Some(dest.join(sample)),
            slice_frames: vec![],
            pack: Some(name.clone()),
            apple_tags: wav_tags,
        };
        serde_json::to_writer(
            File::create_new(stage.path().join(folder).join(format!("{id}.json")))?,
            &data,
        )?;
    }
    if imported.loops + imported.shots == 0 {
        return Err(invalid(tr("No supported audio files in this ZIP")));
    }
    work.check()?;
    fs::rename(stage.path(), dest)?;
    Ok(imported)
}

fn recordings_destination() -> PathBuf {
    crate::sound_library::default_sounds_dir().join(RECORDINGS_DIR)
}

pub fn studio_samples_root() -> Option<PathBuf> {
    let root = recordings_destination();
    root.join("VERSION").is_file().then_some(root)
}

fn unpack_recordings(
    file: impl Read,
    staging: &Path,
    dest: &Path,
    work: &Work,
    validate: impl FnOnce(&Path) -> bool,
) -> io::Result<()> {
    let mut top = None;
    let mut archive = tar::Archive::new(file);
    let mut bytes = 0u64;
    for (index, entry) in archive.entries()?.enumerate() {
        work.check()?;
        let entry = entry?;
        let path = entry.path()?;
        let mut components = path.components();
        let Some(Component::Normal(folder)) = components.next() else {
            return Err(invalid(tr("Unsafe path in sample pack")));
        };
        if index >= MAX_ENTRIES
            || !path.to_str().is_some_and(safe_name)
            || !folder
                .to_str()
                .is_some_and(|s| s.starts_with("bramble-sounds-"))
            || top.as_ref().is_some_and(|first| first != folder)
            || !components.all(|p| matches!(p, Component::Normal(_)))
        {
            return Err(invalid(tr("Unexpected recordings archive layout")));
        }
        top.get_or_insert_with(|| folder.to_owned());
        let out = staging.join(path);
        let kind = entry.header().entry_type();
        if kind.is_dir() {
            fs::create_dir_all(out)?;
        } else if kind.is_file() {
            let len = entry.size();
            bytes = bytes.saturating_add(len);
            if len > MAX_SAMPLE || bytes > MAX_UNPACKED {
                return Err(invalid(tr("Sample pack exceeds the import limits")));
            }
            if let Some(parent) = out.parent() {
                fs::create_dir_all(parent)?;
            }
            copy_exact(entry, File::create_new(out)?, len, work, |_| ())?;
        } else {
            return Err(invalid(tr("Unsafe path in sample pack")));
        }
    }
    let root = top
        .map(|p| staging.join(p))
        .filter(|p| p.join("VERSION").is_file() && validate(p))
        .ok_or_else(|| invalid(tr("Unexpected recordings archive layout")))?;
    work.check()?;
    fs::rename(root, dest)
}

fn recording_files_exist(root: &Path) -> bool {
    use prowave_engine::studio_instrument::Kind;
    [Kind::Piano, Kind::Strings, Kind::Horns, Kind::Bass]
        .into_iter()
        .all(|kind| {
            kind.factory_map().is_some_and(|(map, _)| {
                map.lines()
                    .filter_map(|line| line.trim().strip_prefix("sample="))
                    .map(str::trim)
                    .all(|sample| root.join(sample).is_file())
            })
        })
}

fn fetch_recordings(work: &Work) -> io::Result<()> {
    let dest = recordings_destination();
    if dest.exists() {
        return Err(io::Error::new(
            io::ErrorKind::AlreadyExists,
            dest.display().to_string(),
        ));
    }
    let root = dest
        .parent()
        .ok_or_else(|| invalid(tr("Invalid sample pack path")))?;
    fs::create_dir_all(root)?;
    let stage = tempfile::Builder::new()
        .prefix(".recordings-")
        .tempdir_in(root)?;
    let path = stage.path().join(ARCHIVE.name);
    let mut file = File::create_new(&path)?;
    work.total.store(ARCHIVE.bytes, Relaxed);
    let tls = ureq::tls::TlsConfig::builder()
        .root_certs(ureq::tls::RootCerts::PlatformVerifier)
        .build();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(tls)
        .timeout_connect(Some(Duration::from_secs(30)))
        .timeout_recv_response(Some(Duration::from_secs(30)))
        .timeout_recv_body(Some(Duration::from_secs(4 * 60 * 60)))
        .build()
        .into();
    let mut whole = Sha256::new();
    for part in PARTS {
        work.check()?;
        let mut response = agent
            .get(&format!("{RELEASE}/{}", part.name))
            .call()
            .map_err(io::Error::other)?;
        let mut digest = Sha256::new();
        copy_exact(
            response.body_mut().as_reader(),
            &mut file,
            part.bytes,
            work,
            |chunk| {
                digest.update(chunk);
                whole.update(chunk);
                work.done.fetch_add(chunk.len() as u64, Relaxed);
            },
        )?;
        verify(&part, digest)?;
    }
    verify(&ARCHIVE, whole)?;
    file.sync_all()?;
    drop(file);
    work.total.store(0, Relaxed);
    unpack_recordings(
        File::open(path)?,
        stage.path(),
        &dest,
        work,
        recording_files_exist,
    )
}

fn verify(asset: &Asset, digest: Sha256) -> io::Result<()> {
    if format!("{:x}", digest.finalize()) != asset.sha256 {
        return Err(invalid(&trf(
            "Sample pack checksum failed: {}",
            &[&asset.name],
        )));
    }
    Ok(())
}

enum Finished {
    Zip(Imported),
    Recordings,
}

struct Job {
    work: Arc<Work>,
    rx: mpsc::Receiver<io::Result<Finished>>,
    download: bool,
}

#[derive(Default)]
pub struct Panel {
    open: bool,
    job: Option<Job>,
    status: Option<String>,
}

impl Panel {
    pub fn open(&mut self) {
        self.open = true;
    }

    fn start(
        &mut self,
        ctx: &egui::Context,
        download: bool,
        run: impl FnOnce(&Work) -> io::Result<Finished> + Send + 'static,
    ) {
        if self.job.is_some() {
            self.status = Some(tr("A sample pack operation is already running").to_owned());
            return;
        }
        let work = Arc::new(Work::default());
        let shared = Arc::clone(&work);
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        match std::thread::Builder::new()
            .name("sample-packs".into())
            .spawn(move || {
                let _ = tx.send(run(&shared));
                ctx.request_repaint_of(egui::ViewportId::ROOT);
            }) {
            Ok(_) => {
                self.job = Some(Job { work, rx, download });
                self.status = None;
            }
            Err(e) => self.status = Some(trf("Sample pack operation failed: {}", &[&e])),
        }
    }

    pub fn zip(&mut self, ctx: &egui::Context, paths: Vec<PathBuf>) {
        self.open = true;
        self.start(ctx, false, move |work| {
            let library = crate::user_loops::user_loops_dir();
            let mut imported = Imported::default();
            for path in paths {
                imported += import_zip(&path, &library, work)
                    .map_err(|e| io::Error::other(format!("{}: {e}", path.display())))?;
            }
            Ok(Finished::Zip(imported))
        });
    }
}

pub fn poll(s: &mut UiState, ctx: &egui::Context) {
    let Some(job) = &s.sample_packs.job else {
        return;
    };
    let result = match job.rx.try_recv() {
        Ok(result) => result,
        Err(mpsc::TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        Err(mpsc::TryRecvError::Disconnected) => {
            Err(io::Error::other(tr("Sample pack worker stopped")))
        }
    };
    let was_zip = !job.download;
    s.sample_packs.job = None;
    if was_zip {
        s.user_loops.invalidate();
        s.browser.tagged_packs_changed();
    }
    let status = match result {
        Ok(Finished::Zip(imported)) => trf(
            "Imported loops: {} · One-shots: {}",
            &[&imported.loops, &imported.shots],
        ),
        Ok(Finished::Recordings) => tr("Studio recordings installed").to_owned(),
        Err(e) => trf("Sample pack operation failed: {}", &[&e]),
    };
    s.status = Some(status.clone());
    s.sample_packs.status = Some(status);
}

pub fn show_button(ui: &mut egui::Ui, panel: &mut Panel) {
    if ui
        .add(
            egui::Button::new(tr("Sample Packs…"))
                .fill(theme::active_tokens().well_bg)
                .stroke(theme::BORDER_STROKE)
                .min_size(egui::vec2(110.0, 28.0)),
        )
        .clicked()
    {
        panel.open();
    }
}

pub fn show(ctx: &egui::Context, panel: &mut Panel) {
    let mut open = panel.open;
    if !open {
        return;
    }
    egui::Window::new(tr("Sample Packs"))
        .id(egui::Id::unique("sample-pack-manager"))
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(420.0)
        .resizable(false)
        .open(&mut open)
        .frame(crate::fx_ui::studio_window(ctx))
        .show(ctx, |ui| {
            ui.heading(tr("Tagged User Loops and One-shots"));
            ui.label(tr("Drop a ZIP here to sort samples by type and read tempo, key and instrument tags."));
            if ui.add_enabled(panel.job.is_none(), egui::Button::new(tr("Import ZIP…"))).clicked() {
                if let Some(paths) = rfd::FileDialog::new().add_filter("ZIP", &["zip"]).pick_files() {
                    panel.zip(ctx, paths);
                }
            }
            ui.separator();
            ui.heading(tr("Studio Recordings"));
            ui.label(tr("Optional piano, strings, horns and bass recordings. The modeled instruments work without them."));
            if let Some(path) = studio_samples_root() {
                ui.colored_label(theme::ACCENT_EMERALD, tr("Studio recordings installed"))
                    .on_hover_text(path.display().to_string());
            } else if ui.add_enabled(panel.job.is_none(), egui::Button::new(tr("Download recordings (2.2 GB)"))).clicked() {
                panel.start(ctx, true, |work| fetch_recordings(work).map(|()| Finished::Recordings));
            }
            if let Some(job) = &panel.job {
                ui.separator();
                let done = job.work.done.load(Relaxed);
                let total = job.work.total.load(Relaxed);
                let phase = if !job.download {
                    tr("Sorting samples…")
                } else if total > 0 {
                    tr("Downloading recordings…")
                } else {
                    tr("Installing recordings…")
                };
                let progress = if total == 0 { 0.0 } else { done as f32 / total as f32 };
                ui.add(egui::ProgressBar::new(progress).text(phase).fill(theme::accent()));
                if ui.button(tr("Cancel")).clicked() {
                    job.work.cancelled.store(true, Relaxed);
                }
            }
            if let Some(status) = &panel.status {
                ui.label(status);
            }
        });
    panel.open = open;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zip_fixture(path: &Path, audio_name: &str, second: bool) {
        let wav = path.with_extension("wav");
        crate::sound_library::write_wav_file(&wav, &[0.15; 8_000], 1, 8_000).unwrap();
        let mut zip = zip::ZipWriter::new(File::create(path).unwrap());
        let bytes = fs::read(wav).unwrap();
        let op = zip::write::SimpleFileOptions::default();
        zip.start_file(audio_name, op).unwrap();
        zip.write_all(&bytes).unwrap();
        if second {
            zip.start_file("One Shots/Kick (G).wav", op).unwrap();
            zip.write_all(&bytes).unwrap();
        }
        zip.finish().unwrap();
    }

    #[test]
    fn zip_pack_sorts_tags_and_places_audio_regions() {
        let temp = tempfile::tempdir().unwrap();
        let zip = temp.path().join("Test Pack.zip");
        let library = temp.path().join("library");
        zip_fixture(&zip, "Drum Loops/Snare - 120 BPM A Min.wav", true);
        let imported = import_zip(&zip, &library, &Work::default()).unwrap();
        assert_eq!((imported.loops, imported.shots), (1, 1));
        let pack = fs::read_dir(library)
            .unwrap()
            .next()
            .unwrap()
            .unwrap()
            .path();
        let entry = crate::user_loops::read_entry(&pack.join("loops/00000.json")).unwrap();
        assert_eq!(entry.loop_type, LoopKind::Loop);
        assert_eq!(
            (entry.tempo, entry.key.as_str(), entry.scale),
            (120.0, "A", ScaleKind::Minor)
        );
        assert!(entry.descriptors.iter().any(|t| t == "Snare"));
        let shot = crate::user_loops::read_entry(&pack.join("one-shots/00001.json")).unwrap();
        assert_eq!(shot.loop_type, LoopKind::OneShot);
        let mut project = crate::model::Project::empty();
        let ctx = egui::Context::default();
        let ti =
            crate::user_loops::instantiate_user_loop_at_beat(&mut project, &entry, None, 4.0, &ctx)
                .unwrap();
        let placed = crate::user_loops::instantiate_user_loop_at_beat(
            &mut project,
            &shot,
            Some(ti),
            5.0,
            &ctx,
        )
        .unwrap();
        assert_eq!(ti, placed);
        let clips = &project.tracks[ti].regions;
        assert_eq!(clips.len(), 2);
        assert_eq!((clips[0].start_bar, clips[1].start_bar), (2.0, 2.25));
        assert!(clips
            .iter()
            .all(|r| r.audio.is_some() && r.notes.is_empty()));
    }

    #[test]
    fn invalid_or_cancelled_pack_leaves_nothing_published() {
        let temp = tempfile::tempdir().unwrap();
        let path = temp.path().join("Invalid.zip");
        let library = temp.path().join("library");
        zip_fixture(&path, "../outside.wav", false);
        assert!(import_zip(&path, &library, &Work::default()).is_err());
        assert!(!temp.path().join("outside.wav").exists());
        assert_eq!(fs::read_dir(&library).unwrap().count(), 0);
        let valid = temp.path().join("Valid.zip");
        zip_fixture(&valid, "Loops/Loop 95 BPM.wav", false);
        let work = Work::default();
        work.cancelled.store(true, Relaxed);
        assert!(import_zip(&valid, &library, &work).is_err());
        assert_eq!(fs::read_dir(library).unwrap().count(), 0);
    }

    #[test]
    fn recordings_require_a_safe_archive_and_verified_bytes() {
        let mut archive = tar::Builder::new(Vec::new());
        for (path, data) in [
            ("bramble-sounds-fixture/VERSION", b"1".as_slice()),
            (
                "bramble-sounds-fixture/samples/piano.wav",
                b"audio".as_slice(),
            ),
        ] {
            let mut header = tar::Header::new_gnu();
            header.set_mode(0o644);
            header.set_size(data.len() as u64);
            header.set_cksum();
            archive.append_data(&mut header, path, data).unwrap();
        }
        let bytes = archive.into_inner().unwrap();
        let stage = tempfile::tempdir().unwrap();
        let dest = stage.path().join("ready");
        unpack_recordings(&*bytes, stage.path(), &dest, &Work::default(), |path| {
            path.join("samples/piano.wav").is_file()
        })
        .unwrap();
        assert_eq!(fs::read(dest.join("samples/piano.wav")).unwrap(), b"audio");
        let mut archive = tar::Builder::new(Vec::new());
        let mut link = tar::Header::new_gnu();
        link.set_entry_type(tar::EntryType::Symlink);
        link.set_size(0);
        archive
            .append_link(&mut link, "bramble-sounds-bad/VERSION", "../ready/VERSION")
            .unwrap();
        let unsafe_bytes = archive.into_inner().unwrap();
        let other = stage.path().join("other");
        assert!(unpack_recordings(
            &*unsafe_bytes,
            stage.path(),
            &other,
            &Work::default(),
            |_| true
        )
        .is_err());
        assert!(!other.exists());
        assert!(copy_exact(&b"long"[..], io::sink(), 2, &Work::default(), |_| ()).is_err());
        assert!(verify(&PARTS[0], Sha256::new()).is_err());
    }
}
