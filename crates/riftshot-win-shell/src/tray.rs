//! Windows persistent system tray and global hotkey configuration + Win32 tray message loop.

use serde::{Deserialize, Serialize};

/// Tray menu action identifiers shared across tests and the Win32 tray window procedure.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u16)]
pub enum TrayCommand {
    /// Launch rectangular area capture into the editor.
    CaptureArea = 1001,
    /// Launch rectangular area capture and append directly into the stitcher queue.
    CaptureToStitch = 1002,
    /// Export the current stitcher queue immediately (copy & save dialog).
    ExportStitchQueue = 1003,
    /// Import external PNG/JPEG/WebP files into the stitcher queue.
    ImportToStitchQueue = 1004,
    /// Clear the current stitcher queue.
    ClearStitchQueue = 1005,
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

/// Native Win32 system tray icon, popup menu, and global hotkey event loop.
#[cfg(windows)]
pub mod win32 {
    use std::cell::RefCell;
    use std::mem::size_of;
    use std::ptr;

    use anyhow::{Result, anyhow};
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows_sys::Win32::System::Console::FreeConsole;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey};
    use windows_sys::Win32::UI::Shell::{
        NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW, Shell_NotifyIconW,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AppendMenuW, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, DestroyWindow,
        DispatchMessageW, GetCursorPos, GetMessageW, IDI_APPLICATION, LoadIconW, MF_SEPARATOR,
        MF_STRING, MSG, PostQuitMessage, RegisterClassW, SetForegroundWindow, TPM_BOTTOMALIGN,
        TPM_LEFTALIGN, TrackPopupMenu, TranslateMessage, WM_APP, WM_COMMAND, WM_DESTROY, WM_HOTKEY,
        WM_RBUTTONUP, WNDCLASSW,
    };

    use super::{TrayCommand, default_hotkey_bindings};
    use crate::editor::WinStitchController;
    use crate::editor::win32::{open_editor_window, show_error_box};
    use crate::overlay::WinOverlayAction;
    use crate::overlay::win32::run_selection_overlay;
    use crate::screen::to_wide_null;
    use crate::screen::win32::{
        copy_image_to_clipboard, enable_per_monitor_dpi_aware_v2, open_images_dialog,
        save_image_dialog,
    };

    const WM_TRAY_ICON: u32 = WM_APP + 1;

    thread_local! {
        static STITCH_STATE: RefCell<WinStitchController> = RefCell::new(WinStitchController::new());
    }

    /// Runs the persistent Windows `RiftShot` thin shell (Per-Monitor DPI v2, system tray, global hotkeys).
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
        // SAFETY: Main thread message pump.
        while unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) } > 0 {
            // SAFETY: Dispatch retrieved message.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        for id in registered_ids {
            // SAFETY: Unregistering previously registered hotkey.
            unsafe { UnregisterHotKey(hwnd, id) };
        }
        // SAFETY: Removing tray icon before exit.
        unsafe { Shell_NotifyIconW(NIM_DELETE, &nid) };
        Ok(())
    }

    /// Executes a capture session and routes the result to editor, clipboard, save dialog, or stitcher queue.
    ///
    /// # Arguments
    /// * `hwnd` - Tray owner window handle.
    /// * `default_action` - Action executed when user confirms selection.
    ///
    /// # Returns
    /// * `()` - Errors are surfaced via native `MessageBoxW`.
    ///
    /// # Safety
    /// * `hwnd` must be either null or a valid live Win32 `HWND` on the current thread.
    ///
    /// # Errors / Exceptions
    /// * None. Caught and displayed to the user.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is the live tray window handle on the UI thread.
    /// unsafe { trigger_capture(hwnd, WinOverlayAction::Edit) };
    /// ```
    unsafe fn trigger_capture(hwnd: HWND, default_action: WinOverlayAction) {
        match run_selection_overlay(default_action) {
            Ok(Some((img, WinOverlayAction::Copy))) => {
                // SAFETY: Caller guarantees `hwnd` is a valid live Win32 window handle.
                if let Err(err) = unsafe { copy_image_to_clipboard(hwnd, &img) } {
                    // SAFETY: Caller guarantees `hwnd` is a valid live Win32 window handle.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            }
            Ok(Some((img, WinOverlayAction::Save))) => {
                // SAFETY: Caller guarantees `hwnd` is a valid live Win32 window handle.
                if let Err(err) = unsafe { save_image_dialog(hwnd, &img, "RiftShot.png") } {
                    // SAFETY: Caller guarantees `hwnd` is a valid live Win32 window handle.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            }
            Ok(Some((img, WinOverlayAction::AddToStitch))) => {
                STITCH_STATE.with(|s| {
                    s.borrow_mut().queue_mut().push(img);
                });
            }
            Ok(Some((img, WinOverlayAction::Edit))) => match open_editor_window(img) {
                Ok(Some(to_stitch)) => {
                    STITCH_STATE.with(|s| {
                        s.borrow_mut().queue_mut().push(to_stitch);
                    });
                }
                Ok(None) => {}
                Err(err) => {
                    // SAFETY: Caller guarantees `hwnd` is a valid live Win32 window handle.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            },
            Ok(None) => {}
            Err(err) => {
                // SAFETY: Caller guarantees `hwnd` is a valid live Win32 window handle.
                unsafe { show_error_box(hwnd, &err.to_string()) };
            }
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
                    // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                    unsafe { trigger_capture(hwnd, WinOverlayAction::Edit) };
                } else if wparam == 2 {
                    // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                    unsafe { trigger_capture(hwnd, WinOverlayAction::AddToStitch) };
                }
                0
            }
            WM_TRAY_ICON => {
                if lparam as u32 == WM_RBUTTONUP {
                    show_tray_context_menu(hwnd);
                }
                0
            }
            WM_COMMAND => {
                let cmd = (wparam & 0xFFFF) as u16;
                if cmd == TrayCommand::CaptureArea as u16 {
                    // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                    unsafe { trigger_capture(hwnd, WinOverlayAction::Edit) };
                } else if cmd == TrayCommand::CaptureToStitch as u16 {
                    // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                    unsafe { trigger_capture(hwnd, WinOverlayAction::AddToStitch) };
                } else if cmd == TrayCommand::ImportToStitchQueue as u16 {
                    // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                    match unsafe { open_images_dialog(hwnd, true) } {
                        Ok(imgs) => {
                            STITCH_STATE.with(|s| {
                                let mut guard = s.borrow_mut();
                                for (_, img) in imgs {
                                    guard.queue_mut().push(img);
                                }
                            });
                        }
                        Err(err) => {
                            // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                            unsafe { show_error_box(hwnd, &err.to_string()) };
                        }
                    }
                } else if cmd == TrayCommand::ExportStitchQueue as u16 {
                    let rendered = STITCH_STATE.with(|s| s.borrow().render());
                    match rendered {
                        Ok(stitched) => {
                            // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                            let _ = unsafe { copy_image_to_clipboard(hwnd, &stitched) };
                            // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                            let save_res = unsafe {
                                save_image_dialog(hwnd, &stitched, "RiftShot-Stitched.png")
                            };
                            if let Err(err) = save_res {
                                // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                                unsafe { show_error_box(hwnd, &err.to_string()) };
                            }
                        }
                        Err(err) => {
                            // SAFETY: `hwnd` is the live tray window dispatched by Win32.
                            unsafe { show_error_box(hwnd, &err.to_string()) };
                        }
                    }
                } else if cmd == TrayCommand::ClearStitchQueue as u16 {
                    STITCH_STATE.with(|s| s.borrow_mut().queue_mut().clear());
                } else if cmd == TrayCommand::Quit as u16 {
                    // SAFETY: Terminates tray window and message loop.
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

    /// Displays the right-click context menu anchored at the cursor for the Windows system tray icon.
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
        let queued = STITCH_STATE.with(|s| s.borrow().queue().len());
        let items: [(u16, String); 5] = [
            (
                TrayCommand::CaptureArea as u16,
                "Capture Area (Ctrl+Alt+A)".to_string(),
            ),
            (
                TrayCommand::CaptureToStitch as u16,
                "Capture & Add to Stitch (Ctrl+Alt+S)".to_string(),
            ),
            (
                TrayCommand::ImportToStitchQueue as u16,
                "Import Images to Stitch Queue...".to_string(),
            ),
            (
                TrayCommand::ExportStitchQueue as u16,
                format!("Stitch & Save Queue ({queued} images)..."),
            ),
            (
                TrayCommand::ClearStitchQueue as u16,
                "Clear Stitch Queue".to_string(),
            ),
        ];

        for (id, label) in items {
            let wide = to_wide_null(&label);
            // SAFETY: Valid `hmenu` and NUL-terminated UTF-16 label.
            unsafe { AppendMenuW(hmenu, MF_STRING, usize::from(id), wide.as_ptr()) };
        }
        // SAFETY: Valid `hmenu`.
        unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null()) };
        let quit_lbl = to_wide_null("Quit RiftShot");
        // SAFETY: Valid `hmenu` and UTF-16 label.
        unsafe {
            AppendMenuW(
                hmenu,
                MF_STRING,
                usize::from(TrayCommand::Quit as u16),
                quit_lbl.as_ptr(),
            );
        }

        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Valid `POINT` output pointer.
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
            DestroyMenu(hmenu);
        }
    }
}
