//! Per-tab Beautify panel state (padding, corner radius, shadow, backdrop, aspect) for the Windows Editor.
//!
//! The panel is stored per [`WinEditorTab`](super::WinEditorTab) so every tab keeps its own Beautify
//! configuration, and converts into [`riftshot_core::beautify::BeautifyConfig`] on the Copy, Save,
//! Send to Stitcher, and Stitch Tabs export path.

use riftshot_core::beautify::{AspectPreset, BackdropFill, BeautifyConfig};
use riftshot_core::image_buf::RgbaColor;

use crate::state::wtr;

/// Backdrop preset selectable inside the Editor Beautify drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinBackdropPreset {
    /// Parchment vertical gradient matching the core default frame.
    Parchment,
    /// Solid white backdrop.
    White,
    /// Solid near-black ink backdrop.
    Dark,
}

/// Target aspect preset selectable inside the Editor Beautify drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WinAspectPreset {
    /// No aspect constraint (framed canvas hugs the screenshot).
    None,
    /// 16:9 widescreen.
    Wide,
    /// 4:3 classic.
    Classic,
    /// 1:1 square.
    Square,
}

/// Per-tab Beautify panel configuration for the Windows annotation Editor.
///
/// Persists independently per panel tab and feeds [`Self::to_core_config`] on the Copy, Save,
/// Send to Stitcher, and Stitch Tabs export path so each tab keeps its own framed output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WinBeautifyPanel {
    /// Whether Beautify framing is applied on Copy, Save, Send to Stitcher, and Stitch Tabs for this tab.
    pub enabled: bool,
    /// Uniform padding around the screenshot in pixels.
    pub padding: u32,
    /// Screenshot corner radius in pixels.
    pub corner_radius: u32,
    /// Draw a soft drop shadow under the framed screenshot.
    pub shadow: bool,
    /// Backdrop fill painted behind the framed screenshot.
    pub backdrop: WinBackdropPreset,
    /// Optional target aspect ratio for the framed canvas.
    pub aspect: WinAspectPreset,
}

impl Default for WinBeautifyPanel {
    /// Creates the default Beautify panel (disabled, core-default framing values).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Disabled panel with 64px padding, 16px radius, shadow on, parchment backdrop.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinBeautifyPanel;
    ///
    /// let panel = WinBeautifyPanel::default();
    /// assert!(!panel.enabled);
    /// assert_eq!(panel.padding, 64);
    /// ```
    fn default() -> Self {
        Self {
            enabled: false,
            padding: 64,
            corner_radius: 16,
            shadow: true,
            backdrop: WinBackdropPreset::Parchment,
            aspect: WinAspectPreset::None,
        }
    }
}

impl WinBeautifyPanel {
    /// Converts this panel into the core [`BeautifyConfig`] used by `render_beautified`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`BeautifyConfig`] - Core framing configuration matching this panel.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinBeautifyPanel;
    ///
    /// let cfg = WinBeautifyPanel::default().to_core_config();
    /// assert_eq!(cfg.padding, 64);
    /// assert_eq!(cfg.corner_radius, 16);
    /// ```
    #[must_use]
    pub const fn to_core_config(&self) -> BeautifyConfig {
        BeautifyConfig {
            padding: self.padding,
            corner_radius: self.corner_radius,
            shadow: self.shadow,
            backdrop: self.backdrop.core_backdrop(),
            aspect: self.aspect.core_aspect(),
        }
    }
}

impl WinBackdropPreset {
    /// Returns the [`BackdropFill`] for this panel's preset.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`BackdropFill`] - Solid or vertical-gradient backdrop matching the preset.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let fill = WinBackdropPreset::Parchment.core_backdrop();
    /// ```
    #[must_use]
    pub const fn core_backdrop(self) -> BackdropFill {
        match self {
            Self::Parchment => BackdropFill::Vertical {
                top: RgbaColor::rgb(245, 245, 247),
                bottom: RgbaColor::rgb(225, 228, 232),
            },
            Self::White => BackdropFill::Solid(RgbaColor::rgb(255, 255, 255)),
            Self::Dark => BackdropFill::Solid(RgbaColor::rgb(29, 29, 31)),
        }
    }
}

impl WinAspectPreset {
    /// Returns the [`AspectPreset`] for this panel's preset.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Option<AspectPreset>`] - `None` when no aspect constraint is selected.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let aspect = WinAspectPreset::Wide.core_aspect();
    /// ```
    #[must_use]
    pub const fn core_aspect(self) -> Option<AspectPreset> {
        match self {
            Self::None => None,
            Self::Wide => Some(AspectPreset::Wide),
            Self::Classic => Some(AspectPreset::Classic),
            Self::Square => Some(AspectPreset::Square),
        }
    }
}

impl WinBackdropPreset {
    /// Returns the localized i18n label key for a backdrop preset.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static str` - Translation key such as `editor.beautify.backdrop.parchment`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let key = WinBackdropPreset::White.label_key();
    /// ```
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::Parchment => "editor.beautify.backdrop.parchment",
            Self::White => "editor.beautify.backdrop.white",
            Self::Dark => "editor.beautify.backdrop.dark",
        }
    }
}

impl WinAspectPreset {
    /// Returns the localized i18n label key for an aspect preset.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static str` - Translation key such as `editor.beautify.aspect.wide`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let key = WinAspectPreset::Wide.label_key();
    /// ```
    #[must_use]
    pub const fn label_key(self) -> &'static str {
        match self {
            Self::None => "editor.beautify.aspect.none",
            Self::Wide => "editor.beautify.aspect.wide",
            Self::Classic => "editor.beautify.aspect.classic",
            Self::Square => "editor.beautify.aspect.square",
        }
    }
}

impl WinBackdropPreset {
    /// Returns the localized caption for this backdrop preset in the active `i18n` locale.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static str` - Localized preset label.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinBackdropPreset;
    /// use riftshot_win_shell::state::switch_language;
    ///
    /// switch_language("en");
    /// assert_eq!(WinBackdropPreset::White.label(), "White");
    /// ```
    #[must_use]
    pub fn label(self) -> &'static str {
        wtr(self.label_key())
    }
}

impl WinAspectPreset {
    /// Returns the localized caption for this aspect preset in the active `i18n` locale.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static str` - Localized preset label.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinAspectPreset;
    /// use riftshot_win_shell::state::switch_language;
    ///
    /// switch_language("en");
    /// assert_eq!(WinAspectPreset::Wide.label(), "16:9");
    /// ```
    #[must_use]
    pub fn label(self) -> &'static str {
        wtr(self.label_key())
    }
}

/// Computes the framed canvas size (`width`, `height`) for `img_w` ￗ `img_h` under `panel`.
///
/// Mirrors the core `render_beautified` sizing math so the cheap live-preview outline matches the
/// real framed export exactly.
///
/// # Arguments
/// * `panel` - Active Beautify panel (padding, aspect).
/// * `img_w` - Source screenshot width in pixels.
/// * `img_h` - Source screenshot height in pixels.
///
/// # Returns
/// * `(u32, u32)` - Framed canvas dimensions in pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (w, h) = framed_size(&panel, 1000, 500);
/// ```
#[must_use]
pub fn framed_size(panel: &WinBeautifyPanel, img_w: u32, img_h: u32) -> (u32, u32) {
    let mut width = img_w.saturating_add(panel.padding * 2).max(1);
    let mut height = img_h.saturating_add(panel.padding * 2).max(1);
    let Some(aspect) = panel.aspect.core_aspect() else {
        return (width, height);
    };
    let (rw, rh) = aspect.ratio();
    if u64::from(width) * u64::from(rh) > u64::from(height) * u64::from(rw) {
        height = u32::try_from((u64::from(width) * u64::from(rh) / u64::from(rw)).max(1))
            .unwrap_or(height);
    } else {
        width = u32::try_from((u64::from(height) * u64::from(rw) / u64::from(rh)).max(1))
            .unwrap_or(width);
    }
    (width, height)
}

/// Applies a signed stepper delta to a Beautify pixel parameter, clamping cleanly to `0..=512`.
///
/// # Arguments
/// * `current` - Current unsigned pixel value (`0..=512`).
/// * `delta` - Signed increment or decrement.
///
/// # Returns
/// * `u32` - Updated pixel value clamped to `0..=512`.
///
/// # Errors / Exceptions
/// * None. Arithmetic runs in `i32` before clamping so negative deltas never underflow `u32`.
///
/// # Examples
/// ```
/// use riftshot_win_shell::editor::clamp_beautify_step;
///
/// assert_eq!(clamp_beautify_step(64, -8), 56);
/// assert_eq!(clamp_beautify_step(4, -8), 0);
/// assert_eq!(clamp_beautify_step(510, 8), 512);
/// ```
#[must_use]
pub fn clamp_beautify_step(current: u32, delta: i32) -> u32 {
    (current.min(512) as i32)
        .saturating_add(delta)
        .clamp(0, 512) as u32
}

#[cfg(test)]
mod tests {
    use super::{WinAspectPreset, WinBackdropPreset, WinBeautifyPanel, framed_size};
    use riftshot_core::beautify::{AspectPreset, BackdropFill};
    use riftshot_core::image_buf::RgbaColor;

    #[test]
    fn default_panel_is_disabled_with_core_default_framing() {
        let panel = WinBeautifyPanel::default();
        assert!(!panel.enabled);
        assert_eq!(panel.padding, 64);
        assert_eq!(panel.corner_radius, 16);
        assert!(panel.shadow);
        assert_eq!(panel.backdrop, WinBackdropPreset::Parchment);
        assert_eq!(panel.aspect, WinAspectPreset::None);
    }

    #[test]
    fn core_config_maps_presets_and_values() {
        let panel = WinBeautifyPanel {
            enabled: true,
            padding: 32,
            corner_radius: 8,
            shadow: false,
            backdrop: WinBackdropPreset::Dark,
            aspect: WinAspectPreset::Square,
        };
        let cfg = panel.to_core_config();
        assert_eq!(cfg.padding, 32);
        assert_eq!(cfg.corner_radius, 8);
        assert!(!cfg.shadow);
        assert_eq!(cfg.aspect, Some(AspectPreset::Square));
        match cfg.backdrop {
            BackdropFill::Solid(c) => assert_eq!(c, RgbaColor::rgb(29, 29, 31)),
            _ => panic!("dark preset must map to a solid fill"),
        }
    }

    #[test]
    fn framed_size_adds_padding_and_honors_aspect() {
        let panel = WinBeautifyPanel {
            aspect: WinAspectPreset::None,
            ..WinBeautifyPanel::default()
        };
        assert_eq!(framed_size(&panel, 1000, 500), (1128, 628));

        let wide = WinBeautifyPanel {
            aspect: WinAspectPreset::Wide,
            ..panel
        };
        // 1128 * 9 < 628 * 16 -> height grows to match 16:9 (integer division, same as core)
        assert_eq!(framed_size(&wide, 1000, 500), (1128, 634));

        let square = WinBeautifyPanel {
            aspect: WinAspectPreset::Square,
            ..panel
        };
        assert_eq!(framed_size(&square, 1000, 500), (1128, 1128));
    }

    #[test]
    fn preset_label_keys_are_stable() {
        assert_eq!(
            WinBackdropPreset::Parchment.label_key(),
            "editor.beautify.backdrop.parchment"
        );
        assert_eq!(
            WinAspectPreset::Classic.label_key(),
            "editor.beautify.aspect.classic"
        );
    }

    #[test]
    fn clamp_beautify_step_handles_negative_deltas_without_underflow() {
        assert_eq!(super::clamp_beautify_step(64, -8), 56);
        assert_eq!(super::clamp_beautify_step(4, -8), 0);
        assert_eq!(super::clamp_beautify_step(0, -4), 0);
        assert_eq!(super::clamp_beautify_step(508, 8), 512);
    }
}
