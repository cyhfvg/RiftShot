//! Shared composite frame. Edits repaint one damaged rectangle from the base image.
//!
//! Callers pass the rectangle that changed. The frame grows that damage until it
//! covers every annotation that touches it, copies those pixels from the base image,
//! then draws only the annotations that intersect the rectangle.

use super::geometry::{arrow_head_corners, step_visual_reach};
use super::raster::{rasterize_items, rasterize_kind};
use super::{AnnotationItem, AnnotationKind, Point2D};
use crate::image_buf::RgbaImage;
use crate::text_render::{glyph_ink_pad, measure_text};

/// Last composited frame for one editing session.
#[derive(Debug, Clone)]
pub(super) struct CompositeFrame {
    frame: RgbaImage,
}

impl CompositeFrame {
    /// Starts a frame as a copy of the unmodified screenshot.
    ///
    /// # Arguments
    /// * `base` - Unmodified screenshot.
    ///
    /// # Returns
    /// * [`CompositeFrame`] - Frame with no annotations painted.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let frame = CompositeFrame::new(base);
    /// ```
    pub(super) fn new(base: &RgbaImage) -> Self {
        Self {
            frame: base.clone(),
        }
    }

    /// Borrows the current composited pixels.
    ///
    /// # Arguments
    /// * `&self` - Frame reference.
    ///
    /// # Returns
    /// * `&RgbaImage` - Current composite.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let pixels = frame.image();
    /// ```
    pub(super) fn image(&self) -> &RgbaImage {
        &self.frame
    }
}

/// Repaints every annotation onto a fresh copy of `base`.
///
/// # Arguments
/// * `frame` - Destination composite.
/// * `base` - Unmodified screenshot.
/// * `items` - Annotations in bottom-to-top order.
///
/// # Returns
/// * `()` - Replaces `frame` pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// rebuild(frame, base, items);
/// ```
pub(super) fn rebuild(frame: &mut CompositeFrame, base: &RgbaImage, items: &[AnnotationItem]) {
    frame.frame = base.clone();
    rasterize_items(&mut frame.frame, base, items);
}

/// Restores `dirty` from `base` and redraws annotations that touch the grown rectangle.
///
/// # Arguments
/// * `frame` - Destination composite. Same dimensions as `base`.
/// * `base` - Unmodified screenshot.
/// * `items` - Annotations in bottom-to-top order.
/// * `dirty` - Damaged rectangle as `(x0, y0, x1, y1)`, exclusive.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Clipped rectangle that was rewritten. Empty when nothing changed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let changed = patch_frame(frame, base, items, bounds);
/// ```
pub(super) fn patch_frame(
    frame: &mut CompositeFrame,
    base: &RgbaImage,
    items: &[AnnotationItem],
    dirty: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    if dirty.2 <= dirty.0 || dirty.3 <= dirty.1 {
        return (0, 0, 0, 0);
    }
    let cw = frame.frame.width() as i32;
    let ch = frame.frame.height() as i32;
    let grown = expand_damage(items, dirty, cw, ch);
    let clipped = clip_bounds(grown, cw, ch);
    copy_rect(&mut frame.frame, base, clipped);
    if items
        .iter()
        .any(|item| matches!(item.kind, AnnotationKind::Spotlight { .. }))
    {
        rasterize_items(&mut frame.frame, base, items);
        return clipped;
    }
    for item in items {
        if intersects(damage_bounds(&item.kind, cw, ch), clipped) {
            rasterize_kind(&mut frame.frame, base, &item.kind);
        }
    }
    clipped
}

/// Returns the canvas repaint damage rectangle `(x0, y0, x1, y1)` of `kind`.
///
/// Unlike [`annotation_bounds`], a [`AnnotationKind::Spotlight`] damages the full canvas
/// `(0, 0, canvas_w, canvas_h)` because its dark veil covers everything outside its focus box.
///
/// # Arguments
/// * `kind` - Annotation primitive.
/// * `canvas_w` - Canvas width in pixels.
/// * `canvas_h` - Canvas height in pixels.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Exclusive pixel damage bounds.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let dmg = damage_bounds(&item.kind, 800, 600);
/// ```
pub(super) fn damage_bounds(
    kind: &AnnotationKind,
    canvas_w: i32,
    canvas_h: i32,
) -> (i32, i32, i32, i32) {
    if matches!(kind, AnnotationKind::Spotlight { .. }) {
        (0, 0, canvas_w, canvas_h)
    } else {
        annotation_bounds(kind)
    }
}

/// Pixel damage of one annotation, padded for stroke, blur sampling, and antialiasing.
///
/// # Arguments
/// * `kind` - Annotation to measure.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Exclusive rectangle. Empty when the shape has no finite points.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let bounds = annotation_bounds(&item.kind);
/// ```
pub fn annotation_bounds(kind: &AnnotationKind) -> (i32, i32, i32, i32) {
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
            let pad = stroke_width * 0.5 + head_width * 0.5 + 3.0;
            if let Some((left, right, _)) =
                arrow_head_corners(*start, *end, *head_length, *head_width)
            {
                bounds_of_points([*start, *end, left, right], pad)
            } else {
                bounds_of_points([*start, *end], pad)
            }
        }
        AnnotationKind::Highlighter {
            points,
            stroke_width,
            ..
        } => bounds_of_points(points.iter().copied(), stroke_width * 0.5 + 3.0),
        AnnotationKind::Pen {
            points,
            stroke_width,
            ..
        } => bounds_of_points(points.iter().copied(), stroke_width * 0.5 + 3.0),
        AnnotationKind::Eraser {
            points,
            stroke_width,
            ..
        } => bounds_of_points(points.iter().copied(), stroke_width * 0.5 + 3.0),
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
            pad_box(
                center.x - half_w,
                center.y - half_h,
                half_w * 2.0,
                half_h * 2.0,
                0.0,
            )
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
                3.0
            } else {
                glyph_ink_pad(*font_size)
            };
            pad_box(
                x - padding,
                y - padding,
                tw + padding * 2.0,
                th + padding * 2.0,
                ink,
            )
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            block_size,
        } => pad_box(
            *x,
            *y,
            *width,
            *height,
            super::raster::effective_mosaic_block(*block_size) as f32 + 1.0,
        ),
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => bounds_of_points(
            points.iter().copied(),
            radius + super::raster::effective_mosaic_block(*block_size) as f32 + 2.0,
        ),
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => pad_box(
            *x,
            *y,
            *width,
            *height,
            super::raster::effective_blur_radius(*radius) as f32 + 2.0,
        ),
        AnnotationKind::Spotlight {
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
        } => pad_box(*x, *y, *width, *height, 3.0),
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => bounds_of_points(
            points.iter().copied(),
            brush_radius + super::raster::effective_blur_radius(*blur_radius) as f32 + 2.0,
        ),
        AnnotationKind::Callout {
            x,
            y,
            text,
            font_size,
            padding,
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
                3.0
            } else {
                glyph_ink_pad(*font_size)
            };
            let (x0, y0, x1, y1) = pad_box(
                x - padding,
                y - padding,
                tw + padding * 2.0,
                th + padding * 2.0,
                ink,
            );
            union_bounds(
                (x0, y0, x1, y1),
                bounds_of_points([*tail_tip, *tail_tip], 3.0),
            )
        }
    }
}
/// Unions two exclusive rectangles. An empty rectangle yields the other one.
///
/// # Arguments
/// * `a` - First rectangle.
/// * `b` - Second rectangle.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Smallest rectangle covering both.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let both = union_bounds(old_bounds, new_bounds);
/// ```
pub(super) fn union_bounds(
    a: (i32, i32, i32, i32),
    b: (i32, i32, i32, i32),
) -> (i32, i32, i32, i32) {
    if a.2 <= a.0 || a.3 <= a.1 {
        return b;
    }
    if b.2 <= b.0 || b.3 <= b.1 {
        return a;
    }
    (a.0.min(b.0), a.1.min(b.1), a.2.max(b.2), a.3.max(b.3))
}

/// Expands `dirty` transitively until every overlapping annotation's damage box is enclosed.
///
/// # Arguments
/// * `items` - Active annotations in bottom-to-top Z-order.
/// * `dirty` - Initial exclusive damage rectangle `(x0, y0, x1, y1)`.
/// * `canvas_w` - Canvas width in pixels.
/// * `canvas_h` - Canvas height in pixels.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Expanded exclusive damage rectangle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let grown = expand_damage(items, dirty, 800, 600);
/// ```
fn expand_damage(
    items: &[AnnotationItem],
    mut dirty: (i32, i32, i32, i32),
    canvas_w: i32,
    canvas_h: i32,
) -> (i32, i32, i32, i32) {
    // A spotlight veil covers the whole canvas outside its focus region, so any
    // edit that touches a spotlight must repaint the entire frame.
    if items
        .iter()
        .any(|item| matches!(item.kind, AnnotationKind::Spotlight { .. }))
    {
        return (0, 0, canvas_w, canvas_h);
    }
    let bounds: Vec<(i32, i32, i32, i32)> = items
        .iter()
        .map(|item| damage_bounds(&item.kind, canvas_w, canvas_h))
        .collect();
    for _ in 0..=bounds.len() {
        let mut grew = false;
        for item_bounds in &bounds {
            if intersects(*item_bounds, dirty) && !contains(dirty, *item_bounds) {
                dirty = union_bounds(dirty, *item_bounds);
                grew = true;
            }
        }
        if !grew {
            break;
        }
    }
    dirty
}

/// Computes an integer exclusive bounding box `(x0, y0, x1, y1)` around `(x, y, width, height)` inflated by `pad`.
///
/// # Arguments
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `width` - Rectangle width.
/// * `height` - Rectangle height.
/// * `pad` - Outward padding in pixels.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Quantized exclusive pixel rectangle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = pad_box(10.0, 20.0, 40.0, 30.0, 2.0);
/// ```
fn pad_box(x: f32, y: f32, width: f32, height: f32, pad: f32) -> (i32, i32, i32, i32) {
    bounds_of_points(
        [Point2D::new(x, y), Point2D::new(x + width, y + height)],
        pad,
    )
}

/// Computes the quantized exclusive bounding box enclosing all finite `pts` inflated by `pad`.
///
/// # Arguments
/// * `pts` - Iterator of 2D coordinates.
/// * `pad` - Outward padding in pixels.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Exclusive pixel bounds, or `(0, 0, 0, 0)` when no finite point exists.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = bounds_of_points([Point2D::new(1.0, 2.0)], 3.0);
/// ```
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

/// Clamps `v` into `[-1_000_000.0, 1_000_000.0]` and rounds toward `-inf` (`floor = true`) or `+inf` (`floor = false`).
///
/// # Arguments
/// * `v` - Coordinate value in pixels.
/// * `floor` - `true` for lower edge (`floor`), `false` for exclusive upper edge (`ceil`).
///
/// # Returns
/// * `i32` - Quantized integer coordinate.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(quantize(4.2, true), 4);
/// assert_eq!(quantize(4.2, false), 5);
/// ```
fn quantize(v: f32, floor: bool) -> i32 {
    let clamped = v.clamp(-1_000_000.0, 1_000_000.0);
    if floor {
        clamped.floor() as i32
    } else {
        clamped.ceil() as i32
    }
}

/// Returns `true` when two exclusive rectangles `(x0, y0, x1, y1)` have a non-empty intersection.
///
/// # Arguments
/// * `a` - First exclusive rectangle.
/// * `b` - Second exclusive rectangle.
///
/// # Returns
/// * `bool` - `true` if `a` and `b` overlap by at least 1 pixel.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(intersects((0, 0, 10, 10), (5, 5, 15, 15)));
/// ```
pub(super) fn intersects(a: (i32, i32, i32, i32), b: (i32, i32, i32, i32)) -> bool {
    a.0 < b.2 && b.0 < a.2 && a.1 < b.3 && b.1 < a.3
}

/// Returns `true` when `outer` completely encloses `inner`.
///
/// # Arguments
/// * `outer` - Candidate enclosing exclusive rectangle.
/// * `inner` - Candidate enclosed exclusive rectangle.
///
/// # Returns
/// * `bool` - `true` when `inner` lies wholly inside `outer`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(contains((0, 0, 20, 20), (2, 2, 10, 10)));
/// ```
fn contains(outer: (i32, i32, i32, i32), inner: (i32, i32, i32, i32)) -> bool {
    inner.0 >= outer.0 && inner.1 >= outer.1 && inner.2 <= outer.2 && inner.3 <= outer.3
}

/// Clips an exclusive rectangle `bounds` to `[0..width, 0..height]`.
///
/// # Arguments
/// * `bounds` - Unclipped exclusive rectangle `(x0, y0, x1, y1)`.
/// * `width` - Canvas width in pixels.
/// * `height` - Canvas height in pixels.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - Clipped exclusive rectangle with `x0 <= x1` and `y0 <= y1`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(clip_bounds((-5, -5, 10, 10), 8, 8), (0, 0, 8, 8));
/// ```
fn clip_bounds(bounds: (i32, i32, i32, i32), width: i32, height: i32) -> (i32, i32, i32, i32) {
    let x0 = bounds.0.clamp(0, width);
    let y0 = bounds.1.clamp(0, height);
    let x1 = bounds.2.clamp(x0, width);
    let y1 = bounds.3.clamp(y0, height);
    (x0, y0, x1, y1)
}

/// Copies the clipped exclusive rectangle `rect` verbatim from `src` into `dst`.
///
/// # Arguments
/// * `dst` - Destination RGBA8 frame buffer (same dimensions as `src`).
/// * `src` - Source unmodified RGBA8 base image.
/// * `rect` - Clipped exclusive pixel bounds `(x0, y0, x1, y1)`.
///
/// # Returns
/// * `()` - Restores pixels inside `rect` in place.
///
/// # Errors / Exceptions
/// * None. Empty rectangles are ignored.
///
/// # Examples
/// ```ignore
/// copy_rect(&mut frame, base, (0, 0, 32, 32));
/// ```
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
