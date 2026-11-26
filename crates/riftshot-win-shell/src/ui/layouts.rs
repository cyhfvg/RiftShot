//! Viewport projection, aspect-ratio fitting, and responsive window band layouts for Editor and Stitcher.

use super::{UiRect, scale_for_dpi};

/// Scrollable & centered viewport projection between editor canvas pixels and image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasViewport {
    /// Image top-left X coordinate inside the canvas client area.
    pub origin_x: i32,
    /// Image top-left Y coordinate inside the canvas client area.
    pub origin_y: i32,
    /// Clamped horizontal scroll position in pixels.
    pub scroll_x: i32,
    /// Clamped vertical scroll position in pixels.
    pub scroll_y: i32,
    /// Maximum horizontal scroll position (`0` when image fits horizontally).
    pub max_scroll_x: i32,
    /// Maximum vertical scroll position (`0` when image fits vertically).
    pub max_scroll_y: i32,
    /// Total scrollable content width (`img_w + 2 * pad`).
    pub content_w: i32,
    /// Total scrollable content height (`img_h + 2 * pad`).
    pub content_h: i32,
}

impl CanvasViewport {
    /// Computes viewport origin and scroll bounds for an image displayed inside a canvas client area.
    ///
    /// Centers the image automatically along any axis that fits within the viewport; otherwise anchors
    /// it with `pad` margin and exposes scroll range `0..=max_scroll`.
    ///
    /// # Arguments
    /// * `client_w` - Canvas client width in pixels.
    /// * `client_h` - Canvas client height in pixels.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `scroll_x` - Requested horizontal scroll offset.
    /// * `scroll_y` - Requested vertical scroll offset.
    /// * `pad` - Visual margin around the image in pixels.
    ///
    /// # Returns
    /// * [`CanvasViewport`] - Clamped scroll positions and image origin.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible projection math.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// // Small image centers inside 800x600 viewport
    /// let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 16);
    /// assert_eq!((vp.origin_x, vp.origin_y), (200, 200));
    /// assert_eq!((vp.max_scroll_x, vp.max_scroll_y), (0, 0));
    ///
    /// // Large image scrolls cleanly
    /// let vp2 = CanvasViewport::compute(500, 400, 1000, 800, 120, 50, 16);
    /// assert_eq!(vp2.origin_x, 16 - 120);
    /// assert_eq!(vp2.max_scroll_x, 1032 - 500);
    /// ```
    #[must_use]
    pub fn compute(
        client_w: i32,
        client_h: i32,
        img_w: i32,
        img_h: i32,
        scroll_x: i32,
        scroll_y: i32,
        pad: i32,
    ) -> Self {
        let cw = client_w.max(1);
        let ch = client_h.max(1);
        let iw = img_w.max(1);
        let ih = img_h.max(1);
        let p = pad.max(0);

        let content_w = iw.saturating_add(p.saturating_mul(2));
        let content_h = ih.saturating_add(p.saturating_mul(2));
        let max_scroll_x = (content_w - cw).max(0);
        let max_scroll_y = (content_h - ch).max(0);
        let clamped_sx = scroll_x.clamp(0, max_scroll_x);
        let clamped_sy = scroll_y.clamp(0, max_scroll_y);

        let origin_x = if max_scroll_x == 0 {
            (cw - iw) / 2
        } else {
            p - clamped_sx
        };
        let origin_y = if max_scroll_y == 0 {
            (ch - ih) / 2
        } else {
            p - clamped_sy
        };

        Self {
            origin_x,
            origin_y,
            scroll_x: clamped_sx,
            scroll_y: clamped_sy,
            max_scroll_x,
            max_scroll_y,
            content_w,
            content_h,
        }
    }

    /// Converts canvas client pixel coordinates to image pixel coordinates.
    ///
    /// # Arguments
    /// * `&self` - Active viewport.
    /// * `sx` - Canvas client X coordinate.
    /// * `sy` - Canvas client Y coordinate.
    ///
    /// # Returns
    /// * `(f32, f32)` - Image-space `(x, y)` coordinates.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible translation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 16);
    /// assert_eq!(vp.screen_to_image(250, 230), (50.0, 30.0));
    /// ```
    #[must_use]
    pub fn screen_to_image(&self, sx: i32, sy: i32) -> (f32, f32) {
        ((sx - self.origin_x) as f32, (sy - self.origin_y) as f32)
    }

    /// Converts image pixel coordinates back into canvas client coordinates.
    ///
    /// # Arguments
    /// * `&self` - Active viewport.
    /// * `ix` - Image X coordinate.
    /// * `iy` - Image Y coordinate.
    ///
    /// # Returns
    /// * `(i32, i32)` - Canvas client `(x, y)` pixels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible translation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 16);
    /// assert_eq!(vp.image_to_screen(50.0, 30.0), (250, 230));
    /// ```
    #[must_use]
    pub fn image_to_screen(&self, ix: f32, iy: f32) -> (i32, i32) {
        (
            ix.round() as i32 + self.origin_x,
            iy.round() as i32 + self.origin_y,
        )
    }
}

/// Computes an aspect-ratio-preserving centered destination rectangle fitting `(img_w, img_h)` inside `container`.
///
/// Images smaller than the padded container are rendered at 1:1 native scale without upscaling;
/// larger images are scaled down proportionally.
///
/// # Arguments
/// * `container` - Available preview area rectangle.
/// * `img_w` - Source image width in pixels.
/// * `img_h` - Source image height in pixels.
/// * `pad` - Inner margin around the preview image in pixels.
///
/// # Returns
/// * [`UiRect`] - Centered destination rectangle inside `container`.
///
/// # Errors / Exceptions
/// * None. Returns an empty rectangle if inputs are zero.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::{UiRect, fit_aspect_rect};
///
/// let dst = fit_aspect_rect(UiRect::new(0, 0, 420, 220), 800, 400, 10);
/// assert_eq!(dst, UiRect::new(10, 10, 400, 200));
/// ```
#[must_use]
pub fn fit_aspect_rect(container: UiRect, img_w: u32, img_h: u32, pad: i32) -> UiRect {
    if img_w == 0 || img_h == 0 || container.width <= 0 || container.height <= 0 {
        return UiRect::new(container.x, container.y, 0, 0);
    }
    let inner = container.inset(pad.max(0), pad.max(0));
    if inner.width <= 0 || inner.height <= 0 {
        return UiRect::new(container.x, container.y, 0, 0);
    }
    let scale_x = f64::from(inner.width) / f64::from(img_w);
    let scale_y = f64::from(inner.height) / f64::from(img_h);
    let scale = scale_x.min(scale_y).min(1.0);
    let dst_w = (f64::from(img_w) * scale).round().max(1.0) as i32;
    let dst_h = (f64::from(img_h) * scale).round().max(1.0) as i32;
    let dx = inner.x + (inner.width - dst_w) / 2;
    let dy = inner.y + (inner.height - dst_h) / 2;
    UiRect::new(dx, dy, dst_w, dst_h)
}

/// Top-level vertical band layout for the Windows `FastStone`-style annotation editor window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorLayout {
    /// Top tool & style bar area.
    pub top_bar: UiRect,
    /// Center scrollable image canvas area.
    pub canvas: UiRect,
    /// Bottom history, status, and export action bar area.
    pub bottom_bar: UiRect,
}

impl EditorLayout {
    /// Computes the responsive three-band layout for an editor client area of size `(width, height)`.
    ///
    /// Automatically uses a taller two-row top toolbar if the window is narrow so every button stays
    /// visible and clickable.
    ///
    /// # Arguments
    /// * `width` - Editor window client width in pixels.
    /// * `height` - Editor window client height in pixels.
    /// * `dpi` - Effective window DPI.
    ///
    /// # Returns
    /// * [`EditorLayout`] - Top toolbar, center canvas, and bottom action bar bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible layout calculation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::EditorLayout;
    ///
    /// let layout = EditorLayout::compute(1080, 720, 96);
    /// assert_eq!(layout.top_bar.y, 0);
    /// assert_eq!(layout.canvas.y, layout.top_bar.bottom());
    /// assert_eq!(layout.bottom_bar.bottom(), 720);
    /// ```
    #[must_use]
    pub fn compute(width: i32, height: i32, dpi: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let single_row_threshold = scale_for_dpi(960, dpi);
        let top_h = if w >= single_row_threshold {
            scale_for_dpi(42, dpi)
        } else {
            scale_for_dpi(76, dpi)
        };
        let bottom_h = scale_for_dpi(44, dpi);
        let canvas_h = (h - top_h - bottom_h).max(1);

        Self {
            top_bar: UiRect::new(0, 0, w, top_h),
            canvas: UiRect::new(0, top_h, w, canvas_h),
            bottom_bar: UiRect::new(0, top_h + canvas_h, w, (h - top_h - canvas_h).max(0)),
        }
    }
}

/// Two-column responsive layout for the Windows multi-image stitcher window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StitcherLayout {
    /// Left queue and parameters sidebar.
    pub sidebar: UiRect,
    /// Top summary / OOM safety banner on the right pane.
    pub summary: UiRect,
    /// Live stitched image preview canvas on the right pane.
    pub preview: UiRect,
    /// Bottom export action bar on the right pane.
    pub export_bar: UiRect,
}

impl StitcherLayout {
    /// Computes the two-column stitcher window layout for client dimensions `(width, height)`.
    ///
    /// # Arguments
    /// * `width` - Stitcher window client width in pixels.
    /// * `height` - Stitcher window client height in pixels.
    /// * `dpi` - Effective window DPI.
    ///
    /// # Returns
    /// * [`StitcherLayout`] - Left sidebar and right summary/preview/export bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible layout math.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::StitcherLayout;
    ///
    /// let layout = StitcherLayout::compute(980, 640, 96);
    /// assert!(layout.preview.width > 500);
    /// assert_eq!(layout.sidebar.x, 0);
    /// ```
    #[must_use]
    pub fn compute(width: i32, height: i32, dpi: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let pad = scale_for_dpi(10, dpi);
        let sidebar_w = scale_for_dpi(304, dpi).min((w / 2).max(scale_for_dpi(240, dpi)));
        let summary_h = scale_for_dpi(36, dpi);
        let export_h = scale_for_dpi(38, dpi);

        let right_x = sidebar_w + pad;
        let right_w = (w - right_x - pad).max(1);
        let summary_y = pad;
        let export_y = (h - pad - export_h).max(summary_y + summary_h + pad);
        let preview_y = summary_y + summary_h + scale_for_dpi(6, dpi);
        let preview_h = (export_y - preview_y - scale_for_dpi(8, dpi)).max(1);

        Self {
            sidebar: UiRect::new(0, 0, sidebar_w, h),
            summary: UiRect::new(right_x, summary_y, right_w, summary_h),
            preview: UiRect::new(right_x, preview_y, right_w, preview_h),
            export_bar: UiRect::new(right_x, export_y, right_w, export_h),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::overlay::WinOverlayAction;
    use crate::ui::{
        OverlayToolbarButtonKind, colorref_to_rgb, compute_dimension_badge_rect,
        compute_magnifier_loupe_rect, compute_overlay_toolbar_layout, rgb_to_colorref,
    };
    use riftshot_core::image_buf::RgbaColor;

    #[test]
    fn overlay_toolbar_positions_below_and_flips_above_near_bottom() {
        let bounds = UiRect::new(0, 0, 1920, 1080);
        let below = compute_overlay_toolbar_layout(
            UiRect::new(300, 200, 400, 200),
            bounds,
            WinOverlayAction::Edit,
            96,
        );
        assert!(below.bar_rect.y > 400);
        assert_eq!(below.buttons.len(), 5);
        assert!(below.buttons[0].is_primary);
        assert!(!below.buttons[2].is_primary);

        let above = compute_overlay_toolbar_layout(
            UiRect::new(300, 920, 400, 140),
            bounds,
            WinOverlayAction::AddToStitch,
            96,
        );
        assert!(above.bar_rect.bottom() <= 920);
        assert!(above.buttons[2].is_primary);
        assert_eq!(
            above.hit_test(above.buttons[4].rect.x + 5, above.buttons[4].rect.y + 5),
            Some(OverlayToolbarButtonKind::Cancel)
        );
    }

    #[test]
    fn overlay_toolbar_clamps_on_left_edge_and_high_dpi() {
        let bounds = UiRect::new(0, 0, 1920, 1080);
        let layout = compute_overlay_toolbar_layout(
            UiRect::new(0, 50, 40, 40),
            bounds,
            WinOverlayAction::Edit,
            192,
        );
        assert!(layout.bar_rect.x >= 16);
        assert!(layout.bar_rect.right() <= bounds.right());
    }

    #[test]
    fn loupe_and_dimension_badge_stay_within_bounds() {
        let bounds = UiRect::new(0, 0, 1280, 720);
        let (loupe, grid_h) = compute_magnifier_loupe_rect(1270, 710, bounds, 144);
        assert!(loupe.x >= 0 && loupe.y >= 0);
        assert!(loupe.right() <= bounds.right());
        assert!(loupe.bottom() <= bounds.bottom());
        assert!(grid_h > 0 && grid_h < loupe.height);

        let badge = compute_dimension_badge_rect(UiRect::new(10, 4, 200, 100), bounds, 90, 18, 96);
        assert!(badge.y >= 8);
        assert!(badge.x >= 8);
    }

    #[test]
    fn canvas_viewport_and_aspect_fit_round_trip() {
        let vp = CanvasViewport::compute(600, 400, 1200, 800, 150, 80, 16);
        assert_eq!(vp.scroll_x, 150);
        assert_eq!(vp.scroll_y, 80);
        let (ix, iy) = vp.screen_to_image(100, 100);
        assert_eq!(vp.image_to_screen(ix, iy), (100, 100));

        let fitted = fit_aspect_rect(UiRect::new(0, 0, 420, 420), 200, 100, 10);
        assert_eq!((fitted.width, fitted.height), (200, 100));
        let shrunk = fit_aspect_rect(UiRect::new(0, 0, 220, 220), 800, 400, 10);
        assert_eq!((shrunk.width, shrunk.height), (200, 100));
    }

    #[test]
    fn colorref_and_dpi_scaling_round_trip() {
        let c = RgbaColor::rgb(235, 55, 50);
        assert_eq!(colorref_to_rgb(rgb_to_colorref(c)), c);
        assert_eq!(scale_for_dpi(100, 120), 125);
        assert_eq!(scale_for_dpi(100, 144), 150);
        assert_eq!(scale_for_dpi(100, 0), 100);
    }
}
