//! Local screenshot history. Confirmed captures are stored as `riftshot-YYYYMMDD_HHMMSS.png`
//! (local wall-clock, same stamp as Save) and pruned to the newest 20.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::codec::{EncodeOptions, encode_image};
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;
use crate::save_name::format_local_save_stamp;
use crate::settings::AppSettings;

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
    let Some(dir) = history_directory() else {
        return Err(CoreError::InvalidArgument {
            detail: "history directory is unavailable".to_string(),
        });
    };
    record_history_in(&dir, image)
}

/// Saves `image` into `dir` and keeps only the newest [`HISTORY_LIMIT`] PNG files.
///
/// The file name is `riftshot-YYYYMMDD_HHMMSS.png` in local time. A second capture in the same
/// second appends a two-digit suffix (`riftshot-YYYYMMDD_HHMMSS01.png`). Legacy
/// `riftshot-<unix-millis>.png` files in `dir` are renamed to that stamp before the new file is written.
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
    fs::create_dir_all(dir).map_err(|err| io_detail(&err))?;
    migrate_legacy_history_names(dir);
    let bytes = encode_image(image, EncodeOptions::default())?;
    let stamp = current_history_stamp();
    let (name, path) = unused_history_path(dir, &stamp)?;
    fs::write(&path, &bytes).map_err(|err| io_detail(&err))?;
    prune_history_dir(dir)?;
    Ok(HistoryEntry {
        name,
        path: path.display().to_string(),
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
    history_directory().map_or_else(Vec::new, |dir| list_history_in(&dir))
}

/// Lists PNG files in `dir`, newest first, capped at [`HISTORY_LIMIT`].
///
/// Rewrites legacy `riftshot-<unix-millis>.png` names to `riftshot-YYYYMMDD_HHMMSS.png` first.
/// Order is modification time, then file name, so same-second captures stay newest-first.
///
/// # Arguments
/// * `dir` - History directory.
///
/// # Returns
/// * `Vec<HistoryEntry>` - Newest files. A missing directory returns an empty list.
///
/// # Errors / Exceptions
/// * None. A failed legacy rename leaves that file in place.
///
/// # Examples
/// ```ignore
/// let _ = list_history_in(Path::new("/tmp/riftshot-history"));
/// ```
#[must_use]
pub fn list_history_in(dir: &Path) -> Vec<HistoryEntry> {
    migrate_legacy_history_names(dir);
    history_files_newest_first(dir)
        .into_iter()
        .take(HISTORY_LIMIT)
        .map(|path| HistoryEntry {
            name: path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("riftshot.png")
                .to_string(),
            path: path.display().to_string(),
        })
        .collect()
}

/// Deletes the oldest `.png` files in `dir` when the count exceeds [`HISTORY_LIMIT`].
///
/// Oldest means earliest modification time. Equal times break ties by file name ascending.
///
/// # Arguments
/// * `dir` - History directory path.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` once `dir` holds at most [`HISTORY_LIMIT`] PNG files.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if an overflow file cannot be deleted.
///
/// # Examples
/// ```ignore
/// prune_history_dir(Path::new("/tmp/riftshot-history"))?;
/// ```
fn prune_history_dir(dir: &Path) -> CoreResult<()> {
    let files = history_files_newest_first(dir);
    if files.len() <= HISTORY_LIMIT {
        return Ok(());
    }
    for path in files.into_iter().skip(HISTORY_LIMIT) {
        fs::remove_file(path).map_err(|err| io_detail(&err))?;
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

/// Returns the first history path for `stamp` that is not already in `dir`.
///
/// # Arguments
/// * `dir` - History directory.
/// * `stamp` - Local `YYYYMMDD_HHMMSS` stamp.
///
/// # Returns
/// * `CoreResult<(String, PathBuf)>` - Unused file name and path.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when all 100 same-second names already exist.
///
/// # Examples
/// ```ignore
/// let (name, path) = unused_history_path(Path::new("/tmp/riftshot-history"), "20261203_175830")?;
/// assert!(name.starts_with("riftshot-"));
/// ```
fn unused_history_path(dir: &Path, stamp: &str) -> CoreResult<(String, PathBuf)> {
    for seq in 0..100u32 {
        let name = history_file_name(stamp, seq);
        let path = dir.join(&name);
        if !path.exists() {
            return Ok((name, path));
        }
    }
    Err(CoreError::InvalidArgument {
        detail: "history filename is exhausted".to_string(),
    })
}

/// Renames legacy `riftshot-<unix-millis>.png` files to the local save stamp.
///
/// # Arguments
/// * `dir` - History directory. Missing directories are ignored.
///
/// # Returns
/// * `()` - Legacy names are rewritten in place. Files that already use the save stamp are left alone.
///
/// # Errors / Exceptions
/// * None. A failed rename leaves the original file in place.
///
/// # Examples
/// ```ignore
/// migrate_legacy_history_names(Path::new("/tmp/riftshot-history"));
/// ```
fn migrate_legacy_history_names(dir: &Path) {
    for path in png_files(dir) {
        let Some(file_name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        let Some(millis) = legacy_unix_millis(file_name) else {
            continue;
        };
        let secs = u64::try_from(millis / 1000).unwrap_or(u64::MAX);
        let stamp = format_local_save_stamp(secs);
        let Some(dest) = history_dest_for_stamp(dir, &stamp, &path) else {
            continue;
        };
        if dest == path {
            continue;
        }
        let _ = fs::rename(&path, dest);
    }
}

/// Parses a legacy `riftshot-<unix-millis>.png` name.
///
/// # Arguments
/// * `file_name` - File name only, not a path.
///
/// # Returns
/// * `Option<u128>` - Unix milliseconds, or `None` when `file_name` is not a legacy history name.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(legacy_unix_millis("riftshot-1700000000123.png"), Some(1_700_000_000_123));
/// assert_eq!(legacy_unix_millis("riftshot-20261203_175830.png"), None);
/// ```
fn legacy_unix_millis(file_name: &str) -> Option<u128> {
    let stem = file_name.strip_prefix("riftshot-")?.strip_suffix(".png")?;
    if stem.len() < 12 || !stem.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    stem.parse().ok()
}

/// Picks a free `riftshot-<stamp>.png` path, treating `except` as already free.
///
/// # Arguments
/// * `dir` - History directory.
/// * `stamp` - Local `YYYYMMDD_HHMMSS` stamp.
/// * `except` - Legacy path being renamed. It does not count as a collision.
///
/// # Returns
/// * `Option<PathBuf>` - Destination path, or `None` when every same-second name is taken.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let dest = history_dest_for_stamp(dir, "20261203_175830", Path::new("old.png"));
/// ```
fn history_dest_for_stamp(dir: &Path, stamp: &str, except: &Path) -> Option<PathBuf> {
    for seq in 0..100u32 {
        let path = dir.join(history_file_name(stamp, seq));
        if path == except || !path.exists() {
            return Some(path);
        }
    }
    None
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
    fn legacy_millis_names_are_rewritten_on_list() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}_legacy", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("dir");
        let millis = 1_700_000_000_123_u128;
        fs::write(dir.join(format!("riftshot-{millis:013}.png")), b"one").expect("write");
        fs::write(
            dir.join(format!("riftshot-{:013}.png", millis + 50)),
            b"two",
        )
        .expect("write");
        fs::write(dir.join("notes.png"), b"keep").expect("write");
        let listed = list_history_in(&dir);
        let stamp = format_local_save_stamp(1_700_000_000);
        let plain = format!("riftshot-{stamp}.png");
        let suffixed = format!("riftshot-{stamp}01.png");
        let names: Vec<&str> = listed.iter().map(|entry| entry.name.as_str()).collect();
        assert!(
            listed
                .iter()
                .all(|entry| entry.name == "notes.png" || readable_history_name(&entry.name)),
            "{names:?}"
        );
        assert!(names.contains(&plain.as_str()), "{names:?}");
        assert!(names.contains(&suffixed.as_str()), "{names:?}");
        assert!(names.contains(&"notes.png"));
        let bodies: Vec<Vec<u8>> = listed
            .iter()
            .map(|entry| fs::read(&entry.path).expect("read"))
            .collect();
        assert!(bodies.iter().any(|body| body == b"one"));
        assert!(bodies.iter().any(|body| body == b"two"));
        assert_eq!(fs::read(dir.join("notes.png")).expect("notes"), b"keep");
        assert!(!dir.join(format!("riftshot-{millis:013}.png")).exists());
        let _ = fs::remove_dir_all(&dir);
    }
}
