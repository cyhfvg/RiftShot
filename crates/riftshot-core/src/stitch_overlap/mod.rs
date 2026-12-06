//! Automatic overlap detection for scroll-style screenshot stitching.

mod matcher;

pub use matcher::detect_pair_overlap;

/// Overlap policy for stitched captures.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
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
