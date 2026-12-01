//! Undoable in-place and standalone rotation and horizontal mirroring of an [`AnnotationSession`].

use super::DEFAULT_MAX_HISTORY;
use super::composite::CompositeFrame;
use super::session::AnnotationSession;
use crate::error::CoreResult;
use crate::image_transform::{flip_horizontal, rotate_clockwise};

impl AnnotationSession {
    /// Rotates the composited session 90 degrees clockwise in place, recording an undo snapshot.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` once the session is rotated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`crate::error::CoreError`] when the pixel transform fails.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::RgbaImage;
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::new(2, 1, vec![255; 8]).unwrap(), 8);
    /// session.rotate_cw().unwrap();
    /// assert_eq!((session.base_image().width(), session.base_image().height()), (1, 2));
    /// assert!(session.undo());
    /// assert_eq!((session.base_image().width(), session.base_image().height()), (2, 1));
    /// ```
    pub fn rotate_cw(&mut self) -> CoreResult<()> {
        self.sync_drag_preview();
        let turned = rotate_clockwise(&self.render_composited())?;
        self.end_gesture();
        self.push_undo_snapshot();
        self.base_image = std::sync::Arc::new(turned);
        self.items.clear();
        self.composite = CompositeFrame::new(self.base_image.as_ref());
        self.recompute_next_step_number();
        Ok(())
    }

    /// Mirrors the composited session horizontally (left to right) in place, recording an undo snapshot.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` once the session is mirrored.
    ///
    /// # Errors / Exceptions
    /// * Returns [`crate::error::CoreError`] when the pixel transform fails.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(2, 1, RgbaColor::white()).unwrap();
    /// img.set_pixel(0, 0, RgbaColor::rgb(255, 0, 0));
    /// let mut session = AnnotationSession::new(img, 8);
    /// session.flip_horizontal().unwrap();
    /// assert_eq!(session.render_composited().pixel(1, 0), Some(RgbaColor::rgb(255, 0, 0)));
    /// assert!(session.undo());
    /// assert_eq!(session.render_composited().pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
    /// ```
    pub fn flip_horizontal(&mut self) -> CoreResult<()> {
        self.sync_drag_preview();
        let flipped = flip_horizontal(&self.render_composited())?;
        self.end_gesture();
        self.push_undo_snapshot();
        self.base_image = std::sync::Arc::new(flipped);
        self.items.clear();
        self.composite = CompositeFrame::new(self.base_image.as_ref());
        self.recompute_next_step_number();
        Ok(())
    }
}

/// Bakes annotations into a new session rotated 90 degrees clockwise.
///
/// # Arguments
/// * `session` - Session whose composite is transformed.
///
/// # Returns
/// * `CoreResult<AnnotationSession>` - A new session. The input is not modified.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError`] when rendering or the pixel transform fails.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationSession, rotated_session};
/// use riftshot_core::image_buf::RgbaImage;
///
/// let image = RgbaImage::new(2, 1, vec![255; 8]).unwrap();
/// let session = AnnotationSession::new(image, 4);
/// let turned = rotated_session(&session).unwrap();
/// assert_eq!(turned.base_image().width(), 1);
/// ```
pub fn rotated_session(session: &AnnotationSession) -> CoreResult<AnnotationSession> {
    let rendered = session.render_composited();
    let turned = rotate_clockwise(&rendered)?;
    Ok(AnnotationSession::new(turned, DEFAULT_MAX_HISTORY))
}

/// Bakes annotations into a new session mirrored left to right.
///
/// # Arguments
/// * `session` - Session whose composite is transformed.
///
/// # Returns
/// * `CoreResult<AnnotationSession>` - A new session. The input is not modified.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError`] when rendering or the pixel transform fails.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationSession, flipped_session};
/// use riftshot_core::image_buf::RgbaImage;
///
/// let image = RgbaImage::new(2, 1, vec![255; 8]).unwrap();
/// let session = AnnotationSession::new(image, 4);
/// let flipped = flipped_session(&session).unwrap();
/// assert_eq!(flipped.base_image().width(), 2);
/// ```
pub fn flipped_session(session: &AnnotationSession) -> CoreResult<AnnotationSession> {
    let rendered = session.render_composited();
    let flipped = flip_horizontal(&rendered)?;
    Ok(AnnotationSession::new(flipped, DEFAULT_MAX_HISTORY))
}
