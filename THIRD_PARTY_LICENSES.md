# Third-Party Licenses & Attributions

Dōri builds upon and incorporates open-source software, artwork, and resources under free and open-source licenses.

---

## 1. Upstream Architecture & DAW Core
- **Project**: Pro-Wave ([fabox-os/Pro-Wave](https://github.com/fabox-os/Pro-Wave))
- **Authors**: Pro-Wave contributors
- **License**: GNU General Public License v3.0 or later (GPL-3.0-or-later)
- **Description**: Real-time lock-free audio engine, egui user interface, mixer, and DSP effects. Includes adaptations of Eddy region looping, Chartroom command search, and Tidegauge K-System metering by Fabio and the Pro-Wave contributors.
- **Loop metadata**: The streaming parser extends the existing Pro-Wave CAF reader. The upstream `apple-loops-tags` branch was also consulted.

- **Project**: unsampled-piano ([mgth/unsampled-piano](https://github.com/mgth/unsampled-piano))
- **Authors**: Mathieu GRENET
- **License**: GNU General Public License v3.0 or later (GPL-3.0-or-later)
- **Description**: Zero-dependency physical-modeling piano engine (`piano-core`, commit `a592fbc`) adapted as `crates/prowave-piano` with plugin, host, analysis and render layers trimmed, and a fixed-block multi-microphone adapter in `crates/prowave-engine/src/physical_piano.rs` and the Physical Piano instrument in `crates/prowave-app/src/studio_ui.rs`.

- **Project**: Echoes Pro Studio ([bramble-apps/echoes-pro-studio](https://github.com/bramble-apps/echoes-pro-studio))
- **Authors**: Bramble Office
- **License**: GNU General Public License v3.0 (GPL-3.0)
- **Description**: Plug-in Manager hiding/filtering, runtime Lilv bindings (`lv2_abi.rs`), project-bundle parameter curves (`logicmap.rs`), dual-bus Stomp Board routing and pedal/amp voicings (`split_routing.rs`, `guitar_board.rs`, `fx.rs`). The 19 passive RC tonestack component values and bilinear-transform coefficients are Dōri's original implementation, master-bus tonal analysis (`master_assist.rs`), gesture-targeted automation, audio take folders, Hydrogen pattern columns, native bundle writeback (`bundle_edit.rs`), Musical Typing Keys/Pads mode (`musical_typing.rs`), the chord lane and Live Loops grid, Studio instrument controls (`studio_instrument.rs`, `studio_ui.rs`, `studio_playback.rs`), and linked AAF export. The format adapters use `lg-core` from pinned source with its embedded project templates disabled.
- **Studio instruments and sample packs**: The real-time instrument adapter uses `lg-synth`, `lg-dsp`, and `lg-sounds` from revision [`55d5f86d`](https://github.com/bramble-apps/echoes-pro-studio/tree/55d5f86d6c2c4f797e05e252fdf323df81599dd4), including the synth models, SFZ maps, and saved Alchemist parameter and route mapping. The pack importer uses `lg-core` filename tagging; the downloader adapts the upstream split-archive installation.
- **Loop and OSC references**: The same revision's AIFF loop fields and OSC transport/mixer workflow were consulted for Dōri's streaming reader and control surface.
- **Optional recording data**: No recordings are distributed in the Dōri binary. The optional release archive retains the [source credits, conversion notes, and sample licenses](https://github.com/bramble-apps/echoes-pro-studio/blob/55d5f86d6c2c4f797e05e252fdf323df81599dd4/crates/lg-sounds/LICENSES.md). In particular, Alexander Holm's Salamander Grand Piano V3 is CC BY 3.0, the VS Chamber Orchestra 2 Community Edition recordings are CC0 1.0, and Karoryfer Samples' Fashionbass is CC0 1.0.

- **Project**: NAM A2 Engine & Binary Loader ([tone-3000/nam-a2-engine](https://github.com/tone-3000/nam-a2-engine), [tone-3000/nam-binary-loader](https://github.com/tone-3000/nam-binary-loader))
- **Authors**: TONE3000
- **License**: MIT License
- **Description**: A2-Lite / A2-Full WaveNet architecture specification and `.namb` binary container format with IEEE 802.3 CRC32 verification, reimplemented in pure Rust (`nam_a2.rs`, `nam_files.rs`).

- **Project**: OpenWurli ([hal0zer0/openwurli](https://github.com/hal0zer0/openwurli))
- **Authors**: OpenWurli contributors
- **License**: GNU General Public License v3.0 (GPL-3.0)
- **Description**: Electric Piano reed, hammer, electrostatic pickup and speaker model, ported to the allocation-free engine in `epiano.rs` with Mechanics noise, deterministic per-key spread and low-note velocity bend.

- **Project**: Yuri's Version ([yuribeats/prowave](https://github.com/yuribeats/prowave))
- **Authors**: Yuri Beats contributors
- **License**: GNU General Public License v3.0 or later (GPL-3.0-or-later)
- **Description**: Arranging tools (marquee selection, snap grid, option-drag), crash recovery, and 808 bass synthesizer.

- **Project**: Soundcraft ([storytold/soundcraft](https://github.com/storytold/soundcraft))
- **Authors**: storytold contributors
- **License**: MIT License / Apache License 2.0
- **Description**: Offline mixdown architecture, TPDF dither generator, ITU-R BS.1770 / EBU R128 metering, General MIDI synthesized drum voices, and subtractive synthesizer preset DSP mappings.

- **Project**: Ardour ([Ardour](https://github.com/Ardour/ardour))
- **Authors**: Ardour contributors
- **License**: GNU General Public License v2.0 or later (GPL-2.0-or-later)
- **Description**: Hardware MIDI patch definition library (.midnam) and Scala microtonal tuning references. The OSC address conventions and generic MIDI surface banking/feedback were also consulted; Dōri implements its own transport and device-profile code.

- **Project**: Tagged Loops Scripts ([geoffmyers/apple-loops-scripts](https://github.com/geoffmyers/apple-loops-scripts/tree/d5336bd0c34c3421c6f25b9f9f409fc609879e55))
- **Authors**: Geoff Myers and contributors
- **License**: GNU General Public License v3.0 (GPL-3.0)
- **Description**: The CAF UUID metadata, key/value encodings, and AIFF metadata notes served as format references. Dōri does not ship the Python tools.

- **Project**: libsndfile ([libsndfile/libsndfile](https://github.com/libsndfile/libsndfile))
- **License**: GNU Lesser General Public License v2.1 or later (LGPL-2.1-or-later)
- **Description**: Reference for the legacy AIFF `basc` field layout only. The Rust reader does not link or copy libsndfile code.

- **Project**: Transit ([transit-audio/transit](https://github.com/transit-audio/transit))
- **Authors**: Transit audio contributors
- **License**: MIT License OR Apache License 2.0
- **Description**: Protocol-level Windows ASIO and low-latency WASAPI backend abstractions, PipeWire library loader discovery, crash-safe privacy-redacted diagnostics reporting (`--report`), loopback round-trip latency calibrator, physical modeling Modal Voice synth, and soft-knee dynamics Compressor.

- **Project**: LMMS ([LMMS/lmms](https://github.com/LMMS/lmms))
- **Authors**: Tobias Doerffel, Andreas Brandmaier, and LMMS developers
- **License**: GNU General Public License v2.0 or later (GPL-2.0-or-later)
- **Description**: TripleOscillator (TriOsc) 3-oscillator synth architecture, BitInvader-inspired WaveDraw customizable single-cycle wavetable synth, Peak Follower & LFO modulators, and CC-0 / Public Domain single-cycle geometric waveforms (`shapes/`).

- **Project**: OpenUtau ([stakira/OpenUtau](https://github.com/stakira/OpenUtau))
- **Copyright**: (c) 2014 StAkira / OpenUtau contributors
- **License**: [MIT License](https://github.com/stakira/OpenUtau/blob/master/LICENSE.txt)

- **Project**: Cadencii ([cadencii/cadencii](https://github.com/cadencii/cadencii))
- **Authors**: kbinani and Cadencii contributors
- **License**: GNU General Public License v3.0 (GPL-3.0)
- **Description**: Reference for sample voicebank `UtauVoiceDB` `oto.ini` / `prefix.map` parsing, 13-arg resampler CLI, RLE pitch encoding, vibrato handles, and overlap stitching in Aria.
- **Description**: Reference for Aria's voicebank metadata, subbank alias mapping, and background phrase rendering.

---

## 2. Icon & Graphic Assets
- **Project**: Phosphor Icons ([phosphoricons.com](https://phosphoricons.com))
- **Library**: `phosphor-egui`
- **Copyright**: (c) Helena Zhang & Tobias Fried
- **License**: MIT License
- **Description**: Clean vector iconography used throughout Dōri's menus, headers, toolbars, and studio controls.

- **Project**: audio-ui ([ouestlabs/audio-ui](https://github.com/ouestlabs/audio-ui))
- **Copyright**: (c) 2025 Ouest Labs
- **License**: MIT License
- **Description**: Reference implementations for IEC VU/PPM meter ballistics, 45-degree Mid/Side stereo goniometer, interactive ADSR breakpoint envelope, and velocity-metered drum pad feedback.

- **Project**: Eclipsa Studio ([google/eclipsa-studio](https://github.com/google/eclipsa-studio))
- **Copyright**: (c) Google LLC
- **License**: Apache License 2.0
- **Description**: Eclipsa Audio / IAMF 7.1.2 & 7.1.4 spatial audio architecture, OAR monitoring layouts, and binaural spatialization reference.

- **Project**: GenerativeMIDI ([joshband/GenerativeMIDI](https://github.com/joshband/GenerativeMIDI))
- **Copyright**: (c) 2025 GenerativeMIDI Contributors
- **License**: MIT License
- **Description**: Euclidean rhythm distribution, swing, ratchet, and LFO modulation engines ported for Dōri's Session Players.

- **Project**: AccoMontage2 ([billyblu2000/accomontage2](https://github.com/billyblu2000/accomontage2))
- **Copyright**: (c) 2021 Billy Yi
- **License**: MIT License
- **Description**: Chord voicing and accompaniment style taxonomy for Keyboard Session Players.

- **Project**: Marbble ([JackMechem/marbble](https://github.com/JackMechem/marbble))
- **Copyright**: (c) 2026 Jack Mechem
- **License**: MIT License
- **Description**: Real-time built-in effects (`crates/marbble-dsp`), plug-in delay compensation (PDC), vintage/modern synthesizers, sampler DSP, and instrument/effect UI panels.

- **Project**: Demucs ([facebookresearch/demucs](https://github.com/facebookresearch/demucs))
- **Copyright**: (c) Meta Platforms, Inc. and affiliates
- **License**: MIT License
- **Description**: Reference for the four-stem output order accepted by the waveform adapter. Dōri does not ship model weights.

- **Project**: PitchNet ([SessionLoops/PitchNet](https://github.com/SessionLoops/PitchNet))
- **Copyright**: (c) 2026 Session Loops and HachiTune contributors
- **License**: GNU Affero General Public License v3.0 (AGPLv3)
- **Description**: External VST3 / standalone vocal pitch editor integration in Dōri's Audio Track Editor (`pitch_editor.rs`).

- **Project**: aubio ([aubio/aubio](https://github.com/aubio/aubio))
- **Copyright**: (c) Paul Brossier and contributors
- **License**: GNU General Public License v3.0 (GPLv3)
- **Description**: Fast YIN pitch estimation (`pitchyinfast`) and spectral-flux onset detection (`onset`) ported to Rust (`crates/prowave-engine/src/audio_cleanup.rs`).

- **Project**: Audacity ([audacity/audacity](https://github.com/audacity/audacity))
- **Copyright**: (c) Audacity Team and contributors
- **License**: GNU General Public License v2.0 / v3.0 (GPLv2/v3)
- **Description**: DC offset removal, click removal, and spectral noise reduction DSP ported to Rust (`crates/prowave-engine/src/audio_cleanup.rs`).

- **Artwork**: Dōri 3D Studio App Icon & Custom Artwork
- **Creator**: triadwoozie
- **Description**: Blender-rendered high-resolution application icon and 3D studio visual assets.

---

## 3. Rust Ecosystem Dependencies
Dōri utilizes various open-source Rust crates including `egui`, `eframe`, `cpal`, `wgpu`, `serde`, `zip`, `ureq`, `rustls`, `ring`, `tract-onnx`, `rustysynth`, `nih_plug`, and `vst3-sys`. Each library is governed by its respective open-source license (MIT, Apache-2.0, BSD, MPL-2.0, ISC, or GPL-3.0). Full license terms for each crate are distributed with their source distributions on crates.io.

## 4. Editorial, sampler, and audio processing references

| Project | License | Use in Dōri |
| --- | --- | --- |
| [OpenTimelineIO](https://github.com/AcademySoftwareFoundation/OpenTimelineIO) | Apache-2.0 | Public interchange schema; the reader and writer are original Rust implementations. |
| [Symphonia](https://github.com/pdeljanov/Symphonia) | MPL-2.0 | Matroska demuxing and audio decoding via the Rust dependency. |
| [ConvertWithMoss](https://github.com/git-moss/ConvertWithMoss) | LGPL-3.0 | Format tables for AKP, PGM, and GIG; no source code copied. |
| [Tract](https://github.com/sonos/tract) | MIT OR Apache-2.0 | Background ONNX inference. Models are obtained separately. |
| [NIH-plug fork](https://github.com/yuribeats/nih-plug) and [vst3-sys](https://github.com/robbert-vdh/vst3-sys) | ISC; GPL-3.0 | Rust host ABI dependencies for Philosopher's Stone. |
| [K-Meter](https://github.com/mzuther/K-Meter) | GPL-3.0 | Reference for the K-System scale modes and meter response. |
| [eq1979](https://github.com/D4p0up/eq1979) and [Pult-EQ](https://github.com/consint/Pult-EQ) | GPL-3.0 | References for vintage and passive EQ curves. |
| [BYOD](https://github.com/Chowdhury-DSP/BYOD) and [Chow Tape Model](https://github.com/jatinchowdhury18/AnalogTapeModel) | GPL-3.0 | Circuit and hysteresis references; the fixed-size diode and tape stages are original Rust implementations. |
| [AWE32Emu](https://github.com/turican0/AWE32Emu) | Format notes | Public E-Mu format notes used to cross-check the `.sbk` bank layout; no source code copied. |
| [rustysynth](https://github.com/sinshu/rustysynth) | MIT | Pure Rust SoundFont synthesizer used for `.sf2` playback. |
