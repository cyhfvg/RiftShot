//! Editor toolbar command execution, customizable shortcut dispatch, and segmented bar surface painting.

use std::ptr;

use riftshot_core::annotate::LayerOrderOp;
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, SetFocus, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT,
};

use super::WinEditorTool;
use super::win32::{EDITORS, EditorWindowState, show_error_box};
use super::win32_geom::{EditorHitTarget, FONT_PRESETS, SIZE_LABELS, STROKE_PRESETS};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label, show_modern_dropdown_menu};
use crate::modern_ui::{ModernPalette, PillVisualStyle};
use crate::screen::{
    rgba_to_bgra,
    win32::{copy_image_to_clipboard, save_image_dialog},
};
use crate::state::{current_shortcuts, wtr, wtr_args};
use crate::ui::gdi::{choose_color_dialog, draw_centered_label};
use crate::ui::{UiRect, scale_for_dpi};

/// Re-renders the composited image cache for `editor_hwnd`, updates status text, and repaints.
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
    let canvas_opt = EDITORS.with(|slot| {
        let mut map = slot.borrow_mut();
        let ed = map.get_mut(&(editor_hwnd as isize))?;
        ed.rendered_bgra = rgba_to_bgra(&ed.ctrl.render());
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
    let bottom_opt = EDITORS.with(|slot| {
        let mut map = slot.borrow_mut();
        let ed = map.get_mut(&(editor_hwnd as isize))?;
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

/// Switches the active tool in `editor_hwnd`, repaints the segmented capsule, and focuses the canvas.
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
    let handles = EDITORS.with(|slot| {
        let mut map = slot.borrow_mut();
        let ed = map.get_mut(&(editor_hwnd as isize))?;
        ed.ctrl.set_tool(tool);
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

/// Executes an interactive [`EditorHitTarget`] command on `hwnd`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `target` - Clicked or shortcut-dispatched [`EditorHitTarget`].
///
/// # Returns
/// * `()` - Performs tool selection, popover/dialog display, history/layer mutation, or export.
///
/// # Errors / Exceptions
/// * Clipboard, codec, or I/O errors are displayed cleanly via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// execute_editor_target(hwnd, EditorHitTarget::Undo);
/// ```
pub(super) fn execute_editor_target(hwnd: HWND, target: EditorHitTarget) {
    match target {
        EditorHitTarget::Tool(tool) => {
            select_editor_tool(hwnd, tool);
            return;
        }
        EditorHitTarget::ColorPicker => {
            let initial = EDITORS.with(|slot| {
                slot.borrow()
                    .get(&(hwnd as isize))
                    .map_or(RgbaColor::rgb(235, 55, 50), |ed| ed.ctrl.color())
            });
            // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
            if let Some(chosen) = unsafe { choose_color_dialog(hwnd, initial) } {
                let canvas = EDITORS.with(|slot| {
                    let mut map = slot.borrow_mut();
                    let ed = map.get_mut(&(hwnd as isize))?;
                    ed.ctrl.set_color(chosen);
                    Some(ed.canvas_hwnd)
                });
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
        EditorHitTarget::SizeDropdown => {
            let popup_ctx = EDITORS.with(|slot| {
                let mut map = slot.borrow_mut();
                let ed = map.get_mut(&(hwnd as isize))?;
                ed.size_dropdown_open = true;
                Some((ed.geom.size_pill, ed.size_idx, ed.dpi, ed.canvas_hwnd))
            });
            // SAFETY: Highlighting active dropdown border.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            if let Some((pill_rc, cur_idx, dpi, canvas_hwnd)) = popup_ctx {
                let items: Vec<String> = SIZE_LABELS.iter().map(|&s| s.to_string()).collect();
                // SAFETY: Opening modern macOS-styled popover menu anchored at `pill_rc`.
                let chosen =
                    unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &items, cur_idx, dpi) };
                EDITORS.with(|slot| {
                    if let Some(ed) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
                        ed.size_dropdown_open = false;
                        if let Some(idx) = chosen {
                            let clamped = idx.min(STROKE_PRESETS.len() - 1);
                            ed.size_idx = clamped;
                            ed.ctrl.set_stroke_and_font_size(
                                STROKE_PRESETS[clamped],
                                FONT_PRESETS[clamped],
                            );
                        }
                    }
                });
                // SAFETY: Repainting closed dropdown pill and returning focus to canvas.
                unsafe {
                    InvalidateRect(hwnd, ptr::null(), 0);
                    SetFocus(canvas_hwnd);
                }
            }
            return;
        }
        EditorHitTarget::Undo => {
            let changed = EDITORS.with(|slot| {
                slot.borrow_mut()
                    .get_mut(&(hwnd as isize))
                    .is_some_and(|ed| ed.ctrl.undo())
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
            let changed = EDITORS.with(|slot| {
                slot.borrow_mut()
                    .get_mut(&(hwnd as isize))
                    .is_some_and(|ed| ed.ctrl.redo())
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
            let res = EDITORS.with(|slot| {
                slot.borrow_mut()
                    .get_mut(&(hwnd as isize))
                    .map(|ed| ed.ctrl.delete_selected())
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
            let res = EDITORS.with(|slot| {
                slot.borrow_mut()
                    .get_mut(&(hwnd as isize))
                    .map(|ed| ed.ctrl.reorder_selected(LayerOrderOp::BringToFront))
            });
            if let Some(Ok(())) = res {
                refresh_editor_canvas(hwnd, Some(wtr("editor.status.front").to_string()));
            }
        }
        EditorHitTarget::Back => {
            let res = EDITORS.with(|slot| {
                slot.borrow_mut()
                    .get_mut(&(hwnd as isize))
                    .map(|ed| ed.ctrl.reorder_selected(LayerOrderOp::SendToBack))
            });
            if let Some(Ok(())) = res {
                refresh_editor_canvas(hwnd, Some(wtr("editor.status.back").to_string()));
            }
        }
        EditorHitTarget::Copy => {
            let img = EDITORS.with(|slot| {
                slot.borrow()
                    .get(&(hwnd as isize))
                    .map(|ed| ed.ctrl.render())
            });
            if let Some(rendered) = img {
                // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
                match unsafe { copy_image_to_clipboard(hwnd, &rendered) } {
                    Ok(()) => set_editor_status(hwnd, wtr("editor.status.copied").to_string()),
                    Err(err) => {
                        // SAFETY: `hwnd` is the live editor window.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
        }
        EditorHitTarget::SendToStitch => {
            let img = EDITORS.with(|slot| {
                slot.borrow()
                    .get(&(hwnd as isize))
                    .map(|ed| ed.ctrl.render())
            });
            if let Some(rendered) = img {
                crate::tray::win32::send_image_to_stitcher(
                    rendered,
                    Some(wtr("editor.annotated_label").to_string()),
                );
                set_editor_status(hwnd, wtr("editor.status.sent_stitch").to_string());
            }
        }
        EditorHitTarget::Save => {
            let img = EDITORS.with(|slot| {
                slot.borrow()
                    .get(&(hwnd as isize))
                    .map(|ed| ed.ctrl.render())
            });
            if let Some(rendered) = img {
                // SAFETY: `hwnd` is the live editor window.
                match unsafe { save_image_dialog(hwnd, &rendered, "RiftShot-Annotated.png") } {
                    Ok(Some(path)) => {
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                        set_editor_status(hwnd, wtr_args("editor.status.saved", &[("file", name)]));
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

    let canvas = EDITORS.with(|slot| slot.borrow().get(&(hwnd as isize)).map(|ed| ed.canvas_hwnd));
    if let Some(ch) = canvas {
        // SAFETY: Returning keyboard focus to canvas after action pill click.
        unsafe { SetFocus(ch) };
    }
}

/// Processes customizable keyboard shortcuts and single-key tool hotkeys for an open Editor window.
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
        execute_editor_target(hwnd, EditorHitTarget::Copy);
        return true;
    }
    if sc
        .editor_save
        .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
    {
        execute_editor_target(hwnd, EditorHitTarget::Save);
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

/// Renders both the top segmented toolbar and bottom action/status bar flicker-free onto `hdc`.
///
/// # Arguments
/// * `hdc` - Active paint DC for the top-level Editor window.
/// * `ed` - Immutable snapshot of [`EditorWindowState`].
/// * `cw` - Client width in pixels.
/// * `ch` - Client height in pixels.
///
/// # Returns
/// * `()` - Blits sub-pixel anti-aliased top and bottom bars onto `hdc`.
///
/// # Safety
/// * `hdc` and `ed`'s `HFONT` handles must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_modern_editor_bars(hdc, ed, cw, ch) };
/// ```
pub(super) unsafe fn paint_modern_editor_bars(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    ed: &EditorWindowState,
    cw: i32,
    ch: i32,
) {
    // SAFETY: Allocating offscreen 32bpp DIB for crisp sub-pixel anti-aliased rendering.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    let dpi = ed.dpi;
    let g = &ed.geom;
    let active_tool = ed.ctrl.tool();
    let active_color = ed.ctrl.color();
    let track_r = scale_for_dpi(8, dpi) as f32;
    let seg_r = scale_for_dpi(6, dpi) as f32;
    let pill_r = scale_for_dpi(7, dpi) as f32;

    let mut tool_fgs: Vec<(WinEditorTool, UiRect, RgbaColor)> =
        Vec::with_capacity(g.tool_pills.len());
    let color_txt_rc;
    let size_txt_rc;
    let undo_fg;
    let redo_fg;
    let delete_fg;
    let front_fg;
    let back_fg;
    let copy_fg;
    let stitch_fg;
    let save_fg;

    {
        let mut surf = dib.surface();
        surf.clear(ModernPalette::BAR_BG);

        // Top & bottom 1px hairline dividers
        surf.fill_rect(
            UiRect::new(0, (g.top_bar.bottom() - 1).max(0), g.top_bar.width, 1),
            ModernPalette::DIVIDER,
        );
        surf.fill_rect(
            UiRect::new(0, g.bottom_bar.y, g.bottom_bar.width, 1),
            ModernPalette::DIVIDER,
        );

        // Recessed macOS segmented capsule track(s)
        for &trk in &g.segment_tracks {
            surf.draw_rounded_rect(
                trk,
                track_r,
                ModernPalette::SEGMENT_TRACK,
                Some((ModernPalette::SEGMENT_BORDER, 1.0)),
            );
        }

        // Individual tool segments
        for &(tool, rc) in &g.tool_pills {
            let target = EditorHitTarget::Tool(tool);
            let fg = surf.draw_pill(
                rc,
                seg_r,
                PillVisualStyle::Segment {
                    selected: tool == active_tool,
                },
                ed.hovered == Some(target),
                ed.pressed == Some(target),
            );
            tool_fgs.push((tool, rc, fg));
        }

        // Color picker pill + Size dropdown pill
        color_txt_rc = surf.draw_color_pill(
            g.color_pill,
            pill_r,
            active_color,
            true,
            ed.hovered == Some(EditorHitTarget::ColorPicker),
            ed.pressed == Some(EditorHitTarget::ColorPicker),
        );
        size_txt_rc = surf.draw_dropdown_pill(
            g.size_pill,
            pill_r,
            ed.hovered == Some(EditorHitTarget::SizeDropdown),
            ed.size_dropdown_open,
            scale_for_dpi(20, dpi),
        );

        // Bottom action pills
        let mut mk = |rc: UiRect, tgt: EditorHitTarget, style: PillVisualStyle| -> RgbaColor {
            surf.draw_pill(
                rc,
                pill_r,
                style,
                ed.hovered == Some(tgt),
                ed.pressed == Some(tgt),
            )
        };
        undo_fg = mk(
            g.undo_pill,
            EditorHitTarget::Undo,
            PillVisualStyle::Secondary,
        );
        redo_fg = mk(
            g.redo_pill,
            EditorHitTarget::Redo,
            PillVisualStyle::Secondary,
        );
        delete_fg = mk(
            g.delete_pill,
            EditorHitTarget::Delete,
            PillVisualStyle::Destructive,
        );
        front_fg = mk(
            g.front_pill,
            EditorHitTarget::Front,
            PillVisualStyle::Secondary,
        );
        back_fg = mk(
            g.back_pill,
            EditorHitTarget::Back,
            PillVisualStyle::Secondary,
        );
        copy_fg = mk(
            g.copy_pill,
            EditorHitTarget::Copy,
            PillVisualStyle::Secondary,
        );
        stitch_fg = mk(
            g.stitch_pill,
            EditorHitTarget::SendToStitch,
            PillVisualStyle::Secondary,
        );
        save_fg = mk(g.save_pill, EditorHitTarget::Save, PillVisualStyle::Primary);
    }

    let dc = dib.hdc();
    let size_lbl = SIZE_LABELS[ed.size_idx.min(SIZE_LABELS.len() - 1)];
    // SAFETY: Rendering ClearType labels onto `dc` and blitting completed frame to `hdc`.
    unsafe {
        for (tool, rc, fg) in tool_fgs {
            draw_centered_label(dc, rc, tool.localized_label(), ed.ui_font, fg);
        }
        draw_left_label(
            dc,
            color_txt_rc,
            wtr("editor.color"),
            ed.ui_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            size_txt_rc,
            size_lbl,
            ed.ui_font,
            ModernPalette::TEXT_PRIMARY,
        );

        draw_centered_label(dc, g.undo_pill, wtr("editor.undo"), ed.ui_font, undo_fg);
        draw_centered_label(dc, g.redo_pill, wtr("editor.redo"), ed.ui_font, redo_fg);
        draw_centered_label(
            dc,
            g.delete_pill,
            wtr("editor.delete"),
            ed.ui_font,
            delete_fg,
        );
        draw_centered_label(dc, g.front_pill, wtr("editor.front"), ed.ui_font, front_fg);
        draw_centered_label(dc, g.back_pill, wtr("editor.back"), ed.ui_font, back_fg);

        draw_left_label(
            dc,
            g.status_rect,
            &ed.status_text,
            ed.status_font,
            ModernPalette::TEXT_SECONDARY,
        );

        draw_centered_label(dc, g.copy_pill, wtr("editor.copy"), ed.ui_font, copy_fg);
        draw_centered_label(
            dc,
            g.stitch_pill,
            wtr("editor.send_to_stitch"),
            ed.ui_font,
            stitch_fg,
        );
        draw_centered_label(dc, g.save_pill, wtr("editor.save"), ed.ui_font, save_fg);

        dib.present(hdc);
    }
}
