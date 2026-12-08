//! Win32 clipboard image/text copy and native Save/Open file dialogs.

use std::mem::size_of;
use std::path::PathBuf;
use std::ptr;

use anyhow::{Context, Result, anyhow};
use riftshot_core::codec::{
    EncodeOptions, ImageFormat, OutputQuality, SaveTimestamp, decode_image, encode_image,
    format_default_save_filename,
};
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{GlobalFree, HWND, SYSTEMTIME};
use windows_sys::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
use windows_sys::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
    OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW,
};

use super::{rgba_to_bgra, to_wide_null};

/// Standard Win32 `CF_DIB` clipboard format constant.
const CF_DIB_FORMAT: u32 = 8;
/// Standard Win32 `CF_UNICODETEXT` clipboard format constant.
const CF_UNICODETEXT_FORMAT: u32 = 13;

/// Copies an [`RgbaImage`] to the Windows clipboard as `"PNG"` and `CF_DIB`, returning the PNG payload byte length.
///
/// In [`OutputQuality::Compressed`] mode, encodes a 256-color visually lossless PNG8 and registers `"PNG"`
/// ahead of the `CF_DIB` compatibility fallback so PNG-aware applications paste the compact payload directly.
///
/// # Arguments
/// * `owner` - Owner window handle (may be null).
/// * `image` - RGBA8 image to copy.
/// * `quality` - Desired output quality mode (`Compressed` or `Original`).
///
/// # Returns
/// * `Result<usize>` - Encoded PNG byte length placed on the clipboard.
///
/// # Safety
/// * `owner` must be either null or a valid live Win32 `HWND` owned by the current thread.
///
/// # Errors / Exceptions
/// * Returns an error if the clipboard cannot be opened or global memory allocation fails.
///
/// # Examples
/// ```ignore
/// // SAFETY: Passing a null owner handle is valid for Win32 `OpenClipboard`.
/// let bytes = unsafe { copy_image_to_clipboard(ptr::null_mut(), &img, OutputQuality::Compressed)? };
/// ```
pub unsafe fn copy_image_to_clipboard(
    owner: HWND,
    image: &RgbaImage,
    quality: OutputQuality,
) -> Result<usize> {
    let png_bytes = encode_image(
        image,
        EncodeOptions::for_output_quality(ImageFormat::Png, quality),
    )
    .context("failed to encode PNG for clipboard")?;
    let png_len = png_bytes.len();

    // Build bottom-up 32bpp CF_DIB payload for universal Win32 app paste support
    let mut dib = Vec::with_capacity(
        size_of::<BITMAPINFOHEADER>() + (image.width() as usize * image.height() as usize * 4),
    );
    // SAFETY: `BITMAPINFOHEADER` is a plain C struct valid when zero-initialized.
    let mut hdr: BITMAPINFOHEADER = unsafe { std::mem::zeroed() };
    hdr.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    hdr.biWidth = image.width() as i32;
    hdr.biHeight = image.height() as i32; // positive = bottom-up DIB
    hdr.biPlanes = 1;
    hdr.biBitCount = 32;
    hdr.biCompression = BI_RGB;
    hdr.biSizeImage = image
        .width()
        .saturating_mul(image.height())
        .saturating_mul(4);

    // SAFETY: `BITMAPINFOHEADER` is a plain-old-data C struct.
    let hdr_bytes = unsafe {
        std::slice::from_raw_parts(
            ptr::from_ref(&hdr).cast::<u8>(),
            size_of::<BITMAPINFOHEADER>(),
        )
    };
    dib.extend_from_slice(hdr_bytes);

    let top_down_bgra = rgba_to_bgra(image);
    let row_bytes = (image.width() as usize) * 4;
    for row in (0..image.height() as usize).rev() {
        let off = row * row_bytes;
        dib.extend_from_slice(&top_down_bgra[off..off + row_bytes]);
    }

    // SAFETY: Opening and emptying the system clipboard; paired with `CloseClipboard`.
    if unsafe { OpenClipboard(owner) } == 0 {
        return Err(anyhow!("OpenClipboard failed"));
    }
    // SAFETY: Clipboard is open by this thread.
    unsafe { EmptyClipboard() };

    let png_name = to_wide_null("PNG");
    // SAFETY: `png_name` is a NUL-terminated UTF-16 string.
    let png_fmt = unsafe { RegisterClipboardFormatW(png_name.as_ptr()) };
    let dib_res = if quality == OutputQuality::Compressed {
        if png_fmt != 0 {
            let _ = set_clipboard_bytes(png_fmt, &png_bytes);
        }
        set_clipboard_bytes(CF_DIB_FORMAT, &dib)
    } else {
        let res = set_clipboard_bytes(CF_DIB_FORMAT, &dib);
        if png_fmt != 0 {
            let _ = set_clipboard_bytes(png_fmt, &png_bytes);
        }
        res
    };

    if let Ok(path) = crate::clipboard_file::write_temp_png(&png_bytes) {
        // SAFETY: This thread still owns the open clipboard.
        let _ = unsafe { crate::clipboard_file::set_hdrop_on_open_clipboard(&path) };
    }
    // SAFETY: Always close clipboard before returning.
    unsafe { CloseClipboard() };
    dib_res.map(|()| png_len)
}

/// Copies a UTF-8 string to the Windows clipboard as `CF_UNICODETEXT` (UTF-16LE with NUL terminator).
///
/// # Arguments
/// * `owner` - Owner window handle (may be null).
/// * `text` - UTF-8 text to place on the clipboard (e.g. `#RRGGBB` hex color code).
///
/// # Returns
/// * `Result<()>` - `Ok(())` when placed on the clipboard.
///
/// # Safety
/// * `owner` must be either null or a valid live Win32 `HWND` owned by the current thread.
///
/// # Errors / Exceptions
/// * Returns an error if the clipboard cannot be opened or global memory allocation fails.
///
/// # Examples
/// ```ignore
/// // SAFETY: Null owner handle is valid for Win32 `OpenClipboard`.
/// unsafe { copy_text_to_clipboard(ptr::null_mut(), "#FF5500")? };
/// ```
pub unsafe fn copy_text_to_clipboard(owner: HWND, text: &str) -> Result<()> {
    let wide = to_wide_null(text);
    let mut bytes = Vec::with_capacity(wide.len() * 2);
    for unit in wide {
        bytes.extend_from_slice(&unit.to_le_bytes());
    }
    // SAFETY: Opening and emptying the system clipboard; paired with `CloseClipboard`.
    if unsafe { OpenClipboard(owner) } == 0 {
        return Err(anyhow!("OpenClipboard failed"));
    }
    // SAFETY: Clipboard is open by this thread.
    unsafe { EmptyClipboard() };
    let res = set_clipboard_bytes(CF_UNICODETEXT_FORMAT, &bytes);
    // SAFETY: Always close clipboard before returning.
    unsafe { CloseClipboard() };
    res
}

/// Allocates `GMEM_MOVEABLE` global memory, copies `bytes` into it, and hands ownership to the Windows clipboard.
///
/// # Arguments
/// * `format` - Win32 clipboard format id.
/// * `bytes` - Payload bytes to place on the clipboard.
///
/// # Returns
/// * `Result<()>` - `Ok(())` on success.
///
/// # Errors / Exceptions
/// * Returns an error if `GlobalAlloc`, `GlobalLock`, or `SetClipboardData` fails.
///
/// # Examples
/// ```ignore
/// set_clipboard_bytes(CF_DIB_FORMAT, &dib)?;
/// ```
fn set_clipboard_bytes(format: u32, bytes: &[u8]) -> Result<()> {
    // SAFETY: Allocates movable clipboard memory of exact payload length.
    let hmem = unsafe { GlobalAlloc(GMEM_MOVEABLE, bytes.len()) };
    if hmem.is_null() {
        return Err(anyhow!("GlobalAlloc failed"));
    }
    // SAFETY: `hmem` is a valid non-null handle returned by `GlobalAlloc`.
    let locked = unsafe { GlobalLock(hmem) };
    if locked.is_null() {
        // SAFETY: Free `hmem` because ownership was not transferred to clipboard.
        unsafe { GlobalFree(hmem) };
        return Err(anyhow!("GlobalLock failed"));
    }
    // SAFETY: `locked` points to `bytes.len()` writable bytes.
    unsafe {
        ptr::copy_nonoverlapping(bytes.as_ptr(), locked.cast::<u8>(), bytes.len());
        GlobalUnlock(hmem);
    }
    // SAFETY: On success, Windows takes ownership of `hmem`; on failure we free it.
    if unsafe { SetClipboardData(format, hmem) }.is_null() {
        // SAFETY: Transfer failed, so caller retains ownership and must free `hmem`.
        unsafe { GlobalFree(hmem) };
        return Err(anyhow!("SetClipboardData failed"));
    }
    Ok(())
}

/// Reads the current local Windows wall-clock date and time for timestamped default save filenames.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * [`SaveTimestamp`] - Local calendar and 24-hour clock components.
///
/// # Errors / Exceptions
/// * None. Win32 `GetLocalTime` is infallible.
///
/// # Examples
/// ```ignore
/// let ts = current_local_save_timestamp();
/// ```
fn current_local_save_timestamp() -> SaveTimestamp {
    // SAFETY: `SYSTEMTIME` is a plain C struct valid when zero-initialized and populated by `GetLocalTime`.
    let mut st: SYSTEMTIME = unsafe { std::mem::zeroed() };
    // SAFETY: Passing a valid mutable pointer to `st`.
    unsafe { GetLocalTime(&mut st) };
    SaveTimestamp::new(
        st.wYear,
        st.wMonth as u8,
        st.wDay as u8,
        st.wHour as u8,
        st.wMinute as u8,
        st.wSecond as u8,
    )
}

/// Opens a native Win32 Save File dialog for PNG/JPEG/WebP and writes the encoded image.
///
/// Automatically appends a local `_YYYYMMDD_HHMMSS` timestamp suffix before the extension of `default_name`
/// (for example `"RiftShot.png"` becomes `"RiftShot_20261129_201321.png"`).
///
/// # Arguments
/// * `owner` - Owner window handle (may be null).
/// * `image` - RGBA8 image to save.
/// * `default_name` - Base suggested filename (e.g. `"RiftShot.png"`).
/// * `quality` - Desired output quality mode (`Compressed` or `Original`).
///
/// # Returns
/// * `Result<Option<(PathBuf, usize)>>` - Saved `(path, byte_len)`, or `None` if user cancelled.
///
/// # Safety
/// * `owner` must be either null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * Returns an error if encoding or writing the file fails.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a valid live window handle on the UI thread.
/// let saved = unsafe { save_image_dialog(hwnd, &img, "RiftShot.png", OutputQuality::Original)? };
/// ```
pub unsafe fn save_image_dialog(
    owner: HWND,
    image: &RgbaImage,
    default_name: &str,
    quality: OutputQuality,
) -> Result<Option<(PathBuf, usize)>> {
    let mut file_buf = [0u16; 1024];
    let stamped_name = format_default_save_filename(default_name, current_local_save_timestamp());
    let initial = to_wide_null(&stamped_name);
    let copy_len = initial.len().min(file_buf.len() - 1);
    file_buf[..copy_len].copy_from_slice(&initial[..copy_len]);

    let filter_str = format!(
        "{}\0*.png\0{}\0*.jpg;*.jpeg\0{}\0*.webp\0\0",
        crate::state::wtr("dialog.filter_png"),
        crate::state::wtr("dialog.filter_jpeg"),
        crate::state::wtr("dialog.filter_webp"),
    );
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let dlg_title = to_wide_null(crate::state::wtr("dialog.save_title"));

    // SAFETY: `OPENFILENAMEW` is a plain C struct valid when zero-initialized.
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.nFilterIndex = 1;
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = dlg_title.as_ptr();
    // Leave `lpstrDefExt` null so JPEG/WebP filter selections are not forced to `.png`;
    // the explicit `nFilterIndex` fallback below appends the matching extension.
    ofn.lpstrDefExt = ptr::null();
    ofn.Flags = OFN_OVERWRITEPROMPT | OFN_EXPLORER | OFN_NOCHANGEDIR;

    // SAFETY: All pointers in `ofn` remain valid for the synchronous `GetSaveFileNameW` call.
    if unsafe { GetSaveFileNameW(&mut ofn) } == 0 {
        return Ok(None);
    }

    let end = file_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(file_buf.len());
    let mut path = PathBuf::from(String::from_utf16_lossy(&file_buf[..end]));
    let fmt = match ImageFormat::from_path(&path) {
        Ok(f) => f,
        Err(_) => {
            let fallback = match ofn.nFilterIndex {
                2 => ImageFormat::Jpeg,
                3 => ImageFormat::Webp,
                _ => ImageFormat::Png,
            };
            path.set_extension(fallback.default_extension());
            fallback
        }
    };

    let encoded = encode_image(image, EncodeOptions::for_output_quality(fmt, quality))?;
    let byte_len = encoded.len();
    std::fs::write(&path, encoded)?;
    Ok(Some((path, byte_len)))
}

/// Opens a native Win32 Open File dialog to import one or more PNG/JPEG/WebP images.
///
/// # Arguments
/// * `owner` - Owner window handle (may be null).
/// * `multi_select` - Whether multiple files may be picked.
///
/// # Returns
/// * `Result<Vec<(String, RgbaImage)>>` - Decoded `(filename, RgbaImage)` pairs.
///
/// # Safety
/// * `owner` must be either null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * Returns an error if a chosen file cannot be read or decoded.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a valid live window handle on the UI thread.
/// let images = unsafe { open_images_dialog(hwnd, true)? };
/// ```
pub unsafe fn open_images_dialog(
    owner: HWND,
    multi_select: bool,
) -> Result<Vec<(String, RgbaImage)>> {
    let mut file_buf = vec![0u16; 8192];
    let filter_str = format!(
        "{}\0*.png;*.jpg;*.jpeg;*.webp\0\0",
        crate::state::wtr("dialog.filter_images")
    );
    let filter: Vec<u16> = filter_str.encode_utf16().collect();
    let dlg_title = to_wide_null(crate::state::wtr(if multi_select {
        "dialog.open_stitch_title"
    } else {
        "dialog.open_editor_title"
    }));

    // SAFETY: `OPENFILENAMEW` is a plain C struct valid when zero-initialized.
    let mut ofn: OPENFILENAMEW = unsafe { std::mem::zeroed() };
    ofn.lStructSize = size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = owner;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = dlg_title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST
        | OFN_EXPLORER
        | OFN_NOCHANGEDIR
        | if multi_select {
            OFN_ALLOWMULTISELECT
        } else {
            0
        };

    // SAFETY: All pointers in `ofn` remain valid for the synchronous `GetOpenFileNameW` call.
    if unsafe { GetOpenFileNameW(&mut ofn) } == 0 {
        return Ok(Vec::new());
    }

    let mut paths = Vec::new();
    let parts: Vec<String> = file_buf
        .split(|&c| c == 0)
        .take_while(|s| !s.is_empty())
        .map(String::from_utf16_lossy)
        .collect();
    if parts.len() == 1 {
        paths.push(PathBuf::from(&parts[0]));
    } else if parts.len() > 1 {
        let dir = PathBuf::from(&parts[0]);
        for name in &parts[1..] {
            paths.push(dir.join(name));
        }
    }

    let mut out = Vec::with_capacity(paths.len());
    for p in paths {
        let data = std::fs::read(&p)?;
        let img = decode_image(&data)?;
        let label = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("image")
            .to_string();
        out.push((label, img));
    }
    Ok(out)
}
