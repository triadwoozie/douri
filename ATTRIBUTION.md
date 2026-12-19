# Third-Party UI & DSP Attributions

Dōri is released under the GNU General Public License v3.0 or later (`GPL-3.0-or-later`).
We gratefully acknowledge the following open-source projects and design inspirations:

- **Pro-Wave** (`https://github.com/fabox-os/Pro-Wave`) — Upstream pure-Rust DAW foundation (`GPL-3.0-or-later`). Dōri also adapts Fabio and the Pro-Wave contributors' Eddy loop tool ([#257](https://github.com/fabox-os/Pro-Wave/pull/257)), Chartroom command search ([#269](https://github.com/fabox-os/Pro-Wave/pull/269)), and Tidegauge K-System metering ([#280](https://github.com/fabox-os/Pro-Wave/pull/280)).
- **Echoes Pro Studio** (`https://github.com/bramble-apps/echoes-pro-studio`) by **Bramble Office** — Plug-in Manager hiding/filtering, parameter conversion curves (`logicmap.rs`), native bundle writeback, automation and comping workflows, dual-bus Stomp Board and pedal/amp voicings (`guitar_board.rs`, `split_routing.rs`, `fx.rs`; the 19 passive RC tonestack component values and their bilinear-transform equations are original Dōri work), mastering analysis, studio instruments and sample packs, Musical Typing pads mode, chord track, live cells, Hydrogen pattern columns, and linked AAF export (`GPL-3.0-only`, reference `55d5f86d`).
- **tone-3000/nam-a2-engine** (`https://github.com/tone-3000/nam-a2-engine`) & **tone-3000/nam-binary-loader** (`https://github.com/tone-3000/nam-binary-loader`) — A2-Lite / A2-Full WaveNet architecture specification and `.namb` binary container format with CRC32 verification, reimplemented in pure Rust (`nam_a2.rs`, `nam_files.rs`, `MIT`, Copyright (c) 2026 TONE3000).
- **OpenWurli** (`https://github.com/hal0zer0/openwurli`) — Electric Piano reed, hammer, pickup and speaker model ported for the allocation-free engine (`GPL-3.0`).
- **unsampled-piano** (`https://github.com/mgth/unsampled-piano`) by **Mathieu GRENET** — Physics-based piano model (`piano-core`, commit `a592fbc`) adapted as the zero-dependency `crates/prowave-piano` engine and the Physical Piano instrument (`GPL-3.0-or-later`).
- **Yuri Beats** (`https://github.com/yuribeats/prowave`) — DAW UI and workflow contributions (`GPL-3.0-or-later`).
- **SoundCraft** (`https://github.com/storytold/soundcraft`) — Reference DSP, graphics backend guards, and RT-safe logging patterns (`MIT / Apache-2.0`).
- **Transit** (`https://github.com/derekmwright/transit`) — Reference PipeWire-JACK detection and localhost control protocol patterns (`MIT / Apache-2.0`).
- **DAW UI Design** (`https://www.figma.com/community/file/1240550915764011777/daw-ui-design`) by **Dicky Jiang** — Rotary knob and modern DAW control styling reference (`CC BY 4.0`).
- **webaudio-controls** (`https://github.com/g200kg/webaudio-controls`) by g200kg, Eiji Kitamura, Ryoya Kawai, and Keisuke Ai — Hardware rotary/slider/keyboard control ergonomics and inline parameter editing (`Apache-2.0`).
- **Phosphor Icons** (`https://phosphoricons.com`) by Helena Zhang & Tobias Fried (`MIT`).
- **OpenUtau** (`https://github.com/stakira/OpenUtau`) — Aria voicebank, `.ustx`, and phrase rendering reference (`MIT`, Copyright (c) 2014 StAkira / OpenUtau contributors).
- **Cadencii** (`https://github.com/cadencii/cadencii`) by **kbinani** — sample voicebank `UtauVoiceDB`, 13-arg resampler CLI, RLE pitch encoding, vibrato handles, and wavtool stitching reference (`GPL-3.0`).
- **OpenTimelineIO** (`https://github.com/AcademySoftwareFoundation/OpenTimelineIO`) — public interchange schema for `.otio` timeline import and export (`Apache-2.0`); the reader and writer are original Rust implementations.
- **Symphonia** (`https://github.com/pdeljanov/Symphonia`) — Matroska (`.mka`, `.mkv`) demuxing and audio decoding (`MPL-2.0`).
- **ConvertWithMoss** (`https://github.com/git-moss/ConvertWithMoss`) — format tables for AKP, PGM, and GIG multisample programs (`LGPL-3.0`); no source code copied.
- **AWE32Emu** (`https://github.com/turican0/AWE32Emu`) — public format notes used to cross-check the E-Mu `.sbk` bank layout.
- **K-Meter** (`https://github.com/mzuther/K-Meter`) — reference for the K-System scale modes and meter response (`GPL-3.0`).
- **eq1979** (`https://github.com/D4p0up/eq1979`) and **Pult-EQ** (`https://github.com/consint/Pult-EQ`) — references for the vintage and passive EQ curves (`GPL-3.0`).
- **BYOD** (`https://github.com/Chowdhury-DSP/BYOD`) and **Chow Tape Model** (`https://github.com/jatinchowdhury18/AnalogTapeModel`) — circuit and hysteresis references for the diode and tape stages (`GPL-3.0`); the fixed-size stages are original Rust implementations.
- **Tract** (`https://github.com/sonos/tract`) — Rust ONNX runtime for background stem separation (`MIT / Apache-2.0`); models are obtained separately.
- **nih-plug fork** (`https://github.com/yuribeats/nih-plug`) and **vst3-sys** (`https://github.com/robbert-vdh/vst3-sys`) — Rust host ABI dependencies for the Philosopher's Stone standalone, CLAP, and VST3 plugin target (`ISC`; `GPL-3.0`).
- **Beads** (`https://github.com/pichenettes/eurorack`) by **Emilie Gillet** — the granular texture effect is a Rust port of the Beads granular engine (`MIT`); the module's hardware and panel designs are not used.
- **rustysynth** (`https://github.com/sinshu/rustysynth`) — pure Rust SoundFont synthesizer used for `.sf2` playback (`MIT`).
