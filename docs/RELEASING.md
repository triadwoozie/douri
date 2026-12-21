# Releasing Dōri

This guide documents the end-to-end release checklist, package generation, and GitHub Release template for Dōri.

## 1. Prerequisites

Ensure the following tools are installed in `PATH` (`~/.cargo/bin` and `~/.local/bin`):

- Rust toolchains & targets:
  - `x86_64-unknown-linux-gnu`
  - `x86_64-pc-windows-msvc`
- `cargo-xwin` and LLVM tools (`clang-cl`, `lld-link`, `llvm-rc`) for Windows cross-builds
- `appimagetool` (for `.AppImage` installer packaging)
- `rpmbuild` (for `.rpm` packaging)
- `zip` and `sha256sum`
- `gh` (GitHub CLI, authenticated)

## 2. Version Bump & Changelog

1. Update the release-series versions (`0.1.0-alpha.N`) and matching path dependency requirements in `crates/*/Cargo.toml` and `xtask/Cargo.toml`. The packager, MCP server, and installer read `CARGO_PKG_VERSION` from their manifests.
2. Add a new `## [0.1.0-alpha.N] - YYYY-MM-DD` section to `CHANGELOG.md`.
3. Refresh `Cargo.lock` and verify workspace gates:
   ```bash
   cargo fmt --all
   cargo test -p douri every_language_translates_every_text -- --nocapture
   cargo xtask check
   cargo xtask status
   ```

## 3. Build Release Artifacts

Run the packaging target from the repository root. It builds the RPM along with the other packages:

```bash
export PATH="$HOME/.cargo/bin:$HOME/.local/bin:$PATH"
cargo xtask package-installers
```

This produces all release packages in `dist/`:

- `Dori-Setup-<VERSION>-x86_64.exe` (Windows x86_64 guided dark minimal installer)
- `Dori-<VERSION>-win64-portable.zip` (Windows x86_64 portable zip)
- `Dori-Setup-<VERSION>-x86_64.AppImage` (Linux x86_64 guided AppImage installer)
- `Dori-<VERSION>-x86_64.AppImage` (Linux x86_64 standalone AppImage)
- `Dori-<VERSION>-portable-x86_64.AppImage` (Linux x86_64 portable AppImage)
- `Dori-<VERSION>-linux-x86_64-portable.tar.gz` (Linux x86_64 portable tarball)
- `dori-<VERSION>-1.x86_64.rpm` (Fedora / RHEL / openSUSE RPM)
- `SHA256SUMS.txt` (cryptographic SHA-256 checksums for all 7 packages)

Check that all five packages are present. Copy the generated manifest from `dist/release-<VERSION>/` to the tracked location and verify it against the final packages:

```bash
cp "dist/release-<VERSION>/SHA256SUMS.txt" dist/SHA256SUMS.txt
(cd dist && sha256sum --strict -c SHA256SUMS.txt)
```

### Dual Linux AppImage Artifacts (Standard + Portable)

Publish **two** Linux AppImage artifacts from **separate** `AppDir` copies without recompiling Rust twice, using strictly ASCII `Dori-*` filenames:

- **Standard AppImage** (`Dori-<VERSION>-x86_64.AppImage`): Normal build that prompts for desktop integration on first launch unless already integrated. Contains no `.portable` marker and does not set `DOURI_PORTABLE=1`.
- **Portable AppImage** (`Dori-<VERSION>-portable-x86_64.AppImage`): Built from a separate `AppDir` copy with a `.portable` marker file and `DOURI_PORTABLE=1` in `AppRun` so it launches straight into Dōri without a desktop-integration modal (compatible with GearLever and AppImage `.home`/`.config` portable sidecar folders).

Using `dist/linux/build-appimage.sh` (invoked automatically by `.github/workflows/release.yml`):

```bash
dist/linux/build-appimage.sh "<VERSION>"
```

Release checklist verification for dual AppImages:
- [ ] Both `Dori-<VERSION>-x86_64.AppImage` and `Dori-<VERSION>-portable-x86_64.AppImage` are built from separate `AppDir` copies using the same compiled binary (`usr/bin/douri`).
- [ ] `--appimage-extract` confirms the standard AppImage has no `.portable` file and no `DOURI_PORTABLE=1` in `AppRun`.
- [ ] `--appimage-extract` confirms the portable AppImage contains `.portable` and exports `DOURI_PORTABLE=1` in `AppRun`.
- [ ] Both AppImages are executable (`chmod +x`), use strictly ASCII filenames, and are attested and listed in the freshly generated `SHA256SUMS.txt`.

## 4. Commit, Tag, and Publish GitHub Release

1. Update `dist/release-notes.md` using the standard release template:
   - Heading: `### Dōri v<VERSION>`
   - Intro: `Welcome to Dōri (道理) v<VERSION>, a pure-Rust cross-platform digital audio workstation.`
   - `#### Downloads & Release Packages` table listing all 6 assets (`Dori-Setup-<VERSION>-x86_64.exe`, `Dori-<VERSION>-win64-portable.zip`, `Dori-Setup-<VERSION>-x86_64.AppImage`, `Dori-<VERSION>-linux-x86_64-portable.tar.gz`, `dori-<VERSION>-1.x86_64.rpm`, `SHA256SUMS.txt`).
   - `## What's new in <VERSION>` grouped by feature area.
   - **Windows SmartScreen notice** (until Authenticode code signing via SignPath is enabled): include a short note explaining that the Windows `.exe` binaries are not code-signed yet, so Windows SmartScreen may display *"Windows protected your PC"* — click **More info** -> **Run anyway**; both `douri.exe` and `Dori-Setup.exe` embed full publisher metadata and an `asInvoker` manifest (see `docs/WINDOWS_SIGNING_AND_TESTING.md`).
   - Footer: `Licensed under the GNU General Public License v3 or later.`
2. Stage only the release changes (not the generated binaries), commit, and push the annotated tag with `main`:
   ```bash
   git commit -m "chore(release): bump version to <VERSION>"
   git tag -a "v<VERSION>" -m "Dōri v<VERSION>"
   git push --atomic origin main "refs/tags/v<VERSION>"
   ```
3. Automated releases run via `.github/workflows/release.yml` on `push` to `main` touching `Cargo.toml` (when tag `v<VERSION>` does not exist yet), on `push` of `v*` tags, or manually via `workflow_dispatch`. The workflow generates a fresh `SHA256SUMS.txt`, attests every asset with `actions/attest-build-provenance@v4`, uses `dist/release-notes.sh`, and automatically marks `-alpha`/`-beta`/`-rc` versions as prereleases. For manual publishing, attach all assets (including `SHA256SUMS.txt`):
   ```bash
   gh release create "v<VERSION>" \
     --verify-tag --prerelease \
     --title "Dori v<VERSION>" \
     --notes-file dist/release-notes.md \
     dist/Dori-Setup-<VERSION>-x86_64.exe \
     dist/Dori-<VERSION>-win64-portable.zip \
     dist/Dori-Setup-<VERSION>-x86_64.AppImage \
     dist/Dori-<VERSION>-x86_64.AppImage \
     dist/Dori-<VERSION>-portable-x86_64.AppImage \
     dist/Dori-<VERSION>-linux-x86_64-portable.tar.gz \
     dist/dori-<VERSION>-1.x86_64.rpm \
     dist/SHA256SUMS.txt
   ```
4. Confirm the release is marked latest and has all six assets, including the checksum manifest. Remove temporary verification files and confirm `main` has a clean worktree.
