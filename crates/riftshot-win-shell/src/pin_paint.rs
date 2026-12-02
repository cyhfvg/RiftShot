//! Paints a pinned screenshot into its borderless window.

use std::mem::{size_of, zeroed};

use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, FillRect,
    GetStockObject, HALFTONE, PAINTSTRUCT, SRCCOPY, SetStretchBltMode, StretchDIBits, WHITE_BRUSH,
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
        let brush = GetStockObject(WHITE_BRUSH);
        FillRect(hdc, &client, brush);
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
