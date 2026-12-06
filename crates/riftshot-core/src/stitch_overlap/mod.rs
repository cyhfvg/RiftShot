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
    /// Number of rows present in both images.
    pub overlap_px: u32,
    /// Mean absolute RGB difference across the matched band (`0..=255`).
    pub mean_diff: f32,
}

/// Trims rows shared between consecutive vertically stacked screenshots.
///
/// Feeds each adjacent pair through [`crate::stitch_overlap::detect_pair_overlap`] and drops the
/// duplicated top rows of the later image, so a scroll-capture sequence stitches without the
/// repeated band. Pairs whose widths differ or that share fewer than eight rows are left intact.
///
/// # Arguments
/// * `images` - Owned screenshots in scroll order; later entries are trimmed in place.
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
    let mut removed = 0usize;
    for index in 1..images.len() {
        let Some(seam) = detect_pair_overlap(&images[index - 1], &images[index], 8) else {
            continue;
        };
        let width = images[index].width() as usize;
        let height = images[index].height();
        let trimmed = seam.overlap_px.min(height.saturating_sub(2));
        if trimmed == 0 {
            continue;
        }
        let bytes = images[index].as_bytes();
        let start = trimmed as usize * width * 4;
        let data = bytes[start..].to_vec();
        if let Ok(cropped) = RgbaImage::new(images[index].width(), height - trimmed, data) {
            images[index] = cropped;
            removed += trimmed as usize;
        }
    }
    removed
}
