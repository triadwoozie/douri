//! Library patch → engine sound. Each Library category has a base synth sound (bass, pluck,
//! electric piano, strings, pad, organ, drum kit...), and every patch name adds a small, stable
//! variation (brightness, detune, attack, release) so patches in one category sound different.
//!
//! The built-in engine has a two-oscillator subtractive voice and an additive drawbar organ,
//! so these are approximations of the instrument families, not sampled instruments.
use crate::model::Track;
use crate::track_icons::{icon_kind, IconKind};
use prowave_engine::{Kit, SynthPatch, VoiceKind, Wave};

fn hash(s: &str) -> u32 {
    s.bytes().fold(0x811C_9DC5u32, |h, b| {
        (h ^ b as u32).wrapping_mul(0x0100_0193)
    })
}

/// Stable pseudo-random value in -1..1 for (hash, salt).
fn jitter(h: u32, salt: u32) -> f32 {
    let x = (h ^ salt.wrapping_mul(0x9E37_79B1)).wrapping_mul(2_654_435_761);
    ((x >> 8) as f32 / (1u32 << 24) as f32) * 2.0 - 1.0
}

fn vary(mut p: SynthPatch, h: u32) -> SynthPatch {
    if p.kit != Kit::None || p.voice == VoiceKind::DrawbarOrgan {
        return p;
    }
    if p.cutoff < 19_000.0 {
        p.cutoff *= 2f32.powf(0.5 * jitter(h, 1));
    }
    p.detune_b += 4.0 * jitter(h, 2);
    p.attack = (p.attack * (1.0 + 0.25 * jitter(h, 3))).max(0.001);
    p.release = (p.release * (1.0 + 0.25 * jitter(h, 4))).max(0.01);
    p.resonance = (p.resonance + 0.06 * jitter(h, 5)).clamp(0.0, 0.9);
    p
}

fn base() -> SynthPatch {
    SynthPatch::default()
}

fn bass() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.8,
        wave_b: Wave::Square,
        level_b: 0.5,
        semi_b: -12.0,
        cutoff: 650.0,
        resonance: 0.25,
        filter_env: 0.55,
        attack: 0.004,
        decay: 0.25,
        sustain: 0.55,
        release: 0.12,
        gain: 1.15,
        ..base()
    }
}

fn pluck() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.7,
        wave_b: Wave::Triangle,
        level_b: 0.5,
        semi_b: 12.0,
        detune_b: 6.0,
        cutoff: 2600.0,
        resonance: 0.1,
        filter_env: 0.9,
        attack: 0.002,
        decay: 0.35,
        sustain: 0.12,
        release: 0.25,
        ..base()
    }
}

fn electric_piano() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Sine,
        level_a: 1.0,
        wave_b: Wave::Sine,
        level_b: 0.35,
        semi_b: 12.0,
        attack: 0.003,
        decay: 0.9,
        sustain: 0.3,
        release: 0.3,
        ..base()
    }
}

fn mallet() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Sine,
        level_a: 1.0,
        wave_b: Wave::Sine,
        level_b: 0.5,
        semi_b: 19.0,
        attack: 0.002,
        decay: 0.6,
        sustain: 0.0,
        release: 0.5,
        ..base()
    }
}

fn strings() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.6,
        wave_b: Wave::Saw,
        level_b: 0.6,
        semi_b: 0.0,
        detune_b: 9.0,
        cutoff: 2200.0,
        resonance: 0.1,
        filter_env: 0.3,
        attack: 0.28,
        decay: 0.4,
        sustain: 0.85,
        release: 0.5,
        vibrato_hz: 5.2,
        vibrato_cents: 7.0,
        ..base()
    }
}

fn horns() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.7,
        wave_b: Wave::Square,
        level_b: 0.4,
        semi_b: 0.0,
        detune_b: 4.0,
        cutoff: 1500.0,
        resonance: 0.1,
        filter_env: 0.8,
        attack: 0.07,
        decay: 0.2,
        sustain: 0.8,
        release: 0.18,
        ..base()
    }
}

fn piano() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.55,
        wave_b: Wave::Triangle,
        level_b: 0.45,
        semi_b: 12.0,
        detune_b: 2.0,
        cutoff: 3800.0,
        filter_env: 0.7,
        attack: 0.002,
        decay: 1.2,
        sustain: 0.22,
        release: 0.3,
        ..base()
    }
}

fn pulse_sampler() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Square,
        level_a: 0.7,
        pulse_width: 0.3,
        wave_b: Wave::Triangle,
        level_b: 0.4,
        semi_b: 12.0,
        cutoff: 4000.0,
        filter_env: 0.6,
        attack: 0.002,
        decay: 0.2,
        sustain: 0.3,
        release: 0.12,
        ..base()
    }
}

fn supersaw_pad() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.55,
        wave_b: Wave::Saw,
        level_b: 0.55,
        semi_b: 0.0,
        detune_b: 14.0,
        cutoff: 2800.0,
        resonance: 0.2,
        filter_env: 0.35,
        attack: 0.25,
        decay: 0.5,
        sustain: 0.8,
        release: 0.7,
        ..base()
    }
}

fn synth_lead() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.8,
        wave_b: Wave::Saw,
        level_b: 0.7,
        semi_b: 0.0,
        detune_b: 12.0,
        cutoff: 5000.0,
        resonance: 0.25,
        filter_env: 0.4,
        attack: 0.005,
        decay: 0.15,
        sustain: 0.8,
        release: 0.15,
        vibrato_hz: 5.5,
        vibrato_cents: 10.0,
        ..base()
    }
}

fn arp_pluck() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.7,
        wave_b: Wave::Square,
        level_b: 0.3,
        semi_b: 12.0,
        cutoff: 3200.0,
        resonance: 0.3,
        filter_env: 0.9,
        attack: 0.002,
        decay: 0.18,
        sustain: 0.0,
        release: 0.12,
        ..base()
    }
}

fn organ() -> SynthPatch {
    SynthPatch {
        voice: VoiceKind::DrawbarOrgan,
        // 888 000 000: the lower three drawbars, a full but clear B3 registration.
        drawbars: [8, 8, 8, 0, 0, 0, 0, 0, 0],
        percussion: 3,
        percussion_decay: 0.5,
        percussion_level: 0.4,
        key_click: 0.25,
        leslie: 1,
        leslie_depth: 0.5,
        attack: 0.004,
        decay: 0.0,
        sustain: 1.0,
        release: 0.06,
        ..base()
    }
}

fn clav() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Square,
        level_a: 0.8,
        pulse_width: 0.22,
        wave_b: Wave::Saw,
        level_b: 0.4,
        semi_b: 12.0,
        cutoff: 2400.0,
        resonance: 0.3,
        filter_env: 1.0,
        attack: 0.001,
        decay: 0.18,
        sustain: 0.15,
        release: 0.08,
        ..base()
    }
}

fn mellotron() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.5,
        wave_b: Wave::Triangle,
        level_b: 0.6,
        semi_b: 0.0,
        detune_b: 8.0,
        cutoff: 1900.0,
        attack: 0.09,
        decay: 0.5,
        sustain: 0.9,
        release: 0.35,
        vibrato_hz: 4.8,
        vibrato_cents: 5.0,
        ..base()
    }
}

fn cinematic() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Saw,
        level_a: 0.5,
        wave_b: Wave::Saw,
        level_b: 0.5,
        semi_b: 7.0,
        detune_b: 15.0,
        cutoff: 1600.0,
        resonance: 0.15,
        filter_env: 0.5,
        attack: 0.9,
        decay: 1.0,
        sustain: 0.8,
        release: 1.4,
        ..base()
    }
}

fn legacy() -> SynthPatch {
    SynthPatch {
        wave_a: Wave::Square,
        level_a: 0.6,
        pulse_width: 0.4,
        wave_b: Wave::Saw,
        level_b: 0.5,
        semi_b: 0.0,
        detune_b: 7.0,
        cutoff: 2200.0,
        resonance: 0.3,
        filter_env: 0.6,
        attack: 0.01,
        decay: 0.3,
        sustain: 0.6,
        release: 0.25,
        ..base()
    }
}

fn kit(kind: Kit) -> SynthPatch {
    SynthPatch {
        kit: kind,
        ..base()
    }
}

fn piano_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = piano();
    if n.contains("felt") || n.contains("intimate") || n.contains("mellow") {
        p.cutoff = 2200.0;
        p.filter_env = 0.45;
        p.attack = 0.005;
        p.decay = 1.0;
    } else if n.contains("bright") || n.contains("pop") || n.contains("rock") {
        p.cutoff = 5500.0;
        p.filter_env = 0.85;
        p.level_b = 0.55;
        p.detune_b = 3.5;
    } else if n.contains("honky") {
        p.detune_b = 14.0;
        p.cutoff = 4500.0;
        p.level_b = 0.6;
    }
    p
}

fn electric_piano_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = electric_piano();
    if n.contains("reed") || n.contains("wurlitzer") {
        p.wave_a = Wave::Square;
        p.pulse_width = 0.35;
        p.level_a = 0.65;
        p.wave_b = Wave::Triangle;
        p.level_b = 0.45;
        p.cutoff = 2800.0;
        p.resonance = 0.2;
    } else if n.contains("bright") || n.contains("glassy") || n.contains("tine") {
        p.wave_b = Wave::Sine;
        p.semi_b = 24.0;
        p.level_b = 0.4;
        p.cutoff = 4800.0;
    } else if n.contains("dark") || n.contains("velvet") {
        p.cutoff = 1800.0;
        p.decay = 1.2;
    } else if n.contains("tremolo") || n.contains("suitcase") || n.contains("phased") {
        p.vibrato_hz = 5.0;
        p.vibrato_cents = 6.0;
    }
    p
}

fn mallet_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = mallet();
    if n.contains("marimba") || n.contains("xylophone") {
        p.wave_b = Wave::Triangle;
        p.semi_b = 12.0;
        p.decay = 0.38;
        p.release = 0.25;
        p.cutoff = 3200.0;
    } else if n.contains("glockenspiel") || n.contains("toy") || n.contains("music box") {
        p.semi_b = 24.0;
        p.cutoff = 7500.0;
        p.decay = 0.85;
        p.release = 0.7;
    } else if n.contains("vibraphone") {
        p.vibrato_hz = 5.2;
        p.vibrato_cents = 9.0;
        p.decay = 1.1;
        p.release = 0.8;
    }
    p
}

fn bass_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = bass();
    if n.contains("sub") {
        p.wave_a = Wave::Sine;
        p.wave_b = Wave::Square;
        p.level_a = 1.0;
        p.level_b = 0.25;
        p.cutoff = 320.0;
        p.filter_env = 0.2;
    } else if n.contains("slap") {
        p.wave_a = Wave::Saw;
        p.wave_b = Wave::Square;
        p.cutoff = 1800.0;
        p.filter_env = 1.1;
        p.resonance = 0.35;
        p.attack = 0.001;
    } else if n.contains("upright") || n.contains("round") {
        p.wave_a = Wave::Triangle;
        p.wave_b = Wave::Saw;
        p.level_a = 0.8;
        p.level_b = 0.3;
        p.cutoff = 550.0;
        p.resonance = 0.15;
    } else if n.contains("picked") || n.contains("rock") {
        p.cutoff = 1200.0;
        p.resonance = 0.3;
        p.filter_env = 0.7;
    } else if n.contains("fretless") {
        p.vibrato_hz = 4.8;
        p.vibrato_cents = 7.0;
        p.attack = 0.015;
    }
    p
}

fn strings_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = strings();
    if n.contains("pizzicato") || n.contains("spiccato") {
        p.attack = 0.002;
        p.decay = 0.25;
        p.sustain = 0.0;
        p.release = 0.15;
        p.cutoff = 3400.0;
        p.filter_env = 0.8;
        p.vibrato_cents = 0.0;
    } else if n.contains("cello") || n.contains("bass") {
        p.semi_b = -12.0;
        p.cutoff = 1600.0;
        p.attack = 0.18;
    } else if n.contains("chamber") || n.contains("quartet") {
        p.detune_b = 6.0;
        p.cutoff = 2600.0;
    }
    p
}

fn horns_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = horns();
    if n.contains("fanfare") || n.contains("stabs") || n.contains("brass section") {
        p.attack = 0.02;
        p.cutoff = 2600.0;
        p.filter_env = 1.0;
        p.decay = 0.25;
    } else if n.contains("flugelhorn") || n.contains("french horn") || n.contains("swell") {
        p.attack = 0.16;
        p.cutoff = 1200.0;
        p.filter_env = 0.4;
    } else if n.contains("sax") {
        p.wave_b = Wave::Saw;
        p.cutoff = 1800.0;
        p.vibrato_hz = 5.2;
        p.vibrato_cents = 8.0;
    } else if n.contains("trombone") {
        p.semi_b = -12.0;
        p.cutoff = 1400.0;
    }
    p
}

fn organ_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = organ();
    if n.contains("rock") {
        p.drawbars = [8, 8, 8, 8, 8, 8, 8, 8, 8];
        p.key_click = 0.4;
        p.leslie = 2;
    } else if n.contains("gospel") {
        p.drawbars = [8, 8, 8, 8, 0, 0, 0, 0, 8];
        p.percussion = 2;
        p.percussion_level = 0.5;
    } else if n.contains("ballad") || n.contains("soft") {
        p.drawbars = [0, 0, 8, 0, 0, 0, 0, 0, 0];
        p.percussion = 0;
        p.key_click = 0.1;
        p.leslie = 1;
    }
    p
}

fn pluck_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let mut p = pluck();
    if n.contains("nylon") || n.contains("warm") || n.contains("jazz") {
        p.cutoff = 1800.0;
        p.filter_env = 0.5;
        p.wave_b = Wave::Sine;
    } else if n.contains("steel") || n.contains("bright") || n.contains("twelve") {
        p.cutoff = 3800.0;
        p.filter_env = 1.0;
        p.detune_b = 9.0;
    }
    p
}

/// Synthesizer patches pick a sub-type from words in the patch name.
fn synth_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    let has = |w: &[&str]| w.iter().any(|x| n.contains(x));
    if has(&["lead", "mono"]) {
        synth_lead()
    } else if has(&["bass"]) {
        bass_for(name)
    } else if has(&["arp", "pluck"]) {
        arp_pluck()
    } else if has(&["brass"]) {
        horns_for(name)
    } else {
        supersaw_pad()
    }
}

fn percussion_for(name: &str) -> SynthPatch {
    let n = name.to_lowercase();
    if n.contains("frame") {
        kit(Kit::FrameDrum)
    } else if n.contains("shaker") {
        kit(Kit::Shaker)
    } else if n.contains("tambourine") {
        kit(Kit::Tambourine)
    } else {
        kit(Kit::Conga)
    }
}

fn by_category(category: &str, name: &str) -> SynthPatch {
    match category {
        "Bass" => bass_for(name),
        "Drum Kit" => kit(Kit::Acoustic),
        "Percussion" => percussion_for(name),
        "Electronic Drum Kit" => kit(Kit::Electronic),
        "Guitar" | "Guitar Amp" => pluck_for(name),
        "Keyboards" | "Vintage Electric Piano" => electric_piano_for(name),
        "Mallet" => mallet_for(name),
        "Orchestral" | "Studio Strings" => strings_for(name),
        "Studio Horns" => horns_for(name),
        "Piano" => piano_for(name),
        "Quick Sampler" => pulse_sampler(),
        "Synthesizer" => synth_for(name),
        "Vintage B3 Organ" => organ_for(name),
        "Vintage Clav" => clav(),
        "Vintage Mellotron" => mellotron(),
        "World" => match name.to_lowercase().as_str() {
            n if n.contains("kalimba") => mallet_for("Kalimba"),
            n if n.contains("steel drum") => mallet_for("Toy Glockenspiel"),
            _ => pluck_for(name),
        },
        "Arpeggiator" => arp_pluck(),
        "Cinematic" => cinematic(),
        "Legacy" => legacy(),
        _ => base(),
    }
}

fn by_icon(kind: IconKind, name: &str) -> SynthPatch {
    match kind {
        IconKind::DrumKit | IconKind::DrummerTile => kit(Kit::Acoustic),
        IconKind::Piano => piano(),
        IconKind::WoodKeys => electric_piano(),
        IconKind::Synth => synth_for(name),
        IconKind::Bass => bass(),
        IconKind::Guitar => pluck(),
        IconKind::Strings => strings(),
        // Never played (these tracks have no notes); any patch will do.
        IconKind::Mic
        | IconKind::Waveform
        | IconKind::Note
        | IconKind::Aux
        | IconKind::Folder
        | IconKind::Vca
        | IconKind::ExternalMidi => base(),
    }
}

/// The synth patch a track should play: its Library category if a patch was loaded, else the
/// instrument family implied by its name and icon.
pub fn synth_patch(t: &Track) -> SynthPatch {
    if t.studio_inst.is_some() {
        return SynthPatch {
            gain: 0.0,
            ..SynthPatch::default()
        };
    }
    let p = match t.category {
        Some(cat) => by_category(cat, &t.name),
        None => by_icon(icon_kind(t), &t.name),
    };
    vary(p, hash(&t.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every Library patch, played over the demo song's notes on one track: no sample and no
    /// peak meter may go NaN or infinite (a GitHub report: Mellow Grand's meter stuck at inf).
    #[test]
    #[ignore = "slow integration test; run with --full or --ignored"]
    fn every_library_patch_plays_finite_audio() {
        let mut bad = Vec::new();
        for cat in CATEGORIES {
            for name in cat.patches {
                let mut p = Project::demo();
                let mut t = p.tracks.remove(0);
                t.category = Some(cat.name);
                t.name = (*name).to_string();
                p.tracks = vec![t];
                let r = crate::bench::render(&p, 6.0);
                if r.non_finite > 0 || !r.bad_meters.is_empty() {
                    bad.push(format!(
                        "{} / {name}: {} bad samples",
                        cat.name, r.non_finite
                    ));
                }
            }
        }
        assert!(bad.is_empty(), "non-finite audio from: {bad:#?}");
    }
    use crate::library::CATEGORIES;
    use crate::model::Project;

    fn track_with(category: &'static str, name: &str) -> Track {
        let mut t = Project::demo().tracks.remove(0);
        t.category = Some(category);
        t.name = name.to_string();
        t
    }

    #[test]
    fn every_library_patch_has_a_sane_patch() {
        for c in CATEGORIES {
            for name in c.patches {
                let p = synth_patch(&track_with(c.name, name));
                assert!(
                    p.cutoff >= 20.0 && p.attack >= 0.001 && p.release >= 0.01,
                    "{name}"
                );
                assert!(
                    (0.0..=1.0).contains(&p.sustain) && (0.0..=1.0).contains(&p.resonance),
                    "{name}"
                );
                assert!(
                    p.gain > 0.0 && p.level_a.is_finite() && p.detune_b.is_finite(),
                    "{name}"
                );
            }
        }
    }

    #[test]
    fn patches_in_one_category_differ_and_categories_differ() {
        let a = synth_patch(&track_with("Synthesizer", "Airy Glass Pad"));
        let b = synth_patch(&track_with("Synthesizer", "Analog Drift Pad"));
        assert_ne!(a, b);
        let lead = synth_patch(&track_with("Synthesizer", "Bright Saw Lead"));
        assert!(lead.attack < a.attack, "leads attack faster than pads");
        assert!(
            synth_patch(&track_with("Bass", "Round Upright")).cutoff
                < synth_patch(&track_with("Piano", "Felt Upright")).cutoff
        );
        assert_eq!(
            synth_patch(&track_with("Drum Kit", "Dry Studio Kit")).kit,
            Kit::Acoustic
        );
        assert_eq!(
            synth_patch(&track_with("Electronic Drum Kit", "Classic 808 Kit")).kit,
            Kit::Electronic
        );
    }

    #[test]
    fn demo_tracks_map_to_their_instrument_family() {
        let p = Project::demo();
        let by_name = |n: &str| p.tracks.iter().find(|t| t.name == n).map(synth_patch);
        assert_eq!(by_name("Drummer").map(|x| x.kit), Some(Kit::Acoustic));
        assert_eq!(by_name("Electric Bass").map(|x| x.wave_a), Some(Wave::Saw));
        assert_eq!(
            by_name("Steinway Grand Piano").map(|x| x.wave_b),
            Some(Wave::Triangle)
        );
    }

    #[test]
    fn the_vintage_b3_category_plays_the_drawbar_organ_voice() {
        let patch = synth_patch(&track_with("Vintage B3 Organ", "Drawbar Organ"));
        assert_eq!(patch.voice, VoiceKind::DrawbarOrgan);
        assert!(patch.drawbars.iter().any(|&level| level > 0));
    }

    #[test]
    fn percussion_kits_map_to_distinct_kit_families() {
        let kits = [
            "Conga Set",
            "Frame Drum",
            "Shaker Loop Kit",
            "Tambourine Kit",
        ];
        let resolved: Vec<Kit> = kits
            .iter()
            .map(|name| synth_patch(&track_with("Percussion", name)).kit)
            .collect();
        assert_eq!(
            resolved,
            vec![Kit::Conga, Kit::FrameDrum, Kit::Shaker, Kit::Tambourine,]
        );
    }

    #[test]
    fn every_library_category_produces_finite_non_zero_audio_without_allocations() {
        use prowave_engine::{Command, EngineCore, Shared, Song, TrackMix};
        use std::sync::Arc;

        for cat in CATEGORIES {
            if cat.patches.is_empty() {
                continue;
            }
            let first_patch = cat.patches[0];
            let patch = synth_patch(&track_with(cat.name, first_patch));

            let (mut tx, rx) = rtrb::RingBuffer::new(32);
            let (gtx, _grx) = rtrb::RingBuffer::new(8);
            let mut core = EngineCore::new(48_000, rx, gtx, Arc::new(Shared::new()));

            let tracks = vec![TrackMix::default()];
            assert!(tx
                .push(Command::SetSong(Box::new(Song::new(vec![], tracks))))
                .is_ok());
            assert!(tx.push(Command::SetTrackPatch { track: 0, patch }).is_ok());

            let pitch = if cat.name.contains("Drum") || cat.name.contains("Percussion") {
                36
            } else if cat.name.contains("Bass") {
                38
            } else {
                60
            };

            assert!(tx
                .push(Command::NoteOn {
                    pitch,
                    vel: 100,
                    track: 0,
                })
                .is_ok());

            let mut audio = vec![0.0f32; 4800]; // 50 ms stereo block (2400 frames)
            assert_no_alloc::assert_no_alloc(|| core.process(&mut audio));

            // Verify non-zero, finite, and bounded
            let peak = audio.iter().map(|x| x.abs()).fold(0.0f32, f32::max);
            assert!(
                peak > 0.0001,
                "Category '{}' ({first_patch}) produced silence (peak = {peak})",
                cat.name
            );
            assert!(
                peak <= 1.05,
                "Category '{}' ({first_patch}) clipped or blew up (peak = {peak})",
                cat.name
            );
            assert!(
                audio.iter().all(|x| x.is_finite()),
                "Category '{}' ({first_patch}) produced NaN or Inf",
                cat.name
            );

            // Test Note-Off release
            assert!(tx.push(Command::NoteOffTrack { pitch, track: 0 }).is_ok());
            assert_no_alloc::assert_no_alloc(|| core.process(&mut audio));
            assert!(
                audio.iter().all(|x| x.is_finite()),
                "Category '{}' ({first_patch}) Note-Off produced NaN or Inf",
                cat.name
            );
        }
    }
}
