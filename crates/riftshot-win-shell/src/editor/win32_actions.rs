//! Editor multi-tab commands, font/style pickers, and customizable shortcut dispatch.
//!
//! Copy and Save live in `win32_export` so this dispatcher stays under the 1000-line cap.

use riftshot_core::annotate::LayerOrderOp;
use std::ptr;

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

use super::WinEditorTool;
use super::selection::{apply_callout_style_to_selected, primary_callout_style};
use super::tool::style_kinds;
use super::win32::{
    EDITOR, EditorDropdown, format_ready_status, show_error_box, update_editor_window_title,
};
use super::win32_export::{execute_copy_action, execute_save_action, execute_save_action_at};
use super::win32_geom::EditorHitTarget;
pub(super) use super::win32_keys::handle_editor_keydown;
use super::win32_layout::{
    invalidate_editor_top_bar, layout_editor_controls, sync_canvas_scrollbars,
};
use super::win32_style_menu::{open_style_dropdown, restyle_selected_text_if_any};
use crate::screen::rgba_to_bgra;
use crate::state::{wtr, wtr_args};
use crate::ui::gdi::choose_color_dialog;
use riftshot_core::capture_math::ResizeHandle;

/// Re-renders the composited image cache for the active tab, updates status text, and repaints.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `status` - Optional localized status message to display in the bottom bar.
///
/// # Returns
/// * `()` - Invalidates both the scrollable canvas and bottom status bar.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_editor_canvas(hwnd, Some("Undone".to_string()));
/// ```
pub(super) fn refresh_editor_canvas(editor_hwnd: HWND, status: Option<String>) {
    let canvas_opt = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        if let Some(tab) = ed.workspace.active_tab_mut() {
            ed.rendered_bgra = std::sync::Arc::new(rgba_to_bgra(&tab.render_display_image()));
        }
        if let Some(s) = status {
            ed.status_text = s;
        }
        Some((ed.canvas_hwnd, ed.geom.bottom_bar))
    });
    if let Some((canvas_hwnd, bottom_bar)) = canvas_opt {
        let brc = RECT {
            left: bottom_bar.x,
            top: bottom_bar.y,
            right: bottom_bar.right(),
            bottom: bottom_bar.bottom(),
        };
        // SAFETY: Repainting live canvas and bottom status bar.
        unsafe {
            InvalidateRect(canvas_hwnd, ptr::null(), 0);
            InvalidateRect(editor_hwnd, &brc, 0);
        }
    }
}

/// Updates only the editor's bottom status message and repaints the bottom bar.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `status` - Localized status text.
///
/// # Returns
/// * `()` - Schedules a repaint of the bottom bar region.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// set_editor_status(hwnd, "Copied to clipboard".to_string());
/// ```
pub(super) fn set_editor_status(editor_hwnd: HWND, status: String) {
    let bottom_opt = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        ed.status_text = status;
        Some(ed.geom.bottom_bar)
    });
    if let Some(bottom_bar) = bottom_opt {
        let brc = RECT {
            left: bottom_bar.x,
            top: bottom_bar.y,
            right: bottom_bar.right(),
            bottom: bottom_bar.bottom(),
        };
        // SAFETY: Repainting bottom bar status region.
        unsafe {
            InvalidateRect(editor_hwnd, &brc, 0);
        }
    }
}

/// Re-rasterizes selected text or a callout after an interrupted handle resize.
///
/// Handle drags bilinear-scale the live bitmap. Mouse-up replaces that preview with a
/// freshly rasterized bitmap. Esc and a tool switch must do the same, or Copy and Save
/// keep the soft preview.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `handle` - Handle that was being dragged, if a resize was interrupted.
///
/// # Returns
/// * `()` - Replaces the preview bitmap when `handle` is present.
///
/// # Errors / Exceptions
/// * Raster or session errors surface through the existing resize finalizer.
///
/// # Examples
/// ```ignore
/// finish_interrupted_text_resize(hwnd, Some(ResizeHandle::BottomRight));
/// ```
pub(super) fn finish_interrupted_text_resize(editor_hwnd: HWND, handle: Option<ResizeHandle>) {
    if let Some(handle) = handle {
        let _ =
            super::win32_style_menu::rerasterize_selected_text_after_resize(editor_hwnd, handle);
    }
}

/// Switches the active tool in the single Editor window, repaints the segmented capsule, and focuses the canvas.
///
/// A tool switch during a text or callout handle resize re-rasterizes at the current size
/// and rebuilds the canvas bitmap, matching mouse-up, so the glyphs do not stay on the
/// bilinear preview.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `tool` - Newly selected [`WinEditorTool`].
///
/// # Returns
/// * `()` - Updates active tool state and repaints the toolbar.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// select_editor_tool(hwnd, WinEditorTool::Arrow);
/// ```
pub(super) fn select_editor_tool(editor_hwnd: HWND, tool: WinEditorTool) {
    let handles = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        let prev = ed.workspace.tool();
        if style_kinds(prev) != style_kinds(tool) {
            ed.style_scroll_x = 0;
        }
        ed.workspace.set_tool(tool);
        let interrupted_resize = ed.resizing_handle;
        let interrupted = ed.dragging_selection || interrupted_resize.is_some();
        ed.stroke_points.clear();
        ed.dragging_selection = false;
        ed.resizing_handle = None;
        if interrupted && let Some(tab) = ed.workspace.active_tab_mut() {
            tab.ctrl.session.end_drag_preview();
        }
        ed.status_text = wtr_args("editor.status.tool", &[("tool", tool.localized_label())]);
        Some((ed.canvas_hwnd, interrupted, interrupted_resize))
    });
    if let Some((canvas_hwnd, interrupted, interrupted_resize)) = handles {
        finish_interrupted_text_resize(editor_hwnd, interrupted_resize);
        if interrupted {
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == editor_hwnd)
                    && let Some(tab) = ed.workspace.active_tab_mut()
                {
                    tab.ctrl.end_move_gesture();
                }
            });
            // SAFETY: Tool switch aborted a captured move or resize gesture.
            unsafe { ReleaseCapture() };
        }
        // Reflow style chips for the new tool and move the canvas below that row.
        layout_editor_controls(editor_hwnd);
        if interrupted {
            // The canvas paints `rendered_bgra`. Re-rasterizing a text resize is not
            // enough: that cache still holds the bilinear preview until it is rebuilt.
            refresh_editor_canvas(editor_hwnd, None);
            // SAFETY: Returning keyboard focus to the canvas after a tool switch.
            unsafe { SetFocus(canvas_hwnd) };
        } else {
            // SAFETY: Repainting the canvas selection/eraser overlay and returning focus.
            unsafe {
                InvalidateRect(canvas_hwnd, ptr::null(), 0);
                SetFocus(canvas_hwnd);
            }
        }
    }
}

/// Closes panel tab `index` inside the single Editor window, or destroys the window if it was the last tab.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `index` - Zero-based tab index to close.
///
/// # Returns
/// * `()` - Updates active tab, title, layout, and canvas, or destroys `hwnd` when empty.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_editor_tab(hwnd, 0);
/// ```
/// Prompts before closing an editor tab or window that has unsaved edits.
///
/// Shows the app's modern custom three-button dialog instead of the native `MessageBoxW`:
/// Primary = Save (returns `execute_save_action(hwnd, false)`; a cancelled save keeps the editor
/// open), Secondary = Discard (proceeds to close), Cancel = abort.
/// A fresh Esc inside the dialog returns `Secondary` (discard and continue closing).
/// Dialog `WM_CLOSE` still returns `Cancel`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `has_dirty` - Whether the tab or window being closed contains unexported edits.
///
/// # Returns
/// * `bool` - `true` to proceed with closing, `false` when the user cancels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if !confirm_close_dirty(hwnd, true) { return; }
/// ```
pub(super) fn confirm_close_dirty(hwnd: HWND, has_dirty: bool) -> bool {
    if !has_dirty {
        return true;
    }
    let _guard = super::win32_quit::DirtyCloseGuard::enter();
    // SAFETY: `hwnd` is the live top-level Editor window; the dialog re-enables and refocuses it.
    match unsafe {
        crate::dialogs::win32::show_modern_confirm(
            hwnd,
            wtr("editor.unsaved.title"),
            wtr("editor.unsaved.message"),
            wtr("editor.unsaved.save"),
            wtr("editor.unsaved.discard"),
            wtr("editor.unsaved.cancel"),
        )
    } {
        crate::dialogs::win32::ConfirmResult::Primary => execute_save_action(hwnd, false),
        crate::dialogs::win32::ConfirmResult::Secondary => true,
        crate::dialogs::win32::ConfirmResult::Cancel => false,
    }
}

/// Prompts before closing the entire Editor window when one or more tabs have unsaved changes.
///
/// If the user chooses **Save**, iterates through every dirty tab in order, activating each tab so
/// the user sees what is being saved, and aborts closing if any save dialog is cancelled.
/// A fresh Esc inside the dialog returns `Secondary` (discard and continue closing).
/// Dialog `WM_CLOSE` still returns `Cancel`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `bool` - `true` when safe to destroy the window, `false` when closing was cancelled. Saving does not switch tabs.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if confirm_close_all_dirty(hwnd) { DestroyWindow(hwnd); }
/// ```
pub(super) fn confirm_close_all_dirty(hwnd: HWND) -> bool {
    let _guard = super::win32_quit::DirtyCloseGuard::enter();
    super::inline_text::commit_if_active();
    let dirty_indices: Vec<usize> = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|ed| ed.hwnd == hwnd)
            .map(|ed| {
                ed.workspace
                    .tabs()
                    .iter()
                    .enumerate()
                    .filter_map(|(i, t)| t.is_dirty().then_some(i))
                    .collect()
            })
            .unwrap_or_default()
    });
    if dirty_indices.is_empty() {
        return true;
    }
    // SAFETY: `hwnd` is the live top-level Editor window.
    match unsafe {
        crate::dialogs::win32::show_modern_confirm(
            hwnd,
            wtr("editor.unsaved.title"),
            wtr("editor.unsaved.message"),
            wtr("editor.unsaved.save"),
            wtr("editor.unsaved.discard"),
            wtr("editor.unsaved.cancel"),
        )
    } {
        crate::dialogs::win32::ConfirmResult::Primary => {
            for idx in dirty_indices {
                if !execute_save_action_at(hwnd, idx, false) {
                    return false;
                }
            }
            true
        }
        crate::dialogs::win32::ConfirmResult::Secondary => true,
        crate::dialogs::win32::ConfirmResult::Cancel => false,
    }
}

/// Closes the panel tab at `index` inside the shared Editor window, destroying the window if it was the last tab.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `index` - Zero-based tab index to close.
///
/// # Returns
/// * `()` - Removes the tab, updates layout/canvas, or destroys the Editor window when empty.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_editor_tab(hwnd, 0);
/// ```
pub(super) fn close_editor_tab(hwnd: HWND, index: usize) {
    super::inline_text::commit_if_active();
    let tab_dirty = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .and_then(|ed| ed.workspace.tabs().get(index))
            .is_some_and(|tab| tab.is_dirty())
    });
    if tab_dirty {
        switch_editor_tab(hwnd, index);
        if !confirm_close_dirty(hwnd, true) {
            return;
        }
    }
    let (remaining, release_capture) = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(ed) = guard.as_mut().filter(|e| e.hwnd == hwnd) else {
            return (None, false);
        };
        let release_capture = ed.dragging_tab.is_some() || ed.dragging_selection;
        let has_more = ed.workspace.close_tab(index);
        if !has_more {
            return (Some(None), release_capture);
        }
        ed.stroke_points.clear();
        ed.dragging_selection = false;
        ed.dragging_tab = None;
        ed.drag_tab_target = None;
        ed.active_dropdown = None;
        if let Some(tab) = ed.workspace.active_tab() {
            ed.rendered_bgra = std::sync::Arc::new(rgba_to_bgra(&tab.render_display_image()));
            ed.status_text = format_ready_status(ed.workspace.tool());
        }
        let _ = super::win32_style_menu::sync_toolbar_from_selection(ed);
        (Some(Some(ed.canvas_hwnd)), release_capture)
    });
    if release_capture {
        // SAFETY: Tab close used to drop drag flags without releasing the capture taken on press.
        unsafe { ReleaseCapture() };
    }
    match remaining {
        Some(None) => {
            // SAFETY: Destroying the single Editor window once its final panel tab closes.
            unsafe { DestroyWindow(hwnd) };
        }
        Some(Some(canvas_hwnd)) => {
            update_editor_window_title(hwnd);
            layout_editor_controls(hwnd);
            // SAFETY: Repainting tab strip & canvas and restoring focus.
            unsafe {
                InvalidateRect(hwnd, ptr::null(), 0);
                InvalidateRect(canvas_hwnd, ptr::null(), 0);
                SetFocus(canvas_hwnd);
            }
        }
        None => {}
    }
}

/// Ends an in-progress selection drag so undo and redo stay one history step.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Clears the drag flag, closes the preview, and releases mouse capture when a drag was active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// cancel_selection_drag(hwnd);
/// ```
/// Applies undo or redo, then copies the restored callout preset onto the style chip.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `redo` - `true` redoes the last undone edit. `false` undoes the last edit.
///
/// # Returns
/// * `()` - Refreshes the canvas, and the style chip when that preset changed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// finish_history_step(hwnd, false);
/// ```
fn finish_history_step(hwnd: HWND, redo: bool) {
    cancel_selection_drag(hwnd);
    let stepped = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        let changed = ed.workspace.active_tab_mut().is_some_and(|tab| {
            if redo {
                tab.ctrl.redo()
            } else {
                tab.ctrl.undo()
            }
        });
        let chip = super::win32_style_menu::sync_toolbar_from_selection(ed);
        Some((changed, chip))
    });
    let (changed, chip) = stepped.unwrap_or((false, false));
    let msg = wtr(match (redo, changed) {
        (false, true) => "editor.status.undo_done",
        (false, false) => "editor.status.undo_empty",
        (true, true) => "editor.status.redo_done",
        (true, false) => "editor.status.redo_empty",
    })
    .to_string();
    update_editor_window_title(hwnd);
    sync_canvas_scrollbars(hwnd);
    refresh_editor_canvas(hwnd, Some(msg));
    if chip {
        invalidate_editor_top_bar(hwnd);
    }
}

fn cancel_selection_drag(hwnd: HWND) {
    let release = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(ed) = guard.as_mut().filter(|e| e.hwnd == hwnd) else {
            return false;
        };
        if !ed.dragging_selection {
            return false;
        }
        ed.dragging_selection = false;
        if let Some(tab) = ed.workspace.active_tab_mut() {
            tab.ctrl.session.end_drag_preview();
            tab.ctrl.end_move_gesture();
        }
        true
    });
    if release {
        // SAFETY: The canvas took mouse capture for the selection drag.
        unsafe { ReleaseCapture() };
    }
}

/// Reorders panel tabs inside the single Editor window and keeps the dragged tab active.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `from` - Zero-based index where the drag started.
/// * `to` - Zero-based drop index in the final tab order.
///
/// # Returns
/// * `()` - Updates tab order and the window caption. Canvas pixels stay on the already active tab.
///
/// # Errors / Exceptions
/// * None. Invalid indices leave the tab strip unchanged.
///
/// # Examples
/// ```ignore
/// reorder_editor_tab(hwnd, 0, 2);
/// ```
pub(super) fn reorder_editor_tab(hwnd: HWND, from: usize, to: usize) {
    let canvas_opt = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        if !ed.workspace.move_tab(from, to) {
            return None;
        }
        Some(ed.canvas_hwnd)
    });
    if let Some(canvas_hwnd) = canvas_opt {
        update_editor_window_title(hwnd);
        // SAFETY: Repainting the reordered tab strip and restoring canvas focus.
        unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
            SetFocus(canvas_hwnd);
        }
    }
}

/// Switches the active panel tab inside the single Editor window to `index`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `index` - Target zero-based panel tab index.
///
/// # Returns
/// * `()` - Scrolls the selected tab into the strip, re-renders it, syncs scrollbars, updates the window title, and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// switch_editor_tab(hwnd, 1);
/// ```
pub(super) fn switch_editor_tab(hwnd: HWND, index: usize) {
    super::inline_text::commit_if_active();
    let canvas_opt = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        if ed.workspace.active_index() == index || !ed.workspace.select_tab(index) {
            return None;
        }
        ed.stroke_points.clear();
        ed.dragging_selection = false;
        ed.active_dropdown = None;
        if let Some(tab) = ed.workspace.active_tab() {
            ed.rendered_bgra = std::sync::Arc::new(rgba_to_bgra(&tab.render_display_image()));
            ed.status_text = format_ready_status(ed.workspace.tool());
        }
        let _ = super::win32_style_menu::sync_toolbar_from_selection(ed);
        let bar_w = ed.geom.tab_bar.width.max(1);
        let count = ed.workspace.tabs().len();
        ed.tab_scroll_x =
            super::win32_geom::tab_scroll_to_reveal(index, count, bar_w, ed.tab_scroll_x, ed.dpi);
        Some(ed.canvas_hwnd)
    });
    if let Some(canvas_hwnd) = canvas_opt {
        update_editor_window_title(hwnd);
        layout_editor_controls(hwnd);
        // SAFETY: Repainting newly activated tab & canvas.
        unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
            InvalidateRect(canvas_hwnd, ptr::null(), 0);
            SetFocus(canvas_hwnd);
        }
    }
}

/// Executes an interactive [`EditorHitTarget`] command on `hwnd`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `target` - Clicked or shortcut-dispatched [`EditorHitTarget`].
///
/// # Returns
/// * `()` - Performs tab switching/closing, tool selection, style changes, history/layer ops, or export.
///
/// # Errors / Exceptions
/// * Clipboard, codec, or I/O errors are displayed cleanly via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// execute_editor_target(hwnd, EditorHitTarget::Undo);
/// ```
pub(super) fn execute_editor_target(hwnd: HWND, target: EditorHitTarget) {
    execute_editor_target_inner(hwnd, target, true);
}

/// Dispatches an editor action with explicit control over whether holding `Alt` temporarily flips Copy/Save quality.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `target` - Activated editor command target.
/// * `allow_alt_override` - `true` for mouse clicks, `false` for keyboard shortcuts (so `Alt`-containing bindings do not invert quality).
///
/// # Returns
/// * `()` - Executes the action and refreshes UI state. Stitch actions leave the Stitcher in front.
///
/// # Errors / Exceptions
/// * None. Errors are surfaced via native error dialogs.
///
/// # Examples
/// ```ignore
/// execute_editor_target_inner(hwnd, EditorHitTarget::Copy, false);
/// ```
pub(super) fn execute_editor_target_inner(
    hwnd: HWND,
    target: EditorHitTarget,
    allow_alt_override: bool,
) {
    super::inline_text::commit_if_active();
    match target {
        EditorHitTarget::Tab(idx) => {
            switch_editor_tab(hwnd, idx);
            return;
        }
        EditorHitTarget::TabClose(idx) => {
            close_editor_tab(hwnd, idx);
            return;
        }
        EditorHitTarget::Tool(tool) => {
            select_editor_tool(hwnd, tool);
            return;
        }
        EditorHitTarget::BeautifyToggle => {
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut()
                    && ed.hwnd == hwnd
                {
                    ed.beautify_drawer_open = !ed.beautify_drawer_open;
                }
            });
            // Reflow the canvas and drawer immediately; `layout_editor_controls` repaints.
            layout_editor_controls(hwnd);
        }
        EditorHitTarget::MoreActions => {
            let popup_info = EDITOR.with(|slot| {
                slot.borrow().as_ref().filter(|e| e.hwnd == hwnd).map(|ed| {
                    (
                        ed.geom.more_actions_pill,
                        ed.geom.overflow_targets.clone(),
                        ed.workspace.tabs().len(),
                        ed.dpi,
                    )
                })
            });
            if let Some((anchor, targets, tab_count, dpi)) = popup_info
                && !targets.is_empty()
            {
                let labels: Vec<String> = targets
                    .iter()
                    .map(|&t| match t {
                        EditorHitTarget::Delete => wtr("editor.delete").to_string(),
                        EditorHitTarget::Front => wtr("editor.front").to_string(),
                        EditorHitTarget::Back => wtr("editor.back").to_string(),
                        EditorHitTarget::BeautifyToggle => wtr("editor.beautify").to_string(),
                        EditorHitTarget::SendToStitch => wtr("editor.send_to_stitch").to_string(),
                        EditorHitTarget::StitchAllTabs => {
                            wtr_args("editor.stitch_tabs", &[("count", &tab_count.to_string())])
                        }
                        _ => String::new(),
                    })
                    .collect();
                // SAFETY: `hwnd` is the live Editor window handle.
                if let Some(choice) = unsafe {
                    crate::modern_ui::win32::show_modern_dropdown_menu(
                        hwnd, anchor, &labels, 0, dpi,
                    )
                } && let Some(&chosen) = targets.get(choice)
                {
                    execute_editor_target(hwnd, chosen);
                }
            }
        }
        EditorHitTarget::BeautifyEnable => {
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == hwnd)
                    && let Some(panel) = ed.workspace.active_beautify_panel_mut()
                {
                    panel.enabled = !panel.enabled;
                }
            });
            refresh_editor_canvas(hwnd, None);
            sync_canvas_scrollbars(hwnd);
            // SAFETY: Repainting Beautify drawer & bottom toggle button.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
        EditorHitTarget::BeautifyPaddingMinus => {
            super::beautify_actions::step_beautify_field(
                hwnd,
                super::beautify_actions::BeautifyField::Padding,
                -8,
            );
        }
        EditorHitTarget::BeautifyPaddingPlus => {
            super::beautify_actions::step_beautify_field(
                hwnd,
                super::beautify_actions::BeautifyField::Padding,
                8,
            );
        }
        EditorHitTarget::BeautifyRadiusMinus => {
            super::beautify_actions::step_beautify_field(
                hwnd,
                super::beautify_actions::BeautifyField::Radius,
                -4,
            );
        }
        EditorHitTarget::BeautifyRadiusPlus => {
            super::beautify_actions::step_beautify_field(
                hwnd,
                super::beautify_actions::BeautifyField::Radius,
                4,
            );
        }
        EditorHitTarget::BeautifyShadow => {
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == hwnd)
                    && let Some(panel) = ed.workspace.active_beautify_panel_mut()
                {
                    panel.shadow = !panel.shadow;
                    panel.enabled = true;
                }
            });
            refresh_editor_canvas(hwnd, None);
            sync_canvas_scrollbars(hwnd);
            // SAFETY: Repainting Beautify drawer after toggling drop shadow.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
        EditorHitTarget::BeautifyBackdrop => {
            super::beautify_actions::open_beautify_dropdown(
                hwnd,
                super::beautify_actions::BeautifyDropdown::Backdrop,
            );
        }
        EditorHitTarget::BeautifyAspect => {
            super::beautify_actions::open_beautify_dropdown(
                hwnd,
                super::beautify_actions::BeautifyDropdown::Aspect,
            );
        }

        EditorHitTarget::CalloutStyle => {
            let changed = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
                let selected = ed
                    .workspace
                    .active_tab()
                    .and_then(|tab| primary_callout_style(&tab.ctrl));
                let base = selected.unwrap_or_else(|| ed.workspace.callout_style());
                ed.workspace.set_callout_style(base);
                let style = ed.workspace.cycle_callout_style();
                let tab = ed.workspace.active_tab_mut()?;
                apply_callout_style_to_selected(&mut tab.ctrl, style).ok()
            });
            if changed == Some(true) {
                refresh_editor_canvas(hwnd, None);
            }
            // SAFETY: Repainting the style bar chip after cycling the Callout preset.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
        EditorHitTarget::ColorPicker => {
            let initial = EDITOR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|e| e.hwnd == hwnd)
                    .map_or(RgbaColor::rgb(235, 55, 50), |ed| ed.workspace.color())
            });
            // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
            if let Some(chosen) = unsafe { choose_color_dialog(hwnd, initial) } {
                let canvas = EDITOR.with(|slot| {
                    let mut guard = slot.borrow_mut();
                    let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
                    ed.workspace.set_color(chosen);
                    let style = (
                        chosen,
                        ed.workspace.stroke_width(),
                        ed.workspace.line_style(),
                    );
                    let _ = ed
                        .workspace
                        .active_tab_mut()
                        .map(|tab| tab.ctrl.restyle_selected(style.0, style.1, style.2));
                    Some(ed.canvas_hwnd)
                });
                let _ = restyle_selected_text_if_any(hwnd, false);
                if let Some(ch) = canvas {
                    // SAFETY: Repainting color swatch pill and restoring focus to canvas.
                    unsafe {
                        InvalidateRect(hwnd, ptr::null(), 0);
                        SetFocus(ch);
                    }
                }
            }
            return;
        }
        EditorHitTarget::StrokeDropdown => {
            open_style_dropdown(hwnd, EditorDropdown::Stroke);
            return;
        }
        EditorHitTarget::LineStyleDropdown => {
            open_style_dropdown(hwnd, EditorDropdown::LineStyle);
            return;
        }
        EditorHitTarget::FontFamilyDropdown => {
            open_style_dropdown(hwnd, EditorDropdown::FontFamily);
            return;
        }
        EditorHitTarget::FontSizeDropdown => {
            open_style_dropdown(hwnd, EditorDropdown::FontSize);
            return;
        }
        EditorHitTarget::Undo => finish_history_step(hwnd, false),
        EditorHitTarget::Redo => finish_history_step(hwnd, true),
        EditorHitTarget::Delete => {
            let res = EDITOR.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab_mut())
                    .map(|tab| tab.ctrl.delete_selected())
            });
            match res {
                Some(Ok(true)) => {
                    refresh_editor_canvas(
                        hwnd,
                        Some(wtr("editor.status.deleted_simple").to_string()),
                    );
                }
                Some(Ok(false)) => {
                    set_editor_status(hwnd, wtr("editor.status.none_selected").to_string());
                }
                Some(Err(err)) => {
                    // SAFETY: `hwnd` is the live editor window.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
                None => {}
            }
        }
        EditorHitTarget::Front => {
            let res = EDITOR.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab_mut())
                    .map(|tab| tab.ctrl.reorder_selected(LayerOrderOp::BringToFront))
            });
            if let Some(Ok(())) = res {
                refresh_editor_canvas(hwnd, Some(wtr("editor.status.front").to_string()));
            }
        }
        EditorHitTarget::Back => {
            let res = EDITOR.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab_mut())
                    .map(|tab| tab.ctrl.reorder_selected(LayerOrderOp::SendToBack))
            });
            if let Some(Ok(())) = res {
                refresh_editor_canvas(hwnd, Some(wtr("editor.status.back").to_string()));
            }
        }
        EditorHitTarget::Copy => {
            execute_copy_action(hwnd, false, false, allow_alt_override);
        }
        EditorHitTarget::SendToStitch => {
            let img_with_lbl = EDITOR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab())
                    .map(|tab| (tab.title.clone(), tab.ctrl.render()))
            });
            if let Some((tab_title, rendered)) = img_with_lbl {
                crate::tray::win32::send_image_to_stitcher(rendered, Some(tab_title));
                set_editor_status(hwnd, wtr("editor.status.sent_stitch").to_string());
            }
        }
        EditorHitTarget::StitchAllTabs => {
            let items = EDITOR.with(|slot| {
                let guard = slot.borrow();
                let ed = guard.as_ref().filter(|e| e.hwnd == hwnd)?;
                if !ed.workspace.can_stitch_tabs() {
                    return None;
                }
                Some(ed.workspace.render_all_tabs())
            });
            if let Some(tab_images) = items {
                let count = tab_images.len();
                crate::tray::win32::stitch_editor_tabs(tab_images);
                set_editor_status(
                    hwnd,
                    wtr_args(
                        "editor.status.stitched_tabs",
                        &[("count", &count.to_string())],
                    ),
                );
            }
        }
        EditorHitTarget::Save => {
            let _ = execute_save_action(hwnd, allow_alt_override);
        }
    }

    // Opening the Stitcher activates that top-level window. Returning focus to the
    // Editor canvas would cover it again.
    if matches!(
        target,
        EditorHitTarget::SendToStitch | EditorHitTarget::StitchAllTabs
    ) {
        return;
    }

    let canvas = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .map(|ed| ed.canvas_hwnd)
    });
    if let Some(ch) = canvas {
        // SAFETY: Returning keyboard focus to canvas after an action that stays in the Editor.
        unsafe { SetFocus(ch) };
    }
}
