//! Multi-point stroke and tool-gesture commitment for [`WinEditorController`].

use riftshot_core::annotate::{AnnotationKind, Point2D, RasterTextBitmap};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaColor;

use super::{WinEditorController, WinEditorTool, tool};

/// Clamps an image-space pointer onto the screenshot, including the far edge.
///
/// The far edge is `width` by `height`, matching the macOS editor, so a drag to
/// the border can cover the last pixel row and column.
///
/// # Arguments
/// * `x` - Pointer X in image pixels.
/// * `y` - Pointer Y in image pixels.
/// * `width` - Screenshot width in pixels.
/// * `height` - Screenshot height in pixels.
///
/// # Returns
/// * [`Point2D`] - Point clamped to `0..=width` and `0..=height`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::editor::clamp_draw_point;
///
/// let edge = clamp_draw_point(140.0, -4.0, 100, 80);
/// assert_eq!((edge.x, edge.y), (100.0, 0.0));
/// ```
#[must_use]
pub fn clamp_draw_point(x: f32, y: f32, width: u32, height: u32) -> Point2D {
    Point2D::new(x.clamp(0.0, width as f32), y.clamp(0.0, height as f32))
}

impl WinEditorController {
    /// Commits a multi-point stroke gesture according to the currently selected [`WinEditorTool`].
    ///
    /// Supports freehand polyline strokes (`Highlighter`, `Pen`, `Eraser`, `MosaicBrush`, `BlurBrush`),
    /// geometric shapes, auto-incrementing step badges, and optional GDI-rasterized Unicode/CJK text bitmaps.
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
        if self.tool == WinEditorTool::Crop {
            let res = tool::apply_editor_crop(
                &mut self.session,
                &mut self.selected_id,
                x,
                y,
                raw_w,
                raw_h,
            )?;
            self.extra_ids.clear();
            return Ok(res);
        }
        let kind = match self.tool {
            WinEditorTool::Select => {
                self.extra_ids.clear();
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
                    line_style: self.line_style,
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
                    line_style: self.line_style,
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
                stroke_width: riftshot_core::annotate::eraser_nib_diameter(self.stroke_width),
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
            WinEditorTool::Callout => AnnotationKind::Callout {
                x: end.x,
                y: end.y,
                text: text.unwrap_or_else(|| crate::state::wtr("editor.default_note").to_string()),
                font_family: self.font_family.clone(),
                font_size: self.font_size,
                text_color: self.color,
                background_color: None,
                padding: 6.0,
                corner_radius: 8.0,
                style: self.callout_style,
                tail_tip: start,
                raster_bitmap,
            },
            WinEditorTool::Text => AnnotationKind::Text {
                x: start.x,
                y: start.y,
                text: text.unwrap_or_else(|| crate::state::wtr("editor.default_note").to_string()),
                font_family: self.font_family.clone(),
                font_size: self.font_size,
                text_color: self.color,
                background_color: None,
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
                    block_size: riftshot_core::annotate::stroke_width_to_redaction_px(
                        self.stroke_width,
                    ),
                }
            }
            WinEditorTool::MosaicBrush => AnnotationKind::MosaicBrush {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                radius: self.stroke_width.max(8.0),
                block_size: riftshot_core::annotate::stroke_width_to_redaction_px(
                    self.stroke_width,
                ),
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
                    radius: riftshot_core::annotate::stroke_width_to_redaction_px(
                        self.stroke_width,
                    ),
                }
            }
            WinEditorTool::BlurBrush => AnnotationKind::BlurBrush {
                points: if points.len() >= 2 {
                    points.to_vec()
                } else {
                    vec![start, end]
                },
                brush_radius: self.stroke_width.max(8.0),
                blur_radius: riftshot_core::annotate::stroke_width_to_redaction_px(
                    self.stroke_width,
                ),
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
        self.extra_ids.clear();
        Ok(Some(id))
    }
}
