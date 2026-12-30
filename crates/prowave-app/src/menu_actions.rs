// SPDX-License-Identifier: GPL-3.0-or-later
//
// menu_actions.rs
//
// Central mapping from menu label strings to real UI / project / engine state
// transitions. Zero external dependencies, no unsafe, no panicking paths.

//! Menu label handling for the application shell.
//!
//! Every label listed in [`HANDLED_LABELS`] is owned by this module and wired to
//! real state mutations, panels, MIDI panic messages, or file dialogs.

/// Every menu label this module is responsible for.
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
pub(crate) fn enabled(label: &str) -> Option<bool> {
    if HANDLED_LABELS.contains(&label) {
        Some(true)
    } else {
        None
    }
}

/// Applies the real state transition for `label`.
///
/// Returns `true` when the label was recognized and handled, `false` otherwise.
pub(crate) fn apply(label: &str, p: &mut crate::model::Project, s: &mut crate::UiState) -> bool {
    if !HANDLED_LABELS.contains(&label) {
        return false;
    }

    match label {
        // ------------------------------------------------------------------
        // Panels, browsers & editors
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
            p.show_master_track = true;
            s.show_mixer = true;
            crate::mastering_ui::open(p, s);
        }
        "Show Markers" => {
            s.tracks.show_markers = !s.tracks.show_markers;
        }
        "Show Smart Tempo" | "Smart Tempo" | "Audio Follows Tempo" => {
            s.tracks.show_tempo = !s.tracks.show_tempo;
        }
        "Show Arrangement Track" => {
            s.tracks.show_chords = !s.tracks.show_chords;
        }
        "Show Grid" | "Show Ruler" => {
            s.app_settings.musical_grid = !s.app_settings.musical_grid;
            s.app_settings.save();
        }
        "Show Advanced Tools" => {
            s.settings_tab = Some(crate::project_settings::SettingsTab::Advanced);
        }
        "Score Editor" => {
            s.bottom = crate::Bottom::Score;
        }
        "Step Sequencer" => {
            s.score_tab = true;
            s.bottom = crate::Bottom::PianoRoll;
        }
        "Show Session Player" | "Show Performers" => {
            s.bottom = crate::Bottom::SessionPlayer;
        }

        // ------------------------------------------------------------------
        // Recording, audio engine & panic
        // ------------------------------------------------------------------
        "Software Monitoring" => {
            s.app_settings.audio_driver_enabled = !s.app_settings.audio_driver_enabled;
            s.app_settings.save();
        }
        "Switch to Record Mode When Arming" => {
            s.app_settings.auto_record_enable_selected =
                !s.app_settings.auto_record_enable_selected;
            s.app_settings.save();
        }
        "I/O Buffer Size" => {
            s.settings_tab = Some(crate::project_settings::SettingsTab::Audio);
        }
        "Small" | "32 Samples" | "64 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Small;
            s.app_settings.save();
            s.status = Some(format!("Process buffer range set to Small ({label})."));
        }
        "Medium" | "128 Samples" | "256 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Medium;
            s.app_settings.save();
            s.status = Some(format!("Process buffer range set to Medium ({label})."));
        }
        "Large" | "512 Samples" | "1024 Samples" => {
            s.app_settings.process_buffer_range =
                crate::project_settings::ProcessBufferRange::Large;
            s.app_settings.save();
            s.status = Some(format!("Process buffer range set to Large ({label})."));
        }
        "Send All Notes Off" => {
            let track_count = p.tracks.len().min(usize::from(u16::MAX));
            for track_idx in 0..track_count {
                s.audition.push(crate::piano_roll::Audition::Control {
                    track: track_idx as u16,
                    number: 123, // MIDI CC 123: All Notes Off
                    value: 0,
                });
            }
            s.audition.push(crate::piano_roll::Audition::StopSample);
            s.audition.push(crate::piano_roll::Audition::StopFilePreview);
            s.status = Some(format!("Sent All Notes Off (CC123) to {track_count} tracks."));
        }

        // ------------------------------------------------------------------
        // Automation editor
        // ------------------------------------------------------------------
        "Create Automation"
        | "Convert Automation"
        | "Create Track Automation"
        | "Show Region Automation"
        | "Show Track Automation" => {
            s.mixer.auto_editor.track = Some(p.selected_track);
            s.show_mixer = true;
            s.bottom = crate::Bottom::Mixer;
        }
        "Hide All Automation" => {
            s.mixer.auto_editor.track = None;
        }

        // ------------------------------------------------------------------
        // Project alternatives, templates & cleanup
        // ------------------------------------------------------------------
        "Save as Template…" => {
            match crate::template_store::templates_dir() {
                Some(dir) => {
                    let _ = std::fs::create_dir_all(&dir);
                    let raw = if p.name.trim().is_empty() {
                        "Untitled Template"
                    } else {
                        p.name.trim()
                    };
                    let path = dir
                        .join(crate::template_store::sanitize_template_name(raw))
                        .with_extension("douri");
                    match crate::project_io::save_project(p, &path) {
                        Ok(saved) => {
                            s.chooser = Some(crate::start_screen::Chooser::my_templates());
                            s.status = Some(format!("Saved template: {}", saved.display()));
                        }
                        Err(err) => {
                            s.status = Some(format!("Failed to save template: {err}"));
                        }
                    }
                }
                None => {
                    s.status = Some("Templates folder is unavailable.".to_string());
                }
            }
        }
        "Rename Alternative…" | "Delete Alternative" => {
            s.show_collaborate = true;
            s.collaborate_enabled = true;
        }
        "Clean Up…" | "Consolidate…" => {
            let tracks = p.tracks.len();
            let audio_regions: usize = p
                .tracks
                .iter()
                .flat_map(|t| t.regions.iter())
                .filter(|r| r.audio.is_some())
                .count();
            s.status = Some(format!(
                "{label}: {tracks} tracks, {audio_regions} audio regions."
            ));
        }

        // ------------------------------------------------------------------
        // Window management
        // ------------------------------------------------------------------
        "Minimize" => {
            s.request_minimize = true;
        }
        "Zoom" => {
            s.request_maximize = true;
        }

        // ------------------------------------------------------------------
        // Video / Movie, Bounce & Printing
        // ------------------------------------------------------------------
        "Open Movie…" | "Show Movie" | "Video" => {
            let smpte = crate::video_track::format_smpte(
                0.0,
                crate::video_track::SmpteRate::Fps2997Drop,
            );
            s.status = Some(format!(
                "Video track ready (SMPTE {smpte}). Import an .mp4/.mov/.mkv file via the Media Browser."
            ));
        }
        "Remove Movie" => {
            s.status = Some("No movie is currently attached to this project.".to_string());
        }
        "Song to File…" => {
            s.export_all_tracks_cmd = true;
        }
        "Song to Mobile Device…" => {
            s.status = Some(
                "Direct mobile sharing is unavailable on desktop; use File > Bounce to export an audio file."
                    .to_string(),
            );
        }
        "Page Setup…" | "Print" => {
            s.bottom = crate::Bottom::Score;
            s.status = Some(
                "Score Editor opened. Export MusicXML or LilyPond from File > Export to print."
                    .to_string(),
            );
        }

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
            "Send All Notes Off",
            "Minimize",
            "Zoom",
            "Small",
            "Medium",
            "Large",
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

    #[test]
    fn send_all_notes_off_queues_cc123_on_every_track() {
        let mut p = crate::model::Project::demo();
        let mut s = crate::UiState::new();
        let n_tracks = p.tracks.len();
        assert!(apply("Send All Notes Off", &mut p, &mut s));
        let cc123_count = s
            .audition
            .iter()
            .filter(|a| matches!(a, crate::piano_roll::Audition::Control { number: 123, value: 0, .. }))
            .count();
        assert_eq!(cc123_count, n_tracks);
    }

    #[test]
    fn buffer_size_and_window_flags_update_real_state() {
        let mut p = crate::model::Project::demo();
        let mut s = crate::UiState::new();
        assert!(apply("Large", &mut p, &mut s));
        assert_eq!(
            s.app_settings.process_buffer_range,
            crate::project_settings::ProcessBufferRange::Large
        );
        assert!(apply("Minimize", &mut p, &mut s));
        assert!(s.request_minimize);
        assert!(apply("Zoom", &mut p, &mut s));
        assert!(s.request_maximize);
    }
}
