//! `DESIGN.md`-compliant Apple museum-gallery design tokens, anti-aliased SDF renderer, and popover controls for Windows.
//!
//! Enforces the exact `DESIGN.md` color palette (`#0066cc` Action Blue, `#0071e3` Focus Blue,
//! `#2997ff` Sky Link Blue on dark, `#ffffff` / `#f5f5f7` / `#fafafc` light canvases,
//! `#272729` / `#2a2a2c` / `#252527` / `#000000` dark tiles), strict border-radius grammar
//! (`0 / 5 / 8 / 11 / 18 / pill`), zero chrome drop-shadows, the single product-imagery shadow
//! (`rgba(0, 0, 0, 0.22) 3px 5px 30px`), and system-wide `scale(0.95)` press feedback.

mod chips;
#[cfg(windows)]
mod frame;
#[cfg(windows)]
mod popover;
mod surface;
#[cfg(windows)]
pub mod win32;

pub use surface::AaSurface;
#[cfg(windows)]
pub(crate) use surface::scale_rect_centered;

use riftshot_core::image_buf::RgbaColor;

/// Exact color tokens verbatim from `DESIGN.md` (`colors:`).
#[derive(Debug, Clone, Copy)]
pub struct DesignTokens;

impl DesignTokens {
    /// Action Blue (`#0066cc`) — the single interactive brand color on light surfaces.
    pub const PRIMARY: RgbaColor = RgbaColor::rgb(0x00, 0x66, 0xCC);
    /// Focus Blue (`#0071e3`) — 2px keyboard focus ring and selected configurator chip border.
    pub const PRIMARY_FOCUS: RgbaColor = RgbaColor::rgb(0x00, 0x71, 0xE3);
    /// Sky Link Blue (`#2997ff`) — interactive accent strictly on dark tiles and dark overlay.
    pub const PRIMARY_ON_DARK: RgbaColor = RgbaColor::rgb(0x29, 0x97, 0xFF);

    /// Near-Black Ink (`#1d1d1f`) — primary headlines, body copy, and dark utility button fill.
    pub const INK: RgbaColor = RgbaColor::rgb(0x1D, 0x1D, 0x1F);
    /// Body (`#1d1d1f`) — primary reading copy on light surfaces.
    pub const BODY: RgbaColor = RgbaColor::rgb(0x1D, 0x1D, 0x1F);
    /// Body On Dark (`#ffffff`) — primary text on dark tiles and the `#000000` global nav bar.
    pub const BODY_ON_DARK: RgbaColor = RgbaColor::rgb(0xFF, 0xFF, 0xFF);
    /// Body Muted (`#cccccc`) — secondary text on dark surfaces.
    pub const BODY_MUTED: RgbaColor = RgbaColor::rgb(0xCC, 0xCC, 0xCC);
    /// Ink Muted 80 (`#333333`) — secondary Pearl capsule button ink and footer text.
    pub const INK_MUTED_80: RgbaColor = RgbaColor::rgb(0x33, 0x33, 0x33);
    /// Ink Muted 48 (`#7a7a7a`) — disabled text, hints, captions, and fine-print.
    pub const INK_MUTED_48: RgbaColor = RgbaColor::rgb(0x7A, 0x7A, 0x7A);

    /// Divider Soft (`#f0f0f0`) — subtle row divider and Pearl capsule soft ring.
    pub const DIVIDER_SOFT: RgbaColor = RgbaColor::rgb(0xF0, 0xF0, 0xF0);
    /// Hairline (`#e0e0e0`) — 1px hairline border on store utility cards and option chips.
    pub const HAIRLINE: RgbaColor = RgbaColor::rgb(0xE0, 0xE0, 0xE0);
    /// Translucent hairline (`rgba(0, 0, 0, 0.08)`) for frosted bars and pill inputs.
    pub const HAIRLINE_TRANSLUCENT: RgbaColor = RgbaColor::new(0x00, 0x00, 0x00, 20);

    /// Pure White (`#ffffff`) — dominant canvas, utility cards, option chips, and inputs.
    pub const CANVAS: RgbaColor = RgbaColor::rgb(0xFF, 0xFF, 0xFF);
    /// Parchment (`#f5f5f7`) — signature Apple off-white for alternating light tiles and utility views.
    pub const CANVAS_PARCHMENT: RgbaColor = RgbaColor::rgb(0xF5, 0xF5, 0xF7);
    /// Frosted Parchment (`rgba(245, 245, 247, 0.80)`) for floating bars over imagery.
    pub const CANVAS_PARCHMENT_FROSTED: RgbaColor = RgbaColor::new(0xF5, 0xF5, 0xF7, 204);
    /// Pearl Button (`#fafafc`) — near-white secondary capsule surface distinct against Parchment.
    pub const SURFACE_PEARL: RgbaColor = RgbaColor::rgb(0xFA, 0xFA, 0xFC);
    /// Near-Black Tile 1 (`#272729`) — primary dark gallery studio canvas.
    pub const SURFACE_TILE_1: RgbaColor = RgbaColor::rgb(0x27, 0x27, 0x29);
    /// Near-Black Tile 2 (`#2a2a2c`) — micro-step lighter dark tile for adjacent dark separation.
    pub const SURFACE_TILE_2: RgbaColor = RgbaColor::rgb(0x2A, 0x2A, 0x2C);
    /// Near-Black Tile 3 (`#252527`) — micro-step darker dark tile for embedded viewer wells & progress tracks.
    pub const SURFACE_TILE_3: RgbaColor = RgbaColor::rgb(0x25, 0x25, 0x27);
    /// Pure Black (`#000000`) — true void reserved for `global-nav` tab bar and photographic overlay dim masks.
    pub const SURFACE_BLACK: RgbaColor = RgbaColor::rgb(0x00, 0x00, 0x00);
    /// Translucent Chip Gray (`#d2d2d7`) — base color for circular floating controls.
    pub const SURFACE_CHIP_TRANSLUCENT: RgbaColor = RgbaColor::rgb(0xD2, 0xD2, 0xD7);
    /// Translucent Chip Gray at 64% alpha (`rgba(210, 210, 215, 0.64)`).
    pub const SURFACE_CHIP_TRANSLUCENT_ALPHA: RgbaColor = RgbaColor::new(0xD2, 0xD2, 0xD7, 163);
    /// Foreground ink on Action Blue (`#ffffff`).
    pub const ON_PRIMARY: RgbaColor = RgbaColor::rgb(0xFF, 0xFF, 0xFF);
    /// Foreground ink on dark tiles (`#ffffff`).
    pub const ON_DARK: RgbaColor = RgbaColor::rgb(0xFF, 0xFF, 0xFF);
}

/// Strict border radius scale from `DESIGN.md` (`rounded:`), measured in 96-DPI pixels.
#[derive(Debug, Clone, Copy)]
pub struct DesignRadius;

impl DesignRadius {
    /// `0px` — full-bleed product tiles and edge-to-edge navigation strips.
    pub const NONE: i32 = 0;
    /// `5px` — subtle inline color swatches and micro chips.
    pub const XS: i32 = 5;
    /// `8px` — `button-dark-utility` and inline card imagery.
    pub const SM: i32 = 8;
    /// `11px` — `button-pearl-capsule` secondary buttons.
    pub const MD: i32 = 11;
    /// `18px` — `store-utility-card` containers.
    pub const LG: i32 = 18;

    /// Returns the exact full-pill corner radius (`height * 0.5`) for capsule buttons and chips.
    ///
    /// # Arguments
    /// * `height` - Control height in pixels.
    ///
    /// # Returns
    /// * `f32` - Half of `height` clamped to `>= 0.0`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::modern_ui::DesignRadius;
    ///
    /// assert_eq!(DesignRadius::pill_radius(30), 15.0);
    /// ```
    #[must_use]
    pub fn pill_radius(height: i32) -> f32 {
        (height.max(0) as f32) * 0.5
    }
}

/// Button and chip component grammar mapped directly from `DESIGN.md` (`components:`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ButtonVisualStyle {
    /// `button-primary` — Action Blue (`#0066cc`), white text, full pill (`rounded.pill`), `scale(0.95)` press.
    Primary,
    /// `button-secondary-pill` — White fill, `1px #0066cc` border, Action Blue text, full pill, `scale(0.95)` press.
    SecondaryPill,
    /// `button-pearl-capsule` — Pearl (`#fafafc`), `3px #f0f0f0` soft ring, `#333333` text, `11px` radius.
    PearlCapsule,
    /// `button-dark-utility` — Near-Black Ink (`#1d1d1f`), white text, `8px` radius.
    DarkUtility,
    /// `configurator-option-chip` / `-selected` — White fill, `1px #e0e0e0` or `2px #0071e3`, full pill.
    OptionChip {
        /// Whether this option chip is currently selected.
        selected: bool,
    },
    /// `button-icon-circular` — Translucent Chip Gray (`rgba(210,210,215,0.64)`), `#1d1d1f` glyph, full circle.
    CircularIcon,
    /// Inactive disabled control (`#f5f5f7` fill, `1px #e0e0e0` border, `#7a7a7a` ink).
    Disabled,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::UiRect;

    #[test]
    fn aa_surface_renders_design_tokens_cards_buttons_dropdowns_and_steppers() {
        let mut buf = vec![0u8; 260 * 140 * 4];
        let mut surf = AaSurface::new(260, 140, &mut buf).expect("valid surface");
        surf.clear(DesignTokens::CANVAS_PARCHMENT);
        surf.draw_utility_card(UiRect::new(10, 10, 240, 120), 18.0);
        let fg = surf.draw_button(
            UiRect::new(20, 20, 88, 30),
            96,
            ButtonVisualStyle::Primary,
            false,
        );
        assert_eq!(fg, DesignTokens::ON_PRIMARY);
        let dd_txt = surf.draw_dropdown_chip(UiRect::new(20, 60, 120, 28), true, false, 24);
        assert!(dd_txt.width > 60);
        let (m, c, p) = surf.draw_stepper_chip(UiRect::new(148, 60, 88, 28), true, false, false);
        assert_eq!(m.right(), c.x);
        assert_eq!(c.right(), p.x);
        surf.draw_focus_ring(UiRect::new(20, 20, 88, 30), 15.0);
        surf.draw_product_shadow(UiRect::new(40, 30, 60, 40), 0.0, 96);
        surf.draw_dashed_rect(UiRect::new(10, 96, 80, 28), 4.0, 3.0);
        surf.draw_dashed_line(100.0, 98.0, 180.0, 124.0, 4.0, 3.0);
        surf.draw_feathered_circle(215.0, 110.0, 10.0);
    }
}
