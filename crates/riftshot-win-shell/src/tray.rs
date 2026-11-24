//! Windows persistent system tray, global hotkey configuration, and single-loop Win32 window coordinator.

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
    /// Display the About `RiftShot` dialog.
    About = 1008,
    /// Terminate `RiftShot` cleanly.
    Quit = 1099,
}

/// Configurable global hotkey binding record for the Windows shell.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct HotkeyBinding {
    /// Win32 hotkey identifier.
    pub id: i32,
    /// Win32 modifier bitmask (`MOD_ALT`, `MOD_CONTROL`, `MOD_SHIFT`, `MOD_NOREPEAT`).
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

/// Native Win32 system tray icon, popup menu, global hotkeys, and modeless window coordinator.
#[cfg(windows)]
pub mod win32 {
    use std::cell::Cell;
    use std::mem::size_of;
    use std::ptr;
    use std::time::Duration;

    use anyhow::{Result, anyhow};
    use riftshot_core::image_buf::RgbaImage;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::Graphics::Dwm::DwmFlush;
    use windows_sys::Win32::System::Console::FreeConsole;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetMessageW, IDI_APPLICATION, LoadIconW, MF_SEPARATOR,
        MF_STRING, MSG, PostMessageW, PostQuitMessage, RegisterClassW, SetForegroundWindow,
        TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, WM_APP, WM_COMMAND,
        WM_DESTROY, WM_HOTKEY, WM_KEYDOWN, WM_LBUTTONUP, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
    };

    use super::{TrayCommand, default_hotkey_bindings};
    use crate::editor::win32::{
        close_all_editor_windows, open_editor_window, try_dispatch_editor_shortcut,
    };
    use crate::overlay::WinOverlayAction;
    use crate::overlay::win32::{dismiss_active_overlay, start_selection_overlay};
    use crate::screen::to_wide_null;
    use crate::screen::win32::{
        copy_image_to_clipboard, enable_per_monitor_dpi_aware_v2, open_images_dialog,
        save_image_dialog,
    };
    use crate::stitcher::win32::{
        append_image_and_show, clear_stitch_queue, destroy_stitcher_window,
        export_stitch_queue_direct, hide_stitcher_for_capture, show_stitcher_window,
        stitch_queue_len,
    };
    use crate::ui::gdi::{show_error_box, show_info_box};

    const WM_TRAY_ICON: u32 = WM_APP + 1;

    thread_local! {
        static TRAY_HWND: Cell<HWND> = const { Cell::new(ptr::null_mut()) };
    }

    /// Returns the live hidden tray coordinator window handle on the UI thread.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `HWND` - Coordinator window handle (or null before startup).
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

    /// Runs the persistent Windows `RiftShot` thin shell (Per-Monitor DPI v2, system tray, global hotkeys,
    /// overlay, `FastStone`-style editor, and persistent Multi-Image Stitcher on one unified event loop).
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
        let _ = enable_per_monitor_dpi_aware_v2();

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

        // Register persistent tray icon
        // SAFETY: `NOTIFYICONDATAW` is a plain C struct valid when zero-initialized.
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = hwnd;
        nid.uID = 1;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = WM_TRAY_ICON;
        // SAFETY: Standard Win32 application icon.
        nid.hIcon = unsafe { LoadIconW(ptr::null_mut(), IDI_APPLICATION) };
        let tip = to_wide_null("RiftShot (Ctrl+Alt+A Capture | Ctrl+Alt+S Stitch)");
        let copy_len = tip.len().min(nid.szTip.len() - 1);
        nid.szTip[..copy_len].copy_from_slice(&tip[..copy_len]);
        // SAFETY: `nid` has valid `cbSize` and window handle.
        unsafe { Shell_NotifyIconW(NIM_ADD, &nid) };

        // Register global hotkeys with graceful conflict handling
        let bindings = default_hotkey_bindings();
        let mut registered_ids = Vec::new();
        for b in bindings {
            // SAFETY: Valid window handle and hotkey id.
            if unsafe { RegisterHotKey(hwnd, b.id, b.modifiers, b.virtual_key) } != 0 {
                registered_ids.push(b.id);
            } else {
                tracing::warn!(hotkey_id = b.id, "global hotkey registration conflict");
            }
        }

        // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: Main thread message pump driving tray, overlay, editor, and stitcher windows.
        while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
            if msg.message == WM_KEYDOWN {
                // SAFETY: `msg.hwnd` was delivered by `GetMessageW` on this UI thread.
                if unsafe { try_dispatch_editor_shortcut(msg.hwnd, msg.wParam) } {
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

        for id in registered_ids {
            // SAFETY: Unregistering previously registered hotkey.
            unsafe { UnregisterHotKey(hwnd, id) };
        }
        // SAFETY: Removing tray icon before exit.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
        TRAY_HWND.with(|slot| slot.set(ptr::null_mut()));
        Ok(())
    }

    /// Waits briefly for DWM composition so closing menus or hidden windows vanish before screen `BitBlt`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Synchronizes one compositor frame.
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
    /// * `default_action` - Primary confirm action (`Edit` or `AddToStitch`).
    /// * `wait_settle` - `true` when invoked from a closing popup menu or hidden Stitcher window.
    /// * `restore_stitcher_on_cancel` - Whether cancelling should restore the Stitcher window.
    ///
    /// # Returns
    /// * `()` - Errors are surfaced via native `MessageBoxW`.
    ///
    /// # Errors / Exceptions
    /// * None. Caught and displayed to the user.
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
        if let Err(err) = start_selection_overlay(default_action, restore_stitcher_on_cancel) {
            if restore_stitcher_on_cancel {
                let _ = show_stitcher_window();
            }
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
        let owner = tray_owner_hwnd();
        match action {
            WinOverlayAction::Copy => {
                // SAFETY: `owner` is the live tray coordinator window handle.
                if let Err(err) = unsafe { copy_image_to_clipboard(owner, &img) } {
                    // SAFETY: `owner` is live.
                    unsafe { show_error_box(owner, &err.to_string()) };
                }
            }
            WinOverlayAction::Save => {
                // SAFETY: `owner` is live.
                if let Err(err) = unsafe { save_image_dialog(owner, &img, "RiftShot.png") } {
                    // SAFETY: `owner` is live.
                    unsafe { show_error_box(owner, &err.to_string()) };
                }
            }
            WinOverlayAction::Edit => {
                open_editor_from_coordinator(img);
            }
            WinOverlayAction::AddToStitch => {
                send_image_to_stitcher(img, None);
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

    /// Opens a modeless `FastStone`-style annotation editor window for `image`.
    ///
    /// # Arguments
    /// * `image` - RGBA8 image to annotate.
    ///
    /// # Returns
    /// * `()` - Displays error box if window creation fails.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// open_editor_from_coordinator(img);
    /// ```
    pub fn open_editor_from_coordinator(image: RgbaImage) {
        if let Err(err) = open_editor_window(image) {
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
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Called by Win32 message dispatch on the tray thread.
    ///
    /// # Errors / Exceptions
    /// * None. Unhandled messages forward to `DefWindowProcW`.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `WNDCLASSW::lpfnWndProc`.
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
                    show_tray_context_menu(hwnd);
                }
                0
            }
            WM_COMMAND => {
                let cmd = (wparam & 0xFFFF) as u16;
                if cmd == TrayCommand::CaptureArea as u16 {
                    start_capture(WinOverlayAction::Edit, true, false);
                } else if cmd == TrayCommand::CaptureToStitch as u16 {
                    start_capture(WinOverlayAction::AddToStitch, true, false);
                } else if cmd == TrayCommand::OpenStitcher as u16 {
                    if let Err(err) = show_stitcher_window() {
                        // SAFETY: `hwnd` is the live tray coordinator window.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                } else if cmd == TrayCommand::OpenImageInEditor as u16 {
                    // SAFETY: `hwnd` is the live tray coordinator window.
                    match unsafe { open_images_dialog(hwnd, false) } {
                        Ok(imgs) => {
                            if let Some((_, first)) = imgs.into_iter().next() {
                                open_editor_from_coordinator(first);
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
                } else if cmd == TrayCommand::About as u16 {
                    let body = format!(
                        "RiftShot v{}\n\
                         Thin native Windows shell (Win32 / Per-Monitor DPI v2 / GDI) + shared pure-Rust riftshot-core.\n\n\
                         Shortcuts:\n\
                         • Ctrl+Alt+A — Capture Area → Annotation Editor\n\
                         • Ctrl+Alt+S — Capture & Add to Multi-Image Stitcher",
                        env!("CARGO_PKG_VERSION")
                    );
                    // SAFETY: `hwnd` is the live tray coordinator window.
                    unsafe { show_info_box(hwnd, "About RiftShot", &body) };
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

    /// Displays the context menu anchored at the cursor when the user left- or right-clicks the tray icon.
    ///
    /// # Arguments
    /// * `hwnd` - Owner tray window handle.
    ///
    /// # Returns
    /// * `()` - Tracks and destroys the temporary popup menu.
    ///
    /// # Errors / Exceptions
    /// * None. Fails gracefully if menu creation returns null.
    ///
    /// # Examples
    /// ```ignore
    /// show_tray_context_menu(hwnd);
    /// ```
    fn show_tray_context_menu(hwnd: HWND) {
        // SAFETY: Paired with `DestroyMenu` below.
        let hmenu = unsafe { CreatePopupMenu() };
        if hmenu.is_null() {
            return;
        }
        let queued = stitch_queue_len();
        let open_stitch_lbl = if queued > 0 {
            format!("Open Multi-Image Stitcher ({queued} images)...")
        } else {
            "Open Multi-Image Stitcher...".to_string()
        };

        let add_item = |id: TrayCommand, label: &str| {
            let wide = to_wide_null(label);
            // SAFETY: Valid `hmenu` and NUL-terminated UTF-16 label.
            unsafe { AppendMenuW(hmenu, MF_STRING, usize::from(id as u16), wide.as_ptr()) };
        };
        let add_sep = || {
            // SAFETY: Valid `hmenu`.
            unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null()) };
        };

        add_item(TrayCommand::CaptureArea, "Capture Area (Ctrl+Alt+A)");
        add_item(
            TrayCommand::CaptureToStitch,
            "Capture && Add to Stitcher (Ctrl+Alt+S)",
        );
        add_sep();
        add_item(TrayCommand::OpenStitcher, &open_stitch_lbl);
        add_item(TrayCommand::OpenImageInEditor, "Open Image in Editor...");
        add_item(
            TrayCommand::ImportToStitchQueue,
            "Import Images to Stitcher...",
        );
        add_sep();
        add_item(TrayCommand::About, "About RiftShot");
        add_sep();
        add_item(TrayCommand::Quit, "Quit RiftShot");

        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Standard Win32 tray menu sequence with `WM_NULL` post to ensure clean dismiss.
        unsafe {
            GetCursorPos(&mut pt);
            SetForegroundWindow(hwnd);
            TrackPopupMenu(
                hmenu,
                TPM_BOTTOMALIGN | TPM_LEFTALIGN,
                pt.x,
                pt.y,
                0,
                hwnd,
                ptr::null(),
            );
            PostMessageW(hwnd, WM_NULL, 0, 0);
            DestroyMenu(hmenu);
        }
    }
}
