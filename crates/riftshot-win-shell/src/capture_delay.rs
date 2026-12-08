//! Cancelable countdown that hides itself, then starts the existing freeze-and-box-select overlay.

use std::cell::RefCell;
use std::ptr;

use riftshot_core::settings::clamp_capture_delay_secs;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, FillRect, HFONT, InvalidateRect,
    PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{SetFocus, VK_ESCAPE};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IDC_ARROW, KillTimer,
    LoadCursorW, RegisterClassW, SW_SHOW, SetForegroundWindow, SetTimer, ShowWindow, WM_CLOSE,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_PAINT, WM_TIMER, WNDCLASSW, WS_CAPTION,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP, WS_SYSMENU,
};

use crate::icons::win32::apply_window_icons;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::apply_modern_window_chrome;
use crate::overlay::WinOverlayAction;
use crate::screen::to_wide_null;
use crate::state::{current_settings, wtr};
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted,
    draw_centered_display_label, draw_centered_label, get_window_dpi,
};
use crate::ui::{UiRect, rgb_to_colorref, scale_for_dpi};

const TIMER_ID: usize = 1;
const WINDOW_W: i32 = 320;
const WINDOW_H: i32 = 168;

struct CountdownState {
    hwnd: HWND,
    remaining: u32,
    action: WinOverlayAction,
    title_font: HFONT,
    hint_font: HFONT,
}

thread_local! {
    static DELAY: RefCell<Option<CountdownState>> = const { RefCell::new(None) };
}

/// Starts a cancelable countdown using the saved freeze delay, then the rectangular selection overlay.
///
/// A delay of `0` skips the window and freezes immediately. `Esc` or the close button cancels
/// without capturing. The countdown window is destroyed before the desktop bitmap is taken.
///
/// # Arguments
/// * `action` - Confirm action passed to the existing selection overlay.
///
/// # Returns
/// * `()` - Shows the countdown, or opens the overlay immediately when the delay is `0`.
///
/// # Errors / Exceptions
/// * Window creation failure falls through to an immediate freeze-and-box-select capture.
///
/// # Examples
/// ```ignore
/// begin_delayed_capture(WinOverlayAction::Edit);
/// ```
pub fn begin_delayed_capture(action: WinOverlayAction) {
    let secs = clamp_capture_delay_secs(current_settings().capture_delay_secs);
    if secs == 0 {
        crate::tray::win32::launch_region_capture(action, true);
        return;
    }
    dismiss_countdown();
    if !show_countdown(secs, action) {
        crate::tray::win32::launch_region_capture(action, true);
    }
}

/// Destroys a visible countdown window without starting a capture.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Closes the active countdown window when present.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// dismiss_countdown();
/// ```
fn dismiss_countdown() {
    let hwnd = DELAY.with(|slot| slot.borrow().as_ref().map(|st| st.hwnd));
    if let Some(hwnd) = hwnd.filter(|hwnd| !hwnd.is_null()) {
        // SAFETY: `hwnd` is the countdown window created on this UI thread.
        unsafe { DestroyWindow(hwnd) };
    }
}

/// Creates the topmost countdown window and starts a 1-second timer.
///
/// # Arguments
/// * `secs` - Initial countdown duration in seconds (`>= 1`).
/// * `action` - Confirm action forwarded to the capture overlay when the timer expires.
///
/// # Returns
/// * `bool` - `true` when the countdown window was created; `false` on Win32 window creation failure.
///
/// # Errors / Exceptions
/// * None. Failures return `false` so the caller can fall back to immediate capture.
///
/// # Examples
/// ```ignore
/// let shown = show_countdown(5, WinOverlayAction::Edit);
/// ```
fn show_countdown(secs: u32, action: WinOverlayAction) -> bool {
    let class_name = to_wide_null("RiftShotCaptureDelayClass");
    // SAFETY: Process module handle for window-class registration.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(delay_wnd_proc),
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
    // SAFETY: `wc` is a fully initialized class descriptor.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null(wtr("capture.delay_window"));
    // SAFETY: Creating a topmost popup owned by the process UI thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU,
            100,
            100,
            WINDOW_W,
            WINDOW_H,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return false;
    }

    // SAFETY: `hwnd` is a newly created window on this thread.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let win_w = scale_for_dpi(WINDOW_W, dpi);
    let win_h = scale_for_dpi(WINDOW_H, dpi);
    let title_font = create_ui_font_weighted(scale_for_dpi(40, dpi), UiFontWeight::Semibold, false);
    let hint_font = create_ui_font_weighted(scale_for_dpi(12, dpi), UiFontWeight::Regular, false);
    // SAFETY: Icons, chrome, and cursor-monitor centering on the new window.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS_PARCHMENT));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
        SetTimer(hwnd, TIMER_ID, 1000, None);
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
    DELAY.with(|slot| {
        *slot.borrow_mut() = Some(CountdownState {
            hwnd,
            remaining: secs,
            action,
            title_font,
            hint_font,
        });
    });
    // SAFETY: First paint of the starting second.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    true
}

/// Win32 window procedure driving the 1-second capture countdown timer, `Esc` cancel, and paint.
///
/// # Arguments
/// * `hwnd` - Countdown window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message result code.
///
/// # Safety
/// * Invoked by the Win32 window manager on the UI thread for a valid countdown `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(delay_wnd_proc);
/// ```
unsafe extern "system" fn delay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_TIMER => {
            let fire = DELAY.with(|slot| {
                let mut guard = slot.borrow_mut();
                let st = guard.as_mut()?;
                st.remaining = st.remaining.saturating_sub(1);
                if st.remaining == 0 {
                    Some(st.action)
                } else {
                    None
                }
            });
            if let Some(action) = fire {
                // SAFETY: Closing the countdown before the desktop bitmap is captured.
                unsafe { DestroyWindow(hwnd) };
                crate::tray::win32::launch_region_capture(action, true);
            } else {
                // SAFETY: Repainting the remaining seconds.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                // SAFETY: User cancelled the countdown.
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: Close button cancels without capturing.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_PAINT => {
            paint_countdown(hwnd);
            0
        }
        WM_DESTROY => {
            DELAY.with(|slot| {
                if let Some(st) = slot.borrow_mut().take() {
                    // SAFETY: Timer and fonts were created for this window.
                    unsafe {
                        KillTimer(hwnd, TIMER_ID);
                        if !st.title_font.is_null() {
                            DeleteObject(st.title_font);
                        }
                        if !st.hint_font.is_null() {
                            DeleteObject(st.hint_font);
                        }
                    }
                }
            });
            0
        }
        // SAFETY: Unhandled messages use the default procedure. `hwnd` is the countdown window.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Paints the remaining seconds and localized `Esc` cancel hint inside the countdown window.
///
/// # Arguments
/// * `hwnd` - Countdown window handle receiving `WM_PAINT`.
///
/// # Returns
/// * `()` - Renders the countdown card via GDI `BeginPaint` / `EndPaint`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_countdown(hwnd);
/// ```
fn paint_countdown(hwnd: HWND) {
    let mut ps = PAINTSTRUCT {
        hdc: ptr::null_mut(),
        fErase: 0,
        rcPaint: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fRestore: 0,
        fIncUpdate: 0,
        rgbReserved: [0; 32],
    };
    // SAFETY: Standard `BeginPaint` / `EndPaint` pair on the countdown window.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.is_null() {
        return;
    }
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `hwnd` and `hdc` are live for this paint cycle.
    unsafe {
        GetClientRect(hwnd, &mut client);
        let brush = CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS_PARCHMENT));
        if !brush.is_null() {
            FillRect(hdc, &client, brush);
            DeleteObject(brush);
        }
    }
    let snapshot = DELAY.with(|slot| {
        slot.borrow().as_ref().map(|st| {
            (
                st.remaining,
                st.title_font,
                st.hint_font,
                client.right - client.left,
                client.bottom - client.top,
            )
        })
    });
    if let Some((remaining, title_font, hint_font, width, height)) = snapshot {
        // SAFETY: Querying monitor DPI for the live countdown window.
        let dpi = unsafe { get_window_dpi(hwnd) };
        let pad_sm = scale_for_dpi(8, dpi);
        let pad_md = scale_for_dpi(12, dpi);
        let number_h = height * 2 / 3;
        // SAFETY: Fonts belong to the live countdown state and `hdc` is the paint DC.
        unsafe {
            draw_centered_display_label(
                hdc,
                UiRect::new(pad_sm, pad_sm, (width - pad_sm * 2).max(1), number_h.max(1)),
                &remaining.to_string(),
                title_font,
                DesignTokens::INK,
                -1,
            );
            draw_centered_label(
                hdc,
                UiRect::new(
                    pad_md,
                    number_h,
                    (width - pad_md * 2).max(1),
                    (height - number_h - pad_sm).max(1),
                ),
                wtr("capture.delay_hint"),
                hint_font,
                DesignTokens::INK_MUTED_48,
            );
        }
    }
    // SAFETY: Matches the `BeginPaint` above.
    unsafe { EndPaint(hwnd, &ps) };
}
