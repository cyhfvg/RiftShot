//! Win32 double-buffered `OffscreenDib`, DWM window chrome, mouse-leave tracking, and popover menu.

use std::cell::RefCell;
use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, ClientToScreen, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DeleteDC,
    DeleteObject, DrawTextW, EndPaint, GetMonitorInfoW, HBITMAP, HDC, HFONT, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT, SRCCOPY, SelectObject,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    IDC_ARROW, IDC_HAND, LoadCursorW, MSG, PostMessageW, RegisterClassW, SW_SHOW, SetCursor,
    SetForegroundWindow, ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_PAINT,
    WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

/// Standard Win32 `WM_MOUSELEAVE` window message identifier (`0x02A3`).
pub const WM_MOUSELEAVE_MSG: u32 = 0x02A3;

use super::{AaSurface, DesignRadius, DesignTokens};
use crate::screen::to_wide_null;
use crate::ui::gdi::{UiFontWeight, create_ui_font_weighted, to_win_rect};
use crate::ui::{UiRect, rgb_to_colorref, scale_for_dpi};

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

/// Modal state for the custom macOS-styled popover dropdown menu.
struct PopoverMenuState {
    hwnd: HWND,
    items: Vec<String>,
    selected_idx: usize,
    hovered_idx: Option<usize>,
    chosen_idx: Option<usize>,
    done: bool,
    font: HFONT,
    dpi: u32,
    row_h: i32,
    pad: i32,
}

thread_local! {
    static POPOVER_MENU: RefCell<Option<PopoverMenuState>> = const { RefCell::new(None) };
}

/// Opens a sleek macOS-style floating popover menu anchored at `anchor_client_rect` inside `owner`
/// and returns the newly selected zero-based item index (or `None` if dismissed).
///
/// Replaces legacy Win32 `COMBOBOX` controls with full-pill rows, `#0066cc` Action Blue highlights,
/// `✓` active checkmarks, keyboard navigation (`↑`, `↓`, `Enter`, `Esc`), and click-outside dismiss.
///
/// # Arguments
/// * `owner` - Parent window handle owning the dropdown pill.
/// * `anchor_client_rect` - Clicked dropdown pill rectangle in `owner` client coordinates.
/// * `items` - Ordered option labels to display.
/// * `current_idx` - Currently active zero-based option index.
/// * `dpi` - Effective DPI of `owner`.
///
/// # Returns
/// * `Option<usize>` - Newly selected option index, or `None` if cancelled.
///
/// # Safety
/// * `owner` must be a valid live Win32 `HWND` on the current thread.
///
/// # Errors / Exceptions
/// * None. Returns `None` if `items` is empty or window creation fails.
///
/// # Examples
/// ```ignore
/// if let Some(idx) = unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &["Vertical".into(), "Horizontal".into()], 0, dpi) } { ... }
/// ```
pub unsafe fn show_modern_dropdown_menu(
    owner: HWND,
    anchor_client_rect: UiRect,
    items: &[String],
    current_idx: usize,
    dpi: u32,
) -> Option<usize> {
    if items.is_empty() || owner.is_null() {
        return None;
    }
    // SAFETY: `owner` is live per caller contract.
    let anchor = unsafe { client_rect_to_screen(owner, anchor_client_rect) };

    let class_name = to_wide_null("RiftShotModernPopoverMenuClass");
    // SAFETY: Current module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(popover_menu_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: Valid `WNDCLASSW`.
    unsafe { RegisterClassW(&wc) };

    let pad = scale_for_dpi(6, dpi);
    let row_h = scale_for_dpi(28, dpi);
    let min_w = anchor.width.max(scale_for_dpi(148, dpi));
    let max_chars = items.iter().map(|s| s.chars().count()).max().unwrap_or(8) as i32;
    let est_w = scale_for_dpi(44 + max_chars * 8, dpi);
    let menu_w = min_w.max(est_w);
    let menu_h = pad * 2 + row_h * (items.len() as i32);

    // Clamp inside active monitor work area, flipping above anchor if near bottom edge
    let mut mx = anchor.x;
    let mut my = anchor.bottom() + scale_for_dpi(4, dpi);
    // SAFETY: Querying monitor work area containing the anchor point.
    unsafe {
        let hmon = MonitorFromPoint(
            POINT {
                x: anchor.x,
                y: anchor.y,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let wa = mi.rcWork;
            if mx + menu_w > wa.right - 6 {
                mx = (wa.right - menu_w - 6).max(wa.left + 6);
            }
            if my + menu_h > wa.bottom - 6 {
                my = (anchor.y - menu_h - scale_for_dpi(4, dpi)).max(wa.top + 6);
            }
        }
    }

    let font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let empty = to_wide_null("");
    // SAFETY: Creating topmost popup menu window.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            mx,
            my,
            menu_w,
            menu_h,
            owner,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        if !font.is_null() {
            // SAFETY: Releasing unused font.
            unsafe { DeleteObject(font) };
        }
        return None;
    }

    // SAFETY: Rounding corners via DWM on Windows 11.
    unsafe { apply_modern_window_chrome(hwnd, true, None) };

    let clamped_cur = current_idx.min(items.len() - 1);
    POPOVER_MENU.with(|slot| {
        *slot.borrow_mut() = Some(PopoverMenuState {
            hwnd,
            items: items.to_vec(),
            selected_idx: clamped_cur,
            hovered_idx: Some(clamped_cur),
            chosen_idx: None,
            done: false,
            font,
            dpi,
            row_h,
            pad,
        });
    });

    // SAFETY: Showing and activating popover so `WM_ACTIVATE (WA_INACTIVE)` dismisses cleanly on outside click.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }

    // Local message pump (never invokes `PostQuitMessage`)
    // SAFETY: `MSG` is valid when zero-initialized.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let done = POPOVER_MENU.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done));
        if done {
            break;
        }
        // SAFETY: Standard Win32 message retrieval.
        let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if status <= 0 {
            break;
        }
        // SAFETY: Standard Win32 dispatch.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let (chosen, old_font) = POPOVER_MENU.with(|slot| {
        slot.borrow_mut()
            .take()
            .map_or((None, ptr::null_mut()), |s| (s.chosen_idx, s.font))
    });
    if !old_font.is_null() {
        // SAFETY: Releasing menu font after popup window is destroyed.
        unsafe { DeleteObject(old_font) };
    }
    // SAFETY: Returning foreground focus cleanly to `owner`.
    unsafe {
        SetForegroundWindow(owner);
    }
    chosen
}

/// Closes the active popover menu with optional selected index `choice`.
///
/// # Arguments
/// * `choice` - Selected zero-based item index, or `None` when cancelled.
///
/// # Returns
/// * `()` - Marks popover done and destroys its popup `HWND`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_popover_menu(Some(1));
/// ```
fn close_popover_menu(choice: Option<usize>) {
    let hwnd_opt = POPOVER_MENU.with(|slot| {
        let mut guard = slot.borrow_mut();
        let s = guard.as_mut()?;
        if s.done {
            return None;
        }
        s.chosen_idx = choice;
        s.done = true;
        Some(s.hwnd)
    });
    if let Some(h) = hwnd_opt {
        // SAFETY: Destroying live popup window and waking local message loop.
        unsafe {
            DestroyWindow(h);
            PostMessageW(ptr::null_mut(), WM_NULL, 0, 0);
        }
    }
}

/// Window procedure for the custom macOS-styled popover dropdown menu.
///
/// # Arguments
/// * `hwnd` - Popup menu window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message result code.
///
/// # Safety
/// * Invoked by the Win32 window manager on the UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(popover_menu_wnd_proc);
/// ```
unsafe extern "system" fn popover_menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u16 == WA_INACTIVE as u16 {
                close_popover_menu(None);
            }
            0
        }
        WM_SETCURSOR => {
            // SAFETY: Hand cursor inside menu rows.
            unsafe { set_interactive_cursor(true) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Tracking leave events on live popup.
            unsafe { track_mouse_leave(hwnd) };
            let changed = POPOVER_MENU.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let idx = if my >= s.pad {
                    let r = ((my - s.pad) / s.row_h) as usize;
                    (r < s.items.len()).then_some(r)
                } else {
                    None
                };
                if s.hovered_idx != idx {
                    s.hovered_idx = idx;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover highlight.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = POPOVER_MENU.with(|slot| {
                let mut guard = slot.borrow_mut();
                if let Some(s) = guard.as_mut()
                    && s.hovered_idx.is_some()
                {
                    s.hovered_idx = None;
                    return true;
                }
                false
            });
            if changed {
                // SAFETY: Repainting popup.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let hit = POPOVER_MENU.with(|slot| {
                let guard = slot.borrow();
                let s = guard.as_ref()?;
                if mx < s.pad || my < s.pad {
                    return None;
                }
                let r = ((my - s.pad) / s.row_h) as usize;
                (r < s.items.len()).then_some(r)
            });
            if msg == WM_LBUTTONUP
                && let Some(idx) = hit
            {
                close_popover_menu(Some(idx));
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_ESCAPE {
                close_popover_menu(None);
                return 0;
            }
            if vk == VK_RETURN {
                let cur = POPOVER_MENU.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|s| s.hovered_idx.unwrap_or(s.selected_idx))
                });
                close_popover_menu(cur);
                return 0;
            }
            if vk == VK_UP || vk == VK_DOWN {
                POPOVER_MENU.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut()
                        && !s.items.is_empty()
                    {
                        let cur = s.hovered_idx.unwrap_or(s.selected_idx);
                        let next = if vk == VK_UP {
                            cur.saturating_sub(1)
                        } else {
                            (cur + 1).min(s.items.len() - 1)
                        };
                        s.hovered_idx = Some(next);
                    }
                });
                // SAFETY: Repainting keyboard selection.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                return 0;
            }
            0
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is valid when zero-initialized.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint`.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying popup client rect.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            let snap = POPOVER_MENU.with(|slot| {
                slot.borrow().as_ref().map(|s| {
                    (
                        s.items.clone(),
                        s.selected_idx,
                        s.hovered_idx,
                        s.font,
                        s.dpi,
                        s.row_h,
                        s.pad,
                    )
                })
            });
            if let Some((items, selected_idx, hovered_idx, font, dpi, row_h, pad)) = snap {
                // SAFETY: Painting into offscreen 32bpp DIB and blitting atomically.
                if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
                    {
                        let mut surf = dib.surface();
                        surf.clear(DesignTokens::CANVAS);
                        surf.draw_rounded_rect(
                            UiRect::new(0, 0, cw, ch),
                            scale_for_dpi(DesignRadius::MD, dpi) as f32,
                            DesignTokens::CANVAS,
                            Some((DesignTokens::HAIRLINE, 1.0)),
                        );

                        let check_w = scale_for_dpi(22, dpi);
                        for (idx, _) in items.iter().enumerate() {
                            let row_rc = UiRect::new(
                                pad,
                                pad + (idx as i32) * row_h,
                                (cw - pad * 2).max(1),
                                row_h,
                            );
                            let is_hov = hovered_idx == Some(idx);
                            if is_hov {
                                surf.draw_rounded_rect(
                                    row_rc,
                                    DesignRadius::pill_radius(row_rc.height),
                                    DesignTokens::PRIMARY,
                                    None,
                                );
                            }
                            if idx == selected_idx {
                                let chk_col = if is_hov {
                                    DesignTokens::ON_PRIMARY
                                } else {
                                    DesignTokens::PRIMARY
                                };
                                surf.draw_checkmark(
                                    UiRect::new(
                                        row_rc.x + scale_for_dpi(3, dpi),
                                        row_rc.y,
                                        check_w,
                                        row_h,
                                    ),
                                    chk_col,
                                );
                            }
                        }
                    }

                    let check_w = scale_for_dpi(26, dpi);
                    for (idx, label) in items.iter().enumerate() {
                        let is_hov = hovered_idx == Some(idx);
                        let fg = if is_hov {
                            DesignTokens::ON_PRIMARY
                        } else {
                            DesignTokens::INK
                        };
                        let text_rc = UiRect::new(
                            pad + check_w,
                            pad + (idx as i32) * row_h,
                            (cw - pad * 2 - check_w - scale_for_dpi(6, dpi)).max(1),
                            row_h,
                        );
                        // SAFETY: Drawing ClearType row label onto `dib.hdc()`.
                        unsafe { draw_left_label(dib.hdc(), text_rc, label, font, fg) };
                    }
                    // SAFETY: Presenting completed DIB frame.
                    unsafe { dib.present(hdc) };
                }
            }
            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_DESTROY => {
            POPOVER_MENU.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.done = true;
                }
            });
            0
        }
        _ => {
            // SAFETY: Default handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
