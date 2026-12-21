//! Scrollable dark-studio annotation canvas child window procedure, rubber-band preview, and system-font text burn-in.

use std::ptr;

use riftshot_core::annotate::{LineStyle, Point2D};
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, EndPaint, HDC, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_SHIFT, VK_SPACE,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, WM_CAPTURECHANGED, WM_CTLCOLOREDIT, WM_ERASEBKGND, WM_HSCROLL,
    WM_KEYDOWN, WM_KILLFOCUS, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN,
    WM_MBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SETCURSOR, WM_SYSKEYDOWN, WM_VSCROLL,
};

use super::WinEditorTool;
use super::canvas_zoom::{
    CanvasZoomCommand, apply_canvas_zoom, begin_canvas_pan, drag_canvas_pan, end_canvas_pan,
};
use super::inline_text;
use super::win32::{EDITOR, font_family_index_for, font_size_index_for, show_error_box};
use super::win32_actions::{handle_editor_keydown, refresh_editor_canvas, set_editor_status};
use super::win32_canvas_paint::{
    CanvasPaintSnapshot, eraser_circle_dirty_rect, paint_editor_canvas, patch_rendered_bgra,
    union_win_rects,
};
use super::win32_canvas_scroll::{
    constrain_draw_point, current_canvas_viewport, handle_canvas_scroll,
};
use super::win32_geom::{scroll_chrome_wheel, stroke_index_for};
use super::win32_layout::{invalidate_editor_top_bar, sync_canvas_scrollbars};
use crate::modern_ui::win32::{WM_MOUSELEAVE_MSG, track_mouse_leave};
use crate::state::{wtr, wtr_args};
use crate::ui::{CanvasProjection, CanvasViewport, scale_for_dpi};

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
        WM_KILLFOCUS => {
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut()
                    && ed.canvas_hwnd == hwnd
                {
                    ed.canvas_panning = false;
                }
            });
            0
        }
        WM_CAPTURECHANGED => {
            let mut needs_repaint = false;
            let lost_resize = EDITOR.with(|slot| {
                let ed = slot.borrow_mut();
                let ed = ed.as_ref().filter(|ed| ed.canvas_hwnd == hwnd)?;
                ed.resizing_handle
            });
            if let Some(handle) = lost_resize {
                let _ = super::win32_style_menu::rerasterize_selected_text_after_resize(
                    editor_hwnd,
                    handle,
                );
            }
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut()
                    && ed.canvas_hwnd == hwnd
                    && (ed.dragging_selection
                        || ed.resizing_handle.is_some()
                        || !ed.stroke_points.is_empty()
                        || ed.canvas_panning)
                {
                    let was_moving = ed.dragging_selection || ed.resizing_handle.is_some();
                    ed.dragging_selection = false;
                    ed.resizing_handle = None;
                    ed.stroke_points.clear();
                    ed.canvas_panning = false;
                    if let Some(tab) = ed.workspace.active_tab_mut() {
                        if was_moving {
                            tab.ctrl.end_move_gesture();
                        }
                        tab.ctrl.session.end_drag_preview();
                    }
                    needs_repaint = true;
                }
            });
            if needs_repaint {
                // SAFETY: Repainting canvas after unexpected capture loss.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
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
            let mut screen_pt = POINT { x: low_x, y: low_y };
            // SAFETY: `WM_MOUSEWHEEL` `lparam` is in screen coordinates.
            unsafe { ScreenToClient(editor_hwnd, &mut screen_pt) };
            if scroll_chrome_wheel(editor_hwnd, screen_pt.x, screen_pt.y, delta) {
                return 0;
            }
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
        WM_CTLCOLOREDIT => {
            if inline_text::is_active() {
                return inline_text::on_ctl_coloredit(wparam as HDC);
            }
            // SAFETY: Default Win32 handling for controls that are not the inline editor.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_LBUTTONDBLCLK => {
            if inline_text::is_active() {
                return 0;
            }
            let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                return 0;
            };
            let resizing = EDITOR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .filter(|e| e.hwnd == editor_hwnd)
                    .is_some_and(|ed| ed.resizing_handle.is_some())
            });
            if resizing {
                return 0;
            }
            let hit_text = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ed) = guard.as_mut().filter(|e| e.hwnd == editor_hwnd) else {
                    return false;
                };
                ed.stroke_points.clear();
                ed.dragging_selection = false;
                let (ix, iy) = vp.screen_to_image(low_x, low_y);
                let scale = (vp.zoom_millis as f32 / 1000.0).max(0.01);
                super::win32_canvas_chrome::select_text_for_reedit(ed, ix, iy, scale)
            });
            if hit_text {
                refresh_editor_canvas(editor_hwnd, None);
                if super::win32_canvas_chrome::edit_selected_text_annotation(editor_hwnd, hwnd, &vp)
                {
                    return 0;
                }
            }
            0
        }
        WM_LBUTTONDOWN => {
            if inline_text::is_active() {
                inline_text::finish(true);
                return 0;
            }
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
                StartInlineText {
                    anchor: Point2D,
                    tail_anchor: Option<Point2D>,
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
                if tool != WinEditorTool::Select {
                    let scale = (vp.zoom_millis as f32 / 1000.0).max(0.01);
                    if super::win32_canvas_chrome::try_begin_selected_handle_resize(
                        ed, ix, iy, scale, pt,
                    ) {
                        return DownAction::SelectStatus {
                            status: wtr("editor.status.selected").to_string(),
                            toolbar_dirty: false,
                        };
                    }
                }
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
                        let scale = (vp.zoom_millis as f32 / 1000.0).max(0.01);
                        let existing_handle = if !shift && tab.ctrl.selected_count() == 1 {
                            tab.ctrl.selected_id().and_then(|id| {
                                tab.ctrl
                                    .session
                                    .hit_test_handle(id, ix, iy, scale)
                                    .map(|h| (id, h))
                            })
                        } else {
                            None
                        };
                        let (hit, handle) = if let Some((id, h)) = existing_handle {
                            (Some(id), Some(h))
                        } else {
                            let outline_tol =
                                super::win32_canvas_chrome::outline_hit_tolerance(scale);
                            let h_id = super::selection::select_extending(
                                &mut tab.ctrl,
                                ix,
                                iy,
                                shift,
                                outline_tol,
                            );
                            let h = if tab.ctrl.selected_count() == 1 {
                                h_id.and_then(|id| {
                                    tab.ctrl.session.hit_test_handle(id, ix, iy, scale)
                                })
                            } else {
                                None
                            };
                            (h_id, h)
                        };
                        ed.resizing_handle = handle;
                        ed.last_resize_pt = pt;
                        let sel_text_style = tab.ctrl.selected_text_style();
                        let sel_shape_style = tab.ctrl.selected_shape_style();
                        let selected_count = tab.ctrl.selected_count();
                        ed.dragging_selection = hit.is_some() && handle.is_none();
                        ed.last_select_pt = pt;
                        if let Some(id) = hit {
                            tab.ctrl.begin_move_gesture();
                            if ed.dragging_selection {
                                tab.ctrl.session.begin_drag_preview(id);
                            }
                        }
                        let mut toolbar_dirty = false;
                        if let Some((_, fam, sz, col)) = sel_text_style {
                            ed.font_family_idx = font_family_index_for(fam.as_deref());
                            ed.font_size_idx = font_size_index_for(sz);
                            ed.workspace.set_font_family(fam);
                            ed.workspace.set_font_size(sz);
                            ed.workspace.set_color(col);
                            super::selection::sync_selected_callout_style(&mut ed.workspace);
                            toolbar_dirty = true;
                        }
                        if let Some((col, width, dash)) = sel_shape_style {
                            ed.stroke_idx = stroke_index_for(width);
                            ed.workspace.set_color(col);
                            ed.workspace.set_stroke_width(width);
                            if let Some(style) = dash {
                                ed.line_style_idx = usize::from(style == LineStyle::Dashed);
                                ed.workspace.set_line_style(style);
                            }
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
                            if !shift && near_image {
                                ed.stroke_points.clear();
                                ed.stroke_points.push(clamped_pt);
                            }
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
                        let scale = (vp.zoom_millis as f32 / 1000.0).max(0.01);
                        if super::win32_canvas_chrome::select_existing_text_or_callout(
                            &mut tab.ctrl,
                            ix,
                            iy,
                            scale,
                        ) {
                            if let Some((_, fam, sz, col)) = tab.ctrl.selected_text_style() {
                                ed.font_family_idx = font_family_index_for(fam.as_deref());
                                ed.font_size_idx = font_size_index_for(sz);
                                ed.workspace.set_font_family(fam);
                                ed.workspace.set_font_size(sz);
                                ed.workspace.set_color(col);
                            }
                            super::selection::sync_selected_callout_style(&mut ed.workspace);
                            return DownAction::SelectStatus {
                                status: wtr("editor.status.selected").to_string(),
                                toolbar_dirty: true,
                            };
                        }
                        DownAction::StartInlineText {
                            anchor: clamped_pt,
                            tail_anchor: None,
                            font_family: ed.workspace.font_family().map(str::to_string),
                            font_size: ed.workspace.font_size(),
                            color: ed.workspace.color(),
                            dpi: ed.dpi,
                        }
                    }
                    WinEditorTool::Callout => {
                        if !near_image {
                            return DownAction::None;
                        }
                        let scale = (vp.zoom_millis as f32 / 1000.0).max(0.01);
                        if super::win32_canvas_chrome::select_existing_text_or_callout(
                            &mut tab.ctrl,
                            ix,
                            iy,
                            scale,
                        ) {
                            if let Some((_, fam, sz, col)) = tab.ctrl.selected_text_style() {
                                ed.font_family_idx = font_family_index_for(fam.as_deref());
                                ed.font_size_idx = font_size_index_for(sz);
                                ed.workspace.set_font_family(fam);
                                ed.workspace.set_font_size(sz);
                                ed.workspace.set_color(col);
                            }
                            super::selection::sync_selected_callout_style(&mut ed.workspace);
                            return DownAction::SelectStatus {
                                status: wtr("editor.status.selected").to_string(),
                                toolbar_dirty: true,
                            };
                        }
                        ed.stroke_points.clear();
                        ed.stroke_points.push(clamped_pt);
                        DownAction::CaptureDrag
                    }
                    _ => {
                        if !near_image {
                            return DownAction::None;
                        }
                        if tool == WinEditorTool::Eraser {
                            ed.hover_image_pt = Some(clamped_pt);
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
                            .is_some_and(|ed| {
                                ed.dragging_selection
                                    || ed.resizing_handle.is_some()
                                    || !ed.stroke_points.is_empty()
                            })
                    });
                    if dragging {
                        // SAFETY: Capturing pointer while dragging selected annotation.
                        unsafe { SetCapture(hwnd) };
                    }
                    // SAFETY: Repainting selection indicator on canvas and optional synced toolbar controls.
                    unsafe {
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                    if toolbar_dirty {
                        invalidate_editor_top_bar(editor_hwnd);
                    }
                    set_editor_status(editor_hwnd, status);
                }
                DownAction::StartInlineText {
                    anchor,
                    tail_anchor,
                    font_family,
                    font_size,
                    color,
                    dpi,
                } => {
                    if !inline_text::start(
                        hwnd,
                        &vp,
                        inline_text::InlineTextSpec {
                            anchor,
                            tail_anchor,
                            font_family,
                            font_size,
                            color,
                            dpi,
                            editing_id: None,
                            initial_text: None,
                            min_width: 0.0,
                            min_height: 0.0,
                        },
                    ) {
                        tracing::warn!("unable to mount the inline text editor overlay");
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
                DirtyRect(RECT),
                Dirty { x: i32, y: i32, w: u32, h: u32 },
            }

            let mut need_track_leave = false;
            let paint = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ed) = guard.as_mut().filter(|e| e.hwnd == editor_hwnd) else {
                    return DragPaint::None;
                };
                if !ed.tracking_canvas_leave {
                    ed.tracking_canvas_leave = true;
                    need_track_leave = true;
                }
                let active_tool = ed.workspace.tool();
                let stroke_width = ed.workspace.stroke_width();
                if let Some(handle) = ed.resizing_handle {
                    let dx = pt.x - ed.last_resize_pt.x;
                    let dy = pt.y - ed.last_resize_pt.y;
                    ed.last_resize_pt = pt;
                    let Some(tab) = ed.workspace.active_tab_mut() else {
                        return DragPaint::None;
                    };
                    if !tab.ctrl.resize_selected(handle, dx, dy).unwrap_or(false) {
                        return DragPaint::None;
                    }
                    return DragPaint::Full;
                }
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
                    if tab.ctrl.selected_count() > 1 || tab.beautify.enabled {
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
                let Some((iw, ih)) = ed.workspace.active_tab().map(|t| t.ctrl.image_dimensions())
                else {
                    return DragPaint::None;
                };
                let near_image =
                    ix >= -12.0 && ix <= iw as f32 + 12.0 && iy >= -12.0 && iy <= ih as f32 + 12.0;
                let hover_next = if active_tool == WinEditorTool::Eraser && near_image {
                    Some(pt)
                } else {
                    None
                };
                let prev_hover = ed.hover_image_pt;
                ed.hover_image_pt = hover_next;
                let scale = (vp.zoom_millis as f32 / 1000.0).max(0.01);
                let hover_changed =
                    super::win32_canvas_chrome::refresh_select_hover(ed, ix, iy, scale);

                if ed.stroke_points.is_empty() {
                    if hover_changed {
                        return DragPaint::Full;
                    }
                    return match (prev_hover, hover_next) {
                        (Some(a), Some(b)) => DragPaint::DirtyRect(union_win_rects(
                            eraser_circle_dirty_rect(&vp, a, stroke_width),
                            eraser_circle_dirty_rect(&vp, b, stroke_width),
                        )),
                        (Some(a), None) => {
                            DragPaint::DirtyRect(eraser_circle_dirty_rect(&vp, a, stroke_width))
                        }
                        (None, Some(b)) => {
                            DragPaint::DirtyRect(eraser_circle_dirty_rect(&vp, b, stroke_width))
                        }
                        (None, None) => DragPaint::None,
                    };
                }
                let clamped_pt = Point2D::new(
                    ix.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                    iy.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
                );
                if active_tool == WinEditorTool::Eraser {
                    ed.hover_image_pt = Some(clamped_pt);
                }
                // SAFETY: `GetKeyState` has no preconditions.
                let shift_down = unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0;
                let constrained = if !active_tool.is_freehand() && !ed.stroke_points.is_empty() {
                    constrain_draw_point(active_tool, ed.stroke_points[0], clamped_pt, shift_down)
                } else {
                    clamped_pt
                };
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
                    ed.stroke_points[1] = constrained;
                } else {
                    ed.stroke_points.push(constrained);
                }
                DragPaint::Rubber
            });

            if need_track_leave {
                // SAFETY: Arming `WM_MOUSELEAVE` notification on the live canvas child window.
                unsafe { track_mouse_leave(hwnd) };
            }

            match paint {
                DragPaint::Full => refresh_editor_canvas(editor_hwnd, None),
                DragPaint::Rubber => {
                    // SAFETY: Repaint live dashed rubber-band or Eraser brush preview.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                DragPaint::DirtyRect(rect) => {
                    // SAFETY: Repaint only the union of previous and new feathered Eraser circle bounds.
                    unsafe { InvalidateRect(hwnd, &rect, 0) };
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
        WM_MOUSELEAVE_MSG => {
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == editor_hwnd) {
                    ed.tracking_canvas_leave = false;
                    ed.hover_handle = None;
                    ed.hover_outline = false;
                    ed.hover_preview_outline = None;
                    ed.hover_image_pt = None;
                }
            });
            // SAFETY: Clearing hovered Eraser circle and selection-handle highlight.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_SETCURSOR => {
            // SAFETY: Updating the canvas cursor from the active tool and hovered selection chrome.
            unsafe { super::win32_canvas_chrome::set_editor_canvas_cursor(editor_hwnd, hwnd) };
            1
        }
        WM_LBUTTONUP => {
            if end_canvas_pan(editor_hwnd) {
                return 0;
            }

            let Some(vp) = current_canvas_viewport(editor_hwnd, hwnd) else {
                // SAFETY: Releasing any active pointer capture when viewport is unavailable.
                unsafe { ReleaseCapture() };
                return 0;
            };
            let (ix, iy) = vp.screen_to_image(low_x, low_y);

            let finished_resize = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
                let handle = ed.resizing_handle.take()?;
                if let Some(tab) = ed.workspace.active_tab_mut() {
                    tab.ctrl.session.end_drag_preview();
                }
                Some(handle)
            });
            if let Some(handle) = finished_resize {
                let _ = super::win32_style_menu::rerasterize_selected_text_after_resize(
                    editor_hwnd,
                    handle,
                );
                EDITOR.with(|slot| {
                    if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == editor_hwnd)
                        && let Some(tab) = ed.workspace.active_tab_mut()
                    {
                        tab.ctrl.end_move_gesture();
                    }
                });
                // SAFETY: Releasing pointer capture taken while resizing.
                unsafe { ReleaseCapture() };
                refresh_editor_canvas(editor_hwnd, None);
                return 0;
            }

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
                // SAFETY: `GetKeyState` has no preconditions.
                let shift_down = unsafe { GetKeyState(i32::from(VK_SHIFT)) } < 0;
                let final_end = if !active_tool.is_freehand() && !pts.is_empty() {
                    constrain_draw_point(active_tool, pts[0], clamped_end, shift_down)
                } else {
                    clamped_end
                };
                if active_tool == WinEditorTool::Select {
                    let mut chip = 0u32;
                    if pts.len() >= 2 {
                        let a = pts[0];
                        let b = final_end;
                        if (b.x - a.x).abs() >= 4.0 || (b.y - a.y).abs() >= 4.0 {
                            let _ = super::selection::select_in_marquee(
                                &mut tab.ctrl,
                                a.x,
                                a.y,
                                b.x,
                                b.y,
                            );
                            chip = u32::from(super::selection::sync_selected_callout_style(
                                &mut ed.workspace,
                            ));
                        }
                    }
                    return Some((Ok(None), chip, false, None));
                }
                if active_tool.is_freehand() {
                    pts.push(final_end);
                } else if pts.len() >= 2 {
                    pts[1] = final_end;
                } else {
                    pts.push(final_end);
                }
                if active_tool == WinEditorTool::Callout {
                    let tail_start = pts[0];
                    let dist = (clamped_end.x - tail_start.x).hypot(clamped_end.y - tail_start.y);
                    let font_size = ed.workspace.font_size();
                    let bubble_anchor = if dist >= 6.0 { clamped_end } else { tail_start };
                    let tail_tip = if dist >= 6.0 {
                        tail_start
                    } else {
                        Point2D::new(
                            (tail_start.x - 24.0).max(0.0),
                            (tail_start.y + font_size + 26.0).min((ih as f32 - 1.0).max(0.0)),
                        )
                    };
                    let font_family = ed.workspace.font_family().map(str::to_string);
                    let color = ed.workspace.color();
                    let dpi = ed.dpi;
                    return Some((
                        Ok(None),
                        0,
                        false,
                        Some((bubble_anchor, tail_tip, font_family, font_size, color, dpi)),
                    ));
                }
                let start = pts[0];
                let click = active_tool == WinEditorTool::StepNumber
                    || pts
                        .last()
                        .is_some_and(|end| (end.x - start.x).hypot(end.y - start.y) < 4.0);
                let res = tab.ctrl.commit_stroke(&pts, None, None);
                ed.last_click_commit = match &res {
                    Ok(Some(id)) if click => {
                        Some((tab.id, *id, start, tab.ctrl.session.snapshot().undo_count))
                    }
                    _ => None,
                };
                let next_step = tab.ctrl.next_step_number();
                Some((res, next_step, active_tool == WinEditorTool::Crop, None))
            });

            // SAFETY: Releasing pointer capture taken on `WM_LBUTTONDOWN`.
            // `WM_CAPTURECHANGED` runs synchronously before this returns; drag/stroke state is already consumed.
            unsafe { ReleaseCapture() };

            match commit {
                Some((_, _, _, Some((anchor, tail_tip, font_family, font_size, color, dpi)))) => {
                    if !inline_text::start(
                        hwnd,
                        &vp,
                        inline_text::InlineTextSpec {
                            anchor,
                            tail_anchor: Some(tail_tip),
                            font_family,
                            font_size,
                            color,
                            dpi,
                            editing_id: None,
                            initial_text: None,
                            min_width: 0.0,
                            min_height: 0.0,
                        },
                    ) {
                        tracing::warn!("unable to mount the inline callout editor overlay");
                    }
                }
                Some((Ok(Some(id)), next_step, _, None)) => {
                    refresh_editor_canvas(
                        editor_hwnd,
                        Some(wtr_args(
                            "editor.status.added",
                            &[("id", &id.to_string()), ("next", &next_step.to_string())],
                        )),
                    );
                }
                Some((Ok(None), _, true, None)) => {
                    super::win32::update_editor_window_title(editor_hwnd);
                    sync_canvas_scrollbars(editor_hwnd);
                    refresh_editor_canvas(editor_hwnd, None);
                }
                Some((Ok(None), chip, false, None)) => {
                    // SAFETY: Canvas preview first. The style chip is invalidated only after `EDITOR` is released.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    if chip != 0 {
                        invalidate_editor_top_bar(editor_hwnd);
                    }
                }
                Some((Err(err), _, _, None)) => {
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
                let selected_ids = super::selection::selected_ids(&tab.ctrl);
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
            });

            // SAFETY: Double-buffered `#f5f5f7` Parchment canvas, product shadow, black dashed selection, and Eraser circle.
            unsafe {
                paint_editor_canvas(hdc, cw, ch, paint_data);
                EndPaint(hwnd, &ps);
            }
            0
        }
        _ => {
            // SAFETY: Default Win32 message forwarding.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
