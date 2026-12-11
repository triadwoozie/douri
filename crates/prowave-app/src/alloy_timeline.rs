//! Newline-delimited timeline messages. The legacy Alloy connection keeps its own framing.

use super::{
    Fps, FramePosition, StateSnapshot, SyncMarker, SyncStatus, TransportSync, UiUpdate,
    MAX_FRAME_BYTES, PROTOCOL_VERSION, QUEUE_CAPACITY,
};
use crate::{model::Project, otio};
use rtrb::Producer;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};
use std::io::{self, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicU8, Ordering};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Link {
    pub active: AtomicBool,
    pub timeline: Mutex<Option<otio::Timeline>>,
    outgoing: Mutex<VecDeque<LocalChange>>,
}

struct LocalChange {
    transport: Option<(TransportSync, TransportSync)>,
    markers: Option<Message>,
}

impl Link {
    pub fn publish(
        &self,
        previous: &StateSnapshot,
        local: &StateSnapshot,
        transport_owner: bool,
    ) -> Result<(), String> {
        let transport = (transport_owner && previous.transport != local.transport)
            .then(|| (previous.transport.clone(), local.transport.clone()));
        let markers = marker_delta(&previous.markers, &local.markers);
        if transport.is_some() || markers.is_some() {
            let mut queue = self.outgoing.lock().map_err(|error| error.to_string())?;
            if queue.len() == QUEUE_CAPACITY {
                return Err("Alloy editorial send queue is full".into());
            }
            queue.push_back(LocalChange { transport, markers });
        }
        Ok(())
    }
}

#[derive(Debug, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload")]
enum Message {
    Hello,
    Ack {
        fps: Fps,
    },
    Play,
    Stop,
    SeekFrame(FramePosition),
    SeekSeconds {
        seconds: f64,
    },
    SetTempoBpm {
        bpm: f32,
    },
    SetFrameRate {
        fps: Fps,
    },
    SetLoopRange {
        enabled: bool,
        start: Option<FramePosition>,
        end: Option<FramePosition>,
    },
    Heartbeat,
    PushOtioSnapshot {
        timeline: Box<otio::Timeline>,
    },
    PullOtioSnapshot,
    SyncMarkers {
        #[serde(default)]
        upsert: Vec<SyncMarker>,
        #[serde(default)]
        remove: Vec<SyncMarker>,
    },
}

#[derive(Debug, Serialize, Deserialize)]
struct Line {
    protocol_version: u16,
    origin: String,
    seq: u64,
    #[serde(flatten)]
    message: Message,
}

fn valid_origin(origin: &str) -> bool {
    !origin.is_empty()
        && origin.len() <= 128
        && origin
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

#[derive(Default)]
struct Reader {
    bytes: Vec<u8>,
}

impl Reader {
    fn read(&mut self, socket: &mut impl Read) -> Result<Vec<Line>, String> {
        let mut buffer = [0; 8192];
        match socket.read(&mut buffer) {
            Ok(0) => return Err("editorial peer disconnected".into()),
            Ok(n) => self.bytes.extend_from_slice(&buffer[..n]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) => {}
            Err(e) => return Err(e.to_string()),
        }
        let mut messages = Vec::new();
        let mut used = 0;
        for part in self.bytes.split_inclusive(|&b| b == b'\n') {
            if part.last() != Some(&b'\n') {
                break;
            }
            if part.len() > MAX_FRAME_BYTES + 1 {
                return Err("editorial JSON line is too large".into());
            }
            let decoded = serde_json::from_slice(part).map_err(|error| error.to_string())?;
            messages.push(decoded);
            used += part.len();
        }
        self.bytes.drain(..used);
        if self.bytes.len() > MAX_FRAME_BYTES {
            return Err("editorial JSON line is too large".into());
        }
        Ok(messages)
    }
}

struct Writer<'a> {
    origin: &'a str,
    seq: u64,
    pending: VecDeque<Vec<u8>>,
    offset: usize,
}

impl Writer<'_> {
    fn send(&mut self, message: Message) -> Result<(), String> {
        if self.pending.len() >= QUEUE_CAPACITY {
            return Err("editorial peer is not reading updates".into());
        }
        self.seq = self
            .seq
            .checked_add(1)
            .ok_or("editorial session sequence exhausted")?;
        let mut bytes = serde_json::to_vec(&Line {
            protocol_version: PROTOCOL_VERSION,
            origin: self.origin.to_owned(),
            seq: self.seq,
            message,
        })
        .map_err(|e| e.to_string())?;
        if bytes.len() > MAX_FRAME_BYTES {
            return Err("editorial update exceeds the 1 MiB limit".into());
        }
        bytes.push(b'\n');
        self.pending.push_back(bytes);
        Ok(())
    }

    fn flush(&mut self, socket: &mut impl Write) -> Result<(), String> {
        while let Some(bytes) = self.pending.front() {
            match socket.write(&bytes[self.offset..]) {
                Ok(0) => return Err("editorial peer disconnected".into()),
                Ok(n) => self.offset += n,
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                    ) =>
                {
                    break;
                }
                Err(e) => return Err(e.to_string()),
            }
            if self.offset == bytes.len() {
                self.offset = 0;
                self.pending.pop_front();
            }
        }
        Ok(())
    }
}

#[derive(Debug)]
pub(super) enum Edit {
    Playing(bool),
    Frame(FramePosition),
    Seconds(f64),
    Tempo(f32),
    Rate(SmpteRate),
    Loop {
        enabled: bool,
        range: Option<(FramePosition, FramePosition)>,
    },
    Markers {
        upsert: Vec<SyncMarker>,
        remove: Vec<SyncMarker>,
    },
}

use prowave_engine::SmpteRate;

impl Edit {
    pub fn apply(self, project: &mut Project) {
        match self {
            Self::Playing(playing) => {
                project.playing = playing;
                if !playing {
                    project.recording = false;
                    project.counting_in = false;
                }
            }
            Self::Frame(at) => {
                project.position_beats = super::frame_to_beat(at.frame, at.subframe, project);
            }
            Self::Seconds(seconds) => project.position_beats = project.tempo_map().beat_at(seconds),
            Self::Tempo(bpm) => {
                let at = project.position_beats;
                let seconds = project.tempo_map().seconds_at(at);
                project.set_tempo_at(at, bpm);
                project.position_beats = project.tempo_map().beat_at(seconds);
            }
            Self::Rate(rate) => {
                let seconds =
                    project.smpte_offset_frames() as f64 / project.smpte_rate.frames_per_second();
                let start = rate.smpte_of_frames((seconds * rate.frames_per_second()).round());
                project.smpte_start = [start.h, start.m, start.s, start.f];
                project.smpte_rate = rate;
            }
            Self::Loop { enabled, range } => {
                if let Some((start, end)) = range {
                    project.cycle_start =
                        super::frame_to_beat(start.frame, start.subframe, project);
                    project.cycle_end = super::frame_to_beat(end.frame, end.subframe, project);
                }
                project.cycle = enabled && project.cycle_end > project.cycle_start;
            }
            Self::Markers { upsert, remove } => {
                let mut current = super::snapshot(project).markers;
                current.retain(|m| !remove.iter().chain(&upsert).any(|r| key(m) == key(r)));
                current.extend(upsert);
                super::apply_markers(project, current);
            }
        }
    }
}

fn edit(message: Message) -> Result<Option<UiUpdate>, String> {
    let update = match message {
        Message::Play => Edit::Playing(true),
        Message::Stop => Edit::Playing(false),
        Message::SeekFrame(at) if super::valid_position(at) => Edit::Frame(at),
        Message::SeekSeconds { seconds } if seconds.is_finite() && seconds >= 0.0 => {
            Edit::Seconds(seconds)
        }
        Message::SetTempoBpm { bpm }
            if (crate::model::MIN_BPM..=crate::model::MAX_BPM).contains(&bpm) =>
        {
            Edit::Tempo(bpm)
        }
        Message::SetFrameRate { fps } => {
            Edit::Rate(super::smpte_rate(fps).ok_or("unsupported editorial frame rate")?)
        }
        Message::SetLoopRange {
            enabled,
            start,
            end,
        } => {
            let range = match (start, end) {
                (Some(start), Some(end))
                    if super::valid_position(start)
                        && super::valid_position(end)
                        && (start.frame, start.subframe) < (end.frame, end.subframe) =>
                {
                    Some((start, end))
                }
                (None, None) if !enabled => None,
                _ => return Err("invalid editorial loop range".into()),
            };
            Edit::Loop { enabled, range }
        }
        Message::SyncMarkers { upsert, remove }
            if super::valid_markers(&upsert) && super::valid_markers(&remove) =>
        {
            Edit::Markers { upsert, remove }
        }
        Message::PushOtioSnapshot { timeline } => {
            return timeline
                .prepare(None)
                .map(|prepared| Some(UiUpdate::Editorial(prepared)));
        }
        Message::Heartbeat => return Ok(None),
        _ => return Err("invalid editorial command".into()),
    };
    Ok(Some(UiUpdate::Editor(update)))
}

fn key(m: &SyncMarker) -> (i64, u64, &str) {
    let sub = (m.subframe * 1e6).round() as u64;
    (
        m.frame.saturating_add((sub / 1_000_000) as i64),
        sub % 1_000_000,
        &m.label,
    )
}

fn marker_delta(previous: &[SyncMarker], current: &[SyncMarker]) -> Option<Message> {
    if previous == current {
        return None;
    }
    let old: HashMap<_, _> = previous.iter().map(|m| (key(m), m)).collect();
    let new: HashMap<_, _> = current.iter().map(|m| (key(m), m)).collect();
    let upsert = current
        .iter()
        .filter(|m| old.get(&key(m)).is_none_or(|old| *old != *m))
        .cloned()
        .collect();
    let remove = previous
        .iter()
        .filter(|m| !new.contains_key(&key(m)))
        .cloned()
        .collect();
    Some(Message::SyncMarkers { upsert, remove })
}

fn publish_transport(
    writer: &mut Writer<'_>,
    previous: &super::TransportSync,
    current: &super::TransportSync,
) -> Result<(), String> {
    if current.fps != previous.fps {
        writer.send(Message::SetFrameRate { fps: current.fps })?;
    }
    if current.tempo_bpm != previous.tempo_bpm {
        writer.send(Message::SetTempoBpm {
            bpm: current.tempo_bpm as f32,
        })?;
    }
    if (current.loop_enabled, current.loop_in, current.loop_out)
        != (previous.loop_enabled, previous.loop_in, previous.loop_out)
    {
        writer.send(Message::SetLoopRange {
            enabled: current.loop_enabled,
            start: current.loop_in,
            end: current.loop_out,
        })?;
    }
    if (current.frame, current.subframe) != (previous.frame, previous.subframe) {
        writer.send(Message::SeekFrame(FramePosition {
            frame: current.frame,
            subframe: current.subframe,
        }))?;
    }
    let playing = super::TransportState::Playing;
    if (current.state == playing) != (previous.state == playing) {
        writer.send(if current.state == super::TransportState::Playing {
            Message::Play
        } else {
            Message::Stop
        })?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(super) fn serve(
    stream: &mut (impl Read + Write),
    origin: &str,
    link: &Link,
    latest: &Mutex<super::StateSnapshot>,
    resync: &AtomicU64,
    status: &AtomicU8,
    local_writer: &AtomicBool,
    updates: &mut Producer<UiUpdate>,
) -> Result<(), String> {
    let mut reader = Reader::default();
    let mut writer = Writer {
        origin,
        seq: 0,
        pending: VecDeque::new(),
        offset: 0,
    };
    let mut peer: Option<(String, u64)> = None;
    let mut last_rx = Instant::now();
    let mut last_tx = Instant::now();
    let mut last_pull = resync.load(Ordering::Acquire);
    while status.load(Ordering::Acquire) != SyncStatus::Disconnected as u8 {
        for line in reader.read(stream)? {
            if line.protocol_version != PROTOCOL_VERSION || !valid_origin(&line.origin) {
                return Err("incompatible Alloy editorial handshake".into());
            }
            if line.origin == origin || line.seq == 0 {
                continue;
            }
            if let Some((peer_origin, last_seq)) = &mut peer {
                if *peer_origin != line.origin || line.seq <= *last_seq {
                    continue;
                }
                *last_seq = line.seq;
            } else {
                if !matches!(line.message, Message::Hello) {
                    return Err("editorial peer must begin with Hello".into());
                }
                link.outgoing
                    .lock()
                    .map_err(|error| error.to_string())?
                    .clear();
                let fps = latest.lock().map_err(|e| e.to_string())?.transport.fps;
                writer.send(Message::Ack { fps })?;
                peer = Some((line.origin, line.seq));
                link.active.store(true, Ordering::Release);
                status.store(SyncStatus::Synced as u8, Ordering::Release);
                last_rx = Instant::now();
                continue;
            }
            last_rx = Instant::now();
            if matches!(line.message, Message::PullOtioSnapshot) {
                send_snapshot(&mut writer, link)?;
            } else if let Some(update) = edit(line.message)? {
                if matches!(&update, UiUpdate::Editor(edit) if !matches!(edit, Edit::Markers { .. }))
                {
                    local_writer.store(false, Ordering::Release);
                }
                updates
                    .push(update)
                    .map_err(|_| "editorial update queue is full")?;
            }
        }
        if last_rx.elapsed() > Duration::from_secs(if peer.is_some() { 10 } else { 3 }) {
            return Err("editorial peer timed out".into());
        }
        if peer.is_some() {
            let outgoing = {
                let mut queue = link.outgoing.lock().map_err(|error| error.to_string())?;
                std::mem::take(&mut *queue)
            };
            for change in outgoing {
                if let Some((previous, current)) = change.transport {
                    publish_transport(&mut writer, &previous, &current)?;
                }
                if let Some(delta) = change.markers {
                    writer.send(delta)?;
                }
            }
            let pull = resync.load(Ordering::Acquire);
            if last_pull != pull {
                send_snapshot(&mut writer, link)?;
                last_pull = pull;
            }
            if last_tx.elapsed() >= Duration::from_secs(2) {
                writer.send(Message::Heartbeat)?;
                last_tx = Instant::now();
            }
        }
        writer.flush(stream)?;
        std::thread::sleep(Duration::from_millis(4));
    }
    Ok(())
}

fn send_snapshot(writer: &mut Writer<'_>, link: &Link) -> Result<(), String> {
    let timeline = link
        .timeline
        .lock()
        .map_err(|e| e.to_string())?
        .clone()
        .ok_or("editorial timeline is unavailable")?;
    writer.send(Message::PushOtioSnapshot {
        timeline: Box::new(timeline),
    })
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use crate::alloy_sync::{snapshot, MarkerKind, SyncService};
    use std::io::{BufRead, BufReader};
    use std::os::unix::net::UnixStream;
    use std::sync::atomic::Ordering::Acquire;
    use std::sync::Arc;

    fn send(stream: &mut UnixStream, origin: &str, seq: u64, message: Message) {
        serde_json::to_writer(
            &mut *stream,
            &Line {
                protocol_version: PROTOCOL_VERSION,
                origin: origin.into(),
                seq,
                message,
            },
        )
        .unwrap();
        stream.write_all(b"\n").unwrap();
    }

    fn receive(stream: &mut BufReader<UnixStream>) -> Line {
        let mut line = String::new();
        stream.read_line(&mut line).unwrap();
        serde_json::from_str(&line).unwrap()
    }

    #[test]
    fn loopback_exchanges_edits_without_echoing_and_retains_concurrent_local_markers() {
        let (mut socket, mut server) = UnixStream::pair().unwrap();
        server.set_nonblocking(true).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let mut reader = BufReader::new(socket.try_clone().unwrap());
        let mut project = Project::empty();
        project.tempo = 120.0;
        project.smpte_start = [0; 4];
        let (mut update_tx, update_rx) = rtrb::RingBuffer::new(8);
        let mut service = SyncService::default();
        service.updates = update_rx;
        let server_link = Arc::clone(&service.editor);
        let server_latest = Arc::clone(&service.latest);
        let server_resync = Arc::clone(&service.resync);
        let server_status = Arc::clone(&service.status);
        let server_writer = Arc::clone(&service.local_writer);
        *service.latest.lock().unwrap() = snapshot(&project);
        service.last_published = Some(snapshot(&project));
        *service.editor.timeline.lock().unwrap() =
            Some(otio::from_project(&project, false).unwrap());
        service
            .status
            .store(SyncStatus::Listening as u8, Ordering::Release);
        service.worker = Some(std::thread::spawn(move || {
            serve(
                &mut server,
                "douri",
                &server_link,
                &server_latest,
                &server_resync,
                &server_status,
                &server_writer,
                &mut update_tx,
            )
            .unwrap();
        }));

        send(&mut socket, "alloy", 1, Message::Hello);
        let ack = receive(&mut reader);
        assert_eq!((ack.origin.as_str(), ack.seq), ("douri", 1));
        assert!(matches!(ack.message, Message::Ack { .. }));
        let fps = project.smpte_rate.frames_per_second();
        send(
            &mut socket,
            "alloy",
            2,
            Message::SeekFrame(FramePosition {
                frame: (fps * 4.0) as i64,
                subframe: 0.125,
            }),
        );
        send(
            &mut socket,
            "alloy",
            2,
            Message::SeekSeconds { seconds: 99.0 },
        );
        send(
            &mut socket,
            "douri",
            3,
            Message::SeekSeconds { seconds: 98.0 },
        );
        send(
            &mut socket,
            "alloy",
            3,
            Message::SyncMarkers {
                upsert: vec![SyncMarker {
                    frame: 40,
                    subframe: 0.2,
                    label: "Remote cut".into(),
                    kind: MarkerKind::Cut,
                    color: None,
                }],
                remove: vec![],
            },
        );
        let deadline = Instant::now() + Duration::from_secs(1);
        while service.updates.slots() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(2));
        }
        assert_eq!(service.updates.slots(), 2);
        project.markers.push(crate::model::Marker {
            name: "Local cut".into(),
            beat: 1.0,
            color: crate::theme::ACCENT_CYAN,
        });
        let ctx = egui::Context::default();
        assert!(service.update_project(&mut project, &ctx));
        assert!((project.position_beats - (8.0 + 0.25 / fps)).abs() < 1e-8);
        assert_eq!(project.markers.len(), 2);
        assert_eq!(service.status.load(Acquire), SyncStatus::Synced as u8);
        assert!(matches!(receive(&mut reader).message,
            Message::SyncMarkers { upsert, remove }
                if upsert.len() == 1 && upsert[0].label == "Local cut" && remove.is_empty()));

        send(&mut socket, "alloy", 4, Message::PullOtioSnapshot);
        let pull = receive(&mut reader);
        assert_eq!(pull.seq, 3);
        let Message::PushOtioSnapshot { timeline } = pull.message else {
            panic!("expected an OTIO snapshot");
        };
        let mut follower = Project::empty();
        follower.smpte_start = project.smpte_start;
        assert_eq!(
            timeline
                .prepare(None)
                .unwrap()
                .apply(&mut follower, &ctx, true)
                .unwrap(),
            2
        );
        project.position_beats = 18.0;
        service.update_project(&mut project, &ctx);
        assert!(matches!(receive(&mut reader).message,
            Message::SeekFrame(at) if at.frame == (fps * 9.0) as i64));
        service.stop();
    }
}
