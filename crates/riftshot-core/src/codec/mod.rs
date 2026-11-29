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

/// Local wall-clock timestamp components used to build default `YYYYMMDD_HHMMSS` save filenames.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct SaveTimestamp {
    /// Four-digit Gregorian calendar year (e.g. `2026`).
    pub year: u16,
    /// Calendar month (`1..=12`).
    pub month: u8,
    /// Day of month (`1..=31`).
    pub day: u8,
    /// 24-hour clock hour (`0..=23`).
    pub hour: u8,
    /// Minute (`0..=59`).
    pub minute: u8,
    /// Second (`0..=59`).
    pub second: u8,
}

impl SaveTimestamp {
    /// Creates a [`SaveTimestamp`] from local calendar and 24-hour clock fields.
    ///
    /// # Arguments
    /// * `year` - Four-digit Gregorian year.
    /// * `month` - Month (`1..=12`).
    /// * `day` - Day of month (`1..=31`).
    /// * `hour` - Hour (`0..=23`).
    /// * `minute` - Minute (`0..=59`).
    /// * `second` - Second (`0..=59`).
    ///
    /// # Returns
    /// * [`SaveTimestamp`] - Structured timestamp value.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::SaveTimestamp;
    ///
    /// let ts = SaveTimestamp::new(2026, 11, 29, 20, 13, 5);
    /// assert_eq!(ts.format_suffix(), "20261129_201305");
    /// ```
    #[must_use]
    pub const fn new(year: u16, month: u8, day: u8, hour: u8, minute: u8, second: u8) -> Self {
        Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        }
    }

    /// Formats this timestamp as a compact `YYYYMMDD_HHMMSS` suffix string.
    ///
    /// # Arguments
    /// * `self` - Timestamp components to format.
    ///
    /// # Returns
    /// * `String` - Zero-padded `YYYYMMDD_HHMMSS` string.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible formatting.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::SaveTimestamp;
    ///
    /// assert_eq!(
    ///     SaveTimestamp::new(2026, 3, 7, 9, 5, 42).format_suffix(),
    ///     "20260307_090542"
    /// );
    /// ```
    #[must_use]
    pub fn format_suffix(&self) -> String {
        format!(
            "{:04}{:02}{:02}_{:02}{:02}{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// Appends a `_YYYYMMDD_HHMMSS` timestamp suffix to a default save filename before any file extension.
///
/// Accepts either a bare stem (e.g. `"RiftShot-Annotated"`) or a filename with extension
/// (e.g. `"RiftShot.png"`). Empty or whitespace-only stems fall back to `"RiftShot"`.
///
/// # Arguments
/// * `default_name` - Base filename or stem suggested by the caller.
/// * `timestamp` - Local wall-clock [`SaveTimestamp`] to embed as the suffix.
///
/// # Returns
/// * `String` - Timestamped filename preserving the original extension when present.
///
/// # Errors / Exceptions
/// * None. Infallible formatting.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{SaveTimestamp, format_default_save_filename};
///
/// let ts = SaveTimestamp::new(2026, 11, 29, 20, 13, 21);
/// assert_eq!(
///     format_default_save_filename("RiftShot.png", ts),
///     "RiftShot_20261129_201321.png"
/// );
/// assert_eq!(
///     format_default_save_filename("RiftShot-Annotated.png", ts),
///     "RiftShot-Annotated_20261129_201321.png"
/// );
/// assert_eq!(
///     format_default_save_filename("RiftShot-Stitched", ts),
///     "RiftShot-Stitched_20261129_201321"
/// );
/// ```
#[must_use]
pub fn format_default_save_filename(default_name: &str, timestamp: SaveTimestamp) -> String {
    let trimmed = default_name.trim();
    let (raw_stem, ext) = match trimmed.rsplit_once('.') {
        Some((stem, extension)) if !extension.is_empty() && !extension.contains(['/', '\\']) => {
            (stem.trim(), Some(extension))
        }
        _ => (trimmed, None),
    };
    let stem = if raw_stem.is_empty() {
        "RiftShot"
    } else {
        raw_stem
    };
    let suffix = timestamp.format_suffix();
    match ext {
        Some(extension) => format!("{stem}_{suffix}.{extension}"),
        None => format!("{stem}_{suffix}"),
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

    #[test]
    fn default_save_filename_appends_zero_padded_timestamp_before_extension() {
        let ts = SaveTimestamp::new(2026, 1, 5, 8, 4, 9);
        assert_eq!(
            format_default_save_filename("RiftShot.png", ts),
            "RiftShot_20260105_080409.png"
        );
        assert_eq!(
            format_default_save_filename("RiftShot-Annotated.png", ts),
            "RiftShot-Annotated_20260105_080409.png"
        );
        assert_eq!(
            format_default_save_filename("RiftShot-Stitched", ts),
            "RiftShot-Stitched_20260105_080409"
        );
        assert_eq!(
            format_default_save_filename("   ", ts),
            "RiftShot_20260105_080409"
        );
    }
}
