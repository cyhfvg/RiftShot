//! Multi-DPI Windows application icon loader (`HICON` and `RgbaImage`) backed by embedded `riftshot-core` PNGs.

use riftshot_core::error::CoreResult;
use riftshot_core::icons::decode_windows_icon;
use riftshot_core::image_buf::RgbaImage;

/// Decodes and scales an embedded Windows icon to exact `(size_px × size_px)` RGBA8 pixels for hero UI rendering.
///
/// # Arguments
/// * `size_px` - Target icon width and height in physical pixels (`>= 8`).
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Exact-sized RGBA8 icon bitmap.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError`] only if embedded PNG decoding fails.
///
/// # Examples
/// ```
/// use riftshot_win_shell::icons::load_icon_rgba;
///
/// let img = load_icon_rgba(64).unwrap();
/// assert_eq!((img.width(), img.height()), (64, 64));
/// ```
pub fn load_icon_rgba(size_px: u32) -> CoreResult<RgbaImage> {
    let clamped = size_px.clamp(8, 256);
    let decoded = decode_windows_icon(clamped)?;
    if decoded.width() == clamped && decoded.height() == clamped {
        Ok(decoded)
    } else {
        decoded.resize_bilinear(clamped, clamped)
    }
}

/// Native Win32 32-bit ARGB `HICON` creation, per-DPI handle caching, and window icon attachment.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateBitmap, CreateDIBSection, DIB_RGB_COLORS,
        DeleteObject, GetDC, ReleaseDC,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateIconIndirect, DestroyIcon, HICON, ICON_BIG, ICON_SMALL, ICONINFO, IDI_APPLICATION,
        LoadIconW, SendMessageW, WM_SETICON,
    };

    use super::load_icon_rgba;
    use crate::ui::scale_for_dpi;

    thread_local! {
        static ICON_CACHE: RefCell<HashMap<u32, HICON>> = RefCell::new(HashMap::new());
    }

    /// Returns a cached 32-bit alpha `HICON` rendered at `size_px` physical pixels.
    ///
    /// Falls back safely to Win32 `IDI_APPLICATION` if GDI allocation fails.
    ///
    /// # Arguments
    /// * `size_px` - Desired icon width/height in pixels (e.g. `16`, `20`, `24`, `32`, `48`, `64`).
    ///
    /// # Returns
    /// * `HICON` - Cached icon handle valid until [`destroy_cached_icons`] is called.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to `IDI_APPLICATION`.
    ///
    /// # Examples
    /// ```ignore
    /// let tray_icon = get_or_create_hicon(24);
    /// ```
    #[must_use]
    pub fn get_or_create_hicon(size_px: u32) -> HICON {
        let key = size_px.clamp(16, 256);
        if let Some(cached) = ICON_CACHE.with(|slot| slot.borrow().get(&key).copied())
            && !cached.is_null()
        {
            return cached;
        }
        let created = create_alpha_hicon(key).unwrap_or_else(|| {
            // SAFETY: Standard fallback system icon.
            unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) }
        });
        if !created.is_null() {
            ICON_CACHE.with(|slot| {
                slot.borrow_mut().insert(key, created);
            });
        }
        created
    }

    /// Attaches DPI-appropriate `ICON_SMALL` (`16pt`) and `ICON_BIG` (`32pt`) `RiftShot` icons to `hwnd`.
    ///
    /// # Arguments
    /// * `hwnd` - Target top-level Win32 window handle.
    /// * `dpi` - Effective DPI of `hwnd`.
    ///
    /// # Returns
    /// * `()` - Sends `WM_SETICON` for both small and big icon slots.
    ///
    /// # Safety
    /// * `hwnd` must be null or a valid live Win32 `HWND` on the current thread.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a newly created top-level window.
    /// unsafe { apply_window_icons(hwnd, dpi) };
    /// ```
    pub unsafe fn apply_window_icons(hwnd: HWND, dpi: u32) {
        if hwnd.is_null() {
            return;
        }
        let small_px = scale_for_dpi(16, dpi).clamp(16, 64) as u32;
        let big_px = scale_for_dpi(32, dpi).clamp(32, 128) as u32;
        let h_small = get_or_create_hicon(small_px);
        let h_big = get_or_create_hicon(big_px);
        // SAFETY: Caller guarantees `hwnd` is a valid live window handle.
        unsafe {
            if !h_small.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_SMALL as WPARAM, h_small as LPARAM);
            }
            if !h_big.is_null() {
                SendMessageW(hwnd, WM_SETICON, ICON_BIG as WPARAM, h_big as LPARAM);
            }
        }
    }

    /// Destroys all cached `HICON` handles during clean application shutdown.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Releases GDI/User32 icon resources.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// destroy_cached_icons();
    /// ```
    pub fn destroy_cached_icons() {
        let handles: Vec<HICON> =
            ICON_CACHE.with(|slot| slot.borrow_mut().drain().map(|(_, h)| h).collect());
        for h in handles {
            if !h.is_null() {
                // SAFETY: `h` was created by `CreateIconIndirect` (or is a shared system icon where `DestroyIcon` is a safe no-op).
                unsafe {
                    DestroyIcon(h);
                }
            }
        }
    }

    /// Creates a true 32bpp straight-BGRA alpha `HICON` from the embedded PNG icon for `size_px`.
    ///
    /// # Arguments
    /// * `size_px` - Icon width/height in physical pixels.
    ///
    /// # Returns
    /// * `Option<HICON>` - Newly allocated `HICON`, or `None` on GDI failure.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let icon = create_alpha_hicon(32);
    /// ```
    fn create_alpha_hicon(size_px: u32) -> Option<HICON> {
        let img = load_icon_rgba(size_px).ok()?;
        let w = img.width() as i32;
        let h = img.height() as i32;

        // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = w;
        bmi.bmiHeader.biHeight = -h; // top-down
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        // SAFETY: `GetDC(null)` paired with `ReleaseDC`.
        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        if screen_dc.is_null() {
            return None;
        }
        let mut bits_ptr: *mut c_void = ptr::null_mut();
        // SAFETY: Allocating 32bpp DIB section for ARGB color plane.
        let color_bmp = unsafe {
            CreateDIBSection(
                screen_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                ptr::null_mut(),
                0,
            )
        };
        // SAFETY: Release screen DC immediately.
        unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
        if color_bmp.is_null() || bits_ptr.is_null() {
            if !color_bmp.is_null() {
                // SAFETY: Free partial bitmap.
                unsafe { DeleteObject(color_bmp) };
            }
            return None;
        }

        let byte_len = (w as usize) * (h as usize) * 4;
        // SAFETY: `bits_ptr` points to `byte_len` writable bytes owned by `color_bmp`.
        let dst = unsafe { std::slice::from_raw_parts_mut(bits_ptr.cast::<u8>(), byte_len) };
        for (d, s) in dst.chunks_exact_mut(4).zip(img.as_bytes().chunks_exact(4)) {
            d[0] = s[2]; // B
            d[1] = s[1]; // G
            d[2] = s[0]; // R
            d[3] = s[3]; // A
        }

        // 1bpp AND mask (all 0s when 32bpp alpha channel is present)
        let mask_stride = ((w + 15) / 16 * 2) as usize;
        let mask_bytes = vec![0u8; mask_stride * (h as usize)];
        // SAFETY: Creating monochrome mask bitmap from valid `mask_bytes`.
        let mask_bmp = unsafe { CreateBitmap(w, h, 1, 1, mask_bytes.as_ptr().cast()) };
        if mask_bmp.is_null() {
            // SAFETY: Clean up `color_bmp`.
            unsafe { DeleteObject(color_bmp) };
            return None;
        }

        let icon_info = ICONINFO {
            fIcon: 1,
            xHotspot: 0,
            yHotspot: 0,
            hbmMask: mask_bmp,
            hbmColor: color_bmp,
        };
        // SAFETY: `CreateIconIndirect` copies both bitmaps internally; caller must still delete `mask_bmp` & `color_bmp`.
        let hicon = unsafe { CreateIconIndirect(&icon_info) };
        // SAFETY: Releasing temporary bitmaps after `CreateIconIndirect`.
        unsafe {
            DeleteObject(mask_bmp);
            DeleteObject(color_bmp);
        }
        if hicon.is_null() { None } else { Some(hicon) }
    }
}
