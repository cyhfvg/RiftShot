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

#[test]
fn rotate_and_flip_rebuild_composite_pixels_and_preserve_monotonic_ids() {
    let mut session =
        AnnotationSession::new(RgbaImage::filled(40, 20, RgbaColor::white()).unwrap(), 8);
    let fill_rect = AnnotationKind::Rect {
        x: 0.0,
        y: 0.0,
        width: 10.0,
        height: 10.0,
        stroke_color: RgbaColor::rgb(255, 0, 0),
        stroke_width: 2.0,
        fill_color: Some(RgbaColor::rgb(255, 0, 0)),
        line_style: LineStyle::Solid,
        corner_radius: 0.0,
    };
    let id1 = session.add_item(fill_rect.clone()).unwrap();
    let id2 = session.add_item(fill_rect.clone()).unwrap();
    session.delete_item(id1).unwrap();
    assert_eq!(id2, 2);

    // Rotate 90 CW: (0..10, 0..10) on 40x20 moves to (10..20, 0..10) on 20x40
    let mut rot_copy = rotated_session(&session).unwrap();
    assert_eq!(
        rot_copy.render_composited().pixel(15, 5),
        Some(RgbaColor::rgb(255, 0, 0))
    );
    let rot_new_id = rot_copy.add_item(fill_rect.clone()).unwrap();
    assert!(
        rot_new_id > id2,
        "rotated_session must advance next_id past existing items"
    );

    // Flip horizontally: (0..10, 0..10) on 40x20 moves to (30..40, 0..10) on 40x20
    let mut flip_copy = flipped_session(&session).unwrap();
    assert_eq!(
        flip_copy.render_composited().pixel(35, 5),
        Some(RgbaColor::rgb(255, 0, 0))
    );
    let flip_new_id = flip_copy.add_item(fill_rect).unwrap();
    assert!(
        flip_new_id > id2,
        "flipped_session must advance next_id past existing items"
    );

    // In-place rotate & flip must also rebuild composite pixels
    session.rotate_cw().unwrap();
    assert_eq!(
        session.render_composited().pixel(15, 5),
        Some(RgbaColor::rgb(255, 0, 0))
    );
    session.undo();
    session.flip_horizontal().unwrap();
    assert_eq!(
        session.render_composited().pixel(35, 5),
        Some(RgbaColor::rgb(255, 0, 0))
    );
}

#[test]
fn revision_tracks_mutations_and_restores_on_undo_redo() {
    let base = RgbaImage::filled(40, 20, RgbaColor::white()).unwrap();
    let mut session = AnnotationSession::new(base, 50);
    assert_eq!(session.revision(), 0);

    session.rotate_cw().unwrap();
    let rev_rot = session.revision();
    assert_ne!(rev_rot, 0);

    assert!(session.undo());
    assert_eq!(session.revision(), 0);
    assert!(session.redo());
    assert_eq!(session.revision(), rev_rot);

    session.crop(0, 0, 10, 10).unwrap();
    let rev_crop = session.revision();
    assert_ne!(rev_crop, rev_rot);
    assert!(session.undo());
    assert_eq!(session.revision(), rev_rot);
}

#[test]
fn callout_tail_handle_stays_on_the_screenshot() {
    let mut session =
        AnnotationSession::new(RgbaImage::filled(100, 80, RgbaColor::white()).unwrap(), 8);
    let id = session
        .add_item(AnnotationKind::Callout {
            x: 20.0,
            y: 20.0,
            text: "Hi".to_string(),
            font_family: None,
            font_size: 16.0,
            text_color: RgbaColor::black(),
            background_color: None,
            padding: 6.0,
            corner_radius: 8.0,
            style: crate::annotate::TextBoxStyle::LightCard,
            tail_tip: Point2D::new(10.0, 70.0),
            raster_bitmap: None,
        })
        .expect("callout");
    session
        .resize_item(
            id,
            crate::capture_math::ResizeHandle::LineStart,
            200.0,
            40.0,
        )
        .expect("drag tail");
    match &session.items()[0].kind {
        AnnotationKind::Callout { tail_tip, .. } => {
            assert_eq!((tail_tip.x, tail_tip.y), (100.0, 80.0));
        }
        other => panic!("expected callout, got {other:?}"),
    }
}
