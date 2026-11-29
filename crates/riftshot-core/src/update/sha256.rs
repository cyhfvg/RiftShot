//! Pure-Rust FIPS 180-4 SHA-256 digest calculation and `SHA256SUMS.txt` manifest verification.
//!
//! Ensures downloaded release archives are cryptographically verified against the published
//! `SHA256SUMS.txt` manifest with zero external `OpenSSL` or dynamic library dependencies.

use std::fmt::Write as _;

use crate::error::{CoreError, CoreResult};

/// Initial SHA-256 hash values (first 32 bits of fractional parts of square roots of first 8 primes).
const INITIAL_STATE: [u32; 8] = [
    0x6a09_e667,
    0xbb67_ae85,
    0x3c6e_f372,
    0xa54f_f53a,
    0x510e_527f,
    0x9b05_688c,
    0x1f83_d9ab,
    0x5be0_cd19,
];

/// SHA-256 round constants (first 32 bits of fractional parts of cube roots of first 64 primes).
const K: [u32; 64] = [
    0x428a_2f98,
    0x7137_4491,
    0xb5c0_fbcf,
    0xe9b5_dba5,
    0x3956_c25b,
    0x59f1_11f1,
    0x923f_82a4,
    0xab1c_5ed5,
    0xd807_aa98,
    0x1283_5b01,
    0x2431_85be,
    0x550c_7dc3,
    0x72be_5d74,
    0x80de_b1fe,
    0x9bdc_06a7,
    0xc19b_f174,
    0xe49b_69c1,
    0xefbe_4786,
    0x0fc1_9dc6,
    0x240c_a1cc,
    0x2de9_2c6f,
    0x4a74_84aa,
    0x5cb0_a9dc,
    0x76f9_88da,
    0x983e_5152,
    0xa831_c66d,
    0xb003_27c8,
    0xbf59_7fc7,
    0xc6e0_0bf3,
    0xd5a7_9147,
    0x06ca_6351,
    0x1429_2967,
    0x27b7_0a85,
    0x2e1b_2138,
    0x4d2c_6dfc,
    0x5338_0d13,
    0x650a_7354,
    0x766a_0abb,
    0x81c2_c92e,
    0x9272_2c85,
    0xa2bf_e8a1,
    0xa81a_664b,
    0xc24b_8b70,
    0xc76c_51a3,
    0xd192_e819,
    0xd699_0624,
    0xf40e_3585,
    0x106a_a070,
    0x19a4_c116,
    0x1e37_6c08,
    0x2748_774c,
    0x34b0_bcb5,
    0x391c_0cb3,
    0x4ed8_aa4a,
    0x5b9c_ca4f,
    0x682e_6ff3,
    0x748f_82ee,
    0x78a5_636f,
    0x84c8_7814,
    0x8cc7_0208,
    0x90be_fffa,
    0xa450_6ceb,
    0xbef9_a3f7,
    0xc671_78f2,
];

/// Incremental pure-Rust FIPS 180-4 SHA-256 hasher.
#[derive(Debug, Clone)]
pub struct Sha256 {
    state: [u32; 8],
    block: [u8; 64],
    block_len: usize,
    total_bytes: u64,
}

impl Default for Sha256 {
    /// Creates a fresh [`Sha256`] hasher initialized to the FIPS 180-4 IV.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Fresh SHA-256 streaming hasher.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::Sha256;
    ///
    /// let h = Sha256::default();
    /// assert_eq!(h.finalize_hex().len(), 64);
    /// ```
    fn default() -> Self {
        Self::new()
    }
}

impl Sha256 {
    /// Creates a new [`Sha256`] streaming hasher.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Initialized hasher.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::Sha256;
    ///
    /// let mut h = Sha256::new();
    /// h.update(b"abc");
    /// assert_eq!(
    ///     h.finalize_hex(),
    ///     "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    /// );
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            state: INITIAL_STATE,
            block: [0u8; 64],
            block_len: 0,
            total_bytes: 0,
        }
    }

    /// Feeds arbitrary bytes into the SHA-256 hash state.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable hasher state.
    /// * `data` - Input byte slice to absorb.
    ///
    /// # Returns
    /// * `()` - Updates internal message block and compression state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::Sha256;
    ///
    /// let mut h = Sha256::new();
    /// h.update(b"hello ");
    /// h.update(b"world");
    /// assert_eq!(h.finalize_hex().len(), 64);
    /// ```
    pub fn update(&mut self, mut data: &[u8]) {
        self.total_bytes = self.total_bytes.wrapping_add(data.len() as u64);

        if self.block_len > 0 {
            let take = (64 - self.block_len).min(data.len());
            self.block[self.block_len..self.block_len + take].copy_from_slice(&data[..take]);
            self.block_len += take;
            data = &data[take..];
            if self.block_len == 64 {
                let blk = self.block;
                self.compress(&blk);
                self.block_len = 0;
            }
        }

        while data.len() >= 64 {
            let mut blk = [0u8; 64];
            blk.copy_from_slice(&data[..64]);
            self.compress(&blk);
            data = &data[64..];
        }

        if !data.is_empty() {
            self.block[..data.len()].copy_from_slice(data);
            self.block_len = data.len();
        }
    }

    /// Finalizes padding and produces the 32-byte SHA-256 digest.
    ///
    /// # Arguments
    /// * `self` - Consumed hasher state.
    ///
    /// # Returns
    /// * `[u8; 32]` - Raw 256-bit big-endian digest.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::Sha256;
    ///
    /// let digest = Sha256::new().finalize();
    /// assert_eq!(digest[0], 0xe3);
    /// ```
    #[must_use]
    pub fn finalize(mut self) -> [u8; 32] {
        let total_bits = self.total_bytes.wrapping_mul(8);

        self.block[self.block_len] = 0x80;
        self.block_len += 1;

        if self.block_len > 56 {
            self.block[self.block_len..64].fill(0);
            let blk = self.block;
            self.compress(&blk);
            self.block.fill(0);
        } else {
            self.block[self.block_len..56].fill(0);
        }

        self.block[56..64].copy_from_slice(&total_bits.to_be_bytes());
        let final_blk = self.block;
        self.compress(&final_blk);

        let mut out = [0u8; 32];
        for (idx, word) in self.state.iter().enumerate() {
            out[idx * 4..idx * 4 + 4].copy_from_slice(&word.to_be_bytes());
        }
        out
    }

    /// Finalizes the digest and formats it as a 64-character lowercase hexadecimal string.
    ///
    /// # Arguments
    /// * `self` - Consumed hasher state.
    ///
    /// # Returns
    /// * `String` - Lowercase hex SHA-256 digest.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::update::Sha256;
    ///
    /// assert_eq!(
    ///     Sha256::new().finalize_hex(),
    ///     "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    /// );
    /// ```
    #[must_use]
    pub fn finalize_hex(self) -> String {
        let bytes = self.finalize();
        let mut hex = String::with_capacity(64);
        for b in bytes {
            let _ = write!(hex, "{b:02x}");
        }
        hex
    }

    /// Runs the FIPS 180-4 64-round compression function on a single 512-bit block.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable hash state.
    /// * `block` - 64-byte message block.
    ///
    /// # Returns
    /// * `()` - Updates `self.state` in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// self.compress(&block);
    /// ```
    fn compress(&mut self, block: &[u8; 64]) {
        let mut w = [0u32; 64];
        for (i, chunk) in block.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([chunk[0], chunk[1], chunk[2], chunk[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }

        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut h] = self.state;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let temp1 = h
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);

            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }

        let delta = [a, b, c, d, e, f, g, h];
        for (slot, add) in self.state.iter_mut().zip(delta) {
            *slot = slot.wrapping_add(add);
        }
    }
}

/// Computes the 64-character lowercase hexadecimal SHA-256 digest of `data`.
///
/// # Arguments
/// * `data` - Input byte slice.
///
/// # Returns
/// * `String` - Lowercase hex SHA-256 digest.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::update::sha256_hex;
///
/// assert_eq!(
///     sha256_hex(b"abc"),
///     "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
/// );
/// ```
#[must_use]
pub fn sha256_hex(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hasher.finalize_hex()
}

/// Parses a `SHA256SUMS.txt` manifest (`<64-hex>  <filename>`) into `(filename, lowercase_hex)` pairs.
///
/// Tolerates single/double whitespace separators, optional leading `*` binary markers, and path prefixes.
///
/// # Arguments
/// * `manifest` - Raw UTF-8 text of `SHA256SUMS.txt`.
///
/// # Returns
/// * `Vec<(String, String)>` - Valid `(asset_basename, lowercase_sha256)` entries.
///
/// # Errors / Exceptions
/// * None. Blank or malformed lines are safely skipped.
///
/// # Examples
/// ```
/// use riftshot_core::update::parse_sha256_manifest;
///
/// let text = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad  RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz\n";
/// let parsed = parse_sha256_manifest(text);
/// assert_eq!(parsed.len(), 1);
/// assert_eq!(parsed[0].0, "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz");
/// ```
#[must_use]
pub fn parse_sha256_manifest(manifest: &str) -> Vec<(String, String)> {
    let mut entries = Vec::new();
    for raw_line in manifest.lines() {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let Some(hash_raw) = parts.next() else {
            continue;
        };
        let Some(file_raw) = parts.next() else {
            continue;
        };
        let hash = hash_raw.trim().to_ascii_lowercase();
        if hash.len() != 64 || !hash.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let name = file_raw.trim().trim_start_matches('*');
        let basename = name
            .rsplit(['/', '\\'])
            .next()
            .unwrap_or(name)
            .trim()
            .to_string();
        if !basename.is_empty() {
            entries.push((basename, hash));
        }
    }
    entries
}

/// Verifies that `data` matches the expected SHA-256 checksum for `asset_name` inside `manifest`.
///
/// # Arguments
/// * `manifest` - UTF-8 contents of `SHA256SUMS.txt`.
/// * `asset_name` - Exact release archive filename (e.g. `RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz`).
/// * `data` - Downloaded archive bytes.
///
/// # Returns
/// * `CoreResult<String>` - Verified lowercase 64-char SHA-256 hex digest.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if `asset_name` is missing from `manifest` or if the computed digest mismatches.
///
/// # Examples
/// ```
/// use riftshot_core::update::{sha256_hex, verify_asset_sha256};
///
/// let payload = b"riftshot-archive";
/// let manifest = format!("{}  RiftShot.tar.gz\n", sha256_hex(payload));
/// let verified = verify_asset_sha256(&manifest, "RiftShot.tar.gz", payload).unwrap();
/// assert_eq!(verified, sha256_hex(payload));
/// ```
pub fn verify_asset_sha256(manifest: &str, asset_name: &str, data: &[u8]) -> CoreResult<String> {
    let target = asset_name.trim();
    if target.is_empty() {
        return Err(CoreError::InvalidArgument {
            detail: "asset name must not be empty".to_string(),
        });
    }
    let entries = parse_sha256_manifest(manifest);
    let expected = entries
        .iter()
        .find(|(name, _)| name == target)
        .map(|(_, hash)| hash.as_str())
        .ok_or_else(|| CoreError::InvalidArgument {
            detail: format!("SHA256SUMS.txt does not contain a checksum entry for '{target}'"),
        })?;
    let actual = sha256_hex(data);
    if !constant_time_eq(actual.as_bytes(), expected.as_bytes()) {
        return Err(CoreError::InvalidArgument {
            detail: format!("SHA-256 mismatch for '{target}': expected {expected}, got {actual}"),
        });
    }
    Ok(actual)
}

/// Performs constant-time byte slice equality check for cryptographic hex digest comparison.
///
/// # Arguments
/// * `a` - First byte slice.
/// * `b` - Second byte slice.
///
/// # Returns
/// * `bool` - `true` iff `a` and `b` have identical lengths and byte values.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(constant_time_eq(b"deadbeef", b"deadbeef"));
/// ```
fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}
