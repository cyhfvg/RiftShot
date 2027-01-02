//! Persistent Win32 Multi-Image Stitcher lifecycle, live OOM estimation, and window event procedure.

use std::cell::RefCell;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use riftshot_core::stitch::StitchConfig;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, HFONT, InvalidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, GetClientRect, HWND_TOP, IDC_ARROW, IsIconic, IsWindow,
    IsWindowVisible, LoadCursorW, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SWP_NOMOVE,
    SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos, SetWindowTextW, ShowWindow,
    WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use super::WinStitchController;
use super::win32_geom::{
    BgPreset, DropdownField, ModernStitchGeometry, StepperField, StitchHitTarget,
};
use super::win32_wnd::stitcher_wnd_proc;
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::apply_modern_window_chrome;
use crate::screen::{
    rgba_to_bgra, to_wide_null,
    win32::{copy_image_to_clipboard, save_image_dialog},
};
use crate::state::{current_copy_quality, current_save_quality, wtr, wtr_args};
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted, get_window_dpi,
};
use crate::ui::{StitchPreviewZoom, scale_for_dpi};

pub(super) const DARK_GRAY_BG: RgbaColor = DesignTokens::SURFACE_TILE_1;
/// Persistent stitcher state shared between the tray menu, overlay, editor, and stitcher panel.
pub(super) struct StitcherRuntime {
    pub(super) ctrl: WinStitchController,
    pub(super) hwnd: Option<HWND>,
    pub(super) geom: ModernStitchGeometry,
    pub(super) bg_preset: BgPreset,
    pub(super) custom_bg: RgbaColor,
    pub(super) selected_idx: Option<usize>,
    pub(super) queue_scroll_y: i32,
    pub(super) dragging_row: Option<usize>,
    pub(super) drag_drop_idx: Option<usize>,
    pub(super) active_dropdown: Option<DropdownField>,
    pub(super) focused_stepper: Option<StepperField>,
    pub(super) stepper_edit_buf: String,
    pub(super) hovered: Option<StitchHitTarget>,
    pub(super) pressed: Option<StitchHitTarget>,
    pub(super) ui_font: HFONT,
    pub(super) bold_font: HFONT,
    pub(super) mono_font: HFONT,
    pub(super) dpi: u32,
    pub(super) summary_text: String,
    pub(super) summary_is_error: bool,
    pub(super) last_rendered: Option<RgbaImage>,
    pub(super) last_preview_revision: u64,
    pub(super) last_preview_config: Option<StitchConfig>,
    pub(super) preview_bgra: Option<(u32, u32, Vec<u8>)>,
    pub(super) preview_zoom: StitchPreviewZoom,
    pub(super) panning_preview: bool,
    pub(super) pan_last_pt: (i32, i32),
}

impl StitcherRuntime {
    /// Creates a fresh runtime with macOS-matching initial gap (`8px`) and padding (`12px`).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`StitcherRuntime`] - Initialized thread-local stitcher state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let rt = StitcherRuntime::new();
    /// ```
    fn new() -> Self {
        let mut ctrl = WinStitchController::new();
        ctrl.config_mut().gap = 8;
        ctrl.config_mut().padding = 12;
        Self {
            ctrl,
            hwnd: None,
            geom: ModernStitchGeometry::default(),
            bg_preset: BgPreset::White,
            custom_bg: RgbaColor::white(),
            selected_idx: None,
            queue_scroll_y: 0,
            dragging_row: None,
            drag_drop_idx: None,
            active_dropdown: None,
            focused_stepper: None,
            stepper_edit_buf: String::new(),
            hovered: None,
            pressed: None,
            ui_font: ptr::null_mut(),
            bold_font: ptr::null_mut(),
            mono_font: ptr::null_mut(),
            dpi: 96,
            summary_text: String::new(),
            summary_is_error: false,
            last_rendered: None,
            last_preview_revision: 0,
            last_preview_config: None,
            preview_bgra: None,
            preview_zoom: StitchPreviewZoom::new_fit(),
            panning_preview: false,
            pan_last_pt: (0, 0),
        }
    }
}

thread_local! {
    pub(super) static STITCHER: RefCell<StitcherRuntime> = RefCell::new(StitcherRuntime::new());
}

/// Clears all images from the Windows Stitcher queue and refreshes the window if open.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Clears queue and updates UI.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clear_stitch_queue();
/// ```
pub fn clear_stitch_queue() {
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.ctrl.clear();
        rt.selected_idx = None;
        rt.queue_scroll_y = 0;
        rt.preview_zoom.zoom_to_fit();
    });
    refresh_estimate_and_preview();
}

/// Closes the Stitcher window for the current session, clearing its queued history and hiding `hwnd`.
///
/// Commits any in-progress numeric stepper edit, resets transient pointer/selection state,
/// empties the stitch queue so subsequent `Stitch+` captures start a fresh session, and hides
/// the window (`SW_HIDE`). Temporary hiding for `Capture+` uses [`hide_stitcher_for_capture`]
/// instead so queued items remain intact.
///
/// # Arguments
/// * `hwnd` - Live Stitcher window handle on the UI thread.
///
/// # Returns
/// * `()` - Clears stitch history and hides the Stitcher window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_stitcher_window(hwnd);
/// ```
pub(super) fn close_stitcher_window(hwnd: HWND) {
    super::win32_actions::commit_focused_stepper_buffer();
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.hovered = None;
        rt.pressed = None;
        rt.dragging_row = None;
        rt.drag_drop_idx = None;
        rt.active_dropdown = None;
        rt.focused_stepper = None;
        rt.stepper_edit_buf.clear();
        rt.panning_preview = false;
    });
    clear_stitch_queue();
    // SAFETY: `hwnd` is the live Stitcher window on this UI thread.
    unsafe { ShowWindow(hwnd, SW_HIDE) };
}

/// Replaces the Stitcher queue with `items`, resets the preview zoom to Fit, and opens/focuses the Stitcher window.
///
/// Used when stitching multiple open panel tabs directly from the single Editor window.
///
/// # Arguments
/// * `items` - Ordered `(tab_title, image)` pairs rendered from the open Editor tabs.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the Stitcher window is visible and refreshed.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// replace_images_and_show(vec![("Tab 1".into(), img1), ("Tab 2".into(), img2)])?;
/// ```
pub fn replace_images_and_show(items: Vec<(String, RgbaImage)>) -> Result<()> {
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.ctrl.clear();
        rt.queue_scroll_y = 0;
        rt.preview_zoom.zoom_to_fit();
        let mut last = None;
        for (label, image) in items {
            last = Some(rt.ctrl.push_labeled(image, Some(label)));
        }
        rt.selected_idx = last;
    });
    show_stitcher_window()?;
    ensure_selected_row_visible();
    refresh_estimate_and_preview();
    Ok(())
}

/// Appends `image` to the stitch queue, refreshes the live preview, and opens/focuses the Stitcher window.
///
/// # Arguments
/// * `image` - Cropped or annotated RGBA8 image to append.
/// * `label` - Optional display name shown in the queue list (defaults to localized `"Capture #N"`).
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the Stitcher window is visible and refreshed.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// append_image_and_show(img, Some("Annotated".into()))?;
/// ```
pub fn append_image_and_show(image: RgbaImage, label: Option<String>) -> Result<()> {
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let new_idx = rt.ctrl.push_labeled(image, label);
        rt.selected_idx = Some(new_idx);
    });
    show_stitcher_window()?;
    ensure_selected_row_visible();
    refresh_estimate_and_preview();
    Ok(())
}

/// Renders and exports the current stitch queue immediately (copy to clipboard + Save dialog).
///
/// # Arguments
/// * `owner` - Owner window handle for dialogs.
///
/// # Returns
/// * `Result<()>` - `Ok(())` on export or user cancellation.
///
/// # Safety
/// * `owner` must be null or a valid live Win32 `HWND`.
///
/// # Errors / Exceptions
/// * Returns an error if the queue is empty, exceeds OOM limits, or file save fails.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is a live tray window handle.
/// unsafe { export_stitch_queue_direct(hwnd)? };
/// ```
pub unsafe fn export_stitch_queue_direct(owner: HWND) -> Result<()> {
    let rendered = STITCHER.with(|slot| slot.borrow().ctrl.render())?;
    // SAFETY: Caller guarantees `owner` is valid.
    let _ = unsafe { copy_image_to_clipboard(owner, &rendered, current_copy_quality()) };
    // SAFETY: Caller guarantees `owner` is valid.
    let _ = unsafe {
        save_image_dialog(
            owner,
            &rendered,
            "RiftShot-Stitched.png",
            current_save_quality(),
        )?
    };
    Ok(())
}

/// Raises a live Stitcher window above other top-level windows and gives it the foreground.
///
/// # Arguments
/// * `hwnd` - Live Stitcher window handle.
///
/// # Returns
/// * `()` - Restores a minimized window, moves it to `HWND_TOP`, and requests foreground activation.
///
/// # Safety
/// * `hwnd` must be a valid top-level window on this UI thread.
///
/// # Errors / Exceptions
/// * None. The shell can still deny `SetForegroundWindow` when another process owns the foreground lock.
///
/// # Examples
/// ```ignore
/// unsafe { order_stitcher_front(hwnd) };
/// ```
unsafe fn order_stitcher_front(hwnd: HWND) {
    // SAFETY: Caller guarantees `hwnd` is a live top-level window on this UI thread.
    unsafe {
        if IsIconic(hwnd) != 0 {
            ShowWindow(hwnd, SW_RESTORE);
        } else {
            ShowWindow(hwnd, SW_SHOW);
        }
        SetWindowPos(
            hwnd,
            HWND_TOP,
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
        );
        SetForegroundWindow(hwnd);
    }
}

/// Opens or brings to front the persistent modern Multi-Image Stitcher window.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the window is shown in front of other `RiftShot` windows.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window class registration or creation fails.
///
/// # Examples
/// ```ignore
/// show_stitcher_window()?;
/// ```
pub fn show_stitcher_window() -> Result<()> {
    let existing = STITCHER.with(|slot| slot.borrow().hwnd);
    if let Some(hwnd) = existing {
        // SAFETY: Validating handle before showing/restoring.
        if unsafe { IsWindow(hwnd) } != 0 {
            refresh_stitcher_i18n();
            // SAFETY: `IsWindow` just confirmed this handle.
            unsafe { order_stitcher_front(hwnd) };
            return Ok(());
        }
    }

    create_stitcher_window()?;
    refresh_estimate_and_preview();
    if let Some(hwnd) = STITCHER.with(|slot| slot.borrow().hwnd) {
        // SAFETY: `hwnd` is the Stitcher window created above.
        unsafe { order_stitcher_front(hwnd) };
    }
    Ok(())
}

/// Refreshes the Stitcher window caption, localized pill geometry, summary readout, and repaints if open.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Updates localized strings and schedules repaint.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_stitcher_i18n();
/// ```
pub fn refresh_stitcher_i18n() {
    let hwnd = STITCHER.with(|slot| slot.borrow().hwnd);
    if let Some(h) = hwnd {
        // SAFETY: Updating title & geometry on live Stitcher window.
        unsafe {
            if IsWindow(h) != 0 {
                let title = to_wide_null(wtr("stitch.window_title"));
                SetWindowTextW(h, title.as_ptr());
            }
        }
        update_stitcher_geometry(h);
        refresh_estimate_and_preview();
    }
}

/// Temporarily hides the Stitcher window if currently visible so `Capture+` does not capture it.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` if the Stitcher window was visible and hidden.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let was_visible = hide_stitcher_for_capture();
/// ```
pub fn hide_stitcher_for_capture() -> bool {
    let hwnd = STITCHER.with(|slot| slot.borrow().hwnd);
    if let Some(h) = hwnd {
        // SAFETY: Checking visibility and hiding live window handle.
        unsafe {
            if IsWindow(h) != 0 && IsWindowVisible(h) != 0 {
                ShowWindow(h, SW_HIDE);
                return true;
            }
        }
    }
    false
}

/// Destroys the persistent Stitcher window and frees its GDI resources during application shutdown.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Cleans up HWND and GDI objects.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// destroy_stitcher_window();
/// ```
pub fn destroy_stitcher_window() {
    let hwnd = STITCHER.with(|slot| slot.borrow().hwnd);
    if let Some(h) = hwnd {
        // SAFETY: Destroying live Stitcher window during shutdown.
        unsafe {
            if IsWindow(h) != 0 {
                DestroyWindow(h);
            }
        }
    }
    cleanup_stitcher_gdi();
}

/// Releases GDI fonts held by the Stitcher runtime.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Deletes owned `HFONT` handles and clears `rt.hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// cleanup_stitcher_gdi();
/// ```
fn cleanup_stitcher_gdi() {
    let fonts = STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let res = [rt.ui_font, rt.bold_font, rt.mono_font];
        rt.ui_font = ptr::null_mut();
        rt.bold_font = ptr::null_mut();
        rt.mono_font = ptr::null_mut();
        rt.hwnd = None;
        res
    });
    // SAFETY: Deleting previously created GDI fonts after window destruction.
    unsafe {
        for f in fonts {
            if !f.is_null() {
                DeleteObject(f);
            }
        }
    }
}

/// Creates the top-level modern Stitcher window (`RiftShotModernStitcherClass`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once `hwnd` and UI fonts are initialized.
///
/// # Errors / Exceptions
/// * Returns an error if `CreateWindowExW` fails.
///
/// # Examples
/// ```ignore
/// create_stitcher_window()?;
/// ```
fn create_stitcher_window() -> Result<()> {
    cleanup_stitcher_gdi();

    // SAFETY: Null returns current executable module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let cls = to_wide_null("RiftShotModernStitcherClass");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(stitcher_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard Win32 arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: cls.as_ptr(),
    };
    // SAFETY: Valid `WNDCLASSW` descriptor.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null(wtr("stitch.window_title"));
    // SAFETY: Creating resizable top-level Stitcher window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW,
            120,
            100,
            1020,
            670,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed for Stitcher window"));
    }

    // SAFETY: Querying DPI, applying app icons, Windows 11 DWM rounded chrome, and centering.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let win_w = scale_for_dpi(1020, dpi);
    let win_h = scale_for_dpi(670, dpi);
    // SAFETY: `hwnd` is a newly created valid window handle on this UI thread.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS_PARCHMENT));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
    }

    let ui_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let bold_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);
    let mono_font = create_ui_font_weighted(scale_for_dpi(12, dpi), UiFontWeight::Semibold, true);

    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.hwnd = Some(hwnd);
        rt.dpi = dpi;
        rt.ui_font = ui_font;
        rt.bold_font = bold_font;
        rt.mono_font = mono_font;
    });
    update_stitcher_geometry(hwnd);
    Ok(())
}

/// Recomputes `ModernStitchGeometry` and clamps `queue_scroll_y` for `hwnd`.
///
/// # Arguments
/// * `hwnd` - Stitcher window handle.
///
/// # Returns
/// * `()` - Updates stored card/control layout for the current client size.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// update_stitcher_geometry(hwnd);
/// ```
pub(super) fn update_stitcher_geometry(hwnd: HWND) {
    if hwnd.is_null() {
        return;
    }
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live Stitcher client dimensions.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.geom = ModernStitchGeometry::compute(cw, ch, rt.dpi);
        let total_h = (rt.ctrl.queue().len() as i32) * rt.geom.row_h;
        let max_scroll = (total_h - rt.geom.queue_well.height).max(0);
        rt.queue_scroll_y = rt.queue_scroll_y.clamp(0, max_scroll);
        if let Some((iw, ih, _)) = rt.preview_bgra.as_ref() {
            let (iw, ih) = (*iw, *ih);
            let card = rt.geom.preview_card;
            let pad = scale_for_dpi(16, rt.dpi);
            rt.preview_zoom.clamp_pan(card, iw, ih, pad);
        }
    });
}

/// Scrolls the queue list if necessary so `selected_idx` is visible inside `queue_well`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Adjusts `queue_scroll_y` so the active queue item is within view.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// ensure_selected_row_visible();
/// ```
pub(super) fn ensure_selected_row_visible() {
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let Some(sel) = rt.selected_idx else {
            return;
        };
        let row_h = rt.geom.row_h.max(1);
        let well_h = rt.geom.queue_well.height.max(row_h);
        let top = (sel as i32) * row_h;
        let bot = top + row_h;
        if top < rt.queue_scroll_y {
            rt.queue_scroll_y = top;
        } else if bot > rt.queue_scroll_y + well_h {
            rt.queue_scroll_y = (bot - well_h).max(0);
        }
    });
}

/// Writes a stitch-preview cache event for live diagnostics.
///
/// # Arguments
/// * `event` - Short event name such as `"reused last rendered"`.
///
/// # Returns
/// * `()` - Prints one stderr line and, when `RIFTSHOT_STITCH_PREVIEW_LOG` is set, appends the same line to that file.
///
/// # Errors / Exceptions
/// * File write failures are ignored so preview refresh still completes.
///
/// # Examples
/// ```ignore
/// log_stitch_preview("restitched from cached overlap-trimmed pixels");
/// ```
fn log_stitch_preview(event: &str) {
    let line = format!("riftshot stitch preview: {event}");
    eprintln!("{line}");
    tracing::info!("{line}");
    if let Ok(path) = std::env::var("RIFTSHOT_STITCH_PREVIEW_LOG") {
        let _ = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .and_then(|mut file| {
                use std::io::Write;
                writeln!(file, "{line}")
            });
    }
}

/// Re-runs OOM safety estimation + live preview rendering, updates summary text, and repaints `hwnd`.
///
/// Reuses [`StitcherRuntime::last_rendered`] when the queue revision and stitch config are unchanged.
/// Gap, padding, alignment, background, and resize edits restitch from cached overlap-trimmed pixels.
/// Queue, direction, or overlap changes rebuild that cache.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Updates cached preview BGRA, localized summary readout, and schedules `WM_PAINT`.
///
/// # Errors / Exceptions
/// * Memory-limit or dimension errors are formatted cleanly into `summary_text` (`summary_is_error = true`).
///
/// # Examples
/// ```ignore
/// refresh_estimate_and_preview();
/// ```
pub(super) fn refresh_estimate_and_preview() {
    let hwnd_opt = STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let qlen = rt.ctrl.queue().len();
        if let Some(sel) = rt.selected_idx
            && sel >= qlen
        {
            rt.selected_idx = qlen.checked_sub(1);
        }
        if qlen == 0 {
            rt.summary_is_error = false;
            rt.last_rendered = None;
            rt.last_preview_config = None;
            rt.preview_bgra = None;
            rt.preview_zoom.zoom_to_fit();
            rt.summary_text = wtr("stitch.summary.empty").to_string();
            return rt.hwnd;
        }

        let preview_config = rt.ctrl.preview_config();
        let preview_revision = rt.ctrl.queue_revision();
        if rt.last_rendered.is_some()
            && rt.preview_bgra.is_some()
            && rt.last_preview_revision == preview_revision
            && rt.last_preview_config == Some(preview_config)
        {
            log_stitch_preview("reused last rendered");
            return rt.hwnd;
        }

        let rebuilt_overlap = rt.ctrl.prepare_preview_pixels();
        match rt.ctrl.estimate() {
            Ok(plan) => {
                let mb = plan.estimated_bytes as f64 / (1024.0 * 1024.0);
                match rt.ctrl.render() {
                    Ok(img) => {
                        const MAX_PREVIEW_DIM: u32 = 2048;
                        let (iw, ih) = (img.width(), img.height());
                        let (pw, ph, bgra) = if iw.max(ih) > MAX_PREVIEW_DIM {
                            let scale = f64::from(MAX_PREVIEW_DIM) / f64::from(iw.max(ih));
                            let tw = ((f64::from(iw) * scale).round() as u32).max(1);
                            let th = ((f64::from(ih) * scale).round() as u32).max(1);
                            match img.resize_bilinear(tw, th) {
                                Ok(small) => (tw, th, rgba_to_bgra(&small)),
                                Err(_) => (iw, ih, rgba_to_bgra(&img)),
                            }
                        } else {
                            (iw, ih, rgba_to_bgra(&img))
                        };
                        rt.last_rendered = Some(img);
                        rt.last_preview_revision = preview_revision;
                        rt.last_preview_config = Some(preview_config);
                        rt.preview_bgra = Some((pw, ph, bgra));
                        rt.summary_is_error = false;
                        if rebuilt_overlap {
                            log_stitch_preview("rebuilt overlap-trimmed cache");
                        } else {
                            log_stitch_preview("restitched from cached overlap-trimmed pixels");
                        }
                        rt.summary_text = wtr_args(
                            "stitch.summary.output",
                            &[
                                ("width", &plan.output_width.to_string()),
                                ("height", &plan.output_height.to_string()),
                                ("mb", &format!("{mb:.1}")),
                                ("count", &qlen.to_string()),
                            ],
                        );
                    }
                    Err(err) => {
                        rt.last_rendered = None;
                        rt.last_preview_config = None;
                        rt.preview_bgra = None;
                        rt.summary_is_error = true;
                        rt.summary_text =
                            wtr_args("stitch.summary.blocked", &[("error", &err.to_string())]);
                    }
                }
            }
            Err(err) => {
                rt.last_rendered = None;
                rt.last_preview_config = None;
                rt.preview_bgra = None;
                rt.summary_is_error = true;
                rt.summary_text =
                    wtr_args("stitch.summary.blocked", &[("error", &err.to_string())]);
            }
        }
        rt.hwnd
    });

    if let Some(hwnd) = hwnd_opt {
        // SAFETY: Scheduling flicker-free repaint of live Stitcher window.
        unsafe {
            if IsWindow(hwnd) != 0 {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
        }
    }
}
