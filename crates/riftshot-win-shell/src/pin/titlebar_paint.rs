//! GDI rendering for the auto-hiding pin window hover titlebar.

use std::mem::zeroed;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreatePen, CreateSolidBrush, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
    DT_VCENTER, DeleteObject, DrawTextW, Ellipse, EndPaint, GetStockObject, HDC, LineTo, MoveToEx,
    NULL_PEN, PAINTSTRUCT, PS_SOLID, RoundRect, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use super::titlebar::{close_button_rect, dpi_of, pin_of};
use crate::modern_ui::DesignTokens;
use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::ui::gdi::{UiFontWeight, create_ui_font_weighted};
use crate::ui::{rgb_to_colorref, scale_for_dpi};

/// Paints the rounded hover titlebar surface, drag grip, localized caption, and close button.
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
    let radius = scale_for_dpi(8, dpi).max(4);
    // SAFETY: GDI objects created here are deleted before `EndPaint`.
    unsafe {
        let bg = CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS_PARCHMENT));
        let pen = CreatePen(PS_SOLID, 1, rgb_to_colorref(DesignTokens::HAIRLINE));
        let old_brush = SelectObject(hdc, bg);
        let old_pen = SelectObject(hdc, pen);
        RoundRect(hdc, 0, 0, width, height, radius, radius);
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        if !bg.is_null() {
            DeleteObject(bg);
        }
        if !pen.is_null() {
            DeleteObject(pen);
        }
        paint_grip(hdc, height, dpi);
        let close_rc = close_button_rect(width, height, dpi);
        paint_close_button(hdc, &close_rc);
        paint_caption(hdc, height, dpi, &close_rc, click_through);
    }
    // SAFETY: Matches `BeginPaint`.
    unsafe { EndPaint(hwnd, &ps) };
}

/// Paints the subtle 6-dot drag grip on the leading edge of the hover titlebar.
///
/// # Arguments
/// * `hdc` - Active paint DC.
/// * `height` - Titlebar client height in pixels.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `()` - Draws six filled circular dots without outlines.
///
/// # Safety
/// * `hdc` must be a valid live GDI device context.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_grip(hdc, height, dpi) };
/// ```
unsafe fn paint_grip(hdc: HDC, height: i32, dpi: u32) {
    let dot = scale_for_dpi(3, dpi).max(2);
    let step = scale_for_dpi(5, dpi).max(4);
    let origin_x = scale_for_dpi(10, dpi);
    let mid_y = height / 2;
    // SAFETY: Caller holds a live `hdc`; `NULL_PEN` disables ellipse borders without replacing `brush`.
    unsafe {
        let brush = CreateSolidBrush(rgb_to_colorref(DesignTokens::INK_MUTED_48));
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        for col in 0..2i32 {
            for row in -1i32..=1 {
                let x = origin_x + col * step;
                let y = mid_y + row * step - dot / 2;
                Ellipse(hdc, x, y, x + dot, y + dot);
            }
        }
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        if !brush.is_null() {
            DeleteObject(brush);
        }
    }
}

/// Paints the circular `×` close button on the trailing edge of the hover titlebar.
///
/// # Arguments
/// * `hdc` - Active paint DC.
/// * `rc` - Bounding rectangle of the close button.
///
/// # Returns
/// * `()` - Draws a filled `DIVIDER_SOFT` circle with an `INK_MUTED_80` cross.
///
/// # Safety
/// * `hdc` must be a valid live GDI device context.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_close_button(hdc, &close_rc) };
/// ```
unsafe fn paint_close_button(hdc: HDC, rc: &RECT) {
    // SAFETY: Caller holds a live `hdc`; `NULL_PEN` keeps the circular fill borderless.
    unsafe {
        let brush = CreateSolidBrush(rgb_to_colorref(DesignTokens::DIVIDER_SOFT));
        let old_brush = SelectObject(hdc, brush);
        let old_pen = SelectObject(hdc, GetStockObject(NULL_PEN));
        Ellipse(hdc, rc.left, rc.top, rc.right, rc.bottom);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        if !brush.is_null() {
            DeleteObject(brush);
        }
        let pen = CreatePen(PS_SOLID, 1, rgb_to_colorref(DesignTokens::INK_MUTED_80));
        let old = SelectObject(hdc, pen);
        let inset = ((rc.right - rc.left) / 4).max(2);
        MoveToEx(hdc, rc.left + inset, rc.top + inset, ptr::null_mut());
        LineTo(hdc, rc.right - inset, rc.bottom - inset);
        MoveToEx(hdc, rc.left + inset, rc.bottom - inset, ptr::null_mut());
        LineTo(hdc, rc.right - inset, rc.top + inset);
        SelectObject(hdc, old);
        if !pen.is_null() {
            DeleteObject(pen);
        }
    }
}

/// Draws the localized pin titlebar caption between the drag grip and close button.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `height` - Titlebar client height in pixels.
/// * `dpi` - Effective window DPI.
/// * `close_rc` - Close button bounding rectangle on the right edge.
///
/// # Returns
/// * `()` - Renders clipped caption text into `hdc`.
///
/// # Safety
/// * `hdc` must be a valid device context from `BeginPaint`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_caption(hdc, 28, 96, &close_rc); }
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
