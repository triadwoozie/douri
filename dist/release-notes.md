### Dōri v0.1.0-alpha.17

Welcome to Dōri (道理) v0.1.0-alpha.17, a pure-Rust cross-platform digital audio workstation.

**Alpha release:** Expect bugs and back up your projects before opening them in this version. Aria's vocal editing and synthesis are still experimental.

#### Downloads & Release Packages

| Platform / Format | File |
| --- | --- |
| Windows x86_64 (Guided Installer) | `Dori-Setup-0.1.0-alpha.17-x86_64.exe` |
| Windows x86_64 (Portable ZIP) | `Dori-0.1.0-alpha.17-win64-portable.zip` |
| Linux x86_64 (Standalone AppImage) | `Dōri-0.1.0-alpha.17-x86_64.AppImage` |
| Linux x86_64 (Portable AppImage) | `Dōri-0.1.0-alpha.17-portable-x86_64.AppImage` |
| Linux x86_64 (Standalone AppImage Installer) | `Dori-Setup-0.1.0-alpha.17-x86_64.AppImage` |
| Linux x86_64 (Portable Tarball) | `Dori-0.1.0-alpha.17-linux-x86_64-portable.tar.gz` |
| Fedora / RHEL / openSUSE (RPM) | `dori-0.1.0-alpha.17-1.x86_64.rpm` |
| Checksums | `SHA256SUMS.txt` |

> **Windows SmartScreen notice:** `Dori-Setup.exe` and `douri.exe` are not Authenticode-signed. Both include publisher metadata and an `asInvoker` manifest. If Windows displays "Windows protected your PC", verify the download against `SHA256SUMS.txt` before choosing **More info** > **Run anyway**. See `docs/WINDOWS_SIGNING_AND_TESTING.md`.

## What's new in 0.1.0-alpha.17

### Instruments & synthesis

- **Electric Piano (OpenWurli):** Rewritten for the allocation-free engine with seven cantilever modes, hammer dwell filtering, progressive dampers, electrostatic pickup modeling, and **Hammer**, **Mic**, and **Mic Distance** dials.
- **Clavinet physical model:** Allocation-free struck-string waveguide **Clavinet** with tangent key-release damping, adjustable mute bar, and **Brilliant**, **Treble**, **Medium**, **Soft**, and **Pickup A/B** switches.
- **`.wt` wavetable import:** Bounds-checked `vawt` binary `.wt` wavetable parser (16-bit integer and 32-bit float PCM) for **WaveDraw** and **Alchemist** with project persistence.

### Mixing & effects

- **Amp Designer:** Added a virtual speaker-cone microphone XY pad (**Mic** / **Mic Distance**) and selectable 3-band passive **Tonestack** voicings (**Clean American**, **British Crunch**, **Modern Rectifier**, **High-Gain Lead**).

### Themes, interchange & packaging

- **Studio themes:** Added the **Warm Analog** preset, custom `~/.config/douri/themes/*.toml` theme loading, and **Reload Themes** / **Open Themes Folder** in **Settings > Appearance**.
- **Interchange & notation:** Added **DAWproject** import/export, Note Pad Markdown **Preview** with ODT import/export, and **LilyPond** / **Guitar Tab (ASCII)** score exports.
- **Linux AppImages:** Added standalone (`Dōri-0.1.0-alpha.17-x86_64.AppImage`) and portable (`Dōri-0.1.0-alpha.17-portable-x86_64.AppImage`) AppImages alongside the guided AppImage installer, tarball, and RPM.

Licensed under the GNU General Public License v3 or later.
