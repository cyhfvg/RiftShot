//! PNG encoder and decoder backed by the mature `png` crate.

use std::io::Cursor;

use png::{BitDepth, ColorType, Compression, Decoder, Encoder, Filter, Transformations};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Encodes an [`RgbaImage`] as a pixel-exact lossless PNG byte vector.
///
/// Automatically writes 24-bit `RGB` when every pixel is opaque (`alpha == 255`) or 32-bit `RGBA`
/// when transparency is present, using high DEFLATE compression and adaptive row filtering.
///
/// # Arguments
/// * `image` - Source RGBA8 pixel buffer.
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Complete lossless PNG file bytes.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if PNG header or scanline encoding fails.
///
/// # Examples
/// ```ignore
/// let png_bytes = encode_png(&image)?;
/// ```
pub(super) fn encode_png(image: &RgbaImage) -> CoreResult<Vec<u8>> {
    let raw = image.as_bytes();
    let is_opaque = raw.chunks_exact(4).all(|px| px[3] == 255);

    let mut output = Vec::new();
    {
        let mut encoder = Encoder::new(&mut output, image.width(), image.height());
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::High);
        encoder.set_filter(Filter::Adaptive);
        if is_opaque {
            encoder.set_color(ColorType::Rgb);
            let mut rgb = Vec::with_capacity((raw.len() / 4) * 3);
            for px in raw.chunks_exact(4) {
                rgb.push(px[0]);
                rgb.push(px[1]);
                rgb.push(px[2]);
            }
            let mut writer = encoder
                .write_header()
                .map_err(|err| CoreError::CodecError {
                    format: "png",
                    detail: err.to_string(),
                })?;
            writer
                .write_image_data(&rgb)
                .map_err(|err| CoreError::CodecError {
                    format: "png",
                    detail: err.to_string(),
                })?;
        } else {
            encoder.set_color(ColorType::Rgba);
            let mut writer = encoder
                .write_header()
                .map_err(|err| CoreError::CodecError {
                    format: "png",
                    detail: err.to_string(),
                })?;
            writer
                .write_image_data(raw)
                .map_err(|err| CoreError::CodecError {
                    format: "png",
                    detail: err.to_string(),
                })?;
        }
    }
    Ok(output)
}

/// Decodes a PNG byte slice into an RGBA8 [`RgbaImage`].
///
/// Supports Grayscale, Grayscale+Alpha, RGB, RGBA, Indexed palettes (including `tRNS`), and 16-bit PNGs.
///
/// # Arguments
/// * `bytes` - Raw PNG file bytes.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded RGBA8 image buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if the PNG stream is malformed or truncated.
/// * Returns [`CoreError::InvalidDimensions`] if decoded dimensions are invalid.
///
/// # Examples
/// ```ignore
/// let img = decode_png(&png_bytes)?;
/// ```
pub(super) fn decode_png(bytes: &[u8]) -> CoreResult<RgbaImage> {
    let mut decoder = Decoder::new(Cursor::new(bytes));
    decoder.set_transformations(Transformations::EXPAND | Transformations::STRIP_16);
    let mut reader = decoder.read_info().map_err(|err| CoreError::CodecError {
        format: "png",
        detail: err.to_string(),
    })?;
    let (info_w, info_h) = (reader.info().width, reader.info().height);
    super::validate_decode_dimensions(info_w, info_h)?;

    let buf_size = reader
        .output_buffer_size()
        .ok_or_else(|| CoreError::CodecError {
            format: "png",
            detail: "png output buffer size overflow".to_string(),
        })?;
    let mut raw = vec![0u8; buf_size];
    let frame = reader
        .next_frame(&mut raw)
        .map_err(|err| CoreError::CodecError {
            format: "png",
            detail: err.to_string(),
        })?;
    let pixels = &raw[..frame.buffer_size()];

    let pixel_count = (frame.width as usize)
        .checked_mul(frame.height as usize)
        .ok_or(CoreError::InvalidDimensions {
            width: frame.width,
            height: frame.height,
        })?;
    let mut rgba = Vec::with_capacity(pixel_count * 4);

    match frame.color_type {
        ColorType::Rgba => rgba.extend_from_slice(pixels),
        ColorType::Rgb => {
            for chunk in pixels.chunks_exact(3) {
                rgba.extend_from_slice(&[chunk[0], chunk[1], chunk[2], 255]);
            }
        }
        ColorType::Grayscale => {
            for &g in pixels {
                rgba.extend_from_slice(&[g, g, g, 255]);
            }
        }
        ColorType::GrayscaleAlpha => {
            for chunk in pixels.chunks_exact(2) {
                rgba.extend_from_slice(&[chunk[0], chunk[0], chunk[0], chunk[1]]);
            }
        }
        other => {
            return Err(CoreError::CodecError {
                format: "png",
                detail: format!("unexpected expanded color type: {other:?}"),
            });
        }
    }

    RgbaImage::new(frame.width, frame.height, rgba)
}
