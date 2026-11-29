//! Native Windows `WinHTTP` manual update client, archive extraction, and atomic `.exe` replacement.

use std::ffi::c_void;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr;

use anyhow::{Context, Result, anyhow};
use riftshot_core::settings::APP_VERSION;
use riftshot_core::update::{
    UpdateCheckResult, UpdateTarget, evaluate_github_release_json, latest_release_api_url,
    verify_asset_sha256,
};
use windows_sys::Win32::Networking::WinHttp::{
    WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY, WINHTTP_ADDREQ_FLAG_ADD, WINHTTP_ADDREQ_FLAG_REPLACE,
    WINHTTP_FLAG_SECURE, WINHTTP_QUERY_CONTENT_LENGTH, WINHTTP_QUERY_FLAG_NUMBER,
    WINHTTP_QUERY_STATUS_CODE, WinHttpAddRequestHeaders, WinHttpCloseHandle, WinHttpConnect,
    WinHttpOpen, WinHttpOpenRequest, WinHttpQueryDataAvailable, WinHttpQueryHeaders,
    WinHttpReadData, WinHttpReceiveResponse, WinHttpSendRequest,
};

use super::{UpdateWorkerEvent, build_windows_swap_script, parse_http_url};
use crate::screen::to_wide_null;

/// Win32 process creation flag preventing console windows from flashing during extraction or swap.
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Maximum allowed download payload (`128 MiB`) to prevent runaway responses.
const MAX_DOWNLOAD_BYTES: usize = 128 * 1024 * 1024;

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
/// let body = winhttp_get_bytes("https://api.github.com/repos/cyhfvg/RiftShot/releases/latest", "RiftShot/0.1.5", Some("application/vnd.github+json"), |_, _| {})?;
/// ```
pub fn winhttp_get_bytes<F>(
    url: &str,
    user_agent: &str,
    accept: Option<&str>,
    mut on_progress: F,
) -> Result<Vec<u8>>
where
    F: FnMut(u64, u64),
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
        return Err(anyhow!("WinHttpOpen failed"));
    }

    let host_w = to_wide_null(&parsed.host);
    // SAFETY: `session.0` is live; `host_w` is NUL-terminated UTF-16.
    let connect =
        WinHttpHandle(unsafe { WinHttpConnect(session.0, host_w.as_ptr(), parsed.port, 0) });
    if connect.0.is_null() {
        return Err(anyhow!("WinHttpConnect failed for {}", parsed.host));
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
        return Err(anyhow!("WinHttpOpenRequest failed"));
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
        return Err(anyhow!(
            "WinHttpSendRequest failed (network unreachable or TLS error)"
        ));
    }

    // SAFETY: Receiving HTTP response headers on live `request.0`.
    if unsafe { WinHttpReceiveResponse(request.0, ptr::null_mut()) } == 0 {
        return Err(anyhow!("WinHttpReceiveResponse failed"));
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
        return Err(anyhow!("server returned HTTP {status_code}"));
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
            return Err(anyhow!("WinHttpQueryDataAvailable failed"));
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
            return Err(anyhow!("WinHttpReadData failed"));
        }
        if read_now == 0 {
            break;
        }
        if body.len().saturating_add(read_now as usize) > MAX_DOWNLOAD_BYTES {
            return Err(anyhow!("download exceeded maximum safety limit (128 MiB)"));
        }
        body.extend_from_slice(&chunk[..read_now as usize]);
        on_progress(body.len() as u64, total_bytes);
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
/// * Returns an error on network, HTTP, UTF-8, or JSON parsing failure.
///
/// # Examples
/// ```ignore
/// let res = check_for_updates_sync(None)?;
/// ```
pub fn check_for_updates_sync(api_url_override: Option<&str>) -> Result<UpdateCheckResult> {
    let url = api_url_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(latest_release_api_url, str::to_string);
    let ua = format!("RiftShot/{APP_VERSION}");
    let bytes = winhttp_get_bytes(&url, &ua, Some("application/vnd.github+json"), |_, _| {})?;
    let json = String::from_utf8(bytes).context("GitHub Releases response was not valid UTF-8")?;
    Ok(evaluate_github_release_json(
        APP_VERSION,
        UpdateTarget::WindowsX64,
        &json,
    )?)
}

/// Downloads, verifies SHA-256 against `SHA256SUMS.txt`, extracts `RiftShot.exe`, and launches
/// a detached atomic in-place replacement script for the running Windows executable.
///
/// # Arguments
/// * `update` - Evaluated [`UpdateCheckResult`] containing the matched `.zip` asset and `SHA256SUMS.txt` URL.
/// * `relaunch_gui` - When `true`, relaunches the updated `RiftShot.exe` after swapping.
/// * `on_event` - Progress callback invoked on download, verify, and install milestones.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the detached swap helper is running (caller should exit immediately).
///
/// # Errors / Exceptions
/// * Returns an error if asset/checksum is missing, SHA-256 verification fails, extraction fails,
///   or spawning the replacement script fails.
///
/// # Examples
/// ```ignore
/// download_and_install_update_sync(&res, true, |ev| { ... })?;
/// ```
pub fn download_and_install_update_sync<F>(
    update: &UpdateCheckResult,
    relaunch_gui: bool,
    mut on_event: F,
) -> Result<()>
where
    F: FnMut(UpdateWorkerEvent),
{
    let asset = update
        .asset
        .as_ref()
        .ok_or_else(|| anyhow!("no compatible Windows release archive found"))?;
    let checksums_url = update
        .checksums_url
        .as_deref()
        .ok_or_else(|| anyhow!("SHA256SUMS.txt manifest missing; refusing unverified update"))?;

    let ua = format!("RiftShot/{APP_VERSION}");
    let sum_bytes = winhttp_get_bytes(checksums_url, &ua, None, |_, _| {})
        .context("failed to download SHA256SUMS.txt")?;
    let manifest_text =
        String::from_utf8(sum_bytes).context("SHA256SUMS.txt was not valid UTF-8")?;

    let file_name = asset.name.clone();
    let expected_size = asset.size;
    on_event(UpdateWorkerEvent::DownloadProgress {
        file_name: file_name.clone(),
        written: 0,
        total: expected_size,
    });
    let archive_bytes = winhttp_get_bytes(&asset.download_url, &ua, None, |written, total| {
        on_event(UpdateWorkerEvent::DownloadProgress {
            file_name: file_name.clone(),
            written,
            total: if total > 0 { total } else { expected_size },
        });
    })
    .context("failed to download Windows release archive")?;

    on_event(UpdateWorkerEvent::Verifying);
    let _verified_hex = verify_asset_sha256(&manifest_text, &asset.name, &archive_bytes)?;

    on_event(UpdateWorkerEvent::Installing);
    let pid = std::process::id();
    let staging_dir = std::env::temp_dir().join(format!("RiftShot-Update-{pid}"));
    if staging_dir.exists() {
        let _ = std::fs::remove_dir_all(&staging_dir);
    }
    std::fs::create_dir_all(&staging_dir).context("failed to create update staging directory")?;

    let archive_path = staging_dir.join(&asset.name);
    std::fs::write(&archive_path, &archive_bytes).context("failed to save downloaded archive")?;

    let extract_dir = staging_dir.join("extracted");
    std::fs::create_dir_all(&extract_dir).context("failed to create extraction directory")?;
    extract_zip_windows(&archive_path, &extract_dir)?;

    let staged_exe = find_extracted_exe(&extract_dir)
        .ok_or_else(|| anyhow!("downloaded archive did not contain RiftShot.exe"))?;
    let target_exe = std::env::current_exe().context("failed to locate running RiftShot.exe")?;

    let script_path = std::env::temp_dir().join(format!("RiftShot-Swap-{pid}.cmd"));
    let script_content = build_windows_swap_script(
        pid,
        &staged_exe.to_string_lossy(),
        &target_exe.to_string_lossy(),
        &staging_dir.to_string_lossy(),
        relaunch_gui,
    );
    std::fs::write(&script_path, script_content).context("failed to write swap helper script")?;

    Command::new("cmd.exe")
        .args(["/C", &script_path.to_string_lossy()])
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .context("failed to spawn Windows update swap helper")?;

    Ok(())
}

/// Extracts a `.zip` archive on Windows using built-in `tar.exe` with `PowerShell Expand-Archive` fallback.
///
/// # Arguments
/// * `zip_path` - Source `.zip` file path.
/// * `dest_dir` - Destination directory.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when extraction succeeds.
///
/// # Errors / Exceptions
/// * Returns an error if both `tar.exe` and `powershell.exe` fail to extract `zip_path`.
///
/// # Examples
/// ```ignore
/// extract_zip_windows(&archive, &out_dir)?;
/// ```
fn extract_zip_windows(zip_path: &Path, dest_dir: &Path) -> Result<()> {
    let tar_ok = Command::new("tar.exe")
        .args(["-xf"])
        .arg(zip_path)
        .arg("-C")
        .arg(dest_dir)
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .is_ok_and(|s| s.success());
    if tar_ok {
        return Ok(());
    }

    let z_esc = zip_path.to_string_lossy().replace('\'', "''");
    let d_esc = dest_dir.to_string_lossy().replace('\'', "''");
    let ps_cmd = format!("Expand-Archive -LiteralPath '{z_esc}' -DestinationPath '{d_esc}' -Force");
    let status = Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &ps_cmd])
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .context("failed to invoke PowerShell Expand-Archive")?;
    if !status.success() {
        return Err(anyhow!("failed to extract update zip archive"));
    }
    Ok(())
}

/// Locates `RiftShot.exe` inside `dir` (checking root and one level of subdirectories).
///
/// # Arguments
/// * `dir` - Extracted archive directory.
///
/// # Returns
/// * `Option<PathBuf>` - Full path to extracted `RiftShot.exe`, if found.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let exe = find_extracted_exe(&extract_dir);
/// ```
fn find_extracted_exe(dir: &Path) -> Option<PathBuf> {
    let direct = dir.join("RiftShot.exe");
    if direct.is_file() {
        return Some(direct);
    }
    let entries = std::fs::read_dir(dir).ok()?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_file()
            && p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.eq_ignore_ascii_case("riftshot.exe"))
        {
            return Some(p);
        }
        if p.is_dir() {
            let nested = p.join("RiftShot.exe");
            if nested.is_file() {
                return Some(nested);
            }
        }
    }
    None
}
