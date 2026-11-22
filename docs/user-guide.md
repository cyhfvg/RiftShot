# RiftShot User Guide

## 1. Installing Release Artifacts

### macOS (Apple Silicon, macOS 14+)

Release asset: `RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz` (contains `RiftShot.app`).

```bash
tar -xzf RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz
mv RiftShot.app /Applications/
# Clear Gatekeeper quarantine for ad-hoc signed release builds:
xattr -dr com.apple.quarantine /Applications/RiftShot.app
open /Applications/RiftShot.app
```

- On first capture (`⌥⌘A`), grant **RiftShot** access in **System Settings → Privacy & Security → Screen Recording** and reopen the app.
- To also use the CLI from any terminal:
  ```bash
  sudo ln -sf /Applications/RiftShot.app/Contents/MacOS/RiftShot /usr/local/bin/RiftShot
  ```

### Windows (x64)

Release asset: `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip` (portable single-file `RiftShot.exe`).

1. Unzip to any directory (e.g. `C:\Tools\RiftShot`). No installer or external DLLs are needed.
2. Double-click `RiftShot.exe` to start in the Windows system tray (console detaches automatically).
3. Optional: add the directory to `PATH` to invoke `RiftShot.exe` CLI subcommands, or create a shortcut in `shell:startup` (`Win+R` → `shell:startup`) to launch automatically at Windows login.

## 2. Launching from a Local Build

Run the single-file `RiftShot` binary with no arguments (or `RiftShot gui`):

```bash
./RiftShot
```

- **macOS**: Resides in the top menu bar (`camera.viewfinder` icon). Screen Recording access is validated live via `ScreenCaptureKit` when capturing:
  - **Launched from a terminal** (`./target/release/RiftShot`): macOS TCC attributes Screen Recording permission to the **parent terminal app** (Terminal / iTerm2 / Ghostty / Warp / VS Code), not the bare CLI binary. Grant Screen Recording permission to that terminal app (then quit and reopen the terminal).
  - **Launched as a standalone app** (`./scripts/build_macos_app.sh && open dist/RiftShot.app`): RiftShot runs as its own TCC responsible app (`dev.csan.riftshot`) independent of any terminal. If you rebuild after granting permission, remove the stale entry (`-`) and re-add `dist/RiftShot.app` (`+`) in **System Settings → Privacy & Security → Screen Recording**.
- **Windows**: Resides in the Windows notification area (system tray) with Per-Monitor DPI Aware v2 enabled.

## 3. Global Shortcuts

| Action | macOS Shortcut | Windows Shortcut |
| :--- | :--- | :--- |
| Capture Rectangular Area (→ Editor) | `⌥⌘A` (`Option+Command+A`) | `Ctrl+Alt+A` |
| Capture & Add to Stitcher Queue | `⌥⌘S` (`Option+Command+S`) | `Ctrl+Alt+S` |

If another application already holds a shortcut, RiftShot warns gracefully and remains fully usable via its tray menu.

## 4. Rectangular Selection Overlay Controls

| Input | Behavior |
| :--- | :--- |
| **Click & Drag (any direction)** | Create a rectangular selection on any connected monitor |
| **Drag 8 Corner / Edge Handles** | Resize the active selection |
| **Drag Inside Selection** | Move the selection box |
| **Hold `Space` + Move Mouse** | Pan selection smoothly while preserving exact size |
| **Arrow Keys (`↑ ↓ ← →`)** | Fine-tune selection by **`1` physical pixel** |
| **`Shift` + Arrow Keys** | Fine-tune selection by `10` physical pixels (macOS) |
| **`C`** | Copy hovered pixel's `#RRGGBB` color code from the magnifier loupe |
| **`Enter` or Double-Click** | Confirm selection using the active mode (Edit / Add to Stitch) |
| **`Esc`** | Cancel capture |
| **Floating Toolbar (macOS)** | Quick actions: **Edit**, **Copy**, **Stitch+**, **Save**, **Cancel** |

## 5. FastStone Capture-Style Annotation Editor

Supported primitives:
- **Select**: Click any annotation to select, drag to move, press `Delete`/`Backspace` to remove, use **Front** / **Back** to adjust Z-order.
- **Shapes**: Rectangle, Rounded Rectangle, Ellipse, Line, Directional Arrow.
- **Highlighter**: Semi-transparent fluorescent pen preserving dark text legibility.
- **Step Numbers (`1, 2, 3...`)**: Click anywhere to drop auto-incrementing numbered badges.
- **Text**: Add single- or multi-line callouts with customizable font size, color, and optional rounded background box (supports CJK/Unicode on macOS via CoreText burn-in).
- **Redaction (Burn-In)**: Mosaic Rect, Mosaic Brush, Blur Rect, Blur Brush — irreversibly burned into output pixels when copied or saved.
- **History**: Bounded 50-step Undo (`⌘Z` / `Ctrl+Z`) and Redo (`⇧⌘Z` / `Ctrl+Y`).
- **Output**: Copy to clipboard (`⌘C` / `Ctrl+C`), Save as **PNG / JPEG / WebP** (`⌘S` / `Ctrl+S`), or **Send to Stitcher** (`Ctrl+T` on Windows).

## 6. FastStone Capture-Style Multi-Image Stitcher

- **Queue Management**: Add continuous captures (`Capture+` / `⌥⌘S` / `Ctrl+Alt+S`), import external PNG/JPEG/WebP files, reorder via **Up**/**Down** or drag-and-drop, delete, or clear.
- **Layout Controls**: Vertical or Horizontal direction; Start / Center / End alignment; Gap (`px`); Padding (`px`); Background (White, Dark Gray, Transparent, or Custom); Cross-axis resize strategy (`Original`, `Match Max`, `Match Min`, `Match First`).
- **OOM Memory Protection**: Output dimensions and estimated raw RGBA footprint are computed live before allocating pixels. Oversized layouts are intercepted with a clear warning banner.

## 7. Headless CLI Reference

```bash
# Inspect image format and dimensions as JSON
RiftShot info --input screenshot.png

# DPI-aware logical crop (2x Retina framebuffer)
RiftShot crop --input display.png --output region.png \
  --origin-x 0 --origin-y 0 --scale 2.0 \
  --x 100 --y 80 --width 600 --height 400

# Burn structured annotations from JSON onto an image
RiftShot annotate --input region.png --annotations notes.json --output annotated.webp

# Stitch multiple screenshots vertically with dark gray padding & memory cap
RiftShot stitch \
  --inputs shot1.png shot2.png shot3.webp \
  --direction vertical --alignment center \
  --gap 12 --padding 16 --background "#202225FF" \
  --resize match-max --output combined.png

# Convert between PNG, JPEG, and lossless WebP
RiftShot convert --input combined.png --output combined.jpg --quality 90
```
