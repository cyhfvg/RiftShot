//! Dirty-rectangle preview for dragging one annotation without re-rasterizing the whole stack.
//!
//! The underlay is the base image plus every annotation strictly below the dragged item.
//! Each move restores only the damaged rectangle from that underlay, redraws the dragged
//! item, then redraws later items whose pixels intersect the damage.

use super::geometry::arrow_head_corners;
use super::raster::rasterize_kind;
use super::{AnnotationItem, AnnotationKind, Point2D};
use crate::image_buf::RgbaImage;
use crate::text_render::measure_text;

/// Exclusive pixel rectangle of a drag preview update, plus tightly packed RGBA8 pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragPatch {
    /// Left edge in image pixels.
    pub x: i32,
    /// Top edge in image pixels.
    pub y: i32,
    /// Patch width in pixels. `0` means nothing visible changed.
    pub width: u32,
    /// Patch height in pixels. `0` means nothing visible changed.
    pub height: u32,
    /// Row-major RGBA8 bytes, `width * height * 4` long. Empty when either dimension is `0`.
    pub rgba: Vec<u8>,
}

/// Cached underlay and working frame for one in-progress selection drag.
#[derive(Debug, Clone)]
pub(super) struct DragPreview {
    underlay: RgbaImage,
    frame: RgbaImage,
    index: usize,
    id: u64,
    /// Previous damage bounds as `(x0, y0, x1, y1)`, exclusive.
    prev: (i32, i32, i32, i32),
}

/// Builds a drag preview for `id`.
///
/// # Arguments
/// * `base` - Unmodified screenshot.
/// * `items` - Annotations in bottom-to-top order.
/// * `id` - Annotation that will be translated.
///
/// # Returns
/// * `Option<DragPreview>` - `None` when `id` is absent.
///
/// # Errors / Exceptions
/// * None. Missing ids return `None`.
///
/// # Examples
/// ```ignore
/// let preview = begin_preview(session.base_image(), session.items(), id);
/// ```
pub(super) fn begin_preview(
    base: &RgbaImage,
    items: &[AnnotationItem],
    id: u64,
) -> Option<DragPreview> {
    let index = items.iter().position(|item| item.id == id)?;
    let mut underlay = base.clone();
    for item in &items[..index] {
        rasterize_kind(&mut underlay, &item.kind);
    }
    let mut frame = underlay.clone();
    for item in &items[index..] {
        rasterize_kind(&mut frame, &item.kind);
    }
    let prev = damage_bounds(&items[index].kind);
    Some(DragPreview {
        underlay,
        frame,
        index,
        id,
        prev,
    })
}

/// Restores the damaged rectangle and redraws the dragged item plus overlapping items above it.
///
/// Call after the dragged item's geometry has already changed.
///
/// # Arguments
/// * `items` - Current annotations in bottom-to-top order.
/// * `preview` - Preview created by [`begin_preview`] for the same item.
///
/// # Returns
/// * `Option<DragPatch>` - Pixels that differ from the previous frame, or `None` if the preview
///   no longer matches `items`.
///
/// # Errors / Exceptions
/// * None. A stale preview returns `None`.
///
/// # Examples
/// ```ignore
/// let patch = patch_preview(session.items(), preview);
/// ```
pub(super) fn patch_preview(
    items: &[AnnotationItem],
    preview: &mut DragPreview,
) -> Option<DragPatch> {
    if preview.index >= items.len() || items[preview.index].id != preview.id {
        return None;
    }
    let new_bounds = damage_bounds(&items[preview.index].kind);
    let dirty = expand_dirty(items, preview.index, union_bounds(preview.prev, new_bounds));
    let clipped = clip_bounds(
        dirty,
        preview.frame.width() as i32,
        preview.frame.height() as i32,
    );
    copy_rect(&mut preview.frame, &preview.underlay, clipped);
    rasterize_kind(&mut preview.frame, &items[preview.index].kind);
    for item in items.iter().skip(preview.index + 1) {
        if intersects(damage_bounds(&item.kind), clipped) {
            rasterize_kind(&mut preview.frame, &item.kind);
        }
    }
    preview.prev = new_bounds;
    Some(extract_patch(&preview.frame, clipped))
}

/// Pixel damage of one annotation, padded for stroke, blur sampling, and antialiasing.
fn damage_bounds(kind: &AnnotationKind) -> (i32, i32, i32, i32) {
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_width,
            ..
        }
        | AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
            ..
        } => pad_box(*x, *y, *width, *height, stroke_width * 0.5 + 3.0),
        AnnotationKind::Line {
            start,
            end,
            stroke_width,
            ..
        } => bounds_of_points([*start, *end], stroke_width * 0.5 + 3.0),
        AnnotationKind::Arrow {
            start,
            end,
            stroke_width,
            head_length,
            head_width,
            ..
        } => {
            let mut pts = vec![*start, *end];
            if let Some((left, right, _)) =
                arrow_head_corners(*start, *end, *head_length, *head_width)
            {
                pts.push(left);
                pts.push(right);
            }
            bounds_of_points(pts, stroke_width * 0.5 + head_width * 0.5 + 3.0)
        }
        AnnotationKind::Highlighter {
            points,
            stroke_width,
            ..
        } => bounds_of_points(points.iter().copied(), stroke_width * 0.5 + 3.0),
        AnnotationKind::StepNumber { center, radius, .. } => pad_box(
            center.x - radius,
            center.y - radius,
            radius * 2.0,
            radius * 2.0,
            3.0,
        ),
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
            pad_box(
                x - padding,
                y - padding,
                tw + padding * 2.0,
                th + padding * 2.0,
                3.0,
            )
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            block_size,
        } => pad_box(*x, *y, *width, *height, *block_size as f32 + 1.0),
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => bounds_of_points(points.iter().copied(), radius + *block_size as f32 + 2.0),
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => pad_box(*x, *y, *width, *height, *radius as f32 + 2.0),
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => bounds_of_points(
            points.iter().copied(),
            brush_radius + *blur_radius as f32 + 2.0,
        ),
    }
}

/// Grows `dirty` until it covers every later annotation that intersects it.
fn expand_dirty(
    items: &[AnnotationItem],
    index: usize,
    mut dirty: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    for _ in 0..=items.len() {
        let mut grew = false;
        for item in items.iter().skip(index + 1) {
            let bounds = damage_bounds(&item.kind);
            if intersects(bounds, dirty) && !contains(dirty, bounds) {
                dirty = union_bounds(dirty, bounds);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    dirty
}

fn pad_box(x: f32, y: f32, width: f32, height: f32, pad: f32) -> (i32, i32, i32, i32) {
    bounds_of_points(
        [Point2D::new(x, y), Point2D::new(x + width, y + height)],
        pad,
    )
}

fn bounds_of_points(pts: impl IntoIterator<Item = Point2D>, pad: f32) -> (i32, i32, i32, i32) {
    let mut min_x = f32::MAX;
    let mut min_y = f32::MAX;
    let mut max_x = f32::MIN;
    let mut max_y = f32::MIN;
    let mut any = false;
    for p in pts {
        if !p.x.is_finite() || !p.y.is_finite() {
            continue;
        }
        any = true;
        min_x = min_x.min(p.x);
        min_y = min_y.min(p.y);
        max_x = max_x.max(p.x);
        max_y = max_y.max(p.y);
    }
    if !any {
        return (0, 0, 0, 0);
    }
    (
        quantize(min_x - pad, true),
        quantize(min_y - pad, true),
        quantize(max_x + pad, false),
        quantize(max_y + pad, false),
    )
}

fn quantize(v: f32, floor: bool) -> i32 {
    let clamped = v.clamp(-1_000_000.0, 1_000_000.0);
    if floor {
        clamped.floor() as i32
    } else {
        clamped.ceil() as i32
    }
}

fn union_bounds(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> (i32, i32, i32, i32) {
    if a.2 <= a.0 || a.3 <= a.1 {
        return b;
    }
    if b.2 <= b.0 || b.3 <= b.1 {
        return a;
    }
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

fn intersects(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

fn contains(outer: (i32, i32, i32, i32), inner: (i32, i32, i32, i32)) -> bool {
    inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3
}

fn clip_bounds(bounds: (i32, i32, i32, i32), width: i32, height: i32) -> (i32, i32, i32, i32) {
    let x0 = bounds.0.clamp(0, width);
    let y0 = bounds.1.clamp(0, height);
    let x1 = bounds.2.clamp(x0, width);
    let y1 = bounds.3.clamp(y0, height);
    (x0, y0, x1, y1)
}

fn copy_rect(dst: &mut RgbaImage, src: &RgbaImage, rect: (i32, i32, i32, i32)) {
    let (x0, y0, x1, y1) = rect;
    if x1 <= x0 || y1 <= y0 {
        return;
    }
    let row_bytes = (x1 - x0) as usize * 4;
    let stride = dst.width() as usize * 4;
    let src_bytes = src.as_bytes();
    let dst_bytes = dst.as_bytes_mut();
    for y in y0..y1 {
        let start = y as usize * stride + x0 as usize * 4;
        let end = start + row_bytes;
        dst_bytes[start..end].copy_from_slice(&src_bytes[start..end]);
    }
}

fn extract_patch(frame: &RgbaImage, rect: (i32, i32, i32, i32)) -> DragPatch {
    let (x0, y0, x1, y1) = rect;
    if x1 <= x0 || y1 <= y0 {
        return DragPatch {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
    }
    let width = (x1 - x0) as u32;
    let height = (y1 - y0) as u32;
    let row_bytes = width as usize * 4;
    let stride = frame.width() as usize * 4;
    let src = frame.as_bytes();
    let mut rgba = vec![0_u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let start = (y0 as usize + row) * stride + x0 as usize * 4;
        let dst = row * row_bytes;
        rgba[dst..dst + row_bytes].copy_from_slice(&src[start..start + row_bytes]);
    }
    DragPatch {
        x: x0,
        y: y0,
        width,
        height,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::AnnotationSession;
    use crate::image_buf::RgbaColor;

    fn paint_patch(dst: &mut RgbaImage, patch: &DragPatch) {
        if patch.width == 0 || patch.height == 0 {
            return;
        }
        let row_bytes = patch.width as usize * 4;
        let stride = dst.width() as usize * 4;
        let bytes = dst.as_bytes_mut();
        for row in 0..patch.height as usize {
            let src = row * row_bytes;
            let dst_at = (patch.y as usize + row) * stride + patch.x as usize * 4;
            bytes[dst_at..dst_at + row_bytes].copy_from_slice(&patch.rgba[src..src + row_bytes]);
        }
    }

    #[test]
    fn drag_patch_matches_full_composite() {
        let mut session = AnnotationSession::new(
            RgbaImage::filled(100, 80, RgbaColor::rgb(240, 240, 240)).unwrap(),
            8,
        );
        session
            .add_item(AnnotationKind::BlurRect {
                x: 2.0,
                y: 2.0,
                width: 40.0,
                height: 30.0,
                radius: 4,
            })
            .unwrap();
        let moving = session
            .add_item(AnnotationKind::Rect {
                x: 18.0,
                y: 16.0,
                width: 24.0,
                height: 20.0,
                stroke_color: RgbaColor::rgb(220, 40, 40),
                stroke_width: 3.0,
                fill_color: Some(RgbaColor::new(220, 40, 40, 90)),
                corner_radius: 2.0,
            })
            .unwrap();
        session
            .add_item(AnnotationKind::Rect {
                x: 36.0,
                y: 14.0,
                width: 22.0,
                height: 18.0,
                stroke_color: RgbaColor::rgb(20, 90, 220),
                stroke_width: 2.0,
                fill_color: None,
                corner_radius: 0.0,
            })
            .unwrap();
        session
            .add_item(AnnotationKind::Arrow {
                start: Point2D::new(70.0, 50.0),
                end: Point2D::new(92.0, 68.0),
                color: RgbaColor::rgb(20, 140, 60),
                stroke_width: 3.0,
                head_length: 12.0,
                head_width: 10.0,
            })
            .unwrap();

        assert!(session.begin_drag_preview(moving));
        let mut accum = session.render_composited();
        session.move_item(moving, 15.0, 8.0).unwrap();
        paint_patch(&mut accum, &session.patch_drag_preview().unwrap());
        session.move_item(moving, 4.0, -3.0).unwrap();
        paint_patch(&mut accum, &session.patch_drag_preview().unwrap());
        assert_eq!(accum.as_bytes(), session.render_composited().as_bytes());
        session.end_drag_preview();
        assert!(session.patch_drag_preview().is_none());
    }
}
