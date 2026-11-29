//! Modern macOS-aligned anti-aliased UI surface renderer, color tokens, and popover controls for Windows.
//!
//! Replaces legacy Win32 3D-bevel controls (`COMBOBOX`, `WS_EX_CLIENTEDGE` `LISTBOX`/`EDIT`, jagged GDI
//! `RoundRect`) with sub-pixel anti-aliased SDF rounded cards, segmented controls, pills, steppers,
//! soft drop shadows, and a sleek macOS-style floating popover menu.

mod surface;
#[cfg(windows)]
pub mod win32;

pub use surface::AaSurface;

use riftshot_core::image_buf::RgbaColor;

/// Design tokens aligned with the macOS `AppKit` / Aqua light frosted interface.
#[derive(Debug, Clone, Copy)]
pub struct ModernPalette;

impl ModernPalette {
    /// Window sheet background (`#F5F7FA`).
    pub const WINDOW_BG: RgbaColor = RgbaColor::rgb(245, 247, 250);
    /// Top/bottom toolbar surface (`#F7F9FC`).
    pub const BAR_BG: RgbaColor = RgbaColor::rgb(247, 249, 252);
    /// Elevated card surface (`#FFFFFF`).
    pub const CARD_BG: RgbaColor = RgbaColor::rgb(255, 255, 255);
    /// Card hairline border (`#E2E8F0`).
    pub const CARD_BORDER: RgbaColor = RgbaColor::rgb(226, 232, 240);
    /// Section divider hairline (`#DAE2EC`).
    pub const DIVIDER: RgbaColor = RgbaColor::rgb(218, 226, 236);
    /// Segmented control recessed capsule background (`#E9EEF5`).
    pub const SEGMENT_TRACK: RgbaColor = RgbaColor::rgb(233, 238, 245);
    /// Segmented control subtle border (`#DCE4EE`).
    pub const SEGMENT_BORDER: RgbaColor = RgbaColor::rgb(220, 228, 238);
    /// macOS System Blue primary accent (`#0A84FF`).
    pub const ACCENT: RgbaColor = RgbaColor::rgb(10, 132, 255);
    /// Hovered primary accent (`#0071E3`).
    pub const ACCENT_HOVER: RgbaColor = RgbaColor::rgb(0, 113, 227);
    /// Pressed primary accent (`#005EC2`).
    pub const ACCENT_PRESS: RgbaColor = RgbaColor::rgb(0, 94, 194);
    /// Resting secondary pill fill (`#FFFFFF`).
    pub const PILL_BG: RgbaColor = RgbaColor::rgb(255, 255, 255);
    /// Hovered secondary pill fill (`#EEF3FA`).
    pub const PILL_HOVER_BG: RgbaColor = RgbaColor::rgb(238, 243, 250);
    /// Pressed secondary pill fill (`#DEE7F3`).
    pub const PILL_PRESS_BG: RgbaColor = RgbaColor::rgb(222, 231, 243);
    /// Resting secondary pill border (`#CBD5E1`).
    pub const PILL_BORDER: RgbaColor = RgbaColor::rgb(203, 213, 225);
    /// Hovered secondary pill border (`#94A3B8`).
    pub const PILL_HOVER_BORDER: RgbaColor = RgbaColor::rgb(148, 163, 184);
    /// Destructive hover fill (`#FEE2E2`).
    pub const DANGER_HOVER_BG: RgbaColor = RgbaColor::rgb(254, 226, 226);
    /// Destructive pressed fill (`#FECACA`).
    pub const DANGER_PRESS_BG: RgbaColor = RgbaColor::rgb(254, 202, 202);
    /// Destructive border (`#F87171`).
    pub const DANGER_BORDER: RgbaColor = RgbaColor::rgb(248, 113, 113);
    /// Destructive label ink (`#DC2626`).
    pub const DANGER_TEXT: RgbaColor = RgbaColor::rgb(220, 38, 38);
    /// Error banner soft background (`#FEF2F2`).
    pub const ERROR_BANNER_BG: RgbaColor = RgbaColor::rgb(254, 242, 242);
    /// Error banner border (`#FCA5A5`).
    pub const ERROR_BANNER_BORDER: RgbaColor = RgbaColor::rgb(252, 165, 165);
    /// Primary label ink (`#161C26`).
    pub const TEXT_PRIMARY: RgbaColor = RgbaColor::rgb(22, 28, 38);
    /// Secondary label ink (`#5B6B82`).
    pub const TEXT_SECONDARY: RgbaColor = RgbaColor::rgb(91, 107, 130);
    /// Muted hint ink (`#8A99AD`).
    pub const TEXT_MUTED: RgbaColor = RgbaColor::rgb(138, 153, 173);
    /// Selected list row highlight (`#E1F0FF`).
    pub const ROW_SELECTED_BG: RgbaColor = RgbaColor::rgb(225, 240, 255);
    /// Hovered list row highlight (`#F1F5F9`).
    pub const ROW_HOVER_BG: RgbaColor = RgbaColor::rgb(241, 245, 249);
    /// Dark studio preview/editor canvas backdrop (`#1E2127`).
    pub const STUDIO_BG: RgbaColor = RgbaColor::rgb(30, 33, 39);
}

/// Visual style variants for [`AaSurface::draw_pill`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PillVisualStyle {
    /// Standard elevated white pill button with subtle border.
    Secondary,
    /// Accent blue primary/active CTA pill (`Save...`, `Capture+`, active recording).
    Primary,
    /// Ghost/segment item inside a recessed segmented capsule (`Editor` tool strip).
    Segment {
        /// Whether this segment is currently selected.
        selected: bool,
    },
    /// Destructive action pill (`Delete`, `Clear`, `Remove`) turning soft red on hover/press.
    Destructive,
    /// Inactive disabled pill (e.g. `Stitch Tabs` when fewer than 2 tabs are open).
    Disabled,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::UiRect;

    #[test]
    fn aa_surface_renders_cards_pills_dropdowns_and_steppers_without_panics() {
        let mut buf = vec![0u8; 240 * 120 * 4];
        let mut surf = AaSurface::new(240, 120, &mut buf).expect("valid surface");
        surf.clear(ModernPalette::WINDOW_BG);
        surf.draw_elevated_card(UiRect::new(10, 10, 220, 100), 10.0);
        let fg = surf.draw_pill(
            UiRect::new(20, 20, 80, 28),
            7.0,
            PillVisualStyle::Primary,
            true,
            false,
        );
        assert_eq!(fg, RgbaColor::white());
        let dd_txt = surf.draw_dropdown_pill(UiRect::new(20, 56, 120, 28), 7.0, false, true, 24);
        assert!(dd_txt.width > 60);
        let (m, c, p) = surf.draw_stepper_pill(UiRect::new(148, 56, 72, 28), 7.0, Some(1), true);
        assert_eq!(m.right(), c.x);
        assert_eq!(c.right(), p.x);
    }
}
