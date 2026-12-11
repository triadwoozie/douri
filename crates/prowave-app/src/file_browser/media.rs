use super::{Kind, Media};
use crate::i18n::{tr, trf};
use crate::model::{Project, SoundFontUse, TrackKind};
use crate::sampler_load::SamplerSource;
use crate::{file_commands, import, inspector, midi_file, user_loops, App, UiState};
use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Landing {
    Activate,
    Header,
    Timeline(Option<usize>, f64),
}

impl Landing {
    fn at(s: &UiState, pos: egui::Pos2) -> Option<Self> {
        if s.tracks_headers_rect.is_some_and(|r| r.contains(pos)) {
            Some(Self::Header)
        } else if s.tracks_timeline_rect.is_some_and(|r| r.contains(pos)) {
            s.tracks_drop_beat
                .map(|beat| Self::Timeline(s.browser_drop_track, beat))
        } else {
            None
        }
    }

    fn placement(self, p: &Project) -> (Option<usize>, f64) {
        match self {
            Self::Activate => (Some(p.selected_track), p.position_beats),
            Self::Header => (None, p.position_beats),
            Self::Timeline(track, beat) => (track, beat),
        }
    }
}

impl Media {
    pub(super) fn accepts_track(&self, kind: TrackKind) -> bool {
        match self {
            Self::File(_, Kind::Audio | Kind::PackedSample) => kind == TrackKind::Audio,
            Self::MidiRegion(..) | Self::File(_, Kind::Midi) => midi_file::accepts_placement(kind),
            Self::File(_, Kind::Instrument) => kind == TrackKind::Instrument,
            _ => false,
        }
    }
}

impl App {
    pub(crate) fn handle_browser_actions(
        &mut self,
        ctx: &egui::Context,
        pointer: Option<egui::Pos2>,
    ) {
        let (released, down) =
            ctx.input(|i| (i.pointer.primary_released(), i.pointer.primary_down()));
        if released || !down {
            if let Some(media) = self.ui.browser.dragging.take() {
                if let Some(target) = pointer
                    .filter(|_| released)
                    .and_then(|pos| Landing::at(&self.ui, pos))
                {
                    self.apply_browser_media(media, target, ctx);
                }
            }
        }
        if let Some(media) = self.ui.browser.activate.take() {
            self.apply_browser_media(media, Landing::Activate, ctx);
        }
    }

    fn apply_browser_media(&mut self, media: Media, target: Landing, ctx: &egui::Context) {
        let (track, beat) = target.placement(&self.project);
        let (path, kind) = match media {
            Media::MidiRegion(t, r) => {
                self.ui.status =
                    copy_region(&mut self.project, &mut self.ui, (t, r), track, beat).err();
                return;
            }
            Media::File(path, kind) => (path, kind),
        };
        let p = &mut self.project;
        let result = match kind {
            Kind::Project => {
                self.ui.recent_pick = Some(path);
                self.run_file_cmd(file_commands::FileCmd::OpenRecent, ctx);
                return;
            }
            Kind::Audio if target == Landing::Header && import::is_audio_path(&path) => {
                let name = path.file_stem().map_or_else(
                    || tr("Audio").to_owned(),
                    |name| name.to_string_lossy().into_owned(),
                );
                self.ui.track_drop_slice.open_at(
                    crate::track_drop_slice::DropAudioSource::File { path, name },
                    ctx.input(|i| i.pointer.interact_pos()),
                );
                return;
            }
            Kind::Audio if import::is_audio_path(&path) => {
                import::import_audio_at(p, &path, track, Some(beat), ctx)
                    .map(|()| {
                        if let Some(r) = p.tracks[p.selected_track].regions.len().checked_sub(1) {
                            self.ui.tracks.select_only(p.selected_track, r);
                        }
                        None
                    })
                    .map_err(|e| e.to_string())
            }
            Kind::Audio => {
                crate::rex_import::import_at(p, &path, Some((track, beat)), ctx).map(Some)
            }
            Kind::Midi => midi_file::import_path_at(p, &path, track, beat).map(|n| {
                if let Some(r) = p.tracks[p.selected_track].regions.len().checked_sub(1) {
                    self.ui.tracks.select_only(p.selected_track, r);
                }
                Some(trf("Imported MIDI parts: {}", &[&n]))
            }),
            Kind::Instrument => import_instrument(p, &path, track).map(|()| None),
            Kind::Loop | Kind::PackedSample => user_loops::read_entry(&path)
                .ok_or_else(|| tr("Cannot read this loop entry").to_owned())
                .and_then(|entry| {
                    user_loops::instantiate_user_loop_at_beat(p, &entry, track, beat, ctx)
                })
                .map(|ti| {
                    p.song_rev += 1;
                    if let Some(r) = p.tracks[ti].regions.len().checked_sub(1) {
                        self.ui.tracks.select_only(ti, r);
                    }
                    None
                }),
            Kind::Vocal => {
                crate::aria_track::queue_sequence(&mut self.ui, path);
                return;
            }
            Kind::Other => {
                self.import(&path, ctx);
                return;
            }
            Kind::Folder => return,
        };
        self.ui.status = match result {
            Ok(status) => status,
            Err(e) => Some(trf("cannot import {}: {}", &[&path.display(), &e])),
        };
        ctx.request_repaint();
    }
}

enum Instrument {
    Sampler(SamplerSource),
    Font(SoundFontUse),
}

fn import_instrument(p: &mut Project, path: &Path, track: Option<usize>) -> Result<(), String> {
    let source = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase)
        .as_deref()
    {
        Some("sfz") => Instrument::Sampler(SamplerSource::Sfz(path.to_owned())),
        Some("exs") => Instrument::Sampler(SamplerSource::Exs(path.to_owned())),
        Some("sf3") => {
            let path = path
                .to_str()
                .ok_or_else(|| tr("This instrument path is not valid text").to_owned())?;
            let bank = crate::soundfonts::load(path)?;
            let preset = bank
                .presets()
                .first()
                .ok_or_else(|| tr("No instrument presets found").to_owned())?;
            Instrument::Font(SoundFontUse {
                path: path.to_owned(),
                bank: preset.bank,
                program: preset.program,
            })
        }
        _ => Instrument::Sampler(
            SamplerSource::multisample(path.to_owned())
                .ok_or_else(|| tr("Unsupported instrument file").to_owned())?,
        ),
    };
    let ti = if let Some(ti) = track.filter(|&i| {
        p.tracks
            .get(i)
            .is_some_and(|t| t.kind == TrackKind::Instrument)
    }) {
        ti
    } else {
        if p.tracks.len() >= prowave_engine::MAX_TRACKS {
            return Err(tr("Track limit reached").to_owned());
        }
        let ti = p.add_track(TrackKind::Instrument);
        if let Some(name) = path.file_stem() {
            p.tracks[ti].name = name.to_string_lossy().into_owned();
        }
        ti
    };
    match source {
        Instrument::Sampler(source) => inspector::use_sampler(p, ti, source),
        Instrument::Font(source) => inspector::use_soundfont(p, ti, source),
    }
    p.tracks[ti].instrument_bypass = false;
    p.selected_track = ti;
    p.song_rev += 1;
    Ok(())
}

fn copy_region(
    p: &mut Project,
    s: &mut UiState,
    (t, r): (usize, usize),
    track: Option<usize>,
    beat: f64,
) -> Result<(), String> {
    let Some((source, mut region)) = p
        .tracks
        .get(t)
        .and_then(|track| track.regions.get(r).map(|r| (track.kind, r.clone())))
        .filter(|(_, r)| !r.is_audio())
    else {
        return Err(tr("This project region is no longer available").to_owned());
    };
    let compatible = |kind| {
        if region.aria.is_some() {
            kind == TrackKind::Aria
        } else {
            midi_file::accepts_placement(kind)
        }
    };
    let ti =
        if let Some(ti) = track.filter(|&i| p.tracks.get(i).is_some_and(|t| compatible(t.kind))) {
            ti
        } else {
            if p.tracks.len() >= prowave_engine::MAX_TRACKS {
                return Err(tr("Track limit reached").to_owned());
            }
            p.add_track(source)
        };
    region.start_bar = p.beats_to_bar(beat.max(0.0)) as f32 + 1.0;
    let ri = p.tracks[ti].regions.len();
    p.tracks[ti].regions.push(region);
    p.selected_track = ti;
    p.song_rev += 1;
    s.tracks.select_only(ti, ri);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_instrument_lands_on_an_instrument_track_or_creates_one() {
        let fixture = tempfile::tempdir().unwrap();
        let wav = fixture.path().join("tone.wav");
        crate::project_io::tests::write_wav(&wav);
        let sfz = fixture.path().join("tone.SFZ");
        std::fs::write(&sfz, "<region> sample=tone.wav key=60").unwrap();
        let mut p = Project::empty();
        let instrument = p.add_track(TrackKind::Instrument);
        let audio = p.add_track(TrackKind::Audio);
        let before = p.tracks.len();
        import_instrument(&mut p, &sfz, Some(instrument)).unwrap();
        assert_eq!(p.tracks.len(), before);
        let source = &p.tracks[instrument].sampler.as_ref().unwrap().source;
        assert_eq!(source.path(), sfz);
        assert_eq!(crate::sampler_load::build_zones(source).unwrap().len(), 1);
        import_instrument(&mut p, &sfz, Some(audio)).unwrap();
        assert_eq!(p.selected_track, before);
        assert_eq!(p.tracks[before].kind, TrackKind::Instrument);
        assert!(p.tracks[audio].sampler.is_none());
    }

    #[test]
    fn drop_hit_testing_ignores_the_rest_of_the_app() {
        let mut s = UiState::new();
        s.tracks_timeline_rect = Some(egui::Rect::from_min_max(
            egui::pos2(100.0, 0.0),
            egui::pos2(800.0, 500.0),
        ));
        s.browser_drop_track = Some(2);
        s.tracks_drop_beat = Some(12.0);
        assert_eq!(
            Landing::at(&s, egui::pos2(700.0, 12.0)),
            Some(Landing::Timeline(Some(2), 12.0))
        );
        assert_eq!(Landing::at(&s, egui::pos2(900.0, 12.0)), None);
    }
}
