//! C ABI for the local screenshot history.

use std::slice;

use super::{RiftShotResult, ffi_guard_result};
use crate::error::CoreError;
use crate::history::{list_history, record_history};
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
