# RiftShot User Guide

## 1. Installing Release Artifacts

### macOS (Apple Silicon, macOS 14+)

Release asset: `RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz` (contains `RiftShot.app` with bundled `AppIcon.icns`).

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

Release asset: `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip` (portable single-file `RiftShot.exe` with embedded multi-DPI application icon).

1. Unzip to any directory (e.g. `C:\Tools\RiftShot`). No installer or external DLLs are needed.
2. Double-click `RiftShot.exe` to start in the Windows system tray (console detaches automatically).
3. Optional: add the directory to `PATH` to invoke `RiftShot.exe` CLI subcommands, or create a shortcut in `shell:startup` (`Win+R` → `shell:startup`) to launch automatically at Windows login.

## 2. Launching from a Local Build

Run the single-file `RiftShot` binary with no arguments (or `RiftShot gui`):

```bash
./RiftShot
```

- **macOS**: Resides in the top menu bar with the embedded RiftShot icon. Screen Recording access is validated live via `ScreenCaptureKit` when capturing:
  - **Launched from a terminal** (`./target/release/RiftShot`): macOS TCC attributes Screen Recording permission to the **parent terminal app** (Terminal / iTerm2 / Ghostty / Warp / VS Code). Grant Screen Recording permission to that terminal app, or launch `dist/RiftShot.app` via `./scripts/build_macos_app.sh && open dist/RiftShot.app` so RiftShot runs under its own TCC bundle (`dev.csan.riftshot`).
- **Windows**: Resides in the Windows notification area (system tray) with the embedded RiftShot icon and Per-Monitor DPI Aware v2 enabled.

## 3. Multi-Language Support (`i18n`)

RiftShot defaults to **English (`en`)** and ships with 4 built-in languages:
- **English (`en`)** — Default
- **简体中文 (`zh-CN`)** — Simplified Chinese
- **繁體中文 (`zh-TW`)** — Traditional Chinese
- **日本語 (`ja`)** — Japanese

Switch languages live at any time without restarting:
- **Menu Bar / System Tray**: Open the **Language** submenu and select a language.
- **Settings & Shortcuts Window**: Choose a language from the **Interface Language** dropdown. All open Editor, Stitcher, About, Settings, and menu labels refresh immediately and persist to `settings.json`.

## 4. Default & Customizable Keyboard Shortcuts

Open **Settings & Shortcuts...** from the macOS menu bar or Windows tray menu, click any shortcut pill, and press your desired key combination (`Esc` cancels recording; **Reset to Defaults** restores factory bindings).

| Action | Default macOS | Default Windows | Scope |
| :--- | :--- | :--- | :--- |
| Capture Area (→ Editor) | `⌥⌘A` | `Ctrl+Alt+A` | Global |
| Capture & Add to Stitcher | `⌥⌘S` | `Ctrl+Alt+S` | Global |
| Undo | `⌘Z` | `Ctrl+Z` | Editor |
| Redo | `⇧⌘Z` | `Ctrl+Y` (also `Ctrl+Shift+Z`) | Editor |
| Copy Annotated Image | `⌘C` | `Ctrl+C` | Editor |
| Save Annotated Image | `⌘S` | `Ctrl+S` | Editor |
| Send to Stitcher | `⌘T` | `Ctrl+T` | Editor |
| Delete Selected Annotation | `⌫` (`Backspace`) | `Delete` | Editor |
| Copy Hovered Pixel `#RRGGBB` | `C` | `C` | Capture Overlay |

- Global shortcuts require at least one modifier (`Ctrl`, `Alt`/`Option`, `Shift`, `Cmd`/`Win`) unless bound to `F1`–`F12`, and are rebound live with the OS as soon as you click **Save & Apply**.

## 5. Rectangular Selection Overlay Controls

| Input | Behavior |
| :--- | :--- |
| **Click & Drag (any direction)** | Create a rectangular selection on any connected monitor |
| **Drag 8 Corner / Edge Handles** | Resize the active selection |
| **Drag Inside Selection** | Move the selection box |
| **Hold `Space` + Move Mouse** | Pan selection smoothly while preserving exact size |
| **Arrow Keys (`↑ ↓ ← →`)** | Fine-tune selection by **`1` physical pixel** |
| **`Shift` + Arrow Keys** | Fine-tune selection by `10` physical pixels |
| **`C` (customizable)** | Copy hovered pixel's `#RRGGBB` color code from the `9×9` magnifier loupe |
| **`Enter` or Double-Click** | Confirm selection using the active mode (Edit / Add to Stitch) |
| **`Esc` (or Right-Click on Windows)** | Cancel capture |
| **Floating Action Toolbar** | Appears cleanly after selection/drag ends (hidden while dragging or panning), right-aligned below/above selection: **Edit**, **Copy**, **Stitch+**, **Save**, **Cancel** |

## 6. Modern macOS-Aligned Annotation Editor (macOS & Windows)

- **Design Alignment**: Both macOS and Windows present a sleek modern toolbar with recessed segmented 13-tool capsules, a circular color swatch pill, a rounded popover size selector (`2px`–`22px`), a `#1E2127` dark studio canvas with live dashed rubber-band previews, and a clean bottom action/status bar.
- **13 Tools**: `Select`, `Rect`, `Round`, `Ellipse`, `Line`, `Arrow`, `Highlighter`, `Step Number (1,2,3)`, `Text` (with CJK/Unicode burn-in via CoreText / Win32 GDI), `Mosaic Rect`, `Mosaic Brush`, `Blur Rect`, and `Blur Brush` (redactions burn irreversibly into exported pixels).
- **History & Export**: 50-step Undo/Redo, Z-order (**Front** / **Back**), **Copy**, **Send to Stitcher**, and **Save...** (`PNG` / `JPEG` / `WebP`).

## 7. Modern Multi-Image Stitcher (macOS & Windows)

- **Elevated Card Sidebar + Studio Preview**: Left sidebar features elevated rounded **Queue** and **Parameters** cards; right pane features a live dimension/memory summary bar, a dark `#1E2127` studio preview canvas (with checkerboard transparency visualization), and rounded **Refresh** / **Copy** / **Open in Editor** / **Save...** pills.
- **Queue Management**: Continuous `Capture+` (temporarily hides the Stitcher window while capturing), multi-file import, **pointer drag-and-drop row reordering** (plus **Up** / **Down** buttons), remove, and clear.
- **Modern Popover & Stepper Controls**: Direction (`Vertical` / `Horizontal`), Alignment (`Start` / `Center` / `End`), Cross-Axis Resize (`Original` / `Match Max` / `Match Min` / `Match First`), `[ - | px | + ]` steppers for `Gap` and `Padding` (click the center readout to type exact pixel values), Background preset + custom color swatch, and pre-allocation **OOM memory guard**.

## 8. About RiftShot

Choosing **About RiftShot** from the menu bar / system tray (or running `RiftShot about`) displays the application icon and strictly the 5 core project fields:
- **Software Name**: `RiftShot`
- **Version**: `0.1.3`
- **Slogan**: Localized one-sentence slogan
- **Author**: `cSan`
- **Repository**: Clickable link to `https://github.com/cyhfvg/RiftShot`

## 9. Headless CLI Reference

```bash
# Display About metadata (localized)
RiftShot about --lang zh-CN

# Inspect or update language & keyboard shortcuts from the CLI
RiftShot settings --list-languages
RiftShot settings
RiftShot settings --set-language ja
RiftShot settings --set-shortcut capture-area="Ctrl+Shift+A" --set-shortcut editor-copy="Ctrl+C"
RiftShot settings --reset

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
