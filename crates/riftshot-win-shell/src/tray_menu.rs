//! Localized Win32 system tray popup context menu builder for `RiftShot`.

use std::ptr;

use riftshot_core::i18n::available_locales;
use riftshot_core::settings::ShortcutAction;
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, GetCursorPos, MF_CHECKED, MF_POPUP, MF_SEPARATOR,
    MF_STRING, PostMessageW, SetForegroundWindow, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TrackPopupMenu,
    WM_NULL,
};

use crate::screen::to_wide_null;
use crate::state::{current_settings, shortcut_badge, wtr, wtr_args};
use crate::tray::{TrayCommand, escape_win32_menu_amp};

/// Displays the localized context menu (including Language submenu, Settings, and manual Update check) at the cursor.
///
/// # Arguments
/// * `hwnd` - Hidden tray coordinator window handle.
/// * `id_lang_base` - Base `WM_COMMAND` identifier assigned to dynamic language submenu items.
///
/// # Returns
/// * `()` - Pops up the localized tray `HMENU` and destroys it cleanly afterwards.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// show_tray_context_menu(hwnd, 1300);
/// ```
pub(crate) fn show_tray_context_menu(hwnd: HWND, id_lang_base: u16) {
    // SAFETY: Paired with `DestroyMenu` below (`DestroyMenu` recursively destroys attached submenus).
    let hmenu = unsafe { CreatePopupMenu() };
    if hmenu.is_null() {
        return;
    }

    let cap_lbl = wtr_args(
        "menu.capture_area",
        &[("shortcut", &shortcut_badge(ShortcutAction::CaptureArea))],
    );
    let cap_stitch_lbl = wtr_args(
        "menu.capture_stitch",
        &[("shortcut", &shortcut_badge(ShortcutAction::CaptureToStitch))],
    );

    let add_item = |id: TrayCommand, label: &str| {
        let escaped = escape_win32_menu_amp(label);
        let wide = to_wide_null(&escaped);
        // SAFETY: Valid `hmenu` and NUL-terminated UTF-16 label.
        unsafe { AppendMenuW(hmenu, MF_STRING, usize::from(id as u16), wide.as_ptr()) };
    };
    let add_sep = || {
        // SAFETY: Valid `hmenu`.
        unsafe { AppendMenuW(hmenu, MF_SEPARATOR, 0, ptr::null()) };
    };

    add_item(TrayCommand::CaptureArea, &cap_lbl);
    add_item(TrayCommand::CaptureToStitch, &cap_stitch_lbl);
    let delay_secs = current_settings().capture_delay_secs.to_string();
    let delay_lbl = wtr_args("menu.capture_delayed", &[("seconds", delay_secs.as_str())]);
    add_item(TrayCommand::CaptureDelayed, &delay_lbl);
    add_item(TrayCommand::CaptureWindow, wtr("menu.capture_window"));
    add_item(TrayCommand::CaptureControl, wtr("menu.capture_control"));
    add_item(TrayCommand::RepeatLastRegion, wtr("menu.repeat_region"));
    add_item(TrayCommand::ScrollCapture, wtr("menu.scroll_capture"));
    add_item(TrayCommand::QuickPin, wtr("menu.quick_pin"));
    crate::history_menu::append_history_submenu(hmenu);
    add_item(TrayCommand::PasteEditor, wtr("menu.paste_editor"));
    add_item(TrayCommand::PasteStitch, wtr("menu.paste_stitch"));
    add_item(TrayCommand::PasteClipboardPin, wtr("menu.paste_pin"));
    let (pin_total, pin_ct) = crate::pin::active_pin_counts();
    if pin_total > 0 {
        add_sep();
        if pin_ct > 0 {
            add_item(
                TrayCommand::UnlockClickThroughPins,
                wtr("menu.pin_unlock_all"),
            );
        }
        let close_pins_lbl = wtr_args("menu.pin_close_all", &[("count", &pin_total.to_string())]);
        add_item(TrayCommand::CloseAllPins, &close_pins_lbl);
    }
    add_sep();
    add_item(TrayCommand::OpenStitcher, wtr("menu.open_stitcher"));
    add_item(TrayCommand::OpenImageInEditor, wtr("menu.open_editor"));
    add_item(
        TrayCommand::ImportToStitchQueue,
        wtr("menu.import_to_stitcher"),
    );
    add_sep();
    add_item(
        TrayCommand::SettingsShortcuts,
        wtr("menu.settings_shortcuts"),
    );
    {
        let label = escape_win32_menu_amp(wtr("menu.launch_at_login"));
        let wide = to_wide_null(&label);
        let flags = MF_STRING
            | if current_settings().launch_at_login {
                MF_CHECKED
            } else {
                0
            };
        // SAFETY: Valid `hmenu` and NUL-terminated UTF-16 label.
        unsafe {
            AppendMenuW(
                hmenu,
                flags,
                usize::from(TrayCommand::ToggleLaunchAtLogin as u16),
                wide.as_ptr(),
            );
        }
    }

    // Dynamic Language submenu populated from all compiled-in `i18n` bundles
    // SAFETY: Creating submenu attached to `hmenu` (freed automatically when `DestroyMenu(hmenu)` runs).
    let lang_menu = unsafe { CreatePopupMenu() };
    if !lang_menu.is_null() {
        let active_lang = current_settings().language;
        for (idx, loc) in available_locales().iter().enumerate() {
            let item_lbl = if loc.native_name == loc.english_name {
                loc.native_name.clone()
            } else {
                format!("{} ({})", loc.native_name, loc.english_name)
            };
            let wide_item = to_wide_null(&escape_win32_menu_amp(&item_lbl));
            let flags = MF_STRING
                | if loc.code == active_lang {
                    MF_CHECKED
                } else {
                    0
                };
            let cmd_id = usize::from(id_lang_base) + idx;
            // SAFETY: Valid `lang_menu` and NUL-terminated UTF-16 string.
            unsafe { AppendMenuW(lang_menu, flags, cmd_id, wide_item.as_ptr()) };
        }
        let wide_lang_title = to_wide_null(&escape_win32_menu_amp(wtr("menu.language")));
        // SAFETY: Attaching `lang_menu` popup submenu to `hmenu`.
        unsafe {
            AppendMenuW(
                hmenu,
                MF_POPUP,
                lang_menu as usize,
                wide_lang_title.as_ptr(),
            );
        }
    }

    add_item(TrayCommand::CheckForUpdates, wtr("menu.check_updates"));
    add_item(TrayCommand::About, wtr("menu.about"));
    add_sep();
    add_item(TrayCommand::Quit, wtr("menu.quit"));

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
