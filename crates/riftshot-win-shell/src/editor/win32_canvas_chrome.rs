//! Canvas cursor and double-click text editing helpers for the Win32 editor.

use std::ptr;

use riftshot_core::annotate::{AnnotationKind, Point2D};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDC_ARROW, IDC_CROSS, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, LoadCursorW, SetCursor,
};

use super::WinEditorController;
use super::WinEditorTool;
use super::inline_text;
use super::selection::selected_ids;
use super::win32::{EDITOR, EditorWindowState};
use super::win32_canvas_paint::CanvasPaintSnapshot;
use crate::ui::{CanvasProjection, CanvasViewport, handle_hit_viewport_scale, scale_for_dpi};

/// Returns the zoom-scaled outline and annotation hit tolerance in image pixels.
///
/// # Arguments
/// * `scale` - Canvas zoom (`zoom_millis / 1000`).
///
/// # Returns
/// * `f32` - Tolerance clamped to `3.0..=32.0` image pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let tol = outline_hit_tolerance(1.0);
/// ```
pub(super) fn outline_hit_tolerance(scale: f32) -> f32 {
    (8.0 / scale.max(0.01)).clamp(3.0, 32.0)
}

/// Builds the paint snapshot for the active editor tab.
///
/// # Arguments
/// * `ed` - Editor window state.
/// * `cw` - Canvas client width in pixels.
/// * `ch` - Canvas client height in pixels.
///
/// # Returns
/// * `Option<CanvasPaintSnapshot>` - Snapshot for [`super::win32_canvas_paint::paint_editor_canvas`], or `None` when no tab is active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let snapshot = canvas_paint_snapshot(ed, cw, ch);
/// ```
pub(super) fn canvas_paint_snapshot(
    ed: &EditorWindowState,
    cw: i32,
    ch: i32,
) -> Option<CanvasPaintSnapshot> {
    let tab = ed.workspace.active_tab()?;
    let (iw, ih, ox, oy) = tab.display_layout();
    let pad = scale_for_dpi(28, ed.dpi);
    let vp = CanvasViewport::compute_zoomed(CanvasProjection {
        client_w: cw,
        client_h: ch,
        img_w: iw as i32,
        img_h: ih as i32,
        scroll_x: tab.scroll_x,
        scroll_y: tab.scroll_y,
        pad,
        zoom_millis: tab.zoom_millis,
    })
    .with_content_offset(ox as i32, oy as i32);
    let selected_ids = selected_ids(&tab.ctrl);
    let selected_outlines = selected_ids
        .iter()
        .filter_map(|id| tab.ctrl.session.selection_outline(*id))
        .collect();
    Some(CanvasPaintSnapshot {
        img_w: iw as i32,
        img_h: ih as i32,
        dpi: ed.dpi,
        rendered_bgra: std::sync::Arc::clone(&ed.rendered_bgra),
        preview_pts: ed.stroke_points.clone(),
        active_tool: ed.workspace.tool(),
        stroke_width: ed.workspace.stroke_width(),
        vp,
        selected_outlines,
        selected_handles: if selected_ids.len() == 1 {
            selected_ids
                .first()
                .and_then(|id| tab.ctrl.session.resize_handles(*id))
                .unwrap_or_default()
        } else {
            Vec::new()
        },
        hover_handle: ed.hover_handle,
        hover_outline: ed.hover_outline,
        hover_preview_outline: ed.hover_preview_outline,
        hover_image_pt: ed.hover_image_pt,
    })
}

/// Hit-tests a resize handle with the Windows DPI-adjusted viewport scale.
///
/// # Arguments
/// * `session` - Annotation session that owns the selected item.
/// * `id` - Selected annotation identifier.
/// * `ix` - Pointer X in image pixels.
/// * `iy` - Pointer Y in image pixels.
/// * `scale` - Canvas zoom (`zoom_millis / 1000`).
/// * `dpi` - Effective monitor DPI used to size the painted handle.
///
/// # Returns
/// * `Option<riftshot_core::capture_math::ResizeHandle>` - Hit handle, if any.
///
/// # Errors / Exceptions
/// * None. Returns `None` when `id` is absent or no handle is nearby.
///
/// # Examples
/// ```ignore
/// let handle = selected_handle_at(&session, id, ix, iy, scale, dpi);
/// ```
pub(super) fn selected_handle_at(
    session: &riftshot_core::annotate::AnnotationSession,
    id: u64,
    ix: f32,
    iy: f32,
    scale: f32,
    dpi: u32,
) -> Option<riftshot_core::capture_math::ResizeHandle> {
    session.hit_test_handle(id, ix, iy, handle_hit_viewport_scale(scale, dpi))
}

/// Starts a resize gesture when the pointer hits a handle of the single selected annotation.
///
/// # Arguments
/// * `ed` - Mutable editor window state.
/// * `ix` - Pointer X in image pixels.
/// * `iy` - Pointer Y in image pixels.
/// * `scale` - Canvas zoom (`zoom_millis / 1000`).
/// * `pt` - Pointer location stored as the last resize sample.
///
/// # Returns
/// * `bool` - `true` when a resize handle was hit and the gesture started.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if try_begin_selected_handle_resize(ed, ix, iy, scale, pt) { /* capture pointer */ }
/// ```
pub(super) fn try_begin_selected_handle_resize(
    ed: &mut EditorWindowState,
    ix: f32,
    iy: f32,
    scale: f32,
    pt: Point2D,
) -> bool {
    let Some(tab) = ed.workspace.active_tab_mut() else {
        return false;
    };
    if tab.ctrl.selected_count() != 1 {
        return false;
    }
    let Some(id) = tab.ctrl.selected_id() else {
        return false;
    };
    let Some(handle) =
        tab.ctrl
            .session
            .hit_test_handle(id, ix, iy, handle_hit_viewport_scale(scale, ed.dpi))
    else {
        return false;
    };
    ed.resizing_handle = Some(handle);
    ed.last_resize_pt = pt;
    ed.dragging_selection = false;
    tab.ctrl.begin_move_gesture();
    true
}

/// Selects the text or callout under `(ix, iy)` when the hit annotation is editable text.
///
/// # Arguments
/// * `ctrl` - Mutable editor controller.
/// * `ix` - Pointer X in image pixels.
/// * `iy` - Pointer Y in image pixels.
/// * `scale` - Canvas zoom (`zoom_millis / 1000`).
///
/// # Returns
/// * `bool` - `true` when a Text or Callout annotation was selected.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if select_existing_text_or_callout(&mut ctrl, ix, iy, 1.0) { /* skip new text box */ }
/// ```
pub(super) fn select_existing_text_or_callout(
    ctrl: &mut WinEditorController,
    ix: f32,
    iy: f32,
    scale: f32,
) -> bool {
    let tol = outline_hit_tolerance(scale);
    let Some(id) = ctrl.session.hit_test(ix, iy, tol) else {
        return false;
    };
    let is_text = ctrl.session.items().iter().any(|item| {
        item.id == id
            && matches!(
                item.kind,
                AnnotationKind::Text { .. } | AnnotationKind::Callout { .. }
            )
    });
    if !is_text {
        return false;
    }
    ctrl.extra_ids.clear();
    ctrl.selected_id = Some(id);
    true
}

/// Selects the text or callout that a double-click should reopen.
///
/// If the first click of the double-click placed a click-sized annotation on top of existing
/// text, that placement is undone only when the text is still underneath and no later edit
/// has changed the tab history.
///
/// # Arguments
/// * `ed` - Mutable editor window state.
/// * `ix` - Double-click X in image pixels.
/// * `iy` - Double-click Y in image pixels.
/// * `scale` - Canvas zoom (`zoom_millis / 1000`).
///
/// # Returns
/// * `bool` - `true` when a Text or Callout annotation was selected for re-edit.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if select_text_for_reedit(ed, ix, iy, scale) { /* open inline editor */ }
/// ```
pub(super) fn select_text_for_reedit(
    ed: &mut EditorWindowState,
    ix: f32,
    iy: f32,
    scale: f32,
) -> bool {
    let tool = ed.workspace.tool();
    {
        let Some(tab) = ed.workspace.active_tab_mut() else {
            return false;
        };
        if select_existing_text_or_callout(&mut tab.ctrl, ix, iy, scale) {
            ed.last_click_commit = None;
            return true;
        }
    }
    if tool == WinEditorTool::Select {
        return false;
    }
    let Some((tab_id, id, pt, undo_count)) = ed.last_click_commit else {
        return false;
    };
    let tol = outline_hit_tolerance(scale);
    if (pt.x - ix).hypot(pt.y - iy) > tol {
        return false;
    }
    let Some(tab) = ed.workspace.active_tab_mut() else {
        return false;
    };
    if tab.id != tab_id
        || tab.ctrl.selected_id() != Some(id)
        || tab.ctrl.session.snapshot().undo_count != undo_count
        || tab.ctrl.session.hit_test(ix, iy, tol) != Some(id)
    {
        return false;
    }
    if !tab.ctrl.undo() {
        return false;
    }
    if select_existing_text_or_callout(&mut tab.ctrl, ix, iy, scale) {
        ed.last_click_commit = None;
        return true;
    }
    let _ = tab.ctrl.redo();
    if tab.ctrl.session.items().iter().any(|item| item.id == id) {
        tab.ctrl.extra_ids.clear();
        tab.ctrl.selected_id = Some(id);
    }
    false
}

/// Updates hover chrome for handles, selected outlines, and unselected previews.
///
/// # Arguments
/// * `ed` - Mutable editor window state.
/// * `ix` - Pointer X in image pixels.
/// * `iy` - Pointer Y in image pixels.
/// * `scale` - Canvas zoom (`zoom_millis / 1000`).
///
/// # Returns
/// * `bool` - `true` when the hover handle, outline, or preview changed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if refresh_select_hover(ed, ix, iy, scale) { /* repaint */ }
/// ```
pub(super) fn refresh_select_hover(
    ed: &mut EditorWindowState,
    ix: f32,
    iy: f32,
    scale: f32,
) -> bool {
    let outline_tol = outline_hit_tolerance(scale);
    let Some(tab) = ed.workspace.active_tab() else {
        let changed =
            ed.hover_handle.is_some() || ed.hover_outline || ed.hover_preview_outline.is_some();
        ed.hover_handle = None;
        ed.hover_outline = false;
        ed.hover_preview_outline = None;
        return changed;
    };
    let ids = selected_ids(&tab.ctrl);
    let handle = if ids.len() == 1 {
        tab.ctrl
            .session
            .hit_test_handle(ids[0], ix, iy, handle_hit_viewport_scale(scale, ed.dpi))
    } else {
        None
    };
    let outline = handle.is_none()
        && ids.iter().any(|id| {
            tab.ctrl
                .session
                .selection_outline(*id)
                .is_some_and(|item| item.hit_test(ix, iy, outline_tol))
        });
    let preview = if handle.is_none() && !outline {
        tab.ctrl
            .session
            .hit_test(ix, iy, outline_tol)
            .and_then(|id| {
                if ids.contains(&id) {
                    None
                } else {
                    tab.ctrl.session.selection_outline(id)
                }
            })
    } else {
        None
    };
    let changed = ed.hover_handle != handle
        || ed.hover_outline != outline
        || ed.hover_preview_outline != preview;
    ed.hover_handle = handle;
    ed.hover_outline = outline;
    ed.hover_preview_outline = preview;
    changed
}

/// Opens the inline editor on the selected text or callout annotation.
///
/// # Arguments
/// * `editor_hwnd` - Owning top-level Editor window.
/// * `canvas_hwnd` - Canvas child window.
/// * `vp` - Active canvas viewport.
///
/// # Returns
/// * `bool` - `true` when an inline editor was mounted for the current selection.
///
/// # Errors / Exceptions
/// * None. A missing selection or non-text annotation returns `false`.
///
/// # Examples
/// ```ignore
/// if edit_selected_text_annotation(editor_hwnd, canvas_hwnd, &vp) { return 0; }
/// ```
pub(super) fn edit_selected_text_annotation(
    editor_hwnd: HWND,
    canvas_hwnd: HWND,
    vp: &CanvasViewport,
) -> bool {
    let spec = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        let id = tab.ctrl.selected_id()?;
        let item = tab.ctrl.session.items().iter().find(|item| item.id == id)?;
        match &item.kind {
            AnnotationKind::Text {
                x,
                y,
                text,
                font_family,
                font_size,
                text_color,
                raster_bitmap,
                padding,
                ..
            } => {
                let (bw, bh) = raster_bitmap
                    .as_ref()
                    .map_or((0, 0), |bmp| (bmp.width, bmp.height));
                Some(inline_text::InlineTextSpec {
                    anchor: Point2D::new(*x, *y),
                    tail_anchor: None,
                    font_family: font_family.clone(),
                    font_size: *font_size,
                    color: *text_color,
                    dpi: ed.dpi,
                    editing_id: Some(id),
                    initial_text: Some(text.clone()),
                    min_width: (bw as f32 + padding * 2.0).max(*font_size * 4.0),
                    min_height: (bh as f32 + padding * 2.0).max(*font_size + 8.0),
                })
            }
            AnnotationKind::Callout {
                x,
                y,
                text,
                font_family,
                font_size,
                text_color,
                tail_tip,
                raster_bitmap,
                padding,
                ..
            } => {
                let (bw, bh) = raster_bitmap
                    .as_ref()
                    .map_or((0, 0), |bmp| (bmp.width, bmp.height));
                Some(inline_text::InlineTextSpec {
                    anchor: Point2D::new(*x, *y),
                    tail_anchor: Some(*tail_tip),
                    font_family: font_family.clone(),
                    font_size: *font_size,
                    color: *text_color,
                    dpi: ed.dpi,
                    editing_id: Some(id),
                    initial_text: Some(text.clone()),
                    min_width: (bw as f32 + padding * 2.0).max(*font_size * 4.0),
                    min_height: (bh as f32 + padding * 2.0).max(*font_size + 8.0),
                })
            }
            _ => None,
        }
    });
    let Some(spec) = spec else {
        return false;
    };
    inline_text::start(canvas_hwnd, vp, spec)
}

/// Sets the editor canvas cursor from the active tool and hovered selection handle or outline.
///
/// # Arguments
/// * `editor_hwnd` - Owning top-level Editor window.
/// * `canvas_hwnd` - Canvas child window under the pointer.
///
/// # Returns
/// * `()` - Updates the current Win32 cursor.
///
/// # Safety
/// * Call from the canvas `WM_SETCURSOR` handler on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { set_editor_canvas_cursor(editor_hwnd, canvas_hwnd) };
/// ```
pub(super) unsafe fn set_editor_canvas_cursor(editor_hwnd: HWND, canvas_hwnd: HWND) {
    use riftshot_core::capture_math::ResizeHandle;

    let cursor = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let Some(ed) = guard.as_ref().filter(|e| e.hwnd == editor_hwnd) else {
            return IDC_ARROW;
        };
        if ed.canvas_panning {
            return IDC_SIZEALL;
        }
        match ed.hover_handle {
            Some(ResizeHandle::TopLeft | ResizeHandle::BottomRight) => return IDC_SIZENWSE,
            Some(ResizeHandle::TopRight | ResizeHandle::BottomLeft) => return IDC_SIZENESW,
            Some(ResizeHandle::Top | ResizeHandle::Bottom) => return IDC_SIZENS,
            Some(ResizeHandle::Left | ResizeHandle::Right) => return IDC_SIZEWE,
            Some(ResizeHandle::LineStart | ResizeHandle::LineEnd | ResizeHandle::Move) => {
                return IDC_SIZEALL;
            }
            _ if ed.hover_outline && ed.workspace.tool() == WinEditorTool::Select => {
                return IDC_SIZEALL;
            }
            _ => {}
        }
        match ed.workspace.tool() {
            WinEditorTool::Select => IDC_ARROW,
            WinEditorTool::Text | WinEditorTool::Callout => IDC_IBEAM,
            WinEditorTool::Eraser => IDC_CROSS,
            _ => IDC_CROSS,
        }
    });
    let _ = canvas_hwnd;
    // SAFETY: Loading a stock system cursor on the UI thread.
    unsafe {
        SetCursor(LoadCursorW(ptr::null_mut(), cursor));
    }
}
