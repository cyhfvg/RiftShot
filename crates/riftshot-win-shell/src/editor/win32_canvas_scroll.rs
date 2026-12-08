//! Viewport projection, scrollbar stepping, and Shift-constraint helpers for the Win32 Editor canvas.

use std::mem::size_of;
use std::ptr;

use riftshot_core::annotate::Point2D;
use windows_sys::Win32::Foundation::{HWND, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, GetScrollInfo, SB_HORZ, SB_LINEDOWN, SB_LINELEFT, SB_LINERIGHT, SB_LINEUP,
    SB_PAGEDOWN, SB_PAGELEFT, SB_PAGERIGHT, SB_PAGEUP, SB_THUMBPOSITION, SB_THUMBTRACK, SB_VERT,
    SCROLLINFO, SIF_ALL, SIF_POS,
};

use super::WinEditorTool;
use super::win32::EDITOR;
use crate::ui::{CanvasProjection, CanvasViewport, scale_for_dpi};

/// Computes the active [`CanvasViewport`] for `canvas_hwnd` belonging to the single Editor window.
///
/// # Arguments
/// * `editor_hwnd` - Owning top-level Editor window handle.
/// * `canvas_hwnd` - Scrollable studio canvas child window handle.
///
/// # Returns
/// * `Option<CanvasViewport>` - Computed viewport metrics, or `None` if editor was closed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if let Some(vp) = current_canvas_viewport(editor_hwnd, canvas_hwnd) { ... }
/// ```
pub(super) fn current_canvas_viewport(
    editor_hwnd: HWND,
    canvas_hwnd: HWND,
) -> Option<CanvasViewport> {
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live canvas bounds.
    unsafe { GetClientRect(canvas_hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);
    EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        let (iw, ih, ox, oy) = tab.display_layout();
        let pad = scale_for_dpi(28, ed.dpi);
        Some(
            CanvasViewport::compute_zoomed(CanvasProjection {
                client_w: cw,
                client_h: ch,
                img_w: iw as i32,
                img_h: ih as i32,
                scroll_x: tab.scroll_x,
                scroll_y: tab.scroll_y,
                pad,
                zoom_millis: tab.zoom_millis,
            })
            .with_content_offset(ox as i32, oy as i32),
        )
    })
}

/// Applies a scrollbar step (`WM_HSCROLL` or `WM_VSCROLL`) to the active tab's canvas viewport.
///
/// # Arguments
/// * `editor_hwnd` - Owning top-level Editor window handle.
/// * `canvas_hwnd` - Scrollable studio canvas child window handle.
/// * `vertical` - `true` for `WM_VSCROLL`, `false` for `WM_HSCROLL`.
/// * `wparam` - Scrollbar action `WPARAM`.
///
/// # Returns
/// * `()` - Clamps scroll offset on the active tab, updates thumb position, and repaints the canvas.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// handle_canvas_scroll(editor_hwnd, canvas_hwnd, true, wparam);
/// ```
pub(super) fn handle_canvas_scroll(
    editor_hwnd: HWND,
    canvas_hwnd: HWND,
    vertical: bool,
    wparam: WPARAM,
) {
    let bar = if vertical { SB_VERT } else { SB_HORZ };
    let mut si = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        nMin: 0,
        nMax: 0,
        nPage: 0,
        nPos: 0,
        nTrackPos: 0,
    };
    // SAFETY: Querying current Win32 scrollbar state.
    unsafe { GetScrollInfo(canvas_hwnd, bar, &mut si) };

    let code = (wparam & 0xFFFF) as u32;
    let step = 32;
    let page = (si.nPage as i32).max(step);
    let new_pos = match code {
        c if c == SB_LINEUP as u32 || c == SB_LINELEFT as u32 => si.nPos - step,
        c if c == SB_LINEDOWN as u32 || c == SB_LINERIGHT as u32 => si.nPos + step,
        c if c == SB_PAGEUP as u32 || c == SB_PAGELEFT as u32 => si.nPos - page,
        c if c == SB_PAGEDOWN as u32 || c == SB_PAGERIGHT as u32 => si.nPos + page,
        c if c == SB_THUMBTRACK as u32 || c == SB_THUMBPOSITION as u32 => si.nTrackPos,
        _ => return,
    };

    let Some(vp) = current_canvas_viewport(editor_hwnd, canvas_hwnd) else {
        return;
    };
    let clamped = if vertical {
        new_pos.clamp(0, vp.max_scroll_y)
    } else {
        new_pos.clamp(0, vp.max_scroll_x)
    };
    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == editor_hwnd
            && let Some(tab) = ed.workspace.active_tab_mut()
        {
            if vertical {
                tab.scroll_y = clamped;
            } else {
                tab.scroll_x = clamped;
            }
        }
    });

    si.fMask = SIF_POS;
    si.nPos = clamped;
    // SAFETY: Applying updated scroll thumb position and repainting canvas.
    unsafe {
        SetScrollInfo(canvas_hwnd, bar, &si, 1);
        InvalidateRect(canvas_hwnd, ptr::null(), 0);
    }
}

/// Applies `Shift`-key aspect/angle constraints (squares, circles, and 45-degree lines/arrows).
///
/// # Arguments
/// * `tool` - Active annotation drawing tool.
/// * `start` - Drag start coordinate in image pixels.
/// * `end` - Raw drag end coordinate in image pixels.
/// * `shift` - `true` while the `Shift` key is held.
///
/// # Returns
/// * `Point2D` - Constrained drag end coordinate.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = constrain_draw_point(WinEditorTool::Rect, start, end, true);
/// ```
pub(super) fn constrain_draw_point(
    tool: WinEditorTool,
    start: Point2D,
    end: Point2D,
    shift: bool,
) -> Point2D {
    if !shift {
        return end;
    }
    let dx = end.x - start.x;
    let dy = end.y - start.y;
    match tool {
        WinEditorTool::Line | WinEditorTool::Arrow => {
            let step = std::f32::consts::FRAC_PI_4;
            let snapped = (dy.atan2(dx) / step).round() * step;
            let len = dx.hypot(dy);
            Point2D::new(start.x + snapped.cos() * len, start.y + snapped.sin() * len)
        }
        WinEditorTool::Rect
        | WinEditorTool::RoundedRect
        | WinEditorTool::Ellipse
        | WinEditorTool::MosaicRect
        | WinEditorTool::BlurRect
        | WinEditorTool::Spotlight
        | WinEditorTool::Mask
        | WinEditorTool::Crop => {
            let side = dx.abs().max(dy.abs());
            Point2D::new(
                start.x + if dx < 0.0 { -side } else { side },
                start.y + if dy < 0.0 { -side } else { side },
            )
        }
        _ => end,
    }
}
