//! Multi-point stroke and tool-gesture commitment for [`WinEditorController`].

use riftshot_core::annotate::{AnnotationKind, Point2D, RasterTextBitmap};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaColor;

use super::{WinEditorController, WinEditorTool, tool};

/// Remaining room from `start` toward the origin or the far edge.
///
/// # Arguments
/// * `start` - Drag start on this axis, in image pixels.
/// * `limit` - Far edge of the screenshot on this axis (`width` or `height`).
/// * `sign` - `-1.0` toward the origin, otherwise toward the far edge.
///
/// # Returns
/// * `f32` - Non-negative distance that stays inside `0..=limit`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let room = axis_room(99.5, 100.0, 1.0);
/// assert_eq!(room, 0.5);
/// ```
fn axis_room(start: f32, limit: f32, sign: f32) -> f32 {
    if sign > 0.0 {
        (limit - start).max(0.0)
    } else {
        start.max(0.0)
    }
}

/// Picks the Shift-square expansion sign for one axis.
///
/// A drag keeps its own direction. A zero delta, or a start whose remaining
/// room is below the 2px crop minimum, grows toward the side with more room so
/// a press inside the last pixel still produces an inward square.
///
/// # Arguments
/// * `delta` - Pointer delta on this axis, in image pixels.
/// * `start` - Drag start on this axis, in image pixels.
/// * `limit` - Far edge of the screenshot on this axis (`width` or `height`).
/// * `requested` - Unconstrained square side length in image pixels.
///
/// # Returns
/// * `f32` - `-1.0` to expand toward the origin, otherwise `1.0`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let sign = expand_sign(0.0, 99.5, 100.0, 20.0);
/// assert_eq!(sign, -1.0);
/// ```
fn expand_sign(delta: f32, start: f32, limit: f32, requested: f32) -> f32 {
    let room_pos = axis_room(start, limit, 1.0);
    let room_neg = axis_room(start, limit, -1.0);
    let mut sign = if delta < 0.0 {
        -1.0
    } else if delta > 0.0 {
        1.0
    } else if room_pos < room_neg {
        -1.0
    } else {
        1.0
    };
    let room = axis_room(start, limit, sign);
    let other = axis_room(start, limit, -sign);
    if room < requested.min(2.0) && other > room {
        sign = -sign;
    }
    sign
}

/// Returns a unit direction for a Shift-snapped angle.
///
/// Axis-aligned snaps use exact `0`/`±1` components so `f32` `sin`/`cos` noise
/// cannot push a horizontal or vertical line off the screenshot edge.
///
/// # Arguments
/// * `snapped` - Angle in radians after snapping to a multiple of 45 degrees.
///
/// # Returns
/// * `(f32, f32)` - Unit direction `(dx, dy)`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (dx, dy) = snapped_unit_direction(std::f32::consts::PI);
/// assert_eq!((dx, dy), (-1.0, 0.0));
/// ```
fn snapped_unit_direction(snapped: f32) -> (f32, f32) {
    let octant = (snapped / std::f32::consts::FRAC_PI_4).round() as i32;
    let diag = std::f32::consts::FRAC_1_SQRT_2;
    match octant.rem_euclid(8) {
        0 => (1.0, 0.0),
        1 => (diag, diag),
        2 => (0.0, 1.0),
        3 => (-diag, diag),
        4 => (-1.0, 0.0),
        5 => (-diag, -diag),
        6 => (0.0, -1.0),
        _ => (diag, -diag),
    }
}

/// Returns how far a ray can travel from `start` before leaving the screenshot.
///
/// Direction components at or below `1e-6` are treated as axis-aligned so a
/// snapped horizontal or vertical line is not shortened by trig noise.
///
/// # Arguments
/// * `start` - Ray origin in image pixels.
/// * `dir_x` - Unit direction on X.
/// * `dir_y` - Unit direction on Y.
/// * `width` - Screenshot width in pixels.
/// * `height` - Screenshot height in pixels.
///
/// # Returns
/// * `f32` - Non-negative travel distance that stays inside `0..=width` and `0..=height`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let travel = max_ray_length(Point2D::new(100.0, 40.0), 1.0, 0.0, 100.0, 80.0);
/// assert_eq!(travel, 0.0);
/// ```
fn max_ray_length(start: Point2D, dir_x: f32, dir_y: f32, width: f32, height: f32) -> f32 {
    const AXIS_EPS: f32 = 1e-6;
    let mut travel = f32::INFINITY;
    if dir_x > AXIS_EPS {
        travel = travel.min((width - start.x) / dir_x);
    } else if dir_x < -AXIS_EPS {
        travel = travel.min((0.0 - start.x) / dir_x);
    }
    if dir_y > AXIS_EPS {
        travel = travel.min((height - start.y) / dir_y);
    } else if dir_y < -AXIS_EPS {
        travel = travel.min((0.0 - start.y) / dir_y);
    }
    travel.max(0.0)
}

/// Applies `Shift` aspect or angle constraints and keeps the result on the screenshot.
///
/// Squares and circles grow inward when the drag starts on the far edge or
/// inside the last pixel, so a Shift-constrained crop or shape cannot leave the
/// image. Lines and arrows keep the snapped angle and shorten if the
/// unconstrained end would leave the image.
///
/// # Arguments
/// * `tool` - Active annotation drawing tool.
/// * `start` - Drag start coordinate in image pixels.
/// * `end` - Raw drag end coordinate in image pixels.
/// * `shift` - `true` while the `Shift` key is held.
/// * `width` - Screenshot width in pixels.
/// * `height` - Screenshot height in pixels.
///
/// # Returns
/// * [`Point2D`] - Constrained drag end, clamped to `0..=width` and `0..=height`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::Point2D;
/// use riftshot_win_shell::editor::{WinEditorTool, constrain_draw_point};
///
/// let start = Point2D::new(100.0, 80.0);
/// let end = constrain_draw_point(WinEditorTool::Crop, start, start, true, 100, 80);
/// assert_eq!((end.x, end.y), (100.0, 80.0));
/// ```
#[must_use]
pub fn constrain_draw_point(
    tool: WinEditorTool,
    start: Point2D,
    end: Point2D,
    shift: bool,
    width: u32,
    height: u32,
) -> Point2D {
    let end = clamp_draw_point(end.x, end.y, width, height);
    if !shift {
        return end;
    }
    let start = clamp_draw_point(start.x, start.y, width, height);
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let image_w = width as f32;
    let image_h = height as f32;
    match tool {
        WinEditorTool::Line | WinEditorTool::Arrow => {
            let step = std::f32::consts::FRAC_PI_4;
            let snapped = (dy.atan2(dx) / step).round() * step;
            let (dir_x, dir_y) = snapped_unit_direction(snapped);
            let len = dx
                .hypot(dy)
                .min(max_ray_length(start, dir_x, dir_y, image_w, image_h));
            clamp_draw_point(start.x + dir_x * len, start.y + dir_y * len, width, height)
        }
        WinEditorTool::Rect
        | WinEditorTool::RoundedRect
        | WinEditorTool::Ellipse
        | WinEditorTool::MosaicRect
        | WinEditorTool::BlurRect
        | WinEditorTool::Spotlight
        | WinEditorTool::Mask
        | WinEditorTool::Crop => {
            let requested = dx.abs().max(dy.abs());
            let sign_x = expand_sign(dx, start.x, image_w, requested);
            let sign_y = expand_sign(dy, start.y, image_h, requested);
            let max_x = axis_room(start.x, image_w, sign_x);
            let max_y = axis_room(start.y, image_h, sign_y);
            let side = requested.min(max_x).min(max_y);
            Point2D::new(start.x + sign_x * side, start.y + sign_y * side)
        }
        _ => end,
    }
}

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
