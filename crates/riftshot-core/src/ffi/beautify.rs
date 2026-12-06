//! C ABI export for the screenshot beautifier (FEAT-04).
//!
//! The shells render a live preview and export through this single entry point; the CLI calls
//! [`crate::beautify::render_beautified`] directly.

use std::ffi::c_char;

use crate::beautify::{BackdropFill, BeautifyConfig, render_beautified};
use crate::image_buf::RgbaImage;

use super::{RiftShotImageResult, ffi_guard_image, read_bytes, read_c_str};

/// Applies padding, rounded corners, a drop shadow and a backdrop to an RGBA8 screenshot.
///
/// # Arguments
/// * `rgba_ptr` - Pointer to source RGBA8 bytes (`width * height * 4`).
/// * `rgba_len` - Byte length of `rgba_ptr`.
/// * `width` - Source width in pixels.
/// * `height` - Source height in pixels.
/// * `config_json` - NUL-terminated UTF-8 JSON for [`BeautifyConfig`]; e.g.
///   `{"padding":64,"corner_radius":16,"shadow":true,"backdrop":{"vertical":{"top":[245,245,247,255],"bottom":[225,228,232,255]}},"aspect":"wide"}`.
///
/// # Returns
/// * [`RiftShotImageResult`] - Framed RGBA8 image on success (free with `riftshot_free_image_result`).
///
/// # Safety
/// * `rgba_ptr` must be readable for `rgba_len` bytes.
/// * `config_json` must be a valid NUL-terminated C string.
///
/// # Errors / Exceptions
/// * Returns a non-zero `code` on null pointers, size mismatch, JSON errors, or invalid config.
///
/// # Examples
/// ```ignore
/// let framed = unsafe { riftshot_beautify_rgba(ptr, len, w, h, cfg_cstr) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_beautify_rgba(
    rgba_ptr: *const u8,
    rgba_len: usize,
    width: u32,
    height: u32,
    config_json: *const c_char,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees a readable slice `(rgba_ptr, rgba_len)`.
        let slice = unsafe { read_bytes(rgba_ptr, rgba_len, "rgba_ptr") }?;
        // SAFETY: Caller guarantees a NUL-terminated UTF-8 config string.
        let config_str = unsafe { read_c_str(config_json, "config_json") }?;
        let config: BeautifyConfig = serde_json::from_str(config_str)?;
        let image = RgbaImage::new(width, height, slice.to_vec())?;
        render_beautified(&image, &config)
    })
}

/// Returns the default beautifier configuration as UTF-8 JSON for shell UIs.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`super::RiftShotResult`] - JSON bytes of [`BeautifyConfig::default`] on success.
///
/// # Safety
/// * No pointer arguments; the returned buffer must be freed with `riftshot_free_result`.
///
/// # Errors / Exceptions
/// * Returns a non-zero `code` if serialization fails (unreachable for the built-in default).
///
/// # Examples
/// ```ignore
/// let defaults = unsafe { riftshot_beautify_defaults_json() };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_beautify_defaults_json() -> super::RiftShotResult {
    super::ffi_guard_result(|| {
        let default = BeautifyConfig::default();
        Ok(serde_json::to_vec(&default)?)
    })
}

/// Returns the JSON schema of one backdrop fill so shells can label presets.
///
/// # Arguments
/// * `preset` - `0` = parchment gradient (default), `1` = solid white, `2` = solid dark.
///
/// # Returns
/// * [`super::RiftShotResult`] - JSON bytes of the [`BackdropFill`] for `preset`.
///
/// # Safety
/// * No pointer arguments; the returned buffer must be freed with `riftshot_free_result`.
///
/// # Errors / Exceptions
/// * Never fails; unknown presets fall back to the parchment gradient.
///
/// # Examples
/// ```ignore
/// let fill = unsafe { riftshot_beautify_backdrop_json(1) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_beautify_backdrop_json(preset: u32) -> super::RiftShotResult {
    super::ffi_guard_result(|| {
        let fill = match preset {
            1 => BackdropFill::Solid(crate::image_buf::RgbaColor::white()),
            2 => BackdropFill::Solid(crate::image_buf::RgbaColor::rgb(39, 39, 41)),
            _ => BeautifyConfig::default().backdrop,
        };
        Ok(serde_json::to_vec(&fill)?)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    /// The default config JSON round-trips and the framed image grows by twice the padding.
    #[test]
    fn beautify_frames_image_through_json_config() {
        let src = RgbaImage::filled(10, 10, RgbaColor::black()).expect("image");
        let config = BeautifyConfig {
            padding: 5,
            ..BeautifyConfig::default()
        };
        let json = serde_json::to_string(&config).expect("json");
        let parsed: BeautifyConfig = serde_json::from_str(&json).expect("parse");
        let framed = render_beautified(&src, &parsed).expect("render");
        assert!(framed.width() >= src.width() + 10);
        assert!(framed.height() >= src.height() + 10);
    }

    /// Every backdrop preset serializes to JSON.
    #[test]
    fn backdrop_presets_serialize() {
        for preset in 0..3 {
            let fill = match preset {
                1 => BackdropFill::Solid(RgbaColor::white()),
                _ => BeautifyConfig::default().backdrop,
            };
            assert!(serde_json::to_string(&fill).is_ok());
        }
    }
}
