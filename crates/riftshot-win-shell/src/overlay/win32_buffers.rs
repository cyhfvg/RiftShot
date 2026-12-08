//! Precomputed persistent GDI double-buffers (`OverlayGdiBuffers`) and `ActiveOverlay` session geometry.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::capture_math::{LogicalRect, PhysicalRect, clamp_physical_rect};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleBitmap,
    CreateCompatibleDC, CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP,
    HDC, ReleaseDC, SRCCOPY, SelectObject,
};

use super::{OverlayPickMode, OverlayState, WinOverlayAction};
use crate::screen::{MonitorInfo, VirtualDesktopBounds, WINDOWS_BASE_DPI};
use crate::ui::{
    OverlayToolbarButtonKind, OverlayToolbarLayout, UiRect, compute_overlay_toolbar_layout,
};

/// Precomputed persistent GDI device contexts for instant, flicker-free overlay compositing.
pub(super) struct OverlayGdiBuffers {
    pub(super) width: i32,
    pub(super) height: i32,
    pub(super) bright_dc: HDC,
    bright_bmp: HBITMAP,
    bright_bits: *mut u8,
    bright_old: *mut c_void,
    pub(super) dimmed_dc: HDC,
    dimmed_bmp: HBITMAP,
    dimmed_old: *mut c_void,
    pub(super) back_dc: HDC,
    back_bmp: HBITMAP,
    back_old: *mut c_void,
}

impl OverlayGdiBuffers {
    /// Captures the virtual desktop straight into the bright DIB and darkens those pixels into the dimmed DIB.
    ///
    /// # Arguments
    /// * `origin_x` - Virtual screen left edge in physical pixels.
    /// * `origin_y` - Virtual screen top edge in physical pixels.
    /// * `width` - Capture width in physical pixels.
    /// * `height` - Capture height in physical pixels.
    ///
    /// # Returns
    /// * `Result<Self>` - Bright, dimmed, and back-buffer surfaces. No full-desktop RGBA copy is allocated.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when the size is empty, GDI allocation fails, or `BitBlt` fails.
    ///
    /// # Examples
    /// ```ignore
    /// let bufs = OverlayGdiBuffers::capture(0, 0, 1920, 1080)?;
    /// ```
    pub(super) fn capture(origin_x: i32, origin_y: i32, width: i32, height: i32) -> Result<Self> {
        if width <= 0 || height <= 0 {
            return Err(anyhow!("capture dimensions must be non-zero"));
        }
        let byte_len = (width as usize)
            .checked_mul(height as usize)
            .and_then(|n| n.checked_mul(4))
            .ok_or_else(|| anyhow!("overlay capture is too large"))?;

        // SAFETY: `GetDC(null)` is paired with `ReleaseDC` on every path below.
        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        if screen_dc.is_null() {
            return Err(anyhow!(
                "GetDC(desktop) failed while creating overlay buffers"
            ));
        }

        let bright = alloc_top_down_dib(screen_dc, width, height);
        let (bright_dc, bright_bmp, bright_old, bright_bits) = match bright {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: Releasing the desktop DC acquired above.
                unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
                return Err(e);
            }
        };
        // SAFETY: Both DCs are valid. `CAPTUREBLT` includes layered windows.
        let blt_ok = unsafe {
            BitBlt(
                bright_dc,
                0,
                0,
                width,
                height,
                screen_dc,
                origin_x,
                origin_y,
                SRCCOPY | CAPTUREBLT,
            )
        };
        if blt_ok == 0 {
            release_surface(bright_dc, bright_bmp, bright_old);
            // SAFETY: Releasing the desktop DC acquired above.
            unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
            return Err(anyhow!("BitBlt desktop capture failed"));
        }

        let dimmed = alloc_top_down_dib(screen_dc, width, height);
        let (dimmed_dc, dimmed_bmp, dimmed_old, dimmed_bits) = match dimmed {
            Ok(v) => v,
            Err(e) => {
                release_surface(bright_dc, bright_bmp, bright_old);
                // SAFETY: Releasing the desktop DC acquired above.
                unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
                return Err(e);
            }
        };

        // SAFETY: Both pointers address `byte_len` bytes owned by the DIB sections.
        unsafe {
            let src = std::slice::from_raw_parts_mut(bright_bits, byte_len);
            let dst = std::slice::from_raw_parts_mut(dimmed_bits, byte_len);
            for (px, out) in src.chunks_exact_mut(4).zip(dst.chunks_exact_mut(4)) {
                px[3] = 255;
                // 141 / 256 ≈ 0.55, the same scrim as `dim_bgra_pixels`.
                out[0] = ((u16::from(px[0]) * 141) >> 8) as u8;
                out[1] = ((u16::from(px[1]) * 141) >> 8) as u8;
                out[2] = ((u16::from(px[2]) * 141) >> 8) as u8;
                out[3] = 255;
            }
        }

        // SAFETY: Back buffer is compatible with the desktop DC.
        let back_dc = unsafe { CreateCompatibleDC(screen_dc) };
        // SAFETY: `screen_dc` is the live desktop DC; size matches the capture.
        let back_bmp = unsafe { CreateCompatibleBitmap(screen_dc, width, height) };
        // SAFETY: Desktop DC is no longer needed.
        unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
        if back_dc.is_null() || back_bmp.is_null() {
            release_surface(bright_dc, bright_bmp, bright_old);
            release_surface(dimmed_dc, dimmed_bmp, dimmed_old);
            if !back_bmp.is_null() {
                // SAFETY: Deleting the bitmap allocated above.
                unsafe { DeleteObject(back_bmp) };
            }
            if !back_dc.is_null() {
                // SAFETY: Deleting the DC allocated above.
                unsafe { DeleteDC(back_dc) };
            }
            return Err(anyhow!(
                "CreateCompatibleBitmap failed for overlay back buffer"
            ));
        }
        // SAFETY: Restored in `Drop`.
        let back_old = unsafe { SelectObject(back_dc, back_bmp) };
        Ok(Self {
            width,
            height,
            bright_dc,
            bright_bmp,
            bright_old,
            bright_bits,
            dimmed_dc,
            dimmed_bmp,
            dimmed_old,
            back_dc,
            back_bmp,
            back_old,
        })
    }

    /// Reads one captured pixel as RGBA. Capture forces alpha to opaque.
    ///
    /// # Arguments
    /// * `&self` - Captured overlay surfaces.
    /// * `x` - Pixel column. Negative values are outside the capture.
    /// * `y` - Pixel row. Negative values are outside the capture.
    ///
    /// # Returns
    /// * `Option<RgbaColor>` - The pixel, or `None` when `(x, y)` is outside the capture.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let color = buffers.rgba_at(0, 0);
    /// ```
    pub(super) fn rgba_at(&self, x: i32, y: i32) -> Option<RgbaColor> {
        if x < 0 || y < 0 || x >= self.width || y >= self.height {
            return None;
        }
        let i = ((y as usize) * (self.width as usize) + (x as usize)) * 4;
        // SAFETY: `bright_bits` stays valid until this buffer is dropped, and `i` is in range.
        let px = unsafe { std::slice::from_raw_parts(self.bright_bits.add(i), 4) };
        Some(RgbaColor::new(px[2], px[1], px[0], px[3]))
    }

    /// Crops the bright capture into a new RGBA image. Only the selected rectangle is allocated.
    ///
    /// # Arguments
    /// * `&self` - Captured overlay surfaces.
    /// * `rect` - Physical crop rectangle in capture pixels.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Cropped RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptySelection`] or [`riftshot_core::error::CoreError::CropOutOfBounds`].
    /// * Returns [`riftshot_core::error::CoreError::InvalidDimensions`] if the cropped byte length is rejected.
    ///
    /// # Examples
    /// ```ignore
    /// let cropped = buffers.crop_rgba(rect)?;
    /// ```
    pub(super) fn crop_rgba(&self, rect: PhysicalRect) -> CoreResult<RgbaImage> {
        let clamped = clamp_physical_rect(rect, self.width as u32, self.height as u32)?;
        let dst_row = (clamped.width as usize) * 4;
        let mut out = vec![0u8; dst_row * (clamped.height as usize)];
        let src_stride = (self.width as usize) * 4;
        for row in 0..clamped.height {
            let src_off = ((clamped.y + row) as usize) * src_stride + (clamped.x as usize) * 4;
            let dst_off = (row as usize) * dst_row;
            // SAFETY: `src_off` and `dst_off` stay inside the capture and the crop buffer.
            let src = unsafe { std::slice::from_raw_parts(self.bright_bits.add(src_off), dst_row) };
            let dst = &mut out[dst_off..dst_off + dst_row];
            for (px, rgba) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
                rgba[0] = px[2];
                rgba[1] = px[1];
                rgba[2] = px[0];
                rgba[3] = px[3];
            }
        }
        RgbaImage::new(clamped.width, clamped.height, out)
    }
}

/// Allocates a top-down 32bpp DIB and selects it into a memory DC.
///
/// # Arguments
/// * `screen_dc` - Desktop DC used as the compatibility source.
/// * `width` - Bitmap width in pixels.
/// * `height` - Bitmap height in pixels.
///
/// # Returns
/// * `Result<(HDC, HBITMAP, *mut c_void, *mut u8)>` - Memory DC, bitmap, previous selection, and pixel pointer.
///
/// # Errors / Exceptions
/// * Returns an error when the memory DC or DIB section cannot be created.
///
/// # Examples
/// ```ignore
/// let (dc, bmp, old, bits) = alloc_top_down_dib(screen_dc, 1920, 1080)?;
/// ```
fn alloc_top_down_dib(
    screen_dc: HDC,
    width: i32,
    height: i32,
) -> Result<(HDC, HBITMAP, *mut c_void, *mut u8)> {
    // SAFETY: `screen_dc` is a live desktop DC owned by the caller.
    let dc = unsafe { CreateCompatibleDC(screen_dc) };
    if dc.is_null() {
        return Err(anyhow!("CreateCompatibleDC failed for overlay DIB"));
    }
    // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
    let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bmi.bmiHeader.biWidth = width;
    bmi.bmiHeader.biHeight = -height;
    bmi.bmiHeader.biPlanes = 1;
    bmi.bmiHeader.biBitCount = 32;
    bmi.bmiHeader.biCompression = BI_RGB;
    let mut bits: *mut c_void = ptr::null_mut();
    // SAFETY: `bmi` describes a top-down 32bpp surface. `bits` receives its address.
    let bmp = unsafe { CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0) };
    if bmp.is_null() || bits.is_null() {
        // SAFETY: Deleting the DC allocated above.
        unsafe { DeleteDC(dc) };
        return Err(anyhow!("CreateDIBSection failed for overlay surface"));
    }
    // SAFETY: Selecting `bmp` into `dc`. The caller restores `old` before deletion.
    let old = unsafe { SelectObject(dc, bmp) };
    Ok((dc, bmp, old, bits.cast()))
}

/// Restores a memory DC selection and deletes the DC and bitmap.
///
/// # Arguments
/// * `dc` - Memory DC. Null is ignored.
/// * `bmp` - Bitmap that was selected into `dc`. Null is ignored.
/// * `old` - Object previously selected into `dc`. Null skips the restore.
///
/// # Returns
/// * `()` - GDI handles are released.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// release_surface(dc, bmp, old);
/// ```
fn release_surface(dc: HDC, bmp: HBITMAP, old: *mut c_void) {
    // SAFETY: Handles were allocated by `alloc_top_down_dib` and are not used again.
    unsafe {
        if !dc.is_null() && !old.is_null() {
            SelectObject(dc, old);
        }
        if !bmp.is_null() {
            DeleteObject(bmp);
        }
        if !dc.is_null() {
            DeleteDC(dc);
        }
    }
}

impl Drop for OverlayGdiBuffers {
    /// Deterministically restores and destroys all GDI handles allocated for the overlay session.
    ///
    /// # Arguments
    /// * `&mut self` - Buffer bundle being dropped.
    ///
    /// # Returns
    /// * `()` - Frees GDI DCs and bitmaps.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// drop(buffers);
    /// ```
    fn drop(&mut self) {
        // SAFETY: Restoring original GDI bitmap selections and deleting owned handles.
        unsafe {
            SelectObject(self.bright_dc, self.bright_old);
            DeleteObject(self.bright_bmp);
            DeleteDC(self.bright_dc);

            SelectObject(self.dimmed_dc, self.dimmed_old);
            DeleteObject(self.dimmed_bmp);
            DeleteDC(self.dimmed_dc);

            SelectObject(self.back_dc, self.back_old);
            DeleteObject(self.back_bmp);
            DeleteDC(self.back_dc);
        }
    }
}

/// Completion routing mode for an active Win32 capture overlay session.
pub(super) enum OverlayCompletionMode {
    /// Modeless tray coordinator callback (invokes `tray::win32` handlers on close).
    Coordinator { restore_stitcher_on_cancel: bool },
    /// Local synchronous loop (`run_selection_overlay`) without calling `PostQuitMessage`.
    Synchronous {
        done: bool,
        result: Option<(RgbaImage, WinOverlayAction, LogicalRect)>,
    },
}

/// Mutable session state held while the full-desktop selection overlay is open.
pub(super) struct ActiveOverlay {
    pub(super) hwnd: HWND,
    pub(super) state: OverlayState,
    pub(super) monitors: Vec<MonitorInfo>,
    pub(super) vbounds: VirtualDesktopBounds,
    pub(super) default_action: WinOverlayAction,
    pub(super) buffers: OverlayGdiBuffers,
    pub(super) hovered_btn: Option<OverlayToolbarButtonKind>,
    pub(super) pressed_btn: Option<OverlayToolbarButtonKind>,
    pub(super) copied_hex_hint: Option<String>,
    pub(super) mode: OverlayCompletionMode,
    pub(super) pick_mode: OverlayPickMode,
    pub(super) pick_armed: bool,
    pub(super) pick_locked: bool,
}

impl ActiveOverlay {
    /// Converts virtual-desktop selection geometry into overlay client integer [`UiRect`].
    ///
    /// # Arguments
    /// * `&self` - Active overlay reference.
    ///
    /// # Returns
    /// * `Option<UiRect>` - Selection rect in overlay client pixels, if valid (`>= 4×4`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if let Some(r) = ov.selection_client_rect() { ... }
    /// ```
    pub(super) fn selection_client_rect(&self) -> Option<UiRect> {
        let s = self.state.selection()?;
        if s.width < 1.0 || s.height < 1.0 {
            return None;
        }
        let x = (s.x - self.state.display().origin_x).round() as i32;
        let y = (s.y - self.state.display().origin_y).round() as i32;
        let w = s.width.round().max(1.0) as i32;
        let h = s.height.round().max(1.0) as i32;
        Some(UiRect::new(x, y, w, h))
    }

    /// Finds the monitor bounds (in overlay client coordinates) and effective DPI containing `(client_x, client_y)`.
    ///
    /// # Arguments
    /// * `&self` - Active overlay reference.
    /// * `client_x` - Reference X in overlay client coordinates.
    /// * `client_y` - Reference Y in overlay client coordinates.
    ///
    /// # Returns
    /// * `(UiRect, u32)` - `(monitor_client_bounds, monitor_dpi)`.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to full virtual desktop bounds and `96` DPI.
    ///
    /// # Examples
    /// ```ignore
    /// let (bounds, dpi) = ov.monitor_bounds_and_dpi_at(500, 400);
    /// ```
    pub(super) fn monitor_bounds_and_dpi_at(&self, client_x: i32, client_y: i32) -> (UiRect, u32) {
        let phys_x = self.vbounds.x.saturating_add(client_x);
        let phys_y = self.vbounds.y.saturating_add(client_y);
        let matched = self
            .monitors
            .iter()
            .find(|m| {
                phys_x >= m.physical_x
                    && phys_x < m.physical_x.saturating_add(m.physical_width as i32)
                    && phys_y >= m.physical_y
                    && phys_y < m.physical_y.saturating_add(m.physical_height as i32)
            })
            .or_else(|| self.monitors.iter().find(|m| m.is_primary))
            .or_else(|| self.monitors.first());

        if let Some(m) = matched {
            let rect = UiRect::new(
                m.physical_x.saturating_sub(self.vbounds.x),
                m.physical_y.saturating_sub(self.vbounds.y),
                m.physical_width as i32,
                m.physical_height as i32,
            );
            let dpi = (m.geometry.scale_factor * f64::from(WINDOWS_BASE_DPI))
                .round()
                .clamp(96.0, 384.0) as u32;
            (rect, dpi)
        } else {
            (
                UiRect::new(0, 0, self.vbounds.width as i32, self.vbounds.height as i32),
                WINDOWS_BASE_DPI,
            )
        }
    }

    /// Computes the current floating action toolbar layout when a valid selection exists and no drag is active.
    ///
    /// # Arguments
    /// * `&self` - Active overlay reference.
    ///
    /// # Returns
    /// * `Option<(OverlayToolbarLayout, u32)>` - Toolbar geometry and monitor DPI, or `None` when hidden.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if let Some((bar, dpi)) = ov.toolbar_layout() { ... }
    /// ```
    pub(super) fn toolbar_layout(&self) -> Option<(OverlayToolbarLayout, u32)> {
        if !self.state.has_valid_selection() || self.state.is_dragging() {
            return None;
        }
        let sel = self.selection_client_rect()?;
        let cx = sel.x + sel.width / 2;
        let cy = sel.y + sel.height / 2;
        let (mon_bounds, dpi) = self.monitor_bounds_and_dpi_at(cx, cy);
        let layout = compute_overlay_toolbar_layout(sel, mon_bounds, self.default_action, dpi);
        Some((layout, dpi))
    }
}
