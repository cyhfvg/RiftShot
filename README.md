# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md) | [繁體中文](./README.zh-TW.md) | [日本語](./README.ja.md)

**Capture crisp, annotate fast, stitch effortlessly.**

**RiftShot** is a lightweight, single-file cross-platform screenshot, annotation, and multi-image stitching tool built with **thin native platform shells (macOS / Windows)** over a **shared pure-Rust core library (`riftshot-core`)**.

> **Note**: This application was generated and written using AI.

<p align="center">
  <img src="./resources/Windows/png/icon_256x256.png" alt="RiftShot" width="128">
</p>

## Highlights

- **Single-File Binary, Embedded Multi-DPI Icons & Zero External Dynamic Libraries**:
  - No Electron, no embedded browser, and no external `libwebp`/`libjpeg`/`OpenSSL` `.dylib`/`.dll` files.
  - Multi-size macOS (`AppIcon.icns`, `16`–`1024` px) and Windows (`app_icon.ico`, `16`–`256` px) icons are compiled directly into the standalone `RiftShot` / `RiftShot.exe` executable, menu bar / system tray, window chrome, and About dialog.
- **Built-In `i18n` (`en` Default) + Compile-Time Extensibility**:
  - Ships with **English (`en`, default)**, **Simplified Chinese (`zh-CN`)**, **Traditional Chinese (`zh-TW`)**, and **Japanese (`ja`)**, switchable live at runtime without restarting.
  - Compile-time auto-discovery (`crates/riftshot-core/build.rs` + `RIFTSHOT_EXTRA_LOCALES_DIR` + automatic `"en"` fallback) lets contributors add new languages simply by dropping `resources/i18n/<code.json>` and rebuilding.
- **Customizable Keyboard Shortcuts**:
  - Click-to-record **Settings & Shortcuts** window on both macOS and Windows (plus `RiftShot settings` CLI) for customizing the seven OS-wide actions (`Capture Area`, `Capture & Add to Stitcher`, `Repeat Last Region`, `Capture Window`, `Scrolling Capture`, `Quick Pin`, `Pin Clipboard Image`), editor shortcuts (`Undo`, `Redo`, `Copy`, `Save`, `Send to Stitcher`, `Delete`), and the overlay color-copy key with conflict validation and live OS hotkey rebinding.
- **Precision Multi-Monitor & High-DPI Rectangular Capture**:
  - Logical-to-physical DPI coordinate math prevents blur or offset across macOS Retina (`2x`/`3x`) and Windows Per-Monitor DPI v2 (`125%`/`150%`/`175%`).
  - Arbitrary drag directions, 8 corner/edge resize handles, arrow-key `1px` (`Shift+Arrow` `10px`) fine-tuning, `Space` panning, post-selection right-aligned floating action toolbar (`Edit`, `Copy`, `Stitch+`, `Save`, `Pin`, `Cancel` — hidden during drag for zero visual distraction), physical dimension badge, `9×9` magnifier loupe, and `#RRGGBB` color picker.
  - **Delayed Capture** waits the Settings freeze delay (`0` / `3` / `5` / `10` seconds, default `3`), hides the countdown, then freezes the desktop and opens the same box-selection overlay. `Esc` cancels the countdown.
  - **Capture Window** and **Capture Control** freeze the desktop, highlight the front-most window or the control under the pointer, and confirm with a click or Enter.
  - **Repeat Last Region** silently re-captures the previous rectangle straight into the editor (falling back to interactive selection when none is saved), and **Scrolling Capture** selects a viewport once, injects wheel events with a capture-excluded progress HUD (`Esc` finishes early while keeping captured frames), stitches each step with overlap & sticky-chrome trimming, and opens the long screenshot in the editor. If the captured width changes, RiftShot tells you and stops instead of treating the frame as unchanged.
  - **Pin** keeps the confirmed crop in a `1px`-bordered always-on-top window. Hover reveals a titlebar for dragging and right-click (including while click-through); `⌘`/`Ctrl`+wheel steps opacity by 5% (`15`–`100%`) with a transient percentage badge while a plain wheel zooms; double-clicking the titlebar or pressing `M` folds the pin into a `140×28pt` capsule that restores the exact prior frame; `H`/`R`/`A` mark the pinned image up in place with a highlighter, box, or arrow (`⌘Z`/`Ctrl+Z` undoes the newest stroke, `Esc` leaves markup mode, and Copy/Save export the composited pixels); the context menu toggles a drop shadow and picks transparency (`100`/`80`/`60`/`40`/`20%`); dragging an edge or corner resizes it and the pointer switches to a resize cursor when it is within `6px` of that edge. Right-click toggles click-through and picks transparency (`100`/`80`/`60`/`40`/`20%`). Close and **Close All Pins** dismiss pin windows only and do not quit RiftShot. The macOS menu bar / Dock and Windows tray expose **Unlock Click-Through Pins** and **Close All Pins** whenever pins are active.
  - **History** is off by default. When **Keep Local History** is enabled, RiftShot keeps the newest screenshots (default 20, configurable `0`–`100`) as `riftshot-YYYYMMDD_HHMMSS.png` and opens one from the menu bar or tray.
  - **Quick Save** writes the confirmed crop straight into the Settings save folder using local wall-clock time (`Pictures/RiftShot` when empty, template `RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}` with `{index}` collision avoidance).
  - **Paste**, **Undoable Crop & Transforms**, and **Multi-Selection**: paste a clipboard image (`PNG`, 24/32-bit `CF_DIB`, or image file) into the editor or stitcher; undoably crop with the Crop tool, press `⌘R` / `Ctrl+R` to rotate 90 degrees clockwise, or `⌘F` / `Ctrl+F` to flip horizontally. On Windows and macOS, a drag to the far edge of the screenshot can include the last pixel row and column. A Shift-constrained crop, shape, line, or arrow started on that edge, or inside the last pixel, stays inside the screenshot. Clicking inside a hollow rectangle or ellipse selects it. Shift-click selects multiple annotations (faded black dashed outline; lines and arrows are dashed along the stroke). On Windows, Select-dragging with Beautify, or Shift-dragging a second mark, keeps the painted pixels with the selection during the drag and at the drop location after release. A single selection shows resize handles on that outline immediately after drawing, and hovering a handle or border switches the cursor. On Windows, the handle hit area grows with display DPI so a high-DPI handle stays clickable after hover enlarges it. When neighboring handle hit areas overlap, the nearest handle wins. Hovering an unselected annotation draws a lighter dashed preview. Arrow keys nudge the selection by 1 pixel (`Shift` for 10). Dragging a text or callout handle tracks the pointer, keeps the size between 8px and 200px, and re-rasterizes on release so the glyphs stay sharp. Dragging a step-badge handle scales the circle and label and does not shrink a badge that is already larger than 96px. Double-clicking text or a callout reopens the inline editor even if another tool is active; Delete removes all selected items in one undo step, and `⌘C` / `Ctrl+C` duplicates a multi-selection and copies while the bottom-bar **Copy** button copies without mutating the canvas. Restyling a selected highlighter keeps its translucent tint; changing the stroke chip remaps the nib width. On macOS, selecting a shape syncs the toolbar, and a color-only edit keeps dash and stroke width. A delayed text restyle stays on the annotation that was selected when the style changed, and a finished restyle is not written again on the next tab switch or save. A new capture or a selection drag commits that restyle first. On macOS, a Beautify drag or a multi-selection drag keeps following the pointer through release and undoes as one move. A single unframed drag still patches the canvas in place, and adding a capture or turning Beautify on keeps the mark at its new position. A queued text restyle that lands during a new stroke leaves that stroke intact. Undo, redo, delete, rotate, and flip cancel that unfinished stroke or drag, and a Beautify frame change that resizes the canvas does the same. On Windows, changing color, stroke, or dash redraws the canvas immediately. A mixed selection keeps each mark's other attributes. Changing stroke or dash does not rewrite a selected text or callout, a color change recolors every selected text or callout without changing its font, recoloring text together with a shape is one undo step, and the callout style chip follows the selected callout after a click, a marquee, a tab switch, or undo and redo, and the next click advances from that callout's own preset. Undo, redo, and a Windows marquee also restore font, size, color, stroke, and dash onto the style chips; macOS undo and redo do the same. Mosaic and blur size chips set strength from `1` to `32`. Each mosaic cell is an opaque tile from a fixed checkerboard; its color depends only on the cell's grid position, not on the pixels it covers, so the masked region is identical for any source image.
- **Single-Window Multi-Tab Annotation Editor & Zoomable Multi-Image Stitcher**:
  - **Single Shared Editor with Panel Tabs**: Capturing multiple screenshots opens each capture as a new tab inside one Editor window (with independent 50-step Undo/Redo per tab, drag-to-reorder, and `×` / `⌘W` / `Ctrl+W` tab close), plus a **Stitch Tabs** button (enabled at 2+ tabs) that sends all open tabs directly into the Stitcher. **Send to Stitcher** and **Stitch Tabs** keep each tab's Beautify frame. Copy or Save during an annotation drag marks that moment clean; continuing the same drag and closing the tab asks to save the later movement. On macOS, Quit, `⌘Q`, and a manual update ask once about every unsaved tab, including unfinished in-place text; Cancel keeps the app open.
  - **Editor Canvas Zoom & Pan**: Pinch or `⌘`+scroll on macOS, and `Ctrl`+wheel on Windows, zoom around the pointer. `⌘+` / `⌘-` / `⌘0` / `⌘1` (`Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+1`) zoom in, out, fit, or 100%. Space-drag or the middle button pans. Each tab remembers its own zoom. Copy and Save stay at full resolution.
  - **Dedicated Line Style, Text Font Family & Font Size**: Localized **Solid / Dashed** stroke style plus independent Font Family and Font Size selectors (presets `12px`–`72px`, typed or handle sizes `8px`–`200px`, custom entry on macOS) for crisp native CoreText / Win32 GDI ASCII & CJK text rendering, including live re-styling of selected Text annotations.
  - **Zoomable Stitcher Thumbnail Preview (No Quality Loss)**: Displays multi-image stitches as a proportional **Fit** thumbnail by default so tall/wide stitches never stretch the window, with `−`/`+`/`Fit`/`100%`/pinch/wheel zoom and drag-pan while preserving full lossless pixel resolution on Copy, Edit, and Save. Closing the Stitcher window automatically clears its queue history so the next `Stitch+` session starts fresh (while `Capture+` temporarily hides the window and keeps the active queue). After a macOS drag-and-drop reorder, the moved row stays selected. Gap and other layout edits refresh the preview from cached overlap-trimmed pixels; changing the queue or Overlap rebuilds that cache.
  - **Overlap-Aware Stitching**: the **Overlap** control switches between keeping every pixel and auto-trimming the rows shared by consecutive scrolled screenshots before they are stitched. Auto trim is available only for vertical stitches; the control is unavailable in horizontal mode.
  - **macOS Single-Instance Dynamic Dock Icon**: Shows **strictly one** RiftShot icon in the macOS Dock & `⌘Tab` switcher whenever standalone windows (Editor, Stitcher, Settings, About) are open, complete with localized native `Window` menu and Dock reopen, and hides again once all standalone windows close while staying resident in the menu bar.
  - **Unified Apple Museum-Gallery UI (`DESIGN.md`)**: Every macOS (`DesignTokens.swift` / `DesignComponents.swift`) and Windows (`modern_ui` SDF `AaSurface`) surface shares one cohesive theme-independent light design language — harmonious `#ffffff` / `#f5f5f7` Parchment chrome and Editor canvas, `#fafafc` Pearl capsules (`3px #f0f0f0` ring), single Action Blue accent (`#0066cc` / `#0071e3` / `#2997ff`), flat `18px` utility cards with zero chrome shadows, signature product-imagery shadow on screenshots & icons, full-pill configurator chips & text inputs, `2px #0071e3` keyboard focus rings, and `scale(0.95)` press feedback.
  - **Inline Text & Callout Editing**: Choosing **Text** or **Callout** opens a borderless multi-line editor exactly where the annotation lands instead of a modal prompt — `Enter` inserts a newline, `⌘`/`Ctrl+Enter` commits, `Esc` cancels, and clicking elsewhere commits non-empty text. On Windows, committing keeps the typed text on the canvas with the other annotations. Switching tabs, closing, copying, saving, sending the image to the Stitcher, choosing Windows tray **Quit**, clicking Windows **Update Now**, or relaunching after a Windows Software Update commits that in-place editor first, including unfinished Windows IME composition kept once on the original screenshot. Cancel on that unsaved-edits prompt keeps RiftShot open and, for **Update Now**, leaves the installed binary unchanged. On macOS, clicking a font, size, color, or callout chip while re-editing keeps that overlay focused and updates the live text. Callout bubbles point their tail at the control you dragged from.
  - **19 Editor Tools**: `Select`, `Spotlight`, `Mask`, `Crop`, `Rect`, `Round`, `Ellipse`, `Line`, `Arrow`, `Pen`, `Eraser` (restores underlying base-image pixels), `Highlighter`, `1,2,3`, `Text`, `Callout`, `Mosaic Rect/Brush`, and `Blur Rect/Brush`, plus vertical/horizontal stitching with cross-axis scaling and **pre-allocation OOM memory guard**.
- **Manual-Only Software Updates (macOS TCC Permission Preservation & Pure-Rust SHA-256)**:
  - **Zero automatic background checks or silent updates**: triggered exclusively via **About RiftShot** → **Check for Updates...** → **Update Now** (macOS & Windows) or `RiftShot update --check` / `--apply`.
  - Uses native OS HTTPS (`URLSession` on macOS, `WinHTTP` on Windows), pure-Rust FIPS 180-4 SHA-256 verification against `SHA256SUMS.txt`, and pure-Rust in-process ZIP extraction on Windows (zero `PowerShell`/`tar.exe`/`cmd.exe` dependency) with atomic in-place replacement & automatic rollback.
  - On macOS, stable Designated Requirement signing (`designated => identifier "dev.csan.riftshot"`) or Developer ID signing preserves **Screen Recording** TCC permissions across updates so you do not need to re-authorize after upgrading.
- **Pure-Rust Codecs, Output Quality Preferences & Headless CLI**:
  - Built-in lossless RGB/RGBA PNG, visually lossless 256-color indexed PNG8 (edge-preserving quantization at original resolution), Baseline DCT JPEG, and lossless WebP (`VP8L`) exposed through both GUI and CLI (`crop`, `annotate`, `stitch`, `beautify`, `convert`, `info`, `about`, `settings`, `update`).
  - Independent **Copy Quality** (defaults to **Compressed Copy**) and **Save Quality** (defaults to **Original Save**) preferences in **Settings**, with zero extra clicks for everyday use, **hold `⌥` (macOS) / `Alt` (Windows) + click** for one-shot override, status-bar size feedback, and an inline quick toggle in the macOS Save panel.

## Architecture Overview

```text
+-------------------------------------------------------------------+
|                     Thin Native Shell (GUI)                       |
|  [macOS: Swift / AppKit / ScreenCaptureKit / Carbon]              |
|  [Windows: Rust / Win32 / Per-Monitor DPI v2 / SDF modern_ui]     |
+---------------------------------+---------------------------------+
                                  | C ABI (`riftshot_core.h`) / Rust API
                                  v
+-------------------------------------------------------------------+
|                Shared Pure-Rust Core (`riftshot-core`)            |
| capture_math | annotate | stitch | codec | i18n | settings | update | ffi |
+-------------------------------------------------------------------+
```

## Quick Start

### Install from GitHub Releases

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

# Optional: package & launch macOS dist/RiftShot.app (with AppIcon.icns & independent TCC entry)
scripts/build_macos_app.sh && open dist/RiftShot.app

# Optional: cross-check Windows Win32 shell from macOS/Linux
rustup target add x86_64-pc-windows-msvc && cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
```

> macOS cannot link `x86_64-pc-windows-msvc` (`link.exe` is Windows-only). The Clippy target check above does not produce `RiftShot.exe`. Contributors with a LAN Gitea Windows runner build that binary with `scripts/win_ci_loop.sh`, which loads `scripts/ci.env` and waits for the Windows format, Clippy, test, and release build (persistent `CARGO_TARGET_DIR` and sccache). Run `scripts/pre_commit_check.sh` first when you want the local gate. See [`docs/development.md`](docs/development.md).

> **macOS Screen Recording Permission Note**: Running `./target/release/RiftShot` directly from a terminal attributes Screen Recording permission to the **parent terminal app**. Grant Screen Recording access to your terminal app, or launch `dist/RiftShot.app` via `open dist/RiftShot.app` so RiftShot uses its own TCC entry (`dev.csan.riftshot`).

### Default Shortcuts (Customizable in Settings)

| Action | Default macOS | Default Windows |
| :--- | :--- | :--- |
| Capture Area → Editor | `⌃⌘A` | `Ctrl+Alt+A` |
| Capture Area → Stitcher Queue | `⌃⌘S` | `Ctrl+Alt+S` |
| Editor: Undo / Redo | `⌘Z` / `⇧⌘Z` | `Ctrl+Z` / `Ctrl+Y` |
| Editor: Copy / Save / Send to Stitcher | `⌘C` / `⌘S` / `⌘T` | `Ctrl+C` / `Ctrl+S` / `Ctrl+T` |
| Overlay: Copy Hovered `#RRGGBB` | `C` | `C` |

### Headless CLI Examples

```bash
# Manually check for updates or verify & apply in-place (never automatic)
./target/release/RiftShot update --check
./target/release/RiftShot update --apply

# Display About info & manage language, history, login item, and shortcut settings
./target/release/RiftShot about --lang en
./target/release/RiftShot settings --list-languages
./target/release/RiftShot settings --set-language zh-CN --set-history-enabled true --set-shortcut capture-area="Ctrl+Shift+A"

# Inspect image metadata
./target/release/RiftShot info --input sample.png

# Crop a 2x Retina display screenshot using logical coordinates
./target/release/RiftShot crop --input display.png --output region.png \
  --scale 2.0 --x 100 --y 50 --width 640 --height 400

# Burn annotations from JSON onto a screenshot
./target/release/RiftShot annotate --input region.png --annotations notes.json --output annotated.webp

# Beautify a screenshot with padding, rounded corners, backdrop preset, and shadow toggle
./target/release/RiftShot beautify --input region.png --output framed.png \
  --padding 64 --radius 16 --backdrop dark --shadow true --aspect wide

# Stitch multiple screenshots vertically with spacing, padding, and dark gray background
./target/release/RiftShot stitch --inputs shot1.png shot2.png \
  --direction vertical --alignment center --gap 10 --padding 16 \
  --background "#202225FF" --resize match-max --output stitched.png

# Convert between PNG (original or PNG8 --png-compressed), JPEG, and lossless WebP
./target/release/RiftShot convert --input stitched.png --output stitched.jpg --quality 90
```

## Documentation

Browse the full documentation index in [`docs/index.md`](./docs/index.md):

- [Architecture & Cross-Layer Contract](./docs/architecture.md)
- [Design System Specification (`DESIGN.md`)](./DESIGN.md)
- [C ABI & JSON Protocol Specification](./docs/ffi-abi.md)
- [User Guide (macOS, Windows, Shortcuts, i18n, CLI)](./docs/user-guide.md)
- [Development & Build Guide](./docs/development.md)
- [Full Codebase Review & Remediation Plan](./docs/full-codebase-review.md)
- [Codebase Review & UX Fix Plan](./docs/code-review-report.md)
- [Feature Roadmap (FEAT-01–FEAT-06 shipped in 0.2.x)](./docs/feature-roadmap.md)
- [Post-Implementation Diff Review & Verification Checklist](./docs/post-impl-diff-review.md)
- [Adding New `i18n` Languages](./resources/i18n/README.md)

## About & License

- **Author**: `cSan`
- **Repository**: <https://github.com/cyhfvg/RiftShot>
- **License**: [BSD 3-Clause License](./LICENSE)
