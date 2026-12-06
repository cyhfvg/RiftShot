//! End-to-end integration tests covering `riftshot-core` codecs, DPI math, annotations, stitching, and C ABI safety.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::ffi::CString;
use std::ptr;

use riftshot_core::annotate::{
    AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, LineStyle, Point2D,
    RasterTextBitmap,
};
use riftshot_core::capture_math::{
    DisplayGeometry, LogicalRect, ResizeHandle, crop_display_rgba, nudge_logical_rect,
    physical_to_logical,
};
use riftshot_core::codec::{EncodeOptions, ImageFormat, decode_image, encode_image};
use riftshot_core::error::{CoreError, FfiErrorCode};
use riftshot_core::ffi::{
    riftshot_core_version, riftshot_crop_rgba, riftshot_free_image_result, riftshot_free_result,
    riftshot_logical_to_physical_json, riftshot_session_add_json, riftshot_session_create,
    riftshot_session_delete, riftshot_session_destroy, riftshot_session_hit_test,
    riftshot_session_move, riftshot_session_redo, riftshot_session_render_rgba,
    riftshot_session_reorder, riftshot_session_resize, riftshot_session_snapshot_json,
    riftshot_session_undo, riftshot_session_update_json, riftshot_stitch_estimate_json,
};
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use riftshot_core::stitch::{
    ResizeStrategy, StitchAlignment, StitchConfig, StitchDirection, StitchMemoryLimits, StitchQueue,
};

#[test]
fn webp_and_jpeg_handle_edge_case_images_cleanly() {
    // 1x1 image
    let one = RgbaImage::filled(1, 1, RgbaColor::new(12, 34, 56, 255)).expect("1x1");
    for fmt in [ImageFormat::Png, ImageFormat::Webp, ImageFormat::Jpeg] {
        let enc = encode_image(&one, EncodeOptions::new(fmt, 90)).expect("encode 1x1");
        let dec = decode_image(&enc).expect("decode 1x1");
        assert_eq!((dec.width(), dec.height()), (1, 1));
        if fmt != ImageFormat::Jpeg {
            assert_eq!(dec, one);
        }
    }

    // 2-color image (exercises VP8L 2-symbol simple prefix code)
    let mut two = RgbaImage::filled(17, 13, RgbaColor::black()).expect("17x13");
    for y in 0..13 {
        for x in 0..17 {
            if (x + y) % 2 == 0 {
                two.set_pixel(x, y, RgbaColor::white());
            }
        }
    }
    let webp2 =
        encode_image(&two, EncodeOptions::new(ImageFormat::Webp, 90)).expect("webp 2-color");
    assert_eq!(decode_image(&webp2).expect("decode webp 2-color"), two);

    // 256-level grayscale ramp (exercises VP8L full 256-symbol normal prefix code)
    let mut ramp = RgbaImage::filled(256, 4, RgbaColor::black()).expect("256x4");
    for y in 0..4 {
        for x in 0..256 {
            let v = x as u8;
            ramp.set_pixel(x, y, RgbaColor::new(v, v, v, 255));
        }
    }
    let webp_ramp =
        encode_image(&ramp, EncodeOptions::new(ImageFormat::Webp, 90)).expect("webp ramp");
    assert_eq!(decode_image(&webp_ramp).expect("decode ramp"), ramp);

    let jpg_ramp =
        encode_image(&ramp, EncodeOptions::new(ImageFormat::Jpeg, 95)).expect("jpg ramp");
    let dec_jpg = decode_image(&jpg_ramp).expect("decode jpg ramp");
    assert_eq!((dec_jpg.width(), dec_jpg.height()), (256, 4));
}

#[test]
fn multi_display_dpi_round_trip_and_nudge_accuracy() {
    let display = DisplayGeometry::new(-2560.0, -400.0, 2560.0, 1440.0, 1.5);
    let fb = RgbaImage::filled(3840, 2160, RgbaColor::rgb(50, 60, 70)).expect("valid");
    let sel = LogicalRect::new(-2460.0, -300.0, 200.0, 100.0);

    let cropped = crop_display_rgba(&fb, display, sel).expect("crop ok");
    assert_eq!((cropped.width(), cropped.height()), (300, 150));

    let bounds = display.logical_bounds();
    let nudged = nudge_logical_rect(sel, 3, -6, display.scale_factor, bounds).expect("nudge");
    assert!((nudged.x - (-2458.0)).abs() < 1e-9);
    assert!((nudged.y - (-304.0)).abs() < 1e-9);

    let round_trip = physical_to_logical(
        display,
        riftshot_core::capture_math::logical_to_physical(display, sel).expect("l2p"),
    )
    .expect("p2l");
    assert!((round_trip.x - sel.x).abs() < 1e-6);
    assert!((round_trip.width - sel.width).abs() < 1e-6);
}

#[test]
fn annotation_brushes_raster_text_resize_and_z_order_work() {
    let mut base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    for y in 0..80 {
        for x in 0..120 {
            if (x + y) % 2 == 0 {
                base.set_pixel(x, y, RgbaColor::rgb(20, 20, 20));
            }
        }
    }

    let mut session = AnnotationSession::new(base, DEFAULT_MAX_HISTORY);
    let mb_id = session
        .add_item(AnnotationKind::MosaicBrush {
            points: vec![Point2D::new(10.0, 10.0), Point2D::new(30.0, 10.0)],
            radius: 6.0,
            block_size: 6,
        })
        .expect("mosaic brush");
    let bb_id = session
        .add_item(AnnotationKind::BlurBrush {
            points: vec![Point2D::new(10.0, 40.0), Point2D::new(40.0, 40.0)],
            brush_radius: 6.0,
            blur_radius: 4,
        })
        .expect("blur brush");
    let line_id = session
        .add_item(AnnotationKind::Line {
            start: Point2D::new(60.0, 10.0),
            end: Point2D::new(100.0, 10.0),
            color: RgbaColor::rgb(0, 180, 0),
            stroke_width: 3.0,
            line_style: LineStyle::Solid,
        })
        .expect("line");
    let cjk_bmp = RgbaImage::filled(16, 16, RgbaColor::rgb(255, 0, 128)).expect("valid");
    let text_id = session
        .add_item(AnnotationKind::Text {
            x: 70.0,
            y: 30.0,
            text: "测试".to_string(),
            font_family: Some("PingFang SC".to_string()),
            font_size: 16.0,
            text_color: RgbaColor::rgb(255, 0, 128),
            background_color: Some(RgbaColor::white()),
            padding: 4.0,
            corner_radius: 2.0,
            raster_bitmap: Some(RasterTextBitmap {
                width: cjk_bmp.width(),
                height: cjk_bmp.height(),
                rgba: std::sync::Arc::from(cjk_bmp.into_bytes()),
            }),
        })
        .expect("raster text");

    // Resize line endpoint and reorder layers
    session
        .resize_item(line_id, ResizeHandle::BottomRight, 10.0, 15.0)
        .expect("resize line");
    session
        .reorder_item(mb_id, LayerOrderOp::BringToFront)
        .expect("front");
    assert_eq!(session.items().last().map(|i| i.id), Some(mb_id));
    session
        .reorder_item(mb_id, LayerOrderOp::SendToBack)
        .expect("back");
    assert_eq!(session.items().first().map(|i| i.id), Some(mb_id));
    session
        .reorder_item(bb_id, LayerOrderOp::BringForward)
        .expect("forward");
    session
        .reorder_item(text_id, LayerOrderOp::SendBackward)
        .expect("backward");

    let composited = session.render_composited();
    // Raster text overlay burned at (70, 30)
    assert_eq!(composited.pixel(75, 35), Some(RgbaColor::rgb(255, 0, 128)));
}

#[test]
fn stitch_queue_supports_all_alignments_and_resize_strategies() {
    let mut queue = StitchQueue::new();
    queue.push(RgbaImage::filled(100, 40, RgbaColor::rgb(255, 0, 0)).expect("a"));
    queue.push(RgbaImage::filled(50, 80, RgbaColor::rgb(0, 255, 0)).expect("b"));
    queue.push(RgbaImage::filled(80, 60, RgbaColor::rgb(0, 0, 255)).expect("c"));

    assert!(queue.reorder(2, 0));
    assert_eq!(queue.dimensions(), vec![(80, 60), (100, 40), (50, 80)]);
    assert!(queue.move_down(0));
    assert!(queue.move_up(1));

    for strategy in [
        ResizeStrategy::None,
        ResizeStrategy::MatchMax,
        ResizeStrategy::MatchMin,
        ResizeStrategy::MatchFirst,
        ResizeStrategy::FixedCrossAxis(120),
    ] {
        for direction in [StitchDirection::Vertical, StitchDirection::Horizontal] {
            for alignment in [
                StitchAlignment::Start,
                StitchAlignment::Center,
                StitchAlignment::End,
            ] {
                let cfg = StitchConfig {
                    direction,
                    alignment,
                    gap: 6,
                    padding: 4,
                    background: RgbaColor::transparent(),
                    resize_strategy: strategy,
                    limits: StitchMemoryLimits::default(),
                    overlap_mode: riftshot_core::stitch_overlap::StitchOverlapMode::Off,
                };
                let plan = queue.estimate(&cfg).expect("plan ok");
                let out = queue.render(&cfg).expect("render ok");
                assert_eq!(
                    (out.width(), out.height()),
                    (plan.output_width, plan.output_height)
                );
            }
        }
    }

    // Invalid fixed target 0 fails cleanly
    let bad_cfg = StitchConfig {
        resize_strategy: ResizeStrategy::FixedCrossAxis(0),
        ..StitchConfig::default()
    };
    assert!(matches!(
        queue.estimate(&bad_cfg),
        Err(CoreError::InvalidDimensions { .. })
    ));
}

#[test]
fn ffi_handles_null_pointers_and_full_session_lifecycle_safely() {
    assert!(!riftshot_core_version().is_null());

    // Null pointers return error codes without panicking
    // SAFETY: Null pointers are explicitly handled by `riftshot_logical_to_physical_json`.
    let null_res = unsafe { riftshot_logical_to_physical_json(ptr::null(), ptr::null()) };
    assert_ne!(null_res.code, FfiErrorCode::Ok.as_i32());
    assert!(!null_res.error_message.is_null());
    // SAFETY: Freed exactly once.
    unsafe { riftshot_free_result(null_res) };

    // SAFETY: Null pointer passed to `riftshot_crop_rgba` returns error code cleanly.
    let null_crop = unsafe { riftshot_crop_rgba(ptr::null(), 0, 10, 10, ptr::null(), ptr::null()) };
    assert_ne!(null_crop.code, FfiErrorCode::Ok.as_i32());
    // SAFETY: Freed exactly once.
    unsafe { riftshot_free_image_result(null_crop) };

    // Full stateful session lifecycle across C ABI
    let base = RgbaImage::filled(64, 64, RgbaColor::white()).expect("valid");
    // SAFETY: Valid buffer slice for base image.
    let handle = unsafe {
        riftshot_session_create(base.as_bytes().as_ptr(), base.as_bytes().len(), 64, 64, 50)
    };
    assert!(!handle.is_null());

    let rect_json = CString::new(
        r#"{"type":"rect","x":4,"y":4,"width":30,"height":20,"stroke_color":{"r":255,"g":0,"b":0,"a":255},"stroke_width":2,"corner_radius":4}"#,
    )
    .expect("cstr");
    let rect_updated = CString::new(
        r#"{"type":"rect","x":6,"y":6,"width":32,"height":24,"stroke_color":{"r":0,"g":0,"b":255,"a":255},"stroke_width":3,"corner_radius":4}"#,
    )
    .expect("cstr");
    let handle_br = CString::new(r#""bottom_right""#).expect("cstr");
    let op_front = CString::new(r#""bring_to_front""#).expect("cstr");

    // SAFETY: All pointers are live and valid for these FFI calls.
    unsafe {
        let r1 = riftshot_session_add_json(handle, rect_json.as_ptr());
        assert_eq!(r1.code, FfiErrorCode::Ok.as_i32());
        let r2 = riftshot_session_update_json(handle, 1, rect_updated.as_ptr());
        assert_eq!(r2.code, FfiErrorCode::Ok.as_i32());
        let r3 = riftshot_session_move(handle, 1, 2.0, 2.0);
        assert_eq!(r3.code, FfiErrorCode::Ok.as_i32());
        let r4 = riftshot_session_resize(handle, 1, handle_br.as_ptr(), 4.0, 4.0);
        assert_eq!(r4.code, FfiErrorCode::Ok.as_i32());
        let r5 = riftshot_session_reorder(handle, 1, op_front.as_ptr());
        assert_eq!(r5.code, FfiErrorCode::Ok.as_i32());
        let r6 = riftshot_session_hit_test(handle, 8.0, 8.0, 4.0);
        assert_eq!(r6.code, FfiErrorCode::Ok.as_i32());
        let r7 = riftshot_session_snapshot_json(handle);
        assert_eq!(r7.code, FfiErrorCode::Ok.as_i32());
        let r8 = riftshot_session_undo(handle);
        assert_eq!(r8.code, FfiErrorCode::Ok.as_i32());
        let r9 = riftshot_session_redo(handle);
        assert_eq!(r9.code, FfiErrorCode::Ok.as_i32());
        let img = riftshot_session_render_rgba(handle);
        assert_eq!(img.code, FfiErrorCode::Ok.as_i32());
        let r10 = riftshot_session_delete(handle, 1);
        assert_eq!(r10.code, FfiErrorCode::Ok.as_i32());

        // Stitch estimate memory guard across C ABI
        let dims = CString::new(r#"[{"width":20000,"height":20000}]"#).expect("cstr");
        let cfg = CString::new(r#"{}"#).expect("cstr");
        let est = riftshot_stitch_estimate_json(dims.as_ptr(), cfg.as_ptr());
        assert_eq!(est.code, FfiErrorCode::StitchMemoryLimitExceeded.as_i32());

        for r in [r1, r2, r3, r4, r5, r6, r7, r8, r9, r10, est] {
            riftshot_free_result(r);
        }
        riftshot_free_image_result(img);
        riftshot_session_destroy(handle);
    }
}
