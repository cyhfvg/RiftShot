//! Pure-Rust Baseline DCT JPEG (ISO/IEC 10918-1 / JFIF 1.01) encoder and decoder.

mod decode;
mod encode;

pub(super) use decode::decode_jpeg;
pub(super) use encode::encode_jpeg;

use std::f64::consts::PI;

use crate::error::CoreError;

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
