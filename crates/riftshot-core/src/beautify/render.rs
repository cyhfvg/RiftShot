//! Beautified frame renderer.

use super::{BackdropFill, BeautifyConfig};
use crate::error::CoreResult;
use crate::image_buf::{RgbaColor, RgbaImage};

/// Renders `image` inside a padded, rounded, optionally shadowed backdrop.
///
/// # Arguments
/// * `image` - Screenshot to frame.
/// * `config` - Padding, corner radius, backdrop, shadow, and aspect preset.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Framed canvas.
///
/// # Errors / Exceptions
/// * Returns a core error when the canvas cannot be allocated.
///
/// # Examples
/// ```ignore
/// let framed = render_beautified(&shot, &BeautifyConfig::default())?;
/// ```
pub fn render_beautified(image: &RgbaImage, config: &BeautifyConfig) -> CoreResult<RgbaImage> {
    let pad = config.padding;
    let mut width = image.width().saturating_add(pad * 2).max(1);
    let mut height = image.height().saturating_add(pad * 2).max(1);
    if let Some(aspect) = config.aspect {
        let (rw, rh) = aspect.ratio();
        if u64::from(width) * u64::from(rh) > u64::from(height) * u64::from(rw) {
            height = u32::try_from((u64::from(width) * u64::from(rh) / u64::from(rw)).max(1))
                .unwrap_or(height);
        } else {
            width = u32::try_from((u64::from(height) * u64::from(rw) / u64::from(rh)).max(1))
                .unwrap_or(width);
        }
    }
    let bytes = vec![0u8; (width as usize) * (height as usize) * 4];
    let mut canvas = RgbaImage::new(width, height, bytes)?;
    fill_backdrop(&mut canvas, config.backdrop);
    let x = (width.saturating_sub(image.width())) / 2;
    let y = (height.saturating_sub(image.height())) / 2;
    if config.shadow {
        let shadow = RgbaColor::new(0, 0, 0, 60);
        for dy in 0..image.height().min(height.saturating_sub(y)) {
            for dx in 0..image.width().min(width.saturating_sub(x)) {
                canvas.blend_pixel_coverage(
                    (x + dx + 6) as i32,
                    (y + dy + 10) as i32,
                    shadow,
                    0.35,
                );
            }
        }
    }
    blit_rounded(&mut canvas, image, x, y, config.corner_radius);
    Ok(canvas)
}

fn fill_backdrop(canvas: &mut RgbaImage, fill: BackdropFill) {
    let h = canvas.height().max(1);
    for y in 0..canvas.height() {
        let color = match fill {
            BackdropFill::Solid(c) => c,
            BackdropFill::Vertical { top, bottom } => {
                lerp(top, bottom, y as f32 / (h - 1).max(1) as f32)
            }
        };
        for x in 0..canvas.width() {
            let _ = canvas.set_pixel(x, y, color);
        }
    }
}

fn lerp(a: RgbaColor, b: RgbaColor, t: f32) -> RgbaColor {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    RgbaColor::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

fn blit_rounded(canvas: &mut RgbaImage, image: &RgbaImage, x: u32, y: u32, radius: u32) {
    let r = radius.min(image.width() / 2).min(image.height() / 2) as f32;
    for sy in 0..image.height() {
        for sx in 0..image.width() {
            let fx = sx as f32 + 0.5;
            let fy = sy as f32 + 0.5;
            let cx = fx.clamp(r, image.width() as f32 - r);
            let cy = fy.clamp(r, image.height() as f32 - r);
            let dx = fx - cx;
            let dy = fy - cy;
            if dx * dx + dy * dy > r * r {
                continue;
            }
            if let Some(c) = image.pixel(sx, sy) {
                let _ = canvas.set_pixel(x + sx, y + sy, c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::beautify::BeautifyConfig;

    #[test]
    fn frames_with_padding_and_aspect() {
        let img = RgbaImage::filled(20, 10, RgbaColor::rgb(1, 2, 3)).expect("img");
        let framed = render_beautified(&img, &BeautifyConfig::default()).expect("frame");
        assert_eq!((framed.width(), framed.height()), (148, 138));
        let square = BeautifyConfig {
            padding: 5,
            corner_radius: 0,
            aspect: Some(crate::beautify::AspectPreset::Square),
            ..BeautifyConfig::default()
        };
        let out = render_beautified(&img, &square).expect("square");
        assert_eq!(out.width(), out.height());
    }
}
