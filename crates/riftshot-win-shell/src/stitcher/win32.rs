//! Persistent Win32 Multi-Image Stitcher lifecycle, live OOM estimation, and window event procedure.

use std::cell::RefCell;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, HFONT, InvalidateRect, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, HWND_TOP, IDC_ARROW, IsIconic,
    IsWindow, IsWindowVisible, LoadCursorW, MINMAXINFO, RegisterClassW, SW_HIDE, SW_RESTORE,
    SW_SHOW, SWP_NOMOVE, SWP_NOSIZE, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos,
    SetWindowTextW, ShowWindow, WM_CHAR, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT,
    WM_SETCURSOR, WM_SIZE, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};

use super::WinStitchController;
use super::win32_actions::{
    commit_focused_stepper_buffer, execute_stitch_target, handle_stitch_keydown,
    handle_stitch_mouse_wheel,
};
use super::win32_geom::{
    BgPreset, DropdownField, ModernStitchGeometry, StepperField, StitchHitTarget,
};
use super::win32_paint::paint_modern_stitcher;
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::{
    WM_MOUSELEAVE_MSG, apply_modern_window_chrome, border_resize_hit, set_interactive_cursor,
    set_resize_cursor, track_mouse_leave,
};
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
fn update_stitcher_geometry(hwnd: HWND) {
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

/// Re-runs OOM safety estimation + live preview rendering, updates summary text, and repaints `hwnd`.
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
            rt.preview_bgra = None;
            rt.preview_zoom.zoom_to_fit();
            rt.summary_text = wtr("stitch.summary.empty").to_string();
            return rt.hwnd;
        }

        match rt.ctrl.estimate() {
            Ok(plan) => {
                let mb = plan.estimated_bytes as f64 / (1024.0 * 1024.0);
                match rt.ctrl.render() {
                    Ok(img) => {
                        let bgra = rgba_to_bgra(&img);
                        let (iw, ih) = (img.width(), img.height());
                        rt.last_rendered = Some(img);
                        rt.preview_bgra = Some((iw, ih, bgra));
                        rt.summary_is_error = false;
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
                        rt.preview_bgra = None;
                        rt.summary_is_error = true;
                        rt.summary_text =
                            wtr_args("stitch.summary.blocked", &[("error", &err.to_string())]);
                    }
                }
            }
            Err(err) => {
                rt.last_rendered = None;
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

/// Win32 window procedure for the modern persistent Multi-Image Stitcher window.
///
/// # Arguments
/// * `hwnd` - Stitcher window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message result code.
///
/// # Safety
/// * Invoked by the Win32 window manager on the UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(stitcher_wnd_proc);
/// ```
unsafe extern "system" fn stitcher_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            update_stitcher_geometry(hwnd);
            // SAFETY: Repainting resized layout.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let dpi = STITCHER.with(|slot| slot.borrow().dpi);
                // SAFETY: `lparam` points to a valid writable `MINMAXINFO` struct.
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = scale_for_dpi(820, dpi);
                mmi.ptMinTrackSize.y = scale_for_dpi(560, dpi);
            }
            0
        }
        WM_NCHITTEST => {
            if let Some(hit) = border_resize_hit(hwnd, lparam) {
                return hit as LRESULT;
            }
            // SAFETY: Pointer is not near the frame; default caption/client hit testing.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            // SAFETY: Resize grips take the sizing cursor; otherwise the hover hand/arrow.
            if unsafe { set_resize_cursor((lparam & 0xFFFF) as u32) } {
                return 1;
            }
            let hand = STITCHER.with(|slot| {
                let rt = slot.borrow();
                rt.panning_preview
                    || rt.hovered.is_some_and(|tgt| {
                        !matches!(
                            tgt,
                            StitchHitTarget::ZoomOut
                                | StitchHitTarget::ZoomIn
                                | StitchHitTarget::ZoomFit
                                | StitchHitTarget::ZoomActual
                        ) || rt.preview_bgra.is_some()
                    })
            });
            // SAFETY: Updating interactive pointer cursor.
            unsafe { set_interactive_cursor(hand) };
            1
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            handle_stitch_mouse_wheel(hwnd, delta);
            0
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.panning_preview {
                    let dx = f64::from(mx - rt.pan_last_pt.0);
                    let dy = f64::from(my - rt.pan_last_pt.1);
                    rt.pan_last_pt = (mx, my);
                    if let Some((iw, ih, _)) = rt.preview_bgra.as_ref() {
                        let (iw, ih) = (*iw, *ih);
                        let card = rt.geom.preview_card;
                        let pad = scale_for_dpi(16, rt.dpi);
                        rt.preview_zoom.pan_by(dx, dy, card, iw, ih, pad);
                        return true;
                    }
                    return false;
                }
                let qlen = rt.ctrl.queue().len();
                if rt.dragging_row.is_some() && qlen > 0 {
                    let rel_y = my - rt.geom.queue_well.y + rt.queue_scroll_y;
                    let target = (rel_y / rt.geom.row_h.max(1)).clamp(0, qlen as i32 - 1) as usize;
                    if rt.drag_drop_idx != Some(target) {
                        rt.drag_drop_idx = Some(target);
                        return true;
                    }
                    return false;
                }
                let hit = rt.geom.hit_test(mx, my, qlen, rt.queue_scroll_y);
                if rt.hovered != hit {
                    rt.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover, preview pan, or drag-drop indicator.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.dragging_row.is_none()
                    && !rt.panning_preview
                    && (rt.hovered.is_some() || rt.pressed.is_some())
                {
                    rt.hovered = None;
                    rt.pressed = None;
                    return true;
                }
                false
            });
            if changed {
                // SAFETY: Repainting cleared hover state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            // SAFETY: Keeping keyboard focus on `hwnd`.
            unsafe { SetFocus(hwnd) };
            let (changed, start_capture) = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let qlen = rt.ctrl.queue().len();
                let hit = rt.geom.hit_test(mx, my, qlen, rt.queue_scroll_y);
                if hit.is_none()
                    && rt.geom.preview_card.contains(mx, my)
                    && let Some((iw, ih, _)) = rt.preview_bgra.as_ref()
                {
                    let (iw, ih) = (*iw, *ih);
                    let card = rt.geom.preview_card;
                    let pad = scale_for_dpi(16, rt.dpi);
                    if rt.preview_zoom.can_pan(card, iw, ih, pad) {
                        rt.panning_preview = true;
                        rt.pan_last_pt = (mx, my);
                        return (true, true);
                    }
                }
                rt.pressed = hit;
                if let Some(StitchHitTarget::QueueRow(idx)) = hit {
                    rt.selected_idx = Some(idx);
                    rt.dragging_row = Some(idx);
                    rt.drag_drop_idx = Some(idx);
                    return (true, true);
                }
                (hit.is_some() || rt.focused_stepper.is_some(), false)
            });
            if !matches!(
                STITCHER.with(|slot| slot.borrow().pressed),
                Some(StitchHitTarget::StepperValue(_))
            ) {
                commit_focused_stepper_buffer();
            }
            if start_capture {
                // SAFETY: Capturing pointer during queue row reorder or zoomed preview pan.
                unsafe { SetCapture(hwnd) };
            }
            if changed {
                // SAFETY: Repainting press / selection state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let (reordered, clicked, had_capture) = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.panning_preview {
                    rt.panning_preview = false;
                    return (false, None, true);
                }
                let qlen = rt.ctrl.queue().len();
                if let Some(from) = rt.dragging_row.take() {
                    let to_opt = rt.drag_drop_idx.take();
                    rt.pressed = None;
                    if let Some(to) = to_opt
                        && from != to
                        && rt.ctrl.move_item(from, to)
                    {
                        rt.selected_idx = Some(to);
                        return (true, None, true);
                    }
                    return (false, None, true);
                }
                let p = rt.pressed.take();
                let h = rt.geom.hit_test(mx, my, qlen, rt.queue_scroll_y);
                let act = p.filter(|&pt| Some(pt) == h);
                (false, act, false)
            });
            if had_capture {
                // SAFETY: Releasing pointer capture after row drag or preview pan.
                unsafe { ReleaseCapture() };
            }
            // SAFETY: Repainting released state.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            if reordered {
                ensure_selected_row_visible();
                refresh_estimate_and_preview();
            } else if let Some(target) = clicked {
                execute_stitch_target(hwnd, target);
            }
            0
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam as u32).unwrap_or('\0');
            if ch.is_ascii_digit() {
                let updated = STITCHER.with(|slot| {
                    let mut rt = slot.borrow_mut();
                    if rt.focused_stepper.is_some() && rt.stepper_edit_buf.len() < 3 {
                        rt.stepper_edit_buf.push(ch);
                        true
                    } else {
                        false
                    }
                });
                if updated {
                    // SAFETY: Repainting numeric stepper readout.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
            }
            0
        }
        WM_KEYDOWN => {
            handle_stitch_keydown(hwnd, wparam as u16);
            0
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint` below.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying live Stitcher client bounds.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            STITCHER.with(|slot| {
                let rt = slot.borrow();
                // SAFETY: `hdc` is live from `BeginPaint`.
                unsafe { paint_modern_stitcher(hdc, &rt, cw, ch) };
            });

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_CLOSE => {
            commit_focused_stepper_buffer();
            // Hide instead of destroying so queued captures and parameters stay preserved.
            // SAFETY: `hwnd` is the live Stitcher window.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        WM_DESTROY => {
            STITCHER.with(|slot| slot.borrow_mut().hwnd = None);
            0
        }
        _ => {
            // SAFETY: Default Win32 message forwarding.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
