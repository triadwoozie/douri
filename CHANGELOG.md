# Changelog

## 0.1.0-alpha.20
*2026-12-31*

- **Acoustic Drums & AVL Drumkits Integration:** Wired `prowave-drumkit` as a zero-allocation native instrument (`prowave:acoustic-drums`, **Acoustic Drum Kit** with Studio/Rock/Jazz/Dry presets and Close/Overhead/Room/Bleed mics); added **Acoustic Drum Kit (Black Pearl 5pc)** and **Acoustic Drum Kit (Red Zeppelin 5pc)** to **Library > Drum Kit**; defaulted **Drum Machine** / template drum tracks and **Session Player > Drummer** to acoustic drums (**Rock** / **Black Pearl 5pc** FLAC SFZ when installed, clean synth fallback); fixed title-cased `DrumStyle::label()` everywhere; and preserved `track.instrument` in `sync_session_track` when a Sampler/Drum Machine is attached.
- **Full-App Dynamic Theming & Custom Theme Editor:** Replaced hardcoded dark-gray UI surfaces across 13+ panels (Inspector, FX UI, Step Editor, Session Player, Widgets, Event List, Hardware, Hornet, Stems, Free Plugins, UI Chrome, DAW Knob, Macro Controls, Liquid Glass, Start Screen) with live `theme::active_tokens().*`; added the **Color Background** toggle and live Custom Theme Editor (`~/.config/douri/themes/*.toml`), plus **Physical Piano** and **Pickup Clav** theme-independent hardware faceplates in `studio_ui.rs`.
- **PR #36 & Multi-Monitor Enhancements (#29):** Merged `roadmap-knockoff` (verified by `kiro-cli` and subagent review): live-wired `template_store` (**Save as Template…** + two-click Delete/Confirm + canonical parent-dir guard), `smpte_clock` (true 29.97 drop-frame math + Bits/Milliseconds subframes + signed SMPTE View Offset), `control_bank` (`< 1-8 >` 8-channel Mixer bank stepper), `algo_reverb` (RT-safe FDN reverb with non-finite input guards), and `hardware_surface` (fixed `F0 00 00 66` SysEx ID, 7-bit ASCII sanitization, and V-Pot boost/cut bit); added **Detach / Dock** multi-monitor Mixer OS viewport and shareable JSON `PluginPreset` format (`plugin_presets.rs`).
- **Async Project Loading & UI Fixes:** Switched project loading to non-blocking `open_async` with progress indicator, vertically centered Library `Search Sounds` text, added smooth `egui::Mesh` horizontal stereo gradient metering inside Transport Master Volume, and synced all new UI keys across all 19 locales.
- **Honest Status Metrics:** Restored accurate `ROADMAP.md`, `README.md`, and `docs/status.svg` counts (menu entries `356/360 = 98.89%`, roadmap items `26/40 = 65.00%`, 8 started).
- **MCP Verification:** Verified `douri_discover`, `douri_exec` (atomic batch up to 1,000 steps), sandboxed Rhai `douri_script`, opt-in `AudioContent` blocks, and `prowavectl` MCP tests (`9/9` + `3/3` passing).

## 0.1.0-alpha.19
*2026-12-27*

- **Console-grade Mixer remake & UI craft pass:** Decoupled fader (`+6..=-50`, matching left gutter + internal ticks + bright `0 dB` line) and meter axes (`0` at top, even `0..-24` spacing, tighter `-24..-60`), 18-step emerald → lime → yellow-green → yellow → amber/orange → red gradient meter, frosted translucent `14×34` fader cap, flat machined Pan knob with open 270° arc and white indicator tick, flush vertical hairline columns, elevated bright `M`/`S` pills, 2-line wrapped colored nameplates, widened strips (`78/92px`), zero overlaps (`Setting` + PDC latency, `Input 1` + mono/stereo rings), and theme-matched active FX / `Stereo Out` outlines.
- **Control Bar & LCD polish:** Centered the combined `(transport buttons + LCD)` cluster, vertically centered `LcdMode::Custom` columns (`BAR/BEAT/DIV/TICK`, `BPM`, `4/4`, `CPU/HD`, `IN/OUT`), added live stereo L/R gradient metering inside the Master Volume slider track, unified metallic slider/fader caps across Transport/Tracks/Mixer, restored lighter region header strips, and dimmed empty-area grid lines below the last track.
- **Automation & MPE:** Ported two-handle cubic Bezier automation curves (`prowave-engine::Handles`, `automation_bezier.rs`) and `Record > MPE Input` capturing member-channel pitch bend, CC74 slide, and channel pressure into `NoteExpression` curves (synced across all 19 locales).
- **Drum DSP & Theme Performance:** Precomputed filter coefficients and delay lengths off the per-sample path in `prowave-drumkit` and `prowave-engine::drum_machine`; added lock-free `AtomicBool` fast path to `theme::active_tokens()`.
- **Menu Parity, Issues & Ports:** Wired `File > Project Management > Rename Project…`, `Mix > Pre-Fader Metering` (real post-FX/pre-fader peaks), `Record > Low Latency Mode`, `Record > New Take`/`Delete Take`, `Mix > Create Mastering Track`, `View > Enter Full Screen`, `Window > Bring All to Front`, audio/pattern/drummer/take-folder region splitting, E-Piano sustain latch, opt-in MCP `AudioContent` blocks, redesigned `Ensemble Synth` UI, 48 track colors + custom picker, and 3 tinted dark theme presets (`Midnight Slate`, `Forest Moss`, `Plum Dusk`).
- **Roadmap & Screenshots:** Split `ROADMAP.md` into `3A` (Base DAW) and `3B` (Dōri Exclusive Additions), updated `docs/status.svg`, and refreshed `README.md` screenshots.

## 0.1.0-alpha.18
*2026-12-21*

- **UI & audio bug-fix pass (`8f05585b`):** Collaborate window overhaul, Step Sequencer audition, Channel EQ scaling, audio region clamping & edge fades, FX menu focus/navigation, header/region truncation, and synced translations across all 19 locales.
- **Sound Library honesty (`sound_library.rs`):** Replaced fake `48.5 MB/s` download progress, spoofed multi-GB pack sizes, and fabricated third-party sample attributions with honest built-in synthesized fallback labeling, real patch generation progress, and real on-disk byte counts while preserving existing pack IDs and SFZ/WAV filenames.
- **Free plug-in installer hardening (`install-free-plugins.sh`):** Converted to strict POSIX `/bin/sh`, removed blind `yes | hdiutil attach` (interactive TTY confirmation required), added mandatory `shasum -a 256` verification (with explicit `--allow-unverified` opt-in), restricted URLs to `https://` only, and added clear warnings before `sudo`, quarantine removal, and ad-hoc signing.
- **Dependencies:** Updated `tract-onnx` to `0.22` (`tract-nnef 0.22.7`), `serde_json` to `1.0.157`, `ab_glyph` to `0.2.33` (fixing `owned_ttf_parser 0.25.3` incompatibility), and redirected `clap-sys` to crates.io `0.5.0` via root `[patch]`.
- **Automated attested release CI:** Reworked `.github/workflows/release.yml` with `detect-version`, `Swatinem/rust-cache@v2`, native Windows resource-enforcing builds (`build.rs`), separate standard/portable AppDir builds verified via `--appimage-extract`, `Dori-Setup-*-x86_64.AppImage` and `Dori-Setup-*-x86_64.exe`, strictly ASCII `Dori-*` filenames, fresh `SHA256SUMS.txt` verification, and `actions/attest-build-provenance@v4` attestations across all release assets.

## Unreleased
- **NAM A2 Capture Playback (`Amp Designer`):** added pure-Rust **A2-Lite (3ch)** and **A2-Full (8ch)** `.nam` / `.namb` capture playback inside the Amp Head (**Modeled | Capture** toggle, off-thread loading/prewarming, lock-free swap with off-thread retirement, sibling folder stepping, **Input** / **Level** controls, `.douri` path persistence, and amber fallback to **Modeled** on missing/unsupported captures), following `tone-3000/nam-a2-engine` and `tone-3000/nam-binary-loader` (`MIT`).
- **Original Guitar Board DSP:** added sample-rate-normalized **Slew Distortion** and deterministic zero-crossing **Half-Cycle Glitch** pedals at the end of **Guitar Board** (preserving all existing saved pedal parameter indices), written from first-principles math with zero audio-thread allocation.
- **Amp Designer Cabinet Stack & `.wav` IR Loader:** stacked the **Amp Head** directly over a unified **Cabinet** unit supporting both **Modeled** (with the Mic XY Pad and live readouts) and **Custom IR** (off-thread `.wav` decoding, resampling, prev/next folder browsing, vector frequency-response curve, Level/Low Cut/High Cut, and safe fallback to **Modeled** if missing/unreadable) using the existing partitioned FFT convolution engine.
- **SoundCraft catch-up hardening:** added lock-free audio-callback health telemetry (`AudioHealth` with callbacks, late callbacks, worst load and xruns, readable or taken/reset) and a stopped-device meter watchdog that clears live meter readings when the audio device stops calling back for 0.5 s, plus a 1000-operation cap on `douri_exec` batches that rejects oversized transactions before any step runs (adapted from `storytold/soundcraft`, MIT OR Apache-2.0).
- **Credits & attributions:** updated the README and About dialog to state the MIT OR Apache-2.0 license of `storytold/soundcraft` contributions.
- **Physical Piano instrument:** added **Physical Piano** (adapted from `mgth/unsampled-piano`, GPL-3.0-or-later), a zero-dependency physical-modeling piano with **Studio Grand**, **Concert Grand**, **Vintage Upright**, and **Studio Grand Mono** instrument presets, **Light**, **Balanced**, and **Full** quality modes, a vector grand/upright view with live lid and **Soft**/**Sost.**/**Sustain** pedal indicators, a three-microphone mixer (**Stereo Mic A**, **Stereo Mic B**, **Mono Mic**) with **Main Volume**, **Pedal Noise**, **Key Noise**, **Damper Release**, and **Sympathetic Resonance** dials, and a **Details** drawer for **Felt / Hammer**, **Strike Point**, **Inharmonicity**, **Una Corda Shift**, **Half Blow**, **Repetition Time**, **Soundboard**/**Frame**/**Rim** switches, **Lid** and **Room** presets, and a six-band output EQ. CC64 sustain (with half-pedal), CC66 sostenuto, and CC67 una corda are supported; structural changes rebuild the engine off-thread and swap it in without cutting active notes.
- **Credits & attributions:** updated the README, NOTICE, ATTRIBUTION.md, THIRD_PARTY_LICENSES.md, About dialog and module headers to credit `mgth/unsampled-piano` (Physical Piano engine).
- **Amp Designer tonestacks:** expanded the passive **Tonestack** selector from four approximations to nineteen generic voicings (including **Clean American**, **Tweed**, **British Crunch**, **British Stack**, **Class-A Chime**, **Modern Rectifier**, **High-Gain Lead**, **Boutique Lead** and **Solid-State Clean**), each derived from its own passive RC network and bilinear transform with smoothed coefficient updates and stability guards.
- **Electric Piano:** added a **Mechanics** dial for independent key/action and damper noise, deterministic per-key tuning, brightness and level spread, and low-note velocity pitch excursion; old projects load with backwards-compatible defaults.
- **Credits & attributions:** updated the README, NOTICE, ATTRIBUTION.md, THIRD_PARTY_LICENSES.md, About dialog and module headers to credit Echoes Pro Studio (Musical Typing pads, Stomp Board pedals, amp voicings, studio instrument controls) and OpenWurli (Electric Piano). The 19 passive RC tonestack component values and bilinear-transform equations are original Dōri work.

- **`.wt` wavetable import:** corrected the `vawt` parser to follow the format specification (2–4096-sample power-of-two frames, 1–512 frames, 15-bit default versus full 16-bit integer scaling, optional metadata, strict truncation/oversize rejection) and wired imported frames into Alchemist's looped Sampler wavetable oscillator and WaveDraw's lock-free table, with `.douri` persistence.

- **Musical Typing Pads Mode:** the Musical Typing window now switches between **Keys** and **Pads** with a four-by-four vector pad grid, Echoes Pro Studio's bottom-left-first pad keys (`Z X C V`, `A S D F`, `Q W E R`, `1 2 3 4`), sixteen-note banks from C1 (`,` and `.`), velocity (`-` and `=`), sustain recording, drum/sampler-track names and context, and held-pad release on focus loss or key-repeat suppression.

What changed in each Dōri release.

## [0.1.0-alpha.17] - 2026-12-15

**Alpha release:** Expect bugs and back up your projects before opening them in this version. Aria's vocal editing and synthesis are still experimental.

- **Electric Piano, ported from OpenWurli:** the reed voice is now the GPL-3.0 OpenWurli 200A model, rewritten for the allocation-free engine with attribution. Each reed has seven cantilever modes with tip-mass eigenvalues, hammer dwell filtering and a raised-cosine onset; progressive dampers fall faster on the upper modes and leave the top octave undamped. The electrostatic pickup follows field-solved capacitance laws for four keyboard sections through a trapezoidal plate node, and the speaker has its own cabinet, tremolo-driven preamp and thermal compression. New **Hammer** (felt hardness), **Mic** and **Mic Distance** dials join Tremolo, Tremolo Rate, Bark, Tone, Decay and Level, all saved with the project.
- **Amp Designer virtual microphone & passive tonestacks:** the amp editor now shows an XY pad for the speaker cone (driving **Mic** and **Mic Distance** without audio-thread allocations) and adds selectable 3-band passive **Tonestack** voicings (**Clean American**, **British Crunch**, **Modern Rectifier**, **High-Gain Lead**).
- **Clavinet physical model & `.wt` wavetable import:** added an allocation-free struck-string waveguide **Clavinet** with tangent key-release damping, adjustable mute bar, and classic EQ/pickup rocker switches, plus a bounds-checked `vawt` `.wt` wavetable loader for **WaveDraw** and **Alchemist** with project persistence.
- **Themes & packaging:** added the **Warm Analog** studio preset, custom `~/.config/douri/themes/*.toml` theme loading with **Reload Themes** and **Open Themes Folder** in **Settings > Appearance**, and dual Linux standalone AppImage artifacts (Standard + Portable).
- **DAWproject interchange:** **File > Export > Project as DAWproject…** writes a ZIP with `project.xml` for tracks, MIDI clips and notes, audio clip references, volume/pan automation, tempo, time signature and mixer levels; **File > Import > DAWproject…** reads it into a new project.
- **Project notes & notation exports:** the Note Pad gains a Markdown **Preview** that draws `[Chord]` tokens as chips, plus **Export ODT…** and **Import ODT…** for OpenDocument text. **File > Export > Score as LilyPond…** writes a `.ly` score with a MIDI block, and **Guitar Tab (ASCII)…** writes standard-tuning tab as plain text.

## [0.1.0-alpha.16] - 2026-12-12

**Alpha release:** Expect bugs and back up your projects before opening them in this version. Aria's vocal editing and synthesis are still experimental.

- **Editorial interchange:** OpenTimelineIO import and export preserves cuts as arrangement markers with names, timecodes, and colors. The Alloy bridge adds timeline-protocol v1 snapshots and incremental marker deltas alongside its legacy transport.
- **Matroska and surround:** `.mka` audio and audio tracks in `.mkv` containers preview, import, and stream. 5.1 and 7.1 monitoring with strip and output X/Y panning, stereo fold-down, and a headphone mode.
- **Multisample exchange:** Import `.sf2`, E-Mu banks in supported SoundFont layouts, `.akp`, `.pgm`, `.xpm`, and PCM `.gig` zones into the Sampler, with loop and key/velocity split round-trips on bundle save.
- **Expression:** Per-note pitch glide and slide curves in the Piano Roll, routed to Alchemist, Sculptor, and hosted CLAP plugins. MPE-style expression applies to Piano Roll editing and playback.
- **Studio DSP:** K-12/K-14/K-20 metering scale modes, vintage and passive EQ curves, dynamic EQ bands with a bus sidechain, a four-band compressor mode, and optional diode clipping and tape saturation.
- **Background analysis:** Local ONNX four-stem waveform separation on background workers, plus trimmed-region pitch and drum-transient MIDI conversion using native analysis.
- **Philosopher's Stone:** Standalone app and CLAP and VST3 versions of Alchemist, packaged with `cargo xtask package-philosophers-stone`.
- **Workflow:** Audio take comping, native bundle save, chord track with session players, studio synths with optional sound packs, Apple Loop import with beat-aware placement, OSC Learn, and external controller support.
- **Floating editors:** Synth and FX windows open sized to their content with no scrolling on standard desktop viewports, while staying clamped on small windows. Musical Typing keeps keyboard focus across window switches.
- **Manual:** Redesigned two-pane User Manual with an offline viewer.

## [0.1.0-alpha.15] - 2026-12-09

**Alpha release:** Expect bugs and back up your projects before opening them in this version. Aria's vocal editing and synthesis are still experimental.

- **File Browser:** The Project view shows referenced assets, missing files, and usage counts. Removing unused entries leaves the files on disk. All Files adds navigation history, bookmarks, sortable list and column views, and background search with all/any conditions.
- **Media:** Drag audio, MIDI, and SFZ files into the arrangement. Preview audio with a scrubbable waveform, even while the project is playing.
- **Timeline:** Grid lines and ruler labels spread out at wide zoom in the arrangement, Piano Roll, and Aria without changing snapping. The playhead no longer stays in drag mode when the pointer is released outside its drag target.

## [0.1.0-alpha.14] - 2026-12-06

**Alpha release:** Expect bugs and back up your projects before opening them in this version. **Aria** (vocal editor & sample and neural voicebank integration) is very early in development right now and is not yet fully functional.

- **Aria Docked Editor Overhaul:** Full-width Piano Roll & Note-Property strip (`Start`, `End`, `Length`, `Pitch`, `Velocity`, `Lyric`, `Phoneme`, `Pre`, `Ovl`), collapsible floating Obsidian Voice Inspector card with all 4 Studio Matte knobs (`EXP`, `AIR`, `CHA`, `ATK`) in a single unclipped row, beat subdivisions in the ruler, focused-pitch piano key highlight, aligned Expression Lane parameter selector & onset stems, and bottom-right H/V zoom controls.
- **Timeline Navigation:** Added `Ctrl+scroll` (and pinch `zoom_delta()`) cursor-anchored horizontal zoom and `Alt` / `Ctrl+Shift+scroll` vertical zoom across Aria, `TimelineViewport`, and Score views, plus middle-mouse drag-to-scroll in Score and Aria.
- **Alloy Sync Menu & Bridge:** Moved Alloy Sync into the `Dōri` application menu (`Alloy Sync` with live `Disconnected` / `Listening` / `Synced` status and `Resync with Alloy`) and verified `bpp-bridge` wire protocol parity.

## [0.1.0-alpha.13] - 2026-12-01

**Alpha release:** Expect bugs and back up your projects before opening them in this version. **Aria** (vocal editor & sample and neural voicebank integration) is very early in development right now and is not yet fully functional.

- **Audio:** Added Slipstream ALSA and WASAPI backends. Channel EQ response nodes are easier to grab and drag.
- **Plumbline:** Pitch correction uses Obsidian styling and Studio Matte controls, with a live pitch graph and clickable scale keys.
- **Drum Machine:** Load a kit from a folder without leaving the existing pad view.
- **Aria Vocal Editor & Opensample voicebank Parity:** Docked Aria vocal editor (`aria_editor.rs`), persistent sample-based voicebank & `.ust`/`.ustx` manager (`aria_manager.rs`, `aria_library.rs`, `aria_voice.rs`), dual-path background synthesis (external sample voicebank resampler CLI + zero-alloc Rust PSOLA), interactive `Pre`/`Ovl` timing handles, single-note audition, phrase-level render caching (`PHRASE_CACHE`), `.ust`/`.ustx` export, and DiffSinger (`dsconfig.yaml`) detection.
- **Native VST3 & CLAP Plugin Hosting (`prowave-plugin-host`):** Native Linux X11 & Windows `HWND` plugin editor hosting, persistent `plugin-cache.json` with `Failed Plug-ins` tracking, Obsidian A/B comparison toggle, and Studio Matte fallback parameter grids.
- **Deepwater, Ripplegrid, Lookout & Inkwave:** Integrated upstream DSP/UI updates with Obsidian theming, 20-locale parity, and ~30 FPS playback/meter redraw throttling (`redraw::next_frame`).
- **MCP Server Upgrade (`mcp_server.rs`):** Upgraded to 3 compact progressive-disclosure tools (`douri_discover`, `douri_exec`, sandboxed `rhai` `douri_script`) plus 5 live `douri://*` resources.
- **Docs & Screenshots:** Refreshed `README.md`, `ROADMAP.md`, `docs/status.svg`, and `docs/screenshots/*.webp`.

## [0.1.0-alpha.12] - 2026-11-29

- **Vortex Pulse & Hornet Compressor**: Ported Vortex Pulse compression sustainer DSP and faceplate (`vortex_pulse.rs`, `vortex_ui.rs`) and Hornet Compressor FET-style peak compressor with faceplate (`hornet_ui.rs`).
- **Tideway Vocoder & Keep Formants**: Wired Tideway phase-locked vocoder (`prowave-stretch`) to Flex Polyphonic and Pitch Editing with a `Keep Formants` switch.
- **Adaptive Ruler**: Ruler dynamically numbers bars, beats, divisions, and 16ths as you zoom (`ruler_marks.rs`).
- **Windows Packaging & Startup Hardening**: Embedded full `VERSIONINFO`, `asInvoker` manifest, Windows 10/11 support, per-monitor DPI awareness, and icon in both `douri.exe` and `Dori-Setup.exe`; static CRT + x86-64 baseline; `AttachConsole` for CLI flags; off-screen/-32000 window position clamping (`window_place.rs`); updated `Settings > Apps` metadata and `docs/WINDOWS_SIGNING_AND_TESTING.md`.
- **UI & Docs**: Restored dark widget `bg_fill` in `theme.rs` so checkboxes and radio buttons stay clearly visible (including in the Project Chooser); added `.github/copilot-instructions.md`.

## [0.1.0-alpha.11] - 2026-11-28

- **Eclipsa Audio Spatial Engine & 3-Pane Panner**: Zero-allocation `eclipsa.rs` 7.1.2 / 7.1.4 spatial renderer and binaural downmixer, `Eclipsa Audio` Master Renderer, `3D Object Panner`, `Surround Panner` UI, Startup Screen surround format, and MCP spatial tools.
- **Session Player Engine & Step Sequencer**: Added a five-tab Session Player editor for Keyboard, Bass, and Drummer, alongside Chord ID, revised Step Sequencer controls, and New Track integration.
- **Marbble DSP, Synths & Sampler**: Ported Marbble PDC and 17 built-in effects (`marbble-dsp`), 6 synthesizers (`Tre`, `Sei`, `Cinque`, `Uno`, `Sedici`, `Onda`), multisample Sampler with auto-mapping, crossfade loops, and SFZ support, per-strip PDC latency readouts in Mixer, and WebKit2 WebView instrument panels.
- **prowave-dsp-kit & Effect Suite**: Ported `prowave-dsp-kit` (`matrix4`, `matrix4_mb`, `Mosaic Decimator`, `Dustbowl Lo-Fi`, `Kestrel EQ`) and upstream `fabox-os` plugin-host / capture / meter readability fixes.
- **Audio Track Editor, PitchNet & Audacity/aubio Cleanup**: Replaced Pitch Editing with a themed Audio Track Editor (`#141518` canvas, deterministic top-edge resize, Audacity DC Offset / De-Click / Denoise tools, aubio onset/YIN analysis), external PitchNet launcher with DAW auto-pause, single-instance guard, and language sync.
- **LV2 Hosting & Format Support**: Added Linux LV2 plugin hosting and native LV2 UI support (optional `lv2` feature), unified case-insensitive WAV/FLAC/OGG/AIFF/MP3/OPUS import and browser drag-and-drop, and smooth reverse disk streaming (`65_536`-frame cache + overshoot seek recovery).
- **UI, Config & Localization**: Implemented .logicx auto-unlatching Catch Playhead across editors, separated `~/.config/douri` from `prowave` with a one-time migration prompt, white unfilled slider rails/handles, compact empty Session Player bar, and full **Bahasa Melayu (`ms`)** translation.

## [0.1.0-alpha.10] - 2026-11-27

- **Stem Splitter and Windows startup**: Added local stem separation with settings in the Stem Splitter sheet and fixed a Windows startup deadlock (`#5`).
- **Audio-UI & Metering Upgrades**: Ported IEC VU/PPM meter ballistics, 45° Mid/Side stereo goniometer, interactive ADSR breakpoint envelope (Sampler Instrument tab), and velocity-metered drum pads from `ouestlabs/audio-ui`.
- **Modulation Matrix & Control Bar Cleanup**: Relocated `A/B Diff` into the Collaborate window and `Modulation` into Smart Controls, and fixed bottom Modulation Drawer panel layout.
- **Command Palette & Diagnostics**: Added Command Palette and privacy-redacted Diagnostics window.
- **Credits**: Added `ouestlabs/audio-ui` attribution to `README.md`, `THIRD_PARTY_LICENSES.md`, and About Dōri.

## [0.1.0-alpha.9] - 2026-11-25

- **Drag to a track header**: Added the `Create New Track using:` dialog with original and optimized sample playback, a collapsible drum kit stack with groove MIDI, and a sampler zone per note. `Add Region to Loops Library` saves tagged loops.
- **Modern Vector DAW Controls & Hardware Widgets**: Replaced legacy knobs with `daw_knob` flat-bevel vector knobs, switched Macro Controls `Drive` to continuous scaling, and wired `daw_rocker_switch`, `daw_led_button`, `daw_backlit_plate`, `daw_radial_selector`, `daw_xyz_sliders`, and `daw_phosphor_scope` across `fx_ui.rs` and `prowave-plug`.
- **Opaque Panels & Window Control Glow**: Restored opaque `#1c1c1e` panel/window fills across workspace drawers and added Yellow/Green/Red translucent inner-glow hover states to title-bar window controls.
- **Cycle Repeat Transport Fix**: Pressing `Space` with Cycle Repeat enabled starts playback from the selected range start (`#4`).
- **Docs**: Updated `AGENTS.md` and `README.md` attributions.

## Unreleased (Transit & LMMS Integration)

### Audio Engine & Platform Backends
- **Native SDK-Free Windows ASIO Backend**: Protocol-level COM implementation for ASIO driver enumeration and streaming without proprietary Steinberg ASIO SDK headers (`windows_audio.rs`).
- **Low-Latency WASAPI Backend**: Native WASAPI shared and exclusive low-latency period selection via `IAudioClient3`.
- **Linux PipeWire-Native JACK Detection**: Direct probing of PipeWire's own `libjack.so.0` library, eliminating the need to wrap Dōri with `pw-jack` on modern Linux systems.
- **PipeWire Quantum Diagnostics**: Live display of PipeWire quantum, period, and sample rate in Project Settings > Audio.
- **Loopback Round-Trip Latency Calibrator**: Band-limited Hann click pulse generator and normalized cross-correlation peak finding with median and spread calculation, accessible via the interactive **Measure Round-Trip Latency** tool in Settings > Audio.
- **Privacy-Scrubbed Diagnostics (`douri --report`)**: CLI diagnostics flag that generates a technical machine report (OS, kernel, CPU, cores, audio stack, and device IDs) with automatic case-insensitive redaction of `$HOME` and user names.

### Built-in Instruments & Synths
- **Transient-Slicing Sampler**: Three-tab interface with `Pads` (4×4 drum pad grid triggering MIDI notes 36–51), `Slices` (energy-flux transient detection and loop slicing), and `Instrument` (pitched multi-zone chromatic sampler) backed by `#![forbid(alloc)]` lock-free voice structures.
- **Modal Voice Synthesizer**: Physical-modeling instrument adapted from Transit featuring impulse/mallet/noise exciters feeding up to 16 resonant bandpass modes with stiffness, geometry, damping, and brightness controls.
- **TripleOscillator (`TriOsc`)**: Subtractive synthesizer adapted from LMMS with three oscillators (Sine, Triangle, Saw, Square, Moog Saw, Exponential, White Noise), per-oscillator coarse/fine detune, stereo phase offsets, and Mix, AM, PM, Sync, and FM inter-oscillator modulation modes.
- **WaveDraw Synthesizer**: BitInvader-inspired customizable single-cycle wavetable synth with a 256-sample lookup table swapped lock-free between UI and audio threads.
- **Dōri Essential Factory Kit**: Bundled and cataloged CC-0 single-cycle geometric waveforms (`shapes/`) and electronic percussion one-shots indexed in the Dōri Sound Library.

### Built-in Dynamics & Modulators
- **Native Dynamics Compressor**: Logarithmic gain reduction soft-knee compressor with stereo-linked peak detection, ballistic attack/release smoothing, makeup gain, and parallel dry/wet mixing.
- **Peak Follower**: Real-time audio envelope follower for sidechain ducking and parameter modulation.
- **LFO Controller**: Multi-waveform low-frequency oscillator (Sine, Triangle, Saw, Square, Sample & Hold) for rhythmic parameter sweeps.

## 0.1.0-alpha.8

### Built-in Instruments, Effects & Standalone Plug-in Target
- **Expanded Native Instruments & Effects (`chip-dsp`, `circuit-dsp`, `mi-dsp`, `mi-plaits-dsp`)**: Added `FM6` with `.syx` bank support, `Digital Oscillator`, `Macro Oscillator`, `Resonator` / `Resonator FX`, `Spectral`, `Texture`, `Circuit Overdrive`, five chip instruments (`OPL`, `OPLL`, `OPN`, `PSG`, `SID`), `Drum Synth`, `Monstro`, `Engine`, `Kick`, `Bass Line`, `Triple Oscillator`, `Pluck`, and `Wave Draw` with `#![forbid(alloc)]` real-time guarantees and `Tune` MIDI input support.
- **Standalone Plug-in Target (`crates/prowave-plug`)**: Added standalone VST3, CLAP, and AU plug-in builds for built-in instruments and effects with factory presets, `FM6` `.syx` banks, and `clap-validator` fixes under Dōri branding.
- **Free Plug-in Installer (`Window > Get Free Plug-ins`)**: Added a 273-item catalog installer in Dōri dark chrome with live external link lookups disabled by default.

### Inspector, Macro Controls & UI Polish
- **Macro Controls `EQ` Tab & Centered Toolbar**: Shared the 8-band `Channel EQ` widget inside the Macro Controls `EQ` tab and true-centered the `Controls | EQ` segmented toggle.
- **Inspector & Borderless Channel Strips**: Eliminated the collapsed accordion gap, added `General`/`Quantize`/`Details`/`More` disclosures, interactive `Color` pills, `Delay (tk)`, `Pitch Source`, `Default Region Type`, `Internal MIDI In`, and `Freeze Mode`, plus borderless Channel Strips with metallic Pan knobs and clean numeric dB scales.
- **Menu & Sort Selector Spacing**: Tightened top menu bar horizontal spacing, increased dropdown pill breathing room, and widened the Library sort selector so `"Relevance"` displays without truncation.

## 0.1.0-alpha.7

### 8-Band Channel EQ
- **Authentic 8-Band Parametric EQ DSP**: Added full 8-band parametric EQ processing supporting High-Pass (6–48 dB/oct), Low Shelf, four Peak/Bell bands, High Shelf, and Low-Pass (6–48 dB/oct) with real-time stereo, left-only, right-only, mid-only, and side-only processing without heap allocation on the audio thread.
- **Interactive EQ Graph & Control Matrix**: Interactive log frequency response plot (20 Hz–20 kHz, ±24 dB) with direct node dragging, Q-bandwidth highlights, scroll-wheel Q adjustment, live analyzer spectrum, master output gain fader, and bottom 8-column vertical parameter scrubber matrix.

### Inspector & Channel Strips Redesign
- **.logicx Inspector Layout**: Redesigned Region and Track Inspector with borderless left-aligned parameter rows, vertical scrub cursor and hover highlights on all numeric controls, authentic pill toggles, and collapsible General and More accordions.
- **De-boxified Dual Channel Strips**: Borderless channel strip styling with inline mini rotary Send level knobs, compact Pan arc, single centered dB scale between fader and meter, and unclipped Mute, Solo, and Bounce buttons.

### Sound Library Window
- **Native OS Viewport Window**: Spawns Dōri Sound Library as a dedicated native OS window with client-side header dragging, 6px perimeter resize handles, interactive pack filter dropdown, clean 3-pane clipping, and integrated audition deck.

## 0.1.0-alpha.6

### Hydrogen Drum Kit Support
- **Downloaded `.h2drumkit` Archive Picker**: **Choose Hydrogen Drum Kit…** now accepts direct `.h2drumkit` tar/gzip archives in addition to unpacked `drumkit.xml` files. Dōri unpacks the chosen archive into the user drumkits directory with path-traversal protection and file size limits, loading the kit immediately.

### Audio Recording
- **Excessive Input Delay Guard**: Audio recording handles hardware devices reporting absurd or erratic input latency, ensuring valid take bounds and preventing recorded audio from being truncated or swallowed.

### Localization
- **Italian Translation**: Added complete Italian localization (`it.txt`) with custom Dōri branding throughout the UI, menus, dialogs, and error messages.

## 0.1.0-alpha.5

### Arranger & Editing Tools
- **Pencil Tool MIDI Region Drawing**: Enabled the Pencil tool in the Tracks area left-click tool menu. Click on empty space in a MIDI/Instrument track to draw a 1-bar empty MIDI region, or drag to set its length, snapped to the active timeline grid.
- **Audio Region Reverse Engine Rebuild**: Toggling Reverse on an audio region now marks the project song revision dirty, ensuring the engine immediately rebuilds and plays back the reversed clip.

### Plug-in Hosting & Discovery
- **Scrollable Plug-in Picker Viewports**: Long manufacturer and category menus now scroll within a clean, bounded viewport (up to 360 px), preventing off-screen menu overflow when opening massive third-party plug-in bundles.
- **Persistent Plug-in Search Field**: Clicking into the Audio FX search input keeps the popup menu open until an effect is selected or the user clicks outside.
- **VST3 Bundle Architecture Discovery**: Added fallback detection for `.vst3` bundles where the binary name differs from the folder stem (e.g. `Dragonfly.vst3` containing `libdragonfly.so`).

### Upstream Sync & Core Maintenance
- **Dependency Advisory Updates**: Updated `url` (2.5.9), `async-executor` (1.14.1), and `clipboard-win` (5.4.3).
- **Safe Struct Initialization**: Synchronized `Region.missing` audio file recovery field across all dynamic MIDI region construction paths.

## 0.1.0-alpha.4

### Playback & DSP Polyphony
- **Smooth 128-Voice Polyphony & Smart Voice Stealing**: Upgraded the engine's voice pool from 48 to 128 voices and implemented an intelligent quietest-envelope releasing allocator, eliminating playback choppiness, note truncation, and clicks during dense multi-track playback.
- **Fast Voice Release Threshold**: Inaudible released voices below -66 dB (`v.env <= 0.0005`) are returned immediately to the free pool so long decay tails never choke subsequent chords or drum hits.

### Soundcraft DSP Integration & Active Library Presets
- **Active Built-In Synthesizer Presets**: Wired distinct, fully functioning DSP synthesis models across every single Library category (Pianos, Keyboards, Mallets, Bass, Strings, Brass, Drum Kits, Synths, Organ, Clav, Mellotron, World, Arpeggiator, Cinematic, Legacy).
- **Soundcraft Drum DSP & GM Layout**: Implemented General MIDI drum mapping with authentic synthesized voices (Kick, Snare, Clap/Rimshot, Closed/Open Hats, Toms, Crash, Ride) adapted from Soundcraft with zero audio-thread allocations.
- **Library Patch Loading & Overrides**: Loading any library patch clears stale or empty sample engines so the patch sounds immediately upon MIDI note-on, while saving full instrument and sampler state for accurate Revert.
- **Auto-Audition & Audition Previews**: Clicking library patches or toggling audition automatically triggers immediate note preview playback on the active track.
- **Interactive Key & Scale LCD Selector**: Top control bar LCD key signature readout opens a compact, bounded (~280×300 px) dual-column popup allowing instant switching of root notes and scales/modes with undo/redo and project synchronization.
- **High-Resolution Linux Icon**: Embedded 1024×1024 icon for Linux window managers, docks, and taskbars for crisp HiDPI rendering.
- **Recaptured Workspace Visuals**: Updated official documentation screenshots showing the full multi-pane workspace layout (Library, Arranger, Piano Roll with velocity lane, and Event List).

## 0.3.0 (Milestone 4)

### Vulkan (`wgpu`) Graphics Backend & Liquid Glass UI
- **Native Vulkan Rendering**: `eframe` now defaults to `Renderer::Wgpu` on Vulkan (Linux & Windows), delivering hardware acceleration and low-latency frame rates with automatic headless/CI fallback to Glow.
- **Liquid Glass Capsules & Overlays**: WGSL glass refraction and chromatic dispersion shader pipeline (`liquid_glass.rs`) wrapping floating utility capsules, panels, and floating windows.
- **Deep Obsidian Theme**: System-wide dark obsidian palette (`#0D0F14` canvas, `#13161E` panels, `#1A1E29` cards/capsules, `#252A37` borders, and `#00E5FF` electric cyan accents).
- **Appearance Settings Tab**: Settings panel allowing toggling of glass blur/refraction shaders, UI scale adjustments, and rendering statistics.

### Floating Capsules, Redesigned Panels & Professional Mixer
- **Capsule Top Bar**: Grouped into floating capsule pills: Left Project Info & Views, Center Transport Pill with recessed LCD readout, and Right Master Volume + Panels cluster with live MCP status indicator dot.
- **Library Browser Evolution**: Vertical collapsible icon rail (`Sound Library`, `Loops`, `Project Files`), rounded search pill with color-coded filter chips (`Synth`, `Bass`, `Drums`, etc.), and bottom audition preview bar.
- **Obsidian Track Headers**: Tactile `#1A1E29` cards with 28×28px instrument badges, pill M/S/R/I buttons, segmented green-amber-red LED level meters, and radial-arc pan dials.
- **Professional Channel Strips**: Mixer strips featuring radial-arc pan dials, tabular dB readouts in recessed cavities, segmented LED peak meters with dark segment gaps, tactile white fader caps with center grooves, and full-width track color nameplates.

### Built-in Model Context Protocol (MCP) Server
- **Dual Transport MCP Architecture**: Embedded MCP server supporting both TCP listener on `127.0.0.1:38420` (enabled via Settings) and headless `--mcp-stdio` CLI flag.
- **Zero Audio-Thread Lock Overhead**: Asynchronous non-blocking message passing bridge maintaining `cargo xtask rt-check` zero-allocation guarantees on the audio thread.
- **Full DAW Tool & Resource Parity**:
  - **4 Live Resources**: `douri://project/state`, `douri://mixer/meters`, `douri://plugins/catalog`, `douri://library/index`.
  - **19 Control & Automation Tools**: Spanning transport control, track creation, MIDI clip creation, mixer levels and pans, 808 bass synth parameters, Pitch Editing per-note edits, Lemon Studio FX configurations, third-party CLAP/VST3 instrument hosting, plugin editor window toggling, marquee edits, and offline bounce.

## 0.2.0 (Milestone 3)

### Third-Party CLAP & VST3 Instrument Hosting
- **Instrument plug-in hosting**: Added CLAP and VST3 instruments on software instrument tracks alongside the native samplers and synths.
- **Categorized Pickers**: Automatically categorizes scanned plugins into **Instruments** vs. **Audio FX** so instruments appear in the Track Instrument selector and effects in Audio FX insert slots.
- **Lock-Free Audio-Thread MIDI**: Real-time MIDI event forwarding (Note On/Off, Pitch Bend, Mod Wheel/CC, Sustain, Aftertouch) into hosted CLAP and VST3 buffers with zero heap allocations on the audio thread (`assert_no_alloc`).
- **State Persistence & Automation**: Full state save and restore (`get_state` / `set_state`) within `.prowave` project files and parameter automation support for hosted instruments.

### Native Linux Plugin GUIs (X11 / XWayland & Wayland)
- **Native Plugin Window Embedding**: Implemented Linux X11/XWayland child window embedding using `libloading` for dynamic `libX11.so.6` symbol loading, avoiding compile-time linker dependencies.
- **Container Window Management**: Robust X11 container window lifecycle, event loop dispatching, `WM_DELETE_WINDOW` handling, and resize synchronization.
- **Double-Click Access**: Double-clicking instrument or insert slots in the channel strip or track inspector opens the native plugin editor (with graceful fallback to parameter sliders).
- **Windows Cross-Platform Stubs**: Win32 container stubs maintaining seamless Windows cross-compilation.

### Plug-In Manager UI & Custom Scan Paths
- **Comprehensive Plugin Table**: Enhanced Plug-In Manager displaying Name, Format, Category (Instrument vs. Effect), Vendor, Path, and Status (Working, Incompatible, Crashed).
- **Multi-Level Filtering**: Left sidebar with quick filters for Category ("All", "Instruments", "Effects"), Format ("All Formats", "CLAP", "VST3", "Audio Unit", "LADSPA"), and Manufacturer.
- **Custom Scan Paths**: Configurable custom scan paths directory manager (`plugin-paths.txt`) with folder picker dialog, removal, and rescan controls.
- **Settings Menu**: Added **Settings > Plug-In Manager…** menu item with full multi-language localization.

## 0.1.0 (Milestones 1 & 2)

### Pitch Editing Per-Note Editor & Tracker
- **Studio Pitch Editing Piano Roll**: Full per-note pitch editor in `pitch_editor.rs` for monophonic audio tracks, with real-time interactive hot-corner and edge handles:
  - **Fine Pitch**: Vertical note drag with precise cent offset display.
  - **Pitch Drift**: Entry and exit pitch drift curve handles to reshape transition glides.
  - **Vibrato Depth**: Modulation depth handle to tame or exaggerate vocal vibrato.
  - **Formant Shift & Note Gain**: Formant adjustment handles and per-note gain leveling.
  - **Scale Quantize**: One-click "Snap to Scale" button aligning notes to the project key signature.
  - **Create MIDI Track from Pitch Editing**: Extracts detected pitch notes and generates a parallel MIDI track.
- **Pure-Rust Resynthesis Engine**: Off-audio-thread spectral analysis (`spectral.rs`), monophonic pitch tracking (`pitch_tracker.rs`), melody segmentation (`melody.rs`), and PSOLA pitch correction resynthesis (`note_render.rs`).

### Lemon Studio FX & SoundCraft Audio Nodes
- **Lemon Studio Dynamics & Color Effects**: Ported from Lemon Studio with dedicated parameter editors, zero-allocation processing, and plug-in delay compensation:
  - **Lemon Limiter**: Lookahead peak limiter with transient preservation and true peak safety.
  - **Lemon Soft Clipper**: Analog-style saturating soft clipper for drums and bus warmth.
  - **Lemon Fast Distortion**: Harmonic overdrive and saturation stage with dynamic bite.
  - **Lemon Transient Processor**: Attack and sustain shaper for percussive punch and room control.
- **SoundCraft Audio FX**: Ported from SoundCraft (MIT/Apache-2.0 attribution preserved):
  - **Bode Frequency Shifter**: Classic single-sideband frequency shifter with continuous frequency offset and feedback.
  - **Auto-Pan**: Zero-alloc stereo panning modulator with rate, depth, and LFO waveform control.

### EXS sampler and sound library paths
- **EXS playback**: The native parser and player support key and velocity zones, root notes, loop boundaries, and ADSR envelopes from `.exs` instruments.
- **Intelligent Sample Resolution**: `sound_library.rs` automatically maps sample references across project directories, `Samples/`, `Audio Files/`, and fallback audio formats (`.caf`, `.aif`, `.aiff`, `.wav`, `.flac`, `.mp3`).
- **Configurable Sound Library Path**: Configurable and persisted Sound Library directory under **Project Settings > General**, allowing seamless use of external sound banks and factory libraries.

### Core Arranging, Safety & Export Essentials (Milestone 1)
- **Marquee Tool**: Select time ranges in the tracks area, split at the selection (`Cmd/Ctrl+T`), or drag and delete selected slices (`marquee.rs`).
- **Gap-Free Snap Grid**: Smart musical snapping to bars, beats, and division intervals without micro-gap overlaps (`snap_grid.rs`).
- **Autosave & Crash Recovery**: Periodic background state snapshotting and seamless automatic recovery prompt on startup after unexpected shutdowns (`recovery.rs`).
- **Option/Alt-Drag Duplication**: Fast region cloning in the tracks area by holding Alt/Option while dragging (`tracks_area.rs`).
- **808 Bass Synthesizer**: Clean sine-drop sub-bass synth engine registered alongside existing built-in instruments (Sampler, SoundFont SF2, Drum Machine, Electric Piano) with zero audio-thread allocations (`bass808.rs`).
- **Faster-Than-Realtime Offline Bounce**: Freewheeling headless render loop executing up to 500× faster than real-time for project and cycle-range exports, supporting 16-bit, 24-bit, and 32-bit float WAV with atomic `.part` rename safety (`offline.rs`, `bounce.rs`). Ported from SoundCraft (MIT/Apache-2.0).
- **TPDF Dithering**: Triangular Probability Density Function (TPDF) dither generator via high-speed Xorshift32 PRNG for clean bit-depth reduction without noise floor modulation; automatically bypasses digital silence.
- **Stem Export**: **File > Export > All Tracks as Audio Files…** for concurrent offline multi-track stem bouncing.
- **EBU R128 LUFS & True Peak Metering**: Full ITU-R BS.1770-4 K-weighted loudness metering (Momentary LUFS, Short-term LUFS, Integrated LUFS with -70 LUFS / -10 LU relative gating) and 4× oversampled polyphase windowed sinc True Peak filter with inter-sample peak clip detection (`meter.rs`). Ported from SoundCraft (MIT/Apache-2.0).
- **MultiMeter**: **Window > MultiMeter** shows loudness and true peak, with marks at -14 LUFS and -23 LUFS and a True Peak clip indicator. Master and Stereo Out also show live LUFS and True Peak.
- **Strict Real-Time Safety**: Zero heap allocations on the audio processing path validated via `cargo xtask rt-check` and `assert_no_alloc`.

## 0.3.0

### All systems (Windows, macOS, Linux)

✅ **One plug-in system for LADSPA, CLAP, VST3 and Audio Unit:** every plug-in format now shares the same Audio FX slot, the same project file entry, the same picker menus and one **Window > Plugin Manager**, which lists all of them by manufacturer (a LADSPA library that could not be read is listed at the bottom with the scan folders). CLAP, VST3 and Audio Unit plug-ins keep their own settings and, on macOS and Linux, run in a process of their own; LADSPA effects keep their settings in the effect window. Every plug-in adds one 128-sample block of delay, which the mixer compensates for.

✅ **Import of more formats (File > Import):** MusicXML Score (`.musicxml`, `.xml`, `.mxl`), Guitar Pro (`.gp`), Hydrogen Song (`.h2song`, as a Drummer track) and REX Loop (`.rx2`, `.rex`, one region per slice, with the loop's tempo applied to an empty project) are in the menu and accept drops. MusicXML and Guitar Pro notes become instrument tracks. A file with no notes, or one that cannot be read, leaves the project as it was. Not done: the score's own tempo changes, and notation beyond the notes.

✅ **Vamp analysers in the Plugin Manager:** the Plugin Manager lists installed Vamp analysers, read in a child process with a time limit, and the folders it looks in (`VAMP_PATH`, or the system's). A library that fails three times is left alone until **Retry Failed Plug-ins**.

✅ **Bounce to FLAC:** **File > Bounce > Project or Section…** now offers a FLAC file next to WAV: pick FLAC in the file type list, or name the file `.flac`. The file is lossless 24-bit stereo and smaller than the WAV; Pro Wave already read FLAC, so a bounce can be dragged straight back in. The encoder is written in plain Rust (no extra libraries) and the tests decode what it writes. Track and region bounces still write WAV.

✅ **Audio output device and I/O buffer size:** Project Settings > Audio chooses the output device (System Default first, then the system's outputs) and the I/O buffer size (32 to 1024 samples, limited to what the device supports), as the source application's Settings > Audio does. The engine restarts on the new output at once: playback stops and the playhead stays where it was, and a recording or a bounce has to finish first. Output Latency shows the buffer's latency in ms, plus the device's reported output latency when the engine knows it. The choice is remembered between runs (`audio.txt`); if the saved device is gone, the system's default is used and the status line says so. Not done yet: choosing the sample rate, choosing the input device (inputs are still chosen on each audio track), aggregate and multi-channel outputs, and a round-trip latency figure.

✅ **Musical Typing (issue #100):** **Window > Show Musical Typing** (Ctrl+K, Cmd+K on macOS) turns the computer keyboard into a MIDI keyboard for the selected instrument track, with a window that looks and works like the source application's. The home row plays the white keys (A S D F G H J K L ; ' from C) and the row above plays the black keys (W E T Y U O P). **Z** and **X** change the octave (shown as C3 for middle C), **C** and **V** the velocity. **1** and **2** bend the pitch down and up (released, it springs back), **3** to **8** set the modulation from off to maximum, and **Tab** is the sustain pedal (held, released keys keep sounding). The keys can also be played with the mouse. The notes are the same live notes a MIDI keyboard makes, so they play any instrument (synth, SoundFont, Sampler, Drum Machine, Electric Piano or an external MIDI instrument) and are **recorded** into the region while recording, with the bend and modulation as controllers. Pitch bend and modulation are heard on SoundFont instruments and on external MIDI instruments; the other instruments ignore them (they are still recorded). While Musical Typing is open the letter keys are notes, so Y, I and X no longer toggle the Library, Inspector and Mixer; typing in a text field is never taken, and keys with Ctrl, Cmd or Alt are left to the app's own commands.

✅ **Drum Machine (issue #109):** a drum instrument with sixteen pads on the keys 36 to 51 (the General MIDI drum layout), for any instrument track: in the Inspector, **SoundFont > Drum Machine**, then **Edit Drum Machine…** opens a window with a 4 × 4 grid of pads you can click to play. Every drum can be **synthesized** (no samples): a Kick (a sine falling in pitch, with a click), Snare (two tuned bodies and noise), Clap, Closed and Open Hi-Hat (six metallic square oscillators), Tom, Cymbal, Cowbell and Rim Shot; or a pad can play a **Sample** you load (WAV, AIFF, FLAC, MP3, CAF, OGG or M4A, up to 20 seconds). Each pad has **Tune**, **Decay** (how long it rings; for a sample, how much of it plays), **Tone**, **Level**, **Pan** and a **Choke Group** (a closed hi-hat cuts an open one). The starting kit is a General MIDI kit, velocity changes the level and the punch, changes move while the kit plays, and the kit is saved in the project (samples by path). The **Step Sequencer** names its rows after the pads. 24 voices; synthesized drums use no memory and no allocation on the audio thread. Not done: per-pad filters and envelopes beyond Tone and Decay, pad outputs to separate mixer channels, a choke between a sample pad and a synthesized one that are in different engines (they choke within each kind only), and importing other drum-machine kits.

✅ **Sampler (issue #110):** a sample-playing instrument for any instrument track: in the Inspector, **SoundFont > Sampler** has **Load SFZ Instrument…**, **Load EXS Instrument…** and **Load Audio File (Quick Sampler)…** (one sound played across the keyboard, with its root key and a loop switch). Each zone is a sample with its key and velocity range, root key, tuning, level, pan, loop and amplitude envelope. Notes play the sample at the right pitch (4-point cubic resampling, any sample rate); velocity layers are chosen by the note's velocity and overlapping zones layer; loops are none, one-shot (drums ignore the key coming up), continuous, or sustain (loops while held, then plays the tail); SFZ **round robin** (`seq_length`, `seq_position`) takes turns for each key; **choke groups** (`group`, `off_by`, and EXS exclusive groups) cut an open hi-hat with the closed one. Dials: Level, and an Attack and Release that add to every zone's own. 32 voices. Samples are read and decoded in the background (WAV, AIFF, FLAC, MP3, CAF, OGG, M4A; up to 120 s each and 256 MB per instrument), and the instrument is saved in the project by its file path. Not done: the sample's own loop points (WAV `smpl` chunk) are not read, so a loop without points uses the whole sample; release triggers; filters and modulation; EXS round robin; an editor for zones.

✅ **Electric Piano (issue #117):** a physically modelled reed piano in the manner of the classic 200A, as a track instrument: in the Inspector, **SoundFont > Electric Piano**. No samples: each note is a struck steel reed, through an electrostatic pickup whose response is not linear, a saturating preamp and a small speaker. Its reed, hammer and pickup stages were later ported from OpenWurli (GPL-3.0); see the Unreleased notes.
✅ **Convolution Reverb loads your own impulse responses (issue #111):** in the Convolution Reverb window, the response menu has **Load Impulse Response File…** (WAV, AIFF, FLAC, MP3, CAF, OGG or M4A). A mono file is heard on both sides, a stereo file as it is, and a four-channel "true stereo" file uses its left-to-left and right-to-right responses; with more channels the first two. The file is read and resampled to the project's rate in the background (only its first 12 seconds, and files over 256 MB are refused), Length is set to the file's length, and Size, IR Offset, Reverse, the envelopes, the filter, X-Over and Output EQ all work on it. The display draws the file's response. The file is saved in the project by its path (like a SoundFont); if it is gone, the built-in response chosen by IR plays and the window says so. It works on the Stereo Out too.

✅ **LADSPA plug-ins in the Audio FX slots (issues #64, #115):** every Audio FX slot, the Stereo Out's included, now has **LADSPA Plug-ins** in its plug-in menu (and in the search), listing the effects found in `LADSPA_PATH` or the usual folders (`/usr/lib/ladspa`, `~/.ladspa`, the macOS and Windows equivalents). A plug-in shows its own controls, with their names and ranges, as knobs (toggles show On or Off, whole-number controls step), and every control can be automated like a built-in effect's. A mono plug-in runs once for each side, so the stereo image is kept; the delay a plug-in reports is made up for by delay compensation. The plug-in is saved in the project by file and name, and found again by file name on another machine; a project that names a plug-in this computer lacks opens with the sound passing through. **Window > Plugin Manager** lists what was found, the folders, and any library that failed. Libraries are read in a child process with a time limit (`prowave --scan-ladspa <file>`), so a plug-in that crashes or hangs while it is scanned does not close the program; after three failures a library is left alone (`quarantine.json`) until **Retry Failed Plug-ins**. Not done: DSSI synths, a plug-in's own window, and running plug-ins in a separate process while they play (a plug-in that crashes while processing still ends the program).

✅ **Fixed: knobs of effects on the Stereo Out strip did nothing:** the Stereo Out's effect windows ignored every knob except Convolution Reverb's. They now move the setting.
✅ **Inspector channel strips:** the inspector is now as narrow as the source application's, so its two channel strips (the selected track's and Stereo Out's) are the width of a Mixer strip instead of half again as wide. Their empty slots are named as Logic names them (Audio FX, Sends, Group), and the Stereo Out strip has its Group slot.

✅ **Plug-ins (CLAP, VST3, Audio Units):** third-party audio effects now load in a channel strip's Audio FX slots, the Stereo Out strip's included. The slot's menu lists the installed plug-ins below Pro Wave's own effects, in a submenu for each format (Audio Units on macOS, CLAP, VST3) and then for each manufacturer; the search field finds them by name. Double-click a slot for the plug-in's **own window** (macOS), laid out as the source application's: a dark header with the blue power button (Bypass), the plug-in's interface, and its name along the bottom. The slot's menu also has **Controls**, the source application's other view: every parameter as a slider with the value in the plug-in's own wording (double-click a slider for its default); this is also what Windows and Linux show for now. Plug-in parameters can be **automated**: the first 256 of each plug-in are in the Automation editor's Parameter menu, lanes play them, and moving a slider of the Controls view in Touch, Latch or Write records it. Each plug-in runs in a **process of its own** (macOS and Linux): one that crashes or hangs while playing leaves the sound passing through its slot instead of taking Pro Wave down, and its Controls window says so and offers **Reload**, which starts it again with the settings it had a few seconds before. Plug-ins are saved in the project with their own state, a plug-in that is not installed on the computer that opens the project keeps its slot and its state, and a plug-in's delay is compensated like any effect's. **Window > Plugin Manager** (it was greyed out) lists every installed plug-in with its type and manufacturer, by manufacturer as in the source application, shows the delay of the ones in use, and scans again with Rescan. Each plug-in file is scanned in a separate process too. The scan runs at every start, as the source application's does: the list kept from the last run fills the menus at once, and plug-ins added, changed or removed since are picked up in the background. A plug-in a project uses that is not installed shows its slot in orange (hover for its manufacturer and format) and passes the sound through; it is loaded again, with its settings, when it is installed and found by the next scan. Not done yet: instruments (only effects are hosted); recording automation from the plug-in's own window (use the Controls view); the source application's preset menu, Compare, Copy and Paste in the plug-in window's header; the plug-ins' own windows on Windows and Linux; a process of its own for each plug-in on Windows (a plug-in that crashes there still takes Pro Wave with it); side-chain inputs and surround.
✅ **Pult EQ:** a Pultec-style tube equaliser for any Audio FX slot (Logic: the Vintage EQ family), asked for in issue #120. The **low band** has a corner of 20, 30, 60 or 100 Hz with a Boost and an Atten dial (up to 16 dB); with both turned up you get the "Pultec trick", lows that swell with the area above them tightened. The **high band** has a Boost bell at 3 to 16 kHz with a Bandwidth dial, and an Atten shelf starting at 5, 10 or 20 kHz. **Drive** adds tube saturation with a little even-order colour, anti-aliased without oversampling (so no added delay) and level-compensated, so it changes the tone and not the loudness. **Mode** switches the EQ off, or has it work on left and right, or on the mid or the side signal only. Input and Output trim, every dial automatable, no delay reported to delay compensation. It was written from scratch for Pro Wave; the layout follows the free Pult EQ plug-in.
✅ **UI tweaks (issue #118):** (1) the Editors (scissors) button no longer touches the Rewind button: the LCD and the transport move right when the window is narrow, and the squeeze is shared with the right-hand side when it cannot fit both. (2) **32 colours** in Track > Assign Track Color (16 new darker, softer and paler ones); clips use their track's colour. (3) **Tooltips:** hover a control bar button, or the M, S, R and I buttons of a track or mixer strip, and a box says what it does (translated into all 16 languages).
✅ **Quiet recordings no longer look flat (issue #119):** waveforms were drawn on a straight scale, so a microphone recording that peaks at 5 to 20 % showed as a thin line. They are now drawn on a soft logarithmic curve: silence is still a line and full scale is still full height, but quiet audio shows its shape. Only the picture changed, not the audio.

✅ **15 effects per strip and 8 sends:** an Audio FX chain now holds 15 effects and a channel strip 8 sends, the source application's limits (they were 8 and 4). Older projects load unchanged; the mixer grows the insert and send rows as they are filled.

✅ **Split and Join on audio, Pattern, Drummer and take-folder regions:** Edit > Split at Playhead and Join now work on every kind of region, as in the source application. An audio region splits into two regions that play the same file on: the right one starts reading the file at the cut, so the two sound like the one region (the fade is kept only on the outer edges). Join puts them back together when they are the next part of the same file, and an audio region can be split again. A Pattern or Drummer region keeps its settings on both sides, each with the notes it had on its side of the cut; Join keeps the settings when the pieces share them, and otherwise makes the joined region plain MIDI. A take folder splits into two folders, each take and the comp cut at the playhead, and joins take by take when both have the same number of takes. Each split and join is one undo step. Not done yet: Time Stretch and Pitch Editing regions cannot be split or joined; a piece of a split audio region cannot take Flex, Smart Tempo or Normalize, which read the whole recording and say so; a MIDI note that crosses a cut ends there, so joining the pieces does not give its end back.
✅ **Vintage B3 organ:** the Library's Vintage B3 Organ patches now play an additive drawbar organ — nine drawbars (16' to 1'), percussion on the second or third harmonic, a key click and a Leslie rotor with chorale and tremolo speeds — instead of the two-oscillator approximation. Not done yet: a dedicated B3 panel, separate horn and rotor speeds, distortion, and drawbar automation.
✅ **Rename Project…:** **File > Project Management > Rename Project…** now opens Project Settings on its General tab, where the project's name is edited — the name the window title and a Save As default to. The entry used to be greyed out.
**`.band` audio import:** **File > Import > Other Projects…** added an audio track for each file under a bundle's `Media/` folder. This first version did not read tempo, time signature, or arrangement and required users to unzip mobile bundles first.

**`.logicx` project import:** This version added tracks to the open project or opened a bundle as a new project without writing the source. It imported strip names and pans, MIDI at 960 pulses per quarter note, audio placements, and stored Audio Unit effect settings. Missing units kept their settings. Channel EQ, Compressor, and Convolution Reverb used native defaults. The import report listed unsupported fader values, switch states, built-in effect settings, sampler files, and Audio Unit instruments.
✅ **Space D is now the source application's Convolution Reverb:** a convolution reverb with its own window (light grey, dark top bar, Sampled IR and Synthesized IR tabs, the response drawn with its Volume Envelope, and the orange controls below). Open it from the Audio FX slot or with **Mix > Convolution Reverb > Show**. It has six built-in impulse responses (03.0s Long Reverb is the default), Volume Env and Filter Env, Init Level, Attack, Decay with LIN or EXP, End Level (drag the three blue handles or the values), IR Offset, Reverse, Quality, Predelay, Length, Size, X-Over with Lo and Hi Spread, Input, Dry and Wet, Output EQ, Compare, Copy, Paste, Undo, Redo and View (75 to 150 %). The reverb reports its 512-sample delay for compensation.

✅ **Convolution Reverb for mastering:** Length now cuts the response and Size stretches it, as in the source application. The Filter Env is a real low pass with a Start and End cut-off and Resonance (click its name to edit it in the display). Output EQ is a 100 Hz low shelf and a 10 kHz high shelf with their gains (-2 and -1 dB at first), on the reverb only. Hi Spread goes to 200 %. The Synthesized IR tab has Density, Diffuse and Early Reflections. The Input fader has a level meter. New responses: 01.2s Medium Hall, 00.5s Small Room, Plate, Church and 02.0s Hall. Three mastering presets (Glue - Small Room, Plate - Vocal Sheen, Wide Hall) are in the preset menu and in **Mix > Convolution Reverb**. Projects with the old four-slider Space D open with the same balance of dry and reverb.

✅ **Effects on the Stereo Out strip (the master bus):** the Stereo Out strip now has real Audio FX slots, with the same menu as a track strip (add, replace, bypass, move, remove; double-click opens the window). The whole mix goes through them before the master fader, and they are saved with the project. **Mix > Convolution Reverb > Mastering Glue - Small Room** (and the other two presets) puts a Convolution Reverb there and opens it. Gain reduction and Convolution Reverb input meters work for it. The master effects have no automation lanes yet.

✅ **Record menu:** three entries that were greyed out now work. **Record Toggle** starts and stops recording (the same as the control bar's button), **Record Enable** arms or disarms the selected track's R button, and **Record Project Settings** opens Project Settings on its Recording tab.

✅ **Mix > Edit Groups…:** a window with every mix group in one list, where each group can be renamed and its links chosen (Volume, Pan, Mute, Solo). It shows how many tracks each group has, adds groups (up to 64, numbered automatically) and deletes them; the mixer strip's Group popup stays the way to put a track into a group.

✅ **Offline bounce, much faster than real time:** every bounce now renders offline, as the source application's Offline bounce does: **File > Bounce > Project or Section…**, **Export > Track as Audio File…**, **Bounce In Place** (Regions in Place…) and **Bounce and Join**. The song plays through the engine with no sound card, as fast as the processor allows, on a background thread, and writes the same 32-bit float WAV. On the demo song it renders about 4.7 times faster than playback (release build, Apple M1: 24 s of song in about 5 s). Audio regions wait for their disk reads instead of playing silence, and a plug-in in its own process waits for every block, so a busy disk or a slow plug-in cannot drop sound. The bounce works on a copy of the project taken when it starts: the transport, the playhead and the solos are not touched, and editing while it runs does not change the file. Escape cancels it. Two runs give the same file, sample for sample. Not covered: a track that monitors a live input (the I button) is silent in an offline bounce, because there is no input; the real-time bounce stays available with `PROWAVE_BOUNCE_REALTIME=1`.

✅ **Bounce:** **File > Bounce > Project or Section…** plays the song — or the cycle section, when the cycle is on — through the engine and writes what is heard into a 32-bit float WAV. Every effect (the master bus's included), send, automation lane, audio region and instrument is in the file, because the engine hands over its finished master frames. A bounce renders offline by default (see the entry below); with `PROWAVE_BOUNCE_REALTIME=1` it plays at playing speed instead, puts the transport and the cycle back afterwards, and stopping the transport cancels it without writing a file.

✅ **Export > Track as Audio File…:** the selected track is bounced alone into a WAV. The other tracks are soloed off while it runs — the track keeps its effects, its sends and the buses they feed — and everyone's solo states are put back when it ends. It is bounced offline like the one above, so it does not take the song's length; a track with no regions is not exported.

✅ **Bounce in place:** **File > Bounce > Regions in Place…** (and **Record > Bounce In Place**) renders the selected MIDI region with its track's instrument, effects and sends, over the region's own span, and replaces the region with the audio where it was. It is one undo step, and the audio lives in the session's media folder until the project is saved, when it travels inside the `.prowave`.

✅ **Bounce and Join:** **Edit > Bounce and Join** renders all the selected regions of one track — from the earliest to the latest, the gaps included — and puts the audio back as one region, named after the earliest. Like Bounce in Place it is one undo step and the audio travels inside the `.prowave`.

✅ **Mix and Record menu entries:** **Mix > Show Automation** opens the Automation editor on the selected track, **Mix > Delete Automation** clears the lane it shows, and **Record > Record / Record Repeat** records from the cycle start when the cycle is on (otherwise from the playhead). All three were greyed out.

✅ **Hydrogen drum kits:** an instrument track can now play a free Hydrogen drum kit. In the Inspector, **Choose Hydrogen Drum Kit…** takes the kit's `drumkit.xml`; each instrument of the kit plays on its own MIDI note with its velocity layers and gain, and the samples (WAV, AIFF, FLAC or OGG) are read from the kit's folder. The kit is saved in the project by its path, like a SoundFont. Kits that name no note number their instruments from C1, as Hydrogen does.
✅ **Edit > Undo History…:** the Edit menu's entry opens a window listing the edits this session can go back to (Undo 1, Undo 2…) and the ones it can redo; click one to jump there. The entry was greyed out.

✅ **Send automation:** every send level now has an automation lane, like the fader, the pan knob and the effect parameters. Choose **Send 1**, **Send 2**… in the Automation editor's Parameter menu, draw its points there or record them in Write mode, and the lane plays back in Read and is saved in the project. Automation of the Output slot and two-handle Bezier curves are still to come.
✅ **Show in File Manager:** **File > Show in File Manager** (enabled once the project has been saved) opens Explorer with the project file selected, Finder with it revealed, or the folder that holds it with `xdg-open` on Linux.
✅ **File > Import > Audio File…:** the Import menu's audio entry now works — the same import that dropping a file on the window does. It adds a track with the file as a region at the playhead (WAV, AIFF, FLAC, MP3, CAF, OGG or M4A), computes the waveform in the background, and is one undo step.
✅ **SMPTE-timed MIDI files:** a MIDI file that counts time in SMPTE frames (24, 25, 29.97 or 30 frames a second, with its ticks a frame) now imports instead of being refused. Its absolute times become bars and beats at the project's tempo, so the recording lands where it sounds. Files with a broken frame rate or no ticks a frame are still refused.

✅ **MIDI markers:** a MIDI file's markers now import onto the Marker track at their bars, and exporting a project writes its markers back into the file. Names are kept up to 64 characters, and a file with more than 1024 markers keeps the first 1024.

✅ **The HD meter measures disk load:** the LCD's HD meter, empty until now, shows how much of the time the disk streaming thread spends decoding and copying audio regions (it turns red from 90 %, like the CPU meter). It reads zero when the project has no audio regions.
✅ **Command line help:** `prowave --help` now lists the options (`--play`, `--piano`, `--bench`, `--layout-shots`, `--version`) and `prowave --version` prints the version — both without opening a window. Previously the options were only in the source.

✅ **Multi-Band Compressor:** a new effect for any Audio FX slot. It splits the sound into Low, Mid and High with two Linkwitz-Riley crossovers (Low/Mid 250 Hz and Mid/High 3 kHz at first, both adjustable), and compresses each band with its own Threshold, Ratio and make-up Gain; Attack and Release are shared. With no band compressing the three bands add back to the original sound. The strip's gain-reduction meter shows the busiest band, and every parameter can be automated.
✅ **File > Export > Score as MusicXML…:** writes the project's notes as MusicXML 4.0, one part for each track that has notes, with measures following the time-signature map, the key, the starting tempo, chords, rests that fill each bar and ties for notes that cross a bar line. The entry is enabled when the project has notes. MusicXML import, beams and voices are not done.
✅ **MIDI program changes:** a MIDI file's program changes are kept. On import the last program of each channel goes to the track's MIDI Program; on export an External MIDI track writes its program at the start, so a round trip no longer loses it.
✅ **Edit > Paste Replace:** pastes the copied regions at the playhead like Paste, after removing the regions on the selected track that the pasted span covers. A region that only overlaps the span partly is removed whole. The entry was greyed out.

✅ **Track stacks (Folder and Summing):** select two or more tracks (Shift-click or Command-click their headers) and choose **Track > Create Track Stack…**. the source application's dialog asks for a **Folder Stack** or a **Summing Stack**, with a Details panel. A folder stack is a track named Folder 1 with the picked tracks indented under it: its arrow folds them away, its volume scales every track inside, its M and S buttons act on all of them, and its lane shows a band with its name at both ends. A summing stack is a sub-mix: an Aux strip named Sub 1 that the picked tracks send their output to over an internal bus, its own channel strip, fader, pan and output included, taken from the top of the 256 buses so your own sends keep the low numbers. Release Track Stack undoes either kind, and deleting the parent removes only the parent. The stacks are saved with the project, older files load unchanged, and each one is one undo step. Not done yet: the Summing Stack's "can be saved as a patch" and its recording controls, both described in its Details text; the Mixer shows each track's own level, not the level the folder adds; the folder icon is purple and the bands are drawn, but neither has been checked by eye on a screen.

✅ **the source application's Create New Track dialog and right-click MIDI regions:** the **+** above the track headers opens Create New Track, as in the source application: the four families (Software Instrument or External MIDI; Pattern or Pattern External MIDI; Drummer; Mic or Line or Guitar or Bass), a number of tracks, and Cancel and Create. Right-click an empty lane to **Create MIDI Region**, **Create Pattern Region** or **Create Drummer Region** where the menu was opened.

✅ **One window design for the stock effects:** every effect window has the same frame, in the source application's plug-in-window style: its name, a family chip (EQ, Dynamics, Space, Time, Drive, Filter), Bypass and Reset, one picture of what the effect does (the EQ curve, a compressor's transfer curve with live gain reduction, the delay taps, the phaser notches and so on) and a rack of automatable knobs.

✅ **Flex markers with the pointer:** on an audio region with Time Stretch, drag a Flex marker to stretch the sound (the moment in the recording stays put and the moment it plays follows the pointer, between its neighbours), double-click the region to add a marker where the pointer is, and double-click a marker to remove it.

✅ **Safer auto-updater:** the updater skips pre-releases, refuses a download larger than its limit before starting it, accepts only absolute paths for its helper (and only `<target>.new` for a file or folder install), keeps the downloaded file and tells you the exact command when a `.deb` or `.rpm` install could not be done, and recovers when a swap is interrupted.

✅ **`prowave --screenshot <file.png>`:** opens the window without taking the focus, draws the demo song, saves one picture and exits. Measuring runs (`--bench`, `--layout-shots`, `--screenshot`) leave your settings alone.

✅ **A Wayland-only build:** the X11 backend and accessibility support are now optional features (`--no-default-features` builds without them), the first step of issue #79 (OpenBSD without X11). The normal build is unchanged.

### Fixed

✅ **Piano Roll and Score lose the playhead (issue #150):** while the transport plays or records, both views only scrolled when the user scrolled, so once the playhead left the visible range it was out of sight. They now page to the playhead when it leaves the view, keeping it near the left edge, as Logic does. Only the playhead inside the region being edited is followed.

✅ **Piano Roll no longer crashes when its panel is made very small:** the scrollbar thumbs were sized with a minimum larger than the bar, which stopped the program. They now keep their 24 px minimum when there is room and shrink to fit when there is not (thanks to Ethan Curtis).

✅ **Mixer on short windows:** on a 768-point-tall screen the Mixer panel was too short for a channel strip and cut off everything under the Pan knob. The panel is now never shorter than one whole strip (it follows the project's Audio FX slots and sends), and still no taller than the room there is.

### New libraries

These read or run a format and have tests. Some are in the app (see the entries above); the others have no menu or window yet.

✅ **REX2 loops, read:** the new `prowave-rex` crate opens a Propellerhead ReCycle/Reason `.rx2` (and `.rex`) loop: the IFF container, the preview and original tempo, the sample rate, channel count and frame count, the sliced waveform (the DWOP adaptive-predictor decoder), and each slice as a frame range with its mute, lock and selected flags. Damaged, truncated and hostile files are refused or reported in `warnings`; decoding stops when the bitstream ends instead of running on. The crate's writer produces files the reader decodes back, which is how both halves are tested (mono and stereo round trips, truncation at every offset, 2000 random inputs). `REX-FORMAT-SPEC.md` documents the layout and the codec. **Not yet:** an Import menu entry that puts a loop on a track (the crate is not wired into the app), and 24-bit files are decoded through the same 16-bit codec (the crate says so in `warnings`).

✅ **Time stretching and pitch shifting:** the new `prowave-stretch` crate changes a region's duration without changing its pitch (WSOLA with a waveform-similarity search and Hann overlap-add) and shifts pitch without changing duration (stretch by the pitch ratio, then resample back). It works on interleaved audio with any channel count, using one alignment for all channels so stereo stays in step. Tests cover length and pitch on sine tones, stereo channels, and bounded output. It is an offline algorithm for now; Time Stretch and the app are not wired to it yet.

✅ **Compressed MusicXML (.mxl):** the new `prowave-mxl` crate opens a compressed MusicXML bundle, follows `META-INF/container.xml` to its root score (or falls back to the first XML entry), and returns the score text for `prowave-musicxml`. Entry count and uncompressed sizes are capped; UTF-16 scores are refused for now. It is the reader behind File > Import > MusicXML Score… for `.mxl` files.

✅ **Guitar Pro 7/8 scores (`prowave-guitarpro`):** reads a `.gp` file (a ZIP holding `score.gpif`): the score's metadata, tracks, measures and notes. Guitar Pro 6 `.gpx` is refused with a message asking for a `.gp` export, and the old binary `.gp3`, `.gp4` and `.gp5` are not read. Sizes and counts are capped and a damaged file is an error, never a crash (issue #71).

✅ **Hydrogen sessions (`prowave-hydrogen-import`):** reads a `.h2song` file into a song (name, tempo, the drum kit's name), its instruments and its patterns as notes, the part of issue #81 that the drum kits did not cover.

✅ **MusicXML scores (`prowave-musicxml`):** reads an uncompressed MusicXML `score-partwise` document into parts, measures (divisions, key, time signature, tempo) and notes (pitch, duration, voice, staff, chords and rests). The file is treated as untrusted input.

**Bundle reader (`prowave-logicx-import`):** Finds a `.logicx` bundle, reads its active alternative and version from property lists, and reads the `ProjectData` envelope. See `LOGICX-FORMAT-SPEC.md`.

✅ **Vamp analysis plug-ins (`prowave-vamp`):** loads Vamp analysers (the open format for tempo, beat, key and pitch analysis, issue #69) and runs them over blocks of audio, with their parameters, programs and outputs. They are listed in Window > Plugin Manager; they are not run in tracks yet.

✅ **DSSI synths (`prowave-dssi`):** loads DSSI plug-in libraries and reads their metadata (issue #64). The loader that runs plug-in code is off unless the crate's `in-process` feature is on.

### Thank you

0.3.0 came from these people:

- **Fábio Soares (fabox-os)**: the project's lead; the engine, the app, the Pult EQ, Electric Piano, Sampler, Drum Machine, Musical Typing, Convolution Reverb's own impulse responses, the LADSPA plug-in slots, FLAC bounce, the merges and the release.
- **resname**: .band audio import, Hydrogen drum kits, the Multi-Band Compressor, the bounce and export menus, Edit Groups, send automation, the plug-in picker, the Vintage B3 organ, Flex markers, the LADSPA host library and the readers and hosts listed under New libraries.
- **Maxime Randazzo (RandazzoMaxime)**: CLAP, VST3 and Audio Unit plug-in hosting with the Plugin Manager, audio device and buffer size settings, and Split and Join with Track Stacks.
- **Ethan Curtis (basilicon)**: the Piano Roll crash fix.

And the people whose issues and reports shaped this release:

- **Reaper10**, who asked for the drum machine, sampler, typing keyboard, electric piano, Pult EQ, LADSPA and DSSI hosting, impulse responses, REX2, Vamp, Hydrogen sessions, time stretching, notation and many more (issues #63 to #120).
- **resname** (the plug-in picker, #90), **whodame** (OpenBSD and a pure Wayland build, #79) and **mernking** (Linux testing, #119).

### Still to do or test

❌ Not yet tried by hand on Windows and macOS: the Drum Machine window, the Sampler rows in the Inspector, Musical Typing, Split and Join, Track Stacks, the audio device and buffer settings, Bounce to FLAC and the plug-in hosting (LADSPA, CLAP, VST3, Audio Unit). Their tests run on all three systems, but the screens were checked on Linux only. On Windows a CLAP, VST3 or LADSPA plug-in that crashes takes Pro Wave down with it (macOS and Linux run CLAP, VST3 and Audio Unit plug-ins in a process of their own). Hosted plug-in instruments are not supported yet, only effects.

❌ .band tempo, signature and arrangement (see `GARAGEBAND-FORMAT-SPEC.md`); Hydrogen kits and the new menu entries (Import Audio File, Show in File Manager, Undo History) were tested by automated tests on Linux only, not on Windows or macOS

❌ Convolution Reverb: the four-channel (true stereo) cross responses (left-to-right and right-to-left) are not used; the six built-in responses are made in code, none is shipped as a WAV; tempo-synced Predelay (the note button is only drawn); Quality Low cuts the highs above 8 kHz and the silent tail, it does not run at half the sample rate

## 0.2.2

Tested on Ubuntu 26.04.1 LTS (x86-64, kernel 7.0.0-42): the full project check (formatting,
clippy with warnings as errors, all tests, real-time allocation check, miri, cargo-deny and the
wasm build), the layout screenshots, and the MIDI tests through real ALSA ports. No audio device
and no MIDI hardware were used. Windows and macOS builds are not tested in this release.

### New: instruments and effects

✅ **Guitar Amp:** a guitar and bass amplifier in any Audio FX slot. Five models (Clean Combo, Tweed, British Crunch, Plexi Lead, Bass Amp), tone stack, three speaker cabinets or none, and a microphone position from the edge of the cone to its centre. It reports its delay to plug-in delay compensation.
✅ **SoundFont (.sf2) instruments:** an instrument track can play a preset from a SoundFont file (General MIDI and drum kits), chosen in the Inspector. Synthesis is pure Rust (no native library).
✅ **Tagged Loops tags:** the Loop Browser reads the category, genre, key and beat count of Tagged Loops (`.caf`) and shows them under each name; search finds loops by them.

### New: editing

✅ **Cut, Copy and Paste regions:** Edit menu. Paste puts a copy on the selected track at the playhead, keeping the distances between several regions. Audio regions paste only onto audio tracks.
✅ **Split at Playhead:** cuts every selected MIDI region under the playhead. A note that crosses the cut ends there.
✅ **Select All and Join:** Edit > Select All selects every region. Shift or Command click adds or removes one, and dragging a selected region moves the whole selection. Join merges the selected MIDI regions of one track into one region, keeping every note in place.
✅ **Functions menu:** Move to Playhead, Quantize (the notes of selected MIDI regions go to the region's Quantize grid, 1/16 when Off), and Folder (puts the selected track into a track stack).
✅ **Track menu:** Rename Track, Assign Track Color (16 swatches), Assign Track Icon (15 icons or Automatic), Configure Track Header (hide the number, icon, name, M/S/R/I buttons, volume slider or pan knob), and Show Master Track (a Master strip with the master fader under the tracks).

### New: project and transport

✅ **Project Settings** (File > Project Settings): General (project name), Synchronization (SMPTE frame rate, start time, MIDI Time Code and MIDI Clock ports), Metronome (click volume and accent of the first beat), Recording (1 to 4 bars of count-in), Tuning (reference pitch A4 from 427 to 453 Hz), Audio (output device and sample rate, read only), MIDI (input port for live notes, and Send MIDI Panic). All of it is saved with the project.
✅ **Follow MIDI Clock:** Synchronization > Follow MIDI Clock: the song starts, continues, stops and jumps where a MIDI clock input says, and its tempo is the clock's.

### New: MIDI

✅ **MIDI outputs:** an external MIDI track sends its bank and program when it is routed (Inspector: MIDI Program, MIDI Bank). Synchronization > Send MIDI Clock sends Start, Continue, Stop, Timing Clock and Song Position to a port. Send MIDI Panic silences every note on every output the tracks use.
✅ **Pitch bend, channel pressure and SysEx in regions:** a keyboard's pitch bend and channel pressure are recorded; MIDI files keep them and their SysEx messages, both ways; external MIDI tracks send them (bend at 14 bits, each SysEx message whole).
✅ **Event list:** shows pitch bend with its full value, channel pressure as Aftertouch, and each SysEx message as one row. **SysEx…** adds a message typed in hex at the playhead.

### New: metronome and tuning

✅ The metronome level and accent, the count-in bars and the reference pitch are now real engine settings (`SetClick`, `SetTuning`), not only displayed.

### Fixed

✅ **Denormal numbers on the audio thread** are flushed to zero on x86-64, so a fading reverb or filter tail no longer causes CPU spikes (contributed by SakaBoluwatife).
✅ **Missing interface texts:** ten texts of the Guitar Amp, the Guitar Amp category and the SoundFont inspector were missing from every translation, so the translation test failed. Added to all 16 languages.
✅ **Stuck MIDI notes:** a note still sounding when its track was moved to another port or channel was never released; it is now released on the port it started on.
✅ **Missing clock port:** a followed MIDI clock port that is not there is looked for every few seconds, not every frame; clearing it no longer keeps its name for the next choice.
✅ **Capture Recording** keeps the sustain pedal, pitch bend and channel pressure (it used to drop the pedal).
✅ **Master strip** no longer shares a widget ID with the transport fader.

### Known limitations

❌ **Not tested with hardware:** no real MIDI synth, clock source, audio interface or plug-in was used. The MIDI tests use ALSA virtual ports.
❌ **Plug-ins:** CLAP, VST3 and AU hosting does not exist yet. The Plug-in Manager is greyed out.
❌ **Convert to New Sampler Track:** needs a sampler instrument, which the project does not have yet.
❌ **Chord and Arrangement tracks:** Show Chord Track and Show Arrangement Track need data that does not exist yet.
❌ **Audio settings:** the output device and buffer size cannot be chosen yet. Project Settings > Audio shows them read only.
❌ **Split and Join on audio, Pattern, Drummer and take-folder regions:** not done. Audio needs a start offset into the file in the engine.
❌ **Folder:** the Functions menu's Folder creates a track stack, our reading of the source application's "Folder".
❌ **MIDI:** poly aftertouch is not read; SysEx cannot be edited byte by byte and is not made for audio, Pattern or Drummer regions; pitch bend and SysEx do not reach the internal instruments; a seek while stopped sends no clock, and while playing it sends a Song Position; a MIDI clock output on the same device as the followed input would echo back.
❌ **Follow MIDI Clock:** the Play and Stop buttons still work next to a followed clock; a sudden tempo change takes about two beats to follow.
❌ **Master strip:** it has no automation lane yet.
❌ **Tagged Loops:** the older AIFF-based loop format is not read; the tag reader was built from community notes on the format, not from Apple's files.
❌ **Translations:** the texts added in this release are machine-written and need a native-speaker review.
❌ **Linux graphics fallbacks:** still to be confirmed by a tester with an NVIDIA card; audio recording and sound on real Linux and macOS hardware.

## 0.2.1

### All systems (Windows, macOS, Linux)

✅ **More audio formats:** Pro Wave now opens Ogg Vorbis (`.ogg`, `.oga`), M4A and MP4 (AAC and ALAC) files, and ADPCM audio, besides WAV, AIFF, FLAC, MP3 and CAF.
✅ **Recording tells you when the input fails:** if the microphone or audio interface is unplugged or taken away by the system while you record, the take now says "Part of the recording was lost" instead of ending quietly.

### Linux

✅ **Graphics problems at launch:** when the window can't be drawn, Pro Wave now tries up to three more ways by itself before giving up: Vulkan, then the X11 window system when running under Wayland, then software OpenGL. This is for NVIDIA cards (reported on Ubuntu 26.04 with an RTX 5060) and other machines where OpenGL starts but can't draw to the window.
✅ **Wayland:** the window now has the same name as its menu entry (`prowave-studio`, or the Flatpak's own name inside a Flatpak), so the desktop shows Pro Wave's icon and groups its windows.

### Still to do or test

❌ Linux: the graphics fallbacks are written but not yet confirmed by a tester with an NVIDIA card; audio recording and sound on real Linux and macOS hardware
❌ Audio recording: cycle takes, punch in and out, amp and pedal effects for guitar and bass
❌ Tagged Loops: reading their tags and tempo (the audio formats they use now open)

## 0.2.0

### All systems (Windows, macOS, Linux)

✅ **Audio recording:** record your voice or an instrument. Click the Input slot of an audio track's channel strip to pick the input (mono or a stereo pair) and, under *Input Device*, the audio interface or microphone. Press the track's R button (its meter then shows the input level), turn Record on and press Play: a red region grows while you record and becomes the waveform when you stop. Several armed tracks record their own inputs at the same time. The recording is saved inside the project, and it is lined up with the song by the audio delay the system reports.

✅ **Hear your input:** the I button on an audio track plays its input through the track's channel strip, with its effects. Use headphones to avoid feedback.
✅ **Count-in works:** with Count-in and Record on, Play gives one bar of clicks and then starts recording.
✅ **Capture Recording:** the button next to Record turns what you just played on a MIDI keyboard while the song was running into a region, without having recorded it.
✅ **The R button on instrument tracks** now picks the track MIDI records on.
✅ **Mixer:** the Setting slot copies, pastes or resets a channel strip, and the Output slot sends a track to Stereo Out or to a bus.
✅ **New panes:** Quick Help, a Toolbar, a Note Pad saved with the project, a Loop Browser for a folder of your choice, and All Files. Double-click a file in a browser to add it.
✅ **Window menu:** the Record entry is gone; it switched Record on instead of opening a window.

✅ **No more demo project:** Pro Wave now always starts with a clean project, and Demo Song is gone from Project Templates.

### Linux

✅ **Fixed a crash at launch** with the error "no graphics adapter can draw to this window", reported on Ubuntu 26.04 with an NVIDIA card: when OpenGL can't draw to the window, Pro Wave now restarts itself on Vulkan.

✅ **A project's audio file that is cut shorter while it plays** now carries on from the exact place, not from the start of the block it was in.

### Still to do or test

❌ Audio recording: cycle takes, punch in and out, amp and pedal effects for guitar and bass
❌ Mixer: automation of sends, Bezier curves with two handles, plug-in (CLAP / VST3 / AU) hosting, a multi-band compressor
❌ Time Stretch: dragging Flex markers with the mouse, Pitch Editing per note (drift, vibrato, formant), Groove Track for audio tracks to follow
❌ Smart Tempo: Adapt Region Tempo while recording, a tempo that is not steady in the Editor's beat grid

## 0.1.10

### All systems (Windows, macOS, Linux)

✅ **Detect Tempo:** right-click an audio region > *Smart Tempo > Detect Tempo* says its tempo, *Adapt Project Tempo to Region* makes it the project's tempo. The file is read in the background and the onsets (where hits and notes start) are found along the way, ready for Time Stretch.

✅ **Smart Tempo Editor:** right-click an audio region > *Smart Tempo > Smart Tempo Editor…* shows the beats found over the waveform; ×2 and ÷2 fix a tempo read at half or double, the arrows move the downbeat. *Adapt Project Tempo* makes the project follow the beats, including tempo changes inside the recording, and keeps every audio region at the same time. *Adapt Project Tempo to All Audio Regions* hears all the audio together (multitrack), and *Region Follows Project Tempo* moves the region's beats onto the project's.
✅ **Time Stretch:** right-click an audio region > *Time Stretch*: pick a mode (Slicing, Rhythmic, Monophonic, Polyphonic, Speed, Tempophone), *Quantize Audio to 1/16 or 1/8* puts every hit on the grid, *Remove Flex Edits* goes back. The recording is never changed; the edit is saved with the project.
✅ **Pitch Editing:** *Pitch Editing > Correct Pitch to Key* moves every note it hears to the nearest note of the project's key, and *Create MIDI Track from Pitch Editing* writes the notes it hears on a new software instrument track.
✅ **Groove Track:** right-click a track > *Set as Groove Track*, then *Follow Groove Track* on MIDI tracks: they take its timing (swing and push), from its notes or, for audio, from the hits in its recordings.

✅ **Real effects:** each Audio FX slot of a channel strip now holds an effect that changes the sound: Channel EQ, Compressor, Space D (reverb), Tape Delay, Chorus, Phaser, Overdrive and Filter. Click a slot to add, replace, move, bypass or remove one; double-click it for its window (sliders, the EQ curve, the compressor's gain reduction). The strip's EQ thumbnail and Gain Reduction meter show what the effects do.
✅ **256 buses:** the mixer has the source application's 256 buses (the engine had 8). A send, a strip's Output and an Aux strip take any of them; the Output menu lists the first 32, and the engine clears only the buses in use at each sample, so the unused ones cost nothing. The project format stores bus numbers as 16-bit numbers; older files load unchanged.

✅ **Buses and sends:** a strip has up to four sends (pre or post fader, with a level knob) to Bus 1-8, and Aux strips play the bus of their number (Aux 1 plays Bus 1). *Sends on Faders* makes the faders set the sends to one bus. *Edit > Copy/Paste Channel Strip*, and *Options > Create New Auxiliary Channel Strip* and *Create New VCA*.
✅ **Automation:** the strip's Automation slot picks Off, Read, Touch, Latch or Write for the fader and the pan. Move a control while the project plays to write it; Read plays it back (the fader moves by itself). *Show Automation* opens the editor: click to add a point, drag to move, double-click to delete. Saved in the project.

✅ **Noise Gate, Limiter and Multi-Band EQ:** three more effects for the Audio FX slots. The Limiter never passes its ceiling (it looks 2 ms ahead); the Multi-Band EQ has six bands (low shelf, four bells, high shelf) and draws its curve in its window and in the strip's EQ thumbnail; the Gain Reduction meter shows the Gate and the Limiter too.
✅ **Delay compensation:** an effect that looks ahead (the Limiter) no longer puts its track out of time: every other strip, and what is sent to buses, is delayed by the same amount.
✅ **Better sums:** the strips and the buses are added in 64 bits, so many tracks add up without losing quiet detail to rounding.
✅ **Automation of effect settings and curves:** move any slider of an effect while the project plays to write it (Touch, Latch, Write), and in Read mode it moves by itself; pick the setting in the Automation editor's *Parameter* menu. A handle in the middle of each stretch of a lane bends it (double-click to straighten).
✅ **Mix Groups:** the strip's Group slot makes or picks a group (*Options > Create Group…* too). Tracks in a group move their faders and pans together by the same amount, and Mute and Solo follow, as the group's settings say. Saved in the project.

### Still to do or test

❌ Mixer: automation of sends, the Output slot, Bezier curves with two handles, plug-in (CLAP / VST3 / AU) hosting, a multi-band compressor
❌ Time Stretch: dragging Flex markers with the mouse, Pitch Editing per note (drift, vibrato, formant), Groove Track for audio tracks to follow
❌ Smart Tempo: Adapt Region Tempo while recording, a tempo that is not steady in the Editor's beat grid

## 0.1.9

### All systems (Windows, macOS, Linux)

✅ **Flatpak can reach the network:** Check for Updates failed with "failed to lookup address information" in the Flatpak, whose sandbox had no network access.
✅ **Close Project:** *File > Close Project* now closes the project (after asking about unsaved changes) and leaves a new, empty one.
✅ **Safer and lighter Flex and Smart Tempo:** the sounds Flex makes are kept in your own config folder (not a shared temporary one), cleared after two weeks, and made again if the recording was replaced; a project file can no longer ask for an unbounded number of Flex markers; at most four Flex sounds are made at once; the same loop used in many regions is analysed once.
✅ **Check for Updates on slow connections:** the check now tries three times, 30 seconds each, before it reports a timeout.

✅ **Several time signatures per song:** *Track > Show Signature Track*. Double-click to add a change at a bar, double-click a block to set it, drag it to another bar, right-click to delete it. The ruler, the grids, the Piano Roll, the Event list, the display and recording follow every change, and so does the engine (the metronome accents each bar). The display shows the signature at the playhead and edits it.
✅ **Fade tool and crossfades:** the *Fade Tool* in the tool menu: drag the left half of an audio region for a fade in, the right half for a fade out. *Drag: X-Fade* (or the Inspector's *X-Fade* box) crossfades a region with the audio region it overlaps.
✅ **VCA tracks:** *Track > New VCA Track*. A VCA moves the level of the tracks you give it in their *Group* slot, and its Mute and Solo reach them too.
✅ **External MIDI tracks:** *Track > New External MIDI Track*. Pick a MIDI port and channel in the Inspector and the track's regions, and notes you play, go out to your synthesizer.
✅ **MP3 and CAF audio:** drag them onto the window like WAV, AIFF and FLAC.
✅ **1000 tracks:** the engine plays 1000 tracks (1000 audio tracks streamed for 20 seconds with no dropouts on the test PC), and the interface stays quick with them.
✅ **Lower delay on Windows:** about 12 ms instead of 32 ms between Pro Wave and the speakers on the test PC (a sound card driver with smaller buffers can do better). If it cannot be used Pro Wave falls back to the old way by itself.
✅ **Smoother meters and playhead:** the engine hands the playhead, the transport and every meter to the interface together, after each block of sound.
✅ **Tempo curves:** right-click a point of the Tempo track > *Ramp to Next Tempo Change*. The tempo moves in a straight line to the next point, and the engine follows it.
✅ **SMPTE and MIDI Time Code:** the time in the control bar follows every tempo change and curve; right-click it to pick the frame rate (24, 25, 29.97, 29.97 drop frame, 30), the start time, a MIDI port to *send* MIDI Time Code to, or a port to *follow* it from (the transport starts, jumps and stops with it).
✅ **Pattern regions and Drummer regions:** *Track > New Pattern Region* and *New Drummer Region* (or double-click an empty stretch of a Drummer track). A pattern is a grid of steps with a velocity each; a Drummer plays Rock, Pop, Funk, Jazz, Hip Hop or Electronic, busier or calmer and louder or softer as you drag its pad, with fills and variations. *Convert to MIDI Region* makes them editable note by note.
✅ **Memory-mapped audio files:** WAV and AIFF files are read straight from memory (the same samples as before). 1000 tracks take about a fifth less memory of their own.
✅ **Step Sequencer extras:** each step of a pattern can have a *Chance*, a *Repeat* count and a *Tie*, and the pattern plays *Forward*, *Backward*, *Ping-Pong* or *Random*. The *Edit* box above the grid picks what a click sets.
✅ **MIDI files:** *File > Import > MIDI File…* (or drop a `.mid` on the window) and *File > Export > Selection as MIDI File…*. The tempo changes and signatures go along.
✅ **MIDI FX:** *Track > MIDI FX…*: Transposer, Velocity Processor, Scale Quantizer, Chord Trigger, Note Repeater, Arpeggiator, Randomizer, Modulator and Scripter, in a chain on the selected track.
✅ **Modulator:** a sine, triangle, saw or square wave (its cycle in beats or bars, its depth) that moves a MIDI controller (any number, or pitch bend) of an External MIDI track while the song plays.
✅ **Scripter:** write the processing of the notes yourself in a small script (Rhai). The script is checked as you type, runs in a sandbox and stops if it takes too long.
✅ **MIDI Transform:** *Functions > MIDI Transform…* in the Piano Roll: pick the notes (all of them, or by pitch, velocity, position or length) and what to do to them (transpose, set or add velocity, shift, change length, scale, randomize). Presets: Transpose, Fixed Velocity, Legato, Humanize and more.
✅ **Sustain pedal and controllers to your synthesizer:** the pedal of a MIDI region, and the Modulator, now go out to External MIDI tracks (and are let up when you stop).
✅ **Score:** the *Score* tab of the editor shows a MIDI region as notation, with the treble and bass clefs, the key signature (pick the key at the top; minor keys too), the time signature, accidentals that last to the end of the bar, rests, and ties for notes that cross a bar line or are not one note value long. Click to add a note (in the key), right-click a note to delete it.

✅ **Safer with odd files and devices:** a MIDI file with a huge number of notes, tempo changes or tracks, or with times far past the end of a song, no longer slows Pro Wave down or breaks it (files over 128 MB are refused), very long pattern regions and MIDI FX chains stop at a size limit instead of using all the memory, and a MIDI device that floods a port can no longer fill the memory. The interface does less work each frame for pattern and Drummer regions, the Score and the Tempo track.
✅ **Tested with the pointer:** the Pattern grid, the Drummer pad, the Score and the MIDI FX window are now tried in automatic tests that click, drag and right-click like a person would.

### Still to do or test

❌ Several signatures: the Event list's *Signature* tab
❌ MIDI Time Code has not been tried with real hardware; MIDI Machine Control is not there
❌ Drummer regions: following a Groove Track
❌ Score: beams, voices, chord symbols, printing and MusicXML; MIDI files: program changes, pitch bend and other controllers
❌ External MIDI with a real synthesizer (checked with automated tests only), MIDI clock and program changes
❌ VCA tracks: automation, and a VCA for the Master
❌ Crossfades: a region wholly inside another, and *No Overlap* trimming
❌ ASIO (built, but no ASIO driver to try it with)

## 0.1.8

### All systems (Windows, macOS, Linux)

✅ **Updates from inside Pro Wave:** it looks for a newer release on GitHub when it starts (at most every 6 hours; *Help > Check for Updates…* checks at once, *Check for Updates Automatically* turns it off). A window shows what's new with *Install update*, *Download page*, *Later* and *Skip this version*. Nothing about you is sent.
✅ **Installs the right package for how you installed it:** the Windows zip, the macOS app, the AppImage, the Linux tarball, and for `.deb` and `.rpm` installs that very package, installed with the system's package manager (the system asks for your password). A Flatpak bundle is downloaded and checked, and the command to install it is shown.
✅ **Closes, updates, opens again:** *Close and update* closes Pro Wave, puts the new version in place and opens it. The download is checked against the SHA-256 that GitHub publishes for it, the old version is kept until the new one has been used once, and a failed update goes back to the old one and tells you why.
✅ **MIDI recording:** play a MIDI keyboard with *Record* and *Play* on: a red region grows on the instrument track and the notes appear in it as you play. When you stop it turns into a normal region (the track's colour), ends on a bar line and plays back. The recording is one Undo step.
✅ **Sustain pedal:** recorded with the notes, saved with the project and shown in the Event list as *Control · Sustain*. Every recording starts with where the pedal was.
✅ **Take folders:** record with the Cycle on and every pass is a take. Two or more takes make a take folder: a yellow bar with the name and a triangle, and under it the comp, side by side, with a line where one take gives way to the next. Open it to see a row for each take (latest on top), drag on a take to play it in that stretch, click to pick the whole take. *Flatten Take Folder* turns the comp into an ordinary region. Saved with the project.
✅ **List Editors (Event list):** the icon at the top right, *View > Show List Editors* or **D**. It lists the MIDI events of the selected region: position, note, velocity and length, with the notes of the other regions of the track in grey. A line marks the playhead and moves down the list at the speed of the notes while the song plays. Red while recording.
✅ **Looks like Logic:**
- Regions use the source application's own colours (measured from .logicx); a selected region is deeper with a yellow-green outline, and the ruler over it turns gold.
- The playhead is yellow, and red while recording; the control bar's display turns red while recording too.
- Piano Roll: notes coloured by velocity with a light edge, the region bar in the track's colour, a gold ruler, a Studio inspector header with the region and track, and the velocity lane drawn as dots with a line along each note.
- Track volume sliders are a dark pill with a thumb that stays inside; the level meter shows inside it. 0 dB sits two thirds up, as in the source application.
- Tracks that make no sound (muted, or another track is soloed) show their instruments, plug-ins, sends and meters in grey.
✅ **The mixer keeps its size:** the mixer panel can no longer be stretched, which only stretched the faders and meters. The Piano Roll can still be made taller.
✅ **The demo project is shown once per version** (the first time you open each new version) and then Pro Wave starts clean.
✅ **Still light:** about 330–420 ms to start and 120 MB of memory at rest (Windows), 15.5 MB program (the update check adds about 1 MB)

### Still to do or test

❌ MIDI recording with real keyboards and the sustain pedal on other computers (checked by automated tests and a simulated recording only)
❌ The pedal is recorded and shown but the engine does not play it yet
❌ Take folders: editing notes needs *Flatten* first; making a take folder from existing regions, crossfades in the comp
❌ Event list: the Marker, Tempo and Signature tabs, event type filters and editing values
❌ The update install on a real Mac, a real Linux machine and with `pkexec`; only Windows was tried end to end
❌ Help > Language texts for the new messages checked by native speakers
❌ Region colours other than green, blue, yellow and purple are an estimate

## 0.1.7

### All systems (Windows, macOS, Linux)

✅ **Tempo track:** *Track > Show Tempo Track*. Double-click to add a tempo change, drag a point to change or move it, double-click or right-click to delete. Saved with the project and undoable; the control bar shows the tempo at the playhead.
✅ **Marker track:** *Track > Show Marker Track*. Name sections (Intro, Verse, Chorus...): double-click to add, click to jump there, drag to move, double-click to rename, right-click for colour or delete. *Navigate > Create Marker*, *Delete Marker*, *Go to Next / Previous Marker*.
✅ **Audio region edits:** Region Inspector *Gain*, *Fade In*, *Fade Out*, *Curve* (Equal Power, Linear, S-Curve) and *Reverse*; right-click *Normalize Region Gain* and *Reverse Region*. The audio file is never changed. Fades show on the region and the waveform follows gain and reverse. Saved with the project.
✅ **Compact menus like Logic:** each menu is as wide as its longest entry instead of stretching across the window. The File menu follows Logic, with ▸ submenus (Open Recent, Revert to, Import, Export, Bounce, Share...), also in the macOS menu bar. Entries that aren't built yet are greyed out.
✅ **24 tracks without dropouts:** 60 seconds of 24 stereo 48 kHz / 24-bit audio tracks: 0 dropouts, 1.6 % CPU (Windows)
✅ **Lighter audio regions:** the read-ahead buffer of each audio region follows the size of the song: at most 0.68 s per region and 8 MiB for all regions together (up to 128 regions), then 0.17 s each. Before it was a fixed 0.5 MB per region (about 12 MB for 24 tracks).
✅ **More efficient reverse playback:** reuses decoded audio between blocks to reduce repeated disk seeks; automated checks cover resampling and jumping within a reversed region
✅ **Playback during large imports:** the disk worker refills active regions between batches of new-file requests and skips canceled regions before opening their files
✅ **Lighter region playback:** reuses calculated region timing between edits and skips unnecessary fade-curve calculations outside the fade
✅ **Lighter mixer updates:** during playback, volume and pan edits recalculate gain targets for the changed channel while still updating mute and solo across channels
✅ **Steadier playback:** broken values (from a damaged project or a bad setting) can no longer make noise or stop the sound
✅ **No freeze when normalizing:** *Normalize Region Gain* reads the file in the background (a long recording used to freeze the window for seconds); the status line shows "Normalizing…".
✅ **SMPTE timecode fix:** a position exactly on a frame was shown one frame early (up to 8 % of frame-exact positions at 25 fps).
✅ **Lighter transport** when the song has tempo changes; tempo ramps avoid repeated logarithm calculations between tempo boundaries
✅ **17 languages:** *Help > Language*: English (default), 简体中文, 日本語, Français, Deutsch, Español, Português (Portugal), Português (Brasil), Filipino, Bahasa Indonesia, हिन्दी, Українська, Norsk, Svenska, Suomi, Polski, Lietuvių. Each language is listed in its own name; the choice switches the whole interface at once (menus, panels, dialogs, messages, also the macOS menu bar) and is kept for the next start. Chinese, Japanese and Hindi use the system's fonts.

✅ **Still light:** about 360 ms to start and 120 MB of memory at rest (Windows), 13 MB program

### Engine groundwork (not in the interface yet)

✅ Tempo ramps (gradual tempo changes)
✅ SMPTE timecode at 24, 25, 29.97 (drop / non-drop) and 30 fps
✅ Windows ASIO for low latency, as an optional build feature

### Still to do or test

❌ Region gain, fades and reverse heard on real recordings (checked by automated tests only)
❌ Dragging fades directly on a region (Fade tool) and crossfades
❌ Tempo ramps and SMPTE display in the interface
❌ Several time signatures in one song (Signature track)
❌ ASIO in the Windows download, and its latency measured on real hardware
❌ macOS menu bar submenus tried on a real Mac
❌ Translations checked by native speakers (written by the AI, verified by automated tests for completeness, placeholders and fonts)

## 0.1.4

### All systems (Windows, macOS, Linux)

✅ **Fixed: piano sounds going to `inf`.** Mellow Grand, the other grands and Chopped Vocal made the filter blow up (meter stuck on `inf`, red clipping). The filter stays stable now and meters always reset.
✅ **Undo / Redo:** Edit menu, ⌘Z / ⇧⌘Z (Ctrl+Z / Ctrl+Y on Windows & Linux), up to 100 steps
✅ **Track > New** now adds a track
✅ **Unfinished menu items are greyed out** instead of doing nothing
✅ **Newly working:** Edit > Delete / Deselect All, Go to End, Locators, Next / Previous Region, Zoom In / Out / to Fit
✅ **Right-click menus** on regions, track headers and empty lanes (Control-click on Mac)
✅ **Small screens (13" MacBook Air):** UI scales to fit, toolbars no longer overlap, View > Bigger / Smaller Interface (⌘ = / - / 0)
✅ **Lighter:** ~100 MB less memory, faster start
✅ **Benchmarks:** 320 ms start, 125 MB idle, 3.5 % CPU for 24 tracks (Windows)

### Windows & Linux

✅ **No title bar.** Minimize / maximize / close are in the menu bar. Drag the bar to move, double-click to maximize, drag the edges to resize.
✅ The tall GNOME / Wayland header on Linux is gone
✅ **Smooth maximize and resize:** the interface no longer rescales on every frame while the window changes size, so the animation stays fluid

### macOS

✅ Menu bar items greyed out when not available yet

### Still to test

❌ Piano meter fix on a real Mac
❌ macOS benchmark
❌ Windows maximized with an always-visible taskbar

## 0.1.3

### All systems (Windows, macOS, Linux)

- **Demo song on the first launch only.** The very first time Pro Wave starts it opens the demo
  song; every later start begins with a clean project (one empty instrument track).
- **Project Chooser.** *File > New from Template…* opens a chooser with New Project, your Recent
  projects and Project Templates: Empty Project, Songwriter, Electronic, Podcast and Demo Song.
- **Window title** is now just "Pro Wave", without the project name and "Tracks".
- **Fixed:** the waveforms of audio tracks without a recording (Electric Bass and Lead Vocal in
  the demo) stayed still while the Tracks area scrolled or zoomed. They now move with their
  regions.

### macOS

- **Menus in the macOS menu bar.** The menus now sit in the menu bar at the top of the screen
  instead of inside the window, with a Pro Wave menu (About, Hide, Quit ⌘Q), the ⌘N, ⌘O, ⌘S and
  ⇧⌘S key commands, check marks in the View menu and an Open Recent submenu. Errors and warnings
  show on a thin line at the top of the window.
- **Fixed:** the Dock icon switched from the Pro Wave icon on its rounded tile to the bare logo
  once the app had started. It now keeps the app's icon.

### Windows

- The README and these notes explain what to do when an antivirus (Norton, Avast, AVG, McAfee)
  blocks `prowave.exe` with "Windows cannot access the specified device, path or file".

### Linux

- No Linux-only changes: the .deb, .rpm, AppImage, Flatpak and tarball include all the changes
  listed under *All systems*.

## 0.1.2

- **Aux and Folder tracks.** *Track > New Aux Track*, and *Create Track Stack…* / *Release Track
  Stack* to group tracks in a folder that folds open and closed, with folder Mute and Solo.
  Routing audio through them needs audio engine work that is not done yet.
- **Editable time signature.** Drag the numerator or the denominator in the display up or down.
- **File menu:** Open Recent, Save A Copy As… and Revert to Saved.
- **Windows zip** added to the release downloads, with the Pro Wave icon on `prowave.exe`.
