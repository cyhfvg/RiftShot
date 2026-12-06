//! Restyling and selection-outline helpers for [`AnnotationSession`].

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaColor;

use super::composite;
use super::{AnnotationKind, LineStyle, SelectionOutline};

impl super::AnnotationSession {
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
        Ok(Self::restyle_kind(
            item.kind.clone(),
            color,
            stroke_width,
            line_style,
        ))
    }

    /// Applies a new stroke/text color, stroke width, and line style to one annotation item.
    ///
    /// # Arguments
    /// * `kind` - Annotation variant to update.
    /// * `color` - Replacement RGBA8 foreground/stroke color.
    /// * `stroke_width` - Replacement stroke thickness in pixels.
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
            AnnotationKind::Text {
                text_color,
                raster_bitmap,
                ..
            }
            | AnnotationKind::Callout {
                text_color,
                raster_bitmap,
                ..
            } => {
                *text_color = color;
                if let Some(bmp) = raster_bitmap {
                    let mut tinted = bmp.rgba.to_vec();
                    for px in tinted.chunks_exact_mut(4) {
                        if px[3] > 0 {
                            px[0] = color.r;
                            px[1] = color.g;
                            px[2] = color.b;
                        }
                    }
                    bmp.rgba = std::sync::Arc::from(tinted);
                }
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
}
