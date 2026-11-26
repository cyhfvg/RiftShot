//! Native Win32 GDI drawing primitives, color chooser, system-font CJK text rasterizer, and message dialogs.

pub use super::text_prompt::prompt_text_dialog;
pub use super::text_raster::rasterize_text_gdi;

use std::cell::RefCell;
use std::mem::size_of;
use std::ptr;

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS, CreateFontW, CreatePen, CreateSolidBrush,
    DEFAULT_CHARSET, DEFAULT_PITCH, DT_CENTER, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER,
    DeleteObject, DrawTextW, FF_MODERN, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect,
    GetMonitorInfoW, GetStockObject, HDC, HFONT, MONITOR_DEFAULTTONEAREST, MONITORINFO,
    MonitorFromPoint, NULL_BRUSH, OUT_DEFAULT_PRECIS, PS_SOLID, RoundRect, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::Dialogs::{
    CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
};
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetCursorPos, GetWindowTextLengthW, GetWindowTextW, MB_ICONERROR, MB_ICONINFORMATION, MB_OK,
    MessageBoxW, SWP_NOZORDER, SendMessageW, SetWindowPos, WM_SETFONT,
};

use super::{UiRect, colorref_to_rgb, rgb_to_colorref};
use crate::screen::{WINDOWS_BASE_DPI, to_wide_null};
use crate::state::wtr;

/// Preset 16 custom colors displayed in Win32 `ChooseColorW` dialogs (in `0x00BBGGRR` order).
const DEFAULT_CUSTOM_COLORS: [u32; 16] = [
    rgb_to_colorref(RgbaColor::rgb(235, 55, 50)),   // Red
    rgb_to_colorref(RgbaColor::rgb(249, 115, 22)),  // Orange
    rgb_to_colorref(RgbaColor::rgb(250, 204, 21)),  // Yellow
    rgb_to_colorref(RgbaColor::rgb(34, 197, 94)),   // Green
    rgb_to_colorref(RgbaColor::rgb(6, 182, 212)),   // Cyan
    rgb_to_colorref(RgbaColor::rgb(37, 99, 235)),   // Blue
    rgb_to_colorref(RgbaColor::rgb(147, 51, 234)),  // Purple
    rgb_to_colorref(RgbaColor::rgb(236, 72, 153)),  // Pink
    rgb_to_colorref(RgbaColor::rgb(255, 255, 255)), // White
    rgb_to_colorref(RgbaColor::rgb(226, 232, 240)), // Slate 200
    rgb_to_colorref(RgbaColor::rgb(148, 163, 184)), // Slate 400
    rgb_to_colorref(RgbaColor::rgb(71, 85, 105)),   // Slate 600
    rgb_to_colorref(RgbaColor::rgb(32, 34, 37)),    // Dark Gray
    rgb_to_colorref(RgbaColor::rgb(15, 23, 42)),    // Slate 900
    rgb_to_colorref(RgbaColor::rgb(0, 0, 0)),       // Black
    rgb_to_colorref(RgbaColor::rgb(255, 252, 230)), // Warm Note
];

thread_local! {
    static CUSTOM_COLORS: RefCell<[u32; 16]> = const { RefCell::new(DEFAULT_CUSTOM_COLORS) };
}

/// Queries the effective DPI for `hwnd`, safely falling back to `96` if unavailable.
///
/// # Arguments
/// * `hwnd` - Live Win32 window handle (may be null).
///
/// # Returns
/// * `u32` - Effective DPI (`>= 96` in normal configurations).
///
/// # Safety
/// * `hwnd` must be null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None. Falls back to [`WINDOWS_BASE_DPI`].
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a live window handle.
/// let dpi = unsafe { get_window_dpi(hwnd) };
/// ```
pub unsafe fn get_window_dpi(hwnd: HWND) -> u32 {
    if hwnd.is_null() {
        return WINDOWS_BASE_DPI;
    }
    // SAFETY: Caller guarantees `hwnd` is a valid live window handle.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { WINDOWS_BASE_DPI } else { dpi }
}

/// Creates a crisp `ClearType` Win32 `HFONT` (`Segoe UI` or `Consolas`) sized in pixels.
///
/// Caller owns the returned `HFONT` and must destroy it with `DeleteObject` when done.
///
/// # Arguments
/// * `height_px` - Positive character pixel height (negated for `CreateFontW`).
/// * `bold` - `true` for semibold/bold weight, `false` for regular weight.
/// * `monospace` - `true` for `Consolas`, `false` for `Segoe UI`.
///
/// # Returns
/// * `HFONT` - Allocated Win32 font handle (may be null if GDI fails).
///
/// # Errors / Exceptions
/// * None. Returns null handle on GDI exhaustion.
///
/// # Examples
/// ```ignore
/// let font = create_ui_font(15, false, false);
/// ```
#[must_use]
pub fn create_ui_font(height_px: i32, bold: bool, monospace: bool) -> HFONT {
    let face = to_wide_null(if monospace { "Consolas" } else { "Segoe UI" });
    let weight = if bold { FW_SEMIBOLD } else { FW_NORMAL } as i32;
    let pitch_and_family = (DEFAULT_PITCH | if monospace { FF_MODERN } else { FF_SWISS }) as u32;
    // SAFETY: `face` is NUL-terminated UTF-16 and all font parameters are valid GDI constants.
    unsafe {
        CreateFontW(
            -height_px.max(8),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            pitch_and_family,
            face.as_ptr(),
        )
    }
}

/// Applies `font` to a Win32 child control via `WM_SETFONT`.
///
/// # Arguments
/// * `hwnd` - Child control window handle.
/// * `font` - Live `HFONT` owned by the parent window.
///
/// # Returns
/// * `()` - Sends `WM_SETFONT` synchronously.
///
/// # Safety
/// * `hwnd` must be a valid live Win32 control handle and `font` must outlive the control.
///
/// # Errors / Exceptions
/// * None. No-op when either handle is null.
///
/// # Examples
/// ```ignore
/// // SAFETY: Both `btn` and `font` are live handles on the UI thread.
/// unsafe { apply_control_font(btn, font) };
/// ```
pub unsafe fn apply_control_font(hwnd: HWND, font: HFONT) {
    if !hwnd.is_null() && !font.is_null() {
        // SAFETY: Caller guarantees `hwnd` and `font` are valid live handles.
        unsafe { SendMessageW(hwnd, WM_SETFONT, font as usize, 1) };
    }
}

/// Converts a [`UiRect`] into a Win32 [`RECT`].
///
/// # Arguments
/// * `r` - Source integer rectangle.
///
/// # Returns
/// * `RECT` - Equivalent Win32 rectangle.
///
/// # Errors / Exceptions
/// * None. Infallible conversion.
///
/// # Examples
/// ```ignore
/// let rc = to_win_rect(UiRect::new(0, 0, 100, 50));
/// ```
#[must_use]
pub const fn to_win_rect(r: UiRect) -> RECT {
    RECT {
        left: r.x,
        top: r.y,
        right: r.right(),
        bottom: r.bottom(),
    }
}

/// Fills `rect` on `hdc` with a solid color and releases the temporary GDI brush deterministically.
///
/// # Arguments
/// * `hdc` - Active target GDI device context.
/// * `rect` - Destination rectangle.
/// * `color` - Solid fill color.
///
/// # Returns
/// * `()` - Draws onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI device context.
///
/// # Errors / Exceptions
/// * None. No-op if brush creation fails.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is an active paint DC.
/// unsafe { fill_solid_rect(hdc, UiRect::new(0, 0, 20, 20), RgbaColor::white()) };
/// ```
pub unsafe fn fill_solid_rect(hdc: HDC, rect: UiRect, color: RgbaColor) {
    // SAFETY: `CreateSolidBrush` has no preconditions; paired with `DeleteObject`.
    let brush = unsafe { CreateSolidBrush(rgb_to_colorref(color)) };
    if brush.is_null() {
        return;
    }
    let rc = to_win_rect(rect);
    // SAFETY: `hdc` is valid per caller contract and `brush` is non-null.
    unsafe {
        FillRect(hdc, &rc, brush);
        DeleteObject(brush);
    }
}

/// Draws a filled rounded rectangle with a crisp border onto `hdc`.
///
/// # Arguments
/// * `hdc` - Active GDI device context.
/// * `rect` - Panel bounding rectangle.
/// * `radius` - Corner rounding radius in pixels.
/// * `fill` - Interior fill color.
/// * `border` - 1px border stroke color.
///
/// # Returns
/// * `()` - Draws onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI device context.
///
/// # Errors / Exceptions
/// * None. Cleans up temporary pen and brush before returning.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is an active offscreen DC.
/// unsafe { draw_rounded_panel(hdc, rect, 8, fill, border) };
/// ```
pub unsafe fn draw_rounded_panel(
    hdc: HDC,
    rect: UiRect,
    radius: i32,
    fill: RgbaColor,
    border: RgbaColor,
) {
    // SAFETY: Valid GDI pen and brush creation, restored and deleted before return.
    unsafe {
        let pen = CreatePen(PS_SOLID, 1, rgb_to_colorref(border));
        let brush = CreateSolidBrush(rgb_to_colorref(fill));
        let old_pen = SelectObject(hdc, pen);
        let old_brush = SelectObject(hdc, brush);
        let diam = radius.max(0) * 2;
        RoundRect(hdc, rect.x, rect.y, rect.right(), rect.bottom(), diam, diam);
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        if !pen.is_null() {
            DeleteObject(pen);
        }
        if !brush.is_null() {
            DeleteObject(brush);
        }
    }
}

/// Draws a hollow stroked rectangle outline with thickness `stroke_px` onto `hdc`.
///
/// # Arguments
/// * `hdc` - Active GDI device context.
/// * `rect` - Outline bounds.
/// * `stroke_px` - Border thickness in pixels (`>= 1`).
/// * `color` - Border color.
///
/// # Returns
/// * `()` - Draws onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI device context.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is an active offscreen DC.
/// unsafe { draw_stroked_rect(hdc, sel_rect, 2, RgbaColor::rgb(41, 184, 255)) };
/// ```
pub unsafe fn draw_stroked_rect(hdc: HDC, rect: UiRect, stroke_px: i32, color: RgbaColor) {
    // SAFETY: Valid GDI pen and stock `NULL_BRUSH`, restored and deleted cleanly.
    unsafe {
        let pen = CreatePen(PS_SOLID, stroke_px.max(1), rgb_to_colorref(color));
        let old_pen = SelectObject(hdc, pen);
        let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
        windows_sys::Win32::Graphics::Gdi::Rectangle(
            hdc,
            rect.x,
            rect.y,
            rect.right(),
            rect.bottom(),
        );
        SelectObject(hdc, old_pen);
        SelectObject(hdc, old_brush);
        if !pen.is_null() {
            DeleteObject(pen);
        }
    }
}

/// Draws single-line centered text inside `rect` with transparent background mode.
///
/// # Arguments
/// * `hdc` - Active GDI device context.
/// * `rect` - Target text box.
/// * `text` - UTF-8 label string.
/// * `font` - Optional `HFONT` (if null, keeps currently selected font).
/// * `color` - Foreground text color.
///
/// # Returns
/// * `()` - Renders text onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI DC; `font` must be null or a valid live `HFONT`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` and `font` are live GDI handles.
/// unsafe { draw_centered_label(hdc, btn_rect, "Edit", font, RgbaColor::white()) };
/// ```
pub unsafe fn draw_centered_label(
    hdc: HDC,
    rect: UiRect,
    text: &str,
    font: HFONT,
    color: RgbaColor,
) {
    let wide = to_wide_null(text);
    let mut rc = to_win_rect(rect);
    // SAFETY: Caller guarantees valid `hdc` and `font`; `wide` has length `>= 1`.
    unsafe {
        let old_font = if !font.is_null() {
            SelectObject(hdc, font)
        } else {
            ptr::null_mut()
        };
        SetBkMode(hdc, TRANSPARENT as i32);
        SetTextColor(hdc, rgb_to_colorref(color));
        DrawTextW(
            hdc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut rc,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
        );
        if !old_font.is_null() {
            SelectObject(hdc, old_font);
        }
    }
}

/// Renders a modern rounded owner-drawn Win32 toolbar or action button.
///
/// # Arguments
/// * `hdc` - Device context from `DRAWITEMSTRUCT::hDC` or overlay paint DC.
/// * `rect` - Button bounding box.
/// * `text` - Button label text.
/// * `font` - UI font handle.
/// * `active` - `true` when toggled/primary (vibrant accent blue fill).
/// * `pressed` - `true` while mouse button is held down.
/// * `hovered` - `true` when pointer hovers over the button.
/// * `destructive` - `true` for cancel/delete accent styling on hover/press.
/// * `parent_bg` - Background color behind the rounded corners.
///
/// # Returns
/// * `()` - Paints the complete button surface and label.
///
/// # Safety
/// * `hdc` and `font` must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` and `font` are live paint handles.
/// unsafe { draw_modern_button(hdc, rect, "Arrow", font, true, false, false, false, bg) };
/// ```
#[allow(clippy::too_many_arguments)]
pub unsafe fn draw_modern_button(
    hdc: HDC,
    rect: UiRect,
    text: &str,
    font: HFONT,
    active: bool,
    pressed: bool,
    hovered: bool,
    destructive: bool,
    parent_bg: RgbaColor,
) {
    // SAFETY: Caller guarantees live `hdc` and `font`.
    unsafe {
        fill_solid_rect(hdc, rect, parent_bg);
    }
    let (fill, border, text_color) = if active {
        if pressed {
            (
                RgbaColor::rgb(13, 82, 200),
                RgbaColor::rgb(10, 68, 170),
                RgbaColor::white(),
            )
        } else if hovered {
            (
                RgbaColor::rgb(29, 108, 240),
                RgbaColor::rgb(20, 92, 215),
                RgbaColor::white(),
            )
        } else {
            (
                RgbaColor::rgb(22, 119, 255),
                RgbaColor::rgb(18, 102, 224),
                RgbaColor::white(),
            )
        }
    } else if destructive && (hovered || pressed) {
        if pressed {
            (
                RgbaColor::rgb(254, 202, 202),
                RgbaColor::rgb(239, 68, 68),
                RgbaColor::rgb(185, 28, 28),
            )
        } else {
            (
                RgbaColor::rgb(254, 226, 226),
                RgbaColor::rgb(248, 113, 113),
                RgbaColor::rgb(220, 38, 38),
            )
        }
    } else if pressed {
        (
            RgbaColor::rgb(214, 224, 238),
            RgbaColor::rgb(148, 163, 184),
            RgbaColor::rgb(15, 23, 42),
        )
    } else if hovered {
        (
            RgbaColor::rgb(232, 240, 250),
            RgbaColor::rgb(168, 184, 204),
            RgbaColor::rgb(15, 23, 42),
        )
    } else {
        (
            RgbaColor::rgb(255, 255, 255),
            RgbaColor::rgb(203, 213, 225),
            RgbaColor::rgb(30, 41, 59),
        )
    };

    let inner = rect.inset(1, 1);
    // SAFETY: Caller guarantees live `hdc` and `font`.
    unsafe {
        draw_rounded_panel(hdc, inner, 6, fill, border);
        draw_centered_label(hdc, inner, text, font, text_color);
    }
}

/// Renders an owner-drawn color picker button containing a live color swatch square and label.
///
/// # Arguments
/// * `hdc` - Active paint device context.
/// * `rect` - Button bounding rectangle.
/// * `swatch_color` - Currently chosen RGBA color.
/// * `label` - Optional label displayed beside the swatch (may be empty for swatch-only).
/// * `font` - UI font handle.
/// * `pressed` - `true` while button is pressed.
/// * `parent_bg` - Background color behind rounded corners.
///
/// # Returns
/// * `()` - Paints the color swatch button.
///
/// # Safety
/// * `hdc` and `font` must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` and `font` are live paint handles.
/// unsafe { draw_color_swatch_button(hdc, rect, color, "Color", font, false, bg) };
/// ```
pub unsafe fn draw_color_swatch_button(
    hdc: HDC,
    rect: UiRect,
    swatch_color: RgbaColor,
    label: &str,
    font: HFONT,
    pressed: bool,
    parent_bg: RgbaColor,
) {
    let fill = if pressed {
        RgbaColor::rgb(220, 228, 240)
    } else {
        RgbaColor::rgb(255, 255, 255)
    };
    let border = RgbaColor::rgb(180, 192, 208);
    let inner = rect.inset(1, 1);
    // SAFETY: Caller guarantees valid `hdc` and `font`.
    unsafe {
        fill_solid_rect(hdc, rect, parent_bg);
        draw_rounded_panel(hdc, inner, 6, fill, border);
    }
    let sw_pad = 5;
    let sw_size = (inner.height - sw_pad * 2).max(10);
    let swatch_rect = if label.is_empty() {
        UiRect::new(
            inner.x + (inner.width - (inner.width - sw_pad * 2).max(10)) / 2,
            inner.y + sw_pad,
            (inner.width - sw_pad * 2).max(10),
            sw_size,
        )
    } else {
        UiRect::new(inner.x + sw_pad, inner.y + sw_pad, sw_size, sw_size)
    };
    // SAFETY: Caller guarantees valid `hdc` and `font`.
    unsafe {
        draw_rounded_panel(
            hdc,
            swatch_rect,
            3,
            swatch_color,
            RgbaColor::rgb(100, 116, 139),
        );
        if !label.is_empty() {
            let text_rect = UiRect::new(
                swatch_rect.right() + 4,
                inner.y,
                (inner.right() - swatch_rect.right() - 6).max(1),
                inner.height,
            );
            draw_centered_label(hdc, text_rect, label, font, RgbaColor::rgb(30, 41, 59));
        }
    }
}

/// Draws a light/dark checkerboard pattern inside `rect` to visualize transparent image regions.
///
/// # Arguments
/// * `hdc` - Active paint DC.
/// * `rect` - Area to fill with checkerboard tiles.
/// * `cell_size` - Tile square width/height in pixels (`>= 4`).
///
/// # Returns
/// * `()` - Draws onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI DC.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is an active offscreen DC.
/// unsafe { draw_checkerboard(hdc, preview_rect, 10) };
/// ```
pub unsafe fn draw_checkerboard(hdc: HDC, rect: UiRect, cell_size: i32) {
    let step = cell_size.max(4);
    // SAFETY: Valid brushes paired with `DeleteObject` below.
    unsafe {
        let light = CreateSolidBrush(rgb_to_colorref(RgbaColor::rgb(218, 222, 228)));
        let dark = CreateSolidBrush(rgb_to_colorref(RgbaColor::rgb(184, 190, 198)));
        let mut y = rect.y;
        let mut row = 0;
        while y < rect.bottom() {
            let next_y = (y + step).min(rect.bottom());
            let mut x = rect.x;
            let mut col = 0;
            while x < rect.right() {
                let next_x = (x + step).min(rect.right());
                let rc = RECT {
                    left: x,
                    top: y,
                    right: next_x,
                    bottom: next_y,
                };
                FillRect(hdc, &rc, if (row + col) % 2 == 0 { light } else { dark });
                x = next_x;
                col += 1;
            }
            y = next_y;
            row += 1;
        }
        if !light.is_null() {
            DeleteObject(light);
        }
        if !dark.is_null() {
            DeleteObject(dark);
        }
    }
}

/// Opens the native Win32 color picker dialog (`ChooseColorW`) initialized to `initial`.
///
/// # Arguments
/// * `owner` - Parent window handle (may be null).
/// * `initial` - Preselected RGBA color.
///
/// # Returns
/// * `Option<RgbaColor>` - Newly chosen opaque color, or `None` if cancelled.
///
/// # Safety
/// * `owner` must be null or a valid live Win32 `HWND` on the current thread.
///
/// # Errors / Exceptions
/// * None. Cancellation returns `None`.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is the live editor window handle.
/// if let Some(c) = unsafe { choose_color_dialog(hwnd, current_color) } { ... }
/// ```
pub unsafe fn choose_color_dialog(owner: HWND, initial: RgbaColor) -> Option<RgbaColor> {
    let mut palette = CUSTOM_COLORS.with(|slot| *slot.borrow());
    // SAFETY: `CHOOSECOLORW` is a plain C struct valid when zero-initialized.
    let mut cc: CHOOSECOLORW = unsafe { std::mem::zeroed() };
    cc.lStructSize = size_of::<CHOOSECOLORW>() as u32;
    cc.hwndOwner = owner;
    cc.rgbResult = rgb_to_colorref(initial);
    cc.lpCustColors = palette.as_mut_ptr();
    cc.Flags = CC_RGBINIT | CC_FULLOPEN;

    // SAFETY: `cc` and `palette` remain valid for the synchronous `ChooseColorW` dialog call.
    let accepted = unsafe { ChooseColorW(&mut cc) } != 0;
    CUSTOM_COLORS.with(|slot| *slot.borrow_mut() = palette);
    if accepted {
        Some(colorref_to_rgb(cc.rgbResult))
    } else {
        None
    }
}

/// Reads the current UTF-8 text from any Win32 window or `EDIT` control.
///
/// # Arguments
/// * `hwnd` - Target control window handle.
///
/// # Returns
/// * `String` - Decoded UTF-8 string (empty if control is null or empty).
///
/// # Safety
/// * `hwnd` must be null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None. Invalid UTF-16 surrogates are replaced lossily.
///
/// # Examples
/// ```ignore
/// // SAFETY: `edit_hwnd` is a live `EDIT` child control.
/// let text = unsafe { read_window_text(edit_hwnd) };
/// ```
pub unsafe fn read_window_text(hwnd: HWND) -> String {
    if hwnd.is_null() {
        return String::new();
    }
    // SAFETY: Caller guarantees `hwnd` is valid.
    let len = unsafe { GetWindowTextLengthW(hwnd) };
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 1];
    // SAFETY: `buf` has capacity for `len + 1` UTF-16 code units.
    let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
    if copied <= 0 {
        return String::new();
    }
    String::from_utf16_lossy(&buf[..copied as usize])
}

/// Clamps `(width, height)` to the active cursor monitor's work area and centers `hwnd` inside it.
///
/// Prevents high-DPI or small-screen windows from overflowing past the taskbar or screen edges.
///
/// # Arguments
/// * `hwnd` - Target top-level window handle.
/// * `width` - Desired window width in physical pixels.
/// * `height` - Desired window height in physical pixels.
///
/// # Returns
/// * `()` - Sizes and centers the window within the active monitor work area.
///
/// # Safety
/// * `hwnd` must be a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None. Falls back gracefully if monitor lookup fails.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a newly created top-level window.
/// unsafe { center_window_on_cursor_monitor(hwnd, 980, 640) };
/// ```
pub unsafe fn center_window_on_cursor_monitor(hwnd: HWND, width: i32, height: i32) {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Valid `POINT` output pointer and `MONITORINFO` struct.
    unsafe {
        GetCursorPos(&mut pt);
        let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let wa = mi.rcWork;
            let wa_w = (wa.right - wa.left).max(320);
            let wa_h = (wa.bottom - wa.top).max(240);
            let fit_w = width.min((wa_w - 32).max(320)).max(240);
            let fit_h = height.min((wa_h - 32).max(240)).max(160);
            let x = wa.left + ((wa_w - fit_w) / 2).max(0);
            let y = wa.top + ((wa_h - fit_h) / 2).max(0);
            SetWindowPos(hwnd, ptr::null_mut(), x, y, fit_w, fit_h, SWP_NOZORDER);
        }
    }
}

/// Displays a native Win32 modal error dialog.
///
/// # Arguments
/// * `owner` - Owner window handle (may be null).
/// * `message` - Error message text.
///
/// # Returns
/// * `()` - Blocks until dismissed.
///
/// # Safety
/// * `owner` must be null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None. Infallible UI call.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a valid live window handle on the UI thread.
/// unsafe { show_error_box(hwnd, "Operation failed") };
/// ```
pub unsafe fn show_error_box(owner: HWND, message: &str) {
    let title = to_wide_null(wtr("dialog.error_title"));
    let body = to_wide_null(message);
    // SAFETY: Both UTF-16 slices are NUL-terminated and live across `MessageBoxW`.
    unsafe {
        MessageBoxW(owner, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
    }
}

/// Displays a native Win32 informational dialog.
///
/// # Arguments
/// * `owner` - Owner window handle (may be null).
/// * `title` - Dialog caption.
/// * `message` - Dialog body text.
///
/// # Returns
/// * `()` - Blocks until dismissed.
///
/// # Safety
/// * `owner` must be null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None. Infallible UI call.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a live window handle.
/// unsafe { show_info_box(hwnd, "About RiftShot", "Version 0.1.1") };
/// ```
pub unsafe fn show_info_box(owner: HWND, title: &str, message: &str) {
    let w_title = to_wide_null(title);
    let w_body = to_wide_null(message);
    // SAFETY: Both UTF-16 slices are NUL-terminated and live across `MessageBoxW`.
    unsafe {
        MessageBoxW(
            owner,
            w_body.as_ptr(),
            w_title.as_ptr(),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}
