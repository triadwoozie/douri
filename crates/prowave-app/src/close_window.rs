//! Unified secondary-window close stack: tracks open windows in open order so Close (Cmd/Ctrl+W)
//! dismisses the most recently opened secondary window before falling back to closing the project.
//!
//! Adapted from fabox-os/Pro-Wave PR #294 (`close_window.rs`, by Claude / Maxime Randazzo),
//! decoupled from PR #294's `menu_features` framework to match Dōri's window state.

use crate::file_commands::FileCmd;
use crate::UiState;

struct Closable {
    open: fn(&UiState) -> bool,
    close: fn(&mut UiState),
}

macro_rules! flag {
    ($($field:ident).+) => {
        Closable {
            open: |s| s.$($field).+,
            close: |s| s.$($field).+ = false,
        }
    };
}

macro_rules! option {
    ($($field:ident).+) => {
        Closable {
            open: |s| s.$($field).+.is_some(),
            close: |s| s.$($field).+ = None,
        }
    };
}

const WINDOWS: &[Closable] = &[
    option!(mixer.fx_window),
    option!(mixer.auto_editor.track),
    flag!(show_plugin_manager),
    flag!(key_commands.open),
    flag!(show_midi_fx),
    option!(settings_tab),
    flag!(show_colors),
    flag!(show_groups),
    flag!(show_undo_history),
    option!(show_drum_machine),
    flag!(show_quick_help),
];

/// Tracks which secondary windows are open, in the order they were opened.
#[derive(Default)]
pub(crate) struct State {
    opened: Vec<usize>,
}

/// Syncs `state.opened` against currently open windows in `s`.
#[allow(dead_code)]
pub(crate) fn track(state: &mut State, s: &UiState) {
    state
        .opened
        .retain(|&i| WINDOWS.get(i).is_some_and(|w| (w.open)(s)));
    for (i, w) in WINDOWS.iter().enumerate() {
        if (w.open)(s) && !state.opened.contains(&i) {
            state.opened.push(i);
        }
    }
}

/// Closes the most recently opened secondary window, or sets `s.file_cmd = Some(FileCmd::Close)`
/// if none are open.
#[allow(dead_code)]
pub(crate) fn close_top(state: &mut State, s: &mut UiState) {
    track(state, s);
    match state.opened.pop().and_then(|i| WINDOWS.get(i)) {
        Some(w) => (w.close)(s),
        None => s.file_cmd = Some(FileCmd::Close),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn close_shuts_the_window_opened_last_then_the_project() {
        let mut s = UiState::new();
        let mut state = State::default();
        s.show_groups = true;
        track(&mut state, &s);
        s.show_plugin_manager = true;
        track(&mut state, &s);
        close_top(&mut state, &mut s);
        assert!(!s.show_plugin_manager && s.show_groups, "newest first");
        close_top(&mut state, &mut s);
        assert!(!s.show_groups);
        assert_eq!(s.file_cmd, None, "no project close while windows were open");
        close_top(&mut state, &mut s);
        assert_eq!(s.file_cmd, Some(FileCmd::Close));
    }

    #[test]
    fn a_window_opened_and_closed_by_itself_is_forgotten() {
        let mut s = UiState::new();
        let mut state = State::default();
        s.show_groups = true;
        track(&mut state, &s);
        s.show_groups = false;
        s.show_colors = true;
        close_top(&mut state, &mut s);
        assert!(!s.show_colors && s.file_cmd.is_none());
    }
}
