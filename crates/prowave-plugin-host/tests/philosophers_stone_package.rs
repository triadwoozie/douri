use prowave_plugin_host::{load, scan_file, Format, MidiEvent, NoteExpressionKind, PluginCategory};
use std::path::PathBuf;

#[test]
#[ignore = "requires the artifacts built by cargo xtask package-philosophers-stone"]
fn discovers_and_renders_the_packaged_instrument_in_both_formats() {
    let dir = PathBuf::from(
        std::env::var_os("DOURI_PHILOSOPHERS_STONE_PACKAGE").expect("package directory"),
    );
    let mut rendered = Vec::new();
    for (format, name) in [
        (Format::Clap, "Philosopher's Stone.clap"),
        (Format::Vst3, "Philosopher's Stone.vst3"),
    ] {
        let plugins = scan_file(format, &dir.join(name)).expect("scan packaged instrument");
        assert_eq!(plugins.len(), 1, "{name}");
        let plugin = &plugins[0];
        assert_eq!(plugin.name, "Philosopher's Stone");
        assert_eq!(plugin.category, PluginCategory::Instrument);
        let instance = load(plugin, 48_000.0, 256).expect("load packaged instrument");
        assert!(!instance.params().is_empty(), "{name}: no parameters");
        let mut processor = instance.processor();
        let mut left = [0.0; 256];
        let mut right = [0.0; 256];
        processor.process(&mut left, &mut right);
        assert!(left.iter().chain(&right).all(|x| x.abs() < 1e-7), "{name}");

        processor.process_events(
            &mut left,
            &mut right,
            &[MidiEvent::NoteOn {
                time: 32,
                channel: 0,
                note: 69,
                velocity: 112,
            }],
        );
        assert!(left[..32]
            .iter()
            .chain(&right[..32])
            .all(|x| x.abs() < 1e-7));
        let mut waveform = left.to_vec();
        for _ in 0..15 {
            left.fill(0.0);
            right.fill(0.0);
            processor.process(&mut left, &mut right);
            assert!(left.iter().chain(&right).all(|x| x.is_finite()), "{name}");
            waveform.extend_from_slice(&left);
        }
        assert!(waveform.iter().any(|x| x.abs() > 0.001), "{name} is silent");
        rendered.push(waveform);

        let mut off = vec![MidiEvent::NoteOff {
            time: 128,
            channel: 0,
            note: 69,
            velocity: 64,
        }];
        if format == Format::Clap {
            off.insert(
                0,
                MidiEvent::NoteExpression {
                    time: 0,
                    channel: 0,
                    note: 69,
                    kind: NoteExpressionKind::Tuning,
                    value: 200,
                },
            );
        }
        processor.process_events(&mut left, &mut right, &off);
        for _ in 0..1500 {
            left.fill(0.0);
            right.fill(0.0);
            processor.process(&mut left, &mut right);
        }
        let tail = left
            .iter()
            .chain(&right)
            .map(|x| x.abs())
            .fold(0.0, f32::max);
        assert!(
            tail < 1e-6,
            "{name}: note did not release after 8 s ({tail})"
        );
    }
    let delta = rendered[0]
        .iter()
        .zip(&rendered[1])
        .map(|(&l, &r)| (l - r).abs())
        .fold(0.0, f32::max);
    assert!(
        delta < 1e-5,
        "CLAP and VST3 render different audio ({delta})"
    );
}
