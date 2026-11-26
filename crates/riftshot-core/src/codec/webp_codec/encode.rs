//! Lossless RIFF `WEBP` (`VP8L`) encoder with `SubtractGreen`, LZ77 RLE, and canonical Huffman codes.

use std::cmp::Reverse;
use std::collections::BinaryHeap;

use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

use super::{CODE_LENGTH_ORDER, LsbBitWriter, webp_err};

/// Encodes an [`RgbaImage`] into a lossless RIFF `WEBP` (`VP8L`) byte vector.
///
/// Uses the `SubtractGreen` transform, horizontal run-length LZ77 backward references, and
/// canonical length-limited Huffman prefix codes for compact, standards-compliant lossless output.
///
/// # Arguments
/// * `image` - Source RGBA8 image buffer (`width <= 16384`, `height <= 16384`).
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Complete RIFF/WEBP file bytes.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if image width or height exceeds the `VP8L` 14-bit limit (`16384`).
///
/// # Examples
/// ```ignore
/// let webp = encode_webp_lossless(&image)?;
/// ```
pub(in crate::codec) fn encode_webp_lossless(image: &RgbaImage) -> CoreResult<Vec<u8>> {
    let width = image.width();
    let height = image.height();
    if width == 0 || height == 0 || width > 16_384 || height > 16_384 {
        return Err(webp_err(
            "webp lossless dimensions must be in 1..=16384 pixels",
        ));
    }

    let raw = image.as_bytes();
    let pixel_count = (width as usize) * (height as usize);
    let mut argb = Vec::with_capacity(pixel_count);
    let mut alpha_used = false;
    for px in raw.chunks_exact(4) {
        let (r, g, b, a) = (px[0], px[1], px[2], px[3]);
        if a < 255 {
            alpha_used = true;
        }
        // Apply SubtractGreen transform: r' = r - g, b' = b - g (mod 256).
        let r_sub = r.wrapping_sub(g);
        let b_sub = b.wrapping_sub(g);
        let packed = (u32::from(a) << 24)
            | (u32::from(r_sub) << 16)
            | (u32::from(g) << 8)
            | u32::from(b_sub);
        argb.push(packed);
    }

    // Build token stream: literals or LZ77 horizontal repeat (dist=1 -> dist_code=2 -> sym=1).
    let mut tokens: Vec<EncodeToken> = Vec::with_capacity(pixel_count);
    let mut g_freq = [0u32; 280];
    let mut r_freq = [0u32; 256];
    let mut b_freq = [0u32; 256];
    let mut a_freq = [0u32; 256];
    let mut d_freq = [0u32; 40];

    let mut i = 0usize;
    while i < pixel_count {
        let cur = argb[i];
        if i > 0 && argb[i - 1] == cur {
            let max_run = (pixel_count - i).min(4096);
            let mut run = 1usize;
            while run < max_run && argb[i + run] == cur {
                run += 1;
            }
            if run >= 2 {
                let (len_sym, extra_bits, extra_val) = encode_prefix_value(run as u32);
                let green_sym = 256 + usize::from(len_sym);
                g_freq[green_sym] += 1;
                // Distance code 2 = DISTANCE_MAP[1] = (1, 0) => offset 1, prefix sym = 1, 0 extra bits.
                d_freq[1] += 1;
                tokens.push(EncodeToken::Repeat {
                    green_sym: green_sym as u16,
                    extra_bits,
                    extra_val,
                });
                i += run;
                continue;
            }
        }
        let a = ((cur >> 24) & 0xFF) as u8;
        let r = ((cur >> 16) & 0xFF) as u8;
        let g = ((cur >> 8) & 0xFF) as u8;
        let b = (cur & 0xFF) as u8;
        g_freq[usize::from(g)] += 1;
        r_freq[usize::from(r)] += 1;
        b_freq[usize::from(b)] += 1;
        a_freq[usize::from(a)] += 1;
        tokens.push(EncodeToken::Literal { r, g, b, a });
        i += 1;
    }

    let g_code = build_canonical_code(&g_freq, 15);
    let r_code = build_canonical_code(&r_freq, 15);
    let b_code = build_canonical_code(&b_freq, 15);
    let a_code = build_canonical_code(&a_freq, 15);
    let d_code = build_canonical_code(&d_freq, 15);

    let mut vp8l = Vec::with_capacity(pixel_count / 2 + 128);
    // VP8L signature byte
    vp8l.push(0x2F);
    let mut bw = LsbBitWriter::new(&mut vp8l);
    bw.write_bits(width - 1, 14);
    bw.write_bits(height - 1, 14);
    bw.write_bits(u32::from(alpha_used), 1);
    bw.write_bits(0, 3); // version = 0

    // Transform chain: 1 transform (SubtractGreen = type 2), then 0 to end transforms.
    bw.write_bits(1, 1);
    bw.write_bits(2, 2);
    bw.write_bits(0, 1);

    // Color cache: disabled (0)
    bw.write_bits(0, 1);
    // Meta-prefix codes: disabled (0)
    bw.write_bits(0, 1);

    // Write 5 prefix code trees
    write_prefix_code(&mut bw, &g_code);
    write_prefix_code(&mut bw, &r_code);
    write_prefix_code(&mut bw, &b_code);
    write_prefix_code(&mut bw, &a_code);
    write_prefix_code(&mut bw, &d_code);

    // Write pixel & LZ77 token stream
    for tok in &tokens {
        match *tok {
            EncodeToken::Literal { r, g, b, a } => {
                g_code.write_symbol(&mut bw, usize::from(g));
                r_code.write_symbol(&mut bw, usize::from(r));
                b_code.write_symbol(&mut bw, usize::from(b));
                a_code.write_symbol(&mut bw, usize::from(a));
            }
            EncodeToken::Repeat {
                green_sym,
                extra_bits,
                extra_val,
            } => {
                g_code.write_symbol(&mut bw, usize::from(green_sym));
                if extra_bits > 0 {
                    bw.write_bits(extra_val, extra_bits);
                }
                d_code.write_symbol(&mut bw, 1);
            }
        }
    }
    bw.flush();

    // Wrap inside RIFF WEBP container
    let chunk_size = u32::try_from(vp8l.len()).map_err(|_| webp_err("vp8l chunk exceeds 4 GiB"))?;
    let pad = vp8l.len() & 1;
    let riff_size = chunk_size
        .checked_add(12 + pad as u32)
        .ok_or_else(|| webp_err("riff container size overflow"))?;

    let mut out = Vec::with_capacity(20 + vp8l.len() + pad);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WEBP");
    out.extend_from_slice(b"VP8L");
    out.extend_from_slice(&chunk_size.to_le_bytes());
    out.extend_from_slice(&vp8l);
    if pad == 1 {
        out.push(0);
    }
    Ok(out)
}

/// Token emitted during lossless `VP8L` encoding.
#[derive(Debug, Clone, Copy)]
enum EncodeToken {
    Literal {
        r: u8,
        g: u8,
        b: u8,
        a: u8,
    },
    Repeat {
        green_sym: u16,
        extra_bits: u8,
        extra_val: u32,
    },
}

/// Canonical prefix code table used by the `VP8L` encoder.
struct CanonicalCode {
    lengths: Vec<u8>,
    /// Bit-reversed canonical codewords ready for direct LSB-first writing.
    rev_codes: Vec<u32>,
    active_symbols: Vec<usize>,
}

impl CanonicalCode {
    /// Writes a symbol's prefix codeword to `bw` (no-op if it is the sole active symbol).
    ///
    /// # Arguments
    /// * `&self` - Canonical code table.
    /// * `bw` - Destination LSB-first bit writer.
    /// * `sym` - Symbol index to emit.
    ///
    /// # Returns
    /// * `()` - Emits the codeword bits.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible for symbols present in the frequency histogram.
    ///
    /// # Examples
    /// ```ignore
    /// code.write_symbol(&mut bw, 42);
    /// ```
    fn write_symbol(&self, bw: &mut LsbBitWriter<'_>, sym: usize) {
        let len = self.lengths[sym];
        if len > 0 {
            bw.write_bits(self.rev_codes[sym], len);
        }
    }
}

/// Builds a length-limited (`<= max_bits`) canonical `VP8L` prefix code from symbol frequencies.
///
/// # Arguments
/// * `freqs` - Frequency count per symbol.
/// * `max_bits` - Maximum allowed code length (`15` for `VP8L`).
///
/// # Returns
/// * [`CanonicalCode`] - Canonical code lengths and bit-reversed LSB codewords.
///
/// # Errors / Exceptions
/// * None. Guaranteed to satisfy Kraft's inequality and `length <= max_bits`.
///
/// # Examples
/// ```ignore
/// let code = build_canonical_code(&freqs, 15);
/// ```
fn build_canonical_code(freqs: &[u32], max_bits: u8) -> CanonicalCode {
    let active: Vec<usize> = freqs
        .iter()
        .enumerate()
        .filter_map(|(i, &f)| (f > 0).then_some(i))
        .collect();

    let mut lengths = vec![0u8; freqs.len()];
    if active.is_empty() {
        return CanonicalCode {
            lengths,
            rev_codes: vec![0; freqs.len()],
            active_symbols: vec![0],
        };
    }
    if active.len() == 1 {
        return CanonicalCode {
            lengths,
            rev_codes: vec![0; freqs.len()],
            active_symbols: active,
        };
    }
    if active.len() == 2 {
        lengths[active[0]] = 1;
        lengths[active[1]] = 1;
        let mut rev_codes = vec![0u32; freqs.len()];
        rev_codes[active[0]] = 0;
        rev_codes[active[1]] = 1;
        return CanonicalCode {
            lengths,
            rev_codes,
            active_symbols: active,
        };
    }

    /// Huffman tree node used during canonical code-length construction.
    #[derive(Clone, Copy)]
    struct HuffNode {
        symbol: Option<usize>,
        children: Option<(usize, usize)>,
    }

    // Build Huffman tree via min-heap
    let mut nodes: Vec<HuffNode> = Vec::new();
    let mut heap: BinaryHeap<Reverse<(u64, usize)>> = BinaryHeap::new();
    for &sym in &active {
        let id = nodes.len();
        nodes.push(HuffNode {
            symbol: Some(sym),
            children: None,
        });
        heap.push(Reverse((u64::from(freqs[sym]), id)));
    }
    while heap.len() > 1 {
        let Some(Reverse((w1, i1))) = heap.pop() else {
            break;
        };
        let Some(Reverse((w2, i2))) = heap.pop() else {
            break;
        };
        let id = nodes.len();
        nodes.push(HuffNode {
            symbol: None,
            children: Some((i1, i2)),
        });
        heap.push(Reverse((w1 + w2, id)));
    }

    if let Some(Reverse((_, root))) = heap.pop() {
        let mut stack = vec![(root, 0u8)];
        while let Some((node_id, depth)) = stack.pop() {
            let node = nodes[node_id];
            if let Some(sym) = node.symbol {
                lengths[sym] = depth.max(1);
            } else if let Some((l, r)) = node.children {
                stack.push((l, depth.saturating_add(1)));
                stack.push((r, depth.saturating_add(1)));
            }
        }
    }

    // Clamp code lengths to max_bits while preserving Kraft equality (= 2^max_bits)
    limit_code_lengths(&mut lengths, &active, freqs, max_bits);
    let rev_codes = assign_canonical_rev_codes(&lengths, max_bits);

    CanonicalCode {
        lengths,
        rev_codes,
        active_symbols: active,
    }
}

/// Enforces `len <= max_bits` and exact Kraft sum `2^max_bits` on Huffman code lengths.
///
/// # Arguments
/// * `lengths` - Mutable code length table indexed by symbol.
/// * `active` - Indices of symbols with non-zero frequency.
/// * `freqs` - Original frequency histogram.
/// * `max_bits` - Maximum permitted codeword length.
///
/// # Returns
/// * `()` - Adjusts `lengths` in place when any symbol exceeds `max_bits`.
///
/// # Errors / Exceptions
/// * None. Always converges because alphabet size `<= 280 <= 2^15`.
///
/// # Examples
/// ```ignore
/// limit_code_lengths(&mut lengths, &active, freqs, 15);
/// ```
fn limit_code_lengths(lengths: &mut [u8], active: &[usize], freqs: &[u32], max_bits: u8) {
    let mut needs_clamp = false;
    for &sym in active {
        if lengths[sym] > max_bits {
            lengths[sym] = max_bits;
            needs_clamp = true;
        }
    }
    if !needs_clamp {
        return;
    }

    let target: i64 = 1i64 << max_bits;
    let kraft_sum =
        |lens: &[u8]| -> i64 { active.iter().map(|&s| 1i64 << (max_bits - lens[s])).sum() };

    // Sort active symbols by frequency ascending so we lengthen least-frequent symbols first
    let mut sorted = active.to_vec();
    sorted.sort_by_key(|&s| (freqs[s], s));

    // Reduce oversubscribed tree by incrementing lengths < max_bits
    while kraft_sum(lengths) > target {
        for &sym in &sorted {
            if lengths[sym] < max_bits {
                lengths[sym] += 1;
                if kraft_sum(lengths) <= target {
                    break;
                }
            }
        }
    }

    // Tighten undersubscribed tree by decrementing most-frequent symbol lengths when Kraft allows
    for &sym in sorted.iter().rev() {
        while lengths[sym] > 1 {
            let delta = 1i64 << (max_bits - lengths[sym]);
            if kraft_sum(lengths) + delta <= target {
                lengths[sym] -= 1;
            } else {
                break;
            }
        }
    }
}

/// Assigns bit-reversed canonical codewords from symbol code lengths.
///
/// # Arguments
/// * `lengths` - Code length per symbol (`0` means unused).
/// * `max_bits` - Maximum code length present.
///
/// # Returns
/// * `Vec<u32>` - Bit-reversed codewords aligned to LSB for `VP8L` writing.
///
/// # Errors / Exceptions
/// * None. Infallible canonical assignment.
///
/// # Examples
/// ```ignore
/// let rev = assign_canonical_rev_codes(&lengths, 15);
/// ```
fn assign_canonical_rev_codes(lengths: &[u8], max_bits: u8) -> Vec<u32> {
    let mut bl_count = [0u32; 16];
    for &len in lengths {
        if len > 0 && len <= max_bits {
            bl_count[usize::from(len)] += 1;
        }
    }
    let mut next_code = [0u32; 16];
    let mut code = 0u32;
    for bits in 1..=usize::from(max_bits) {
        code = (code + bl_count[bits - 1]) << 1;
        next_code[bits] = code;
    }

    let mut rev_codes = vec![0u32; lengths.len()];
    for (sym, &len) in lengths.iter().enumerate() {
        if len > 0 {
            let c = next_code[usize::from(len)];
            next_code[usize::from(len)] += 1;
            rev_codes[sym] = reverse_bits(c, len);
        }
    }
    rev_codes
}

/// Reverses the lowest `bit_len` bits of `val`.
///
/// # Arguments
/// * `val` - Bit pattern to reverse.
/// * `bit_len` - Number of low bits to reverse (`1..=16`).
///
/// # Returns
/// * `u32` - Bit-reversed value.
///
/// # Errors / Exceptions
/// * None. Infallible bit manipulation.
///
/// # Examples
/// ```ignore
/// assert_eq!(reverse_bits(0b110, 3), 0b011);
/// ```
fn reverse_bits(mut val: u32, bit_len: u8) -> u32 {
    let mut out = 0u32;
    for _ in 0..bit_len {
        out = (out << 1) | (val & 1);
        val >>= 1;
    }
    out
}

/// Serializes a [`CanonicalCode`] into the `VP8L` bitstream using simple or normal prefix coding.
///
/// # Arguments
/// * `bw` - Destination LSB-first bit writer.
/// * `code` - Canonical code to serialize.
///
/// # Returns
/// * `()` - Writes the prefix code header into `bw`.
///
/// # Errors / Exceptions
/// * None. Infallible serialization.
///
/// # Examples
/// ```ignore
/// write_prefix_code(&mut bw, &g_code);
/// ```
fn write_prefix_code(bw: &mut LsbBitWriter<'_>, code: &CanonicalCode) {
    // Simple code handles 1 or 2 symbols with values < 256
    if code.active_symbols.len() == 1 && code.active_symbols[0] < 256 {
        let s0 = code.active_symbols[0] as u32;
        bw.write_bits(1, 1); // simple_code = 1
        bw.write_bits(0, 1); // num_symbols - 1 = 0 (1 symbol)
        if s0 <= 1 {
            bw.write_bits(0, 1); // 1-bit symbol
            bw.write_bits(s0, 1);
        } else {
            bw.write_bits(1, 1); // 8-bit symbol
            bw.write_bits(s0, 8);
        }
        return;
    }
    if code.active_symbols.len() == 2
        && code.active_symbols[0] < 256
        && code.active_symbols[1] < 256
    {
        let s0 = code.active_symbols[0] as u32;
        let s1 = code.active_symbols[1] as u32;
        bw.write_bits(1, 1); // simple_code = 1
        bw.write_bits(1, 1); // num_symbols - 1 = 1 (2 symbols)
        if s0 <= 1 {
            bw.write_bits(0, 1);
            bw.write_bits(s0, 1);
        } else {
            bw.write_bits(1, 1);
            bw.write_bits(s0, 8);
        }
        bw.write_bits(s1, 8);
        return;
    }

    // Normal prefix code: run-length encode the full alphabet so the decoder stops at exact alphabet_size.
    bw.write_bits(0, 1); // simple_code = 0

    let mut rle_tokens: Vec<(usize, u8, u32)> = Vec::new();
    let mut cl_freqs = [0u32; 19];
    let mut i = 0usize;
    let lens = &code.lengths;
    let full_len = lens.len();

    while i < full_len {
        let cur = lens[i];
        if cur == 0 {
            let mut run = 1usize;
            while i + run < full_len && lens[i + run] == 0 && run < 138 {
                run += 1;
            }
            if run >= 11 {
                cl_freqs[18] += 1;
                rle_tokens.push((18, 7, (run - 11) as u32));
                i += run;
            } else if run >= 3 {
                cl_freqs[17] += 1;
                rle_tokens.push((17, 3, (run - 3) as u32));
                i += run;
            } else {
                cl_freqs[0] += 1;
                rle_tokens.push((0, 0, 0));
                i += 1;
            }
        } else {
            let sym = usize::from(cur);
            cl_freqs[sym] += 1;
            rle_tokens.push((sym, 0, 0));
            i += 1;
        }
    }

    // Build level-2 code-length Huffman code (max length 7 bits per VP8L spec)
    let mut cl_code = build_canonical_code(&cl_freqs, 7);
    if cl_code.active_symbols.len() == 1 {
        let only = cl_code.active_symbols[0];
        cl_code.lengths[only] = 1;
        cl_code.rev_codes[only] = 0;
    }

    let mut num_cl_codes = 19usize;
    while num_cl_codes > 4 && cl_code.lengths[CODE_LENGTH_ORDER[num_cl_codes - 1]] == 0 {
        num_cl_codes -= 1;
    }
    bw.write_bits((num_cl_codes - 4) as u32, 4);
    for &idx in &CODE_LENGTH_ORDER[..num_cl_codes] {
        bw.write_bits(u32::from(cl_code.lengths[idx]), 3);
    }

    // Full alphabet encoded directly (use_max_symbol = 0)
    bw.write_bits(0, 1);

    for &(sym, extra_bits, extra_val) in &rle_tokens {
        if cl_code.active_symbols.len() > 1 {
            cl_code.write_symbol(bw, sym);
        }
        if extra_bits > 0 {
            bw.write_bits(extra_val, extra_bits);
        }
    }
}

/// Encodes a positive LZ77 length (`1..=4096`) into `(prefix_symbol, extra_bits, extra_value)`.
///
/// # Arguments
/// * `value` - Positive length (`>= 1`).
///
/// # Returns
/// * `(u8, u8, u32)` - Prefix code index (`0..24`), extra bit count, and extra bit payload.
///
/// # Errors / Exceptions
/// * None. Infallible for values `1..=4096`.
///
/// # Examples
/// ```ignore
/// assert_eq!(encode_prefix_value(1), (0, 0, 0));
/// assert_eq!(encode_prefix_value(5), (4, 1, 0));
/// ```
fn encode_prefix_value(value: u32) -> (u8, u8, u32) {
    let v = value - 1;
    if v < 4 {
        return (v as u8, 0, 0);
    }
    let highest_bit = 31 - v.leading_zeros();
    let extra_bits = (highest_bit - 1) as u8;
    let second_bit = (v >> extra_bits) & 1;
    let prefix = (2 * highest_bit + second_bit) as u8;
    let extra_val = v & ((1u32 << extra_bits) - 1);
    (prefix, extra_bits, extra_val)
}
