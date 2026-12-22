//! Handle-driven font scaling for text and callout annotations.

use crate::capture_math::ResizeHandle;
use crate::image_buf::RgbaImage;

use super::RasterTextBitmap;

/// Mutable text or callout fields updated by a handle drag.
pub(super) struct TextResizeTarget<'a> {
    pub x: &'a mut f32,
    pub y: &'a mut f32,
    pub text: &'a str,
    pub font_size: &'a mut f32,
    pub raster_bitmap: &'a mut Option<RasterTextBitmap>,
}

/// Scales text or callout glyphs so the dragged handle tracks the pointer.
///
/// Font size follows the bitmap (or measured) width/height change. The opposite
/// corner stays fixed. Live bilinear scaling is preview-only; shells re-rasterize
/// on mouse release.
///
/// # Arguments
/// * `target` - Mutable origin, string, font size, and bitmap.
/// * `handle` - Active resize handle.
/// * `dx` - Horizontal drag delta in pixels.
/// * `dy` - Vertical drag delta in pixels.
///
/// # Returns
/// * `()` - Mutates origin, font size, and bitmap in place.
///
/// # Errors / Exceptions
/// * None. Font size stays in `8.0..=200.0`, matching the editor size field.
///
/// # Examples
/// ```ignore
/// resize_text_box(target, handle, 12.0, 0.0);
/// ```
pub(super) fn resize_text_box(
    target: TextResizeTarget<'_>,
    handle: ResizeHandle,
    dx: f32,
    dy: f32,
) {
    let TextResizeTarget {
        x,
        y,
        text,
        font_size,
        raster_bitmap,
    } = target;
    let old_w = raster_bitmap.as_ref().map_or_else(
        || (text.chars().count().max(1) as f32) * (*font_size * 0.6),
        |b| b.width as f32,
    );
    let old_h = raster_bitmap
        .as_ref()
        .map_or_else(|| *font_size * 1.2, |b| b.height as f32);
    let new_w = match handle {
        ResizeHandle::TopLeft | ResizeHandle::Left | ResizeHandle::BottomLeft => {
            (old_w - dx).max(2.0)
        }
        ResizeHandle::TopRight | ResizeHandle::Right | ResizeHandle::BottomRight => {
            (old_w + dx).max(2.0)
        }
        _ => old_w,
    };
    let new_h = match handle {
        ResizeHandle::TopLeft | ResizeHandle::Top | ResizeHandle::TopRight => (old_h - dy).max(2.0),
        ResizeHandle::BottomLeft | ResizeHandle::Bottom | ResizeHandle::BottomRight => {
            (old_h + dy).max(2.0)
        }
        _ => old_h,
    };
    let sx = new_w / old_w.max(1.0);
    let sy = new_h / old_h.max(1.0);
    let ratio = match handle {
        ResizeHandle::Left | ResizeHandle::Right => sx,
        ResizeHandle::Top | ResizeHandle::Bottom => sy,
        ResizeHandle::Move
        | ResizeHandle::None
        | ResizeHandle::LineStart
        | ResizeHandle::LineEnd => return,
        _ if (sx - 1.0).abs() >= (sy - 1.0).abs() => sx,
        _ => sy,
    };
    if (ratio - 1.0).abs() < 0.001 {
        return;
    }
    let next = (*font_size * ratio).clamp(8.0, 200.0);
    let applied = next / (*font_size).max(0.01);
    if let Some(bmp) = raster_bitmap
        && (applied - 1.0).abs() > 0.01
    {
        let bw = ((bmp.width as f32) * applied).round().max(1.0) as u32;
        let bh = ((bmp.height as f32) * applied).round().max(1.0) as u32;
        if let Ok(image) = RgbaImage::new(bmp.width, bmp.height, bmp.rgba.to_vec())
            && let Ok(resized) = image.resize_bilinear(bw, bh)
        {
            bmp.width = resized.width();
            bmp.height = resized.height();
            bmp.rgba = std::sync::Arc::from(resized.as_bytes());
        }
    }
    let grown_w = raster_bitmap.as_ref().map_or_else(
        || (text.chars().count().max(1) as f32) * (next * 0.6),
        |b| b.width as f32,
    );
    let grown_h = raster_bitmap
        .as_ref()
        .map_or_else(|| next * 1.2, |b| b.height as f32);
    if matches!(
        handle,
        ResizeHandle::TopLeft | ResizeHandle::Left | ResizeHandle::BottomLeft
    ) {
        *x -= grown_w - old_w;
    }
    if matches!(
        handle,
        ResizeHandle::TopLeft | ResizeHandle::Top | ResizeHandle::TopRight
    ) {
        *y -= grown_h - old_h;
    }
    *font_size = next;
}
