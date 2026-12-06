//! Dirty-rectangle preview for dragging one annotation on the shared composite frame.
//!
//! Each move restores the damaged rectangle from the base image and redraws every
//! annotation that touches that rectangle.

use super::composite::{self, CompositeFrame, damage_bounds};
use super::{AnnotationItem, AnnotationSession};
use crate::image_buf::RgbaImage;

/// Exclusive pixel rectangle of a drag preview update, plus tightly packed RGBA8 pixels.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DragPatch {
    /// Left edge in image pixels.
    pub x: i32,
    /// Top edge in image pixels.
    pub y: i32,
    /// Patch width in pixels. `0` means nothing visible changed.
    pub width: u32,
    /// Patch height in pixels. `0` means nothing visible changed.
    pub height: u32,
    /// Row-major RGBA8 bytes, `width * height * 4` long. Empty when either dimension is `0`.
    pub rgba: Vec<u8>,
}

/// Identity of the annotation being dragged, plus the last damage rectangle.
#[derive(Debug, Clone)]
pub(super) struct DragPreview {
    pub(super) index: usize,
    pub(super) id: u64,
    /// Previous damage bounds as `(x0, y0, x1, y1)`, exclusive.
    pub(super) prev: (i32, i32, i32, i32),
}

/// Records which annotation a drag will patch. The session frame is already composited.
///
/// # Arguments
/// * `items` - Annotations in bottom-to-top order.
/// * `id` - Annotation that will be translated.
/// * `canvas_w` - Canvas width in pixels.
/// * `canvas_h` - Canvas height in pixels.
///
/// # Returns
/// * `Option<DragPreview>` - `None` when `id` is absent.
///
/// # Errors / Exceptions
/// * None. Missing ids return `None`.
///
/// # Examples
/// ```ignore
/// let preview = begin_preview(session.items(), id, 800, 600);
/// ```
pub(super) fn begin_preview(
    items: &[AnnotationItem],
    id: u64,
    canvas_w: i32,
    canvas_h: i32,
) -> Option<DragPreview> {
    let index = items.iter().position(|item| item.id == id)?;
    Some(DragPreview {
        index,
        id,
        prev: damage_bounds(&items[index].kind, canvas_w, canvas_h),
    })
}

/// Restores the damaged rectangle on the shared frame and redraws annotations that touch it.
///
/// Call after the dragged item's geometry has already changed.
///
/// # Arguments
/// * `frame` - Session composite. Same dimensions as `base`.
/// * `base` - Unmodified screenshot.
/// * `items` - Current annotations in bottom-to-top order.
/// * `preview` - Preview created by [`begin_preview`] for the same item.
///
/// # Returns
/// * `Option<DragPatch>` - Pixels that differ from the previous frame, or `None` if the preview
///   no longer matches `items`.
///
/// # Errors / Exceptions
/// * None. A stale preview returns `None`.
///
/// # Examples
/// ```ignore
/// let patch = patch_preview(frame, base, session.items(), preview);
/// ```
pub(super) fn patch_preview(
    frame: &mut CompositeFrame,
    base: &RgbaImage,
    items: &[AnnotationItem],
    preview: &mut DragPreview,
) -> Option<DragPatch> {
    if preview.index >= items.len() || items[preview.index].id != preview.id {
        return None;
    }
    let new_bounds = damage_bounds(
        &items[preview.index].kind,
        base.width() as i32,
        base.height() as i32,
    );
    let clipped = composite::patch_frame(
        frame,
        base,
        items,
        composite::union_bounds(preview.prev, new_bounds),
    );
    preview.prev = new_bounds;
    Some(extract_patch(frame.image(), clipped))
}

/// Copies the clipped exclusive rectangle `(x0, y0, x1, y1)` out of `frame` into a [`DragPatch`].
///
/// # Arguments
/// * `frame` - Full composited RGBA8 frame.
/// * `rect` - Clipped exclusive pixel bounds `(x0, y0, x1, y1)`.
///
/// # Returns
/// * [`DragPatch`] - Packed RGBA8 patch (zero-sized when `rect` is empty).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let patch = extract_patch(&frame, (0, 0, 16, 16));
/// ```
fn extract_patch(frame: &RgbaImage, rect: (i32, i32, i32, i32)) -> DragPatch {
    let (x0, y0, x1, y1) = rect;
    if x1 <= x0 || y1 <= y0 {
        return DragPatch {
            x: 0,
            y: 0,
            width: 0,
            height: 0,
            rgba: Vec::new(),
        };
    }
    let width = (x1 - x0) as u32;
    let height = (y1 - y0) as u32;
    let row_bytes = width as usize * 4;
    let stride = frame.width() as usize * 4;
    let src = frame.as_bytes();
    let mut rgba = vec![0_u8; row_bytes * height as usize];
    for row in 0..height as usize {
        let start = (y0 as usize + row) * stride + x0 as usize * 4;
        let dst = row * row_bytes;
        rgba[dst..dst + row_bytes].copy_from_slice(&src[start..start + row_bytes]);
    }
    DragPatch {
        x: x0,
        y: y0,
        width,
        height,
        rgba,
    }
}

impl AnnotationSession {
    /// Paints a drag that was not patched, then drops the preview.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - The composited frame matches `items` for the previewed annotation.
    ///
    /// # Errors / Exceptions
    /// * None. A preview whose index no longer matches its id rebuilds the whole frame.
    ///
    /// # Examples
    /// ```ignore
    /// session.sync_drag_preview();
    /// ```
    pub(super) fn sync_drag_preview(&mut self) {
        let Some(preview) = self.drag_preview.take() else {
            return;
        };
        let Some(item) = self.items.get(preview.index) else {
            self.repaint(preview.prev);
            return;
        };
        if item.id != preview.id {
            self.rebuild_composite();
            return;
        }
        let now = damage_bounds(
            &item.kind,
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        if now != preview.prev {
            self.repaint(composite::union_bounds(preview.prev, now));
        }
    }

    /// Builds a cached underlay so later selection moves can patch one annotation.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Annotation that will be dragged.
    ///
    /// # Returns
    /// * `bool` - `true` when the preview is ready.
    ///
    /// # Errors / Exceptions
    /// * None. An unknown `id` returns `false`.
    ///
    /// # Examples
    /// ```ignore
    /// session.begin_drag_preview(id);
    /// session.move_item(id, 4.0, 0.0).unwrap();
    /// let patch = session.patch_drag_preview().unwrap();
    /// session.end_drag_preview();
    /// ```
    pub fn begin_drag_preview(&mut self, id: u64) -> bool {
        self.sync_drag_preview();
        self.drag_preview = begin_preview(
            &self.items,
            id,
            self.base_image.width() as i32,
            self.base_image.height() as i32,
        );
        self.drag_preview.is_some()
    }

    /// Patches the drag frame after [`Self::move_item`] and returns the changed pixels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `Option<DragPatch>` - Dirty rectangle, or `None` when no preview is active.
    ///
    /// # Errors / Exceptions
    /// * None. A missing or stale preview returns `None`.
    ///
    /// # Examples
    /// ```ignore
    /// let patch = session.patch_drag_preview().unwrap();
    /// assert!(patch.width > 0);
    /// ```
    pub fn patch_drag_preview(&mut self) -> Option<DragPatch> {
        let mut preview = self.drag_preview.take()?;
        let patch = patch_preview(
            &mut self.composite,
            self.base_image.as_ref(),
            &self.items,
            &mut preview,
        );
        if patch.is_none() {
            self.rebuild_composite();
            return None;
        }
        self.drag_preview = Some(preview);
        patch
    }

    /// Drops the drag preview after painting any move that was not patched yet.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Preview storage cleared.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// session.end_drag_preview();
    /// ```
    pub fn end_drag_preview(&mut self) {
        self.sync_drag_preview();
    }

    /// Repaints annotations that touch `dirty`, restoring those pixels from the base image first.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `dirty` - Damaged rectangle as `(x0, y0, x1, y1)`, exclusive.
    ///
    /// # Returns
    /// * `()` - Updates the cached composite in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// self.repaint(bounds);
    /// ```
    pub(super) fn repaint(&mut self, dirty: (i32, i32, i32, i32)) {
        composite::patch_frame(
            &mut self.composite,
            self.base_image.as_ref(),
            &self.items,
            dirty,
        );
    }

    /// Rebuilds the composite from the base image and every annotation.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `()` - Replaces the cached composite.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// self.rebuild_composite();
    /// ```
    pub(super) fn rebuild_composite(&mut self) {
        composite::rebuild(&mut self.composite, self.base_image.as_ref(), &self.items);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::{AnnotationKind, AnnotationSession, LineStyle, Point2D};
    use crate::image_buf::RgbaColor;

    /// Blits a [`DragPatch`] back onto `dst` at `(patch.x, patch.y)` for test verification.
    ///
    /// # Arguments
    /// * `dst` - Mutable accumulated frame buffer.
    /// * `patch` - Dirty-rectangle patch emitted by [`AnnotationSession::patch_drag_preview`].
    ///
    /// # Returns
    /// * `()` - Overwrites the patched sub-rectangle in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// paint_patch(&mut accum, &patch);
    /// ```
    fn paint_patch(dst: &mut RgbaImage, patch: &DragPatch) {
        if patch.width == 0 || patch.height == 0 {
            return;
        }
        let row_bytes = patch.width as usize * 4;
        let stride = dst.width() as usize * 4;
        let bytes = dst.as_bytes_mut();
        for row in 0..patch.height as usize {
            let src = row * row_bytes;
            let dst_at = (patch.y as usize + row) * stride + patch.x as usize * 4;
            bytes[dst_at..dst_at + row_bytes].copy_from_slice(&patch.rgba[src..src + row_bytes]);
        }
    }

    #[test]
    fn drag_patch_matches_full_composite() {
        let mut session = AnnotationSession::new(
            RgbaImage::filled(100, 80, RgbaColor::rgb(240, 240, 240)).unwrap(),
            8,
        );
        session
            .add_item(AnnotationKind::BlurRect {
                x: 2.0,
                y: 2.0,
                width: 40.0,
                height: 30.0,
                radius: 4,
            })
            .unwrap();
        let moving = session
            .add_item(AnnotationKind::Rect {
                x: 18.0,
                y: 16.0,
                width: 24.0,
                height: 20.0,
                stroke_color: RgbaColor::rgb(220, 40, 40),
                stroke_width: 3.0,
                fill_color: Some(RgbaColor::new(220, 40, 40, 90)),
                line_style: LineStyle::Solid,
                corner_radius: 2.0,
            })
            .unwrap();
        session
            .add_item(AnnotationKind::Rect {
                x: 36.0,
                y: 14.0,
                width: 22.0,
                height: 18.0,
                stroke_color: RgbaColor::rgb(20, 90, 220),
                stroke_width: 2.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            })
            .unwrap();
        session
            .add_item(AnnotationKind::Arrow {
                start: Point2D::new(70.0, 50.0),
                end: Point2D::new(92.0, 68.0),
                color: RgbaColor::rgb(20, 140, 60),
                stroke_width: 3.0,
                line_style: LineStyle::Solid,
                head_length: 12.0,
                head_width: 10.0,
            })
            .unwrap();

        assert!(session.begin_drag_preview(moving));
        let mut accum = session.render_composited();
        session.move_item(moving, 15.0, 8.0).unwrap();
        paint_patch(&mut accum, &session.patch_drag_preview().unwrap());
        session.move_item(moving, 4.0, -3.0).unwrap();
        paint_patch(&mut accum, &session.patch_drag_preview().unwrap());
        assert_eq!(accum.as_bytes(), session.render_composited().as_bytes());
        session.end_drag_preview();
        assert!(session.patch_drag_preview().is_none());
    }

    #[test]
    fn end_drag_without_patch_matches_direct_move() {
        let kind = AnnotationKind::Rect {
            x: 8.0,
            y: 8.0,
            width: 20.0,
            height: 16.0,
            stroke_color: RgbaColor::rgb(20, 90, 220),
            stroke_width: 2.0,
            fill_color: None,
            line_style: LineStyle::Solid,
            corner_radius: 0.0,
        };
        let mut dragged = AnnotationSession::new(
            RgbaImage::filled(80, 60, RgbaColor::rgb(240, 240, 240)).unwrap(),
            8,
        );
        let id = dragged.add_item(kind.clone()).unwrap();
        assert!(dragged.begin_drag_preview(id));
        dragged.move_item(id, 18.0, 6.0).unwrap();
        dragged.end_drag_preview();

        let mut direct = AnnotationSession::new(
            RgbaImage::filled(80, 60, RgbaColor::rgb(240, 240, 240)).unwrap(),
            8,
        );
        let direct_id = direct.add_item(kind).unwrap();
        direct.move_item(direct_id, 18.0, 6.0).unwrap();
        assert_eq!(
            dragged.render_composited().as_bytes(),
            direct.render_composited().as_bytes()
        );
    }
}
