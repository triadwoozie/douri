// SPDX-License-Identifier: GPL-3.0-or-later

use prowave_engine::{eq_idx, master_assist, studio_instrument::Kind, FxKind, SmpteRate};
use prowave_project::aria::{NoteData, Parameter, Point, Shape, Vibrato};

use super::*;
use crate::model::{
    AutoMode, AutoTarget, ChordBlock, Generated, Generator, Insert, Marker, SendSlot,
};
use crate::{menus, studio_ui};

pub(super) fn prepare(
    p: &mut Project,
    s: &mut UiState,
    ctx: &egui::Context,
    dir: &Path,
    bar: f64,
    scene: &mut Composition,
) -> Result<(), String> {
    match scene.id.as_str() {
        "hero" => {
            s.show_mixer = true;
            s.bottom = Bottom::Mixer;
            if p.tracks.first().is_some_and(|t| !t.regions.is_empty()) {
                select(s, p, 0, 0);
            }
        }
        "beat" => beat(p, s, bar),
        "sampler" => sampler(p, s, ctx, dir, bar)?,
        "alchemist" => synth(p, s, ctx, bar, Kind::Alchemist)?,
        "retro" => synth(p, s, ctx, bar, Kind::RetroPoly)?,
        "effects" => effects(p, s, ctx, dir, bar, scene)?,
        "browser" => browser(p, s, dir)?,
        "stems" => stems(p, s, dir)?,
        "mastering" => {
            crate::mastering_ui::open(p, s);
            crate::multimeter::set_k_scale(ctx, 14);
            s.show_multimeter = true;
            s.show_mixer = true;
        }
        "chords" => chords(p, s)?,
        "aria" => aria(p, s, dir, scene)?,
        "loops" => loops(p, s, dir)?,
        "mixer" => mixer(p, s, ctx, bar),
        "alloy" => alloy(p, s, ctx, dir)?,
        id => return Err(format!("unknown website screenshot scene {id:?}")),
    }
    Ok(())
}

fn track(p: &mut Project, name: &str, color: egui::Color32, kind: TrackKind) -> usize {
    let i = p.add_track(kind);
    p.tracks[i].name = name.into();
    p.tracks[i].color = color;
    i
}

fn beat(p: &mut Project, s: &mut UiState, bar: f64) {
    let t = track(
        p,
        "Breakwater Kit",
        theme::ACCENT_AMBER,
        TrackKind::Instrument,
    );
    p.tracks[t].drums = Some(crate::drum_kit::DrumsUse::new());
    p.tracks[t].instrument = None;
    p.tracks[t].volume_db = -8.0;
    let mut pattern = crate::pattern::PatternParams::drums();
    pattern.steps = 32;
    pattern.swing = 0.13;
    pattern.gate = 0.71;
    for (row, hits) in pattern.rows.iter_mut().zip([
        &[0, 16][..],
        &[6, 14, 22, 30],
        &[0, 2, 4, 7, 8, 10, 12, 15, 16, 18, 20, 23, 24, 26, 28, 31],
        &[15, 19, 29],
        &[4, 12, 20, 28],
        &[4, 12, 20, 27, 28],
        &[0, 3, 8, 10, 16, 19, 24, 30],
    ]) {
        for (i, &step) in hits.iter().enumerate() {
            row.steps[step] = 78 + (i % 4) as u8 * 12;
            if step % 8 == 7 || step == 30 {
                row.repeat[step] = 2 + (step % 2) as u8;
            }
        }
    }
    for at in [bar, bar + 4.0] {
        let mut region = Region::new_midi("Breakwater Steps", at as f32 + 1.0, 4.0);
        region.generated = Some(Generated::new(Generator::Pattern(pattern.clone())));
        p.tracks[t].regions.push(region);
    }
    s.bottom = Bottom::PianoRoll;
    s.show_drum_machine = Some(t);
    s.steps.select_repeat_for_capture();
    select(s, p, t, 0);
}

fn sampler(
    p: &mut Project,
    s: &mut UiState,
    ctx: &egui::Context,
    dir: &Path,
    bar: f64,
) -> Result<(), String> {
    let t = add_audio(
        p,
        dir,
        "Shingle Break",
        theme::ACCENT_AMBER,
        bar,
        2.0,
        Part::Drums,
    )?;
    let audio = p.tracks[t].regions[0]
        .audio
        .as_ref()
        .ok_or("missing sampler fixture")?;
    crate::sampler_ui::stage_website(ctx, &audio.file.path)?;
    select(s, p, t, 0);
    Ok(())
}

fn synth(
    p: &mut Project,
    s: &mut UiState,
    ctx: &egui::Context,
    bar: f64,
    kind: Kind,
) -> Result<(), String> {
    let name = if kind == Kind::Alchemist {
        "Saltglass Atlas"
    } else {
        "Estuary Voicings"
    };
    let t = track(p, name, theme::ACCENT_VIOLET, TrackKind::Instrument);
    let mut region = Region::new_midi(name, bar as f32 + 1.0, 4.0);
    use prowave_engine::note_expression::NoteExpression;
    for (i, chord) in [
        [55, 60, 63, 67, 74],
        [53, 60, 65, 67, 72],
        [48, 55, 62, 67, 70],
        [46, 55, 62, 65, 69],
    ]
    .into_iter()
    .enumerate()
    {
        for (j, pitch) in chord.into_iter().enumerate() {
            region.notes.push(Note {
                start: i as f32 * 4.0 + j as f32 * 0.1,
                len: 3.55 - j as f32 * 0.12,
                pitch,
                vel: 105 - j as u8 * 8 + (i % 2) as u8 * 5,
                expression: NoteExpression::new([
                    [0, 32 * j as i16, -37, 18],
                    [35, 68, 97, 64],
                    [16, 72, 92, 40],
                ]),
                ..Note::default()
            });
        }
    }
    p.tracks[t].regions.push(region);
    p.tracks[t].volume_db = -9.0;
    studio_ui::select(&mut p.tracks[t], kind);
    if kind == Kind::Alchemist {
        if let Some(doc) = &mut p.tracks[t].studio_inst {
            for (id, value) in [
                (1, 0.66),
                (2, 0.32),
                (3, 0.42),
                (4, 0.74),
                (5, 0.24),
                (6, 0.56),
                (7, 0.38),
                (8, 0.62),
                (9, 0.23),
                (10, 0.72),
                (11, 0.71),
                (12, 0.38),
                (85, 0.69),
                (86, 0.23),
                (309, 1.0),
                (313, 1.0),
                (364, 1.0),
            ] {
                studio_ui::set(doc, kind, id, value);
            }
        }
        let mut scopes = [Vec::new(), Vec::new()];
        for (i, signal) in scopes.iter_mut().enumerate() {
            let mut isolated = crate::bounce::isolated_track(
                p,
                t,
                p.tracks[t].regions.clone(),
                p.bar_to_beats(bar),
            );
            let doc = isolated.tracks[0]
                .studio_inst
                .as_mut()
                .ok_or("missing Alchemist patch")?;
            for id in [293, 297, 309, 313] {
                studio_ui::set(doc, kind, id, f32::from(id == [309, 313][i]));
            }
            let samples = crate::bounce::render(
                isolated,
                RATE,
                20_480,
                &Default::default(),
                &AtomicBool::new(false),
            )?
            .ok_or("Alchemist preview was cancelled")?;
            signal.extend(
                samples
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .skip(16_384)
                    .step_by(8)
                    .map(|f| (f[0] + f[1]) * 0.5),
            );
            let peak = signal.iter().fold(0.0_f32, |m, sample| m.max(sample.abs()));
            if peak < 1e-6 {
                return Err(format!("the Alchemist source {} is silent", i + 1));
            }
            signal.iter_mut().for_each(|v| *v /= peak);
        }
        let doc = p.tracks[t]
            .studio_inst
            .as_ref()
            .ok_or("missing Alchemist patch")?;
        let mut impulse = vec![0.0; 8192];
        prowave_engine::studio_instrument::alchemist_filter_impulse(
            studio_ui::value(doc, kind, 365).round() as usize,
            [85, 86, 87].map(|id| studio_ui::value(doc, kind, id)),
            RATE,
            &mut impulse,
        );
        let response = spectrum(&mut impulse, RATE, 97)?
            .into_iter()
            .map(|gain| 20.0 * gain.max(0.001).log10())
            .collect();
        studio_ui::set_capture_scopes(ctx, scopes, response);
    } else {
        s.bottom = Bottom::PianoRoll;
        s.piano.pitch_expression_for_capture();
    }
    s.studio_editor.open(&p.tracks[t]);
    select(s, p, t, 0);
    ctx.request_repaint();
    Ok(())
}

fn eq() -> Insert {
    let mut insert = Insert::new(FxKind::ChannelEq);
    for (p, value) in [
        (eq_idx::HPF_ON, 1.0),
        (eq_idx::HPF_FREQ, 48.0),
        (eq_idx::LOW_SHELF_GAIN, 4.8),
        (eq_idx::HIGH_SHELF_GAIN, 3.7),
        (eq_idx::CURVE, 2.0),
        (eq_idx::LOW_ATTEN, 2.6),
        (eq_idx::DYNAMIC, 4.0),
        (eq_idx::DYNAMIC_THRESHOLD, -28.0),
        (eq_idx::ANALYZER, 1.0),
    ] {
        insert.params[p] = value;
    }
    insert
}

fn effects(
    p: &mut Project,
    s: &mut UiState,
    ctx: &egui::Context,
    dir: &Path,
    bar: f64,
    scene: &mut Composition,
) -> Result<(), String> {
    let t = add_audio(
        p,
        dir,
        "Headland Drive",
        theme::TRACK_ROSE,
        bar,
        4.0,
        Part::Mix,
    )?;
    let mut board = Insert::new(FxKind::GuitarBoard);
    use prowave_engine::guitar_board::{CONFIG, ROUTE, STRIDE};
    for pedal in [1, 3, 5, 6, 7] {
        board.params[CONFIG + pedal * STRIDE + ROUTE] = 1.0;
    }
    p.tracks[t].inserts = vec![eq(), board];
    s.mixer.fx_window = Some((t, 0));
    scene.companion = Some((t, 1));
    let file = &p.tracks[t].regions[0]
        .audio
        .as_ref()
        .ok_or("missing effects fixture")?
        .file;
    let samples = file
        .read_stereo_up_to(0.3, |_, _| true)
        .map_err(|e| e.to_string())?
        .ok_or("cannot sample the EQ input")?;
    crate::fx_ui::set_capture_spectrum(ctx, &samples, RATE)?;
    select(s, p, t, 0);
    Ok(())
}

fn browser(p: &mut Project, s: &mut UiState, dir: &Path) -> Result<(), String> {
    use crate::user_loops::{LoopKind, ScaleKind, UserLoopEntry};

    let loops = crate::user_loops::user_loops_dir();
    let mut selected = None;
    for (i, (name, pack, category, key, bpm, part)) in [
        (
            "Brackish Pulse",
            "Estuary Percussion",
            "Percussion",
            "D",
            104.0,
            Part::Drums,
        ),
        (
            "Breakwater Echo",
            "Estuary Percussion",
            "Percussion",
            "A",
            104.0,
            Part::Drums,
        ),
        (
            "Copper Buoy",
            "Tideland Bass",
            "Bass",
            "F",
            116.0,
            Part::Bass,
        ),
        (
            "Deep Channel",
            "Tideland Bass",
            "Bass",
            "C",
            104.0,
            Part::Bass,
        ),
        (
            "Glass Horizon",
            "Shoreline Keys",
            "Keyboards",
            "D",
            92.0,
            Part::Keys,
        ),
        (
            "Harbor Lights",
            "Shoreline Keys",
            "Keyboards",
            "G",
            100.0,
            Part::Keys,
        ),
        (
            "Neap Tide",
            "Estuary Percussion",
            "Percussion",
            "E",
            116.0,
            Part::Drums,
        ),
        (
            "Still Inlet",
            "Shoreline Keys",
            "Keyboards",
            "A",
            92.0,
            Part::Keys,
        ),
    ]
    .into_iter()
    .enumerate()
    {
        let beats = if i % 3 == 0 { 16.0 } else { 8.0 };
        let file = make_audio(dir, name, part, f64::from(beats * 60.0 / bpm), bpm)?;
        let entry = UserLoopEntry {
            id: format!("estuary-{i}"),
            name: name.into(),
            loop_type: LoopKind::Loop,
            scale: ScaleKind::Minor,
            genre: "Electronic".into(),
            key: key.into(),
            tempo: bpm,
            descriptors: vec![category.into()],
            characters: vec![],
            length_beats: beats,
            notes: Vec::new(),
            source_audio: Some(file.path),
            slice_frames: vec![],
            pack: Some(pack.into()),
            apple_tags: None,
        };
        let path = crate::user_loops::save_user_loop(&entry)?;
        if selected.is_none() {
            selected = Some(path);
        }
    }
    s.browser
        .open_for_capture(p, loops, selected.ok_or("no loops were generated")?)?;
    s.show_library = true;
    s.tracks.bar_w = 48.0;
    Ok(())
}

fn stems(p: &mut Project, s: &mut UiState, dir: &Path) -> Result<(), String> {
    p.name = "Breakwater Study".into();
    let source = add_audio(
        p,
        dir,
        "Breakwater Study",
        theme::ACCENT_BLUE,
        0.0,
        8.0,
        Part::Mix,
    )?;
    for (name, color, part) in [
        ("Vocals", theme::TRACK_ROSE, Part::Voice),
        ("Drums", theme::ACCENT_AMBER, Part::Drums),
        ("Bass", theme::ACCENT_CYAN, Part::Bass),
        ("Other", theme::ACCENT_VIOLET, Part::Keys),
    ] {
        let t = add_audio(p, dir, name, color, 0.0, 8.0, part)?;
        p.tracks[t].mute = true;
    }
    s.tracks.bar_w = 64.0;
    s.tracks.row_h = 115.0;
    s.stem_splitter.open_dialog();
    select(s, p, source, 0);
    Ok(())
}

fn chords(p: &mut Project, s: &mut UiState) -> Result<(), String> {
    use crate::session_player::{SessionPlayerKind, SessionPlayerParams};
    p.name = "Breakwater Changes".into();
    p.chords = [
        "Dm9", "Bbmaj7", "Fmaj7", "Cadd9", "Gm7", "Dm7", "Em7b5", "A7",
    ]
    .into_iter()
    .enumerate()
    .map(|(i, name)| ChordBlock {
        start_beat: i as f64 * 8.0,
        len_beats: 8.0,
        name: name.into(),
    })
    .collect();
    for (kind, track_kind, name, color) in [
        (
            SessionPlayerKind::Drummer,
            TrackKind::Drummer,
            "Breakwater Drummer",
            theme::ACCENT_AMBER,
        ),
        (
            SessionPlayerKind::Bass,
            TrackKind::Instrument,
            "Undertow Bass",
            theme::TRACK_TEAL,
        ),
        (
            SessionPlayerKind::Keyboard,
            TrackKind::Instrument,
            "Tidepool Keys",
            theme::ACCENT_VIOLET,
        ),
    ] {
        let t = track(p, name, color, track_kind);
        let params = SessionPlayerParams {
            kind,
            follow_chords: true,
            complexity: 0.62,
            intensity: 0.73,
            fill_amount: 0.36,
            ..SessionPlayerParams::default()
        };
        p.sync_session_track(t, &params);
        for (i, part) in ["First Tide", "Low Water", "Undertow", "Daybreak"]
            .into_iter()
            .enumerate()
        {
            let r = p
                .add_session_region(t, params.clone(), 1.0 + 4.0 * i as f32)
                .ok_or("cannot create a Session Player region")?;
            p.tracks[t].regions[r].name = part.into();
        }
    }
    s.tracks.show_chords = true;
    s.tracks.bar_w = 79.0;
    s.bottom = Bottom::SessionPlayer;
    select(s, p, 0, 0);
    Ok(())
}

fn aria(
    p: &mut Project,
    s: &mut UiState,
    dir: &Path,
    scene: &mut Composition,
) -> Result<(), String> {
    p.name = "Salt on the Window".into();
    let t = add_audio(
        p,
        dir,
        "Tideglass Take",
        theme::TRACK_TEAL,
        0.0,
        3.0,
        Part::Melody,
    )?;
    let audio = p.tracks[t].regions[0]
        .audio
        .as_mut()
        .ok_or("missing vocal fixture")?;
    s.pitch_ed.analyze_for_capture(&audio.file)?;
    let mut flex =
        crate::flex_edit::FlexEdit::new(audio.file.clone(), prowave_engine::FlexMode::Monophonic);
    flex.markers =
        crate::flex_edit::markers_from([(0.0, 0.0), (1.50, 1.57), (3.0, 2.93), (6.0, 6.0)]);
    audio.flex = Some(flex);
    p.tracks[t].params.flex_enabled = true;
    p.tracks[t].params.flex_mode = Some(prowave_engine::FlexMode::Monophonic);
    scene.flex = Some((t, 0));
    let t = track(p, "Saltglass Voice", theme::TRACK_ROSE, TrackKind::Aria);
    let mut region = Region::new_midi("Salt on the Window", 1.0, 3.0);
    let mut part = crate::aria_voice::AriaPart::default();
    for (i, (word, pitch)) in [
        ("Salt", 64),
        ("on", 67),
        ("the", 69),
        ("win", 71),
        ("dow", 67),
        ("glows", 64),
        ("at", 62),
        ("dawn", 64),
    ]
    .into_iter()
    .enumerate()
    {
        let mut data = NoteData {
            vibrato: Vibrato {
                length: 64.0,
                depth: 39.0,
                period: 160.0,
                ..Vibrato::default()
            },
            ..NoteData::default()
        };
        data.curves[Parameter::PitchBend as usize] = [
            (0.0, -95.0),
            (0.19, 32.0),
            (0.52, 4.0),
            (0.86, 48.0),
            (1.0, -14.0),
        ]
        .map(|(at, value)| Point {
            at,
            value,
            shape: Shape::EaseInOut,
        })
        .into();
        region.notes.push(Note {
            start: 1.5 * i as f32,
            len: 1.28,
            pitch,
            vel: 89 + (i % 4) as u8 * 7,
            lyric: crate::lyrics::Lyric::new(word),
            aria_id: Some(part.insert_data(Arc::new(data))),
            ..Note::default()
        });
    }
    region.aria = Some(part);
    p.tracks[t].regions.push(region);
    select(s, p, t, 0);
    crate::aria_editor::route(p, s);
    s.aria_dock.stage_for_capture();
    s.tracks.show_flex = true;
    s.tracks.bar_w = 112.0;
    s.bottom = Bottom::Aria;
    Ok(())
}

fn loops(p: &mut Project, s: &mut UiState, dir: &Path) -> Result<(), String> {
    p.name = "Tideland Sessions".into();
    let audio = add_audio(
        p,
        dir,
        "Shore Breaks",
        theme::ACCENT_AMBER,
        0.0,
        2.0,
        Part::Drums,
    )?;
    let template = p.tracks[audio].regions.pop().ok_or("missing audio loop")?;
    let names = [
        "First Light",
        "Shoal",
        "Spring Tide",
        "Low Water",
        "Sea Glass",
        "Slack Tide",
        "Harbor",
        "Night Ferry",
    ];
    for (row, (name, color, root)) in [
        ("Shore Breaks", theme::ACCENT_AMBER, 36),
        ("Lantern Bass", theme::TRACK_TEAL, 36),
        ("Eddystone Keys", theme::ACCENT_VIOLET, 60),
        ("Ferry Bells", theme::ACCENT_CYAN, 72),
        ("Beacon Strings", theme::TRACK_ROSE, 62),
        ("Reed Bank", theme::TRACK_SAGE, 55),
    ]
    .into_iter()
    .enumerate()
    {
        let t = if row == 0 {
            audio
        } else {
            track(p, name, color, TrackKind::Instrument)
        };
        p.tracks[t].volume_db = -12.0;
        for (scene, base) in names.into_iter().enumerate() {
            let mut region = if row == 0 {
                template.clone()
            } else {
                let mut r = Region::new_midi(base, 1.0, 2.0);
                r.notes.extend((0..8).map(|beat| Note {
                    start: beat as f32,
                    len: 0.65,
                    pitch: root + [0, 7, 3, 12, 10, 7, 5, 3][(beat + scene) % 8],
                    vel: 75 + 6 * (beat % 4) as u8,
                    ..Note::default()
                }));
                r
            };
            region.name = base.into();
            region.params.color = Some(color);
            p.tracks[t]
                .live_cells
                .put(scene as u8, Some(Arc::new(region)));
        }
    }
    s.tracks.show_live_loops = true;
    s.tracks.live_loops_split = 900.0;
    s.tracks.row_h = 91.0;
    p.selected_track = 0;
    Ok(())
}

fn mixer(p: &mut Project, s: &mut UiState, ctx: &egui::Context, bar: f64) {
    p.surround.layout = prowave_engine::surround::Layout::Surround71;
    p.surround.offset = [-0.26, 0.41];
    let aux = p.ensure_aux_for_bus(1);
    p.tracks[aux].name = "Jetty Reflections".into();
    p.tracks[aux].color = theme::TRACK_TEAL;
    p.tracks[aux].inserts = vec![Insert::new(FxKind::Reverb)];
    let mut channel = 0;
    for (i, track) in p
        .tracks
        .iter_mut()
        .enumerate()
        .filter(|(i, t)| *i != aux && t.kind.has_regions())
    {
        if !track.inserts.iter().any(|f| f.kind == FxKind::ChannelEq) {
            track.inserts.insert(0, eq());
        }
        track.sends = vec![SendSlot {
            bus: Some(1),
            level: 0.23 + 0.045 * (i % 5) as f32,
            pre: false,
        }];
        track.surround_pan = Some([-0.72 + (i % 6) as f32 * 0.27, -0.52 + (i % 4) as f32 * 0.34]);
        track.auto.mode = AutoMode::Read;
        let start = ((bar - 7.0).max(0.0) * 4.0).floor();
        for (j, db) in [-8.0, -2.0, -5.0, -1.0, -7.0].into_iter().enumerate() {
            track.auto.set_point(
                AutoTarget::Volume,
                start + 12.0 * j as f64,
                db - (i % 3) as f32 * 1.4,
            );
        }
        channel = i;
    }
    s.auto.mode = true;
    s.show_mixer = true;
    s.mixer.show_slots = true;
    s.bottom = Bottom::Mixer;
    crate::mixer::capture_surround_panner(ctx);
    select(s, p, channel, 0);
}

fn alloy(p: &mut Project, s: &mut UiState, ctx: &egui::Context, dir: &Path) -> Result<(), String> {
    p.name = "Night Crossing".into();
    p.smpte_rate = SmpteRate::Fps23_976;
    p.smpte_start = [1, 4, 32, 0];
    let cues = [
        (0.0, "Lantern Room", theme::ACCENT_AMBER),
        (12.0, "The Breakwater", theme::ACCENT_CYAN),
        (24.0, "Ferry Crossing", theme::TRACK_ROSE),
        (36.0, "Fog Signal", theme::ACCENT_VIOLET),
        (48.0, "Shore Lights", theme::TRACK_TEAL),
    ];
    let mut editorial = p.clone();
    editorial
        .markers
        .extend(cues.map(|(beat, name, color)| Marker {
            beat,
            name: name.into(),
            color,
        }));
    let file = dir.join("night-crossing.otio");
    crate::otio::write(&file, &crate::otio::from_project(&editorial, false)?)?;
    crate::otio::read(&file, false)?.apply(p, ctx, false)?;
    for (name, color, start, bars, part) in [
        (
            "Lantern Room Score",
            theme::ACCENT_VIOLET,
            0.0,
            6.0,
            Part::Keys,
        ),
        (
            "Breakwater Ambience",
            theme::TRACK_TEAL,
            3.0,
            9.0,
            Part::Bass,
        ),
        ("Ferry Crossing Cue", theme::TRACK_ROSE, 6.0, 7.0, Part::Mix),
        (
            "Shore Lights Reprise",
            theme::ACCENT_CYAN,
            9.0,
            6.0,
            Part::Keys,
        ),
    ] {
        add_audio(p, dir, name, color, start, bars, part)?;
    }
    p.position_beats = 24.4;
    s.lcd_smpte = true;
    s.lcd_mode = crate::project_settings::LcdMode::BeatsAndTime;
    s.tracks.show_markers = true;
    s.tracks.show_tempo = true;
    s.tracks.bar_w = 84.0;
    s.tracks.row_h = 75.0;
    s.show_mixer = true;
    select(s, p, 2, 0);
    menus::apply("Alloy Sync", p, s);
    Ok(())
}

pub(super) fn master(sync: &mut EngineSync, p: &mut Project, s: &UiState) -> Result<(), String> {
    let (_, slot) = s.mixer.fx_window.ok_or("no mastering insert slot")?;
    let mut mix = vec![0.0; RATE as usize * 2 * 3];
    for block in mix.chunks_mut(1024) {
        sync.engine
            .render_offline(block)
            .map_err(|e| e.to_string())?;
    }
    let insert = &mut p.master_inserts[slot];
    let analysis =
        master_assist::analyze(&mix, RATE as f32, None, insert.params[3] * 0.01, || false)
            .ok_or("the mastering fixture produced no signal")?;
    insert.params[master_assist::BAND_START..][..analysis.eq.len()].copy_from_slice(&analysis.eq);
    insert.params[master_assist::LEVEL] = analysis.lufs;
    insert.params[master_assist::WIDTH] = analysis.width_percent;
    sync.sync(p);
    Ok(())
}
