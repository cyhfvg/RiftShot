//! Scrollable dark-studio annotation canvas child window procedure, rubber-band preview, and system-font text burn-in.

use std::mem::size_of;
use std::ptr;

use riftshot_core::annotate::{DragPatch, Point2D};
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, CreatePen, DIB_RGB_COLORS, DeleteObject,
    EndPaint, GetStockObject, HALFTONE, HDC, InvalidateRect, LineTo, MoveToEx, NULL_BRUSH,
    PAINTSTRUCT, PS_DASH, PS_SOLID, Polyline, Rectangle, SRCCOPY, ScreenToClient, SelectObject,
    SetBkMode, SetStretchBltMode, StretchDIBits, TRANSPARENT,
};
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, GetScrollInfo, SB_HORZ, SB_LINEDOWN, SB_LINELEFT, SB_LINERIGHT,
    SB_LINEUP, SB_PAGEDOWN, SB_PAGELEFT, SB_PAGERIGHT, SB_PAGEUP, SB_THUMBPOSITION, SB_THUMBTRACK,
    SB_VERT, SCROLLINFO, SIF_ALL, SIF_POS, WM_ERASEBKGND, WM_HSCROLL, WM_KEYDOWN, WM_LBUTTONDOWN,
    WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_SYSKEYDOWN, WM_VSCROLL,
};

use super::WinEditorTool;
use super::canvas_zoom::{
    CanvasZoomCommand, apply_canvas_zoom, begin_canvas_pan, drag_canvas_pan, end_canvas_pan,
};
use super::win32::{EDITOR, font_family_index_for, font_size_index_for, show_error_box};
use super::win32_actions::{handle_editor_keydown, refresh_editor_canvas, set_editor_status};
use super::win32_geom::sync_canvas_scrollbars;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::OffscreenDib;
use crate::state::{wtr, wtr_args};
use crate::ui::gdi::{prompt_text_dialog, rasterize_text_gdi};
use crate::ui::{CanvasProjection, CanvasViewport, UiRect, rgb_to_colorref, scale_for_dpi};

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
fn current_canvas_viewport(editor_hwnd: HWND, canvas_hwnd: HWND) -> Option<CanvasViewport> {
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
        let (iw, ih) = tab.ctrl.image_dimensions();
        let pad = scale_for_dpi(28, ed.dpi);
        Some(CanvasViewport::compute_zoomed(CanvasProjection {
            client_w: cw,
            client_h: ch,
            img_w: iw as i32,
            img_h: ih as i32,
            scroll_x: tab.scroll_x,
            scroll_y: tab.scroll_y,
            pad,
            zoom_millis: tab.zoom_millis,
        }))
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
fn handle_canvas_scroll(editor_hwnd: HWND, canvas_hwnd: HWND, vertical: bool, wparam: WPARAM) {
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

/// Double-buffered Win32 window procedure for the scrollable studio annotation canvas child window.
///
/// # Arguments
/// * `hwnd` - Canvas child window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message result code.
///
/// # Safety
/// * Invoked by the Win32 window manager on the UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc_canvas.lpfnWndProc = Some(editor_canvas_wnd_proc);
/// ```
pub(super) unsafe extern "system" fn editor_canvas_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let Some(editor_hwnd) = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|ed| ed.canvas_hwnd == hwnd)
            .map(|ed| ed.hwnd)
    }) else {
        // SAFETY: Default handler before registration completes or after removal.
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    };
    let low_x = (lparam & 0xFFFF) as i16 as i32;
    let low_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_HSCROLL => {
            handle_canvas_scroll(editor_hwnd, hwnd, false, wparam);
            0
        }
        WM_VSCROLL => {
            handle_canvas_scroll(editor_hwnd, hwnd, true, wparam);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            // SAFETY: `GetKeyState` has no preconditions.
            let ctrl_down = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            if ctrl_down && delta != 0 {
                let mut pt = POINT { x: low_x, y: low_y };
                // SAFETY: `lparam` for `WM_MOUSEWHEEL` is in screen coordinates.
                unsafe { ScreenToClient(hwnd, &mut pt) };
                let steps = (f64::from(delta) / 120.0).clamp(-4.0, 4.0);
                apply_canvas_zoom(
                    editor_hwnd,
                    CanvasZoomCommand::Factor(1.12_f64.powf(steps)),
                    Some((pt.x, pt.y)),
                );
                return 0;
            }
            // SAFETY: `GetKeyState` has no preconditions.
            let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
            let step = -(i32::from(delta) / 120) * 60;
            if let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) {
                let (new_sx, new_sy) = if shift_down {
                    ((vp.scroll_x + step).clamp(0, vp.max_scroll_x), vp.scroll_y)
                } else {
                    (vp.scroll_x, (vp.scroll_y + step).clamp(0, vp.max_scroll_y))
                };
                EDITOR.with(|slot| {
                    if let Some(ed) = slot.borrow_mut().as_mut()
                        && ed.hwnd == editor_hwnd
                        && let Some(tab) = ed.workspace.active_tab_mut()
                    {
                        tab.scroll_x = new_sx;
                        tab.scroll_y = new_sy;
                    }
                });
                sync_canvas_scrollbars(editor_hwnd);
            }
            0
        }
        WM_MBUTTONDOWN => {
            // SAFETY: Focusing the canvas so later key shortcuts land here.
            unsafe { SetFocus(hwnd) };
            begin_canvas_pan(editor_hwnd, hwnd, low_x, low_y);
            0
        }
        WM_MBUTTONUP => {
            let _ = end_canvas_pan(editor_hwnd);
            0
        }
        WM_LBUTTONDOWN => {
            // SAFETY: `GetKeyState` has no preconditions.
            let space_down = unsafe { (GetKeyState(i32::from(VK_SPACE)) as u16 & 0x8000) != 0 };
            if space_down {
                begin_canvas_pan(editor_hwnd, hwnd, low_x, low_y);
                return 0;
            }
            // SAFETY: Focusing canvas for keyboard shortcut handling.
            unsafe { SetFocus(hwnd) };
            let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                return 0;
            };
            let (ix, iy) = vp.screen_to_image(low_x, low_y);
            let pt = Point2D::new(ix, iy);

            enum DownAction {
                None,
                CaptureDrag,
                SelectStatus {
                    status: String,
                    toolbar_dirty: bool,
                },
                PromptText {
                    font_family: Option<String>,
                    font_size: f32,
                    color: RgbaColor,
                    dpi: u32,
                },
            }

            let action = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ed) = guard.as_mut().filter(|e| e.hwnd == editor_hwnd) else {
                    return DownAction::None;
                };
                let tool = ed.workspace.tool();
                let Some(tab) = ed.workspace.active_tab_mut() else {
                    return DownAction::None;
                };
                let (iw, ih) = tab.ctrl.image_dimensions();
                let clamped_pt = Point2D::new(
                    ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                    iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                );
                let near_image =
                    ix >= -12.0 && ix <= iw as f32 + 12.0 && iy >= -12.0 && iy <= ih as f32 + 12.0;
                match tool {
                    WinEditorTool::Select => {
                        // SAFETY: `GetKeyState` has no preconditions.
                        let shift = unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0;
                        let hit = super::selection::select_extending(&mut tab.ctrl, ix, iy, shift);
                        let sel_text_style = tab.ctrl.selected_text_style();
                        let selected_count = tab.ctrl.selected_count();
                        ed.dragging_selection = hit.is_some();
                        ed.last_select_pt = pt;
                        if let Some(id) = hit {
                            tab.ctrl.begin_move_gesture();
                            tab.ctrl.session.begin_drag_preview(id);
                        }
                        let mut toolbar_dirty = false;
                        if let Some((_, fam, sz, col)) = sel_text_style {
                            ed.font_family_idx = font_family_index_for(fam.as_deref());
                            ed.font_size_idx = font_size_index_for(sz);
                            ed.workspace.set_font_family(fam);
                            ed.workspace.set_font_size(sz);
                            ed.workspace.set_color(col);
                            toolbar_dirty = true;
                        }
                        if let Some(id) = hit {
                            let status_key = if selected_count > 1 {
                                "editor.status.selected_multi"
                            } else {
                                "editor.status.selected"
                            };
                            DownAction::SelectStatus {
                                status: wtr_args(
                                    status_key,
                                    &[
                                        ("id", &id.to_string()),
                                        ("count", &selected_count.to_string()),
                                    ],
                                ),
                                toolbar_dirty,
                            }
                        } else {
                            DownAction::SelectStatus {
                                status: wtr("editor.status.none_selected").to_string(),
                                toolbar_dirty,
                            }
                        }
                    }
                    WinEditorTool::Text => {
                        if !near_image {
                            return DownAction::None;
                        }
                        DownAction::PromptText {
                            font_family: ed.workspace.font_family().map(str::to_string),
                            font_size: ed.workspace.font_size(),
                            color: ed.workspace.color(),
                            dpi: ed.dpi,
                        }
                    }
                    _ => {
                        if !near_image {
                            return DownAction::None;
                        }
                        ed.stroke_points.clear();
                        ed.stroke_points.push(clamped_pt);
                        DownAction::CaptureDrag
                    }
                }
            });

            match action {
                DownAction::CaptureDrag => {
                    // SAFETY: Capturing pointer during annotation stroke drag.
                    unsafe {
                        SetCapture(hwnd);
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                }
                DownAction::SelectStatus {
                    status,
                    toolbar_dirty,
                } => {
                    let dragging = EDITOR.with(|slot| {
                        slot.borrow()
                            .as_ref()
                            .filter(|e| e.hwnd == editor_hwnd)
                            .is_some_and(|ed| ed.dragging_selection)
                    });
                    if dragging {
                        // SAFETY: Capturing pointer while dragging selected annotation.
                        unsafe { SetCapture(hwnd) };
                    }
                    if toolbar_dirty {
                        // SAFETY: Repainting synced font family/size/color controls on toolbar.
                        unsafe { InvalidateRect(editor_hwnd, ptr::null(), 0) };
                    }
                    set_editor_status(editor_hwnd, status);
                }
                DownAction::PromptText {
                    font_family,
                    font_size,
                    color,
                    dpi,
                } => {
                    // SAFETY: `editor_hwnd` is the live parent editor window; no `RefCell` borrow held.
                    if let Some(entered) = unsafe { prompt_text_dialog(editor_hwnd, dpi) } {
                        let bmp =
                            rasterize_text_gdi(&entered, font_family.as_deref(), font_size, color);
                        let commit_res = EDITOR.with(|slot| {
                            let mut guard = slot.borrow_mut();
                            let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
                            let tab = ed.workspace.active_tab_mut()?;
                            let (iw, ih) = tab.ctrl.image_dimensions();
                            let anchor = Point2D::new(
                                ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                                iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                            );
                            let res = tab.ctrl.commit_stroke(&[anchor], Some(entered), bmp);
                            let next_step = tab.ctrl.next_step_number();
                            Some((res, next_step))
                        });
                        if let Some((res, next_step)) = commit_res {
                            match res {
                                Ok(Some(id)) => refresh_editor_canvas(
                                    editor_hwnd,
                                    Some(wtr_args(
                                        "editor.status.added",
                                        &[
                                            ("id", &id.to_string()),
                                            ("next", &next_step.to_string()),
                                        ],
                                    )),
                                ),
                                Ok(None) => {}
                                Err(err) => {
                                    // SAFETY: `editor_hwnd` is live.
                                    unsafe { show_error_box(editor_hwnd, &err.to_string()) };
                                }
                            }
                        }
                    }
                }
                DownAction::None => {}
            }
            0
        }
        WM_MOUSEMOVE => {
            if drag_canvas_pan(editor_hwnd, low_x, low_y) {
                return 0;
            }
            let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                return 0;
            };
            let (ix, iy) = vp.screen_to_image(low_x, low_y);
            let pt = Point2D::new(ix, iy);

            enum DragPaint {
                None,
                Rubber,
                Full,
                Dirty { x: i32, y: i32, w: u32, h: u32 },
            }

            let paint = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ed) = guard.as_mut().filter(|e| e.hwnd == editor_hwnd) else {
                    return DragPaint::None;
                };
                let active_tool = ed.workspace.tool();
                if ed.dragging_selection {
                    let dx = pt.x - ed.last_select_pt.x;
                    let dy = pt.y - ed.last_select_pt.y;
                    ed.last_select_pt = pt;
                    let Some(tab) = ed.workspace.active_tab_mut() else {
                        return DragPaint::None;
                    };
                    if !tab.ctrl.move_selected(dx, dy).unwrap_or(false) {
                        return DragPaint::None;
                    }
                    if tab.ctrl.selected_count() > 1 {
                        return DragPaint::Full;
                    }
                    let (iw, ih) = tab.ctrl.image_dimensions();
                    let Some(patch) = tab.ctrl.session.patch_drag_preview() else {
                        return DragPaint::Full;
                    };
                    let need = (iw as usize).saturating_mul(ih as usize).saturating_mul(4);
                    if patch.width == 0 || patch.height == 0 {
                        return DragPaint::None;
                    }
                    if ed.rendered_bgra.len() != need
                        || !patch_rendered_bgra(
                            std::sync::Arc::make_mut(&mut ed.rendered_bgra).as_mut_slice(),
                            iw,
                            &patch,
                        )
                    {
                        return DragPaint::Full;
                    }
                    return DragPaint::Dirty {
                        x: patch.x,
                        y: patch.y,
                        w: patch.width,
                        h: patch.height,
                    };
                }
                if ed.stroke_points.is_empty() {
                    return DragPaint::None;
                }
                let Some((iw, ih)) = ed.workspace.active_tab().map(|t| t.ctrl.image_dimensions())
                else {
                    return DragPaint::None;
                };
                let clamped_pt = Point2D::new(
                    ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                    iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                );
                if active_tool.is_freehand() {
                    let should_push = ed.stroke_points.last().is_none_or(|prev| {
                        let dx = clamped_pt.x - prev.x;
                        let dy = clamped_pt.y - prev.y;
                        dx * dx + dy * dy >= 4.0
                    });
                    if should_push {
                        ed.stroke_points.push(clamped_pt);
                    }
                } else if ed.stroke_points.len() >= 2 {
                    ed.stroke_points[1] = clamped_pt;
                } else {
                    ed.stroke_points.push(clamped_pt);
                }
                DragPaint::Rubber
            });

            match paint {
                DragPaint::Full => refresh_editor_canvas(editor_hwnd, None),
                DragPaint::Rubber => {
                    // SAFETY: Repaint live dashed rubber-band preview.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                DragPaint::Dirty { x, y, w, h } => {
                    let (x0, y0) = vp.image_to_screen(x as f32, y as f32);
                    let (x1, y1) = vp.image_to_screen((x + w as i32) as f32, (y + h as i32) as f32);
                    let rect = RECT {
                        left: x0.saturating_sub(14),
                        top: y0.saturating_sub(14),
                        right: x1.saturating_add(14),
                        bottom: y1.saturating_add(14),
                    };
                    // SAFETY: Repaint only the annotation pixels that moved.
                    unsafe { InvalidateRect(hwnd, &rect, 0) };
                }
                DragPaint::None => {}
            }
            0
        }
        WM_LBUTTONUP => {
            if end_canvas_pan(editor_hwnd) {
                return 0;
            }
            // SAFETY: Releasing pointer capture taken on `WM_LBUTTONDOWN`.
            unsafe { ReleaseCapture() };

            let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                return 0;
            };
            let (ix, iy) = vp.screen_to_image(low_x, low_y);

            let commit = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
                if ed.dragging_selection {
                    ed.dragging_selection = false;
                    if let Some(tab) = ed.workspace.active_tab_mut() {
                        tab.ctrl.end_move_gesture();
                        tab.ctrl.session.end_drag_preview();
                    }
                    return None;
                }
                if ed.stroke_points.is_empty() {
                    return None;
                }
                let active_tool = ed.workspace.tool();
                let mut pts = std::mem::take(&mut ed.stroke_points);
                let tab = ed.workspace.active_tab_mut()?;
                let (iw, ih) = tab.ctrl.image_dimensions();
                let clamped_end = Point2D::new(
                    ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                    iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                );
                if active_tool.is_freehand() {
                    pts.push(clamped_end);
                } else if pts.len() >= 2 {
                    pts[1] = clamped_end;
                } else {
                    pts.push(clamped_end);
                }
                let res = tab.ctrl.commit_stroke(&pts, None, None);
                let next_step = tab.ctrl.next_step_number();
                Some((res, next_step, active_tool == WinEditorTool::Crop))
            });

            match commit {
                Some((Ok(Some(id)), next_step, _)) => {
                    refresh_editor_canvas(
                        editor_hwnd,
                        Some(wtr_args(
                            "editor.status.added",
                            &[("id", &id.to_string()), ("next", &next_step.to_string())],
                        )),
                    );
                }
                Some((Ok(None), _, true)) => {
                    super::win32::update_editor_window_title(editor_hwnd);
                    sync_canvas_scrollbars(editor_hwnd);
                    refresh_editor_canvas(editor_hwnd, None);
                }
                Some((Ok(None), _, false)) => {
                    // SAFETY: Clear any ephemeral preview strokes.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some((Err(err), _, _)) => {
                    // SAFETY: `editor_hwnd` is live.
                    unsafe { show_error_box(editor_hwnd, &err.to_string()) };
                }
                None => {}
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let _ = handle_editor_keydown(editor_hwnd, wparam);
            0
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint` below.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };

            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying live canvas bounds.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            let paint_data = EDITOR.with(|slot| {
                let guard = slot.borrow();
                let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
                let tab = ed.workspace.active_tab()?;
                let (iw, ih) = tab.ctrl.image_dimensions();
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
                });
                Some((
                    iw as i32,
                    ih as i32,
                    ed.dpi,
                    std::sync::Arc::clone(&ed.rendered_bgra),
                    ed.stroke_points.clone(),
                    ed.workspace.tool(),
                    vp,
                    super::selection::selected_ids(&tab.ctrl),
                ))
            });

            // SAFETY: Double-buffered `#f5f5f7` Parchment canvas with THE single signature `DESIGN.md` product drop-shadow.
            if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
                {
                    let mut surf = dib.surface();
                    surf.clear(DesignTokens::CANVAS_PARCHMENT);
                    if let Some((_, _, dpi, _, _, _, ref vp, _)) = paint_data {
                        surf.draw_product_shadow(
                            UiRect::new(vp.origin_x, vp.origin_y, vp.draw_w, vp.draw_h),
                            0.0,
                            dpi,
                        );
                    }
                }

                let mem_dc = dib.hdc();
                // SAFETY: Drawing composited image & live rubber-band preview onto `mem_dc`.
                unsafe {
                    if let Some((iw, ih, _dpi, bgra, preview_pts, active_tool, vp, selected_ids)) =
                        paint_data
                    {
                        let mut bmi: BITMAPINFO = std::mem::zeroed();
                        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                        bmi.bmiHeader.biWidth = iw;
                        bmi.bmiHeader.biHeight = -ih;
                        bmi.bmiHeader.biPlanes = 1;
                        bmi.bmiHeader.biBitCount = 32;
                        bmi.bmiHeader.biCompression = BI_RGB;

                        SetStretchBltMode(mem_dc, HALFTONE);
                        StretchDIBits(
                            mem_dc,
                            vp.origin_x,
                            vp.origin_y,
                            vp.draw_w,
                            vp.draw_h,
                            0,
                            0,
                            iw,
                            ih,
                            bgra.as_ptr().cast(),
                            &bmi,
                            DIB_RGB_COLORS,
                            SRCCOPY,
                        );

                        if preview_pts.len() >= 2
                            && let (Some(&first), Some(&last)) =
                                (preview_pts.first(), preview_pts.last())
                        {
                            let pen = CreatePen(PS_DASH, 1, rgb_to_colorref(DesignTokens::PRIMARY));
                            let old_pen = SelectObject(mem_dc, pen);
                            let old_brush = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
                            SetBkMode(mem_dc, TRANSPARENT as i32);

                            match active_tool {
                                WinEditorTool::Highlighter
                                | WinEditorTool::Pen
                                | WinEditorTool::Eraser
                                | WinEditorTool::MosaicBrush
                                | WinEditorTool::BlurBrush => {
                                    let win_pts: Vec<POINT> = preview_pts
                                        .iter()
                                        .map(|p| {
                                            let (sx, sy) = vp.image_to_screen(p.x, p.y);
                                            POINT { x: sx, y: sy }
                                        })
                                        .collect();
                                    Polyline(mem_dc, win_pts.as_ptr(), win_pts.len() as i32);
                                }
                                WinEditorTool::Line | WinEditorTool::Arrow => {
                                    let (x0, y0) = vp.image_to_screen(first.x, first.y);
                                    let (x1, y1) = vp.image_to_screen(last.x, last.y);
                                    MoveToEx(mem_dc, x0, y0, ptr::null_mut());
                                    LineTo(mem_dc, x1, y1);
                                }
                                _ => {
                                    let (x0, y0) = vp.image_to_screen(first.x, first.y);
                                    let (x1, y1) = vp.image_to_screen(last.x, last.y);
                                    Rectangle(
                                        mem_dc,
                                        x0.min(x1),
                                        y0.min(y1),
                                        x0.max(x1),
                                        y0.max(y1),
                                    );
                                }
                            }

                            SelectObject(mem_dc, old_pen);
                            SelectObject(mem_dc, old_brush);
                            if !pen.is_null() {
                                DeleteObject(pen);
                            }
                        }
                        let tab_bounds_cache: Vec<(i32, i32, i32, i32)> = EDITOR.with(|slot| {
                            let guard = slot.borrow();
                            let Some(ed) = guard.as_ref().filter(|e| e.hwnd == editor_hwnd) else {
                                return Vec::new();
                            };
                            let Some(tab) = ed.workspace.active_tab() else {
                                return Vec::new();
                            };
                            selected_ids
                                .iter()
                                .filter_map(|id| tab.ctrl.session.annotation_bounds(*id))
                                .collect()
                        });
                        draw_selection_highlight(mem_dc, &vp, &selected_ids, &tab_bounds_cache);
                    }
                    dib.present(hdc);
                }
            }

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        _ => {
            // SAFETY: Default Win32 message forwarding.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Draws a dashed `DESIGN.md` primary-blue highlight rectangle around each selected annotation.
///
/// The primary selection gets a solid outline so it reads as the anchor; shift-click
/// extras get a thinner dashed outline. Bounds are padded image-space rectangles
/// mapped through the zoomed viewport.
///
/// # Arguments
/// * `mem_dc` - Memory device context the composited image was drawn into.
/// * `vp` - Active zoomed viewport mapping image pixels to client pixels.
/// * `selected_ids` - Ordered selected annotation ids (`[0]` is the anchor).
/// * `bounds` - Padded `(x, y, w, h)` bounds per selected id, aligned with `selected_ids`.
///
/// # Returns
/// * `()` - Outlines painted onto `mem_dc`.
///
/// # Errors / Exceptions
/// * None. GDI failures are ignored.
///
/// # Examples
/// ```ignore
/// draw_selection_highlight(mem_dc, &vp, &ids, &bounds);
/// ```
fn draw_selection_highlight(
    mem_dc: HDC,
    vp: &CanvasViewport,
    selected_ids: &[u64],
    bounds: &[(i32, i32, i32, i32)],
) {
    if selected_ids.is_empty() || bounds.len() < selected_ids.len() {
        return;
    }
    // SAFETY: GDI pen/brush selection paired with `SelectObject` restore below.
    unsafe {
        for (idx, &(bx, by, bw, bh)) in bounds.iter().take(selected_ids.len()).enumerate() {
            if bw <= 0 || bh <= 0 {
                continue;
            }
            let (x0, y0) = vp.image_to_screen(bx as f32, by as f32);
            let (x1, y1) = vp.image_to_screen((bx + bw) as f32, (by + bh) as f32);
            let left = x0.min(x1);
            let top = y0.min(y1);
            let right = x0.max(x1);
            let bottom = y0.max(y1);
            let is_anchor = idx == 0;
            let style = if is_anchor { PS_SOLID } else { PS_DASH };
            let width = if is_anchor { 2 } else { 1 };
            let pen = CreatePen(style, width, rgb_to_colorref(DesignTokens::PRIMARY));
            let old_pen = SelectObject(mem_dc, pen);
            let old_brush = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
            SetBkMode(mem_dc, TRANSPARENT as i32);
            Rectangle(mem_dc, left, top, right, bottom);
            SelectObject(mem_dc, old_pen);
            SelectObject(mem_dc, old_brush);
            if !pen.is_null() {
                DeleteObject(pen);
            }
        }
    }
}

/// Copies one RGBA drag patch into a tightly packed top-down BGRA buffer.
///
/// # Arguments
/// * `bgra` - Full-image BGRA8 pixels, `img_w * height * 4` bytes.
/// * `img_w` - Image width in pixels.
/// * `patch` - Dirty rectangle produced by [`DragPatch`].
///
/// # Returns
/// * `bool` - `true` when every patched row fit in `bgra`.
///
/// # Errors / Exceptions
/// * None. A short buffer or negative origin returns `false` without writing past `bgra`.
///
/// # Examples
/// ```ignore
/// patch_rendered_bgra(&mut rendered, width, &patch);
/// ```
fn patch_rendered_bgra(bgra: &mut [u8], img_w: u32, patch: &DragPatch) -> bool {
    if patch.width == 0 || patch.height == 0 {
        return true;
    }
    if patch.x < 0 || patch.y < 0 {
        return false;
    }
    let row_bytes = patch.width as usize * 4;
    let stride = img_w as usize * 4;
    if patch.rgba.len() < row_bytes * patch.height as usize {
        return false;
    }
    for row in 0..patch.height as usize {
        let dst = (patch.y as usize + row) * stride + patch.x as usize * 4;
        let end = dst + row_bytes;
        if end > bgra.len() {
            return false;
        }
        let src = row * row_bytes;
        for col in 0..patch.width as usize {
            let s = src + col * 4;
            let d = dst + col * 4;
            bgra[d] = patch.rgba[s + 2];
            bgra[d + 1] = patch.rgba[s + 1];
            bgra[d + 2] = patch.rgba[s];
            bgra[d + 3] = patch.rgba[s + 3];
        }
    }
    true
}
