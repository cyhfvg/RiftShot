#ifndef RIFTSHOT_CORE_H
#define RIFTSHOT_CORE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/**
 * Owned heap byte buffer returned by riftshot-core.
 * Must be released with riftshot_free_buffer() or riftshot_free_bytes().
 */
typedef struct RiftShotBuffer {
    uint8_t *data;
    size_t len;
    size_t capacity;
} RiftShotBuffer;

/**
 * Borrowed read-only byte slice passed into riftshot-core.
 */
typedef struct RiftShotByteSlice {
    const uint8_t *data;
    size_t len;
} RiftShotByteSlice;

/**
 * Borrowed read-only RGBA8 image descriptor passed into riftshot-core.
 */
typedef struct RiftShotRgbaSlice {
    const uint8_t *data;
    size_t len;
    uint32_t width;
    uint32_t height;
} RiftShotRgbaSlice;

/**
 * Generic C ABI return struct carrying error code, optional UTF-8 error message,
 * and optional heap-allocated byte/JSON payload.
 */
typedef struct RiftShotResult {
    int32_t code;
    char *error_message;
    RiftShotBuffer buffer;
} RiftShotResult;

/**
 * Image C ABI return struct carrying error code, optional UTF-8 error message,
 * image dimensions, and heap-allocated RGBA8 pixel bytes.
 */
typedef struct RiftShotImageResult {
    int32_t code;
    char *error_message;
    uint32_t width;
    uint32_t height;
    RiftShotBuffer rgba;
} RiftShotImageResult;

/**
 * Opaque stateful annotation editing session handle.
 */
typedef struct RiftShotSessionHandle RiftShotSessionHandle;

/**
 * Opaque stitch preview cache that keeps overlap-trimmed source pixels.
 */
typedef struct RiftShotStitchPreviewHandle RiftShotStitchPreviewHandle;

/** Returns a static NUL-terminated semantic version string (do NOT free). */
const char *riftshot_core_version(void);

/** Explicitly frees raw bytes allocated by riftshot-core. */
void riftshot_free_bytes(uint8_t *ptr, size_t len, size_t capacity);

/** Explicitly frees a RiftShotBuffer allocated by riftshot-core. */
void riftshot_free_buffer(RiftShotBuffer buffer);

/** Explicitly frees a UTF-8 error string allocated by riftshot-core. */
void riftshot_free_string(char *ptr);

/** Explicitly frees both error_message and buffer inside a RiftShotResult. */
void riftshot_free_result(RiftShotResult result);

/** Explicitly frees both error_message and rgba buffer inside a RiftShotImageResult. */
void riftshot_free_image_result(RiftShotImageResult result);

/** Converts logical display selection JSON into physical pixel rectangle JSON. */
RiftShotResult riftshot_logical_to_physical_json(
    const char *display_json,
    const char *selection_json
);

/** Crops a full-display RGBA8 buffer using logical selection coordinates and display DPI metadata. */
RiftShotImageResult riftshot_crop_rgba(
    const uint8_t *rgba_ptr,
    size_t rgba_len,
    uint32_t width,
    uint32_t height,
    const char *display_json,
    const char *selection_json
);

/** One monitor frame passed into riftshot_crop_virtual_desktop(). */
typedef struct RiftShotMonitorFrame {
    RiftShotRgbaSlice image;
    double origin_x;
    double origin_y;
    double width;
    double height;
    double scale_factor;
} RiftShotMonitorFrame;

/** Crops a selection rectangle that may span multiple monitors using frozen per-display captures. */
RiftShotImageResult riftshot_crop_virtual_desktop(
    const char *selection_json,
    const RiftShotMonitorFrame *monitors,
    size_t count
);

/** Encodes an RGBA8 image into PNG, JPEG, or WebP bytes according to EncodeOptions JSON. */
RiftShotResult riftshot_encode_rgba(
    const uint8_t *rgba_ptr,
    size_t rgba_len,
    uint32_t width,
    uint32_t height,
    const char *options_json
);

/** Applies padding, rounded corners, shadow and backdrop to an RGBA8 screenshot (BeautifyConfig JSON). */
RiftShotImageResult riftshot_beautify_rgba(
    const uint8_t *rgba_ptr,
    size_t rgba_len,
    uint32_t width,
    uint32_t height,
    const char *config_json
);

/** Returns the default BeautifyConfig as UTF-8 JSON. */
RiftShotResult riftshot_beautify_defaults_json(void);

/** Returns one BackdropFill preset (0 gradient, 1 white, 2 dark) as UTF-8 JSON. */
RiftShotResult riftshot_beautify_backdrop_json(uint32_t preset);

/** Decodes PNG, JPEG, or lossless WebP bytes into RGBA8 pixels. */
RiftShotImageResult riftshot_decode_image(
    const uint8_t *encoded_ptr,
    size_t encoded_len
);

/** Statelessly renders a JSON array of AnnotationItem objects onto an RGBA8 image. */
RiftShotImageResult riftshot_annotate_rgba(
    const uint8_t *rgba_ptr,
    size_t rgba_len,
    uint32_t width,
    uint32_t height,
    const char *items_json
);

/** Creates a stateful annotation editing session (max_history == 0 defaults to 50). */
RiftShotSessionHandle *riftshot_session_create(
    const uint8_t *rgba_ptr,
    size_t rgba_len,
    uint32_t width,
    uint32_t height,
    size_t max_history
);

/** Destroys a session handle created by riftshot_session_create(). */
void riftshot_session_destroy(RiftShotSessionHandle *handle);

/** Opaque scroll-stitch session handle for long-screenshot capture. */
typedef struct RiftShotScrollSessionHandle RiftShotScrollSessionHandle;

/** Creates an empty scroll-stitch session capped at max_rows output rows (0 = unlimited). */
RiftShotScrollSessionHandle *riftshot_scroll_session_create(uint32_t max_rows);

/** Destroys a scroll session handle created by riftshot_scroll_session_create(). */
void riftshot_scroll_session_destroy(RiftShotScrollSessionHandle *handle);

/** Appends one scroll frame; returns JSON {"status":"appended","new_rows":N,"overlap_rows":M}, {"status":"duplicate"}, or {"status":"width_mismatch"}. */
RiftShotResult riftshot_scroll_session_push_frame(
    RiftShotScrollSessionHandle *handle,
    const uint8_t *rgba_ptr,
    size_t rgba_len,
    uint32_t width,
    uint32_t height
);

/** Renders all accepted scroll frames into one vertically stitched RGBA8 image. */
RiftShotImageResult riftshot_scroll_session_render(const RiftShotScrollSessionHandle *handle);

/** Adds a JSON AnnotationKind to the session; returns {"id", "next_step_number"}. */
RiftShotResult riftshot_session_add_json(
    RiftShotSessionHandle *handle,
    const char *kind_json
);

/** Replaces an existing annotation by id with updated JSON AnnotationKind. */
RiftShotResult riftshot_session_update_json(
    RiftShotSessionHandle *handle,
    uint64_t id,
    const char *kind_json
);

/** Deletes an annotation by id from the session. */
RiftShotResult riftshot_session_delete(
    RiftShotSessionHandle *handle,
    uint64_t id
);

/** Crops the session composite to a rectangle and shifts annotations. */
RiftShotResult riftshot_session_crop(
    RiftShotSessionHandle *handle,
    int32_t x,
    int32_t y,
    uint32_t width,
    uint32_t height
);

/** Duplicates an annotation and returns the new id as UTF-8 digits. */
RiftShotResult riftshot_session_duplicate(
    RiftShotSessionHandle *handle,
    uint64_t id,
    float dx,
    float dy
);

/** Rotates the session 90 degrees clockwise while preserving vector annotations. */
RiftShotResult riftshot_session_rotate_cw(RiftShotSessionHandle *handle);

/** Mirrors the session left to right while preserving vector annotations. */
RiftShotResult riftshot_session_flip_horizontal(RiftShotSessionHandle *handle);

/** Translates an annotation by (dx, dy) pixels. */
RiftShotResult riftshot_session_move(
    RiftShotSessionHandle *handle,
    uint64_t id,
    float dx,
    float dy
);

/** Opens a pointer-drag undo group. Moves inside the group share one undo step. Later actual writes still advance the session revision. */
RiftShotResult riftshot_session_begin_gesture(RiftShotSessionHandle *handle);

/** Closes the pointer-drag undo group opened by riftshot_session_begin_gesture. */
RiftShotResult riftshot_session_end_gesture(RiftShotSessionHandle *handle);

/** Resizes an annotation (or moves line/arrow endpoints) by handle JSON and (dx, dy). */
RiftShotResult riftshot_session_resize(
    RiftShotSessionHandle *handle,
    uint64_t id,
    const char *handle_json,
    float dx,
    float dy
);

/** Returns the current content revision counter (advanced on later in-gesture writes; restored by undo/redo; 0 on null handle). */
uint64_t riftshot_session_revision(const RiftShotSessionHandle *handle);

/** Reorders an annotation in the session Z-order stack according to LayerOrderOp JSON. */
RiftShotResult riftshot_session_reorder(
    RiftShotSessionHandle *handle,
    uint64_t id,
    const char *op_json
);

/** Top-most-first hit test at (x, y); returns {"id": u64 | null}. */
RiftShotResult riftshot_session_hit_test(
    const RiftShotSessionHandle *handle,
    float x,
    float y,
    float tolerance
);

/** Returns FastStone-style selection outline JSON ({"shape":"rect",...} or {"shape":"line",...}) for one annotation. */
RiftShotResult riftshot_session_selection_outline(
    const RiftShotSessionHandle *handle,
    uint64_t id
);

/** Returns resize-handle JSON ([{"handle":"top_left","point":{"x":..,"y":..}}, ...]) for one annotation. */
RiftShotResult riftshot_session_resize_handles(
    const RiftShotSessionHandle *handle,
    uint64_t id
);

/** Returns serialized SessionSnapshot JSON (items, next_step_number, undo_count, redo_count). */
RiftShotResult riftshot_session_snapshot_json(
    const RiftShotSessionHandle *handle
);

/** Undoes the last edit inside the session. */
RiftShotResult riftshot_session_undo(RiftShotSessionHandle *handle);

/** Redoes the last undone edit inside the session. */
RiftShotResult riftshot_session_redo(RiftShotSessionHandle *handle);

/** Renders and burns all active annotations into an RGBA8 image. */
RiftShotImageResult riftshot_session_render_rgba(
    const RiftShotSessionHandle *handle
);

/** Caches an underlay so later moves of `id` patch one annotation instead of the whole image. */
RiftShotResult riftshot_session_begin_drag(RiftShotSessionHandle *handle, uint64_t id);

/** Drops the drag-preview cache opened by `riftshot_session_begin_drag`. */
RiftShotResult riftshot_session_end_drag(RiftShotSessionHandle *handle);

/**
 * Returns tightly packed RGBA8 for the rectangle dirtied by the latest selection move.
 * `*out_width` or `*out_height` of 0 means nothing visible changed.
 */
RiftShotResult riftshot_session_patch_drag(
    RiftShotSessionHandle *handle,
    int32_t *out_x,
    int32_t *out_y,
    uint32_t *out_width,
    uint32_t *out_height
);

/** Renders and encodes the active session into PNG, JPEG, or WebP bytes. */
RiftShotResult riftshot_session_export_encoded(
    const RiftShotSessionHandle *handle,
    const char *options_json
);

/** Estimates stitch output dimensions and memory footprint before allocating pixels. */
RiftShotResult riftshot_stitch_estimate_json(
    const char *dimensions_json,
    const char *config_json
);

/** Estimates a stitch plan from RGBA8 pixels, applying Auto overlap trim when requested. */
RiftShotResult riftshot_stitch_estimate_rgba(
    const RiftShotRgbaSlice *images_ptr,
    size_t count,
    const char *config_json
);

/** Stitches an array of raw RGBA8 images into one RGBA8 image. */
RiftShotImageResult riftshot_stitch_rgba(
    const RiftShotRgbaSlice *images_ptr,
    size_t count,
    const char *config_json
);

/** Decodes and stitches an array of PNG/JPEG/WebP images into one RGBA8 image. */
RiftShotImageResult riftshot_stitch_encoded(
    const RiftShotByteSlice *buffers_ptr,
    size_t count,
    const char *config_json
);

/** Creates an empty stitch preview cache handle. */
RiftShotStitchPreviewHandle *riftshot_stitch_preview_create(void);

/** Frees a stitch preview cache handle. */
void riftshot_stitch_preview_destroy(RiftShotStitchPreviewHandle *handle);

/** Rebuilds overlap-trimmed source pixels for the current queue, axis, and overlap policy. */
RiftShotResult riftshot_stitch_preview_prepare(
    RiftShotStitchPreviewHandle *handle,
    const RiftShotRgbaSlice *images_ptr,
    size_t count,
    const char *direction,
    const char *overlap_mode
);

/** Estimates a stitch plan from cached overlap-trimmed pixels. */
RiftShotResult riftshot_stitch_preview_estimate(
    const RiftShotStitchPreviewHandle *handle,
    const char *config_json
);

/** Stitches cached overlap-trimmed pixels with the current layout config. */
RiftShotImageResult riftshot_stitch_preview_render(
    const RiftShotStitchPreviewHandle *handle,
    const char *config_json
);

/** Returns a JSON array of all compiled-in locales (with "en" first). */
RiftShotResult riftshot_i18n_locales_json(void);

/** Returns the resolved TranslationBundle JSON for locale_code (falling back to "en"). */
RiftShotResult riftshot_i18n_bundle_json(const char *locale_code);

/** Returns localized AboutMetadata JSON (name, version, slogan, author, repository). */
RiftShotResult riftshot_about_metadata_json(const char *locale_code);

/** Returns embedded macOS PNG icon bytes for target_px (16, 32, 64, 128, 256, 512). */
RiftShotResult riftshot_app_icon_png(uint32_t target_px);

/** Loads user settings from disk (or defaults with language="en") as an enriched snapshot JSON. */
RiftShotResult riftshot_settings_load_json(const char *platform);

/** Returns default user settings (language="en") for platform as an enriched snapshot JSON. */
RiftShotResult riftshot_settings_default_json(const char *platform);

/** Validates and persists AppSettings JSON to disk, returning the normalized snapshot JSON. */
RiftShotResult riftshot_settings_save_json(
    const char *platform,
    const char *settings_json
);

/** Validates and applies a macOS key event to action_name inside settings_json. */
RiftShotResult riftshot_settings_set_shortcut_macos_json(
    const char *settings_json,
    const char *action_name,
    uint16_t key_code,
    uint16_t carbon_modifiers
);

/** Replaces an annotation inside an open undo gesture without another snapshot. */
RiftShotResult riftshot_session_update_coalesced_json(
    RiftShotSessionHandle *handle,
    uint64_t id,
    const char *kind_json
);

/** Writes the resize handle code under (x, y) for `id` into out_handle (0 = none). */
RiftShotResult riftshot_session_hit_test_handle(
    RiftShotSessionHandle *handle,
    uint64_t id,
    float x,
    float y,
    float viewport_scale,
    uint8_t *out_handle
);

/** Returns manual update config JSON (current_version, api_url, releases_url, target_triple). */
RiftShotResult riftshot_update_config_json(void);

/** Evaluates GitHub Releases API JSON against current_version and platform_target. */
RiftShotResult riftshot_update_evaluate_release_json(
    const char *current_version,
    const char *platform_target,
    const char *github_release_json
);

/** Verifies downloaded archive bytes against SHA256SUMS.txt manifest text for asset_name. */
RiftShotResult riftshot_update_verify_sha256(
    const uint8_t *data_ptr,
    size_t data_len,
    const char *manifest_text,
    const char *asset_name
);

/** Saves an RGBA8 screenshot into the local history. Returns one HistoryEntry JSON object. */
RiftShotResult riftshot_history_record_rgba(
    const uint8_t *data,
    size_t len,
    uint32_t width,
    uint32_t height
);

/** Returns the newest history entries as a JSON array (up to the configured history limit). */
RiftShotResult riftshot_history_list_json(void);

/** Deletes every history PNG. The buffer is a JSON integer of files removed. */
RiftShotResult riftshot_history_clear(void);

/** Returns the history directory as UTF-8 bytes without creating it. */
RiftShotResult riftshot_history_dir_utf8(void);

/** Writes an RGBA8 image to the quick-save directory. Returns the UTF-8 path. */
RiftShotResult riftshot_quick_save_rgba(
    const uint8_t *data,
    size_t len,
    uint32_t width,
    uint32_t height,
    const char *directory_utf8,
    const char *template_utf8,
    int32_t quality_original
);
#ifdef __cplusplus
}
#endif

#endif /* RIFTSHOT_CORE_H */
