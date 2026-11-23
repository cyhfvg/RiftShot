# RiftShot Development & Build Guide

## 1. Prerequisites

- **Rust**: 1.85+ (Edition 2024) with `rustfmt` and `clippy`.
- **macOS** (for native AppKit/ScreenCaptureKit thin shell): macOS 14+ with Apple Command Line Tools (`swiftc`, `xcrun`, `ar`; full Xcode is **not** required).
- **Windows** (for native Win32 thin shell): MSVC toolchain (`x86_64-pc-windows-msvc`).
- **Linux**: Builds and tests `riftshot-core`, cross-platform `riftshot-win-shell` logic, and the `RiftShot` CLI cleanly.

## 2. Everyday Development Workflow (Target Slimming)

To keep disk usage low and iteration fast:

```bash
# Fast type & borrow check without generating binaries
cargo check --workspace

# Strict lint pass matching CI
cargo clippy --locked --all-targets --all-features -- -D warnings

# Run all unit, integration, and doc tests
cargo test --locked

# Cross-check Windows Win32 thin shell from macOS/Linux (requires `rustup target add x86_64-pc-windows-msvc`)
cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
```

When developing multiple Rust projects on the same machine, share a single compilation cache directory to avoid duplicating `target/` artifacts:

```bash
export CARGO_TARGET_DIR="$HOME/.cache/cargo-target"
```

## 3. Pre-Commit Verification

Run the repository's pre-commit gate before committing:

```bash
# Check only
scripts/pre_commit_check.sh

# Auto-format Rust files then run all checks
scripts/pre_commit_check.sh --fix
```

This validates shell syntax, CI workflow hygiene, `cargo fmt --check`, `cargo clippy --locked --all-targets --all-features -- -D warnings`, `cargo test --locked`, and `cargo build --locked`.

## 4. Building Release Single-File Binaries

```bash
# Local debug build
scripts/local_build.sh

# Optimized single-file release build (target/release/RiftShot or RiftShot.exe)
scripts/local_build.sh --release

# Verify zero third-party dynamic libraries on macOS
otool -L target/release/RiftShot
```

> **macOS symbol stripping note**: `[profile.release]` sets `debug = false` and `strip = "none"` rather than Cargo's `strip = true`, and `crates/riftshot/build.rs` passes `-Wl,-S` and `-Wl,-x` directly to Apple `ld64` in release builds. This keeps the single-file binary stripped (~2.1 MB) while avoiding `rust-objcopy` `SIGABRT` (`Library not loaded: @rpath/libLLVM.dylib`) warnings when Cargo runs under wrapper tools (such as `mbx` or `sccache`) that strip `DYLD_FALLBACK_LIBRARY_PATH`.

### Optional macOS `.app` Bundle

To package `dist/RiftShot.app` with `Info.plist` (`NSScreenCaptureUsageDescription` and `LSUIElement = true`) around the single-file binary:

```bash
scripts/build_macos_app.sh
```

## 5. Coding & Documentation Standards

- **Modular design**: Keep platform windowing strictly inside `macos/RiftShotMac/` or `crates/riftshot-win-shell/` and keep all pixel/layout/codec algorithms inside `crates/riftshot-core/`.
- **English function documentation**: Every Rust and Swift function must include English documentation covering purpose, arguments, return value, errors/exceptions, and a usage example.
- **No `unwrap()` in production code**: Workspace Clippy lints enforce `unwrap_used = "deny"`, `undocumented_unsafe_blocks = "deny"`, and `unsafe_op_in_unsafe_fn = "deny"`.
- **No vendor patches or external dynamic libraries**: Prefer mature Rust crates (`png`, `serde`, `thiserror`, `clap`) or pure-Rust implementations.
- **Target-scoped dependencies**: Keep OS-specific dependencies (such as `windows-sys`, Windows-only `tracing`, and `riftshot-win-shell` in `crates/riftshot`) inside `[target.'cfg(windows)'.dependencies]` and avoid unused crate dependencies so `cargo::unused_dependencies` stays clean across all targets.
- **Keep docs synchronized**: Update `docs/index.md`, `README.md`, and `README.zh-CN.md` whenever behavior, commands, or APIs change.
