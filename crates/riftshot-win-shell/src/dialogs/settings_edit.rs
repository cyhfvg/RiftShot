//! Win32 child `EDIT` control helpers for the modern Settings & Shortcuts window.

use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::HFONT;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, ES_AUTOHSCROLL, GetWindowTextW, SendMessageW, SetWindowTextW, WM_SETFONT,
    WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use crate::screen::to_wide_null;

/// Creates a child Win32 `EDIT` control owned by the Settings window and assigns `font`.
///
/// # Arguments
/// * `parent` - Parent Settings window handle.
/// * `instance` - Executable module `HINSTANCE`.
/// * `text` - Initial UTF-8 text value.
/// * `font` - GDI font handle applied via `WM_SETFONT`.
///
/// # Returns
/// * `HWND` - Newly created child edit handle (or null on failure).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let hwnd_edit = create_settings_edit(hwnd, hinstance, &cfg.save_directory, font);
/// ```
pub(super) fn create_settings_edit(
    parent: HWND,
    instance: *mut core::ffi::c_void,
    text: &str,
    font: HFONT,
) -> HWND {
    let class_name = to_wide_null("EDIT");
    let wide = to_wide_null(text);
    // SAFETY: Creating a borderless child edit inset inside the drawn full-pill capsule.
    let edit = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            wide.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | (ES_AUTOHSCROLL as u32),
            0,
            0,
            10,
            10,
            parent,
            ptr::null_mut(),
            instance,
            ptr::null(),
        )
    };
    if !edit.is_null() && !font.is_null() {
        // SAFETY: `edit` is a live child window and `font` is a live GDI font.
        unsafe { SendMessageW(edit, WM_SETFONT, font as usize, 1) };
    }
    edit
}

/// Replaces the current UTF-8 text of a child Win32 `EDIT` control.
///
/// # Arguments
/// * `hwnd` - Child `EDIT` window handle (may be null).
/// * `text` - Replacement UTF-8 text string.
///
/// # Returns
/// * `()` - Updates control text when `hwnd` is non-null.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// set_edit_text(s.dir_edit, &s.draft.save_directory);
/// ```
pub(super) fn set_edit_text(hwnd: HWND, text: &str) {
    if !hwnd.is_null() {
        let wide = to_wide_null(text);
        // SAFETY: `hwnd` is a live child edit handle and `wide` is NUL-terminated.
        unsafe {
            SetWindowTextW(hwnd, wide.as_ptr());
        }
    }
}

/// Reads the current UTF-8 text from a child Win32 `EDIT` control.
///
/// # Arguments
/// * `hwnd` - Child `EDIT` window handle (may be null).
///
/// # Returns
/// * `String` - Current control text (empty when `hwnd` is null or empty).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let value = edit_text(st.save_dir_edit);
/// ```
pub(super) fn edit_text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 512];
    // SAFETY: `buf` is writable and `hwnd` is a live edit control.
    let n = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if n <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..n as usize])
    }
}
