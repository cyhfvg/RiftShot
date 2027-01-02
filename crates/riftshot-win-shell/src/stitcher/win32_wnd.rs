//! Win32 window procedure for the persistent modern Multi-Image Stitcher window.

use std::ptr;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DefWindowProcW, GetClientRect, MINMAXINFO, WM_CAPTURECHANGED, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE,
    WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SIZE,
};

use super::win32::{
    STITCHER, close_stitcher_window, ensure_selected_row_visible, refresh_estimate_and_preview,
    update_stitcher_geometry,
};
use super::win32_actions::{
    commit_focused_stepper_buffer, execute_stitch_target, handle_stitch_keydown,
    handle_stitch_mouse_wheel,
};
use super::win32_geom::StitchHitTarget;
use super::win32_paint::paint_modern_stitcher;
use crate::modern_ui::win32::{
    WM_MOUSELEAVE_MSG, border_resize_hit, set_interactive_cursor, set_resize_cursor,
    track_mouse_leave,
};
use crate::ui::scale_for_dpi;

/// Win32 window procedure for the modern persistent Multi-Image Stitcher window.
///
/// # Arguments
/// * `hwnd` - Stitcher window handle.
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
/// wc.lpfnWndProc = Some(stitcher_wnd_proc);
/// ```
pub(super) unsafe extern "system" fn stitcher_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_CAPTURECHANGED => {
            STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                rt.panning_preview = false;
                rt.pressed = None;
                rt.dragging_row = None;
                rt.drag_drop_idx = None;
            });
            0
        }
        WM_SIZE => {
            update_stitcher_geometry(hwnd);
            // SAFETY: Repainting resized layout.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let dpi = STITCHER.with(|slot| slot.borrow().dpi);
                // SAFETY: `lparam` points to a valid writable `MINMAXINFO` struct.
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = scale_for_dpi(820, dpi);
                mmi.ptMinTrackSize.y = scale_for_dpi(560, dpi);
            }
            0
        }
        WM_NCHITTEST => {
            if let Some(hit) = border_resize_hit(hwnd, lparam) {
                return hit as LRESULT;
            }
            // SAFETY: Pointer is not near the frame; default caption/client hit testing.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_SETCURSOR => {
            // SAFETY: Resize grips take the sizing cursor; otherwise the hover hand/arrow.
            if unsafe { set_resize_cursor((lparam & 0xFFFF) as u32) } {
                return 1;
            }
            let mut cursor_pt = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
            // SAFETY: Querying the screen cursor and mapping it into stitcher client space.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos(&mut cursor_pt);
                windows_sys::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut cursor_pt);
            }
            let (hand, pan_cursor) = STITCHER.with(|slot| {
                let rt = slot.borrow();
                let preview_pan = rt.panning_preview
                    || rt.preview_bgra.as_ref().is_some_and(|(iw, ih, _)| {
                        rt.geom.preview_card.contains(cursor_pt.x, cursor_pt.y)
                            && rt.preview_zoom.can_pan(
                                rt.geom.preview_card,
                                *iw,
                                *ih,
                                scale_for_dpi(16, rt.dpi),
                            )
                    });
                let hand = rt.hovered.is_some_and(|tgt| {
                    !matches!(
                        tgt,
                        StitchHitTarget::ZoomOut
                            | StitchHitTarget::ZoomIn
                            | StitchHitTarget::ZoomFit
                            | StitchHitTarget::ZoomActual
                    )
                });
                (hand, preview_pan)
            });
            if pan_cursor {
                // SAFETY: Showing a move cursor over a zoomed, pannable stitch preview.
                unsafe {
                    windows_sys::Win32::UI::WindowsAndMessaging::SetCursor(
                        windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW(
                            ptr::null_mut(),
                            windows_sys::Win32::UI::WindowsAndMessaging::IDC_SIZEALL,
                        ),
                    );
                }
                return 1;
            }
            // SAFETY: Updating interactive pointer cursor.
            unsafe { set_interactive_cursor(hand) };
            1
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            handle_stitch_mouse_wheel(hwnd, delta);
            0
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.panning_preview {
                    let dx = f64::from(mx - rt.pan_last_pt.0);
                    let dy = f64::from(my - rt.pan_last_pt.1);
                    rt.pan_last_pt = (mx, my);
                    if let Some((iw, ih, _)) = rt.preview_bgra.as_ref() {
                        let (iw, ih) = (*iw, *ih);
                        let card = rt.geom.preview_card;
                        let pad = scale_for_dpi(16, rt.dpi);
                        rt.preview_zoom.pan_by(dx, dy, card, iw, ih, pad);
                        return true;
                    }
                    return false;
                }
                let qlen = rt.ctrl.queue().len();
                if rt.dragging_row.is_some() && qlen > 0 {
                    let rel_y = my - rt.geom.queue_well.y + rt.queue_scroll_y;
                    let target = (rel_y / rt.geom.row_h.max(1)).clamp(0, qlen as i32 - 1) as usize;
                    if rt.drag_drop_idx != Some(target) {
                        rt.drag_drop_idx = Some(target);
                        return true;
                    }
                    return false;
                }
                let hit = rt.geom.hit_test(
                    mx,
                    my,
                    qlen,
                    rt.queue_scroll_y,
                    rt.ctrl.overlap_trim_available(),
                );
                if rt.hovered != hit {
                    rt.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover, preview pan, or drag-drop indicator.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.dragging_row.is_none()
                    && !rt.panning_preview
                    && (rt.hovered.is_some() || rt.pressed.is_some())
                {
                    rt.hovered = None;
                    rt.pressed = None;
                    return true;
                }
                false
            });
            if changed {
                // SAFETY: Repainting cleared hover state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            // SAFETY: Keeping keyboard focus on `hwnd`.
            unsafe { SetFocus(hwnd) };
            let (changed, start_capture) = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let qlen = rt.ctrl.queue().len();
                let hit = rt.geom.hit_test(
                    mx,
                    my,
                    qlen,
                    rt.queue_scroll_y,
                    rt.ctrl.overlap_trim_available(),
                );
                if hit.is_none()
                    && rt.geom.preview_card.contains(mx, my)
                    && let Some((iw, ih, _)) = rt.preview_bgra.as_ref()
                {
                    let (iw, ih) = (*iw, *ih);
                    let card = rt.geom.preview_card;
                    let pad = scale_for_dpi(16, rt.dpi);
                    if rt.preview_zoom.can_pan(card, iw, ih, pad) {
                        rt.panning_preview = true;
                        rt.pan_last_pt = (mx, my);
                        return (true, true);
                    }
                }
                rt.pressed = hit;
                if let Some(StitchHitTarget::QueueRow(idx)) = hit {
                    rt.selected_idx = Some(idx);
                    rt.dragging_row = Some(idx);
                    rt.drag_drop_idx = Some(idx);
                    return (true, true);
                }
                if hit.is_none() && rt.geom.queue_well.contains(mx, my) && rt.selected_idx.is_some()
                {
                    rt.selected_idx = None;
                    return (true, false);
                }
                (hit.is_some() || rt.focused_stepper.is_some(), false)
            });
            if !matches!(
                STITCHER.with(|slot| slot.borrow().pressed),
                Some(StitchHitTarget::StepperValue(_))
            ) {
                commit_focused_stepper_buffer();
            }
            if start_capture {
                // SAFETY: Capturing pointer during queue row reorder or zoomed preview pan.
                unsafe { SetCapture(hwnd) };
            }
            if changed {
                // SAFETY: Repainting press / selection state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let (reordered, clicked, had_capture) = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.panning_preview {
                    rt.panning_preview = false;
                    return (false, None, true);
                }
                let qlen = rt.ctrl.queue().len();
                if let Some(from) = rt.dragging_row.take() {
                    let to_opt = rt.drag_drop_idx.take();
                    rt.pressed = None;
                    if let Some(to) = to_opt
                        && from != to
                        && rt.ctrl.move_item(from, to)
                    {
                        rt.selected_idx = Some(to);
                        return (true, None, true);
                    }
                    return (false, None, true);
                }
                let p = rt.pressed.take();
                let h = rt.geom.hit_test(
                    mx,
                    my,
                    qlen,
                    rt.queue_scroll_y,
                    rt.ctrl.overlap_trim_available(),
                );
                let act = p.filter(|&pt| Some(pt) == h);
                (false, act, false)
            });
            if had_capture {
                // SAFETY: Releasing pointer capture after row drag or preview pan.
                unsafe { ReleaseCapture() };
            }
            // SAFETY: Repainting released state.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            if reordered {
                ensure_selected_row_visible();
                refresh_estimate_and_preview();
            } else if let Some(target) = clicked {
                execute_stitch_target(hwnd, target);
            }
            0
        }
        WM_CHAR => {
            let ch = char::from_u32(wparam as u32).unwrap_or('\0');
            if ch.is_ascii_digit() {
                let updated = STITCHER.with(|slot| {
                    let mut rt = slot.borrow_mut();
                    if rt.focused_stepper.is_some() && rt.stepper_edit_buf.len() < 3 {
                        rt.stepper_edit_buf.push(ch);
                        true
                    } else {
                        false
                    }
                });
                if updated {
                    // SAFETY: Repainting numeric stepper readout.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
            }
            0
        }
        WM_KEYDOWN => {
            handle_stitch_keydown(hwnd, wparam as u16);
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
            // SAFETY: Querying live Stitcher client bounds.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            STITCHER.with(|slot| {
                let rt = slot.borrow();
                // SAFETY: `hdc` is live from `BeginPaint`.
                unsafe { paint_modern_stitcher(hdc, &rt, cw, ch) };
            });

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_CLOSE => {
            close_stitcher_window(hwnd);
            0
        }
        WM_DESTROY => {
            STITCHER.with(|slot| slot.borrow_mut().hwnd = None);
            0
        }
        _ => {
            // SAFETY: Default Win32 message forwarding.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
