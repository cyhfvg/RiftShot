//! Scroll capture session that stores incremental trimmed strips without retaining redundant frames.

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
    /// Frame was identical to the previous capture or the row cap was reached.
    Duplicate,
    /// Frame width differed from the previous capture, so stitching cannot continue.
    WidthMismatch,
}

/// Accumulates scroll frames into one tall image using incremental row strips.
///
/// Only the newest full frame is retained for overlap matching; earlier frames are stored solely
/// as their non-overlapping RGBA row strips so `render()` performs a single linear copy without
/// re-running overlap detection.
#[derive(Debug, Clone, Default)]
pub struct ScrollStitchSession {
    width: u32,
    total_rows: u32,
    frame_count: usize,
    strips: Vec<Vec<u8>>,
    last_frame: Option<RgbaImage>,
    max_rows: u32,
}

impl ScrollStitchSession {
    /// Creates an empty session capped at `max_rows` output rows (`0` means unlimited).
    ///
    /// # Arguments
    /// * `max_rows` - Maximum output height in rows (`0` disables the cap).
    ///
    /// # Returns
    /// * `ScrollStitchSession` - Empty scroll-stitching session.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::scroll_capture::ScrollStitchSession;
    ///
    /// let session = ScrollStitchSession::new(0);
    /// assert_eq!(session.frame_count(), 0);
    /// ```
    #[must_use]
    pub const fn new(max_rows: u32) -> Self {
        Self {
            width: 0,
            total_rows: 0,
            frame_count: 0,
            strips: Vec::new(),
            last_frame: None,
            max_rows,
        }
    }

    /// Returns the number of accepted frames.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `usize` - Accepted frame count.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::scroll_capture::ScrollStitchSession;
    ///
    /// assert_eq!(ScrollStitchSession::new(0).frame_count(), 0);
    /// ```
    #[must_use]
    pub fn frame_count(&self) -> usize {
        self.frame_count
    }

    /// Discards every accepted frame and resets output dimensions.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable session reference.
    ///
    /// # Returns
    /// * `()` - Clears all accumulated strips.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::scroll_capture::ScrollStitchSession;
    ///
    /// let mut session = ScrollStitchSession::new(0);
    /// session.clear();
    /// assert_eq!(session.frame_count(), 0);
    /// ```
    pub fn clear(&mut self) {
        self.width = 0;
        self.total_rows = 0;
        self.frame_count = 0;
        self.strips.clear();
        self.last_frame = None;
    }

    /// Appends `frame`, trimming rows shared with the previous capture and storing only new rows.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable session reference.
    /// * `frame` - New scroll frame.
    ///
    /// # Returns
    /// * `ScrollFrameStatus` - Appended row counts, duplicate/limit detection, or a width mismatch.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::scroll_capture::{ScrollFrameStatus, ScrollStitchSession};
    ///
    /// let mut session = ScrollStitchSession::new(0);
    /// let img = RgbaImage::filled(4, 6, RgbaColor::white()).unwrap();
    /// assert!(matches!(session.push_frame(img), ScrollFrameStatus::Appended { .. }));
    /// ```
    pub fn push_frame(&mut self, frame: RgbaImage) -> ScrollFrameStatus {
        if self.max_rows > 0 && self.total_rows >= self.max_rows {
            return ScrollFrameStatus::Duplicate;
        }
        let row_bytes = frame.width() as usize * 4;
        if let Some(previous) = self.last_frame.as_ref() {
            if previous.width() != frame.width() {
                return ScrollFrameStatus::WidthMismatch;
            }
            if previous.height() == frame.height() && previous.as_bytes() == frame.as_bytes() {
                return ScrollFrameStatus::Duplicate;
            }
            let (skip_top, trim_prev_bottom, overlap_rows) =
                match detect_pair_overlap(previous, &frame, 8) {
                    Some(seam) => {
                        let viewport_h = frame.height().saturating_sub(
                            seam.top_static_px.saturating_add(seam.bottom_static_px),
                        );
                        if seam.overlap_px + 1 >= viewport_h {
                            return ScrollFrameStatus::Duplicate;
                        }
                        (
                            seam.top_static_px.saturating_add(seam.overlap_px),
                            seam.bottom_static_px,
                            seam.overlap_px,
                        )
                    }
                    None => (0, 0, 0),
                };

            let skip = skip_top.min(frame.height());
            let mut new_rows = frame.height().saturating_sub(skip);
            if self.max_rows > 0 {
                let remaining = self.max_rows.saturating_sub(self.total_rows);
                new_rows = new_rows.min(remaining);
            }
            if new_rows == 0 {
                return ScrollFrameStatus::Duplicate;
            }
            if trim_prev_bottom > 0 {
                self.trim_tail_rows(trim_prev_bottom, row_bytes);
            }
            let start = skip as usize * row_bytes;
            let end = start + new_rows as usize * row_bytes;
            self.strips.push(frame.as_bytes()[start..end].to_vec());
            self.total_rows = self.total_rows.saturating_add(new_rows);
            self.frame_count += 1;
            self.last_frame = Some(frame);
            return ScrollFrameStatus::Appended {
                new_rows,
                overlap_rows,
            };
        }

        let new_rows = if self.max_rows > 0 {
            frame.height().min(self.max_rows)
        } else {
            frame.height()
        };
        let end = new_rows as usize * row_bytes;
        self.width = frame.width();
        self.total_rows = new_rows;
        self.frame_count = 1;
        self.strips.push(frame.as_bytes()[..end].to_vec());
        self.last_frame = Some(frame);
        ScrollFrameStatus::Appended {
            new_rows,
            overlap_rows: 0,
        }
    }

    /// Removes up to `rows` rows from the tail of stored strips (used to strip sticky footers).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable session reference.
    /// * `rows` - Number of trailing rows to remove.
    /// * `row_bytes` - Byte stride per row (`width * 4`).
    ///
    /// # Returns
    /// * `()` - Updates `strips` and `total_rows` in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// session.trim_tail_rows(16, width * 4);
    /// ```
    fn trim_tail_rows(&mut self, rows: u32, row_bytes: usize) {
        let mut to_remove = rows.min(self.total_rows) as usize * row_bytes;
        while to_remove > 0 {
            let Some(last) = self.strips.last_mut() else {
                break;
            };
            if last.len() <= to_remove {
                to_remove -= last.len();
                self.strips.pop();
            } else {
                last.truncate(last.len() - to_remove);
                to_remove = 0;
            }
        }
        let removed_rows = rows.min(self.total_rows);
        self.total_rows = self.total_rows.saturating_sub(removed_rows);
    }

    /// Renders all accepted frames stitched vertically into one image in a single linear copy.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Stitched RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::EmptyStitchInput`] when no frame was accepted.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::scroll_capture::ScrollStitchSession;
    ///
    /// let mut session = ScrollStitchSession::new(0);
    /// session.push_frame(RgbaImage::filled(4, 6, RgbaColor::white()).unwrap());
    /// assert_eq!(session.render().unwrap().height(), 6);
    /// ```
    pub fn render(&self) -> CoreResult<RgbaImage> {
        if self.strips.is_empty() || self.width == 0 || self.total_rows == 0 {
            return Err(CoreError::EmptyStitchInput);
        }
        let total_bytes: usize = self.strips.iter().map(Vec::len).sum();
        let mut out = Vec::with_capacity(total_bytes);
        for strip in &self.strips {
            out.extend_from_slice(strip);
        }
        RgbaImage::new(self.width, self.total_rows, out)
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
        assert_eq!((out.width(), out.height()), (4, 6));
    }

    #[test]
    fn enforces_max_rows_cap_during_push_without_unbounded_growth() {
        let mut session = ScrollStitchSession::new(10);
        let first = RgbaImage::filled(4, 6, RgbaColor::rgb(10, 20, 30)).expect("first");
        let second = RgbaImage::filled(4, 6, RgbaColor::rgb(200, 100, 50)).expect("second");
        let third = RgbaImage::filled(4, 6, RgbaColor::rgb(50, 200, 100)).expect("third");
        assert!(matches!(
            session.push_frame(first),
            ScrollFrameStatus::Appended { new_rows: 6, .. }
        ));
        assert!(matches!(
            session.push_frame(second),
            ScrollFrameStatus::Appended { new_rows: 4, .. }
        ));
        assert_eq!(session.push_frame(third), ScrollFrameStatus::Duplicate);
        let out = session.render().expect("render");
        assert_eq!(out.height(), 10);
    }

    #[test]
    fn width_mismatch_is_not_reported_as_duplicate() {
        let mut session = ScrollStitchSession::new(0);
        let first = RgbaImage::filled(4, 6, RgbaColor::rgb(10, 20, 30)).expect("first");
        let wider = RgbaImage::filled(6, 6, RgbaColor::rgb(40, 50, 60)).expect("wider");
        assert!(matches!(
            session.push_frame(first),
            ScrollFrameStatus::Appended { .. }
        ));
        assert_eq!(session.push_frame(wider), ScrollFrameStatus::WidthMismatch);
        assert_eq!(session.frame_count(), 1);
        let out = session.render().expect("render");
        assert_eq!((out.width(), out.height()), (4, 6));
    }
}
