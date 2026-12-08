//! Auto-hiding hover titlebar for always-on-top pin windows.
//!
//! The bar is an owned `WS_POPUP` (destroyed with its pin, never via `PostQuitMessage`). It stays
//! hidden until the cursor is over the pin or the bar, so click-through pins still have a drag and
//! right-click target.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CreateRoundRectRgn, DeleteObject, GetMonitorInfoW, InvalidateRect, MONITOR_DEFAULTTONEAREST,
    MONITORINFO, MonitorFromWindow, SetWindowRgn,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, GetCursorPos, GetWindowRect, HWND_TOPMOST, IDC_ARROW, IsWindow,
    LoadCursorW, RegisterClassW, SW_HIDE, SW_SHOWNA, SWP_NOACTIVATE, SetTimer, SetWindowPos,
    ShowWindow, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

pub(super) use super::titlebar_input::pin_of;
use super::titlebar_input::titlebar_wnd_proc;
use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::ui::scale_for_dpi;

pub(super) const HOVER_TIMER_ID: usize = 1;
const HOVER_INTERVAL_MS: u32 = 50;
const CLASS_NAME: &str = "RiftShotPinTitlebarClass";

pub(super) struct BarState {
    pub(super) pin: HWND,
    visible: bool,
    pub(super) dragging: bool,
    menu_open: bool,
    pub(super) close_armed: bool,
    rgn_size: (i32, i32),
    pub(super) last_cursor: Option<(i32, i32)>,
}

thread_local! {
    pub(super) static BARS: RefCell<HashMap<isize, BarState>> = RefCell::new(HashMap::new());
    pub(super) static PIN_TO_BAR: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
}

/// Creates the hover titlebar owned by `pin` and starts the 50ms cursor poll.
///
/// # Arguments
/// * `pin` - Live pin window. Becomes the popup owner so destroying the pin destroys the bar.
///
/// # Returns
/// * `()` - Shows nothing until the cursor hovers. A failed create leaves the pin without a bar.
///
/// # Errors / Exceptions
/// * None. Window-creation failure is ignored.
///
/// # Examples
/// ```ignore
/// pin_titlebar::attach(hwnd);
/// ```
pub(super) fn attach(pin: HWND) {
    if pin.is_null() || bar_for(pin).is_some() {
        return;
    }
    let class_name = to_wide_null(CLASS_NAME);
    // SAFETY: Process module handle for one-time class registration.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(titlebar_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Stock arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: Registering an existing class returns zero and is ignored.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null(wtr("pin.window_title"));
    // SAFETY: Owned topmost popup. `pin` outlives this create on the UI thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            0,
            0,
            160,
            28,
            pin,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return;
    }
    BARS.with(|slot| {
        slot.borrow_mut().insert(
            hwnd as isize,
            BarState {
                pin,
                visible: false,
                dragging: false,
                menu_open: false,
                close_armed: false,
                rgn_size: (0, 0),
                last_cursor: None,
            },
        );
    });
    PIN_TO_BAR.with(|slot| {
        slot.borrow_mut().insert(pin as isize, hwnd as isize);
    });
    // SAFETY: `hwnd` is the titlebar just created.
    unsafe {
        SetTimer(hwnd, HOVER_TIMER_ID, HOVER_INTERVAL_MS, None);
    }
    place(pin, hwnd);
}

/// Keeps the titlebar visible while a context menu is tracking.
///
/// # Arguments
/// * `pin` - Pin window that owns the menu.
/// * `open` - `true` while `TrackPopupMenu` is on the stack.
///
/// # Returns
/// * `()` - Shows the bar for the menu, then re-evaluates hover when `open` is `false`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// pin_titlebar::set_menu_open(hwnd, true);
/// ```
pub(super) fn set_menu_open(pin: HWND, open: bool) {
    let Some(bar) = bar_for(pin) else {
        return;
    };
    BARS.with(|slot| {
        if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
            state.menu_open = open;
            state.last_cursor = None;
        }
    });
    if open {
        reveal(pin, bar);
    } else {
        refresh(pin, bar);
    }
}

/// Keeps the titlebar visible for the duration of a pin-body drag.
///
/// # Arguments
/// * `pin` - Pin window being dragged.
/// * `dragging` - `true` between left-button down and up.
///
/// # Returns
/// * `()` - Updates hover lock and repositions the bar.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// pin_titlebar::set_dragging(hwnd, true);
/// ```
pub(super) fn set_dragging(pin: HWND, dragging: bool) {
    let Some(bar) = bar_for(pin) else {
        return;
    };
    BARS.with(|slot| {
        if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
            state.dragging = dragging;
            state.last_cursor = None;
        }
    });
    if dragging {
        reveal(pin, bar);
    } else {
        refresh(pin, bar);
    }
}

/// Repositions the titlebar against the pin's current frame without changing visibility.
///
/// # Arguments
/// * `pin` - Pin window that just moved or resized.
///
/// # Returns
/// * `()` - No-op when the pin has no titlebar.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// pin_titlebar::sync(hwnd);
/// ```
pub(super) fn sync(pin: HWND) {
    if let Some(bar) = bar_for(pin) {
        place(pin, bar);
    }
}

/// Repaints the caption after click-through or opacity changes.
///
/// # Arguments
/// * `pin` - Pin window whose titlebar caption may have changed.
///
/// # Returns
/// * `()` - Invalidates the bar if it exists.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// pin_titlebar::invalidate(hwnd);
/// ```
pub(super) fn invalidate(pin: HWND) {
    let Some(bar) = bar_for(pin) else {
        return;
    };
    // SAFETY: `bar` is a live titlebar on this thread.
    unsafe { InvalidateRect(bar, ptr::null(), 0) };
}

/// Looks up the hover titlebar `HWND` associated with `pin`.
///
/// # Arguments
/// * `pin` - Owning pin window handle.
///
/// # Returns
/// * `Option<HWND>` - Hover titlebar window handle, if attached.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if let Some(bar) = bar_for(pin) { /* ... */ }
/// ```
fn bar_for(pin: HWND) -> Option<HWND> {
    let raw = PIN_TO_BAR.with(|slot| slot.borrow().get(&(pin as isize)).copied())?;
    let hwnd = raw as HWND;
    // SAFETY: `IsWindow` accepts a stale handle and returns false.
    if unsafe { IsWindow(hwnd) } == 0 {
        PIN_TO_BAR.with(|slot| {
            slot.borrow_mut().remove(&(pin as isize));
        });
        return None;
    }
    Some(hwnd)
}

/// Positions `bar` relative to `pin` and updates its rounded window clip region when size changes.
///
/// # Arguments
/// * `pin` - Owning pin window handle.
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Updates window position, size, and rounded region.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// place(pin, bar);
/// ```
pub(super) fn place(pin: HWND, bar: HWND) {
    let frame = chrome_frame(pin);
    let width = (frame.right - frame.left).max(1);
    let height = (frame.bottom - frame.top).max(1);
    // SAFETY: Both handles belong to this pin's chrome.
    unsafe {
        SetWindowPos(
            bar,
            HWND_TOPMOST,
            frame.left,
            frame.top,
            width,
            height,
            SWP_NOACTIVATE,
        );
    }
    let size_changed = BARS.with(|slot| {
        let mut map = slot.borrow_mut();
        if let Some(state) = map.get_mut(&(bar as isize)) {
            state.last_cursor = None;
            if state.rgn_size != (width, height) {
                state.rgn_size = (width, height);
                return true;
            }
        }
        false
    });
    if size_changed {
        let radius = scale_for_dpi(8, dpi_of(bar)).max(4);
        // SAFETY: `CreateRoundRectRgn` returns a region owned by Windows once `SetWindowRgn` succeeds.
        unsafe {
            let rgn = CreateRoundRectRgn(0, 0, width + 1, height + 1, radius, radius);
            if !rgn.is_null() && SetWindowRgn(bar, rgn, 1) == 0 {
                DeleteObject(rgn);
            }
        }
    }
}

/// Shows and positions the hover titlebar above `pin` without stealing focus.
///
/// # Arguments
/// * `pin` - Owning pin window handle.
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Updates visibility and geometry.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// reveal(pin, bar);
/// ```
pub(super) fn reveal(pin: HWND, bar: HWND) {
    place(pin, bar);
    let already = BARS.with(|slot| {
        slot.borrow()
            .get(&(bar as isize))
            .is_some_and(|state| state.visible)
    });
    if !already {
        // SAFETY: Showing the hover bar without activating the process.
        unsafe { ShowWindow(bar, SW_SHOWNA) };
        BARS.with(|slot| {
            if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
                state.visible = true;
            }
        });
    }
}

/// Hides the hover titlebar window `bar`.
///
/// # Arguments
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Calls `ShowWindow(bar, SW_HIDE)`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// conceal(bar);
/// ```
fn conceal(bar: HWND) {
    let shown = BARS.with(|slot| {
        slot.borrow()
            .get(&(bar as isize))
            .is_some_and(|state| state.visible)
    });
    if shown {
        // SAFETY: Hiding only the titlebar.
        unsafe { ShowWindow(bar, SW_HIDE) };
        BARS.with(|slot| {
            if let Some(state) = slot.borrow_mut().get_mut(&(bar as isize)) {
                state.visible = false;
            }
        });
    }
}

/// Evaluates hover/drag/menu state for `bar` and shows or hides it accordingly.
///
/// # Arguments
/// * `pin` - Owning pin window handle.
/// * `bar` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Updates titlebar visibility when needed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh(pin, bar);
/// ```
pub(super) fn refresh(pin: HWND, bar: HWND) {
    let locked = BARS.with(|slot| {
        slot.borrow()
            .get(&(bar as isize))
            .is_some_and(|state| state.dragging || state.menu_open)
    });
    if locked {
        reveal(pin, bar);
        return;
    }
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: Global cursor query.
    if unsafe { GetCursorPos(&mut cursor) } == 0 {
        conceal(bar);
        return;
    }
    let cursor_pair = (cursor.x, cursor.y);
    let unchanged = BARS.with(|slot| {
        let mut map = slot.borrow_mut();
        if let Some(state) = map.get_mut(&(bar as isize)) {
            if state.last_cursor == Some(cursor_pair) {
                return true;
            }
            state.last_cursor = Some(cursor_pair);
        }
        false
    });
    if unchanged {
        return;
    }
    if cursor_hits(pin, bar, cursor) {
        reveal(pin, bar);
    } else {
        conceal(bar);
    }
}

/// Returns whether global `cursor` hovers `pin`, its expected titlebar frame, or `bar`.
///
/// # Arguments
/// * `pin` - Owning pin window handle.
/// * `bar` - Hover titlebar window handle.
/// * `cursor` - Current screen-space cursor position.
///
/// # Returns
/// * `bool` - `true` when the cursor is inside any hover zone.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if cursor_hits(pin, bar, pt) { reveal(pin, bar); }
/// ```
fn cursor_hits(pin: HWND, bar: HWND, cursor: POINT) -> bool {
    let mut pin_rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `pin` is the owner of this titlebar.
    unsafe { GetWindowRect(pin, &mut pin_rc) };
    contains_padded(&pin_rc, cursor, 2)
        || contains_padded(&chrome_frame(pin), cursor, 4)
        || contains_padded(&window_rect(bar), cursor, 2)
}

/// Computes the screen-space rectangle where the hover titlebar sits above `pin`.
///
/// # Arguments
/// * `pin` - Owning pin window handle.
///
/// # Returns
/// * `RECT` - Screen-space titlebar frame clamped to the monitor work area.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = chrome_frame(pin);
/// ```
fn chrome_frame(pin: HWND) -> RECT {
    let pin_rc = window_rect(pin);
    let dpi = dpi_of(pin);
    let bar_h = scale_for_dpi(28, dpi).max(22);
    let min_w = scale_for_dpi(148, dpi);
    let pin_w = (pin_rc.right - pin_rc.left).max(1);
    let bar_w = pin_w.max(min_w);
    let mut x = pin_rc.left + (pin_w - bar_w) / 2;
    let mut y = pin_rc.top - bar_h;
    // SAFETY: `MONITORINFO` is a plain C struct. `cbSize` is set before it is read.
    let mut info: MONITORINFO = unsafe { zeroed() };
    info.cbSize = u32::try_from(size_of::<MONITORINFO>()).unwrap_or(40);
    // SAFETY: Monitor lookup for the pin window. A failed query leaves the unclamped frame.
    let monitor = unsafe { MonitorFromWindow(pin, MONITOR_DEFAULTTONEAREST) };
    // SAFETY: `monitor` came from `MonitorFromWindow` and `info.cbSize` is already set.
    if !monitor.is_null() && unsafe { GetMonitorInfoW(monitor, &mut info) } != 0 {
        let work = info.rcWork;
        if y < work.top {
            y = pin_rc.top.min(work.bottom - bar_h);
        }
        if x < work.left {
            x = work.left;
        }
        if x + bar_w > work.right {
            x = work.right - bar_w;
        }
    }
    RECT {
        left: x,
        top: y,
        right: x + bar_w,
        bottom: y + bar_h,
    }
}

/// Queries the outer screen-space `RECT` of `hwnd`.
///
/// # Arguments
/// * `hwnd` - Target window handle.
///
/// # Returns
/// * `RECT` - Screen bounding box (zeroed if the query fails).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = window_rect(pin);
/// ```
pub(super) fn window_rect(hwnd: HWND) -> RECT {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `hwnd` is a window on this thread; a stale handle leaves zeros.
    unsafe { GetWindowRect(hwnd, &mut rc) };
    rc
}

/// Returns the effective DPI for `hwnd`, falling back to `96`.
///
/// # Arguments
/// * `hwnd` - Window handle.
///
/// # Returns
/// * `u32` - Effective window DPI (`>= 96`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let dpi = dpi_of(bar);
/// ```
pub(super) fn dpi_of(hwnd: HWND) -> u32 {
    // SAFETY: `GetDpiForWindow` returns 0 when the window is invalid.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96 } else { dpi }
}

/// Tests whether `pt` lies inside `rc` inflated by `pad` pixels on every side.
///
/// # Arguments
/// * `rc` - Base rectangle.
/// * `pt` - Screen point to test.
/// * `pad` - Uniform margin in pixels.
///
/// # Returns
/// * `bool` - `true` when `pt` is inside the padded rectangle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(contains_padded(&rc, pt, 4));
/// ```
fn contains_padded(rc: &RECT, pt: POINT, pad: i32) -> bool {
    pt.x >= rc.left.saturating_sub(pad)
        && pt.x < rc.right.saturating_add(pad)
        && pt.y >= rc.top.saturating_sub(pad)
        && pt.y < rc.bottom.saturating_add(pad)
}

/// Decodes signed `(x, y)` client coordinates from a Win32 mouse message `LPARAM`.
///
/// # Arguments
/// * `lparam` - Mouse message `LPARAM`.
///
/// # Returns
/// * `POINT` - Client-space point.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = client_point(lparam);
/// ```
pub(super) fn client_point(lparam: LPARAM) -> POINT {
    POINT {
        x: (lparam as i16) as i32,
        y: ((lparam >> 16) as i16) as i32,
    }
}

/// Computes the client-space hit/paint rectangle of the titlebar close button.
///
/// # Arguments
/// * `width` - Titlebar client width in pixels.
/// * `height` - Titlebar client height in pixels.
/// * `dpi` - Effective window DPI.
///
/// # Returns
/// * `RECT` - Close button bounding box.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = close_button_rect(200, 28, 96);
/// ```
pub(super) fn close_button_rect(width: i32, height: i32, dpi: u32) -> RECT {
    let size = scale_for_dpi(18, dpi).max(14);
    let margin = scale_for_dpi(6, dpi).max(4);
    let left = (width - size - margin).max(0);
    let top = ((height - size) / 2).max(0);
    RECT {
        left,
        top,
        right: left + size,
        bottom: top + size,
    }
}

/// Tests whether `pt` lies within the half-open rectangle `rc`.
///
/// # Arguments
/// * `rc` - Bounding rectangle.
/// * `pt` - Point to test.
///
/// # Returns
/// * `bool` - `true` when `pt` is inside `rc`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let hit = point_in_rect(&close_rc, pt);
/// ```
pub(super) fn point_in_rect(rc: &RECT, pt: POINT) -> bool {
    pt.x >= rc.left && pt.x < rc.right && pt.y >= rc.top && pt.y < rc.bottom
}
