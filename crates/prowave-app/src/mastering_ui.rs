//! Master-bus analysis workflow adapted from bramble-apps/echoes-pro-studio (GPL-3.0).

use crate::i18n::{tr, trf};
use crate::model::{Insert, Project};
use crate::UiState;
use prowave_engine::{master_assist, AudioFile, FxKind, MAX_INSERTS};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;

const RATE: u32 = 48_000;
const MAX_SECONDS: u32 = 900;

#[derive(Default)]
pub(crate) struct State {
    reference: Option<PathBuf>,
    job: Option<Job>,
}

struct Job {
    result: JoinHandle<Result<Option<master_assist::Analysis>, String>>,
    cancel: Arc<AtomicBool>,
    rendered: Arc<AtomicU64>,
    total: u64,
    slot: usize,
    expected: prowave_project::ProjectDoc,
}

impl Drop for State {
    fn drop(&mut self) {
        if let Some(job) = &self.job {
            job.cancel.store(true, Ordering::Release);
        }
    }
}

pub(crate) fn open(p: &mut Project, s: &mut UiState) {
    let slot = if let Some(slot) = p
        .master_inserts
        .iter()
        .position(|i| i.kind == FxKind::MasteringAssistant)
    {
        slot
    } else if p.master_inserts.len() < MAX_INSERTS {
        let slot = p.master_inserts.len();
        p.master_inserts
            .push(Insert::new(FxKind::MasteringAssistant));
        p.song_rev = p.song_rev.wrapping_add(1);
        slot
    } else {
        s.status = Some(tr("No free insert slot").into());
        return;
    };
    s.mixer.fx_window = Some((crate::mixer::MASTER_STRIP, slot));
}

impl State {
    fn start(&mut self, project: &Project, slot: usize) -> Result<(), String> {
        let (start, end) = if project.cycle {
            (project.cycle_start, project.cycle_end)
        } else {
            let end = project
                .tracks
                .iter()
                .flat_map(|t| &t.regions)
                .map(|r| project.region_loop_end_beats(r))
                .fold(0.0, f64::max);
            (0.0, end)
        };
        let frames = crate::bounce::frames_between(project, start, end, RATE);
        if frames == 0 {
            return Err(tr("No audible mix to analyze").into());
        }
        if frames > u64::from(RATE) * u64::from(MAX_SECONDS) {
            return Err(tr("Mix is too long; select a shorter cycle").into());
        }
        let total = frames.max(u64::from(RATE) / 2);
        let mut snapshot = project.clone();
        snapshot.cycle = false;
        snapshot.metronome = false;
        snapshot.recording = false;
        snapshot.counting_in = false;
        snapshot.playing = false;
        snapshot.position_beats = start;
        snapshot.master_inserts.truncate(slot);
        let cancel = Arc::new(AtomicBool::new(false));
        let rendered = Arc::new(AtomicU64::new(0));
        let reference = self.reference.clone();
        let amount = project.master_inserts[slot].params[3] * 0.01;
        let result = {
            let cancel = Arc::clone(&cancel);
            let rendered = Arc::clone(&rendered);
            std::thread::Builder::new()
                .name("master-analysis".into())
                .spawn(move || {
                    let Some(mut mix) =
                        crate::bounce::render(snapshot, RATE, frames, &rendered, &cancel)?
                    else {
                        return Ok(None);
                    };
                    mix.resize(total as usize * 2, 0.0);
                    let reference = reference
                        .map(|path| read_reference(path, &cancel))
                        .transpose()?
                        .flatten();
                    if cancel.load(Ordering::Acquire) {
                        return Ok(None);
                    }
                    let input = reference
                        .as_ref()
                        .map(|(rate, audio)| (audio.as_slice(), *rate));
                    let result = master_assist::analyze(&mix, RATE as f32, input, amount, || {
                        cancel.load(Ordering::Acquire)
                    });
                    if result.is_none() && !cancel.load(Ordering::Acquire) {
                        Err(tr("No audible mix to analyze").into())
                    } else {
                        Ok(result)
                    }
                })
                .map_err(|e| e.to_string())?
        };
        self.job = Some(Job {
            result,
            cancel,
            rendered,
            total: frames,
            slot,
            expected: crate::file_commands::content(project),
        });
        Ok(())
    }

    pub(crate) fn controls(&mut self, ui: &mut egui::Ui) -> bool {
        if let Some(job) = &self.job {
            ui.horizontal(|ui| {
                let progress = job.rendered.load(Ordering::Relaxed) as f32 / job.total as f32;
                ui.add(egui::ProgressBar::new(progress).desired_width(185.0));
                if ui.button(tr("Cancel")).clicked() {
                    job.cancel.store(true, Ordering::Release);
                }
            });
            return false;
        }
        ui.horizontal(|ui| {
            if ui.button(tr("Choose Reference…")).clicked() {
                if let Some(path) = rfd::FileDialog::new()
                    .set_title(tr("Choose Reference…"))
                    .pick_file()
                {
                    self.reference = Some(path);
                }
            }
            if let Some(path) = &self.reference {
                let name = path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy();
                ui.add(
                    egui::Label::new(egui::RichText::new(name).color(crate::theme::TEXT_MUTED))
                        .truncate(),
                )
                .on_hover_text(path.display().to_string());
                if ui.button(tr("Clear")).clicked() {
                    self.reference = None;
                }
            }
        });
        ui.button(tr("Analyze Mix")).clicked()
    }

    pub(crate) fn analyze(&mut self, p: &Project, slot: usize) -> Option<String> {
        self.start(p, slot)
            .err()
            .map(|e| trf("Cannot analyze mix: {}", &[&e]))
    }
}

fn read_reference(path: PathBuf, cancel: &AtomicBool) -> Result<Option<(f32, Vec<f32>)>, String> {
    let file =
        AudioFile::open(&path).map_err(|e| trf("Cannot read {}: {}", &[&path.display(), &e]))?;
    if file.channels > 2 {
        return Err(tr("The reference has more than two channels").into());
    }
    if file.frames > u64::from(file.sample_rate) * u64::from(MAX_SECONDS) {
        return Err(tr("The reference is longer than 15 minutes").into());
    }
    let rate = file.sample_rate as f32;
    file.read_stereo_up_to(f64::from(MAX_SECONDS), |_, _| {
        !cancel.load(Ordering::Acquire)
    })
    .map(|samples| samples.map(|samples| (rate, samples)))
    .map_err(|e| trf("Cannot read {}: {}", &[&path.display(), &e]))
}

pub(crate) fn advance(p: &mut Project, s: &mut UiState, ctx: &egui::Context) {
    let Some(job) = s.mastering.job.as_ref() else {
        return;
    };
    if !job.result.is_finished() {
        ctx.request_repaint_after(std::time::Duration::from_millis(60));
        return;
    }
    let Some(job) = s.mastering.job.take() else {
        return;
    };
    let result = job
        .result
        .join()
        .unwrap_or_else(|_| Err(tr("Analysis worker stopped").into()));
    if job.cancel.load(Ordering::Acquire) {
        return;
    }
    match result {
        Ok(Some(result)) if job.expected == crate::file_commands::content(p) => {
            if let Some(insert) = p
                .master_inserts
                .get_mut(job.slot)
                .filter(|i| i.kind == FxKind::MasteringAssistant)
            {
                insert.params[master_assist::BAND_START..][..result.eq.len()]
                    .copy_from_slice(&result.eq);
                insert.params[master_assist::LEVEL] = result.lufs;
                insert.params[master_assist::WIDTH] = result.width_percent;
                p.song_rev = p.song_rev.wrapping_add(1);
            }
        }
        Ok(Some(_)) => s.status = Some(tr("Mix changed during analysis").into()),
        Ok(None) => (),
        Err(e) => s.status = Some(trf("Cannot analyze mix: {}", &[&e])),
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn finish(p: &mut Project, s: &mut UiState, ctx: &egui::Context) {
        let limit = std::time::Instant::now() + std::time::Duration::from_secs(15);
        while s.mastering.job.is_some() {
            assert!(
                std::time::Instant::now() < limit,
                "analysis worker did not finish"
            );
            advance(p, s, ctx);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    #[test]
    fn mastering_analyzes_the_mix_and_never_writes_a_stale_result() {
        let mut project = Project::demo();
        project.cycle = true;
        project.cycle_start = 0.0;
        project.cycle_end = 4.0;
        let mut state = UiState::new();
        open(&mut project, &mut state);
        open(&mut project, &mut state);
        assert_eq!(project.master_inserts.len(), 1);
        assert_eq!(state.mixer.fx_window, Some((crate::mixer::MASTER_STRIP, 0)));

        let ctx = egui::Context::default();
        state.mastering.start(&project, 0).unwrap();
        finish(&mut project, &mut state, &ctx);
        let measured = project.master_inserts[0].params[master_assist::LEVEL];
        assert!(measured > -70.0, "{:?}", state.status);

        project.master_inserts[0].params[master_assist::LEVEL] = -90.0;
        state.mastering.start(&project, 0).unwrap();
        project.tracks[0].volume_db = -15.0;
        finish(&mut project, &mut state, &ctx);
        assert_eq!(
            project.master_inserts[0].params[master_assist::LEVEL],
            -90.0
        );
        assert_eq!(state.status.as_deref(), Some("Mix changed during analysis"));
    }
}
