//! Windows persistent system tray, customizable global hotkeys, dynamic `i18n` menu, and single-loop Win32 coordinator.

use riftshot_core::settings::{PlatformKind, ShortcutAction, ShortcutBindings};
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
    /// Count down, then freeze the desktop and box-select into the editor.
    CaptureDelayed = 1011,
    /// Freeze the desktop and click a window into the editor.
    CaptureWindow = 1012,
    /// Paste the clipboard image into the editor.
    PasteEditor = 1014,
    /// Paste the clipboard image into the stitcher queue.
    PasteStitch = 1015,
    /// Unlock all desktop pins that currently have Click-Through enabled.
    UnlockClickThroughPins = 1016,
    /// Close all open desktop pin windows.
    CloseAllPins = 1017,
    /// Re-capture the last committed selection rectangle.
    RepeatLastRegion = 1018,
    /// Auto-scroll the selected region and stitch a long screenshot.
    ScrollCapture = 1019,
    /// Pin the clipboard image without capturing.
    PasteClipboardPin = 1021,
    /// Flip launch-at-login and persist `launch_at_login`.
    ToggleLaunchAtLogin = 1022,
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

/// Returns the Win32 hotkey descriptor for one global shortcut action.
///
/// # Arguments
/// * `shortcuts` - Active user or default shortcut bindings.
/// * `action` - Global action whose combo should be registered.
///
/// # Returns
/// * `Option<HotkeyBinding>` - Descriptor with `id = index + 1` in [`ShortcutAction::globals`], or
///   `None` when `action` is not a global action.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::{PlatformKind, ShortcutAction, ShortcutBindings};
/// use riftshot_win_shell::tray::hotkey_binding_for;
///
/// let sc = ShortcutBindings::default_for_platform(PlatformKind::Windows);
/// let binding = hotkey_binding_for(&sc, ShortcutAction::CaptureArea).expect("global action");
/// assert_eq!(binding.id, 1);
/// ```
#[must_use]
pub fn hotkey_binding_for(
    shortcuts: &ShortcutBindings,
    action: ShortcutAction,
) -> Option<HotkeyBinding> {
    let index = ShortcutAction::globals()
        .iter()
        .position(|&it| it == action)?;
    let (modifiers, virtual_key) = shortcuts.get(action).to_win32_hotkey();
    Some(HotkeyBinding {
        id: i32::try_from(index).ok()? + 1,
        modifiers,
        virtual_key,
    })
}

/// Returns every Win32 global hotkey descriptor for the active bindings.
///
/// # Arguments
/// * `shortcuts` - Active user or default shortcut bindings.
///
/// # Returns
/// * `Vec<HotkeyBinding>` - One descriptor per global action, in [`ShortcutAction::globals`] order.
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
pub fn hotkey_bindings_from_shortcuts(shortcuts: &ShortcutBindings) -> Vec<HotkeyBinding> {
    ShortcutAction::globals()
        .iter()
        .filter_map(|&action| hotkey_binding_for(shortcuts, action))
        .collect()
}

/// Resolves the [`ShortcutAction`] owning a Win32 hotkey identifier.
///
/// # Arguments
/// * `id` - Hotkey identifier received in `WM_HOTKEY` (`wparam`).
///
/// # Returns
/// * `Option<ShortcutAction>` - Global action for `id`, or `None` for unknown identifiers.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::settings::ShortcutAction;
/// use riftshot_win_shell::tray::hotkey_action_for_id;
///
/// assert_eq!(hotkey_action_for_id(1), Some(ShortcutAction::CaptureArea));
/// assert_eq!(hotkey_action_for_id(99), None);
/// ```
#[must_use]
pub fn hotkey_action_for_id(id: i32) -> Option<ShortcutAction> {
    let index = usize::try_from(id).ok()?.checked_sub(1)?;
    ShortcutAction::globals().get(index).copied()
}

/// Default Windows global hotkey bindings derived from the platform default shortcuts.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Vec<HotkeyBinding>` - Descriptor for every global action (`Ctrl+Alt+A` capture first).
///
/// # Errors / Exceptions
/// * None. Infallible constant configuration.
///
/// # Examples
/// ```
/// use riftshot_win_shell::tray::default_hotkey_bindings;
///
/// let keys = default_hotkey_bindings();
/// assert_eq!(keys.len(), 7);
/// assert_eq!(keys[0].virtual_key, 0x41);
/// ```
#[must_use]
pub fn default_hotkey_bindings() -> Vec<HotkeyBinding> {
    hotkey_bindings_from_shortcuts(&ShortcutBindings::default_for_platform(
        PlatformKind::Windows,
    ))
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

#[cfg(windows)]
mod dispatch;

/// Native Win32 system tray icon, popup menu, customizable global hotkeys, and modeless window coordinator.
#[cfg(windows)]
pub mod win32 {
    use std::cell::{Cell, RefCell};
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use riftshot_core::settings::{PlatformKind, ShortcutAction};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::System::Console::FreeConsole;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
        Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DestroyWindow, DispatchMessageW, GetMessageW, IsWindow, MSG, PostMessageW,
        RegisterClassW, TranslateMessage, WM_APP, WM_KEYDOWN, WM_SYSKEYDOWN, WNDCLASSW,
    };

    pub(crate) use super::dispatch::launch_region_capture;
    pub use super::dispatch::{
        handle_overlay_cancelled, handle_overlay_completed, open_editor_from_coordinator,
        send_image_to_stitcher, start_capture_from_stitcher, stitch_editor_tabs,
    };
    use super::hotkey_bindings_from_shortcuts;
    use crate::dialogs::win32::{
        destroy_about_window, destroy_settings_window, destroy_update_window,
        refresh_about_if_open, refresh_settings_if_open, refresh_update_if_open,
        try_dispatch_settings_recorder,
    };
    use crate::editor::win32::{
        close_all_editor_windows, refresh_all_editors_i18n, try_dispatch_editor_shortcut,
    };
    use crate::icons::win32::{destroy_cached_icons, get_or_create_hicon};
    use crate::overlay::win32::dismiss_active_overlay;
    use crate::screen::to_wide_null;
    use crate::screen::win32::enable_per_monitor_dpi_aware_v2;
    use crate::state::{current_settings, current_shortcuts, shortcut_badge, wtr, wtr_args};
    use crate::stitcher::win32::{destroy_stitcher_window, refresh_stitcher_i18n};
    use crate::ui::gdi::{get_window_dpi, show_error_box, show_info_box};
    use crate::ui::scale_for_dpi;
    use crate::update::win32::{spawn_relaunched_gui, spawn_stale_update_backup_cleanup};

    pub(super) const WM_TRAY_ICON: u32 = WM_APP + 1;
    pub(crate) const WM_SCROLL_CAPTURE_DONE: u32 = WM_APP + 2;
    pub(super) const WM_RETRY_UPDATE_RELAUNCH: u32 = WM_APP + 3;
    pub(super) const ID_LANG_BASE: u16 = 1300;

    thread_local! {
        static TRAY_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
        static REGISTERED_HOTKEYS: RefCell<Vec<i32>> = const { RefCell::new(Vec::new()) };
        static RELAUNCH_AFTER_UPDATE: RefCell<Option<std::path::PathBuf>> = const { RefCell::new(None) };
        static PENDING_UPDATE_RELAUNCH: RefCell<Option<std::path::PathBuf>> = const { RefCell::new(None) };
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
    pub(crate) fn tray_owner_hwnd() -> HWND {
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
    pub(super) fn build_notify_icon_data(hwnd: HWND) -> NOTIFYICONDATAW {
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
    pub(super) fn rebind_global_hotkeys(hwnd: HWND, report_conflicts: bool) {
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
                if let Some(action) = super::hotkey_action_for_id(b.id) {
                    failed_badges.push(
                        shortcuts
                            .get(action)
                            .display_for_platform(PlatformKind::Windows),
                    );
                }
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
    /// Runs the Editor all-dirty preflight first when tabs changed after Update Now, including
    /// in-progress inline text. Cancel or a failed save aborts without recording the relaunch
    /// path or destroying the tray window. If an unsaved-edits dialog is already open, the
    /// relaunch is deferred until that dialog closes so its nested message loop cannot swallow
    /// the tray `WM_QUIT`.
    ///
    /// # Arguments
    /// * `relaunch_exe` - Full path to the newly installed `RiftShot.exe` to spawn once hotkeys and tray icon are released.
    ///
    /// # Returns
    /// * `()` - Records the relaunch path and destroys the hidden tray coordinator window to exit the main message pump cleanly. Leaves the process running when the preflight is cancelled or deferred.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// request_quit_for_update(target_exe);
    /// ```
    pub fn request_quit_for_update(relaunch_exe: std::path::PathBuf) {
        if crate::dialogs::win32::is_confirm_open() || crate::editor::win32::is_dirty_close_active()
        {
            PENDING_UPDATE_RELAUNCH.with(|slot| {
                *slot.borrow_mut() = Some(relaunch_exe);
            });
            return;
        }
        if crate::editor::win32::editor_changed_since_update_preflight()
            && !crate::editor::win32::confirm_editor_quit_preflight()
        {
            return;
        }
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

    /// Posts a tray retry after a dirty-close prompt or Save dialog finishes.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Queues [`WM_RETRY_UPDATE_RELAUNCH`] on the live tray window when one exists.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// notify_confirm_closed();
    /// ```
    pub(crate) fn notify_confirm_closed() {
        let hwnd = tray_owner_hwnd();
        if hwnd.is_null() {
            return;
        }
        // SAFETY: Posting to the live tray coordinator after the modal confirm loop ends.
        unsafe {
            if IsWindow(hwnd) != 0 {
                PostMessageW(hwnd, WM_RETRY_UPDATE_RELAUNCH, 0, 0);
            }
        }
    }

    /// Retries a deferred updater relaunch after the unsaved-edits dialog has closed.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Calls [`request_quit_for_update`] with the stashed path, or does nothing when none is pending.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// retry_pending_update_relaunch();
    /// ```
    pub(super) fn retry_pending_update_relaunch() {
        if let Some(relaunch_exe) = PENDING_UPDATE_RELAUNCH.with(|slot| slot.borrow_mut().take()) {
            request_quit_for_update(relaunch_exe);
        }
    }

    /// Runs the persistent Windows `RiftShot` thin shell (Per-Monitor DPI v2, embedded app icon, `i18n`,
    /// customizable global & editor hotkeys, overlay, modern editor, stitcher, About, and Settings).
    ///
    /// The binary is a Windows GUI subsystem executable, so Explorer and autostart launches do not
    /// allocate a console. `FreeConsole` only detaches a parent console previously attached by
    /// [`attach_parent_console`](crate::attach_parent_console) (for example `RiftShot` or
    /// `RiftShot gui` started from a terminal).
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
            lpfnWndProc: Some(super::dispatch::tray_wnd_proc),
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
                if unsafe {
                    try_dispatch_editor_shortcut(msg.hwnd, msg.message, msg.wParam, msg.lParam)
                } {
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
        crate::pin::close_all_pins();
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

        if RELAUNCH_AFTER_UPDATE.with(|slot| slot.borrow().is_none()) {
            if let Some(pending) = PENDING_UPDATE_RELAUNCH.with(|slot| slot.borrow_mut().take()) {
                RELAUNCH_AFTER_UPDATE.with(|slot| *slot.borrow_mut() = Some(pending));
            }
        }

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
}
