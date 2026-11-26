//! Modeless Win32 modern Editor window creation, live `i18n` refresh, and top-level window procedure.

pub use crate::ui::gdi::show_error_box;

use std::cell::RefCell;
use std::collections::HashMap;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::annotate::Point2D;
use riftshot_core::image_buf::RgbaImage;
use riftshot_core::settings::ShortcutAction;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, HFONT, InvalidateRect, PAINTSTRUCT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GetAncestor, GetClientRect, IDC_ARROW,
    IDC_CROSS, IsWindow, LoadCursorW, MINMAXINFO, RegisterClassW, SW_SHOW, SetForegroundWindow,
    SetWindowTextW, ShowWindow, WM_DESTROY, WM_ERASEBKGND, WM_GETMINMAXINFO, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN,
    WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_HSCROLL, WS_OVERLAPPEDWINDOW,
    WS_VISIBLE, WS_VSCROLL,
};

use super::win32_actions::{
    execute_editor_target, handle_editor_keydown, paint_modern_editor_bars,
};
use super::win32_canvas::editor_canvas_wnd_proc;
use super::win32_geom::{EditorHitTarget, ModernEditorGeometry, layout_editor_controls};
use super::{WinEditorController, WinEditorTool};
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::ModernPalette;
use crate::modern_ui::win32::{
    WM_MOUSELEAVE_MSG, apply_modern_window_chrome, set_interactive_cursor, track_mouse_leave,
};
use crate::screen::{rgba_to_bgra, to_wide_null};
use crate::state::{shortcut_badge, wtr_args};
use crate::ui::gdi::{center_window_on_cursor_monitor, create_ui_font, get_window_dpi};
use crate::ui::scale_for_dpi;

/// Complete per-window state for a modeless Win32 annotation editor.
pub(super) struct EditorWindowState {
    pub(super) hwnd: HWND,
    pub(super) canvas_hwnd: HWND,
    pub(super) ctrl: WinEditorController,
    pub(super) geom: ModernEditorGeometry,
    pub(super) ui_font: HFONT,
    pub(super) status_font: HFONT,
    pub(super) dpi: u32,
    pub(super) size_idx: usize,
    pub(super) size_dropdown_open: bool,
    pub(super) hovered: Option<EditorHitTarget>,
    pub(super) pressed: Option<EditorHitTarget>,
    pub(super) status_text: String,
    pub(super) scroll_x: i32,
    pub(super) scroll_y: i32,
    pub(super) rendered_bgra: Vec<u8>,
    pub(super) stroke_points: Vec<Point2D>,
    pub(super) dragging_selection: bool,
    pub(super) last_select_pt: Point2D,
}

thread_local! {
    pub(super) static EDITORS: RefCell<HashMap<isize, EditorWindowState>> = RefCell::new(HashMap::new());
    pub(super) static CANVAS_TO_EDITOR: RefCell<HashMap<isize, isize>> = RefCell::new(HashMap::new());
}

/// Formats the localized initial status string for a newly opened or re-localized Editor window.
///
/// # Arguments
/// * `tool` - Active [`WinEditorTool`].
///
/// # Returns
/// * `String` - Localized ready status message showing active Undo & Copy shortcuts.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let msg = format_ready_status(WinEditorTool::Arrow);
/// ```
fn format_ready_status(tool: WinEditorTool) -> String {
    wtr_args(
        "editor.status.ready",
        &[
            ("tool", tool.localized_label()),
            ("undo", &shortcut_badge(ShortcutAction::EditorUndo)),
            ("copy", &shortcut_badge(ShortcutAction::EditorCopy)),
        ],
    )
}

/// Formats the localized Editor window caption (`RiftShot Editor — W × H px`).
///
/// # Arguments
/// * `img_w` - Image width in pixels.
/// * `img_h` - Image height in pixels.
///
/// # Returns
/// * `String` - Localized window title.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let title = format_editor_title(1280, 720);
/// ```
fn format_editor_title(img_w: u32, img_h: u32) -> String {
    wtr_args(
        "editor.window_title",
        &[
            ("width", &img_w.to_string()),
            ("height", &img_h.to_string()),
        ],
    )
}

/// Opens a modeless native Win32 macOS-aligned annotation editor window for `image`.
///
/// Multiple editor windows may remain open simultaneously alongside the Multi-Image Stitcher.
///
/// # Arguments
/// * `image` - Captured or stitched RGBA8 image to annotate.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the editor window is visible and focused.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// open_editor_window(img)?;
/// ```
pub fn open_editor_window(image: RgbaImage) -> Result<()> {
    let img_w = image.width();
    let img_h = image.height();
    let ctrl = WinEditorController::new(image);
    let rendered_bgra = rgba_to_bgra(&ctrl.render());

    // SAFETY: Null returns current executable module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let main_cls = to_wide_null("RiftShotModernEditorClass");
    let canvas_cls = to_wide_null("RiftShotModernEditorCanvasClass");

    let wc_main = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(editor_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard Win32 arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: main_cls.as_ptr(),
    };
    let wc_canvas = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(editor_canvas_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Precision crosshair cursor for annotation drawing.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_CROSS) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: canvas_cls.as_ptr(),
    };
    // SAFETY: Both window class descriptors are fully initialized with static procedures.
    unsafe {
        RegisterClassW(&wc_main);
        RegisterClassW(&wc_canvas);
    }

    let title = to_wide_null(&format_editor_title(img_w, img_h));
    // SAFETY: Creating resizable top-level editor window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            main_cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            100,
            100,
            1100,
            720,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed for editor"));
    }

    // SAFETY: Querying effective monitor DPI, applying icons, DWM rounded chrome, and centering.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let min_w = scale_for_dpi(1060, dpi);
    let max_w = scale_for_dpi(1480, dpi);
    let min_h = scale_for_dpi(580, dpi);
    let max_h = scale_for_dpi(940, dpi);
    let win_w = (img_w as i32 + scale_for_dpi(96, dpi)).clamp(min_w, max_w);
    let win_h = (img_h as i32 + scale_for_dpi(168, dpi)).clamp(min_h, max_h);
    // SAFETY: `hwnd` is a newly created valid window handle on this UI thread.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(ModernPalette::BAR_BG));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
    }

    let ui_font = create_ui_font(scale_for_dpi(13, dpi), true, false);
    let status_font = create_ui_font(scale_for_dpi(13, dpi), false, false);

    let empty = to_wide_null("");
    // SAFETY: Creating scrollable studio canvas child window inside `hwnd`.
    let canvas_hwnd = unsafe {
        CreateWindowExW(
            0,
            canvas_cls.as_ptr(),
            empty.as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_HSCROLL | WS_VSCROLL | WS_CLIPSIBLINGS,
            0,
            0,
            10,
            10,
            hwnd,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };

    let init_status = format_ready_status(ctrl.tool());
    let ed_key = hwnd as isize;
    let canvas_key = canvas_hwnd as isize;
    EDITORS.with(|slot| {
        slot.borrow_mut().insert(
            ed_key,
            EditorWindowState {
                hwnd,
                canvas_hwnd,
                ctrl,
                geom: ModernEditorGeometry::default(),
                ui_font,
                status_font,
                dpi,
                size_idx: 1, // "3px" default matching macOS
                size_dropdown_open: false,
                hovered: None,
                pressed: None,
                status_text: init_status,
                scroll_x: 0,
                scroll_y: 0,
                rendered_bgra,
                stroke_points: Vec::new(),
                dragging_selection: false,
                last_select_pt: Point2D::new(0.0, 0.0),
            },
        );
    });
    CANVAS_TO_EDITOR.with(|slot| {
        slot.borrow_mut().insert(canvas_key, ed_key);
    });

    layout_editor_controls(hwnd);

    // SAFETY: Showing and focusing the newly created editor window.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
        SetFocus(canvas_hwnd);
    }
    Ok(())
}

/// Refreshes window titles, localized pill geometry, status text, and repaints all open Editor windows.
///
/// Called immediately when the user switches interface language or modifies shortcuts in Settings.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Updates and repaints every open Editor window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_all_editors_i18n();
/// ```
pub fn refresh_all_editors_i18n() {
    let entries: Vec<(HWND, u32, u32, WinEditorTool)> = EDITORS.with(|slot| {
        let mut map = slot.borrow_mut();
        let mut list = Vec::with_capacity(map.len());
        for ed in map.values_mut() {
            let (iw, ih) = ed.ctrl.image_dimensions();
            let tool = ed.ctrl.tool();
            ed.status_text = format_ready_status(tool);
            list.push((ed.hwnd, iw, ih, tool));
        }
        list
    });

    for (hwnd, iw, ih, _) in entries {
        // SAFETY: Validating live Editor window before updating caption & layout.
        unsafe {
            if IsWindow(hwnd) != 0 {
                let title = to_wide_null(&format_editor_title(iw, ih));
                SetWindowTextW(hwnd, title.as_ptr());
            }
        }
        layout_editor_controls(hwnd);
        // SAFETY: Scheduling full toolbar/bottom-bar repaint.
        unsafe {
            if IsWindow(hwnd) != 0 {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
        }
    }
}

/// Destroys all currently open Editor windows cleanly during application shutdown.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Closes all editor windows.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_all_editor_windows();
/// ```
pub fn close_all_editor_windows() {
    let hwnds: Vec<HWND> = EDITORS.with(|slot| slot.borrow().values().map(|e| e.hwnd).collect());
    for h in hwnds {
        // SAFETY: Destroying live editor window during shutdown.
        unsafe {
            if IsWindow(h) != 0 {
                DestroyWindow(h);
            }
        }
    }
}

/// Intercepts `WM_KEYDOWN` / `WM_SYSKEYDOWN` messages targeting any child of an open Editor window so
/// customizable shortcuts and single-key tool hotkeys always work regardless of focus.
///
/// # Arguments
/// * `msg_hwnd` - Target window handle from `MSG::hwnd`.
/// * `msg` - Win32 message ID (`WM_KEYDOWN` or `WM_SYSKEYDOWN`).
/// * `wparam` - Virtual key code from `MSG::wParam`.
///
/// # Returns
/// * `bool` - `true` if an Editor window consumed the shortcut.
///
/// # Safety
/// * `msg_hwnd` must be null or a valid live Win32 `HWND` on the current thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `msg.hwnd` comes from `GetMessageW` on the UI thread.
/// if unsafe { try_dispatch_editor_shortcut(msg.hwnd, msg.message, msg.wParam) } { continue; }
/// ```
pub unsafe fn try_dispatch_editor_shortcut(msg_hwnd: HWND, msg: u32, wparam: WPARAM) -> bool {
    if (msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN) || msg_hwnd.is_null() {
        return false;
    }
    // SAFETY: `msg_hwnd` is live from `GetMessageW`.
    let root = unsafe { GetAncestor(msg_hwnd, GA_ROOT) };
    if root.is_null() {
        return false;
    }
    let is_editor = EDITORS.with(|slot| slot.borrow().contains_key(&(root as isize)));
    if !is_editor {
        return false;
    }
    handle_editor_keydown(root, wparam)
}

/// Win32 window procedure for the top-level modern annotation editor window.
///
/// # Arguments
/// * `hwnd` - Editor window handle.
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
/// wc_main.lpfnWndProc = Some(editor_wnd_proc);
/// ```
unsafe extern "system" fn editor_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_SIZE => {
            layout_editor_controls(hwnd);
            0
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let dpi = EDITORS
                    .with(|slot| slot.borrow().get(&(hwnd as isize)).map_or(96, |ed| ed.dpi));
                // SAFETY: `lparam` points to a valid writable `MINMAXINFO` struct.
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = scale_for_dpi(740, dpi);
                mmi.ptMinTrackSize.y = scale_for_dpi(480, dpi);
            }
            0
        }
        WM_SETCURSOR => {
            let on_hit = EDITORS.with(|slot| {
                slot.borrow()
                    .get(&(hwnd as isize))
                    .is_some_and(|ed| ed.hovered.is_some())
            });
            // SAFETY: Updating cursor inside toolbar/bottom-bar client area.
            unsafe { set_interactive_cursor(on_hit) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = EDITORS.with(|slot| {
                let mut map = slot.borrow_mut();
                let Some(ed) = map.get_mut(&(hwnd as isize)) else {
                    return false;
                };
                let hit = ed.geom.hit_test(mx, my);
                if ed.hovered != hit {
                    ed.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover highlight.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = EDITORS.with(|slot| {
                let mut map = slot.borrow_mut();
                if let Some(ed) = map.get_mut(&(hwnd as isize))
                    && (ed.hovered.is_some() || ed.pressed.is_some())
                {
                    ed.hovered = None;
                    ed.pressed = None;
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
            let changed = EDITORS.with(|slot| {
                let mut map = slot.borrow_mut();
                let Some(ed) = map.get_mut(&(hwnd as isize)) else {
                    return false;
                };
                ed.pressed = ed.geom.hit_test(mx, my);
                ed.pressed.is_some()
            });
            if changed {
                // SAFETY: Repainting pressed pill state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let clicked = EDITORS.with(|slot| {
                let mut map = slot.borrow_mut();
                let ed = map.get_mut(&(hwnd as isize))?;
                let p = ed.pressed.take()?;
                let h = ed.geom.hit_test(mx, my);
                (h == Some(p)).then_some(p)
            });
            // SAFETY: Repainting released pill state.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            if let Some(target) = clicked {
                execute_editor_target(hwnd, target);
            }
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
            // SAFETY: Querying live editor client bounds.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);

            EDITORS.with(|slot| {
                if let Some(ed) = slot.borrow().get(&(hwnd as isize)) {
                    // SAFETY: `hdc` is live from `BeginPaint`.
                    unsafe { paint_modern_editor_bars(hdc, ed, cw, ch) };
                }
            });

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let _ = handle_editor_keydown(hwnd, wparam);
            0
        }
        WM_DESTROY => {
            let removed = EDITORS.with(|slot| slot.borrow_mut().remove(&(hwnd as isize)));
            if let Some(ed) = removed {
                CANVAS_TO_EDITOR.with(|slot| {
                    slot.borrow_mut().remove(&(ed.canvas_hwnd as isize));
                });
                // SAFETY: Freeing GDI fonts owned exclusively by this editor window.
                unsafe {
                    if !ed.ui_font.is_null() {
                        DeleteObject(ed.ui_font);
                    }
                    if !ed.status_font.is_null() {
                        DeleteObject(ed.status_font);
                    }
                }
            }
            // Never call `PostQuitMessage` here so closing an editor does not kill the tray app.
            0
        }
        _ => {
            // SAFETY: Forward unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
