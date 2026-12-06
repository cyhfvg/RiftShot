//! C ABI for the local screenshot history.

use std::slice;

use super::{RiftShotResult, ffi_guard_result};
use crate::error::CoreError;
use crate::history::{clear_history, history_directory, list_history, record_history};
use crate::image_buf::RgbaImage;

/// Saves an RGBA8 screenshot into the local history and returns the entry JSON.
///
/// # Arguments
/// * `data` - Pointer to `width * height * 4` RGBA8 bytes.
/// * `len` - Byte length of `data`.
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for one [`crate::history::HistoryEntry`].
///
/// # Safety
/// * `data` must point at `len` readable bytes when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` when the pointer, dimensions, or disk write is invalid.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_history_record_rgba(ptr, len, width, height) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_history_record_rgba(
    data: *const u8,
    len: usize,
    width: u32,
    height: u32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        if data.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "null history pixels".to_string(),
            });
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| CoreError::InvalidArgument {
                detail: "history image is too large".to_string(),
            })?;
        if len != expected {
            return Err(CoreError::InvalidArgument {
                detail: "history pixel length does not match dimensions".to_string(),
            });
        }
        // SAFETY: Caller guarantees `data` points at `len` readable bytes.
        let pixels = unsafe { slice::from_raw_parts(data, len) }.to_vec();
        let image = RgbaImage::new(width, height, pixels)?;
        let entry = record_history(&image)?;
        Ok(serde_json::to_vec(&entry)?)
    })
}

/// Returns the newest history entries as a JSON array.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON array of [`crate::history::HistoryEntry`].
///
/// # Errors / Exceptions
/// * Returns non-zero `code` only when JSON encoding fails.
///
/// # Examples
/// ```
/// use riftshot_core::ffi::{riftshot_free_result, riftshot_history_list_json};
///
/// let res = riftshot_history_list_json();
/// assert_eq!(res.code, 0);
/// // SAFETY: `res` was returned by `riftshot_history_list_json`.
/// unsafe { riftshot_free_result(res) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_history_list_json() -> RiftShotResult {
    ffi_guard_result(|| Ok(serde_json::to_vec(&list_history())?))
}

/// Deletes every local history PNG and returns the removed count as a JSON integer.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON integer.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` only when JSON encoding fails.
///
/// # Examples
/// ```ignore
/// use riftshot_core::ffi::{riftshot_free_result, riftshot_history_clear};
///
/// let res = riftshot_history_clear();
/// assert_eq!(res.code, 0);
/// // SAFETY: `res` was returned by `riftshot_history_clear`.
/// unsafe { riftshot_free_result(res) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_history_clear() -> RiftShotResult {
    ffi_guard_result(|| {
        let deleted = clear_history()?;
        Ok(serde_json::to_vec(&deleted)?)
    })
}

/// Returns the history directory as UTF-8 bytes without creating it.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 path.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` when the settings directory cannot be resolved.
///
/// # Examples
/// ```
/// use riftshot_core::ffi::{riftshot_free_result, riftshot_history_dir_utf8};
///
/// let res = riftshot_history_dir_utf8();
/// // SAFETY: `res` was returned by `riftshot_history_dir_utf8`.
/// unsafe { riftshot_free_result(res) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_history_dir_utf8() -> RiftShotResult {
    ffi_guard_result(|| {
        let Some(path) = history_directory() else {
            return Err(crate::error::CoreError::InvalidArgument {
                detail: "history directory is unavailable".to_string(),
            });
        };
        Ok(path.to_string_lossy().into_owned().into_bytes())
    })
}

/// Writes an RGBA8 image into the quick-save directory and returns the UTF-8 path.
///
/// # Arguments
/// * `data` - RGBA8 pixels.
/// * `len` - Byte length of `data`.
/// * `width` - Image width.
/// * `height` - Image height.
/// * `directory` - UTF-8 directory. Null or empty uses `Pictures/RiftShot`.
/// * `template` - UTF-8 filename template. Null or empty uses the default pattern.
/// * `quality_original` - Non-zero selects original PNG. Zero selects compressed PNG.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 path of the written file.
///
/// # Safety
/// * `data` must point at `len` readable bytes when non-null. The C strings must be NUL-terminated when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` when the pixels or the disk write is invalid.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_quick_save_rgba(ptr, len, w, h, dir, tmpl, 1) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_quick_save_rgba(
    data: *const u8,
    len: usize,
    width: u32,
    height: u32,
    directory: *const std::ffi::c_char,
    template: *const std::ffi::c_char,
    quality_original: i32,
) -> RiftShotResult {
    ffi_guard_result(|| {
        if data.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "null quick-save pixels".to_string(),
            });
        }
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| CoreError::InvalidArgument {
                detail: "quick-save image is too large".to_string(),
            })?;
        if len != expected {
            return Err(CoreError::InvalidArgument {
                detail: "quick-save pixel length does not match dimensions".to_string(),
            });
        }
        // SAFETY: `directory` is null or a NUL-terminated UTF-8 string.
        let directory = unsafe { cstr_or_empty(directory) };
        // SAFETY: `template` is null or a NUL-terminated UTF-8 string.
        let template = unsafe { cstr_or_empty(template) };
        // SAFETY: Caller guarantees `data` points at `len` readable bytes.
        let pixels = unsafe { slice::from_raw_parts(data, len) }.to_vec();
        let image = RgbaImage::new(width, height, pixels)?;
        let quality = if quality_original != 0 {
            crate::codec::OutputQuality::Original
        } else {
            crate::codec::OutputQuality::Compressed
        };
        let path = crate::save_name::quick_save_image(&image, &directory, &template, quality)?;
        Ok(path.to_string_lossy().into_owned().into_bytes())
    })
}

/// Reads a NUL-terminated UTF-8 string, or returns an empty string for null.
///
/// # Arguments
/// * `ptr` - Nullable pointer to a NUL-terminated C string.
///
/// # Returns
/// * `String` - Decoded UTF-8 string (lossy) or empty string when `ptr` is null.
///
/// # Safety
/// * `ptr` must be null or point at a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * None. Invalid UTF-8 bytes are replaced with `U+FFFD`.
///
/// # Examples
/// ```ignore
/// let s = unsafe { cstr_or_empty(std::ptr::null()) };
/// assert!(s.is_empty());
/// ```
unsafe fn cstr_or_empty(ptr: *const std::ffi::c_char) -> String {
    if ptr.is_null() {
        return String::new();
    }
    // SAFETY: Caller guarantees a NUL-terminated string.
    unsafe { std::ffi::CStr::from_ptr(ptr) }
        .to_string_lossy()
        .into_owned()
}
