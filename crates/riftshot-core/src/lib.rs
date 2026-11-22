//! `riftshot-core`: Shared pure-Rust screenshot coordinate math, `FastStone`-style annotation engine,
//! multi-image stitcher, PNG/JPEG/WebP codec, and panic-safe C ABI core library for `RiftShot`.
//!
//! This crate intentionally carries zero GUI or window-handle dependencies so it can be unit-tested,
//! benchmarked, linked statically into native macOS (Swift/AppKit) and Windows (Win32) shells, and
//! embedded into the single-file `RiftShot` binary.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod annotate;
pub mod capture_math;
pub mod codec;
pub mod error;
pub mod ffi;
pub mod image_buf;
pub mod stitch;
pub mod text_render;

pub use annotate::{
    AnnotationItem, AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, Point2D,
    RasterTextBitmap, SessionSnapshot, render_annotations,
};
pub use capture_math::{
    DisplayGeometry, LogicalRect, PhysicalRect, ResizeHandle, apply_handle_resize,
    clamp_physical_rect, crop_display_rgba, crop_rgba_physical, hit_test_selection_handle,
    logical_to_physical, normalize_drag_rect, nudge_logical_rect, pan_logical_rect,
    physical_to_logical,
};
pub use codec::{EncodeOptions, ImageFormat, decode_image, detect_format, encode_image};
pub use error::{CoreError, CoreResult, FfiErrorCode};
pub use image_buf::{RgbaColor, RgbaImage, checked_rgba_len};
pub use stitch::{
    DEFAULT_STITCH_MAX_BYTES, DEFAULT_STITCH_MAX_DIMENSION, DEFAULT_STITCH_MAX_PIXELS,
    ResizeStrategy, StitchAlignment, StitchConfig, StitchDirection, StitchMemoryLimits,
    StitchPlacement, StitchPlan, StitchQueue, plan_stitch, stitch_images,
};
