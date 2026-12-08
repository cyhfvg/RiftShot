//! Zoomable projection between editor canvas client pixels and source image pixels.

/// Size, scroll, padding, and zoom inputs for [`CanvasViewport`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasProjection {
    /// Canvas client width in pixels.
    pub client_w: i32,
    /// Canvas client height in pixels.
    pub client_h: i32,
    /// Source image width in pixels.
    pub img_w: i32,
    /// Source image height in pixels.
    pub img_h: i32,
    /// Requested horizontal scroll offset.
    pub scroll_x: i32,
    /// Requested vertical scroll offset.
    pub scroll_y: i32,
    /// Visual margin around the image in pixels.
    pub pad: i32,
    /// Zoom in thousandths (`1000` = 100%).
    pub zoom_millis: i32,
}

/// Scrollable, centered, and zoomable projection between editor canvas pixels and image pixels.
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
    /// Maximum horizontal scroll position (`0` when the zoomed image fits horizontally).
    pub max_scroll_x: i32,
    /// Maximum vertical scroll position (`0` when the zoomed image fits vertically).
    pub max_scroll_y: i32,
    /// Total scrollable content width (`draw_w + 2 * pad`).
    pub content_w: i32,
    /// Total scrollable content height (`draw_h + 2 * pad`).
    pub content_h: i32,
    /// Source image width in pixels.
    pub image_w: i32,
    /// Source image height in pixels.
    pub image_h: i32,
    /// Zoomed image width drawn on the canvas.
    pub draw_w: i32,
    /// Zoomed image height drawn on the canvas.
    pub draw_h: i32,
    /// Zoom in thousandths (`1000` = 100%). Clamped to `100..=8000`.
    pub zoom_millis: i32,
    /// Horizontal pixel offset of the inner screenshot inside a beautified display image (`0` when unframed).
    pub content_offset_x: i32,
    /// Vertical pixel offset of the inner screenshot inside a beautified display image (`0` when unframed).
    pub content_offset_y: i32,
}

impl CanvasViewport {
    /// Computes a 100% viewport origin and scroll bounds for an image inside a canvas client area.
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
    /// * [`CanvasViewport`] - Clamped scroll positions and image origin at 100% zoom.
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
        Self::compute_zoomed(CanvasProjection {
            client_w,
            client_h,
            img_w,
            img_h,
            scroll_x,
            scroll_y,
            pad,
            zoom_millis: 1000,
        })
    }

    /// Computes viewport origin and scroll bounds for `spec`.
    ///
    /// The scrollable content size is the zoomed image plus padding. Coordinate conversion maps
    /// between client pixels and source image pixels. `zoom_millis` is clamped to `100..=8000`.
    ///
    /// # Arguments
    /// * `spec` - Client size, image size, scroll, padding, and zoom.
    ///
    /// # Returns
    /// * [`CanvasViewport`] - Clamped scroll, zoomed draw size, and image origin.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible projection math.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{CanvasProjection, CanvasViewport};
    ///
    /// let vp = CanvasViewport::compute_zoomed(CanvasProjection {
    ///     client_w: 800,
    ///     client_h: 600,
    ///     img_w: 400,
    ///     img_h: 200,
    ///     scroll_x: 0,
    ///     scroll_y: 0,
    ///     pad: 16,
    ///     zoom_millis: 2000,
    /// });
    /// assert_eq!((vp.draw_w, vp.draw_h, vp.zoom_millis), (800, 400, 2000));
    /// ```
    #[must_use]
    pub fn compute_zoomed(spec: CanvasProjection) -> Self {
        let CanvasProjection {
            client_w,
            client_h,
            img_w,
            img_h,
            scroll_x,
            scroll_y,
            pad,
            zoom_millis,
        } = spec;
        let cw = client_w.max(1);
        let ch = client_h.max(1);
        let iw = img_w.max(1);
        let ih = img_h.max(1);
        let p = pad.max(0);
        let zoom_millis = zoom_millis.clamp(100, 8000);
        let zoom = f64::from(zoom_millis) / 1000.0;
        let draw_w = ((iw as f64) * zoom).round() as i32;
        let draw_h = ((ih as f64) * zoom).round() as i32;

        let content_w = draw_w.saturating_add(p.saturating_mul(2));
        let content_h = draw_h.saturating_add(p.saturating_mul(2));
        let max_scroll_x = (content_w - cw).max(0);
        let max_scroll_y = (content_h - ch).max(0);
        let clamped_sx = scroll_x.clamp(0, max_scroll_x);
        let clamped_sy = scroll_y.clamp(0, max_scroll_y);

        let origin_x = if max_scroll_x == 0 {
            (cw - draw_w) / 2
        } else {
            p - clamped_sx
        };
        let origin_y = if max_scroll_y == 0 {
            (ch - draw_h) / 2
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
            image_w: iw,
            image_h: ih,
            draw_w,
            draw_h,
            zoom_millis,
            content_offset_x: 0,
            content_offset_y: 0,
        }
    }

    /// Attaches a Beautify inner-content origin offset `(ox, oy)` in display image pixels.
    ///
    /// # Arguments
    /// * `self` - Base computed viewport.
    /// * `ox` - Horizontal content offset in display image pixels.
    /// * `oy` - Vertical content offset in display image pixels.
    ///
    /// # Returns
    /// * [`Self`] - Viewport whose [`Self::screen_to_image`] and [`Self::image_to_screen`] translate by `(ox, oy)`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// let vp = CanvasViewport::compute(800, 600, 528, 328, 0, 0, 16).with_content_offset(64, 64);
    /// let (sx, sy) = vp.image_to_screen(10.0, 20.0);
    /// assert_eq!(vp.screen_to_image(sx, sy), (10.0, 20.0));
    /// ```
    #[must_use]
    pub const fn with_content_offset(mut self, ox: i32, oy: i32) -> Self {
        self.content_offset_x = ox;
        self.content_offset_y = oy;
        self
    }

    /// Converts canvas client pixel coordinates to source image pixel coordinates.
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
        let dw = self.draw_w.max(1) as f32;
        let dh = self.draw_h.max(1) as f32;
        (
            (sx - self.origin_x) as f32 * self.image_w as f32 / dw - self.content_offset_x as f32,
            (sy - self.origin_y) as f32 * self.image_h as f32 / dh - self.content_offset_y as f32,
        )
    }

    /// Converts source image pixel coordinates back into canvas client coordinates.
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
        let dw = self.draw_w.max(1) as f32;
        let dh = self.draw_h.max(1) as f32;
        (
            ((ix + self.content_offset_x as f32) * dw / self.image_w.max(1) as f32).round() as i32
                + self.origin_x,
            ((iy + self.content_offset_y as f32) * dh / self.image_h.max(1) as f32).round() as i32
                + self.origin_y,
        )
    }

    /// Returns the largest zoom at or below 100% that fits the image inside the padded client area.
    ///
    /// # Arguments
    /// * `client_w` - Canvas client width in pixels.
    /// * `client_h` - Canvas client height in pixels.
    /// * `img_w` - Source image width in pixels.
    /// * `img_h` - Source image height in pixels.
    /// * `pad` - Visual margin around the image in pixels.
    ///
    /// # Returns
    /// * `i32` - Fit zoom in thousandths, clamped to `100..=1000`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// let zoom = CanvasViewport::fit_zoom_millis(500, 400, 1000, 800, 16);
    /// assert!(zoom < 1000);
    /// ```
    #[must_use]
    pub fn fit_zoom_millis(client_w: i32, client_h: i32, img_w: i32, img_h: i32, pad: i32) -> i32 {
        let avail_w = (client_w - pad.saturating_mul(2)).max(1) as f64;
        let avail_h = (client_h - pad.saturating_mul(2)).max(1) as f64;
        let zw = avail_w / f64::from(img_w.max(1));
        let zh = avail_h / f64::from(img_h.max(1));
        let zoom = zw.min(zh).min(1.0);
        ((zoom * 1000.0).round() as i32).clamp(100, 1000)
    }

    /// Zooms by `factor` while keeping the image point under `(anchor_sx, anchor_sy)` fixed.
    ///
    /// Axes that still fit after the zoom stay centered. Scroll is clamped to the new content.
    ///
    /// # Arguments
    /// * `client_w` - Canvas client width in pixels.
    /// * `client_h` - Canvas client height in pixels.
    /// * `img_w` - Source image width in pixels.
    /// * `img_h` - Source image height in pixels.
    /// * `scroll_x` - Current horizontal scroll offset.
    /// * `scroll_y` - Current vertical scroll offset.
    /// * `pad` - Visual margin around the image in pixels.
    /// * `zoom_millis` - Current zoom in thousandths.
    /// * `factor` - Multiplier applied to the current zoom (`1.25` zooms in).
    /// * `anchor_sx` - Client X coordinate that should stay on the same image pixel.
    /// * `anchor_sy` - Client Y coordinate that should stay on the same image pixel.
    ///
    /// # Returns
    /// * `(i32, i32, i32)` - New `(scroll_x, scroll_y, zoom_millis)`.
    ///
    /// # Errors / Exceptions
    /// * None. Non-finite factors leave the viewport unchanged.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{CanvasProjection, CanvasViewport};
    ///
    /// let (sx, sy, zoom) =
    ///     CanvasViewport::zoom_about(
    ///         CanvasProjection {
    ///             client_w: 800,
    ///             client_h: 600,
    ///             img_w: 400,
    ///             img_h: 200,
    ///             scroll_x: 0,
    ///             scroll_y: 0,
    ///             pad: 16,
    ///             zoom_millis: 1000,
    ///         },
    ///         2.0,
    ///         400,
    ///         300,
    ///     );
    /// assert_eq!(zoom, 2000);
    /// assert!(sx >= 0 && sy >= 0);
    /// ```
    #[must_use]
    pub fn zoom_about(
        spec: CanvasProjection,
        factor: f64,
        anchor_sx: i32,
        anchor_sy: i32,
    ) -> (i32, i32, i32) {
        let CanvasProjection {
            scroll_x,
            scroll_y,
            pad,
            zoom_millis,
            ..
        } = spec;
        if !factor.is_finite() || factor <= 0.0 {
            return (scroll_x, scroll_y, zoom_millis.clamp(100, 8000));
        }
        let old = Self::compute_zoomed(spec);
        let (ix, iy) = old.screen_to_image(anchor_sx, anchor_sy);
        let new_zoom = ((f64::from(old.zoom_millis) * factor).round() as i32).clamp(100, 8000);
        let layout = Self::compute_zoomed(CanvasProjection {
            scroll_x: 0,
            scroll_y: 0,
            zoom_millis: new_zoom,
            ..spec
        });
        let scale_x = layout.draw_w as f32 / layout.image_w.max(1) as f32;
        let scale_y = layout.draw_h as f32 / layout.image_h.max(1) as f32;
        let want_ox = anchor_sx - (ix * scale_x).round() as i32;
        let want_oy = anchor_sy - (iy * scale_y).round() as i32;
        let new_sx = (pad.max(0) - want_ox).clamp(0, layout.max_scroll_x);
        let new_sy = (pad.max(0) - want_oy).clamp(0, layout.max_scroll_y);
        (new_sx, new_sy, new_zoom)
    }
}

#[cfg(test)]
mod tests {
    use super::{CanvasProjection, CanvasViewport};

    #[test]
    fn zoom_about_keeps_the_anchor_on_the_same_image_pixel() {
        let spec = CanvasProjection {
            client_w: 400,
            client_h: 300,
            img_w: 800,
            img_h: 600,
            scroll_x: 40,
            scroll_y: 20,
            pad: 16,
            zoom_millis: 1000,
        };
        let before = CanvasViewport::compute_zoomed(spec);
        let (ix, iy) = before.screen_to_image(120, 80);
        let (scroll_x, scroll_y, zoom) = CanvasViewport::zoom_about(spec, 2.0, 120, 80);
        assert_eq!(zoom, 2000);
        let after = CanvasViewport::compute_zoomed(CanvasProjection {
            scroll_x,
            scroll_y,
            zoom_millis: zoom,
            ..spec
        });
        let (ix2, iy2) = after.screen_to_image(120, 80);
        assert!((ix2 - ix).abs() < 1.5, "{ix2} vs {ix}");
        assert!((iy2 - iy).abs() < 1.5, "{iy2} vs {iy}");
        assert_eq!(
            CanvasViewport::fit_zoom_millis(500, 400, 1000, 800, 16),
            460
        );
    }
}
