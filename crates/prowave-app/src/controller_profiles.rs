//! Declarative MIDI maps, eight-track banks, and state feedback. The generic MIDI
//! bank/feedback design in Ardour (GPL-2.0-or-later) was consulted for this module.
mod midi_link;

use crate::control_surface::{Input, Target, TrackControl};
use crate::i18n::{tr, trf};
use crate::model::Project;
pub(crate) use midi_link::Event;
use midi_link::{Connection, Update};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const BUILTIN: &str = include_str!("eight_channel.toml");
const SIZE_LIMIT: u64 = 128 * 1024;
const MAX_BINDINGS: usize = 256;
const BANK_WIDTH: usize = 8;
const ECHO_WINDOW: Duration = Duration::from_millis(40);

#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub enabled: bool,
    pub file: Option<PathBuf>,
    pub input: Option<String>,
    pub output: Option<String>,
}

impl Config {
    pub(crate) fn controller_input(&self) -> Option<&str> {
        self.input.as_deref().filter(|_| self.enabled)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Kind {
    Cc,
    Note,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Deserialize)]
#[serde(deny_unknown_fields)]
struct Address {
    kind: Kind,
    channel: u8,
    number: u8,
}

impl Address {
    fn valid(self) -> bool {
        (1..=16).contains(&self.channel) && self.number <= 127
    }

    fn decode([status, number, value]: [u8; 3]) -> Option<(Self, u8)> {
        let (kind, value) = match status & 0xf0 {
            0xb0 => (Kind::Cc, value),
            0x90 => (Kind::Note, value),
            0x80 => (Kind::Note, 0),
            _ => return None,
        };
        if number > 127 || value > 127 {
            return None;
        }
        Some((
            Self {
                kind,
                channel: (status & 0x0f) + 1,
                number,
            },
            value,
        ))
    }

    fn message(self, value: u8) -> [u8; 3] {
        match self.kind {
            Kind::Cc => crate::midi_out::controller_message(self.channel, self.number, value),
            Kind::Note => crate::midi_out::message(true, self.channel, self.number, value),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Control {
    Play,
    Stop,
    Record,
    Cycle,
    BankNext,
    BankPrevious,
    Volume,
    Pan,
    Mute,
    Solo,
    Arm,
    MasterVolume,
    Macro,
}

impl Control {
    fn track(self) -> Option<TrackControl> {
        Some(match self {
            Self::Volume => TrackControl::Volume,
            Self::Pan => TrackControl::Pan,
            Self::Mute => TrackControl::Mute,
            Self::Solo => TrackControl::Solo,
            Self::Arm => TrackControl::Arm,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
enum Button {
    #[default]
    Toggle,
    Momentary,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    input: Address,
    output: Option<Address>,
    #[serde(default = "feedback_on")]
    feedback: bool,
    target: Control,
    strip: Option<u8>,
    knob: Option<u8>,
    #[serde(default)]
    button: Button,
}

fn feedback_on() -> bool {
    true
}

impl Binding {
    fn output(&self) -> Option<Address> {
        self.feedback.then_some(self.output.unwrap_or(self.input))
    }

    fn target(&self, p: &Project, first: usize) -> Option<Target> {
        let strip = self.strip.map(|s| first + usize::from(s - 1));
        if let Some(kind) = self.target.track() {
            return Some(Target::Track(strip?, kind));
        }
        Some(match self.target {
            Control::Macro => Target::Macro(strip.unwrap_or(p.selected_track), self.knob? - 1),
            Control::Play => Target::Play,
            Control::Stop => Target::Stop,
            Control::Record => Target::Record,
            Control::Cycle => Target::Cycle,
            Control::MasterVolume => Target::MasterVolume,
            _ => return None,
        })
    }
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Profile {
    name: String,
    bindings: Vec<Binding>,
}

impl Profile {
    fn load(path: Option<&Path>) -> Result<Self, String> {
        if let Some(path) = path {
            let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
            let mut data = String::new();
            file.take(SIZE_LIMIT + 1)
                .read_to_string(&mut data)
                .map_err(|e| e.to_string())?;
            if data.len() as u64 > SIZE_LIMIT {
                return Err(tr("Profile exceeds 128 KiB").into());
            }
            let ext = path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or_default();
            if ext.eq_ignore_ascii_case("toml") {
                Self::parse(&data, true)
            } else if ext.eq_ignore_ascii_case("json") {
                Self::parse(&data, false)
            } else {
                Err(tr("Expected a .json or .toml profile").into())
            }
        } else {
            Self::parse(BUILTIN, true)
        }
    }

    fn parse(data: &str, is_toml: bool) -> Result<Self, String> {
        let p: Self = if is_toml {
            toml::from_str(data).map_err(|e| e.to_string())?
        } else {
            serde_json::from_str(data).map_err(|e| e.to_string())?
        };
        if p.name.trim().is_empty()
            || p.name.len() > 128
            || !(1..=MAX_BINDINGS).contains(&p.bindings.len())
        {
            return Err(tr("Enter a profile name and 1 to 256 bindings").into());
        }
        let mut seen_in = HashSet::new();
        let mut seen_out = HashSet::new();
        for (i, b) in p.bindings.iter().enumerate() {
            let fail = |why: &str| Err(trf("Binding {}: {}", &[&(i + 1), &why]));
            if !b.input.valid() || b.output.is_some_and(|addr| !addr.valid()) {
                return fail(tr("MIDI channel must be 1 to 16 and number 0 to 127"));
            }
            if !seen_in.insert(b.input) || b.output().is_some_and(|addr| !seen_out.insert(addr)) {
                return fail(tr("Duplicate MIDI input or feedback address"));
            }
            let within_bank = |n| (1..=BANK_WIDTH as u8).contains(&n);
            if b.strip.is_some_and(|n| !within_bank(n))
                || (b.target.track().is_some() && b.strip.is_none())
                || (b.target.track().is_none() && b.target != Control::Macro && b.strip.is_some())
            {
                return fail(tr("Track controls need a strip from 1 to 8"));
            }
            if (b.target == Control::Macro && !b.knob.is_some_and(within_bank))
                || (b.target != Control::Macro && b.knob.is_some())
            {
                return fail(tr("A macro needs a knob from 1 to 8"));
            }
            if b.button == Button::Momentary
                && !matches!(
                    b.target,
                    Control::Mute | Control::Solo | Control::Arm | Control::Record | Control::Cycle
                )
            {
                return fail(tr("Momentary mode is available only for switches"));
            }
        }
        Ok(p)
    }
}

fn pan_norm(value: u8) -> f32 {
    let delta = f32::from(value) - 64.0;
    delta / if delta < 0.0 { 64.0 } else { 63.0 }
}

fn midi_pan(pan: f32) -> u8 {
    (64.0 + pan * if pan < 0.0 { 64.0 } else { 63.0 }).round() as u8
}

#[derive(Default)]
struct Bank {
    first: usize,
    pressed: HashMap<usize, Option<Target>>,
    last: HashMap<usize, u8>,
}

impl Bank {
    fn last_bank(p: &Project) -> usize {
        p.tracks
            .len()
            .min(prowave_engine::MAX_TRACKS)
            .saturating_sub(1)
            / BANK_WIDTH
            * BANK_WIDTH
    }

    fn set_first(&mut self, first: usize, p: &Project) {
        let first = first.min(Self::last_bank(p));
        if self.first != first {
            self.first = first;
            self.last.clear();
        }
    }

    fn input(
        &mut self,
        p: &Project,
        profile: &Profile,
        addr: Address,
        value: u8,
    ) -> Option<(Target, Input)> {
        self.set_first(self.first, p);
        let (i, binding) = profile
            .bindings
            .iter()
            .enumerate()
            .find(|(_, b)| b.input == addr)?;
        match binding.target {
            Control::Volume | Control::MasterVolume | Control::Macro => {
                return Some((
                    binding.target(p, self.first)?,
                    Input::Value(f32::from(value) / 127.0),
                ));
            }
            Control::Pan => {
                return Some((
                    binding.target(p, self.first)?,
                    Input::Value(pan_norm(value)),
                ))
            }
            _ => {}
        }
        if value == 0 {
            return self
                .pressed
                .remove(&i)?
                .map(|target| (target, Input::Switch(false)));
        }
        if self.pressed.contains_key(&i) {
            return None;
        }
        let target = binding.target(p, self.first);
        let momentary = target.filter(|_| binding.button == Button::Momentary);
        self.pressed.insert(i, momentary);
        match binding.target {
            Control::BankNext => self.set_first(self.first + BANK_WIDTH, p),
            Control::BankPrevious => self.set_first(self.first.saturating_sub(BANK_WIDTH), p),
            _ => {
                return target.map(|target| {
                    (
                        target,
                        momentary.map_or(Input::Press, |_| Input::Switch(true)),
                    )
                })
            }
        }
        None
    }

    fn feedback(&mut self, p: &Project, profile: &Profile, mut send: impl FnMut([u8; 3]) -> bool) {
        self.set_first(self.first, p);
        for (i, binding) in profile.bindings.iter().enumerate() {
            let Some(address) = binding.output() else {
                continue;
            };
            let shown = || {
                binding
                    .target(p, self.first)
                    .and_then(|t| t.value(p))
                    .unwrap_or(0.0)
            };
            let value = match binding.target {
                Control::BankNext => 127 * u8::from(self.first < Self::last_bank(p)),
                Control::BankPrevious => 127 * u8::from(self.first > 0),
                Control::Pan => midi_pan(shown()),
                _ => (shown().clamp(0.0, 1.0) * 127.0).round() as u8,
            };
            if self.last.get(&i) != Some(&value) && send(address.message(value)) {
                self.last.insert(i, value);
            }
        }
    }
}

#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    #[default]
    Off,
    Connecting,
    Connected,
    Unavailable(String),
    InvalidProfile(String),
    NoPorts,
}

#[derive(Default)]
pub(crate) struct State {
    requested: Option<Config>,
    worker: Option<Connection>,
    profile: Option<Profile>,
    input: Option<rtrb::Consumer<Event>>,
    output: u64,
    bank: Bank,
    sent: HashMap<Address, (u8, Instant)>,
    pub status: Status,
}

impl State {
    pub(crate) fn retry(&mut self) {
        self.requested = None;
    }

    pub(crate) fn reset_project(&mut self) {
        self.bank = Bank::default();
    }

    pub(crate) fn profile_name(&self) -> Option<&str> {
        self.profile.as_ref().map(|p| p.name.as_str())
    }

    pub(crate) fn bank_start(&self) -> usize {
        self.bank.first
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context, p: &Project, config: &Config) -> Vec<Event> {
        if self.requested.as_ref() != Some(config) {
            if let Some(worker) = self.worker.take() {
                if !worker.stop() {
                    self.worker = Some(worker);
                    ctx.request_repaint_after(Duration::from_millis(10));
                    return Vec::new();
                }
            }
            self.requested = Some(config.clone());
            self.profile = None;
            self.input = None;
            self.output = 0;
            self.bank = Bank::default();
            self.sent.clear();
            self.status = if !config.enabled {
                Status::Off
            } else if config.input.is_none() && config.output.is_none() {
                Status::NoPorts
            } else {
                match Profile::load(config.file.as_deref()) {
                    Ok(profile) => match Connection::start(ctx, config.clone()) {
                        Ok(worker) => {
                            self.worker = Some(worker);
                            self.profile = Some(profile);
                            Status::Connecting
                        }
                        Err(err) => {
                            tracing::warn!(%err, "could not start MIDI surface");
                            Status::Unavailable(err.to_string())
                        }
                    },
                    Err(err) => {
                        tracing::warn!(%err, "invalid MIDI controller profile");
                        Status::InvalidProfile(err)
                    }
                }
            };
        }
        self.bank.set_first(self.bank.first, p);
        let Some(worker) = &mut self.worker else {
            return Vec::new();
        };
        while let Ok(report) = worker.reports.pop() {
            match report {
                midi_link::Report::Input(input) => {
                    self.input = input;
                    self.bank.pressed.clear();
                }
                midi_link::Report::Output(epoch) => {
                    self.output = epoch;
                    self.bank.last.clear();
                    self.sent.clear();
                }
                midi_link::Report::Status(status) => self.status = status,
            }
        }
        while let Ok(event) = worker.echo.pop() {
            if let Some((address, value)) = Address::decode(event.bytes) {
                self.sent.insert(address, (value, event.at));
            }
        }
        if let Some(input) = &mut self.input {
            let events = (0..256).map_while(|_| input.pop().ok()).collect();
            if !input.is_empty() {
                ctx.request_repaint();
            }
            events
        } else {
            Vec::new()
        }
    }

    pub(crate) fn target(&mut self, p: &Project, event: Event) -> Option<(Target, Input)> {
        let (addr, val) = Address::decode(event.bytes)?;
        if self.sent.get(&addr).is_some_and(|&(last, time)| {
            last == val
                && event
                    .at
                    .checked_duration_since(time)
                    .is_some_and(|d| d <= ECHO_WINDOW)
        }) {
            return None;
        }
        self.bank.input(p, self.profile.as_ref()?, addr, val)
    }

    pub(crate) fn feedback(&mut self, ctx: &egui::Context, p: &Project) {
        let (Some(worker), Some(profile), epoch) = (&mut self.worker, &self.profile, self.output)
        else {
            return;
        };
        if epoch == 0 {
            return;
        }
        let mut queued = false;
        self.bank.feedback(p, profile, |bytes| {
            let ok = worker.feedback.push(Update { epoch, bytes }).is_ok();
            queued |= ok;
            if !ok {
                ctx.request_repaint_after(Duration::from_millis(5));
            }
            ok
        });
        if queued {
            worker.wake();
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::control_surface::Gestures;
    use crate::model::TrackKind;

    #[test]
    fn hardware_button_and_fader_track_the_current_bank() {
        let mut p = Project::empty();
        for _ in 0..8 {
            p.add_track(TrackKind::Audio);
        }
        let mut state = State {
            profile: Some(Profile::load(None).unwrap()),
            ..State::default()
        };
        let now = Instant::now();
        let event = |bytes| Event { bytes, at: now };
        assert!(state.target(&p, event([0x90, 65, 127])).is_none());
        assert_eq!(state.bank_start(), 8);
        assert_eq!(
            state.target(&p, event([0xb0, 16, 127])),
            Some((Target::Track(8, TrackControl::Volume), Input::Value(1.0)))
        );
        let (target, value) = state.target(&p, event([0x90, 40, 127])).unwrap();
        Gestures::default().apply(&mut p, target, value, now, |_, _| {});
        assert!(p.tracks[8].mute && !p.tracks[0].mute);
        assert!(
            state.target(&p, event([0x90, 40, 125])).is_none(),
            "held button"
        );

        let profile = state.profile.as_ref().unwrap();
        let mut messages = Vec::new();
        state.bank.feedback(&p, profile, |bytes| {
            messages.push(bytes);
            true
        });
        assert!(messages.contains(&[0x90, 40, 127]));
        assert!(messages.contains(&[0x90, 41, 0]), "unused strip LED");
        assert!(messages.contains(&[0x90, 64, 127]), "bank left available");
        state
            .bank
            .feedback(&p, profile, |_| panic!("unchanged state was resent"));
        messages.clear();
        p.tracks[8].mute = false;
        p.tracks[8].pan = -1.0;
        p.tracks[8].volume_db = 6.0;
        state.bank.feedback(&p, profile, |bytes| {
            messages.push(bytes);
            true
        });
        // This track is also selected, so its level macro follows the fader.
        assert_eq!(
            messages,
            [
                [0xb0, 16, 127],
                [0xb0, 24, 0],
                [0x90, 40, 0],
                [0xb0, 77, 127]
            ]
        );

        let (addr, _) = Address::decode([0x90, 40, 127]).unwrap();
        state.bank.pressed.clear();
        state.sent.insert(addr, (127, now));
        assert!(
            state.target(&p, event([0x90, 40, 127])).is_none(),
            "LED echo"
        );
        let later = Event {
            bytes: [0x90, 40, 127],
            at: now + ECHO_WINDOW + Duration::from_millis(1),
        };
        assert_eq!(
            state.target(&p, later),
            Some((Target::Track(8, TrackControl::Mute), Input::Press))
        );
        assert_eq!(state.target(&p, event([0x90, 64, 127])), None);
        assert_eq!(state.bank_start(), 0);
    }

    #[test]
    fn user_profiles_validate_addresses_and_support_separate_feedback() {
        let dir = tempfile::tempdir().unwrap();
        let json = dir.path().join("device.json");
        let content = r#"{"name":"Desk","bindings":[{"input":{"kind":"note","channel":2,"number":42},"output":{"kind":"cc","channel":3,"number":101},"target":"solo","strip":1,"button":"momentary"}]}"#;
        std::fs::write(&json, content).unwrap();
        let profile = Profile::load(Some(&json)).unwrap();
        let mut p = Project::empty();
        for _ in 0..8 {
            p.add_track(TrackKind::Audio);
        }
        let mut bank = Bank::default();
        let (address, value) = Address::decode([0x91, 42, 100]).unwrap();
        assert_eq!(
            bank.input(&p, &profile, address, value),
            Some((Target::Track(0, TrackControl::Solo), Input::Switch(true)))
        );
        p.tracks[0].solo = true;
        let mut messages = Vec::new();
        bank.feedback(&p, &profile, |bytes| {
            messages.push(bytes);
            true
        });
        assert_eq!(messages, [[0xb2, 101, 127]]);
        bank.set_first(8, &p);
        let (address, value) = Address::decode([0x81, 42, 0]).unwrap();
        assert_eq!(
            bank.input(&p, &profile, address, value),
            Some((Target::Track(0, TrackControl::Solo), Input::Switch(false)))
        );

        let toml = dir.path().join("desk.toml");
        std::fs::write(&toml, BUILTIN).unwrap();
        assert_eq!(Profile::load(Some(&toml)).unwrap().bindings.len(), 55);
        assert!(Profile::parse(&content.replace("\"strip\":1", "\"strip\":9"), false).is_err());
        assert!(
            Profile::parse(&content.replace("\"channel\":3", "\"channel\":17"), false).is_err()
        );
        assert!(Profile::parse(&content.replace("}]}", "},{\"input\":{\"kind\":\"note\",\"channel\":2,\"number\":42},\"target\":\"play\"}]}"), false).is_err());
    }
}
