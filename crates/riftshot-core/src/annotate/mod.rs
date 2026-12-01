//! `FastStone` Capture-style annotation model, interactive hit-testing, Undo/Redo stack, and burn-in rasterizer.

mod composite;
mod crop;
mod drag;
mod duplicate;
mod geometry;
mod mosaic;
mod raster;
mod session;
mod transform;

pub use crop::crop_session;
pub use drag::DragPatch;
pub use duplicate::duplicate_item;
pub use session::AnnotationSession;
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
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::sync::Arc;

    /// Serializes shared RGBA bytes as a plain `u8` sequence.
    ///
    /// # Arguments
    /// * `bytes` - Shared row-major RGBA8 buffer.
    /// * `serializer` - Serde serializer.
    ///
    /// # Returns
    /// * `Result<S::Ok, S::Error>` - Serializer output, or a serde error.
    ///
    /// # Errors / Exceptions
    /// * Returns the serializer error if the sequence cannot be written.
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
        Serialize::serialize(bytes.as_ref(), serializer)
    }

    /// Deserializes a `u8` sequence into a shared RGBA buffer.
    ///
    /// # Arguments
    /// * `deserializer` - Serde deserializer.
    ///
    /// # Returns
    /// * `Result<Arc<[u8]>, D::Error>` - Shared bytes, or a serde error.
    ///
    /// # Errors / Exceptions
    /// * Returns the deserializer error if the input is not a `u8` sequence.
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
        Ok(Arc::from(Vec::<u8>::deserialize(deserializer)?))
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
    fn drag_gesture_collapses_to_one_undo_step() {
        let base = RgbaImage::filled(80, 80, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let id = session
            .add_item(AnnotationKind::Rect {
                x: 10.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
                stroke_color: RgbaColor::black(),
                stroke_width: 2.0,
                fill_color: None,
                corner_radius: 0.0,
            })
            .expect("add");
        session.begin_gesture();
        session.move_item(id, 3.0, 0.0).expect("move");
        session.move_item(id, 4.0, 1.0).expect("move");
        session.move_item(id, 0.0, 0.0).expect("zero");
        session.end_gesture();
        assert_eq!(session.snapshot().undo_count, 2);
        assert!(session.undo());
        match &session.items()[0].kind {
            AnnotationKind::Rect { x, y, .. } => assert_eq!((*x, *y), (10.0, 10.0)),
            other => panic!("unexpected {other:?}"),
        }
        assert_eq!(session.snapshot().undo_count, 1);
    }

    #[test]
    fn rejected_step_badge_does_not_skip_the_next_number() {
        let base = RgbaImage::filled(40, 40, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let rejected = session.add_item(AnnotationKind::StepNumber {
            center: Point2D::new(10.0, 10.0),
            number: 7,
            radius: 0.0,
            fill_color: RgbaColor::rgb(220, 38, 38),
            text_color: RgbaColor::white(),
            border_color: None,
            font_size: 10.0,
        });
        assert!(rejected.is_err());
        assert_eq!(session.next_step_number(), 1);

        let id = session
            .add_item(AnnotationKind::StepNumber {
                center: Point2D::new(10.0, 10.0),
                number: 2,
                radius: 8.0,
                fill_color: RgbaColor::rgb(220, 38, 38),
                text_color: RgbaColor::white(),
                border_color: None,
                font_size: 10.0,
            })
            .expect("add");
        assert_eq!(session.next_step_number(), 3);
        session
            .update_item(
                id,
                AnnotationKind::StepNumber {
                    center: Point2D::new(12.0, 12.0),
                    number: 3,
                    radius: 8.0,
                    fill_color: RgbaColor::rgb(220, 38, 38),
                    text_color: RgbaColor::white(),
                    border_color: None,
                    font_size: 10.0,
                },
            )
            .expect("update");
        assert_eq!(session.next_step_number(), 4);

        session
            .add_item(AnnotationKind::StepNumber {
                center: Point2D::new(20.0, 20.0),
                number: 0,
                radius: 8.0,
                fill_color: RgbaColor::rgb(220, 38, 38),
                text_color: RgbaColor::white(),
                border_color: None,
                font_size: 10.0,
            })
            .expect("auto");
        match &session.items()[1].kind {
            AnnotationKind::StepNumber { number, .. } => assert_eq!(*number, 4),
            other => panic!("unexpected {other:?}"),
        }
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
    fn blur_rect_matches_truncated_window_average() {
        let mut base = RgbaImage::filled(17, 13, RgbaColor::black()).expect("valid");
        for y in 0..13 {
            for x in 0..17 {
                let v = ((x * 17 + y * 9) % 251) as u8;
                base.set_pixel(x, y, RgbaColor::new(v, 255 - v, (x * y) as u8, 200));
            }
        }
        let expected = reference_box_blur(base.as_bytes(), 17, 13, 5);
        let mut session = AnnotationSession::new(base, 50);
        session
            .add_item(AnnotationKind::BlurRect {
                x: 0.0,
                y: 0.0,
                width: 17.0,
                height: 13.0,
                radius: 5,
            })
            .expect("blur ok");
        assert_eq!(session.render_composited().as_bytes(), expected.as_slice());
    }

    /// Direct truncated-window box blur used to lock the prefix-sum implementation.
    fn reference_box_blur(pixels: &[u8], width: usize, height: usize, radius: i32) -> Vec<u8> {
        let mut cur = pixels.to_vec();
        let mut tmp = vec![0u8; cur.len()];
        for _ in 0..2 {
            for y in 0..height {
                for x in 0..width {
                    let lo = (x as i32 - radius).max(0) as usize;
                    let hi = (x as i32 + radius).min(width as i32 - 1) as usize;
                    let mut sum = [0u32; 4];
                    for sx in lo..=hi {
                        let off = (y * width + sx) * 4;
                        for channel in 0..4 {
                            sum[channel] += u32::from(cur[off + channel]);
                        }
                    }
                    let count = (hi - lo + 1) as u32;
                    let dst = (y * width + x) * 4;
                    for channel in 0..4 {
                        tmp[dst + channel] = (sum[channel] / count) as u8;
                    }
                }
            }
            for x in 0..width {
                for y in 0..height {
                    let lo = (y as i32 - radius).max(0) as usize;
                    let hi = (y as i32 + radius).min(height as i32 - 1) as usize;
                    let mut sum = [0u32; 4];
                    for sy in lo..=hi {
                        let off = (sy * width + x) * 4;
                        for channel in 0..4 {
                            sum[channel] += u32::from(tmp[off + channel]);
                        }
                    }
                    let count = (hi - lo + 1) as u32;
                    let dst = (y * width + x) * 4;
                    for channel in 0..4 {
                        cur[dst + channel] = (sum[channel] / count) as u8;
                    }
                }
            }
        }
        cur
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
                font_family: Some("Arial".to_string()),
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
        assert_eq!(session.hit_test(80.0, 83.0, 0.0), Some(arrow_id));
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

        let pen_id = session
            .add_item(AnnotationKind::Pen {
                points: vec![Point2D::new(20.0, 130.0), Point2D::new(100.0, 130.0)],
                color: RgbaColor::black(),
                stroke_width: 6.0,
            })
            .expect("pen");
        assert_eq!(session.hit_test(60.0, 130.0, 0.0), Some(pen_id));

        let eraser_id = session
            .add_item(AnnotationKind::Eraser {
                points: vec![Point2D::new(50.0, 130.0), Point2D::new(70.0, 130.0)],
                stroke_width: 20.0,
            })
            .expect("eraser");
        assert_eq!(session.hit_test(60.0, 130.0, 0.0), Some(eraser_id));
        assert_eq!(session.hit_test(55.0, 130.0, 0.0), Some(eraser_id));

        let erased = session.render_composited();
        // Pen stroke on the erased band vanishes; the surviving pen pixel stays black.
        assert_eq!(erased.pixel(90, 130), Some(RgbaColor::black()));
        assert_eq!(erased.pixel(60, 130).map(|c| c.a), Some(0));

        session.move_item(pen_id, 0.0, -100.0).expect("move pen");
        assert_eq!(session.hit_test(60.0, 30.0, 0.0), Some(pen_id));
    }

    #[test]
    fn eraser_reveals_underlying_redaction() {
        let base = RgbaImage::filled(80, 80, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        session
            .add_item(AnnotationKind::MosaicRect {
                x: 10.0,
                y: 10.0,
                width: 60.0,
                height: 60.0,
                block_size: 8,
            })
            .expect("mosaic");
        session
            .add_item(AnnotationKind::Eraser {
                points: vec![Point2D::new(30.0, 30.0), Point2D::new(50.0, 30.0)],
                stroke_width: 24.0,
            })
            .expect("eraser");
        let out = session.render_composited();
        // Erased band drops to alpha 0 so the base image shows through again.
        assert_eq!(out.pixel(40, 30).map(|c| c.a), Some(0));
        assert!(out.pixel(12, 12).map(|c| c.a).is_some_and(|a| a > 0));
    }

    #[test]
    fn resizing_raster_text_drops_the_stale_bitmap() {
        let base = RgbaImage::filled(80, 80, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let id = session
            .add_item(AnnotationKind::Text {
                x: 10.0,
                y: 10.0,
                text: "A".to_string(),
                font_family: None,
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: None,
                padding: 0.0,
                corner_radius: 0.0,
                raster_bitmap: Some(RasterTextBitmap {
                    width: 8,
                    height: 8,
                    rgba: std::sync::Arc::from([255, 0, 0, 255].repeat(64)),
                }),
            })
            .expect("text");
        session
            .resize_item(
                id,
                crate::capture_math::ResizeHandle::BottomRight,
                0.0,
                40.0,
            )
            .expect("resize");
        match &session.items()[0].kind {
            AnnotationKind::Text {
                font_size,
                raster_bitmap,
                ..
            } => {
                assert!(*font_size > 16.0);
                assert!(raster_bitmap.is_none());
            }
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn raster_text_dragged_off_the_left_edge_is_clipped() {
        let base = RgbaImage::filled(8, 8, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let mut rgba = Vec::with_capacity(64);
        for _row in 0..4 {
            for col in 0..4 {
                if col < 2 {
                    rgba.extend_from_slice(&[0, 0, 255, 255]);
                } else {
                    rgba.extend_from_slice(&[255, 0, 0, 255]);
                }
            }
        }
        session
            .add_item(AnnotationKind::Text {
                x: -2.0,
                y: 0.0,
                text: "A".to_string(),
                font_family: None,
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: None,
                padding: 0.0,
                corner_radius: 0.0,
                raster_bitmap: Some(RasterTextBitmap {
                    width: 4,
                    height: 4,
                    rgba: std::sync::Arc::from(rgba),
                }),
            })
            .expect("text");
        let rendered = session.render_composited();
        assert_eq!(rendered.pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
        assert_eq!(rendered.pixel(2, 0), Some(RgbaColor::white()));
    }

    #[test]
    fn cloned_session_shares_text_bitmap_bytes() {
        let base = RgbaImage::filled(8, 8, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 50);
        let rgba = std::sync::Arc::<[u8]>::from(vec![255, 0, 0, 255]);
        session
            .add_item(AnnotationKind::Text {
                x: 0.0,
                y: 0.0,
                text: "A".to_string(),
                font_family: None,
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: None,
                padding: 0.0,
                corner_radius: 0.0,
                raster_bitmap: Some(RasterTextBitmap {
                    width: 1,
                    height: 1,
                    rgba: std::sync::Arc::clone(&rgba),
                }),
            })
            .expect("text");
        session
            .add_item(AnnotationKind::Rect {
                x: 0.0,
                y: 0.0,
                width: 2.0,
                height: 2.0,
                stroke_color: RgbaColor::black(),
                stroke_width: 1.0,
                fill_color: None,
                corner_radius: 0.0,
            })
            .expect("rect");
        let mut cloned = session.clone();
        assert!(cloned.undo());
        match &cloned.items()[0].kind {
            AnnotationKind::Text {
                raster_bitmap: Some(bmp),
                ..
            } => assert!(std::sync::Arc::ptr_eq(&bmp.rgba, &rgba)),
            other => panic!("expected text, got {other:?}"),
        }
    }

    #[test]
    fn blur_brush_samples_past_the_stroke_edge() {
        let mut base = RgbaImage::filled(20, 8, RgbaColor::white()).expect("base");
        assert!(base.set_pixel(0, 4, RgbaColor::black()));
        let mut session = AnnotationSession::new(base, 50);
        session
            .add_item(AnnotationKind::BlurBrush {
                points: vec![Point2D::new(10.0, 4.0)],
                brush_radius: 2.0,
                blur_radius: 8,
            })
            .expect("brush");
        let rendered = session.render_composited();
        let edge = rendered.pixel(8, 4).expect("edge");
        assert!(edge.r < 255, "stroke edge stayed fully white: {edge:?}");
    }
}
