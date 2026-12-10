//! Native Windows `WinHTTP` manual update client, pure-Rust ZIP extraction, and atomic `.exe` replacement.

use std::ffi::c_void;
use std::io::ErrorKind;
use std::os::windows::process::CommandExt;
use std::path::Path;
use std::process::{Command, Stdio};
use std::ptr;
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use riftshot_core::settings::APP_VERSION;
use riftshot_core::update::{
    MAX_ASSET_BYTES, MAX_JSON_BYTES, UpdateCheckResult, UpdateTarget, evaluate_github_release_json,
    is_safe_update_url, latest_release_api_url, sanitize_asset_filename, verify_asset_sha256,
};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest, WinHttpSetOption,
    WinHttpSetTimeouts,
};

use super::{
    InstalledUpdate, MAX_UPDATE_ARCHIVE_BYTES, UpdateWorkerEvent, atomic_replace_executable,
    cleanup_stale_update_backups_in_dir, extract_exe_from_zip_bytes, parse_http_url,
};
use crate::screen::to_wide_null;

/// Win32 process creation flag preventing console windows from flashing when relaunching `RiftShot.exe`.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const CLEANUP_MAX_RETRIES: usize = 30;
const CLEANUP_RETRY_INTERVAL: Duration = Duration::from_millis(150);

/// RAII wrapper automatically closing a native `WinHTTP` `HINTERNET` handle on drop.
struct WinHttpHandle(*mut c_void);

impl Drop for WinHttpHandle {
    /// Closes the underlying `WinHTTP` handle cleanly.
    ///
    /// # Arguments
    /// * `&mut self` - Handle wrapper being dropped.
    ///
    /// # Returns
    /// * `()` - Releases OS handle.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// drop(handle);
    /// ```
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` is an owned non-null `HINTERNET` handle returned by `WinHttp*`.
            unsafe {
                WinHttpCloseHandle(self.0);
            }
            self.0 = ptr::null_mut();
        }
    }
}

/// Performs a synchronous HTTPS/HTTP GET request via built-in Windows `WinHTTP` (`winhttp.dll`).
///
/// Respects Windows system proxy configuration and TLS certificate store natively with zero
/// third-party dynamic libraries.
///
/// # Arguments
/// * `url` - Target HTTPS (or local test HTTP) URL.
/// * `user_agent` - HTTP `User-Agent` header value.
/// * `accept` - Optional HTTP `Accept` header value.
/// * `on_progress` - Progress callback invoked with `(bytes_downloaded, expected_total_bytes)`.
///
/// # Returns
/// * `Result<Vec<u8>>` - Full HTTP response body bytes on `2xx` status.
///
/// # Errors / Exceptions
/// * Returns an error on URL parsing failure, network/TLS failure, non-`2xx` HTTP status, or oversized response.
///
/// # Examples
/// ```ignore
/// let body = winhttp_get_bytes("https://api.github.com/repos/cyhfvg/RiftShot/releases/latest", "RiftShot/0.1.6", Some("application/vnd.github+json"), |_, _| {})?;
/// ```
pub fn winhttp_get_bytes<F>(
    url: &str,
    user_agent: &str,
    accept: Option<&str>,
    max_bytes: usize,
    mut on_progress: F,
) -> Result<Vec<u8>>
where
    F: FnMut(u64, u64) -> bool,
{
    let parsed = parse_http_url(url)?;
    let ua_w = to_wide_null(user_agent);
    // SAFETY: Opening WinHTTP session with valid UTF-16 user-agent string and automatic proxy discovery.
    let session = WinHttpHandle(unsafe {
        WinHttpOpen(
            ua_w.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            ptr::null(),
            ptr::null(),
            0,
        )
    });
    if session.0.is_null() {
        return Err(std::io::Error::last_os_error()).context("WinHttpOpen failed");
    }
    // SAFETY: `session.0` is a live WinHTTP session. Timeouts are milliseconds.
    let timeouts_ok = unsafe { WinHttpSetTimeouts(session.0, 10_000, 10_000, 30_000, 60_000) };
    if timeouts_ok == 0 {
        return Err(std::io::Error::last_os_error()).context("WinHttpSetTimeouts failed");
    }
    let policy: u32 = 1; // WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP
    // SAFETY: `policy` outlives the call and `session.0` came from `WinHttpOpen`.
    let policy_ok = unsafe {
        WinHttpSetOption(
            session.0,
            88, // WINHTTP_OPTION_REDIRECT_POLICY
            std::ptr::addr_of!(policy).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    if policy_ok == 0 {
        return Err(std::io::Error::last_os_error())
            .context("WinHttpSetOption redirect policy failed");
    }

    let host_w = to_wide_null(&parsed.host);
    // SAFETY: `session.0` is live; `host_w` is NUL-terminated UTF-16.
    let connect =
        WinHttpHandle(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) });
    if connect.0.is_null() {
        return Err(std::io::Error::last_os_error())
            .with_context(|| format!("WinHttpConnect failed for {}", parsed.host));
    }

    let verb_w = to_wide_null("GET");
    let path_w = to_wide_null(&parsed.path_and_query);
    let flags = if parsed.is_https {
        WINHTTP_FLAG_SECURE
    } else {
        0
    };
    // SAFETY: `connect.0` is live; verb and path are valid UTF-16 strings.
    let request = WinHttpHandle(unsafe {
        WinHttpOpenRequest(
            connect.0,
            verb_w.as_ptr(),
            path_w.as_ptr(),
            ptr::null(),
            ptr::null(),
            ptr::null_mut(),
            flags,
        )
    });
    if request.0.is_null() {
        return Err(std::io::Error::last_os_error()).context("WinHttpOpenRequest failed");
    }

    if let Some(accept_val) = accept {
        let hdr = to_wide_null(&format!("Accept: {accept_val}\r\n"));
        // SAFETY: `request.0` is live and `hdr` is a valid UTF-16 header string.
        unsafe {
            WinHttpAddRequestHeaders(
                request.0,
                hdr.as_ptr(),
                u32::MAX,
                WINHTTP_ADDREQ_FLAG_ADD | WINHTTP_ADDREQ_FLAG_REPLACE,
            );
        }
    }

    // SAFETY: Sending GET request with no body on live `request.0`.
    let sent = unsafe { WinHttpSendRequest(request.0, ptr::null(), 0, ptr::null(), 0, 0, 0) };
    if sent == 0 {
        return Err(std::io::Error::last_os_error())
            .context("WinHttpSendRequest failed (network unreachable or TLS error)");
    }

    // SAFETY: Receiving HTTP response headers on live `request.0`.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        return Err(std::io::Error::last_os_error()).context("WinHttpReceiveResponse failed");
    }

    let mut status_code: u32 = 0;
    let mut status_len = std::mem::size_of::<u32>() as u32;
    // SAFETY: Querying numeric HTTP status code into stack `u32`.
    let got_status = unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            ptr::null(),
            (&mut status_code as *mut u32).cast(),
            &mut status_len,
            ptr::null_mut(),
        )
    };
    if got_status == 0 || !(200..=299).contains(&status_code) {
        return Err(anyhow!(crate::state::wtr_args(
            "update.error.http_status",
            &[("code", &status_code.to_string())],
        )));
    }

    let mut total_bytes: u64 = 0;
    let mut cl_buf = [0u16; 32];
    let mut cl_len = (cl_buf.len() * 2) as u32;
    // SAFETY: Optional `Content-Length` query into stack buffer.
    if unsafe {
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CONTENT_LENGTH,
            ptr::null(),
            cl_buf.as_mut_ptr().cast(),
            &mut cl_len,
            ptr::null_mut(),
        )
    } != 0
    {
        let units = (cl_len as usize / 2).min(cl_buf.len());
        let s = String::from_utf16_lossy(&cl_buf[..units]);
        if let Ok(parsed_len) = s.trim_matches('\0').trim().parse::<u64>() {
            total_bytes = parsed_len;
        }
    }

    let mut body = Vec::new();
    let mut chunk = vec![0u8; 32 * 1024];
    loop {
        let mut avail: u32 = 0;
        // SAFETY: Querying available bytes in WinHTTP stream.
        if unsafe { WinHttpQueryDataAvailable(request.0, &mut avail) } == 0 {
            return Err(std::io::Error::last_os_error())
                .context("WinHttpQueryDataAvailable failed");
        }
        if avail == 0 {
            break;
        }
        let to_read = (avail as usize).min(chunk.len());
        let mut read_now: u32 = 0;
        // SAFETY: Reading up to `to_read` bytes into valid `chunk` slice.
        if unsafe {
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                to_read as u32,
                &mut read_now,
            )
        } == 0
        {
            return Err(std::io::Error::last_os_error()).context("WinHttpReadData failed");
        }
        if read_now == 0 {
            break;
        }
        if body.len().saturating_add(read_now as usize) > max_bytes {
            return Err(anyhow!("download exceeded maximum safety limit"));
        }
        body.extend_from_slice(&chunk[..read_now as usize]);
        if !on_progress(body.len() as u64, total_bytes) {
            return Err(anyhow!("update cancelled"));
        }
    }

    Ok(body)
}

/// Manually queries GitHub Releases for the latest Windows release and evaluates it via `riftshot-core`.
///
/// # Arguments
/// * `api_url_override` - Optional custom API URL (defaults to [`latest_release_api_url`]).
///
/// # Returns
/// * `Result<UpdateCheckResult>` - Evaluated release comparison and matched Windows `.zip` asset.
///
/// # Errors / Exceptions
/// * Returns an error on network, HTTP, UTF-8, or JSON parsing failure, or when `api_url_override` is not `https://` or loopback HTTP.
///
/// # Examples
/// ```ignore
/// let res = check_for_updates_sync(None)?;
/// ```
pub fn check_for_updates_sync(api_url_override: Option<&str>) -> Result<UpdateCheckResult> {
    let url = if let Some(custom) = api_url_override
        .map(str::trim)
        .filter(|value| !value.is_empty())
    {
        if !is_safe_update_url(custom) {
            return Err(anyhow!(crate::state::wtr_args(
                "update.error.invalid_endpoint",
                &[("url", custom)],
            )));
        }
        custom.to_string()
    } else {
        latest_release_api_url()
    };
    let ua = format!("RiftShot/{APP_VERSION}");
    let bytes = winhttp_get_bytes(
        &url,
        &ua,
        Some("application/vnd.github+json"),
        MAX_JSON_BYTES,
        |_, _| true,
    )?;
    let json = String::from_utf8(bytes).context("GitHub Releases response was not valid UTF-8")?;
    Ok(evaluate_github_release_json(
        APP_VERSION,
        UpdateTarget::WindowsX64,
        &json,
    )?)
}

/// Downloads, verifies SHA-256 against `SHA256SUMS.txt`, extracts `RiftShot.exe` in pure Rust,
/// and atomically replaces the running Windows executable in-place with automatic rollback.
///
/// Performs zero external subprocess invocations (`tar.exe`, `powershell.exe`, `cmd.exe` are not used).
///
/// # Arguments
/// * `update` - Evaluated [`UpdateCheckResult`] containing the matched `.zip` asset and `SHA256SUMS.txt` URL.
/// * `on_event` - Progress callback invoked on download, verify, and install milestones.
///
/// # Returns
/// * `Result<InstalledUpdate>` - Installed executable path and verified SHA-256 digest once swapped on disk.
///
/// # Errors / Exceptions
/// * Returns an error if asset/checksum is missing, download fails, SHA-256 verification fails,
///   pure-Rust ZIP extraction fails, or in-place atomic replacement fails.
///
/// # Examples
/// ```ignore
/// let installed = download_and_install_update_sync(&res, |ev| { ... })?;
/// ```
pub fn download_and_install_update_sync<F, C>(
    update: &UpdateCheckResult,
    mut on_event: F,
    is_cancelled: C,
) -> Result<InstalledUpdate>
where
    F: FnMut(UpdateWorkerEvent),
    C: Fn() -> bool,
{
    if is_cancelled() {
        return Err(anyhow!("update cancelled"));
    }
    let asset = update
        .asset
        .as_ref()
        .ok_or_else(|| anyhow!(crate::state::wtr("update.error.missing_asset")))?;
    let checksums_url = update
        .checksums_url
        .as_deref()
        .ok_or_else(|| anyhow!(crate::state::wtr("update.error.missing_checksums")))?;
    if !is_safe_update_url(&asset.download_url) || !is_safe_update_url(checksums_url) {
        return Err(anyhow!(crate::state::wtr_args(
            "update.error.invalid_endpoint",
            &[(
                "url",
                if !is_safe_update_url(&asset.download_url) {
                    asset.download_url.as_str()
                } else {
                    checksums_url
                },
            )],
        )));
    }

    let ua = format!("RiftShot/{APP_VERSION}");
    let sum_bytes = winhttp_get_bytes(checksums_url, &ua, None, MAX_JSON_BYTES, |_, _| {
        !is_cancelled()
    })
    .context("failed to download SHA256SUMS.txt")?;
    let manifest_text =
        String::from_utf8(sum_bytes).context("SHA256SUMS.txt was not valid UTF-8")?;

    if is_cancelled() {
        return Err(anyhow!("update cancelled"));
    }
    let file_name = sanitize_asset_filename(&asset.name)
        .map_err(|err| anyhow!("{err}"))?
        .to_string();
    let expected_size = asset.size;
    on_event(UpdateWorkerEvent::DownloadProgress {
        file_name: file_name.clone(),
        written: 0,
        total: expected_size,
    });
    let archive_bytes = winhttp_get_bytes(
        &asset.download_url,
        &ua,
        None,
        usize::try_from(MAX_ASSET_BYTES).unwrap_or(usize::MAX),
        |written, total| {
            if is_cancelled() {
                return false;
            }
            on_event(UpdateWorkerEvent::DownloadProgress {
                file_name: file_name.clone(),
                written,
                total: if total > 0 { total } else { expected_size },
            });
            true
        },
    )
    .context("failed to download Windows release archive")?;

    if is_cancelled() {
        return Err(anyhow!("update cancelled"));
    }
    on_event(UpdateWorkerEvent::Verifying);
    let verified_hex = verify_asset_sha256(&manifest_text, &asset.name, &archive_bytes)?;

    if is_cancelled() {
        return Err(anyhow!("update cancelled"));
    }
    on_event(UpdateWorkerEvent::Installing);
    let new_exe_bytes = extract_exe_from_zip_bytes(&archive_bytes, MAX_UPDATE_ARCHIVE_BYTES as u64)
        .map_err(|err| {
            anyhow!(crate::state::wtr_args(
                "update.error.extract",
                &[("detail", &err.to_string())],
            ))
        })?;
    let target_exe = std::env::current_exe().context("failed to locate running RiftShot.exe")?;
    let _backup_exe = atomic_replace_executable(&target_exe, &new_exe_bytes, std::process::id())
        .map_err(|err| {
            anyhow!(crate::state::wtr_args(
                "update.error.install",
                &[("detail", &err.to_string())],
            ))
        })?;
    Ok(InstalledUpdate {
        target_exe,
        sha256: verified_hex,
    })
}

/// Spawns the newly installed `RiftShot.exe` in GUI mode without flashing a console window.
///
/// Must be called after the exiting tray instance has released its global hotkeys and tray icon.
///
/// # Arguments
/// * `exe_path` - Path to the updated `RiftShot.exe`.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the updated process has been launched.
///
/// # Errors / Exceptions
/// * Returns an error if `CreateProcess` fails to launch `exe_path`.
///
/// # Examples
/// ```ignore
/// spawn_relaunched_gui(&target_exe)?;
/// ```
pub fn spawn_relaunched_gui(exe_path: &Path) -> Result<()> {
    let mut cmd = Command::new(exe_path);
    if let Some(parent) = exe_path.parent() {
        cmd.current_dir(parent);
    }
    cmd.creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .with_context(|| format!("failed to relaunch updated '{}'", exe_path.display()))?;
    Ok(())
}

/// Performs a single non-blocking cleanup pass removing stale `.update-backup.*` files beside the running `.exe`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Removes any unlocked backup files created by earlier in-place updates.
///
/// # Errors / Exceptions
/// * None. Files still held by an exiting process are left for subsequent launches.
///
/// # Examples
/// ```ignore
/// cleanup_stale_update_backups_once();
/// ```
pub fn cleanup_stale_update_backups_once() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let (Some(parent), Some(exe_name)) = (exe.parent(), exe.file_name().and_then(|n| n.to_str()))
    else {
        return;
    };
    let _ = cleanup_stale_update_backups_in_dir(parent, exe_name, Some(std::process::id()));
}

/// Sweeps stale `.update-backup.*` files beside the running `.exe`, retrying briefly in the background
/// if a freshly replaced process is still releasing its mapped executable image.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Spawns a short-lived cleanup thread only when locked backup files remain.
///
/// # Errors / Exceptions
/// * None. Failures are ignored cleanly so GUI startup is never blocked.
///
/// # Examples
/// ```ignore
/// spawn_stale_update_backup_cleanup();
/// ```
pub fn spawn_stale_update_backup_cleanup() {
    let Ok(exe) = std::env::current_exe() else {
        return;
    };
    let (Some(parent), Some(exe_name)) = (exe.parent(), exe.file_name().and_then(|n| n.to_str()))
    else {
        return;
    };
    let mut remaining =
        cleanup_stale_update_backups_in_dir(parent, exe_name, Some(std::process::id()));
    if remaining.is_empty() {
        return;
    }

    std::thread::spawn(move || {
        for _ in 0..CLEANUP_MAX_RETRIES {
            std::thread::sleep(CLEANUP_RETRY_INTERVAL);
            remaining.retain(|path| {
                matches!(
                    std::fs::remove_file(path),
                    Err(err) if err.kind() != ErrorKind::NotFound
                )
            });
            if remaining.is_empty() {
                break;
            }
        }
    });
}
