//! Baseline Sequential DCT JPEG decoder supporting 4:4:4, 4:2:2, 4:2:0, and grayscale scans.

use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

use super::{ZIGZAG, idct_8x8, jpeg_err, precompute_dct_cos};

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
pub(in crate::codec) fn decode_jpeg(bytes: &[u8]) -> CoreResult<RgbaImage> {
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
        while self.pos < self.data.len() && self.data[self.pos] == 0xFF {
            if self.pos + 1 >= self.data.len() {
                break;
            }
            let marker = self.data[self.pos + 1];
            if marker == 0xFF {
                self.pos += 1;
                continue;
            }
            if (0xD0..=0xD7).contains(&marker) {
                self.pos += 2;
                continue;
            }
            break;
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
            Err(jpeg_err("unexpected marker in entropy stream"))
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stray_marker_is_not_decoded_as_zero_bytes() {
        let mut reader = JpegBitReader::new(&[0xFF, 0xD9], 0);
        assert!(reader.next_entropy_byte().is_err());
    }

    #[test]
    fn restart_marker_fill_bytes_are_skipped() {
        let mut reader = JpegBitReader::new(&[0xFF, 0xFF, 0xD0, 0x12], 0);
        reader.align_and_skip_rst();
        assert_eq!(reader.pos, 3);
        assert_eq!(reader.next_entropy_byte().expect("entropy"), 0x12);
    }
}
