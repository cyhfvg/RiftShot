//! Win32 frame resize hit codes and sizing cursors.

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, RECT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetWindowRect, HTBOTTOM, HTBOTTOMLEFT, HTBOTTOMRIGHT, HTLEFT, HTRIGHT, HTTOP, HTTOPLEFT,
    HTTOPRIGHT, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, LoadCursorW, SetCursor,
};

use crate::ui::border::{BORDER_PROXIMITY_PX, BorderGrip, classify_border_hit};

/// Maps a portable [`BorderGrip`] to the Win32 `HTLEFT`..=`HTBOTTOMRIGHT` hit-test code.
///
/// # Arguments
/// * `grip` - Edge or corner selected by [`classify_border_hit`].
///
/// # Returns
/// * `u32` - `WM_NCHITTEST` result that starts a frame resize.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let code = border_grip_code(BorderGrip::Left);
/// ```
#[must_use]
pub fn border_grip_code(grip: BorderGrip) -> u32 {
    match grip {
        BorderGrip::Left => HTLEFT,
        BorderGrip::Right => HTRIGHT,
        BorderGrip::Top => HTTOP,
        BorderGrip::Bottom => HTBOTTOM,
        BorderGrip::TopLeft => HTTOPLEFT,
        BorderGrip::TopRight => HTTOPRIGHT,
        BorderGrip::BottomLeft => HTBOTTOMLEFT,
        BorderGrip::BottomRight => HTBOTTOMRIGHT,
    }
}

/// Classifies a screen-space pointer as a resize grip when it sits on or within
/// [`BORDER_PROXIMITY_PX`] of `hwnd`'s frame, so the border reads as selected before the pointer
/// is exactly on the 1px edge.
///
/// # Arguments
/// * `hwnd` - Top-level window whose outer frame is tested.
/// * `lparam` - `WM_NCHITTEST` `LPARAM`: low word is screen X, high word is screen Y.
///
/// # Returns
/// * `Option<u32>` - A `HTLEFT`..=`HTBOTTOMRIGHT` hit code, or `None` when the pointer is not near the frame.
///
/// # Errors / Exceptions
/// * None. A failed `GetWindowRect` returns `None`.
///
/// # Examples
/// ```ignore
/// if let Some(hit) = border_resize_hit(hwnd, lparam) {
///     return hit as LRESULT;
/// }
/// ```
#[allow(clippy::not_unsafe_ptr_arg_deref)]
pub fn border_resize_hit(hwnd: HWND, lparam: LPARAM) -> Option<u32> {
    let sx = (lparam & 0xFFFF) as i16 as i32;
    let sy = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `hwnd` is the live window receiving `WM_NCHITTEST`.
    if unsafe { GetWindowRect(hwnd, &mut rc) } == 0 {
        return None;
    }
    classify_border_hit(
        sx,
        sy,
        rc.left,
        rc.top,
        rc.right,
        rc.bottom,
        BORDER_PROXIMITY_PX,
    )
    .map(border_grip_code)
}

/// Shows the resize cursor matching a `WM_NCHITTEST` hit code.
///
/// # Arguments
/// * `hit` - Non-client hit code (`HTLEFT`..=`HTBOTTOMRIGHT`).
///
/// # Returns
/// * `bool` - `true` when `hit` is a resize edge or corner and the cursor was updated.
///
/// # Safety
/// * Call from `WM_SETCURSOR` on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if unsafe { set_resize_cursor((lparam & 0xFFFF) as u32) } {
///     return 1;
/// }
/// ```
pub unsafe fn set_resize_cursor(hit: u32) -> bool {
    let id = match hit {
        HTLEFT | HTRIGHT => IDC_SIZEWE,
        HTTOP | HTBOTTOM => IDC_SIZENS,
        HTTOPLEFT | HTBOTTOMRIGHT => IDC_SIZENWSE,
        HTTOPRIGHT | HTBOTTOMLEFT => IDC_SIZENESW,
        _ => return false,
    };
    // SAFETY: Loading a stock system cursor.
    unsafe {
        SetCursor(LoadCursorW(ptr::null_mut(), id));
    }
    true
}
