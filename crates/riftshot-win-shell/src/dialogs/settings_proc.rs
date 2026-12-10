//! Win32 window procedure for the modern Settings & Shortcuts window.
//!
//! Split from `settings_win` so window creation and shortcut commit stay under the 1000-line cap.

use std::ptr;

use riftshot_core::i18n::available_locales;
use riftshot_core::settings::{AppSettings, PlatformKind};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, HDC, InvalidateRect, PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, MINMAXINFO, SW_HIDE, ShowWindow, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLOREDIT, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SIZE,
    WM_SYSKEYDOWN,
};

use super::settings_edit::set_edit_text;
use super::settings_helpers::hit_test_settings;
use super::settings_paint::{paint_settings_frame, reposition_settings_edits};
use super::settings_win::{
    SETTINGS_WIN, SettingsHitTarget, commit_settings_save, handle_settings_key,
};
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::{
    WM_MOUSELEAVE_MSG, border_resize_hit, set_interactive_cursor, set_resize_cursor,
    show_modern_dropdown_menu, track_mouse_leave,
};
use crate::state::{current_settings, switch_language, wtr};
use crate::ui::{rgb_to_colorref, scale_for_dpi};

/// Win32 window procedure for the modern Settings & Shortcuts window.
///
/// # Arguments
/// * `hwnd` - Settings window handle.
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
/// wc.lpfnWndProc = Some(settings_wnd_proc);
/// ```
pub(super) unsafe extern "system" fn settings_wnd_proc(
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
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying current client size for child edit repositioning.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);
            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    // SAFETY: Child edits belong to this live window.
                    unsafe { reposition_settings_edits(s, cw, ch) };
                }
            });
            // SAFETY: Repainting the reflowed card layout after a frame resize.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }

        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying client size for clipped edit repositioning.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);
            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    let step_px = scale_for_dpi(48, s.dpi);
                    s.wheel_accum -= i32::from(delta) * step_px;
                    let dy = s.wheel_accum / 120;
                    if dy != 0 {
                        s.wheel_accum -= dy * 120;
                        s.scroll_y = (s.scroll_y + dy).clamp(0, s.scroll_max);
                        // SAFETY: Child edits belong to this live window.
                        unsafe { reposition_settings_edits(s, cw, ch) };
                    }
                }
            });
            // SAFETY: Repainting scrolled settings content.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let dpi = SETTINGS_WIN.with(|slot| slot.borrow().as_ref().map_or(96, |s| s.dpi));
                // SAFETY: `lparam` points to a valid writable `MINMAXINFO` struct.
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = scale_for_dpi(584, dpi);
                mmi.ptMinTrackSize.y = scale_for_dpi(480, dpi);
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
        WM_COMMAND => {
            let notify_code = ((wparam >> 16) & 0xFFFF) as u16;
            if notify_code == 0x0100 || notify_code == 0x0200 {
                // SAFETY: Repainting `2px #0071e3` pill focus ring when `EDIT` focus changes.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc_edit = wparam as HDC;
            let brush = SETTINGS_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map_or(ptr::null_mut(), |s| s.white_brush)
            });
            if !hdc_edit.is_null() && !brush.is_null() {
                // SAFETY: Styling borderless pill `EDIT` interior with `#ffffff` and `#1d1d1f` ink.
                unsafe {
                    SetBkColor(hdc_edit, rgb_to_colorref(DesignTokens::CANVAS));
                    SetTextColor(hdc_edit, rgb_to_colorref(DesignTokens::INK));
                }
                return brush as LRESULT;
            }
            // SAFETY: Default handler fallback.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            // SAFETY: Resize grips take the sizing cursor; otherwise the hover hand/arrow.
            if unsafe { set_resize_cursor((lparam & 0xFFFF) as u32) } {
                return 1;
            }
            let on_hit = SETTINGS_WIN
                .with(|slot| slot.borrow().as_ref().is_some_and(|s| s.hovered.is_some()));
            // SAFETY: Updating pointer cursor.
            unsafe { set_interactive_cursor(on_hit) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = SETTINGS_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let hit = hit_test_settings(s, mx, my);
                if s.hovered != hit {
                    s.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = SETTINGS_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                if let Some(s) = guard.as_mut()
                    && (s.hovered.is_some() || s.pressed.is_some())
                {
                    s.hovered = None;
                    s.pressed = None;
                    return true;
                }
                false
            });
            if changed {
                // SAFETY: Repainting.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            // SAFETY: Keeping keyboard focus on `hwnd` for shortcut recording.
            unsafe { SetFocus(hwnd) };
            let changed = SETTINGS_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                s.pressed = hit_test_settings(s, mx, my);
                s.pressed.is_some()
            });
            if changed {
                // SAFETY: Repainting press state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let clicked = SETTINGS_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let s = guard.as_mut()?;
                let p = s.pressed.take()?;
                let h = hit_test_settings(s, mx, my);
                (h == Some(p)).then_some(p)
            });
            // SAFETY: Repainting release.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };

            match clicked {
                Some(SettingsHitTarget::LanguageDropdown) => {
                    let popup_ctx = SETTINGS_WIN.with(|slot| {
                        let mut guard = slot.borrow_mut();
                        let s = guard.as_mut()?;
                        s.recording = None;
                        s.dropdown_open = true;
                        Some((s.lang_pill_rect, s.draft.language.clone(), s.dpi))
                    });
                    // SAFETY: Repainting active dropdown border.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    if let Some((pill_rc, cur_lang, dpi)) = popup_ctx {
                        let locales = available_locales();
                        let labels: Vec<String> = locales
                            .iter()
                            .map(|l| {
                                if l.native_name == l.english_name {
                                    l.native_name.clone()
                                } else {
                                    format!("{} ({})", l.native_name, l.english_name)
                                }
                            })
                            .collect();
                        let cur_idx = locales.iter().position(|l| l.code == cur_lang).unwrap_or(0);
                        // SAFETY: Showing modern popover menu on `hwnd`.
                        let chosen = unsafe {
                            show_modern_dropdown_menu(hwnd, pill_rc, &labels, cur_idx, dpi)
                        };
                        SETTINGS_WIN.with(|slot| {
                            if let Some(s) = slot.borrow_mut().as_mut() {
                                s.dropdown_open = false;
                                if let Some(idx) = chosen
                                    && let Some(loc) = locales.get(idx)
                                {
                                    let applied = switch_language(&loc.code);
                                    s.draft.language = applied;
                                    s.error_msg = None;
                                }
                            }
                        });
                        if chosen.is_some() {
                            crate::tray::win32::notify_settings_updated(false);
                        }
                        // SAFETY: Repainting Settings window.
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                }
                Some(SettingsHitTarget::CopyQuality(q)) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.draft.copy_quality = q;
                            s.recording = None;
                            s.error_msg = None;
                        }
                    });
                    // SAFETY: Repainting selected quality chip.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::SaveQuality(q)) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.draft.save_quality = q;
                            s.recording = None;
                            s.error_msg = None;
                        }
                    });
                    // SAFETY: Repainting selected quality chip.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::CaptureDelay(secs)) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.draft.capture_delay_secs = secs;
                            s.recording = None;
                            s.error_msg = None;
                        }
                    });
                    // SAFETY: Repainting the selected freeze-delay chip.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::ShortcutPill(action)) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.recording = if s.recording == Some(action) {
                                None
                            } else {
                                Some(action)
                            };
                            s.error_msg = None;
                        }
                    });
                    // SAFETY: Repainting recording pill highlight.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::BrowseDirectory) => {
                    if let Some(dir) = super::settings_helpers::browse_save_directory(
                        hwnd,
                        wtr("settings.save_directory"),
                    ) {
                        SETTINGS_WIN.with(|slot| {
                            if let Some(s) = slot.borrow_mut().as_mut() {
                                s.draft.save_directory = dir;
                                set_edit_text(s.dir_edit, &s.draft.save_directory);
                            }
                        });
                        // SAFETY: Repainting updated directory field.
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                }
                Some(SettingsHitTarget::LaunchAtLogin(enabled)) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.draft.launch_at_login = enabled;
                            s.recording = None;
                            s.error_msg = None;
                        }
                    });
                    // SAFETY: Repainting toggled autostart chip.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::HistoryEnabled(enabled)) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.draft.history_enabled = enabled;
                            s.recording = None;
                            s.error_msg = None;
                        }
                    });
                    // SAFETY: Repainting toggled local history chip.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::ResetDefaults) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.draft = AppSettings::default_for_platform(PlatformKind::Windows);
                            s.recording = None;
                            s.error_msg = None;
                            set_edit_text(s.dir_edit, &s.draft.save_directory);
                            set_edit_text(s.template_edit, &s.draft.filename_template);
                        }
                    });
                    // SAFETY: Repainting draft reset state (applied on Save & Apply).
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(SettingsHitTarget::Cancel) => {
                    SETTINGS_WIN.with(|slot| {
                        if let Some(s) = slot.borrow_mut().as_mut() {
                            s.recording = None;
                        }
                    });
                    let saved_lang = current_settings().language;
                    let _ = switch_language(&saved_lang);
                    crate::tray::win32::notify_settings_updated(false);
                    // SAFETY: Hiding Settings window.
                    unsafe { ShowWindow(hwnd, SW_HIDE) };
                }
                Some(SettingsHitTarget::SaveApply) => {
                    commit_settings_save(hwnd);
                }
                None => {}
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            handle_settings_key(hwnd, wparam);
            0
        }
        WM_CLOSE => {
            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.recording = None;
                }
            });
            let saved_lang = current_settings().language;
            let _ = switch_language(&saved_lang);
            crate::tray::win32::notify_settings_updated(false);
            // SAFETY: Hiding reusable Settings window.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is valid when zero-initialized.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint`.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying client bounds.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            SETTINGS_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    // SAFETY: `hdc` and `s` GDI fonts are live for the duration of `WM_PAINT`.
                    unsafe { paint_settings_frame(hdc, s, cw, ch) };
                }
            });

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_DESTROY => 0,
        _ => {
            // SAFETY: Default handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
