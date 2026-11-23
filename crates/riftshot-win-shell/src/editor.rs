//! Windows `FastStone`-style annotation editor and multi-image stitcher controllers + Win32 native UI.

use riftshot_core::annotate::{
    AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, Point2D,
};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use riftshot_core::stitch::{StitchConfig, StitchPlan, StitchQueue};

/// Active annotation drawing tool in the Windows thin shell editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WinEditorTool {
    /// Click to select, drag to move, or delete existing annotations.
    Select,
    /// Axis-aligned rectangle outline.
    Rect,
    /// Rounded-corner rectangle outline.
    RoundedRect,
    /// Ellipse outline.
    Ellipse,
    /// Straight line segment.
    Line,
    /// Directional arrow.
    Arrow,
    /// Semi-transparent fluorescent highlighter stroke.
    Highlighter,
    /// Auto-incrementing numbered step badge (`1, 2, 3...`).
    StepNumber,
    /// Text annotation box.
    Text,
    /// Rectangular mosaic redaction.
    MosaicRect,
    /// Rectangular blur redaction.
    BlurRect,
}

/// Portable controller wrapping [`AnnotationSession`] for the Windows `FastStone`-style editor window.
#[derive(Debug)]
pub struct WinEditorController {
    session: AnnotationSession,
    tool: WinEditorTool,
    color: RgbaColor,
    stroke_width: f32,
    font_size: f32,
    selected_id: Option<u64>,
}

impl WinEditorController {
    /// Creates a new [`WinEditorController`] around a captured screenshot bitmap.
    ///
    /// # Arguments
    /// * `image` - Captured RGBA8 screenshot.
    ///
    /// # Returns
    /// * [`WinEditorController`] - Initialized controller with 50-step Undo/Redo history.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(100, 80, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.tool(), WinEditorTool::Arrow);
    /// ```
    #[must_use]
    pub fn new(image: RgbaImage) -> Self {
        Self {
            session: AnnotationSession::new(image, DEFAULT_MAX_HISTORY),
            tool: WinEditorTool::Arrow,
            color: RgbaColor::rgb(235, 55, 50),
            stroke_width: 3.0,
            font_size: 20.0,
            selected_id: None,
        }
    }

    /// Returns the currently active [`WinEditorTool`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`WinEditorTool`] - Active drawing tool.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::StepNumber);
    /// assert_eq!(ctrl.tool(), WinEditorTool::StepNumber);
    /// ```
    #[must_use]
    pub const fn tool(&self) -> WinEditorTool {
        self.tool
    }

    /// Switches the active drawing tool.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `tool` - Newly selected tool.
    ///
    /// # Returns
    /// * `()` - Updates active tool.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible setter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::MosaicRect);
    /// ```
    pub fn set_tool(&mut self, tool: WinEditorTool) {
        self.tool = tool;
    }

    /// Updates the active stroke/fill/text color.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New RGBA color.
    ///
    /// # Returns
    /// * `()` - Updates active color.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible setter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_color(RgbaColor::rgb(0, 120, 255));
    /// ```
    pub fn set_color(&mut self, color: RgbaColor) {
        self.color = color;
    }

    /// Commits a pointer drag gesture `(start -> end)` according to the currently selected tool.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `start` - Gesture start pixel coordinate.
    /// * `end` - Gesture end pixel coordinate.
    /// * `text` - Optional text string used when `tool == WinEditorTool::Text`.
    ///
    /// # Returns
    /// * `CoreResult<Option<u64>>` - Assigned annotation ID, or `None` in Select mode.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidAnnotation`] if geometry is invalid.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Rect);
    /// let id = ctrl.commit_drag(Point2D::new(10.0, 10.0), Point2D::new(60.0, 50.0), None).unwrap();
    /// assert_eq!(id, Some(1));
    /// ```
    pub fn commit_drag(
        &mut self,
        start: Point2D,
        end: Point2D,
        text: Option<String>,
    ) -> CoreResult<Option<u64>> {
        let x = start.x.min(end.x);
        let y = start.y.min(end.y);
        let w = (end.x - start.x).abs().max(2.0);
        let h = (end.y - start.y).abs().max(2.0);

        let kind = match self.tool {
            WinEditorTool::Select => {
                self.selected_id = self.session.hit_test(start.x, start.y, 8.0);
                if let Some(id) = self.selected_id {
                    let dx = end.x - start.x;
                    let dy = end.y - start.y;
                    if dx.abs() > 0.5 || dy.abs() > 0.5 {
                        self.session.move_item(id, dx, dy)?;
                    }
                }
                return Ok(self.selected_id);
            }
            WinEditorTool::Rect => AnnotationKind::Rect {
                x,
                y,
                width: w,
                height: h,
                stroke_color: self.color,
                stroke_width: self.stroke_width,
                fill_color: None,
                corner_radius: 0.0,
            },
            WinEditorTool::RoundedRect => AnnotationKind::Rect {
                x,
                y,
                width: w,
                height: h,
                stroke_color: self.color,
                stroke_width: self.stroke_width,
                fill_color: None,
                corner_radius: 10.0,
            },
            WinEditorTool::Ellipse => AnnotationKind::Ellipse {
                x,
                y,
                width: w,
                height: h,
                stroke_color: self.color,
                stroke_width: self.stroke_width,
                fill_color: None,
            },
            WinEditorTool::Line => AnnotationKind::Line {
                start,
                end,
                color: self.color,
                stroke_width: self.stroke_width,
            },
            WinEditorTool::Arrow => AnnotationKind::Arrow {
                start,
                end,
                color: self.color,
                stroke_width: self.stroke_width,
                head_length: (self.stroke_width * 5.0).max(14.0),
                head_width: (self.stroke_width * 3.6).max(10.0),
            },
            WinEditorTool::Highlighter => AnnotationKind::Highlighter {
                points: vec![start, end],
                color: RgbaColor::new(self.color.r, self.color.g, self.color.b, 145),
                stroke_width: (self.stroke_width * 4.5).max(14.0),
            },
            WinEditorTool::StepNumber => AnnotationKind::StepNumber {
                center: start,
                number: 0,
                radius: (self.font_size * 0.72).max(13.0),
                fill_color: self.color,
                text_color: RgbaColor::white(),
                border_color: Some(RgbaColor::white()),
                font_size: self.font_size,
            },
            WinEditorTool::Text => AnnotationKind::Text {
                x: start.x,
                y: start.y,
                text: text.unwrap_or_else(|| "Note".to_string()),
                font_size: self.font_size,
                text_color: self.color,
                background_color: Some(RgbaColor::new(255, 252, 230, 225)),
                padding: 6.0,
                corner_radius: 4.0,
                raster_bitmap: None,
            },
            WinEditorTool::MosaicRect => AnnotationKind::MosaicRect {
                x,
                y,
                width: w,
                height: h,
                block_size: 10,
            },
            WinEditorTool::BlurRect => AnnotationKind::BlurRect {
                x,
                y,
                width: w,
                height: h,
                radius: 8,
            },
        };

        let id = self.session.add_item(kind)?;
        self.selected_id = Some(id);
        Ok(Some(id))
    }

    /// Undoes the most recent annotation edit.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `bool` - `true` if state changed.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state update.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.undo());
    /// ```
    pub fn undo(&mut self) -> bool {
        self.session.undo()
    }

    /// Redoes the most recently undone annotation edit.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `bool` - `true` if state changed.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state update.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.redo());
    /// ```
    pub fn redo(&mut self) -> bool {
        self.session.redo()
    }

    /// Deletes the currently selected annotation, if any.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if an annotation was deleted.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if the selected ID no longer exists.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.delete_selected().unwrap());
    /// ```
    pub fn delete_selected(&mut self) -> CoreResult<bool> {
        let Some(id) = self.selected_id.take() else {
            return Ok(false);
        };
        let _ = self.session.delete_item(id)?;
        Ok(true)
    }

    /// Reorders the currently selected annotation in Z-order.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `op` - Desired [`LayerOrderOp`].
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` on success or when nothing is selected.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if selected ID is stale.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LayerOrderOp;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.reorder_selected(LayerOrderOp::BringToFront).unwrap();
    /// ```
    pub fn reorder_selected(&mut self, op: LayerOrderOp) -> CoreResult<()> {
        if let Some(id) = self.selected_id {
            self.session.reorder_item(id, op)?;
        }
        Ok(())
    }

    /// Renders and burns all annotations into a composited [`RgbaImage`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`RgbaImage`] - Composited output bitmap.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible rendering.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(20, 20, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.render().width(), 20);
    /// ```
    #[must_use]
    pub fn render(&self) -> RgbaImage {
        self.session.render_composited()
    }
}

/// Portable controller wrapping [`StitchQueue`] and [`StitchConfig`] for the Windows Stitcher window.
#[derive(Debug, Default)]
pub struct WinStitchController {
    queue: StitchQueue,
    config: StitchConfig,
}

impl WinStitchController {
    /// Creates an empty [`WinStitchController`] with default vertical centered settings.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`WinStitchController`] - Initialized stitcher state.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinStitchController;
    ///
    /// let ctrl = WinStitchController::new();
    /// assert!(ctrl.queue().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrows the underlying [`StitchQueue`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `&StitchQueue` - Queue reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinStitchController;
    ///
    /// assert_eq!(WinStitchController::new().queue().len(), 0);
    /// ```
    #[must_use]
    pub const fn queue(&self) -> &StitchQueue {
        &self.queue
    }

    /// Mutably borrows the underlying [`StitchQueue`] for add/reorder/remove/clear operations.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `&mut StitchQueue` - Mutable queue reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.queue().len(), 1);
    /// ```
    pub fn queue_mut(&mut self) -> &mut StitchQueue {
        &mut self.queue
    }

    /// Mutably borrows the active [`StitchConfig`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `&mut StitchConfig` - Mutable stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.config_mut().gap = 12;
    /// ```
    pub fn config_mut(&mut self) -> &mut StitchConfig {
        &mut self.config
    }

    /// Estimates output dimensions and checks memory safety limits before rendering.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `CoreResult<StitchPlan>` - Validated stitch layout plan.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptyStitchInput`] or
    ///   [`riftshot_core::error::CoreError::StitchMemoryLimitExceeded`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(100, 40, RgbaColor::white()).unwrap());
    /// let plan = ctrl.estimate().unwrap();
    /// assert_eq!((plan.output_width, plan.output_height), (100, 40));
    /// ```
    pub fn estimate(&self) -> CoreResult<StitchPlan> {
        self.queue.estimate(&self.config)
    }

    /// Renders all queued images into one stitched [`RgbaImage`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Stitched output image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptyStitchInput`] or
    ///   [`riftshot_core::error::CoreError::StitchMemoryLimitExceeded`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(20, 10, RgbaColor::white()).unwrap());
    /// ctrl.queue_mut().push(RgbaImage::filled(20, 15, RgbaColor::black()).unwrap());
    /// let out = ctrl.render().unwrap();
    /// assert_eq!(out.height(), 25);
    /// ```
    pub fn render(&self) -> CoreResult<RgbaImage> {
        self.queue.render(&self.config)
    }
}

/// Native Win32 editor window rendering composited images via `StretchDIBits`.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use riftshot_core::annotate::Point2D;
    use riftshot_core::image_buf::RgbaImage;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, InvalidateRect,
        PAINTSTRUCT, SRCCOPY, StretchDIBits,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetKeyState;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IDC_ARROW,
        LoadCursorW, MB_ICONERROR, MB_OK, MSG, MessageBoxW, PostQuitMessage, RegisterClassW,
        SW_SHOW, ShowWindow, TranslateMessage, WM_DESTROY, WM_KEYDOWN, WM_LBUTTONDOWN,
        WM_LBUTTONUP, WM_PAINT, WNDCLASSW, WS_OVERLAPPEDWINDOW, WS_VISIBLE,
    };

    use super::{WinEditorController, WinEditorTool};
    use crate::screen::{
        rgba_to_bgra, to_wide_null,
        win32::{copy_image_to_clipboard, save_image_dialog},
    };

    /// Active modal editor session on Windows.
    struct ActiveEditor {
        ctrl: WinEditorController,
        drag_start: Option<Point2D>,
        send_to_stitch: Option<RgbaImage>,
    }

    thread_local! {
        static CURRENT_EDITOR: RefCell<Option<ActiveEditor>> = const { RefCell::new(None) };
    }

    /// Opens a native Win32 `FastStone`-style annotation editor window for `image`.
    ///
    /// Hotkeys inside the editor window:
    /// `1` Arrow, `2` Rect, `3` `RoundedRect`, `4` Ellipse, `5` Line, `6` Highlighter,
    /// `7` `StepNumber`, `8` Mosaic, `9` Blur, `0` Select, `Ctrl+Z` Undo, `Ctrl+Y` Redo,
    /// `Ctrl+C` Copy, `Ctrl+S` Save, `Ctrl+T` Send to Stitcher.
    ///
    /// # Arguments
    /// * `image` - Captured RGBA8 screenshot to annotate.
    ///
    /// # Returns
    /// * `Result<Option<RgbaImage>>` - Returns `Some(annotated)` if user pressed `Ctrl+T` to send to stitcher, or `None` on normal close.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if Win32 window creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// if let Some(to_stitch) = open_editor_window(img)? { ... }
    /// ```
    pub fn open_editor_window(image: RgbaImage) -> Result<Option<RgbaImage>> {
        let win_w = (image.width() as i32 + 40).clamp(640, 1400);
        let win_h = (image.height() as i32 + 80).clamp(420, 960);

        CURRENT_EDITOR.with(|slot| {
            *slot.borrow_mut() = Some(ActiveEditor {
                ctrl: WinEditorController::new(image),
                drag_start: None,
                send_to_stitch: None,
            });
        });

        let class_name = to_wide_null("RiftShotWinEditorClass");
        // SAFETY: Null returns current executable module handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(editor_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Standard Win32 arrow cursor.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: Valid `WNDCLASSW` struct.
        unsafe { RegisterClassW(&wc) };

        let title = to_wide_null(
            "RiftShot Editor — [1]Arrow [2]Rect [3]Round [4]Ellipse [5]Line [6]High [7]Step [8]Mosaic [9]Blur | Ctrl+Z/Y/C/S/T",
        );
        // SAFETY: Valid class and title pointers.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100,
                100,
                win_w,
                win_h,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            CURRENT_EDITOR.with(|slot| *slot.borrow_mut() = None);
            return Err(anyhow!("CreateWindowExW failed for editor"));
        }
        // SAFETY: Valid `hwnd`.
        unsafe { ShowWindow(hwnd, SW_SHOW) };

        // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: Modal message loop for editor window.
        while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
            // SAFETY: Dispatching retrieved message.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        let stitched =
            CURRENT_EDITOR.with(|slot| slot.borrow_mut().take().and_then(|e| e.send_to_stitch));
        Ok(stitched)
    }

    /// Win32 window procedure for the annotation editor canvas.
    ///
    /// # Arguments
    /// * `hwnd` - Editor window handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the window-owning thread.
    ///
    /// # Errors / Exceptions
    /// * None. Runtime errors are presented with `MessageBoxW`.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `WNDCLASSW::lpfnWndProc`.
    /// ```
    unsafe extern "system" fn editor_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let low_x = (lparam & 0xFFFF) as i16 as f32;
        let low_y = ((lparam >> 16) & 0xFFFF) as i16 as f32;

        match msg {
            WM_LBUTTONDOWN => {
                CURRENT_EDITOR.with(|slot| {
                    if let Some(ref mut ed) = *slot.borrow_mut() {
                        ed.drag_start = Some(Point2D::new(low_x, low_y));
                    }
                });
                0
            }
            WM_LBUTTONUP => {
                CURRENT_EDITOR.with(|slot| {
                    if let Some(ref mut ed) = *slot.borrow_mut()
                        && let Some(start) = ed.drag_start.take()
                    {
                        let _ = ed.ctrl.commit_drag(start, Point2D::new(low_x, low_y), None);
                    }
                });
                // SAFETY: Trigger repaint after annotation commit.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                0
            }
            WM_KEYDOWN => {
                // SAFETY: `GetKeyState(VK_CONTROL = 0x11)` has no preconditions.
                let ctrl_down = unsafe { (GetKeyState(0x11) as u16 & 0x8000) != 0 };
                let ch = wparam as u32;
                let mut should_close = false;
                CURRENT_EDITOR.with(|slot| {
                    if let Some(ref mut ed) = *slot.borrow_mut() {
                        if ctrl_down {
                            match ch {
                                0x5A => {
                                    // Ctrl+Z Undo
                                    let _ = ed.ctrl.undo();
                                }
                                0x59 => {
                                    // Ctrl+Y Redo
                                    let _ = ed.ctrl.redo();
                                }
                                0x43 => {
                                    // Ctrl+C Copy
                                    let img = ed.ctrl.render();
                                    // SAFETY: `hwnd` is the live editor window dispatched by Win32.
                                    if let Err(err) = unsafe { copy_image_to_clipboard(hwnd, &img) }
                                    {
                                        // SAFETY: `hwnd` is the live editor window dispatched by Win32.
                                        unsafe { show_error_box(hwnd, &err.to_string()) };
                                    }
                                }
                                0x53 => {
                                    // Ctrl+S Save
                                    let img = ed.ctrl.render();
                                    // SAFETY: `hwnd` is the live editor window dispatched by Win32.
                                    let save_res =
                                        unsafe { save_image_dialog(hwnd, &img, "RiftShot.png") };
                                    if let Err(err) = save_res {
                                        // SAFETY: `hwnd` is the live editor window dispatched by Win32.
                                        unsafe { show_error_box(hwnd, &err.to_string()) };
                                    }
                                }
                                0x54 => {
                                    // Ctrl+T Send to Stitcher
                                    ed.send_to_stitch = Some(ed.ctrl.render());
                                    should_close = true;
                                }
                                _ => {}
                            }
                        } else {
                            match ch {
                                0x30 => ed.ctrl.set_tool(WinEditorTool::Select),
                                0x31 => ed.ctrl.set_tool(WinEditorTool::Arrow),
                                0x32 => ed.ctrl.set_tool(WinEditorTool::Rect),
                                0x33 => ed.ctrl.set_tool(WinEditorTool::RoundedRect),
                                0x34 => ed.ctrl.set_tool(WinEditorTool::Ellipse),
                                0x35 => ed.ctrl.set_tool(WinEditorTool::Line),
                                0x36 => ed.ctrl.set_tool(WinEditorTool::Highlighter),
                                0x37 => ed.ctrl.set_tool(WinEditorTool::StepNumber),
                                0x38 => ed.ctrl.set_tool(WinEditorTool::MosaicRect),
                                0x39 => ed.ctrl.set_tool(WinEditorTool::BlurRect),
                                0x2E => {
                                    let _ = ed.ctrl.delete_selected();
                                }
                                _ => {}
                            }
                        }
                    }
                });
                if should_close {
                    // SAFETY: Close editor window after queuing for stitcher.
                    unsafe { DestroyWindow(hwnd) };
                } else {
                    // SAFETY: Repaint canvas.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                0
            }
            WM_PAINT => {
                // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
                let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
                // SAFETY: Paired with `EndPaint`.
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                CURRENT_EDITOR.with(|slot| {
                    if let Some(ref ed) = *slot.borrow() {
                        let rendered = ed.ctrl.render();
                        let bgra = rgba_to_bgra(&rendered);
                        // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
                        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
                        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                        bmi.bmiHeader.biWidth = rendered.width() as i32;
                        bmi.bmiHeader.biHeight = -(rendered.height() as i32);
                        bmi.bmiHeader.biPlanes = 1;
                        bmi.bmiHeader.biBitCount = 32;
                        bmi.bmiHeader.biCompression = BI_RGB;
                        // SAFETY: `bgra` length matches `bmi` dimensions.
                        unsafe {
                            StretchDIBits(
                                hdc,
                                0,
                                0,
                                rendered.width() as i32,
                                rendered.height() as i32,
                                0,
                                0,
                                rendered.width() as i32,
                                rendered.height() as i32,
                                bgra.as_ptr().cast(),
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
                // SAFETY: Exits modal editor loop.
                unsafe { PostQuitMessage(0) };
                0
            }
            _ => {
                // SAFETY: Forward unhandled messages.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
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
    /// * `owner` must be either null or a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible UI call.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a valid live window handle on the UI thread.
    /// unsafe { show_error_box(hwnd, "Stitch memory limit exceeded") };
    /// ```
    pub unsafe fn show_error_box(owner: HWND, message: &str) {
        let title = to_wide_null("RiftShot Error");
        let body = to_wide_null(message);
        // SAFETY: Both UTF-16 slices are NUL-terminated and live across `MessageBoxW`.
        unsafe {
            MessageBoxW(owner, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn win_editor_and_stitch_controllers_operate_end_to_end() {
        let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
        let mut editor = WinEditorController::new(base);
        editor.set_tool(WinEditorTool::StepNumber);
        let id = editor
            .commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None)
            .expect("commit")
            .expect("id");
        assert_eq!(id, 1);

        let annotated = editor.render();
        let mut stitch = WinStitchController::new();
        stitch.config_mut().gap = 10;
        stitch.queue_mut().push(annotated.clone());
        stitch.queue_mut().push(annotated);
        let plan = stitch.estimate().expect("plan");
        assert_eq!((plan.output_width, plan.output_height), (120, 170));
        let stitched = stitch.render().expect("render");
        assert_eq!((stitched.width(), stitched.height()), (120, 170));
    }
}
