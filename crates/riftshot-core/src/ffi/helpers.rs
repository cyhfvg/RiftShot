//! Internal FFI panic guards, C-string allocation, and pointer borrowing helpers.

use std::ffi::{CStr, CString, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr;

use super::{RiftShotImageResult, RiftShotResult, RiftShotSessionHandle};
use crate::annotate::AnnotationSession;
use crate::error::{CoreError, CoreResult, FfiErrorCode};
use crate::image_buf::RgbaImage;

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
/// * `*mut c_char` - Raw `CString` pointer to be freed via [`super::riftshot_free_string`].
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
/// * Returns [`CoreError::InvalidArgument`] if `ptr` is null.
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
