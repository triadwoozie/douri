//! LV2 load/process smoke test for plug-ins installed on this machine.
//! Run with `cargo test -p prowave-plugin-host --test lv2_load -- --ignored --nocapture`;
//! `PROWAVE_TEST_PLUGINS` narrows the bundles scanned to those whose path contains it.
//! `PROWAVE_TEST_PLUGIN_NAME` is a comma-separated list of name fragments, limiting which
//! plug-ins are loaded. `PROWAVE_TEST_LIMIT` caps how many plug-ins are processed

#![cfg(target_os = "linux")]

use prowave_plugin_host::{installed, load_sandboxed, scan_file, Error, Format};
use std::path::Path;

fn program() -> &'static Path {
    Path::new(env!("CARGO_BIN_EXE_prowave-plugin-host"))
}

#[cfg(not(feature = "lv2"))]
#[test]
fn lv2_disabled_build_has_no_runtime_discovery() {
    assert!(!Format::Lv2.available());
    assert!(installed(Format::Lv2).is_empty());
    assert!(matches!(
        scan_file(Format::Lv2, Path::new(".")),
        Err(Error::Unsupported)
    ));
}

#[cfg(feature = "lv2")]
fn fixture() -> Option<prowave_plugin_host::PluginInfo> {
    if !Format::Lv2.available() {
        eprintln!("LV2 fixture skipped: no Lilv runtime");
        return None;
    }
    let bundle = Path::new(option_env!("LV2_FIXTURE")?);
    assert!(
        prowave_plugin_host::installed_in(bundle.parent().unwrap(), Format::Lv2)
            .iter()
            .any(|p| p == bundle)
    );
    let found = scan_file(Format::Lv2, bundle).expect("scan fixture");
    assert_eq!(found.len(), 1);
    let info = found.into_iter().next().unwrap();
    assert_eq!(info.path, bundle);
    assert_eq!(info.id, "urn:douri:test:lv2-gain");
    assert_eq!(info.vendor, "Fixture Vendor");
    Some(info)
}

#[cfg(feature = "lv2")]
#[test]
fn lv2_bundle_metadata_state_and_stereo_audio_cross_the_process_boundary() {
    let Some(info) = fixture() else { return };
    let plugin = load_sandboxed(&info, 48_000.0, 64, program()).expect("start LV2 worker");
    assert_eq!(plugin.latency_samples(), 67);
    let [gain] = plugin.params() else {
        panic!("only the control input is editable")
    };
    assert_eq!((gain.name.as_str(), gain.default), ("Gain", 0.25));

    let mut process = plugin.processor();
    process.set_offline(true);
    process.set_param_norm(0, 0.75);

    // The pipeline delays by the configured 64 samples, not the size of a particular call.
    let (mut l, mut r) = ([0.5; 17], [-0.25; 17]);
    process.process(&mut l, &mut r);
    assert_eq!((l, r), ([0.0; 17], [0.0; 17]));
    let (mut l, mut r) = ([0.5; 47], [-0.25; 47]);
    process.process(&mut l, &mut r);
    assert_eq!((l, r), ([0.0; 47], [0.0; 47]));
    let (mut l, mut r) = ([0.0; 64], [0.0; 64]);
    process.process(&mut l, &mut r);
    assert_eq!((l, r), ([1.5; 64], [-0.75; 64]));

    let restored = load_sandboxed(&info, 48_000.0, 64, program()).expect("start second worker");
    let state = plugin.save_state().expect("the parameter state is saved");
    assert!(restored.load_state(&state));
    assert_eq!(restored.param(0), 0.75);
    assert!(!restored.load_state(&state[..5]));
    assert_eq!(restored.param(0), 0.75);
}

#[cfg(feature = "lv2")]
#[test]
fn lv2_keeps_delayed_dry_audio_without_waiting_for_a_late_and_crashing_worker() {
    use std::time::{Duration, Instant};
    let Some(info) = fixture() else { return };
    let plugin = load_sandboxed(&info, 48_000.0, 64, program()).expect("start LV2 worker");
    let mut process = plugin.processor();
    let (mut l, mut r) = ([1234.0; 64], [-0.25; 64]);
    let start = Instant::now();
    process.process(&mut l, &mut r);
    assert_eq!((l, r), ([0.0; 64], [0.0; 64]));
    process.process(&mut l, &mut r);
    assert!(start.elapsed() < Duration::from_millis(35));
    assert_eq!((l, r), ([1234.0; 64], [-0.25; 64]));
    let deadline = Instant::now() + Duration::from_secs(5);
    while !plugin.crashed() {
        assert!(Instant::now() < deadline, "child exit should be noticed");
        std::thread::sleep(Duration::from_millis(5));
    }
    process.reset();
    let (mut l, mut r) = ([0.5; 64], [0.25; 64]);
    process.process(&mut l, &mut r);
    assert_eq!((l, r), ([0.0; 64], [0.0; 64]));
    process.process(&mut l, &mut r);
    assert_eq!((l, r), ([0.5; 64], [0.25; 64]));
}

#[test]
#[ignore = "needs LV2 plug-ins installed on this machine"]
fn lv2_plugins_load_and_process() {
    let only = std::env::var("PROWAVE_TEST_PLUGINS").unwrap_or_default();
    let names: Vec<String> = std::env::var("PROWAVE_TEST_PLUGIN_NAME")
        .unwrap_or_default()
        .split(',')
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect();
    let limit = std::env::var("PROWAVE_TEST_LIMIT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(usize::MAX);
    let mut tested = 0;
    'outer: for path in installed(Format::Lv2) {
        if tested >= limit {
            break;
        }
        if !path.to_string_lossy().contains(&only) {
            continue;
        }
        let found = match scan_file(Format::Lv2, &path) {
            Ok(found) => found,
            Err(error) => {
                println!("{}: {error}", path.display());
                continue;
            }
        };
        for info in found {
            if !names.is_empty() && !names.iter().any(|n| info.name.contains(n)) {
                continue;
            }
            let instance = match load_sandboxed(&info, 48_000.0, 64, program()) {
                Ok(instance) => instance,
                // Instruments and MIDI effects have no audio input, so they are not effects this
                // host's audio-path test can drive.
                Err(Error::NotAnEffect) => {
                    println!("SKIP (not an audio effect): {}", info.name);
                    continue;
                }
                Err(error) => panic!("{} ({}): {error}", info.name, path.display()),
            };
            let mut processor = instance.processor();
            processor.set_offline(true);
            for block in 0..128 {
                let mut left = [0.0f32; 64];
                let mut right = [0.0f32; 64];
                for (i, (l, r)) in left.iter_mut().zip(right.iter_mut()).enumerate() {
                    let t = (block * 64 + i) as f32 / 48_000.0;
                    *l = 0.25 * (t * 440.0 * std::f32::consts::TAU).sin();
                    *r = *l;
                }
                processor.process(&mut left, &mut right);
                assert!(
                    left.iter().chain(&right).all(|s| s.is_finite()),
                    "{} produced non-finite samples in block {block}: left={left:?} right={right:?}",
                    info.name
                );
            }
            println!("LV2 OK: {} ({} params)", info.name, instance.params().len());
            tested += 1;
            if tested >= limit {
                break 'outer;
            }
        }
    }
    if tested == 0 {
        println!("No installed LV2 plug-in matched {only:?}");
    }
}
