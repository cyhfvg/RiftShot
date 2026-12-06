//! Stateless and stateful annotation session C ABI exports (`riftshot_annotate_rgba`, `riftshot_session_*`).

use std::ffi::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use crate::annotate::{
    AnnotationItem, AnnotationKind, AnnotationSession, LayerOrderOp, render_annotations,
};
use crate::capture_math::ResizeHandle;
use crate::codec::{EncodeOptions, encode_image};
use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

use super::{
    AddAnnotationResponse, HistoryActionResponse, HitTestResponse, RiftShotImageResult,
    RiftShotResult, RiftShotSessionHandle, ffi_guard_image, ffi_guard_result, read_bytes,
    read_c_str, session_mut, session_ref,
};

/// Statelessly burns a JSON array of [`AnnotationItem`]s onto an RGBA8 image.
///
/// # Arguments
/// * `rgba_ptr` - Pointer to base RGBA8 pixel bytes.
/// * `rgba_len` - Byte length of `rgba_ptr`.
/// * `width` - Base image width in pixels.
/// * `height` - Base image height in pixels.
/// * `items_json` - NUL-terminated UTF-8 JSON array of [`AnnotationItem`].
///
/// # Returns
/// * [`RiftShotImageResult`] - Composited RGBA8 image on success.
///
/// # Safety
/// * `rgba_ptr` must be readable for `rgba_len` bytes, and `items_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on invalid JSON, dimensions, or annotation geometry.
///
/// # Examples
/// ```ignore
/// let out = unsafe { riftshot_annotate_rgba(ptr, len, w, h, items_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_annotate_rgba(
    rgba_ptr: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    items_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees readable slice `(rgba_ptr, rgba_len)`.
        let slice = unsafe { read_bytes(rgba_ptr, rgba_len, "rgba_ptr") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let items_str = unsafe { read_c_str(items_json, "items_json") }?;
        let base = RgbaImage::new(width, height, slice.to_vec())?;
        let items: Vec<AnnotationItem> = serde_json::from_str(items_str)?;
        render_annotations(&base, &items)
    })
}

/// Creates a stateful [`RiftShotSessionHandle`] wrapping a base RGBA8 screenshot for interactive editing.
///
/// # Arguments
/// * `rgba_ptr` - Pointer to base RGBA8 pixel bytes.
/// * `rgba_len` - Byte length of `rgba_ptr`.
/// * `width` - Base image width in pixels.
/// * `height` - Base image height in pixels.
/// * `max_history` - Maximum undo/redo depth (`0` uses default `50`).
///
/// # Returns
/// * `*mut RiftShotSessionHandle` - Opaque heap handle on success, or null pointer on invalid input.
///
/// # Safety
/// * `rgba_ptr` must be valid for `rgba_len` bytes.
/// * Returned non-null handle MUST be destroyed exactly once with [`riftshot_session_destroy`].
///
/// # Errors / Exceptions
/// * Returns null pointer if dimensions or buffer length are invalid, or if a panic is caught.
///
/// # Examples
/// ```ignore
/// let handle = unsafe { riftshot_session_create(ptr, len, w, h, 50) };
/// unsafe { riftshot_session_destroy(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_create(
    rgba_ptr: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    max_history: usize,
) -> *mut RiftShotSessionHandle {
    let outcome = catch_unwind(AssertUnwindSafe(
        || -> CoreResult<*mut RiftShotSessionHandle> {
            // SAFETY: Caller guarantees readable slice `(rgba_ptr, rgba_len)`.
            let slice = unsafe { read_bytes(rgba_ptr, rgba_len, "rgba_ptr") }?;
            let base = RgbaImage::new(width, height, slice.to_vec())?;
            let boxed = Box::new(RiftShotSessionHandle {
                session: AnnotationSession::new(base, max_history),
            });
            Ok(Box::into_raw(boxed))
        },
    ));
    match outcome {
        Ok(Ok(ptr)) => ptr,
        _ => ptr::null_mut(),
    }
}

/// Destroys a [`RiftShotSessionHandle`] created by [`riftshot_session_create`].
///
/// # Arguments
/// * `handle` - Opaque session pointer (null is a safe no-op).
///
/// # Returns
/// * `()` - Frees the session and its base image.
///
/// # Safety
/// * `handle` must come from [`riftshot_session_create`] and must not be used after destruction.
///
/// # Errors / Exceptions
/// * None. Null handles are ignored safely.
///
/// # Examples
/// ```ignore
/// unsafe { riftshot_session_destroy(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_destroy(handle: *mut RiftShotSessionHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: Caller guarantees `handle` originated from `Box::into_raw` in `riftshot_session_create`.
    let _ = unsafe { Box::from_raw(handle) };
}

/// Appends a new annotation primitive (JSON [`AnnotationKind`]) to an active editing session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `kind_json` - NUL-terminated UTF-8 JSON encoding an [`AnnotationKind`].
///
/// # Returns
/// * [`RiftShotResult`] - JSON `{"id": <u64>, "next_step_number": <u32>}` on success.
///
/// # Safety
/// * `handle` must be a live handle from [`riftshot_session_create`] with exclusive access; `kind_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on null pointer, invalid JSON, or invalid annotation parameters.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_add_json(handle, kind_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_add_json(
    handle: *mut RiftShotSessionHandle,
    kind_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let raw = unsafe { read_c_str(kind_json, "kind_json") }?;
        let kind: AnnotationKind = serde_json::from_str(raw)?;
        let id = session.add_item(kind)?;
        let resp = AddAnnotationResponse {
            id,
            next_step_number: session.next_step_number(),
        };
        Ok(serde_json::to_vec(&resp)?)
    })
}

/// Updates an existing annotation by `id` with new JSON [`AnnotationKind`] geometry/styling.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Target annotation identifier.
/// * `kind_json` - NUL-terminated UTF-8 JSON encoding [`AnnotationKind`].
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access; `kind_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if `id` is missing or `kind_json` is invalid.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_update_json(handle, id, kind_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_update_json(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    kind_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let raw = unsafe { read_c_str(kind_json, "kind_json") }?;
        let kind: AnnotationKind = serde_json::from_str(raw)?;
        session.update_item(id, kind)?;
        Ok(Vec::new())
    })
}

/// Replaces an annotation inside an open gesture without recording another undo snapshot.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Target annotation identifier.
/// * `kind_json` - NUL-terminated UTF-8 JSON encoding [`AnnotationKind`].
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access; `kind_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if `id` is missing or `kind_json` is invalid.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_update_coalesced_json(handle, id, kind_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_update_coalesced_json(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    kind_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let raw = unsafe { read_c_str(kind_json, "kind_json") }?;
        let kind: AnnotationKind = serde_json::from_str(raw)?;
        session.update_item_coalesced(id, kind)?;
        Ok(Vec::new())
    })
}

/// Deletes an annotation by `id` from an active session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Annotation identifier to remove.
///
/// # Returns
/// * [`RiftShotResult`] - Serialized deleted [`AnnotationItem`] JSON on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::AnnotationNotFound`] if `id` does not exist.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_delete(handle, id) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_delete(
    handle: *mut RiftShotSessionHandle,
    id: u64,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        let removed = session.delete_item(id)?;
        Ok(serde_json::to_vec(&removed)?)
    })
}

/// Translates an annotation by `(dx, dy)` pixels inside an active session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Target annotation identifier.
/// * `dx` - Horizontal offset in pixels.
/// * `dy` - Vertical offset in pixels.
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on null handle, missing `id`, or non-finite deltas.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_move(handle, id, 10.0, -4.0) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_move(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    dx: f32,
    dy: f32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        session.move_item(id, dx, dy)?;
        Ok(Vec::new())
    })
}

/// Opens a pointer-drag undo group on an active session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on a null handle.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_begin_gesture(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_begin_gesture(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        session.begin_gesture();
        Ok(Vec::new())
    })
}

/// Closes the pointer-drag undo group on an active session.
///
/// # Arguments
/// * `handle` - Mutable session handle.
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on a null handle.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_end_gesture(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_end_gesture(
    handle: *mut RiftShotSessionHandle,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        session.end_gesture();
        Ok(Vec::new())
    })
}

/// Resizes an annotation (or moves line/arrow endpoints) using a JSON-named [`ResizeHandle`].
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Target annotation identifier.
/// * `handle_json` - NUL-terminated JSON string for [`ResizeHandle`] (e.g. `"\"bottom_right\""`).
/// * `dx` - Horizontal delta in pixels.
/// * `dy` - Vertical delta in pixels.
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access; `handle_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on invalid handle JSON, missing `id`, or non-finite deltas.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_resize(handle, id, handle_cstr, 12.0, 8.0) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_resize(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    handle_json: *const c_char,
    dx: f32,
    dy: f32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let raw = unsafe { read_c_str(handle_json, "handle_json") }?;
        let resize_handle: ResizeHandle = serde_json::from_str(raw)?;
        session.resize_item(id, resize_handle, dx, dy)?;
        Ok(Vec::new())
    })
}

/// Writes the resize handle code under `(x, y)` for `id` into `out_handle`.
///
/// `0` means no handle; other codes map to [`ResizeHandle`] discriminants understood by the shells.
///
/// # Arguments
/// * `handle` - Live session handle.
/// * `id` - Target annotation identifier.
/// * `x` - Query X in image pixels.
/// * `y` - Query Y in image pixels.
/// * `viewport_scale` - Canvas zoom factor.
/// * `out_handle` - Non-null pointer receiving the handle code.
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be live; `out_handle` must be writable for one byte.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on a null handle or null output pointer.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_hit_test_handle(session, id, x, y, 1.0, &mut code) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_hit_test_handle(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    x: f32,
    y: f32,
    viewport_scale: f32,
    out_handle: *mut u8,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid session pointer and writable output byte.
        let session = unsafe { session_ref(handle) }?;
        if out_handle.is_null() {
            return Err(crate::error::CoreError::NullPointer {
                name: "out_handle".to_string(),
            });
        }
        // SAFETY: Caller guarantees a writable one-byte output slot.
        unsafe { *out_handle = resize_handle_code(session.hit_test_handle(id, x, y, viewport_scale)) };
        Ok(Vec::new())
    })
}

fn resize_handle_code(handle: Option<ResizeHandle>) -> u8 {
    match handle {
        None => 0,
        Some(ResizeHandle::None) => 0,
        Some(ResizeHandle::Move) => 1,
        Some(ResizeHandle::TopLeft) => 2,
        Some(ResizeHandle::Top) => 3,
        Some(ResizeHandle::TopRight) => 4,
        Some(ResizeHandle::Right) => 5,
        Some(ResizeHandle::BottomRight) => 6,
        Some(ResizeHandle::Bottom) => 7,
        Some(ResizeHandle::BottomLeft) => 8,
        Some(ResizeHandle::Left) => 9,
        Some(ResizeHandle::LineStart) => 10,
        Some(ResizeHandle::LineEnd) => 11,
    }
}


/// Reorders an annotation in the session's Z-order stack.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `id` - Target annotation identifier.
/// * `op_json` - NUL-terminated JSON string for [`LayerOrderOp`] (e.g. `"\"bring_to_front\""`).
///
/// # Returns
/// * [`RiftShotResult`] - Empty buffer with `code == 0` on success.
///
/// # Safety
/// * `handle` must be a live handle with exclusive access; `op_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on invalid op JSON or missing `id`.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_session_reorder(handle, id, op_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_reorder(
    handle: *mut RiftShotSessionHandle,
    id: u64,
    op_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees exclusive valid session pointer.
        let session = unsafe { session_mut(handle) }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let raw = unsafe { read_c_str(op_json, "op_json") }?;
        let op: LayerOrderOp = serde_json::from_str(raw)?;
        session.reorder_item(id, op)?;
        Ok(Vec::new())
    })
}

/// Performs top-most-first hit testing at `(x, y)` inside an active session.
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
