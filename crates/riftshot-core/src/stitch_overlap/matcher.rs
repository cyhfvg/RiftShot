//! Band matcher for vertical screenshot overlap.

use super::OverlapSeam;
use crate::image_buf::RgbaImage;

const MAX_MEAN_DIFF: f32 = 6.0;

/// Detects the vertical overlap between the bottom of `first` and the top of `second`.
///
/// # Arguments
/// * `first` - Upper capture.
/// * `second` - Lower capture with the same width.
/// * `min_overlap` - Smallest row overlap to consider (`>= 1`).
///
/// # Returns
/// * `Option<OverlapSeam>` - Best seam when a low-difference band exists.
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
    if first.width() != second.width() {
        return None;
    }
    let width = first.width() as usize;
    let max_overlap = (first.height().min(second.height()) / 2).max(1);
    let start = min_overlap.max(1).min(max_overlap);
    let mut best: Option<OverlapSeam> = None;
    for overlap in start..=max_overlap {
        let rows = overlap as usize;
        let mut sum = 0u64;
        let mut count = 0u64;
        for row in 0..rows {
            let top_off = (first.height() as usize - rows + row) * width * 4;
            let bottom_off = row * width * 4;
            let mut x = 0usize;
            while x < width {
                let a = top_off + x * 4;
                let b = bottom_off + x * 4;
                sum += u64::from(first.as_bytes()[a].abs_diff(second.as_bytes()[b]))
                    + u64::from(first.as_bytes()[a + 1].abs_diff(second.as_bytes()[b + 1]))
                    + u64::from(first.as_bytes()[a + 2].abs_diff(second.as_bytes()[b + 2]));
                count += 3;
                x += 3;
            }
        }
        if count == 0 {
            continue;
        }
        let mean = sum as f32 / count as f32;
        if mean <= MAX_MEAN_DIFF && best.is_none_or(|seam| mean < seam.mean_diff) {
            best = Some(OverlapSeam {
                overlap_px: overlap,
                mean_diff: mean,
            });
        }
    }
    best
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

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
}
