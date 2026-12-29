//! File > Project Management > Rename Project…: renames the project and, when saved on disk,
//! renames its `.douri` file in place without overwriting anything. Unsaved changes stay unsaved.
//!
//! Adapted from fabox-os/Pro-Wave PR #294 (`rename_project.rs`, by Claude / Maxime Randazzo),
//! decoupled from PR #294's `menu_features` framework and styled with `theme::*` tokens only.

use crate::file_commands::content;
use crate::i18n::{tr, trf};
use crate::model::Project;
use crate::{theme, App};
use std::path::{Path, PathBuf};

#[derive(Default)]
pub(crate) struct State {
    window: Option<Naming>,
    pending: Option<String>,
}

struct Naming {
    name: String,
    error: Option<String>,
}

impl State {
    pub(crate) fn open(&mut self, p: &Project) {
        self.window = Some(Naming {
            name: p.name.clone(),
            error: None,
        });
    }

    pub(crate) fn take_pending(&mut self) -> Option<String> {
        self.pending.take()
    }

    #[cfg(test)]
    pub(crate) fn is_open(&self) -> bool {
        self.window.is_some()
    }

    pub(crate) fn show(&mut self, ctx: &egui::Context) {
        let Some(naming) = self.window.as_mut() else {
            return;
        };
        let mut open = true;
        let mut submit = false;
        let mut cancel = false;
        egui::Window::new(tr("Rename Project…"))
            .open(&mut open)
            .resizable(false)
            .collapsible(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme::active_tokens().well_bg)
                    .stroke(theme::BORDER_STROKE)
                    .inner_margin(8.0)
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        let resp = ui.add(
                            egui::TextEdit::singleline(&mut naming.name)
                                .desired_width(240.0),
                        );
                        if resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                            submit = true;
                        }
                        if let Some(err) = &naming.error {
                            ui.add_space(4.0);
                            ui.label(egui::RichText::new(err).small().color(theme::ACCENT_CRIMSON));
                        }
                        ui.add_space(6.0);
                        ui.horizontal(|ui| {
                            if ui.button(tr("Cancel")).clicked() {
                                cancel = true;
                            }
                            let valid = !naming.name.trim().is_empty();
                            if ui
                                .add_enabled(valid, egui::Button::new(tr("Rename")))
                                .clicked()
                            {
                                submit = true;
                            }
                        });
                    });
            });
        if cancel || !open {
            self.window = None;
        } else if submit {
            let trimmed = naming.name.trim().to_string();
            if !trimmed.is_empty() {
                self.pending = Some(trimmed);
                self.window = None;
            }
        }
    }
}

/// Computes the renamed path for `file` using `name` and the project's existing extension
/// (preserving dots inside `name`). Errors if another file already exists at that destination.
fn renamed_path(file: &Path, name: &str) -> Result<PathBuf, String> {
    let ext = file
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or(prowave_project::EXTENSION);
    let to = file.with_file_name(format!("{name}.{ext}"));
    let same_file = || match (std::fs::canonicalize(file), std::fs::canonicalize(&to)) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if to != file && to.symlink_metadata().is_ok() && !same_file() {
        return Err(trf("There is already a file named {}.", &[&name]));
    }
    Ok(to)
}

impl App {
    pub(crate) fn apply_pending_rename(&mut self) {
        let Some(name) = self.ui.rename_project.take_pending() else {
            return;
        };
        let was_saved = content(&self.project) == self.saved;
        if let Some(old) = self.path.clone() {
            let done = renamed_path(&old, &name).and_then(|new| {
                std::fs::rename(&old, &new)
                    .map(|()| new)
                    .map_err(|e| e.to_string())
            });
            match done {
                Ok(new) => {
                    self.ui.recent.remove(&old);
                    self.ui.recent.add(&new);
                    self.path = Some(new);
                }
                Err(e) => {
                    self.ui.rename_project.window = Some(Naming {
                        name,
                        error: Some(e),
                    });
                    return;
                }
            }
        }
        self.project.name.clone_from(&name);
        if self.path.is_some() {
            self.saved.name.clone_from(&name);
            if was_saved {
                self.saved = content(&self.project);
            }
        }
        self.ui.status = Some(trf("renamed to {}", &[&name]));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renamed_path_preserves_dots_and_refuses_overwrite() {
        let dir = tempfile::tempdir().unwrap();
        let a = dir.path().join("first.douri");
        let b = dir.path().join("v1.2.douri");
        std::fs::write(&a, b"a").unwrap();
        let dest = renamed_path(&a, "v1.2").unwrap();
        assert_eq!(dest, b);
        std::fs::write(&b, b"b").unwrap();
        assert!(renamed_path(&a, "v1.2").is_err());
    }

    #[test]
    fn state_opens_and_queues_trimmed_name() {
        let p = Project::demo();
        let mut st = State::default();
        assert!(!st.is_open());
        st.open(&p);
        assert!(st.is_open());
        st.window.as_mut().unwrap().name = "  My Song  ".into();
        st.pending = Some(st.window.as_ref().unwrap().name.trim().to_string());
        assert_eq!(st.take_pending().as_deref(), Some("My Song"));
    }
}
