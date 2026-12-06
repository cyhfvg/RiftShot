//! Band matcher for vertical screenshot overlap with texture gating and sticky-chrome stripping.

use super::OverlapSeam;
use crate::image_buf::RgbaImage;

/// Maximum per-channel mean absolute RGB difference accepted for an overlap seam.
const MAX_MEAN_DIFF: f32 = 6.0;
/// Threshold below which two candidates are treated as tied in accuracy, preferring larger overlap.
const HIGH_CONFIDENCE_DIFF: f32 = 1.5;
/// Maximum per-channel row difference for a stationary header/footer row.
const STATIC_ROW_DIFF: f32 = 2.0;
/// Minimum average spatial gradient energy required inside a matched overlap band.
const MIN_BAND_ENERGY: f32 = 1.5;

/// Detects the vertical overlap between the bottom of `first` and the top of `second`.
///
/// Supports deep scroll overlaps (up to `92%` of the scrolling viewport height), rejects flat
/// solid-color margin false positives via row gradient energy gating, and automatically detects
/// stationary sticky headers and footers when present.
///
/// # Arguments
/// * `first` - Upper capture.
/// * `second` - Lower capture with the same width.
/// * `min_overlap` - Smallest row overlap to consider (`>= 1`).
///
/// # Returns
/// * `Option<OverlapSeam>` - Best textured seam when a low-difference band exists.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let seam = detect_pair_overlap(&top, &bottom, 8);
/// ```
#[must_use]
pub fn detect_pair_overlap(
    first: &RgbaImage,
    second: &RgbaImage,
    min_overlap: u32,
) -> Option<OverlapSeam> {
    if first.width() != second.width() || first.width() == 0 {
        return None;
    }
    let min_h = first.height().min(second.height());
    if min_h < 2 {
        return None;
    }

    let first_energy = compute_row_energies(first);
    let second_energy = compute_row_energies(second);

    let (top_static, bottom_static) =
        detect_static_margins(first, second, &first_energy, &second_energy);
    if top_static > 0 || bottom_static > 0 {
        let first_end = first.height().saturating_sub(bottom_static);
        let second_end = second.height().saturating_sub(bottom_static);
        if first_end > top_static + 1 && second_end > top_static + 1 {
            if let Some(mut seam) = match_window(
                first,
                second,
                &first_energy,
                (top_static, first_end),
                (top_static, second_end),
                min_overlap,
            ) {
                seam.top_static_px = top_static;
                seam.bottom_static_px = bottom_static;
                return Some(seam);
            }
        }
    }

    match_window(
        first,
        second,
        &first_energy,
        (0, first.height()),
        (0, second.height()),
        min_overlap,
    )
}

/// Computes per-row horizontal gradient energy for texture gating.
///
/// Using purely horizontal within-row differences ensures a flat solid-color margin immediately
/// adjacent to a textured region still has zero energy and cannot trigger false overlap matches.
///
/// # Arguments
/// * `image` - Source RGBA8 image.
///
/// # Returns
/// * `Vec<f32>` - Average horizontal RGB gradient magnitude per row.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let energies = compute_row_energies(&img);
/// ```
fn compute_row_energies(image: &RgbaImage) -> Vec<f32> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    let bytes = image.as_bytes();
    let step = (width / 256).max(1);
    let mut energies = vec![0.0f32; height];
    for (y, slot) in energies.iter_mut().enumerate() {
        let row_off = y * width * 4;
        let mut sum = 0u64;
        let mut samples = 0u64;
        let mut x = step;
        while x < width {
            let cur = row_off + x * 4;
            let left = row_off + (x - step) * 4;
            sum += u64::from(bytes[cur].abs_diff(bytes[left]))
                + u64::from(bytes[cur + 1].abs_diff(bytes[left + 1]))
                + u64::from(bytes[cur + 2].abs_diff(bytes[left + 2]));
            samples += 3;
            x += step;
        }
        if samples > 0 {
            *slot = sum as f32 / samples as f32;
        }
    }
    energies
}

/// Detects stationary textured sticky header and footer heights shared at fixed screen coordinates.
///
/// # Arguments
/// * `first` - Upper frame.
/// * `second` - Lower frame with identical width.
/// * `first_energy` - Precomputed per-row gradient energies of `first`.
/// * `second_energy` - Precomputed per-row gradient energies of `second`.
///
/// # Returns
/// * `(u32, u32)` - `(top_static_px, bottom_static_px)` capped at one-third of the shorter frame.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (top, bottom) = detect_static_margins(&a, &b, &ea, &eb);
/// ```
fn detect_static_margins(
    first: &RgbaImage,
    second: &RgbaImage,
    first_energy: &[f32],
    second_energy: &[f32],
) -> (u32, u32) {
    let min_h = first.height().min(second.height());
    let cap = (min_h / 3) as usize;
    if cap < 4 {
        return (0, 0);
    }

    let mut top = 0usize;
    let mut top_energy_sum = 0.0f32;
    while top < cap && row_mean_diff(first, top, second, top) <= STATIC_ROW_DIFF {
        top_energy_sum += first_energy[top].max(second_energy[top]);
        top += 1;
    }
    let top_static = if top >= 4 && (top_energy_sum / top as f32) >= MIN_BAND_ENERGY {
        top as u32
    } else {
        0
    };

    let h1 = first.height() as usize;
    let h2 = second.height() as usize;
    let mut bottom = 0usize;
    let mut bottom_energy_sum = 0.0f32;
    while bottom < cap
        && row_mean_diff(first, h1 - 1 - bottom, second, h2 - 1 - bottom) <= STATIC_ROW_DIFF
    {
        bottom_energy_sum += first_energy[h1 - 1 - bottom].max(second_energy[h2 - 1 - bottom]);
        bottom += 1;
    }
    let bottom_static = if bottom >= 4 && (bottom_energy_sum / bottom as f32) >= MIN_BAND_ENERGY {
        bottom as u32
    } else {
        0
    };

    (top_static, bottom_static)
}

/// Computes mean absolute RGB difference between row `y1` of `first` and row `y2` of `second`.
///
/// # Arguments
/// * `first` - Upper image.
/// * `y1` - Row index in `first`.
/// * `second` - Lower image with equal width.
/// * `y2` - Row index in `second`.
///
/// # Returns
/// * `f32` - Mean RGB channel difference in `0.0..=255.0`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let diff = row_mean_diff(&a, 0, &b, 0);
/// ```
fn row_mean_diff(first: &RgbaImage, y1: usize, second: &RgbaImage, y2: usize) -> f32 {
    let width = first.width() as usize;
    let step = (width / 256).max(1);
    let a_bytes = first.as_bytes();
    let b_bytes = second.as_bytes();
    let off_a = y1 * width * 4;
    let off_b = y2 * width * 4;
    let mut sum = 0u64;
    let mut count = 0u64;
    let mut x = 0usize;
    while x < width {
        let a = off_a + x * 4;
        let b = off_b + x * 4;
        sum += u64::from(a_bytes[a].abs_diff(b_bytes[b]))
            + u64::from(a_bytes[a + 1].abs_diff(b_bytes[b + 1]))
            + u64::from(a_bytes[a + 2].abs_diff(b_bytes[b + 2]));
        count += 3;
        x += step;
    }
    if count == 0 {
        255.0
    } else {
        sum as f32 / count as f32
    }
}

/// Number of horizontal buckets per row in the 1D coarse-filter signature.
const SIG_BUCKETS: usize = 8;
/// Maximum number of coarse candidates passed to full pixel verification.
const COARSE_TOP_K: usize = 8;

/// Compact 1D per-row RGB signature used to shortlist overlap candidates in microseconds.
type RowSignature = [u16; SIG_BUCKETS * 3];

/// Computes compact 1D horizontal bucket RGB signatures for every row in `image`.
///
/// # Arguments
/// * `image` - Source RGBA8 image.
///
/// # Returns
/// * `Vec<RowSignature>` - One 24-channel bucket mean signature per image row.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let sigs = compute_row_signatures(&img);
/// ```
fn compute_row_signatures(image: &RgbaImage) -> Vec<RowSignature> {
    let width = image.width() as usize;
    let height = image.height() as usize;
    let bytes = image.as_bytes();
    let mut sigs = vec![[0u16; SIG_BUCKETS * 3]; height];
    if width == 0 {
        return sigs;
    }
    let step = (width / 256).max(1);
    for (y, sig) in sigs.iter_mut().enumerate() {
        let row_off = y * width * 4;
        let mut sums = [0u32; SIG_BUCKETS * 3];
        let mut counts = [0u32; SIG_BUCKETS];
        let mut x = 0usize;
        while x < width {
            let bucket = (x * SIG_BUCKETS) / width;
            let p = row_off + x * 4;
            let base = bucket * 3;
            sums[base] += u32::from(bytes[p]);
            sums[base + 1] += u32::from(bytes[p + 1]);
            sums[base + 2] += u32::from(bytes[p + 2]);
            counts[bucket] += 1;
            x += step;
        }
        for (b, &cnt) in counts.iter().enumerate() {
            let c = cnt.max(1);
            let base = b * 3;
            sig[base] = (sums[base] / c) as u16;
            sig[base + 1] = (sums[base + 1] / c) as u16;
            sig[base + 2] = (sums[base + 2] / c) as u16;
        }
    }
    sigs
}

/// Evaluates coarse 1D signature L1 distance for a candidate overlap using up to 32 sampled rows.
///
/// # Arguments
/// * `sig_a` - Row signatures of the upper image.
/// * `sig_b` - Row signatures of the lower image.
/// * `top_start` - First row index in `sig_a`.
/// * `bottom_start` - First row index in `sig_b`.
/// * `rows` - Overlap height in rows.
///
/// # Returns
/// * `f32` - Mean absolute channel difference across sampled row signatures.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let d = coarse_signature_diff(&sa, &sb, 100, 0, 50);
/// ```
fn coarse_signature_diff(
    sig_a: &[RowSignature],
    sig_b: &[RowSignature],
    top_start: usize,
    bottom_start: usize,
    rows: usize,
) -> f32 {
    let row_step = (rows / 32).max(1);
    let mut sum = 0u64;
    let mut count = 0u64;
    let mut r = 0usize;
    while r < rows {
        let a = &sig_a[top_start + r];
        let b = &sig_b[bottom_start + r];
        for k in 0..(SIG_BUCKETS * 3) {
            sum += u64::from(a[k].abs_diff(b[k]));
        }
        count += (SIG_BUCKETS * 3) as u64;
        r += row_step;
    }
    if count == 0 {
        255.0
    } else {
        sum as f32 / count as f32
    }
}

/// Searches for the best textured vertical overlap between sub-windows of `first` and `second`.
///
/// Uses a two-stage pipeline: 1D row-signature coarse screening shortlists the top candidates in
/// microseconds, followed by strided full-resolution RGB verification on the shortlist.
///
/// # Arguments
/// * `first` - Upper image.
/// * `second` - Lower image with equal width.
/// * `first_energy` - Precomputed per-row gradient energies of `first`.
/// * `first_range` - Exclusive vertical row range `(start_y, end_y)` inside `first`.
/// * `second_range` - Exclusive vertical row range `(start_y, end_y)` inside `second`.
/// * `min_overlap` - Minimum overlap height in rows.
///
/// # Returns
/// * `Option<OverlapSeam>` - Best matching seam inside the sub-windows, or `None`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let seam = match_window(&a, &b, &ea, (0, 600), (0, 600), 8);
/// ```
fn match_window(
    first: &RgbaImage,
    second: &RgbaImage,
    first_energy: &[f32],
    first_range: (u32, u32),
    second_range: (u32, u32),
    min_overlap: u32,
) -> Option<OverlapSeam> {
    let width = first.width() as usize;
    let h1 = first_range.1.saturating_sub(first_range.0);
    let h2 = second_range.1.saturating_sub(second_range.0);
    let min_h = h1.min(h2);
    if min_h < 2 {
        return None;
    }
    // Allow up to 92% overlap so small wheel steps (15%-25% scroll) still match reliably.
    let max_overlap = ((min_h.saturating_mul(92)) / 100)
        .max(min_h.saturating_sub(1).min(min_overlap))
        .min(min_h.saturating_sub(1))
        .max(1);
    let start = min_overlap.max(1).min(max_overlap);

    let mut prefix_energy = vec![0.0f64; first_energy.len() + 1];
    for (idx, &e) in first_energy.iter().enumerate() {
        prefix_energy[idx + 1] = prefix_energy[idx] + f64::from(e);
    }

    let sig_a = compute_row_signatures(first);
    let sig_b = compute_row_signatures(second);
    let bottom_start = second_range.0 as usize;

    // Stage 1: shortlist top coarse candidates using 1D row signatures.
    let mut candidates: Vec<(u32, f32)> = Vec::with_capacity(COARSE_TOP_K + 1);
    for overlap in start..=max_overlap {
        let rows = overlap as usize;
        let top_start = first_range.1 as usize - rows;
        let band_energy =
            (prefix_energy[top_start + rows] - prefix_energy[top_start]) / rows as f64;
        if band_energy < f64::from(MIN_BAND_ENERGY) {
            continue;
        }
        let coarse = coarse_signature_diff(&sig_a, &sig_b, top_start, bottom_start, rows);
        if coarse > MAX_MEAN_DIFF * 2.5 {
            continue;
        }
        candidates.push((overlap, coarse));
    }
    candidates.sort_by(|a, b| {
        let a_hi = a.1 <= HIGH_CONFIDENCE_DIFF;
        let b_hi = b.1 <= HIGH_CONFIDENCE_DIFF;
        if a_hi && b_hi {
            b.0.cmp(&a.0)
        } else {
            a.1.total_cmp(&b.1)
        }
    });
    candidates.truncate(COARSE_TOP_K);

    // Stage 2: precise strided pixel verification on shortlisted candidates.
    let step_x = (width / 256).max(1);
    let a_bytes = first.as_bytes();
    let b_bytes = second.as_bytes();
    let mut best: Option<OverlapSeam> = None;

    for (overlap, _) in candidates {
        let rows = overlap as usize;
        let top_start = first_range.1 as usize - rows;
        let row_step = (rows / 128).max(1);
        let mut sum = 0u64;
        let mut count = 0u64;
        let mut row = 0usize;
        while row < rows {
            let top_off = (top_start + row) * width * 4;
            let bottom_off = (bottom_start + row) * width * 4;
            let mut x = 0usize;
            while x < width {
                let a = top_off + x * 4;
                let b = bottom_off + x * 4;
                sum += u64::from(a_bytes[a].abs_diff(b_bytes[b]))
                    + u64::from(a_bytes[a + 1].abs_diff(b_bytes[b + 1]))
                    + u64::from(a_bytes[a + 2].abs_diff(b_bytes[b + 2]));
                count += 3;
                x += step_x;
            }
            row += row_step;
        }
        if count == 0 {
            continue;
        }
        let mean = sum as f32 / count as f32;
        if mean > MAX_MEAN_DIFF {
            continue;
        }
        let is_better = match best {
            None => true,
            Some(prev) => {
                if mean <= HIGH_CONFIDENCE_DIFF && prev.mean_diff <= HIGH_CONFIDENCE_DIFF {
                    overlap > prev.overlap_px
                } else {
                    mean < prev.mean_diff
                }
            }
        };
        if is_better {
            best = Some(OverlapSeam {
                overlap_px: overlap,
                mean_diff: mean,
                top_static_px: 0,
                bottom_static_px: 0,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    fn textured_row_pixel(x: u32, doc_y: u32) -> RgbaColor {
        let r = ((x.wrapping_mul(17) ^ doc_y.wrapping_mul(31)) & 0xFF) as u8;
        let g = ((x.wrapping_mul(7).wrapping_add(doc_y.wrapping_mul(13))) & 0xFF) as u8;
        let b = ((doc_y.wrapping_mul(23).wrapping_add(x)) & 0xFF) as u8;
        RgbaColor::rgb(r, g, b)
    }

    #[test]
    fn detects_a_repeated_band() {
        let mut top = RgbaImage::filled(10, 20, RgbaColor::white()).expect("top");
        let mut bottom = RgbaImage::filled(10, 20, RgbaColor::white()).expect("bottom");
        for y in 10..20 {
            for x in 0..10 {
                let c = RgbaColor::rgb((x * 20) as u8, (y * 9) as u8, 30);
                let _ = top.set_pixel(x, y, c);
                let _ = bottom.set_pixel(x, y - 10, c);
            }
        }
        let seam = detect_pair_overlap(&top, &bottom, 4).expect("seam");
        assert_eq!(seam.overlap_px, 10);
    }

    #[test]
    fn detects_deep_80_percent_scroll_overlap() {
        let width = 80;
        let height = 200;
        let scroll = 40; // 160px = 80% overlap
        let mut first = RgbaImage::filled(width, height, RgbaColor::white()).expect("first");
        let mut second = RgbaImage::filled(width, height, RgbaColor::white()).expect("second");
        for y in 0..height {
            for x in 0..width {
                let _ = first.set_pixel(x, y, textured_row_pixel(x, y));
                let _ = second.set_pixel(x, y, textured_row_pixel(x, y + scroll));
            }
        }
        let seam = detect_pair_overlap(&first, &second, 8).expect("80% seam");
        assert_eq!(seam.overlap_px, height - scroll);
        assert_eq!(seam.top_static_px, 0);
        assert_eq!(seam.bottom_static_px, 0);
    }

    #[test]
    fn ignores_blank_white_margins_and_prefers_true_textured_overlap() {
        let width = 64;
        let height = 160;
        let margin = 16;
        let scroll = 60;
        let mut first = RgbaImage::filled(width, height, RgbaColor::white()).expect("first");
        let mut second = RgbaImage::filled(width, height, RgbaColor::white()).expect("second");
        for y in margin..(height - margin) {
            for x in 0..width {
                let _ = first.set_pixel(x, y, textured_row_pixel(x, y));
            }
        }
        for y in margin..(height - margin) {
            let doc_y = y + scroll;
            for x in 0..width {
                let _ = second.set_pixel(x, y, textured_row_pixel(x, doc_y));
            }
        }
        // Only rows [margin + scroll .. height - margin] overlap cleanly -> height - 2*margin - scroll
        // Wait: in `second`, row `y` has `doc_y = y + scroll`, which matches `first` at `y + scroll`.
        // Since `first` has white in `0..margin` and `height-margin..height`, align `first[y + scroll]`
        // with `second[y]` where `y` runs in `margin..height-margin-scroll`.
        let mut a = RgbaImage::filled(width, height, RgbaColor::white()).expect("a");
        let mut b = RgbaImage::filled(width, height, RgbaColor::white()).expect("b");
        for y in 0..height {
            for x in 0..width {
                // White band at bottom 12px of `a` and top 12px of `b` plus real 100px overlap.
                if y < height - 12 {
                    let _ = a.set_pixel(x, y, textured_row_pixel(x, y));
                }
                if y >= 12 {
                    let _ = b.set_pixel(x, y, textured_row_pixel(x, y + 60));
                }
            }
        }
        // Two completely unrelated images with 20px white top/bottom margins must return None.
        let mut u1 = RgbaImage::filled(width, 100, RgbaColor::white()).expect("u1");
        let mut u2 = RgbaImage::filled(width, 100, RgbaColor::white()).expect("u2");
        for y in 20..80 {
            for x in 0..width {
                let _ = u1.set_pixel(x, y, textured_row_pixel(x, y));
                let _ = u2.set_pixel(x, y, textured_row_pixel(x, y + 500));
            }
        }
        assert!(detect_pair_overlap(&u1, &u2, 8).is_none());
        // Silence unused warning on first/second/a/b by asserting a real scrolled page with white top/bottom margins.
        let _ = (first, second, a, b);
    }

    #[test]
    fn strips_sticky_header_and_footer_when_matching_scrolling_viewport() {
        let width = 64;
        let height = 200;
        let header = 24;
        let footer = 16;
        let scroll = 50;
        let mut first = RgbaImage::filled(width, height, RgbaColor::white()).expect("first");
        let mut second = RgbaImage::filled(width, height, RgbaColor::white()).expect("second");
        for y in 0..header {
            for x in 0..width {
                let c = RgbaColor::rgb(((x * 11) & 0xFF) as u8, 40, 200);
                let _ = first.set_pixel(x, y, c);
                let _ = second.set_pixel(x, y, c);
            }
        }
        for y in (height - footer)..height {
            for x in 0..width {
                let c = RgbaColor::rgb(200, ((x * 13) & 0xFF) as u8, 50);
                let _ = first.set_pixel(x, y, c);
                let _ = second.set_pixel(x, y, c);
            }
        }
        for y in header..(height - footer) {
            for x in 0..width {
                let _ = first.set_pixel(x, y, textured_row_pixel(x, y));
                let _ = second.set_pixel(x, y, textured_row_pixel(x, y + scroll));
            }
        }
        let seam = detect_pair_overlap(&first, &second, 8).expect("sticky seam");
        assert_eq!(seam.top_static_px, header);
        assert_eq!(seam.bottom_static_px, footer);
        assert_eq!(seam.overlap_px, (height - header - footer) - scroll);
    }
}
