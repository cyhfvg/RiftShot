//! Panic-safe C ABI exports and explicit cross-FFI memory management for `riftshot-core`.
//!
//! All heap buffers and UTF-8 error strings returned across FFI MUST be freed explicitly by calling
//! [`riftshot_free_bytes`], [`riftshot_free_buffer`], [`riftshot_free_string`],
//! [`riftshot_free_result`], or [`riftshot_free_image_result`].

mod beautify;
mod history;
mod scroll_capture;
mod session;
mod session_ops;
mod stitch_settings;
#[cfg(test)]
mod tests;
mod update_ffi;
mod virtual_desktop;

pub use beautify::*;
pub use history::*;
pub use scroll_capture::*;
pub use session::*;
pub use session_ops::*;
pub use stitch_settings::*;
pub use update_ffi::*;
pub use virtual_desktop::*;

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use serde::{Deserialize, Serialize};

use crate::annotate::AnnotationSession;
use crate::capture_math::{DisplayGeometry, LogicalRect, crop_display_rgba, logical_to_physical};
use crate::codec::{EncodeOptions, decode_image, encode_image};
use crate::error::{CoreError, CoreResult, FfiErrorCode};
use crate::image_buf::RgbaImage;

/// Static NUL-terminated semantic version string for `riftshot-core`.
const VERSION_CSTR: &[u8] = concat!(env!("CARGO_PKG_VERSION"), "\0").as_bytes();

/// Owned heap byte buffer returned across the C ABI.
///
/// Must be freed with [`riftshot_free_buffer`] or [`riftshot_free_bytes`].
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RiftShotBuffer {
    /// Pointer to heap-allocated bytes, or null when empty.
    pub data: *mut u8,
    /// Number of valid initialized bytes.
    pub len: usize,
    /// Original Rust `Vec<u8>` capacity required for deallocation.
    pub capacity: usize,
}

impl RiftShotBuffer {
    /// Returns an empty null [`RiftShotBuffer`].
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`RiftShotBuffer`] - Empty buffer with null pointer and zero length/capacity.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::ffi::RiftShotBuffer;
    ///
    /// let empty = RiftShotBuffer::empty();
    /// assert!(empty.data.is_null());
    /// assert_eq!(empty.len, 0);
    /// ```
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            data: ptr::null_mut(),
            len: 0,
            capacity: 0,
        }
    }

    /// Transfers ownership of a Rust `Vec<u8>` into a C-compatible [`RiftShotBuffer`].
    ///
    /// # Arguments
    /// * `mut vec` - Owned byte vector to export across FFI.
    ///
    /// # Returns
    /// * [`RiftShotBuffer`] - Raw pointer/length/capacity triple (empty vec produces null pointer).
    ///
    /// # Errors / Exceptions
    /// * None. Infallible ownership transfer.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::ffi::{RiftShotBuffer, riftshot_free_buffer};
    ///
    /// let buf = RiftShotBuffer::from_vec(vec![1, 2, 3]);
    /// assert_eq!(buf.len, 3);
    /// // SAFETY: `buf` was produced by `RiftShotBuffer::from_vec` and has not been freed yet.
    /// unsafe { riftshot_free_buffer(buf) };
    /// ```
    #[must_use]
    pub fn from_vec(mut vec: Vec<u8>) -> Self {
        if vec.is_empty() {
            return Self::empty();
        }
        let data = vec.as_mut_ptr();
        let len = vec.len();
        let capacity = vec.capacity();
        std::mem::forget(vec);
        Self {
            data,
            len,
            capacity,
        }
    }
}

/// Borrowed read-only byte slice passed from C/Swift into Rust.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RiftShotByteSlice {
    /// Pointer to borrowed byte data.
    pub data: *const u8,
    /// Number of readable bytes.
    pub len: usize,
}

/// Borrowed read-only RGBA8 image descriptor passed from C/Swift into Rust.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RiftShotRgbaSlice {
    /// Pointer to row-major RGBA8 pixels (`width * height * 4` bytes).
    pub data: *const u8,
    /// Byte length of `data`.
    pub len: usize,
    /// Image width in pixels.
    pub width: u32,
    /// Image height in pixels.
    pub height: u32,
}

/// Generic C ABI return struct carrying an error code, optional UTF-8 error message, and optional byte/JSON payload.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RiftShotResult {
    /// Stable [`FfiErrorCode`] value (`0` = success).
    pub code: i32,
    /// Heap-allocated UTF-8 NUL-terminated error message on failure, or null on success.
    pub error_message: *mut c_char,
    /// Heap-allocated output bytes (UTF-8 JSON or encoded image bytes) on success.
    pub buffer: RiftShotBuffer,
}

impl RiftShotResult {
    /// Constructs a successful [`RiftShotResult`] owning `bytes`.
    ///
    /// # Arguments
    /// * `bytes` - Output bytes to transfer across FFI.
    ///
    /// # Returns
    /// * [`RiftShotResult`] - Success result with `code == 0`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```ignore
    /// let res = RiftShotResult::ok_bytes(b"{}".to_vec());
    /// ```
    fn ok_bytes(bytes: Vec<u8>) -> Self {
        Self {
            code: FfiErrorCode::Ok.as_i32(),
            error_message: ptr::null_mut(),
            buffer: RiftShotBuffer::from_vec(bytes),
        }
    }

    /// Constructs a failed [`RiftShotResult`] with an error code and heap-allocated UTF-8 message.
    ///
    /// # Arguments
    /// * `code` - Stable FFI error code.
    /// * `msg` - Human-readable UTF-8 diagnostic message.
    ///
    /// # Returns
    /// * [`RiftShotResult`] - Failure result with empty payload buffer.
    ///
    /// # Errors / Exceptions
    /// * None. Interior NUL bytes in `msg` are replaced with `'?'`.
    ///
    /// # Examples
    /// ```ignore
    /// let res = RiftShotResult::err(FfiErrorCode::NullPointer, "null input");
    /// ```
    fn err(code: FfiErrorCode, msg: &str) -> Self {
        Self {
            code: code.as_i32(),
            error_message: alloc_c_string(msg),
            buffer: RiftShotBuffer::empty(),
        }
    }
}

/// Image C ABI return struct carrying dimensions, raw RGBA8 buffer, error code, and optional error message.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RiftShotImageResult {
    /// Stable [`FfiErrorCode`] value (`0` = success).
    pub code: i32,
    /// Heap-allocated UTF-8 NUL-terminated error message on failure, or null on success.
    pub error_message: *mut c_char,
    /// Output image width in pixels (`0` on error).
    pub width: u32,
    /// Output image height in pixels (`0` on error).
    pub height: u32,
    /// Heap-allocated row-major RGBA8 pixel buffer on success.
    pub rgba: RiftShotBuffer,
}

impl RiftShotImageResult {
    /// Constructs a successful [`RiftShotImageResult`] owning an [`RgbaImage`].
    ///
    /// # Arguments
    /// * `image` - Validated RGBA8 image to export.
    ///
    /// # Returns
    /// * [`RiftShotImageResult`] - Success image result with `code == 0`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible ownership transfer.
    ///
    /// # Examples
    /// ```ignore
    /// let res = RiftShotImageResult::ok_image(img);
    /// ```
    fn ok_image(image: RgbaImage) -> Self {
        let width = image.width();
        let height = image.height();
        Self {
            code: FfiErrorCode::Ok.as_i32(),
            error_message: ptr::null_mut(),
            width,
            height,
            rgba: RiftShotBuffer::from_vec(image.into_bytes()),
        }
    }

    /// Constructs a failed [`RiftShotImageResult`].
    ///
    /// # Arguments
    /// * `code` - Stable FFI error code.
    /// * `msg` - Diagnostic message.
    ///
    /// # Returns
    /// * [`RiftShotImageResult`] - Failure result with zero dimensions and empty buffer.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```ignore
    /// let res = RiftShotImageResult::err(FfiErrorCode::EmptySelection, "empty selection");
    /// ```
    fn err(code: FfiErrorCode, msg: &str) -> Self {
        Self {
            code: code.as_i32(),
            error_message: alloc_c_string(msg),
            width: 0,
            height: 0,
            rgba: RiftShotBuffer::empty(),
        }
    }
}

/// Opaque heap-allocated annotation session handle passed across FFI.
#[derive(Debug)]
pub struct RiftShotSessionHandle {
    session: AnnotationSession,
}

/// Response JSON payload returned by [`riftshot_session_add_json`].
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct AddAnnotationResponse {
    id: u64,
    next_step_number: u32,
}

/// Response JSON payload returned by [`riftshot_session_hit_test`].
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct HitTestResponse {
    id: Option<u64>,
}

/// Response JSON payload returned by [`riftshot_session_undo`] and [`riftshot_session_redo`].
#[derive(Debug, Serialize, Deserialize)]
pub(super) struct HistoryActionResponse {
    changed: bool,
    undo_count: usize,
    redo_count: usize,
    next_step_number: u32,
}

/// Dimension pair used in JSON requests to [`riftshot_stitch_estimate_json`].
#[derive(Debug, Deserialize)]
pub(super) struct DimensionEntry {
    width: u32,
    height: u32,
}

/// Returns a static NUL-terminated UTF-8 version string of `riftshot-core`.
///
/// The returned pointer is statically allocated and MUST NOT be freed.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `*const c_char` - Pointer to static NUL-terminated version string (e.g. `"0.1.0"`).
///
/// # Errors / Exceptions
/// * None. Infallible static pointer lookup.
///
/// # Examples
/// ```
/// use std::ffi::CStr;
/// use riftshot_core::ffi::riftshot_core_version;
///
/// let ptr = riftshot_core_version();
/// // SAFETY: `riftshot_core_version` returns a static NUL-terminated UTF-8 string.
/// let version = unsafe { CStr::from_ptr(ptr) }.to_str().unwrap();
/// assert!(!version.is_empty());
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_core_version() -> *const c_char {
    VERSION_CSTR.as_ptr().cast::<c_char>()
}

/// Explicitly frees a byte buffer previously allocated by `riftshot-core`.
///
/// # Arguments
/// * `ptr` - Pointer returned in [`RiftShotBuffer::data`] (null is a safe no-op).
/// * `len` - Length returned in [`RiftShotBuffer::len`].
/// * `capacity` - Capacity returned in [`RiftShotBuffer::capacity`].
///
/// # Returns
/// * `()` - Reclaims heap memory.
///
/// # Safety
/// * `ptr`, `len`, and `capacity` must come unmodified from a [`RiftShotBuffer`] produced by
///   `riftshot-core`, and must not be freed more than once.
///
/// # Errors / Exceptions
/// * None. Null pointers are ignored safely.
///
/// # Examples
/// ```
/// use riftshot_core::ffi::{RiftShotBuffer, riftshot_free_bytes};
///
/// let buf = RiftShotBuffer::from_vec(vec![10, 20]);
/// // SAFETY: `buf` came from `RiftShotBuffer::from_vec` and is freed exactly once.
/// unsafe { riftshot_free_bytes(buf.data, buf.len, buf.capacity) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_free_bytes(ptr: *mut u8, len: usize, capacity: usize) {
    if ptr.is_null() || capacity == 0 {
        return;
    }
    // SAFETY: Caller guarantees `(ptr, len, capacity)` originated from `Vec<u8>` via `RiftShotBuffer::from_vec`.
    let _ = unsafe { Vec::from_raw_parts(ptr, len, capacity) };
}

/// Explicitly frees a [`RiftShotBuffer`] previously allocated by `riftshot-core`.
///
/// # Arguments
/// * `buffer` - Buffer struct returned by an FFI call.
///
/// # Returns
/// * `()` - Reclaims heap memory.
///
/// # Safety
/// * `buffer` must originate from `riftshot-core` and must not be freed more than once.
///
/// # Errors / Exceptions
/// * None. Empty/null buffers are safe no-ops.
///
/// # Examples
/// ```
/// use riftshot_core::ffi::{RiftShotBuffer, riftshot_free_buffer};
///
/// let buf = RiftShotBuffer::empty();
/// // SAFETY: Empty buffer has null pointer and is a safe no-op.
/// unsafe { riftshot_free_buffer(buf) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_free_buffer(buffer: RiftShotBuffer) {
    // SAFETY: Delegates directly to `riftshot_free_bytes` with identical preconditions.
    unsafe { riftshot_free_bytes(buffer.data, buffer.len, buffer.capacity) };
}

/// Explicitly frees a NUL-terminated UTF-8 string allocated by `riftshot-core`.
///
/// # Arguments
/// * `ptr` - Pointer returned in `error_message` (null is a safe no-op).
///
/// # Returns
/// * `()` - Reclaims heap memory.
///
/// # Safety
/// * `ptr` must have been allocated by `riftshot-core` (`CString::into_raw`) and freed at most once.
///
/// # Errors / Exceptions
/// * None. Null pointers are ignored safely.
///
/// # Examples
/// ```
/// use std::ptr;
/// use riftshot_core::ffi::riftshot_free_string;
///
/// // SAFETY: Null pointer is explicitly accepted as a no-op.
/// unsafe { riftshot_free_string(ptr::null_mut()) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_free_string(ptr: *mut c_char) {
    if ptr.is_null() {
        return;
    }
    // SAFETY: Caller guarantees `ptr` originated from `CString::into_raw` inside `riftshot-core`.
    let _ = unsafe { CString::from_raw(ptr) };
}

/// Explicitly frees both the error string and payload buffer inside a [`RiftShotResult`].
///
/// # Arguments
/// * `result` - Result struct returned by an FFI call.
///
/// # Returns
/// * `()` - Reclaims all owned heap allocations in `result`.
///
/// # Safety
/// * `result` must originate from `riftshot-core` and must not be freed more than once.
///
/// # Errors / Exceptions
/// * None. Null fields are safely skipped.
///
/// # Examples
/// ```ignore
/// unsafe { riftshot_free_result(res) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_free_result(result: RiftShotResult) {
    // SAFETY: Caller guarantees `result` fields were allocated by `riftshot-core` and unfreed.
    unsafe {
        riftshot_free_string(result.error_message);
        riftshot_free_buffer(result.buffer);
    }
}

/// Explicitly frees both the error string and RGBA pixel buffer inside a [`RiftShotImageResult`].
///
/// # Arguments
/// * `result` - Image result struct returned by an FFI call.
///
/// # Returns
/// * `()` - Reclaims all owned heap allocations in `result`.
///
/// # Safety
/// * `result` must originate from `riftshot-core` and must not be freed more than once.
///
/// # Errors / Exceptions
/// * None. Null fields are safely skipped.
///
/// # Examples
/// ```ignore
/// unsafe { riftshot_free_image_result(img_res) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_free_image_result(result: RiftShotImageResult) {
    // SAFETY: Caller guarantees `result` fields were allocated by `riftshot-core` and unfreed.
    unsafe {
        riftshot_free_string(result.error_message);
        riftshot_free_buffer(result.rgba);
    }
}

/// Converts a logical selection rectangle to physical pixel coordinates using JSON payloads.
///
/// # Arguments
/// * `display_json` - NUL-terminated UTF-8 JSON for [`DisplayGeometry`].
/// * `selection_json` - NUL-terminated UTF-8 JSON for [`LogicalRect`].
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::capture_math::PhysicalRect`] on success.
///
/// # Safety
/// * `display_json` and `selection_json` must be valid NUL-terminated C strings if non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` (`NullPointer`, `InvalidUtf8`, `InvalidJson`, `InvalidScaleFactor`,
///   `EmptySelection`, `CropOutOfBounds`) and populated `error_message` on failure.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_logical_to_physical_json(disp_cstr, sel_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_logical_to_physical_json(
    display_json: *const c_char,
    selection_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C strings when non-null.
        let disp_str = unsafe { read_c_str(display_json, "display_json") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings when non-null.
        let sel_str = unsafe { read_c_str(selection_json, "selection_json") }?;
        let display: DisplayGeometry = serde_json::from_str(disp_str)?;
        let selection: LogicalRect = serde_json::from_str(sel_str)?;
        let physical = logical_to_physical(display, selection)?;
        Ok(serde_json::to_vec(&physical)?)
    })
}

/// Crops a full-display RGBA8 buffer using logical selection coordinates and display DPI metadata.
///
/// # Arguments
/// * `rgba_ptr` - Pointer to source RGBA8 bytes (`width * height * 4`).
/// * `rgba_len` - Byte length of `rgba_ptr`.
/// * `width` - Source framebuffer width in physical pixels.
/// * `height` - Source framebuffer height in physical pixels.
/// * `display_json` - NUL-terminated UTF-8 JSON for [`DisplayGeometry`].
/// * `selection_json` - NUL-terminated UTF-8 JSON for [`LogicalRect`].
///
/// # Returns
/// * [`RiftShotImageResult`] - Cropped RGBA8 image on success.
///
/// # Safety
/// * `rgba_ptr` must be valid for `rgba_len` bytes, and JSON pointers must be valid NUL-terminated C strings.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` and error message on null pointers, size mismatch, or invalid crop geometry.
///
/// # Examples
/// ```ignore
/// let cropped = unsafe { riftshot_crop_rgba(ptr, len, w, h, disp_cstr, sel_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_crop_rgba(
    rgba_ptr: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    display_json: *const c_char,
    selection_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees valid RGBA slice for `(rgba_ptr, rgba_len)`.
        let slice = unsafe { read_bytes(rgba_ptr, rgba_len, "rgba_ptr") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let disp_str = unsafe { read_c_str(display_json, "display_json") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let sel_str = unsafe { read_c_str(selection_json, "selection_json") }?;

        let image = RgbaImage::new(width, height, slice.to_vec())?;
        let display: DisplayGeometry = serde_json::from_str(disp_str)?;
        let selection: LogicalRect = serde_json::from_str(sel_str)?;
        crop_display_rgba(&image, display, selection)
    })
}

/// Encodes an RGBA8 image buffer into PNG, JPEG, or WebP bytes.
///
/// # Arguments
/// * `rgba_ptr` - Pointer to source RGBA8 bytes.
/// * `rgba_len` - Byte length of `rgba_ptr`.
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
/// * `options_json` - NUL-terminated UTF-8 JSON for [`EncodeOptions`] (e.g. `{"format":"png","quality":90}`).
///
/// # Returns
/// * [`RiftShotResult`] - Encoded image file bytes on success.
///
/// # Safety
/// * `rgba_ptr` must be readable for `rgba_len` bytes, and `options_json` must be a valid C string.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on validation, JSON, or codec errors.
///
/// # Examples
/// ```ignore
/// let png = unsafe { riftshot_encode_rgba(ptr, len, w, h, opts_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_encode_rgba(
    rgba_ptr: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    options_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees readable slice `(rgba_ptr, rgba_len)`.
        let slice = unsafe { read_bytes(rgba_ptr, rgba_len, "rgba_ptr") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let opts_str = unsafe { read_c_str(options_json, "options_json") }?;
        let options: EncodeOptions = serde_json::from_str(opts_str)?;
        let image = RgbaImage::new(width, height, slice.to_vec())?;
        encode_image(&image, options)
    })
}

/// Decodes PNG, JPEG, or lossless WebP bytes into an RGBA8 image buffer.
///
/// # Arguments
/// * `encoded_ptr` - Pointer to encoded image bytes.
/// * `encoded_len` - Byte length of `encoded_ptr`.
///
/// # Returns
/// * [`RiftShotImageResult`] - Decoded RGBA8 image on success.
///
/// # Safety
/// * `encoded_ptr` must be readable for `encoded_len` bytes.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` on null pointer, unsupported format, or corrupt stream.
///
/// # Examples
/// ```ignore
/// let img = unsafe { riftshot_decode_image(ptr, len) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_decode_image(
    encoded_ptr: *const u8,
    encoded_len: usize,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees readable slice `(encoded_ptr, encoded_len)`.
        let slice = unsafe { read_bytes(encoded_ptr, encoded_len, "encoded_ptr") }?;
        decode_image(slice)
    })
}

/// Retains strong references to all exported C ABI symbols so LTO/dead-code stripping preserves them
/// when a native thin shell (e.g. Swift static archive on macOS) links into the same binary.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Side-effect-free linker anchor.
///
/// # Errors / Exceptions
/// * None. Infallible anchor.
///
/// # Examples
/// ```
/// riftshot_core::ffi::ensure_ffi_symbols_linked();
/// ```
pub fn ensure_ffi_symbols_linked() {
    let symbols: [usize; 27] = [
        riftshot_core_version as *const () as usize,
        riftshot_free_bytes as *const () as usize,
        riftshot_free_buffer as *const () as usize,
        riftshot_free_string as *const () as usize,
        riftshot_free_result as *const () as usize,
        riftshot_free_image_result as *const () as usize,
        riftshot_logical_to_physical_json as *const () as usize,
        riftshot_crop_rgba as *const () as usize,
        riftshot_crop_virtual_desktop as *const () as usize,
        riftshot_encode_rgba as *const () as usize,
        riftshot_decode_image as *const () as usize,
        riftshot_annotate_rgba as *const () as usize,
        riftshot_session_create as *const () as usize,
        riftshot_session_destroy as *const () as usize,
        riftshot_session_add_json as *const () as usize,
        riftshot_session_update_json as *const () as usize,
        riftshot_session_delete as *const () as usize,
        riftshot_session_move as *const () as usize,
        riftshot_session_begin_gesture as *const () as usize,
        riftshot_session_end_gesture as *const () as usize,
        riftshot_session_resize as *const () as usize,
        riftshot_session_reorder as *const () as usize,
        riftshot_session_hit_test as *const () as usize,
        riftshot_session_selection_outline as *const () as usize,
        riftshot_session_snapshot_json as *const () as usize,
        riftshot_session_undo as *const () as usize,
        riftshot_session_redo as *const () as usize,
    ];
    let extra: [usize; 34] = [
        riftshot_scroll_session_create as *const () as usize,
        riftshot_scroll_session_destroy as *const () as usize,
        riftshot_scroll_session_push_frame as *const () as usize,
        riftshot_scroll_session_render as *const () as usize,
        riftshot_session_render_rgba as *const () as usize,
        riftshot_session_export_encoded as *const () as usize,
        riftshot_session_begin_drag as *const () as usize,
        riftshot_session_end_drag as *const () as usize,
        riftshot_session_patch_drag as *const () as usize,
        riftshot_session_crop as *const () as usize,
        riftshot_session_duplicate as *const () as usize,
        riftshot_session_rotate_cw as *const () as usize,
        riftshot_session_flip_horizontal as *const () as usize,
        riftshot_stitch_encoded as *const () as usize,
        riftshot_stitch_estimate_json as *const () as usize,
        riftshot_stitch_rgba as *const () as usize,
        riftshot_i18n_locales_json as *const () as usize,
        riftshot_i18n_bundle_json as *const () as usize,
        riftshot_about_metadata_json as *const () as usize,
        riftshot_app_icon_png as *const () as usize,
        riftshot_settings_load_json as *const () as usize,
        riftshot_settings_default_json as *const () as usize,
        riftshot_settings_save_json as *const () as usize,
        riftshot_settings_set_shortcut_macos_json as *const () as usize,
        riftshot_update_config_json as *const () as usize,
        riftshot_update_evaluate_release_json as *const () as usize,
        riftshot_update_verify_sha256 as *const () as usize,
        riftshot_history_record_rgba as *const () as usize,
        riftshot_history_list_json as *const () as usize,
        riftshot_history_clear as *const () as usize,
        riftshot_history_dir_utf8 as *const () as usize,
        riftshot_session_update_coalesced_json as *const () as usize,
        riftshot_session_hit_test_handle as *const () as usize,
        riftshot_quick_save_rgba as *const () as usize,
    ];
    let _ = std::hint::black_box((symbols, extra));
}

/// Runs a fallible closure returning `Vec<u8>` inside a panic boundary and formats a [`RiftShotResult`].
///
/// # Arguments
/// * `f` - Closure producing `CoreResult<Vec<u8>>`.
///
/// # Returns
/// * [`RiftShotResult`] - Success or structured error result.
///
/// # Errors / Exceptions
/// * Catches Rust panics and translates them into [`FfiErrorCode::InternalPanic`].
///
/// # Examples
/// ```ignore
/// let res = ffi_guard_result(|| Ok(vec![1, 2]));
/// ```
pub(super) fn ffi_guard_result<F>(f: F) -> RiftShotResult
where
    F: FnOnce() -> CoreResult<Vec<u8>>,
{
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(bytes)) => RiftShotResult::ok_bytes(bytes),
        Ok(Err(err)) => RiftShotResult::err(err.error_code(), &err.to_string()),
        Err(_) => RiftShotResult::err(
            FfiErrorCode::InternalPanic,
            "unexpected panic in riftshot-core",
        ),
    }
}

/// Runs a fallible closure returning [`RgbaImage`] inside a panic boundary and formats a [`RiftShotImageResult`].
///
/// # Arguments
/// * `f` - Closure producing `CoreResult<RgbaImage>`.
///
/// # Returns
/// * [`RiftShotImageResult`] - Success image or structured error result.
///
/// # Errors / Exceptions
/// * Catches Rust panics and translates them into [`FfiErrorCode::InternalPanic`].
///
/// # Examples
/// ```ignore
/// let res = ffi_guard_image(|| RgbaImage::transparent(4, 4));
/// ```
pub(super) fn ffi_guard_image<F>(f: F) -> RiftShotImageResult
where
    F: FnOnce() -> CoreResult<RgbaImage>,
{
    match catch_unwind(AssertUnwindSafe(f)) {
        Ok(Ok(img)) => RiftShotImageResult::ok_image(img),
        Ok(Err(err)) => RiftShotImageResult::err(err.error_code(), &err.to_string()),
        Err(_) => RiftShotImageResult::err(
            FfiErrorCode::InternalPanic,
            "unexpected panic in riftshot-core",
        ),
    }
}

/// Allocates a NUL-terminated UTF-8 C string on the heap, sanitizing any interior NUL bytes.
///
/// # Arguments
/// * `msg` - Rust string slice.
///
/// # Returns
/// * `*mut c_char` - Raw `CString` pointer to be freed via [`riftshot_free_string`].
///
/// # Errors / Exceptions
/// * None. Interior `\0` characters are replaced with `'?'`.
///
/// # Examples
/// ```ignore
/// let p = alloc_c_string("hello");
/// unsafe { riftshot_free_string(p) };
/// ```
pub(super) fn alloc_c_string(msg: &str) -> *mut c_char {
    let sanitized = if msg.contains('\0') {
        msg.replace('\0', "?")
    } else {
        msg.to_string()
    };
    CString::new(sanitized)
        .map(CString::into_raw)
        .unwrap_or(ptr::null_mut())
}

/// Safely borrows a UTF-8 `&str` from a nullable C string pointer.
///
/// # Arguments
/// * `ptr` - Nullable pointer to a NUL-terminated UTF-8 string.
/// * `name` - Parameter name used in diagnostic messages.
///
/// # Returns
/// * `CoreResult<&'a str>` - Validated UTF-8 string slice.
///
/// # Safety
/// * When `ptr` is non-null, it must point to a valid NUL-terminated byte sequence for lifetime `'a`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::NullPointer`] if `ptr` is null.
/// * Returns [`CoreError::InvalidUtf8`] if the bytes are not UTF-8.
///
/// # Examples
/// ```ignore
/// let s = unsafe { read_c_str(ptr, "config_json") }?;
/// ```
pub(super) unsafe fn read_c_str<'a>(ptr: *const c_char, name: &str) -> CoreResult<&'a str> {
    if ptr.is_null() {
        return Err(CoreError::NullPointer {
            name: name.to_string(),
        });
    }
    // SAFETY: Caller guarantees `ptr` points to a valid NUL-terminated C string.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().map_err(|_| CoreError::InvalidUtf8 {
        name: name.to_string(),
    })
}

/// Safely borrows a byte slice from a raw pointer and length.
///
/// # Arguments
/// * `ptr` - Nullable byte pointer.
/// * `len` - Byte length.
/// * `name` - Parameter name for diagnostics.
///
/// # Returns
/// * `CoreResult<&'a [u8]>` - Borrowed byte slice.
///
/// # Safety
/// * When `len > 0`, `ptr` must be valid for reads of `len` contiguous bytes for lifetime `'a`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if `ptr` is null while `len > 0` or if `len == 0` with null pointer.
///
/// # Examples
/// ```ignore
/// let bytes = unsafe { read_bytes(ptr, len, "rgba_ptr") }?;
/// ```
pub(super) unsafe fn read_bytes<'a>(
    ptr: *const u8,
    len: usize,
    name: &str,
) -> CoreResult<&'a [u8]> {
    if ptr.is_null() {
        return Err(CoreError::InvalidArgument {
            detail: format!("null pointer for {name}"),
        });
    }
    // SAFETY: Caller guarantees `(ptr, len)` is valid for reads.
    Ok(unsafe { std::slice::from_raw_parts(ptr, len) })
}

/// Converts a raw const session handle pointer into a shared `&AnnotationSession`.
///
/// # Arguments
/// * `handle` - Nullable pointer to [`RiftShotSessionHandle`].
///
/// # Returns
/// * `CoreResult<&'a AnnotationSession>` - Borrowed session reference.
///
/// # Safety
/// * When non-null, `handle` must point to a live [`RiftShotSessionHandle`] not mutably aliased.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let session = unsafe { session_ref(handle) }?;
/// ```
pub(super) unsafe fn session_ref<'a>(
    handle: *const RiftShotSessionHandle,
) -> CoreResult<&'a AnnotationSession> {
    if handle.is_null() {
        return Err(CoreError::NullPointer {
            name: "session".to_string(),
        });
    }
    // SAFETY: Caller guarantees `handle` is live and validly aligned.
    Ok(&unsafe { &*handle }.session)
}

/// Converts a raw mutable session handle pointer into an exclusive `&mut AnnotationSession`.
///
/// # Arguments
/// * `handle` - Nullable mutable pointer to [`RiftShotSessionHandle`].
///
/// # Returns
/// * `CoreResult<&'a mut AnnotationSession>` - Exclusive mutable session reference.
///
/// # Safety
/// * When non-null, `handle` must point to a live [`RiftShotSessionHandle`] with exclusive access.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::NullPointer`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let session = unsafe { session_mut(handle) }?;
/// ```
pub(super) unsafe fn session_mut<'a>(
    handle: *mut RiftShotSessionHandle,
) -> CoreResult<&'a mut AnnotationSession> {
    if handle.is_null() {
        return Err(CoreError::NullPointer {
            name: "session".to_string(),
        });
    }
    // SAFETY: Caller guarantees exclusive access to a live `RiftShotSessionHandle`.
    Ok(&mut unsafe { &mut *handle }.session)
}
