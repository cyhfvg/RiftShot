//! Places a temporary PNG path on an already-open clipboard as `CF_HDROP`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Shell::DROPFILES;
use windows_sys::Win32::UI::WindowsAndMessaging::{CF_HDROP, SetClipboardData};

use crate::screen::to_wide_null;

/// Writes `png_bytes` to a unique file under the temp `RiftShot` directory.
///
/// # Arguments
/// * `png_bytes` - Encoded PNG bytes.
///
/// # Returns
/// * `Result<PathBuf>` - Path of the written file.
///
/// # Errors / Exceptions
/// * Returns an error when the temp directory or the file cannot be created.
///
/// # Examples
/// ```ignore
/// let path = write_temp_png(&png)?;
/// ```
pub fn write_temp_png(png_bytes: &[u8]) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join("RiftShot");
    fs::create_dir_all(&dir)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let path = dir.join(format!("riftshot-{millis}.png"));
    fs::write(&path, png_bytes)?;
    Ok(path)
}

/// Puts `path` on the open clipboard as a wide `CF_HDROP` file list.
///
/// # Arguments
/// * `path` - Existing file path. The clipboard stores the path, not a copy of the bytes.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when `SetClipboardData` accepts the file list.
///
/// # Safety
/// * The calling thread must already own the open clipboard.
///
/// # Errors / Exceptions
/// * Returns an error when global memory allocation fails.
///
/// # Examples
/// ```ignore
/// unsafe { set_hdrop_on_open_clipboard(Path::new("C:\\Temp\\shot.png"))? };
/// ```
pub unsafe fn set_hdrop_on_open_clipboard(path: &Path) -> Result<()> {
    let bytes = hdrop_bytes(path);
    // SAFETY: Allocating movable global memory for `SetClipboardData`.
    let handle = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
    if handle.is_null() {
        return Err(anyhow!("GlobalAlloc failed for CF_HDROP"));
    }
    // SAFETY: `handle` came from `GlobalAlloc` and is unlocked.
    let locked = unsafe { GlobalLock(handle) };
    if locked.is_null() {
        unsafe { GlobalFree(handle) };
        return Err(anyhow!("GlobalLock failed for CF_HDROP"));
    }
    // SAFETY: `locked` points at `bytes.len()` writable bytes.
    unsafe {
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), locked.cast::<u8>(), bytes.len());
        GlobalUnlock(handle);
        if SetClipboardData(CF_HDROP, handle).is_null() {
            GlobalFree(handle);
            return Err(anyhow!("SetClipboardData CF_HDROP failed"));
        }
    }
    Ok(())
}

/// Builds a wide `CF_HDROP` payload for one path.
///
/// # Arguments
/// * `path` - File path encoded as UTF-16.
///
/// # Returns
/// * `Vec<u8>` - `DROPFILES` header plus a double-NUL wide path list.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let bytes = hdrop_bytes(Path::new("shot.png"));
/// assert!(!bytes.is_empty());
/// ```
pub fn hdrop_bytes(path: &Path) -> Vec<u8> {
    let wide = to_wide_null(&path.to_string_lossy());
    let header = DROPFILES {
        pFiles: std::mem::size_of::<DROPFILES>() as u32,
        pt: windows_sys::Win32::Foundation::POINT { x: 0, y: 0 },
        fNC: 0,
        fWide: 1,
    };
    let mut bytes = Vec::with_capacity(std::mem::size_of::<DROPFILES>() + wide.len() * 2 + 2);
    // SAFETY: `DROPFILES` is a plain C struct.
    let header_bytes = unsafe {
        std::slice::from_raw_parts(
            std::ptr::from_ref(&header).cast::<u8>(),
            std::mem::size_of::<DROPFILES>(),
        )
    };
    bytes.extend_from_slice(header_bytes);
    for unit in &wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    bytes.extend_from_slice(&[0, 0]);
    bytes
}
