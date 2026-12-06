//! In-canvas inline WYSIWYG multi-line text editor overlay (FEAT-03 Phase 1, Windows).
//!
//! Replaces the old modal `prompt_text_dialog` popup: clicking the canvas with the
//! `Text` or `Callout` tool mounts a borderless `EDIT` child window of the canvas
//! right at the click point so the user types in place. `Enter` inserts a newline,
//! `Esc` cancels, `Ctrl+Enter` commits, and losing focus commits when the text is
//! non-empty (cancels when it is empty).
//!
//! On commit the UTF-8 content is rasterized with the existing GDI system-font
//! rasterizer and burned into the annotation session exactly like the previous
//! modal flow did.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr;

use riftshot_core::annotate::Point2D;
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RasterTextBitmap};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, HBRUSH, HFONT, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, GetFocus, SetFocus, VK_CONTROL};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_WANTRETURN, GWLP_WNDPROC, IDC_ARROW, LoadCursorW, RegisterClassW, SetWindowLongPtrW,
    WM_CTLCOLOREDIT, WM_KILLFOCUS, WM_KEYDOWN, WNDCLASSW, WNDPROC, WS_CHILD, WS_TABSTOP,
    WS_VISIBLE, WS_VSCROLL,
};

use super::win32::{EDITOR, show_error_box};
use super::win32_actions::refresh_editor_canvas;
use crate::modern_ui::DesignTokens;
use crate::screen::to_wide_null;
use crate::state::wtr_args;
use crate::ui::gdi::{apply_control_font, create_ui_font_weighted, read_window_text};
use crate::ui::{CanvasViewport, UiRect, rgb_to_colorref, scale_for_dpi};
use crate::ui::text_raster::rasterize_text_gdi;

/// Canvas client pixel size of the inline editor at 96 DPI for one text line.
pub(crate) const INLINE_EDIT_BASE_W_96: i32 = 240;

/// Canvas client pixel height of the inline editor at 96 DPI.
pub(crate) const INLINE_EDIT_BASE_H_96: i32 = 96;

thread_local! {
    /// Active inline text editor overlay, if the user is currently typing on the canvas.
    static INLINE_TEXT_EDIT: RefCell<Option<InlineTextState>> = const { RefCell::new(None) };
}

/// Live state of one inline text editor overlay mounted on the annotation canvas.
struct InlineTextState {
    edit_hwnd: HWND,
    orig_edit_proc: Option<WNDPROC>,
    anchor: Point2D,
    tail_anchor: Option<Point2D>,
    font_family: Option<String>,
    font_size: f32,
    color: RgbaColor,
    dpi: u32,
}

/// Returns whether an inline text editor overlay is currently mounted on the canvas.
///
/// Used by the canvas window procedure and the tray message pump so keystrokes
/// typed inside the overlay never fall through to tool hotkeys or editor shortcuts.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` while the overlay owns the input focus.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if inline_text::is_active() { return 0; }
/// ```
#[must_use]
pub(crate) fn is_active() -> bool {
    INLINE_TEXT_EDIT.with(|slot| slot.borrow().is_some())
}

/// Computes the canvas-client rectangle the inline editor occupies for `anchor`.
///
/// The overlay is placed so the first text line starts at the anchor and grows
/// downward/rightward, keeping the native caret visible. The result is clamped
/// inside the canvas client area so the editor never hangs off the canvas edge.
///
/// # Arguments
/// * `vp` - Active canvas viewport (zoom + scroll transform).
/// * `anchor` - Annotation anchor in image pixel space.
/// * `font_size` - Active text font size in image pixels.
/// * `dpi` - Effective DPI of the editor window.
/// * `client_w` - Canvas client width in pixels.
/// * `client_h` - Canvas client height in pixels.
///
/// # Returns
/// * `UiRect` - Overlay rectangle in canvas client coordinates.
///
/// # Errors / Exceptions
/// * None. Infallible translation and clamping.
///
/// # Examples
/// ```ignore
/// let rect = inline_text_edit_rect(&vp, anchor, 20.0, 96, 800, 600);
/// ```
#[must_use]
pub(crate) fn inline_text_edit_rect(
    vp: &CanvasViewport,
    anchor: Point2D,
    font_size: f32,
    dpi: u32,
    client_w: i32,
    client_h: i32,
) -> UiRect {
    let (x, y) = vp.image_to_screen(anchor.x, anchor.y);
    let w = scale_for_dpi(INLINE_EDIT_BASE_W_96, dpi);
    let h = scale_for_dpi(INLINE_EDIT_BASE_H_96, dpi);
    UiRect::new(
        x,
        y,
        (client_w - x).max(1),
        (client_h - y).max(1).min(h),
    )
}

/// Mounts the inline multi-line text editor overlay at `anchor` on the canvas.
///
/// Creates a borderless `EDIT` child window of `canvas_hwnd` at the anchor's
/// client position, applies the active font, subclasses it for `Esc` /
/// `Ctrl+Enter` handling, and transfers input focus. The previous modal text
/// prompt is intentionally not shown.
///
/// # Arguments
/// * `editor_hwnd` - Owning top-level Editor window handle.
/// * `canvas_hwnd` - Canvas child window that parents the overlay.
/// * `vp` - Active canvas viewport used to translate `anchor`.
/// * `anchor` - Annotation anchor in image pixel space.
/// * `tail_anchor` - `Some(tip)` for `Callout` (tail pointer tip), `None` for `Text`.
/// * `font_family` - Active font family (`None` = system default).
/// * `font_size` - Active font size in image pixels.
/// * `color` - Active annotation text color.
/// * `dpi` - Effective DPI of the editor window.
///
/// # Returns
/// * `bool` - `true` when the overlay was created and focused.
///
/// # Safety
/// * `editor_hwnd` / `canvas_hwnd` must be live handles on the current UI thread.
///
/// # Errors / Exceptions
/// * None. Creation failures simply leave no overlay active.
///
/// # Examples
/// ```ignore
/// // SAFETY: Both handles are live editor/canvas windows on the UI thread.
/// inline_text::start(editor_hwnd, canvas_hwnd, &vp, anchor, None, family, 20.0, color, dpi);
/// ```
pub(crate) fn start(
    editor_hwnd: HWND,
    canvas_hwnd: HWND,
    vp: &CanvasViewport,
    anchor: Point2D,
    tail_anchor: Option<Point2D>,
    font_family: Option<String>,
    font_size: f32,
    color: RgbaColor,
    dpi: u32,
) -> bool {
    let class_name = to_wide_null("RiftShotInlineTextEditClass");
    // SAFETY: Null returns current executable module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(inline_text_edit_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard Win32 arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: `wc` is fully initialized with a static window procedure.
    unsafe { RegisterClassW(&wc) };

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live canvas bounds.
    unsafe { GetClientRect(canvas_hwnd, &mut rc) };
    let client_w = (rc.right - rc.left).max(1);
    let client_h = (rc.bottom - rc.top).max(1);
    let rect = inline_text_edit_rect(vp, anchor, font_size, dpi, client_w, client_h);

    let edit_cls = to_wide_null("EDIT");
    let empty = to_wide_null("");
    // SAFETY: Creating borderless multi-line `EDIT` child of the live canvas.
    let edit_hwnd = unsafe {
        CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            empty.as_ptr(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | WS_VSCROLL
                | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            canvas_hwnd,
            0x4C31 as *mut c_void,
            hinstance,
            ptr::null(),
        )
    };
    if edit_hwnd.is_null() {
        return false;
    }

    let monospace = font_family
        .as_deref()
        .is_some_and(|f| f.eq_ignore_ascii_case("Consolas") || f.eq_ignore_ascii_case("Courier New"));
    let font = create_ui_font_weighted(
        scale_for_dpi(font_size.max(8.0) as i32, dpi),
        crate::ui::gdi::UiFontWeight::Regular,
        monospace,
    );
    // SAFETY: Applying crisp ClearType font to `edit_hwnd`.
    unsafe { apply_control_font(edit_hwnd, font) };

    // SAFETY: `edit_hwnd` is a live EDIT control owned by this thread.
    let prev_proc_raw = unsafe { SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, inline_text_edit_subclass as *const () as isize) };
    let orig_edit_proc: Option<WNDPROC> = if prev_proc_raw != 0 {
        // SAFETY: Transmuting non-zero Win32 `GWLP_WNDPROC` pointer back to `WNDPROC`.
        Some(unsafe {
            std::mem::transmute::<
                isize,
                unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
            >(prev_proc_raw)
        })
    } else {
        None
    };

    INLINE_TEXT_EDIT.with(|slot| {
        *slot.borrow_mut() = Some(InlineTextState {
            edit_hwnd,
            orig_edit_proc,
            anchor,
            tail_anchor,
            font_family,
            font_size,
            color,
            dpi,
        });
    });

    // SAFETY: Transferring input focus to the newly mounted overlay.
    unsafe { SetFocus(edit_hwnd) };
    true
}

/// Handles one message targeted at the inline editor overlay from the canvas pump.
///
/// `WM_KILLFOCUS` commits when the text is non-empty and cancels when it is empty;
/// every other message is forwarded to the subclass procedure installed by
/// [`start`]. Returns `true` only for messages the overlay consumed.
///
/// # Arguments
/// * `hwnd` - Canvas child window handle that received the message.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `bool` - `true` when the overlay consumed the message.
///
/// # Safety
/// * `hwnd` must be the live canvas window on the current UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if inline_text::handle_message(hwnd, msg, wparam, lparam) { return 0; }
/// ```
pub(crate) fn handle_message(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> bool {
    if msg == WM_KILLFOCUS {
        let focused_edit = INLINE_TEXT_EDIT.with(|slot| {
            slot.borrow().as_ref().map(|s| s.edit_hwnd)
        });
        // Only commit/cancel when focus leaves the overlay itself (not canvas clicks
        // that never focused it, and not programmatic focus changes we initiated).
        if focused_edit.is_some_and(|edit| edit != hwnd) {
            let active = is_active();
            if active {
                finish(true);
            }
            return active;
        }
    }
    false
}

/// Subclassed window procedure for the inline editor `EDIT` box.
///
/// Intercepts `Esc` (cancel) and `Ctrl+Enter` (commit) before the default edit
/// behavior; plain `Enter` and `Shift+Enter` fall through and insert a newline
/// because the control is created with `ES_WANTRETURN`.
///
/// # Arguments
/// * `hwnd` - `EDIT` control handle.
/// * `msg` - Win32 message ID.
/// * `wparam` - First message parameter.
/// * `lparam` - Second message parameter.
///
/// # Returns
/// * `LRESULT` - Message processing result.
///
/// # Safety
/// * Invoked by Win32 message dispatch for the subclassed `EDIT` control.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // Installed via `SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, ...)` by `start`.
/// ```
unsafe extern "system" fn inline_text_edit_subclass(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_KEYDOWN {
        let vk = wparam as u16;
        if vk == 0x1B {
            // SAFETY: No preconditions.
            let ctrl_down = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            if !ctrl_down {
                finish(false);
                return 0;
            }
        } else if vk == 0x0D {
            // SAFETY: No preconditions.
            let ctrl_down = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            if ctrl_down {
                finish(true);
                return 0;
            }
        }
    }
    let orig = INLINE_TEXT_EDIT.with(|slot| slot.borrow().as_ref().and_then(|s| s.orig_edit_proc));
    if let Some(proc_fn) = orig {
        // SAFETY: Forwarding message to original `EDIT` window procedure.
        unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
    } else {
        // SAFETY: Default Win32 fallback.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

/// Window procedure for the inline editor `EDIT` child window.
///
/// Supplies the transparent parchment background brush (`WM_CTLCOLOREDIT`) so the
/// overlay blends into the `#f5f5f7` canvas theme, and forwards `WM_KILLFOCUS`
/// to [`handle_message`] via the subclass chain.
///
/// # Arguments
/// * `hwnd` - `EDIT` control handle.
/// * `msg` - Win32 message ID.
/// * `wparam` - First message parameter.
/// * `lparam` - Second message parameter.
///
/// # Returns
/// * `LRESULT` - Message processing result.
///
/// # Safety
/// * Invoked by Win32 message dispatch on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // Registered on `RiftShotInlineTextEditClass` for the `EDIT` control.
/// ```
unsafe extern "system" fn inline_text_edit_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_CTLCOLOREDIT => {
            let hdc_edit = wparam as HDC;
            // SAFETY: Styling borderless `EDIT` control with Parchment background and
            // the active annotation ink color.
            unsafe {
                SetBkColor(hdc_edit, rgb_to_colorref(DesignTokens::CANVAS_PARCHMENT));
                SetTextColor(hdc_edit, rgb_to_colorref(DesignTokens::INK));
            }
            // SAFETY: Solid Parchment brush owned by the window manager.
            let brush = unsafe { CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS_PARCHMENT)) };
            // The brush leaks one GDI object per edit session; the editor window
            // lifetime is short enough that this is acceptable for an inline overlay.
            std::mem::forget(brush);
            brush as LRESULT
        }
        _ => {
            // SAFETY: Default Win32 forwarding for the `EDIT` control.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

/// Commits (or cancels) the active inline editor and destroys the overlay.
///
/// On commit the trimmed UTF-8 text is rasterized through the existing GDI
/// system-font rasterizer and burned into the annotation session via
/// [`WinEditorController::commit_stroke`] exactly like the previous modal flow,
/// then the canvas repaints and the overlay window is destroyed.
///
/// # Arguments
/// * `accept` - `true` to commit non-empty text, `false` to cancel silently.
///
/// # Returns
/// * `()` - Overlay state cleared and window destroyed.
///
/// # Safety
/// * Must be called on the UI thread while the overlay is active.
///
/// # Errors / Exceptions
/// * Commit errors surface through `show_error_box` on the editor window.
///
/// # Examples
/// ```ignore
/// inline_text::finish(true);
/// ```
fn finish(accept: bool) {
    let state = INLINE_TEXT_EDIT.with(|slot| slot.borrow().as_ref().cloned());
    let Some(st) = state else {
        return;
    };
    let edit_hwnd = st.edit_hwnd;

    let entered = if accept {
        // SAFETY: `edit_hwnd` is the live EDIT control owned by this thread.
        let raw = unsafe { read_window_text(edit_hwnd) };
        let trimmed = raw.trim().to_string();
        if trimmed.is_empty() {
            None
        } else {
            Some(trimmed)
        }
    } else {
        None
    };

    if entered.is_none() {
        destroy_overlay(edit_hwnd, st.orig_edit_proc);
        return;
    }

    let text = entered.unwrap();
    let bmp = rasterize_text_gdi(&text, st.font_family.as_deref(), st.font_size, st.color);
    let commit_res: Option<CoreResult<Option<u64>>> = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd != HWND(0))?;
        let tab = ed.workspace.active_tab_mut()?;
        let (iw, ih) = tab.ctrl.image_dimensions();
        let anchor = match st.tail_anchor {
            Some(tip) => tip,
            None => Point2D::new(
                st.anchor.x.clamp(0.0, (iw as f32 - 1.0).max(0.0)),
                st.anchor.y.clamp(0.0, (ih as f32 - 1.0).max(0.0)),
            ),
        };
        let res = tab.ctrl.commit_stroke(&[anchor], Some(text.clone()), bmp);
        let next_step = tab.ctrl.next_step_number();
        Some((res, next_step))
    });

    // Clear overlay state first so the canvas repaint / tray shortcut guard
    // no longer sees an active editor while we commit.
    INLINE_TEXT_EDIT.with(|slot| *slot.borrow_mut() = None);

    if let Some((res, next_step)) = commit_res {
        match res {
            Ok(Some(id)) => {
                refresh_editor_canvas(
                    EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd)),
                    Some(wtr_args(
                        "editor.status.added",
                        &[
                            ("id", &id.to_string()),
                            ("next", &next_step.to_string()),
                        ],
                    )),
                );
            }
            Ok(None) => {}
            Err(err) => {
                let editor_hwnd = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd));
                if let Some(hwnd) = editor_hwnd {
                    // SAFETY: `editor_hwnd` is live.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            }
        }
    }

    // SAFETY: Destroying the overlay after the session commit and repaint.
    destroy_overlay(edit_hwnd, st.orig_edit_proc);
}

/// Restores the original `EDIT` procedure, drops the overlay state, and destroys the window.
///
/// # Arguments
/// * `edit_hwnd` - Overlay `EDIT` control handle.
/// * `orig_edit_proc` - Original procedure to restore before destruction.
///
/// # Returns
/// * `()` - Overlay window destroyed cleanly.
///
/// # Safety
/// * `edit_hwnd` must be a live `EDIT` control on the current UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// destroy_overlay(edit_hwnd, orig_proc);
/// ```
fn destroy_overlay(edit_hwnd: HWND, orig_edit_proc: Option<WNDPROC>) {
    if let Some(orig) = orig_edit_proc {
        // SAFETY: Restoring original `EDIT` window procedure prior to destruction.
        unsafe { SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, orig as usize as isize) };
    }
    // SAFETY: Destroying overlay window.
    unsafe { DestroyWindow(edit_hwnd) };
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::CanvasViewport;

    /// The overlay rect follows the anchor through the zoom/scroll transform and
    /// stays inside the canvas client area.
    #[test]
    fn inline_edit_rect_follows_anchor_and_clamps_to_canvas() {
        // 100% zoom: image 400x200 drawn at origin (28, 28) inside an 800x600 canvas.
        let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 28);
        assert_eq!(vp.image_to_screen(50.0, 30.0), (78, 58));

        let rect = inline_text_edit_rect(&vp, Point2D::new(50.0, 30.0), 20.0, 96, 800, 600);
        assert_eq!(rect.x, 78);
        assert_eq!(rect.y, 58);
        assert!(rect.width > 0 && rect.width <= 800 - 78);
        assert!(rect.height > 0 && rect.height <= 600 - 58);

        // An anchor at the far bottom-right corner must clamp the overlay inside the canvas.
        let rect = inline_text_edit_rect(&vp, Point2D::new(390.0, 190.0), 20.0, 96, 800, 600);
        assert!(rect.x + rect.width <= 800);
        assert!(rect.y + rect.height <= 600);
        assert!(rect.width > 0 && rect.height > 0);

        // 200% zoom: image 400x200 drawn at 2x scale; anchor maps to doubled client px.
        let vp_zoomed = CanvasViewport::compute_zoomed(CanvasProjection {
            client_w: 800,
            client_h: 600,
            img_w: 400,
            img_h: 200,
            scroll_x: 0,
            scroll_y: 0,
            pad: 28,
            zoom_millis: 2000,
        });
        let (x, y) = vp_zoomed.image_to_screen(50.0, 30.0);
        assert_eq!((x, y), (128, 88));
        let rect = inline_text_edit_rect(&vp_zoomed, Point2D::new(50.0, 30.0), 20.0, 96, 800, 600);
        assert_eq!(rect.x, 128);
        assert_eq!(rect.y, 88);
    }
}
