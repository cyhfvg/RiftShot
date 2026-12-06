//! Stateful `AnnotationSession` with bounded 50-step Undo/Redo history stack and Z-order management.

use std::collections::VecDeque;

use crate::capture_math::ResizeHandle;
use crate::error::{CoreError, CoreResult};
use crate::image_buf::{RgbaColor, RgbaImage};

use super::composite::{self, CompositeFrame};
use super::drag::DragPreview;
use super::geometry::{
    hit_test_handle, hit_test_kind, resize_kind, translate_kind, validate_annotation,
};
use super::{
    AnnotationItem, AnnotationKind, DEFAULT_MAX_HISTORY, LayerOrderOp, LineStyle, SelectionOutline,
    SessionSnapshot,
};

/// Reference-counted base bitmap + vector item list stored in Undo/Redo stacks.
#[derive(Debug, Clone)]
pub(super) struct HistorySnapshot {
    pub(super) base_image: std::sync::Arc<RgbaImage>,
    pub(super) items: std::sync::Arc<Vec<AnnotationItem>>,
}

/// Stateful annotation editing session. The base bitmap and undo snapshots are reference-counted, so cloning the session does not copy those buffers.
#[derive(Debug, Clone)]
pub struct AnnotationSession {
    pub(super) base_image: std::sync::Arc<RgbaImage>,
    pub(super) composite: CompositeFrame,
    pub(super) items: Vec<AnnotationItem>,
    next_id: u64,
    next_step_number: u32,
    undo_stack: VecDeque<HistorySnapshot>,
    redo_stack: VecDeque<HistorySnapshot>,
    /// When true, the next mutation records one undo snapshot and later ones do not.
    gesture_open: bool,
    /// True after the open gesture has already recorded its undo snapshot.
    gesture_recorded: bool,
    max_history: usize,
    pub(super) drag_preview: Option<DragPreview>,
}

impl AnnotationSession {
    /// Creates a new [`AnnotationSession`] around a base screenshot bitmap.
    ///
    /// # Arguments
    /// * `base_image` - Original unannotated RGBA8 capture bitmap.
    /// * `max_history` - Maximum undo/redo depth (`0` falls back to [`DEFAULT_MAX_HISTORY`], i.e., `50`).
    ///
    /// # Returns
    /// * [`AnnotationSession`] - Fresh editing session with empty annotation list.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationSession, DEFAULT_MAX_HISTORY};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let base = RgbaImage::filled(200, 100, RgbaColor::white()).unwrap();
    /// let session = AnnotationSession::new(base, DEFAULT_MAX_HISTORY);
    /// assert_eq!(session.next_step_number(), 1);
    /// assert!(!session.can_undo());
    /// ```
    #[must_use]
    pub fn new(base_image: RgbaImage, max_history: usize) -> Self {
        let composite = CompositeFrame::new(&base_image);
        Self {
            base_image: std::sync::Arc::new(base_image),
            composite,
            items: Vec::new(),
            next_id: 1,
            next_step_number: 1,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            gesture_open: false,
            gesture_recorded: false,
            max_history: if max_history == 0 {
                DEFAULT_MAX_HISTORY
            } else {
                max_history
            },
            drag_preview: None,
        }
    }

    /// Borrows the original unmodified base image.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `&RgbaImage` - Base image reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let session = AnnotationSession::new(RgbaImage::filled(10, 10, RgbaColor::black()).unwrap(), 50);
    /// assert_eq!(session.base_image().width(), 10);
    /// ```
    #[must_use]
    pub fn base_image(&self) -> &RgbaImage {
        self.base_image.as_ref()
    }

    /// Returns all active annotations in bottom-to-top Z-order.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `&[AnnotationItem]` - Slice of active annotations.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let session = AnnotationSession::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), 50);
    /// assert!(session.items().is_empty());
    /// ```
    #[must_use]
    pub fn items(&self) -> &[AnnotationItem] {
        &self.items
    }

    /// Returns the next auto-incrementing step badge number.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `u32` - Next suggested step number (`1, 2, 3...`).
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let session = AnnotationSession::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), 50);
    /// assert_eq!(session.next_step_number(), 1);
    /// ```
    #[must_use]
    pub const fn next_step_number(&self) -> u32 {
        self.next_step_number
    }

    /// Returns whether at least one undo snapshot is available.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `bool` - `true` if [`Self::undo`] can revert a change.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let session = AnnotationSession::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), 50);
    /// assert!(!session.can_undo());
    /// ```
    #[must_use]
    pub fn can_undo(&self) -> bool {
        !self.undo_stack.is_empty()
    }

    /// Returns whether at least one redo snapshot is available.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `bool` - `true` if [`Self::redo`] can reapply a reverted change.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let session = AnnotationSession::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), 50);
    /// assert!(!session.can_redo());
    /// ```
    #[must_use]
    pub fn can_redo(&self) -> bool {
        !self.redo_stack.is_empty()
    }

    /// Returns a serializable [`SessionSnapshot`] containing active items and undo/redo metadata.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * [`SessionSnapshot`] - Current session state summary.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible snapshot builder.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let session = AnnotationSession::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), 50);
    /// assert_eq!(session.snapshot().undo_count, 0);
    /// ```
    #[must_use]
    pub fn snapshot(&self) -> SessionSnapshot {
        SessionSnapshot {
            items: self.items.clone(),
            next_step_number: self.next_step_number,
            undo_count: self.undo_stack.len(),
            redo_count: self.redo_stack.len(),
        }
    }

    /// Validates and appends a new annotation item on top of the Z-order stack, recording an undo point.
    ///
    /// If `kind` is [`AnnotationKind::StepNumber`] with `number == 0`, the session assigns
    /// [`Self::next_step_number`] before validation. The counter advances only after validation succeeds.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `kind` - Annotation primitive to add.
    ///
    /// # Returns
    /// * `CoreResult<u64>` - Assigned unique annotation identifier.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidAnnotation`] if the primitive has invalid geometry or parameters.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, Point2D};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::StepNumber {
    ///     center: Point2D::new(40.0, 40.0),
    ///     number: 0,
    ///     radius: 14.0,
    ///     fill_color: RgbaColor::rgb(220, 40, 40),
    ///     text_color: RgbaColor::white(),
    ///     border_color: None,
    ///     font_size: 16.0,
    /// }).unwrap();
    /// assert_eq!(id, 1);
    /// assert_eq!(session.next_step_number(), 2);
    /// ```
    pub fn add_item(&mut self, mut kind: AnnotationKind) -> CoreResult<u64> {
        if let AnnotationKind::StepNumber { ref mut number, .. } = kind
            && *number == 0
        {
            *number = self.next_step_number;
        }
        validate_annotation(&kind)?;
        self.sync_drag_preview();
        self.record_gesture_mutation();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.items.push(AnnotationItem { id, kind });
        self.recompute_next_step_number();
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let bounds = composite::damage_bounds(&self.items[self.items.len() - 1].kind, cw, ch);
        self.repaint(bounds);
        Ok(id)
    }

    /// Replaces the geometry or style of an existing annotation, recording an undo point.
    /// A step-badge replacement recomputes the next auto number from the badges that remain.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `kind` - Updated annotation primitive.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when updated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidAnnotation`] if `kind` fails validation.
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` does not exist.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, Point2D};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::Line {
    ///     start: Point2D::new(0.0, 0.0),
    ///     end: Point2D::new(10.0, 10.0),
    ///     color: RgbaColor::black(),
    ///     stroke_width: 2.0,
    /// }).unwrap();
    /// session.update_item(id, AnnotationKind::Line {
    ///     start: Point2D::new(5.0, 5.0),
    ///     end: Point2D::new(50.0, 50.0),
    ///     color: RgbaColor::rgb(255, 0, 0),
    ///     stroke_width: 4.0,
    /// }).unwrap();
    /// ```
    pub fn update_item(&mut self, id: u64, kind: AnnotationKind) -> CoreResult<()> {
        validate_annotation(&kind)?;
        self.sync_drag_preview();
        let idx = self.find_index(id)?;
        self.end_gesture();
        self.push_undo_snapshot();
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let old = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.items[idx].kind = kind;
        self.recompute_next_step_number();
        let new_bounds = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.repaint(composite::union_bounds(old, new_bounds));
        Ok(())
    }

    /// Replaces an annotation without pushing an undo snapshot when a gesture is already open.
    ///
    /// Use [`Self::begin_gesture`] before the first coalesced change and [`Self::end_gesture`]
    /// after the burst so the whole style drag lands as one undo step.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `kind` - Updated annotation primitive.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when updated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidAnnotation`] if `kind` fails validation.
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` does not exist.
    ///
    /// # Examples
    /// ```ignore
    /// session.begin_gesture();
    /// session.update_item_coalesced(id, kind)?;
    /// session.end_gesture();
    /// ```
    pub fn update_item_coalesced(&mut self, id: u64, kind: AnnotationKind) -> CoreResult<()> {
        validate_annotation(&kind)?;
        self.sync_drag_preview();
        let idx = self.find_index(id)?;
        self.record_gesture_mutation();
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let old = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.items[idx].kind = kind;
        self.recompute_next_step_number();
        let new_bounds = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.repaint(composite::union_bounds(old, new_bounds));
        Ok(())
    }

    /// Deletes an annotation by `id`, recording an undo point.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Identifier of the annotation to remove.
    ///
    /// # Returns
    /// * `CoreResult<AnnotationItem>` - The removed annotation item.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` is not present.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::MosaicRect {
    ///     x: 10.0, y: 10.0, width: 30.0, height: 30.0, block_size: 8
    /// }).unwrap();
    /// let removed = session.delete_item(id).unwrap();
    /// assert_eq!(removed.id, id);
    /// assert!(session.items().is_empty());
    /// ```
    pub fn delete_item(&mut self, id: u64) -> CoreResult<AnnotationItem> {
        let idx = self.find_index(id)?;
        self.sync_drag_preview();
        self.record_gesture_mutation();
        let removed = self.items.remove(idx);
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let bounds = composite::damage_bounds(&removed.kind, cw, ch);
        self.recompute_next_step_number();
        self.repaint(bounds);
        Ok(removed)
    }

    /// Translates an annotation by `(dx, dy)` pixels.
    ///
    /// A zero delta is ignored and does not record history. While a gesture opened by
    /// [`Self::begin_gesture`] is active, every nonzero move shares one undo snapshot.
    /// While a drag preview for this annotation is active, the composited frame stays unchanged
    /// until [`Self::patch_drag_preview`] or the preview ends.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `dx` - Horizontal translation in pixels.
    /// * `dy` - Vertical translation in pixels.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when moved or when the delta is zero.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` does not exist.
    /// * Returns [`CoreError::InvalidArgument`] if `dx` or `dy` is not finite.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::Rect {
    ///     x: 10.0, y: 20.0, width: 30.0, height: 40.0,
    ///     stroke_color: RgbaColor::black(), stroke_width: 2.0, fill_color: None, line_style: LineStyle::Solid, corner_radius: 0.0,
    /// }).unwrap();
    /// session.begin_gesture();
    /// session.move_item(id, 5.0, -5.0).unwrap();
    /// session.move_item(id, 1.0, 0.0).unwrap();
    /// session.end_gesture();
    /// assert_eq!(session.snapshot().undo_count, 2);
    /// ```
    pub fn move_item(&mut self, id: u64, dx: f32, dy: f32) -> CoreResult<()> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(CoreError::InvalidArgument {
                detail: "move delta must be finite".to_string(),
            });
        }
        let idx = self.find_index(id)?;
        if dx == 0.0 && dy == 0.0 {
            return Ok(());
        }
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let old = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.record_gesture_mutation();
        translate_kind(&mut self.items[idx].kind, dx, dy);
        let preview_owns = self
            .drag_preview
            .as_ref()
            .is_some_and(|preview| preview.id == id);
        if !preview_owns {
            let new_bounds = composite::damage_bounds(&self.items[idx].kind, cw, ch);
            self.repaint(composite::union_bounds(old, new_bounds));
        }
        Ok(())
    }

    /// Opens a pointer-drag undo group.
    ///
    /// The first nonzero [`Self::move_item`] or [`Self::resize_item`] inside the group records
    /// one snapshot. Later changes in the same group do not. Calling this again starts a new
    /// group so a missed [`Self::end_gesture`] cannot merge two drags.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Gesture flags updated in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(40, 40, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::BlurRect {
    ///     x: 1.0, y: 1.0, width: 10.0, height: 10.0, radius: 4,
    /// }).unwrap();
    /// session.begin_gesture();
    /// session.move_item(id, 2.0, 0.0).unwrap();
    /// session.end_gesture();
    /// ```
    pub fn begin_gesture(&mut self) {
        self.gesture_open = true;
        self.gesture_recorded = false;
    }

    /// Closes the pointer-drag undo group opened by [`Self::begin_gesture`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Gesture flags cleared.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(40, 40, RgbaColor::white()).unwrap(), 50);
    /// session.begin_gesture();
    /// session.end_gesture();
    /// assert!(!session.can_undo());
    /// ```
    pub fn end_gesture(&mut self) {
        self.gesture_open = false;
        self.gesture_recorded = false;
    }

    /// Resizes an annotation (or moves an endpoint for lines/arrows) using a [`ResizeHandle`], recording an undo point.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `handle` - Active handle being dragged (for `Line`/`Arrow`, `TopLeft`/`Left` moves `start` and `BottomRight`/`Right` moves `end`).
    /// * `dx` - Horizontal delta in pixels.
    /// * `dy` - Vertical delta in pixels.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when updated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` does not exist.
    /// * Returns [`CoreError::InvalidArgument`] if `dx` or `dy` is not finite.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::capture_math::ResizeHandle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::Rect {
    ///     x: 10.0, y: 10.0, width: 20.0, height: 20.0,
    ///     stroke_color: RgbaColor::black(), stroke_width: 2.0, fill_color: None, line_style: LineStyle::Solid, corner_radius: 0.0,
    /// }).unwrap();
    /// session.resize_item(id, ResizeHandle::BottomRight, 15.0, 10.0).unwrap();
    /// ```
    pub fn resize_item(
        &mut self,
        id: u64,
        handle: ResizeHandle,
        dx: f32,
        dy: f32,
    ) -> CoreResult<()> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(CoreError::InvalidArgument {
                detail: "resize delta must be finite".to_string(),
            });
        }
        let idx = self.find_index(id)?;
        self.sync_drag_preview();
        if dx == 0.0 && dy == 0.0 {
            return Ok(());
        }
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let old = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.record_gesture_mutation();
        if handle == ResizeHandle::Move {
            translate_kind(&mut self.items[idx].kind, dx, dy);
        } else {
            resize_kind(&mut self.items[idx].kind, handle, dx, dy);
        }
        let new_bounds = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.repaint(composite::union_bounds(old, new_bounds));
        Ok(())
    }

    /// Reorders an annotation in the Z-order layer stack, recording an undo point if its position changes.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `op` - Desired [`LayerOrderOp`].
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` if the annotation exists.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` does not exist.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LayerOrderOp};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let a = session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, radius: 4 }).unwrap();
    /// let b = session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, radius: 4 }).unwrap();
    /// session.reorder_item(a, LayerOrderOp::BringToFront).unwrap();
    /// assert_eq!(session.items()[1].id, a);
    /// assert_eq!(session.items()[0].id, b);
    /// ```
    pub fn reorder_item(&mut self, id: u64, op: LayerOrderOp) -> CoreResult<()> {
        let idx = self.find_index(id)?;
        let len = self.items.len();
        let target = match op {
            LayerOrderOp::BringForward => (idx + 1).min(len.saturating_sub(1)),
            LayerOrderOp::SendBackward => idx.saturating_sub(1),
            LayerOrderOp::BringToFront => len.saturating_sub(1),
            LayerOrderOp::SendToBack => 0,
        };
        if target == idx {
            return Ok(());
        }
        self.sync_drag_preview();
        self.end_gesture();
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let bounds = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.push_undo_snapshot();
        let item = self.items.remove(idx);
        self.items.insert(target, item);
        self.repaint(bounds);
        Ok(())
    }

    /// Performs top-most-first hit testing against all annotations at pixel coordinate `(x, y)`.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `x` - Query X coordinate in image pixels.
    /// * `y` - Query Y coordinate in image pixels.
    /// * `tolerance` - Extra hit tolerance in pixels (clamped to `>= 2.0`).
    ///
    /// # Returns
    /// * `Option<u64>` - Identifier of the top-most annotation hit, or `None`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible geometric query.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, Point2D};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::StepNumber {
    ///     center: Point2D::new(50.0, 50.0), number: 1, radius: 12.0,
    ///     fill_color: RgbaColor::black(), text_color: RgbaColor::white(),
    ///     border_color: None, font_size: 14.0,
    /// }).unwrap();
    /// assert_eq!(session.hit_test(52.0, 50.0, 4.0), Some(id));
    /// assert_eq!(session.hit_test(5.0, 5.0, 4.0), None);
    /// ```
    #[must_use]
    pub fn hit_test(&self, x: f32, y: f32, tolerance: f32) -> Option<u64> {
        let tol = tolerance.max(2.0);
        for item in self.items.iter().rev() {
            if hit_test_kind(&item.kind, x, y, tol) {
                return Some(item.id);
            }
        }
        None
    }

    /// Returns the resize handle under `(x, y)` for the selected annotation.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Target annotation identifier.
    /// * `x` - Query X in image pixels.
    /// * `y` - Query Y in image pixels.
    /// * `viewport_scale` - Canvas zoom factor (image pixels per screen point).
    ///
    /// # Returns
    /// * `Option<ResizeHandle>` - Hit handle, or `None` when `id` is absent or no handle is nearby.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let handle = session.hit_test_handle(id, 20.0, 20.0, 1.0);
    /// ```
    #[must_use]
    pub fn hit_test_handle(
        &self,
        id: u64,
        x: f32,
        y: f32,
        viewport_scale: f32,
    ) -> Option<ResizeHandle> {
        let item = self.items.iter().find(|item| item.id == id)?;
        hit_test_handle(&item.kind, x, y, viewport_scale)
    }

    /// Returns a restyled copy of one annotation.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Target annotation identifier.
    /// * `color` - New stroke or fill color.
    /// * `stroke_width` - New stroke width in pixels.
    /// * `line_style` - Solid or dashed stroke style.
    ///
    /// # Returns
    /// * `CoreResult<AnnotationKind>` - Restyled annotation kind.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] when `id` is absent.
    ///
    /// # Examples
    /// ```ignore
    /// let restyled = session.update_selected_style(id, RgbaColor::red(), 4.0, LineStyle::Solid)?;
    /// ```
    pub fn update_selected_style(
        &self,
        id: u64,
        color: RgbaColor,
        stroke_width: f32,
        line_style: LineStyle,
    ) -> CoreResult<AnnotationKind> {
        let item = self
            .items
            .iter()
            .find(|item| item.id == id)
            .ok_or(CoreError::AnnotationNotFound { id })?;
        Ok(Self::restyle_kind(item.kind.clone(), color, stroke_width, line_style))
    }

/// Applies stroke color, width, and dash style to one annotation kind.
fn restyle_kind(
    mut kind: AnnotationKind,
    color: RgbaColor,
    stroke_width: f32,
    line_style: LineStyle,
) -> AnnotationKind {
    match &mut kind {
        AnnotationKind::Rect {
            stroke_color,
            stroke_width: sw,
            line_style: ls,
            ..
        }
        | AnnotationKind::Ellipse {
            stroke_color,
            stroke_width: sw,
            line_style: ls,
            ..
        } => {
            *stroke_color = color;
            *sw = stroke_width;
            *ls = line_style;
        }
        AnnotationKind::Line {
            color: c,
            stroke_width: sw,
            line_style: ls,
            ..
        }
        | AnnotationKind::Arrow {
            color: c,
            stroke_width: sw,
            line_style: ls,
            ..
        } => {
            *c = color;
            *sw = stroke_width;
            *ls = line_style;
        }
        AnnotationKind::Pen {
            color: c,
            stroke_width: sw,
            ..
        }
        | AnnotationKind::Highlighter {
            color: c,
            stroke_width: sw,
            ..
        } => {
            *c = color;
            *sw = stroke_width;
        }
        AnnotationKind::StepNumber {
            fill_color,
            text_color,
            border_color,
            ..
        } => {
            *fill_color = color;
            *text_color = RgbaColor::white();
            *border_color = Some(RgbaColor::white());
        }
        AnnotationKind::Text { text_color, .. } => {
            *text_color = color;
        }
        _ => {}
    }
    kind
}

    /// Returns the FastStone-style [`SelectionOutline`] for one annotation by `id`.
    ///
    /// Straight lines and arrows yield [`SelectionOutline::Line`] along `start -> end` so native
    /// shells render a black dashed segment rather than an axis-aligned rectangle; all other
    /// primitives yield a padded [`SelectionOutline::Rect`].
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Annotation identifier.
    ///
    /// # Returns
    /// * `Option<SelectionOutline>` - Geometric selection indicator, or `None` when `id` is absent.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible lookup.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{
    ///     AnnotationKind, AnnotationSession, LineStyle, Point2D, SelectionOutline,
    /// };
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(60, 40, RgbaColor::white()).unwrap(), 50);
    /// let rect_id = session.add_item(AnnotationKind::Rect {
    ///     x: 10.0, y: 10.0, width: 30.0, height: 20.0,
    ///     stroke_color: RgbaColor::black(), stroke_width: 3.0,
    ///     fill_color: None, line_style: LineStyle::Solid, corner_radius: 0.0,
    /// }).unwrap();
    /// assert_eq!(
    ///     session.selection_outline(rect_id),
    ///     Some(SelectionOutline::Rect { x: 5, y: 5, w: 40, h: 30 })
    /// );
    /// let line_id = session.add_item(AnnotationKind::Line {
    ///     start: Point2D::new(4.0, 6.0), end: Point2D::new(40.0, 30.0),
    ///     color: RgbaColor::black(), stroke_width: 2.0,
    /// }).unwrap();
    /// assert_eq!(
    ///     session.selection_outline(line_id),
    ///     Some(SelectionOutline::Line { start: Point2D::new(4.0, 6.0), end: Point2D::new(40.0, 30.0) })
    /// );
    /// ```
    #[must_use]
    pub fn selection_outline(&self, id: u64) -> Option<SelectionOutline> {
        self.items
            .iter()
            .find(|item| item.id == id)
            .map(|item| match item.kind {
                AnnotationKind::Line { start, end, .. }
                | AnnotationKind::Arrow { start, end, .. } => SelectionOutline::Line { start, end },
                _ => {
                    let (x0, y0, x1, y1) = composite::annotation_bounds(&item.kind);
                    SelectionOutline::Rect {
                        x: x0,
                        y: y0,
                        w: (x1 - x0).max(0),
                        h: (y1 - y0).max(0),
                    }
                }
            })
    }

    /// Reverts the most recent editing mutation (including crop, rotation, or flip) if one exists.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `bool` - `true` if state was restored from the undo stack; `false` if undo stack was empty.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(50, 50, RgbaColor::white()).unwrap(), 50);
    /// session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, radius: 4 }).unwrap();
    /// assert!(session.undo());
    /// assert!(session.items().is_empty());
    /// ```
    pub fn undo(&mut self) -> bool {
        self.end_gesture();
        let Some(previous) = self.undo_stack.pop_back() else {
            return false;
        };
        self.drag_preview = None;
        let base_changed = !std::sync::Arc::ptr_eq(&self.base_image, &previous.base_image);
        let current_base = std::mem::replace(&mut self.base_image, previous.base_image);
        let restored = std::sync::Arc::try_unwrap(previous.items)
            .unwrap_or_else(|shared| shared.as_ref().clone());
        let current_items = std::mem::replace(&mut self.items, restored);
        if self.redo_stack.len() >= self.max_history {
            let _ = self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(HistorySnapshot {
            base_image: current_base,
            items: std::sync::Arc::new(current_items),
        });
        self.recompute_next_step_number();
        if base_changed {
            self.composite = CompositeFrame::new(self.base_image.as_ref());
        }
        self.rebuild_composite();
        true
    }

    /// Reapplies the most recently undone editing mutation (including crop, rotation, or flip) if one exists.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `bool` - `true` if state was restored from the redo stack; `false` if redo stack was empty.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(50, 50, RgbaColor::white()).unwrap(), 50);
    /// session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, radius: 4 }).unwrap();
    /// assert!(session.undo());
    /// assert!(session.redo());
    /// assert_eq!(session.items().len(), 1);
    /// ```
    pub fn redo(&mut self) -> bool {
        self.end_gesture();
        let Some(next) = self.redo_stack.pop_back() else {
            return false;
        };
        self.drag_preview = None;
        let base_changed = !std::sync::Arc::ptr_eq(&self.base_image, &next.base_image);
        let current_base = std::mem::replace(&mut self.base_image, next.base_image);
        let restored =
            std::sync::Arc::try_unwrap(next.items).unwrap_or_else(|shared| shared.as_ref().clone());
        let current_items = std::mem::replace(&mut self.items, restored);
        if self.undo_stack.len() >= self.max_history {
            let _ = self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(HistorySnapshot {
            base_image: current_base,
            items: std::sync::Arc::new(current_items),
        });
        self.recompute_next_step_number();
        if base_changed {
            self.composite = CompositeFrame::new(self.base_image.as_ref());
        }
        self.rebuild_composite();
        true
    }

    /// Returns the cached composite. Mutations keep that frame current.
    ///
    /// Sensitive redactions (`MosaicRect`, `MosaicBrush`, `BlurRect`, `BlurBrush`) overwrite
    /// underlying pixels irreversibly in the returned bitmap.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * [`RgbaImage`] - Composited output RGBA8 image ready for display, copy, or export.
    ///
    /// # Errors / Exceptions
    /// * None. All stored items are validated upon insertion.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(64, 64, RgbaColor::white()).unwrap(), 50);
    /// session.add_item(AnnotationKind::Rect {
    ///     x: 8.0, y: 8.0, width: 40.0, height: 40.0,
    ///     stroke_color: RgbaColor::rgb(255, 0, 0), stroke_width: 4.0,
    ///     fill_color: None, line_style: LineStyle::Solid, corner_radius: 4.0,
    /// }).unwrap();
    /// let out = session.render_composited();
    /// assert_eq!(out.pixel(28, 8), Some(RgbaColor::rgb(255, 0, 0)));
    /// ```
    #[must_use]
    pub fn render_composited(&self) -> RgbaImage {
        self.composite.image().clone()
    }

    /// Records one undo snapshot for a pointer gesture, or one snapshot per call when no gesture is open.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Updates history queues in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible history recording.
    ///
    /// # Examples
    /// ```ignore
    /// self.record_gesture_mutation();
    /// ```
    fn record_gesture_mutation(&mut self) {
        if self.gesture_open {
            if !self.gesture_recorded {
                self.push_undo_snapshot();
                self.gesture_recorded = true;
            }
        } else {
            self.push_undo_snapshot();
        }
    }

    /// Saves a shared snapshot of `self.items` onto the bounded undo stack and clears the redo stack.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Updates history queues in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible history recording.
    ///
    /// # Examples
    /// ```ignore
    /// self.push_undo_snapshot();
    /// ```
    pub(super) fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= self.max_history {
            let _ = self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(HistorySnapshot {
            base_image: std::sync::Arc::clone(&self.base_image),
            items: std::sync::Arc::new(self.items.clone()),
        });
        self.redo_stack.clear();
    }

    /// Finds the vector index of an annotation by `id`.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Annotation identifier to look up.
    ///
    /// # Returns
    /// * `CoreResult<usize>` - Index inside `self.items`.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` is absent.
    ///
    /// # Examples
    /// ```ignore
    /// let idx = self.find_index(id)?;
    /// ```
    fn find_index(&self, id: u64) -> CoreResult<usize> {
        self.items
            .iter()
            .position(|it| it.id == id)
            .ok_or(CoreError::AnnotationNotFound { id })
    }

    /// Updates `next_step_number` to one past the highest remaining step badge.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Synchronizes `self.next_step_number`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible recomputation.
    ///
    /// # Examples
    /// ```ignore
    /// self.recompute_next_step_number();
    /// ```
    pub(super) fn recompute_next_step_number(&mut self) {
        let max_num = self
            .items
            .iter()
            .filter_map(|it| match it.kind {
                AnnotationKind::StepNumber { number, .. } => Some(number),
                _ => None,
            })
            .max()
            .unwrap_or(0);
        self.next_step_number = max_num.saturating_add(1);
    }
}
