//! Panic-safe C ABI exports for manual update release evaluation and SHA-256 verification.

use std::ffi::c_char;

use serde::Serialize;

use crate::settings::APP_VERSION;
use crate::update::{
    DEFAULT_RELEASES_PAGE_URL, UpdateTarget, evaluate_github_release_json, latest_release_api_url,
    verify_asset_sha256,
};

use super::{RiftShotResult, ffi_guard_result, read_bytes, read_c_str};

/// JSON payload returned by [`riftshot_update_config_json`].
#[derive(Debug, Serialize)]
struct FfiUpdateConfig {
    current_version: &'static str,
    api_url: String,
    releases_url: &'static str,
    target_triple: &'static str,
}

/// JSON payload returned by [`riftshot_update_verify_sha256`].
#[derive(Debug, Serialize)]
struct FfiSha256Verified {
    sha256: String,
    verified: bool,
}

/// Returns the active manual-update configuration (`current_version`, `api_url`, `releases_url`, `target_triple`).
///
/// Honors `RIFTSHOT_UPDATE_API_URL` when it is `https://` without userinfo, loopback HTTP, or a `file://` fixture. Other values are ignored.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON describing the current version and manual update endpoints.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::FfiErrorCode::InternalPanic`] only on unexpected panic.
///
/// # Examples
/// ```ignore
/// let res = riftshot_update_config_json();
/// ```
#[unsafe(no_mangle)]
pub extern "C" fn riftshot_update_config_json() -> RiftShotResult {
    ffi_guard_result(|| {
        let cfg = FfiUpdateConfig {
            current_version: APP_VERSION,
            api_url: latest_release_api_url(),
            releases_url: DEFAULT_RELEASES_PAGE_URL,
            target_triple: UpdateTarget::current().triple(),
        };
        Ok(serde_json::to_vec(&cfg)?)
    })
}

/// Evaluates a GitHub Releases API JSON response against `current_version` and `platform_target`.
///
/// # Arguments
/// * `current_version` - NUL-terminated UTF-8 semantic version string (e.g. `"0.1.5"`).
/// * `platform_target` - NUL-terminated UTF-8 target identifier (e.g. `"aarch64-apple-darwin"`).
/// * `github_release_json` - NUL-terminated UTF-8 JSON body from GitHub's `/releases/latest` endpoint.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON for [`crate::update::UpdateCheckResult`] on success.
///
/// # Safety
/// * All three pointers must be valid NUL-terminated UTF-8 C strings when non-null.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::FfiErrorCode::NullPointer`], [`crate::error::FfiErrorCode::InvalidJson`],
///   or [`crate::error::FfiErrorCode::InvalidArgument`] on malformed input or draft releases.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_update_evaluate_release_json(ver, target, body) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_update_evaluate_release_json(
    current_version: *const c_char,
    platform_target: *const c_char,
    github_release_json: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let cur = unsafe { read_c_str(current_version, "current_version") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let plat = unsafe { read_c_str(platform_target, "platform_target") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let body = unsafe { read_c_str(github_release_json, "github_release_json") }?;

        let target = UpdateTarget::from_target_str(plat);
        let evaluated = evaluate_github_release_json(cur, target, body)?;
        Ok(serde_json::to_vec(&evaluated)?)
    })
}

/// Verifies downloaded release archive bytes against a `SHA256SUMS.txt` manifest using pure-Rust SHA-256.
///
/// # Arguments
/// * `data_ptr` - Pointer to downloaded archive bytes.
/// * `data_len` - Number of bytes at `data_ptr`.
/// * `manifest_text` - NUL-terminated UTF-8 contents of `SHA256SUMS.txt`.
/// * `asset_name` - NUL-terminated UTF-8 archive filename to verify.
///
/// # Returns
/// * [`RiftShotResult`] - UTF-8 JSON `{"sha256": "<64-hex>", "verified": true}` on success.
///
/// # Safety
/// * `data_ptr` must be valid for `data_len` readable bytes.
/// * `manifest_text` and `asset_name` must be valid NUL-terminated UTF-8 C strings.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::FfiErrorCode::InvalidArgument`] if the asset entry is missing or the digest mismatches.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_update_verify_sha256(bytes.as_ptr(), bytes.len(), manifest, name) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_update_verify_sha256(
    data_ptr: *const u8,
    data_len: usize,
    manifest_text: *const c_char,
    asset_name: *const c_char,
) -> RiftShotResult {
    ffi_guard_result(|| {
        // SAFETY: Caller guarantees `data_ptr` is valid for `data_len` bytes.
        let data = unsafe { read_bytes(data_ptr, data_len, "data_ptr") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let manifest = unsafe { read_c_str(manifest_text, "manifest_text") }?;
        // SAFETY: Caller guarantees valid NUL-terminated C strings.
        let name = unsafe { read_c_str(asset_name, "asset_name") }?;

        let digest = verify_asset_sha256(manifest, name, data)?;
        Ok(serde_json::to_vec(&FfiSha256Verified {
            sha256: digest,
            verified: true,
        })?)
    })
}
