//! Places a temporary PNG path on an already-open clipboard as `CF_HDROP`.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow};
use windows_sys::Win32::Foundation::GlobalFree;
use windows_sys::Win32::System::DataExchange::SetClipboardData;
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::UI::Shell::DROPFILES;

use crate::screen::to_wide_null;

/// Standard Win32 `CF_HDROP` clipboard format (`winuser.h` value 15).
const CF_HDROP: u32 = 15;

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
        // SAFETY: `handle` came from `GlobalAlloc` above and was never locked.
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

/// Reads a 32-bit `CF_DIB` from the clipboard as an RGBA image.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<RgbaImage>` - The clipboard image, or `None` when it is missing or not 32-bit.
///
/// # Errors / Exceptions
/// * None. Clipboard or format failures return `None`.
///
/// # Examples
/// ```ignore
/// let _ = read_clipboard_rgba();
/// ```
pub fn read_clipboard_rgba() -> Option<riftshot_core::image_buf::RgbaImage> {
    use std::ptr;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, GetClipboardData, OpenClipboard,
    };
    use windows_sys::Win32::System::Memory::{GlobalSize, GlobalUnlock};
    const CF_DIB: u32 = 8;
    // SAFETY: Standard clipboard open/read/close on the UI thread.
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return None;
        }
        let handle = GetClipboardData(CF_DIB);
        if handle.is_null() {
            CloseClipboard();
            return None;
        }
        let locked = GlobalLock(handle);
        if locked.is_null() {
            CloseClipboard();
            return None;
        }
        let len = GlobalSize(handle);
        let bytes = std::slice::from_raw_parts(locked.cast::<u8>(), len);
        let image = decode_dib(bytes);
        GlobalUnlock(handle);
        CloseClipboard();
        image
    }
}

/// Decodes a Win32 `CF_DIB` payload (`BITMAPINFOHEADER` + BGRA/BGR scanlines) into an [`RgbaImage`](riftshot_core::image_buf::RgbaImage).
///
/// # Arguments
/// * `bytes` - Raw `CF_DIB` memory block locked from the Windows clipboard.
///
/// # Returns
/// * `Option<RgbaImage>` - Decoded top-down RGBA8 image, or `None` when unsupported or truncated.
///
/// # Errors / Exceptions
/// * None. Malformed headers or unsupported bit depths return `None`.
///
/// # Examples
/// ```ignore
/// let img = decode_dib(dib_bytes);
/// ```
fn decode_dib(bytes: &[u8]) -> Option<riftshot_core::image_buf::RgbaImage> {
    if bytes.len() < 40 {
        return None;
    }
    let width = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let height_raw = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let bit_count = u16::from_le_bytes(bytes[14..16].try_into().ok()?);
    if width <= 0 || bit_count != 32 {
        return None;
    }
    let top_down = height_raw < 0;
    let height = height_raw.unsigned_abs();
    let width_u = width as u32;
    let header = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let row_bytes = (width_u as usize) * 4;
    let needed = header.checked_add(row_bytes.checked_mul(height as usize)?)?;
    if bytes.len() < needed || height == 0 {
        return None;
    }
    let pixels = &bytes[header..needed];
    let mut data = vec![0u8; row_bytes * height as usize];
    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let src = &pixels[src_y * row_bytes..(src_y + 1) * row_bytes];
        let dst = &mut data[y * row_bytes..(y + 1) * row_bytes];
        for x in 0..width_u as usize {
            let i = x * 4;
            dst[i] = src[i + 2];
            dst[i + 1] = src[i + 1];
            dst[i + 2] = src[i];
            dst[i + 3] = src[i + 3];
        }
    }
    riftshot_core::image_buf::RgbaImage::new(width_u, height, data).ok()
}
