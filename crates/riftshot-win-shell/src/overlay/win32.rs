//! Win32 full-desktop selection overlay lifecycle, completion routing, and input event dispatch.

use std::cell::RefCell;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::capture_math::{DisplayGeometry, LogicalRect};
use riftshot_core::image_buf::RgbaImage;
use riftshot_core::settings::ShortcutAction;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{BeginPaint, EndPaint, InvalidateRect, PAINTSTRUCT};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, SetFocus, VK_CONTROL, VK_DOWN, VK_ESCAPE, VK_LEFT,
    VK_LWIN, VK_MENU, VK_RETURN, VK_RIGHT, VK_RWIN, VK_SHIFT, VK_SPACE, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CS_DBLCLKS, CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos,
    GetMessageW, HWND_TOPMOST, IDC_CROSS, IsWindow, LoadCursorW, MSG, PostMessageW, RegisterClassW,
    SW_SHOW, SWP_SHOWWINDOW, SetForegroundWindow, SetWindowPos, ShowWindow, TranslateMessage,
    WM_CAPTURECHANGED, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_KEYUP, WM_KILLFOCUS,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_NULL, WM_PAINT, WM_RBUTTONUP,
    WM_SETCURSOR, WM_SYSKEYDOWN, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};

use super::win32_buffers::{ActiveOverlay, OverlayCompletionMode, OverlayGdiBuffers};
use super::win32_paint::{paint_overlay_frame, update_overlay_cursor};
use super::{OverlayPickMode, OverlayState, WinOverlayAction};
use crate::screen::{
    compute_virtual_desktop_bounds, to_wide_null,
    win32::{copy_text_to_clipboard, enumerate_monitors},
};
use crate::state::{shortcut_combo, wtr_args};
use crate::ui::scale_for_dpi;

thread_local! {
    pub(super) static CURRENT_OVERLAY: RefCell<Option<ActiveOverlay>> = const { RefCell::new(None) };
}

/// Dismisses any currently open overlay window cleanly without firing completion callbacks.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Closes existing overlay if active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// dismiss_active_overlay();
/// ```
pub fn dismiss_active_overlay() {
    let existing_hwnd = CURRENT_OVERLAY.with(|slot| slot.borrow_mut().take().map(|o| o.hwnd));
    if let Some(h) = existing_hwnd {
        // SAFETY: Destroying previously created overlay window on the UI thread.
        unsafe {
            if IsWindow(h) != 0 {
                DestroyWindow(h);
            }
        }
    }
    crate::scroll_capture::repost_deferred_completion();
}

/// Returns whether a selection overlay session is currently open on this UI thread.
///
/// Scroll-capture completion waits until this is false so the width-change notice is not
/// shown behind a topmost overlay.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` while an overlay window session is active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if overlay_session_active() { /* defer scroll completion */ }
/// ```
pub fn overlay_session_active() -> bool {
    CURRENT_OVERLAY.with(|slot| slot.borrow().is_some())
}

/// Launches a modeless full-desktop selection overlay driven by the main tray message loop.
///
/// Upon confirmation or cancellation, dispatches directly into [`crate::tray::win32`] handlers
/// without nested message pumps or `PostQuitMessage`.
///
/// # Arguments
/// * `default_action` - Primary action highlighted on the floating toolbar and triggered by `Enter` / double-click.
/// * `restore_stitcher_on_cancel` - Whether cancelling should restore a temporarily hidden Stitcher window.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the overlay window is visible and focused.
///
/// # Errors / Exceptions
/// * Returns an error if monitor enumeration, desktop capture, GDI buffer setup, or window creation fails.
///
/// # Examples
/// ```ignore
/// start_selection_overlay(WinOverlayAction::Edit, false)?;
/// ```
pub fn start_selection_overlay(
    default_action: WinOverlayAction,
    restore_stitcher_on_cancel: bool,
    pick: OverlayPickMode,
    initial_selection: Option<LogicalRect>,
) -> Result<()> {
    dismiss_active_overlay();
    create_overlay_window(
        default_action,
        OverlayCompletionMode::Coordinator {
            restore_stitcher_on_cancel,
        },
        pick,
        initial_selection,
    )?;
    Ok(())
}

/// Captures the full Windows virtual desktop and runs a synchronous selection overlay session.
///
/// Uses a local completion flag instead of `PostQuitMessage` so any enclosing message loop remains intact.
///
/// # Arguments
/// * `default_action` - Action executed on `Enter` or double-click.
///
/// # Returns
/// * `Result<Option<(RgbaImage, WinOverlayAction, LogicalRect)>>` - Cropped screenshot, action, and
///   the selection rectangle in virtual-desktop logical points, or `None` if cancelled (`Esc`).
///
/// # Errors / Exceptions
/// * Returns an error if monitor enumeration, desktop capture, or Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// if let Some((img, action, rect)) = run_selection_overlay(WinOverlayAction::Edit)? { ... }
/// ```
pub fn run_selection_overlay(
    default_action: WinOverlayAction,
) -> Result<Option<(RgbaImage, WinOverlayAction, LogicalRect)>> {
    dismiss_active_overlay();
    create_overlay_window(
        default_action,
        OverlayCompletionMode::Synchronous {
            done: false,
            result: None,
        },
        OverlayPickMode::Region,
        None,
    )?;

    // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
    let mut msg: MSG = unsafe { std::mem::zeroed() };
    loop {
        let is_done = CURRENT_OVERLAY.with(|slot| match slot.borrow().as_ref() {
            Some(ov) => matches!(
                ov.mode,
                OverlayCompletionMode::Synchronous { done: true, .. }
            ),
            None => true,
        });
        if is_done {
            break;
        }
        // SAFETY: Standard Win32 message pump for this thread.
        let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
        if status <= 0 {
            break;
        }
        // SAFETY: Dispatching retrieved message.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }

    let result = CURRENT_OVERLAY.with(|slot| {
        slot.borrow_mut().take().and_then(|ov| match ov.mode {
            OverlayCompletionMode::Synchronous { result, .. } => result,
            OverlayCompletionMode::Coordinator { .. } => None,
        })
    });
    Ok(result)
}

/// Allocates GDI capture surfaces, initializes `CURRENT_OVERLAY`, and displays the borderless overlay window.
///
/// # Arguments
/// * `default_action` - Primary confirm action.
/// * `mode` - Coordinator (modeless) or Synchronous completion routing.
///
/// # Returns
/// * `Result<HWND>` - Live overlay window handle.
///
/// # Errors / Exceptions
/// * Returns an error if screen capture, DIB allocation, or `CreateWindowExW` fails.
///
/// # Examples
/// ```ignore
/// let hwnd = create_overlay_window(WinOverlayAction::Edit, mode)?;
/// ```
fn create_overlay_window(
    default_action: WinOverlayAction,
    mode: OverlayCompletionMode,
    pick: OverlayPickMode,
    initial_selection: Option<LogicalRect>,
) -> Result<HWND> {
    let monitors = enumerate_monitors()?;
    let vbounds = compute_virtual_desktop_bounds(&monitors)
        .ok_or_else(|| anyhow!("no virtual desktop bounds"))?;
    let buffers = OverlayGdiBuffers::capture(
        vbounds.x,
        vbounds.y,
        vbounds.width as i32,
        vbounds.height as i32,
    )?;

    let geom = DisplayGeometry::new(
        f64::from(vbounds.x),
        f64::from(vbounds.y),
        f64::from(vbounds.width),
        f64::from(vbounds.height),
        1.0,
    );
    let mut state = OverlayState::new(geom);
    state.set_selection(initial_selection);
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Querying initial desktop cursor position so loupe starts under mouse immediately.
    if unsafe { GetCursorPos(&mut pt) } != 0 {
        state.pointer_move(f64::from(pt.x), f64::from(pt.y));
    }

    let class_name = to_wide_null("RiftShotOverlayWindowClass");
    // SAFETY: Passing null returns the current module instance handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(overlay_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard crosshair cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_CROSS) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: `wc` is fully initialized with a static window procedure.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null("RiftShot Capture Overlay");
    // SAFETY: Creating borderless topmost overlay spanning the virtual desktop.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP,
            vbounds.x,
            vbounds.y,
            vbounds.width as i32,
            vbounds.height as i32,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed for overlay"));
    }

    if pick != OverlayPickMode::Region {
        let (x, y) = state.cursor();
        let hovered =
            super::pick::pick_logical_rect(pick, x.round() as i32, y.round() as i32, hwnd);
        state.set_hover_selection(hovered);
    }

    CURRENT_OVERLAY.with(|slot| {
        *slot.borrow_mut() = Some(ActiveOverlay {
            hwnd,
            state,
            monitors,
            vbounds,
            default_action,
            buffers,
            hovered_btn: None,
            pressed_btn: None,
            copied_hex_hint: None,
            mode,
            pick_mode: pick,
            pick_armed: false,
            pick_locked: false,
        });
    });

    // Explicitly pin virtual-desktop bounds and keyboard focus on multi-DPI setups.
    // SAFETY: `hwnd` is the live overlay window created above; no `RefCell` borrow is active.
    unsafe {
        SetWindowPos(
            hwnd,
            HWND_TOPMOST,
            vbounds.x,
            vbounds.y,
            vbounds.width as i32,
            vbounds.height as i32,
            SWP_SHOWWINDOW,
        );
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);
        InvalidateRect(hwnd, ptr::null(), 0);
    }

    Ok(hwnd)
}

/// Finalizes the active overlay session (confirming with `confirmed` or cancelling when `None`),
/// destroys the overlay window cleanly, and invokes coordinator routing with no active `RefCell` borrows.
///
/// # Arguments
/// * `hwnd` - Overlay window handle.
/// * `confirmed` - `Some((cropped_image, action))` on confirmation, or `None` on cancel.
///
/// # Returns
/// * `()` - Tears down overlay and routes output.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// finalize_overlay(hwnd, Some((cropped, WinOverlayAction::Edit)));
/// ```
fn finalize_overlay(hwnd: HWND, confirmed: Option<(RgbaImage, WinOverlayAction, LogicalRect)>) {
    // Release any active mouse capture before destroying the overlay window.
    // SAFETY: Safe to call even if capture is not held.
    unsafe { ReleaseCapture() };

    enum NextStep {
        CoordinatorConfirm(RgbaImage, WinOverlayAction, LogicalRect),
        CoordinatorCancel(bool),
        SynchronousWake,
        None,
    }

    let next = CURRENT_OVERLAY.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(ov) = guard.as_mut() else {
            return NextStep::None;
        };
        match &mut ov.mode {
            OverlayCompletionMode::Coordinator {
                restore_stitcher_on_cancel,
            } => {
                let restore = *restore_stitcher_on_cancel;
                *guard = None;
                match confirmed {
                    Some((img, action, rect)) => NextStep::CoordinatorConfirm(img, action, rect),
                    None => NextStep::CoordinatorCancel(restore),
                }
            }
            OverlayCompletionMode::Synchronous { done, result } => {
                *result = confirmed;
                *done = true;
                NextStep::SynchronousWake
            }
        }
    });

    // SAFETY: Destroying overlay window with no `RefCell` borrow held.
    unsafe {
        if IsWindow(hwnd) != 0 {
            DestroyWindow(hwnd);
        }
    }

    match next {
        NextStep::CoordinatorConfirm(img, action, rect) => {
            crate::tray::win32::handle_overlay_completed(img, action, rect);
        }
        NextStep::CoordinatorCancel(restore_stitcher) => {
            crate::tray::win32::handle_overlay_cancelled(restore_stitcher);
        }
        NextStep::SynchronousWake => {
            // SAFETY: Wakes synchronous `GetMessageW` loop cleanly without `PostQuitMessage`.
            unsafe { PostMessageW(ptr::null_mut(), WM_NULL, 0, 0) };
        }
        NextStep::None => {}
    }
    crate::scroll_capture::repost_deferred_completion();
}

/// Crops the active overlay selection and confirms it with `action`, closing the overlay on success.
///
/// # Arguments
/// * `hwnd` - Overlay window handle.
/// * `action` - Chosen confirm action (`Edit`, `Copy`, `AddToStitch`, or `Save`).
///
/// # Returns
/// * `()` - Closes overlay if selection is valid.
///
/// # Errors / Exceptions
/// * None. Empty selections are ignored safely.
///
/// # Examples
/// ```ignore
/// confirm_overlay_action(hwnd, WinOverlayAction::Copy);
/// ```
fn confirm_overlay_action(hwnd: HWND, action: WinOverlayAction) {
    let cropped = CURRENT_OVERLAY.with(|slot| {
        slot.borrow().as_ref().and_then(|ov| {
            let selection = ov.state.selection()?;
            let rect = ov.state.selection_physical().ok()?;
            ov.buffers.crop_rgba(rect).ok().map(|img| (img, selection))
        })
    });
    if let Some((img, selection)) = cropped {
        finalize_overlay(hwnd, Some((img, action, selection)));
    }
}

/// Win32 window procedure handling zero-flicker painting, floating action toolbar clicks,
/// selection drag/resize/move, arrow fine-tuning (`1px` / `Shift+Arrow 10px`), `Space` pan,
/// `C` hex color copy, `Enter`, and `Esc`.
///
/// # Arguments
/// * `hwnd` - Overlay window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - First message parameter.
/// * `lparam` - Second message parameter.
///
/// # Returns
/// * `LRESULT` - Message processing result.
///
/// # Safety
/// * Invoked by Win32 message dispatch on the thread that created `hwnd`.
///
/// # Errors / Exceptions
/// * None. Unhandled messages forward to `DefWindowProcW`.
///
/// # Examples
/// ```ignore
/// // Registered on `RiftShotOverlayWindowClass`.
/// ```
unsafe extern "system" fn overlay_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let low_x = (lparam & 0xFFFF) as i16 as i32;
    let low_y = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_KILLFOCUS => {
            CURRENT_OVERLAY.with(|slot| {
                if let Some(ov) = slot.borrow_mut().as_mut() {
                    ov.state.set_space_panning(false);
                }
            });
            0
        }
        WM_CAPTURECHANGED => {
            CURRENT_OVERLAY.with(|slot| {
                if let Some(ov) = slot.borrow_mut().as_mut() {
                    ov.state.pointer_up();
                    ov.pressed_btn = None;
                    ov.pick_armed = false;
                }
            });
            0
        }
        WM_SETCURSOR => {
            let (cx, cy) = CURRENT_OVERLAY.with(|slot| {
                slot.borrow().as_ref().map_or((0, 0), |ov| {
                    let (lx, ly) = ov.state.cursor();
                    (
                        (lx - ov.state.display().origin_x).round() as i32,
                        (ly - ov.state.display().origin_y).round() as i32,
                    )
                })
            });
            update_overlay_cursor(cx, cy);
            1
        }
        WM_LBUTTONDOWN => {
            let hit_toolbar = CURRENT_OVERLAY.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ov) = guard.as_mut() else {
                    return false;
                };
                ov.copied_hex_hint = None;
                if let Some((toolbar, _)) = ov.toolbar_layout() {
                    if let Some(btn) = toolbar.hit_test(low_x, low_y) {
                        ov.pressed_btn = Some(btn);
                        ov.hovered_btn = Some(btn);
                        return true;
                    }
                    if toolbar.bar_rect.contains(low_x, low_y) {
                        return true;
                    }
                }
                let (_, dpi) = ov.monitor_bounds_and_dpi_at(low_x, low_y);
                let tol = f64::from(scale_for_dpi(10, dpi));
                let lx = ov.state.display().origin_x + f64::from(low_x);
                let ly = ov.state.display().origin_y + f64::from(low_y);
                ov.hovered_btn = None;
                ov.pressed_btn = None;
                if ov.pick_mode != OverlayPickMode::Region && !ov.pick_locked {
                    ov.pick_armed = true;
                    return false;
                }
                ov.state.pointer_down_with_tolerance(lx, ly, tol);
                false
            });
            if !hit_toolbar {
                // SAFETY: Capturing pointer during selection drag so edge releases are never missed.
                unsafe { SetCapture(hwnd) };
            }
            // SAFETY: Repaint overlay with updated selection or pressed button state.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_MOUSEMOVE => {
            CURRENT_OVERLAY.with(|slot| {
                if let Some(ov) = slot.borrow_mut().as_mut() {
                    let lx = ov.state.display().origin_x + f64::from(low_x);
                    let ly = ov.state.display().origin_y + f64::from(low_y);
                    ov.state.pointer_move(lx, ly);
                    if ov.pick_mode != OverlayPickMode::Region
                        && !ov.pick_locked
                        && !ov.state.is_dragging()
                    {
                        let (x, y) = ov.state.cursor();
                        let hovered = super::pick::pick_logical_rect(
                            ov.pick_mode,
                            x.round() as i32,
                            y.round() as i32,
                            ov.hwnd,
                        );
                        ov.state.set_hover_selection(hovered);
                    }
                    if !ov.state.is_dragging() {
                        ov.hovered_btn = ov
                            .toolbar_layout()
                            .and_then(|(tb, _)| tb.hit_test(low_x, low_y));
                    } else {
                        ov.hovered_btn = None;
                    }
                }
            });
            update_overlay_cursor(low_x, low_y);
            // SAFETY: Fast double-buffered repaint.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_LBUTTONUP => {
            enum ButtonClick {
                None,
                Confirm(WinOverlayAction),
                Cancel,
            }

            let (click, was_dragging) = CURRENT_OVERLAY.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ov) = guard.as_mut() else {
                    return (ButtonClick::None, false);
                };
                if let Some(pressed) = ov.pressed_btn.take() {
                    let still_over = ov
                        .toolbar_layout()
                        .and_then(|(tb, _)| tb.hit_test(low_x, low_y))
                        == Some(pressed);
                    if still_over {
                        return match pressed.action() {
                            Some(act) => (ButtonClick::Confirm(act), false),
                            None => (ButtonClick::Cancel, false),
                        };
                    }
                    return (ButtonClick::None, false);
                }
                if ov.pick_armed {
                    ov.pick_armed = false;
                    if ov.pick_mode != OverlayPickMode::Region && ov.state.has_valid_selection() {
                        // Lock the hovered window/control so the user can pick any toolbar action
                        // or refine the 8 handles; double-click or Enter confirms default_action.
                        ov.pick_locked = true;
                        ov.hovered_btn = ov
                            .toolbar_layout()
                            .and_then(|(tb, _)| tb.hit_test(low_x, low_y));
                        return (ButtonClick::None, false);
                    }
                }
                let dragging = ov.state.is_dragging();
                ov.state.pointer_up();
                ov.hovered_btn = ov
                    .toolbar_layout()
                    .and_then(|(tb, _)| tb.hit_test(low_x, low_y));
                (ButtonClick::None, dragging)
            });

            if was_dragging {
                // SAFETY: Releasing pointer capture taken on `WM_LBUTTONDOWN`.
                unsafe { ReleaseCapture() };
            }

            match click {
                ButtonClick::Confirm(act) => confirm_overlay_action(hwnd, act),
                ButtonClick::Cancel => finalize_overlay(hwnd, None),
                ButtonClick::None => {
                    // SAFETY: Repaint overlay (showing floating action toolbar now that drag ended).
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let confirm_act = CURRENT_OVERLAY.with(|slot| {
                let guard = slot.borrow();
                let ov = guard.as_ref()?;
                if let Some((tb, _)) = ov.toolbar_layout()
                    && tb.bar_rect.contains(low_x, low_y)
                {
                    return None;
                }
                let sel = ov.selection_client_rect()?;
                if sel.contains(low_x, low_y) {
                    Some(ov.default_action)
                } else {
                    None
                }
            });
            if let Some(act) = confirm_act {
                confirm_overlay_action(hwnd, act);
            }
            0
        }
        WM_RBUTTONUP => {
            let unlocked = CURRENT_OVERLAY.with(|slot| {
                if let Some(ov) = slot.borrow_mut().as_mut()
                    && (ov.pick_locked || ov.state.has_valid_selection())
                {
                    ov.pick_locked = false;
                    ov.state.pointer_up();
                    ov.state.set_selection(None);
                    ov.hovered_btn = None;
                    ov.pressed_btn = None;
                    return true;
                }
                false
            });
            if unlocked {
                // SAFETY: Repainting unlocked overlay.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            } else {
                // Right-click cancels capture cleanly when no selection is active.
                finalize_overlay(hwnd, None);
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as u16;
            if vk == windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_TAB {
                let toggled = CURRENT_OVERLAY.with(|slot| {
                    if let Some(ov) = slot.borrow_mut().as_mut()
                        && ov.pick_mode != OverlayPickMode::Region
                    {
                        ov.pick_mode = match ov.pick_mode {
                            OverlayPickMode::Window => OverlayPickMode::Control,
                            OverlayPickMode::Control => OverlayPickMode::Window,
                            OverlayPickMode::Region => OverlayPickMode::Region,
                        };
                        ov.pick_locked = false;
                        let (x, y) = ov.state.cursor();
                        let hovered = super::pick::pick_logical_rect(
                            ov.pick_mode,
                            x.round() as i32,
                            y.round() as i32,
                            ov.hwnd,
                        );
                        ov.state.set_hover_selection(hovered);
                        return true;
                    }
                    false
                });
                if toggled {
                    // SAFETY: Repainting updated window/control pick highlight.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    return 0;
                }
            }
            if vk == VK_ESCAPE {
                // SAFETY: `GetKeyState` has no preconditions.
                let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
                let cleared_selection = if shift_down {
                    false
                } else {
                    CURRENT_OVERLAY.with(|slot| {
                        let mut guard = slot.borrow_mut();
                        if let Some(ov) = guard.as_mut()
                            && ov.state.has_valid_selection()
                        {
                            ov.state.pointer_up();
                            ov.state.set_selection(None);
                            ov.hovered_btn = None;
                            ov.pressed_btn = None;
                            return true;
                        }
                        false
                    })
                };
                if cleared_selection {
                    // SAFETY: Releasing any active capture and repainting the cleared overlay.
                    unsafe {
                        ReleaseCapture();
                        InvalidateRect(hwnd, ptr::null(), 0);
                    }
                } else {
                    finalize_overlay(hwnd, None);
                }
                return 0;
            }
            if vk == VK_RETURN {
                let act =
                    CURRENT_OVERLAY.with(|slot| slot.borrow().as_ref().map(|o| o.default_action));
                if let Some(default_act) = act {
                    confirm_overlay_action(hwnd, default_act);
                }
                return 0;
            }

            // SAFETY: `GetKeyState` has no preconditions.
            let (ctrl_down, alt_down, shift_down, win_down) = unsafe {
                let c = (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0;
                let a = (GetKeyState(i32::from(VK_MENU)) as u16 & 0x8000) != 0;
                let sh = (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0;
                let lw = (GetKeyState(i32::from(VK_LWIN)) as u16 & 0x8000) != 0;
                let rw = (GetKeyState(i32::from(VK_RWIN)) as u16 & 0x8000) != 0;
                (c, a, sh, lw || rw)
            };

            if shortcut_combo(ShortcutAction::OverlayCopyColor)
                .matches_win32_keydown(vk, ctrl_down, alt_down, shift_down, win_down)
            {
                let hex_opt = CURRENT_OVERLAY.with(|slot| {
                    let guard = slot.borrow();
                    let ov = guard.as_ref()?;
                    let (px, py) = ov.state.cursor_pixel()?;
                    let c = ov.buffers.rgba_at(px as i32, py as i32)?;
                    Some(format!("#{:02X}{:02X}{:02X}", c.r, c.g, c.b))
                });
                if let Some(hex) = hex_opt {
                    // SAFETY: `hwnd` is the live overlay window; no `RefCell` borrow held.
                    if unsafe { copy_text_to_clipboard(hwnd, &hex) }.is_ok() {
                        let hint = wtr_args("overlay.copied_color", &[("hex", &hex)]);
                        CURRENT_OVERLAY.with(|slot| {
                            if let Some(ov) = slot.borrow_mut().as_mut() {
                                ov.copied_hex_hint = Some(hint);
                            }
                        });
                        // SAFETY: Repaint loupe with localized copied confirmation.
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                }
                return 0;
            }

            let step = if shift_down { 10 } else { 1 };
            CURRENT_OVERLAY.with(|slot| {
                if let Some(ov) = slot.borrow_mut().as_mut() {
                    if vk == VK_SPACE {
                        ov.state.set_space_panning(true);
                    } else if vk == VK_LEFT {
                        let _ = ov.state.nudge_pixels(-step, 0);
                    } else if vk == VK_RIGHT {
                        let _ = ov.state.nudge_pixels(step, 0);
                    } else if vk == VK_UP {
                        let _ = ov.state.nudge_pixels(0, -step);
                    } else if vk == VK_DOWN {
                        let _ = ov.state.nudge_pixels(0, step);
                    }
                }
            });
            // SAFETY: Repaint updated overlay.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            0
        }
        WM_KEYUP => {
            if wparam as u16 == VK_SPACE {
                CURRENT_OVERLAY.with(|slot| {
                    if let Some(ov) = slot.borrow_mut().as_mut() {
                        ov.state.set_space_panning(false);
                    }
                });
            }
            0
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is a plain C struct valid when zero-initialized.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint` below.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            CURRENT_OVERLAY.with(|slot| {
                if let Some(ov) = slot.borrow().as_ref() {
                    // SAFETY: `hdc` is live from `BeginPaint`.
                    unsafe { paint_overlay_frame(hdc, ov) };
                }
            });
            // SAFETY: Completes `BeginPaint`.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_DESTROY => {
            // Never call `PostQuitMessage` here so the persistent tray loop stays alive.
            0
        }
        _ => {
            // SAFETY: Default Win32 message handling.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
