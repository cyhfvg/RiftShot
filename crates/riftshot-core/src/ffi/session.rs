//! Stateless and stateful annotation session C ABI exports (`riftshot_annotate_rgba`, `riftshot_session_*`).

use std::ffi::c_char;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use crate::annotate::{
    AnnotationItem, AnnotationKind, AnnotationSession, LayerOrderOp, render_annotations,
};
use crate::capture_math::ResizeHandle;
use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

use super::{
    AddAnnotationResponse, RiftShotImageResult, RiftShotResult, RiftShotSessionHandle,
    ffi_guard_image, ffi_guard_result, read_bytes, read_c_str, session_mut, session_ref,
};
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
        unsafe {
            *out_handle = resize_handle_code(session.hit_test_handle(id, x, y, viewport_scale));
        };
        Ok(Vec::new())
    })
}

/// Maps a core [`ResizeHandle`] variant to its stable integer C ABI code.
///
/// # Arguments
/// * `handle` - Core resize handle variant.
///
/// # Returns
/// * `i32` - Stable handle code matching `RIFTSHOT_HANDLE_*` constants in `riftshot_core.h`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let code = resize_handle_code(ResizeHandle::BottomRight);
/// ```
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

/// Returns the current content revision identifier of an [`AnnotationSession`].
///
/// # Arguments
/// * `handle` - Session handle (`const` pointer).
///
/// # Returns
/// * `u64` - Current revision counter, or `0` if `handle` is null.
///
/// # Safety
/// * `handle` must be null or a valid live pointer returned by [`riftshot_session_create`].
///
/// # Errors / Exceptions
/// * None. Null pointers safely return `0`.
///
/// # Examples
/// ```ignore
/// let rev = unsafe { riftshot_session_revision(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_session_revision(handle: *const RiftShotSessionHandle) -> u64 {
    catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: Caller guarantees valid pointer or null.
        unsafe { session_ref(handle) }.map_or(0, AnnotationSession::revision)
    }))
    .unwrap_or(0)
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
