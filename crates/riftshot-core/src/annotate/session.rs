//! Stateful `AnnotationSession` with bounded 50-step Undo/Redo history stack and Z-order management.

use std::collections::VecDeque;

use crate::capture_math::ResizeHandle;
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

use super::composite::{self, CompositeFrame};
use super::drag::DragPreview;
use super::geometry::{
    hit_test_handle, hit_test_kind, hollow_interior_only, resize_kind, translate_kind,
    validate_annotation,
};
use super::{AnnotationItem, AnnotationKind, DEFAULT_MAX_HISTORY, LayerOrderOp, SessionSnapshot};

/// Reference-counted base bitmap + vector item list stored in Undo/Redo stacks.
#[derive(Debug, Clone)]
pub(super) struct HistorySnapshot {
    pub(super) base_image: std::sync::Arc<RgbaImage>,
    pub(super) items: std::sync::Arc<Vec<AnnotationItem>>,
    pub(super) revision: u64,
}

/// Stateful annotation editing session. The base bitmap and undo snapshots are reference-counted, so cloning the session does not copy those buffers.
#[derive(Debug, Clone)]
pub struct AnnotationSession {
    pub(super) base_image: std::sync::Arc<RgbaImage>,
    pub(super) composite: CompositeFrame,
    pub(super) items: Vec<AnnotationItem>,
    pub(super) next_id: u64,
    pub(super) next_step_number: u32,
    pub(super) revision: u64,
    pub(super) next_revision: u64,
    pub(super) undo_stack: VecDeque<HistorySnapshot>,
    pub(super) redo_stack: VecDeque<HistorySnapshot>,
    /// When true, the next mutation records one undo snapshot and later ones do not.
    pub(super) gesture_open: bool,
    /// True after the open gesture has already recorded its undo snapshot.
    pub(super) gesture_recorded: bool,
    pub(super) max_history: usize,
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
            revision: 0,
            next_revision: 1,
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

    /// Returns the content revision identifier for the current session state.
    ///
    /// Starts at `0`, advances on every actual mutation, and restores the saved snapshot's revision on
    /// [`Self::undo`] / [`Self::redo`] so undoing back to a saved state returns the exact clean revision.
    /// Later writes inside an open [`Self::begin_gesture`] group also advance the revision while
    /// keeping one undo step, so a Copy or Save taken mid-drag does not hide later movement.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    ///
    /// # Returns
    /// * `u64` - Revision identifier for the current document state.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(32, 32, RgbaColor::white()).unwrap(), 50);
    /// assert_eq!(session.revision(), 0);
    /// session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 8.0, height: 8.0, radius: 4 }).unwrap();
    /// assert_ne!(session.revision(), 0);
    /// assert!(session.undo());
    /// assert_eq!(session.revision(), 0);
    /// ```
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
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
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle, Point2D};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::Line {
    ///     start: Point2D::new(0.0, 0.0),
    ///     end: Point2D::new(10.0, 10.0),
    ///     color: RgbaColor::black(),
    ///     stroke_width: 2.0,
    ///     line_style: LineStyle::Solid,
    /// }).unwrap();
    /// session.update_item(id, AnnotationKind::Line {
    ///     start: Point2D::new(5.0, 5.0),
    ///     end: Point2D::new(50.0, 50.0),
    ///     color: RgbaColor::rgb(255, 0, 0),
    ///     stroke_width: 4.0,
    ///     line_style: LineStyle::Dashed,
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
    /// after the burst so the whole style drag lands as one undo step. An identical replacement
    /// is ignored and does not advance [`Self::revision`]. Later actual replacements inside the
    /// open gesture still advance the revision.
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
        if self.items[idx].kind == kind {
            return Ok(());
        }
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
    /// one snapshot. Later actual changes in the same group keep that snapshot and still advance
    /// [`Self::revision`]. Calling this again starts a new group so a missed [`Self::end_gesture`]
    /// cannot merge two drags.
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
    /// A zero delta, or a nonzero delta that clamping leaves unchanged, is ignored and does not
    /// record history or advance [`Self::revision`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `handle` - Active handle being dragged (for `Line`/`Arrow`, `TopLeft`/`Left` moves `start` and `BottomRight`/`Right` moves `end`).
    /// * `dx` - Horizontal delta in pixels.
    /// * `dy` - Vertical delta in pixels.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when updated or when the resize leaves the annotation unchanged.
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
        let mut next = self.items[idx].kind.clone();
        if handle == ResizeHandle::Move {
            translate_kind(&mut next, dx, dy);
        } else {
            resize_kind(&mut next, handle, dx, dy);
            clamp_callout_tail_to_image(
                &mut next,
                handle,
                self.base_image.width(),
                self.base_image.height(),
            );
        }
        if next == self.items[idx].kind {
            return Ok(());
        }
        let (cw, ch) = (
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        let old = composite::damage_bounds(&self.items[idx].kind, cw, ch);
        self.record_gesture_mutation();
        self.items[idx].kind = next;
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
    /// * `Option<u64>` - Identifier of the top-most specific hit, or the top-most hollow interior if nothing more specific is under the point.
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
        let mut hollow_hit = None;
        for item in self.items.iter().rev() {
            if !hit_test_kind(&item.kind, x, y, tol) {
                continue;
            }
            if hollow_interior_only(&item.kind, x, y, tol) {
                if hollow_hit.is_none() {
                    hollow_hit = Some(item.id);
                }
                continue;
            }
            return Some(item.id);
        }
        hollow_hit
    }

    /// Returns the nearest resize handle under `(x, y)` for the selected annotation.
    ///
    /// When handle hit squares overlap, the closest handle center wins.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Target annotation identifier.
    /// * `x` - Query X in image pixels.
    /// * `y` - Query Y in image pixels.
    /// * `viewport_scale` - Canvas zoom factor (image pixels per screen point).
    ///
    /// # Returns
    /// * `Option<ResizeHandle>` - Nearest hit handle, or `None` when `id` is absent or no handle is nearby.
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

    /// Synchronizes `next_id`, `next_step_number`, and rebuilds the `CompositeFrame` after bulk item or canvas replacement.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session whose `base_image` and `items` were just updated.
    ///
    /// # Returns
    /// * `()` - Advances `next_id` past all existing items and repaints the composited image buffer.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// session.finalize_bulk_transform();
    /// ```
    pub(super) fn finalize_bulk_transform(&mut self) {
        let max_id = self.items.iter().map(|it| it.id).max().unwrap_or(0);
        self.next_id = self.next_id.max(max_id.saturating_add(1));
        self.composite = CompositeFrame::new(self.base_image.as_ref());
        self.recompute_next_step_number();
        self.rebuild_composite();
    }
}

/// Keeps a dragged callout tail tip on the screenshot.
///
/// # Arguments
/// * `kind` - Annotation after a handle resize.
/// * `handle` - Handle that was dragged.
/// * `width` - Screenshot width in pixels.
/// * `height` - Screenshot height in pixels.
///
/// # Returns
/// * `()` - Clamps `tail_tip` to `0..=width` and `0..=height` for a callout tail drag.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clamp_callout_tail_to_image(&mut kind, ResizeHandle::LineStart, 100, 80);
/// ```
fn clamp_callout_tail_to_image(
    kind: &mut AnnotationKind,
    handle: ResizeHandle,
    width: u32,
    height: u32,
) {
    if handle != ResizeHandle::LineStart {
        return;
    }
    if let AnnotationKind::Callout { tail_tip, .. } = kind {
        tail_tip.x = tail_tip.x.clamp(0.0, width as f32);
        tail_tip.y = tail_tip.y.clamp(0.0, height as f32);
    }
}
