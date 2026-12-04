//! Worker-only UTAU sample rendering and phrase assembly.
//!
//! Resampler CLI invocation, signed 12-bit RLE pitch encoding, `oto.ini` cutoff math, and
//! click-free overlap stitching follow `cadencii/cadencii` (`UtauVoiceDB`, `WaveGenerator`,
//! kbinani, GPL-3.0) and `stakira/OpenUtau` (MIT).

use super::{phoneme, AriaNote, OtoEntry, Resampler, Voicebank, RATE};
use prowave_engine::note_render::{self, Targets};
use prowave_engine::pitch_tracker::{PitchTrack, PITCH_HOP};
use prowave_engine::AudioFile;
use prowave_project::aria::Parameter;
use std::fs;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const MAX_PHRASE_SECONDS: f64 = 120.0;
const MAX_SAMPLE_SECONDS: f64 = 30.0;
const EDGE: f64 = 0.004;

#[derive(Clone, Copy)]
struct Phone<'a> {
    note: &'a AriaNote,
    oto: &'a OtoEntry,
    start: f64,
    duration: f64,
}

impl Phone<'_> {
    fn end(self) -> f64 {
        self.start + self.duration
    }

    fn progress(self, seconds: f64) -> f32 {
        ((seconds - self.note.start) / self.note.duration) as f32
    }

    fn stretch(self) -> f64 {
        2.0_f64.powf(1.0 - f64::from(self.note.consonant_velocity()) / 100.0)
    }
}

#[derive(Clone, Copy)]
struct Timing {
    from: f64,
    full_from: f64,
    overlap: f64,
}

fn timing(phone: Phone<'_>, previous: Option<Phone<'_>>) -> Timing {
    let stretch = phone.stretch() * 0.001;
    let base_pre = phone
        .note
        .data
        .as_ref()
        .and_then(|d| d.preutterance)
        .map_or(phone.oto.preutterance, f64::from);
    let base_ovl = phone
        .note
        .data
        .as_ref()
        .and_then(|d| d.overlap)
        .map_or(phone.oto.overlap, f64::from);
    let full_lead = (base_pre * stretch).clamp(0.0, 2.0);
    let overlap = base_ovl * stretch;
    let mut lead = full_lead;
    if let Some(prev) = previous {
        let gap = phone.start - prev.end();
        if gap > 0.5 / f64::from(RATE) {
            lead = lead.min(gap);
        } else {
            let intrusion = full_lead - overlap.max(0.0);
            if intrusion > prev.duration * 0.5 {
                lead *= 0.5 * prev.duration / intrusion;
            }
            lead = lead.min(prev.duration);
        }
    }
    Timing {
        from: phone.start - lead,
        full_from: phone.start - full_lead,
        overlap: if full_lead > 0.0 {
            (overlap * lead / full_lead).clamp(-lead, lead)
        } else {
            0.0
        },
    }
}

fn phrase_cache() -> &'static std::sync::Mutex<std::collections::HashMap<u64, Vec<f32>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<std::collections::HashMap<u64, Vec<f32>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(Default::default)
}

/// Partitions `line` into independent vocal phrases separated by gaps >= 0.25 s.
fn split_phrases(line: &[AriaNote]) -> Vec<(f64, Vec<AriaNote>)> {
    let mut groups: Vec<(f64, Vec<AriaNote>)> = Vec::new();
    let mut cur_start = 0.0f64;
    let mut cur_end = 0.0f64;
    let mut cur: Vec<AriaNote> = Vec::new();
    for note in line {
        if cur.is_empty() {
            cur_start = note.start;
            cur_end = note.start + note.duration;
            let mut shifted = note.clone();
            shifted.start = 0.0;
            cur.push(shifted);
        } else if note.start - cur_end >= 0.25 {
            groups.push((cur_start, std::mem::take(&mut cur)));
            cur_start = note.start;
            cur_end = note.start + note.duration;
            let mut shifted = note.clone();
            shifted.start = 0.0;
            cur.push(shifted);
        } else {
            cur_end = cur_end.max(note.start + note.duration);
            let mut shifted = note.clone();
            shifted.start = (note.start - cur_start).max(0.0);
            cur.push(shifted);
        }
    }
    if !cur.is_empty() {
        groups.push((cur_start, cur));
    }
    groups
}

pub(super) fn render(
    bank: &Voicebank,
    config: &Resampler,
    line: &[AriaNote],
) -> Result<Vec<f32>, String> {
    if line.iter().any(|n| {
        !n.start.is_finite() || n.start < 0.0 || !n.duration.is_finite() || n.duration <= 0.0
    }) {
        return Err("invalid note timing in phrase".into());
    }
    let end = line
        .iter()
        .map(|n| n.start + n.duration)
        .fold(0.0, f64::max);
    if !(0.0 < end && end <= MAX_PHRASE_SECONDS) {
        return Err(format!(
            "render a phrase of at most {MAX_PHRASE_SECONDS} seconds"
        ));
    }
    let phrases = split_phrases(line);
    if phrases.len() > 1 {
        let mut out = vec![0.0f32; frames(end).max(1) * 2];
        for (offset, phrase) in phrases {
            let key = super::fingerprint(bank, config, &phrase);
            let pcm = if let Some(hit) = phrase_cache()
                .lock()
                .ok()
                .and_then(|c| c.get(&key).cloned())
            {
                hit
            } else {
                let rendered = render_single_phrase(bank, config, &phrase)?;
                if let Ok(mut cache) = phrase_cache().lock() {
                    if cache.len() >= 64 {
                        cache.clear();
                    }
                    cache.insert(key, rendered.clone());
                }
                rendered
            };
            let start_frame = frames(offset);
            for (i, &sample) in pcm.iter().enumerate() {
                let dst = start_frame * 2 + i;
                if let Some(slot) = out.get_mut(dst) {
                    *slot += sample;
                }
            }
        }
        return Ok(out);
    }
    render_single_phrase(bank, config, line)
}

fn render_single_phrase(
    bank: &Voicebank,
    config: &Resampler,
    line: &[AriaNote],
) -> Result<Vec<f32>, String> {
    let end = line
        .iter()
        .map(|n| n.start + n.duration)
        .fold(0.0, f64::max);
    let mut phones = Vec::new();
    for (i, note) in line.iter().enumerate() {
        let aliases =
            phoneme::resolve(bank, line, i).map_err(|e| format!("note {}: {e}", i + 1))?;
        let mut start = note.start;
        let last = aliases.len().saturating_sub(1);
        for (i, (oto, fraction)) in aliases.into_iter().enumerate() {
            let duration = if i == last {
                note.start + note.duration - start
            } else {
                note.duration * fraction
            };
            if duration >= 1.0 / f64::from(RATE) {
                phones.push(Phone {
                    note,
                    oto,
                    start,
                    duration,
                });
            }
            start += duration;
        }
    }
    let timings: Vec<_> = phones
        .iter()
        .enumerate()
        .map(|(i, &p)| timing(p, i.checked_sub(1).and_then(|i| phones.get(i).copied())))
        .collect();
    let mut stereo = vec![0.0; frames(end).max(1) * 2];
    let scratch = config
        .executable
        .as_ref()
        .map(|_| tempfile::tempdir().map_err(|e| e.to_string()))
        .transpose()?;
    let deadline = Instant::now() + Duration::from_secs(120);
    for (i, (&phone, &time)) in phones.iter().zip(&timings).enumerate() {
        if Instant::now() >= deadline {
            return Err("phrase render timed out".into());
        }
        let length = phone.end() - time.full_from;
        let native = config.executable.is_none();
        let (mono, rate) = match (&config.executable, &scratch) {
            (Some(exe), Some(dir)) => {
                let work = tempfile::tempdir_in(dir.path()).map_err(|e| e.to_string())?;
                let input = work
                    .path()
                    .join(phone.oto.wav.file_name().ok_or("missing WAV name")?);
                fs::copy(&phone.oto.wav, &input)
                    .map_err(|e| format!("{}: {e}", phone.oto.wav.display()))?;
                let out = work.path().join("out.wav");
                run_resampler(exe, &config.flags, phone, time, (&input, &out), deadline)?;
                let (mut audio, rate) = read_mono(&out, length + 0.01)?;
                if phone.note.has_curve(Parameter::Character) {
                    let f0 = |at: f64| target_hz(phone, at);
                    let base = phone.note.value(Parameter::Character, 0.0);
                    audio = psola(&audio, rate, time.full_from, |at| {
                        (
                            f0(at),
                            1.0,
                            character_ratio(
                                phone.note.value(Parameter::Character, phone.progress(at)) - base,
                            ),
                        )
                    });
                }
                (Ok(audio), rate)
            }
            _ => (native_voice(phone, time), RATE),
        };
        let mono = mono?;
        let next = phones.get(i + 1).zip(timings.get(i + 1));
        stitch(&mut stereo, &mono, rate, phone, time, next, native);
    }
    Ok(stereo)
}

fn frames(seconds: f64) -> usize {
    (seconds * f64::from(RATE)).round().max(0.0) as usize
}

fn target_hz(phone: Phone<'_>, at: f64) -> f32 {
    let frequency = f32::from(phone.note.pitch) - 69.0;
    440.0 * 2.0_f32.powf((frequency + phone.note.cents(phone.progress(at)) * 0.01) / 12.0)
}

fn character_ratio(character: f32) -> f32 {
    2.0_f32.powf(-character / 400.0)
}

/// Computes the end position (ms) inside a voicebank `.wav` from `oto.ini` `offset` and `cutoff`.
/// Negative `cutoff` measures forward from `offset`; non-negative `cutoff` measures inward from EOF.
pub(super) fn oto_end_ms(offset_ms: f64, cutoff_ms: f64, wav_duration_ms: f64) -> f64 {
    if cutoff_ms < 0.0 {
        (offset_ms - cutoff_ms).min(wav_duration_ms)
    } else {
        (wav_duration_ms - cutoff_ms).max(offset_ms)
    }
}

fn native_voice(phone: Phone<'_>, time: Timing) -> Result<Vec<f32>, String> {
    let (wav, source_rate) = read_mono(&phone.oto.wav, MAX_SAMPLE_SECONDS)?;
    let to_sample = |ms: f64| (ms * f64::from(source_rate) / 1000.0).round() as usize;
    let start = to_sample(phone.oto.offset);
    let end = if phone.oto.cutoff < 0.0 {
        start
            .saturating_add(to_sample(-phone.oto.cutoff))
            .min(wav.len())
    } else {
        wav.len().saturating_sub(to_sample(phone.oto.cutoff))
    };
    let wav = wav
        .get(start..end)
        .filter(|w| w.len() >= 2)
        .ok_or_else(|| {
            format!(
                "{}: empty range after oto.ini timing",
                phone.oto.wav.display()
            )
        })?;
    let hold = to_sample(phone.oto.consonant).min(wav.len() - 2);
    let sustain = &wav[hold..];
    let pitch = prowave_engine::audio_cleanup::aubio_yin_fast_pitch(
        &sustain[..sustain.len().min(4096)],
        source_rate,
        0.2,
    );
    // Loop an integer number of source periods where possible, without stretching the attack.
    let loop_end = pitch
        .and_then(|(hz, _)| {
            let period = f64::from(source_rate) / f64::from(hz);
            let loop_len =
                (((wav.len() - 1 - hold) as f64 / period).floor() * period).round() as usize;
            (loop_len >= 2).then_some((hold + loop_len + 1).min(wav.len()))
        })
        .unwrap_or(wav.len());
    let conversion = f64::from(source_rate) / f64::from(RATE);
    let attack = hold as f64 * phone.stretch() / conversion;
    let count = frames(phone.end() - time.full_from) + 2;
    let original: Vec<_> = (0..count)
        .map(|i| {
            let i = i as f64;
            let source = if i < attack {
                i * conversion / phone.stretch()
            } else {
                hold as f64 + (i - attack) * conversion
            };
            sample(&wav[..loop_end], source, Some(hold))
        })
        .collect();
    let Some((source_hz, _)) = pitch else {
        return Ok(original);
    };
    let onset = time.full_from + attack / f64::from(RATE);
    let mut shifted = psola(&original, RATE, time.full_from, |at| {
        if at < onset {
            (0.0, 1.0, 1.0)
        } else {
            (
                source_hz,
                target_hz(phone, at) / source_hz,
                character_ratio(phone.note.value(Parameter::Character, phone.progress(at))),
            )
        }
    });
    for (i, (to, from)) in shifted.iter_mut().zip(original).enumerate() {
        let blend = ((i as f64 - attack) / 96.0).clamp(0.0, 1.0) as f32;
        *to = from + (*to - from) * blend;
    }
    Ok(shifted)
}

fn psola(mono: &[f32], rate: u32, from: f64, control: impl Fn(f64) -> (f32, f32, f32)) -> Vec<f32> {
    let count = (mono.len() as f64 / f64::from(rate) / PITCH_HOP).ceil() as usize + 2;
    let mut track = PitchTrack::default();
    let mut targets = Targets::default();
    for i in 0..count {
        let (source, pitch, formant) = control(from + i as f64 * PITCH_HOP);
        track.hz.push(source);
        targets.ratio.push(pitch);
        targets.formant.push(formant);
    }
    note_render::resynth(
        mono,
        rate,
        &track,
        &targets,
        0.0,
        note_render::DEFAULT_RESYNTH,
    )
}

fn read_mono(path: &Path, limit: f64) -> Result<(Vec<f32>, u32), String> {
    let file = AudioFile::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !(8_000..=192_000).contains(&file.sample_rate) {
        return Err(format!(
            "{}: unsupported sample rate {}",
            path.display(),
            file.sample_rate
        ));
    }
    let stereo = file
        .read_stereo_up_to(limit, |_, _| true)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .ok_or("audio decode was cancelled")?;
    let mono: Vec<_> = stereo
        .chunks_exact(2)
        .map(|lr| 0.5 * (lr[0] + lr[1]))
        .collect();
    if mono.len() < 2 {
        return Err(format!("{}: empty sample", path.display()));
    }
    Ok((mono, file.sample_rate))
}

fn sample(mono: &[f32], mut x: f64, loop_from: Option<usize>) -> f32 {
    let end = (mono.len().saturating_sub(1)) as f64;
    if let Some(start) = loop_from {
        let start = start as f64;
        if x >= end && start < end {
            x = start + (x - end) % (end - start);
        }
    }
    if x < 0.0 || x >= end {
        return 0.0;
    }
    let i = x as usize;
    mono[i] + (mono[i + 1] - mono[i]) * (x - i as f64) as f32
}

#[allow(clippy::too_many_arguments)]
fn stitch(
    stereo: &mut [f32],
    mono: &[f32],
    rate: u32,
    phone: Phone<'_>,
    time: Timing,
    next: Option<(&Phone<'_>, &Timing)>,
    native: bool,
) {
    let mut end = phone.end();
    let mut fade_out = EDGE;
    if let Some((next, timing)) = next.filter(|(p, _)| p.start <= end + 0.5 / f64::from(RATE)) {
        if timing.from < end {
            end = (timing.from + timing.overlap).min(end);
            fade_out = if timing.overlap > 0.0 {
                timing.overlap
            } else {
                EDGE
            };
        }
        end = end.min(next.start);
    }
    let from = frames(time.from).min(stereo.len() / 2);
    let to = frames(end).clamp(from, stereo.len() / 2);
    let fade_in = if time.overlap > 0.0 {
        time.overlap
    } else {
        EDGE
    };
    let mut seed = (from as u32).wrapping_add(1);
    let mut prev_noise = 0.0;
    let mut previous = 0.0;
    for (i, frame) in stereo[from * 2..to * 2].chunks_exact_mut(2).enumerate() {
        let at = (from + i) as f64 / f64::from(RATE);
        let body = phone.progress(at);
        let mut x = sample(mono, (at - time.full_from) * f64::from(rate), None);
        let air = phone.note.value(Parameter::Air, body);
        if native || phone.note.has_curve(Parameter::Air) {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = (seed >> 8) as f32 / 8_388_608.0 - 1.0;
            let mix = air * 0.01;
            let diff = x - previous;
            previous = x;
            x = x * (1.0 - mix * 0.21)
                + mix * (diff * 0.15 + (noise - prev_noise) * x.abs() * 0.16);
            prev_noise = noise;
        }
        let velocity = phone.note.value(Parameter::Velocity, body) / 127.0;
        let expression = phone.note.value(Parameter::Expression, body) * 0.01;
        let attack = phone.note.value(Parameter::Attack, body) * 0.01;
        let attack =
            1.0 + (attack - 1.0) * (1.0 - ((at - phone.start) / 0.06).clamp(0.0, 1.0)) as f32;
        let fade = ((at - time.from) / fade_in)
            .min((end - at) / fade_out)
            .clamp(0.0, 1.0);
        let gain = velocity * expression * attack * phone.note.vibrato_gain(body);
        let value = x * gain * fade as f32;
        frame[0] += value;
        frame[1] += value;
    }
}

fn run_resampler(
    exe: &Path,
    flags: &str,
    phone: Phone<'_>,
    time: Timing,
    files: (&Path, &Path),
    deadline: Instant,
) -> Result<(), String> {
    if !exe.is_absolute()
        || (cfg!(windows)
            && !exe
                .extension()
                .is_some_and(|s| s.eq_ignore_ascii_case("exe")))
    {
        return Err("choose a local resampler executable".into());
    }
    let timing = phone.oto;
    let duration = phone.end() - time.full_from;
    let tempo = phone.note.tempo();
    let interval = 60.0 * 5.0 / (480.0 * f64::from(tempo));
    let cents = (0..=(duration / interval).ceil() as usize).map(|i| {
        phone
            .note
            .cents(phone.progress(time.full_from + i as f64 * interval))
    });
    let mut flags = flags.to_owned();
    for (parameter, flag) in [(Parameter::Character, 'g'), (Parameter::Air, 'B')] {
        let value = phone.note.value(parameter, 0.0).round() as i32;
        if value != 0 {
            flags.push_str(&format!("{flag}{value}"));
        }
    }
    let length = (duration * 1000.0).max(timing.consonant * phone.stretch());
    let mut child = Command::new(exe)
        .arg(files.0)
        .arg(files.1)
        .arg(super::midi_name(phone.note.pitch))
        .arg((phone.note.consonant_velocity().round() as i32).to_string())
        .arg(flags)
        .arg(timing.offset.to_string())
        .arg(length.ceil().to_string())
        .arg(timing.consonant.to_string())
        .arg(timing.cutoff.to_string())
        .arg("100")
        .arg(phone.note.modulation().round().to_string())
        .arg(format!("!{tempo}"))
        .arg(pitch_arg(cents))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| format!("{}: {e}", exe.display()))?;
    let expires = (Instant::now() + Duration::from_secs(30)).min(deadline);
    let error = loop {
        match child.try_wait() {
            Ok(Some(status)) if status.success() => return Ok(()),
            Ok(Some(status)) => return Err(format!("{}: {status}", exe.display())),
            Ok(None) if Instant::now() < expires => std::thread::sleep(Duration::from_millis(20)),
            Ok(None) => break "resampler timed out".into(),
            Err(e) => break format!("cannot wait for resampler: {e}"),
        }
    };
    let _ = child.kill();
    let _ = child.wait();
    Err(error)
}

fn pitch_arg(cents: impl IntoIterator<Item = f32>) -> String {
    const DIGITS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut encoded = String::new();
    let mut previous = None;
    let mut repeats = 0;
    for value in cents {
        let value = (value.round() as i32).clamp(-2048, 2047) as usize & 4095;
        if previous == Some(value) {
            repeats += 1;
        } else {
            if repeats != 0 {
                encoded.push_str(&format!("#{repeats}#"));
                repeats = 0;
            }
            encoded.push(char::from(DIGITS[value >> 6]));
            encoded.push(char::from(DIGITS[value & 63]));
            previous = Some(value);
        }
    }
    if repeats != 0 {
        encoded.push_str(&format!("#{repeats}#"));
    }
    if encoded.is_empty() {
        encoded.push_str("AA");
    }
    encoded
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_signed_classic_pitch_curves_with_run_lengths() {
        assert_eq!(
            pitch_arg([0.0, 0.0, 64.0, -1.0, -1.0, -1.0]),
            "AA#1#BA//#2#"
        );
        assert_eq!(pitch_arg(std::iter::empty()), "AA");
        assert_eq!(pitch_arg([0.0, 0.0, 0.0]), "AA#2#");
    }

    #[test]
    fn oto_cutoff_and_velocity_scaling_follow_utau_spec() {
        assert!((oto_end_ms(100.0, -250.0, 1000.0) - 350.0).abs() < 1e-6);
        assert!((oto_end_ms(100.0, 200.0, 1000.0) - 800.0).abs() < 1e-6);
        let note_100 = AriaNote {
            data: Some(std::sync::Arc::new(prowave_project::aria::NoteData {
                consonant_velocity: Some(100.0),
                ..Default::default()
            })),
            ..AriaNote::default()
        };
        let note_200 = AriaNote {
            data: Some(std::sync::Arc::new(prowave_project::aria::NoteData {
                consonant_velocity: Some(200.0),
                ..Default::default()
            })),
            ..AriaNote::default()
        };
        let oto = OtoEntry {
            wav: "a.wav".into(),
            offset: 0.0,
            consonant: 40.0,
            cutoff: -100.0,
            preutterance: 20.0,
            overlap: 10.0,
        };
        let p100 = Phone {
            note: &note_100,
            oto: &oto,
            start: 0.0,
            duration: 0.5,
        };
        let p200 = Phone {
            note: &note_200,
            oto: &oto,
            start: 0.0,
            duration: 0.5,
        };
        assert!((p100.stretch() - 1.0).abs() < 1e-6);
        assert!((p200.stretch() - 0.5).abs() < 1e-6);
    }

    #[test]
    fn preutterance_places_the_linear_overlap_before_the_next_note() {
        let note = AriaNote {
            start: 0.02,
            velocity: 127,
            duration: 0.1,
            data: Some(std::sync::Arc::new(prowave_project::aria::NoteData {
                consonant_velocity: Some(100.0),
                ..Default::default()
            })),
            ..AriaNote::default()
        };
        let oto = OtoEntry {
            wav: "sample.wav".into(),
            offset: 0.0,
            consonant: 20.0,
            cutoff: -100.0,
            preutterance: 20.0,
            overlap: 10.0,
        };
        let first = Phone {
            note: &note,
            oto: &oto,
            start: 0.02,
            duration: 0.1,
        };
        let next_note = AriaNote {
            start: first.end(),
            ..note.clone()
        };
        let next = Phone {
            note: &next_note,
            start: next_note.start,
            ..first
        };
        let first_time = timing(first, None);
        let next_time = timing(next, Some(first));
        let mut stereo = vec![0.0; frames(next.end()) * 2];
        stitch(
            &mut stereo,
            &vec![1.0; frames(0.12) + 1],
            RATE,
            first,
            first_time,
            Some((&next, &next_time)),
            true,
        );
        stitch(
            &mut stereo,
            &vec![0.5; frames(0.12) + 1],
            RATE,
            next,
            next_time,
            None,
            true,
        );
        for (time, expected) in [(0.099, 1.0), (0.105, 0.75), (0.111, 0.5)] {
            assert!(
                (stereo[frames(time) * 2] - expected).abs() < 0.001,
                "at {time}"
            );
        }
    }
}
