//! Beautified screenshot frames with padding, rounded corners, and backdrop fills.

mod render;

pub use render::render_beautified;

use crate::image_buf::RgbaColor;
use serde::{Deserialize, Serialize};

/// Backdrop painted behind the framed screenshot.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BackdropFill {
    /// Single solid color.
    Solid(RgbaColor),
    /// Vertical gradient from `top` to `bottom`.
    Vertical {
        /// Top color.
        top: RgbaColor,
        /// Bottom color.
        bottom: RgbaColor,
    },
}

/// Target aspect ratio for the framed canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AspectPreset {
    /// 16:9 widescreen.
    Wide,
    /// 4:3 classic.
    Classic,
    /// 1:1 square.
    Square,
}

impl AspectPreset {
    /// Returns `(width, height)` ratio units.
    #[must_use]
    pub const fn ratio(self) -> (u32, u32) {
        match self {
            Self::Wide => (16, 9),
            Self::Classic => (4, 3),
            Self::Square => (1, 1),
        }
    }
}

/// Beautified frame configuration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct BeautifyConfig {
    /// Uniform padding around the screenshot in pixels.
    pub padding: u32,
    /// Screenshot corner radius in pixels.
    pub corner_radius: u32,
    /// Draw a soft drop shadow under the screenshot.
    pub shadow: bool,
    /// Backdrop fill.
    pub backdrop: BackdropFill,
    /// Optional target aspect ratio.
    pub aspect: Option<AspectPreset>,
}

impl Default for BeautifyConfig {
    fn default() -> Self {
        Self {
            padding: 64,
            corner_radius: 16,
            shadow: true,
            backdrop: BackdropFill::Vertical {
                top: RgbaColor::rgb(245, 245, 247),
                bottom: RgbaColor::rgb(225, 228, 232),
            },
            aspect: None,
        }
    }
}
