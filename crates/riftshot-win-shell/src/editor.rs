//! Windows `FastStone`-style annotation editor controller and native Win32 interactive Editor window.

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

    /// Returns the concise button caption displayed in the editor toolbar.
    ///
    /// # Arguments
    /// * `&self` - Tool variant.
    ///
    /// # Returns
    /// * `&'static str` - Button label matching the macOS editor toolbar.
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
                text: text.unwrap_or_else(|| "Note".to_string()),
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

/// Native Win32 `FastStone`-style annotation editor window with full clickable toolbars, color picker,
/// stroke/font size selector, scrollable double-buffered canvas, live rubber-band preview, and GDI CJK text burn-in.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use riftshot_core::annotate::{LayerOrderOp, Point2D};
    use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, BitBlt, CreateCompatibleBitmap,
        CreateCompatibleDC, CreatePen, CreateSolidBrush, DIB_RGB_COLORS, DeleteDC, DeleteObject,
        EndPaint, GetStockObject, HBRUSH, HFONT, InvalidateRect, LineTo, MoveToEx, NULL_BRUSH,
        PAINTSTRUCT, PS_DASH, Polyline, Rectangle, SRCCOPY, SelectObject, SetBkColor, SetBkMode,
        SetTextColor, StretchDIBits, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::{DRAWITEMSTRUCT, ODS_SELECTED, SetScrollInfo};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_BACK, VK_CONTROL, VK_DELETE, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BN_CLICKED, BS_OWNERDRAW, CB_ADDSTRING, CB_GETCURSEL, CB_SETCURSEL, CBN_CLOSEUP,
        CBN_SELCHANGE, CBS_DROPDOWNLIST, CBS_HASSTRINGS, CreateWindowExW, DefWindowProcW,
        DestroyWindow, GA_ROOT, GetAncestor, GetClientRect, GetScrollInfo, IDC_ARROW, IDC_CROSS,
        IsWindow, LoadCursorW, MINMAXINFO, MoveWindow, RegisterClassW, SB_HORZ, SB_LINEDOWN,
        SB_LINELEFT, SB_LINERIGHT, SB_LINEUP, SB_PAGEDOWN, SB_PAGELEFT, SB_PAGERIGHT, SB_PAGEUP,
        SB_THUMBPOSITION, SB_THUMBTRACK, SB_VERT, SCROLLINFO, SIF_ALL, SIF_POS, SW_SHOW,
        SendMessageW, SetForegroundWindow, SetWindowTextW, ShowWindow, WM_COMMAND,
        WM_CTLCOLORSTATIC, WM_DESTROY, WM_DRAWITEM, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_HSCROLL,
        WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE,
        WM_VSCROLL, WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_HSCROLL,
        WS_OVERLAPPEDWINDOW, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    /// Standard Win32 `STATIC` control style preventing `&` mnemonic parsing.
    const SS_NOPREFIX_STYLE: u32 = 0x0080;
    /// Standard Win32 `STATIC` control style vertically centering single-line text.
    const SS_CENTERIMAGE_STYLE: u32 = 0x0200;
    /// Standard Win32 `STATIC` control style truncating overflowing text with an ellipsis.
    const SS_ENDELLIPSIS_STYLE: u32 = 0x4000;

    use super::{WinEditorController, WinEditorTool};
    use crate::screen::{
        rgba_to_bgra, to_wide_null,
        win32::{copy_image_to_clipboard, save_image_dialog},
    };
    pub use crate::ui::gdi::show_error_box;
    use crate::ui::gdi::{
        apply_control_font, center_window_on_cursor_monitor, choose_color_dialog, create_ui_font,
        draw_color_swatch_button, draw_modern_button, draw_stroked_rect, fill_solid_rect,
        get_window_dpi, prompt_text_dialog, rasterize_text_gdi,
    };
    use crate::ui::{CanvasViewport, EditorLayout, UiRect, rgb_to_colorref, scale_for_dpi};

    const ID_TOOL_BASE: u16 = 1100;
    const ID_BTN_COLOR: u16 = 1150;
    const ID_CMB_SIZE: u16 = 1151;
    const ID_BTN_UNDO: u16 = 1201;
    const ID_BTN_REDO: u16 = 1202;
    const ID_BTN_DELETE: u16 = 1203;
    const ID_BTN_FRONT: u16 = 1204;
    const ID_BTN_BACK: u16 = 1205;
    const ID_LBL_STATUS: u16 = 1206;
    const ID_BTN_COPY: u16 = 1207;
    const ID_BTN_STITCH: u16 = 1208;
    const ID_BTN_SAVE: u16 = 1209;

    const BAR_BG: RgbaColor = RgbaColor::rgb(245, 247, 250);
    const CANVAS_BG: RgbaColor = RgbaColor::rgb(41, 44, 50);

    const SIZE_LABELS: [&str; 6] = ["2px", "3px", "5px", "8px", "14px", "22px"];
    const STROKE_PRESETS: [f32; 6] = [2.0, 3.0, 5.0, 8.0, 14.0, 22.0];
    const FONT_PRESETS: [f32; 6] = [14.0, 18.0, 22.0, 28.0, 36.0, 48.0];

    /// Child control handles belonging to one open Win32 Editor window instance.
    #[derive(Clone)]
    struct EditorControls {
        tool_buttons: Vec<(WinEditorTool, HWND)>,
        btn_color: HWND,
        cmb_size: HWND,
        canvas_hwnd: HWND,
        btn_undo: HWND,
        btn_redo: HWND,
        btn_delete: HWND,
        btn_front: HWND,
        btn_back: HWND,
        lbl_status: HWND,
        btn_copy: HWND,
        btn_stitch: HWND,
        btn_save: HWND,
    }

    /// Complete per-window state for a modeless Win32 annotation editor.
    struct EditorWindowState {
        hwnd: HWND,
        ctrl: WinEditorController,
        controls: EditorControls,
        ui_font: HFONT,
        status_font: HFONT,
        bar_brush: HBRUSH,
        dpi: u32,
        scroll_x: i32,
        scroll_y: i32,
        rendered_bgra: Vec<u8>,
        stroke_points: Vec<Point2D>,
        dragging_selection: bool,
        last_select_pt: Point2D,
    }

    thread_local! {
        static EDITORS: RefCell<HashMap<isize, EditorWindowState>> = RefCell::new(HashMap::new());
        static CANVAS_TO_EDITOR: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
    }

    /// Opens a modeless native Win32 `FastStone`-style annotation editor window for `image`.
    ///
    /// Multiple editor windows may remain open simultaneously alongside the Multi-Image Stitcher.
    ///
    /// # Arguments
    /// * `image` - Captured or stitched RGBA8 image to annotate.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` once the editor window is visible and focused.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if Win32 window creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// open_editor_window(img)?;
    /// ```
    pub fn open_editor_window(image: RgbaImage) -> Result<()> {
        let img_w = image.width();
        let img_h = image.height();
        let ctrl = WinEditorController::new(image);
        let rendered_bgra = rgba_to_bgra(&ctrl.render());

        // SAFETY: Null returns current executable module handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let main_cls = to_wide_null("RiftShotWinEditorClass");
        let canvas_cls = to_wide_null("RiftShotEditorCanvasClass");

        // SAFETY: Creating light toolbar background brush owned by this editor instance.
        let bar_brush = unsafe { CreateSolidBrush(rgb_to_colorref(BAR_BG)) };

        let wc_main = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(editor_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Standard Win32 arrow cursor.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            hbrBackground: bar_brush,
            lpszMenuName: ptr::null(),
            lpszClassName: main_cls.as_ptr(),
        };
        let wc_canvas = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(editor_canvas_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Precision crosshair cursor for annotation drawing.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_CROSS) },
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: canvas_cls.as_ptr(),
        };
        // SAFETY: Both window class descriptors are fully initialized with static procedures.
        unsafe {
            RegisterClassW(&wc_main);
            RegisterClassW(&wc_canvas);
        }

        let title = to_wide_null(&format!("RiftShot Editor — {img_w} × {img_h} px"));
        // SAFETY: Creating resizable top-level editor window.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                main_cls.as_ptr(),
                title.as_ptr(),
                WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
                100,
                100,
                1080,
                720,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            if !bar_brush.is_null() {
                // SAFETY: Releasing unused brush on creation failure.
                unsafe { DeleteObject(bar_brush) };
            }
            return Err(anyhow!("CreateWindowExW failed for editor"));
        }

        // SAFETY: Querying effective monitor DPI for the newly created editor window.
        let dpi = unsafe { get_window_dpi(hwnd) };
        let min_w = scale_for_dpi(1040, dpi);
        let max_w = scale_for_dpi(1440, dpi);
        let min_h = scale_for_dpi(580, dpi);
        let max_h = scale_for_dpi(940, dpi);
        let win_w = (img_w as i32 + scale_for_dpi(80, dpi)).clamp(min_w, max_w);
        let win_h = (img_h as i32 + scale_for_dpi(160, dpi)).clamp(min_h, max_h);
        // SAFETY: Sizing, clamping to active monitor work area, and centering.
        unsafe {
            center_window_on_cursor_monitor(hwnd, win_w, win_h);
        }

        let ui_font = create_ui_font(scale_for_dpi(13, dpi), true, false);
        let status_font = create_ui_font(scale_for_dpi(13, dpi), false, false);

        let btn_cls = to_wide_null("BUTTON");
        let combo_cls = to_wide_null("COMBOBOX");
        let static_cls = to_wide_null("STATIC");
        let empty = to_wide_null("");

        let make_owner_btn = |text: &str, id: u16| -> HWND {
            let wt = to_wide_null(text);
            // SAFETY: Creating owner-drawn child button inside `hwnd`.
            unsafe {
                CreateWindowExW(
                    0,
                    btn_cls.as_ptr(),
                    wt.as_ptr(),
                    WS_CHILD | WS_VISIBLE | BS_OWNERDRAW as u32,
                    0,
                    0,
                    10,
                    10,
                    hwnd,
                    usize::from(id) as *mut c_void,
                    hinstance,
                    ptr::null(),
                )
            }
        };

        let mut tool_buttons = Vec::with_capacity(WinEditorTool::all().len());
        for (idx, &tool) in WinEditorTool::all().iter().enumerate() {
            let id = ID_TOOL_BASE + idx as u16;
            let btn = make_owner_btn(tool.label(), id);
            // SAFETY: Applying UI font to created button.
            unsafe { apply_control_font(btn, ui_font) };
            tool_buttons.push((tool, btn));
        }

        let btn_color = make_owner_btn("Color", ID_BTN_COLOR);
        // SAFETY: Creating size ComboBox inside `hwnd`.
        let cmb_size = unsafe {
            CreateWindowExW(
                0,
                combo_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | (CBS_DROPDOWNLIST | CBS_HASSTRINGS) as u32,
                0,
                0,
                10,
                scale_for_dpi(180, dpi),
                hwnd,
                usize::from(ID_CMB_SIZE) as *mut c_void,
                hinstance,
                ptr::null(),
            )
        };
        for label in SIZE_LABELS {
            let wl = to_wide_null(label);
            // SAFETY: Populating ComboBox preset list.
            unsafe { SendMessageW(cmb_size, CB_ADDSTRING, 0, wl.as_ptr() as LPARAM) };
        }
        // Select "3px" by default (index 1, matching macOS)
        // SAFETY: Selecting initial ComboBox index.
        unsafe { SendMessageW(cmb_size, CB_SETCURSEL, 1, 0) };

        // SAFETY: Creating scrollable canvas child window inside `hwnd`.
        let canvas_hwnd = unsafe {
            CreateWindowExW(
                0,
                canvas_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_HSCROLL | WS_VSCROLL | WS_CLIPSIBLINGS,
                0,
                0,
                10,
                10,
                hwnd,
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };

        let btn_undo = make_owner_btn("Undo", ID_BTN_UNDO);
        let btn_redo = make_owner_btn("Redo", ID_BTN_REDO);
        let btn_delete = make_owner_btn("Delete", ID_BTN_DELETE);
        let btn_front = make_owner_btn("Front", ID_BTN_FRONT);
        let btn_back = make_owner_btn("Back", ID_BTN_BACK);

        let init_status =
            to_wide_null("Tool: Arrow  (drag to annotate · Ctrl+Z Undo · Ctrl+C Copy)");
        // SAFETY: Creating status label inside `hwnd`.
        let lbl_status = unsafe {
            CreateWindowExW(
                0,
                static_cls.as_ptr(),
                init_status.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | SS_CENTERIMAGE_STYLE
                    | SS_ENDELLIPSIS_STYLE
                    | SS_NOPREFIX_STYLE,
                0,
                0,
                10,
                10,
                hwnd,
                usize::from(ID_LBL_STATUS) as *mut c_void,
                hinstance,
                ptr::null(),
            )
        };

        let btn_copy = make_owner_btn("Copy", ID_BTN_COPY);
        let btn_stitch = make_owner_btn("Send to Stitch", ID_BTN_STITCH);
        let btn_save = make_owner_btn("Save...", ID_BTN_SAVE);

        // SAFETY: Applying UI fonts to all newly created controls.
        unsafe {
            for h in [
                btn_color, cmb_size, btn_undo, btn_redo, btn_delete, btn_front, btn_back, btn_copy,
                btn_stitch, btn_save,
            ] {
                apply_control_font(h, ui_font);
            }
            apply_control_font(lbl_status, status_font);
        }

        let controls = EditorControls {
            tool_buttons,
            btn_color,
            cmb_size,
            canvas_hwnd,
            btn_undo,
            btn_redo,
            btn_delete,
            btn_front,
            btn_back,
            lbl_status,
            btn_copy,
            btn_stitch,
            btn_save,
        };

        let ed_key = hwnd as isize;
        let canvas_key = canvas_hwnd as isize;
        EDITORS.with(|slot| {
            slot.borrow_mut().insert(
                ed_key,
                EditorWindowState {
                    hwnd,
                    ctrl,
                    controls,
                    ui_font,
                    status_font,
                    bar_brush,
                    dpi,
                    scroll_x: 0,
                    scroll_y: 0,
                    rendered_bgra,
                    stroke_points: Vec::new(),
                    dragging_selection: false,
                    last_select_pt: Point2D::new(0.0, 0.0),
                },
            );
        });
        CANVAS_TO_EDITOR.with(|slot| {
            slot.borrow_mut().insert(canvas_key, ed_key);
        });

        layout_editor_controls(hwnd);

        // SAFETY: Showing and focusing the newly created editor window.
        unsafe {
            ShowWindow(hwnd, SW_SHOW);
            SetForegroundWindow(hwnd);
            SetFocus(canvas_hwnd);
        }
        Ok(())
    }

    /// Destroys all currently open Editor windows cleanly during application shutdown.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Closes all editor windows.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// close_all_editor_windows();
    /// ```
    pub fn close_all_editor_windows() {
        let hwnds: Vec<HWND> =
            EDITORS.with(|slot| slot.borrow().values().map(|e| e.hwnd).collect());
        for h in hwnds {
            // SAFETY: Destroying live editor window during shutdown.
            unsafe {
                if IsWindow(h) != 0 {
                    DestroyWindow(h);
                }
            }
        }
    }

    /// Intercepts `WM_KEYDOWN` messages targeting any child control of an open Editor window so
    /// keyboard shortcuts (`Ctrl+Z/Y/C/S/T`, `Delete`, `0`-`9`, `T`) always work regardless of button focus.
    ///
    /// # Arguments
    /// * `msg_hwnd` - Target window handle from `MSG::hwnd`.
    /// * `wparam` - Virtual key code from `MSG::wParam`.
    ///
    /// # Returns
    /// * `bool` - `true` if an Editor window consumed the shortcut.
    ///
    /// # Safety
    /// * `msg_hwnd` must be null or a valid live Win32 `HWND` on the current thread.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `msg.hwnd` comes from `GetMessageW` on the UI thread.
    /// if msg.message == WM_KEYDOWN && unsafe { try_dispatch_editor_shortcut(msg.hwnd, msg.wParam) } {
    ///     continue;
    /// }
    /// ```
    pub unsafe fn try_dispatch_editor_shortcut(msg_hwnd: HWND, wparam: WPARAM) -> bool {
        if msg_hwnd.is_null() {
            return false;
        }
        // SAFETY: `msg_hwnd` is live from `GetMessageW`.
        let root = unsafe { GetAncestor(msg_hwnd, GA_ROOT) };
        if root.is_null() {
            return false;
        }
        let is_editor = EDITORS.with(|slot| slot.borrow().contains_key(&(root as isize)));
        if !is_editor {
            return false;
        }
        handle_editor_keydown(root, wparam)
    }

    /// Computes width in 96-DPI pixels for each editor tool button based on its caption length.
    ///
    /// # Arguments
    /// * `tool` - Editor tool variant.
    ///
    /// # Returns
    /// * `i32` - Button width at 96 DPI.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let w = tool_button_width_96(WinEditorTool::MosaicBrush);
    /// ```
    const fn tool_button_width_96(tool: WinEditorTool) -> i32 {
        match tool {
            WinEditorTool::Select | WinEditorTool::Ellipse | WinEditorTool::MosaicRect => 56,
            WinEditorTool::MosaicBrush | WinEditorTool::BlurBrush => 64,
            WinEditorTool::RoundedRect | WinEditorTool::Arrow | WinEditorTool::StepNumber => 52,
            WinEditorTool::Rect
            | WinEditorTool::Line
            | WinEditorTool::Highlighter
            | WinEditorTool::Text
            | WinEditorTool::BlurRect => 46,
        }
    }

    /// Repositions all toolbar buttons, style pickers, scrollable canvas, and bottom action controls.
    ///
    /// # Arguments
    /// * `hwnd` - Editor top-level window handle.
    ///
    /// # Returns
    /// * `()` - Moves child windows and updates canvas scrollbars.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// layout_editor_controls(hwnd);
    /// ```
    fn layout_editor_controls(hwnd: HWND) {
        let Some((c, dpi)) = EDITORS.with(|slot| {
            slot.borrow()
                .get(&(hwnd as isize))
                .map(|ed| (ed.controls.clone(), ed.dpi))
        }) else {
            return;
        };

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: Querying live editor client bounds.
        unsafe { GetClientRect(hwnd, &mut rc) };
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);
        let layout = EditorLayout::compute(cw, ch, dpi);

        let pad = scale_for_dpi(8, dpi);
        let gap = scale_for_dpi(4, dpi);
        let btn_h = scale_for_dpi(28, dpi);
        let row_step = scale_for_dpi(34, dpi);

        let mv = |child: HWND, x: i32, y: i32, w: i32, h: i32| {
            if !child.is_null() {
                // SAFETY: Repositioning child control inside live editor window.
                unsafe { MoveWindow(child, x, y, w.max(1), h.max(1), 1) };
            }
        };

        // Top toolbar flow-wrap layout (single row on wide windows, cleanly wraps to row 2 if narrow)
        let mut x = pad;
        let mut y = scale_for_dpi(7, dpi);
        let max_x = cw - pad;
        for &(tool, btn) in &c.tool_buttons {
            let bw = scale_for_dpi(tool_button_width_96(tool), dpi);
            if x + bw > max_x && x > pad {
                x = pad;
                y += row_step;
            }
            mv(btn, x, y, bw, btn_h);
            x += bw + gap;
        }

        let color_w = scale_for_dpi(74, dpi);
        let size_w = scale_for_dpi(66, dpi);
        if x + color_w + gap + size_w > max_x && x > pad {
            x = pad;
            y += row_step;
        }
        mv(c.btn_color, x, y, color_w, btn_h);
        x += color_w + gap;
        mv(
            c.cmb_size,
            x,
            y + scale_for_dpi(2, dpi),
            size_w,
            scale_for_dpi(180, dpi),
        );

        // Center scrollable canvas
        mv(
            c.canvas_hwnd,
            layout.canvas.x,
            layout.canvas.y,
            layout.canvas.width,
            layout.canvas.height,
        );

        // Bottom action & status bar
        let by = layout.bottom_bar.y + (layout.bottom_bar.height - btn_h) / 2;
        let mut lx = pad;
        let left_buttons: [(HWND, i32); 5] = [
            (c.btn_undo, 54),
            (c.btn_redo, 54),
            (c.btn_delete, 60),
            (c.btn_front, 54),
            (c.btn_back, 54),
        ];
        for (h, w96) in left_buttons {
            let bw = scale_for_dpi(w96, dpi);
            mv(h, lx, by, bw, btn_h);
            lx += bw + gap;
        }

        let save_w = scale_for_dpi(78, dpi);
        let stitch_w = scale_for_dpi(110, dpi);
        let copy_w = scale_for_dpi(64, dpi);
        let mut rx = cw - pad - save_w;
        mv(c.btn_save, rx, by, save_w, btn_h);
        rx -= gap + stitch_w;
        mv(c.btn_stitch, rx, by, stitch_w, btn_h);
        rx -= gap + copy_w;
        mv(c.btn_copy, rx, by, copy_w, btn_h);

        let status_x = lx + scale_for_dpi(8, dpi);
        let status_w = (rx - status_x - scale_for_dpi(8, dpi)).max(20);
        mv(c.lbl_status, status_x, by, status_w, btn_h);

        sync_canvas_scrollbars(hwnd);
    }

    /// Recomputes and applies Win32 horizontal and vertical scrollbar ranges for the editor canvas.
    ///
    /// # Arguments
    /// * `editor_hwnd` - Owning editor top-level window handle.
    ///
    /// # Returns
    /// * `()` - Updates `SCROLLINFO` and clamps scroll offsets.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// sync_canvas_scrollbars(editor_hwnd);
    /// ```
    fn sync_canvas_scrollbars(editor_hwnd: HWND) {
        let Some((canvas_hwnd, img_w, img_h, cur_sx, cur_sy, dpi)) = EDITORS.with(|slot| {
            slot.borrow().get(&(editor_hwnd as isize)).map(|ed| {
                let (iw, ih) = ed.ctrl.image_dimensions();
                (
                    ed.controls.canvas_hwnd,
                    iw as i32,
                    ih as i32,
                    ed.scroll_x,
                    ed.scroll_y,
                    ed.dpi,
                )
            })
        }) else {
            return;
        };

        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: Querying live canvas client size.
        unsafe { GetClientRect(canvas_hwnd, &mut rc) };
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);
        let pad = scale_for_dpi(16, dpi);
        let vp = CanvasViewport::compute(cw, ch, img_w, img_h, cur_sx, cur_sy, pad);

        EDITORS.with(|slot| {
            if let Some(ed) = slot.borrow_mut().get_mut(&(editor_hwnd as isize)) {
                ed.scroll_x = vp.scroll_x;
                ed.scroll_y = vp.scroll_y;
            }
        });

        let si_h = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            nMin: 0,
            nMax: (vp.content_w - 1).max(0),
            nPage: cw as u32,
            nPos: vp.scroll_x,
            nTrackPos: 0,
        };
        let si_v = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            nMin: 0,
            nMax: (vp.content_h - 1).max(0),
            nPage: ch as u32,
            nPos: vp.scroll_y,
            nTrackPos: 0,
        };
        // SAFETY: Applying horizontal & vertical `SCROLLINFO` on live canvas child window.
        unsafe {
            SetScrollInfo(canvas_hwnd, SB_HORZ, &si_h, 1);
            SetScrollInfo(canvas_hwnd, SB_VERT, &si_v, 1);
            InvalidateRect(canvas_hwnd, ptr::null(), 0);
        }
    }

    /// Re-renders the composited image cache for `editor_hwnd`, updates status text, and repaints the canvas.
    ///
    /// # Arguments
    /// * `editor_hwnd` - Editor top-level window handle.
    /// * `status` - Optional new status bar message.
    ///
    /// # Returns
    /// * `()` - Refreshes BGRA cache and invalidates canvas/status controls.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// refresh_editor_canvas(hwnd, Some("Added #1 · Next step: 2"));
    /// ```
    fn refresh_editor_canvas(editor_hwnd: HWND, status: Option<&str>) {
        let handles = EDITORS.with(|slot| {
            let mut map = slot.borrow_mut();
            let ed = map.get_mut(&(editor_hwnd as isize))?;
            ed.rendered_bgra = rgba_to_bgra(&ed.ctrl.render());
            Some((ed.controls.canvas_hwnd, ed.controls.lbl_status))
        });
        if let Some((canvas_hwnd, lbl_status)) = handles {
            if let Some(msg) = status {
                let wide = to_wide_null(msg);
                // SAFETY: Updating live status label.
                unsafe { SetWindowTextW(lbl_status, wide.as_ptr()) };
            }
            // SAFETY: Repainting live canvas child window.
            unsafe { InvalidateRect(canvas_hwnd, ptr::null(), 0) };
        }
    }

    /// Updates only the editor's bottom status label without re-rendering the image buffer.
    ///
    /// # Arguments
    /// * `editor_hwnd` - Editor top-level window handle.
    /// * `status` - Status string to display.
    ///
    /// # Returns
    /// * `()` - Sets label caption.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// set_editor_status(hwnd, "Tool: Rect");
    /// ```
    fn set_editor_status(editor_hwnd: HWND, status: &str) {
        let lbl = EDITORS.with(|slot| {
            slot.borrow()
                .get(&(editor_hwnd as isize))
                .map(|ed| ed.controls.lbl_status)
        });
        if let Some(h) = lbl {
            let wide = to_wide_null(status);
            // SAFETY: Updating live status label.
            unsafe { SetWindowTextW(h, wide.as_ptr()) };
        }
    }

    /// Switches the active tool in `editor_hwnd`, invalidates all tool buttons to reflect the highlight,
    /// updates the status bar, and returns keyboard focus to the canvas.
    ///
    /// # Arguments
    /// * `editor_hwnd` - Editor top-level window handle.
    /// * `tool` - Newly selected tool.
    ///
    /// # Returns
    /// * `()` - Updates active tool and visual toggle states.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// select_editor_tool(hwnd, WinEditorTool::Arrow);
    /// ```
    fn select_editor_tool(editor_hwnd: HWND, tool: WinEditorTool) {
        let handles = EDITORS.with(|slot| {
            let mut map = slot.borrow_mut();
            let ed = map.get_mut(&(editor_hwnd as isize))?;
            ed.ctrl.set_tool(tool);
            ed.stroke_points.clear();
            ed.dragging_selection = false;
            let btns: Vec<HWND> = ed.controls.tool_buttons.iter().map(|&(_, h)| h).collect();
            Some((btns, ed.controls.canvas_hwnd))
        });
        if let Some((btns, canvas_hwnd)) = handles {
            for b in btns {
                // SAFETY: Repainting owner-drawn tool button to show updated active state.
                unsafe { InvalidateRect(b, ptr::null(), 0) };
            }
            set_editor_status(editor_hwnd, &format!("Tool: {}", tool.label()));
            // SAFETY: Returning focus to canvas so keyboard shortcuts stay responsive.
            unsafe { SetFocus(canvas_hwnd) };
        }
    }

    /// Executes an editor toolbar/shortcut action (`Undo`, `Redo`, `Delete`, `Front`, `Back`, `Copy`, `Stitch`, `Save`).
    ///
    /// # Arguments
    /// * `hwnd` - Editor top-level window handle.
    /// * `cmd_id` - Action command identifier (`ID_BTN_*`).
    ///
    /// # Returns
    /// * `()` - Performs action and updates UI/status bar.
    ///
    /// # Errors / Exceptions
    /// * None. Errors are displayed via `show_error_box`.
    ///
    /// # Examples
    /// ```ignore
    /// execute_editor_action(hwnd, ID_BTN_COPY);
    /// ```
    fn execute_editor_action(hwnd: HWND, cmd_id: u16) {
        match cmd_id {
            ID_BTN_UNDO => {
                let changed = EDITORS.with(|slot| {
                    slot.borrow_mut()
                        .get_mut(&(hwnd as isize))
                        .is_some_and(|ed| ed.ctrl.undo())
                });
                let msg = if changed { "Undo" } else { "Nothing to undo" };
                refresh_editor_canvas(hwnd, Some(msg));
            }
            ID_BTN_REDO => {
                let changed = EDITORS.with(|slot| {
                    slot.borrow_mut()
                        .get_mut(&(hwnd as isize))
                        .is_some_and(|ed| ed.ctrl.redo())
                });
                let msg = if changed { "Redo" } else { "Nothing to redo" };
                refresh_editor_canvas(hwnd, Some(msg));
            }
            ID_BTN_DELETE => {
                let res = EDITORS.with(|slot| {
                    slot.borrow_mut()
                        .get_mut(&(hwnd as isize))
                        .map(|ed| ed.ctrl.delete_selected())
                });
                match res {
                    Some(Ok(true)) => {
                        refresh_editor_canvas(hwnd, Some("Deleted selected annotation"));
                    }
                    Some(Ok(false)) => set_editor_status(hwnd, "No annotation selected"),
                    Some(Err(err)) => {
                        // SAFETY: `hwnd` is the live editor window.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                    None => {}
                }
            }
            ID_BTN_FRONT => {
                let res = EDITORS.with(|slot| {
                    slot.borrow_mut()
                        .get_mut(&(hwnd as isize))
                        .map(|ed| ed.ctrl.reorder_selected(LayerOrderOp::BringToFront))
                });
                if let Some(Ok(())) = res {
                    refresh_editor_canvas(hwnd, Some("Brought selection to front"));
                }
            }
            ID_BTN_BACK => {
                let res = EDITORS.with(|slot| {
                    slot.borrow_mut()
                        .get_mut(&(hwnd as isize))
                        .map(|ed| ed.ctrl.reorder_selected(LayerOrderOp::SendToBack))
                });
                if let Some(Ok(())) = res {
                    refresh_editor_canvas(hwnd, Some("Sent selection to back"));
                }
            }
            ID_BTN_COPY => {
                let img = EDITORS.with(|slot| {
                    slot.borrow()
                        .get(&(hwnd as isize))
                        .map(|ed| ed.ctrl.render())
                });
                if let Some(rendered) = img {
                    // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
                    match unsafe { copy_image_to_clipboard(hwnd, &rendered) } {
                        Ok(()) => set_editor_status(hwnd, "Copied composited image to clipboard"),
                        Err(err) => {
                            // SAFETY: `hwnd` is the live editor window.
                            unsafe { show_error_box(hwnd, &err.to_string()) };
                        }
                    }
                }
            }
            ID_BTN_STITCH => {
                let img = EDITORS.with(|slot| {
                    slot.borrow()
                        .get(&(hwnd as isize))
                        .map(|ed| ed.ctrl.render())
                });
                if let Some(rendered) = img {
                    crate::tray::win32::send_image_to_stitcher(
                        rendered,
                        Some("Annotated".to_string()),
                    );
                    set_editor_status(hwnd, "Sent to Multi-Image Stitcher queue");
                }
            }
            ID_BTN_SAVE => {
                let img = EDITORS.with(|slot| {
                    slot.borrow()
                        .get(&(hwnd as isize))
                        .map(|ed| ed.ctrl.render())
                });
                if let Some(rendered) = img {
                    // SAFETY: `hwnd` is the live editor window.
                    match unsafe { save_image_dialog(hwnd, &rendered, "RiftShot-Annotated.png") } {
                        Ok(Some(path)) => {
                            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                            set_editor_status(hwnd, &format!("Saved to {name}"));
                        }
                        Ok(None) => {}
                        Err(err) => {
                            // SAFETY: `hwnd` is the live editor window.
                            unsafe { show_error_box(hwnd, &err.to_string()) };
                        }
                    }
                }
            }
            _ => {}
        }

        let canvas = EDITORS.with(|slot| {
            slot.borrow()
                .get(&(hwnd as isize))
                .map(|ed| ed.controls.canvas_hwnd)
        });
        if let Some(ch) = canvas {
            // SAFETY: Returning keyboard focus to the canvas after button click.
            unsafe { SetFocus(ch) };
        }
    }

    /// Processes keyboard shortcuts for an open Editor window (`Ctrl+Z/Y/C/S/T`, `Delete`, `0`-`9`, `T`).
    ///
    /// # Arguments
    /// * `hwnd` - Editor top-level window handle.
    /// * `wparam` - Virtual key code.
    ///
    /// # Returns
    /// * `bool` - `true` when the key was handled as an editor shortcut.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// handle_editor_keydown(editor_hwnd, wparam);
    /// ```
    fn handle_editor_keydown(hwnd: HWND, wparam: WPARAM) -> bool {
        // SAFETY: `GetKeyState` has no preconditions.
        let ctrl_down = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
        // SAFETY: `GetKeyState` has no preconditions.
        let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
        let vk = wparam as u16;

        if ctrl_down {
            match vk {
                0x5A => {
                    execute_editor_action(hwnd, if shift_down { ID_BTN_REDO } else { ID_BTN_UNDO });
                    return true;
                }
                0x59 => {
                    execute_editor_action(hwnd, ID_BTN_REDO);
                    return true;
                }
                0x43 => {
                    execute_editor_action(hwnd, ID_BTN_COPY);
                    return true;
                }
                0x53 => {
                    execute_editor_action(hwnd, ID_BTN_SAVE);
                    return true;
                }
                0x54 => {
                    execute_editor_action(hwnd, ID_BTN_STITCH);
                    return true;
                }
                _ => return false,
            }
        }

        match vk {
            0x30 => {
                select_editor_tool(hwnd, WinEditorTool::Select);
                true
            }
            0x31 => {
                select_editor_tool(hwnd, WinEditorTool::Arrow);
                true
            }
            0x32 => {
                select_editor_tool(hwnd, WinEditorTool::Rect);
                true
            }
            0x33 => {
                select_editor_tool(hwnd, WinEditorTool::RoundedRect);
                true
            }
            0x34 => {
                select_editor_tool(hwnd, WinEditorTool::Ellipse);
                true
            }
            0x35 => {
                select_editor_tool(hwnd, WinEditorTool::Line);
                true
            }
            0x36 => {
                select_editor_tool(hwnd, WinEditorTool::Highlighter);
                true
            }
            0x37 => {
                select_editor_tool(hwnd, WinEditorTool::StepNumber);
                true
            }
            0x38 => {
                select_editor_tool(hwnd, WinEditorTool::MosaicRect);
                true
            }
            0x39 => {
                select_editor_tool(hwnd, WinEditorTool::BlurRect);
                true
            }
            0x54 => {
                // 'T' -> Text tool
                select_editor_tool(hwnd, WinEditorTool::Text);
                true
            }
            v if v == VK_DELETE || v == VK_BACK => {
                execute_editor_action(hwnd, ID_BTN_DELETE);
                true
            }
            _ => false,
        }
    }

    /// Win32 window procedure for the top-level `FastStone`-style annotation editor window.
    ///
    /// # Arguments
    /// * `hwnd` - Editor window handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the window-owning thread.
    ///
    /// # Errors / Exceptions
    /// * None. Runtime errors are presented with `MessageBoxW`.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `RiftShotWinEditorClass`.
    /// ```
    unsafe extern "system" fn editor_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_SIZE => {
                layout_editor_controls(hwnd);
                0
            }
            WM_GETMINMAXINFO => {
                if lparam != 0 {
                    let dpi = EDITORS
                        .with(|slot| slot.borrow().get(&(hwnd as isize)).map_or(96, |ed| ed.dpi));
                    // SAFETY: `lparam` points to a valid writable `MINMAXINFO` struct.
                    let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                    mmi.ptMinTrackSize.x = scale_for_dpi(720, dpi);
                    mmi.ptMinTrackSize.y = scale_for_dpi(460, dpi);
                }
                0
            }
            WM_CTLCOLORSTATIC => {
                let hdc = wparam as windows_sys::Win32::Graphics::Gdi::HDC;
                let brush = EDITORS.with(|slot| {
                    slot.borrow()
                        .get(&(hwnd as isize))
                        .map_or(ptr::null_mut(), |ed| ed.bar_brush)
                });
                // SAFETY: Setting clean muted slate text color on toolbar background.
                unsafe {
                    SetBkMode(hdc, TRANSPARENT as i32);
                    SetBkColor(hdc, rgb_to_colorref(BAR_BG));
                    SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(71, 85, 105)));
                }
                brush as LRESULT
            }
            WM_DRAWITEM => {
                if lparam != 0 {
                    // SAFETY: `lparam` points to a valid `DRAWITEMSTRUCT` supplied by Win32.
                    let dis = unsafe { &*(lparam as *const DRAWITEMSTRUCT) };
                    let id = dis.CtlID as u16;
                    let pressed = (dis.itemState & ODS_SELECTED) != 0;
                    let rect = UiRect::new(
                        dis.rcItem.left,
                        dis.rcItem.top,
                        dis.rcItem.right - dis.rcItem.left,
                        dis.rcItem.bottom - dis.rcItem.top,
                    );
                    let info = EDITORS.with(|slot| {
                        slot.borrow()
                            .get(&(hwnd as isize))
                            .map(|ed| (ed.ui_font, ed.ctrl.tool(), ed.ctrl.color()))
                    });
                    if let Some((font, active_tool, active_color)) = info {
                        if id == ID_BTN_COLOR {
                            // SAFETY: `dis.hDC` and `font` are live paint handles.
                            unsafe {
                                draw_color_swatch_button(
                                    dis.hDC,
                                    rect,
                                    active_color,
                                    "Color",
                                    font,
                                    pressed,
                                    BAR_BG,
                                );
                            }
                            return 1;
                        }
                        if id >= ID_TOOL_BASE
                            && usize::from(id - ID_TOOL_BASE) < WinEditorTool::all().len()
                        {
                            let tool = WinEditorTool::all()[usize::from(id - ID_TOOL_BASE)];
                            // SAFETY: `dis.hDC` and `font` are live paint handles.
                            unsafe {
                                draw_modern_button(
                                    dis.hDC,
                                    rect,
                                    tool.label(),
                                    font,
                                    tool == active_tool,
                                    pressed,
                                    false,
                                    false,
                                    BAR_BG,
                                );
                            }
                            return 1;
                        }
                        let (label, primary, destructive) = match id {
                            ID_BTN_UNDO => ("Undo", false, false),
                            ID_BTN_REDO => ("Redo", false, false),
                            ID_BTN_DELETE => ("Delete", false, true),
                            ID_BTN_FRONT => ("Front", false, false),
                            ID_BTN_BACK => ("Back", false, false),
                            ID_BTN_COPY => ("Copy", false, false),
                            ID_BTN_STITCH => ("Send to Stitch", false, false),
                            ID_BTN_SAVE => ("Save...", true, false),
                            _ => ("", false, false),
                        };
                        if !label.is_empty() {
                            // SAFETY: `dis.hDC` and `font` are live paint handles.
                            unsafe {
                                draw_modern_button(
                                    dis.hDC,
                                    rect,
                                    label,
                                    font,
                                    primary,
                                    pressed,
                                    false,
                                    destructive,
                                    BAR_BG,
                                );
                            }
                            return 1;
                        }
                    }
                }
                0
            }
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as u16;
                let code = ((wparam >> 16) & 0xFFFF) as u16;

                if id >= ID_TOOL_BASE
                    && usize::from(id - ID_TOOL_BASE) < WinEditorTool::all().len()
                    && code == BN_CLICKED as u16
                {
                    let tool = WinEditorTool::all()[usize::from(id - ID_TOOL_BASE)];
                    select_editor_tool(hwnd, tool);
                    return 0;
                }

                if id == ID_BTN_COLOR && code == BN_CLICKED as u16 {
                    let initial = EDITORS.with(|slot| {
                        slot.borrow()
                            .get(&(hwnd as isize))
                            .map_or(RgbaColor::rgb(235, 55, 50), |ed| ed.ctrl.color())
                    });
                    // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
                    if let Some(chosen) = unsafe { choose_color_dialog(hwnd, initial) } {
                        let handles = EDITORS.with(|slot| {
                            let mut map = slot.borrow_mut();
                            let ed = map.get_mut(&(hwnd as isize))?;
                            ed.ctrl.set_color(chosen);
                            Some((ed.controls.btn_color, ed.controls.canvas_hwnd))
                        });
                        if let Some((btn_color, canvas_hwnd)) = handles {
                            // SAFETY: Repainting color swatch and returning keyboard focus to canvas.
                            unsafe {
                                InvalidateRect(btn_color, ptr::null(), 0);
                                SetFocus(canvas_hwnd);
                            }
                        }
                    }
                    return 0;
                }

                if id == ID_CMB_SIZE && (code == CBN_SELCHANGE as u16 || code == CBN_CLOSEUP as u16)
                {
                    let handles = EDITORS.with(|slot| {
                        slot.borrow()
                            .get(&(hwnd as isize))
                            .map(|ed| (ed.controls.cmb_size, ed.controls.canvas_hwnd))
                    });
                    if let Some((cmb, canvas_hwnd)) = handles {
                        // SAFETY: Querying ComboBox selection with no `RefCell` borrow active.
                        let sel = unsafe { SendMessageW(cmb, CB_GETCURSEL, 0, 0) };
                        if sel >= 0 {
                            let idx = (sel as usize).min(STROKE_PRESETS.len() - 1);
                            EDITORS.with(|slot| {
                                if let Some(ed) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
                                    ed.ctrl.set_stroke_and_font_size(
                                        STROKE_PRESETS[idx],
                                        FONT_PRESETS[idx],
                                    );
                                }
                            });
                        }
                        if code == CBN_CLOSEUP as u16 {
                            // SAFETY: Restoring focus to canvas after dropdown closes.
                            unsafe { SetFocus(canvas_hwnd) };
                        }
                    }
                    return 0;
                }

                if code == BN_CLICKED as u16 {
                    execute_editor_action(hwnd, id);
                }
                0
            }
            WM_PAINT => {
                // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
                let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
                // SAFETY: Paired with `EndPaint` below.
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                // SAFETY: Querying live editor client bounds.
                unsafe { GetClientRect(hwnd, &mut rc) };
                let dpi = EDITORS
                    .with(|slot| slot.borrow().get(&(hwnd as isize)).map_or(96, |ed| ed.dpi));
                let layout = EditorLayout::compute(
                    (rc.right - rc.left).max(1),
                    (rc.bottom - rc.top).max(1),
                    dpi,
                );
                let div_color = RgbaColor::rgb(212, 220, 232);
                // SAFETY: Drawing crisp 1px horizontal dividers bounding top and bottom bars.
                unsafe {
                    fill_solid_rect(
                        hdc,
                        UiRect::new(
                            0,
                            (layout.top_bar.bottom() - 1).max(0),
                            layout.top_bar.width,
                            1,
                        ),
                        div_color,
                    );
                    fill_solid_rect(
                        hdc,
                        UiRect::new(0, layout.bottom_bar.y, layout.bottom_bar.width, 1),
                        div_color,
                    );
                    EndPaint(hwnd, &ps);
                }
                0
            }
            WM_KEYDOWN => {
                let _ = handle_editor_keydown(hwnd, wparam);
                0
            }
            WM_DESTROY => {
                let removed = EDITORS.with(|slot| slot.borrow_mut().remove(&(hwnd as isize)));
                if let Some(ed) = removed {
                    CANVAS_TO_EDITOR.with(|slot| {
                        slot.borrow_mut()
                            .remove(&(ed.controls.canvas_hwnd as isize));
                    });
                    // SAFETY: Freeing GDI fonts and brush owned exclusively by this editor window.
                    unsafe {
                        if !ed.ui_font.is_null() {
                            DeleteObject(ed.ui_font);
                        }
                        if !ed.status_font.is_null() {
                            DeleteObject(ed.status_font);
                        }
                        if !ed.bar_brush.is_null() {
                            DeleteObject(ed.bar_brush);
                        }
                    }
                }
                // Never call `PostQuitMessage` here so closing an editor does not kill the tray app.
                0
            }
            _ => {
                // SAFETY: Forward unhandled messages.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }

    /// Computes the active [`CanvasViewport`] for `canvas_hwnd` belonging to `editor_hwnd`.
    ///
    /// # Arguments
    /// * `editor_hwnd` - Parent editor window handle.
    /// * `canvas_hwnd` - Canvas child window handle.
    ///
    /// # Returns
    /// * `Option<CanvasViewport>` - Current viewport projection, or `None` if editor is gone.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if let Some(vp) = current_canvas_viewport(ed_hwnd, canvas_hwnd) { ... }
    /// ```
    fn current_canvas_viewport(editor_hwnd: HWND, canvas_hwnd: HWND) -> Option<CanvasViewport> {
        let mut rc = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: Querying live canvas bounds.
        unsafe { GetClientRect(canvas_hwnd, &mut rc) };
        let cw = (rc.right - rc.left).max(1);
        let ch = (rc.bottom - rc.top).max(1);
        EDITORS.with(|slot| {
            let map = slot.borrow();
            let ed = map.get(&(editor_hwnd as isize))?;
            let (iw, ih) = ed.ctrl.image_dimensions();
            let pad = scale_for_dpi(16, ed.dpi);
            Some(CanvasViewport::compute(
                cw,
                ch,
                iw as i32,
                ih as i32,
                ed.scroll_x,
                ed.scroll_y,
                pad,
            ))
        })
    }

    /// Applies a scrollbar step (`WM_HSCROLL` or `WM_VSCROLL`) to the editor canvas.
    ///
    /// # Arguments
    /// * `editor_hwnd` - Parent editor window handle.
    /// * `canvas_hwnd` - Canvas child window handle.
    /// * `vertical` - `true` for vertical scrollbar, `false` for horizontal.
    /// * `wparam` - Scrollbar notification `wParam`.
    ///
    /// # Returns
    /// * `()` - Updates scroll position and repaints canvas.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// handle_canvas_scroll(ed_hwnd, canvas_hwnd, true, wparam);
    /// ```
    fn handle_canvas_scroll(editor_hwnd: HWND, canvas_hwnd: HWND, vertical: bool, wparam: WPARAM) {
        let bar = if vertical { SB_VERT } else { SB_HORZ };
        let mut si = SCROLLINFO {
            cbSize: size_of::<SCROLLINFO>() as u32,
            fMask: SIF_ALL,
            nMin: 0,
            nMax: 0,
            nPage: 0,
            nPos: 0,
            nTrackPos: 0,
        };
        // SAFETY: Querying current Win32 scrollbar state.
        unsafe { GetScrollInfo(canvas_hwnd, bar, &mut si) };

        let code = (wparam & 0xFFFF) as u32;
        let step = 32;
        let page = (si.nPage as i32).max(step);
        let new_pos = match code {
            c if c == SB_LINEUP as u32 || c == SB_LINELEFT as u32 => si.nPos - step,
            c if c == SB_LINEDOWN as u32 || c == SB_LINERIGHT as u32 => si.nPos + step,
            c if c == SB_PAGEUP as u32 || c == SB_PAGELEFT as u32 => si.nPos - page,
            c if c == SB_PAGEDOWN as u32 || c == SB_PAGERIGHT as u32 => si.nPos + page,
            c if c == SB_THUMBTRACK as u32 || c == SB_THUMBPOSITION as u32 => si.nTrackPos,
            _ => return,
        };

        let Some(vp) = current_canvas_viewport(editor_hwnd, canvas_hwnd) else {
            return;
        };
        let clamped = if vertical {
            new_pos.clamp(0, vp.max_scroll_y)
        } else {
            new_pos.clamp(0, vp.max_scroll_x)
        };
        EDITORS.with(|slot| {
            if let Some(ed) = slot.borrow_mut().get_mut(&(editor_hwnd as isize)) {
                if vertical {
                    ed.scroll_y = clamped;
                } else {
                    ed.scroll_x = clamped;
                }
            }
        });

        si.fMask = SIF_POS;
        si.nPos = clamped;
        // SAFETY: Applying updated scroll thumb position and repainting canvas.
        unsafe {
            SetScrollInfo(canvas_hwnd, bar, &si, 1);
            InvalidateRect(canvas_hwnd, ptr::null(), 0);
        }
    }

    /// Double-buffered Win32 window procedure for the scrollable annotation canvas child window.
    ///
    /// Handles mouse annotation gestures, live dashed cyan rubber-band previews, `Select` drag-moving,
    /// `Text` modal prompts + GDI CJK rasterization, scrollbars, and mouse-wheel scrolling.
    ///
    /// # Arguments
    /// * `hwnd` - Canvas child window handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the UI thread.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `RiftShotEditorCanvasClass`.
    /// ```
    unsafe extern "system" fn editor_canvas_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        let Some(editor_key) =
            CANVAS_TO_EDITOR.with(|slot| slot.borrow().get(&(hwnd as isize)).copied())
        else {
            // SAFETY: Default handler before registration completes or after removal.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        };
        let editor_hwnd = editor_key as HWND;
        let low_x = (lparam & 0xFFFF) as i16 as i32;
        let low_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

        match msg {
            WM_ERASEBKGND => 1,
            WM_HSCROLL => {
                handle_canvas_scroll(editor_hwnd, hwnd, false, wparam);
                0
            }
            WM_VSCROLL => {
                handle_canvas_scroll(editor_hwnd, hwnd, true, wparam);
                0
            }
            WM_MOUSEWHEEL => {
                let delta = ((wparam >> 16) & 0xFFFF) as i16;
                // SAFETY: `GetKeyState` has no preconditions.
                let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
                let step = -(i32::from(delta) / 120) * 60;
                if let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) {
                    let (new_sx, new_sy) = if shift_down {
                        ((vp.scroll_x + step).clamp(0, vp.max_scroll_x), vp.scroll_y)
                    } else {
                        (vp.scroll_x, (vp.scroll_y + step).clamp(0, vp.max_scroll_y))
                    };
                    EDITORS.with(|slot| {
                        if let Some(ed) = slot.borrow_mut().get_mut(&editor_key) {
                            ed.scroll_x = new_sx;
                            ed.scroll_y = new_sy;
                        }
                    });
                    sync_canvas_scrollbars(editor_hwnd);
                }
                0
            }
            WM_LBUTTONDOWN => {
                // SAFETY: Focusing canvas and capturing pointer for clean drag tracking.
                unsafe {
                    SetFocus(hwnd);
                }
                let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                    return 0;
                };
                let (ix, iy) = vp.screen_to_image(low_x, low_y);
                let pt = Point2D::new(ix, iy);

                enum DownAction {
                    None,
                    CaptureDrag,
                    SelectStatus(String),
                    PromptText {
                        font_size: f32,
                        color: RgbaColor,
                        dpi: u32,
                    },
                }

                let action = EDITORS.with(|slot| {
                    let mut map = slot.borrow_mut();
                    let Some(ed) = map.get_mut(&editor_key) else {
                        return DownAction::None;
                    };
                    let (iw, ih) = ed.ctrl.image_dimensions();
                    let clamped_pt = Point2D::new(
                        ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                        iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                    );
                    let near_image = ix >= -12.0
                        && ix <= iw as f32 + 12.0
                        && iy >= -12.0
                        && iy <= ih as f32 + 12.0;
                    match ed.ctrl.tool() {
                        WinEditorTool::Select => {
                            let hit = ed.ctrl.select_at(ix, iy);
                            ed.dragging_selection = hit.is_some();
                            ed.last_select_pt = pt;
                            if let Some(id) = hit {
                                DownAction::SelectStatus(format!(
                                    "Selected annotation #{id} (drag to move, Delete to remove)"
                                ))
                            } else {
                                DownAction::SelectStatus("No annotation selected".to_string())
                            }
                        }
                        WinEditorTool::Text => {
                            if !near_image {
                                return DownAction::None;
                            }
                            DownAction::PromptText {
                                font_size: ed.ctrl.font_size(),
                                color: ed.ctrl.color(),
                                dpi: ed.dpi,
                            }
                        }
                        _ => {
                            if !near_image {
                                return DownAction::None;
                            }
                            ed.stroke_points.clear();
                            ed.stroke_points.push(clamped_pt);
                            DownAction::CaptureDrag
                        }
                    }
                });

                match action {
                    DownAction::CaptureDrag => {
                        // SAFETY: Capturing pointer during annotation stroke drag.
                        unsafe {
                            SetCapture(hwnd);
                            InvalidateRect(hwnd, ptr::null(), 0);
                        }
                    }
                    DownAction::SelectStatus(status) => {
                        let dragging = EDITORS.with(|slot| {
                            slot.borrow()
                                .get(&editor_key)
                                .is_some_and(|ed| ed.dragging_selection)
                        });
                        if dragging {
                            // SAFETY: Capturing pointer while dragging selected annotation.
                            unsafe { SetCapture(hwnd) };
                        }
                        set_editor_status(editor_hwnd, &status);
                    }
                    DownAction::PromptText {
                        font_size,
                        color,
                        dpi,
                    } => {
                        // Prompt user with native Win32 modal text input dialog (no RefCell borrow held!)
                        // SAFETY: `editor_hwnd` is the live parent editor window.
                        if let Some(entered) = unsafe { prompt_text_dialog(editor_hwnd, dpi) } {
                            let bmp = rasterize_text_gdi(&entered, font_size, color);
                            let commit_res = EDITORS.with(|slot| {
                                let mut map = slot.borrow_mut();
                                let ed = map.get_mut(&editor_key)?;
                                let (iw, ih) = ed.ctrl.image_dimensions();
                                let anchor = Point2D::new(
                                    ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                                    iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                                );
                                let res = ed.ctrl.commit_stroke(&[anchor], Some(entered), bmp);
                                let next_step = ed.ctrl.next_step_number();
                                Some((res, next_step))
                            });
                            if let Some((res, next_step)) = commit_res {
                                match res {
                                    Ok(Some(id)) => refresh_editor_canvas(
                                        editor_hwnd,
                                        Some(&format!("Added text #{id} · Next step: {next_step}")),
                                    ),
                                    Ok(None) => {}
                                    Err(err) => {
                                        // SAFETY: `editor_hwnd` is live.
                                        unsafe { show_error_box(editor_hwnd, &err.to_string()) };
                                    }
                                }
                            }
                        }
                    }
                    DownAction::None => {}
                }
                0
            }
            WM_MOUSEMOVE => {
                let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                    return 0;
                };
                let (ix, iy) = vp.screen_to_image(low_x, low_y);
                let pt = Point2D::new(ix, iy);

                let (moved_sel, active_preview) = EDITORS.with(|slot| {
                    let mut map = slot.borrow_mut();
                    let Some(ed) = map.get_mut(&editor_key) else {
                        return (false, false);
                    };
                    if ed.dragging_selection {
                        let dx = pt.x - ed.last_select_pt.x;
                        let dy = pt.y - ed.last_select_pt.y;
                        ed.last_select_pt = pt;
                        let moved = ed.ctrl.move_selected(dx, dy).unwrap_or(false);
                        return (moved, false);
                    }
                    if ed.stroke_points.is_empty() {
                        return (false, false);
                    }
                    let (iw, ih) = ed.ctrl.image_dimensions();
                    let clamped_pt = Point2D::new(
                        ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                        iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                    );
                    if ed.ctrl.tool().is_freehand() {
                        let should_push = ed.stroke_points.last().is_none_or(|prev| {
                            let dx = clamped_pt.x - prev.x;
                            let dy = clamped_pt.y - prev.y;
                            dx * dx + dy * dy >= 4.0
                        });
                        if should_push {
                            ed.stroke_points.push(clamped_pt);
                        }
                    } else if ed.stroke_points.len() >= 2 {
                        ed.stroke_points[1] = clamped_pt;
                    } else {
                        ed.stroke_points.push(clamped_pt);
                    }
                    (false, true)
                });

                if moved_sel {
                    refresh_editor_canvas(editor_hwnd, None);
                } else if active_preview {
                    // SAFETY: Repaint live dashed rubber-band preview.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                0
            }
            WM_LBUTTONUP => {
                // SAFETY: Releasing pointer capture taken on `WM_LBUTTONDOWN`.
                unsafe { ReleaseCapture() };

                let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                    return 0;
                };
                let (ix, iy) = vp.screen_to_image(low_x, low_y);

                let commit = EDITORS.with(|slot| {
                    let mut map = slot.borrow_mut();
                    let ed = map.get_mut(&editor_key)?;
                    if ed.dragging_selection {
                        ed.dragging_selection = false;
                        return None;
                    }
                    if ed.stroke_points.is_empty() {
                        return None;
                    }
                    let (iw, ih) = ed.ctrl.image_dimensions();
                    let clamped_end = Point2D::new(
                        ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                        iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                    );
                    let mut pts = std::mem::take(&mut ed.stroke_points);
                    if ed.ctrl.tool().is_freehand() {
                        pts.push(clamped_end);
                    } else if pts.len() >= 2 {
                        pts[1] = clamped_end;
                    } else {
                        pts.push(clamped_end);
                    }
                    let res = ed.ctrl.commit_stroke(&pts, None, None);
                    let next_step = ed.ctrl.next_step_number();
                    Some((res, next_step))
                });

                match commit {
                    Some((Ok(Some(id)), next_step)) => {
                        refresh_editor_canvas(
                            editor_hwnd,
                            Some(&format!("Added #{id} · Next step: {next_step}")),
                        );
                    }
                    Some((Ok(None), _)) => {
                        // SAFETY: Clear any ephemeral preview strokes.
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                    Some((Err(err), _)) => {
                        // SAFETY: `editor_hwnd` is live.
                        unsafe { show_error_box(editor_hwnd, &err.to_string()) };
                    }
                    None => {}
                }
                0
            }
            WM_KEYDOWN => {
                let _ = handle_editor_keydown(editor_hwnd, wparam);
                0
            }
            WM_PAINT => {
                // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
                let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
                // SAFETY: Paired with `EndPaint` below.
                let hdc = unsafe { BeginPaint(hwnd, &mut ps) };

                let mut rc = RECT {
                    left: 0,
                    top: 0,
                    right: 0,
                    bottom: 0,
                };
                // SAFETY: Querying live canvas bounds.
                unsafe { GetClientRect(hwnd, &mut rc) };
                let cw = (rc.right - rc.left).max(1);
                let ch = (rc.bottom - rc.top).max(1);

                let paint_data = EDITORS.with(|slot| {
                    let map = slot.borrow();
                    let ed = map.get(&editor_key)?;
                    let (iw, ih) = ed.ctrl.image_dimensions();
                    let pad = scale_for_dpi(16, ed.dpi);
                    let vp = CanvasViewport::compute(
                        cw,
                        ch,
                        iw as i32,
                        ih as i32,
                        ed.scroll_x,
                        ed.scroll_y,
                        pad,
                    );
                    Some((
                        iw as i32,
                        ih as i32,
                        ed.rendered_bgra.clone(),
                        ed.stroke_points.clone(),
                        ed.ctrl.tool(),
                        vp,
                    ))
                });

                // SAFETY: Double-buffered GDI paint with deterministic handle cleanup.
                unsafe {
                    let mem_dc = CreateCompatibleDC(hdc);
                    let mem_bmp = CreateCompatibleBitmap(hdc, cw, ch);
                    let old_bmp = SelectObject(mem_dc, mem_bmp);

                    fill_solid_rect(mem_dc, UiRect::new(0, 0, cw, ch), CANVAS_BG);

                    if let Some((iw, ih, bgra, preview_pts, active_tool, vp)) = paint_data {
                        let mut bmi: BITMAPINFO = std::mem::zeroed();
                        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                        bmi.bmiHeader.biWidth = iw;
                        bmi.bmiHeader.biHeight = -ih;
                        bmi.bmiHeader.biPlanes = 1;
                        bmi.bmiHeader.biBitCount = 32;
                        bmi.bmiHeader.biCompression = BI_RGB;

                        StretchDIBits(
                            mem_dc,
                            vp.origin_x,
                            vp.origin_y,
                            iw,
                            ih,
                            0,
                            0,
                            iw,
                            ih,
                            bgra.as_ptr().cast(),
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );

                        // Crisp subtle frame around image bounds
                        draw_stroked_rect(
                            mem_dc,
                            UiRect::new(vp.origin_x - 1, vp.origin_y - 1, iw + 2, ih + 2),
                            1,
                            RgbaColor::rgb(72, 78, 88),
                        );

                        // Live dashed cyan rubber-band preview while dragging
                        if preview_pts.len() >= 2
                            && let (Some(&first), Some(&last)) =
                                (preview_pts.first(), preview_pts.last())
                        {
                            let pen = CreatePen(
                                PS_DASH,
                                1,
                                rgb_to_colorref(RgbaColor::rgb(41, 184, 255)),
                            );
                            let old_pen = SelectObject(mem_dc, pen);
                            let old_brush = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
                            SetBkMode(mem_dc, TRANSPARENT as i32);

                            match active_tool {
                                WinEditorTool::Highlighter
                                | WinEditorTool::MosaicBrush
                                | WinEditorTool::BlurBrush => {
                                    let win_pts: Vec<POINT> = preview_pts
                                        .iter()
                                        .map(|p| {
                                            let (sx, sy) = vp.image_to_screen(p.x, p.y);
                                            POINT { x: sx, y: sy }
                                        })
                                        .collect();
                                    Polyline(mem_dc, win_pts.as_ptr(), win_pts.len() as i32);
                                }
                                WinEditorTool::Line | WinEditorTool::Arrow => {
                                    let (x0, y0) = vp.image_to_screen(first.x, first.y);
                                    let (x1, y1) = vp.image_to_screen(last.x, last.y);
                                    MoveToEx(mem_dc, x0, y0, ptr::null_mut());
                                    LineTo(mem_dc, x1, y1);
                                }
                                _ => {
                                    let (x0, y0) = vp.image_to_screen(first.x, first.y);
                                    let (x1, y1) = vp.image_to_screen(last.x, last.y);
                                    Rectangle(
                                        mem_dc,
                                        x0.min(x1),
                                        y0.min(y1),
                                        x0.max(x1),
                                        y0.max(y1),
                                    );
                                }
                            }

                            SelectObject(mem_dc, old_pen);
                            SelectObject(mem_dc, old_brush);
                            if !pen.is_null() {
                                DeleteObject(pen);
                            }
                        }
                    }

                    BitBlt(hdc, 0, 0, cw, ch, mem_dc, 0, 0, SRCCOPY);
                    SelectObject(mem_dc, old_bmp);
                    DeleteObject(mem_bmp);
                    DeleteDC(mem_dc);
                    EndPaint(hwnd, &ps);
                }
                0
            }
            _ => {
                // SAFETY: Default Win32 message forwarding.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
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

    #[test]
    fn win_editor_supports_all_13_tools_and_brush_polylines() {
        assert_eq!(WinEditorTool::all().len(), 13);
        let base = RgbaImage::filled(160, 120, RgbaColor::white()).expect("valid");
        let mut editor = WinEditorController::new(base);
        editor.set_stroke_and_font_size(5.0, 22.0);

        editor.set_tool(WinEditorTool::MosaicBrush);
        let mb_id = editor
            .commit_stroke(
                &[
                    Point2D::new(10.0, 10.0),
                    Point2D::new(30.0, 25.0),
                    Point2D::new(50.0, 40.0),
                ],
                None,
                None,
            )
            .expect("mosaic brush");
        assert_eq!(mb_id, Some(1));

        editor.set_tool(WinEditorTool::BlurBrush);
        let bb_id = editor
            .commit_stroke(
                &[Point2D::new(60.0, 20.0), Point2D::new(90.0, 60.0)],
                None,
                None,
            )
            .expect("blur brush");
        assert_eq!(bb_id, Some(2));

        editor.set_tool(WinEditorTool::Text);
        let txt_id = editor
            .commit_stroke(&[Point2D::new(20.0, 70.0)], Some("Hello".to_string()), None)
            .expect("text");
        assert_eq!(txt_id, Some(3));
        assert!(editor.select_at(25.0, 75.0).is_some());
        assert!(editor.move_selected(5.0, 5.0).expect("move"));
    }

    #[test]
    fn editor_layout_accommodates_all_toolbar_buttons_at_wide_and_narrow_widths() {
        use crate::ui::EditorLayout;

        let wide = EditorLayout::compute(1040, 700, 96);
        assert_eq!(wide.top_bar.height, 42);
        assert_eq!(wide.canvas.y, 42);
        assert_eq!(wide.bottom_bar.bottom(), 700);

        let narrow = EditorLayout::compute(720, 500, 96);
        assert_eq!(narrow.top_bar.height, 76);
        assert_eq!(narrow.canvas.y, 76);
        assert_eq!(narrow.bottom_bar.bottom(), 500);
    }
}
