//! Replace an annotation session with its rotated or flipped composite.

use super::DEFAULT_MAX_HISTORY;
use super::session::AnnotationSession;
use crate::error::CoreResult;
use crate::image_transform::{flip_horizontal, rotate_clockwise};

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
