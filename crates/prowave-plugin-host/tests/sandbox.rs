//! A plug-in in a process of its own: the same answers as in-process, and a plug-in that
//! crashes or hangs while playing costs its slot, not the host.
#![cfg(unix)]

use prowave_plugin_host::{load_sandboxed, scan_file, Format, Instance, SongPosition};
use std::path::Path;
use std::time::{Duration, Instant};

/// The fixture in its own process, or `None` when the build had no C compiler.
fn fixture() -> Option<Instance> {
    let path = option_env!("CLAP_FIXTURE")?;
    let info = scan_file(Format::Clap, Path::new(path))
        .expect("scan")
        .remove(0);
    let program = Path::new(env!("CARGO_BIN_EXE_prowave-plugin-host"));
    Some(load_sandboxed(&info, 48_000.0, 64, program).expect("the process starts"))
}

/// Waits until `done` is true (the other process answers within a few ticks).
fn eventually(what: &str, mut done: impl FnMut() -> bool) {
    let until = Instant::now() + Duration::from_secs(5);
    while !done() {
        assert!(Instant::now() < until, "never happened: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_plug_in_in_its_own_process_answers_like_one_in_ours() {
    let Some(instance) = fixture() else {
        return;
    };
    assert_eq!(instance.params().len(), 4);
    assert_eq!(instance.params()[0].name, "Gain");
    assert_eq!(instance.param(0), 0.5);
    assert_eq!(instance.param_text(0), "loud");
    assert_eq!(instance.latency_samples(), 7);
    assert!(!instance.crashed());

    let mut processor = instance.processor();
    let (mut left, mut right) = ([0.5f32; 64], [-0.25f32; 64]);
    processor.process(&mut left, &mut right);
    assert_eq!((left[0], right[63]), (0.5, -0.25), "the default gain is 1");

    // A move on the main thread crosses the pipe, then the plug-in's own queue.
    instance.set_param(0, 0.25);
    assert_eq!(instance.param(0), 0.25);
    eventually("the gain is heard", || {
        let (mut l, mut r) = ([1.0f32; 64], [1.0f32; 64]);
        processor.process(&mut l, &mut r);
        l[0] == 0.5
    });
    assert_eq!(instance.param_text(0), "quiet");

    // Automation on the audio thread crosses in the shared memory with the block.
    processor.set_param_norm(0, 1.0);
    let (mut l, mut r) = ([0.5f32; 16], [0.5f32; 16]);
    processor.process(&mut l, &mut r);
    assert_eq!((l[0], r[15]), (1.0, 1.0));
    // ...and the plug-in's process reports the move back.
    eventually("the automated position is known", || {
        instance.param(0) == 1.0
    });
}

#[test]
fn state_crosses_the_process_boundary() {
    let (Some(a), Some(b)) = (fixture(), fixture()) else {
        return;
    };
    a.set_param(0, 0.75);
    let mut processor = a.processor();
    eventually("the move reached the plug-in", || {
        let (mut l, mut r) = ([1.0f32; 64], [1.0f32; 64]);
        processor.process(&mut l, &mut r);
        l[0] == 1.5
    });
    let state = a.save_state().expect("the plug-in has a state");
    assert_eq!(state, 1.5f64.to_ne_bytes());
    assert!(b.load_state(&state));
    eventually("the loaded position is known", || b.param(0) == 0.75);
    assert!(!b.load_state(&[1, 2, 3]), "a short state is refused");
}

#[test]
fn ladspa_discovery_and_legacy_descriptor_ids_use_the_same_isolated_stereo_processor() {
    let Some(path) = prowave_ladspa::test_fixture_path() else {
        return;
    };
    let path = Path::new(path);
    assert!(
        prowave_plugin_host::installed_in(path.parent().unwrap(), Format::Ladspa)
            .iter()
            .any(|p| p == path)
    );
    let mut info = scan_file(Format::Ladspa, path)
        .expect("scan LADSPA fixture")
        .into_iter()
        .find(|info| info.name == "Test Gain")
        .expect("gain descriptor");
    assert_eq!(info.id, "1234567:gain");
    let program = Path::new(env!("CARGO_BIN_EXE_prowave-plugin-host"));
    assert!(matches!(
        load_sandboxed(
            &info,
            48_000.0,
            64,
            &program.with_file_name("no-host-binary")
        ),
        Err(prowave_plugin_host::Error::Process(_))
    ));
    for id in [info.id.clone(), prowave_plugin_host::ladspa_id(0, "gain")] {
        info.id = id;
        let plugin = load_sandboxed(&info, 48_000.0, 64, program).expect("isolated LADSPA");
        assert_eq!(plugin.latency_samples(), 64);
        assert_eq!(plugin.params()[0].name, "Gain");
        let mut process = plugin.processor();
        process.set_offline(true);
        process.set_param_norm(0, 0.5);
        let (mut l, mut r) = ([0.5; 64], [-0.25; 64]);
        process.process(&mut l, &mut r);
        assert_eq!((l, r), ([0.0; 64], [0.0; 64]));
        process.process(&mut l, &mut r);
        assert_eq!((l, r), ([0.25; 64], [-0.125; 64]));
    }
}

#[test]
fn a_plug_in_that_crashes_while_playing_leaves_the_sound_dry() {
    let Some(instance) = fixture() else {
        return;
    };
    let mut processor = instance.processor();
    instance.set_param(0, 0.0);
    eventually("the plug-in is silencing the sound", || {
        let (mut l, mut r) = ([1.0f32; 64], [1.0f32; 64]);
        processor.process(&mut l, &mut r);
        l[0] == 0.0
    });
    // "Crash" past half: the plug-in calls abort() in its process callback.
    processor.set_param_norm(1, 1.0);
    let (mut l, mut r) = ([0.5f32; 64], [0.25f32; 64]);
    processor.process(&mut l, &mut r);
    eventually("the crash is noticed", || instance.crashed());
    let (mut l, mut r) = ([0.5f32; 64], [0.25f32; 64]);
    let started = Instant::now();
    processor.process(&mut l, &mut r);
    assert!(
        started.elapsed() < Duration::from_millis(5),
        "no waiting on a dead process"
    );
    assert_eq!(
        (l[0], r[63]),
        (0.5, 0.25),
        "the sound passes through the slot"
    );
    // The main-thread side answers at once too, with nothing.
    assert_eq!(instance.save_state(), None);
    assert!(!instance.has_editor());
}

#[test]
fn a_plug_in_that_hangs_costs_one_late_block() {
    let Some(instance) = fixture() else {
        return;
    };
    let mut processor = instance.processor();
    let (mut l, mut r) = ([0.5f32; 64], [0.5f32; 64]);
    processor.process(&mut l, &mut r);
    // "Hang" past half: the plug-in never returns from its process callback.
    processor.set_param_norm(2, 1.0);
    let started = Instant::now();
    processor.process(&mut l, &mut r);
    let late = started.elapsed();
    assert!(
        late < Duration::from_millis(500),
        "the wait is bounded ({late:?})"
    );
    assert_eq!(l[0], 0.5, "the late block passes dry");
    for _ in 0..100 {
        let started = Instant::now();
        processor.process(&mut l, &mut r);
        assert!(
            started.elapsed() < Duration::from_millis(5),
            "no more waiting"
        );
        assert_eq!((l[0], r[0]), (0.5, 0.5));
    }
    assert!(!instance.crashed(), "it is stuck, not gone");
    // Dropping the instance ends the stuck process.
}

#[test]
fn pitchnet_editor_window_opens_and_renders() {
    let Some(home) = std::env::var_os("HOME") else {
        return;
    };
    if std::env::var_os("DISPLAY").is_none() {
        return;
    }
    let vst3 = std::path::PathBuf::from(home).join(".vst3/PitchNet.vst3");
    if !vst3.exists() {
        return;
    }
    let info = scan_file(Format::Vst3, &vst3)
        .expect("scan PitchNet.vst3")
        .remove(0);
    let program = Path::new(env!("CARGO_BIN_EXE_prowave-plugin-host"));
    let instance = load_sandboxed(&info, 48_000.0, 512, program).expect("PitchNet starts");
    assert!(instance.has_editor(), "PitchNet should report has_editor");
    instance.open_editor("PitchNet", false);
    eventually("PitchNet editor opens", || instance.editor_open());
    std::thread::sleep(Duration::from_millis(1500));
    if let Some(dir) = std::env::var_os("PROWAVE_UI_PNG_DIR") {
        let out = std::path::PathBuf::from(dir).join("shot_pitchnet_vst3.png");
        let _ = std::process::Command::new("import")
            .args(["-window", "PitchNet", out.to_string_lossy().as_ref()])
            .status();
    }
    assert!(!instance.crashed(), "PitchNet crashed while editor open");
    instance.close_editor();
}

#[test]
fn the_song_position_crosses_the_process_boundary() {
    let Some(instance) = fixture() else {
        return;
    };
    // "Probe" makes the plug-in write the transport it was given into its output.
    instance.set_param(3, 1.0);
    let mut processor = instance.processor();
    let position = SongPosition {
        playing: true,
        recording: false,
        beat: 12.5,
        seconds: 6.25,
        tempo: 120.0,
        sig_num: 3,
        sig_den: 4,
        bar_start: 12.0,
        bar_number: 4,
        cycle: Some((8.0, 16.0)),
    };
    processor.set_position(&position);
    eventually("the plug-in is told where the song is", || {
        let (mut l, mut r) = ([0.0f32; 64], [0.0f32; 64]);
        processor.process(&mut l, &mut r);
        // tempo, beats, seconds, signature, bar, bar start, loop.
        l[0] == 120.0
            && l[1] == 12.5
            && l[2] == 6.25
            && (l[3], l[4]) == (3.0, 4.0)
            && (l[5], l[6]) == (4.0, 12.0)
            && (l[8], l[9]) == (8.0, 16.0)
            && (l[7] as u32 & 16) != 0
    });
}
