//! Windows macOS-aligned modern annotation editor controller, multi-tab workspace, and native Win32 Editor window.

#[cfg(windows)]
mod canvas_zoom;
mod selection;
#[cfg(test)]
mod tests;
mod tool;
#[cfg(windows)]
pub mod win32;
#[cfg(windows)]
mod win32_actions;
#[cfg(windows)]
mod win32_canvas;
#[cfg(windows)]
mod win32_geom;
#[cfg(windows)]
mod win32_paint;
mod workspace;
pub use crate::stitcher::WinStitchController;
use riftshot_core::annotate::{
    AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, LineStyle, Point2D,
    RasterTextBitmap,
};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
pub use tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES, WinEditorTool};
pub use workspace::{WinEditorTab, WinEditorWorkspace};

/// Portable controller wrapping [`AnnotationSession`] for one tab inside the Windows annotation editor.
#[derive(Debug)]
pub struct WinEditorController {
    session: AnnotationSession,
    tool: WinEditorTool,
    color: RgbaColor,
    stroke_width: f32,
    line_style: LineStyle,
    font_family: Option<String>,
    font_size: f32,
    selected_id: Option<u64>,
    extra_ids: Vec<u64>,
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
            line_style: LineStyle::Solid,
            font_family: None,
            font_size: 20.0,
            selected_id: None,
            extra_ids: Vec::new(),
        }
    }

    /// Returns the base screenshot dimensions `(width, height)` in pixels.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `(u32, u32)` - Image `(width, height)`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.image_dimensions(), (120, 80));
    /// ```
    #[must_use]
    pub fn image_dimensions(&self) -> (u32, u32) {
        let base = self.session.base_image();
        (base.width(), base.height())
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

    /// Returns the active stroke/fill/text color.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Active annotation color.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_color(RgbaColor::rgb(0, 120, 255));
    /// assert_eq!(ctrl.color(), RgbaColor::rgb(0, 120, 255));
    /// ```
    #[must_use]
    pub const fn color(&self) -> RgbaColor {
        self.color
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

    /// Returns the active stroke thickness in pixels.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `f32` - Active stroke thickness.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_stroke_width(5.0);
    /// assert_eq!(ctrl.stroke_width(), 5.0);
    /// ```
    #[must_use]
    pub const fn stroke_width(&self) -> f32 {
        self.stroke_width
    }

    /// Updates active stroke thickness independently of text font size.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `stroke_width` - Stroke width in pixels (`1.0..=64.0`).
    ///
    /// # Returns
    /// * `()` - Updates active stroke width.
    ///
    /// # Errors / Exceptions
    /// * None. Clamps invalid values safely.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_stroke_width(8.0);
    /// assert_eq!(ctrl.stroke_width(), 8.0);
    /// assert_eq!(ctrl.font_size(), 20.0);
    /// ```
    pub fn set_stroke_width(&mut self, stroke_width: f32) {
        self.stroke_width = stroke_width.clamp(1.0, 64.0);
    }

    /// Updates the active dash style.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `line_style` - New dash style.
    ///
    /// # Returns
    /// * `()` - Updates active dash style.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LineStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_line_style(LineStyle::Dashed);
    /// ```
    pub fn set_line_style(&mut self, line_style: LineStyle) {
        self.line_style = line_style;
    }

    /// Returns the active text font family (`None` selects the platform default font).
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<&str>` - Selected font family name.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_font_family(Some("Consolas".to_string()));
    /// assert_eq!(ctrl.font_family(), Some("Consolas"));
    /// ```
    #[must_use]
    pub fn font_family(&self) -> Option<&str> {
        self.font_family.as_deref()
    }

    /// Updates the active text font family (`None` or blank selects the system default font).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `font_family` - Optional font family name.
    ///
    /// # Returns
    /// * `()` - Updates active font family.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_font_family(Some("Georgia".to_string()));
    /// assert_eq!(ctrl.font_family(), Some("Georgia"));
    /// ```
    pub fn set_font_family(&mut self, font_family: Option<String>) {
        self.font_family = font_family
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }

    /// Returns the active text / step badge font size in pixels.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `f32` - Active font size.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.font_size(), 20.0);
    /// ```
    #[must_use]
    pub const fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Updates active text / step badge font size independently of stroke width.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `font_size` - Font height in pixels (`8.0..=200.0`).
    ///
    /// # Returns
    /// * `()` - Updates active font size.
    ///
    /// # Errors / Exceptions
    /// * None. Clamps invalid values safely.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_font_size(36.0);
    /// assert_eq!(ctrl.font_size(), 36.0);
    /// assert_eq!(ctrl.stroke_width(), 3.0);
    /// ```
    pub fn set_font_size(&mut self, font_size: f32) {
        self.font_size = font_size.clamp(8.0, 200.0);
    }

    /// Returns text content & style metadata if the currently selected annotation is an [`AnnotationKind::Text`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<(String, Option<String>, f32, RgbaColor)>` - `(text, font_family, font_size, color)` of the selected Text item.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Text);
    /// ctrl.set_font_family(Some("Arial".to_string()));
    /// ctrl.set_font_size(28.0);
    /// ctrl.commit_drag(Point2D::new(20.0, 20.0), Point2D::new(20.0, 20.0), Some("Hello".into())).unwrap();
    /// let (txt, fam, size, _) = ctrl.selected_text_style().unwrap();
    /// assert_eq!(txt, "Hello");
    /// assert_eq!(fam.as_deref(), Some("Arial"));
    /// assert_eq!(size, 28.0);
    /// ```
    #[must_use]
    pub fn selected_text_style(&self) -> Option<(String, Option<String>, f32, RgbaColor)> {
        let sel_id = self.selected_id?;
        self.session
            .items()
            .iter()
            .find(|it| it.id == sel_id)
            .and_then(|it| match &it.kind {
                AnnotationKind::Text {
                    text,
                    font_family,
                    font_size,
                    text_color,
                    ..
                } => Some((text.clone(), font_family.clone(), *font_size, *text_color)),
                _ => None,
            })
    }

    /// Updates the currently selected [`AnnotationKind::Text`] item with the controller's active font family,
    /// font size, color, and freshly rasterized glyph bitmap, recording an undo step.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `raster_bitmap` - Optional freshly rasterized native glyph bitmap for the new style.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if a selected Text annotation existed and was updated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidAnnotation`] if the updated annotation fails validation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Text);
    /// ctrl.commit_drag(Point2D::new(10.0, 10.0), Point2D::new(10.0, 10.0), Some("Hi".into())).unwrap();
    /// ctrl.set_font_family(Some("Georgia".to_string()));
    /// ctrl.set_font_size(32.0);
    /// assert!(ctrl.apply_style_to_selected_text(None).unwrap());
    /// assert_eq!(ctrl.selected_text_style().unwrap().2, 32.0);
    /// ```
    pub fn apply_style_to_selected_text(
        &mut self,
        raster_bitmap: Option<RasterTextBitmap>,
    ) -> CoreResult<bool> {
        let Some(sel_id) = self.selected_id else {
            return Ok(false);
        };
        let existing = self
            .session
            .items()
            .iter()
            .find(|it| it.id == sel_id)
            .and_then(|it| match &it.kind {
                AnnotationKind::Text {
                    x,
                    y,
                    text,
                    background_color,
                    padding,
                    corner_radius,
                    ..
                } => Some((
                    *x,
                    *y,
                    text.clone(),
                    *background_color,
                    *padding,
                    *corner_radius,
                )),
                _ => None,
            });
        let Some((x, y, text, background_color, padding, corner_radius)) = existing else {
            return Ok(false);
        };
        let updated = AnnotationKind::Text {
            x,
            y,
            text,
            font_family: self.font_family.clone(),
            font_size: self.font_size,
            text_color: self.color,
            background_color,
            padding,
            corner_radius,
            raster_bitmap,
        };
        self.session.update_item(sel_id, updated)?;
        Ok(true)
    }

    /// Returns the next auto-incrementing step badge number (`1, 2, 3...`).
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `u32` - Next step number assigned to a newly placed step badge.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.next_step_number(), 1);
    /// ```
    #[must_use]
    pub const fn next_step_number(&self) -> u32 {
        self.session.next_step_number()
    }

    /// Returns the currently selected annotation ID, if any.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<u64>` - Selected annotation ID.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(ctrl.selected_id().is_none());
    /// ```
    #[must_use]
    pub const fn selected_id(&self) -> Option<u64> {
        self.selected_id
    }

    /// Returns how many annotations are currently selected (anchor + shift-click extras).
    ///
    /// # Arguments
    /// * `&self` - Immutable controller.
    ///
    /// # Returns
    /// * `usize` - Selected annotation count; `0` when nothing is selected.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.selected_count(), 0);
    /// ```
    #[must_use]
    pub fn selected_count(&self) -> usize {
        if self.selected_id.is_some() {
            1 + self.extra_ids.len()
        } else {
            0
        }
    }

    /// Hit-tests the top-most annotation under `(x, y)` and updates the active selection.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `x` - Image pixel X coordinate.
    /// * `y` - Image pixel Y coordinate.
    ///
    /// # Returns
    /// * `Option<u64>` - Newly selected annotation ID, or `None` if background was clicked.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible hit test.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::StepNumber);
    /// let id = ctrl.commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None).unwrap();
    /// assert_eq!(ctrl.select_at(40.0, 40.0), id);
    /// ```
    pub fn select_at(&mut self, x: f32, y: f32) -> Option<u64> {
        self.selected_id = self.session.hit_test(x, y, 8.0);
        self.selected_id
    }

    /// Moves the currently selected annotation by `(dx, dy)` pixels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `dx` - Horizontal delta in image pixels.
    /// * `dy` - Vertical delta in image pixels.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if a selected annotation was moved.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if selected ID is stale.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::StepNumber);
    /// ctrl.commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None).unwrap();
    /// assert!(ctrl.move_selected(10.0, -5.0).unwrap());
    /// ```
    pub fn move_selected(&mut self, dx: f32, dy: f32) -> CoreResult<bool> {
        selection::move_selected(self, dx, dy)
    }

    /// Opens a pointer-drag undo group for the active annotation session.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - The session records one undo step for the following moves.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(8, 8, RgbaColor::white()).unwrap());
    /// ctrl.begin_move_gesture();
    /// ```
    pub fn begin_move_gesture(&mut self) {
        self.session.begin_gesture();
    }

    /// Closes the pointer-drag undo group opened by [`Self::begin_move_gesture`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - Later edits record their own undo steps.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(8, 8, RgbaColor::white()).unwrap());
    /// ctrl.end_move_gesture();
    /// ```
    pub fn end_move_gesture(&mut self) {
        self.session.end_gesture();
    }

    /// Commits a two-point pointer drag gesture `(start -> end)` according to the currently selected tool.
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
        self.commit_stroke(&[start, end], text, None)
    }

    /// Commits a multi-point stroke gesture according to the currently selected [`WinEditorTool`].
    ///
    /// Supports freehand polyline strokes (`Highlighter`, `MosaicBrush`, `BlurBrush`), geometric
    /// shapes, auto-incrementing step badges, and optional GDI-rasterized Unicode/CJK text bitmaps.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `points` - Ordered stroke points in image pixel coordinates (`len >= 1`).
    /// * `text` - Optional UTF-8 annotation text for [`WinEditorTool::Text`].
    /// * `raster_bitmap` - Optional native pre-rasterized RGBA glyph bitmap for CJK/system fonts.
    ///
    /// # Returns
    /// * `CoreResult<Option<u64>>` - Assigned annotation ID, or `None` if gesture was too small or in Select mode.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidAnnotation`] if annotation parameters are invalid.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::MosaicBrush);
    /// let id = ctrl
    ///     .commit_stroke(&[Point2D::new(10.0, 10.0), Point2D::new(40.0, 30.0)], None, None)
    ///     .unwrap();
    /// assert_eq!(id, Some(1));
    /// ```
    #[rustfmt::skip]
    pub fn commit_stroke(
        &mut self,
        points: &[Point2D],
        text: Option<String>,
        raster_bitmap: Option<RasterTextBitmap>,
    ) -> CoreResult<Option<u64>> {
        let Some(&start) = points.first() else {
            return Ok(None);
        };
        let end = points.last().copied().unwrap_or(start);
        let x = start.x.min(end.x);
        let y = start.y.min(end.y);
        let raw_w = (end.x - start.x).abs();
        let raw_h = (end.y - start.y).abs();
        let w = raw_w.max(2.0);
        let h = raw_h.max(2.0);
        if self.tool == WinEditorTool::Crop { return tool::apply_editor_crop(&mut self.session, &mut self.selected_id, x, y, raw_w, raw_h); }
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
            WinEditorTool::Rect => {
                if raw_w < 2.0 && raw_h < 2.0 {
                    return Ok(None);
                }
                AnnotationKind::Rect {
                    x,
                    y,
                    width: w,
                    height: h,
                    stroke_color: self.color,
                    stroke_width: self.stroke_width,
                    fill_color: None,
                    line_style: self.line_style,
                    corner_radius: 0.0,
                }
            }
            WinEditorTool::RoundedRect => {
                if raw_w < 2.0 && raw_h < 2.0 {
                    return Ok(None);
                }
                AnnotationKind::Rect {
                    x,
                    y,
                    width: w,
                    height: h,
                    stroke_color: self.color,
                    stroke_width: self.stroke_width,
                    fill_color: None,
                    line_style: self.line_style,
                    corner_radius: 10.0,
                }
            }
            WinEditorTool::Ellipse => {
                if raw_w < 2.0 && raw_h < 2.0 {
                    return Ok(None);
                }
                AnnotationKind::Ellipse {
                    x,
                    y,
                    width: w,
                    height: h,
                    stroke_color: self.color,
                    stroke_width: self.stroke_width,
                    fill_color: None,
                    line_style: self.line_style,
                }
            }
            WinEditorTool::Line => {
                if raw_w < 1.5 && raw_h < 1.5 {
                    return Ok(None);
                }
                AnnotationKind::Line {
                    start,
                    end,
                    color: self.color,
                    stroke_width: self.stroke_width,
                }
            }
            WinEditorTool::Arrow => {
                if raw_w < 1.5 && raw_h < 1.5 {
                    return Ok(None);
                }
                AnnotationKind::Arrow {
                    start,
                    end,
                    color: self.color,
                    stroke_width: self.stroke_width,
                    head_length: (self.stroke_width * 5.0).max(14.0),
                    head_width: (self.stroke_width * 3.6).max(10.0),
                }
            }
            WinEditorTool::Pen => AnnotationKind::Pen {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                color: self.color,
                stroke_width: self.stroke_width,
            },
            WinEditorTool::Eraser => AnnotationKind::Eraser {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                stroke_width: self.stroke_width.max(8.0),
            },
            WinEditorTool::Highlighter => AnnotationKind::Highlighter {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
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
                text: text.unwrap_or_else(|| crate::state::wtr("editor.default_note").to_string()),
                font_family: self.font_family.clone(),
                font_size: self.font_size,
                text_color: self.color,
                background_color: Some(RgbaColor::new(255, 252, 230, 225)),
                padding: 6.0,
                corner_radius: 4.0,
                raster_bitmap,
            },
            WinEditorTool::MosaicRect => {
                if raw_w < 4.0 || raw_h < 4.0 {
                    return Ok(None);
                }
                AnnotationKind::MosaicRect {
                    x,
                    y,
                    width: raw_w,
                    height: raw_h,
                    block_size: (self.stroke_width.round() as u32).clamp(2, 32),
                }
            }
            WinEditorTool::MosaicBrush => AnnotationKind::MosaicBrush {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                radius: self.stroke_width.max(8.0),
                block_size: (self.stroke_width.round() as u32).clamp(2, 32),
            },
            WinEditorTool::BlurRect => {
                if raw_w < 4.0 || raw_h < 4.0 {
                    return Ok(None);
                }
                AnnotationKind::BlurRect {
                    x,
                    y,
                    width: raw_w,
                    height: raw_h,
                    radius: (self.stroke_width.round() as u32).clamp(1, 32),
                }
            }
            WinEditorTool::BlurBrush => AnnotationKind::BlurBrush {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                brush_radius: self.stroke_width.max(8.0),
                blur_radius: (self.stroke_width.round() as u32).clamp(1, 32),
            },
            WinEditorTool::Spotlight => {
                if raw_w < 4.0 || raw_h < 4.0 {
                    return Ok(None);
                }
                AnnotationKind::Spotlight {
                    x,
                    y,
                    width: raw_w,
                    height: raw_h,
                    mask_color: RgbaColor::new(0, 0, 0, 90),
                }
            }
            WinEditorTool::Mask => {
                if raw_w < 4.0 || raw_h < 4.0 {
                    return Ok(None);
                }
                AnnotationKind::Mask {
                    x,
                    y,
                    width: raw_w,
                    height: raw_h,
                    mask_color: RgbaColor::new(0, 0, 0, 120),
                }
            }
            WinEditorTool::Crop => unreachable!("crop returns before the kind match"),
        };

        let id = self.session.add_item(kind)?;
        self.selected_id = Some(id);
        Ok(Some(id))
    }

    /// Undoes the most recent annotation edit.
    /// Drops the selection when that annotation is no longer in the session.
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
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.undo());
    /// ```
    pub fn undo(&mut self) -> bool {
        let changed = self.session.undo();
        self.selected_id = self
            .selected_id
            .filter(|id| self.session.items().iter().any(|item| item.id == *id));
        changed
    }

    /// Redoes the most recently undone annotation edit.
    /// Drops the selection when that annotation is no longer in the session.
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
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.redo());
    /// ```
    pub fn redo(&mut self) -> bool {
        let changed = self.session.redo();
        self.selected_id = self
            .selected_id
            .filter(|id| self.session.items().iter().any(|item| item.id == *id));
        changed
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
