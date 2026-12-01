//! Unpremultiplied 8-bit sRGB RGBA color representation and hex parsing/formatting.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};

/// Unpremultiplied 8-bit sRGB RGBA color.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RgbaColor {
    /// Red channel (`0..=255`).
    pub r: u8,
    /// Green channel (`0..=255`).
    pub g: u8,
    /// Blue channel (`0..=255`).
    pub b: u8,
    /// Alpha channel (`0` = fully transparent, `255` = fully opaque).
    pub a: u8,
}

impl RgbaColor {
    /// Creates an RGBA color from explicit channel values.
    ///
    /// # Arguments
    /// * `r` - Red channel (`0..=255`).
    /// * `g` - Green channel (`0..=255`).
    /// * `b` - Blue channel (`0..=255`).
    /// * `a` - Alpha channel (`0..=255`).
    ///
    /// # Returns
    /// * [`RgbaColor`] - The constructed color value.
    ///
    /// # Errors / Exceptions
    /// * None. This constructor is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// let red = RgbaColor::new(255, 0, 0, 255);
    /// assert_eq!(red.a, 255);
    /// ```
    #[must_use]
    pub const fn new(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    /// Creates an opaque RGB color (`a = 255`).
    ///
    /// # Arguments
    /// * `r` - Red channel (`0..=255`).
    /// * `g` - Green channel (`0..=255`).
    /// * `b` - Blue channel (`0..=255`).
    ///
    /// # Returns
    /// * [`RgbaColor`] - An opaque RGBA color.
    ///
    /// # Errors / Exceptions
    /// * None. This constructor is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// let accent = RgbaColor::rgb(230, 57, 70);
    /// assert_eq!(accent.a, 255);
    /// ```
    #[must_use]
    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Returns a fully transparent color (`0, 0, 0, 0`).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Fully transparent RGBA color.
    ///
    /// # Errors / Exceptions
    /// * None. This constructor is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// assert_eq!(RgbaColor::transparent(), RgbaColor::new(0, 0, 0, 0));
    /// ```
    #[must_use]
    pub const fn transparent() -> Self {
        Self::new(0, 0, 0, 0)
    }

    /// Returns opaque white (`255, 255, 255, 255`).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Opaque white color.
    ///
    /// # Errors / Exceptions
    /// * None. This constructor is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// assert_eq!(RgbaColor::white(), RgbaColor::rgb(255, 255, 255));
    /// ```
    #[must_use]
    pub const fn white() -> Self {
        Self::rgb(255, 255, 255)
    }

    /// Returns opaque black (`0, 0, 0, 255`).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Opaque black color.
    ///
    /// # Errors / Exceptions
    /// * None. This constructor is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// assert_eq!(RgbaColor::black(), RgbaColor::rgb(0, 0, 0));
    /// ```
    #[must_use]
    pub const fn black() -> Self {
        Self::rgb(0, 0, 0)
    }

    /// Returns a dark gray canvas color (`32, 34, 37, 255`).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Opaque dark gray color suitable for screenshot stitching backgrounds.
    ///
    /// # Errors / Exceptions
    /// * None. This constructor is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// assert_eq!(RgbaColor::dark_gray(), RgbaColor::rgb(32, 34, 37));
    /// ```
    #[must_use]
    pub const fn dark_gray() -> Self {
        Self::rgb(32, 34, 37)
    }

    /// Parses a `#RRGGBB` or `#RRGGBBAA` hexadecimal color string (with or without leading `#`).
    ///
    /// # Arguments
    /// * `hex` - Color string in `RRGGBB`, `#RRGGBB`, `RRGGBBAA`, or `#RRGGBBAA` format.
    ///
    /// # Returns
    /// * `CoreResult<RgbaColor>` - Parsed RGBA color.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] if the string length is not 6 or 8 hex digits,
    ///   or contains non-hexadecimal characters.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// let c = RgbaColor::from_hex("#FF3B30").unwrap();
    /// assert_eq!(c, RgbaColor::new(255, 59, 48, 255));
    /// let translucent = RgbaColor::from_hex("FFEE0080").unwrap();
    /// assert_eq!(translucent.a, 128);
    /// ```
    pub fn from_hex(hex: &str) -> CoreResult<Self> {
        let trimmed = hex.trim().strip_prefix('#').unwrap_or(hex.trim());
        match trimmed.len() {
            6 => {
                let r = parse_hex_byte(&trimmed[0..2])?;
                let g = parse_hex_byte(&trimmed[2..4])?;
                let b = parse_hex_byte(&trimmed[4..6])?;
                Ok(Self::rgb(r, g, b))
            }
            8 => {
                let r = parse_hex_byte(&trimmed[0..2])?;
                let g = parse_hex_byte(&trimmed[2..4])?;
                let b = parse_hex_byte(&trimmed[4..6])?;
                let a = parse_hex_byte(&trimmed[6..8])?;
                Ok(Self::new(r, g, b, a))
            }
            _ => Err(CoreError::InvalidArgument {
                detail: format!("invalid hex color '{hex}': expected #RRGGBB or #RRGGBBAA"),
            }),
        }
    }

    /// Formats the color as an uppercase `#RRGGBBAA` hex string.
    ///
    /// # Arguments
    /// * `self` - The color to format.
    ///
    /// # Returns
    /// * `String` - Formatted `#RRGGBBAA` string.
    ///
    /// # Errors / Exceptions
    /// * None. This formatter is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// assert_eq!(RgbaColor::new(255, 59, 48, 255).to_hex(), "#FF3B30FF");
    /// ```
    #[must_use]
    pub fn to_hex(self) -> String {
        format!("#{:02X}{:02X}{:02X}{:02X}", self.r, self.g, self.b, self.a)
    }

    /// Returns the color as a 4-byte `[r, g, b, a]` array.
    ///
    /// # Arguments
    /// * `self` - The color value.
    ///
    /// # Returns
    /// * `[u8; 4]` - Channel array in RGBA order.
    ///
    /// # Errors / Exceptions
    /// * None. This conversion is infallible.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    ///
    /// assert_eq!(RgbaColor::new(1, 2, 3, 4).to_array(), [1, 2, 3, 4]);
    /// ```
    #[must_use]
    pub const fn to_array(self) -> [u8; 4] {
        [self.r, self.g, self.b, self.a]
    }
}

/// Parses a two-character hexadecimal byte slice.
///
/// # Arguments
/// * `digits` - Two-character ASCII hex slice.
///
/// # Returns
/// * `CoreResult<u8>` - Parsed byte value.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if the slice is not valid base-16 digits.
///
/// # Examples
/// ```ignore
/// let v = parse_hex_byte("FF")?;
/// assert_eq!(v, 255);
/// ```
fn parse_hex_byte(digits: &str) -> CoreResult<u8> {
    u8::from_str_radix(digits, 16).map_err(|_| CoreError::InvalidArgument {
        detail: format!("invalid hex byte '{digits}'"),
    })
}
