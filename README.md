<p align="center"><img src="docs/logo.png" alt="Dōri logo" width="220"></p>

<h1 align="center">Dōri</h1>

<p align="center"><b>A pure-Rust digital audio workstation for Linux and Windows.</b></p>

<p align="center">Sample-accurate transport, MIDI and audio editing, a Piano Roll, a 64-bit Mixer with real-time DSP effects and automation, and a lock-free audio engine — rendered with <code>egui</code> (<code>wgpu</code>/Vulkan) and played through <code>cpal</code> (PipeWire/ALSA, WASAPI/ASIO, CoreAudio), without Electron or JUCE.</p>

<p align="center"><i>Named after the Japanese <b>dōri</b> (道理)</i></p>

<p align="center">
  <a href="https://github.com/triadwoozie/douri/releases/latest">
    <img src="https://img.shields.io/badge/Download-Latest%20Release-1269cc?style=for-the-badge&logo=github&logoColor=white" alt="Download Latest Release">
  </a>
</p>

<p align="center">
  <a href="docs/README.md">User Guide</a> •
  <a href="#features">Features</a> •
  <a href="#quick-start">Quick Start</a> •
  <a href="#sound-libraries">Sound Libraries</a> •
  <a href="#architecture">Architecture</a> •
  <a href="ROADMAP.md">Roadmap</a> •
  <a href="docs/RELEASING.md">Releasing</a> •
  <a href="AGENTS.md">Contributing</a> •
  <a href="#credits--license">Credits & License</a>
</p>

![Dōri: Tracks area with MIDI and audio regions, the Library, inspector and Mixer](docs/screenshots/tracks-and-mixer.webp)

<table>
  <tr>
    <td><img src="docs/screenshots/piano-roll.webp" alt="Piano Roll editing with Time Quantize, Scale Quantize and velocity lane"></td>
    <td><img src="docs/screenshots/playback.webp" alt="Playback with live channel meters in the Mixer"></td>
  </tr>
  <tr>
    <td align="center">Piano Roll with quantize and velocity lane</td>
    <td align="center">Playback with live channel meters</td>
  </tr>
</table>

## Status

Counted directly from source (`menus::enabled` and `ROADMAP.md`). Run `cargo xtask status` to regenerate.

<!-- status:start (made by `cargo xtask status`) -->
<div align="center">

![Dōri status: menu entries and roadmap items, done and to do](docs/status.svg)

| | Done | Started | Total | Done % |
| --- | ---: | ---: | ---: | ---: |
| Menu entries | 254 | 0 | 356 | 71.35% |
| Roadmap items | 24 | 6 | 40 | 60.00% |

</div>
<!-- status:end -->

> **Note:** Dōri is alpha software (`v0.1.0-alpha.16`). Keep backups of your `.douri` projects while the format evolves.

## Features

- **Lock-Free Audio Engine:** Allocation-free callbacks checked with `assert_no_alloc`, a 64-bit summing bus, sample-accurate PDC, PipeWire/JACK diagnostics, Windows ASIO and WASAPI, and loopback latency calibration.
- **Arranging & Editing:** Multi-track arranger (Audio, Instrument, Drummer, Pattern, Aux, VCA, Folder, External MIDI), Marquee selection, gap-free snap grid, Option/Alt-drag duplication, Take Folders with audio take comping, Global Chord Track with Session Players, Per-Note PSOLA Pitch Editor, and autosave crash recovery.
- **MIDI & Scoring:** Piano Roll (swing/scale quantize, velocity/CC lanes, per-note pitch glide and slide expression), Step Sequencer, Event List, MIDI FX chain (including sandboxed Rhai **Scripter**), and Score Editor with MusicXML, LilyPond and ASCII guitar-tab export.
- **Built-In Instruments:** Transient-Slicing Sampler (`Pads` / `Slices` / `Instrument` with interactive ADSR), Alchemist (`Philosopher's Stone` standalone and CLAP/VST3 editions), Sculptor, Retro Synth, studio synths with optional sound packs, Modal Voice, TripleOscillator (`TriOsc`), WaveDraw wavetable synth, 808 Bass, Subtractive Synth, Electric Piano, Tonewheel Organ, velocity-metered Drum Machine, and `.exs`/`.sfz`/`.sf2` playback.
- **Multisample Import:** `.sf2` SoundFonts, E-Mu banks in supported SoundFont layouts, Akai `.akp`/`.pgm`/`.xpm` programs, and PCM `.gig` keygroups import into the Sampler with loop and key/velocity splits preserved on bundle save.
- **DSP Effects, Stem Splitter & Spatial Audio:** Multi-model Compressor with a four-band mode, Pult EQ, 8-Band Channel EQ with vintage and passive curves and dynamic bands with bus sidechain, Convolution Reverb, Lemon Studio Dynamics, Bode Frequency Shifter, Auto-Pan, local AI **Stem Splitter** (background ONNX four-stem separation), **Eclipsa Audio (7.1.2 / 7.1.4 IAMF)** Spatial Renderer, 5.1/7.1 surround monitoring with X/Y panning, and **MultiMeter** (ITU-R BS.1770-4 LUFS, K-12/K-14/K-20 scales, 4× True Peak, 45° goniometer, IEC VU/PPM ballistics).
- **Mixing, Bounce & Interop:** 64-bit mixer with automation (`Read`/`Touch`/`Latch`/`Write`), offline bounce up to `500×` real-time with TPDF dithering, stem export, OpenTimelineIO (`.otio`) marker interchange, Matroska (`.mka`/`.mkv`) audio import, Apple Loop tag reading, and `.logicx`/`.band`/`.h2song`/`.mid` import.
- **Editorial Sync:** Alloy timeline bridge with frame-locked transport sync and incremental marker/cut snapshots, shown in the Dōri application menu.
- **Accessibility:** AccessKit exposes transport buttons, mixer faders, pan and send knobs, and hardware controls with accessible names, roles, and numeric increment/decrement actions to screen readers on Linux (AT-SPI) and Windows (UI Automation).
- **Plugins, UI & Automation:** CLAP/VST3/LADSPA/AU hosting with native X11/XWayland windows, Vulkan (`wgpu`) Liquid Glass UI, Command Palette, OSC Learn and external controller support, Modulation Matrix drawer, offline User Manual, and built-in MCP server (`127.0.0.1:38420` / `--mcp-stdio`) with full transport, mixer, spatial, stem-splitter, and modulation tools.

## Quick Start

### Prerequisites (Linux)

```bash
# Debian / Ubuntu / Pop!_OS / Linux Mint:
sudo apt-get update && sudo apt-get install -y pkg-config libasound2-dev libxkbcommon-dev libwayland-dev

# Fedora / Nobara / RHEL:
sudo dnf install -y pkgconf-pkg-config alsa-lib-devel libxkbcommon-devel wayland-devel

# Arch Linux / Manjaro:
sudo pacman -S --needed pkgconf alsa-lib libxkbcommon wayland
```

### Build & Run from Source

```bash
git clone https://github.com/triadwoozie/douri.git
cd douri

# Run Dōri in release mode
cargo run --release --bin douri

# Open a project or audio file directly
cargo run --release --bin douri -- my_project.douri
```

### Desktop Integration (Linux) & Verification

```bash
cargo build --release --bin douri
./dist/linux/install.sh          # install to ~/.local (--uninstall to remove)

cargo xtask check                # fmt, clippy, workspace tests, and rt-check
```

### Website screenshots

On Linux, install Xvfb and a software OpenGL driver (such as Mesa). If Xvfb is not on `PATH`, set `DOURI_XVFB` to its executable path.

```bash
cargo xtask website-shots
cargo xtask website-shots --project ~/Downloads/Untitled.douri \
    --only hero,alchemist,mixer --out .local/verify/website-shots/preview --scale 1 --webp
```

The default run writes 14 PNGs at 2× scale to `.local/verify/website-shots/`. It opens a temporary copy of `/home/triadwoozie/Downloads/untitled.douri` (also accepting `Untitled.douri`) and uses a generated studio session if that file is absent. Specialist shots use generated or augmented sessions. Playback and meters are rendered offline, the stems use signals from the generated source mix, and Alloy Sync is shown disconnected.

Use `cargo xtask website-shots --help` for shot IDs. `--scale 1` halves the pixel dimensions, and `--webp` adds lossless WebP copies beside the PNGs.

## Sound Libraries

- **SoundFonts (`.sf2`):** Drop `.sf2` files into `~/.local/share/soundfonts/` or load via **Inspector > SoundFont > Load SoundFont…**.
- **EXS & SFZ:** Select **Sampler** in the track Inspector and choose **Load SFZ Instrument…** or **Load EXS Instrument…**.
- **Impulse Responses:** Open **Convolution Reverb** and choose **Load Impulse Response File…** (`.wav`, `.aiff`, `.flac`).

## Architecture

| Crate | Purpose |
| --- | --- |
| [`crates/prowave-piano`](crates/prowave-piano) | Zero-dependency physical-modeling piano engine (adapted from `mgth/unsampled-piano`) |
| [`crates/prowave-engine`](crates/prowave-engine) | Lock-free audio engine, 64-bit mixer, offline bounce, EBU R128 / K-System metering, synths, DSP, `cpal` output |
| [`crates/prowave-app`](crates/prowave-app) | `egui` desktop UI, Piano Roll, Mixer, MultiMeter, Stem Splitter, OpenTimelineIO & Alloy sync, MCP server |
| [`crates/prowave-project`](crates/prowave-project) | `.douri` zip project serializer with `.prowave` compatibility |
| [`crates/prowave-plugin-host`](crates/prowave-plugin-host) | In-process and out-of-process CLAP, VST3, LADSPA, and AU hosting |
| [`crates/prowave-logicx-import`](crates/prowave-logicx-import) | `.logicx` project bundle importer |
| [`crates/prowave-garageband-import`](crates/prowave-garageband-import) | `.band` project bundle importer |
| [`crates/prowave-exs`](crates/prowave-exs) | `.exs` multisample instrument parser |
| [`crates/prowave-sfz`](crates/prowave-sfz) | `.sfz` instrument format reader |
| [`crates/douri-philosophers-stone-plugin`](crates/douri-philosophers-stone-plugin) | Philosopher's Stone: standalone and CLAP/VST3 editions of Alchemist |
| [`crates/douri-installer`](crates/douri-installer) | Guided desktop installer packaging |
| [`xtask`](xtask) | `cargo xtask check`, `rt-check`, `status`, `website-shots`, `package-installers`, `package-rpm`, `package-philosophers-stone` |

## Credits & Acknowledgments

Dōri is built on the work of the open-source community. Thank you to:

- **Pro Wave** and its contributors, for the upstream DAW architecture this project grew from.
- **Dicky Jiang** — *DAW UI Design* (CC BY 4.0), the flat-bevel rotary knob styling used across Dōri's hardware-inspired controls.
- **g200kg** and the *webaudio-controls* contributors (Apache-2.0), for the hardware control ergonomics — rotary, slider and keyboard — that inform the knob and fader behaviour.
- **OpenWurli** (GPL-3.0) for its classic reed electric-piano reed, hammer, pickup and speaker model, which the Electric Piano instrument ports for Dōri's allocation-free engine.
- **mgth/unsampled-piano** (GPL-3.0-or-later, Copyright Mathieu GRENET) for the physical-modeling piano engine backing the **Physical Piano** instrument (`crates/prowave-piano`, with a multi-microphone adapter in `crates/prowave-engine/src/physical_piano.rs`).
- **faderframe** (MIT / Apache-2.0) for the virtual-mic XY pad interaction patterns behind the Amp Designer.
- **DAWproject** — the public `.dawproject` exchange-format specification (MIT), which Dōri reads and writes without any of its code.
- The **community contributors** whose reports and patches shaped the interface, including `Reaper10` and `setanarut`.

See the full attribution list below for the complete inventory.

## Credits & License

Copyright (C) 2026 Dōri contributors. Original work Copyright (C) 2026 Pro-Wave contributors.

Dōri is free software licensed under the **GNU General Public License v3.0 or later** (**GPL-3.0-or-later**). Per **Section 5 of GPLv3**, Dōri attributes and builds upon:

- **[fabox-os/Pro-Wave](https://github.com/fabox-os/Pro-Wave)** (GPL-3.0-or-later): Upstream DAW architecture, lock-free engine, egui UI, DSP effects, and the Eddy, Chartroom, and Tidegauge contributions adapted for region loops, Command Finder, and MultiMeter.
- **[bramble-apps/echoes-pro-studio](https://github.com/bramble-apps/echoes-pro-studio)** (GPL-3.0, Bramble Office): Plug-in Manager hiding/filtering, `.logicx`/`.band` parameter conversion curves (`logicmap.rs`) and native bundle writeback (`bundle_edit.rs`), dual-bus Stomp Board routing and pedal/amp voicings (`split_routing.rs`, `guitar_board.rs`, `fx.rs`), Musical Typing Keys/Pads mode (`musical_typing.rs`), studio instruments and controls (`studio_instrument.rs`, `studio_ui.rs`, `studio_playback.rs`), mastering analysis, chord and live-loop tools, Hydrogen pattern columns, and linked AAF export.
- **[tone-3000/nam-a2-engine](https://github.com/tone-3000/nam-a2-engine)** & **[tone-3000/nam-binary-loader](https://github.com/tone-3000/nam-binary-loader)** (MIT): A2-Lite / A2-Full WaveNet architecture and `.namb` binary format specification, reimplemented in pure Rust (`nam_a2.rs`, `nam_files.rs`).
- **[hal0zer0/openwurli](https://github.com/hal0zer0/openwurli)** (GPL-3.0): Electric Piano reed, hammer, electrostatic pickup and speaker model, ported for the allocation-free engine (`epiano.rs`).
- **[mgth/unsampled-piano](https://github.com/mgth/unsampled-piano)** (GPL-3.0-or-later, Copyright Mathieu GRENET): Physics-based piano model (`piano-core`, commit `a592fbc`) adapted as the zero-dependency `crates/prowave-piano` engine and the Physical Piano instrument (`physical_piano.rs`).
- **[transit-audio/transit](https://github.com/transit-audio/transit)** (MIT / Apache-2.0): Windows ASIO/WASAPI backends, PipeWire discovery, privacy-redacted diagnostics, latency calibrator, Modal Voice, and Compressor.
- **[LMMS/lmms](https://github.com/LMMS/lmms)** (GPL-2.0-or-later): TripleOscillator (`TriOsc`), WaveDraw wavetable synth, Peak Follower & LFO modulators, and CC-0 waveforms (`shapes/`).
- **[yuribeats/prowave](https://github.com/yuribeats/prowave)** (GPL-3.0-or-later): Arranging tools (Marquee, snap grid, Option-drag), crash recovery, and 808 Bass synth.
- **[storytold/soundcraft](https://github.com/storytold/soundcraft)** (MIT / Apache-2.0): Offline mixdown architecture, TPDF dither, ITU-R BS.1770 / EBU R128 metering, frequency shifter, audio-callback health telemetry and stopped-device meter watchdog, and MCP batch validation.
- **[Ardour](https://github.com/Ardour/ardour)** (GPL-2.0-or-later): VST3/CLAP plugin hosting (`IPlugView`, X11/HWND embedding, plugin manager patterns), hardware MIDI patch definitions (`.midnam`), and Scala microtonal tuning references.
- **[DAW UI Design](https://www.figma.com/community/file/1240550915764011777/daw-ui-design)** (CC BY 4.0, Dicky Jiang): Flat-bevel vector rotary knob styling.
- **[webaudio-controls](https://github.com/g200kg/webaudio-controls)** (Apache-2.0, g200kg et al.): Hardware rotary, slider, and keyboard control ergonomics.
- **[ouestlabs/audio-ui](https://github.com/ouestlabs/audio-ui)** (MIT License, Ouest Labs): IEC VU/PPM meter ballistics, 45° Mid/Side stereo goniometer, interactive ADSR envelope, and velocity-metered pad styling.
- **[google/eclipsa-studio](https://github.com/google/eclipsa-studio)** (Apache-2.0, Google LLC): Eclipsa Audio / IAMF 7.1.2 & 7.1.4 spatial audio rendering, OAR monitoring, and binaural downmix architecture.
- **[joshband/GenerativeMIDI](https://github.com/joshband/GenerativeMIDI)** (MIT License): Euclidean rhythm, swing, ratchet, and LFO modulation engines for Session Players.
- **[billyblu2000/accomontage2](https://github.com/billyblu2000/accomontage2)** (MIT License, Billy Yi): Chord voicing and accompaniment taxonomy for Keyboard Session Players.
- **[Phosphor Icons](https://phosphoricons.com/)** (MIT License, Helena Zhang & Tobias Fried): Vector studio icons via `phosphor-egui`.
- **[JackMechem/marbble](https://github.com/JackMechem/marbble)** (MIT License, Copyright (c) 2026 Jack Mechem): 17 built-in DSP effects, plug-in delay compensation (PDC), six vintage/modern synthesizers (`Tre`, `Sei`, `Cinque`, `Uno`, `Sedici`, `Onda`), Marbble Sampler, denormal/NaN audio guards, and floating panel bridge.
- **[OpenUtau](https://github.com/stakira/OpenUtau)** (MIT License, Copyright (c) 2014 StAkira / OpenUtau contributors): Reference for Aria's voicebank formats, `.ustx` sequences, and background phrase rendering.
- **[cadencii/cadencii](https://github.com/cadencii/cadencii)** (GPL-3.0, kbinani): Reference for sample voicebank `UtauVoiceDB`, 13-arg resampler CLI, RLE pitch encoding, vibrato handles, and click-free wavtool stitching in Aria.
- **[SessionLoops/PitchNet](https://github.com/SessionLoops/PitchNet)** (AGPLv3, Session Loops & HachiTune contributors): External VST3 / standalone vocal pitch editor integration.
- **[aubio/aubio](https://github.com/aubio/aubio)** (GPL-3.0, Paul Brossier): Fast YIN pitch estimation and spectral-flux onset detection algorithms (`audio_cleanup.rs`).
- **[audacity/audacity](https://github.com/audacity/audacity)** (GPL-2.0/3.0, Audacity Team): DC offset removal, click removal, and spectral noise reduction DSP (`audio_cleanup.rs`).
- **[geoffmyers/apple-loops-scripts](https://github.com/geoffmyers/apple-loops-scripts)**: tagged loop CAF/AIFF chunk and metadata layout references (`apple_loops.rs`).
- **[AcademySoftwareFoundation/OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO)** (Apache-2.0): the public `.otio` interchange schema. The reader and writer in `otio.rs` are original Rust implementations.
- **[pdeljanov/Symphonia](https://github.com/pdeljanov/Symphonia)** (MPL-2.0): Matroska (`.mka`, `.mkv`) demuxing and audio decoding through the Rust dependency.
- **[git-moss/ConvertWithMoss](https://github.com/git-moss/ConvertWithMoss)** (LGPL-3.0): format tables for AKP, PGM, and GIG multisample programs (`sampler_akai.rs`, `sampler_gig.rs`). No source code copied.
- **[turican0/AWE32Emu](https://github.com/turican0/AWE32Emu)**: public format notes used to cross-check the E-Mu `.sbk` bank layout (`sampler_sbk.rs`).
- **[mzuther/K-Meter](https://github.com/mzuther/K-Meter)** (GPL-3.0): reference for the K-System scale modes and meter response in the MultiMeter.
- **[D4p0up/eq1979](https://github.com/D4p0up/eq1979)** and **[consint/Pult-EQ](https://github.com/consint/Pult-EQ)** (GPL-3.0): references for the vintage and passive EQ curves in the Channel EQ and Pult EQ.
- **[Chowdhury-DSP/BYOD](https://github.com/Chowdhury-DSP/BYOD)** and **[jatinchowdhury18/AnalogTapeModel](https://github.com/jatinchowdhury18/AnalogTapeModel)** (GPL-3.0): circuit and hysteresis references for the diode and tape stages in the Guitar Amp / Pedalboard (`guitar_saturation.rs`).
- **[sonos/tract](https://github.com/sonos/tract)** (MIT / Apache-2.0): the Rust ONNX runtime used for background stem separation (`stems_onnx.rs`). Models are obtained separately.
- **[yuribeats/nih-plug](https://github.com/yuribeats/nih-plug)** and **[robbert-vdh/vst3-sys](https://github.com/robbert-vdh/vst3-sys)** (ISC; GPL-3.0): Rust host ABI dependencies for the Philosopher's Stone standalone, CLAP, and VST3 plugin target.
- **[pichenettes/eurorack (Beads)](https://github.com/pichenettes/eurorack)** (MIT, Emilie Gillet): the granular texture effect is a Rust port of the Beads granular engine (`native_fx/texture/`). The module's hardware and panel designs are not used.
- **[rustysynth](https://github.com/sinshu/rustysynth)** (MIT): pure Rust SoundFont synthesizer used for `.sf2` playback (`soundfont.rs`).

See [`THIRD_PARTY_LICENSES.md`](THIRD_PARTY_LICENSES.md) for full attributions and [`LICENSE`](LICENSE) for complete license terms.

Dōri is an independent open-source project and is not affiliated with, sponsored by, or endorsed by Apple Inc. `.logicx`, `.band`, and `.exs` are referenced solely to describe file format compatibility.
