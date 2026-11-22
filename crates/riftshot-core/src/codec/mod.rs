//! Pure-Rust PNG, JPEG, and WebP image encoding and decoding.

mod jpeg_codec;
mod png_codec;
mod webp_codec;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Supported output and input raster image formats.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ImageFormat {
    /// Lossless Portable Network Graphics (`image/png`).
    Png,
    /// Baseline DCT JPEG (`image/jpeg`).
    Jpeg,
    /// Lossless VP8L WebP (`image/webp`).
    Webp,
}

impl ImageFormat {
    /// Parses an [`ImageFormat`] from a format name or file extension (case-insensitive).
    ///
    /// # Arguments
    /// * `ext` - Format name or extension such as `"png"`, `"jpg"`, `"jpeg"`, or `"webp"` (optional leading `.`).
    ///
    /// # Returns
    /// * `CoreResult<ImageFormat>` - Matched format variant.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::UnsupportedFormat`] if the extension is not recognized.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::ImageFormat;
    ///
    /// assert_eq!(ImageFormat::from_extension("PNG").unwrap(), ImageFormat::Png);
    /// assert_eq!(ImageFormat::from_extension(".jpg").unwrap(), ImageFormat::Jpeg);
    /// assert_eq!(ImageFormat::from_extension("webp").unwrap(), ImageFormat::Webp);
    /// ```
    pub fn from_extension(ext: &str) -> CoreResult<Self> {
        let normalized = ext.trim().trim_start_matches('.').to_ascii_lowercase();
        match normalized.as_str() {
            "png" => Ok(Self::Png),
            "jpg" | "jpeg" => Ok(Self::Jpeg),
            "webp" => Ok(Self::Webp),
            _ => Err(CoreError::UnsupportedFormat {
                format: ext.to_string(),
            }),
        }
    }

    /// Infers an [`ImageFormat`] from a filesystem path's extension.
    ///
    /// # Arguments
    /// * `path` - File path whose extension is inspected.
    ///
    /// # Returns
    /// * `CoreResult<ImageFormat>` - Matched format variant.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::UnsupportedFormat`] if the path has no extension or an unknown extension.
    ///
    /// # Examples
    /// ```
    /// use std::path::Path;
    /// use riftshot_core::codec::ImageFormat;
    ///
    /// assert_eq!(ImageFormat::from_path(Path::new("shot.webp")).unwrap(), ImageFormat::Webp);
    /// ```
    pub fn from_path(path: &Path) -> CoreResult<Self> {
        let ext = path.extension().and_then(|e| e.to_str()).ok_or_else(|| {
            CoreError::UnsupportedFormat {
                format: path.display().to_string(),
            }
        })?;
        Self::from_extension(ext)
    }

    /// Returns the canonical lowercase file extension for this format.
    ///
    /// # Arguments
    /// * `self` - Target format.
    ///
    /// # Returns
    /// * `&'static str` - `"png"`, `"jpg"`, or `"webp"`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible lookup.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::ImageFormat;
    ///
    /// assert_eq!(ImageFormat::Jpeg.default_extension(), "jpg");
    /// ```
    #[must_use]
    pub const fn default_extension(self) -> &'static str {
        match self {
            Self::Png => "png",
            Self::Jpeg => "jpg",
            Self::Webp => "webp",
        }
    }

    /// Returns the standard MIME media type for this format.
    ///
    /// # Arguments
    /// * `self` - Target format.
    ///
    /// # Returns
    /// * `&'static str` - `"image/png"`, `"image/jpeg"`, or `"image/webp"`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible lookup.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::ImageFormat;
    ///
    /// assert_eq!(ImageFormat::Webp.mime_type(), "image/webp");
    /// ```
    #[must_use]
    pub const fn mime_type(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Webp => "image/webp",
        }
    }
}

/// Configuration options for encoding an [`RgbaImage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodeOptions {
    /// Target output container/codec format.
    pub format: ImageFormat,
    /// Quality hint (`1..=100`, default `90`); used by JPEG and ignored by lossless PNG/WebP.
    #[serde(default = "default_quality")]
    pub quality: u8,
}

/// Default encoding quality (`90`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `u8` - Default JPEG quality `90`.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_quality(), 90);
/// ```
const fn default_quality() -> u8 {
    90
}

impl Default for EncodeOptions {
    /// Creates default PNG encoding options with quality `90`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`EncodeOptions`] - Default PNG encoding options.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::{EncodeOptions, ImageFormat};
    ///
    /// let opts = EncodeOptions::default();
    /// assert_eq!(opts.format, ImageFormat::Png);
    /// assert_eq!(opts.quality, 90);
    /// ```
    fn default() -> Self {
        Self {
            format: ImageFormat::Png,
            quality: default_quality(),
        }
    }
}

impl EncodeOptions {
    /// Constructs [`EncodeOptions`] for a specific format and quality (`1..=100`).
    ///
    /// # Arguments
    /// * `format` - Target image format.
    /// * `quality` - Quality factor clamped to `1..=100`.
    ///
    /// # Returns
    /// * [`EncodeOptions`] - Configured encode options.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-range quality values are safely clamped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::{EncodeOptions, ImageFormat};
    ///
    /// let opts = EncodeOptions::new(ImageFormat::Jpeg, 85);
    /// assert_eq!(opts.quality, 85);
    /// ```
    #[must_use]
    pub fn new(format: ImageFormat, quality: u8) -> Self {
        Self {
            format,
            quality: quality.clamp(1, 100),
        }
    }
}

/// Detects the image format from leading magic bytes.
///
/// # Arguments
/// * `bytes` - Encoded image byte slice.
///
/// # Returns
/// * `CoreResult<ImageFormat>` - Detected [`ImageFormat`].
///
/// # Errors / Exceptions
/// * Returns [`CoreError::UnsupportedFormat`] if the magic signature is unrecognized or truncated.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{ImageFormat, detect_format};
///
/// assert_eq!(detect_format(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]).unwrap(), ImageFormat::Png);
/// assert_eq!(detect_format(&[0xFF, 0xD8, 0xFF, 0xE0]).unwrap(), ImageFormat::Jpeg);
/// ```
pub fn detect_format(bytes: &[u8]) -> CoreResult<ImageFormat> {
    if bytes.len() >= 8 && bytes[..8] == [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Ok(ImageFormat::Png);
    }
    if bytes.len() >= 3 && bytes[0] == 0xFF && bytes[1] == 0xD8 && bytes[2] == 0xFF {
        return Ok(ImageFormat::Jpeg);
    }
    if bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP" {
        return Ok(ImageFormat::Webp);
    }
    Err(CoreError::UnsupportedFormat {
        format: "unrecognized magic header".to_string(),
    })
}

/// Encodes an [`RgbaImage`] into PNG, JPEG, or WebP bytes.
///
/// # Arguments
/// * `image` - Source RGBA8 image buffer.
/// * `options` - Target format and quality settings.
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Encoded binary payload ready to save or copy.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if the underlying encoder rejects the image (for instance, dimensions exceeding codec limits).
///
/// # Examples
/// ```
/// use riftshot_core::codec::{EncodeOptions, ImageFormat, decode_image, encode_image};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let img = RgbaImage::filled(8, 6, RgbaColor::rgb(40, 120, 200)).unwrap();
/// let bytes = encode_image(&img, EncodeOptions::new(ImageFormat::Png, 90)).unwrap();
/// let decoded = decode_image(&bytes).unwrap();
/// assert_eq!(decoded, img);
/// ```
pub fn encode_image(image: &RgbaImage, options: EncodeOptions) -> CoreResult<Vec<u8>> {
    let quality = options.quality.clamp(1, 100);
    match options.format {
        ImageFormat::Png => png_codec::encode_png(image),
        ImageFormat::Jpeg => jpeg_codec::encode_jpeg(image, quality),
        ImageFormat::Webp => webp_codec::encode_webp_lossless(image),
    }
}

/// Decodes PNG, JPEG, or lossless WebP bytes into an [`RgbaImage`].
///
/// # Arguments
/// * `bytes` - Encoded image bytes with a valid PNG, JPEG, or RIFF/WEBP header.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded RGBA8 image buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::UnsupportedFormat`] if the format signature is unknown.
/// * Returns [`CoreError::CodecError`] if the image bitstream is corrupted or uses an unsupported profile.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{EncodeOptions, ImageFormat, decode_image, encode_image};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let img = RgbaImage::filled(4, 4, RgbaColor::new(10, 20, 30, 200)).unwrap();
/// let webp = encode_image(&img, EncodeOptions::new(ImageFormat::Webp, 90)).unwrap();
/// assert_eq!(decode_image(&webp).unwrap(), img);
/// ```
pub fn decode_image(bytes: &[u8]) -> CoreResult<RgbaImage> {
    match detect_format(bytes)? {
        ImageFormat::Png => png_codec::decode_png(bytes),
        ImageFormat::Jpeg => jpeg_codec::decode_jpeg(bytes),
        ImageFormat::Webp => webp_codec::decode_webp(bytes),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    fn sample_gradient(w: u32, h: u32, with_alpha: bool) -> RgbaImage {
        let mut img = RgbaImage::filled(w, h, RgbaColor::black()).expect("valid");
        for y in 0..h {
            for x in 0..w {
                let r = ((x * 255) / w.max(1)) as u8;
                let g = ((y * 255) / h.max(1)) as u8;
                let b = (((x + y) * 127) / (w + h).max(1)) as u8;
                let a = if with_alpha && (x + y) % 5 == 0 {
                    180
                } else {
                    255
                };
                img.set_pixel(x, y, RgbaColor::new(r, g, b, a));
            }
        }
        img
    }

    #[test]
    fn png_round_trip_is_bit_exact() {
        let img = sample_gradient(37, 29, true);
        let bytes = encode_image(&img, EncodeOptions::new(ImageFormat::Png, 90)).expect("png ok");
        assert_eq!(detect_format(&bytes).expect("detect"), ImageFormat::Png);
        let decoded = decode_image(&bytes).expect("decode png");
        assert_eq!(decoded, img);
    }

    #[test]
    fn webp_lossless_round_trip_is_bit_exact() {
        let img = sample_gradient(43, 31, true);
        let bytes = encode_image(&img, EncodeOptions::new(ImageFormat::Webp, 90)).expect("webp ok");
        assert_eq!(detect_format(&bytes).expect("detect"), ImageFormat::Webp);
        let decoded = decode_image(&bytes).expect("decode webp");
        assert_eq!(decoded, img);
    }

    #[test]
    fn jpeg_round_trip_preserves_dimensions_and_colors_closely() {
        let img = sample_gradient(32, 24, false);
        let bytes = encode_image(&img, EncodeOptions::new(ImageFormat::Jpeg, 95)).expect("jpeg ok");
        assert_eq!(detect_format(&bytes).expect("detect"), ImageFormat::Jpeg);
        let decoded = decode_image(&bytes).expect("decode jpeg");
        assert_eq!((decoded.width(), decoded.height()), (32, 24));
        let mut max_diff = 0i32;
        for y in 0..24 {
            for x in 0..32 {
                let a = img.pixel(x, y).expect("in bounds");
                let b = decoded.pixel(x, y).expect("in bounds");
                max_diff = max_diff
                    .max((i32::from(a.r) - i32::from(b.r)).abs())
                    .max((i32::from(a.g) - i32::from(b.g)).abs())
                    .max((i32::from(a.b) - i32::from(b.b)).abs());
            }
        }
        assert!(
            max_diff <= 15,
            "unexpected jpeg max channel diff: {max_diff}"
        );
    }
}
