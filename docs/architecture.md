# RiftShot Architecture & Cross-Layer Contract

RiftShot adopts a **"Thin Native Shell + Shared Pure-Rust Core Library"** architecture engineered for single-file distribution with **zero external third-party dynamic libraries** and strict modular files (`<= 1000` lines per Rust source file).

## 1. Layered System Diagram

```text
+-----------------------------------------------------------------------+
|                    Unified Single-File Binary: RiftShot                |
|  - No subcommand / `gui` -> launches platform native thin shell        |
|  - `crop` / `annotate` / `stitch` / `beautify` / `convert` / `info`    |
|  - `about` / `settings` / `update` -> metadata, shortcuts & manual upd.|
+-----------------------------------+-----------------------------------+
                                    |
        +---------------------------+---------------------------+
        |                                                       |
        v                                                       v
+---------------------------------------+   +---------------------------------------+
|   macOS Thin Shell (macos/RiftShotMac)|   | Windows Thin Shell (riftshot-win-shell)|
|   Swift / AppKit / ScreenCaptureKit   |   | Rust / Win32 / Per-Monitor DPI v2     |
|   - Menu bar icon & AppIcon.icns      |   | - Embedded RT_GROUP_ICON & HICON tray |
|   - Single-instance dynamic Dock icon |   | - Single-window multi-tab Editor      |
|   - Carbon customizable hotkeys       |   | - RegisterHotKey customizable hotkeys |
|   - Live i18n (`AppLocalization`)     |   | - Live i18n (`state::wtr`)            |
|   - Multi-screen overlay & loupe      |   | - Overlay, floating bar & 9×9 loupe   |
|   - Single-window multi-tab Editor    |   | - macOS-aligned SDF `modern_ui` cards |
|   - Zoomable Stitcher (`StitchPreview`)|  | - Zoomable Stitcher, About, Settings  |
+-------------------+-------------------+   +-------------------+-------------------+
                    | C ABI (`riftshot_core.h`)                 | Direct Rust API
                    | JSON configs + raw RGBA / encoded bytes   |
                    +---------------------+---------------------+
                                          v
+-----------------------------------------------------------------------+
|                   Shared Pure-Rust Core (`riftshot-core`)              |
|  - `capture_math`: Multi-monitor logical <-> physical DPI math & crop  |
|  - `annotate/`:    Primitives, hit-testing, Undo/Redo (50), burn-in    |
|  - `text_render`:  Zero-dependency anti-aliased scalable stroke font   |
|  - `stitch`:       Vertical/Horizontal layout, alignment, scaling, OOM |
|  - `codec/`:       Pure-Rust PNG (`png`), Baseline JPEG, Lossless WebP |
|  - `i18n`:         Compile-time embedded locale catalog + `"en"` base  |
|  - `icons`:        Compile-time embedded multi-DPI macOS & Win PNGs    |
|  - `settings/`:    Language & customizable shortcut persistence/checks |
|  - `update/`:      SemVer 2.0.0 release matching & pure-Rust SHA-256   |
|  - `ffi/`:         Panic-safe C ABI exports & explicit free functions  |
|  - `error`:        `thiserror` domain errors -> stable `FfiErrorCode`  |
+-----------------------------------------------------------------------+
```

## 2. Responsibility Boundaries

| Layer | Owns | Explicitly Excludes |
| :--- | :--- | :--- |
| **Platform Thin Shell** (`macos/RiftShotMac`, `crates/riftshot-win-shell`) | OS tray/menu-bar lifecycle, OS global hotkey registration (`RegisterEventHotKey` / `RegisterHotKey`), permission checks, multi-monitor overlay windows, floating toolbar & cursor loupe presentation, modern window controls (`AppKit` / `OffscreenDib` + `AaSurface`), clipboard/file dialogs, native CJK text rasterization | Pixel cropping math, annotation hit-testing/undo stacks, content-independent mosaic tiles and blur filters, stitching layout math, PNG/JPEG/WebP encoding, `i18n` fallback resolution, shortcut conflict validation |
| **Shared Rust Core** (`crates/riftshot-core`) | Coordinate normalization & DPI rounding, stateful annotation sessions, burn-in pixel rendering, stitch planning & OOM protection, PNG/JPEG/WebP codecs, compile-time `i18n` catalog & `"en"` fallback, embedded multi-DPI PNG icon assets, `settings.json` persistence & shortcut validation, panic-safe C ABI | OS window handles (`HWND`, `NSWindow`), display capture APIs, clipboard APIs, OS hotkey handles |
| **Unified Binary Facade** (`crates/riftshot`) | Static compilation & linking of `macos/RiftShotMac` (`build.rs`), Windows `.exe` `RT_GROUP_ICON` resource embedding (`build.rs`), CLI parsing (`clap`), dispatching GUI vs CLI workflows | Image processing algorithms |

## 3. Single-File Static Build & Embedded Icon Strategy

1. **Pure-Rust Codecs & Rendering**:
   - PNG uses the pure-Rust `png` crate.
   - Baseline DCT JPEG (ISO/IEC 10918-1) and Lossless WebP (`VP8L`, RFC 9649) are implemented in pure Rust inside `crates/riftshot-core/src/codec/`.
   - No `libwebp`, `libjpeg`, `libpng`, `OpenSSL`, or browser runtimes are linked.
2. **Multi-Size Icon Embedding (`resources/` -> Single Binary)**:
   - `crates/riftshot-core/src/icons.rs` embeds all macOS (`16`–`1024` px) and Windows (`16`, `24`, `32`, `48`, `64`, `128`, `256` px) PNG assets via `include_bytes!`, serving the nearest higher-or-equal resolution at runtime for tray icons, window `WM_SETICON` (`ICON_SMALL` / `ICON_BIG`), Dock icons (even when running the bare Mach-O binary outside a `.app`), and About dialogs.
   - On Windows, `crates/riftshot/build.rs` and `crates/riftshot-win-shell/build.rs` parse `resources/Windows/app_icon.ico` in pure Rust and emit a COFF-compatible Win32 `.res` (`RT_ICON` + `RT_GROUP_ICON` ID `1`) linked directly into `RiftShot.exe` for Explorer, Taskbar, and Alt-Tab.
   - On macOS, `macos/RiftShotMac/Info.plist` sets `CFBundleIconFile = AppIcon` and `scripts/build_macos_app.sh` (plus `.github/workflows/release.yml`) bundles `resources/macOS/AppIcon.icns` into `RiftShot.app/Contents/Resources/AppIcon.icns`.
3. **macOS (`aarch64-apple-darwin`)**:
   - `crates/riftshot/build.rs` compiles `macos/RiftShotMac/*.swift` via `swiftc -parse-as-library -emit-object` against `crates/riftshot-core/include/riftshot_core.h`, archives `libriftshot_mac_shell.a`, and statically links it alongside `riftshot-core` into the single Mach-O executable `RiftShot`.
   - `otool -L target/release/RiftShot` depends exclusively on built-in macOS `/System/Library/Frameworks/*` and `/usr/lib/*`.
4. **Windows (`x86_64-pc-windows-msvc`)**:
   - `riftshot-win-shell` and `riftshot-core` link statically into one standalone `RiftShot.exe`, depending exclusively on built-in Windows OS DLLs (`user32`, `gdi32`, `shell32`, `comdlg32`, `dwmapi`, `winhttp`, `api-ms-win-shcore-scaling-l1-1-1`).
   - `RiftShot.exe` is a GUI-subsystem binary. Parent-console attach rebinds only stdio handles that are missing or still console buffers, so redirected pipes and files (shell redirection and `Command` capture) keep CLI JSON on stdout.

## 4. Compile-Time `i18n` Catalog & Future Language Reservation

- **Built-In Languages (`en` Default)**: English (`en`), Simplified Chinese (`zh-CN`), Traditional Chinese (`zh-TW`), and Japanese (`ja`) ship compiled directly into the single binary inside `resources/i18n/*.json`.
- **Zero-Code Extensibility (`crates/riftshot-core/build.rs`)**:
  - At compile time, `build.rs` scans `resources/i18n/*.json` (plus any directory supplied via `RIFTSHOT_EXTRA_LOCALES_DIR`), ensures the required `"en"` base locale is present, emits `cargo:rerun-if-changed` directives, and generates the static `GENERATED_LOCALE_SOURCES` registry (`OUT_DIR/generated_locales.rs`) containing each locale's top-level `code`, `native_name`, `english_name`, and `strings` map via `include_str!`.
  - Dropping a new `<locale>.json` (copied from `resources/i18n/locale.template.json.example`) into `resources/i18n/` and rebuilding automatically exposes the new language across `riftshot-core`, the C ABI, the macOS menu bar & Settings window, the Windows tray submenu & Settings window, and the CLI (`RiftShot settings --list-languages`) without touching Rust or Swift source files.
  - Any untranslated key in a newly added locale automatically falls back to `"en"` so partial community translations never render raw key identifiers.

## 5. Customizable Shortcuts & Persistent Settings

- **Config Location**:
  - Override via `RIFTSHOT_CONFIG_PATH=/path/to/settings.json` (used for deterministic CLI/CI testing).
  - macOS: `~/Library/Application Support/RiftShot/settings.json`
  - Windows: `%APPDATA%\RiftShot\settings.json`
  - Linux / fallback: `$XDG_CONFIG_HOME/riftshot/settings.json` or `~/.config/riftshot/settings.json`
- **14 Customizable Actions**:
  - **Global**: `CaptureArea` (`⌃⌘A` / `Ctrl+Alt+A`), `CaptureToStitch` (`⌃⌘S` / `Ctrl+Alt+S`), `RepeatLastRegion`, `WindowPick`, `ScrollCapture`, `QuickPin`, `PasteClipboardPin` — require at least one modifier (`Ctrl`/`Alt`/`Shift`/`Cmd`/`Win`) unless bound to `F1`–`F12`.
  - **Editor & Overlay**: `EditorUndo`, `EditorRedo`, `EditorCopy`, `EditorSave`, `EditorSendToStitch`, `EditorDelete`, `OverlayCopyColor` — validated for platform-reserved keys (`Esc`, `Return`, `Space`, arrow keys) and intra-scope conflicts, and hot-rebound live when saved in Settings.

## 6. Unified `DESIGN.md` Apple Museum-Gallery UI System (macOS & Windows)

Both native thin shells implement the canonical Apple museum-gallery design specification in [`DESIGN.md`](../DESIGN.md) with zero divergence across **Capture Overlay**, **Annotation Editor**, **Multi-Image Stitcher**, **Settings & Shortcuts**, **Software Update**, and **About**:

- **Strict Color Token Grammar (Single Brand Accent)**:
  - **Light Surfaces**: Pure White (`#ffffff`), Parchment (`#f5f5f7`, used for Editor tab strip, tool/style bars, Editor image pedestal canvas, utility views, and `rgba(245, 245, 247, 0.80)` frosted floating HUD bars), Pearl (`#fafafc`), Hairline (`#e0e0e0` / `rgba(0, 0, 0, 0.08)`), Divider Soft (`#f0f0f0`), Near-Black Ink (`#1d1d1f`), Muted Ink (`#333333` / `#7a7a7a` / `rgba(0, 0, 0, 0.48)`).
  - **Dark Gallery Tiles**: Near-Black Tile 1 (`#272729` for Stitcher preview pedestal, Update hero, and high-contrast validation/OOM notices), Tile 2 (`#2a2a2c`), Tile 3 (`#252527`), Pure Black (`#000000` for photographic capture overlay dim mask), and Translucent Chip Gray (`rgba(210, 210, 215, 0.64)` for circular `−`/`+` controls).
  - **Single Brand Accent**: Action Blue (`#0066cc`) on light surfaces, Focus Blue (`#0071e3`) for `2px` keyboard focus and selected rings, and Sky Link Blue (`#2997ff`) strictly on dark tiles and the dark capture overlay — zero second accent colors, zero decorative gradients, and zero Tailwind reds on destructive/cancel chrome.
- **Typography, Radii, Elevation & Motion**:
  - **Weight Ladder & Display Tracking**: Strict `300 / 400 / 600 / 700` ladder (`SF Pro Display` / `SF Pro Text` on macOS; `Segoe UI` / `Consolas` via `UiFontWeight` on Windows) — weight `500` (`.medium`) is deliberately omitted, and `>= 34px` Display titles apply tight negative tracking (`-0.015em` / `-1px` GDI character extra).
  - **Strict Radius Grammar**: `0px` (full-bleed tiles/nav bands), `5px` (swatches), `8px` (`button-dark-utility`), `11px` (`button-pearl-capsule` with `3px solid #f0f0f0` ring, loupe card, popovers), `18px` (`store-utility-card`), full pill (`height / 2` for primary/secondary pills, configurator option chips, Settings pill text inputs, and floating HUD bars), and `50%` (`button-icon-circular`).
  - **Flat Chrome + Single Product Shadow**: Zero drop-shadows on cards, toolbars, buttons, or text; elevation is communicated strictly through `#ffffff` ↔ `#f5f5f7` ↔ `#fafafc` ↔ `#272729` surface alternation and `1px` hairlines. The single system drop-shadow (`rgba(0, 0, 0, 0.22) 3px 5px 30px`) is reserved exclusively for photographic/product renders resting on a surface (Editor screenshot, Stitcher preview image, and About/Update app icon).
  - **Press & Focus Feedback**: System-wide centered `scale(0.95)` active press transform and `2px solid #0071e3` keyboard focus ring across buttons, dropdown chips, steppers, and pill inputs.
- **Native Shell Implementation Modules**:
  - **macOS (`macos/RiftShotMac/`)**: `DesignTokens.swift` (`DesignColors`, `DesignRadius`, `DesignSpacing`, `DesignShadow`, `DesignTextStyle`, `DesignWindow` pinning daytime `.aqua` light chrome independent of system theme), `DesignComponents.swift` (`AppleActionButton`, `AppleUtilityCard`, `AppleTileView`, `AppleFrostedBarView`, `AppleDropdownChip`, `ApplePillInputView`, `AppleProductShadowImageView`, `AppleProgressBarView`), and `InlineTextEditorOverlay.swift` (in-canvas text and callout editor). `EditorTextPrompt.swift` remains in the tree as an unused modal helper.
  - **Windows (`crates/riftshot-win-shell/src/modern_ui/`)**: Modularized across `mod.rs`, `surface.rs`, `chips.rs`, and `win32.rs` (`DesignTokens`, `DesignRadius`, `ButtonVisualStyle`, `OffscreenDib`, pure-Rust sub-pixel SDF `AaSurface` with `draw_utility_card`, `draw_button`, `draw_dropdown_chip`, `draw_stepper_chip`, `draw_color_chip`, `draw_product_shadow`, `draw_focus_ring`), anchored popover menus (`show_modern_dropdown_menu`), and theme-independent light Win32 DWM chrome (`DWMWA_USE_IMMERSIVE_DARK_MODE = FALSE` across Windows 10/11, `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND`, light `#ffffff`/`#f5f5f7` `DWMWA_CAPTION_COLOR`, `#1d1d1f` `DWMWA_TEXT_COLOR`, and `#e0e0e0` `DWMWA_BORDER_COLOR` so titlebars never follow Windows Dark Mode or accent colors).

## 7. Multi-Monitor & High-DPI Coordinate Contract

To prevent offset or blurry selections on macOS Retina (`2.0x`/`3.0x`) and Windows fractional scaling (`125%`/`150%`/`175%`):

- **Logical Coordinates (Points / DIPs)** are used by overlay windows for drawing dimmed masks, selection borders, resize handles, and dimension badges.
- **Physical Coordinates (Pixels)** are computed centrally in `riftshot_core::capture_math::logical_to_physical`:

  Given display origin $(sx, sy)$, scale factor $s$, and normalized selection $(x, y, w, h)$:
  $$\Delta x = x - sx,\quad \Delta y = y - sy$$
  $$\text{px\_x} = \text{round}(\Delta x \cdot s),\quad \text{px\_y} = \text{round}(\Delta y \cdot s)$$
  $$\text{px\_w} = \text{round}(w \cdot s),\quad \text{px\_h} = \text{round}(h \cdot s)$$

- Results are clamped against the display's physical framebuffer bounds before slicing pixels.
- Windows overlay capture blits the desktop into one bright DIB, writes the dimmed pixels into a second DIB, and crops from the bright DIB. It does not keep a full-desktop RGBA copy.
- macOS capture grabs every display at once. Each display keeps one RGBA buffer, and the overlay image views those same bytes.
- Arrow-key `1px` fine-tuning steps by `1.0 / scale_factor` logical units via `nudge_logical_rect`.

## 8. Single-Window 19-Tool Multi-Tab Editor, Pin Management, Zoomable Stitcher & macOS Dynamic Dock Lifecycle

- **Single-Window Multi-Tab Editor & Direct Tab Stitching**:
  - Both macOS (`EditorWindowController` + `EditorCanvas.swift`) and Windows (`WinEditorWorkspace` + `editor/{mod,gesture,selection,tool,workspace,win32,win32_actions,win32_keys,win32_canvas,win32_paint,win32_geom}.rs`) enforce a single shared Editor window hosting multiple panel tabs across 19 tools (`Select`, `Spotlight`, `Mask`, `Callout`, `Crop`, `Rect`, `Round`, `Ellipse`, `Line`, `Arrow`, `Pen`, `Eraser`, `Highlighter`, `Step Number`, `Text`, `Mosaic Rect`, `Mosaic Brush`, `Blur Rect`, `Blur Brush`) plus `Solid`/`Dashed` stroke styles. Each tab owns an isolated `AnnotationSession` (50-step `HistorySnapshot` Undo/Redo history covering annotations as well as `Crop`, `Rotate`, and `Flip`; later actual writes inside one drag keep that single undo step and still advance the session revision) plus its own canvas scroll and zoom, while active tool, color, stroke thickness, line style, font family, and font size remain synchronized across tabs. Dragging a tab horizontally reorders it; Stitch Tabs exports in that tab-strip order. Windows stores `rendered_bgra` in an `Arc<Vec<u8>>` for zero-copy `WM_PAINT`. A single unframed Windows selection drag patches that bitmap from a dirty-rectangle preview; Beautify and multi-select drags rebuild it from the session composite on every move, and mouse-up or capture loss rebuilds it again so the painted pixels match the final geometry. Single-selection resize handles are produced by `AnnotationSession::resize_handles` so both shells draw and hit-test the same points as the dashed outline; hovering a handle or border updates the cursor. Windows handle hit testing widens with display DPI so a hovered handle painted at `scale_for_dpi(6, dpi)` stays inside the hit square. When neighboring handle hit squares overlap, both shells pick the nearest handle. Text and callout handle drags scale the bitmap so the handle tracks the pointer, then re-rasterize at the final font size on release. Step-badge handle drags scale radius up to 144 and the label up to 200, matching a badge created from the 200px font field. Double-clicking a selected text or callout reopens the inline editor. Select-tool hover previews unselected annotations, hit tolerance scales with zoom, and arrow keys nudge the selection. Windows drawing clamps the pointer to the screenshot rectangle including the far edge, so a crop or shape dragged to the border can cover the last pixel row and column. A Shift-constrained crop or shape started on that edge, or inside the last pixel, stays inside the screenshot. Restyling a selected highlighter keeps its translucent alpha; a stroke-chip change remaps nib width with `highlighter_nib_width`. macOS Select syncs the toolbar to the selected shape's color, stroke, and dash, and a color-only edit does not rewrite dash or width. A delayed macOS text or callout restyle keeps the annotation id and toolbar style captured when the change started, writes that restyle once, and does not rewrite it after the debounce has already finished. Windows stroke and dash restyles leave text and callout annotations unchanged. A Windows color, stroke, or dash edit rebuilds `rendered_bgra` immediately. A Windows mixed selection applies only the changed attribute, and recoloring text together with a shape is one undo step. The Windows callout style chip follows the selected callout after a click, a marquee, a tab switch, or undo and redo, and the next click advances from that callout's own preset onto every selected callout. Undo, redo, a tab switch, and a Windows marquee also copy the selection's font, size, color, stroke, and dash onto the style chips. macOS undo and redo do the same for the toolbar. A new capture and a selection drag flush that restyle before they open the next session gesture. The flush stores the live scroll and zoom first, and an inactive tab drops its cached preview so the next visit re-renders. On macOS, a same-tab canvas refresh during a Beautify drag, a multi-selection drag, or a queued text restyle keeps the live gesture, so the pointer can finish the move or stroke and one Undo still covers that gesture. Undo, redo, delete, rotate, and flip cancel that gesture first, and a same-tab reload that changes the canvas size or Beautify offset cancels it as well. A single unframed drag still patches pixels in place; opening another capture stores that live composite before the new tab is shown, so returning to the tab or enabling Beautify uses the moved mark.
  - A dedicated **Stitch Tabs** action enables automatically when `>= 2` tabs are open, exporting every open tab through the per-tab Copy/Save path (annotations plus that tab's Beautify frame) and replacing the Stitcher queue directly in one click. **Send to Stitcher** uses the same per-tab export for the active tab. If any tab export fails, the existing Stitcher queue stays unchanged. The Stitcher window is ordered in front of the Editor.
- **Always-On-Top Pin Windows & Click-Through Recovery**:
  - Pin windows (`PinWindow.swift` on macOS, `pin.rs` on Windows) draw a `1px #e0e0e0` hairline border around pinned crops so light screenshots stay legible over white windows, preserve user-chosen opacity (`100`/`80`/`60`/`40`/`20%`) when toggling click-through, and expose **Unlock Click-Through Pins** and **Close All Pins** in the macOS menu bar / Dock menu and Windows system tray whenever pins are active.
- **Independent Text Font Family & Font Size**:
  - `AnnotationKind::Text` carries an optional `font_family` alongside an independent `font_size` decoupled from stroke thickness. Native shells rasterize Text glyphs (both ASCII and CJK/Unicode) via CoreText/AppKit (`MacScreenCapture.rasterizeNativeText`) and Win32 GDI (`rasterize_text_gdi`), and support live restyling of a selected Text annotation via `riftshot_session_update_json` / `apply_style_to_selected_text`.
- **Zoomable Stitcher Thumbnail Preview (Lossless Export)**:
  - `StitchPreviewView.swift` (macOS, `intrinsicContentSize = noIntrinsicMetric` inside `NSScrollView`) and `StitchPreviewZoom` + clipped `HALFTONE` blitting (Windows) display stitched outputs in proportional Fit (thumbnail) mode by default so multi-image stitches never stretch the window. Users can zoom (`−`, `+`, `Fit`, `100%`, pinch/wheel) and drag-pan while **Copy**, **Open in Editor**, and **Save...** always operate on the full-resolution `lastRendered` bitmap.
- **macOS Single-Instance Dynamic Dock Activation (`AppDelegate.swift`)**:
  - Starts in `.accessory` menu-bar mode (`LSUIElement = true`) and promotes dynamically to `NSApp.setActivationPolicy(.regular)` whenever any standalone window (Editor, Stitcher, Settings, About) is open or minimized — exposing **strictly one** RiftShot icon in the Dock and `⌘Tab` switcher even when multiple standalone windows are open, complete with localized native `NSApp.mainMenu` (`RiftShot`, `Edit`, `Window` / `NSApp.windowsMenu`), Dock reopen (`applicationShouldHandleReopen`), and Dock quick menu (`applicationDockMenu`).
  - Automatically reverts to `.accessory` once all standalone windows close (`applicationShouldTerminateAfterLastWindowClosed -> false`), and guards against duplicate GUI processes via `NSWorkspace.shared.runningApplications` + `DistributedNotificationCenter` activation handoff.
  - Menu Quit and `⌘Q` call `NSApp.terminate`. `applicationShouldTerminate` commits inline text and runs the same all-dirty Editor preflight used by window close. Cancel or a failed save returns `.terminateCancel`. The updater runs that preflight before launching its swap helper, then terminate skips a second prompt only while every tab still matches the recorded approval snapshot.

## 9. Annotation Burn-In, Stroke Grids & Stitcher OOM Safety Guard

- **Annotation Burn-In & Base-Image Restoration**: `AnnotationSession` keeps one composited frame and reference-counted `Arc<RgbaImage>` base images inside `HistorySnapshot` so `Crop`, `Rotate`, and `Flip` are undoable in one step without double-burning annotations. An edit repaints the damaged rectangle (expanding to full canvas when adding, updating, or deleting a `Spotlight`) from `base_image`, then draws only intersecting annotations; `Eraser` restores underlying `base_image` pixels proportionally using contiguous bounding-box `Vec<f32>` coverage grids shared with `Pen` and `Highlighter`. Text glyph bitmaps are `Arc`-shared across undo snapshots. On export (`render_composited`), `MosaicRect`, `MosaicBrush`, `BlurRect`, and `BlurBrush` overwrite underlying pixels irreversibly in the output RGBA buffer.
- **Stitcher OOM Safety Guard**: Before allocating any stitched output buffer, `plan_stitch` evaluates cross-axis scaling, overflow-safe `u64` dimensions, and `StitchMemoryLimits` (`16384 px` max axis, `64 MP`, `256 MiB`), returning `CoreError::StitchMemoryLimitExceeded` (`FfiErrorCode = 12`) immediately before allocation if exceeded.
- **Compressed PNG**: Rough screenshots encode one 256-color file with scanline run-length palette lookup coalescing. Smooth images, and indexed files larger than the raw pixel buffer, use the lossless encoder instead of encoding both.

## 10. Manual-Only Software Update & macOS TCC Permission Preservation

RiftShot deliberately performs **zero automatic background update checks** and **zero silent installs**; network activity occurs strictly when the user clicks **Check for Updates...** → **Update Now** or runs `RiftShot update`:

1. **Shared Pure-Rust Update Engine (`crates/riftshot-core/src/update/`)**:
   - Implements `SemVer` 2.0.0 comparison, GitHub Releases JSON parsing & platform asset matching (`aarch64-apple-darwin` `.tar.gz`, `x86_64-pc-windows-msvc` `.zip`, plus mandatory `SHA256SUMS.txt`), strict URL scheme validation (`https://`, or `http://127.0.0.1`/`http://localhost` for tests), and a zero-dependency **FIPS 180-4 SHA-256** verifier with constant-time digest comparison (`sha256.rs`).
   - Exposed to the macOS thin shell over C ABI (`riftshot_update_config_json`, `riftshot_update_evaluate_release_json`, `riftshot_update_verify_sha256`).
2. **macOS TCC Screen Recording Permission Preservation (`UpdateManager.swift`, `scripts/build_macos_app.sh`, `.github/workflows/release.yml`, `crates/riftshot/src/update_cli.rs`)**:
   - **Why standard ad-hoc updates lose Screen Recording permission**: macOS TCC (`kTCCServiceScreenCapture`) matches a bundle's **Designated Requirement (DR)**, not just its path. Default `codesign --sign -` binds the DR to a volatile `cdhash` that changes on every rebuild, invalidating TCC authorization after every update.
   - **Stable Signature Policy**:
     - When Apple Developer ID credentials (`MACOS_SIGNING_CERT_P12` + `MACOS_SIGNING_IDENTITY` in CI, or `RIFTSHOT_CODESIGN_IDENTITY` locally) are configured, bundles are signed with hardened runtime (`--options runtime --timestamp`) and preserved verbatim during updates.
     - For ad-hoc signed builds (`--sign -`), both CI and local packaging explicitly pin the Designated Requirement to `-r='designated => identifier "dev.csan.riftshot"'` (validated via `codesign --verify --deep --strict`). If an existing install was signed with a local Keychain certificate, the updater re-signs the staged bundle with that same certificate before swapping.
   - **Atomic In-Place Bundle Replacement**: Downloads via native `URLSession` (or `/usr/bin/curl` in CLI), verifies SHA-256 via `riftshot-core`, unpacks `/usr/bin/tar -xzf`, clears `com.apple.quarantine`, stabilizes & strictly verifies the signature, atomically swaps the `.app` bundle (or bare binary) at the exact same path with automatic rollback on failure (falling back to an elevated admin prompt if `/Applications` is not user-writable), and cleanly relaunches the updated bundle.
3. **Windows Manual Update (`crates/riftshot-win-shell/src/update/`, `dialogs/update_win.rs`, `dialogs/update_paint.rs`)**:
   - Uses built-in Windows `WinHTTP` (`winhttp.dll` with `WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY` and native OS TLS — zero OpenSSL or third-party DLLs), pure-Rust SHA-256 verification, in-process pure-Rust PKZIP extraction (`zip` + `zlib-rs` with Zip Slip & max-size guards — zero `tar.exe`, `PowerShell`, or `cmd.exe` subprocesses), and same-directory atomic `.exe` replacement with transient lock retry, automatic rollback on failure, clean hotkey/tray teardown before relaunch, and automatic startup cleanup of displaced `.update-backup.*` files. Before tray **Quit**, Windows runs the same all-dirty Editor preflight used by `WM_CLOSE`, including in-progress inline text. **Update Now** runs that preflight before download or executable replacement, so Cancel or a failed save leaves the installed binary unchanged. The relaunch path runs the preflight again in case new edits appeared during download or install, including an open inline text overlay. If an unsaved-edits dialog or Save dialog is already open, relaunch waits until that dialog and any following save finish. Shutdown still destroys the Editor without `WM_CLOSE`, so tray Quit shows that prompt once.

## 11. Feature Workflow Modules (FEAT-01 ~ FEAT-06)

- **Overlap-Aware Stitching (FEAT-01)**: `StitchConfig.overlap_mode` (`off` / `auto`) plus `stitch::stitch_owned_images` trim the rows consecutive captures share before compositing, reusing `stitch_overlap::detect_pair_overlap` and `trim_overlaps`; the CLI exposes it as `--auto-overlap`, the FFI `riftshot_stitch_rgba` / `riftshot_stitch_encoded` / `riftshot_stitch_estimate_rgba` honour the same JSON field, and both stitcher windows surface a Smart Overlap control that reports the trimmed row count. Auto trim applies only to vertical stitches. Live preview caches those trimmed source pixels: gap, padding, alignment, background, and resize edits restitch from the cache, while a queue, direction, or overlap change rebuilds it. Copy, Open in Editor, and Save use the latest full-resolution stitch. On macOS, `CoreBridge.stitchEstimate(images:)`, `CoreBridge.stitch(images:)`, and `CoreBridge.stitchPreviewPrepare` pin each queued image's existing RGBA `Data` for the FFI call.
- **Scrolling Capture (FEAT-02)**: `ScrollStitchSession` in `riftshot-core` appends frames, detects duplicates, reports a width mismatch as its own status, and renders the tall result; the Windows shell drives it from `scroll_capture.rs` (synthetic wheel input + `capture_virtual_rect_rgba`) and macOS from `ScrollCapture.swift` (CGEvent wheel injection), stopping once content stops moving. If a later frame's width differs from the previous capture, both shells tell the user the width changed and stop without treating that frame as unchanged. On Windows, that completion waits until any selection overlay has closed, opens the kept frames, and then shows the width-change notice. Both shells stop with that same message when the original region no longer fits the current desktop, without shifting or clipping the capture rectangle. Windows stops when a pixel that started on a monitor is no longer on any monitor. A selection that already included a desktop gap keeps going while that layout is unchanged. macOS reads the live display geometry on the main actor and stops if the origin, size, or scale changed. macOS keeps the scroll-selection overlay on the app delegate until the selection is confirmed or cancelled, matching area capture, so Return can dismiss the overlay and start the scroll loop. Starting scroll capture cancels a pending delayed capture, including one already waiting out the short hide delay, and a newer capture start ignores an older scroll overlay callback.
- **Inline Text & Callout Bubbles (FEAT-03)**: `AnnotationKind::Callout` renders a rounded text body with a tail clamp from `compute_callout_tail_base`, backed by `TextBoxStyle` presets (`transparent_halo`, `solid_pill`, `light_card`) selectable in both style bars; text and callouts are authored in transparent in-canvas editors (`InlineTextEditorOverlay.swift`, `editor/inline_text.rs`) using `Enter` for newlines, `Cmd/Ctrl+Enter` or click-outside to commit, and `Esc` to cancel. The Windows overlay reads the `EDIT` text while the subclass still forwards `WM_GETTEXT` to the original control procedure, so the committed annotation stays on the canvas. Both shells commit an open in-canvas editor before a tab switch, close, copy, save, undo, or stitch export. Windows also commits it before tray Quit, before **Update Now** starts replacement, and before an updater relaunch. The Windows commit completes any unfinished IME composition, flushes that result into the `EDIT`, and keeps the composition string when the caption is still unchanged, then writes the annotation onto the tab that owned the overlay. A repeated unfinished string is kept even when the caption already ends with the same committed text. A partial conversion keeps any unfinished remainder after the converted prefix, and a remainder already shown in the `EDIT` is not written a second time. A later composition is compared with the caption and caret from that new composition. If focus loss already wrote the finished composition, a leftover composition string is not inserted a second time. On macOS, a style-bar click while that editor is open keeps the overlay focused and updates the live text instead of committing first. A typed custom font size is flushed onto the overlay before an outside click commits it. A fractional handle size is kept unless the size field was edited, and a cancelled edit restores the size from when the overlay opened. Live restyling follows the overlay's own text or callout kind.
- **Background Beautifier (FEAT-04)**: `beautify::render_beautified` pads, rounds, shadows, backdrops and optionally frames the screenshot; exposed as `riftshot_beautify_rgba` / defaults / backdrop-preset JSON, applied on Copy, Save, Send to Stitcher, and Stitch Tabs from the per-tab drawer in `BeautifyPanel.swift` and `editor/beautify.rs`, and reachable headlessly via `RiftShot beautify`.
- **Pin Workflow (FEAT-05)**: pins split by responsibility (`pin/{mod,state,paint,interact,resize,titlebar,markup}.rs`, `PinWindow{Menu,Fold,InlineAnnotator}.swift`), support 1px focus-aware borders, optional drop shadow, `Cmd/Ctrl+wheel` opacity in 5% steps with a transient badge, `M`/double-click folding into a `140x28pt` capsule, and in-place highlighter/box/arrow markup with undo that Copy and Save composite.
- **Efficiency Pack (FEAT-06)**: `ShortcutAction` covers 14 actions (7 global) with platform defaults and uniqueness validation; `AppSettings.last_region` pre-fills the next capture for Repeat Last Region; `virtual_desktop::crop_virtual_desktop_selection` (FFI `riftshot_crop_virtual_desktop`) stitches a selection spanning displays at the highest intersected scale factor; `launch_at_login` drives `SMAppService` on macOS and `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` on Windows, toggled from the menu bar or tray.
