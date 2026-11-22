//! Panic-safe C ABI exports and explicit cross-FFI memory management for `riftshot-core`.
//!
//! All heap buffers and UTF-8 error strings returned across FFI MUST be freed explicitly by calling
//! [`riftshot_free_bytes`], [`riftshot_free_buffer`], [`riftshot_free_string`],
//! [`riftshot_free_result`], or [`riftshot_free_image_result`].

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use serde::{Deserialize, Serialize};

use crate::annotate::{
    AnnotationItem, AnnotationKind, AnnotationSession, LayerOrderOp, render_annotations,
};
use crate::capture_math::{
    DisplayGeometry, LogicalRect, ResizeHandle, crop_display_rgba, logical_to_physical,
};
use crate::codec::{EncodeOptions, decode_image, encode_image};
use crate::error::{CoreError, CoreResult, FfiErrorCode};
use crate::image_buf::RgbaImage;
use crate::stitch::{StitchConfig, plan_stitch, stitch_images};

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
struct AddAnnotationResponse {
    id: u64,
    next_step_number: u32,
}

/// Response JSON payload returned by [`riftshot_session_hit_test`].
#[derive(Debug, Serialize, Deserialize)]
struct HitTestResponse {
    id: Option<u64>,
}

/// Response JSON payload returned by [`riftshot_session_undo`] and [`riftshot_session_redo`].
#[derive(Debug, Serialize, Deserialize)]
struct HistoryActionResponse {
    changed: bool,
    undo_count: usize,
    redo_count: usize,
    next_step_number: u32,
}

/// Dimension pair used in JSON requests to [`riftshot_stitch_estimate_json`].
#[derive(Debug, Deserialize)]
struct DimensionEntry {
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

/// Estimates output dimensions, placements, and raw memory footprint for a multi-image stitch without allocating pixels.
///
/// # Arguments
/// * `dimensions_json` - NUL-terminated JSON array of `{"width": u32, "height": u32}` entries.
/// * `config_json` - NUL-terminated JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::stitch::StitchPlan`] on success.
///
/// # Safety
/// * Both pointers must be valid NUL-terminated UTF-8 C strings when non-null.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::StitchMemoryLimitExceeded`] when the stitch would exceed configured memory/dimension guards.
///
/// # Examples
/// ```ignore
/// let plan = unsafe { riftshot_stitch_estimate_json(dims_cstr, cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_estimate_json(
    dimensions_json: *const c_char,
    config_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let dims_str = unsafe { read_c_str(dimensions_json, "dimensions_json") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let entries: Vec<DimensionEntry> = serde_json::from_str(dims_str)?;
        let dims: Vec<(u32, u32)> = entries.into_iter().map(|d| (d.width, d.height)).collect();
        let config: StitchConfig = serde_json::from_str(cfg_str)?;
        let plan = plan_stitch(&dims, &config)?;
        Ok(serde_json::to_vec(&plan)?)
    })
}

/// Stitches an array of raw RGBA8 images into one composited RGBA8 image.
///
/// # Arguments
/// * `images_ptr` - Pointer to `count` [`RiftShotRgbaSlice`] structs.
/// * `count` - Number of input images.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotImageResult`] - Stitched RGBA8 image on success.
///
/// # Safety
/// * `images_ptr` must be valid for `count` structs and every element's `data` valid for `len` bytes.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::EmptyStitchInput`], [`FfiErrorCode::StitchMemoryLimitExceeded`],
///   or validation errors on failure.
///
/// # Examples
/// ```ignore
/// let stitched = unsafe { riftshot_stitch_rgba(slices.as_ptr(), slices.len(), cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_rgba(
    images_ptr: *const RiftShotRgbaSlice,
    count: usize,
    config_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        if count == 0 {
            return Err(CoreError::EmptyStitchInput);
        }
        if images_ptr.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "images_ptr is null".to_string(),
            });
        }
        // SAFETY: Caller guarantees `images_ptr` points to `count` initialized `RiftShotRgbaSlice` items.
        let raw_slices = unsafe { std::slice::from_raw_parts(images_ptr, count) };
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;

        let mut owned = Vec::with_capacity(count);
        for s in raw_slices {
            // SAFETY: Caller guarantees each slice's `(data, len)` is readable.
            let bytes = unsafe { read_bytes(s.data, s.len, "image.data") }?;
            owned.push(RgbaImage::new(s.width, s.height, bytes.to_vec())?);
        }
        let refs: Vec<&RgbaImage> = owned.iter().collect();
        stitch_images(&refs, &config)
    })
}

/// Decodes and stitches an array of encoded image byte slices (PNG/JPEG/WebP) into one RGBA8 image.
///
/// # Arguments
/// * `buffers_ptr` - Pointer to `count` [`RiftShotByteSlice`] structs.
/// * `count` - Number of encoded input images.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotImageResult`] - Stitched RGBA8 image on success.
///
/// # Safety
/// * `buffers_ptr` must be valid for `count` structs and every element's `data` valid for `len` bytes.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns codec, empty-input, or memory-limit errors on failure.
///
/// # Examples
/// ```ignore
/// let stitched = unsafe { riftshot_stitch_encoded(bufs.as_ptr(), bufs.len(), cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_encoded(
    buffers_ptr: *const RiftShotByteSlice,
    count: usize,
    config_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        if count == 0 {
            return Err(CoreError::EmptyStitchInput);
        }
        if buffers_ptr.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "buffers_ptr is null".to_string(),
            });
        }
        // SAFETY: Caller guarantees `buffers_ptr` points to `count` initialized `RiftShotByteSlice` items.
        let raw_slices = unsafe { std::slice::from_raw_parts(buffers_ptr, count) };
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;

        let mut owned = Vec::with_capacity(count);
        for s in raw_slices {
            // SAFETY: Caller guarantees each slice's `(data, len)` is readable.
            let bytes = unsafe { read_bytes(s.data, s.len, "buffer.data") }?;
            owned.push(decode_image(bytes)?);
        }
        let refs: Vec<&RgbaImage> = owned.iter().collect();
        stitch_images(&refs, &config)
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
    let symbols: [usize; 22] = [
        riftshot_core_version as *const () as usize,
        riftshot_free_bytes as *const () as usize,
        riftshot_free_buffer as *const () as usize,
        riftshot_free_string as *const () as usize,
        riftshot_free_result as *const () as usize,
        riftshot_free_image_result as *const () as usize,
        riftshot_logical_to_physical_json as *const () as usize,
        riftshot_crop_rgba as *const () as usize,
        riftshot_encode_rgba as *const () as usize,
        riftshot_decode_image as *const () as usize,
        riftshot_annotate_rgba as *const () as usize,
        riftshot_session_create as *const () as usize,
        riftshot_session_destroy as *const () as usize,
        riftshot_session_add_json as *const () as usize,
        riftshot_session_update_json as *const () as usize,
        riftshot_session_delete as *const () as usize,
        riftshot_session_move as *const () as usize,
        riftshot_session_resize as *const () as usize,
        riftshot_session_reorder as *const () as usize,
        riftshot_session_hit_test as *const () as usize,
        riftshot_session_snapshot_json as *const () as usize,
        riftshot_stitch_encoded as *const () as usize,
    ];
    let extra: [usize; 6] = [
        riftshot_session_undo as *const () as usize,
        riftshot_session_redo as *const () as usize,
        riftshot_session_render_rgba as *const () as usize,
        riftshot_session_export_encoded as *const () as usize,
        riftshot_stitch_estimate_json as *const () as usize,
        riftshot_stitch_rgba as *const () as usize,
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
fn ffi_guard_result<F>(f: F) -> RiftShotResult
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
fn ffi_guard_image<F>(f: F) -> RiftShotImageResult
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
fn alloc_c_string(msg: &str) -> *mut c_char {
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
/// * Returns [`CoreError::InvalidArgument`] if `ptr` is null or not valid UTF-8.
///
/// # Examples
/// ```ignore
/// let s = unsafe { read_c_str(ptr, "config_json") }?;
/// ```
unsafe fn read_c_str<'a>(ptr: *const c_char, name: &str) -> CoreResult<&'a str> {
    if ptr.is_null() {
        return Err(CoreError::InvalidArgument {
            detail: format!("null pointer for {name}"),
        });
    }
    // SAFETY: Caller guarantees `ptr` points to a valid NUL-terminated C string.
    let cstr = unsafe { CStr::from_ptr(ptr) };
    cstr.to_str().map_err(|_| CoreError::InvalidArgument {
        detail: format!("invalid UTF-8 in {name}"),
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
unsafe fn read_bytes<'a>(ptr: *const u8, len: usize, name: &str) -> CoreResult<&'a [u8]> {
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
/// * Returns [`CoreError::InvalidArgument`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let session = unsafe { session_ref(handle) }?;
/// ```
unsafe fn session_ref<'a>(
    handle: *const RiftShotSessionHandle,
) -> CoreResult<&'a AnnotationSession> {
    if handle.is_null() {
        return Err(CoreError::InvalidArgument {
            detail: "session handle is null".to_string(),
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
/// * Returns [`CoreError::InvalidArgument`] if `handle` is null.
///
/// # Examples
/// ```ignore
/// let session = unsafe { session_mut(handle) }?;
/// ```
unsafe fn session_mut<'a>(
    handle: *mut RiftShotSessionHandle,
) -> CoreResult<&'a mut AnnotationSession> {
    if handle.is_null() {
        return Err(CoreError::InvalidArgument {
            detail: "session handle is null".to_string(),
        });
    }
    // SAFETY: Caller guarantees exclusive access to a live `RiftShotSessionHandle`.
    Ok(&mut unsafe { &mut *handle }.session)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    #[test]
    fn ffi_crop_session_and_stitch_round_trip() {
        let img = RgbaImage::filled(80, 60, RgbaColor::rgb(20, 40, 60)).expect("valid");
        let disp = CString::new(
            r#"{"origin_x":0,"origin_y":0,"width":40,"height":30,"scale_factor":2.0}"#,
        )
        .expect("cstr");
        let sel = CString::new(r#"{"x":5,"y":5,"width":20,"height":10}"#).expect("cstr");

        // SAFETY: Valid image bytes and C strings for crop FFI call.
        let cropped = unsafe {
            riftshot_crop_rgba(
                img.as_bytes().as_ptr(),
                img.as_bytes().len(),
                img.width(),
                img.height(),
                disp.as_ptr(),
                sel.as_ptr(),
            )
        };
        assert_eq!(cropped.code, FfiErrorCode::Ok.as_i32());
        assert_eq!((cropped.width, cropped.height), (40, 20));

        // Create session from cropped RGBA
        // SAFETY: `cropped.rgba` holds valid `40*20*4` bytes until freed below.
        let handle = unsafe {
            riftshot_session_create(
                cropped.rgba.data,
                cropped.rgba.len,
                cropped.width,
                cropped.height,
                50,
            )
        };
        assert!(!handle.is_null());

        let step_json = CString::new(
            r#"{"type":"step_number","center":{"x":15.0,"y":10.0},"number":0,"radius":6.0,"fill_color":{"r":255,"g":0,"b":0,"a":255},"text_color":{"r":255,"g":255,"b":255,"a":255},"font_size":10.0}"#,
        )
        .expect("cstr");
        // SAFETY: Valid live session handle and C string.
        let add_res = unsafe { riftshot_session_add_json(handle, step_json.as_ptr()) };
        assert_eq!(add_res.code, FfiErrorCode::Ok.as_i32());

        let export_opts = CString::new(r#"{"format":"png","quality":90}"#).expect("cstr");
        // SAFETY: Valid live session handle and C string.
        let png_res = unsafe { riftshot_session_export_encoded(handle, export_opts.as_ptr()) };
        assert_eq!(png_res.code, FfiErrorCode::Ok.as_i32());
        assert!(png_res.buffer.len > 32);

        // Stitch two copies of the exported PNG
        let slices = [
            RiftShotByteSlice {
                data: png_res.buffer.data,
                len: png_res.buffer.len,
            },
            RiftShotByteSlice {
                data: png_res.buffer.data,
                len: png_res.buffer.len,
            },
        ];
        let stitch_cfg =
            CString::new(r#"{"direction":"vertical","gap":4,"padding":2}"#).expect("cstr");
        // SAFETY: Both slices point into valid `png_res.buffer` memory.
        let stitched =
            unsafe { riftshot_stitch_encoded(slices.as_ptr(), slices.len(), stitch_cfg.as_ptr()) };
        assert_eq!(stitched.code, FfiErrorCode::Ok.as_i32());
        assert_eq!((stitched.width, stitched.height), (44, 48));

        // Explicit cleanup of all FFI allocations
        // SAFETY: Each value was allocated by `riftshot-core` and freed once here.
        unsafe {
            riftshot_free_image_result(stitched);
            riftshot_free_result(png_res);
            riftshot_free_result(add_res);
            riftshot_session_destroy(handle);
            riftshot_free_image_result(cropped);
        }
    }
}
