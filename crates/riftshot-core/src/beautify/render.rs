//! Beautified frame renderer with rounded-rectangle SDF drop shadow and antialiased compositing.

use super::{BackdropFill, BeautifyConfig};
use crate::error::CoreResult;
use crate::image_buf::{RgbaColor, RgbaImage};

/// Vertical offset of the soft drop shadow in pixels.
const SHADOW_OFFSET_Y: f32 = 10.0;
/// Outer diffusion radius of the soft drop shadow in pixels.
const SHADOW_BLUR_RADIUS: f32 = 22.0;

/// Output canvas dimensions and centered inner screenshot origin produced by [`render_beautified`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BeautifyLayout {
    /// Framed output width in pixels.
    pub out_width: u32,
    /// Framed output height in pixels.
    pub out_height: u32,
    /// Horizontal offset (in output pixels) where the source screenshot top-left lands.
    pub content_x: u32,
    /// Vertical offset (in output pixels) where the source screenshot top-left lands.
    pub content_y: u32,
}

/// Computes the deterministic framed canvas dimensions and centered source origin for `config`.
///
/// # Arguments
/// * `src_w` - Source screenshot width in pixels.
/// * `src_h` - Source screenshot height in pixels.
/// * `config` - Beautify padding and optional target aspect ratio preset.
///
/// # Returns
/// * [`BeautifyLayout`] - Framed output dimensions and `(content_x, content_y)` inner origin.
///
/// # Errors / Exceptions
/// * None. Arithmetic uses saturating `u32`/`u64` operations.
///
/// # Examples
/// ```
/// use riftshot_core::beautify::{BeautifyConfig, compute_beautify_layout};
///
/// let layout = compute_beautify_layout(200, 100, &BeautifyConfig::default());
/// assert_eq!(layout.out_width, 328);
/// assert_eq!(layout.out_height, 228);
/// assert_eq!((layout.content_x, layout.content_y), (64, 64));
/// ```
#[must_use]
pub fn compute_beautify_layout(src_w: u32, src_h: u32, config: &BeautifyConfig) -> BeautifyLayout {
    let pad = config.padding;
    let mut width = src_w.saturating_add(pad.saturating_mul(2)).max(1);
    let mut height = src_h.saturating_add(pad.saturating_mul(2)).max(1);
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
    let content_x = width.saturating_sub(src_w) / 2;
    let content_y = height.saturating_sub(src_h) / 2;
    BeautifyLayout {
        out_width: width,
        out_height: height,
        content_x,
        content_y,
    }
}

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
/// * Returns a core error when the canvas dimensions exceed core limits or cannot be allocated.
///
/// # Examples
/// ```ignore
/// let framed = render_beautified(&shot, &BeautifyConfig::default())?;
/// ```
pub fn render_beautified(image: &RgbaImage, config: &BeautifyConfig) -> CoreResult<RgbaImage> {
    let layout = compute_beautify_layout(image.width(), image.height(), config);
    let mut canvas = RgbaImage::filled(
        layout.out_width,
        layout.out_height,
        RgbaColor::transparent(),
    )?;
    fill_backdrop(&mut canvas, config.backdrop);
    let x = layout.content_x;
    let y = layout.content_y;
    if config.shadow {
        draw_soft_rounded_shadow(
            &mut canvas,
            x,
            y,
            image.width(),
            image.height(),
            config.corner_radius,
        );
    }
    blit_rounded(&mut canvas, image, x, y, config.corner_radius);
    Ok(canvas)
}

/// Evaluates the signed distance from `(px, py)` to a centered axis-aligned rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `cx` - Rectangle center X.
/// * `cy` - Rectangle center Y.
/// * `half_w` - Half width of the rectangle.
/// * `half_h` - Half height of the rectangle.
/// * `radius` - Corner radius clamped to `min(half_w, half_h)`.
///
/// # Returns
/// * `f32` - Negative inside, zero on the boundary, positive outside.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let d = rounded_rect_sdf(50.0, 50.0, 50.0, 50.0, 40.0, 30.0, 12.0);
/// assert!(d < 0.0);
/// ```
fn rounded_rect_sdf(
    px: f32,
    py: f32,
    cx: f32,
    cy: f32,
    half_w: f32,
    half_h: f32,
    radius: f32,
) -> f32 {
    let r = radius.clamp(0.0, half_w.min(half_h));
    let qx = (px - cx).abs() - (half_w - r);
    let qy = (py - cy).abs() - (half_h - r);
    qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - r
}

/// Paints a smooth diffused rounded-rectangle drop shadow onto `canvas`.
///
/// # Arguments
/// * `canvas` - Target RGBA8 canvas with backdrop already filled.
/// * `x` - Left coordinate of the foreground image.
/// * `y` - Top coordinate of the foreground image.
/// * `w` - Foreground image width in pixels.
/// * `h` - Foreground image height in pixels.
/// * `corner_radius` - Corner radius matching the foreground image.
///
/// # Returns
/// * `()` - Blends shadow pixels in place.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// draw_soft_rounded_shadow(&mut canvas, 64, 64, 400, 300, 14);
/// ```
fn draw_soft_rounded_shadow(
    canvas: &mut RgbaImage,
    x: u32,
    y: u32,
    w: u32,
    h: u32,
    corner_radius: u32,
) {
    let half_w = w as f32 * 0.5;
    let half_h = h as f32 * 0.5;
    let cx = x as f32 + half_w;
    let cy = y as f32 + half_h + SHADOW_OFFSET_Y;
    let r = (corner_radius as f32).min(half_w).min(half_h);
    let blur = SHADOW_BLUR_RADIUS;

    let min_x = ((cx - half_w - blur).floor() as i32).max(0);
    let min_y = ((cy - half_h - blur).floor() as i32).max(0);
    let max_x = ((cx + half_w + blur).ceil() as i32).min(canvas.width() as i32 - 1);
    let max_y = ((cy + half_h + blur).ceil() as i32).min(canvas.height() as i32 - 1);
    let shadow_color = RgbaColor::new(0, 0, 0, 72);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d = rounded_rect_sdf(fx, fy, cx, cy, half_w, half_h, r);
            if d >= blur {
                continue;
            }
            let coverage = if d <= 0.0 {
                1.0
            } else {
                let t = 1.0 - (d / blur);
                let smooth = t * t * (3.0 - 2.0 * t);
                smooth * smooth
            };
            canvas.blend_pixel_coverage(px, py, shadow_color, coverage);
        }
    }
}

/// Fills `canvas` with a solid or vertical-gradient backdrop.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `fill` - Backdrop fill specification.
///
/// # Returns
/// * `()` - Writes backdrop pixels across the full canvas.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// fill_backdrop(&mut canvas, BackdropFill::Solid(RgbaColor::white()));
/// ```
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

/// Linearly interpolates two RGBA colors by `t` clamped to `0.0..=1.0`.
///
/// # Arguments
/// * `a` - Start color (`t = 0.0`).
/// * `b` - End color (`t = 1.0`).
/// * `t` - Interpolation factor.
///
/// # Returns
/// * `RgbaColor` - Interpolated RGBA8 color.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let mid = lerp(RgbaColor::black(), RgbaColor::white(), 0.5);
/// ```
fn lerp(a: RgbaColor, b: RgbaColor, t: f32) -> RgbaColor {
    let t = t.clamp(0.0, 1.0);
    let mix = |x: u8, y: u8| (f32::from(x) + (f32::from(y) - f32::from(x)) * t).round() as u8;
    RgbaColor::new(mix(a.r, b.r), mix(a.g, b.g), mix(a.b, b.b), mix(a.a, b.a))
}

/// Composites `image` onto `canvas` at `(x, y)` with antialiased rounded corners via alpha-over blending.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `image` - Foreground screenshot to composite.
/// * `x` - Left destination X coordinate.
/// * `y` - Top destination Y coordinate.
/// * `radius` - Corner radius in pixels.
///
/// # Returns
/// * `()` - Alpha-blends rounded foreground pixels onto `canvas`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// blit_rounded(&mut canvas, &shot, 64, 64, 14);
/// ```
fn blit_rounded(canvas: &mut RgbaImage, image: &RgbaImage, x: u32, y: u32, radius: u32) {
    let half_w = image.width() as f32 * 0.5;
    let half_h = image.height() as f32 * 0.5;
    let r = (radius as f32).min(half_w).min(half_h);
    for sy in 0..image.height() {
        let fy = sy as f32 + 0.5;
        for sx in 0..image.width() {
            let fx = sx as f32 + 0.5;
            let d = rounded_rect_sdf(fx, fy, half_w, half_h, half_w, half_h, r);
            let coverage = (0.5 - d).clamp(0.0, 1.0);
            if coverage <= 0.0 {
                continue;
            }
            if let Some(c) = image.pixel(sx, sy) {
                canvas.blend_pixel_coverage((x + sx) as i32, (y + sy) as i32, c, coverage);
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

    #[test]
    fn transparent_source_preserves_backdrop_and_rounded_corners_do_not_protrude_shadow() {
        let img = RgbaImage::filled(60, 60, RgbaColor::transparent()).expect("transparent");
        let cfg = BeautifyConfig {
            padding: 32,
            corner_radius: 20,
            backdrop: BackdropFill::Solid(RgbaColor::rgb(240, 240, 245)),
            shadow: true,
            aspect: None,
        };
        let framed = render_beautified(&img, &cfg).expect("framed");
        // Center pixel must stay opaque (backdrop visible through transparent source).
        let center = framed
            .pixel(framed.width() / 2, framed.height() / 2)
            .expect("center");
        assert_eq!(center.a, 255);
        // Far outer corner outside blur halo must be untouched solid backdrop.
        let corner = framed.pixel(0, 0).expect("corner");
        assert_eq!(corner, RgbaColor::rgb(240, 240, 245));
    }
}
