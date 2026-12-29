// Adapted from Chartroom by Fabio and the Pro-Wave contributors.
// SPDX-License-Identifier: GPL-3.0-or-later

use crate::{i18n::tr, menus, model::Project, theme, UiState};
use egui::{Align, Button, Key, Layout, Modifiers, RichText, ScrollArea, TextEdit};
use std::{collections::HashSet, sync::OnceLock};

#[derive(Default)]
pub(crate) struct Finder {
    pub open: bool,
    query: String,
    current: usize,
    focus: bool,
}

impl Finder {
    pub fn toggle(&mut self) {
        *self = Self {
            open: !self.open,
            focus: !self.open,
            ..Self::default()
        };
    }
}

type Entry = (&'static str, &'static str);

fn commands() -> &'static [Entry] {
    static COMMANDS: OnceLock<Vec<Entry>> = OnceLock::new();
    COMMANDS.get_or_init(|| {
        let mut commands = Vec::new();
        let mut seen = HashSet::new();
        for (menu, items) in menus::MENUS {
            for &item in items {
                if matches!(item, "-" | "Command Finder" | "Language" | "Open Recent") {
                    continue;
                }
                let leaf = [item];
                let labels = match menus::submenu(item) {
                    Some(children) => children,
                    None => &leaf,
                };
                for &label in labels {
                    if label != "-" && seen.insert(label) {
                        commands.push((menu, label));
                    }
                }
            }
        }
        commands
    })
}

fn score(query: &[char], text: &str) -> Option<i32> {
    if query.is_empty() {
        return Some(0);
    }
    let chars: Vec<char> = text.chars().flat_map(char::to_lowercase).collect();
    let mut at = 0;
    let mut score = 0;
    for &letter in query {
        let gap = chars.get(at..)?.iter().position(|&c| c == letter)?;
        let found = at + gap;
        if found == 0 || !chars[found - 1].is_alphanumeric() {
            score += 15;
        }
        if at != 0 && gap == 0 {
            score += 20;
        }
        score -= gap.min(8) as i32;
        at = found + 1;
    }
    Some(score * 4 - chars.len() as i32)
}

fn matches(query: &str, entries: &[Entry], enabled: impl Fn(&str) -> bool) -> Vec<Entry> {
    let query: Vec<char> = query
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(char::to_lowercase)
        .collect();
    let mut hits: Vec<_> = entries
        .iter()
        .filter(|(_, label)| enabled(label))
        .filter_map(|&entry @ (_, label)| {
            let translated = tr(label);
            let best = score(&query, label).max(if translated == label {
                None
            } else {
                score(&query, translated)
            })?;
            Some((best, entry))
        })
        .collect();
    hits.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
    hits.into_iter().map(|(_, entry)| entry).collect()
}

pub(crate) fn show(ctx: &egui::Context, p: &mut Project, s: &mut UiState) {
    if !s.command_finder.open {
        return;
    }
    let mut finder = std::mem::take(&mut s.command_finder);
    let (down, up, enter, escape) = ctx.input_mut(|i| {
        (
            i.consume_key(Modifiers::NONE, Key::ArrowDown),
            i.consume_key(Modifiers::NONE, Key::ArrowUp),
            i.consume_key(Modifiers::NONE, Key::Enter),
            i.consume_key(Modifiers::NONE, Key::Escape),
        )
    });
    let mut run = None;
    if !escape {
        let frame = egui::Frame::window(&ctx.global_style())
            .fill(theme::active_tokens().chrome_bg)
            .stroke(theme::BORDER_STROKE);
        egui::Window::new(tr("Command Finder"))
            .id(egui::Id::unique("command_finder"))
            .open(&mut finder.open)
            .frame(frame)
            .default_width(460.0)
            .min_width(320.0)
            .resizable(true)
            .collapsible(false)
            .show(ctx, |ui| {
                let field = ui.add(
                    TextEdit::singleline(&mut finder.query)
                        .hint_text(tr("Search"))
                        .desired_width(f32::INFINITY),
                );
                if std::mem::take(&mut finder.focus) {
                    field.request_focus();
                }
                let hits = matches(&finder.query, commands(), |label| {
                    menus::enabled(label, p, s)
                });
                if field.changed() {
                    finder.current = 0;
                }
                let delta = isize::from(down) - isize::from(up);
                finder.current = finder
                    .current
                    .saturating_add_signed(delta)
                    .min(hits.len().saturating_sub(1));
                if enter {
                    run = hits.get(finder.current).map(|&(_, label)| label);
                }
                ScrollArea::vertical().max_height(330.0).show(ui, |ui| {
                    if hits.is_empty() {
                        ui.label(RichText::new(tr("No results")).color(theme::TEXT_MUTED));
                    }
                    ui.with_layout(Layout::top_down_justified(Align::Min), |ui| {
                        for (i, &(menu, label)) in hits.iter().enumerate() {
                            let is_checked = menus::checked(label, p, s);
                            let checked_pad = if is_checked { "   " } else { "" };
                            let shortcut = menus::shortcut(label)
                                .map(|k| format!("    {}", ctx.format_shortcut(&k)))
                                .unwrap_or_default();
                            let text =
                                format!("{}  ·  {checked_pad}{}{shortcut}", tr(menu), tr(label));
                            let response =
                                ui.add(Button::selectable(i == finder.current, text).wrap());
                            if is_checked {
                                crate::widgets::draw_check_mark(
                                    ui.painter(),
                                    egui::pos2(response.rect.right() - 10.0, response.rect.center().y),
                                    7.5,
                                    theme::TEXT,
                                );
                            }
                            if i == finder.current && (delta != 0 || field.changed()) {
                                response.scroll_to_me(None);
                            }
                            if response.clicked() {
                                run = Some(label);
                            }
                        }
                    });
                });
            });
    }
    finder.open &= !escape && run.is_none();
    s.command_finder = finder;
    if let Some(label) = run {
        menus::apply(label, p, s);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finder_lists_the_manual_from_help_with_its_shortcut() {
        let label = crate::manual_viewer::COMMAND;
        let hits = matches("User Manual", commands(), |_| true);
        assert_eq!(hits.first(), Some(&("Help", label)));
        for profile in crate::key_commands::KeymapProfile::ALL {
            let shortcut = menus::shortcut_with_profile(label, profile).unwrap();
            assert_eq!(
                shortcut,
                egui::KeyboardShortcut::new(Modifiers::NONE, Key::F1)
            );
        }
    }

    #[test]
    fn finder_ranks_shortcut_search_and_omits_unavailable_commands() {
        let entries = [
            ("Track", "Show Musical Typing"),
            ("View", "Show Mixer"),
            ("Window", "Show Mix Window"),
        ];
        assert_eq!(
            matches("shmx", &entries, |label| label != "Show Mix Window"),
            vec![("View", "Show Mixer")]
        );
        assert!(matches("not a command", &entries, |_| true).is_empty());
    }
}
