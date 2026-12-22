//! Unit tests for annotation sessions, hit-testing, undo/redo stacks, and burn-in redaction.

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
            line_style: LineStyle::Solid,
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
    // A cell is one opaque tile. An 8×8 black/white checkerboard averages to
    // gray 127; the tile must not be that content-derived average.
    let m0 = out.pixel(0, 0).expect("px");
    let m1 = out.pixel(1, 0).expect("px");
    assert_eq!(m0, m1);
    assert_eq!(m0.a, 255);
    assert_ne!(m0, RgbaColor::rgb(127, 127, 127));
    assert_ne!(m0, RgbaColor::rgb(120, 120, 120));
    let next_cell = out.pixel(8, 0).expect("px");
    assert_ne!(m0, next_cell);
    assert_eq!(next_cell.a, 255);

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
    let expected = reference_box_blur(base.as_bytes(), 17, 13, 8);
    let mut session = AnnotationSession::new(base, 50);
    session
        .add_item(AnnotationKind::BlurRect {
            x: 0.0,
            y: 0.0,
            width: 17.0,
            height: 13.0,
            radius: 8,
        })
        .expect("blur ok");
    assert_eq!(session.render_composited().as_bytes(), expected.as_slice());
}

/// Direct truncated-window box blur used to lock the prefix-sum implementation.
///
/// # Arguments
/// * `pixels` - Source row-major RGBA8 bytes.
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
/// * `radius` - Box blur kernel radius in pixels.
///
/// # Returns
/// * `Vec<u8>` - Three-pass blurred RGBA8 bytes.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let out = reference_box_blur(src, 17, 13, 5);
/// ```
fn reference_box_blur(pixels: &[u8], width: usize, height: usize, radius: i32) -> Vec<u8> {
    let mut cur = pixels.to_vec();
    let mut tmp = vec![0u8; cur.len()];
    for _ in 0..3 {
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
            line_style: LineStyle::Solid,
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
            line_style: LineStyle::Solid,
        })
        .expect("ellipse");
    let arrow_id = session
        .add_item(AnnotationKind::Arrow {
            start: Point2D::new(10.0, 80.0),
            end: Point2D::new(90.0, 80.0),
            color: RgbaColor::rgb(0, 0, 255),
            stroke_width: 3.0,
            line_style: LineStyle::Solid,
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
    assert_eq!(session.hit_test(40.0, 30.0, 4.0), Some(rect_id));
    assert_eq!(session.hit_test(120.0, 10.0, 4.0), Some(ellipse_id));
    assert_eq!(session.hit_test(120.0, 30.0, 4.0), Some(ellipse_id));
    assert_eq!(session.hit_test(50.0, 80.0, 4.0), Some(arrow_id));
    assert_eq!(session.hit_test(80.0, 83.0, 0.0), Some(arrow_id));
    assert_eq!(session.hit_test(50.0, 110.0, 4.0), Some(hi_id));
    assert_eq!(session.hit_test(125.0, 98.0, 4.0), Some(text_id));

    let frame_id = session
        .add_item(AnnotationKind::Rect {
            x: 100.0,
            y: 85.0,
            width: 90.0,
            height: 50.0,
            stroke_color: RgbaColor::rgb(0, 0, 0),
            stroke_width: 2.0,
            fill_color: None,
            line_style: LineStyle::Solid,
            corner_radius: 0.0,
        })
        .expect("frame");
    assert_eq!(session.hit_test(125.0, 98.0, 4.0), Some(text_id));
    assert_eq!(session.hit_test(188.0, 130.0, 2.0), Some(frame_id));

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
    // Pen stroke on the erased band restores the opaque white base; surviving pen stays black.
    assert_eq!(erased.pixel(90, 130), Some(RgbaColor::black()));
    assert_eq!(erased.pixel(60, 130), Some(RgbaColor::white()));

    session.move_item(pen_id, 0.0, -100.0).expect("move pen");
    assert_eq!(session.hit_test(60.0, 30.0, 0.0), Some(pen_id));
}

#[test]
fn spotlight_mask_render_and_hit_test() {
    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut session = AnnotationSession::new(base, 50);

    // Spotlight dims everything outside its focus region; the focus itself stays clean.
    let spotlight_id = session
        .add_item(AnnotationKind::Spotlight {
            x: 40.0,
            y: 20.0,
            width: 40.0,
            height: 30.0,
            mask_color: RgbaColor::new(0, 0, 0, 90),
        })
        .expect("spotlight");
    // Mask fills only its own region with an opaque black veil.
    let mask_id = session
        .add_item(AnnotationKind::Mask {
            x: 40.0,
            y: 55.0,
            width: 40.0,
            height: 20.0,
            mask_color: RgbaColor::new(0, 0, 0, 255),
        })
        .expect("mask");

    assert_eq!(session.hit_test(60.0, 35.0, 4.0), None);
    assert_eq!(session.hit_test(40.0, 35.0, 4.0), Some(spotlight_id));
    assert_eq!(session.hit_test(60.0, 65.0, 4.0), Some(mask_id));
    assert!(
        session.hit_test(5.0, 5.0, 4.0).is_none(),
        "outside both veils"
    );

    let out = session.render_composited();
    // Focused region keeps the white base untouched.
    assert_eq!(out.pixel(60, 35), Some(RgbaColor::white()));
    // Outside the focus the veil darkens white 255 -> 165 (90/255 source-over).
    let veil_px = out.pixel(5, 5).expect("veil pixel");
    assert!(
        veil_px.r < 255,
        "spotlight veil darkens pixel (5,5): {:?}",
        veil_px
    );
    // Mask region is fully covered by the opaque veil.
    assert_eq!(out.pixel(60, 65), Some(RgbaColor::black()));
    // Inside the spotlight focus but outside the mask the base stays white.
    assert_eq!(out.pixel(45, 45), Some(RgbaColor::white()));
}

#[test]
fn two_spotlights_keep_both_holes_clear() {
    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut session = AnnotationSession::new(base, 50);
    session
        .add_item(AnnotationKind::Spotlight {
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
            mask_color: RgbaColor::new(0, 0, 0, 90),
        })
        .expect("first");
    session
        .add_item(AnnotationKind::Spotlight {
            x: 50.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
            mask_color: RgbaColor::new(0, 0, 0, 90),
        })
        .expect("second");
    let out = session.render_composited();
    assert_eq!(out.pixel(20, 20), Some(RgbaColor::white()));
    assert_eq!(out.pixel(60, 20), Some(RgbaColor::white()));
    assert!(out.pixel(5, 5).expect("veil").r < 255);
    assert!(out.pixel(100, 70).expect("veil").r < 255);
}

#[test]
fn dashed_stroke_renders_gaps_and_still_hits() {
    let base = RgbaImage::filled(100, 100, RgbaColor::white()).expect("valid");
    let mut session = AnnotationSession::new(base, 50);
    let dashed = session
        .add_item(AnnotationKind::Rect {
            x: 20.0,
            y: 20.0,
            width: 60.0,
            height: 40.0,
            stroke_color: RgbaColor::black(),
            stroke_width: 4.0,
            fill_color: None,
            line_style: LineStyle::Dashed,
            corner_radius: 0.0,
        })
        .expect("dashed rect");
    let solid = session
        .add_item(AnnotationKind::Rect {
            x: 20.0,
            y: 60.0,
            width: 60.0,
            height: 20.0,
            stroke_color: RgbaColor::black(),
            stroke_width: 4.0,
            fill_color: None,
            line_style: LineStyle::Solid,
            corner_radius: 0.0,
        })
        .expect("solid rect");

    assert_eq!(session.hit_test(50.0, 20.0, 4.0), Some(dashed));
    assert_eq!(session.hit_test(50.0, 60.0, 4.0), Some(solid));

    let out = session.render_composited();
    // Dashed top edge: dash runs are black, gaps keep the white base.
    let top_row = (20..80)
        .map(|x| out.pixel(x, 20).map(|c| c.r).unwrap_or(0))
        .collect::<Vec<_>>();
    let gaps = top_row.iter().filter(|&&r| r > 200).count();
    let runs = top_row.iter().filter(|&&r| r < 50).count();
    assert!(
        runs > 10,
        "dashed run present: {} runs, {} gaps",
        runs,
        gaps
    );
    assert!(gaps > 0, "dash gap present: {:?}", top_row);
    // Solid top edge is fully covered by black ink.
    let solid_row = (20..80)
        .map(|x| out.pixel(x, 60).map(|c| c.r).unwrap_or(0))
        .collect::<Vec<_>>();
    assert!(solid_row.iter().all(|&r| r < 50), "solid edge continuous");
}

#[test]
fn eraser_reveals_underlying_redaction() {
    let bg = RgbaColor::rgb(42, 128, 210);
    let mut base = RgbaImage::filled(80, 80, bg).expect("valid");
    base.set_pixel(40, 30, RgbaColor::rgb(250, 200, 10));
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
    // Erased band restores the exact opaque base pixel without punching alpha-0 holes.
    assert_eq!(out.pixel(40, 30), Some(RgbaColor::rgb(250, 200, 10)));
    assert_eq!(out.pixel(12, 12).map(|c| c.a), Some(255));
}

#[test]
fn top_left_text_resize_anchors_bottom_right_corner() {
    let base = RgbaImage::filled(120, 120, RgbaColor::white()).expect("valid");
    let mut session = AnnotationSession::new(base, 50);
    let id = session
        .add_item(AnnotationKind::Text {
            x: 40.0,
            y: 40.0,
            text: "A".to_string(),
            font_family: None,
            font_size: 16.0,
            text_color: RgbaColor::black(),
            background_color: None,
            padding: 0.0,
            corner_radius: 0.0,
            raster_bitmap: Some(RasterTextBitmap {
                width: 16,
                height: 16,
                rgba: std::sync::Arc::from([255, 0, 0, 255].repeat(256)),
            }),
        })
        .expect("text");
    session
        .resize_item(id, crate::capture_math::ResizeHandle::TopLeft, -16.0, -16.0)
        .expect("resize");
    match &session.items()[0].kind {
        AnnotationKind::Text {
            x,
            y,
            raster_bitmap: Some(bmp),
            ..
        } => {
            assert!(
                ((*x + bmp.width as f32) - 56.0).abs() <= 1.0,
                "right edge should remain anchored at 56, got {}",
                *x + bmp.width as f32
            );
            assert!(
                ((*y + bmp.height as f32) - 56.0).abs() <= 1.0,
                "bottom edge should remain anchored at 56, got {}",
                *y + bmp.height as f32
            );
        }
        other => panic!("unexpected kind: {other:?}"),
    }
}

#[test]
fn resizing_text_above_144_does_not_snap_down() {
    let base = RgbaImage::filled(80, 80, RgbaColor::white()).expect("valid");
    let mut session = AnnotationSession::new(base, 50);
    let id = session
        .add_item(AnnotationKind::Text {
            x: 10.0,
            y: 10.0,
            text: "A".to_string(),
            font_family: None,
            font_size: 180.0,
            text_color: RgbaColor::black(),
            background_color: None,
            padding: 0.0,
            corner_radius: 0.0,
            raster_bitmap: Some(RasterTextBitmap {
                width: 20,
                height: 20,
                rgba: std::sync::Arc::from([255, 0, 0, 255].repeat(400)),
            }),
        })
        .expect("text");
    session
        .resize_item(
            id,
            crate::capture_math::ResizeHandle::BottomRight,
            10.0,
            10.0,
        )
        .expect("resize");
    match &session.items()[0].kind {
        AnnotationKind::Text { font_size, .. } => {
            assert!(
                *font_size > 180.0,
                "enlarging 180px text must not clamp it down to 144, got {font_size}"
            );
        }
        other => panic!("expected text, got {other:?}"),
    }
}

#[test]
fn resizing_raster_text_scales_the_bitmap() {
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
            let bmp = raster_bitmap.as_ref().expect("bitmap kept");
            assert!(bmp.width > 8);
            assert!(bmp.height > 8);
            assert!(
                (bmp.height as f32 - 48.0).abs() <= 2.0,
                "bottom-right drag of 40px on an 8px bitmap should grow height toward 48, got {}",
                bmp.height
            );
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
            line_style: LineStyle::Solid,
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

#[test]
fn deleting_or_replacing_spotlight_clears_full_canvas_veil() {
    let base = RgbaImage::filled(80, 60, RgbaColor::white()).expect("base");
    let mut session = AnnotationSession::new(base, 16);
    let spot = session
        .add_item(AnnotationKind::Spotlight {
            x: 30.0,
            y: 20.0,
            width: 20.0,
            height: 20.0,
            mask_color: RgbaColor::new(0, 0, 0, 120),
        })
        .expect("spotlight");
    assert!(session.render_composited().pixel(5, 5).expect("px").r < 200);
    // Selection highlight outline covers only the focus cutout `(x, y, w, h)` padded by 3px.
    assert_eq!(
        session.selection_outline(spot),
        Some(SelectionOutline::Rect {
            x: 27,
            y: 17,
            w: 26,
            h: 26,
        })
    );

    let line_id = session
        .add_item(AnnotationKind::Line {
            start: Point2D::new(8.0, 12.0),
            end: Point2D::new(64.0, 48.0),
            color: RgbaColor::black(),
            stroke_width: 3.0,
            line_style: LineStyle::Solid,
        })
        .expect("line");
    assert_eq!(
        session.selection_outline(line_id),
        Some(SelectionOutline::Line {
            start: Point2D::new(8.0, 12.0),
            end: Point2D::new(64.0, 48.0),
        })
    );
    session.delete_item(line_id).expect("delete line");

    session.delete_item(spot).expect("delete spotlight");
    assert_eq!(
        session.render_composited().pixel(5, 5),
        Some(RgbaColor::white()),
        "outer veil must be restored when spotlight is deleted"
    );
}

#[test]
fn dashed_ellipse_and_rounded_rect_render_gaps_in_all_quadrants() {
    let base = RgbaImage::filled(120, 120, RgbaColor::white()).expect("base");
    let mut session = AnnotationSession::new(base.clone(), 8);
    session
        .add_item(AnnotationKind::Ellipse {
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 100.0,
            stroke_color: RgbaColor::black(),
            stroke_width: 2.0,
            fill_color: None,
            line_style: LineStyle::Dashed,
        })
        .expect("dashed ellipse");
    let out = session.render_composited();
    // Sample 64 points along the top-left quadrant arc `[-pi, -pi/2)` to verify dash gaps exist.
    let mut tl_gaps = 0usize;
    let mut tl_runs = 0usize;
    for step in 2..62 {
        let theta = -std::f32::consts::PI + (step as f32 / 64.0) * std::f32::consts::FRAC_PI_2;
        let px = (60.0 + 50.0 * theta.cos()).round() as u32;
        let py = (60.0 + 50.0 * theta.sin()).round() as u32;
        let r = out.pixel(px, py).expect("ellipse px").r;
        if r > 220 {
            tl_gaps += 1;
        } else if r < 80 {
            tl_runs += 1;
        }
    }
    assert!(
        tl_gaps > 0 && tl_runs > 0,
        "top-left ellipse quadrant must alternate dashes and gaps: runs={tl_runs}, gaps={tl_gaps}"
    );

    let mut rr_session = AnnotationSession::new(base, 8);
    rr_session
        .add_item(AnnotationKind::Rect {
            x: 10.0,
            y: 10.0,
            width: 100.0,
            height: 100.0,
            stroke_color: RgbaColor::black(),
            stroke_width: 2.0,
            fill_color: None,
            line_style: LineStyle::Dashed,
            corner_radius: 28.0,
        })
        .expect("dashed rounded rect");
    let rr_out = rr_session.render_composited();
    for (ccx, ccy, start_angle) in [
        (38.0_f32, 38.0_f32, std::f32::consts::PI),
        (82.0, 38.0, -std::f32::consts::FRAC_PI_2),
        (82.0, 82.0, 0.0),
        (38.0, 82.0, std::f32::consts::FRAC_PI_2),
    ] {
        let mut gaps = 0usize;
        let mut runs = 0usize;
        for step in 1..48 {
            let theta = start_angle + (step as f32 / 49.0) * std::f32::consts::FRAC_PI_2;
            let px = (ccx + 28.0 * theta.cos()).round() as u32;
            let py = (ccy + 28.0 * theta.sin()).round() as u32;
            let r = rr_out.pixel(px, py).expect("arc px").r;
            if r > 220 {
                gaps += 1;
            } else if r < 80 {
                runs += 1;
            }
        }
        assert!(
            gaps > 0 && runs > 0,
            "corner arc ({ccx},{ccy}) must contain both dashes and gaps: runs={runs}, gaps={gaps}"
        );
    }
}

#[test]
fn crop_rotate_flip_and_duplicate_preserve_single_step_undo_and_no_double_burn() {
    let base = RgbaImage::filled(80, 60, RgbaColor::white()).expect("base");
    let mut session = AnnotationSession::new(base, 16);
    let hi = session
        .add_item(AnnotationKind::Highlighter {
            points: vec![Point2D::new(15.0, 20.0), Point2D::new(55.0, 20.0)],
            color: RgbaColor::new(0, 120, 255, 128),
            stroke_width: 12.0,
        })
        .expect("highlighter");
    let pre_crop_px = session
        .render_composited()
        .pixel(30, 20)
        .expect("pre-crop px");

    // Duplicate records exactly 1 undo step, not 2.
    let copy_id = duplicate_item(&mut session, hi, 0.0, 20.0).expect("duplicate");
    assert_eq!(session.snapshot().undo_count, 2);
    let _ = copy_id;

    // Crop does not double-darken the translucent highlighter AND is undoable.
    session.crop(10, 10, 50, 40).expect("crop");
    assert_eq!(
        session.render_composited().pixel(20, 10),
        Some(pre_crop_px),
        "translucent highlighter must not be double-burned by crop"
    );
    assert!(session.undo());
    assert_eq!(
        (session.base_image().width(), session.base_image().height()),
        (80, 60)
    );

    // Rotate & Flip are undoable and redoable.
    session.rotate_cw().expect("rotate");
    assert_eq!(
        (session.base_image().width(), session.base_image().height()),
        (60, 80)
    );
    assert!(session.undo());
    assert_eq!(
        (session.base_image().width(), session.base_image().height()),
        (80, 60)
    );
    assert!(session.redo());
    assert_eq!(
        (session.base_image().width(), session.base_image().height()),
        (60, 80)
    );
}

#[test]
fn selection_outline_hit_test_matches_edges_and_line_segments() {
    let rect = SelectionOutline::Rect {
        x: 5,
        y: 5,
        w: 40,
        h: 30,
    };
    assert!(rect.hit_test(25.0, 5.0, 2.0), "top edge");
    assert!(!rect.hit_test(25.0, 20.0, 2.0), "interior is not an edge");
    assert!(
        rect.hit_test(3.0, 20.0, 2.0),
        "left edge, exactly at tolerance"
    );
    assert!(!rect.hit_test(0.0, 20.0, 2.0), "beyond tolerance");

    let line = SelectionOutline::Line {
        start: Point2D::new(0.0, 0.0),
        end: Point2D::new(10.0, 0.0),
    };
    assert!(line.hit_test(5.0, 1.5, 2.0), "near line segment");
}
