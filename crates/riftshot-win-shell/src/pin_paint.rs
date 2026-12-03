//! Paints a pinned screenshot into its borderless window.

use std::mem::{size_of, zeroed};

use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, HALFTONE,
    PAINTSTRUCT, SRCCOPY, SetStretchBltMode, StretchDIBits,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::modern_ui::DesignTokens;
use crate::ui::UiRect;
use crate::ui::gdi::draw_stroked_rect;

/// Paints the pinned BGRA bitmap scaled smoothly across the pin window's client rect.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Completes `BeginPaint` / `EndPaint` cycle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_pin(hwnd);
/// ```
pub(super) fn paint_pin(hwnd: HWND) {
    let mut ps = PAINTSTRUCT {
        hdc: std::ptr::null_mut(),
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
    // SAFETY: Standard paint pair.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.is_null() {
        // SAFETY: `BeginPaint` failed, so there is no matching `EndPaint`.
        return;
    }
    super::PINS.with(|slot| {
        let guard = slot.borrow();
        let Some(pin) = guard.get(&(hwnd as isize)) else {
            return;
        };
        paint_pixels(hdc, hwnd, &pin.image, &pin.bgra);
    });
    // SAFETY: Matches `BeginPaint`.
    unsafe { EndPaint(hwnd, &ps) };
}

/// Blits `bgra` across the full client area of `hwnd` and strokes a `1px` `DESIGN.md` hairline border.
///
/// Skips an intermediate white `FillRect` because `StretchDIBits` with `SRCCOPY` overwrites the
/// entire client area, preventing resize/repaint flicker.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `hwnd` - Pin window handle.
/// * `image` - Source image metadata providing pixel dimensions.
/// * `bgra` - Pre-converted top-down 32bpp BGRA pixel buffer.
///
/// # Returns
/// * `()` - Renders pixels and border directly into `hdc`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_pixels(hdc, hwnd, &pin.image, &pin.bgra);
/// ```
fn paint_pixels(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    hwnd: HWND,
    image: &RgbaImage,
    bgra: &[u8],
) {
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Painting this pin's pixels into its client area. `bgra` stays borrowed.
    unsafe {
        GetClientRect(hwnd, &mut client);
        SetStretchBltMode(hdc, HALFTONE);
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40);
        bmi.bmiHeader.biWidth = i32::try_from(image.width()).unwrap_or(1);
        bmi.bmiHeader.biHeight = -i32::try_from(image.height()).unwrap_or(1);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        StretchDIBits(
            hdc,
            0,
            0,
            client.right,
            client.bottom,
            0,
            0,
            bmi.bmiHeader.biWidth,
            i32::try_from(image.height()).unwrap_or(1),
            bgra.as_ptr().cast(),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        draw_stroked_rect(
            hdc,
            UiRect::new(0, 0, client.right.max(1), client.bottom.max(1)),
            1,
            DesignTokens::HAIRLINE,
        );
    }
}

/// Computes the initial screen origin for a new pin window centered on the active cursor monitor.
///
/// Staggers consecutive pins by `+24px` along both axes (wrapping every 8 steps) so multiple pins
/// never stack completely on top of each other.
///
/// # Arguments
/// * `win_w` - Initial pin width in pixels.
/// * `win_h` - Initial pin height in pixels.
/// * `existing_count` - Number of currently open pin windows.
///
/// # Returns
/// * `(i32, i32)` - Top-left screen coordinates clamped within the cursor monitor work area.
///
/// # Errors / Exceptions
/// * None. Falls back to `(80, 80)` when monitor metrics cannot be queried.
///
/// # Examples
/// ```ignore
/// let (x, y) = initial_pin_origin(400, 300, 0);
/// ```
pub(super) fn initial_pin_origin(win_w: i32, win_h: i32, existing_count: usize) -> (i32, i32) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

    let cascade = ((existing_count % 8) as i32) * 24;
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Querying cursor position and monitor work area using initialized structs.
    unsafe {
        if GetCursorPos(&mut pt) != 0 {
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = zeroed();
            mi.cbSize = u32::try_from(size_of::<MONITORINFO>()).unwrap_or(40);
            if !hmon.is_null() && GetMonitorInfoW(hmon, &mut mi) != 0 {
                let wa = mi.rcWork;
                let wa_w = (wa.right - wa.left).max(1);
                let wa_h = (wa.bottom - wa.top).max(1);
                let max_x = (wa.right - win_w).max(wa.left);
                let max_y = (wa.bottom - win_h).max(wa.top);
                let base_x = wa.left + ((wa_w - win_w) / 2).max(0);
                let base_y = wa.top + ((wa_h - win_h) / 2).max(0);
                return (
                    (base_x + cascade).clamp(wa.left, max_x),
                    (base_y + cascade).clamp(wa.top, max_y),
                );
            }
        }
    }
    (80 + cascade, 80 + cascade)
}
