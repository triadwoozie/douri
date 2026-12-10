//! UI-thread control dispatch shared by OSC and MIDI surfaces.
use crate::automation;
use crate::model::{AutoMode, AutoTarget, Project, Track};
use prowave_project::OscTarget;
use std::time::{Duration, Instant};

const TOUCH_TIMEOUT: Duration = Duration::from_millis(180);
const MAX_LOCATE_BEAT: f32 = 1_000_000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum TrackControl {
    Volume,
    Pan,
    Mute,
    Solo,
    Arm,
}

impl TrackControl {
    pub(crate) const ALL: [Self; 5] = [Self::Volume, Self::Pan, Self::Mute, Self::Solo, Self::Arm];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Target {
    Play,
    Stop,
    Record,
    Cycle,
    Bpm,
    Seek,
    MasterVolume,
    Track(usize, TrackControl),
    Macro(usize, u8),
    Fx(usize, u8, u8),
}

impl From<OscTarget> for Target {
    fn from(value: OscTarget) -> Self {
        match value {
            OscTarget::Macro { track, knob } => Self::Macro(track, knob),
            OscTarget::Fx { track, slot, param } => Self::Fx(track, slot, param),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Input {
    Press,
    Switch(bool),
    Value(f32),
}

impl Input {
    fn button(self, current: bool) -> bool {
        match self {
            Self::Press => !current,
            Self::Switch(on) => on,
            Self::Value(value) => value > 0.0,
        }
    }

    fn number(self) -> Option<f32> {
        match self {
            Self::Value(value) if value.is_finite() => Some(value),
            _ => None,
        }
    }
}

pub(crate) fn fx_param_count(track: &Track, slot: usize) -> usize {
    track.inserts.get(slot).map_or(0, |ins| {
        if ins.hosted == 0 {
            ins.kind.params().len()
        } else {
            crate::hosted_plugins::param_count(ins.hosted).min(usize::from(u8::MAX) + 1)
        }
    })
}

impl Target {
    pub(crate) fn value(self, p: &Project) -> Option<f32> {
        let beat = p.position_beats;
        let flag = |on: bool| f32::from(u8::from(on));
        Some(match self {
            Self::Play => flag(p.playing),
            Self::Stop => flag(!p.playing && !p.recording),
            Self::Record => flag(p.recording),
            Self::Cycle => flag(p.cycle),
            Self::Bpm => p.tempo_at(beat),
            Self::Seek => beat as f32,
            Self::MasterVolume => p.master_vol.clamp(0.0, 1.0),
            Self::Track(i, kind) => {
                let t = p.tracks.get(i)?;
                match kind {
                    TrackControl::Volume => crate::mixer::db_to_frac(automation::shown_value(
                        t,
                        AutoTarget::Volume,
                        beat,
                    )),
                    TrackControl::Pan => automation::shown_value(t, AutoTarget::Pan, beat),
                    TrackControl::Mute => flag(t.mute),
                    TrackControl::Solo => flag(t.solo),
                    TrackControl::Arm => flag(t.rec),
                }
            }
            Self::Macro(track, knob) => crate::macro_controls::surface_value(p, track, knob)?,
            Self::Fx(track, slot, param) => {
                let t = p.tracks.get(track)?;
                if usize::from(param) >= fx_param_count(t, usize::from(slot)) {
                    return None;
                }
                automation::shown_value(t, AutoTarget::Fx { slot, param }, beat)
            }
        })
        .filter(|v| v.is_finite())
    }
}

#[derive(Default)]
pub(crate) struct Gestures {
    touch: Vec<Option<(AutoTarget, Instant)>>,
}

impl Gestures {
    pub(crate) fn apply(
        &mut self,
        p: &mut Project,
        target: Target,
        input: Input,
        now: Instant,
        transport: impl FnOnce(&mut Project, Target),
    ) {
        if matches!(input, Input::Value(v) if !v.is_finite()) {
            return;
        }
        let lane = match target {
            Target::Play => {
                if input.button(false) && !p.playing {
                    transport(p, Target::Play);
                }
                None
            }
            Target::Stop => {
                if input.button(false) && (p.playing || p.recording) {
                    if p.playing {
                        crate::transport::stop(p);
                    }
                    p.recording = false;
                }
                None
            }
            Target::Record => {
                let record = input.button(p.recording);
                if record != p.recording {
                    if record {
                        transport(p, Target::Record);
                    } else {
                        p.recording = false;
                    }
                }
                None
            }
            Target::Cycle => {
                p.cycle = input.button(p.cycle);
                None
            }
            Target::Bpm => {
                if let Some(bpm) = input.number().filter(|bpm| *bpm > 0.0) {
                    p.set_tempo_at(p.position_beats, bpm);
                }
                None
            }
            Target::Seek => {
                if let Some(beat) = input.number() {
                    p.position_beats = f64::from(beat.clamp(0.0, MAX_LOCATE_BEAT));
                }
                None
            }
            Target::MasterVolume => {
                if let Some(value) = input.number() {
                    p.master_vol = value.clamp(0.0, 1.0);
                }
                None
            }
            Target::Track(i, kind) => {
                let Some(t) = p.tracks.get_mut(i) else { return };
                match kind {
                    TrackControl::Mute => {
                        t.mute = input.button(t.mute);
                        None
                    }
                    TrackControl::Solo => {
                        t.solo = input.button(t.solo);
                        None
                    }
                    TrackControl::Arm => {
                        t.rec = input.button(t.rec);
                        None
                    }
                    TrackControl::Volume | TrackControl::Pan => {
                        let Some(v) = input.number() else { return };
                        let (target, value) = if kind == TrackControl::Volume {
                            (
                                AutoTarget::Volume,
                                crate::mixer::frac_to_db(v.clamp(0.0, 1.0)),
                            )
                        } else {
                            (AutoTarget::Pan, v.clamp(-1.0, 1.0))
                        };
                        move_lane(t, target, value).map(|lane| (i, lane))
                    }
                }
            }
            Target::Macro(i, knob) => input.number().and_then(|v| {
                crate::macro_controls::surface_move(p, i, knob, v.clamp(0.0, 1.0)).map(|t| (i, t))
            }),
            Target::Fx(i, slot, param) => {
                let Some(t) = p.tracks.get_mut(i) else { return };
                let Some(v) = input.number() else { return };
                if usize::from(param) >= fx_param_count(t, usize::from(slot)) {
                    return;
                }
                let lane = AutoTarget::Fx { slot, param };
                let value = automation::natural(t, lane, v.clamp(0.0, 1.0));
                move_lane(t, lane, value).map(|lane| (i, lane))
            }
        };
        if let Some((i, target)) = lane {
            let t = &mut p.tracks[i];
            automation::sample_external(t, target, p.position_beats, p.playing);
            if t.auto.mode == AutoMode::Touch {
                if self.touch.len() <= i {
                    self.touch.resize(i + 1, None);
                }
                self.touch[i] = Some((target, now + TOUCH_TIMEOUT));
            }
        }
    }

    pub(crate) fn release(&mut self, p: &mut Project, ctx: &egui::Context, now: Instant) {
        self.touch.truncate(p.tracks.len());
        for (entry, track) in self.touch.iter_mut().zip(&mut p.tracks) {
            if let Some((target, until)) = *entry {
                if now < until && p.playing && track.auto.mode == AutoMode::Touch {
                    ctx.request_repaint_after(until - now);
                } else {
                    if track.auto.mode == AutoMode::Touch {
                        automation::released(track, target, p.position_beats, p.playing);
                    }
                    *entry = None;
                }
            }
        }
    }
}

fn move_lane(t: &mut Track, target: AutoTarget, value: f32) -> Option<AutoTarget> {
    if !automation::editable(t, target) {
        return None;
    }
    automation::moved(t, target, value);
    Some(target)
}
