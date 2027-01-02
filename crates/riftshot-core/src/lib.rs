//! `riftshot-core`: Shared pure-Rust screenshot coordinate math, `FastStone`-style annotation engine,
//! multi-image stitcher, PNG/JPEG/WebP codec, and panic-safe C ABI core library for `RiftShot`.
//!
//! This crate intentionally carries zero GUI or window-handle dependencies so it can be unit-tested,
//! benchmarked, linked statically into native macOS (Swift/AppKit) and Windows (Win32) shells, and
//! embedded into the single-file `RiftShot` binary.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod annotate;
pub mod beautify;
pub mod capture_math;
pub mod capture_pick;
pub mod codec;
pub mod error;
pub mod ffi;
pub mod history;
pub mod i18n;
pub mod icons;
pub mod image_buf;
pub mod image_transform;
pub mod save_name;
pub mod scroll_capture;
pub mod settings;
pub mod stitch;
pub mod stitch_overlap;
mod stitch_queue;
pub mod text_render;
pub mod update;
pub mod virtual_desktop;

pub use annotate::{
    AnnotationItem, AnnotationKind, AnnotationSession, DEFAULT_MAX_HISTORY, LayerOrderOp, Point2D,
    RasterTextBitmap, ResizeHandlePoint, SessionSnapshot, render_annotations,
};
pub use capture_math::{
    DisplayGeometry, LogicalRect, PhysicalRect, ResizeHandle, apply_handle_resize,
    clamp_physical_rect, crop_display_rgba, crop_rgba_physical, hit_test_selection_handle,
    logical_to_physical, normalize_drag_rect, nudge_logical_rect, pan_logical_rect,
    physical_to_logical,
};
pub use capture_pick::{PickRect, tightest_containing_rect, topmost_containing_rect};
pub use codec::{
    EncodeOptions, ImageFormat, OutputQuality, SaveTimestamp, decode_image, detect_format,
    encode_image, format_byte_size, format_default_save_filename,
};
pub use error::{CoreError, CoreResult, FfiErrorCode};
pub use history::{
    HISTORY_LIMIT, HistoryEntry, clear_history, history_directory, list_history, record_history,
};
pub use i18n::{
    DEFAULT_LOCALE_CODE, I18nCatalog, LocaleDescriptor, TranslationBundle, available_locales,
    builtin_catalog, current_locale, format_placeholders, set_locale, tr, tr_args,
};
pub use icons::{
    MACOS_ICON_SIZES, WINDOWS_ICON_SIZES, decode_windows_icon, macos_icon_png, windows_icon_png,
};
pub use image_buf::{RgbaColor, RgbaImage, checked_rgba_len};
pub use save_name::{
    DEFAULT_FILENAME_TEMPLATE, quick_save_image, render_filename, resolve_save_directory,
};
pub use scroll_capture::{ScrollFrameStatus, ScrollStitchSession};
pub use settings::{
    APP_AUTHOR, APP_NAME, APP_REPOSITORY, APP_VERSION, AboutMetadata, AppSettings, KeyCombo,
    PlatformKind, ShortcutAction, ShortcutBindings, ShortcutKey, ShortcutModifiers,
};
pub use stitch::{
    DEFAULT_STITCH_MAX_BYTES, DEFAULT_STITCH_MAX_DIMENSION, DEFAULT_STITCH_MAX_PIXELS,
    PreparedStitchImages, ResizeStrategy, StitchAlignment, StitchConfig, StitchDirection,
    StitchMemoryLimits, StitchPlacement, StitchPlan, StitchQueue, estimate_owned_images,
    estimate_prepared_images, plan_stitch, prepare_stitch_images, stitch_images,
    stitch_prepared_images,
};
pub use stitch_overlap::{OverlapSeam, StitchOverlapMode, detect_pair_overlap};
pub use update::{
    DEFAULT_LATEST_RELEASE_API_URL, DEFAULT_RELEASES_PAGE_URL, MAX_ASSET_BYTES, MAX_JSON_BYTES,
    ReleaseAsset, SHA256SUMS_ASSET_NAME, SemVer, Sha256, UpdateCheckResult, UpdateTarget,
    evaluate_github_release_json, is_safe_update_url, latest_release_api_url, parse_file_url_path,
    parse_sha256_manifest, sanitize_asset_filename, sha256_hex, verify_asset_sha256,
};
