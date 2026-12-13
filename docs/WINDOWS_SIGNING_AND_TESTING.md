# Windows packaging, SmartScreen and Defender

Dōri's Windows build is an unsigned 64-bit EXE in a ZIP, and a small installer EXE that copies
the program into the user's folders. Being unsigned is a choice: there is no certificate to buy
for a free project (see [Signing](#signing-with-signpath)). Being *anonymous* is not, and that is
what this document fixes. It records what made Windows treat the download as suspicious, what
the build now embeds, how to verify a build from Linux or Windows, and how to report a false
positive.

Everything here is about a build's *packaging*. None of it changes the program.

## What SmartScreen and Defender actually look at

Windows judges a downloaded EXE by three things, in this order:

1. **Attachment reputation (SmartScreen).** The Authenticode hash of the file, or the URL it came
   from. An unsigned file has only its hash, and a hash nobody has downloaded before has no
   reputation, so SmartScreen shows *Windows protected your PC* and hides the Run button behind
   *More info*. The only cure is signing plus downloads, or signing plus a submission.
2. **Eager heuristic scanning (Defender's ML, `Wacatac.B!ml`, `Trojan:Script/Wacatac`).** The
   `!ml` suffix means a machine-learning model flagged the file from its features, not from a
   signature: how the executable is laid out, what resources it has, whether it unpacks another
   executable, whether it writes to `AppData`, whether it starts network connections on the
   first run, and whether it has a publisher name at all. Files that unpack or write files and
   carry no `VERSIONINFO` are close to the model's centre of gravity.
3. **Runtime behaviour.** Writes outside the user's folders, a hidden window, a process that
   starts and exits at once with code 0, or an updater that replaces its own EXE.

The audit below maps each of those to something Dōri did.

## Audit: what was wrong, and what the build does now

### 1. PE `VERSIONINFO` and the icon

`build.rs` embedded an icon, `ProductName` and `FileDescription` and nothing else. There was no
`CompanyName`, no `OriginalFilename`, no `LegalCopyright`, no numeric `FILEVERSION` and no
pre-release flag. Explorer showed a blank publisher in the file's Details tab and Properties >
Details had no version to compare; the Defender model sees an EXE with a name and a version but
no company as a wrapped binary rather than a product.

Now embedded on both `douri.exe` (`crates/prowave-app/build.rs`) and the installer
(`crates/douri-installer/build.rs`):

| Field | Value |
| --- | --- |
| `CompanyName` | `triadwoozie` |
| `ProductName` | `Dōri` (`douri.exe`), `Dōri Setup` (installer) |
| `FileDescription` | `Dōri Digital Audio Workstation`, `Dōri Setup` |
| `OriginalFilename` | `douri.exe`, `Dori-Setup.exe` |
| `InternalName` | `douri`, `Dori-Setup` |
| `FileVersion` / `ProductVersion` | the crate version (`0.1.0-alpha.N`) |
| `FILEVERSION` / `PRODUCTVERSION` | the same, packed as four `u16`s |
| `FILEFLAGS` | `VS_FF_PRERELEASE` while the version has an `-alpha` suffix |
| `LegalCopyright` | `Copyright (C) 2026 triadwoozie. License GPL-3.0-or-later.` |
| Icon | `assets/douri.ico` |

`build.rs` also writes a copy of the manifest to `$OUT_DIR/douri.exe.manifest`, so a build log
shows the exact XML that went in.

### 2. The application manifest

Neither EXE had a Win32 application manifest. Windows then applies compatibility shims for a
program written before Windows 10, guesses at DPI awareness (and gets it wrong on a mixed-DPI
setup), and treats the program as unknown-legacy when deciding whether it needs elevation. A
downloaded EXE with no manifest at all is also a feature the installer heuristics look for.

Both executables now embed the same shape of manifest:

- `<requestedExecutionLevel level="asInvoker" uiAccess="false"/>`. Dōri installs into the user's
  folders and writes only there and in `%APPDATA%`, so it must never ask for elevation: a UAC
  prompt from an unsigned download is one of the loudest phishing signals there is, and an
  installer that elevates is what installer heuristics distrust most.
- Windows 10 (`{8e0f7a12-…}`) and Windows 11 (`{1f676c76-…}`) `supportedOS` GUIDs, so Windows
  stops applying pre-Windows-10 shims.
- `dpiAware` `true/pm` plus `dpiAwareness` `permonitorv2,permonitor`, so the window is sharp on
  every monitor.
- `longPathAware`, so a project deep in `Documents` opens.
- The version 6 Common Controls dependency.

### 3. Installer packaging

The installer is Dōri's own program (`crates/douri-installer`), built with cargo-xwin and shipped
as `dist/Dori-Setup-<version>-x86_64.exe` by `xtask package-installers`. It is not a
self-extracting wrapper: it reads its payload from its own resources, and the payload is the same
ZIP that is published portable. The audit found these packaging problems:

- The uninstall key's `DisplayVersion` was written as the string `0.1.0-alpha.11`, so it went
  stale the moment the version changed; Settings > Apps showed the wrong version. It now comes
  from `env!("CARGO_PKG_VERSION")`.
- The uninstall entry had no `Comments`, `NoModify`, `NoRepair`, `InstallSource` or
  `EstimatedSize`, so Settings > Apps showed an unnamed, sizeless entry with dead Modify and
  Repair buttons (which pointed at an installer page that does not exist).
- The installer had an icon and a product name but no publisher (see 1) and no manifest (see 2),
  which is exactly the profile of a packed download.
- The GitHub release job built `-p douri` but packaged `target/release/prowave.exe`, checked for
  `ProductName == 'Pro Wave'` and ran `prowave.exe` in its smoke test: on a machine where the old
  name was not present the job failed, and on one where it was it shipped an unrelated, stale
  binary. The job now builds, packages, verifies and launches `douri.exe`, and its check reads
  `CompanyName`, `ProductName`, `OriginalFilename`, `LegalCopyright` and the manifest text.
- `dist/windows/build-windows-zip.sh` had `VERSION="0.3.0"` typed in, so the ZIP was named after
  a version that does not exist. It now reads the workspace version.

Nothing in the payload is an unsigned DLL that is loaded by a signed host, because there is no
signed host: the payload is one EXE. No NSIS or WiX stub is used, so there is no third-party
installer stub signature in the file.

### 4. Windows 10 runtime

Four things made a Windows 10 start look like a crash:

- **No console.** `windows_subsystem = "windows"` means `douri --version`, `--report` and
  `--help` print into nothing when run from `cmd` or PowerShell, so the command appears to hang
  and then "exit 0" silently. `crates/prowave-app/src/windows_console.rs` calls
  `AttachConsole(ATTACH_PARENT_PROCESS)` first thing in `main`, which prints to the terminal the
  program was started from and fails harmlessly when there is none (a double-click).
- **A restored window at -32000, -32000.** Win32 remembers a minimized window's position as
  -32000, -32000. A start that restored it drew the window off every monitor: no window, no
  error, exit code 0. `crates/prowave-app/src/window_place.rs` keeps a saved position only when a
  quarter of the window lands on a monitor, and centres the window otherwise. The position is
  saved to `window-pos.txt` in the config folder at most every three seconds, and never while the
  window is minimized or maximized.
- **An implicitly hidden window.** The viewport now asks for `.with_visible(true)` explicitly, so
  no platform default can create the window hidden.
- **Graphics.** On Windows the app starts Vulkan and DirectX 12 and picks the better adapter,
  preferring a real GPU over WARP. It deliberately does not probe OpenGL on Windows: AMD's
  `atio6axx.dll` can crash inside OpenGL initialisation before adapter selection runs, which
  exits the process before a window exists. wgpu 30 has no Direct3D 11 backend, so DX11 cannot be
  a fallback; the fallbacks that exist are WARP (software DX12, automatic), Vulkan instead of
  DX12, and `WGPU_BACKEND` (`dx12`, `vulkan`, `gl`) for troubleshooting. The README states the
  requirement: a driver with DirectX 12 or Vulkan.
- **CPU baseline.** Release builds target the x86-64 baseline (`target-cpu=x86-64`) so a build
  from a newer machine still starts on an older Windows 10 one, and link the C runtime
  statically (`+crt-static`) so no `VCRUNTIME140.dll` has to be present.

## Verifying a build

On Windows, in PowerShell:

```powershell
$v = (Get-Item .\douri.exe).VersionInfo
$v | Format-List CompanyName, ProductName, FileDescription, FileVersion, OriginalFilename
# The manifest is plain XML in the image, so its text is in the file.
$text = [IO.File]::ReadAllText((Resolve-Path .\douri.exe))
$text -match 'level="asInvoker"'      # True
$text -match 'requireAdministrator'   # False
Get-AuthenticodeSignature .\douri.exe | Format-List Status, SignerCertificate
```

From Linux, with the LLVM tools (no Windows needed):

```bash
llvm-readobj --file-headers --coff-resources dist/douri.exe
llvm-readobj --coff-load-config dist/douri.exe   # static CRT: no DLL imports of vcruntime140
strings -el dist/douri.exe | grep -E 'CompanyName|ProductName|OriginalFilename' -A1
objdump -x dist/douri.exe | grep -i 'manifest\|asInvoker'
```

A cross-compiled build can be started under Wine as a rough smoke test:

```bash
wine dist/douri.exe --version      # prints "Dōri <version>" with the console attached
```

That checks that the EXE loads and that its resources parse; it says nothing about DirectX or
WASAPI, which only a real Windows machine has.

`xtask package-installers` builds the MSVC target through cargo-xwin and needs no Windows either.
NSIS (`makensis`) and WiX (`wixl`) are not used and need not be installed.

## Signing with SignPath

[SignPath.io](https://signpath.io) signs open-source Windows projects for free through the
SignPath Foundation. A certificate that SmartScreen trusts for a new publisher still needs
downloads before the warning stops, but a signature means Defender no longer quarantines the
file, and it is what makes a false-positive report effective.

1. Apply at <https://signpath.org/apply> with the repository URL, a description of the project,
   and the licence (GPL-3.0-or-later). Approval takes days to weeks.
2. Once approved, the SignPath dashboard gives an organization id, a project slug, a signing
   policy slug and an artifact configuration slug. The artifact configuration maps
   `douri.exe` and the ZIP inside the build artifact to the files to sign; a ZIP is signed by
   signing the EXE inside it and repacking.
3. Add `SIGNPATH_API_TOKEN` under Settings > Secrets and variables > Actions > Secrets, and
   `SIGNPATH_ENABLED=true`, `SIGNPATH_ORGANIZATION_ID`, `SIGNPATH_PROJECT_SLUG`,
   `SIGNPATH_SIGNING_POLICY_SLUG` and `SIGNPATH_ARTIFACT_CONFIGURATION_SLUG` under Variables.
4. The `windows` job in `.github/workflows/release.yml` already has the
   `signpath/github-action-submit-signing-request` step, gated on `SIGNPATH_ENABLED`, so turning
   it on needs no workflow change.

An OV certificate bought for the project works the same way through SignPath or `signtool`; a
self-signed certificate does not help at all, since nobody trusts its root.

## Reporting a false positive

A Defender detection on a clean build is a false positive, and Microsoft asks for it to be
reported rather than worked around:

1. Go to <https://www.microsoft.com/en-us/wdsi/filesubmission> and choose *Software developer*.
   Sign in with a Microsoft account.
2. Upload the exact file that was quarantined (the ZIP or the EXE, not a rebuild: the verdict is
   per hash) and give the detection name from Defender's history (`Wacatac.B!ml` and similar).
3. Say it is a false positive from the project's own release, link the GitHub release and the
   source tag, and mention that the file is built from those sources by GitHub Actions. Selecting
   *incorrectly detected as malware* routes it to the analysts who can add a hash exclusion.
4. Submissions are usually answered within a few days; the reply states whether the detection was
   removed. If files keep being flagged after that, reply to the same submission with the new
   hashes rather than opening another.

Signing the release first makes the report much quicker to act on, since the analyst sees a
verified publisher instead of an anonymous download. Users who hit the warning in the meantime
can choose *More info* then *Run anyway*, and `Add-MpPreference -ExclusionPath <folder>` is the
workaround for an already-quarantined copy; both are noted in `dist/windows/README.txt`.

## Checklist for a release

- [ ] `cargo build --release -p douri` and `--version` prints the version with the terminal attached.
- [ ] `CompanyName`, `ProductName`, `OriginalFilename` and `LegalCopyright` are in the EXE.
- [ ] The manifest says `asInvoker` and lists Windows 10 and 11.
- [ ] The installer's uninstall entry shows the right version and publisher in Settings > Apps.
- [ ] The ZIP is named after the workspace version.
- [ ] The release job's resource check passed (it fails the build rather than shipping).
- [ ] Signed, if the SignPath variables are set (`Get-AuthenticodeSignature` shows `Valid`).
