//! Anti-aliased SDF shape rendering, text callouts, step badges, and spotlight/mask veils.

use crate::image_buf::{RgbaColor, RgbaImage};
use crate::text_render::{dist_point_to_segment, draw_centered_text, draw_text, measure_text};

use super::blur::{apply_blur_brush, apply_blur_rect};
use super::dash::{dash_pattern, ellipse_outline_gauge, rounded_rect_outline_gauge};
use super::geometry::{arrow_head_corners, sdf_triangle, step_label_font};
use super::{AnnotationKind, LineStyle, Point2D};

/// Rasterizes a single [`AnnotationKind`] onto `canvas`.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `base` - Unmodified base screenshot used to restore pixels under [`AnnotationKind::Eraser`].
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
/// rasterize_kind(&mut canvas, base, &item.kind);
/// ```
pub(super) fn rasterize_kind(canvas: &mut RgbaImage, base: &RgbaImage, kind: &AnnotationKind) {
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
            line_style,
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
            *line_style,
        ),
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_color,
            stroke_width,
            fill_color,
            line_style,
        } => draw_ellipse(
            canvas,
            *x,
            *y,
            *width,
            *height,
            *stroke_color,
            *stroke_width,
            *fill_color,
            *line_style,
        ),
        AnnotationKind::Line {
            start,
            end,
            color,
            stroke_width,
            line_style,
        } => draw_segment(canvas, *start, *end, *color, *stroke_width, *line_style),
        AnnotationKind::Arrow {
            start,
            end,
            color,
            stroke_width,
            head_length,
            head_width,
            line_style,
        } => draw_arrow(
            canvas,
            *start,
            *end,
            *color,
            *stroke_width,
            *head_length,
            *head_width,
            *line_style,
        ),
        AnnotationKind::Highlighter {
            points,
            color,
            stroke_width,
        } => draw_highlighter(canvas, points, *color, *stroke_width),
        AnnotationKind::Pen {
            points,
            color,
            stroke_width,
        } => draw_pen(canvas, points, *color, *stroke_width),
        AnnotationKind::Eraser {
            points,
            stroke_width,
        } => draw_eraser(canvas, base, points, *stroke_width),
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
            let effective_font = step_label_font(*number, *font_size);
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
                    LineStyle::Solid,
                );
            }
            if let Some(bmp) = raster_bitmap {
                blit_rgba_clipped(
                    canvas,
                    bmp.width,
                    bmp.height,
                    bmp.rgba.as_ref(),
                    x.round() as i32,
                    y.round() as i32,
                );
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
        } => {
            super::mosaic::apply_mosaic_rect(canvas, *x, *y, *width, *height, (*block_size).max(8));
        }
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => super::mosaic::apply_mosaic_brush(canvas, points, *radius, (*block_size).max(8)),
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => apply_blur_rect(canvas, *x, *y, *width, *height, (*radius).clamp(8, 64)),
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => apply_blur_brush(canvas, points, *brush_radius, (*blur_radius).clamp(8, 64)),
        AnnotationKind::Spotlight {
            x,
            y,
            width,
            height,
            mask_color,
        } => draw_spotlight(canvas, *x, *y, *width, *height, *mask_color),
        AnnotationKind::Mask {
            x,
            y,
            width,
            height,
            mask_color,
        } => draw_mask(canvas, *x, *y, *width, *height, *mask_color),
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
/// * `line_style` - Solid or dashed perimeter style.
///
/// # Returns
/// * `()` - Blends rectangle into `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_rounded_rect(&mut img, 10.0, 10.0, 50.0, 30.0, 4.0, RgbaColor::black(), 2.0, None, LineStyle::Solid);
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
    line_style: LineStyle,
) {
    let half_sw = stroke_width * 0.5;
    let pad = half_sw + 2.0;
    let min_x = ((x - pad).floor() as i32).max(0);
    let max_x = ((x + w + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((y - pad).floor() as i32).max(0);
    let max_y = ((y + h + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    let clamped_r = corner_radius.clamp(0.0, (w * 0.5).min(h * 0.5));
    let hollow_margin = clamped_r + half_sw + 1.5;
    let in_x0 = (x + hollow_margin).ceil() as i32;
    let in_x1 = (x + w - hollow_margin).floor() as i32;
    let in_y0 = (y + hollow_margin).ceil() as i32;
    let in_y1 = (y + h - hollow_margin).floor() as i32;

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        let skip_hollow = fill_color.is_none() && py >= in_y0 && py <= in_y1 && in_x0 <= in_x1;
        let mut px = min_x;
        while px <= max_x {
            if skip_hollow && px >= in_x0 && px <= in_x1 {
                px = in_x1 + 1;
                continue;
            }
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
                let mut stroke_cov = (0.5 - edge_dist).clamp(0.0, 1.0);
                if stroke_cov > 0.0 && line_style == LineStyle::Dashed {
                    let (gauge, perimeter) =
                        rounded_rect_outline_gauge(fx, fy, x, y, w, h, corner_radius);
                    stroke_cov *= dash_pattern(gauge, perimeter, stroke_width);
                }
                if stroke_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, stroke_color, stroke_cov);
                }
            }
            px += 1;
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
/// * `line_style` - Solid or dashed perimeter style.
///
/// # Returns
/// * `()` - Blends ellipse into `canvas`.
///
/// # Errors / Exceptions
/// * None. Degenerate zero-size ellipses are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_ellipse(&mut img, 10.0, 10.0, 40.0, 20.0, RgbaColor::black(), 2.0, None, LineStyle::Solid);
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
    line_style: LineStyle,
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

    let irx = rx - half_sw - 2.0;
    let iry = ry - half_sw - 2.0;
    let can_skip_hollow = fill_color.is_none() && irx > 1.0 && iry > 1.0;

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        let dy = fy - cy;
        let (skip_x0, skip_x1) = if can_skip_hollow && dy.abs() < iry {
            let span = irx * (1.0 - (dy / iry).powi(2)).max(0.0).sqrt();
            (
                (cx - span - 0.5).ceil() as i32,
                (cx + span - 0.5).floor() as i32,
            )
        } else {
            (1, 0)
        };
        let mut px = min_x;
        while px <= max_x {
            if skip_x0 <= skip_x1 && px >= skip_x0 && px <= skip_x1 {
                px = skip_x1 + 1;
                continue;
            }
            let fx = px as f32 + 0.5;
            let dx = fx - cx;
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
                let mut stroke_cov = (0.5 - (sd.abs() - half_sw)).clamp(0.0, 1.0);
                if stroke_cov > 0.0 && line_style == LineStyle::Dashed {
                    let (gauge, perimeter) = ellipse_outline_gauge(fx, fy, x, y, w, h);
                    stroke_cov *= dash_pattern(gauge, perimeter, stroke_width);
                }
                if stroke_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, stroke_color, stroke_cov);
                }
            }
            px += 1;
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
    line_style: LineStyle,
) {
    let radius = stroke_width * 0.5;
    let pad = radius + 2.0;
    let min_x = ((start.x.min(end.x) - pad).floor() as i32).max(0);
    let max_x = ((start.x.max(end.x) + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((start.y.min(end.y) - pad).floor() as i32).max(0);
    let max_y = ((start.y.max(end.y) + pad).ceil() as i32).min(canvas.height() as i32 - 1);
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = (dx * dx + dy * dy).sqrt();

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d = dist_point_to_segment(fx, fy, start.x, start.y, end.x, end.y) - radius;
            let mut cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 && line_style == LineStyle::Dashed {
                let gauge = if len > 0.0 {
                    (((fx - start.x) * dx + (fy - start.y) * dy) / len).clamp(0.0, len)
                } else {
                    0.0
                };
                cov *= dash_pattern(gauge, len, stroke_width);
            }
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
#[allow(clippy::too_many_arguments)]
fn draw_arrow(
    canvas: &mut RgbaImage,
    start: Point2D,
    end: Point2D,
    color: RgbaColor,
    stroke_width: f32,
    head_length: f32,
    head_width: f32,
    line_style: LineStyle,
) {
    let (left, right, actual_head_len) = match arrow_head_corners(start, end, head_length, head_width)
    {
        Some(corners) => corners,
        None => {
            draw_segment(canvas, start, end, color, stroke_width, line_style);
            return;
        }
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
            let mut cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov > 0.0 && d_shaft < d_tri && line_style == LineStyle::Dashed {
                let gauge = (((fx - start.x) * dx + (fy - start.y) * dy) / len).clamp(0.0, len);
                cov *= dash_pattern(gauge, len, stroke_width);
            }
            if cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, color, cov);
            }
        }
    }
}

/// Rasterizes round-cap polyline SDF coverage over a flat clipped bounding-box grid so segment
/// joints never double-blend and zero per-pixel hash probing is performed.
///
/// # Arguments
/// * `canvas_w` - Canvas width in pixels.
/// * `canvas_h` - Canvas height in pixels.
/// * `points` - Ordered polyline vertices.
/// * `stroke_width` - Full stroke diameter in pixels.
/// * `emit` - Callback invoked once per covered `(px, py, coverage)` pixel in row-major order.
///
/// # Returns
/// * `()` - Streams positive coverages in `(0.0..=1.0]` to `emit`.
///
/// # Errors / Exceptions
/// * None. Empty or off-canvas polylines return immediately.
///
/// # Examples
/// ```ignore
/// for_each_polyline_coverage(w, h, points, 6.0, |px, py, cov| { ... });
/// ```
fn for_each_polyline_coverage(
    canvas_w: u32,
    canvas_h: u32,
    points: &[Point2D],
    stroke_width: f32,
    mut emit: impl FnMut(i32, i32, f32),
) {
    if points.is_empty() || canvas_w == 0 || canvas_h == 0 {
        return;
    }
    let radius = stroke_width * 0.5;
    let reach = radius + 2.0;
    let max_x_lim = canvas_w as i32 - 1;
    let max_y_lim = canvas_h as i32 - 1;

    let (mut min_xf, mut max_xf) = (f32::INFINITY, f32::NEG_INFINITY);
    let (mut min_yf, mut max_yf) = (f32::INFINITY, f32::NEG_INFINITY);
    for p in points {
        if p.x.is_finite() && p.y.is_finite() {
            min_xf = min_xf.min(p.x);
            max_xf = max_xf.max(p.x);
            min_yf = min_yf.min(p.y);
            max_yf = max_yf.max(p.y);
        }
    }
    if !min_xf.is_finite() {
        return;
    }
    let gx0 = ((min_xf - reach).floor() as i32).max(0);
    let gx1 = ((max_xf + reach).ceil() as i32).min(max_x_lim);
    let gy0 = ((min_yf - reach).floor() as i32).max(0);
    let gy1 = ((max_yf + reach).ceil() as i32).min(max_y_lim);
    if gx0 > gx1 || gy0 > gy1 {
        return;
    }

    let gw = (gx1 - gx0 + 1) as usize;
    let gh = (gy1 - gy0 + 1) as usize;
    let mut dist_grid = vec![f32::INFINITY; gw * gh];
    let seg_count = if points.len() == 1 {
        1
    } else {
        points.len() - 1
    };

    for seg in 0..seg_count {
        let (start, end) = if points.len() == 1 {
            (points[0], points[0])
        } else {
            (points[seg], points[seg + 1])
        };
        let min_x = ((start.x.min(end.x) - reach).floor() as i32).max(gx0);
        let max_x = ((start.x.max(end.x) + reach).ceil() as i32).min(gx1);
        let min_y = ((start.y.min(end.y) - reach).floor() as i32).max(gy0);
        let max_y = ((start.y.max(end.y) + reach).ceil() as i32).min(gy1);
        for py in min_y..=max_y {
            let fy = py as f32 + 0.5;
            let row_off = (py - gy0) as usize * gw;
            for px in min_x..=max_x {
                let d = dist_point_to_segment(px as f32 + 0.5, fy, start.x, start.y, end.x, end.y)
                    - radius;
                let cell = &mut dist_grid[row_off + (px - gx0) as usize];
                if d < *cell {
                    *cell = d;
                }
            }
        }
    }

    for py in gy0..=gy1 {
        let row_off = (py - gy0) as usize * gw;
        for px in gx0..=gx1 {
            let cov = (0.5 - dist_grid[row_off + (px - gx0) as usize]).clamp(0.0, 1.0);
            if cov > 0.0 {
                emit(px, py, cov);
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
    let (w, h) = (canvas.width(), canvas.height());
    for_each_polyline_coverage(w, h, points, stroke_width, |px, py, cov| {
        canvas.blend_highlighter_pixel(px, py, color, cov);
    });
}

/// Draws a freehand pen stroke with round caps so overlapping segments do not double-darken.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `points` - Ordered polyline vertices.
/// * `color` - Pen ink color.
/// * `stroke_width` - Pen nib width in pixels.
///
/// # Returns
/// * `()` - Blends the stroke onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Empty point lists are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_pen(&mut img, &pts, RgbaColor::black(), 4.0);
/// ```
fn draw_pen(canvas: &mut RgbaImage, points: &[Point2D], color: RgbaColor, stroke_width: f32) {
    let (w, h) = (canvas.width(), canvas.height());
    for_each_polyline_coverage(w, h, points, stroke_width, |px, py, cov| {
        canvas.blend_pixel_coverage(px, py, color, cov);
    });
}

/// Erases a freehand stroke by restoring the original `base` screenshot pixels underneath.
///
/// Coverage is accumulated per pixel so the erase strength stays uniform across segment joints.
///
/// # Arguments
/// * `canvas` - Target RGBA8 composite image.
/// * `base` - Unmodified base screenshot image.
/// * `points` - Ordered polyline vertices.
/// * `stroke_width` - Eraser nib width in pixels.
///
/// # Returns
/// * `()` - Restores covered pixels toward `base`.
///
/// # Errors / Exceptions
/// * None. Empty point lists are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_eraser(&mut img, &base, &pts, 20.0);
/// ```
fn draw_eraser(canvas: &mut RgbaImage, base: &RgbaImage, points: &[Point2D], stroke_width: f32) {
    let (w, h) = (canvas.width(), canvas.height());
    for_each_polyline_coverage(w, h, points, stroke_width, |px, py, cov| {
        if let Some(orig) = base.pixel(px as u32, py as u32) {
            canvas.restore_pixel_coverage(px, py, orig, cov);
        }
    });
}

/// Draws a spotlight veil that dims the entire canvas outside the focus box `(x, y, w, h)` with `mask_color`.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `x` - Focus rectangle left X.
/// * `y` - Focus rectangle top Y.
/// * `w` - Focus rectangle width.
/// * `h` - Focus rectangle height.
/// * `mask_color` - Outer veil color (`a == 0` is a no-op).
///
/// # Returns
/// * `()` - Blends `mask_color` over all pixels outside `(x, y, w, h)`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds coordinates are clipped.
///
/// # Examples
/// ```ignore
/// draw_spotlight(&mut img, 10.0, 10.0, 40.0, 30.0, RgbaColor::new(0, 0, 0, 90));
/// ```
fn draw_spotlight(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, mask_color: RgbaColor) {
    draw_spotlights_union(canvas, &[(x, y, w, h, mask_color)]);
}

/// Draws one veil across the union of every spotlight focus hole.
///
/// Pixels outside every hole receive the topmost spotlight veil color exactly once.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `regions` - Spotlight focus boxes as `(x, y, w, h, mask_color)`.
///
/// # Returns
/// * `()` - Blends the veil in place.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_spotlights_union(&mut img, &[(10.0, 10.0, 40.0, 30.0, veil)]);
/// ```
pub(super) fn draw_spotlights_union(
    canvas: &mut RgbaImage,
    regions: &[(f32, f32, f32, f32, RgbaColor)],
) {
    let cw = canvas.width() as i32;
    let ch = canvas.height() as i32;
    let Some((_, _, _, _, veil_color)) = regions.last() else {
        return;
    };
    let veil = *veil_color;
    if veil.a == 0 {
        return;
    }
    let holes: Vec<(i32, i32, i32, i32)> = regions
        .iter()
        .map(|(x, y, w, h, _)| {
            let hx0 = ((x - 0.5).ceil() as i32).clamp(0, cw);
            let hx1 = ((x + w - 0.5).floor() as i32 + 1).clamp(hx0, cw);
            let hy0 = ((y - 0.5).ceil() as i32).clamp(0, ch);
            let hy1 = ((y + h - 0.5).floor() as i32 + 1).clamp(hy0, ch);
            (hx0, hx1, hy0, hy1)
        })
        .collect();
    for py in 0..ch {
        for px in 0..cw {
            let inside = holes
                .iter()
                .any(|(hx0, hx1, hy0, hy1)| px >= *hx0 && px < *hx1 && py >= *hy0 && py < *hy1);
            if !inside {
                canvas.blend_pixel_coverage(px, py, veil, 1.0);
            }
        }
    }
}

/// Rasterizes every item, drawing all spotlights as one union veil after the other annotations.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `base` - Unmodified base screenshot.
/// * `items` - Annotations in bottom-to-top order.
///
/// # Returns
/// * `()` - Updates `canvas` pixels in place.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// rasterize_items(&mut canvas, base, items);
/// ```
pub(super) fn rasterize_items(
    canvas: &mut RgbaImage,
    base: &RgbaImage,
    items: &[super::AnnotationItem],
) {
    let mut spotlights: Vec<(f32, f32, f32, f32, RgbaColor)> = Vec::new();
    for item in items {
        if let AnnotationKind::Spotlight {
            x,
            y,
            width,
            height,
            mask_color,
        } = item.kind
        {
            spotlights.push((x, y, width, height, mask_color));
        } else {
            rasterize_kind(canvas, base, &item.kind);
        }
    }
    draw_spotlights_union(canvas, &spotlights);
}

/// Draws a mask veil: fills the region `(x, y, w, h)` itself with `mask_color`.
///
/// Unlike [`draw_spotlight`] this covers only the region itself, leaving
/// everything outside untouched. `mask_color` alpha `0` disables the veil.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `x` - Region left X.
/// * `y` - Region top Y.
/// * `w` - Region width.
/// * `h` - Region height.
/// * `mask_color` - Veil color; alpha `0..=255`.
///
/// # Returns
/// * `()` - Fills the region in place.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped cleanly.
///
/// # Examples
/// ```ignore
/// draw_mask(&mut img, 10.0, 10.0, 40.0, 30.0, RgbaColor::new(0, 0, 0, 255));
/// ```
fn draw_mask(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, mask_color: RgbaColor) {
    if mask_color.a == 0 {
        return;
    }
    let cw = canvas.width() as i32;
    let ch = canvas.height() as i32;
    let min_x = ((x - 0.5).ceil() as i32).max(0);
    let max_x = ((x + w - 0.5).floor() as i32).min(cw - 1);
    let min_y = ((y - 0.5).ceil() as i32).max(0);
    let max_y = ((y + h - 0.5).floor() as i32).min(ch - 1);
    if min_x > max_x || min_y > max_y {
        return;
    }
    for py in min_y..=max_y {
        for px in min_x..=max_x {
            canvas.blend_pixel_coverage(px, py, mask_color, 1.0);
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

/// Copies shared RGBA8 bytes onto `canvas` at a signed origin, clipping to the visible canvas.
///
/// # Arguments
/// * `canvas` - Destination image.
/// * `width` - Source width in pixels.
/// * `height` - Source height in pixels.
/// * `rgba` - Row-major RGBA8 bytes. A buffer shorter than `width * height * 4` contributes no pixel.
/// * `origin_x` - Destination X of the source left edge. Negative values clip the source.
/// * `origin_y` - Destination Y of the source top edge. Negative values clip the source.
///
/// # Returns
/// * `()` - Writes the overlapping pixels. Opaque pixels replace; partial alpha blends.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// blit_rgba_clipped(canvas, 4, 4, rgba, -2, 0);
/// ```
fn blit_rgba_clipped(
    canvas: &mut RgbaImage,
    width: u32,
    height: u32,
    rgba: &[u8],
    origin_x: i32,
    origin_y: i32,
) {
    let src_x0 = origin_x.saturating_neg().max(0) as u32;
    let src_y0 = origin_y.saturating_neg().max(0) as u32;
    if src_x0 >= width || src_y0 >= height {
        return;
    }
    let dst_x = origin_x.max(0) as u32;
    let dst_y = origin_y.max(0) as u32;
    if dst_x >= canvas.width() || dst_y >= canvas.height() {
        return;
    }
    let copy_w = (width - src_x0).min(canvas.width() - dst_x);
    let copy_h = (height - src_y0).min(canvas.height() - dst_y);
    let dst_stride = canvas.width() as usize * 4;
    let src_stride = width as usize * 4;
    for row in 0..copy_h {
        let src_row = src_y0 + row;
        let src_off = src_row as usize * src_stride + src_x0 as usize * 4;
        let Some(src_bytes) = rgba.get(src_off..src_off + copy_w as usize * 4) else {
            continue;
        };
        let dst_off = (dst_y + row) as usize * dst_stride + dst_x as usize * 4;
        let mut col = 0usize;
        let cols = copy_w as usize;
        while col < cols {
            let alpha = src_bytes[col * 4 + 3];
            if alpha == 255 {
                let start = col;
                col += 1;
                while col < cols && src_bytes[col * 4 + 3] == 255 {
                    col += 1;
                }
                let byte_start = start * 4;
                let byte_end = col * 4;
                canvas.as_bytes_mut()[dst_off + byte_start..dst_off + byte_end]
                    .copy_from_slice(&src_bytes[byte_start..byte_end]);
            } else if alpha > 0 {
                let at = col * 4;
                canvas.blend_pixel_coverage(
                    (dst_x as usize + col) as i32,
                    (dst_y + row) as i32,
                    RgbaColor::new(src_bytes[at], src_bytes[at + 1], src_bytes[at + 2], alpha),
                    1.0,
                );
                col += 1;
            } else {
                col += 1;
            }
        }
    }
}
