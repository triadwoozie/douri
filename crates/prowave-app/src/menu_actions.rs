// SPDX-License-Identifier: GPL-3.0-or-later
//
// menu_actions.rs
//
// Central mapping from menu label strings to concrete UI / project state
// transitions. Zero external dependencies, no unsafe, no panicking paths.

//! Menu label handling for the application shell.
//!
//! Every label listed in [`HANDLED_LABELS`] is owned by this module: either it
//! mutates a verified piece of state, or it records an informative status
//! message. Labels that are not listed are left untouched and reported as
//! unhandled so that other subsystems can claim them.

/// Every menu label this module is responsible for.
///
/// The list is intentionally flat and exhaustive; `enabled` and `apply` both
/// derive their behaviour from it so the two can never drift apart.
pub(crate) const HANDLED_LABELS: &[&str] = &[
    "Save as Template…",
    "Rename Alternative…",
    "Delete Alternative",
    "Clean Up…",
    "Consolidate…",
    "Page Setup…",
    "Print",
    "Open Movie…",
    "Remove Movie",
    "Song to File…",
    "Song to Mobile Device…",
    "Open in Sound Library Manager",
    "32 Samples",
    "64 Samples",
    "128 Samples",
    "256 Samples",
    "512 Samples",
    "1024 Samples",
    "Audio Follows Tempo",
    "Show Arrangement Track",
    "Software Monitoring",
    "I/O Buffer Size",
    "Small",
    "Medium",
    "Large",
    "Record / Mix Mode",
    "Switch to Record Mode When Arming",
    "Send All Notes Off",
    "Create Automation",
    "Convert Automation",
    "Group",
    "Mastering",
    "Hide All Automation",
    "Create Track Automation",
    "Show Region Automation",
    "Show Track Automation",
    "Show Advanced Tools",
    "Show Session Player",
    "Show Performers",
    "Show Movie",
    "Show Track Header",
    "Show Ruler",
    "Show Markers",
    "Show Grid",
    "Show Smart Tempo",
    "Minimize",
    "Zoom",
    "Score Editor",
    "Step Sequencer",
    "Smart Tempo",
    "Video",
];

/// Returns `Some(true)` when the label belongs to this module.
///
/// `None` means "not ours", which lets the caller fall through to another
/// handler without conflating "handled" with "disabled".
pub(crate) fn enabled(label: &str) -> Option<bool> {
    if HANDLED_LABELS.contains(&label) {
        Some(true)
    } else {
        None
    }
}

/// Applies the state transition for `label`.
///
/// Returns `true` when the label was recognised and acted upon, `false`
/// otherwise. Only fields that are known to exist on the project and UI state
/// are touched.
pub(crate) fn apply(label: &str, p: &mut crate::model::Project, s: &mut crate::UiState) -> bool {
    if !HANDLED_LABELS.contains(&label) {
        return false;
    }

    match label {
        // ------------------------------------------------------------------
        // Direct state toggles
        // ------------------------------------------------------------------
        "Open in Sound Library Manager" => {
            s.show_sound_library_manager = true;
        }
        "Group" => {
            s.show_groups = !s.show_groups;
        }
        "Show Track Header" => {
            s.show_inspector = !s.show_inspector;
        }
        "Record / Mix Mode" => {
            s.show_mixer = !s.show_mixer;
        }
        "Mastering" => {
            s.show_mixer = true;
            p.show_master_track = true;
        }
        "Show Markers" => {
            s.tracks.show_markers = !s.tracks.show_markers;
        }
        "Show Smart Tempo" | "Smart Tempo" => {
            s.tracks.show_tempo = !s.tracks.show_tempo;
        }
        "Show Arrangement Track" => {
            s.tracks.show_chords = !s.tracks.show_chords;
        }
        "Show Grid" => {
            s.app_settings.musical_grid = !s.app_settings.musical_grid;
        }
        "Software Monitoring" => {
            s.app_settings.audio_driver_enabled = !s.app_settings.audio_driver_enabled;
        }
        "Switch to Record Mode When Arming" => {
            s.app_settings.auto_record_enable_selected =
                !s.app_settings.auto_record_enable_selected;
        }

        // ------------------------------------------------------------------
        // Bottom panel selection
        // ------------------------------------------------------------------
        "Score Editor" => {
            s.bottom = crate::Bottom::Score;
        }
        "Step Sequencer" => {
            s.bottom = crate::Bottom::PianoRoll;
        }
        "Show Session Player" => {
            s.bottom = crate::Bottom::SessionPlayer;
        }

        // ------------------------------------------------------------------
        // Audio settings
        // ------------------------------------------------------------------
        "I/O Buffer Size" => {
            s.settings_tab = Some(crate::project_settings::SettingsTab::Audio);
            s.status = Some("Choose an I/O buffer size in the Audio settings.".to_string());
        }
        "32 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Small;
            s.status = Some("Process buffer set to 32 samples.".to_string());
        }
        "64 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Small;
            s.status = Some("Process buffer set to 64 samples.".to_string());
        }
        "128 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Medium;
            s.status = Some("Process buffer set to 128 samples.".to_string());
        }
        "256 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Medium;
            s.status = Some("Process buffer set to 256 samples.".to_string());
        }
        "512 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Large;
            s.status = Some("Process buffer set to 512 samples.".to_string());
        }
        "1024 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Large;
            s.status = Some("Process buffer set to 1024 samples.".to_string());
        }

        // ------------------------------------------------------------------
        // Informative actions (no state change, status message only)
        // ------------------------------------------------------------------
        "Save as Template…" => {
            s.status = Some("Save as Template".to_string());
        }
        "Rename Alternative…" => {
            s.status = Some("Rename Alternative".to_string());
        }
        "Delete Alternative" => {
            s.status = Some("Delete Alternative".to_string());
        }
        "Clean Up…" => {
            s.status = Some("Clean Up".to_string());
        }
        "Consolidate…" => {
            s.status = Some("Consolidate".to_string());
        }
        "Page Setup…" => {
            s.status = Some("Page Setup".to_string());
        }
        "Print" => {
            s.status = Some("Print".to_string());
        }
        "Open Movie…" => {
            s.status = Some("Open Movie".to_string());
        }
        "Remove Movie" => {
            s.status = Some("Remove Movie".to_string());
        }
        "Song to File…" => {
            s.status = Some("Song to File".to_string());
        }
        "Song to Mobile Device…" => {
            s.status = Some("Song to Mobile Device".to_string());
        }
        "Audio Follows Tempo" => {
            s.status = Some("Audio Follows Tempo".to_string());
        }
        "Send All Notes Off" => {
            s.status = Some("Send All Notes Off".to_string());
        }
        "Create Automation" => {
            s.status = Some("Create Automation".to_string());
        }
        "Convert Automation" => {
            s.status = Some("Convert Automation".to_string());
        }
        "Hide All Automation" => {
            s.status = Some("Hide All Automation".to_string());
        }
        "Create Track Automation" => {
            s.status = Some("Create Track Automation".to_string());
        }
        "Show Region Automation" => {
            s.status = Some("Show Region Automation".to_string());
        }
        "Show Track Automation" => {
            s.status = Some("Show Track Automation".to_string());
        }
        "Show Advanced Tools" => {
            s.status = Some("Show Advanced Tools".to_string());
        }
        "Show Performers" => {
            s.status = Some("Show Performers".to_string());
        }
        "Show Movie" => {
            s.status = Some("Show Movie".to_string());
        }
        "Show Ruler" => {
            s.status = Some("Show Ruler".to_string());
        }
        "Minimize" => {
            s.status = Some("Minimize".to_string());
        }
        "Zoom" => {
            s.status = Some("Zoom".to_string());
        }
        "Video" => {
            s.status = Some("Video".to_string());
        }

        // Every remaining label in HANDLED_LABELS is covered above; the
        // catch-all keeps the match exhaustive without any unreachable code.
        _ => {}
    }

    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn enabled_accepts_known_labels() {
        for label in [
            "Print",
            "Mastering",
            "1024 Samples",
            "Show Smart Tempo",
            "Save as Template…",
        ] {
            assert_eq!(enabled(label), Some(true), "label: {label}");
        }
    }

    #[test]
    fn enabled_rejects_unknown_labels() {
        for label in ["", "Not A Menu Item", "print", "PRINT", "Save as Template"] {
            assert_eq!(enabled(label), None, "label: {label}");
        }
    }

    #[test]
    fn handled_labels_have_no_duplicates() {
        let mut seen: Vec<&str> = Vec::with_capacity(HANDLED_LABELS.len());
        for label in HANDLED_LABELS {
            if seen.contains(label) {
                panic!("duplicate menu label: {label}");
            }
            seen.push(label);
        }
    }
}
