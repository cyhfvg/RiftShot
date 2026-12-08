//! Unit tests for multi-monitor DPI coordinate math, cropping, and handle resizing.

use super::*;
use crate::image_buf::RgbaColor;

#[test]
fn retina_and_windows_fractional_dpi_math_matches_spec() {
    // macOS Retina 2x secondary display at negative X origin
    let mac_secondary = DisplayGeometry::new(-1440.0, 0.0, 1440.0, 900.0, 2.0);
    let sel = LogicalRect::new(-1340.5, 49.5, 100.0, 50.0);
    let px = logical_to_physical(mac_secondary, sel).expect("valid conversion");
    assert_eq!(px, PhysicalRect::new(199, 99, 200, 100));

    // Windows 125% DPI monitor
    let win_125 = DisplayGeometry::new(1920.0, -200.0, 1536.0, 864.0, 1.25);
    let sel_win = LogicalRect::new(2020.0, -100.0, 200.0, 120.0);
    let px_win = logical_to_physical(win_125, sel_win).expect("valid conversion");
    assert_eq!(px_win, PhysicalRect::new(125, 125, 250, 150));

    // Fractional DPI rounds the right edge once instead of double-rounding width.
    let frac = DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 1.1);
    let px_frac = logical_to_physical(frac, LogicalRect::new(0.45, 0.45, 10.45, 10.45))
        .expect("valid conversion");
    assert_eq!(px_frac, PhysicalRect::new(0, 0, 12, 12));
}

#[test]
fn reverse_drag_normalizes_and_crops_accurately() {
    let display = DisplayGeometry::new(0.0, 0.0, 100.0, 100.0, 2.0);
    let mut fb = RgbaImage::filled(200, 200, RgbaColor::black()).expect("valid");
    let marker = RgbaColor::rgb(255, 64, 32);
    fb.set_pixel(40, 60, marker);

    // Drag bottom-right to top-left (negative width/height)
    let sel = LogicalRect::new(50.0, 60.0, -30.0, -30.0);
    let cropped = crop_display_rgba(&fb, display, sel).expect("crop succeeds");
    assert_eq!((cropped.width(), cropped.height()), (60, 60));
    assert_eq!(cropped.pixel(0, 0), Some(marker));
}

#[test]
fn invalid_scale_and_empty_selection_fail_cleanly() {
    let bad_display = DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 0.0);
    assert!(logical_to_physical(bad_display, LogicalRect::new(0.0, 0.0, 10.0, 10.0)).is_err());

    let ok_display = DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 2.0);
    assert!(logical_to_physical(ok_display, LogicalRect::new(10.0, 10.0, 0.0, 10.0)).is_err());
    assert!(logical_to_physical(ok_display, LogicalRect::new(5000.0, 5000.0, 50.0, 50.0)).is_err());
}

#[test]
fn handle_hit_test_and_resize_work_for_all_handles() {
    let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
    let rect = LogicalRect::new(100.0, 100.0, 200.0, 100.0);

    assert_eq!(
        hit_test_selection_handle(rect, 300.0, 200.0, 6.0),
        ResizeHandle::BottomRight
    );
    assert_eq!(
        hit_test_selection_handle(rect, 200.0, 100.0, 6.0),
        ResizeHandle::Top
    );

    let moved = apply_handle_resize(rect, ResizeHandle::Move, 25.0, -10.0, bounds);
    assert_eq!(moved, LogicalRect::new(125.0, 90.0, 200.0, 100.0));

    let shrunk = apply_handle_resize(rect, ResizeHandle::Left, 40.0, 0.0, bounds);
    assert_eq!(shrunk, LogicalRect::new(140.0, 100.0, 160.0, 100.0));
}

#[test]
fn resize_past_monitor_edge_keeps_anchored_edge() {
    let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
    let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);

    let toward_origin = apply_handle_resize(rect, ResizeHandle::TopLeft, -500.0, -500.0, bounds);
    assert_eq!(toward_origin, LogicalRect::new(0.0, 0.0, 300.0, 250.0));

    let toward_far = apply_handle_resize(rect, ResizeHandle::BottomRight, 5_000.0, 5_000.0, bounds);
    assert_eq!(toward_far, LogicalRect::new(100.0, 100.0, 900.0, 700.0));
}

#[test]
fn resize_across_anchor_still_flips_inside_bounds() {
    let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
    let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);
    let flipped = apply_handle_resize(rect, ResizeHandle::Left, 250.0, 0.0, bounds);
    assert_eq!(flipped, LogicalRect::new(300.0, 100.0, 50.0, 150.0));
}

#[test]
fn resize_collapsed_on_far_edge_stays_inside_bounds() {
    let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
    let rect = LogicalRect::new(999.0, 100.0, 1.0, 150.0);
    let collapsed = apply_handle_resize(rect, ResizeHandle::Left, 50.0, 0.0, bounds);
    assert_eq!(collapsed, LogicalRect::new(999.0, 100.0, 1.0, 150.0));
}

#[test]
fn non_finite_resize_delta_keeps_original_rect() {
    let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
    let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);
    assert_eq!(
        apply_handle_resize(rect, ResizeHandle::Right, f64::NAN, 10.0, bounds),
        rect
    );
}

#[test]
fn non_finite_display_origin_is_rejected() {
    let bad = DisplayGeometry::new(f64::NAN, 0.0, 1920.0, 1080.0, 1.0);
    assert!(bad.physical_size().is_err());
    assert!(logical_to_physical(bad, LogicalRect::new(0.0, 0.0, 100.0, 100.0)).is_err());
}
