//! Right-click context menu construction and command dispatch for always-on-top pin windows.

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, DestroyMenu, DestroyWindow, GetCursorPos, HMENU, MF_CHECKED,
    MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING, TPM_BOTTOMALIGN, TPM_LEFTALIGN, TPM_RETURNCMD,
    TrackPopupMenu,
};

use super::interact::{set_pin_opacity, toggle_click_through, toggle_fold, toggle_shadow};
use super::state::{
    DEFAULT_OPACITY, OPACITY_PRESETS, PIN_CLICK_THROUGH, PIN_CLOSE, PIN_COPY, PIN_EDIT, PIN_FOLD,
    PIN_MARK_ARROW, PIN_MARK_CLEAR, PIN_MARK_HIGHLIGHT, PIN_MARK_RECT, PIN_MARK_UNDO,
    PIN_OPACITY_BASE, PIN_SAVE, PIN_SHADOW, PINS, PinMarkTool,
};
use super::titlebar;
use crate::screen::to_wide_null;

/// Displays the right-click context menu with Copy, Save, Edit, Click-Through, Drop Shadow, Fold,
/// Opacity submenu, and Close.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Tracks popup menu at cursor and destroys menu handles on close.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// show_pin_menu(hwnd);
/// ```
pub(super) fn show_pin_menu(hwnd: HWND) {
    // SAFETY: Popup menu destroyed after `TrackPopupMenu` returns (`DestroyMenu` frees submenus recursively).
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let (click_through, cur_opacity, shadow, folded, active_tool, has_markup) = PINS.with(|slot| {
        slot.borrow().get(&(hwnd as isize)).map_or(
            (false, DEFAULT_OPACITY, false, false, None, false),
            |p| {
                (
                    p.click_through,
                    p.opacity,
                    p.shadow,
                    p.folded_rect.is_some(),
                    p.markup.as_ref().filter(|m| m.active).map(|m| m.tool),
                    p.markup
                        .as_ref()
                        .is_some_and(|m| !m.session.items().is_empty()),
                )
            },
        )
    });

    append_pin_item(
        menu,
        PIN_COPY,
        crate::state::wtr("overlay.copy"),
        false,
        true,
    );
    append_pin_item(
        menu,
        PIN_SAVE,
        crate::state::wtr("overlay.save"),
        false,
        true,
    );
    append_pin_item(
        menu,
        PIN_EDIT,
        crate::state::wtr("overlay.edit"),
        false,
        true,
    );
    append_pin_item(menu, PIN_FOLD, crate::state::wtr("pin.fold"), folded, true);
    append_pin_item(
        menu,
        PIN_SHADOW,
        crate::state::wtr("pin.shadow"),
        shadow,
        true,
    );
    append_pin_item(
        menu,
        PIN_CLICK_THROUGH,
        crate::state::wtr("pin.click_through"),
        click_through,
        true,
    );
    // SAFETY: Attached submenu destroyed recursively by `DestroyMenu(menu)`.
    let opacity_menu = unsafe { CreatePopupMenu() };
    if !opacity_menu.is_null() {
        for (idx, &(alpha, pct)) in OPACITY_PRESETS.iter().enumerate() {
            let label = format!("{pct}%");
            append_pin_item(
                opacity_menu,
                PIN_OPACITY_BASE + idx,
                &label,
                cur_opacity == alpha,
                true,
            );
        }
        let wide_opacity = to_wide_null(crate::state::wtr("pin.opacity"));
        // SAFETY: Attaching live `opacity_menu` popup to `menu`.
        unsafe {
            AppendMenuW(menu, MF_POPUP, opacity_menu as usize, wide_opacity.as_ptr());
        }
    }

    // SAFETY: `menu` is a live popup menu handle.
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null()) };
    append_pin_item(
        menu,
        PIN_MARK_HIGHLIGHT,
        crate::state::wtr("pin.mark.highlight"),
        active_tool == Some(PinMarkTool::Highlighter),
        true,
    );
    append_pin_item(
        menu,
        PIN_MARK_RECT,
        crate::state::wtr("pin.mark.rect"),
        active_tool == Some(PinMarkTool::Rect),
        true,
    );
    append_pin_item(
        menu,
        PIN_MARK_ARROW,
        crate::state::wtr("pin.mark.arrow"),
        active_tool == Some(PinMarkTool::Arrow),
        true,
    );
    append_pin_item(
        menu,
        PIN_MARK_UNDO,
        crate::state::wtr("pin.mark.undo"),
        false,
        has_markup,
    );
    append_pin_item(
        menu,
        PIN_MARK_CLEAR,
        crate::state::wtr("pin.mark.clear"),
        false,
        has_markup,
    );

    // SAFETY: `menu` is a live popup menu handle.
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null()) };
    append_pin_item(menu, PIN_CLOSE, crate::state::wtr("pin.close"), false, true);
    titlebar::set_menu_open(hwnd, true);
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `TPM_RETURNCMD` returns the command id. Close therefore runs only after the menu
    // unwinds, so destroying the pin cannot post a thread quit.
    let selected = unsafe {
        GetCursorPos(&mut pt);
        windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_BOTTOMALIGN | TPM_LEFTALIGN,
            pt.x,
            pt.y,
            0,
            hwnd,
            ptr::null(),
        );
        DestroyMenu(menu);
        cmd
    };
    titlebar::set_menu_open(hwnd, false);
    if selected != 0 {
        dispatch_pin_command(hwnd, selected as usize);
    }
}

/// Runs one pin context-menu command. Close destroys only `hwnd`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `cmd` - Menu command id (`PIN_COPY` … opacity presets).
///
/// # Returns
/// * `()` - Performs the command, or does nothing for an unknown id.
///
/// # Errors / Exceptions
/// * None. Copy, save, and edit failures are reported by those commands.
///
/// # Examples
/// ```ignore
/// dispatch_pin_command(hwnd, PIN_CLOSE);
/// ```
pub(super) fn dispatch_pin_command(hwnd: HWND, cmd: usize) {
    match cmd {
        PIN_COPY => super::state::copy_pin(hwnd),
        PIN_SAVE => super::state::save_pin(hwnd),
        PIN_EDIT => super::state::edit_pin(hwnd),
        PIN_CLICK_THROUGH => toggle_click_through(hwnd),
        PIN_SHADOW => toggle_shadow(hwnd),
        PIN_FOLD => toggle_fold(hwnd),
        PIN_MARK_HIGHLIGHT => super::markup::set_tool(hwnd, PinMarkTool::Highlighter),
        PIN_MARK_RECT => super::markup::set_tool(hwnd, PinMarkTool::Rect),
        PIN_MARK_ARROW => super::markup::set_tool(hwnd, PinMarkTool::Arrow),
        PIN_MARK_UNDO => super::markup::undo(hwnd),
        PIN_MARK_CLEAR => super::markup::clear(hwnd),
        // SAFETY: Menu close destroys only this pin window, never the process.
        PIN_CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        id if (PIN_OPACITY_BASE..PIN_OPACITY_BASE + OPACITY_PRESETS.len()).contains(&id) => {
            let alpha = OPACITY_PRESETS[id - PIN_OPACITY_BASE].0;
            set_pin_opacity(hwnd, alpha);
        }
        _ => {}
    }
}

/// Appends a localized menu item to `menu` with optional checkmark and enabled state.
///
/// # Arguments
/// * `menu` - Target Win32 popup menu handle.
/// * `id` - Command identifier delivered via `WM_COMMAND`.
/// * `label` - UTF-8 menu caption.
/// * `checked` - Whether to display a checkmark beside the item.
/// * `enabled` - Whether the item is clickable (`false` applies `MF_GRAYED`).
///
/// # Returns
/// * `()` - Appends item to `menu`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// append_pin_item(menu, PIN_COPY, "Copy", false, true);
/// ```
fn append_pin_item(menu: HMENU, id: usize, label: &str, checked: bool, enabled: bool) {
    let wide = to_wide_null(label);
    let flags =
        MF_STRING | if checked { MF_CHECKED } else { 0 } | if enabled { 0 } else { MF_GRAYED };
    // SAFETY: `menu` is a live popup and `wide` is NUL-terminated.
    unsafe { AppendMenuW(menu, flags, id, wide.as_ptr()) };
}
