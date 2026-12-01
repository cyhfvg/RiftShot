//! Modern macOS-aligned Win32 modal popup for single- and multi-line text annotations.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, CreateSolidBrush, DeleteObject, EndPaint, HBRUSH, HDC, HFONT, InvalidateRect,
    PAINTSTRUCT, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetFocus, GetKeyState, SetFocus, VK_ESCAPE, VK_RETURN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW,
    ES_AUTOVSCROLL, ES_MULTILINE, ES_WANTRETURN, GWLP_WNDPROC, GetClientRect, GetMessageW,
    IDC_ARROW, LoadCursorW, MSG, PostMessageW, RegisterClassW, SW_SHOW, SetForegroundWindow,
    SetWindowLongPtrW, ShowWindow, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_CTLCOLOREDIT,
    WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL,
    WM_PAINT, WM_SETCURSOR, WNDCLASSW, WNDPROC, WS_CAPTION, WS_CHILD, WS_CLIPCHILDREN, WS_POPUP,
    WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};

use super::gdi::{
    UiFontWeight, apply_control_font, center_window_on_cursor_monitor, create_ui_font_weighted,
    draw_centered_label, read_window_text,
};
use super::{UiRect, estimate_pill_width_96, rgb_to_colorref, scale_for_dpi};
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::win32::{
    OffscreenDib, WM_MOUSELEAVE_MSG, apply_modern_window_chrome, draw_left_label,
    set_interactive_cursor, track_mouse_leave,
};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::screen::to_wide_null;
use crate::state::wtr;

const TEXT_PROMPT_EDIT_ID: u16 = 303;

#[derive(Clone, Copy, PartialEq, Eq)]
enum TextPromptBtn {
    Cancel,
    Add,
}

/// Modal state for the modernized Win32 text annotation input popup window.
struct TextPromptState {
    dlg_hwnd: HWND,
    edit_hwnd: HWND,
    orig_edit_proc: WNDPROC,
    font: HFONT,
    bold_font: HFONT,
    white_brush: HBRUSH,
    dpi: u32,
    hint_rect: UiRect,
    card_rect: UiRect,
    cancel_rect: UiRect,
    add_rect: UiRect,
    hovered: Option<TextPromptBtn>,
    pressed: Option<TextPromptBtn>,
    result: Option<String>,
    done: bool,
}

thread_local! {
    static TEXT_PROMPT: RefCell<Option<TextPromptState>> = const { RefCell::new(None) };
}

/// Shows a modern macOS-aligned Win32 modal popup to enter single- or multi-line annotation text.
///
/// Press `Enter` (or click **Add**) to confirm, `Shift+Enter` to insert a new line, and `Esc` (or
/// click **Cancel**) to dismiss. Does **not** call `PostQuitMessage` so the parent tray event loop
/// is never disrupted.
///
/// # Arguments
/// * `owner` - Parent editor window handle.
/// * `dpi` - Effective DPI of the parent window.
///
/// # Returns
/// * `Option<String>` - Trimmed non-empty user text, or `None` if cancelled or blank.
///
/// # Safety
/// * `owner` must be null or a valid live Win32 `HWND` on the current thread.
///
/// # Errors / Exceptions
/// * None. Window creation failures return `None`.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hwnd` is the live editor window handle.
/// if let Some(text) = unsafe { prompt_text_dialog(hwnd, dpi) } { ... }
/// ```
pub unsafe fn prompt_text_dialog(owner: HWND, dpi: u32) -> Option<String> {
    let class_name = to_wide_null("RiftShotModernTextPromptClass");
    // SAFETY: Null returns current executable module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(text_prompt_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard Win32 arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: `wc` is fully initialized with a static window procedure.
    unsafe { RegisterClassW(&wc) };

    let dlg_w = scale_for_dpi(424, dpi);
    let dlg_h = scale_for_dpi(214, dpi);
    let title = to_wide_null(wtr("editor.text_prompt.title"));
    // SAFETY: Valid registered class and modern popup style.
    let dlg_hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            0,
            0,
            dlg_w,
            dlg_h,
            owner,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if dlg_hwnd.is_null() {
        return None;
    }

    // SAFETY: Applying app icon, Windows 11 DWM rounded corners, and monitor centering.
    unsafe {
        apply_window_icons(dlg_hwnd, dpi);
        apply_modern_window_chrome(dlg_hwnd, false, Some(DesignTokens::CANVAS_PARCHMENT));
        center_window_on_cursor_monitor(dlg_hwnd, dlg_w, dlg_h);
    }

    let mut client_rc = RECT {
        left: 0,
        top: 0,
        right: dlg_w,
        bottom: dlg_h,
    };
    // SAFETY: Querying exact client bounds of the newly created dialog window.
    unsafe { GetClientRect(dlg_hwnd, &mut client_rc) };
    let client_w = (client_rc.right - client_rc.left).max(160);
    let client_h = (client_rc.bottom - client_rc.top).max(120);

    let font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let bold_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);
    // SAFETY: Creating pure white brush for borderless `EDIT` control interior.
    let white_brush = unsafe { CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS)) };

    let pad = scale_for_dpi(20, dpi);
    let lbl_h = scale_for_dpi(20, dpi);
    let btn_h = scale_for_dpi(34, dpi);
    let add_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.text_prompt.add"), 32, 92),
        dpi,
    );
    let cancel_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.text_prompt.cancel"), 32, 92),
        dpi,
    );
    let hint_rect = UiRect::new(pad, scale_for_dpi(14, dpi), client_w - pad * 2, lbl_h);
    let card_y = hint_rect.bottom() + scale_for_dpi(8, dpi);
    let btn_y = (client_h - scale_for_dpi(16, dpi) - btn_h).max(card_y + scale_for_dpi(54, dpi));
    let card_h = (btn_y - card_y - scale_for_dpi(14, dpi)).max(scale_for_dpi(48, dpi));
    let card_rect = UiRect::new(pad, card_y, client_w - pad * 2, card_h);
    let inner_edit = card_rect.inset(scale_for_dpi(12, dpi), scale_for_dpi(10, dpi));

    let add_rect = UiRect::new(client_w - pad - add_w, btn_y, add_w, btn_h);
    let cancel_rect = UiRect::new(
        add_rect.x - scale_for_dpi(8, dpi) - cancel_w,
        btn_y,
        cancel_w,
        btn_h,
    );

    let edit_cls = to_wide_null("EDIT");
    let empty = to_wide_null("");
    // SAFETY: Creating clean borderless multi-line `EDIT` inside the white rounded card.
    let edit_hwnd = unsafe {
        CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            empty.as_ptr(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_VSCROLL
                | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            inner_edit.x,
            inner_edit.y,
            inner_edit.width,
            inner_edit.height,
            dlg_hwnd,
            usize::from(TEXT_PROMPT_EDIT_ID) as *mut c_void,
            hinstance,
            ptr::null(),
        )
    };

    // SAFETY: Applying crisp ClearType UI font to `edit_hwnd`.
    unsafe {
        apply_control_font(edit_hwnd, font);
    }

    // Subclass EDIT control so plain Enter submits and Esc cancels immediately.
    // SAFETY: `edit_hwnd` is a live EDIT control owned by this thread.
    let prev_proc_raw = unsafe {
        SetWindowLongPtrW(
            edit_hwnd,
            GWLP_WNDPROC,
            text_prompt_edit_subclass as *const () as isize,
        )
    };
    let orig_edit_proc: WNDPROC = if prev_proc_raw != 0 {
        // SAFETY: Transmuting non-zero Win32 `GWLP_WNDPROC` pointer back to `WNDPROC`.
        let proc_fn = unsafe {
            std::mem::transmute::<
                isize,
                unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            >(prev_proc_raw)
        };
        Some(proc_fn)
    } else {
        None
    };

    TEXT_PROMPT.with(|slot| {
        *slot.borrow_mut() = Some(TextPromptState {
            dlg_hwnd,
            edit_hwnd,
            orig_edit_proc,
            font,
            bold_font,
            white_brush,
            dpi,
            hint_rect,
            card_rect,
            cancel_rect,
            add_rect,
            hovered: None,
            pressed: None,
            result: None,
            done: false,
        });
    });

    if !owner.is_null() {
        // SAFETY: Disabling owner window for clean modal behavior; re-enabled before return.
        unsafe { EnableWindow(owner, 0) };
    }
    // SAFETY: Presenting modal popup and focusing the text box.
    unsafe {
        ShowWindow(dlg_hwnd, SW_SHOW);
        SetForegroundWindow(dlg_hwnd);
        SetFocus(edit_hwnd);
    }

    // Local modal loop driven by `done` flag (never calls `PostQuitMessage`).
    // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let is_done = TEXT_PROMPT.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done));
        if is_done {
            break;
        }
        // SAFETY: Standard Win32 message pump.
        let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if status <= 0 {
            break;
        }
        // SAFETY: Dispatching retrieved message.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    if !owner.is_null() {
        // SAFETY: Re-enabling and refocusing owner window after modal closes.
        unsafe {
            EnableWindow(owner, 1);
            SetForegroundWindow(owner);
        }
    }

    let (result, old_font, old_bold, old_brush) = TEXT_PROMPT.with(|slot| {
        slot.borrow_mut().take().map_or(
            (None, ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
            |s| (s.result, s.font, s.bold_font, s.white_brush),
        )
    });
    // SAFETY: Releasing dialog GDI fonts and brush after dialog window has been destroyed.
    unsafe {
        for obj in [old_font, old_bold, old_brush] {
            if !obj.is_null() {
                DeleteObject(obj);
            }
        }
    }
    result
}

/// Commits or cancels the active text prompt dialog and wakes its local message loop.
///
/// # Arguments
/// * `accept` - `true` to read and store text from the `EDIT` control; `false` to cancel.
///
/// # Returns
/// * `()` - Closes the dialog window cleanly.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// finish_text_prompt(true);
/// ```
fn finish_text_prompt(accept: bool) {
    let handles = TEXT_PROMPT.with(|slot| {
        slot.borrow()
            .as_ref()
            .map(|s| (s.dlg_hwnd, s.edit_hwnd, s.orig_edit_proc))
    });
    let Some((dlg_hwnd, edit_hwnd, orig_proc)) = handles else {
        return;
    };

    let entered = if accept {
        // SAFETY: `edit_hwnd` is the live EDIT control owned by this thread.
        let raw = unsafe { read_window_text(edit_hwnd) };
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    } else {
        None
    };

    if let Some(orig) = orig_proc {
        // SAFETY: Restoring original `EDIT` window procedure prior to destruction.
        unsafe {
            SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, orig as usize as isize);
        }
    }

    TEXT_PROMPT.with(|slot| {
        if let Some(ref mut s) = *slot.borrow_mut() {
            s.result = entered;
            s.done = true;
        }
    });

    // SAFETY: Destroying modal dialog and posting `WM_NULL` to wake `GetMessageW`.
    unsafe {
        DestroyWindow(dlg_hwnd);
        PostMessageW(ptr::null_mut(), WM_NULL, 0, 0);
    }
}

/// Subclassed window procedure for the text prompt `EDIT` box intercepting `Enter` and `Esc`.
///
/// # Arguments
/// * `hwnd` - `EDIT` control handle.
/// * `msg` - Win32 message ID.
/// * `wparam` - First message parameter.
/// * `lparam` - Second message parameter.
///
/// # Returns
/// * `LRESULT` - Message processing result.
///
/// # Safety
/// * Invoked by Win32 message dispatch for the subclassed `EDIT` control.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // Installed via `SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, ...)`.
/// ```
unsafe extern "system" fn text_prompt_edit_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_KEYDOWN {
        let vk = wparam as u16;
        if vk == VK_ESCAPE {
            finish_text_prompt(false);
            return 0;
        }
        if vk == VK_RETURN {
            // SAFETY: `GetKeyState` has no preconditions.
            let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
            if !shift_down {
                finish_text_prompt(true);
                return 0;
            }
        }
    }
    let orig = TEXT_PROMPT.with(|slot| slot.borrow().as_ref().and_then(|s| s.orig_edit_proc));
    if let Some(proc_fn) = orig {
        // SAFETY: Forwarding message to original `EDIT` window procedure.
        unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
    } else {
        // SAFETY: Default Win32 fallback.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

/// Window procedure for the modernized modal text annotation input popup window.
///
/// # Arguments
/// * `hwnd` - Dialog window handle.
/// * `msg` - Win32 message ID.
/// * `wparam` - First message parameter.
/// * `lparam` - Second message parameter.
///
/// # Returns
/// * `LRESULT` - Message processing result.
///
/// # Safety
/// * Invoked by Win32 message dispatch on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // Registered on `RiftShotModernTextPromptClass`.
/// ```
unsafe extern "system" fn text_prompt_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_COMMAND => {
            let notify_code = ((wparam >> 16) & 0xFFFF) as u16;
            if notify_code == 0x0100 || notify_code == 0x0200 {
                // SAFETY: Repainting focus ring when `edit_hwnd` gains or loses focus.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_CTLCOLOREDIT => {
            let hdc_edit = wparam as HDC;
            let brush = TEXT_PROMPT.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map_or(ptr::null_mut(), |s| s.white_brush)
            });
            if !hdc_edit.is_null() && !brush.is_null() {
                // SAFETY: Styling borderless `EDIT` control with crisp white background and Near-Black Ink.
                unsafe {
                    SetBkColor(hdc_edit, rgb_to_colorref(DesignTokens::CANVAS));
                    SetTextColor(hdc_edit, rgb_to_colorref(DesignTokens::INK));
                }
                return brush as LRESULT;
            }
            // SAFETY: Fallback default processing.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            let on_btn = TEXT_PROMPT
                .with(|slot| slot.borrow().as_ref().is_some_and(|s| s.hovered.is_some()));
            // SAFETY: Updating interactive cursor.
            unsafe { set_interactive_cursor(on_btn) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = TEXT_PROMPT.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let hit = if s.add_rect.contains(mx, my) {
                    Some(TextPromptBtn::Add)
                } else if s.cancel_rect.contains(mx, my) {
                    Some(TextPromptBtn::Cancel)
                } else {
                    None
                };
                if s.hovered != hit {
                    s.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover highlight.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = TEXT_PROMPT.with(|slot| {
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
                // SAFETY: Repainting cleared hover state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            let changed = TEXT_PROMPT.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                s.pressed = s.hovered;
                s.pressed.is_some()
            });
            if changed {
                // SAFETY: Repainting pressed pill state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let clicked = TEXT_PROMPT.with(|slot| {
                let mut guard = slot.borrow_mut();
                let s = guard.as_mut()?;
                let p = s.pressed.take()?;
                (s.hovered == Some(p)).then_some(p)
            });
            // SAFETY: Repainting released pill state.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            match clicked {
                Some(TextPromptBtn::Add) => finish_text_prompt(true),
                Some(TextPromptBtn::Cancel) => finish_text_prompt(false),
                None => {}
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                finish_text_prompt(false);
                return 0;
            }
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
            // SAFETY: Querying client dimensions.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            TEXT_PROMPT.with(|slot| {
                let guard = slot.borrow();
                let Some(s) = guard.as_ref() else {
                    return;
                };
                // SAFETY: Rendering modern modal sheet with anti-aliased input card & pill buttons.
                if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
                    let cancel_fg;
                    let add_fg;
                    {
                        // SAFETY: `GetFocus` queries active focus on this UI thread.
                        let edit_focused = unsafe { GetFocus() } == s.edit_hwnd;
                        let card_border = if edit_focused {
                            (DesignTokens::PRIMARY_FOCUS, 2.0)
                        } else {
                            (DesignTokens::HAIRLINE, 1.0)
                        };
                        let mut surf = dib.surface();
                        surf.clear(DesignTokens::CANVAS_PARCHMENT);
                        let card_r = scale_for_dpi(DesignRadius::LG, s.dpi) as f32;
                        surf.draw_rounded_rect(
                            s.card_rect,
                            card_r,
                            DesignTokens::CANVAS,
                            Some(card_border),
                        );
                        cancel_fg = surf.draw_button(
                            s.cancel_rect,
                            s.dpi,
                            ButtonVisualStyle::SecondaryPill,
                            s.pressed == Some(TextPromptBtn::Cancel),
                        );
                        add_fg = surf.draw_button(
                            s.add_rect,
                            s.dpi,
                            ButtonVisualStyle::Primary,
                            s.pressed == Some(TextPromptBtn::Add),
                        );
                    }
                    let dc = dib.hdc();
                    // SAFETY: Drawing localized ClearType labels onto `dc`.
                    unsafe {
                        draw_left_label(
                            dc,
                            s.hint_rect,
                            wtr("editor.text_prompt.hint_win"),
                            s.font,
                            DesignTokens::INK_MUTED_48,
                        );
                        draw_centered_label(
                            dc,
                            s.cancel_rect,
                            wtr("editor.text_prompt.cancel"),
                            s.font,
                            cancel_fg,
                        );
                        draw_centered_label(
                            dc,
                            s.add_rect,
                            wtr("editor.text_prompt.add"),
                            s.bold_font,
                            add_fg,
                        );
                        dib.present(hdc);
                    }
                }
            });

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_CLOSE => {
            finish_text_prompt(false);
            0
        }
        WM_DESTROY => {
            TEXT_PROMPT.with(|slot| {
                if let Some(ref mut s) = *slot.borrow_mut() {
                    s.done = true;
                }
            });
            0
        }
        _ => {
            // SAFETY: Standard fallback window procedure.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
