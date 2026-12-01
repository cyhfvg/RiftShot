//! Local screenshot history. Confirmed captures are stored as PNG files and pruned to the newest 20.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::codec::{EncodeOptions, encode_image};
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;
use crate::settings::AppSettings;

/// Maximum number of history screenshots kept on disk.
pub const HISTORY_LIMIT: usize = 20;

/// One saved screenshot.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HistoryEntry {
    /// File name, newest sorts last when the name is a zero-padded timestamp.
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
/// # Arguments
/// * `dir` - Directory that receives `riftshot-*.png` files.
/// * `image` - Confirmed screenshot.
///
/// # Returns
/// * `CoreResult<HistoryEntry>` - The file that was written.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] or [`CoreError::CodecError`] when encoding or writing fails.
///
/// # Examples
/// ```ignore
/// let _ = record_history_in(Path::new("/tmp/riftshot-history"), &image)?;
/// ```
pub fn record_history_in(dir: &Path, image: &RgbaImage) -> CoreResult<HistoryEntry> {
    fs::create_dir_all(dir).map_err(|err| io_detail(&err))?;
    let bytes = encode_image(image, EncodeOptions::default())?;
    let mut stamp = unix_millis();
    let (name, path) = loop {
        let name = format!("riftshot-{stamp:013}.png");
        let path = dir.join(&name);
        if !path.exists() {
            fs::write(&path, &bytes).map_err(|err| io_detail(&err))?;
            break (name, path);
        }
        stamp = stamp.saturating_add(1);
    };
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
    let mut files = png_files(dir);
    files.sort();
    files.reverse();
    files.truncate(HISTORY_LIMIT);
    files
        .into_iter()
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
    let mut files = png_files(dir);
    files.sort();
    if files.len() <= HISTORY_LIMIT {
        return Ok(());
    }
    let overflow = files.len() - HISTORY_LIMIT;
    for path in files.into_iter().take(overflow) {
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

/// Returns current Unix epoch time in milliseconds (or `0` if system clock precedes 1970).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `u128` - Milliseconds elapsed since `UNIX_EPOCH`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let now_ms = unix_millis();
/// ```
fn unix_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis())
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

    #[test]
    fn history_keeps_the_newest_twenty_files() {
        let dir = std::env::temp_dir().join(format!("riftshot_hist_{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let image = RgbaImage::filled(2, 2, RgbaColor::rgb(9, 8, 7)).expect("image");
        for _ in 0..23 {
            record_history_in(&dir, &image).expect("record");
        }
        let listed = list_history_in(&dir);
        assert_eq!(listed.len(), HISTORY_LIMIT);
        let files = png_files(&dir);
        assert_eq!(files.len(), HISTORY_LIMIT);
        let _ = fs::remove_dir_all(&dir);
    }
}
