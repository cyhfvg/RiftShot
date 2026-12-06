//! Pin window move and edge-resize gestures.

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowRect, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos,
};

use crate::modern_ui::win32::border_grip_code;
use crate::ui::border::{
    BORDER_PROXIMITY_PX, BorderGrip, anchored_origin, classify_border_hit, resize_scale,
};

use super::state::{MAX_SCALE, MIN_SCALE, PINS};
use super::{interact, titlebar};

/// Returns whether an edge resize gesture currently owns `hwnd`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `bool` - `true` while an edge resize gesture owns the pointer.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if resizing(hwnd) { resize_pin(hwnd); }
/// ```
pub(super) fn resizing(hwnd: HWND) -> bool {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .is_some_and(|pin| pin.resize_hit.is_some())
    })
}

/// Packs the current cursor position as a screen-space `LPARAM`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `LPARAM` - Low word is cursor X, high word is cursor Y.
///
/// # Errors / Exceptions
/// * None. A failed cursor query returns `0`.
///
/// # Examples
/// ```ignore
/// let hit = pin_border_hit(hwnd, screen_lparam());
/// ```
pub(super) fn screen_lparam() -> LPARAM {
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: Global cursor query on the UI thread.
    unsafe { GetCursorPos(&mut cursor) };
    (cursor.x as u16 as LPARAM) | ((cursor.y as u16 as LPARAM) << 16)
}

/// Hit-tests `hwnd`'s outer frame with the shared border proximity band.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `lparam` - Screen-space pointer packed as a `WM_NCHITTEST` `LPARAM`.
///
/// # Returns
/// * `Option<BorderGrip>` - Gripped edge or corner, or `None` over the image body.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if pin_border_hit(hwnd, lparam).is_some() { begin_resize(hwnd); }
/// ```
pub(super) fn pin_border_hit(hwnd: HWND, lparam: LPARAM) -> Option<BorderGrip> {
    let x = (lparam & 0xFFFF) as i16 as i32;
    let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `hwnd` is the live pin window.
    if unsafe { GetWindowRect(hwnd, &mut frame) } == 0 {
        return None;
    }
    classify_border_hit(
        x,
        y,
        frame.left,
        frame.top,
        frame.right,
        frame.bottom,
        BORDER_PROXIMITY_PX,
    )
}

/// Arms an edge resize from the pointer's current grip and captures the mouse.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Stores the gripped edge and the starting frame. Falls back to a move when the pointer
///   has left the band.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// begin_resize(hwnd);
/// ```
pub(super) fn begin_resize(hwnd: HWND) {
    let Some(hit) = pin_border_hit(hwnd, screen_lparam()) else {
        begin_drag(hwnd);
        return;
    };
    let mut cursor = POINT { x: 0, y: 0 };
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Cursor and frame of the pin that owns this gesture.
    unsafe {
        GetCursorPos(&mut cursor);
        GetWindowRect(hwnd, &mut frame);
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.drag_origin = Some(cursor);
            pin.resize_hit = Some(hit);
            pin.resize_frame = Some(frame);
        }
    });
    // SAFETY: Capture stays on the pin so the gesture survives leaving the window.
    unsafe { SetCapture(hwnd) };
    titlebar::set_dragging(hwnd, true);
}

/// Applies the cursor delta to the gripped edge, keeping the image aspect ratio and scale bounds.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Moves and resizes the pin. The edge opposite the grip stays anchored.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// resize_pin(hwnd);
/// ```
pub(super) fn resize_pin(hwnd: HWND) {
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: Reading the cursor for a resize that began on this window.
    unsafe { GetCursorPos(&mut cursor) };
    let snap = PINS.with(|slot| {
        let guard = slot.borrow();
        let pin = guard.get(&(hwnd as isize))?;
        Some((
            pin.image.width(),
            pin.image.height(),
            pin.drag_origin?,
            pin.resize_hit?,
            pin.resize_frame?,
        ))
    });
    let Some((img_w, img_h, origin, hit, frame)) = snap else {
        return;
    };
    let dx = cursor.x - origin.x;
    let dy = cursor.y - origin.y;
    let base_w = (frame.right - frame.left).max(1);
    let base_h = (frame.bottom - frame.top).max(1);
    let mut scale = resize_scale(
        dx, dy, base_w, base_h, img_w, img_h, hit, MIN_SCALE, MAX_SCALE,
    );
    let (win_w, win_h) = interact::scaled_size(img_w, img_h, scale);
    scale = f64::from(win_w) / f64::from(img_w.max(1));
    let (x, y) = anchored_origin(
        frame.left,
        frame.top,
        frame.right,
        frame.bottom,
        win_w,
        win_h,
        hit,
    );
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.scale = scale;
        }
    });
    // SAFETY: Resizing the pin that owns this gesture. `hwnd` is the pin that owns the gesture.
    unsafe {
        SetWindowPos(hwnd, std::ptr::null_mut(), x, y, win_w, win_h, SWP_NOZORDER);
        titlebar::sync(hwnd);
    }
}

/// Win32 hit-test code for a pin border grip.
///
/// # Arguments
/// * `grip` - Edge or corner returned by [`pin_border_hit`].
///
/// # Returns
/// * `u32` - `HTLEFT`..=`HTBOTTOMRIGHT`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let code = hit_code(BorderGrip::Left);
/// ```
pub(super) fn hit_code(grip: BorderGrip) -> u32 {
    border_grip_code(grip)
}

/// Records the cursor and window origin for a drag without capturing the mouse.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Stores drag origins. The caller captures either the pin or its titlebar.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// arm_drag(hwnd);
/// ```
pub(super) fn arm_drag(hwnd: HWND) {
    let mut cursor = POINT { x: 0, y: 0 };
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Cursor and window rectangle queries on the pin window.
    unsafe {
        GetCursorPos(&mut cursor);
        GetWindowRect(hwnd, &mut frame);
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.drag_origin = Some(cursor);
            pin.window_origin = Some(POINT {
                x: frame.left,
                y: frame.top,
            });
        }
    });
}

/// Captures the cursor and records initial window and cursor origins for a left-button drag.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Arms window move state and keeps the hover titlebar visible.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// begin_drag(hwnd);
/// ```
pub(super) fn begin_drag(hwnd: HWND) {
    arm_drag(hwnd);
    // SAFETY: Capture stays on the pin body for this gesture.
    unsafe { SetCapture(hwnd) };
    titlebar::set_dragging(hwnd, true);
}

/// Ends a pin drag started on the image or the hover titlebar.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Clears drag origins and releases mouse capture. Does not close the window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// end_drag(hwnd);
/// ```
pub(super) fn end_drag(hwnd: HWND) {
    clear_drag_state(hwnd);
    // SAFETY: Releasing capture taken by the pin body or its titlebar.
    unsafe { ReleaseCapture() };
}

/// Clears active drag origins and notifies the hover titlebar without releasing capture.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Resets drag state safely during `WM_CAPTURECHANGED` or [`end_drag`].
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clear_drag_state(hwnd);
/// ```
pub(super) fn clear_drag_state(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.drag_origin = None;
            pin.window_origin = None;
            pin.resize_hit = None;
            pin.resize_frame = None;
        }
    });
    titlebar::set_dragging(hwnd, false);
}

/// Moves `hwnd` by the cursor delta relative to [`begin_drag`].
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Repositions the pin window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// drag_pin(hwnd);
/// ```
pub(super) fn drag_pin(hwnd: HWND) {
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: Reading the cursor for a drag that began on this window.
    unsafe { GetCursorPos(&mut cursor) };
    let delta = PINS.with(|slot| {
        let guard = slot.borrow();
        let pin = guard.get(&(hwnd as isize))?;
        Some((pin.drag_origin?, pin.window_origin?))
    });
    if let Some((origin, window_origin)) = delta {
        // SAFETY: Moving the pin window that owns this procedure.
        unsafe {
            SetWindowPos(
                hwnd,
                std::ptr::null_mut(),
                window_origin.x + cursor.x - origin.x,
                window_origin.y + cursor.y - origin.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER,
            );
            titlebar::sync(hwnd);
        }
    }
}
