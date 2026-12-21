//! Restyling and selection-outline helpers for [`AnnotationSession`].

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaColor;

use super::composite;
use super::{AnnotationKind, LineStyle, Point2D, SelectionOutline};

/// Returns the FastStone-style outline for one annotation primitive.
///
/// Lines and arrows yield a segment. Callouts yield the union of the bubble and tail so the
/// dashed box and marquee cover the whole annotation. Callout resize handles still sit on the
/// bubble via [`callout_bubble_outline`]. Every other primitive yields the padded damage rectangle.
///
/// # Arguments
/// * `kind` - Annotation primitive.
///
/// # Returns
/// * [`SelectionOutline`] - Dashed selection indicator geometry in image pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let outline = outline_for_kind(&item.kind);
/// ```
pub(super) fn outline_for_kind(kind: &AnnotationKind) -> SelectionOutline {
    match kind {
        AnnotationKind::Line { start, end, .. } | AnnotationKind::Arrow { start, end, .. } => {
            SelectionOutline::Line {
                start: *start,
                end: *end,
            }
        }
        _ => {
            let (x0, y0, x1, y1) = composite::annotation_bounds(kind);
            SelectionOutline::Rect {
                x: x0,
                y: y0,
                w: (x1 - x0).max(0),
                h: (y1 - y0).max(0),
            }
        }
    }
}

/// Returns the bubble-only outline used to place callout resize handles.
///
/// The dashed selection box still uses [`outline_for_kind`] so the tail stays inside the
/// marquee and hover target. Handles sit on the bubble so dragging a corner resizes the
/// text box rather than the union of bubble and tail.
///
/// # Arguments
/// * `kind` - Callout annotation.
///
/// # Returns
/// * `SelectionOutline` - Bubble rectangle, or the full outline for other kinds.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let bubble = callout_bubble_outline(&item.kind);
/// ```
pub(super) fn callout_bubble_outline(kind: &AnnotationKind) -> SelectionOutline {
    let AnnotationKind::Callout {
        x,
        y,
        text,
        font_size,
        padding,
        raster_bitmap,
        ..
    } = kind
    else {
        return outline_for_kind(kind);
    };
    let (tw, th) = if let Some(bmp) = raster_bitmap {
        (bmp.width as f32, bmp.height as f32)
    } else {
        crate::text_render::measure_text(text, *font_size)
    };
    let ink = if raster_bitmap.is_some() {
        3.0
    } else {
        crate::text_render::glyph_ink_pad(*font_size)
    };
    let x0 = (*x - *padding - ink).floor() as i32;
    let y0 = (*y - *padding - ink).floor() as i32;
    let x1 = (*x + tw + *padding + ink).ceil() as i32;
    let y1 = (*y + th + *padding + ink).ceil() as i32;
    SelectionOutline::Rect {
        x: x0,
        y: y0,
        w: (x1 - x0).max(0),
        h: (y1 - y0).max(0),
    }
}

/// One named resize handle and its image-space position.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ResizeHandlePoint {
    /// Handle identity used by [`crate::AnnotationSession::resize_item`].
    pub handle: crate::capture_math::ResizeHandle,
    /// Handle center in image pixels.
    pub point: Point2D,
}

impl super::AnnotationSession {
    /// Returns a restyled copy of one annotation.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Target annotation identifier.
    /// * `color` - New stroke or fill color.
    /// * `stroke_width` - New stroke width in pixels. For a highlighter this is the stored nib width.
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
        Ok(Self::restyle_kind(
            item.kind.clone(),
            color,
            stroke_width,
            line_style,
        ))
    }

    /// Applies a new stroke color, stroke width, and line style to one shape annotation.
    ///
    /// Text and callout items are left unchanged. Their glyphs are re-rasterized by the shell
    /// when the user changes font or color, and a stroke or dash edit must not rewrite them.
    ///
    /// # Arguments
    /// * `kind` - Annotation variant to update.
    /// * `color` - Replacement RGBA8 foreground/stroke color.
    /// * `stroke_width` - Replacement stroke thickness in pixels. Highlighter callers pass the nib width.
    /// * `line_style` - Replacement solid or dashed stroke pattern.
    ///
    /// # Returns
    /// * `AnnotationKind` - Updated annotation variant.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let updated = AnnotationSession::restyle_kind(kind, RgbaColor::black(), 3.0, LineStyle::Solid);
    /// ```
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
            } => {
                *c = color;
                *sw = stroke_width;
            }
            AnnotationKind::Highlighter {
                color: c,
                stroke_width: sw,
                ..
            } => {
                *c = RgbaColor::new(color.r, color.g, color.b, c.a);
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
            AnnotationKind::Mask { mask_color, .. } => {
                *mask_color = color;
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
    ///     color: RgbaColor::black(), stroke_width: 2.0, line_style: LineStyle::Solid,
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
            .map(|item| outline_for_kind(&item.kind))
    }

    /// Returns the resize handles that native shells should draw for annotation `id`.
    ///
    /// Handle centers match [`Self::hit_test_handle`] and the dashed selection indicator, so a
    /// click on a painted handle resizes the same annotation the user sees.
    ///
    /// # Arguments
    /// * `&self` - Session reference.
    /// * `id` - Annotation identifier.
    ///
    /// # Returns
    /// * `Option<Vec<ResizeHandlePoint>>` - Handle list, or `None` when `id` is absent.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible lookup.
    ///
    /// # Examples
    /// ```ignore
    /// let handles = session.resize_handles(id).unwrap_or_default();
    /// ```
    #[must_use]
    pub fn resize_handles(&self, id: u64) -> Option<Vec<ResizeHandlePoint>> {
        self.items
            .iter()
            .find(|item| item.id == id)
            .map(|item| super::hit_test::resize_handle_points(&item.kind))
    }
}

#[cfg(test)]
mod tests {
    use crate::annotate::{AnnotationKind, AnnotationSession, LineStyle, Point2D};
    use crate::image_buf::{RgbaColor, RgbaImage};

    #[test]
    fn restyle_highlighter_keeps_tint_alpha() {
        let base = RgbaImage::filled(40, 20, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 8);
        let id = session
            .add_item(AnnotationKind::Highlighter {
                points: vec![Point2D::new(4.0, 8.0), Point2D::new(30.0, 8.0)],
                color: RgbaColor::new(255, 220, 0, 145),
                stroke_width: 14.0,
            })
            .expect("highlighter");
        let restyled = session
            .update_selected_style(id, RgbaColor::rgb(0, 120, 255), 18.0, LineStyle::Solid)
            .expect("restyle");
        match restyled {
            AnnotationKind::Highlighter {
                color,
                stroke_width,
                ..
            } => {
                assert_eq!(color, RgbaColor::new(0, 120, 255, 145));
                assert_eq!(stroke_width, 18.0);
            }
            other => panic!("expected highlighter, got {other:?}"),
        }
    }

    #[test]
    fn restyle_leaves_text_and_callout_unchanged() {
        let base = RgbaImage::filled(80, 40, RgbaColor::white()).expect("valid");
        let mut session = AnnotationSession::new(base, 8);
        let text_id = session
            .add_item(AnnotationKind::Text {
                x: 4.0,
                y: 4.0,
                text: "Hi".into(),
                font_family: Some("Arial".into()),
                font_size: 18.0,
                text_color: RgbaColor::rgb(10, 20, 30),
                background_color: None,
                padding: 6.0,
                corner_radius: 4.0,
                raster_bitmap: None,
            })
            .expect("text");
        let original = session
            .items()
            .iter()
            .find(|item| item.id == text_id)
            .expect("item")
            .kind
            .clone();
        let restyled = session
            .update_selected_style(text_id, RgbaColor::rgb(255, 0, 0), 22.0, LineStyle::Dashed)
            .expect("restyle");
        assert_eq!(restyled, original);
    }
}
