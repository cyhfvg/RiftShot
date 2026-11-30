//! Crops a composited annotation session to a rectangle and shifts the marks with it.

use crate::capture_math::{PhysicalRect, crop_rgba_physical};
use crate::error::{CoreError, CoreResult};

use super::geometry::translate_kind;
use super::{AnnotationSession, DEFAULT_MAX_HISTORY};

/// Returns a new session whose base image is the cropped composite.
///
/// Annotations are translated by the crop origin. Marks the core rejects after that shift are dropped.
/// The new session starts with an empty undo stack.
///
/// # Arguments
/// * `session` - Source editing session.
/// * `x` - Left edge of the crop in image pixels.
/// * `y` - Top edge of the crop in image pixels.
/// * `width` - Crop width in pixels. Must be at least 2.
/// * `height` - Crop height in pixels. Must be at least 2.
///
/// # Returns
/// * `CoreResult<AnnotationSession>` - Cropped session.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when the rectangle is smaller than 2 pixels or starts outside the image.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationSession, crop_session};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let base = RgbaImage::filled(40, 30, RgbaColor::white()).unwrap();
/// let session = AnnotationSession::new(base, 8);
/// let cropped = crop_session(&session, 5, 5, 10, 10).unwrap();
/// assert_eq!(cropped.base_image().width(), 10);
/// assert_eq!(cropped.base_image().height(), 10);
/// ```
pub fn crop_session(
    session: &AnnotationSession,
    x: i32,
    y: i32,
    width: u32,
    height: u32,
) -> CoreResult<AnnotationSession> {
    if x < 0 || y < 0 || width < 2 || height < 2 {
        return Err(CoreError::InvalidArgument {
            detail: "crop rectangle must stay inside the image and be at least 2 pixels"
                .to_string(),
        });
    }
    let rendered = session.render_composited();
    let cropped = crop_rgba_physical(
        &rendered,
        PhysicalRect::new(x as u32, y as u32, width, height),
    )?;
    let mut next = AnnotationSession::new(cropped, DEFAULT_MAX_HISTORY);
    let dx = -(x as f32);
    let dy = -(y as f32);
    for item in session.items() {
        let mut kind = item.kind.clone();
        translate_kind(&mut kind, dx, dy);
        let _ = next.add_item(kind);
    }
    Ok(next)
}
