//! Stateful stitch-preview C ABI that caches overlap-trimmed source pixels across layout edits.

use std::ffi::c_char;

use crate::error::CoreError;
use crate::image_buf::RgbaImage;
use crate::stitch::{
    PreparedStitchImages, StitchConfig, StitchDirection, estimate_prepared_images,
    prepare_stitch_images, stitch_prepared_images,
};
use crate::stitch_overlap::StitchOverlapMode;

use super::{
    RiftShotImageResult, RiftShotResult, RiftShotRgbaSlice, ffi_guard_image, ffi_guard_result,
    read_bytes, read_c_str,
};

/// Opaque heap-allocated stitch preview cache passed across FFI.
#[derive(Debug, Default)]
pub struct RiftShotStitchPreviewHandle {
    prepared: Option<PreparedStitchImages>,
}

/// Creates an empty stitch preview cache handle.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `*mut RiftShotStitchPreviewHandle` - Opaque heap handle.
///
/// # Safety
/// * Returned handle MUST be destroyed exactly once with [`riftshot_stitch_preview_destroy`].
///
/// # Errors / Exceptions
/// * None. Allocation failure aborts the process like any other `Box`.
///
/// # Examples
/// ```ignore
/// let handle = riftshot_stitch_preview_create();
/// unsafe { riftshot_stitch_preview_destroy(handle) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_stitch_preview_create() -> *mut RiftShotStitchPreviewHandle {
    Box::into_raw(Box::new(RiftShotStitchPreviewHandle::default()))
}

/// Frees a stitch preview cache handle created by [`riftshot_stitch_preview_create`].
///
/// # Arguments
/// * `handle` - Handle returned by [`riftshot_stitch_preview_create`], or null.
///
/// # Returns
/// * `()` - Drops the cached pixels.
///
/// # Safety
/// * `handle` must be null or a live handle from [`riftshot_stitch_preview_create`] that has not been destroyed.
///
/// # Errors / Exceptions
/// * Null is ignored.
///
/// # Examples
/// ```ignore
/// unsafe { riftshot_stitch_preview_destroy(handle) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_preview_destroy(handle: *mut RiftShotStitchPreviewHandle) {
    if handle.is_null() {
        return;
    }
    // SAFETY: Caller guarantees `handle` came from `Box::into_raw` and is destroyed once.
    drop(unsafe { Box::from_raw(handle) });
}

/// Rebuilds the overlap-trimmed source pixel cache for the current queue, axis, and overlap policy.
///
/// # Arguments
/// * `handle` - Live preview cache handle.
/// * `images_ptr` - Pointer to `count` [`RiftShotRgbaSlice`] structs.
/// * `count` - Number of input images.
/// * `direction` - NUL-terminated `"vertical"` or `"horizontal"`.
/// * `overlap_mode` - NUL-terminated `"off"` or `"auto"`.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON `{"trim_rows":N}` on success.
///
/// # Safety
/// * `handle` must be a live preview cache handle.
/// * `images_ptr` must be valid for `count` structs and every element's `data` valid for `len` bytes.
/// * `direction` and `overlap_mode` must be valid NUL-terminated C strings.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::EmptyStitchInput`] when `count` is 0, or validation errors on bad input.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_stitch_preview_prepare(handle, slices.as_ptr(), slices.len(), dir, overlap) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_preview_prepare(
    handle: *mut RiftShotStitchPreviewHandle,
    images_ptr: *const RiftShotRgbaSlice,
    count: usize,
    direction: *const c_char,
    overlap_mode: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live preview handle.
        let preview = unsafe { preview_mut(handle) }?;
        if count == 0 {
            preview.prepared = None;
            return Err(CoreError::EmptyStitchInput);
        }
        if images_ptr.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "images_ptr is null".to_string(),
            });
        }
        // SAFETY: Caller guarantees `images_ptr` points to `count` initialized slices.
        let raw_slices = unsafe { std::slice::from_raw_parts(images_ptr, count) };
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let direction = parse_direction(unsafe { read_c_str(direction, "direction") }?)?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let overlap_mode = parse_overlap(unsafe { read_c_str(overlap_mode, "overlap_mode") }?)?;
        let mut owned = Vec::with_capacity(count);
        for slice in raw_slices {
            // SAFETY: Caller guarantees each slice's `(data, len)` is readable.
            let bytes = unsafe { read_bytes(slice.data, slice.len, "image.data") }?;
            owned.push(RgbaImage::new(slice.width, slice.height, bytes.to_vec())?);
        }
        let prepared = prepare_stitch_images(&owned, direction, overlap_mode);
        let trim_rows = prepared.trim_rows();
        preview.prepared = Some(prepared);
        Ok(format!("{{\"trim_rows\":{trim_rows}}}").into_bytes())
    })
}

/// Estimates a stitch plan from the cached overlap-trimmed pixels and the current layout config.
///
/// # Arguments
/// * `handle` - Live preview cache handle with a prepared queue.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`]. Overlap is ignored because trim already ran.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::stitch::StitchPlan`] on success.
///
/// # Safety
/// * `handle` must be a live preview cache handle.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns empty-input or memory-limit errors when the cache is empty or the plan exceeds limits.
///
/// # Examples
/// ```ignore
/// let plan = unsafe { riftshot_stitch_preview_estimate(handle, cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_preview_estimate(
    handle: *const RiftShotStitchPreviewHandle,
    config_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees a live preview handle.
        let preview = unsafe { preview_ref(handle) }?;
        let prepared = preview
            .prepared
            .as_ref()
            .ok_or(CoreError::EmptyStitchInput)?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;
        let plan = estimate_prepared_images(prepared, &config)?;
        Ok(serde_json::to_vec(&plan)?)
    })
}

/// Stitches the cached overlap-trimmed pixels with the current layout config.
///
/// # Arguments
/// * `handle` - Live preview cache handle with a prepared queue.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`]. Overlap is ignored because trim already ran.
///
/// # Returns
/// * [`RiftShotImageResult`] - Stitched RGBA8 image on success.
///
/// # Safety
/// * `handle` must be a live preview cache handle.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns empty-input or memory-limit errors when the cache is empty or the plan exceeds limits.
///
/// # Examples
/// ```ignore
/// let image = unsafe { riftshot_stitch_preview_render(handle, cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_preview_render(
    handle: *const RiftShotStitchPreviewHandle,
    config_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees a live preview handle.
        let preview = unsafe { preview_ref(handle) }?;
        let prepared = preview
            .prepared
            .as_ref()
            .ok_or(CoreError::EmptyStitchInput)?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;
        stitch_prepared_images(prepared, &config)
    })
}

/// Borrows a mutable preview cache handle.
///
/// # Arguments
/// * `handle` - Nullable mutable pointer to [`RiftShotStitchPreviewHandle`].
///
/// # Returns
/// * `CoreResult<&'a mut RiftShotStitchPreviewHandle>` - Exclusive handle reference.
///
/// # Safety
/// * When non-null, `handle` must point to a live preview cache with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let preview = unsafe { preview_mut(handle) }?;
/// ```
unsafe fn preview_mut<'a>(
    handle: *mut RiftShotStitchPreviewHandle,
) -> crate::error::CoreResult<&'a mut RiftShotStitchPreviewHandle> {
    if handle.is_null() {
        return Err(CoreError::NullPointer {
            name: "stitch_preview".to_string(),
        });
    }
    // SAFETY: Caller guarantees exclusive access to a live preview handle.
    Ok(unsafe { &mut *handle })
}

/// Borrows a shared preview cache handle.
///
/// # Arguments
/// * `handle` - Nullable pointer to [`RiftShotStitchPreviewHandle`].
///
/// # Returns
/// * `CoreResult<&'a RiftShotStitchPreviewHandle>` - Shared handle reference.
///
/// # Safety
/// * When non-null, `handle` must point to a live preview cache that is not mutably aliased.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let preview = unsafe { preview_ref(handle) }?;
/// ```
unsafe fn preview_ref<'a>(
    handle: *const RiftShotStitchPreviewHandle,
) -> crate::error::CoreResult<&'a RiftShotStitchPreviewHandle> {
    if handle.is_null() {
        return Err(CoreError::NullPointer {
            name: "stitch_preview".to_string(),
        });
    }
    // SAFETY: Caller guarantees `handle` is live and validly aligned.
    Ok(unsafe { &*handle })
}

/// Parses a stitch direction C string.
///
/// # Arguments
/// * `value` - `"vertical"` or `"horizontal"`.
///
/// # Returns
/// * `CoreResult<StitchDirection>` - Parsed axis.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] for any other string.
///
/// # Examples
/// ```ignore
/// let direction = parse_direction("vertical")?;
/// ```
fn parse_direction(value: &str) -> crate::error::CoreResult<StitchDirection> {
    match value {
        "vertical" => Ok(StitchDirection::Vertical),
        "horizontal" => Ok(StitchDirection::Horizontal),
        other => Err(CoreError::InvalidArgument {
            detail: format!("unsupported stitch direction {other}"),
        }),
    }
}

/// Parses an overlap-mode C string.
///
/// # Arguments
/// * `value` - `"off"` or `"auto"`.
///
/// # Returns
/// * `CoreResult<StitchOverlapMode>` - Parsed overlap policy.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] for any other string.
///
/// # Examples
/// ```ignore
/// let mode = parse_overlap("auto")?;
/// ```
fn parse_overlap(value: &str) -> crate::error::CoreResult<StitchOverlapMode> {
    match value {
        "off" => Ok(StitchOverlapMode::Off),
        "auto" => Ok(StitchOverlapMode::Auto),
        other => Err(CoreError::InvalidArgument {
            detail: format!("unsupported overlap mode {other}"),
        }),
    }
}
