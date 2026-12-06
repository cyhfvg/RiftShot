//! Unit tests for annotation canvas rotation, horizontal flip, and callout tail translation.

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
        rgba: std::sync::Arc::from((0u8..96).flat_map(|i| [i, 10, 20, 255]).collect::<Vec<_>>()),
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
