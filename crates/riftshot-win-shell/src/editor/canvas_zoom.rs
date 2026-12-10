//! Editor canvas zoom commands and pointer panning for the Windows annotation canvas.

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use super::win32::EDITOR;
use super::win32_actions::set_editor_status;
use super::win32_layout::sync_canvas_scrollbars;
use crate::state::wtr_args;
use crate::ui::{CanvasProjection, CanvasViewport, scale_for_dpi};

/// How the editor canvas zoom should change.
#[derive(Debug, Clone, Copy)]
pub(super) enum CanvasZoomCommand {
    /// Multiply the current zoom by `factor`.
    Factor(f64),
    /// Shrink the image to fit inside the canvas, never above 100%.
    Fit,
    /// Reset zoom to 100%.
    Actual,
}

/// Changes the active tab's canvas zoom and keeps `anchor` on the same image pixel.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `command` - Zoom operation to apply.
/// * `anchor` - Canvas client point that stays fixed. `None` uses the client center.
///
/// # Returns
/// * `()` - Updates the active tab, scrollbars, and status text.
///
/// # Errors / Exceptions
/// * None. A missing editor or tab leaves the canvas unchanged.
///
/// # Examples
/// ```ignore
/// apply_canvas_zoom(hwnd, CanvasZoomCommand::Factor(1.25), None);
/// ```
pub(super) fn apply_canvas_zoom(
    editor_hwnd: HWND,
    command: CanvasZoomCommand,
    anchor: Option<(i32, i32)>,
) {
    let Some((canvas_hwnd, img_w, img_h, scroll_x, scroll_y, zoom, dpi)) = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        let (iw, ih, _, _) = tab.display_layout();
        Some((
            ed.canvas_hwnd,
            iw as i32,
            ih as i32,
            tab.scroll_x,
            tab.scroll_y,
            tab.zoom_millis,
            ed.dpi,
        ))
    }) else {
        return;
    };

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying the live canvas client size.
    unsafe { GetClientRect(canvas_hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);
    let pad = scale_for_dpi(28, dpi);
    let (anchor_x, anchor_y) = anchor.unwrap_or((cw / 2, ch / 2));
    let (new_sx, new_sy, new_zoom) = match command {
        CanvasZoomCommand::Factor(factor) => CanvasViewport::zoom_about(
            CanvasProjection {
                client_w: cw,
                client_h: ch,
                img_w,
                img_h,
                scroll_x,
                scroll_y,
                pad,
                zoom_millis: zoom,
            },
            factor,
            anchor_x,
            anchor_y,
        ),
        CanvasZoomCommand::Fit => (
            0,
            0,
            CanvasViewport::fit_zoom_millis(cw, ch, img_w, img_h, pad),
        ),
        CanvasZoomCommand::Actual => (scroll_x, scroll_y, 1000),
    };
    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == editor_hwnd
            && let Some(tab) = ed.workspace.active_tab_mut()
        {
            tab.scroll_x = new_sx;
            tab.scroll_y = new_sy;
            tab.zoom_millis = new_zoom;
        }
    });
    sync_canvas_scrollbars(editor_hwnd);
    set_editor_status(editor_hwnd, zoom_percent_status(new_zoom));
}

/// Formats the localized zoom percentage shown in the editor status bar.
///
/// # Arguments
/// * `zoom_millis` - Zoom in thousandths (`1000` = 100%).
///
/// # Returns
/// * `String` - Localized status text such as `Zoom 125%`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let status = zoom_percent_status(1250);
/// ```
fn zoom_percent_status(zoom_millis: i32) -> String {
    let percent = (f64::from(zoom_millis) / 10.0).round() as i32;
    wtr_args("editor.status.zoom", &[("percent", &percent.to_string())])
}

/// Starts a Space-drag or middle-drag pan on the canvas.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `canvas_hwnd` - Canvas child window that receives pointer capture.
/// * `x` - Client X where the pan starts.
/// * `y` - Client Y where the pan starts.
///
/// # Returns
/// * `()` - Captures the pointer and clears an in-progress stroke.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// begin_canvas_pan(editor_hwnd, canvas_hwnd, x, y);
/// ```
pub(super) fn begin_canvas_pan(editor_hwnd: HWND, canvas_hwnd: HWND, x: i32, y: i32) {
    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == editor_hwnd) {
            ed.canvas_panning = true;
            ed.pan_last_x = x;
            ed.pan_last_y = y;
            ed.stroke_points.clear();
            ed.dragging_selection = false;
        }
    });
    // SAFETY: Capturing the pointer for the duration of the pan.
    unsafe { SetCapture(canvas_hwnd) };
}

/// Scrolls the active canvas by the pointer delta while a pan is active.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `x` - Current client X.
/// * `y` - Current client Y.
///
/// # Returns
/// * `bool` - `true` when a pan consumed the move.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if drag_canvas_pan(editor_hwnd, x, y) { return 0; }
/// ```
pub(super) fn drag_canvas_pan(editor_hwnd: HWND, x: i32, y: i32) -> bool {
    let panning = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard
            .as_mut()
            .filter(|e| e.hwnd == editor_hwnd && e.canvas_panning)?;
        let dx = x - ed.pan_last_x;
        let dy = y - ed.pan_last_y;
        ed.pan_last_x = x;
        ed.pan_last_y = y;
        if let Some(tab) = ed.workspace.active_tab_mut() {
            tab.scroll_x -= dx;
            tab.scroll_y -= dy;
        }
        Some(())
    });
    if panning.is_some() {
        sync_canvas_scrollbars(editor_hwnd);
        true
    } else {
        false
    }
}

/// Ends a canvas pan and releases pointer capture.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `bool` - `true` when a pan was active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if end_canvas_pan(editor_hwnd) { return 0; }
/// ```
pub(super) fn end_canvas_pan(editor_hwnd: HWND) -> bool {
    let was_panning = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(ed) = guard.as_mut().filter(|e| e.hwnd == editor_hwnd) else {
            return false;
        };
        if !ed.canvas_panning {
            return false;
        }
        ed.canvas_panning = false;
        true
    });
    if was_panning {
        // SAFETY: Releasing the capture taken when the pan started.
        unsafe { ReleaseCapture() };
    }
    was_panning
}
