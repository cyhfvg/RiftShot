//! `FastStone` Capture-style annotation model, interactive hit-testing, Undo/Redo stack, and burn-in rasterizer.

mod blur;
mod callout;
mod composite;
mod crop;
mod dash;
mod drag;
mod duplicate;
mod geometry;
mod hit_test;
mod mosaic;
mod raster;
mod raster_veil;
pub use callout::{TextBoxStyle, compute_callout_tail_base};
mod session;
mod session_history;
#[cfg(test)]
mod session_revision_tests;
mod session_style;
#[cfg(test)]
mod tests;
mod text_resize;
mod transform;

pub use crop::crop_session;
pub use drag::DragPatch;
pub use duplicate::duplicate_item;
pub use session::AnnotationSession;
pub use session_style::ResizeHandlePoint;
pub use transform::{flipped_session, rotated_session};

use serde::{Deserialize, Serialize};

use crate::error::CoreResult;
use crate::image_buf::{RgbaColor, RgbaImage};
use geometry::validate_annotation;
use raster::rasterize_kind;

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

/// Maps a UI stroke width (`1..=32`) to a privacy redaction radius or block size.
///
/// Default stroke `3` becomes `16` image pixels so `HiDPI` text is not still readable.
///
/// # Arguments
/// * `stroke_width` - Toolbar stroke preset in pixels.
///
/// # Returns
/// * `u32` - Redaction block or blur radius, at least `10`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::stroke_width_to_redaction_px;
///
/// assert_eq!(stroke_width_to_redaction_px(3.0), 16);
/// assert_eq!(stroke_width_to_redaction_px(2.0), 10);
/// ```
pub fn stroke_width_to_redaction_px(stroke_width: f32) -> u32 {
    const CURVE: [(f32, u32); 6] = [
        (2.0, 10),
        (3.0, 16),
        (5.0, 22),
        (8.0, 30),
        (14.0, 42),
        (22.0, 56),
    ];
    let width = if stroke_width.is_finite() {
        stroke_width.clamp(1.0, 32.0)
    } else {
        3.0
    };
    if width <= CURVE[0].0 {
        return CURVE[0].1;
    }
    for pair in CURVE.windows(2) {
        let (x0, y0) = pair[0];
        let (x1, y1) = pair[1];
        if width <= x1 {
            let t = (width - x0) / (x1 - x0);
            let value = y0 as f32 + (y1 as f32 - y0 as f32) * t;
            return value.round() as u32;
        }
    }
    CURVE[CURVE.len() - 1].1
}

/// Optional pre-rasterized RGBA glyph bitmap. Pixel bytes are reference-counted, so clones and undo snapshots share them.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RasterTextBitmap {
    /// Bitmap width in pixels.
    pub width: u32,
    /// Bitmap height in pixels.
    pub height: u32,
    /// Row-major RGBA8 bytes (`width * height * 4`), shared across clones and undo snapshots.
    #[serde(with = "shared_bytes")]
    pub rgba: std::sync::Arc<[u8]>,
}

mod shared_bytes {
    use base64::Engine;
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    /// Serializes shared RGBA bytes as a compact Base64 string.
    ///
    /// # Arguments
    /// * `bytes` - Shared row-major RGBA8 buffer.
    /// * `serializer` - Serde serializer.
    ///
    /// # Returns
    /// * `Result<S::Ok, S::Error>` - Serializer output, or a serde error.
    ///
    /// # Errors / Exceptions
    /// * Returns the serializer error if the string cannot be written.
    ///
    /// # Examples
    /// ```ignore
    /// #[serde(with = "shared_bytes")]
    /// pub rgba: std::sync::Arc<[u8]>,
    /// ```
    pub fn serialize<S>(bytes: &Arc<[u8]>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let encoded = base64::engine::general_purpose::STANDARD.encode(bytes.as_ref());
        Serialize::serialize(&encoded, serializer)
    }

    /// Deserializes a Base64 string into a shared RGBA buffer.
    ///
    /// # Arguments
    /// * `deserializer` - Serde deserializer.
    ///
    /// # Returns
    /// * `Result<Arc<[u8]>, D::Error>` - Shared bytes, or a serde error.
    ///
    /// # Errors / Exceptions
    /// * Returns the deserializer error if the input is not valid Base64.
    ///
    /// # Examples
    /// ```ignore
    /// #[serde(with = "shared_bytes")]
    /// pub rgba: std::sync::Arc<[u8]>,
    /// ```
    pub fn deserialize<'de, D>(deserializer: D) -> Result<Arc<[u8]>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let encoded = String::deserialize(deserializer)?;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(serde::de::Error::custom)?;
        Ok(Arc::from(bytes))
    }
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
        /// Dash pattern for the border stroke (`solid` by default).
        #[serde(default)]
        line_style: LineStyle,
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
        /// Dash pattern for the border stroke (`solid` by default).
        #[serde(default)]
        line_style: LineStyle,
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
        /// Dash pattern for the segment (`solid` by default).
        #[serde(default)]
        line_style: LineStyle,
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
        /// Dash pattern for the shaft (`solid` by default).
        #[serde(default)]
        line_style: LineStyle,
    },

    /// Freehand pen stroke drawn with a solid round cap and join.
    Pen {
        /// Ordered polyline vertices in pixels.
        points: Vec<Point2D>,
        /// Stroke color.
        color: RgbaColor,
        /// Pen nib width in pixels.
        stroke_width: f32,
    },

    /// Eraser stroke that paints destination-out, revealing the base image underneath.
    Eraser {
        /// Ordered polyline vertices in pixels.
        points: Vec<Point2D>,
        /// Eraser nib width in pixels.
        stroke_width: f32,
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

    /// Text callout with configurable font family, font size, foreground color, and optional rounded background box.
    Text {
        /// Top-left anchor X in pixels.
        x: f32,
        /// Top-left anchor Y in pixels.
        y: f32,
        /// UTF-8 annotation text.
        text: String,
        /// Optional platform font family name (e.g. `"Helvetica Neue"`, `"PingFang SC"`, `"Segoe UI"`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font_family: Option<String>,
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

    /// Rectangular mosaic redaction burned irreversibly into pixels on export.
    ///
    /// Each cell is an opaque tile from a fixed grid pattern. The tile does not
    /// depend on the pixels under the cell.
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

    /// Freehand brush mosaic redaction along a stroke path.
    ///
    /// Covered pixels take the same content-independent tile as `MosaicRect`.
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
    /// Spotlight: dims everything outside `(x, y, width, height)` with a translucent dark
    /// veil so the focused region pops out. `mask_color` defaults to black alpha 90.
    Spotlight {
        /// Region left X in pixels.
        x: f32,
        /// Region top Y in pixels.
        y: f32,
        /// Region width in pixels.
        width: f32,
        /// Region height in pixels.
        height: f32,
        /// Translucent veil color (alpha `0..=255`, default 90).
        #[serde(default = "default_mask_color")]
        mask_color: RgbaColor,
    },
    /// Mask: fills a rectangular region with a translucent veil (alpha `0..=255`,
    /// default 255 = opaque black) while leaving everything outside untouched.
    ///
    /// Unlike [`AnnotationKind::Spotlight`] this covers only the region itself.
    Mask {
        /// Region left X in pixels.
        x: f32,
        /// Region top Y in pixels.
        y: f32,
        /// Region width in pixels.
        width: f32,
        /// Region height in pixels.
        height: f32,
        /// Mask veil color (alpha `0..=255`).
        #[serde(default = "default_mask_color")]
        mask_color: RgbaColor,
    },

    /// Speech-bubble callout: rounded text box with a triangular tail pointing
    /// at a target control (`tail_tip`). One drag writes "arrow + text" in a single stroke.
    Callout {
        /// Bubble body left X in pixels.
        x: f32,
        /// Bubble body top Y in pixels.
        y: f32,
        /// UTF-8 bubble text.
        text: String,
        /// Optional platform font family name.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        font_family: Option<String>,
        /// Character height in pixels.
        font_size: f32,
        /// Foreground text color.
        text_color: RgbaColor,
        /// Optional background box fill color.
        #[serde(default)]
        background_color: Option<RgbaColor>,
        /// Padding around text inside the bubble body.
        #[serde(default = "default_text_padding")]
        padding: f32,
        /// Bubble corner radius in pixels.
        #[serde(default)]
        corner_radius: f32,
        /// Visual background treatment preset.
        #[serde(default)]
        style: TextBoxStyle,
        /// Tail apex point the bubble points at (image pixels).
        tail_tip: Point2D,
        /// Optional native-rendered RGBA glyph bitmap (shells rasterize CJK/system fonts).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        raster_bitmap: Option<RasterTextBitmap>,
    },
}

/// Stroke line style for stroked shape annotations (`Rect`, `RoundedRect`, `Ellipse`, ...).
///
/// Serialized as `"solid"` (default) or `"dashed"`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum LineStyle {
    /// Continuous solid stroke (default).
    #[default]
    Solid,
    /// Dashed stroke with a `dash:gap` ratio of roughly `3:2` of the stroke width.
    Dashed,
}

/// Default line style (`LineStyle::Solid`).
///
/// Used as the serde default for `line_style` fields.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`LineStyle`] - Default stroke style.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_line_style(), LineStyle::Solid);
/// ```
#[allow(dead_code)] // serde `default = "default_line_style"` keeps it reachable
const fn default_line_style() -> LineStyle {
    LineStyle::Solid
}

/// Default veil color for Spotlight / Mask annotations (black, alpha `90`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`RgbaColor`] - Default translucent black veil.
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_mask_color(), RgbaColor::new(0, 0, 0, 90));
/// ```
const fn default_mask_color() -> RgbaColor {
    RgbaColor::new(0, 0, 0, 90)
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

/// Geometric outline used by native editor shells to render FastStone-style black dashed selection indicators.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(tag = "shape", rename_all = "snake_case")]
pub enum SelectionOutline {
    /// Padded axis-aligned bounding rectangle `(x, y, width, height)` in image pixels.
    Rect {
        /// Left X in image pixels.
        x: i32,
        /// Top Y in image pixels.
        y: i32,
        /// Width in image pixels (`>= 0`).
        w: i32,
        /// Height in image pixels (`>= 0`).
        h: i32,
    },
    /// Directed two-point segment `(start -> end)` in image pixels (used for `Line` and `Arrow`).
    Line {
        /// Segment start point in image pixels.
        start: Point2D,
        /// Segment end point in image pixels.
        end: Point2D,
    },
}

impl SelectionOutline {
    /// Returns whether `(x, y)` in image pixels lies within `tolerance` pixels of this selection outline.
    ///
    /// `Rect` outlines match points within `tolerance` of any of the four edges and inside the
    /// edge-expanded bounds; `Line` outlines match points within `tolerance` of the segment.
    ///
    /// # Arguments
    /// * `x` - Query X in image pixels.
    /// * `y` - Query Y in image pixels.
    /// * `tolerance` - Maximum distance from the outline (image pixels, `>= 0`).
    ///
    /// # Returns
    /// * `bool` - `true` when the point is on/near the outline.
    pub fn hit_test(&self, x: f32, y: f32, tolerance: f32) -> bool {
        let tol = tolerance.max(0.0);
        match *self {
            SelectionOutline::Rect { x: rx, y: ry, w, h } => {
                let left = rx as f32;
                let top = ry as f32;
                let right = left + (w.max(0)) as f32;
                let bottom = top + (h.max(0)) as f32;
                let within =
                    x >= left - tol && x <= right + tol && y >= top - tol && y <= bottom + tol;
                let on_edge = (x - left).abs() <= tol
                    || (x - right).abs() <= tol
                    || (y - top).abs() <= tol
                    || (y - bottom).abs() <= tol;
                within && on_edge
            }
            SelectionOutline::Line { start, end } => {
                crate::text_render::dist_point_to_segment(x, y, start.x, start.y, end.x, end.y)
                    <= tol
            }
        }
    }
}

/// Computes the circular eraser nib diameter in image pixels from a toolbar stroke preset (`stroke_size`).
///
/// Maps toolbar stroke presets (`2..=22`) proportionally (`4.0..=39.6` px diameter) so every
/// stroke preset produces a distinct eraser thickness matching its feathered cursor indicator.
///
/// # Arguments
/// * `stroke_size` - Selected toolbar stroke width in pixels.
///
/// # Returns
/// * `f32` - Effective eraser nib diameter in image pixels (`>= 4.0`).
///
/// # Errors / Exceptions
/// * None. Non-finite inputs fall back to `8.0`.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::eraser_nib_diameter;
///
/// assert_eq!(eraser_nib_diameter(2.0), 4.0);
/// assert!((eraser_nib_diameter(10.0) - 18.0).abs() < 1e-4);
/// ```
#[must_use]
pub fn eraser_nib_diameter(stroke_size: f32) -> f32 {
    if !stroke_size.is_finite() {
        return 8.0;
    }
    (stroke_size * 1.8).max(4.0)
}

/// Computes the highlighter nib width in image pixels from a toolbar stroke preset.
///
/// Drawing a highlighter uses `max(14, stroke_size * 4.5)`. Restyling a selected highlighter
/// from the stroke dropdown must apply the same mapping so the mark stays a wide tint.
///
/// # Arguments
/// * `stroke_size` - Selected toolbar stroke width in pixels.
///
/// # Returns
/// * `f32` - Highlighter nib width in image pixels (`>= 14.0`).
///
/// # Errors / Exceptions
/// * None. Non-finite inputs fall back to `14.0`.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::highlighter_nib_width;
///
/// assert_eq!(highlighter_nib_width(2.0), 14.0);
/// assert!((highlighter_nib_width(8.0) - 36.0).abs() < 1e-4);
/// ```
#[must_use]
pub fn highlighter_nib_width(stroke_size: f32) -> f32 {
    if !stroke_size.is_finite() {
        return 14.0;
    }
    (stroke_size * 4.5).max(14.0)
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
/// use riftshot_core::annotate::{AnnotationItem, AnnotationKind, LineStyle, Point2D, render_annotations};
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
///         line_style: LineStyle::Solid,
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
        rasterize_kind(&mut canvas, base, &item.kind);
    }
    Ok(canvas)
}
