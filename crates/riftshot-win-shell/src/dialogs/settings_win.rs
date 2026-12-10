//! Modern Windows Settings & Shortcuts window (`i18n` selector + click-to-record shortcut pills).

use std::cell::RefCell;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::codec::OutputQuality;
use riftshot_core::settings::{AppSettings, KeyCombo, PlatformKind, ShortcutAction};
use windows_sys::Win32::Foundation::{HWND, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, HBRUSH, HFONT, InvalidateRect,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RETURN, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, IDC_ARROW, IsIconic, IsWindow, LoadCursorW, RegisterClassW,
    SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, SetWindowTextW, ShowWindow, WM_KEYDOWN,
    WM_SYSKEYDOWN, WNDCLASSW, WS_CAPTION, WS_CLIPCHILDREN, WS_OVERLAPPED, WS_SYSMENU,
    WS_THICKFRAME,
};

use super::settings_edit::{create_settings_edit, edit_text, set_edit_text};
use super::settings_proc::settings_wnd_proc;
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::apply_modern_window_chrome;
use crate::screen::to_wide_null;
use crate::state::{apply_and_save_settings, current_settings, wtr};
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted, get_window_dpi,
};
use crate::ui::{UiRect, rgb_to_colorref, scale_for_dpi};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum SettingsHitTarget {
    LanguageDropdown,
    CopyQuality(OutputQuality),
    SaveQuality(OutputQuality),
    CaptureDelay(u32),
    BrowseDirectory,
    ShortcutPill(ShortcutAction),
    LaunchAtLogin(bool),
    HistoryEnabled(bool),
    ResetDefaults,
    Cancel,
    SaveApply,
}

pub(super) struct SettingsWindowState {
    pub(super) hwnd: HWND,
    pub(super) dpi: u32,
    pub(super) draft: AppSettings,
    pub(super) recording: Option<ShortcutAction>,
    pub(super) error_msg: Option<String>,
    pub(super) hovered: Option<SettingsHitTarget>,
    pub(super) pressed: Option<SettingsHitTarget>,
    pub(super) scroll_y: i32,
    pub(super) scroll_max: i32,
    pub(super) wheel_accum: i32,
    pub(super) viewport_top: i32,
    pub(super) viewport_bottom: i32,
    pub(super) last_edit_scroll: i32,
    pub(super) last_edit_cw: i32,
    pub(super) last_edit_ch: i32,
    pub(super) dropdown_open: bool,
    pub(super) title_font: HFONT,
    pub(super) sec_font: HFONT,
    pub(super) body_font: HFONT,
    pub(super) caption_font: HFONT,
    pub(super) mono_font: HFONT,
    pub(super) white_brush: HBRUSH,
    pub(super) lang_pill_rect: UiRect,
    pub(super) copy_compressed_rect: UiRect,
    pub(super) copy_original_rect: UiRect,
    pub(super) save_compressed_rect: UiRect,
    pub(super) save_original_rect: UiRect,
    pub(super) delay_chip_rects: [UiRect; 4],
    pub(super) shortcut_rects: Vec<(ShortcutAction, UiRect)>,
    pub(super) reset_rect: UiRect,
    pub(super) cancel_rect: UiRect,
    pub(super) save_rect: UiRect,
    pub(super) launch_off_rect: UiRect,
    pub(super) launch_on_rect: UiRect,
    pub(super) history_off_rect: UiRect,
    pub(super) history_on_rect: UiRect,
    pub(super) browse_dir_rect: UiRect,
    pub(super) dir_edit: HWND,
    pub(super) template_edit: HWND,
    pub(super) history_limit_edit: HWND,
}
thread_local! {
    pub(super) static SETTINGS_WIN: RefCell<Option<SettingsWindowState>> = const { RefCell::new(None) };
}

/// Opens or focuses the modern Settings & Shortcuts window.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once visible and focused.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// show_settings_window()?;
/// ```
pub fn show_settings_window() -> Result<()> {
    let existing = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        // SAFETY: Validating live handle.
        if unsafe { IsWindow(hwnd) } != 0 {
            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.draft = current_settings();
                    s.draft.launch_at_login = crate::autostart::is_enabled();
                    s.recording = None;
                    s.error_msg = None;
                    s.scroll_y = 0;
                    s.wheel_accum = 0;
                    s.hovered = None;
                    s.pressed = None;
                    set_edit_text(s.dir_edit, &s.draft.save_directory);
                    set_edit_text(s.template_edit, &s.draft.filename_template);
                    set_edit_text(s.history_limit_edit, &s.draft.history_limit.to_string());
                }
            });
            refresh_settings_if_open();
            // SAFETY: Showing and focusing existing Settings window.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                SetForegroundWindow(hwnd);
                SetFocus(hwnd);
            }
            return Ok(());
        }
    }

    // SAFETY: Current module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let cls = to_wide_null("RiftShotModernSettingsClass");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(settings_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: cls.as_ptr(),
    };
    // SAFETY: Valid `WNDCLASSW`.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null(wtr("settings.window_title"));
    // SAFETY: Creating Settings & Shortcuts window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_THICKFRAME | WS_CLIPCHILDREN,
            100,
            100,
            584,
            894,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed for Settings window"));
    }

    // SAFETY: Querying DPI, attaching icons, rounding corners, and centering.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let win_w = scale_for_dpi(584, dpi);
    let win_h = scale_for_dpi(740, dpi);
    // SAFETY: `hwnd` is a newly created valid window handle on this UI thread.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
    }

    let title_font = create_ui_font_weighted(scale_for_dpi(21, dpi), UiFontWeight::Semibold, false);
    let sec_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);
    let body_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let caption_font =
        create_ui_font_weighted(scale_for_dpi(12, dpi), UiFontWeight::Regular, false);
    let mono_font = create_ui_font_weighted(scale_for_dpi(12, dpi), UiFontWeight::Semibold, true);
    // SAFETY: Creating pure white brush for borderless pill `EDIT` controls.
    let white_brush = unsafe { CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS)) };

    SETTINGS_WIN.with(|slot| {
        *slot.borrow_mut() = Some(SettingsWindowState {
            hwnd,
            dpi,
            draft: current_settings(),
            recording: None,
            error_msg: None,
            hovered: None,
            pressed: None,
            scroll_y: 0,
            scroll_max: 0,
            wheel_accum: 0,
            viewport_top: 0,
            viewport_bottom: 0,
            last_edit_scroll: -1,
            last_edit_cw: -1,
            last_edit_ch: -1,
            dropdown_open: false,
            title_font,
            sec_font,
            body_font,
            caption_font,
            mono_font,
            white_brush,
            lang_pill_rect: UiRect::default(),
            copy_compressed_rect: UiRect::default(),
            copy_original_rect: UiRect::default(),
            save_compressed_rect: UiRect::default(),
            save_original_rect: UiRect::default(),
            delay_chip_rects: [UiRect::default(); 4],
            shortcut_rects: Vec::new(),
            reset_rect: UiRect::default(),
            cancel_rect: UiRect::default(),
            save_rect: UiRect::default(),
            launch_off_rect: UiRect::default(),
            launch_on_rect: UiRect::default(),
            history_off_rect: UiRect::default(),
            history_on_rect: UiRect::default(),
            browse_dir_rect: UiRect::default(),
            dir_edit: create_settings_edit(
                hwnd,
                hinstance,
                &current_settings().save_directory,
                mono_font,
            ),
            template_edit: create_settings_edit(
                hwnd,
                hinstance,
                &current_settings().filename_template,
                mono_font,
            ),
            history_limit_edit: create_settings_edit(
                hwnd,
                hinstance,
                &current_settings().history_limit.to_string(),
                mono_font,
            ),
        });
    });

    // SAFETY: Showing and focusing Settings window.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
    }
    Ok(())
}

/// Returns whether `hwnd` is the open Settings window currently recording a shortcut keystroke.
///
/// Used by the central message loop so recorded keystrokes (`WM_KEYDOWN` / `WM_SYSKEYDOWN`)
/// always reach `settings_wnd_proc` directly.
///
/// # Arguments
/// * `msg_hwnd` - Target window handle from `MSG::hwnd`.
/// * `msg` - Win32 message ID.
/// * `wparam` - Virtual key code.
///
/// # Returns
/// * `bool` - `true` when consumed by active shortcut recording.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if try_dispatch_settings_recorder(msg.hwnd, msg.message, msg.wParam) { continue; }
/// ```
pub fn try_dispatch_settings_recorder(msg_hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    if msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN {
        return false;
    }
    let vk = wparam as u16;
    let action = SETTINGS_WIN.with(|slot| {
        let guard = slot.borrow();
        let s = guard.as_ref()?;
        if s.hwnd == msg_hwnd && s.recording.is_some() {
            return Some((s.hwnd, ptr::null_mut()));
        }
        if vk == 0x09
            && s.recording.is_none()
            && (msg_hwnd == s.dir_edit
                || msg_hwnd == s.template_edit
                || msg_hwnd == s.history_limit_edit
                || msg_hwnd == s.hwnd)
        {
            let next = if msg_hwnd == s.dir_edit {
                s.template_edit
            } else if msg_hwnd == s.template_edit {
                s.history_limit_edit
            } else {
                s.dir_edit
            };
            return Some((s.hwnd, next));
        }
        None
    });
    if let Some((h, next_focus)) = action {
        if next_focus.is_null() {
            handle_settings_key(h, wparam);
        } else {
            // SAFETY: Cycling keyboard focus between the two child EDIT controls.
            unsafe {
                SetFocus(next_focus);
                InvalidateRect(h, ptr::null(), 0);
            }
        }
        true
    } else {
        false
    }
}

/// Refreshes the Settings window title and repaints all localized controls if open.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Updates title and invalidates window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_settings_if_open();
/// ```
pub fn refresh_settings_if_open() {
    let hwnd = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = hwnd {
        // SAFETY: Updating title and repainting live window.
        unsafe {
            if IsWindow(h) != 0 {
                let t = to_wide_null(wtr("settings.window_title"));
                SetWindowTextW(h, t.as_ptr());
                InvalidateRect(h, ptr::null(), 0);
            }
        }
    }
}

/// Destroys the Settings window and releases its GDI fonts during shutdown.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Cleans up HWND and fonts.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// destroy_settings_window();
/// ```
pub fn destroy_settings_window() {
    let state = SETTINGS_WIN.with(|slot| slot.borrow_mut().take());
    if let Some(s) = state {
        // SAFETY: Destroying owned window and GDI fonts.
        unsafe {
            if IsWindow(s.hwnd) != 0 {
                DestroyWindow(s.hwnd);
            }
            for f in [
                s.title_font,
                s.sec_font,
                s.body_font,
                s.caption_font,
                s.mono_font,
            ] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
            if !s.white_brush.is_null() {
                DeleteObject(s.white_brush);
            }
        }
    }
}

/// Processes key presses inside the Settings & Shortcuts window (recording or `Esc`/`Enter`).
///
/// # Arguments
/// * `hwnd` - Settings window handle.
/// * `wparam` - Virtual-key code from `WM_KEYDOWN` / `WM_SYSKEYDOWN`.
///
/// # Returns
/// * `()` - Records shortcut, cancels recording, or commits/hides the dialog.
///
/// # Errors / Exceptions
/// * Validation errors are captured into `SettingsWindowState::error_msg` and displayed inline.
///
/// # Examples
/// ```ignore
/// handle_settings_key(hwnd, wparam);
/// ```
pub(super) fn handle_settings_key(hwnd: HWND, wparam: WPARAM) {
    let vk = wparam as u16;
    let rec_action = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().and_then(|s| s.recording));

    if let Some(action) = rec_action {
        if vk == VK_ESCAPE {
            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.recording = None;
                    s.error_msg = None;
                }
            });
            // SAFETY: Repainting cancelled recording state.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            return;
        }

        // Ignore standalone modifier key-down events while waiting for the trigger key
        if matches!(vk, 0x10..=0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
            return;
        }

        // SAFETY: `GetKeyState` has no preconditions.
        let (ctrl, alt, shift, win) = unsafe {
            let c = (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0;
            let a = (GetKeyState(i32::from(VK_MENU)) as u16 & 0x8000) != 0;
            let sh = (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0;
            let lw = (GetKeyState(i32::from(VK_LWIN)) as u16 & 0x8000) != 0;
            let rw = (GetKeyState(i32::from(VK_RWIN)) as u16 & 0x8000) != 0;
            (c, a, sh, lw || rw)
        };

        SETTINGS_WIN.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(s) = guard.as_mut() else {
                return;
            };
            let Some(combo) = KeyCombo::from_win32_vk(vk, ctrl, alt, shift, win) else {
                s.error_msg = Some(riftshot_core::i18n::builtin_catalog().translate_args(
                    &s.draft.language,
                    "settings.err.reserved",
                    &[("combo", &format!("0x{vk:02X}"))],
                ));
                return;
            };
            match s.draft.shortcuts.try_set_validated(
                action,
                combo,
                PlatformKind::Windows,
                &s.draft.language,
            ) {
                Ok(()) => {
                    s.recording = None;
                    s.error_msg = None;
                }
                Err(err) => {
                    let msg = match err {
                        riftshot_core::error::CoreError::InvalidArgument { detail } => detail,
                        other => other.to_string(),
                    };
                    s.error_msg = Some(msg);
                }
            }
        });
        // SAFETY: Repainting updated shortcut pill / validation error.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        return;
    }

    if vk == VK_ESCAPE {
        // SAFETY: Hiding Settings window on `Esc`.
        unsafe { ShowWindow(hwnd, SW_HIDE) };
    } else if vk == VK_RETURN {
        commit_settings_save(hwnd);
    }
}

/// Saves draft settings, refreshes global hotkeys & all open windows, and hides the Settings window.
///
/// # Arguments
/// * `hwnd` - Settings window handle.
///
/// # Returns
/// * `()` - Persists validated settings to disk and hides `hwnd`, or displays inline error text.
///
/// # Errors / Exceptions
/// * Persistence/validation failures are surfaced inside the window's inline error banner.
///
/// # Examples
/// ```ignore
/// commit_settings_save(hwnd);
/// ```
pub(super) fn commit_settings_save(hwnd: HWND) {
    let mut invalid_history = false;
    SETTINGS_WIN.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            s.draft.save_directory = edit_text(s.dir_edit);
            s.draft.filename_template = edit_text(s.template_edit);
            match edit_text(s.history_limit_edit).trim().parse::<u32>() {
                Ok(value) if value <= 100 => {
                    s.draft.history_limit = riftshot_core::settings::clamp_history_limit(value);
                }
                _ => {
                    s.error_msg =
                        Some(crate::state::wtr("settings.history_limit_invalid").to_string());
                    invalid_history = true;
                }
            }
        }
    });
    if invalid_history {
        // SAFETY: Repainting the inline validation banner.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        return;
    }
    let draft_opt = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.draft.clone()));
    let Some(draft) = draft_opt else {
        return;
    };
    let launch_at_login = draft.launch_at_login;
    match apply_and_save_settings(draft) {
        Ok(_) => {
            if let Err(err) = crate::autostart::set_enabled(launch_at_login) {
                SETTINGS_WIN.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut() {
                        s.error_msg = Some(err.to_string());
                    }
                });
                // SAFETY: Repainting autostart error banner.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                return;
            }
            crate::tray::win32::notify_settings_updated(true);
            // SAFETY: Hiding Settings window on clean save.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
        }
        Err(err) => {
            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.error_msg = Some(err.to_string());
                }
            });
            // SAFETY: Repainting validation error banner.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    }
}
