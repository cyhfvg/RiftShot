//! Win32 tray coordinator capture/overlay/stitcher dispatchers and tray window procedure.

use std::time::Duration;

use crate::screen::to_wide_null;
use riftshot_core::i18n::available_locales;
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmFlush;
use windows_sys::Win32::UI::Shell::{NIM_ADD, Shell_NotifyIconW};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, DestroyWindow, PostQuitMessage, RegisterWindowMessageW, WM_COMMAND, WM_DESTROY,
    WM_HOTKEY, WM_LBUTTONDBLCLK, WM_LBUTTONUP, WM_RBUTTONUP,
};

use riftshot_core::capture_math::LogicalRect;
use riftshot_core::settings::ShortcutAction;

use super::TrayCommand;
use super::win32::{ID_LANG_BASE, WM_TRAY_ICON, notify_settings_updated, tray_owner_hwnd};
use crate::dialogs::win32::{show_about_window, show_settings_window};
use crate::editor::win32::{confirm_editor_quit_preflight, open_editor_window};
use crate::overlay::win32::start_selection_overlay;
use crate::overlay::{OverlayPickMode, WinOverlayAction};
use crate::screen::win32::{copy_image_to_clipboard, is_alt_key_down, open_images_dialog};
use crate::state::{
    current_copy_quality, current_save_quality, current_settings, resolve_effective_quality,
    switch_language, wtr,
};
use crate::stitcher::win32::{
    append_image_and_show, clear_stitch_queue, export_stitch_queue_direct,
    hide_stitcher_for_capture, replace_images_and_show, show_stitcher_window,
};
use crate::tray_menu::show_tray_context_menu;
use crate::ui::gdi::{show_error_box, show_info_box};

/// Waits briefly for DWM composition so closing menus or hidden windows vanish before screen `BitBlt`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Flushes DWM and sleeps `70ms`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// settle_desktop_before_capture();
/// ```
fn settle_desktop_before_capture() {
    // SAFETY: `DwmFlush` has no preconditions and safely returns an HRESULT if DWM is inactive.
    let _ = unsafe { DwmFlush() };
    std::thread::sleep(Duration::from_millis(70));
}

/// Launches a modeless selection overlay session for `default_action`.
///
/// # Arguments
/// * `default_action` - Primary overlay action (`Edit` or `AddToStitch`).
/// * `wait_settle` - Whether to wait for menu/window dismissal before capturing desktop pixels.
/// * `restore_stitcher_on_cancel` - Whether cancelling should restore a hidden Stitcher window.
///
/// # Returns
/// * `()` - Opens the full-desktop selection overlay.
///
/// # Errors / Exceptions
/// * Capture failures are displayed via `show_error_box`.
///
/// # Examples
/// ```ignore
/// start_capture(WinOverlayAction::Edit, false, false);
/// ```
fn start_capture(
    default_action: WinOverlayAction,
    wait_settle: bool,
    restore_stitcher_on_cancel: bool,
) {
    start_capture_with_region(
        default_action,
        wait_settle,
        restore_stitcher_on_cancel,
        None,
    );
}

/// Starts the frozen-desktop selection overlay preloaded with an optional region.
///
/// # Arguments
/// * `default_action` - Confirm action for Enter or double-click.
/// * `wait_settle` - Whether to wait for DWM composition before freezing the desktop.
/// * `restore_stitcher_on_cancel` - Whether cancel restores a previously hidden Stitcher window.
/// * `last_region` - Optional selection in virtual-desktop logical points to preselect.
///
/// # Returns
/// * `()` - Opens the overlay or reports the failure.
///
/// # Errors / Exceptions
/// * Capture failures are surfaced through `show_error_box`.
///
/// # Examples
/// ```ignore
/// start_capture_with_region(WinOverlayAction::Edit, false, false, Some(rect));
/// ```
fn start_capture_with_region(
    default_action: WinOverlayAction,
    wait_settle: bool,
    restore_stitcher_on_cancel: bool,
    last_region: Option<LogicalRect>,
) {
    if wait_settle {
        settle_desktop_before_capture();
    }
    if let Err(err) = start_selection_overlay(
        default_action,
        restore_stitcher_on_cancel,
        OverlayPickMode::Region,
        last_region,
    ) {
        if restore_stitcher_on_cancel {
            let _ = show_stitcher_window();
        }
        let owner = tray_owner_hwnd();
        // SAFETY: `owner` is the live hidden tray coordinator handle.
        unsafe { show_error_box(owner, &err.to_string()) };
    }
}

/// Runs one global hotkey action.
///
/// # Arguments
/// * `action` - Global [`ShortcutAction`] resolved from the `WM_HOTKEY` identifier.
///
/// # Returns
/// * `()` - Dispatches the capture, pin, or scroll workflow.
///
/// # Errors / Exceptions
/// * Surfaced through `show_error_box` by the individual workflows.
///
/// # Examples
/// ```ignore
/// dispatch_global_shortcut(ShortcutAction::RepeatLastRegion);
/// ```
fn dispatch_global_shortcut(action: ShortcutAction) {
    match action {
        ShortcutAction::CaptureArea => start_capture(WinOverlayAction::Edit, false, false),
        ShortcutAction::CaptureToStitch => {
            start_capture(WinOverlayAction::AddToStitch, false, false);
        }
        ShortcutAction::RepeatLastRegion => {
            let last = current_settings().last_region;
            if let Some(region) = last
                && capture_region_silently(region, WinOverlayAction::Edit, false)
            {
                return;
            }
            start_capture_with_region(WinOverlayAction::Edit, false, false, last);
        }
        ShortcutAction::WindowPick => launch_pick_capture(OverlayPickMode::Window),
        ShortcutAction::ScrollCapture => {
            settle_desktop_before_capture();
            if let Err(err) = crate::scroll_capture::start_scroll_capture() {
                let owner = tray_owner_hwnd();
                // SAFETY: `owner` is the live hidden tray coordinator handle.
                unsafe { show_error_box(owner, &err.to_string()) };
            }
        }
        ShortcutAction::QuickPin => {
            let last = current_settings().last_region;
            if let Some(region) = last
                && capture_region_silently(region, WinOverlayAction::Pin, false)
            {
                return;
            }
            start_capture_with_region(WinOverlayAction::Pin, false, false, last);
        }
        ShortcutAction::PasteClipboardPin => {
            if let Some(image) = crate::clipboard_file::read_clipboard_rgba() {
                crate::pin::show_pin_window(image);
            }
        }
        _ => {}
    }
}

/// Silently captures `region` on the virtual desktop without opening the interactive overlay.
///
/// # Arguments
/// * `region` - Previously saved logical capture rectangle.
/// * `action` - Completion action (`Edit` for repeat-last-region, `Pin` for quick-pin).
/// * `wait_settle` - When `true`, waits briefly so a just-dismissed tray menu fades out first.
///
/// # Returns
/// * `bool` - `true` if `region` intersected the live desktop and was captured and dispatched;
///   `false` if the caller should fall back to the interactive overlay.
///
/// # Errors / Exceptions
/// * None. Capture failures fall back cleanly by returning `false`.
///
/// # Examples
/// ```ignore
/// if capture_region_silently(region, WinOverlayAction::Pin, false) { return; }
/// ```
fn capture_region_silently(
    region: LogicalRect,
    action: WinOverlayAction,
    wait_settle: bool,
) -> bool {
    let Ok(monitors) = crate::screen::win32::enumerate_monitors() else {
        return false;
    };
    let Some(vbounds) = crate::screen::compute_virtual_desktop_bounds(&monitors) else {
        return false;
    };
    let rx0 = region.x.round() as i32;
    let ry0 = region.y.round() as i32;
    let rx1 = (region.x + region.width).round() as i32;
    let ry1 = (region.y + region.height).round() as i32;
    let x0 = rx0.max(vbounds.x);
    let y0 = ry0.max(vbounds.y);
    let x1 = rx1.min(vbounds.x + vbounds.width as i32);
    let y1 = ry1.min(vbounds.y + vbounds.height as i32);
    if x1 - x0 < 4 || y1 - y0 < 4 {
        return false;
    }
    if wait_settle {
        settle_desktop_before_capture();
    }
    match crate::screen::win32::capture_virtual_rect_rgba(
        x0,
        y0,
        (x1 - x0) as u32,
        (y1 - y0) as u32,
    ) {
        Ok(img) => {
            let clamped = LogicalRect {
                x: f64::from(x0),
                y: f64::from(y0),
                width: f64::from(x1 - x0),
                height: f64::from(y1 - y0),
            };
            handle_overlay_completed(img, action, clamped);
            true
        }
        Err(_) => false,
    }
}

/// Starts the existing freeze-then-box-select overlay.
///
/// # Arguments
/// * `default_action` - Confirm action for Enter or double-click.
/// * `wait_settle` - When true, flush DWM so a just-closed window is not in the bitmap.
///
/// # Returns
/// * `()` - Opens the selection overlay.
///
/// # Errors / Exceptions
/// * Capture failures are shown with `show_error_box`.
///
/// # Examples
/// ```ignore
/// launch_region_capture(WinOverlayAction::Edit, true);
/// ```
pub(crate) fn launch_region_capture(default_action: WinOverlayAction, wait_settle: bool) {
    start_capture(default_action, wait_settle, false);
}

/// Freezes the desktop and opens the overlay in window or control pick mode.
///
/// # Arguments
/// * `pick` - `Window` or `Control`. `Region` is ignored by the caller.
///
/// # Returns
/// * `()` - Opens the selection overlay after the tray menu has closed.
///
/// # Errors / Exceptions
/// * Capture failures are shown with `show_error_box`.
///
/// # Examples
/// ```ignore
/// launch_pick_capture(OverlayPickMode::Window);
/// ```
fn launch_pick_capture(pick: OverlayPickMode) {
    settle_desktop_before_capture();
    if let Err(err) = start_selection_overlay(WinOverlayAction::Edit, false, pick, None) {
        let owner = tray_owner_hwnd();
        // SAFETY: `owner` is the live hidden tray coordinator handle.
        unsafe { show_error_box(owner, &err.to_string()) };
    }
}

/// Triggered by the Stitcher window's `Capture+` button: temporarily hides the Stitcher window,
/// launches the selection overlay in `AddToStitch` mode, and restores the Stitcher afterwards.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Starts capture overlay.
///
/// # Errors / Exceptions
/// * None. Errors are displayed via `MessageBoxW`.
///
/// # Examples
/// ```ignore
/// start_capture_from_stitcher();
/// ```
pub fn start_capture_from_stitcher() {
    let was_visible = hide_stitcher_for_capture();
    start_capture(WinOverlayAction::AddToStitch, was_visible, was_visible);
}

/// Handles a confirmed capture overlay result by routing to clipboard, editor, Stitcher window, or Save dialog.
///
/// # Arguments
/// * `img` - Pixel-accurate cropped RGBA8 screenshot.
/// * `action` - User-chosen confirm action.
/// * `region` - Selection rectangle in virtual-desktop logical points.
///
/// # Returns
/// * `()` - Dispatches action cleanly.
///
/// # Errors / Exceptions
/// * None. Errors are surfaced via `show_error_box`.
///
/// # Examples
/// ```ignore
/// handle_overlay_completed(cropped, WinOverlayAction::AddToStitch, region);
/// ```
pub fn handle_overlay_completed(img: RgbaImage, action: WinOverlayAction, region: LogicalRect) {
    let mut settings = current_settings();
    if settings.last_region != Some(region) {
        settings.last_region = Some(region);
        if let Err(err) = crate::state::apply_and_save_settings(settings) {
            tracing::warn!(%err, "unable to persist last capture region");
        }
    }
    let owner = tray_owner_hwnd();
    match action {
        WinOverlayAction::Copy => {
            let quality = resolve_effective_quality(current_copy_quality(), is_alt_key_down());
            // SAFETY: `owner` is the live tray coordinator window handle.
            if let Err(err) = unsafe { copy_image_to_clipboard(owner, &img, quality) } {
                // SAFETY: `owner` is live.
                unsafe { show_error_box(owner, &err.to_string()) };
            } else {
                crate::history_menu::record_exported_history(&img);
            }
        }
        WinOverlayAction::Save => {
            let quality = resolve_effective_quality(current_save_quality(), is_alt_key_down());
            let settings = current_settings();
            match riftshot_core::save_name::quick_save_image(
                &img,
                &settings.save_directory,
                &settings.filename_template,
                quality,
            ) {
                Err(err) => {
                    // SAFETY: `owner` is live.
                    unsafe { show_error_box(owner, &err.to_string()) };
                }
                Ok(saved_path) => {
                    crate::history_menu::record_exported_history(&img);
                    show_quick_save_balloon(owner, &saved_path);
                }
            }
        }
        WinOverlayAction::Edit => {
            open_editor_from_coordinator(img, None);
        }
        WinOverlayAction::AddToStitch => {
            send_image_to_stitcher(img, None);
        }
        WinOverlayAction::Pin => {
            crate::history_menu::record_exported_history(&img);
            crate::pin::show_pin_window(img);
        }
    }
}

/// Handles capture cancellation (`Esc`, right-click, or toolbar `Cancel`), restoring the Stitcher window if needed.
///
/// # Arguments
/// * `restore_stitcher` - `true` when capture was triggered from Stitcher's `Capture+` button.
///
/// # Returns
/// * `()` - Restores Stitcher visibility if requested.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// handle_overlay_cancelled(true);
/// ```
pub fn handle_overlay_cancelled(restore_stitcher: bool) {
    if restore_stitcher {
        let _ = show_stitcher_window();
    }
}

/// Opens `image` as a panel tab in the single shared modern annotation editor window.
///
/// # Arguments
/// * `image` - RGBA8 image to annotate.
/// * `title` - Optional explicit tab title (defaults to localized `"Capture #N"`).
///
/// # Returns
/// * `()` - Displays error box if window creation fails.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_editor_from_coordinator(img, None);
/// ```
pub fn open_editor_from_coordinator(image: RgbaImage, title: Option<String>) {
    if let Err(err) = open_editor_window(image, title) {
        let owner = tray_owner_hwnd();
        // SAFETY: `owner` is the live tray coordinator handle.
        unsafe { show_error_box(owner, &err.to_string()) };
    }
}

/// Loads multiple rendered Editor panel tabs directly into the Multi-Image Stitcher window.
///
/// # Arguments
/// * `items` - Ordered `(tab_title, image)` pairs from the single Editor window.
///
/// # Returns
/// * `()` - Displays error box if Stitcher window creation fails.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// stitch_editor_tabs(tabs);
/// ```
pub fn stitch_editor_tabs(items: Vec<(String, RgbaImage)>) {
    if let Err(err) = replace_images_and_show(items) {
        let owner = tray_owner_hwnd();
        // SAFETY: `owner` is the live tray coordinator handle.
        unsafe { show_error_box(owner, &err.to_string()) };
    }
}

/// Appends `image` to the Stitcher queue and immediately opens & focuses the Multi-Image Stitcher window.
///
/// # Arguments
/// * `image` - RGBA8 image to enqueue.
/// * `label` - Optional entry display label (e.g. `"Annotated"`).
///
/// # Returns
/// * `()` - Displays error box if Stitcher window creation fails.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// send_image_to_stitcher(img, Some("Annotated".into()));
/// ```
pub fn send_image_to_stitcher(image: RgbaImage, label: Option<String>) {
    if let Err(err) = append_image_and_show(image, label) {
        let owner = tray_owner_hwnd();
        // SAFETY: `owner` is the live tray coordinator handle.
        unsafe { show_error_box(owner, &err.to_string()) };
    }
}

/// Flips launch-at-login and persists `launch_at_login` when registration succeeds.
///
/// # Arguments
/// * `hwnd` - Tray window that owns the error dialog.
///
/// # Returns
/// * `()` - Updates autostart and saved settings, or shows an error and leaves settings unchanged.
///
/// # Errors / Exceptions
/// * Registration and settings-save failures are shown with `show_error_box`.
///
/// # Examples
/// ```ignore
/// toggle_launch_at_login(hwnd);
/// ```
fn toggle_launch_at_login(hwnd: HWND) {
    let mut settings = current_settings();
    let next = !settings.launch_at_login;
    match crate::autostart::set_enabled(next) {
        Err(err) => {
            // SAFETY: `hwnd` is the live tray window.
            unsafe { show_error_box(hwnd, &err.to_string()) };
        }
        Ok(()) => {
            settings.launch_at_login = next;
            if let Err(err) = crate::state::apply_and_save_settings(settings) {
                // SAFETY: `hwnd` is the live tray window.
                unsafe { show_error_box(hwnd, &err.to_string()) };
            }
        }
    }
}

/// Win32 message procedure for the hidden tray coordinator window.
///
/// Tray **Quit** runs [`confirm_editor_quit_preflight`] before destroying this window, because
/// shutdown later destroys the Editor without `WM_CLOSE`.
///
/// # Arguments
/// * `hwnd` - Hidden tray window handle.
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
/// wc.lpfnWndProc = Some(tray_wnd_proc);
/// ```
pub(super) unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    static TASKBAR_CREATED: std::sync::LazyLock<u32> = std::sync::LazyLock::new(|| {
        let name = to_wide_null("TaskbarCreated");
        // SAFETY: `name` is a valid NUL-terminated UTF-16 string.
        unsafe { RegisterWindowMessageW(name.as_ptr()) }
    });
    if msg == *TASKBAR_CREATED {
        let nid = super::win32::build_notify_icon_data(hwnd);
        // SAFETY: `nid` has a valid size and window handle.
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };
        super::win32::rebind_global_hotkeys(hwnd, false);
        return 0;
    }
    match msg {
        WM_HOTKEY => {
            if let Some(action) = super::hotkey_action_for_id(wparam as i32) {
                dispatch_global_shortcut(action);
            }
            0
        }
        WM_TRAY_ICON => {
            let mouse_msg = lparam as u32;
            if mouse_msg == WM_LBUTTONUP || mouse_msg == WM_LBUTTONDBLCLK {
                start_capture(WinOverlayAction::Edit, true, false);
            } else if mouse_msg == WM_RBUTTONUP {
                show_tray_context_menu(hwnd, ID_LANG_BASE);
            }
            0
        }
        super::win32::WM_RETRY_UPDATE_RELAUNCH => {
            super::win32::retry_pending_update_relaunch();
            0
        }
        super::win32::WM_SCROLL_CAPTURE_DONE => {
            if crate::overlay::win32::overlay_session_active() {
                crate::scroll_capture::defer_completion();
                return 0;
            }
            let width_changed = crate::scroll_capture::drain_width_changed();
            if let Some(res) = crate::scroll_capture::drain_completed_result() {
                match res {
                    Ok((stitched, action, region)) => {
                        handle_overlay_completed(stitched, action, region);
                        if width_changed {
                            // SAFETY: `hwnd` is the live hidden tray coordinator window on the UI thread.
                            unsafe {
                                show_info_box(
                                    hwnd,
                                    wtr("scroll.width_changed_title"),
                                    wtr("scroll.width_changed_body"),
                                );
                            };
                        }
                    }
                    Err(err) => {
                        // SAFETY: `hwnd` is the live hidden tray coordinator window on the UI thread.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
            0
        }
        WM_COMMAND => {
            let cmd = (wparam & 0xFFFF) as u16;
            let locales = available_locales();
            if cmd >= ID_LANG_BASE && usize::from(cmd - ID_LANG_BASE) < locales.len() {
                let chosen = &locales[usize::from(cmd - ID_LANG_BASE)];
                let _ = switch_language(&chosen.code);
                notify_settings_updated(false);
                return 0;
            }

            if crate::history_menu::open_history_command(cmd) {
                return 0;
            }

            if cmd == TrayCommand::CaptureArea as u16 {
                start_capture(WinOverlayAction::Edit, true, false);
            } else if cmd == TrayCommand::CaptureToStitch as u16 {
                start_capture(WinOverlayAction::AddToStitch, true, false);
            } else if cmd == TrayCommand::CaptureDelayed as u16 {
                crate::capture_delay::begin_delayed_capture(WinOverlayAction::Edit);
            } else if cmd == TrayCommand::CaptureWindow as u16 {
                launch_pick_capture(OverlayPickMode::Window);
            } else if cmd == TrayCommand::RepeatLastRegion as u16 {
                let last = current_settings().last_region;
                if let Some(region) = last
                    && capture_region_silently(region, WinOverlayAction::Edit, true)
                {
                    return 0;
                }
                start_capture_with_region(WinOverlayAction::Edit, true, false, last);
            } else if cmd == TrayCommand::ScrollCapture as u16 {
                settle_desktop_before_capture();
                if let Err(err) = crate::scroll_capture::start_scroll_capture() {
                    let owner = tray_owner_hwnd();
                    // SAFETY: `owner` is the live hidden tray coordinator handle.
                    unsafe { show_error_box(owner, &err.to_string()) };
                }
            } else if cmd == TrayCommand::PasteClipboardPin as u16 {
                if let Some(image) = crate::clipboard_file::read_clipboard_rgba() {
                    crate::pin::show_pin_window(image);
                }
            } else if cmd == TrayCommand::PasteEditor as u16 {
                if let Some(image) = crate::clipboard_file::read_clipboard_rgba() {
                    open_editor_from_coordinator(image, None);
                }
            } else if cmd == TrayCommand::PasteStitch as u16 {
                if let Some(image) = crate::clipboard_file::read_clipboard_rgba() {
                    send_image_to_stitcher(image, None);
                }
            } else if cmd == TrayCommand::UnlockClickThroughPins as u16 {
                crate::pin::unlock_all_click_through_pins();
            } else if cmd == TrayCommand::CloseAllPins as u16 {
                crate::pin::close_all_pins();
            } else if cmd == TrayCommand::OpenStitcher as u16 {
                if let Err(err) = show_stitcher_window() {
                    // SAFETY: `hwnd` is the live tray coordinator window.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            } else if cmd == TrayCommand::OpenImageInEditor as u16 {
                // SAFETY: `hwnd` is the live tray coordinator window.
                match unsafe { open_images_dialog(hwnd, true) } {
                    Ok(imgs) => {
                        for (name, img) in imgs {
                            open_editor_from_coordinator(img, Some(name));
                        }
                    }
                    Err(err) => {
                        // SAFETY: `hwnd` is live.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            } else if cmd == TrayCommand::ImportToStitchQueue as u16 {
                // SAFETY: `hwnd` is the live tray coordinator window.
                match unsafe { open_images_dialog(hwnd, true) } {
                    Ok(imgs) => {
                        for (name, img) in imgs {
                            send_image_to_stitcher(img, Some(name));
                        }
                    }
                    Err(err) => {
                        // SAFETY: `hwnd` is live.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            } else if cmd == TrayCommand::ExportStitchQueue as u16 {
                // SAFETY: `hwnd` is the live tray coordinator window.
                if let Err(err) = unsafe { export_stitch_queue_direct(hwnd) } {
                    // SAFETY: `hwnd` is live.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            } else if cmd == TrayCommand::ClearStitchQueue as u16 {
                clear_stitch_queue();
            } else if cmd == TrayCommand::SettingsShortcuts as u16 {
                if let Err(err) = show_settings_window() {
                    // SAFETY: `hwnd` is live.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            } else if cmd == TrayCommand::ToggleLaunchAtLogin as u16 {
                toggle_launch_at_login(hwnd);
            } else if cmd == TrayCommand::About as u16 {
                if let Err(err) = show_about_window() {
                    // SAFETY: `hwnd` is live.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            } else if cmd == TrayCommand::Quit as u16 {
                // Tray teardown destroys the Editor without `WM_CLOSE`, so run the all-dirty
                // preflight first. Cancel or a failed save leaves the tray and Editor open.
                if confirm_editor_quit_preflight() {
                    // Saving during Quit changes tab revisions. Refresh the Update Now snapshot
                    // so a deferred relaunch does not prompt again after this accepted close.
                    crate::editor::win32::snapshot_editor_update_preflight();
                    // SAFETY: Terminates tray window and main message loop.
                    unsafe { DestroyWindow(hwnd) };
                }
            }
            0
        }
        WM_DESTROY => {
            // SAFETY: Signals main loop to exit cleanly.
            unsafe { PostQuitMessage(0) };
            0
        }
        _ => {
            // SAFETY: Default Win32 handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Displays a native non-modal Windows shell notification banner confirming a quick-saved screenshot.
///
/// # Arguments
/// * `hwnd` - Live hidden tray coordinator window handle.
/// * `path` - Full path to the saved PNG file.
///
/// # Returns
/// * `()` - Updates the tray icon with `NIF_INFO` to emit a Windows toast notification.
///
/// # Errors / Exceptions
/// * None. Shell notification failures are ignored gracefully.
///
/// # Examples
/// ```ignore
/// show_quick_save_balloon(tray_hwnd, Path::new("C:\\Shots\\RiftShot.png"));
/// ```
fn show_quick_save_balloon(hwnd: HWND, path: &std::path::Path) {
    use windows_sys::Win32::UI::Shell::{NIF_INFO, NIIF_INFO, NIM_MODIFY};

    if hwnd.is_null() {
        return;
    }
    let mut nid = super::win32::build_notify_icon_data(hwnd);
    nid.uFlags |= NIF_INFO;
    nid.dwInfoFlags = NIIF_INFO;
    let title = crate::state::wtr("overlay.save");
    let body = path.display().to_string();
    for (dst, src) in nid
        .szInfoTitle
        .iter_mut()
        .zip(title.encode_utf16().take(63))
    {
        *dst = src;
    }
    for (dst, src) in nid.szInfo.iter_mut().zip(body.encode_utf16().take(255)) {
        *dst = src;
    }
    // SAFETY: `nid` is fully initialized with NUL-terminated UTF-16 buffers and a live tray `hwnd`.
    unsafe { Shell_NotifyIconW(NIM_MODIFY, &nid) };
}
