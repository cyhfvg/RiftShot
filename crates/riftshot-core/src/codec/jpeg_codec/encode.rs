//! Baseline Sequential DCT JPEG (YCbCr 4:4:4, JFIF 1.01) encoder.

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

use super::{
    AC_CHR_BITS, AC_CHR_VALS, AC_LUM_BITS, AC_LUM_VALS, DC_CHR_BITS, DC_CHR_VALS, DC_LUM_BITS,
    DC_LUM_VALS, STD_CHROMINANCE_QUANT, STD_LUMINANCE_QUANT, ZIGZAG, fdct_8x8, precompute_dct_cos,
    scale_quant_table,
};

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
pub(in crate::codec) fn encode_jpeg(image: &RgbaImage, quality: u8) -> CoreResult<Vec<u8>> {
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
