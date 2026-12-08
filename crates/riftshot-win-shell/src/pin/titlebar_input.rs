//! Win32 message procedure and pointer gesture handlers for the auto-hiding Pin hover titlebar.

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, KillTimer, MA_NOACTIVATE, WM_CAPTURECHANGED, WM_DESTROY,
    WM_ERASEBKGND, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE,
    WM_PAINT, WM_RBUTTONUP, WM_TIMER,
};

use super::titlebar::{
    BARS, HOVER_TIMER_ID, PIN_TO_BAR, client_point, close_button_rect, dpi_of, place,
    point_in_rect, refresh, reveal, window_rect,
};
use super::titlebar_paint::paint_titlebar;

/// Win32 window procedure for the auto-hiding hover titlebar.
///
/// # Arguments
/// * `hwnd` - Titlebar window handle.
/// * `msg` - Win32 message code.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message handling status.
///
/// # Safety
/// * Invoked by the Win32 window manager on the UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None. Closing the bar destroys only the owning pin window.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(titlebar_wnd_proc);
/// ```
pub(super) unsafe extern "system" fn titlebar_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
        WM_TIMER => {
            if let Some(pin) = pin_of(hwnd) {
                refresh(pin, hwnd);
            }
            0
        }
        WM_LBUTTONDOWN => {
            on_mouse_down(hwnd, client_point(lparam));
            0
        }
        WM_LBUTTONDBLCLK => {
            // Double-clicking the titlebar folds/unfolds the owning pin.
            if let Some(pin) = pin_of(hwnd) {
                super::interact::toggle_fold(pin);
            }
            0
        }
        WM_MOUSEMOVE => {
            on_mouse_move(hwnd);
            0
        }
        WM_LBUTTONUP => {
            on_mouse_up(hwnd, client_point(lparam));
            0
        }
        WM_CAPTURECHANGED => {
            on_capture_lost(hwnd);
            0
        }
        WM_RBUTTONUP => {
            if let Some(pin) = pin_of(hwnd) {
                super::interact::show_pin_menu(pin);
            }
            0
        }
        WM_PAINT => {
            paint_titlebar(hwnd);
            0
        }
        WM_DESTROY => {
            // SAFETY: Timer belongs to this titlebar. Do not destroy the pin or post quit.
            unsafe { KillTimer(hwnd, HOVER_TIMER_ID) };
            forget(hwnd);
            0
        }
        _ => {
            // SAFETY: Unhandled messages use the default procedure. `hwnd` is this titlebar.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Looks up the owning pin `HWND` for a hover titlebar `bar`.
///
/// # Arguments
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `Option<HWND>` - Owning pin window handle, if tracked.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if let Some(pin) = pin_of(bar) { /* ... */ }
/// ```
pub(super) fn pin_of(bar: HWND) -> Option<HWND> {
    BARS.with(|slot| slot.borrow().get(&(bar as isize)).map(|state| state.pin))
}

/// Handles `WM_LBUTTONDOWN` on the hover titlebar (arms close button or begins pin drag).
///
/// # Arguments
/// * `bar` - Hover titlebar window handle.
/// * `pt` - Client-space press point.
///
/// # Returns
/// * `()` - Captures mouse and updates drag/close state.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// on_mouse_down(bar, pt);
/// ```
fn on_mouse_down(bar: HWND, pt: POINT) {
    let Some(pin) = pin_of(bar) else {
        return;
    };
    let rc = window_rect(bar);
    let width = rc.right - rc.left;
    let height = rc.bottom - rc.top;
    let close_rc = close_button_rect(width, height, dpi_of(bar));
    if point_in_rect(&close_rc, pt) {
        BARS.with(|slot| {
            if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
                state.close_armed = true;
            }
        });
        // SAFETY: Capture stays on the titlebar so click-through pins still receive the click.
        unsafe { SetCapture(bar) };
        return;
    }
    super::resize::arm_drag(pin);
    BARS.with(|slot| {
        if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
            state.dragging = true;
        }
    });
    // SAFETY: Capture on the titlebar, not the possibly click-through pin.
    unsafe { SetCapture(bar) };
    reveal(pin, bar);
}

/// Handles `WM_MOUSEMOVE` on the hover titlebar while dragging the owning pin window.
///
/// # Arguments
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Translates the owning pin window and titlebar together.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// on_mouse_move(bar);
/// ```
fn on_mouse_move(bar: HWND) {
    let Some(pin) = pin_of(bar) else {
        return;
    };
    let dragging = BARS.with(|slot| {
        slot.borrow()
            .get(&(bar as isize))
            .is_some_and(|state| state.dragging && !state.close_armed)
    });
    if dragging {
        super::resize::drag_pin(pin);
        place(pin, bar);
    }
}

/// Handles `WM_LBUTTONUP` on the hover titlebar (closes pin if close button released inside, or ends drag).
///
/// # Arguments
/// * `bar` - Hover titlebar window handle.
/// * `pt` - Client-space release point.
///
/// # Returns
/// * `()` - Releases mouse capture and executes any armed close action.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// on_mouse_up(bar, pt);
/// ```
fn on_mouse_up(bar: HWND, pt: POINT) {
    let Some(pin) = pin_of(bar) else {
        return;
    };
    let close_armed = BARS.with(|slot| {
        slot.borrow()
            .get(&(bar as isize))
            .is_some_and(|state| state.close_armed)
    });
    BARS.with(|slot| {
        if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
            state.close_armed = false;
            state.dragging = false;
        }
    });
    if close_armed {
        let rc = window_rect(bar);
        let close_rc = close_button_rect(rc.right - rc.left, rc.bottom - rc.top, dpi_of(bar));
        // SAFETY: Releasing titlebar capture before destroying the pin (and this owned bar).
        unsafe { ReleaseCapture() };
        if point_in_rect(&close_rc, pt) {
            // SAFETY: Destroys this pin only. The owned titlebar goes with it. No `PostQuitMessage`.
            unsafe { DestroyWindow(pin) };
        }
        return;
    }
    super::resize::end_drag(pin);
}

/// Resets titlebar drag and close-button press state when mouse capture is lost externally.
///
/// # Arguments
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Clears armed flags and notifies the owning pin.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// on_capture_lost(hwnd);
/// ```
fn on_capture_lost(bar: HWND) {
    BARS.with(|slot| {
        if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
            state.close_armed = false;
            state.dragging = false;
            state.last_cursor = None;
        }
    });
    if let Some(pin) = pin_of(bar) {
        super::resize::clear_drag_state(pin);
    }
}

/// Removes all thread-local state and timers associated with a destroyed hover titlebar.
///
/// # Arguments
/// * `bar` - Destroyed hover titlebar window handle.
///
/// # Returns
/// * `()` - Cleans up `BARS` and `PIN_TO_BAR` maps.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// forget(bar);
/// ```
fn forget(bar: HWND) {
    let pin = BARS.with(|slot| {
        slot.borrow_mut()
            .remove(&(bar as isize))
            .map(|state| state.pin)
    });
    if let Some(pin) = pin {
        PIN_TO_BAR.with(|slot| {
            let mut map = slot.borrow_mut();
            if map.get(&(pin as isize)).copied() == Some(bar as isize) {
                map.remove(&(pin as isize));
            }
        });
    }
}
