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
use super::win32::EDITOR;
use crate::ui::CanvasViewport;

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
                ..
            } => Some(inline_text::InlineTextSpec {
                anchor: Point2D::new(*x, *y),
                tail_anchor: None,
                font_family: font_family.clone(),
                font_size: *font_size,
                color: *text_color,
                dpi: ed.dpi,
                editing_id: Some(id),
                initial_text: Some(text.clone()),
            }),
            AnnotationKind::Callout {
                x,
                y,
                text,
                font_family,
                font_size,
                text_color,
                tail_tip,
                ..
            } => Some(inline_text::InlineTextSpec {
                anchor: Point2D::new(*x, *y),
                tail_anchor: Some(*tail_tip),
                font_family: font_family.clone(),
                font_size: *font_size,
                color: *text_color,
                dpi: ed.dpi,
                editing_id: Some(id),
                initial_text: Some(text.clone()),
            }),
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
