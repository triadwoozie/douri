### Dōri v0.1.0-alpha.14

Welcome to Dōri (道理) v0.1.0-alpha.14, a pure-Rust cross-platform digital audio workstation.

**Alpha release:** Expect bugs and back up your projects before opening them in this version.

> **Aria Early Development Warning:** The **Aria** vocal editor and UTAU/OpenUTAU/DiffSinger integration are very early in development right now and are not yet fully functional. Expect incomplete features, rough edges, and breaking changes across alpha releases.

#### Downloads & Release Packages

| Platform / Format | File |
| --- | --- |
| Windows x86_64 (Guided Installer) | `Dori-Setup-0.1.0-alpha.14-x86_64.exe` |
| Windows x86_64 (Portable ZIP) | `Dori-0.1.0-alpha.14-win64-portable.zip` |
| Linux x86_64 (Standalone AppImage Installer) | `Dori-Setup-0.1.0-alpha.14-x86_64.AppImage` |
| Linux x86_64 (Portable Tarball) | `Dori-0.1.0-alpha.14-linux-x86_64-portable.tar.gz` |
| Fedora / RHEL / openSUSE (RPM) | `dori-0.1.0-alpha.14-1.x86_64.rpm` |
| Checksums | `SHA256SUMS.txt` |

> **Windows SmartScreen notice:** `Dori-Setup.exe` and `douri.exe` are not Authenticode-signed. Both include publisher metadata and an `asInvoker` manifest. If Windows displays "Windows protected your PC", verify the download against `SHA256SUMS.txt` before choosing **More info** > **Run anyway**. See `docs/WINDOWS_SIGNING_AND_TESTING.md`.

## What's new in 0.1.0-alpha.14

### Aria Vocal Editor (Experimental / Early Development)

- Redesigned docked Aria editor (`aria_editor.rs`) with a 100%-width Piano Roll, aligned Note-Property columns (`Start`, `End`, `Length`, `Pitch`, `Velocity`, `Lyric`, `Phoneme`, `Pre`, `Ovl`), beat subdivisions in the ruler, focused-pitch piano key highlight, aligned Expression Lane selector & vertical onset stems, and bottom-right H/V zoom controls.
- Added a collapsible floating Obsidian **Voice Inspector** card with `Voice Engine` status badge, `Setup…`, `Voicebank`, `Voice Color`, `Phonemizer`, `Batch Lyrics`, and all 4 Studio Matte knobs (`EXP`, `AIR`, `CHA`, `ATK`) in a single unclipped row.

### Timeline Navigation & Alloy Sync

- **Timeline Zoom & Scroll:** Added `Ctrl+scroll` / pinch cursor-anchored horizontal zoom and `Alt` / `Ctrl+Shift+scroll` vertical zoom across Aria, `TimelineViewport`, and Score views, plus middle-mouse drag-to-scroll across Score and Aria.
- **Alloy Sync (`Dōri` Menu):** Moved `Alloy Sync` (showing live `Disconnected` / `Listening` / `Synced` status) and `Resync with Alloy` exclusively into the **`Dōri`** application menu and verified `bpp-bridge` wire protocol parity.

Licensed under the GNU General Public License v3 or later.
