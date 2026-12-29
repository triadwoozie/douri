//! File > New… / Open… / Open Recent / Save / Save As… / Save A Copy As… / Revert to Saved:
//! native dialogs (rfd), key commands and the "save changes?" and "revert?" prompts.
use crate::i18n::{tr, trf};
use crate::model::Project;
use crate::template::Template;
use crate::{project_io, App};
use egui::{Key, KeyboardShortcut, Modifiers};
use prowave_project::ProjectDoc;
use rfd::FileDialog;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FileCmd {
    New,
    /// Closes the project and leaves a new, empty one.
    Close,
    Open,
    OpenBundle,
    Save,
    SaveAs,
    /// Writes the project to another file, which does not become the current one.
    SaveCopy,
    /// Reloads the project from its file, after asking.
    Revert,
    /// Opens `UiState::recent_pick` (File > Open Recent).
    OpenRecent,
    /// Starts a new project from a template (Project Chooser).
    NewFrom(Template),
    /// Closes the window, which ends the program.
    Quit,
}

impl FileCmd {
    /// Save As before Save: egui ignores an extra Shift when matching Cmd+S.
    const ALL: [FileCmd; 5] = [
        FileCmd::SaveAs,
        FileCmd::Save,
        FileCmd::Open,
        FileCmd::New,
        FileCmd::Quit,
    ];

    /// Logic's key commands: Cmd+N, Cmd+O, Cmd+S, Shift+Cmd+S, Cmd+Q (Ctrl on Windows/Linux). The
    /// other commands are menu-only.
    pub fn shortcut(self) -> Option<KeyboardShortcut> {
        let (modifiers, key) = match self {
            FileCmd::New => (Modifiers::COMMAND, Key::N),
            FileCmd::Open => (Modifiers::COMMAND, Key::O),
            FileCmd::Save => (Modifiers::COMMAND, Key::S),
            FileCmd::SaveAs => (Modifiers::COMMAND | Modifiers::SHIFT, Key::S),
            FileCmd::Quit => (Modifiers::COMMAND, Key::Q),
            FileCmd::Close
            | FileCmd::OpenBundle
            | FileCmd::SaveCopy
            | FileCmd::Revert
            | FileCmd::OpenRecent
            | FileCmd::NewFrom(_) => return None,
        };
        Some(KeyboardShortcut::new(modifiers, key))
    }

    /// The File menu entry that runs this command.
    pub fn from_menu(label: &str) -> Option<Self> {
        match label {
            "New…" => Some(FileCmd::New),
            "Close Project" => Some(FileCmd::Close),
            "Open…" => Some(FileCmd::Open),
            "Project Bundle" => Some(FileCmd::OpenBundle),
            "Save" => Some(FileCmd::Save),
            "Save As…" => Some(FileCmd::SaveAs),
            "Save A Copy As…" => Some(FileCmd::SaveCopy),
            "Revert to Saved" => Some(FileCmd::Revert),
            "Quit Dōri" => Some(FileCmd::Quit),
            _ => None,
        }
    }
}

/// The file command whose key command was pressed this frame, if any (consumes the keys).
pub fn pressed(ctx: &egui::Context) -> Option<FileCmd> {
    // egui matches Command-N with Option held too; Option-Command-N is New Tracks.
    if ctx.input(|i| i.modifiers.alt) {
        return None;
    }
    FileCmd::ALL.into_iter().find(|c| {
        c.shortcut()
            .is_some_and(|s| ctx.input_mut(|i| i.consume_shortcut(&s)))
    })
}

/// What gets saved, minus state that changes on its own (playhead, selected track), so that
/// playing or clicking around does not count as an unsaved change.
pub fn content(p: &Project) -> ProjectDoc {
    let mut doc = project_io::to_doc(p).0;
    doc.position_beats = 0.0;
    doc.selected_track = 0;
    doc
}

fn save_dialog() -> FileDialog {
    FileDialog::new().add_filter(tr("Dōri Project"), &[prowave_project::EXTENSION])
}

fn open_dialog() -> FileDialog {
    FileDialog::new()
        .add_filter(tr("Dōri & Pro-Wave Projects"), prowave_project::EXTENSIONS)
        .add_filter(tr("Project Bundle"), &["logicx", "band"])
}

/// Opens the system's file manager with `path` (the project file) selected.
pub fn reveal(path: &Path) -> std::io::Result<()> {
    reveal_command(path).spawn().map(|_| ())
}

/// The command that shows `path` in the file manager: Explorer selects the file, Finder
/// reveals it and `xdg-open` opens the folder that holds it.
fn reveal_command(path: &Path) -> std::process::Command {
    #[cfg(target_os = "windows")]
    {
        let mut cmd = std::process::Command::new("explorer");
        cmd.arg(format!("/select,{}", path.display()));
        cmd
    }
    #[cfg(target_os = "macos")]
    {
        let mut cmd = std::process::Command::new("open");
        cmd.arg("-R").arg(path);
        cmd
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let mut cmd = std::process::Command::new("xdg-open");
        cmd.arg(
            path.parent()
                .filter(|parent| !parent.as_os_str().is_empty())
                .unwrap_or(path),
        );
        cmd
    }
}

/// The answer to the "save changes?" prompt.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum Answer {
    Save,
    DontSave,
    Cancel,
}

pub(crate) struct PendingOpen {
    name: String,
    rx: std::sync::mpsc::Receiver<OpenOutcome>,
}

enum OpenOutcome {
    Project {
        path: PathBuf,
        project: Project,
        warnings: Vec<String>,
    },
    Bundle {
        path: PathBuf,
        bundle: crate::bundle_edit::EditableBundle,
        project: Project,
        report: crate::logicx::Report,
    },
    BundleCopy {
        path: PathBuf,
        project: Project,
        report: crate::logicx::Report,
        reason: String,
    },
    Failed {
        path: PathBuf,
        error: String,
    },
}

fn load_project_off_thread(path: &Path, ctx: &egui::Context) -> OpenOutcome {
    let band = path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("band"));
    if crate::logicx::is_bundle(path) || band {
        match crate::bundle_edit::EditableBundle::open(path, ctx) {
            Ok((bundle, project, report)) => OpenOutcome::Bundle {
                path: path.to_path_buf(),
                bundle,
                project,
                report,
            },
            Err(reason) => {
                let imported = if band {
                    let mut p = Project::empty();
                    crate::garageband::import(&mut p, path, ctx).map(|tracks| {
                        if let Some(name) = path.file_stem() {
                            p.name = name.to_string_lossy().into_owned();
                        }
                        (
                            p,
                            crate::logicx::Report {
                                tracks,
                                ..Default::default()
                            },
                        )
                    })
                } else {
                    crate::logicx::new_project(path, ctx)
                };
                match imported {
                    Ok((project, report)) => OpenOutcome::BundleCopy {
                        path: path.to_path_buf(),
                        project,
                        report,
                        reason,
                    },
                    Err(e) => OpenOutcome::Failed {
                        path: path.to_path_buf(),
                        error: format!("{reason}; {e}"),
                    },
                }
            }
        }
    } else {
        match project_io::open_project(path, ctx) {
            Ok((project, warnings)) => OpenOutcome::Project {
                path: path.to_path_buf(),
                project,
                warnings,
            },
            Err(e) => OpenOutcome::Failed {
                path: path.to_path_buf(),
                error: e.to_string(),
            },
        }
    }
}

impl App {
    /// Runs a File menu command. New / Open / Open Recent first ask what to do with unsaved
    /// changes, and Revert asks before throwing them away.
    pub fn run_file_cmd(&mut self, cmd: FileCmd, ctx: &egui::Context) {
        let discards = matches!(
            cmd,
            FileCmd::New
                | FileCmd::Close
                | FileCmd::Open
                | FileCmd::OpenBundle
                | FileCmd::OpenRecent
                | FileCmd::NewFrom(_)
        );
        if cmd == FileCmd::Revert {
            self.request_revert();
        } else if discards && content(&self.project) != self.saved {
            self.ui.ask_save = Some(cmd);
        } else {
            self.do_file_cmd(cmd, ctx);
        }
        ctx.request_repaint();
    }

    fn do_file_cmd(&mut self, cmd: FileCmd, ctx: &egui::Context) {
        match cmd {
            FileCmd::New | FileCmd::Close => self.replace(Project::empty(), None),
            FileCmd::NewFrom(t) => {
                let mut p = t.project();
                self.ui.chooser_details.apply(&mut p);
                self.replace(p, None);
            }
            FileCmd::Open => {
                if let Some(path) = open_dialog().set_title(tr("Open Project")).pick_file() {
                    self.open_async(&path, ctx);
                }
            }
            FileCmd::OpenBundle => {
                if let Some(path) = FileDialog::new()
                    .set_title(tr("Project Bundle"))
                    .pick_folder()
                {
                    self.open_async(&path, ctx);
                }
            }
            FileCmd::Save => {
                self.save();
            }
            FileCmd::SaveAs => {
                self.save_as();
            }
            FileCmd::SaveCopy => {
                self.save_copy();
            }
            FileCmd::OpenRecent => {
                if let Some(path) = self.ui.recent_pick.take() {
                    self.open_async(&path, ctx);
                }
            }
            FileCmd::Revert => self.revert(ctx),
            FileCmd::Quit => {
                self.autosave.quit_confirmed = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }

    /// The "Do you want to save the changes…?" prompt. Drawn by the app itself (not a system
    /// message box), so it looks the same everywhere and needs no helper program on Linux.
    pub fn show_save_prompt(&mut self, ctx: &egui::Context) {
        let Some(cmd) = self.ui.ask_save else {
            return;
        };
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique(("file", "save_prompt"))).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Dōri");
            ui.add_space(6.0);
            ui.label(trf(
                "Do you want to save the changes made to the project \"{}\"?",
                &[&self.project.name],
            ));
            ui.label(tr("Your changes will be lost if you don't save them."));
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(tr("Don't Save")).clicked() {
                    answer = Some(Answer::DontSave);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button(tr("Save")).clicked() {
                        answer = Some(Answer::Save);
                    }
                    if ui.button(tr("Cancel")).clicked() {
                        answer = Some(Answer::Cancel);
                    }
                });
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(Answer::Cancel);
        }
        let Some(answer) = answer else {
            return;
        };
        self.ui.ask_save = None;
        self.answer_save_prompt(cmd, answer, ctx);
    }

    /// What the "save changes?" prompt was asked for goes ahead (after a save, or without
    /// one) or is dropped.
    pub(crate) fn answer_save_prompt(&mut self, cmd: FileCmd, answer: Answer, ctx: &egui::Context) {
        self.autosave.dont_save = cmd == FileCmd::Quit && answer == Answer::DontSave;
        let proceed = match answer {
            Answer::Save => self.save(),
            Answer::DontSave => true,
            Answer::Cancel => false,
        };
        if proceed {
            self.do_file_cmd(cmd, ctx);
        } else {
            self.ui.recent_pick = None;
        }
        ctx.request_repaint();
    }

    /// The "revert to the last saved version?" prompt, drawn like the save prompt.
    pub fn show_revert_prompt(&mut self, ctx: &egui::Context) {
        if !self.ui.ask_revert {
            return;
        }
        let mut answer = None;
        let modal = egui::Modal::new(egui::Id::unique(("file", "revert_prompt"))).show(ctx, |ui| {
            ui.set_width(380.0);
            ui.heading("Dōri");
            ui.add_space(6.0);
            ui.label(trf(
                "Do you want to revert the project \"{}\" to the last saved version?",
                &[&self.project.name],
            ));
            ui.label(tr("All changes made since it was saved will be lost."));
            ui.add_space(10.0);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr("Revert")).clicked() {
                    answer = Some(true);
                }
                if ui.button(tr("Cancel")).clicked() {
                    answer = Some(false);
                }
            });
        });
        if modal.should_close() && answer.is_none() {
            answer = Some(false);
        }
        let Some(revert) = answer else {
            return;
        };
        self.ui.ask_revert = false;
        if revert {
            self.revert(ctx);
        }
        ctx.request_repaint();
    }

    /// Revert needs a saved file and something to throw away; otherwise it says why not.
    fn request_revert(&mut self) {
        if self.path.is_none() {
            self.ui.status =
                Some(tr("nothing to revert to: the project has not been saved yet").into());
        } else if content(&self.project) == self.saved {
            self.ui.status = Some(tr("no unsaved changes to revert").into());
        } else {
            self.ui.ask_revert = true;
        }
    }

    /// Reloads the project from its file, dropping unsaved changes (no prompt).
    fn revert(&mut self, ctx: &egui::Context) {
        if let Some(path) = self.path.clone() {
            self.open_async(&path, ctx);
        }
    }

    /// Loads `path` on a background thread so opening large projects never locks up the UI.
    pub fn open_async(&mut self, path: &Path, ctx: &egui::Context) {
        let path_buf = path.to_path_buf();
        let name = path
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.display().to_string());
        let ctx_bg = ctx.clone();
        let (tx, rx) = std::sync::mpsc::channel();
        self.pending_open = Some(PendingOpen {
            name: name.clone(),
            rx,
        });
        std::thread::spawn(move || {
            let outcome = load_project_off_thread(&path_buf, &ctx_bg);
            let _ = tx.send(outcome);
            ctx_bg.request_repaint();
        });
        ctx.request_repaint();
    }

    /// Polls any in-flight background project load and renders a non-blocking loading pill.
    pub fn poll_pending_open(&mut self, ctx: &egui::Context) {
        let Some(pending) = self.pending_open.as_ref() else {
            return;
        };
        let label = pending.name.clone();
        match pending.rx.try_recv() {
            Ok(outcome) => {
                self.pending_open = None;
                match outcome {
                    OpenOutcome::Project {
                        path,
                        project,
                        warnings,
                    } => {
                        self.replace(project, Some(path.clone()));
                        self.ui.recent.add(&path);
                        if !warnings.is_empty() {
                            self.ui.status =
                                Some(trf("missing media: {}", &[&warnings.join(", ")]));
                        }
                    }
                    OpenOutcome::Bundle {
                        path,
                        bundle,
                        project,
                        report,
                    } => {
                        let root = bundle.path().to_path_buf();
                        self.replace(project, Some(root.clone()));
                        self.ui.recent.add(&root);
                        self.bundle = Some(bundle);
                        self.show_bundle_report(&path, report);
                    }
                    OpenOutcome::BundleCopy {
                        path,
                        project,
                        report,
                        reason,
                    } => {
                        self.replace(project, None);
                        self.show_bundle_report(&path, report);
                        self.ui.status = Some(trf(
                            "Opened as a copy; the bundle could not be edited: {}",
                            &[&reason],
                        ));
                    }
                    OpenOutcome::Failed { path, error } => {
                        self.ui.recent.remove(&path);
                        self.ui.status =
                            Some(trf("cannot open {}: {}", &[&path.display(), &error]));
                    }
                }
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(40));
                let tokens = crate::theme::active_tokens();
                egui::Area::new(egui::Id::unique("project-loading-overlay"))
                    .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
                    .order(egui::Order::Foreground)
                    .show(ctx, |ui| {
                        egui::Frame::NONE
                            .fill(tokens.panel_fill)
                            .stroke(egui::Stroke::new(1.0, tokens.border))
                            .corner_radius(egui::CornerRadius::same(10))
                            .inner_margin(egui::Margin::symmetric(18, 12))
                            .shadow(egui::Shadow {
                                offset: [0, 6],
                                blur: 20,
                                spread: 1,
                                color: egui::Color32::from_black_alpha(150),
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.spinner();
                                    ui.add_space(6.0);
                                    ui.label(
                                        egui::RichText::new(format!("Opening {label}…"))
                                            .color(tokens.text_primary),
                                    );
                                });
                            });
                    });
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.pending_open = None;
                self.ui.status = Some("project loader stopped".to_owned());
            }
        }
    }

    /// Opens `path`, replacing the current project (no prompt; callers ask first).
    pub fn open(&mut self, path: &Path, ctx: &egui::Context) {
        let band = path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("band"));
        if crate::logicx::is_bundle(path) || band {
            match crate::bundle_edit::EditableBundle::open(path, ctx) {
                Ok((bundle, p, report)) => {
                    let root = bundle.path().to_path_buf();
                    self.replace(p, Some(root.clone()));
                    self.ui.recent.add(&root);
                    self.bundle = Some(bundle);
                    self.show_bundle_report(path, report);
                }
                Err(e) => self.import_bundle_copy(path, ctx, band, &e),
            }
            return;
        }
        match project_io::open_project(path, ctx) {
            Ok((p, warnings)) => {
                self.replace(p, Some(path.to_path_buf()));
                self.ui.recent.add(path);
                if !warnings.is_empty() {
                    self.ui.status = Some(trf("missing media: {}", &[&warnings.join(", ")]));
                }
            }
            Err(e) => {
                self.ui.recent.remove(path);
                self.ui.status = Some(trf("cannot open {}: {}", &[&path.display(), &e]));
            }
        }
    }

    fn import_bundle_copy(&mut self, path: &Path, ctx: &egui::Context, band: bool, reason: &str) {
        let imported = if band {
            let mut p = Project::empty();
            crate::garageband::import(&mut p, path, ctx).map(|tracks| {
                if let Some(name) = path.file_stem() {
                    p.name = name.to_string_lossy().into_owned();
                }
                (
                    p,
                    crate::logicx::Report {
                        tracks,
                        ..Default::default()
                    },
                )
            })
        } else {
            crate::logicx::new_project(path, ctx)
        };
        match imported {
            Ok((p, report)) => {
                self.replace(p, None);
                self.show_bundle_report(path, report);
                self.ui.status = Some(trf(
                    "Opened as a copy; the bundle could not be edited: {}",
                    &[&reason],
                ));
            }
            Err(e) => {
                let errors = format!("{reason}; {e}");
                self.ui.status = Some(trf("cannot open {}: {}", &[&path.display(), &errors]));
            }
        }
    }

    fn show_bundle_report(&mut self, path: &Path, report: crate::logicx::Report) {
        self.ui.status = Some(trf(
            "imported {} tracks from {}",
            &[&report.tracks, &path.display()],
        ));
        self.ui.logicx_report = Some(report);
    }

    /// Save to the current file, or ask for one. Returns false if cancelled or failed.
    /// If an existing `.prowave` project is opened, saving writes `<name>.douri` while leaving
    /// the original `.prowave` file untouched as a backup.
    fn save(&mut self) -> bool {
        match self.path.clone() {
            Some(path) => {
                let is_legacy = path
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|ext| ext.eq_ignore_ascii_case(prowave_project::LEGACY_EXTENSION));
                if is_legacy {
                    let new_path = path.with_extension(prowave_project::EXTENSION);
                    self.save_to(&new_path)
                } else {
                    self.save_to(&path)
                }
            }
            None => self.save_as(),
        }
    }

    fn save_as(&mut self) -> bool {
        let name = format!("{}.{}", self.project.name, prowave_project::EXTENSION);
        match save_dialog()
            .set_title(tr("Save As"))
            .set_file_name(name)
            .save_file()
        {
            Some(path) => self.save_to(&path),
            None => false,
        }
    }

    /// Save A Copy As…: writes the project elsewhere and keeps working in the current file.
    fn save_copy(&mut self) -> bool {
        let name = format!("{} copy.{}", self.project.name, prowave_project::EXTENSION);
        match save_dialog()
            .set_title(tr("Save A Copy As"))
            .set_file_name(name)
            .save_file()
        {
            Some(path) => self.save_copy_to(&path),
            None => false,
        }
    }

    /// Writes the project to `path` without making it the current file: the title, the unsaved
    /// state and Open Recent stay as they were.
    pub fn save_copy_to(&mut self, path: &Path) -> bool {
        match project_io::save_project(&self.project, path) {
            Ok(path) => {
                self.ui.status = Some(trf("saved a copy: {}", &[&path.display()]));
                true
            }
            Err(e) => {
                self.ui.status = Some(trf("cannot save {}: {}", &[&path.display(), &e]));
                false
            }
        }
    }

    pub fn save_to(&mut self, path: &Path) -> bool {
        if let Some(bundle) = self.bundle.as_mut().filter(|b| b.path() == path) {
            return match bundle.save(&mut self.project) {
                Ok(outside) => {
                    self.saved = content(&self.project);
                    self.ui.status = (!outside.is_empty()).then(|| {
                        trf(
                            "Some edits are stored only in the Dōri sidecar: {}",
                            &[&outside.join(", ")],
                        )
                    });
                    self.drop_recovery_copy();
                    true
                }
                Err(e) => {
                    self.ui.status = Some(trf("cannot save {}: {}", &[&path.display(), &e]));
                    false
                }
            };
        }
        match project_io::save_project(&self.project, path) {
            Ok(path) => {
                if let Some(stem) = path.file_stem().and_then(|s| s.to_str()) {
                    self.project.name = stem.to_string();
                }
                self.ui.recent.add(&path);
                self.path = Some(path);
                self.bundle = None;
                self.saved = content(&self.project);
                self.ui.status = None;
                self.drop_recovery_copy();
                true
            }
            Err(e) => {
                self.ui.status = Some(trf("cannot save {}: {}", &[&path.display(), &e]));
                false
            }
        }
    }

    /// Swaps in a whole new project and resets editor state that indexes into the old one.
    pub(crate) fn replace(&mut self, mut p: Project, path: Option<PathBuf>) {
        // A new song revision makes `EngineSync` rebuild and swap the engine's song.
        p.song_rev = self.project.song_rev.wrapping_add(1);
        self.project = p;
        self.path = path;
        self.bundle = None;
        self.saved = content(&self.project);
        self.ui.reset_views();
        self.ui.flex.auto.forget();
        // Undo stays within one project.
        self.history.reset(&self.project);
        // A project is open now, so the Project Chooser has done its job.
        self.ui.chooser = None;
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
pub(crate) mod tests {
    use super::*;

    #[cfg(target_os = "windows")]
    #[test]
    fn the_file_manager_command_selects_the_project_file() {
        let cmd = reveal_command(Path::new(r"C:\Music\song.prowave"));
        assert_eq!(
            cmd.get_program(),
            std::ffi::OsStr::new("explorer"),
            "Explorer selects the file"
        );
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, [r"/select,C:\Music\song.prowave"]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_file_manager_command_reveals_the_project_file() {
        let cmd = reveal_command(Path::new("/Users/me/Music/song.prowave"));
        assert_eq!(cmd.get_program(), std::ffi::OsStr::new("open"));
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["-R", "/Users/me/Music/song.prowave"]);
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    #[test]
    fn the_file_manager_command_opens_the_project_folder() {
        let cmd = reveal_command(Path::new("/home/me/Music/song.prowave"));
        assert_eq!(cmd.get_program(), std::ffi::OsStr::new("xdg-open"));
        let args: Vec<String> = cmd
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(args, ["/home/me/Music"]);
    }

    pub(crate) fn app() -> App {
        let project = Project::demo();
        App {
            saved: content(&project),
            history: crate::undo::History::new(&project),
            project,
            ui: crate::UiState::new(),
            sync: None,
            bounce: None,
            region_bounce: None,
            path: None,
            bundle: None,
            pending_open: None,
            native_menu: None,
            bench: None,
            shots: None,
            shot: None,
            shot_exit: Default::default(),
            frames_since_record: 0,
            midi: None,
            midi_out: None,
            mtc_in: None,
            clock_in: crate::clock_in::ClockIn::default(),
            clock_follow: crate::clock_follow::ClockFollower::default(),
            chase: crate::mtc_in::Chase::default(),
            updater: crate::updater::Updater::new(),
            mcp_bridge: None,
            mcp_receiver: None,
            control_server: None,
            touchpad_guard: crate::touchpad_guard::TouchpadGuard::new(),
            plugins: crate::plugins::PluginHost::new(),
            autosave: crate::autosave::Autosave::default(),
            window_pos: None,
            window_pos_saved: std::time::Instant::now(),
            meter_watch: crate::engine_sync::MeterWatch::default(),
        }
    }

    #[test]
    fn playhead_and_selection_are_not_unsaved_changes() {
        let mut p = Project::demo();
        let before = content(&p);
        p.position_beats = 12.0;
        p.selected_track = 2;
        assert_eq!(content(&p), before);
        p.tempo += 1.0;
        assert_ne!(content(&p), before);
    }

    #[test]
    fn menu_entries_and_key_commands() {
        assert_eq!(FileCmd::from_menu("Save As…"), Some(FileCmd::SaveAs));
        assert_eq!(FileCmd::from_menu("Bounce"), None);
        assert_eq!(FileCmd::from_menu("Close Project"), Some(FileCmd::Close));
        let save_as = FileCmd::SaveAs.shortcut().unwrap();
        assert!(save_as.modifiers.shift && save_as.logical_key == Key::S);
        assert!(!FileCmd::Save.shortcut().unwrap().modifiers.shift);
        assert_eq!(
            FileCmd::from_menu("Save A Copy As…"),
            Some(FileCmd::SaveCopy)
        );
        assert_eq!(FileCmd::from_menu("Revert to Saved"), Some(FileCmd::Revert));
        assert!(FileCmd::SaveCopy.shortcut().is_none() && FileCmd::OpenRecent.shortcut().is_none());
    }

    #[test]
    fn save_then_open_tracks_path_name_and_clean_state() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = app();
        a.project.tempo = 97.0;
        assert_ne!(content(&a.project), a.saved);

        assert!(a.save_to(&dir.path().join("Night Drive")));
        let file = dir.path().join("Night Drive.douri");
        assert_eq!(a.path.as_deref(), Some(file.as_path()));
        assert_eq!(a.project.name, "Night Drive");
        assert_eq!(content(&a.project), a.saved);

        let rev = a.project.song_rev;
        a.project.tempo = 120.0;
        a.open(&file, &ctx);
        assert_eq!(a.project.tempo, 97.0);
        assert_ne!(a.project.song_rev, rev, "engine must rebuild the song");
        assert_eq!(content(&a.project), a.saved);
    }

    #[test]
    fn new_with_unsaved_changes_asks_first() {
        let ctx = egui::Context::default();

        let mut clean = app();
        let rev = clean.project.song_rev;
        clean.run_file_cmd(FileCmd::New, &ctx);
        assert!(clean.ui.ask_save.is_none(), "nothing to lose, no prompt");
        assert_ne!(clean.project.song_rev, rev, "New replaced the project");

        let mut dirty = app();
        dirty.project.tempo += 1.0;
        let tracks = dirty.project.tracks.len();
        dirty.run_file_cmd(FileCmd::New, &ctx);
        assert_eq!(dirty.ui.ask_save, Some(FileCmd::New));
        assert_eq!(
            dirty.project.tracks.len(),
            tracks,
            "not replaced until answered"
        );

        // Drawing the prompt (nobody clicks) keeps it open.
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            dirty.show_save_prompt(ui.ctx())
        });
        out.textures_delta.clear();
        assert_eq!(dirty.ui.ask_save, Some(FileCmd::New));
    }

    #[test]
    fn save_commands_never_prompt() {
        let ctx = egui::Context::default();
        let dir = tempfile::tempdir().unwrap();
        let mut a = app();
        a.project.tempo += 1.0;
        a.save_to(&dir.path().join("x"));
        a.project.tempo += 1.0;
        a.run_file_cmd(FileCmd::Save, &ctx);
        assert!(a.ui.ask_save.is_none());
        assert_eq!(content(&a.project), a.saved);
    }

    #[test]
    fn open_failure_keeps_the_project_and_reports() {
        let mut a = app();
        let tracks = a.project.tracks.len();
        a.open(
            Path::new("does-not-exist.prowave"),
            &egui::Context::default(),
        );
        assert_eq!(a.project.tracks.len(), tracks);
        assert!(a.ui.status.is_some());
    }

    #[test]
    fn saving_and_opening_feed_open_recent_and_a_broken_file_is_forgotten() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = app();
        assert!(a.save_to(&dir.path().join("One")));
        assert!(a.save_to(&dir.path().join("Two")));
        let (one, two) = (dir.path().join("One.douri"), dir.path().join("Two.douri"));
        assert_eq!(a.ui.recent.paths(), [two.clone(), one.clone()]);

        a.open(&one, &ctx);
        assert_eq!(a.ui.recent.paths()[0], one);

        let bad = dir.path().join("Bad.prowave");
        std::fs::write(&bad, b"not a zip").unwrap();
        a.ui.recent.add(&bad);
        a.open(&bad, &ctx);
        assert!(!a.ui.recent.paths().contains(&bad));
        assert!(a.ui.status.as_deref().unwrap().starts_with("cannot open"));
    }

    #[test]
    fn open_recent_asks_before_discarding_changes() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = app();
        assert!(a.save_to(&dir.path().join("Saved")));
        let file = dir.path().join("Saved.douri");

        a.project.tempo = 61.0;
        a.ui.recent_pick = Some(file.clone());
        a.run_file_cmd(FileCmd::OpenRecent, &ctx);
        assert_eq!(a.ui.ask_save, Some(FileCmd::OpenRecent));
        assert_eq!(a.project.tempo, 61.0, "not replaced until answered");

        // "Don't Save": the pending project opens and the pick is used up.
        a.ui.ask_save = None;
        a.do_file_cmd(FileCmd::OpenRecent, &ctx);
        while a.pending_open.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            a.poll_pending_open(&ctx);
        }
        assert_ne!(a.project.tempo, 61.0);
        assert!(a.ui.recent_pick.is_none());
    }

    #[test]
    fn revert_needs_a_saved_file_and_a_confirmed_change() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = app();
        a.run_file_cmd(FileCmd::Revert, &ctx);
        assert!(!a.ui.ask_revert);
        assert!(a.ui.status.as_deref().unwrap().contains("not been saved"));

        assert!(a.save_to(&dir.path().join("Song")));
        a.run_file_cmd(FileCmd::Revert, &ctx);
        assert!(!a.ui.ask_revert);
        assert!(a
            .ui
            .status
            .as_deref()
            .unwrap()
            .contains("no unsaved changes"));

        let saved_tempo = a.project.tempo;
        a.project.tempo += 10.0;
        a.run_file_cmd(FileCmd::Revert, &ctx);
        assert!(a.ui.ask_revert, "asks before throwing changes away");
        assert_eq!(a.project.tempo, saved_tempo + 10.0);

        a.revert(&ctx);
        while a.pending_open.is_some() {
            std::thread::sleep(std::time::Duration::from_millis(5));
            a.poll_pending_open(&ctx);
        }
        assert_eq!(a.project.tempo, saved_tempo);
        assert_eq!(content(&a.project), a.saved);
    }

    #[test]
    fn save_a_copy_leaves_the_current_project_alone() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = app();
        assert!(a.save_to(&dir.path().join("Original")));
        let (path, name) = (a.path.clone(), a.project.name.clone());
        let recent = a.ui.recent.paths().to_vec();

        a.project.tempo += 5.0;
        assert!(a.save_copy_to(&dir.path().join("Backup")));
        let copy = dir.path().join("Backup.douri");
        assert!(copy.is_file());
        assert_eq!((a.path.clone(), a.project.name.clone()), (path, name));
        assert_ne!(content(&a.project), a.saved, "still has unsaved changes");
        assert_eq!(a.ui.recent.paths(), recent.as_slice());

        // The copy holds the current state, tempo included.
        let (opened, _) = project_io::open_project(&copy, &egui::Context::default()).unwrap();
        assert_eq!(opened.tempo, a.project.tempo);
        assert_eq!(opened.name, "Backup");
    }

    #[test]
    fn an_edited_time_signature_is_saved_and_restored() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let mut a = app();
        assert!(a
            .project
            .step_signature(crate::model::SigPart::Numerator, 2));
        assert!(a
            .project
            .step_signature(crate::model::SigPart::Denominator, 1));
        assert_eq!(a.project.sig, (6, 8));
        assert_ne!(
            content(&a.project),
            a.saved,
            "a new signature is an unsaved change"
        );

        assert!(a.save_to(&dir.path().join("Waltz")));
        a.project.sig = (4, 4);
        a.open(&dir.path().join("Waltz.douri"), &ctx);
        assert_eq!(a.project.sig, (6, 8));
        assert_eq!(a.project.bar_len(0), 3.0);
    }

    #[test]
    fn legacy_prowave_save_migrates_to_douri_and_leaves_original_untouched() {
        let dir = tempfile::tempdir().unwrap();
        let ctx = egui::Context::default();
        let legacy = dir.path().join("LegacySong.prowave");

        // Write a valid legacy project file
        let mut doc = prowave_project::ProjectDoc::default();
        doc.name = "LegacySong".into();
        doc.tempo = 110.0;
        prowave_project::save(&legacy, &doc, &[]).unwrap();
        let legacy_bytes = std::fs::read(&legacy).unwrap();

        let mut a = app();
        a.open(&legacy, &ctx);
        assert_eq!(a.project.name, "LegacySong");
        assert_eq!(a.path.as_deref(), Some(legacy.as_path()));

        // Make an edit and save
        a.project.tempo = 125.0;
        assert!(a.save());

        // Target path is now .douri
        let douri_path = dir.path().join("LegacySong.douri");
        assert_eq!(a.path.as_deref(), Some(douri_path.as_path()));
        assert!(douri_path.exists());
        assert_eq!(a.ui.recent.paths()[0], douri_path);

        // Original .prowave file is untouched as backup
        assert_eq!(std::fs::read(&legacy).unwrap(), legacy_bytes);
    }
}
