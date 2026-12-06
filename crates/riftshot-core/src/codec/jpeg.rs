//! JPEG decode and encode through `zune-jpeg` and `jpeg-encoder`.
//!
//! Baseline and progressive JPEG are decoded. An `APP1` EXIF orientation tag in `1..=8`
//! is applied after decoding so phone photos are upright.

use jpeg_encoder::{ColorType, Encoder};
use zune_jpeg::JpegDecoder;
use zune_jpeg::zune_core::options::DecoderOptions;

use super::{MAX_DECODE_DIMENSION, validate_decode_dimensions};
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;
use crate::image_transform::{flip_horizontal, rotate_clockwise};

/// Decodes a JPEG buffer into straight RGBA8 and applies EXIF orientation when present.
///
/// # Arguments
/// * `bytes` - JPEG file bytes, including baseline and progressive DCT streams.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Upright RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] when the stream is not a JPEG or cannot be decoded.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{EncodeOptions, ImageFormat, decode_image, encode_image};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let src = RgbaImage::filled(2, 2, RgbaColor::rgb(10, 20, 30)).unwrap();
/// let bytes = encode_image(&src, EncodeOptions::new(ImageFormat::Jpeg, 80)).unwrap();
/// let decoded = decode_image(&bytes).unwrap();
/// assert_eq!((decoded.width(), decoded.height()), (2, 2));
/// ```
pub(super) fn decode_jpeg(bytes: &[u8]) -> CoreResult<RgbaImage> {
    let orientation = exif_orientation(bytes).unwrap_or(1);
    let options = DecoderOptions::default()
        .set_max_width(MAX_DECODE_DIMENSION as usize)
        .set_max_height(MAX_DECODE_DIMENSION as usize);
    let mut decoder = JpegDecoder::new_with_options(bytes, options);
    decoder
        .decode_headers()
        .map_err(|err| jpeg_err(&err.to_string()))?;
    let info = decoder
        .info()
        .ok_or_else(|| jpeg_err("missing JPEG info"))?;
    validate_decode_dimensions(u32::from(info.width), u32::from(info.height))?;
    let pixels = decoder.decode().map_err(|err| jpeg_err(&err.to_string()))?;
    let rgba = expand_to_rgba(&pixels, info.width as usize, info.height as usize)?;
    let image = RgbaImage::new(u32::from(info.width), u32::from(info.height), rgba)
        .map_err(|err| jpeg_err(&err.to_string()))?;
    apply_orientation(image, orientation)
}

/// Expands decoded 1-, 3-, or 4-channel JPEG sample bytes into straight RGBA8.
///
/// # Arguments
/// * `pixels` - Raw decoded pixel bytes from `zune-jpeg`.
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Straight RGBA8 byte buffer (`width * height * 4`).
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] on size overflow or unsupported channel count.
///
/// # Examples
/// ```ignore
/// let rgba = expand_to_rgba(&rgb_bytes, 100, 100)?;
/// ```
fn expand_to_rgba(pixels: &[u8], width: usize, height: usize) -> CoreResult<Vec<u8>> {
    let count = width
        .checked_mul(height)
        .ok_or_else(|| jpeg_err("JPEG size overflow"))?;
    if pixels.len() == count * 4 {
        return Ok(pixels.to_vec());
    }
    if pixels.len() == count * 3 {
        let mut rgba = Vec::with_capacity(count * 4);
        for pixel in pixels.chunks_exact(3) {
            rgba.extend_from_slice(&[pixel[0], pixel[1], pixel[2], 255]);
        }
        return Ok(rgba);
    }
    if pixels.len() == count {
        let mut rgba = Vec::with_capacity(count * 4);
        for gray in pixels {
            rgba.extend_from_slice(&[*gray, *gray, *gray, 255]);
        }
        return Ok(rgba);
    }
    Err(jpeg_err("unexpected JPEG pixel buffer size"))
}

/// Encodes `image` as a baseline JPEG.
///
/// # Arguments
/// * `image` - Source RGBA8 image. Alpha is discarded by the encoder.
/// * `quality` - IJG quality `1..=100`.
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - JPEG file bytes.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] when a dimension does not fit in `u16` or encoding fails.
///
/// # Examples
/// ```
/// use riftshot_core::codec::{EncodeOptions, ImageFormat, encode_image};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let src = RgbaImage::filled(2, 2, RgbaColor::rgb(1, 2, 3)).unwrap();
/// let bytes = encode_image(&src, EncodeOptions::new(ImageFormat::Jpeg, 80)).unwrap();
/// assert!(bytes.starts_with(&[0xFF, 0xD8]));
/// ```
pub(super) fn encode_jpeg(image: &RgbaImage, quality: u8) -> CoreResult<Vec<u8>> {
    let width = u16::try_from(image.width()).map_err(|_| jpeg_err("JPEG width exceeds 65535"))?;
    let height =
        u16::try_from(image.height()).map_err(|_| jpeg_err("JPEG height exceeds 65535"))?;
    let quality = quality.clamp(1, 100);
    let mut output = Vec::new();
    Encoder::new(&mut output, quality)
        .encode(image.as_bytes(), width, height, ColorType::Rgba)
        .map_err(|err| jpeg_err(&err.to_string()))?;
    Ok(output)
}

/// Applies an EXIF orientation code (`1..=8`) to a decoded RGBA8 image.
///
/// # Arguments
/// * `image` - Decoded RGBA8 image.
/// * `orientation` - EXIF orientation tag value (`1` is identity).
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Upright RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns a core error if rotation or flip fails.
///
/// # Examples
/// ```ignore
/// let upright = apply_orientation(img, 6)?;
/// ```
fn apply_orientation(image: RgbaImage, orientation: u16) -> CoreResult<RgbaImage> {
    match orientation {
        2 => flip_horizontal(&image),
        3 => rotate_clockwise(&rotate_clockwise(&image)?),
        4 => flip_horizontal(&rotate_clockwise(&rotate_clockwise(&image)?)?),
        5 => flip_horizontal(&rotate_clockwise(&image)?),
        6 => rotate_clockwise(&image),
        7 => flip_horizontal(&rotate_clockwise(&rotate_clockwise(&rotate_clockwise(
            &image,
        )?)?)?),
        8 => rotate_clockwise(&rotate_clockwise(&rotate_clockwise(&image)?)?),
        _ => Ok(image),
    }
}

/// Extracts the EXIF orientation tag (`1..=8`) from a JPEG stream if an `APP1` Exif segment exists.
///
/// # Arguments
/// * `bytes` - Raw JPEG byte slice.
///
/// # Returns
/// * `Option<u16>` - EXIF orientation tag value, or `None` when absent or malformed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let orient = exif_orientation(&jpeg_bytes).unwrap_or(1);
/// ```
fn exif_orientation(bytes: &[u8]) -> Option<u16> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return None;
    }
    let mut index = 2usize;
    while index < bytes.len() {
        if bytes[index] != 0xFF {
            return None;
        }
        while index < bytes.len() && bytes[index] == 0xFF {
            index += 1;
        }
        if index >= bytes.len() {
            return None;
        }
        let marker = bytes[index];
        index += 1;
        if marker == 0xDA || marker == 0xD9 {
            return None;
        }
        if marker == 0x00 || marker == 0x01 || (0xD0..=0xD8).contains(&marker) {
            continue;
        }
        if index + 2 > bytes.len() {
            return None;
        }
        let length = u16::from_be_bytes([bytes[index], bytes[index + 1]]) as usize;
        if length < 2 || index + length > bytes.len() {
            return None;
        }
        if marker == 0xE1 {
            let payload = &bytes[index + 2..index + length];
            if let Some(orientation) = orientation_in_exif(payload) {
                return Some(orientation);
            }
        }
        index += length;
    }
    None
}

/// Parses a TIFF IFD0 header inside an `APP1` Exif payload to locate tag `0x0112` (Orientation).
///
/// # Arguments
/// * `payload` - `APP1` segment payload beginning with `b"Exif\0\0"`.
///
/// # Returns
/// * `Option<u16>` - Orientation value (`1..=8`), or `None` when not found.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let orient = orientation_in_exif(app1_payload);
/// ```
fn orientation_in_exif(payload: &[u8]) -> Option<u16> {
    let rest = payload.strip_prefix(b"Exif\0\0")?;
    if rest.len() < 8 {
        return None;
    }
    let little = match &rest[0..2] {
        b"II" => true,
        b"MM" => false,
        _ => return None,
    };
    let read_u16 = |offset: usize| -> Option<u16> {
        let bytes = rest.get(offset..offset + 2)?;
        Some(if little {
            u16::from_le_bytes([bytes[0], bytes[1]])
        } else {
            u16::from_be_bytes([bytes[0], bytes[1]])
        })
    };
    let read_u32 = |offset: usize| -> Option<u32> {
        let bytes = rest.get(offset..offset + 4)?;
        Some(if little {
            u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        } else {
            u32::from_be_bytes([bytes[0], bytes[1], bytes[2], bytes[3]])
        })
    };
    let ifd = read_u32(4)? as usize;
    let count = read_u16(ifd)? as usize;
    for entry in 0..count {
        let offset = ifd + 2 + entry * 12;
        if read_u16(offset)? == 0x0112 {
            return read_u16(offset + 8);
        }
    }
    None
}

/// Constructs a [`CoreError::CodecError`] tagged with format `"jpeg"`.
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
/// return Err(jpeg_err("truncated header"));
/// ```
fn jpeg_err(detail: &str) -> CoreError {
    CoreError::CodecError {
        format: "jpeg",
        detail: detail.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    #[test]
    fn exif_orientation_six_swaps_dimensions() {
        let src = RgbaImage::filled(4, 2, RgbaColor::rgb(9, 8, 7)).expect("image");
        let mut jpeg = encode_jpeg(&src, 90).expect("encode");
        let app1 = exif_app1(6);
        jpeg.splice(2..2, app1);
        let decoded = decode_jpeg(&jpeg).expect("decode");
        assert_eq!((decoded.width(), decoded.height()), (2, 4));
    }

    #[test]
    fn exif_orientation_skips_repeated_ff_fill_bytes() {
        let src = RgbaImage::filled(4, 2, RgbaColor::rgb(9, 8, 7)).expect("image");
        let mut jpeg = encode_jpeg(&src, 90).expect("encode");
        let mut padded_app1 = vec![0xFF, 0xFF];
        padded_app1.extend_from_slice(&exif_app1(6));
        jpeg.splice(2..2, padded_app1);
        let decoded = decode_jpeg(&jpeg).expect("decode");
        assert_eq!((decoded.width(), decoded.height()), (2, 4));
    }

    #[test]
    fn oversized_jpeg_header_is_rejected_before_allocating_pixels() {
        assert!(validate_decode_dimensions(32_768, 32_768).is_err());
        assert!(validate_decode_dimensions(16_384, 16_384).is_err());
        // Minimal SOI + SOF0 header claiming 32768x32768 1-component grayscale image.
        let bomb: &[u8] = &[
            0xFF, 0xD8, // SOI
            0xFF, 0xC0, 0x00, 0x0B, // SOF0, length 11
            0x08, // 8-bit precision
            0x80, 0x00, // height = 32768
            0x80, 0x00, // width = 32768
            0x01, // 1 component
            0x01, 0x11, 0x00, // component spec
            0xFF, 0xD9, // EOI
        ];
        assert!(decode_jpeg(bomb).is_err());
    }

    fn exif_app1(orientation: u16) -> Vec<u8> {
        let mut segment = vec![0xFF, 0xE1, 0x00, 0x22];
        segment.extend_from_slice(b"Exif\0\0");
        segment.extend_from_slice(b"II*\0\x08\0\0\0");
        segment.extend_from_slice(&1u16.to_le_bytes());
        segment.extend_from_slice(&0x0112u16.to_le_bytes());
        segment.extend_from_slice(&3u16.to_le_bytes());
        segment.extend_from_slice(&1u32.to_le_bytes());
        segment.extend_from_slice(&orientation.to_le_bytes());
        segment.extend_from_slice(&[0, 0]);
        segment.extend_from_slice(&0u32.to_le_bytes());
        segment
    }
}
