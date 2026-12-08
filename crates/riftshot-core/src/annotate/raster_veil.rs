//! Spotlight, mask, circle, and RGBA blit rasterization helpers.

use crate::image_buf::{RgbaColor, RgbaImage};

use super::AnnotationKind;
use super::raster::rasterize_kind;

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
pub(super) fn draw_spotlight(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    mask_color: RgbaColor,
) {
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
    let Some(&(_, _, _, _, veil)) = regions.iter().max_by_key(|(_, _, _, _, c)| c.a) else {
        return;
    };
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
    let first_spotlight = items
        .iter()
        .position(|item| matches!(item.kind, AnnotationKind::Spotlight { .. }));
    let Some(veil_pos) = first_spotlight else {
        for item in items {
            rasterize_kind(canvas, base, &item.kind);
        }
        return;
    };
    for item in &items[..veil_pos] {
        rasterize_kind(canvas, base, &item.kind);
    }
    let spotlights: Vec<(f32, f32, f32, f32, RgbaColor)> = items
        .iter()
        .filter_map(|item| match item.kind {
            AnnotationKind::Spotlight {
                x,
                y,
                width,
                height,
                mask_color,
            } => Some((x, y, width, height, mask_color)),
            _ => None,
        })
        .collect();
    draw_spotlights_union(canvas, &spotlights);
    for item in &items[(veil_pos + 1)..] {
        if !matches!(item.kind, AnnotationKind::Spotlight { .. }) {
            rasterize_kind(canvas, base, &item.kind);
        }
    }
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
pub(super) fn draw_mask(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    mask_color: RgbaColor,
) {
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
pub(super) fn draw_filled_circle(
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
pub(super) fn blit_rgba_clipped(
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
