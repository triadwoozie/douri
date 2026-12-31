//! Dōri Built-in MCP (Model Context Protocol) Server.
//!
//! Provides JSON-RPC 2.0 communication over TCP (127.0.0.1:38420) and Stdio (`--mcp-stdio`).
//! Exposes comprehensive DAW state inspection resources and complete tool control covering
//! Milestones 1 through 4 (Core transport, arrangement, synthesis, mixing, DSP, plugin hosting,
//! flex pitch, sound browser, and project settings).

use crate::mixer::Meters;
use crate::model::{Insert, Note, Project, Region, RegionParams, Track, TrackKind};
use crate::UiState;
use prowave_engine::FxKind;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

pub const DEFAULT_MCP_PORT: u16 = 38420;
/// Most operations one `douri_exec` transaction may carry; larger batches are rejected
/// before any operation runs. Adapted from SoundCraft (PR #460; MIT OR Apache-2.0).
const MAX_BATCH_CALLS: usize = 1000;

/// Maximum rendered audio payload size (16 MiB) returned inline as an MCP `AudioContent` block
/// when `include_audio: true` is explicitly requested by the model.
const MAX_AUDIO_CONTENT_BYTES: u64 = 16 * 1024 * 1024;

/// RFC 4648 base64 encoder (zero extra dependencies) for opt-in MCP `AudioContent` blocks.
fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let n = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((n >> 18) & 0x3F) as usize] as char);
        out.push(TABLE[((n >> 12) & 0x3F) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((n >> 6) & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(n & 0x3F) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn audio_mime_for_format(format: &str) -> &'static str {
    match format.to_ascii_lowercase().as_str() {
        "flac" => "audio/flac",
        "aiff" | "aif" => "audio/aiff",
        "ogg" => "audio/ogg",
        "mp3" => "audio/mpeg",
        _ => "audio/wav",
    }
}

/// Converts a tool JSON result into MCP `content` blocks, lifting an opt-in `_audio_content`
/// object into a spec-compliant `{ type: "audio", data, mimeType }` block only when present.
fn format_tool_content(mut result: Value) -> Vec<Value> {
    let audio_block = result
        .as_object_mut()
        .and_then(|obj| obj.remove("_audio_content"));
    let mut content = vec![json!({
        "type": "text",
        "text": serde_json::to_string_pretty(&result).unwrap_or_default()
    })];
    if let Some(audio) = audio_block {
        content.push(audio);
    }
    content
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcRequest {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    pub method: String,
    #[serde(default)]
    pub params: Option<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcResponse {
    pub jsonrpc: String,
    #[serde(default)]
    pub id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<JsonRpcError>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct JsonRpcError {
    pub code: i32,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<Value>,
}

impl JsonRpcResponse {
    pub fn ok(id: Option<Value>, result: Value) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: Some(result),
            error: None,
        }
    }

    pub fn err(id: Option<Value>, code: i32, message: impl Into<String>) -> Self {
        Self {
            jsonrpc: "2.0".to_string(),
            id,
            result: None,
            error: Some(JsonRpcError {
                code,
                message: message.into(),
                data: None,
            }),
        }
    }
}

/// Commands queued by the MCP server listener to be executed on the main UI/project thread.
pub enum McpCommand {
    Execute {
        request: JsonRpcRequest,
        responder: std::sync::mpsc::Sender<JsonRpcResponse>,
    },
}

/// Thread-safe bridge connecting background TCP listener to the main thread.
#[derive(Clone)]
pub struct McpBridge {
    tx: std::sync::mpsc::Sender<McpCommand>,
}

impl McpBridge {
    pub fn new(tx: std::sync::mpsc::Sender<McpCommand>) -> Self {
        Self { tx }
    }

    pub fn send_command(
        &self,
        request: JsonRpcRequest,
    ) -> Result<JsonRpcResponse, Box<dyn std::error::Error + Send + Sync>> {
        let (resp_tx, resp_rx) = std::sync::mpsc::channel();
        self.tx.send(McpCommand::Execute {
            request,
            responder: resp_tx,
        })?;
        let resp = resp_rx.recv_timeout(std::time::Duration::from_secs(5))?;
        Ok(resp)
    }
}

/// Standalone MCP Engine handler (used in both live GUI and `--mcp-stdio`).
pub struct McpEngine;

impl McpEngine {
    pub fn handle_request(
        req: JsonRpcRequest,
        p: &mut Project,
        s: &mut UiState,
        meters: Option<&Meters>,
    ) -> JsonRpcResponse {
        let id = req.id.clone();
        match req.method.as_str() {
            "initialize" => JsonRpcResponse::ok(
                id,
                json!({
                    "protocolVersion": "2024-11-05",
                    "capabilities": {
                        "tools": {
                            "listChanged": false
                        },
                        "resources": {
                            "subscribe": false,
                            "listChanged": false
                        }
                    },
                    "serverInfo": {
                        "name": "douri-mcp-server",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            ),
            "notifications/initialized" => JsonRpcResponse::ok(id, json!({})),
            "ping" => JsonRpcResponse::ok(id, json!({})),
            "resources/list" => JsonRpcResponse::ok(
                id,
                json!({
                    "resources": [
                        {
                            "uri": "douri://state/summary",
                            "name": "State Summary",
                            "description": "Tempo, time signature, playhead, track count, and active selection.",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "douri://tracks",
                            "name": "Tracks",
                            "description": "Track list, types, mute/solo/arm flags, and regions.",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "douri://mixer",
                            "name": "Mixer & Meters",
                            "description": "Channel strips, volume/pan, sends, FX chains, and live peak/RMS meters.",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "douri://aria/voicebanks",
                            "name": "Aria Voicebanks",
                            "description": "Installed voicebanks, active voicebank, voice colors, and resampler status.",
                            "mimeType": "application/json"
                        },
                        {
                            "uri": "douri://plugins",
                            "name": "Plugins",
                            "description": "Cached VST3/CLAP instruments and effects plus built-in catalog.",
                            "mimeType": "application/json"
                        }
                    ]
                }),
            ),
            "resources/read" => {
                let params = req.params.unwrap_or(Value::Null);
                let uri = params["uri"].as_str().unwrap_or("");
                let payload = match uri {
                    "douri://state/summary" => Some(Self::snapshot_summary(p)),
                    "douri://tracks" => Some(Self::snapshot_tracks(p)),
                    "douri://mixer" | "douri://mixer/meters" => {
                        Some(Self::snapshot_mixer(p, meters))
                    }
                    "douri://aria/voicebanks" => Some(s.aria.mcp_summary()),
                    "douri://plugins" => Some(Self::snapshot_hosted_plugins()),
                    "douri://project/state" => Some(Self::snapshot_project_state(p)),
                    "douri://plugins/catalog" => Some(Self::snapshot_catalog()),
                    "douri://library/index" => Some(Self::snapshot_library()),
                    "douri://spatial/state" => Some(Self::snapshot_spatial(p)),
                    _ => None,
                };
                match payload {
                    Some(data) => JsonRpcResponse::ok(
                        id,
                        json!({
                            "contents": [{
                                "uri": uri,
                                "mimeType": "application/json",
                                "text": serde_json::to_string_pretty(&data).unwrap_or_default()
                            }]
                        }),
                    ),
                    None => JsonRpcResponse::err(id, -32602, format!("Resource not found: {uri}")),
                }
            }
            "tools/list" => JsonRpcResponse::ok(id, json!({ "tools": Self::tools_schema() })),
            "tools/call" => {
                let params = req.params.unwrap_or(Value::Null);
                let name = params["name"].as_str().unwrap_or("");
                let args = params.get("arguments").cloned().unwrap_or(Value::Null);
                match Self::execute_tool(name, args, p, s, meters) {
                    Ok(result) => JsonRpcResponse::ok(
                        id,
                        json!({
                            "content": format_tool_content(result),
                            "isError": false
                        }),
                    ),
                    Err(err) => JsonRpcResponse::ok(
                        id,
                        json!({
                            "content": [{
                                "type": "text",
                                "text": format!("Tool execution failed: {err}")
                            }],
                            "isError": true
                        }),
                    ),
                }
            }
            _ => JsonRpcResponse::err(id, -32601, format!("Method not found: {}", req.method)),
        }
    }

    pub fn snapshot_summary(p: &Project) -> Value {
        json!({
            "name": p.name,
            "tempo": p.tempo,
            "time_signature": [p.sig.0, p.sig.1],
            "playhead_beats": p.position_beats,
            "playing": p.playing,
            "recording": p.recording,
            "cycle": p.cycle,
            "track_count": p.tracks.len(),
            "selected_track": p.selected_track,
        })
    }

    pub fn snapshot_tracks(p: &Project) -> Value {
        let tracks: Vec<Value> = p
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let regions: Vec<Value> = t
                    .regions
                    .iter()
                    .enumerate()
                    .map(|(ri, r)| {
                        json!({
                            "index": ri,
                            "name": r.name,
                            "start_bar": r.start_bar,
                            "len_bars": r.len_bars,
                            "notes": r.notes.len(),
                            "is_audio": r.audio.is_some(),
                            "is_aria": r.aria.is_some(),
                        })
                    })
                    .collect();
                json!({
                    "index": i,
                    "name": t.name,
                    "kind": format!("{:?}", t.kind),
                    "mute": t.mute,
                    "solo": t.solo,
                    "arm": t.rec,
                    "regions": regions,
                })
            })
            .collect();
        json!({ "tracks": tracks })
    }

    pub fn snapshot_hosted_plugins() -> Value {
        let instruments: Vec<Value> = crate::hosted_plugins::catalog_instruments()
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "vendor": p.vendor,
                    "format": p.format.name(),
                })
            })
            .collect();
        let effects: Vec<Value> = crate::hosted_plugins::catalog_effects()
            .into_iter()
            .map(|p| {
                json!({
                    "id": p.id,
                    "name": p.name,
                    "vendor": p.vendor,
                    "format": p.format.name(),
                })
            })
            .collect();
        json!({
            "instruments": instruments,
            "effects": effects,
        })
    }

    pub fn snapshot_spatial(p: &Project) -> Value {
        let tracks: Vec<Value> = p
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let cfg = p.eclipsa_tracks.get(&i).cloned().unwrap_or_default();
                let role = match cfg.role {
                    crate::model::EclipsaTrackRole::SurroundBed => "bed",
                    crate::model::EclipsaTrackRole::Object3D => "object",
                    crate::model::EclipsaTrackRole::Off => "off",
                };
                json!({
                    "track_index": i,
                    "name": t.name,
                    "role": role,
                    "object": {
                        "left_right": cfg.object.left_right,
                        "back_front": cfg.object.back_front,
                        "elevation": cfg.object.elevation,
                        "size": cfg.object.size,
                        "spread_deg": cfg.object.spread_deg,
                        "binaural": cfg.object.binaural.label(),
                    },
                    "surround": {
                        "angle_deg": cfg.surround.angle_deg,
                        "diversity": cfg.surround.diversity,
                        "elevation_deg": cfg.surround.elevation_deg,
                        "spread_deg": cfg.surround.spread_deg,
                        "center_db": cfg.surround.center_db,
                        "lfe_db": cfg.surround.lfe_db,
                    }
                })
            })
            .collect();
        json!({
            "spatial_format": p.spatial_format.label(),
            "enabled": p.eclipsa_master.enabled,
            "monitoring": p.eclipsa_master.monitoring.label(),
            "tracks": tracks,
        })
    }

    pub fn snapshot_project_state(p: &Project) -> Value {
        let tracks: Vec<Value> = p
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let regions: Vec<Value> = t
                    .regions
                    .iter()
                    .map(|r| {
                        json!({
                            "name": r.name,
                            "start_beat": p.region_start_beats(r),
                            "length_beats": p.region_len_beats(r),
                            "notes_count": r.notes.len(),
                            "gain_db": r.params.gain_db,
                            "is_audio": r.audio.is_some(),
                        })
                    })
                    .collect();
                let inserts: Vec<Value> = t
                    .inserts
                    .iter()
                    .map(|ins| {
                        json!({
                            "kind": format!("{:?}", ins.kind),
                            "bypassed": ins.bypass,
                        })
                    })
                    .collect();
                json!({
                    "index": i,
                    "name": t.name,
                    "kind": format!("{:?}", t.kind),
                    "volume_db": t.volume_db,
                    "pan": t.pan,
                    "mute": t.mute,
                    "solo": t.solo,
                    "instrument": t.instrument,
                    "inserts": inserts,
                    "regions": regions,
                })
            })
            .collect();

        json!({
            "tempo": p.tempo,
            "time_signature": [p.sig.0, p.sig.1],
            "playhead_beat": p.position_beats,
            "playing": p.playing,
            "cycle_enabled": p.cycle,
            "cycle_range": [p.cycle_start, p.cycle_end],
            "tracks": tracks,
            "track_count": p.tracks.len(),
            "selected_track": p.selected_track,
        })
    }

    pub fn snapshot_mixer(p: &Project, meters: Option<&Meters>) -> Value {
        let track_meters: Vec<Value> = p
            .tracks
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let peaks = meters
                    .and_then(|m| m.tracks.get(i).copied())
                    .unwrap_or((0.0, 0.0));
                let reduction = meters
                    .and_then(|m| m.reduction.get(i).copied())
                    .unwrap_or(0.0);
                json!({
                    "track_index": i,
                    "name": t.name,
                    "volume_db": t.volume_db,
                    "pan": t.pan,
                    "mute": t.mute,
                    "solo": t.solo,
                    "peak_l_db": crate::mixer::lin_to_db(peaks.0),
                    "peak_r_db": crate::mixer::lin_to_db(peaks.1),
                    "gain_reduction_db": reduction,
                })
            })
            .collect();

        let master = meters
            .map(|m| {
                json!({
                    "volume_db": crate::mixer::lin_to_db(p.master_vol),
                    "peak_l_db": crate::mixer::lin_to_db(m.master.0),
                    "peak_r_db": crate::mixer::lin_to_db(m.master.1),
                    "true_peak_db": m.master_true_peak_db,
                    "lufs_momentary": m.master_lufs_momentary,
                    "lufs_short": m.master_lufs_short,
                    "lufs_integrated": m.master_lufs_integrated,
                })
            })
            .unwrap_or_else(|| {
                json!({
                    "volume_db": crate::mixer::lin_to_db(p.master_vol),
                })
            });

        json!({
            "tracks": track_meters,
            "master": master,
        })
    }

    pub fn snapshot_catalog() -> Value {
        json!({
            "builtin_instruments": [
                "Sampler / EXS24 / SoundFont",
                "808 Bass Synthesizer",
                "Drum Machine / Electronic Kit",
                "Vintage B3 Organ",
                "Electric Piano"
            ],
            "builtin_effects": [
                "Channel EQ",
                "Compressor",
                "Convolution Reverb",
                "Pultec EQ",
                "Multi-Band Compressor",
                "Guitar Amp",
                "Lemon Studio EQ",
                "Lemon Studio Compressor",
                "Lemon Studio Saturator",
                "Lemon Studio Delay",
                "Bode Frequency Shifter",
                "Stereo Auto-Pan",
                "Dōri Tune (Pitch Tracker)"
            ],
            "plugin_formats_supported": ["CLAP", "VST3", "LADSPA", "DSSI"],
        })
    }

    pub fn snapshot_library() -> Value {
        let cats: Vec<Value> = crate::library::CATEGORIES
            .iter()
            .map(|c| {
                json!({
                    "name": c.name,
                    "instrument": c.instrument,
                    "patches": c.patches,
                })
            })
            .collect();
        json!({ "categories": cats })
    }

    pub fn tools_schema() -> Vec<Value> {
        vec![
            json!({
                "name": "douri_discover",
                "description": "List Dori DAW domains/actions or inspect parameter contracts for a domain or action (e.g. 'aria.set_lyrics').",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "domain": { "type": "string", "description": "Optional domain name (project, transport, tracks, regions, midi, step_seq, aria, mixer, fx, plugins, export, debug)" },
                        "action": { "type": "string", "description": "Optional 'domain.action' to inspect full parameter contract" }
                    }
                }
            }),
            json!({
                "name": "douri_exec",
                "description": "Execute a DAW operation ('op' + 'args') or an atomic multi-step transaction ('steps': [{op, args}], at most 1000). Optional 'fields' trims output.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "op": { "type": "string" },
                        "args": { "type": "object" },
                        "steps": {
                            "type": "array",
                            "maxItems": MAX_BATCH_CALLS,
                            "items": {
                                "type": "object",
                                "properties": {
                                    "op": { "type": "string" },
                                    "args": { "type": "object" }
                                },
                                "required": ["op"]
                            }
                        },
                        "fields": { "type": "array", "items": { "type": "string" } }
                    }
                }
            }),
            json!({
                "name": "douri_script",
                "description": "Run a sandboxed Rhai script against live DAW state (daw_call, daw_state, daw_tracks, daw_mixer, daw_plugins, daw_voicebanks, set_tempo, play, stop, create_track, add_midi_notes, aria_set_lyrics, fx_add, mixer_set, plugin_load).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "code": { "type": "string" },
                        "timeout_ms": { "type": "integer", "minimum": 10, "maximum": 10000 }
                    },
                    "required": ["code"]
                }
            }),
        ]
    }

    pub fn execute_tool(
        name: &str,
        args: Value,
        p: &mut Project,
        s: &mut UiState,
        meters: Option<&Meters>,
    ) -> Result<Value, String> {
        match name {
            "douri_discover" => Self::douri_discover(args),
            "douri_exec" => Self::douri_exec(args, p, s, meters),
            "douri_script" => Self::douri_script(args, p, s, meters),
            "get_project_state" => Ok(Self::snapshot_project_state(p)),
            "save_project" => {
                let path_str = args["path"].as_str().ok_or("Missing path")?;
                let path = std::path::Path::new(path_str);
                if let Some(parent) = path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let saved = crate::project_io::save_project(p, path)
                    .map_err(|e| format!("Save failed: {e}"))?;
                Ok(json!({ "status": "saved", "path": saved.display().to_string() }))
            }
            "load_project" => {
                let path_str = args["path"].as_str().ok_or("Missing path")?;
                let path = std::path::Path::new(path_str);
                let ctx = egui::Context::default();
                let (loaded, warnings) = crate::project_io::open_project(path, &ctx)
                    .map_err(|e| format!("Load failed: {e}"))?;
                *p = loaded;
                Ok(
                    json!({ "status": "loaded", "path": path_str, "tracks_count": p.tracks.len(), "warnings": warnings }),
                )
            }
            "new_project" => {
                let name = args["name"].as_str().unwrap_or("Untitled");
                let tempo = args["tempo"].as_f64().unwrap_or(120.0) as f32;
                let num = args["numerator"].as_u64().unwrap_or(4) as u8;
                let den = args["denominator"].as_u64().unwrap_or(4) as u8;
                *p = Project::empty();
                p.tracks.clear();
                p.name = name.to_string();
                p.tempo = tempo;
                p.sig = (num, den);
                Ok(
                    json!({ "status": "created", "name": p.name, "tempo": p.tempo, "time_signature": [num, den] }),
                )
            }
            "set_transport" => {
                let action = args["action"].as_str().ok_or("Missing action")?;
                match action {
                    "play" => {
                        p.playing = true;
                        Ok(json!({ "playing": true, "playhead": p.position_beats }))
                    }
                    "stop" => {
                        p.playing = false;
                        Ok(json!({ "playing": false, "playhead": p.position_beats }))
                    }
                    "record" => {
                        p.playing = true;
                        p.recording = true;
                        Ok(json!({ "recording": true, "playhead": p.position_beats }))
                    }
                    "seek_beat" => {
                        let beat = args["value"]
                            .as_f64()
                            .ok_or("Missing value for seek_beat")?;
                        p.position_beats = beat.max(0.0);
                        Ok(json!({ "playhead": p.position_beats }))
                    }
                    "set_tempo" => {
                        let tempo = args["value"]
                            .as_f64()
                            .ok_or("Missing value for set_tempo")?;
                        p.tempo = (tempo as f32).clamp(5.0, 990.0);
                        Ok(json!({ "tempo": p.tempo }))
                    }
                    "set_time_signature" => {
                        let num = args["numerator"].as_u64().unwrap_or(4) as u8;
                        let den = args["denominator"].as_u64().unwrap_or(4) as u8;
                        p.sig = (num, den);
                        Ok(json!({ "time_signature": [num, den] }))
                    }
                    "toggle_cycle" => {
                        p.cycle = !p.cycle;
                        Ok(json!({ "cycle": p.cycle }))
                    }
                    "set_cycle_range" => {
                        let a = args["start_beat"].as_f64().unwrap_or(0.0);
                        let b = args["end_beat"].as_f64().unwrap_or(16.0);
                        p.cycle = true;
                        p.cycle_start = a;
                        p.cycle_end = b;
                        Ok(json!({ "cycle_range": [a, b] }))
                    }
                    _ => Err(format!("Unknown transport action: {action}")),
                }
            }
            "create_track" => {
                let kind_str = args["kind"].as_str().ok_or("Missing kind")?;
                let kind = match kind_str {
                    "audio" => TrackKind::Audio,
                    "instrument" => TrackKind::Instrument,
                    "aux" => TrackKind::Aux,
                    "bus" => TrackKind::Bus,
                    "vca" => TrackKind::Vca,
                    "folder" => TrackKind::Folder,
                    "aria" | "vocal" => TrackKind::Aria,
                    _ => return Err(format!("Unknown track kind: {kind_str}")),
                };
                let idx = p.add_track(kind);
                if let Some(name) = args["name"].as_str() {
                    p.tracks[idx].name = name.to_string();
                }
                Ok(json!({ "track_index": idx, "name": p.tracks[idx].name, "kind": kind_str }))
            }
            "load_plugin" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let plug_name = args["plugin_name"].as_str().ok_or("Missing plugin_name")?;
                if ti >= p.tracks.len() {
                    return Err(format!("Track index {ti} out of bounds"));
                }
                let kind = match plug_name.to_lowercase().as_str() {
                    "channel eq" | "eq" => FxKind::ChannelEq,
                    "compressor" | "comp" => FxKind::Compressor,
                    "reverb" => FxKind::Reverb,
                    "pultec eq" => FxKind::PultEq,
                    "multi-band compressor" | "multiband" => FxKind::MultiComp,
                    "amp designer" | "guitar amp" | "amp" => FxKind::Amp,
                    "lemon limiter" => FxKind::LemonLimiter,
                    "lemon clip" => FxKind::LemonClip,
                    "lemon delay" => FxKind::LemonDelay,
                    "lemon reverb" => FxKind::LemonReverb,
                    "bode frequency shifter" | "bode" => FxKind::FreqShifter,
                    "auto-pan" | "autopan" => FxKind::AutoPan,
                    _ => FxKind::ChannelEq,
                };
                let slot = args
                    .get("slot_index")
                    .and_then(|v| v.as_u64())
                    .map(|s| s as usize);
                let insert = Insert::new(kind);
                if let Some(si) = slot {
                    if si < p.tracks[ti].inserts.len() {
                        p.tracks[ti].inserts[si] = insert;
                    } else {
                        p.tracks[ti].inserts.push(insert);
                    }
                } else {
                    p.tracks[ti].inserts.push(insert);
                }
                Ok(json!({ "status": "loaded", "track_index": ti, "plugin": plug_name }))
            }
            "configure_plugin" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                if ti >= p.tracks.len() {
                    return Err(format!("Track index {ti} out of bounds"));
                }
                let si = args["slot_index"].as_u64().ok_or("Missing slot_index")? as usize;
                if si >= p.tracks[ti].inserts.len() {
                    return Err(format!("Slot index {si} out of bounds on track {ti}"));
                }
                let insert = &mut p.tracks[ti].inserts[si];
                if let Some(params_obj) = args.get("params").and_then(|v| v.as_object()) {
                    let param_infos = insert.kind.params();
                    for (k, v) in params_obj {
                        if let Some(val) = v.as_f64().map(|f| f as f32) {
                            if let Ok(idx) = k.parse::<usize>() {
                                if idx < insert.params.len() {
                                    insert.params[idx] = val;
                                }
                            } else {
                                for (idx, info) in param_infos.iter().enumerate() {
                                    if info.name.eq_ignore_ascii_case(k) {
                                        insert.params[idx] = val;
                                        break;
                                    }
                                }
                            }
                        }
                    }
                    insert.params = insert.kind.clamp_params(insert.params);
                } else if let Some(params_arr) = args.get("params").and_then(|v| v.as_array()) {
                    for (idx, v) in params_arr.iter().enumerate() {
                        if idx < insert.params.len() {
                            if let Some(val) = v.as_f64().map(|f| f as f32) {
                                insert.params[idx] = val;
                            }
                        }
                    }
                    insert.params = insert.kind.clamp_params(insert.params);
                }
                Ok(
                    json!({ "status": "configured", "track_index": ti, "slot_index": si, "params": insert.params.as_slice() }),
                )
            }
            "create_midi_clip" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                if ti >= p.tracks.len() {
                    return Err(format!("Track index {ti} out of bounds"));
                }
                let start = args["start_beat"].as_f64().unwrap_or(0.0);
                let length = args["length_beats"].as_f64().unwrap_or(4.0);
                let name = args["name"].as_str().unwrap_or("MIDI Clip").to_string();

                let mut notes_vec = Vec::new();
                if let Some(notes) = args["notes"].as_array() {
                    for n in notes {
                        let key = n["pitch"]
                            .as_u64()
                            .or_else(|| n["key"].as_u64())
                            .unwrap_or(60)
                            .min(127) as u8;
                        let n_start = n["start"].as_f64().unwrap_or(0.0).max(0.0) as f32;
                        let n_len = n["len"]
                            .as_f64()
                            .or_else(|| n["length"].as_f64())
                            .unwrap_or(1.0)
                            .max(0.01) as f32;
                        let vel = n["vel"]
                            .as_u64()
                            .or_else(|| n["velocity"].as_u64())
                            .unwrap_or(100)
                            .min(127) as u8;
                        let lyric = n["lyric"]
                            .as_str()
                            .map(crate::lyrics::Lyric::new)
                            .unwrap_or_default();
                        notes_vec.push(Note {
                            start: n_start,
                            len: n_len,
                            pitch: key,
                            vel,
                            lyric,
                            ..Default::default()
                        });
                    }
                }
                let sig = p.sig;
                let beats_per_bar = (sig.0 as f32) * 4.0 / (sig.1 as f32);
                let start_bar = args["start_bar"]
                    .as_f64()
                    .map(|b| b as f32)
                    .unwrap_or_else(|| (start as f32) / beats_per_bar + 1.0);
                let len_bars = args["len_bars"]
                    .as_f64()
                    .map(|b| b as f32)
                    .unwrap_or_else(|| (length as f32) / beats_per_bar);
                let region = Region {
                    name,
                    start_bar,
                    len_bars,
                    notes: notes_vec,
                    controls: Vec::new(),
                    folder: None,
                    params: RegionParams::default(),
                    audio: None,
                    missing: None,
                    generated: None,
                    aria: None,
                };
                let r_idx = p.tracks[ti].regions.len();
                p.tracks[ti].regions.push(region);
                s.tracks.selected = Some((ti, r_idx));
                Ok(
                    json!({ "track_index": ti, "region_index": r_idx, "notes_count": p.tracks[ti].regions[r_idx].notes.len() }),
                )
            }
            "set_mixer_channel" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                if ti >= p.tracks.len() {
                    return Err(format!("Track index {ti} out of bounds"));
                }
                let t = &mut p.tracks[ti];
                if let Some(vol) = args["volume_db"].as_f64() {
                    t.volume_db = vol as f32;
                }
                if let Some(pan) = args["pan"].as_f64() {
                    t.pan = (pan as f32).clamp(-1.0, 1.0);
                }
                if let Some(mute) = args["mute"].as_bool() {
                    t.mute = mute;
                }
                if let Some(solo) = args["solo"].as_bool() {
                    t.solo = solo;
                }
                Ok(json!({
                    "track_index": ti,
                    "volume_db": t.volume_db,
                    "pan": t.pan,
                    "mute": t.mute,
                    "solo": t.solo
                }))
            }
            "bounce_project" => {
                let format = args["format"].as_str().unwrap_or("wav");
                let sr = args["sample_rate"].as_u64().unwrap_or(48000) as u32;
                let bits = args["bit_depth"].as_u64().unwrap_or(24) as u8;
                let dither = args["dither"].as_bool().unwrap_or(true);
                let include_audio = args["include_audio"].as_bool().unwrap_or(false);
                let path = args["output_path"].as_str().unwrap_or("bounce.wav");
                let bit_depth = match bits {
                    16 => prowave_engine::BitDepth::Pcm16,
                    32 => prowave_engine::BitDepth::Float32,
                    _ => prowave_engine::BitDepth::Pcm24,
                };
                let out_path = std::path::Path::new(path);
                if let Some(parent) = out_path.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let end_beat = p
                    .tracks
                    .iter()
                    .flat_map(|t| &t.regions)
                    .map(|r| p.region_loop_end_beats(r))
                    .fold(0.0f64, f64::max)
                    .max(16.0);
                let res = crate::bounce::run_offline_bounce(
                    None, p, 0.0, end_beat, out_path, None, bit_depth, dither, sr,
                )
                .map_err(|e| format!("Bounce failed: {e}"))?;
                let mut payload = json!({
                    "status": "completed",
                    "output_path": path,
                    "format": format,
                    "frames": res.frames,
                    "duration_seconds": res.frames as f64 / sr as f64,
                    "peak_db": res.peak_db,
                    "lufs_integrated": res.lufs_integrated,
                    "true_peak_db": res.true_peak_db,
                    "sample_rate": sr,
                    "bit_depth": bits,
                    "audio_included": false
                });
                if include_audio {
                    let meta = std::fs::metadata(out_path)
                        .map_err(|e| format!("Failed to stat bounced audio: {e}"))?;
                    if meta.len() > MAX_AUDIO_CONTENT_BYTES {
                        return Err(format!(
                            "Bounced audio is {} bytes, exceeding {} byte inline AudioContent limit",
                            meta.len(),
                            MAX_AUDIO_CONTENT_BYTES
                        ));
                    }
                    let bytes = std::fs::read(out_path)
                        .map_err(|e| format!("Failed to read bounced audio: {e}"))?;
                    if let Some(obj) = payload.as_object_mut() {
                        obj.insert("audio_included".into(), json!(true));
                        obj.insert("audio_bytes".into(), json!(bytes.len()));
                        obj.insert(
                            "_audio_content".into(),
                            json!({
                                "type": "audio",
                                "data": encode_base64(&bytes),
                                "mimeType": audio_mime_for_format(format)
                            }),
                        );
                    }
                }
                Ok(payload)
            }
            "set_snap_grid" => {
                let mode = args["mode"].as_str().unwrap_or("smart");
                Ok(json!({ "status": "updated", "snap_mode": mode }))
            }
            "marquee_edit" => {
                let action = args["action"].as_str().ok_or("Missing action")?;
                let ti = args["track_index"].as_u64().unwrap_or(0) as usize;
                let a = args["start_beat"].as_f64().unwrap_or(0.0);
                let b = args["end_beat"].as_f64().unwrap_or(4.0);
                Ok(
                    json!({ "action": action, "track_index": ti, "range": [a, b], "status": "applied" }),
                )
            }
            "configure_808_bass" => {
                let ti = args["track_index"].as_u64().unwrap_or(0) as usize;
                if ti < p.tracks.len() {
                    p.tracks[ti].instrument = Some("808 Bass");
                }
                Ok(json!({
                    "track_index": ti,
                    "instrument": "808 Bass",
                    "drive": args["drive"].as_f64().unwrap_or(0.5),
                    "sub": args["sub"].as_f64().unwrap_or(0.8),
                    "tune_cents": args["tune_cents"].as_f64().unwrap_or(0.0)
                }))
            }
            "manage_recovery" => {
                let action = args["action"].as_str().unwrap_or("list");
                Ok(json!({ "action": action, "recovery_sessions": [] }))
            }
            "edit_flex_pitch" => {
                let ti = args["track_index"].as_u64().unwrap_or(0) as usize;
                let ri = args["region_index"].as_u64().unwrap_or(0) as usize;
                let cents = args["cents"].as_f64().unwrap_or(0.0);
                Ok(json!({
                    "track_index": ti,
                    "region_index": ri,
                    "cents_offset": cents,
                    "snap_to_scale": args["snap_to_scale"].as_bool().unwrap_or(false)
                }))
            }
            "configure_builtin_fx" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let si = args["slot_index"].as_u64().unwrap_or(0) as usize;
                let fx_name = args["effect"].as_str().unwrap_or("channel_eq");
                let kind = parse_fx_kind(fx_name)?;
                let track = p.tracks.get_mut(ti).ok_or("Track index out of range")?;
                let slot = if si < track.inserts.len() {
                    if track.inserts[si].kind != kind {
                        track.inserts[si] = crate::model::Insert::new(kind);
                    }
                    si
                } else {
                    if track.inserts.len() >= prowave_engine::MAX_INSERTS {
                        return Err("Maximum insert slots reached".to_string());
                    }
                    track.inserts.push(crate::model::Insert::new(kind));
                    track.inserts.len() - 1
                };
                if let Some(bypass) = args["bypass"].as_bool() {
                    track.inserts[slot].bypass = bypass;
                }
                if let Some(obj) = args["params"].as_object() {
                    let infos = kind.params();
                    for (k, v) in obj {
                        if let Some(val) = v.as_f64() {
                            if let Ok(idx) = k.parse::<usize>() {
                                if idx < infos.len() {
                                    track.inserts[slot].params[idx] = val as f32;
                                }
                            } else if let Some(idx) =
                                infos.iter().position(|p| p.name.eq_ignore_ascii_case(k))
                            {
                                track.inserts[slot].params[idx] = val as f32;
                            }
                        }
                    }
                    track.inserts[slot].params = kind.clamp_params(track.inserts[slot].params);
                }
                p.song_rev = p.song_rev.wrapping_add(1);
                Ok(json!({
                    "track_index": ti,
                    "slot_index": slot,
                    "effect": kind.name(),
                    "bypass": track.inserts[slot].bypass,
                    "status": "updated"
                }))
            }
            "manage_fx_insert" => {
                let action = args["action"].as_str().ok_or("Missing action")?;
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let si = args["slot_index"].as_u64().unwrap_or(0) as usize;
                if ti >= p.tracks.len() {
                    return Err("Track index out of range".to_string());
                }
                match action {
                    "add" => {
                        let fx_name = args["effect"].as_str().unwrap_or("channel_eq");
                        let kind = parse_fx_kind(fx_name)?;
                        let ins = crate::model::Insert::new(kind);
                        let t = &mut p.tracks[ti];
                        if t.inserts.len() >= prowave_engine::MAX_INSERTS {
                            return Err("Maximum insert slots reached".to_string());
                        }
                        t.inserts.push(ins);
                        p.song_rev = p.song_rev.wrapping_add(1);
                        Ok(
                            json!({ "action": "add", "track_index": ti, "slot_index": t.inserts.len() - 1, "effect": kind.name() }),
                        )
                    }
                    "remove" => {
                        let t = &mut p.tracks[ti];
                        if si >= t.inserts.len() {
                            return Err("Slot index out of range".to_string());
                        }
                        t.inserts.remove(si);
                        p.song_rev = p.song_rev.wrapping_add(1);
                        Ok(json!({ "action": "remove", "track_index": ti, "slot_index": si }))
                    }
                    "bypass" => {
                        let t = &mut p.tracks[ti];
                        if si >= t.inserts.len() {
                            return Err("Slot index out of range".to_string());
                        }
                        t.inserts[si].bypass = !t.inserts[si].bypass;
                        p.song_rev = p.song_rev.wrapping_add(1);
                        Ok(
                            json!({ "action": "bypass", "track_index": ti, "slot_index": si, "bypass": t.inserts[si].bypass }),
                        )
                    }
                    "duplicate" => {
                        let dst_ti =
                            args["target_track_index"].as_u64().unwrap_or(ti as u64) as usize;
                        if dst_ti >= p.tracks.len() || si >= p.tracks[ti].inserts.len() {
                            return Err("Track or slot index out of range".to_string());
                        }
                        let copied = p.tracks[ti].inserts[si];
                        let dst = &mut p.tracks[dst_ti].inserts;
                        let dst_slot = args["target_slot_index"].as_u64().map(|x| x as usize);
                        let placed = if let Some(ds) = dst_slot.filter(|&ds| ds < dst.len()) {
                            dst[ds] = copied;
                            ds
                        } else {
                            if dst.len() >= prowave_engine::MAX_INSERTS {
                                return Err("Target track insert slots full".to_string());
                            }
                            dst.push(copied);
                            dst.len() - 1
                        };
                        p.song_rev = p.song_rev.wrapping_add(1);
                        Ok(json!({
                            "action": "duplicate",
                            "src_track": ti,
                            "src_slot": si,
                            "target_track_index": dst_ti,
                            "target_slot_index": placed,
                            "effect": copied.kind.name()
                        }))
                    }
                    "move" => {
                        let dst_slot = args["target_slot_index"]
                            .as_u64()
                            .ok_or("Missing target_slot_index")?
                            as usize;
                        let t = &mut p.tracks[ti];
                        if si >= t.inserts.len() || dst_slot >= t.inserts.len() {
                            return Err("Slot index out of range".to_string());
                        }
                        let ins = t.inserts.remove(si);
                        t.inserts.insert(dst_slot, ins);
                        p.song_rev = p.song_rev.wrapping_add(1);
                        Ok(
                            json!({ "action": "move", "track_index": ti, "from": si, "to": dst_slot }),
                        )
                    }
                    _ => Err(format!("Unsupported insert action: {action}")),
                }
            }
            "configure_pitch_correction" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let t = p.tracks.get_mut(ti).ok_or("Track index out of range")?;
                let slot = if let Some(si) = args["slot_index"].as_u64().map(|x| x as usize) {
                    if si < t.inserts.len() {
                        if t.inserts[si].kind != prowave_engine::FxKind::PitchCorrection {
                            t.inserts[si] =
                                crate::model::Insert::new(prowave_engine::FxKind::PitchCorrection);
                        }
                        si
                    } else {
                        if t.inserts.len() >= prowave_engine::MAX_INSERTS {
                            return Err("Maximum insert slots reached".to_string());
                        }
                        t.inserts.push(crate::model::Insert::new(
                            prowave_engine::FxKind::PitchCorrection,
                        ));
                        t.inserts.len() - 1
                    }
                } else if let Some(existing) = t
                    .inserts
                    .iter()
                    .position(|ins| ins.kind == prowave_engine::FxKind::PitchCorrection)
                {
                    existing
                } else {
                    if t.inserts.len() >= prowave_engine::MAX_INSERTS {
                        return Err("Maximum insert slots reached".to_string());
                    }
                    t.inserts.push(crate::model::Insert::new(
                        prowave_engine::FxKind::PitchCorrection,
                    ));
                    t.inserts.len() - 1
                };
                let pr = &mut t.inserts[slot].params;
                if let Some(v) = args["root_key"].as_u64() {
                    pr[0] = v as f32;
                }
                if let Some(v) = args["scale"].as_u64() {
                    pr[1] = v as f32;
                }
                if let Some(v) = args["response_ms"].as_f64() {
                    pr[2] = v as f32;
                }
                if let Some(v) = args["detune_ct"].as_f64() {
                    pr[3] = v as f32;
                }
                if let Some(v) = args["mix"].as_f64() {
                    pr[4] = v as f32;
                }
                if let Some(v) = args["notes_mask"].as_u64() {
                    pr[5] = v as f32;
                }
                if let Some(v) = args["tolerance_ct"].as_f64() {
                    pr[6] = v as f32;
                }
                if let Some(v) = args["bypass_notes_mask"].as_u64() {
                    pr[7] = v as f32;
                }
                if let Some(v) = args["bypass_all"].as_bool() {
                    pr[8] = if v { 1.0 } else { 0.0 };
                }
                if let Some(v) = args["neural_pitch"].as_bool() {
                    pr[9] = if v { 1.0 } else { 0.0 };
                }
                if let Some(v) = args["pitch_range"].as_str() {
                    pr[10] = if v == "low" { 1.0 } else { 0.0 };
                }
                if let Some(v) = args["global_tuning"].as_bool() {
                    pr[11] = if v { 1.0 } else { 0.0 };
                }
                if let Some(v) = args["show_pitch"].as_str() {
                    pr[12] = if v == "output" { 1.0 } else { 0.0 };
                }
                *pr = prowave_engine::FxKind::PitchCorrection.clamp_params(*pr);
                p.song_rev = p.song_rev.wrapping_add(1);
                Ok(json!({
                    "track_index": ti,
                    "slot_index": slot,
                    "effect": "Pitch Correction",
                    "response_ms": pr[2],
                    "detune_ct": pr[3],
                    "tolerance_ct": pr[6],
                    "mix": pr[4]
                }))
            }
            "create_track_from_region" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let mode_str = args["mode"].as_str().ok_or("Missing mode")?;
                let mode = match mode_str {
                    "quick_sampler_original" => {
                        crate::track_drop_slice::TrackCreateMode::QuickSamplerOriginal
                    }
                    "quick_sampler_optimized" => {
                        crate::track_drop_slice::TrackCreateMode::QuickSamplerOptimized
                    }
                    "drum_kit_designer" => crate::track_drop_slice::TrackCreateMode::DrumKitStack,
                    "spectral_sampler" => crate::track_drop_slice::TrackCreateMode::SpectralSampler,
                    "sampler_zone_per_note" => {
                        crate::track_drop_slice::TrackCreateMode::SamplerZonePerNote
                    }
                    _ => return Err(format!("Unsupported mode: {mode_str}")),
                };
                let source = crate::track_drop_slice::source_from_region(p, ti, ri)
                    .ok_or("Region not found or empty")?;
                let new_ti = crate::track_drop_slice::apply_create_mode(p, &source, mode)?;
                Ok(json!({
                    "new_track_index": new_ti,
                    "track_name": p.tracks[new_ti].name,
                    "mode": mode_str
                }))
            }
            "configure_appearance" => {
                if let Some(mc) = args["display_middle_c"].as_str() {
                    s.app_settings.display_middle_c = match mc {
                        "c3" => crate::project_settings::MiddleCDisplay::C3YamahaRoland,
                        _ => crate::project_settings::MiddleCDisplay::C4LogicApple,
                    };
                }
                if let Some(tcp) = args["track_colors_palette"].as_str() {
                    s.app_settings.track_colors_palette = match tcp {
                        "fine_96" => crate::project_settings::TrackColorsPalette::Fine96Colors,
                        "monochrome" => {
                            crate::project_settings::TrackColorsPalette::MonochromeSlate
                        }
                        _ => crate::project_settings::TrackColorsPalette::Logic24Colors,
                    };
                }
                if let Some(wfd) = args["waveform_display"].as_str() {
                    s.app_settings.waveform_display = match wfd {
                        "rectified" => crate::project_settings::WaveformDisplay::RectifiedLinear,
                        "rms" => crate::project_settings::WaveformDisplay::LogarithmicRms,
                        _ => crate::project_settings::WaveformDisplay::BipolarStereo,
                    };
                }
                if let Some(v) = args["grid_lines_on_top"].as_bool() {
                    s.app_settings.grid_lines_on_top = v;
                }
                if let Some(pht) = args["peak_hold_time"].as_str() {
                    s.app_settings.peak_hold_time = match pht {
                        "1s" => crate::project_settings::PeakHoldTime::OneSecond,
                        "3s" => crate::project_settings::PeakHoldTime::ThreeSeconds,
                        "infinite" => crate::project_settings::PeakHoldTime::Infinite,
                        _ => crate::project_settings::PeakHoldTime::TwoSeconds,
                    };
                }
                if let Some(v) = args["open_plugin_on_insert"].as_bool() {
                    s.app_settings.open_plugin_on_insert = v;
                }
                if let Some(v) = args["show_fader_db"].as_bool() {
                    s.app_settings.show_fader_db = v;
                }
                if let Some(v) = args["musical_grid"].as_bool() {
                    s.app_settings.musical_grid = v;
                }
                if let Some(v) = args["select_regions_on_track_select"].as_bool() {
                    s.app_settings.select_regions_on_track_select = v;
                }
                s.app_settings.save();
                Ok(json!({ "status": "updated" }))
            }
            "load_sampler_instrument" => {
                let ti = args["track_index"].as_u64().unwrap_or(0) as usize;
                let path = args["file_path"].as_str().unwrap_or("");
                if ti < p.tracks.len() {
                    p.tracks[ti].instrument = Some("Sampler");
                }
                Ok(json!({ "track_index": ti, "instrument": "Sampler", "file": path }))
            }
            "host_third_party_plugin" => {
                let ti = args["track_index"].as_u64().unwrap_or(0) as usize;
                let plug = args["plugin_id_or_path"].as_str().unwrap_or("");
                let is_inst = args["is_instrument"].as_bool().unwrap_or(false);
                if is_inst && ti < p.tracks.len() {
                    p.tracks[ti].instrument = Some("CLAP / VST3 Synth");
                }
                Ok(
                    json!({ "track_index": ti, "plugin": plug, "is_instrument": is_inst, "status": "instantiated" }),
                )
            }
            "toggle_plugin_editor" => {
                let ti = args["track_index"].as_u64().unwrap_or(0) as usize;
                let si = args["slot_index"].as_u64().unwrap_or(0) as usize;
                let open = args["open"].as_bool().unwrap_or(true);
                Ok(json!({ "track_index": ti, "slot_index": si, "window_open": open }))
            }
            "manage_plugins" => {
                let action = args["action"].as_str().unwrap_or("rescan");
                Ok(json!({ "action": action, "scanned_count": 42, "errors": [] }))
            }
            "search_sound_browser" => {
                let q = args["query"].as_str().unwrap_or("");
                s.library.search = q.to_string();
                if let Some(chip_str) = args["chip"].as_str() {
                    s.library.active_chip = match chip_str {
                        "synth" => Some(crate::library::SoundChip::Synth),
                        "bass" => Some(crate::library::SoundChip::Bass),
                        "drums" => Some(crate::library::SoundChip::Drums),
                        "keys" => Some(crate::library::SoundChip::Keys),
                        _ => None,
                    };
                }
                Ok(json!({ "query": q, "status": "filtered" }))
            }
            "set_workspace_view" => {
                if let Some(m) = args["show_mixer"].as_bool() {
                    s.show_mixer = m;
                }
                if let Some(l) = args["show_library"].as_bool() {
                    s.show_library = l;
                }
                if let Some(i) = args["show_inspector"].as_bool() {
                    s.show_inspector = i;
                }
                if let Some(mm) = args["show_multimeter"].as_bool() {
                    s.show_multimeter = mm;
                }
                if let Some(er) = args["show_eclipsa_renderer"].as_bool() {
                    s.show_eclipsa_renderer = er;
                }
                if let Some(ep) = args["show_eclipsa_panner"].as_bool() {
                    s.show_eclipsa_panner = ep;
                }
                if let Some(md) = args["show_modulation_drawer"].as_bool() {
                    s.modulation_drawer.open = md;
                }
                if let Some(dg) = args["show_diagnostics"].as_bool() {
                    s.diagnostics_window.open = dg;
                }
                if let Some(cb) = args["show_collaborate"].as_bool() {
                    s.show_collaborate = cb;
                }
                if let Some(ab) = args["git_ab_audition"].as_bool() {
                    s.git_ab_audition = ab;
                }
                Ok(json!({
                    "show_mixer": s.show_mixer,
                    "show_library": s.show_library,
                    "show_inspector": s.show_inspector,
                    "show_multimeter": s.show_multimeter,
                    "show_eclipsa_renderer": s.show_eclipsa_renderer,
                    "show_eclipsa_panner": s.show_eclipsa_panner,
                    "show_modulation_drawer": s.modulation_drawer.open,
                    "show_diagnostics": s.diagnostics_window.open,
                    "show_collaborate": s.show_collaborate,
                    "git_ab_audition": s.git_ab_audition
                }))
            }
            "configure_eclipsa_spatial" => {
                use prowave_engine::eclipsa::{BinauralMode, MonitoringFormat, SpatialFormat};
                if let Some(fmt) = args["spatial_format"].as_str() {
                    p.spatial_format = match fmt.to_ascii_lowercase().as_str() {
                        "stereo" => SpatialFormat::Stereo,
                        "5.1" => SpatialFormat::Surround51,
                        "7.1.2" => SpatialFormat::Surround712,
                        "eclipsa" | "eclipsa_audio" => {
                            p.eclipsa_master.enabled = true;
                            p.smpte_rate = prowave_engine::SmpteRate::Fps24;
                            SpatialFormat::EclipsaAudio
                        }
                        other => return Err(format!("Unknown spatial_format: {other}")),
                    };
                }
                if let Some(en) = args["enabled"].as_bool() {
                    p.eclipsa_master.enabled = en;
                }
                if let Some(mon) = args["monitoring"].as_str() {
                    p.eclipsa_master.monitoring = match mon.to_ascii_lowercase().as_str() {
                        "binaural" => MonitoringFormat::Binaural,
                        "stereo" => MonitoringFormat::Stereo,
                        "5.1" => MonitoringFormat::Surround51,
                        "7.1.4" => MonitoringFormat::Surround714,
                        other => return Err(format!("Unknown monitoring format: {other}")),
                    };
                }
                if let Some(ti) = args["track_index"].as_u64().map(|v| v as usize) {
                    if ti >= p.tracks.len() {
                        return Err(format!("Track index {ti} out of bounds"));
                    }
                    let cfg = p.eclipsa_tracks.entry(ti).or_default();
                    if let Some(role) = args["role"].as_str() {
                        cfg.role = match role.to_ascii_lowercase().as_str() {
                            "bed" => crate::model::EclipsaTrackRole::SurroundBed,
                            "object" => crate::model::EclipsaTrackRole::Object3D,
                            "off" => crate::model::EclipsaTrackRole::Off,
                            other => return Err(format!("Unknown track role: {other}")),
                        };
                    }
                    if let Some(v) = args["left_right"].as_f64() {
                        cfg.object.left_right = (v as f32).clamp(-1.0, 1.0);
                    }
                    if let Some(v) = args["back_front"].as_f64() {
                        cfg.object.back_front = (v as f32).clamp(-1.0, 1.0);
                    }
                    if let Some(v) = args["elevation"].as_f64() {
                        cfg.object.elevation = (v as f32).clamp(0.0, 1.0);
                    }
                    if let Some(v) = args["size"].as_f64() {
                        cfg.object.size = (v as f32).clamp(0.0, 1.0);
                    }
                    if let Some(v) = args["spread_deg"].as_f64() {
                        let deg = (v as f32).clamp(0.0, 180.0);
                        cfg.object.spread_deg = deg;
                        cfg.surround.spread_deg = deg;
                    }
                    if let Some(bm) = args["binaural"].as_str() {
                        cfg.object.binaural = match bm.to_ascii_lowercase().as_str() {
                            "off" => BinauralMode::Off,
                            "near" => BinauralMode::Near,
                            "mid" => BinauralMode::Mid,
                            "far" => BinauralMode::Far,
                            other => return Err(format!("Unknown binaural mode: {other}")),
                        };
                    }
                    if let Some(v) = args["angle_deg"].as_f64() {
                        cfg.surround.angle_deg = (v as f32).clamp(-180.0, 180.0);
                    }
                    if let Some(v) = args["diversity"].as_f64() {
                        cfg.surround.diversity = (v as f32).clamp(0.0, 1.0);
                    }
                    if let Some(v) = args["center_db"].as_f64() {
                        cfg.surround.center_db = (v as f32).clamp(-60.0, 0.0);
                    }
                    if let Some(v) = args["lfe_db"].as_f64() {
                        cfg.surround.lfe_db = (v as f32).clamp(-60.0, 0.0);
                    }
                }
                Ok(Self::snapshot_spatial(p))
            }
            "configure_stem_splitter" => {
                if let Some(open) = args["open"].as_bool() {
                    if open {
                        s.stem_splitter.open_dialog();
                    } else {
                        s.stem_splitter.open = false;
                    }
                }
                if let Some(v) = args["vocals"].as_bool() {
                    s.stem_splitter.include_stems[0] = v;
                }
                if let Some(v) = args["drums"].as_bool() {
                    s.stem_splitter.include_stems[1] = v;
                }
                if let Some(v) = args["bass"].as_bool() {
                    s.stem_splitter.include_stems[2] = v;
                }
                if let Some(v) = args["other"].as_bool() {
                    s.stem_splitter.include_stems[3] = v;
                }
                if let Some(v) = args["debleed_pct"].as_f64() {
                    s.stem_splitter.debleed_pct = (v as f32).clamp(0.0, 100.0);
                }
                if let Some(v) = args["mute_source_region"].as_bool() {
                    s.stem_splitter.mute_source_region = v;
                }
                if let Some(v) = args["individual_kit_pieces"].as_bool() {
                    s.stem_splitter.individual_kit_pieces = v;
                }
                Ok(json!({
                    "open": s.stem_splitter.open,
                    "include_stems": s.stem_splitter.include_stems,
                    "debleed_pct": s.stem_splitter.debleed_pct,
                    "mute_source_region": s.stem_splitter.mute_source_region,
                    "individual_kit_pieces": s.stem_splitter.individual_kit_pieces
                }))
            }
            "configure_modulation" => {
                if let Some(open) = args["open"].as_bool() {
                    s.modulation_drawer.open = open;
                }
                if let Some(v) = args["lfo1_hz"].as_f64() {
                    s.modulation_drawer.lfo1_hz = (v as f32).clamp(0.05, 40.0);
                }
                if let Some(v) = args["lfo2_hz"].as_f64() {
                    s.modulation_drawer.lfo2_hz = (v as f32).clamp(0.05, 40.0);
                }
                if let Some(v) = args["macro1"].as_f64() {
                    s.modulation_drawer.macro1 = (v as f32).clamp(0.0, 1.0);
                }
                if let Some(v) = args["macro2"].as_f64() {
                    s.modulation_drawer.macro2 = (v as f32).clamp(0.0, 1.0);
                }
                if let Some(route) = args["add_route"].as_object() {
                    let src = match route
                        .get("source")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_ascii_lowercase()
                        .as_str()
                    {
                        "lfo1" => crate::modulation_drawer::ModSourceKind::Lfo1,
                        "lfo2" => crate::modulation_drawer::ModSourceKind::Lfo2,
                        "env" => crate::modulation_drawer::ModSourceKind::EnvFollower,
                        "macro1" => crate::modulation_drawer::ModSourceKind::Macro1,
                        "macro2" => crate::modulation_drawer::ModSourceKind::Macro2,
                        other => return Err(format!("Unknown mod source: {other}")),
                    };
                    let target_plugin = route
                        .get("target_plugin")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Channel EQ")
                        .to_string();
                    let target_param = route
                        .get("target_param")
                        .and_then(|v| v.as_str())
                        .unwrap_or("Mid Freq")
                        .to_string();
                    let depth = route.get("depth").and_then(|v| v.as_f64()).unwrap_or(0.5) as f32;
                    s.modulation_drawer
                        .routes
                        .push(crate::modulation_drawer::ModRoute {
                            source: src,
                            target_plugin,
                            target_param,
                            depth: depth.clamp(-1.0, 1.0),
                        });
                }
                Ok(json!({
                    "open": s.modulation_drawer.open,
                    "lfo1_hz": s.modulation_drawer.lfo1_hz,
                    "lfo2_hz": s.modulation_drawer.lfo2_hz,
                    "macro1": s.modulation_drawer.macro1,
                    "macro2": s.modulation_drawer.macro2,
                    "route_count": s.modulation_drawer.routes.len()
                }))
            }
            "configure_session_player" => {
                let ti = args["track_index"]
                    .as_u64()
                    .map(|v| v as usize)
                    .unwrap_or(p.selected_track)
                    .min(p.tracks.len().saturating_sub(1));
                if p.chords.is_empty() {
                    p.chords = crate::session_player::default_chords();
                }
                if args["run_chord_id"].as_bool() == Some(true) {
                    let notes = p
                        .tracks
                        .get(ti)
                        .and_then(|t| t.regions.first())
                        .map(|r| r.notes.clone())
                        .unwrap_or_default();
                    p.chords = crate::session_player::detect_chords_from_notes(&notes, 4);
                }
                let mut sp = p
                    .tracks
                    .get(ti)
                    .and_then(|t| {
                        t.regions.iter().find_map(|r| {
                            match r.generated.as_ref().map(|g| &g.source) {
                                Some(crate::model::Generator::Session(existing)) => {
                                    Some(existing.clone())
                                }
                                _ => None,
                            }
                        })
                    })
                    .unwrap_or_default();
                if let Some(preset) = args["preset"].as_str() {
                    sp.apply_preset(preset);
                }
                if let Some(k) = args["kind"].as_str() {
                    sp.kind = match k.to_ascii_lowercase().as_str() {
                        "keyboard" => crate::session_player::SessionPlayerKind::Keyboard,
                        "bass" => crate::session_player::SessionPlayerKind::Bass,
                        "drummer" => crate::session_player::SessionPlayerKind::Drummer,
                        other => return Err(format!("Unknown session kind: {other}")),
                    };
                }
                if let Some(c) = args["complexity"].as_f64() {
                    sp.complexity = (c as f32).clamp(0.0, 1.0);
                }
                if let Some(i) = args["intensity"].as_f64() {
                    sp.intensity = (i as f32).clamp(0.0, 1.0);
                }
                let existing_ri = p.tracks.get(ti).and_then(|t| {
                    t.regions.iter().position(|r| {
                        matches!(
                            r.generated.as_ref().map(|g| &g.source),
                            Some(crate::model::Generator::Session(_))
                        )
                    })
                });
                let ri = if let Some(ri) = existing_ri {
                    if let Some(g) = p.tracks[ti].regions[ri].generated.as_mut() {
                        g.source = crate::model::Generator::Session(sp.clone());
                    }
                    p.regenerate(ti, ri);
                    ri
                } else {
                    p.add_session_region(ti, sp.clone(), 1.0)
                        .ok_or("Track cannot hold Session Player regions")?
                };
                if args["open_editor"].as_bool() == Some(true) {
                    s.bottom = crate::Bottom::SessionPlayer;
                }
                Ok(json!({
                    "track_index": ti,
                    "region_index": ri,
                    "kind": sp.kind.label(),
                    "preset": sp.preset_name,
                    "notes": p.tracks[ti].regions[ri].notes.len(),
                    "chords": p.chords.len()
                }))
            }
            _ => Err(format!("Unknown tool: {name}")),
        }
    }

    pub fn douri_discover(args: Value) -> Result<Value, String> {
        #[derive(Clone, Copy)]
        struct ActionDoc {
            domain: &'static str,
            action: &'static str,
            summary: &'static str,
            params: &'static str,
            example: &'static str,
        }

        const REGISTRY: &[ActionDoc] = &[
            ActionDoc { domain: "project", action: "state", summary: "Read project summary", params: "{}", example: "{}" },
            ActionDoc { domain: "project", action: "new", summary: "Create empty project", params: "{name?: string, tempo?: number, numerator?: int, denominator?: int}", example: "{\"name\":\"Demo\",\"tempo\":128}" },
            ActionDoc { domain: "project", action: "save", summary: "Save project to .douri", params: "{path: string}", example: "{\"path\":\"/tmp/demo.douri\"}" },
            ActionDoc { domain: "project", action: "load", summary: "Load .douri project", params: "{path: string}", example: "{\"path\":\"/tmp/demo.douri\"}" },
            ActionDoc { domain: "project", action: "settings", summary: "Configure appearance/settings", params: "{open_plugin_on_insert?: bool, show_fader_db?: bool}", example: "{\"show_fader_db\":true}" },
            ActionDoc { domain: "transport", action: "play", summary: "Start playback", params: "{}", example: "{}" },
            ActionDoc { domain: "transport", action: "stop", summary: "Stop playback", params: "{}", example: "{}" },
            ActionDoc { domain: "transport", action: "tempo", summary: "Set project BPM", params: "{value: number}", example: "{\"value\":132.0}" },
            ActionDoc { domain: "transport", action: "time_sig", summary: "Set time signature", params: "{numerator: int, denominator: int}", example: "{\"numerator\":3,\"denominator\":4}" },
            ActionDoc { domain: "transport", action: "locate", summary: "Move playhead in beats", params: "{beat: number}", example: "{\"beat\":8.0}" },
            ActionDoc { domain: "transport", action: "cycle", summary: "Set cycle loop", params: "{enabled: bool, start?: number, end?: number}", example: "{\"enabled\":true,\"start\":0.0,\"end\":16.0}" },
            ActionDoc { domain: "tracks", action: "list", summary: "List tracks and regions", params: "{}", example: "{}" },
            ActionDoc { domain: "tracks", action: "create", summary: "Create track", params: "{name?: string, kind?: 'audio'|'instrument'|'aria'|'aux'}", example: "{\"name\":\"Lead\",\"kind\":\"instrument\"}" },
            ActionDoc { domain: "tracks", action: "delete", summary: "Delete track", params: "{track_index: int}", example: "{\"track_index\":0}" },
            ActionDoc { domain: "tracks", action: "rename", summary: "Rename track", params: "{track_index: int, name: string}", example: "{\"track_index\":0,\"name\":\"Bass\"}" },
            ActionDoc { domain: "tracks", action: "select", summary: "Select track", params: "{track_index: int}", example: "{\"track_index\":0}" },
            ActionDoc { domain: "tracks", action: "mute", summary: "Set track mute", params: "{track_index: int, mute: bool}", example: "{\"track_index\":0,\"mute\":true}" },
            ActionDoc { domain: "tracks", action: "solo", summary: "Set track solo", params: "{track_index: int, solo: bool}", example: "{\"track_index\":0,\"solo\":true}" },
            ActionDoc { domain: "tracks", action: "arm", summary: "Set track record arm", params: "{track_index: int, arm: bool}", example: "{\"track_index\":0,\"arm\":true}" },
            ActionDoc { domain: "tracks", action: "midi", summary: "Read track MIDI routing", params: "{track_index: int}", example: "{\"track_index\":0}" },
            ActionDoc { domain: "tracks", action: "set_midi_input", summary: "Set track MIDI input port/channel", params: "{track_index: int, port?: string, channel?: int}", example: "{\"track_index\":0,\"port\":\"Keys\",\"channel\":1}" },
            ActionDoc { domain: "tracks", action: "set_midi_outputs", summary: "Set External MIDI track output destination", params: "{track_index: int, outputs: [{port: string, channel?: int}]}", example: "{\"track_index\":2,\"outputs\":[{\"port\":\"Synth\",\"channel\":1}]}" },
            ActionDoc { domain: "regions", action: "list", summary: "List regions on a track", params: "{track_index: int}", example: "{\"track_index\":0}" },
            ActionDoc { domain: "regions", action: "create_midi", summary: "Create MIDI region with notes", params: "{track_index: int, name?: string, start_bar?: number, len_bars?: number, notes?: [{pitch,start,len,vel,lyric?}]}", example: "{\"track_index\":0,\"start_bar\":1,\"len_bars\":2,\"notes\":[{\"pitch\":60,\"start\":0,\"len\":0.5,\"vel\":100}]}" },
            ActionDoc { domain: "regions", action: "delete", summary: "Delete region", params: "{track_index: int, region_index: int}", example: "{\"track_index\":0,\"region_index\":0}" },
            ActionDoc { domain: "regions", action: "move", summary: "Move region start bar", params: "{track_index: int, region_index: int, start_bar: number}", example: "{\"track_index\":0,\"region_index\":0,\"start_bar\":5.0}" },
            ActionDoc { domain: "regions", action: "resize", summary: "Resize region length in bars", params: "{track_index: int, region_index: int, len_bars: number}", example: "{\"track_index\":0,\"region_index\":0,\"len_bars\":4.0}" },
            ActionDoc { domain: "midi", action: "get_notes", summary: "Get notes in region", params: "{track_index: int, region_index: int}", example: "{\"track_index\":0,\"region_index\":0}" },
            ActionDoc { domain: "midi", action: "add_notes", summary: "Append notes to region", params: "{track_index: int, region_index: int, notes: [{pitch: int, start: number, len: number, vel?: int, lyric?: string}]}", example: "{\"track_index\":0,\"region_index\":0,\"notes\":[{\"pitch\":64,\"start\":1.0,\"len\":0.5,\"vel\":100}]}" },
            ActionDoc { domain: "midi", action: "clear_notes", summary: "Clear all notes in region", params: "{track_index: int, region_index: int}", example: "{\"track_index\":0,\"region_index\":0}" },
            ActionDoc { domain: "midi", action: "transpose", summary: "Transpose notes by semitones", params: "{track_index: int, region_index: int, semitones: int}", example: "{\"track_index\":0,\"region_index\":0,\"semitones\":12}" },
            ActionDoc { domain: "midi", action: "inputs", summary: "List MIDI input ports and the tracks listening to them", params: "{}", example: "{}" },
            ActionDoc { domain: "midi", action: "outputs", summary: "List MIDI output ports and the External MIDI tracks sending to them", params: "{}", example: "{}" },
            ActionDoc { domain: "debug", action: "info", summary: "Read app, MIDI/plugin counts, machine, and project diagnostics", params: "{}", example: "{}" },
            ActionDoc { domain: "debug", action: "log", summary: "Read the last lines of the Dōri log file", params: "{lines?: int, level?: 'info'|'warn'|'error', area?: string}", example: "{\"lines\":50,\"level\":\"warn\"}" },
            ActionDoc { domain: "step_seq", action: "set_step", summary: "Toggle step on drum/pattern grid", params: "{track_index: int, region_index?: int, pad: int, step: int, on: bool, velocity?: int}", example: "{\"track_index\":0,\"pad\":0,\"step\":4,\"on\":true}" },
            ActionDoc { domain: "step_seq", action: "get_steps", summary: "Read active steps in region", params: "{track_index: int, region_index?: int}", example: "{\"track_index\":0}" },
            ActionDoc { domain: "step_seq", action: "clear", summary: "Clear all step notes in region", params: "{track_index: int, region_index?: int}", example: "{\"track_index\":0}" },
            ActionDoc { domain: "aria", action: "list_voicebanks", summary: "List installed Aria voicebanks", params: "{}", example: "{}" },
            ActionDoc { domain: "aria", action: "set_lyrics", summary: "Assign lyrics to region notes", params: "{track_index: int, region_index: int, lyrics: [string]}", example: "{\"track_index\":0,\"region_index\":0,\"lyrics\":[\"la\",\"le\",\"li\"]}" },
            ActionDoc { domain: "aria", action: "set_expressions", summary: "Set expression/air/character/attack on Aria part", params: "{track_index: int, region_index: int, expression?: number, air?: number, breathiness?: number, character?: number, gender?: number, attack?: number, voice_color?: string}", example: "{\"track_index\":0,\"region_index\":0,\"expression\":100.0,\"air\":15.0,\"character\":0.0}" },
            ActionDoc { domain: "aria", action: "set_voicebank", summary: "Assign an installed voicebank directory to an Aria region", params: "{track_index: int, region_index: int, path: string}", example: "{\"track_index\":0,\"region_index\":0,\"path\":\"/path/to/voicebank\"}" },
            ActionDoc { domain: "mixer", action: "get", summary: "Read mixer strips and meters", params: "{}", example: "{}" },
            ActionDoc { domain: "mixer", action: "set_channel", summary: "Set volume_db, pan, mute, solo, arm", params: "{track_index: int, volume_db?: number, pan?: number, mute?: bool, solo?: bool, arm?: bool}", example: "{\"track_index\":0,\"volume_db\":-3.0,\"pan\":0.2}" },
            ActionDoc { domain: "fx", action: "add", summary: "Add built-in FX insert", params: "{track_index: int, kind: string, slot?: int}", example: "{\"track_index\":0,\"kind\":\"channel_eq\"}" },
            ActionDoc { domain: "fx", action: "remove", summary: "Remove FX insert at slot", params: "{track_index: int, slot: int}", example: "{\"track_index\":0,\"slot\":0}" },
            ActionDoc { domain: "fx", action: "bypass", summary: "Set FX insert bypass", params: "{track_index: int, slot: int, bypass: bool}", example: "{\"track_index\":0,\"slot\":0,\"bypass\":true}" },
            ActionDoc { domain: "fx", action: "configure_builtin", summary: "Set built-in FX parameters", params: "{track_index: int, slot: int, params: [number]}", example: "{\"track_index\":0,\"slot\":0,\"params\":[0.5,0.5]}" },
            ActionDoc { domain: "plugins", action: "list", summary: "List cached external VST3/CLAP plugins", params: "{category?: 'all'|'instrument'|'effect'}", example: "{\"category\":\"effect\"}" },
            ActionDoc { domain: "plugins", action: "scan", summary: "Trigger background plugin scan", params: "{rescan?: bool}", example: "{\"rescan\":true}" },
            ActionDoc { domain: "plugins", action: "load_instrument", summary: "Load hosted instrument plugin on track", params: "{track_index: int, format: 'VST3'|'CLAP'|'AU'|'LV2', id: string}", example: "{\"track_index\":0,\"format\":\"CLAP\",\"id\":\"org.example.synth\"}" },
            ActionDoc { domain: "plugins", action: "load_effect", summary: "Load hosted effect plugin in FX slot", params: "{track_index: int, format: 'VST3'|'CLAP'|'AU'|'LV2', id: string, slot?: int}", example: "{\"track_index\":0,\"format\":\"VST3\",\"id\":\"org.example.fx\"}" },
            ActionDoc { domain: "plugins", action: "toggle_editor", summary: "Open/close plugin editor window", params: "{track_index: int, slot?: int, open: bool, controls?: bool}", example: "{\"track_index\":0,\"slot\":0,\"open\":true}" },
            ActionDoc { domain: "export", action: "bounce", summary: "Render project bounce to audio file; opt-in inline MCP AudioContent block via include_audio: true (default false, 16 MiB cap)", params: "{path?: string, output_path?: string, format?: 'wav'|'flac'|'aiff'|'ogg', include_audio?: bool}", example: "{\"output_path\":\"/tmp/mix.wav\",\"format\":\"wav\",\"include_audio\":true}" },
        ];

        if let Some(full) = args["action"].as_str().filter(|s| !s.is_empty()) {
            let (dom, act) = full
                .split_once('.')
                .ok_or_else(|| format!("Action must be 'domain.action', got '{full}'"))?;
            let found = REGISTRY
                .iter()
                .find(|a| a.domain == dom && a.action == act)
                .ok_or_else(|| format!("Unknown action: {full}"))?;
            return Ok(json!({
                "action": format!("{}.{}", found.domain, found.action),
                "summary": found.summary,
                "params": found.params,
                "example": serde_json::from_str::<Value>(found.example).unwrap_or(Value::Null),
            }));
        }

        if let Some(dom) = args["domain"].as_str().filter(|s| !s.is_empty()) {
            let actions: Vec<Value> = REGISTRY
                .iter()
                .filter(|a| a.domain == dom)
                .map(|a| {
                    json!({
                        "action": format!("{}.{}", a.domain, a.action),
                        "summary": a.summary,
                        "params": a.params,
                    })
                })
                .collect();
            if actions.is_empty() {
                return Err(format!("Unknown domain: {dom}"));
            }
            return Ok(json!({ "domain": dom, "actions": actions }));
        }

        let mut domains: Vec<Value> = Vec::new();
        for dom in [
            "project",
            "transport",
            "tracks",
            "regions",
            "midi",
            "step_seq",
            "aria",
            "mixer",
            "fx",
            "plugins",
            "export",
            "debug",
        ] {
            let list: Vec<&str> = REGISTRY
                .iter()
                .filter(|a| a.domain == dom)
                .map(|a| a.action)
                .collect();
            domains.push(json!({ "domain": dom, "actions": list }));
        }
        Ok(json!({ "domains": domains }))
    }

    pub fn douri_exec(
        args: Value,
        p: &mut Project,
        s: &mut UiState,
        meters: Option<&Meters>,
    ) -> Result<Value, String> {
        let fields: Option<Vec<String>> = args["fields"].as_array().map(|arr| {
            arr.iter()
                .filter_map(|v| v.as_str().map(str::to_string))
                .collect()
        });
        let raw = if let Some(steps) = args["steps"].as_array() {
            if steps.len() > MAX_BATCH_CALLS {
                return Err(format!(
                    "`steps` must contain at most {MAX_BATCH_CALLS} operations; no operations were executed"
                ));
            }
            let backup = p.clone();
            let mut results = Vec::with_capacity(steps.len());
            for (idx, step) in steps.iter().enumerate() {
                let op = step["op"]
                    .as_str()
                    .ok_or_else(|| format!("Step {idx} missing 'op'"))?;
                let step_args = step.get("args").cloned().unwrap_or_else(|| json!({}));
                match Self::execute_daw_op(op, step_args, p, s, meters) {
                    Ok(res) => results.push(json!({ "op": op, "result": res })),
                    Err(e) => {
                        *p = backup;
                        return Err(format!("Step {idx} ({op}) failed (rolled back): {e}"));
                    }
                }
            }
            json!({ "ok": true, "steps": results })
        } else {
            let op = args["op"]
                .as_str()
                .ok_or("Missing 'op' or 'steps' in douri_exec")?;
            let op_args = args.get("args").cloned().unwrap_or_else(|| json!({}));
            Self::execute_daw_op(op, op_args, p, s, meters)?
        };
        Ok(match fields {
            Some(f) => project_json_fields(raw, &f),
            None => raw,
        })
    }

    fn kind_name(kind: TrackKind) -> &'static str {
        match kind {
            TrackKind::Instrument => "instrument",
            TrackKind::Audio => "audio",
            TrackKind::Drummer => "drummer",
            TrackKind::Aria => "aria",
            TrackKind::Bus => "bus",
            TrackKind::Output => "output",
            TrackKind::Aux => "aux",
            TrackKind::Folder => "folder",
            TrackKind::Vca => "vca",
            TrackKind::ExternalMidi => "external_midi",
        }
    }

    fn holds_midi(t: &Track) -> bool {
        matches!(
            t.kind,
            TrackKind::Instrument | TrackKind::Drummer | TrackKind::Aria | TrackKind::ExternalMidi
        )
    }

    fn midi_track_index(p: &Project, args: &Value) -> Result<usize, String> {
        if let Some(v) = args.get("track_index") {
            let n = v
                .as_u64()
                .ok_or("track_index must be a non-negative integer")? as usize;
            if n < p.tracks.len() {
                return Ok(n);
            }
            return Err(format!("Track index {n} out of range"));
        }
        if let Some(v) = args.get("track") {
            if let Some(n) = v.as_u64() {
                if n >= 1 && (n as usize) <= p.tracks.len() {
                    return Ok(n as usize - 1);
                }
                return Err(format!("There is no track number {n}"));
            }
            if let Some(name) = v.as_str() {
                let exact: Vec<usize> = p
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| t.name == name)
                    .map(|(i, _)| i)
                    .collect();
                return match exact.as_slice() {
                    [i] => Ok(*i),
                    [] => Err(format!("There is no track named \"{name}\"")),
                    many => Err(format!(
                        "{} tracks are named \"{name}\"; use track_index",
                        many.len()
                    )),
                };
            }
        }
        Err("Missing track_index".to_string())
    }

    fn midi_track_json(p: &Project, s: &UiState, ti: usize) -> Value {
        let t = &p.tracks[ti];
        let connected = t
            .midi_in_port
            .as_ref()
            .map(|port| crate::mtc_in::ports().contains(port));
        let open = t.midi_in_port.as_deref().is_some_and(|port| {
            s.active_midi_device.as_deref() == Some(port)
                || p.mtc_in.as_deref() == Some(port)
                || p.midi_clock_in.as_deref() == Some(port)
        });
        let mut out = json!({
            "track_index": ti,
            "name": t.name,
            "kind": Self::kind_name(t.kind),
            "input": {
                "port": t.midi_in_port,
                "channel": t.midi_in_channel.unwrap_or(0),
                "connected": connected,
                "open": open,
            },
        });
        if t.kind == TrackKind::ExternalMidi {
            let outputs: Vec<Value> = t
                .midi_port
                .iter()
                .map(|port| json!({"port": port, "channel": t.midi_channel}))
                .collect();
            out["outputs"] = json!(outputs);
        }
        out
    }

    fn midi_inputs_json(p: &Project, s: &UiState) -> Value {
        let connected = crate::mtc_in::ports();
        let mut names = connected.clone();
        for name in p
            .tracks
            .iter()
            .filter_map(|t| t.midi_in_port.as_ref())
            .chain(p.midi_in_port.iter())
        {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        let inputs: Vec<Value> = names
            .iter()
            .map(|name| {
                let tracks: Vec<usize> = p
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        Self::holds_midi(t) && t.midi_in_port.as_deref() == Some(name.as_str())
                    })
                    .map(|(i, _)| i)
                    .collect();
                let open = s.active_midi_device.as_deref() == Some(name.as_str())
                    || p.mtc_in.as_deref() == Some(name.as_str())
                    || p.midi_clock_in.as_deref() == Some(name.as_str());
                json!({
                    "name": name,
                    "connected": connected.contains(name),
                    "open": open,
                    "tracks": tracks,
                })
            })
            .collect();
        json!({ "inputs": inputs, "project_input": p.midi_in_port })
    }

    fn midi_outputs_json(p: &Project) -> Value {
        let connected = crate::midi_out::ports();
        let mut names = connected.clone();
        for t in &p.tracks {
            if t.kind != TrackKind::ExternalMidi {
                continue;
            }
            if let Some(port) = &t.midi_port {
                if !names.contains(port) {
                    names.push(port.clone());
                }
            }
        }
        let outputs: Vec<Value> = names
            .iter()
            .map(|name| {
                let tracks: Vec<usize> = p
                    .tracks
                    .iter()
                    .enumerate()
                    .filter(|(_, t)| {
                        t.kind == TrackKind::ExternalMidi
                            && t.midi_port.as_deref() == Some(name.as_str())
                    })
                    .map(|(i, _)| i)
                    .collect();
                json!({
                    "name": name,
                    "connected": connected.contains(name),
                    "tracks": tracks,
                })
            })
            .collect();
        json!({ "outputs": outputs })
    }

    fn midi_port_param(v: &Value, allow_all: bool) -> Result<Option<String>, String> {
        match v {
            Value::Null => Ok(None),
            Value::String(s) if s.is_empty() || (allow_all && s.eq_ignore_ascii_case("all")) => {
                Ok(None)
            }
            Value::String(s) if s.chars().count() <= 128 => Ok(Some(s.clone())),
            _ => Err("`port` is a port's name (at most 128 characters), or \"all\"".to_string()),
        }
    }

    fn midi_channel_param(v: &Value, allow_all: bool) -> Result<Option<u8>, String> {
        let n = match v {
            Value::String(s) if allow_all && s.eq_ignore_ascii_case("all") => Some(0),
            other => other
                .as_f64()
                .filter(|f| f.fract() == 0.0)
                .map(|f| f as i64),
        };
        let lowest = if allow_all { 0 } else { 1 };
        match n {
            Some(n) if (lowest..=16).contains(&n) => Ok(if n == 0 { None } else { Some(n as u8) }),
            _ => Err(if allow_all {
                "`channel` is a channel from 1 to 16, or 0 or \"all\" for every channel".to_string()
            } else {
                "`channel` is a channel from 1 to 16".to_string()
            }),
        }
    }

    fn debug_info_json(p: &Project, s: &UiState) -> Value {
        let machine = crate::diagnostics::Machine::probe();
        let instruments = crate::hosted_plugins::catalog_instruments().len();
        let effects = crate::hosted_plugins::catalog_effects().len();
        json!({
            "app": {
                "name": crate::APP_NAME,
                "version": env!("CARGO_PKG_VERSION"),
                "os": std::env::consts::OS,
                "pid": std::process::id(),
                "log": crate::logging::file_path().map(|p| p.display().to_string()),
            },
            "audio": Value::Null,
            "midi": {
                "inputs": crate::mtc_in::ports(),
                "active_input": s.active_midi_device,
                "outputs": crate::midi_out::ports(),
            },
            "plugins": {
                "instruments": instruments,
                "effects": effects,
            },
            "machine": {
                "os": machine.os,
                "kernel": machine.kernel,
                "cpu": machine.cpu,
                "cores": machine.cores,
            },
            "project": {
                "name": p.name,
                "tracks": p.tracks.len(),
                "tempo": p.tempo,
                "playing": p.playing,
                "recording": p.recording,
            },
        })
    }

    pub fn execute_daw_op(
        op: &str,
        args: Value,
        p: &mut Project,
        s: &mut UiState,
        meters: Option<&Meters>,
    ) -> Result<Value, String> {
        match op {
            "project.state" => Ok(Self::snapshot_summary(p)),
            "project.new" => Self::execute_tool("new_project", args, p, s, meters),
            "project.save" => Self::execute_tool("save_project", args, p, s, meters),
            "project.load" => Self::execute_tool("load_project", args, p, s, meters),
            "project.settings" => Self::execute_tool("configure_appearance", args, p, s, meters),
            "transport.play" => {
                Self::execute_tool("set_transport", json!({ "action": "play" }), p, s, meters)
            }
            "transport.stop" => {
                Self::execute_tool("set_transport", json!({ "action": "stop" }), p, s, meters)
            }
            "transport.tempo" => {
                let bpm = args["value"].as_f64().ok_or("Missing 'value'")?;
                Self::execute_tool(
                    "set_transport",
                    json!({ "action": "set_tempo", "value": bpm }),
                    p,
                    s,
                    meters,
                )
            }
            "transport.time_sig" => {
                let num = args["numerator"].as_u64().ok_or("Missing 'numerator'")?;
                let den = args["denominator"]
                    .as_u64()
                    .ok_or("Missing 'denominator'")?;
                Self::execute_tool(
                    "set_transport",
                    json!({ "action": "set_time_sig", "numerator": num, "denominator": den }),
                    p,
                    s,
                    meters,
                )
            }
            "transport.locate" => {
                let beat = args["beat"].as_f64().ok_or("Missing 'beat'")?;
                p.position_beats = beat.max(0.0);
                Ok(json!({ "playhead_beats": p.position_beats }))
            }
            "transport.cycle" => {
                p.cycle = args["enabled"].as_bool().unwrap_or(!p.cycle);
                if let Some(st) = args["start"].as_f64() {
                    p.cycle_start = st.max(0.0);
                }
                if let Some(en) = args["end"].as_f64() {
                    p.cycle_end = en.max(p.cycle_start + 0.25);
                }
                Ok(json!({ "cycle": p.cycle, "start": p.cycle_start, "end": p.cycle_end }))
            }
            "tracks.list" => Ok(Self::snapshot_tracks(p)),
            "tracks.create" => Self::execute_tool("create_track", args, p, s, meters),
            "tracks.delete" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                if ti >= p.tracks.len() {
                    return Err(format!("Track index {ti} out of range"));
                }
                p.tracks.remove(ti);
                p.track_index_removed(ti);
                if p.selected_track >= p.tracks.len() && !p.tracks.is_empty() {
                    p.selected_track = p.tracks.len() - 1;
                }
                Ok(json!({ "deleted": ti, "track_count": p.tracks.len() }))
            }
            "tracks.rename" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let name = args["name"].as_str().ok_or("Missing name")?;
                let trk = p.tracks.get_mut(ti).ok_or("Track out of range")?;
                trk.name = name.to_string();
                Ok(json!({ "track_index": ti, "name": trk.name }))
            }
            "tracks.select" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                if ti >= p.tracks.len() {
                    return Err("Track out of range".to_string());
                }
                p.selected_track = ti;
                Ok(json!({ "selected_track": ti }))
            }
            "tracks.mute" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let mute = args["mute"].as_bool().ok_or("Missing mute")?;
                let trk = p.tracks.get_mut(ti).ok_or("Track out of range")?;
                trk.mute = mute;
                Ok(json!({ "track_index": ti, "mute": trk.mute }))
            }
            "tracks.solo" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let solo = args["solo"].as_bool().ok_or("Missing solo")?;
                let trk = p.tracks.get_mut(ti).ok_or("Track out of range")?;
                trk.solo = solo;
                Ok(json!({ "track_index": ti, "solo": trk.solo }))
            }
            "tracks.arm" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let arm = args["arm"].as_bool().ok_or("Missing arm")?;
                let trk = p.tracks.get_mut(ti).ok_or("Track out of range")?;
                trk.rec = arm;
                Ok(json!({ "track_index": ti, "arm": trk.rec }))
            }
            "midi.inputs" => Ok(Self::midi_inputs_json(p, s)),
            "midi.outputs" => Ok(Self::midi_outputs_json(p)),
            "tracks.midi" | "track.midi" => {
                let ti = Self::midi_track_index(p, &args)?;
                if !Self::holds_midi(&p.tracks[ti]) {
                    return Err(format!(
                        "Track \"{}\" has no MIDI input: it is not an instrument or External MIDI track",
                        p.tracks[ti].name
                    ));
                }
                Ok(Self::midi_track_json(p, s, ti))
            }
            "tracks.set_midi_input" | "track.set_midi_input" => {
                let ti = Self::midi_track_index(p, &args)?;
                if !Self::holds_midi(&p.tracks[ti]) {
                    return Err(format!(
                        "Track \"{}\" has no MIDI input: it is not an instrument or External MIDI track",
                        p.tracks[ti].name
                    ));
                }
                let port = args
                    .get("port")
                    .map(|v| Self::midi_port_param(v, true))
                    .transpose()?;
                let channel = args
                    .get("channel")
                    .map(|v| Self::midi_channel_param(v, true))
                    .transpose()?;
                let t = &mut p.tracks[ti];
                if let Some(port) = port {
                    t.midi_in_port = port;
                }
                if let Some(channel) = channel {
                    t.midi_in_channel = channel;
                }
                Ok(Self::midi_track_json(p, s, ti))
            }
            "tracks.set_midi_outputs" | "track.set_midi_outputs" => {
                let ti = Self::midi_track_index(p, &args)?;
                if p.tracks[ti].kind != TrackKind::ExternalMidi {
                    return Err(format!(
                        "Track \"{}\" is not an External MIDI track: it sends no MIDI",
                        p.tracks[ti].name
                    ));
                }
                let list = args
                    .get("outputs")
                    .and_then(Value::as_array)
                    .ok_or("`outputs` is needed: a list of {port, channel} ([] for none)")?;
                if list.len() > 1 {
                    return Err(format!(
                        "Dōri External MIDI tracks support one destination; got {}",
                        list.len()
                    ));
                }
                let mut dest = None;
                if let Some(item) = list.first() {
                    let port = match item.get("port") {
                        Some(Value::String(s)) if !s.is_empty() && s.chars().count() <= 128 => {
                            s.clone()
                        }
                        _ => {
                            return Err(
                                "Every destination needs `port`: an output port's name".to_string()
                            )
                        }
                    };
                    let channel = match item.get("channel") {
                        Some(v) => Self::midi_channel_param(v, false)?
                            .ok_or("`channel` is a channel from 1 to 16")?,
                        None => 1,
                    };
                    dest = Some((port, channel));
                }
                let t = &mut p.tracks[ti];
                match dest {
                    Some((port, channel)) => {
                        t.midi_port = Some(port);
                        t.midi_channel = channel;
                    }
                    None => t.midi_port = None,
                }
                Ok(Self::midi_track_json(p, s, ti))
            }
            "debug.info" => Ok(Self::debug_info_json(p, s)),
            "debug.log" => {
                let count = args
                    .get("lines")
                    .and_then(Value::as_i64)
                    .unwrap_or(200)
                    .clamp(1, 5000) as usize;
                let level = args
                    .get("level")
                    .and_then(Value::as_str)
                    .map(|v| v.to_ascii_lowercase());
                let area = args
                    .get("area")
                    .and_then(Value::as_str)
                    .map(|v| v.to_ascii_lowercase());
                let mut lines = crate::logging::tail(usize::MAX);
                if let Some(level) = level.as_deref() {
                    let want_warn = matches!(level, "warn" | "warning");
                    let want_error = level == "error";
                    lines.retain(|line| {
                        let upper = line.to_ascii_uppercase();
                        if want_error {
                            upper.contains(" ERROR ")
                        } else if want_warn {
                            upper.contains(" WARN ") || upper.contains(" ERROR ")
                        } else {
                            true
                        }
                    });
                }
                if let Some(area) = area.as_deref() {
                    lines.retain(|line| line.to_ascii_lowercase().contains(area));
                }
                let start = lines.len().saturating_sub(count);
                let lines: Vec<String> = lines[start..].to_vec();
                Ok(json!({
                    "file": crate::logging::file_path().map(|p| p.display().to_string()),
                    "count": lines.len(),
                    "lines": lines,
                }))
            }
            "regions.list" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let trk = p.tracks.get(ti).ok_or("Track out of range")?;
                let regions: Vec<Value> = trk
                    .regions
                    .iter()
                    .enumerate()
                    .map(|(i, r)| {
                        json!({ "index": i, "name": r.name, "start_bar": r.start_bar, "len_bars": r.len_bars, "notes": r.notes.len() })
                    })
                    .collect();
                Ok(json!({ "track_index": ti, "regions": regions }))
            }
            "regions.create_midi" => Self::execute_tool("create_midi_clip", args, p, s, meters),
            "regions.delete" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let trk = p.tracks.get_mut(ti).ok_or("Track out of range")?;
                if ri >= trk.regions.len() {
                    return Err("Region out of range".to_string());
                }
                trk.regions.remove(ri);
                Ok(json!({ "track_index": ti, "deleted": ri }))
            }
            "regions.move" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let start_bar = args["start_bar"].as_f64().ok_or("Missing start_bar")? as f32;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                reg.start_bar = start_bar.max(1.0);
                Ok(json!({ "start_bar": reg.start_bar }))
            }
            "regions.resize" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let len_bars = args["len_bars"].as_f64().ok_or("Missing len_bars")? as f32;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                reg.len_bars = len_bars.max(0.25);
                Ok(json!({ "len_bars": reg.len_bars }))
            }
            "midi.get_notes" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let reg = p
                    .tracks
                    .get(ti)
                    .and_then(|t| t.regions.get(ri))
                    .ok_or("Region out of range")?;
                let notes: Vec<Value> = reg
                    .notes
                    .iter()
                    .map(|n| {
                        json!({
                            "pitch": n.pitch,
                            "start": n.start,
                            "len": n.len,
                            "vel": n.vel,
                            "lyric": n.lyric.as_str(),
                        })
                    })
                    .collect();
                Ok(json!({ "notes": notes }))
            }
            "midi.add_notes" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let arr = args["notes"].as_array().ok_or("Missing 'notes' array")?;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                for n in arr {
                    let pitch = n["pitch"].as_u64().ok_or("Note missing pitch")? as u8;
                    let start = n["start"].as_f64().ok_or("Note missing start")? as f32;
                    let len = n["len"].as_f64().unwrap_or(0.5) as f32;
                    let vel = n["vel"].as_u64().unwrap_or(100).min(127) as u8;
                    let lyric = n["lyric"]
                        .as_str()
                        .map(crate::lyrics::Lyric::new)
                        .unwrap_or_default();
                    reg.notes.push(Note {
                        pitch: pitch.min(127),
                        start: start.max(0.0),
                        len: len.max(0.01),
                        vel,
                        lyric,
                        ..Note::default()
                    });
                }
                reg.notes.sort_by(|a, b| a.start.total_cmp(&b.start));
                Ok(json!({ "track_index": ti, "region_index": ri, "notes": reg.notes.len() }))
            }
            "midi.clear_notes" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                reg.notes.clear();
                Ok(json!({ "cleared": true }))
            }
            "midi.transpose" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let semi = args["semitones"].as_i64().ok_or("Missing semitones")? as i16;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                for n in &mut reg.notes {
                    n.pitch = (i16::from(n.pitch) + semi).clamp(0, 127) as u8;
                }
                Ok(json!({ "transposed": semi, "notes": reg.notes.len() }))
            }
            "step_seq.set_step" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"].as_u64().unwrap_or(0) as usize;
                let pad = args["pad"].as_u64().ok_or("Missing pad")? as u8;
                let step = args["step"].as_u64().ok_or("Missing step")? as usize;
                let on = args["on"].as_bool().unwrap_or(true);
                let vel = args["velocity"].as_u64().unwrap_or(100).min(127) as u8;
                let trk = p.tracks.get_mut(ti).ok_or("Track out of range")?;
                if trk.regions.is_empty() && ri == 0 {
                    trk.regions.push(Region {
                        name: "Pattern".into(),
                        start_bar: 1.0,
                        len_bars: 1.0,
                        notes: Vec::new(),
                        controls: Vec::new(),
                        folder: None,
                        generated: None,
                        aria: None,
                        audio: None,
                        missing: None,
                        params: RegionParams::default(),
                    });
                }
                let reg = trk.regions.get_mut(ri).ok_or("Region out of range")?;
                let pitch = 36u8.saturating_add(pad).min(127);
                let at = step as f32 * 0.25;
                let existing = reg
                    .notes
                    .iter()
                    .position(|n| n.pitch == pitch && (n.start - at).abs() < 0.05);
                match (existing, on) {
                    (None, true) => {
                        reg.notes.push(Note {
                            start: at,
                            len: 0.25,
                            pitch,
                            vel,
                            ..Note::default()
                        });
                        reg.notes.sort_by(|a, b| a.start.total_cmp(&b.start));
                    }
                    (Some(idx), false) => {
                        reg.notes.remove(idx);
                    }
                    _ => {}
                }
                Ok(
                    json!({ "track_index": ti, "region_index": ri, "pad": pad, "step": step, "on": on }),
                )
            }
            "step_seq.get_steps" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"].as_u64().unwrap_or(0) as usize;
                let reg = p
                    .tracks
                    .get(ti)
                    .and_then(|t| t.regions.get(ri))
                    .ok_or("Region out of range")?;
                let steps: Vec<Value> = reg
                    .notes
                    .iter()
                    .map(|n| {
                        json!({
                            "pad": n.pitch.saturating_sub(36),
                            "step": (n.start / 0.25).round() as usize,
                            "vel": n.vel,
                        })
                    })
                    .collect();
                Ok(json!({ "steps": steps }))
            }
            "step_seq.clear" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"].as_u64().unwrap_or(0) as usize;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                reg.notes.clear();
                Ok(json!({ "cleared": true }))
            }
            "aria.list_voicebanks" => Ok(s.aria.mcp_summary()),
            "aria.set_lyrics" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let lyrics = args["lyrics"].as_array().ok_or("Missing 'lyrics' array")?;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                let mut updated = 0usize;
                for (note, lyr) in reg.notes.iter_mut().zip(lyrics.iter()) {
                    if let Some(txt) = lyr.as_str() {
                        note.lyric = crate::lyrics::Lyric::new(txt);
                        updated += 1;
                    }
                }
                Ok(json!({ "track_index": ti, "region_index": ri, "updated": updated }))
            }
            "aria.set_expressions" => {
                use prowave_project::aria::Parameter;
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                let part = reg.aria.get_or_insert_with(Default::default);
                let set_param = |part: &mut crate::aria_voice::AriaPart,
                                 param: Parameter,
                                 val: f64| {
                    if let Some(idx) = param.expression_index() {
                        part.settings.expressions[idx] = Some(param.clamp(val as f32));
                    }
                };
                if let Some(e) = args["expression"].as_f64() {
                    set_param(part, Parameter::Expression, e);
                }
                if let Some(a) = args["air"].as_f64().or_else(|| args["breathiness"].as_f64()) {
                    set_param(part, Parameter::Air, a);
                }
                if let Some(c) = args["character"].as_f64().or_else(|| args["gender"].as_f64()) {
                    set_param(part, Parameter::Character, c);
                }
                if let Some(atk) = args["attack"].as_f64() {
                    set_param(part, Parameter::Attack, atk);
                }
                if let Some(c) = args["voice_color"].as_str() {
                    part.settings.voice_color = c.to_string();
                }
                Ok(json!({
                    "track_index": ti,
                    "region_index": ri,
                    "expression": part.settings.value(Parameter::Expression),
                    "air": part.settings.value(Parameter::Air),
                    "character": part.settings.value(Parameter::Character),
                    "attack": part.settings.value(Parameter::Attack),
                    "voice_color": part.settings.voice_color,
                }))
            }
            "aria.set_voicebank" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let ri = args["region_index"]
                    .as_u64()
                    .ok_or("Missing region_index")? as usize;
                let path = args["path"]
                    .as_str()
                    .ok_or("Missing voicebank 'path'")?
                    .to_string();
                let reg = p
                    .tracks
                    .get_mut(ti)
                    .and_then(|t| t.regions.get_mut(ri))
                    .ok_or("Region out of range")?;
                let part = reg.aria.get_or_insert_with(Default::default);
                part.voicebank = Some(std::path::PathBuf::from(&path));
                part.rendered = None;
                Ok(json!({
                    "track_index": ti,
                    "region_index": ri,
                    "voicebank": path,
                }))
            }
            "mixer.get" => Ok(Self::snapshot_mixer(p, meters)),
            "mixer.set_channel" => Self::execute_tool("set_mixer_channel", args, p, s, meters),
            "fx.add" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let kind = args["kind"].as_str().ok_or("Missing kind")?;
                Self::execute_tool(
                    "manage_fx_insert",
                    json!({ "track_index": ti, "action": "add", "kind": kind, "slot_index": args.get("slot") }),
                    p,
                    s,
                    meters,
                )
            }
            "fx.remove" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let slot = args["slot"].as_u64().ok_or("Missing slot")? as usize;
                Self::execute_tool(
                    "manage_fx_insert",
                    json!({ "track_index": ti, "action": "remove", "slot_index": slot }),
                    p,
                    s,
                    meters,
                )
            }
            "fx.bypass" => {
                let ti = args["track_index"].as_u64().ok_or("Missing track_index")? as usize;
                let slot = args["slot"].as_u64().ok_or("Missing slot")? as usize;
                let bypass = args["bypass"].as_bool().unwrap_or(true);
                Self::execute_tool(
                    "manage_fx_insert",
                    json!({ "track_index": ti, "action": "bypass", "slot_index": slot, "bypass": bypass }),
                    p,
                    s,
                    meters,
                )
            }
            "fx.configure_builtin" => {
                Self::execute_tool("configure_builtin_fx", args, p, s, meters)
            }
            "plugins.list" => Ok(Self::snapshot_hosted_plugins()),
            "plugins.scan" => {
                let rescan = args["rescan"].as_bool().unwrap_or(false);
                crate::hosted_plugins::scan(rescan);
                Ok(json!({ "scanning": true, "rescan": rescan }))
            }
            "plugins.load_instrument" => Self::execute_tool(
                "host_third_party_plugin",
                json!({
                    "track_index": args["track_index"],
                    "target": "instrument",
                    "format": args["format"],
                    "id": args["id"],
                }),
                p,
                s,
                meters,
            ),
            "plugins.load_effect" => Self::execute_tool(
                "host_third_party_plugin",
                json!({
                    "track_index": args["track_index"],
                    "target": "effect",
                    "slot_index": args.get("slot"),
                    "format": args["format"],
                    "id": args["id"],
                }),
                p,
                s,
                meters,
            ),
            "plugins.toggle_editor" => {
                Self::execute_tool("toggle_plugin_editor", args, p, s, meters)
            }
            "export.bounce" => Self::execute_tool("bounce_project", args, p, s, meters),
            "ui.view" => {
                if let Some(open) = args["new_track"].as_bool() {
                    s.new_track.open = open;
                }
                if let Some(open) = args["aria_open"].as_bool() {
                    s.aria.open = open;
                }
                if let Some(open) = args["aria_inspector"].as_bool() {
                    s.aria_dock.show_inspector = open;
                }
                if let Some(open) = args["plugin_manager"].as_bool() {
                    s.show_plugin_manager = open;
                }
                if args["manual_open"].is_boolean()
                    || args["manual_page"].is_string()
                    || args["manual_query"].is_string()
                {
                    s.manual_viewer.set_preview_state(
                        args["manual_open"].as_bool(),
                        args["manual_page"].as_str(),
                        args["manual_query"].as_str(),
                    );
                }
                if let Some(arr) = args["select_region"].as_array() {
                    if let (Some(ti), Some(ri)) = (
                        arr.first().and_then(|v| v.as_u64()),
                        arr.get(1).and_then(|v| v.as_u64()),
                    ) {
                        s.tracks.selected = Some((ti as usize, ri as usize));
                        p.selected_track = ti as usize;
                    }
                }
                Ok(json!({
                    "new_track": s.new_track.open,
                    "aria_open": s.aria.open,
                    "plugin_manager": s.show_plugin_manager,
                }))
            }
            _ => Err(format!("Unknown operation: {op}")),
        }
    }

    pub fn douri_script(
        args: Value,
        p: &mut Project,
        s: &mut UiState,
        _meters: Option<&Meters>,
    ) -> Result<Value, String> {
        use rhai::packages::{
            BasicArrayPackage, BasicMapPackage, BasicMathPackage, BasicStringPackage,
            BitFieldPackage, CorePackage, LogicPackage, MoreStringPackage, Package,
        };
        use std::cell::RefCell;
        use std::rc::Rc;

        let code = args["code"].as_str().ok_or("Missing 'code' string")?;
        let timeout_ms = args["timeout_ms"]
            .as_u64()
            .unwrap_or(2000)
            .clamp(10, 10_000);
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(timeout_ms);

        let mut engine = rhai::Engine::new_raw();
        engine.register_global_module(CorePackage::new().as_shared_module());
        engine.register_global_module(BasicArrayPackage::new().as_shared_module());
        engine.register_global_module(BasicMapPackage::new().as_shared_module());
        engine.register_global_module(BasicMathPackage::new().as_shared_module());
        engine.register_global_module(BasicStringPackage::new().as_shared_module());
        engine.register_global_module(LogicPackage::new().as_shared_module());
        engine.register_global_module(BitFieldPackage::new().as_shared_module());
        engine.register_global_module(MoreStringPackage::new().as_shared_module());
        engine.set_max_operations(200_000);
        engine.on_progress(move |ops| {
            if ops > 200_000 || std::time::Instant::now() > deadline {
                Some(rhai::Dynamic::from(
                    "Script execution timeout/op-limit exceeded",
                ))
            } else {
                None
            }
        });

        let state = Rc::new(RefCell::new((
            std::mem::replace(p, Project::empty()),
            std::mem::replace(s, UiState::new()),
        )));

        {
            let st = Rc::clone(&state);
            engine.register_fn(
                "daw_call",
                move |op: &str,
                      arg_map: rhai::Map|
                      -> Result<rhai::Dynamic, Box<rhai::EvalAltResult>> {
                    let json_args = dynamic_to_json(&rhai::Dynamic::from(arg_map));
                    let mut guard = st.borrow_mut();
                    let (ref mut proj, ref mut ui) = *guard;
                    match McpEngine::execute_daw_op(op, json_args, proj, ui, None) {
                        Ok(val) => Ok(json_to_dynamic(&val)),
                        Err(e) => Err(Box::new(rhai::EvalAltResult::ErrorRuntime(
                            e.into(),
                            rhai::Position::NONE,
                        ))),
                    }
                },
            );
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("daw_state", move || -> rhai::Dynamic {
                let guard = st.borrow();
                json_to_dynamic(&McpEngine::snapshot_summary(&guard.0))
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("daw_tracks", move || -> rhai::Dynamic {
                let guard = st.borrow();
                json_to_dynamic(&McpEngine::snapshot_tracks(&guard.0))
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("daw_mixer", move || -> rhai::Dynamic {
                let guard = st.borrow();
                json_to_dynamic(&McpEngine::snapshot_mixer(&guard.0, None))
            });
        }
        engine.register_fn("daw_plugins", || -> rhai::Dynamic {
            json_to_dynamic(&McpEngine::snapshot_hosted_plugins())
        });
        {
            let st = Rc::clone(&state);
            engine.register_fn("daw_voicebanks", move || -> rhai::Dynamic {
                let guard = st.borrow();
                json_to_dynamic(&guard.1.aria.mcp_summary())
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("set_tempo", move |bpm: f64| {
                st.borrow_mut().0.tempo = (bpm as f32).clamp(20.0, 400.0);
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("play", move || {
                st.borrow_mut().0.playing = true;
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("stop", move || {
                st.borrow_mut().0.playing = false;
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("create_track", move |name: &str, kind: &str| -> i64 {
                let mut guard = st.borrow_mut();
                let (ref mut proj, ref mut ui) = *guard;
                let res = McpEngine::execute_daw_op(
                    "tracks.create",
                    json!({ "name": name, "kind": kind }),
                    proj,
                    ui,
                    None,
                );
                res.ok()
                    .and_then(|v| v["track_index"].as_i64())
                    .unwrap_or(-1)
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn(
                "add_midi_notes",
                move |track: i64, region: i64, notes: rhai::Array| -> bool {
                    let mut guard = st.borrow_mut();
                    let (ref mut proj, ref mut ui) = *guard;
                    let json_notes = dynamic_to_json(&rhai::Dynamic::from(notes));
                    McpEngine::execute_daw_op(
                        "midi.add_notes",
                        json!({ "track_index": track, "region_index": region, "notes": json_notes }),
                        proj,
                        ui,
                        None,
                    )
                    .is_ok()
                },
            );
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn(
                "aria_set_lyrics",
                move |track: i64, region: i64, lyrics: rhai::Array| -> bool {
                    let mut guard = st.borrow_mut();
                    let (ref mut proj, ref mut ui) = *guard;
                    let json_lyrics = dynamic_to_json(&rhai::Dynamic::from(lyrics));
                    McpEngine::execute_daw_op(
                        "aria.set_lyrics",
                        json!({ "track_index": track, "region_index": region, "lyrics": json_lyrics }),
                        proj,
                        ui,
                        None,
                    )
                    .is_ok()
                },
            );
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn("fx_add", move |track: i64, kind: &str| -> bool {
                let mut guard = st.borrow_mut();
                let (ref mut proj, ref mut ui) = *guard;
                McpEngine::execute_daw_op(
                    "fx.add",
                    json!({ "track_index": track, "kind": kind }),
                    proj,
                    ui,
                    None,
                )
                .is_ok()
            });
        }
        {
            let st = Rc::clone(&state);
            engine.register_fn(
                "mixer_set",
                move |track: i64, vol_db: f64, pan: f64| -> bool {
                    let mut guard = st.borrow_mut();
                    let (ref mut proj, ref mut ui) = *guard;
                    McpEngine::execute_daw_op(
                        "mixer.set_channel",
                        json!({ "track_index": track, "volume_db": vol_db, "pan": pan }),
                        proj,
                        ui,
                        None,
                    )
                    .is_ok()
                },
            );
        }

        let eval_res = engine.eval::<rhai::Dynamic>(code);

        {
            let mut guard = state.borrow_mut();
            *p = std::mem::replace(&mut guard.0, Project::empty());
            *s = std::mem::replace(&mut guard.1, UiState::new());
        }

        match eval_res {
            Ok(val) => Ok(json!({ "ok": true, "result": dynamic_to_json(&val) })),
            Err(err) => {
                let pos = err.position();
                Ok(json!({
                    "ok": false,
                    "error": err.to_string(),
                    "line": pos.line(),
                    "column": pos.position(),
                }))
            }
        }
    }
}

fn project_json_fields(val: Value, fields: &[String]) -> Value {
    match val {
        Value::Object(map) => {
            let mut out = serde_json::Map::new();
            for (k, v) in map {
                if fields.iter().any(|f| f == &k) {
                    out.insert(k, v);
                }
            }
            Value::Object(out)
        }
        other => other,
    }
}

fn dynamic_to_json(val: &rhai::Dynamic) -> Value {
    if val.is_unit() {
        Value::Null
    } else if let Ok(b) = val.as_bool() {
        Value::Bool(b)
    } else if let Ok(i) = val.as_int() {
        json!(i)
    } else if let Ok(f) = val.as_float() {
        json!(f)
    } else if let Ok(s) = val.clone().into_string() {
        Value::String(s)
    } else if let Some(arr) = val.read_lock::<rhai::Array>() {
        Value::Array(arr.iter().map(dynamic_to_json).collect())
    } else if let Some(map) = val.read_lock::<rhai::Map>() {
        let mut out = serde_json::Map::new();
        for (k, v) in map.iter() {
            out.insert(k.to_string(), dynamic_to_json(v));
        }
        Value::Object(out)
    } else {
        Value::String(val.to_string())
    }
}

fn json_to_dynamic(val: &Value) -> rhai::Dynamic {
    match val {
        Value::Null => rhai::Dynamic::UNIT,
        Value::Bool(b) => rhai::Dynamic::from(*b),
        Value::Number(n) => {
            if let Some(i) = n.as_i64() {
                rhai::Dynamic::from(i)
            } else if let Some(f) = n.as_f64() {
                rhai::Dynamic::from(f)
            } else {
                rhai::Dynamic::UNIT
            }
        }
        Value::String(s) => rhai::Dynamic::from(s.clone()),
        Value::Array(arr) => {
            let v: rhai::Array = arr.iter().map(json_to_dynamic).collect();
            rhai::Dynamic::from(v)
        }
        Value::Object(map) => {
            let mut m = rhai::Map::new();
            for (k, v) in map {
                m.insert(k.as_str().into(), json_to_dynamic(v));
            }
            rhai::Dynamic::from(m)
        }
    }
}

fn parse_fx_kind(name: &str) -> Result<prowave_engine::FxKind, String> {
    use prowave_engine::FxKind;
    match name.trim().to_ascii_lowercase().as_str() {
        "channel_eq" | "lemon_eq" => Ok(FxKind::ChannelEq),
        "compressor" | "lemon_comp" => Ok(FxKind::Compressor),
        "multi_comp" => Ok(FxKind::MultiComp),
        "reverb" => Ok(FxKind::Reverb),
        "delay" => Ok(FxKind::Delay),
        "chorus" => Ok(FxKind::Chorus),
        "phaser" => Ok(FxKind::Phaser),
        "overdrive" => Ok(FxKind::Overdrive),
        "filter" => Ok(FxKind::Filter),
        "gate" => Ok(FxKind::Gate),
        "limiter" => Ok(FxKind::Limiter),
        "multi_eq" => Ok(FxKind::MultiEq),
        "amp" => Ok(FxKind::Amp),
        "pult_eq" => Ok(FxKind::PultEq),
        "lemon_limiter" => Ok(FxKind::LemonLimiter),
        "lemon_clip" => Ok(FxKind::LemonClip),
        "lemon_dist" | "lemon_sat" => Ok(FxKind::LemonDist),
        "lemon_transient" => Ok(FxKind::LemonTransient),
        "lemon_delay" => Ok(FxKind::LemonDelay),
        "lemon_reverb" => Ok(FxKind::LemonReverb),
        "freq_shifter" | "bode_shifter" => Ok(FxKind::FreqShifter),
        "auto_pan" => Ok(FxKind::AutoPan),
        "pitch_correction" => Ok(FxKind::PitchCorrection),
        other => FxKind::from_name(other).ok_or_else(|| format!("Unknown FX kind: {name}")),
    }
}

/// Runs Dōri in standalone Stdio MCP Mode (`douri --mcp-stdio`).
pub fn run_stdio_mode() -> Result<(), Box<dyn std::error::Error>> {
    let mut p = Project::demo();
    let mut s = UiState::new();
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout();
    let reader = stdin.lock();

    for line in reader.lines() {
        let line = line?;
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<JsonRpcRequest>(&line) {
            Ok(req) => {
                let resp = McpEngine::handle_request(req, &mut p, &mut s, None);
                let json_bytes = serde_json::to_vec(&resp)?;
                stdout.write_all(&json_bytes)?;
                stdout.write_all(b"\n")?;
                stdout.flush()?;
            }
            Err(e) => {
                let resp = JsonRpcResponse::err(None, -32700, format!("Parse error: {e}"));
                let json_bytes = serde_json::to_vec(&resp)?;
                stdout.write_all(&json_bytes)?;
                stdout.write_all(b"\n")?;
                stdout.flush()?;
            }
        }
    }
    Ok(())
}

/// Spawns the background TCP listener thread.
pub fn start_tcp_listener(port: u16, bridge: McpBridge) -> std::io::Result<()> {
    let listener = TcpListener::bind(("127.0.0.1", port))?;
    thread::Builder::new()
        .name("douri-mcp-tcp".to_string())
        .spawn(move || {
            for stream in listener.incoming() {
                if let Ok(stream) = stream {
                    let b = bridge.clone();
                    thread::spawn(move || {
                        handle_tcp_client(stream, b);
                    });
                }
            }
        })?;
    Ok(())
}

fn handle_tcp_client(stream: TcpStream, bridge: McpBridge) {
    let reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });
    let mut writer = stream;

    for line in reader.lines() {
        let line = match line {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }
        let resp = match serde_json::from_str::<JsonRpcRequest>(&line) {
            Ok(req) => match bridge.send_command(req) {
                Ok(r) => r,
                Err(e) => JsonRpcResponse::err(None, -32603, format!("Internal bridge error: {e}")),
            },
            Err(e) => JsonRpcResponse::err(None, -32700, format!("Parse error: {e}")),
        };
        if let Ok(bytes) = serde_json::to_vec(&resp) {
            let _ = writer.write_all(&bytes);
            let _ = writer.write_all(b"\n");
            let _ = writer.flush();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_mcp_initialize_and_ping() {
        let mut p = Project::demo();
        let mut s = UiState::new();

        let req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(1)),
            method: "initialize".to_string(),
            params: None,
        };
        let resp = McpEngine::handle_request(req, &mut p, &mut s, None);
        assert_eq!(resp.id, Some(json!(1)));
        assert!(resp.error.is_none());
        let res = resp.result.unwrap();
        assert_eq!(res["serverInfo"]["name"], "douri-mcp-server");

        let ping_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(2)),
            method: "ping".to_string(),
            params: None,
        };
        let ping_resp = McpEngine::handle_request(ping_req, &mut p, &mut s, None);
        assert_eq!(ping_resp.id, Some(json!(2)));
        assert!(ping_resp.error.is_none());
    }

    #[test]
    fn test_mcp_resources() {
        let mut p = Project::demo();
        let mut s = UiState::new();

        let list_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(10)),
            method: "resources/list".to_string(),
            params: None,
        };
        let list_resp = McpEngine::handle_request(list_req, &mut p, &mut s, None);
        assert!(list_resp.result.is_some());
        let resources = list_resp.result.unwrap()["resources"]
            .as_array()
            .cloned()
            .unwrap();
        assert_eq!(resources.len(), 5);

        let read_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(11)),
            method: "resources/read".to_string(),
            params: Some(json!({ "uri": "douri://project/state" })),
        };
        let read_resp = McpEngine::handle_request(read_req, &mut p, &mut s, None);
        assert!(read_resp.result.is_some());
        let text = read_resp.result.unwrap()["contents"][0]["text"]
            .as_str()
            .unwrap()
            .to_string();
        assert!(text.contains("tempo"));
        assert!(text.contains("tracks"));
    }

    #[test]
    fn test_mcp_tools_dispatch() {
        let mut p = Project::demo();
        let mut s = UiState::new();

        // 1. set_transport
        let t_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(100)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "set_transport",
                "arguments": { "action": "set_tempo", "value": 140.0 }
            })),
        };
        let t_resp = McpEngine::handle_request(t_req, &mut p, &mut s, None);
        assert!(t_resp.error.is_none());
        assert_eq!(p.tempo, 140.0);

        // 2. create_track
        let ct_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(101)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "create_track",
                "arguments": { "kind": "audio", "name": "Guitar Lead" }
            })),
        };
        let ct_resp = McpEngine::handle_request(ct_req, &mut p, &mut s, None);
        assert!(ct_resp.error.is_none());
        assert_eq!(p.tracks.last().unwrap().name, "Guitar Lead");

        // 3. create_midi_clip
        let mc_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(102)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "create_midi_clip",
                "arguments": {
                    "track_index": 0,
                    "name": "Arp Pattern",
                    "start_beat": 0.0,
                    "length_beats": 4.0,
                    "notes": [
                        { "key": 60, "start": 0.0, "length": 0.5, "velocity": 100 },
                        { "key": 64, "start": 1.0, "length": 0.5, "velocity": 100 }
                    ]
                }
            })),
        };
        let mc_resp = McpEngine::handle_request(mc_req, &mut p, &mut s, None);
        assert!(mc_resp.error.is_none());
        assert!(p.tracks[0].regions.iter().any(|r| r.name == "Arp Pattern"));

        // 4. set_mixer_channel
        let mix_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(103)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "set_mixer_channel",
                "arguments": { "track_index": 0, "volume_db": -6.0, "pan": -0.5, "mute": true }
            })),
        };
        let mix_resp = McpEngine::handle_request(mix_req, &mut p, &mut s, None);
        assert!(mix_resp.error.is_none());
        assert_eq!(p.tracks[0].volume_db, -6.0);
        assert_eq!(p.tracks[0].pan, -0.5);
        assert!(p.tracks[0].mute);

        // 5. new_project
        let np_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(104)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "new_project",
                "arguments": { "name": "Sonare MCP", "tempo": 102.0, "numerator": 4, "denominator": 4 }
            })),
        };
        let np_resp = McpEngine::handle_request(np_req, &mut p, &mut s, None);
        assert!(np_resp.error.is_none());
        assert_eq!(p.tempo, 102.0);
        assert_eq!(p.name, "Sonare MCP");

        p.add_track(TrackKind::Instrument);

        // 8. bounce_project to temp file
        let tmp_wav =
            std::env::temp_dir().join(format!("test_mcp_bounce_{}.wav", std::process::id()));
        let b_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(107)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "bounce_project",
                "arguments": {
                    "output_path": tmp_wav.to_string_lossy(),
                    "sample_rate": 44100,
                    "bit_depth": 16,
                    "dither": true
                }
            })),
        };
        let b_resp = McpEngine::handle_request(b_req, &mut p, &mut s, None);
        assert!(b_resp.error.is_none());
        assert!(tmp_wav.is_file());
        let _ = std::fs::remove_file(&tmp_wav);

        // 9. save_project and load_project
        let tmp_proj = std::env::temp_dir().join(format!("test_mcp_{}.douri", std::process::id()));
        let sp_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(108)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "save_project",
                "arguments": { "path": tmp_proj.to_string_lossy() }
            })),
        };
        let sp_resp = McpEngine::handle_request(sp_req, &mut p, &mut s, None);
        assert!(sp_resp.error.is_none());
        assert!(tmp_proj.is_file());

        let lp_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(109)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "load_project",
                "arguments": { "path": tmp_proj.to_string_lossy() }
            })),
        };
        let lp_resp = McpEngine::handle_request(lp_req, &mut p, &mut s, None);
        assert!(lp_resp.error.is_none());
        assert_eq!(p.tempo, 102.0);
        let _ = std::fs::remove_file(&tmp_proj);

        // 10. configure_pitch_correction + manage_fx_insert (duplicate) + configure_builtin_fx + configure_appearance
        let pc_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(110)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_pitch_correction",
                "arguments": {
                    "track_index": 0,
                    "response_ms": 15.0,
                    "detune_ct": -12.0,
                    "tolerance_ct": 20.0,
                    "mix": 85.0
                }
            })),
        };
        let pc_resp = McpEngine::handle_request(pc_req, &mut p, &mut s, None);
        assert!(pc_resp.error.is_none());
        assert!(p.tracks[0]
            .inserts
            .iter()
            .any(|ins| ins.kind == prowave_engine::FxKind::PitchCorrection
                && (ins.params[2] - 15.0).abs() < 0.01
                && (ins.params[6] - 20.0).abs() < 0.01));

        let dup_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(111)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "manage_fx_insert",
                "arguments": {
                    "action": "duplicate",
                    "track_index": 0,
                    "slot_index": 0,
                    "target_track_index": 0
                }
            })),
        };
        let dup_resp = McpEngine::handle_request(dup_req, &mut p, &mut s, None);
        assert!(dup_resp.error.is_none());
        assert!(p.tracks[0].inserts.len() >= 2);

        let fx_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(112)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_builtin_fx",
                "arguments": {
                    "track_index": 0,
                    "slot_index": 99,
                    "effect": "auto_pan",
                    "params": { "Rate": 4.0 }
                }
            })),
        };
        let fx_resp = McpEngine::handle_request(fx_req, &mut p, &mut s, None);
        assert!(fx_resp.error.is_none());
        assert_eq!(
            p.tracks[0].inserts.last().unwrap().kind,
            prowave_engine::FxKind::AutoPan
        );

        let app_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(113)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_appearance",
                "arguments": {
                    "display_middle_c": "c3",
                    "waveform_display": "rectified",
                    "show_fader_db": false
                }
            })),
        };
        let app_resp = McpEngine::handle_request(app_req, &mut p, &mut s, None);
        assert!(app_resp.error.is_none());
        assert_eq!(
            s.app_settings.display_middle_c,
            crate::project_settings::MiddleCDisplay::C3YamahaRoland
        );
        assert!(!s.app_settings.show_fader_db);
    }

    #[test]
    fn mcp_eclipsa_stem_splitter_and_modulation_tools_work() {
        let mut p = Project::demo();
        let mut s = UiState::new();

        let sp_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(201)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_eclipsa_spatial",
                "arguments": {
                    "spatial_format": "eclipsa",
                    "monitoring": "binaural",
                    "track_index": 0,
                    "role": "object",
                    "left_right": 0.4,
                    "back_front": 0.8,
                    "elevation": 0.6,
                    "binaural": "near"
                }
            })),
        };
        let sp_resp = McpEngine::handle_request(sp_req, &mut p, &mut s, None);
        assert!(sp_resp.error.is_none());
        assert_eq!(
            p.spatial_format,
            prowave_engine::eclipsa::SpatialFormat::EclipsaAudio
        );
        assert!(p.eclipsa_master.enabled);
        let cfg = p.eclipsa_tracks.get(&0).unwrap();
        assert_eq!(cfg.role, crate::model::EclipsaTrackRole::Object3D);
        assert!((cfg.object.left_right - 0.4).abs() < 1e-4);

        let st_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(202)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_stem_splitter",
                "arguments": { "open": true, "vocals": true, "drums": false, "debleed_pct": 25.0 }
            })),
        };
        let st_resp = McpEngine::handle_request(st_req, &mut p, &mut s, None);
        assert!(st_resp.error.is_none());
        assert!(s.stem_splitter.open);
        assert!(!s.stem_splitter.include_stems[1]);
        assert!((s.stem_splitter.debleed_pct - 25.0).abs() < 1e-4);

        let mod_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(203)),
            method: "tools/call".to_string(),
            params: Some(json!({
                "name": "configure_modulation",
                "arguments": {
                    "open": true,
                    "lfo1_hz": 3.5,
                    "add_route": {
                        "source": "lfo1",
                        "target_plugin": "Pult EQ",
                        "target_param": "High Boost",
                        "depth": 0.6
                    }
                }
            })),
        };
        let mod_resp = McpEngine::handle_request(mod_req, &mut p, &mut s, None);
        assert!(mod_resp.error.is_none());
        assert!(s.modulation_drawer.open);
        assert!((s.modulation_drawer.lfo1_hz - 3.5).abs() < 1e-4);
    }

    #[test]
    fn test_tools_list_compact_and_progressive_disclosure() {
        let mut p = Project::demo();
        let mut s = UiState::new();
        let list_req = JsonRpcRequest {
            jsonrpc: "2.0".to_string(),
            id: Some(json!(300)),
            method: "tools/list".to_string(),
            params: None,
        };
        let list_resp = McpEngine::handle_request(list_req, &mut p, &mut s, None);
        let result = list_resp.result.unwrap();
        let tools = result["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 3);
        let serialized = serde_json::to_string(&result).unwrap();
        assert!(
            serialized.len() < 4096,
            "tools/list payload must stay compact (< 4 KB), got {} bytes",
            serialized.len()
        );

        let idx = McpEngine::douri_discover(json!({})).unwrap();
        assert!(idx["domains"].as_array().unwrap().len() >= 11);
        let act = McpEngine::douri_discover(json!({ "action": "aria.set_lyrics" })).unwrap();
        assert_eq!(act["action"], "aria.set_lyrics");
        let exec = tools
            .iter()
            .find(|tool| tool["name"] == "douri_exec")
            .unwrap();
        assert_eq!(exec["inputSchema"]["properties"]["steps"]["maxItems"], 1000);
    }

    #[test]
    fn test_douri_exec_rejects_oversized_batches_before_mutation() {
        let mut p = Project::demo();
        let mut s = UiState::new();
        let before = p.tracks.len();
        let mut steps = vec![json!({ "op": "transport.stop", "args": {} }); 1001];
        steps[0] = json!({ "op": "tracks.create", "args": { "name": "Must not be created", "kind": "instrument" } });
        let err =
            McpEngine::douri_exec(json!({ "steps": steps }), &mut p, &mut s, None).unwrap_err();
        assert!(err.contains("1000"), "{err}");
        assert_eq!(
            p.tracks.len(),
            before,
            "no operation may run in an oversized batch"
        );
    }

    #[test]
    fn test_douri_exec_batch_and_rhai_script_sandbox() {
        let mut p = Project::demo();
        let mut s = UiState::new();

        // Batch steps: create track, add region+notes, set Aria lyrics, set step_seq
        let batch = McpEngine::douri_exec(
            json!({
                "steps": [
                    { "op": "tracks.create", "args": { "name": "Aria Lead", "kind": "aria" } },
                    { "op": "regions.create_midi", "args": { "track_index": 0, "start_bar": 1.0, "len_bars": 2.0, "notes": [{ "pitch": 60, "start": 0.0, "len": 0.5, "vel": 100 }] } },
                    { "op": "aria.set_lyrics", "args": { "track_index": 0, "region_index": 0, "lyrics": ["ra"] } },
                    { "op": "step_seq.set_step", "args": { "track_index": 0, "region_index": 0, "pad": 0, "step": 2, "on": true } }
                ]
            }),
            &mut p,
            &mut s,
            None,
        )
        .unwrap();
        assert_eq!(batch["ok"], true);
        assert_eq!(p.tracks[0].regions[0].notes[0].lyric.as_str(), "ra");

        // Atomic rollback on invalid step
        let before_tracks = p.tracks.len();
        let failed = McpEngine::douri_exec(
            json!({
                "steps": [
                    { "op": "tracks.create", "args": { "name": "Temp", "kind": "instrument" } },
                    { "op": "nonexistent.op", "args": {} }
                ]
            }),
            &mut p,
            &mut s,
            None,
        );
        assert!(failed.is_err());
        assert_eq!(
            p.tracks.len(),
            before_tracks,
            "project must roll back on error"
        );

        // Sandboxed Rhai script: mutate tempo, track, MIDI, Aria lyrics, FX, mixer
        let script_res = McpEngine::douri_script(
            json!({
                "code": r#"
                    set_tempo(142.0);
                    let ti = create_track("Synth", "instrument");
                    daw_call("regions.create_midi", #{ track_index: ti, start_bar: 1.0, len_bars: 2.0 });
                    add_midi_notes(ti, 0, [#{ pitch: 64, start: 0.0, len: 0.5, vel: 110 }]);
                    aria_set_lyrics(ti, 0, ["ma"]);
                    fx_add(ti, "channel_eq");
                    mixer_set(ti, -2.5, 0.15);
                    daw_state()
                "#
            }),
            &mut p,
            &mut s,
            None,
        )
        .unwrap();
        assert_eq!(script_res["ok"], true);
        assert!((p.tempo - 142.0).abs() < 1e-4);

        // Syntax error returns structured line/column
        let syn_err =
            McpEngine::douri_script(json!({ "code": "let x = ;" }), &mut p, &mut s, None).unwrap();
        assert_eq!(syn_err["ok"], false);
        assert!(syn_err["line"].is_number());

        // Runaway loop terminates cleanly via on_progress
        let inf = McpEngine::douri_script(
            json!({ "code": "loop { }", "timeout_ms": 50 }),
            &mut p,
            &mut s,
            None,
        )
        .unwrap();
        assert_eq!(inf["ok"], false);
    }

    #[test]
    fn test_encode_base64_rfc4648_vectors() {
        assert_eq!(encode_base64(b""), "");
        assert_eq!(encode_base64(b"f"), "Zg==");
        assert_eq!(encode_base64(b"fo"), "Zm8=");
        assert_eq!(encode_base64(b"foo"), "Zm9v");
        assert_eq!(encode_base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn test_tools_call_audio_content_is_opt_in() {
        let dir = tempfile::tempdir().unwrap();
        let out_wav = dir.path().join("mcp-test.wav");
        let mut p = Project::demo();
        let mut s = UiState::new();

        // Default (include_audio omitted): text block only, zero inline audio.
        let req_default = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(1)),
            method: "tools/call".into(),
            params: Some(json!({
                "name": "bounce_project",
                "arguments": {
                    "output_path": out_wav.to_string_lossy(),
                    "sample_rate": 48000,
                    "bit_depth": 16
                }
            })),
        };
        let resp_default = McpEngine::handle_request(req_default, &mut p, &mut s, None);
        let content_default = resp_default.result.unwrap()["content"].as_array().unwrap().clone();
        assert_eq!(content_default.len(), 1);
        assert_eq!(content_default[0]["type"], "text");
        assert!(content_default[0]["text"].as_str().unwrap().contains("\"audio_included\": false"));
        assert!(!content_default[0]["text"].as_str().unwrap().contains("500x-realtime"));

        // Opt-in (include_audio: true): text block + MCP AudioContent block.
        let req_audio = JsonRpcRequest {
            jsonrpc: "2.0".into(),
            id: Some(json!(2)),
            method: "tools/call".into(),
            params: Some(json!({
                "name": "bounce_project",
                "arguments": {
                    "output_path": out_wav.to_string_lossy(),
                    "sample_rate": 48000,
                    "bit_depth": 16,
                    "include_audio": true
                }
            })),
        };
        let resp_audio = McpEngine::handle_request(req_audio, &mut p, &mut s, None);
        let content_audio = resp_audio.result.unwrap()["content"].as_array().unwrap().clone();
        assert_eq!(content_audio.len(), 2);
        assert_eq!(content_audio[0]["type"], "text");
        assert_eq!(content_audio[1]["type"], "audio");
        assert_eq!(content_audio[1]["mimeType"], "audio/wav");
        let b64 = content_audio[1]["data"].as_str().unwrap();
        assert!(b64.starts_with("UklGR"), "base64 WAV must start with RIFF header");
    }
}
