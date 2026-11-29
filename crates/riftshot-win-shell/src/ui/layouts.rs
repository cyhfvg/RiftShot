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

/// Zoom and pan viewport state for the Multi-Image Stitcher's thumbnail preview canvas.
///
/// Defaults to proportional Fit (thumbnail) mode so tall or wide multi-image stitches never
/// stretch the window, while supporting smooth zoom in/out (`Fit`, `100%`, `+/-`, wheel) and
/// drag-panning without reducing the full-resolution stitched export bitmap.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct StitchPreviewZoom {
    /// When `true`, scale dynamically tracks the container's proportional thumbnail fit ratio.
    pub is_fit: bool,
    /// User-selected manual zoom scale relative to full-resolution pixels (`0.05..=4.0`).
    pub manual_scale: f64,
    /// Horizontal pan offset in screen pixels relative to the centered image position.
    pub pan_x: f64,
    /// Vertical pan offset in screen pixels relative to the centered image position.
    pub pan_y: f64,
}

impl Default for StitchPreviewZoom {
    /// Creates a new [`StitchPreviewZoom`] initialized to proportional Fit (thumbnail) mode.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Fit-mode zoom state with zero pan offset.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::StitchPreviewZoom;
    ///
    /// let zoom = StitchPreviewZoom::default();
    /// assert!(zoom.is_fit);
    /// ```
    fn default() -> Self {
        Self::new_fit()
    }
}

impl StitchPreviewZoom {
    /// Maximum allowed preview magnification (`400%`).
    pub const MAX_SCALE: f64 = 4.0;
    /// Base minimum allowed manual preview zoom (`5%`).
    pub const MIN_SCALE: f64 = 0.05;

    /// Creates a new [`StitchPreviewZoom`] in proportional Fit (thumbnail) mode.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Initialized zoom state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::StitchPreviewZoom;
    ///
    /// let z = StitchPreviewZoom::new_fit();
    /// assert!(z.is_fit);
    /// ```
    #[must_use]
    pub const fn new_fit() -> Self {
        Self {
            is_fit: true,
            manual_scale: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
        }
    }

    /// Computes the proportional thumbnail fit scale (`<= 1.0`) for `(img_w, img_h)` inside `container`.
    ///
    /// # Arguments
    /// * `container` - Preview card bounding rectangle.
    /// * `img_w` - Full-resolution image width in pixels.
    /// * `img_h` - Full-resolution image height in pixels.
    /// * `pad` - Inner margin around the fitted thumbnail in pixels.
    ///
    /// # Returns
    /// * `f64` - Fit scale factor clamped to `0.01..=1.0`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let s = StitchPreviewZoom::fit_scale(UiRect::new(0, 0, 420, 220), 800, 400, 10);
    /// assert!((s - 0.5).abs() < 1e-6);
    /// ```
    #[must_use]
    pub fn fit_scale(container: UiRect, img_w: u32, img_h: u32, pad: i32) -> f64 {
        if img_w == 0 || img_h == 0 || container.width <= 0 || container.height <= 0 {
            return 1.0;
        }
        let inner = container.inset(pad.max(0), pad.max(0));
        if inner.width <= 0 || inner.height <= 0 {
            return 1.0;
        }
        let sx = f64::from(inner.width) / f64::from(img_w);
        let sy = f64::from(inner.height) / f64::from(img_h);
        sx.min(sy).clamp(0.01, 1.0)
    }

    /// Returns the active rendering scale (Fit thumbnail ratio or clamped manual zoom scale).
    ///
    /// # Arguments
    /// * `&self` - Zoom state.
    /// * `container` - Preview card bounding rectangle.
    /// * `img_w` - Full-resolution image width in pixels.
    /// * `img_h` - Full-resolution image height in pixels.
    /// * `pad` - Inner padding in pixels.
    ///
    /// # Returns
    /// * `f64` - Active zoom scale factor.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// z.zoom_to_actual();
    /// assert!((z.effective_scale(UiRect::new(0, 0, 400, 300), 1200, 2400, 12) - 1.0).abs() < 1e-6);
    /// ```
    #[must_use]
    pub fn effective_scale(&self, container: UiRect, img_w: u32, img_h: u32, pad: i32) -> f64 {
        let fit = Self::fit_scale(container, img_w, img_h, pad);
        if self.is_fit {
            fit
        } else {
            let min_allowed = Self::MIN_SCALE.min(fit * 0.5).max(0.01);
            self.manual_scale.clamp(min_allowed, Self::MAX_SCALE)
        }
    }

    /// Returns the active zoom percentage rounded to the nearest integer (`>= 1`).
    ///
    /// # Arguments
    /// * `&self` - Zoom state.
    /// * `container` - Preview card bounds.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `pad` - Inner padding in pixels.
    ///
    /// # Returns
    /// * `u32` - Effective zoom percentage (e.g. `25` for `25%`, `100` for `100%`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let z = StitchPreviewZoom::new_fit();
    /// assert_eq!(z.zoom_percent(UiRect::new(0, 0, 420, 220), 800, 400, 10), 50);
    /// ```
    #[must_use]
    pub fn zoom_percent(&self, container: UiRect, img_w: u32, img_h: u32, pad: i32) -> u32 {
        (self.effective_scale(container, img_w, img_h, pad) * 100.0)
            .round()
            .max(1.0) as u32
    }

    /// Resets the preview back into proportional Fit (thumbnail) mode and clears pan offsets.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable zoom state.
    ///
    /// # Returns
    /// * `()` - Updates zoom state in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::StitchPreviewZoom;
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// z.zoom_to_actual();
    /// z.zoom_to_fit();
    /// assert!(z.is_fit);
    /// ```
    pub fn zoom_to_fit(&mut self) {
        self.is_fit = true;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    /// Sets the preview to 1:1 actual pixel resolution (`100%`) and resets pan to center.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable zoom state.
    ///
    /// # Returns
    /// * `()` - Updates zoom state in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::StitchPreviewZoom;
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// z.zoom_to_actual();
    /// assert!(!z.is_fit);
    /// ```
    pub fn zoom_to_actual(&mut self) {
        self.is_fit = false;
        self.manual_scale = 1.0;
        self.pan_x = 0.0;
        self.pan_y = 0.0;
    }

    /// Multiplies the active preview scale by `factor` (e.g. `1.25` to zoom in, `0.8` to zoom out).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable zoom state.
    /// * `factor` - Positive zoom multiplier.
    /// * `container` - Preview card bounds.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `pad` - Inner padding in pixels.
    ///
    /// # Returns
    /// * `()` - Exits Fit mode, applies clamped scale, and clamps pan bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Non-positive or non-finite factors are ignored.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// let rc = UiRect::new(0, 0, 420, 220);
    /// z.zoom_by(1.25, rc, 800, 400, 10);
    /// assert!(!z.is_fit);
    /// assert!(z.effective_scale(rc, 800, 400, 10) > 0.5);
    /// ```
    pub fn zoom_by(&mut self, factor: f64, container: UiRect, img_w: u32, img_h: u32, pad: i32) {
        if !factor.is_finite() || factor <= 0.0 {
            return;
        }
        let fit = Self::fit_scale(container, img_w, img_h, pad);
        let cur = self.effective_scale(container, img_w, img_h, pad);
        let min_allowed = Self::MIN_SCALE.min(fit * 0.5).max(0.01);
        let next = (cur * factor).clamp(min_allowed, Self::MAX_SCALE);
        let ratio = next / cur.max(1e-6);
        self.is_fit = false;
        self.manual_scale = next;
        self.pan_x *= ratio;
        self.pan_y *= ratio;
        self.clamp_pan(container, img_w, img_h, pad);
    }

    /// Translates the zoomed preview by `(dx, dy)` screen pixels and clamps within scrollable bounds.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable zoom state.
    /// * `dx` - Horizontal drag delta in pixels.
    /// * `dy` - Vertical drag delta in pixels.
    /// * `container` - Preview card bounds.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `pad` - Inner padding in pixels.
    ///
    /// # Returns
    /// * `()` - Updates and clamps `pan_x` and `pan_y`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// z.zoom_to_actual();
    /// z.pan_by(40.0, -30.0, UiRect::new(0, 0, 200, 200), 800, 800, 10);
    /// assert_eq!(z.pan_x, 40.0);
    /// ```
    pub fn pan_by(
        &mut self,
        dx: f64,
        dy: f64,
        container: UiRect,
        img_w: u32,
        img_h: u32,
        pad: i32,
    ) {
        self.pan_x += dx;
        self.pan_y += dy;
        self.clamp_pan(container, img_w, img_h, pad);
    }

    /// Clamps `pan_x` and `pan_y` so the zoomed image never drifts completely outside the viewport.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable zoom state.
    /// * `container` - Preview card bounds.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `pad` - Inner padding in pixels.
    ///
    /// # Returns
    /// * `()` - Clamps `pan_x` and `pan_y` in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// z.pan_x = 999.0;
    /// z.clamp_pan(UiRect::new(0, 0, 400, 300), 200, 100, 10);
    /// assert_eq!(z.pan_x, 0.0);
    /// ```
    pub fn clamp_pan(&mut self, container: UiRect, img_w: u32, img_h: u32, pad: i32) {
        let inner = container.inset(pad.max(0), pad.max(0));
        let scale = self.effective_scale(container, img_w, img_h, pad);
        let scaled_w = f64::from(img_w) * scale;
        let scaled_h = f64::from(img_h) * scale;
        let max_px = ((scaled_w - f64::from(inner.width.max(1))) * 0.5).max(0.0);
        let max_py = ((scaled_h - f64::from(inner.height.max(1))) * 0.5).max(0.0);
        self.pan_x = self.pan_x.clamp(-max_px, max_px);
        self.pan_y = self.pan_y.clamp(-max_py, max_py);
    }

    /// Returns whether the scaled preview exceeds the padded container and can be panned by dragging.
    ///
    /// # Arguments
    /// * `&self` - Zoom state.
    /// * `container` - Preview card bounds.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `pad` - Inner padding in pixels.
    ///
    /// # Returns
    /// * `bool` - `true` when horizontal or vertical panning range is non-zero.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let mut z = StitchPreviewZoom::new_fit();
    /// let rc = UiRect::new(0, 0, 300, 300);
    /// assert!(!z.can_pan(rc, 900, 900, 10));
    /// z.zoom_to_actual();
    /// assert!(z.can_pan(rc, 900, 900, 10));
    /// ```
    #[must_use]
    pub fn can_pan(&self, container: UiRect, img_w: u32, img_h: u32, pad: i32) -> bool {
        let inner = container.inset(pad.max(0), pad.max(0));
        let scale = self.effective_scale(container, img_w, img_h, pad);
        f64::from(img_w) * scale > f64::from(inner.width) + 1.0
            || f64::from(img_h) * scale > f64::from(inner.height) + 1.0
    }

    /// Computes the destination drawing rectangle for `(img_w, img_h)` at the current zoom & pan offsets.
    ///
    /// Callers should clip GDI output to `container.inset(2, 2)` when drawing zoomed previews.
    ///
    /// # Arguments
    /// * `&self` - Zoom state.
    /// * `container` - Preview card bounds.
    /// * `img_w` - Full-resolution image width in pixels.
    /// * `img_h` - Full-resolution image height in pixels.
    /// * `pad` - Inner margin in pixels.
    ///
    /// # Returns
    /// * [`UiRect`] - Scaled and panned destination rectangle in window client coordinates.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::{StitchPreviewZoom, UiRect};
    ///
    /// let z = StitchPreviewZoom::new_fit();
    /// let dst = z.compute_draw_rect(UiRect::new(0, 0, 420, 220), 800, 400, 10);
    /// assert_eq!(dst, UiRect::new(10, 10, 400, 200));
    /// ```
    #[must_use]
    pub fn compute_draw_rect(&self, container: UiRect, img_w: u32, img_h: u32, pad: i32) -> UiRect {
        if img_w == 0 || img_h == 0 || container.width <= 0 || container.height <= 0 {
            return UiRect::new(container.x, container.y, 0, 0);
        }
        let inner = container.inset(pad.max(0), pad.max(0));
        if inner.width <= 0 || inner.height <= 0 {
            return UiRect::new(container.x, container.y, 0, 0);
        }
        let scale = self.effective_scale(container, img_w, img_h, pad);
        let dst_w = (f64::from(img_w) * scale).round().max(1.0) as i32;
        let dst_h = (f64::from(img_h) * scale).round().max(1.0) as i32;
        let max_px = ((f64::from(dst_w) - f64::from(inner.width)) * 0.5).max(0.0);
        let max_py = ((f64::from(dst_h) - f64::from(inner.height)) * 0.5).max(0.0);
        let clamped_px = self.pan_x.clamp(-max_px, max_px).round() as i32;
        let clamped_py = self.pan_y.clamp(-max_py, max_py).round() as i32;
        let dx = inner.x + (inner.width - dst_w) / 2 + clamped_px;
        let dy = inner.y + (inner.height - dst_h) / 2 + clamped_py;
        UiRect::new(dx, dy, dst_w, dst_h)
    }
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

    #[test]
    fn stitch_preview_zoom_fits_tall_images_and_supports_zoom_pan_round_trip() {
        let card = UiRect::new(0, 0, 520, 420);
        let mut z = StitchPreviewZoom::new_fit();
        // Very tall 1000x4000 stitched image shrinks to proportional thumbnail fit (~10%)
        assert_eq!(z.zoom_percent(card, 1000, 4000, 10), 10);
        assert!(!z.can_pan(card, 1000, 4000, 10));
        let fit_rect = z.compute_draw_rect(card, 1000, 4000, 10);
        assert!(fit_rect.width <= 500 && fit_rect.height <= 400);

        // Zoom to 100% enables panning and clamps pan offset to image overhang
        z.zoom_to_actual();
        assert_eq!(z.zoom_percent(card, 1000, 4000, 10), 100);
        assert!(z.can_pan(card, 1000, 4000, 10));
        z.pan_by(5000.0, -5000.0, card, 1000, 4000, 10);
        assert!((z.pan_x - 250.0).abs() < 1e-6);
        assert!((z.pan_y - (-1800.0)).abs() < 1e-6);

        // Zoom out & Fit reset restores thumbnail and zeroes pan
        z.zoom_by(0.5, card, 1000, 4000, 10);
        assert_eq!(z.zoom_percent(card, 1000, 4000, 10), 50);
        z.zoom_to_fit();
        assert!(z.is_fit);
        assert_eq!((z.pan_x, z.pan_y), (0.0, 0.0));
    }
}
