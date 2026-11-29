//! Manual-only Windows software updater (URL parsing, atomic `.exe` swap scripting, and `WinHTTP` transport).

#[cfg(windows)]
pub mod win32;

use anyhow::{Result, anyhow};
use riftshot_core::update::UpdateCheckResult;

/// Asynchronous progress and completion events emitted by manual update background tasks.
#[derive(Debug, Clone)]
pub enum UpdateWorkerEvent {
    /// Manual GitHub Releases check finished successfully.
    CheckSucceeded(Box<UpdateCheckResult>),
    /// Manual check failed with a human-readable error message.
    CheckFailed(String),
    /// Archive download progress update in bytes.
    DownloadProgress {
        /// Archive filename being downloaded.
        file_name: String,
        /// Cumulative bytes written so far.
        written: u64,
        /// Expected content length (`0` when server omits `Content-Length`).
        total: u64,
    },
    /// Archive download finished; verifying pure-Rust SHA-256 against `SHA256SUMS.txt`.
    Verifying,
    /// Checksum verified; extracting `RiftShot.exe` and staging atomic in-place swap.
    Installing,
    /// Atomic swap helper launched successfully; application should exit cleanly so replacement completes.
    ReadyToRestart,
    /// Download, checksum verification, extraction, or install failed.
    InstallFailed(String),
}

/// Decomposed HTTP/HTTPS URL components for native `WinHTTP` connections.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedHttpUrl {
    /// `true` for `https://`, `false` for `http://`.
    pub is_https: bool,
    /// Target hostname (without brackets or port).
    pub host: String,
    /// Explicit or default TCP port (`443` for HTTPS, `80` for HTTP).
    pub port: u16,
    /// Request path plus optional `?query` (always starting with `'/'`).
    pub path_and_query: String,
}

/// Parses an HTTP or HTTPS URL into [`ParsedHttpUrl`] components for `WinHTTP`.
///
/// # Arguments
/// * `raw` - Full URL string (e.g. `"https://api.github.com/repos/cyhfvg/RiftShot/releases/latest"`).
///
/// # Returns
/// * `Result<ParsedHttpUrl>` - Decomposed scheme, host, port, and path/query.
///
/// # Errors / Exceptions
/// * Returns an error if the scheme is unsupported, the host is empty, or the port is invalid.
///
/// # Examples
/// ```
/// use riftshot_win_shell::update::parse_http_url;
///
/// let parsed = parse_http_url("https://api.github.com/repos/cyhfvg/RiftShot/releases/latest").unwrap();
/// assert!(parsed.is_https);
/// assert_eq!(parsed.host, "api.github.com");
/// assert_eq!(parsed.port, 443);
/// assert_eq!(parsed.path_and_query, "/repos/cyhfvg/RiftShot/releases/latest");
/// ```
pub fn parse_http_url(raw: &str) -> Result<ParsedHttpUrl> {
    let trimmed = raw.trim();
    let (is_https, rest) = if let Some(r) = trimmed.strip_prefix("https://") {
        (true, r)
    } else if let Some(r) = trimmed.strip_prefix("http://") {
        (false, r)
    } else {
        return Err(anyhow!("unsupported update URL scheme: '{trimmed}'"));
    };

    let without_frag = rest.split('#').next().unwrap_or(rest);
    let (authority, path_and_query) = match without_frag.find('/') {
        Some(idx) => (&without_frag[..idx], without_frag[idx..].to_string()),
        None => (without_frag, "/".to_string()),
    };

    if authority.is_empty() {
        return Err(anyhow!("missing host in URL '{trimmed}'"));
    }

    let default_port = if is_https { 443 } else { 80 };
    let (host, port) = if let Some(stripped) = authority.strip_prefix('[') {
        let Some(end_bracket) = stripped.find(']') else {
            return Err(anyhow!("malformed IPv6 host in URL '{trimmed}'"));
        };
        let host_part = &stripped[..end_bracket];
        let after = &stripped[end_bracket + 1..];
        let port = if let Some(port_s) = after.strip_prefix(':') {
            port_s
                .parse::<u16>()
                .map_err(|_| anyhow!("invalid port '{port_s}' in URL '{trimmed}'"))?
        } else {
            default_port
        };
        (host_part.to_string(), port)
    } else if let Some((h, port_s)) = authority.rsplit_once(':') {
        let port = port_s
            .parse::<u16>()
            .map_err(|_| anyhow!("invalid port '{port_s}' in URL '{trimmed}'"))?;
        (h.to_string(), port)
    } else {
        (authority.to_string(), default_port)
    };

    if host.is_empty() {
        return Err(anyhow!("empty host in URL '{trimmed}'"));
    }

    Ok(ParsedHttpUrl {
        is_https,
        host,
        port,
        path_and_query,
    })
}

/// Generates a self-cleaning Windows batch script (`.cmd`) that waits for `pid` to exit,
/// atomically replaces `target_exe` with `staged_exe` (rolling back on error), and relaunches `target_exe`.
///
/// # Arguments
/// * `pid` - Running `RiftShot.exe` process ID to wait on before replacing the executable.
/// * `staged_exe` - Full path to the SHA-256 verified new `RiftShot.exe`.
/// * `target_exe` - Full path to the currently installed `RiftShot.exe`.
/// * `staging_dir` - Temporary staging directory removed after replacement completes.
/// * `relaunch_gui` - When `true`, launches the updated `RiftShot.exe` in the system tray after swapping.
///
/// # Returns
/// * `String` - CRLF-formatted Windows `.cmd` batch script contents.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::update::build_windows_swap_script;
///
/// let cmd = build_windows_swap_script(4242, r"C:\Temp\RiftShot.exe", r"C:\Tools\RiftShot.exe", r"C:\Temp\stage", true);
/// assert!(cmd.contains("move /Y"));
/// assert!(cmd.contains("4242"));
/// ```
#[must_use]
pub fn build_windows_swap_script(
    pid: u32,
    staged_exe: &str,
    target_exe: &str,
    staging_dir: &str,
    relaunch_gui: bool,
) -> String {
    let backup_exe = format!("{target_exe}.update-backup.{pid}");
    let relaunch_line = if relaunch_gui {
        format!("start \"\" \"{target_exe}\"")
    } else {
        "rem CLI update requested; skipping GUI auto-relaunch".to_string()
    };
    let lines = [
        "@echo off",
        "setlocal enableextensions",
        "set /a tries=0",
        ":wait_loop",
        &format!("tasklist /FI \"PID eq {pid}\" 2>NUL | find /I \"{pid}\" >NUL"),
        "if not errorlevel 1 (",
        "  if %tries% GEQ 60 goto do_swap",
        "  set /a tries+=1",
        "  ping -n 1 -w 250 127.0.0.1 >NUL",
        "  goto wait_loop",
        ")",
        ":do_swap",
        &format!("del /F /Q \"{backup_exe}\" >NUL 2>&1"),
        &format!("move /Y \"{target_exe}\" \"{backup_exe}\" >NUL 2>&1"),
        "if errorlevel 1 goto cleanup_fail",
        &format!("move /Y \"{staged_exe}\" \"{target_exe}\" >NUL 2>&1"),
        "if errorlevel 1 (",
        &format!("  move /Y \"{backup_exe}\" \"{target_exe}\" >NUL 2>&1"),
        "  goto cleanup_fail",
        ")",
        &format!("del /F /Q \"{backup_exe}\" >NUL 2>&1"),
        &format!("rmdir /S /Q \"{staging_dir}\" >NUL 2>&1"),
        &relaunch_line,
        "del /F /Q \"%~f0\" >NUL 2>&1",
        "exit /b 0",
        ":cleanup_fail",
        &format!("rmdir /S /Q \"{staging_dir}\" >NUL 2>&1"),
        "del /F /Q \"%~f0\" >NUL 2>&1",
        "exit /b 1",
    ];
    lines.join("\r\n")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_http_url_handles_https_custom_port_and_rejects_bad_schemes() {
        let u = parse_http_url(
            "https://github.com/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot.zip?token=1",
        )
        .expect("valid https");
        assert!(u.is_https);
        assert_eq!(u.host, "github.com");
        assert_eq!(u.port, 443);
        assert_eq!(
            u.path_and_query,
            "/cyhfvg/RiftShot/releases/download/v0.1.6/RiftShot.zip?token=1"
        );

        let local = parse_http_url("http://127.0.0.1:8080/latest.json").expect("local http");
        assert!(!local.is_https);
        assert_eq!(local.host, "127.0.0.1");
        assert_eq!(local.port, 8080);
        assert_eq!(local.path_and_query, "/latest.json");

        assert!(parse_http_url("ftp://example.com/file.zip").is_err());
        assert!(parse_http_url("https:///no-host").is_err());
    }

    #[test]
    fn windows_swap_script_includes_pid_wait_backup_rollback_and_relaunch() {
        let script = build_windows_swap_script(
            9876,
            r"C:\Temp\stage\RiftShot.exe",
            r"C:\Apps\RiftShot.exe",
            r"C:\Temp\stage",
            true,
        );
        assert!(script.contains("PID eq 9876"));
        assert!(script.contains("RiftShot.exe.update-backup.9876"));
        assert!(script.contains("start \"\" \"C:\\Apps\\RiftShot.exe\""));
    }
}
