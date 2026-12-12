### Dōri v0.1.0-alpha.16

Welcome to Dōri (道理) v0.1.0-alpha.16, a pure-Rust cross-platform digital audio workstation.

**Alpha release:** Expect bugs and back up your projects before opening them in this version. Aria's vocal editing and synthesis are still experimental.

#### Downloads & Release Packages

| Platform / Format | File |
| --- | --- |
| Windows x86_64 (Guided Installer) | `Dori-Setup-0.1.0-alpha.16-x86_64.exe` |
| Windows x86_64 (Portable ZIP) | `Dori-0.1.0-alpha.16-win64-portable.zip` |
| Linux x86_64 (Standalone AppImage Installer) | `Dori-Setup-0.1.0-alpha.16-x86_64.AppImage` |
| Linux x86_64 (Portable Tarball) | `Dori-0.1.0-alpha.16-linux-x86_64-portable.tar.gz` |
| Fedora / RHEL / openSUSE (RPM) | `dori-0.1.0-alpha.16-1.x86_64.rpm` |
| Checksums | `SHA256SUMS.txt` |

> **Windows SmartScreen notice:** `Dori-Setup.exe` and `douri.exe` are not Authenticode-signed. Both include publisher metadata and an `asInvoker` manifest. If Windows displays "Windows protected your PC", verify the download against `SHA256SUMS.txt` before choosing **More info** > **Run anyway**. See `docs/WINDOWS_SIGNING_AND_TESTING.md`.

## What's new in 0.1.0-alpha.16

### Editorial interchange and sync

- **OpenTimelineIO:** Import and export `.otio` files. Editorial cuts arrive as arrangement markers with their names, timecodes, and colors preserved.
- **Alloy sync:** The timeline bridge gained timeline-protocol v1 snapshots and incremental marker deltas alongside its legacy transport. Sync controls live in the Dōri application menu.
- **Matroska:** `.mka` audio files and the audio tracks inside `.mkv` containers preview, import, and stream.

### Instruments and sampling

- **Multisample import:** `.sf2` SoundFonts, E-Mu banks in supported SoundFont layouts, Akai `.akp`, `.pgm`, and `.xpm` programs, and PCM `.gig` keygroups import into the Sampler. Loop points and key/velocity splits survive bundle save.
- **Philosopher's Stone:** Standalone app plus CLAP and VST3 editions of the Alchemist synthesizer.
- **Studio synths:** New studio instruments with optional sound packs, joining the existing synth lineup.

### Expression and analysis

- **Piano Roll expression:** Per-note pitch glide and slide curves apply to Alchemist, Sculptor, and hosted CLAP plugins. Expression covers Piano Roll editing and playback.
- **Background analysis:** Local ONNX four-stem waveform separation runs on background workers. Trimmed-region pitch and drum-transient MIDI conversion use native analysis.

### Mixing and DSP

- **Surround:** 5.1 and 7.1 monitoring with strip and output X/Y panning, stereo fold-down, and a headphone mode. Inserts and sends run in stereo before placement.
- **Channel EQ:** Vintage and passive EQ curves, dynamic bands with a bus sidechain, and K-12/K-14/K-20 metering scale modes in MultiMeter.
- **Compressor:** A four-band compressor mode, plus optional diode clipping and tape saturation stages in the Guitar Amp / Pedalboard.

### Workflow

- **Comping and bundles:** Audio take comping and native bundle save.
- **Composition:** Global Chord Track with Session Players drives the arrangement.
- **Import and control:** Apple Loop import reads CAF and AIFF loop tags with beat-aware placement. OSC Learn and external controller support arrived, with banked JSON/TOML MIDI profiles.
- **Floating editors:** Synth and FX windows open sized to their content, with no scrolling on standard desktop viewports, and stay clamped on small windows. Musical Typing keeps keyboard focus across window switches.
- **Manual:** The User Manual moved to a two-pane layout with an offline viewer.

Licensed under the GNU General Public License v3 or later.
