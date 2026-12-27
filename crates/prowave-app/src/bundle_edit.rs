//! Native project editing using bramble-apps/echoes-pro-studio (GPL-3.0).
//! Dōri state and source links are stored separately from the native arrangement.

use crate::model::{
    AutoMode, AutoPoint, AutoTarget, Marker, MissingAudio, Note, Project, Region, TempoPoint,
    Track, TrackKind, MAX_BPM, MIN_BPM,
};
use crate::project_io;
use prowave_engine::{AudioFile, MAX_TRACKS};
use prowave_logicx_import::bundle::{events, markers, mixer, project as native, Bundle};
use prowave_project::{BundleRegionDoc, BundleTrackDoc};
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, String>;
type Strip = [u32; 2];
// The native writer reads the staged WAV's headers from a whole-file buffer.
const MAX_NATIVE_WAV_BYTES: u64 = 128 << 20;

#[path = "bundle_sampler.rs"]
mod sampler;

#[derive(Default)]
struct Links {
    tracks: HashMap<u64, Strip>,
    regions: HashMap<u64, native::Source>,
    next: u64,
}

pub(crate) struct EditableBundle {
    native: Bundle,
    links: Links,
}

impl Links {
    fn install(&mut self, project: &mut Project, docs: &[BundleTrackDoc]) {
        let mut seen = HashSet::new();
        self.tracks.clear();
        self.regions.clear();
        for (t, d) in project.tracks.iter_mut().zip(docs) {
            if t.bundle_id == 0 || !seen.insert(t.bundle_id) {
                self.next += 1;
                t.bundle_id = self.next;
                seen.insert(t.bundle_id);
            }
            if let Some(strip) = d.strip {
                self.tracks.insert(t.bundle_id, strip);
            }
            for (r, s) in t.regions.iter_mut().zip(&d.regions) {
                if r.params.bundle_id == 0 || !seen.insert(r.params.bundle_id) {
                    self.next += 1;
                    r.params.bundle_id = self.next;
                    seen.insert(r.params.bundle_id);
                }
                if let Some(s) = s {
                    self.regions.insert(
                        r.params.bundle_id,
                        native::Source {
                            folder: s.folder,
                            pos: s.position,
                            seq: s.sequence,
                            audio_region: s.audio_region,
                        },
                    );
                }
            }
        }
    }
}

impl EditableBundle {
    pub(crate) fn open(
        path: &Path,
        ctx: &egui::Context,
    ) -> Result<(Self, Project, crate::logicx::Report)> {
        let native = Bundle::open(path)?;
        let dir = sidecar_dir(&native, false)?;
        let sidecar = revision_path(&dir, native.revision(), native.summary_bytes());
        let mut links = Links::default();
        let (mut project, docs, report) = if exists_regular(&sidecar)? {
            let (p, warnings, docs) =
                project_io::open_project_with_links(&sidecar, ctx).map_err(|e| e.to_string())?;
            if docs.len() != p.tracks.len()
                || docs
                    .iter()
                    .zip(&p.tracks)
                    .any(|(d, t)| d.regions.len() != t.regions.len())
            {
                return Err("bundle sidecar track and region links do not match".into());
            }
            (
                p,
                docs,
                crate::logicx::Report {
                    notes: warnings,
                    ..Default::default()
                },
            )
        } else {
            import(&native, path, ctx)
        };
        if project.tracks.is_empty() {
            return Err("the arrangement has no editable tracks".into());
        }
        project.name.clone_from(&native.arrangement.name);
        links.install(&mut project, &docs);
        let report = crate::logicx::Report {
            tracks: project.tracks.len(),
            ..report
        };
        Ok((Self { native, links }, project, report))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.native.root
    }

    pub(crate) fn save(&mut self, p: &mut Project) -> Result<Vec<String>> {
        self.native.check_revision()?;
        let dir = sidecar_dir(&self.native, true)?;
        let staging = tempfile::tempdir_in(&dir).map_err(|e| e.to_string())?;
        let mut audio = PendingAudio::new(&self.native, staging.path());
        let mut instruments = sampler::Pending::new(&self.native.root, staging.path());
        let (edited, indices, mut outside) =
            self.project_for_save(p, &mut audio, &mut instruments)?;
        let save = self.native.prepare(&edited)?;
        let links = rebind(
            p,
            &edited,
            &indices,
            &save.model,
            &save.report.channels,
            &mut outside,
        );
        let next_path = revision_path(&dir, &save.raw, save.summary_bytes());
        let old_path = revision_path(&dir, self.native.revision(), self.native.summary_bytes());
        let _ = exists_regular(&next_path)?;
        if save.raw != self.native.revision() {
            keep_original(&dir, self.native.revision())?;
        }
        let archive = project_io::save_project_with_links(
            p,
            &staging.path().join("session.douri"),
            links.clone(),
        )
        .map_err(|e| e.to_string())?;
        self.native.check_revision()?;
        audio.install(&save.model)?;
        instruments.install()?;
        fs::rename(archive, &next_path).map_err(|e| e.to_string())?;
        self.native.commit(&save)?;
        self.native = Bundle::open(&self.native.root)?;
        self.links.install(p, &links);
        if old_path != next_path {
            if let Err(e) = fs::remove_file(&old_path) {
                if e.kind() != std::io::ErrorKind::NotFound {
                    tracing::warn!(path = %old_path.display(), %e, "cannot remove superseded bundle sidecar");
                }
            }
        }
        outside.extend(save.report.unsaved);
        outside.extend(save.report.unsaved_automation);
        outside.extend(save.report.left_out);
        outside.sort_unstable();
        outside.dedup();
        Ok(outside)
    }

    fn project_for_save(
        &self,
        p: &Project,
        audio: &mut PendingAudio<'_>,
        instruments: &mut sampler::Pending,
    ) -> Result<NativeEdit> {
        let original = &self.native.arrangement;
        let mut e = original.clone();
        e.tempo = f64::from(p.tempo);
        e.tempo_map = p
            .tempo_points()
            .into_iter()
            .map(|pt| (ticks(pt.beat), f64::from(pt.bpm)))
            .collect();
        e.signature = p.sig;
        if let Some(key) = key_name(p.key_root, p.key_scale) {
            e.key = key;
        }
        if !p.markers.is_empty() || !original.markers.is_empty() {
            e.markers = p
                .markers
                .iter()
                .map(|m| {
                    let tick = ticks(m.beat);
                    original.markers.iter().find(|r| r.0 == tick).map_or_else(
                        || markers::Marker::new(tick, &m.name),
                        |r| markers::Marker(tick, m.name.clone(), r.2.clone()),
                    )
                })
                .collect();
        }
        let known: HashSet<_> = self.links.tracks.values().copied().collect();
        let mut used_tracks = HashSet::new();
        let mut used_regions = HashSet::new();
        let sources: HashMap<_, _> = original
            .tracks
            .iter()
            .flat_map(|t| {
                t.regions
                    .iter()
                    .filter_map(|r| Some((r.source?, (strip(t), r))))
            })
            .collect();
        let owned: HashSet<_> = self.links.regions.values().copied().collect();
        let mut outside = Vec::new();
        let mut indices = Vec::new();
        e.tracks.clear();
        for (i, t) in p.tracks.iter().enumerate() {
            let id = self
                .links
                .tracks
                .get(&t.bundle_id)
                .filter(|&&id| used_tracks.insert(id));
            let before = id.and_then(|&id| original.tracks.iter().find(|s| strip(s) == id));
            let Some(kind) = native_kind(t.kind).or(before.map(|s| s.kind)) else {
                outside.push(t.name.clone());
                continue;
            };
            let mut channel = before.cloned().unwrap_or_else(|| native::Track {
                name: String::new(),
                channel: 0,
                row: 0,
                kind,
                regions: Vec::new(),
                volume_db: 0.0,
                pan: 0.0,
                mute: false,
                solo: false,
                automation: Vec::new(),
                plugins: Vec::new(),
                extra: Default::default(),
            });
            channel.name.clone_from(&t.name);
            channel.volume_db = t.volume_db;
            channel.pan = t.pan;
            channel.mute = t.mute;
            channel.solo = t.solo;
            set_automation(&mut channel, t);
            if let Some(sampler) = &t.sampler {
                use crate::sampler_load::SamplerSource;
                if matches!(
                    sampler.source,
                    SamplerSource::SoundFont { .. } | SamplerSource::Multisample { .. }
                ) && !instruments.stage(&sampler.source, &mut channel)?
                {
                    outside.push(format!("{} ({})", t.name, crate::i18n::tr("Sampler")));
                }
            }
            channel.regions.clear();
            if let Some(before) = before {
                channel.regions.extend(
                    before
                        .regions
                        .iter()
                        .filter(|r| r.source.is_none_or(|s| !owned.contains(&s)))
                        .cloned(),
                );
            }
            for r in &t.regions {
                let source = self
                    .links
                    .regions
                    .get(&r.params.bundle_id)
                    .and_then(|s| sources.get(s));
                let same_owner = source.is_some_and(|(owner, r)| {
                    Some(owner) == id && r.source.is_some_and(|s| used_regions.insert(s))
                });
                let base = source
                    .map(|(_, r)| *r)
                    .filter(|base| base.audio.is_some() == r.is_audio());
                if r.aria.is_some() || r.folder.is_some() {
                    outside.push(r.name.clone());
                    if same_owner {
                        channel.regions.extend(base.cloned());
                    }
                    continue;
                }
                let mut edit = edited_region(p, r, base, same_owner);
                if r.is_audio() && edit.audio.is_none() {
                    edit.audio = r
                        .audio
                        .as_ref()
                        .map(|clip| audio.stage(&clip.file))
                        .transpose()?
                        .flatten();
                    if edit.audio.is_none() {
                        outside.push(r.name.clone());
                        continue;
                    }
                }
                channel.regions.push(edit);
            }
            indices.push(Some(i));
            e.tracks.push(channel);
        }
        for t in &original.tracks {
            if !known.contains(&strip(t)) {
                indices.push(None);
                e.tracks.push(t.clone());
            }
        }
        Ok((e, indices, outside))
    }
}

type NativeEdit = (native::Project, Vec<Option<usize>>, Vec<String>);

struct PendingAudio<'a> {
    bundle: &'a Bundle,
    staging: &'a Path,
    can_add: bool,
    files: HashMap<PathBuf, PathBuf>,
}

impl<'a> PendingAudio<'a> {
    fn new(bundle: &'a Bundle, staging: &'a Path) -> Self {
        Self {
            bundle,
            staging,
            can_add: bundle.can_add_audio(),
            files: HashMap::new(),
        }
    }

    fn stage(&mut self, file: &AudioFile) -> Result<Option<native::AudioRef>> {
        if !self.can_add
            || !file
                .path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("wav"))
        {
            return Ok(None);
        }
        if let Some(path) = self.files.get(&file.path) {
            return Ok(Some(audio_ref(file, path.clone())));
        }
        let read = |e: std::io::Error| format!("{}: {e}", file.path.display());
        let source = File::open(&file.path).map_err(read)?;
        let meta = source.metadata().map_err(read)?;
        if !meta.is_file() || meta.len() > MAX_NATIVE_WAV_BYTES {
            return Ok(None);
        }
        let mut bytes = Vec::new();
        source
            .take(MAX_NATIVE_WAV_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(read)?;
        if bytes.len() as u64 > MAX_NATIVE_WAV_BYTES
            || !bytes.starts_with(b"RIFF")
            || bytes.get(8..12) != Some(b"WAVE")
        {
            return Ok(None);
        }
        let name = format!("Douri-{:x}.wav", Sha256::digest(&bytes));
        let path = self.staging.join(name);
        fs::write(&path, bytes).map_err(|e| format!("{}: {e}", path.display()))?;
        self.files.insert(file.path.clone(), path.clone());
        Ok(Some(audio_ref(file, path)))
    }

    fn install(&self, saved: &native::Project) -> Result<()> {
        let names: HashSet<_> = saved
            .tracks
            .iter()
            .flat_map(|t| &t.regions)
            .filter_map(|r| r.audio.as_ref()?.file.file_name())
            .collect();
        let mut paths = self
            .files
            .values()
            .filter(|path| path.file_name().is_some_and(|name| names.contains(name)))
            .peekable();
        if paths.peek().is_none() {
            return Ok(());
        }
        let media = self.bundle.root.join("Media");
        ensure_dir(&media)?;
        let dir = if self.bundle.arrangement_file() == Path::new("projectData") {
            media
        } else {
            let dir = media.join("Audio Files");
            ensure_dir(&dir)?;
            dir
        };
        for source in paths {
            let name = source.file_name().ok_or("invalid staged media name")?;
            let target = dir.join(name);
            if exists_regular(&target)? {
                if fs::metadata(&target).map_err(|e| e.to_string())?.len() > MAX_NATIVE_WAV_BYTES
                    || fs::read(&target).map_err(|e| e.to_string())?
                        != fs::read(source).map_err(|e| e.to_string())?
                {
                    return Err(format!(
                        "{}: existing bundle media differs",
                        target.display()
                    ));
                }
                continue;
            }
            let mut temp = tempfile::NamedTempFile::new_in(&dir).map_err(|e| e.to_string())?;
            std::io::copy(
                &mut File::open(source).map_err(|e| e.to_string())?,
                &mut temp,
            )
            .and_then(|_| temp.as_file().sync_all())
            .map_err(|e| format!("{}: {e}", target.display()))?;
            temp.persist_noclobber(&target)
                .map_err(|e| format!("{}: {}", target.display(), e.error))?;
        }
        Ok(())
    }
}

fn audio_ref(file: &AudioFile, path: PathBuf) -> native::AudioRef {
    native::AudioRef {
        file: path,
        seconds: file.frames as f64 / f64::from(file.sample_rate.max(1)),
    }
}

fn ensure_dir(path: &Path) -> Result<()> {
    match path.symlink_metadata() {
        Ok(meta) if meta.is_dir() => Ok(()),
        Ok(_) => Err(format!(
            "{}: expected an ordinary directory",
            path.display()
        )),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            fs::create_dir(path).map_err(|e| format!("{}: {e}", path.display()))
        }
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn import(
    bundle: &Bundle,
    path: &Path,
    ctx: &egui::Context,
) -> (Project, Vec<BundleTrackDoc>, crate::logicx::Report) {
    let original = &bundle.arrangement;
    let (mut p, mut report) = match crate::logicx::new_project(path, ctx) {
        Ok(imported) => imported,
        Err(e) => {
            tracing::debug!(%e, "no secondary channel strip import");
            (Project::empty(), crate::logicx::Report::default())
        }
    };
    let mut imported = std::mem::take(&mut p.tracks);
    p.tempo = if original.tempo.is_finite() && original.tempo > 0.0 {
        (original.tempo as f32).clamp(MIN_BPM, MAX_BPM)
    } else {
        p.tempo
    };
    p.sig = original.signature;
    p.tempo_ramp = original
        .global
        .tempo_curves
        .iter()
        .any(|&(at, shape)| at == 0 && shape != 0);
    p.tempo_changes = original
        .tempo_map
        .iter()
        .skip_while(|(at, _)| *at == 0)
        .map(|&(at, bpm)| TempoPoint {
            beat: beats(at),
            bpm: bpm as f32,
            ramp: original
                .global
                .tempo_curves
                .iter()
                .any(|&(tick, shape)| tick == at && shape != 0),
        })
        .collect();
    p.tidy_tempo();
    let key = original
        .key
        .replace('\u{266d}', "b")
        .replace('\u{266f}', "#")
        .replace(" major", "maj")
        .replace(" minor", "min");
    let (root, scale) = crate::model::parse_key_str(&key);
    p.set_key_at(1, root, scale);
    for &(at, n, d) in &original.global.signatures {
        let bar = (p.beats_to_bar(beats(at)).round() as u32).saturating_add(1);
        p.set_signature_from(bar, (n, d));
    }
    p.markers = original
        .markers
        .iter()
        .map(|m| Marker {
            beat: beats(m.0),
            name: m.1.clone(),
            color: crate::theme::accent(),
        })
        .collect();
    let mut docs = Vec::new();
    for t in original.tracks.iter().take(MAX_TRACKS) {
        let kind = match t.kind {
            native::TrackKind::Instrument => TrackKind::Instrument,
            native::TrackKind::Audio => TrackKind::Audio,
            native::TrackKind::Drummer => TrackKind::Drummer,
        };
        let mut track = imported
            .iter()
            .position(|i| i.name == t.name && i.kind == kind)
            .map_or_else(|| Track::new(&t.name, kind), |i| imported.remove(i));
        track.volume_db = t.volume_db.clamp(-60.0, 6.0);
        track.pan = t.pan.clamp(-1.0, 1.0);
        track.mute = t.mute;
        track.solo = t.solo;
        import_automation(&mut track, t);
        track.regions = t
            .regions
            .iter()
            .map(|r| imported_region(&p, &bundle.root, r, ctx, &mut report.notes))
            .collect();
        docs.push(BundleTrackDoc {
            strip: Some(strip(t)),
            regions: t.regions.iter().map(|r| r.source.map(region_doc)).collect(),
        });
        p.tracks.push(track);
    }
    (p, docs, report)
}

fn native_kind(kind: TrackKind) -> Option<native::TrackKind> {
    match kind {
        TrackKind::Instrument | TrackKind::ExternalMidi => Some(native::TrackKind::Instrument),
        TrackKind::Drummer => Some(native::TrackKind::Drummer),
        TrackKind::Audio => Some(native::TrackKind::Audio),
        _ => None,
    }
}

fn strip(t: &native::Track) -> Strip {
    [t.channel, t.row]
}

fn region_doc(s: native::Source) -> BundleRegionDoc {
    BundleRegionDoc {
        folder: s.folder,
        position: s.pos,
        sequence: s.seq,
        audio_region: s.audio_region,
    }
}

fn beats(ticks: u32) -> f64 {
    f64::from(ticks) / f64::from(events::PPQ)
}

fn ticks(beat: f64) -> u32 {
    (beat * f64::from(events::PPQ)).round() as u32
}

fn key_name(root: u8, scale: u8) -> Option<String> {
    let suffix = match scale {
        0 => "maj",
        1 => "min",
        _ => return None,
    };
    let key = crate::model::legacy_key_str(root, scale).strip_suffix(suffix)?;
    Some(format!(
        "{key} {}",
        if scale == 0 { "major" } else { "minor" }
    ))
}

fn imported_region(
    p: &Project,
    root: &Path,
    r: &native::Region,
    ctx: &egui::Context,
    warnings: &mut Vec<String>,
) -> Region {
    let start = p.beats_to_bar(beats(r.start));
    let end = p.beats_to_bar(beats(r.start.saturating_add(r.length)));
    let mut region = Region::new_midi(&r.name, 1.0 + start as f32, (end - start) as f32);
    region.params.mute = r.muted;
    region.params.transpose = r.props.transpose;
    region.params.velocity = r.props.velocity;
    region.params.gain_db = f32::from(r.props.gain);
    region.params.fade_in = f32::from(r.props.fade_in.0) * p.tempo / 60_000.0;
    region.params.fade_out = f32::from(r.props.fade_out.0) * p.tempo / 60_000.0;
    region.params.loop_beats = if r.props.looped {
        beats(
            r.props
                .loop_to
                .saturating_sub(r.start.saturating_add(r.length)),
        ) as f32
    } else {
        0.0
    };
    if let Some(audio) = &r.audio {
        let found = audio.file.file_name().and_then(|name| {
            [
                "Media/Audio Files",
                "Media/Recording",
                "Media",
                "Audio Files",
            ]
            .into_iter()
            .filter_map(|part| root.join(part).join(name).canonicalize().ok())
            .find(|file| file.starts_with(root) && file.is_file())
        });
        match found.as_deref().map(AudioFile::open) {
            Some(Ok(file)) => {
                let mut audio = crate::import::audio_region(file, ctx);
                audio.start_frame = u64::from(r.props.audio_offset);
                audio.len_frames = (r.length != 0).then(|| {
                    let map = p.tempo_map();
                    let from = map.seconds_at(beats(r.start));
                    let to = map.seconds_at(beats(r.start.saturating_add(r.length)));
                    ((to - from) * f64::from(audio.file.sample_rate)).round() as u64
                });
                region.audio = Some(audio);
            }
            other => {
                if let Some(Err(e)) = other {
                    tracing::warn!(file = %audio.file.display(), %e, "cannot read bundle audio");
                }
                warnings.push(audio.file.display().to_string());
                region.missing = Some(MissingAudio {
                    source: audio.file.clone(),
                    flex: None,
                });
            }
        }
    } else {
        region.notes = r
            .notes
            .iter()
            .map(|n| Note {
                start: beats(n.pos.saturating_sub(r.start)) as f32,
                len: beats(n.len) as f32,
                pitch: n.pitch,
                vel: n.velocity,
                mute: n.muted,
                lyric: Default::default(),
                phoneme: Default::default(),
                aria_id: None,
                expression: Default::default(),
            })
            .collect();
    }
    region
}

fn edited_region(
    p: &Project,
    r: &Region,
    old: Option<&native::Region>,
    same: bool,
) -> native::Region {
    let start = ticks(p.region_start_beats(r));
    let length = ticks(p.region_len_beats(r)).max(1);
    let mut props = old.map_or_else(native::RegionProps::default, |r| r.props);
    props.transpose = r.params.transpose;
    props.velocity = r.params.velocity;
    props.gain = r.params.gain_db.round() as i8;
    props.looped = r.params.loop_beats > 0.0;
    props.loop_to = start
        .saturating_add(length)
        .saturating_add(ticks(f64::from(r.params.loop_beats)));
    props.fade_in.0 = (r.params.fade_in * 60_000.0 / p.tempo).round() as u16;
    props.fade_out.0 = (r.params.fade_out * 60_000.0 / p.tempo).round() as u16;
    if let Some(a) = &r.audio {
        props.audio_offset = u32::try_from(a.part().0).unwrap_or(u32::MAX);
    }
    let source = old.and_then(|r| r.source);
    native::Region {
        name: r.name.clone(),
        start,
        length,
        props,
        muted: r.params.mute,
        source: source.filter(|_| same),
        origin: source.filter(|_| !same),
        ext: old.map_or_else(Default::default, |r| r.ext.clone()),
        audio: old.and_then(|r| r.audio.clone()),
        notes: r
            .notes
            .iter()
            .enumerate()
            .map(|(i, n)| events::Note {
                channel: old.and_then(|r| r.notes.get(i)).map_or(0, |n| n.channel),
                pitch: n.pitch,
                velocity: n.vel,
                pos: start.saturating_add(ticks(f64::from(n.start))),
                len: ticks(f64::from(n.len)).max(1),
                muted: n.mute,
            })
            .collect(),
    }
}

fn lane_target(l: &native::AutoLane) -> Option<AutoTarget> {
    if l.plugin.is_some() || l.relative || l.muted {
        return None;
    }
    match l.param {
        7 => Some(AutoTarget::Volume),
        10 => Some(AutoTarget::Pan),
        _ => None,
    }
}

fn import_automation(track: &mut Track, from: &native::Track) {
    for lane in &from.automation {
        let Some(target) = lane_target(lane) else {
            continue;
        };
        *track.auto.lane_mut(target) = lane
            .points
            .iter()
            .map(|&(pos, value)| AutoPoint {
                beat: beats(pos),
                value: if target == AutoTarget::Volume {
                    mixer::fader_to_db(f32::from(value)).clamp(-60.0, 6.0)
                } else {
                    ((f32::from(value) - 64.0) / 63.0).clamp(-1.0, 1.0)
                },
                curve: lane
                    .curves
                    .iter()
                    .find(|c| c.0 == pos)
                    .map_or(0.0, |c| f32::from(c.1) / 99.0),
                handles: None,
            })
            .collect();
        track.auto.mode = AutoMode::Read;
    }
}

fn set_automation(channel: &mut native::Track, from: &Track) {
    for (param, target) in [(7, AutoTarget::Volume), (10, AutoTarget::Pan)] {
        let points = from.auto.lane(target);
        let exists = channel
            .automation
            .iter()
            .any(|l| lane_target(l) == Some(target));
        if points.is_empty() && !exists {
            continue;
        }
        let mut lane = channel
            .automation
            .iter()
            .find(|l| lane_target(l) == Some(target))
            .cloned()
            .unwrap_or_else(|| native::AutoLane {
                param,
                ..Default::default()
            });
        let values: Vec<_> = points
            .iter()
            .map(|p| {
                (
                    ticks(p.beat),
                    if param == 7 {
                        mixer::db_to_fader(p.value).round().clamp(0.0, 127.0) as u8
                    } else {
                        (p.value * 63.0 + 64.0).round().clamp(0.0, 127.0) as u8
                    },
                )
            })
            .collect();
        if lane.points != values {
            lane.points = values;
            lane.fine.clear();
        }
        lane.curves = points
            .iter()
            .filter(|p| p.curve != 0.0)
            .map(|p| (ticks(p.beat), (p.curve * 99.0).round() as i8))
            .collect();
        channel
            .automation
            .retain(|l| lane_target(l) != Some(target));
        if !lane.points.is_empty() {
            channel.automation.push(lane);
        }
    }
}

fn rebind(
    p: &Project,
    edited: &native::Project,
    indices: &[Option<usize>],
    saved: &native::Project,
    new_channels: &[(usize, u32, u32)],
    outside: &mut Vec<String>,
) -> Vec<BundleTrackDoc> {
    let mut docs: Vec<_> = p
        .tracks
        .iter()
        .map(|t| BundleTrackDoc {
            strip: None,
            regions: vec![None; t.regions.len()],
        })
        .collect();
    let mut used_tracks = HashSet::new();
    for (idx, app) in indices
        .iter()
        .enumerate()
        .filter_map(|(i, app)| Some((i, (*app)?)))
    {
        let old = &edited.tracks[idx];
        let channel = new_channels
            .iter()
            .find(|c| c.0 == idx)
            .map_or(old.channel, |c| c.1);
        let Some(t) = saved
            .tracks
            .iter()
            .filter(|t| t.channel == channel && !used_tracks.contains(&strip(t)))
            .min_by_key(|t| t.row.abs_diff(old.row))
        else {
            outside.push(p.tracks[app].name.clone());
            continue;
        };
        used_tracks.insert(strip(t));
        docs[app].strip = Some(strip(t));
        let mut used = HashSet::new();
        for (r, binding) in p.tracks[app].regions.iter().zip(&mut docs[app].regions) {
            let start = ticks(p.region_start_beats(r));
            let candidate = t
                .regions
                .iter()
                .filter_map(|n| Some((n.source?, n)))
                .filter(|(s, n)| {
                    !used.contains(s) && n.start == start && n.audio.is_some() == r.is_audio()
                })
                .min_by_key(|(_, n)| {
                    (
                        n.name != r.name,
                        n.length.abs_diff(ticks(p.region_len_beats(r))),
                    )
                });
            if let Some((s, n)) = candidate {
                used.insert(s);
                *binding = Some(region_doc(s));
                if n.length != ticks(p.region_len_beats(r)) || n.name != r.name {
                    outside.push(r.name.clone());
                }
            }
        }
    }
    docs
}

fn sidecar_dir(b: &Bundle, create: bool) -> Result<PathBuf> {
    let key = Sha256::digest(b.arrangement_file().as_os_str().as_encoded_bytes());
    let parent = b.root.join("Douri");
    let dir = parent.join(format!("{key:x}"));
    for path in [&parent, &dir] {
        match path.symlink_metadata() {
            Ok(meta) if meta.is_dir() => (),
            Ok(_) => {
                return Err(format!(
                    "{}: expected an ordinary directory",
                    path.display()
                ))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                if create {
                    fs::create_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
                }
            }
            Err(e) => return Err(format!("{}: {e}", path.display())),
        }
    }
    Ok(dir)
}

fn revision_path(dir: &Path, raw: &[u8], summary: &[u8]) -> PathBuf {
    let mut digest = Sha256::new();
    digest.update((raw.len() as u64).to_le_bytes());
    digest.update(raw);
    digest.update(summary);
    dir.join(format!("{:x}.douri", digest.finalize()))
}

fn exists_regular(path: &Path) -> Result<bool> {
    match path.symlink_metadata() {
        Ok(m) if m.is_file() => Ok(true),
        Ok(_) => Err(format!("{}: expected a regular file", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

fn keep_original(dir: &Path, data: &[u8]) -> Result<()> {
    let path = dir.join("Original");
    if !exists_regular(&path)? {
        let mut backup = tempfile::NamedTempFile::new_in(dir).map_err(|e| e.to_string())?;
        backup
            .write_all(data)
            .and_then(|()| backup.as_file().sync_all())
            .map_err(|e| e.to_string())?;
        backup
            .persist_noclobber(path)
            .map_err(|e| e.error.to_string())?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn create_bundle(path: &Path, bytes: &[u8], keyed: bool) {
        if keyed {
            lg_core::bandsave::make_band(path, bytes).unwrap();
        } else {
            let alt = path.join("Alternatives/000");
            fs::create_dir_all(&alt).unwrap();
            fs::write(alt.join("ProjectData"), bytes).unwrap();
            fs::write(alt.join("MetaData.plist"), lg_core::genproj::meta_plist()).unwrap();
        }
    }

    fn with_sampler_state(mut bytes: Vec<u8>, mapping: &[u8]) -> Vec<u8> {
        let chunks = lg_core::chunks::walk(&bytes).unwrap();
        let slots = lg_core::plugin::studio_slots(&chunks);
        let strip = chunks
            .iter()
            .position(|c| c.is("AuCO") && c.raw.get(0x28) == Some(&0x43))
            .expect("instrument strip in the project seed");
        let unit = chunks[strip + 1..]
            .iter()
            .take_while(|c| c.is("AuCU") || c.is("AuCn"))
            .find(|c| c.is("AuCU") && slots.get(&c.start) == Some(&2))
            .expect("an instrument slot in the project seed");
        let start = unit.start;
        let end = start + unit.raw.len();
        let mut replacement = unit.raw[..unit.raw.len().min(36 + 0x98)].to_vec();
        replacement.resize(36 + 0x98, 0);
        replacement[36 + 0x78..].fill(0);
        replacement[36 + 0x78..36 + 0x7f].copy_from_slice(b"Sampler");
        replacement[36 + 0x80..36 + 0x84].copy_from_slice(b"MELC");
        replacement.extend_from_slice(mapping);
        let len = (replacement.len() - 36) as u64;
        replacement[28..36].copy_from_slice(&len.to_le_bytes());
        bytes.splice(start..end, replacement);
        let data_len = (bytes.len() - 24) as u32;
        bytes[16..20].copy_from_slice(&data_len.to_le_bytes());
        bytes
    }

    #[test]
    fn multisample_bundle_reopens_with_native_exs_and_portable_waveform() {
        use crate::model::SamplerUse;
        use crate::sampler_load::{build_zones, tests::keygroup_fixture, SamplerSource};

        let tmp = tempfile::tempdir().unwrap();
        let source = keygroup_fixture(tmp.path());
        let ctx = egui::Context::default();
        let original = lg_core::genproj::project_data(17);
        let path = tmp.path().join("No map.logicx");
        create_bundle(&path, &original, false);
        let (mut editable, mut project, _) = EditableBundle::open(&path, &ctx).unwrap();
        project.tracks[0].sampler = Some(SamplerUse::new(source.clone()));
        let report = editable.save(&mut project).unwrap();
        assert!(
            report.iter().any(|line| line.contains("(Sampler)")),
            "{report:?}"
        );
        let exported = |root: &Path| {
            fs::read_dir(root.join("Sampler Instruments"))
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .find(|p| p.extension().is_some_and(|ext| ext == "exs"))
                .expect("separately loadable EXS")
        };
        let mut old_map = prowave_exs::load(&exported(&path)).unwrap();
        old_map.name = "Opaque original map".to_owned();
        old_map.zones[0].key_low = 41;
        old_map.zones[0].vel_low = 50;
        let bytes = with_sampler_state(original, &prowave_exs::encode(&old_map).unwrap());

        for (name, keyed) in [("Embedded.logicx", false), ("Embedded.band", true)] {
            let path = tmp.path().join(name);
            create_bundle(&path, &bytes, keyed);
            let (mut editable, mut project, _) = EditableBundle::open(&path, &ctx).unwrap();
            project.tracks[0].sampler = Some(SamplerUse::new(source.clone()));
            let report = editable.save(&mut project).unwrap();
            assert!(
                !report.iter().any(|line| line.contains("(Sampler)")),
                "{name}: {report:?}"
            );
            let (_, project, _) = EditableBundle::open(&path, &ctx).unwrap();
            assert_eq!(project.tracks[0].sampler.as_ref().unwrap().source, source);

            let relocated = tmp.path().join(format!("Moved {name}"));
            fs::rename(path, &relocated).unwrap();
            let native = Bundle::open(&relocated).unwrap();
            let state = native.arrangement.tracks[0]
                .plugins
                .iter()
                .find(|u| u.slot == 2 && u.name == "Sampler")
                .and_then(|u| u.state.as_deref())
                .expect("embedded native map");
            let embedded = lg_core::unitcode::embedded_exs(state).unwrap();
            let mapping = prowave_exs::parse(&embedded).unwrap();
            assert_eq!(mapping.name, old_map.name);
            assert_eq!(mapping.zones[0].key_low, 30, "{name}");
            assert_eq!(mapping.zones[0].vel_low, 5, "{name}");
            assert_eq!(mapping.zones[0].loop_end, 59, "{name}");
            assert!(relocated
                .join("Sampler Instruments")
                .join(&mapping.samples[0].file_name)
                .is_file());
            let loaded = build_zones(&SamplerSource::Exs(exported(&relocated))).unwrap();
            assert_eq!(loaded[0].loop_end, 60);
            assert_eq!(loaded[0].sample.frames[0], [0.5, 0.5]);
        }
    }

    #[test]
    fn edited_package_and_sidecar_reopen_independently() {
        let tmp = tempfile::tempdir().unwrap();
        for (name, keyed) in [
            ("Test.logicx", false),
            ("Modern.band", false),
            ("Legacy.band", true),
        ] {
            let path = tmp.path().join(name);
            let bytes = lg_core::genproj::project_data(7);
            let native = native::read_project_data(&bytes).unwrap();
            let track = &native.tracks[0];
            let (bytes, _) =
                lg_core::newproj::with_region_model(&bytes, track.channel, track.row).unwrap();
            create_bundle(&path, &bytes, keyed);
            let ctx = egui::Context::default();
            let (mut bundle, mut project, _) = EditableBundle::open(&path, &ctx).unwrap();
            project.tempo = 111.0;
            let ti = project
                .tracks
                .iter()
                .position(|t| !t.regions.is_empty())
                .unwrap();
            project.tracks[ti].regions[0].notes = vec![Note {
                start: 0.5,
                len: 0.5,
                pitch: 64,
                vel: 97,
                ..Default::default()
            }];
            project.tracks[ti].regions[0].start_bar = 3.0;
            project.tracks[ti].auto.mode = AutoMode::Latch;
            bundle.save(&mut project).unwrap();
            project.tracks[ti].regions[0].start_bar = 5.0;
            bundle.save(&mut project).unwrap();

            let native = Bundle::open(&path).unwrap();
            let native_track = &native.arrangement.tracks[ti];
            assert_eq!(native_track.regions.len(), 1, "{name}");
            assert_eq!(native_track.regions[0].start, 16 * events::PPQ, "{name}");
            assert_eq!(native_track.regions[0].notes[0].pitch, 64, "{name}");
            assert_eq!(native.arrangement.tempo, 111.0, "{name}");
            let (_, reopened, _) = EditableBundle::open(&path, &ctx).unwrap();
            assert_eq!(reopened.tracks[ti].auto.mode, AutoMode::Latch, "{name}");
            assert_eq!(reopened.tracks[ti].regions[0].start_bar, 5.0, "{name}");
        }
    }
}
