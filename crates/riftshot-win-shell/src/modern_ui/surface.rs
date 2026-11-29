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

        for py in y0..y1 {
            let fy = py as f32 + 0.5;
            for px in x0..x1 {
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
                self.draw_rounded_rect(
                    target,
                    md_r,
                    DesignTokens::SURFACE_PEARL,
                    Some((DesignTokens::DIVIDER_SOFT, 2.0)),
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

    /// Draws a full-pill `configurator-option-chip` dropdown selector with crisp downward chevron `▾`
    /// and returns the inner text box rectangle.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Full dropdown chip bounds.
    /// * `active` - `true` while popover menu is expanded (upgrades border to `2px #0071e3`).
    /// * `chevron_pad` - Right-side chevron width in pixels.
    ///
    /// # Returns
    /// * `UiRect` - Inner left-aligned label rectangle for `DrawTextW`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 120 * 32 * 4];
    /// let mut s = AaSurface::new(120, 32, &mut buf).unwrap();
    /// let text_rc = s.draw_dropdown_chip(UiRect::new(4, 2, 112, 28), false, 24);
    /// assert!(text_rc.width > 60);
    /// ```
    pub fn draw_dropdown_chip(&mut self, rect: UiRect, active: bool, chevron_pad: i32) -> UiRect {
        let radius = DesignRadius::pill_radius(rect.height);
        let (border, bw) = if active {
            (DesignTokens::PRIMARY_FOCUS, 2.0)
        } else {
            (DesignTokens::HAIRLINE, 1.0)
        };
        self.draw_rounded_rect(rect, radius, DesignTokens::CANVAS, Some((border, bw)));

        let cx = rect.right() - chevron_pad / 2 - 2;
        let cy = rect.y + rect.height / 2;
        let chev_r = (rect.height as f32 * 0.14).clamp(3.0, 5.5);
        let chev_col = if active {
            DesignTokens::PRIMARY
        } else {
            DesignTokens::INK_MUTED_48
        };
        self.draw_aa_line(
            cx as f32 - chev_r,
            cy as f32 - chev_r * 0.45,
            cx as f32,
            cy as f32 + chev_r * 0.55,
            1.5,
            chev_col,
        );
        self.draw_aa_line(
            cx as f32,
            cy as f32 + chev_r * 0.55,
            cx as f32 + chev_r,
            cy as f32 - chev_r * 0.45,
            1.5,
            chev_col,
        );

        let left_pad = (chevron_pad / 2).max(10);
        UiRect::new(
            rect.x + left_pad,
            rect.y,
            (rect.width - left_pad - chevron_pad).max(1),
            rect.height,
        )
    }

    /// Draws a full-pill numeric stepper (`[ − | value | + ]`) conforming to `configurator-option-chip`
    /// and returns `(minus_rect, center_rect, plus_rect)`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Full stepper bounds.
    /// * `focused` - Upgrades border to `2px #0071e3` when keyboard digit entry is active.
    ///
    /// # Returns
    /// * `(UiRect, UiRect, UiRect)` - Hit/label rectangles for `(minus_btn, value_box, plus_btn)`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 120 * 30 * 4];
    /// let mut s = AaSurface::new(120, 30, &mut buf).unwrap();
    /// let (m, c, p) = s.draw_stepper_chip(UiRect::new(4, 2, 112, 26), false);
    /// assert!(m.width > 16 && c.width > 20 && p.width > 16);
    /// ```
    pub fn draw_stepper_chip(&mut self, rect: UiRect, focused: bool) -> (UiRect, UiRect, UiRect) {
        let radius = DesignRadius::pill_radius(rect.height);
        let btn_w = rect.height.clamp(24, (rect.width / 3).max(24));
        let minus_rc = UiRect::new(rect.x, rect.y, btn_w, rect.height);
        let plus_rc = UiRect::new(rect.right() - btn_w, rect.y, btn_w, rect.height);
        let center_rc = UiRect::new(
            minus_rc.right(),
            rect.y,
            (plus_rc.x - minus_rc.right()).max(1),
            rect.height,
        );

        let (border, bw) = if focused {
            (DesignTokens::PRIMARY_FOCUS, 2.0)
        } else {
            (DesignTokens::HAIRLINE, 1.0)
        };
        self.draw_rounded_rect(rect, radius, DesignTokens::CANVAS, Some((border, bw)));

        // Subtle soft dividers flanking the numeric readout
        self.fill_rect(
            UiRect::new(minus_rc.right(), rect.y + 5, 1, (rect.height - 10).max(1)),
            DesignTokens::DIVIDER_SOFT,
        );
        self.fill_rect(
            UiRect::new(plus_rc.x, rect.y + 5, 1, (rect.height - 10).max(1)),
            DesignTokens::DIVIDER_SOFT,
        );

        let arm = (rect.height as f32 * 0.18).clamp(3.5, 5.5);
        let mcx = minus_rc.x as f32 + minus_rc.width as f32 * 0.5;
        let mcy = minus_rc.y as f32 + minus_rc.height as f32 * 0.5;
        self.draw_aa_line(mcx - arm, mcy, mcx + arm, mcy, 1.5, DesignTokens::INK);

        let pcx = plus_rc.x as f32 + plus_rc.width as f32 * 0.5;
        let pcy = plus_rc.y as f32 + plus_rc.height as f32 * 0.5;
        self.draw_aa_line(pcx - arm, pcy, pcx + arm, pcy, 1.5, DesignTokens::INK);
        self.draw_aa_line(pcx, pcy - arm, pcx, pcy + arm, 1.5, DesignTokens::INK);

        (minus_rc, center_rc, plus_rc)
    }

    /// Draws a full-pill `configurator-option-chip` color swatch selector and returns the optional text box.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Button bounds.
    /// * `dpi` - Effective monitor DPI.
    /// * `swatch` - Active RGBA color.
    /// * `has_label` - `true` to reserve text space to the right of the circular swatch dot.
    /// * `pressed` - Applies centered `scale(0.95)` shrink while pressed.
    ///
    /// # Returns
    /// * `UiRect` - Text rectangle to the right of the swatch (empty if `!has_label`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 80 * 30 * 4];
    /// let mut s = AaSurface::new(80, 30, &mut buf).unwrap();
    /// let lbl = s.draw_color_chip(UiRect::new(2, 2, 76, 26), 96, RgbaColor::rgb(0, 102, 204), true, false);
    /// assert!(lbl.width > 20);
    /// ```
    pub fn draw_color_chip(
        &mut self,
        rect: UiRect,
        dpi: u32,
        swatch: RgbaColor,
        has_label: bool,
        pressed: bool,
    ) -> UiRect {
        let _ = self.draw_button(
            rect,
            dpi,
            ButtonVisualStyle::OptionChip { selected: false },
            pressed,
        );
        let target = if pressed {
            scale_rect_centered(rect, 0.95)
        } else {
            rect
        };
        let pad = (target.height / 5).max(4);
        let dot_size = (target.height - pad * 2).max(10);
        let dot_rect = if has_label {
            UiRect::new(target.x + pad + 3, target.y + pad, dot_size, dot_size)
        } else {
            UiRect::new(
                target.x + (target.width - dot_size) / 2,
                target.y + pad,
                dot_size,
                dot_size,
            )
        };
        let opaque_swatch = RgbaColor::rgb(swatch.r, swatch.g, swatch.b);
        self.draw_rounded_rect(
            dot_rect,
            DesignRadius::pill_radius(dot_size),
            opaque_swatch,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );
        if has_label {
            UiRect::new(
                dot_rect.right() + 5,
                target.y,
                (target.right() - dot_rect.right() - 10).max(1),
                target.height,
            )
        } else {
            UiRect::new(target.x, target.y, 0, 0)
        }
    }

    /// Draws an anti-aliased checkmark (`✓`) centered inside `rect`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Bounding box for the checkmark icon.
    /// * `color` - Stroke color.
    ///
    /// # Returns
    /// * `()` - Renders two anti-aliased line segments.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::{AaSurface, DesignTokens};
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![255u8; 24 * 24 * 4];
    /// AaSurface::new(24, 24, &mut buf).unwrap().draw_checkmark(UiRect::new(2, 2, 20, 20), DesignTokens::PRIMARY);
    /// ```
    pub fn draw_checkmark(&mut self, rect: UiRect, color: RgbaColor) {
        let cx = rect.x as f32 + rect.width as f32 * 0.5;
        let cy = rect.y as f32 + rect.height as f32 * 0.52;
        let s = (rect.width.min(rect.height) as f32 * 0.28).clamp(3.0, 7.0);
        self.draw_aa_line(cx - s, cy, cx - s * 0.25, cy + s * 0.78, 1.8, color);
        self.draw_aa_line(
            cx - s * 0.25,
            cy + s * 0.78,
            cx + s * 1.05,
            cy - s * 0.75,
            1.8,
            color,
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
fn scale_rect_centered(rect: UiRect, factor: f32) -> UiRect {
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
