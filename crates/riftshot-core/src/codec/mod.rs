//! Pure-Rust PNG, JPEG, and WebP image encoding and decoding.

mod jpeg;
mod png_codec;
mod png_quant;
mod webp;

use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::{RgbaImage, checked_rgba_len};
use crate::stitch::{DEFAULT_STITCH_MAX_BYTES, DEFAULT_STITCH_MAX_DIMENSION};

/// Maximum single-axis dimension accepted when decoding untrusted raster files (`16_384` px).
pub(crate) const MAX_DECODE_DIMENSION: u32 = DEFAULT_STITCH_MAX_DIMENSION;
/// Maximum decoded RGBA8 byte footprint accepted (`256 MiB`).
pub(crate) const MAX_DECODE_BYTES: u64 = DEFAULT_STITCH_MAX_BYTES;

/// Validates image header dimensions before allocating full decoded pixel buffers.
///
/// # Arguments
/// * `width` - Decoded image width from file headers.
/// * `height` - Decoded image height from file headers.
///
/// # Returns
/// * `CoreResult<usize>` - Validated RGBA8 byte length (`width * height * 4`).
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidDimensions`] when `width` or `height` is zero, exceeds [`MAX_DECODE_DIMENSION`], or requires more than [`MAX_DECODE_BYTES`].
///
/// # Examples
/// ```ignore
/// let len = validate_decode_dimensions(1920, 1080)?;
/// ```
pub(crate) fn validate_decode_dimensions(width: u32, height: u32) -> CoreResult<usize> {
    if width == 0 || height == 0 || width > MAX_DECODE_DIMENSION || height > MAX_DECODE_DIMENSION {
        return Err(CoreError::InvalidDimensions { width, height });
    }
    let byte_len = checked_rgba_len(width, height)?;
    if byte_len as u64 > MAX_DECODE_BYTES {
        return Err(CoreError::InvalidDimensions { width, height });
    }
    Ok(byte_len)
}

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

/// Output fidelity preference governing lossless vs visually lossless compressed export.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OutputQuality {
    /// Original full-fidelity lossless PNG/WebP or high-quality JPEG (`q = 95`).
    #[default]
    Original,
    /// Visually lossless compressed output (256-color edge-preserving PNG8 or JPEG `q = 80`) at original resolution.
    /// Rough images encode one indexed PNG. Smooth images keep the lossless file, so the result does not grow.
    Compressed,
}

impl OutputQuality {
    /// Returns the opposite [`OutputQuality`] variant (used for `⌥`/`Alt` one-shot temporary override).
    ///
    /// # Arguments
    /// * `self` - Active default quality preference.
    ///
    /// # Returns
    /// * [`OutputQuality`] - `Compressed` when `self` is `Original`, or `Original` when `Compressed`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible toggle.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::OutputQuality;
    ///
    /// assert_eq!(OutputQuality::Compressed.toggled(), OutputQuality::Original);
    /// assert_eq!(OutputQuality::Original.toggled(), OutputQuality::Compressed);
    /// ```
    #[must_use]
    pub const fn toggled(self) -> Self {
        match self {
            Self::Original => Self::Compressed,
            Self::Compressed => Self::Original,
        }
    }

    /// Returns the canonical snake-case string representation (`"original"` or `"compressed"`).
    ///
    /// # Arguments
    /// * `self` - Quality variant.
    ///
    /// # Returns
    /// * `&'static str` - Canonical identifier string.
    ///
    /// # Errors / Exceptions
    /// * None. Constant lookup.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::OutputQuality;
    ///
    /// assert_eq!(OutputQuality::Compressed.as_str(), "compressed");
    /// assert_eq!(OutputQuality::Original.as_str(), "original");
    /// ```
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Original => "original",
            Self::Compressed => "compressed",
        }
    }

    /// Parses an [`OutputQuality`] from a CLI/JSON string (case-insensitive).
    ///
    /// # Arguments
    /// * `raw` - Input string (`"original"` or `"compressed"`).
    ///
    /// # Returns
    /// * `CoreResult<Self>` - Parsed quality variant.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] if `raw` does not match a known quality mode.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::OutputQuality;
    ///
    /// assert_eq!(OutputQuality::parse_str("compressed").unwrap(), OutputQuality::Compressed);
    /// assert_eq!(OutputQuality::parse_str("ORIGINAL").unwrap(), OutputQuality::Original);
    /// ```
    pub fn parse_str(raw: &str) -> CoreResult<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "original" => Ok(Self::Original),
            "compressed" => Ok(Self::Compressed),
            other => Err(CoreError::InvalidArgument {
                detail: format!(
                    "unknown output quality '{other}' (expected 'compressed' or 'original')"
                ),
            }),
        }
    }

    /// Returns the default JPEG encoder quality factor (`95` for original, `80` for compressed).
    ///
    /// # Arguments
    /// * `self` - Quality mode.
    ///
    /// # Returns
    /// * `u8` - Recommended JPEG quality (`1..=100`).
    ///
    /// # Errors / Exceptions
    /// * None. Constant lookup.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::OutputQuality;
    ///
    /// assert_eq!(OutputQuality::Original.default_jpeg_quality(), 95);
    /// assert_eq!(OutputQuality::Compressed.default_jpeg_quality(), 80);
    /// ```
    #[must_use]
    pub const fn default_jpeg_quality(self) -> u8 {
        match self {
            Self::Original => 95,
            Self::Compressed => 80,
        }
    }
}

/// Configuration options for encoding an [`RgbaImage`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct EncodeOptions {
    /// Target output container/codec format.
    pub format: ImageFormat,
    /// Quality hint (`1..=100`, default `90`); used by JPEG and ignored by lossless WebP.
    #[serde(default = "default_quality")]
    pub quality: u8,
    /// Output fidelity preference (`original` lossless PNG/WebP vs `compressed` 256-color PNG8 / compact JPEG).
    #[serde(default)]
    pub output_quality: OutputQuality,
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
    /// Creates default PNG encoding options with quality `90` and [`OutputQuality::Original`].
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
    /// use riftshot_core::codec::{EncodeOptions, ImageFormat, OutputQuality};
    ///
    /// let opts = EncodeOptions::default();
    /// assert_eq!(opts.format, ImageFormat::Png);
    /// assert_eq!(opts.quality, 90);
    /// assert_eq!(opts.output_quality, OutputQuality::Original);
    /// ```
    fn default() -> Self {
        Self {
            format: ImageFormat::Png,
            quality: default_quality(),
            output_quality: OutputQuality::Original,
        }
    }
}

impl EncodeOptions {
    /// Constructs [`EncodeOptions`] for a specific format and quality (`1..=100`) in original fidelity mode.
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
            output_quality: OutputQuality::Original,
        }
    }

    /// Constructs [`EncodeOptions`] tuned for `output_quality` (`Compressed` or `Original`).
    ///
    /// # Arguments
    /// * `format` - Target image format.
    /// * `output_quality` - Desired output quality mode.
    ///
    /// # Returns
    /// * [`EncodeOptions`] - Encode options with appropriate JPEG quality and PNG8 compression toggle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::codec::{EncodeOptions, ImageFormat, OutputQuality};
    ///
    /// let opts = EncodeOptions::for_output_quality(ImageFormat::Png, OutputQuality::Compressed);
    /// assert_eq!(opts.output_quality, OutputQuality::Compressed);
    /// assert_eq!(opts.quality, 80);
    /// ```
    #[must_use]
    pub const fn for_output_quality(format: ImageFormat, output_quality: OutputQuality) -> Self {
        Self {
            format,
            quality: output_quality.default_jpeg_quality(),
            output_quality,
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
/// Compressed PNG encodes once. Rough images use indexed color. Smooth images, and indexed files larger than the raw pixel buffer, use the lossless encoder.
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
        ImageFormat::Png => match options.output_quality {
            OutputQuality::Original => png_codec::encode_png(image),
            OutputQuality::Compressed => {
                if !indexed_png_is_worth_it(image) {
                    return png_codec::encode_png(image);
                }
                let lossless = png_codec::encode_png(image)?;
                let quantized = png_quant::encode_png_compressed(image)?;
                if quantized.len() < lossless.len() {
                    Ok(quantized)
                } else {
                    Ok(lossless)
                }
            }
        },
        ImageFormat::Jpeg => jpeg::encode_jpeg(image, quality),
        ImageFormat::Webp => webp::encode_webp_lossless(image),
    }
}

/// Reports whether an indexed PNG is likely to be smaller than a lossless PNG.
///
/// # Arguments
/// * `image` - Source RGBA8 image.
///
/// # Returns
/// * `bool` - `true` when enough neighboring pixels differ sharply that palette compression should win.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if indexed_png_is_worth_it(&image) { encode_png_compressed(&image)?; }
/// ```
fn indexed_png_is_worth_it(image: &RgbaImage) -> bool {
    let width = image.width() as usize;
    let height = image.height() as usize;
    if width < 2 || height == 0 {
        return false;
    }
    let bytes = image.as_bytes();
    let stride = width * 4;
    let step_x = (width / 48).max(1);
    let step_y = (height / 48).max(1);
    let mut rough = 0u32;
    let mut samples = 0u32;
    let mut y = 0usize;
    while y < height {
        let row = y * stride;
        let mut x = 0usize;
        while x + 1 < width {
            let i = row + x * 4;
            let delta = u32::from(bytes[i].abs_diff(bytes[i + 4]))
                + u32::from(bytes[i + 1].abs_diff(bytes[i + 5]))
                + u32::from(bytes[i + 2].abs_diff(bytes[i + 6]));
            if delta > 12 {
                rough += 1;
            }
            samples += 1;
            x += step_x;
        }
        y += step_y;
    }
    samples > 0 && rough.saturating_mul(10) >= samples
}

/// Formats an encoded byte count into a concise human-readable string (`B`, `KB`, or `MB`).
///
/// # Arguments
/// * `bytes` - Encoded payload length in bytes.
///
/// # Returns
/// * `String` - Formatted size string (e.g. `"842 B"`, `"148 KB"`, `"1.24 MB"`).
///
/// # Errors / Exceptions
/// * None. Infallible formatting.
///
/// # Examples
/// ```
/// use riftshot_core::codec::format_byte_size;
///
/// assert_eq!(format_byte_size(512), "512 B");
/// assert_eq!(format_byte_size(151_552), "148 KB");
/// assert_eq!(format_byte_size(1_300_234), "1.24 MB");
/// ```
#[must_use]
pub fn format_byte_size(bytes: usize) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if (bytes as f64) < MB {
        let kb = bytes as f64 / KB;
        if kb >= 100.0 {
            format!("{kb:.0} KB")
        } else {
            format!("{kb:.1} KB")
        }
    } else {
        format!("{:.2} MB", bytes as f64 / MB)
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
        ImageFormat::Jpeg => jpeg::decode_jpeg(bytes),
        ImageFormat::Webp => webp::decode_webp(bytes),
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

    /// Generates a synthetic color gradient image for codec round-trip tests.
    ///
    /// # Arguments
    /// * `w` - Image width in pixels.
    /// * `h` - Image height in pixels.
    /// * `with_alpha` - Whether every fifth diagonal pixel should be translucent (`a = 180`).
    ///
    /// # Returns
    /// * [`RgbaImage`] - Deterministic gradient bitmap.
    ///
    /// # Errors / Exceptions
    /// * Panics only if `w` or `h` is zero in test setup.
    ///
    /// # Examples
    /// ```ignore
    /// let img = sample_gradient(16, 16, true);
    /// ```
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

    #[test]
    fn compressed_png8_preserves_dimensions_and_reduces_textured_screenshot_size() {
        // Simulate a realistic screenshot: crisp flat UI chrome on top + photographic textured canvas below.
        let mut img = RgbaImage::filled(240, 180, RgbaColor::rgb(245, 245, 247)).expect("valid");
        let mut seed = 0x1234_5678u32;
        for y in 40..172 {
            for x in 12..228 {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                let jitter = ((seed >> 24) & 0x0F) as i32 - 8;
                let r = (((x * 180) / 240) as i32 + jitter).clamp(0, 255) as u8;
                let g = (((y * 200) / 180) as i32 + jitter).clamp(0, 255) as u8;
                let b = (140 + ((x + y) / 4) as i32 + jitter).clamp(0, 255) as u8;
                img.set_pixel(x, y, RgbaColor::rgb(r, g, b));
            }
        }
        let original = encode_image(
            &img,
            EncodeOptions::for_output_quality(ImageFormat::Png, OutputQuality::Original),
        )
        .expect("lossless png");
        let compressed = encode_image(
            &img,
            EncodeOptions::for_output_quality(ImageFormat::Png, OutputQuality::Compressed),
        )
        .expect("compressed png8");

        assert_eq!(
            detect_format(&compressed).expect("png magic"),
            ImageFormat::Png
        );
        let decoded = decode_image(&compressed).expect("decode png8");
        assert_eq!((decoded.width(), decoded.height()), (240, 180));
        assert!(
            compressed.len() < original.len(),
            "expected PNG8 ({}) to be smaller than lossless PNG ({})",
            compressed.len(),
            original.len()
        );
        // Synthetic smooth gradient must never grow under Compressed mode either.
        let smooth = sample_gradient(120, 90, false);
        let smooth_orig = encode_image(
            &smooth,
            EncodeOptions::for_output_quality(ImageFormat::Png, OutputQuality::Original),
        )
        .expect("smooth orig");
        let smooth_comp = encode_image(
            &smooth,
            EncodeOptions::for_output_quality(ImageFormat::Png, OutputQuality::Compressed),
        )
        .expect("smooth comp");
        assert!(smooth_comp.len() <= smooth_orig.len());
    }

    #[test]
    fn compressed_png8_preserves_alpha_transparency() {
        let img = sample_gradient(96, 72, true);
        let compressed = encode_image(
            &img,
            EncodeOptions::for_output_quality(ImageFormat::Png, OutputQuality::Compressed),
        )
        .expect("compressed alpha png8");
        let decoded = decode_image(&compressed).expect("decode alpha png8");
        assert_eq!((decoded.width(), decoded.height()), (96, 72));
        let translucent = decoded.pixel(0, 0).expect("pixel");
        let opaque = decoded.pixel(1, 0).expect("pixel");
        assert!(
            translucent.a < 230,
            "expected alpha preserved, got {}",
            translucent.a
        );
        assert_eq!(opaque.a, 255);
    }

    #[test]
    fn oversized_png_ihdr_is_rejected_before_allocating_pixels() {
        fn crc32(data: &[u8]) -> u32 {
            let mut crc: u32 = 0xFFFF_FFFF;
            for &b in data {
                crc ^= u32::from(b);
                for _ in 0..8 {
                    let mask = (crc & 1).wrapping_neg();
                    crc = (crc >> 1) ^ (0xEDB8_8320 & mask);
                }
            }
            !crc
        }

        let tiny = RgbaImage::filled(1, 1, RgbaColor::white()).expect("tiny");
        let mut png_bytes =
            encode_image(&tiny, EncodeOptions::new(ImageFormat::Png, 90)).expect("encode");
        // PNG signature (8) + IHDR length (4) + "IHDR" (4) = offset 16 for width, 20 for height.
        png_bytes[16..20].copy_from_slice(&30_000u32.to_be_bytes());
        png_bytes[20..24].copy_from_slice(&30_000u32.to_be_bytes());
        let new_crc = crc32(&png_bytes[12..29]);
        png_bytes[29..33].copy_from_slice(&new_crc.to_be_bytes());

        let err = decode_image(&png_bytes).expect_err("must reject 30000x30000 PNG");
        assert!(
            matches!(
                err,
                CoreError::InvalidDimensions {
                    width: 30_000,
                    height: 30_000
                }
            ),
            "unexpected error: {err:?}"
        );
    }
}
