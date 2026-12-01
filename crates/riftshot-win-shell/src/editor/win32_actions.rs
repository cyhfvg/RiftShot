//! Editor multi-tab commands, font/style pickers, and customizable shortcut dispatch.

use std::ptr;

use riftshot_core::annotate::LayerOrderOp;
use riftshot_core::codec::format_byte_size;
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetFocus, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;

use super::WinEditorTool;
use super::canvas_zoom::{CanvasZoomCommand, apply_canvas_zoom};
use super::tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES};
use super::win32::{
    EDITOR, EditorDropdown, format_ready_status, show_error_box, update_editor_window_title,
};
use super::win32_geom::{
    EditorHitTarget, LINE_STYLE_LABELS, STROKE_LABELS, STROKE_PRESETS, layout_editor_controls,
};
use crate::modern_ui::win32::show_modern_dropdown_menu;
use crate::screen::{
    rgba_to_bgra,
    win32::{copy_image_to_clipboard, is_alt_key_down, save_image_dialog},
};
use crate::state::{
    current_copy_quality, current_save_quality, current_shortcuts, quality_short_label,
    resolve_effective_quality, wtr, wtr_args,
};
use crate::ui::gdi::{choose_color_dialog, rasterize_text_gdi};
use riftshot_core::annotate::LineStyle;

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
        if let Some(tab) = ed.workspace.active_tab() {
            ed.rendered_bgra = rgba_to_bgra(&tab.ctrl.render());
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

/// Switches the active tool in the single Editor window, repaints the segmented capsule, and focuses the canvas.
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
fn select_editor_tool(editor_hwnd: HWND, tool: WinEditorTool) {
    let handles = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        ed.workspace.set_tool(tool);
        ed.stroke_points.clear();
        ed.dragging_selection = false;
        ed.status_text = wtr_args("editor.status.tool", &[("tool", tool.localized_label())]);
        Some(ed.canvas_hwnd)
    });
    if let Some(canvas_hwnd) = handles {
        // SAFETY: Repainting modern segmented bar & status text, returning focus to canvas.
        unsafe {
            InvalidateRect(editor_hwnd, ptr::null(), 0);
            SetFocus(canvas_hwnd);
        }
    }
}

/// Re-rasterizes and updates the currently selected Text annotation (if any) using the workspace's
/// active font family, font size, and color.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `bool` - `true` if a selected Text annotation was restyled and redrawn.
///
/// # Errors / Exceptions
/// * Validation errors are displayed via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// let updated = restyle_selected_text_if_any(hwnd);
/// ```
fn restyle_selected_text_if_any(editor_hwnd: HWND) -> bool {
    let style_ctx = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        let (text, _, _, _) = tab.ctrl.selected_text_style()?;
        Some((
            text,
            ed.workspace.font_family().map(str::to_string),
            ed.workspace.font_size(),
            ed.workspace.color(),
        ))
    });
    let Some((text, fam, size, color)) = style_ctx else {
        return false;
    };
    let bmp = rasterize_text_gdi(&text, fam.as_deref(), size, color);
    let res = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab_mut()?;
        Some(tab.ctrl.apply_style_to_selected_text(bmp))
    });
    match res {
        Some(Ok(true)) => {
            let font_label = fam.as_deref().unwrap_or_else(|| wtr("editor.font_default"));
            refresh_editor_canvas(
                editor_hwnd,
                Some(wtr_args(
                    "editor.status.text_updated",
                    &[
                        ("font", font_label),
                        ("size", &(size.round() as u32).to_string()),
                    ],
                )),
            );
            true
        }
        Some(Err(err)) => {
            // SAFETY: `editor_hwnd` is the live editor window.
            unsafe { show_error_box(editor_hwnd, &err.to_string()) };
            false
        }
        _ => false,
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
fn close_editor_tab(hwnd: HWND, index: usize) {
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
            ed.rendered_bgra = rgba_to_bgra(&tab.ctrl.render());
            ed.status_text = format_ready_status(ed.workspace.tool());
        }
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
/// * `()` - Re-renders the selected tab, syncs scrollbars, updates window title, and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// switch_editor_tab(hwnd, 1);
/// ```
pub(super) fn switch_editor_tab(hwnd: HWND, index: usize) {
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
            ed.rendered_bgra = rgba_to_bgra(&tab.ctrl.render());
            ed.status_text = format_ready_status(ed.workspace.tool());
        }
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

/// Opens a modern popover dropdown for Stroke Width, Font Family, or Font Size and applies selection.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `dropdown` - Which [`EditorDropdown`] pill was clicked.
///
/// # Returns
/// * `()` - Shows anchored popover, updates workspace style, and restyles selected Text if applicable.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_style_dropdown(hwnd, EditorDropdown::FontFamily);
/// ```
fn open_style_dropdown(hwnd: HWND, dropdown: EditorDropdown) {
    let popup_ctx = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        ed.active_dropdown = Some(dropdown);
        let (pill_rc, items, cur_idx) = match dropdown {
            EditorDropdown::Stroke => (
                ed.geom.stroke_pill,
                STROKE_LABELS.iter().map(|&s| s.to_string()).collect(),
                ed.stroke_idx,
            ),
            EditorDropdown::LineStyle => (
                ed.geom.line_style_pill,
                LINE_STYLE_LABELS.iter().map(|&s| s.to_string()).collect(),
                if ed.workspace.line_style() == LineStyle::Dashed {
                    1
                } else {
                    0
                },
            ),
            EditorDropdown::FontFamily => {
                let mut list = Vec::with_capacity(WINDOWS_FONT_FAMILIES.len() + 1);
                list.push(wtr("editor.font_default").to_string());
                for &fam in &WINDOWS_FONT_FAMILIES {
                    list.push(fam.to_string());
                }
                (ed.geom.font_family_pill, list, ed.font_family_idx)
            }
            EditorDropdown::FontSize => (
                ed.geom.font_size_pill,
                FONT_SIZE_PRESETS
                    .iter()
                    .map(|&sz| format!("{}px", sz.round() as u32))
                    .collect(),
                ed.font_size_idx,
            ),
        };
        Some((pill_rc, items, cur_idx, ed.dpi, ed.canvas_hwnd))
    });
    // SAFETY: Highlighting active dropdown border.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };

    let Some((pill_rc, items, cur_idx, dpi, canvas_hwnd)) = popup_ctx else {
        return;
    };
    // SAFETY: Opening modern macOS-styled popover menu anchored at `pill_rc`.
    let chosen = unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &items, cur_idx, dpi) };
    let mut should_restyle_text = false;
    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == hwnd
        {
            ed.active_dropdown = None;
            if let Some(idx) = chosen {
                match dropdown {
                    EditorDropdown::Stroke => {
                        let clamped = idx.min(STROKE_PRESETS.len() - 1);
                        ed.stroke_idx = clamped;
                        ed.workspace.set_stroke_width(STROKE_PRESETS[clamped]);
                    }
                    EditorDropdown::LineStyle => {
                        let style = if idx == 0 {
                            LineStyle::Solid
                        } else {
                            LineStyle::Dashed
                        };
                        ed.line_style_idx = idx.min(1);
                        ed.workspace.set_line_style(style);
                    }
                    EditorDropdown::FontFamily => {
                        let max_idx = WINDOWS_FONT_FAMILIES.len();
                        let clamped = idx.min(max_idx);
                        ed.font_family_idx = clamped;
                        let fam = if clamped == 0 {
                            None
                        } else {
                            Some(WINDOWS_FONT_FAMILIES[clamped - 1].to_string())
                        };
                        ed.workspace.set_font_family(fam);
                        should_restyle_text = true;
                    }
                    EditorDropdown::FontSize => {
                        let clamped = idx.min(FONT_SIZE_PRESETS.len() - 1);
                        ed.font_size_idx = clamped;
                        ed.workspace.set_font_size(FONT_SIZE_PRESETS[clamped]);
                        should_restyle_text = true;
                    }
                }
            }
        }
    });

    if should_restyle_text {
        let _ = restyle_selected_text_if_any(hwnd);
    }
    // SAFETY: Repainting closed dropdown pill and returning focus to canvas.
    unsafe {
        InvalidateRect(hwnd, ptr::null(), 0);
        SetFocus(canvas_hwnd);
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
fn execute_editor_target_inner(hwnd: HWND, target: EditorHitTarget, allow_alt_override: bool) {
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
                    Some(ed.canvas_hwnd)
                });
                let _ = restyle_selected_text_if_any(hwnd);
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
        EditorHitTarget::Undo => {
            cancel_selection_drag(hwnd);
            let changed = EDITOR.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab_mut())
                    .is_some_and(|tab| tab.ctrl.undo())
            });
            let msg = wtr(if changed {
                "editor.status.undo_done"
            } else {
                "editor.status.undo_empty"
            })
            .to_string();
            refresh_editor_canvas(hwnd, Some(msg));
        }
        EditorHitTarget::Redo => {
            cancel_selection_drag(hwnd);
            let changed = EDITOR.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab_mut())
                    .is_some_and(|tab| tab.ctrl.redo())
            });
            let msg = wtr(if changed {
                "editor.status.redo_done"
            } else {
                "editor.status.redo_empty"
            })
            .to_string();
            refresh_editor_canvas(hwnd, Some(msg));
        }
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
            let _ = EDITOR.with(|slot| {
                slot.borrow_mut()
                    .as_mut()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab_mut())
                    .map(|tab| super::selection::duplicate_selected(&mut tab.ctrl))
            });
            let img = EDITOR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab())
                    .map(|tab| tab.ctrl.render())
            });
            if let Some(rendered) = img {
                let quality = resolve_effective_quality(
                    current_copy_quality(),
                    allow_alt_override && is_alt_key_down(),
                );
                // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
                match unsafe { copy_image_to_clipboard(hwnd, &rendered, quality) } {
                    Ok(bytes) => set_editor_status(
                        hwnd,
                        wtr_args(
                            "editor.status.copied_detail",
                            &[
                                ("mode", quality_short_label(quality)),
                                ("size", &format_byte_size(bytes)),
                            ],
                        ),
                    ),
                    Err(err) => {
                        // SAFETY: `hwnd` is the live editor window.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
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
            let img = EDITOR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|e| e.hwnd == hwnd)
                    .and_then(|ed| ed.workspace.active_tab())
                    .map(|tab| tab.ctrl.render())
            });
            if let Some(rendered) = img {
                let quality = resolve_effective_quality(
                    current_save_quality(),
                    allow_alt_override && is_alt_key_down(),
                );
                // SAFETY: `hwnd` is the live editor window.
                match unsafe {
                    save_image_dialog(hwnd, &rendered, "RiftShot-Annotated.png", quality)
                } {
                    Ok(Some((path, bytes))) => {
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                        set_editor_status(
                            hwnd,
                            wtr_args(
                                "editor.status.saved_detail",
                                &[
                                    ("mode", quality_short_label(quality)),
                                    ("size", &format_byte_size(bytes)),
                                    ("file", name),
                                ],
                            ),
                        );
                    }
                    Ok(None) => {}
                    Err(err) => {
                        // SAFETY: `hwnd` is the live editor window.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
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

/// Processes customizable keyboard shortcuts, `Ctrl+W` tab close, and single-key tool hotkeys.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `wparam` - Virtual-key code from `WM_KEYDOWN` / `WM_SYSKEYDOWN`.
///
/// # Returns
/// * `bool` - `true` if the key press matched an Editor shortcut or tool hotkey.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let handled = handle_editor_keydown(hwnd, wparam);
/// ```
pub(super) fn handle_editor_keydown(hwnd: HWND, wparam: WPARAM) -> bool {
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

    if !ctrl_down && !alt_down && !shift_down && !win_down && (vk == 0x52 || vk == 0x46) {
        let flip = vk == 0x46;
        EDITOR.with(|slot| {
            if let Some(ed) = slot.borrow_mut().as_mut().filter(|ed| ed.hwnd == hwnd)
                && let Some(tab) = ed.workspace.active_tab_mut()
                && crate::editor::tool::apply_editor_transform(&mut tab.ctrl, flip).is_ok()
            {
                // SAFETY: Repainting the editor after the image changes size.
                unsafe { InvalidateRect(hwnd, std::ptr::null(), 0) };
            }
        });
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
        execute_editor_target_inner(hwnd, EditorHitTarget::Copy, false);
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
