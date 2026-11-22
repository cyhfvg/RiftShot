//! Pure-Rust Baseline DCT JPEG (ISO/IEC 10918-1 / JFIF 1.01) encoder and decoder.

use std::f64::consts::PI;

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Mapping from zig-zag index (`0..64`) to natural row-major 8x8 index (`row * 8 + col`).
const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

/// Standard Annex K luminance quantization table in natural 8x8 order.
const STD_LUMINANCE_QUANT: [u16; 64] = [
    16, 11, 10, 16, 24, 40, 51, 61, 12, 12, 14, 19, 26, 58, 60, 55, 14, 13, 16, 24, 40, 57, 69, 56,
    14, 17, 22, 29, 51, 87, 80, 62, 18, 22, 37, 56, 68, 109, 103, 77, 24, 35, 55, 64, 81, 104, 113,
    92, 49, 64, 78, 87, 103, 121, 120, 101, 72, 92, 95, 98, 112, 100, 103, 99,
];

/// Standard Annex K chrominance quantization table in natural 8x8 order.
const STD_CHROMINANCE_QUANT: [u16; 64] = [
    17, 18, 24, 47, 99, 99, 99, 99, 18, 21, 26, 66, 99, 99, 99, 99, 24, 26, 56, 99, 99, 99, 99, 99,
    47, 66, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
    99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99, 99,
];

/// Annex K luminance DC Huffman bit-length counts.
const DC_LUM_BITS: [u8; 16] = [0, 1, 5, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0, 0, 0];
/// Annex K luminance DC Huffman symbols.
const DC_LUM_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// Annex K chrominance DC Huffman bit-length counts.
const DC_CHR_BITS: [u8; 16] = [0, 3, 1, 1, 1, 1, 1, 1, 1, 1, 1, 0, 0, 0, 0, 0];
/// Annex K chrominance DC Huffman symbols.
const DC_CHR_VALS: [u8; 12] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11];

/// Annex K luminance AC Huffman bit-length counts.
const AC_LUM_BITS: [u8; 16] = [0, 2, 1, 3, 3, 2, 4, 3, 5, 5, 4, 4, 0, 0, 1, 125];
/// Annex K luminance AC Huffman symbols.
const AC_LUM_VALS: [u8; 162] = [
    0x01, 0x02, 0x03, 0x00, 0x04, 0x11, 0x05, 0x12, 0x21, 0x31, 0x41, 0x06, 0x13, 0x51, 0x61, 0x07,
    0x22, 0x71, 0x14, 0x32, 0x81, 0x91, 0xA1, 0x08, 0x23, 0x42, 0xB1, 0xC1, 0x15, 0x52, 0xD1, 0xF0,
    0x24, 0x33, 0x62, 0x72, 0x82, 0x09, 0x0A, 0x16, 0x17, 0x18, 0x19, 0x1A, 0x25, 0x26, 0x27, 0x28,
    0x29, 0x2A, 0x34, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48, 0x49,
    0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68, 0x69,
    0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x83, 0x84, 0x85, 0x86, 0x87, 0x88, 0x89,
    0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5, 0xA6, 0xA7,
    0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3, 0xC4, 0xC5,
    0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA, 0xE1, 0xE2,
    0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF1, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

/// Annex K chrominance AC Huffman bit-length counts.
const AC_CHR_BITS: [u8; 16] = [0, 2, 1, 2, 4, 4, 3, 4, 7, 5, 4, 4, 0, 1, 2, 119];
/// Annex K chrominance AC Huffman symbols.
const AC_CHR_VALS: [u8; 162] = [
    0x00, 0x01, 0x02, 0x03, 0x11, 0x04, 0x05, 0x21, 0x31, 0x06, 0x12, 0x41, 0x51, 0x07, 0x61, 0x71,
    0x13, 0x22, 0x32, 0x81, 0x08, 0x14, 0x42, 0x91, 0xA1, 0xB1, 0xC1, 0x09, 0x23, 0x33, 0x52, 0xF0,
    0x15, 0x62, 0x72, 0xD1, 0x0A, 0x16, 0x24, 0x34, 0xE1, 0x25, 0xF1, 0x17, 0x18, 0x19, 0x1A, 0x26,
    0x27, 0x28, 0x29, 0x2A, 0x35, 0x36, 0x37, 0x38, 0x39, 0x3A, 0x43, 0x44, 0x45, 0x46, 0x47, 0x48,
    0x49, 0x4A, 0x53, 0x54, 0x55, 0x56, 0x57, 0x58, 0x59, 0x5A, 0x63, 0x64, 0x65, 0x66, 0x67, 0x68,
    0x69, 0x6A, 0x73, 0x74, 0x75, 0x76, 0x77, 0x78, 0x79, 0x7A, 0x82, 0x83, 0x84, 0x85, 0x86, 0x87,
    0x88, 0x89, 0x8A, 0x92, 0x93, 0x94, 0x95, 0x96, 0x97, 0x98, 0x99, 0x9A, 0xA2, 0xA3, 0xA4, 0xA5,
    0xA6, 0xA7, 0xA8, 0xA9, 0xAA, 0xB2, 0xB3, 0xB4, 0xB5, 0xB6, 0xB7, 0xB8, 0xB9, 0xBA, 0xC2, 0xC3,
    0xC4, 0xC5, 0xC6, 0xC7, 0xC8, 0xC9, 0xCA, 0xD2, 0xD3, 0xD4, 0xD5, 0xD6, 0xD7, 0xD8, 0xD9, 0xDA,
    0xE2, 0xE3, 0xE4, 0xE5, 0xE6, 0xE7, 0xE8, 0xE9, 0xEA, 0xF2, 0xF3, 0xF4, 0xF5, 0xF6, 0xF7, 0xF8,
    0xF9, 0xFA,
];

/// Encodes an [`RgbaImage`] into a Baseline Sequential DCT JPEG (YCbCr 4:4:4, JFIF 1.01) stream.
///
/// Transparent pixels are composited onto a white background because JPEG does not carry alpha.
///
/// # Arguments
/// * `image` - Source RGBA8 image buffer (dimensions must fit in `u16`).
/// * `quality` - Quality factor (`1..=100`).
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Standards-compliant JPEG byte vector.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if image width or height exceeds JPEG's 16-bit maximum (`65535`).
///
/// # Examples
/// ```ignore
/// let jpeg_bytes = encode_jpeg(&image, 90)?;
/// ```
pub(super) fn encode_jpeg(image: &RgbaImage, quality: u8) -> CoreResult<Vec<u8>> {
    let width = u16::try_from(image.width()).map_err(|_| CoreError::CodecError {
        format: "jpeg",
        detail: format!("width {} exceeds jpeg 65535 limit", image.width()),
    })?;
    let height = u16::try_from(image.height()).map_err(|_| CoreError::CodecError {
        format: "jpeg",
        detail: format!("height {} exceeds jpeg 65535 limit", image.height()),
    })?;

    let q_lum = scale_quant_table(&STD_LUMINANCE_QUANT, quality);
    let q_chr = scale_quant_table(&STD_CHROMINANCE_QUANT, quality);

    let huff_dc_lum = build_encode_huffman(&DC_LUM_BITS, &DC_LUM_VALS);
    let huff_dc_chr = build_encode_huffman(&DC_CHR_BITS, &DC_CHR_VALS);
    let huff_ac_lum = build_encode_huffman(&AC_LUM_BITS, &AC_LUM_VALS);
    let huff_ac_chr = build_encode_huffman(&AC_CHR_BITS, &AC_CHR_VALS);

    let cos = precompute_dct_cos();
    let mut out = Vec::with_capacity((image.width() as usize * image.height() as usize) / 2 + 1024);

    // SOI
    out.extend_from_slice(&[0xFF, 0xD8]);
    // APP0 (JFIF 1.01)
    out.extend_from_slice(&[
        0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00, 0x01, 0x00,
        0x01, 0x00, 0x00,
    ]);

    write_dqt(&mut out, 0, &q_lum);
    write_dqt(&mut out, 1, &q_chr);
    write_sof0(&mut out, width, height);
    write_dht(&mut out, 0x00, &DC_LUM_BITS, &DC_LUM_VALS);
    write_dht(&mut out, 0x10, &AC_LUM_BITS, &AC_LUM_VALS);
    write_dht(&mut out, 0x01, &DC_CHR_BITS, &DC_CHR_VALS);
    write_dht(&mut out, 0x11, &AC_CHR_BITS, &AC_CHR_VALS);
    write_sos(&mut out);

    let mut writer = JpegBitWriter::new(&mut out);
    let mut prev_dc_y = 0i32;
    let mut prev_dc_cb = 0i32;
    let mut prev_dc_cr = 0i32;

    let img_w = image.width();
    let img_h = image.height();
    let blocks_x = img_w.div_ceil(8);
    let blocks_y = img_h.div_ceil(8);

    let mut y_block = [0.0f64; 64];
    let mut cb_block = [0.0f64; 64];
    let mut cr_block = [0.0f64; 64];

    for by in 0..blocks_y {
        for bx in 0..blocks_x {
            for dy in 0..8u32 {
                let sy = (by * 8 + dy).min(img_h - 1);
                for dx in 0..8u32 {
                    let sx = (bx * 8 + dx).min(img_w - 1);
                    let px = image
                        .pixel(sx, sy)
                        .unwrap_or(crate::image_buf::RgbaColor::white());
                    // Composite semi-transparent pixel over white for opaque JPEG output.
                    let a = f64::from(px.a) / 255.0;
                    let r = f64::from(px.r) * a + 255.0 * (1.0 - a);
                    let g = f64::from(px.g) * a + 255.0 * (1.0 - a);
                    let b = f64::from(px.b) * a + 255.0 * (1.0 - a);

                    let idx = (dy * 8 + dx) as usize;
                    y_block[idx] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
                    cb_block[idx] = -0.168_736 * r - 0.331_264 * g + 0.5 * b;
                    cr_block[idx] = 0.5 * r - 0.418_688 * g - 0.081_312 * b;
                }
            }

            prev_dc_y = encode_block(
                &y_block,
                &q_lum,
                &cos,
                prev_dc_y,
                &huff_dc_lum,
                &huff_ac_lum,
                &mut writer,
            );
            prev_dc_cb = encode_block(
                &cb_block,
                &q_chr,
                &cos,
                prev_dc_cb,
                &huff_dc_chr,
                &huff_ac_chr,
                &mut writer,
            );
            prev_dc_cr = encode_block(
                &cr_block,
                &q_chr,
                &cos,
                prev_dc_cr,
                &huff_dc_chr,
                &huff_ac_chr,
                &mut writer,
            );
        }
    }

    writer.flush();
    // EOI
    out.extend_from_slice(&[0xFF, 0xD9]);
    Ok(out)
}

/// Decodes a Baseline Sequential DCT JPEG (SOF0) byte slice into an RGBA8 [`RgbaImage`].
///
/// Supports 1-component grayscale and 3-component YCbCr with arbitrary horizontal/vertical
/// chroma subsampling (`4:4:4`, `4:2:2`, `4:2:0`, `4:4:0`) and restart intervals (`DRI` / `RST0..RST7`).
///
/// # Arguments
/// * `bytes` - Raw JPEG byte slice.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded opaque RGBA8 image buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] on truncated, malformed, or non-baseline JPEG streams.
///
/// # Examples
/// ```ignore
/// let img = decode_jpeg(&jpeg_bytes)?;
/// ```
pub(super) fn decode_jpeg(bytes: &[u8]) -> CoreResult<RgbaImage> {
    if bytes.len() < 4 || bytes[0] != 0xFF || bytes[1] != 0xD8 {
        return Err(jpeg_err("missing jpeg SOI marker"));
    }

    let mut pos = 2usize;
    let mut quant_tables: [Option<[u16; 64]>; 4] = [None, None, None, None];
    let mut dc_tables: [Option<DecodeHuffman>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<DecodeHuffman>; 4] = [None, None, None, None];
    let mut frame: Option<FrameHeader> = None;
    let mut restart_interval: u16 = 0;

    while pos < bytes.len() {
        // Find next marker starting with 0xFF
        while pos < bytes.len() && bytes[pos] != 0xFF {
            pos += 1;
        }
        while pos < bytes.len() && bytes[pos] == 0xFF {
            pos += 1;
        }
        if pos >= bytes.len() {
            break;
        }
        let marker = bytes[pos];
        pos += 1;

        match marker {
            0xD8 | 0x01 | 0xD0..=0xD7 => {}
            0xD9 => break,
            0xDB => {
                // DQT
                let segment = read_segment(bytes, &mut pos)?;
                parse_dqt(segment, &mut quant_tables)?;
            }
            0xC0 => {
                // SOF0 (Baseline DCT)
                let segment = read_segment(bytes, &mut pos)?;
                frame = Some(parse_sof0(segment)?);
            }
            0xC2 => {
                return Err(jpeg_err("progressive jpeg (SOF2) is not supported"));
            }
            0xC4 => {
                // DHT
                let segment = read_segment(bytes, &mut pos)?;
                parse_dht(segment, &mut dc_tables, &mut ac_tables)?;
            }
            0xDD => {
                // DRI
                let segment = read_segment(bytes, &mut pos)?;
                if segment.len() != 2 {
                    return Err(jpeg_err("invalid DRI segment length"));
                }
                restart_interval = u16::from_be_bytes([segment[0], segment[1]]);
            }
            0xDA => {
                // SOS
                let segment = read_segment(bytes, &mut pos)?;
                let fh = frame.as_ref().ok_or_else(|| jpeg_err("SOS before SOF0"))?;
                let scan = parse_sos(segment, fh)?;
                return decode_scan(
                    bytes,
                    pos,
                    fh,
                    &scan,
                    &quant_tables,
                    &dc_tables,
                    &ac_tables,
                    restart_interval,
                );
            }
            _ => {
                // Skip APPn, COM, and other length-prefixed segments
                let _ = read_segment(bytes, &mut pos)?;
            }
        }
    }

    Err(jpeg_err("unexpected end of jpeg before scan data"))
}

/// Scales a standard quantization table by IJG quality (`1..=100`).
///
/// # Arguments
/// * `base` - Base 8x8 quantization table in natural order.
/// * `quality` - Quality factor (`1..=100`).
///
/// # Returns
/// * `[u8; 64]` - Clamped 8-bit quantization table in natural order.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// let q = scale_quant_table(&STD_LUMINANCE_QUANT, 90);
/// ```
fn scale_quant_table(base: &[u16; 64], quality: u8) -> [u8; 64] {
    let q = u32::from(quality.clamp(1, 100));
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let mut out = [1u8; 64];
    for i in 0..64 {
        let val = (u32::from(base[i]) * scale + 50) / 100;
        out[i] = val.clamp(1, 255) as u8;
    }
    out
}

/// Precomputes the 8x8 1D DCT cosine basis table `cos((2n + 1) * k * pi / 16)`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `[[f64; 8]; 8]` - Cosine table indexed by `[k][n]`.
///
/// # Errors / Exceptions
/// * None. Infallible computation.
///
/// # Examples
/// ```ignore
/// let cos = precompute_dct_cos();
/// ```
fn precompute_dct_cos() -> [[f64; 8]; 8] {
    let mut table = [[0.0f64; 8]; 8];
    for (k, row) in table.iter_mut().enumerate() {
        for (n, cell) in row.iter_mut().enumerate() {
            *cell = (((2 * n + 1) * k) as f64 * PI / 16.0).cos();
        }
    }
    table
}

/// Computes the 2D 8x8 forward DCT (FDCT) using separable 1D passes.
///
/// # Arguments
/// * `input` - Level-shifted 8x8 spatial block (`-128.0..=127.0`).
/// * `cos` - Precomputed cosine basis table from [`precompute_dct_cos`].
///
/// # Returns
/// * `[f64; 64]` - Unquantized 8x8 DCT coefficients in natural row-major order.
///
/// # Errors / Exceptions
/// * None. Infallible floating-point math.
///
/// # Examples
/// ```ignore
/// let coeffs = fdct_8x8(&block, &cos);
/// ```
fn fdct_8x8(input: &[f64; 64], cos: &[[f64; 8]; 8]) -> [f64; 64] {
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let mut temp = [0.0f64; 64];
    let mut out = [0.0f64; 64];

    // Row pass
    for r in 0..8 {
        for u in 0..8 {
            let mut sum = 0.0;
            for x in 0..8 {
                sum += input[r * 8 + x] * cos[u][x];
            }
            let cu = if u == 0 { inv_sqrt2 } else { 1.0 };
            temp[r * 8 + u] = 0.5 * cu * sum;
        }
    }

    // Column pass
    for u in 0..8 {
        for v in 0..8 {
            let mut sum = 0.0;
            for y in 0..8 {
                sum += temp[y * 8 + u] * cos[v][y];
            }
            let cv = if v == 0 { inv_sqrt2 } else { 1.0 };
            out[v * 8 + u] = 0.5 * cv * sum;
        }
    }

    out
}

/// Computes the 2D 8x8 inverse DCT (IDCT) using separable 1D passes.
///
/// # Arguments
/// * `coeffs` - Dequantized 8x8 DCT coefficients in natural row-major order.
/// * `cos` - Precomputed cosine basis table from [`precompute_dct_cos`].
///
/// # Returns
/// * `[f64; 64]` - Spatial samples shifted by `+128.0` and clamped to `0.0..=255.0`.
///
/// # Errors / Exceptions
/// * None. Infallible floating-point math.
///
/// # Examples
/// ```ignore
/// let spatial = idct_8x8(&coeffs, &cos);
/// ```
fn idct_8x8(coeffs: &[f64; 64], cos: &[[f64; 8]; 8]) -> [f64; 64] {
    let inv_sqrt2 = std::f64::consts::FRAC_1_SQRT_2;
    let mut temp = [0.0f64; 64];
    let mut out = [0.0f64; 64];

    // Row pass
    for v in 0..8 {
        for x in 0..8 {
            let mut sum = 0.0;
            for u in 0..8 {
                let cu = if u == 0 { inv_sqrt2 } else { 1.0 };
                sum += cu * coeffs[v * 8 + u] * cos[u][x];
            }
            temp[v * 8 + x] = 0.5 * sum;
        }
    }

    // Column pass
    for x in 0..8 {
        for y in 0..8 {
            let mut sum = 0.0;
            for v in 0..8 {
                let cv = if v == 0 { inv_sqrt2 } else { 1.0 };
                sum += cv * temp[v * 8 + x] * cos[v][y];
            }
            out[y * 8 + x] = (0.5 * sum + 128.0).clamp(0.0, 255.0);
        }
    }

    out
}

/// Encoded canonical Huffman code `(bits, length)` for each byte symbol.
#[derive(Debug, Clone)]
struct EncodeHuffman {
    codes: [(u16, u8); 256],
}

/// Builds a canonical JPEG Huffman encoding lookup table from Annex K counts and values.
///
/// # Arguments
/// * `bits` - Number of codes of bit-length `1..=16`.
/// * `vals` - Ordered symbol values matching `bits`.
///
/// # Returns
/// * [`EncodeHuffman`] - Fast symbol-to-codeword lookup table.
///
/// # Errors / Exceptions
/// * None. Infallible for valid Annex K tables.
///
/// # Examples
/// ```ignore
/// let table = build_encode_huffman(&DC_LUM_BITS, &DC_LUM_VALS);
/// ```
fn build_encode_huffman(bits: &[u8; 16], vals: &[u8]) -> EncodeHuffman {
    let mut codes = [(0u16, 0u8); 256];
    let mut code: u32 = 0;
    let mut val_idx = 0usize;

    for (len_idx, &count) in bits.iter().enumerate() {
        let bit_len = (len_idx + 1) as u8;
        for _ in 0..count {
            if val_idx < vals.len() {
                let sym = usize::from(vals[val_idx]);
                codes[sym] = (code as u16, bit_len);
                val_idx += 1;
            }
            code += 1;
        }
        code <<= 1;
    }

    EncodeHuffman { codes }
}

/// Bitstream writer with JPEG `0xFF -> 0xFF 0x00` byte stuffing.
struct JpegBitWriter<'a> {
    out: &'a mut Vec<u8>,
    bit_buf: u32,
    bit_count: u8,
}

impl<'a> JpegBitWriter<'a> {
    /// Creates a new [`JpegBitWriter`] appending to `out`.
    ///
    /// # Arguments
    /// * `out` - Destination byte buffer.
    ///
    /// # Returns
    /// * [`JpegBitWriter`] - Initialized MSB-first bit writer.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```ignore
    /// let mut buf = Vec::new();
    /// let mut w = JpegBitWriter::new(&mut buf);
    /// ```
    fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    /// Writes the lowest `len` bits of `bits` MSB-first with JPEG byte stuffing.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit writer.
    /// * `bits` - Bit pattern in the low `len` bits.
    /// * `len` - Number of bits to emit (`0..=16`).
    ///
    /// # Returns
    /// * `()` - Appends full bytes to the underlying output vector.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible buffer append.
    ///
    /// # Examples
    /// ```ignore
    /// writer.write_bits(0b101, 3);
    /// ```
    fn write_bits(&mut self, bits: u16, len: u8) {
        if len == 0 {
            return;
        }
        let mask = (1u32 << len) - 1;
        self.bit_buf = (self.bit_buf << len) | (u32::from(bits) & mask);
        self.bit_count += len;

        while self.bit_count >= 8 {
            self.bit_count -= 8;
            let byte = ((self.bit_buf >> self.bit_count) & 0xFF) as u8;
            self.out.push(byte);
            if byte == 0xFF {
                self.out.push(0x00);
            }
        }
    }

    /// Flushes remaining partial bits padded with `1` bits per JPEG Annex F.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit writer.
    ///
    /// # Returns
    /// * `()` - Emits the final padded byte if partial bits remain.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible flush.
    ///
    /// # Examples
    /// ```ignore
    /// writer.flush();
    /// ```
    fn flush(&mut self) {
        if self.bit_count > 0 {
            let pad = 8 - self.bit_count;
            let ones = (1u16 << pad) - 1;
            self.write_bits(ones, pad);
        }
    }
}

/// Encodes a single 8x8 component block (FDCT, quantization, zig-zag, DC diff, AC RLE, Huffman).
///
/// # Arguments
/// * `block` - Level-shifted 8x8 spatial block.
/// * `quant` - Natural-order 8x8 quantization table.
/// * `cos` - Precomputed DCT cosine table.
/// * `prev_dc` - Previous block's quantized DC coefficient for differential coding.
/// * `huff_dc` - DC Huffman encoding table.
/// * `huff_ac` - AC Huffman encoding table.
/// * `writer` - Destination JPEG bit writer.
///
/// # Returns
/// * `i32` - Quantized DC coefficient of this block to pass as `prev_dc` for the next block.
///
/// # Errors / Exceptions
/// * None. Infallible encoder step.
///
/// # Examples
/// ```ignore
/// prev_dc = encode_block(&y_block, &q_lum, &cos, prev_dc, &huff_dc, &huff_ac, &mut writer);
/// ```
fn encode_block(
    block: &[f64; 64],
    quant: &[u8; 64],
    cos: &[[f64; 8]; 8],
    prev_dc: i32,
    huff_dc: &EncodeHuffman,
    huff_ac: &EncodeHuffman,
    writer: &mut JpegBitWriter<'_>,
) -> i32 {
    let dct = fdct_8x8(block, cos);
    let mut zz = [0i32; 64];
    for (z, &nat) in ZIGZAG.iter().enumerate() {
        zz[z] = (dct[nat] / f64::from(quant[nat])).round() as i32;
    }

    // DC coefficient (differential)
    let dc = zz[0];
    let diff = dc - prev_dc;
    let (cat, bits) = encode_vli(diff);
    let (dc_code, dc_len) = huff_dc.codes[usize::from(cat)];
    writer.write_bits(dc_code, dc_len);
    writer.write_bits(bits, cat);

    // AC coefficients (run-length encoded)
    let mut zero_run: u8 = 0;
    for &coeff in &zz[1..] {
        if coeff == 0 {
            zero_run += 1;
        } else {
            while zero_run >= 16 {
                let (zrl_code, zrl_len) = huff_ac.codes[0xF0];
                writer.write_bits(zrl_code, zrl_len);
                zero_run -= 16;
            }
            let (ac_cat, ac_bits) = encode_vli(coeff);
            let sym = usize::from((zero_run << 4) | ac_cat);
            let (ac_code, ac_len) = huff_ac.codes[sym];
            writer.write_bits(ac_code, ac_len);
            writer.write_bits(ac_bits, ac_cat);
            zero_run = 0;
        }
    }

    if zero_run > 0 {
        let (eob_code, eob_len) = huff_ac.codes[0x00];
        writer.write_bits(eob_code, eob_len);
    }

    dc
}

/// Computes JPEG variable-length integer `(category, bit_representation)` for a signed coefficient.
///
/// # Arguments
/// * `val` - Signed DCT coefficient or DC difference.
///
/// # Returns
/// * `(u8, u16)` - Bit length category (`0..=11`) and encoded bit pattern.
///
/// # Errors / Exceptions
/// * None. Values are clamped to the standard baseline category range (`<= 11` bits).
///
/// # Examples
/// ```ignore
/// assert_eq!(encode_vli(0), (0, 0));
/// assert_eq!(encode_vli(-1), (1, 0));
/// assert_eq!(encode_vli(1), (1, 1));
/// ```
fn encode_vli(val: i32) -> (u8, u16) {
    if val == 0 {
        return (0, 0);
    }
    let abs_val = val.unsigned_abs().min(2047);
    let cat = (32 - abs_val.leading_zeros()) as u8;
    let bits = if val > 0 {
        abs_val as u16
    } else {
        ((1u32 << cat) - 1 - abs_val) as u16
    };
    (cat, bits)
}

/// Writes a DQT (Define Quantization Table) marker segment in zig-zag order.
///
/// # Arguments
/// * `out` - Output JPEG stream.
/// * `table_id` - Quantization table slot (`0` or `1`).
/// * `natural_table` - Natural-order 8x8 8-bit quantization table.
///
/// # Returns
/// * `()` - Appends the DQT segment to `out`.
///
/// # Errors / Exceptions
/// * None. Infallible buffer append.
///
/// # Examples
/// ```ignore
/// write_dqt(&mut out, 0, &q_lum);
/// ```
fn write_dqt(out: &mut Vec<u8>, table_id: u8, natural_table: &[u8; 64]) {
    out.extend_from_slice(&[0xFF, 0xDB, 0x00, 67, table_id]);
    for &nat in &ZIGZAG {
        out.push(natural_table[nat]);
    }
}

/// Writes a Baseline SOF0 (Start of Frame) marker segment for 3-component YCbCr 4:4:4.
///
/// # Arguments
/// * `out` - Output JPEG stream.
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
///
/// # Returns
/// * `()` - Appends the SOF0 segment to `out`.
///
/// # Errors / Exceptions
/// * None. Infallible buffer append.
///
/// # Examples
/// ```ignore
/// write_sof0(&mut out, 640, 480);
/// ```
fn write_sof0(out: &mut Vec<u8>, width: u16, height: u16) {
    out.extend_from_slice(&[0xFF, 0xC0, 0x00, 17, 8]);
    out.extend_from_slice(&height.to_be_bytes());
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&[
        3, // 3 components: Y, Cb, Cr
        1, 0x11, 0, // Y:  1x1 sampling, quant table 0
        2, 0x11, 1, // Cb: 1x1 sampling, quant table 1
        3, 0x11, 1, // Cr: 1x1 sampling, quant table 1
    ]);
}

/// Writes a DHT (Define Huffman Table) marker segment.
///
/// # Arguments
/// * `out` - Output JPEG stream.
/// * `class_and_id` - High nibble = class (`0` DC, `1` AC), low nibble = table id (`0..=3`).
/// * `bits` - Counts of codes for bit lengths `1..=16`.
/// * `vals` - Ordered symbol values.
///
/// # Returns
/// * `()` - Appends the DHT segment to `out`.
///
/// # Errors / Exceptions
/// * None. Infallible buffer append.
///
/// # Examples
/// ```ignore
/// write_dht(&mut out, 0x00, &DC_LUM_BITS, &DC_LUM_VALS);
/// ```
fn write_dht(out: &mut Vec<u8>, class_and_id: u8, bits: &[u8; 16], vals: &[u8]) {
    let seg_len = (2 + 1 + 16 + vals.len()) as u16;
    out.extend_from_slice(&[0xFF, 0xC4]);
    out.extend_from_slice(&seg_len.to_be_bytes());
    out.push(class_and_id);
    out.extend_from_slice(bits);
    out.extend_from_slice(vals);
}

/// Writes an SOS (Start of Scan) marker segment for 3-component YCbCr baseline scan.
///
/// # Arguments
/// * `out` - Output JPEG stream.
///
/// # Returns
/// * `()` - Appends the SOS segment to `out`.
///
/// # Errors / Exceptions
/// * None. Infallible buffer append.
///
/// # Examples
/// ```ignore
/// write_sos(&mut out);
/// ```
fn write_sos(out: &mut Vec<u8>) {
    out.extend_from_slice(&[
        0xFF, 0xDA, 0x00, 12, 3, // 3 components in scan
        1, 0x00, // Y:  DC 0, AC 0
        2, 0x11, // Cb: DC 1, AC 1
        3, 0x11, // Cr: DC 1, AC 1
        0x00, 0x3F, 0x00, // Ss=0, Se=63, Ah/Al=0
    ]);
}

/// Decoded SOF0 component descriptor.
#[derive(Debug, Clone, Copy)]
struct FrameComponent {
    id: u8,
    h_samp: u8,
    v_samp: u8,
    quant_id: u8,
}

/// Decoded SOF0 frame header.
#[derive(Debug, Clone)]
struct FrameHeader {
    width: u16,
    height: u16,
    components: Vec<FrameComponent>,
    max_h: u8,
    max_v: u8,
}

/// Decoded SOS component-to-Huffman table mapping.
#[derive(Debug, Clone, Copy)]
struct ScanComponent {
    frame_idx: usize,
    dc_table: usize,
    ac_table: usize,
}

/// Canonical JPEG Huffman decoder table.
#[derive(Debug, Clone)]
struct DecodeHuffman {
    /// `(min_code, max_code, val_offset)` per bit length `1..=16`.
    levels: [(i32, i32, usize); 16],
    vals: Vec<u8>,
}

impl DecodeHuffman {
    /// Constructs a canonical Huffman decoder from JPEG `bits` and `vals`.
    ///
    /// # Arguments
    /// * `bits` - Count of codes per bit length `1..=16`.
    /// * `vals` - Symbol values in canonical order.
    ///
    /// # Returns
    /// * [`DecodeHuffman`] - Ready-to-query Huffman decoder.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible construction.
    ///
    /// # Examples
    /// ```ignore
    /// let dec = DecodeHuffman::from_bits_vals(&DC_LUM_BITS, DC_LUM_VALS.to_vec());
    /// ```
    fn from_bits_vals(bits: &[u8; 16], vals: Vec<u8>) -> Self {
        let mut levels = [(0i32, -1i32, 0usize); 16];
        let mut code = 0i32;
        let mut offset = 0usize;
        for (i, &count) in bits.iter().enumerate() {
            if count > 0 {
                let min_code = code;
                let max_code = code + i32::from(count) - 1;
                levels[i] = (min_code, max_code, offset);
                offset += usize::from(count);
                code += i32::from(count);
            }
            code <<= 1;
        }
        Self { levels, vals }
    }
}

/// Bitstream reader for JPEG entropy-coded scan segments with byte-unstuffing.
struct JpegBitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u32,
    bit_count: u8,
}

impl<'a> JpegBitReader<'a> {
    /// Creates a new [`JpegBitReader`] starting at byte index `pos`.
    ///
    /// # Arguments
    /// * `data` - Complete JPEG buffer.
    /// * `pos` - Byte offset immediately after the SOS header.
    ///
    /// # Returns
    /// * [`JpegBitReader`] - Initialized MSB-first bit reader.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```ignore
    /// let mut reader = JpegBitReader::new(bytes, start_pos);
    /// ```
    fn new(data: &'a [u8], pos: usize) -> Self {
        Self {
            data,
            pos,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    /// Reads the next single entropy-coded bit.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit reader.
    ///
    /// # Returns
    /// * `CoreResult<u32>` - `0` or `1`.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] on unexpected EOF or non-stuffed marker inside entropy data.
    ///
    /// # Examples
    /// ```ignore
    /// let bit = reader.read_bit()?;
    /// ```
    fn read_bit(&mut self) -> CoreResult<u32> {
        if self.bit_count == 0 {
            let byte = self.next_entropy_byte()?;
            self.bit_buf = u32::from(byte);
            self.bit_count = 8;
        }
        self.bit_count -= 1;
        Ok((self.bit_buf >> self.bit_count) & 1)
    }

    /// Reads `count` unsigned bits MSB-first.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit reader.
    /// * `count` - Number of bits to read (`0..=16`).
    ///
    /// # Returns
    /// * `CoreResult<u16>` - Value assembled from the read bits.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] if the stream terminates prematurely.
    ///
    /// # Examples
    /// ```ignore
    /// let raw = reader.read_bits(4)?;
    /// ```
    fn read_bits(&mut self, count: u8) -> CoreResult<u16> {
        let mut val = 0u16;
        for _ in 0..count {
            val = (val << 1) | (self.read_bit()? as u16);
        }
        Ok(val)
    }

    /// Decodes one Huffman symbol from the bitstream.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit reader.
    /// * `table` - Canonical Huffman decoder table.
    ///
    /// # Returns
    /// * `CoreResult<u8>` - Decoded Huffman symbol byte.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] if no codeword matches within 16 bits.
    ///
    /// # Examples
    /// ```ignore
    /// let sym = reader.decode_huffman(&dc_table)?;
    /// ```
    fn decode_huffman(&mut self, table: &DecodeHuffman) -> CoreResult<u8> {
        let mut code = 0i32;
        for &(min_c, max_c, offset) in &table.levels {
            code = (code << 1) | (self.read_bit()? as i32);
            if max_c >= 0 && code <= max_c {
                let idx = offset + (code - min_c) as usize;
                return table
                    .vals
                    .get(idx)
                    .copied()
                    .ok_or_else(|| jpeg_err("huffman symbol index out of range"));
            }
        }
        Err(jpeg_err("invalid huffman codeword in scan"))
    }

    /// Discards remaining bits in the current byte and skips an optional `RST0..=RST7` marker.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit reader.
    ///
    /// # Returns
    /// * `()` - Realigns reader to the next restart interval.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible alignment.
    ///
    /// # Examples
    /// ```ignore
    /// reader.align_and_skip_rst();
    /// ```
    fn align_and_skip_rst(&mut self) {
        self.bit_count = 0;
        self.bit_buf = 0;
        while self.pos + 1 < self.data.len()
            && self.data[self.pos] == 0xFF
            && (0xD0..=0xD7).contains(&self.data[self.pos + 1])
        {
            self.pos += 2;
        }
    }

    /// Reads the next byte from entropy-coded data, unstuffing `0xFF 0x00` sequences.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit reader.
    ///
    /// # Returns
    /// * `CoreResult<u8>` - Next entropy byte.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] on unexpected EOF or stray marker.
    ///
    /// # Examples
    /// ```ignore
    /// let b = reader.next_entropy_byte()?;
    /// ```
    fn next_entropy_byte(&mut self) -> CoreResult<u8> {
        if self.pos >= self.data.len() {
            return Err(jpeg_err("unexpected end of entropy stream"));
        }
        let b = self.data[self.pos];
        self.pos += 1;
        if b != 0xFF {
            return Ok(b);
        }
        while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
            self.pos += 1;
        }
        if self.pos >= self.data.len() {
            return Err(jpeg_err("truncated stuffed 0xFF byte"));
        }
        let next = self.data[self.pos];
        if next == 0x00 {
            self.pos += 1;
            Ok(0xFF)
        } else {
            // Rewind before marker (for example EOI) and pad with zero byte
            self.pos = self.pos.saturating_sub(1);
            Ok(0x00)
        }
    }
}

/// Reads a length-prefixed JPEG marker segment payload (excluding its 2-byte big-endian length).
///
/// # Arguments
/// * `bytes` - Full JPEG buffer.
/// * `pos` - Cursor positioned at the 2-byte length field; advanced past the segment on success.
///
/// # Returns
/// * `CoreResult<&'a [u8]>` - Segment payload slice.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if the length is `< 2` or exceeds remaining bytes.
///
/// # Examples
/// ```ignore
/// let payload = read_segment(bytes, &mut pos)?;
/// ```
fn read_segment<'a>(bytes: &'a [u8], pos: &mut usize) -> CoreResult<&'a [u8]> {
    if *pos + 2 > bytes.len() {
        return Err(jpeg_err("truncated jpeg segment length"));
    }
    let len = usize::from(u16::from_be_bytes([bytes[*pos], bytes[*pos + 1]]));
    if len < 2 || *pos + len > bytes.len() {
        return Err(jpeg_err("invalid jpeg segment length"));
    }
    let payload = &bytes[*pos + 2..*pos + len];
    *pos += len;
    Ok(payload)
}

/// Parses one or more quantization tables from a DQT segment payload.
///
/// # Arguments
/// * `seg` - DQT payload slice.
/// * `tables` - Destination array of up to 4 quantization tables (stored in zig-zag order).
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` when all tables parse cleanly.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if table id, precision, or byte length is invalid.
///
/// # Examples
/// ```ignore
/// parse_dqt(segment, &mut quant_tables)?;
/// ```
fn parse_dqt(seg: &[u8], tables: &mut [Option<[u16; 64]>; 4]) -> CoreResult<()> {
    let mut i = 0usize;
    while i < seg.len() {
        let pq_tq = seg[i];
        i += 1;
        let precision = pq_tq >> 4;
        let id = usize::from(pq_tq & 0x0F);
        if id >= 4 {
            return Err(jpeg_err("quantization table id out of range"));
        }
        let mut table = [0u16; 64];
        match precision {
            0 => {
                if i + 64 > seg.len() {
                    return Err(jpeg_err("truncated 8-bit DQT table"));
                }
                for (z, slot) in table.iter_mut().enumerate() {
                    *slot = u16::from(seg[i + z]);
                }
                i += 64;
            }
            1 => {
                if i + 128 > seg.len() {
                    return Err(jpeg_err("truncated 16-bit DQT table"));
                }
                for (z, slot) in table.iter_mut().enumerate() {
                    *slot = u16::from_be_bytes([seg[i + z * 2], seg[i + z * 2 + 1]]);
                }
                i += 128;
            }
            _ => return Err(jpeg_err("invalid DQT precision")),
        }
        tables[id] = Some(table);
    }
    Ok(())
}

/// Parses a Baseline SOF0 frame header segment.
///
/// # Arguments
/// * `seg` - SOF0 payload slice.
///
/// # Returns
/// * `CoreResult<FrameHeader>` - Parsed dimensions and component sampling info.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] on non-8-bit precision, zero dimensions, or unsupported component counts.
///
/// # Examples
/// ```ignore
/// let header = parse_sof0(segment)?;
/// ```
fn parse_sof0(seg: &[u8]) -> CoreResult<FrameHeader> {
    if seg.len() < 6 {
        return Err(jpeg_err("truncated SOF0 segment"));
    }
    let precision = seg[0];
    if precision != 8 {
        return Err(jpeg_err("only 8-bit baseline jpeg is supported"));
    }
    let height = u16::from_be_bytes([seg[1], seg[2]]);
    let width = u16::from_be_bytes([seg[3], seg[4]]);
    let num_comp = usize::from(seg[5]);
    if width == 0 || height == 0 || (num_comp != 1 && num_comp != 3) {
        return Err(jpeg_err("unsupported jpeg dimensions or component count"));
    }
    if seg.len() != 6 + num_comp * 3 {
        return Err(jpeg_err("SOF0 component table length mismatch"));
    }

    let mut components = Vec::with_capacity(num_comp);
    let mut max_h = 1u8;
    let mut max_v = 1u8;
    for c in 0..num_comp {
        let base = 6 + c * 3;
        let id = seg[base];
        let samp = seg[base + 1];
        let h_samp = samp >> 4;
        let v_samp = samp & 0x0F;
        let quant_id = seg[base + 2];
        if h_samp == 0 || v_samp == 0 || h_samp > 4 || v_samp > 4 || quant_id >= 4 {
            return Err(jpeg_err("invalid SOF0 sampling or quantization id"));
        }
        max_h = max_h.max(h_samp);
        max_v = max_v.max(v_samp);
        components.push(FrameComponent {
            id,
            h_samp,
            v_samp,
            quant_id,
        });
    }

    Ok(FrameHeader {
        width,
        height,
        components,
        max_h,
        max_v,
    })
}

/// Parses one or more Huffman tables from a DHT segment payload.
///
/// # Arguments
/// * `seg` - DHT payload slice.
/// * `dc_tables` - Destination DC Huffman table slots (`0..4`).
/// * `ac_tables` - Destination AC Huffman table slots (`0..4`).
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` when all tables parse cleanly.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if class, table id, or symbol count is invalid.
///
/// # Examples
/// ```ignore
/// parse_dht(segment, &mut dc_tables, &mut ac_tables)?;
/// ```
fn parse_dht(
    seg: &[u8],
    dc_tables: &mut [Option<DecodeHuffman>; 4],
    ac_tables: &mut [Option<DecodeHuffman>; 4],
) -> CoreResult<()> {
    let mut i = 0usize;
    while i < seg.len() {
        if i + 17 > seg.len() {
            return Err(jpeg_err("truncated DHT header"));
        }
        let tc_th = seg[i];
        let class = tc_th >> 4;
        let id = usize::from(tc_th & 0x0F);
        if class > 1 || id >= 4 {
            return Err(jpeg_err("invalid DHT class or table id"));
        }
        let mut bits = [0u8; 16];
        bits.copy_from_slice(&seg[i + 1..i + 17]);
        i += 17;
        let total_syms: usize = bits.iter().map(|&c| usize::from(c)).sum();
        if i + total_syms > seg.len() {
            return Err(jpeg_err("truncated DHT symbol list"));
        }
        let vals = seg[i..i + total_syms].to_vec();
        i += total_syms;
        let table = DecodeHuffman::from_bits_vals(&bits, vals);
        if class == 0 {
            dc_tables[id] = Some(table);
        } else {
            ac_tables[id] = Some(table);
        }
    }
    Ok(())
}

/// Parses an SOS (Start of Scan) header and binds scan components to frame components.
///
/// # Arguments
/// * `seg` - SOS payload slice.
/// * `frame` - Previously parsed [`FrameHeader`].
///
/// # Returns
/// * `CoreResult<Vec<ScanComponent>>` - Ordered list of scan components.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if component ids or table selectors are invalid.
///
/// # Examples
/// ```ignore
/// let scan = parse_sos(segment, &frame)?;
/// ```
fn parse_sos(seg: &[u8], frame: &FrameHeader) -> CoreResult<Vec<ScanComponent>> {
    if seg.is_empty() {
        return Err(jpeg_err("empty SOS segment"));
    }
    let ns = usize::from(seg[0]);
    if ns != frame.components.len() || seg.len() != 1 + ns * 2 + 3 {
        return Err(jpeg_err("unsupported or truncated SOS component count"));
    }
    let mut scan = Vec::with_capacity(ns);
    for i in 0..ns {
        let comp_id = seg[1 + i * 2];
        let td_ta = seg[2 + i * 2];
        let dc_table = usize::from(td_ta >> 4);
        let ac_table = usize::from(td_ta & 0x0F);
        if dc_table >= 4 || ac_table >= 4 {
            return Err(jpeg_err("SOS huffman table selector out of range"));
        }
        let frame_idx = frame
            .components
            .iter()
            .position(|c| c.id == comp_id)
            .ok_or_else(|| jpeg_err("SOS references unknown component id"))?;
        scan.push(ScanComponent {
            frame_idx,
            dc_table,
            ac_table,
        });
    }
    Ok(scan)
}

/// Decodes all MCUs in a baseline scan and converts YCbCr/grayscale planes into an [`RgbaImage`].
///
/// # Arguments
/// * `bytes` - Complete JPEG stream.
/// * `scan_start` - Offset immediately following the SOS header.
/// * `frame` - Parsed SOF0 frame header.
/// * `scan` - Parsed SOS scan components.
/// * `quant_tables` - Parsed quantization tables (zig-zag order).
/// * `dc_tables` - Parsed DC Huffman tables.
/// * `ac_tables` - Parsed AC Huffman tables.
/// * `restart_interval` - MCU restart interval (`0` if disabled).
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded RGBA8 image buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if any required table is missing or entropy decoding fails.
///
/// # Examples
/// ```ignore
/// let img = decode_scan(bytes, pos, &frame, &scan, &qt, &dc, &ac, dri)?;
/// ```
#[allow(clippy::too_many_arguments)]
fn decode_scan(
    bytes: &[u8],
    scan_start: usize,
    frame: &FrameHeader,
    scan: &[ScanComponent],
    quant_tables: &[Option<[u16; 64]>; 4],
    dc_tables: &[Option<DecodeHuffman>; 4],
    ac_tables: &[Option<DecodeHuffman>; 4],
    restart_interval: u16,
) -> CoreResult<RgbaImage> {
    let width = usize::from(frame.width);
    let height = usize::from(frame.height);
    let mcu_w = usize::from(frame.max_h) * 8;
    let mcu_h = usize::from(frame.max_v) * 8;
    let mcus_x = width.div_ceil(mcu_w);
    let mcus_y = height.div_ceil(mcu_h);

    let comp_count = frame.components.len();
    let mut planes: Vec<(usize, usize, Vec<f64>)> = frame
        .components
        .iter()
        .map(|c| {
            let pw = mcus_x * usize::from(c.h_samp) * 8;
            let ph = mcus_y * usize::from(c.v_samp) * 8;
            (pw, ph, vec![128.0f64; pw * ph])
        })
        .collect();

    let cos = precompute_dct_cos();
    let mut reader = JpegBitReader::new(bytes, scan_start);
    let mut prev_dc = vec![0i32; comp_count];
    let mut mcu_index: usize = 0;

    for mcu_y in 0..mcus_y {
        for mcu_x in 0..mcus_x {
            if restart_interval > 0
                && mcu_index > 0
                && mcu_index % usize::from(restart_interval) == 0
            {
                reader.align_and_skip_rst();
                prev_dc.fill(0);
            }

            for sc in scan {
                let fc = frame.components[sc.frame_idx];
                let q = quant_tables[usize::from(fc.quant_id)]
                    .as_ref()
                    .ok_or_else(|| jpeg_err("missing quantization table for component"))?;
                let dc_huff = dc_tables[sc.dc_table]
                    .as_ref()
                    .ok_or_else(|| jpeg_err("missing DC huffman table"))?;
                let ac_huff = ac_tables[sc.ac_table]
                    .as_ref()
                    .ok_or_else(|| jpeg_err("missing AC huffman table"))?;

                let (plane_w, _, ref mut plane_data) = planes[sc.frame_idx];

                for bv in 0..usize::from(fc.v_samp) {
                    for bh in 0..usize::from(fc.h_samp) {
                        let block = decode_block(
                            &mut reader,
                            q,
                            &cos,
                            dc_huff,
                            ac_huff,
                            &mut prev_dc[sc.frame_idx],
                        )?;
                        let base_x = (mcu_x * usize::from(fc.h_samp) + bh) * 8;
                        let base_y = (mcu_y * usize::from(fc.v_samp) + bv) * 8;
                        for dy in 0..8 {
                            let row_off = (base_y + dy) * plane_w + base_x;
                            plane_data[row_off..row_off + 8]
                                .copy_from_slice(&block[dy * 8..dy * 8 + 8]);
                        }
                    }
                }
            }

            mcu_index += 1;
        }
    }

    let mut rgba = vec![255u8; width * height * 4];
    if comp_count == 1 {
        let (pw, _, ref y_plane) = planes[0];
        for y in 0..height {
            for x in 0..width {
                let g = y_plane[y * pw + x].round().clamp(0.0, 255.0) as u8;
                let off = (y * width + x) * 4;
                rgba[off] = g;
                rgba[off + 1] = g;
                rgba[off + 2] = g;
                rgba[off + 3] = 255;
            }
        }
    } else {
        let max_h = usize::from(frame.max_h);
        let max_v = usize::from(frame.max_v);
        let (yw, _, ref y_plane) = planes[0];
        let (cbw, _, ref cb_plane) = planes[1];
        let (crw, _, ref cr_plane) = planes[2];
        let c0 = frame.components[0];
        let c1 = frame.components[1];
        let c2 = frame.components[2];

        for y in 0..height {
            let yy = (y * usize::from(c0.v_samp)) / max_v;
            let cby = (y * usize::from(c1.v_samp)) / max_v;
            let cry = (y * usize::from(c2.v_samp)) / max_v;
            for x in 0..width {
                let yx = (x * usize::from(c0.h_samp)) / max_h;
                let cbx = (x * usize::from(c1.h_samp)) / max_h;
                let crx = (x * usize::from(c2.h_samp)) / max_h;

                let yv = y_plane[yy * yw + yx];
                let cb = cb_plane[cby * cbw + cbx] - 128.0;
                let cr = cr_plane[cry * crw + crx] - 128.0;

                let r = (yv + 1.402 * cr).round().clamp(0.0, 255.0) as u8;
                let g = (yv - 0.344_136 * cb - 0.714_136 * cr)
                    .round()
                    .clamp(0.0, 255.0) as u8;
                let b = (yv + 1.772 * cb).round().clamp(0.0, 255.0) as u8;

                let off = (y * width + x) * 4;
                rgba[off] = r;
                rgba[off + 1] = g;
                rgba[off + 2] = b;
                rgba[off + 3] = 255;
            }
        }
    }

    RgbaImage::new(u32::from(frame.width), u32::from(frame.height), rgba)
}

/// Decodes a single 8x8 spatial block from the JPEG entropy bitstream.
///
/// # Arguments
/// * `reader` - Entropy bitstream reader.
/// * `quant_zz` - Quantization table in zig-zag order.
/// * `cos` - Precomputed DCT cosine table.
/// * `dc_huff` - DC Huffman decoder table.
/// * `ac_huff` - AC Huffman decoder table.
/// * `prev_dc` - Running DC predictor updated in place.
///
/// # Returns
/// * `CoreResult<[f64; 64]>` - Spatial 8x8 samples in `0.0..=255.0`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if Huffman decoding fails or AC run overflows 64 coefficients.
///
/// # Examples
/// ```ignore
/// let block = decode_block(&mut reader, q, &cos, dc_huff, ac_huff, &mut prev_dc)?;
/// ```
fn decode_block(
    reader: &mut JpegBitReader<'_>,
    quant_zz: &[u16; 64],
    cos: &[[f64; 8]; 8],
    dc_huff: &DecodeHuffman,
    ac_huff: &DecodeHuffman,
    prev_dc: &mut i32,
) -> CoreResult<[f64; 64]> {
    let mut coeffs = [0.0f64; 64];

    // DC coefficient
    let dc_cat = reader.decode_huffman(dc_huff)?;
    if dc_cat > 15 {
        return Err(jpeg_err("invalid DC category > 15"));
    }
    let dc_diff = if dc_cat == 0 {
        0
    } else {
        let raw = reader.read_bits(dc_cat)?;
        extend_sign(raw, dc_cat)
    };
    *prev_dc += dc_diff;
    coeffs[ZIGZAG[0]] = f64::from(*prev_dc) * f64::from(quant_zz[0]);

    // AC coefficients
    let mut k = 1usize;
    while k < 64 {
        let sym = reader.decode_huffman(ac_huff)?;
        if sym == 0x00 {
            break; // EOB
        }
        let run = usize::from(sym >> 4);
        let size = sym & 0x0F;
        if sym == 0xF0 {
            k += 16;
            continue;
        }
        k += run;
        if k >= 64 {
            return Err(jpeg_err("AC coefficient run exceeds 8x8 block"));
        }
        let val = if size == 0 {
            0
        } else {
            let raw = reader.read_bits(size)?;
            extend_sign(raw, size)
        };
        coeffs[ZIGZAG[k]] = f64::from(val) * f64::from(quant_zz[k]);
        k += 1;
    }

    Ok(idct_8x8(&coeffs, cos))
}

/// Extends a JPEG VLI bit value of `bits` length to a signed `i32` per Annex F.2.2.1.
///
/// # Arguments
/// * `v` - Raw unsigned bits read from the entropy stream.
/// * `bits` - Number of bits read (`1..=15`).
///
/// # Returns
/// * `i32` - Sign-extended coefficient value.
///
/// # Errors / Exceptions
/// * None. Infallible bit manipulation.
///
/// # Examples
/// ```ignore
/// assert_eq!(extend_sign(0, 1), -1);
/// assert_eq!(extend_sign(1, 1), 1);
/// ```
fn extend_sign(v: u16, bits: u8) -> i32 {
    let val = i32::from(v);
    let threshold = 1i32 << (bits - 1);
    if val < threshold {
        val - ((1i32 << bits) - 1)
    } else {
        val
    }
}

/// Constructs a [`CoreError::CodecError`] tagged for `"jpeg"`.
///
/// # Arguments
/// * `detail` - Error description message.
///
/// # Returns
/// * [`CoreError`] - Formatted JPEG codec error.
///
/// # Errors / Exceptions
/// * None. Helper constructor.
///
/// # Examples
/// ```ignore
/// return Err(jpeg_err("corrupt marker"));
/// ```
fn jpeg_err(detail: &str) -> CoreError {
    CoreError::CodecError {
        format: "jpeg",
        detail: detail.to_string(),
    }
}
