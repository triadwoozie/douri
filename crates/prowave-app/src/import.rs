//! Import audio files into the arrangement or onto a new track.
use crate::model::{AudioRegion, Project, Region, RegionParams, Track, TrackKind, TrackParams};
use prowave_engine::{AudioError, AudioFile};
use std::path::Path;
use std::sync::{Arc, OnceLock};

const PEAK_BINS: usize = 4096;

pub fn is_audio_path(path: &Path) -> bool {
    path.extension().and_then(|e| e.to_str()).is_some_and(|e| {
        matches!(
            e.to_ascii_lowercase().as_str(),
            "wav"
                | "wave"
                | "aif"
                | "aiff"
                | "aifc"
                | "flac"
                | "mp3"
                | "caf"
                | "ogg"
                | "oga"
                | "opus"
                | "m4a"
                | "mp4"
        )
    })
}

/// Wraps an audio file as a region source and computes its waveform overview on a
/// background thread (the region shows a flat line until it is ready).
pub fn audio_region(file: AudioFile, ctx: &egui::Context) -> AudioRegion {
    let peaks = Arc::new(OnceLock::new());
    {
        let (file, peaks, ctx) = (file.clone(), peaks.clone(), ctx.clone());
        std::thread::spawn(move || match file.peaks(PEAK_BINS) {
            Ok(v) => {
                let _ = peaks.set(v);
                ctx.request_repaint();
            }
            Err(e) => tracing::warn!("waveform overview failed for {}: {e}", file.path.display()),
        });
    }
    AudioRegion::whole(file, peaks)
}

/// Adds a new audio track with one region starting at the bar under the playhead.
pub fn import_audio(p: &mut Project, path: &Path, ctx: &egui::Context) -> Result<(), AudioError> {
    import_audio_at(p, path, None, None, ctx)
}

/// Imports an audio file onto `track_idx` (if it is an existing Audio track) at `beat`, or
/// creates a new Audio track at `beat` (defaulting to the playhead bar).
pub fn import_audio_at(
    p: &mut Project,
    path: &Path,
    track_idx: Option<usize>,
    beat: Option<f64>,
    ctx: &egui::Context,
) -> Result<(), AudioError> {
    import_with_library(
        p,
        path,
        track_idx,
        beat,
        ctx,
        Some(&crate::user_loops::user_loops_dir()),
        true,
    )
}

pub(crate) fn import_library_audio_at(
    p: &mut Project,
    path: &Path,
    track_idx: Option<usize>,
    beat: f64,
    ctx: &egui::Context,
    fit_tempo: bool,
) -> Result<(), AudioError> {
    import_with_library(p, path, track_idx, Some(beat), ctx, None, fit_tempo)
}

fn import_with_library(
    p: &mut Project,
    path: &Path,
    track_idx: Option<usize>,
    beat: Option<f64>,
    ctx: &egui::Context,
    library: Option<&Path>,
    fit_tempo: bool,
) -> Result<(), AudioError> {
    let file = AudioFile::open(path)?;
    let anchor_beats = beat.unwrap_or(p.position_beats).max(0.0);
    let start_bar = if beat.is_some() {
        p.beats_to_bar(anchor_beats) + 1.0
    } else {
        p.beats_to_bar(anchor_beats).floor() + 1.0
    };
    // The region's length follows the Tempo track from where it starts.
    let start = p.bar_to_beats(start_bar - 1.0);
    let tags = crate::apple_loops::read_file(path);
    let (end, flex) = tags
        .as_ref()
        .filter(|_| fit_tempo)
        .and_then(|tags| crate::smart_tempo::imported_loop(p, start, &file, tags))
        .unwrap_or_else(|| (p.tempo_map().advance(start, file.duration_secs()), None));
    let len_bars = p.beats_to_bar(end) - (start_bar - 1.0);
    let name = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or_else(|| crate::i18n::tr("Audio"))
        .to_string();
    if let (Some(library), Some(tags)) = (library, tags) {
        if let Err(err) = crate::user_loops::register_tagged_loop(library, path, &name, tags) {
            tracing::warn!("could not tag {}: {err}", path.display());
        }
    }
    let mut audio = audio_region(file, ctx);
    audio.flex = flex;
    let region = Region {
        name: name.clone(),
        start_bar: start_bar as f32,
        len_bars: len_bars as f32,
        notes: vec![],
        controls: Vec::new(),
        folder: None,
        generated: None,
        aria: None,
        audio: Some(audio),
        missing: None,
        params: RegionParams::default(),
    };

    if let Some(ti) = track_idx {
        if let Some(track) = p.tracks.get_mut(ti) {
            if track.kind == TrackKind::Audio {
                track.regions.push(region);
                p.selected_track = ti;
                p.song_rev += 1;
                return Ok(());
            }
        }
    }

    p.tracks.push(Track {
        bundle_id: 0,
        name,
        kind: TrackKind::Audio,
        color: crate::theme::ACCENT_BLUE,
        mute: false,
        solo: false,
        rec: false,
        monitor: false,
        input: prowave_engine::InputSource::Mono(0),
        output: 0,
        aux_bus: 0,
        volume_db: 0.0,
        pan: 0.0,
        inserts: vec![],
        instrument: None,
        regions: vec![region],
        live_cells: Default::default(),
        params: TrackParams::default(),
        category: None,
        sends: Vec::new(),
        auto: crate::model::Automation::default(),
        group: None,
        height: 1.0,
        indent: 0,
        folded: false,
        hidden: false,
        vca: None,
        midi_port: None,
        soundfont: None,
        sampler: None,
        epiano: None,
        deepwater: None,
        drums: None,
        bass808: None,
        marbble_inst: None,
        studio_inst: None,
        instrument_bypass: false,
        hosted_instrument: 0,
        icon: None,
        midi_in_port: None,
        midi_in_channel: None,
        midi_channel: 1,
        midi_program: None,
        midi_bank: None,
        midi_fx: Vec::new(),
        au_instrument: None,
        au_effects: Vec::new(),
        summing_stack: false,
    });
    p.selected_track = p.tracks.len() - 1;
    p.song_rev += 1;
    Ok(())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn tagged_loop_modes_place_exact_beats_and_persist_tags_and_warp() {
        use prowave_project::LoopTempoMode::{Adapt, Auto, Keep};

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Groove.caf");
        let library = dir.path().join("user-loops");
        std::fs::write(&path, crate::apple_loops::tests::pcm_loop(3, true)).unwrap();
        let ctx = egui::Context::default();
        for (mode, established, expected_bpm, warp) in [
            (Keep, false, 120.0, true),
            (Adapt, true, 90.0, false),
            (Auto, false, 90.0, false),
            (Auto, true, 120.0, true),
        ] {
            let mut p = Project::empty();
            p.loop_tempo_mode = mode;
            if established {
                p.tracks[0].regions.push(Region::new_midi("Part", 1.0, 1.0));
                p.add_tempo_change(16.0, 110.0);
            }
            let ti = p.add_track(TrackKind::Audio);
            import_with_library(
                &mut p,
                &path,
                Some(ti),
                Some(8.0),
                &ctx,
                Some(&library),
                true,
            )
            .unwrap();
            let r = &p.tracks[ti].regions[0];
            assert_eq!(p.tempo_at(8.0), expected_bpm);
            assert_eq!((p.region_start_beats(r), p.region_len_beats(r)), (8.0, 3.0));
            if established {
                assert_eq!((p.tempo, p.tempo_at(16.0)), (120.0, 110.0));
            }
            let flex = r.audio.as_ref().unwrap().flex.as_ref();
            assert_eq!(flex.is_some(), warp);
            if let Some(flex) = flex {
                assert_eq!(
                    flex.markers.last().map(|m| (m.src, m.dst)),
                    Some((2.0, 1.5))
                );
            }
            let saved =
                crate::project_io::save_project(&p, &dir.path().join("Groove.douri")).unwrap();
            let (reopened, warnings) = crate::project_io::open_project(&saved, &ctx).unwrap();
            assert!(warnings.is_empty(), "{warnings:?}");
            assert_eq!(reopened.loop_tempo_mode, mode);
            assert_eq!(
                reopened.region_len_beats(&reopened.tracks[ti].regions[0]),
                3.0
            );
            let audio = reopened.tracks[ti].regions[0].audio.as_ref().unwrap();
            assert_eq!(audio.flex.is_some(), warp);
        }
        let entries: Vec<_> = std::fs::read_dir(&library)
            .unwrap()
            .map(Result::unwrap)
            .collect();
        assert_eq!(entries.len(), 1);
        let entry = crate::user_loops::read_entry(&entries[0].path()).unwrap();
        assert_eq!(entry.characters, ["Grooving", "Dry"]);
        assert_eq!(entry.apple_tags.unwrap().key_text(), "Am");
    }

    #[test]
    fn one_shot_duration_does_not_change_project_tempo() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Hit.caf");
        std::fs::write(&path, crate::apple_loops::tests::pcm_loop(0, false)).unwrap();
        let mut p = Project::empty();
        p.loop_tempo_mode = prowave_project::LoopTempoMode::Adapt;
        import_library_audio_at(&mut p, &path, None, 0.0, &egui::Context::default(), true).unwrap();
        let r = &p.tracks[p.selected_track].regions[0];
        assert_eq!(p.tempo, 120.0);
        assert_eq!(p.region_len_beats(r), 4.0);
        assert!(r.audio.as_ref().unwrap().flex.is_none());
    }

    #[test]
    fn import_audio_at_places_region_on_audio_track_at_target_beat() {
        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("kick.wav");
        let samples = vec![0.0f32; 4_410];
        prowave_engine::stems::write_wav_stereo(&wav, &samples, &samples, 44_100).unwrap();

        let mut p = Project::empty();
        p.tracks.push(Track::new("Audio 1", TrackKind::Audio));
        let audio_idx = p.tracks.len() - 1;
        let ctx = egui::Context::default();

        import_audio_at(&mut p, &wav, Some(audio_idx), Some(8.0), &ctx).unwrap();
        assert_eq!(p.tracks[audio_idx].regions.len(), 1);
        assert!((p.tracks[audio_idx].regions[0].start_bar - 3.0).abs() < 1e-4);

        // Dropping into empty arrangement space (None track) spawns a new Audio track at the beat.
        let before = p.tracks.len();
        import_audio_at(&mut p, &wav, None, Some(4.0), &ctx).unwrap();
        assert_eq!(p.tracks.len(), before + 1);
        assert!((p.tracks[before].regions[0].start_bar - 2.0).abs() < 1e-4);
    }

    #[test]
    fn audio_formats_case_insensitive_and_flac_wav_decode() {
        for ext in [
            "wav", "WAV", "flac", "FLAC", "ogg", "OGG", "aif", "AIF", "aiff", "AIFF", "mp3", "MP3",
            "m4a", "M4A", "opus", "OPUS",
        ] {
            let p = std::path::PathBuf::from(format!("loop.{ext}"));
            assert!(is_audio_path(&p), "expected {ext} to be accepted");
        }
        assert!(!is_audio_path(Path::new("project.douri")));

        let dir = tempfile::tempdir().unwrap();
        let wav = dir.path().join("float32.WAV");
        let flac = dir.path().join("test.FLAC");
        let mono = vec![0.25f32; 4_800];
        prowave_engine::stems::write_wav_stereo(&wav, &mono, &mono, 48_000).unwrap();
        let stereo = vec![0.25f32; 9_600];
        prowave_engine::write_flac(&flac, &stereo, 48_000).unwrap();

        let ctx = egui::Context::default();
        let mut p = Project::empty();
        import_audio(&mut p, &wav, &ctx).unwrap();
        import_audio(&mut p, &flac, &ctx).unwrap();
        let last = p.tracks.len() - 1;
        let wav_af = &p.tracks[last - 1].regions[0].audio.as_ref().unwrap().file;
        let flac_af = &p.tracks[last].regions[0].audio.as_ref().unwrap().file;
        assert_eq!((wav_af.sample_rate, wav_af.channels), (48_000, 2));
        assert_eq!((flac_af.sample_rate, flac_af.channels), (48_000, 2));
    }
}
