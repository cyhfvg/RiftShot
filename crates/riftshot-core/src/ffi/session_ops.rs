//! Stateful session query, history, render, drag, crop, duplicate, and transform C ABI exports (`riftshot_session_hit_test` onward).

use std::ffi::c_char;

use crate::codec::{EncodeOptions, encode_image};

use super::{
    HistoryActionResponse, HitTestResponse, RiftShotImageResult, RiftShotResult,
    RiftShotSessionHandle, ffi_guard_image, ffi_guard_result, read_c_str, session_mut, session_ref,
};

///
/// # Arguments
/// * `handle` - Session handle.
/// * `x` - Query X in image pixels.
/// * `y` - Query Y in image pixels.
/// * `tolerance` - Extra hit-test padding in pixels.
///
/// # Returns
/// * [`RiftShotResult`] - JSON `{"id": <u64 | null>}` on success.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_hit_test(handle, 40.0, 40.0, 6.0) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_hit_test(
    handle: *const RiftShotSessionHandle,
    x: f32,
    y: f32,
    tolerance: f32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid shared session pointer.
        let session = unsafe { session_ref(handle) }?;
        let resp = HitTestResponse {
            id: session.hit_test(x, y, tolerance),
        };
        Ok(serde_json::to_vec(&resp)?)
    })
}

/// Returns the FastStone-style [`crate::annotate::SelectionOutline`] of one annotation by `id` as JSON.
///
/// # Arguments
/// * `handle` - Session handle.
/// * `id` - Annotation identifier.
///
/// # Returns
/// * [`RiftShotResult`] - JSON `{"shape":"rect","x":i32,"y":i32,"w":i32,"h":i32}` or
///   `{"shape":"line","start":{"x":f32,"y":f32},"end":{"x":f32,"y":f32}}` on success.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null, or
///   [`FfiErrorCode::AnnotationNotFound`] when `id` is absent.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_selection_outline(handle, 1) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_selection_outline(
    handle: *const RiftShotSessionHandle,
    id: u64,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid shared session pointer.
        let session = unsafe { session_ref(handle) }?;
        let Some(outline) = session.selection_outline(id) else {
            return Err(crate::error::CoreError::AnnotationNotFound { id });
        };
        Ok(serde_json::to_vec(&outline)?)
    })
}

/// Returns the resize-handle centers for one annotation by `id` as JSON.
///
/// # Arguments
/// * `handle` - Session handle.
/// * `id` - Annotation identifier.
///
/// # Returns
/// * [`RiftShotResult`] - JSON array of `{"handle":"top_left","point":{"x":f32,"y":f32}}`.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null, or
///   [`FfiErrorCode::AnnotationNotFound`] when `id` is absent.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_resize_handles(handle, 1) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_resize_handles(
    handle: *const RiftShotSessionHandle,
    id: u64,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid shared session pointer.
        let session = unsafe { session_ref(handle) }?;
        let Some(handles) = session.resize_handles(id) else {
            return Err(crate::error::CoreError::AnnotationNotFound { id });
        };
        Ok(serde_json::to_vec(&handles)?)
    })
}

/// Returns the full JSON [`crate::annotate::SessionSnapshot`] of an active session.
///
/// # Arguments
/// * `handle` - Session handle.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON [`crate::annotate::SessionSnapshot`] on success.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_snapshot_json(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_snapshot_json(
    handle: *const RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid shared session pointer.
        let session = unsafe { session_ref(handle) }?;
        Ok(serde_json::to_vec(&session.snapshot())?)
    })
}

/// Undoes the last edit inside an active session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - JSON `{"changed": bool, "undo_count": usize, "redo_count": usize, "next_step_number": u32}`.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_undo(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_undo(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        let changed = session.undo();
        let snap = session.snapshot();
        Ok(serde_json::to_vec(&HistoryActionResponse {
            changed,
            undo_count: snap.undo_count,
            redo_count: snap.redo_count,
            next_step_number: snap.next_step_number,
        })?)
    })
}

/// Redoes the last undone edit inside an active session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - JSON `{"changed": bool, "undo_count": usize, "redo_count": usize, "next_step_number": u32}`.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_redo(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_redo(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        let changed = session.redo();
        let snap = session.snapshot();
        Ok(serde_json::to_vec(&HistoryActionResponse {
            changed,
            undo_count: snap.undo_count,
            redo_count: snap.redo_count,
            next_step_number: snap.next_step_number,
        })?)
    })
}

/// Renders and burns all annotations in an active session into an RGBA8 image buffer.
///
/// # Arguments
/// * `handle` - Session handle.
///
/// # Returns
/// * [`RiftShotImageResult`] - Composited RGBA8 image on success.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let img = unsafe { riftshot_session_render_rgba(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_render_rgba(
    handle: *const RiftShotSessionHandle,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees valid shared session pointer.
        let session = unsafe { session_ref(handle) }?;
        Ok(session.render_composited())
    })
}

/// Renders an active session and encodes the composited result to PNG, JPEG, or WebP bytes.
///
/// # Arguments
/// * `handle` - Session handle.
/// * `options_json` - NUL-terminated UTF-8 JSON for [`EncodeOptions`].
///
/// # Returns
/// * [`RiftShotResult`] - Encoded file bytes on success.
///
/// # Safety
/// * `handle` must be a live handle; `options_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on null pointers, invalid JSON, or codec errors.
///
/// # Examples
/// ```ignore
/// let encoded = unsafe { riftshot_session_export_encoded(handle, opts_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_export_encoded(
    handle: *const RiftShotSessionHandle,
    options_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid shared session pointer.
        let session = unsafe { session_ref(handle) }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let opts_str = unsafe { read_c_str(options_json, "options_json") }?;
        let options: EncodeOptions = serde_json::from_str(opts_str)?;
        let composited = session.render_composited();
        encode_image(&composited, options)
    })
}

/// Caches an underlay so later moves of `id` can patch one annotation.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Annotation that will be dragged.
///
/// # Returns
/// * [`RiftShotResult`] - Empty success buffer, or an error when `id` is missing.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
/// * Returns [`FfiErrorCode::AnnotationNotFound`] if `id` does not exist.
///
/// # Examples
/// ```ignore
/// let began = unsafe { riftshot_session_begin_drag(handle, id) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_begin_drag(
    handle: *mut RiftShotSessionHandle,
    id: u64,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live mutable session pointer.
        let session = unsafe { session_mut(handle) }?;
        if session.begin_drag_preview(id) {
            Ok(Vec::new())
        } else {
            Err(crate::error::CoreError::AnnotationNotFound { id })
        }
    })
}

/// Drops the drag-preview cache opened by [`riftshot_session_begin_drag`].
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - Empty success buffer.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let ended = unsafe { riftshot_session_end_drag(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_end_drag(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live mutable session pointer.
        let session = unsafe { session_mut(handle) }?;
        session.end_drag_preview();
        Ok(Vec::new())
    })
}

/// Returns the RGBA8 pixels changed by the latest selection move.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `out_x` - Receives the patch left edge in image pixels.
/// * `out_y` - Receives the patch top edge in image pixels.
/// * `out_width` - Receives the patch width. `0` means nothing visible changed.
/// * `out_height` - Receives the patch height. `0` means nothing visible changed.
///
/// # Returns
/// * [`RiftShotResult`] - Tightly packed RGBA8 bytes for the dirty rectangle.
///
/// # Safety
/// * `handle` must be a live handle. The four output pointers must be non-null.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` or an output pointer is null.
/// * Returns [`FfiErrorCode::InvalidArgument`] if no drag preview is active.
///
/// # Examples
/// ```ignore
/// let patch = unsafe { riftshot_session_patch_drag(handle, &mut x, &mut y, &mut w, &mut h) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_patch_drag(
    handle: *mut RiftShotSessionHandle,
    out_x: *mut i32,
    out_y: *mut i32,
    out_width: *mut u32,
    out_height: *mut u32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        if out_x.is_null() || out_y.is_null() || out_width.is_null() || out_height.is_null() {
            return Err(crate::error::CoreError::NullPointer {
                name: "drag patch output".to_string(),
            });
        }
        // SAFETY: Caller guarantees a live mutable session pointer.
        let session = unsafe { session_mut(handle) }?;
        let Some(patch) = session.patch_drag_preview() else {
            return Err(crate::error::CoreError::InvalidArgument {
                detail: "no active drag preview".to_string(),
            });
        };
        // SAFETY: Caller guarantees the four output pointers are non-null and writable.
        unsafe {
            *out_x = patch.x;
            *out_y = patch.y;
            *out_width = patch.width;
            *out_height = patch.height;
        }
        Ok(patch.rgba)
    })
}

/// Crops the active session to `(x, y, width, height)` in image pixels.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `x` - Crop left X in image pixels.
/// * `y` - Crop top Y in image pixels.
/// * `width` - Crop width in pixels (`>= 1`).
/// * `height` - Crop height in pixels (`>= 1`).
///
/// # Returns
/// * [`RiftShotResult`] - Empty success buffer on success.
///
/// # Safety
/// * `handle` must be a live session from [`riftshot_session_create`] with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null, or crop/dimension error codes when out of bounds.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_crop(handle, 10, 10, 100, 80) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_crop(
    handle: *mut RiftShotSessionHandle,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live session handle.
        let session = unsafe { session_mut(handle) }?;
        session.crop(x, y, width, height)?;
        Ok(Vec::new())
    })
}

/// Duplicates one annotation offset by `(dx, dy)` and returns the new id as UTF-8 digits.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Existing annotation identifier to clone.
/// * `dx` - Horizontal translation offset in image pixels.
/// * `dy` - Vertical translation offset in image pixels.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 decimal string of the newly created annotation ID.
///
/// # Safety
/// * `handle` must be a live session from [`riftshot_session_create`] with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null, or [`FfiErrorCode::AnnotationNotFound`] if `id` is missing.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_duplicate(handle, 1, 16.0, 16.0) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_duplicate(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    dx: f32,
    dy: f32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live session handle.
        let session = unsafe { session_mut(handle) }?;
        let copy = crate::annotate::duplicate_item(session, id, dx, dy)?;
        Ok(copy.to_string().into_bytes())
    })
}

/// Rotates the active session 90 degrees clockwise in place.
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - Empty success buffer on success.
///
/// # Safety
/// * `handle` must be a live session from [`riftshot_session_create`] with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_rotate_cw(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_rotate_cw(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live session handle.
        let session = unsafe { session_mut(handle) }?;
        session.rotate_cw()?;
        Ok(Vec::new())
    })
}

/// Mirrors the active session horizontally (left to right) in place.
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - Empty success buffer on success.
///
/// # Safety
/// * `handle` must be a live session from [`riftshot_session_create`] with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_flip_horizontal(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_flip_horizontal(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live session handle.
        let session = unsafe { session_mut(handle) }?;
        session.flip_horizontal()?;
        Ok(Vec::new())
    })
}
