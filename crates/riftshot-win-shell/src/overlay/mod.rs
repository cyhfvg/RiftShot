//! Interactive Windows rectangular selection overlay state machine and double-buffered Win32 full-desktop overlay window.

#[cfg(windows)]
mod pick;
#[cfg(windows)]
pub mod win32;
#[cfg(windows)]
mod win32_buffers;
#[cfg(windows)]
mod win32_paint;

use riftshot_core::capture_math::{
    DisplayGeometry, LogicalRect, PhysicalRect, ResizeHandle, apply_handle_resize,
    crop_display_rgba, hit_test_selection_handle, logical_to_physical, normalize_drag_rect,
    nudge_logical_rect, pan_logical_rect,
};
use riftshot_core::error::{CoreError, CoreResult};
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
    /// Keep the cropped image in an always-on-top window.
    Pin,
}

/// How the frozen overlay chooses a rectangle before the user confirms.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayPickMode {
    /// Drag a rectangle. Existing behavior.
    Region,
    /// Highlight the front-most window under the pointer.
    Window,
    /// Highlight the tightest visible control inside that window.
    Control,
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

    /// Preloads (or clears) the selection rectangle before the user starts dragging.
    ///
    /// Used by the repeat-last-region workflow so Enter immediately re-captures the previous box.
    /// The rectangle is clamped to this overlay's display bounds.
    ///
    /// # Arguments
    /// * `&mut self` - Overlay state to update.
    /// * `selection` - Preset rectangle in logical coordinates, or `None` to clear it.
    ///
    /// # Returns
    /// * `()` - Stores the clamped selection.
    ///
    /// # Errors / Exceptions
    /// * None. `None` always clears the selection.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect};
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.set_selection(Some(LogicalRect::new(10.0, 20.0, 100.0, 80.0)));
    /// assert_eq!(state.selection().unwrap().width, 100.0);
    /// ```
    pub fn set_selection(&mut self, selection: Option<LogicalRect>) {
        self.selection = selection.map(|rect| {
            let bounds = self.display.logical_bounds();
            let x0 = rect.x.clamp(bounds.x, bounds.right());
            let y0 = rect.y.clamp(bounds.y, bounds.bottom());
            let x1 = (rect.x + rect.width).clamp(bounds.x, bounds.right());
            let y1 = (rect.y + rect.height).clamp(bounds.y, bounds.bottom());
            normalize_drag_rect(x0, y0, x1, y1)
        });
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

    /// Replaces the selection with a hovered window or control rectangle.
    ///
    /// Cancels any in-progress drag. Rectangles that fall outside the display, or that are
    /// smaller than one logical pixel after clipping, clear the selection.
    ///
    /// # Arguments
    /// * `rect` - Candidate rectangle in display logical space, or `None` to clear.
    ///
    /// # Returns
    /// * `()` - Updates `selection`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect};
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 800.0, 600.0, 1.0));
    /// state.set_hover_selection(Some(LogicalRect::new(10.0, 10.0, 40.0, 30.0)));
    /// assert_eq!(state.selection().unwrap().width, 40.0);
    /// ```
    pub fn set_hover_selection(&mut self, rect: Option<LogicalRect>) {
        self.drag_mode = DragMode::Idle;
        let bounds = self.display.logical_bounds();
        self.selection = rect.and_then(|rect| {
            let left = rect.x.max(bounds.x);
            let top = rect.y.max(bounds.y);
            let right = (rect.x + rect.width).min(bounds.right());
            let bottom = (rect.y + rect.height).min(bounds.bottom());
            let width = right - left;
            let height = bottom - top;
            if width < 1.0 || height < 1.0 {
                None
            } else {
                Some(LogicalRect::new(left, top, width, height))
            }
        });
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
        let sel = self.selection.ok_or(CoreError::EmptySelection)?;
        crop_display_rgba(framebuffer, self.display, sel)
    }

    /// Returns the active selection as a physical pixel rectangle inside the captured desktop.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * `CoreResult<PhysicalRect>` - Selection mapped through the display origin and scale.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::EmptySelection`] when no selection exists or it is empty.
    /// * Returns the geometry error from [`logical_to_physical`] when the display or selection is invalid.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 100.0, 50.0, 2.0));
    /// state.pointer_down(10.0, 10.0);
    /// state.pointer_move(40.0, 30.0);
    /// state.pointer_up();
    /// let rect = state.selection_physical().unwrap();
    /// assert_eq!((rect.width, rect.height), (60, 40));
    /// ```
    pub fn selection_physical(&self) -> CoreResult<PhysicalRect> {
        let sel = self.selection.ok_or(CoreError::EmptySelection)?;
        logical_to_physical(self.display, sel)
    }

    /// Returns the cursor position as a physical pixel inside the captured desktop.
    ///
    /// # Arguments
    /// * `&self` - Overlay state reference.
    ///
    /// # Returns
    /// * `Option<(u32, u32)>` - `(x, y)` in framebuffer pixels, or `None` when the cursor is above or left of the display.
    ///
    /// # Errors / Exceptions
    /// * None. A negative pixel coordinate returns `None`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    /// use riftshot_win_shell::overlay::OverlayState;
    ///
    /// let mut state = OverlayState::new(DisplayGeometry::new(0.0, 0.0, 100.0, 100.0, 1.0));
    /// state.pointer_move(10.0, 20.0);
    /// assert_eq!(state.cursor_pixel(), Some((10, 20)));
    /// ```
    #[must_use]
    pub fn cursor_pixel(&self) -> Option<(u32, u32)> {
        let px = ((self.cursor_x - self.display.origin_x) * self.display.scale_factor).round();
        let py = ((self.cursor_y - self.display.origin_y) * self.display.scale_factor).round();
        if px < 0.0 || py < 0.0 {
            return None;
        }
        Some((px as u32, py as u32))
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
        let (px, py) = self.cursor_pixel()?;
        framebuffer.pixel(px, py)
    }
}
