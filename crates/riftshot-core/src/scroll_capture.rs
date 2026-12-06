//! Scroll capture session that appends frames by trimming detected overlap.

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;
use crate::stitch_overlap::detect_pair_overlap;

/// Outcome of appending one scroll frame.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScrollFrameStatus {
    /// Frame appended after trimming `overlap_rows` shared rows.
    Appended {
        /// New rows contributed by this frame.
        new_rows: u32,
        /// Shared rows trimmed from the top.
        overlap_rows: u32,
    },
    /// Frame was identical to the previous capture.
    Duplicate,
}

/// Accumulates scroll frames into one tall image.
#[derive(Debug, Clone, Default)]
pub struct ScrollStitchSession {
    frames: Vec<RgbaImage>,
    max_rows: u32,
}

impl ScrollStitchSession {
    /// Creates an empty session capped at `max_rows` output rows (`0` means unlimited).
    #[must_use]
    pub const fn new(max_rows: u32) -> Self {
        Self {
            frames: Vec::new(),
            max_rows,
        }
    }

    /// Number of accepted frames.
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.frames.len()
    }

    /// Discards every accepted frame.
    pub fn clear(&mut self) {
        self.frames.clear();
    }

    /// Appends `frame`, trimming rows shared with the previous capture.
    ///
    /// # Arguments
    /// * `frame` - New scroll frame.
    ///
    /// # Returns
    /// * `ScrollFrameStatus` - Appended row counts or duplicate detection.
    ///
    /// # Errors / Exceptions
    /// * None.
    pub fn push_frame(&mut self, frame: RgbaImage) -> ScrollFrameStatus {
        if let Some(previous) = self.frames.last() {
            if previous.width() == frame.width()
                && previous.height() == frame.height()
                && previous.as_bytes() == frame.as_bytes()
            {
                return ScrollFrameStatus::Duplicate;
            }
            let seam = detect_pair_overlap(previous, &frame, 8);
            if let Some(seam) = seam {
                let viewport_h = frame
                    .height()
                    .saturating_sub(seam.top_static_px.saturating_add(seam.bottom_static_px));
                if seam.overlap_px + 1 >= viewport_h {
                    return ScrollFrameStatus::Duplicate;
                }
                let new_rows = viewport_h.saturating_sub(seam.overlap_px);
                self.frames.push(frame);
                return ScrollFrameStatus::Appended {
                    new_rows,
                    overlap_rows: seam.overlap_px,
                };
            }
        }
        let new_rows = frame.height();
        self.frames.push(frame);
        ScrollFrameStatus::Appended {
            new_rows,
            overlap_rows: 0,
        }
    }
}

impl ScrollStitchSession {
    /// Renders all accepted frames stitched vertically into one image.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Stitched image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::EmptyStitchInput`] when no frame was accepted.
    pub fn render(&self) -> CoreResult<RgbaImage> {
        let Some(first) = self.frames.first() else {
            return Err(CoreError::EmptyStitchInput);
        };
        let width = first.width() as usize;
        let mut rows: Vec<u8> = Vec::new();
        let row_bytes = width * 4;
        for (index, frame) in self.frames.iter().enumerate() {
            let skip = if index == 0 {
                0
            } else {
                match detect_pair_overlap(&self.frames[index - 1], frame, 8) {
                    Some(seam) => {
                        if seam.bottom_static_px > 0 {
                            let trim = (seam.bottom_static_px as usize * row_bytes).min(rows.len());
                            rows.truncate(rows.len() - trim);
                        }
                        seam.top_static_px.saturating_add(seam.overlap_px)
                    }
                    None => 0,
                }
            };
            let start = (skip as usize * row_bytes).min(frame.as_bytes().len());
            rows.extend_from_slice(&frame.as_bytes()[start..]);
        }
        if self.max_rows > 0 {
            rows.truncate(self.max_rows as usize * width * 4);
        }
        let height = rows.len() / (width * 4);
        RgbaImage::new(width as u32, height as u32, rows)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    #[test]
    fn appends_frames_and_skips_duplicates() {
        let mut session = ScrollStitchSession::new(0);
        let first = RgbaImage::filled(4, 6, RgbaColor::rgb(10, 20, 30)).expect("first");
        let second = RgbaImage::filled(4, 6, RgbaColor::rgb(10, 20, 30)).expect("second");
        assert!(matches!(
            session.push_frame(first),
            ScrollFrameStatus::Appended { .. }
        ));
        assert_eq!(session.push_frame(second), ScrollFrameStatus::Duplicate);
        let out = session.render().expect("render");
        assert_eq!(out.width(), 4);
    }
}
