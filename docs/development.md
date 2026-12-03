# RiftShot Development & Build Guide

## 1. Prerequisites

- **Rust**: 1.85+ (Edition 2024) with `rustfmt` and `clippy`.
- **macOS** (for native AppKit/ScreenCaptureKit thin shell): macOS 14+ with Apple Command Line Tools (`swiftc`, `xcrun`, `ar`; full Xcode is **not** required).
- **Windows** (for native Win32 thin shell): MSVC toolchain (`x86_64-pc-windows-msvc`).
- **CI Matrix**: GitHub Actions CI (`.github/workflows/ci.yml`) runs formatting, strict Clippy, tests, and builds on `macos-latest` and `windows-latest` matching the supported desktop targets. The LAN Windows workflow (`.gitea/workflows/windows-build.yml`) runs the same format and Clippy gates, then `cargo test` and a release build for `x86_64-pc-windows-msvc`.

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

This validates shell syntax (`scripts/*.sh`), CI workflow hygiene (`.github/workflows/*.yml`, `.gitea/workflows/*.yml`), `cargo fmt --check`, the `<= 1000`-line limit across all Rust `.rs` files, `cargo clippy --locked --all-targets --all-features -- -D warnings`, cross-target `cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings` (when installed), strict macOS `swiftc -typecheck -warnings-as-errors`, `cargo test --locked`, and `cargo build --locked`.

## 5. Building Release Single-File Binaries & App Bundles

```bash
# Local debug build
scripts/local_build.sh

# Optimized single-file release build (target/release/RiftShot or RiftShot.exe)
scripts/local_build.sh --release

# Verify zero third-party dynamic libraries on macOS
otool -L target/release/RiftShot

# Package macOS dist/RiftShot.app (bundles Info.plist + AppIcon.icns + stable TCC Designated Requirement)
scripts/build_macos_app.sh

# Verify stable macOS Designated Requirement (no volatile cdhash) and strict signature integrity
codesign -dv -r - dist/RiftShot.app
codesign --verify --deep --strict dist/RiftShot.app
```

> **macOS Signing & TCC Permission Preservation**:
> - By default, `scripts/build_macos_app.sh` and `.github/workflows/release.yml` sign ad-hoc builds with `--identifier "dev.csan.riftshot" -r='designated => identifier "dev.csan.riftshot"'` so macOS TCC (`kTCCServiceScreenCapture`) preserves Screen Recording permissions across updates and rebuilds.
> - To sign locally with an Apple Developer ID or self-signed Keychain certificate instead, set `RIFTSHOT_CODESIGN_IDENTITY="<Certificate Name>"` before running `scripts/build_macos_app.sh`.
> - In GitHub Actions releases, configure repository secrets `MACOS_SIGNING_CERT_P12` (base64 PKCS#12), `MACOS_SIGNING_CERT_PASSWORD`, and `MACOS_SIGNING_IDENTITY` to enable hardened-runtime Developer ID signing (`--options runtime --timestamp`).
> - You can override the manual update API endpoint during local testing via `RIFTSHOT_UPDATE_API_URL` or `RiftShot update --check --api-url <URL>`. The environment variable is used only for `https://` without userinfo, loopback `http://127.0.0.1` / `http://localhost`, or a `file://` fixture; anything else is ignored. `--api-url` accepts the same schemes and returns an error for anything else.
>
> **macOS symbol stripping note**: `[profile.release]` sets `debug = false` and `strip = "none"` rather than Cargo's `strip = true`, and `crates/riftshot/build.rs` passes `-Wl,-S` and `-Wl,-x` directly to Apple `ld64` in release builds. This keeps the single-file binary stripped while avoiding `rust-objcopy` `libLLVM.dylib` issues under wrapper environments.

## 6. Engineering & Documentation Standards (`AGENTS.md`)

- **Modular `<1000`-line limit**: Every Rust `.rs` source file must remain **`<= 1000` lines** after `cargo fmt --all`. Split cohesive subsystems into focused module directories (`annotate/`, `codec/`, `ffi/`, `settings/`, `update/`, `dialogs/`, `modern_ui/`, `overlay/`, `editor/`, `stitcher/`, `ui/`).
- **Strict `DESIGN.md` UI conformance**: All macOS (`DesignTokens.swift`, `DesignComponents.swift`) and Windows (`modern_ui::DesignTokens`, `DesignRadius`, `ButtonVisualStyle`, `AaSurface`) UI surfaces must draw exclusively from `DESIGN.md` color tokens (`#0066cc` / `#0071e3` / `#2997ff` single brand accent, `#ffffff` / `#f5f5f7` / `#fafafc` light surfaces, `#272729` / `#2a2a2c` / `#252527` / `#000000` dark tiles), the `300/400/600/700` weight ladder (no weight `500`), zero chrome drop-shadows (product-render shadow only), and `scale(0.95)` press feedback.
- **Complete English function signatures & docs**: Every Rust and Swift function must provide up-to-date English documentation specifying purpose, arguments/parameters, return value, errors/exceptions (`# Safety` for `unsafe fn`), and a call example.
- **No `unwrap()` in production code**: Workspace Clippy lints enforce `unwrap_used = "deny"`, `undocumented_unsafe_blocks = "deny"`, and `unsafe_op_in_unsafe_fn = "deny"`.
- **Single-file binary, zero external dynamic libraries, no vendor patches**: Prefer mature pure-Rust crates (`png`, `serde`, `thiserror`, `clap`) or pure-Rust implementations.
- **Synchronized documentation**: Whenever features, UI flows, C ABI symbols, or CLI options change, synchronously update `docs/index.md`, `docs/*.md`, `README.md`, `README.zh-CN.md`, `README.zh-TW.md`, and `README.ja.md`.

## 7. LAN Windows Build (`scripts/win_ci_loop.sh`)

macOS cannot link `x86_64-pc-windows-msvc` (`link.exe` is part of MSVC on Windows). `cargo clippy --target x86_64-pc-windows-msvc` only typechecks. `scripts/win_ci_loop.sh` runs `scripts/pre_commit_check.sh` first (shell syntax, `cargo fmt --all --check`, the `<= 1000`-line limit, host and Windows-target Clippy, strict macOS `swiftc`, `cargo test --locked`, and `cargo build --locked`). A failing local check does not push. It then copies the working tree to a dedicated LAN Gitea repository, force-pushes `ci/snapshot`, and waits for the workflow run of that commit.

The Windows run checks `cargo fmt --all --check`, runs `cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings`, runs `cargo test --locked --target x86_64-pc-windows-msvc`, and builds the release binary.

Keep the snapshot repository separate from the product remote. The script rewrites only `ci/snapshot` inside its private cache (`~/.cache/riftshot-win-ci` by default). It does not change the clone you develop in.

One-time setup:

- Enable Gitea Actions on `${GITEA_USER}/riftshot-ci` (`GITEA_REPO` overrides the name).
- Register `act_runner` on a Windows machine that has Rust and MSVC. The runner label must be `windows-host`, matching `.gitea/workflows/windows-build.yml`.
- The runner must be able to download `actions/checkout@v4` and `actions/upload-artifact@v3`, or `DEFAULT_ACTIONS_URL` must point at an internal mirror.
- Set `CARGO_HOME` and `CARGO_TARGET_DIR` on that Windows host to directories outside the job workspace. Otherwise every snapshot rebuilds from an empty cache.
- If the first push creates no run, set the CI repository default branch to `ci/snapshot`. Some Gitea versions only load workflow files from the default branch. The workflow file in the snapshot already triggers `push` to `ci/snapshot` and `v*.*.*` tags.
- Give the token permission to push and to read Actions. Export it as `GITEA_TOKEN` only. Do not put it in a remote URL or in this repository.

```bash
export GITEA_URL="http://127.0.0.1:3000"
export GITEA_USER="your-user"
export GITEA_TOKEN="your-token"
scripts/win_ci_loop.sh
```

`GITEA_URL` is an absolute `http` or `https` URL with no userinfo. Optional knobs: `WIN_CI_BRANCH` (default `ci/snapshot`; the workflow trigger must match), `WIN_CI_CACHE_DIR` (must stay outside the project tree), `WIN_CI_LOG_FILE` (default `/tmp/win-ci.log`), `WIN_CI_ARTIFACT_DIR` (default `dist-win/`), `POLL_INTERVAL`, `MAX_WAIT_SECONDS`. `--logs-only` skips artifact download.

The script sends tracked and untracked files that are not gitignored, and always drops `target/`, `dist/`, `dist-win/`, `.env`, `.envrc`, `*.pem`, `*.p12`, `*.pfx`, and `.cargo/credentials`. An unchanged tree still gets a new commit so the runner can be asked to build again. Job logs are written to `WIN_CI_LOG_FILE`. Zip artifacts replace `dist-win/*.zip` only after a successful download (`dist-win/` is gitignored).

Exit codes: `0` run succeeded and artifacts were saved (or `--logs-only`), `1` run failed, `2` timed out or no run matched the pushed commit, `3` run succeeded but artifacts were not downloaded.

Use a private CA by setting `GIT_SSL_CAINFO` and `CURL_CA_BUNDLE` to the same PEM. The script does not disable TLS verification.

The loop is the host gate plus one Windows run. It does not replace the tag release. It is one shot per invocation; run it again when you want another build.

