//! Modern macOS-styled modal confirmation dialog for the Windows Editor's dirty-tab close flow.
//!
//! Replaces the native `MessageBoxW` yes/no/cancel prompt with a rounded, light, custom
//! `WS_POPUP` dialog that follows the `DESIGN.md` design system (Action Blue primary button,
//! Pearl/Secondary capsules, Parchment body, pinned Action Blue primary on the right).

use std::cell::{Cell, RefCell};
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, ClientToScreen, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, DeleteObject, DrawTextW,
    EndPaint, HFONT, InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor,
    TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, GetKeyState, VK_ESCAPE, VK_LEFT, VK_RETURN, VK_RIGHT, VK_SHIFT, VK_SPACE, VK_TAB,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    IDC_ARROW, LoadCursorW, MSG, RegisterClassW, SW_SHOW, SWP_NOZORDER, SetForegroundWindow,
    SetWindowPos, ShowWindow, TranslateMessage, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSW, WS_POPUP,
};

use crate::modern_ui::win32::{
    OffscreenDib, WM_MOUSELEAVE_MSG, apply_modern_window_chrome, draw_left_label,
    set_interactive_cursor, track_mouse_leave,
};
use crate::modern_ui::{ButtonVisualStyle, DesignTokens};
use crate::screen::to_wide_null;
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted, draw_centered_label,
    get_window_dpi, to_win_rect,
};
use crate::ui::{UiRect, estimate_pill_width_96, rgb_to_colorref, scale_for_dpi};

/// Outcome of a three-button modern confirmation dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ConfirmResult {
    /// The primary (right-most, Action Blue) button was chosen.
    Primary,
    /// The secondary (middle) button was chosen.
    Secondary,
    /// The cancel (left-most) button or dialog `WM_CLOSE` was chosen.
    /// A fresh `Esc` does not produce this variant; it selects [`ConfirmResult::Secondary`].
    Cancel,
}

/// Modal state for the custom unsaved-changes confirmation dialog.
struct ConfirmState {
    dpi: u32,
    title: String,
    message: String,
    primary_label: String,
    secondary_label: String,
    cancel_label: String,
    title_font: HFONT,
    body_font: HFONT,
    btn_font: HFONT,
    hovered: Option<ConfirmResult>,
    pressed: Option<ConfirmResult>,
    focused: ConfirmResult,
    choice: Option<ConfirmResult>,
    primary_rect: UiRect,
    secondary_rect: UiRect,
    cancel_rect: UiRect,
}

thread_local! {
    static CONFIRM_WIN: RefCell<Option<ConfirmState>> = const { RefCell::new(None) };
    static CONFIRM_OPEN: Cell<bool> = const { Cell::new(false) };
}

/// Returns whether a modern confirmation dialog is currently pumping messages.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` while [`show_modern_confirm`] is open on this UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if is_confirm_open() { return; }
/// ```
#[must_use]
pub fn is_confirm_open() -> bool {
    CONFIRM_OPEN.with(Cell::get)
}

/// Shows a modern, modal, three-button confirmation dialog owned by `owner` and blocks until answered.
///
/// The primary button is rendered Action Blue (`Primary`), the secondary button uses the
/// `SecondaryPill` style, and the cancel button uses the `PearlCapsule` style. The dialog is a
/// fixed-size rounded `WS_POPUP` with the owner disabled while open, mirroring
/// [`crate::modern_ui::win32::show_modern_dropdown_menu`] and the About window patterns.
///
/// # Arguments
/// * `owner` - Owning window handle (`HWND`); may be null, in which case the dialog centers on the cursor monitor.
/// * `title` - Dialog headline text.
/// * `message` - Secondary explanatory text.
/// * `primary_label` - Primary button label.
/// * `secondary_label` - Secondary button label.
/// * `cancel_label` - Cancel button label.
///
/// # Returns
/// * [`ConfirmResult`] - The chosen button (`Primary`, `Secondary`, or `Cancel`).
///   A fresh `Esc` selects `Secondary`. Auto-repeat is ignored. Dialog `WM_CLOSE`,
///   window-creation failure, and a nested call while another confirm is already open
///   select `Cancel`.
///
/// # Safety
/// * `owner` must be null or a valid live Win32 `HWND` on the current UI thread.
///
/// # Errors / Exceptions
/// * None. Falls back to [`ConfirmResult::Cancel`] if window creation fails.
///
/// # Examples
/// ```ignore
/// let choice = unsafe { show_modern_confirm(hwnd, "Title", "Message", "Save", "Discard", "Cancel") };
/// ```
pub unsafe fn show_modern_confirm(
    owner: HWND,
    title: &str,
    message: &str,
    primary_label: &str,
    secondary_label: &str,
    cancel_label: &str,
) -> ConfirmResult {
    if CONFIRM_OPEN.with(Cell::get) {
        return ConfirmResult::Cancel;
    }
    CONFIRM_OPEN.with(|flag| flag.set(true));
    // SAFETY: Current module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let class_name = to_wide_null("RiftShotModernConfirmClass");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(confirm_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: Valid `WNDCLASSW`.
    unsafe { RegisterClassW(&wc) };

    let empty = to_wide_null("");
    // SAFETY: Creating fixed-size rounded modal confirmation window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            class_name.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            100,
            100,
            360,
            190,
            owner,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        CONFIRM_OPEN.with(|flag| flag.set(false));
        return ConfirmResult::Cancel;
    }

    // SAFETY: Querying DPI and applying light rounded chrome.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let w = scale_for_dpi(420, dpi);
    let h = scale_for_dpi(212, dpi);
    // SAFETY: `hwnd` is a newly created valid window handle on this UI thread.
    unsafe {
        apply_modern_window_chrome(hwnd, true, Some(DesignTokens::CANVAS));
    }

    if owner.is_null() {
        // SAFETY: `hwnd` is a newly created valid top-level window.
        unsafe { center_window_on_cursor_monitor(hwnd, w, h) };
    } else {
        // SAFETY: `RECT` is a plain C struct valid when zero-initialized.
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        // SAFETY: `owner` is a live window on this UI thread.
        unsafe { GetClientRect(owner, &mut rc) };
        let mut tl = POINT {
            x: rc.left,
            y: rc.top,
        };
        // SAFETY: Converting the owner's client origin to screen coordinates.
        unsafe { ClientToScreen(owner, &mut tl) };
        let owner_w = (rc.right - rc.left).max(1);
        let owner_h = (rc.bottom - rc.top).max(1);
        let x = tl.x + (owner_w - w) / 2;
        let y = tl.y + (owner_h - h) / 2;
        // SAFETY: Centering the dialog over the owner's client area.
        unsafe { SetWindowPos(hwnd, ptr::null_mut(), x, y, w, h, SWP_NOZORDER) };
    }

    let title_font = create_ui_font_weighted(scale_for_dpi(15, dpi), UiFontWeight::Semibold, false);
    let body_font = create_ui_font_weighted(scale_for_dpi(13, dpi), UiFontWeight::Regular, false);
    let btn_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);

    CONFIRM_WIN.with(|slot| {
        *slot.borrow_mut() = Some(ConfirmState {
            dpi,
            title: title.to_string(),
            message: message.to_string(),
            primary_label: primary_label.to_string(),
            secondary_label: secondary_label.to_string(),
            cancel_label: cancel_label.to_string(),
            title_font,
            body_font,
            btn_font,
            hovered: None,
            pressed: None,
            focused: ConfirmResult::Primary,
            choice: None,
            primary_rect: UiRect::default(),
            secondary_rect: UiRect::default(),
            cancel_rect: UiRect::default(),
        });
    });

    // SAFETY: Disabling the owner and presenting the modal dialog.
    unsafe {
        if !owner.is_null() {
            EnableWindow(owner, 0);
        }
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }

    // Local modal message pump (never invokes `PostQuitMessage`).
    // SAFETY: `MSG` is valid when zero-initialized.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let done =
            CONFIRM_WIN.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.choice.is_some()));
        if done {
            break;
        }
        // SAFETY: Standard Win32 message retrieval.
        let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if status <= 0 {
            break;
        }
        // SAFETY: Standard Win32 dispatch.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let (choice, fonts) = CONFIRM_WIN.with(|slot| {
        slot.borrow_mut().take().map_or(
            (
                ConfirmResult::Cancel,
                (ptr::null_mut(), ptr::null_mut(), ptr::null_mut()),
            ),
            |s| {
                (
                    s.choice.unwrap_or(ConfirmResult::Cancel),
                    (s.title_font, s.body_font, s.btn_font),
                )
            },
        )
    });

    // SAFETY: Destroying the dialog, re-enabling the owner, and releasing GDI fonts.
    unsafe {
        if !owner.is_null() {
            EnableWindow(owner, 1);
            SetForegroundWindow(owner);
        }
        DestroyWindow(hwnd);
        if !fonts.0.is_null() {
            DeleteObject(fonts.0);
        }
        if !fonts.1.is_null() {
            DeleteObject(fonts.1);
        }
        if !fonts.2.is_null() {
            DeleteObject(fonts.2);
        }
    }
    CONFIRM_OPEN.with(|flag| flag.set(false));
    crate::tray::win32::notify_confirm_closed();
    choice
}

/// Hit-tests the three dialog buttons against `(mx, my)` in client coordinates.
///
/// # Arguments
/// * `s` - Active confirmation dialog state.
/// * `mx` - Pointer X in client pixels.
/// * `my` - Pointer Y in client pixels.
///
/// # Returns
/// * `Option<ConfirmResult>` - The hovered/pressed button, if any.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let hit = hit_button(&state, mx, my);
/// ```
fn hit_button(s: &ConfirmState, mx: i32, my: i32) -> Option<ConfirmResult> {
    if s.primary_rect.contains(mx, my) {
        Some(ConfirmResult::Primary)
    } else if s.secondary_rect.contains(mx, my) {
        Some(ConfirmResult::Secondary)
    } else if s.cancel_rect.contains(mx, my) {
        Some(ConfirmResult::Cancel)
    } else {
        None
    }
}

/// Maps a confirmation-dialog key to a button choice.
///
/// # Arguments
/// * `vk` - Virtual-key code from `WM_KEYDOWN`.
/// * `is_repeat` - `true` when `lparam` bit 30 (`KF_REPEAT`) is set.
/// * `focused` - Button activated by Return or Space.
///
/// # Returns
/// * `Some(ConfirmResult::Secondary)` for a fresh Escape (discard).
/// * `Some(focused)` for a fresh Return or Space.
/// * `None` when the key is a repeat, or when it is not Escape, Return, or Space.
///   Tab and arrows stay the caller's focus cycle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let choice = confirm_keydown_choice(0x1B, false, ConfirmResult::Primary);
/// assert_eq!(choice, Some(ConfirmResult::Secondary));
/// ```
fn confirm_keydown_choice(
    vk: u16,
    is_repeat: bool,
    focused: ConfirmResult,
) -> Option<ConfirmResult> {
    if is_repeat {
        return None;
    }
    if vk == VK_ESCAPE {
        Some(ConfirmResult::Secondary)
    } else if vk == VK_RETURN || vk == VK_SPACE {
        Some(focused)
    } else {
        None
    }
}

/// Win32 window procedure for the modern confirmation dialog.
///
/// # Arguments
/// * `hwnd` - Confirmation dialog window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message result code.
///
/// # Safety
/// * Invoked by the Win32 window manager on the owning UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(confirm_wnd_proc);
/// ```
unsafe extern "system" fn confirm_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            if (lparam & 0xFFFF) as u32 == 1 {
                let hovered = CONFIRM_WIN
                    .with(|slot| slot.borrow().as_ref().is_some_and(|s| s.hovered.is_some()));
                // SAFETY: Setting hand/arrow cursor over client area.
                unsafe { set_interactive_cursor(hovered) };
                return 1;
            }
            // SAFETY: Default cursor for non-client areas.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = CONFIRM_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let hit = hit_button(s, mx, my);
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
            let changed = CONFIRM_WIN.with(|slot| {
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
            let changed = CONFIRM_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                s.pressed = hit_button(s, mx, my);
                s.pressed.is_some()
            });
            if changed {
                // SAFETY: Repainting press state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            CONFIRM_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return;
                };
                let p = s.pressed.take();
                let h = hit_button(s, mx, my);
                if let Some(p) = p
                    && h == Some(p)
                {
                    s.choice = Some(p);
                }
            });
            // SAFETY: Repainting release.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_KEYDOWN => {
            // Ignore auto-repeated key-down events (KF_REPEAT bit 30) so holding Esc or Enter
            // before the modal dialog opened cannot accidentally dismiss it.
            let vk = wparam as u16;
            let is_repeat = (lparam & (1 << 30)) != 0;
            if is_repeat {
                return 0;
            }
            let mut repaint = false;
            CONFIRM_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    if let Some(choice) = confirm_keydown_choice(vk, false, s.focused) {
                        s.choice = Some(choice);
                    } else if vk == VK_TAB || vk == VK_RIGHT || vk == VK_LEFT {
                        // SAFETY: Querying Shift key high-order pressed state.
                        let shift = unsafe { (GetKeyState(i32::from(VK_SHIFT)) & (1 << 15)) != 0 };
                        let backward = vk == VK_LEFT || (vk == VK_TAB && shift);
                        s.focused = match (s.focused, backward) {
                            (ConfirmResult::Cancel, false) => ConfirmResult::Secondary,
                            (ConfirmResult::Secondary, false) => ConfirmResult::Primary,
                            (ConfirmResult::Primary, false) => ConfirmResult::Cancel,
                            (ConfirmResult::Cancel, true) => ConfirmResult::Primary,
                            (ConfirmResult::Secondary, true) => ConfirmResult::Cancel,
                            (ConfirmResult::Primary, true) => ConfirmResult::Secondary,
                        };
                        repaint = true;
                    }
                }
            });
            if repaint {
                // SAFETY: Repainting keyboard focus ring.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_CLOSE => {
            CONFIRM_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.choice = Some(ConfirmResult::Cancel);
                }
            });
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

            CONFIRM_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return;
                };
                let dpi = s.dpi;
                let pad = scale_for_dpi(20, dpi);
                let title_rc = UiRect::new(
                    pad,
                    scale_for_dpi(18, dpi),
                    (cw - pad * 2).max(1),
                    scale_for_dpi(24, dpi),
                );
                let msg_rc = UiRect::new(
                    pad,
                    title_rc.bottom() + scale_for_dpi(10, dpi),
                    (cw - pad * 2).max(1),
                    scale_for_dpi(60, dpi),
                );
                let btn_h = scale_for_dpi(34, dpi);
                let primary_w =
                    scale_for_dpi(estimate_pill_width_96(&s.primary_label, 24, 92), dpi);
                let secondary_w =
                    scale_for_dpi(estimate_pill_width_96(&s.secondary_label, 24, 92), dpi);
                let cancel_w = scale_for_dpi(estimate_pill_width_96(&s.cancel_label, 24, 92), dpi);
                let gap = scale_for_dpi(10, dpi);
                let btn_y = (ch - pad - btn_h).max(msg_rc.bottom() + scale_for_dpi(10, dpi));
                let primary_x = cw - pad - primary_w;
                let secondary_x = primary_x - gap - secondary_w;
                let cancel_x = (secondary_x - gap - cancel_w).max(pad);
                s.primary_rect = UiRect::new(primary_x, btn_y, primary_w, btn_h);
                s.secondary_rect = UiRect::new(secondary_x, btn_y, secondary_w, btn_h);
                s.cancel_rect = UiRect::new(cancel_x, btn_y, cancel_w, btn_h);

                // SAFETY: Offscreen 32bpp DIB rendering.
                if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
                    let (primary_fg, secondary_fg, cancel_fg) = {
                        let mut surf = dib.surface();
                        surf.clear(DesignTokens::CANVAS_PARCHMENT);
                        let primary_fg = surf.draw_button(
                            s.primary_rect,
                            dpi,
                            ButtonVisualStyle::Primary,
                            s.pressed == Some(ConfirmResult::Primary),
                        );
                        let secondary_fg = surf.draw_button(
                            s.secondary_rect,
                            dpi,
                            ButtonVisualStyle::SecondaryPill,
                            s.pressed == Some(ConfirmResult::Secondary),
                        );
                        let cancel_fg = surf.draw_button(
                            s.cancel_rect,
                            dpi,
                            ButtonVisualStyle::PearlCapsule,
                            s.pressed == Some(ConfirmResult::Cancel),
                        );
                        if let Some(hov) = s.hovered
                            && s.pressed != Some(hov)
                        {
                            let hov_rc = match hov {
                                ConfirmResult::Primary => s.primary_rect,
                                ConfirmResult::Secondary => s.secondary_rect,
                                ConfirmResult::Cancel => s.cancel_rect,
                            };
                            let tint = if hov == ConfirmResult::Primary {
                                RgbaColor::new(0xFF, 0xFF, 0xFF, 28)
                            } else {
                                RgbaColor::new(0x00, 0x66, 0xCC, 18)
                            };
                            surf.draw_rounded_rect(
                                hov_rc,
                                (hov_rc.height as f32) * 0.5,
                                tint,
                                None,
                            );
                        }
                        let focus_rc = match s.focused {
                            ConfirmResult::Primary => s.primary_rect,
                            ConfirmResult::Secondary => s.secondary_rect,
                            ConfirmResult::Cancel => s.cancel_rect,
                        };
                        let ring_pad = scale_for_dpi(3, dpi);
                        let ring_rc = UiRect::new(
                            focus_rc.x - ring_pad,
                            focus_rc.y - ring_pad,
                            focus_rc.width + ring_pad * 2,
                            focus_rc.height + ring_pad * 2,
                        );
                        surf.draw_rounded_rect(
                            ring_rc,
                            (ring_rc.height as f32) * 0.5,
                            RgbaColor::transparent(),
                            Some((DesignTokens::PRIMARY_FOCUS, scale_for_dpi(2, dpi) as f32)),
                        );
                        (primary_fg, secondary_fg, cancel_fg)
                    };

                    let dc = dib.hdc();
                    // SAFETY: Drawing localized ClearType labels onto `dc`.
                    unsafe {
                        draw_left_label(dc, title_rc, &s.title, s.title_font, DesignTokens::INK);
                        let wide_msg = to_wide_null(&s.message);
                        let old_font = if s.body_font.is_null() {
                            ptr::null_mut()
                        } else {
                            SelectObject(dc, s.body_font)
                        };
                        SetBkMode(dc, TRANSPARENT as i32);
                        SetTextColor(dc, rgb_to_colorref(DesignTokens::INK_MUTED_48));
                        let mut win_msg_rc = to_win_rect(msg_rc);
                        DrawTextW(
                            dc,
                            wide_msg.as_ptr(),
                            (wide_msg.len().saturating_sub(1)) as i32,
                            &mut win_msg_rc,
                            DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
                        );
                        if !old_font.is_null() {
                            SelectObject(dc, old_font);
                        }
                        draw_centered_label(
                            dc,
                            s.cancel_rect,
                            &s.cancel_label,
                            s.btn_font,
                            cancel_fg,
                        );
                        draw_centered_label(
                            dc,
                            s.secondary_rect,
                            &s.secondary_label,
                            s.btn_font,
                            secondary_fg,
                        );
                        draw_centered_label(
                            dc,
                            s.primary_rect,
                            &s.primary_label,
                            s.btn_font,
                            primary_fg,
                        );
                        dib.present(hdc);
                    }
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

#[cfg(test)]
mod tests {
    use super::{ConfirmResult, confirm_keydown_choice};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN, VK_SPACE, VK_TAB};

    #[test]
    fn fresh_escape_selects_discard() {
        assert_eq!(
            confirm_keydown_choice(VK_ESCAPE, false, ConfirmResult::Primary),
            Some(ConfirmResult::Secondary)
        );
    }

    #[test]
    fn repeated_escape_selects_nothing() {
        assert_eq!(
            confirm_keydown_choice(VK_ESCAPE, true, ConfirmResult::Primary),
            None
        );
    }

    #[test]
    fn return_and_space_select_focused_button() {
        assert_eq!(
            confirm_keydown_choice(VK_RETURN, false, ConfirmResult::Primary),
            Some(ConfirmResult::Primary)
        );
        assert_eq!(
            confirm_keydown_choice(VK_SPACE, false, ConfirmResult::Cancel),
            Some(ConfirmResult::Cancel)
        );
    }

    #[test]
    fn tab_is_not_a_choice() {
        assert_eq!(
            confirm_keydown_choice(VK_TAB, false, ConfirmResult::Primary),
            None
        );
    }
}
