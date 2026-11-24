//! Interactive Windows rectangular selection overlay state machine and double-buffered Win32 full-desktop overlay window.

use riftshot_core::capture_math::{
    DisplayGeometry, LogicalRect, ResizeHandle, apply_handle_resize, crop_display_rgba,
    hit_test_selection_handle, normalize_drag_rect, nudge_logical_rect, pan_logical_rect,
};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

/// Action requested by the user upon confirming a Windows selection overlay.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WinOverlayAction {
    /// Copy cropped image directly to clipboard.
    Copy,
    /// Open cropped image in the annotation editor window.
    Edit,
    /// Add cropped image directly into the multi-image stitcher queue.
    AddToStitch,
    /// Prompt to save cropped image as PNG/JPEG/WebP.
    Save,
}

/// Active pointer gesture inside [`OverlayState`].
#[derive(Debug, Clone, Copy, PartialEq)]
enum DragMode {
    Idle,
    Creating {
        origin_x: f64,
        origin_y: f64,
    },
    Adjusting {
        handle: ResizeHandle,
        start_x: f64,
        start_y: f64,
        initial: LogicalRect,
    },
}

/// Portable, unit-testable interactive selection state machine shared by the Windows overlay window.
#[derive(Debug, Clone)]
pub struct OverlayState {
    display: DisplayGeometry,
    selection: Option<LogicalRect>,
    drag_mode: DragMode,
    cursor_x: f64,
    cursor_y: f64,
    space_panning: bool,
}

impl OverlayState {
    /// Creates a new [`OverlayState`] bound to a display's logical geometry and DPI scale.
    ///
    /// # Arguments
    /// * `display` - Target monitor or virtual-desktop geometry.
    ///
    /// # Returns
    /// * [`OverlayState`] - Idle overlay controller ready for pointer/keyboard events.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 1.5));
    /// assert!(state.selection().is_none());
    /// ```
    #[must_use]
    pub const fn new(display: DisplayGeometry) -> Self {
        Self {
            display,
            selection: None,
            drag_mode: DragMode::Idle,
            cursor_x: display.origin_x,
            cursor_y: display.origin_y,
            space_panning: false,
        }
    }

    /// Returns the display geometry bound to this overlay state.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * [`DisplayGeometry`] - Associated display geometry.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// assert_eq!(state.display().width, 800.0);
    /// ```
    #[must_use]
    pub const fn display(&self) -> DisplayGeometry {
        self.display
    }

    /// Returns the active logical selection rectangle, if one has been drawn.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * `Option<LogicalRect>` - Active selection rectangle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// assert!(state.selection().is_none());
    /// ```
    #[must_use]
    pub const fn selection(&self) -> Option<LogicalRect> {
        self.selection
    }

    /// Returns the last tracked cursor coordinate in display logical space.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * `(f64, f64)` - Current `(cursor_x, cursor_y)` coordinates.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_move(42.0, 84.0);
    /// assert_eq!(state.cursor(), (42.0, 84.0));
    /// ```
    #[must_use]
    pub const fn cursor(&self) -> (f64, f64) {
        (self.cursor_x, self.cursor_y)
    }

    /// Returns whether a pointer drag (creating, moving, or resizing) is currently active.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * `bool` - `true` while dragging.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// assert!(!state.is_dragging());
    /// state.pointer_down(10.0, 10.0);
    /// assert!(state.is_dragging());
    /// ```
    #[must_use]
    pub const fn is_dragging(&self) -> bool {
        !matches!(self.drag_mode, DragMode::Idle)
    }

    /// Returns whether a non-trivial selection (`width >= 4` and `height >= 4`) currently exists.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * `bool` - `true` when selection is large enough to display the floating action bar.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible check.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_down(10.0, 10.0);
    /// state.pointer_move(50.0, 40.0);
    /// assert!(state.has_valid_selection());
    /// ```
    #[must_use]
    pub fn has_valid_selection(&self) -> bool {
        self.selection
            .is_some_and(|s| s.width >= 4.0 && s.height >= 4.0)
    }

    /// Hit-tests which resize or move handle lies under `(x, y)` on the active selection.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    /// * `x` - Logical X coordinate.
    /// * `y` - Logical Y coordinate.
    /// * `tolerance` - Handle hit-test half-size in logical units.
    ///
    /// # Returns
    /// * [`ResizeHandle`] - Matched handle, `Move`, or `None`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible hit test.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::{DisplayGeometry, ResizeHandle};
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_down(100.0, 100.0);
    /// state.pointer_move(200.0, 200.0);
    /// state.pointer_up();
    /// assert_eq!(state.hit_test_handle(150.0, 150.0, 8.0), ResizeHandle::Move);
    /// ```
    #[must_use]
    pub fn hit_test_handle(&self, x: f64, y: f64, tolerance: f64) -> ResizeHandle {
        self.selection.map_or(ResizeHandle::None, |sel| {
            hit_test_selection_handle(sel, x, y, tolerance)
        })
    }

    /// Begins a new drag selection or starts resizing/moving an existing selection handle with default `8.0` tolerance.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable overlay state.
    /// * `x` - Pointer logical X coordinate.
    /// * `y` - Pointer logical Y coordinate.
    ///
    /// # Returns
    /// * `()` - Updates active drag mode.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_down(100.0, 100.0);
    /// state.pointer_move(250.0, 200.0);
    /// state.pointer_up();
    /// assert_eq!(state.selection().unwrap().width, 150.0);
    /// ```
    pub fn pointer_down(&mut self, x: f64, y: f64) {
        self.pointer_down_with_tolerance(x, y, 8.0);
    }

    /// Begins a new drag selection or starts resizing/moving an existing selection handle using a DPI-scaled hit tolerance.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable overlay state.
    /// * `x` - Pointer logical X coordinate.
    /// * `y` - Pointer logical Y coordinate.
    /// * `handle_tolerance` - Hit-test radius around corner/edge resize handles.
    ///
    /// # Returns
    /// * `()` - Updates active drag mode.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_down_with_tolerance(100.0, 100.0, 12.0);
    /// state.pointer_move(250.0, 200.0);
    /// state.pointer_up();
    /// assert_eq!(state.selection().unwrap().width, 150.0);
    /// ```
    pub fn pointer_down_with_tolerance(&mut self, x: f64, y: f64, handle_tolerance: f64) {
        self.cursor_x = x;
        self.cursor_y = y;
        if let Some(sel) = self.selection {
            let handle = hit_test_selection_handle(sel, x, y, handle_tolerance.max(6.0));
            if handle != ResizeHandle::None {
                self.drag_mode = DragMode::Adjusting {
                    handle,
                    start_x: x,
                    start_y: y,
                    initial: sel,
                };
                return;
            }
        }
        self.selection = Some(LogicalRect::new(x, y, 0.0, 0.0));
        self.drag_mode = DragMode::Creating {
            origin_x: x,
            origin_y: y,
        };
    }

    /// Updates cursor position, active drag creation/resizing, or Spacebar panning.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable overlay state.
    /// * `x` - New pointer logical X coordinate.
    /// * `y` - New pointer logical Y coordinate.
    ///
    /// # Returns
    /// * `()` - Updates selection geometry in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible geometry update.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_down(200.0, 200.0);
    /// state.pointer_move(100.0, 120.0);
    /// assert_eq!(state.selection().unwrap().x, 100.0);
    /// ```
    pub fn pointer_move(&mut self, x: f64, y: f64) {
        let prev_x = self.cursor_x;
        let prev_y = self.cursor_y;
        self.cursor_x = x;
        self.cursor_y = y;

        let bounds = self.display.logical_bounds();
        if self.space_panning {
            if let Some(sel) = self.selection {
                self.selection = Some(pan_logical_rect(sel, x - prev_x, y - prev_y, bounds));
            }
            return;
        }

        match self.drag_mode {
            DragMode::Idle => {}
            DragMode::Creating { origin_x, origin_y } => {
                let cx = x.clamp(bounds.x, bounds.right());
                let cy = y.clamp(bounds.y, bounds.bottom());
                self.selection = Some(normalize_drag_rect(origin_x, origin_y, cx, cy));
            }
            DragMode::Adjusting {
                handle,
                start_x,
                start_y,
                initial,
            } => {
                self.selection = Some(apply_handle_resize(
                    initial,
                    handle,
                    x - start_x,
                    y - start_y,
                    bounds,
                ));
            }
        }
    }

    /// Completes the active pointer drag gesture.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable overlay state.
    ///
    /// # Returns
    /// * `()` - Resets drag mode to idle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.pointer_up();
    /// ```
    pub fn pointer_up(&mut self) {
        self.drag_mode = DragMode::Idle;
    }

    /// Enables or disables Spacebar panning mode.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable overlay state.
    /// * `pressed` - `true` while Spacebar is held down.
    ///
    /// # Returns
    /// * `()` - Updates Spacebar pan flag.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible setter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.set_space_panning(true);
    /// ```
    pub fn set_space_panning(&mut self, pressed: bool) {
        self.space_panning = pressed;
    }

    /// Nudges the selection by `(dx_px, dy_px)` physical pixels (arrow key `1px` / `Shift` `10px` fine-tune).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable overlay state.
    /// * `dx_px` - Horizontal physical pixel step.
    /// * `dy_px` - Vertical physical pixel step.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when nudged or when no selection exists yet.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidScaleFactor`] if display scale factor is invalid.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 2.0));
    /// state.pointer_down(100.0, 100.0);
    /// state.pointer_move(200.0, 200.0);
    /// state.pointer_up();
    /// state.nudge_pixels(2, -2).unwrap();
    /// assert_eq!(state.selection().unwrap().x, 101.0);
    /// assert_eq!(state.selection().unwrap().y, 99.0);
    /// ```
    pub fn nudge_pixels(&mut self, dx_px: i32, dy_px: i32) -> CoreResult<()> {
        if let Some(sel) = self.selection {
            let bounds = self.display.logical_bounds();
            self.selection = Some(nudge_logical_rect(
                sel,
                dx_px,
                dy_px,
                self.display.scale_factor,
                bounds,
            )?);
        }
        Ok(())
    }

    /// Crops `framebuffer` using the active selection and display DPI math from `riftshot-core`.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    /// * `framebuffer` - Captured full-display RGBA8 bitmap.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Pixel-accurate cropped RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptySelection`] if no selection has been drawn or it is zero-sized.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let fb = RgbaImage::filled(200, 100, RgbaColor::white()).unwrap();
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 100.0, 50.0, 2.0));
    /// state.pointer_down(10.0, 10.0);
    /// state.pointer_move(40.0, 30.0);
    /// state.pointer_up();
    /// let cropped = state.crop_selection(&fb).unwrap();
    /// assert_eq!((cropped.width(), cropped.height()), (60, 40));
    /// ```
    pub fn crop_selection(&self, framebuffer: &RgbaImage) -> CoreResult<RgbaImage> {
        let sel = self
            .selection
            .ok_or(riftshot_core::error::CoreError::EmptySelection)?;
        crop_display_rgba(framebuffer, self.display, sel)
    }

    /// Samples the color under the current cursor from `framebuffer` for the color picker HUD.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    /// * `framebuffer` - Captured full-display RGBA8 bitmap.
    ///
    /// # Returns
    /// * `Option<RgbaColor>` - Pixel color beneath the cursor, if in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds cursor returns `None`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let fb = RgbaImage::filled(100, 100, RgbaColor::rgb(12, 34, 56)).unwrap();
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 100.0, 100.0, 1.0));
    /// state.pointer_move(10.0, 10.0);
    /// assert_eq!(state.sample_cursor_color(&fb), Some(RgbaColor::rgb(12, 34, 56)));
    /// ```
    #[must_use]
    pub fn sample_cursor_color(&self, framebuffer: &RgbaImage) -> Option<RgbaColor> {
        let px = ((self.cursor_x - self.display.origin_x) * self.display.scale_factor).round();
        let py = ((self.cursor_y - self.display.origin_y) * self.display.scale_factor).round();
        if px < 0.0 || py < 0.0 {
            return None;
        }
        framebuffer.pixel(px as u32, py as u32)
    }
}

/// Native Win32 double-buffered full-desktop selection overlay with floating action toolbar,
/// resize handles, dimension badge, and 9×9 magnifier loupe + color picker HUD.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use riftshot_core::capture_math::{DisplayGeometry, ResizeHandle};
    use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, SIZE, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleBitmap,
        CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE,
        DeleteDC, DeleteObject, DrawTextW, EndPaint, GetDC, GetTextExtentPoint32W, HBITMAP, HDC,
        InvalidateRect, PAINTSTRUCT, ReleaseDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor,
        TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN,
        VK_RIGHT, VK_SHIFT, VK_SPACE, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
        GetMessageW, HWND_TOPMOST, IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW,
        IDC_SIZENS, IDC_SIZENWSE, IDC_SIZEWE, IsWindow, LoadCursorW, MSG, PostMessageW,
        RegisterClassW, SW_SHOW, SWP_SHOWWINDOW, SetCursor, SetForegroundWindow, SetWindowPos,
        ShowWindow, TranslateMessage, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP,
        WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_PAINT,
        WM_RBUTTONUP, WM_SETCURSOR, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
    };

    use super::{OverlayState, WinOverlayAction};
    use crate::screen::{
        MonitorInfo, VirtualDesktopBounds, WINDOWS_BASE_DPI, compute_virtual_desktop_bounds,
        dim_bgra_pixels, rgba_to_bgra, to_wide_null,
        win32::{capture_virtual_rect_rgba, copy_text_to_clipboard, enumerate_monitors},
    };
    use crate::ui::gdi::{
        create_ui_font, draw_centered_label, draw_modern_button, draw_rounded_panel,
        draw_stroked_rect, fill_solid_rect, to_win_rect,
    };
    use crate::ui::{
        OverlayToolbarButtonKind, OverlayToolbarLayout, UiRect, compute_dimension_badge_rect,
        compute_magnifier_loupe_rect, compute_overlay_toolbar_layout, rgb_to_colorref,
        scale_for_dpi,
    };

    /// Precomputed persistent GDI device contexts for instant, flicker-free overlay compositing.
    struct OverlayGdiBuffers {
        width: i32,
        height: i32,
        bright_dc: HDC,
        bright_bmp: HBITMAP,
        bright_old: *mut c_void,
        dimmed_dc: HDC,
        dimmed_bmp: HBITMAP,
        dimmed_old: *mut c_void,
        back_dc: HDC,
        back_bmp: HBITMAP,
        back_old: *mut c_void,
    }

    impl OverlayGdiBuffers {
        /// Builds bright, dimmed, and offscreen double-buffer DIB surfaces once when the overlay opens.
        ///
        /// # Arguments
        /// * `width` - Virtual desktop width in physical pixels.
        /// * `height` - Virtual desktop height in physical pixels.
        /// * `bright_bgra` - Captured desktop top-down BGRA bytes.
        /// * `dimmed_bgra` - Pre-darkened desktop top-down BGRA bytes.
        ///
        /// # Returns
        /// * `Result<Self>` - Ready GDI surface bundle with deterministic `Drop` cleanup.
        ///
        /// # Errors / Exceptions
        /// * Returns an error if GDI DC or DIB allocation fails.
        ///
        /// # Examples
        /// ```ignore
        /// let bufs = OverlayGdiBuffers::create(1920, 1080, &bright, &dimmed)?;
        /// ```
        fn create(width: i32, height: i32, bright_bgra: &[u8], dimmed_bgra: &[u8]) -> Result<Self> {
            // SAFETY: `GetDC(null)` paired with `ReleaseDC` below.
            let screen_dc = unsafe { GetDC(ptr::null_mut()) };
            if screen_dc.is_null() {
                return Err(anyhow!(
                    "GetDC(desktop) failed while creating overlay buffers"
                ));
            }

            let make_dib = |src: &[u8]| -> Result<(HDC, HBITMAP, *mut c_void)> {
                // SAFETY: Creating memory DC compatible with desktop screen DC.
                let dc = unsafe { CreateCompatibleDC(screen_dc) };
                if dc.is_null() {
                    return Err(anyhow!("CreateCompatibleDC failed for overlay DIB"));
                }
                // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
                let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
                bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                bmi.bmiHeader.biWidth = width;
                bmi.bmiHeader.biHeight = -height;
                bmi.bmiHeader.biPlanes = 1;
                bmi.bmiHeader.biBitCount = 32;
                bmi.bmiHeader.biCompression = BI_RGB;

                let mut bits: *mut c_void = ptr::null_mut();
                // SAFETY: Allocating top-down 32bpp DIB section matching `src` length.
                let bmp = unsafe {
                    CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0)
                };
                if bmp.is_null() || bits.is_null() {
                    // SAFETY: Clean up DC on failure.
                    unsafe { DeleteDC(dc) };
                    return Err(anyhow!("CreateDIBSection failed for overlay surface"));
                }
                // SAFETY: `bits` points to `width * height * 4` writable bytes matching `src.len()`.
                unsafe {
                    ptr::copy_nonoverlapping(src.as_ptr(), bits.cast::<u8>(), src.len());
                }
                // SAFETY: Selecting `bmp` into `dc`; caller restores `old` before deletion.
                let old = unsafe { SelectObject(dc, bmp) };
                Ok((dc, bmp, old))
            };

            let bright = make_dib(bright_bgra);
            let dimmed = match &bright {
                Ok(_) => make_dib(dimmed_bgra),
                Err(_) => Err(anyhow!("skipped")),
            };

            // SAFETY: Creating offscreen back-buffer DC and bitmap compatible with screen DC.
            let back_dc = unsafe { CreateCompatibleDC(screen_dc) };
            // SAFETY: Creating screen-compatible bitmap of exact virtual desktop dimensions.
            let back_bmp = unsafe { CreateCompatibleBitmap(screen_dc, width, height) };
            // SAFETY: Releasing desktop DC immediately after compatible surfaces are allocated.
            unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };

            let (bright_dc, bright_bmp, bright_old) = match bright {
                Ok(v) => v,
                Err(e) => {
                    // SAFETY: Clean up any allocated back buffer handles.
                    unsafe {
                        if !back_bmp.is_null() {
                            DeleteObject(back_bmp);
                        }
                        if !back_dc.is_null() {
                            DeleteDC(back_dc);
                        }
                    }
                    return Err(e);
                }
            };
            let (dimmed_dc, dimmed_bmp, dimmed_old) = match dimmed {
                Ok(v) => v,
                Err(e) => {
                    // SAFETY: Clean up bright & back buffer handles.
                    unsafe {
                        SelectObject(bright_dc, bright_old);
                        DeleteObject(bright_bmp);
                        DeleteDC(bright_dc);
                        if !back_bmp.is_null() {
                            DeleteObject(back_bmp);
                        }
                        if !back_dc.is_null() {
                            DeleteDC(back_dc);
                        }
                    }
                    return Err(e);
                }
            };
            if back_dc.is_null() || back_bmp.is_null() {
                // SAFETY: Clean up all handles on failure.
                unsafe {
                    SelectObject(bright_dc, bright_old);
                    DeleteObject(bright_bmp);
                    DeleteDC(bright_dc);
                    SelectObject(dimmed_dc, dimmed_old);
                    DeleteObject(dimmed_bmp);
                    DeleteDC(dimmed_dc);
                    if !back_bmp.is_null() {
                        DeleteObject(back_bmp);
                    }
                    if !back_dc.is_null() {
                        DeleteDC(back_dc);
                    }
                }
                return Err(anyhow!(
                    "CreateCompatibleBitmap failed for overlay back buffer"
                ));
            }

            // SAFETY: Selecting `back_bmp` into `back_dc`; restored in `Drop`.
            let back_old = unsafe { SelectObject(back_dc, back_bmp) };
            Ok(Self {
                width,
                height,
                bright_dc,
                bright_bmp,
                bright_old,
                dimmed_dc,
                dimmed_bmp,
                dimmed_old,
                back_dc,
                back_bmp,
                back_old,
            })
        }
    }

    impl Drop for OverlayGdiBuffers {
        /// Deterministically restores and destroys all GDI handles allocated for the overlay session.
        ///
        /// # Arguments
        /// * `&mut self` - Buffer bundle being dropped.
        ///
        /// # Returns
        /// * `()` - Frees GDI DCs and bitmaps.
        ///
        /// # Errors / Exceptions
        /// * None.
        ///
        /// # Examples
        /// ```ignore
        /// drop(buffers);
        /// ```
        fn drop(&mut self) {
            // SAFETY: Restoring original GDI bitmap selections and deleting owned handles.
            unsafe {
                SelectObject(self.bright_dc, self.bright_old);
                DeleteObject(self.bright_bmp);
                DeleteDC(self.bright_dc);

                SelectObject(self.dimmed_dc, self.dimmed_old);
                DeleteObject(self.dimmed_bmp);
                DeleteDC(self.dimmed_dc);

                SelectObject(self.back_dc, self.back_old);
                DeleteObject(self.back_bmp);
                DeleteDC(self.back_dc);
            }
        }
    }

    /// Completion routing mode for an active Win32 capture overlay session.
    enum OverlayCompletionMode {
        /// Modeless tray coordinator callback (invokes `tray::win32` handlers on close).
        Coordinator { restore_stitcher_on_cancel: bool },
        /// Local synchronous loop (`run_selection_overlay`) without calling `PostQuitMessage`.
        Synchronous {
            done: bool,
            result: Option<(RgbaImage, WinOverlayAction)>,
        },
    }

    /// Mutable session state held while the full-desktop selection overlay is open.
    struct ActiveOverlay {
        hwnd: HWND,
        state: OverlayState,
        framebuffer: RgbaImage,
        monitors: Vec<MonitorInfo>,
        vbounds: VirtualDesktopBounds,
        default_action: WinOverlayAction,
        buffers: OverlayGdiBuffers,
        hovered_btn: Option<OverlayToolbarButtonKind>,
        pressed_btn: Option<OverlayToolbarButtonKind>,
        copied_hex_hint: Option<String>,
        mode: OverlayCompletionMode,
    }

    impl ActiveOverlay {
        /// Converts virtual-desktop selection geometry into overlay client integer [`UiRect`].
        ///
        /// # Arguments
        /// * `&self` - Active overlay reference.
        ///
        /// # Returns
        /// * `Option<UiRect>` - Selection rect in overlay client pixels, if valid (`>= 4×4`).
        ///
        /// # Errors / Exceptions
        /// * None.
        ///
        /// # Examples
        /// ```ignore
        /// if let Some(r) = ov.selection_client_rect() { ... }
        /// ```
        fn selection_client_rect(&self) -> Option<UiRect> {
            let s = self.state.selection()?;
            if s.width < 1.0 || s.height < 1.0 {
                return None;
            }
            let x = (s.x - self.state.display().origin_x).round() as i32;
            let y = (s.y - self.state.display().origin_y).round() as i32;
            let w = s.width.round().max(1.0) as i32;
            let h = s.height.round().max(1.0) as i32;
            Some(UiRect::new(x, y, w, h))
        }

        /// Finds the monitor bounds (in overlay client coordinates) and effective DPI containing `(client_x, client_y)`.
        ///
        /// # Arguments
        /// * `&self` - Active overlay reference.
        /// * `client_x` - Reference X in overlay client coordinates.
        /// * `client_y` - Reference Y in overlay client coordinates.
        ///
        /// # Returns
        /// * `(UiRect, u32)` - `(monitor_client_bounds, monitor_dpi)`.
        ///
        /// # Errors / Exceptions
        /// * None. Falls back to full virtual desktop bounds and `96` DPI.
        ///
        /// # Examples
        /// ```ignore
        /// let (bounds, dpi) = ov.monitor_bounds_and_dpi_at(500, 400);
        /// ```
        fn monitor_bounds_and_dpi_at(&self, client_x: i32, client_y: i32) -> (UiRect, u32) {
            let phys_x = self.vbounds.x.saturating_add(client_x);
            let phys_y = self.vbounds.y.saturating_add(client_y);
            let matched = self
                .monitors
                .iter()
                .find(|m| {
                    phys_x >= m.physical_x
                        && phys_x < m.physical_x.saturating_add(m.physical_width as i32)
                        && phys_y >= m.physical_y
                        && phys_y < m.physical_y.saturating_add(m.physical_height as i32)
                })
                .or_else(|| self.monitors.iter().find(|m| m.is_primary))
                .or_else(|| self.monitors.first());

            if let Some(m) = matched {
                let rect = UiRect::new(
                    m.physical_x.saturating_sub(self.vbounds.x),
                    m.physical_y.saturating_sub(self.vbounds.y),
                    m.physical_width as i32,
                    m.physical_height as i32,
                );
                let dpi = (m.geometry.scale_factor * f64::from(WINDOWS_BASE_DPI))
                    .round()
                    .clamp(96.0, 384.0) as u32;
                (rect, dpi)
            } else {
                (
                    UiRect::new(0, 0, self.vbounds.width as i32, self.vbounds.height as i32),
                    WINDOWS_BASE_DPI,
                )
            }
        }

        /// Computes the current floating action toolbar layout when a valid selection exists and no drag is active.
        ///
        /// # Arguments
        /// * `&self` - Active overlay reference.
        ///
        /// # Returns
        /// * `Option<(OverlayToolbarLayout, u32)>` - Toolbar geometry and monitor DPI, or `None` when hidden.
        ///
        /// # Errors / Exceptions
        /// * None.
        ///
        /// # Examples
        /// ```ignore
        /// if let Some((bar, dpi)) = ov.toolbar_layout() { ... }
        /// ```
        fn toolbar_layout(&self) -> Option<(OverlayToolbarLayout, u32)> {
            if !self.state.has_valid_selection() || self.state.is_dragging() {
                return None;
            }
            let sel = self.selection_client_rect()?;
            let cx = sel.x + sel.width / 2;
            let cy = sel.y + sel.height / 2;
            let (mon_bounds, dpi) = self.monitor_bounds_and_dpi_at(cx, cy);
            let layout = compute_overlay_toolbar_layout(sel, mon_bounds, self.default_action, dpi);
            Some((layout, dpi))
        }
    }

    thread_local! {
        static CURRENT_OVERLAY: RefCell<Option<ActiveOverlay>> = const { RefCell::new(None) };
    }

    /// Dismisses any currently open overlay window cleanly without firing completion callbacks.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Closes existing overlay if active.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// dismiss_active_overlay();
    /// ```
    pub fn dismiss_active_overlay() {
        let existing_hwnd = CURRENT_OVERLAY.with(|slot| slot.borrow_mut().take().map(|o| o.hwnd));
        if let Some(h) = existing_hwnd {
            // SAFETY: Destroying previously created overlay window on the UI thread.
            unsafe {
                if IsWindow(h) != 0 {
                    DestroyWindow(h);
                }
            }
        }
    }

    /// Launches a modeless full-desktop selection overlay driven by the main tray message loop.
    ///
    /// Upon confirmation or cancellation, dispatches directly into [`crate::tray::win32`] handlers
    /// without nested message pumps or `PostQuitMessage`.
    ///
    /// # Arguments
    /// * `default_action` - Primary action highlighted on the floating toolbar and triggered by `Enter` / double-click.
    /// * `restore_stitcher_on_cancel` - Whether cancelling should restore a temporarily hidden Stitcher window.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` once the overlay window is visible and focused.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if monitor enumeration, desktop capture, GDI buffer setup, or window creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// start_selection_overlay(WinOverlayAction::Edit, false)?;
    /// ```
    pub fn start_selection_overlay(
        default_action: WinOverlayAction,
        restore_stitcher_on_cancel: bool,
    ) -> Result<()> {
        dismiss_active_overlay();
        create_overlay_window(
            default_action,
            OverlayCompletionMode::Coordinator {
                restore_stitcher_on_cancel,
            },
        )?;
        Ok(())
    }

    /// Captures the full Windows virtual desktop and runs a synchronous selection overlay session.
    ///
    /// Uses a local completion flag instead of `PostQuitMessage` so any enclosing message loop remains intact.
    ///
    /// # Arguments
    /// * `default_action` - Action executed on `Enter` or double-click.
    ///
    /// # Returns
    /// * `Result<Option<(RgbaImage, WinOverlayAction)>>` - Cropped screenshot and action, or `None` if cancelled (`Esc`).
    ///
    /// # Errors / Exceptions
    /// * Returns an error if monitor enumeration, desktop capture, or Win32 window creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// if let Some((img, action)) = run_selection_overlay(WinOverlayAction::Edit)? { ... }
    /// ```
    pub fn run_selection_overlay(
        default_action: WinOverlayAction,
    ) -> Result<Option<(RgbaImage, WinOverlayAction)>> {
        dismiss_active_overlay();
        create_overlay_window(
            default_action,
            OverlayCompletionMode::Synchronous {
                done: false,
                result: None,
            },
        )?;

        // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            let is_done = CURRENT_OVERLAY.with(|slot| match slot.borrow().as_ref() {
                Some(ov) => matches!(
                    ov.mode,
                    OverlayCompletionMode::Synchronous { done: true, .. }
                ),
                None => true,
            });
            if is_done {
                break;
            }
            // SAFETY: Standard Win32 message pump for this thread.
            let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
            if status <= 0 {
                break;
            }
            // SAFETY: Dispatching retrieved message.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let result = CURRENT_OVERLAY.with(|slot| {
            slot.borrow_mut().take().and_then(|ov| match ov.mode {
                OverlayCompletionMode::Synchronous { result, .. } => result,
                OverlayCompletionMode::Coordinator { .. } => None,
            })
        });
        Ok(result)
    }

    /// Allocates GDI capture surfaces, initializes `CURRENT_OVERLAY`, and displays the borderless overlay window.
    ///
    /// # Arguments
    /// * `default_action` - Primary confirm action.
    /// * `mode` - Coordinator (modeless) or Synchronous completion routing.
    ///
    /// # Returns
    /// * `Result<HWND>` - Live overlay window handle.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if screen capture, DIB allocation, or `CreateWindowExW` fails.
    ///
    /// # Examples
    /// ```ignore
    /// let hwnd = create_overlay_window(WinOverlayAction::Edit, mode)?;
    /// ```
    fn create_overlay_window(
        default_action: WinOverlayAction,
        mode: OverlayCompletionMode,
    ) -> Result<HWND> {
        let monitors = enumerate_monitors()?;
        let vbounds = compute_virtual_desktop_bounds(&monitors)
            .ok_or_else(|| anyhow!("no virtual desktop bounds"))?;
        let fb = capture_virtual_rect_rgba(vbounds.x, vbounds.y, vbounds.width, vbounds.height)?;
        let bright_bgra = rgba_to_bgra(&fb);
        let dimmed_bgra = dim_bgra_pixels(&bright_bgra);
        let buffers = OverlayGdiBuffers::create(
            vbounds.width as i32,
            vbounds.height as i32,
            &bright_bgra,
            &dimmed_bgra,
        )?;

        let geom = DisplayGeometry::new(
            f64::from(vbounds.x),
            f64::from(vbounds.y),
            f64::from(vbounds.width),
            f64::from(vbounds.height),
            1.0,
        );
        let mut state = OverlayState::new(geom);
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Querying initial desktop cursor position so loupe starts under mouse immediately.
        if unsafe { GetCursorPos(&mut pt) } != 0 {
            state.pointer_move(f64::from(pt.x), f64::from(pt.y));
        }

        let class_name = to_wide_null("RiftShotOverlayWindowClass");
        // SAFETY: Passing null returns the current module instance handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSW {
            style: CS_DBLCLKS,
            lpfnWndProc: Some(overlay_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Standard crosshair cursor.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_CROSS) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: `wc` is fully initialized with a static window procedure.
        unsafe { RegisterClassW(&wc) };

        let title = to_wide_null("RiftShot Capture Overlay");
        // SAFETY: Creating borderless topmost overlay spanning the virtual desktop.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP,
                vbounds.x,
                vbounds.y,
                vbounds.width as i32,
                vbounds.height as i32,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(anyhow!("CreateWindowExW failed for overlay"));
        }

        CURRENT_OVERLAY.with(|slot| {
            *slot.borrow_mut() = Some(ActiveOverlay {
                hwnd,
                state,
                framebuffer: fb,
                monitors,
                vbounds,
                default_action,
                buffers,
                hovered_btn: None,
                pressed_btn: None,
                copied_hex_hint: None,
                mode,
            });
        });

        // Explicitly pin virtual-desktop bounds and keyboard focus on multi-DPI setups.
        // SAFETY: `hwnd` is the live overlay window created above; no `RefCell` borrow is active.
        unsafe {
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                vbounds.x,
                vbounds.y,
                vbounds.width as i32,
                vbounds.height as i32,
                SWP_SHOWWINDOW,
            );
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetFocus(hwnd);
            InvalidateRect(hwnd, ptr::null(), 0);
        }

        Ok(hwnd)
    }

    /// Finalizes the active overlay session (confirming with `confirmed` or cancelling when `None`),
    /// destroys the overlay window cleanly, and invokes coordinator routing with no active `RefCell` borrows.
    ///
    /// # Arguments
    /// * `hwnd` - Overlay window handle.
    /// * `confirmed` - `Some((cropped_image, action))` on confirmation, or `None` on cancel.
    ///
    /// # Returns
    /// * `()` - Tears down overlay and routes output.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// finalize_overlay(hwnd, Some((cropped, WinOverlayAction::Edit)));
    /// ```
    fn finalize_overlay(hwnd: HWND, confirmed: Option<(RgbaImage, WinOverlayAction)>) {
        // Release any active mouse capture before destroying the overlay window.
        // SAFETY: Safe to call even if capture is not held.
        unsafe { ReleaseCapture() };

        enum NextStep {
            CoordinatorConfirm(RgbaImage, WinOverlayAction),
            CoordinatorCancel(bool),
            SynchronousWake,
            None,
        }

        let next = CURRENT_OVERLAY.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(ov) = guard.as_mut() else {
                return NextStep::None;
            };
            match &mut ov.mode {
                OverlayCompletionMode::Coordinator {
                    restore_stitcher_on_cancel,
                } => {
                    let restore = *restore_stitcher_on_cancel;
                    *guard = None;
                    match confirmed {
                        Some((img, action)) => NextStep::CoordinatorConfirm(img, action),
                        None => NextStep::CoordinatorCancel(restore),
                    }
                }
                OverlayCompletionMode::Synchronous { done, result } => {
                    *result = confirmed;
                    *done = true;
                    NextStep::SynchronousWake
                }
            }
        });

        // SAFETY: Destroying overlay window with no `RefCell` borrow held.
        unsafe {
            if IsWindow(hwnd) != 0 {
                DestroyWindow(hwnd);
            }
        }

        match next {
            NextStep::CoordinatorConfirm(img, action) => {
                crate::tray::win32::handle_overlay_completed(img, action);
            }
            NextStep::CoordinatorCancel(restore_stitcher) => {
                crate::tray::win32::handle_overlay_cancelled(restore_stitcher);
            }
            NextStep::SynchronousWake => {
                // SAFETY: Wakes synchronous `GetMessageW` loop cleanly without `PostQuitMessage`.
                unsafe { PostMessageW(ptr::null_mut(), WM_NULL, 0, 0) };
            }
            NextStep::None => {}
        }
    }

    /// Crops the active overlay selection and confirms it with `action`, closing the overlay on success.
    ///
    /// # Arguments
    /// * `hwnd` - Overlay window handle.
    /// * `action` - Chosen confirm action (`Edit`, `Copy`, `AddToStitch`, or `Save`).
    ///
    /// # Returns
    /// * `()` - Closes overlay if selection is valid.
    ///
    /// # Errors / Exceptions
    /// * None. Empty selections are ignored safely.
    ///
    /// # Examples
    /// ```ignore
    /// confirm_overlay_action(hwnd, WinOverlayAction::Copy);
    /// ```
    fn confirm_overlay_action(hwnd: HWND, action: WinOverlayAction) {
        let cropped = CURRENT_OVERLAY.with(|slot| {
            slot.borrow()
                .as_ref()
                .and_then(|ov| ov.state.crop_selection(&ov.framebuffer).ok())
        });
        if let Some(img) = cropped {
            finalize_overlay(hwnd, Some((img, action)));
        }
    }

    /// Renders the complete overlay frame into `ov.buffers.back_dc` and blits it atomically onto `hdc`.
    ///
    /// # Arguments
    /// * `hdc` - Live `WM_PAINT` device context.
    /// * `ov` - Active overlay state and precomputed DIB surfaces.
    ///
    /// # Returns
    /// * `()` - Presents the composited overlay frame with zero flicker.
    ///
    /// # Safety
    /// * `hdc` must be an active paint DC from `BeginPaint`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is provided by `BeginPaint`.
    /// unsafe { paint_overlay_frame(hdc, ov) };
    /// ```
    unsafe fn paint_overlay_frame(hdc: HDC, ov: &ActiveOverlay) {
        let back_dc = ov.buffers.back_dc;
        let w = ov.buffers.width;
        let h = ov.buffers.height;

        // 1. Fast blit of pre-dimmed desktop background
        // SAFETY: `back_dc` and `dimmed_dc` are live DCs matching `(w, h)`.
        unsafe {
            BitBlt(back_dc, 0, 0, w, h, ov.buffers.dimmed_dc, 0, 0, SRCCOPY);
        }

        let (cur_lx, cur_ly) = ov.state.cursor();
        let cur_x = (cur_lx - ov.state.display().origin_x).round() as i32;
        let cur_y = (cur_ly - ov.state.display().origin_y).round() as i32;

        // 2. Bright selection cutout + cyan outline + 8 handles + dimension pill + floating toolbar
        let mut hovering_toolbar = false;
        if let Some(sel) = ov.selection_client_rect() {
            let sx = sel.x.clamp(0, w);
            let sy = sel.y.clamp(0, h);
            let sr = sel.right().clamp(0, w);
            let sb = sel.bottom().clamp(0, h);
            let sw = (sr - sx).max(0);
            let sh = (sb - sy).max(0);

            if sw > 0 && sh > 0 {
                // SAFETY: Blitting bright pixels only inside the active selection rectangle.
                unsafe {
                    BitBlt(
                        back_dc,
                        sx,
                        sy,
                        sw,
                        sh,
                        ov.buffers.bright_dc,
                        sx,
                        sy,
                        SRCCOPY,
                    );
                }

                let (mon_bounds, dpi) = ov.monitor_bounds_and_dpi_at(sx + sw / 2, sy + sh / 2);
                let accent = RgbaColor::rgb(41, 184, 255);
                let border_px = scale_for_dpi(2, dpi).max(1);
                // SAFETY: `back_dc` is a live offscreen DC.
                unsafe {
                    draw_stroked_rect(back_dc, UiRect::new(sx, sy, sw, sh), border_px, accent);
                }

                // Eight corner & edge resize handles
                let hs = scale_for_dpi(8, dpi).max(6);
                let half = hs / 2;
                let mid_x = sx + sw / 2;
                let mid_y = sy + sh / 2;
                let anchors = [
                    (sx, sy),
                    (mid_x, sy),
                    (sr, sy),
                    (sr, mid_y),
                    (sr, sb),
                    (mid_x, sb),
                    (sx, sb),
                    (sx, mid_y),
                ];
                for (ax, ay) in anchors {
                    let hr = UiRect::new(ax - half, ay - half, hs, hs);
                    // SAFETY: `back_dc` is a live offscreen DC.
                    unsafe {
                        fill_solid_rect(back_dc, hr, RgbaColor::white());
                        draw_stroked_rect(back_dc, hr, 1, accent);
                    }
                }

                // Dimension badge pill ("W × H px")
                // SAFETY: `back_dc` is a live offscreen DC.
                unsafe {
                    paint_dimension_badge(back_dc, UiRect::new(sx, sy, sw, sh), mon_bounds, dpi);
                }
            }

            // Floating action toolbar (shown once selection >= 4x4 and pointer is not dragging)
            if let Some((toolbar, dpi)) = ov.toolbar_layout() {
                hovering_toolbar = toolbar.contains_with_halo(cur_x, cur_y, dpi);
                // SAFETY: `back_dc` is a live offscreen DC.
                unsafe {
                    paint_floating_toolbar(back_dc, &toolbar, ov.hovered_btn, ov.pressed_btn, dpi);
                }
            }
        }

        // 3. 9x9 Magnifier Loupe + live RGB/HEX color readout (hidden when hovering action bar)
        if !hovering_toolbar {
            let (mon_bounds, dpi) = ov.monitor_bounds_and_dpi_at(cur_x, cur_y);
            // SAFETY: `back_dc` is a live offscreen DC.
            unsafe {
                paint_magnifier_loupe(
                    back_dc,
                    &ov.framebuffer,
                    cur_x,
                    cur_y,
                    mon_bounds,
                    dpi,
                    ov.copied_hex_hint.as_deref(),
                );
            }
        }

        // 4. Atomic blit to screen DC
        // SAFETY: `hdc` and `back_dc` are valid DCs covering `(w, h)`.
        unsafe {
            BitBlt(hdc, 0, 0, w, h, back_dc, 0, 0, SRCCOPY);
        }
    }

    /// Paints the frosted-light pixel dimension badge (`W × H px`) above the selection rectangle.
    ///
    /// # Arguments
    /// * `hdc` - Offscreen paint DC.
    /// * `sel` - Selection rectangle in client pixels.
    /// * `mon_bounds` - Containing monitor bounds in client pixels.
    /// * `dpi` - Effective monitor DPI.
    ///
    /// # Returns
    /// * `()` - Draws badge onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI DC.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is a live back-buffer DC.
    /// unsafe { paint_dimension_badge(hdc, sel, bounds, 96) };
    /// ```
    unsafe fn paint_dimension_badge(hdc: HDC, sel: UiRect, mon_bounds: UiRect, dpi: u32) {
        let label = format!("{} × {} px", sel.width, sel.height);
        let wide = to_wide_null(&label);
        let font = create_ui_font(scale_for_dpi(13, dpi), true, true);
        let mut sz = SIZE { cx: 80, cy: 16 };
        // SAFETY: Measuring text width/height with temporary font, restored & deleted below.
        unsafe {
            let old_font = SelectObject(hdc, font);
            GetTextExtentPoint32W(
                hdc,
                wide.as_ptr(),
                (wide.len().saturating_sub(1)) as i32,
                &mut sz,
            );
            SelectObject(hdc, old_font);
        }
        let pill = compute_dimension_badge_rect(sel, mon_bounds, sz.cx, sz.cy, dpi);
        // SAFETY: Drawing frosted-light badge pill and centered monospace text.
        unsafe {
            draw_rounded_panel(
                hdc,
                pill,
                scale_for_dpi(6, dpi),
                RgbaColor::rgb(247, 250, 252),
                RgbaColor::rgb(203, 213, 225),
            );
            draw_centered_label(hdc, pill, &label, font, RgbaColor::rgb(30, 36, 46));
            if !font.is_null() {
                DeleteObject(font);
            }
        }
    }

    /// Paints the macOS-matching floating action toolbar (`Edit`, `Copy`, `Stitch+`, `Save`, `|`, `Cancel`).
    ///
    /// # Arguments
    /// * `hdc` - Offscreen paint DC.
    /// * `toolbar` - Computed floating toolbar layout.
    /// * `hovered` - Currently hovered toolbar button, if any.
    /// * `pressed` - Currently pressed toolbar button, if any.
    /// * `dpi` - Effective monitor DPI.
    ///
    /// # Returns
    /// * `()` - Draws toolbar card, divider, and all 5 action buttons onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI DC.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is a live back-buffer DC.
    /// unsafe { paint_floating_toolbar(hdc, &toolbar, hovered, pressed, dpi) };
    /// ```
    unsafe fn paint_floating_toolbar(
        hdc: HDC,
        toolbar: &OverlayToolbarLayout,
        hovered: Option<OverlayToolbarButtonKind>,
        pressed: Option<OverlayToolbarButtonKind>,
        dpi: u32,
    ) {
        let card_bg = RgbaColor::rgb(247, 250, 252);
        let card_border = RgbaColor::rgb(190, 202, 218);
        let shadow_rect = UiRect::new(
            toolbar.bar_rect.x + scale_for_dpi(2, dpi),
            toolbar.bar_rect.y + scale_for_dpi(3, dpi),
            toolbar.bar_rect.width,
            toolbar.bar_rect.height,
        );
        let radius = scale_for_dpi(10, dpi);
        let font = create_ui_font(scale_for_dpi(13, dpi), true, false);

        // SAFETY: Drawing soft elevation shadow, rounded toolbar card, separator, and buttons.
        unsafe {
            draw_rounded_panel(
                hdc,
                shadow_rect,
                radius,
                RgbaColor::rgb(28, 34, 44),
                RgbaColor::rgb(28, 34, 44),
            );
            draw_rounded_panel(hdc, toolbar.bar_rect, radius, card_bg, card_border);

            // Subtle vertical divider before Cancel
            let div_pad = scale_for_dpi(9, dpi);
            fill_solid_rect(
                hdc,
                UiRect::new(
                    toolbar.divider_x,
                    toolbar.bar_rect.y + div_pad,
                    1,
                    (toolbar.bar_rect.height - div_pad * 2).max(4),
                ),
                RgbaColor::rgb(203, 213, 225),
            );

            for btn in &toolbar.buttons {
                draw_modern_button(
                    hdc,
                    btn.rect,
                    btn.kind.label(),
                    font,
                    btn.is_primary,
                    pressed == Some(btn.kind),
                    hovered == Some(btn.kind),
                    btn.kind.is_destructive(),
                    card_bg,
                );
            }

            if !font.is_null() {
                DeleteObject(font);
            }
        }
    }

    /// Paints the 9×9 zoomed magnifier loupe and live RGB/HEX color readout card near the cursor.
    ///
    /// # Arguments
    /// * `hdc` - Offscreen paint DC.
    /// * `fb` - Captured full-desktop RGBA8 framebuffer.
    /// * `cur_x` - Cursor X in overlay client pixels.
    /// * `cur_y` - Cursor Y in overlay client pixels.
    /// * `mon_bounds` - Containing monitor bounds in overlay client pixels.
    /// * `dpi` - Effective monitor DPI.
    /// * `copied_hint` - Optional `"Copied #RRGGBB"` confirmation string after pressing `C`.
    ///
    /// # Returns
    /// * `()` - Draws loupe card onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI DC.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is a live back-buffer DC.
    /// unsafe { paint_magnifier_loupe(hdc, &fb, 200, 200, bounds, 96, None) };
    /// ```
    unsafe fn paint_magnifier_loupe(
        hdc: HDC,
        fb: &RgbaImage,
        cur_x: i32,
        cur_y: i32,
        mon_bounds: UiRect,
        dpi: u32,
        copied_hint: Option<&str>,
    ) {
        let (card, grid_h) = compute_magnifier_loupe_rect(cur_x, cur_y, mon_bounds, dpi);
        let radius = scale_for_dpi(8, dpi);
        let card_bg = RgbaColor::rgb(247, 250, 252);
        let card_border = RgbaColor::rgb(185, 196, 212);

        let fb_w = fb.width() as i32;
        let fb_h = fb.height() as i32;
        let px_x = cur_x.clamp(0, (fb_w - 1).max(0));
        let px_y = cur_y.clamp(0, (fb_h - 1).max(0));

        // SAFETY: Drawing loupe card background and 9x9 zoomed pixel grid.
        unsafe {
            draw_rounded_panel(hdc, card, radius, card_bg, card_border);
        }

        let grid_inset = 2;
        let gx = card.x + grid_inset;
        let gy = card.y + grid_inset;
        let gw = (card.width - grid_inset * 2).max(9);
        let gh = (grid_h - grid_inset).max(9);
        let cell_w = gw / 9;
        let cell_h = gh / 9;
        let half = 4i32;

        for dy in -half..=half {
            for dx in -half..=half {
                let sx = (px_x + dx).clamp(0, (fb_w - 1).max(0)) as u32;
                let sy = (px_y + dy).clamp(0, (fb_h - 1).max(0)) as u32;
                let color = fb.pixel(sx, sy).unwrap_or(RgbaColor::black());
                let cell_rect = UiRect::new(
                    gx + (dx + half) * cell_w,
                    gy + (dy + half) * cell_h,
                    cell_w,
                    cell_h,
                );
                // SAFETY: `hdc` is a live offscreen DC.
                unsafe { fill_solid_rect(hdc, cell_rect, color) };
            }
        }

        // Center pixel crosshair highlight + horizontal divider
        let center_rect = UiRect::new(gx + half * cell_w, gy + half * cell_h, cell_w, cell_h);
        let center_color = fb
            .pixel(px_x as u32, px_y as u32)
            .unwrap_or(RgbaColor::black());
        let hex_line = copied_hint.map_or_else(
            || {
                format!(
                    "#{:02X}{:02X}{:02X} [C]",
                    center_color.r, center_color.g, center_color.b
                )
            },
            ToString::to_string,
        );
        let rgb_line = format!(
            "RGB({},{},{})",
            center_color.r, center_color.g, center_color.b
        );

        let hex_font = create_ui_font(scale_for_dpi(11, dpi), true, true);
        let rgb_font = create_ui_font(scale_for_dpi(10, dpi), false, true);

        // SAFETY: Drawing crosshair, separator, color swatch, and monospace HEX/RGB readouts.
        unsafe {
            draw_stroked_rect(
                hdc,
                center_rect,
                scale_for_dpi(2, dpi).max(1),
                RgbaColor::rgb(20, 128, 250),
            );
            fill_solid_rect(
                hdc,
                UiRect::new(card.x + 1, card.y + grid_h, card.width - 2, 1),
                RgbaColor::rgb(212, 220, 232),
            );

            let sw = scale_for_dpi(10, dpi);
            let swatch = UiRect::new(
                card.x + scale_for_dpi(8, dpi),
                card.y + grid_h + scale_for_dpi(7, dpi),
                sw,
                sw,
            );
            draw_rounded_panel(hdc, swatch, 2, center_color, RgbaColor::rgb(120, 132, 148));

            SetBkMode(hdc, TRANSPARENT as i32);

            let old_f = SelectObject(hdc, hex_font);
            SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(24, 30, 40)));
            let w_hex = to_wide_null(&hex_line);
            let mut rc_hex = to_win_rect(UiRect::new(
                swatch.right() + scale_for_dpi(5, dpi),
                card.y + grid_h + scale_for_dpi(4, dpi),
                (card.right() - swatch.right() - scale_for_dpi(8, dpi)).max(1),
                scale_for_dpi(18, dpi),
            ));
            DrawTextW(
                hdc,
                w_hex.as_ptr(),
                (w_hex.len().saturating_sub(1)) as i32,
                &mut rc_hex,
                DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(hdc, rgb_font);
            SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(86, 96, 110)));
            let w_rgb = to_wide_null(&rgb_line);
            let mut rc_rgb = to_win_rect(UiRect::new(
                card.x + scale_for_dpi(8, dpi),
                card.y + grid_h + scale_for_dpi(24, dpi),
                (card.width - scale_for_dpi(12, dpi)).max(1),
                scale_for_dpi(18, dpi),
            ));
            DrawTextW(
                hdc,
                w_rgb.as_ptr(),
                (w_rgb.len().saturating_sub(1)) as i32,
                &mut rc_rgb,
                DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
            );

            SelectObject(hdc, old_f);
            if !hex_font.is_null() {
                DeleteObject(hex_font);
            }
            if !rgb_font.is_null() {
                DeleteObject(rgb_font);
            }
        }
    }

    /// Selects the appropriate native Win32 cursor shape for the current overlay pointer position.
    ///
    /// # Arguments
    /// * `client_x` - Cursor X in overlay client coordinates.
    /// * `client_y` - Cursor Y in overlay client coordinates.
    ///
    /// # Returns
    /// * `()` - Updates active Win32 cursor via `SetCursor`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// update_overlay_cursor(400, 300);
    /// ```
    fn update_overlay_cursor(client_x: i32, client_y: i32) {
        let cursor_res = CURRENT_OVERLAY.with(|slot| {
            let guard = slot.borrow();
            let Some(ov) = guard.as_ref() else {
                return IDC_CROSS;
            };
            if let Some((toolbar, _)) = ov.toolbar_layout() {
                if toolbar.hit_test(client_x, client_y).is_some() {
                    return IDC_HAND;
                }
                if toolbar.bar_rect.contains(client_x, client_y) {
                    return IDC_ARROW;
                }
            }
            let (_, dpi) = ov.monitor_bounds_and_dpi_at(client_x, client_y);
            let tol = f64::from(scale_for_dpi(10, dpi));
            let lx = ov.state.display().origin_x + f64::from(client_x);
            let ly = ov.state.display().origin_y + f64::from(client_y);
            match ov.state.hit_test_handle(lx, ly, tol) {
                ResizeHandle::TopLeft | ResizeHandle::BottomRight => IDC_SIZENWSE,
                ResizeHandle::TopRight | ResizeHandle::BottomLeft => IDC_SIZENESW,
                ResizeHandle::Top | ResizeHandle::Bottom => IDC_SIZENS,
                ResizeHandle::Left | ResizeHandle::Right => IDC_SIZEWE,
                ResizeHandle::Move => IDC_SIZEALL,
                ResizeHandle::None => IDC_CROSS,
            }
        });
        // SAFETY: Loading standard system cursor resource and setting it on the current thread.
        unsafe {
            let hcur = LoadCursorW(ptr::null_mut(), cursor_res);
            if !hcur.is_null() {
                SetCursor(hcur);
            }
        }
    }

    /// Win32 window procedure handling zero-flicker painting, floating action toolbar clicks,
    /// selection drag/resize/move, arrow fine-tuning (`1px` / `Shift+Arrow 10px`), `Space` pan,
    /// `C` hex color copy, `Enter`, and `Esc`.
    ///
    /// # Arguments
    /// * `hwnd` - Overlay window handle.
    /// * `msg` - Win32 message identifier.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the thread that created `hwnd`.
    ///
    /// # Errors / Exceptions
    /// * None. Unhandled messages forward to `DefWindowProcW`.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `RiftShotOverlayWindowClass`.
    /// ```
    unsafe extern "system" fn overlay_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let low_x = (lparam & 0xFFFF) as i16 as i32;
        let low_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

        match msg {
            WM_ERASEBKGND => 1,
            WM_SETCURSOR => {
                let (cx, cy) = CURRENT_OVERLAY.with(|slot| {
                    slot.borrow().as_ref().map_or((0, 0), |ov| {
                        let (lx, ly) = ov.state.cursor();
                        (
                            (lx - ov.state.display().origin_x).round() as i32,
                            (ly - ov.state.display().origin_y).round() as i32,
                        )
                    })
                });
                update_overlay_cursor(cx, cy);
                1
            }
            WM_LBUTTONDOWN => {
                let hit_toolbar = CURRENT_OVERLAY.with(|slot| {
                    let mut guard = slot.borrow_mut();
                    let Some(ov) = guard.as_mut() else {
                        return false;
                    };
                    ov.copied_hex_hint = None;
                    if let Some((toolbar, _)) = ov.toolbar_layout() {
                        if let Some(btn) = toolbar.hit_test(low_x, low_y) {
                            ov.pressed_btn = Some(btn);
                            ov.hovered_btn = Some(btn);
                            return true;
                        }
                        if toolbar.bar_rect.contains(low_x, low_y) {
                            return true;
                        }
                    }
                    let (_, dpi) = ov.monitor_bounds_and_dpi_at(low_x, low_y);
                    let tol = f64::from(scale_for_dpi(10, dpi));
                    let lx = ov.state.display().origin_x + f64::from(low_x);
                    let ly = ov.state.display().origin_y + f64::from(low_y);
                    ov.hovered_btn = None;
                    ov.pressed_btn = None;
                    ov.state.pointer_down_with_tolerance(lx, ly, tol);
                    false
                });
                if !hit_toolbar {
                    // SAFETY: Capturing pointer during selection drag so edge releases are never missed.
                    unsafe { SetCapture(hwnd) };
                }
                // SAFETY: Repaint overlay with updated selection or pressed button state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_MOUSEMOVE => {
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ov) = slot.borrow_mut().as_mut() {
                        let lx = ov.state.display().origin_x + f64::from(low_x);
                        let ly = ov.state.display().origin_y + f64::from(low_y);
                        ov.state.pointer_move(lx, ly);
                        if !ov.state.is_dragging() {
                            ov.hovered_btn = ov
                                .toolbar_layout()
                                .and_then(|(tb, _)| tb.hit_test(low_x, low_y));
                        } else {
                            ov.hovered_btn = None;
                        }
                    }
                });
                update_overlay_cursor(low_x, low_y);
                // SAFETY: Fast double-buffered repaint.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_LBUTTONUP => {
                enum ButtonClick {
                    None,
                    Confirm(WinOverlayAction),
                    Cancel,
                }

                let (click, was_dragging) = CURRENT_OVERLAY.with(|slot| {
                    let mut guard = slot.borrow_mut();
                    let Some(ov) = guard.as_mut() else {
                        return (ButtonClick::None, false);
                    };
                    if let Some(pressed) = ov.pressed_btn.take() {
                        let still_over = ov
                            .toolbar_layout()
                            .and_then(|(tb, _)| tb.hit_test(low_x, low_y))
                            == Some(pressed);
                        if still_over {
                            return match pressed.action() {
                                Some(act) => (ButtonClick::Confirm(act), false),
                                None => (ButtonClick::Cancel, false),
                            };
                        }
                        return (ButtonClick::None, false);
                    }
                    let dragging = ov.state.is_dragging();
                    ov.state.pointer_up();
                    ov.hovered_btn = ov
                        .toolbar_layout()
                        .and_then(|(tb, _)| tb.hit_test(low_x, low_y));
                    (ButtonClick::None, dragging)
                });

                if was_dragging {
                    // SAFETY: Releasing pointer capture taken on `WM_LBUTTONDOWN`.
                    unsafe { ReleaseCapture() };
                }

                match click {
                    ButtonClick::Confirm(act) => confirm_overlay_action(hwnd, act),
                    ButtonClick::Cancel => finalize_overlay(hwnd, None),
                    ButtonClick::None => {
                        // SAFETY: Repaint overlay (showing floating action toolbar now that drag ended).
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                }
                0
            }
            WM_LBUTTONDBLCLK => {
                let confirm_act = CURRENT_OVERLAY.with(|slot| {
                    let guard = slot.borrow();
                    let ov = guard.as_ref()?;
                    if let Some((tb, _)) = ov.toolbar_layout()
                        && tb.bar_rect.contains(low_x, low_y)
                    {
                        return None;
                    }
                    let sel = ov.selection_client_rect()?;
                    if sel.contains(low_x, low_y) {
                        Some(ov.default_action)
                    } else {
                        None
                    }
                });
                if let Some(act) = confirm_act {
                    confirm_overlay_action(hwnd, act);
                }
                0
            }
            WM_RBUTTONUP => {
                // Right-click cancels capture cleanly (familiar FastStone/Windows UX).
                finalize_overlay(hwnd, None);
                0
            }
            WM_KEYDOWN => {
                let vk = wparam as u16;
                if vk == VK_ESCAPE {
                    finalize_overlay(hwnd, None);
                    return 0;
                }
                if vk == VK_RETURN {
                    let act = CURRENT_OVERLAY
                        .with(|slot| slot.borrow().as_ref().map(|o| o.default_action));
                    if let Some(default_act) = act {
                        confirm_overlay_action(hwnd, default_act);
                    }
                    return 0;
                }
                if vk == 0x43 {
                    // 'C' key copies hovered pixel #RRGGBB to clipboard
                    let hex_opt = CURRENT_OVERLAY.with(|slot| {
                        let guard = slot.borrow();
                        let ov = guard.as_ref()?;
                        let c = ov.state.sample_cursor_color(&ov.framebuffer)?;
                        Some(format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b))
                    });
                    if let Some(hex) = hex_opt {
                        // SAFETY: `hwnd` is the live overlay window; no `RefCell` borrow held.
                        if unsafe { copy_text_to_clipboard(hwnd, &hex) }.is_ok() {
                            CURRENT_OVERLAY.with(|slot| {
                                if let Some(ov) = slot.borrow_mut().as_mut() {
                                    ov.copied_hex_hint = Some(format!("Copied {hex}"));
                                }
                            });
                            // SAFETY: Repaint loupe with copied confirmation.
                            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                        }
                    }
                    return 0;
                }

                // SAFETY: `GetKeyState` has no preconditions.
                let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
                let step = if shift_down { 10 } else { 1 };
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ov) = slot.borrow_mut().as_mut() {
                        if vk == VK_SPACE {
                            ov.state.set_space_panning(true);
                        } else if vk == VK_LEFT {
                            let _ = ov.state.nudge_pixels(-step, 0);
                        } else if vk == VK_RIGHT {
                            let _ = ov.state.nudge_pixels(step, 0);
                        } else if vk == VK_UP {
                            let _ = ov.state.nudge_pixels(0, -step);
                        } else if vk == VK_DOWN {
                            let _ = ov.state.nudge_pixels(0, step);
                        }
                    }
                });
                // SAFETY: Repaint updated overlay.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_KEYUP => {
                if wparam as u16 == VK_SPACE {
                    CURRENT_OVERLAY.with(|slot| {
                        if let Some(ov) = slot.borrow_mut().as_mut() {
                            ov.state.set_space_panning(false);
                        }
                    });
                }
                0
            }
            WM_PAINT => {
                // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
                let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
                // SAFETY: Paired with `EndPaint` below.
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ov) = slot.borrow().as_ref() {
                        // SAFETY: `hdc` is live from `BeginPaint`.
                        unsafe { paint_overlay_frame(hdc, ov) };
                    }
                });
                // SAFETY: Completes `BeginPaint`.
                unsafe { EndPaint(hwnd, &ps) };
                0
            }
            WM_DESTROY => {
                // Never call `PostQuitMessage` here so the persistent tray loop stays alive.
                0
            }
            _ => {
                // SAFETY: Default Win32 message handling.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }
}
