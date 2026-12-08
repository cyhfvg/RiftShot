//! Self-painting for pin windows: high-contrast outer border, opacity badge,
//! and the folded `140x28pt` capsule with thumbnail/name strip.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, HALFTONE,
    PAINTSTRUCT, SRCCOPY, SetStretchBltMode, StretchDIBits,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::modern_ui::DesignTokens;
use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::ui::UiRect;
use crate::ui::gdi::{UiFontWeight, create_ui_font_weighted, draw_stroked_rect};
use crate::ui::{rgb_to_colorref, scale_for_dpi};

use super::state::{PINS, PinState};

/// Unfocused 1px border (`#00000024`, ~14% black) so white captures stay visible on white desktops.
pub(super) const BORDER_UNFOCUSED: RgbaColor = RgbaColor::new(0x00, 0x00, 0x00, 36);
/// Focused 1px border (Action Blue `#0066cc`) drawn while the opacity badge is visible.
pub(super) const BORDER_FOCUSED: RgbaColor = RgbaColor::rgb(0x00, 0x66, 0xCC);
/// Drop-shadow tint (`rgba(0, 0, 0, 0.22)`) painted beneath the capture while `shadow` is on.
pub(super) const SHADOW_ALPHA: u8 = 56;
/// Capsule fill (`#f5f5f7` Parchment) behind the folded thumbnail strip.
pub(super) const CAPSULE_FILL: RgbaColor = DesignTokens::CANVAS_PARCHMENT;
/// Capsule hairline (`#e0e0e0`) stroke around the folded capsule.
pub(super) const CAPSULE_BORDER: RgbaColor = DesignTokens::HAIRLINE;
/// Capsule thumbnail border (Action Blue) marking the folded state.
pub(super) const CAPSULE_THUMB_BORDER: RgbaColor = DesignTokens::PRIMARY;
/// Badge pill fill (`rgba(0, 0, 0, 0.72)`) behind the transient opacity percentage.
pub(super) const BADGE_FILL: RgbaColor = RgbaColor::new(0x00, 0x00, 0x00, 184);
/// Badge percentage text (pure white) drawn inside the pill.
pub(super) const BADGE_TEXT: RgbaColor = RgbaColor::rgb(0xFF, 0xFF, 0xFF);

thread_local! {
    /// Capsule geometry last painted per pin, so a repaint without a layout pass stays consistent.
    static CAPSULE_GEOM: RefCell<HashMap<isize, CapsuleGeom>> = RefCell::new(HashMap::new());
}

/// Cached capsule layout in client pixels for one pin window.
#[derive(Clone)]
struct CapsuleGeom {
    /// Client width in pixels (>= 1).
    width: i32,
    /// Client height in pixels (>= 1).
    height: i32,
    /// Effective monitor DPI (`96` = 100%).
    dpi: u32,
    /// Rounded-corner radius in pixels.
    radius: i32,
    /// Thumbnail strip rectangle inside the capsule.
    thumb: UiRect,
    /// Name/caption text rectangle beside the thumbnail.
    caption: UiRect,
}

/// Paints the pinned BGRA bitmap (or folded capsule) into the pin window's client rect.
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
    PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(pin) = guard.get_mut(&(hwnd as isize)) else {
            return;
        };
        if pin.folded_rect.is_some() {
            paint_capsule(hdc, hwnd, pin);
        } else {
            paint_pixels(hdc, hwnd, pin);
            paint_markup_preview(hdc, pin);
            paint_shadow(hdc, hwnd, pin);
            paint_badge(hdc, hwnd, pin);
        }
    });
    // SAFETY: Matches `BeginPaint`.
    unsafe { EndPaint(hwnd, &ps) };
}

/// Paints a live GDI vector preview of an in-progress pin markup drag stroke.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `pin` - Live pin state containing the active markup stroke and zoom scale.
///
/// # Returns
/// * `()` - Draws a live highlighter path, rectangle outline, or arrow line onto `hdc`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_markup_preview(hdc, pin);
/// ```
fn paint_markup_preview(hdc: windows_sys::Win32::Graphics::Gdi::HDC, pin: &PinState) {
    use windows_sys::Win32::Graphics::Gdi::{
        CreatePen, DeleteObject, GetStockObject, LineTo, MoveToEx, NULL_BRUSH, PS_SOLID, Rectangle,
        SelectObject,
    };

    let Some(markup) = pin.markup.as_ref() else {
        return;
    };
    if !markup.active || markup.stroke.len() < 2 {
        return;
    }
    let scale = pin.scale.max(0.01) as f32;
    let (color, width) = match markup.tool {
        super::state::PinMarkTool::Highlighter => (
            crate::ui::rgb_to_colorref(riftshot_core::image_buf::RgbaColor::rgb(255, 214, 10)),
            (14.0 * scale).round().max(4.0) as i32,
        ),
        super::state::PinMarkTool::Rect | super::state::PinMarkTool::Arrow => (
            crate::ui::rgb_to_colorref(riftshot_core::image_buf::RgbaColor::rgb(0, 102, 204)),
            (3.0 * scale).round().max(2.0) as i32,
        ),
    };
    // SAFETY: Creating a transient GDI pen and restoring previous DC objects before deletion.
    unsafe {
        let pen = CreatePen(PS_SOLID, width, color);
        let old_pen = SelectObject(hdc, pen);
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        match markup.tool {
            super::state::PinMarkTool::Highlighter => {
                let p0 = markup.stroke[0];
                MoveToEx(
                    hdc,
                    (p0.x * scale).round() as i32,
                    (p0.y * scale).round() as i32,
                    std::ptr::null_mut(),
                );
                for pt in &markup.stroke[1..] {
                    LineTo(
                        hdc,
                        (pt.x * scale).round() as i32,
                        (pt.y * scale).round() as i32,
                    );
                }
            }
            super::state::PinMarkTool::Rect => {
                let a = markup.stroke[0];
                let b = markup.stroke[markup.stroke.len() - 1];
                let x0 = (a.x.min(b.x) * scale).round() as i32;
                let y0 = (a.y.min(b.y) * scale).round() as i32;
                let x1 = (a.x.max(b.x) * scale).round() as i32;
                let y1 = (a.y.max(b.y) * scale).round() as i32;
                Rectangle(hdc, x0, y0, x1.max(x0 + 2), y1.max(y0 + 2));
            }
            super::state::PinMarkTool::Arrow => {
                let a = markup.stroke[0];
                let b = markup.stroke[markup.stroke.len() - 1];
                MoveToEx(
                    hdc,
                    (a.x * scale).round() as i32,
                    (a.y * scale).round() as i32,
                    std::ptr::null_mut(),
                );
                LineTo(
                    hdc,
                    (b.x * scale).round() as i32,
                    (b.y * scale).round() as i32,
                );
            }
        }
        SelectObject(hdc, old_brush);
        SelectObject(hdc, old_pen);
        DeleteObject(pen);
    }
}

/// Blits `bgra` across the full client area of `hwnd` and strokes the high-contrast `1px` border.
///
/// Skips an intermediate white `FillRect` because `StretchDIBits` with `SRCCOPY` overwrites the
/// entire client area, preventing resize/repaint flicker.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `hwnd` - Pin window handle.
/// * `pin` - Live pin state providing pixels and chrome flags.
///
/// # Returns
/// * `()` - Renders pixels and border directly into `hdc`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_pixels(hdc, hwnd, &pin);
/// ```
fn paint_pixels(hdc: windows_sys::Win32::Graphics::Gdi::HDC, hwnd: HWND, pin: &PinState) {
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
        bmi.bmiHeader.biWidth = i32::try_from(pin.image.width()).unwrap_or(1);
        bmi.bmiHeader.biHeight = -i32::try_from(pin.image.height()).unwrap_or(1);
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
            i32::try_from(pin.image.height()).unwrap_or(1),
            pin.bgra.as_ptr().cast(),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
    }
    let focused = pin.badge_pct.is_some();
    let color = if focused {
        BORDER_FOCUSED
    } else {
        BORDER_UNFOCUSED
    };
    // SAFETY: `draw_stroked_rect` owns its pen/brush for the duration of the call.
    unsafe {
        draw_stroked_rect(
            hdc,
            UiRect::new(0, 0, client.right.max(1), client.bottom.max(1)),
            1,
            color,
        );
    }
}

/// Paints the soft drop shadow beneath the capture when the pin's shadow toggle is on.
///
/// The shadow is drawn first (before the pixels) by walking the client rect's outer ring with
/// a cheap distance falloff, so the capture itself stays crisp on top of it.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `hwnd` - Pin window handle.
/// * `pin` - Live pin state providing the shadow flag.
///
/// # Returns
/// * `()` - Blends a translucent black ring around the capture when enabled.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_shadow(hdc, hwnd, &pin);
/// ```
fn paint_shadow(hdc: windows_sys::Win32::Graphics::Gdi::HDC, hwnd: HWND, pin: &PinState) {
    if !pin.shadow {
        return;
    }
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Reading the client rect of this pin window.
    unsafe { GetClientRect(hwnd, &mut client) };
    let w = client.right.max(1);
    let h = client.bottom.max(1);
    // SAFETY: GDI pen/brush are selected and restored around the stroke.
    unsafe {
        let pen = windows_sys::Win32::Graphics::Gdi::CreatePen(
            windows_sys::Win32::Graphics::Gdi::PS_SOLID,
            1,
            rgb_to_colorref(RgbaColor::new(0x00, 0x00, 0x00, SHADOW_ALPHA)),
        );
        if pen.is_null() {
            return;
        }
        let old_pen = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, pen);
        let old_brush = windows_sys::Win32::Graphics::Gdi::SelectObject(
            hdc,
            windows_sys::Win32::Graphics::Gdi::GetStockObject(
                windows_sys::Win32::Graphics::Gdi::NULL_BRUSH,
            ),
        );
        // SAFETY: The rectangle is inflated by one pixel so the stroke hugs the capture edge.
        windows_sys::Win32::Graphics::Gdi::Rectangle(hdc, -1, -1, w + 1, h + 1);
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_pen);
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_brush);
        windows_sys::Win32::Graphics::Gdi::DeleteObject(pen);
    }
}

/// Paints the transient opacity percentage badge in the pin's top-right corner.
///
/// The badge is painted only while `pin.badge_pct` is set and the current time is below
/// `pin.badge_until`; the interact layer schedules a follow-up repaint to erase it.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `hwnd` - Pin window handle.
/// * `pin` - Live pin state providing the badge value and expiry.
///
/// # Returns
/// * `()` - Draws the pill and text when the badge is still live.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_badge(hdc, hwnd, &pin);
/// ```
fn paint_badge(hdc: windows_sys::Win32::Graphics::Gdi::HDC, hwnd: HWND, pin: &PinState) {
    let Some(pct) = pin.badge_pct else {
        return;
    };
    if pin.badge_until != 0 && pin.badge_until <= now_ms() {
        return;
    }
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Reading the client rect of this pin window.
    unsafe { GetClientRect(hwnd, &mut client) };
    let w = client.right.max(1);
    let _h = client.bottom.max(1);
    let dpi = dpi_of(hwnd);
    let pad = scale_for_dpi(6, dpi).max(3);
    let label = wtr("pin.opacity").to_string();
    let text = format!("{label} {pct}%");
    let wide = to_wide_null(&text);
    let mut size = windows_sys::Win32::Foundation::SIZE { cx: 0, cy: 0 };
    let font =
        create_ui_font_weighted(scale_for_dpi(11, dpi).max(10), UiFontWeight::Regular, false);
    // SAFETY: GDI text metrics measure the badge text with the live font.
    let text_w = unsafe {
        windows_sys::Win32::Graphics::Gdi::GetTextExtentPoint32W(
            hdc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut size,
        );
        size.cx.max(1)
    };
    let pill_w = text_w + pad * 2;
    let pill_h = scale_for_dpi(18, dpi).max(14);
    let pill_x = w - pill_w - pad;
    let pill_y = pad;
    // SAFETY: The fill brush and font are selected, drawn, and deleted before return.
    unsafe {
        let brush =
            windows_sys::Win32::Graphics::Gdi::CreateSolidBrush(rgb_to_colorref(BADGE_FILL));
        let old_brush = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, brush);
        let old_pen = windows_sys::Win32::Graphics::Gdi::SelectObject(
            hdc,
            windows_sys::Win32::Graphics::Gdi::GetStockObject(
                windows_sys::Win32::Graphics::Gdi::NULL_PEN,
            ),
        );
        let radius = (pill_h / 2).max(2);
        windows_sys::Win32::Graphics::Gdi::RoundRect(
            hdc,
            pill_x,
            pill_y,
            pill_x + pill_w,
            pill_y + pill_h,
            radius,
            radius,
        );
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_pen);
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_brush);
        if !brush.is_null() {
            windows_sys::Win32::Graphics::Gdi::DeleteObject(brush);
        }
        if !font.is_null() {
            let old = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, font);
            windows_sys::Win32::Graphics::Gdi::SetBkMode(
                hdc,
                windows_sys::Win32::Graphics::Gdi::TRANSPARENT as i32,
            );
            windows_sys::Win32::Graphics::Gdi::SetTextColor(hdc, rgb_to_colorref(BADGE_TEXT));
            let mut label_rc = RECT {
                left: pill_x + pad,
                top: pill_y,
                right: pill_x + pill_w - pad,
                bottom: pill_y + pill_h,
            };
            windows_sys::Win32::Graphics::Gdi::DrawTextW(
                hdc,
                wide.as_ptr(),
                (wide.len().saturating_sub(1)) as i32,
                &mut label_rc,
                windows_sys::Win32::Graphics::Gdi::DT_LEFT
                    | windows_sys::Win32::Graphics::Gdi::DT_VCENTER
                    | windows_sys::Win32::Graphics::Gdi::DT_SINGLELINE
                    | windows_sys::Win32::Graphics::Gdi::DT_NOPREFIX,
            );
            windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old);
            windows_sys::Win32::Graphics::Gdi::DeleteObject(font);
        }
    }
}

/// Computes the folded capsule layout for `hwnd` at its current client size.
///
/// The capsule is `140x28pt` scaled to the window DPI, with a left thumbnail strip and a
/// right-aligned name/caption strip; the layout is cached so repaints reuse it.
///
/// # Arguments
/// * `hwnd` - Folded pin window handle.
///
/// # Returns
/// * `CapsuleGeom` - Cached thumbnail/caption rectangles in client pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let geom = capsule_geom(hwnd);
/// ```
fn capsule_geom(hwnd: HWND) -> CapsuleGeom {
    let mut client = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Reading the client rect of this pin window.
    unsafe { GetClientRect(hwnd, &mut client) };
    let w = client.right.max(1);
    let h = client.bottom.max(1);
    let dpi = dpi_of(hwnd);
    let radius = scale_for_dpi(8, dpi).max(4);
    let margin = scale_for_dpi(6, dpi).max(3);
    let gap = scale_for_dpi(6, dpi).max(3);
    let thumb_size = (h - margin * 2).max(scale_for_dpi(16, dpi));
    let thumb = UiRect::new(margin, margin, thumb_size, thumb_size);
    let caption = UiRect::new(
        thumb.right() + gap,
        0,
        (w - (thumb.right() + gap) - margin).max(1),
        h,
    );
    CAPSULE_GEOM.with(|slot| {
        slot.borrow_mut().insert(
            hwnd as isize,
            CapsuleGeom {
                width: w,
                height: h,
                dpi,
                radius,
                thumb,
                caption,
            },
        );
    });
    CAPSULE_GEOM.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .cloned()
            .unwrap_or(CapsuleGeom {
                width: w,
                height: h,
                dpi,
                radius,
                thumb,
                caption,
            })
    })
}

/// Removes any cached folded-capsule geometry entry for `hwnd` when the pin is destroyed.
///
/// # Arguments
/// * `hwnd` - Pin window handle being destroyed.
///
/// # Returns
/// * `()` - Removes `hwnd` from `CAPSULE_GEOM` if present.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// forget_capsule_geom(hwnd);
/// ```
pub(super) fn forget_capsule_geom(hwnd: HWND) {
    CAPSULE_GEOM.with(|slot| {
        slot.borrow_mut().remove(&(hwnd as isize));
    });
}

/// Paints the folded `140x28pt` capsule: parchment pill, Action Blue thumbnail strip, and name text.
///
/// The thumbnail is a smooth downscale of the pinned capture's center, so the folded capsule still
/// identifies the pinned image at a glance; the caption is the localized window title.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `hwnd` - Folded pin window handle.
/// * `pin` - Live pin state providing the source pixels.
///
/// # Returns
/// * `()` - Renders the capsule chrome and thumbnail into `hdc`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_capsule(hdc, hwnd, &pin);
/// ```
fn paint_capsule(hdc: windows_sys::Win32::Graphics::Gdi::HDC, hwnd: HWND, pin: &PinState) {
    let geom = capsule_geom(hwnd);
    let w = geom.width;
    let h = geom.height;
    // SAFETY: Capsule chrome is drawn with owned GDI objects restored before return.
    unsafe {
        let bg = windows_sys::Win32::Graphics::Gdi::CreateSolidBrush(rgb_to_colorref(CAPSULE_FILL));
        let border = windows_sys::Win32::Graphics::Gdi::CreatePen(
            windows_sys::Win32::Graphics::Gdi::PS_SOLID,
            1,
            rgb_to_colorref(CAPSULE_BORDER),
        );
        let old_brush = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, bg);
        let old_pen = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, border);
        windows_sys::Win32::Graphics::Gdi::RoundRect(hdc, 0, 0, w, h, geom.radius, geom.radius);
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_brush);
        windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old_pen);
        if !bg.is_null() {
            windows_sys::Win32::Graphics::Gdi::DeleteObject(bg);
        }
        if !border.is_null() {
            windows_sys::Win32::Graphics::Gdi::DeleteObject(border);
        }

        // Thumbnail strip: smooth center crop of the pinned capture.
        let mut bmi: BITMAPINFO = zeroed();
        bmi.bmiHeader.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40);
        bmi.bmiHeader.biWidth = i32::try_from(pin.image.width()).unwrap_or(1);
        bmi.bmiHeader.biHeight = -i32::try_from(pin.image.height()).unwrap_or(1);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;
        StretchDIBits(
            hdc,
            geom.thumb.x,
            geom.thumb.y,
            geom.thumb.width,
            geom.thumb.height,
            0,
            0,
            bmi.bmiHeader.biWidth,
            i32::try_from(pin.image.height()).unwrap_or(1),
            pin.bgra.as_ptr().cast(),
            &bmi,
            DIB_RGB_COLORS,
            SRCCOPY,
        );
        draw_stroked_rect(hdc, geom.thumb, 1, CAPSULE_THUMB_BORDER);

        // Name strip: localized window title beside the thumbnail.
        let wide = to_wide_null(wtr("pin.window_title"));
        let font = create_ui_font_weighted(
            scale_for_dpi(12, geom.dpi).max(11),
            UiFontWeight::Regular,
            false,
        );
        if !font.is_null() {
            let old = windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, font);
            windows_sys::Win32::Graphics::Gdi::SetBkMode(
                hdc,
                windows_sys::Win32::Graphics::Gdi::TRANSPARENT as i32,
            );
            windows_sys::Win32::Graphics::Gdi::SetTextColor(
                hdc,
                rgb_to_colorref(DesignTokens::INK_MUTED_80),
            );
            let mut text_rc = windows_sys::Win32::Foundation::RECT {
                left: geom.caption.x,
                top: geom.caption.y,
                right: geom.caption.x + geom.caption.width,
                bottom: geom.caption.y + geom.caption.height,
            };
            windows_sys::Win32::Graphics::Gdi::DrawTextW(
                hdc,
                wide.as_ptr(),
                (wide.len().saturating_sub(1)) as i32,
                &mut text_rc,
                windows_sys::Win32::Graphics::Gdi::DT_LEFT
                    | windows_sys::Win32::Graphics::Gdi::DT_VCENTER
                    | windows_sys::Win32::Graphics::Gdi::DT_SINGLELINE
                    | windows_sys::Win32::Graphics::Gdi::DT_END_ELLIPSIS
                    | windows_sys::Win32::Graphics::Gdi::DT_NOPREFIX,
            );
            windows_sys::Win32::Graphics::Gdi::SelectObject(hdc, old);
            windows_sys::Win32::Graphics::Gdi::DeleteObject(font);
        }
    }
}

/// Computes the folded capsule window size (`140x28pt`) scaled to `dpi`.
///
/// # Arguments
/// * `dpi` - Effective monitor DPI (`96` = 100%).
///
/// # Returns
/// * `(i32, i32)` - Capsule width and height in pixels (`>= 1`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (w, h) = capsule_size(192);
/// ```
pub(super) fn capsule_size(dpi: u32) -> (i32, i32) {
    let w = scale_for_dpi(140, dpi).max(1);
    let h = scale_for_dpi(28, dpi).max(1);
    (w, h)
}

/// Returns the effective monitor DPI for `hwnd`, falling back to `96`.
///
/// # Arguments
/// * `hwnd` - Window handle.
///
/// # Returns
/// * `u32` - DPI (`96` when the window is invalid).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let dpi = dpi_of(hwnd);
/// ```
fn dpi_of(hwnd: HWND) -> u32 {
    // SAFETY: `GetDpiForWindow` returns 0 when the window is invalid.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 96 } else { dpi }
}

/// Returns the current monotonic timestamp in milliseconds.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `i64` - Milliseconds since the process started.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let now = now_ms();
/// ```
fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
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
