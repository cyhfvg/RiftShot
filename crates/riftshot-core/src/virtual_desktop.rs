//! Cross-monitor virtual-desktop cropping for selections that straddle display boundaries.
//!
//! Each monitor contributes a frozen physical screenshot plus its logical bounds and DPI
//! scale factor. [`crop_virtual_desktop_selection`] composites the intersected regions onto a
//! single canvas sampled at the highest scale factor in play, so a selection crossing a Retina
//! and a 1080p monitor never loses sharpness on the `HiDPI` half.

use crate::capture_math::LogicalRect;
use crate::error::{CoreError, CoreResult};
use crate::image_buf::{RgbaColor, RgbaImage};

/// Descriptor for one physical monitor participating in a multi-monitor virtual desktop capture.
#[derive(Debug, Clone)]
pub struct MonitorFrame<'a> {
    /// Monitor bounds in global virtual-desktop logical coordinates (points / DIPs).
    pub logical_bounds: LogicalRect,
    /// Backing pixel scale factor (`1.0`, `1.5`, `2.0`, etc.).
    pub scale_factor: f64,
    /// Frozen physical RGBA8 screenshot captured from this monitor.
    pub image: &'a RgbaImage,
}

/// Crops a selection rectangle that may span across two or more monitors with differing DPI scales.
///
/// Renders onto a unified canvas scaled to the maximum `scale_factor` among intersected monitors so
/// `HiDPI` text never loses sharpness when a selection straddles a `Retina` + 1080p boundary.
///
/// Regions are sampled with bilinear interpolation when a monitor's scale factor is below the
/// target scale. Monitors that do not intersect the selection are ignored, and intersected
/// monitors that lie only partially inside the selection contribute just their overlapping part.
///
/// # Arguments
/// * `selection` - Selection rectangle in global virtual-desktop logical coordinates.
/// * `monitors` - Frozen monitor frames covering the desktop topology.
///
/// # Returns
/// * [`CoreResult<RgbaImage>`] - Seamlessly composited RGBA8 crop across monitor boundaries.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptySelection`] when `selection` has non-positive width or height.
/// * Returns [`CoreError::EmptySelection`] when `selection` does not intersect any monitor.
/// * Returns [`CoreError::InvalidScaleFactor`] when a participating monitor scale is not finite
///   and strictly positive.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::LogicalRect;
/// use riftshot_core::image_buf::RgbaImage;
/// use riftshot_core::virtual_desktop::{MonitorFrame, crop_virtual_desktop_selection};
///
/// let left = RgbaImage::filled(1920, 1080, riftshot_core::image_buf::RgbaColor::white()).unwrap();
/// let right = RgbaImage::filled(1920, 1080, riftshot_core::image_buf::RgbaColor::black()).unwrap();
/// let monitors = [
///     MonitorFrame {
///         logical_bounds: LogicalRect::new(0.0, 0.0, 1920.0, 1080.0),
///         scale_factor: 1.0,
///         image: &left,
///     },
///     MonitorFrame {
///         logical_bounds: LogicalRect::new(1920.0, 0.0, 1920.0, 1080.0),
///         scale_factor: 1.0,
///         image: &right,
///     },
/// ];
/// let selection = LogicalRect::new(1800.0, 100.0, 240.0, 200.0);
/// let out = crop_virtual_desktop_selection(selection, &monitors).unwrap();
/// assert_eq!((out.width(), out.height()), (240, 200));
/// ```
pub fn crop_virtual_desktop_selection(
    selection: LogicalRect,
    monitors: &[MonitorFrame<'_>],
) -> CoreResult<RgbaImage> {
    if !selection.x.is_finite()
        || !selection.y.is_finite()
        || !selection.width.is_finite()
        || !selection.height.is_finite()
    {
        return Err(CoreError::InvalidArgument {
            detail: "selection coordinates must be finite".to_string(),
        });
    }
    if selection.width <= 0.0 || selection.height <= 0.0 {
        return Err(CoreError::EmptySelection);
    }

    let sel_x1 = selection.x + selection.width;
    let sel_y1 = selection.y + selection.height;

    let mut target_scale: f64 = 0.0;
    let mut any = false;
    for monitor in monitors {
        let b = monitor.logical_bounds;
        if !b.x.is_finite()
            || !b.y.is_finite()
            || !b.width.is_finite()
            || !b.height.is_finite()
            || b.width <= 0.0
            || b.height <= 0.0
        {
            return Err(CoreError::InvalidArgument {
                detail: "monitor logical bounds must be finite and positive".to_string(),
            });
        }
        if !monitor.scale_factor.is_finite() || monitor.scale_factor <= 0.0 {
            return Err(CoreError::InvalidScaleFactor {
                scale: monitor.scale_factor,
            });
        }
        if intersect_area(selection, sel_x1, sel_y1, monitor.logical_bounds) > 0.0 {
            any = true;
            if monitor.scale_factor > target_scale {
                target_scale = monitor.scale_factor;
            }
        }
    }
    if !any {
        return Err(CoreError::EmptySelection);
    }

    let out_w_f = (selection.width * target_scale).round();
    let out_h_f = (selection.height * target_scale).round();
    if !out_w_f.is_finite()
        || !out_h_f.is_finite()
        || out_w_f > f64::from(u32::MAX)
        || out_h_f > f64::from(u32::MAX)
    {
        return Err(CoreError::InvalidDimensions {
            width: 0,
            height: 0,
        });
    }
    let out_width = (out_w_f as u32).max(1);
    let out_height = (out_h_f as u32).max(1);
    crate::codec::validate_decode_dimensions(out_width, out_height)?;
    let mut canvas = RgbaImage::transparent(out_width, out_height)?;

    for monitor in monitors {
        let bounds = monitor.logical_bounds;
        let ix0 = selection.x.max(bounds.x);
        let iy0 = selection.y.max(bounds.y);
        let ix1 = sel_x1.min(bounds.x + bounds.width);
        let iy1 = sel_y1.min(bounds.y + bounds.height);
        if ix1 <= ix0 || iy1 <= iy0 {
            continue;
        }

        let dest_x0 = ((ix0 - selection.x) * target_scale).floor() as i64;
        let dest_y0 = ((iy0 - selection.y) * target_scale).floor() as i64;
        let dest_x1 = ((ix1 - selection.x) * target_scale).ceil() as i64;
        let dest_y1 = ((iy1 - selection.y) * target_scale).ceil() as i64;

        for dy in dest_y0..dest_y1 {
            if dy < 0 || dy >= i64::from(canvas.height()) {
                continue;
            }
            for dx in dest_x0..dest_x1 {
                if dx < 0 || dx >= i64::from(canvas.width()) {
                    continue;
                }
                let logical_x = selection.x + (dx as f64 + 0.5) / target_scale;
                let logical_y = selection.y + (dy as f64 + 0.5) / target_scale;
                if logical_x < ix0 || logical_x >= ix1 || logical_y < iy0 || logical_y >= iy1 {
                    continue;
                }
                let color = sample_bilinear(
                    monitor.image,
                    bounds,
                    monitor.scale_factor,
                    logical_x,
                    logical_y,
                );
                canvas.set_pixel(dx as u32, dy as u32, color);
            }
        }
    }

    Ok(canvas)
}

/// Returns the positive area shared by `selection` and `bounds`, or `0.0` when disjoint.
///
/// # Arguments
/// * `selection` - Selection rectangle.
/// * `sel_x1` - Precomputed right edge of `selection`.
/// * `sel_y1` - Precomputed bottom edge of `selection`.
/// * `bounds` - Candidate monitor bounds.
///
/// # Returns
/// * `f64` - Intersection area in logical points squared (`0.0` when disjoint).
///
/// # Errors / Exceptions
/// * None. Pure arithmetic.
///
/// # Examples
/// ```ignore
/// let area = intersect_area(LogicalRect::new(0.0, 0.0, 10.0, 10.0), 10.0, 10.0, LogicalRect::new(5.0, 5.0, 10.0, 10.0));
/// assert_eq!(area, 25.0);
/// ```
fn intersect_area(selection: LogicalRect, sel_x1: f64, sel_y1: f64, bounds: LogicalRect) -> f64 {
    let w = sel_x1.min(bounds.x + bounds.width) - selection.x.max(bounds.x);
    let h = sel_y1.min(bounds.y + bounds.height) - selection.y.max(bounds.y);
    if w <= 0.0 || h <= 0.0 { 0.0 } else { w * h }
}

/// Bilinearly samples a monitor's physical pixels at a virtual-desktop logical point.
///
/// # Arguments
/// * `image` - Frozen physical screenshot of the monitor.
/// * `bounds` - Monitor bounds in logical coordinates.
/// * `scale_factor` - Monitor backing scale factor.
/// * `logical_x` - Sample X in logical coordinates.
/// * `logical_y` - Sample Y in logical coordinates.
///
/// # Returns
/// * [`RgbaColor`] - Interpolated pixel, edge-clamped to the image.
///
/// # Errors / Exceptions
/// * None. Out-of-range samples clamp to the nearest valid pixel.
///
/// # Examples
/// ```ignore
/// let c = sample_bilinear(&img, LogicalRect::new(0.0, 0.0, 100.0, 100.0), 2.0, 10.0, 10.0);
/// ```
fn sample_bilinear(
    image: &RgbaImage,
    bounds: LogicalRect,
    scale_factor: f64,
    logical_x: f64,
    logical_y: f64,
) -> RgbaColor {
    let max_x = image.width().saturating_sub(1) as f64;
    let max_y = image.height().saturating_sub(1) as f64;
    let u = ((logical_x - bounds.x) * scale_factor - 0.5).clamp(0.0, max_x);
    let v = ((logical_y - bounds.y) * scale_factor - 0.5).clamp(0.0, max_y);
    let x0 = u.floor() as u32;
    let y0 = v.floor() as u32;
    let x1 = (x0 + 1).min(max_x as u32);
    let y1 = (y0 + 1).min(max_y as u32);
    let fx = u - f64::from(x0);
    let fy = v - f64::from(y0);

    let p00 = image.pixel(x0, y0).unwrap_or(RgbaColor::transparent());
    let p10 = image.pixel(x1, y0).unwrap_or(p00);
    let p01 = image.pixel(x0, y1).unwrap_or(p00);
    let p11 = image.pixel(x1, y1).unwrap_or(p00);
    let mix = |a: u8, b: u8, c: u8, d: u8| -> u8 {
        let top = f64::from(a) * (1.0 - fx) + f64::from(b) * fx;
        let bottom = f64::from(c) * (1.0 - fx) + f64::from(d) * fx;
        (top * (1.0 - fy) + bottom * fy).round().clamp(0.0, 255.0) as u8
    };
    RgbaColor::new(
        mix(p00.r, p10.r, p01.r, p11.r),
        mix(p00.g, p10.g, p01.g, p11.g),
        mix(p00.b, p10.b, p01.b, p11.b),
        mix(p00.a, p10.a, p01.a, p11.a),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn straddling_selection_stitches_both_monitors() {
        let left = RgbaImage::filled(100, 100, RgbaColor::new(255, 0, 0, 255)).expect("left");
        let right = RgbaImage::filled(100, 100, RgbaColor::new(0, 0, 255, 255)).expect("right");
        let monitors = [
            MonitorFrame {
                logical_bounds: LogicalRect::new(0.0, 0.0, 100.0, 100.0),
                scale_factor: 1.0,
                image: &left,
            },
            MonitorFrame {
                logical_bounds: LogicalRect::new(100.0, 0.0, 100.0, 100.0),
                scale_factor: 1.0,
                image: &right,
            },
        ];
        let out =
            crop_virtual_desktop_selection(LogicalRect::new(80.0, 10.0, 40.0, 20.0), &monitors)
                .expect("crop");
        assert_eq!((out.width(), out.height()), (40, 20));
        let left_pixel = out.pixel(5, 10).expect("left half");
        assert_eq!((left_pixel.r, left_pixel.b), (255, 0));
        let right_pixel = out.pixel(35, 10).expect("right half");
        assert_eq!((right_pixel.r, right_pixel.b), (0, 255));
    }

    #[test]
    fn hidpi_monitor_upscales_shared_canvas() {
        let retina = RgbaImage::filled(200, 200, RgbaColor::white()).expect("retina");
        let hd = RgbaImage::filled(100, 200, RgbaColor::white()).expect("hd");
        let monitors = [
            MonitorFrame {
                logical_bounds: LogicalRect::new(0.0, 0.0, 100.0, 100.0),
                scale_factor: 2.0,
                image: &retina,
            },
            MonitorFrame {
                logical_bounds: LogicalRect::new(100.0, 0.0, 100.0, 100.0),
                scale_factor: 1.0,
                image: &hd,
            },
        ];
        let out =
            crop_virtual_desktop_selection(LogicalRect::new(0.0, 0.0, 200.0, 100.0), &monitors)
                .expect("crop");
        assert_eq!((out.width(), out.height()), (400, 200));
    }

    #[test]
    fn disjoint_selection_is_rejected() {
        let image = RgbaImage::filled(10, 10, RgbaColor::white()).expect("image");
        let monitors = [MonitorFrame {
            logical_bounds: LogicalRect::new(0.0, 0.0, 10.0, 10.0),
            scale_factor: 1.0,
            image: &image,
        }];
        let err =
            crop_virtual_desktop_selection(LogicalRect::new(50.0, 50.0, 10.0, 10.0), &monitors)
                .expect_err("must reject");
        assert!(matches!(err, CoreError::EmptySelection));
    }

    #[test]
    fn non_finite_and_oversized_virtual_desktop_selections_are_rejected() {
        let image = RgbaImage::filled(10, 10, RgbaColor::white()).expect("image");
        let monitors = [MonitorFrame {
            logical_bounds: LogicalRect::new(0.0, 0.0, 100.0, 100.0),
            scale_factor: 1.0,
            image: &image,
        }];
        assert!(
            crop_virtual_desktop_selection(LogicalRect::new(f64::NAN, 0.0, 10.0, 10.0), &monitors)
                .is_err()
        );
        assert!(
            crop_virtual_desktop_selection(
                LogicalRect::new(0.0, 0.0, f64::INFINITY, 10.0),
                &monitors
            )
            .is_err()
        );
        let err = crop_virtual_desktop_selection(
            LogicalRect::new(0.0, 0.0, 50_000.0, 50_000.0),
            &monitors,
        )
        .expect_err("oversized selection must fail");
        assert!(matches!(err, CoreError::InvalidDimensions { .. }));
    }
}
