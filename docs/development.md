# RiftShot Development & Build Guide

## 1. Prerequisites

- **Rust**: 1.85+ (Edition 2024) with `rustfmt` and `clippy`.
- **macOS** (for native AppKit/ScreenCaptureKit thin shell): macOS 14+ with Apple Command Line Tools (`swiftc`, `xcrun`, `ar`; full Xcode is **not** required).
- **Windows** (for native Win32 thin shell): MSVC toolchain (`x86_64-pc-windows-msvc`).
- **Linux**: Builds and tests `riftshot-core`, cross-platform `riftshot-win-shell` logic, and the `RiftShot` CLI cleanly.

## 2. Everyday Development Workflow

```bash
# Fast type & borrow check without generating binaries
cargo check --workspace

# Strict lint pass matching CI
cargo clippy --locked --all-targets --all-features -- -D warnings

# Run all unit, integration, and doc tests
cargo test --locked

# Cross-check Windows Win32 thin shell from macOS/Linux (requires `rustup target add x86_64-pc-windows-msvc`)
cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings

# Strict Swift typecheck for the macOS thin shell
swiftc -parse-as-library -module-name RiftShotMac -typecheck -warnings-as-errors \
  -import-objc-header crates/riftshot-core/include/riftshot_core.h macos/RiftShotMac/*.swift
```

When developing multiple Rust projects on the same machine, you can optionally share a compilation cache directory:

```bash
export CARGO_TARGET_DIR="$HOME/.cache/cargo-target"
```

## 3. Adding a New `i18n` Language (Compile-Time Auto-Discovery)

`crates/riftshot-core/build.rs` automatically discovers every `resources/i18n/*.json` file at compile time (plus optional external packs in `RIFTSHOT_EXTRA_LOCALES_DIR`):

1. Copy [`resources/i18n/locale.template.json.example`](../resources/i18n/locale.template.json.example) to `resources/i18n/<bcp47-code>.json` (for example `resources/i18n/ko.json` or `resources/i18n/de.json`).
2. Fill the top-level `"code"`, `"native_name"`, and `"english_name"` fields, then translate entries under `"strings"` (`{placeholder}` tokens are interpolated at runtime; any omitted key falls back automatically to `en.json`).
3. Run `cargo test -p riftshot-core` and rebuild — no Rust or Swift code edits are required for the new language to appear in the macOS menu bar, Windows tray menu, Settings dropdowns, C ABI, and CLI (`RiftShot settings --list-languages`).
4. Optionally add `<code/>` to `CFBundleLocalizations` in `macos/RiftShotMac/Info.plist` for macOS system sheet localization.

## 4. Pre-Commit Verification

Run the repository's pre-commit gate before committing:

```bash
# Check only
scripts/pre_commit_check.sh

# Auto-format Rust files then run all checks
scripts/pre_commit_check.sh --fix
```

This validates shell syntax, CI workflow hygiene, `cargo fmt --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked`, and `cargo build --locked`.

## 5. Building Release Single-File Binaries & App Bundles

```bash
# Local debug build
scripts/local_build.sh

# Optimized single-file release build (target/release/RiftShot or RiftShot.exe)
scripts/local_build.sh --release

# Verify zero third-party dynamic libraries on macOS
otool -L target/release/RiftShot

# Package macOS dist/RiftShot.app (bundles Info.plist + resources/macOS/AppIcon.icns + ad-hoc codesign)
scripts/build_macos_app.sh
```

> **macOS symbol stripping note**: `[profile.release]` sets `debug = false` and `strip = "none"` rather than Cargo's `strip = true`, and `crates/riftshot/build.rs` passes `-Wl,-S` and `-Wl,-x` directly to Apple `ld64` in release builds. This keeps the single-file binary stripped while avoiding `rust-objcopy` `libLLVM.dylib` issues under wrapper environments.

## 6. Engineering & Documentation Standards (`AGENTS.md`)

- **Modular `<1000`-line limit**: Every Rust `.rs` source file must remain **`<= 1000` lines** after `cargo fmt --all`. Split cohesive subsystems into focused module directories (`annotate/`, `codec/`, `ffi/`, `settings/`, `dialogs/`, `modern_ui/`, `overlay/`, `editor/`, `stitcher/`, `ui/`).
- **Complete English function signatures & docs**: Every Rust and Swift function must provide up-to-date English documentation specifying purpose, arguments/parameters, return value, errors/exceptions (`# Safety` for `unsafe fn`), and a call example.
- **No `unwrap()` in production code**: Workspace Clippy lints enforce `unwrap_used = "deny"`, `undocumented_unsafe_blocks = "deny"`, and `unsafe_op_in_unsafe_fn = "deny"`.
- **Single-file binary, zero external dynamic libraries, no vendor patches**: Prefer mature pure-Rust crates (`png`, `serde`, `thiserror`, `clap`) or pure-Rust implementations.
- **Synchronized documentation**: Whenever features, UI flows, C ABI symbols, or CLI options change, synchronously update `docs/index.md`, `docs/*.md`, `README.md`, `README.zh-CN.md`, `README.zh-TW.md`, and `README.ja.md`.
