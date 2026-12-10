//! OSC control surface over UDP. Protocol and workflow references: OSC 1.0,
//! bramble-apps/echoes-pro-studio (GPL-3.0) and Ardour (GPL-2.0-or-later).
use crate::control_surface::{Input, Target, TrackControl};
use crate::model::Project;
use prowave_project::OscTarget;
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::io;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::{self, JoinHandle};
use std::time::Duration;

const MAX_DATAGRAM: usize = 8192;
const MAX_MESSAGES: usize = 64;
const MAX_ADDRESS: usize = 256;
const MAX_BUNDLE_DEPTH: u8 = 4;
const MAX_IN_PER_FRAME: usize = 128;
pub(crate) const MAX_BINDINGS: usize = 128;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Config {
    pub enabled: bool,
    pub listen_host: String,
    pub listen_port: u16,
    pub send_host: String,
    pub send_port: u16,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            enabled: false,
            listen_host: "127.0.0.1".into(),
            listen_port: 9000,
            send_host: "127.0.0.1".into(),
            send_port: 9001,
        }
    }
}

const TRANSPORT: [(&str, Target); 7] = [
    ("/transport/play", Target::Play),
    ("/transport/stop", Target::Stop),
    ("/transport/record", Target::Record),
    ("/transport/cycle", Target::Cycle),
    ("/transport/bpm", Target::Bpm),
    ("/transport/seek", Target::Seek),
    ("/master/volume", Target::MasterVolume),
];

fn track_control(kind: TrackControl) -> &'static str {
    match kind {
        TrackControl::Volume => "volume",
        TrackControl::Pan => "pan",
        TrackControl::Mute => "mute",
        TrackControl::Solo => "solo",
        TrackControl::Arm => "arm",
    }
}

fn standard(address: &str) -> Option<Target> {
    if let Some((_, target)) = TRANSPORT.iter().find(|(path, _)| *path == address) {
        return Some(*target);
    }
    let (track, suffix) = address.strip_prefix("/track/")?.split_once('/')?;
    let index = track.parse::<usize>().ok()?.checked_sub(1)?;
    let control = TrackControl::ALL
        .into_iter()
        .find(|c| track_control(*c) == suffix)?;
    (index < prowave_engine::MAX_TRACKS).then_some(Target::Track(index, control))
}

fn valid_address(address: &str) -> bool {
    address.starts_with('/')
        && (2..=MAX_ADDRESS).contains(&address.len())
        && !address
            .chars()
            .any(|c| c.is_control() || c.is_whitespace() || ",#*?[]{}".contains(c))
}

pub(crate) fn learnable(address: &str) -> bool {
    valid_address(address) && standard(address).is_none()
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Argument {
    Trigger,
    Flag(bool),
    Integer(i32),
    Float(f32),
}

impl From<Argument> for Input {
    fn from(value: Argument) -> Self {
        match value {
            Argument::Trigger => Self::Press,
            Argument::Flag(value) => Self::Switch(value),
            Argument::Integer(value) => Self::Value(value as f32),
            Argument::Float(value) => Self::Value(value),
        }
    }
}

#[derive(Debug, PartialEq)]
pub(crate) struct Message {
    address: String,
    value: Argument,
}

fn read_string(packet: &[u8]) -> Option<(&str, &[u8])> {
    let nul = packet.iter().position(|&b| b == 0)?;
    let next = (nul + 4) & !3;
    if packet.get(nul..next)?.iter().any(|&b| b != 0) {
        return None;
    }
    Some((std::str::from_utf8(&packet[..nul]).ok()?, &packet[next..]))
}

fn decode(packet: &[u8], depth: u8, messages: &mut Vec<Message>) -> Option<()> {
    if packet.is_empty() || packet.len() % 4 != 0 || messages.len() >= MAX_MESSAGES {
        return None;
    }
    if packet.starts_with(b"#bundle\0") {
        if depth >= MAX_BUNDLE_DEPTH {
            return None;
        }
        // Surface commands take effect on arrival; they are not sample-timed score events.
        let mut elements = packet.get(16..)?;
        while !elements.is_empty() {
            let count = u32::from_be_bytes(*elements.first_chunk::<4>()?) as usize;
            let end = 4usize.checked_add(count)?;
            decode(elements.get(4..end)?, depth + 1, messages)?;
            elements = elements.get(end..)?;
        }
        return Some(());
    }
    let (address, rest) = read_string(packet)?;
    if !valid_address(address) {
        return None;
    }
    let (tag, body) = if rest.is_empty() {
        (",", rest)
    } else {
        read_string(rest)?
    };
    let value = match (tag, body) {
        (",", []) => Argument::Trigger,
        (",T", []) => Argument::Flag(true),
        (",F", []) => Argument::Flag(false),
        (",i", [a, b, c, d]) => Argument::Integer(i32::from_be_bytes([*a, *b, *c, *d])),
        (",f", [a, b, c, d]) => {
            let value = f32::from_be_bytes([*a, *b, *c, *d]);
            if !value.is_finite() {
                return None;
            }
            Argument::Float(value)
        }
        _ => return None,
    };
    messages.push(Message {
        address: address.to_owned(),
        value,
    });
    Some(())
}

fn encode(address: &str, value: f32, packet: &mut Vec<u8>) {
    packet.clear();
    packet.extend_from_slice(address.as_bytes());
    packet.resize((packet.len() + 4) & !3, 0);
    packet.extend_from_slice(b",f\0\0");
    packet.extend_from_slice(&value.to_be_bytes());
}

enum Outgoing {
    Standard(Target, f32),
    Learned(String, f32),
}

impl Outgoing {
    fn encode(self, packet: &mut Vec<u8>) {
        match self {
            Self::Standard(Target::Track(i, kind), value) => {
                encode(
                    &format!("/track/{}/{}", i + 1, track_control(kind)),
                    value,
                    packet,
                );
            }
            Self::Standard(target, value) => {
                if let Some((path, _)) = TRANSPORT.iter().find(|(_, t)| *t == target) {
                    encode(path, value, packet);
                }
            }
            Self::Learned(path, value) => encode(&path, value, packet),
        }
    }
}

#[derive(Default)]
pub(crate) enum Status {
    #[default]
    Off,
    Starting,
    Listening(SocketAddr),
    Error(String),
}

struct Worker {
    arrivals: Consumer<Message>,
    feedback: Producer<Outgoing>,
    status: Consumer<Status>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

impl Worker {
    fn start(ctx: &egui::Context, config: Config) -> io::Result<Self> {
        let (mut incoming, arrivals) = RingBuffer::new(512);
        let (feedback, mut outgoing) = RingBuffer::new(2 * prowave_engine::MAX_TRACKS * 5 + 256);
        let (mut report, status) = RingBuffer::new(4);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = stop.clone();
        let ctx = ctx.clone();
        let thread = thread::Builder::new()
            .name("douri-osc".into())
            .spawn(move || {
                let mut status = |state| {
                    let _ = report.push(state);
                    ctx.request_repaint();
                };
                let result = (|| {
                    let (socket, destination) = sockets(&config)?;
                    status(Status::Listening(socket.local_addr()?));
                    run(
                        &socket,
                        destination,
                        &alive,
                        &mut incoming,
                        &mut outgoing,
                        &ctx,
                    )
                })();
                if let Err(err) = result {
                    tracing::warn!(%err, "OSC stopped");
                    status(Status::Error(err.to_string()));
                }
            })?;
        Ok(Self {
            arrivals,
            feedback,
            status,
            stop,
            thread,
        })
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.thread.thread().unpark();
    }
}

fn sockets(config: &Config) -> io::Result<(UdpSocket, Option<SocketAddr>)> {
    let socket = UdpSocket::bind((config.listen_host.trim(), config.listen_port))?;
    socket.set_nonblocking(true)?;
    let local = socket.local_addr()?;
    let dest = if config.send_port == 0 {
        None
    } else {
        let host = config.send_host.trim();
        let address = (host, config.send_port)
            .to_socket_addrs()?
            .find(|addr| addr.is_ipv4() == local.is_ipv4())
            .ok_or(io::ErrorKind::AddrNotAvailable)?;
        if address == local
            || (address.port() == local.port()
                && local.ip().is_unspecified()
                && address.ip().is_loopback())
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "OSC feedback targets its own listener",
            ));
        }
        Some(address)
    };
    Ok((socket, dest))
}

fn run(
    socket: &UdpSocket,
    destination: Option<SocketAddr>,
    stop: &AtomicBool,
    incoming: &mut Producer<Message>,
    outgoing: &mut Consumer<Outgoing>,
    ctx: &egui::Context,
) -> io::Result<()> {
    let mut packet = [0u8; MAX_DATAGRAM + 1];
    let mut sent = Vec::with_capacity(MAX_ADDRESS + 12);
    let mut pending = false;
    let mut parsed = Vec::with_capacity(MAX_MESSAGES);
    while !stop.load(Ordering::Relaxed) {
        let mut wake = false;
        for _ in 0..64 {
            match socket.recv_from(&mut packet) {
                Ok((size, _)) if size <= MAX_DATAGRAM => {
                    if decode(&packet[..size], 0, &mut parsed).is_some() {
                        for message in parsed.drain(..) {
                            wake |= incoming.push(message).is_ok();
                        }
                    } else {
                        parsed.clear();
                    }
                }
                Ok(_) => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => break,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        if wake {
            ctx.request_repaint();
        }
        if let Some(destination) = destination {
            for _ in 0..128 {
                if !pending {
                    let Ok(update) = outgoing.pop() else { break };
                    update.encode(&mut sent);
                }
                match socket.send_to(&sent, destination) {
                    Ok(_) => pending = false,
                    Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                        pending = true;
                        break;
                    }
                    Err(e) => return Err(e),
                }
            }
        }
        thread::park_timeout(Duration::from_millis(4));
    }
    Ok(())
}

#[derive(Default)]
pub(crate) struct State {
    worker: Option<Worker>,
    requested: Option<Config>,
    pub status: Status,
    pub learn: Option<OscTarget>,
    pub learn_notice: Option<&'static str>,
    last: HashMap<Target, f32>,
    learned: HashMap<String, (OscTarget, f32)>,
    last_track_count: usize,
    seek_feedback: bool,
}

impl State {
    pub(crate) fn retry(&mut self) {
        self.requested = None;
    }

    pub(crate) fn reset_project(&mut self) {
        self.learn = None;
        self.learn_notice = None;
        self.last.clear();
        self.learned.clear();
        self.seek_feedback = false;
    }

    pub(crate) fn poll(&mut self, ctx: &egui::Context, config: &Config) -> Vec<Message> {
        if self.requested.as_ref() != Some(config) {
            if let Some(worker) = self.worker.take() {
                // Don't rebind the same port until the old worker has dropped the socket.
                worker.stop.store(true, Ordering::Relaxed);
                worker.thread.thread().unpark();
                if !worker.thread.is_finished() {
                    self.worker = Some(worker);
                    ctx.request_repaint_after(Duration::from_millis(10));
                    return Vec::new();
                }
            }
            self.requested = Some(config.clone());
            self.reset_project();
            self.last_track_count = 0;
            if config.enabled {
                match Worker::start(ctx, config.clone()) {
                    Ok(worker) => {
                        self.status = Status::Starting;
                        self.worker = Some(worker);
                    }
                    Err(err) => {
                        tracing::warn!(%err, "could not start OSC worker");
                        self.status = Status::Error(err.to_string());
                    }
                }
            } else {
                self.status = Status::Off;
            }
        }
        let Some(worker) = &mut self.worker else {
            return Vec::new();
        };
        while let Ok(status) = worker.status.pop() {
            self.status = status;
        }
        let actions: Vec<_> = (0..MAX_IN_PER_FRAME)
            .map_while(|_| worker.arrivals.pop().ok())
            .collect();
        if !worker.arrivals.is_empty() {
            ctx.request_repaint();
        }
        actions
    }

    pub(crate) fn target(
        &mut self,
        project: &mut Project,
        msg: Message,
    ) -> Option<(Target, Input)> {
        if let Some(target) = standard(&msg.address) {
            self.seek_feedback |= target == Target::Seek;
            return Some((target, msg.value.into()));
        }
        let Argument::Float(value) = msg.value else {
            return None;
        };
        if let Some(learn) = self.learn.take() {
            if project.osc_bindings.len() >= MAX_BINDINGS
                && !project.osc_bindings.contains_key(&msg.address)
            {
                self.learn_notice = Some(crate::i18n::tr("OSC binding limit reached"));
            } else if Target::from(learn).value(project).is_some() {
                self.learn_notice = None;
                project.osc_bindings.insert(msg.address.clone(), learn);
                self.learned.remove(&msg.address);
            } else {
                self.learn_notice = Some(crate::i18n::tr("The OSC target is no longer available"));
            }
        }
        let target = *project.osc_bindings.get(&msg.address)?;
        Some((target.into(), Input::Value(value)))
    }

    pub(crate) fn feedback(&mut self, ctx: &egui::Context, p: &Project) {
        if !matches!(self.status, Status::Listening(_))
            || self.requested.as_ref().is_none_or(|c| c.send_port == 0)
        {
            return;
        }
        let Some(worker) = &mut self.worker else {
            return;
        };
        let mut emit = |target: Target, value: f32| {
            if self.last.get(&target) == Some(&value) {
                return;
            }
            if worker
                .feedback
                .push(Outgoing::Standard(target, value))
                .is_ok()
            {
                self.last.insert(target, value);
            } else {
                ctx.request_repaint_after(Duration::from_millis(10));
            }
        };
        let seek = std::mem::take(&mut self.seek_feedback) || !p.playing;
        for (_, target) in TRANSPORT {
            if target != Target::Seek || seek {
                if let Some(value) = target.value(p) {
                    emit(target, value);
                }
            }
        }
        let track_count = p.tracks.len().min(prowave_engine::MAX_TRACKS);
        for i in 0..track_count.max(self.last_track_count) {
            for kind in TrackControl::ALL {
                let target = Target::Track(i, kind);
                emit(target, target.value(p).unwrap_or(0.0));
            }
        }
        self.last_track_count = track_count;
        self.last
            .retain(|target, _| !matches!(*target, Target::Track(i, _) if i >= track_count));
        self.learned
            .retain(|path, _| p.osc_bindings.contains_key(path));
        for (path, &binding) in &p.osc_bindings {
            let Some(value) = Target::from(binding).value(p) else {
                continue;
            };
            if self.learned.get(path) != Some(&(binding, value)) {
                if worker
                    .feedback
                    .push(Outgoing::Learned(path.clone(), value))
                    .is_ok()
                {
                    self.learned.insert(path.clone(), (binding, value));
                } else {
                    ctx.request_repaint_after(Duration::from_millis(10));
                }
            }
        }
        worker.thread.thread().unpark();
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use crate::control_surface::Gestures;
    use crate::model::{AutoMode, AutoTarget, Insert, TrackKind};
    use std::time::Instant;

    fn apply(
        gestures: &mut Gestures,
        p: &mut Project,
        (target, input): (Target, Input),
        at: Instant,
    ) {
        gestures.apply(p, target, input, at, |p, action| {
            p.playing = true;
            p.recording |= action == Target::Record;
        });
    }

    fn bundle(values: &[(&str, f32)]) -> Vec<u8> {
        let mut bytes = b"#bundle\0\0\0\0\0\0\0\0\x01".to_vec();
        let mut packet = Vec::new();
        for (name, value) in values {
            encode(name, *value, &mut packet);
            bytes.extend_from_slice(&(packet.len() as u32).to_be_bytes());
            bytes.extend_from_slice(&packet);
        }
        bytes
    }

    #[test]
    fn loopback_udp_dispatch_and_changed_only_feedback() {
        let peer = UdpSocket::bind("127.0.0.1:0").unwrap();
        let config = Config {
            enabled: true,
            listen_port: 0,
            send_port: peer.local_addr().unwrap().port(),
            ..Config::default()
        };
        let ctx = egui::Context::default();
        let mut state = State::default();
        let deadline = Instant::now() + Duration::from_secs(3);
        let address = loop {
            state.poll(&ctx, &config);
            match &state.status {
                Status::Listening(addr) => break *addr,
                Status::Error(err) => panic!("{err}"),
                _ => {}
            }
            assert!(Instant::now() < deadline, "OSC listener startup timed out");
            thread::sleep(Duration::from_millis(5));
        };
        let actions = [
            ("/transport/play", 1.0),
            ("/transport/bpm", 99.0),
            ("/transport/cycle", 1.0),
            ("/transport/seek", 12.0),
            ("/transport/record", 1.0),
            ("/track/1/mute", 1.0),
            ("/track/1/solo", 1.0),
            ("/track/1/arm", 1.0),
            ("/track/1/pan", -0.5),
            ("/track/1/volume", 0.75),
            ("/master/volume", 0.25),
        ];
        peer.send_to(&bundle(&actions), address).unwrap();
        let mut processed = 0;
        let mut p = Project::empty();
        let mut gestures = Gestures::default();
        while processed < actions.len() {
            for message in state.poll(&ctx, &config) {
                let input = state.target(&mut p, message).unwrap();
                apply(&mut gestures, &mut p, input, Instant::now());
                processed += 1;
            }
            assert!(Instant::now() < deadline, "OSC dispatch timed out");
            thread::sleep(Duration::from_millis(5));
        }
        assert!(p.playing && p.recording && p.cycle);
        assert_eq!(
            (p.tempo, p.position_beats, p.master_vol),
            (99.0, 12.0, 0.25)
        );
        assert!(p.tracks[0].mute && p.tracks[0].solo && p.tracks[0].rec);
        assert_eq!(p.tracks[0].pan, -0.5);

        peer.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
        state.feedback(&ctx, &p);
        let mut packet = [0; 512];
        let mut feedback = HashMap::new();
        for _ in 0..12 {
            let (len, _) = peer.recv_from(&mut packet).unwrap();
            let mut messages = Vec::new();
            decode(&packet[..len], 0, &mut messages).unwrap();
            let message = messages.pop().unwrap();
            feedback.insert(message.address, message.value);
        }
        for (path, value) in actions {
            match feedback.get(path) {
                Some(Argument::Float(v)) => assert!((v - value).abs() < 0.0001, "{path}"),
                other => panic!("{path}: {other:?}"),
            }
        }
        assert_eq!(feedback["/transport/stop"], Argument::Float(0.0));
        p.tracks[0].solo = false;
        state.feedback(&ctx, &p);
        let (len, _) = peer.recv_from(&mut packet).unwrap();
        let mut messages = Vec::new();
        decode(&packet[..len], 0, &mut messages).unwrap();
        assert_eq!(
            messages,
            [Message {
                address: "/track/1/solo".into(),
                value: Argument::Float(0.0)
            }]
        );
        peer.set_read_timeout(Some(Duration::from_millis(90)))
            .unwrap();
        state.feedback(&ctx, &p);
        assert!(peer.recv_from(&mut packet).is_err());
        let stop = state
            .target(
                &mut p,
                Message {
                    address: "/transport/stop".into(),
                    value: Argument::Trigger,
                },
            )
            .unwrap();
        apply(&mut gestures, &mut p, stop, Instant::now());
        assert!(!p.playing && !p.recording && p.position_beats == 12.0);
    }

    #[test]
    fn learn_binds_only_floats_and_records_macro_and_fx_automation() {
        let mut p = Project::empty();
        p.playing = true;
        p.position_beats = 2.0;
        p.tracks[0].auto.mode = AutoMode::Touch;
        p.tracks[0]
            .inserts
            .push(Insert::new(prowave_engine::FxKind::Compressor));
        let fx = OscTarget::Fx {
            track: 0,
            slot: 0,
            param: 0,
        };
        let mut state = State {
            learn: Some(fx),
            ..State::default()
        };
        let mut gestures = Gestures::default();
        let now = Instant::now();
        assert!(state
            .target(
                &mut p,
                Message {
                    address: "/desk/threshold".into(),
                    value: Argument::Integer(1)
                }
            )
            .is_none());
        assert!(state
            .target(
                &mut p,
                Message {
                    address: "/transport/bpm".into(),
                    value: Argument::Float(120.0)
                }
            )
            .is_some());
        assert_eq!(state.learn, Some(fx));
        let input = state
            .target(
                &mut p,
                Message {
                    address: "/desk/threshold".into(),
                    value: Argument::Float(0.25),
                },
            )
            .unwrap();
        apply(&mut gestures, &mut p, input, now);
        let lane = AutoTarget::Fx { slot: 0, param: 0 };
        assert_eq!(p.tracks[0].auto.held, Some(lane));
        assert!((p.tracks[0].auto.lane(lane)[0].value - 0.25).abs() < 1e-5);
        gestures.release(
            &mut p,
            &egui::Context::default(),
            now + Duration::from_secs(1),
        );
        assert!(p.tracks[0].auto.held.is_none());
        assert_eq!(p.osc_bindings["/desk/threshold"], fx);

        let m = OscTarget::Macro { track: 0, knob: 0 };
        for mode in [AutoMode::Latch, AutoMode::Write] {
            p.tracks[0].auto.mode = mode;
            state.learn = Some(m);
            let input = state
                .target(
                    &mut p,
                    Message {
                        address: "/desk/tone".into(),
                        value: Argument::Float(0.6),
                    },
                )
                .unwrap();
            apply(&mut gestures, &mut p, input, now);
            let held = p.tracks[0].auto.held.unwrap();
            assert!(!p.tracks[0].auto.lane(held).is_empty());
            gestures.release(
                &mut p,
                &egui::Context::default(),
                now + Duration::from_secs(1),
            );
            assert_eq!(p.tracks[0].auto.held, Some(held));
        }
        p.playing = false;
        crate::automation::tick(&mut p);
        assert!(p.tracks[0].auto.held.is_none());
        assert_eq!(p.osc_bindings["/desk/tone"], m);
        let doc = crate::project_io::to_doc(&p).0;
        let bytes = serde_json::to_vec(&doc).unwrap();
        let doc = serde_json::from_slice(&bytes).unwrap();
        let view = egui::Context::default();
        let (loaded, _) = crate::project_io::from_doc(&doc, std::path::Path::new("."), &view);
        assert_eq!(loaded.osc_bindings, p.osc_bindings);
    }

    #[test]
    fn malformed_packets_are_not_interpreted_as_controls() {
        let mut messages = Vec::new();
        let mut bytes = bundle(&[("/track/1/pan", f32::NAN)]);
        assert!(decode(&bytes, 0, &mut messages).is_none() && messages.is_empty());
        encode("/invalid/*", 1.0, &mut bytes);
        assert!(decode(&bytes, 0, &mut messages).is_none() && messages.is_empty());
        let bytes = bundle(&[("/transport/play", 1.0)]);
        assert!(decode(&bytes[..bytes.len() - 4], 0, &mut messages).is_none());
    }

    #[test]
    fn learned_targets_follow_tracks_into_stacks_and_drop_on_deletion() {
        let mut p = Project::empty();
        p.add_track(TrackKind::Instrument);
        p.add_track(TrackKind::Instrument);
        p.osc_bindings
            .insert("/desk/tone".into(), OscTarget::Macro { track: 1, knob: 1 });
        let stack = p.create_track_stack(&[0, 2], false).unwrap();
        assert_eq!(stack, 0);
        assert_eq!(
            p.osc_bindings["/desk/tone"],
            OscTarget::Macro { track: 3, knob: 1 }
        );
        assert!(p.release_track_stack(stack));
        assert_eq!(
            p.osc_bindings["/desk/tone"],
            OscTarget::Macro { track: 2, knob: 1 }
        );
        assert!(p.delete_track(2));
        assert!(p.osc_bindings.is_empty());
    }
}
