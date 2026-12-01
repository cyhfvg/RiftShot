//! Clipboard image paste (`"PNG"`, 24/32-bit `CF_DIB`, `CF_HDROP` files) and temp PNG `CF_HDROP` export.

#[cfg(any(windows, test))]
use std::fs;
#[cfg(any(windows, test))]
use std::path::{Path, PathBuf};
#[cfg(windows)]
use std::sync::atomic::{AtomicU64, Ordering};
#[cfg(windows)]
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(windows)]
use anyhow::{Result, anyhow};
#[cfg(any(windows, test))]
use riftshot_core::image_buf::RgbaImage;
#[cfg(windows)]
use windows_sys::Win32::Foundation::GlobalFree;
#[cfg(windows)]
use windows_sys::Win32::System::DataExchange::SetClipboardData;
#[cfg(windows)]
use windows_sys::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
#[cfg(windows)]
use windows_sys::Win32::UI::Shell::DROPFILES;

#[cfg(windows)]
use crate::screen::to_wide_null;

/// Standard Win32 `CF_HDROP` clipboard format (`winuser.h` value 15).
#[cfg(windows)]
const CF_HDROP: u32 = 15;
/// Maximum number of temporary `riftshot-*.png` files retained in `%TEMP%/RiftShot`.
#[cfg(windows)]
const MAX_TEMP_PNGS: usize = 20;
/// Size in bytes of the Win32 `DROPFILES` header (`pFiles: u32, pt: POINT (8B), fNC: i32, fWide: i32` = `20` bytes).
#[cfg(any(windows, test))]
const DROPFILES_HEADER_BYTES: usize = 20;

#[cfg(windows)]
static TEMP_PNG_SEQ: AtomicU64 = AtomicU64::new(1);

/// Writes `png_bytes` to a unique file under the temp `RiftShot` directory and prunes stale files.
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
#[cfg(windows)]
pub fn write_temp_png(png_bytes: &[u8]) -> Result<PathBuf> {
    let dir = std::env::temp_dir().join("RiftShot");
    fs::create_dir_all(&dir)?;
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);
    let seq = TEMP_PNG_SEQ.fetch_add(1, Ordering::Relaxed);
    let path = dir.join(format!("riftshot-{millis}-{seq}.png"));
    fs::write(&path, png_bytes)?;
    prune_temp_pngs_in_dir(&dir, MAX_TEMP_PNGS);
    Ok(path)
}

/// Removes the oldest `riftshot-*.png` files inside `dir` when the count exceeds `keep`.
///
/// # Arguments
/// * `dir` - Temporary `RiftShot` directory path.
/// * `keep` - Maximum number of recent `riftshot-*.png` files to retain.
///
/// # Returns
/// * `()` - Deletes surplus files best-effort.
///
/// # Errors / Exceptions
/// * None. Filesystem errors are ignored cleanly.
///
/// # Examples
/// ```ignore
/// prune_temp_pngs_in_dir(Path::new("/tmp/RiftShot"), 20);
/// ```
#[cfg(any(windows, test))]
fn prune_temp_pngs_in_dir(dir: &Path, keep: usize) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, PathBuf)> = entries
        .flatten()
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?;
            if !name.starts_with("riftshot-") || !name.ends_with(".png") {
                return None;
            }
            let mtime = entry
                .metadata()
                .and_then(|m| m.modified())
                .unwrap_or(std::time::UNIX_EPOCH);
            Some((mtime, path))
        })
        .collect();
    if files.len() <= keep {
        return;
    }
    files.sort_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
    let remove_count = files.len() - keep;
    for (_, stale) in files.into_iter().take(remove_count) {
        let _ = fs::remove_file(stale);
    }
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
#[cfg(windows)]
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
#[cfg(windows)]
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

/// Reads an image from the Windows clipboard (`"PNG"`, 24/32-bit `CF_DIB`, or `CF_HDROP` image file).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<RgbaImage>` - Decoded clipboard image, or `None` when no supported image payload is present.
///
/// # Errors / Exceptions
/// * None. Clipboard or decode failures return `None`.
///
/// # Examples
/// ```ignore
/// let _ = read_clipboard_rgba();
/// ```
#[cfg(windows)]
pub fn read_clipboard_rgba() -> Option<RgbaImage> {
    use std::ptr;
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, OpenClipboard, RegisterClipboardFormatW,
    };
    const CF_DIB: u32 = 8;

    // SAFETY: Standard clipboard open/read/close on the UI thread; always paired with `CloseClipboard`.
    unsafe {
        if OpenClipboard(ptr::null_mut()) == 0 {
            return None;
        }
        let png_name = to_wide_null("PNG");
        let png_fmt = RegisterClipboardFormatW(png_name.as_ptr());
        let mut decoded = None;

        if png_fmt != 0 {
            decoded = read_open_clipboard_bytes(png_fmt, |bytes| {
                riftshot_core::codec::decode_image(bytes).ok()
            });
        }
        if decoded.is_none() {
            decoded = read_open_clipboard_bytes(CF_DIB, decode_dib);
        }
        let hdrop_path = if decoded.is_none() {
            read_open_clipboard_bytes(CF_HDROP, parse_hdrop_first_path)
        } else {
            None
        };

        CloseClipboard();

        if decoded.is_some() {
            return decoded;
        }
        if let Some(path) = hdrop_path {
            let data = fs::read(path).ok()?;
            return riftshot_core::codec::decode_image(&data).ok();
        }
        None
    }
}

/// Locks a clipboard global memory handle for `format` while the clipboard is open and runs `f` on its bytes.
///
/// # Arguments
/// * `format` - Win32 clipboard format identifier.
/// * `f` - Parser invoked with the locked byte slice.
///
/// # Returns
/// * `Option<T>` - Output from `f`, or `None` when `format` is absent or cannot be locked.
///
/// # Safety
/// * Caller must currently hold `OpenClipboard` on this thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let img = unsafe { read_open_clipboard_bytes(8, decode_dib) };
/// ```
#[cfg(windows)]
unsafe fn read_open_clipboard_bytes<T>(
    format: u32,
    f: impl FnOnce(&[u8]) -> Option<T>,
) -> Option<T> {
    use windows_sys::Win32::System::DataExchange::GetClipboardData;
    use windows_sys::Win32::System::Memory::GlobalSize;

    // SAFETY: Caller owns the open clipboard; `GlobalLock` is paired with `GlobalUnlock`.
    unsafe {
        let handle = GetClipboardData(format);
        if handle.is_null() {
            return None;
        }
        let locked = GlobalLock(handle);
        if locked.is_null() {
            return None;
        }
        let len = GlobalSize(handle);
        let bytes = std::slice::from_raw_parts(locked.cast::<u8>(), len);
        let out = f(bytes);
        GlobalUnlock(handle);
        out
    }
}

/// Extracts the first file path from a raw `CF_HDROP` (`DROPFILES`) byte slice.
///
/// Supports both wide UTF-16LE (`fWide != 0`) and ANSI/UTF-8 (`fWide == 0`) path lists.
///
/// # Arguments
/// * `bytes` - Raw `CF_HDROP` buffer starting with a 20-byte `DROPFILES` header.
///
/// # Returns
/// * `Option<PathBuf>` - First non-empty file path in the drop list, or `None` if malformed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let path = parse_hdrop_first_path(&raw_hdrop);
/// ```
#[cfg(any(windows, test))]
fn parse_hdrop_first_path(bytes: &[u8]) -> Option<PathBuf> {
    if bytes.len() < DROPFILES_HEADER_BYTES {
        return None;
    }
    let offset = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    let is_wide = i32::from_le_bytes(bytes[16..20].try_into().ok()?) != 0;
    if offset < DROPFILES_HEADER_BYTES || offset >= bytes.len() {
        return None;
    }
    let tail = &bytes[offset..];
    let path_str = if is_wide {
        let mut units = Vec::new();
        for chunk in tail.chunks_exact(2) {
            let u = u16::from_le_bytes([chunk[0], chunk[1]]);
            if u == 0 {
                break;
            }
            units.push(u);
        }
        String::from_utf16_lossy(&units)
    } else {
        let end = tail.iter().position(|&b| b == 0).unwrap_or(tail.len());
        String::from_utf8_lossy(&tail[..end]).into_owned()
    };
    let trimmed = path_str.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(PathBuf::from(trimmed))
    }
}

/// Decodes a Win32 `CF_DIB` payload (`BITMAPINFOHEADER` + 24/32-bit `BI_RGB` or `BI_BITFIELDS` scanlines) into an [`RgbaImage`].
///
/// Normalizes all-zero alpha channels from legacy GDI 32-bit `BitBlt` bitmaps to opaque (`255`) so pasted
/// screenshots never turn invisible, while preserving genuine per-pixel alpha when any pixel has `alpha > 0`.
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
#[cfg(any(windows, test))]
fn decode_dib(bytes: &[u8]) -> Option<RgbaImage> {
    const BI_RGB_VAL: u32 = 0;
    const BI_BITFIELDS_VAL: u32 = 3;

    if bytes.len() < 40 {
        return None;
    }
    let header_size = u32::from_le_bytes(bytes[0..4].try_into().ok()?) as usize;
    if header_size < 40 || header_size > bytes.len() {
        return None;
    }
    let width = i32::from_le_bytes(bytes[4..8].try_into().ok()?);
    let height_raw = i32::from_le_bytes(bytes[8..12].try_into().ok()?);
    let bit_count = u16::from_le_bytes(bytes[14..16].try_into().ok()?);
    let compression = u32::from_le_bytes(bytes[16..20].try_into().ok()?);
    if width <= 0 || height_raw == 0 || (bit_count != 24 && bit_count != 32) {
        return None;
    }
    if compression != BI_RGB_VAL && compression != BI_BITFIELDS_VAL {
        return None;
    }

    let top_down = height_raw < 0;
    let height = height_raw.unsigned_abs();
    let width_u = width as u32;

    let (pixel_offset, masks) = if compression == BI_BITFIELDS_VAL && bit_count == 32 {
        let mask_off = 40usize;
        let extra = if header_size == 40 { 12usize } else { 0usize };
        let pix_off = header_size.checked_add(extra)?;
        if bytes.len() < mask_off + 12 || pix_off > bytes.len() {
            return None;
        }
        let r_mask = u32::from_le_bytes(bytes[mask_off..mask_off + 4].try_into().ok()?);
        let g_mask = u32::from_le_bytes(bytes[mask_off + 4..mask_off + 8].try_into().ok()?);
        let b_mask = u32::from_le_bytes(bytes[mask_off + 8..mask_off + 12].try_into().ok()?);
        let a_mask = if header_size >= 56 && bytes.len() >= 56 {
            u32::from_le_bytes(bytes[52..56].try_into().ok()?)
        } else {
            !(r_mask | g_mask | b_mask)
        };
        (pix_off, Some((r_mask, g_mask, b_mask, a_mask)))
    } else if compression == BI_BITFIELDS_VAL {
        return None;
    } else {
        (header_size, None)
    };

    let src_stride = if bit_count == 32 {
        (width_u as usize).checked_mul(4)?
    } else {
        ((width_u as usize).checked_mul(3)?.checked_add(3)?) & !3
    };
    let needed = pixel_offset.checked_add(src_stride.checked_mul(height as usize)?)?;
    if bytes.len() < needed {
        return None;
    }

    let pixels = &bytes[pixel_offset..needed];
    let dst_row_bytes = (width_u as usize).checked_mul(4)?;
    let mut data = vec![0u8; dst_row_bytes.checked_mul(height as usize)?];
    let mut any_nonzero_alpha = bit_count == 24;

    for y in 0..height as usize {
        let src_y = if top_down { y } else { height as usize - 1 - y };
        let src = &pixels[src_y * src_stride..(src_y + 1) * src_stride];
        let dst = &mut data[y * dst_row_bytes..(y + 1) * dst_row_bytes];
        if bit_count == 24 {
            for x in 0..width_u as usize {
                let s = x * 3;
                let d = x * 4;
                dst[d] = src[s + 2];
                dst[d + 1] = src[s + 1];
                dst[d + 2] = src[s];
                dst[d + 3] = 255;
            }
        } else if let Some((rm, gm, bm, am)) = masks {
            for x in 0..width_u as usize {
                let s = x * 4;
                let d = x * 4;
                let px = u32::from_le_bytes([src[s], src[s + 1], src[s + 2], src[s + 3]]);
                let r = extract_masked_channel(px, rm);
                let g = extract_masked_channel(px, gm);
                let b = extract_masked_channel(px, bm);
                let a = if am == 0 {
                    255
                } else {
                    extract_masked_channel(px, am)
                };
                any_nonzero_alpha |= a != 0;
                dst[d] = r;
                dst[d + 1] = g;
                dst[d + 2] = b;
                dst[d + 3] = a;
            }
        } else {
            for x in 0..width_u as usize {
                let i = x * 4;
                let a = src[i + 3];
                any_nonzero_alpha |= a != 0;
                dst[i] = src[i + 2];
                dst[i + 1] = src[i + 1];
                dst[i + 2] = src[i];
                dst[i + 3] = a;
            }
        }
    }

    if !any_nonzero_alpha {
        for px in data.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }

    RgbaImage::new(width_u, height, data).ok()
}

/// Extracts and normalizes an 8-bit channel value from `pixel` under arbitrary bitmask `mask`.
///
/// # Arguments
/// * `pixel` - 32-bit packed pixel value.
/// * `mask` - Channel bitmask (e.g. `0x00FF0000`).
///
/// # Returns
/// * `u8` - Normalized `0..=255` channel value (`0` when `mask == 0`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(extract_masked_channel(0x00AB_0000, 0x00FF_0000), 0xAB);
/// ```
#[cfg(any(windows, test))]
#[inline]
fn extract_masked_channel(pixel: u32, mask: u32) -> u8 {
    if mask == 0 {
        return 0;
    }
    let shift = mask.trailing_zeros();
    let shifted_mask = mask >> shift;
    let raw = (pixel & mask) >> shift;
    if shifted_mask == 0xFF {
        raw as u8
    } else {
        ((u64::from(raw) * 255 + u64::from(shifted_mask / 2)) / u64::from(shifted_mask)).min(255)
            as u8
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riftshot_core::image_buf::RgbaColor;

    fn make_bmp_info_header(width: i32, height: i32, bpp: u16, compression: u32) -> Vec<u8> {
        let mut hdr = vec![0u8; 40];
        hdr[0..4].copy_from_slice(&40u32.to_le_bytes());
        hdr[4..8].copy_from_slice(&width.to_le_bytes());
        hdr[8..12].copy_from_slice(&height.to_le_bytes());
        hdr[12..14].copy_from_slice(&1u16.to_le_bytes());
        hdr[14..16].copy_from_slice(&bpp.to_le_bytes());
        hdr[16..20].copy_from_slice(&compression.to_le_bytes());
        hdr
    }

    #[test]
    fn decode_dib_supports_24bit_padded_rows_bitfields_and_zero_alpha_gdi_bitmaps() {
        // 1. 24-bit bottom-up DIB with width = 3 (row = 9 bytes -> padded to 12 bytes)
        let mut dib24 = make_bmp_info_header(3, 1, 24, 0);
        dib24.extend_from_slice(&[
            10, 20, 30, // px 0: B=10, G=20, R=30
            40, 50, 60, // px 1
            70, 80, 90, // px 2
            0, 0, 0, // 3-byte padding to 12-byte stride
        ]);
        let img24 = decode_dib(&dib24).expect("24-bit DIB");
        assert_eq!(img24.pixel(0, 0), Some(RgbaColor::new(30, 20, 10, 255)));
        assert_eq!(img24.pixel(2, 0), Some(RgbaColor::new(90, 80, 70, 255)));

        // 2. 32-bit BI_BITFIELDS (biSize == 40 + 12-byte RGB masks)
        let mut dib_bf = make_bmp_info_header(1, -1, 32, 3);
        dib_bf.extend_from_slice(&0x00FF_0000u32.to_le_bytes());
        dib_bf.extend_from_slice(&0x0000_FF00u32.to_le_bytes());
        dib_bf.extend_from_slice(&0x0000_00FFu32.to_le_bytes());
        dib_bf.extend_from_slice(&0x0012_3456u32.to_le_bytes()); // alpha = 0 -> normalized to 255
        let img_bf = decode_dib(&dib_bf).expect("32-bit BI_BITFIELDS DIB");
        assert_eq!(
            img_bf.pixel(0, 0),
            Some(RgbaColor::new(0x12, 0x34, 0x56, 255))
        );

        // 3. 32-bit GDI zero-alpha DIB -> normalized to 255 vs real alpha preserved
        let mut dib_zero_a = make_bmp_info_header(1, 1, 32, 0);
        dib_zero_a.extend_from_slice(&[200, 100, 50, 0]);
        let img_zero_a = decode_dib(&dib_zero_a).expect("zero-alpha DIB");
        assert_eq!(
            img_zero_a.pixel(0, 0),
            Some(RgbaColor::new(50, 100, 200, 255))
        );

        let mut dib_real_a = make_bmp_info_header(2, 1, 32, 0);
        dib_real_a.extend_from_slice(&[200, 100, 50, 0, 10, 20, 30, 128]);
        let img_real_a = decode_dib(&dib_real_a).expect("real-alpha DIB");
        assert_eq!(
            img_real_a.pixel(0, 0),
            Some(RgbaColor::new(50, 100, 200, 0))
        );
        assert_eq!(
            img_real_a.pixel(1, 0),
            Some(RgbaColor::new(30, 20, 10, 128))
        );
    }

    #[test]
    fn parse_hdrop_extracts_wide_path_and_temp_pruner_caps_file_count() {
        let mut hdrop = vec![0u8; 20];
        hdrop[0..4].copy_from_slice(&20u32.to_le_bytes());
        hdrop[16..20].copy_from_slice(&1i32.to_le_bytes()); // fWide = 1
        for u in "C:\\Shots\\demo.png".encode_utf16() {
            hdrop.extend_from_slice(&u.to_le_bytes());
        }
        hdrop.extend_from_slice(&[0, 0, 0, 0]);
        assert_eq!(
            parse_hdrop_first_path(&hdrop),
            Some(PathBuf::from("C:\\Shots\\demo.png"))
        );

        let tmp = std::env::temp_dir().join(format!("riftshot-prune-test-{}", std::process::id()));
        let _ = fs::create_dir_all(&tmp);
        for i in 0..6 {
            let p = tmp.join(format!("riftshot-{i:04}.png"));
            fs::write(&p, [i as u8]).unwrap();
        }
        prune_temp_pngs_in_dir(&tmp, 3);
        let remaining = fs::read_dir(&tmp).unwrap().count();
        assert_eq!(remaining, 3);
        let _ = fs::remove_dir_all(&tmp);
    }
}
