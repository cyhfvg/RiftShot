//! Win32 double-buffered `OffscreenDib`, DWM window chrome, mouse-leave tracking, and popover menu.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, ClientToScreen, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, HBITMAP, HDC, HFONT, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{IDC_ARROW, IDC_HAND, LoadCursorW, SetCursor};

/// Standard Win32 `WM_MOUSELEAVE` window message identifier (`0x02A3`).
pub const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

pub use super::popover::show_modern_dropdown_menu;
use super::{AaSurface, DesignTokens};
use crate::screen::to_wide_null;
use crate::ui::gdi::to_win_rect;
use crate::ui::{UiRect, rgb_to_colorref};

/// RAII 32bpp top-down DIB backbuffer exposing both Rust pixel access and Win32 GDI `HDC` text drawing.
#[derive(Debug)]
pub struct OffscreenDib {
    width: i32,
    height: i32,
    mem_dc: HDC,
    bmp: HBITMAP,
    old_bmp: *mut c_void,
    bits_ptr: *mut u8,
    byte_len: usize,
}

impl OffscreenDib {
    /// Allocates a top-down 32bpp DIB backbuffer compatible with `target_hdc`.
    ///
    /// # Arguments
    /// * `target_hdc` - Destination paint `HDC`.
    /// * `width` - Surface width in pixels (`>= 1`).
    /// * `height` - Surface height in pixels (`>= 1`).
    ///
    /// # Returns
    /// * `Option<Self>` - Ready offscreen buffer, or `None` on GDI allocation failure.
    ///
    /// # Safety
    /// * `target_hdc` must be a valid live GDI device context.
    ///
    /// # Errors / Exceptions
    /// * None. Cleans up partial handles on failure.
    ///
    /// # Examples
    /// ```ignore
    /// let mut dib = unsafe { OffscreenDib::create(hdc, cw, ch) }?;
    /// ```
    pub unsafe fn create(target_hdc: HDC, width: i32, height: i32) -> Option<Self> {
        let w = width.max(1);
        let h = height.max(1);
        let byte_len = (w as usize).checked_mul(h as usize)?.checked_mul(4)?;
        // SAFETY: Caller guarantees `target_hdc` is valid.
        let mem_dc = unsafe { CreateCompatibleDC(target_hdc) };
        if mem_dc.is_null() {
            return None;
        }
        // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h;
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut raw_bits: *mut c_void = ptr::null_mut();
        // SAFETY: Creating top-down 32bpp DIB section on `mem_dc`.
        let bmp = unsafe {
            CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut raw_bits,
                ptr::null_mut(),
                0,
            )
        };
        if bmp.is_null() || raw_bits.is_null() {
            // SAFETY: Clean up `mem_dc` on failure.
            unsafe {
                if !bmp.is_null() {
                    DeleteObject(bmp);
                }
                DeleteDC(mem_dc);
            }
            return None;
        }
        // SAFETY: Selecting `bmp` into `mem_dc`; restored in `Drop`.
        let old_bmp = unsafe { SelectObject(mem_dc, bmp) };
        Some(Self {
            width: w,
            height: h,
            mem_dc,
            bmp,
            old_bmp,
            bits_ptr: raw_bits.cast::<u8>(),
            byte_len,
        })
    }

    /// Returns the offscreen memory `HDC` for GDI `DrawTextW` / `StretchDIBits` operations.
    ///
    /// # Arguments
    /// * `&self` - Offscreen buffer reference.
    ///
    /// # Returns
    /// * `HDC` - Live memory device context.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let dc = dib.hdc();
    /// ```
    #[must_use]
    pub const fn hdc(&self) -> HDC {
        self.mem_dc
    }

    /// Borrows the raw top-down 32bpp BGRA pixel buffer mutably.
    ///
    /// # Arguments
    /// * `&mut self` - Exclusive mutable offscreen buffer.
    ///
    /// # Returns
    /// * `&mut [u8]` - Mutable byte slice of `width * height * 4` BGRA8 bytes.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let pixels = dib.pixels_mut();
    /// ```
    pub fn pixels_mut(&mut self) -> &mut [u8] {
        // SAFETY: `bits_ptr` points to `byte_len` owned bytes and `&mut self` guarantees exclusive access.
        unsafe { std::slice::from_raw_parts_mut(self.bits_ptr, self.byte_len) }
    }

    /// Borrows the surface as an anti-aliased [`AaSurface`] for rounded card/pill/shadow drawing.
    ///
    /// # Arguments
    /// * `&mut self` - Exclusive mutable offscreen buffer.
    ///
    /// # Returns
    /// * [`AaSurface`] - Anti-aliased surface view over the DIB pixel buffer.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// dib.surface().clear(DesignTokens::CANVAS_PARCHMENT);
    /// ```
    pub fn surface(&mut self) -> AaSurface<'_> {
        // SAFETY: `bits_ptr` points to `byte_len` owned bytes and `&mut self` guarantees exclusive access.
        let slice = unsafe { std::slice::from_raw_parts_mut(self.bits_ptr, self.byte_len) };
        AaSurface {
            width: self.width,
            height: self.height,
            bgra: slice,
        }
    }

    /// Blits the completed offscreen frame to `target_hdc` at `(0, 0)`.
    ///
    /// # Arguments
    /// * `&self` - Completed offscreen buffer.
    /// * `target_hdc` - Destination paint `HDC`.
    ///
    /// # Returns
    /// * `()` - Copies frame via `BitBlt`.
    ///
    /// # Safety
    /// * `target_hdc` must be a valid live GDI device context.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// unsafe { dib.present(hdc) };
    /// ```
    pub unsafe fn present(&self, target_hdc: HDC) {
        // SAFETY: Both `target_hdc` and `self.mem_dc` are valid live DCs.
        unsafe {
            BitBlt(
                target_hdc,
                0,
                0,
                self.width,
                self.height,
                self.mem_dc,
                0,
                0,
                SRCCOPY,
            );
        }
    }

    /// Blits one axis-aligned rectangle of the offscreen frame to the same place on `target_hdc`.
    ///
    /// Empty rectangles are skipped. Use this for editor chrome that must not be copied through a
    /// complex clip region (the canvas child punches a hole in the parent update region).
    ///
    /// # Arguments
    /// * `&self` - Completed offscreen buffer.
    /// * `target_hdc` - Destination paint `HDC`.
    /// * `rect` - Source and destination rectangle in client pixels.
    ///
    /// # Returns
    /// * `()` - Copies `rect` via `BitBlt`, or does nothing when `rect` is empty.
    ///
    /// # Safety
    /// * `target_hdc` must be a valid live GDI device context.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// unsafe { dib.present_rect(hdc, top_bar) };
    /// ```
    pub unsafe fn present_rect(&self, target_hdc: HDC, rect: UiRect) {
        if rect.width <= 0 || rect.height <= 0 {
            return;
        }
        // SAFETY: Both DCs are live. `rect` is clipped by the destination window.
        unsafe {
            BitBlt(
                target_hdc,
                rect.x,
                rect.y,
                rect.width,
                rect.height,
                self.mem_dc,
                rect.x,
                rect.y,
                SRCCOPY,
            );
        }
    }
}

impl Drop for OffscreenDib {
    /// Restores the original GDI bitmap selection and releases the offscreen DIB section and memory DC.
    ///
    /// # Arguments
    /// * `&mut self` - Offscreen DIB instance being dropped.
    ///
    /// # Returns
    /// * `()` - Deterministically frees GDI handles.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// drop(dib);
    /// ```
    fn drop(&mut self) {
        // SAFETY: Restoring original bitmap selection before deleting DIB section and memory DC.
        unsafe {
            SelectObject(self.mem_dc, self.old_bmp);
            DeleteObject(self.bmp);
            DeleteDC(self.mem_dc);
        }
    }
}

/// Draws single-line left-aligned `ClearType` text inside `rect` with end-ellipsis truncation.
///
/// # Arguments
/// * `hdc` - Active GDI device context.
/// * `rect` - Target text box.
/// * `text` - UTF-8 string to draw.
/// * `font` - `HFONT` handle.
/// * `color` - Foreground text color.
///
/// # Returns
/// * `()` - Renders text onto `hdc`.
///
/// # Safety
/// * `hdc` and `font` must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { draw_left_label(hdc, rc, "Direction", font, DesignTokens::INK) };
/// ```
pub unsafe fn draw_left_label(hdc: HDC, rect: UiRect, text: &str, font: HFONT, color: RgbaColor) {
    const DT_END_ELLIPSIS_FLAG: u32 = 0x0000_8000;
    let wide = to_wide_null(text);
    let mut rc = to_win_rect(rect);
    // SAFETY: Caller guarantees valid `hdc` and `font`.
    unsafe {
        let old = if !font.is_null() {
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
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS_FLAG,
        );
        if !old.is_null() {
            SelectObject(hdc, old);
        }
    }
}

/// Applies theme-independent light Win32 DWM chrome (forced non-dark titlebar, Windows 11 rounded corners,
/// light caption/text/border colors) to `hwnd` so window frames never follow Windows Dark Mode or accent colors.
///
/// Forces `DWMWA_USE_IMMERSIVE_DARK_MODE` (`20`, with Windows 10 `19` fallback) to `FALSE` across Windows 10
/// and Windows 11, and sets `DWMWA_WINDOW_CORNER_PREFERENCE` (`33`), `DWMWA_BORDER_COLOR` (`34`),
/// `DWMWA_CAPTION_COLOR` (`35`), and `DWMWA_TEXT_COLOR` (`36`) on Windows 11 (safely no-oping on Windows 10).
///
/// # Arguments
/// * `hwnd` - Target window handle.
/// * `small_corners` - `true` for popup menus (`DWMWCP_ROUNDSMALL = 3`), `false` for windows (`DWMWCP_ROUND = 2`).
/// * `caption_color` - Optional light titlebar caption `RgbaColor` (`DWMWA_CAPTION_COLOR = 35`).
///
/// # Returns
/// * `()` - Configures theme-independent light DWM window chrome.
///
/// # Safety
/// * `hwnd` must be null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS_PARCHMENT)) };
/// ```
pub unsafe fn apply_modern_window_chrome(
    hwnd: HWND,
    small_corners: bool,
    caption_color: Option<RgbaColor>,
) {
    if hwnd.is_null() {
        return;
    }
    const DWMWA_USE_IMMERSIVE_DARK_MODE_PRE_20H1: u32 = 19;
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    const DWMWA_TEXT_COLOR: u32 = 36;

    let use_dark_mode: i32 = 0; // FALSE: always force light titlebar chrome regardless of Windows theme
    let pref: u32 = if small_corners { 3 } else { 2 };
    // SAFETY: Passing valid `i32`/`u32` attribute buffers to `DwmSetWindowAttribute`.
    unsafe {
        if DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            ptr::from_ref(&use_dark_mode).cast(),
            size_of::<i32>() as u32,
        ) < 0
        {
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE_PRE_20H1,
                ptr::from_ref(&use_dark_mode).cast(),
                size_of::<i32>() as u32,
            );
        }
        let _ = DwmSetWindowAttribute(
            hwnd,
            DWMWA_WINDOW_CORNER_PREFERENCE,
            ptr::from_ref(&pref).cast(),
            size_of::<u32>() as u32,
        );
        if let Some(cap) = caption_color {
            let cap_cref: u32 = rgb_to_colorref(cap);
            let txt_cref: u32 = rgb_to_colorref(DesignTokens::INK);
            let border_cref: u32 = rgb_to_colorref(DesignTokens::HAIRLINE);
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_CAPTION_COLOR,
                ptr::from_ref(&cap_cref).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_TEXT_COLOR,
                ptr::from_ref(&txt_cref).cast(),
                size_of::<u32>() as u32,
            );
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_BORDER_COLOR,
                ptr::from_ref(&border_cref).cast(),
                size_of::<u32>() as u32,
            );
        }
    }
}

/// Arms `WM_MOUSELEAVE` notification on `hwnd` so hover highlights clear reliably when pointer exits.
///
/// # Arguments
/// * `hwnd` - Window handle tracking pointer movement.
///
/// # Returns
/// * `()` - Registers `TME_LEAVE`.
///
/// # Safety
/// * `hwnd` must be a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { track_mouse_leave(hwnd) };
/// ```
pub unsafe fn track_mouse_leave(hwnd: HWND) {
    let mut tme = TRACKMOUSEEVENT {
        cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
        dwFlags: TME_LEAVE,
        hwndTrack: hwnd,
        dwHoverTime: 0,
    };
    // SAFETY: Valid `TRACKMOUSEEVENT` descriptor for live `hwnd`.
    let _ = unsafe { TrackMouseEvent(&mut tme) };
}

/// Sets the Win32 mouse cursor to a pointing hand (`IDC_HAND`) when `hand == true`, or standard arrow.
///
/// # Arguments
/// * `hand` - `true` when hovering an interactive pill/link/dropdown.
///
/// # Returns
/// * `()` - Updates active cursor.
///
/// # Safety
/// * Safe to call inside `WM_MOUSEMOVE` or `WM_SETCURSOR` on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { set_interactive_cursor(true) };
/// ```
pub unsafe fn set_interactive_cursor(hand: bool) {
    let id = if hand { IDC_HAND } else { IDC_ARROW };
    // SAFETY: Loading standard system cursor.
    unsafe {
        SetCursor(LoadCursorW(ptr::null_mut(), id));
    }
}

pub use super::frame::{border_grip_code, border_resize_hit, set_resize_cursor};

/// Converts a client-space [`UiRect`] inside `hwnd` into screen coordinates.
///
/// # Arguments
/// * `hwnd` - Owner window handle.
/// * `client_rect` - Rectangle in `hwnd` client coordinates.
///
/// # Returns
/// * [`UiRect`] - Rectangle in virtual screen coordinates.
///
/// # Safety
/// * `hwnd` must be a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let screen_rc = unsafe { client_rect_to_screen(hwnd, pill_rc) };
/// ```
pub unsafe fn client_rect_to_screen(hwnd: HWND, client_rect: UiRect) -> UiRect {
    let mut pt = POINT {
        x: client_rect.x,
        y: client_rect.y,
    };
    // SAFETY: Caller guarantees `hwnd` is live.
    unsafe { ClientToScreen(hwnd, &mut pt) };
    UiRect::new(pt.x, pt.y, client_rect.width, client_rect.height)
}
