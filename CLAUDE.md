@AGENTS.md

# Claude Code — Non-Negotiable Workspace Rules

Every rule in `AGENTS.md` is mandatory. In particular:

- **Build cache:** keep the on-disk `douri/target` cache (`chattr +C`, `nodatacow`); never delete
  `target` mid-session and never run `cargo clean`. If `/tmp` is too small, use the repo
  `target/` rather than deleting anything.
- **Concurrency cap:** run every Cargo command with
  `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2`.
- **Verification only:** verify edits with
  `cargo fmt --all --check && CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 cargo check --workspace --lib`.
  Never run `cargo xtask check`, `cargo test --all-targets`, `cargo build --release`, or
  `cargo xtask website-shots` unless the user explicitly requests them.
- **Audio thread:** preserve `#![deny(clippy::unwrap_used, clippy::expect_used)]` and
  `assert_no_alloc::AllocDisabler` (debug test builds) in `crates/prowave-engine/`; no allocation
  or syscalls in `process()`.
- **Theme:** use `theme::*` tokens exclusively — zero hardcoded RGB/hex literals and zero emojis
  in UI code.
- **Brand hygiene:** keep zero proprietary DAW, plugin, or vocal-synth brand names in code,
  comments, UI labels, locales, or docs.
- **Localization:** sync every new or modified UI string across all 19 `.txt` files in
  `crates/prowave-app/locales/`.
- **Workspace hygiene:** keep `.local/` untracked/ignored, leave
  `/home/triadwoozie/Downloads/Untitled.douri` untouched, and remove temporary scratch files
  before finishing.

# Claude Code — Anti-Drive-Wear Rules (Repository Root)

These rules protect the NVMe SSD and the 6.9 GB `/tmp` tmpfs. They are mandatory for every
session working in this repository, including sub-agents.

1. **Pre-Flight `/tmp` & Swap Guard:** Before running build/test commands, check `df -h /tmp`. Whenever `/tmp` exceeds 50% usage (`< 3.5 GB` free on the 6.9 GB `tmpfs`), delete stale `/tmp/douri-*`, `/tmp/cargo-target`, `/tmp/rust*`, and `/tmp/cc*` scratch directories first (preserving X11/Wayland sockets).
2. **Never Cold-Build Dependencies in `/tmp`:** Never point `CARGO_TARGET_DIR` to an empty `/tmp` folder—compiling ~300 crates from scratch exhausts the 6.9 GB `tmpfs`, spills gigabytes into swap, and thrashes the NVMe drive. Always reuse the existing on-disk `target/` cache.
3. **Never Wipe Incremental Cache:** Never run `cargo clean` and never delete `douri/target`. Keep `nodatacow` (`chattr +C`) on `target/`.
4. **No Debug Symbols or Incremental Query Thrash:** Keep `debug = 0` and `incremental = false` in `~/.cargo/config.toml` (`[profile.dev]` and `[profile.test]`) and run Cargo with `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 RUST_TEST_THREADS=2`.
5. **Prefer `cargo check` Over `cargo test` Loops:** Use `CARGO_BUILD_JOBS=2 CARGO_INCREMENTAL=0 cargo check --workspace --lib` (which skips LLVM codegen and binary linking) for routine verification. Only link/run a single targeted `cargo test` binary once all edits are complete—never loop on `cargo test` after small tweaks, and never run `cargo xtask check`, `cargo xtask website-shots`, or `cargo build --release`.
