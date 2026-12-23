//! Keyboard shortcut, zoom, transform, and single-key tool hotkey dispatch for the Win32 Editor.

use windows_sys::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, VK_CONTROL, VK_DOWN, VK_LEFT, VK_LWIN, VK_MENU, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_UP,
};

use windows_sys::Win32::UI::WindowsAndMessaging::{SendMessageW, WM_CLOSE};

use super::WinEditorTool;
use super::canvas_zoom::{CanvasZoomCommand, apply_canvas_zoom};
use super::win32::{EDITOR, update_editor_window_title};
use super::win32_actions::{
    close_editor_tab, execute_editor_target, execute_editor_target_inner, refresh_editor_canvas,
    select_editor_tool,
};
use super::win32_export::execute_copy_action;
use super::win32_geom::EditorHitTarget;
use super::win32_layout::sync_canvas_scrollbars;
use crate::state::current_shortcuts;

/// Processes customizable keyboard shortcuts, `Ctrl+W` tab close, `Ctrl+R` / `Ctrl+F`
/// rotate and flip, and single-key tool hotkeys.
///
/// Returns `false` immediately when an inline text editor is active so letter keys, digits,
/// `Ctrl+C`, and `Ctrl+W` reach the subclassed `EDIT` control.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `wparam` - Virtual-key code from `WM_KEYDOWN` / `WM_SYSKEYDOWN`.
/// * `lparam` - Message `LPARAM`. Bit 30 is set on auto-repeated key events.
///
/// # Returns
/// * `bool` - `false` immediately when inline text is active. Otherwise `true` if the key
///   press matched an Editor shortcut or tool hotkey.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let handled = handle_editor_keydown(hwnd, wparam, lparam);
/// ```
pub(super) fn handle_editor_keydown(hwnd: HWND, wparam: WPARAM, lparam: LPARAM) -> bool {
    // SAFETY: `GetKeyState` has no preconditions.
    let (ctrl_down, alt_down, shift_down, win_down) = unsafe {
        let c = (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0;
        let a = (GetKeyState(i32::from(VK_MENU)) as u16 & 0x8000) != 0;
        let sh = (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0;
        let lw = (GetKeyState(i32::from(VK_LWIN)) as u16 & 0x8000) != 0;
        let rw = (GetKeyState(i32::from(VK_RWIN)) as u16 & 0x8000) != 0;
        (c, a, sh, lw || rw)
    };
    let vk = wparam as u16;
    let sc = current_shortcuts();

    if super::inline_text::is_active() {
        return false;
    }

    // Ctrl+W closes the currently active panel tab (or the Editor window if it is the last tab)
    if ctrl_down && !alt_down && !shift_down && !win_down && vk == 0x57 {
        let active_idx = EDITOR.with(|slot| {
            slot.borrow()
                .as_ref()
                .filter(|e| e.hwnd == hwnd)
                .map(|ed| ed.workspace.active_index())
        });
        if let Some(idx) = active_idx {
            close_editor_tab(hwnd, idx);
            return true;
        }
    }

    // 4-level progressive Escape ladder:
    // 1) Inline text editor or active stroke/drag/resize gesture
    // 2) Open Beautify drawer
    // 3) Active annotation selection
    // 4) Request window close (WM_CLOSE)
    if !ctrl_down && !alt_down && !shift_down && !win_down && vk == 0x1B {
        if super::inline_text::is_active() {
            return false;
        }
        enum EscAction {
            CancelGesture {
                interrupted_resize: Option<riftshot_core::capture_math::ResizeHandle>,
                was_moving: bool,
            },
            CloseBeautify,
            ClearSelection,
            CloseWindow,
        }
        let action = EDITOR.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(ed) = guard.as_mut().filter(|e| e.hwnd == hwnd) else {
                return EscAction::CloseWindow;
            };
            if !ed.stroke_points.is_empty() || ed.dragging_selection || ed.resizing_handle.is_some()
            {
                let interrupted_resize = ed.resizing_handle;
                let was_moving = ed.dragging_selection || interrupted_resize.is_some();
                ed.stroke_points.clear();
                ed.dragging_selection = false;
                ed.resizing_handle = None;
                if let Some(tab) = ed.workspace.active_tab_mut() {
                    tab.ctrl.session.end_drag_preview();
                }
                return EscAction::CancelGesture {
                    interrupted_resize,
                    was_moving,
                };
            }
            if ed.beautify_drawer_open {
                return EscAction::CloseBeautify;
            }
            if let Some(tab) = ed.workspace.active_tab_mut()
                && (tab.ctrl.selected_id.is_some() || !tab.ctrl.extra_ids.is_empty())
            {
                tab.ctrl.selected_id = None;
                tab.ctrl.extra_ids.clear();
                return EscAction::ClearSelection;
            }
            EscAction::CloseWindow
        });
        match action {
            EscAction::CancelGesture {
                interrupted_resize,
                was_moving,
            } => {
                super::win32_actions::finish_interrupted_text_resize(hwnd, interrupted_resize);
                if was_moving {
                    EDITOR.with(|slot| {
                        if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == hwnd)
                            && let Some(tab) = ed.workspace.active_tab_mut()
                        {
                            tab.ctrl.end_move_gesture();
                        }
                    });
                }
                // SAFETY: Releasing any active mouse capture from the aborted gesture.
                unsafe { windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture() };
                refresh_editor_canvas(hwnd, None);
            }
            EscAction::CloseBeautify => {
                execute_editor_target(hwnd, EditorHitTarget::BeautifyToggle);
            }
            EscAction::ClearSelection => {
                refresh_editor_canvas(hwnd, None);
            }
            EscAction::CloseWindow => {
                // SAFETY: `hwnd` is a live top-level Editor window; posting WM_CLOSE reuses the
                // existing dirty-confirm + DestroyWindow path in `editor/win32.rs`.
                unsafe { SendMessageW(hwnd, WM_CLOSE, 0, 0) };
            }
        }
        return true;
    }

    if ctrl_down && !alt_down && !win_down {
        let command = match vk {
            0xBB | 0x6B => Some(CanvasZoomCommand::Factor(1.25)),
            0xBD | 0x6D => Some(CanvasZoomCommand::Factor(0.8)),
            0x30 if !shift_down => Some(CanvasZoomCommand::Fit),
            0x31 if !shift_down => Some(CanvasZoomCommand::Actual),
            _ => None,
        };
        if let Some(command) = command {
            apply_canvas_zoom(hwnd, command, None);
            return true;
        }
    }

    if ctrl_down && !alt_down && !shift_down && !win_down && (vk == 0x52 || vk == 0x46) {
        let flip = vk == 0x46;
        let transformed = EDITOR.with(|slot| {
            slot.borrow_mut()
                .as_mut()
                .filter(|ed| ed.hwnd == hwnd)
                .and_then(|ed| ed.workspace.active_tab_mut())
                .is_some_and(|tab| {
                    crate::editor::tool::apply_editor_transform(&mut tab.ctrl, flip).is_ok()
                })
        });
        if transformed {
            update_editor_window_title(hwnd);
            sync_canvas_scrollbars(hwnd);
            refresh_editor_canvas(hwnd, None);
        }
        return true;
    }

    if sc
        .editor_undo
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        execute_editor_target(hwnd, EditorHitTarget::Undo);
        return true;
    }
    if sc
        .editor_redo
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        execute_editor_target(hwnd, EditorHitTarget::Redo);
        return true;
    }
    if sc
        .editor_copy
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        // Bit 30 of `WM_KEYDOWN` `LPARAM` is set when the key is auto-repeating.
        let from_repeat = (lparam as u32 & 0x4000_0000) != 0;
        execute_copy_action(hwnd, true, from_repeat, false);
        return true;
    }
    if sc
        .editor_save
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        execute_editor_target_inner(hwnd, EditorHitTarget::Save, false);
        return true;
    }
    if sc
        .editor_send_to_stitch
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        execute_editor_target(hwnd, EditorHitTarget::SendToStitch);
        return true;
    }
    if sc
        .editor_delete
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        execute_editor_target(hwnd, EditorHitTarget::Delete);
        return true;
    }

    // Standard Ctrl+Shift+Z secondary alias for Redo
    if ctrl_down && shift_down && !alt_down && !win_down && vk == 0x5A {
        execute_editor_target(hwnd, EditorHitTarget::Redo);
        return true;
    }

    if !ctrl_down && !alt_down && !win_down {
        let step = if shift_down { 10.0 } else { 1.0 };
        let delta = match vk {
            v if v == VK_LEFT => Some((-step, 0.0)),
            v if v == VK_RIGHT => Some((step, 0.0)),
            v if v == VK_UP => Some((0.0, -step)),
            v if v == VK_DOWN => Some((0.0, step)),
            _ => None,
        };
        if let Some((dx, dy)) = delta {
            return nudge_selected_annotations(hwnd, dx, dy);
        }
    }

    if ctrl_down || alt_down || shift_down || win_down {
        return false;
    }

    match vk {
        0x30 => {
            select_editor_tool(hwnd, WinEditorTool::Select);
            true
        }
        0x31 => {
            select_editor_tool(hwnd, WinEditorTool::Arrow);
            true
        }
        0x32 => {
            select_editor_tool(hwnd, WinEditorTool::Rect);
            true
        }
        0x33 => {
            select_editor_tool(hwnd, WinEditorTool::RoundedRect);
            true
        }
        0x34 => {
            select_editor_tool(hwnd, WinEditorTool::Ellipse);
            true
        }
        0x35 => {
            select_editor_tool(hwnd, WinEditorTool::Line);
            true
        }
        0x36 => {
            select_editor_tool(hwnd, WinEditorTool::Highlighter);
            true
        }
        0x37 => {
            select_editor_tool(hwnd, WinEditorTool::StepNumber);
            true
        }
        0x38 => {
            select_editor_tool(hwnd, WinEditorTool::MosaicRect);
            true
        }
        0x39 => {
            select_editor_tool(hwnd, WinEditorTool::BlurRect);
            true
        }
        0x54 => {
            select_editor_tool(hwnd, WinEditorTool::Text);
            true
        }
        _ => false,
    }
}

/// Moves the current annotation selection by `(dx, dy)` image pixels as one undo step.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `dx` - Horizontal nudge in image pixels.
/// * `dy` - Vertical nudge in image pixels.
///
/// # Returns
/// * `bool` - `true` when a selection existed and the key was consumed.
///
/// # Errors / Exceptions
/// * None. A failed move is ignored and the canvas is left unchanged.
///
/// # Examples
/// ```ignore
/// nudge_selected_annotations(hwnd, 1.0, 0.0);
/// ```
fn nudge_selected_annotations(hwnd: HWND, dx: f32, dy: f32) -> bool {
    let moved = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(ed) = guard.as_mut().filter(|e| e.hwnd == hwnd) else {
            return false;
        };
        let Some(tab) = ed.workspace.active_tab_mut() else {
            return false;
        };
        if tab.ctrl.selected_count() == 0 {
            return false;
        }
        tab.ctrl.begin_move_gesture();
        let ok = tab.ctrl.move_selected(dx, dy).unwrap_or(false);
        tab.ctrl.end_move_gesture();
        ok
    });
    if moved {
        refresh_editor_canvas(hwnd, None);
    }
    moved
}
