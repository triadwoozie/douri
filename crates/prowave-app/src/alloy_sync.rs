//! Local Alloy transport bridge. All socket work runs on this worker, never in the audio
//! callback; changes return to the project thread through a bounded SPSC queue.

#[path = "alloy_timeline.rs"]
mod editor;

use prowave_engine::{Smpte, SmpteRate};
use rtrb::{Consumer, Producer, RingBuffer};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicU8, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::Duration;

pub const PROTOCOL_VERSION: u16 = 1;
pub const MAX_FRAME_BYTES: usize = 1024 * 1024;
const QUEUE_CAPACITY: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TransportState {
    Playing,
    Paused,
    #[default]
    Stopped,
}

fn smpte_rate(fps: Fps) -> Option<SmpteRate> {
    SmpteRate::ALL
        .into_iter()
        .find(|&rate| Fps::from(rate) == fps)
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct FramePosition {
    pub frame: i64,
    pub subframe: f64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SyncMarker {
    pub frame: i64,
    pub subframe: f64,
    pub label: String,
    pub kind: MarkerKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[u8; 4]>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MarkerKind {
    #[default]
    Cue,
    Cut,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Fps {
    pub numerator: u32,
    pub denominator: u32,
    pub drop_frame: bool,
}

impl From<SmpteRate> for Fps {
    fn from(rate: SmpteRate) -> Self {
        let (numerator, denominator) = rate.fraction();
        Self {
            numerator,
            denominator,
            drop_frame: rate.is_drop_frame(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TransportSync {
    pub state: TransportState,
    pub frame: i64,
    pub subframe: f64,
    pub loop_enabled: bool,
    pub loop_in: Option<FramePosition>,
    pub loop_out: Option<FramePosition>,
    pub tempo_bpm: f64,
    pub timecode_origin: [u8; 4],
    pub fps: Fps,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoseSource {
    pub id: String,
    pub matrix: [[f64; 4]; 4],
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SpatialPoseSync {
    pub revision: u64,
    pub listener: [[f64; 4]; 4],
    pub sources: Vec<PoseSource>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StateSnapshot {
    pub transport: TransportSync,
    pub markers: Vec<SyncMarker>,
    pub spatial_pose: Option<SpatialPoseSync>,
}

fn valid_position(position: FramePosition) -> bool {
    position.subframe.is_finite() && (0.0..1.0).contains(&position.subframe)
}

fn valid_transport(transport: &TransportSync) -> bool {
    transport.subframe.is_finite()
        && (0.0..1.0).contains(&transport.subframe)
        && transport.tempo_bpm.is_finite()
        && transport.loop_in.is_none_or(valid_position)
        && transport.loop_out.is_none_or(valid_position)
        && smpte_rate(transport.fps).is_some()
}

fn valid_markers(markers: &[SyncMarker]) -> bool {
    markers.len() <= 4096
        && markers.iter().all(|marker| {
            marker.label.len() <= 1024
                && marker.subframe.is_finite()
                && (0.0..1.0).contains(&marker.subframe)
        })
}

fn valid_pose(pose: &SpatialPoseSync) -> bool {
    pose.sources.len() <= 4096
        && pose
            .listener
            .iter()
            .flatten()
            .all(|value| value.is_finite())
        && pose.sources.iter().all(|source| {
            !source.id.is_empty()
                && source.id.len() <= 256
                && source
                    .matrix
                    .iter()
                    .flatten()
                    .all(|value| value.is_finite())
        })
}

/// Keep the planned `bpp-bridge` tagged message representation and add versioned sync messages.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", content = "payload", rename_all = "snake_case")]
pub enum BridgeMessage {
    Playhead {
        frame: i64,
        subframe: f64,
    },
    Marker {
        frame: i64,
        label: String,
    },
    AudioRole {
        track_id: u64,
        role: String,
    },
    Stem {
        track_id: u64,
        bwf_time_reference: u64,
        path: String,
    },
    Handshake {
        protocol_version: u16,
        session_id: String,
        capabilities: Vec<String>,
        sample_rate: u32,
        buffer_size: u32,
        smpte_origin: [u8; 4],
        fps: Fps,
    },
    TransportSync(TransportSync),
    MarkerSync {
        markers: Vec<SyncMarker>,
    },
    SpatialPoseSync(SpatialPoseSync),
    SnapshotRequest,
    StateSnapshot(StateSnapshot),
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    pub version: u16,
    pub message: BridgeMessage,
    #[serde(default)]
    pub seq: u64,
    #[serde(default)]
    pub revision: u64,
    #[serde(default)]
    pub session_id: String,
    #[serde(default)]
    pub project_id: String,
}

#[derive(Debug)]
pub enum BridgeError {
    Io(io::Error),
    Codec(serde_json::Error),
    EmptyFrame,
    FrameTooLarge(usize),
    UnsupportedVersion(u16),
}

impl std::fmt::Display for BridgeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "IPC I/O failed: {error}"),
            Self::Codec(error) => write!(f, "IPC message is invalid: {error}"),
            Self::EmptyFrame => f.write_str("IPC frame cannot be empty"),
            Self::FrameTooLarge(size) => write!(f, "IPC frame size {size} exceeds limit"),
            Self::UnsupportedVersion(version) => {
                write!(f, "IPC protocol version {version} is not supported")
            }
        }
    }
}

impl std::error::Error for BridgeError {}

impl From<io::Error> for BridgeError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<serde_json::Error> for BridgeError {
    fn from(error: serde_json::Error) -> Self {
        Self::Codec(error)
    }
}

pub fn encode_frame(envelope: &Envelope) -> Result<Vec<u8>, BridgeError> {
    let payload = serde_json::to_vec(envelope)?;
    if payload.is_empty() {
        return Err(BridgeError::EmptyFrame);
    }
    if payload.len() > MAX_FRAME_BYTES {
        return Err(BridgeError::FrameTooLarge(payload.len()));
    }
    let mut frame = Vec::with_capacity(payload.len() + 4);
    frame.extend_from_slice(&(payload.len() as u32).to_be_bytes());
    frame.extend_from_slice(&payload);
    Ok(frame)
}

pub fn write_message(writer: &mut impl Write, envelope: &Envelope) -> Result<(), BridgeError> {
    writer.write_all(&encode_frame(envelope)?)?;
    Ok(())
}

pub fn read_message(reader: &mut impl Read) -> Result<Envelope, BridgeError> {
    let mut length_bytes = [0; 4];
    reader.read_exact(&mut length_bytes)?;
    let length = u32::from_be_bytes(length_bytes) as usize;
    if length == 0 {
        return Err(BridgeError::EmptyFrame);
    }
    if length > MAX_FRAME_BYTES {
        return Err(BridgeError::FrameTooLarge(length));
    }
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload)?;
    decode_payload(&payload)
}

fn decode_payload(payload: &[u8]) -> Result<Envelope, BridgeError> {
    let envelope: Envelope = serde_json::from_slice(payload)?;
    if envelope.version != PROTOCOL_VERSION {
        return Err(BridgeError::UnsupportedVersion(envelope.version));
    }
    Ok(envelope)
}

#[derive(Default)]
struct FrameDecoder {
    bytes: Vec<u8>,
}

impl FrameDecoder {
    fn push(&mut self, input: &[u8]) -> Result<Vec<Envelope>, BridgeError> {
        if self.bytes.len().saturating_add(input.len()) > MAX_FRAME_BYTES + 4 {
            return Err(BridgeError::FrameTooLarge(
                self.bytes
                    .len()
                    .saturating_add(input.len())
                    .saturating_sub(4),
            ));
        }
        self.bytes.extend_from_slice(input);
        let mut messages = Vec::new();
        loop {
            if self.bytes.len() < 4 {
                break;
            }
            let size = u32::from_be_bytes(self.bytes[..4].try_into().expect("four bytes")) as usize;
            if size == 0 {
                return Err(BridgeError::EmptyFrame);
            }
            if size > MAX_FRAME_BYTES {
                return Err(BridgeError::FrameTooLarge(size));
            }
            if self.bytes.len() < size + 4 {
                break;
            }
            let envelope = decode_payload(&self.bytes[4..size + 4])?;
            self.bytes.drain(..size + 4);
            messages.push(envelope);
        }
        Ok(messages)
    }
}

#[derive(Default)]
struct SequenceGate {
    active_session: Option<String>,
    last_seq: u64,
    seen_sessions: HashSet<String>,
}

impl SequenceGate {
    fn accept(&mut self, envelope: &Envelope) -> bool {
        if let Some(active) = self.active_session.as_deref() {
            if active == envelope.session_id {
                if envelope.seq <= self.last_seq {
                    return false;
                }
                self.last_seq = envelope.seq;
                return true;
            }
        }
        let is_handshake = matches!(envelope.message, BridgeMessage::Handshake { .. });
        if !is_handshake || self.seen_sessions.contains(&envelope.session_id) {
            return false;
        }
        self.active_session = Some(envelope.session_id.clone());
        self.last_seq = envelope.seq;
        self.seen_sessions.insert(envelope.session_id.clone());
        true
    }
}

fn local_is_transport_writer(
    local_session: &str,
    peer_session: &str,
    peer_can_write: bool,
) -> bool {
    !peer_can_write || local_session < peer_session
}

#[derive(Default)]
struct PoseCoalescer {
    revision: Option<u64>,
    listener: Option<[[f64; 4]; 4]>,
    sources: HashMap<String, PoseSource>,
}

impl PoseCoalescer {
    fn push(&mut self, update: SpatialPoseSync) {
        if self
            .revision
            .is_some_and(|revision| update.revision < revision)
        {
            return;
        }
        self.revision = Some(update.revision);
        self.listener = Some(update.listener);
        self.sources = update
            .sources
            .into_iter()
            .map(|source| (source.id.clone(), source))
            .collect();
    }

    fn snapshot(&self) -> Option<SpatialPoseSync> {
        let mut sources: Vec<_> = self.sources.values().cloned().collect();
        sources.sort_by(|a, b| a.id.cmp(&b.id));
        Some(SpatialPoseSync {
            revision: self.revision?,
            listener: self.listener?,
            sources,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum SyncStatus {
    Disconnected = 0,
    Listening = 1,
    Synced = 2,
}

impl SyncStatus {
    fn load(value: u8) -> Self {
        match value {
            1 => Self::Listening,
            2 => Self::Synced,
            _ => Self::Disconnected,
        }
    }
}

enum UiUpdate {
    Transport(TransportSync),
    Markers(Vec<SyncMarker>),
    Spatial(SpatialPoseSync),
    Snapshot(StateSnapshot),
    Editor(editor::Edit),
    Editorial(crate::otio::Prepared),
}

pub struct SyncService {
    worker: Option<JoinHandle<()>>,
    status: Arc<AtomicU8>,
    updates: Consumer<UiUpdate>,
    latest: Arc<Mutex<StateSnapshot>>,
    resync: Arc<AtomicU64>,
    revision: Arc<AtomicU64>,
    local_writer: Arc<std::sync::atomic::AtomicBool>,
    editor: Arc<editor::Link>,
    editor_tempo: Vec<crate::model::TempoPoint>,
    last_published: Option<StateSnapshot>,
    session_id: String,
    project_id: String,
    error: Option<String>,
    spatial_pose: Option<SpatialPoseSync>,
}

impl Default for SyncService {
    fn default() -> Self {
        let (_, updates) = RingBuffer::new(QUEUE_CAPACITY);
        Self {
            worker: None,
            status: Arc::new(AtomicU8::new(SyncStatus::Disconnected as u8)),
            updates,
            latest: Arc::new(Mutex::new(StateSnapshot {
                transport: TransportSync {
                    state: TransportState::Stopped,
                    frame: 0,
                    subframe: 0.0,
                    loop_enabled: false,
                    loop_in: None,
                    loop_out: None,
                    tempo_bpm: 120.0,
                    timecode_origin: [0; 4],
                    fps: Fps {
                        numerator: 24,
                        denominator: 1,
                        drop_frame: false,
                    },
                },
                markers: Vec::new(),
                spatial_pose: None,
            })),
            resync: Arc::new(AtomicU64::new(0)),
            revision: Arc::new(AtomicU64::new(0)),
            local_writer: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            editor: Arc::new(editor::Link::default()),
            editor_tempo: Vec::new(),
            last_published: None,
            session_id: String::new(),
            project_id: String::new(),
            error: None,
            spatial_pose: None,
        }
    }
}

impl SyncService {
    pub fn status(&self) -> SyncStatus {
        SyncStatus::load(self.status.load(Ordering::Acquire))
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn latest_spatial_pose(&self) -> Option<&SpatialPoseSync> {
        self.spatial_pose.as_ref()
    }

    pub fn publish_spatial_pose(&mut self, pose: SpatialPoseSync) {
        if self
            .spatial_pose
            .as_ref()
            .is_none_or(|current| pose.revision >= current.revision)
        {
            self.spatial_pose = Some(pose);
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.worker.is_some()
    }

    pub fn toggle(&mut self, project: &crate::model::Project, sample_rate: u32, buffer_size: u32) {
        if self.is_enabled() {
            self.stop();
        } else if let Err(error) = self.start(project, sample_rate, buffer_size) {
            self.error = Some(error);
        }
    }

    pub fn resync(&self) {
        self.resync.fetch_add(1, Ordering::Release);
    }

    pub fn stop(&mut self) {
        if let Some(worker) = self.worker.take() {
            self.status
                .store(SyncStatus::Disconnected as u8, Ordering::Release);
            let _ = worker.join();
        }
    }

    pub fn update_project(
        &mut self,
        project: &mut crate::model::Project,
        ctx: &egui::Context,
    ) -> bool {
        if !self.is_enabled() {
            return false;
        }
        let editor_active = self.editor.active.load(Ordering::Acquire);
        let before_remote = (editor_active && !self.updates.is_empty()).then(|| snapshot(project));
        let mut received_remote_update = false;
        let mut received_markers = false;
        while let Ok(update) = self.updates.pop() {
            match update {
                UiUpdate::Transport(transport) => {
                    apply_transport(project, &transport);
                    received_remote_update = true;
                }
                UiUpdate::Markers(markers) => {
                    apply_markers(project, markers);
                    received_remote_update = true;
                    received_markers = true;
                }
                UiUpdate::Spatial(pose) => {
                    self.spatial_pose = Some(pose);
                    received_remote_update = true;
                }
                UiUpdate::Snapshot(state) => {
                    apply_transport(project, &state.transport);
                    apply_markers(project, state.markers);
                    self.spatial_pose = state.spatial_pose;
                    received_remote_update = true;
                    received_markers = true;
                }
                UiUpdate::Editor(edit) => {
                    received_markers |= matches!(edit, editor::Edit::Markers { .. });
                    edit.apply(project);
                    received_remote_update = true;
                }
                UiUpdate::Editorial(prepared) => {
                    match prepared.apply(project, ctx, true) {
                        Ok(_) => received_markers = true,
                        Err(error) => self.error = Some(error),
                    }
                    received_remote_update = true;
                }
            }
        }
        let mut snapshot = snapshot(project);
        snapshot.spatial_pose = self.spatial_pose.clone();
        let editorial_changed = self.last_published.as_ref().is_none_or(|last| {
            last.markers != snapshot.markers
                || last.transport.fps != snapshot.transport.fps
                || last.transport.timecode_origin != snapshot.transport.timecode_origin
        });
        if editor_active {
            let tempo = project.tempo_points();
            if editorial_changed || tempo != self.editor_tempo {
                self.editor_tempo = tempo;
                if let Ok(mut timeline) = self.editor.timeline.lock() {
                    match crate::otio::from_project(project, false) {
                        Ok(document) => *timeline = Some(document),
                        Err(error) => self.error = Some(error),
                    }
                }
            }
        } else {
            self.editor_tempo.clear();
        }
        if editor_active && (!received_remote_update || before_remote.is_some()) {
            if let Some(previous) = &self.last_published {
                let local = before_remote.as_ref().unwrap_or(&snapshot);
                let (before, after) = (&previous.transport, &local.transport);
                let discrete = before.state != after.state
                    || before.fps != after.fps
                    || before.loop_enabled != after.loop_enabled
                    || before.loop_in != after.loop_in
                    || before.loop_out != after.loop_out
                    || (before.frame != after.frame
                        && (after.state != TransportState::Playing
                            || before.frame.abs_diff(after.frame) > 12))
                    || self.editor_tempo.len() == 1 && before.tempo_bpm != after.tempo_bpm;
                if discrete && !received_remote_update {
                    self.local_writer.store(true, Ordering::Release);
                }
                if let Err(error) =
                    self.editor
                        .publish(previous, local, self.local_writer.load(Ordering::Acquire))
                {
                    self.error = Some(error);
                }
            }
        }
        if self.last_published.as_ref() != Some(&snapshot) {
            let marker_change = self
                .last_published
                .as_ref()
                .is_none_or(|last| last.markers != snapshot.markers);
            if let Ok(mut latest) = self.latest.lock() {
                *latest = snapshot.clone();
            }
            if !received_remote_update
                && (self.local_writer.load(Ordering::Acquire) || marker_change)
            {
                self.revision.fetch_add(1, Ordering::Release);
            }
            self.last_published = Some(snapshot);
        }
        received_markers
    }

    fn start(
        &mut self,
        project: &crate::model::Project,
        sample_rate: u32,
        buffer_size: u32,
    ) -> Result<(), String> {
        let (update_tx, updates) = RingBuffer::new(QUEUE_CAPACITY);
        let (status_tx, status_rx) = std::sync::mpsc::sync_channel(1);
        let status = Arc::new(AtomicU8::new(SyncStatus::Disconnected as u8));
        let latest = Arc::new(Mutex::new(snapshot(project)));
        let resync = Arc::new(AtomicU64::new(0));
        let revision = Arc::new(AtomicU64::new(1));
        let local_writer = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let editor = Arc::new(editor::Link::default());
        *editor.timeline.lock().map_err(|e| e.to_string())? =
            Some(crate::otio::from_project(project, false)?);
        let sequence = Arc::new(AtomicU64::new(0));
        let project_id = project.name.clone();
        let session_id = format!(
            "{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_err(|error| error.to_string())?
                .as_nanos()
        );
        let path = socket_path();
        let status_thread = Arc::clone(&status);
        let latest_thread = Arc::clone(&latest);
        let resync_thread = Arc::clone(&resync);
        let revision_thread = Arc::clone(&revision);
        let sequence_thread = Arc::clone(&sequence);
        let local_writer_thread = Arc::clone(&local_writer);
        let editor_thread = Arc::clone(&editor);
        let session_thread = session_id.clone();
        let project_thread = project_id.clone();
        let rate = project.smpte_rate;
        let origin = project.smpte_start;
        let worker = thread::Builder::new()
            .name("douri-alloy-sync".into())
            .spawn(move || {
                let result = run_server(
                    &path,
                    &session_thread,
                    &project_thread,
                    sample_rate,
                    buffer_size,
                    rate,
                    origin,
                    update_tx,
                    latest_thread,
                    resync_thread,
                    revision_thread,
                    sequence_thread,
                    local_writer_thread,
                    editor_thread,
                    Arc::clone(&status_thread),
                    &status_tx,
                );
                if let Err(error) = result {
                    let _ = status_tx.send(Err(error.clone()));
                    tracing::warn!("Alloy Sync stopped: {error}");
                    status_thread.store(SyncStatus::Disconnected as u8, Ordering::Release);
                }
            })
            .map_err(|error| format!("cannot start Alloy Sync: {error}"))?;

        match status_rx.recv_timeout(Duration::from_secs(2)) {
            Ok(Ok(())) => {
                self.updates = updates;
                self.status = status;
                self.latest = latest;
                self.resync = resync;
                self.revision = revision;
                self.local_writer = local_writer;
                self.editor = editor;
                self.worker = Some(worker);
                self.session_id = session_id;
                self.project_id = project_id;
                self.last_published = Some(snapshot(project));
                self.error = None;
                Ok(())
            }
            Ok(Err(error)) => {
                let _ = worker.join();
                Err(error)
            }
            Err(error) => {
                let _ = worker.join();
                Err(format!("Alloy Sync socket did not start: {error}"))
            }
        }
    }
}

impl Drop for SyncService {
    fn drop(&mut self) {
        self.stop();
    }
}

pub(crate) fn popover(
    ui: &mut egui::Ui,
    rect: egui::Rect,
    p: &mut crate::model::Project,
    s: &mut crate::UiState,
) {
    use crate::i18n::tr;
    use crate::theme;
    let status = s.alloy_sync.status();
    let label = if rect.width() >= 92.0 {
        tr("Alloy Sync")
    } else {
        phosphor_egui::regular::LINK_SIMPLE
    };
    let response = ui
        .put(
            rect,
            egui::Button::new(egui::RichText::new(label).size(11.5).color(
                if status == SyncStatus::Synced {
                    theme::ACCENT_EMERALD
                } else {
                    theme::TEXT
                },
            ))
            .fill(theme::CARD_BG)
            .corner_radius(12.0),
        )
        .on_hover_text(format!("{}: {}", tr("Alloy Sync"), status_label(status)));
    let popup = egui::Popup::from_toggle_button_response(&response);
    if s.open_alloy_popover {
        egui::Popup::open_id(ui.ctx(), egui::Popup::default_response_id(&response));
        s.open_alloy_popover = false;
    }
    popup.show(|ui| {
        ui.label(
            egui::RichText::new(tr("Alloy Sync"))
                .strong()
                .color(theme::TEXT),
        );
        sync_controls(ui, p, s);
    });
}

pub(crate) fn status_label(status: SyncStatus) -> &'static str {
    use crate::i18n::tr;
    match status {
        SyncStatus::Disconnected => tr("Disconnected"),
        SyncStatus::Listening => tr("Listening"),
        SyncStatus::Synced => tr("Synced"),
    }
}

pub(crate) fn sync_controls(
    ui: &mut egui::Ui,
    p: &mut crate::model::Project,
    s: &mut crate::UiState,
) {
    use crate::i18n::{tr, trf};
    use crate::theme;
    ui.set_min_width(212.0);
    let status = s.alloy_sync.status();
    ui.label(status_label(status));
    let mut enabled = s.alloy_sync.is_enabled();
    if ui.checkbox(&mut enabled, tr("On")).changed() {
        crate::menus::apply("Alloy Sync", p, s);
    }
    ui.separator();
    let position = frame_position(p.position_beats, p);
    let rate = crate::project_io::smpte_rate_name(p.smpte_rate);
    ui.label(trf("{} fps", &[&rate]));
    ui.monospace(format!("{} / {}", p.timecode(), position.frame));
    if let Some(error) = s.alloy_sync.error() {
        ui.colored_label(theme::ACCENT_AMBER, error);
    }
    ui.separator();
    ui.add_enabled_ui(!s.otio_file.busy(), |ui| {
        if ui.button(tr("Import .otio…")).clicked() {
            s.otio_file.queued = Some(crate::otio::FileCommand::Import { audio: false });
            ui.close();
        }
        if ui.button(tr("Export .otio…")).clicked() {
            s.otio_file.queued = Some(crate::otio::FileCommand::Export);
            ui.close();
        }
    });
    if ui
        .add_enabled(
            status == SyncStatus::Synced,
            egui::Button::new(tr("Sync Markers")),
        )
        .clicked()
    {
        s.alloy_sync.resync();
    }
}

fn frame_position(beat: f64, project: &crate::model::Project) -> FramePosition {
    let frames = project.tempo_map().smpte_frames_at(
        beat.max(0.0),
        project.smpte_rate,
        project.smpte_offset_frames(),
    );
    let frames = if frames.abs() < 1e12 {
        (frames * 1e6).round() / 1e6
    } else {
        frames
    };
    let frame = frames.floor() as i64;
    FramePosition {
        frame,
        subframe: frames - frame as f64,
    }
}

fn snapshot(project: &crate::model::Project) -> StateSnapshot {
    let position = frame_position(project.position_beats, project);
    let transport = TransportSync {
        state: if project.playing {
            TransportState::Playing
        } else if project.position_beats > 0.0 {
            TransportState::Paused
        } else {
            TransportState::Stopped
        },
        frame: position.frame,
        subframe: position.subframe,
        loop_enabled: project.cycle,
        loop_in: project
            .cycle
            .then(|| frame_position(project.cycle_start, project)),
        loop_out: project
            .cycle
            .then(|| frame_position(project.cycle_end, project)),
        tempo_bpm: f64::from(project.tempo_at(project.position_beats)),
        timecode_origin: project.smpte_start,
        fps: project.smpte_rate.into(),
    };
    let markers = project
        .markers
        .iter()
        .map(|marker| {
            let position = frame_position(marker.beat, project);
            SyncMarker {
                frame: position.frame,
                subframe: position.subframe,
                label: marker.name.clone(),
                kind: MarkerKind::Cue,
                color: Some(marker.color.to_srgba_unmultiplied()),
            }
        })
        .collect();
    StateSnapshot {
        transport,
        markers,
        spatial_pose: None,
    }
}

fn frame_to_beat(frame: i64, subframe: f64, project: &crate::model::Project) -> f64 {
    if !subframe.is_finite() {
        return project.position_beats;
    }
    let origin = project.smpte_offset_frames() as f64;
    let rate = project.smpte_rate.frames_per_second();
    project
        .tempo_map()
        .beat_at((frame as f64 + subframe - origin) / rate)
}

fn apply_transport(project: &mut crate::model::Project, transport: &TransportSync) {
    if let Some(rate) = smpte_rate(transport.fps) {
        project.smpte_rate = rate;
        project.smpte_start = crate::project_io::valid_smpte_start(transport.timecode_origin, rate);
    }
    let position = frame_to_beat(transport.frame, transport.subframe, project);
    if transport.tempo_bpm.is_finite() {
        project.set_tempo_at(position, transport.tempo_bpm.clamp(5.0, 990.0) as f32);
    }
    project.position_beats = position;
    project.playing = transport.state == TransportState::Playing;
    project.cycle = transport.loop_enabled;
    if let Some(start) = transport.loop_in {
        project.cycle_start = frame_to_beat(start.frame, start.subframe, project);
    }
    if let Some(end) = transport.loop_out {
        project.cycle_end = frame_to_beat(end.frame, end.subframe, project);
    }
}

fn apply_markers(project: &mut crate::model::Project, markers: Vec<SyncMarker>) {
    let previous = std::mem::take(&mut project.markers);
    project.markers = markers
        .into_iter()
        .map(|marker| {
            let beat = frame_to_beat(marker.frame, marker.subframe, project);
            let color = marker
                .color
                .map(|[r, g, b, a]| egui::Color32::from_rgba_unmultiplied(r, g, b, a))
                .or_else(|| {
                    previous
                        .iter()
                        .find(|p| p.name == marker.label && (p.beat - beat).abs() < 1e-6)
                        .map(|p| p.color)
                })
                .unwrap_or_else(|| match marker.kind {
                    MarkerKind::Cue => crate::theme::ACCENT_BLUE,
                    MarkerKind::Cut => crate::theme::ACCENT_CYAN,
                });
            crate::model::Marker {
                beat,
                name: marker.label,
                color,
            }
        })
        .collect();
    project.tidy_markers();
}

pub fn frames_to_samples(
    position: FramePosition,
    origin: FramePosition,
    fps: Fps,
    sample_rate: u32,
) -> i64 {
    if fps.numerator == 0 || fps.denominator == 0 || sample_rate == 0 {
        return 0;
    }
    let exact_frames =
        position.frame.saturating_sub(origin.frame) as f64 + position.subframe - origin.subframe;
    (exact_frames * f64::from(sample_rate) * f64::from(fps.denominator) / f64::from(fps.numerator))
        .floor() as i64
}

fn socket_path() -> PathBuf {
    #[cfg(unix)]
    {
        PathBuf::from("/tmp/douri_blender.sock")
    }
    #[cfg(windows)]
    {
        PathBuf::from(r"\\.\pipe\douri_blender")
    }
}

#[cfg(unix)]
fn run_server(
    path: &Path,
    session_id: &str,
    project_id: &str,
    sample_rate: u32,
    buffer_size: u32,
    rate: SmpteRate,
    origin: [u8; 4],
    mut updates: Producer<UiUpdate>,
    latest: Arc<Mutex<StateSnapshot>>,
    resync: Arc<AtomicU64>,
    revision: Arc<AtomicU64>,
    sequence: Arc<AtomicU64>,
    local_writer: Arc<std::sync::atomic::AtomicBool>,
    editor: Arc<editor::Link>,
    status: Arc<AtomicU8>,
    ready: &std::sync::mpsc::SyncSender<Result<(), String>>,
) -> Result<(), String> {
    use std::os::unix::fs::{FileTypeExt, MetadataExt, PermissionsExt};
    use std::os::unix::net::{UnixListener, UnixStream};

    if let Some(parent) = path.parent() {
        if !parent.exists() {
            return Err(format!(
                "socket directory {} does not exist",
                parent.display()
            ));
        }
    }
    if let Ok(metadata) = std::fs::symlink_metadata(path) {
        if !metadata.file_type().is_socket() || metadata.uid() != unsafe { libc::geteuid() } {
            return Err(format!(
                "refusing to remove unowned or non-socket path {}",
                path.display()
            ));
        }
        match UnixStream::connect(path) {
            Ok(_) => return Err(format!("socket {} is already active", path.display())),
            Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => {
                std::fs::remove_file(path).map_err(|error| error.to_string())?;
            }
            Err(error) => return Err(format!("cannot verify stale socket: {error}")),
        }
    }
    let listener = UnixListener::bind(path).map_err(|error| error.to_string())?;
    let bound = std::fs::symlink_metadata(path).map_err(|error| error.to_string())?;
    let bound_identity = (bound.dev(), bound.ino());
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o600))
        .map_err(|error| error.to_string())?;
    listener
        .set_nonblocking(true)
        .map_err(|error| error.to_string())?;
    status.store(SyncStatus::Listening as u8, Ordering::Release);
    let _ = ready.send(Ok(()));

    let mut gate = SequenceGate::default();
    let mut poses = PoseCoalescer::default();
    let mut last_resync = resync.load(Ordering::Acquire);
    while status.load(Ordering::Acquire) != SyncStatus::Disconnected as u8 {
        match listener.accept() {
            Ok((mut stream, _)) => {
                if !peer_is_same_user(&stream) {
                    tracing::warn!("rejected Alloy Sync peer with a different UID");
                    continue;
                }
                stream
                    .set_nonblocking(true)
                    .map_err(|error| error.to_string())?;
                serve_peer(
                    &mut stream,
                    session_id,
                    project_id,
                    sample_rate,
                    buffer_size,
                    rate,
                    origin,
                    &mut gate,
                    &mut poses,
                    &mut updates,
                    &latest,
                    &resync,
                    &revision,
                    &sequence,
                    &local_writer,
                    &editor,
                    &mut last_resync,
                    &status,
                );
                if status.load(Ordering::Acquire) != SyncStatus::Disconnected as u8 {
                    status.store(SyncStatus::Listening as u8, Ordering::Release);
                }
                local_writer.store(true, Ordering::Release);
                revision.fetch_add(1, Ordering::Release);
            }
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) => return Err(error.to_string()),
        }
        thread::sleep(Duration::from_millis(10));
    }
    drop(listener);
    if let Ok(current) = std::fs::symlink_metadata(path) {
        if current.file_type().is_socket()
            && current.uid() == unsafe { libc::geteuid() }
            && (current.dev(), current.ino()) == bound_identity
        {
            let _ = std::fs::remove_file(path);
        }
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn serve_peer(
    stream: &mut (impl Read + Write),
    session_id: &str,
    project_id: &str,
    sample_rate: u32,
    buffer_size: u32,
    rate: SmpteRate,
    origin: [u8; 4],
    gate: &mut SequenceGate,
    poses: &mut PoseCoalescer,
    updates: &mut Producer<UiUpdate>,
    latest: &Arc<Mutex<StateSnapshot>>,
    resync: &Arc<AtomicU64>,
    revision: &Arc<AtomicU64>,
    sequence: &Arc<AtomicU64>,
    local_writer: &Arc<std::sync::atomic::AtomicBool>,
    editor: &editor::Link,
    last_resync: &mut u64,
    status: &AtomicU8,
) {
    struct Prefixed<'a, S> {
        inner: &'a mut S,
        first: Option<u8>,
    }
    impl<S: Read> Read for Prefixed<'_, S> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if let Some((slot, first)) = buf.first_mut().zip(self.first.take()) {
                *slot = first;
                return Ok(1);
            }
            self.inner.read(buf)
        }
    }
    impl<S: Write> Write for Prefixed<'_, S> {
        fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
            self.inner.write(buf)
        }
        fn flush(&mut self) -> io::Result<()> {
            self.inner.flush()
        }
    }
    let started = std::time::Instant::now();
    let first = loop {
        let mut byte = [0];
        if status.load(Ordering::Acquire) == SyncStatus::Disconnected as u8 {
            return;
        }
        match stream.read(&mut byte) {
            Ok(0) => return,
            Ok(_) => break Some(byte[0]),
            Err(e)
                if matches!(
                    e.kind(),
                    io::ErrorKind::WouldBlock | io::ErrorKind::Interrupted
                ) =>
            {
                if started.elapsed() >= Duration::from_millis(250) {
                    break None;
                }
                thread::sleep(Duration::from_millis(4));
            }
            Err(error) => {
                tracing::warn!("Alloy Sync peer could not be read: {error}");
                return;
            }
        }
    };
    let mut stream = Prefixed {
        inner: stream,
        first,
    };
    if first.is_some_and(|byte| byte == b'{' || byte.is_ascii_whitespace()) {
        let result = editor::serve(
            &mut stream,
            session_id,
            editor,
            latest,
            resync,
            status,
            local_writer,
            updates,
        );
        editor.active.store(false, Ordering::Release);
        if let Err(error) = result {
            tracing::warn!("Alloy editorial connection ended: {error}");
        }
    } else {
        serve_connection(
            &mut stream,
            session_id,
            project_id,
            sample_rate,
            buffer_size,
            rate,
            origin,
            gate,
            poses,
            updates,
            latest,
            resync,
            revision,
            sequence,
            local_writer,
            last_resync,
            status,
        );
    }
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn peer_is_same_user(stream: &std::os::unix::net::UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut credentials = std::mem::MaybeUninit::<libc::ucred>::uninit();
    let mut size = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let result = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            credentials.as_mut_ptr().cast(),
            &mut size,
        )
    };
    result == 0 && unsafe { credentials.assume_init() }.uid == unsafe { libc::geteuid() }
}

#[cfg(all(unix, not(any(target_os = "linux", target_os = "android"))))]
fn peer_is_same_user(stream: &std::os::unix::net::UnixStream) -> bool {
    use std::os::fd::AsRawFd;
    let mut uid = 0;
    let mut gid = 0;
    unsafe {
        libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) == 0 && uid == libc::geteuid()
    }
}

fn serve_connection(
    stream: &mut (impl Read + Write),
    session_id: &str,
    project_id: &str,
    sample_rate: u32,
    buffer_size: u32,
    rate: SmpteRate,
    origin: [u8; 4],
    gate: &mut SequenceGate,
    poses: &mut PoseCoalescer,
    updates: &mut Producer<UiUpdate>,
    latest: &Arc<Mutex<StateSnapshot>>,
    resync: &Arc<AtomicU64>,
    revision: &Arc<AtomicU64>,
    sequence: &Arc<AtomicU64>,
    local_writer: &Arc<std::sync::atomic::AtomicBool>,
    last_resync: &mut u64,
    status: &AtomicU8,
) {
    let mut decoder = FrameDecoder::default();
    let mut read_buf = [0u8; 4096];
    let mut pending = VecDeque::<(Vec<u8>, usize)>::new();
    let mut handshake_done = false;
    let mut can_write_transport = false;
    let mut can_write_markers = false;
    let mut peer_snapshot_recovery = false;
    let mut peer_transport_v1 = false;
    let mut peer_markers_v1 = false;
    let mut peer_spatial_v1 = false;
    let mut last_revision = revision.load(Ordering::Acquire);
    let mut last_pose = None;
    let hello = BridgeMessage::Handshake {
        protocol_version: PROTOCOL_VERSION,
        session_id: session_id.to_string(),
        capabilities: vec![
            "transport.read".into(),
            "transport.write".into(),
            "transport.sync_v1".into(),
            "markers.read".into(),
            "markers.write".into(),
            "markers.sync_v1".into(),
            "spatial_pose.read".into(),
            "spatial_pose.write".into(),
            "spatial_pose.v1".into(),
            "snapshot.recovery".into(),
        ],
        sample_rate,
        buffer_size,
        smpte_origin: origin,
        fps: rate.into(),
    };
    enqueue_message(
        &mut pending,
        hello,
        sequence,
        revision.load(Ordering::Acquire),
        session_id,
        project_id,
    );
    while status.load(Ordering::Acquire) != SyncStatus::Disconnected as u8 {
        let mut disconnected = false;
        match stream.read(&mut read_buf) {
            Ok(0) => disconnected = true,
            Ok(read) => match decoder.push(&read_buf[..read]) {
                Ok(messages) => {
                    for envelope in messages {
                        if envelope.project_id != project_id || !gate.accept(&envelope) {
                            continue;
                        }
                        match envelope.message {
                            BridgeMessage::Handshake {
                                protocol_version,
                                session_id: peer_session_id,
                                capabilities,
                                sample_rate: peer_rate,
                                buffer_size: peer_buffer,
                                fps: peer_fps,
                                ..
                            } if protocol_version == PROTOCOL_VERSION
                                && peer_session_id == envelope.session_id
                                && (8_000..=384_000).contains(&peer_rate)
                                && (1..=16_384).contains(&peer_buffer)
                                && smpte_rate(peer_fps).is_some() =>
                            {
                                handshake_done = true;
                                peer_snapshot_recovery =
                                    capabilities.iter().any(|c| c == "snapshot.recovery");
                                peer_transport_v1 =
                                    capabilities.iter().any(|c| c == "transport.sync_v1");
                                peer_markers_v1 =
                                    capabilities.iter().any(|c| c == "markers.sync_v1");
                                peer_spatial_v1 =
                                    capabilities.iter().any(|c| c == "spatial_pose.v1");
                                let peer_can_write =
                                    capabilities.iter().any(|c| c == "transport.write");
                                let local_is_writer = local_is_transport_writer(
                                    session_id,
                                    &peer_session_id,
                                    peer_can_write,
                                );
                                can_write_transport = !local_is_writer && peer_can_write;
                                can_write_markers = can_write_transport
                                    || capabilities.iter().any(|c| c == "markers.write");
                                local_writer.store(local_is_writer, Ordering::Release);
                                status.store(SyncStatus::Synced as u8, Ordering::Release);
                                let mut granted_capabilities =
                                    vec!["transport.read".to_string(), "snapshot.recovery".into()];
                                if local_is_writer {
                                    granted_capabilities.extend([
                                        "transport.write".into(),
                                        "transport.writer".into(),
                                    ]);
                                } else {
                                    granted_capabilities.push("transport.reader".into());
                                }
                                granted_capabilities.extend([
                                    "transport.sync_v1".into(),
                                    "markers.sync_v1".into(),
                                    "spatial_pose.v1".into(),
                                    "snapshot.recovery".into(),
                                ]);
                                enqueue_message(
                                    &mut pending,
                                    BridgeMessage::Handshake {
                                        protocol_version: PROTOCOL_VERSION,
                                        session_id: session_id.to_string(),
                                        capabilities: granted_capabilities,
                                        sample_rate,
                                        buffer_size,
                                        smpte_origin: origin,
                                        fps: rate.into(),
                                    },
                                    sequence,
                                    revision.load(Ordering::Acquire),
                                    session_id,
                                    project_id,
                                );
                                let state = latest
                                    .lock()
                                    .map(|state| state.clone())
                                    .unwrap_or_else(|e| e.into_inner().clone());
                                let state_revision = revision.load(Ordering::Acquire);
                                enqueue_state_update(
                                    &mut pending,
                                    &state,
                                    sequence,
                                    state_revision,
                                    session_id,
                                    project_id,
                                    peer_snapshot_recovery,
                                    peer_transport_v1,
                                    peer_markers_v1,
                                    peer_spatial_v1,
                                );
                                last_revision = state_revision;
                            }
                            BridgeMessage::TransportSync(transport)
                                if handshake_done
                                    && can_write_transport
                                    && valid_transport(&transport) =>
                            {
                                if updates.push(UiUpdate::Transport(transport)).is_err() {
                                    tracing::warn!("Alloy Sync update queue is full");
                                }
                            }
                            BridgeMessage::MarkerSync { markers }
                                if handshake_done
                                    && can_write_markers
                                    && valid_markers(&markers) =>
                            {
                                if updates.push(UiUpdate::Markers(markers)).is_err() {
                                    tracing::warn!("Alloy Sync update queue is full");
                                }
                            }
                            BridgeMessage::StateSnapshot(state)
                                if handshake_done
                                    && can_write_transport
                                    && valid_transport(&state.transport)
                                    && valid_markers(&state.markers)
                                    && state.spatial_pose.as_ref().is_none_or(valid_pose) =>
                            {
                                if updates.push(UiUpdate::Snapshot(state)).is_err() {
                                    tracing::warn!("Alloy Sync snapshot queue is full");
                                }
                            }
                            BridgeMessage::SpatialPoseSync(pose)
                                if handshake_done && valid_pose(&pose) =>
                            {
                                poses.push(pose);
                            }
                            BridgeMessage::Playhead { frame, subframe }
                                if handshake_done && can_write_transport =>
                            {
                                let mut transport = latest
                                    .lock()
                                    .map(|state| state.transport.clone())
                                    .unwrap_or_else(|e| e.into_inner().transport.clone());
                                transport.frame = frame;
                                transport.subframe = subframe;
                                if valid_transport(&transport)
                                    && updates.push(UiUpdate::Transport(transport)).is_err()
                                {
                                    tracing::warn!("Alloy Sync update queue is full");
                                }
                            }
                            BridgeMessage::Marker { frame, label }
                                if handshake_done && can_write_markers =>
                            {
                                let mut markers = latest
                                    .lock()
                                    .map(|state| state.markers.clone())
                                    .unwrap_or_else(|e| e.into_inner().markers.clone());
                                markers.retain(|marker| marker.frame != frame);
                                markers.push(SyncMarker {
                                    frame,
                                    subframe: 0.0,
                                    label,
                                    kind: MarkerKind::Cue,
                                    color: None,
                                });
                                if valid_markers(&markers)
                                    && updates.push(UiUpdate::Markers(markers)).is_err()
                                {
                                    tracing::warn!("Alloy Sync marker queue is full");
                                }
                            }
                            BridgeMessage::SnapshotRequest if handshake_done => {
                                let state = latest
                                    .lock()
                                    .map(|state| state.clone())
                                    .unwrap_or_else(|e| e.into_inner().clone());
                                enqueue_state_update(
                                    &mut pending,
                                    &state,
                                    sequence,
                                    revision.load(Ordering::Acquire),
                                    session_id,
                                    project_id,
                                    peer_snapshot_recovery,
                                    peer_transport_v1,
                                    peer_markers_v1,
                                    peer_spatial_v1,
                                );
                            }
                            _ => {}
                        }
                    }
                }
                Err(error) => {
                    tracing::warn!("invalid Alloy Sync frame: {error}");
                    disconnected = true;
                }
            },
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => disconnected = true,
        }
        if disconnected {
            break;
        }
        if let Some(pose) = poses.snapshot() {
            if last_pose.as_ref() != Some(&pose) {
                if updates.push(UiUpdate::Spatial(pose.clone())).is_err() {
                    tracing::warn!("Alloy Sync pose queue is full");
                }
                last_pose = Some(pose);
            }
        }

        let requested = resync.load(Ordering::Acquire);
        let current_revision = revision.load(Ordering::Acquire);
        if handshake_done && (requested != *last_resync || current_revision != last_revision) {
            *last_resync = requested;
            last_revision = current_revision;
            let state = latest
                .lock()
                .map(|state| state.clone())
                .unwrap_or_else(|e| e.into_inner().clone());
            enqueue_state_update(
                &mut pending,
                &state,
                sequence,
                current_revision,
                session_id,
                project_id,
                peer_snapshot_recovery,
                peer_transport_v1,
                peer_markers_v1,
                peer_spatial_v1,
            );
        }
        if let Some((bytes, offset)) = pending.front_mut() {
            match stream.write(&bytes[*offset..]) {
                Ok(0) => break,
                Ok(written) => {
                    *offset += written;
                    if *offset == bytes.len() {
                        pending.pop_front();
                    }
                }
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(_) => break,
            }
        }
        thread::sleep(Duration::from_millis(4));
    }
}

fn enqueue_message(
    pending: &mut VecDeque<(Vec<u8>, usize)>,
    message: BridgeMessage,
    sequence: &AtomicU64,
    revision: u64,
    session_id: &str,
    project_id: &str,
) {
    let envelope = Envelope {
        version: PROTOCOL_VERSION,
        message,
        seq: sequence.fetch_add(1, Ordering::AcqRel) + 1,
        revision,
        session_id: session_id.to_string(),
        project_id: project_id.to_string(),
    };
    match encode_frame(&envelope) {
        Ok(frame) if pending.len() < QUEUE_CAPACITY => pending.push_back((frame, 0)),
        Ok(_) => tracing::warn!("Alloy Sync outgoing message queue is full"),
        Err(error) => tracing::warn!("cannot encode Alloy Sync message: {error}"),
    }
}

fn enqueue_state_update(
    pending: &mut VecDeque<(Vec<u8>, usize)>,
    state: &StateSnapshot,
    sequence: &AtomicU64,
    revision: u64,
    session_id: &str,
    project_id: &str,
    snapshot_recovery: bool,
    transport_v1: bool,
    markers_v1: bool,
    spatial_v1: bool,
) {
    if snapshot_recovery {
        enqueue_message(
            pending,
            BridgeMessage::StateSnapshot(state.clone()),
            sequence,
            revision,
            session_id,
            project_id,
        );
        return;
    }

    if transport_v1 {
        enqueue_message(
            pending,
            BridgeMessage::TransportSync(state.transport.clone()),
            sequence,
            revision,
            session_id,
            project_id,
        );
    } else {
        enqueue_message(
            pending,
            BridgeMessage::Playhead {
                frame: state.transport.frame,
                subframe: state.transport.subframe,
            },
            sequence,
            revision,
            session_id,
            project_id,
        );
    }
    if markers_v1 {
        enqueue_message(
            pending,
            BridgeMessage::MarkerSync {
                markers: state.markers.clone(),
            },
            sequence,
            revision,
            session_id,
            project_id,
        );
    } else {
        for marker in &state.markers {
            enqueue_message(
                pending,
                BridgeMessage::Marker {
                    frame: marker.frame,
                    label: marker.label.clone(),
                },
                sequence,
                revision,
                session_id,
                project_id,
            );
        }
    }
    if spatial_v1 {
        if let Some(pose) = state.spatial_pose.clone() {
            enqueue_message(
                pending,
                BridgeMessage::SpatialPoseSync(pose),
                sequence,
                revision,
                session_id,
                project_id,
            );
        }
    }
}

#[cfg(windows)]
fn run_server(
    _path: &Path,
    session_id: &str,
    project_id: &str,
    sample_rate: u32,
    buffer_size: u32,
    rate: SmpteRate,
    origin: [u8; 4],
    mut updates: Producer<UiUpdate>,
    latest: Arc<Mutex<StateSnapshot>>,
    resync: Arc<AtomicU64>,
    revision: Arc<AtomicU64>,
    sequence: Arc<AtomicU64>,
    local_writer: Arc<std::sync::atomic::AtomicBool>,
    editor: Arc<editor::Link>,
    status: Arc<AtomicU8>,
    ready: &std::sync::mpsc::SyncSender<Result<(), String>>,
) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::Foundation::{GetLastError, INVALID_HANDLE_VALUE};
    use windows_sys::Win32::Storage::FileSystem::PIPE_ACCESS_DUPLEX;
    use windows_sys::Win32::System::Pipes::{
        ConnectNamedPipe, CreateNamedPipeW, PIPE_NOWAIT, PIPE_REJECT_REMOTE_CLIENTS,
        PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES,
    };

    const ERROR_PIPE_CONNECTED: u32 = 535;
    const ERROR_PIPE_LISTENING: u32 = 536;

    let pipe_name: Vec<u16> = std::ffi::OsStr::new(r"\\.\pipe\douri_blender")
        .encode_wide()
        .chain(Some(0))
        .collect();
    let create_pipe = || unsafe {
        CreateNamedPipeW(
            pipe_name.as_ptr(),
            PIPE_ACCESS_DUPLEX,
            PIPE_TYPE_BYTE | PIPE_NOWAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            64 * 1024,
            64 * 1024,
            0,
            std::ptr::null(),
        )
    };
    let first_pipe = create_pipe();
    if first_pipe == INVALID_HANDLE_VALUE {
        return Err(io::Error::last_os_error().to_string());
    }
    let mut next_pipe = Some(first_pipe);
    status.store(SyncStatus::Listening as u8, Ordering::Release);
    let _ = ready.send(Ok(()));
    let mut gate = SequenceGate::default();
    let mut poses = PoseCoalescer::default();
    let mut last_resync = resync.load(Ordering::Acquire);
    while status.load(Ordering::Acquire) != SyncStatus::Disconnected as u8 {
        let handle = next_pipe.take().unwrap_or_else(create_pipe);
        if handle == INVALID_HANDLE_VALUE {
            return Err(io::Error::last_os_error().to_string());
        }
        let connected = unsafe { ConnectNamedPipe(handle, std::ptr::null_mut()) } != 0
            || unsafe { GetLastError() } == ERROR_PIPE_CONNECTED;
        if !connected {
            let error = unsafe { GetLastError() };
            if error == ERROR_PIPE_LISTENING {
                next_pipe = Some(handle);
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            unsafe {
                windows_sys::Win32::Foundation::CloseHandle(handle);
            }
            return Err(io::Error::from_raw_os_error(error as i32).to_string());
        }
        let mut stream = PipeStream(handle);
        serve_peer(
            &mut stream,
            session_id,
            project_id,
            sample_rate,
            buffer_size,
            rate,
            origin,
            &mut gate,
            &mut poses,
            &mut updates,
            &latest,
            &resync,
            &revision,
            &sequence,
            &local_writer,
            &editor,
            &mut last_resync,
            &status,
        );
        if status.load(Ordering::Acquire) != SyncStatus::Disconnected as u8 {
            status.store(SyncStatus::Listening as u8, Ordering::Release);
        }
        local_writer.store(true, Ordering::Release);
        revision.fetch_add(1, Ordering::Release);
    }
    if let Some(handle) = next_pipe {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(handle);
        }
    }
    Ok(())
}

#[cfg(windows)]
struct PipeStream(windows_sys::Win32::Foundation::HANDLE);

#[cfg(windows)]
impl Read for PipeStream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::Storage::FileSystem::ReadFile;

        let mut read = 0;
        let ok = unsafe {
            ReadFile(
                self.0,
                buf.as_mut_ptr(),
                buf.len().min(u32::MAX as usize) as u32,
                &mut read,
                std::ptr::null_mut(),
            )
        };
        if ok != 0 {
            return Ok(read as usize);
        }
        let code = unsafe { GetLastError() };
        if code == 232 || code == 536 {
            Err(io::ErrorKind::WouldBlock.into())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }
}

#[cfg(windows)]
impl Write for PipeStream {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        use windows_sys::Win32::Foundation::GetLastError;
        use windows_sys::Win32::Storage::FileSystem::WriteFile;

        let mut written = 0;
        let ok = unsafe {
            WriteFile(
                self.0,
                buf.as_ptr(),
                buf.len().min(u32::MAX as usize) as u32,
                &mut written,
                std::ptr::null_mut(),
            )
        };
        if ok != 0 {
            return Ok(written as usize);
        }
        let code = unsafe { GetLastError() };
        if code == 232 || code == 536 {
            Err(io::ErrorKind::WouldBlock.into())
        } else {
            Err(io::Error::from_raw_os_error(code as i32))
        }
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(windows)]
impl Drop for PipeStream {
    fn drop(&mut self) {
        unsafe {
            windows_sys::Win32::Foundation::CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;

    fn envelope(seq: u64, session: &str, message: BridgeMessage) -> Envelope {
        Envelope {
            version: PROTOCOL_VERSION,
            message,
            seq,
            revision: 1,
            session_id: session.into(),
            project_id: "scene".into(),
        }
    }

    fn handshake(session: &str, seq: u64) -> Envelope {
        envelope(
            seq,
            session,
            BridgeMessage::Handshake {
                protocol_version: PROTOCOL_VERSION,
                session_id: session.into(),
                capabilities: vec!["transport.write".into()],
                sample_rate: 48_000,
                buffer_size: 512,
                smpte_origin: [1, 0, 0, 0],
                fps: SmpteRate::Fps25.into(),
            },
        )
    }

    #[test]
    fn frame_codec_round_trips_the_versioned_alloy_envelope() {
        let message = envelope(4, "peer", BridgeMessage::SnapshotRequest);
        let mut frame = Cursor::new(encode_frame(&message).unwrap());
        assert_eq!(read_message(&mut frame).unwrap(), message);
    }

    #[test]
    fn oversized_length_is_rejected_before_payload_allocation() {
        let mut frame = Cursor::new(((MAX_FRAME_BYTES as u32) + 1).to_be_bytes());
        assert!(matches!(
            read_message(&mut frame),
            Err(BridgeError::FrameTooLarge(_))
        ));
    }

    #[test]
    fn sequence_gate_rejects_stale_sequences_and_reused_sessions() {
        let mut gate = SequenceGate::default();
        assert!(gate.accept(&handshake("peer-a", 1)));
        assert!(!gate.accept(&envelope(1, "peer-a", BridgeMessage::SnapshotRequest)));
        assert!(gate.accept(&envelope(2, "peer-a", BridgeMessage::SnapshotRequest)));
        assert!(gate.accept(&handshake("peer-b", 1)));
        assert!(!gate.accept(&handshake("peer-a", 3)));
    }

    #[test]
    fn transport_writer_election_is_deterministic_and_single_winner() {
        assert!(local_is_transport_writer("a", "b", true));
        assert!(!local_is_transport_writer("b", "a", true));
        assert!(local_is_transport_writer("b", "a", false));
    }

    #[test]
    fn incoming_transport_updates_are_not_echoed_after_application() {
        let transport = TransportSync {
            state: TransportState::Playing,
            frame: 250,
            subframe: 0.25,
            loop_enabled: true,
            loop_in: Some(FramePosition {
                frame: 100,
                subframe: 0.0,
            }),
            loop_out: Some(FramePosition {
                frame: 400,
                subframe: 0.0,
            }),
            tempo_bpm: 120.0,
            timecode_origin: [0; 4],
            fps: SmpteRate::Fps25.into(),
        };
        let (mut incoming, updates) = RingBuffer::new(QUEUE_CAPACITY);
        let mut service = SyncService::default();
        service.updates = updates;
        service.worker = Some(std::thread::spawn(|| {}));
        let mut project = crate::model::Project::empty();
        service.last_published = Some(snapshot(&project));
        assert!(incoming
            .push(UiUpdate::Transport(transport.clone()))
            .is_ok());
        service.update_project(&mut project, &egui::Context::default());
        assert!((project.position_beats - 20.02).abs() < 1e-9);
        assert_eq!(snapshot(&project).transport, transport);
        assert_eq!(service.revision.load(Ordering::Acquire), 0);
    }

    #[test]
    fn pose_updates_coalesce_to_latest_revision_and_source_values() {
        let matrix = [[0.0; 4]; 4];
        let mut poses = PoseCoalescer::default();
        poses.push(SpatialPoseSync {
            revision: 1,
            listener: matrix,
            sources: vec![PoseSource {
                id: "voice".into(),
                matrix,
            }],
        });
        let changed = [[1.0; 4]; 4];
        poses.push(SpatialPoseSync {
            revision: 1,
            listener: changed,
            sources: Vec::new(),
        });
        poses.push(SpatialPoseSync {
            revision: 0,
            listener: matrix,
            sources: Vec::new(),
        });
        let result = poses.snapshot().unwrap();
        assert_eq!(result.revision, 1);
        assert_eq!(result.listener, changed);
        assert!(result.sources.is_empty());
    }

    #[test]
    fn frame_to_sample_conversion_obeys_rational_smpte_fps() {
        let position = FramePosition {
            frame: 30_000,
            subframe: 0.0,
        };
        let fps = SmpteRate::Fps29_97Drop.into();
        assert_eq!(
            frames_to_samples(
                position,
                FramePosition {
                    frame: 1_000,
                    subframe: 0.0,
                },
                fps,
                48_000
            ),
            46_446_400
        );
    }

    #[cfg(unix)]
    #[test]
    fn loopback_reconnect_receives_a_fresh_snapshot() {
        use std::os::unix::fs::PermissionsExt;
        use std::os::unix::net::UnixStream;

        let path = std::env::temp_dir().join(format!(
            "douri-alloy-sync-{}-{}.sock",
            std::process::id(),
            std::thread::current().name().unwrap_or("test")
        ));
        let project = crate::model::Project::empty();
        let (update_tx, mut update_rx) = RingBuffer::new(QUEUE_CAPACITY);
        let latest = Arc::new(Mutex::new(snapshot(&project)));
        let resync = Arc::new(AtomicU64::new(0));
        let status = Arc::new(AtomicU8::new(SyncStatus::Disconnected as u8));
        let (ready_tx, ready_rx) = std::sync::mpsc::sync_channel(1);
        let (stop_tx, stop_rx) = std::sync::mpsc::sync_channel(1);
        let status_worker = Arc::clone(&status);
        let latest_worker = Arc::clone(&latest);
        let resync_worker = Arc::clone(&resync);
        let path_worker = path.clone();
        let project_id = project.name.clone();
        let project_id_worker = project_id.clone();
        let rate = project.smpte_rate;
        let origin = project.smpte_start;
        let worker = thread::spawn(move || {
            let updates = update_tx;
            let ready = ready_tx;
            let result = run_server(
                &path_worker,
                "douri-session",
                &project_id_worker,
                48_000,
                512,
                rate,
                origin,
                updates,
                latest_worker,
                resync_worker,
                Arc::new(AtomicU64::new(1)),
                Arc::new(AtomicU64::new(0)),
                Arc::new(std::sync::atomic::AtomicBool::new(true)),
                Arc::new(editor::Link::default()),
                Arc::clone(&status_worker),
                &ready,
            );
            result.unwrap();
            let _ = stop_rx.recv();
        });
        ready_rx
            .recv_timeout(Duration::from_secs(1))
            .unwrap()
            .unwrap();
        let mut first = UnixStream::connect(&path).unwrap();
        first
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let hello = read_message(&mut first).unwrap();
        assert!(matches!(hello.message, BridgeMessage::Handshake { .. }));
        let socket_mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
        assert_eq!(socket_mode, 0o600);
        write_message(
            &mut first,
            &Envelope {
                project_id: project_id.clone(),
                ..envelope(
                    1,
                    "blender-session",
                    BridgeMessage::Handshake {
                        protocol_version: PROTOCOL_VERSION,
                        session_id: "blender-session".into(),
                        capabilities: vec![
                            "transport.write".into(),
                            "snapshot.recovery".into(),
                            "transport.sync_v1".into(),
                            "markers.sync_v1".into(),
                            "spatial_pose.v1".into(),
                        ],
                        sample_rate: 48_000,
                        buffer_size: 256,
                        smpte_origin: [1, 0, 0, 0],
                        fps: SmpteRate::Fps25.into(),
                    },
                )
            },
        )
        .unwrap();
        let initial_ack = read_message(&mut first).unwrap();
        assert!(matches!(
            initial_ack.message,
            BridgeMessage::Handshake { .. }
        ));
        let initial = read_message(&mut first).unwrap();
        assert!(matches!(initial.message, BridgeMessage::StateSnapshot(_)));
        write_message(
            &mut first,
            &Envelope {
                project_id: project_id.clone(),
                ..envelope(
                    2,
                    "blender-session",
                    BridgeMessage::TransportSync(TransportSync {
                        state: TransportState::Playing,
                        frame: 250,
                        subframe: 0.0,
                        loop_enabled: false,
                        loop_in: None,
                        loop_out: None,
                        tempo_bpm: 120.0,
                        timecode_origin: [1, 0, 0, 0],
                        fps: SmpteRate::Fps25.into(),
                    }),
                )
            },
        )
        .unwrap();
        let update_deadline = std::time::Instant::now() + Duration::from_secs(1);
        let received_transport = loop {
            if let Ok(UiUpdate::Transport(transport)) = update_rx.pop() {
                break transport;
            }
            assert!(std::time::Instant::now() < update_deadline);
            thread::sleep(Duration::from_millis(5));
        };
        assert_eq!(received_transport.frame, 250);
        drop(first);
        thread::sleep(Duration::from_millis(20));
        let mut second = UnixStream::connect(&path).unwrap();
        second
            .set_read_timeout(Some(Duration::from_secs(1)))
            .unwrap();
        let hello_again = read_message(&mut second).unwrap();
        assert!(matches!(
            hello_again.message,
            BridgeMessage::Handshake { .. }
        ));
        write_message(
            &mut second,
            &Envelope {
                project_id: project_id.clone(),
                ..envelope(
                    3,
                    "blender-session",
                    BridgeMessage::Handshake {
                        protocol_version: PROTOCOL_VERSION,
                        session_id: "blender-session".into(),
                        capabilities: vec![
                            "transport.write".into(),
                            "snapshot.recovery".into(),
                            "transport.sync_v1".into(),
                            "markers.sync_v1".into(),
                            "spatial_pose.v1".into(),
                        ],
                        sample_rate: 48_000,
                        buffer_size: 256,
                        smpte_origin: [1, 0, 0, 0],
                        fps: SmpteRate::Fps25.into(),
                    },
                )
            },
        )
        .unwrap();
        let reconnect_ack = read_message(&mut second).unwrap();
        assert!(matches!(
            reconnect_ack.message,
            BridgeMessage::Handshake { .. }
        ));
        let snapshot_again = read_message(&mut second).unwrap();
        assert!(hello_again.seq > initial.seq);
        assert!(snapshot_again.seq > hello_again.seq);
        status.store(SyncStatus::Disconnected as u8, Ordering::Release);
        let _ = stop_tx.send(());
        drop(second);
        worker.join().unwrap();
    }
}
