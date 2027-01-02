# RiftShot Core C ABI & JSON Protocol Specification

Header file: [`crates/riftshot-core/include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)  
Rust implementation: [`crates/riftshot-core/src/ffi/`](../crates/riftshot-core/src/ffi/)  
Swift wrapper: [`macos/RiftShotMac/CoreBridge.swift`](../macos/RiftShotMac/CoreBridge.swift)

## 1. Cross-Layer Memory Ownership Rules

1. **Explicit Free Requirement**: Every heap buffer (`RiftShotBuffer`) and UTF-8 error string (`char *error_message`) returned by `riftshot-core` MUST be freed explicitly by calling one of:
   - `riftshot_free_bytes(uint8_t *ptr, size_t len, size_t capacity)`
   - `riftshot_free_buffer(RiftShotBuffer buffer)`
   - `riftshot_free_string(char *ptr)`
   - `riftshot_free_result(RiftShotResult result)`
   - `riftshot_free_image_result(RiftShotImageResult result)`
2. **Static Pointers**: `riftshot_core_version()` returns a static NUL-terminated string; callers MUST NOT free it.
3. **Opaque Session Handles**: Every non-null `RiftShotSessionHandle *` created by `riftshot_session_create(...)` MUST be destroyed exactly once with `riftshot_session_destroy(handle)`.
4. **No Cross-FFI Panics**: All exported `extern "C"` entry points execute inside `std::panic::catch_unwind`; any unexpected panic is translated into `FfiErrorCode::InternalPanic (99)`.
5. **Borrowed Input Slices**: Callers keep input RGBA8 / encoded buffers alive for the duration of the FFI call. The macOS `CoreBridge.stitchEstimate(images:)`, `CoreBridge.stitch(images:)`, and `CoreBridge.stitchPreviewPrepare` wrappers pin each source `Data` buffer and pass those existing bytes to `riftshot_stitch_estimate_rgba` / `riftshot_stitch_rgba` / `riftshot_stitch_preview_prepare`.

## 2. Stable Error Codes (`FfiErrorCode`)

| Code | Name | Meaning |
| :--- | :--- | :--- |
| `0` | `Ok` | Operation succeeded |
| `1` | `NullPointer` | A required pointer argument was null |
| `2` | `InvalidUtf8` | C string argument was not valid UTF-8 |
| `3` | `InvalidJson` | JSON payload failed deserialization or serialization |
| `4` | `InvalidDimensions` | Zero or overflowing image dimensions |
| `5` | `BufferSizeMismatch` | Pixel buffer byte length != `width * height * 4` |
| `6` | `EmptySelection` | Selection collapsed to zero width or height |
| `7` | `InvalidScaleFactor` | DPI scale factor was non-positive or non-finite |
| `8` | `CropOutOfBounds` | Selection did not intersect source image bounds |
| `9` | `AnnotationNotFound` | Requested annotation ID not present in session |
| `10` | `InvalidAnnotation` | Annotation geometry or parameters failed validation |
| `11` | `EmptyStitchInput` | Stitch called with zero images |
| `12` | `StitchMemoryLimitExceeded` | Estimated output exceeded dimension, pixel, or memory safety guard |
| `13` | `UnsupportedFormat` | Format name or magic bytes unrecognized |
| `14` | `CodecError` | PNG / JPEG / WebP encoding or decoding error |
| `15` | `InvalidArgument` | Generic invalid input parameter (including shortcut validation conflicts) |
| `99` | `InternalPanic` | Unexpected panic caught at the FFI boundary |

## 3. Exported C ABI Functions (72 Symbols)

### Version & Cleanup
- `const char *riftshot_core_version(void)`
- `void riftshot_free_bytes(uint8_t *ptr, size_t len, size_t capacity)`
- `void riftshot_free_buffer(RiftShotBuffer buffer)`
- `void riftshot_free_string(char *ptr)`
- `void riftshot_free_result(RiftShotResult result)`
- `void riftshot_free_image_result(RiftShotImageResult result)`

### Capture Math & Codecs
- `RiftShotResult riftshot_logical_to_physical_json(const char *display_json, const char *selection_json)`
- `RiftShotImageResult riftshot_crop_rgba(const uint8_t *rgba_ptr, size_t rgba_len, uint32_t width, uint32_t height, const char *display_json, const char *selection_json)`
- `RiftShotResult riftshot_encode_rgba(const uint8_t *rgba_ptr, size_t rgba_len, uint32_t width, uint32_t height, const char *options_json)`
- `RiftShotImageResult riftshot_decode_image(const uint8_t *encoded_ptr, size_t encoded_len)`

### Annotation Engine (Stateless & Stateful Session)
- `RiftShotImageResult riftshot_annotate_rgba(const uint8_t *rgba_ptr, size_t rgba_len, uint32_t width, uint32_t height, const char *items_json)`
- `RiftShotSessionHandle *riftshot_session_create(const uint8_t *rgba_ptr, size_t rgba_len, uint32_t width, uint32_t height, size_t max_history)`
- `void riftshot_session_destroy(RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_add_json(RiftShotSessionHandle *handle, const char *kind_json)`
- `RiftShotResult riftshot_session_update_json(RiftShotSessionHandle *handle, uint64_t id, const char *kind_json)`
- `RiftShotResult riftshot_session_update_coalesced_json(RiftShotSessionHandle *handle, uint64_t id, const char *kind_json)` — Updates annotation `id` in place while coalescing consecutive mutations inside an open `begin_gesture` / `end_gesture` undo group.
- `RiftShotResult riftshot_session_delete(RiftShotSessionHandle *handle, uint64_t id)`
- `RiftShotResult riftshot_session_crop(RiftShotSessionHandle *handle, int32_t x, int32_t y, uint32_t width, uint32_t height)` — Undoably crops `base_image` and translates surviving annotations without double-burning.
- `RiftShotResult riftshot_session_duplicate(RiftShotSessionHandle *handle, uint64_t id, float dx, float dy)` — Clones annotation `id` translated by `(dx, dy)` in one undo step; returns the new ID as UTF-8 digits.
- `RiftShotResult riftshot_session_rotate_cw(RiftShotSessionHandle *handle)` — Undoably bakes annotations and rotates the session 90 degrees clockwise.
- `RiftShotResult riftshot_session_flip_horizontal(RiftShotSessionHandle *handle)` — Undoably bakes annotations and mirrors the session horizontally.
- `RiftShotResult riftshot_session_move(RiftShotSessionHandle *handle, uint64_t id, float dx, float dy)`
- `RiftShotResult riftshot_session_begin_gesture(RiftShotSessionHandle *handle)` — Opens a pointer-drag or batch undo group. Mutations inside the group share one undo step. Later actual writes in that group still advance the session revision.
- `RiftShotResult riftshot_session_end_gesture(RiftShotSessionHandle *handle)` — Closes the undo group.
- `RiftShotResult riftshot_session_resize(RiftShotSessionHandle *handle, uint64_t id, const char *handle_json, float dx, float dy)`
- `RiftShotResult riftshot_session_reorder(RiftShotSessionHandle *handle, uint64_t id, const char *op_json)`
- `RiftShotResult riftshot_session_hit_test(const RiftShotSessionHandle *handle, float x, float y, float tolerance)`
- `RiftShotResult riftshot_session_selection_outline(const RiftShotSessionHandle *handle, uint64_t id)` — Returns `{"shape":"rect","x":i32,"y":i32,"w":i32,"h":i32}` or `{"shape":"line","start":{"x":f32,"y":f32},"end":{"x":f32,"y":f32}}` (or `AnnotationNotFound` if `id` does not exist). Callout outlines cover the bubble and tail; bubble resize handles still sit on the bubble, and the tail is a separate handle. Lines and arrows use the line outline.
- `RiftShotResult riftshot_session_resize_handles(const RiftShotSessionHandle *handle, uint64_t id)` — Returns JSON `[{"handle":"top_left","point":{"x":f32,"y":f32}}, ...]` for the handles native shells draw and hit-test.
- `RiftShotResult riftshot_session_hit_test_handle(RiftShotSessionHandle *handle, uint64_t id, float x, float y, float viewport_scale, uint8_t *out_handle)` — Hit-tests resize handles (corners, edges, line endpoints, and callout tail tip) of annotation `id` in image space. Handle centers match `riftshot_session_resize_handles`. When hit squares overlap, the nearest handle wins. Writes a `RIFTSHOT_HANDLE_*` integer code into `out_handle` (`0` = none).
- `RiftShotResult riftshot_session_snapshot_json(const RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_undo(RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_redo(RiftShotSessionHandle *handle)`
- `uint64_t riftshot_session_revision(const RiftShotSessionHandle *handle)` — Returns the monotonic session revision counter (`0` on initial state, incremented on every actual content/geometry/transform mutation, including later writes inside an open drag gesture, and restored on undo/redo) for exact dirty-state tracking.
- `RiftShotImageResult riftshot_session_render_rgba(const RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_begin_drag(RiftShotSessionHandle *handle, uint64_t id)` — Caches an underlay so later moves of `id` patch one annotation.
- `RiftShotResult riftshot_session_patch_drag(RiftShotSessionHandle *handle, int32_t *out_x, int32_t *out_y, uint32_t *out_width, uint32_t *out_height)` — Tightly packed RGBA8 of the dirty rectangle. Width or height `0` means nothing visible changed.
- `RiftShotResult riftshot_session_end_drag(RiftShotSessionHandle *handle)` — Drops the drag preview cache.
- `RiftShotResult riftshot_session_export_encoded(const RiftShotSessionHandle *handle, const char *options_json)`

### Multi-Image Stitcher
- `RiftShotResult riftshot_stitch_estimate_json(const char *dimensions_json, const char *config_json)` — Plans from dimensions only. Auto overlap cannot trim without pixels.
- `RiftShotResult riftshot_stitch_estimate_rgba(const RiftShotRgbaSlice *images_ptr, size_t count, const char *config_json)` — Plans from RGBA8 pixels and applies Auto overlap trim before the memory guard.
- `RiftShotImageResult riftshot_stitch_rgba(const RiftShotRgbaSlice *images_ptr, size_t count, const char *config_json)`
- `RiftShotImageResult riftshot_stitch_encoded(const RiftShotByteSlice *buffers_ptr, size_t count, const char *config_json)`
- `RiftShotStitchPreviewHandle *riftshot_stitch_preview_create(void)` — Creates a cache that keeps overlap-trimmed source pixels.
- `void riftshot_stitch_preview_destroy(RiftShotStitchPreviewHandle *handle)` — Frees the preview cache.
- `RiftShotResult riftshot_stitch_preview_prepare(RiftShotStitchPreviewHandle *handle, const RiftShotRgbaSlice *images_ptr, size_t count, const char *direction, const char *overlap_mode)` — Rebuilds trimmed pixels when the queue, axis, or overlap policy changes. Returns JSON `{"trim_rows":N}`.
- `RiftShotResult riftshot_stitch_preview_estimate(const RiftShotStitchPreviewHandle *handle, const char *config_json)` — Plans from the cached trimmed pixels. Gap and other layout fields may change without another overlap detect.
- `RiftShotImageResult riftshot_stitch_preview_render(const RiftShotStitchPreviewHandle *handle, const char *config_json)` — Stitches the cached trimmed pixels with the current layout config.

### Screenshot Beautifier (FEAT-04)
- `RiftShotImageResult riftshot_beautify_rgba(const uint8_t *rgba_ptr, size_t rgba_len, uint32_t width, uint32_t height, const char *config_json)` — Applies padding, rounded corners, an optional drop shadow, a backdrop fill and an optional `16:9` / `4:3` / `1:1` frame to an RGBA8 screenshot, returning the framed RGBA8 image.
- `RiftShotResult riftshot_beautify_defaults_json(void)` — Returns the default `BeautifyConfig` as UTF-8 JSON so shells can seed their drawer.
- `RiftShotResult riftshot_beautify_backdrop_json(uint32_t preset)` — Returns one `BackdropFill` preset (`0` parchment gradient, `1` solid white, `2` solid dark `#272729`) as UTF-8 JSON.

### Scrolling Capture Session (FEAT-02)
- `RiftShotScrollSessionHandle *riftshot_scroll_session_create(uint32_t max_rows)` — Creates a scroll-stitch session bounded to `max_rows` output rows (`0` = unlimited).
- `void riftshot_scroll_session_destroy(RiftShotScrollSessionHandle *handle)` — Frees the session and every accepted frame.
- `RiftShotResult riftshot_scroll_session_push_frame(RiftShotScrollSessionHandle *handle, const uint8_t *rgba_ptr, size_t rgba_len, uint32_t width, uint32_t height)` — Appends one frame, trimming the rows it shares with the previous capture; returns `{"status":"appended","new_rows":N,"overlap_rows":M}`, `{"status":"duplicate"}`, or `{"status":"width_mismatch"}` when the new frame width differs from the previous capture.
- `RiftShotImageResult riftshot_scroll_session_render(const RiftShotScrollSessionHandle *handle)` — Renders every accepted frame into one tall RGBA8 image.

### Cross-Monitor Selection (FEAT-06)
- `RiftShotImageResult riftshot_crop_virtual_desktop(const char *selection_json, const RiftShotMonitorFrame *monitors, size_t count)` — Composites a logical-point selection that may straddle several displays. Each `RiftShotMonitorFrame` carries `logical_bounds` (`x`, `y`, `width`, `height`), `scale_factor` and the monitor's RGBA8 snapshot; the output canvas is rendered at the highest intersected scale factor and `FfiErrorCode::EmptySelection` is returned when the rectangle intersects no monitor.

### Internationalization (`i18n`), Embedded Icons, About & Settings
- `RiftShotResult riftshot_i18n_locales_json(void)` — Returns JSON array of all compiled-in `LocaleDescriptor` objects (`code`, `native_name`, `english_name`, with `"en"` first).
- `RiftShotResult riftshot_i18n_bundle_json(const char *locale_code)` — Updates the active core locale and returns the resolved `TranslationBundle` JSON (`code`, `native_name`, `english_name`, `strings`) merged over the `"en"` fallback catalog.
- `RiftShotResult riftshot_about_metadata_json(const char *locale_code)` — Returns `AboutMetadata` JSON containing strictly the 5 required fields (`name`, `version`, `slogan`, `author`, `repository`).
- `RiftShotResult riftshot_app_icon_png(uint32_t target_px)` — Returns raw embedded macOS PNG icon bytes for the nearest resolution `>= target_px` (`16`, `32`, `64`, `128`, `256`, `512`).
- `RiftShotResult riftshot_settings_load_json(const char *platform)` — Loads persisted `AppSettings` from disk (or platform defaults with `"en"` language for `"macos"` / `"windows"` / `"other"`) and returns an enriched `FfiSettingsSnapshot` JSON (`settings` + `resolved` shortcut descriptors).
- `RiftShotResult riftshot_settings_default_json(const char *platform)` — Returns factory-default `AppSettings` + `resolved` shortcut descriptors as `FfiSettingsSnapshot` JSON for `platform`.
- `RiftShotResult riftshot_settings_save_json(const char *platform, const char *settings_json)` — Validates and persists `AppSettings` atomically for `platform`, returning the normalized `FfiSettingsSnapshot` JSON.
- `RiftShotResult riftshot_settings_set_shortcut_macos_json(const char *settings_json, const char *action_name, uint16_t key_code, uint16_t carbon_modifiers)` — Validates a recorded macOS `NSEvent.keyCode` (`kVK_*`) + Carbon modifier bitmask against `settings_json` and returns updated `FfiSettingsSnapshot` JSON without writing to disk yet (or a localized error message on `FfiErrorCode::InvalidArgument`).

### Manual Software Update & Pure-Rust SHA-256 Verification
- `RiftShotResult riftshot_update_config_json(void)` — Returns manual update metadata JSON (`current_version`, `api_url` honoring `RIFTSHOT_UPDATE_API_URL` only for `https://` without userinfo, loopback `http://127.0.0.1` / `http://localhost`, or a `file://` fixture, otherwise the default GitHub endpoint, `releases_url`, `target_triple`).
- `RiftShotResult riftshot_update_evaluate_release_json(const char *current_version, const char *platform_target, const char *github_release_json)` — Evaluates a GitHub Releases API JSON payload against `current_version` and `platform_target` (`"aarch64-apple-darwin"` / `"x86_64-pc-windows-msvc"`), returning `UpdateCheckResult` JSON (`has_update`, matched platform `asset`, `checksums_url`, `release_notes`).
- `RiftShotResult riftshot_update_verify_sha256(const uint8_t *data_ptr, size_t data_len, const char *manifest_text, const char *asset_name)` — Computes a pure-Rust FIPS 180-4 SHA-256 digest over `(data_ptr, data_len)` and constant-time verifies it against the entry for `asset_name` in `SHA256SUMS.txt` (`manifest_text`), returning `{"sha256":"<hex>"}` on match or `FfiErrorCode::InvalidArgument` on mismatch/missing entry.

### Screenshot History & Local-Time Quick Save
- `RiftShotResult riftshot_history_record_rgba(const uint8_t *data, size_t len, uint32_t width, uint32_t height)` — Encodes and saves a confirmed RGBA8 screenshot into the local history folder as `riftshot-YYYYMMDD_HHMMSS.png` (local wall-clock, the same stamp as Save; a second capture in that second appends `01`) when `history_enabled` is true, pruning to `history_limit` (default 20, max 100) and returning one `HistoryEntry` JSON object. History is disabled by default.
- `RiftShotResult riftshot_history_list_json(void)` — Returns the newest local history entries (up to the configured `history_limit`) as a JSON array of `{ "name", "path" }`. `name` is `riftshot-YYYYMMDD_HHMMSS.png`.
- `RiftShotResult riftshot_history_clear(void)` — Deletes all saved PNG entries inside the local history directory and returns the removed count as a JSON integer.
- `RiftShotResult riftshot_history_dir_utf8(void)` — Returns the resolved local screenshot history directory path as UTF-8 bytes without creating it.
- `RiftShotResult riftshot_quick_save_rgba(const uint8_t *data, size_t len, uint32_t width, uint32_t height, const char *directory_utf8, const char *template_utf8, int32_t quality_original)` — Expands local wall-clock tokens (`{yyyy}`, `{MM}`, `{dd}`, `{HH}`, `{mm}`, `{ss}`, `{index}`) with collision avoidance, writes a PNG to `directory_utf8` (defaulting to `Pictures/RiftShot` when empty), and returns the saved UTF-8 path.

## 4. JSON Payload Schemas

### `DisplayGeometry` & `LogicalRect`
```json
{
  "origin_x": -1440.0,
  "origin_y": 0.0,
  "width": 1440.0,
  "height": 900.0,
  "scale_factor": 2.0
}
```
```json
{
  "x": -1340.0,
  "y": 50.0,
  "width": 400.0,
  "height": 300.0
}
```

### `AboutMetadata`
```json
{
  "name": "RiftShot",
  "version": "0.2.6",
  "slogan": "Capture, annotate, and stitch screenshots with native speed.",
  "author": "cSan",
  "repository": "https://github.com/cyhfvg/RiftShot"
}
```

### `AppSettings` & `FfiSettingsSnapshot`
`AppSettings` persisted on disk (and accepted by `riftshot_settings_save_json` / `riftshot_settings_set_shortcut_macos_json`):
```json
{
  "language": "en",
  "copy_quality": "compressed",
  "save_quality": "original",
  "capture_delay_secs": 3,
  "save_directory": "",
  "filename_template": "RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}",
  "history_enabled": false,
  "history_limit": 20,
  "launch_at_login": false,
  "shortcuts": {
    "capture_area": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": true }, "key": "A" },
    "capture_to_stitch": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": true }, "key": "S" },
    "repeat_last_region": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": true }, "key": "R" },
    "window_pick": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": true }, "key": "W" },
    "scroll_capture": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": true }, "key": "L" },
    "quick_pin": { "modifiers": { "ctrl": true, "alt": false, "shift": false, "meta": true }, "key": "P" },
    "paste_clipboard_pin": { "modifiers": { "ctrl": true, "alt": false, "shift": true, "meta": true }, "key": "V" },
    "editor_undo": { "modifiers": { "ctrl": false, "alt": false, "shift": false, "meta": true }, "key": "Z" },
    "editor_redo": { "modifiers": { "ctrl": false, "alt": false, "shift": true, "meta": true }, "key": "Z" },
    "editor_copy": { "modifiers": { "ctrl": false, "alt": false, "shift": false, "meta": true }, "key": "C" },
    "editor_save": { "modifiers": { "ctrl": false, "alt": false, "shift": false, "meta": true }, "key": "S" },
    "editor_send_to_stitch": { "modifiers": { "ctrl": false, "alt": false, "shift": false, "meta": true }, "key": "T" },
    "editor_delete": { "modifiers": { "ctrl": false, "alt": false, "shift": false, "meta": false }, "key": "Backspace" },
    "overlay_copy_color": { "modifiers": { "ctrl": false, "alt": false, "shift": false, "meta": false }, "key": "C" }
  }
}
```
The `riftshot_settings_*_json` exports wrap `AppSettings` in an `FfiSettingsSnapshot` object alongside precomputed platform display badges and macOS Carbon keybindings:
```json
{
  "settings": { "...": "AppSettings" },
  "resolved": {
    "capture_area": { "display": "⌃⌘A", "carbon_modifiers": 4352, "carbon_keycode": 0 }
  }
}
```

### `EncodeOptions`
```json
{
  "format": "png",
  "quality": 90,
  "output_quality": "original"
}
```
- `output_quality`: `"original"` (pixel-exact lossless RGB/RGBA PNG or JPEG `q=95`) or `"compressed"` (visually lossless 256-color edge-preserving PNG8 at original resolution or JPEG `q=80`; defaults to `"original"` when omitted).
Supported `format` values: `"png"`, `"jpeg"`, `"webp"`.

### `AnnotationKind` (Internally Tagged by `"type"`)
Supported `"type"` variants:
- `"rect"` (`x`, `y`, `width`, `height`, `stroke_color`, `stroke_width`, optional `line_style` (`"solid"` | `"dashed"`), optional `fill_color`, `corner_radius`)
- `"ellipse"` (`x`, `y`, `width`, `height`, `stroke_color`, `stroke_width`, optional `line_style` (`"solid"` | `"dashed"`), optional `fill_color`)
- `"line"` (`start`, `end`, `color`, `stroke_width`, optional `line_style` (`"solid"` | `"dashed"`))
- `"arrow"` (`start`, `end`, `color`, `stroke_width`, `head_length`, `head_width`, optional `line_style` (`"solid"` | `"dashed"`))
- `"pen"` (`points`, `color`, `stroke_width`)
- `"eraser"` (`points`, `stroke_width` — restores underlying `base_image` pixels along the stroke)
- `"highlighter"` (`points`, `color`, `stroke_width`)
- `"spotlight"` (`x`, `y`, `width`, `height`, `mask_color` — dims canvas outside the highlight rectangle)
- `"mask"` (`x`, `y`, `width`, `height`, `mask_color` — fills the rectangle with translucent/solid mask color)
- `"step_number"` (`center`, `number` (`0` = auto-increment), `radius`, `fill_color`, `text_color`, optional `border_color`, `font_size`)
- `"text"` (`x`, `y`, `text`, optional `font_family`, `font_size`, `text_color`, optional `background_color`, `padding`, `corner_radius`, optional `raster_bitmap`). Live re-styling of a selected text annotation uses `riftshot_session_snapshot_json` to inspect current style fields and `riftshot_session_update_json` to commit re-rasterized updates with Undo/Redo support.
- `"callout"` (`x`, `y`, `text`, optional `font_family`, `font_size`, `text_color`, optional `background_color`, `padding`, `corner_radius`, `style` (`"transparent_halo"` / `"solid_pill"` / `"light_card"`), `tail_tip` (`{x, y}` apex the bubble tail points at), optional `raster_bitmap`). The tail base is clamped away from rounded corners; a tail tip inside the bubble body renders no tail.
- `"mosaic_rect"` (`x`, `y`, `width`, `height`, `block_size`)
- `"mosaic_brush"` (`points`, `radius`, `block_size`)
- `"blur_rect"` (`x`, `y`, `width`, `height`, `radius`)
- `"blur_brush"` (`points`, `brush_radius`, `blur_radius`)

### `BeautifyConfig`
```json
{
  "padding": 64,
  "corner_radius": 16,
  "shadow": true,
  "backdrop": { "vertical": { "top": [245, 245, 247, 255], "bottom": [225, 228, 232, 255] } },
  "aspect": "wide"
}
```
- `backdrop` is either `{ "solid": [r, g, b, a] }` or `{ "vertical": { "top": [r,g,b,a], "bottom": [r,g,b,a] } }`.
- `aspect` is `null`, `"wide"` (`16:9`), `"classic"` (`4:3`) or `"square"` (`1:1`).

### `StitchConfig`
```json
{
  "direction": "vertical",
  "alignment": "center",
  "gap": 8,
  "padding": 12,
  "background": { "r": 32, "g": 34, "b": 37, "a": 255 },
  "resize_strategy": { "mode": "match_max" },
  "overlap_mode": "off",
  "limits": {
    "max_width": 16384,
    "max_height": 16384,
    "max_pixels": 64000000,
    "max_bytes": 268435456
  }
}
```
`resize_strategy.mode`: `"none"`, `"match_max"`, `"match_min"`, `"match_first"`, or `{"mode": "fixed_cross_axis", "target": 1280}`. `overlap_mode` is `"off"` or `"auto"`. Auto trim applies only when `direction` is `"vertical"`.

### `UpdateConfig` & `UpdateCheckResult`
`riftshot_update_config_json()` returns:
```json
{
  "current_version": "0.2.6",
  "api_url": "https://api.github.com/repos/cyhfvg/RiftShot/releases/latest",
  "releases_url": "https://github.com/cyhfvg/RiftShot/releases",
  "target_triple": "aarch64-apple-darwin"
}
```
`riftshot_update_evaluate_release_json(...)` returns:
```json
{
  "current_version": "0.2.6",
  "latest_version": "0.2.6",
  "tag_name": "v0.2.6",
  "has_update": false,
  "release_notes": "### Highlights\n...",
  "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v0.2.6",
  "published_at": "2026-12-23T22:47:25Z",
  "asset": {
    "name": "RiftShot-v0.2.6-aarch64-apple-darwin.tar.gz",
    "download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.6/RiftShot-v0.2.6-aarch64-apple-darwin.tar.gz",
    "size": 3916652
  },
  "checksums_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.2.6/SHA256SUMS.txt",
  "target_triple": "aarch64-apple-darwin"
}
```
