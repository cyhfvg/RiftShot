//! Unit tests for stitch layout planning and rendering.

use super::*;

fn riftshot_core_stitch_overlap_mode() -> crate::stitch_overlap::StitchOverlapMode {
    crate::stitch_overlap::StitchOverlapMode::Off
}

#[test]
fn memory_limit_guard_blocks_oversized_canvas_before_allocation() {
    let cfg = StitchConfig {
        direction: StitchDirection::Vertical,
        limits: StitchMemoryLimits {
            max_width: 4096,
            max_height: 4096,
            max_pixels: 8_000_000,
            max_bytes: 32 * 1024 * 1024,
        },
        ..StitchConfig::default()
    };
    let err = plan_stitch(&[(3000, 3000), (3000, 3000)], &cfg).expect_err("must reject OOM");
    assert!(matches!(err, CoreError::StitchMemoryLimitExceeded { .. }));
}

#[test]
fn horizontal_alignment_and_resize_strategy_work() {
    let a = RgbaImage::filled(100, 50, RgbaColor::rgb(255, 0, 0)).expect("valid");
    let b = RgbaImage::filled(60, 100, RgbaColor::rgb(0, 255, 0)).expect("valid");

    // MatchMax in horizontal mode scales image `a` height 50->100 (width 100->200)
    let cfg = StitchConfig {
        direction: StitchDirection::Horizontal,
        alignment: StitchAlignment::End,
        gap: 10,
        padding: 5,
        background: RgbaColor::dark_gray(),
        resize_strategy: ResizeStrategy::MatchMax,
        limits: StitchMemoryLimits::default(),
        overlap_mode: riftshot_core_stitch_overlap_mode(),
    };
    let stitched = stitch_images(&[&a, &b], &cfg).expect("stitch ok");
    assert_eq!(
        (stitched.width(), stitched.height()),
        (200 + 60 + 10 + 10, 100 + 10)
    );
    // Outer padding is dark gray
    assert_eq!(stitched.pixel(0, 0), Some(RgbaColor::dark_gray()));
    // First image starts at (5, 5)
    assert_eq!(stitched.pixel(5, 5), Some(RgbaColor::rgb(255, 0, 0)));
    // Gap between images at x = 205..215
    assert_eq!(stitched.pixel(207, 50), Some(RgbaColor::dark_gray()));
    // Second image starts at (215, 5)
    assert_eq!(stitched.pixel(215, 5), Some(RgbaColor::rgb(0, 255, 0)));
}

#[test]
fn prepared_pixels_restitch_after_gap_change_without_a_second_trim() {
    let images = [
        RgbaImage::filled(20, 10, RgbaColor::white()).expect("valid"),
        RgbaImage::filled(20, 12, RgbaColor::black()).expect("valid"),
    ];
    let prepared = prepare_stitch_images(
        &images,
        StitchDirection::Vertical,
        crate::stitch_overlap::StitchOverlapMode::Off,
    );
    let first = stitch_prepared_images(&prepared, &StitchConfig::default()).expect("first");
    let gapped = stitch_prepared_images(
        &prepared,
        &StitchConfig {
            gap: 6,
            ..StitchConfig::default()
        },
    )
    .expect("gapped");
    assert_eq!(first.height(), 22);
    assert_eq!(gapped.height(), 28);
}

#[test]
fn estimate_owned_images_matches_dimension_plan_when_overlap_is_off() {
    let images = [
        RgbaImage::filled(20, 10, RgbaColor::white()).expect("valid"),
        RgbaImage::filled(20, 12, RgbaColor::black()).expect("valid"),
    ];
    let cfg = StitchConfig::default();
    let from_pixels = estimate_owned_images(&images, &cfg).expect("estimate");
    let from_dims = plan_stitch(&[(20, 10), (20, 12)], &cfg).expect("plan");
    assert_eq!(
        (from_pixels.output_width, from_pixels.output_height),
        (from_dims.output_width, from_dims.output_height)
    );
}
#[test]
fn pixel_product_overflow_is_rejected_even_when_limits_are_unbounded() {
    let cfg = StitchConfig {
        limits: StitchMemoryLimits {
            max_width: u32::MAX,
            max_height: u32::MAX,
            max_pixels: u64::MAX,
            max_bytes: u64::MAX,
        },
        ..StitchConfig::default()
    };
    let err = plan_stitch(&[(1 << 31, 1 << 31)], &cfg).expect_err("overflow");
    assert!(matches!(err, CoreError::StitchMemoryLimitExceeded { .. }));
}
