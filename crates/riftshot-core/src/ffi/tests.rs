//! Unit tests for `riftshot-core` C ABI crop, session, and stitch exports.

use std::ffi::CString;

use super::*;
use crate::error::FfiErrorCode;
use crate::image_buf::{RgbaColor, RgbaImage};

#[test]
fn ffi_crop_session_and_stitch_round_trip() {
    let img = RgbaImage::filled(80, 60, RgbaColor::rgb(20, 40, 60)).expect("valid");
    let disp =
        CString::new(r#"{"origin_x":0,"origin_y":0,"width":40,"height":30,"scale_factor":2.0}"#)
            .expect("cstr");
    let sel = CString::new(r#"{"x":5,"y":5,"width":20,"height":10}"#).expect("cstr");

    // SAFETY: Valid image bytes and C strings for crop FFI call.
    let cropped = unsafe {
        riftshot_crop_rgba(
            img.as_bytes().as_ptr(),
            img.as_bytes().len(),
            img.width(),
            img.height(),
            disp.as_ptr(),
            sel.as_ptr(),
        )
    };
    assert_eq!(cropped.code, FfiErrorCode::Ok.as_i32());
    assert_eq!((cropped.width, cropped.height), (40, 20));

    // Create session from cropped RGBA
    // SAFETY: `cropped.rgba` holds valid `40*20*4` bytes until freed below.
    let handle = unsafe {
        riftshot_session_create(
            cropped.rgba.data,
            cropped.rgba.len,
            cropped.width,
            cropped.height,
            50,
        )
    };
    assert!(!handle.is_null());

    let step_json = CString::new(
        r#"{"type":"step_number","center":{"x":15.0,"y":10.0},"number":0,"radius":6.0,"fill_color":{"r":255,"g":0,"b":0,"a":255},"text_color":{"r":255,"g":255,"b":255,"a":255},"font_size":10.0}"#,
    )
    .expect("cstr");
    // SAFETY: Valid live session handle and C string.
    let add_res = unsafe { riftshot_session_add_json(handle, step_json.as_ptr()) };
    assert_eq!(add_res.code, FfiErrorCode::Ok.as_i32());

    let export_opts = CString::new(r#"{"format":"png","quality":90}"#).expect("cstr");
    // SAFETY: Valid live session handle and C string.
    let png_res = unsafe { riftshot_session_export_encoded(handle, export_opts.as_ptr()) };
    assert_eq!(png_res.code, FfiErrorCode::Ok.as_i32());
    assert!(png_res.buffer.len > 32);

    // Stitch two copies of the exported PNG
    let slices = [
        RiftShotByteSlice {
            data: png_res.buffer.data,
            len: png_res.buffer.len,
        },
        RiftShotByteSlice {
            data: png_res.buffer.data,
            len: png_res.buffer.len,
        },
    ];
    let stitch_cfg = CString::new(r#"{"direction":"vertical","gap":4,"padding":2}"#).expect("cstr");
    // SAFETY: Both slices point into valid `png_res.buffer` memory.
    let stitched =
        unsafe { riftshot_stitch_encoded(slices.as_ptr(), slices.len(), stitch_cfg.as_ptr()) };
    assert_eq!(stitched.code, FfiErrorCode::Ok.as_i32());
    assert_eq!((stitched.width, stitched.height), (44, 48));

    // Explicit cleanup of all FFI allocations
    // SAFETY: Each value was allocated by `riftshot-core` and freed once here.
    unsafe {
        riftshot_free_image_result(stitched);
        riftshot_free_result(png_res);
        riftshot_free_result(add_res);
        riftshot_session_destroy(handle);
        riftshot_free_image_result(cropped);
    }
}

/// Copies a successful [`RiftShotResult`]'s byte buffer into a `Vec<u8>` and frees the FFI result.
///
/// # Arguments
/// * `res` - Owned FFI result returned by a `riftshot-core` export.
///
/// # Returns
/// * `Vec<u8>` - Copied payload bytes.
///
/// # Errors / Exceptions
/// * Panics if `res.code != 0` (test assertion failure).
///
/// # Examples
/// ```ignore
/// let bytes = take_ok_bytes(riftshot_i18n_locales_json());
/// ```
fn take_ok_bytes(res: RiftShotResult) -> Vec<u8> {
    assert_eq!(res.code, FfiErrorCode::Ok.as_i32());
    let out = if res.buffer.data.is_null() || res.buffer.len == 0 {
        Vec::new()
    } else {
        // SAFETY: `res.buffer` is valid for `res.buffer.len` bytes until freed below.
        unsafe { std::slice::from_raw_parts(res.buffer.data, res.buffer.len) }.to_vec()
    };
    // SAFETY: `res` was returned by `riftshot-core` and is freed once here.
    unsafe { riftshot_free_result(res) };
    out
}

#[test]
fn ffi_i18n_about_icon_and_settings_round_trip() {
    use crate::codec::decode_image;
    use crate::i18n::{LocaleDescriptor, TranslationBundle, set_locale};
    use crate::settings::{AboutMetadata, AppSettings, PlatformKind};

    // 1. Enumerate compiled-in locales (`en` default first)
    let locales_bytes = take_ok_bytes(riftshot_i18n_locales_json());
    let locales: Vec<LocaleDescriptor> =
        serde_json::from_slice(&locales_bytes).expect("locales JSON");
    assert_eq!(locales.first().map(|l| l.code.as_str()), Some("en"));
    let codes: Vec<&str> = locales.iter().map(|l| l.code.as_str()).collect();
    assert!(codes.contains(&"zh-CN"));
    assert!(codes.contains(&"zh-TW"));
    assert!(codes.contains(&"ja"));

    // 2. Fetch localized bundle and verify fallback on unknown locale
    let ja_cstr = CString::new("ja").expect("cstr");
    // SAFETY: Valid NUL-terminated C string.
    let ja_bytes = take_ok_bytes(unsafe { riftshot_i18n_bundle_json(ja_cstr.as_ptr()) });
    let ja_bundle: TranslationBundle = serde_json::from_slice(&ja_bytes).expect("ja bundle JSON");
    assert_eq!(ja_bundle.code, "ja");
    assert!(!ja_bundle.strings.is_empty());

    let unknown_cstr = CString::new("xx-UNKNOWN").expect("cstr");
    // SAFETY: Valid NUL-terminated C string.
    let fallback_bytes = take_ok_bytes(unsafe { riftshot_i18n_bundle_json(unknown_cstr.as_ptr()) });
    let fallback_bundle: TranslationBundle =
        serde_json::from_slice(&fallback_bytes).expect("fallback bundle JSON");
    assert_eq!(fallback_bundle.code, "en");

    // 3. Fetch localized 5-field AboutMetadata
    let zh_cstr = CString::new("zh-CN").expect("cstr");
    // SAFETY: Valid NUL-terminated C string.
    let about_bytes = take_ok_bytes(unsafe { riftshot_about_metadata_json(zh_cstr.as_ptr()) });
    let about: AboutMetadata = serde_json::from_slice(&about_bytes).expect("about JSON");
    assert_eq!(about.name, "RiftShot");
    assert_eq!(about.author, "cSan");
    assert_eq!(about.repository, "https://github.com/cyhfvg/RiftShot");
    assert!(!about.version.is_empty());
    assert!(!about.slogan.is_empty());

    // 4. Fetch embedded macOS icon PNGs across DPI tiers
    for target_px in [16u32, 32, 64, 128, 256, 512] {
        let png_bytes = take_ok_bytes(riftshot_app_icon_png(target_px));
        assert!(png_bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
        let decoded = decode_image(&png_bytes).expect("decode embedded macOS icon");
        assert_eq!((decoded.width(), decoded.height()), (target_px, target_px));
    }

    // 5. Query default settings snapshot and test macOS shortcut recording validation
    let mac_cstr = CString::new("macos").expect("cstr");
    // SAFETY: Valid NUL-terminated C string.
    let default_bytes = take_ok_bytes(unsafe { riftshot_settings_default_json(mac_cstr.as_ptr()) });
    let snap: serde_json::Value = serde_json::from_slice(&default_bytes).expect("snapshot JSON");
    assert_eq!(snap["settings"]["language"].as_str(), Some("en"));
    assert_eq!(
        snap["resolved"].as_object().map(serde_json::Map::len),
        Some(14)
    );

    // Verify macOS default global shortcuts are `⌃⌘A` (`0x1100`, key `0x00`) and `⌃⌘S` (`0x1100`, key `0x01`)
    assert_eq!(
        snap["resolved"]["capture_area"]["display"].as_str(),
        Some("⌃⌘A")
    );
    assert_eq!(
        snap["resolved"]["capture_to_stitch"]["display"].as_str(),
        Some("⌃⌘S")
    );

    let cfg_json = serde_json::to_string(&AppSettings::default_for_platform(PlatformKind::MacOs))
        .expect("settings JSON");
    let cfg_cstr = CString::new(cfg_json).expect("cstr");
    let act_cstr = CString::new("capture_area").expect("cstr");
    // macOS keyCode 0x07 ('X'), Carbon cmdKey (0x0100) | shiftKey (0x0200)
    // SAFETY: Valid NUL-terminated C strings.
    let updated_bytes = take_ok_bytes(unsafe {
        riftshot_settings_set_shortcut_macos_json(
            cfg_cstr.as_ptr(),
            act_cstr.as_ptr(),
            0x07,
            0x0300,
        )
    });
    let updated_snap: serde_json::Value =
        serde_json::from_slice(&updated_bytes).expect("updated snapshot JSON");
    assert_eq!(
        updated_snap["resolved"]["capture_area"]["display"].as_str(),
        Some("⇧⌘X")
    );

    // Reject duplicate global shortcut (collision with default `capture_to_stitch` = Ctrl+Cmd+S, keyCode 0x01, mods 0x1100)
    // SAFETY: Valid NUL-terminated C strings.
    let dup_res = unsafe {
        riftshot_settings_set_shortcut_macos_json(
            cfg_cstr.as_ptr(),
            act_cstr.as_ptr(),
            0x01,
            0x1100,
        )
    };
    assert_eq!(dup_res.code, FfiErrorCode::InvalidArgument.as_i32());
    assert!(!dup_res.error_message.is_null());
    // SAFETY: `dup_res` was returned by `riftshot-core`.
    unsafe { riftshot_free_result(dup_res) };

    // Reject malformed JSON in `riftshot_settings_save_json` before touching disk
    let bad_cstr = CString::new("{invalid").expect("cstr");
    // SAFETY: Valid NUL-terminated C strings.
    let bad_save = unsafe { riftshot_settings_save_json(mac_cstr.as_ptr(), bad_cstr.as_ptr()) };
    assert_eq!(bad_save.code, FfiErrorCode::InvalidJson.as_i32());
    // SAFETY: `bad_save` was returned by `riftshot-core`.
    unsafe { riftshot_free_result(bad_save) };

    // Reset global locale back to canonical English default
    set_locale("en");
}

#[test]
fn ffi_update_evaluate_and_verify_sha256_round_trip() {
    use crate::update::{UpdateCheckResult, sha256_hex};

    let cfg_bytes = take_ok_bytes(riftshot_update_config_json());
    let cfg_val: serde_json::Value =
        serde_json::from_slice(&cfg_bytes).expect("update config JSON");
    assert!(cfg_val["api_url"].as_str().is_some());
    assert!(cfg_val["current_version"].as_str().is_some());

    let cur = CString::new("0.1.5").expect("cstr");
    let target = CString::new("aarch64-apple-darwin").expect("cstr");
    let payload_json = CString::new(
        r#"{
          "tag_name": "v0.1.6",
          "body": "Manual update support",
          "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v0.1.6",
          "assets": [
            {"name": "RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz", "size": 512},
            {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/SHA256SUMS.txt", "size": 128}
          ]
        }"#,
    )
    .expect("cstr");

    // SAFETY: All pointers are valid NUL-terminated C strings.
    let eval_bytes = take_ok_bytes(unsafe {
        riftshot_update_evaluate_release_json(cur.as_ptr(), target.as_ptr(), payload_json.as_ptr())
    });
    let eval: UpdateCheckResult = serde_json::from_slice(&eval_bytes).expect("eval result");
    assert!(eval.has_update);
    assert_eq!(eval.latest_version, "0.1.6");

    let archive = b"mock-tar-gz-bytes";
    let manifest_str = format!(
        "{}  RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz\n",
        sha256_hex(archive)
    );
    let manifest_c = CString::new(manifest_str).expect("cstr");
    let asset_c = CString::new("RiftShot-v0.1.6-aarch64-apple-darwin.tar.gz").expect("cstr");
    // SAFETY: Valid slice and C strings.
    let ok_bytes = take_ok_bytes(unsafe {
        riftshot_update_verify_sha256(
            archive.as_ptr(),
            archive.len(),
            manifest_c.as_ptr(),
            asset_c.as_ptr(),
        )
    });
    let ok_val: serde_json::Value = serde_json::from_slice(&ok_bytes).expect("sha ok json");
    assert_eq!(ok_val["verified"].as_bool(), Some(true));

    let bad = b"corrupted";
    // SAFETY: Valid slice and C strings.
    let err_res = unsafe {
        riftshot_update_verify_sha256(
            bad.as_ptr(),
            bad.len(),
            manifest_c.as_ptr(),
            asset_c.as_ptr(),
        )
    };
    assert_eq!(err_res.code, FfiErrorCode::InvalidArgument.as_i32());
    // SAFETY: Returned by `riftshot-core`.
    unsafe { riftshot_free_result(err_res) };
}

#[test]
fn ffi_null_and_invalid_utf8_use_documented_codes() {
    // SAFETY: Null is the case under test.
    let null_res = unsafe { riftshot_i18n_bundle_json(std::ptr::null()) };
    assert_eq!(null_res.code, FfiErrorCode::NullPointer.as_i32());
    // SAFETY: Returned by `riftshot-core`.
    unsafe { riftshot_free_result(null_res) };

    // SAFETY: Bytes are not valid UTF-8 and contain no interior NUL, so `from_vec_unchecked` is sound.
    let bad = unsafe { CString::from_vec_unchecked(vec![0xFF, 0xFE]) };
    // SAFETY: `bad` is NUL-terminated and not valid UTF-8.
    let utf8_res = unsafe { riftshot_i18n_bundle_json(bad.as_ptr()) };
    assert_eq!(utf8_res.code, FfiErrorCode::InvalidUtf8.as_i32());
    // SAFETY: Returned by `riftshot-core`.
    unsafe { riftshot_free_result(utf8_res) };
}

#[test]
fn ffi_crop_virtual_desktop_spans_monitors() {
    let left = RgbaImage::filled(100, 50, RgbaColor::rgb(255, 0, 0)).expect("left");
    let right = RgbaImage::filled(100, 50, RgbaColor::rgb(0, 255, 0)).expect("right");
    let left_slice = RiftShotRgbaSlice {
        data: left.as_bytes().as_ptr(),
        len: left.as_bytes().len(),
        width: left.width(),
        height: left.height(),
    };
    let right_slice = RiftShotRgbaSlice {
        data: right.as_bytes().as_ptr(),
        len: right.as_bytes().len(),
        width: right.width(),
        height: right.height(),
    };
    let monitors = [
        RiftShotMonitorFrame {
            image: left_slice,
            origin_x: 0.0,
            origin_y: 0.0,
            width: 100.0,
            height: 50.0,
            scale_factor: 2.0,
        },
        RiftShotMonitorFrame {
            image: right_slice,
            origin_x: 100.0,
            origin_y: 0.0,
            width: 100.0,
            height: 50.0,
            scale_factor: 2.0,
        },
    ];
    let sel = CString::new(r#"{"x":50,"y":10,"width":100,"height":20}"#).expect("sel");

    // SAFETY: Both monitor slices borrow valid live `RgbaImage` buffers for the call duration,
    // and `monitors` is a valid contiguous array of `RiftShotMonitorFrame` entries.
    let cropped =
        unsafe { riftshot_crop_virtual_desktop(sel.as_ptr(), monitors.as_ptr(), monitors.len()) };
    assert_eq!(cropped.code, FfiErrorCode::Ok.as_i32());
    assert_eq!((cropped.width, cropped.height), (200, 40));
    assert_eq!(cropped.rgba.len, 200 * 40 * 4);
    // Left half of the crop is red, right half is green.
    // SAFETY: `cropped.rgba` was allocated by `riftshot-core` and is valid for its length.
    let bytes = unsafe { std::slice::from_raw_parts(cropped.rgba.data, cropped.rgba.len) };
    assert_eq!(bytes[0], 255);
    assert_eq!(bytes[3], 255);
    assert_eq!(bytes[100 * 4], 0);
    assert_eq!(bytes[100 * 4 + 1], 255);
    // SAFETY: Allocated by `riftshot-core` and freed once here.
    unsafe { riftshot_free_image_result(cropped) };
}

#[test]
fn ffi_stitch_preview_reuses_prepared_pixels_after_gap_change() {
    let first = RgbaImage::filled(16, 10, RgbaColor::rgb(255, 0, 0)).expect("first");
    let second = RgbaImage::filled(16, 12, RgbaColor::rgb(0, 0, 255)).expect("second");
    let slices = [
        RiftShotRgbaSlice {
            data: first.as_bytes().as_ptr(),
            len: first.as_bytes().len(),
            width: first.width(),
            height: first.height(),
        },
        RiftShotRgbaSlice {
            data: second.as_bytes().as_ptr(),
            len: second.as_bytes().len(),
            width: second.width(),
            height: second.height(),
        },
    ];
    let handle = riftshot_stitch_preview_create();
    assert!(!handle.is_null());
    let direction = CString::new("vertical").expect("dir");
    let overlap = CString::new("off").expect("overlap");
    // SAFETY: Handle, slices, and C strings stay live for the prepare call.
    let prepared = unsafe {
        riftshot_stitch_preview_prepare(
            handle,
            slices.as_ptr(),
            slices.len(),
            direction.as_ptr(),
            overlap.as_ptr(),
        )
    };
    assert_eq!(prepared.code, FfiErrorCode::Ok.as_i32());
    // SAFETY: `prepared` was returned by riftshot-core.
    unsafe { riftshot_free_result(prepared) };

    let cfg_gap0 = CString::new(r#"{"direction":"vertical","gap":0,"padding":0}"#).expect("cfg");
    let cfg_gap8 = CString::new(r#"{"direction":"vertical","gap":8,"padding":0}"#).expect("cfg");
    // SAFETY: Handle remains live; config strings are valid.
    let first_img = unsafe { riftshot_stitch_preview_render(handle, cfg_gap0.as_ptr()) };
    assert_eq!(first_img.code, FfiErrorCode::Ok.as_i32());
    assert_eq!((first_img.width, first_img.height), (16, 22));
    // SAFETY: Handle remains live; config strings are valid.
    let gapped = unsafe { riftshot_stitch_preview_render(handle, cfg_gap8.as_ptr()) };
    assert_eq!(gapped.code, FfiErrorCode::Ok.as_i32());
    assert_eq!((gapped.width, gapped.height), (16, 30));
    // SAFETY: Results and handle were allocated by riftshot-core and are freed once.
    unsafe {
        riftshot_free_image_result(first_img);
        riftshot_free_image_result(gapped);
        riftshot_stitch_preview_destroy(handle);
    }
}
