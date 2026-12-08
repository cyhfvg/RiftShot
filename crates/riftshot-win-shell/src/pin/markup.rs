//! In-place markup gestures for pinned screenshots (highlighter, rectangle, arrow).

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, VK_ESCAPE};

use super::state::{
    PINS, PinMarkTool, clear_markup, commit_markup_stroke, toggle_markup, undo_markup,
};

/// Converts mouse-message client coordinates into pin image coordinates.
///
/// # Arguments
/// * `lparam` - `LPARAM` of a mouse message.
/// * `scale` - Active pin zoom factor.
///
/// # Returns
/// * `Point2D` - Position inside the pinned screenshot.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = client_to_image(lparam, 2.0);
/// ```
fn client_to_image(lparam: LPARAM, scale: f64) -> riftshot_core::annotate::Point2D {
    let x = (lparam & 0xffff) as u16 as i16 as f32;
    let y = ((lparam >> 16) & 0xffff) as u16 as i16 as f32;
    let denom = scale.max(0.01) as f32;
    riftshot_core::annotate::Point2D::new(x / denom, y / denom)
}

/// Whether the pin currently has markup mode enabled.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `bool` - `true` while inline markup is active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if markup_active(hwnd) { /* ... */ }
/// ```
pub(super) fn markup_active(hwnd: HWND) -> bool {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .is_some_and(|pin| pin.markup.as_ref().is_some_and(|m| m.active))
    })
}

/// Activates (or exits) inline markup with the requested tool and repaints the pin.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `tool` - Markup tool to activate.
///
/// # Returns
/// * `()` - Updates the pin state and invalidates the window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// set_tool(hwnd, PinMarkTool::Rect);
/// ```
pub(super) fn set_tool(hwnd: HWND, tool: PinMarkTool) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            toggle_markup(pin, tool);
        }
    });
    // SAFETY: Repainting the pin after toggling markup mode.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

/// Starts a markup stroke at the pressed client position.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `lparam` - `WM_LBUTTONDOWN` position.
///
/// # Returns
/// * `bool` - `true` when the click was consumed by markup mode.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let consumed = begin_stroke(hwnd, lparam);
/// ```
pub(super) fn begin_stroke(hwnd: HWND, lparam: LPARAM) -> bool {
    let started = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(pin) = guard.get_mut(&(hwnd as isize)) else {
            return false;
        };
        let scale = pin.scale;
        let Some(markup) = pin.markup.as_mut() else {
            return false;
        };
        if !markup.active {
            return false;
        }
        markup.stroke.clear();
        markup.stroke.push(client_to_image(lparam, scale));
        true
    });
    if started {
        // SAFETY: Capturing the mouse for the duration of the markup drag.
        unsafe { SetCapture(hwnd) };
    }
    started
}

/// Extends the in-progress markup stroke.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `lparam` - `WM_MOUSEMOVE` position.
///
/// # Returns
/// * `bool` - `true` when a new point was appended (the caller repaints).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if extend_stroke(hwnd, lparam) { /* repaint */ }
/// ```
pub(super) fn extend_stroke(hwnd: HWND, lparam: LPARAM) -> bool {
    let appended = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(pin) = guard.get_mut(&(hwnd as isize)) else {
            return false;
        };
        let scale = pin.scale;
        let Some(markup) = pin.markup.as_mut() else {
            return false;
        };
        if !markup.active {
            return false;
        }
        if markup.stroke.is_empty() {
            return false;
        }
        let pt = client_to_image(lparam, scale);
        if markup
            .stroke
            .last()
            .is_some_and(|prev| (prev.x - pt.x).abs() < 1.0 && (prev.y - pt.y).abs() < 1.0)
        {
            return false;
        }
        markup.stroke.push(pt);
        true
    });
    if appended {
        // SAFETY: Repainting the in-progress markup stroke.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }
    appended
}

/// Commits the in-progress markup stroke.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `bool` - `true` when markup mode consumed the release.
///
/// # Errors / Exceptions
/// * Invalid geometry is logged by [`commit_markup_stroke`].
///
/// # Examples
/// ```ignore
/// let consumed = finish_stroke(hwnd);
/// ```
pub(super) fn finish_stroke(hwnd: HWND) -> bool {
    let consumed = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(pin) = guard.get_mut(&(hwnd as isize)) else {
            return false;
        };
        let Some(markup) = pin.markup.as_mut() else {
            return false;
        };
        if !markup.active || markup.stroke.is_empty() {
            return false;
        }
        commit_markup_stroke(pin);
        true
    });
    if consumed {
        // SAFETY: Releasing the markup drag capture and repainting the marked-up pixels.
        unsafe {
            ReleaseCapture();
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }
    consumed
}

/// Discards any in-progress markup stroke when mouse capture is lost externally.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Clears any uncommitted stroke points.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// cancel_stroke(hwnd);
/// ```
pub(super) fn cancel_stroke(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize))
            && let Some(markup) = pin.markup.as_mut()
        {
            markup.stroke.clear();
        }
    });
}

/// Handles markup keyboard shortcuts.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `vk` - Virtual key code.
/// * `ctrl` - Whether `Ctrl` is held.
///
/// # Returns
/// * `bool` - `true` when the key was consumed by markup mode.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if handle_key(hwnd, vk, ctrl) { return 0; }
/// ```
pub(super) fn handle_key(hwnd: HWND, vk: u16, ctrl: bool) -> bool {
    if !markup_active(hwnd) {
        return false;
    }
    if vk == VK_ESCAPE {
        exit_mode(hwnd);
        return true;
    }
    if ctrl && vk == u16::from(b'Z') {
        PINS.with(|slot| {
            if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
                undo_markup(pin);
            }
        });
        // SAFETY: Repainting the pin after undoing a markup stroke.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        return true;
    }
    if ctrl {
        return false;
    }
    let tool = match vk {
        vk if vk == u16::from(b'H') => PinMarkTool::Highlighter,
        vk if vk == u16::from(b'R') => PinMarkTool::Rect,
        vk if vk == u16::from(b'A') => PinMarkTool::Arrow,
        _ => return false,
    };
    set_tool(hwnd, tool);
    true
}

/// Leaves markup drawing mode while preserving all committed annotations on the pin.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Deactivates the drawing tool, discards any in-progress stroke, and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// exit_mode(hwnd);
/// ```
pub(super) fn exit_mode(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            if let Some(markup) = pin.markup.as_mut() {
                markup.active = false;
                markup.stroke.clear();
            }
        }
    });
    // SAFETY: Repainting the pin after leaving markup drawing mode.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

/// Undoes the newest markup stroke from the context menu.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Reverts the last annotation and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// undo(hwnd);
/// ```
pub(super) fn undo(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            undo_markup(pin);
        }
    });
    // SAFETY: Repainting the pin after undoing a markup stroke.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

/// Clears every markup stroke from the context menu.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Empties the session and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clear(hwnd);
/// ```
pub(super) fn clear(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            clear_markup(pin);
        }
    });
    // SAFETY: Repainting the pin after clearing markup.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}
