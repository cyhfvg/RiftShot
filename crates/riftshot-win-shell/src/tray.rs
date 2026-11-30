//! Windows persistent system tray, customizable global hotkeys, dynamic `i18n` menu, and single-loop Win32 coordinator.

use riftshot_core::settings::ShortcutBindings;
use serde::{Deserialize, Serialize};

/// Tray menu action identifiers shared across tests and the Win32 tray window procedure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum TrayCommand {
    /// Launch rectangular area capture into the editor.
    CaptureArea = 1001,
    /// Launch rectangular area capture and append directly into the stitcher queue (opening the Stitcher window).
    CaptureToStitch = 1002,
    /// Export the current stitcher queue immediately (copy & save dialog).
    ExportStitchQueue = 1003,
    /// Import external PNG/JPEG/WebP files into the stitcher queue and open the Stitcher window.
    ImportToStitchQueue = 1004,
    /// Clear the current stitcher queue.
    ClearStitchQueue = 1005,
    /// Open or focus the persistent Multi-Image Stitcher window.
    OpenStitcher = 1006,
    /// Open an existing PNG/JPEG/WebP file directly in the annotation editor.
    OpenImageInEditor = 1007,
    /// Display the About `RiftShot` window.
    About = 1008,
    /// Open the Settings & Shortcuts window.
    SettingsShortcuts = 1009,
    /// Manually open the Software Update window and check GitHub Releases.
    CheckForUpdates = 1010,
    /// Count down, then freeze the desktop and box-select into the editor.
    CaptureDelayed = 1011,
    /// Freeze the desktop and click a window into the editor.
    CaptureWindow = 1012,
    /// Freeze the desktop and click a control into the editor.
    CaptureControl = 1013,
    /// Paste the clipboard image into the editor.
    PasteEditor = 1014,
    /// Paste the clipboard image into the stitcher queue.
    PasteStitch = 1015,
    /// Terminate `RiftShot` cleanly.
    Quit = 1099,
}

/// Configurable global hotkey binding record for the Windows shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    /// Win32 hotkey identifier.
    pub id: i32,
    /// Win32 modifier bitmask (`MOD_ALT`, `MOD_CONTROL`, `MOD_SHIFT`, `MOD_WIN`, `MOD_NOREPEAT`).
    pub modifiers: u32,
    /// Win32 virtual key code (e.g. `0x41` for `'A'`, `0x53` for `'S'`).
    pub virtual_key: u32,
}

/// Default Windows global hotkey bindings (`Ctrl+Alt+A` capture, `Ctrl+Alt+S` capture-to-stitch).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `[HotkeyBinding; 2]` - Pair of default capture and capture-to-stitch hotkeys.
///
/// # Errors / Exceptions
/// * None. Infallible constant configuration.
///
/// # Examples
/// ```
/// use riftshot_win_shell::tray::default_hotkey_bindings;
///
/// let keys = default_hotkey_bindings();
/// assert_eq!(keys.len(), 2);
/// assert_eq!(keys[0].virtual_key, 0x41);
/// ```
#[must_use]
pub const fn default_hotkey_bindings() -> [HotkeyBinding; 2] {
    // MOD_ALT (0x0001) | MOD_CONTROL (0x0002) | MOD_NOREPEAT (0x4000)
    const CTRL_ALT_NOREPEAT: u32 = 0x0001 | 0x0002 | 0x4000;
    [
        HotkeyBinding {
            id: 1,
            modifiers: CTRL_ALT_NOREPEAT,
            virtual_key: 0x41, // 'A'
        },
        HotkeyBinding {
            id: 2,
            modifiers: CTRL_ALT_NOREPEAT,
            virtual_key: 0x53, // 'S'
        },
    ]
}

/// Converts [`ShortcutBindings`] into the pair of Win32 [`HotkeyBinding`] descriptors (`id = 1` capture, `id = 2` stitch).
///
/// # Arguments
/// * `shortcuts` - Active user or default shortcut bindings.
///
/// # Returns
/// * `[HotkeyBinding; 2]` - Win32 `RegisterHotKey` descriptors.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::{PlatformKind, ShortcutBindings};
/// use riftshot_win_shell::tray::{default_hotkey_bindings, hotkey_bindings_from_shortcuts};
///
/// let sc = ShortcutBindings::default_for_platform(PlatformKind::Windows);
/// assert_eq!(hotkey_bindings_from_shortcuts(&sc), default_hotkey_bindings());
/// ```
#[must_use]
pub const fn hotkey_bindings_from_shortcuts(shortcuts: &ShortcutBindings) -> [HotkeyBinding; 2] {
    let (m1, vk1) = shortcuts.capture_area.to_win32_hotkey();
    let (m2, vk2) = shortcuts.capture_to_stitch.to_win32_hotkey();
    [
        HotkeyBinding {
            id: 1,
            modifiers: m1,
            virtual_key: vk1,
        },
        HotkeyBinding {
            id: 2,
            modifiers: m2,
            virtual_key: vk2,
        },
    ]
}

/// Escapes literal `&` characters as `&&` so Win32 `AppendMenuW(MF_STRING)` does not consume them as mnemonics.
///
/// # Arguments
/// * `label` - Raw localized menu item string.
///
/// # Returns
/// * `String` - Menu-safe string with `&` doubled.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::tray::escape_win32_menu_amp;
///
/// assert_eq!(escape_win32_menu_amp("Settings & Shortcuts..."), "Settings && Shortcuts...");
/// ```
#[must_use]
pub fn escape_win32_menu_amp(label: &str) -> String {
    label.replace('&', "&&")
}

/// Native Win32 system tray icon, popup menu, customizable global hotkeys, and modeless window coordinator.
#[cfg(windows)]
pub mod win32 {
    use std::cell::{Cell, RefCell};
    use std::mem::size_of;
    use std::ptr;
    use std::time::Duration;

    use anyhow::{Result, anyhow};
    use riftshot_core::i18n::available_locales;
    use riftshot_core::image_buf::RgbaImage;
    use riftshot_core::settings::{PlatformKind, ShortcutAction};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    use windows_sys::Win32::System::Console::FreeConsole;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetMessageW, IsWindow,
        MSG, PostQuitMessage, RegisterClassW, TranslateMessage, WM_APP, WM_COMMAND, WM_DESTROY,
        WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONUP, WM_RBUTTONUP, WM_SYSKEYDOWN, WNDCLASSW,
    };

    use super::{TrayCommand, hotkey_bindings_from_shortcuts};
    use crate::dialogs::win32::{
        destroy_about_window, destroy_settings_window, destroy_update_window,
        refresh_about_if_open, refresh_settings_if_open, refresh_update_if_open, show_about_window,
        show_settings_window, show_update_window, try_dispatch_settings_recorder,
    };
    use crate::editor::win32::{
        close_all_editor_windows, open_editor_window, refresh_all_editors_i18n,
        try_dispatch_editor_shortcut,
    };
    use crate::icons::win32::{destroy_cached_icons, get_or_create_hicon};
    use crate::overlay::win32::{dismiss_active_overlay, start_selection_overlay};
    use crate::overlay::{OverlayPickMode, WinOverlayAction};
    use crate::screen::to_wide_null;
    use crate::screen::win32::{
        copy_image_to_clipboard, enable_per_monitor_dpi_aware_v2, is_alt_key_down,
        open_images_dialog, save_image_dialog,
    };
    use crate::state::{
        current_copy_quality, current_save_quality, current_settings, current_shortcuts,
        resolve_effective_quality, shortcut_badge, switch_language, wtr, wtr_args,
    };
    use crate::stitcher::win32::{
        append_image_and_show, clear_stitch_queue, destroy_stitcher_window,
        export_stitch_queue_direct, hide_stitcher_for_capture, refresh_stitcher_i18n,
        replace_images_and_show, show_stitcher_window,
    };
    use crate::tray_menu::show_tray_context_menu;
    use crate::ui::gdi::{get_window_dpi, show_error_box, show_info_box};
    use crate::ui::scale_for_dpi;
    use crate::update::win32::{spawn_relaunched_gui, spawn_stale_update_backup_cleanup};

    const WM_TRAY_ICON: u32 = WM_APP + 1;
    const ID_LANG_BASE: u16 = 1300;

    thread_local! {
        static TRAY_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
        static REGISTERED_HOTKEYS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
        static RELAUNCH_AFTER_UPDATE: RefCell<Option<std::path::PathBuf>> = const { RefCell::new(None) };
    }

    /// Returns the live hidden tray coordinator window handle on the UI thread.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `HWND` - Hidden tray window handle (or null when inactive).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let owner = tray_owner_hwnd();
    /// ```
    fn tray_owner_hwnd() -> HWND {
        TRAY_HWND.with(Cell::get)
    }

    /// Formats the localized tray tooltip string with the currently bound global shortcuts.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `String` - Localized tray hover tooltip text.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let tip = format_tray_tooltip();
    /// ```
    fn format_tray_tooltip() -> String {
        wtr_args(
            "app.tray_tooltip",
            &[
                ("capture", &shortcut_badge(ShortcutAction::CaptureArea)),
                ("stitch", &shortcut_badge(ShortcutAction::CaptureToStitch)),
            ],
        )
    }

    /// Populates a `NOTIFYICONDATAW` descriptor for `hwnd` with the embedded `RiftShot` icon and localized tooltip.
    ///
    /// # Arguments
    /// * `hwnd` - Hidden tray message window handle.
    ///
    /// # Returns
    /// * `NOTIFYICONDATAW` - Ready shell tray icon descriptor.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let nid = build_notify_icon_data(hwnd);
    /// ```
    fn build_notify_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: `NOTIFYICONDATAW` is a plain C struct valid when zero-initialized.
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        // SAFETY: Querying effective DPI for crisp tray icon sizing (`16`–`32` px).
        let dpi = unsafe { get_window_dpi(hwnd) };
        let icon_px = scale_for_dpi(16, dpi).clamp(16, 64) as u32;
        nid.hIcon = get_or_create_hicon(icon_px);
        let tip = to_wide_null(&format_tray_tooltip());
        let copy_len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        nid
    }

    /// Unregisters all currently registered global hotkeys on `hwnd`.
    ///
    /// # Arguments
    /// * `hwnd` - Hidden tray message window handle.
    ///
    /// # Returns
    /// * `()` - Calls `UnregisterHotKey` for each previously bound ID.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// unregister_global_hotkeys(hwnd);
    /// ```
    fn unregister_global_hotkeys(hwnd: HWND) {
        let ids: Vec<i32> = REGISTERED_HOTKEYS.with(|slot| slot.borrow_mut().drain(..).collect());
        if !hwnd.is_null() {
            for id in ids {
                // SAFETY: Unregistering previously registered hotkey ID on `hwnd`.
                unsafe {
                    UnregisterHotKey(hwnd, id);
                }
            }
        }
    }

    /// Re-registers the two customizable global hotkeys (`CaptureArea` & `CaptureToStitch`) on `hwnd`.
    ///
    /// When `report_conflicts` is `true` (e.g. user clicked **Save & Apply** in Settings), displays a
    /// localized informational notice if another application already holds a chosen hotkey.
    ///
    /// # Arguments
    /// * `hwnd` - Hidden tray message window handle.
    /// * `report_conflicts` - Whether to display an info dialog if `RegisterHotKey` reports a conflict.
    ///
    /// # Returns
    /// * `()` - Updates active OS global hotkeys.
    ///
    /// # Errors / Exceptions
    /// * OS hotkey conflicts are logged via `tracing::warn!` and optionally surfaced via `show_info_box`.
    ///
    /// # Examples
    /// ```ignore
    /// rebind_global_hotkeys(hwnd, true);
    /// ```
    fn rebind_global_hotkeys(hwnd: HWND, report_conflicts: bool) {
        if hwnd.is_null() {
            return;
        }
        unregister_global_hotkeys(hwnd);
        let shortcuts = current_shortcuts();
        let bindings = hotkey_bindings_from_shortcuts(&shortcuts);
        let mut registered = Vec::with_capacity(bindings.len());
        let mut failed_badges = Vec::new();

        for b in bindings {
            // SAFETY: Valid window handle and hotkey parameters.
            if unsafe { RegisterHotKey(hwnd, b.id, b.modifiers, b.virtual_key) } != 0 {
                registered.push(b.id);
            } else {
                tracing::warn!(hotkey_id = b.id, "global hotkey registration conflict");
                let combo = if b.id == 1 {
                    shortcuts.capture_area
                } else {
                    shortcuts.capture_to_stitch
                };
                failed_badges.push(combo.display_for_platform(PlatformKind::Windows));
            }
        }
        REGISTERED_HOTKEYS.with(|slot| {
            *slot.borrow_mut() = registered;
        });

        if report_conflicts && !failed_badges.is_empty() {
            let joined = failed_badges.join(", ");
            let body = wtr_args("hotkey.conflict_body", &[("shortcuts", &joined)]);
            // SAFETY: `hwnd` is live on the UI thread.
            unsafe {
                show_info_box(hwnd, wtr("hotkey.conflict_title"), &body);
            }
        }
    }

    /// Synchronizes tray tooltip, global hotkeys, and all open windows after language or shortcut changes.
    ///
    /// # Arguments
    /// * `rebind_hotkeys` - `true` when shortcut bindings changed and `RegisterHotKey` must be rebound.
    ///
    /// # Returns
    /// * `()` - Propagates updated settings across all Windows shell surfaces.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// notify_settings_updated(true);
    /// ```
    pub fn notify_settings_updated(rebind_hotkeys: bool) {
        let hwnd = tray_owner_hwnd();
        if !hwnd.is_null() {
            // SAFETY: Validating live tray coordinator window.
            if unsafe { IsWindow(hwnd) } != 0 {
                let nid = build_notify_icon_data(hwnd);
                // SAFETY: Updating live tray icon tooltip & icon.
                unsafe {
                    Shell_NotifyIconW(NIM_MODIFY, &nid);
                }
                if rebind_hotkeys {
                    rebind_global_hotkeys(hwnd, true);
                }
            }
        }
        refresh_all_editors_i18n();
        refresh_stitcher_i18n();
        refresh_about_if_open();
        refresh_settings_if_open();
        refresh_update_if_open();
    }

    /// Requests a clean shutdown of the Windows tray shell and schedules relaunch of the updated `RiftShot.exe`.
    ///
    /// # Arguments
    /// * `relaunch_exe` - Full path to the newly installed `RiftShot.exe` to spawn once hotkeys and tray icon are released.
    ///
    /// # Returns
    /// * `()` - Records the relaunch path and destroys the hidden tray coordinator window to exit the main message pump cleanly.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// request_quit_for_update(target_exe);
    /// ```
    pub fn request_quit_for_update(relaunch_exe: std::path::PathBuf) {
        RELAUNCH_AFTER_UPDATE.with(|slot| {
            *slot.borrow_mut() = Some(relaunch_exe);
        });
        let hwnd = tray_owner_hwnd();
        if !hwnd.is_null() {
            // SAFETY: Destroying live tray coordinator window on UI thread triggers `WM_DESTROY` -> `PostQuitMessage(0)`.
            unsafe {
                if IsWindow(hwnd) != 0 {
                    DestroyWindow(hwnd);
                }
            }
        }
    }

    /// Runs the persistent Windows `RiftShot` thin shell (Per-Monitor DPI v2, embedded app icon, `i18n`,
    /// customizable global & editor hotkeys, overlay, modern editor, stitcher, About, and Settings).
    ///
    /// Detaches any inherited console window via `FreeConsole` so double-clicking `RiftShot.exe`
    /// in Explorer runs cleanly in the system tray without leaving an empty console window open.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `Result<()>` - `Ok(())` when the user selects Quit from the tray menu.
    ///
    /// # Errors / Exceptions
    /// * Returns an error if hidden tray message window creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// run_tray_event_loop()?;
    /// ```
    pub fn run_tray_event_loop() -> Result<()> {
        // SAFETY: `FreeConsole` is safe to call even if no console is attached (returns 0).
        let _ = unsafe { FreeConsole() };
        spawn_stale_update_backup_cleanup();
        let _ = enable_per_monitor_dpi_aware_v2();
        let _ = current_settings();

        let class_name = to_wide_null("RiftShotTrayHiddenClass");
        // SAFETY: Null returns current executable module handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(tray_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            hCursor: ptr::null_mut(),
            hbrBackground: ptr::null_mut(),
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: Valid `WNDCLASSW` descriptor.
        unsafe { RegisterClassW(&wc) };

        let title = to_wide_null("RiftShot");
        // SAFETY: Valid hidden window creation parameters.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                class_name.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                ptr::null_mut(),
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            return Err(anyhow!("CreateWindowExW failed for tray window"));
        }
        TRAY_HWND.with(|slot| slot.set(hwnd));

        // Register persistent RiftShot camera tray icon + localized tooltip
        let nid = build_notify_icon_data(hwnd);
        // SAFETY: `nid` has valid `cbSize` and window handle.
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };

        // Register customizable global hotkeys with graceful conflict handling
        rebind_global_hotkeys(hwnd, false);

        // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: Main thread message pump driving tray, overlay, editor, stitcher, About, and Settings windows.
        while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
            if try_dispatch_settings_recorder(msg.hwnd, msg.message, msg.wParam) {
                continue;
            }
            if msg.message == WM_KEYDOWN || msg.message == WM_SYSKEYDOWN {
                // SAFETY: `msg.hwnd` was delivered by `GetMessageW` on this UI thread.
                if unsafe { try_dispatch_editor_shortcut(msg.hwnd, msg.message, msg.wParam) } {
                    continue;
                }
            }
            // SAFETY: Dispatch retrieved message.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        dismiss_active_overlay();
        close_all_editor_windows();
        destroy_stitcher_window();
        destroy_settings_window();
        destroy_update_window();
        destroy_about_window();

        unregister_global_hotkeys(hwnd);
        // SAFETY: Removing tray icon before exit.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
        destroy_cached_icons();
        TRAY_HWND.with(|slot| slot.set(ptr::null_mut()));

        if let Some(relaunch_exe) = RELAUNCH_AFTER_UPDATE.with(|slot| slot.borrow_mut().take()) {
            if let Err(err) = spawn_relaunched_gui(&relaunch_exe) {
                // SAFETY: Owner is null, which `show_error_box` accepts.
                unsafe {
                    show_error_box(
                        ptr::null_mut(),
                        &format!("failed to relaunch after update: {err:#}"),
                    );
                }
            }
        }
        Ok(())
    }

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
        if wait_settle {
            settle_desktop_before_capture();
        }
        if let Err(err) = start_selection_overlay(
            default_action,
            restore_stitcher_on_cancel,
            OverlayPickMode::Region,
        ) {
            if restore_stitcher_on_cancel {
                let _ = show_stitcher_window();
            }
            let owner = tray_owner_hwnd();
            // SAFETY: `owner` is the live hidden tray coordinator handle.
            unsafe { show_error_box(owner, &err.to_string()) };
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
    pub(crate) fn launch_pick_capture(pick: OverlayPickMode) {
        settle_desktop_before_capture();
        if let Err(err) = start_selection_overlay(WinOverlayAction::Edit, false, pick) {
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
    ///
    /// # Returns
    /// * `()` - Dispatches action cleanly.
    ///
    /// # Errors / Exceptions
    /// * None. Errors are surfaced via `show_error_box`.
    ///
    /// # Examples
    /// ```ignore
    /// handle_overlay_completed(cropped, WinOverlayAction::AddToStitch);
    /// ```
    pub fn handle_overlay_completed(img: RgbaImage, action: WinOverlayAction) {
        let _ = riftshot_core::history::record_history(&img);
        let owner = tray_owner_hwnd();
        match action {
            WinOverlayAction::Copy => {
                let quality = resolve_effective_quality(current_copy_quality(), is_alt_key_down());
                // SAFETY: `owner` is the live tray coordinator window handle.
                if let Err(err) = unsafe { copy_image_to_clipboard(owner, &img, quality) } {
                    // SAFETY: `owner` is live.
                    unsafe { show_error_box(owner, &err.to_string()) };
                }
            }
            WinOverlayAction::Save => {
                let quality = resolve_effective_quality(current_save_quality(), is_alt_key_down());
                let settings = current_settings();
                if let Err(err) = riftshot_core::save_name::quick_save_image(
                    &img,
                    &settings.save_directory,
                    &settings.filename_template,
                    quality,
                ) {
                    // SAFETY: `owner` is live.
                    unsafe { show_error_box(owner, &err.to_string()) };
                }
            }
            WinOverlayAction::Edit => {
                open_editor_from_coordinator(img, None);
            }
            WinOverlayAction::AddToStitch => {
                send_image_to_stitcher(img, None);
            }
            WinOverlayAction::Pin => {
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

    /// Win32 message procedure for the hidden tray coordinator window.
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
    unsafe extern "system" fn tray_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_HOTKEY => {
                if wparam == 1 {
                    start_capture(WinOverlayAction::Edit, false, false);
                } else if wparam == 2 {
                    start_capture(WinOverlayAction::AddToStitch, false, false);
                }
                0
            }
            WM_TRAY_ICON => {
                let mouse_msg = lparam as u32;
                if mouse_msg == WM_RBUTTONUP || mouse_msg == WM_LBUTTONUP {
                    show_tray_context_menu(hwnd, ID_LANG_BASE);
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
                } else if cmd == TrayCommand::CaptureControl as u16 {
                    launch_pick_capture(OverlayPickMode::Control);
                } else if cmd == TrayCommand::PasteEditor as u16 {
                    if let Some(image) = crate::clipboard_file::read_clipboard_rgba() {
                        open_editor_from_coordinator(image, None);
                    }
                } else if cmd == TrayCommand::PasteStitch as u16 {
                    if let Some(image) = crate::clipboard_file::read_clipboard_rgba() {
                        send_image_to_stitcher(image, None);
                    }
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
                } else if cmd == TrayCommand::CheckForUpdates as u16 {
                    if let Err(err) = show_update_window() {
                        // SAFETY: `hwnd` is live.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                } else if cmd == TrayCommand::About as u16 {
                    if let Err(err) = show_about_window() {
                        // SAFETY: `hwnd` is live.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                } else if cmd == TrayCommand::Quit as u16 {
                    // SAFETY: Terminates tray window and main message loop.
                    unsafe { DestroyWindow(hwnd) };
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
}
