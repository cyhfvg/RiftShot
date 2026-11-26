//! Precomputed persistent GDI double-buffers (`OverlayGdiBuffers`) and `ActiveOverlay` session geometry.

use std::ffi::c_void;
use std::mem::size_of;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, GetDC, HBITMAP, HDC, ReleaseDC,
    SelectObject,
};

use super::{OverlayState, WinOverlayAction};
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
    bright_old: *mut c_void,
    pub(super) dimmed_dc: HDC,
    dimmed_bmp: HBITMAP,
    dimmed_old: *mut c_void,
    pub(super) back_dc: HDC,
    back_bmp: HBITMAP,
    back_old: *mut c_void,
}

impl OverlayGdiBuffers {
    /// Builds bright, dimmed, and offscreen double-buffer DIB surfaces once when the overlay opens.
    ///
    /// # Arguments
    /// * `width` - Virtual desktop width in physical pixels.
    /// * `height` - Virtual desktop height in physical pixels.
    /// * `bright_bgra` - Captured desktop top-down BGRA bytes.
    /// * `dimmed_bgra` - Pre-darkened desktop top-down BGRA bytes.
    ///
    /// # Returns
    /// * `Result<Self>` - Ready GDI surface bundle with deterministic `Drop` cleanup.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if GDI DC or DIB allocation fails.
    ///
    /// # Examples
    /// ```ignore
    /// let bufs = OverlayGdiBuffers::create(1920, 1080, &bright, &dimmed)?;
    /// ```
    pub(super) fn create(
        width: i32,
        height: i32,
        bright_bgra: &[u8],
        dimmed_bgra: &[u8],
    ) -> Result<Self> {
        // SAFETY: `GetDC(null)` paired with `ReleaseDC` below.
        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        if screen_dc.is_null() {
            return Err(anyhow!(
                "GetDC(desktop) failed while creating overlay buffers"
            ));
        }

        let make_dib = |src: &[u8]| -> Result<(HDC, HBITMAP, *mut c_void)> {
            // SAFETY: Creating memory DC compatible with desktop screen DC.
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
            // SAFETY: Allocating top-down 32bpp DIB section matching `src` length.
            let bmp = unsafe {
                CreateDIBSection(dc, &bmi, DIB_RGB_COLORS, &mut bits, ptr::null_mut(), 0)
            };
            if bmp.is_null() || bits.is_null() {
                // SAFETY: Clean up DC on failure.
                unsafe { DeleteDC(dc) };
                return Err(anyhow!("CreateDIBSection failed for overlay surface"));
            }
            // SAFETY: `bits` points to `width * height * 4` writable bytes matching `src.len()`.
            unsafe {
                ptr::copy_nonoverlapping(src.as_ptr(), bits.cast::<u8>(), src.len());
            }
            // SAFETY: Selecting `bmp` into `dc`; caller restores `old` before deletion.
            let old = unsafe { SelectObject(dc, bmp) };
            Ok((dc, bmp, old))
        };

        let bright = make_dib(bright_bgra);
        let dimmed = match &bright {
            Ok(_) => make_dib(dimmed_bgra),
            Err(_) => Err(anyhow!("skipped")),
        };

        // SAFETY: Creating offscreen back-buffer DC and bitmap compatible with screen DC.
        let back_dc = unsafe { CreateCompatibleDC(screen_dc) };
        // SAFETY: Creating screen-compatible bitmap of exact virtual desktop dimensions.
        let back_bmp = unsafe { CreateCompatibleBitmap(screen_dc, width, height) };
        // SAFETY: Releasing desktop DC immediately after compatible surfaces are allocated.
        unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };

        let (bright_dc, bright_bmp, bright_old) = match bright {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: Clean up any allocated back buffer handles.
                unsafe {
                    if !back_bmp.is_null() {
                        DeleteObject(back_bmp);
                    }
                    if !back_dc.is_null() {
                        DeleteDC(back_dc);
                    }
                }
                return Err(e);
            }
        };
        let (dimmed_dc, dimmed_bmp, dimmed_old) = match dimmed {
            Ok(v) => v,
            Err(e) => {
                // SAFETY: Clean up bright & back buffer handles.
                unsafe {
                    SelectObject(bright_dc, bright_old);
                    DeleteObject(bright_bmp);
                    DeleteDC(bright_dc);
                    if !back_bmp.is_null() {
                        DeleteObject(back_bmp);
                    }
                    if !back_dc.is_null() {
                        DeleteDC(back_dc);
                    }
                }
                return Err(e);
            }
        };
        if back_dc.is_null() || back_bmp.is_null() {
            // SAFETY: Clean up all handles on failure.
            unsafe {
                SelectObject(bright_dc, bright_old);
                DeleteObject(bright_bmp);
                DeleteDC(bright_dc);
                SelectObject(dimmed_dc, dimmed_old);
                DeleteObject(dimmed_bmp);
                DeleteDC(dimmed_dc);
                if !back_bmp.is_null() {
                    DeleteObject(back_bmp);
                }
                if !back_dc.is_null() {
                    DeleteDC(back_dc);
                }
            }
            return Err(anyhow!(
                "CreateCompatibleBitmap failed for overlay back buffer"
            ));
        }

        // SAFETY: Selecting `back_bmp` into `back_dc`; restored in `Drop`.
        let back_old = unsafe { SelectObject(back_dc, back_bmp) };
        Ok(Self {
            width,
            height,
            bright_dc,
            bright_bmp,
            bright_old,
            dimmed_dc,
            dimmed_bmp,
            dimmed_old,
            back_dc,
            back_bmp,
            back_old,
        })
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
        result: Option<(RgbaImage, WinOverlayAction)>,
    },
}

/// Mutable session state held while the full-desktop selection overlay is open.
pub(super) struct ActiveOverlay {
    pub(super) hwnd: HWND,
    pub(super) state: OverlayState,
    pub(super) framebuffer: RgbaImage,
    pub(super) monitors: Vec<MonitorInfo>,
    pub(super) vbounds: VirtualDesktopBounds,
    pub(super) default_action: WinOverlayAction,
    pub(super) buffers: OverlayGdiBuffers,
    pub(super) hovered_btn: Option<OverlayToolbarButtonKind>,
    pub(super) pressed_btn: Option<OverlayToolbarButtonKind>,
    pub(super) copied_hex_hint: Option<String>,
    pub(super) mode: OverlayCompletionMode,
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
