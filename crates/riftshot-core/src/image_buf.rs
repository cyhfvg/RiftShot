//! RGBA8 pixel buffer representation, color utilities, alpha blending, and resampling.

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

/// Validated RGBA8 image buffer stored in row-major top-down order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl RgbaImage {
    /// Creates a new [`RgbaImage`] after validating non-zero dimensions and exact byte length.
    ///
    /// # Arguments
    /// * `width` - Image width in pixels (must be `>= 1`).
    /// * `height` - Image height in pixels (must be `>= 1`).
    /// * `data` - Row-major RGBA8 pixel bytes (`width * height * 4` bytes).
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Validated image buffer.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `width == 0`, `height == 0`, or byte count overflows `usize`.
    /// * Returns [`CoreError::BufferSizeMismatch`] if `data.len() != width * height * 4`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaImage;
    ///
    /// let img = RgbaImage::new(2, 2, vec![255; 16]).unwrap();
    /// assert_eq!((img.width(), img.height()), (2, 2));
    /// ```
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> CoreResult<Self> {
        let expected = checked_rgba_len(width, height)?;
        if data.len() != expected {
            return Err(CoreError::BufferSizeMismatch {
                expected,
                actual: data.len(),
            });
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Creates a new [`RgbaImage`] filled uniformly with a single color.
    ///
    /// # Arguments
    /// * `width` - Image width in pixels (must be `>= 1`).
    /// * `height` - Image height in pixels (must be `>= 1`).
    /// * `color` - Fill color applied to every pixel.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Newly allocated image filled with `color`.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `width == 0`, `height == 0`, or size overflows `usize`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(4, 3, RgbaColor::white()).unwrap();
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::white()));
    /// ```
    pub fn filled(width: u32, height: u32, color: RgbaColor) -> CoreResult<Self> {
        let expected = checked_rgba_len(width, height)?;
        let pixel_count = expected / 4;
        let mut data = Vec::with_capacity(expected);
        let px = color.to_array();
        for _ in 0..pixel_count {
            data.extend_from_slice(&px);
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Creates a new fully transparent [`RgbaImage`].
    ///
    /// # Arguments
    /// * `width` - Image width in pixels (must be `>= 1`).
    /// * `height` - Image height in pixels (must be `>= 1`).
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Zero-initialized transparent image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `width == 0`, `height == 0`, or size overflows `usize`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::transparent(2, 2).unwrap();
    /// assert_eq!(img.pixel(1, 1), Some(RgbaColor::transparent()));
    /// ```
    pub fn transparent(width: u32, height: u32) -> CoreResult<Self> {
        let expected = checked_rgba_len(width, height)?;
        Ok(Self {
            width,
            height,
            data: vec![0; expected],
        })
    }

    /// Returns the image width in pixels.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    ///
    /// # Returns
    /// * `u32` - Width in pixels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(10, 5, RgbaColor::black()).unwrap();
    /// assert_eq!(img.width(), 10);
    /// ```
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Returns the image height in pixels.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    ///
    /// # Returns
    /// * `u32` - Height in pixels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(10, 5, RgbaColor::black()).unwrap();
    /// assert_eq!(img.height(), 5);
    /// ```
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Borrows the raw RGBA8 byte buffer.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    ///
    /// # Returns
    /// * `&[u8]` - Contiguous row-major RGBA8 slice.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(2, 2, RgbaColor::black()).unwrap();
    /// assert_eq!(img.as_bytes().len(), 16);
    /// ```
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// Mutably borrows the raw RGBA8 byte buffer.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable image reference.
    ///
    /// # Returns
    /// * `&mut [u8]` - Contiguous mutable row-major RGBA8 slice.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(1, 1, RgbaColor::black()).unwrap();
    /// img.as_bytes_mut()[0] = 42;
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::rgb(42, 0, 0)));
    /// ```
    #[must_use]
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Consumes the image and returns its backing RGBA8 byte vector.
    ///
    /// # Arguments
    /// * `self` - Owned image buffer.
    ///
    /// # Returns
    /// * `Vec<u8>` - Underlying row-major RGBA8 bytes.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible conversion.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let bytes = RgbaImage::filled(1, 1, RgbaColor::white()).unwrap().into_bytes();
    /// assert_eq!(bytes, vec![255, 255, 255, 255]);
    /// ```
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    /// Reads the pixel at `(x, y)`, returning `None` if out of bounds.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    /// * `x` - Horizontal pixel coordinate (`0..width`).
    /// * `y` - Vertical pixel coordinate (`0..height`).
    ///
    /// # Returns
    /// * `Option<RgbaColor>` - Pixel color if in bounds, or `None` otherwise.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds reads return `None`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(2, 2, RgbaColor::rgb(10, 20, 30)).unwrap();
    /// assert_eq!(img.pixel(1, 1), Some(RgbaColor::rgb(10, 20, 30)));
    /// assert_eq!(img.pixel(2, 0), None);
    /// ```
    #[must_use]
    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> Option<RgbaColor> {
        let idx = self.pixel_offset(x, y)?;
        Some(RgbaColor::new(
            self.data[idx],
            self.data[idx + 1],
            self.data[idx + 2],
            self.data[idx + 3],
        ))
    }

    /// Overwrites the pixel at `(x, y)` directly if in bounds.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable image reference.
    /// * `x` - Horizontal pixel coordinate.
    /// * `y` - Vertical pixel coordinate.
    /// * `color` - Replacement RGBA color.
    ///
    /// # Returns
    /// * `bool` - `true` if the pixel was in bounds and written; `false` otherwise.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds writes are safely ignored.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::transparent(2, 2).unwrap();
    /// assert!(img.set_pixel(0, 1, RgbaColor::white()));
    /// assert!(!img.set_pixel(5, 5, RgbaColor::white()));
    /// ```
    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, color: RgbaColor) -> bool {
        let Some(idx) = self.pixel_offset(x, y) else {
            return false;
        };
        self.data[idx] = color.r;
        self.data[idx + 1] = color.g;
        self.data[idx + 2] = color.b;
        self.data[idx + 3] = color.a;
        true
    }

    /// Alpha-blends `color` over the existing pixel at `(x, y)` using Porter-Duff source-over compositing.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable target image.
    /// * `x` - Signed horizontal coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `y` - Signed vertical coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `color` - Source RGBA color.
    /// * `coverage` - Additional anti-aliasing coverage in `0.0..=1.0`.
    ///
    /// # Returns
    /// * `()` - Updates pixel in place when in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Coordinates outside image bounds are safely clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(4, 4, RgbaColor::black()).unwrap();
    /// img.blend_pixel_coverage(1, 1, RgbaColor::new(255, 0, 0, 255), 0.5);
    /// let px = img.pixel(1, 1).unwrap();
    /// assert!(px.r >= 127 && px.r <= 128);
    /// ```
    #[inline]
    pub fn blend_pixel_coverage(&mut self, x: i32, y: i32, color: RgbaColor, coverage: f32) {
        if x < 0 || y < 0 || coverage <= 0.0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        let Some(idx) = self.pixel_offset(ux, uy) else {
            return;
        };

        let sa = (f32::from(color.a) / 255.0) * coverage.clamp(0.0, 1.0);
        if sa <= 0.0 {
            return;
        }
        if sa >= 1.0 {
            self.data[idx] = color.r;
            self.data[idx + 1] = color.g;
            self.data[idx + 2] = color.b;
            self.data[idx + 3] = 255;
            return;
        }

        let da = f32::from(self.data[idx + 3]) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            return;
        }

        let sr = f32::from(color.r);
        let sg = f32::from(color.g);
        let sb = f32::from(color.b);
        let dr = f32::from(self.data[idx]);
        let dg = f32::from(self.data[idx + 1]);
        let db = f32::from(self.data[idx + 2]);

        let inv_sa = 1.0 - sa;
        let r = (sr * sa + dr * da * inv_sa) / out_a;
        let g = (sg * sa + dg * da * inv_sa) / out_a;
        let b = (sb * sa + db * da * inv_sa) / out_a;

        self.data[idx] = r.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Reduces the alpha of the pixel at `(x, y)` toward `0` using destination-out compositing.
    ///
    /// Erasing reveals whatever pixels were drawn before this session burned in redactions,
    /// so annotations painted underneath an eraser stroke become visible again.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable target image.
    /// * `x` - Signed horizontal coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `y` - Signed vertical coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `coverage` - Erase strength in `0.0..=1.0` (`1.0` fully erases the pixel).
    ///
    /// # Returns
    /// * `()` - Updates pixel in place when in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Coordinates outside image bounds are safely clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(2, 2, RgbaColor::black()).unwrap();
    /// img.erase_pixel_coverage(0, 0, 1.0);
    /// assert_eq!(img.pixel(0, 0).unwrap().a, 0);
    /// ```
    #[inline]
    pub fn erase_pixel_coverage(&mut self, x: i32, y: i32, coverage: f32) {
        if x < 0 || y < 0 || coverage <= 0.0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        let Some(idx) = self.pixel_offset(ux, uy) else {
            return;
        };

        let cov = coverage.clamp(0.0, 1.0);
        if cov >= 1.0 {
            self.data[idx + 3] = 0;
            return;
        }

        let da = f32::from(self.data[idx + 3]) / 255.0;
        if da <= 0.0 {
            return;
        }
        let out_a = da * (1.0 - cov);
        if out_a <= 0.0 {
            self.data[idx + 3] = 0;
            return;
        }
        let scale = out_a / da;
        self.data[idx] = (f32::from(self.data[idx]) * scale)
            .round()
            .clamp(0.0, 255.0) as u8;
        self.data[idx + 1] = (f32::from(self.data[idx + 1]) * scale)
            .round()
            .clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = (f32::from(self.data[idx + 2]) * scale)
            .round()
            .clamp(0.0, 255.0) as u8;
        self.data[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Blends a fluorescent highlighter tint over `(x, y)` using multiply-style darkening so dark text remains crisp.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable target image.
    /// * `x` - Signed horizontal coordinate.
    /// * `y` - Signed vertical coordinate.
    /// * `color` - Highlighter color (alpha controls tint strength).
    /// * `coverage` - Anti-aliasing coverage in `0.0..=1.0`.
    ///
    /// # Returns
    /// * `()` - Updates pixel in place when in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds coordinates are clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(2, 2, RgbaColor::white()).unwrap();
    /// img.blend_highlighter_pixel(0, 0, RgbaColor::new(255, 255, 0, 128), 1.0);
    /// let px = img.pixel(0, 0).unwrap();
    /// assert_eq!(px.r, 255);
    /// assert!(px.b < 200);
    /// ```
    #[inline]
    pub fn blend_highlighter_pixel(&mut self, x: i32, y: i32, color: RgbaColor, coverage: f32) {
        if x < 0 || y < 0 || coverage <= 0.0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        let Some(idx) = self.pixel_offset(ux, uy) else {
            return;
        };

        let strength = (f32::from(color.a) / 255.0) * coverage.clamp(0.0, 1.0);
        if strength <= 0.0 {
            return;
        }

        let dr = f32::from(self.data[idx]) / 255.0;
        let dg = f32::from(self.data[idx + 1]) / 255.0;
        let db = f32::from(self.data[idx + 2]) / 255.0;
        let sr = f32::from(color.r) / 255.0;
        let sg = f32::from(color.g) / 255.0;
        let sb = f32::from(color.b) / 255.0;

        let mr = dr * sr;
        let mg = dg * sg;
        let mb = db * sb;

        let out_r = dr + (mr - dr) * strength;
        let out_g = dg + (mg - dg) * strength;
        let out_b = db + (mb - db) * strength;

        self.data[idx] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
        self.data[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Copies pixels from `src` onto `self` starting at `(dst_x, dst_y)` using Porter-Duff source-over blending.
    ///
    /// # Arguments
    /// * `&mut self` - Destination image buffer.
    /// * `src` - Source image to blit.
    /// * `dst_x` - Destination top-left X pixel coordinate.
    /// * `dst_y` - Destination top-left Y pixel coordinate.
    ///
    /// # Returns
    /// * `()` - Copies all overlapping pixels into `self`.
    ///
    /// # Errors / Exceptions
    /// * None. Pixels outside destination bounds are safely clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut dst = RgbaImage::filled(4, 4, RgbaColor::black()).unwrap();
    /// let src = RgbaImage::filled(2, 2, RgbaColor::white()).unwrap();
    /// dst.blit_over(&src, 1, 1);
    /// assert_eq!(dst.pixel(1, 1), Some(RgbaColor::white()));
    /// assert_eq!(dst.pixel(0, 0), Some(RgbaColor::black()));
    /// ```
    pub fn blit_over(&mut self, src: &Self, dst_x: u32, dst_y: u32) {
        if dst_x >= self.width || dst_y >= self.height || src.width == 0 || src.height == 0 {
            return;
        }
        let copy_w = src.width.min(self.width - dst_x) as usize;
        let copy_h = src.height.min(self.height - dst_y) as usize;
        let src_stride = src.width as usize * 4;
        let dst_stride = self.width as usize * 4;
        let dst_x = dst_x as usize;
        let dst_y = dst_y as usize;
        for row in 0..copy_h {
            let src_off = row * src_stride;
            let dst_off = (dst_y + row) * dst_stride + dst_x * 4;
            let mut col = 0usize;
            while col < copy_w {
                let alpha = src.data[src_off + col * 4 + 3];
                if alpha == 255 {
                    let start = col;
                    col += 1;
                    while col < copy_w && src.data[src_off + col * 4 + 3] == 255 {
                        col += 1;
                    }
                    let nbytes = (col - start) * 4;
                    let from = src_off + start * 4;
                    let to = dst_off + start * 4;
                    self.data[to..to + nbytes].copy_from_slice(&src.data[from..from + nbytes]);
                } else if alpha > 0 {
                    let at = src_off + col * 4;
                    let color =
                        RgbaColor::new(src.data[at], src.data[at + 1], src.data[at + 2], alpha);
                    self.blend_pixel_coverage(
                        (dst_x + col) as i32,
                        (dst_y + row) as i32,
                        color,
                        1.0,
                    );
                    col += 1;
                } else {
                    col += 1;
                }
            }
        }
    }

    /// Writes `count` copies of `color` along one row, clipped to the image width.
    ///
    /// # Arguments
    /// * `&mut self` - Destination image.
    /// * `x` - First pixel column.
    /// * `y` - Row.
    /// * `count` - Number of pixels to write.
    /// * `color` - Color copied into every pixel of the span.
    ///
    /// # Returns
    /// * `()` - Overwrites the clipped span.
    ///
    /// # Errors / Exceptions
    /// * None. A span past the right edge is shortened. An out-of-range row is ignored.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(4, 1, RgbaColor::black()).unwrap();
    /// img.fill_span(1, 0, 2, RgbaColor::white());
    /// assert_eq!(img.pixel(1, 0), Some(RgbaColor::white()));
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::black()));
    /// ```
    pub fn fill_span(&mut self, x: u32, y: u32, count: u32, color: RgbaColor) {
        if count == 0 || y >= self.height || x >= self.width {
            return;
        }
        let count = (count as usize).min(self.width as usize - x as usize);
        let start = (y as usize * self.width as usize + x as usize) * 4;
        let pixel = [color.r, color.g, color.b, color.a];
        for chunk in self.data[start..start + count * 4].chunks_exact_mut(4) {
            chunk.copy_from_slice(&pixel);
        }
    }

    /// Resizes the image to `(new_width, new_height)` using bilinear interpolation.
    ///
    /// # Arguments
    /// * `&self` - Source image buffer.
    /// * `new_width` - Target width in pixels (`>= 1`).
    /// * `new_height` - Target height in pixels (`>= 1`).
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Resampled RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `new_width == 0`, `new_height == 0`, or size overflows `usize`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let src = RgbaImage::filled(4, 4, RgbaColor::rgb(100, 150, 200)).unwrap();
    /// let resized = src.resize_bilinear(8, 2).unwrap();
    /// assert_eq!((resized.width(), resized.height()), (8, 2));
    /// assert_eq!(resized.pixel(3, 1), Some(RgbaColor::rgb(100, 150, 200)));
    /// ```
    pub fn resize_bilinear(&self, new_width: u32, new_height: u32) -> CoreResult<Self> {
        if new_width == self.width && new_height == self.height {
            return Ok(self.clone());
        }
        let byte_len = checked_rgba_len(new_width, new_height)?;
        let mut out = vec![0u8; byte_len];

        let scale_x = f64::from(self.width) / f64::from(new_width);
        let scale_y = f64::from(self.height) / f64::from(new_height);
        let max_sx = self.width - 1;
        let max_sy = self.height - 1;

        for dy in 0..new_height {
            let src_y = ((f64::from(dy) + 0.5) * scale_y - 0.5).clamp(0.0, f64::from(max_sy));
            let y0 = src_y.floor() as u32;
            let y1 = (y0 + 1).min(max_sy);
            let fy = src_y - f64::from(y0);

            for dx in 0..new_width {
                let src_x = ((f64::from(dx) + 0.5) * scale_x - 0.5).clamp(0.0, f64::from(max_sx));
                let x0 = src_x.floor() as u32;
                let x1 = (x0 + 1).min(max_sx);
                let fx = src_x - f64::from(x0);

                let c00 = self.pixel_unchecked_clamped(x0, y0);
                let c10 = self.pixel_unchecked_clamped(x1, y0);
                let c01 = self.pixel_unchecked_clamped(x0, y1);
                let c11 = self.pixel_unchecked_clamped(x1, y1);

                let w00 = (1.0 - fx) * (1.0 - fy);
                let w10 = fx * (1.0 - fy);
                let w01 = (1.0 - fx) * fy;
                let w11 = fx * fy;

                let dst_idx = ((dy as usize) * (new_width as usize) + (dx as usize)) * 4;
                for ch in 0..4 {
                    let val = f64::from(c00[ch]) * w00
                        + f64::from(c10[ch]) * w10
                        + f64::from(c01[ch]) * w01
                        + f64::from(c11[ch]) * w11;
                    out[dst_idx + ch] = val.round().clamp(0.0, 255.0) as u8;
                }
            }
        }

        Ok(Self {
            width: new_width,
            height: new_height,
            data: out,
        })
    }

    /// Computes the byte offset for pixel `(x, y)` if in bounds.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    /// * `x` - Horizontal pixel coordinate.
    /// * `y` - Vertical pixel coordinate.
    ///
    /// # Returns
    /// * `Option<usize>` - Starting byte index in `self.data`, or `None` if out of bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible bounds check.
    ///
    /// # Examples
    /// ```ignore
    /// let off = img.pixel_offset(0, 0);
    /// assert_eq!(off, Some(0));
    /// ```
    #[inline]
    fn pixel_offset(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let row = (y as usize).checked_mul(self.width as usize)?;
        let pixel_idx = row.checked_add(x as usize)?;
        pixel_idx.checked_mul(4)
    }

    /// Reads an RGBA array at `(x, y)` clamped to valid image bounds.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    /// * `x` - Horizontal coordinate (clamped to `width - 1`).
    /// * `y` - Vertical coordinate (clamped to `height - 1`).
    ///
    /// # Returns
    /// * `[u8; 4]` - Pixel bytes at the clamped coordinate.
    ///
    /// # Errors / Exceptions
    /// * None. Safe because [`RgbaImage`] guarantees `width >= 1` and `height >= 1`.
    ///
    /// # Examples
    /// ```ignore
    /// let rgba = img.pixel_unchecked_clamped(0, 0);
    /// ```
    #[inline]
    fn pixel_unchecked_clamped(&self, x: u32, y: u32) -> [u8; 4] {
        let cx = x.min(self.width - 1);
        let cy = y.min(self.height - 1);
        let idx = ((cy as usize) * (self.width as usize) + (cx as usize)) * 4;
        [
            self.data[idx],
            self.data[idx + 1],
            self.data[idx + 2],
            self.data[idx + 3],
        ]
    }
}

/// Computes `width * height * 4` with overflow and zero-dimension checks.
///
/// # Arguments
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
///
/// # Returns
/// * `CoreResult<usize>` - Exact byte length for an RGBA8 buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidDimensions`] if either dimension is zero or multiplication overflows `usize`.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::checked_rgba_len;
///
/// assert_eq!(checked_rgba_len(10, 20).unwrap(), 800);
/// assert!(checked_rgba_len(0, 20).is_err());
/// ```
pub fn checked_rgba_len(width: u32, height: u32) -> CoreResult<usize> {
    if width == 0 || height == 0 {
        return Err(CoreError::InvalidDimensions { width, height });
    }
    let w = usize::try_from(width).map_err(|_| CoreError::InvalidDimensions { width, height })?;
    let h = usize::try_from(height).map_err(|_| CoreError::InvalidDimensions { width, height })?;
    w.checked_mul(h)
        .and_then(|px| px.checked_mul(4))
        .ok_or(CoreError::InvalidDimensions { width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_formatting_round_trip() {
        let parsed = RgbaColor::from_hex("#1A2B3C").expect("valid 6-digit hex");
        assert_eq!(parsed, RgbaColor::new(0x1A, 0x2B, 0x3C, 0xFF));
        assert_eq!(parsed.to_hex(), "#1A2B3CFF");

        let with_alpha = RgbaColor::from_hex("1a2b3c80").expect("valid 8-digit hex");
        assert_eq!(with_alpha.a, 0x80);
        assert!(RgbaColor::from_hex("#12345").is_err());
        assert!(RgbaColor::from_hex("#GGGGGG").is_err());
    }

    #[test]
    fn image_validation_rejects_bad_dimensions_and_lengths() {
        assert!(RgbaImage::new(0, 10, vec![]).is_err());
        assert!(RgbaImage::new(2, 2, vec![0; 12]).is_err());
    }

    #[test]
    fn bilinear_resize_preserves_solid_color() {
        let solid = RgbaImage::filled(5, 3, RgbaColor::new(40, 120, 220, 255)).expect("valid");
        let resized = solid.resize_bilinear(13, 7).expect("resize succeeds");
        assert_eq!((resized.width(), resized.height()), (13, 7));
        for y in 0..7 {
            for x in 0..13 {
                assert_eq!(resized.pixel(x, y), Some(RgbaColor::new(40, 120, 220, 255)));
            }
        }
    }
}
