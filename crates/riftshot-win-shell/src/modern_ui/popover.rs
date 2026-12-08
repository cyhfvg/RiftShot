//! Custom macOS-styled floating popover dropdown menu for the Windows `modern_ui` layer.

use std::cell::RefCell;
use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, GetMonitorInfoW, HFONT, InvalidateRect,
    MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetClientRect, GetMessageW,
    IDC_ARROW, LoadCursorW, MSG, PostMessageW, RegisterClassW, SW_SHOW, SetForegroundWindow,
    ShowWindow, TranslateMessage, WA_INACTIVE, WM_ACTIVATE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_PAINT, WM_SETCURSOR, WNDCLASSW,
    WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::win32::{
    OffscreenDib, WM_MOUSELEAVE_MSG, apply_modern_window_chrome, client_rect_to_screen,
    draw_left_label, set_interactive_cursor, track_mouse_leave,
};
use super::{DesignRadius, DesignTokens};
use crate::screen::to_wide_null;
use crate::ui::gdi::{UiFontWeight, create_ui_font_weighted};
use crate::ui::{UiRect, estimate_pill_width_96, scale_for_dpi};

/// Modal state for the custom macOS-styled popover dropdown menu.
struct PopoverMenuState {
    hwnd: HWND,
    items: Vec<String>,
    selected_idx: usize,
    hovered_idx: Option<usize>,
    pressed_idx: Option<usize>,
    chosen_idx: Option<usize>,
    done: bool,
    font: HFONT,
    dpi: u32,
    row_h: i32,
    pad: i32,
}

thread_local! {
    static POPOVER_MENU: RefCell<Option<PopoverMenuState>> = const { RefCell::new(None) };
}

/// Opens a sleek macOS-style floating popover menu anchored at `anchor_client_rect` inside `owner`
/// and returns the newly selected zero-based item index (or `None` if dismissed).
///
/// Replaces legacy Win32 `COMBOBOX` controls with full-pill rows, `#0066cc` Action Blue highlights,
/// `✓` active checkmarks, keyboard navigation (`↑`, `↓`, `Enter`, `Esc`), and click-outside dismiss.
///
/// # Arguments
/// * `owner` - Parent window handle owning the dropdown pill.
/// * `anchor_client_rect` - Clicked dropdown pill rectangle in `owner` client coordinates.
/// * `items` - Ordered option labels to display.
/// * `current_idx` - Currently active zero-based option index.
/// * `dpi` - Effective DPI of `owner`.
///
/// # Returns
/// * `Option<usize>` - Newly selected option index, or `None` if cancelled.
///
/// # Safety
/// * `owner` must be a valid live Win32 `HWND` on the current thread.
///
/// # Errors / Exceptions
/// * None. Returns `None` if `items` is empty or window creation fails.
///
/// # Examples
/// ```ignore
/// if let Some(idx) = unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &["Vertical".into(), "Horizontal".into()], 0, dpi) } { ... }
/// ```
pub unsafe fn show_modern_dropdown_menu(
    owner: HWND,
    anchor_client_rect: UiRect,
    items: &[String],
    current_idx: usize,
    dpi: u32,
) -> Option<usize> {
    if items.is_empty() || owner.is_null() {
        return None;
    }
    // SAFETY: `owner` is live per caller contract.
    let anchor = unsafe { client_rect_to_screen(owner, anchor_client_rect) };

    let class_name = to_wide_null("RiftShotModernPopoverMenuClass");
    // SAFETY: Current module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(popover_menu_wnd_proc),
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

    let pad = scale_for_dpi(6, dpi);
    let row_h = scale_for_dpi(28, dpi);
    let min_w = anchor.width.max(scale_for_dpi(148, dpi));
    let est_w_96 = items
        .iter()
        .map(|s| estimate_pill_width_96(s, 48, 110))
        .max()
        .unwrap_or(110);
    let est_w = scale_for_dpi(est_w_96, dpi);
    let menu_w = min_w.max(est_w);
    let menu_h = pad * 2 + row_h * (items.len() as i32);

    // Clamp inside active monitor work area, flipping above anchor if near bottom edge
    let mut mx = anchor.x;
    let mut my = anchor.bottom() + scale_for_dpi(4, dpi);
    // SAFETY: Querying monitor work area containing the anchor point.
    unsafe {
        let hmon = MonitorFromPoint(
            POINT {
                x: anchor.x,
                y: anchor.y,
            },
            MONITOR_DEFAULTTONEAREST,
        );
        let mut mi: MONITORINFO = std::mem::zeroed();
        mi.cbSize = size_of::<MONITORINFO>() as u32;
        if GetMonitorInfoW(hmon, &mut mi) != 0 {
            let wa = mi.rcWork;
            if mx + menu_w > wa.right - 6 {
                mx = (wa.right - menu_w - 6).max(wa.left + 6);
            }
            if my + menu_h > wa.bottom - 6 {
                my = (anchor.y - menu_h - scale_for_dpi(4, dpi)).max(wa.top + 6);
            }
        }
    }

    let font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let empty = to_wide_null("");
    // SAFETY: Creating topmost popup menu window.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            mx,
            my,
            menu_w,
            menu_h,
            owner,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        if !font.is_null() {
            // SAFETY: Releasing unused font.
            unsafe { DeleteObject(font) };
        }
        return None;
    }

    // SAFETY: Rounding corners via DWM on Windows 11.
    unsafe { apply_modern_window_chrome(hwnd, true, None) };

    let clamped_cur = current_idx.min(items.len() - 1);
    POPOVER_MENU.with(|slot| {
        *slot.borrow_mut() = Some(PopoverMenuState {
            hwnd,
            items: items.to_vec(),
            selected_idx: clamped_cur,
            hovered_idx: Some(clamped_cur),
            pressed_idx: None,
            chosen_idx: None,
            done: false,
            font,
            dpi,
            row_h,
            pad,
        });
    });

    // SAFETY: Showing and activating popover so `WM_ACTIVATE (WA_INACTIVE)` dismisses cleanly on outside click.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }

    // Local message pump (never invokes `PostQuitMessage`)
    // SAFETY: `MSG` is valid when zero-initialized.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let done = POPOVER_MENU.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done));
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

    let (chosen, old_font) = POPOVER_MENU.with(|slot| {
        slot.borrow_mut()
            .take()
            .map_or((None, ptr::null_mut()), |s| (s.chosen_idx, s.font))
    });
    if !old_font.is_null() {
        // SAFETY: Releasing menu font after popup window is destroyed.
        unsafe { DeleteObject(old_font) };
    }
    // SAFETY: Returning foreground focus cleanly to `owner`.
    unsafe {
        SetForegroundWindow(owner);
    }
    chosen
}

/// Closes the active popover menu with optional selected index `choice`.
///
/// # Arguments
/// * `choice` - Selected zero-based item index, or `None` when cancelled.
///
/// # Returns
/// * `()` - Marks popover done and destroys its popup `HWND`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_popover_menu(Some(1));
/// ```
fn close_popover_menu(choice: Option<usize>) {
    let hwnd_opt = POPOVER_MENU.with(|slot| {
        let mut guard = slot.borrow_mut();
        let s = guard.as_mut()?;
        if s.done {
            return None;
        }
        s.chosen_idx = choice;
        s.done = true;
        Some(s.hwnd)
    });
    if let Some(h) = hwnd_opt {
        // SAFETY: Destroying live popup window and waking local message loop.
        unsafe {
            DestroyWindow(h);
            PostMessageW(ptr::null_mut(), WM_NULL, 0, 0);
        }
    }
}

/// Window procedure for the custom macOS-styled popover dropdown menu.
///
/// # Arguments
/// * `hwnd` - Popup menu window handle.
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
/// wc.lpfnWndProc = Some(popover_menu_wnd_proc);
/// ```
unsafe extern "system" fn popover_menu_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_ACTIVATE => {
            if (wparam & 0xFFFF) as u16 == WA_INACTIVE as u16 {
                close_popover_menu(None);
            }
            0
        }
        WM_SETCURSOR => {
            // SAFETY: Hand cursor inside menu rows.
            unsafe { set_interactive_cursor(true) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Tracking leave events on live popup.
            unsafe { track_mouse_leave(hwnd) };
            let changed = POPOVER_MENU.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let idx = if my >= s.pad {
                    let r = ((my - s.pad) / s.row_h) as usize;
                    (r < s.items.len()).then_some(r)
                } else {
                    None
                };
                if s.hovered_idx != idx {
                    s.hovered_idx = idx;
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
            let changed = POPOVER_MENU.with(|slot| {
                let mut guard = slot.borrow_mut();
                if let Some(s) = guard.as_mut()
                    && s.hovered_idx.is_some()
                {
                    s.hovered_idx = None;
                    return true;
                }
                false
            });
            if changed {
                // SAFETY: Repainting popup.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP => {
            let mut commit_idx = None;
            POPOVER_MENU.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return;
                };
                let hit = if mx < s.pad || my < s.pad {
                    None
                } else {
                    let r = ((my - s.pad) / s.row_h) as usize;
                    (r < s.items.len()).then_some(r)
                };
                if msg == WM_LBUTTONDOWN {
                    s.pressed_idx = hit;
                } else {
                    let pressed = s.pressed_idx.take();
                    if let (Some(p), Some(h)) = (pressed, hit)
                        && p == h
                    {
                        commit_idx = Some(h);
                    }
                }
            });
            if let Some(idx) = commit_idx {
                close_popover_menu(Some(idx));
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_ESCAPE {
                close_popover_menu(None);
                return 0;
            }
            if vk == VK_RETURN {
                let cur = POPOVER_MENU.with(|slot| {
                    slot.borrow()
                        .as_ref()
                        .map(|s| s.hovered_idx.unwrap_or(s.selected_idx))
                });
                close_popover_menu(cur);
                return 0;
            }
            if vk == VK_UP || vk == VK_DOWN {
                POPOVER_MENU.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut()
                        && !s.items.is_empty()
                    {
                        let cur = s.hovered_idx.unwrap_or(s.selected_idx);
                        let next = if vk == VK_UP {
                            cur.saturating_sub(1)
                        } else {
                            (cur + 1).min(s.items.len() - 1)
                        };
                        s.hovered_idx = Some(next);
                    }
                });
                // SAFETY: Repainting keyboard selection.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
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
            // SAFETY: Querying popup client rect.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            let snap = POPOVER_MENU.with(|slot| {
                slot.borrow().as_ref().map(|s| {
                    (
                        s.items.clone(),
                        s.selected_idx,
                        s.hovered_idx,
                        s.font,
                        s.dpi,
                        s.row_h,
                        s.pad,
                    )
                })
            });
            if let Some((items, selected_idx, hovered_idx, font, dpi, row_h, pad)) = snap {
                // SAFETY: Painting into offscreen 32bpp DIB and blitting atomically.
                if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
                    {
                        let mut surf = dib.surface();
                        surf.clear(DesignTokens::CANVAS);
                        surf.draw_rounded_rect(
                            UiRect::new(0, 0, cw, ch),
                            scale_for_dpi(DesignRadius::MD, dpi) as f32,
                            DesignTokens::CANVAS,
                            Some((DesignTokens::HAIRLINE, 1.0)),
                        );

                        let check_w = scale_for_dpi(22, dpi);
                        for (idx, _) in items.iter().enumerate() {
                            let row_rc = UiRect::new(
                                pad,
                                pad + (idx as i32) * row_h,
                                (cw - pad * 2).max(1),
                                row_h,
                            );
                            let is_hov = hovered_idx == Some(idx);
                            if is_hov {
                                surf.draw_rounded_rect(
                                    row_rc,
                                    DesignRadius::pill_radius(row_rc.height),
                                    DesignTokens::PRIMARY,
                                    None,
                                );
                            }
                            if idx == selected_idx {
                                let chk_col = if is_hov {
                                    DesignTokens::ON_PRIMARY
                                } else {
                                    DesignTokens::PRIMARY
                                };
                                surf.draw_checkmark(
                                    UiRect::new(
                                        row_rc.x + scale_for_dpi(3, dpi),
                                        row_rc.y,
                                        check_w,
                                        row_h,
                                    ),
                                    chk_col,
                                );
                            }
                        }
                    }

                    let check_w = scale_for_dpi(26, dpi);
                    for (idx, label) in items.iter().enumerate() {
                        let is_hov = hovered_idx == Some(idx);
                        let fg = if is_hov {
                            DesignTokens::ON_PRIMARY
                        } else {
                            DesignTokens::INK
                        };
                        let text_rc = UiRect::new(
                            pad + check_w,
                            pad + (idx as i32) * row_h,
                            (cw - pad * 2 - check_w - scale_for_dpi(6, dpi)).max(1),
                            row_h,
                        );
                        // SAFETY: Drawing ClearType row label onto `dib.hdc()`.
                        unsafe { draw_left_label(dib.hdc(), text_rc, label, font, fg) };
                    }
                    // SAFETY: Presenting completed DIB frame.
                    unsafe { dib.present(hdc) };
                }
            }
            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_DESTROY => {
            POPOVER_MENU.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    s.done = true;
                }
            });
            0
        }
        _ => {
            // SAFETY: Default handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
