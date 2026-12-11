# SECURITY.md — Dōri

## 1. Overview

**Dōri** (`triadwoozie/douri`) is a cross-platform digital audio workstation written in Rust. It processes untrusted audio and container files (`.wav`, `.aiff`, `.caf`, `.mp3`, `.flac`, `.ogg`, `.mka`/`.mkv`), MIDI files, third-party plugins (CLAP, VST3, LV2, LADSPA), project and editorial files (`.douri`, `.prowave`, `.logicx`/`.band`, `.otio`), reverb impulse responses, multisample instruments, `.zip` sample packs, local IPC/OSC messages, and user-supplied ONNX models for stem separation. A compromise in one of these paths could expose microphone input, local files, or network access.

Dōri keeps file input, IPC and inference off the audio callback. Debug builds use allocation guards on the real-time processing path.

---

## 2. Threat Model

| Threat | Vector / Actor | Impact | Mitigation |
| --- | --- | --- | --- |
| **Malicious audio, container, or IR file** (oversized chunks, malformed `.caf`/`.aiff` loop metadata, corrupt Matroska blocks, multi-GB IRs) | Internet downloads, File Browser, Tagged User Loops | RCE in decoder, OOM DoS, audio thread stall | Pure-Rust `symphonia` + custom bounded tagged loop parser (zero C/C++ media FFI), strict chunk/sample-rate/channel limits, `500 MB` IR cap, off-audio-thread decoding |
| **Malicious third-party plugin** (compromised or buggy CLAP, VST3, LV2, or LADSPA binary) | Untrusted plugin downloads | Arbitrary code execution, keylogging, mic capture, file encryption | Out-of-process plugin host, OS-level FS/network sandboxing, heartbeat watchdog + auto-restart, quarantine after repeated crashes, explicit user consent for external folder access |
| **Malicious project, bundle, or sample archive** (`.douri`, `.logicx`/`.band`, `.otio`, `.zip` sample pack, sampler patch with path traversal) | Shared projects, online sample packs, editorial interchange | Zip Slip file overwrite (`~/.ssh/`, startup scripts), deserialization DoS | Canonical path containment checks (`canonical_dest.starts_with(&canonical_root)`), rejection of `..` and symlinks, file count/size caps, safe `serde` deserialization |
| **Malicious MIDI file or Rhai / MCP script** (SysEx flood, infinite loop, memory exhaustion) | Imported `.mid`, MIDI FX scripting, MCP automation | UI/audio freeze, unauthorized file/command execution | MIDI file (`100 MB`) and SysEx size limits, sandboxed Rhai engine (no FS, network, or process APIs), strict operation count and `10 ms` execution timeout |
| **Malicious IPC or OSC packet** (oversized Alloy timeline snapshot, malformed UDP OSC flood, `NaN`/`Inf` parameter injection) | Local process or LAN peer (`alloy_sync`, OSC UDP) | Memory exhaustion, transport desync, invalid DSP state | Disabled-by-default OSC bound to `127.0.0.1`, local IPC, `1 MiB` IPC / `8 KiB` UDP frame limits, finite float validation |
| **Supply chain or model compromise** (malicious crate update, tampered Sound Library archive or ONNX weights) | `crates.io`, external pack mirrors, user-supplied model files | Backdoor in a build or unsafe input to a local parser | Committed `Cargo.lock`, dependency checks, and trusted sources for user-supplied files |

---

## 3. Secure Coding Rules

### 3.1 Rust & Real-Time Audio Engine Guarantees

* **Workspace `unsafe` Restriction:** `#![forbid(unsafe_code)]` is enabled across workspace crates by default. `unsafe` is permitted only in low-level platform FFI boundaries:
* `crates/prowave-engine/` audio backend / PipeWire / shared-memory ring-buffer shims
* Out-of-process plugin host C ABI boundaries (CLAP, VST3, LV2, LADSPA)
* Explicit SIMD kernels where benchmarked and necessary
* Every `unsafe` block requires a `// SAFETY:` comment documenting upheld invariants and verification under `cargo miri` where applicable.


* **Zero real-time allocations:** `crates/prowave-engine/` uses `assert_no_alloc` around processing in debug builds. The real-time callback must never allocate heap memory, block on mutexes, touch the filesystem, or perform network or IPC I/O.
* **Panic Prevention:** `clippy::unwrap_used` and `clippy::expect_used` are denied in engine, DSP, instrument, and plugin-host crates.
* **Buffer & Process Boundaries:**
* All audio process buffers are validated against `MAX_BLOCK_SIZE = 8192`.
* `std::process::Command` is forbidden outside `xtask`, the out-of-process plugin host launcher, and explicit user-triggered OS file-manager actions.
* `std::fs` is forbidden inside real-time audio processing modules.



### 3.2 Audio, Container & Project Parsing

Keep file probing and decoding off the audio callback. Set resource ceilings for each parser and run long-running media decoding on workers. The following is an example of bounded input:

```rust
const MAX_AUDIO_CHUNK_SIZE: u64 = 500 * 1024 * 1024; // 500 MB
const MAX_SAMPLE_RATE: u32 = 192_000;
const MAX_CHANNELS: u16 = 64;
const MAX_IR_SIZE: u64 = 500 * 1024 * 1024;
const MAX_PROJECT_FILES: usize = 10_000;
const MAX_MIDI_FILE_SIZE: u64 = 100 * 1024 * 1024;
const MAX_IPC_FRAME_SIZE: usize = 1024 * 1024; // 1 MiB

fn decode_audio(path: &Path) -> Result<AudioBuffer> {
    let file = File::open(path)?;
    let bounded_reader = file.take(MAX_AUDIO_CHUNK_SIZE);
    // Probe with pure-Rust symphonia; reject > MAX_SAMPLE_RATE or > MAX_CHANNELS
}

```

* **Pure-Rust Media Demuxing:** Use `symphonia` (`.wav`, `.aiff`, `.mp3`, `.flac`, `.ogg`, and Matroska `.mka`/`.mkv`) and Dōri's pure-Rust `.caf`/`.aiff` tagged loop reader rather than C/C++ multimedia libraries.
* **Archive & Bundle Extraction (Zip Slip Guard):** When opening `.douri`, `.prowave`, `.logicx`/`.band`, `.h2drumkit`, or `.zip` sample packs, reject entries containing `..`, root prefixes, or symlinks, canonicalize target paths, verify `canonical_dest.starts_with(&canonical_root)`, and cap extracted entries at `MAX_PROJECT_FILES`.
* **Editorial & Multisample Parsers:** Validate OpenTimelineIO (`.otio`) JSON depth/size and sanitize external sample references inside `.sfz`, `.exs`, `.sf2`, `.gig`, Akai (`.akp`/`.pgm`/`.xpm`), and E-Mu (`.sbk`/`.ebk`) instruments so relative paths cannot escape the instrument's base directory.

### 3.3 Out-of-Process Plugin Hosting & Sandboxing

Third-party plugins are never loaded in-process inside the main Dōri DAW binary:

```text
[ Dōri Main Process ] <-- Lock-Free SHM Ringbuf + IPC --> [ Out-of-Process Plugin Host ]
                                                            - CLAP / VST3 / LV2 / LADSPA
                                                            - seccomp-bpf + landlock (Linux)
                                                            - Low IL + Job Object (Windows)
                                                            - No network, restricted FS
                                                            - 5s scan timeout & heartbeat watchdog

```

* **Linux:** Apply `landlock` filesystem rules (read-only access to plugin bundle and approved sample directories; read/write restricted to a per-instance temp directory) and `seccomp-bpf` syscall filtering with network socket creation blocked by default.
* **Windows:** Launch plugin host workers at Low Integrity Level inside a restricted Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, UI/desktop isolation) without administrative privileges or network access.
* **Crash Isolation & Quarantine:** The engine monitors plugin workers via a `2 s` heartbeat. If a plugin crashes or hangs, Dōri isolates the fault, keeps project playback running, logs diagnostics to `<config_dir>/douri/logs/sandbox.log`, and quarantines plugins in `quarantine.json` after 3 consecutive crashes. Plugin scanning enforces a `5 s` timeout per binary.
* **Folder Access Consent:** Plugins requesting access to external sample folders prompt the user explicitly (*"Allow [Plugin Name] read access to ~/Music/Samples? Allow / Allow Once / Deny"*).

### 3.4 Rhai Scripting & MCP Server Security (`mcp_server.rs`)

* **Rhai MIDI FX & Automation Sandbox:** Disable all filesystem, environment, network, and process modules in the Rhai `Engine`. Enforce strict AST depth limits, maximum operation counts (`max_operations`), `1 MB` script memory ceilings, and a `10 ms` execution timeout per processing quantum.
* **MCP Server:** Exposed over local stdio / loopback transport only. Validate all JSON-RPC payloads against strict schemas, require explicit user enablement for mutating project actions, and confine file operations to the active project directory.

### 3.5 Local IPC & OSC Security (`alloy_sync.rs` & OSC)

* **Alloy Live-Sync IPC:** The Unix socket (`/tmp/douri_blender.sock`) uses `0600` permissions and checks the peer's UID. The Windows named pipe (`\\.\pipe\douri_blender`) rejects remote clients and uses Windows' default access controls. The bridge limits messages to `1 MiB`, validates the protocol version, and deduplicates `seq` values. Live timeline snapshots update markers without opening linked media.
* **OSC UDP Listener:** Disabled by default. Binds to `127.0.0.1` unless the user explicitly configures a LAN interface. Caps datagrams at `8 KiB`, validates OSC address syntax, and clamps incoming float values while rejecting `NaN` and `±Inf`.

---

## 4. Platform Hardening

### Linux

* Ship zero SUID/SGID binaries.
* Create runtime IPC sockets under user-owned runtime paths with `0600` permissions.
* Provide minimal Flatpak / AppImage sandbox permissions (`--socket=pipewire`, `--socket=pulseaudio`, `--filesystem=xdg-music:rw`, `--filesystem=xdg-videos:ro` for video-scoring interchange) and an optional AppArmor profile.

### Windows

* Compile release binaries with ASLR, DEP, Control Flow Guard, and CET Shadow Stack (`/DYNAMICBASE /GUARD:CF /NXCOMPAT /CETCOMPAT`).
* Support per-user installation under `%LOCALAPPDATA%\Douri` without requiring administrator elevation or background Windows services.
* Scope named pipes to the interactive user session.

---

## 5. Supply Chain & Licensing Compliance

* **Locked Dependencies:** Commit `Cargo.lock` for reproducible release builds (`cargo build --release --locked`).
* **Automated Audits (`cargo xtask check`):**
* Run `cargo deny check advisories bans licenses sources` and `cargo vet` in CI.
* Ban network access inside `build.rs` scripts (`allow = []` in `deny.toml`).
* Fail CI on unvetted crates or known RustSec advisories.


* **GPL-3.0 License Boundary:** Dōri is licensed under **GPL-3.0**. `deny.toml` permits `GPL-3.0`, `LGPL-2.1`, `LGPL-3.0`, `MIT`, `Apache-2.0`, `BSD-2-Clause`, `BSD-3-Clause`, `MPL-2.0`, `ISC`, and `Zlib`, while explicitly **banning** `GPL-2.0-only` and `AGPL-3.0` crates from linking into Dōri binaries (plugins under those licenses run solely out-of-process via LV2/LADSPA).
* **Local model files:** Stem Splitter does not download ONNX models or verify user-supplied weights against a signed catalog. Only load models from a source you trust.

---

## 6. Cryptography & Project Integrity

* **Project Bundles (`.douri`):** Structured archives containing `project.json`, `media/`, `sampler_instruments/`, `irs/`, `bounces/`, and `plugins.json`.
* **Optional Project Signing:** Support Ed25519 manifest signatures on `project.json` so collaborators can verify project authenticity on load.
* **Optional Export Encryption:** Support passphrase-based `age` encryption when exporting stems or mixes for external sharing.
* **Credentials:** Dōri does not store third-party plugin license keys; external plugins manage their own activation within user-approved storage boundaries.

---

## 7. Privacy

* **Zero Telemetry by Default:** Dōri collects no usage analytics, crash telemetry, or hardware fingerprints without explicit user opt-in.
* **Local processing:** Aria renders sample-based voicebanks locally. Chord analysis and audio-to-MIDI use native DSP. Stem Splitter uses built-in DSP or runs compatible local ONNX models with Tract. These paths do not upload audio, MIDI, or lyrics.
* **Active Capture Indicator:** The transport bar displays an unmistakable `REC` indicator whenever audio input recording is armed or capturing.
* **Offline Audio Engine:** `prowave-engine` makes zero network calls. Sound Library catalog refreshes and release checks occur only when triggered by the user or explicitly enabled in Settings.

---

## 8. Vulnerability Disclosure

Please report security issues privately rather than opening public GitHub issues:

* **GitHub Security Advisory:** Open a private report at `[https://github.com/triadwoozie/douri/security/advisories/new](https://github.com/triadwoozie/douri/security/advisories/new)`

### Disclosure Timeline (90-Day Coordinated Disclosure)

1. **Acknowledge** receipt within **48 hours**.
2. **Patch & Advisory** target within **14 days** for critical/RCE/sandbox-escape bugs, **30 days** for DoS/parser crashes, and **90 days** for low-severity issues.
3. **Credit** the reporter in release notes and `SECURITY.md` (opt-in), requesting a CVE identifier when applicable.

### What to Include in a Report

* Dōri version or commit SHA, OS/kernel/distro (or Windows build), audio backend (PipeWire/JACK/ALSA/WASAPI), and Rust toolchain version.
* Minimal reproduction input (`.wav`, `.caf`, `.mid`, `.douri`, `.otio`, or Rhai script) and step-by-step instructions.
* For plugin-host issues: plugin format (CLAP/VST3/LV2/LADSPA), plugin version, and `<config_dir>/douri/logs/sandbox.log` + `quarantine.json`.

---

## 9. Security Testing Checklist

* [ ] `cargo xtask check` passes (formatting, strict Clippy, workspace tests, and allocation regression tests).
* [ ] `cargo deny check advisories bans licenses sources` and `cargo vet` pass with zero errors.
* [ ] `cargo fuzz run wav_parser -- -max_total_time=300` (corpus: `.wav`, `.aiff`, `.mp3`, `.flac`, `.mka`).
* [ ] `cargo fuzz run caf_apple_loop_parser -- -max_total_time=300` (malformed `uuid`, `basc`, `cate`, and `-1` EOF `data` chunks).
* [ ] `cargo fuzz run midi_parser -- -max_total_time=300` (SysEx floods, truncated tracks, huge variable-length quantities).
* [ ] `cargo fuzz run project_bundle_deser -- -max_total_time=300` (Zip Slip `../../`, symlink entries, oversized manifests).
* [ ] `cargo fuzz run otio_and_sampler_parser -- -max_total_time=300` (deeply nested `.otio` JSON, path traversal in `.sfz`/`.exs`/`.sf2`/Akai/E-Mu patches).
* [ ] Zip Slip regression test: archives containing `../../etc/passwd`, `/etc/passwd`, or `C:\Windows\System32\` are rejected cleanly.
* [ ] Plugin sandbox & crash test: crashing/hanging CLAP, VST3, LV2, and LADSPA test plugins are isolated, restarted/quarantined cleanly, and blocked from unauthorized network/FS access.
* [ ] Rhai & MCP timeout test: infinite loops and oversized allocations in Rhai scripts terminate within `10 ms`.
* [ ] IPC & OSC fuzz/boundary test: oversized (`> 1 MiB`) Alloy socket frames and malformed/`NaN` OSC UDP packets are dropped without affecting audio playback.

---

## 10. Non-Goals & Accepted Risks

* **User-Approved Plugin Folder Access:** Once a user explicitly clicks *Allow* to grant a third-party plugin read access to a sample directory, Dōri cannot prevent that plugin from reading files within that approved folder.
* **Real-Time Thread Priority:** Low-latency audio requires elevated thread scheduling (`SCHED_FIFO` / RealtimeKit on Linux, MMCSS `Pro Audio` on Windows). A runaway DSP loop could starve CPU cores if unguarded; Dōri mitigates this with a watchdog timer that trips and bypasses processing if callbacks exceed `2x` buffer duration for 3 consecutive blocks.
* **Extreme Uncompressed File Sizes:** Users who manually override the `500 MB` audio/IR safety ceiling in Settings to load multi-hour uncompressed recordings accept the corresponding RAM usage.
* **Local IPC and OSC:** Enabling Alloy timeline sync or OSC grants transport or parameter control to clients that can reach the local endpoint. Loopback OSC does not authenticate the sender.
