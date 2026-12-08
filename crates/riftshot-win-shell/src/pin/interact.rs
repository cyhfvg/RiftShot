//! Pin window gestures: move, edge-resize, wheel zoom, `Ctrl + wheel` opacity,
//! `M` / double-click titlebar folding, and the right-click context menu.

use std::mem::size_of;
use std::ptr;

use crate::modern_ui::win32::set_resize_cursor;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::{
    DWMNCRP_DISABLED, DWMNCRP_ENABLED, DWMWA_NCRENDERING_POLICY, DwmExtendFrameIntoClientArea,
    DwmSetWindowAttribute,
};
use windows_sys::Win32::UI::Controls::MARGINS;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, VK_CONTROL, VK_ESCAPE, VK_LBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, GetWindowLongPtrW, GetWindowRect, KillTimer, SWP_FRAMECHANGED,
    SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, WM_CAPTURECHANGED,
    WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
};

pub(super) use super::menu::{dispatch_pin_command, show_pin_menu};
use super::paint;
use super::state::{
    MAX_OPACITY, MIN_OPACITY, OPACITY_STEP_PCT, PINS, forget_pin, pin_is_click_through,
};
use super::titlebar;

/// Win32 window procedure for pinned screenshot windows.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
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
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(pin_wnd_proc);
/// ```
pub(super) unsafe extern "system" fn pin_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let markup_on = PINS.with(|slot| {
                slot.borrow().get(&(hwnd as isize)).is_some_and(|p| {
                    p.markup.as_ref().is_some_and(|m| m.active) && p.folded_rect.is_none()
                })
            });
            if markup_on {
                // SAFETY: Loading stock crosshair cursor for active pin markup mode.
                unsafe {
                    let cross = windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW(
                        ptr::null_mut(),
                        windows_sys::Win32::UI::WindowsAndMessaging::IDC_CROSS,
                    );
                    if !cross.is_null() {
                        windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(cross);
                    }
                }
                return 1;
            }
            // SAFETY: Borderless pins stay client windows, so the sizing cursor is chosen here.
            if let Some(hit) = super::resize::pin_border_hit(hwnd, super::resize::screen_lparam()) {
                // SAFETY: Loading a stock resize cursor on the UI thread.
                unsafe { set_resize_cursor(super::resize::hit_code(hit)) };
                return 1;
            }
            // SAFETY: Default cursor handling for the client area.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDOWN => {
            if super::markup::begin_stroke(hwnd, lparam) {
                return 0;
            }
            if super::resize::pin_border_hit(hwnd, super::resize::screen_lparam()).is_some() {
                super::resize::begin_resize(hwnd);
            } else {
                super::resize::begin_drag(hwnd);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            if is_pin_folded(hwnd) {
                toggle_fold(hwnd);
            } else {
                resize_about_center(hwnd, None);
            }
            0
        }
        WM_LBUTTONUP => {
            if super::markup::finish_stroke(hwnd) {
                return 0;
            }
            super::resize::end_drag(hwnd);
            0
        }
        WM_MOUSEMOVE => {
            if super::markup::extend_stroke(hwnd, lparam) {
                return 0;
            }
            if (wparam & usize::from(VK_LBUTTON)) != 0 {
                if super::resize::resizing(hwnd) {
                    super::resize::resize_pin(hwnd);
                } else {
                    super::resize::drag_pin(hwnd);
                }
            }
            0
        }
        WM_CAPTURECHANGED => {
            super::markup::cancel_stroke(hwnd);
            super::resize::clear_drag_state(hwnd);
            0
        }
        WM_MOUSEWHEEL => {
            // SAFETY: `GetKeyState` reads synchronous modifier state on the UI thread.
            let ctrl = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            let delta = ((wparam >> 16) as i16) as i32;
            if delta != 0 {
                if ctrl {
                    adjust_opacity(hwnd, if delta > 0 { 1 } else { -1 });
                } else if !is_pin_folded(hwnd) {
                    let factor = if delta > 0 { 1.1 } else { 1.0 / 1.1 };
                    resize_about_center(hwnd, Some(factor));
                }
            }
            0
        }
        WM_RBUTTONUP => {
            show_pin_menu(hwnd);
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            // SAFETY: Reading synchronous modifier key state on the UI thread.
            let ctrl = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            if super::markup::handle_key(hwnd, vk, ctrl) {
                return 0;
            }
            if vk == VK_ESCAPE {
                // SAFETY: Closing this pin only.
                unsafe { DestroyWindow(hwnd) };
            } else if ctrl && vk == u16::from(b'C') {
                super::state::copy_pin(hwnd);
            } else if ctrl && vk == u16::from(b'S') {
                super::state::save_pin(hwnd);
            } else if ctrl && vk == u16::from(b'0') {
                if !is_pin_folded(hwnd) {
                    resize_about_center(hwnd, None);
                }
            } else if !ctrl && vk == u16::from(b'M') {
                toggle_fold(hwnd);
            }
            0
        }
        WM_TIMER => {
            on_badge_timer(hwnd, wparam);
            0
        }
        WM_CLOSE => {
            // SAFETY: Close from the menu.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_COMMAND => {
            dispatch_pin_command(hwnd, wparam & 0xFFFF);
            0
        }
        WM_PAINT => {
            paint::paint_pin(hwnd);
            0
        }
        WM_DESTROY => {
            super::paint::forget_capsule_geom(hwnd);
            forget_pin(hwnd);
            0
        }
        // SAFETY: Unhandled messages use the default procedure. `hwnd` is this pin window.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Returns whether the pin window `hwnd` is currently folded into its compact capsule form.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `bool` - `true` when folded into a capsule, `false` otherwise.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if is_pin_folded(hwnd) { toggle_fold(hwnd); }
/// ```
fn is_pin_folded(hwnd: HWND) -> bool {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .is_some_and(|p| p.folded_rect.is_some())
    })
}

/// Scales `hwnd` around its current screen center by `factor`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `factor` - Multiplicative zoom step, or `None` to reset to `100%`.
///
/// # Returns
/// * `()` - Updates stored scale and resizes window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// resize_about_center(hwnd, 1.1);
/// ```
pub(super) fn resize_about_center(hwnd: HWND, factor: Option<f64>) {
    let next = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        pin.scale = match factor {
            Some(f) => (pin.scale * f).clamp(super::state::MIN_SCALE, super::state::MAX_SCALE),
            None => 1.0,
        };
        Some((pin.image.width(), pin.image.height(), pin.scale))
    });
    let Some((width, height, scale)) = next else {
        return;
    };
    let (win_w, win_h) = scaled_size(width, height, scale);
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Resizing the pin window around its current center.
    unsafe {
        GetWindowRect(hwnd, &mut frame);
        let cx = (frame.left + frame.right) / 2;
        let cy = (frame.top + frame.bottom) / 2;
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            cx - win_w / 2,
            cy - win_h / 2,
            win_w,
            win_h,
            SWP_NOZORDER,
        );
        titlebar::sync(hwnd);
    }
}

/// Computes non-zero window dimensions `(width, height)` for `scale`.
///
/// # Arguments
/// * `width` - Source image width in pixels.
/// * `height` - Source image height in pixels.
/// * `scale` - Active zoom factor.
///
/// # Returns
/// * `(i32, i32)` - Scaled client width and height (`>= 1`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(scaled_size(100, 50, 2.0), (200, 100));
/// ```
pub(super) fn scaled_size(width: u32, height: u32, scale: f64) -> (i32, i32) {
    let w = (f64::from(width) * scale).round().max(1.0) as i32;
    let h = (f64::from(height) * scale).round().max(1.0) as i32;
    (w, h)
}

/// Computes the initial scale factor (`0.2..=1.0`) so large captures fit within `1200x800` pixels.
///
/// # Arguments
/// * `width` - Source image width in pixels.
/// * `height` - Source image height in pixels.
///
/// # Returns
/// * `f64` - Clamped initial zoom scale.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let s = initial_scale(2400, 1600);
/// assert_eq!(s, 0.5);
/// ```
pub(super) fn initial_scale(width: u32, height: u32) -> f64 {
    let fit_w = 1200.0 / f64::from(width.max(1));
    let fit_h = 800.0 / f64::from(height.max(1));
    fit_w.min(fit_h).clamp(super::state::MIN_SCALE, 1.0)
}

/// Adjusts the pin opacity by `step * 5` percentage points, clamped to `15%..=100%`.
///
/// After updating the stored alpha, the function repaints the window immediately and shows a
/// transient percentage badge in the top-right corner for `0.6s`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `step` - `+1` to increase opacity, `-1` to decrease it.
///
/// # Returns
/// * `()` - Updates alpha, repaints, and arms the badge timer.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// adjust_opacity(hwnd, 1);
/// ```
pub(super) fn adjust_opacity(hwnd: HWND, step: i32) {
    let Some(next) = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        let cur = alpha_to_pct(pin.opacity);
        let next_pct =
            (i64::from(cur) + i64::from(step) * i64::from(OPACITY_STEP_PCT)).clamp(15, 100) as u32;
        let alpha = pct_to_alpha(next_pct);
        pin.opacity = alpha;
        Some((alpha, next_pct))
    }) else {
        return;
    };
    let (alpha, pct) = next;
    apply_pin_extended_style(hwnd, pin_is_click_through(hwnd), alpha);
    show_opacity_badge(hwnd, pct);
}

/// Shows the transient opacity percentage badge and schedules its expiry repaint.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `pct` - Opacity percentage to display (`15..=100`).
///
/// # Returns
/// * `()` - Stores the badge value and arms a single repaint `0.6s` later.
///
/// # Errors / Exceptions
/// * None. A failed timer set is ignored.
///
/// # Examples
/// ```ignore
/// show_opacity_badge(hwnd, 65);
/// ```
pub(super) fn show_opacity_badge(hwnd: HWND, pct: u32) {
    const BADGE_TIMER_ID: usize = 3;
    const BADGE_LINGER_MS: u32 = 600;

    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.badge_pct = Some(pct);
            pin.badge_until = 0;
        }
    });
    repaint_pin(hwnd);
    // SAFETY: One-shot badge expiry timer owned by this pin window.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::SetTimer(
            hwnd,
            BADGE_TIMER_ID,
            BADGE_LINGER_MS,
            None,
        );
    }
}

/// Erases the opacity badge when its one-shot timer fires.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `timer_id` - Timer id (`3` for the opacity badge).
///
/// # Returns
/// * `()` - Clears badge state and repaints when the timer matches.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// on_badge_timer(hwnd, 3);
/// ```
pub(super) fn on_badge_timer(hwnd: HWND, timer_id: usize) {
    const BADGE_TIMER_ID: usize = 3;
    if timer_id != BADGE_TIMER_ID {
        return;
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.badge_pct = None;
        }
    });
    // SAFETY: The one-shot badge timer belongs to this pin window.
    unsafe { KillTimer(hwnd, BADGE_TIMER_ID) };
    repaint_pin(hwnd);
}

/// Folds or unfolds `hwnd` into/from the `140x28pt` capsule, restoring the exact prior rect and scale.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Switches between the folded capsule and the prior window geometry.
///
/// # Errors / Exceptions
/// * None. A missing pin state is ignored.
///
/// # Examples
/// ```ignore
/// toggle_fold(hwnd);
/// ```
pub(super) fn toggle_fold(hwnd: HWND) {
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;

    let action = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        if pin.folded_rect.is_some() {
            Some(false)
        } else {
            let mut frame = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Reading the live pin frame before folding.
            unsafe { GetWindowRect(hwnd, &mut frame) };
            pin.folded_rect = Some(frame);
            pin.folded_scale = pin.scale;
            Some(true)
        }
    });
    let Some(fold) = action else {
        return;
    };
    // SAFETY: `GetDpiForWindow` returns 0 for invalid windows.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let dpi = if dpi == 0 { 96 } else { dpi };
    if fold {
        let (w, h) = paint::capsule_size(dpi);
        let mut frame = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: Reading the pin frame to anchor the capsule at its top-left corner.
        unsafe { GetWindowRect(hwnd, &mut frame) };
        // SAFETY: Resizing the pin into the capsule at the same top-left anchor.
        unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                frame.left,
                frame.top,
                w,
                h,
                SWP_NOZORDER,
            );
        }
        titlebar::sync(hwnd);
        repaint_pin(hwnd);
    } else {
        let Some((rect, scale)) = PINS.with(|slot| {
            let guard = slot.borrow();
            let pin = guard.get(&(hwnd as isize))?;
            Some((pin.folded_rect?, pin.folded_scale))
        }) else {
            return;
        };
        PINS.with(|slot| {
            if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
                pin.folded_rect = None;
                pin.scale = scale;
            }
        });
        let (img_w, img_h) = PINS.with(|slot| {
            slot.borrow()
                .get(&(hwnd as isize))
                .map(|pin| (pin.image.width(), pin.image.height()))
                .unwrap_or((1, 1))
        });
        let (win_w, win_h) = scaled_size(img_w, img_h, scale);
        // SAFETY: Restoring the exact prior rect and scale around the capsule's top-left anchor.
        unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                rect.left,
                rect.top,
                win_w,
                win_h,
                SWP_NOZORDER,
            );
        }
        titlebar::sync(hwnd);
        repaint_pin(hwnd);
    }
}

/// Flips click-through mode while preserving the pin's current opacity.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Extended style and capture state updated.
///
/// # Errors / Exceptions
/// * None. A failed style set is ignored.
///
/// # Examples
/// ```ignore
/// toggle_click_through(hwnd);
/// ```
pub(super) fn toggle_click_through(hwnd: HWND) {
    let state = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        pin.click_through = !pin.click_through;
        Some((pin.click_through, pin.opacity))
    });
    let Some((enabled, opacity)) = state else {
        return;
    };
    apply_pin_extended_style(hwnd, enabled, opacity);
    if enabled {
        // SAFETY: Releasing capture taken by a prior drag.
        unsafe { ReleaseCapture() };
    }
}

/// Applies or clears the native DWM external drop shadow on a borderless pin window.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `enabled` - `true` to enable DWM non-client drop shadow, `false` to disable it.
///
/// # Returns
/// * `()` - Updates DWM attributes and triggers a non-client frame refresh.
///
/// # Errors / Exceptions
/// * None. DWM calls are best-effort on older or non-composited desktops.
///
/// # Examples
/// ```ignore
/// apply_pin_shadow(hwnd, true);
/// ```
pub(super) fn apply_pin_shadow(hwnd: HWND, enabled: bool) {
    let policy = if enabled {
        DWMNCRP_ENABLED
    } else {
        DWMNCRP_DISABLED
    };
    let margins = MARGINS {
        cxLeftWidth: 0,
        cxRightWidth: 0,
        cyTopHeight: 0,
        cyBottomHeight: i32::from(enabled),
    };
    // SAFETY: `hwnd` is a live pin window; `policy` and `margins` are valid stack structs.
    unsafe {
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_NCRENDERING_POLICY as u32,
            (&raw const policy).cast(),
            size_of::<i32>() as u32,
        );
        let _ = DwmExtendFrameIntoClientArea(hwnd, &margins);
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
    }
}

/// Flips the drop-shadow toggle while preserving the pin's other chrome.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Persists the shadow flag for the lifetime of the pin, applies DWM shadow, and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// toggle_shadow(hwnd);
/// ```
pub(super) fn toggle_shadow(hwnd: HWND) {
    let enabled = PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.shadow = !pin.shadow;
            Some(pin.shadow)
        } else {
            None
        }
    });
    if let Some(enabled) = enabled {
        apply_pin_shadow(hwnd, enabled);
    }
    repaint_pin(hwnd);
}

/// Updates the pin window's alpha (`0..=255`) while preserving its click-through state.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `opacity` - Target window alpha (`0..=255`).
///
/// # Returns
/// * `()` - Applies layered alpha style.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// set_pin_opacity(hwnd, 204);
/// ```
pub(super) fn set_pin_opacity(hwnd: HWND, opacity: u8) {
    let click_through =
        PINS.with(|slot| slot.borrow().get(&(hwnd as isize)).map(|p| p.click_through));
    if let Some(ct) = click_through {
        apply_pin_extended_style(hwnd, ct, opacity);
        show_opacity_badge(hwnd, alpha_to_pct(opacity));
    }
}

/// Applies click-through (`WS_EX_TRANSPARENT`) and alpha (`WS_EX_LAYERED` + `LWA_ALPHA`)
/// to a pin window in one pass.
///
/// Both styles live in the extended window style, so setting them requires
/// `SetWindowLongPtrW` plus a `SWP_FRAMECHANGED` pass to make the shell re-read them.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `click_through` - `true` passes mouse events through to windows underneath.
/// * `opacity` - Window alpha in `0..=255` (`0` is invisible).
///
/// # Returns
/// * `()` - Extended style and alpha updated.
///
/// # Errors / Exceptions
/// * None. A failed style or alpha set is ignored.
///
/// # Examples
/// ```ignore
/// apply_pin_extended_style(hwnd, true, 128);
/// ```
pub(super) fn apply_pin_extended_style(hwnd: HWND, click_through: bool, opacity: u8) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, LWA_ALPHA, SetLayeredWindowAttributes, SetWindowLongPtrW, WS_EX_LAYERED,
        WS_EX_TRANSPARENT,
    };

    // SAFETY: Reading the live extended style of this pin window.
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let mut next = ex_style;
    if click_through {
        next |= WS_EX_TRANSPARENT | WS_EX_LAYERED;
    } else {
        next &= !WS_EX_TRANSPARENT;
        if opacity == 255 {
            next &= !WS_EX_LAYERED;
        }
    }
    if opacity < 255 {
        next |= WS_EX_LAYERED;
    }
    if next != ex_style {
        // SAFETY: Writing the extended style back and forcing a frame change.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
    if (next & WS_EX_LAYERED) != 0 {
        // SAFETY: Setting per-window alpha for the layered pin.
        unsafe { SetLayeredWindowAttributes(hwnd, 0, opacity, LWA_ALPHA) };
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.opacity = opacity;
        }
    });
    titlebar::invalidate(hwnd);
}

/// Repaints the pin window immediately (used after opacity, shadow, and fold changes).
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Queues a paint for the window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// repaint_pin(hwnd);
/// ```
pub(super) fn repaint_pin(hwnd: HWND) {
    use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
    // SAFETY: `InvalidateRect` on the live pin window queues a `WM_PAINT`.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

/// Converts a window alpha byte to its display percentage (`15..=100`).
///
/// # Arguments
/// * `alpha` - Window alpha (`0..=255`).
///
/// # Returns
/// * `u32` - Rounded opacity percentage.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pct = alpha_to_pct(255);
/// ```
pub(super) fn alpha_to_pct(alpha: u8) -> u32 {
    ((f64::from(alpha) / 255.0) * 100.0).round() as u32
}

/// Converts a display percentage (`15..=100`) to the nearest window alpha byte.
///
/// # Arguments
/// * `pct` - Opacity percentage.
///
/// # Returns
/// * `u8` - Window alpha in `0..=255`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let alpha = pct_to_alpha(65);
/// ```
pub(super) fn pct_to_alpha(pct: u32) -> u8 {
    ((f64::from(pct) / 100.0) * 255.0)
        .round()
        .clamp(f64::from(MIN_OPACITY), f64::from(MAX_OPACITY)) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the `Ctrl + wheel` opacity mapping is monotonic and clamps to `15%..=100%`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Asserts round-trip and boundary behavior of the percentage helpers.
    ///
    /// # Errors / Exceptions
    /// * Panics when a helper returns an out-of-range value.
    ///
    /// # Examples
    /// ```ignore
    /// tests::assert_opacity_mapping();
    /// ```
    #[test]
    fn opacity_mapping_round_trips() {
        assert_eq!(alpha_to_pct(255), 100);
        assert_eq!(alpha_to_pct(MIN_OPACITY), 15);
        assert_eq!(pct_to_alpha(15), MIN_OPACITY);
        assert_eq!(pct_to_alpha(100), MAX_OPACITY);
        assert_eq!(pct_to_alpha(65), 166);
        assert_eq!(alpha_to_pct(pct_to_alpha(80)), 80);
    }

    /// Verifies the `140x28pt` capsule scales with DPI.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Asserts capsule dimensions at `96` and `192` DPI.
    ///
    /// # Errors / Exceptions
    /// * Panics when the capsule size does not scale.
    ///
    /// # Examples
    /// ```ignore
    /// tests::assert_capsule_size();
    /// ```
    #[test]
    fn capsule_size_scales_with_dpi() {
        let (w96, h96) = paint::capsule_size(96);
        assert_eq!((w96, h96), (140, 28));
        let (w192, h192) = paint::capsule_size(192);
        assert_eq!((w192, h192), (280, 56));
    }

    /// Verifies initial scale and scaled size stay within their documented clamps.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Asserts `0.2..=1.0` fit scale and `>= 1` window sizes.
    ///
    /// # Errors / Exceptions
    /// * Panics when a clamp boundary is crossed.
    ///
    /// # Examples
    /// ```ignore
    /// tests::assert_scale_clamps();
    /// ```
    #[test]
    fn scale_helpers_clamp() {
        assert_eq!(initial_scale(2400, 1600), 0.5);
        assert_eq!(initial_scale(100, 100), 1.0);
        assert_eq!(initial_scale(99999, 99999), super::super::state::MIN_SCALE);
        assert_eq!(scaled_size(100, 50, 2.0), (200, 100));
        assert_eq!(scaled_size(1, 1, 0.2), (1, 1));
    }
}
