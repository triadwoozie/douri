# Dōri technical roadmap

**Repository:** `triadwoozie/douri` | **Stack:** Pure Rust + `egui` (`wgpu` Vulkan / `glow`) + `cpal` | **Targets:** Linux, Windows, macOS

> **Dōri** (*道理* — principle, reason, way)

---

## 0. Vision & Goal

Build a lightweight digital audio workstation in Rust with a lock-free audio engine, 64-bit summing, MIDI and audio editing, native plugin hosting, and the GPU-accelerated Obsidian interface.

---

## 1. Core Feature Specification

### 1.1 Transport, Timeline & Project Management
- **Transport & Global Tracks:** Sample-accurate Play, Stop, Record, Cycle/Loop, Count-in, Metronome, Varispeed, Tempo Track, Time Signature Track (including odd/compound meters), Arrangement Track, Marker Track, and Beat Mapping.
- **Smart Tempo & Tuning:** Region tempo detection/alignment, beat-count placement for tagged CAF/AIFF loops, Equal Tempered, Hermode Tuning (HMT), Scala `.tun` user tuning, and variable `A4` pitch (`427–453 Hz`).
- **Project Archive (`.douri`):** Self-contained zip container (`project.json`, `media/`, `irs/`) with `.prowave` backward compatibility, Project Alternatives, Autosave & Crash Recovery, up to 1,024 tracks, 44.1–192 kHz sample rates, and 64-bit summing.

### 1.2 Track Types, Arranging & Audio Editing
- **Tracks:** Audio, Software Instrument, Drummer/Session Player, Pattern, Aux, VCA, Folder/Summing Track Stacks, and External MIDI tracks with Inspector and searchable Sound Library.
- **Editing & Comping:** Non-destructive clip gain, beat-based fades, overlap crossfades, Marquee selection, gap-free snap grid, Option/Alt-drag duplication, Take Folders, and Quick Swipe Comping.
- **Time & Pitch:** Flex/time-stretch modes (`Slicing`, `Rhythmic`, `Monophonic`, `Polyphonic`, `Tempophone`, `Speed`), Groove Track extraction, and Per-Note PSOLA Pitch Editor with audio-to-MIDI conversion.

### 1.3 MIDI, Instruments & DSP Effects
- **MIDI & Notation:** Piano Roll (swing/scale quantize, velocity/CC lanes, flam, humanize), Step Sequencer (1–64 steps, Chance/Repeat/Tie), Event List (with hex SysEx), 8-slot MIDI FX chain (including sandboxed Rhai **Scripter**), and Score Editor with MusicXML export.
- **Instruments:** Transient-Slicing Sampler (`Pads`/`Slices`/`Instrument` with interactive ADSR), Modal Voice, TripleOscillator (`TriOsc`), WaveDraw wavetable synth, 808 Bass, Subtractive Synth, Electric Piano, Tonewheel Organ, velocity-metered Drum Machine, SoundFont (`.sf2`), and `.exs`/`.sfz` players.
- **DSP & Metering:** Multi-model Compressor, Lemon Studio Dynamics (Limiter, Soft Clipper, Fast Distortion, Transient Processor), 8-band Channel EQ, Pult EQ, Convolution Reverb, Bode Frequency Shifter, Auto-Pan, local AI **Stem Splitter**, and **MultiMeter** (ITU-R BS.1770-4 LUFS, 4× True Peak, 45° goniometer, IEC VU/PPM ballistics).

### 1.4 Mixing, Hosting, Bounce & Automation
- **Mixer & Automation:** 64-bit summing channel strips, 15 Audio FX slots, 8 pre/post Sends, VCA/Mix Groups, Track/Region automation (`Read`/`Touch`/`Latch`/`Write`), automatic PDC, and Low Latency Mode.
- **Hosting & Export:** CLAP, VST3, LV2, LADSPA, and AU hosting; offline bounce with TPDF dithering, multi-track stem export, linked AAF, and MusicXML export; built-in MCP server (`127.0.0.1:38420` / `--mcp-stdio`).

---

## 2. Technical Architecture

```text
[ UI Thread: egui (wgpu / glow) ] ──(rtrb SPSC: Command)──> [ Engine Thread: prowave-engine ]
              ▲                                                       │
              └────────(Triple Buffer & rtrb: State/Meters)───────────┘
                                                                      ▼
                                                       [ Audio Thread: no allocations ]
                                                                      │
                                                       cpal (PipeWire/ALSA/WASAPI/CoreAudio)
```

### Real-Time Safety Invariants
- **Zero Audio-Thread Allocation:** The callback uses preallocated buffers. Debug tests run the processing path under `assert_no_alloc`.
- **Lock-Free Parameter Smoothing:** Atomic parameter updates paired with 1-pole smoothers (`ParamSmoother`).
- **Deferred Reclamation:** Old audio graphs, songs, and tempo maps are returned via a bounded credit-based garbage queue to be dropped off the audio thread.
- **Background I/O:** Network packets, MIDI controller I/O, file metadata and PCM reads, and sound-pack installation stay off the audio callback. Control workers exchange bounded messages with the UI.

---

## 3A. Base DAW Roadmap (Workstation Feature Set)

> Core workstation feature set.

### Implemented on main

- [x] **Engine & Audio Safety:** Lock-free `rtrb` + triple-buffer engine, 64-bit summing, automatic PDC, memory-mapped PCM streaming (`1,000+` stereo tracks), loopback latency calibrator, and `cargo xtask rt-check`.
- [x] **Arranging & Editing:** Multi-track arranger, Marquee selection, gap-free snap grid, Option/Alt-drag duplication, clip gain, beat-based fades, overlap crossfades, take folders and swipe comping, autosave/crash recovery, global tracks, and Per-Note Pitch Editor (PSOLA).
- [x] **MIDI & Sequencer:** Piano Roll, Step Sequencer, Score Editor + MusicXML export, Event List (with hex SysEx), MIDI Transform, 8-slot MIDI FX chain (including sandboxed Rhai Scripter), and MIDI Clock / MTC sync.
- [x] **Instruments & DSP:** `.exs`/`.sfz` Multisample Player, Transient-Slicing Sampler with interactive ADSR envelope, `.sf2` SoundFont Player, Subtractive Synth, Electric Piano, Tonewheel Organ, velocity-metered Drum Machine, Convolution Reverb, and MultiMeter (LUFS, True Peak, 45° goniometer, IEC VU/PPM ballistics).
- [x] **Bounce & Interop:** Offline bounce, TPDF dithering, stem and linked AAF export, `.logicx`/`.band` round-trip editing with a Dōri sidecar, MIDI import, CLAP/VST3/LV2/LADSPA/AU hosting, and installers (`.exe`, `.AppImage`, `.rpm`, portable archives).
- [x] **Tagged Loops:** Streaming CAF/AIFF loop metadata, big-endian PCM preview and playback, searchable Browser tags, automatic User Loops entries, and Keep/Adapt/Auto Smart Tempo import.
- [x] **Live Automation:** Read, Touch, Latch, and Write for mixer and effect automation.
- [x] **Surround Monitoring:** 5.1 and 7.1 monitoring use fixed channel buffers, with strip and output X/Y panning, stereo fold-down, and a headphone mode. Inserts and sends run in stereo before placement; the LFE channel is silent.
- [x] **Mixer Workflow:** Eight factory macro assignments for Alchemist, Sculptor, Retro Poly, and Guitar Board; channel strip preset save/load, MIDI Learn, and playable project templates.

### Phase 1: Hardware Audio, Menu Parity & Sandboxing (`v0.1.x`)

- [x] **Interactive Audio Device & Buffer Selector:** Live output/input device switching and buffer size selection in `Project Settings > Audio`.
- [x] **Audio & Pattern Split / Join:** Sample-accurate split, join, and trim tools for audio, Pattern, Drummer, and take-folder regions (matching MIDI region parity).
- [x] **Complete Control Bar & Menu Parity:** Pre-fader metering (`Mix > Pre-Fader Metering`, real post-FX/pre-fader engine peaks) and low-latency mode (`Record > Low Latency Mode`), plus `Enter Full Screen` and `Bring All to Front`.
- [x] **Native Plugin Windows & Sandboxing:** Out-of-process Unix scanning/hosting, X11/XWayland child windows, Windows (`HWND`) native editor windows, persistent `plugin-cache.json` with failed-plugin tracking, and Obsidian A/B + Studio Matte fallback controls shipped; native Wayland-only surfaces and Windows out-of-process sandboxing remain pending.

### Phase 2: Advanced Synthesis, Sampling & Effects (`v0.2.0`)

- [x] **Visual Multisample Zone & Keymap Editor:** Three-tab Transient-Slicing Sampler (`Pads`, `Slices`, `Instrument`) with draggable ADSR breakpoint envelope and automatic transient loop slicing.
- [x] **Built-in Studio Instruments & Sample Packs:** Alchemist with four synthesis modes, X/Y performance, modulation routing, and `.logicx` patch import; Sculptor, analog, FM and wavetable models; vintage and studio instruments with SFZ playback. ZIP imports sort into tagged loops and one-shots, and studio recordings are an optional download.
- [x] **Note expression:** Piano Roll pitch, CC74, and pressure curves persist and play into Alchemist, Sculptor, and compatible CLAP instruments, and `Record > MPE Input` captures member-channel expression into `NoteExpression`. Independent same-pitch releases in Alchemist remain open.
- [x] **Guitar Effects:** Guitar Amp models amps and cabinets. Guitar Board has switchable pedals and editable signal order.
- [x] **Full Channel EQ & Multi-Model Compressor:** 8-band Channel EQ with pre/post FFT overlay and selectable VCA/FET/Opto compressor circuit models with external sidechain.
- [x] **Studio DSP:** K-12/K-14/K-20 scale modes, vintage and passive EQ curves, dynamic bands with a bus sidechain, a four-band compressor mode, and optional diode clipping and tape saturation.
- [x] **Algorithmic reverb and multi-tap delay:** Convolution reverb is available. Hall, room, and plate models and a visual multi-tap delay editor remain in progress.
- [x] **Two-Handle Bezier Automation & Output Strip Lanes:** Two-handle cubic Bezier curve handles on automation segments (`automation_bezier.rs` + `prowave-engine::Handles`) are wired; project persistence for handles and automation lanes for Stereo Out / Master strips remain open.

### Phase 3: Live Performance, Smart Controls & Scoring (`v0.3.0`)

- [x] **Smart Controls, Macro Mapping & Modulation Drawer:** Auto-mapped macro knobs per patch, MIDI Learn, and dockable Modulation Matrix / LFO / Env drawer.
- [x] **Chord Track & Arrangement Sections:** Global Chord Track, Drummer, Bass Player, and Keyboard Player, plus Arrangement Track section reordering.
- [x] **MIDI Controller Profiles:** A built-in eight-strip profile and user JSON/TOML maps with bank shifts, faders, pans, macro and transport controls, and CC/Note feedback.
- [x] **Live Loops Grid:** Saved audio and instrument cells, quantized cell/scene launching, and stop controls.
- [x] **Extended Hardware Surface Protocols:** Dedicated device protocol coverage and scribble-strip displays.
- [x] **Live Performance Recording and Effects:** Capture cell launches into the arranger and add live X/Y effects.
- [x] **Full Score Engraving & Video Track:** Beamed multi-voice notation, tablature, and floating Video Track with SMPTE sync and audio-to-movie export.

### Phase 4: Stem Separation, Mastering & Spatial Audio (`v0.4.0+`)

- [x] **Local Stem Separation (`Mix > Stem Splitter…`):** Built-in STFT, HPSS, and Mid/Side Wiener stem splitter with a settings sheet.
- [x] **Mastering Assistant:** Master-bus spectral and loudness analysis of the mix or cycle range, with optional reference matching and editable processing.
- [x] **Neural stem model distribution:** Bundle or recommend model weights validated against the local ONNX backend.
- [x] **Live MPE recording and MIDI 2.0 property exchange:** `Record > MPE Input` captures member-channel pitch bend, CC74 slide, and pressure into per-note `NoteExpression` curves; MIDI 2.0 property exchange and hardware MCM RPN parsing remain open.

---

## 3B. Dōri Exclusive Additions

> Features unique to Dōri beyond the base workstation.

### Implemented on main

- [x] **Additional Instruments & DSP:** Modal Voice physical modeling, `TriOsc` 3-oscillator synth, `WaveDraw` wavetable synth, vector X/Y morphing, 808 Bass, Pult EQ, Lemon Studio Dynamics, and SoundCraft FX.
- [x] **Cross-Platform & Editorial Interop:** Native Windows ASIO / `IAudioClient3` WASAPI, PipeWire-native JACK discovery, Hydrogen song/kit import, OpenTimelineIO (`.otio`) editorial interchange with the local Alloy bridge (timeline-protocol v1), and Matroska (`.mka`/`.mkv`) preview, import, and streaming.
- [x] **Built-in Automation & Tooling:** Built-in MCP server (`127.0.0.1:38420` / `--mcp-stdio` with opt-in `AudioContent` blocks), `Cmd/Ctrl+K` Command Palette, and Privacy-Redacted Diagnostics (`Diagnostics…` / `douri --report`).

### Phase D: Dōri Exclusive Additions

- [x] **Native PipeWire & JACK Backends:** Direct low-latency PipeWire and JACK detection with live quantum diagnostics.
- [x] **Slipstream monitoring:** Opt-in Core Audio, ALSA, and WASAPI backends read input on the output thread. A selected output uses the standard backend; recording is unchanged.
- [x] **Windows Startup Deadlock Fix (`#5`):** Avoid `InnerSize` + `Maximized` Win32 message-loop deadlock on chooser-to-DAW transition.
- [x] **Lantern MIDI Monitor (`Window > Lantern`):** Lists ports and their track and clock routing, shows the tempo and steadiness of MIDI Clock in both directions, and logs MIDI messages by name. The log can be paused, and outputs support Send Test Note and All Notes Off. Sending arbitrary messages and saving the log are not supported.
- [x] **Playback Redraw Throttling (`perf/redraw-rate`):** Caps active playback and meter repaints to ~30 Hz (~15 Hz on software OpenGL) while keeping pointer and keyboard input immediate.
- [x] **Vector, Modal & Wavetable Synth Engines:** Modal Voice physical modeling, `TriOsc` 3-oscillator synth, `WaveDraw` wavetable synth, and vector X/Y morphing.
- [x] **Philosopher's Stone:** Standalone app and CLAP and VST3 versions of Alchemist, built with `cargo xtask package-philosophers-stone`.
- [x] **Plumbline (`Audio FX > Pitch`):** Live, monophonic pitch correction with a scale keyboard, pitch graph, retune speed, vibrato, formant controls, and output gain. The mixer compensates for its 8 ms of latency. MIDI-track targets and pitch override automation are not yet wired in the app.
- [x] **OSC Control:** Configurable UDP listener and feedback for transport and mixer state. Learn binds OSC floats to track macros and FX parameters for live automation.
- [x] **Command Palette & Privacy-Redacted Diagnostics:** `Cmd/Ctrl+K` Command Palette and `Diagnostics…` / `douri --report` system inspector.
- [x] **Capstone Reference Mastering (`Mix > Capstone…`):** Matches an audio file's loudness, frequency balance, peak level, and stereo width to a reference off the audio thread. Shows the matching EQ and loudness measurements, and exports a WAV that can be added to the project as a new track.
- [x] **Eclipsa Audio (7.1.2 / 7.1.4) Spatial Renderer & 3-Pane Panner UI:** Zero-alloc `eclipsa.rs` 3D Object / Surround Panner DSP + Binaural downmixer, `Eclipsa Audio` Master Renderer + `3D Object Panner` + `Surround Panner` UI (`eclipsa_ui.rs`), Startup Screen Surround Format, `Project Settings > Audio`, and `Mix > Eclipsa Audio…`.
- [x] **Multisample exchange:** Edit imported `.sf2`, E-Mu banks in supported SoundFont layouts, `.akp`, 64-pad `.pgm`, `.xpm`, and PCM `.gig` zones. Bundle save writes waveforms and EXS maps. Embedding requires a compatible map in an existing Sampler slot. Other E-Mu layouts and native playback across more bundle versions remain open.
- [x] **Background audio analysis:** Local ONNX four-stem waveform inference and trimmed-region pitch and drum-transient MIDI conversion. Model compatibility varies by operator support; pitch and transient conversion use native analysis.
- [x] **Aria:** The docked editor edits lyrics, aliases, pitch, vibrato, and expression curves. `Window > Aria` installs voicebanks from folders and ZIP/UAR archives, previews them, and imports `.ust` or single-vocal-track `.ustx` sequences. RAR-based UAR files require the system BSD tar reader (`bsdtar` on Linux). Background jobs align and stitch samples using `oto.ini` timing, with native PSOLA or a locally configured resampler. Full `.ustx` project and phonemizer plugin compatibility are pending.
- [x] **Eclipsa `.iamf` Bitstream Export & Spatial Automation Lanes:** Offline `.iamf` bitstream muxer/export and per-track spatial coordinate automation lanes.
- [x] **Custom PitchNet Build (Dark Menus & Middle-Click Pan):** Build PitchNet from source (`references/PitchNet`, AGPLv3) with dark-themed JUCE `LookAndFeel` popup menus and middle-mouse canvas panning.

---

## 4. Performance Targets & Verification Gates

| Metric | Target | Verification Gate |
| --- | --- | --- |
| Audio-thread heap allocations | `0` per callback | `cargo xtask rt-check` (`assert_no_alloc`) |
| Round-trip latency (`128` samples @ `48 kHz`) | `< 8 ms` Linux/macOS, `< 10 ms` Windows | `cargo run -p prowave-engine --example beep` |
| High-track-count streaming | `1,000` stereo tracks, `0` xruns | `cargo test --release -p prowave-engine --test thousand_tracks` |
| Plug-in Delay Compensation (PDC) | Sample-accurate (`< -90 dB` null residual) | `prowave-engine` PDC null test suite |
| Cold startup & idle footprint | `< 400 ms` startup, `< 150 MB` idle RSS | Release binary RSS & startup benchmark |
| Workspace code quality | Zero lints, formatting diffs, or test regressions | `cargo xtask check` (`fmt`, `clippy -D warnings`, `test`, `rt-check`) |
