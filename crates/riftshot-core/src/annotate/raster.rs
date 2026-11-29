//! Anti-aliased SDF shape rendering, text callouts, step badges, and irreversible mosaic/blur redaction.

use crate::image_buf::{RgbaColor, RgbaImage};
use crate::text_render::{dist_point_to_segment, draw_centered_text, draw_text, measure_text};

use super::geometry::{arrow_head_corners, polyline_distance, sdf_triangle};
use super::{AnnotationKind, Point2D};

/// Rasterizes a single [`AnnotationKind`] onto `canvas`.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `kind` - Annotation primitive to burn into `canvas`.
///
/// # Returns
/// * `()` - Updates `canvas` pixels in place.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped cleanly.
///
/// # Examples
/// ```ignore
/// rasterize_kind(&mut canvas, &item.kind);
/// ```
pub(super) fn rasterize_kind(canvas: &mut RgbaImage, kind: &AnnotationKind) {
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_color,
            stroke_width,
            fill_color,
            corner_radius,
        } => draw_rounded_rect(
            canvas,
            *x,
            *y,
            *width,
            *height,
            *corner_radius,
            *stroke_color,
            *stroke_width,
            *fill_color,
        ),
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_color,
            stroke_width,
            fill_color,
        } => draw_ellipse(
            canvas,
            *x,
            *y,
            *width,
            *height,
            *stroke_color,
            *stroke_width,
            *fill_color,
        ),
        AnnotationKind::Line {
            start,
            end,
            color,
            stroke_width,
        } => draw_segment(canvas, *start, *end, *color, *stroke_width),
        AnnotationKind::Arrow {
            start,
            end,
            color,
            stroke_width,
            head_length,
            head_width,
        } => draw_arrow(
            canvas,
            *start,
            *end,
            *color,
            *stroke_width,
            *head_length,
            *head_width,
        ),
        AnnotationKind::Highlighter {
            points,
            color,
            stroke_width,
        } => draw_highlighter(canvas, points, *color, *stroke_width),
        AnnotationKind::StepNumber {
            center,
            number,
            radius,
            fill_color,
            text_color,
            border_color,
            font_size,
        } => {
            draw_filled_circle(
                canvas,
                center.x,
                center.y,
                *radius,
                *fill_color,
                *border_color,
            );
            let label = number.to_string();
            let effective_font = if label.len() >= 2 {
                (*font_size * 0.82).max(8.0)
            } else {
                *font_size
            };
            draw_centered_text(
                canvas,
                center.x,
                center.y,
                &label,
                effective_font,
                *text_color,
            );
        }
        AnnotationKind::Text {
            x,
            y,
            text,
            font_size,
            text_color,
            background_color,
            padding,
            corner_radius,
            raster_bitmap,
            ..
        } => {
            let (tw, th) = if let Some(bmp) = raster_bitmap {
                (bmp.width as f32, bmp.height as f32)
            } else {
                measure_text(text, *font_size)
            };
            if let Some(bg) = *background_color {
                draw_rounded_rect(
                    canvas,
                    *x - *padding,
                    *y - *padding,
                    tw + *padding * 2.0,
                    th + *padding * 2.0,
                    *corner_radius,
                    RgbaColor::transparent(),
                    0.0,
                    Some(bg),
                );
            }
            if let Some(bmp) = raster_bitmap {
                if let Ok(overlay) = RgbaImage::new(bmp.width, bmp.height, bmp.rgba.clone()) {
                    let origin_x = x.round() as i32;
                    let origin_y = y.round() as i32;
                    blit_clipped(canvas, &overlay, origin_x, origin_y);
                }
            } else {
                draw_text(canvas, *x, *y, text, *font_size, *text_color);
            }
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            block_size,
        } => apply_mosaic_rect(canvas, *x, *y, *width, *height, (*block_size).max(2)),
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => apply_mosaic_brush(canvas, points, *radius, (*block_size).max(2)),
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => apply_blur_rect(canvas, *x, *y, *width, *height, (*radius).clamp(1, 64)),
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => apply_blur_brush(canvas, points, *brush_radius, (*blur_radius).clamp(1, 64)),
    }
}

/// Signed distance function for an axis-aligned rounded rectangle (`< 0` inside, `> 0` outside).
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `radius` - Corner radius clamped to `min(w, h) * 0.5`.
///
/// # Returns
/// * `f32` - Signed Euclidean distance to the rounded rectangle perimeter.
///
/// # Errors / Exceptions
/// * None. Infallible SDF math.
///
/// # Examples
/// ```ignore
/// assert!(sdf_rounded_rect(50.0, 50.0, 0.0, 0.0, 100.0, 100.0, 4.0) < 0.0);
/// ```
#[inline]
pub(super) fn sdf_rounded_rect(
    px: f32,
    py: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
) -> f32 {
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let r = radius.clamp(0.0, half_w.min(half_h));
    let cx = x + half_w;
    let cy = y + half_h;
    let qx = (px - cx).abs() - (half_w - r);
    let qy = (py - cy).abs() - (half_h - r);
    let out_dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_dist + in_dist - r
}

/// Draws an anti-aliased rounded rectangle with optional interior fill and border stroke.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `x` - Left X coordinate.
/// * `y` - Top Y coordinate.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `corner_radius` - Corner rounding radius.
/// * `stroke_color` - Border color.
/// * `stroke_width` - Border thickness in pixels (`0.0` disables stroke).
/// * `fill_color` - Optional interior fill color.
///
/// # Returns
/// * `()` - Blends rectangle into `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_rounded_rect(&mut img, 10.0, 10.0, 50.0, 30.0, 4.0, RgbaColor::black(), 2.0, None);
/// ```
#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    corner_radius: f32,
    stroke_color: RgbaColor,
    stroke_width: f32,
    fill_color: Option<RgbaColor>,
) {
    let half_sw = stroke_width * 0.5;
    let pad = half_sw + 2.0;
    let min_x = ((x - pad).floor() as i32).max(0);
    let max_x = ((x + w + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((y - pad).floor() as i32).max(0);
    let max_y = ((y + h + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let sd = sdf_rounded_rect(fx, fy, x, y, w, h, corner_radius);

            if let Some(fill) = fill_color {
                let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
                if fill_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, fill, fill_cov);
                }
            }
            if stroke_width > 0.0 && stroke_color.a > 0 {
                let edge_dist = sd.abs() - half_sw;
                let stroke_cov = (0.5 - edge_dist).clamp(0.0, 1.0);
                if stroke_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, stroke_color, stroke_cov);
                }
            }
        }
    }
}

/// Draws an anti-aliased ellipse with optional interior fill and border stroke.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `x` - Bounding box left X.
/// * `y` - Bounding box top Y.
/// * `w` - Bounding box width.
/// * `h` - Bounding box height.
/// * `stroke_color` - Outline color.
/// * `stroke_width` - Outline width in pixels.
/// * `fill_color` - Optional interior fill color.
///
/// # Returns
/// * `()` - Blends ellipse into `canvas`.
///
/// # Errors / Exceptions
/// * None. Degenerate zero-size ellipses are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_ellipse(&mut img, 10.0, 10.0, 40.0, 20.0, RgbaColor::black(), 2.0, None);
/// ```
#[allow(clippy::too_many_arguments)]
fn draw_ellipse(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stroke_color: RgbaColor,
    stroke_width: f32,
    fill_color: Option<RgbaColor>,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let rx = w * 0.5;
    let ry = h * 0.5;
    let cx = x + rx;
    let cy = y + ry;
    let half_sw = stroke_width * 0.5;
    let pad = half_sw + 2.0;

    let min_x = ((x - pad).floor() as i32).max(0);
    let max_x = ((x + w + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((y - pad).floor() as i32).max(0);
    let max_y = ((y + h + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let dy = (py as f32 + 0.5) - cy;
        for px in min_x..=max_x {
            let dx = (px as f32 + 0.5) - cx;
            // Gradient-normalized implicit ellipse signed distance approximation
            let nx = dx / rx;
            let ny = dy / ry;
            let f = nx * nx + ny * ny - 1.0;
            let gx = 2.0 * dx / (rx * rx);
            let gy = 2.0 * dy / (ry * ry);
            let grad = (gx * gx + gy * gy).sqrt().max(1e-6);
            let sd = f / grad;

            if let Some(fill) = fill_color {
                let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
                if fill_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, fill, fill_cov);
                }
            }
            if stroke_width > 0.0 && stroke_color.a > 0 {
                let stroke_cov = (0.5 - (sd.abs() - half_sw)).clamp(0.0, 1.0);
                if stroke_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, stroke_color, stroke_cov);
                }
            }
        }
    }
}

/// Draws an anti-aliased line segment with round caps.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `start` - Start endpoint.
/// * `end` - End endpoint.
/// * `color` - Line color.
/// * `stroke_width` - Line thickness in pixels.
///
/// # Returns
/// * `()` - Blends the line segment onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_segment(&mut img, Point2D::new(0.0, 0.0), Point2D::new(20.0, 20.0), RgbaColor::black(), 3.0);
/// ```
fn draw_segment(
    canvas: &mut RgbaImage,
    start: Point2D,
    end: Point2D,
    color: RgbaColor,
    stroke_width: f32,
) {
    let radius = stroke_width * 0.5;
    let pad = radius + 2.0;
    let min_x = ((start.x.min(end.x) - pad).floor() as i32).max(0);
    let max_x = ((start.x.max(end.x) + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((start.y.min(end.y) - pad).floor() as i32).max(0);
    let max_y = ((start.y.max(end.y) + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d = dist_point_to_segment(fx, fy, start.x, start.y, end.x, end.y) - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, color, cov);
            }
        }
    }
}

/// Draws an anti-aliased directional arrow (shaft plus crisp filled triangular head).
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `start` - Tail coordinates.
/// * `end` - Tip coordinates.
/// * `color` - Arrow color.
/// * `stroke_width` - Shaft width in pixels.
/// * `head_length` - Arrowhead length along the shaft.
/// * `head_width` - Arrowhead base width perpendicular to the shaft.
///
/// # Returns
/// * `()` - Blends the arrow onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Zero-length arrows fall back to drawing a single dot at `end`.
///
/// # Examples
/// ```ignore
/// draw_arrow(&mut img, Point2D::new(0.0, 0.0), Point2D::new(50.0, 50.0), RgbaColor::rgb(255, 0, 0), 3.0, 16.0, 12.0);
/// ```
fn draw_arrow(
    canvas: &mut RgbaImage,
    start: Point2D,
    end: Point2D,
    color: RgbaColor,
    stroke_width: f32,
    head_length: f32,
    head_width: f32,
) {
    let Some((left, right, actual_head_len)) =
        arrow_head_corners(start, end, head_length, head_width)
    else {
        draw_segment(canvas, start, end, color, stroke_width);
        return;
    };
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = (dx * dx + dy * dy).sqrt();
    let ux = dx / len;
    let uy = dy / len;
    let shaft_end = Point2D::new(
        end.x - ux * (actual_head_len * 0.72),
        end.y - uy * (actual_head_len * 0.72),
    );

    // Composite into a unified alpha coverage pass so semi-transparent arrows don't double-blend at the neck
    let radius = stroke_width * 0.5;
    let min_x =
        ((start.x.min(end.x).min(left.x).min(right.x) - radius - 2.0).floor() as i32).max(0);
    let max_x = ((start.x.max(end.x).max(left.x).max(right.x) + radius + 2.0).ceil() as i32)
        .min(canvas.width() as i32 - 1);
    let min_y =
        ((start.y.min(end.y).min(left.y).min(right.y) - radius - 2.0).floor() as i32).max(0);
    let max_y = ((start.y.max(end.y).max(left.y).max(right.y) + radius + 2.0).ceil() as i32)
        .min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d_shaft =
                dist_point_to_segment(fx, fy, start.x, start.y, shaft_end.x, shaft_end.y) - radius;
            let d_tri = sdf_triangle(fx, fy, end, left, right);
            let sd = d_shaft.min(d_tri);
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, color, cov);
            }
        }
    }
}

/// Draws a fluorescent highlighter stroke along `points` without double-darkening overlapping segments.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `points` - Polyline path vertices.
/// * `color` - Fluorescent tint color.
/// * `stroke_width` - Highlighter width in pixels.
///
/// # Returns
/// * `()` - Applies multiply-style highlight tint once per covered pixel.
///
/// # Errors / Exceptions
/// * None. Empty point lists are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_highlighter(&mut img, &pts, RgbaColor::new(255, 255, 0, 160), 18.0);
/// ```
fn draw_highlighter(
    canvas: &mut RgbaImage,
    points: &[Point2D],
    color: RgbaColor,
    stroke_width: f32,
) {
    if points.is_empty() {
        return;
    }
    let radius = stroke_width * 0.5;
    let (mut min_xf, mut max_xf) = (f32::MAX, f32::MIN);
    let (mut min_yf, mut max_yf) = (f32::MAX, f32::MIN);
    for p in points {
        min_xf = min_xf.min(p.x);
        max_xf = max_xf.max(p.x);
        min_yf = min_yf.min(p.y);
        max_yf = max_yf.max(p.y);
    }

    let min_x = ((min_xf - radius - 2.0).floor() as i32).max(0);
    let max_x = ((max_xf + radius + 2.0).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((min_yf - radius - 2.0).floor() as i32).max(0);
    let max_y = ((max_yf + radius + 2.0).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d = polyline_distance(points, fx, fy) - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                canvas.blend_highlighter_pixel(px, py, color, cov);
            }
        }
    }
}

/// Draws a filled anti-aliased circle with an optional crisp outer border ring (for step badges).
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `cx` - Circle center X.
/// * `cy` - Circle center Y.
/// * `radius` - Circle radius in pixels.
/// * `fill_color` - Interior fill color.
/// * `border_color` - Optional outer border color.
///
/// # Returns
/// * `()` - Blends circle onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_filled_circle(&mut img, 25.0, 25.0, 14.0, RgbaColor::rgb(220, 38, 38), Some(RgbaColor::white()));
/// ```
fn draw_filled_circle(
    canvas: &mut RgbaImage,
    cx: f32,
    cy: f32,
    radius: f32,
    fill_color: RgbaColor,
    border_color: Option<RgbaColor>,
) {
    let border_w = if border_color.is_some() { 2.0 } else { 0.0 };
    let pad = radius + border_w + 2.0;
    let min_x = ((cx - pad).floor() as i32).max(0);
    let max_x = ((cx + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((cy - pad).floor() as i32).max(0);
    let max_y = ((cy + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let dy = (py as f32 + 0.5) - cy;
        for px in min_x..=max_x {
            let dx = (px as f32 + 0.5) - cx;
            let sd = (dx * dx + dy * dy).sqrt() - radius;
            let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
            if fill_cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, fill_color, fill_cov);
            }
            if let Some(border) = border_color {
                let ring_cov = (0.5 - (sd.abs() - border_w * 0.5)).clamp(0.0, 1.0);
                if ring_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, border, ring_cov);
                }
            }
        }
    }
}

/// Applies irreversible pixelation (block-averaged mosaic) inside a rectangular region.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `x` - Left X coordinate.
/// * `y` - Top Y coordinate.
/// * `w` - Region width.
/// * `h` - Region height.
/// * `block_size` - Mosaic cell size in pixels (`>= 2`).
///
/// # Returns
/// * `()` - Overwrites pixels inside the clipped rectangle with averaged cell blocks.
///
/// # Errors / Exceptions
/// * None. Clamps safely to image bounds.
///
/// # Examples
/// ```ignore
/// apply_mosaic_rect(&mut img, 10.0, 10.0, 60.0, 30.0, 10);
/// ```
fn apply_mosaic_rect(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, block_size: u32) {
    let x0 = (x.floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = (y.floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((x + w).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((y + h).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let bs = block_size.max(2);
    let mut by = y0;
    while by < y1 {
        let cell_y_end = (by + bs).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let cell_x_end = (bx + bs).min(x1);
            let avg = average_block_color(canvas, bx, by, cell_x_end, cell_y_end);
            for py in by..cell_y_end {
                for px in bx..cell_x_end {
                    let _ = canvas.set_pixel(px, py, avg);
                }
            }
            bx = cell_x_end;
        }
        by = cell_y_end;
    }
}

/// Applies irreversible mosaic redaction along a freehand brush path.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `points` - Brush stroke vertices.
/// * `radius` - Brush radius in pixels.
/// * `block_size` - Mosaic cell size in pixels (`>= 2`).
///
/// # Returns
/// * `()` - Replaces covered pixels with aligned mosaic block colors.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// apply_mosaic_brush(&mut img, &pts, 12.0, 8);
/// ```
fn apply_mosaic_brush(canvas: &mut RgbaImage, points: &[Point2D], radius: f32, block_size: u32) {
    if points.is_empty() {
        return;
    }
    let snapshot = canvas.clone();
    let bs = block_size.max(2);
    let (mut min_xf, mut max_xf) = (f32::MAX, f32::MIN);
    let (mut min_yf, mut max_yf) = (f32::MAX, f32::MIN);
    for p in points {
        min_xf = min_xf.min(p.x);
        max_xf = max_xf.max(p.x);
        min_yf = min_yf.min(p.y);
        max_yf = max_yf.max(p.y);
    }

    let min_x = ((min_xf - radius).floor() as i32).max(0) as u32;
    let max_x = ((max_xf + radius).ceil() as i32).min(canvas.width() as i32) as u32;
    let min_y = ((min_yf - radius).floor() as i32).max(0) as u32;
    let max_y = ((max_yf + radius).ceil() as i32).min(canvas.height() as i32) as u32;

    for py in min_y..max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..max_x {
            let fx = px as f32 + 0.5;
            if polyline_distance(points, fx, fy) <= radius {
                let gx = (px / bs) * bs;
                let gy = (py / bs) * bs;
                let gx_end = (gx + bs).min(snapshot.width());
                let gy_end = (gy + bs).min(snapshot.height());
                let avg = average_block_color(&snapshot, gx, gy, gx_end, gy_end);
                let _ = canvas.set_pixel(px, py, avg);
            }
        }
    }
}

/// Computes the arithmetic mean RGBA color of rectangle `[x0..x1, y0..y1)`.
///
/// # Arguments
/// * `image` - Source image buffer.
/// * `x0` - Inclusive left bound.
/// * `y0` - Inclusive top bound.
/// * `x1` - Exclusive right bound.
/// * `y1` - Exclusive bottom bound.
///
/// # Returns
/// * [`RgbaColor`] - Mean pixel color across the block.
///
/// # Errors / Exceptions
/// * None. Returns transparent black if the region is empty.
///
/// # Examples
/// ```ignore
/// let c = average_block_color(&img, 0, 0, 8, 8);
/// ```
fn average_block_color(image: &RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> RgbaColor {
    let (mut sr, mut sg, mut sb, mut sa, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for py in y0..y1 {
        for px in x0..x1 {
            if let Some(c) = image.pixel(px, py) {
                sr += u64::from(c.r);
                sg += u64::from(c.g);
                sb += u64::from(c.b);
                sa += u64::from(c.a);
                count += 1;
            }
        }
    }
    if count == 0 {
        return RgbaColor::transparent();
    }
    RgbaColor::new(
        (sr / count) as u8,
        (sg / count) as u8,
        (sb / count) as u8,
        (sa / count) as u8,
    )
}

/// Applies irreversible separable two-pass box blur (approximating Gaussian blur) inside a rectangle.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `x` - Left X coordinate.
/// * `y` - Top Y coordinate.
/// * `w` - Region width.
/// * `h` - Region height.
/// * `radius` - Blur kernel radius in pixels (`1..=64`).
///
/// # Returns
/// * `()` - Replaces the rectangle pixels with blurred values.
///
/// # Errors / Exceptions
/// * None. Clamps safely to image bounds.
///
/// # Examples
/// ```ignore
/// apply_blur_rect(&mut img, 20.0, 20.0, 80.0, 40.0, 8);
/// ```
fn apply_blur_rect(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: u32) {
    let x0 = (x.floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = (y.floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((x + w).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((y + h).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let blurred = box_blur_region(canvas, x0, y0, x1, y1, radius);
    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let dst_stride = canvas.width() as usize * 4;
    let src_bytes = blurred.as_bytes();
    let dst = canvas.as_bytes_mut();
    for ry in 0..rh {
        let src_off = ry * rw * 4;
        let dst_off = (y0 as usize + ry) * dst_stride + x0 as usize * 4;
        let row_bytes = rw * 4;
        dst[dst_off..dst_off + row_bytes].copy_from_slice(&src_bytes[src_off..src_off + row_bytes]);
    }
}

/// Applies irreversible blur redaction along a freehand brush path.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `points` - Brush stroke vertices.
/// * `brush_radius` - Brush radius in pixels.
/// * `blur_radius` - Blur kernel radius in pixels (`1..=64`).
///
/// # Returns
/// * `()` - Overwrites pixels inside the brush mask with blurred pixels.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// apply_blur_brush(&mut img, &pts, 14.0, 8);
/// ```
fn apply_blur_brush(
    canvas: &mut RgbaImage,
    points: &[Point2D],
    brush_radius: f32,
    blur_radius: u32,
) {
    if points.is_empty() {
        return;
    }
    let (mut min_xf, mut max_xf) = (f32::MAX, f32::MIN);
    let (mut min_yf, mut max_yf) = (f32::MAX, f32::MIN);
    for p in points {
        min_xf = min_xf.min(p.x);
        max_xf = max_xf.max(p.x);
        min_yf = min_yf.min(p.y);
        max_yf = max_yf.max(p.y);
    }

    let x0 = ((min_xf - brush_radius).floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = ((min_yf - brush_radius).floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((max_xf + brush_radius).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((max_yf + brush_radius).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let blurred = box_blur_region(canvas, x0, y0, x1, y1, blur_radius);
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            if polyline_distance(points, fx, fy) <= brush_radius {
                if let Some(c) = blurred.pixel(px - x0, py - y0) {
                    let _ = canvas.set_pixel(px, py, c);
                }
            }
        }
    }
}

/// Computes a 2-pass separable box blur over region `[x0..x1, y0..y1)` of `source`.
///
/// Each window is truncated to pixels inside the region, then averaged with integer division.
/// Prefix sums produce the same averages as a direct sum, with cost independent of `radius`.
/// The region must lie inside `source`.
///
/// # Arguments
/// * `source` - Source image buffer.
/// * `x0` - Inclusive region left X.
/// * `y0` - Inclusive region top Y.
/// * `x1` - Exclusive region right X.
/// * `y1` - Exclusive region bottom Y.
/// * `radius` - Kernel radius (`>= 1`).
///
/// # Returns
/// * [`RgbaImage`] - Blurred sub-image of size `(x1 - x0) x (y1 - y0)`.
///
/// # Errors / Exceptions
/// * None. Assumes `x1 > x0` and `y1 > y0`.
///
/// # Examples
/// ```ignore
/// let blurred = box_blur_region(&img, 0, 0, 32, 32, 4);
/// ```
fn box_blur_region(
    source: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    radius: u32,
) -> RgbaImage {
    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let r = radius as i32;
    let src = source.as_bytes();
    let src_stride = source.width() as usize * 4;
    let mut cur = vec![0u8; rw * rh * 4];
    for ry in 0..rh {
        let src_off = (y0 as usize + ry) * src_stride + x0 as usize * 4;
        let dst_off = ry * rw * 4;
        let row_bytes = rw * 4;
        cur[dst_off..dst_off + row_bytes].copy_from_slice(&src[src_off..src_off + row_bytes]);
    }

    let mut tmp = vec![0u8; cur.len()];
    let prefix_len = rw.max(rh) + 1;
    let mut pr = vec![0u64; prefix_len];
    let mut pg = vec![0u64; prefix_len];
    let mut pb = vec![0u64; prefix_len];
    let mut pa = vec![0u64; prefix_len];
    for _ in 0..2 {
        for ry in 0..rh {
            let row = ry * rw * 4;
            pr[0] = 0;
            pg[0] = 0;
            pb[0] = 0;
            pa[0] = 0;
            for rx in 0..rw {
                let off = row + rx * 4;
                pr[rx + 1] = pr[rx] + u64::from(cur[off]);
                pg[rx + 1] = pg[rx] + u64::from(cur[off + 1]);
                pb[rx + 1] = pb[rx] + u64::from(cur[off + 2]);
                pa[rx + 1] = pa[rx] + u64::from(cur[off + 3]);
            }
            for rx in 0..rw {
                let lo = (rx as i32 - r).max(0) as usize;
                let hi = (rx as i32 + r).min(rw as i32 - 1) as usize;
                let cnt = (hi - lo + 1) as u64;
                let dst = row + rx * 4;
                tmp[dst] = ((pr[hi + 1] - pr[lo]) / cnt) as u8;
                tmp[dst + 1] = ((pg[hi + 1] - pg[lo]) / cnt) as u8;
                tmp[dst + 2] = ((pb[hi + 1] - pb[lo]) / cnt) as u8;
                tmp[dst + 3] = ((pa[hi + 1] - pa[lo]) / cnt) as u8;
            }
        }
        for rx in 0..rw {
            pr[0] = 0;
            pg[0] = 0;
            pb[0] = 0;
            pa[0] = 0;
            for ry in 0..rh {
                let off = (ry * rw + rx) * 4;
                pr[ry + 1] = pr[ry] + u64::from(tmp[off]);
                pg[ry + 1] = pg[ry] + u64::from(tmp[off + 1]);
                pb[ry + 1] = pb[ry] + u64::from(tmp[off + 2]);
                pa[ry + 1] = pa[ry] + u64::from(tmp[off + 3]);
            }
            for ry in 0..rh {
                let lo = (ry as i32 - r).max(0) as usize;
                let hi = (ry as i32 + r).min(rh as i32 - 1) as usize;
                let cnt = (hi - lo + 1) as u64;
                let dst = (ry * rw + rx) * 4;
                cur[dst] = ((pr[hi + 1] - pr[lo]) / cnt) as u8;
                cur[dst + 1] = ((pg[hi + 1] - pg[lo]) / cnt) as u8;
                cur[dst + 2] = ((pb[hi + 1] - pb[lo]) / cnt) as u8;
                cur[dst + 3] = ((pa[hi + 1] - pa[lo]) / cnt) as u8;
            }
        }
    }

    RgbaImage::new(rw as u32, rh as u32, cur).unwrap_or_else(|_| source.clone())
}

/// Blits `src` onto `canvas` at a signed origin, clipping the source to the visible canvas.
///
/// # Arguments
/// * `canvas` - Destination image.
/// * `src` - Source image. Opaque pixels replace; partial alpha blends.
/// * `origin_x` - Destination X of `src`'s left edge. Negative values clip `src`.
/// * `origin_y` - Destination Y of `src`'s top edge. Negative values clip `src`.
///
/// # Returns
/// * `()` - Writes the overlapping pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// blit_clipped(canvas, &overlay, -2, 0);
/// ```
fn blit_clipped(canvas: &mut RgbaImage, src: &RgbaImage, origin_x: i32, origin_y: i32) {
    let src_x0 = (-origin_x).max(0) as u32;
    let src_y0 = (-origin_y).max(0) as u32;
    if src_x0 >= src.width() || src_y0 >= src.height() {
        return;
    }
    let dst_x = origin_x.max(0) as u32;
    let dst_y = origin_y.max(0) as u32;
    if dst_x >= canvas.width() || dst_y >= canvas.height() {
        return;
    }
    let copy_w = (src.width() - src_x0).min(canvas.width() - dst_x);
    let copy_h = (src.height() - src_y0).min(canvas.height() - dst_y);
    for row in 0..copy_h {
        for col in 0..copy_w {
            let Some(color) = src.pixel(src_x0 + col, src_y0 + row) else {
                continue;
            };
            if color.a == 255 {
                let _ = canvas.set_pixel(dst_x + col, dst_y + row, color);
            } else if color.a > 0 {
                canvas.blend_pixel_coverage((dst_x + col) as i32, (dst_y + row) as i32, color, 1.0);
            }
        }
    }
}
