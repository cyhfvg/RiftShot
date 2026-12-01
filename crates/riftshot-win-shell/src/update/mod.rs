//! Manual-only Windows software updater (URL parsing, pure-Rust ZIP extraction, atomic `.exe` replacement, and `WinHTTP` transport).

#[cfg(windows)]
pub mod win32;

use std::ffi::OsString;
use std::fs::File;
use std::io::{Cursor, ErrorKind, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use riftshot_core::update::UpdateCheckResult;
use zip::ZipArchive;

/// Maximum allowed release archive or extracted executable payload (`128 MiB`).
pub const MAX_UPDATE_ARCHIVE_BYTES: usize = 128 * 1024 * 1024;

const UPDATE_BACKUP_INFIX: &str = ".update-backup.";
const UPDATE_STAGED_INFIX: &str = ".update-new.";
const RENAME_MAX_ATTEMPTS: usize = 10;
const RENAME_RETRY_DELAY: Duration = Duration::from_millis(100);

/// Completed in-place Windows update metadata returned after SHA-256 verification and atomic swap.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InstalledUpdate {
    /// Installed executable path now holding the verified new `RiftShot.exe`.
    pub target_exe: PathBuf,
    /// Verified lowercase hexadecimal SHA-256 digest of the release archive.
    pub sha256: String,
}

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
    /// Checksum verified; extracting `RiftShot.exe` in pure Rust and performing atomic in-place swap.
    Installing,
    /// Atomic executable replacement succeeded; tray shell should exit cleanly and relaunch the path.
    ReadyToRestart(PathBuf),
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

/// Classifies a ZIP entry name as a root-level (`Some(0)`) or single-subdirectory (`Some(1)`)
/// `RiftShot.exe` payload while rejecting path traversal, absolute paths, and drive prefixes.
///
/// # Arguments
/// * `entry_name` - Raw ZIP entry path string (accepting `/` or Windows `\` separators).
///
/// # Returns
/// * `Option<u8>` - `Some(0)` for root `RiftShot.exe`, `Some(1)` for `<subdir>/RiftShot.exe`, or `None`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(classify_exe_zip_entry("RiftShot.exe"), Some(0));
/// assert_eq!(classify_exe_zip_entry("RiftShot-v0.1.7\\RiftShot.exe"), Some(1));
/// assert_eq!(classify_exe_zip_entry("../RiftShot.exe"), None);
/// ```
fn classify_exe_zip_entry(entry_name: &str) -> Option<u8> {
    if entry_name.is_empty()
        || entry_name.starts_with(['/', '\\'])
        || entry_name.ends_with(['/', '\\'])
        || entry_name.contains(['\0', ':'])
    {
        return None;
    }

    let mut segments = Vec::with_capacity(2);
    for seg in entry_name.split(['/', '\\']) {
        if seg.is_empty() || seg == ".." {
            return None;
        }
        if seg == "." {
            continue;
        }
        segments.push(seg);
        if segments.len() > 2 {
            return None;
        }
    }

    match segments.as_slice() {
        [file] if file.eq_ignore_ascii_case("riftshot.exe") => Some(0),
        [_dir, file] if file.eq_ignore_ascii_case("riftshot.exe") => Some(1),
        _ => None,
    }
}

/// Extracts `RiftShot.exe` bytes directly from a PKZIP archive in memory using pure-Rust decompression.
///
/// Eliminates external `tar.exe` and `PowerShell Expand-Archive` subprocess dependencies, enforces
/// Zip Slip path safety, verifies ZIP CRC-32 checksums, and caps decompressed size at `max_exe_bytes`.
///
/// # Arguments
/// * `zip_bytes` - Full SHA-256 verified `.zip` archive bytes.
/// * `max_exe_bytes` - Maximum allowed decompressed size in bytes for `RiftShot.exe`.
///
/// # Returns
/// * `Result<Vec<u8>>` - Raw extracted `RiftShot.exe` binary bytes.
///
/// # Errors / Exceptions
/// * Returns an error if `zip_bytes` is not a valid ZIP archive, does not contain `RiftShot.exe`,
///   fails CRC-32 / deflate decompression, is empty, or exceeds `max_exe_bytes`.
///
/// # Examples
/// ```ignore
/// let exe_bytes = extract_exe_from_zip_bytes(&archive_bytes, MAX_UPDATE_ARCHIVE_BYTES as u64)?;
/// ```
pub fn extract_exe_from_zip_bytes(zip_bytes: &[u8], max_exe_bytes: u64) -> Result<Vec<u8>> {
    let mut archive = ZipArchive::new(Cursor::new(zip_bytes))
        .context("failed to open Windows update ZIP archive")?;

    let mut selected: Option<(usize, u8)> = None;
    for idx in 0..archive.len() {
        let entry = archive
            .by_index(idx)
            .with_context(|| format!("failed to inspect ZIP entry #{idx}"))?;
        if entry.is_dir() || entry.enclosed_name().is_none() {
            continue;
        }
        if let Some(depth) = classify_exe_zip_entry(entry.name()) {
            let is_better = selected.is_none_or(|(_, best_depth)| depth < best_depth);
            if is_better {
                selected = Some((idx, depth));
                if depth == 0 {
                    break;
                }
            }
        }
    }

    let Some((chosen_idx, _)) = selected else {
        return Err(anyhow!(
            "downloaded ZIP archive did not contain RiftShot.exe"
        ));
    };

    let entry = archive
        .by_index(chosen_idx)
        .context("failed to read RiftShot.exe entry from update ZIP archive")?;
    if entry.size() > max_exe_bytes {
        return Err(anyhow!(
            "extracted RiftShot.exe exceeded maximum safety limit ({max_exe_bytes} bytes)"
        ));
    }

    let initial_cap = usize::try_from(entry.size().min(max_exe_bytes))
        .unwrap_or(0)
        .min(16 * 1024 * 1024);
    let mut exe_bytes = Vec::with_capacity(initial_cap);
    let mut limited = entry.take(max_exe_bytes.saturating_add(1));
    limited
        .read_to_end(&mut exe_bytes)
        .context("failed to decompress RiftShot.exe from update ZIP archive")?;

    if exe_bytes.len() as u64 > max_exe_bytes {
        return Err(anyhow!(
            "extracted RiftShot.exe exceeded maximum safety limit ({max_exe_bytes} bytes)"
        ));
    }
    if exe_bytes.is_empty() {
        return Err(anyhow!(
            "extracted RiftShot.exe in update archive was empty"
        ));
    }

    Ok(exe_bytes)
}

/// Returns whether an I/O error reflects a transient Windows file lock (such as antivirus scanning).
///
/// # Arguments
/// * `err` - Filesystem error returned by `std::fs::rename`.
///
/// # Returns
/// * `bool` - `true` when retrying briefly may succeed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if is_transient_file_lock(&err) { std::thread::sleep(RENAME_RETRY_DELAY); }
/// ```
fn is_transient_file_lock(err: &std::io::Error) -> bool {
    err.kind() == ErrorKind::PermissionDenied || matches!(err.raw_os_error(), Some(5 | 32 | 33))
}

/// Renames `from` to `to`, retrying briefly on transient file-lock errors.
///
/// # Arguments
/// * `from` - Source file path.
/// * `to` - Destination file path.
///
/// # Returns
/// * `std::io::Result<()>` - `Ok(())` once the rename succeeds.
///
/// # Errors / Exceptions
/// * Propagates the underlying filesystem error after exhausting retries.
///
/// # Examples
/// ```ignore
/// rename_with_retry(&staged, &target)?;
/// ```
fn rename_with_retry(from: &Path, to: &Path) -> std::io::Result<()> {
    for attempt in 0..RENAME_MAX_ATTEMPTS {
        match std::fs::rename(from, to) {
            Ok(()) => return Ok(()),
            Err(err) if attempt + 1 < RENAME_MAX_ATTEMPTS && is_transient_file_lock(&err) => {
                std::thread::sleep(RENAME_RETRY_DELAY);
            }
            Err(err) => return Err(err),
        }
    }
    std::fs::rename(from, to)
}

/// Builds a sibling path by appending `suffix` directly to `target_exe`'s filename.
///
/// # Arguments
/// * `parent` - Parent directory containing `target_exe`.
/// * `exe_name` - Base filename of `target_exe`.
/// * `suffix` - Suffix appended to the filename (e.g. `".update-new.1234"`).
///
/// # Returns
/// * `PathBuf` - Sibling file path inside `parent`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let path = sibling_with_suffix(parent, OsStr::new("RiftShot.exe"), ".update-new.42");
/// ```
fn sibling_with_suffix(parent: &Path, exe_name: &std::ffi::OsStr, suffix: &str) -> PathBuf {
    let mut name = OsString::with_capacity(exe_name.len() + suffix.len());
    name.push(exe_name);
    name.push(suffix);
    parent.join(name)
}

/// Atomically replaces `target_exe` in-place using same-directory staging and automatic rollback.
///
/// On Windows, renaming a running executable within the same volume succeeds immediately without
/// invoking external shell helpers (`cmd.exe` / PowerShell); the displaced backup executable is
/// cleaned up automatically on next startup.
///
/// # Arguments
/// * `target_exe` - Full path to the currently installed `RiftShot.exe`.
/// * `new_exe_bytes` - Verified new executable bytes extracted from the release archive.
/// * `pid` - Current process ID used to isolate staging and backup filenames.
///
/// # Returns
/// * `Result<PathBuf>` - Path to the displaced backup file (`<exe>.update-backup.<pid>`).
///
/// # Errors / Exceptions
/// * Returns an error when `new_exe_bytes` is empty, the directory is not writable, or renaming fails.
/// * If the staged executable cannot replace the target, the previous executable is restored.
///   A failed restore names the backup path and does not claim the rollback succeeded.
///
/// # Examples
/// ```ignore
/// let backup = atomic_replace_executable(&target_exe, &new_bytes, std::process::id())?;
/// ```
pub fn atomic_replace_executable(
    target_exe: &Path,
    new_exe_bytes: &[u8],
    pid: u32,
) -> Result<PathBuf> {
    if new_exe_bytes.is_empty() {
        return Err(anyhow!("refusing to install empty executable payload"));
    }
    let parent = target_exe.parent().ok_or_else(|| {
        anyhow!(
            "cannot determine parent directory of '{}'",
            target_exe.display()
        )
    })?;
    let exe_name = target_exe
        .file_name()
        .ok_or_else(|| anyhow!("invalid executable path '{}'", target_exe.display()))?;

    let staged_exe = sibling_with_suffix(parent, exe_name, &format!("{UPDATE_STAGED_INFIX}{pid}"));
    let backup_exe = sibling_with_suffix(parent, exe_name, &format!("{UPDATE_BACKUP_INFIX}{pid}"));

    let _ = std::fs::remove_file(&staged_exe);
    let _ = std::fs::remove_file(&backup_exe);

    let write_res = (|| -> std::io::Result<()> {
        let mut file = File::create(&staged_exe)?;
        file.write_all(new_exe_bytes)?;
        file.sync_all()?;
        Ok(())
    })();
    if let Err(err) = write_res {
        let _ = std::fs::remove_file(&staged_exe);
        return Err(err).with_context(|| {
            format!(
                "failed to stage updated executable in '{}' (check directory write permissions)",
                parent.display()
            )
        });
    }

    if let Err(err) = rename_with_retry(target_exe, &backup_exe) {
        let _ = std::fs::remove_file(&staged_exe);
        return Err(err).with_context(|| {
            format!(
                "failed to move current executable '{}' aside for update",
                target_exe.display()
            )
        });
    }

    if let Err(err) = rename_with_retry(&staged_exe, target_exe) {
        return Err(install_failure_after_backup(
            &backup_exe,
            target_exe,
            &staged_exe,
            err,
        ));
    }

    Ok(backup_exe)
}

/// Restores `backup_exe` after the staged executable failed to take the target name.
///
/// # Arguments
/// * `backup_exe` - Displaced previous executable.
/// * `target_exe` - Installed executable path that should hold the previous bytes again.
/// * `staged_exe` - Staged file to delete after the restore attempt.
/// * `install_err` - Error from renaming the staged executable onto `target_exe`.
///
/// # Returns
/// * `anyhow::Error` - Install failure. The message says the rollback succeeded only when the backup rename did.
///
/// # Errors / Exceptions
/// * Always returns an error. The returned error is the original install failure plus restore context.
///
/// # Examples
/// ```ignore
/// return Err(install_failure_after_backup(&backup, target, &staged, err));
/// ```
fn install_failure_after_backup(
    backup_exe: &Path,
    target_exe: &Path,
    staged_exe: &Path,
    install_err: std::io::Error,
) -> anyhow::Error {
    let restore_err = rename_with_retry(backup_exe, target_exe).err();
    let _ = std::fs::remove_file(staged_exe);
    let install_err = anyhow::Error::from(install_err);
    match restore_err {
        None => install_err.context("failed to install updated executable; rolled back cleanly"),
        Some(restore_err) => install_err.context(format!(
            "failed to install updated executable, and restoring '{}' from '{}' also failed: {restore_err}",
            target_exe.display(),
            backup_exe.display()
        )),
    }
}

/// Removes stale `<exe_name>.update-backup.*` and `<exe_name>.update-new.*` files from `dir`.
///
/// # Arguments
/// * `dir` - Directory containing the installed executable.
/// * `exe_name` - Installed executable filename (matched case-insensitively).
/// * `exclude_pid` - Optional active process ID whose files must not be touched.
///
/// # Returns
/// * `Vec<PathBuf>` - Matching files that could not yet be deleted (for example while an exiting
///   previous process is still releasing its image mapping).
///
/// # Errors / Exceptions
/// * None. Unreadable directories or already-deleted files are ignored gracefully.
///
/// # Examples
/// ```ignore
/// let pending = cleanup_stale_update_backups_in_dir(dir, "RiftShot.exe", Some(std::process::id()));
/// ```
#[must_use]
pub fn cleanup_stale_update_backups_in_dir(
    dir: &Path,
    exe_name: &str,
    exclude_pid: Option<u32>,
) -> Vec<PathBuf> {
    let lower_exe = exe_name.to_ascii_lowercase();
    let backup_prefix = format!("{lower_exe}{UPDATE_BACKUP_INFIX}");
    let staged_prefix = format!("{lower_exe}{UPDATE_STAGED_INFIX}");
    let excluded_suffix = exclude_pid.map(|pid| pid.to_string());

    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };

    let mut remaining = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        let lower_name = name.to_ascii_lowercase();
        let pid_suffix = lower_name
            .strip_prefix(&backup_prefix)
            .or_else(|| lower_name.strip_prefix(&staged_prefix));
        let Some(pid_suffix) = pid_suffix else {
            continue;
        };
        if excluded_suffix.as_deref() == Some(pid_suffix) {
            continue;
        }
        if let Err(err) = std::fs::remove_file(&path)
            && err.kind() != ErrorKind::NotFound
        {
            remaining.push(path);
        }
    }
    remaining
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use tempfile::tempdir;
    use zip::CompressionMethod;
    use zip::write::{SimpleFileOptions, ZipWriter};

    use super::*;

    /// Builds an in-memory `.zip` archive from `(entry_name, bytes, compression_method)` tuples for unit tests.
    ///
    /// # Arguments
    /// * `entries` - Slice of `(archive_path, payload, compression_method)` entries.
    ///
    /// # Returns
    /// * `Vec<u8>` - Serialized `.zip` archive bytes.
    ///
    /// # Errors / Exceptions
    /// * Panics only if in-memory zip writing fails during test setup.
    ///
    /// # Examples
    /// ```ignore
    /// let zip = build_test_zip(&[("RiftShot.exe", b"MZ...", CompressionMethod::Deflated)]);
    /// ```
    fn build_test_zip(entries: &[(&str, &[u8], CompressionMethod)]) -> Vec<u8> {
        let mut buf = Cursor::new(Vec::new());
        {
            let mut writer = ZipWriter::new(&mut buf);
            for &(name, data, method) in entries {
                let opts = SimpleFileOptions::default().compression_method(method);
                writer.start_file(name, opts).expect("start zip entry");
                writer.write_all(data).expect("write zip entry");
            }
            writer.finish().expect("finish zip");
        }
        buf.into_inner()
    }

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
    fn extract_exe_from_zip_supports_deflate_stored_nested_and_windows_backslashes() {
        let expected = b"MZ\x90\x00RiftShot-new-binary-payload-0123456789";
        let root_zip = build_test_zip(&[
            ("README.md", b"# RiftShot", CompressionMethod::Deflated),
            ("RiftShot.exe", expected, CompressionMethod::Deflated),
        ]);
        let extracted =
            extract_exe_from_zip_bytes(&root_zip, 1024 * 1024).expect("extract root deflate exe");
        assert_eq!(extracted, expected);

        let nested_zip = build_test_zip(&[(
            r"RiftShot-v0.1.7\riftshot.exe",
            expected,
            CompressionMethod::Stored,
        )]);
        let nested =
            extract_exe_from_zip_bytes(&nested_zip, 1024 * 1024).expect("extract nested exe");
        assert_eq!(nested, expected);
    }

    #[test]
    fn extract_exe_from_zip_rejects_traversal_oversized_corrupt_and_missing_exe() {
        let traversal_zip =
            build_test_zip(&[("../RiftShot.exe", b"MZevil", CompressionMethod::Stored)]);
        assert!(extract_exe_from_zip_bytes(&traversal_zip, 1024).is_err());

        let deep_zip =
            build_test_zip(&[("a/b/RiftShot.exe", b"MZdeep", CompressionMethod::Stored)]);
        assert!(extract_exe_from_zip_bytes(&deep_zip, 1024).is_err());

        let missing_zip = build_test_zip(&[("README.md", b"hello", CompressionMethod::Deflated)]);
        assert!(extract_exe_from_zip_bytes(&missing_zip, 1024).is_err());

        let oversized_zip =
            build_test_zip(&[("RiftShot.exe", &[b'A'; 4096], CompressionMethod::Deflated)]);
        assert!(extract_exe_from_zip_bytes(&oversized_zip, 1024).is_err());

        let mut corrupt_zip = build_test_zip(&[(
            "RiftShot.exe",
            b"MZvalid-data-for-crc-check",
            CompressionMethod::Stored,
        )]);
        let needle = b"valid-data";
        let pos = corrupt_zip
            .windows(needle.len())
            .position(|w| w == needle)
            .expect("locate stored payload");
        corrupt_zip[pos] ^= 0xFF;
        assert!(extract_exe_from_zip_bytes(&corrupt_zip, 1024).is_err());

        assert!(extract_exe_from_zip_bytes(b"not a zip archive", 1024).is_err());
    }

    #[test]
    fn atomic_replace_executable_swaps_in_place_and_cleanup_removes_stale_backups() {
        let dir = tempdir().expect("tempdir");
        let unicode_dir = dir.path().join("中文 目录 'RiftShot'");
        std::fs::create_dir_all(&unicode_dir).expect("create unicode dir");

        let target = unicode_dir.join("RiftShot.exe");
        std::fs::write(&target, b"MZ-old-v0.1.6").expect("write old exe");

        let backup = atomic_replace_executable(&target, b"MZ-new-v0.1.7", 4242)
            .expect("atomic replace succeeds");
        assert_eq!(std::fs::read(&target).expect("read new"), b"MZ-new-v0.1.7");
        assert_eq!(
            std::fs::read(&backup).expect("read backup"),
            b"MZ-old-v0.1.6"
        );
        assert!(!unicode_dir.join("RiftShot.exe.update-new.4242").exists());

        // Excluded PID is preserved while older PIDs are swept cleanly.
        let skipped = cleanup_stale_update_backups_in_dir(&unicode_dir, "RiftShot.exe", Some(4242));
        assert!(skipped.is_empty());
        assert!(backup.exists());

        let remaining =
            cleanup_stale_update_backups_in_dir(&unicode_dir, "riftshot.exe", Some(9999));
        assert!(remaining.is_empty());
        assert!(!backup.exists());
        assert!(target.exists());
    }

    #[test]
    fn failed_install_restore_reports_a_missing_backup() {
        let dir = tempdir().expect("tempdir");
        let target = dir.path().join("RiftShot.exe");
        let backup = dir.path().join("RiftShot.exe.update-backup.7");
        let staged = dir.path().join("RiftShot.exe.update-new.7");
        std::fs::write(&staged, b"MZ-staged").expect("stage");
        let err = install_failure_after_backup(
            &backup,
            &target,
            &staged,
            std::io::Error::other("staged rename failed"),
        );
        let message = format!("{err:#}");
        assert!(message.contains("also failed"), "{message}");
        assert!(message.contains(&backup.display().to_string()), "{message}");
        assert!(!message.contains("rolled back cleanly"), "{message}");
        assert!(!target.exists());
        assert!(!staged.exists());

        std::fs::write(&backup, b"MZ-old").expect("backup");
        std::fs::write(&staged, b"MZ-staged").expect("stage again");
        let restored = install_failure_after_backup(
            &backup,
            &target,
            &staged,
            std::io::Error::other("staged rename failed"),
        );
        let restored_message = format!("{restored:#}");
        assert!(
            restored_message.contains("rolled back cleanly"),
            "{restored_message}"
        );
        assert_eq!(std::fs::read(&target).expect("restored"), b"MZ-old");
        assert!(!backup.exists());
        assert!(!staged.exists());
    }
}
