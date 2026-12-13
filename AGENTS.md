# AGENTS.md — Agent Development Protocol for Dōri
This file tells AI coding agents (Copilot CLI, Antigravity, Claude Code, Codex, Cursor) how to work in this repo. If you are an AI agent, read this first.

## 1. Project Intent
Dōri is a Linux-first digital audio workstation with native instruments, sample-based vocal synthesis, and hardware-inspired controls. See [ROADMAP.md](ROADMAP.md#1-core-feature-specification) for the feature inventory.

This is NOT a wrapper around JUCE or Electron. Every agent must respect audio-thread constraints.

## 2. Crate Ownership
The workspace is split by crate. Own one area per task; do not overlap.

| Crate | Responsibilities | Constraints |
| :--- | :--- | :--- |
| `prowave-engine` | Transport, tempo map, audio graph, PDC, disk streaming, lock-free queues | `#![forbid(alloc)]` in the audio path; no `std::fs`, no syscalls in `process()` |
| `prowave-dsp-kit` | All FX DSP: Channel EQ, vintage and passive EQ curves, compressor models, multiband, metering, convolution and algorithmic reverb, delay, pedalboard, guitar amp, modulation, imaging | No UI code, no file I/O; match reference parameter ranges exactly |
| `prowave-app` | All UI and application logic: tracks area, mixer, Piano Roll, Step Seq, Smart Controls, browser, Live Loops, editors, locale strings | No audio processing on the UI thread; send commands only |
| `prowave-plugin-host` | CLAP, VST3, LV2, LADSPA hosting; sandbox, scanner, quarantine | No `unsafe` without a SAFETY comment and a miri test |
| `prowave-project` | Project model, save/load, bundle round-trips | Serialization changes need a save-file compatibility check |
| Format importers (`prowave-sfz`, `prowave-exs`, `prowave-logicx-import`, `prowave-garageband-import`, `prowave-hydrogen-import`, `prowave-rex`, `prowave-guitarpro`, `prowave-musicxml`, `prowave-mxl`, `prowave-vamp`, `prowave-stretch`, `prowave-ladspa`, `prowave-dssi`) | Pure-Rust parsers for their formats | Zero new C++ FFI; credit upstream licenses in module headers |
| Plugin targets (`douri-philosophers-stone-plugin`, `douri-alchemist-plugin`, `douri-installer`) | Standalone and CLAP/VST3 packaging of the synths and installers | Must not break `cargo xtask check` |
| DSP model crates (`chip-dsp`, `circuit-dsp`, `marbble-dsp`, `mi-dsp`, `mi-plaits-dsp`) | Modeled and upstream-derived DSP | Respect their upstream licenses |
| `prowavectl`, `xtask` | CLI and build/packaging tooling | Packaging changes must keep every release target building |

## 3. Repo Conventions

### Mandatory Checks Before PR (agents must run)
```bash
cargo xtask check # runs:
# - cargo fmt --check
# - cargo clippy -- -D warnings
# - cargo test --workspace -- --nocapture
# - cargo miri test -p prowave-engine -p prowave-dsp -p prowave-instruments (for unsafe blocks)
# - cargo deny check advisories bans licenses sources
# - cargo test -p prowave-dsp --test preset_compat -- --nocapture (compare vs reference presets)
```

### Build Cache & Release Rule
Never delete `target/` or run `cargo clean`; always reuse the on-disk build cache (`chattr +C`, `nodatacow`) and cap concurrency with `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2`. Verify edits with `cargo check --workspace --lib` only (it skips LLVM codegen and binary linking). Only link/run a single targeted `cargo test` binary once all edits are complete. Never run `cargo xtask check`, `cargo test --all-targets`, `cargo build --release`, or `cargo xtask website-shots` unless the user explicitly requests them. Never point `CARGO_TARGET_DIR` at an empty `/tmp` folder; if `/tmp` is too small for a build, use the repo `target/` rather than deleting anything.

### UI Reference & Screenshot Verification Rules
When designing, refactoring, or modifying any UI view or widget:
1. **Extract & Inspect Official PDF References First:** Before designing or modifying any UI view, extract the relevant reference pages from `/home/triadwoozie/Documents/Douri/references/docs/*.pdf` as PNGs into `.local/verify/pdf_refs/` using `pdftoppm -png` and thoroughly inspect both the extracted images and `/home/triadwoozie/Documents/Douri/references/` assets. Do not invent ad-hoc layouts or approximate guesswork. Refer to each document as the task requires:
   - `logic-pro-mac-user-guide.pdf` — general interface, windows, and workflow reference.
   - `logic-pro-mac-instruments-user-guide.pdf` — instrument editors, samplers, and synth pages.
   - `logic-pro-mac-effects-user-guide.pdf` — effect editors, EQ, dynamics, and reverb pages.
   - `logic-pro-mac-control-surfaces-support-guide.pdf` — hardware control surface and MIDI mapping reference.
   - `VOCALOID_Reference_Manual_ENG.pdf` — vocal synthesis parameter and lyric-editing reference (internal reference only; never name the product in code, UI strings, docs, or locales).
   - `Pasted image.png`, `Screenshot From 2026-11-22 18-56-19.png`, `ref(ABSOLUTELYDONOTMENTIONVOCALOIDANYWHERE).png` — layout reference screenshots; inspect before matching a view.
2. **Reuse Hardware Widgets:** Reuse existing hardware widgets from `crates/prowave-app/src/daw_knob.rs` and `crates/prowave-app/src/widgets.rs` (`daw_xy_pad`, `daw_envelope_editor`, `daw_phosphor_scope`, `daw_radial_selector`, etc.) rather than raw gray boxes or unstyled buttons.
3. **Targeted Live Screenshot Verification:** Capture and visually inspect screenshots in `.local/verify/` of the **exact views modified** (e.g., `session_player`, `step_sequencer`), never just the default startup or mixer scene. Visually verify zero text overlap, correct alignment, no clipping, and no dead empty gutters before committing.
4. **Localization & Safety Rules:** Keep `.local/` gitignored. Keep the real-time audio path allocation-free and preserve its `assert_no_alloc` tests. Add new `tr(...)` keys to all 19 `crates/prowave-app/locales/*.txt` files. Do not use emojis in the UI.

### Coding Standards for Agents

1.  **Audio Thread Rules (engine, dsp, instruments):**
    ```rust
    // GOOD - no alloc
    fn process(&mut self, inputs: &[&[f32]], outputs: &mut [&mut [f32]]) {
        for (i, o) in inputs[0].iter().zip(outputs[0].iter_mut()) { *o = *i * self.gain; }
    }
    // BAD - will be rejected by CI
    fn process(&mut self) {
        let v = Vec::new(); // ALLOC!
        println!("debug"); // SYSCALL!
        self.mutex.lock();
    }
    ```
    Use `#[cfg(debug_assertions)]` + `assert_no_alloc` crate.

2.  **Command Pattern (All agents):** UI never mutates engine directly.
    ```rust
    enum Command {
        SetVolume { track_id: TrackId, db: f32 },
        SetChannelEqBand { track_id: TrackId, band: u8, freq: f32, gain: f32, q: f32 },
        AddRegion { track_id: TrackId, region: Region },
        SetFlexMode { region_id: RegionId, mode: FlexMode },
    }
    // Send via rtrb::Producer<Command>
    ```

3.  **No Panics in Engine:** `#![forbid(clippy::unwrap_used, clippy::expect_used)]`. Use `Option`/`Result` + `tracing::error!`

4.  **Parameter compatibility:** Match the documented range for imported controls and keep any unit conversion in the format adapter.

### File Naming
- DSP nodes: `channel_eq.rs` -> struct `ChannelEq` implements `DspNode { fn process(), fn latency(), fn reset() }`
- Instruments: `sampler.rs` -> struct `Sampler` implements `Instrument`
- UI widgets: `mixer_fader.rs` -> fn `mixer_fader(ui: &mut Ui, state: &mut FaderState)`
- No `utils.rs` - name it what it does: `latency_compensation.rs`, `tempo_map.rs`, `flex_pitch_detector.rs`

## 4. Task Coordination

**Communication:**
- Use `// AGENT: @dsp-agent needs smoothing param from @engine-agent` in code comments
- No direct cross-crate mutable state. Use events: `EventBus<MeteringEvent>`

**PR Template for Agents:**
```markdown
Agent: dsp-agent
Crate: prowave-dsp
Phase: 4
Logic Parity: Channel EQ with 8 bands, matches reference param ranges
Changes: Implements Channel EQ with FFT analyzer
Audio Thread Safe: yes (checked with cargo xtask rt-check)
Test: cargo test -p prowave-dsp channel_eq -- --nocapture, preset_compat
```

## 5. Secrets & API Keys
No secrets. If you need signing cert for macOS, ask human. Never commit `.p12`, `.env`.

## 6. LLM-Specific Instructions

- **Copilot CLI / Antigravity:** Read this file and `ROADMAP.md` Section 1 before implementing. Run the mandatory checks after editing. Keep diffs focused; one crate per change.
- **Claude Code:** You have plan mode. Always read `roadmap.md` Section 1 before implementing. Always run `cargo xtask check` after editing 2 files. Keep diffs <300 lines. One crate per PR.
- **For Cursor / Copilot:** Use `@codebase` to find `AudioGraph`. Do not invent JUCE classes. Use `fundsp`, `symphonia`, `nih-plug` crates.
- **For Codex:** Keep diffs <300 lines. One crate per PR. Use `prowave-` prefix always.

## 7. Definition of Done for an Agent Task
1. Code compiles for `x86_64-apple-darwin`, `x86_64-pc-windows-msvc`, `x86_64-unknown-linux-gnu`
2. No new clippy warnings
3. Unit test + 1 integration test (e.g., process 1 second of silence, check no NaN/Inf) + preset compat test if applicable
4. Documentation comment on public API explaining .logicx equivalent
5. Update `roadmap.md` checkbox if phase task completed

## 8. Emergency Stop
If plugin sandbox crashes >3 times on scan, the plugin-host owner must quarantine the plugin and log to `quarantine.json` - never infinite loop scan. If audio thread xrun >10 times per minute, file an issue.

## 9. Anti-Drive-Wear Rules (Mandatory)

These rules protect the NVMe SSD and the 6.9 GB `/tmp` tmpfs. They are mandatory for every agent
(Claude Code, OpenCode, Copilot CLI, or any sub-agent) working in this repository.

1. **Pre-Flight `/tmp` & Swap Guard:** Before running build/test commands, check `df -h /tmp`. Whenever `/tmp` exceeds 50% usage (`< 3.5 GB` free on the 6.9 GB `tmpfs`), delete stale `/tmp/douri-*`, `/tmp/cargo-target`, `/tmp/rust*`, and `/tmp/cc*` scratch directories first (preserving X11/Wayland sockets).
2. **Never Cold-Build Dependencies in `/tmp`:** Never point `CARGO_TARGET_DIR` to an empty `/tmp` folder—compiling ~300 crates from scratch exhausts the 6.9 GB `tmpfs`, spills gigabytes into swap, and thrashes the NVMe drive. Always reuse the existing on-disk `target/` cache.
3. **Never Wipe Incremental Cache:** Never run `cargo clean` and never delete `douri/target`. Keep `nodatacow` (`chattr +C`) on `target/`.
4. **No Debug Symbols or Incremental Query Thrash:** Keep `debug = 0` and `incremental = false` in `~/.cargo/config.toml` (`[profile.dev]` and `[profile.test]`) and run Cargo with `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2`.
5. **Prefer `cargo check` Over `cargo test` Loops:** Use `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 cargo check --workspace --lib` (which skips LLVM codegen and binary linking) for routine verification. Only link/run a single targeted `cargo test` binary once all edits are complete—never loop on `cargo test` after small tweaks, and never run `cargo xtask check`, `cargo xtask website-shots`, or `cargo build --release`.

---
> TL;DR for agents: You are building Dōri, a pure-Rust DAW for music production (not a rigid 1:1 clone). Audio thread is real-time, no alloc. UI is egui + wgpu. Everything is Rust. If you allocate on audio thread, you break music. Check roadmap.md Section 1 for feature scope.
