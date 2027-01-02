//! Undo/Redo history stack, composited rendering, and internal mutation helpers for [`AnnotationSession`].

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

use super::AnnotationKind;
use super::composite::CompositeFrame;
use super::session::{AnnotationSession, HistorySnapshot};

impl AnnotationSession {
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
        let current_revision = std::mem::replace(&mut self.revision, previous.revision);
        if self.redo_stack.len() >= self.max_history {
            let _ = self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(HistorySnapshot {
            base_image: current_base,
            items: std::sync::Arc::new(current_items),
            revision: current_revision,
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
        let current_revision = std::mem::replace(&mut self.revision, next.revision);
        if self.undo_stack.len() >= self.max_history {
            let _ = self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(HistorySnapshot {
            base_image: current_base,
            items: std::sync::Arc::new(current_items),
            revision: current_revision,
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
    /// underlying pixels irreversibly in the returned bitmap. Mosaic cells are opaque
    /// tiles from a fixed grid pattern, not a statistic of the pixels they cover.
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
    /// Later actual writes inside an open gesture keep that single undo snapshot and still advance
    /// [`AnnotationSession::revision`] so a Copy or Save taken mid-drag does not hide later movement.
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
    pub(super) fn record_gesture_mutation(&mut self) {
        if self.gesture_open {
            if !self.gesture_recorded {
                self.push_undo_snapshot();
                self.gesture_recorded = true;
            } else {
                self.advance_revision();
            }
        } else {
            self.push_undo_snapshot();
        }
    }

    /// Advances the live revision without pushing another undo snapshot.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Updates `revision` and `next_revision` in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible counter update.
    ///
    /// # Examples
    /// ```ignore
    /// self.advance_revision();
    /// ```
    fn advance_revision(&mut self) {
        self.revision = self.next_revision;
        self.next_revision = self.next_revision.saturating_add(1);
        self.redo_stack.clear();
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
            revision: self.revision,
        });
        self.revision = self.next_revision;
        self.next_revision = self.next_revision.saturating_add(1);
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
    pub(super) fn find_index(&self, id: u64) -> CoreResult<usize> {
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
