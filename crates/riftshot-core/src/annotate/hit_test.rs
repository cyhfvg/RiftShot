//! Resize-handle hit-testing and primitive hit-testing math for annotations.

use crate::capture_math::ResizeHandle;
use crate::text_render::{dist_point_to_segment, glyph_ink_pad, measure_text};

use super::AnnotationKind;
use super::geometry::{arrow_head_corners, polyline_distance, sdf_triangle, step_visual_reach};
use super::raster::sdf_rounded_rect;
use super::session_style::{ResizeHandlePoint, callout_bubble_outline, outline_for_kind};
use super::{Point2D, SelectionOutline};

/// Returns the resize handles that should be drawn for `kind`.
///
/// Box annotations place eight handles on the dashed selection outline. Lines and arrows expose
/// their endpoints. Callouts add a tail-tip handle. Freehand brushes have no resize handles.
///
/// # Arguments
/// * `kind` - Annotation primitive.
///
/// # Returns
/// * `Vec<ResizeHandlePoint>` - Handle centers in image pixels. Empty when the annotation can only move.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let handles = resize_handle_points(&kind);
/// ```
pub(super) fn resize_handle_points(kind: &AnnotationKind) -> Vec<ResizeHandlePoint> {
    match kind {
        AnnotationKind::Highlighter { .. }
        | AnnotationKind::Pen { .. }
        | AnnotationKind::Eraser { .. }
        | AnnotationKind::MosaicBrush { .. }
        | AnnotationKind::BlurBrush { .. } => Vec::new(),
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            vec![
                ResizeHandlePoint {
                    handle: ResizeHandle::LineStart,
                    point: *start,
                },
                ResizeHandlePoint {
                    handle: ResizeHandle::LineEnd,
                    point: *end,
                },
            ]
        }
        AnnotationKind::Callout { tail_tip, .. } => {
            let mut handles = vec![ResizeHandlePoint {
                handle: ResizeHandle::LineStart,
                point: *tail_tip,
            }];
            handles.extend(box_handle_points(callout_bubble_outline(kind)));
            handles
        }
        _ => box_handle_points(outline_for_kind(kind)),
    }
}

/// Builds the eight corner and edge handles for a rectangular selection outline.
///
/// # Arguments
/// * `outline` - Selection outline. Line outlines yield an empty list.
///
/// # Returns
/// * `Vec<ResizeHandlePoint>` - Eight handles for a rect outline.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let handles = box_handle_points(outline);
/// ```
fn box_handle_points(outline: SelectionOutline) -> Vec<ResizeHandlePoint> {
    let SelectionOutline::Rect { x, y, w, h } = outline else {
        return Vec::new();
    };
    let left = x as f32;
    let top = y as f32;
    let right = left + w.max(0) as f32;
    let bottom = top + h.max(0) as f32;
    let mid_x = (left + right) * 0.5;
    let mid_y = (top + bottom) * 0.5;
    [
        (ResizeHandle::TopLeft, left, top),
        (ResizeHandle::Top, mid_x, top),
        (ResizeHandle::TopRight, right, top),
        (ResizeHandle::Right, right, mid_y),
        (ResizeHandle::BottomRight, right, bottom),
        (ResizeHandle::Bottom, mid_x, bottom),
        (ResizeHandle::BottomLeft, left, bottom),
        (ResizeHandle::Left, left, mid_y),
    ]
    .into_iter()
    .map(|(handle, hx, hy)| ResizeHandlePoint {
        handle,
        point: Point2D::new(hx, hy),
    })
    .collect()
}

/// Returns the nearest resize handle under `(px, py)` for a selected annotation.
///
/// When several handle squares contain the point, the closest center wins so a
/// small selection does not start an earlier handle's resize.
///
/// # Arguments
/// * `kind` - Annotation primitive.
/// * `px` - Query X in image pixels.
/// * `py` - Query Y in image pixels.
/// * `viewport_scale` - Canvas zoom factor (image pixels per screen point).
///
/// # Returns
/// * `Option<ResizeHandle>` - Nearest hit handle, or `None` when no handle is nearby.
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
    let mut best: Option<(ResizeHandle, f32)> = None;
    for handle in resize_handle_points(kind) {
        let dx = (px - handle.point.x).abs();
        let dy = (py - handle.point.y).abs();
        if dx > radius || dy > radius {
            continue;
        }
        let dist_sq = dx * dx + dy * dy;
        if best.is_none_or(|(_, best_dist)| dist_sq < best_dist) {
            best = Some((handle.handle, dist_sq));
        }
    }
    best.map(|(handle, _)| handle)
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
            corner_radius,
            ..
        } => {
            let sd = sdf_rounded_rect(px, py, *x, *y, *width, *height, *corner_radius);
            // Hollow rectangles still select from the interior so a click inside the dashed box hits the shape.
            sd <= *stroke_width * 0.5 + tol
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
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
            approx_px_dist <= *stroke_width * 0.5 + tol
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

/// Returns whether `(px, py)` hits only the empty interior of a hollow rectangle or ellipse.
///
/// Stroke hits are excluded so a later frame does not hide a more specific annotation drawn inside it.
///
/// # Arguments
/// * `kind` - Annotation primitive.
/// * `px` - Query X in image pixels.
/// * `py` - Query Y in image pixels.
/// * `tol` - Extra hit tolerance in pixels.
///
/// # Returns
/// * `bool` - `true` when the point is inside the hollow shape and not on its stroke.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let interior = hollow_interior_only(&kind, 40.0, 30.0, 4.0);
/// ```
pub(super) fn hollow_interior_only(kind: &AnnotationKind, px: f32, py: f32, tol: f32) -> bool {
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_width,
            fill_color: None,
            corner_radius,
            ..
        } => {
            let sd = sdf_rounded_rect(px, py, *x, *y, *width, *height, *corner_radius);
            sd < -(*stroke_width * 0.5 + tol)
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
            fill_color: None,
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
            approx_px_dist < -(*stroke_width * 0.5 + tol)
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::{AnnotationKind, AnnotationSession, LineStyle, SelectionOutline};
    use crate::capture_math::ResizeHandle;
    use crate::image_buf::{RgbaColor, RgbaImage};

    #[test]
    fn resize_handles_sit_on_the_painted_selection_outline() {
        let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let rect_id = session
            .add_item(AnnotationKind::Rect {
                x: 10.0,
                y: 10.0,
                width: 30.0,
                height: 20.0,
                stroke_color: RgbaColor::black(),
                stroke_width: 3.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            })
            .expect("rect");
        let outline = session.selection_outline(rect_id).expect("outline");
        let handles = session.resize_handles(rect_id).expect("handles");
        assert_eq!(handles.len(), 8);
        let SelectionOutline::Rect { x, y, .. } = outline else {
            panic!("rect outline");
        };
        let top_left = handles
            .iter()
            .find(|handle| handle.handle == ResizeHandle::TopLeft)
            .expect("top-left");
        assert_eq!(top_left.point.x, x as f32);
        assert_eq!(top_left.point.y, y as f32);
        assert_eq!(
            session.hit_test_handle(rect_id, x as f32, y as f32, 1.0),
            Some(ResizeHandle::TopLeft)
        );

        let small_id = session
            .add_item(AnnotationKind::Rect {
                x: 40.0,
                y: 40.0,
                width: 8.0,
                height: 8.0,
                stroke_color: RgbaColor::black(),
                stroke_width: 2.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            })
            .expect("small rect");
        let small_handles = session.resize_handles(small_id).expect("small handles");
        let top = small_handles
            .iter()
            .find(|handle| handle.handle == ResizeHandle::Top)
            .expect("top");
        let top_left = small_handles
            .iter()
            .find(|handle| handle.handle == ResizeHandle::TopLeft)
            .expect("small top-left");
        let gap = (top.point.x - top_left.point.x).hypot(top.point.y - top_left.point.y);
        assert!(
            gap < 10.0,
            "small outline must place neighboring handles inside one 10px hit square, gap {gap}"
        );
        assert_eq!(
            session.hit_test_handle(small_id, top.point.x, top.point.y, 1.0),
            Some(ResizeHandle::Top),
            "a point on the top handle must not start the earlier top-left resize"
        );

        let brush_id = session
            .add_item(AnnotationKind::Pen {
                points: vec![Point2D::new(60.0, 20.0), Point2D::new(80.0, 40.0)],
                color: RgbaColor::black(),
                stroke_width: 3.0,
            })
            .expect("pen");
        assert!(
            session
                .resize_handles(brush_id)
                .expect("brush handles")
                .is_empty(),
            "freehand strokes are move-only"
        );

        let callout_id = session
            .add_item(AnnotationKind::Callout {
                x: 20.0,
                y: 40.0,
                text: "Hi".to_string(),
                font_family: None,
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: None,
                padding: 6.0,
                corner_radius: 8.0,
                style: crate::annotate::TextBoxStyle::TransparentHalo,
                tail_tip: Point2D::new(8.0, 70.0),
                raster_bitmap: None,
            })
            .expect("callout");
        assert_eq!(
            session
                .resize_handles(callout_id)
                .expect("callout handles")
                .len(),
            9
        );
        assert_eq!(
            session.hit_test_handle(callout_id, 8.0, 70.0, 1.0),
            Some(ResizeHandle::LineStart)
        );
        let outline = session
            .selection_outline(callout_id)
            .expect("callout outline");
        match outline {
            SelectionOutline::Rect { x, y, w, h } => {
                assert!(
                    (x as f32) <= 8.0 && (y as f32) <= 70.0,
                    "tail tip must sit inside the callout outline, got {x},{y} {w}x{h}"
                );
                assert!(
                    (x + w) as f32 >= 8.0 && (y + h) as f32 >= 70.0,
                    "tail tip must sit inside the callout outline, got {x},{y} {w}x{h}"
                );
            }
            other => panic!("expected rect outline, got {other:?}"),
        }
        let bubble_tl = session
            .resize_handles(callout_id)
            .expect("handles")
            .into_iter()
            .find(|h| h.handle == ResizeHandle::TopLeft)
            .expect("bubble top-left");
        assert!(
            bubble_tl.point.y < 70.0,
            "bubble handles stay on the bubble above the tail tip"
        );
        match outline {
            SelectionOutline::Rect { y, h, .. } => {
                assert!(
                    (y + h) as f32 > bubble_tl.point.y + 8.0,
                    "union outline extends past the bubble to cover the tail"
                );
            }
            other => panic!("expected rect outline, got {other:?}"),
        }
    }

    #[test]
    fn resizing_step_badge_above_96_does_not_snap_down() {
        let base = RgbaImage::filled(240, 240, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let id = session
            .add_item(AnnotationKind::StepNumber {
                center: Point2D::new(120.0, 120.0),
                number: 1,
                radius: 129.6,
                fill_color: RgbaColor::black(),
                text_color: RgbaColor::white(),
                border_color: Some(RgbaColor::white()),
                font_size: 180.0,
            })
            .expect("step");
        session
            .resize_item(id, ResizeHandle::BottomRight, 4.0, 4.0)
            .expect("resize");
        match &session.items()[0].kind {
            AnnotationKind::StepNumber {
                radius, font_size, ..
            } => {
                assert!(
                    *radius > 129.6,
                    "enlarging a 129.6px badge must not clamp it down to 96, got {radius}"
                );
                assert!(
                    *font_size > 180.0,
                    "enlarging a 180px badge label must not clamp it down to 96, got {font_size}"
                );
            }
            other => panic!("expected step number, got {other:?}"),
        }
    }
}
