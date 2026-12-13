@AGENTS.md

# Claude Code — Non-Negotiable Workspace Rules

Every rule in `AGENTS.md` is mandatory. In particular:

- **Build cache:** keep `douri/target` symlinked to `/tmp/douri-target` (tmpfs) where the tmpfs is
  large enough; never delete `target` mid-session and never run `cargo clean`. If `/tmp` is too
  small, fall back to the repo `target/` rather than deleting anything.
- **Concurrency cap:** run every Cargo command with `CARGO_BUILD_JOBS=2 RUST_TEST_THREADS=2`.
- **Verification only:** verify edits with
  `cargo fmt --all --check && CARGO_BUILD_JOBS=2 cargo check --workspace --lib`.
  Never run `cargo xtask check`, `cargo test --all-targets`, `cargo build --release`, or
  `cargo xtask website-shots` unless the user explicitly requests them.
- **Audio thread:** preserve `#![forbid(alloc)]` in `crates/prowave-engine/`; no allocation or
  syscalls in `process()`.
- **Theme:** use `theme::*` tokens exclusively — zero hardcoded RGB/hex literals and zero emojis
  in UI code.
- **Brand hygiene:** keep zero proprietary DAW, plugin, or vocal-synth brand names in code,
  comments, UI labels, locales, or docs.
- **Localization:** sync every new or modified UI string across all 19 `.txt` files in
  `crates/prowave-app/locales/`.
- **Workspace hygiene:** keep `.local/` untracked/ignored, leave
  `/home/triadwoozie/Downloads/Untitled.douri` untouched, and remove temporary scratch files
  before finishing.
