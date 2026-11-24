# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md)

**RiftShot** is a lightweight, single-file cross-platform screenshot, FastStone Capture-style annotation, and multi-image stitching tool built with **thin native platform shells (macOS / Windows)** over a **shared pure-Rust core library (`riftshot-core`)**.

## Highlights

- **Single-File Binary, Zero External Dynamic Libraries**: No Electron, no embedded browser, no external `libwebp`/`libjpeg`/`OpenSSL` `.dylib`/`.dll` files. On macOS, the Swift/AppKit/ScreenCaptureKit thin shell statically links directly with `riftshot-core` into one standalone `RiftShot` executable; on Windows, the Win32 shell compiles into one standalone `RiftShot.exe`.
- **Precision Multi-Monitor & High-DPI Rectangular Capture**:
  - Logical-to-physical DPI coordinate math prevents blur or offset across macOS Retina (`2x`/`3x`) and Windows Per-Monitor DPI v2 (`125%`/`150%`/`175%`).
  - Arbitrary drag directions, 8 corner/edge resize handles, arrow-key `1px` (`Shift+Arrow` `10px`) physical fine-tuning, `Space` panning, `Esc` cancel, `Enter`/double-click confirm, floating action toolbar (`Edit`, `Copy`, `Stitch+`, `Save`, `Cancel`), physical pixel dimension badge, `9×9` magnifier loupe, and `#RRGGBB` color picker (`C` to copy) on both macOS and Windows.
- **FastStone Capture-Style Lightweight Annotation Editor**:
  - Clickable 13-tool toolbar, native color picker, stroke/font size selector, scrollable canvas with live rubber-band preview, shapes (Rectangle, Rounded Rectangle, Ellipse, Line, Directional Arrow), Fluorescent Highlighter, Auto-Incrementing Step Numbers (`1, 2, 3...`), Text callouts (with optional background box and native CoreText / Win32 GDI CJK burn-in), and irreversible burn-in **Mosaic / Blur** redaction (rectangle & freehand brush).
  - Top-most hit-testing, move/resize/delete/Z-order controls, bounded 50-step Undo/Redo stack, clipboard copy, PNG/JPEG/WebP export, and one-click send to Stitcher.
- **FastStone Capture-Style Multi-Image Stitcher**:
  - Persistent interactive Stitcher window on both macOS and Windows with Vertical & Horizontal stitching, Start / Center / End alignment, configurable Gap, Padding, Background (Transparent, White, Dark Gray, Custom), and aspect-ratio-preserving Cross-Axis Resize (`Original`, `Match Max`, `Match Min`, `Match First`, `Fixed`).
  - Queue management (continuous `Capture+`, file import, reorder, remove, clear), live stitched preview, one-click `Copy` / `Open in Editor` / `Save...`, live dimension estimation, and **pre-allocation OOM memory guard**.
- **Pure-Rust Codecs & Headless CLI**:
  - Built-in lossless PNG, Baseline DCT JPEG, and lossless WebP (`VP8L`) encoding/decoding exposed through both the native GUI and CLI (`crop`, `annotate`, `stitch`, `convert`, `info`).

## Architecture Overview

```text
+-------------------------------------------------------------------+
|                     Thin Native Shell (GUI)                       |
|  [macOS: Swift / AppKit / ScreenCaptureKit / Carbon]              |
|  [Windows: Rust / Win32 / Per-Monitor DPI Aware v2 / GDI]         |
+---------------------------------+---------------------------------+
                                  | C ABI (`riftshot_core.h`) / Rust API
                                  v
+-------------------------------------------------------------------+
|                Shared Pure-Rust Core (`riftshot-core`)            |
|  capture_math | annotate | text_render | stitch | codec | ffi     |
+-------------------------------------------------------------------+
```

## Quick Start

### Install from GitHub Releases

Download the archive for your platform from **Releases**:

- **macOS (Apple Silicon, macOS 14+)**:
  ```bash
  tar -xzf RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz
  mv RiftShot.app /Applications/
  xattr -dr com.apple.quarantine /Applications/RiftShot.app
  open /Applications/RiftShot.app
  # Optional CLI link:
  sudo ln -sf /Applications/RiftShot.app/Contents/MacOS/RiftShot /usr/local/bin/RiftShot
  ```
- **Windows (x64)**:
  1. Extract `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip` (portable single-file `RiftShot.exe`, zero external DLLs).
  2. Double-click `RiftShot.exe` to run in the system tray, or add the folder to `PATH` for CLI usage.

### Build from Source

```bash
# Release single-file binary (target/release/RiftShot or RiftShot.exe)
scripts/local_build.sh --release

# Launch native tray app (macOS menu bar / Windows system tray)
./target/release/RiftShot

# Optional: package & launch macOS dist/RiftShot.app (recommended for independent Screen Recording permission)
scripts/build_macos_app.sh && open dist/RiftShot.app

# Optional: cross-check Windows Win32 shell from macOS/Linux
rustup target add x86_64-pc-windows-msvc && cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
```

> **macOS Screen Recording Permission Note**: Running the bare binary (`./target/release/RiftShot`) from a terminal attributes macOS Screen Recording permission to the **parent terminal app** (Terminal, iTerm2, Ghostty, VS Code, etc.), not the binary path itself. Either grant Screen Recording access to your terminal app, or launch `dist/RiftShot.app` via `open dist/RiftShot.app` so RiftShot manages its own permission entry (`dev.csan.riftshot`).

### Default Global Shortcuts

| Action | macOS | Windows |
| :--- | :--- | :--- |
| Capture Area → Editor | `⌥⌘A` | `Ctrl+Alt+A` |
| Capture Area → Stitcher Queue | `⌥⌘S` | `Ctrl+Alt+S` |

### Headless CLI Examples

```bash
# Inspect image metadata
./target/release/RiftShot info --input sample.png

# Crop a 2x Retina display screenshot using logical coordinates
./target/release/RiftShot crop --input display.png --output region.png \
  --scale 2.0 --x 100 --y 50 --width 640 --height 400

# Burn FastStone-style annotations from JSON onto a screenshot
./target/release/RiftShot annotate --input region.png --annotations notes.json --output annotated.webp

# Stitch multiple screenshots vertically with spacing, padding, and dark gray background
./target/release/RiftShot stitch --inputs shot1.png shot2.png \
  --direction vertical --alignment center --gap 10 --padding 16 \
  --background "#202225FF" --resize match-max --output stitched.png

# Convert between PNG, JPEG, and lossless WebP
./target/release/RiftShot convert --input stitched.png --output stitched.jpg --quality 90
```

## Documentation

Browse the full documentation index in [`docs/index.md`](./docs/index.md):

- [Architecture & Cross-Layer Contract](./docs/architecture.md)
- [C ABI & JSON Protocol Specification](./docs/ffi-abi.md)
- [User Guide (macOS, Windows, CLI)](./docs/user-guide.md)
- [Development & Build Guide](./docs/development.md)
- [Original Technical Design](./docs/design-goal.md)

## License

Licensed under the [BSD 3-Clause License](./LICENSE).
