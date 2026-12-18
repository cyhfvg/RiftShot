//! Irreversible mosaic redaction.
//!
//! Each cell is an opaque tile from a fixed checkerboard. The tile is chosen
//! from the cell's grid position only. It is not a mean, minimum, maximum,
//! sample, or any other statistic of the pixels under that cell. A cell color
//! derived from those pixels keeps the stroke's light and dark layout, which a
//! known font can recover by rendering every glyph with the same function and
//! picking the closest match.

use super::Point2D;
use super::geometry::for_each_stroke_run;
use crate::image_buf::{RgbaColor, RgbaImage};

/// Dark tile of the fixed mosaic checkerboard (`48, 52, 58, 255`).
const MOSAIC_TILE_DARK: RgbaColor = RgbaColor::rgb(48, 52, 58);

/// Light tile of the fixed mosaic checkerboard (`186, 190, 196, 255`).
const MOSAIC_TILE_LIGHT: RgbaColor = RgbaColor::rgb(186, 190, 196);

/// Returns the opaque mosaic tile for the cell that contains `(cell_x, cell_y)`.
///
/// The color is a function of the cell column and row on a `block_size` grid.
/// Covered pixels are not an input.
///
/// # Arguments
/// * `cell_x` - X coordinate of any pixel in the cell, including the cell origin.
/// * `cell_y` - Y coordinate of any pixel in the cell, including the cell origin.
/// * `block_size` - Cell size in pixels. Values below `2` are treated as `2`.
///
/// # Returns
/// * [`RgbaColor`] - Opaque dark or light checkerboard tile for that cell.
///
/// # Errors / Exceptions
/// * None. This function does not read the image.
///
/// # Examples
/// ```ignore
/// let tile = mosaic_tile_color(0, 0, 8);
/// assert_eq!(tile, mosaic_tile_color(7, 7, 8));
/// ```
fn mosaic_tile_color(cell_x: u32, cell_y: u32, block_size: u32) -> RgbaColor {
    let bs = block_size.max(2);
    let col = cell_x / bs;
    let row = cell_y / bs;
    if (col + row) % 2 == 0 {
        MOSAIC_TILE_DARK
    } else {
        MOSAIC_TILE_LIGHT
    }
}

/// Applies irreversible mosaic redaction inside a rectangular region.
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
/// * `()` - Overwrites pixels inside the clipped rectangle with opaque tiles.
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
            let color = mosaic_tile_color(bx, by, bs);
            let span = cell_x_end - bx;
            for py in by..cell_y_end {
                canvas.fill_span(bx, py, span, color);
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
/// * `()` - Replaces covered pixels with the opaque tile of their aligned cell.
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
    let cw = canvas.width() as i32;
    let ch = canvas.height() as i32;
    let min_xi = ((min_xf - radius).floor() as i32).clamp(0, cw);
    let max_xi = ((max_xf + radius).ceil() as i32).clamp(0, cw);
    let min_yi = ((min_yf - radius).floor() as i32).clamp(0, ch);
    let max_yi = ((max_yf + radius).ceil() as i32).clamp(0, ch);
    if min_xi >= max_xi || min_yi >= max_yi {
        return;
    }
    let (min_x, max_x, min_y, max_y) = (min_xi as u32, max_xi as u32, min_yi as u32, max_yi as u32);

    for_each_stroke_run(
        points,
        radius,
        min_x,
        min_y,
        max_x,
        max_y,
        |py, mut start, end| {
            while start < end {
                let gx = (start / bs) * bs;
                let cell_end = (gx + bs).min(end);
                let color = mosaic_tile_color(gx, py, bs);
                canvas.fill_span(start, py, cell_end - start, color);
                start = cell_end;
            }
        },
    );
}

#[cfg(test)]
mod tests {
    use super::super::{AnnotationKind, AnnotationSession};
    use super::*;

    /// Integer mean RGBA of rectangle `[x0..x1, y0..y1)`.
    ///
    /// This is the content-derived block average the mosaic used to write.
    /// Tests use it only to prove the tile is not that average.
    ///
    /// # Arguments
    /// * `image` - Source image the mosaic must not sample.
    /// * `x0` - Inclusive left bound.
    /// * `y0` - Inclusive top bound.
    /// * `x1` - Exclusive right bound.
    /// * `y1` - Exclusive bottom bound.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Per-channel arithmetic mean, with integer division.
    ///
    /// # Errors / Exceptions
    /// * None. An empty region returns opaque black.
    ///
    /// # Examples
    /// ```ignore
    /// let mean = block_average(&img, 0, 0, 8, 8);
    /// ```
    fn block_average(image: &RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> RgbaColor {
        if x0 >= x1 || y0 >= y1 {
            return RgbaColor::black();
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
        RgbaColor::new(
            (sr / count) as u8,
            (sg / count) as u8,
            (sb / count) as u8,
            (sa / count) as u8,
        )
    }

    /// Fills an image so the red channel of source A and the green channel of source B
    /// cannot equal a mosaic tile.
    ///
    /// # Arguments
    /// * `width` - Image width in pixels.
    /// * `height` - Image height in pixels.
    /// * `red_source` - When `true`, red is `255` and green varies. Otherwise green is `24`.
    ///
    /// # Returns
    /// * [`RgbaImage`] - Opaque patterned image.
    ///
    /// # Errors / Exceptions
    /// * Panics if the image cannot be allocated. Test-only.
    ///
    /// # Examples
    /// ```ignore
    /// let image = patterned_source(32, 28, true);
    /// ```
    fn patterned_source(width: u32, height: u32, red_source: bool) -> RgbaImage {
        let mut image = RgbaImage::filled(width, height, RgbaColor::black()).expect("image");
        for y in 0..height {
            for x in 0..width {
                let color = if red_source {
                    RgbaColor::rgb(255, (x.wrapping_mul(3)) as u8, (y.wrapping_mul(5)) as u8)
                } else {
                    RgbaColor::rgb(
                        (x.wrapping_mul(7)) as u8,
                        24,
                        255u8.wrapping_sub((y.wrapping_mul(9)) as u8),
                    )
                };
                image.set_pixel(x, y, color);
            }
        }
        image
    }

    /// Burns one mosaic rectangle through the annotation session both shells use.
    ///
    /// # Arguments
    /// * `base` - Source image.
    /// * `x` - Left X coordinate.
    /// * `y` - Top Y coordinate.
    /// * `w` - Region width.
    /// * `h` - Region height.
    /// * `block_size` - Mosaic cell size passed to the annotation (`>= 8` so the
    ///   editor clamp does not change the grid).
    ///
    /// # Returns
    /// * [`RgbaImage`] - Composited image after the mosaic is burned in.
    ///
    /// # Errors / Exceptions
    /// * Panics if the annotation is rejected. Test-only.
    ///
    /// # Examples
    /// ```ignore
    /// let out = render_mosaic_rect(img, 1.0, 2.0, 19.0, 14.0, 8);
    /// ```
    fn render_mosaic_rect(
        base: RgbaImage,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        block_size: u32,
    ) -> RgbaImage {
        let mut session = AnnotationSession::new(base, 4);
        session
            .add_item(AnnotationKind::MosaicRect {
                x,
                y,
                width: w,
                height: h,
                block_size,
            })
            .expect("mosaic");
        session.render_composited()
    }

    #[test]
    fn mosaic_rect_is_identical_for_different_sources_and_not_a_block_average() {
        const W: u32 = 32;
        const H: u32 = 28;
        let source_a = patterned_source(W, H, true);
        let source_b = patterned_source(W, H, false);
        let (x, y, w, h) = (1.0_f32, 2.0_f32, 19.0_f32, 14.0_f32);
        let block_size = 8u32;

        let out_a = render_mosaic_rect(source_a.clone(), x, y, w, h, block_size);
        let out_b = render_mosaic_rect(source_b.clone(), x, y, w, h, block_size);
        let mut direct = source_a.clone();
        apply_mosaic_rect(&mut direct, x, y, w, h, block_size);
        assert_eq!(
            out_a, direct,
            "editor mosaic path and apply_mosaic_rect diverged"
        );

        let x0 = x.floor() as u32;
        let y0 = y.floor() as u32;
        let x1 = (x + w).ceil() as u32;
        let y1 = (y + h).ceil() as u32;
        let mut tiles = std::collections::BTreeSet::new();
        let mut by = y0;
        while by < y1 {
            let cell_y_end = (by + block_size).min(y1);
            let mut bx = x0;
            while bx < x1 {
                let cell_x_end = (bx + block_size).min(x1);
                let avg_a = block_average(&source_a, bx, by, cell_x_end, cell_y_end);
                let avg_b = block_average(&source_b, bx, by, cell_x_end, cell_y_end);
                assert_ne!(avg_a, avg_b);
                for py in by..cell_y_end {
                    for px in bx..cell_x_end {
                        let painted = out_a.pixel(px, py).expect("pixel");
                        assert_eq!(painted, out_b.pixel(px, py).expect("pixel"));
                        assert_eq!(painted.a, 255);
                        assert_ne!(painted, avg_a);
                        assert_ne!(painted, avg_b);
                        assert_ne!(painted, source_a.pixel(px, py).expect("source"));
                        tiles.insert((painted.r, painted.g, painted.b));
                    }
                }
                bx = cell_x_end;
            }
            by = cell_y_end;
        }
        assert!(
            tiles.len() >= 2,
            "masked region should stay a tiled mosaic, got {tiles:?}"
        );

        assert_eq!(out_a.pixel(0, 0), source_a.pixel(0, 0));
        assert_eq!(out_b.pixel(0, 0), source_b.pixel(0, 0));
        assert_ne!(out_a.pixel(0, 0), out_b.pixel(0, 0));
    }

    #[test]
    fn brush_tiles_ignore_covered_pixels() {
        const W: u32 = 16;
        const H: u32 = 16;
        let source_a = patterned_source(W, H, true);
        let source_b = patterned_source(W, H, false);
        let points = [Point2D::new(2.0, 8.0), Point2D::new(14.0, 8.0)];
        let block_size = 4u32;
        let mut out_a = source_a.clone();
        let mut out_b = source_b.clone();
        apply_mosaic_brush(&mut out_a, &points, 3.0, block_size);
        apply_mosaic_brush(&mut out_b, &points, 3.0, block_size);

        let mut covered = 0u32;
        let mut tiles = std::collections::BTreeSet::new();
        for y in 0..H {
            for x in 0..W {
                let painted_a = out_a.pixel(x, y).expect("pixel");
                let painted_b = out_b.pixel(x, y).expect("pixel");
                if painted_a == painted_b {
                    let gx = (x / block_size) * block_size;
                    let gy = (y / block_size) * block_size;
                    let avg_a = block_average(
                        &source_a,
                        gx,
                        gy,
                        (gx + block_size).min(W),
                        (gy + block_size).min(H),
                    );
                    let avg_b = block_average(
                        &source_b,
                        gx,
                        gy,
                        (gx + block_size).min(W),
                        (gy + block_size).min(H),
                    );
                    assert_eq!(painted_a.a, 255);
                    assert_ne!(painted_a, avg_a);
                    assert_ne!(painted_a, avg_b);
                    tiles.insert((painted_a.r, painted_a.g, painted_a.b));
                    covered += 1;
                } else {
                    assert_eq!(painted_a, source_a.pixel(x, y).expect("source"));
                    assert_eq!(painted_b, source_b.pixel(x, y).expect("source"));
                }
            }
        }
        assert!(covered > 0, "brush covered no pixels");
        assert!(
            tiles.len() >= 2,
            "brush should paint more than one tile, got {tiles:?}"
        );
    }

    #[test]
    fn negative_off_canvas_brush_does_not_underflow_or_mutate() {
        let mut canvas = RgbaImage::filled(16, 16, RgbaColor::rgb(12, 34, 56)).expect("image");
        let before = canvas.clone();
        apply_mosaic_brush(
            &mut canvas,
            &[Point2D::new(-50.0, -50.0), Point2D::new(-20.0, -20.0)],
            5.0,
            8,
        );
        assert_eq!(canvas, before);
    }
}
