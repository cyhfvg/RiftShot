//! Resize-handle hit-testing and primitive hit-testing math for annotations.

use crate::capture_math::ResizeHandle;
use crate::text_render::{dist_point_to_segment, glyph_ink_pad, measure_text};

use super::AnnotationKind;
use super::geometry::{arrow_head_corners, polyline_distance, sdf_triangle, step_visual_reach};
use super::raster::sdf_rounded_rect;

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
        AnnotationKind::StepNumber {
            center, radius: r, ..
        } => {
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
        AnnotationKind::Callout {
            x,
            y,
            text,
            font_size,
            padding,
            tail_tip,
            raster_bitmap,
            ..
        } => {
            if near(tail_tip.x, tail_tip.y) {
                return Some(ResizeHandle::LineStart);
            }
            let (tw, th) = if let Some(bmp) = raster_bitmap {
                (bmp.width as f32, bmp.height as f32)
            } else {
                crate::text_render::measure_text(text, *font_size)
            };
            let bx = *x - *padding;
            let by = *y - *padding;
            let bw = tw + *padding * 2.0;
            let bh = th + *padding * 2.0;
            let points = [
                (bx, by, ResizeHandle::TopLeft),
                (bx + bw * 0.5, by, ResizeHandle::Top),
                (bx + bw, by, ResizeHandle::TopRight),
                (bx + bw, by + bh * 0.5, ResizeHandle::Right),
                (bx + bw, by + bh, ResizeHandle::BottomRight),
                (bx + bw * 0.5, by + bh, ResizeHandle::Bottom),
                (bx, by + bh, ResizeHandle::BottomLeft),
                (bx, by + bh * 0.5, ResizeHandle::Left),
            ];
            points
                .into_iter()
                .find(|(hx, hy, _)| near(*hx, *hy))
                .map(|(_, _, h)| h)
        }
        _ => {
            let (x, y, w, h) = match kind {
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
                        crate::text_render::measure_text(text, *font_size)
                    };
                    (
                        *x - *padding,
                        *y - *padding,
                        tw + *padding * 2.0,
                        th + *padding * 2.0,
                    )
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
        AnnotationKind::Callout {
            x,
            y,
            text,
            font_size,
            padding,
            corner_radius,
            raster_bitmap,
            tail_tip,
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
            let in_box =
                px >= bx - tol && px <= bx + bw + tol && py >= by - tol && py <= by + bh + tol;
            let near_tail = if let Some((b0, b1)) = super::callout::compute_callout_tail_base(
                (bx, by, bw, bh),
                *corner_radius,
                *tail_tip,
                14.0,
            ) {
                let d1 = (px - b1.x) * (b0.y - b1.y) - (b0.x - b1.x) * (py - b1.y);
                let d2 = (px - tail_tip.x) * (b1.y - tail_tip.y)
                    - (b1.x - tail_tip.x) * (py - tail_tip.y);
                let d3 = (px - b0.x) * (tail_tip.y - b0.y) - (tail_tip.x - b0.x) * (py - b0.y);
                let has_neg = (d1 < 0.0) || (d2 < 0.0) || (d3 < 0.0);
                let has_pos = (d1 > 0.0) || (d2 > 0.0) || (d3 > 0.0);
                let in_tri = !(has_neg && has_pos);
                in_tri || polyline_distance(&[b0, *tail_tip, b1, b0], px, py) <= tol
            } else {
                polyline_distance(&[*tail_tip, *tail_tip], px, py) <= tol + 6.0
            };
            in_box || near_tail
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
