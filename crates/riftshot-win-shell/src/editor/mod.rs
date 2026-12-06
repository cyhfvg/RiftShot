//! Windows macOS-aligned modern annotation editor controller, multi-tab workspace, and native Win32 Editor window.

mod beautify;
#[cfg(windows)]
mod beautify_actions;
#[cfg(windows)]
mod canvas_zoom;
mod gesture;
#[cfg(windows)]
mod inline_text;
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
mod win32_canvas_paint;
#[cfg(windows)]
mod win32_geom;
#[cfg(windows)]
mod win32_keys;
#[cfg(windows)]
mod win32_paint;
mod workspace;
pub use crate::stitcher::WinStitchController;
pub use beautify::{WinAspectPreset, WinBackdropPreset, WinBeautifyPanel, framed_size};
use riftshot_core::annotate::{
    AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, LineStyle, Point2D,
    RasterTextBitmap, TextBoxStyle,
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
    callout_style: TextBoxStyle,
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
            callout_style: TextBoxStyle::LightCard,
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
    /// Updates the text-box preset applied to new Callout annotations.
    ///
    /// # Arguments
    /// * `style` - Bubble preset (`TransparentHalo`, `SolidPill`, or `LightCard`).
    ///
    /// # Returns
    /// * `()` - Stores the preset for the next committed Callout.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_callout_style(TextBoxStyle::SolidPill);
    /// assert_eq!(ctrl.callout_style(), TextBoxStyle::SolidPill);
    /// ```
    pub const fn set_callout_style(&mut self, style: TextBoxStyle) {
        self.callout_style = style;
    }

    /// Reads the text-box preset applied to new Callout annotations.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`TextBoxStyle`] - Active bubble preset.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.callout_style(), TextBoxStyle::LightCard);
    /// ```
    #[must_use]
    pub const fn callout_style(&self) -> TextBoxStyle {
        self.callout_style
    }

    /// Updates the active dash style.
    ///
    /// # Arguments
    /// * `line_style` - New dash style (`Solid` or `Dashed`).
    ///
    /// # Returns
    /// * `()` - Stores the dash style used by the next committed stroke.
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
        self.extra_ids.clear();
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

    /// Resizes the primary selection through a resize handle.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `handle` - Resize handle to apply.
    /// * `dx` - Horizontal delta in image pixels.
    /// * `dy` - Vertical delta in image pixels.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when the selection was resized.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when the selection is stale.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.resize_selected(ResizeHandle::BottomRight, 10.0, 5.0)?;
    /// ```
    pub fn resize_selected(
        &mut self,
        handle: riftshot_core::capture_math::ResizeHandle,
        dx: f32,
        dy: f32,
    ) -> CoreResult<bool> {
        selection::resize_selected(self, handle, dx, dy)
    }

    /// Restyles the current selection with the active color, stroke width, and line style.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New stroke or fill color.
    /// * `stroke_width` - New stroke width in image pixels.
    /// * `line_style` - Solid or dashed stroke style.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when at least one selected item changed.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when a selected item cannot be restyled.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.restyle_selected(RgbaColor::red(), 4.0, LineStyle::Solid)?;
    /// ```
    pub fn restyle_selected(
        &mut self,
        color: RgbaColor,
        stroke_width: f32,
        line_style: LineStyle,
    ) -> CoreResult<bool> {
        selection::restyle_selected(self, color, stroke_width, line_style)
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
        self.extra_ids
            .retain(|id| self.session.items().iter().any(|item| item.id == *id));
        self.selected_id = self
            .selected_id
            .filter(|id| self.session.items().iter().any(|item| item.id == *id))
            .or_else(|| self.extra_ids.pop());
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
        self.extra_ids
            .retain(|id| self.session.items().iter().any(|item| item.id == *id));
        self.selected_id = self
            .selected_id
            .filter(|id| self.session.items().iter().any(|item| item.id == *id))
            .or_else(|| self.extra_ids.pop());
        changed
    }

    /// Deletes all currently selected annotations (primary anchor + shift-selected extras) in one undo step.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if at least one annotation was deleted.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if any selected ID no longer exists.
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
        let ids = selection::selected_ids(self);
        if ids.is_empty() {
            return Ok(false);
        }
        self.selected_id = None;
        self.extra_ids.clear();
        self.session.begin_gesture();
        let mut first_err = None;
        for id in ids {
            if let Err(err) = self.session.delete_item(id)
                && first_err.is_none()
            {
                first_err = Some(err);
            }
        }
        self.session.end_gesture();
        if let Some(err) = first_err {
            return Err(err);
        }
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
