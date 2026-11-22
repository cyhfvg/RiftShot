//! `FastStone` Capture-style annotation model, interactive hit-testing, Undo/Redo stack, and burn-in rasterizer.

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use crate::capture_math::ResizeHandle;
use crate::error::{CoreError, CoreResult};
use crate::image_buf::{RgbaColor, RgbaImage};
use crate::text_render::{dist_point_to_segment, draw_centered_text, draw_text, measure_text};

/// Default maximum number of history snapshots retained in Undo/Redo stacks.
pub const DEFAULT_MAX_HISTORY: usize = 50;

/// 2D point in image pixel coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Point2D {
    /// Horizontal pixel coordinate.
    pub x: f32,
    /// Vertical pixel coordinate.
    pub y: f32,
}

impl Point2D {
    /// Creates a new [`Point2D`].
    ///
    /// # Arguments
    /// * `x` - Horizontal pixel coordinate.
    /// * `y` - Vertical pixel coordinate.
    ///
    /// # Returns
    /// * [`Point2D`] - Constructed 2D coordinate.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    ///
    /// let p = Point2D::new(12.5, 24.0);
    /// assert_eq!(p.x, 12.5);
    /// ```
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Optional pre-rasterized RGBA glyph bitmap supplied by a native shell (for CJK/system font text burn-in).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterTextBitmap {
    /// Bitmap width in pixels.
    pub width: u32,
    /// Bitmap height in pixels.
    pub height: u32,
    /// Row-major RGBA8 bytes (`width * height * 4`).
    pub rgba: Vec<u8>,
}

/// Structured annotation primitive supported by `RiftShot`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AnnotationKind {
    /// Axis-aligned rectangle with optional corner radius, outline stroke, and fill.
    Rect {
        /// Left X coordinate in pixels.
        x: f32,
        /// Top Y coordinate in pixels.
        y: f32,
        /// Width in pixels.
        width: f32,
        /// Height in pixels.
        height: f32,
        /// Border stroke color.
        stroke_color: RgbaColor,
        /// Border stroke thickness in pixels.
        stroke_width: f32,
        /// Optional interior fill color.
        #[serde(default)]
        fill_color: Option<RgbaColor>,
        /// Corner rounding radius in pixels (`0.0` for sharp corners).
        #[serde(default)]
        corner_radius: f32,
    },

    /// Axis-aligned ellipse bounded by `(x, y, width, height)`.
    Ellipse {
        /// Bounding box left X in pixels.
        x: f32,
        /// Bounding box top Y in pixels.
        y: f32,
        /// Bounding box width in pixels.
        width: f32,
        /// Bounding box height in pixels.
        height: f32,
        /// Outline stroke color.
        stroke_color: RgbaColor,
        /// Outline stroke thickness in pixels.
        stroke_width: f32,
        /// Optional interior fill color.
        #[serde(default)]
        fill_color: Option<RgbaColor>,
    },

    /// Straight line segment with anti-aliased round end caps.
    Line {
        /// Start endpoint in pixels.
        start: Point2D,
        /// End endpoint in pixels.
        end: Point2D,
        /// Stroke color.
        color: RgbaColor,
        /// Stroke width in pixels.
        stroke_width: f32,
    },

    /// Directional arrow pointing from `start` to `end`.
    Arrow {
        /// Tail point in pixels.
        start: Point2D,
        /// Tip point in pixels.
        end: Point2D,
        /// Shaft and arrowhead color.
        color: RgbaColor,
        /// Shaft stroke width in pixels.
        stroke_width: f32,
        /// Arrowhead length along the shaft direction in pixels.
        #[serde(default = "default_arrow_head_len")]
        head_length: f32,
        /// Arrowhead base width perpendicular to the shaft in pixels.
        #[serde(default = "default_arrow_head_width")]
        head_width: f32,
    },

    /// Semi-transparent fluorescent highlighter polyline blended with multiply-style tinting.
    Highlighter {
        /// Ordered polyline vertices in pixels.
        points: Vec<Point2D>,
        /// Highlighter tint color (alpha controls tint strength).
        color: RgbaColor,
        /// Highlighter nib width in pixels.
        stroke_width: f32,
    },

    /// Auto-incrementing numbered step badge (`1`, `2`, `3`, ...).
    StepNumber {
        /// Badge center in pixels.
        center: Point2D,
        /// Displayed step number (`>= 1`).
        number: u32,
        /// Badge circle radius in pixels.
        radius: f32,
        /// Circle fill color.
        fill_color: RgbaColor,
        /// Digit ink color.
        text_color: RgbaColor,
        /// Optional outer ring color.
        #[serde(default)]
        border_color: Option<RgbaColor>,
        /// Digit height in pixels.
        font_size: f32,
    },

    /// Text callout with configurable font size, foreground color, and optional rounded background box.
    Text {
        /// Top-left anchor X in pixels.
        x: f32,
        /// Top-left anchor Y in pixels.
        y: f32,
        /// UTF-8 annotation text.
        text: String,
        /// Character height in pixels.
        font_size: f32,
        /// Foreground text color.
        text_color: RgbaColor,
        /// Optional background box fill color.
        #[serde(default)]
        background_color: Option<RgbaColor>,
        /// Padding around text inside the optional background box.
        #[serde(default = "default_text_padding")]
        padding: f32,
        /// Corner radius of the optional background box.
        #[serde(default)]
        corner_radius: f32,
        /// Optional native-rendered RGBA glyph bitmap (used by macOS/Windows shells for CJK/system fonts).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raster_bitmap: Option<RasterTextBitmap>,
    },

    /// Rectangular mosaic (pixelation) redaction burned irreversibly into pixels on export.
    MosaicRect {
        /// Left X in pixels.
        x: f32,
        /// Top Y in pixels.
        y: f32,
        /// Width in pixels.
        width: f32,
        /// Height in pixels.
        height: f32,
        /// Mosaic block size in pixels (clamped to `>= 2`).
        block_size: u32,
    },

    /// Freehand brush mosaic (pixelation) redaction along a stroke path.
    MosaicBrush {
        /// Polyline brush centers in pixels.
        points: Vec<Point2D>,
        /// Brush radius in pixels.
        radius: f32,
        /// Mosaic block size in pixels (clamped to `>= 2`).
        block_size: u32,
    },

    /// Rectangular blur redaction burned irreversibly into pixels on export.
    BlurRect {
        /// Left X in pixels.
        x: f32,
        /// Top Y in pixels.
        y: f32,
        /// Width in pixels.
        width: f32,
        /// Height in pixels.
        height: f32,
        /// Box blur kernel radius in pixels (`1..=64`).
        radius: u32,
    },

    /// Freehand brush blur redaction along a stroke path.
    BlurBrush {
        /// Polyline brush centers in pixels.
        points: Vec<Point2D>,
        /// Brush radius in pixels.
        brush_radius: f32,
        /// Box blur kernel radius in pixels (`1..=64`).
        blur_radius: u32,
    },
}

/// Default arrow head length (`18.0` pixels).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `f32` - Default arrowhead length.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_arrow_head_len(), 18.0);
/// ```
const fn default_arrow_head_len() -> f32 {
    18.0
}

/// Default arrow head width (`14.0` pixels).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `f32` - Default arrowhead width.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_arrow_head_width(), 14.0);
/// ```
const fn default_arrow_head_width() -> f32 {
    14.0
}

/// Default padding around text annotations (`6.0` pixels).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `f32` - Default text box padding.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_text_padding(), 6.0);
/// ```
const fn default_text_padding() -> f32 {
    6.0
}

/// Identifiable annotation object stored inside an [`AnnotationSession`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AnnotationItem {
    /// Stable unique identifier within the editing session.
    pub id: u64,
    /// Structured primitive payload and styling.
    pub kind: AnnotationKind,
}

/// Layer Z-order reordering operations for annotations.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LayerOrderOp {
    /// Move one step closer to the top (drawn later).
    BringForward,
    /// Move one step closer to the bottom (drawn earlier).
    SendBackward,
    /// Move to the very top of the layer stack.
    BringToFront,
    /// Move to the very bottom of the layer stack.
    SendToBack,
}

/// Serializable summary snapshot of an [`AnnotationSession`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct SessionSnapshot {
    /// Active annotations in bottom-to-top Z-order.
    pub items: Vec<AnnotationItem>,
    /// Next auto-incrementing step badge number.
    pub next_step_number: u32,
    /// Number of available undo steps.
    pub undo_count: usize,
    /// Number of available redo steps.
    pub redo_count: usize,
}

/// Stateful annotation editing session holding the base bitmap, layered annotations, and bounded Undo/Redo stacks.
#[derive(Debug, Clone)]
pub struct AnnotationSession {
    base_image: RgbaImage,
    items: Vec<AnnotationItem>,
    next_id: u64,
    next_step_number: u32,
    undo_stack: VecDeque<Vec<AnnotationItem>>,
    redo_stack: VecDeque<Vec<AnnotationItem>>,
    max_history: usize,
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
        Self {
            base_image,
            items: Vec::new(),
            next_id: 1,
            next_step_number: 1,
            undo_stack: VecDeque::new(),
            redo_stack: VecDeque::new(),
            max_history: if max_history == 0 {
                DEFAULT_MAX_HISTORY
            } else {
                max_history
            },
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
    pub const fn base_image(&self) -> &RgbaImage {
        &self.base_image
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
    /// If `kind` is [`AnnotationKind::StepNumber`] with `number == 0`, the session automatically
    /// assigns [`Self::next_step_number`].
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
        if let AnnotationKind::StepNumber { ref mut number, .. } = kind {
            if *number == 0 {
                *number = self.next_step_number;
            }
            if *number >= self.next_step_number {
                self.next_step_number = number.saturating_add(1);
            }
        }
        validate_annotation(&kind)?;
        self.push_undo_snapshot();
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        self.items.push(AnnotationItem { id, kind });
        Ok(id)
    }

    /// Replaces the geometry/style of an existing annotation by `id`, recording an undo point.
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
        let idx = self.find_index(id)?;
        self.push_undo_snapshot();
        self.items[idx].kind = kind;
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
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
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
        self.push_undo_snapshot();
        let removed = self.items.remove(idx);
        self.recompute_next_step_number();
        Ok(removed)
    }

    /// Translates an annotation by `(dx, dy)` pixels, recording an undo point.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    /// * `id` - Target annotation identifier.
    /// * `dx` - Horizontal translation in pixels.
    /// * `dy` - Vertical translation in pixels.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` when moved.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::AnnotationNotFound`] if `id` does not exist.
    /// * Returns [`CoreError::InvalidArgument`] if `dx` or `dy` is not finite.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::Rect {
    ///     x: 10.0, y: 20.0, width: 30.0, height: 40.0,
    ///     stroke_color: RgbaColor::black(), stroke_width: 2.0, fill_color: None, corner_radius: 0.0,
    /// }).unwrap();
    /// session.move_item(id, 5.0, -5.0).unwrap();
    /// ```
    pub fn move_item(&mut self, id: u64, dx: f32, dy: f32) -> CoreResult<()> {
        if !dx.is_finite() || !dy.is_finite() {
            return Err(CoreError::InvalidArgument {
                detail: "move delta must be finite".to_string(),
            });
        }
        let idx = self.find_index(id)?;
        self.push_undo_snapshot();
        translate_kind(&mut self.items[idx].kind, dx, dy);
        Ok(())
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
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
    /// use riftshot_core::capture_math::ResizeHandle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(100, 100, RgbaColor::white()).unwrap(), 50);
    /// let id = session.add_item(AnnotationKind::Rect {
    ///     x: 10.0, y: 10.0, width: 20.0, height: 20.0,
    ///     stroke_color: RgbaColor::black(), stroke_width: 2.0, fill_color: None, corner_radius: 0.0,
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
        self.push_undo_snapshot();
        if handle == ResizeHandle::Move {
            translate_kind(&mut self.items[idx].kind, dx, dy);
            return Ok(());
        }
        resize_kind(&mut self.items[idx].kind, handle, dx, dy);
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
        self.push_undo_snapshot();
        let item = self.items.remove(idx);
        self.items.insert(target, item);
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

    /// Reverts the most recent editing mutation if one exists.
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
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(50, 50, RgbaColor::white()).unwrap(), 50);
    /// session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, radius: 4 }).unwrap();
    /// assert!(session.undo());
    /// assert!(session.items().is_empty());
    /// ```
    pub fn undo(&mut self) -> bool {
        let Some(previous) = self.undo_stack.pop_back() else {
            return false;
        };
        let current = std::mem::replace(&mut self.items, previous);
        if self.redo_stack.len() >= self.max_history {
            let _ = self.redo_stack.pop_front();
        }
        self.redo_stack.push_back(current);
        self.recompute_next_step_number();
        true
    }

    /// Reapplies the most recently undone editing mutation if one exists.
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
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(50, 50, RgbaColor::white()).unwrap(), 50);
    /// session.add_item(AnnotationKind::BlurRect { x: 0.0, y: 0.0, width: 10.0, height: 10.0, radius: 4 }).unwrap();
    /// assert!(session.undo());
    /// assert!(session.redo());
    /// assert_eq!(session.items().len(), 1);
    /// ```
    pub fn redo(&mut self) -> bool {
        let Some(next) = self.redo_stack.pop_back() else {
            return false;
        };
        let current = std::mem::replace(&mut self.items, next);
        if self.undo_stack.len() >= self.max_history {
            let _ = self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(current);
        self.recompute_next_step_number();
        true
    }

    /// Renders and burns all active annotations into a fresh copy of the base image.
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
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(64, 64, RgbaColor::white()).unwrap(), 50);
    /// session.add_item(AnnotationKind::Rect {
    ///     x: 8.0, y: 8.0, width: 40.0, height: 40.0,
    ///     stroke_color: RgbaColor::rgb(255, 0, 0), stroke_width: 4.0,
    ///     fill_color: None, corner_radius: 4.0,
    /// }).unwrap();
    /// let out = session.render_composited();
    /// assert_eq!(out.pixel(28, 8), Some(RgbaColor::rgb(255, 0, 0)));
    /// ```
    #[must_use]
    pub fn render_composited(&self) -> RgbaImage {
        let mut canvas = self.base_image.clone();
        for item in &self.items {
            rasterize_kind(&mut canvas, &item.kind);
        }
        canvas
    }

    /// Saves a snapshot of `self.items` onto the bounded undo stack and clears the redo stack.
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
    fn push_undo_snapshot(&mut self) {
        if self.undo_stack.len() >= self.max_history {
            let _ = self.undo_stack.pop_front();
        }
        self.undo_stack.push_back(self.items.clone());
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

    /// Updates `next_step_number` to `1 + max(existing step numbers)` after deletions or undo/redo.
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
    fn recompute_next_step_number(&mut self) {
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

/// Stateless one-shot helper that validates and burns a slice of [`AnnotationItem`]s onto `base`.
///
/// # Arguments
/// * `base` - Source RGBA8 image buffer.
/// * `items` - Ordered slice of annotation items to burn in.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Newly composited RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidAnnotation`] if any annotation fails validation.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationItem, AnnotationKind, Point2D, render_annotations};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let base = RgbaImage::filled(80, 40, RgbaColor::white()).unwrap();
/// let items = vec![AnnotationItem {
///     id: 1,
///     kind: AnnotationKind::Arrow {
///         start: Point2D::new(5.0, 20.0),
///         end: Point2D::new(70.0, 20.0),
///         color: RgbaColor::rgb(255, 0, 0),
///         stroke_width: 3.0,
///         head_length: 14.0,
///         head_width: 10.0,
///     },
/// }];
/// let out = render_annotations(&base, &items).unwrap();
/// assert_eq!(out.width(), 80);
/// ```
pub fn render_annotations(base: &RgbaImage, items: &[AnnotationItem]) -> CoreResult<RgbaImage> {
    for item in items {
        validate_annotation(&item.kind)?;
    }
    let mut canvas = base.clone();
    for item in items {
        rasterize_kind(&mut canvas, &item.kind);
    }
    Ok(canvas)
}

/// Validates geometry and parameter invariants on an [`AnnotationKind`].
///
/// # Arguments
/// * `kind` - Candidate annotation primitive.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` when all fields are valid and finite.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidAnnotation`] when coordinates are non-finite, dimensions are negative,
///   stroke widths are negative, or polyline point lists are empty.
///
/// # Examples
/// ```ignore
/// validate_annotation(&kind)?;
/// ```
fn validate_annotation(kind: &AnnotationKind) -> CoreResult<()> {
    let invalid = |msg: &str| CoreError::InvalidAnnotation {
        reason: msg.to_string(),
    };
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_width,
            corner_radius,
            ..
        } => {
            if ![*x, *y, *width, *height, *stroke_width, *corner_radius]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(invalid("rect coordinates must be finite"));
            }
            if *width < 0.0 || *height < 0.0 || *stroke_width < 0.0 || *corner_radius < 0.0 {
                return Err(invalid(
                    "rect size, stroke_width, and corner_radius must be >= 0",
                ));
            }
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
            ..
        } => {
            if ![*x, *y, *width, *height, *stroke_width]
                .into_iter()
                .all(f32::is_finite)
            {
                return Err(invalid("ellipse coordinates must be finite"));
            }
            if *width < 0.0 || *height < 0.0 || *stroke_width < 0.0 {
                return Err(invalid("ellipse dimensions and stroke_width must be >= 0"));
            }
        }
        AnnotationKind::Line {
            start,
            end,
            stroke_width,
            ..
        } => {
            if ![start.x, start.y, end.x, end.y, *stroke_width]
                .into_iter()
                .all(f32::is_finite)
                || *stroke_width <= 0.0
            {
                return Err(invalid(
                    "line endpoints must be finite and stroke_width > 0",
                ));
            }
        }
        AnnotationKind::Arrow {
            start,
            end,
            stroke_width,
            head_length,
            head_width,
            ..
        } => {
            if ![
                start.x,
                start.y,
                end.x,
                end.y,
                *stroke_width,
                *head_length,
                *head_width,
            ]
            .into_iter()
            .all(f32::is_finite)
                || *stroke_width <= 0.0
                || *head_length <= 0.0
                || *head_width <= 0.0
            {
                return Err(invalid("arrow dimensions must be finite and positive"));
            }
        }
        AnnotationKind::Highlighter {
            points,
            stroke_width,
            ..
        } => {
            if points.is_empty()
                || !stroke_width.is_finite()
                || *stroke_width <= 0.0
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "highlighter requires non-empty finite points and stroke_width > 0",
                ));
            }
        }
        AnnotationKind::StepNumber {
            center,
            radius,
            font_size,
            ..
        } => {
            if ![center.x, center.y, *radius, *font_size]
                .into_iter()
                .all(f32::is_finite)
                || *radius <= 0.0
                || *font_size <= 0.0
            {
                return Err(invalid(
                    "step number center, radius, and font_size must be finite and positive",
                ));
            }
        }
        AnnotationKind::Text {
            x,
            y,
            font_size,
            padding,
            corner_radius,
            raster_bitmap,
            ..
        } => {
            if ![*x, *y, *font_size, *padding, *corner_radius]
                .into_iter()
                .all(f32::is_finite)
                || *font_size <= 0.0
                || *padding < 0.0
                || *corner_radius < 0.0
            {
                return Err(invalid("text parameters must be finite and valid"));
            }
            if let Some(bmp) = raster_bitmap {
                let expected = (bmp.width as usize)
                    .checked_mul(bmp.height as usize)
                    .and_then(|v| v.checked_mul(4));
                if expected != Some(bmp.rgba.len()) {
                    return Err(invalid(
                        "text raster_bitmap byte length does not match width*height*4",
                    ));
                }
            }
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            block_size,
        } => {
            if ![*x, *y, *width, *height].into_iter().all(f32::is_finite)
                || *width <= 0.0
                || *height <= 0.0
                || *block_size < 2
            {
                return Err(invalid(
                    "mosaic_rect requires positive dimensions and block_size >= 2",
                ));
            }
        }
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => {
            if points.is_empty()
                || !radius.is_finite()
                || *radius <= 0.0
                || *block_size < 2
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "mosaic_brush requires non-empty points, radius > 0, block_size >= 2",
                ));
            }
        }
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => {
            if ![*x, *y, *width, *height].into_iter().all(f32::is_finite)
                || *width <= 0.0
                || *height <= 0.0
                || *radius == 0
            {
                return Err(invalid(
                    "blur_rect requires positive dimensions and radius >= 1",
                ));
            }
        }
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => {
            if points.is_empty()
                || !brush_radius.is_finite()
                || *brush_radius <= 0.0
                || *blur_radius == 0
                || !points.iter().all(|p| p.x.is_finite() && p.y.is_finite())
            {
                return Err(invalid(
                    "blur_brush requires non-empty points, brush_radius > 0, blur_radius >= 1",
                ));
            }
        }
    }
    Ok(())
}

/// Translates any [`AnnotationKind`] in place by `(dx, dy)` pixels.
///
/// # Arguments
/// * `kind` - Annotation primitive to translate.
/// * `dx` - Horizontal offset in pixels.
/// * `dy` - Vertical offset in pixels.
///
/// # Returns
/// * `()` - Mutates coordinates in place.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// translate_kind(&mut item.kind, 10.0, -5.0);
/// ```
fn translate_kind(kind: &mut AnnotationKind, dx: f32, dy: f32) {
    match kind {
        AnnotationKind::Rect { x, y, .. }
        | AnnotationKind::Ellipse { x, y, .. }
        | AnnotationKind::Text { x, y, .. }
        | AnnotationKind::MosaicRect { x, y, .. }
        | AnnotationKind::BlurRect { x, y, .. } => {
            *x += dx;
            *y += dy;
        }
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            start.x += dx;
            start.y += dy;
            end.x += dx;
            end.y += dy;
        }
        AnnotationKind::StepNumber { center, .. } => {
            center.x += dx;
            center.y += dy;
        }
        AnnotationKind::Highlighter { points, .. }
        | AnnotationKind::MosaicBrush { points, .. }
        | AnnotationKind::BlurBrush { points, .. } => {
            for p in points {
                p.x += dx;
                p.y += dy;
            }
        }
    }
}

/// Resizes an [`AnnotationKind`] or adjusts line/arrow endpoints based on a [`ResizeHandle`].
///
/// # Arguments
/// * `kind` - Annotation primitive to resize.
/// * `handle` - Active corner/edge handle.
/// * `dx` - Horizontal drag delta in pixels.
/// * `dy` - Vertical drag delta in pixels.
///
/// # Returns
/// * `()` - Mutates geometry in place.
///
/// # Errors / Exceptions
/// * None. Keeps bounding box dimensions `>= 2.0`.
///
/// # Examples
/// ```ignore
/// resize_kind(&mut item.kind, ResizeHandle::BottomRight, 12.0, 8.0);
/// ```
fn resize_kind(kind: &mut AnnotationKind, handle: ResizeHandle, dx: f32, dy: f32) {
    let apply_box = |x: &mut f32, y: &mut f32, w: &mut f32, h: &mut f32| {
        let mut left = *x;
        let mut top = *y;
        let mut right = *x + *w;
        let mut bottom = *y + *h;
        match handle {
            ResizeHandle::TopLeft => {
                left += dx;
                top += dy;
            }
            ResizeHandle::Top => top += dy,
            ResizeHandle::TopRight => {
                right += dx;
                top += dy;
            }
            ResizeHandle::Right => right += dx,
            ResizeHandle::BottomRight => {
                right += dx;
                bottom += dy;
            }
            ResizeHandle::Bottom => bottom += dy,
            ResizeHandle::BottomLeft => {
                left += dx;
                bottom += dy;
            }
            ResizeHandle::Left => left += dx,
            ResizeHandle::Move | ResizeHandle::None => {}
        }
        *x = left.min(right);
        *y = top.min(bottom);
        *w = (right - left).abs().max(2.0);
        *h = (bottom - top).abs().max(2.0);
    };

    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            ..
        } => apply_box(x, y, width, height),
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            match handle {
                ResizeHandle::TopLeft | ResizeHandle::Left | ResizeHandle::Top => {
                    start.x += dx;
                    start.y += dy;
                }
                ResizeHandle::BottomRight
                | ResizeHandle::Right
                | ResizeHandle::Bottom
                | ResizeHandle::TopRight
                | ResizeHandle::BottomLeft => {
                    end.x += dx;
                    end.y += dy;
                }
                ResizeHandle::Move | ResizeHandle::None => {}
            }
        }
        AnnotationKind::StepNumber {
            radius, font_size, ..
        } => {
            let delta = (dx + dy) * 0.5;
            let new_r = (*radius + delta).clamp(8.0, 96.0);
            let ratio = new_r / (*radius).max(1.0);
            *radius = new_r;
            *font_size = (*font_size * ratio).clamp(8.0, 96.0);
        }
        AnnotationKind::Text { font_size, .. } => {
            *font_size = (*font_size + dy * 0.5).clamp(8.0, 144.0);
        }
        AnnotationKind::Highlighter { .. }
        | AnnotationKind::MosaicBrush { .. }
        | AnnotationKind::BlurBrush { .. } => {
            translate_kind(kind, dx, dy);
        }
    }
}

/// Tests whether pixel point `(px, py)` hits a specific [`AnnotationKind`] within `tolerance`.
///
/// # Arguments
/// * `kind` - Annotation primitive to test.
/// * `px` - Query X coordinate.
/// * `py` - Query Y coordinate.
/// * `tol` - Additional hit tolerance in pixels.
///
/// # Returns
/// * `bool` - `true` when the point hits the primitive's stroke, fill, or bounds.
///
/// # Errors / Exceptions
/// * None. Infallible geometry test.
///
/// # Examples
/// ```ignore
/// let hit = hit_test_kind(&item.kind, 20.0, 20.0, 4.0);
/// ```
fn hit_test_kind(kind: &AnnotationKind, px: f32, py: f32, tol: f32) -> bool {
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_width,
            fill_color,
            corner_radius,
            ..
        } => {
            let sd = sdf_rounded_rect(px, py, *x, *y, *width, *height, *corner_radius);
            if fill_color.is_some() {
                sd <= *stroke_width * 0.5 + tol
            } else {
                sd.abs() <= *stroke_width * 0.5 + tol
            }
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_width,
            fill_color,
            ..
        } => {
            let rx = (*width * 0.5).max(0.5);
            let ry = (*height * 0.5).max(0.5);
            let cx = *x + rx;
            let cy = *y + ry;
            let nx = (px - cx) / rx;
            let ny = (py - cy) / ry;
            let dist = (nx * nx + ny * ny).sqrt();
            let avg_r = (rx + ry) * 0.5;
            let approx_px_dist = (dist - 1.0) * avg_r;
            if fill_color.is_some() {
                approx_px_dist <= *stroke_width * 0.5 + tol
            } else {
                approx_px_dist.abs() <= *stroke_width * 0.5 + tol
            }
        }
        AnnotationKind::Line {
            start,
            end,
            stroke_width,
            ..
        } => {
            dist_point_to_segment(px, py, start.x, start.y, end.x, end.y)
                <= *stroke_width * 0.5 + tol
        }
        AnnotationKind::Arrow {
            start,
            end,
            stroke_width,
            head_width,
            ..
        } => {
            let shaft = dist_point_to_segment(px, py, start.x, start.y, end.x, end.y)
                <= *stroke_width * 0.5 + tol;
            let tip =
                ((px - end.x).powi(2) + (py - end.y).powi(2)).sqrt() <= *head_width * 0.6 + tol;
            shaft || tip
        }
        AnnotationKind::Highlighter {
            points,
            stroke_width,
            ..
        } => polyline_distance(points, px, py) <= *stroke_width * 0.5 + tol,
        AnnotationKind::StepNumber { center, radius, .. } => {
            ((px - center.x).powi(2) + (py - center.y).powi(2)).sqrt() <= *radius + tol
        }
        AnnotationKind::Text {
            x,
            y,
            text,
            font_size,
            padding,
            raster_bitmap,
            ..
        } => {
            let (tw, th) = if let Some(bmp) = raster_bitmap {
                (bmp.width as f32, bmp.height as f32)
            } else {
                measure_text(text, *font_size)
            };
            let bx = *x - *padding;
            let by = *y - *padding;
            let bw = tw + *padding * 2.0;
            let bh = th + *padding * 2.0;
            px >= bx - tol && px <= bx + bw + tol && py >= by - tol && py <= by + bh + tol
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            ..
        }
        | AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            ..
        } => {
            px >= *x - tol && px <= *x + *width + tol && py >= *y - tol && py <= *y + *height + tol
        }
        AnnotationKind::MosaicBrush { points, radius, .. } => {
            polyline_distance(points, px, py) <= *radius + tol
        }
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            ..
        } => polyline_distance(points, px, py) <= *brush_radius + tol,
    }
}

/// Computes minimum Euclidean distance from `(px, py)` to a polyline.
///
/// # Arguments
/// * `points` - Ordered polyline vertices.
/// * `px` - Query X coordinate.
/// * `py` - Query Y coordinate.
///
/// # Returns
/// * `f32` - Minimum distance in pixels (`f32::MAX` if `points` is empty).
///
/// # Errors / Exceptions
/// * None. Handles single-point polylines cleanly.
///
/// # Examples
/// ```ignore
/// let d = polyline_distance(&pts, 10.0, 10.0);
/// ```
fn polyline_distance(points: &[Point2D], px: f32, py: f32) -> f32 {
    if points.is_empty() {
        return f32::MAX;
    }
    if points.len() == 1 {
        let p = points[0];
        return ((px - p.x).powi(2) + (py - p.y).powi(2)).sqrt();
    }
    let mut best = f32::MAX;
    for pair in points.windows(2) {
        let d = dist_point_to_segment(px, py, pair[0].x, pair[0].y, pair[1].x, pair[1].y);
        if d < best {
            best = d;
        }
    }
    best
}

/// Rasterizes a single [`AnnotationKind`] onto `canvas`.
///
/// # Arguments
/// * `canvas` - Mutable target RGBA8 image.
/// * `kind` - Annotation primitive to burn into `canvas`.
///
/// # Returns
/// * `()` - Updates `canvas` pixels in place.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped cleanly.
///
/// # Examples
/// ```ignore
/// rasterize_kind(&mut canvas, &item.kind);
/// ```
fn rasterize_kind(canvas: &mut RgbaImage, kind: &AnnotationKind) {
    match kind {
        AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            stroke_color,
            stroke_width,
            fill_color,
            corner_radius,
        } => draw_rounded_rect(
            canvas,
            *x,
            *y,
            *width,
            *height,
            *corner_radius,
            *stroke_color,
            *stroke_width,
            *fill_color,
        ),
        AnnotationKind::Ellipse {
            x,
            y,
            width,
            height,
            stroke_color,
            stroke_width,
            fill_color,
        } => draw_ellipse(
            canvas,
            *x,
            *y,
            *width,
            *height,
            *stroke_color,
            *stroke_width,
            *fill_color,
        ),
        AnnotationKind::Line {
            start,
            end,
            color,
            stroke_width,
        } => draw_segment(canvas, *start, *end, *color, *stroke_width),
        AnnotationKind::Arrow {
            start,
            end,
            color,
            stroke_width,
            head_length,
            head_width,
        } => draw_arrow(
            canvas,
            *start,
            *end,
            *color,
            *stroke_width,
            *head_length,
            *head_width,
        ),
        AnnotationKind::Highlighter {
            points,
            color,
            stroke_width,
        } => draw_highlighter(canvas, points, *color, *stroke_width),
        AnnotationKind::StepNumber {
            center,
            number,
            radius,
            fill_color,
            text_color,
            border_color,
            font_size,
        } => {
            draw_filled_circle(
                canvas,
                center.x,
                center.y,
                *radius,
                *fill_color,
                *border_color,
            );
            let label = number.to_string();
            let effective_font = if label.len() >= 2 {
                (*font_size * 0.82).max(8.0)
            } else {
                *font_size
            };
            draw_centered_text(
                canvas,
                center.x,
                center.y,
                &label,
                effective_font,
                *text_color,
            );
        }
        AnnotationKind::Text {
            x,
            y,
            text,
            font_size,
            text_color,
            background_color,
            padding,
            corner_radius,
            raster_bitmap,
        } => {
            let (tw, th) = if let Some(bmp) = raster_bitmap {
                (bmp.width as f32, bmp.height as f32)
            } else {
                measure_text(text, *font_size)
            };
            if let Some(bg) = *background_color {
                draw_rounded_rect(
                    canvas,
                    *x - *padding,
                    *y - *padding,
                    tw + *padding * 2.0,
                    th + *padding * 2.0,
                    *corner_radius,
                    RgbaColor::transparent(),
                    0.0,
                    Some(bg),
                );
            }
            if let Some(bmp) = raster_bitmap {
                if let Ok(overlay) = RgbaImage::new(bmp.width, bmp.height, bmp.rgba.clone()) {
                    let dx = x.round().max(0.0) as u32;
                    let dy = y.round().max(0.0) as u32;
                    canvas.blit_over(&overlay, dx, dy);
                }
            } else {
                draw_text(canvas, *x, *y, text, *font_size, *text_color);
            }
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width,
            height,
            block_size,
        } => apply_mosaic_rect(canvas, *x, *y, *width, *height, (*block_size).max(2)),
        AnnotationKind::MosaicBrush {
            points,
            radius,
            block_size,
        } => apply_mosaic_brush(canvas, points, *radius, (*block_size).max(2)),
        AnnotationKind::BlurRect {
            x,
            y,
            width,
            height,
            radius,
        } => apply_blur_rect(canvas, *x, *y, *width, *height, (*radius).clamp(1, 64)),
        AnnotationKind::BlurBrush {
            points,
            brush_radius,
            blur_radius,
        } => apply_blur_brush(canvas, points, *brush_radius, (*blur_radius).clamp(1, 64)),
    }
}

/// Signed distance function for an axis-aligned rounded rectangle (`< 0` inside, `> 0` outside).
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `radius` - Corner radius clamped to `min(w, h) * 0.5`.
///
/// # Returns
/// * `f32` - Signed Euclidean distance to the rounded rectangle perimeter.
///
/// # Errors / Exceptions
/// * None. Infallible SDF math.
///
/// # Examples
/// ```ignore
/// assert!(sdf_rounded_rect(50.0, 50.0, 0.0, 0.0, 100.0, 100.0, 4.0) < 0.0);
/// ```
#[inline]
fn sdf_rounded_rect(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, radius: f32) -> f32 {
    let half_w = w * 0.5;
    let half_h = h * 0.5;
    let r = radius.clamp(0.0, half_w.min(half_h));
    let cx = x + half_w;
    let cy = y + half_h;
    let qx = (px - cx).abs() - (half_w - r);
    let qy = (py - cy).abs() - (half_h - r);
    let out_dist = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt();
    let in_dist = qx.max(qy).min(0.0);
    out_dist + in_dist - r
}

/// Draws an anti-aliased rounded rectangle with optional interior fill and border stroke.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `x` - Left X coordinate.
/// * `y` - Top Y coordinate.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `corner_radius` - Corner rounding radius.
/// * `stroke_color` - Border color.
/// * `stroke_width` - Border thickness in pixels (`0.0` disables stroke).
/// * `fill_color` - Optional interior fill color.
///
/// # Returns
/// * `()` - Blends rectangle into `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_rounded_rect(&mut img, 10.0, 10.0, 50.0, 30.0, 4.0, RgbaColor::black(), 2.0, None);
/// ```
#[allow(clippy::too_many_arguments)]
fn draw_rounded_rect(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    corner_radius: f32,
    stroke_color: RgbaColor,
    stroke_width: f32,
    fill_color: Option<RgbaColor>,
) {
    let half_sw = stroke_width * 0.5;
    let pad = half_sw + 2.0;
    let min_x = ((x - pad).floor() as i32).max(0);
    let max_x = ((x + w + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((y - pad).floor() as i32).max(0);
    let max_y = ((y + h + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let sd = sdf_rounded_rect(fx, fy, x, y, w, h, corner_radius);

            if let Some(fill) = fill_color {
                let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
                if fill_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, fill, fill_cov);
                }
            }
            if stroke_width > 0.0 && stroke_color.a > 0 {
                let edge_dist = sd.abs() - half_sw;
                let stroke_cov = (0.5 - edge_dist).clamp(0.0, 1.0);
                if stroke_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, stroke_color, stroke_cov);
                }
            }
        }
    }
}

/// Draws an anti-aliased ellipse with optional interior fill and border stroke.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `x` - Bounding box left X.
/// * `y` - Bounding box top Y.
/// * `w` - Bounding box width.
/// * `h` - Bounding box height.
/// * `stroke_color` - Outline color.
/// * `stroke_width` - Outline width in pixels.
/// * `fill_color` - Optional interior fill color.
///
/// # Returns
/// * `()` - Blends ellipse into `canvas`.
///
/// # Errors / Exceptions
/// * None. Degenerate zero-size ellipses are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_ellipse(&mut img, 10.0, 10.0, 40.0, 20.0, RgbaColor::black(), 2.0, None);
/// ```
#[allow(clippy::too_many_arguments)]
fn draw_ellipse(
    canvas: &mut RgbaImage,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    stroke_color: RgbaColor,
    stroke_width: f32,
    fill_color: Option<RgbaColor>,
) {
    if w <= 0.0 || h <= 0.0 {
        return;
    }
    let rx = w * 0.5;
    let ry = h * 0.5;
    let cx = x + rx;
    let cy = y + ry;
    let half_sw = stroke_width * 0.5;
    let pad = half_sw + 2.0;

    let min_x = ((x - pad).floor() as i32).max(0);
    let max_x = ((x + w + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((y - pad).floor() as i32).max(0);
    let max_y = ((y + h + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let dy = (py as f32 + 0.5) - cy;
        for px in min_x..=max_x {
            let dx = (px as f32 + 0.5) - cx;
            // Gradient-normalized implicit ellipse signed distance approximation
            let nx = dx / rx;
            let ny = dy / ry;
            let f = nx * nx + ny * ny - 1.0;
            let gx = 2.0 * dx / (rx * rx);
            let gy = 2.0 * dy / (ry * ry);
            let grad = (gx * gx + gy * gy).sqrt().max(1e-6);
            let sd = f / grad;

            if let Some(fill) = fill_color {
                let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
                if fill_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, fill, fill_cov);
                }
            }
            if stroke_width > 0.0 && stroke_color.a > 0 {
                let stroke_cov = (0.5 - (sd.abs() - half_sw)).clamp(0.0, 1.0);
                if stroke_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, stroke_color, stroke_cov);
                }
            }
        }
    }
}

/// Draws an anti-aliased line segment with round caps.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `start` - Start endpoint.
/// * `end` - End endpoint.
/// * `color` - Line color.
/// * `stroke_width` - Line thickness in pixels.
///
/// # Returns
/// * `()` - Blends the line segment onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_segment(&mut img, Point2D::new(0.0, 0.0), Point2D::new(20.0, 20.0), RgbaColor::black(), 3.0);
/// ```
fn draw_segment(
    canvas: &mut RgbaImage,
    start: Point2D,
    end: Point2D,
    color: RgbaColor,
    stroke_width: f32,
) {
    let radius = stroke_width * 0.5;
    let pad = radius + 2.0;
    let min_x = ((start.x.min(end.x) - pad).floor() as i32).max(0);
    let max_x = ((start.x.max(end.x) + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((start.y.min(end.y) - pad).floor() as i32).max(0);
    let max_y = ((start.y.max(end.y) + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d = dist_point_to_segment(fx, fy, start.x, start.y, end.x, end.y) - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, color, cov);
            }
        }
    }
}

/// Draws an anti-aliased directional arrow (shaft plus crisp filled triangular head).
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `start` - Tail coordinates.
/// * `end` - Tip coordinates.
/// * `color` - Arrow color.
/// * `stroke_width` - Shaft width in pixels.
/// * `head_length` - Arrowhead length along the shaft.
/// * `head_width` - Arrowhead base width perpendicular to the shaft.
///
/// # Returns
/// * `()` - Blends the arrow onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Zero-length arrows fall back to drawing a single dot at `end`.
///
/// # Examples
/// ```ignore
/// draw_arrow(&mut img, Point2D::new(0.0, 0.0), Point2D::new(50.0, 50.0), RgbaColor::rgb(255, 0, 0), 3.0, 16.0, 12.0);
/// ```
fn draw_arrow(
    canvas: &mut RgbaImage,
    start: Point2D,
    end: Point2D,
    color: RgbaColor,
    stroke_width: f32,
    head_length: f32,
    head_width: f32,
) {
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-3 {
        draw_segment(canvas, start, end, color, stroke_width);
        return;
    }

    let ux = dx / len;
    let uy = dy / len;
    let px_n = -uy;
    let py_n = ux;

    let actual_head_len = head_length.min(len * 0.85);
    let base_x = end.x - ux * actual_head_len;
    let base_y = end.y - uy * actual_head_len;
    let half_hw = head_width * 0.5;

    let left = Point2D::new(base_x + px_n * half_hw, base_y + py_n * half_hw);
    let right = Point2D::new(base_x - px_n * half_hw, base_y - py_n * half_hw);
    let shaft_end = Point2D::new(
        end.x - ux * (actual_head_len * 0.72),
        end.y - uy * (actual_head_len * 0.72),
    );

    // Composite into a unified alpha coverage pass so semi-transparent arrows don't double-blend at the neck
    let radius = stroke_width * 0.5;
    let min_x =
        ((start.x.min(end.x).min(left.x).min(right.x) - radius - 2.0).floor() as i32).max(0);
    let max_x = ((start.x.max(end.x).max(left.x).max(right.x) + radius + 2.0).ceil() as i32)
        .min(canvas.width() as i32 - 1);
    let min_y =
        ((start.y.min(end.y).min(left.y).min(right.y) - radius - 2.0).floor() as i32).max(0);
    let max_y = ((start.y.max(end.y).max(left.y).max(right.y) + radius + 2.0).ceil() as i32)
        .min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d_shaft =
                dist_point_to_segment(fx, fy, start.x, start.y, shaft_end.x, shaft_end.y) - radius;
            let d_tri = sdf_triangle(fx, fy, end, left, right);
            let sd = d_shaft.min(d_tri);
            let cov = (0.5 - sd).clamp(0.0, 1.0);
            if cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, color, cov);
            }
        }
    }
}

/// Computes exact signed distance from `(px, py)` to triangle `(a, b, c)` (`< 0` inside).
///
/// # Arguments
/// * `px` - Query X coordinate.
/// * `py` - Query Y coordinate.
/// * `a` - First triangle vertex.
/// * `b` - Second triangle vertex.
/// * `c` - Third triangle vertex.
///
/// # Returns
/// * `f32` - Signed distance to triangle boundary.
///
/// # Errors / Exceptions
/// * None. Infallible SDF math.
///
/// # Examples
/// ```ignore
/// let sd = sdf_triangle(10.0, 10.0, a, b, c);
/// ```
fn sdf_triangle(px: f32, py: f32, a: Point2D, b: Point2D, c: Point2D) -> f32 {
    let d0 = dist_point_to_segment(px, py, a.x, a.y, b.x, b.y);
    let d1 = dist_point_to_segment(px, py, b.x, b.y, c.x, c.y);
    let d2 = dist_point_to_segment(px, py, c.x, c.y, a.x, a.y);
    let dist = d0.min(d1).min(d2);

    let cross = |u: Point2D, v: Point2D| (px - u.x) * (v.y - u.y) - (py - u.y) * (v.x - u.x);
    let c0 = cross(a, b);
    let c1 = cross(b, c);
    let c2 = cross(c, a);
    let inside = (c0 >= 0.0 && c1 >= 0.0 && c2 >= 0.0) || (c0 <= 0.0 && c1 <= 0.0 && c2 <= 0.0);
    if inside { -dist } else { dist }
}

/// Draws a fluorescent highlighter stroke along `points` without double-darkening overlapping segments.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `points` - Polyline path vertices.
/// * `color` - Fluorescent tint color.
/// * `stroke_width` - Highlighter width in pixels.
///
/// # Returns
/// * `()` - Applies multiply-style highlight tint once per covered pixel.
///
/// # Errors / Exceptions
/// * None. Empty point lists are safely ignored.
///
/// # Examples
/// ```ignore
/// draw_highlighter(&mut img, &pts, RgbaColor::new(255, 255, 0, 160), 18.0);
/// ```
fn draw_highlighter(
    canvas: &mut RgbaImage,
    points: &[Point2D],
    color: RgbaColor,
    stroke_width: f32,
) {
    if points.is_empty() {
        return;
    }
    let radius = stroke_width * 0.5;
    let (mut min_xf, mut max_xf) = (f32::MAX, f32::MIN);
    let (mut min_yf, mut max_yf) = (f32::MAX, f32::MIN);
    for p in points {
        min_xf = min_xf.min(p.x);
        max_xf = max_xf.max(p.x);
        min_yf = min_yf.min(p.y);
        max_yf = max_yf.max(p.y);
    }

    let min_x = ((min_xf - radius - 2.0).floor() as i32).max(0);
    let max_x = ((max_xf + radius + 2.0).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((min_yf - radius - 2.0).floor() as i32).max(0);
    let max_y = ((max_yf + radius + 2.0).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..=max_x {
            let fx = px as f32 + 0.5;
            let d = polyline_distance(points, fx, fy) - radius;
            let cov = (0.5 - d).clamp(0.0, 1.0);
            if cov > 0.0 {
                canvas.blend_highlighter_pixel(px, py, color, cov);
            }
        }
    }
}

/// Draws a filled anti-aliased circle with an optional crisp outer border ring (for step badges).
///
/// # Arguments
/// * `canvas` - Target RGBA8 image.
/// * `cx` - Circle center X.
/// * `cy` - Circle center Y.
/// * `radius` - Circle radius in pixels.
/// * `fill_color` - Interior fill color.
/// * `border_color` - Optional outer border color.
///
/// # Returns
/// * `()` - Blends circle onto `canvas`.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// draw_filled_circle(&mut img, 25.0, 25.0, 14.0, RgbaColor::rgb(220, 38, 38), Some(RgbaColor::white()));
/// ```
fn draw_filled_circle(
    canvas: &mut RgbaImage,
    cx: f32,
    cy: f32,
    radius: f32,
    fill_color: RgbaColor,
    border_color: Option<RgbaColor>,
) {
    let border_w = if border_color.is_some() { 2.0 } else { 0.0 };
    let pad = radius + border_w + 2.0;
    let min_x = ((cx - pad).floor() as i32).max(0);
    let max_x = ((cx + pad).ceil() as i32).min(canvas.width() as i32 - 1);
    let min_y = ((cy - pad).floor() as i32).max(0);
    let max_y = ((cy + pad).ceil() as i32).min(canvas.height() as i32 - 1);

    for py in min_y..=max_y {
        let dy = (py as f32 + 0.5) - cy;
        for px in min_x..=max_x {
            let dx = (px as f32 + 0.5) - cx;
            let sd = (dx * dx + dy * dy).sqrt() - radius;
            let fill_cov = (0.5 - sd).clamp(0.0, 1.0);
            if fill_cov > 0.0 {
                canvas.blend_pixel_coverage(px, py, fill_color, fill_cov);
            }
            if let Some(border) = border_color {
                let ring_cov = (0.5 - (sd.abs() - border_w * 0.5)).clamp(0.0, 1.0);
                if ring_cov > 0.0 {
                    canvas.blend_pixel_coverage(px, py, border, ring_cov);
                }
            }
        }
    }
}

/// Applies irreversible pixelation (block-averaged mosaic) inside a rectangular region.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `x` - Left X coordinate.
/// * `y` - Top Y coordinate.
/// * `w` - Region width.
/// * `h` - Region height.
/// * `block_size` - Mosaic cell size in pixels (`>= 2`).
///
/// # Returns
/// * `()` - Overwrites pixels inside the clipped rectangle with averaged cell blocks.
///
/// # Errors / Exceptions
/// * None. Clamps safely to image bounds.
///
/// # Examples
/// ```ignore
/// apply_mosaic_rect(&mut img, 10.0, 10.0, 60.0, 30.0, 10);
/// ```
fn apply_mosaic_rect(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, block_size: u32) {
    let x0 = (x.floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = (y.floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((x + w).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((y + h).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let bs = block_size.max(2);
    let mut by = y0;
    while by < y1 {
        let cell_y_end = (by + bs).min(y1);
        let mut bx = x0;
        while bx < x1 {
            let cell_x_end = (bx + bs).min(x1);
            let avg = average_block_color(canvas, bx, by, cell_x_end, cell_y_end);
            for py in by..cell_y_end {
                for px in bx..cell_x_end {
                    let _ = canvas.set_pixel(px, py, avg);
                }
            }
            bx = cell_x_end;
        }
        by = cell_y_end;
    }
}

/// Applies irreversible mosaic redaction along a freehand brush path.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `points` - Brush stroke vertices.
/// * `radius` - Brush radius in pixels.
/// * `block_size` - Mosaic cell size in pixels (`>= 2`).
///
/// # Returns
/// * `()` - Replaces covered pixels with aligned mosaic block colors.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// apply_mosaic_brush(&mut img, &pts, 12.0, 8);
/// ```
fn apply_mosaic_brush(canvas: &mut RgbaImage, points: &[Point2D], radius: f32, block_size: u32) {
    if points.is_empty() {
        return;
    }
    let snapshot = canvas.clone();
    let bs = block_size.max(2);
    let (mut min_xf, mut max_xf) = (f32::MAX, f32::MIN);
    let (mut min_yf, mut max_yf) = (f32::MAX, f32::MIN);
    for p in points {
        min_xf = min_xf.min(p.x);
        max_xf = max_xf.max(p.x);
        min_yf = min_yf.min(p.y);
        max_yf = max_yf.max(p.y);
    }

    let min_x = ((min_xf - radius).floor() as i32).max(0) as u32;
    let max_x = ((max_xf + radius).ceil() as i32).min(canvas.width() as i32) as u32;
    let min_y = ((min_yf - radius).floor() as i32).max(0) as u32;
    let max_y = ((max_yf + radius).ceil() as i32).min(canvas.height() as i32) as u32;

    for py in min_y..max_y {
        let fy = py as f32 + 0.5;
        for px in min_x..max_x {
            let fx = px as f32 + 0.5;
            if polyline_distance(points, fx, fy) <= radius {
                let gx = (px / bs) * bs;
                let gy = (py / bs) * bs;
                let gx_end = (gx + bs).min(snapshot.width());
                let gy_end = (gy + bs).min(snapshot.height());
                let avg = average_block_color(&snapshot, gx, gy, gx_end, gy_end);
                let _ = canvas.set_pixel(px, py, avg);
            }
        }
    }
}

/// Computes the arithmetic mean RGBA color of rectangle `[x0..x1, y0..y1)`.
///
/// # Arguments
/// * `image` - Source image buffer.
/// * `x0` - Inclusive left bound.
/// * `y0` - Inclusive top bound.
/// * `x1` - Exclusive right bound.
/// * `y1` - Exclusive bottom bound.
///
/// # Returns
/// * [`RgbaColor`] - Mean pixel color across the block.
///
/// # Errors / Exceptions
/// * None. Returns transparent black if the region is empty.
///
/// # Examples
/// ```ignore
/// let c = average_block_color(&img, 0, 0, 8, 8);
/// ```
fn average_block_color(image: &RgbaImage, x0: u32, y0: u32, x1: u32, y1: u32) -> RgbaColor {
    let (mut sr, mut sg, mut sb, mut sa, mut count) = (0u64, 0u64, 0u64, 0u64, 0u64);
    for py in y0..y1 {
        for px in x0..x1 {
            if let Some(c) = image.pixel(px, py) {
                sr += u64::from(c.r);
                sg += u64::from(c.g);
                sb += u64::from(c.b);
                sa += u64::from(c.a);
                count += 1;
            }
        }
    }
    if count == 0 {
        return RgbaColor::transparent();
    }
    RgbaColor::new(
        (sr / count) as u8,
        (sg / count) as u8,
        (sb / count) as u8,
        (sa / count) as u8,
    )
}

/// Applies irreversible separable two-pass box blur (approximating Gaussian blur) inside a rectangle.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `x` - Left X coordinate.
/// * `y` - Top Y coordinate.
/// * `w` - Region width.
/// * `h` - Region height.
/// * `radius` - Blur kernel radius in pixels (`1..=64`).
///
/// # Returns
/// * `()` - Replaces the rectangle pixels with blurred values.
///
/// # Errors / Exceptions
/// * None. Clamps safely to image bounds.
///
/// # Examples
/// ```ignore
/// apply_blur_rect(&mut img, 20.0, 20.0, 80.0, 40.0, 8);
/// ```
fn apply_blur_rect(canvas: &mut RgbaImage, x: f32, y: f32, w: f32, h: f32, radius: u32) {
    let x0 = (x.floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = (y.floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((x + w).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((y + h).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let blurred = box_blur_region(canvas, x0, y0, x1, y1, radius);
    let rw = x1 - x0;
    for ry in 0..(y1 - y0) {
        for rx in 0..rw {
            if let Some(c) = blurred.pixel(rx, ry) {
                let _ = canvas.set_pixel(x0 + rx, y0 + ry, c);
            }
        }
    }
}

/// Applies irreversible blur redaction along a freehand brush path.
///
/// # Arguments
/// * `canvas` - Target RGBA8 image modified in place.
/// * `points` - Brush stroke vertices.
/// * `brush_radius` - Brush radius in pixels.
/// * `blur_radius` - Blur kernel radius in pixels (`1..=64`).
///
/// # Returns
/// * `()` - Overwrites pixels inside the brush mask with blurred pixels.
///
/// # Errors / Exceptions
/// * None. Out-of-bounds pixels are clipped.
///
/// # Examples
/// ```ignore
/// apply_blur_brush(&mut img, &pts, 14.0, 8);
/// ```
fn apply_blur_brush(
    canvas: &mut RgbaImage,
    points: &[Point2D],
    brush_radius: f32,
    blur_radius: u32,
) {
    if points.is_empty() {
        return;
    }
    let (mut min_xf, mut max_xf) = (f32::MAX, f32::MIN);
    let (mut min_yf, mut max_yf) = (f32::MAX, f32::MIN);
    for p in points {
        min_xf = min_xf.min(p.x);
        max_xf = max_xf.max(p.x);
        min_yf = min_yf.min(p.y);
        max_yf = max_yf.max(p.y);
    }

    let x0 = ((min_xf - brush_radius).floor() as i32).clamp(0, canvas.width() as i32) as u32;
    let y0 = ((min_yf - brush_radius).floor() as i32).clamp(0, canvas.height() as i32) as u32;
    let x1 = ((max_xf + brush_radius).ceil() as i32).clamp(0, canvas.width() as i32) as u32;
    let y1 = ((max_yf + brush_radius).ceil() as i32).clamp(0, canvas.height() as i32) as u32;
    if x0 >= x1 || y0 >= y1 {
        return;
    }

    let blurred = box_blur_region(canvas, x0, y0, x1, y1, blur_radius);
    for py in y0..y1 {
        let fy = py as f32 + 0.5;
        for px in x0..x1 {
            let fx = px as f32 + 0.5;
            if polyline_distance(points, fx, fy) <= brush_radius {
                if let Some(c) = blurred.pixel(px - x0, py - y0) {
                    let _ = canvas.set_pixel(px, py, c);
                }
            }
        }
    }
}

/// Computes a 2-pass separable box blur over region `[x0..x1, y0..y1)` of `source`.
///
/// # Arguments
/// * `source` - Source image buffer.
/// * `x0` - Inclusive region left X.
/// * `y0` - Inclusive region top Y.
/// * `x1` - Exclusive region right X.
/// * `y1` - Exclusive region bottom Y.
/// * `radius` - Kernel radius (`>= 1`).
///
/// # Returns
/// * [`RgbaImage`] - Blurred sub-image of size `(x1 - x0) x (y1 - y0)`.
///
/// # Errors / Exceptions
/// * None. Assumes `x1 > x0` and `y1 > y0`.
///
/// # Examples
/// ```ignore
/// let blurred = box_blur_region(&img, 0, 0, 32, 32, 4);
/// ```
fn box_blur_region(
    source: &RgbaImage,
    x0: u32,
    y0: u32,
    x1: u32,
    y1: u32,
    radius: u32,
) -> RgbaImage {
    let rw = (x1 - x0) as usize;
    let rh = (y1 - y0) as usize;
    let r = radius as i32;

    // Extract ROI first
    let mut cur = vec![0u8; rw * rh * 4];
    for ry in 0..rh {
        for rx in 0..rw {
            let c = source
                .pixel(x0 + rx as u32, y0 + ry as u32)
                .unwrap_or(RgbaColor::transparent());
            let off = (ry * rw + rx) * 4;
            cur[off..off + 4].copy_from_slice(&c.to_array());
        }
    }

    // Two iterations of separable horizontal+vertical box blur produce a smooth quasi-Gaussian result
    let mut tmp = vec![0u8; rw * rh * 4];
    for _ in 0..2 {
        // Horizontal pass
        for ry in 0..rh {
            for rx in 0..rw {
                let (mut sr, mut sg, mut sb, mut sa, mut cnt) = (0u32, 0u32, 0u32, 0u32, 0u32);
                let lo = (rx as i32 - r).max(0) as usize;
                let hi = (rx as i32 + r).min(rw as i32 - 1) as usize;
                for sx in lo..=hi {
                    let off = (ry * rw + sx) * 4;
                    sr += u32::from(cur[off]);
                    sg += u32::from(cur[off + 1]);
                    sb += u32::from(cur[off + 2]);
                    sa += u32::from(cur[off + 3]);
                    cnt += 1;
                }
                let dst = (ry * rw + rx) * 4;
                tmp[dst] = (sr / cnt) as u8;
                tmp[dst + 1] = (sg / cnt) as u8;
                tmp[dst + 2] = (sb / cnt) as u8;
                tmp[dst + 3] = (sa / cnt) as u8;
            }
        }
        // Vertical pass
        for ry in 0..rh {
            let lo = (ry as i32 - r).max(0) as usize;
            let hi = (ry as i32 + r).min(rh as i32 - 1) as usize;
            for rx in 0..rw {
                let (mut sr, mut sg, mut sb, mut sa, mut cnt) = (0u32, 0u32, 0u32, 0u32, 0u32);
                for sy in lo..=hi {
                    let off = (sy * rw + rx) * 4;
                    sr += u32::from(tmp[off]);
                    sg += u32::from(tmp[off + 1]);
                    sb += u32::from(tmp[off + 2]);
                    sa += u32::from(tmp[off + 3]);
                    cnt += 1;
                }
                let dst = (ry * rw + rx) * 4;
                cur[dst] = (sr / cnt) as u8;
                cur[dst + 1] = (sg / cnt) as u8;
                cur[dst + 2] = (sb / cnt) as u8;
                cur[dst + 3] = (sa / cnt) as u8;
            }
        }
    }

    RgbaImage::new(rw as u32, rh as u32, cur).unwrap_or_else(|_| source.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undo_redo_stack_respects_50_step_limit() {
        let base = RgbaImage::filled(64, 64, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, DEFAULT_MAX_HISTORY);

        for i in 0..60u32 {
            session
                .add_item(AnnotationKind::StepNumber {
                    center: Point2D::new(10.0 + (i % 5) as f32 * 8.0, 20.0),
                    number: 0,
                    radius: 8.0,
                    fill_color: RgbaColor::rgb(220, 38, 38),
                    text_color: RgbaColor::white(),
                    border_color: None,
                    font_size: 10.0,
                })
                .expect("add ok");
        }

        assert_eq!(session.items().len(), 60);
        assert_eq!(session.snapshot().undo_count, 50);

        let mut undone = 0usize;
        while session.undo() {
            undone += 1;
        }
        assert_eq!(undone, 50);
        assert_eq!(session.items().len(), 10);

        assert!(session.redo());
        assert_eq!(session.items().len(), 11);
    }

    #[test]
    fn mosaic_and_blur_burn_irreversibly_into_output_pixels() {
        // Checkerboard high-contrast secret pattern
        let mut base = RgbaImage::filled(32, 32, RgbaColor::black()).expect("valid");
        for y in 0..32 {
            for x in 0..32 {
                let c = if (x + y) % 2 == 0 {
                    RgbaColor::white()
                } else {
                    RgbaColor::black()
                };
                base.set_pixel(x, y, c);
            }
        }

        let mut session = AnnotationSession::new(base.clone(), 50);
        session
            .add_item(AnnotationKind::MosaicRect {
                x: 0.0,
                y: 0.0,
                width: 16.0,
                height: 16.0,
                block_size: 8,
            })
            .expect("mosaic ok");
        session
            .add_item(AnnotationKind::BlurRect {
                x: 16.0,
                y: 16.0,
                width: 16.0,
                height: 16.0,
                radius: 4,
            })
            .expect("blur ok");

        let out = session.render_composited();
        // Mosaic cell averages black (0) and white (255) -> uniform gray ~127
        let m0 = out.pixel(0, 0).expect("px");
        let m1 = out.pixel(1, 0).expect("px");
        assert_eq!(m0, m1);
        assert!(m0.r > 100 && m0.r < 155);

        // Blur region averages high-contrast checkerboard -> gray ~127
        let b = out.pixel(24, 24).expect("px");
        assert!(b.r > 100 && b.r < 155);

        // Untouched corner remains sharp
        assert_eq!(out.pixel(31, 0), base.pixel(31, 0));
    }

    #[test]
    fn all_primitives_render_and_hit_test() {
        let base = RgbaImage::filled(200, 160, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);

        let rect_id = session
            .add_item(AnnotationKind::Rect {
                x: 10.0,
                y: 10.0,
                width: 60.0,
                height: 40.0,
                stroke_color: RgbaColor::rgb(255, 0, 0),
                stroke_width: 3.0,
                fill_color: None,
                corner_radius: 6.0,
            })
            .expect("rect");
        let ellipse_id = session
            .add_item(AnnotationKind::Ellipse {
                x: 90.0,
                y: 10.0,
                width: 60.0,
                height: 40.0,
                stroke_color: RgbaColor::rgb(0, 128, 0),
                stroke_width: 3.0,
                fill_color: None,
            })
            .expect("ellipse");
        let arrow_id = session
            .add_item(AnnotationKind::Arrow {
                start: Point2D::new(10.0, 80.0),
                end: Point2D::new(90.0, 80.0),
                color: RgbaColor::rgb(0, 0, 255),
                stroke_width: 3.0,
                head_length: 14.0,
                head_width: 10.0,
            })
            .expect("arrow");
        let hi_id = session
            .add_item(AnnotationKind::Highlighter {
                points: vec![Point2D::new(10.0, 110.0), Point2D::new(100.0, 110.0)],
                color: RgbaColor::new(255, 255, 0, 180),
                stroke_width: 14.0,
            })
            .expect("highlighter");
        let text_id = session
            .add_item(AnnotationKind::Text {
                x: 110.0,
                y: 90.0,
                text: "Note 1".to_string(),
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: Some(RgbaColor::rgb(255, 248, 200)),
                padding: 4.0,
                corner_radius: 3.0,
                raster_bitmap: None,
            })
            .expect("text");

        assert_eq!(session.hit_test(10.0, 25.0, 4.0), Some(rect_id));
        assert_eq!(session.hit_test(120.0, 10.0, 4.0), Some(ellipse_id));
        assert_eq!(session.hit_test(50.0, 80.0, 4.0), Some(arrow_id));
        assert_eq!(session.hit_test(50.0, 110.0, 4.0), Some(hi_id));
        assert_eq!(session.hit_test(125.0, 98.0, 4.0), Some(text_id));

        let rendered = session.render_composited();
        // Arrow shaft pixel is blue
        assert_eq!(rendered.pixel(40, 80), Some(RgbaColor::rgb(0, 0, 255)));
        // Highlighter turns white background yellowish (blue channel reduced)
        let hi_px = rendered.pixel(40, 110).expect("px");
        assert_eq!(hi_px.r, 255);
        assert_eq!(hi_px.g, 255);
        assert!(hi_px.b < 150);
    }
}
