//! Irreversible separable two-pass box blur redaction for rectangular regions and freehand strokes.

use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

use super::Point2D;
use super::geometry::for_each_stroke_run;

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
pub(super) fn apply_blur_rect(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: u32) {
    let x0 = (x.floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = (y.floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((x + w).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((y + h).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let Ok(blurred) = box_blur_region(canvas, x0, y0, x1, y1, radius) else {
        return;
    };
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
/// * `()` - Overwrites brush pixels with a blur sampled `blur_radius` past the stroke.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// apply_blur_brush(&mut img, &pts, 14.0, 8);
/// ```
pub(super) fn apply_blur_brush(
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

    let sample_x0 = x0.saturating_sub(blur_radius);
    let sample_y0 = y0.saturating_sub(blur_radius);
    let sample_x1 = x1.saturating_add(blur_radius).min(canvas.width());
    let sample_y1 = y1.saturating_add(blur_radius).min(canvas.height());
    let Ok(blurred) = box_blur_region(
        canvas,
        sample_x0,
        sample_y0,
        sample_x1,
        sample_y1,
        blur_radius,
    ) else {
        return;
    };
    let src_stride = blurred.width() as usize * 4;
    let dst_stride = canvas.width() as usize * 4;
    let src_bytes = blurred.as_bytes();
    for_each_stroke_run(points, brush_radius, x0, y0, x1, y1, |py, start, end| {
        let count = (end - start) as usize;
        let src_off = (py - sample_y0) as usize * src_stride + (start - sample_x0) as usize * 4;
        let dst_off = py as usize * dst_stride + start as usize * 4;
        let nbytes = count * 4;
        canvas.as_bytes_mut()[dst_off..dst_off + nbytes]
            .copy_from_slice(&src_bytes[src_off..src_off + nbytes]);
    });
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
/// * `CoreResult<RgbaImage>` - Blurred sub-image of size `(x1 - x0) x (y1 - y0)`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError`](crate::error::CoreError) if the region is empty or its byte length does not match.
///
/// # Examples
/// ```ignore
/// let blurred = box_blur_region(&img, 0, 0, 32, 32, 4)?;
/// ```
fn box_blur_region(
    source: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    radius: u32,
) -> CoreResult<RgbaImage> {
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
        pr[..rw].fill(0);
        pg[..rw].fill(0);
        pb[..rw].fill(0);
        pa[..rw].fill(0);
        let mut win_lo = 0usize;
        let mut win_hi = 0usize;
        for ry in 0..rh {
            let lo = (ry as i32 - r).max(0) as usize;
            let hi = (ry as i32 + r).min(rh as i32 - 1) as usize;
            while win_hi <= hi {
                let row = win_hi * rw * 4;
                for rx in 0..rw {
                    let off = row + rx * 4;
                    pr[rx] += u64::from(tmp[off]);
                    pg[rx] += u64::from(tmp[off + 1]);
                    pb[rx] += u64::from(tmp[off + 2]);
                    pa[rx] += u64::from(tmp[off + 3]);
                }
                win_hi += 1;
            }
            while win_lo < lo {
                let row = win_lo * rw * 4;
                for rx in 0..rw {
                    let off = row + rx * 4;
                    pr[rx] -= u64::from(tmp[off]);
                    pg[rx] -= u64::from(tmp[off + 1]);
                    pb[rx] -= u64::from(tmp[off + 2]);
                    pa[rx] -= u64::from(tmp[off + 3]);
                }
                win_lo += 1;
            }
            let cnt = (hi - lo + 1) as u64;
            let dst_row = ry * rw * 4;
            for rx in 0..rw {
                let dst = dst_row + rx * 4;
                cur[dst] = (pr[rx] / cnt) as u8;
                cur[dst + 1] = (pg[rx] / cnt) as u8;
                cur[dst + 2] = (pb[rx] / cnt) as u8;
                cur[dst + 3] = (pa[rx] / cnt) as u8;
            }
        }
    }

    RgbaImage::new(rw as u32, rh as u32, cur)
}
