//! Pure-Rust sub-pixel anti-aliased SDF surface renderer (`AaSurface`) implementing `DESIGN.md`.
//!
//! Renders flat `store-utility-card` containers (zero chrome shadow), full-pill and capsule buttons
//! with centered `transform: scale(0.95)` press feedback, `configurator-option-chip` dropdowns and
//! steppers with `2px #0071e3` active focus rings, and THE single system product-imagery drop-shadow
//! (`rgba(0, 0, 0, 0.22) 3px 5px 30px`).

use riftshot_core::image_buf::{RgbaColor, RgbaImage};

use super::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::ui::{UiRect, scale_for_dpi};

/// Pure-Rust sub-pixel anti-aliased renderer targeting a top-down 32bpp `BGRA` DIB buffer.
#[derive(Debug)]
pub struct AaSurface<'a> {
    pub(in crate::modern_ui) width: i32,
    pub(in crate::modern_ui) height: i32,
    pub(in crate::modern_ui) bgra: &'a mut [u8],
}

impl<'a> AaSurface<'a> {
    /// Wraps a mutable top-down 32bpp `BGRA` slice of dimensions `(width, height)`.
    ///
    /// # Arguments
    /// * `width` - Buffer width in pixels (`>= 1`).
    /// * `height` - Buffer height in pixels (`>= 1`).
    /// * `bgra` - Mutable slice with at least `width * height * 4` bytes.
    ///
    /// # Returns
    /// * `Option<Self>` - Initialized [`AaSurface`], or `None` if dimensions/slice length are invalid.
    ///
    /// # Errors / Exceptions
    /// * None. Invalid dimensions safely return `None`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    ///
    /// let mut buf = vec![0u8; 40 * 20 * 4];
    /// let mut surf = AaSurface::new(40, 20, &mut buf).unwrap();
    /// surf.clear(RgbaColor::white());
    /// assert_eq!(&buf[0..4], &[255, 255, 255, 255]);
    /// ```
    #[must_use]
    pub fn new(width: i32, height: i32, bgra: &'a mut [u8]) -> Option<Self> {
        if width <= 0 || height <= 0 {
            return None;
        }
        let needed = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if bgra.len() < needed {
            return None;
        }
        Some(Self {
            width,
            height,
            bgra,
        })
    }

    /// Fills the entire surface with an opaque `color`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `color` - Fill color.
    ///
    /// # Returns
    /// * `()` - Overwrites all pixels.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    ///
    /// let mut buf = vec![0u8; 16];
    /// AaSurface::new(2, 2, &mut buf).unwrap().clear(RgbaColor::rgb(245, 245, 247));
    /// assert_eq!(&buf[0..4], &[247, 245, 245, 255]);
    /// ```
    pub fn clear(&mut self, color: RgbaColor) {
        let pat = [color.b, color.g, color.r, 255];
        for px in self.bgra.chunks_exact_mut(4) {
            px.copy_from_slice(&pat);
        }
    }

    /// Fills a sharp axis-aligned rectangle `rect` with `color` (alpha-blended if `color.a < 255`).
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Destination rectangle.
    /// * `color` - Solid or translucent RGBA color.
    ///
    /// # Returns
    /// * `()` - Blends or writes pixels inside `rect`.
    ///
    /// # Errors / Exceptions
    /// * None. Clips cleanly to surface bounds.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![0u8; 10 * 10 * 4];
    /// let mut surf = AaSurface::new(10, 10, &mut buf).unwrap();
    /// surf.fill_rect(UiRect::new(2, 2, 4, 4), RgbaColor::rgb(0, 102, 204));
    /// ```
    pub fn fill_rect(&mut self, rect: UiRect, color: RgbaColor) {
        if color.a == 0 || rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let x0 = rect.x.max(0);
        let y0 = rect.y.max(0);
        let x1 = rect.right().min(self.width);
        let y1 = rect.bottom().min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }
        let stride = (self.width as usize) * 4;
        if color.a == 255 {
            let pat = [color.b, color.g, color.r, 255];
            for y in y0..y1 {
                let row_off = (y as usize) * stride;
                for x in x0..x1 {
                    let idx = row_off + (x as usize) * 4;
                    self.bgra[idx..idx + 4].copy_from_slice(&pat);
                }
            }
        } else {
            for y in y0..y1 {
                for x in x0..x1 {
                    self.blend_pixel(x, y, color);
                }
            }
        }
    }

    /// Renders THE ONE signature `DESIGN.md` product-imagery drop-shadow (`rgba(0, 0, 0, 0.22) 3px 5px 30px`).
    ///
    /// Reserved exclusively for photographic/product renders resting on a surface (screenshots in the
    /// Editor, stitched previews in the Stitcher, and the app icon hero in About/Update) — never for
    /// UI cards, buttons, toolbars, or text.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Product image bounding rectangle casting the shadow.
    /// * `radius` - Corner radius of the image (`0.0` for rectangular screenshots, or icon radius).
    /// * `dpi` - Effective monitor DPI (`96` = 100%).
    ///
    /// # Returns
    /// * `()` - Alpha-blends the signature product shadow onto the surface.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![255u8; 80 * 80 * 4];
    /// let mut s = AaSurface::new(80, 80, &mut buf).unwrap();
    /// s.draw_product_shadow(UiRect::new(20, 20, 40, 30), 0.0, 96);
    /// ```
    pub fn draw_product_shadow(&mut self, rect: UiRect, radius: f32, dpi: u32) {
        if rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let ox = scale_for_dpi(3, dpi) as f32;
        let oy = scale_for_dpi(5, dpi) as f32;
        let blur = (scale_for_dpi(30, dpi) as f32).clamp(8.0, 48.0);
        let max_alpha: f32 = 56.0; // 0.22 * 255

        let pad = blur.ceil() as i32 + 2;
        let x0 = ((rect.x as f32 + ox).floor() as i32 - pad).max(0);
        let y0 = ((rect.y as f32 + oy).floor() as i32 - pad).max(0);
        let x1 = ((rect.right() as f32 + ox).ceil() as i32 + pad).min(self.width);
        let y1 = ((rect.bottom() as f32 + oy).ceil() as i32 + pad).min(self.height);

        let cx = rect.x as f32 + ox + rect.width as f32 * 0.5;
        let cy = rect.y as f32 + oy + rect.height as f32 * 0.5;
        let hx = rect.width as f32 * 0.5;
        let hy = rect.height as f32 * 0.5;
        let r = radius.clamp(0.0, hx.min(hy));

        let inner_skip_x0 = rect.x + 1;
        let inner_skip_x1 = rect.right() - 1;
        let inner_skip_y0 = rect.y + 1;
        let inner_skip_y1 = rect.bottom() - 1;
        let skip_interior =
            r <= 0.5 && inner_skip_x0 < inner_skip_x1 && inner_skip_y0 < inner_skip_y1;

        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            let row_inside = skip_interior && py >= inner_skip_y0 && py < inner_skip_y1;
            for px in x0..x1 {
                if row_inside && px >= inner_skip_x0 && px < inner_skip_x1 {
                    continue;
                }
                let fx = px as f32 + 0.5;
                let dist = rounded_box_sdf(fx - cx, fy - cy, hx, hy, r);
                if dist < blur {
                    let t = (1.0 - (dist.max(0.0) / blur)).clamp(0.0, 1.0);
                    let a = (t * t * max_alpha).round() as u8;
                    if a > 0 {
                        self.blend_pixel(px, py, RgbaColor::new(0, 0, 0, a));
                    }
                }
            }
        }
    }

    /// Renders a sub-pixel anti-aliased rounded rectangle with interior `fill` and optional `border`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Bounding rectangle in surface pixels.
    /// * `radius` - Corner rounding radius in pixels.
    /// * `fill` - Interior RGBA fill color.
    /// * `border` - Optional `(border_color, border_width_px)` stroke inside the outer edge.
    ///
    /// # Returns
    /// * `()` - Draws smooth anti-aliased rounded rectangle.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::{AaSurface, DesignTokens};
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![255u8; 40 * 24 * 4];
    /// let mut s = AaSurface::new(40, 24, &mut buf).unwrap();
    /// s.draw_rounded_rect(UiRect::new(2, 2, 36, 20), 10.0, DesignTokens::PRIMARY, None);
    /// ```
    pub fn draw_rounded_rect(
        &mut self,
        rect: UiRect,
        radius: f32,
        fill: RgbaColor,
        border: Option<(RgbaColor, f32)>,
    ) {
        if rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let x0 = (rect.x - 1).max(0);
        let y0 = (rect.y - 1).max(0);
        let x1 = (rect.right() + 1).min(self.width);
        let y1 = (rect.bottom() + 1).min(self.height);
        if x0 >= x1 || y0 >= y1 {
            return;
        }

        let cx = rect.x as f32 + rect.width as f32 * 0.5;
        let cy = rect.y as f32 + rect.height as f32 * 0.5;
        let hx = rect.width as f32 * 0.5;
        let hy = rect.height as f32 * 0.5;
        let r = radius.clamp(0.0, hx.min(hy));
        let border_margin = border.map_or(0.0, |(_, bw)| bw) + r + 2.0;

        for py in y0..y1 {
            let dy_abs = (py as f32 + 0.5 - cy).abs();
            for px in x0..x1 {
                let dx_abs = (px as f32 + 0.5 - cx).abs();
                if dx_abs <= hx - border_margin && dy_abs <= hy - border_margin {
                    if fill.a == 255 {
                        let idx = ((py * self.width + px) as usize) * 4;
                        self.bgra[idx..idx + 4].copy_from_slice(&[fill.b, fill.g, fill.r, 255]);
                    } else if fill.a > 0 {
                        self.blend_pixel(px, py, fill);
                    }
                    continue;
                }

                let d = rounded_box_sdf_abs(dx_abs, dy_abs, hx, hy, r);
                let outer_cov = (0.5 - d).clamp(0.0, 1.0);
                if outer_cov <= 0.0 {
                    continue;
                }

                let color = if let Some((bcol, bw)) = border {
                    let inner_cov = (0.5 - (d + bw.max(0.5))).clamp(0.0, 1.0);
                    let border_weight = (outer_cov - inner_cov).clamp(0.0, 1.0) / outer_cov;
                    let mixed = lerp_rgba(fill, bcol, border_weight);
                    RgbaColor::new(
                        mixed.r,
                        mixed.g,
                        mixed.b,
                        (f32::from(mixed.a) * outer_cov).round() as u8,
                    )
                } else {
                    RgbaColor::new(
                        fill.r,
                        fill.g,
                        fill.b,
                        (f32::from(fill.a) * outer_cov).round() as u8,
                    )
                };
                self.blend_pixel(px, py, color);
            }
        }
    }

    /// Draws a flat `DESIGN.md` `store-utility-card` (`#ffffff`, `1px #e0e0e0` hairline, `18px` radius, zero shadow).
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Card bounds.
    /// * `radius` - Corner radius in pixels (typically `scale_for_dpi(DesignRadius::LG, dpi) as f32`).
    ///
    /// # Returns
    /// * `()` - Draws crisp zero-shadow utility card.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 80 * 60 * 4];
    /// AaSurface::new(80, 60, &mut buf).unwrap().draw_utility_card(UiRect::new(8, 8, 64, 44), 18.0);
    /// ```
    pub fn draw_utility_card(&mut self, rect: UiRect, radius: f32) {
        self.draw_rounded_rect(
            rect,
            radius,
            DesignTokens::CANVAS,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );
    }

    /// Renders a zero-shadow `DESIGN.md` button or option chip with `scale(0.95)` active press feedback
    /// and returns the recommended foreground label ink color.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Resting button bounding box.
    /// * `dpi` - Effective monitor DPI (`96` = 100%).
    /// * `style` - Component grammar from [`ButtonVisualStyle`].
    /// * `pressed` - When `true`, applies `DESIGN.md`'s system-wide centered `scale(0.95)` shrink.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Exact foreground label/icon ink token from [`DesignTokens`].
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::{AaSurface, ButtonVisualStyle, DesignTokens};
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 100 * 36 * 4];
    /// let mut s = AaSurface::new(100, 36, &mut buf).unwrap();
    /// let fg = s.draw_button(UiRect::new(6, 3, 88, 30), 96, ButtonVisualStyle::Primary, false);
    /// assert_eq!(fg, DesignTokens::ON_PRIMARY);
    /// ```
    pub fn draw_button(
        &mut self,
        rect: UiRect,
        dpi: u32,
        style: ButtonVisualStyle,
        pressed: bool,
    ) -> RgbaColor {
        let target = if pressed && style != ButtonVisualStyle::Disabled {
            scale_rect_centered(rect, 0.95)
        } else {
            rect
        };
        let pill_r = DesignRadius::pill_radius(target.height);
        let md_r = scale_for_dpi(DesignRadius::MD, dpi) as f32;
        let sm_r = scale_for_dpi(DesignRadius::SM, dpi) as f32;

        match style {
            ButtonVisualStyle::Primary => {
                self.draw_rounded_rect(target, pill_r, DesignTokens::PRIMARY, None);
                DesignTokens::ON_PRIMARY
            }
            ButtonVisualStyle::SecondaryPill => {
                self.draw_rounded_rect(
                    target,
                    pill_r,
                    DesignTokens::CANVAS,
                    Some((DesignTokens::PRIMARY, 1.0)),
                );
                DesignTokens::PRIMARY
            }
            ButtonVisualStyle::PearlCapsule => {
                let pearl_ring = scale_for_dpi(3, dpi).max(3) as f32;
                self.draw_rounded_rect(
                    target,
                    md_r,
                    DesignTokens::SURFACE_PEARL,
                    Some((DesignTokens::DIVIDER_SOFT, pearl_ring)),
                );
                DesignTokens::INK_MUTED_80
            }
            ButtonVisualStyle::DarkUtility => {
                self.draw_rounded_rect(target, sm_r, DesignTokens::INK, None);
                DesignTokens::ON_DARK
            }
            ButtonVisualStyle::OptionChip { selected: true } => {
                self.draw_rounded_rect(
                    target,
                    pill_r,
                    DesignTokens::CANVAS,
                    Some((DesignTokens::PRIMARY_FOCUS, 2.0)),
                );
                DesignTokens::PRIMARY
            }
            ButtonVisualStyle::OptionChip { selected: false } => {
                self.draw_rounded_rect(
                    target,
                    pill_r,
                    DesignTokens::CANVAS,
                    Some((DesignTokens::HAIRLINE, 1.0)),
                );
                DesignTokens::INK
            }
            ButtonVisualStyle::CircularIcon => {
                self.draw_rounded_rect(
                    target,
                    pill_r,
                    DesignTokens::SURFACE_CHIP_TRANSLUCENT_ALPHA,
                    None,
                );
                DesignTokens::INK
            }
            ButtonVisualStyle::Disabled => {
                self.draw_rounded_rect(
                    target,
                    pill_r,
                    DesignTokens::CANVAS_PARCHMENT,
                    Some((DesignTokens::HAIRLINE, 1.0)),
                );
                DesignTokens::INK_MUTED_48
            }
        }
    }

    /// Draws a crisp `2px #0071e3` (`primary-focus`) anti-aliased keyboard focus outline around `rect`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Focused control bounding rectangle.
    /// * `radius` - Corner rounding radius matching the control (`pill_radius`, `11px`, or `8px`).
    ///
    /// # Returns
    /// * `()` - Alpha-blends a `2px` Focus Blue ring without altering interior fill.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 80 * 32 * 4];
    /// AaSurface::new(80, 32, &mut buf).unwrap().draw_focus_ring(UiRect::new(4, 2, 72, 28), 14.0);
    /// ```
    pub fn draw_focus_ring(&mut self, rect: UiRect, radius: f32) {
        self.draw_rounded_rect(
            rect,
            radius,
            RgbaColor::new(0, 0, 0, 0),
            Some((DesignTokens::PRIMARY_FOCUS, 2.0)),
        );
    }

    /// Draws an anti-aliased line segment from `(x0, y0)` to `(x1, y1)` with thickness `stroke_width`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `x0` - Start X coordinate.
    /// * `y0` - Start Y coordinate.
    /// * `x1` - End X coordinate.
    /// * `y1` - End Y coordinate.
    /// * `stroke_width` - Line thickness in pixels (`>= 1.0`).
    /// * `color` - Stroke RGBA color.
    ///
    /// # Returns
    /// * `()` - Alpha-blends anti-aliased capsule segment.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    ///
    /// let mut buf = vec![255u8; 20 * 20 * 4];
    /// AaSurface::new(20, 20, &mut buf).unwrap().draw_aa_line(2.0, 2.0, 16.0, 16.0, 1.5, RgbaColor::black());
    /// ```
    pub fn draw_aa_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        stroke_width: f32,
        color: RgbaColor,
    ) {
        let half = (stroke_width * 0.5).max(0.5);
        let pad = half.ceil() as i32 + 2;
        let min_x = (x0.min(x1).floor() as i32 - pad).max(0);
        let max_x = (x0.max(x1).ceil() as i32 + pad).min(self.width);
        let min_y = (y0.min(y1).floor() as i32 - pad).max(0);
        let max_y = (y0.max(y1).ceil() as i32 + pad).min(self.height);

        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;

        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                let t = if len_sq > 1e-5 {
                    (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0)
                } else {
                    0.0
                };
                let proj_x = x0 + t * vx;
                let proj_y = y0 + t * vy;
                let dist = ((fx - proj_x).powi(2) + (fy - proj_y).powi(2)).sqrt();
                let cov = (half + 0.5 - dist).clamp(0.0, 1.0);
                if cov > 0.0 {
                    let a = (f32::from(color.a) * cov).round() as u8;
                    self.blend_pixel(px, py, RgbaColor::new(color.r, color.g, color.b, a));
                }
            }
        }
    }

    /// Draws a `FastStone` Capture-style faded black dashed segment from `(x0, y0)` to `(x1, y1)`.
    ///
    /// Gaps stay fully transparent. Each dash is a soft black stroke with a faint outer halo so the
    /// indicator stays visible on both light and dark screenshots.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `x0` - Start X coordinate in surface pixels.
    /// * `y0` - Start Y coordinate in surface pixels.
    /// * `x1` - End X coordinate in surface pixels.
    /// * `y1` - End Y coordinate in surface pixels.
    /// * `dash_len` - Black dash length in pixels (`>= 1.0`).
    /// * `gap_len` - Gap length in pixels (`>= 1.0`).
    ///
    /// # Returns
    /// * `()` - Blends anti-aliased `1px` dashed segment onto `self`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    ///
    /// let mut buf = vec![255u8; 40 * 20 * 4];
    /// let mut s = AaSurface::new(40, 20, &mut buf).unwrap();
    /// s.draw_dashed_line(2.0, 10.0, 36.0, 10.0, 4.0, 3.0);
    /// ```
    pub fn draw_dashed_line(
        &mut self,
        x0: f32,
        y0: f32,
        x1: f32,
        y1: f32,
        dash_len: f32,
        gap_len: f32,
    ) {
        let vx = x1 - x0;
        let vy = y1 - y0;
        let len_sq = vx * vx + vy * vy;
        let total_len = len_sq.sqrt();
        if total_len < 0.5 {
            return;
        }
        let dash = dash_len.max(1.0);
        let period = dash + gap_len.max(1.0);
        let min_x = (x0.min(x1).floor() as i32 - 3).max(0);
        let max_x = (x0.max(x1).ceil() as i32 + 3).min(self.width);
        let min_y = (y0.min(y1).floor() as i32 - 3).max(0);
        let max_y = (y0.max(y1).ceil() as i32 + 3).min(self.height);

        for py in min_y..max_y {
            let fy = py as f32 + 0.5;
            for px in min_x..max_x {
                let fx = px as f32 + 0.5;
                let t = (((fx - x0) * vx + (fy - y0) * vy) / len_sq).clamp(0.0, 1.0);
                let proj_x = x0 + t * vx;
                let proj_y = y0 + t * vy;
                let dist = ((fx - proj_x).powi(2) + (fy - proj_y).powi(2)).sqrt();
                if dist > 1.8 {
                    continue;
                }
                let along = (t * total_len).rem_euclid(period);
                if along >= dash {
                    continue;
                }
                let halo = (1.8 - dist).clamp(0.0, 1.0);
                if halo > 0.0 {
                    let alpha = (42.0 * halo).round() as u8;
                    self.blend_pixel(px, py, RgbaColor::new(0, 0, 0, alpha));
                }
                let core = (1.05 - dist).clamp(0.0, 1.0);
                if core > 0.0 {
                    let alpha = (160.0 * core).round() as u8;
                    self.blend_pixel(px, py, RgbaColor::new(0, 0, 0, alpha));
                }
            }
        }
    }

    /// Draws a `FastStone` Capture-style `1px` plain black dashed rectangle around `rect`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Bounding rectangle in surface pixels.
    /// * `dash_len` - Black dash length in pixels (`>= 1.0`).
    /// * `gap_len` - Gap length in pixels (`>= 1.0`).
    ///
    /// # Returns
    /// * `()` - Draws all four edges of `rect` with [`Self::draw_dashed_line`].
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![255u8; 40 * 30 * 4];
    /// let mut s = AaSurface::new(40, 30, &mut buf).unwrap();
    /// s.draw_dashed_rect(UiRect::new(4, 4, 30, 20), 4.0, 3.0);
    /// ```
    pub fn draw_dashed_rect(&mut self, rect: UiRect, dash_len: f32, gap_len: f32) {
        if rect.width <= 0 || rect.height <= 0 {
            return;
        }
        let x0 = rect.x as f32;
        let y0 = rect.y as f32;
        let x1 = (rect.right() - 1).max(rect.x) as f32;
        let y1 = (rect.bottom() - 1).max(rect.y) as f32;
        self.draw_dashed_line(x0, y0, x1, y0, dash_len, gap_len);
        self.draw_dashed_line(x1, y0, x1, y1, dash_len, gap_len);
        self.draw_dashed_line(x1, y1, x0, y1, dash_len, gap_len);
        self.draw_dashed_line(x0, y1, x0, y0, dash_len, gap_len);
    }

    /// Renders a soft feathered circular brush indicator (`虚化圆形`) showing the exact Eraser nib `radius`.
    ///
    /// Combines a translucent radial gradient interior with a feathered outer halo and dual-contrast rim
    /// so the circle remains legible over both pure-white and pure-black screenshot regions.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `cx` - Circle center X in surface pixels.
    /// * `cy` - Circle center Y in surface pixels.
    /// * `radius` - Eraser nib radius in surface pixels (`>= 2.0`).
    ///
    /// # Returns
    /// * `()` - Alpha-blends the feathered circular indicator onto `self`.
    ///
    /// # Errors / Exceptions
    /// * None. Clips cleanly to surface bounds.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    ///
    /// let mut buf = vec![255u8; 48 * 48 * 4];
    /// let mut s = AaSurface::new(48, 48, &mut buf).unwrap();
    /// s.draw_feathered_circle(24.0, 24.0, 10.0);
    /// ```
    pub fn draw_feathered_circle(&mut self, cx: f32, cy: f32, radius: f32) {
        let r = radius.max(2.0);
        let feather = (r * 0.35).clamp(2.5, 6.5);
        let outer = r + feather;
        let x0 = ((cx - outer).floor() as i32 - 1).max(0);
        let x1 = ((cx + outer).ceil() as i32 + 1).min(self.width);
        let y0 = ((cy - outer).floor() as i32 - 1).max(0);
        let y1 = ((cy + outer).ceil() as i32 + 1).min(self.height);

        for py in y0..y1 {
            let dy = py as f32 + 0.5 - cy;
            for px in x0..x1 {
                let dx = px as f32 + 0.5 - cx;
                let d = (dx * dx + dy * dy).sqrt();
                if d > outer {
                    continue;
                }
                if d <= r {
                    let u = (d / r).clamp(0.0, 1.0);
                    let fill = if u < 0.7 {
                        lerp_rgba(
                            RgbaColor::new(255, 255, 255, 108),
                            RgbaColor::new(120, 120, 128, 46),
                            u / 0.7,
                        )
                    } else {
                        lerp_rgba(
                            RgbaColor::new(120, 120, 128, 46),
                            RgbaColor::new(29, 29, 31, 86),
                            (u - 0.7) / 0.3,
                        )
                    };
                    self.blend_pixel(px, py, fill);
                } else {
                    let falloff = (1.0 - (d - r) / feather).clamp(0.0, 1.0);
                    let halo_a = (falloff * falloff * 86.0).round() as u8;
                    self.blend_pixel(px, py, RgbaColor::new(29, 29, 31, halo_a));
                }

                // Crisp dual-contrast soft rim around `r`
                let inner_rim_cov = (1.0 - (d - (r - 1.0)).abs()).clamp(0.0, 1.0);
                if inner_rim_cov > 0.0 && r > 2.5 {
                    let a = (135.0 * inner_rim_cov).round() as u8;
                    self.blend_pixel(px, py, RgbaColor::new(255, 255, 255, a));
                }
                let outer_rim_cov = (1.0 - (d - r).abs()).clamp(0.0, 1.0);
                if outer_rim_cov > 0.0 {
                    let a = (108.0 * outer_rim_cov).round() as u8;
                    self.blend_pixel(px, py, RgbaColor::new(29, 29, 31, a));
                }
            }
        }
    }

    /// Alpha-blends a straight-alpha [`RgbaImage`] (such as an embedded app icon) at `(dst_x, dst_y)`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `dst_x` - Destination top-left X coordinate.
    /// * `dst_y` - Destination top-left Y coordinate.
    /// * `img` - Source RGBA8 image.
    ///
    /// # Returns
    /// * `()` - Composites `img` onto the surface.
    ///
    /// # Errors / Exceptions
    /// * None. Clips safely to surface bounds.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::modern_ui::AaSurface;
    ///
    /// let mut buf = vec![255u8; 32 * 32 * 4];
    /// let icon = RgbaImage::filled(16, 16, RgbaColor::new(0, 102, 204, 180)).unwrap();
    /// AaSurface::new(32, 32, &mut buf).unwrap().blit_rgba(8, 8, &icon);
    /// ```
    pub fn blit_rgba(&mut self, dst_x: i32, dst_y: i32, img: &RgbaImage) {
        let iw = img.width() as i32;
        let ih = img.height() as i32;
        let src = img.as_bytes();
        for sy in 0..ih {
            let py = dst_y + sy;
            if py < 0 || py >= self.height {
                continue;
            }
            for sx in 0..iw {
                let px = dst_x + sx;
                if px < 0 || px >= self.width {
                    continue;
                }
                let off = ((sy * iw + sx) as usize) * 4;
                let a = src[off + 3];
                if a > 0 {
                    self.blend_pixel(
                        px,
                        py,
                        RgbaColor::new(src[off], src[off + 1], src[off + 2], a),
                    );
                }
            }
        }
    }

    /// Alpha-blends a single straight-alpha `src` pixel onto `(x, y)`.
    ///
    /// # Arguments
    /// * `x` - Validated X coordinate (`0 <= x < width`).
    /// * `y` - Validated Y coordinate (`0 <= y < height`).
    /// * `src` - Source RGBA color.
    ///
    /// # Returns
    /// * `()` - Mutates the target BGRA pixel in place.
    ///
    /// # Errors / Exceptions
    /// * None. Caller ensures `(x, y)` lies within surface bounds.
    ///
    /// # Examples
    /// ```ignore
    /// self.blend_pixel(10, 10, RgbaColor::white());
    /// ```
    #[inline]
    fn blend_pixel(&mut self, x: i32, y: i32, src: RgbaColor) {
        if src.a == 0 {
            return;
        }
        let idx = ((y * self.width + x) as usize) * 4;
        if src.a == 255 {
            self.bgra[idx] = src.b;
            self.bgra[idx + 1] = src.g;
            self.bgra[idx + 2] = src.r;
            self.bgra[idx + 3] = 255;
            return;
        }
        let sa = u16::from(src.a);
        let inv = 255 - sa;
        let db = u16::from(self.bgra[idx]);
        let dg = u16::from(self.bgra[idx + 1]);
        let dr = u16::from(self.bgra[idx + 2]);
        self.bgra[idx] = ((u16::from(src.b) * sa + db * inv + 127) / 255) as u8;
        self.bgra[idx + 1] = ((u16::from(src.g) * sa + dg * inv + 127) / 255) as u8;
        self.bgra[idx + 2] = ((u16::from(src.r) * sa + dr * inv + 127) / 255) as u8;
        self.bgra[idx + 3] = 255;
    }
}

/// Scales `rect` symmetrically around its center by `factor` (e.g. `0.95` for active button press).
///
/// # Arguments
/// * `rect` - Source bounding rectangle.
/// * `factor` - Scale multiplier (`0.0..=1.0`).
///
/// # Returns
/// * [`UiRect`] - Centered scaled rectangle with dimensions clamped to `>= 2`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pressed_rc = scale_rect_centered(btn_rc, 0.95);
/// ```
#[inline]
pub(crate) fn scale_rect_centered(rect: UiRect, factor: f32) -> UiRect {
    let nw = ((rect.width as f32) * factor).round().max(2.0) as i32;
    let nh = ((rect.height as f32) * factor).round().max(2.0) as i32;
    let nx = rect.x + (rect.width - nw) / 2;
    let ny = rect.y + (rect.height - nh) / 2;
    UiRect::new(nx, ny, nw, nh)
}

/// Signed distance from `(dx, dy)` relative to center to a rounded box of half-size `(hx, hy)` and corner `r`.
///
/// # Arguments
/// * `dx` - Horizontal offset from box center.
/// * `dy` - Vertical offset from box center.
/// * `hx` - Half-width of the box.
/// * `hy` - Half-height of the box.
/// * `r` - Corner radius in pixels.
///
/// # Returns
/// * `f32` - Signed distance (`< 0.0` inside, `> 0.0` outside).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let d = rounded_box_sdf(0.0, 0.0, 20.0, 10.0, 4.0);
/// ```
#[inline]
fn rounded_box_sdf(dx: f32, dy: f32, hx: f32, hy: f32, r: f32) -> f32 {
    rounded_box_sdf_abs(dx.abs(), dy.abs(), hx, hy, r)
}

/// Signed distance using precomputed `(|dx|, |dy|)`.
///
/// # Arguments
/// * `ax` - Non-negative horizontal offset `|dx|`.
/// * `ay` - Non-negative vertical offset `|dy|`.
/// * `hx` - Half-width of the box.
/// * `hy` - Half-height of the box.
/// * `r` - Corner radius in pixels.
///
/// # Returns
/// * `f32` - Signed distance to rounded box boundary.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let d = rounded_box_sdf_abs(5.0, 3.0, 20.0, 10.0, 4.0);
/// ```
#[inline]
fn rounded_box_sdf_abs(ax: f32, ay: f32, hx: f32, hy: f32, r: f32) -> f32 {
    let qx = ax - hx + r;
    let qy = ay - hy + r;
    let out_d = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_d = qx.max(qy).min(0.0);
    out_d + in_d - r
}

/// Linearly interpolates between two [`RgbaColor`] values by `t` (`0.0..=1.0`).
///
/// # Arguments
/// * `a` - Start color (`t = 0.0`).
/// * `b` - End color (`t = 1.0`).
/// * `t` - Interpolation factor clamped to `[0.0, 1.0]`.
///
/// # Returns
/// * [`RgbaColor`] - Blended RGBA color.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let mid = lerp_rgba(RgbaColor::black(), RgbaColor::white(), 0.5);
/// ```
#[inline]
fn lerp_rgba(a: RgbaColor, b: RgbaColor, t: f32) -> RgbaColor {
    let u = t.clamp(0.0, 1.0);
    let inv = 1.0 - u;
    RgbaColor::new(
        (f32::from(a.r) * inv + f32::from(b.r) * u).round() as u8,
        (f32::from(a.g) * inv + f32::from(b.g) * u).round() as u8,
        (f32::from(a.b) * inv + f32::from(b.b) * u).round() as u8,
        (f32::from(a.a) * inv + f32::from(b.a) * u).round() as u8,
    )
}
