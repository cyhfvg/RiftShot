# RiftShot Architecture & Cross-Layer Contract

RiftShot adopts a **"Thin Native Shell + Shared Pure-Rust Core Library"** architecture engineered for single-file distribution with **zero external third-party dynamic libraries** and strict modular files (`<= 1000` lines per Rust source file).

## 1. Layered System Diagram

```text
+-----------------------------------------------------------------------+
|                    Unified Single-File Binary: RiftShot                |
|  - No subcommand / `gui` -> launches platform native thin shell        |
|  - `crop` / `annotate` / `stitch` / `convert` / `info`                 |
|  - `about` / `settings` -> localized metadata & shortcut CLI           |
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
|  - `ffi/`:         Panic-safe C ABI exports & explicit free functions  |
|  - `error`:        `thiserror` domain errors -> stable `FfiErrorCode`  |
+-----------------------------------------------------------------------+
```

## 2. Responsibility Boundaries

| Layer | Owns | Explicitly Excludes |
| :--- | :--- | :--- |
| **Platform Thin Shell** (`macos/RiftShotMac`, `crates/riftshot-win-shell`) | OS tray/menu-bar lifecycle, OS global hotkey registration (`RegisterEventHotKey` / `RegisterHotKey`), permission checks, multi-monitor overlay windows, floating toolbar & cursor loupe presentation, modern window controls (`AppKit` / `OffscreenDib` + `AaSurface`), clipboard/file dialogs, native CJK text rasterization | Pixel cropping math, annotation hit-testing/undo stacks, mosaic/blur filters, stitching layout math, PNG/JPEG/WebP encoding, `i18n` fallback resolution, shortcut conflict validation |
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
   - `riftshot-win-shell` and `riftshot-core` link statically into one standalone `RiftShot.exe`, depending exclusively on built-in Windows OS DLLs (`user32`, `gdi32`, `shell32`, `comdlg32`, `dwmapi`, `api-ms-win-shcore-scaling-l1-1-1`).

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
- **9 Customizable Actions**:
  - **Global**: `CaptureArea` (`⌥⌘A` / `Ctrl+Alt+A`), `CaptureToStitch` (`⌥⌘S` / `Ctrl+Alt+S`) — require at least one modifier (`Ctrl`/`Alt`/`Shift`/`Cmd`/`Win`) unless bound to `F1`–`F12`.
  - **Editor & Overlay**: `EditorUndo`, `EditorRedo`, `EditorCopy`, `EditorSave`, `EditorSendToStitch`, `EditorDelete`, `OverlayCopyColor` — validated for platform-reserved keys (`Esc`, `Return`, `Space`, arrow keys) and intra-scope conflicts, and hot-rebound live when saved in Settings.

## 6. Modernized macOS-Aligned Windows UI (`modern_ui`)

While preserving the Windows post-selection floating overlay action bar, both the Windows **Annotation Editor** and **Multi-Image Stitcher** (plus **About** and **Settings & Shortcuts**) use a flicker-free sub-pixel anti-aliased renderer (`crates/riftshot-win-shell/src/modern_ui/`):

- **`OffscreenDib` + `AaSurface`**: Renders elevated white cards (`#FFFFFF`) over a clean neutral surface (`#F4F5F8`), subtle `1px` hairline borders, soft drop shadows, recessed segmented tool capsules (`#E5E7EC` track with elevated white active pill), rounded action pills (`#0A84FF` primary, neutral secondary, soft red destructive hover), custom anchored popover dropdowns (`show_modern_dropdown_menu`), `[ - | value | + ]` numeric steppers, drag-and-drop reorderable Stitcher queue rows, and a `#1E2127` dark studio canvas/preview card matching the macOS design language.
- **Windows 11 DWM Integration**: Applies `DWMWA_WINDOW_CORNER_PREFERENCE = DWMWCP_ROUND` and matching light caption colors (`DWMWA_CAPTION_COLOR`), degrading gracefully on Windows 10.

## 7. Multi-Monitor & High-DPI Coordinate Contract

To prevent offset or blurry selections on macOS Retina (`2.0x`/`3.0x`) and Windows fractional scaling (`125%`/`150%`/`175%`):

- **Logical Coordinates (Points / DIPs)** are used by overlay windows for drawing dimmed masks, selection borders, resize handles, and dimension badges.
- **Physical Coordinates (Pixels)** are computed centrally in `riftshot_core::capture_math::logical_to_physical`:

  Given display origin $(sx, sy)$, scale factor $s$, and normalized selection $(x, y, w, h)$:
  $$\Delta x = x - sx,\quad \Delta y = y - sy$$
  $$\text{px\_x} = \text{round}(\Delta x \cdot s),\quad \text{px\_y} = \text{round}(\Delta y \cdot s)$$
  $$\text{px\_w} = \text{round}(w \cdot s),\quad \text{px\_h} = \text{round}(h \cdot s)$$

- Results are clamped against the display's physical framebuffer bounds before slicing pixels.
- Arrow-key `1px` fine-tuning steps by `1.0 / scale_factor` logical units via `nudge_logical_rect`.

## 8. Single-Window Multi-Tab Editor, Zoomable Stitcher & macOS Dynamic Dock Lifecycle

- **Single-Window Multi-Tab Editor & Direct Tab Stitching**:
  - Both macOS (`EditorWindowController` + `EditorCanvas.swift`) and Windows (`WinEditorWorkspace` + `editor/win32*.rs`) enforce a single shared Editor window hosting multiple panel tabs. Each tab owns an isolated `AnnotationSession` (50-step Undo/Redo history) and saved scroll position, while active tool, color, stroke thickness, font family, and font size remain synchronized across tabs.
  - A dedicated **Stitch Tabs** action enables automatically when `>= 2` tabs are open, rendering every open tab (with annotations burned in) and replacing the Stitcher queue directly in one click.
- **Independent Text Font Family & Font Size**:
  - `AnnotationKind::Text` carries an optional `font_family` alongside an independent `font_size` decoupled from stroke thickness. Native shells rasterize Text glyphs (both ASCII and CJK/Unicode) via CoreText/AppKit (`MacScreenCapture.rasterizeNativeText`) and Win32 GDI (`rasterize_text_gdi`), and support live restyling of a selected Text annotation via `riftshot_session_update_json` / `apply_style_to_selected_text`.
- **Zoomable Stitcher Thumbnail Preview (Lossless Export)**:
  - `StitchPreviewView.swift` (macOS, `intrinsicContentSize = noIntrinsicMetric` inside `NSScrollView`) and `StitchPreviewZoom` + clipped `HALFTONE` blitting (Windows) display stitched outputs in proportional Fit (thumbnail) mode by default so multi-image stitches never stretch the window. Users can zoom (`−`, `+`, `Fit`, `100%`, pinch/wheel) and drag-pan while **Copy**, **Open in Editor**, and **Save...** always operate on the full-resolution `lastRendered` bitmap.
- **macOS Single-Instance Dynamic Dock Activation (`AppDelegate.swift`)**:
  - Starts in `.accessory` menu-bar mode (`LSUIElement = true`) and promotes dynamically to `NSApp.setActivationPolicy(.regular)` whenever any standalone window (Editor, Stitcher, Settings, About) is open or minimized — exposing **strictly one** RiftShot icon in the Dock and `⌘Tab` switcher even when multiple standalone windows are open, complete with native `NSApp.mainMenu` (`RiftShot`, `Edit`, `Window` / `NSApp.windowsMenu`), Dock reopen (`applicationShouldHandleReopen`), and Dock quick menu (`applicationDockMenu`).
  - Automatically reverts to `.accessory` once all standalone windows close (`applicationShouldTerminateAfterLastWindowClosed -> false`), and guards against duplicate GUI processes via `NSWorkspace.shared.runningApplications` + `DistributedNotificationCenter` activation handoff.

## 9. Annotation Burn-In & Stitcher OOM Safety Guard

- **Annotation Burn-In**: `AnnotationSession` retains an immutable `base_image`, ordered `Vec<AnnotationItem>`, auto-incrementing `next_step_number`, and 50-step `undo_stack` / `redo_stack`. On export (`render_composited`), `MosaicRect`, `MosaicBrush`, `BlurRect`, and `BlurBrush` overwrite underlying pixels irreversibly in the output RGBA buffer.
- **Stitcher OOM Safety Guard**: Before allocating any stitched output buffer, `plan_stitch` evaluates cross-axis scaling, overflow-safe `u64` dimensions, and `StitchMemoryLimits` (`16384 px` max axis, `64 MP`, `256 MiB`), returning `CoreError::StitchMemoryLimitExceeded` (`FfiErrorCode = 12`) immediately before allocation if exceeded.
