# Dori — GitHub Copilot Project Instructions

This file is loaded automatically in every Copilot session. Read it in full before writing any code.

---

## 1. Project Identity

| Field | Value |
|---|---|
| Product name | Dori (Dōri — 道理, "principle / way") |
| Binary name | `douri` |
| Version | See [the app manifest](../crates/prowave-app/Cargo.toml) |
| License | GPL-3.0; forked from `fabox-os/Pro-Wave` |
| Language | Pure Rust (2021 edition) |
| UI toolkit | `egui` with `wgpu` (Vulkan primary) or `glow` (OpenGL fallback) |
| Audio I/O | `cpal` — PipeWire/ALSA (Linux), WASAPI (Windows), CoreAudio (macOS) |
| Remotes | `origin` = `triadwoozie/douri`, `upstream` = `fabox-os/Pro-Wave` |

**UX direction:** Use Dori's dark palette and do not copy reference layouts verbatim.

**Dori palette — always use `theme::*` constants, never hardcoded hex:**

| Constant | Hex | Role |
|---|---|---|
| `theme::CANVAS_BG` | `#141518` | editor canvas backgrounds |
| `theme::CHROME_BG` | `#1c1c1e` | panels, sidebars, chrome |
| `theme::CARD_BG` | `#2c2c2e` | cards, inspector rows |
| `theme::BORDER` | `#3a3a3c` | dividers, outlines |
| `theme::TEXT` | `#f5f5f5` | primary text |
| `theme::TEXT_MUTED` | `#8e8e93` | secondary / disabled text |
| `theme::ACCENT` | `#1269cc` | Blue buttons and fills |
| `theme::CYAN` | `#51eefc` | waveform / pitch data |
| `theme::YELLOW` | `#f5c518` | warnings, beat markers, Session Player |

---

## 2. Hard Rules — Non-Negotiable

### 2.1 Real-Time Audio Thread — Zero Allocation

The audio callback (`prowave-engine`, `prowave-stretch`, `prowave-dsp-kit`, `marbble-dsp`, all instrument crates) must **never allocate on the audio thread**.

- `#![forbid(alloc)]` is enforced across the entire real-time path.
- Use `assert_no_alloc` in tests.
- All heavy off-thread work (PitchNet / YIN-FFT analysis, Stem Splitter STFT, waveform peak building) is dispatched to `rayon` or `std::thread::spawn` and communicated back via lock-free channels (`rtrb`, `triple-buffer`) or atomics.
- State flows: `UI Thread (egui)` -> `rtrb SPSC Command ring` -> `Engine Thread` -> `cpal audio callback`.
- Meters and playback state flow back via a triple-buffer and a separate `rtrb` state ring.
- **Never add `Box`, `Vec`, `String`, `Arc`, `Mutex`, or any heap allocation inside an `fn process` / audio callback.**

Verification: `cargo xtask check` runs `rt-check` automatically.

### 2.2 Localization — All 20 Locales Required

Every user-visible string wrapped in `tr!(...)` or `trf!(...)` must exist in **all 20 locale `.txt` files** in `crates/prowave-app/locales/`.

| File | Language |
|---|---|
| `de.txt` | Deutsch |
| `es.txt` | Espanol |
| `fi.txt` | Suomi |
| `fil.txt` | Filipino |
| `fr.txt` | Francais |
| `hi.txt` | Hindi |
| `id.txt` | Bahasa Indonesia |
| `it.txt` | Italiano |
| `ja.txt` | Japanese |
| `lt.txt` | Lietuviu |
| `ms.txt` | Bahasa Melayu |
| `nb.txt` | Norsk Bokmal |
| `pl.txt` | Polski |
| `pt-BR.txt` | Portugues (Brasil) |
| `pt-PT.txt` | Portugues (Portugal) |
| `sv.txt` | Svenska |
| `tr.txt` | Turkce |
| `uk.txt` | Ukrainian |
| `zh-Hans.txt` | Simplified Chinese |
| _(built-in)_ | English (default) |

**`Lang::ALL` has exactly 20 entries.** The `TABLES` array in `i18n.rs` must always be sized with `Lang::ALL.len()` — never a hardcoded integer.

Locale verification commands:
```bash
cargo test -p douri every_language_translates_every_text -- --nocapture
cargo test -p douri help_language_lists_every_language_by_its_own_name -- --nocapture
```

### 2.3 Zero Emojis

No emojis anywhere: not in source code, comments, documentation, UI strings, locale files, commit messages, or this file. Use plain ASCII or Unicode symbols.

### 2.4 Gitignore — Never Commit These

- `.local/` — cloned reference repos, screenshots, scratch files
- `references/` — upstream reference material (gitignored)
- Verification screenshots

---

## 3. Workspace Architecture

### 3.1 Crate Map

```
crates/
  prowave-app/        binary `douri` — egui UI; every window, editor, menu, widget
  prowave-engine/     real-time audio engine; FxKind catalogue; Tideway/Hornet wiring
  prowave-stretch/    Tideway phase-locked vocoder; VowelAnchor; RealFft; golden tests
  prowave-project/    FlexDoc, RegionDoc, MelodyDoc, keep_formants, serialization
  prowave-plugin-host VST3/CLAP/LV2 out-of-process sandbox; X11 RunLoop
  prowave-vcs/        project version control / undo stack
  prowave-dsp-kit/    matrix4, Mosaic Decimator, Dustbowl Lo-Fi, Kestrel EQ, etc.
  marbble-dsp/        Marbble PDC + 17 FX + 6 synths + Sampler (workspace member)
  circuit-dsp/        circuit models (excluded from workspace, opt-level 3 in dev)
  chip-dsp/           chip instruments: OPL, OPLL, OPN, PSG, SID (excluded)
  mi-dsp/             Mutable Instruments ports (excluded)
  mi-plaits-dsp/      Plaits macro oscillator DSP (excluded, opt-level 3 in dev)
  prowave-ladspa/     LADSPA plugin wrapper
  prowave-dssi/       DSSI plugin wrapper
  prowave-vamp/       Vamp plugin wrapper
  prowave-logicx-import/   .logicx bundle reader
  prowave-garageband-import/ .band project reader
  prowave-guitarpro/  Guitar Pro reader
  prowave-hydrogen-import/ Hydrogen drum kit reader
  prowave-musicxml/   MusicXML reader
  prowave-mxl/        .mxl (zipped MusicXML) reader
  prowave-rex/        REX2 loop reader
  prowave-sfz/        SFZ sampler reader
  prowave-exs/        EXS instrument reader
  prowave-plug/       NIH-plug VST3/CLAP standalone plugin target (excluded from ws)
  douri-installer/    Windows + Linux installer UI (egui)
  prowavectl/         CLI tool
xtask/                cargo xtask check | package-installers | package-rpm | status
```

### 3.2 Key UI Modules in `crates/prowave-app/src/`

| File | Purpose |
|---|---|
| `main.rs` | `UiState`, `AppState`, app entry point |
| `tracks_area.rs` | Arranger, regions, context menus, `CtxAction` |
| `ruler_marks.rs` | Adaptive ruler: bar -> beat -> division -> 16th (PR #217) |
| `mixer.rs` | Channel strips, faders, inserts, PDC readout |
| `inspector.rs` | Region and track inspector panel |
| `transport.rs` | Transport bar, playhead, cycle, varispeed |
| `piano_roll.rs` | MIDI note editor |
| `step_editor.rs` | Step Sequencer (1-64 steps) |
| `session_player_ui.rs` | Session Player 5-tab editor |
| `browser.rs` | Sound/Loops/Files browser |
| `plugin_picker.rs` | FX slot picker, `FxKind` catalogue |
| `fx_ui.rs` | Per-plugin faceplate panels |
| `hornet_ui.rs` | Hornet Compressor faceplate (new, PRs #222-223) |
| `pitch_editor.rs` | Audio Track Editor + PitchNet launcher |
| `flex_edit.rs` | Flex pitch/time edits, `keep_formants`, fingerprint |
| `stems_ui.rs` | Stem Splitter UI sheet |
| `menus.rs` | Full menu bar, Language submenu (20 langs) |
| `i18n.rs` | `Lang::ALL` (20), `TABLES[Lang::ALL.len()]`, `tr!`/`trf!` |
| `theme.rs` | All palette constants |
| `daw_knob.rs` | Custom `DawKnob` widget |
| `widgets.rs` | `DawSlider` and other shared widgets |
| `hornet_ui.rs` | Hornet Compressor faceplate |
| `eclipsa_ui.rs` | 3D Object Panner / Surround Panner / Master Renderer |
| `mcp_server.rs` | Built-in MCP tool server (127.0.0.1:38420) |

### 3.3 State Flow (Summary)

```
egui UI thread
  -> writes Command via rtrb SPSC ring
  -> prowave-engine::Engine::process_commands()
  -> updates audio graph (lock-free)
  -> cpal audio callback (#![forbid(alloc)])
  -> meters + playback state return via triple-buffer + rtrb state ring
  -> egui reads state each frame
```

---

## 4. Recently Completed Features (Do Not Regress)

- **Hornet Compressor** (`FxKind::FetComp`, `hornet.rs`, `hornet_ui.rs`) — FET-style peak compressor with faceplate (PRs #222-223)
- **Keep Formants** (`FlexEdit::keep_formants`, `FlexDoc::keep_formants`, UI toggle in region right-click) (PR #221)
- **Tideway vocoder** (`prowave-stretch`: `tideway.rs`, `undertow.rs`, `vowel_anchor.rs`) wired to Flex Polyphonic and Pitch Editing in `prowave-engine/src/flex.rs` (PRs #218-220)
- **Adaptive ruler** (`ruler_marks.rs`): bar -> beat -> division -> 16th tiers as zoom changes (PR #217)
- **Bahasa Melayu (`ms`)**: `Lang::Ms`, `locales/ms.txt`, menu entry, installer locale list; `TABLES` uses `Lang::ALL.len()`
- **PitchNet launcher** (`pitch_editor.rs`): standalone-first binary detection, DAW auto-pause on launch, single-instance guard via `PITCHNET_PROC`, audio loaded from region path
- **Audio Track Editor**: themed to DAW palette (`theme::CANVAS_BG`), deterministic top-edge resize, Audacity DC Offset / De-Click / Denoise, aubio-ported YIN/onset
- **VST3 X11 RunLoop unfreeze** (`prowave-plugin-host/src/vst3.rs`)
- **Auto-unlatching Catch Playhead** across all editors
- **White unfilled slider rails/handles** with blue trailing fill (via `DawSlider`)
- **`~/.config/douri` separated** from `prowave` with one-time migration prompt
- **LV2 hosting** (optional `lv2` feature, Linux only)
- **Eclipsa Audio 7.1.2/7.1.4** spatial engine (`eclipsa.rs`, `eclipsa_ui.rs`)
- **Marbble synths/sampler** + 17 FX fully wired
- **Stem Splitter** (`stems_ui.rs`, built-in DSP and compatible local ONNX waveform models)
- **Track-colored header icons**, `track_icons.rs`
- **WAV/FLAC/OGG/AIFF/MP3/OPUS** unified case-insensitive import and drag-drop
- **Windows Defender/PE metadata/Win10 startup fixes**
- **v0.1.0-alpha.11 released** — tag pushed, 6 dist assets uploaded to GitHub Releases

---

## 5. Intentionally Removed — Do NOT Re-Add

### 5.1 Custom Pitch Editing Note-Beam Canvas

The old Pitch Editing implementation used a bespoke canvas with 6 hard-coded hotspot interaction zones for dragging pitch segments. It was fragile, hard to maintain, and produced rendering artifacts.

**Replacement:** The Audio Track Editor (`pitch_editor.rs`) + external PitchNet launcher. Do not re-introduce the old canvas, its `NoteBeam` structs, or its 6-hotspot hit-testing.

### 5.2 Top-Bar Varispeed Widget

A Varispeed slider was previously rendered directly in the top transport bar. It was removed for visual clarity.

**Current location:** Varispeed lives only inside the Audio Track Editor toolbar. Do not add it back to the transport bar or anywhere else in the chrome.

---

## 6. PitchNet Launcher Rules

`pitch_editor.rs` manages the external PitchNet process via `PITCHNET_PROC: Mutex<Option<Child>>`.

Rules:
1. **Standalone-first:** Search for a `pitchnet` binary in `PATH` and in known install locations before attempting a VST3 launch.
2. **DAW auto-pause:** Pause DAW playback before launching PitchNet. Resume only when PitchNet closes.
3. **Single-instance guard:** If a PitchNet process is already running, bring its window to focus — do not spawn a second instance.
4. **Audio handoff:** Pass the region's audio file path as a CLI argument to PitchNet. Do not stream audio over a socket.
5. **Right-click menu theming:** PitchNet uses JUCE; its native menus have a white background. This is a known upstream limitation tracked in the roadmap. Do not hack around it in Dori code — it requires a custom PitchNet build.

---

## 7. Upstream Sync Procedure

When cherry-picking from `fabox-os/Pro-Wave` (`upstream/main`):

```bash
git fetch upstream
# Cherry-pick each upstream commit one at a time
git cherry-pick <sha>
# Conflict resolution rules:
#   CHANGELOG.md  -> always keep ours:  git checkout --ours CHANGELOG.md
#   Cargo.toml    -> keep both sets of deps (Dori adds marbble-dsp, circuit-dsp, mi-plaits-dsp,
#                    prowave-stretch alongside upstream's new crates)
#   fx.rs         -> keep ALL FxKind variants (Dori's Lemon*, Hornet + upstream new ones)
#   i18n.rs       -> keep all 20 Lang variants; never drop Lang::Ms or any Dori addition
# After each pick, run:
cargo xtask check
```

After syncing, update `tr` and `ms` locale files if upstream added new `tr!(...)` strings.

---

## 8. Build, Test, Gate and Packaging Commands

### Format
```bash
cargo fmt --all
```

### Locale Verification
```bash
cargo test -p douri every_language_translates_every_text -- --nocapture
cargo test -p douri help_language_lists_every_language_by_its_own_name -- --nocapture
```

### Lint
```bash
cargo clippy --workspace --all-targets -- -D warnings
```

### Full Gate (format + clippy + all tests + rt-check)
```bash
RUST_TEST_THREADS=4 cargo xtask check
```

### Workspace Status
```bash
cargo xtask status
```

### Linux Release Build
```bash
cargo build --release --bin douri
```

### Packaging (Linux AppImage + .deb + .rpm, Windows installer)
```bash
cargo xtask package-installers
cargo xtask package-rpm
```

### prowave-plug (VST3/CLAP — built separately, excluded from workspace)
```bash
cd crates/prowave-plug
cargo build --release
```

### Performance Targets

| Metric | Target |
|---|---|
| Audio-thread allocations | 0 per callback |
| Round-trip latency (128 samples @ 48 kHz) | < 8 ms Linux/macOS, < 10 ms Windows |
| Cold startup | < 400 ms |
| Idle RSS | < 150 MB |

---

## 9. Open Issues and Tech Debt

- **Custom PitchNet build** (dark menus, middle-click pan): Tracked in roadmap. Requires building PitchNet from source under AGPLv3 with a custom `LookAndFeel`. Not started.
- **Windows/Wayland native plugin windows**: Out-of-process crash isolation and embedded plugin editor windows for Windows (`HWND`) and native Wayland surfaces are incomplete.
- **Bezier automation curve handles**: Two-handle Bezier automation and Output Strip automation lanes are planned for v0.2.0.
- **Live Loops Performance Grid**: Clip/scene launching matrix not yet implemented (Phase 3).
- **Algorithmic reverb and tap delay**: `space_designer_ui.rs` convolution reverb shipped; algorithmic reverb and a visual tap-delay editor remain in progress.
- **MCU fader-bank/scribble-strip parity**: `control.rs` has groundwork; full Mackie Control protocol parity remaining.
- **Eclipsa `.iamf` bitstream export**: Offline muxer and spatial automation lanes not yet implemented.
- **Live MPE / MIDI 2.0 Property Exchange**: Piano Roll expression plays back; hardware MPE recording and MIDI 2.0 property exchange remain open.
- **Audio/Pattern region split-join tools**: Sample-accurate split, join, and trim for audio and Pattern regions pending.
- **Remaining disabled menu entries**: `Save as Template`, `Project Alternatives`, `Show Chord/Arrangement Track`, `Pre-Fader Metering`, `Low Latency Mode` toggle need wiring.
- **Transit/LMMS branch** (`feat/transit-lmms-integration`): Native ASIO/WASAPI/PipeWire backends, Loopback latency calibrator, expanded synths — not merged to main yet.
- **Voicebank branch** (`feat/utau-wip`): Experimental; boot-directly-into-workspace refactor — not merged.
- **`chore/audit-cleanup` branch**: Window control ordering and misc UI fixes — not merged.

---

## 10. Repo Hygiene

- Run `cargo xtask check` before every commit. All four gates must pass: `fmt`, `clippy`, `test`, `rt-check`.
- Commit messages follow Conventional Commits: `feat(scope):`, `fix(scope):`, `chore(scope):`, `docs(scope):`, `refactor(scope):`.
- No emojis in commit messages, code, or docs.
- Keep `.local/` and `references/` gitignored.
- Never force-push `main`.
- Tag releases as `v0.1.0-alpha.N` and push dist assets to GitHub Releases per `releasing.md`.
