// SPDX-License-Identifier: GPL-3.0-or-later

//! Stage native views on an isolated project and clock for `cargo xtask website-shots`.

use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, OnceLock};

use prowave_engine::{AudioFile, Engine};

use crate::engine_sync::EngineSync;
use crate::model::{AudioRegion, Note, Project, Region, TrackKind};
use crate::{theme, Bottom, UiState};

mod scenes;

const RATE: u32 = 48_000;

fn specialized(id: &str) -> bool {
    matches!(id, "stems" | "chords" | "aria" | "loops" | "alloy")
}

pub(crate) fn load(
    id: &str,
    source: Option<&Path>,
    ctx: &egui::Context,
) -> Result<Project, String> {
    let Some(source) = source else {
        return Ok(if specialized(id) {
            Project::empty()
        } else {
            studio()
        });
    };
    let media = crate::project_io::media_dir_for(source);
    let mut doc =
        prowave_project::load(source, &media).map_err(|e| format!("{}: {e}", source.display()))?;
    if specialized(id) {
        return Ok(Project::empty());
    }
    let base = std::env::var_os("DOURI_WEBSITE_SOURCE_DIR").map(PathBuf::from);
    for track in &mut doc.tracks {
        // An arbitrary project must not load plug-in executables or connect to hardware.
        track.hosted_instrument = None;
        track.au_instrument = None;
        track.au_effects.clear();
        track.fx.retain(|insert| insert.plugin.is_none());
        for region in track
            .regions
            .iter_mut()
            .chain(track.live_cells.iter_mut().map(|c| &mut c.clip))
        {
            let path = Path::new(&region.audio_source);
            if !region.audio_source.is_empty() && path.is_relative() {
                if let Some(base) = &base {
                    region.audio_source = base.join(path).to_string_lossy().into_owned();
                }
            }
        }
    }
    doc.master_fx.retain(|insert| insert.plugin.is_none());
    let (project, warnings) = crate::project_io::from_doc(&doc, &media, ctx);
    for warning in warnings {
        tracing::warn!("website capture: {warning}");
    }
    for region in project.tracks.iter().flat_map(|track| &track.regions) {
        if let Some(audio) = &region.audio {
            if audio.peaks.get().is_none() {
                let peaks = audio.file.peaks(4096).map_err(|e| e.to_string())?;
                let _ = audio.peaks.set(peaks);
            }
        }
    }
    Ok(project)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Window {
    DrumMachine,
    Alchemist,
    Retro,
    Sampler,
    Eq,
    Pedalboard,
    Mastering,
    Multimeter,
    Stems,
    Alloy,
}

#[derive(Clone)]
struct Composition {
    id: String,
    companion: Option<(usize, usize)>,
    flex: Option<(usize, usize)>,
}

fn composition_id() -> egui::Id {
    egui::Id::unique("website-shot-composition")
}

fn composition(ctx: &egui::Context) -> Option<Composition> {
    ctx.data(|data| data.get_temp(composition_id()))
}

pub(crate) fn is_scene(ctx: &egui::Context, id: &str) -> bool {
    composition(ctx).is_some_and(|scene| scene.id == id)
}

pub(crate) fn companion(ctx: &egui::Context) -> Option<(usize, usize)> {
    composition(ctx)?.companion
}

const PAIR_INSET: f32 = 22.0;
const PAIR_GAP: f32 = 18.0;

fn pair_width(ctx: &egui::Context) -> f32 {
    (ctx.content_rect().width() - 2.0 * PAIR_INSET - PAIR_GAP) * 0.5
}

pub(crate) fn paired_face_width(ctx: &egui::Context, width: f32, chrome: f32) -> f32 {
    (pair_width(ctx) - chrome).clamp(270.0, width.max(270.0))
}

pub(crate) fn position<'a>(
    ctx: &egui::Context,
    window: egui::Window<'a>,
    view: Window,
) -> egui::Window<'a> {
    let Some(scene) = composition(ctx) else {
        return window;
    };
    let rect = ctx.content_rect();
    match (scene.id.as_str(), view) {
        ("effects", Window::Eq) | ("mastering", Window::Mastering) => {
            return window.fixed_pos(rect.left_top() + egui::vec2(PAIR_INSET, 112.0));
        }
        ("effects", Window::Pedalboard) | ("mastering", Window::Multimeter) => {
            return window.fixed_pos(
                rect.left_top() + egui::vec2(PAIR_INSET + pair_width(ctx) + PAIR_GAP, 112.0),
            );
        }
        ("alloy", Window::Alloy) => {
            return window.fixed_pos(rect.right_top() + egui::vec2(-318.0, 390.0));
        }
        _ => (),
    }
    let (right, top) = match (scene.id.as_str(), view) {
        ("beat", Window::DrumMachine) => (0.02, 114.0),
        ("sampler", Window::Sampler) => (0.06, 113.0),
        ("alchemist", Window::Alchemist) => (0.025, 116.0),
        ("retro", Window::Retro) => (0.025, 113.0),
        ("stems", Window::Stems) => (0.025, 116.0),
        _ => return window,
    };
    window.anchor(
        egui::Align2::RIGHT_TOP,
        egui::vec2(-rect.width() * right, top),
    )
}

pub(crate) fn flex_panel(ui: &mut egui::Ui, p: &mut Project, s: &mut UiState) {
    if let Some((track, region)) = composition(ui.ctx()).and_then(|c| c.flex) {
        egui::Panel::top("website-flex")
            .exact_size(270.0)
            .frame(egui::Frame::new().fill(theme::active_tokens().chrome_bg))
            .show(ui, |ui| {
                s.pitch_ed.region = Some((track, region));
                crate::pitch_editor::show(ui, p, s);
            });
    }
}

pub(crate) fn stage(
    id: &str,
    p: &mut Project,
    s: &mut UiState,
    ctx: &egui::Context,
) -> Result<EngineSync, String> {
    let root = std::env::var_os("DOURI_WEBSITE_FIXTURES")
        .ok_or("website capture needs a private fixture directory")?;
    let dir = PathBuf::from(root).join(id);
    std::fs::create_dir_all(&dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    s.show_inspector = false;
    s.show_library = false;
    s.show_mixer = false;
    s.tracks.bar_w = 60.0;
    s.tracks.row_h = 43.0;
    p.metronome = false;
    p.cycle = false;
    let mut bar = active_bar(p);
    if !specialized(id) {
        let start = (bar - 3.0).max(0.0);
        if !p.tracks.iter().flat_map(|t| &t.regions).any(|r| {
            r.audio.is_some()
                && r.start_bar <= bar as f32 + 1.0
                && r.start_bar + r.len_bars > bar as f32 + 1.0
        }) {
            add_audio(
                p,
                &dir,
                "Estuary Current",
                theme::TRACK_TEAL,
                start,
                8.0,
                Part::Mix,
            )?;
        }
        s.tracks.scroll_x = (bar - 6.0).max(0.0) as f32 * s.tracks.bar_w;
    } else {
        p.tracks.clear();
        bar = 0.0;
    }
    p.selected_track = 0;
    p.position_beats = p.bar_to_beats(bar) + 0.35;
    let mut composition = Composition {
        id: id.into(),
        companion: None,
        flex: None,
    };
    scenes::prepare(p, s, ctx, &dir, bar, &mut composition)?;
    if specialized(id) {
        crate::project_io::save_project(p, &dir.join("session.douri"))
            .map_err(|e| format!("cannot save the {id} fixture: {e}"))?;
    }
    ctx.data_mut(|data| data.insert_temp(composition_id(), composition));
    p.song_rev += 1;
    p.refresh_generated();
    let mut sync = freeze_transport(p, s, ctx, id)?;
    if id == "mastering" {
        scenes::master(&mut sync, p, s)?;
    }
    Ok(sync)
}

fn active_bar(p: &Project) -> f64 {
    let at = p.position_beats;
    let audible = || {
        p.tracks
            .iter()
            .filter(|t| !t.mute && !t.hidden)
            .flat_map(|t| &t.regions)
            .filter(|r| !r.params.mute && (r.audio.is_some() || !r.notes.is_empty()))
    };
    let beat = if audible().any(|r| p.region_start_beats(r) <= at && p.region_end_beats(r) > at) {
        at
    } else {
        audible()
            .map(|r| p.region_start_beats(r))
            .min_by(f64::total_cmp)
            .unwrap_or(0.0)
    };
    p.beats_to_bar(beat).floor().max(0.0)
}

fn freeze_transport(
    p: &mut Project,
    s: &mut UiState,
    ctx: &egui::Context,
    id: &str,
) -> Result<EngineSync, String> {
    let mut sync = EngineSync::new(Engine::offline(RATE).map_err(|e| e.to_string())?, p);
    let mut block = vec![0.0; 512 * 2];
    let cancel = AtomicBool::new(false);
    crate::bounce::settle(&mut sync, p, &mut block, &cancel)?;
    if id == "loops" {
        s.live_grid.launch_for_capture(p, &mut sync, 2)?;
    }
    p.playing = true;
    crate::bounce::settle(&mut sync, p, &mut block, &cancel)?;
    // Hold the engine at the same sample during every paint pass.
    let blocks = if id == "mastering" { 320 } else { 112 };
    for _ in 0..blocks {
        sync.engine
            .render_offline(&mut block)
            .map_err(|e| e.to_string())?;
    }
    sync.sync(p);
    ctx.request_repaint();
    Ok(sync)
}

fn select(s: &mut UiState, p: &mut Project, track: usize, region: usize) {
    p.selected_track = track;
    s.tracks.select_only(track, region);
}

fn studio() -> Project {
    let mut p = Project::empty();
    p.name = "Estuary Study".into();
    p.tracks.clear();
    for (name, color, root) in [
        ("Tide Keys", theme::TRACK_SAGE, 60),
        ("Glass Drift", theme::ACCENT_VIOLET, 67),
        ("Low Lantern", theme::ACCENT_CYAN, 36),
    ] {
        let track = p.add_track(TrackKind::Instrument);
        p.tracks[track].name = name.into();
        p.tracks[track].color = color;
        for bar in [1.0, 5.0, 9.0, 13.0] {
            let mut region = Region::new_midi(name, bar, 4.0);
            region.notes.extend((0..16).map(|step| Note {
                start: step as f32,
                len: 0.85,
                pitch: root + [0, 7, 3, 10, 5, 12, 7, 3][step % 8],
                vel: 72 + (step % 4) as u8 * 10,
                ..Note::default()
            }));
            p.tracks[track].regions.push(region);
        }
    }
    p.position_beats = 20.0;
    p
}

#[derive(Clone, Copy)]
enum Part {
    Mix,
    Drums,
    Bass,
    Keys,
    Voice,
    Melody,
}

fn add_audio(
    p: &mut Project,
    dir: &Path,
    name: &str,
    color: egui::Color32,
    start: f64,
    bars: f32,
    part: Part,
) -> Result<usize, String> {
    let beat = p.bar_to_beats(start);
    let end = p.bar_to_beats(start + f64::from(bars));
    let map = p.tempo_map();
    let duration = map.seconds_at(end) - map.seconds_at(beat);
    let bpm = p.tempo_at(beat);
    let file = make_audio(dir, name, part, duration, bpm)?;
    let peaks = file.peaks(4096).map_err(|e| e.to_string())?;
    let mut region = Region::new_midi(name, start as f32 + 1.0, bars);
    region.audio = Some(AudioRegion::whole(file, Arc::new(OnceLock::from(peaks))));
    let track = p.add_track(TrackKind::Audio);
    p.tracks[track].name = name.into();
    p.tracks[track].color = color;
    p.tracks[track].regions.push(region);
    Ok(track)
}

fn make_audio(
    dir: &Path,
    name: &str,
    part: Part,
    seconds: f64,
    bpm: f32,
) -> Result<AudioFile, String> {
    let path = dir.join(format!("{name}.wav"));
    let frame_count = (seconds * f64::from(RATE)).round() as usize;
    let mut stereo = Vec::with_capacity(frame_count * 2);
    let mut noise = 0x5aef_21d3_u32;
    for i in 0..frame_count {
        let t = i as f32 / RATE as f32;
        let beat = t * bpm / 60.0;
        noise = noise.wrapping_mul(1664525).wrapping_add(1013904223);
        let white = (noise >> 8) as f32 * (2.0 / 16_777_216.0) - 1.0;
        let throb = beat.fract();
        let root = [55.0, 65.406, 48.999, 73.416][((beat as usize) / 4) % 4];
        let kick =
            tone((52.0 * t) + (1.0 - (-throb * 21.0).exp()) * 1.1) * (-throb * 14.0).exp() * 0.23;
        let hat = white * (-(beat * 2.0).fract() * 22.0).exp() * 0.095;
        let bass = (tone(root * t) + 0.22 * tone(root * 2.0 * t)) * (-throb * 1.25).exp() * 0.14;
        let chord = (tone(root * 4.0 * t) + tone(root * 5.0 * t) + tone(root * 6.0 * t))
            * (0.7 + tone(0.43 * t) * 0.25)
            * 0.024;
        let note = (beat / 1.5) as usize;
        let hz =
            440.0 * 2.0f32.powf(([64.0, 67.0, 69.0, 71.0, 67.0, 64.0][note % 6] - 69.0) / 12.0);
        let local = (beat % 1.5) * 60.0 / bpm;
        let phase = hz * local + 0.09 * tone(5.2 * t) * (local * 1.5).min(1.0);
        let arc = (local * 18.0).min(1.0) * ((1.5 - beat % 1.5) * 8.0).min(1.0);
        let voice =
            (tone(phase) + 0.24 * tone(phase * 2.0) + 0.16 * tone(phase * 3.0)) * arc * 0.13;
        let fade =
            (t * 160.0).min(1.0) * (((frame_count - i) as f32 / RATE as f32) * 90.0).min(1.0);
        let drums = [kick + hat, kick - hat * 0.54];
        let low = [bass, bass * 0.91];
        let keys = [chord, chord * 0.3 + 0.065 * tone(root * 7.0 * t + 0.12)];
        let vocal = [voice, voice * 0.86];
        let sample = match part {
            Part::Mix => std::array::from_fn(|i| drums[i] + low[i] + keys[i] + vocal[i]),
            Part::Drums => drums,
            Part::Bass => low,
            Part::Keys => keys,
            Part::Voice => vocal,
            Part::Melody => vocal.map(|x| x * 2.4),
        };
        stereo.extend(sample.map(|v| v * fade));
    }
    prowave_engine::write_wav(&path, &stereo, RATE)
        .map_err(|e| format!("{}: {e}", path.display()))?;
    AudioFile::open(&path).map_err(|e| format!("{}: {e}", path.display()))
}

fn tone(cycles: f32) -> f32 {
    (std::f32::consts::TAU * cycles).sin()
}

pub(crate) fn spectrum(signal: &mut [f32], rate: u32, points: usize) -> Result<Vec<f32>, String> {
    let length = signal.len();
    let fft = realfft::RealFftPlanner::<f32>::new().plan_fft_forward(length);
    let mut bins = fft.make_output_vec();
    fft.process(signal, &mut bins).map_err(|e| e.to_string())?;
    Ok((0..points)
        .map(|i| {
            let frequency = 20.0 * 1000.0_f32.powf(i as f32 / (points - 1) as f32);
            let x = (frequency * length as f32 / rate as f32).min((bins.len() - 1) as f32);
            let i = (x as usize).min(bins.len() - 2);
            egui::lerp(bins[i].norm()..=bins[i + 1].norm(), x - i as f32)
        })
        .collect())
}
