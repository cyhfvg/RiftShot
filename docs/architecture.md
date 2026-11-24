# RiftShot Architecture & Cross-Layer Contract

RiftShot adopts a **"Thin Native Shell + Shared Pure-Rust Core Library"** architecture engineered for single-file distribution with **zero external third-party dynamic libraries**.

## 1. Layered System Diagram

```text
+-----------------------------------------------------------------------+
|                    Unified Single-File Binary: RiftShot                |
|  - No subcommand / `gui` -> launches platform native thin shell        |
|  - `crop` / `annotate` / `stitch` / `convert` / `info` -> headless CLI |
+-----------------------------------+-----------------------------------+
                                    |
        +---------------------------+---------------------------+
        |                                                       |
        v                                                       v
+---------------------------------------+   +---------------------------------------+
|   macOS Thin Shell (macos/RiftShotMac)|   | Windows Thin Shell (riftshot-win-shell)|
|   Swift / AppKit / ScreenCaptureKit   |   | Rust / Win32 / Per-Monitor DPI v2     |
|   - Menu bar tray & Carbon hotkeys    |   | - Shell_NotifyIconW tray & hotkeys    |
|   - Screen Recording permission guide |   | - Multi-monitor virtual desktop       |
|   - Multi-screen overlay & loupe      |   | - Overlay, floating bar & 9×9 loupe   |
|   - FastStone editor & stitcher UI    |   | - 13-tool editor & stitcher panel UI  |
|   - Statically linked via build.rs    |   | - Statically linked via Cargo         |
+-------------------+-------------------+   +-------------------+-------------------+
                    | C ABI (`riftshot_core.h`)                 | Direct Rust API
                    | JSON configs + raw RGBA / encoded bytes   |
                    +---------------------+---------------------+
                                          v
+-----------------------------------------------------------------------+
|                   Shared Pure-Rust Core (`riftshot-core`)              |
|  - `capture_math`: Multi-monitor logical <-> physical DPI math & crop  |
|  - `annotate`:     Primitives, hit-testing, Undo/Redo (50), burn-in    |
|  - `text_render`:  Zero-dependency anti-aliased scalable stroke font   |
|  - `stitch`:       Vertical/Horizontal layout, alignment, scaling, OOM |
|  - `codec`:        Pure-Rust PNG (`png`), Baseline JPEG, Lossless WebP |
|  - `ffi`:          Panic-safe C ABI exports & explicit free functions  |
|  - `error`:        `thiserror` domain errors -> stable `FfiErrorCode`  |
+-----------------------------------------------------------------------+
```

## 2. Responsibility Boundaries

| Layer | Owns | Explicitly Excludes |
| :--- | :--- | :--- |
| **Platform Thin Shell** (`macos/RiftShotMac`, `crates/riftshot-win-shell`) | OS tray lifecycle, global hotkey registration, permission checks, multi-monitor overlay windows, cursor loupe presentation, clipboard/file dialogs, native CJK text rasterization when needed | Pixel cropping math, annotation hit-testing/undo stacks, mosaic/blur filters, stitching layout math, PNG/JPEG/WebP encoding |
| **Shared Rust Core** (`crates/riftshot-core`) | Coordinate normalization & DPI rounding, stateful annotation sessions, burn-in pixel rendering, stitch planning & OOM protection, PNG/JPEG/WebP codecs, panic-safe C ABI | OS window handles (`HWND`, `NSWindow`), display capture APIs, clipboard APIs, global hotkeys |
| **Unified Binary Facade** (`crates/riftshot`) | Static compilation & linking of `macos/RiftShotMac` (`build.rs`), CLI parsing (`clap`), dispatching GUI vs CLI workflows | Image processing algorithms |

## 3. Single-File Static Build Strategy

1. **Pure-Rust Codecs & Rendering**:
   - PNG uses the pure-Rust `png` crate.
   - Baseline DCT JPEG (ISO/IEC 10918-1) and Lossless WebP (`VP8L`, RFC 9649) are implemented in pure Rust inside `crates/riftshot-core/src/codec/`.
   - No `libwebp`, `libjpeg`, `libpng`, `OpenSSL`, or browser runtimes are linked.
2. **macOS (`aarch64-apple-darwin`)**:
   - `crates/riftshot/build.rs` compiles `macos/RiftShotMac/*.swift` via `swiftc -parse-as-library -emit-object` against `crates/riftshot-core/include/riftshot_core.h`, archives `libriftshot_mac_shell.a`, and statically links it alongside `riftshot-core` into the single Mach-O executable `RiftShot`.
   - `riftshot_core::ffi::ensure_ffi_symbols_linked()` guarantees C ABI symbols are preserved under LTO.
   - `otool -L target/release/RiftShot` depends exclusively on built-in macOS `/System/Library/Frameworks/*` and `/usr/lib/*`.
3. **Windows (`x86_64-pc-windows-msvc`)**:
   - `riftshot-win-shell` and `riftshot-core` link statically into one standalone `RiftShot.exe`, depending exclusively on built-in Windows OS DLLs (`user32`, `gdi32`, `shell32`, `comdlg32`, `api-ms-win-shcore-scaling-l1-1-1`).

## 4. Multi-Monitor & High-DPI Coordinate Contract

To prevent offset or blurry selections on macOS Retina (`2.0x`/`3.0x`) and Windows fractional scaling (`125%`/`150%`/`175%`):

- **Logical Coordinates (Points / DIPs)** are used by overlay windows for drawing dimmed masks, selection borders, resize handles, and dimension badges.
- **Physical Coordinates (Pixels)** are computed centrally in `riftshot_core::capture_math::logical_to_physical`:

  Given display origin $(sx, sy)$, scale factor $s$, and normalized selection $(x, y, w, h)$:
  $$\Delta x = x - sx,\quad \Delta y = y - sy$$
  $$\text{px\_x} = \text{round}(\Delta x \cdot s),\quad \text{px\_y} = \text{round}(\Delta y \cdot s)$$
  $$\text{px\_w} = \text{round}(w \cdot s),\quad \text{px\_h} = \text{round}(h \cdot s)$$

- Results are clamped against the display's physical framebuffer bounds before slicing pixels.
- Arrow-key `1px` fine-tuning steps by `1.0 / scale_factor` logical units via `nudge_logical_rect`.

## 5. Annotation & Redaction Model

RiftShot uses a **"Base Bitmap + Structured Annotation Objects + Export Burn-In"** architecture:

- `AnnotationSession` retains an immutable `base_image`, an ordered `Vec<AnnotationItem>`, an auto-incrementing `next_step_number`, and bounded `undo_stack` / `redo_stack` (default cap: **50 steps**).
- On export (`render_composited`), `MosaicRect`, `MosaicBrush`, `BlurRect`, and `BlurBrush` overwrite underlying pixels irreversibly in the output RGBA buffer so sensitive information cannot be recovered from exported PNG/JPEG/WebP files.

## 6. Multi-Image Stitching & OOM Safety Guard

Before allocating any stitched output buffer, `plan_stitch` evaluates:

1. Cross-axis aspect-ratio-preserving scaling (`None`, `MatchMax`, `MatchMin`, `MatchFirst`, `FixedCrossAxis(N)`).
2. Overflow-safe `u64` width, height, pixel count, and raw RGBA footprint (`output_width * output_height * 4`).
3. Threshold checks against `StitchMemoryLimits` (default: `16384 px` max axis, `64 MP`, `256 MiB`).

If any threshold is exceeded, `CoreError::StitchMemoryLimitExceeded` (`FfiErrorCode = 12`) is returned immediately before allocation so native UIs can alert the user to adjust parameters or export in segments.
