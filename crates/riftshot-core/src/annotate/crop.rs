//! Non-destructive and undoable cropping of an [`AnnotationSession`].

use crate::capture_math::{PhysicalRect, crop_rgba_physical};
use crate::error::{CoreError, CoreResult};

use super::composite::{CompositeFrame, annotation_bounds, intersects};
use super::geometry::{translate_kind, validate_annotation};
use super::{AnnotationItem, AnnotationSession, DEFAULT_MAX_HISTORY};

impl AnnotationSession {
    /// Crops the session's base screenshot to `(x, y, width, height)`, translates intersecting
    /// annotations by `(-x, -y)`, and records an undo snapshot so `undo()` restores the pre-crop state.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `x` - Left edge of the crop in image pixels (`>= 0`).
    /// * `y` - Top edge of the crop in image pixels (`>= 0`).
    /// * `width` - Crop width in pixels (`>= 2`).
    /// * `height` - Crop height in pixels (`>= 2`).
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` once the base image, items, and composite frame are cropped.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidArgument`] when the rectangle is smaller than `2x2` or negative.
    /// * Returns [`CoreError::CropOutOfBounds`] or [`CoreError::EmptySelection`] when out of bounds.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let base = RgbaImage::filled(80, 60, RgbaColor::white()).unwrap();
    /// let mut session = AnnotationSession::new(base, 10);
    /// session.add_item(AnnotationKind::Rect {
    ///     x: 10.0, y: 10.0, width: 20.0, height: 20.0,
    ///     stroke_color: RgbaColor::rgb(255, 0, 0), stroke_width: 2.0,
    ///     fill_color: None, line_style: LineStyle::Solid, corner_radius: 0.0,
    /// }).unwrap();
    /// session.crop(5, 5, 40, 40).unwrap();
    /// assert_eq!((session.base_image().width(), session.base_image().height()), (40, 40));
    /// assert!(session.undo());
    /// assert_eq!((session.base_image().width(), session.base_image().height()), (80, 60));
    /// ```
    pub fn crop(&mut self, x: i32, y: i32, width: u32, height: u32) -> CoreResult<()> {
        if x < 0 || y < 0 || width < 2 || height < 2 {
            return Err(CoreError::InvalidArgument {
                detail: "crop rectangle must stay inside the image and be at least 2 pixels"
                    .to_string(),
            });
        }
        let cropped = crop_rgba_physical(
            self.base_image.as_ref(),
            PhysicalRect::new(x as u32, y as u32, width, height),
        )?;
        let crop_bounds = (0, 0, cropped.width() as i32, cropped.height() as i32);
        let dx = -(x as f32);
        let dy = -(y as f32);
        let mut next_items = Vec::with_capacity(self.items.len());
        for item in &self.items {
            let mut kind = item.kind.clone();
            translate_kind(&mut kind, dx, dy);
            if validate_annotation(&kind).is_ok()
                && intersects(annotation_bounds(&kind), crop_bounds)
            {
                next_items.push(AnnotationItem { id: item.id, kind });
            }
        }

        self.sync_drag_preview();
        self.end_gesture();
        self.push_undo_snapshot();
        self.base_image = std::sync::Arc::new(cropped);
        self.items = next_items;
        self.composite = CompositeFrame::new(self.base_image.as_ref());
        self.recompute_next_step_number();
        self.rebuild_composite();
        Ok(())
    }
}

/// Returns a new session whose base image is the cropped unannotated screenshot with translated annotations.
///
/// Unlike burning `render_composited()`, cropping `base_image()` avoids double-rendering translucent
/// strokes, blurs, or shadows and keeps remaining annotations cleanly editable.
///
/// # Arguments
/// * `session` - Source editing session.
/// * `x` - Left edge of the crop in image pixels.
/// * `y` - Top edge of the crop in image pixels.
/// * `width` - Crop width in pixels (`>= 2`).
/// * `height` - Crop height in pixels (`>= 2`).
///
/// # Returns
/// * `CoreResult<AnnotationSession>` - Newly created cropped session with empty undo stack.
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
    let cropped = crop_rgba_physical(
        session.base_image(),
        PhysicalRect::new(x as u32, y as u32, width, height),
    )?;
    let crop_bounds = (0, 0, cropped.width() as i32, cropped.height() as i32);
    let mut next = AnnotationSession::new(cropped, DEFAULT_MAX_HISTORY);
    let dx = -(x as f32);
    let dy = -(y as f32);
    for item in session.items() {
        let mut kind = item.kind.clone();
        translate_kind(&mut kind, dx, dy);
        if intersects(annotation_bounds(&kind), crop_bounds) {
            let _ = next.add_item(kind);
        }
    }
    // Start fresh session with empty undo stack as documented
    let mut fresh = AnnotationSession::new(next.base_image().clone(), DEFAULT_MAX_HISTORY);
    fresh.items = next.items;
    fresh.recompute_next_step_number();
    fresh.rebuild_composite();
    Ok(fresh)
}
