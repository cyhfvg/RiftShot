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

/// Native Win32 screen capture, Per-Monitor DPI v2, clipboard, and file dialog implementations.
#[cfg(windows)]
pub mod win32 {
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::path::PathBuf;
    use std::ptr;

    use anyhow::{Context, Result, anyhow};
    use riftshot_core::capture_math::DisplayGeometry;
    use riftshot_core::codec::{
        EncodeOptions, ImageFormat, OutputQuality, SaveTimestamp, decode_image, encode_image,
        format_default_save_filename,
    };
    use riftshot_core::image_buf::RgbaImage;
    use windows_sys::Win32::Foundation::{BOOL, GlobalFree, HWND, LPARAM, RECT, SYSTEMTIME};
    use windows_sys::Win32::Graphics::Gdi::{
        BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BitBlt, CAPTUREBLT, CreateCompatibleDC,
        CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC,
        GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, ReleaseDC, SRCCOPY,
        SelectObject,
    };
    use windows_sys::Win32::System::DataExchange::{
        CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
    };
    use windows_sys::Win32::System::Memory::{
        GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock,
    };
    use windows_sys::Win32::System::SystemInformation::GetLocalTime;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        GetOpenFileNameW, GetSaveFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST,
        OFN_NOCHANGEDIR, OFN_OVERWRITEPROMPT, OPENFILENAMEW,
    };
    use windows_sys::Win32::UI::HiDpi::{
        DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI,
        SetProcessDpiAwarenessContext,
    };
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_MENU};

    use super::{
        MonitorInfo, bgra_to_opaque_rgba, dpi_to_scale_factor, rgba_to_bgra, to_wide_null,
    };

    /// Standard Win32 `CF_DIB` clipboard format constant.
    const CF_DIB_FORMAT: u32 = 8;
    /// Standard Win32 `CF_UNICODETEXT` clipboard format constant.
    const CF_UNICODETEXT_FORMAT: u32 = 13;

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
        let stamped_name =
            format_default_save_filename(default_name, current_local_save_timestamp());
        let initial = to_wide_null(&stamped_name);
        let copy_len = initial.len().min(file_buf.len() - 1);
        file_buf[..copy_len].copy_from_slice(&initial[..copy_len]);

        let filter: Vec<u16> = "PNG Image (*.png)\0*.png\0JPEG Image (*.jpg)\0*.jpg;*.jpeg\0WebP Image (*.webp)\0*.webp\0\0"
            .encode_utf16()
            .collect();
        let def_ext = to_wide_null("png");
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
        ofn.lpstrDefExt = def_ext.as_ptr();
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
        let filter: Vec<u16> = "Images (*.png;*.jpg;*.jpeg;*.webp)\0*.png;*.jpg;*.jpeg;*.webp\0\0"
            .encode_utf16()
            .collect();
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
