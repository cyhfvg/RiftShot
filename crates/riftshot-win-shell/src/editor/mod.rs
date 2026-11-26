//! Windows macOS-aligned modern annotation editor controller and native Win32 interactive Editor window.

#[cfg(test)]
mod tests;
#[cfg(windows)]
pub mod win32;
#[cfg(windows)]
mod win32_actions;
#[cfg(windows)]
mod win32_canvas;
#[cfg(windows)]
mod win32_geom;

use riftshot_core::annotate::{
    AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, Point2D, RasterTextBitmap,
};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

pub use crate::stitcher::WinStitchController;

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
    /// Freehand brush mosaic redaction.
    MosaicBrush,
    /// Rectangular blur redaction.
    BlurRect,
    /// Freehand brush blur redaction.
    BlurBrush,
}

impl WinEditorTool {
    /// Returns all 13 annotation tools in macOS/Windows toolbar order.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static [Self]` - Ordered slice of all editor tools.
    ///
    /// # Errors / Exceptions
    /// * None. Constant slice.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    ///
    /// assert_eq!(WinEditorTool::all().len(), 13);
    /// ```
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Select,
            Self::Rect,
            Self::RoundedRect,
            Self::Ellipse,
            Self::Line,
            Self::Arrow,
            Self::Highlighter,
            Self::StepNumber,
            Self::Text,
            Self::MosaicRect,
            Self::MosaicBrush,
            Self::BlurRect,
            Self::BlurBrush,
        ]
    }

    /// Returns the concise default English button caption for this tool.
    ///
    /// # Arguments
    /// * `&self` - Tool variant.
    ///
    /// # Returns
    /// * `&'static str` - Default English button label matching the macOS editor toolbar.
    ///
    /// # Errors / Exceptions
    /// * None. Constant match.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    ///
    /// assert_eq!(WinEditorTool::StepNumber.label(), "1,2,3");
    /// assert_eq!(WinEditorTool::MosaicBrush.label(), "M-Brush");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Rect => "Rect",
            Self::RoundedRect => "Round",
            Self::Ellipse => "Ellipse",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
            Self::Highlighter => "High",
            Self::StepNumber => "1,2,3",
            Self::Text => "Text",
            Self::MosaicRect => "Mosaic",
            Self::MosaicBrush => "M-Brush",
            Self::BlurRect => "Blur",
            Self::BlurBrush => "B-Brush",
        }
    }

    /// Returns the localized button caption for this tool in the active `i18n` locale.
    ///
    /// # Arguments
    /// * `self` - Tool variant.
    ///
    /// # Returns
    /// * `&'static str` - Localized tool label.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to English automatically.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    /// use riftshot_win_shell::state::switch_language;
    ///
    /// switch_language("en");
    /// assert_eq!(WinEditorTool::Arrow.localized_label(), "Arrow");
    /// ```
    #[must_use]
    pub fn localized_label(self) -> &'static str {
        let key = match self {
            Self::Select => "editor.tool.select",
            Self::Rect => "editor.tool.rect",
            Self::RoundedRect => "editor.tool.round",
            Self::Ellipse => "editor.tool.ellipse",
            Self::Line => "editor.tool.line",
            Self::Arrow => "editor.tool.arrow",
            Self::Highlighter => "editor.tool.highlighter",
            Self::StepNumber => "editor.tool.step",
            Self::Text => "editor.tool.text",
            Self::MosaicRect => "editor.tool.mosaic",
            Self::MosaicBrush => "editor.tool.mosaic_brush",
            Self::BlurRect => "editor.tool.blur",
            Self::BlurBrush => "editor.tool.blur_brush",
        };
        crate::state::wtr(key)
    }

    /// Returns whether this tool collects freehand multi-point polyline strokes during dragging.
    ///
    /// # Arguments
    /// * `&self` - Tool variant.
    ///
    /// # Returns
    /// * `bool` - `true` for `Highlighter`, `MosaicBrush`, and `BlurBrush`.
    ///
    /// # Errors / Exceptions
    /// * None. Constant predicate.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    ///
    /// assert!(WinEditorTool::Highlighter.is_freehand());
    /// assert!(!WinEditorTool::Arrow.is_freehand());
    /// ```
    #[must_use]
    pub const fn is_freehand(self) -> bool {
        matches!(
            self,
            Self::Highlighter | Self::MosaicBrush | Self::BlurBrush
        )
    }
}

/// Portable controller wrapping [`AnnotationSession`] for the Windows annotation editor window.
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
    pub const fn image_dimensions(&self) -> (u32, u32) {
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
    /// ctrl.set_stroke_and_font_size(5.0, 22.0);
    /// assert_eq!(ctrl.stroke_width(), 5.0);
    /// assert_eq!(ctrl.font_size(), 22.0);
    /// ```
    #[must_use]
    pub const fn stroke_width(&self) -> f32 {
        self.stroke_width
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

    /// Updates both active stroke thickness and text/step font size cleanly.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `stroke_width` - Stroke width in pixels (`>= 1.0`).
    /// * `font_size` - Font height in pixels (`>= 10.0`).
    ///
    /// # Returns
    /// * `()` - Updates active size parameters.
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
    /// ctrl.set_stroke_and_font_size(8.0, 28.0);
    /// assert_eq!(ctrl.stroke_width(), 8.0);
    /// ```
    pub fn set_stroke_and_font_size(&mut self, stroke_width: f32, font_size: f32) {
        self.stroke_width = stroke_width.clamp(1.0, 64.0);
        self.font_size = font_size.clamp(10.0, 128.0);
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
        let Some(id) = self.selected_id else {
            return Ok(false);
        };
        if dx.abs() < 0.01 && dy.abs() < 0.01 {
            return Ok(false);
        }
        self.session.move_item(id, dx, dy)?;
        Ok(true)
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
                    block_size: ((self.stroke_width * 3.0).round() as u32).max(6),
                }
            }
            WinEditorTool::MosaicBrush => AnnotationKind::MosaicBrush {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                radius: (self.stroke_width * 3.5).max(10.0),
                block_size: ((self.stroke_width * 2.5).round() as u32).max(6),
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
                    radius: ((self.stroke_width * 2.0).round() as u32).max(4),
                }
            }
            WinEditorTool::BlurBrush => AnnotationKind::BlurBrush {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                brush_radius: (self.stroke_width * 3.5).max(10.0),
                blur_radius: ((self.stroke_width * 2.0).round() as u32).max(4),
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
