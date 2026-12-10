//! Linked AAF export using bramble-apps/echoes-pro-studio's AAF writer (GPL-3.0-only).

use crate::i18n::{tr, trf};
use crate::model::{AutoMode, AutoPoint, Project, Region, TrackKind};
use lg_core::aaf::{Clip, Model, Track, VolPoint};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{mpsc, Arc};

const RATE: u32 = 48_000;
const MAX_CLIP_FRAMES: u64 = RATE as u64 * 600;

fn exportable(kind: TrackKind) -> bool {
    matches!(
        kind,
        TrackKind::Audio | TrackKind::Instrument | TrackKind::Drummer | TrackKind::Aria
    )
}

pub(crate) fn available(p: &Project) -> bool {
    p.tracks
        .iter()
        .any(|t| exportable(t.kind) && t.regions.iter().any(|r| !r.params.mute))
}

struct Span {
    start: f64,
    end: f64,
    regions: Vec<Region>,
}

fn spans(p: &Project, track: usize) -> Vec<Span> {
    let mut regions: Vec<_> = p.tracks[track]
        .regions
        .iter()
        .filter(|r| !r.params.mute)
        .map(|r| (p.region_start_beats(r), p.region_loop_end_beats(r), r))
        .filter(|(start, end, _)| end > start)
        .collect();
    regions.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out: Vec<Span> = Vec::new();
    for (start, end, r) in regions {
        // The interchange format sequences clips. Render overlapping regions together so
        // both sides of an overlap (including a crossfade) stay audible.
        if let Some(last) = out.last_mut().filter(|s| start < s.end - 1e-8) {
            last.end = last.end.max(end);
            last.regions.push(r.clone());
        } else {
            out.push(Span {
                start,
                end,
                regions: vec![r.clone()],
            });
        }
    }
    out
}

fn points(
    lane: &[AutoPoint],
    base: f32,
    map: &prowave_engine::TempoMap,
    end: f64,
    convert: impl Fn(f32) -> f32,
) -> Vec<VolPoint> {
    if lane.is_empty() {
        return vec![VolPoint {
            sample: 0,
            gain: convert(base),
        }];
    }
    let frame = |beat| (map.seconds_at(beat) * f64::from(RATE)).round() as u64;
    let mut out = Vec::new();
    let mut point = |beat, value| {
        let sample = frame(beat);
        if out.last().is_some_and(|p: &VolPoint| p.sample == sample) {
            out.pop();
        }
        out.push(VolPoint {
            sample,
            gain: convert(value),
        });
    };
    let eval = |beat| prowave_engine::lane_value(lane, beat).unwrap_or(base);
    let mut at = 0.0;
    point(at, eval(at));
    for to in lane
        .iter()
        .map(|p| p.beat)
        .filter(|b| *b > 0.0 && *b < end)
        .chain(std::iter::once(end))
    {
        for part in 1..=8 {
            let beat = at + (to - at) * (f64::from(part) / 8.0);
            point(beat, eval(beat));
        }
        at = to;
    }
    out
}

fn export(p: &Project, path: &Path, stop: &AtomicBool) -> Result<Option<usize>, String> {
    let parent = path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let parent = parent.canonicalize().map_err(|e| e.to_string())?;
    let media = tempfile::Builder::new()
        .prefix("AAF Media ")
        .tempdir_in(&parent)
        .map_err(|e| e.to_string())?;
    let map = p.tempo_map();
    let frame = |beat| (map.seconds_at(beat) * f64::from(RATE)).round() as u64;
    let any_solo = p.tracks.iter().any(|t| t.solo);
    let mut model = Model {
        name: p.name.clone(),
        edit_rate: RATE,
        ..Model::default()
    };
    for (i, t) in p.tracks.iter().enumerate() {
        let vca = t.vca.and_then(|v| p.tracks.get(v));
        if !exportable(t.kind)
            || t.mute
            || vca.is_some_and(|v| v.mute)
            || (any_solo && !t.solo && !vca.is_some_and(|v| v.solo))
        {
            continue;
        }
        let mut clips = Vec::new();
        let mut end_beat = 0.0_f64;
        for span in spans(p, i) {
            if stop.load(Ordering::Acquire) {
                return Ok(None);
            }
            if let Some(missing) = span.regions.iter().find_map(|r| r.missing.as_ref()) {
                return Err(trf("Missing audio: {}", &[&missing.source.display()]));
            }
            let start = frame(span.start);
            let length = frame(span.end).saturating_sub(start);
            if length == 0 {
                continue;
            }
            if length > MAX_CLIP_FRAMES {
                return Err(tr("AAF clip is longer than ten minutes").into());
            }
            let work = crate::bounce::isolated_track(p, i, span.regions, span.start);
            let Some(samples) =
                crate::bounce::render(work, RATE, length, &AtomicU64::new(0), stop)?
            else {
                return Ok(None);
            };
            let file = media
                .path()
                .join(format!("{:04}-{:04}.wav", i + 1, clips.len() + 1));
            prowave_engine::offline::write_wav_with_options(
                &file,
                &samples,
                RATE,
                prowave_engine::offline::BitDepth::Pcm24,
                false,
            )
            .map_err(|e| e.to_string())?;
            clips.push(Clip {
                file,
                start,
                offset: 0,
                length,
                channels: 2,
            });
            end_beat = end_beat.max(span.end);
        }
        if clips.is_empty() {
            continue;
        }
        let (volume, pan) = if t.auto.mode == AutoMode::Off {
            (&[][..], &[][..])
        } else {
            (t.auto.volume.as_slice(), t.auto.pan.as_slice())
        };
        let vca_db = vca.map_or(0.0, |v| v.volume_db);
        model.tracks.push(Track {
            name: t.name.clone(),
            clips,
            volume: points(volume, t.volume_db, &map, end_beat, |db| {
                10.0_f32.powf((db + vca_db) / 20.0)
            }),
            pan: points(pan, t.pan, &map, end_beat, |v| v),
        });
    }
    if model.tracks.is_empty() {
        return Err(tr("No audible tracks to export as AAF").into());
    }
    let data = lg_core::aaf::to_bytes(&model, RATE).map_err(|e| e.to_string())?;
    let mut out = tempfile::NamedTempFile::new_in(&parent).map_err(|e| e.to_string())?;
    out.write_all(&data)
        .and_then(|_| out.as_file().sync_all())
        .map_err(|e| e.to_string())?;
    if stop.load(Ordering::Acquire) {
        return Ok(None);
    }
    out.persist(path).map_err(|e| e.to_string())?;
    let _ = media.keep();
    Ok(Some(model.tracks.len()))
}

pub(crate) struct Job {
    recv: mpsc::Receiver<Result<Option<usize>, String>>,
    stop: Arc<AtomicBool>,
    path: PathBuf,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

pub(crate) fn start(p: &Project, path: PathBuf, ctx: &egui::Context) -> Result<Job, String> {
    let work = p.clone();
    let (send, recv) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let cancel = stop.clone();
    let target = path.clone();
    let ctx = ctx.clone();
    std::thread::Builder::new()
        .name("aaf-export".into())
        .spawn(move || {
            let result = export(&work, &target, &cancel);
            let _ = send.send(result);
            ctx.request_repaint();
        })
        .map_err(|e| e.to_string())?;
    Ok(Job { recv, stop, path })
}

pub(crate) fn show(ctx: &egui::Context, job: &mut Option<Job>) -> Option<String> {
    let export = job.as_ref()?;
    let message = match export.recv.try_recv() {
        Ok(Ok(Some(tracks))) => trf(
            "exported {} tracks to {}",
            &[&tracks, &export.path.display()],
        ),
        Ok(Ok(None)) => tr("Cancelled").to_owned(),
        Ok(Err(e)) => trf("Cannot export AAF: {}", &[&e]),
        Err(mpsc::TryRecvError::Disconnected) => tr("AAF export worker stopped").to_owned(),
        Err(mpsc::TryRecvError::Empty) => {
            egui::Window::new(tr("Exporting AAF"))
                .id(egui::Id::unique("aaf_export"))
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(
                            export
                                .path
                                .file_name()
                                .unwrap_or_default()
                                .to_string_lossy(),
                        );
                        if ui.button(tr("Cancel")).clicked() {
                            export.stop.store(true, Ordering::Release);
                        }
                    });
                });
            return None;
        }
    };
    *job = None;
    Some(message)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Note;

    #[test]
    fn aaf_roundtrip_links_rendered_regions_at_tempo_mapped_positions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Session.aaf");
        let mut p = Project::empty();
        let track = p.selected_track;
        let i = p
            .add_midi_region(track, 2.0, 1.0)
            .expect("instrument track");
        p.tracks[track].regions[i].notes = vec![Note {
            pitch: 69,
            vel: 120,
            len: 1.0,
            ..Default::default()
        }];
        p.tracks[track].volume_db = -6.0;
        p.tracks[track].pan = -0.5;
        assert_eq!(export(&p, &path, &AtomicBool::new(false)).unwrap(), Some(1));
        let model = lg_core::aaf::read(&path).unwrap();
        let t = &model.tracks[0];
        let clip = &t.clips[0];
        assert_eq!(clip.start, 2 * u64::from(RATE));
        assert_eq!(clip.length, 2 * u64::from(RATE));
        assert!((t.volume[0].gain - 10.0_f32.powf(-6.0 / 20.0)).abs() < 0.001);
        assert!((t.pan[0].gain + 0.5).abs() < 0.001);
        let audio = prowave_engine::AudioFile::open(&clip.file)
            .unwrap()
            .read_stereo()
            .unwrap();
        assert!(audio.iter().any(|v| v.abs() > 0.01));
        assert!(audio
            .as_chunks::<2>()
            .0
            .iter()
            .all(|f| (f[0] - f[1]).abs() < 1e-5));
    }
}
