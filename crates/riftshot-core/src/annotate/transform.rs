//! Undoable in-place and standalone rotation and horizontal mirroring of an [`AnnotationSession`].
//!
//! Rotation and mirroring transform the base image and every annotation coordinate losslessly, so
//! annotations stay editable instead of being baked into pixels.

use super::Point2D;
use super::composite::CompositeFrame;
use super::session::AnnotationSession;
use super::{AnnotationItem, AnnotationKind, DEFAULT_MAX_HISTORY, RasterTextBitmap};
use crate::error::CoreResult;
#[cfg(test)]
use crate::image_buf::RgbaImage;
use crate::image_transform::{flip_horizontal, rotate_clockwise};

impl AnnotationSession {
    /// Rotates the session 90 degrees clockwise in place, keeping annotations vectorized.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` once the session is rotated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`crate::error::CoreError`] when the base image transform fails.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{AnnotationKind, AnnotationSession, LineStyle, Point2D};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// let mut session = AnnotationSession::new(RgbaImage::new(4, 2, vec![255; 32]).unwrap(), 8);
    /// session.add_item(AnnotationKind::Line {
    ///     start: Point2D::new(0.0, 0.0),
    ///     end: Point2D::new(3.0, 0.0),
    ///     color: RgbaColor::rgb(255, 0, 0),
    ///     stroke_width: 2.0,
    ///     line_style: LineStyle::Solid,
    /// }).unwrap();
    /// session.rotate_cw().unwrap();
    /// assert_eq!((session.base_image().width(), session.base_image().height()), (2, 4));
    /// assert!(session.undo());
    /// ```
    pub fn rotate_cw(&mut self) -> CoreResult<()> {
        let (old_w, old_h) = (self.base_image.width(), self.base_image.height());
        self.sync_drag_preview();
        self.end_gesture();
        self.push_undo_snapshot();
        let turned = rotate_clockwise(&self.base_image)?;
        self.base_image = std::sync::Arc::new(turned);
        for item in &mut self.items {
            item.kind = transform_kind_cw(&item.kind, old_w, old_h)?;
        }
        self.composite = CompositeFrame::new(self.base_image.as_ref());
        self.recompute_next_step_number();
        Ok(())
    }

    /// Mirrors the session horizontally in place, keeping annotations vectorized.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable editing session.
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` once the session is mirrored.
    ///
    /// # Errors / Exceptions
    /// * Returns [`crate::error::CoreError`] when the base image transform fails.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::AnnotationSession;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut session = AnnotationSession::new(RgbaImage::filled(4, 2, RgbaColor::white()).unwrap(), 8);
    /// session.flip_horizontal().unwrap();
    /// assert_eq!(session.render_composited().width(), 4);
    /// assert!(session.undo());
    /// ```
    pub fn flip_horizontal(&mut self) -> CoreResult<()> {
        let old_w = self.base_image.width();
        self.sync_drag_preview();
        self.end_gesture();
        self.push_undo_snapshot();
        let flipped = flip_horizontal(&self.base_image)?;
        self.base_image = std::sync::Arc::new(flipped);
        for item in &mut self.items {
            item.kind = transform_kind_flip_h(&item.kind, old_w)?;
        }
        self.composite = CompositeFrame::new(self.base_image.as_ref());
        self.recompute_next_step_number();
        Ok(())
    }
}

/// Returns a new session rotated 90 degrees clockwise without baking annotations into pixels.
///
/// # Arguments
/// * `session` - Session whose annotations and base image are transformed.
///
/// # Returns
/// * `CoreResult<AnnotationSession>` - A new session. The input is not modified.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError`] when the base image transform fails.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationSession, rotated_session};
/// use riftshot_core::image_buf::RgbaImage;
///
/// let image = RgbaImage::new(2, 1, vec![255; 8]).unwrap();
/// let session = AnnotationSession::new(image, 4);
/// let turned = rotated_session(&session).unwrap();
/// assert_eq!(turned.base_image().width(), 1);
/// ```
pub fn rotated_session(session: &AnnotationSession) -> CoreResult<AnnotationSession> {
    let mut next =
        AnnotationSession::new(rotate_clockwise(&session.base_image)?, DEFAULT_MAX_HISTORY);
    next.items = session
        .items
        .iter()
        .map(|item| {
            let kind = transform_kind_cw(
                &item.kind,
                session.base_image.width(),
                session.base_image.height(),
            )?;
            Ok(AnnotationItem { id: item.id, kind })
        })
        .collect::<CoreResult<Vec<_>>>()?;
    next.recompute_next_step_number();
    Ok(next)
}

/// Returns a new session mirrored left to right without baking annotations into pixels.
///
/// # Arguments
/// * `session` - Session whose annotations and base image are transformed.
///
/// # Returns
/// * `CoreResult<AnnotationSession>` - A new session. The input is not modified.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError`] when the base image transform fails.
///
/// # Examples
/// ```
/// use riftshot_core::annotate::{AnnotationSession, flipped_session};
/// use riftshot_core::image_buf::RgbaImage;
///
/// let image = RgbaImage::new(2, 1, vec![255; 8]).unwrap();
/// let session = AnnotationSession::new(image, 4);
/// let flipped = flipped_session(&session).unwrap();
/// assert_eq!(flipped.base_image().width(), 2);
/// ```
pub fn flipped_session(session: &AnnotationSession) -> CoreResult<AnnotationSession> {
    let mut next =
        AnnotationSession::new(flip_horizontal(&session.base_image)?, DEFAULT_MAX_HISTORY);
    next.items = session
        .items
        .iter()
        .map(|item| {
            let kind = transform_kind_flip_h(&item.kind, session.base_image.width())?;
            Ok(AnnotationItem { id: item.id, kind })
        })
        .collect::<CoreResult<Vec<_>>>()?;
    next.recompute_next_step_number();
    Ok(next)
}

fn rotate_pt(point: Point2D, height: u32) -> Point2D {
    Point2D {
        x: height as f32 - point.y,
        y: point.x,
    }
}

fn flip_pt(point: Point2D, width: u32) -> Point2D {
    Point2D {
        x: width as f32 - point.x,
        y: point.y,
    }
}

fn rotate_rect(x: f32, y: f32, w: f32, h: f32, height: u32) -> (f32, f32, f32, f32) {
    (height as f32 - (y + h), x, h, w)
}

fn flip_rect(x: f32, y: f32, w: f32, h: f32, width: u32) -> (f32, f32, f32, f32) {
    (width as f32 - (x + w), y, w, h)
}

fn text_box_size(text: &str, font_size: f32, bitmap: Option<&RasterTextBitmap>) -> (f32, f32) {
    if let Some(bmp) = bitmap {
        (bmp.width as f32, bmp.height as f32)
    } else {
        crate::text_render::measure_text(text, font_size)
    }
}

fn rotate_upright_box(x: f32, y: f32, w: f32, h: f32, height: u32) -> (f32, f32) {
    let center = rotate_pt(Point2D::new(x + w * 0.5, y + h * 0.5), height);
    (center.x - w * 0.5, center.y - h * 0.5)
}

fn flip_upright_box(x: f32, y: f32, w: f32, _h: f32, width: u32) -> (f32, f32) {
    (width as f32 - (x + w), y)
}

fn transform_kind_cw(kind: &AnnotationKind, width: u32, height: u32) -> CoreResult<AnnotationKind> {
    let _ = width;
    Ok(match *kind {
        AnnotationKind::Rect {
            x,
            y,
            width: w,
            height: h,
            stroke_color,
            stroke_width,
            ref fill_color,
            line_style,
            corner_radius,
        } => {
            let (x, y, w, h) = rotate_rect(x, y, w, h, height);
            AnnotationKind::Rect {
                x,
                y,
                width: w,
                height: h,
                stroke_color,
                stroke_width,
                fill_color: *fill_color,
                line_style,
                corner_radius,
            }
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width: w,
            height: h,
            stroke_color,
            stroke_width,
            ref fill_color,
            line_style,
        } => {
            let (x, y, w, h) = rotate_rect(x, y, w, h, height);
            AnnotationKind::Ellipse {
                x,
                y,
                width: w,
                height: h,
                stroke_color,
                stroke_width,
                fill_color: *fill_color,
                line_style,
            }
        }
        AnnotationKind::Line {
            start,
            end,
            color,
            stroke_width,
            line_style,
        } => AnnotationKind::Line {
            start: rotate_pt(start, height),
            end: rotate_pt(end, height),
            color,
            stroke_width,
            line_style,
        },
        AnnotationKind::Arrow {
            start,
            end,
            color,
            stroke_width,
            head_length,
            head_width,
            line_style,
        } => AnnotationKind::Arrow {
            start: rotate_pt(start, height),
            end: rotate_pt(end, height),
            color,
            stroke_width,
            head_length,
            head_width,
            line_style,
        },
        AnnotationKind::Pen {
            ref points,
            color,
            stroke_width,
        } => AnnotationKind::Pen {
            points: points.iter().map(|p| rotate_pt(*p, height)).collect(),
            color,
            stroke_width,
        },
        AnnotationKind::Eraser {
            ref points,
            stroke_width,
        } => AnnotationKind::Eraser {
            points: points.iter().map(|p| rotate_pt(*p, height)).collect(),
            stroke_width,
        },
        AnnotationKind::Highlighter {
            ref points,
            color,
            stroke_width,
        } => AnnotationKind::Highlighter {
            points: points.iter().map(|p| rotate_pt(*p, height)).collect(),
            color,
            stroke_width,
        },
        AnnotationKind::StepNumber {
            center,
            number,
            radius,
            fill_color,
            text_color,
            ref border_color,
            font_size,
        } => AnnotationKind::StepNumber {
            center: rotate_pt(center, height),
            number,
            radius,
            fill_color,
            text_color,
            border_color: *border_color,
            font_size,
        },
        AnnotationKind::Text {
            x,
            y,
            ref text,
            ref font_family,
            font_size,
            text_color,
            ref background_color,
            padding,
            corner_radius,
            ref raster_bitmap,
        } => {
            let (bw, bh) = text_box_size(text, font_size, raster_bitmap.as_ref());
            let (nx, ny) = rotate_upright_box(x, y, bw, bh, height);
            AnnotationKind::Text {
                x: nx,
                y: ny,
                text: text.clone(),
                font_family: font_family.clone(),
                font_size,
                text_color,
                background_color: *background_color,
                padding,
                corner_radius,
                raster_bitmap: raster_bitmap.clone(),
            }
        }
        AnnotationKind::Callout {
            x,
            y,
            ref text,
            ref font_family,
            font_size,
            text_color,
            ref background_color,
            padding,
            corner_radius,
            style,
            tail_tip,
            ref raster_bitmap,
        } => {
            let (bw, bh) = text_box_size(text, font_size, raster_bitmap.as_ref());
            let (nx, ny) = rotate_upright_box(x, y, bw, bh, height);
            AnnotationKind::Callout {
                x: nx,
                y: ny,
                text: text.clone(),
                font_family: font_family.clone(),
                font_size,
                text_color,
                background_color: *background_color,
                padding,
                corner_radius,
                style,
                tail_tip: rotate_pt(tail_tip, height),
                raster_bitmap: raster_bitmap.clone(),
            }
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width: w,
            height: h,
            block_size,
        } => {
            let (x, y, w, h) = rotate_rect(x, y, w, h, height);
            AnnotationKind::MosaicRect {
                x,
                y,
                width: w,
                height: h,
                block_size,
            }
        }
        AnnotationKind::MosaicBrush {
            ref points,
            radius,
            block_size,
        } => AnnotationKind::MosaicBrush {
            points: points.iter().map(|p| rotate_pt(*p, height)).collect(),
            radius,
            block_size,
        },
        AnnotationKind::BlurRect {
            x,
            y,
            width: w,
            height: h,
            radius,
        } => {
            let (x, y, w, h) = rotate_rect(x, y, w, h, height);
            AnnotationKind::BlurRect {
                x,
                y,
                width: w,
                height: h,
                radius,
            }
        }
        AnnotationKind::BlurBrush {
            ref points,
            brush_radius,
            blur_radius,
        } => AnnotationKind::BlurBrush {
            points: points.iter().map(|p| rotate_pt(*p, height)).collect(),
            brush_radius,
            blur_radius,
        },
        AnnotationKind::Spotlight {
            x,
            y,
            width: w,
            height: h,
            mask_color,
        } => {
            let (x, y, w, h) = rotate_rect(x, y, w, h, height);
            AnnotationKind::Spotlight {
                x,
                y,
                width: w,
                height: h,
                mask_color,
            }
        }
        AnnotationKind::Mask {
            x,
            y,
            width: w,
            height: h,
            mask_color,
        } => {
            let (x, y, w, h) = rotate_rect(x, y, w, h, height);
            AnnotationKind::Mask {
                x,
                y,
                width: w,
                height: h,
                mask_color,
            }
        }
    })
}

fn transform_kind_flip_h(kind: &AnnotationKind, width: u32) -> CoreResult<AnnotationKind> {
    Ok(match *kind {
        AnnotationKind::Rect {
            x,
            y,
            width: w,
            height: h,
            stroke_color,
            stroke_width,
            ref fill_color,
            line_style,
            corner_radius,
        } => {
            let (x, y, w, h) = flip_rect(x, y, w, h, width);
            AnnotationKind::Rect {
                x,
                y,
                width: w,
                height: h,
                stroke_color,
                stroke_width,
                fill_color: *fill_color,
                line_style,
                corner_radius,
            }
        }
        AnnotationKind::Ellipse {
            x,
            y,
            width: w,
            height: h,
            stroke_color,
            stroke_width,
            ref fill_color,
            line_style,
        } => {
            let (x, y, w, h) = flip_rect(x, y, w, h, width);
            AnnotationKind::Ellipse {
                x,
                y,
                width: w,
                height: h,
                stroke_color,
                stroke_width,
                fill_color: *fill_color,
                line_style,
            }
        }
        AnnotationKind::Line {
            start,
            end,
            color,
            stroke_width,
            line_style,
        } => AnnotationKind::Line {
            start: flip_pt(start, width),
            end: flip_pt(end, width),
            color,
            stroke_width,
            line_style,
        },
        AnnotationKind::Arrow {
            start,
            end,
            color,
            stroke_width,
            head_length,
            head_width,
            line_style,
        } => AnnotationKind::Arrow {
            start: flip_pt(start, width),
            end: flip_pt(end, width),
            color,
            stroke_width,
            head_length,
            head_width,
            line_style,
        },
        AnnotationKind::Pen {
            ref points,
            color,
            stroke_width,
        } => AnnotationKind::Pen {
            points: points.iter().map(|p| flip_pt(*p, width)).collect(),
            color,
            stroke_width,
        },
        AnnotationKind::Eraser {
            ref points,
            stroke_width,
        } => AnnotationKind::Eraser {
            points: points.iter().map(|p| flip_pt(*p, width)).collect(),
            stroke_width,
        },
        AnnotationKind::Highlighter {
            ref points,
            color,
            stroke_width,
        } => AnnotationKind::Highlighter {
            points: points.iter().map(|p| flip_pt(*p, width)).collect(),
            color,
            stroke_width,
        },
        AnnotationKind::StepNumber {
            center,
            number,
            radius,
            fill_color,
            text_color,
            ref border_color,
            font_size,
        } => AnnotationKind::StepNumber {
            center: flip_pt(center, width),
            number,
            radius,
            fill_color,
            text_color,
            border_color: *border_color,
            font_size,
        },
        AnnotationKind::Text {
            x,
            y,
            ref text,
            ref font_family,
            font_size,
            text_color,
            ref background_color,
            padding,
            corner_radius,
            ref raster_bitmap,
        } => {
            let (bw, bh) = text_box_size(text, font_size, raster_bitmap.as_ref());
            let (nx, ny) = flip_upright_box(x, y, bw, bh, width);
            AnnotationKind::Text {
                x: nx,
                y: ny,
                text: text.clone(),
                font_family: font_family.clone(),
                font_size,
                text_color,
                background_color: *background_color,
                padding,
                corner_radius,
                raster_bitmap: raster_bitmap.clone(),
            }
        }
        AnnotationKind::Callout {
            x,
            y,
            ref text,
            ref font_family,
            font_size,
            text_color,
            ref background_color,
            padding,
            corner_radius,
            style,
            tail_tip,
            ref raster_bitmap,
        } => {
            let (bw, bh) = text_box_size(text, font_size, raster_bitmap.as_ref());
            let (nx, ny) = flip_upright_box(x, y, bw, bh, width);
            AnnotationKind::Callout {
                x: nx,
                y: ny,
                text: text.clone(),
                font_family: font_family.clone(),
                font_size,
                text_color,
                background_color: *background_color,
                padding,
                corner_radius,
                style,
                tail_tip: flip_pt(tail_tip, width),
                raster_bitmap: raster_bitmap.clone(),
            }
        }
        AnnotationKind::MosaicRect {
            x,
            y,
            width: w,
            height: h,
            block_size,
        } => {
            let (x, y, w, h) = flip_rect(x, y, w, h, width);
            AnnotationKind::MosaicRect {
                x,
                y,
                width: w,
                height: h,
                block_size,
            }
        }
        AnnotationKind::MosaicBrush {
            ref points,
            radius,
            block_size,
        } => AnnotationKind::MosaicBrush {
            points: points.iter().map(|p| flip_pt(*p, width)).collect(),
            radius,
            block_size,
        },
        AnnotationKind::BlurRect {
            x,
            y,
            width: w,
            height: h,
            radius,
        } => {
            let (x, y, w, h) = flip_rect(x, y, w, h, width);
            AnnotationKind::BlurRect {
                x,
                y,
                width: w,
                height: h,
                radius,
            }
        }
        AnnotationKind::BlurBrush {
            ref points,
            brush_radius,
            blur_radius,
        } => AnnotationKind::BlurBrush {
            points: points.iter().map(|p| flip_pt(*p, width)).collect(),
            brush_radius,
            blur_radius,
        },
        AnnotationKind::Spotlight {
            x,
            y,
            width: w,
            height: h,
            mask_color,
        } => {
            let (x, y, w, h) = flip_rect(x, y, w, h, width);
            AnnotationKind::Spotlight {
                x,
                y,
                width: w,
                height: h,
                mask_color,
            }
        }
        AnnotationKind::Mask {
            x,
            y,
            width: w,
            height: h,
            mask_color,
        } => {
            let (x, y, w, h) = flip_rect(x, y, w, h, width);
            AnnotationKind::Mask {
                x,
                y,
                width: w,
                height: h,
                mask_color,
            }
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::annotate::LineStyle;
    use crate::image_buf::RgbaColor;

    #[test]
    fn rotate_keeps_annotations_editable() {
        let mut session = AnnotationSession::new(RgbaImage::new(4, 2, vec![255; 32]).unwrap(), 8);
        session
            .add_item(AnnotationKind::Line {
                start: Point2D::new(0.0, 0.0),
                end: Point2D::new(3.0, 0.0),
                color: RgbaColor::rgb(255, 0, 0),
                stroke_width: 2.0,
                line_style: LineStyle::Solid,
            })
            .unwrap();
        session.rotate_cw().unwrap();
        assert!(!session.items.is_empty());
        assert_eq!(
            (session.base_image.width(), session.base_image.height()),
            (2, 4)
        );
        assert!(session.undo());
        assert_eq!(
            (session.base_image.width(), session.base_image.height()),
            (4, 2)
        );
    }

    #[test]
    fn four_rotations_and_two_flips_have_zero_drift_and_keep_text_upright() {
        let mut session =
            AnnotationSession::new(RgbaImage::filled(100, 80, RgbaColor::white()).unwrap(), 16);
        let bmp = RasterTextBitmap {
            width: 12,
            height: 8,
            rgba: std::sync::Arc::from(
                (0u8..96).flat_map(|i| [i, 10, 20, 255]).collect::<Vec<_>>(),
            ),
        };
        session
            .add_item(AnnotationKind::Rect {
                x: 10.0,
                y: 12.0,
                width: 30.0,
                height: 20.0,
                stroke_color: RgbaColor::rgb(255, 0, 0),
                stroke_width: 2.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            })
            .unwrap();
        session
            .add_item(AnnotationKind::Callout {
                x: 40.0,
                y: 30.0,
                text: "Hi".to_string(),
                font_family: None,
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: None,
                padding: 4.0,
                corner_radius: 6.0,
                style: crate::annotate::TextBoxStyle::LightCard,
                tail_tip: Point2D::new(20.0, 50.0),
                raster_bitmap: Some(bmp.clone()),
            })
            .unwrap();

        for _ in 0..4 {
            session.rotate_cw().unwrap();
        }
        session.flip_horizontal().unwrap();
        if let AnnotationKind::Callout { raster_bitmap, .. } = &session.items()[1].kind {
            assert_eq!(
                raster_bitmap.as_ref().unwrap().rgba.as_ref(),
                bmp.rgba.as_ref(),
                "flip_horizontal must not mirror text glyphs"
            );
        } else {
            panic!("expected callout");
        }
        session.flip_horizontal().unwrap();

        if let AnnotationKind::Rect {
            x,
            y,
            width,
            height,
            ..
        } = session.items()[0].kind
        {
            assert!((x - 10.0).abs() < 1e-4 && (y - 12.0).abs() < 1e-4);
            assert!((width - 30.0).abs() < 1e-4 && (height - 20.0).abs() < 1e-4);
        } else {
            panic!("expected rect");
        }
        if let AnnotationKind::Callout { x, y, tail_tip, .. } = &session.items()[1].kind {
            assert!((*x - 40.0).abs() < 1e-4 && (*y - 30.0).abs() < 1e-4);
            assert!((tail_tip.x - 20.0).abs() < 1e-4 && (tail_tip.y - 50.0).abs() < 1e-4);
        } else {
            panic!("expected callout");
        }
    }

    #[test]
    fn crop_and_duplicate_translate_callout_tail_tip() {
        let mut session =
            AnnotationSession::new(RgbaImage::filled(120, 120, RgbaColor::white()).unwrap(), 8);
        let id = session
            .add_item(AnnotationKind::Callout {
                x: 60.0,
                y: 50.0,
                text: "Tip".to_string(),
                font_family: None,
                font_size: 16.0,
                text_color: RgbaColor::black(),
                background_color: None,
                padding: 4.0,
                corner_radius: 6.0,
                style: crate::annotate::TextBoxStyle::LightCard,
                tail_tip: Point2D::new(35.0, 75.0),
                raster_bitmap: None,
            })
            .unwrap();
        let dup_id = crate::annotate::duplicate_item(&mut session, id, 12.0, 8.0).unwrap();
        let dup = session.items().iter().find(|i| i.id == dup_id).unwrap();
        if let AnnotationKind::Callout { x, y, tail_tip, .. } = &dup.kind {
            assert!((*x - 72.0).abs() < 1e-4 && (*y - 58.0).abs() < 1e-4);
            assert!((tail_tip.x - 47.0).abs() < 1e-4 && (tail_tip.y - 83.0).abs() < 1e-4);
        } else {
            panic!("expected callout");
        }
    }
}
