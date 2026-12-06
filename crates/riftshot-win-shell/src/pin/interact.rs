//! Pin window gestures: move, edge-resize, wheel zoom, `Ctrl + wheel` opacity,
//! `M` / double-click titlebar folding, and the right-click context menu.

use std::ptr;

use crate::modern_ui::win32::set_resize_cursor;
use crate::screen::to_wide_null;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, VK_CONTROL, VK_ESCAPE, VK_LBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DefWindowProcW, DestroyMenu, DestroyWindow, GetCursorPos,
    GetWindowLongPtrW, GetWindowRect, HMENU, KillTimer, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetWindowPos, TPM_RETURNCMD,
    TrackPopupMenu, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WM_SETCURSOR, WM_TIMER,
};

use super::paint;
use super::state::{
    DEFAULT_OPACITY, MAX_OPACITY, MIN_OPACITY, OPACITY_PRESETS, OPACITY_STEP_PCT,
    PIN_CLICK_THROUGH, PIN_CLOSE, PIN_COPY, PIN_EDIT, PIN_FOLD, PIN_MARK_ARROW, PIN_MARK_CLEAR,
    PIN_MARK_HIGHLIGHT, PIN_MARK_RECT, PIN_MARK_UNDO, PIN_OPACITY_BASE, PIN_SAVE, PIN_SHADOW, PINS,
    PinMarkTool, forget_pin, pin_is_click_through,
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
            resize_about_center(hwnd, None);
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
                } else {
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
                resize_about_center(hwnd, None);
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
            forget_pin(hwnd);
            0
        }
        // SAFETY: Unhandled messages use the default procedure. `hwnd` is this pin window.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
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

/// Displays the right-click context menu with Copy, Save, Edit, Click-Through, Drop Shadow, Fold,
/// Opacity submenu, and Close.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Tracks popup menu at cursor and destroys menu handles on close.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// show_pin_menu(hwnd);
/// ```
pub(super) fn show_pin_menu(hwnd: HWND) {
    // SAFETY: Popup menu destroyed after `TrackPopupMenu` returns (`DestroyMenu` frees submenus recursively).
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let (click_through, cur_opacity, shadow, folded) = PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .map_or((false, DEFAULT_OPACITY, false, false), |p| {
                (
                    p.click_through,
                    p.opacity,
                    p.shadow,
                    p.folded_rect.is_some(),
                )
            })
    });

    append_pin_item(menu, PIN_COPY, crate::state::wtr("overlay.copy"), false);
    append_pin_item(menu, PIN_SAVE, crate::state::wtr("overlay.save"), false);
    append_pin_item(menu, PIN_EDIT, crate::state::wtr("overlay.edit"), false);
    append_pin_item(
        menu,
        PIN_CLICK_THROUGH,
        crate::state::wtr("pin.click_through"),
        click_through,
    );
    append_pin_item(menu, PIN_SHADOW, crate::state::wtr("pin.shadow"), shadow);
    append_pin_item(menu, PIN_FOLD, crate::state::wtr("pin.fold"), folded);

    append_pin_item(
        menu,
        PIN_MARK_HIGHLIGHT,
        crate::state::wtr("pin.mark.highlight"),
        false,
    );
    append_pin_item(
        menu,
        PIN_MARK_RECT,
        crate::state::wtr("pin.mark.rect"),
        false,
    );
    append_pin_item(
        menu,
        PIN_MARK_ARROW,
        crate::state::wtr("pin.mark.arrow"),
        false,
    );
    append_pin_item(
        menu,
        PIN_MARK_UNDO,
        crate::state::wtr("pin.mark.undo"),
        false,
    );
    append_pin_item(
        menu,
        PIN_MARK_CLEAR,
        crate::state::wtr("pin.mark.clear"),
        false,
    );
    // SAFETY: Attached submenu destroyed recursively by `DestroyMenu(menu)`.
    let opacity_menu = unsafe { CreatePopupMenu() };
    if !opacity_menu.is_null() {
        for (idx, &(alpha, pct)) in OPACITY_PRESETS.iter().enumerate() {
            let label = format!("{pct}%");
            append_pin_item(
                opacity_menu,
                PIN_OPACITY_BASE + idx,
                &label,
                cur_opacity == alpha,
            );
        }
        let wide_opacity = to_wide_null(crate::state::wtr("pin.opacity"));
        // SAFETY: Attaching live `opacity_menu` popup to `menu`.
        unsafe {
            AppendMenuW(menu, MF_POPUP, opacity_menu as usize, wide_opacity.as_ptr());
        }
    }

    // SAFETY: `menu` is a live popup menu handle.
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null()) };
    append_pin_item(menu, PIN_CLOSE, crate::state::wtr("pin.close"), false);
    titlebar::set_menu_open(hwnd, true);
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `TPM_RETURNCMD` returns the command id. Close therefore runs only after the menu
    // unwinds, so destroying the pin cannot post a thread quit.
    let selected = unsafe {
        GetCursorPos(&mut pt);
        windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
        cmd
    };
    titlebar::set_menu_open(hwnd, false);
    if selected != 0 {
        dispatch_pin_command(hwnd, selected as usize);
    }
}

/// Runs one pin context-menu command. Close destroys only `hwnd`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `cmd` - Menu command id (`PIN_COPY` … opacity presets).
///
/// # Returns
/// * `()` - Performs the command, or does nothing for an unknown id.
///
/// # Errors / Exceptions
/// * None. Copy, save, and edit failures are reported by those commands.
///
/// # Examples
/// ```ignore
/// dispatch_pin_command(hwnd, PIN_CLOSE);
/// ```
pub(super) fn dispatch_pin_command(hwnd: HWND, cmd: usize) {
    match cmd {
        PIN_COPY => super::state::copy_pin(hwnd),
        PIN_SAVE => super::state::save_pin(hwnd),
        PIN_EDIT => super::state::edit_pin(hwnd),
        PIN_CLICK_THROUGH => toggle_click_through(hwnd),
        PIN_SHADOW => toggle_shadow(hwnd),
        PIN_FOLD => toggle_fold(hwnd),
        PIN_MARK_HIGHLIGHT => super::markup::set_tool(hwnd, PinMarkTool::Highlighter),
        PIN_MARK_RECT => super::markup::set_tool(hwnd, PinMarkTool::Rect),
        PIN_MARK_ARROW => super::markup::set_tool(hwnd, PinMarkTool::Arrow),
        PIN_MARK_UNDO => super::markup::undo(hwnd),
        PIN_MARK_CLEAR => super::markup::clear(hwnd),
        // SAFETY: Menu close destroys only this pin window, never the process.
        PIN_CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        id if (PIN_OPACITY_BASE..PIN_OPACITY_BASE + OPACITY_PRESETS.len()).contains(&id) => {
            let alpha = OPACITY_PRESETS[id - PIN_OPACITY_BASE].0;
            set_pin_opacity(hwnd, alpha);
        }
        _ => {}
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

/// Flips the drop-shadow toggle while preserving the pin's other chrome.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Persists the shadow flag for the lifetime of the pin and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// toggle_shadow(hwnd);
/// ```
pub(super) fn toggle_shadow(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.shadow = !pin.shadow;
        }
    });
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

/// Appends a localized menu item to `menu` with an optional checkmark.
///
/// # Arguments
/// * `menu` - Target Win32 popup menu handle.
/// * `id` - Command identifier delivered via `WM_COMMAND`.
/// * `label` - UTF-8 menu caption.
/// * `checked` - Whether to display a checkmark beside the item.
///
/// # Returns
/// * `()` - Appends item to `menu`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// append_pin_item(menu, PIN_COPY, "Copy", false);
/// ```
fn append_pin_item(menu: HMENU, id: usize, label: &str, checked: bool) {
    let wide = to_wide_null(label);
    let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
    // SAFETY: `menu` is a live popup and `wide` is NUL-terminated.
    unsafe { AppendMenuW(menu, flags, id, wide.as_ptr()) };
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
