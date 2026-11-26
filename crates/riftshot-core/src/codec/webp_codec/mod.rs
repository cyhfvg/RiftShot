//! Pure-Rust RIFF/WebP Lossless (`VP8L`, RFC 9649) encoder and decoder.

mod decode;
mod encode;

pub(super) use decode::decode_webp;
pub(super) use encode::encode_webp_lossless;

use crate::error::{CoreError, CoreResult};

const CODE_LENGTH_ORDER: [usize; 19] = [
    17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15,
];

/// Standard 2D spatial distance lookup table (`(xi, yi)`) for `VP8L` distance codes `1..=120`.
const DISTANCE_MAP: [(i32, i32); 120] = [
    (0, 1),
    (1, 0),
    (1, 1),
    (-1, 1),
    (0, 2),
    (2, 0),
    (1, 2),
    (-1, 2),
    (2, 1),
    (-2, 1),
    (2, 2),
    (-2, 2),
    (0, 3),
    (3, 0),
    (1, 3),
    (-1, 3),
    (3, 1),
    (-3, 1),
    (2, 3),
    (-2, 3),
    (3, 2),
    (-3, 2),
    (0, 4),
    (4, 0),
    (1, 4),
    (-1, 4),
    (4, 1),
    (-4, 1),
    (3, 3),
    (-3, 3),
    (2, 4),
    (-2, 4),
    (4, 2),
    (-4, 2),
    (0, 5),
    (3, 4),
    (-3, 4),
    (4, 3),
    (-4, 3),
    (5, 0),
    (1, 5),
    (-1, 5),
    (5, 1),
    (-5, 1),
    (2, 5),
    (-2, 5),
    (5, 2),
    (-5, 2),
    (4, 4),
    (-4, 4),
    (3, 5),
    (-3, 5),
    (5, 3),
    (-5, 3),
    (0, 6),
    (6, 0),
    (1, 6),
    (-1, 6),
    (6, 1),
    (-6, 1),
    (2, 6),
    (-2, 6),
    (6, 2),
    (-6, 2),
    (4, 5),
    (-4, 5),
    (5, 4),
    (-5, 4),
    (3, 6),
    (-3, 6),
    (6, 3),
    (-6, 3),
    (0, 7),
    (7, 0),
    (1, 7),
    (-1, 7),
    (5, 5),
    (-5, 5),
    (7, 1),
    (-7, 1),
    (4, 6),
    (-4, 6),
    (6, 4),
    (-6, 4),
    (2, 7),
    (-2, 7),
    (7, 2),
    (-7, 2),
    (3, 7),
    (-3, 7),
    (7, 3),
    (-7, 3),
    (5, 6),
    (-5, 6),
    (6, 5),
    (-6, 5),
    (8, 0),
    (4, 7),
    (-4, 7),
    (7, 4),
    (-7, 4),
    (8, 1),
    (8, 2),
    (6, 6),
    (-6, 6),
    (8, 3),
    (5, 7),
    (-5, 7),
    (7, 5),
    (-7, 5),
    (8, 4),
    (6, 7),
    (-6, 7),
    (7, 6),
    (-7, 6),
    (8, 5),
    (7, 7),
    (-7, 7),
    (8, 6),
    (8, 7),
];

/// Decoded `VP8L` inverse transform descriptor.
enum Vp8lTransform {
    SubtractGreen,
    Predictor {
        size_bits: u32,
        block_w: u32,
        data: Vec<u32>,
    },
    Color {
        size_bits: u32,
        block_w: u32,
        data: Vec<u32>,
    },
    ColorIndexing {
        palette: Vec<u32>,
        width_bits: u32,
        orig_width: u32,
    },
}

/// LSB-first bitstream writer for `VP8L`.
struct LsbBitWriter<'a> {
    out: &'a mut Vec<u8>,
    bit_buf: u64,
    bit_count: u8,
}

impl<'a> LsbBitWriter<'a> {
    /// Creates an LSB-first bit writer backed by `out`.
    ///
    /// # Arguments
    /// * `out` - Destination byte buffer.
    ///
    /// # Returns
    /// * [`LsbBitWriter`] - Initialized writer.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```ignore
    /// let mut w = LsbBitWriter::new(&mut buf);
    /// ```
    fn new(out: &'a mut Vec<u8>) -> Self {
        Self {
            out,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    /// Appends `num_bits` from the low bits of `val` into the LSB-first bitstream.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit writer.
    /// * `val` - Bit value to append.
    /// * `num_bits` - Number of bits (`0..=32`).
    ///
    /// # Returns
    /// * `()` - Emits complete bytes to `out`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible append.
    ///
    /// # Examples
    /// ```ignore
    /// w.write_bits(0b101, 3);
    /// ```
    fn write_bits(&mut self, val: u32, num_bits: u8) {
        if num_bits == 0 {
            return;
        }
        let mask = if num_bits >= 32 {
            u64::from(u32::MAX)
        } else {
            (1u64 << num_bits) - 1
        };
        self.bit_buf |= (u64::from(val) & mask) << self.bit_count;
        self.bit_count += num_bits;
        while self.bit_count >= 8 {
            self.out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf >>= 8;
            self.bit_count -= 8;
        }
    }

    /// Flushes any remaining partial byte padded with trailing zero bits.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit writer.
    ///
    /// # Returns
    /// * `()` - Writes the trailing byte if `bit_count > 0`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible flush.
    ///
    /// # Examples
    /// ```ignore
    /// w.flush();
    /// ```
    fn flush(&mut self) {
        if self.bit_count > 0 {
            self.out.push((self.bit_buf & 0xFF) as u8);
            self.bit_buf = 0;
            self.bit_count = 0;
        }
    }
}

/// LSB-first bitstream reader for `VP8L`.
struct LsbBitReader<'a> {
    data: &'a [u8],
    byte_pos: usize,
    bit_buf: u64,
    bit_count: u8,
}

impl<'a> LsbBitReader<'a> {
    /// Creates an LSB-first bit reader over `data`.
    ///
    /// # Arguments
    /// * `data` - Input bitstream slice.
    ///
    /// # Returns
    /// * [`LsbBitReader`] - Initialized reader.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```ignore
    /// let mut br = LsbBitReader::new(payload);
    /// ```
    fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            byte_pos: 0,
            bit_buf: 0,
            bit_count: 0,
        }
    }

    /// Reads `num_bits` (`0..=24`) from the LSB-first bitstream.
    ///
    /// # Arguments
    /// * `&mut self` - Active bit reader.
    /// * `num_bits` - Number of bits to consume.
    ///
    /// # Returns
    /// * `CoreResult<u32>` - Unsigned value read from the stream.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::CodecError`] if the stream ends before `num_bits` are available.
    ///
    /// # Examples
    /// ```ignore
    /// let w_minus_1 = br.read_bits(14)?;
    /// ```
    fn read_bits(&mut self, num_bits: u8) -> CoreResult<u32> {
        if num_bits == 0 {
            return Ok(0);
        }
        while self.bit_count < num_bits {
            if self.byte_pos >= self.data.len() {
                return Err(webp_err("unexpected end of VP8L bitstream"));
            }
            self.bit_buf |= u64::from(self.data[self.byte_pos]) << self.bit_count;
            self.byte_pos += 1;
            self.bit_count += 8;
        }
        let mask = (1u64 << num_bits) - 1;
        let val = (self.bit_buf & mask) as u32;
        self.bit_buf >>= num_bits;
        self.bit_count -= num_bits;
        Ok(val)
    }
}

/// Constructs a [`CoreError::CodecError`] tagged for `"webp"`.
///
/// # Arguments
/// * `detail` - Error description message.
///
/// # Returns
/// * [`CoreError`] - Formatted WebP codec error.
///
/// # Errors / Exceptions
/// * None. Helper constructor.
///
/// # Examples
/// ```ignore
/// return Err(webp_err("invalid VP8L chunk"));
/// ```
fn webp_err(detail: &str) -> CoreError {
    CoreError::CodecError {
        format: "webp",
        detail: detail.to_string(),
    }
}
