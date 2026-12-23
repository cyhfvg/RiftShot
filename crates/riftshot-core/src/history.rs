//! Local screenshot history. Exports are stored as `riftshot-YYYYMMDD_HHMMSS.png`
//! only when history is enabled. Files are owner-readable and pruned to the configured limit.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::codec::{EncodeOptions, encode_image};
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;
use crate::save_name::format_local_save_stamp;
use crate::settings::{AppSettings, PlatformKind, clamp_history_limit};

/// Maximum number of history screenshots kept on disk.
pub const HISTORY_LIMIT: usize = 20;

/// One saved screenshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// Menu label and file name (`riftshot-YYYYMMDD_HHMMSS.png`).
    pub name: String,
    /// Absolute path to the PNG.
    pub path: String,
}

/// Returns the history directory next to `settings.json`, without creating it.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<PathBuf>` - `…/RiftShot/history`, or `None` when the settings path cannot be resolved.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::history::history_directory;
///
/// let _ = history_directory();
/// ```
#[must_use]
pub fn history_directory() -> Option<PathBuf> {
    AppSettings::default_config_path()
        .and_then(|path| path.parent().map(|parent| parent.join("history")))
}

/// Saves `image` into the user history directory and deletes files beyond [`HISTORY_LIMIT`].
///
/// # Arguments
/// * `image` - Confirmed screenshot.
///
/// # Returns
/// * `CoreResult<HistoryEntry>` - The file that was written.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when the directory cannot be resolved, created, or written.
///
/// # Examples
/// ```ignore
/// let _ = record_history(&image)?;
/// ```
pub fn record_history(image: &RgbaImage) -> CoreResult<HistoryEntry> {
    let settings = AppSettings::load_or_default(PlatformKind::current());
    if !settings.history_enabled {
        return Err(CoreError::InvalidArgument {
            detail: "history is disabled".to_string(),
        });
    }
    let Some(dir) = history_directory() else {
        return Err(CoreError::InvalidArgument {
            detail: "history directory is unavailable".to_string(),
        });
    };
    let limit =
        usize::try_from(clamp_history_limit(settings.history_limit)).unwrap_or(HISTORY_LIMIT);
    record_history_limited(&dir, image, limit)
}

/// Saves `image` into `dir` and keeps only the newest [`HISTORY_LIMIT`] PNG files.
///
/// The file name is `riftshot-YYYYMMDD_HHMMSS.png` in local time. A second capture in the same
/// second appends a two-digit suffix (`riftshot-YYYYMMDD_HHMMSS01.png`).
///
/// # Arguments
/// * `dir` - Directory that receives history PNG files.
/// * `image` - Confirmed screenshot.
///
/// # Returns
/// * `CoreResult<HistoryEntry>` - The file that was written.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] or [`CoreError::CodecError`] when encoding, naming, or writing fails.
///
/// # Examples
/// ```ignore
/// let _ = record_history_in(Path::new("/tmp/riftshot-history"), &image)?;
/// ```
pub fn record_history_in(dir: &Path, image: &RgbaImage) -> CoreResult<HistoryEntry> {
    record_history_limited(dir, image, HISTORY_LIMIT)
}

/// Writes `image` as a timestamped PNG inside `dir` and prunes older files beyond `limit`.
///
/// A `limit` of `0` keeps no history files. The new screenshot is not written, and any
/// existing history PNGs in `dir` are deleted.
///
/// # Arguments
/// * `dir` - History directory path.
/// * `image` - Screenshot to persist.
/// * `limit` - Maximum number of PNG entries to retain.
///
/// # Returns
/// * `CoreResult<HistoryEntry>` - The file that was written.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when `limit` is `0`, or when directory
///   creation, PNG encoding, or file writing fails.
///
/// # Examples
/// ```ignore
/// let entry = record_history_limited(&dir, &img, 20)?;
/// ```
fn record_history_limited(dir: &Path, image: &RgbaImage, limit: usize) -> CoreResult<HistoryEntry> {
    ensure_private_dir(dir)?;
    if limit == 0 {
        prune_history_dir(dir, 0)?;
        return Err(CoreError::InvalidArgument {
            detail: "history limit is 0".to_string(),
        });
    }
    let bytes = encode_image(image, EncodeOptions::default())?;
    let stamp = current_history_stamp();
    let (name, path) = create_private_history_file(dir, &stamp, &bytes)?;
    prune_history_dir(dir, limit)?;
    Ok(HistoryEntry {
        name,
        path: path.display().to_string(),
    })
}

/// Atomically creates an unused owner-only history PNG file for `stamp` and writes `bytes`.
///
/// Uses `OpenOptions::create_new(true)` (with `0o600` mode on Unix) to eliminate TOCTOU overwrites
/// and temporary world-readable permission windows, cleaning up the file if writing fails.
///
/// # Arguments
/// * `dir` - History directory path.
/// * `stamp` - Local `YYYYMMDD_HHMMSS` timestamp string.
/// * `bytes` - Encoded PNG bytes to write.
///
/// # Returns
/// * `CoreResult<(String, PathBuf)>` - Created filename and full path.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when all 100 same-second names exist or I/O fails.
///
/// # Examples
/// ```ignore
/// let (name, path) = create_private_history_file(&dir, "20261208_120000", &png_bytes)?;
/// ```
fn create_private_history_file(
    dir: &Path,
    stamp: &str,
    bytes: &[u8],
) -> CoreResult<(String, PathBuf)> {
    use std::io::Write;

    for seq in 0..100u32 {
        let name = history_file_name(stamp, seq);
        let path = dir.join(&name);
        let mut opts = fs::OpenOptions::new();
        opts.write(true).create_new(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            opts.mode(0o600);
        }
        match opts.open(&path) {
            Ok(mut file) => {
                if let Err(err) = file.write_all(bytes) {
                    let _ = fs::remove_file(&path);
                    return Err(io_detail(&err));
                }
                return Ok((name, path));
            }
            Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(err) => return Err(io_detail(&err)),
        }
    }
    Err(CoreError::InvalidArgument {
        detail: "history filename is exhausted".to_string(),
    })
}

/// Lists up to [`HISTORY_LIMIT`] history files, newest first.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Vec<HistoryEntry>` - Newest screenshots. Missing directories return an empty list.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::history::list_history;
///
/// let _ = list_history();
/// ```
#[must_use]
pub fn list_history() -> Vec<HistoryEntry> {
    let limit = usize::try_from(clamp_history_limit(
        AppSettings::load_or_default(PlatformKind::current()).history_limit,
    ))
    .unwrap_or(HISTORY_LIMIT);
    history_directory().map_or_else(Vec::new, |dir| list_limited(&dir, limit))
}

/// Lists PNG files in `dir`, newest first, capped at [`HISTORY_LIMIT`].
///
/// Order is modification time, then file name, so same-second captures stay newest-first.
///
/// # Arguments
/// * `dir` - History directory.
///
/// # Returns
/// * `Vec<HistoryEntry>` - Newest files. A missing directory returns an empty list.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let _ = list_history_in(Path::new("/tmp/riftshot-history"));
/// ```
#[must_use]
pub fn list_history_in(dir: &Path) -> Vec<HistoryEntry> {
    list_limited(dir, HISTORY_LIMIT)
}

/// Lists up to `limit` newest history PNG entries stored in `dir`.
///
/// # Arguments
/// * `dir` - History directory path.
/// * `limit` - Maximum number of entries to return.
///
/// # Returns
/// * `Vec<HistoryEntry>` - Entries sorted newest-first.
///
/// # Errors / Exceptions
/// * None. Unreadable directories return an empty vector.
///
/// # Examples
/// ```ignore
/// let entries = list_limited(&dir, 20);
/// ```
fn list_limited(dir: &Path, limit: usize) -> Vec<HistoryEntry> {
    history_files_newest_first(dir)
        .into_iter()
        .take(limit)
        .map(|path| HistoryEntry {
            name: path
                .file_name()
                .and_then(|name| name.to_str())
                .unwrap_or("riftshot.png")
                .to_string(),
            path: path.display().to_string(),
        })
        .collect()
}

/// Deletes the oldest `.png` files in `dir` when the count exceeds `limit`.
///
/// A single locked file is skipped so the rest of the overflow can still be removed.
///
/// # Arguments
/// * `dir` - History directory path.
/// * `limit` - Maximum PNG files to keep.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` after every overflow file has been attempted.
///
/// # Errors / Exceptions
/// * None. A delete failure is ignored so later files are still removed.
///
/// # Examples
/// ```ignore
/// prune_history_dir(Path::new("/tmp/riftshot-history"), 20)?;
/// ```
fn prune_history_dir(dir: &Path, limit: usize) -> CoreResult<()> {
    let files = history_files_newest_first(dir);
    if files.len() <= limit {
        return Ok(());
    }
    for path in files.into_iter().skip(limit) {
        let _ = remove_history_file(&path);
    }
    Ok(())
}

/// Deletes every history PNG next to the user settings file.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `CoreResult<usize>` - Number of files removed. A missing directory removes nothing.
///
/// # Errors / Exceptions
/// * None. Individual delete failures are skipped and not counted.
///
/// # Examples
/// ```ignore
/// let removed = clear_history()?;
/// assert!(removed <= 100);
/// ```
pub fn clear_history() -> CoreResult<usize> {
    match history_directory() {
        Some(dir) => clear_history_in(&dir),
        None => Ok(0),
    }
}

/// Deletes every `.png` directly inside `dir`.
///
/// # Arguments
/// * `dir` - History directory. A missing directory removes nothing.
///
/// # Returns
/// * `CoreResult<usize>` - Number of files removed.
///
/// # Errors / Exceptions
/// * None. A locked file is skipped.
///
/// # Examples
/// ```ignore
/// let removed = clear_history_in(Path::new("/tmp/riftshot-history"))?;
/// assert_eq!(removed, 0);
/// ```
pub fn clear_history_in(dir: &Path) -> CoreResult<usize> {
    let mut removed = 0usize;
    for path in png_files(dir) {
        if remove_history_file(&path).is_ok() {
            removed += 1;
        }
    }
    Ok(removed)
}

/// Deletes a single history file, ignoring `NotFound` races cleanly.
///
/// # Arguments
/// * `path` - File path to remove.
///
/// # Returns
/// * `bool` - `true` when the file was removed.
///
/// # Errors / Exceptions
/// * None. Permission or lock errors return `false`.
///
/// # Examples
/// ```ignore
/// let removed = remove_history_file(&entry_path);
/// ```
fn remove_history_file(path: &Path) -> std::io::Result<()> {
    #[cfg(test)]
    if path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.contains(".locked."))
    {
        return Err(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "simulated lock",
        ));
    }
    fs::remove_file(path)
}

/// Ensures `dir` exists and restricts its permissions to owner-only (`0o700`) on Unix.
///
/// # Arguments
/// * `dir` - Directory path to create and restrict.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` when the directory is ready.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if directory creation or chmod fails.
///
/// # Examples
/// ```ignore
/// ensure_private_dir(Path::new("/tmp/riftshot-history"))?;
/// ```
fn ensure_private_dir(dir: &Path) -> CoreResult<()> {
    fs::create_dir_all(dir).map_err(|err| io_detail(&err))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(dir, fs::Permissions::from_mode(0o700))
            .map_err(|err| io_detail(&err))?;
    }
    Ok(())
}

/// Collects all `.png` file paths directly inside `dir`.
///
/// # Arguments
/// * `dir` - Directory to scan.
///
/// # Returns
/// * `Vec<PathBuf>` - Unsorted list of PNG paths (empty when `dir` cannot be read).
///
/// # Errors / Exceptions
/// * None. Unreadable directories return an empty vector.
///
/// # Examples
/// ```ignore
/// let paths = png_files(Path::new("/tmp/riftshot-history"));
/// ```
fn png_files(dir: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(dir) else {
        return Vec::new();
    };
    entries
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            path.extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("png"))
        })
        .collect()
}

/// Returns the local `YYYYMMDD_HHMMSS` stamp used for a new history file.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `String` - Local save stamp. A clock before the Unix epoch yields the epoch stamp.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let stamp = current_history_stamp();
/// assert_eq!(stamp.len(), 15);
/// ```
fn current_history_stamp() -> String {
    let secs = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs());
    format_local_save_stamp(secs)
}

/// Builds `riftshot-YYYYMMDD_HHMMSS.png`, appending `seq` as two digits when `seq > 0`.
///
/// # Arguments
/// * `stamp` - Local `YYYYMMDD_HHMMSS` stamp.
/// * `seq` - Same-second collision index. `0` is the unsuffixed name.
///
/// # Returns
/// * `String` - History file name.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(history_file_name("20261203_175830", 0), "riftshot-20261203_175830.png");
/// assert_eq!(history_file_name("20261203_175830", 1), "riftshot-20261203_17583001.png");
/// ```
fn history_file_name(stamp: &str, seq: u32) -> String {
    if seq == 0 {
        format!("riftshot-{stamp}.png")
    } else {
        format!("riftshot-{stamp}{seq:02}.png")
    }
}

/// Lists PNG files in `dir`, newest modification time first.
///
/// # Arguments
/// * `dir` - Directory to scan.
///
/// # Returns
/// * `Vec<PathBuf>` - Newest first. Equal times break ties by path descending.
///
/// # Errors / Exceptions
/// * None. Unreadable metadata sorts as the Unix epoch.
///
/// # Examples
/// ```ignore
/// let files = history_files_newest_first(Path::new("/tmp/riftshot-history"));
/// ```
fn history_files_newest_first(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<(SystemTime, PathBuf)> = png_files(dir)
        .into_iter()
        .map(|path| (file_mtime(&path), path))
        .collect();
    files.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| right.1.cmp(&left.1)));
    files.into_iter().map(|(_, path)| path).collect()
}

/// Returns the modification time of `path`, or the Unix epoch when it cannot be read.
///
/// # Arguments
/// * `path` - File to stat.
///
/// # Returns
/// * `SystemTime` - `mtime`, or [`SystemTime::UNIX_EPOCH`] on failure.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let _ = file_mtime(Path::new("/tmp/riftshot-history/riftshot-20261203_175830.png"));
/// ```
fn file_mtime(path: &Path) -> SystemTime {
    fs::metadata(path)
        .and_then(|meta| meta.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}

/// Converts a [`std::io::Error`] into a descriptive [`CoreError::InvalidArgument`].
///
/// # Arguments
/// * `err` - Underlying filesystem error.
///
/// # Returns
/// * [`CoreError`] - Formatted `InvalidArgument` variant.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let core_err = io_detail(&io_err);
/// ```
fn io_detail(err: &std::io::Error) -> CoreError {
    CoreError::InvalidArgument {
        detail: err.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    fn readable_history_name(name: &str) -> bool {
        let Some(stem) = name
            .strip_prefix("riftshot-")
            .and_then(|value| value.strip_suffix(".png"))
        else {
            return false;
        };
        let Some((date, time)) = stem.split_once('_') else {
            return false;
        };
        date.len() == 8
            && date.bytes().all(|byte| byte.is_ascii_digit())
            && (time.len() == 6 || time.len() == 8)
            && time.bytes().all(|byte| byte.is_ascii_digit())
    }

    #[test]
    fn history_keeps_the_newest_twenty_files() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_limit", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(9, 8, 7)).expect("image");
        for _ in 0..23 {
            record_history_in(&dir, &image).expect("record");
        }
        let listed = list_history_in(&dir);
        assert_eq!(listed.len(), HISTORY_LIMIT);
        assert!(
            listed
                .iter()
                .all(|entry| readable_history_name(&entry.name))
        );
        let files = png_files(&dir);
        assert_eq!(files.len(), HISTORY_LIMIT);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_names_use_the_local_save_stamp() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_stamp", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(1, 2, 3)).expect("image");
        let before = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(0, |elapsed| elapsed.as_secs());
        let entry = record_history_in(&dir, &image).expect("record");
        let after = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .map_or(before, |elapsed| elapsed.as_secs());
        assert!(readable_history_name(&entry.name), "{}", entry.name);
        let expected: Vec<String> = (before..=after)
            .map(|secs| format!("riftshot-{}.png", format_local_save_stamp(secs)))
            .collect();
        assert!(
            expected.iter().any(|name| name == &entry.name),
            "entry {} not in {expected:?}",
            entry.name
        );
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn clear_history_in_reports_removed_png_count() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_clear", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(4, 5, 6)).expect("image");
        for _ in 0..3 {
            record_history_in(&dir, &image).expect("record");
        }
        let removed = clear_history_in(&dir).expect("clear");
        assert_eq!(removed, 3);
        assert!(png_files(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn history_limit_zero_does_not_write_then_delete() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_zero", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(7, 7, 7)).expect("image");
        record_history_in(&dir, &image).expect("seed");
        assert_eq!(png_files(&dir).len(), 1);
        let err = record_history_limited(&dir, &image, 0).expect_err("limit 0");
        assert!(err.to_string().contains("history limit is 0"), "{err}");
        assert!(png_files(&dir).is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[cfg(unix)]
    #[test]
    fn history_files_are_owner_readable_only() {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_mode", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(1, 1, 1)).expect("image");
        record_history_in(&dir, &image).expect("record");
        let dir_mode = fs::metadata(&dir).expect("dir").permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        let file = png_files(&dir).pop().expect("png");
        let file_mode = fs::metadata(file).expect("file").permissions().mode() & 0o777;
        assert_eq!(file_mode, 0o600);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn prune_skips_a_locked_file_and_continues() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_lock", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        let locked = dir.join("0000.locked.png");
        fs::write(&locked, b"locked").expect("locked");
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(9, 9, 9)).expect("image");
        for _ in 0..21 {
            record_history_in(&dir, &image).expect("record");
        }
        assert!(locked.exists());
        assert_eq!(png_files(&dir).len(), HISTORY_LIMIT + 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
