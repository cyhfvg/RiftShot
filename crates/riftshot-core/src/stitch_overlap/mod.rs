//! Automatic overlap detection for scroll-style screenshot stitching.

use crate::image_buf::RgbaImage;

mod matcher;

pub use matcher::detect_pair_overlap;

/// Overlap policy for stitched captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StitchOverlapMode {
    /// Arrange every input image in full.
    #[default]
    Off,
    /// Detect and trim rows shared between consecutive captures.
    Auto,
}

/// Shared band reported by [`detect_pair_overlap`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct OverlapSeam {
    /// Number of scrolling content rows present in both images.
    pub overlap_px: u32,
    /// Mean absolute RGB difference across the matched band (`0..=255`).
    pub mean_diff: f32,
    /// Stationary top header rows shared identically at `y = 0..top_static_px`.
    pub top_static_px: u32,
    /// Stationary bottom footer rows shared identically at the bottom of both frames.
    pub bottom_static_px: u32,
}

/// Trims rows shared between consecutive vertically stacked screenshots.
///
/// Feeds each adjacent pair through [`crate::stitch_overlap::detect_pair_overlap`] and removes
/// duplicated scrolling rows as well as repeated sticky headers/footers between adjacent captures.
/// Pairs whose widths differ or that share no textured overlap band are left intact.
///
/// # Arguments
/// * `images` - Owned screenshots in scroll order; entries are trimmed in place.
///
/// # Returns
/// * `usize` - Total number of rows removed across all images.
///
/// # Errors / Exceptions
/// * None. Images that cannot be re-sliced keep their original pixels.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::trim_overlaps;
///
/// let top = RgbaImage::filled(10, 20, RgbaColor::white()).unwrap();
/// let bottom = RgbaImage::filled(10, 20, RgbaColor::black()).unwrap();
/// let mut images = vec![top, bottom];
/// assert_eq!(trim_overlaps(&mut images), 0);
/// assert_eq!(images.len(), 2);
/// ```
pub fn trim_overlaps(images: &mut [RgbaImage]) -> usize {
    if images.len() < 2 {
        return 0;
    }
    let mut seams = Vec::with_capacity(images.len() - 1);
    for index in 1..images.len() {
        seams.push(detect_pair_overlap(&images[index - 1], &images[index], 8));
    }

    let mut removed = 0usize;
    for (pair_idx, seam_opt) in seams.into_iter().enumerate() {
        let Some(seam) = seam_opt else {
            continue;
        };
        if seam.bottom_static_px > 0 {
            let prev = &images[pair_idx];
            let trim_bottom = seam.bottom_static_px.min(prev.height().saturating_sub(2));
            if trim_bottom > 0 {
                let keep_h = prev.height() - trim_bottom;
                let end = keep_h as usize * prev.width() as usize * 4;
                if let Ok(cropped) =
                    RgbaImage::new(prev.width(), keep_h, prev.as_bytes()[..end].to_vec())
                {
                    images[pair_idx] = cropped;
                    removed += trim_bottom as usize;
                }
            }
        }
        let next = &images[pair_idx + 1];
        let skip_top = seam
            .top_static_px
            .saturating_add(seam.overlap_px)
            .min(next.height().saturating_sub(2));
        if skip_top > 0 {
            let width = next.width() as usize;
            let start = skip_top as usize * width * 4;
            if let Ok(cropped) = RgbaImage::new(
                next.width(),
                next.height() - skip_top,
                next.as_bytes()[start..].to_vec(),
            ) {
                images[pair_idx + 1] = cropped;
                removed += skip_top as usize;
            }
        }
    }
    removed
}
