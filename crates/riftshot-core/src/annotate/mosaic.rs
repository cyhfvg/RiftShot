//! Irreversible mosaic redaction. Each cell is averaged once from the original pixels.

use super::Point2D;
use super::geometry::polyline_distance;
use crate::image_buf::{RgbaColor, RgbaImage};

/// Applies irreversible pixelation inside a rectangular region.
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
pub(super) fn apply_mosaic_rect(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    block_size: u32,
) {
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
            let span = cell_x_end - bx;
            for py in by..cell_y_end {
                canvas.fill_span(bx, py, span, avg);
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
pub(super) fn apply_mosaic_brush(
    canvas: &mut RgbaImage,
    points: &[Point2D],
    radius: f32,
    block_size: u32,
) {
    if points.is_empty() {
        return;
    }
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
    if min_x >= max_x || min_y >= max_y {
        return;
    }

    let gx0 = (min_x / bs) * bs;
    let gy0 = (min_y / bs) * bs;
    let gx_last = ((max_x - 1) / bs) * bs;
    let gy_last = ((max_y - 1) / bs) * bs;
    let nx = ((gx_last - gx0) / bs + 1) as usize;
    let ny = ((gy_last - gy0) / bs + 1) as usize;
    let mut cache = vec![None; nx * ny];

    for py in min_y..max_y {
        let fy = py as f32 + 0.5;
        let mut px = min_x;
        while px < max_x {
            if polyline_distance(points, px as f32 + 0.5, fy) > radius {
                px += 1;
                continue;
            }
            let gx = (px / bs) * bs;
            let gy = (py / bs) * bs;
            let ix = ((gx - gx0) / bs) as usize;
            let iy = ((gy - gy0) / bs) as usize;
            let color = {
                let slot = &mut cache[iy * nx + ix];
                if let Some(color) = *slot {
                    color
                } else {
                    let gx_end = (gx + bs).min(canvas.width());
                    let gy_end = (gy + bs).min(canvas.height());
                    let color = average_block_color(canvas, gx, gy, gx_end, gy_end);
                    *slot = Some(color);
                    color
                }
            };
            let start = px;
            px += 1;
            while px < max_x
                && (px / bs) * bs == gx
                && polyline_distance(points, px as f32 + 0.5, fy) <= radius
            {
                px += 1;
            }
            canvas.fill_span(start, py, px - start, color);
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
    if x0 >= x1 || y0 >= y1 {
        return RgbaColor::transparent();
    }
    let bytes = image.as_bytes();
    let stride = image.width() as usize * 4;
    let (mut sr, mut sg, mut sb, mut sa, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for py in y0..y1 {
        let row = py as usize * stride;
        let start = row + x0 as usize * 4;
        let end = row + x1 as usize * 4;
        for px in bytes[start..end].chunks_exact(4) {
            sr += u64::from(px[0]);
            sg += u64::from(px[1]);
            sb += u64::from(px[2]);
            sa += u64::from(px[3]);
            count += 1;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn brush_reuses_the_original_cell_average() {
        let mut canvas = RgbaImage::filled(4, 2, RgbaColor::rgb(0, 0, 0)).expect("image");
        let _ = canvas.set_pixel(1, 0, RgbaColor::rgb(100, 0, 0));
        let _ = canvas.set_pixel(0, 1, RgbaColor::rgb(0, 100, 0));
        let _ = canvas.set_pixel(1, 1, RgbaColor::rgb(0, 0, 100));
        apply_mosaic_brush(
            &mut canvas,
            &[Point2D::new(0.5, 0.5), Point2D::new(3.5, 0.5)],
            2.0,
            2,
        );
        let avg = RgbaColor::rgb(25, 25, 25);
        assert_eq!(canvas.pixel(0, 0), Some(avg));
        assert_eq!(canvas.pixel(1, 1), Some(avg));
        assert_eq!(canvas.pixel(2, 0), Some(RgbaColor::rgb(0, 0, 0)));
    }
}
