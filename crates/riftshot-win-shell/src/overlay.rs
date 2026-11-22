//! Interactive Windows rectangular selection overlay state machine and Win32 full-desktop overlay window.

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

    /// Begins a new drag selection or starts resizing/moving an existing selection handle.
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
        self.cursor_x = x;
        self.cursor_y = y;
        if let Some(sel) = self.selection {
            let handle = hit_test_selection_handle(sel, x, y, 8.0);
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

    /// Nudges the selection by `(dx_px, dy_px)` physical pixels (arrow key `1px` fine-tune).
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

/// Native Win32 full-desktop selection overlay implementation.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use riftshot_core::capture_math::DisplayGeometry;
    use riftshot_core::image_buf::RgbaImage;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
        PAINTSTRUCT, SRCCOPY, StretchDIBits,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        VK_DOWN, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW,
        IDC_CROSS, LoadCursorW, MSG, PostQuitMessage, RegisterClassW, SW_SHOW, ShowWindow,
        TranslateMessage, WM_DESTROY, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        WS_VISIBLE,
    };

    use super::{OverlayState, WinOverlayAction};
    use crate::screen::{
        compute_virtual_desktop_bounds, rgba_to_bgra, to_wide_null,
        win32::{capture_virtual_rect_rgba, enumerate_monitors},
    };

    /// Mutable modal state held during an active Win32 capture overlay session.
    struct ActiveOverlay {
        state: OverlayState,
        framebuffer: RgbaImage,
        bgra_cache: Vec<u8>,
        default_action: WinOverlayAction,
        confirmed: Option<(RgbaImage, WinOverlayAction)>,
    }

    thread_local! {
        static CURRENT_OVERLAY: RefCell<Option<ActiveOverlay>> = const { RefCell::new(None) };
    }

    /// Captures the full Windows virtual desktop and runs a modal borderless selection overlay.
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
        let monitors = enumerate_monitors()?;
        let vbounds = compute_virtual_desktop_bounds(&monitors)
            .ok_or_else(|| anyhow!("no virtual desktop bounds"))?;
        let fb = capture_virtual_rect_rgba(vbounds.x, vbounds.y, vbounds.width, vbounds.height)?;
        let bgra_cache = rgba_to_bgra(&fb);

        let geom = DisplayGeometry::new(
            f64::from(vbounds.x),
            f64::from(vbounds.y),
            f64::from(vbounds.width),
            f64::from(vbounds.height),
            1.0,
        );

        CURRENT_OVERLAY.with(|slot| {
            *slot.borrow_mut() = Some(ActiveOverlay {
                state: OverlayState::new(geom),
                framebuffer: fb,
                bgra_cache,
                default_action,
                confirmed: None,
            });
        });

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
            // SAFETY: `LoadCursorW` accepts standard `IDC_CROSS` system cursor resource.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_CROSS) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: `wc` is fully initialized with static window procedure.
        unsafe { RegisterClassW(&wc) };

        let title = to_wide_null("RiftShot Capture Overlay");
        // SAFETY: Valid registered class name and virtual desktop bounds.
        let hwnd = unsafe {
            CreateWindowExW(
                WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_VISIBLE,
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
            CURRENT_OVERLAY.with(|slot| *slot.borrow_mut() = None);
            return Err(anyhow!("CreateWindowExW failed for overlay"));
        }

        // SAFETY: Valid `hwnd` created above.
        unsafe { ShowWindow(hwnd, SW_SHOW) };

        // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: Standard Win32 modal message pump for this thread's overlay window.
        while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
            // SAFETY: Translating and dispatching received message.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let result =
            CURRENT_OVERLAY.with(|slot| slot.borrow_mut().take().and_then(|o| o.confirmed));
        Ok(result)
    }

    /// Win32 window procedure handling painting, mouse selection, arrow fine-tuning, Space pan, `Enter`, and `Esc`.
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
    /// // Registered on `WNDCLASSW::lpfnWndProc`.
    /// ```
    unsafe extern "system" fn overlay_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let low_x = (lparam & 0xFFFF) as i16 as f64;
        let low_y = ((lparam >> 16) & 0xFFFF) as i16 as f64;

        match msg {
            WM_LBUTTONDOWN => {
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ref mut ov) = *slot.borrow_mut() {
                        ov.state.pointer_down(
                            ov.state.display.origin_x + low_x,
                            ov.state.display.origin_y + low_y,
                        );
                    }
                });
                // SAFETY: Repaint overlay with updated selection.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_MOUSEMOVE => {
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ref mut ov) = *slot.borrow_mut() {
                        ov.state.pointer_move(
                            ov.state.display.origin_x + low_x,
                            ov.state.display.origin_y + low_y,
                        );
                    }
                });
                // SAFETY: Repaint overlay with updated selection.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_LBUTTONUP => {
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ref mut ov) = *slot.borrow_mut() {
                        ov.state.pointer_up();
                    }
                });
                // SAFETY: Repaint overlay.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_LBUTTONDBLCLK => {
                let done = CURRENT_OVERLAY.with(|slot| {
                    if let Some(ref mut ov) = *slot.borrow_mut()
                        && let Ok(cropped) = ov.state.crop_selection(&ov.framebuffer)
                    {
                        ov.confirmed = Some((cropped, ov.default_action));
                        return true;
                    }
                    false
                });
                if done {
                    // SAFETY: Destroy overlay window upon confirmation.
                    unsafe { DestroyWindow(hwnd) };
                }
                0
            }
            WM_KEYDOWN => {
                let vk = wparam as u16;
                if vk == VK_ESCAPE {
                    // SAFETY: Cancel and close overlay window.
                    unsafe { DestroyWindow(hwnd) };
                    return 0;
                }
                if vk == VK_RETURN {
                    let done = CURRENT_OVERLAY.with(|slot| {
                        if let Some(ref mut ov) = *slot.borrow_mut()
                            && let Ok(cropped) = ov.state.crop_selection(&ov.framebuffer)
                        {
                            ov.confirmed = Some((cropped, ov.default_action));
                            return true;
                        }
                        false
                    });
                    if done {
                        // SAFETY: Destroy overlay window upon confirmation.
                        unsafe { DestroyWindow(hwnd) };
                    }
                    return 0;
                }
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ref mut ov) = *slot.borrow_mut() {
                        if vk == VK_SPACE {
                            ov.state.set_space_panning(true);
                        } else if vk == VK_LEFT {
                            let _ = ov.state.nudge_pixels(-1, 0);
                        } else if vk == VK_RIGHT {
                            let _ = ov.state.nudge_pixels(1, 0);
                        } else if vk == VK_UP {
                            let _ = ov.state.nudge_pixels(0, -1);
                        } else if vk == VK_DOWN {
                            let _ = ov.state.nudge_pixels(0, 1);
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
                        if let Some(ref mut ov) = *slot.borrow_mut() {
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
                    if let Some(ref ov) = *slot.borrow() {
                        let w = ov.framebuffer.width() as i32;
                        let h = ov.framebuffer.height() as i32;
                        // Dim outside selection in a fast scanline copy for crisp Win32 GDI presentation
                        let mut frame = ov.bgra_cache.clone();
                        let sel = ov.state.selection();
                        for py in 0..h {
                            for px in 0..w {
                                let inside = sel.is_some_and(|s| {
                                    let lx = f64::from(px) + ov.state.display.origin_x;
                                    let ly = f64::from(py) + ov.state.display.origin_y;
                                    lx >= s.x && lx <= s.right() && ly >= s.y && ly <= s.bottom()
                                });
                                let off = ((py as usize) * (w as usize) + (px as usize)) * 4;
                                if !inside {
                                    frame[off] /= 2;
                                    frame[off + 1] /= 2;
                                    frame[off + 2] /= 2;
                                }
                            }
                        }
                        // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
                        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
                        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                        bmi.bmiHeader.biWidth = w;
                        bmi.bmiHeader.biHeight = -h;
                        bmi.bmiHeader.biPlanes = 1;
                        bmi.bmiHeader.biBitCount = 32;
                        bmi.bmiHeader.biCompression = BI_RGB;
                        // SAFETY: `frame` has exact `w * h * 4` BGRA bytes matching `bmi`.
                        unsafe {
                            StretchDIBits(
                                hdc,
                                0,
                                0,
                                w,
                                h,
                                0,
                                0,
                                w,
                                h,
                                frame.as_ptr().cast(),
                                &bmi,
                                DIB_RGB_COLORS,
                                SRCCOPY,
                            );
                        }
                    }
                });
                // SAFETY: Completes `BeginPaint`.
                unsafe { EndPaint(hwnd, &ps) };
                0
            }
            WM_DESTROY => {
                // SAFETY: Exit modal overlay message loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // SAFETY: Default Win32 message handling.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }
}
