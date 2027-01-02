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

- On first capture (`⌃⌘A`), grant **RiftShot** access in **System Settings → Privacy & Security → Screen Recording** and reopen the app.
- To also use the CLI from any terminal:
  ```bash
  sudo ln -sf /Applications/RiftShot.app/Contents/MacOS/RiftShot /usr/local/bin/RiftShot
  ```

### Windows (x64)

Release asset: `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip` (portable single-file `RiftShot.exe` with embedded multi-DPI application icon).

1. Unzip to any directory (e.g. `C:\Tools\RiftShot`). No installer or external DLLs are needed.
2. Double-click `RiftShot.exe` to start in the Windows system tray with no console window. CLI subcommands from an existing terminal still print in that terminal.
3. Optional: add the directory to `PATH` to invoke `RiftShot.exe` CLI subcommands, or create a shortcut in `shell:startup` (`Win+R` → `shell:startup`) to launch automatically at Windows login.

## 2. Launching from a Local Build

Run the single-file `RiftShot` binary with no arguments (or `RiftShot gui`):

```bash
./RiftShot
```

- **macOS**: Resides in the top menu bar with the embedded RiftShot icon. Whenever any standalone window (**Editor**, **Stitcher**, **Settings**, **Software Update**, or **About**) is open or minimized, RiftShot dynamically displays **one single application icon** in the macOS Dock and `⌘Tab` app switcher (plus a native `Window` menu and Dock right-click menu) so switching back from other applications is effortless; closing all standalone windows hides the Dock icon again while keeping RiftShot active in the menu bar. Launching RiftShot while it is already running activates the existing single system instance automatically.
  - **Screen Recording Permission Note (Terminal Launches)**: Running `./target/release/RiftShot` directly from a terminal attributes Screen Recording permission to the **parent terminal app** (Terminal / iTerm2 / Ghostty / Warp / VS Code). Grant Screen Recording permission to that terminal app, or launch `dist/RiftShot.app` via `./scripts/build_macos_app.sh && open dist/RiftShot.app` so RiftShot runs under its own TCC bundle (`dev.csan.riftshot`).
- **Windows**: Resides in the Windows notification area (system tray) with the embedded RiftShot icon and Per-Monitor DPI Aware v2 enabled. Choosing **Quit** from the tray first checks every unsaved Editor tab, including in-progress inline text. **Cancel** or a cancelled save keeps RiftShot open. **Update Now** runs the same check before download or executable replacement; **Cancel** or a cancelled save leaves the installed binary unchanged.

## 3. Multi-Language Support (`i18n`)

RiftShot defaults to **English (`en`)** and ships with 4 built-in languages:
- **English (`en`)** — Default
- **简体中文 (`zh-CN`)** — Simplified Chinese
- **繁體中文 (`zh-TW`)** — Traditional Chinese
- **日本語 (`ja`)** — Japanese

Switch languages live at any time without restarting:
- **Menu Bar / System Tray**: Open the **Language** submenu and select a language.
- **Settings & Shortcuts Window**: Choose a language from the **Interface Language** dropdown, and configure **Copy Quality Preference** (**Compressed Copy** default / **Original Copy**) and **Save Quality Preference** (**Original Save** default / **Compressed Save**). All open Editor, Stitcher, About, Settings, and menu labels refresh immediately and persist to `settings.json`.
- **Zero-Extra-Click Quality Control & Temporary Override**:
  - **Normal Click / Shortcut**: Executes using your saved default preference (default: **Compressed Copy** using visually lossless 256-color PNG8 at original resolution + **Original Save** using pixel-exact lossless PNG).
  - **Hold `⌥ Option` (macOS) or `Alt` (Windows) while clicking Copy / Save**: Temporarily inverts the quality mode for that single action without changing your saved preference (shown in button tooltips / status hints).
  - **macOS Save Panel Quick Toggle**: The `NSSavePanel` footer includes an inline **Compressed / Original** chip pair pre-selected to the active save preference so you can override it inside the Save dialog with zero extra clicks when keeping the default.
  - **Status Bar Size Feedback**: After Copy or Save in the Editor or Stitcher, the status bar reports both the mode used and the resulting byte size (e.g. `Copied (Compressed, 148 KB)`).

## 4. Default Keyboard Shortcuts

Fourteen actions are customizable in **Settings & Shortcuts** and `RiftShot settings --set-shortcut`: the seven global capture actions, editor Undo / Redo / Copy / Save / Send to Stitcher / Delete, and overlay color copy. Zoom, tab close, rotate, and flip stay on the fixed bindings listed below.

Open **Settings & Shortcuts...** from the macOS menu bar or Windows tray menu, click any shortcut pill, and press your desired key combination (`Esc` cancels recording; **Reset to Defaults** restores factory bindings).

| Action | Default macOS | Default Windows | Scope |
| :--- | :--- | :--- | :--- |
| Capture Area (→ Editor) | `⌃⌘A` | `Ctrl+Alt+A` | Global |
| Capture & Add to Stitcher | `⌃⌘S` | `Ctrl+Alt+S` | Global |
| Repeat Last Region | `⌃⌘R` | `Ctrl+Alt+R` | Global |
| Capture Window | `⌃⌘W` | `Ctrl+Alt+W` | Global |
| Scrolling Capture (long screenshot) | `⌃⌘L` | `Ctrl+Alt+L` | Global |
| Quick Pin (last region → pin window) | `⌃⌘P` | `Ctrl+Alt+P` | Global |
| Pin Clipboard Image | `⌃⇧⌘V` | `Ctrl+Alt+V` | Global |
| Undo | `⌘Z` | `Ctrl+Z` | Editor |
| Redo | `⇧⌘Z` | `Ctrl+Y` (also `Ctrl+Shift+Z`) | Editor |
| Copy Annotated Image (or Duplicate Multi-Selection + Copy) | `⌘C` | `Ctrl+C` | Editor |
| Save Annotated Image | `⌘S` | `Ctrl+S` | Editor |
| Send to Stitcher | `⌘T` | `Ctrl+T` | Editor |
| Close Active Panel Tab | `⌘W` | `Ctrl+W` | Editor |
| Rotate 90° Clockwise / Flip Horizontal | `⌘R` / `⌘F` | `Ctrl+R` / `Ctrl+F` | Editor |
| Zoom In | `⌘+` | `Ctrl++` | Editor |
| Zoom Out | `⌘-` | `Ctrl+-` | Editor |
| Zoom to Fit | `⌘0` | `Ctrl+0` | Editor |
| Zoom to 100% | `⌘1` | `Ctrl+1` | Editor |
| Delete Selected Annotation(s) | `⌫` (`Backspace`) | `Delete` | Editor |
| Copy Hovered Pixel `#RRGGBB` | `C` | `C` | Capture Overlay |

- Every capture remembers the confirmed rectangle, so **Repeat Last Region** and **Quick Pin** reopen the overlay preloaded with it. The first run after installation has no remembered region and falls back to a normal selection drag.
- **Scrolling Capture** freezes the desktop, lets you box-select the viewport, then scrolls that region with synthetic wheel events and appends each step into a stitched long screenshot, stopping as soon as the content stops moving. If the captured width changes mid-session, or a resolution change makes the original region no longer fit the desktop, both Windows and macOS tell you the width changed and stop, keeping the frames gathered so far. On Windows, the kept frames open first, and the width-change notice appears after any selection overlay has closed. Both platforms open the result in the editor after at most 60 frames.
- **Launch at Login** is a checkable item on the macOS menu bar, the Dock menu, and the Windows tray. Settings has the same control. The stored key remains `launch_at_login`.
- Global shortcuts require at least one modifier (`Ctrl`, `Alt`/`Option`, `Shift`, `Cmd`/`Win`) unless bound to `F1`–`F12`, and are rebound live with the OS as soon as you click **Save & Apply**.

## 5. Rectangular Selection Overlay & Pin Controls

**Delayed Capture** (menu bar / tray) waits the freeze delay from Settings (`0`, `3`, `5`, or `10` seconds, default `3`, stored as `capture_delay_secs`). The countdown can be cancelled with `Esc` or the close button. At zero the countdown leaves the screen, then RiftShot freezes the desktop and opens the same box-selection overlay. `0` freezes immediately. **Capture Window** and **Capture Control** freeze immediately, highlight the front-most window or the accessibility control under the pointer, and confirm with a click or Enter. **Pin** on the overlay toolbar keeps that crop in a `1px`-bordered always-on-top window: hover to reveal a titlebar, drag the image or that titlebar to move, scroll to zoom, press `H`/`R`/`A` (or use the context menu) to mark up the pin in place with a highlighter, box, or arrow where `⌘Z`/`Ctrl+Z` undoes the newest stroke and `Esc` leaves markup mode, drag an edge or corner to resize (within `6px` of the frame the pointer becomes a resize cursor), double-click the titlebar or press `M` to fold the pin into a `140×28pt` capsule, double-click the image or press `⌘0` / `Ctrl+0` to reset zoom to `100%`, press `⌘C` / `Ctrl+C` to copy or `⌘S` / `Ctrl+S` to save, and right-click the image or the titlebar to copy, save, edit, toggle click-through so clicks reach windows underneath, or pick transparency (`100`/`80`/`60`/`40`/`20%`). `Esc`, the titlebar close button, and Close dismiss that pin only. Whenever Pin windows are open, the macOS menu bar / Dock menu and Windows system tray also show **Unlock Click-Through Pins** (when any pin is click-through) and **Close All Pins**, which closes every pin window without quitting RiftShot. On Windows, the Editor, Stitcher, and Settings windows use the same `6px` border band: the pointer changes to the matching resize cursor, and dragging that band resizes the window.

When **Keep Local History** is on in Settings or the menu bar / tray, each confirmed capture is written to a local history folder next to `settings.json` as `riftshot-YYYYMMDD_HHMMSS.png` (local wall-clock, the same `YYYYMMDD_HHMMSS` stamp Save uses; a second capture in that second appends `01`) and pruned to the configured history size (default **20**, range `0`–`100`). A history size of `0` keeps no screenshots and does not write the new capture into the history folder. History is off by default. The menu bar and tray **History** submenu opens one in the editor. **Save** on the capture toolbar writes a PNG immediately into the Settings save folder (`Pictures/RiftShot` when that folder is empty) using local wall-clock time (`RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}` by default, with `{index}` collision avoidance). Copy places both the image and a PNG file on the clipboard. In the editor, drag with the Select tool from empty space to drag that PNG file out. The **Crop** tool drags a rectangle and, on release, undoably crops the image and its annotations to that rectangle without double-burning. Crop edges round to the nearest pixel. On Windows and macOS, a drag to the far edge of the screenshot can include the last pixel row and column. A Shift-constrained crop, shape, line, or arrow started on that edge, or inside the last pixel, stays inside the screenshot. Clicking the empty interior of a hollow rectangle or ellipse selects that shape, unless a more specific annotation inside it is under the pointer. Shift-click adds annotations to the selection; selected annotations use a faded black dashed outline, and lines or arrows are dashed along the stroke instead of a box, and the status bar reports how many annotations are selected. On Windows, Shift-dragging a second distant annotation moves every selected mark with the pointer, and the painted pixels stay at those final positions after release or capture loss. A single selected shape shows resize handles on that dashed outline (callouts also show a tail handle), including immediately after drawing without switching back to Select; hovering a handle enlarges it and switches to the matching resize cursor, and hovering the dashed border switches to a move cursor. Hovering an unselected annotation draws a lighter dashed preview. Arrow keys nudge the selection by 1 pixel, or 10 pixels with Shift. Hit-testing tolerance scales with canvas zoom and stays aligned on Windows and macOS. On Windows, resize-handle hit testing also grows with display DPI so the painted handle stays clickable after it enlarges on hover. When neighboring handle hit areas overlap, the nearest handle wins. Freehand pen, highlighter, eraser, mosaic-brush, and blur-brush strokes can be moved but do not show resize handles. Pressing `⌘C` / `Ctrl+C` with two or more selected annotations duplicates them 16 pixels down and right in one undo step and copies the image, whereas clicking the bottom-bar **Copy** button copies the image without altering the canvas. Holding that shortcut recopies the image without stacking more duplicates, and pressing it during a selection drag, handle resize, unfinished stroke or crop, or marquee leaves that gesture alone. Deleting a multi-selection removes all selected items in one undo step. Mosaic and blur use the size chips as strength, from 1 to 32: that value is the mosaic block size and the blur radius. Each mosaic cell is an opaque tile from a fixed checkerboard. The tile depends only on the cell's grid position, not on the pixels underneath, so the same masked region is identical on any source image. Press `⌘R` / `Ctrl+R` in the editor to undoably rotate the image 90 degrees clockwise, or `⌘F` / `Ctrl+F` to undoably flip it horizontally. **Paste to Editor** and **Paste to Stitcher** read an image (`PNG`, 24/32-bit `CF_DIB`, or copied image file) from the clipboard.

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
| **Floating Action Toolbar** | Appears cleanly after selection/drag ends (hidden while dragging or panning), right-aligned below/above selection: **Edit**, **Copy**, **Stitch+**, **Save**, **Pin**, **Cancel** |

## 6. Single-Window Multi-Tab Annotation Editor (macOS & Windows)

- **Single Window with Panel Tabs**: Capturing multiple screenshots into Edit (or opening multiple image files) adds each image as a new **panel tab** inside one shared Editor window instead of spawning multiple Editor windows. Each tab keeps its own independent 50-step Undo/Redo stack and scroll position; click a tab to switch, drag a tab horizontally to change its order (Stitch Tabs follows that order), click its `×` button or press `⌘W` / `Ctrl+W` to close the active tab. Copy or Save during an annotation drag marks that moment clean; continuing the same drag and then closing the tab asks to save the later movement. A drag that never actually moves the annotation, or a later resize that clamping leaves unchanged, leaves a clean tab clean. On macOS, closing the Editor, choosing **Quit RiftShot**, pressing `⌘Q`, or installing a manual update first commits any in-place text and asks once about every unsaved tab. **Cancel** or a failed save leaves RiftShot and the edits open.
- **Canvas Zoom & Pan**: Pinch or `⌘`+scroll on macOS, and `Ctrl`+wheel on Windows, zoom around the pointer. `⌘+` / `⌘-` / `⌘0` / `⌘1` (`Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+1`) zoom in, out, to fit, or to 100%. Hold Space and drag, or drag with the middle button, to pan. Scrollbars and a normal wheel still scroll. Each tab keeps its own zoom and scroll. Copy and Save stay at full resolution.
- **Direct Multi-Tab Stitching (`Stitch Tabs`) & Responsive Toolbars**: Both macOS and Windows flow-wrap the top tool and style chips across multiple rows automatically as the window narrows. When **2 or more panel tabs** are open, the bottom bar shows **Stitch Tabs (`N`)** (hidden on single-tab sessions to keep the footer uncluttered). **Copy** and **Save** stay permanently visible at any window width; narrower windows fold secondary actions into a **`⋯`** overflow menu. Pressing **`Esc`** follows a 4-level progressive ladder: cancel active gesture/inline text and close that move or resize undo group → collapse Beautify drawer → clear selection → request window close (a fresh `Esc` inside the unsaved dialog chooses Discard and closes; auto-repeat is ignored; Enter still saves; the Cancel button still stays).
- **Dedicated Line Style, Text Font Family & Font Size**: Alongside Color, Stroke Width (`2px`–`22px`, or `1`–`32` strength for Mosaic/Blur), and localized **Solid / Dashed** line style, the responsive style bar provides independent **Font Family**, **Font Size** (presets `12px`–`72px`, with typed or handle sizes from `8px` to `200px`), and **Callout Style** controls. Selecting an existing `Text` or `Callout` annotation with **Select** syncs the toolbar to its style and updates live with full Undo/Redo support. On macOS, a font, size, color, or callout-style change is applied to the annotation that was selected when the change started, even if the selection later moves. While an in-place text or callout editor is open, clicking a font, size, color, or callout chip keeps that editor open, updates the live overlay, and does not rewrite the annotation under it until commit. A typed custom font size is applied to that overlay before an outside click commits it. A fractional handle size is left unchanged unless the size field was edited, and Esc restores the size from when the overlay opened. Re-editing plain text keeps plain-text chrome even if the Callout tool is active. Switching tabs, closing, copying, saving, exporting, opening a new capture, or starting a selection drag writes that pending restyle once before the next gesture, without moving the current scroll or zoom. A restyle that already finished is not written again. Selecting a shape also syncs color, stroke, and dash. Highlighter selection syncs color only, because 2px and 3px strokes share the same 14px nib. Mask selection does not replace the shared drawing color. Changing color on a selected highlighter keeps its translucent tint and current nib width; changing the stroke chip remaps that nib with the same `max(14, stroke × 4.5)` rule used when drawing. A color-only edit does not rewrite dash or stroke width. On Windows, changing color, stroke, or dash rebuilds the canvas immediately so the selected marks show the new style without another click. A mixed selection keeps each mark's other attributes: a color edit leaves each mark's stroke and dash, a stroke edit leaves each mark's color and dash, and a dash edit leaves each mark's color and stroke. Changing the stroke chip or dash while text or a callout is selected leaves that annotation unchanged. Changing color re-rasterizes every selected text and callout and keeps each annotation's own font and size. Recoloring a mixed selection of text and shapes is one undo step. The callout style chip follows the selected callout after a click, a marquee, a tab switch, or undo and redo, and the next click advances from that callout's own preset. On both platforms, undo and redo also copy the restored annotation's font, size, color, stroke, and dash back onto the style controls, so the next edit does not write the previous toolbar values. A Windows marquee does the same.
- **Beautify (Social Frame)**: the bottom bar's **Beautify** chip opens a compact two-row drawer below the canvas with `±8px` padding and `±4px` corner-radius steppers, drop shadow, backdrop presets (parchment gradient, solid white, solid dark), and optional `16:9` / `4:3` / `1:1` frames. Both macOS and Windows render live framed canvas previews with offset-aligned annotation hit-testing, and **Copy**, **Save**, **Send to Stitcher**, and **Stitch Tabs** all preserve the active frame. On macOS, dragging a mark on a beautified canvas, or dragging a Shift multi-selection, keeps following the pointer through release, and one Undo restores the whole move. Clicking a mark that is already in that multi-selection keeps the group selected so the drag can move every mark together. A single unframed drag still patches the canvas in place; adding another capture, returning to that tab, or turning Beautify on then shows the mark at its new position. A delayed text restyle that lands while a new stroke is in progress leaves that stroke intact. Undo, redo, delete, rotate, and flip cancel that unfinished stroke or drag, and a Beautify padding or frame change that resizes the canvas does the same. On Windows, Select-dragging an annotation while Beautify is on keeps the painted mark with the pointer, and the pixels stay at the drop location after release or capture loss. The same renderer backs `RiftShot beautify` on the CLI.
- **Inline Text & Callout Editing**: Clicking the canvas with **Text** or **Callout** mounts an in-place multi-line editor directly on the canvas (`Enter` inserts a newline, `Ctrl+Enter` / `⌘+Enter` commits, `Esc` cancels, clicking outside commits non-empty text). On Windows, that commit keeps the typed string as a visible annotation together with the other marks already on the screenshot. Switching tabs, opening a new capture, closing a tab or the editor, copying, saving, undoing, sending the image to the Stitcher, choosing Windows tray **Quit**, clicking Windows **Update Now**, relaunching after a Windows Software Update, quitting on macOS, or starting a macOS update install commits the in-place editor first, so the typed text stays on the screenshot that was being edited. On Windows, that commit also finishes an unfinished Chinese or Japanese IME composition, so the unconfirmed characters stay on the screenshot that was being edited. A partial conversion keeps the unfinished remainder once, and the next composition is judged from the text already in the editor. Double-clicking any existing `Text` or `Callout` annotation reopens the in-place editor at its position and existing text size, covering the original glyphs while editing, even if another tool is active. If the first click of that double-click placed a click-sized annotation on the text, that placement is undone only when the original text is still underneath, so a double-clicked step badge or pen dot on empty canvas stays in place. Clicking an existing text or callout with the Text or Callout tool selects it instead of opening a new editor. Dragging a text or callout handle scales the glyphs live, between 8px and 200px, and does not shrink text that is already larger than 144px. Dragging a step-badge handle scales the circle and label together, and does not shrink a badge that is already larger than the old 96px resize cap. Releasing the handle, pressing `Esc`, or switching tools during that drag re-rasterizes at the current size so the text stays sharp. On Windows, switching tools also redraws the canvas from that sharp bitmap. Clicking a resize handle and pressing `Esc` without moving leaves the annotation unchanged.
- **19 Tools & Export**: `Select`, `Spotlight`, `Mask`, `Crop`, `Rect`, `Round`, `Ellipse`, `Line`, `Arrow`, `Pen`, `Eraser` (restores underlying base-screenshot pixels without punching alpha holes), `Highlighter`, `Step Number (1,2,3)`, `Text` (native CoreText / Win32 GDI rasterization for ASCII & CJK), `Callout` (speech bubble whose tail points at the dragged-from control, with **Halo / Pill / Card** bubble presets selectable in the style bar), `Mosaic Rect`, `Mosaic Brush`, `Blur Rect`, and `Blur Brush`, plus Z-order (**Front** / **Back**), **Copy**, **Send to Stitcher**, **Stitch Tabs**, and **Save...** (`PNG` / `JPEG` / `WebP`, with localized automatic `_YYYYMMDD_HHMMSS` timestamped default filenames).

## 7. Modern Multi-Image Stitcher with Zoomable Thumbnail Preview (macOS & Windows)

- **Scaled Thumbnail Preview (Full Export Quality)**: The right dark `#272729` gallery preview pedestal renders stitched imagery with the system's signature gallery drop-shadow and always fits tall or wide multi-image stitches as a proportional thumbnail (**Fit**) by default so the Stitcher window never stretches off-screen. Inspect details at any magnification using translucent circular `−` / `+` buttons, **Fit** / **100%** option chips, trackpad pinch / `⌘`+scroll (macOS), mouse wheel over preview (Windows), `⌘+`/`⌘-`/`⌘0`/`⌘1`, and drag-to-pan when zoomed in. Zooming affects preview display only — **Copy**, **Open in Editor**, and **Save...** always export at full lossless pixel resolution.
- **Queue Management**: Continuous `Capture+` (temporarily hides the Stitcher window while capturing without clearing the active queue), multi-file import, direct intake from Editor's **Stitch Tabs**, **pointer drag-and-drop row reordering** (plus **Up** / **Down** buttons), remove, and clear. Delete or Backspace removes the selected queue row on both platforms. Adding, importing, or replacing images selects the last queue row so those keys have a target. Drag-and-drop reordering on macOS keeps the moved row selected. Gap and padding stay within `0`–`512` pixels. On Windows, hovering a queue row highlights it, clicking empty space in the queue well clears the selected row, and a zoomed preview that can pan shows a move cursor. Closing the Stitcher window (`×`, `Esc`, or `⌘W` / `Alt+F4`) clears its queue history automatically so the next `Stitch+` session starts fresh. Reopening the same macOS Stitcher recreates the preview cache. With **Auto trim**, the Windows and macOS summary dimensions match the trimmed preview. Auto trim applies only to vertical stitches. Changing gap, padding, alignment, background, or resize updates the preview from the cached trimmed pixels; changing the queue or Overlap rebuilds that cache. Copy, Open in Editor, and Save always use the latest full-resolution stitch.
- **Modern Popover & Stepper Controls**: Direction (`Vertical` / `Horizontal`), Alignment (`Start` / `Center` / `End`), Cross-Axis Resize (`Original` / `Match Max` / `Match Min` / `Match First`), `[ - | px | + ]` steppers for `Gap` and `Padding` (click the center readout to type exact pixel values), **Overlap** (`Keep all` / `Auto trim`, which drops rows shared between consecutive scrolled screenshots; Auto trim is unavailable while Direction is Horizontal), Background preset + custom color swatch (with transparency checkerboard), and pre-allocation **OOM memory guard**.

## 8. Manual Software Updates (No Auto-Update)

RiftShot **never checks for or installs updates automatically**. Network requests are made strictly when you initiate a manual check or install:

- **GUI (macOS & Windows)**:
  1. Open **About RiftShot** from the macOS menu bar / app menu / Dock menu or the Windows system tray context menu, then click **Check for Updates...**.
  2. Review the latest version status and release notes in the **Software Update** window (or click **Release Page** to open GitHub Releases in your browser).
  3. Click **Update Now** to download the platform release archive, verify its **SHA-256** digest against `SHA256SUMS.txt` in pure Rust, replace the installed app atomically in-place (rolling back automatically if anything fails), and relaunch RiftShot. On Windows, **Update Now** first checks every unsaved Editor tab, including in-progress inline text. **Cancel** or a cancelled save leaves the installed binary unchanged and keeps RiftShot open. If new edits appear while the update is downloading or installing, including in-progress inline text, the same check runs again before relaunch. That relaunch waits if an unsaved-edits or Save dialog is already open.
- **macOS Screen Recording Permission Preservation**:
  - Releases and local builds signed with a stable bundle Designated Requirement (`designated => identifier "dev.csan.riftshot"`) or an Apple Developer ID certificate preserve macOS **Screen Recording** TCC authorization across manual in-place updates without requiring you to re-authorize RiftShot in System Settings.
  - **One-time migration note**: If you are upgrading from an older ad-hoc build whose signature was bound to a volatile `cdhash`, the Software Update window displays a migration notice; after that one upgrade, all subsequent updates preserve Screen Recording permission seamlessly.
- **Windows In-Place Update**:
  - Uses Windows built-in `WinHTTP` (respecting system proxy & TLS), pure-Rust in-process ZIP extraction (zero `PowerShell` / `tar.exe` / `cmd.exe` dependencies), and same-directory atomic `.exe` replacement with automatic rollback and clean relaunch in the system tray.

## 9. About RiftShot

Choosing **About RiftShot** from the menu bar / system tray (or running `RiftShot about`) displays the application icon and strictly the 5 core project fields:
- **Software Name**: `RiftShot`
- **Version**: `0.2.6`
- **Slogan**: Localized one-sentence slogan
- **Author**: `cSan`
- **Repository**: Clickable link to `https://github.com/cyhfvg/RiftShot`

## 10. Headless CLI Reference

```bash
# Manually check for updates (JSON output, no download) or verify & apply in-place
RiftShot update --check
RiftShot update --apply
RiftShot update --check --api-url https://api.github.com/repos/cyhfvg/RiftShot/releases/latest

# Display About metadata (localized)
RiftShot about --lang zh-CN

# Inspect or update language, copy/save quality, history, launch-at-login & shortcuts from the CLI
RiftShot settings --list-languages
RiftShot settings
RiftShot settings --set-language ja --set-copy-quality compressed --set-save-quality original
RiftShot settings --set-history-enabled true --set-history-limit 30 --set-launch-at-login true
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

# Trim rows shared by consecutive scrolled captures while stitching
RiftShot stitch --inputs part1.png part2.png --auto-overlap --output long.png

# Beautify a screenshot with padding, rounded corners, backdrop preset, shadow toggle, and 16:9 frame
RiftShot beautify --input shot.png --output framed.png \
  --padding 64 --radius 16 --backdrop dark --shadow true --aspect wide

# Convert between PNG (lossless or quantized PNG8), JPEG, and lossless WebP
RiftShot convert --input combined.png --output combined.jpg --quality 90
RiftShot convert --input combined.png --output combined-small.png --png-compressed
```
