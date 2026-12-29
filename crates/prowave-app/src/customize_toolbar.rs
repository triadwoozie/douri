//! Preference-backed (`toolbar.txt`) customizable toolbar synced to menu labels.
//! Styled exclusively with `theme::*` tokens and zero hardcoded RGB literals.
//!
//! Adapted from fabox-os/Pro-Wave PR #294 (`customize_toolbar.rs`, by Claude / Maxime Randazzo),
//! decoupled from PR #294's `menu_features` framework for Dōri.

use crate::i18n::tr;
use crate::theme;

/// All entries the toolbar can offer, grouped for display. Labels match Dōri's menu entries.
pub const CHOICES: &[&[&str]] = &[
    &["Undo", "Redo", "Undo History…"],
    &[
        "New",
        "Rename Track",
        "Delete Track",
        "Create Marker",
        "Capture Recording",
    ],
    &[
        "Cut",
        "Copy",
        "Paste",
        "Split at Playhead",
        "Join",
        "Delete",
    ],
    &["Go to Beginning", "Go to Position…", "Save", "Audio File…"],
    &[
        "Zoom In",
        "Zoom Out",
        "Zoom to Fit",
        "Show Global Tracks",
        "Show Colors",
    ],
];

const DEFAULT: &[&str] = &[
    "Undo",
    "Redo",
    "New",
    "Create Marker",
    "Capture Recording",
    "Zoom In",
    "Zoom Out",
    "Zoom to Fit",
];

#[derive(Debug)]
pub struct Toolbar {
    items: Vec<&'static str>,
    pub(crate) customizing: bool,
}

impl Default for Toolbar {
    fn default() -> Self {
        Self {
            items: DEFAULT.to_vec(),
            customizing: false,
        }
    }
}

#[allow(dead_code)]
impl Toolbar {
    /// Chosen entries, grouped in canonical order.
    pub(crate) fn groups(&self) -> impl Iterator<Item = Vec<&'static str>> + '_ {
        CHOICES
            .iter()
            .map(|group| {
                group
                    .iter()
                    .copied()
                    .filter(|label| self.has(label))
                    .collect::<Vec<_>>()
            })
            .filter(|group| !group.is_empty())
    }

    pub(crate) fn has(&self, label: &str) -> bool {
        self.items.contains(&label)
    }

    pub(crate) fn set(&mut self, label: &'static str, on: bool) {
        self.items.retain(|l| *l != label);
        if on {
            self.items.push(label);
        }
    }

    pub(crate) fn to_text(&self) -> String {
        self.items.iter().map(|l| format!("{l}\n")).collect()
    }

    /// Parses `toolbar.txt`; unknown labels are ignored.
    pub(crate) fn from_text(text: &str) -> Self {
        let mut bar = Self {
            items: Vec::new(),
            customizing: false,
        };
        for line in text.lines() {
            let trimmed = line.trim();
            if let Some(&known) = CHOICES.iter().flat_map(|g| g.iter()).find(|&&l| l == trimmed) {
                bar.set(known, true);
            }
        }
        if bar.items.is_empty() {
            Self::default()
        } else {
            bar
        }
    }

    /// Renders the Customize Toolbar preferences window using `theme::*` tokens only.
    pub(crate) fn show_window(&mut self, ctx: &egui::Context) -> bool {
        if !self.customizing {
            return false;
        }
        let mut open = self.customizing;
        let mut changed = false;
        egui::Window::new(tr("Customize Toolbar…"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                egui::Frame::NONE
                    .fill(theme::active_tokens().well_bg)
                    .stroke(theme::BORDER_STROKE)
                    .inner_margin(8.0)
                    .corner_radius(4.0)
                    .show(ui, |ui| {
                        for group in CHOICES {
                            ui.horizontal_wrapped(|ui| {
                                for &label in *group {
                                    let mut on = self.has(label);
                                    if ui.checkbox(&mut on, tr(label)).changed() {
                                        self.set(label, on);
                                        changed = true;
                                    }
                                }
                            });
                            ui.separator();
                        }
                        if ui.button(tr("Reset to Defaults")).clicked() {
                            self.items = DEFAULT.to_vec();
                            changed = true;
                        }
                    });
            });
        self.customizing = open;
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_through_text_and_ignores_unknown_entries() {
        let mut bar = Toolbar::default();
        bar.set("Undo", false);
        bar.set("Save", true);
        let parsed = Toolbar::from_text(&format!("{}\nNonexistent Entry\n", bar.to_text()));
        assert!(!parsed.has("Undo"));
        assert!(parsed.has("Save"));
        assert!(parsed.has("Zoom In"));
    }

    #[test]
    fn empty_text_falls_back_to_defaults() {
        let bar = Toolbar::from_text("\n   \nunknown\n");
        assert_eq!(bar.items, DEFAULT);
    }
}
