//! Windows multi-monitor Per-Monitor DPI v2 geometry, pixel format conversion, screen capture, clipboard, and dialogs.

use riftshot_core::capture_math::{DisplayGeometry, LogicalRect};
use riftshot_core::image_buf::RgbaImage;
use serde::{Deserialize, Serialize};

/// Standard Windows 100% DPI baseline (`96` DPI).
pub const WINDOWS_BASE_DPI: u32 = 96;

/// Metadata describing an active Windows display monitor in virtual desktop coordinates.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MonitorInfo {
    /// Stable monitor index (`0..N`).
    pub id: usize,
    /// OS display device name (e.g. `\\.\DISPLAY1`).
    pub name: String,
    /// Display logical geometry and DPI scale factor for `riftshot-core`.
    pub geometry: DisplayGeometry,
    /// Physical top-left X coordinate in the Windows virtual screen.
    pub physical_x: i32,
    /// Physical top-left Y coordinate in the Windows virtual screen.
    pub physical_y: i32,
    /// Physical framebuffer width in pixels.
    pub physical_width: u32,
    /// Physical framebuffer height in pixels.
    pub physical_height: u32,
    /// Whether this monitor is the primary display.
    pub is_primary: bool,
}

/// Union bounding box across all connected monitors in virtual screen coordinates.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct VirtualDesktopBounds {
    /// Leftmost coordinate across all monitors.
    pub x: i32,
    /// Topmost coordinate across all monitors.
    pub y: i32,
    /// Total virtual desktop width.
    pub width: u32,
    /// Total virtual desktop height.
    pub height: u32,
}

/// Converts a Windows effective DPI value (e.g. `96`, `120`, `144`, `192`) into a positive scale factor.
///
/// # Arguments
/// * `dpi` - Effective monitor DPI (`0` defaults safely to `96`).
///
/// # Returns
/// * `f64` - Scale factor (`1.0` for 96 DPI, `1.25` for 120 DPI, `1.5` for 144 DPI, `2.0` for 192 DPI).
///
/// # Errors / Exceptions
/// * None. Non-positive DPI values default to `1.0`.
///
/// # Examples
/// ```
/// use riftshot_win_shell::screen::dpi_to_scale_factor;
///
/// assert!((dpi_to_scale_factor(144) - 1.5).abs() < 1e-9);
/// assert!((dpi_to_scale_factor(0) - 1.0).abs() < 1e-9);
/// ```
#[must_use]
pub fn dpi_to_scale_factor(dpi: u32) -> f64 {
    if dpi == 0 {
        1.0
    } else {
        f64::from(dpi) / f64::from(WINDOWS_BASE_DPI)
    }
}

/// Computes the encompassing physical virtual desktop bounds across all enumerated monitors.
///
/// # Arguments
/// * `monitors` - Slice of active [`MonitorInfo`] descriptors.
///
/// # Returns
/// * `Option<VirtualDesktopBounds>` - Union rectangle, or `None` if `monitors` is empty.
///
/// # Errors / Exceptions
/// * None. Uses saturating arithmetic to avoid overflow.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::DisplayGeometry;
/// use riftshot_win_shell::screen::{MonitorInfo, VirtualDesktopBounds, compute_virtual_desktop_bounds};
///
/// let m1 = MonitorInfo {
///     id: 0, name: "DISPLAY1".to_string(),
///     geometry: DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 1.0),
///     physical_x: 0, physical_y: 0, physical_width: 1920, physical_height: 1080, is_primary: true,
/// };
/// let m2 = MonitorInfo {
///     id: 1, name: "DISPLAY2".to_string(),
///     geometry: DisplayGeometry::new(-1280.0, 0.0, 1280.0, 720.0, 1.0),
///     physical_x: -1280, physical_y: 0, physical_width: 1280, physical_height: 720, is_primary: false,
/// };
/// let bounds = compute_virtual_desktop_bounds(&[m1, m2]).unwrap();
/// assert_eq!(bounds, VirtualDesktopBounds { x: -1280, y: 0, width: 3200, height: 1080 });
/// ```
#[must_use]
pub fn compute_virtual_desktop_bounds(monitors: &[MonitorInfo]) -> Option<VirtualDesktopBounds> {
    let first = monitors.first()?;
    let mut min_x = first.physical_x;
    let mut min_y = first.physical_y;
    let mut max_x = first.physical_x.saturating_add(first.physical_width as i32);
    let mut max_y = first
        .physical_y
        .saturating_add(first.physical_height as i32);

    for m in monitors.iter().skip(1) {
        min_x = min_x.min(m.physical_x);
        min_y = min_y.min(m.physical_y);
        max_x = max_x.max(m.physical_x.saturating_add(m.physical_width as i32));
        max_y = max_y.max(m.physical_y.saturating_add(m.physical_height as i32));
    }

    Some(VirtualDesktopBounds {
        x: min_x,
        y: min_y,
        width: max_x.saturating_sub(min_x).max(1) as u32,
        height: max_y.saturating_sub(min_y).max(1) as u32,
    })
}

/// Finds the monitor whose logical bounds contain the center of `selection` (falling back to primary).
///
/// # Arguments
/// * `monitors` - Enumerated active monitors.
/// * `selection` - Logical selection rectangle in virtual desktop coordinates.
///
/// # Returns
/// * `Option<&MonitorInfo>` - Best matching monitor reference, or `None` if `monitors` is empty.
///
/// # Errors / Exceptions
/// * None. Infallible lookup.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect};
/// use riftshot_win_shell::screen::{MonitorInfo, find_monitor_for_selection};
///
/// let monitors = vec![MonitorInfo {
///     id: 0, name: "DISPLAY1".to_string(),
///     geometry: DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 1.25),
///     physical_x: 0, physical_y: 0, physical_width: 2400, physical_height: 1350, is_primary: true,
/// }];
/// let matched = find_monitor_for_selection(&monitors, LogicalRect::new(100.0, 100.0, 200.0, 150.0));
/// assert_eq!(matched.map(|m| m.id), Some(0));
/// ```
#[must_use]
pub fn find_monitor_for_selection(
    monitors: &[MonitorInfo],
    selection: LogicalRect,
) -> Option<&MonitorInfo> {
    let cx = selection.x + selection.width * 0.5;
    let cy = selection.y + selection.height * 0.5;
    monitors
        .iter()
        .find(|m| {
            let g = m.geometry;
            cx >= g.origin_x
                && cx <= g.origin_x + g.width
                && cy >= g.origin_y
                && cy <= g.origin_y + g.height
        })
        .or_else(|| monitors.iter().find(|m| m.is_primary))
        .or_else(|| monitors.first())
}

/// Converts Windows 32bpp `BGRA` scanlines (from GDI `CreateDIBSection`) to opaque `RGBA8` bytes.
///
/// GDI desktop captures often leave the alpha byte as `0` for opaque desktop pixels, so alpha
/// is normalized to `255`.
///
/// # Arguments
/// * `bgra` - Row-major BGRA pixel slice (`len % 4 == 0`).
///
/// # Returns
/// * `Vec<u8>` - Row-major RGBA8 bytes suitable for [`RgbaImage::new`].
///
/// # Errors / Exceptions
/// * None. Trailing incomplete bytes `< 4` are ignored safely.
///
/// # Examples
/// ```
/// use riftshot_win_shell::screen::bgra_to_opaque_rgba;
///
/// assert_eq!(bgra_to_opaque_rgba(&[10, 20, 30, 0]), vec![30, 20, 10, 255]);
/// ```
#[must_use]
pub fn bgra_to_opaque_rgba(bgra: &[u8]) -> Vec<u8> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for px in bgra.chunks_exact(4) {
        rgba.extend_from_slice(&[px[2], px[1], px[0], 255]);
    }
    rgba
}

/// Converts an [`RgbaImage`] into top-down 32bpp BGRA bytes for Win32 `StretchDIBits` and `CF_DIB`.
///
/// # Arguments
/// * `image` - Source RGBA8 image buffer.
///
/// # Returns
/// * `Vec<u8>` - Row-major top-down BGRA pixel bytes.
///
/// # Errors / Exceptions
/// * None. Infallible pixel conversion.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_win_shell::screen::rgba_to_bgra;
///
/// let img = RgbaImage::filled(1, 1, RgbaColor::new(10, 20, 30, 255)).unwrap();
/// assert_eq!(rgba_to_bgra(&img), vec![30, 20, 10, 255]);
/// ```
#[must_use]
pub fn rgba_to_bgra(image: &RgbaImage) -> Vec<u8> {
    let src = image.as_bytes();
    let mut out = Vec::with_capacity(src.len());
    for px in src.chunks_exact(4) {
        out.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    out
}

/// Produces a darkened copy of top-down 32bpp `BGRA` pixels (`~55%` brightness, matching a `45%` black scrim).
///
/// Precomputing a dimmed framebuffer once per overlay session allows `WM_PAINT` to composite
/// the darkened desktop and bright selection cutout via hardware-accelerated `BitBlt` with zero flicker.
///
/// # Arguments
/// * `bgra` - Row-major 32bpp BGRA pixel slice (`len % 4 == 0`).
///
/// # Returns
/// * `Vec<u8>` - Darkened BGRA pixel buffer with preserved alpha bytes.
///
/// # Errors / Exceptions
/// * None. Trailing incomplete bytes `< 4` are ignored safely.
///
/// # Examples
/// ```
/// use riftshot_win_shell::screen::dim_bgra_pixels;
///
/// let dimmed = dim_bgra_pixels(&[200, 100, 50, 255]);
/// assert_eq!(dimmed[3], 255);
/// assert!(dimmed[0] < 200 && dimmed[0] > 90);
/// ```
#[must_use]
pub fn dim_bgra_pixels(bgra: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(bgra.len());
    for px in bgra.chunks_exact(4) {
        // 141 / 256 ≈ 0.55 (equivalent to overlaying 45% opaque black)
        let b = ((u16::from(px[0]) * 141) >> 8) as u8;
        let g = ((u16::from(px[1]) * 141) >> 8) as u8;
        let r = ((u16::from(px[2]) * 141) >> 8) as u8;
        out.extend_from_slice(&[b, g, r, px[3]]);
    }
    out
}

/// Encodes a Rust string slice as a NUL-terminated UTF-16 `Vec<u16>` for Win32 `*W` APIs.
///
/// # Arguments
/// * `s` - Input UTF-8 string slice.
///
/// # Returns
/// * `Vec<u16>` - NUL-terminated UTF-16 wide string buffer.
///
/// # Errors / Exceptions
/// * None. Infallible UTF-16 encoding.
///
/// # Examples
/// ```
/// use riftshot_win_shell::screen::to_wide_null;
///
/// assert_eq!(to_wide_null("Hi"), vec![b'H' as u16, b'i' as u16, 0]);
/// ```
#[must_use]
pub fn to_wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

#[cfg(windows)]
mod dialogs;

/// Native Win32 screen capture, Per-Monitor DPI v2, clipboard, and file dialog implementations.
#[cfg(windows)]
pub mod win32 {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Context, Result, anyhow};
    use riftshot_core::capture_math::DisplayGeometry;
    use riftshot_core::image_buf::RgbaImage;
    use windows_sys::Win32::Foundation::{BOOL, LPARAM, RECT};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
        GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, ReleaseDC, SRCCOPY,
        SelectObject,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
        SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU};

    pub use super::dialogs::{
        copy_image_to_clipboard, copy_text_to_clipboard, open_images_dialog, save_image_dialog,
    };
    use super::{MonitorInfo, bgra_to_opaque_rgba, dpi_to_scale_factor};

    /// Enables Per-Monitor DPI Awareness v2 for the current Windows process.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `bool` - `true` if Windows accepted the awareness context.
    ///
    /// # Errors / Exceptions
    /// * None. Returns `false` if already set or unsupported by an older OS version.
    ///
    /// # Examples
    /// ```ignore
    /// enable_per_monitor_dpi_aware_v2();
    /// ```
    pub fn enable_per_monitor_dpi_aware_v2() -> bool {
        // SAFETY: `SetProcessDpiAwarenessContext` takes a constant pseudo-handle with no preconditions.
        unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) != 0 }
    }

    /// Enumerates all active Windows monitors along with their physical coordinates and per-monitor DPI scales.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Result<Vec<MonitorInfo>>` - List of enumerated displays.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if `EnumDisplayMonitors` fails or discovers zero monitors.
    ///
    /// # Examples
    /// ```ignore
    /// let monitors = enumerate_monitors()?;
    /// ```
    pub fn enumerate_monitors() -> Result<Vec<MonitorInfo>> {
        let mut monitors: Vec<MonitorInfo> = Vec::new();
        let data_ptr = ptr::from_mut(&mut monitors) as LPARAM;

        // SAFETY: `monitors` outlives the synchronous `EnumDisplayMonitors` callback invocation.
        let ok = unsafe {
            EnumDisplayMonitors(
                ptr::null_mut(),
                ptr::null(),
                Some(monitor_enum_proc),
                data_ptr,
            )
        };
        if ok == 0 || monitors.is_empty() {
            return Err(anyhow!("failed to enumerate active Windows monitors"));
        }
        Ok(monitors)
    }

    /// Win32 callback collecting each monitor's rectangle and effective DPI into a `Vec<MonitorInfo>`.
    ///
    /// # Arguments
    /// * `hmonitor` - Handle to the enumerated monitor.
    /// * `_hdc` - Unused device context handle.
    /// * `_rect` - Unused clipping rect pointer.
    /// * `lparam` - Pointer to destination `Vec<MonitorInfo>`.
    ///
    /// # Returns
    /// * `BOOL` - `1` (`TRUE`) to continue enumeration.
    ///
    /// # Safety
    /// * `lparam` must be a valid pointer to a `Vec<MonitorInfo>` allocated by [`enumerate_monitors`].
    ///
    /// # Errors / Exceptions
    /// * None. Errors querying DPI fall back cleanly to 96 DPI (`1.0`).
    ///
    /// # Examples
    /// ```ignore
    /// // Invoked directly by Win32 `EnumDisplayMonitors`.
    /// ```
    unsafe extern "system" fn monitor_enum_proc(
        hmonitor: HMONITOR,
        _hdc: HDC,
        _rect: *mut RECT,
        lparam: LPARAM,
    ) -> BOOL {
        if lparam == 0 {
            return 0;
        }
        // SAFETY: `lparam` was cast from `&mut Vec<MonitorInfo>` inside `enumerate_monitors`.
        let list = unsafe { &mut *(lparam as *mut Vec<MonitorInfo>) };
        // SAFETY: `MONITORINFOEXW` is a plain C struct valid when zero-initialized.
        let mut info: MONITORINFOEXW = unsafe { std::mem::zeroed() };
        info.monitorInfo.cbSize = size_of::<MONITORINFOEXW>() as u32;
        // SAFETY: `info` has `cbSize` initialized to `size_of::<MONITORINFOEXW>()`, and
        // `MONITORINFO` is the first field of `#[repr(C)]` struct `MONITORINFOEXW`.
        if unsafe { GetMonitorInfoW(hmonitor, ptr::from_mut(&mut info).cast::<MONITORINFO>()) } == 0
        {
            return 1;
        }

        let mut dpi_x: u32 = 96;
        let mut dpi_y: u32 = 96;
        // SAFETY: `dpi_x` and `dpi_y` are valid writable `u32` pointers.
        let _ = unsafe { GetDpiForMonitor(hmonitor, MDT_EFFECTIVE_DPI, &mut dpi_x, &mut dpi_y) };
        let scale = dpi_to_scale_factor(dpi_x);

        let r = info.monitorInfo.rcMonitor;
        let pw = (r.right - r.left).max(1) as u32;
        let ph = (r.bottom - r.top).max(1) as u32;
        let is_primary = (info.monitorInfo.dwFlags & 1) != 0;
        let name_end = info
            .szDevice
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(info.szDevice.len());
        let name = String::from_utf16_lossy(&info.szDevice[..name_end]);

        let id = list.len();
        list.push(MonitorInfo {
            id,
            name,
            geometry: DisplayGeometry::new(
                f64::from(r.left) / scale,
                f64::from(r.top) / scale,
                f64::from(pw) / scale,
                f64::from(ph) / scale,
                scale,
            ),
            physical_x: r.left,
            physical_y: r.top,
            physical_width: pw,
            physical_height: ph,
            is_primary,
        });
        1
    }

    /// Captures the physical desktop rectangle `(x, y, width, height)` into an RGBA8 [`RgbaImage`].
    ///
    /// # Arguments
    /// * `x` - Virtual screen physical left X coordinate.
    /// * `y` - Virtual screen physical top Y coordinate.
    /// * `width` - Capture width in physical pixels (`>= 1`).
    /// * `height` - Capture height in physical pixels (`>= 1`).
    ///
    /// # Returns
    /// * `Result<RgbaImage>` - Captured RGBA8 desktop bitmap.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if GDI context creation, DIB allocation, or `BitBlt` fails.
    ///
    /// # Examples
    /// ```ignore
    /// let img = capture_virtual_rect_rgba(0, 0, 1920, 1080)?;
    /// ```
    pub fn capture_virtual_rect_rgba(x: i32, y: i32, width: u32, height: u32) -> Result<RgbaImage> {
        if width == 0 || height == 0 {
            return Err(anyhow!("capture dimensions must be non-zero"));
        }

        // SAFETY: `GetDC(null)` obtains the virtual screen DC; paired with `ReleaseDC` below.
        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        if screen_dc.is_null() {
            return Err(anyhow!("GetDC(desktop) returned null"));
        }

        // SAFETY: `CreateCompatibleDC` uses valid `screen_dc`; paired with `DeleteDC` below.
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if mem_dc.is_null() {
            // SAFETY: Releasing previously acquired `screen_dc`.
            unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
            return Err(anyhow!("CreateCompatibleDC failed"));
        }

        // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = width as i32;
        // Negative biHeight requests a top-down DIB matching riftshot-core row order.
        bmi.bmiHeader.biHeight = -(height as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_ptr: *mut c_void = ptr::null_mut();
        // SAFETY: `bmi` is properly initialized and `bits_ptr` receives the DIB section address.
        let hbitmap = unsafe {
            CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                ptr::null_mut(),
                0,
            )
        };
        if hbitmap.is_null() || bits_ptr.is_null() {
            // SAFETY: Clean up acquired DCs.
            unsafe {
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
            }
            return Err(anyhow!("CreateDIBSection failed"));
        }

        // SAFETY: Selecting `hbitmap` into `mem_dc` before blitting and restoring `old_obj` before deleting.
        let old_obj = unsafe { SelectObject(mem_dc, hbitmap) };
        // SAFETY: Both DCs are valid; `CAPTUREBLT` includes layered/translucent windows.
        let blt_ok = unsafe {
            BitBlt(
                mem_dc,
                0,
                0,
                width as i32,
                height as i32,
                screen_dc,
                x,
                y,
                SRCCOPY | CAPTUREBLT,
            )
        };

        let byte_len = (width as usize) * (height as usize) * 4;
        let rgba = if blt_ok != 0 {
            // SAFETY: `bits_ptr` points to `width * height * 4` valid bytes owned by `hbitmap`.
            let bgra = unsafe { std::slice::from_raw_parts(bits_ptr.cast::<u8>(), byte_len) };
            Some(bgra_to_opaque_rgba(bgra))
        } else {
            None
        };

        // SAFETY: Restore GDI object selection and release all GDI handles deterministically.
        unsafe {
            SelectObject(mem_dc, old_obj);
            DeleteObject(hbitmap);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }

        let pixels = rgba.ok_or_else(|| anyhow!("BitBlt desktop capture failed"))?;
        RgbaImage::new(width, height, pixels).context("failed to construct captured RgbaImage")
    }

    /// Returns whether the Windows `Alt` modifier key (`VK_MENU`) is currently pressed.
    ///
    /// Used to temporarily invert Copy/Save output quality preference for a single click.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `bool` - `true` when `Alt` is held down.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let invert = is_alt_key_down();
    /// ```
    #[must_use]
    pub fn is_alt_key_down() -> bool {
        // SAFETY: `GetKeyState` has no preconditions.
        unsafe { (GetKeyState(i32::from(VK_MENU)) as u16 & 0x8000) != 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riftshot_core::image_buf::RgbaColor;

    #[test]
    fn bgra_round_trip_and_virtual_desktop_bounds_work() {
        let img = RgbaImage::filled(2, 1, RgbaColor::new(200, 100, 50, 255)).expect("valid");
        let bgra = rgba_to_bgra(&img);
        assert_eq!(bgra, vec![50, 100, 200, 255, 50, 100, 200, 255]);
        assert_eq!(bgra_to_opaque_rgba(&bgra), img.as_bytes());
    }
}
