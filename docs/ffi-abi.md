# RiftShot Core C ABI & JSON Protocol Specification

Header file: [`crates/riftshot-core/include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)  
Rust implementation: [`crates/riftshot-core/src/ffi.rs`](../crates/riftshot-core/src/ffi.rs)  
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
| `15` | `InvalidArgument` | Generic invalid input parameter |
| `99` | `InternalPanic` | Unexpected panic caught at the FFI boundary |

## 3. Exported C ABI Functions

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
- `RiftShotResult riftshot_session_delete(RiftShotSessionHandle *handle, uint64_t id)`
- `RiftShotResult riftshot_session_move(RiftShotSessionHandle *handle, uint64_t id, float dx, float dy)`
- `RiftShotResult riftshot_session_resize(RiftShotSessionHandle *handle, uint64_t id, const char *handle_json, float dx, float dy)`
- `RiftShotResult riftshot_session_reorder(RiftShotSessionHandle *handle, uint64_t id, const char *op_json)`
- `RiftShotResult riftshot_session_hit_test(const RiftShotSessionHandle *handle, float x, float y, float tolerance)`
- `RiftShotResult riftshot_session_snapshot_json(const RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_undo(RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_redo(RiftShotSessionHandle *handle)`
- `RiftShotImageResult riftshot_session_render_rgba(const RiftShotSessionHandle *handle)`
- `RiftShotResult riftshot_session_export_encoded(const RiftShotSessionHandle *handle, const char *options_json)`

### Multi-Image Stitcher
- `RiftShotResult riftshot_stitch_estimate_json(const char *dimensions_json, const char *config_json)`
- `RiftShotImageResult riftshot_stitch_rgba(const RiftShotRgbaSlice *images_ptr, size_t count, const char *config_json)`
- `RiftShotImageResult riftshot_stitch_encoded(const RiftShotByteSlice *buffers_ptr, size_t count, const char *config_json)`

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

### `EncodeOptions`
```json
{
  "format": "png",
  "quality": 90
}
```
Supported `format` values: `"png"`, `"jpeg"`, `"webp"`.

### `AnnotationKind` (Internally Tagged by `"type"`)
Supported `"type"` variants:
- `"rect"` (`x`, `y`, `width`, `height`, `stroke_color`, `stroke_width`, optional `fill_color`, `corner_radius`)
- `"ellipse"` (`x`, `y`, `width`, `height`, `stroke_color`, `stroke_width`, optional `fill_color`)
- `"line"` (`start`, `end`, `color`, `stroke_width`)
- `"arrow"` (`start`, `end`, `color`, `stroke_width`, `head_length`, `head_width`)
- `"highlighter"` (`points`, `color`, `stroke_width`)
- `"step_number"` (`center`, `number` (`0` = auto-increment), `radius`, `fill_color`, `text_color`, optional `border_color`, `font_size`)
- `"text"` (`x`, `y`, `text`, `font_size`, `text_color`, optional `background_color`, `padding`, `corner_radius`, optional `raster_bitmap`)
- `"mosaic_rect"` (`x`, `y`, `width`, `height`, `block_size`)
- `"mosaic_brush"` (`points`, `radius`, `block_size`)
- `"blur_rect"` (`x`, `y`, `width`, `height`, `radius`)
- `"blur_brush"` (`points`, `brush_radius`, `blur_radius`)

### `StitchConfig`
```json
{
  "direction": "vertical",
  "alignment": "center",
  "gap": 8,
  "padding": 12,
  "background": { "r": 32, "g": 34, "b": 37, "a": 255 },
  "resize_strategy": { "mode": "match_max" },
  "limits": {
    "max_width": 16384,
    "max_height": 16384,
    "max_pixels": 64000000,
    "max_bytes": 268435456
  }
}
```
`resize_strategy.mode`: `"none"`, `"match_max"`, `"match_min"`, `"match_first"`, or `{"mode": "fixed_cross_axis", "target": 1280}`.
