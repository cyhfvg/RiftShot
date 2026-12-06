//! Annotation validation, translation, handle resizing, and top-most hit-testing math.

use crate::capture_math::ResizeHandle;
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;
use crate::text_render::{dist_point_to_segment, glyph_ink_pad, measure_text};

use super::raster::sdf_rounded_rect;
use super::{AnnotationKind, Point2D};

/// Validates geometry and parameter invariants on an [`AnnotationKind`].
///
/// # Arguments
/// * `kind` - Candidate annotation primitive.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` when all fields are valid and finite.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidAnnotation`] when coordinates are non-finite, dimensions are negative,
///   stroke widths are negative, or polyline point lists are empty.
///
/// # Examples
/// ```ignore
/// validate_annotation(&kind)?;
/// ```
pub(super) fn validate_annotation(kind: &AnnotationKind) -> CoreResult<()> {
    let invalid = |msg: &str| CoreError::InvalidAnnotation {
        reason: msg.to_string(),
    };
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_width,
            corner_radius,
            ..
        } => {
            if ![*x, *y, *width, *height, *stroke_width, *corner_radius]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(invalid("rect coordinates must be finite"));
            }
            if *width < 0.0 || *height < 0.0 || *stroke_width < 0.0 || *corner_radius < 0.0 {
                return Err(invalid(
                    "rect size, stroke_width, and corner_radius must be >= 0",
                ));
            }
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
            ..
        } => {
            if ![*x, *y, *width, *height, *stroke_width]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(invalid("ellipse coordinates must be finite"));
            }
            if *width < 0.0 || *height < 0.0 || *stroke_width < 0.0 {
                return Err(invalid("ellipse dimensions and stroke_width must be >= 0"));
            }
        }
        AnnotationKind::Line {
            start,
            end,
            stroke_width,
            ..
        } => {
            if ![start.x, start.y, end.x, end.y, *stroke_width]
                .into_iter()
                .all(f32::is_finite)
                || *stroke_width <= 0.0
            {
                return Err(invalid(
                    "line endpoints must be finite and stroke_width > 0",
                ));
            }
        }
        AnnotationKind::Arrow {
            start,
            end,
            stroke_width,
            head_length,
            head_width,
            ..
        } => {
            if ![
                start.x,
                start.y,
                end.x,
                end.y,
                *stroke_width,
                *head_length,
                *head_width,
            ]
            .into_iter()
            .all(f32::is_finite)
                || *stroke_width <= 0.0
                || *head_length <= 0.0
                || *head_width <= 0.0
            {
                return Err(invalid("arrow dimensions must be finite and positive"));
            }
        }
        AnnotationKind::Highlighter {
            points,
            stroke_width,
            ..
        } => {
            if points.is_empty()
                || !stroke_width.is_finite()
                || *stroke_width <= 0.0
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "highlighter requires non-empty finite points and stroke_width > 0",
                ));
            }
        }
        AnnotationKind::Pen {
            points,
            stroke_width,
            ..
        }
        | AnnotationKind::Eraser {
            points,
            stroke_width,
            ..
        } => {
            if points.is_empty()
                || !stroke_width.is_finite()
                || *stroke_width <= 0.0
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "pen/eraser requires non-empty finite points and stroke_width > 0",
                ));
            }
        }
        AnnotationKind::StepNumber {
            center,
            radius,
            font_size,
            ..
        } => {
            if ![center.x, center.y, *radius, *font_size]
                .into_iter()
                .all(f32::is_finite)
                || *radius <= 0.0
                || *font_size <= 0.0
            {
                return Err(invalid(
                    "step number center, radius, and font_size must be finite and positive",
                ));
            }
        }
        AnnotationKind::Text {
            x,
            y,
            font_size,
            padding,
            corner_radius,
            raster_bitmap,
            ..
        } => {
            if ![*x, *y, *font_size, *padding, *corner_radius]
                .into_iter()
                .all(f32::is_finite)
                || *font_size <= 0.0
                || *padding < 0.0
                || *corner_radius < 0.0
            {
                return Err(invalid("text parameters must be finite and valid"));
            }
            if let Some(bmp) = raster_bitmap {
                let expected = (bmp.width as usize)
                    .checked_mul(bmp.height as usize)
                    .and_then(|v| v.checked_mul(4));
                if expected != Some(bmp.rgba.len()) {
                    return Err(invalid(
                        "text raster_bitmap byte length does not match width*height*4",
                    ));
                }
            }
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            block_size,
        } => {
            if ![*x, *y, *width, *height].into_iter().all(f32::is_finite)
                || *width <= 0.0
                || *height <= 0.0
                || *block_size < 2
            {
                return Err(invalid(
                    "mosaic_rect requires positive dimensions and block_size >= 2",
                ));
            }
        }
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => {
            if points.is_empty()
                || !radius.is_finite()
                || *radius <= 0.0
                || *block_size < 2
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "mosaic_brush requires non-empty points, radius > 0, block_size >= 2",
                ));
            }
        }
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => {
            if ![*x, *y, *width, *height].into_iter().all(f32::is_finite)
                || *width <= 0.0
                || *height <= 0.0
                || *radius == 0
            {
                return Err(invalid(
                    "blur_rect requires positive dimensions and radius >= 1",
                ));
            }
        }
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => {
            if points.is_empty()
                || !brush_radius.is_finite()
                || *brush_radius <= 0.0
                || *blur_radius == 0
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "blur_brush requires non-empty points, brush_radius > 0, blur_radius >= 1",
                ));
            }
        }
        AnnotationKind::Spotlight {
            x,
            y,
            width,
            height,
            mask_color,
            ..
        }
        | AnnotationKind::Mask {
            x,
            y,
            width,
            height,
            mask_color,
            ..
        } => {
            let _ = mask_color;
            if ![*x, *y, *width, *height].into_iter().all(f32::is_finite)
                || *width < 0.0
                || *height < 0.0
            {
                return Err(invalid(
                    "spotlight/mask region must be finite non-negative and mask alpha 0..=255",
                ));
            }
        }
    }
    Ok(())
}

/// Translates any [`AnnotationKind`] in place by `(dx, dy)` pixels.
///
/// # Arguments
/// * `kind` - Annotation primitive to translate.
/// * `dx` - Horizontal offset in pixels.
/// * `dy` - Vertical offset in pixels.
///
/// # Returns
/// * `()` - Mutates coordinates in place.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// translate_kind(&mut item.kind, 10.0, -5.0);
/// ```
pub(super) fn translate_kind(kind: &mut AnnotationKind, dx: f32, dy: f32) {
    match kind {
        AnnotationKind::Rect { x, y, .. }
        | AnnotationKind::Ellipse { x, y, .. }
        | AnnotationKind::Text { x, y, .. }
        | AnnotationKind::MosaicRect { x, y, .. }
        | AnnotationKind::BlurRect { x, y, .. }
        | AnnotationKind::Spotlight { x, y, .. }
        | AnnotationKind::Mask { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            start.x += dx;
            start.y += dy;
            end.x += dx;
            end.y += dy;
        }
        AnnotationKind::StepNumber { center, .. } => {
            center.x += dx;
            center.y += dy;
        }
        AnnotationKind::Highlighter { points, .. }
        | AnnotationKind::MosaicBrush { points, .. }
        | AnnotationKind::BlurBrush { points, .. }
        | AnnotationKind::Pen { points, .. }
        | AnnotationKind::Eraser { points, .. } => {
            for p in points {
                p.x += dx;
                p.y += dy;
            }
        }
    }
}

/// Resizes an [`AnnotationKind`] or adjusts line/arrow endpoints based on a [`ResizeHandle`].
///
/// # Arguments
/// * `kind` - Annotation primitive to resize.
/// * `handle` - Active corner/edge handle.
/// * `dx` - Horizontal drag delta in pixels.
/// * `dy` - Vertical drag delta in pixels.
///
/// # Returns
/// * `()` - Mutates geometry in place.
///
/// # Errors / Exceptions
/// * None. Keeps bounding box dimensions `>= 2.0`.
///
/// # Examples
/// ```ignore
/// resize_kind(&mut item.kind, ResizeHandle::BottomRight, 12.0, 8.0);
/// ```
pub(super) fn resize_kind(kind: &mut AnnotationKind, handle: ResizeHandle, dx: f32, dy: f32) {
    let apply_box = |x: &mut f32, y: &mut f32, w: &mut f32, h: &mut f32| {
        let mut left = *x;
        let mut top = *y;
        let mut right = *x + *w;
        let mut bottom = *y + *h;
        match handle {
            ResizeHandle::TopLeft => {
                left += dx;
                top += dy;
            }
            ResizeHandle::Top => top += dy,
            ResizeHandle::TopRight => {
                right += dx;
                top += dy;
            }
            ResizeHandle::Right => right += dx,
            ResizeHandle::BottomRight => {
                right += dx;
                bottom += dy;
            }
            ResizeHandle::Bottom => bottom += dy,
            ResizeHandle::BottomLeft => {
                left += dx;
                bottom += dy;
            }
            ResizeHandle::Left => left += dx,
            ResizeHandle::Move | ResizeHandle::None | ResizeHandle::LineStart | ResizeHandle::LineEnd => {}
        }
        *x = left.min(right);
        *y = top.min(bottom);
        *w = (right - left).abs().max(2.0);
        *h = (bottom - top).abs().max(2.0);
    };

    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::Spotlight {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::Mask {
            x,
            y,
            width,
            height,
            ..
        } => apply_box(x, y, width, height),
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            let move_start = match handle {
                ResizeHandle::LineStart => true,
                ResizeHandle::LineEnd => false,
                ResizeHandle::TopLeft | ResizeHandle::Left | ResizeHandle::BottomLeft => true,
                ResizeHandle::TopRight | ResizeHandle::Right | ResizeHandle::BottomRight => false,
                ResizeHandle::Top => start.y < end.y,
                ResizeHandle::Bottom => start.y > end.y,
                ResizeHandle::Move | ResizeHandle::None => return,
            };
            if move_start {
                start.x += dx;
                start.y += dy;
            } else {
                end.x += dx;
                end.y += dy;
            }
        }
        AnnotationKind::StepNumber {
            radius, font_size, ..
        } => {
            let delta = (dx + dy) * 0.5;
            let new_r = (*radius + delta).clamp(8.0, 96.0);
            let ratio = new_r / (*radius).max(1.0);
            *radius = new_r;
            *font_size = (*font_size * ratio).clamp(8.0, 96.0);
        }
        AnnotationKind::Text {
            font_size,
            raster_bitmap,
            ..
        } => {
            let next = (*font_size + dy * 0.5).clamp(8.0, 144.0);
            let ratio = next / (*font_size).max(0.01);
            if let Some(bmp) = raster_bitmap
                && (ratio - 1.0).abs() > 0.01
            {
                let new_w = ((bmp.width as f32) * ratio).round().max(1.0) as u32;
                let new_h = ((bmp.height as f32) * ratio).round().max(1.0) as u32;
                if let Ok(image) = RgbaImage::new(bmp.width, bmp.height, bmp.rgba.to_vec())
                    && let Ok(resized) = image.resize_bilinear(new_w, new_h)
                {
                    bmp.width = resized.width();
                    bmp.height = resized.height();
                    bmp.rgba = std::sync::Arc::from(resized.as_bytes());
                }
            }
            *font_size = next;
        }
        AnnotationKind::Highlighter { .. }
        | AnnotationKind::MosaicBrush { .. }
        | AnnotationKind::BlurBrush { .. }
        | AnnotationKind::Pen { .. }
        | AnnotationKind::Eraser { .. } => {
            translate_kind(kind, dx, dy);
        }
    }
}

/// Returns the resize handle under `(px, py)` for a selected annotation.
///
/// # Arguments
/// * `kind` - Annotation primitive.
/// * `px` - Query X in image pixels.
/// * `py` - Query Y in image pixels.
/// * `viewport_scale` - Canvas zoom factor (image pixels per screen point).
///
/// # Returns
/// * `Option<ResizeHandle>` - Hit handle, or `None` when no handle is nearby.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let handle = hit_test_handle(&kind, 20.0, 20.0, 1.0);
/// ```
pub(super) fn hit_test_handle(
    kind: &AnnotationKind,
    px: f32,
    py: f32,
    viewport_scale: f32,
) -> Option<ResizeHandle> {
    let radius = 10.0 / viewport_scale.max(0.01);
    let near = |x: f32, y: f32| (px - x).abs() <= radius && (py - y).abs() <= radius;
    match kind {
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            if near(start.x, start.y) {
                Some(ResizeHandle::LineStart)
            } else if near(end.x, end.y) {
                Some(ResizeHandle::LineEnd)
            } else {
                None
            }
        }
        AnnotationKind::StepNumber { center, radius: r, .. } => {
            for (dx, dy, handle) in [
                (0.0, -*r, ResizeHandle::Top),
                (*r, 0.0, ResizeHandle::Right),
                (0.0, *r, ResizeHandle::Bottom),
                (-*r, 0.0, ResizeHandle::Left),
            ] {
                if near(center.x + dx, center.y + dy) {
                    return Some(handle);
                }
            }
            None
        }
        _ => {
            let (x, y, w, h) = match kind {
                AnnotationKind::Text {
                    x,
                    y,
                    font_size,
                    padding,
                    raster_bitmap,
                    ..
                } => {
                    let w = raster_bitmap
                        .as_ref()
                        .map_or(*font_size, |bmp| bmp.width as f32)
                        + *padding * 2.0;
                    let h = raster_bitmap
                        .as_ref()
                        .map_or(*font_size, |bmp| bmp.height as f32)
                        + *padding * 2.0;
                    (*x, *y, w, h)
                }
                AnnotationKind::Rect {
                    x,
                    y,
                    width,
                    height,
                    ..
                }
                | AnnotationKind::Ellipse {
                    x,
                    y,
                    width,
                    height,
                    ..
                }
                | AnnotationKind::MosaicRect {
                    x,
                    y,
                    width,
                    height,
                    ..
                }
                | AnnotationKind::BlurRect {
                    x,
                    y,
                    width,
                    height,
                    ..
                }
                | AnnotationKind::Spotlight {
                    x,
                    y,
                    width,
                    height,
                    ..
                }
                | AnnotationKind::Mask {
                    x,
                    y,
                    width,
                    height,
                    ..
                } => (*x, *y, *width, *height),
                _ => return None,
            };
            let points = [
                (x, y, ResizeHandle::TopLeft),
                (x + w * 0.5, y, ResizeHandle::Top),
                (x + w, y, ResizeHandle::TopRight),
                (x + w, y + h * 0.5, ResizeHandle::Right),
                (x + w, y + h, ResizeHandle::BottomRight),
                (x + w * 0.5, y + h, ResizeHandle::Bottom),
                (x, y + h, ResizeHandle::BottomLeft),
                (x, y + h * 0.5, ResizeHandle::Left),
            ];
            points
                .into_iter()
                .find(|(hx, hy, _)| near(*hx, *hy))
                .map(|(_, _, handle)| handle)
        }
    }
}

/// Tests whether pixel point `(px, py)` hits a specific [`AnnotationKind`] within `tolerance`.
///
/// # Arguments
/// * `kind` - Annotation primitive to test.
/// * `px` - Query X coordinate.
/// * `py` - Query Y coordinate.
/// * `tol` - Additional hit tolerance in pixels.
///
/// # Returns
/// * `bool` - `true` when the point hits the primitive's stroke, fill, or bounds.
///
/// # Errors / Exceptions
/// * None. Infallible geometry test.
///
/// # Examples
/// ```ignore
/// let hit = hit_test_kind(&item.kind, 20.0, 20.0, 4.0);
/// ```
pub(super) fn hit_test_kind(kind: &AnnotationKind, px: f32, py: f32, tol: f32) -> bool {
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_width,
            fill_color,
            corner_radius,
            ..
        } => {
            let sd = sdf_rounded_rect(px, py, *x, *y, *width, *height, *corner_radius);
            if fill_color.is_some() {
                sd <= *stroke_width * 0.5 + tol
            } else {
                sd.abs() <= *stroke_width * 0.5 + tol
            }
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
            fill_color,
            ..
        } => {
            let rx = (*width * 0.5).max(0.5);
            let ry = (*height * 0.5).max(0.5);
            let cx = *x + rx;
            let cy = *y + ry;
            let nx = (px - cx) / rx;
            let ny = (py - cy) / ry;
            let dist = (nx * nx + ny * ny).sqrt();
            let avg_r = (rx + ry) * 0.5;
            let approx_px_dist = (dist - 1.0) * avg_r;
            if fill_color.is_some() {
                approx_px_dist <= *stroke_width * 0.5 + tol
            } else {
                approx_px_dist.abs() <= *stroke_width * 0.5 + tol
            }
        }
        AnnotationKind::Line {
            start,
            end,
            stroke_width,
            ..
        } => {
            dist_point_to_segment(px, py, start.x, start.y, end.x, end.y)
                <= *stroke_width * 0.5 + tol
        }
        AnnotationKind::Arrow {
            start,
            end,
            stroke_width,
            head_length,
            head_width,
            ..
        } => {
            let shaft = dist_point_to_segment(px, py, start.x, start.y, end.x, end.y)
                <= *stroke_width * 0.5 + tol;
            let head = arrow_head_corners(*start, *end, *head_length, *head_width)
                .is_some_and(|(left, right, _)| sdf_triangle(px, py, *end, left, right) <= tol);
            shaft || head
        }
        AnnotationKind::Highlighter {
            points,
            stroke_width,
            ..
        } => polyline_distance(points, px, py) <= *stroke_width * 0.5 + tol,
        AnnotationKind::Pen {
            points,
            stroke_width,
            ..
        } => polyline_distance(points, px, py) <= *stroke_width * 0.5 + tol,
        AnnotationKind::StepNumber {
            center,
            number,
            radius,
            font_size,
            border_color,
            ..
        } => {
            let (half_w, half_h) =
                step_visual_reach(*number, *radius, *font_size, border_color.is_some());
            px >= center.x - half_w - tol
                && px <= center.x + half_w + tol
                && py >= center.y - half_h - tol
                && py <= center.y + half_h + tol
        }
        AnnotationKind::Text {
            x,
            y,
            text,
            font_size,
            padding,
            raster_bitmap,
            ..
        } => {
            let (tw, th) = if let Some(bmp) = raster_bitmap {
                (bmp.width as f32, bmp.height as f32)
            } else {
                measure_text(text, *font_size)
            };
            let ink = if raster_bitmap.is_some() {
                0.0
            } else {
                glyph_ink_pad(*font_size)
            };
            let bx = *x - *padding - ink;
            let by = *y - *padding - ink;
            let bw = tw + *padding * 2.0 + ink * 2.0;
            let bh = th + *padding * 2.0 + ink * 2.0;
            px >= bx - tol && px <= bx + bw + tol && py >= by - tol && py <= by + bh + tol
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::Mask {
            x,
            y,
            width,
            height,
            ..
        } => {
            px >= *x - tol && px <= *x + *width + tol && py >= *y - tol && py <= *y + *height + tol
        }
        AnnotationKind::Spotlight {
            x,
            y,
            width,
            height,
            ..
        } => {
            let sd = sdf_rounded_rect(px, py, *x, *y, *width, *height, 0.0);
            sd.abs() <= tol
        }
        AnnotationKind::MosaicBrush { points, radius, .. } => {
            polyline_distance(points, px, py) <= *radius + tol
        }
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            ..
        } => polyline_distance(points, px, py) <= *brush_radius + tol,
        AnnotationKind::Eraser {
            points,
            stroke_width,
            ..
        } => polyline_distance(points, px, py) <= *stroke_width * 0.5 + tol,
    }
}

/// Returns the arrowhead base corners and the length actually used along the shaft.
///
/// # Arguments
/// * `start` - Shaft start.
/// * `end` - Arrow tip.
/// * `head_length` - Requested arrowhead length along the shaft.
/// * `head_width` - Arrowhead base width perpendicular to the shaft.
///
/// # Returns
/// * `Option<(Point2D, Point2D, f32)>` - Left corner, right corner, and clamped head length.
///   `None` when the shaft is shorter than `0.001` px.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (left, right, len) = arrow_head_corners(start, end, 18.0, 14.0).unwrap();
/// ```
pub(super) fn arrow_head_corners(
    start: Point2D,
    end: Point2D,
    head_length: f32,
    head_width: f32,
) -> Option<(Point2D, Point2D, f32)> {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        return None;
    }
    let ux = dx / len;
    let uy = dy / len;
    let px_n = -uy;
    let py_n = ux;
    let actual_head_len = head_length.min(len * 0.85);
    let base_x = end.x - ux * actual_head_len;
    let base_y = end.y - uy * actual_head_len;
    let half_hw = head_width * 0.5;
    let left = Point2D::new(base_x + px_n * half_hw, base_y + py_n * half_hw);
    let right = Point2D::new(base_x - px_n * half_hw, base_y - py_n * half_hw);
    Some((left, right, actual_head_len))
}

/// Computes the signed distance from `(px, py)` to triangle `(a, b, c)` (`< 0` inside).
///
/// # Arguments
/// * `px` - Query X coordinate.
/// * `py` - Query Y coordinate.
/// * `a` - First triangle vertex.
/// * `b` - Second triangle vertex.
/// * `c` - Third triangle vertex.
///
/// # Returns
/// * `f32` - Signed distance to the triangle boundary.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let sd = sdf_triangle(10.0, 10.0, a, b, c);
/// ```
pub(super) fn sdf_triangle(px: f32, py: f32, a: Point2D, b: Point2D, c: Point2D) -> f32 {
    let d0 = dist_point_to_segment(px, py, a.x, a.y, b.x, b.y);
    let d1 = dist_point_to_segment(px, py, b.x, b.y, c.x, c.y);
    let d2 = dist_point_to_segment(px, py, c.x, c.y, a.x, a.y);
    let dist = d0.min(d1).min(d2);
    let cross = |u: Point2D, v: Point2D| (px - u.x) * (v.y - u.y) - (py - u.y) * (v.x - u.x);
    let c0 = cross(a, b);
    let c1 = cross(b, c);
    let c2 = cross(c, a);
    let inside = (c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0) || (c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0);
    if inside { -dist } else { dist }
}

/// Computes minimum Euclidean distance from `(px, py)` to a polyline.
///
/// # Arguments
/// * `points` - Ordered polyline vertices.
/// * `px` - Query X coordinate.
/// * `py` - Query Y coordinate.
///
/// # Returns
/// * `f32` - Minimum distance in pixels (`f32::MAX` if `points` is empty).
///
/// # Errors / Exceptions
/// * None. Handles single-point polylines cleanly.
///
/// # Examples
/// ```ignore
/// let d = polyline_distance(&pts, 10.0, 10.0);
/// ```
pub(super) fn polyline_distance(points: &[Point2D], px: f32, py: f32) -> f32 {
    if points.is_empty() {
        return f32::MAX;
    }
    if points.len() == 1 {
        let p = points[0];
        return ((px - p.x).powi(2) + (py - p.y).powi(2)).sqrt();
    }
    let mut best = f32::MAX;
    for pair in points.windows(2) {
        let d = dist_point_to_segment(px, py, pair[0].x, pair[0].y, pair[1].x, pair[1].y);
        if d < best {
            best = d;
        }
    }
    best
}

/// Calls `paint` with each horizontal run of pixel centers within `radius` of `points`.
///
/// Runs are clipped to `[min_x, max_x)` by `[min_y, max_y)`. A pixel near a joint can be
/// reported twice. `paint` receives `(y, start_x, end_x)` with `end_x` exclusive.
///
/// # Arguments
/// * `points` - Stroke vertices. One point is a disc. Two or more form segments.
/// * `radius` - Coverage radius in pixels, compared at pixel centers.
/// * `min_x` - Inclusive left bound.
/// * `min_y` - Inclusive top bound.
/// * `max_x` - Exclusive right bound.
/// * `max_y` - Exclusive bottom bound.
/// * `paint` - Callback invoked for every covered run.
///
/// # Returns
/// * `()` - No pixels are written here.
///
/// # Errors / Exceptions
/// * None. Empty strokes and empty bounds return without calling `paint`.
///
/// # Examples
/// ```ignore
/// for_each_stroke_run(&pts, 8.0, 0, 0, 32, 32, |y, x0, x1| { let _ = (y, x0, x1); });
/// ```
pub(super) fn for_each_stroke_run(
    points: &[Point2D],
    radius: f32,
    min_x: u32,
    min_y: u32,
    max_x: u32,
    max_y: u32,
    mut paint: impl FnMut(u32, u32, u32),
) {
    if points.is_empty() || min_x >= max_x || min_y >= max_y {
        return;
    }
    let seg_count = if points.len() == 1 {
        1
    } else {
        points.len() - 1
    };
    let pad = radius + 1.0;
    for seg in 0..seg_count {
        let (start, end) = if points.len() == 1 {
            (points[0], points[0])
        } else {
            (points[seg], points[seg + 1])
        };
        let x_start = span_start(start.x.min(end.x) - pad, min_x);
        let x_end = span_end(start.x.max(end.x) + pad, max_x);
        let y_start = span_start(start.y.min(end.y) - pad, min_y);
        let y_end = span_end(start.y.max(end.y) + pad, max_y);
        for py in y_start..y_end {
            let fy = py as f32 + 0.5;
            let mut px = x_start;
            while px < x_end {
                if dist_point_to_segment(px as f32 + 0.5, fy, start.x, start.y, end.x, end.y)
                    > radius
                {
                    px += 1;
                    continue;
                }
                let run_start = px;
                px += 1;
                while px < x_end
                    && dist_point_to_segment(px as f32 + 0.5, fy, start.x, start.y, end.x, end.y)
                        <= radius
                {
                    px += 1;
                }
                paint(py, run_start, px);
            }
        }
    }
}

/// Clips `value.floor()` into `min_px..`.
///
/// # Arguments
/// * `value` - Unclipped left or top edge.
/// * `min_px` - Inclusive lower bound.
///
/// # Returns
/// * `u32` - Clipped start pixel.
///
/// # Errors / Exceptions
/// * None. Non-finite values return `min_px`.
///
/// # Examples
/// ```ignore
/// let x = span_start(-2.0, 0);
/// ```
fn span_start(value: f32, min_px: u32) -> u32 {
    let floored = value.floor();
    if !floored.is_finite() {
        return min_px;
    }
    let px = floored as i32;
    if px <= 0 {
        min_px
    } else {
        (px as u32).max(min_px)
    }
}

/// Clips `value.ceil()` into `..max_px`.
///
/// # Arguments
/// * `value` - Unclipped right or bottom edge.
/// * `max_px` - Exclusive upper bound.
///
/// # Returns
/// * `u32` - Clipped end pixel.
///
/// # Errors / Exceptions
/// * None. Non-finite values return `max_px`.
///
/// # Examples
/// ```ignore
/// let x = span_end(40.0, 32);
/// ```
fn span_end(value: f32, max_px: u32) -> u32 {
    let ceiled = value.ceil();
    if !ceiled.is_finite() {
        return max_px;
    }
    let px = ceiled as i32;
    if px <= 0 { 0 } else { (px as u32).min(max_px) }
}

/// Font size used for a step badge label.
///
/// Two or more digits use 82% of `font_size`, and never less than 8.
///
/// # Arguments
/// * `number` - Badge value.
/// * `font_size` - Requested label size in pixels.
///
/// # Returns
/// * `f32` - Size passed to the text rasterizer.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(step_label_font(12, 16.0) < 16.0);
/// ```
pub(super) fn step_label_font(number: u32, font_size: f32) -> f32 {
    if number.to_string().len() >= 2 {
        (font_size * 0.82).max(8.0)
    } else {
        font_size
    }
}

/// Half-width and half-height of a step badge, including the circle and the centered digits.
///
/// # Arguments
/// * `number` - Badge value.
/// * `radius` - Circle radius in pixels.
/// * `font_size` - Requested label size in pixels.
/// * `bordered` - Whether the circle draws the 2px border.
///
/// # Returns
/// * `(f32, f32)` - `(half_width, half_height)` from the badge center.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (half_w, _) = step_visual_reach(10000, 14.0, 16.0, false);
/// assert!(half_w > 14.0);
/// ```
pub(super) fn step_visual_reach(
    number: u32,
    radius: f32,
    font_size: f32,
    bordered: bool,
) -> (f32, f32) {
    let font = step_label_font(number, font_size);
    let (tw, th) = measure_text(&number.to_string(), font);
    let ink = glyph_ink_pad(font);
    let circle = radius + if bordered { 4.0 } else { 2.0 };
    ((tw * 0.5 + ink).max(circle), (th * 0.5 + ink).max(circle))
}
