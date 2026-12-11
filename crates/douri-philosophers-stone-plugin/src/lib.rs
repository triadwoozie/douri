// SPDX-License-Identifier: GPL-3.0-or-later
//! Philosopher's Stone host adapter for Dōri's Alchemist engine. Plug-in ABI support uses
//! the existing NIH-plug fork from https://github.com/yuribeats/nih-plug (ISC).

use nih_plug::prelude::*;
use prowave_engine::studio_instrument::{Kind, Player, Unit};
use std::{collections::BTreeMap, sync::Arc};

const KIND: Kind = Kind::Alchemist;

struct Control {
    id: u32,
    param: FloatParam,
}

struct Controls(Box<[Control]>);

impl Default for Controls {
    fn default() -> Self {
        Self(
            KIND.parameters()
                .iter()
                .filter(|p| !p.hidden && KIND.live_parameter(p.id) && p.max > p.min)
                .map(|p| {
                    let mut param = FloatParam::new(
                        p.name,
                        p.default,
                        FloatRange::Linear {
                            min: p.min,
                            max: p.max,
                        },
                    );
                    if matches!(p.unit, Unit::Menu | Unit::OnOff) {
                        param = param.with_step_size(1.0);
                    }
                    if !p.choices.is_empty() {
                        param = param
                            .with_value_to_string(Arc::new(move |value| {
                                p.choices
                                    .get(value.round() as usize)
                                    .map_or_else(|| value.to_string(), |name| (*name).to_owned())
                            }))
                            .with_string_to_value(Arc::new(move |value| {
                                p.choices
                                    .iter()
                                    .position(|option| option.eq_ignore_ascii_case(value))
                                    .map(|i| i as f32)
                            }));
                    }
                    Control { id: p.id, param }
                })
                .collect(),
        )
    }
}

// SAFETY: the boxed slice never changes shape, and the wrapper holds an Arc to the controls
// for every dereference of the parameter pointers returned here.
unsafe impl Params for Controls {
    fn param_map(&self) -> Vec<(String, ParamPtr, String)> {
        self.0
            .iter()
            .map(|p| (format!("a{}", p.id), p.param.as_ptr(), String::new()))
            .collect()
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct Voice {
    id: Option<i32>,
    channel: u8,
    note: u8,
}

impl Voice {
    fn matches(self, other: Self) -> bool {
        match (self.id, other.id) {
            (Some(a), Some(b)) => a == b,
            _ => self.channel == other.channel && self.note == other.note,
        }
    }
}

struct Synth {
    player: Player,
    voices: [Option<Voice>; 15],
    next: usize,
}

impl Synth {
    fn new(player: Player) -> Self {
        Self {
            player,
            voices: [None; 15],
            next: 0,
        }
    }

    fn reset(&mut self) {
        self.player.control(120, 0);
        self.voices.fill(None);
        self.next = 0;
    }

    fn event(&mut self, event: NoteEvent<()>) {
        let voice = |id, channel, note| Voice { id, channel, note };
        let scale = |x: f32| (x.clamp(0.0, 1.0) * 127.0).round() as i16;
        match event {
            NoteEvent::NoteOn {
                voice_id,
                channel,
                note,
                velocity,
                ..
            } => {
                let v = voice(voice_id, channel, note);
                let i = self
                    .voices
                    .iter()
                    .position(|slot| slot.is_some_and(|s| s.matches(v)))
                    .or_else(|| self.voices.iter().position(Option::is_none))
                    .unwrap_or(self.next);
                self.next = (i + 1) % self.voices.len();
                let member = (i + 1) as u8;
                if let Some(old) = self.voices[i].replace(v) {
                    self.player.expression_note(false, member, old.note, 0);
                }
                self.player.note_expression(member, [Some(0); 3]);
                self.player
                    .expression_note(true, member, note, scale(velocity).max(1) as u8);
            }
            NoteEvent::NoteOff {
                voice_id,
                channel,
                note,
                ..
            }
            | NoteEvent::Choke {
                voice_id,
                channel,
                note,
                ..
            } => {
                let v = voice(voice_id, channel, note);
                for (i, slot) in self.voices.iter_mut().enumerate() {
                    if slot.is_some_and(|s| s.matches(v)) {
                        self.player.expression_note(false, (i + 1) as u8, note, 0);
                        *slot = None;
                    }
                }
            }
            NoteEvent::PolyTuning {
                voice_id,
                channel,
                note,
                tuning,
                ..
            } => {
                self.express(
                    Some(voice(voice_id, channel, note)),
                    channel,
                    [
                        Some((tuning * 100.0).round().clamp(-4800.0, 4800.0) as i16),
                        None,
                        None,
                    ],
                );
            }
            NoteEvent::PolyBrightness {
                voice_id,
                channel,
                note,
                brightness,
                ..
            } => {
                self.express(
                    Some(voice(voice_id, channel, note)),
                    channel,
                    [None, Some(scale(brightness)), None],
                );
            }
            NoteEvent::PolyPressure {
                voice_id,
                channel,
                note,
                pressure,
                ..
            } => {
                self.express(
                    Some(voice(voice_id, channel, note)),
                    channel,
                    [None, None, Some(scale(pressure))],
                );
            }
            NoteEvent::MidiPitchBend { channel, value, .. } => {
                let cents = ((value.clamp(0.0, 1.0) * 2.0 - 1.0) * 4800.0).round() as i16;
                self.express(None, channel, [Some(cents), None, None]);
            }
            NoteEvent::MidiChannelPressure {
                channel, pressure, ..
            } => {
                self.express(None, channel, [None, None, Some(scale(pressure))]);
            }
            NoteEvent::MidiCC {
                channel,
                cc: 74,
                value,
                ..
            } => {
                self.express(None, channel, [None, Some(scale(value)), None]);
            }
            NoteEvent::MidiCC { cc: 120 | 123, .. } => self.reset(),
            NoteEvent::MidiCC { cc, value, .. } => self.player.control(cc, scale(value) as u16),
            _ => {}
        }
    }

    fn express(&mut self, voice: Option<Voice>, channel: u8, values: [Option<i16>; 3]) {
        for (i, slot) in self.voices.iter().enumerate() {
            if slot.is_some_and(|s| {
                voice.map_or(channel == 0 || s.channel == channel, |v| s.matches(v))
            }) {
                self.player.note_expression((i + 1) as u8, values);
            }
        }
    }
}

#[derive(Default)]
pub struct PhilosophersStone {
    controls: Arc<Controls>,
    synth: Option<Synth>,
    applied: Vec<f32>,
}

impl Plugin for PhilosophersStone {
    const NAME: &'static str = "Philosopher's Stone";
    const VENDOR: &'static str = "Dori";
    const URL: &'static str = "https://github.com/triadwoozie/douri";
    const EMAIL: &'static str = "";
    const VERSION: &'static str = env!("CARGO_PKG_VERSION");
    const AUDIO_IO_LAYOUTS: &'static [AudioIOLayout] = &[AudioIOLayout {
        main_output_channels: NonZeroU32::new(2),
        ..AudioIOLayout::const_default()
    }];
    const MIDI_INPUT: MidiConfig = MidiConfig::MidiCCs;
    const SAMPLE_ACCURATE_AUTOMATION: bool = true;

    type SysExMessage = ();
    type BackgroundTask = ();

    fn params(&self) -> Arc<dyn Params> {
        self.controls.clone()
    }

    fn initialize(
        &mut self,
        _: &AudioIOLayout,
        config: &BufferConfig,
        _: &mut impl InitContext<Self>,
    ) -> bool {
        self.applied = self.controls.0.iter().map(|p| p.param.value()).collect();
        let values = self
            .controls
            .0
            .iter()
            .zip(&self.applied)
            .map(|(p, &value)| (p.id, value))
            .collect::<BTreeMap<_, _>>();
        self.synth = Some(Synth::new(Player::modeled(
            KIND,
            config.sample_rate.round() as u32,
            &values,
        )));
        true
    }

    fn reset(&mut self) {
        if let Some(synth) = &mut self.synth {
            synth.reset();
        }
    }

    fn process(
        &mut self,
        buffer: &mut Buffer,
        _: &mut AuxiliaryBuffers,
        ctx: &mut impl ProcessContext<Self>,
    ) -> ProcessStatus {
        let Some(synth) = &mut self.synth else {
            for channel in buffer.as_slice() {
                channel.fill(0.0);
            }
            return ProcessStatus::Normal;
        };
        for (p, old) in self.controls.0.iter().zip(&mut self.applied) {
            let value = p.param.value();
            if value != *old {
                synth.player.set_parameter(p.id, value);
                *old = value;
            }
        }
        if let Some(tempo) = ctx
            .transport()
            .tempo
            .filter(|tempo| tempo.is_finite() && *tempo > 0.0)
        {
            synth.player.set_tempo(tempo);
        }
        let mut next = ctx.next_event();
        for (at, channels) in buffer.iter_samples().enumerate() {
            while let Some(event) = next.take_if(|event| event.timing() as usize <= at) {
                synth.event(event);
                next = ctx.next_event();
            }
            let (l, r) = synth.player.render();
            for (channel, value) in channels.into_iter().zip([l, r]) {
                *channel = value;
            }
        }
        ProcessStatus::KeepAlive
    }
}

impl ClapPlugin for PhilosophersStone {
    const CLAP_ID: &'static str = "org.douri.alchemist";
    const CLAP_DESCRIPTION: Option<&'static str> = Some("Dori multi-engine synthesizer");
    const CLAP_MANUAL_URL: Option<&'static str> = None;
    const CLAP_SUPPORT_URL: Option<&'static str> = None;
    const CLAP_FEATURES: &'static [ClapFeature] = &[
        ClapFeature::Instrument,
        ClapFeature::Synthesizer,
        ClapFeature::Stereo,
    ];
}

impl Vst3Plugin for PhilosophersStone {
    const VST3_CLASS_ID: [u8; 16] = *b"DOURI_ALCHEMIST_";
    const VST3_SUBCATEGORIES: &'static [Vst3SubCategory] =
        &[Vst3SubCategory::Instrument, Vst3SubCategory::Synth];
}

nih_export_clap!(PhilosophersStone);
#[allow(semicolon_in_expressions_from_non_local_macros)]
mod vst3_export {
    use super::PhilosophersStone;
    nih_plug::nih_export_vst3!(PhilosophersStone);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[global_allocator]
    static ALLOCATOR: assert_no_alloc::AllocDisabler = assert_no_alloc::AllocDisabler;

    #[test]
    fn note_expression_and_audio_do_not_allocate() {
        let mut synth = Synth::new(Player::modeled(KIND, 48_000, &BTreeMap::new()));
        let peak = assert_no_alloc::assert_no_alloc(|| {
            synth.event(NoteEvent::NoteOn {
                timing: 0,
                voice_id: Some(4),
                channel: 0,
                note: 60,
                velocity: 0.8,
            });
            synth.event(NoteEvent::NoteOn {
                timing: 0,
                voice_id: Some(7),
                channel: 0,
                note: 67,
                velocity: 0.7,
            });
            synth.event(NoteEvent::PolyTuning {
                timing: 0,
                voice_id: Some(7),
                channel: 0,
                note: 67,
                tuning: 2.0,
            });
            let mut peak = 0.0_f32;
            for _ in 0..2048 {
                let (l, r) = synth.player.render();
                peak = peak.max(l.abs()).max(r.abs());
            }
            synth.event(NoteEvent::NoteOff {
                timing: 0,
                voice_id: Some(7),
                channel: 0,
                note: 67,
                velocity: 0.5,
            });
            peak
        });
        assert!(peak > 1e-4);
        assert_eq!(synth.voices.iter().flatten().count(), 1);
        assert_eq!(synth.voices[0].and_then(|voice| voice.id), Some(4));
    }
}
