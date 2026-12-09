### Dōri v0.1.0-alpha.15

Welcome to Dōri (道理) v0.1.0-alpha.15, a pure-Rust cross-platform digital audio workstation.

**Alpha release:** Expect bugs and back up your projects before opening them in this version. Aria's vocal editing and synthesis are still experimental.

#### Downloads & Release Packages

| Platform / Format | File |
| --- | --- |
| Windows x86_64 (Guided Installer) | `Dori-Setup-0.1.0-alpha.15-x86_64.exe` |
| Windows x86_64 (Portable ZIP) | `Dori-0.1.0-alpha.15-win64-portable.zip` |
| Linux x86_64 (Standalone AppImage Installer) | `Dori-Setup-0.1.0-alpha.15-x86_64.AppImage` |
| Linux x86_64 (Portable Tarball) | `Dori-0.1.0-alpha.15-linux-x86_64-portable.tar.gz` |
| Fedora / RHEL / openSUSE (RPM) | `dori-0.1.0-alpha.15-1.x86_64.rpm` |
| Checksums | `SHA256SUMS.txt` |

> **Windows SmartScreen notice:** `Dori-Setup.exe` and `douri.exe` are not Authenticode-signed. Both include publisher metadata and an `asInvoker` manifest. If Windows displays "Windows protected your PC", verify the download against `SHA256SUMS.txt` before choosing **More info** > **Run anyway**. See `docs/WINDOWS_SIGNING_AND_TESTING.md`.

## What's new in 0.1.0-alpha.15

### File Browser and media

- **Project** shows which files the project uses and flags missing assets. You can remove unused entries without deleting files from disk.
- **All Files** adds folder history, bookmarks, sortable list and column views, and background search that can match all or any of your filters.
- Drop audio, MIDI, and SFZ files into the arrangement. Audio preview has a scrubbable waveform and works during arrangement playback.

### Timeline and transport

- The arrangement, Piano Roll, and Aria now skip more bar lines and ruler labels as you zoom out. Note and region snapping are unchanged.
- Releasing the pointer outside the playhead's drag target no longer leaves the playhead in drag mode.

Licensed under the GNU General Public License v3 or later.
