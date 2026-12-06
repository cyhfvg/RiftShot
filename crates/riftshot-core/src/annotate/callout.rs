//! Callout speech-bubble geometry: style presets, tail base computation, and
//! triangle rasterization shared by the annotation compositor.
use crate::image_buf::{RgbaColor, RgbaImage};
use serde::{Deserialize, Serialize};

use super::Point2D;

/// Visual background treatment shared by `Text` and `Callout` annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum TextBoxStyle {
    /// Transparent background with subtle high-contrast text halo.
    #[default]
    TransparentHalo,
    /// Solid accent pill with high-contrast foreground text.
    SolidPill,
    /// Crisp white card with a hairline border.
    LightCard,
}

impl TextBoxStyle {
    /// Returns the fill color painted behind the text box.
    ///
    /// # Arguments
    /// * `explicit` - Optional user-chosen background color.
    ///
    /// # Returns
    /// * `RgbaColor` - Fill color for the bubble body.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let fill = TextBoxStyle::SolidPill.fill(None);
    /// ```
    pub const fn fill(self, explicit: Option<RgbaColor>) -> RgbaColor {
        match self {
            TextBoxStyle::TransparentHalo => RgbaColor::new(0, 0, 0, 0),
            TextBoxStyle::SolidPill => match explicit {
                Some(c) => c,
                None => RgbaColor::new(0, 102, 204, 255),
            },
            TextBoxStyle::LightCard => RgbaColor::white(),
        }
    }

    /// Returns the optional hairline border color for the bubble body.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Option<RgbaColor>` - Border color, or `None` when the style has no border.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// assert_eq!(TextBoxStyle::LightCard.border(), Some(RgbaColor::rgb(210, 210, 215)));
    /// ```
    #[must_use]
    pub const fn border(self) -> Option<RgbaColor> {
        match self {
            TextBoxStyle::LightCard => Some(RgbaColor::rgb(210, 210, 215)),
            _ => None,
        }
    }
}

/// Computes the triangular pointer base vertices on `box_rect` pointing toward `tail_tip`.
///
/// The base segment is clamped away from the rounded corners so the tail joins the
/// bubble seamlessly; returns `None` when `tail_tip` lies inside `box_rect`.
///
/// # Arguments
/// * `box_rect` - Bubble body rectangle `(x, y, width, height)` in image pixels.
/// * `corner_radius` - Bubble corner radius in pixels.
/// * `tail_tip` - Target point the callout arrow points at.
/// * `base_width` - Width of the tail attachment along the bubble edge.
///
/// # Returns
/// * `Option<(Point2D, Point2D)>` - Two base attachment points, or `None` when hidden.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{Point2D, TextBoxStyle};
/// use riftshot_core::annotate::compute_callout_tail_base;
///
/// let base = compute_callout_tail_base((100.0, 100.0, 160.0, 60.0), 8.0, Point2D::new(50.0, 130.0), 16.0);
/// assert!(base.is_some());
/// assert_eq!(TextBoxStyle::SolidPill.fill(None).a, 255);
/// ```
#[must_use]
pub fn compute_callout_tail_base(
    box_rect: (f32, f32, f32, f32),
    corner_radius: f32,
    tail_tip: Point2D,
    base_width: f32,
) -> Option<(Point2D, Point2D)> {
    let (x0, y0, w, h) = box_rect;
    let x1 = x0 + w;
    let y1 = y0 + h;
    if tail_tip.x > x0 && tail_tip.x < x1 && tail_tip.y > y0 && tail_tip.y < y1 {
        return None;
    }
    let cr = corner_radius.max(0.0);
    let bw = base_width.max(4.0);
    let half = bw * 0.5;
    if tail_tip.x <= x0 || tail_tip.x >= x1 {
        // Tail attaches to a vertical edge (left or right).
        let xe = if tail_tip.x <= x0 { x0 } else { x1 };
        let lo = y0 + cr;
        let hi = (y1 - cr).max(lo);
        let mut cy = tail_tip.y;
        if hi - lo < bw {
            let usable = (hi - lo).max(0.0);
            cy = lo + usable * 0.5;
            return Some((
                Point2D::new(xe, cy - usable * 0.5),
                Point2D::new(xe, cy + usable * 0.5),
            ));
        }
        cy = cy.clamp(lo + half, hi - half);
        Some((Point2D::new(xe, cy - half), Point2D::new(xe, cy + half)))
    } else {
        // Tail attaches to a horizontal edge (top or bottom).
        let ye = if tail_tip.y <= y0 { y0 } else { y1 };
        let lo = x0 + cr;
        let hi = (x1 - cr).max(lo);
        let mut cx = tail_tip.x;
        if hi - lo < bw {
            let usable = (hi - lo).max(0.0);
            cx = lo + usable * 0.5;
            return Some((
                Point2D::new(cx - usable * 0.5, ye),
                Point2D::new(cx + usable * 0.5, ye),
            ));
        }
        cx = cx.clamp(lo + half, hi - half);
        Some((Point2D::new(cx - half, ye), Point2D::new(cx + half, ye)))
    }
}

/// Fills the triangular callout tail `(a, b, tip)` onto `canvas` with `color`.
///
/// Uses edge-function coverage so the tail joins the bubble body anti-aliased.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `a` - First base vertex in pixels.
/// * `b` - Second base vertex in pixels.
/// * `tip` - Tail apex point in pixels.
/// * `color` - Solid fill color.
///
/// # Returns
/// * `()` - Paints the triangle in place.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped cleanly.
///
/// # Examples
/// ```ignore
/// fill_callout_tail(&mut canvas, p0, p1, tip, RgbaColor::white());
/// ```
pub fn fill_callout_tail(
    canvas: &mut RgbaImage,
    a: Point2D,
    b: Point2D,
    tip: Point2D,
    color: RgbaColor,
) {
    let (x0, y0) = (
        a.x.min(b.x).min(tip.x).floor() as i32,
        a.y.min(b.y).min(tip.y).floor() as i32,
    );
    let (x1, y1) = (
        (a.x.max(b.x).max(tip.x).ceil() as i32) + 1,
        (a.y.max(b.y).max(tip.y).ceil() as i32) + 1,
    );
    let (aw, ah) = (canvas.width(), canvas.height());
    for py in y0..y1 {
        for px in x0..x1 {
            if px < 0 || py < 0 || (px as i64) >= (aw as i64) || (py as i64) >= (ah as i64) {
                continue;
            }
            let p = Point2D::new(px as f32 + 0.5, py as f32 + 0.5);
            let e0 = (b.x - a.x) * (p.y - a.y) - (b.y - a.y) * (p.x - a.x);
            let e1 = (tip.x - b.x) * (p.y - b.y) - (tip.y - b.y) * (p.x - b.x);
            let e2 = (a.x - tip.x) * (p.y - tip.y) - (a.y - tip.y) * (p.x - tip.x);
            let (d0, d1, d2) = (e0, e1, e2);
            let inside =
                (d0 >= 0.0 && d1 >= 0.0 && d2 >= 0.0) || (d0 <= 0.0 && d1 <= 0.0 && d2 <= 0.0);
            if !inside {
                continue;
            }
            // 1x1-pixel-wide edge fade for anti-aliasing.
            let fade = 1.0f32 - (e0.abs().min(e1.abs()).min(e2.abs())).min(1.0);
            canvas.blend_pixel_coverage(px, py, color, fade);
        }
    }
}
