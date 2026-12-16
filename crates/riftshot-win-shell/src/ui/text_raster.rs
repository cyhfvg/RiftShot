//! Native Win32 GDI antialiased system-font text rasterizer (with CJK font-linking) for `riftshot-core`.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use riftshot_core::annotate::RasterTextBitmap;
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::{
    ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, DEFAULT_CHARSET, DEFAULT_PITCH,
    DIB_RGB_COLORS, DT_CALCRECT, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, DeleteDC, DeleteObject,
    DrawTextW, FF_SWISS, FW_BOLD, GetDC, OUT_DEFAULT_PRECIS, ReleaseDC, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};

use crate::screen::to_wide_null;

/// Rasterizes arbitrary UTF-8 text (including CJK and multi-line callouts) via native Win32 GDI
/// into a straight-alpha [`RasterTextBitmap`] for crisp burn-in inside `riftshot-core`.
///
/// Draws antialiased white glyphs onto a black 32bpp DIB using the chosen `font_family` (falling
/// back to `Segoe UI` with automatic Windows font-linking to `Microsoft YaHei UI` / CJK system
/// fonts), then converts luminance to alpha so the resulting RGBA bitmap composites cleanly over
/// any background color.
///
/// # Arguments
/// * `text` - UTF-8 annotation text (supports `\n` and `\r\n` line breaks).
/// * `font_family` - Optional Win32 font family name (`None` or empty uses `"Segoe UI"`).
/// * `font_size` - Desired character height in pixels (`>= 8.0`).
/// * `color` - Foreground text ink color.
///
/// # Returns
/// * `Option<RasterTextBitmap>` - Rasterized straight-alpha RGBA bitmap, or `None` if text is empty or GDI fails.
///
/// # Errors / Exceptions
/// * None. Falls back to `None` so `riftshot-core` can use its built-in stroke font.
///
/// # Examples
/// ```ignore
/// let bmp = rasterize_text_gdi("标注 Step 1", Some("Microsoft YaHei UI"), 20.0, RgbaColor::rgb(235, 55, 50));
/// ```
#[must_use]
pub fn rasterize_text_gdi(
    text: &str,
    font_family: Option<&str>,
    font_size: f32,
    color: RgbaColor,
) -> Option<RasterTextBitmap> {
    let normalized = text.replace("\r\n", "\n");
    if normalized.trim().is_empty() {
        return None;
    }
    let wide: Vec<u16> = normalized.encode_utf16().collect();
    if wide.is_empty() {
        return None;
    }

    // SAFETY: `GetDC(null)` paired with `ReleaseDC`; `CreateCompatibleDC` paired with `DeleteDC`.
    let screen_dc = unsafe { GetDC(ptr::null_mut()) };
    if screen_dc.is_null() {
        return None;
    }
    // SAFETY: `screen_dc` is valid.
    let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
    if mem_dc.is_null() {
        // SAFETY: Releases `screen_dc`.
        unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
        return None;
    }

    let chosen_face = font_family
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("Segoe UI");
    let face = to_wide_null(chosen_face);
    let px_h = -(font_size.round().clamp(8.0, 200.0) as i32);
    // SAFETY: `face` is NUL-terminated UTF-16; `ANTIALIASED_QUALITY` produces clean grayscale alpha.
    let font = unsafe {
        CreateFontW(
            px_h,
            0,
            0,
            0,
            FW_BOLD as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            ANTIALIASED_QUALITY as u32,
            (DEFAULT_PITCH | FF_SWISS) as u32,
            face.as_ptr(),
        )
    };
    if font.is_null() {
        // SAFETY: Clean up DCs.
        unsafe {
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
        return None;
    }

    // SAFETY: Selecting `font` into `mem_dc`; restored before deletion.
    let old_font = unsafe { SelectObject(mem_dc, font) };

    let mut measure_rc = RECT {
        left: 0,
        top: 0,
        right: 2048,
        bottom: 0,
    };
    // SAFETY: `wide` slice and `measure_rc` are valid for `DT_CALCRECT`.
    unsafe {
        DrawTextW(
            mem_dc,
            wide.as_ptr(),
            wide.len() as i32,
            &mut measure_rc,
            DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
        );
    }

    let bmp_w = (measure_rc.right - measure_rc.left + 8).clamp(2, 2048) as u32;
    let bmp_h = (measure_rc.bottom - measure_rc.top + 6).clamp(2, 2048) as u32;

    // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = bmp_w as i32;
    bmi.bmiHeader.biHeight = -(bmp_h as i32);
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;

    let mut bits_ptr: *mut c_void = ptr::null_mut();
    // SAFETY: Creating a top-down 32bpp DIB section on `mem_dc`.
    let hbmp = unsafe {
        CreateDIBSection(
            mem_dc,
            &bmi,
            DIB_RGB_COLORS,
            &mut bits_ptr,
            ptr::null_mut(),
            0,
        )
    };
    if hbmp.is_null() || bits_ptr.is_null() {
        // SAFETY: Clean up font and DCs.
        unsafe {
            SelectObject(mem_dc, old_font);
            DeleteObject(font);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }
        return None;
    }

    // SAFETY: Selecting `hbmp` into `mem_dc`. GDI text on a 32bpp DIB blends against
    // the destination alpha. A zeroed buffer (alpha 0) drops the glyphs, so the
    // background is opaque black (`0xFF000000` in BGRA) before `DrawTextW`.
    let old_bmp = unsafe { SelectObject(mem_dc, hbmp) };
    let byte_len = (bmp_w as usize) * (bmp_h as usize) * 4;
    let pixel_count = (bmp_w as usize) * (bmp_h as usize);
    // SAFETY: `bits_ptr` points to `pixel_count` writable BGRA pixels owned by `hbmp`.
    unsafe {
        let pixels = std::slice::from_raw_parts_mut(bits_ptr.cast::<u32>(), pixel_count);
        pixels.fill(0xFF00_0000);
        SetBkMode(mem_dc, TRANSPARENT as i32);
        SetTextColor(mem_dc, 0x00FF_FFFF); // Pure white glyphs over black background
        let mut draw_rc = RECT {
            left: 4,
            top: 2,
            right: bmp_w as i32 - 2,
            bottom: bmp_h as i32,
        };
        DrawTextW(
            mem_dc,
            wide.as_ptr(),
            wide.len() as i32,
            &mut draw_rc,
            DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
        );
    }

    let mut rgba = Vec::with_capacity(byte_len);
    // SAFETY: `bits_ptr` remains valid until `hbmp` is deleted below.
    let src = unsafe { std::slice::from_raw_parts(bits_ptr.cast::<u8>(), byte_len) };
    let alpha_scale = u16::from(color.a);
    for px in src.chunks_exact(4) {
        let cov = u16::from(px[0]).max(u16::from(px[1])).max(u16::from(px[2]));
        let a = ((cov * alpha_scale + 127) / 255) as u8;
        rgba.extend_from_slice(&[color.r, color.g, color.b, a]);
    }

    // SAFETY: Restoring original GDI selections and freeing every allocated GDI object.
    unsafe {
        SelectObject(mem_dc, old_bmp);
        SelectObject(mem_dc, old_font);
        DeleteObject(hbmp);
        DeleteObject(font);
        DeleteDC(mem_dc);
        ReleaseDC(ptr::null_mut(), screen_dc);
    }

    Some(RasterTextBitmap {
        width: bmp_w,
        height: bmp_h,
        rgba: std::sync::Arc::from(rgba),
    })
}
