//! Headless manual software update CLI (`RiftShot update [--check | --apply] [--api-url <URL>]`).
//!
//! Performs strictly manual release checks against GitHub Releases (never automatically), verifies
//! pure-Rust FIPS 180-4 SHA-256 digests against `SHA256SUMS.txt`, and executes platform-native
//! atomic in-place upgrades (preserving macOS TCC Screen Recording permissions via stable code
//! signing and atomic `.app` bundle replacement).

use anyhow::{Context, Result, anyhow};
use riftshot_core::settings::APP_VERSION;
use riftshot_core::update::{
    MAX_JSON_BYTES, UpdateCheckResult, UpdateTarget, evaluate_github_release_json,
    is_safe_update_url, latest_release_api_url, parse_file_url_path,
};
#[cfg(any(target_os = "macos", windows))]
use serde::Serialize;

/// JSON summary printed by `RiftShot update --apply` once an upgrade has been installed or staged.
#[cfg(any(target_os = "macos", windows))]
#[derive(Debug, Serialize)]
struct AppliedUpdateOutput {
    applied: bool,
    previous_version: String,
    installed_version: String,
    target_path: String,
    asset_name: String,
    sha256: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,
}

/// Resolves the [`UpdateTarget`] corresponding to the compiled host operating system and architecture.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`UpdateTarget`] - Platform archive selector for the active build target.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let target = current_update_target();
/// ```
#[must_use]
fn current_update_target() -> UpdateTarget {
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    {
        UpdateTarget::MacOsArm64
    }
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    {
        UpdateTarget::WindowsX64
    }
    #[cfg(not(any(
        all(target_os = "macos", target_arch = "aarch64"),
        all(target_os = "windows", target_arch = "x86_64")
    )))]
    {
        UpdateTarget::Other
    }
}

/// Executes a manual update check (`--check`, default) or manual verified install (`--apply`).
///
/// # Arguments
/// * `apply` - When `false`, prints the evaluated [`UpdateCheckResult`] JSON without downloading.
///   When `true`, downloads, SHA-256 verifies, and applies the update in-place if a newer release exists.
/// * `api_url` - Optional custom GitHub Releases API URL (or local `file://` JSON manifest for offline tests).
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the check or update completes cleanly.
///
/// # Errors / Exceptions
/// * Returns an error on invalid URLs, network errors, checksum mismatch, code-signing failure, or I/O errors.
///
/// # Examples
/// ```text
/// RiftShot update --check
/// RiftShot update --apply
/// ```
pub fn run_update_cli(apply: bool, api_url: Option<&str>) -> Result<()> {
    let endpoint = api_url
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(latest_release_api_url, str::to_string);

    let release_bytes = fetch_release_json_bytes(&endpoint)?;
    let release_json =
        String::from_utf8(release_bytes).context("GitHub Releases payload was not valid UTF-8")?;
    let result = evaluate_github_release_json(APP_VERSION, current_update_target(), &release_json)
        .context("failed to evaluate GitHub Releases metadata")?;

    if !apply || !result.has_update {
        println!(
            "{}",
            serde_json::to_string_pretty(&result).context("failed to serialize update result")?
        );
        return Ok(());
    }

    apply_platform_update(&result)
}

/// Fetches the raw release JSON bytes from an HTTPS/local HTTP endpoint or explicit `file://` path.
///
/// # Arguments
/// * `endpoint` - Resolved GitHub Releases API URL or local `file://` path.
///
/// # Returns
/// * `Result<Vec<u8>>` - Raw JSON bytes.
///
/// # Errors / Exceptions
/// * Returns an error if the URL scheme is disallowed or fetching/reading fails.
///
/// # Examples
/// ```ignore
/// let bytes = fetch_release_json_bytes("https://api.github.com/repos/cyhfvg/RiftShot/releases/latest")?;
/// ```
fn fetch_release_json_bytes(endpoint: &str) -> Result<Vec<u8>> {
    if endpoint.starts_with("file://") {
        let path = parse_file_url_path(endpoint)
            .ok_or_else(|| anyhow!("invalid file URL '{endpoint}'"))?;
        let bytes = std::fs::read(&path)
            .with_context(|| format!("failed to read local release JSON '{}'", path.display()))?;
        if bytes.len() > MAX_JSON_BYTES {
            return Err(anyhow!("release JSON exceeds 2 MiB"));
        }
        return Ok(bytes);
    }
    if !is_safe_update_url(endpoint) {
        return Err(anyhow!(
            "refusing unsafe update URL '{endpoint}' (requires https://, http://127.0.0.1, http://localhost, or file://)"
        ));
    }
    fetch_remote_bytes(
        endpoint,
        Some("application/vnd.github+json"),
        MAX_JSON_BYTES,
    )
}

/// Downloads bytes from a validated remote HTTPS/local HTTP URL using the OS-native HTTP stack.
///
/// Uses `WinHTTP` on Windows and built-in `/usr/bin/curl` on macOS/Unix (zero third-party dynamic libraries).
///
/// # Arguments
/// * `url` - Validated remote URL.
/// * `accept` - Optional HTTP `Accept` header value.
///
/// # Returns
/// * `Result<Vec<u8>>` - Response body bytes.
///
/// # Errors / Exceptions
/// * Returns an error if the URL is rejected or the OS HTTP request fails.
///
/// # Examples
/// ```ignore
/// let body = fetch_remote_bytes("https://api.github.com/repos/cyhfvg/RiftShot/releases/latest", Some("application/vnd.github+json"))?;
/// ```
fn fetch_remote_bytes(url: &str, accept: Option<&str>, max_bytes: usize) -> Result<Vec<u8>> {
    if !is_safe_update_url(url) {
        return Err(anyhow!("refusing unsafe download URL '{url}'"));
    }

    #[cfg(windows)]
    {
        let ua = format!("RiftShot/{APP_VERSION}");
        let bytes = riftshot_win_shell::update::win32::winhttp_get_bytes(
            url,
            &ua,
            accept,
            max_bytes,
            |_, _| true,
        )?;
        if bytes.len() > max_bytes {
            return Err(anyhow!("download exceeded {max_bytes} bytes"));
        }
        Ok(bytes)
    }

    #[cfg(not(windows))]
    {
        let https = url.starts_with("https://");
        let proto = if https { "=https" } else { "=http" };
        let max_size = max_bytes.to_string();
        let user_agent = format!("RiftShot/{APP_VERSION}");
        let mut cmd = std::process::Command::new("/usr/bin/curl");
        cmd.args([
            "-fsSL",
            "--proto",
            proto,
            "--proto-redir",
            proto,
            "--max-redirs",
            "5",
            "--connect-timeout",
            "10",
            "--max-time",
            "120",
            "--max-filesize",
            max_size.as_str(),
            "--user-agent",
            user_agent.as_str(),
        ]);
        if let Some(accept_hdr) = accept {
            cmd.args(["-H", &format!("Accept: {accept_hdr}")]);
        }
        cmd.arg(url);
        let out = cmd
            .output()
            .with_context(|| format!("failed to invoke /usr/bin/curl for '{url}'"))?;
        if !out.status.success() {
            let stderr = String::from_utf8_lossy(&out.stderr);
            return Err(anyhow!(
                "curl request failed for '{url}': {}",
                stderr.trim()
            ));
        }
        if out.stdout.len() > max_bytes {
            return Err(anyhow!("download exceeded {max_bytes} bytes"));
        }
        Ok(out.stdout)
    }
}

/// Dispatches verified in-place installation to the current operating system implementation.
///
/// # Arguments
/// * `result` - Evaluated [`UpdateCheckResult`] with `has_update == true`.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the upgrade is installed (macOS) or staged for exit swap (Windows).
///
/// # Errors / Exceptions
/// * Returns an error on missing release assets, SHA-256 mismatch, signing failure, or swap errors.
///
/// # Examples
/// ```ignore
/// apply_platform_update(&check_result)?;
/// ```
fn apply_platform_update(result: &UpdateCheckResult) -> Result<()> {
    #[cfg(target_os = "macos")]
    {
        macos::apply_macos_update(result)
    }

    #[cfg(windows)]
    {
        let asset = result
            .asset
            .as_ref()
            .ok_or_else(|| anyhow!("no compatible Windows asset in release {}", result.tag_name))?;
        let installed = riftshot_win_shell::update::win32::download_and_install_update_sync(
            result,
            |_| {},
            || false,
        )?;
        let summary = AppliedUpdateOutput {
            applied: true,
            previous_version: result.current_version.clone(),
            installed_version: result.latest_version.clone(),
            target_path: installed.target_exe.display().to_string(),
            asset_name: asset.name.clone(),
            sha256: installed.sha256,
            note: Some(
                "In-place Windows executable update complete (pure-Rust ZIP extraction & atomic swap)."
                    .to_string(),
            ),
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&summary)
                .context("failed to serialize Windows update summary")?
        );
        Ok(())
    }

    #[cfg(not(any(target_os = "macos", windows)))]
    {
        Err(anyhow!(
            "automatic CLI in-place upgrade is not implemented for this platform; download {} manually from {}",
            result.tag_name,
            result.html_url
        ))
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::path::{Path, PathBuf};
    use std::process::Command;

    use anyhow::{Context, Result, anyhow};
    use riftshot_core::update::{
        MAX_ASSET_BYTES, MAX_JSON_BYTES, UpdateCheckResult, is_safe_update_url,
        sanitize_asset_filename, verify_asset_sha256,
    };

    use super::{AppliedUpdateOutput, fetch_remote_bytes};

    const BUNDLE_IDENTIFIER: &str = "dev.csan.riftshot";
    const STABLE_ADHOC_DR: &str = "designated => identifier \"dev.csan.riftshot\"";

    /// Downloads, SHA-256 verifies, stabilizes macOS code signing, and atomically swaps `RiftShot.app`
    /// (or the bare `RiftShot` binary) in-place to preserve TCC Screen Recording permissions.
    ///
    /// # Arguments
    /// * `result` - Evaluated update result containing macOS `.tar.gz` asset and `SHA256SUMS.txt`.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` once the bundle/binary is verified and atomically swapped in-place.
    ///
    /// # Errors / Exceptions
    /// * Returns an error on download, SHA-256 mismatch, extraction, `codesign`, or swap failure.
    ///
    /// # Examples
    /// ```ignore
    /// apply_macos_update(&check_result)?;
    /// ```
    pub(super) fn apply_macos_update(result: &UpdateCheckResult) -> Result<()> {
        let asset = result
            .asset
            .as_ref()
            .ok_or_else(|| anyhow!("no compatible macOS asset found in {}", result.tag_name))?;
        let checksums_url = result.checksums_url.as_deref().ok_or_else(|| {
            anyhow!("SHA256SUMS.txt manifest missing; refusing unverified update")
        })?;

        if !is_safe_update_url(&asset.download_url) || !is_safe_update_url(checksums_url) {
            return Err(anyhow!("refusing unsafe update download URL"));
        }
        let safe_name = sanitize_asset_filename(&asset.name).map_err(|err| anyhow!("{err}"))?;
        let manifest_bytes = fetch_remote_bytes(checksums_url, None, MAX_JSON_BYTES)
            .context("failed to download SHA256SUMS.txt")?;
        let manifest_text =
            String::from_utf8(manifest_bytes).context("SHA256SUMS.txt was not valid UTF-8")?;
        let archive_bytes = fetch_remote_bytes(
            &asset.download_url,
            None,
            usize::try_from(MAX_ASSET_BYTES).unwrap_or(usize::MAX),
        )
        .context("failed to download macOS release archive")?;
        let verified_sha = verify_asset_sha256(&manifest_text, safe_name, &archive_bytes)
            .context("SHA-256 verification failed")?;

        let pid = std::process::id();
        let staging = tempfile::Builder::new()
            .prefix("riftshot-update-")
            .tempdir()
            .context("failed to create staging directory")?;
        let target_path = stage_sign_and_swap(staging.path(), safe_name, &archive_bytes, pid)?;

        let summary = AppliedUpdateOutput {
            applied: true,
            previous_version: result.current_version.clone(),
            installed_version: result.latest_version.clone(),
            target_path: target_path.display().to_string(),
            asset_name: asset.name.clone(),
            sha256: verified_sha,
            note: Some(
                "In-place macOS bundle update complete with stable TCC Designated Requirement."
                    .to_string(),
            ),
        };
        println!(
            "{}",
            serde_json::to_string_pretty(&summary)
                .context("failed to serialize macOS update summary")?
        );
        Ok(())
    }

    /// Extracts, strips quarantine, stabilizes macOS code signing, verifies, and atomically swaps the install.
    ///
    /// # Arguments
    /// * `staging_dir` - Temporary working directory owned by this update run.
    /// * `asset_name` - Downloaded `.tar.gz` filename.
    /// * `archive_bytes` - SHA-256 verified archive bytes.
    /// * `pid` - Current process ID used to isolate backup paths.
    ///
    /// # Returns
    /// * `Result<PathBuf>` - Installed target `.app` bundle or binary path after atomic replacement.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if extraction, code signing verification, or filesystem replacement fails.
    ///
    /// # Examples
    /// ```ignore
    /// let target = stage_sign_and_swap(&stage, "RiftShot-macos-arm64.tar.gz", &bytes, 1234)?;
    /// ```
    fn stage_sign_and_swap(
        staging_dir: &Path,
        asset_name: &str,
        archive_bytes: &[u8],
        pid: u32,
    ) -> Result<PathBuf> {
        let archive_path = staging_dir.join(asset_name);
        std::fs::write(&archive_path, archive_bytes).context("failed to save archive")?;

        let extract_dir = staging_dir.join("extracted");
        std::fs::create_dir_all(&extract_dir).context("failed to create extract dir")?;
        let tar_status = Command::new("/usr/bin/tar")
            .args(["-xzf"])
            .arg(&archive_path)
            .arg("-C")
            .arg(&extract_dir)
            .status()
            .context("failed to invoke /usr/bin/tar")?;
        if !tar_status.success() {
            return Err(anyhow!("failed to extract macOS archive '{asset_name}'"));
        }

        let (target_path, is_bundle) = detect_macos_install_target()?;
        let staged_payload = locate_staged_payload(&extract_dir, is_bundle)?;

        // Strip macOS quarantine attribute so Gatekeeper does not re-prompt on the updated bundle.
        let _ = Command::new("/usr/bin/xattr")
            .args(["-dr", "com.apple.quarantine"])
            .arg(&staged_payload)
            .status();

        stabilize_macos_signature(&staged_payload, &target_path)?;
        atomic_swap_with_rollback(&staged_payload, &target_path, pid)?;
        Ok(target_path)
    }

    /// Resolves whether the running CLI executable lives inside a `.app` bundle or as a standalone binary.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Result<(PathBuf, bool)>` - `(install_target_path, is_app_bundle)`.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if `std::env::current_exe` fails.
    ///
    /// # Examples
    /// ```ignore
    /// let (target, is_bundle) = detect_macos_install_target()?;
    /// ```
    fn detect_macos_install_target() -> Result<(PathBuf, bool)> {
        let exe =
            std::env::current_exe().context("failed to locate running RiftShot executable")?;
        for ancestor in exe.ancestors() {
            if ancestor
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| e.eq_ignore_ascii_case("app"))
            {
                return Ok((ancestor.to_path_buf(), true));
            }
        }
        Ok((exe, false))
    }

    /// Locates the staged `RiftShot.app` bundle or bare `RiftShot` binary inside `extract_dir`.
    ///
    /// # Arguments
    /// * `extract_dir` - Root directory where the `.tar.gz` archive was unpacked.
    /// * `want_bundle` - `true` to locate `RiftShot.app`, `false` to locate the bare Mach-O binary.
    ///
    /// # Returns
    /// * `Result<PathBuf>` - Staged bundle or executable path.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if the expected payload is missing from the archive.
    ///
    /// # Examples
    /// ```ignore
    /// let payload = locate_staged_payload(&extract_dir, true)?;
    /// ```
    fn locate_staged_payload(extract_dir: &Path, want_bundle: bool) -> Result<PathBuf> {
        let direct_app = extract_dir.join("RiftShot.app");
        let app_path = if direct_app.is_dir() {
            Some(direct_app)
        } else {
            std::fs::read_dir(extract_dir).ok().and_then(|rd| {
                rd.flatten()
                    .map(|e| e.path())
                    .find(|p| p.is_dir() && p.extension().is_some_and(|ext| ext == "app"))
            })
        };

        if want_bundle {
            return app_path
                .ok_or_else(|| anyhow!("downloaded macOS archive did not contain RiftShot.app"));
        }

        if let Some(app) = app_path {
            let inner = app.join("Contents/MacOS/RiftShot");
            if inner.is_file() {
                return Ok(inner);
            }
        }
        let bare = extract_dir.join("RiftShot");
        if bare.is_file() {
            return Ok(bare);
        }
        Err(anyhow!(
            "downloaded macOS archive did not contain RiftShot binary"
        ))
    }

    /// Ensures the staged macOS payload has a stable TCC-compatible Designated Requirement and passes strict verification.
    ///
    /// Preserves official Apple Developer ID signatures untouched, re-uses any existing local Keychain
    /// signing authority if present on the installed bundle, or signs ad-hoc with an explicit
    /// `designated => identifier "dev.csan.riftshot"` requirement instead of volatile `cdhash`.
    ///
    /// # Arguments
    /// * `staged_payload` - Newly extracted `RiftShot.app` or Mach-O binary.
    /// * `current_target` - Existing installed `RiftShot.app` or binary to inspect for a local Keychain authority.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` after `codesign --verify --deep --strict` succeeds.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if re-signing or strict code signature verification fails.
    ///
    /// # Examples
    /// ```ignore
    /// stabilize_macos_signature(&staged, &installed)?;
    /// ```
    fn stabilize_macos_signature(staged_payload: &Path, current_target: &Path) -> Result<()> {
        let staged_info = codesign_display_info(staged_payload);
        let has_developer_id = staged_info
            .as_deref()
            .is_some_and(|s| s.contains("Authority=Developer ID Application:"));

        if !has_developer_id {
            let local_authority = codesign_display_info(current_target)
                .and_then(|info| parse_first_authority(&info))
                .filter(|auth| !auth.starts_with("Developer ID Application:"));

            let mut signed_local = false;
            if let Some(authority) = local_authority {
                signed_local = Command::new("/usr/bin/codesign")
                    .args([
                        "--force",
                        "--deep",
                        "--sign",
                        &authority,
                        "--identifier",
                        BUNDLE_IDENTIFIER,
                    ])
                    .arg(staged_payload)
                    .status()
                    .is_ok_and(|s| s.success());
            }

            if !signed_local {
                let status = Command::new("/usr/bin/codesign")
                    .args([
                        "--force",
                        "--deep",
                        "--sign",
                        "-",
                        "--identifier",
                        BUNDLE_IDENTIFIER,
                        &format!("-r={STABLE_ADHOC_DR}"),
                    ])
                    .arg(staged_payload)
                    .status()
                    .context("failed to invoke /usr/bin/codesign")?;
                if !status.success() {
                    return Err(anyhow!(
                        "failed to apply stable macOS Designated Requirement signature"
                    ));
                }
            }
        }

        let verify = Command::new("/usr/bin/codesign")
            .args(["--verify", "--deep", "--strict"])
            .arg(staged_payload)
            .status()
            .context("failed to invoke codesign --verify")?;
        if !verify.success() {
            return Err(anyhow!(
                "staged macOS update failed strict codesign verification"
            ));
        }
        Ok(())
    }

    /// Reads `codesign -dv --verbose=4` stderr output for `path`.
    ///
    /// # Arguments
    /// * `path` - Bundle or Mach-O binary path.
    ///
    /// # Returns
    /// * `Option<String>` - Diagnostic signature output when `codesign` succeeds.
    ///
    /// # Errors / Exceptions
    /// * None. Unsigned or missing paths return `None`.
    ///
    /// # Examples
    /// ```ignore
    /// let info = codesign_display_info(Path::new("/Applications/RiftShot.app"));
    /// ```
    fn codesign_display_info(path: &Path) -> Option<String> {
        let out = Command::new("/usr/bin/codesign")
            .args(["-dv", "--verbose=4"])
            .arg(path)
            .output()
            .ok()?;
        out.status
            .success()
            .then(|| String::from_utf8_lossy(&out.stderr).into_owned())
    }

    /// Extracts the first `Authority=` line value from `codesign -dv --verbose=4` output.
    ///
    /// # Arguments
    /// * `info` - Stderr text from `codesign -dv --verbose=4`.
    ///
    /// # Returns
    /// * `Option<String>` - Authority common name if signed with a Keychain certificate.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let auth = parse_first_authority("Authority=My Local Cert\n");
    /// ```
    fn parse_first_authority(info: &str) -> Option<String> {
        info.lines()
            .find_map(|line| line.strip_prefix("Authority="))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(str::to_string)
    }

    /// Replaces `target_path` in-place with `staged_payload` using a sibling backup and automatic rollback on failure.
    ///
    /// # Arguments
    /// * `staged_payload` - Verified new bundle or binary.
    /// * `target_path` - Currently installed destination path.
    /// * `pid` - Current process ID for unique sibling backup naming.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` once replacement succeeds and backup is cleaned up.
    ///
    /// # Errors / Exceptions
    /// * Returns an error (after attempting rollback) if moving backup or new payload fails.
    ///
    /// # Examples
    /// ```ignore
    /// atomic_swap_with_rollback(&staged, &installed, 1234)?;
    /// ```
    fn atomic_swap_with_rollback(
        staged_payload: &Path,
        target_path: &Path,
        pid: u32,
    ) -> Result<()> {
        let parent = target_path
            .parent()
            .ok_or_else(|| anyhow!("cannot determine parent directory of target install"))?;
        let file_name = target_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| anyhow!("invalid target filename"))?;
        let backup_path = parent.join(format!("{file_name}.update-backup.{pid}"));
        if backup_path.exists() {
            let _ = remove_path_any(&backup_path);
        }

        move_path(target_path, &backup_path).with_context(|| {
            format!(
                "failed to back up existing install '{}' (check write permissions on '{}')",
                target_path.display(),
                parent.display()
            )
        })?;

        if let Err(err) = move_path(staged_payload, target_path) {
            let _ = move_path(&backup_path, target_path);
            return Err(err).context("failed to install verified update; rolled back cleanly");
        }

        let _ = remove_path_any(&backup_path);
        Ok(())
    }

    /// Moves a file or directory across same or different filesystems (`rename` with `/bin/mv` fallback).
    ///
    /// # Arguments
    /// * `src` - Source file or directory.
    /// * `dst` - Destination path.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` on successful move.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if both `std::fs::rename` and `/bin/mv` fail.
    ///
    /// # Examples
    /// ```ignore
    /// move_path(&src, &dst)?;
    /// ```
    fn move_path(src: &Path, dst: &Path) -> Result<()> {
        if std::fs::rename(src, dst).is_ok() {
            return Ok(());
        }
        let status = Command::new("/bin/mv")
            .arg(src)
            .arg(dst)
            .status()
            .context("failed to invoke /bin/mv")?;
        if !status.success() {
            return Err(anyhow!(
                "/bin/mv failed moving '{}' to '{}'",
                src.display(),
                dst.display()
            ));
        }
        Ok(())
    }

    /// Removes either a file or a directory recursively.
    ///
    /// # Arguments
    /// * `path` - Target file or directory.
    ///
    /// # Returns
    /// * `std::io::Result<()>` - Filesystem removal result.
    ///
    /// # Errors / Exceptions
    /// * Propagates underlying filesystem deletion errors.
    ///
    /// # Examples
    /// ```ignore
    /// remove_path_any(&backup)?;
    /// ```
    fn remove_path_any(path: &Path) -> std::io::Result<()> {
        if path.is_dir() {
            std::fs::remove_dir_all(path)
        } else {
            std::fs::remove_file(path)
        }
    }
}
