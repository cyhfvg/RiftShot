//! Multi-image stitching, `i18n` localization, About metadata, app icon, and user settings C ABI exports.

use std::ffi::c_char;

use serde::{Deserialize, Serialize};

use crate::codec::decode_image;
use crate::error::CoreError;
use crate::i18n::{available_locales, builtin_catalog, set_locale};
use crate::icons::macos_icon_png;
use crate::image_buf::RgbaImage;
use crate::settings::{AboutMetadata, AppSettings, KeyCombo, PlatformKind, ShortcutAction};
use crate::stitch::{StitchConfig, estimate_owned_images, plan_stitch, stitch_owned_images};

use super::{
    DimensionEntry, RiftShotByteSlice, RiftShotImageResult, RiftShotResult, RiftShotRgbaSlice,
    ffi_guard_image, ffi_guard_result, read_bytes, read_c_str,
};

/// Estimates output dimensions, placements, and raw memory footprint for a multi-image stitch without allocating pixels.
///
/// # Arguments
/// * `dimensions_json` - NUL-terminated JSON array of `{"width": u32, "height": u32}` entries.
/// * `config_json` - NUL-terminated JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::stitch::StitchPlan`] on success.
///
/// # Safety
/// * Both pointers must be valid NUL-terminated UTF-8 C strings when non-null.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::StitchMemoryLimitExceeded`] when the stitch would exceed configured memory/dimension guards.
///
/// # Examples
/// ```ignore
/// let plan = unsafe { riftshot_stitch_estimate_json(dims_cstr, cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_estimate_json(
    dimensions_json: *const c_char,
    config_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let dims_str = unsafe { read_c_str(dimensions_json, "dimensions_json") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let entries: Vec<DimensionEntry> = serde_json::from_str(dims_str)?;
        let dims: Vec<(u32, u32)> = entries.into_iter().map(|d| (d.width, d.height)).collect();
        let config: StitchConfig = serde_json::from_str(cfg_str)?;
        let plan = plan_stitch(&dims, &config)?;
        Ok(serde_json::to_vec(&plan)?)
    })
}

/// Estimates a stitch plan from RGBA8 pixels, trimming shared rows first when overlap is `Auto`.
///
/// Unlike [`riftshot_stitch_estimate_json`], this export can see the screenshot pixels, so
/// `overlap_mode: "auto"` matches [`riftshot_stitch_rgba`].
///
/// # Arguments
/// * `images_ptr` - Pointer to `count` [`RiftShotRgbaSlice`] structs.
/// * `count` - Number of input images.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::stitch::StitchPlan`] on success.
///
/// # Safety
/// * `images_ptr` must be valid for `count` structs and every element's `data` valid for `len` bytes.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::EmptyStitchInput`], [`FfiErrorCode::StitchMemoryLimitExceeded`],
///   or validation errors on failure.
///
/// # Examples
/// ```ignore
/// let plan = unsafe { riftshot_stitch_estimate_rgba(slices.as_ptr(), slices.len(), cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_estimate_rgba(
    images_ptr: *const RiftShotRgbaSlice,
    count: usize,
    config_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        if count == 0 {
            return Err(CoreError::EmptyStitchInput);
        }
        if images_ptr.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "images_ptr is null".to_string(),
            });
        }
        // SAFETY: Caller guarantees `images_ptr` points to `count` initialized `RiftShotRgbaSlice` items.
        let raw_slices = unsafe { std::slice::from_raw_parts(images_ptr, count) };
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;

        let mut owned = Vec::with_capacity(count);
        for s in raw_slices {
            // SAFETY: Caller guarantees each slice's `(data, len)` is readable.
            let bytes = unsafe { read_bytes(s.data, s.len, "image.data") }?;
            owned.push(RgbaImage::new(s.width, s.height, bytes.to_vec())?);
        }
        let plan = estimate_owned_images(&owned, &config)?;
        Ok(serde_json::to_vec(&plan)?)
    })
}

/// Stitches an array of raw RGBA8 images into one composited RGBA8 image.
///
/// # Arguments
/// * `images_ptr` - Pointer to `count` [`RiftShotRgbaSlice`] structs.
/// * `count` - Number of input images.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotImageResult`] - Stitched RGBA8 image on success.
///
/// # Safety
/// * `images_ptr` must be valid for `count` structs and every element's `data` valid for `len` bytes.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns [`FfiErrorCode::EmptyStitchInput`], [`FfiErrorCode::StitchMemoryLimitExceeded`],
///   or validation errors on failure.
///
/// # Examples
/// ```ignore
/// let stitched = unsafe { riftshot_stitch_rgba(slices.as_ptr(), slices.len(), cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_rgba(
    images_ptr: *const RiftShotRgbaSlice,
    count: usize,
    config_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        if count == 0 {
            return Err(CoreError::EmptyStitchInput);
        }
        if images_ptr.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "images_ptr is null".to_string(),
            });
        }
        // SAFETY: Caller guarantees `images_ptr` points to `count` initialized `RiftShotRgbaSlice` items.
        let raw_slices = unsafe { std::slice::from_raw_parts(images_ptr, count) };
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;

        let mut owned = Vec::with_capacity(count);
        for s in raw_slices {
            // SAFETY: Caller guarantees each slice's `(data, len)` is readable.
            let bytes = unsafe { read_bytes(s.data, s.len, "image.data") }?;
            owned.push(RgbaImage::new(s.width, s.height, bytes.to_vec())?);
        }
        stitch_owned_images(owned, &config)
    })
}

/// Decodes and stitches an array of encoded image byte slices (PNG/JPEG/WebP) into one RGBA8 image.
///
/// # Arguments
/// * `buffers_ptr` - Pointer to `count` [`RiftShotByteSlice`] structs.
/// * `count` - Number of encoded input images.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`StitchConfig`].
///
/// # Returns
/// * [`RiftShotImageResult`] - Stitched RGBA8 image on success.
///
/// # Safety
/// * `buffers_ptr` must be valid for `count` structs and every element's `data` valid for `len` bytes.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns codec, empty-input, or memory-limit errors on failure.
///
/// # Examples
/// ```ignore
/// let stitched = unsafe { riftshot_stitch_encoded(bufs.as_ptr(), bufs.len(), cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_stitch_encoded(
    buffers_ptr: *const RiftShotByteSlice,
    count: usize,
    config_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        if count == 0 {
            return Err(CoreError::EmptyStitchInput);
        }
        if buffers_ptr.is_null() {
            return Err(CoreError::InvalidArgument {
                detail: "buffers_ptr is null".to_string(),
            });
        }
        // SAFETY: Caller guarantees `buffers_ptr` points to `count` initialized `RiftShotByteSlice` items.
        let raw_slices = unsafe { std::slice::from_raw_parts(buffers_ptr, count) };
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let cfg_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: StitchConfig = serde_json::from_str(cfg_str)?;

        let mut owned = Vec::with_capacity(count);
        for s in raw_slices {
            // SAFETY: Caller guarantees each slice's `(data, len)` is readable.
            let bytes = unsafe { read_bytes(s.data, s.len, "buffer.data") }?;
            owned.push(decode_image(bytes)?);
        }
        stitch_owned_images(owned, &config)
    })
}

/// Precomputed native macOS Carbon keybinding & display badge for one [`ShortcutAction`].
#[derive(Debug, Clone, Serialize, Deserialize)]
struct ResolvedMacShortcutDto {
    display: String,
    carbon_modifiers: u32,
    carbon_keycode: u32,
}

/// Enriched settings snapshot JSON returned across C ABI so native shells do not duplicate keycode math.
#[derive(Debug, Clone, Serialize, Deserialize)]
struct FfiSettingsSnapshot {
    settings: AppSettings,
    resolved: std::collections::BTreeMap<String, ResolvedMacShortcutDto>,
}

/// Builds an [`FfiSettingsSnapshot`] with normalized locale and precomputed platform display/Carbon bindings.
///
/// # Arguments
/// * `mut settings` - Source application settings.
/// * `platform` - Target platform convention.
///
/// # Returns
/// * [`FfiSettingsSnapshot`] - Enriched settings payload ready for JSON serialization.
///
/// # Errors / Exceptions
/// * None. Infallible projection.
///
/// # Examples
/// ```ignore
/// let snap = build_settings_snapshot(AppSettings::default(), PlatformKind::MacOs);
/// ```
fn build_settings_snapshot(
    mut settings: AppSettings,
    platform: PlatformKind,
) -> FfiSettingsSnapshot {
    settings.normalize();
    let mut resolved = std::collections::BTreeMap::new();
    for &action in ShortcutAction::all() {
        let combo = settings.shortcuts.get(action);
        let (carbon_modifiers, carbon_keycode) = combo.to_macos_carbon();
        let action_key = serde_json::to_value(action)
            .ok()
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        resolved.insert(
            action_key,
            ResolvedMacShortcutDto {
                display: combo.display_for_platform(platform),
                carbon_modifiers,
                carbon_keycode,
            },
        );
    }
    FfiSettingsSnapshot { settings, resolved }
}

/// Returns a JSON array of all compiled-in [`crate::i18n::LocaleDescriptor`] entries (`"en"` first).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON array of available locales.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` only on unexpected JSON failure or panic.
///
/// # Examples
/// ```
/// use riftshot_core::ffi::{riftshot_free_result, riftshot_i18n_locales_json};
///
/// let res = riftshot_i18n_locales_json();
/// assert_eq!(res.code, 0);
/// // SAFETY: `res` was returned by `riftshot_i18n_locales_json`.
/// unsafe { riftshot_free_result(res) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_i18n_locales_json() -> RiftShotResult {
    ffi_guard_result(|| Ok(serde_json::to_vec(available_locales())?))
}

/// Returns the resolved [`crate::i18n::TranslationBundle`] JSON for `locale_code` (with `"en"` fallback)
/// and updates the active core locale.
///
/// # Arguments
/// * `locale_code` - NUL-terminated UTF-8 locale tag (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::i18n::TranslationBundle`].
///
/// # Safety
/// * `locale_code` must be a valid NUL-terminated UTF-8 C string when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if `locale_code` is null or invalid UTF-8.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_i18n_bundle_json(lang_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_i18n_bundle_json(locale_code: *const c_char) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let code = unsafe { read_c_str(locale_code, "locale_code") }?;
        let normalized = set_locale(code);
        let bundle = builtin_catalog().bundle(&normalized);
        Ok(serde_json::to_vec(bundle)?)
    })
}

/// Returns localized [`AboutMetadata`] JSON (`name`, `version`, `slogan`, `author`, `repository`).
///
/// # Arguments
/// * `locale_code` - NUL-terminated UTF-8 locale tag.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`AboutMetadata`].
///
/// # Safety
/// * `locale_code` must be a valid NUL-terminated UTF-8 C string when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if `locale_code` is null or invalid UTF-8.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_about_metadata_json(lang_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_about_metadata_json(
    locale_code: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let code = unsafe { read_c_str(locale_code, "locale_code") }?;
        let meta = AboutMetadata::localized(code);
        Ok(serde_json::to_vec(&meta)?)
    })
}

/// Returns embedded macOS application icon PNG bytes for `target_px` (`16, 32, 64, 128, 256, 512`).
///
/// # Arguments
/// * `target_px` - Requested icon pixel dimension.
///
/// # Returns
/// * [`RiftShotResult`] - Owned PNG byte buffer (free with [`riftshot_free_result`]).
///
/// # Errors / Exceptions
/// * Infallible lookup wrapped in [`RiftShotResult`].
///
/// # Examples
/// ```
/// use riftshot_core::ffi::{riftshot_app_icon_png, riftshot_free_result};
///
/// let res = riftshot_app_icon_png(32);
/// assert_eq!(res.code, 0);
/// assert!(res.buffer.len > 100);
/// // SAFETY: `res` was allocated by `riftshot_app_icon_png`.
/// unsafe { riftshot_free_result(res) };
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_app_icon_png(target_px: u32) -> RiftShotResult {
    ffi_guard_result(|| Ok(macos_icon_png(target_px).to_vec()))
}

/// Loads user settings from disk (falling back to `"en"` + platform defaults) and returns an enriched JSON snapshot.
///
/// # Arguments
/// * `platform` - NUL-terminated platform string (`"macos"` or `"windows"`).
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON containing `settings` and `resolved` shortcut descriptors.
///
/// # Safety
/// * `platform` must be a valid NUL-terminated UTF-8 C string when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if `platform` is null or invalid UTF-8.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_settings_load_json(plat_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_settings_load_json(platform: *const c_char) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let plat_str = unsafe { read_c_str(platform, "platform") }?;
        let plat = PlatformKind::from_name(plat_str);
        let settings = AppSettings::load_or_default(plat);
        Ok(serde_json::to_vec(&build_settings_snapshot(
            settings, plat,
        ))?)
    })
}

/// Returns default user settings (`language = "en"`) for `platform` as an enriched JSON snapshot.
///
/// # Arguments
/// * `platform` - NUL-terminated platform string (`"macos"` or `"windows"`).
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON containing default `settings` and `resolved` shortcut descriptors.
///
/// # Safety
/// * `platform` must be a valid NUL-terminated UTF-8 C string when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if `platform` is null or invalid UTF-8.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_settings_default_json(plat_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_settings_default_json(platform: *const c_char) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C string.
        let plat_str = unsafe { read_c_str(platform, "platform") }?;
        let plat = PlatformKind::from_name(plat_str);
        let settings = AppSettings::default_for_platform(plat);
        Ok(serde_json::to_vec(&build_settings_snapshot(
            settings, plat,
        ))?)
    })
}

/// Validates and saves `settings_json` to the per-user config file and returns the normalized snapshot JSON.
///
/// # Arguments
/// * `platform` - NUL-terminated platform string (`"macos"` or `"windows"`).
/// * `settings_json` - NUL-terminated UTF-8 JSON for [`AppSettings`].
///
/// # Returns
/// * [`RiftShotResult`] - Normalized `FfiSettingsSnapshot` JSON on success, or localized validation error.
///
/// # Safety
/// * Both `platform` and `settings_json` must be valid NUL-terminated UTF-8 C strings when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if JSON is malformed, shortcuts conflict, or disk write fails.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_settings_save_json(plat_cstr, cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_settings_save_json(
    platform: *const c_char,
    settings_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let plat_str = unsafe { read_c_str(platform, "platform") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let cfg_str = unsafe { read_c_str(settings_json, "settings_json") }?;
        let plat = PlatformKind::from_name(plat_str);
        let mut settings: AppSettings = serde_json::from_str(cfg_str)?;
        settings.normalize();
        settings.save(plat)?;
        Ok(serde_json::to_vec(&build_settings_snapshot(
            settings, plat,
        ))?)
    })
}

/// Validates and applies a recorded macOS key press (`key_code` + `carbon_modifiers`) to `action_name`
/// inside `settings_json`, returning the updated snapshot JSON without writing to disk yet.
///
/// # Arguments
/// * `settings_json` - Current [`AppSettings`] JSON string.
/// * `action_name` - Snake-case [`ShortcutAction`] identifier (e.g. `"capture_area"`, `"editor_undo"`).
/// * `key_code` - macOS `NSEvent.keyCode` (`kVK_*`).
/// * `carbon_modifiers` - Carbon modifier mask (`cmdKey`, `optionKey`, `controlKey`, `shiftKey`).
///
/// # Returns
/// * [`RiftShotResult`] - Updated `FfiSettingsSnapshot` JSON, or localized validation error message.
///
/// # Safety
/// * `settings_json` and `action_name` must be valid NUL-terminated UTF-8 C strings when non-null.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` if the key is unsupported/reserved, lacks required modifiers, or collides.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_settings_set_shortcut_macos_json(cfg_cstr, act_cstr, 0x07, 0x0900) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_settings_set_shortcut_macos_json(
    settings_json: *const c_char,
    action_name: *const c_char,
    key_code: u16,
    carbon_modifiers: u16,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let cfg_str = unsafe { read_c_str(settings_json, "settings_json") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let act_str = unsafe { read_c_str(action_name, "action_name") }?;
        let mut settings: AppSettings = serde_json::from_str(cfg_str)?;
        settings.normalize();
        let quoted_action = format!("{act_str:?}");
        let action: ShortcutAction = serde_json::from_str(&quoted_action)?;

        let combo = KeyCombo::from_macos_event(key_code, carbon_modifiers).ok_or_else(|| {
            let msg = builtin_catalog().translate_args(
                &settings.language,
                "settings.err.reserved",
                &[("combo", &format!("0x{key_code:02X}"))],
            );
            CoreError::InvalidArgument { detail: msg }
        })?;

        settings.shortcuts.try_set_validated(
            action,
            combo,
            PlatformKind::MacOs,
            &settings.language,
        )?;
        Ok(serde_json::to_vec(&build_settings_snapshot(
            settings,
            PlatformKind::MacOs,
        ))?)
    })
}
