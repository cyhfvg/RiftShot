//! Lossless RIFF `WEBP` (`VP8L`) decoder supporting all 4 RFC 9649 transforms and meta-prefix codes.

use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

use super::{CODE_LENGTH_ORDER, DISTANCE_MAP, LsbBitReader, Vp8lTransform, webp_err};

/// Decodes a RIFF `WEBP` lossless (`VP8L`) byte slice into an RGBA8 [`RgbaImage`].
///
/// Supports `VP8X` extended headers, all four `VP8L` transforms (`Predictor`, `Color`,
/// `SubtractGreen`, `ColorIndexing`), color caches, meta-prefix codes, and LZ77 backward references.
///
/// # Arguments
/// * `bytes` - Raw WebP file bytes.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded RGBA8 image buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if the container is malformed, contains only lossy `VP8 `,
///   or has an invalid `VP8L` bitstream.
///
/// # Examples
/// ```ignore
/// let img = decode_webp(&webp_bytes)?;
/// ```
pub(in crate::codec) fn decode_webp(bytes: &[u8]) -> CoreResult<RgbaImage> {
    if bytes.len() < 20 || &bytes[0..4] != b"RIFF" || &bytes[8..12] != b"WEBP" {
        return Err(webp_err("invalid RIFF WEBP header"));
    }

    let mut pos = 12usize;
    let mut vp8l_payload: Option<&[u8]> = None;
    let mut saw_lossy_vp8 = false;

    while pos + 8 <= bytes.len() {
        let fourcc = &bytes[pos..pos + 4];
        let size = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        if pos + size > bytes.len() {
            return Err(webp_err("truncated RIFF chunk payload"));
        }
        if fourcc == b"VP8L" {
            vp8l_payload = Some(&bytes[pos..pos + size]);
            break;
        }
        if fourcc == b"VP8 " {
            saw_lossy_vp8 = true;
        }
        pos += size + (size & 1);
    }

    let payload = match vp8l_payload {
        Some(p) => p,
        None if saw_lossy_vp8 => {
            return Err(webp_err(
                "lossy VP8 webp decoding is not supported; use lossless VP8L",
            ));
        }
        None => return Err(webp_err("missing VP8L chunk in WEBP container")),
    };

    if payload.len() < 5 || payload[0] != 0x2F {
        return Err(webp_err("invalid VP8L signature byte"));
    }

    let mut br = LsbBitReader::new(&payload[1..]);
    let width = br.read_bits(14)? + 1;
    let height = br.read_bits(14)? + 1;
    let _alpha_is_used = br.read_bits(1)?;
    let version = br.read_bits(3)?;
    if version != 0 {
        return Err(webp_err("unsupported VP8L version number"));
    }

    // Read transforms
    let mut transforms = Vec::new();
    let mut current_width = width;
    while br.read_bits(1)? == 1 {
        let kind = br.read_bits(2)?;
        match kind {
            0 => {
                // Predictor
                let size_bits = br.read_bits(3)? + 2;
                let block_w = sub_sample_size(current_width, size_bits);
                let block_h = sub_sample_size(height, size_bits);
                let data = decode_vp8l_image_data(&mut br, block_w, block_h, false)?;
                transforms.push(Vp8lTransform::Predictor {
                    size_bits,
                    block_w,
                    data,
                });
            }
            1 => {
                // Color transform
                let size_bits = br.read_bits(3)? + 2;
                let block_w = sub_sample_size(current_width, size_bits);
                let block_h = sub_sample_size(height, size_bits);
                let data = decode_vp8l_image_data(&mut br, block_w, block_h, false)?;
                transforms.push(Vp8lTransform::Color {
                    size_bits,
                    block_w,
                    data,
                });
            }
            2 => {
                transforms.push(Vp8lTransform::SubtractGreen);
            }
            3 => {
                // Color indexing (palette)
                let table_size = br.read_bits(8)? + 1;
                let mut palette = decode_vp8l_image_data(&mut br, table_size, 1, false)?;
                for i in 1..palette.len() {
                    palette[i] = add_argb(palette[i], palette[i - 1]);
                }
                let width_bits = if table_size <= 2 {
                    3
                } else if table_size <= 4 {
                    2
                } else if table_size <= 16 {
                    1
                } else {
                    0
                };
                let orig_w = current_width;
                current_width = sub_sample_size(current_width, width_bits);
                transforms.push(Vp8lTransform::ColorIndexing {
                    palette,
                    width_bits,
                    orig_width: orig_w,
                });
            }
            _ => return Err(webp_err("unknown VP8L transform type")),
        }
    }

    let mut pixels = decode_vp8l_image_data(&mut br, current_width, height, true)?;

    // Apply inverse transforms in reverse order
    for transform in transforms.into_iter().rev() {
        match transform {
            Vp8lTransform::SubtractGreen => {
                for px in &mut pixels {
                    let a = (*px >> 24) & 0xFF;
                    let g = (*px >> 8) & 0xFF;
                    let r = ((*px >> 16) + g) & 0xFF;
                    let b = (*px + g) & 0xFF;
                    *px = (a << 24) | (r << 16) | (g << 8) | b;
                }
            }
            Vp8lTransform::Predictor {
                size_bits,
                block_w,
                data,
            } => {
                apply_inverse_predictor(
                    &mut pixels,
                    current_width,
                    height,
                    size_bits,
                    block_w,
                    &data,
                );
            }
            Vp8lTransform::Color {
                size_bits,
                block_w,
                data,
            } => {
                apply_inverse_color(
                    &mut pixels,
                    current_width,
                    height,
                    size_bits,
                    block_w,
                    &data,
                );
            }
            Vp8lTransform::ColorIndexing {
                palette,
                width_bits,
                orig_width,
            } => {
                pixels = apply_inverse_color_indexing(
                    &pixels,
                    current_width,
                    orig_width,
                    height,
                    width_bits,
                    &palette,
                );
                current_width = orig_width;
            }
        }
    }

    // Convert ARGB u32 -> RGBA8 byte buffer
    let mut rgba = Vec::with_capacity(pixels.len() * 4);
    for px in pixels {
        let a = ((px >> 24) & 0xFF) as u8;
        let r = ((px >> 16) & 0xFF) as u8;
        let g = ((px >> 8) & 0xFF) as u8;
        let b = (px & 0xFF) as u8;
        rgba.extend_from_slice(&[r, g, b, a]);
    }

    RgbaImage::new(width, height, rgba)
}

/// Canonical Huffman prefix code tree used by the `VP8L` decoder.
#[derive(Debug, Clone)]
enum PrefixDecoder {
    Single(u16),
    Tree {
        /// `(min_code, max_code, offset)` per bit length `1..=15`.
        levels: Box<[(i32, i32, usize); 15]>,
        symbols: Vec<u16>,
    },
}

impl PrefixDecoder {
    /// Builds a [`PrefixDecoder`] from symbol code lengths (`0..=15`).
    ///
    /// # Arguments
    /// * `lengths` - Code length per symbol (`0` means absent).
    ///
    /// # Returns
    /// * `CoreResult<PrefixDecoder>` - Constructed decoder.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] if the code lengths define an empty or invalid tree.
    ///
    /// # Examples
    /// ```ignore
    /// let dec = PrefixDecoder::from_lengths(&lengths)?;
    /// ```
    fn from_lengths(lengths: &[u8]) -> CoreResult<Self> {
        let mut counts = [0u32; 16];
        let mut non_zero = 0usize;
        let mut last_sym = 0u16;
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 15 {
                return Err(webp_err("prefix code length exceeds 15 bits"));
            }
            if len > 0 {
                counts[usize::from(len)] += 1;
                non_zero += 1;
                last_sym = sym as u16;
            }
        }
        if non_zero == 0 {
            return Ok(Self::Single(0));
        }
        if non_zero == 1 {
            return Ok(Self::Single(last_sym));
        }

        let mut offsets = [0usize; 16];
        let mut total = 0usize;
        for bits in 1..=15 {
            offsets[bits] = total;
            total += counts[bits] as usize;
        }
        let mut symbols = vec![0u16; total];
        let mut cur_off = offsets;
        for (sym, &len) in lengths.iter().enumerate() {
            if len > 0 {
                let b = usize::from(len);
                symbols[cur_off[b]] = sym as u16;
                cur_off[b] += 1;
            }
        }

        let mut levels = [(0i32, -1i32, 0usize); 15];
        let mut code = 0i32;
        for bits in 1..=15 {
            let count = counts[bits] as i32;
            if count > 0 {
                levels[bits - 1] = (code, code + count - 1, offsets[bits]);
                code += count;
            }
            code <<= 1;
        }

        Ok(Self::Tree {
            levels: Box::new(levels),
            symbols,
        })
    }

    /// Decodes a single symbol from `br`.
    ///
    /// # Arguments
    /// * `&self` - Prefix decoder tree.
    /// * `br` - LSB-first bit reader.
    ///
    /// # Returns
    /// * `CoreResult<u16>` - Decoded symbol value.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] if no valid codeword matches within 15 bits.
    ///
    /// # Examples
    /// ```ignore
    /// let sym = tree.decode(&mut br)?;
    /// ```
    fn decode(&self, br: &mut LsbBitReader<'_>) -> CoreResult<u16> {
        match self {
            Self::Single(sym) => Ok(*sym),
            Self::Tree { levels, symbols } => {
                let mut code = 0i32;
                for &(min_c, max_c, off) in levels.iter() {
                    code = (code << 1) | (br.read_bits(1)? as i32);
                    if max_c >= 0 && code <= max_c {
                        let idx = off + (code - min_c) as usize;
                        return symbols
                            .get(idx)
                            .copied()
                            .ok_or_else(|| webp_err("prefix symbol index out of bounds"));
                    }
                }
                Err(webp_err("invalid VP8L prefix codeword"))
            }
        }
    }
}

/// Five prefix code trees forming one `VP8L` prefix code group.
#[derive(Debug, Clone)]
struct PrefixGroup {
    green: PrefixDecoder,
    red: PrefixDecoder,
    blue: PrefixDecoder,
    alpha: PrefixDecoder,
    distance: PrefixDecoder,
}

/// Reads a single `VP8L` prefix code tree (simple or normal) for `alphabet_size`.
///
/// # Arguments
/// * `br` - Active `VP8L` bit reader.
/// * `alphabet_size` - Maximum number of symbols in this prefix code.
///
/// # Returns
/// * `CoreResult<PrefixDecoder>` - Parsed prefix code tree.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if the prefix code header is malformed.
///
/// # Examples
/// ```ignore
/// let green_tree = read_prefix_code(&mut br, 280)?;
/// ```
fn read_prefix_code(br: &mut LsbBitReader<'_>, alphabet_size: usize) -> CoreResult<PrefixDecoder> {
    let is_simple = br.read_bits(1)?;
    if is_simple == 1 {
        let num_symbols = br.read_bits(1)? + 1;
        let is_first_8bits = br.read_bits(1)?;
        let sym0 = br.read_bits(if is_first_8bits == 1 { 8 } else { 1 })? as u16;
        if usize::from(sym0) >= alphabet_size {
            return Err(webp_err("simple prefix symbol exceeds alphabet size"));
        }
        if num_symbols == 1 {
            return Ok(PrefixDecoder::Single(sym0));
        }
        let sym1 = br.read_bits(8)? as u16;
        if usize::from(sym1) >= alphabet_size {
            return Err(webp_err("simple prefix symbol exceeds alphabet size"));
        }
        if sym0 == sym1 {
            return Ok(PrefixDecoder::Single(sym0));
        }
        let (lo, hi) = if sym0 < sym1 {
            (sym0, sym1)
        } else {
            (sym1, sym0)
        };
        let mut levels = [(0i32, -1i32, 0usize); 15];
        levels[0] = (0, 1, 0);
        return Ok(PrefixDecoder::Tree {
            levels: Box::new(levels),
            symbols: vec![lo, hi],
        });
    }

    let num_cl = (br.read_bits(4)? + 4) as usize;
    let mut cl_lengths = [0u8; 19];
    for &idx in &CODE_LENGTH_ORDER[..num_cl] {
        cl_lengths[idx] = br.read_bits(3)? as u8;
    }
    let cl_decoder = PrefixDecoder::from_lengths(&cl_lengths)?;

    let use_max = br.read_bits(1)?;
    let max_symbol = if use_max == 1 {
        let length_nbits = (2 + 2 * br.read_bits(3)?) as u8;
        let val = 2 + br.read_bits(length_nbits)? as usize;
        if val > alphabet_size {
            return Err(webp_err("prefix code max_symbol exceeds alphabet size"));
        }
        val
    } else {
        alphabet_size
    };

    let mut lengths = vec![0u8; alphabet_size];
    let mut prev_code_len: u8 = 8;
    let mut symbol = 0usize;
    let mut remaining_tokens = max_symbol;

    while symbol < alphabet_size && remaining_tokens > 0 {
        remaining_tokens -= 1;
        let code = cl_decoder.decode(br)?;
        match code {
            0..=15 => {
                let len = code as u8;
                lengths[symbol] = len;
                symbol += 1;
                if len != 0 {
                    prev_code_len = len;
                }
            }
            16 => {
                let repeat = (br.read_bits(2)? + 3) as usize;
                for _ in 0..repeat {
                    if symbol >= alphabet_size {
                        return Err(webp_err("code-length repeat overflows alphabet"));
                    }
                    lengths[symbol] = prev_code_len;
                    symbol += 1;
                }
            }
            17 => {
                let repeat = (br.read_bits(3)? + 3) as usize;
                symbol = (symbol + repeat).min(alphabet_size);
            }
            18 => {
                let repeat = (br.read_bits(7)? + 11) as usize;
                symbol = (symbol + repeat).min(alphabet_size);
            }
            _ => return Err(webp_err("invalid code-length symbol")),
        }
    }

    PrefixDecoder::from_lengths(&lengths)
}

/// Decodes an entropy-coded `VP8L` image plane (main image or transform sub-image).
///
/// # Arguments
/// * `br` - Active `VP8L` bit reader.
/// * `width` - Image plane width in pixels.
/// * `height` - Image plane height in pixels.
/// * `allow_meta` - Whether a meta-prefix image flag is present (`true` for the top-level image).
///
/// # Returns
/// * `CoreResult<Vec<u32>>` - Decoded row-major ARGB pixels (`(a << 24) | (r << 16) | (g << 8) | b`).
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if color cache bits, prefix codes, or LZ77 references are invalid.
///
/// # Examples
/// ```ignore
/// let pixels = decode_vp8l_image_data(&mut br, width, height, true)?;
/// ```
fn decode_vp8l_image_data(
    br: &mut LsbBitReader<'_>,
    width: u32,
    height: u32,
    allow_meta: bool,
) -> CoreResult<Vec<u32>> {
    let use_cache = br.read_bits(1)?;
    let (cache_bits, mut color_cache) = if use_cache == 1 {
        let bits = br.read_bits(4)?;
        if !(1..=11).contains(&bits) {
            return Err(webp_err("invalid VP8L color_cache_bits"));
        }
        (bits, vec![0u32; 1usize << bits])
    } else {
        (0, Vec::new())
    };
    let cache_size = color_cache.len();

    let (meta_bits, meta_w, meta_img, num_groups) = if allow_meta && br.read_bits(1)? == 1 {
        let huff_bits = br.read_bits(3)? + 2;
        let mw = sub_sample_size(width, huff_bits);
        let mh = sub_sample_size(height, huff_bits);
        let mdata = decode_vp8l_image_data(br, mw, mh, false)?;
        let max_group = mdata
            .iter()
            .map(|&px| ((px >> 8) & 0xFFFF) as usize)
            .max()
            .unwrap_or(0);
        (huff_bits, mw, Some(mdata), max_group + 1)
    } else {
        (0, 0, None, 1)
    };

    let mut groups = Vec::with_capacity(num_groups);
    for _ in 0..num_groups {
        let green = read_prefix_code(br, 256 + 24 + cache_size)?;
        let red = read_prefix_code(br, 256)?;
        let blue = read_prefix_code(br, 256)?;
        let alpha = read_prefix_code(br, 256)?;
        let distance = read_prefix_code(br, 40)?;
        groups.push(PrefixGroup {
            green,
            red,
            blue,
            alpha,
            distance,
        });
    }

    let total = (width as usize)
        .checked_mul(height as usize)
        .ok_or_else(|| webp_err("VP8L pixel count overflow"))?;
    let mut pixels = vec![0u32; total];
    let mut idx = 0usize;

    while idx < total {
        let group_idx = if let Some(ref mimg) = meta_img {
            let x = (idx as u32) % width;
            let y = (idx as u32) / width;
            let mi = ((y >> meta_bits) * meta_w + (x >> meta_bits)) as usize;
            ((mimg[mi] >> 8) & 0xFFFF) as usize
        } else {
            0
        };
        let group = groups
            .get(group_idx)
            .ok_or_else(|| webp_err("meta-prefix group index out of bounds"))?;

        let sym = usize::from(group.green.decode(br)?);
        if sym < 256 {
            let r = u32::from(group.red.decode(br)?);
            let b = u32::from(group.blue.decode(br)?);
            let a = u32::from(group.alpha.decode(br)?);
            let argb = (a << 24) | (r << 16) | ((sym as u32) << 8) | b;
            pixels[idx] = argb;
            if cache_bits > 0 {
                let hash = ((0x1E35_A7BD_u32.wrapping_mul(argb)) >> (32 - cache_bits)) as usize;
                color_cache[hash] = argb;
            }
            idx += 1;
        } else if sym < 256 + 24 {
            let length = decode_prefix_value(br, (sym - 256) as u32)? as usize;
            let dist_sym = u32::from(group.distance.decode(br)?);
            let dist_code = decode_prefix_value(br, dist_sym)?;
            let dist = map_distance(dist_code, width);
            if dist == 0 || dist > idx || idx + length > total {
                return Err(webp_err("invalid LZ77 backward reference in VP8L"));
            }
            for _ in 0..length {
                let argb = pixels[idx - dist];
                pixels[idx] = argb;
                if cache_bits > 0 {
                    let hash = ((0x1E35_A7BD_u32.wrapping_mul(argb)) >> (32 - cache_bits)) as usize;
                    color_cache[hash] = argb;
                }
                idx += 1;
            }
        } else {
            let cache_idx = sym - (256 + 24);
            let argb = *color_cache
                .get(cache_idx)
                .ok_or_else(|| webp_err("color cache index out of bounds"))?;
            pixels[idx] = argb;
            if cache_bits > 0 {
                let hash = ((0x1E35_A7BD_u32.wrapping_mul(argb)) >> (32 - cache_bits)) as usize;
                color_cache[hash] = argb;
            }
            idx += 1;
        }
    }

    Ok(pixels)
}

/// Decodes a `VP8L` LZ77 length or distance prefix code symbol plus its extra bits.
///
/// # Arguments
/// * `br` - Active `VP8L` bit reader.
/// * `prefix_code` - Prefix symbol index (`0..40`).
///
/// # Returns
/// * `CoreResult<u32>` - Decoded positive value (`>= 1`).
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if reading extra bits hits EOF.
///
/// # Examples
/// ```ignore
/// let len = decode_prefix_value(&mut br, 4)?;
/// ```
fn decode_prefix_value(br: &mut LsbBitReader<'_>, prefix_code: u32) -> CoreResult<u32> {
    if prefix_code < 4 {
        return Ok(prefix_code + 1);
    }
    let extra_bits = ((prefix_code - 2) >> 1) as u8;
    let offset = (2 + (prefix_code & 1)) << extra_bits;
    let extra = br.read_bits(extra_bits)?;
    Ok(offset + extra + 1)
}

/// Converts a `VP8L` 2D distance code into a 1D scanline pixel offset.
///
/// # Arguments
/// * `dist_code` - Positive distance code from [`decode_prefix_value`].
/// * `width` - Active image scanline width.
///
/// # Returns
/// * `usize` - Positive backward pixel distance (`>= 1`).
///
/// # Errors / Exceptions
/// * None. Clamps negative/zero 2D offsets to `1` per RFC 9649 Section 3.4.2.
///
/// # Examples
/// ```ignore
/// assert_eq!(map_distance(2, 100), 1);
/// ```
fn map_distance(dist_code: u32, width: u32) -> usize {
    if dist_code > 120 {
        return (dist_code - 120) as usize;
    }
    let (xi, yi) = DISTANCE_MAP[(dist_code - 1) as usize];
    let d = xi + yi * (width as i32);
    d.max(1) as usize
}

/// Computes `ceil(size / 2^bits)` for `VP8L` sub-sampled transform images.
///
/// # Arguments
/// * `size` - Dimension in pixels.
/// * `bits` - Sub-sampling power-of-two shift.
///
/// # Returns
/// * `u32` - Sub-sampled dimension.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// assert_eq!(sub_sample_size(17, 2), 5);
/// ```
fn sub_sample_size(size: u32, bits: u32) -> u32 {
    (size + (1u32 << bits) - 1) >> bits
}

/// Adds two packed ARGB pixels channel-wise modulo 256.
///
/// # Arguments
/// * `a` - First packed ARGB pixel.
/// * `b` - Second packed ARGB pixel.
///
/// # Returns
/// * `u32` - Per-channel wrapping sum.
///
/// # Errors / Exceptions
/// * None. Infallible bit math.
///
/// # Examples
/// ```ignore
/// assert_eq!(add_argb(0x01020304, 0x01010101), 0x02030405);
/// ```
fn add_argb(a: u32, b: u32) -> u32 {
    let aa = (((a >> 24) + (b >> 24)) & 0xFF) << 24;
    let rr = ((((a >> 16) & 0xFF) + ((b >> 16) & 0xFF)) & 0xFF) << 16;
    let gg = ((((a >> 8) & 0xFF) + ((b >> 8) & 0xFF)) & 0xFF) << 8;
    let bb = ((a & 0xFF) + (b & 0xFF)) & 0xFF;
    aa | rr | gg | bb
}

/// Applies the inverse `VP8L` Predictor transform (modes `0..=13`) in place.
///
/// # Arguments
/// * `pixels` - Residual ARGB image modified in place.
/// * `width` - Image width.
/// * `height` - Image height.
/// * `size_bits` - Predictor tile shift.
/// * `block_w` - Width of the predictor mode image.
/// * `pred_data` - Predictor tile ARGB values (green channel holds mode `0..=13`).
///
/// # Returns
/// * `()` - Restores original pixels in place.
///
/// # Errors / Exceptions
/// * None. Unknown modes safely default to mode `0`.
///
/// # Examples
/// ```ignore
/// apply_inverse_predictor(&mut pixels, w, h, size_bits, block_w, &pred_data);
/// ```
fn apply_inverse_predictor(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    size_bits: u32,
    block_w: u32,
    pred_data: &[u32],
) {
    let w = width as usize;
    let h = height as usize;
    if w == 0 || h == 0 {
        return;
    }
    // (0, 0) predictor is opaque black 0xFF000000
    pixels[0] = add_argb(pixels[0], 0xFF00_0000);
    // Top row uses left pixel
    for x in 1..w {
        pixels[x] = add_argb(pixels[x], pixels[x - 1]);
    }
    for y in 1..h {
        // First column uses top pixel
        let row = y * w;
        pixels[row] = add_argb(pixels[row], pixels[row - w]);
        for x in 1..w {
            let block_idx =
                (((y as u32) >> size_bits) * block_w + ((x as u32) >> size_bits)) as usize;
            let mode = (pred_data.get(block_idx).copied().unwrap_or(0) >> 8) & 0xFF;
            let l = pixels[row + x - 1];
            let t = pixels[row - w + x];
            let tl = pixels[row - w + x - 1];
            let tr = if x + 1 < w {
                pixels[row - w + x + 1]
            } else {
                pixels[row]
            };
            let pred = match mode {
                0 => 0xFF00_0000,
                1 => l,
                2 => t,
                3 => tr,
                4 => tl,
                5 => avg2(avg2(l, tr), t),
                6 => avg2(l, tl),
                7 => avg2(l, t),
                8 => avg2(tl, t),
                9 => avg2(t, tr),
                10 => avg2(avg2(l, tl), avg2(t, tr)),
                11 => select_predictor(l, t, tl),
                12 => clamp_add_sub_full(l, t, tl),
                13 => clamp_add_sub_half(avg2(l, t), tl),
                _ => 0xFF00_0000,
            };
            pixels[row + x] = add_argb(pixels[row + x], pred);
        }
    }
}

/// Computes the per-channel floor average `(a + b) / 2` of two ARGB pixels.
///
/// # Arguments
/// * `a` - First packed ARGB pixel.
/// * `b` - Second packed ARGB pixel.
///
/// # Returns
/// * `u32` - Per-channel average pixel.
///
/// # Errors / Exceptions
/// * None. Infallible bit math.
///
/// # Examples
/// ```ignore
/// assert_eq!(avg2(0xFF000000, 0xFF000002), 0xFF000001);
/// ```
fn avg2(a: u32, b: u32) -> u32 {
    (((a ^ b) & 0xFEFE_FEFE) >> 1) + (a & b)
}

/// Computes `VP8L` mode-11 Select predictor between `l`, `t`, and `tl`.
///
/// # Arguments
/// * `l` - Left pixel.
/// * `t` - Top pixel.
/// * `tl` - Top-left pixel.
///
/// # Returns
/// * `u32` - Chosen neighbor pixel (`l` or `t`).
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// let p = select_predictor(l, t, tl);
/// ```
fn select_predictor(l: u32, t: u32, tl: u32) -> u32 {
    let mut pa = 0i32;
    let mut pb = 0i32;
    for shift in [0, 8, 16, 24] {
        let cl = ((l >> shift) & 0xFF) as i32;
        let ct = ((t >> shift) & 0xFF) as i32;
        let ctl = ((tl >> shift) & 0xFF) as i32;
        let p = cl + ct - ctl;
        pa += (p - cl).abs();
        pb += (p - ct).abs();
    }
    if pa <= pb { l } else { t }
}

/// Computes `VP8L` mode-12 `ClampAddSubtractFull(a, b, c) = clamp(a + b - c, 0, 255)` per channel.
///
/// # Arguments
/// * `a` - First pixel.
/// * `b` - Second pixel.
/// * `c` - Subtracted pixel.
///
/// # Returns
/// * `u32` - Clamped ARGB result.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// let p = clamp_add_sub_full(l, t, tl);
/// ```
fn clamp_add_sub_full(a: u32, b: u32, c: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0, 8, 16, 24] {
        let va = ((a >> shift) & 0xFF) as i32;
        let vb = ((b >> shift) & 0xFF) as i32;
        let vc = ((c >> shift) & 0xFF) as i32;
        let res = (va + vb - vc).clamp(0, 255) as u32;
        out |= res << shift;
    }
    out
}

/// Computes `VP8L` mode-13 `ClampAddSubtractHalf(a, b) = clamp(a + (a - b) / 2, 0, 255)` per channel.
///
/// # Arguments
/// * `a` - Average pixel.
/// * `b` - Top-left pixel.
///
/// # Returns
/// * `u32` - Clamped ARGB result.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// let p = clamp_add_sub_half(avg, tl);
/// ```
fn clamp_add_sub_half(a: u32, b: u32) -> u32 {
    let mut out = 0u32;
    for shift in [0, 8, 16, 24] {
        let va = ((a >> shift) & 0xFF) as i32;
        let vb = ((b >> shift) & 0xFF) as i32;
        let res = (va + (va - vb) / 2).clamp(0, 255) as u32;
        out |= res << shift;
    }
    out
}

/// Applies the inverse `VP8L` Color transform (cross-channel decorrelation) in place.
///
/// # Arguments
/// * `pixels` - Transformed ARGB buffer updated in place.
/// * `width` - Image width.
/// * `height` - Image height.
/// * `size_bits` - Color transform block shift.
/// * `block_w` - Width of the color transform element grid.
/// * `color_data` - Packed `ColorTransformElement` pixels (`b=green_to_red`, `g=green_to_blue`, `r=red_to_blue`).
///
/// # Returns
/// * `()` - Restores original RGB channels in place.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// apply_inverse_color(&mut pixels, w, h, size_bits, block_w, &color_data);
/// ```
fn apply_inverse_color(
    pixels: &mut [u32],
    width: u32,
    height: u32,
    size_bits: u32,
    block_w: u32,
    color_data: &[u32],
) {
    let w = width as usize;
    let h = height as usize;
    for y in 0..h {
        for x in 0..w {
            let bidx = (((y as u32) >> size_bits) * block_w + ((x as u32) >> size_bits)) as usize;
            let cte = color_data.get(bidx).copied().unwrap_or(0);
            let green_to_red = (cte & 0xFF) as u8 as i8 as i32;
            let green_to_blue = ((cte >> 8) & 0xFF) as u8 as i8 as i32;
            let red_to_blue = ((cte >> 16) & 0xFF) as u8 as i8 as i32;

            let px = pixels[y * w + x];
            let a = px & 0xFF00_0000;
            let g_u8 = ((px >> 8) & 0xFF) as u8;
            let g_signed = g_u8 as i8 as i32;
            let mut r = ((px >> 16) & 0xFF) as i32;
            let mut b = (px & 0xFF) as i32;

            r = (r + ((green_to_red * g_signed) >> 5)) & 0xFF;
            b = (b + ((green_to_blue * g_signed) >> 5)) & 0xFF;
            let r_signed = (r as u8) as i8 as i32;
            b = (b + ((red_to_blue * r_signed) >> 5)) & 0xFF;

            pixels[y * w + x] = a | ((r as u32) << 16) | (u32::from(g_u8) << 8) | (b as u32);
        }
    }
}

/// Applies the inverse `VP8L` `ColorIndexing` (palette + pixel unpacking) transform.
///
/// # Arguments
/// * `packed` - Palette-indexed ARGB buffer.
/// * `packed_w` - Width of `packed` buffer.
/// * `orig_w` - Unpacked target width.
/// * `height` - Image height.
/// * `width_bits` - Packing shift (`0`, `1`, `2`, or `3`).
/// * `palette` - Decoded ARGB color table.
///
/// # Returns
/// * `Vec<u32>` - Unpacked full-width ARGB pixel buffer.
///
/// # Errors / Exceptions
/// * None. Out-of-range palette indices map to transparent black `0x00000000` per RFC 9649.
///
/// # Examples
/// ```ignore
/// let unpacked = apply_inverse_color_indexing(&pixels, pw, orig_w, h, width_bits, &palette);
/// ```
fn apply_inverse_color_indexing(
    packed: &[u32],
    packed_w: u32,
    orig_w: u32,
    height: u32,
    width_bits: u32,
    palette: &[u32],
) -> Vec<u32> {
    let mut out = vec![0u32; (orig_w as usize) * (height as usize)];
    let bits_per_pixel = 8u32 >> width_bits;
    let mask = (1u32 << bits_per_pixel) - 1;
    let pixels_per_byte = 1u32 << width_bits;

    for y in 0..height {
        for x in 0..orig_w {
            let src_x = x >> width_bits;
            let green = (packed[(y * packed_w + src_x) as usize] >> 8) & 0xFF;
            let idx = if width_bits == 0 {
                green as usize
            } else {
                let shift = (x & (pixels_per_byte - 1)) * bits_per_pixel;
                ((green >> shift) & mask) as usize
            };
            out[(y * orig_w + x) as usize] = palette.get(idx).copied().unwrap_or(0);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::super::LsbBitReader;
    use super::*;

    #[test]
    fn two_symbol_simple_code_assigns_zero_to_the_smaller_symbol() {
        let bytes = [0x2F, 0x10, 0x00];
        let mut br = LsbBitReader::new(&bytes);
        let tree = read_prefix_code(&mut br, 280).expect("prefix");
        assert_eq!(tree.decode(&mut br).expect("symbol"), 2);
    }
}
