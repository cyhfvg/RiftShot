//! Canvas cursor and double-click text editing helpers for the Win32 editor.

use std::ptr;

use riftshot_core::annotate::{AnnotationKind, Point2D};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDC_ARROW, IDC_CROSS, IDC_IBEAM, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, LoadCursorW, SetCursor,
};

use super::WinEditorTool;
use super::inline_text;
use super::selection::selected_ids;
use super::win32::{EDITOR, EditorWindowState};
use crate::ui::CanvasViewport;

/// Updates Select-tool hover chrome for handles, selected outlines, and unselected previews.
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
    let outline_tol = (8.0 / scale).clamp(2.0, 48.0);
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
        tab.ctrl.session.hit_test_handle(ids[0], ix, iy, scale)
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
        if ed.workspace.tool() != WinEditorTool::Select {
            return None;
        }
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
        match ed.workspace.tool() {
            WinEditorTool::Select => match ed.hover_handle {
                Some(ResizeHandle::TopLeft | ResizeHandle::BottomRight) => IDC_SIZENWSE,
                Some(ResizeHandle::TopRight | ResizeHandle::BottomLeft) => IDC_SIZENESW,
                Some(ResizeHandle::Top | ResizeHandle::Bottom) => IDC_SIZENS,
                Some(ResizeHandle::Left | ResizeHandle::Right) => IDC_SIZEWE,
                Some(ResizeHandle::LineStart | ResizeHandle::LineEnd | ResizeHandle::Move) => {
                    IDC_SIZEALL
                }
                _ if ed.hover_outline => IDC_SIZEALL,
                _ => IDC_ARROW,
            },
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
