//! Duplicate one annotation with a pixel offset in a single undo step.

use crate::error::{CoreError, CoreResult};

use super::geometry::translate_kind;
use super::session::AnnotationSession;

/// Clones the annotation `id` and shifts the copy by `(dx, dy)` in a single undo step.
///
/// # Arguments
/// * `session` - Active annotation session.
/// * `id` - Annotation to copy.
/// * `dx` - Horizontal offset in pixels.
/// * `dy` - Vertical offset in pixels.
///
/// # Returns
/// * `CoreResult<u64>` - Identifier of the new annotation.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::AnnotationNotFound`] when `id` is missing.
/// * Returns [`CoreError::InvalidArgument`] when `dx` or `dy` is not finite.
/// * Returns an error when the cloned annotation fails validation.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, Point2D, duplicate_item};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let image = RgbaImage::filled(80, 80, RgbaColor::white()).unwrap();
/// let mut session = AnnotationSession::new(image, 8);
/// let id = session
///     .add_item(AnnotationKind::StepNumber {
///         center: Point2D::new(12.0, 12.0),
///         number: 1,
///         radius: 10.0,
///         fill_color: RgbaColor::rgb(235, 55, 50),
///         text_color: RgbaColor::white(),
///         border_color: None,
///         font_size: 12.0,
///     })
///     .unwrap();
/// let copy = duplicate_item(&mut session, id, 10.0, 6.0).unwrap();
/// assert_ne!(copy, id);
/// assert_eq!(session.items().len(), 2);
/// assert_eq!(session.snapshot().undo_count, 2);
/// ```
pub fn duplicate_item(
    session: &mut AnnotationSession,
    id: u64,
    dx: f32,
    dy: f32,
) -> CoreResult<u64> {
    if !dx.is_finite() || !dy.is_finite() {
        return Err(CoreError::InvalidArgument {
            detail: "duplicate offset must be finite".to_string(),
        });
    }
    let mut kind = session
        .items()
        .iter()
        .find(|item| item.id == id)
        .map(|item| item.kind.clone())
        .ok_or(CoreError::AnnotationNotFound { id })?;
    translate_kind(&mut kind, dx, dy);
    session.add_item(kind)
}
