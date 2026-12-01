//! Pure-Rust high-quality 256-color indexed PNG (`PNG8`) quantizer for visually lossless screenshot compression.
//!
//! Preserves original pixel dimensions, reserves top frequent UI colors verbatim for razor-sharp
//! typography and flat surfaces, partitions remaining colors via perceptually weighted median-cut,
//! and applies edge-aware damped Floyd-Steinberg dithering for smooth gradients without text bleed.

use std::collections::{HashMap, HashSet};

use png::{BitDepth, ColorType, Compression, Encoder, Filter};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Maximum palette size for 8-bit indexed PNG (`PLTE`).
const MAX_PALETTE_COLORS: usize = 256;

/// Number of most-frequent exact colors pinned verbatim so UI chrome and text remain pixel-exact.
const RESERVED_EXACT_COLORS: usize = 32;

/// Packed RGBA histogram bucket used during median-cut quantization.
#[derive(Debug, Clone, Copy)]
struct ColorEntry {
    r: i32,
    g: i32,
    b: i32,
    a: i32,
    count: u64,
}

/// Axis-aligned RGBA color box partitioned iteratively by median-cut.
#[derive(Debug, Clone)]
struct ColorBox {
    items: Vec<ColorEntry>,
    total: u64,
    range_r: i32,
    range_g: i32,
    range_b: i32,
    range_a: i32,
}

impl ColorBox {
    /// Builds a [`ColorBox`] computing exact channel ranges and total pixel population.
    ///
    /// # Arguments
    /// * `items` - Non-empty list of unique [`ColorEntry`] buckets.
    ///
    /// # Returns
    /// * [`ColorBox`] - Bounding color box ready for priority scoring and splitting.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible construction.
    ///
    /// # Examples
    /// ```ignore
    /// let box_root = ColorBox::new(entries);
    /// ```
    fn new(items: Vec<ColorEntry>) -> Self {
        let mut min_r = 255;
        let mut max_r = 0;
        let mut min_g = 255;
        let mut max_g = 0;
        let mut min_b = 255;
        let mut max_b = 0;
        let mut min_a = 255;
        let mut max_a = 0;
        let mut total = 0u64;
        for it in &items {
            min_r = min_r.min(it.r);
            max_r = max_r.max(it.r);
            min_g = min_g.min(it.g);
            max_g = max_g.max(it.g);
            min_b = min_b.min(it.b);
            max_b = max_b.max(it.b);
            min_a = min_a.min(it.a);
            max_a = max_a.max(it.a);
            total = total.saturating_add(it.count);
        }
        Self {
            items,
            total,
            range_r: max_r - min_r,
            range_g: max_g - min_g,
            range_b: max_b - min_b,
            range_a: max_a - min_a,
        }
    }

    /// Computes a perceptual split priority favoring high-variance, high-population boxes.
    ///
    /// # Arguments
    /// * `&self` - Candidate box.
    ///
    /// # Returns
    /// * `f64` - Split score (`-1.0` when the box contains `<= 1` unique color).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let score = color_box.split_priority();
    /// ```
    fn split_priority(&self) -> f64 {
        if self.items.len() <= 1 {
            return -1.0;
        }
        let span = f64::from(
            (self.range_r * 2)
                .max(self.range_g * 3)
                .max(self.range_b * 2)
                .max(self.range_a * 3),
        );
        span * span * (self.total as f64).sqrt()
    }

    /// Splits this box along its widest perceptually weighted channel at the pixel-count median.
    ///
    /// # Arguments
    /// * `self` - Box containing at least 2 unique colors.
    ///
    /// # Returns
    /// * `(ColorBox, ColorBox)` - Two non-empty child boxes.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let (left, right) = color_box.split();
    /// ```
    fn split(mut self) -> (Self, Self) {
        let wr = self.range_r * 2;
        let wg = self.range_g * 3;
        let wb = self.range_b * 2;
        let wa = self.range_a * 3;

        if wa >= wg && wa >= wr && wa >= wb {
            self.items.sort_unstable_by_key(|c| c.a);
        } else if wg >= wr && wg >= wb {
            self.items.sort_unstable_by_key(|c| c.g);
        } else if wr >= wb {
            self.items.sort_unstable_by_key(|c| c.r);
        } else {
            self.items.sort_unstable_by_key(|c| c.b);
        }

        let half = self.total / 2;
        let mut acc = 0u64;
        let mut split_at = 1usize;
        for (idx, it) in self.items.iter().enumerate() {
            if idx + 1 >= self.items.len() {
                break;
            }
            acc = acc.saturating_add(it.count);
            if acc >= half {
                split_at = idx + 1;
                break;
            }
        }
        let right_items = self.items.split_off(split_at);
        (Self::new(self.items), Self::new(right_items))
    }

    /// Computes the pixel-population-weighted centroid RGBA color of this box.
    ///
    /// # Arguments
    /// * `&self` - Source box.
    ///
    /// # Returns
    /// * `[u8; 4]` - Weighted average `[r, g, b, a]`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let rgba = color_box.average_rgba();
    /// ```
    fn average_rgba(&self) -> [u8; 4] {
        let mut sr = 0u64;
        let mut sg = 0u64;
        let mut sb = 0u64;
        let mut sa = 0u64;
        let mut st = 0u64;
        for it in &self.items {
            sr = sr.saturating_add((it.r as u64).saturating_mul(it.count));
            sg = sg.saturating_add((it.g as u64).saturating_mul(it.count));
            sb = sb.saturating_add((it.b as u64).saturating_mul(it.count));
            sa = sa.saturating_add((it.a as u64).saturating_mul(it.count));
            st = st.saturating_add(it.count);
        }
        if st == 0 {
            return [0, 0, 0, 255];
        }
        [
            ((sr + st / 2) / st).min(255) as u8,
            ((sg + st / 2) / st).min(255) as u8,
            ((sb + st / 2) / st).min(255) as u8,
            ((sa + st / 2) / st).min(255) as u8,
        ]
    }
}

/// Packs an RGBA8 pixel into a 32-bit hash key (`0xAARRGGBB`).
///
/// # Arguments
/// * `r` - Red channel.
/// * `g` - Green channel.
/// * `b` - Blue channel.
/// * `a` - Alpha channel.
///
/// # Returns
/// * `u32` - Packed key.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let key = pack_rgba(255, 0, 128, 255);
/// ```
#[inline]
const fn pack_rgba(r: u8, g: u8, b: u8, a: u8) -> u32 {
    ((a as u32) << 24) | ((r as u32) << 16) | ((g as u32) << 8) | (b as u32)
}

/// Unpacks a `0xAARRGGBB` key into `[r, g, b, a]`.
///
/// # Arguments
/// * `key` - Packed 32-bit key.
///
/// # Returns
/// * `[u8; 4]` - Unpacked `[r, g, b, a]`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rgba = unpack_rgba(0xFFFF_0080);
/// ```
#[inline]
const fn unpack_rgba(key: u32) -> [u8; 4] {
    [
        ((key >> 16) & 0xFF) as u8,
        ((key >> 8) & 0xFF) as u8,
        (key & 0xFF) as u8,
        ((key >> 24) & 0xFF) as u8,
    ]
}

/// Builds an optimized `<= 256`-color palette preserving top frequent UI colors and median-cut centroids.
///
/// # Arguments
/// * `hist` - Exact RGBA8 color frequency map.
///
/// # Returns
/// * `Vec<[u8; 4]>` - Deduplicated palette sorted with translucent entries first and opaque entries by luminance.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let palette = build_palette(&hist);
/// ```
fn build_palette(hist: &HashMap<u32, u64>) -> Vec<[u8; 4]> {
    let mut palette: Vec<[u8; 4]> = if hist.len() <= MAX_PALETTE_COLORS {
        hist.keys().map(|&k| unpack_rgba(k)).collect()
    } else {
        let mut by_freq: Vec<(u32, u64)> = hist.iter().map(|(&k, &c)| (k, c)).collect();
        by_freq.sort_unstable_by_key(|a| std::cmp::Reverse(a.1));

        let mut reserved_keys = HashSet::with_capacity(RESERVED_EXACT_COLORS);
        let mut pal = Vec::with_capacity(MAX_PALETTE_COLORS);
        for &(k, _) in by_freq.iter().take(RESERVED_EXACT_COLORS) {
            reserved_keys.insert(k);
            pal.push(unpack_rgba(k));
        }

        let remaining: Vec<ColorEntry> = hist
            .iter()
            .filter(|(k, _)| !reserved_keys.contains(k))
            .map(|(&k, &count)| {
                let [r, g, b, a] = unpack_rgba(k);
                ColorEntry {
                    r: i32::from(r),
                    g: i32::from(g),
                    b: i32::from(b),
                    a: i32::from(a),
                    count,
                }
            })
            .collect();

        let target_boxes = MAX_PALETTE_COLORS.saturating_sub(pal.len());
        let mut boxes = if remaining.is_empty() {
            Vec::new()
        } else {
            vec![ColorBox::new(remaining)]
        };

        while boxes.len() < target_boxes {
            let mut best_idx = None;
            let mut best_pri = 0.0f64;
            for (idx, b) in boxes.iter().enumerate() {
                let pri = b.split_priority();
                if pri > best_pri {
                    best_pri = pri;
                    best_idx = Some(idx);
                }
            }
            let Some(idx) = best_idx else {
                break;
            };
            let chosen = boxes.swap_remove(idx);
            let (left, right) = chosen.split();
            boxes.push(left);
            boxes.push(right);
        }

        for b in &boxes {
            pal.push(b.average_rgba());
        }
        pal
    };

    // Deduplicate and order translucent colors first (minimizing `tRNS` length), then opaque by luminance.
    let mut seen = HashSet::with_capacity(palette.len());
    palette.retain(|&c| seen.insert(pack_rgba(c[0], c[1], c[2], c[3])));
    palette.sort_unstable_by_key(|&c| {
        let is_opaque = u32::from(c[3] == 255);
        let luma = u32::from(c[0]) * 299 + u32::from(c[1]) * 587 + u32::from(c[2]) * 114;
        (is_opaque, u32::from(c[3]), luma)
    });
    if palette.is_empty() {
        palette.push([0, 0, 0, 255]);
    }
    palette.truncate(MAX_PALETTE_COLORS);
    palette
}

/// Finds the perceptually nearest palette index for `(r, g, b, a)` with memoization.
///
/// # Arguments
/// * `rgba` - Target clamped `[r, g, b, a]`.
/// * `palette` - Active color palette (`1..=256` entries).
/// * `cache` - Memoization map from packed `0xAARRGGBB` key to palette index.
///
/// # Returns
/// * `u8` - Index into `palette`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let idx = find_nearest_palette_index([255, 255, 255, 255], &palette, &mut cache);
/// ```
#[inline]
fn find_nearest_palette_index(
    rgba: [u8; 4],
    palette: &[[u8; 4]],
    cache: &mut HashMap<u32, u8>,
) -> u8 {
    let key = pack_rgba(rgba[0], rgba[1], rgba[2], rgba[3]);
    if let Some(&hit) = cache.get(&key) {
        return hit;
    }
    let tr = i32::from(rgba[0]);
    let tg = i32::from(rgba[1]);
    let tb = i32::from(rgba[2]);
    let ta = i32::from(rgba[3]);

    let mut best_idx = 0usize;
    let mut best_dist = i32::MAX;
    for (idx, p) in palette.iter().enumerate() {
        let dr = tr - i32::from(p[0]);
        let dg = tg - i32::from(p[1]);
        let db = tb - i32::from(p[2]);
        let da = ta - i32::from(p[3]);
        let dist = 2 * dr * dr + 4 * dg * dg + 3 * db * db + 4 * da * da;
        if dist < best_dist {
            best_dist = dist;
            best_idx = idx;
            if dist == 0 {
                break;
            }
        }
    }
    let idx_u8 = best_idx as u8;
    cache.insert(key, idx_u8);
    idx_u8
}

/// Encodes `image` as a visually lossless 256-color indexed `PNG8` preserving original resolution.
///
/// Uses an exact zero-loss fast path whenever the image has `<= 256` unique colors, and edge-aware
/// damped Floyd-Steinberg dithering otherwise so UI text remains razor-sharp while gradients stay smooth.
///
/// # Arguments
/// * `image` - Source RGBA8 image buffer.
///
/// # Returns
/// * `CoreResult<Vec<u8>>` - Compact indexed PNG8 file bytes.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::CodecError`] if PNG header or indexed scanline encoding fails.
///
/// # Examples
/// ```ignore
/// let compact_png = encode_png_compressed(&image)?;
/// ```
pub(super) fn encode_png_compressed(image: &RgbaImage) -> CoreResult<Vec<u8>> {
    let w = image.width() as usize;
    let h = image.height() as usize;
    let src = image.as_bytes();

    let mut hist: HashMap<u32, u64> = HashMap::with_capacity(4096);
    let mut chunks = src.chunks_exact(4);
    if let Some(first) = chunks.next() {
        let mut run_key = pack_rgba(first[0], first[1], first[2], first[3]);
        let mut run_count = 1u64;
        for px in chunks {
            let key = pack_rgba(px[0], px[1], px[2], px[3]);
            if key == run_key {
                run_count += 1;
            } else {
                *hist.entry(run_key).or_insert(0) += run_count;
                run_key = key;
                run_count = 1;
            }
        }
        *hist.entry(run_key).or_insert(0) += run_count;
    }

    let exact_palette = hist.len() <= MAX_PALETTE_COLORS;
    let palette = build_palette(&hist);
    let mut exact_map: HashMap<u32, u8> = HashMap::with_capacity(palette.len() * 2);
    for (idx, &c) in palette.iter().enumerate() {
        exact_map.insert(pack_rgba(c[0], c[1], c[2], c[3]), idx as u8);
    }

    let mut indices = vec![0u8; w.saturating_mul(h)];
    if exact_palette {
        let mut cached: Option<(u32, u8)> = None;
        for (dst, px) in indices.iter_mut().zip(src.chunks_exact(4)) {
            let key = pack_rgba(px[0], px[1], px[2], px[3]);
            let idx = match cached {
                Some((k, v)) if k == key => v,
                _ => {
                    let v = exact_map.get(&key).copied().unwrap_or(0);
                    cached = Some((key, v));
                    v
                }
            };
            *dst = idx;
        }
    } else {
        let mut nearest_cache = exact_map.clone();
        let mut err_cur = vec![[0.0f32; 4]; w + 2];
        let mut err_nxt = vec![[0.0f32; 4]; w + 2];

        for y in 0..h {
            err_nxt.fill([0.0; 4]);
            let row_px = y * w;
            for x in 0..w {
                let off = (row_px + x) * 4;
                let orig = [src[off], src[off + 1], src[off + 2], src[off + 3]];
                let key = pack_rgba(orig[0], orig[1], orig[2], orig[3]);
                let pi = if let Some(&exact_idx) = exact_map.get(&key) {
                    // Preserve exact UI text, lines, and flat fills with zero dithering bleed.
                    exact_idx
                } else {
                    let e = err_cur[x + 1];
                    let target = [
                        (f32::from(orig[0]) + e[0]).round().clamp(0.0, 255.0) as u8,
                        (f32::from(orig[1]) + e[1]).round().clamp(0.0, 255.0) as u8,
                        (f32::from(orig[2]) + e[2]).round().clamp(0.0, 255.0) as u8,
                        (f32::from(orig[3]) + e[3]).round().clamp(0.0, 255.0) as u8,
                    ];
                    let chosen_idx =
                        find_nearest_palette_index(target, &palette, &mut nearest_cache);
                    let chosen = palette[usize::from(chosen_idx)];
                    let diff = [
                        ((f32::from(target[0]) - f32::from(chosen[0])) * 0.75).clamp(-24.0, 24.0),
                        ((f32::from(target[1]) - f32::from(chosen[1])) * 0.75).clamp(-24.0, 24.0),
                        ((f32::from(target[2]) - f32::from(chosen[2])) * 0.75).clamp(-24.0, 24.0),
                        ((f32::from(target[3]) - f32::from(chosen[3])) * 0.75).clamp(-24.0, 24.0),
                    ];
                    for ch in 0..4 {
                        err_cur[x + 2][ch] += diff[ch] * (7.0 / 16.0);
                        err_nxt[x][ch] += diff[ch] * (3.0 / 16.0);
                        err_nxt[x + 1][ch] += diff[ch] * (5.0 / 16.0);
                        err_nxt[x + 2][ch] += diff[ch] * (1.0 / 16.0);
                    }
                    chosen_idx
                };
                indices[row_px + x] = pi;
            }
            std::mem::swap(&mut err_cur, &mut err_nxt);
        }
    }

    let mut plte = Vec::with_capacity(palette.len() * 3);
    for c in &palette {
        plte.push(c[0]);
        plte.push(c[1]);
        plte.push(c[2]);
    }
    let last_translucent = palette.iter().rposition(|c| c[3] < 255);

    let mut output = Vec::new();
    {
        let mut encoder = Encoder::new(&mut output, image.width(), image.height());
        encoder.set_color(ColorType::Indexed);
        encoder.set_depth(BitDepth::Eight);
        encoder.set_compression(Compression::High);
        encoder.set_filter(Filter::NoFilter);
        encoder.set_palette(plte);
        if let Some(last_idx) = last_translucent {
            let trns: Vec<u8> = palette[..=last_idx].iter().map(|c| c[3]).collect();
            encoder.set_trns(trns);
        }
        let mut writer = encoder
            .write_header()
            .map_err(|err| CoreError::CodecError {
                format: "png",
                detail: err.to_string(),
            })?;
        writer
            .write_image_data(&indices)
            .map_err(|err| CoreError::CodecError {
                format: "png",
                detail: err.to_string(),
            })?;
    }
    Ok(output)
}
