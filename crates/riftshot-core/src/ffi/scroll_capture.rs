//! C ABI for [`crate::scroll_capture::ScrollStitchSession`] long-screenshot stitching.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use super::{RiftShotImageResult, RiftShotResult, ffi_guard_image, ffi_guard_result, read_bytes};
use crate::error::CoreError;
use crate::image_buf::RgbaImage;
use crate::scroll_capture::{ScrollFrameStatus, ScrollStitchSession};

/// Opaque heap-allocated scroll-stitch session handle passed across FFI.
#[derive(Debug)]
pub struct RiftShotScrollSessionHandle {
    session: ScrollStitchSession,
}

/// Creates an empty scroll-stitch session capped at `max_rows` output rows (`0` means unlimited).
///
/// # Arguments
/// * `max_rows` - Maximum stitched output height in pixel rows.
///
/// # Returns
/// * `*mut RiftShotScrollSessionHandle` - Opaque heap handle on success, or null on a caught panic.
///
/// # Errors / Exceptions
/// * Returns a null pointer when a panic is caught during allocation.
///
/// # Examples
/// ```ignore
/// let handle = unsafe { riftshot_scroll_session_create(0) };
/// unsafe { riftshot_scroll_session_destroy(handle) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_scroll_session_create(
    max_rows: u32,
) -> *mut RiftShotScrollSessionHandle {
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        let boxed = Box::new(RiftShotScrollSessionHandle {
            session: ScrollStitchSession::new(max_rows),
        });
        Ok::<*mut RiftShotScrollSessionHandle, CoreError>(Box::into_raw(boxed))
    }));
    match outcome {
        Ok(Ok(ptr)) => ptr,
        _ => ptr::null_mut(),
    }
}

/// Destroys a scroll-stitch session handle created by [`riftshot_scroll_session_create`].
///
/// # Arguments
/// * `handle` - Opaque session pointer (null is a safe no-op).
///
/// # Safety
/// * `handle` must be a live pointer returned by [`riftshot_scroll_session_create`], or `null` (a safe no-op).
/// * The handle must not be used after destruction, and must be destroyed at most once.
///
/// # Returns
/// * `()` - Frees the session and every accepted frame.
///
/// # Errors / Exceptions
/// * None. Null handles are ignored safely.
///
/// # Examples
/// ```ignore
/// unsafe { riftshot_scroll_session_destroy(handle) };
/// ```
/// # Safety
/// * `handle` must be a live handle returned by [`riftshot_scroll_session_create`], or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_scroll_session_destroy(handle: *mut RiftShotScrollSessionHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: `handle` originated from `Box::into_raw` in `riftshot_scroll_session_create`.
    let _ = unsafe { Box::from_raw(handle) };
}

/// Appends one scroll frame to the session, trimming rows shared with the previous capture.
///
/// # Arguments
/// * `handle` - Mutable session handle.
/// * `rgba_ptr` - Pointer to `width * height * 4` RGBA8 bytes.
/// * `rgba_len` - Byte length of `rgba_ptr`.
/// * `width` - Frame width in pixels.
/// * `height` - Frame height in pixels.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON `{"status":"appended","new_rows":N,"overlap_rows":M}`,
///   `{"status":"duplicate"}`, or `{"status":"width_mismatch"}`.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` (`NullPointer`, `InvalidArgument`) on invalid input.
///
/// # Safety
/// * `handle` must be a live pointer returned by [`riftshot_scroll_session_create`] with exclusive access
///   for the duration of the call, or a null pointer (which returns an error).
/// * `rgba_ptr` must point at `rgba_len` readable bytes when non-null.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_scroll_session_push_frame(handle, ptr, len, w, h) };
/// ```
/// # Safety
/// * `handle` must be a live handle returned by [`riftshot_scroll_session_create`].
/// * `(rgba_ptr, rgba_len)` must describe a readable RGBA8 buffer of `width * height * 4` bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_scroll_session_push_frame(
    handle: *mut RiftShotScrollSessionHandle,
    rgba_ptr: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        if handle.is_null() {
            return Err(CoreError::NullPointer {
                name: "scroll session handle".to_string(),
            });
        }
        // SAFETY: Caller guarantees readable slice `(rgba_ptr, rgba_len)`.
        let slice = unsafe { read_bytes(rgba_ptr, rgba_len, "rgba_ptr") }?;
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| CoreError::InvalidArgument {
                detail: "scroll frame is too large".to_string(),
            })?;
        if rgba_len != expected {
            return Err(CoreError::InvalidArgument {
                detail: "scroll frame pixel length does not match dimensions".to_string(),
            });
        }
        // SAFETY: `handle` is exclusively borrowed for the duration of this call.
        let session = unsafe { &mut *handle };
        let frame = RgbaImage::new(width, height, slice.to_vec())?;
        let status = session.session.push_frame(frame);
        let payload = match status {
            ScrollFrameStatus::Appended {
                new_rows,
                overlap_rows,
            } => serde_json::json!({
                "status": "appended",
                "new_rows": new_rows,
                "overlap_rows": overlap_rows,
            }),
            ScrollFrameStatus::Duplicate => serde_json::json!({ "status": "duplicate" }),
            ScrollFrameStatus::WidthMismatch => serde_json::json!({ "status": "width_mismatch" }),
        };
        Ok(serde_json::to_vec(&payload)?)
    })
}

/// Renders every accepted scroll frame into one vertically stitched RGBA8 image.
///
/// # Arguments
/// * `handle` - Session handle.
///
/// # Returns
/// * [`RiftShotImageResult`] - Stitched RGBA8 image on success.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] when no frame was accepted.
///
/// # Safety
/// * `handle` must be a live pointer returned by [`riftshot_scroll_session_create`], or a null pointer
///   (which returns an error).
///
/// # Examples
/// ```ignore
/// let img = unsafe { riftshot_scroll_session_render(handle) };
/// ```
/// # Safety
/// * `handle` must be a live handle returned by [`riftshot_scroll_session_create`], or null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_scroll_session_render(
    handle: *const RiftShotScrollSessionHandle,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        if handle.is_null() {
            return Err(CoreError::NullPointer {
                name: "scroll session handle".to_string(),
            });
        }
        // SAFETY: `handle` is a live scroll session borrowed read-only for this call.
        let session = unsafe { &*handle };
        session.session.render()
    })
}
