//! WebP decode and lossless encode through `image-webp`.
//!
//! Lossy `VP8`, lossless `VP8L`, and `VP8X` images with an alpha chunk are decoded.

use std::io::Cursor;

use image_webp::{ColorType, WebPDecoder, WebPEncoder};

use super::validate_decode_dimensions;
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Decodes a WebP buffer into straight RGBA8.
///
/// # Arguments
/// * `bytes` - RIFF WebP file bytes (`VP8`, `VP8L`, or `VP8X`).
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] when the buffer is not a WebP image or decoding fails.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{EncodeOptions, ImageFormat, decode_image, encode_image};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let src = RgbaImage::filled(2, 2, RgbaColor::new(1, 2, 3, 255)).unwrap();
/// let bytes = encode_image(&src, EncodeOptions::new(ImageFormat::Webp, 90)).unwrap();
/// let decoded = decode_image(&bytes).unwrap();
/// assert_eq!(decoded.as_bytes(), src.as_bytes());
/// ```
pub(super) fn decode_webp(bytes: &[u8]) -> CoreResult<RgbaImage> {
    let mut decoder =
        WebPDecoder::new(Cursor::new(bytes)).map_err(|err| webp_err(&err.to_string()))?;
    let (width, height) = decoder.dimensions();
    let max_rgba = validate_decode_dimensions(width, height)?;
    let out_len = decoder
        .output_buffer_size()
        .ok_or_else(|| webp_err("webp size overflow"))?;
    if out_len > max_rgba {
        return Err(CoreError::InvalidDimensions { width, height });
    }
    let mut pixels = vec![0u8; out_len];
    decoder
        .read_image(&mut pixels)
        .map_err(|err| webp_err(&err.to_string()))?;
    if decoder.has_alpha() {
        RgbaImage::new(width, height, pixels).map_err(|err| webp_err(&err.to_string()))
    } else {
        let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
        for pixel in pixels.chunks_exact(3) {
            rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
        RgbaImage::new(width, height, rgba).map_err(|err| webp_err(&err.to_string()))
    }
}

/// Encodes `image` as a lossless WebP.
///
/// # Arguments
/// * `image` - Source RGBA8 image.
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Lossless WebP file bytes.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] when encoding fails.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{EncodeOptions, ImageFormat, encode_image};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let src = RgbaImage::filled(2, 2, RgbaColor::rgb(4, 5, 6)).unwrap();
/// let bytes = encode_image(&src, EncodeOptions::new(ImageFormat::Webp, 90)).unwrap();
/// assert!(bytes.starts_with(b"RIFF"));
/// ```
pub(super) fn encode_webp_lossless(image: &RgbaImage) -> CoreResult<Vec<u8>> {
    let mut output = Vec::new();
    WebPEncoder::new(&mut output)
        .encode(
            image.as_bytes(),
            image.width(),
            image.height(),
            ColorType::Rgba8,
        )
        .map_err(|err| webp_err(&err.to_string()))?;
    Ok(output)
}

/// Constructs a [`CoreError::CodecError`] tagged with format `"webp"`.
///
/// # Arguments
/// * `detail` - Human-readable error message.
///
/// # Returns
/// * `CoreError` - Formatted codec error.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// return Err(webp_err("invalid RIFF header"));
/// ```
fn webp_err(detail: &str) -> CoreError {
    CoreError::CodecError {
        format: "webp",
        detail: detail.to_string(),
    }
}
