//! Pure-Rust sub-pixel anti-aliased SDF surface renderer (`AaSurface`).

use riftshot_core::image_buf::{RgbaColor, RgbaImage};

use super::{ModernPalette, PillVisualStyle};
use crate::ui::UiRect;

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
    /// AaSurface::new(2, 2, &mut buf).unwrap().clear(RgbaColor::rgb(10, 20, 30));
    /// assert_eq!(&buf[0..4], &[30, 20, 10, 255]);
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
    /// surf.fill_rect(UiRect::new(2, 2, 4, 4), RgbaColor::rgb(255, 0, 0));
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

    /// Renders a soft downward elevation shadow behind `rect` with corner radius `radius`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Card or pill rectangle casting the shadow.
    /// * `radius` - Corner radius in pixels.
    /// * `blur_px` - Shadow softness radius in pixels (`1..=16`).
    /// * `offset_y` - Downward shadow shift in pixels.
    /// * `max_alpha` - Peak shadow opacity (`0..=255`, typically `14`–`28` for macOS subtlety).
    ///
    /// # Returns
    /// * `()` - Alpha-blends soft shadow onto the surface.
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
    /// let mut buf = vec![255u8; 40 * 40 * 4];
    /// let mut s = AaSurface::new(40, 40, &mut buf).unwrap();
    /// s.draw_soft_shadow(UiRect::new(8, 8, 24, 16), 6.0, 4.0, 2.0, 22);
    /// ```
    pub fn draw_soft_shadow(
        &mut self,
        rect: UiRect,
        radius: f32,
        blur_px: f32,
        offset_y: f32,
        max_alpha: u8,
    ) {
        if rect.width <= 0 || rect.height <= 0 || max_alpha == 0 || blur_px <= 0.0 {
            return;
        }
        let blur = blur_px.clamp(1.0, 20.0);
        let pad = blur.ceil() as i32 + 2;
        let x0 = (rect.x - pad).max(0);
        let y0 = ((rect.y as f32 + offset_y).floor() as i32 - pad).max(0);
        let x1 = (rect.right() + pad).min(self.width);
        let y1 = ((rect.bottom() as f32 + offset_y).ceil() as i32 + pad).min(self.height);

        let cx = rect.x as f32 + rect.width as f32 * 0.5;
        let cy = rect.y as f32 + offset_y + rect.height as f32 * 0.5;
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
                    let a = ((t * t) * f32::from(max_alpha)).round() as u8;
                    if a > 0 {
                        self.blend_pixel(px, py, RgbaColor::new(15, 23, 42, a));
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
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![255u8; 40 * 24 * 4];
    /// let mut s = AaSurface::new(40, 24, &mut buf).unwrap();
    /// s.draw_rounded_rect(UiRect::new(2, 2, 36, 20), 7.0, RgbaColor::rgb(10, 132, 255), None);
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
                // Fast interior path for large cards/panels away from edges & rounded corners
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

    /// Draws an elevated macOS-style white rounded section card with soft shadow and hairline border.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Card bounds.
    /// * `radius` - Corner radius in pixels.
    ///
    /// # Returns
    /// * `()` - Draws shadow + rounded card.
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
    /// AaSurface::new(80, 60, &mut buf).unwrap().draw_elevated_card(UiRect::new(8, 8, 64, 44), 10.0);
    /// ```
    pub fn draw_elevated_card(&mut self, rect: UiRect, radius: f32) {
        self.draw_soft_shadow(rect, radius, 5.0, 2.0, 16);
        self.draw_rounded_rect(
            rect,
            radius,
            ModernPalette::CARD_BG,
            Some((ModernPalette::CARD_BORDER, 1.0)),
        );
    }

    /// Renders a modern macOS-style pill button background and returns the foreground text ink color.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Pill bounding box.
    /// * `radius` - Corner radius in pixels (typically `7.0` scaled by DPI).
    /// * `style` - Visual style (`Secondary`, `Primary`, `Segment`, `Destructive`).
    /// * `hovered` - Whether mouse hovers this pill.
    /// * `pressed` - Whether mouse button is pressed on this pill.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Recommended foreground label/icon color for contrast.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::{AaSurface, PillVisualStyle};
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![245u8; 80 * 32 * 4];
    /// let mut s = AaSurface::new(80, 32, &mut buf).unwrap();
    /// let fg = s.draw_pill(UiRect::new(4, 2, 72, 28), 7.0, PillVisualStyle::Primary, false, false);
    /// assert_eq!(fg.r, 255);
    /// ```
    pub fn draw_pill(
        &mut self,
        rect: UiRect,
        radius: f32,
        style: PillVisualStyle,
        hovered: bool,
        pressed: bool,
    ) -> RgbaColor {
        match style {
            PillVisualStyle::Primary => {
                let fill = if pressed {
                    ModernPalette::ACCENT_PRESS
                } else if hovered {
                    ModernPalette::ACCENT_HOVER
                } else {
                    ModernPalette::ACCENT
                };
                self.draw_soft_shadow(rect, radius, 3.5, 1.0, 24);
                self.draw_rounded_rect(rect, radius, fill, None);
                RgbaColor::white()
            }
            PillVisualStyle::Segment { selected: true } => {
                let fill = if pressed {
                    ModernPalette::ACCENT_PRESS
                } else if hovered {
                    ModernPalette::ACCENT_HOVER
                } else {
                    ModernPalette::ACCENT
                };
                self.draw_soft_shadow(rect, radius, 2.5, 1.0, 20);
                self.draw_rounded_rect(rect, radius, fill, None);
                RgbaColor::white()
            }
            PillVisualStyle::Segment { selected: false } => {
                if pressed {
                    self.draw_rounded_rect(rect, radius, RgbaColor::new(15, 23, 42, 26), None);
                } else if hovered {
                    self.draw_rounded_rect(rect, radius, RgbaColor::new(255, 255, 255, 210), None);
                }
                ModernPalette::TEXT_PRIMARY
            }
            PillVisualStyle::Destructive if hovered || pressed => {
                let fill = if pressed {
                    ModernPalette::DANGER_PRESS_BG
                } else {
                    ModernPalette::DANGER_HOVER_BG
                };
                self.draw_rounded_rect(
                    rect,
                    radius,
                    fill,
                    Some((ModernPalette::DANGER_BORDER, 1.0)),
                );
                ModernPalette::DANGER_TEXT
            }
            PillVisualStyle::Secondary | PillVisualStyle::Destructive => {
                let (fill, border) = if pressed {
                    (
                        ModernPalette::PILL_PRESS_BG,
                        ModernPalette::PILL_HOVER_BORDER,
                    )
                } else if hovered {
                    (
                        ModernPalette::PILL_HOVER_BG,
                        ModernPalette::PILL_HOVER_BORDER,
                    )
                } else {
                    (ModernPalette::PILL_BG, ModernPalette::PILL_BORDER)
                };
                self.draw_soft_shadow(rect, radius, 2.5, 1.0, 12);
                self.draw_rounded_rect(rect, radius, fill, Some((border, 1.0)));
                ModernPalette::TEXT_PRIMARY
            }
            PillVisualStyle::Disabled => {
                self.draw_rounded_rect(
                    rect,
                    radius,
                    ModernPalette::SEGMENT_TRACK,
                    Some((ModernPalette::CARD_BORDER, 1.0)),
                );
                ModernPalette::TEXT_MUTED
            }
        }
    }

    /// Draws a sleek macOS-style dropdown selector pill with right-side chevron `▾` and returns the text box.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Full dropdown pill bounds.
    /// * `radius` - Corner radius in pixels.
    /// * `hovered` - Whether pointer hovers the dropdown.
    /// * `active` - Whether the dropdown menu is currently open.
    /// * `chevron_pad` - Width reserved on the right for the `▾` chevron in pixels.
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
    /// let text_rc = s.draw_dropdown_pill(UiRect::new(4, 2, 112, 28), 7.0, false, false, 24);
    /// assert!(text_rc.width > 60);
    /// ```
    pub fn draw_dropdown_pill(
        &mut self,
        rect: UiRect,
        radius: f32,
        hovered: bool,
        active: bool,
        chevron_pad: i32,
    ) -> UiRect {
        let fill = if hovered {
            ModernPalette::PILL_HOVER_BG
        } else {
            ModernPalette::PILL_BG
        };
        let (border, bw) = if active {
            (ModernPalette::ACCENT, 1.5)
        } else if hovered {
            (ModernPalette::PILL_HOVER_BORDER, 1.0)
        } else {
            (ModernPalette::PILL_BORDER, 1.0)
        };
        self.draw_soft_shadow(rect, radius, 2.5, 1.0, 10);
        self.draw_rounded_rect(rect, radius, fill, Some((border, bw)));

        // Subtle capsule badge on right holding crisp downward chevron
        let cx = rect.right() - chevron_pad / 2 - 2;
        let cy = rect.y + rect.height / 2;
        let chev_r = (rect.height as f32 * 0.14).clamp(3.0, 6.0);
        let chev_col = if active {
            ModernPalette::ACCENT
        } else {
            ModernPalette::TEXT_SECONDARY
        };
        self.draw_aa_line(
            cx as f32 - chev_r,
            cy as f32 - chev_r * 0.45,
            cx as f32,
            cy as f32 + chev_r * 0.55,
            1.6,
            chev_col,
        );
        self.draw_aa_line(
            cx as f32,
            cy as f32 + chev_r * 0.55,
            cx as f32 + chev_r,
            cy as f32 - chev_r * 0.45,
            1.6,
            chev_col,
        );

        let left_pad = (chevron_pad / 2).max(8);
        UiRect::new(
            rect.x + left_pad,
            rect.y,
            (rect.width - left_pad - chevron_pad).max(1),
            rect.height,
        )
    }

    /// Draws a modern rounded numeric stepper control (`[ − ]  value  [ + ]`) and returns `(minus_rect, center_rect, plus_rect)`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Full stepper bounds.
    /// * `radius` - Outer corner radius in pixels.
    /// * `hovered_part` - `Some(-1)` for minus, `Some(0)` for center text, `Some(1)` for plus, or `None`.
    /// * `focused` - Whether keyboard digit entry is focused on this stepper.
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
    /// let (m, c, p) = s.draw_stepper_pill(UiRect::new(4, 2, 112, 26), 7.0, None, false);
    /// assert!(m.width > 16 && c.width > 20 && p.width > 16);
    /// ```
    pub fn draw_stepper_pill(
        &mut self,
        rect: UiRect,
        radius: f32,
        hovered_part: Option<i8>,
        focused: bool,
    ) -> (UiRect, UiRect, UiRect) {
        let btn_w = rect.height.clamp(22, (rect.width / 3).max(22));
        let minus_rc = UiRect::new(rect.x, rect.y, btn_w, rect.height);
        let plus_rc = UiRect::new(rect.right() - btn_w, rect.y, btn_w, rect.height);
        let center_rc = UiRect::new(
            minus_rc.right(),
            rect.y,
            (plus_rc.x - minus_rc.right()).max(1),
            rect.height,
        );

        let (border, bw) = if focused {
            (ModernPalette::ACCENT, 1.5)
        } else if hovered_part.is_some() {
            (ModernPalette::PILL_HOVER_BORDER, 1.0)
        } else {
            (ModernPalette::PILL_BORDER, 1.0)
        };
        self.draw_soft_shadow(rect, radius, 2.5, 1.0, 10);
        self.draw_rounded_rect(rect, radius, ModernPalette::PILL_BG, Some((border, bw)));

        if hovered_part == Some(-1) {
            self.fill_rect(minus_rc.inset(2, 2), ModernPalette::PILL_HOVER_BG);
        } else if hovered_part == Some(1) {
            self.fill_rect(plus_rc.inset(2, 2), ModernPalette::PILL_HOVER_BG);
        }

        // Hairline separators around center numeric readout
        self.fill_rect(
            UiRect::new(minus_rc.right(), rect.y + 4, 1, (rect.height - 8).max(1)),
            ModernPalette::CARD_BORDER,
        );
        self.fill_rect(
            UiRect::new(plus_rc.x, rect.y + 4, 1, (rect.height - 8).max(1)),
            ModernPalette::CARD_BORDER,
        );

        let arm = (rect.height as f32 * 0.18).clamp(3.5, 6.0);
        let mcx = minus_rc.x as f32 + minus_rc.width as f32 * 0.5;
        let mcy = minus_rc.y as f32 + minus_rc.height as f32 * 0.5;
        self.draw_aa_line(
            mcx - arm,
            mcy,
            mcx + arm,
            mcy,
            1.6,
            ModernPalette::TEXT_PRIMARY,
        );

        let pcx = plus_rc.x as f32 + plus_rc.width as f32 * 0.5;
        let pcy = plus_rc.y as f32 + plus_rc.height as f32 * 0.5;
        self.draw_aa_line(
            pcx - arm,
            pcy,
            pcx + arm,
            pcy,
            1.6,
            ModernPalette::TEXT_PRIMARY,
        );
        self.draw_aa_line(
            pcx,
            pcy - arm,
            pcx,
            pcy + arm,
            1.6,
            ModernPalette::TEXT_PRIMARY,
        );

        (minus_rc, center_rc, plus_rc)
    }

    /// Draws a modern rounded color picker pill with a circular/rounded swatch dot and optional right text rect.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Button bounds.
    /// * `radius` - Outer pill corner radius.
    /// * `swatch` - Active RGBA color.
    /// * `has_label` - `true` to reserve text space to the right of the swatch dot.
    /// * `hovered` - Hover state.
    /// * `pressed` - Press state.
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
    /// let lbl = s.draw_color_pill(UiRect::new(2, 2, 76, 26), 7.0, RgbaColor::rgb(235, 55, 50), true, false, false);
    /// assert!(lbl.width > 20);
    /// ```
    pub fn draw_color_pill(
        &mut self,
        rect: UiRect,
        radius: f32,
        swatch: RgbaColor,
        has_label: bool,
        hovered: bool,
        pressed: bool,
    ) -> UiRect {
        let _ = self.draw_pill(rect, radius, PillVisualStyle::Secondary, hovered, pressed);
        let pad = (rect.height / 5).max(4);
        let dot_size = (rect.height - pad * 2).max(10);
        let dot_rect = if has_label {
            UiRect::new(rect.x + pad + 2, rect.y + pad, dot_size, dot_size)
        } else {
            let w = (rect.width - pad * 2).max(10);
            UiRect::new(rect.x + (rect.width - w) / 2, rect.y + pad, w, dot_size)
        };
        let opaque_swatch = RgbaColor::rgb(swatch.r, swatch.g, swatch.b);
        self.draw_rounded_rect(
            dot_rect,
            (dot_size as f32 * 0.35).min(6.0),
            opaque_swatch,
            Some((RgbaColor::new(15, 23, 42, 60), 1.0)),
        );
        if has_label {
            UiRect::new(
                dot_rect.right() + 4,
                rect.y,
                (rect.right() - dot_rect.right() - 8).max(1),
                rect.height,
            )
        } else {
            UiRect::new(rect.x, rect.y, 0, 0)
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
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::modern_ui::AaSurface;
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let mut buf = vec![255u8; 24 * 24 * 4];
    /// AaSurface::new(24, 24, &mut buf).unwrap().draw_checkmark(UiRect::new(2, 2, 20, 20), RgbaColor::rgb(10, 132, 255));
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
    /// let icon = RgbaImage::filled(16, 16, RgbaColor::new(10, 132, 255, 180)).unwrap();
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
