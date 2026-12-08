//! Anti-aliased `OffscreenDib` + `AaSurface` rendering for the auto-hiding pin hover titlebar.

use std::mem::zeroed;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteObject,
    DrawTextW, EndPaint, HDC, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use super::titlebar::{close_button_rect, dpi_of, pin_of};
use crate::modern_ui::win32::OffscreenDib;
use crate::modern_ui::{AaSurface, DesignTokens};
use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::ui::gdi::{UiFontWeight, create_ui_font_weighted};
use crate::ui::{UiRect, rgb_to_colorref, scale_for_dpi};

/// Paints the anti-aliased rounded hover titlebar surface, drag grip, caption, and close button.
///
/// # Arguments
/// * `hwnd` - Hover titlebar window handle.
///
/// # Returns
/// * `()` - Completes `BeginPaint` / `EndPaint` cycle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_titlebar(hwnd);
/// ```
pub(super) fn paint_titlebar(hwnd: HWND) {
    // SAFETY: `PAINTSTRUCT` is zeroed only so `BeginPaint` can fill it.
    let mut ps: PAINTSTRUCT = unsafe { zeroed() };
    // SAFETY: Standard paint pair on this titlebar.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.is_null() {
        return;
    }
    let pin = pin_of(hwnd);
    let click_through = pin.is_some_and(super::state::pin_is_click_through);
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Client metrics of this titlebar.
    unsafe { GetClientRect(hwnd, &mut client) };
    let width = client.right.max(1);
    let height = client.bottom.max(1);
    let dpi = dpi_of(hwnd);
    let radius = scale_for_dpi(8, dpi).max(4) as f32;
    let close_rc = close_button_rect(width, height, dpi);

    // SAFETY: Allocating flicker-free offscreen DIB compatible with `hdc`.
    if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, width, height) } {
        {
            let mut surf = dib.surface();
            surf.clear(DesignTokens::CANVAS_PARCHMENT);
            surf.draw_rounded_rect(
                UiRect::new(0, 0, width, height),
                radius,
                DesignTokens::CANVAS_PARCHMENT,
                Some((DesignTokens::HAIRLINE, 1.0)),
            );
            paint_grip(&mut surf, height, dpi);
            paint_close_button(&mut surf, &close_rc);
        }
        // SAFETY: `dib.hdc()` is a valid offscreen GDI device context.
        unsafe {
            paint_caption(dib.hdc(), height, dpi, &close_rc, click_through);
            dib.present(hdc);
        }
    }
    // SAFETY: Matches `BeginPaint`.
    unsafe { EndPaint(hwnd, &ps) };
}

/// Paints the subtle 6-dot anti-aliased drag grip on the leading edge of the hover titlebar.
///
/// # Arguments
/// * `surf` - Target anti-aliased surface.
/// * `height` - Titlebar client height in pixels.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `()` - Draws six filled circular dots without outlines.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_grip(&mut surf, height, dpi);
/// ```
fn paint_grip(surf: &mut AaSurface<'_>, height: i32, dpi: u32) {
    let dot = scale_for_dpi(3, dpi).max(2);
    let step = scale_for_dpi(5, dpi).max(4);
    let origin_x = scale_for_dpi(10, dpi);
    let mid_y = height / 2;
    let r = dot as f32 * 0.5;
    for col in 0..2i32 {
        for row in -1i32..=1 {
            let x = origin_x + col * step;
            let y = mid_y + row * step - dot / 2;
            surf.draw_rounded_rect(
                UiRect::new(x, y, dot, dot),
                r,
                DesignTokens::INK_MUTED_48,
                None,
            );
        }
    }
}

/// Paints the anti-aliased circular `×` close button on the trailing edge of the hover titlebar.
///
/// # Arguments
/// * `surf` - Target anti-aliased surface.
/// * `rc` - Bounding rectangle of the close button.
///
/// # Returns
/// * `()` - Draws a filled `DIVIDER_SOFT` circle with an anti-aliased `INK_MUTED_80` cross.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_close_button(&mut surf, &close_rc);
/// ```
fn paint_close_button(surf: &mut AaSurface<'_>, rc: &RECT) {
    let w = (rc.right - rc.left).max(1);
    let h = (rc.bottom - rc.top).max(1);
    surf.draw_rounded_rect(
        UiRect::new(rc.left, rc.top, w, h),
        (w.min(h) as f32) * 0.5,
        DesignTokens::DIVIDER_SOFT,
        None,
    );
    let inset = ((w as f32) * 0.28).max(2.5);
    let x0 = rc.left as f32 + inset;
    let y0 = rc.top as f32 + inset;
    let x1 = rc.right as f32 - inset;
    let y1 = rc.bottom as f32 - inset;
    surf.draw_aa_line(x0, y0, x1, y1, 1.4, DesignTokens::INK_MUTED_80);
    surf.draw_aa_line(x0, y1, x1, y0, 1.4, DesignTokens::INK_MUTED_80);
}

/// Draws the localized pin titlebar caption between the drag grip and close button.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `height` - Titlebar client height in pixels.
/// * `dpi` - Effective window DPI.
/// * `close_rc` - Close button bounding rectangle on the right edge.
/// * `click_through` - Whether click-through mode is currently active on the pin.
///
/// # Returns
/// * `()` - Renders clipped caption text into `hdc`.
///
/// # Safety
/// * `hdc` must be a valid device context.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_caption(hdc, 28, 96, &close_rc, false); }
/// ```
unsafe fn paint_caption(hdc: HDC, height: i32, dpi: u32, close_rc: &RECT, click_through: bool) {
    let mut caption = wtr("pin.window_title").to_string();
    if click_through {
        caption.push_str(" · ");
        caption.push_str(wtr("pin.click_through"));
    }
    let wide = to_wide_null(&caption);
    let left = scale_for_dpi(24, dpi);
    let mut text_rc = RECT {
        left,
        top: 0,
        right: (close_rc.left - scale_for_dpi(6, dpi)).max(left + 8),
        bottom: height,
    };
    let font =
        create_ui_font_weighted(scale_for_dpi(12, dpi).max(11), UiFontWeight::Regular, false);
    let color = if click_through {
        DesignTokens::INK
    } else {
        DesignTokens::INK_MUTED_80
    };
    // SAFETY: Caller holds a live `hdc`. `font` is deleted before return.
    unsafe {
        let old = if font.is_null() {
            ptr::null_mut()
        } else {
            SelectObject(hdc, font)
        };
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, rgb_to_colorref(color));
        DrawTextW(
            hdc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut text_rc,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS | DT_NOPREFIX,
        );
        if !old.is_null() {
            SelectObject(hdc, old);
        }
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}
