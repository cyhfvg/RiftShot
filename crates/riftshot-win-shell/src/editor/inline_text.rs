//! In-canvas inline WYSIWYG multi-line text editor overlay (`FEAT-03` Phase 1, Windows).
//!
//! Clicking the canvas with the `Text` or `Callout` tool mounts a borderless multi-line
//! `EDIT` child window of the canvas at the click point instead of opening a modal prompt.
//! `Enter` inserts a newline, `Esc` cancels, `Ctrl+Enter` commits, and losing focus commits
//! non-empty text (an empty box is cancelled). Focus loss finishes IME composition, then posts
//! the commit so the `EDIT` window is not destroyed inside `WM_KILLFOCUS`. An accepted commit
//! also finishes IME composition before reading, so a tab switch, close, copy, or save keeps
//! unconfirmed Chinese or Japanese input. On commit the text is read while the subclass still
//! forwards `WM_GETTEXT` to the original `EDIT` procedure,
//! then rasterized with the GDI system-font rasterizer and burned into the annotation session.
//! A failed raster still commits the string so the core stroke font can draw it.
//! If completing the IME leaves the `EDIT` caption unchanged, the unfinished composition
//! string is kept and written onto the tab that owned the overlay.

use std::cell::{Cell, RefCell};
use std::ptr;

use riftshot_core::annotate::Point2D;
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    CreateSolidBrush, DeleteObject, HBRUSH, HDC, HFONT, ScreenToClient, SetBkColor, SetTextColor,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, SetFocus, VK_CONTROL};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CallWindowProcW, CreateWindowExW, DefWindowProcW, DestroyWindow, ES_AUTOVSCROLL, ES_MULTILINE,
    ES_WANTRETURN, GA_ROOT, GWLP_USERDATA, GWLP_WNDPROC, GetAncestor, GetClientRect,
    GetWindowLongPtrW, GetWindowRect, PostMessageW, SWP_NOMOVE, SWP_NOZORDER, SendMessageW,
    SetWindowLongPtrW, SetWindowPos, WM_APP, WS_CHILD, WS_TABSTOP, WS_VISIBLE,
};

use super::WinEditorTool;
use super::inline_text_ime::{
    cache_inline_ime_composition, clear_inline_ime_composition, complete_ime_composition,
    finish_inline_ime_composition, flush_inline_edit_messages, preserve_inline_ime_composition,
    read_inline_edit_commit_text, snapshot_inline_edit_caption, snapshot_inline_ime_start_caption,
};
use super::win32::{EDITOR, show_error_box};
use super::win32_actions::refresh_editor_canvas;
use crate::modern_ui::DesignTokens;
use crate::screen::to_wide_null;
use crate::state::wtr_args;
use crate::ui::gdi::rasterize_text_gdi;
use crate::ui::gdi::{UiFontWeight, apply_control_font, create_ui_font_weighted};
use crate::ui::{CanvasViewport, UiRect, rgb_to_colorref, scale_for_dpi};

/// Canvas client width of the inline editor at 96 DPI.
pub(crate) const INLINE_EDIT_BASE_W_96: i32 = 240;

/// Canvas client height of the inline editor at 96 DPI.
pub(crate) const INLINE_EDIT_BASE_H_96: i32 = 96;

/// Virtual key code for `Escape`.
const VK_ESCAPE: u16 = 0x1B;

/// Virtual key code for `Enter`.
const VK_RETURN: u16 = 0x0D;

/// Posted to the editor window after focus loss so the overlay is committed outside `WM_KILLFOCUS`.
pub(crate) const WM_INLINE_TEXT_COMMIT: u32 = WM_APP + 30;

thread_local! {
    // Single active inline editor overlay, if the user is currently typing on the canvas.
    static INLINE_TEXT_EDIT: RefCell<Option<InlineTextState>> = const { RefCell::new(None) };
    // Prevents `WM_KILLFOCUS` re-entry while the original `EDIT` procedure runs.
    static INLINE_KILLFOCUS_GUARD: Cell<bool> = const { Cell::new(false) };
    // Blocks a nested commit while IME messages are flushed for the live overlay.
    static INLINE_FINISHING: Cell<bool> = const { Cell::new(false) };
}

/// Everything the inline editor needs to mount one text or callout annotation.
pub(crate) struct InlineTextSpec {
    /// Annotation anchor in image pixel space.
    pub anchor: Point2D,
    /// `Some(tip)` for `Callout` (tail pointer tip), `None` for `Text`.
    pub tail_anchor: Option<Point2D>,
    /// Active font family (`None` = system default).
    pub font_family: Option<String>,
    /// Active font size in image pixels.
    pub font_size: f32,
    /// Active annotation text color.
    pub color: RgbaColor,
    /// Effective DPI of the editor window.
    pub dpi: u32,
    /// Existing annotation to rewrite, or `None` when creating a new text/callout.
    pub editing_id: Option<u64>,
    /// Prefill text when re-editing an existing annotation.
    pub initial_text: Option<String>,
    /// Minimum overlay width in image pixels when re-editing an existing annotation.
    pub min_width: f32,
    /// Minimum overlay height in image pixels when re-editing an existing annotation.
    pub min_height: f32,
}

/// Window procedure signature shared by the `EDIT` control and its subclass.
type EditProc = unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT;

/// Live state of one inline text editor overlay mounted on the annotation canvas.
struct InlineTextState {
    /// The child `EDIT` control handle.
    edit_hwnd: HWND,
    /// Original `EDIT` window procedure restored before destruction.
    orig_edit_proc: Option<EditProc>,
    /// Annotation anchor in image pixel space.
    anchor: Point2D,
    /// `Some(tip)` for `Callout` (tail pointer tip), `None` for `Text`.
    tail_anchor: Option<Point2D>,
    /// Active font family.
    font_family: Option<String>,
    /// Active font size in image pixels.
    font_size: f32,
    /// Active annotation ink color.
    color: RgbaColor,
    /// Owned GDI font applied to the `EDIT` control (deleted on teardown).
    font: HFONT,
    /// Cached solid parchment brush returned by `WM_CTLCOLOREDIT` (deleted on teardown).
    bg_brush: HBRUSH,
    /// Existing annotation rewritten on commit, if this overlay is re-editing.
    editing_id: Option<u64>,
    /// Workspace tab that owned the overlay when typing started.
    tab_index: usize,
}

/// Returns whether an inline text editor overlay is currently mounted on the canvas.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` while the overlay owns input focus.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if crate::editor::inline_text::is_active() { return 0; }
/// ```
#[must_use]
pub(crate) fn is_active() -> bool {
    INLINE_TEXT_EDIT.with(|slot| slot.borrow().is_some())
}

/// Commits the active inline editor when one is mounted.
///
/// Tab switches, closes, and exports must land the typed string on the current
/// tab before the workspace or window changes. [`finish`] completes any unfinished
/// IME composition, flushes the result into the `EDIT`, and keeps the composition
/// string when the caption is still unchanged, so unconfirmed Chinese or Japanese
/// input stays on the tab that owned the overlay. A missing overlay is a no-op.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Commits non-empty text, or leaves the canvas unchanged when idle.
///
/// # Errors / Exceptions
/// * Commit errors surface through `show_error_box` on the editor window.
///
/// # Examples
/// ```ignore
/// crate::editor::inline_text::commit_if_active();
/// ```
pub(crate) fn commit_if_active() {
    if is_active() {
        finish(true);
    }
}

/// Computes the canvas-client rectangle the inline editor occupies for `anchor`.
///
/// The overlay starts at the anchor and is clamped inside the canvas client area, so the
/// native caret can never be pushed outside the visible canvas.
///
/// # Arguments
/// * `vp` - Active canvas viewport (zoom + scroll transform).
/// * `anchor` - Annotation anchor in image pixel space.
/// * `font_size` - Active text font size in image pixels (drives the minimum box height).
/// * `dpi` - Effective DPI of the editor window.
/// * `client_w` - Canvas client width in pixels.
/// * `client_h` - Canvas client height in pixels.
///
/// # Returns
/// * [`UiRect`] - Overlay rectangle in canvas client coordinates.
///
/// # Errors / Exceptions
/// * None. Infallible translation and clamping.
///
/// # Examples
/// ```ignore
/// let rect = inline_text_edit_rect(&vp, Point2D::new(50.0, 30.0), 20.0, 96, 800, 600);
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
    let base_w = scale_for_dpi(INLINE_EDIT_BASE_W_96, dpi);
    let line_h = scale_for_dpi(font_size.max(8.0) as i32, dpi).max(16);
    let base_h = scale_for_dpi(INLINE_EDIT_BASE_H_96, dpi).max(line_h * 3);
    UiRect::new(
        x,
        y,
        (client_w - x).max(base_w / 2).min(base_w),
        (client_h - y).max(line_h * 2).min(base_h),
    )
}

/// Grows the inline `EDIT` control so prefilled multiline text is fully visible.
///
/// # Arguments
/// * `edit_hwnd` - Live `EDIT` child window.
/// * `canvas_hwnd` - Parent canvas used to clamp the overlay inside the client area.
/// * `display_px` - Font size in canvas client pixels after zoom.
///
/// # Returns
/// * `()` - Resizes the control in place when the laid-out line count needs more height.
///
/// # Errors / Exceptions
/// * None. A failed `GetWindowRect` leaves the original size unchanged.
///
/// # Examples
/// ```ignore
/// fit_inline_edit_to_text(edit_hwnd, canvas_hwnd, 20);
/// ```
fn fit_inline_edit_to_text(edit_hwnd: HWND, canvas_hwnd: HWND, display_px: i32) {
    const EM_GETLINECOUNT: u32 = 0x00BA;
    // SAFETY: `edit_hwnd` is a live multiline `EDIT` control on this thread.
    let lines = unsafe { SendMessageW(edit_hwnd, EM_GETLINECOUNT, 0, 0) }.max(1) as i32;
    let line_h = display_px.max(16);
    let needed_h = (lines * line_h + 8).max(line_h * 2);
    let mut edit_rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    let mut canvas_rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live window rectangles for the overlay and its canvas parent.
    unsafe {
        if GetWindowRect(edit_hwnd, &mut edit_rc) == 0 {
            return;
        }
        GetClientRect(canvas_hwnd, &mut canvas_rc);
    }
    let mut origin = POINT {
        x: edit_rc.left,
        y: edit_rc.top,
    };
    // SAFETY: Converting the overlay origin from screen space into canvas client coordinates.
    unsafe {
        ScreenToClient(canvas_hwnd, &mut origin);
    }
    let cur_h = (edit_rc.bottom - edit_rc.top).max(1);
    let max_h = (canvas_rc.bottom - origin.y).max(1);
    let next_h = needed_h.min(max_h).max(cur_h.min(max_h));
    if next_h == cur_h {
        return;
    }
    // SAFETY: Resizing the live overlay without moving it or changing Z-order.
    unsafe {
        SetWindowPos(
            edit_hwnd,
            std::ptr::null_mut(),
            0,
            0,
            (edit_rc.right - edit_rc.left).max(1),
            next_h,
            SWP_NOMOVE | SWP_NOZORDER,
        );
    }
}

/// Mounts the inline multi-line text editor overlay at `anchor` on the canvas.
///
/// Creates a borderless `EDIT` child window of `canvas_hwnd`, applies the active font,
/// subclasses it for `Esc` / `Ctrl+Enter` / focus-loss handling, and transfers focus.
///
/// # Arguments
/// * `canvas_hwnd` - Canvas child window that parents the overlay.
/// * `vp` - Active canvas viewport used to translate the anchor.
/// * `spec` - Anchor, callout tail tip, font, ink color and DPI for this annotation.
///
/// # Returns
/// * `bool` - `true` when the overlay was created and focused.
///
/// # Safety
/// * `canvas_hwnd` must be a live canvas window on the current UI thread.
///
/// # Errors / Exceptions
/// * None. Creation failures simply leave no overlay active.
///
/// # Examples
/// ```ignore
/// // SAFETY: `canvas_hwnd` is the live canvas child window on the UI thread.
/// inline_text::start(canvas_hwnd, &vp, spec);
/// ```
pub(crate) fn start(canvas_hwnd: HWND, vp: &CanvasViewport, spec: InlineTextSpec) -> bool {
    let InlineTextSpec {
        anchor,
        tail_anchor,
        font_family,
        font_size,
        color,
        dpi,
        editing_id,
        initial_text,
        min_width,
        min_height,
    } = spec;
    if is_active() {
        finish(true);
    }
    clear_inline_ime_composition();
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live canvas bounds.
    unsafe { GetClientRect(canvas_hwnd, &mut rc) };
    let mut rect = inline_text_edit_rect(
        vp,
        anchor,
        font_size,
        dpi,
        (rc.right - rc.left).max(1),
        (rc.bottom - rc.top).max(1),
    );
    if min_width > 1.0 || min_height > 1.0 {
        let zoom = (vp.zoom_millis as f32 / 1000.0).max(0.1);
        rect.width = rect
            .width
            .max((min_width * zoom).round() as i32)
            .min((rc.right - rc.left - rect.x).max(1));
        rect.height = rect
            .height
            .max((min_height * zoom).round() as i32)
            .min((rc.bottom - rc.top - rect.y).max(1));
    }

    // SAFETY: Null returns the current executable module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let edit_cls = to_wide_null("EDIT");
    let empty = to_wide_null("");
    // SAFETY: Creating a borderless multi-line `EDIT` child of the live canvas.
    let edit_hwnd = unsafe {
        CreateWindowExW(
            0,
            edit_cls.as_ptr(),
            empty.as_ptr(),
            WS_CHILD
                | WS_VISIBLE
                | WS_TABSTOP
                | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
            rect.x,
            rect.y,
            rect.width,
            rect.height,
            canvas_hwnd,
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if edit_hwnd.is_null() {
        return false;
    }
    let monospace = font_family.as_deref().is_some_and(|face| {
        face.eq_ignore_ascii_case("Consolas") || face.eq_ignore_ascii_case("Courier New")
    });
    let zoom = (vp.zoom_millis as f32 / 1000.0).max(0.1);
    let display_px = (font_size * zoom).round().max(9.0) as i32;
    let font = create_ui_font_weighted(display_px, UiFontWeight::Regular, monospace);
    // SAFETY: Applying a crisp ClearType font to the live `EDIT` control.
    unsafe { apply_control_font(edit_hwnd, font) };

    if let Some(text) = initial_text.as_deref().filter(|text| !text.is_empty()) {
        let wide = to_wide_null(text);
        // SAFETY: Prefilling the live `EDIT` control with the existing annotation text.
        unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW(edit_hwnd, wide.as_ptr());
        }
        fit_inline_edit_to_text(edit_hwnd, canvas_hwnd, display_px);
    }

    // SAFETY: `edit_hwnd` is a live `EDIT` control owned by this thread.
    let prev = unsafe {
        SetWindowLongPtrW(
            edit_hwnd,
            GWLP_WNDPROC,
            inline_text_edit_subclass as *const () as isize,
        )
    };
    // Keep the original procedure on the window so `WM_GETTEXT` still reaches the `EDIT`
    // control after the thread-local overlay state is cleared during commit.
    // SAFETY: `prev` is the procedure replaced above; `GWLP_USERDATA` is unused by `EDIT`.
    unsafe {
        SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, prev);
    }
    let orig_edit_proc: Option<EditProc> = if prev != 0 {
        // SAFETY: Non-zero `GWLP_WNDPROC` values are valid window procedures.
        Some(unsafe { std::mem::transmute::<isize, EditProc>(prev) })
    } else {
        None
    };

    // SAFETY: Creating one cached solid background brush freed when the inline editor closes.
    let bg_brush = unsafe { CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS_PARCHMENT)) };

    INLINE_TEXT_EDIT.with(|slot| {
        *slot.borrow_mut() = Some(InlineTextState {
            edit_hwnd,
            orig_edit_proc,
            anchor,
            tail_anchor,
            font_family,
            font_size,
            color,
            font,
            bg_brush,
            editing_id,
            tab_index: EDITOR.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .map(|ed| ed.workspace.active_index())
                    .unwrap_or(0)
            }),
        });
    });

    // SAFETY: Transferring input focus to the newly mounted overlay.
    unsafe { SetFocus(edit_hwnd) };
    true
}

/// Styles the inline editor background and ink color for `WM_CTLCOLOREDIT`.
///
/// # Arguments
/// * `hdc` - Device context of the `EDIT` control being painted.
///
/// # Returns
/// * `LRESULT` - Solid parchment brush handle cast to `LRESULT`.
///
/// # Errors / Exceptions
/// * None. GDI failures fall back to the default edit colors.
///
/// # Examples
/// ```ignore
/// if msg == WM_CTLCOLOREDIT && inline_text::is_active() {
///     return inline_text::on_ctl_coloredit(wparam as HDC);
/// }
/// ```
pub(crate) fn on_ctl_coloredit(hdc: HDC) -> LRESULT {
    let (text, brush) = INLINE_TEXT_EDIT.with(|slot| {
        slot.borrow()
            .as_ref()
            .map_or((DesignTokens::INK, ptr::null_mut()), |state| {
                (state.color, state.bg_brush)
            })
    });
    let background = DesignTokens::CANVAS_PARCHMENT;
    // SAFETY: `hdc` belongs to the live `EDIT` control being painted.
    unsafe {
        SetBkColor(hdc, rgb_to_colorref(background));
        SetTextColor(hdc, rgb_to_colorref(text));
    }
    brush as LRESULT
}

/// Subclassed window procedure for the inline editor `EDIT` box.
///
/// Intercepts `Esc` (cancel), `Ctrl+Enter` (commit) and `WM_KILLFOCUS` (commit non-empty text)
/// before delegating every other message to the original `EDIT` procedure.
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
    if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN {
        let vk = wparam as u16;
        if vk == VK_ESCAPE {
            finish(false);
            return 0;
        }
        if vk == VK_RETURN {
            // SAFETY: `GetKeyState` has no preconditions.
            let ctrl_down = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            if ctrl_down {
                finish(true);
                return 0;
            }
        }
    } else if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_IME_COMPOSITION
        || msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_IME_STARTCOMPOSITION
    {
        if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_IME_STARTCOMPOSITION {
            snapshot_inline_ime_start_caption(hwnd);
        }
        let orig = subclass_orig_proc(hwnd);
        let result = if let Some(proc_fn) = orig {
            // SAFETY: `proc_fn` is the original `EDIT` procedure captured when the overlay started.
            unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
        } else {
            // SAFETY: No original procedure was stored; `DefWindowProcW` is the Win32 fallback.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        };
        cache_inline_ime_composition(hwnd);
        return result;
    } else if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_IME_ENDCOMPOSITION {
        let orig = subclass_orig_proc(hwnd);
        let result = if let Some(proc_fn) = orig {
            // SAFETY: `proc_fn` is the original `EDIT` procedure captured when the overlay started.
            unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
        } else {
            // SAFETY: No original procedure was stored; `DefWindowProcW` is the Win32 fallback.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        };
        finish_inline_ime_composition(hwnd);
        return result;
    } else if msg == windows_sys::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS {
        let is_overlay = INLINE_TEXT_EDIT.with(|slot| {
            slot.borrow()
                .as_ref()
                .is_some_and(|state| state.edit_hwnd == hwnd)
        });
        if is_overlay {
            if INLINE_FINISHING.with(Cell::get) {
                let orig = subclass_orig_proc(hwnd);
                return if let Some(proc_fn) = orig {
                    // SAFETY: `proc_fn` is the original `EDIT` procedure captured when the overlay started.
                    unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
                } else {
                    // SAFETY: No original procedure was stored; `DefWindowProcW` is the Win32 fallback.
                    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
                };
            }
            let reentered = INLINE_KILLFOCUS_GUARD.with(|guard| {
                if guard.get() {
                    true
                } else {
                    guard.set(true);
                    false
                }
            });
            if !reentered {
                preserve_inline_ime_composition(hwnd);
                snapshot_inline_edit_caption(hwnd);
            }
            let orig = subclass_orig_proc(hwnd);
            // Forward `WM_KILLFOCUS` so the `EDIT` control flushes its buffer before the
            // deferred commit reads the text. Destruction happens in `WM_INLINE_TEXT_COMMIT`.
            let result = if let Some(proc_fn) = orig {
                // SAFETY: `proc_fn` is the original `EDIT` procedure captured when the overlay started.
                unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
            } else {
                // SAFETY: No original procedure was stored; `DefWindowProcW` is the Win32 fallback.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            };
            if !reentered {
                complete_ime_composition(hwnd);
                flush_inline_edit_messages(hwnd);
                schedule_inline_text_commit(hwnd);
                INLINE_KILLFOCUS_GUARD.with(|guard| guard.set(false));
            }
            return result;
        }
    }
    if let Some(proc_fn) = subclass_orig_proc(hwnd) {
        // SAFETY: Forwarding the message to the original `EDIT` window procedure.
        unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
    } else {
        // SAFETY: Default Win32 fallback.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }
}

/// Returns the original `EDIT` procedure saved for `hwnd`.
///
/// Prefers `GWLP_USERDATA`, which stays valid after the thread-local overlay state is
/// cleared, then falls back to the live inline-editor slot.
///
/// # Arguments
/// * `hwnd` - Subclassed inline `EDIT` control.
///
/// # Returns
/// * `Option<EditProc>` - Original procedure, or `None` when neither store has one.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if let Some(proc_fn) = subclass_orig_proc(edit_hwnd) {
///     CallWindowProcW(Some(proc_fn), edit_hwnd, msg, wparam, lparam);
/// }
/// ```
fn subclass_orig_proc(hwnd: HWND) -> Option<EditProc> {
    // SAFETY: `hwnd` is the subclassed `EDIT` control currently dispatching a message.
    let stored = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) };
    if stored != 0 {
        // SAFETY: Non-zero `GWLP_USERDATA` is the original `EDIT` procedure saved at subclassing.
        return Some(unsafe { std::mem::transmute::<isize, EditProc>(stored) });
    }
    INLINE_TEXT_EDIT.with(|slot| slot.borrow().as_ref().and_then(|s| s.orig_edit_proc))
}

/// Queues [`finish`] on the editor window so the overlay is not destroyed inside `WM_KILLFOCUS`.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that lost focus.
///
/// # Returns
/// * `()` - Posts [`WM_INLINE_TEXT_COMMIT`] when the editor root window can be resolved.
///
/// # Safety
/// * `edit_hwnd` must be a live window. `GetAncestor` and `PostMessageW` are thread-safe for
///   windows created on this thread.
///
/// # Errors / Exceptions
/// * None. A missing root window leaves the overlay in place until the next commit or cancel.
///
/// # Examples
/// ```ignore
/// schedule_inline_text_commit(edit_hwnd);
/// ```
fn schedule_inline_text_commit(edit_hwnd: HWND) {
    // SAFETY: The inline editor is a descendant of the top-level editor window.
    let root = unsafe { GetAncestor(edit_hwnd, GA_ROOT) };
    let editor_hwnd = if root.is_null() {
        EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd))
    } else {
        Some(root)
    };
    if let Some(hwnd) = editor_hwnd.filter(|hwnd| !hwnd.is_null()) {
        // SAFETY: `hwnd` is the live editor window on this thread.
        unsafe {
            PostMessageW(hwnd, WM_INLINE_TEXT_COMMIT, 0, 0);
        }
    }
}

/// Commits (or cancels) the active inline editor and destroys the overlay.
///
/// An accepted commit first completes any unfinished IME composition, then reads the
/// typed string before the thread-local overlay slot is cleared. If the `EDIT` caption
/// still lags the composition, the unfinished IME string is kept. `GetWindowText`
/// sends `WM_GETTEXT` through the subclass, and that subclass must still reach the original
/// `EDIT` procedure or the caption is empty and the annotation is dropped. The annotation
/// is written onto the tab that owned the overlay.
///
/// # Arguments
/// * `accept` - `true` to commit non-empty text, `false` to cancel silently.
///
/// # Returns
/// * `()` - Overlay state cleared and window destroyed.
///
/// # Safety
/// * Must be called on the UI thread while the overlay may be active.
///
/// # Errors / Exceptions
/// * Commit errors surface through `show_error_box` on the editor window.
///
/// # Examples
/// ```ignore
/// inline_text::finish(true);
/// ```
pub(crate) fn finish(accept: bool) {
    if INLINE_FINISHING.with(Cell::get) {
        return;
    }
    INLINE_FINISHING.with(|flag| flag.set(true));
    let entered = if accept {
        let edit_hwnd =
            INLINE_TEXT_EDIT.with(|slot| slot.borrow().as_ref().map(|state| state.edit_hwnd));
        match edit_hwnd.filter(|hwnd| !hwnd.is_null()) {
            Some(hwnd) => {
                // Tab switch, close, copy, and save can commit while the overlay still
                // owns an unfinished IME composition. Complete it, flush the result into
                // the `EDIT`, and keep the composition string if the caption is unchanged.
                let raw = read_inline_edit_commit_text(hwnd);
                let trimmed = raw.trim().to_string();
                if trimmed.is_empty() {
                    None
                } else {
                    Some(trimmed)
                }
            }
            None => None,
        }
    } else {
        None
    };

    let state = INLINE_TEXT_EDIT.with(|slot| slot.borrow_mut().take());
    let Some(st) = state else {
        INLINE_FINISHING.with(|flag| flag.set(false));
        return;
    };
    let edit_hwnd = st.edit_hwnd;

    if let Some(text) = entered {
        // `None` still commits: the core stroke font draws the string when GDI rasterization fails.
        let bmp = rasterize_text_gdi(&text, st.font_family.as_deref(), st.font_size, st.color);
        let kind_tool = if st.tail_anchor.is_some() {
            WinEditorTool::Callout
        } else {
            WinEditorTool::Text
        };
        let commit_res: Option<(CoreResult<Option<u64>>, u32)> = EDITOR.with(|slot| {
            let mut guard = slot.borrow_mut();
            let ed = guard.as_mut().filter(|e| !e.hwnd.is_null())?;
            let tab = ed.workspace.tab_mut(st.tab_index)?;
            let (iw, ih) = tab.ctrl.image_dimensions();
            let bubble = super::clamp_draw_point(st.anchor.x, st.anchor.y, iw, ih);
            // Focus loss can land after the user already switched tools. Commit as text or
            // callout, then restore the tool the click selected.
            let prev_tool = tab.ctrl.tool();
            tab.ctrl.set_tool(kind_tool);
            let res = if let Some(id) = st.editing_id {
                tab.ctrl
                    .rewrite_text_annotation(
                        id,
                        text,
                        st.font_family.clone(),
                        st.font_size,
                        st.color,
                        bmp,
                    )
                    .map(|updated| updated.then_some(id))
            } else if let Some(tip) = st.tail_anchor {
                tab.ctrl.commit_stroke(&[tip, bubble], Some(text), bmp)
            } else {
                tab.ctrl.commit_stroke(&[bubble], Some(text), bmp)
            };
            tab.ctrl.set_tool(prev_tool);
            let next_step = tab.ctrl.next_step_number();
            Some((res, next_step))
        });

        if let Some((res, next_step)) = commit_res {
            let editor_hwnd = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd));
            match res {
                Ok(Some(id)) => {
                    if let Some(hwnd) = editor_hwnd {
                        refresh_editor_canvas(
                            hwnd,
                            Some(wtr_args(
                                "editor.status.added",
                                &[("id", &id.to_string()), ("next", &next_step.to_string())],
                            )),
                        );
                    }
                }
                Ok(None) => {}
                Err(err) => {
                    if let Some(hwnd) = editor_hwnd {
                        // SAFETY: `hwnd` is the live editor window handle.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
        }
    }

    if let Some(orig) = st.orig_edit_proc {
        // SAFETY: Restoring the original `EDIT` procedure prior to destruction.
        unsafe {
            SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, orig as usize as isize);
            SetWindowLongPtrW(edit_hwnd, GWLP_USERDATA, 0);
        }
    }
    let canvas_hwnd = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.canvas_hwnd));
    // SAFETY: Destroying the overlay window before releasing GDI objects it referenced.
    unsafe {
        DestroyWindow(edit_hwnd);
        if !st.font.is_null() {
            DeleteObject(st.font);
        }
        if !st.bg_brush.is_null() {
            DeleteObject(st.bg_brush);
        }
        if let Some(ch) = canvas_hwnd
            && !ch.is_null()
        {
            SetFocus(ch);
        }
    }
    clear_inline_ime_composition();
    INLINE_FINISHING.with(|flag| flag.set(false));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::CanvasProjection;

    /// The overlay rect follows the anchor through the zoom/scroll transform and
    /// stays inside the canvas client area.
    #[test]
    fn inline_edit_rect_follows_anchor_and_clamps_to_canvas() {
        // 100% zoom: a 400x200 image fits inside the 800x600 canvas and is centered at (200, 200).
        let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 28);
        assert_eq!(vp.image_to_screen(50.0, 30.0), (250, 230));

        let rect = inline_text_edit_rect(&vp, Point2D::new(50.0, 30.0), 20.0, 96, 800, 600);
        assert_eq!((rect.x, rect.y), (250, 230));
        assert!(rect.width > 0 && rect.x + rect.width <= 800);
        assert!(rect.height > 0 && rect.y + rect.height <= 600);

        // An anchor at the far bottom-right corner must clamp the overlay inside the canvas.
        let rect = inline_text_edit_rect(&vp, Point2D::new(390.0, 190.0), 20.0, 96, 800, 600);
        assert!(rect.x + rect.width <= 800);
        assert!(rect.y + rect.height <= 600);
        assert!(rect.width > 0 && rect.height > 0);

        // 200% zoom: the image is 800x400, so it overflows horizontally (origin 28) and
        // stays vertically centered (origin 100).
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
        assert_eq!(vp_zoomed.image_to_screen(50.0, 30.0), (128, 160));
        let rect = inline_text_edit_rect(&vp_zoomed, Point2D::new(50.0, 30.0), 20.0, 96, 800, 600);
        assert_eq!((rect.x, rect.y), (128, 160));
    }
}
