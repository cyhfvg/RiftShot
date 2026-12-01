//! Anti-aliased `configurator-option-chip` controls (dropdowns, steppers, color swatches, checkmarks) for [`AaSurface`].

use riftshot_core::image_buf::RgbaColor;

use super::surface::scale_rect_centered;
use super::{AaSurface, ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::ui::UiRect;

impl<'a> AaSurface<'a> {
    /// Draws a full-pill `configurator-option-chip` dropdown selector with crisp downward chevron `▾`
    /// and returns the inner text box rectangle.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Full dropdown chip bounds.
    /// * `active` - `true` while popover menu is expanded (upgrades border to `2px #0071e3`).
    /// * `pressed` - `true` while pointer is held down (`transform: scale(0.95)`).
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
    /// let text_rc = s.draw_dropdown_chip(UiRect::new(4, 2, 112, 28), false, false, 24);
    /// assert!(text_rc.width > 60);
    /// ```
    pub fn draw_dropdown_chip(
        &mut self,
        rect: UiRect,
        active: bool,
        pressed: bool,
        chevron_pad: i32,
    ) -> UiRect {
        let target = if pressed {
            scale_rect_centered(rect, 0.95)
        } else {
            rect
        };
        let radius = DesignRadius::pill_radius(target.height);
        let (border, bw) = if active {
            (DesignTokens::PRIMARY_FOCUS, 2.0)
        } else {
            (DesignTokens::HAIRLINE, 1.0)
        };
        self.draw_rounded_rect(target, radius, DesignTokens::CANVAS, Some((border, bw)));

        let cx = target.right() - chevron_pad / 2 - 2;
        let cy = target.y + target.height / 2;
        let chev_r = (target.height as f32 * 0.14).clamp(3.0, 5.5);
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
            target.x + left_pad,
            target.y,
            (target.width - left_pad - chevron_pad).max(1),
            target.height,
        )
    }

    /// Draws a full-pill numeric stepper (`[ − | value | + ]`) conforming to `configurator-option-chip`
    /// and returns `(minus_rect, center_rect, plus_rect)`.
    ///
    /// # Arguments
    /// * `&mut self` - Target surface.
    /// * `rect` - Full stepper bounds.
    /// * `focused` - Upgrades border to `2px #0071e3` when keyboard digit entry is active.
    /// * `minus_pressed` - Applies `0.95` active press feedback to the decrement `−` button.
    /// * `plus_pressed` - Applies `0.95` active press feedback to the increment `+` button.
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
    /// let (m, c, p) = s.draw_stepper_chip(UiRect::new(4, 2, 112, 26), false, false, false);
    /// assert!(m.width > 16 && c.width > 20 && p.width > 16);
    /// ```
    pub fn draw_stepper_chip(
        &mut self,
        rect: UiRect,
        focused: bool,
        minus_pressed: bool,
        plus_pressed: bool,
    ) -> (UiRect, UiRect, UiRect) {
        let target = if minus_pressed || plus_pressed {
            scale_rect_centered(rect, 0.95)
        } else {
            rect
        };
        let radius = DesignRadius::pill_radius(target.height);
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
        self.draw_rounded_rect(target, radius, DesignTokens::CANVAS, Some((border, bw)));

        // Subtle soft dividers flanking the numeric readout
        self.fill_rect(
            UiRect::new(
                minus_rc.right(),
                target.y + 5,
                1,
                (target.height - 10).max(1),
            ),
            DesignTokens::DIVIDER_SOFT,
        );
        self.fill_rect(
            UiRect::new(plus_rc.x, target.y + 5, 1, (target.height - 10).max(1)),
            DesignTokens::DIVIDER_SOFT,
        );

        let base_arm = (target.height as f32 * 0.18).clamp(3.5, 5.5);
        let m_arm = if minus_pressed {
            base_arm * 0.95
        } else {
            base_arm
        };
        let mcx = minus_rc.x as f32 + minus_rc.width as f32 * 0.5;
        let mcy = minus_rc.y as f32 + minus_rc.height as f32 * 0.5;
        self.draw_aa_line(
            mcx - m_arm,
            mcy,
            mcx + m_arm,
            mcy,
            1.5,
            if minus_pressed {
                DesignTokens::PRIMARY
            } else {
                DesignTokens::INK
            },
        );

        let p_arm = if plus_pressed {
            base_arm * 0.95
        } else {
            base_arm
        };
        let pcx = plus_rc.x as f32 + plus_rc.width as f32 * 0.5;
        let pcy = plus_rc.y as f32 + plus_rc.height as f32 * 0.5;
        let p_col = if plus_pressed {
            DesignTokens::PRIMARY
        } else {
            DesignTokens::INK
        };
        self.draw_aa_line(pcx - p_arm, pcy, pcx + p_arm, pcy, 1.5, p_col);
        self.draw_aa_line(pcx, pcy - p_arm, pcx, pcy + p_arm, 1.5, p_col);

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
}
