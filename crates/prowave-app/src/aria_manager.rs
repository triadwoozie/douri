//! The floating Aria voicebank and sequence manager.
//!
//! Voicebank discovery, resampler management, and sequence import follow `stakira/OpenUtau`
//! (MIT) and `cadencii/cadencii` (kbinani, GPL-3.0).

use super::{import_sequence, library, set_bank, setup_target, AriaState};
use crate::aria_import::{self, Sequence};
use crate::aria_voice::{AriaRenderJob, Resampler, Voicebank, RATE};
use crate::i18n::{tr, trf};
use crate::model::Project;
use crate::piano_roll::Audition;
use crate::{theme, UiState};
use egui::{vec2, Context, Frame, RichText, Ui};
use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Manager {
    config: Option<PathBuf>,
    window: Option<(egui::LayerId, egui::Rect)>,
    detected: Vec<PathBuf>,
    resampler_candidate: Option<PathBuf>,
    error: Option<String>,
    queue: VecDeque<Job>,
    worker: Option<Receiver<Result<Done, String>>>,
}

enum Job {
    Install(PathBuf),
    Sequence(PathBuf),
    Preview(Arc<Voicebank>),
    PreviewNote(Arc<Voicebank>, crate::aria_voice::AriaNote),
}

enum Done {
    Install(Vec<PathBuf>),
    Sequence(PathBuf, Sequence),
    Preview(Vec<f32>),
}

impl Job {
    fn run(self, config: Option<&Path>) -> Result<Done, String> {
        match self {
            Self::Install(source) => {
                let config = config.ok_or("no configuration directory for voicebanks")?;
                library::install(config, &source)
                    .map(Done::Install)
                    .map_err(|e| format!("{}: {e}", source.display()))
            }
            Self::Sequence(path) => aria_import::load(&path)
                .map_err(|e| format!("{}: {e}", path.display()))
                .map(|seq| Done::Sequence(path, seq)),
            Self::Preview(bank) => {
                let note = bank.preview_note()?;
                AriaRenderJob::new(bank, Resampler::default(), vec![note])
                    .render()
                    .map(Done::Preview)
            }
            Self::PreviewNote(bank, note) => {
                AriaRenderJob::new(bank, Resampler::default(), vec![note])
                    .render()
                    .map(Done::Preview)
            }
        }
    }
}

fn report(s: &mut UiState, error: impl std::fmt::Display) {
    let message = trf("Aria: {}", &[&error]);
    s.aria.manager.error = Some(message.clone());
    s.status = Some(message);
}

pub fn initialize(s: &mut UiState, config: Option<PathBuf>) {
    let Some(config) = config else {
        return;
    };
    s.aria.manager.config = Some(config.clone());
    s.aria.manager.detected = library::discover_resamplers(&config);
    match library::installed(&config) {
        Ok(paths) => s.aria.loaded = paths,
        Err(e) => report(s, e),
    }
    match library::load_preferences(&config) {
        Ok(prefs) => {
            s.aria.default_bank = prefs
                .bank
                .filter(|path| s.aria.loaded.contains(path))
                .or_else(|| s.aria.loaded.first().cloned());
            s.aria.resampler = prefs.resampler;
            if let Some(path) = &s.aria.resampler.executable {
                if let Err(e) = library::resampler_path(path) {
                    let error = format!("{}: {e}", path.display());
                    s.aria.resampler.executable = None;
                    report(s, error);
                }
            }
        }
        Err(e) => report(s, e),
    }
}

fn save(s: &mut UiState) {
    if let Some(config) = &s.aria.manager.config {
        let prefs = library::Preferences {
            bank: s.aria.default_bank.clone(),
            resampler: s.aria.resampler.clone(),
        };
        if let Err(e) = library::save_preferences(config, &prefs) {
            report(s, e);
        }
    }
}

fn choose_bank(path: PathBuf, p: &mut Project, s: &mut UiState) {
    if let Some(target) = setup_target(p, s) {
        set_bank(p, target, Some(path.clone()));
    }
    if s.aria.loaded.contains(&path) {
        s.aria.default_bank = Some(path);
        save(s);
    }
}

pub(super) fn queue_note_preview(
    s: &mut UiState,
    bank: Arc<Voicebank>,
    note: crate::aria_voice::AriaNote,
) {
    if s.aria.manager.queue.len() < 4 {
        s.aria.manager.queue.push_back(Job::PreviewNote(bank, note));
    }
}

fn queue(s: &mut UiState, job: Job) {
    if s.aria.manager.queue.len() >= 16 {
        report(s, "too many pending Aria imports");
        return;
    }
    s.aria.manager.error = None;
    s.aria.manager.queue.push_back(job);
}

pub(super) fn poll(ctx: &Context, p: &mut Project, s: &mut UiState) {
    if let Some(worker) = s.aria.manager.worker.take() {
        match worker.try_recv() {
            Ok(Ok(Done::Install(paths))) => {
                let first = paths.first().cloned();
                for path in paths {
                    s.aria.banks.remove(&path);
                    s.aria.portraits.remove(&path);
                    s.aria.loaded.insert(path);
                }
                if let Some(first) = first {
                    choose_bank(first, p, s);
                }
            }
            Ok(Ok(Done::Sequence(path, seq))) => import_sequence(seq, &path, p, s),
            Ok(Ok(Done::Preview(samples))) => {
                let mut player = prowave_engine::AuditionPlayer::new(samples, RATE as f32);
                player.gain = 0.7;
                s.audition.push(Audition::StartSample(Box::new(player)));
            }
            Ok(Err(e)) => report(s, e),
            Err(TryRecvError::Disconnected) => report(s, "voicebank manager worker stopped"),
            Err(TryRecvError::Empty) => {
                s.aria.manager.worker = Some(worker);
                return;
            }
        }
    }
    if let Some(job) = s.aria.manager.queue.pop_front() {
        let (tx, rx) = mpsc::channel();
        let repaint = ctx.clone();
        let config = s.aria.manager.config.clone();
        match std::thread::Builder::new()
            .name("douri-aria-manager".into())
            .spawn(move || {
                let _ = tx.send(job.run(config.as_deref()));
                repaint.request_repaint();
            }) {
            Ok(_) => s.aria.manager.worker = Some(rx),
            Err(e) => report(s, e),
        }
    }
}

pub fn accept_drop(ctx: &Context, pos: Option<egui::Pos2>, path: &Path, s: &mut UiState) -> bool {
    let Some((layer, rect)) = s.aria.manager.window.filter(|_| s.aria.open) else {
        return false;
    };
    if pos.is_some_and(|pos| !rect.contains(pos) || ctx.layer_id_at(pos) != Some(layer)) {
        return false;
    }
    if path.is_dir() || library::is_archive(path) {
        queue(s, Job::Install(path.to_owned()));
    } else if aria_import::is_sequence(path) {
        queue(s, Job::Sequence(path.to_owned()));
    } else if pos.is_some() || library::resampler_path(path).is_ok() {
        pick_resampler(s, path);
    } else {
        return false;
    }
    true
}

pub(crate) fn queue_sequence(s: &mut UiState, path: PathBuf) {
    queue(s, Job::Sequence(path));
}

fn pick_resampler(s: &mut UiState, path: &Path) {
    match library::resampler_path(path) {
        Ok(path) => {
            s.aria.manager.error = None;
            s.aria.manager.resampler_candidate = Some(path);
        }
        Err(e) => report(s, trf("Cannot read {}: {}", &[&path.display(), &e])),
    }
}

fn card() -> Frame {
    Frame::new()
        .fill(theme::active_tokens().well_bg)
        .stroke(theme::BORDER_STROKE)
        .corner_radius(8)
        .inner_margin(12)
}

enum Action {
    Job(Job),
    Select(PathBuf),
    Candidate(PathBuf),
    Resampler(Option<PathBuf>),
}

fn shelf(ui: &mut Ui, state: &AriaState, active: Option<&Path>, action: &mut Option<Action>) {
    ui.strong(tr("Installed Voicebanks"));
    if state.loaded.is_empty() {
        ui.colored_label(theme::TEXT_MUTED, tr("No voicebanks installed."));
    }
    let project_bank = active.filter(|path| !state.loaded.contains(*path));
    egui::ScrollArea::vertical()
        .id_salt("aria_voicebank_shelf")
        .max_height(215.0)
        .show(ui, |ui| {
            for path in state
                .loaded
                .iter()
                .map(PathBuf::as_path)
                .chain(project_bank)
            {
                ui.push_id(path, |ui| {
                    Frame::new()
                        .fill(if active == Some(path) {
                            theme::active_tokens().card_hover
                        } else {
                            theme::active_tokens().chrome_bg
                        })
                        .stroke(theme::BORDER_STROKE)
                        .corner_radius(6)
                        .inner_margin(8)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            match state.banks.get(path) {
                                Some(Ok(bank)) => {
                                    bank_row(ui, state, path, bank, active == Some(path), action)
                                }
                                Some(Err(e)) => {
                                    ui.colored_label(
                                        theme::ACCENT_AMBER,
                                        trf("Cannot read {}: {}", &[&path.display(), e]),
                                    );
                                }
                                None => {
                                    ui.horizontal(|ui| {
                                        ui.spinner();
                                        ui.label(
                                            path.file_name()
                                                .unwrap_or(path.as_os_str())
                                                .to_string_lossy(),
                                        );
                                    });
                                }
                            }
                        });
                });
            }
        });
}

fn bank_row(
    ui: &mut Ui,
    state: &AriaState,
    path: &Path,
    bank: &Arc<Voicebank>,
    selected: bool,
    action: &mut Option<Action>,
) {
    ui.horizontal(|ui| {
        let (portrait, _) = ui.allocate_exact_size(vec2(56.0, 56.0), egui::Sense::hover());
        ui.painter().rect_filled(portrait, 6, theme::active_tokens().canvas_bg);
        if let Some(texture) = state.portraits.get(path) {
            let size = texture.size_vec2();
            let rect =
                egui::Rect::from_center_size(portrait.center(), size * (54.0 / size.x.max(size.y)));
            ui.painter().image(
                texture.id(),
                rect,
                egui::Rect::from_min_max(egui::Pos2::ZERO, egui::pos2(1.0, 1.0)),
                theme::TEXT,
            );
        } else {
            crate::icons::paint_regular(
                ui.painter(),
                portrait,
                crate::icons::WAVEFORM,
                22.0,
                theme::TEXT_MUTED,
            );
        }
        ui.vertical(|ui| {
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add(egui::Button::selectable(
                        selected,
                        RichText::new(&bank.name).strong(),
                    ))
                    .on_hover_text(path.display().to_string())
                    .clicked()
                {
                    *action = Some(Action::Select(path.to_owned()));
                }
                if ui.button(tr("Test Voice")).clicked() {
                    *action = Some(Action::Job(Job::Preview(Arc::clone(bank))));
                }
                if let Some(ds) = &bank.diffsinger {
                    ui.colored_label(theme::ACCENT_CYAN, tr("DiffSinger ONNX"));
                    if !ds.speakers.is_empty() {
                        ui.colored_label(theme::TEXT_MUTED, ds.speakers.join(", "));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if !bank.author.is_empty() {
                    ui.colored_label(theme::TEXT_MUTED, trf("Author: {}", &[&bank.author]));
                }
                if !bank.version.is_empty() {
                    ui.colored_label(theme::TEXT_MUTED, trf("Version: {}", &[&bank.version]));
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.label(trf("Phoneme aliases: {}", &[&bank.aliases().len()]));
                ui.separator();
                let colors = bank.colors().into_iter().collect::<Vec<_>>().join(", ");
                let count = ui.label(trf("Subbanks: {}", &[&bank.subbank_count()]));
                if !colors.is_empty() {
                    count.on_hover_text(colors);
                }
            });
        });
    });
}

fn dropzone(ui: &mut Ui, action: &mut Option<Action>) {
    let hovering =
        ui.input(|input| !input.raw.hovered_files.is_empty()) && ui.ui_contains_pointer();
    card()
        .fill(theme::active_tokens().canvas_bg)
        .stroke(if hovering {
            egui::Stroke::new(1.0, theme::accent())
        } else {
            theme::BORDER_STROKE
        })
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            ui.colored_label(
                theme::TEXT_MUTED,
                tr("Drop voicebank folders, ZIP/UAR archives, resamplers or sequences here."),
            );
            ui.horizontal_wrapped(|ui| {
                if ui.button(tr("Choose Voicebank…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new().pick_folder() {
                        *action = Some(Action::Job(Job::Install(path)));
                    }
                }
                if ui.button(tr("Choose Voicebank Archive…")).clicked() {
                    if let Some(path) = rfd::FileDialog::new()
                        .add_filter("ZIP / UAR", &["zip", "uar"])
                        .pick_file()
                    {
                        *action = Some(Action::Job(Job::Install(path)));
                    }
                }
            });
        });
}

fn resamplers(ui: &mut Ui, state: &mut AriaState, action: &mut Option<Action>) -> bool {
    ui.horizontal_wrapped(|ui| {
        ui.strong(tr("Resampler"));
        if ui.button(tr("Choose Resampler…")).clicked() {
            if let Some(path) = rfd::FileDialog::new().pick_file() {
                *action = Some(Action::Candidate(path));
            }
        }
        if !state.manager.detected.is_empty() {
            egui::ComboBox::from_id_salt("aria_detected_resamplers")
                .selected_text(tr("Detected Resamplers"))
                .show_ui(ui, |ui| {
                    for path in &state.manager.detected {
                        let name = path
                            .file_name()
                            .unwrap_or(path.as_os_str())
                            .to_string_lossy();
                        if ui
                            .selectable_label(
                                state.resampler.executable.as_ref() == Some(path),
                                name,
                            )
                            .on_hover_text(path.display().to_string())
                            .clicked()
                        {
                            *action = Some(Action::Candidate(path.clone()));
                        }
                    }
                });
        }
        if state.resampler.executable.is_some() && ui.button(tr("Clear")).clicked() {
            *action = Some(Action::Resampler(None));
        }
    });
    if let Some(path) = &state.resampler.executable {
        let label = path.to_string_lossy();
        ui.add(egui::Label::new(label.as_ref()).truncate())
            .on_hover_text(label.as_ref());
    } else {
        ui.colored_label(theme::TEXT_MUTED, tr("Native PSOLA"));
    }
    if let Some(path) = &state.manager.resampler_candidate {
        ui.horizontal(|ui| {
            if ui.button(tr("Use Resampler")).clicked() {
                *action = Some(Action::Resampler(Some(path.clone())));
            }
            let label = path.to_string_lossy();
            ui.add(egui::Label::new(label.as_ref()).truncate())
                .on_hover_text(label.as_ref());
        });
    }
    ui.add(
        egui::TextEdit::singleline(&mut state.resampler.flags)
            .char_limit(128)
            .desired_width(ui.available_width())
            .hint_text(tr("Resampler flags")),
    )
    .changed()
}

pub fn show(ctx: &Context, p: &mut Project, s: &mut UiState) {
    if !s.aria.open {
        s.aria.manager.window = None;
        return;
    }
    let target = setup_target(p, s).map(|(ti, ri)| &p.tracks[ti].regions[ri]);
    let active = match target {
        Some(r) => r.aria.as_ref().and_then(|part| part.voicebank.clone()),
        None => s.aria.default_bank.clone(),
    };
    let mut action = None;
    let mut flags_changed = false;
    let mut open = true;
    let window = egui::Window::new(tr("Voicebank & Sequence Manager"))
        .id(egui::Id::unique("aria_voicebank"))
        .open(&mut open)
        .default_width(610.0)
        .default_height(510.0)
        .max_height(ctx.content_rect().height() * 0.88)
        .vscroll(true)
        .frame(Frame::window(&ctx.global_style()).fill(theme::active_tokens().chrome_bg).stroke(theme::BORDER_STROKE))
        .show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 8.0;
            dropzone(ui, &mut action);
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                shelf(ui, &s.aria, active.as_deref(), &mut action);
            });
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                flags_changed = resamplers(ui, &mut s.aria, &mut action);
            });
            card().show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                ui.horizontal_wrapped(|ui| {
                    ui.strong(tr("Sequence"));
                    if ui.button(tr("Import Sequence…")).clicked() {
                        if let Some(path) = rfd::FileDialog::new().add_filter("UST / USTX", &["ust", "ustx"]).pick_file() {
                            action = Some(Action::Job(Job::Sequence(path)));
                        }
                    }
                    if let Some((ti, ri)) = setup_target(p, s) {
                        if ui.button(tr("Export UST…")).clicked() {
                            if let Ok(text) = crate::aria_import::export_ust(p, ti, ri) {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("UST Sequence", &["ust"])
                                    .set_file_name(format!("{}.ust", p.tracks[ti].regions[ri].name))
                                    .save_file()
                                {
                                    let _ = std::fs::write(path, text);
                                }
                            }
                        }
                        if ui.button(tr("Export USTX…")).clicked() {
                            if let Ok(text) = crate::aria_import::export_ustx(p, ti, ri) {
                                if let Some(path) = rfd::FileDialog::new()
                                    .add_filter("OpenUST Sequence", &["ustx"])
                                    .set_file_name(format!("{}.ustx", p.tracks[ti].regions[ri].name))
                                    .save_file()
                                {
                                    let _ = std::fs::write(path, text);
                                }
                            }
                        }
                    }
                });
                if let Some(region) = target {
                    ui.label(&region.name);
                } else {
                    ui.colored_label(theme::TEXT_MUTED, tr("No Aria region selected. A track and region will be created if needed."));
                }
            });
            if s.aria.manager.worker.is_some() || !s.aria.manager.queue.is_empty() {
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.colored_label(theme::TEXT_MUTED, tr("Working…"));
                });
            }
            if let Some(error) = &s.aria.manager.error {
                ui.colored_label(theme::ACCENT_AMBER, error);
            }
        });
    s.aria.open = open;
    s.aria.manager.window = window
        .filter(|_| open)
        .map(|w| (w.response.layer_id, w.response.rect));
    if flags_changed {
        save(s);
    }
    match action {
        Some(Action::Job(job)) => {
            queue(s, job);
            ctx.request_repaint();
        }
        Some(Action::Select(path)) => choose_bank(path, p, s),
        Some(Action::Candidate(path)) => pick_resampler(s, &path),
        Some(Action::Resampler(path)) => {
            if let Some(path) = &path {
                if let Err(e) = library::resampler_path(path) {
                    report(s, e);
                    return;
                }
            }
            s.aria.manager.resampler_candidate = None;
            s.aria.resampler.executable = path;
            s.aria.errors.clear();
            save(s);
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_voice_queues_the_installed_banks_render_for_audition() {
        let config = tempfile::tempdir().unwrap();
        let source = tempfile::tempdir().unwrap();
        crate::aria_voice::tests::fixture(source.path());
        let installed = library::install(config.path(), source.path()).unwrap();
        drop(source);
        let mut p = Project::empty();
        let mut s = UiState::new();
        initialize(&mut s, Some(config.path().to_owned()));
        assert!(s.aria.loaded.contains(&installed[0]));
        let bank = Arc::new(Voicebank::load(&installed[0]).unwrap());
        queue(&mut s, Job::Preview(bank));
        let ctx = Context::default();
        let start = std::time::Instant::now();
        while s.audition.is_empty() {
            poll(&ctx, &mut p, &mut s);
            assert!(s.aria.manager.error.is_none(), "{:?}", s.aria.manager.error);
            assert!(start.elapsed() < std::time::Duration::from_secs(10));
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let [Audition::StartSample(player)] = s.audition.as_slice() else {
            panic!("unexpected audition commands");
        };
        assert!(player.samples.iter().any(|sample| sample.abs() > 0.01));
        assert_eq!(player.sample_rate, RATE as f32);
        assert!(!p
            .tracks
            .iter()
            .any(|track| track.kind == crate::model::TrackKind::Aria));
    }
}
