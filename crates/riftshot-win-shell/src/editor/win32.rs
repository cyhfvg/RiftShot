//! Single-instance multi-tab Win32 modern Editor window lifecycle, live `i18n` refresh, and top-level window procedure.

pub use crate::ui::gdi::show_error_box;

use std::cell::RefCell;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::annotate::Point2D;
use riftshot_core::image_buf::RgbaImage;
use riftshot_core::settings::ShortcutAction;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DeleteObject, EndPaint, HFONT, InvalidateRect, PAINTSTRUCT, ScreenToClient,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture, SetFocus};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GetAncestor, GetClientRect, IDC_ARROW,
    IDC_CROSS, IsIconic, IsWindow, LoadCursorW, MINMAXINFO, RegisterClassW, SW_RESTORE, SW_SHOW,
    SetForegroundWindow, SetWindowTextW, ShowWindow, WM_CAPTURECHANGED, WM_DESTROY, WM_ERASEBKGND,
    WM_GETMINMAXINFO, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL,
    WM_NCHITTEST, WM_PAINT, WM_SETCURSOR, WM_SIZE, WM_SYSKEYDOWN, WNDCLASSW, WS_CHILD,
    WS_CLIPCHILDREN, WS_CLIPSIBLINGS, WS_HSCROLL, WS_OVERLAPPEDWINDOW, WS_VISIBLE, WS_VSCROLL,
};

use super::tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES};
use super::win32_actions::{
    execute_editor_target, handle_editor_keydown, reorder_editor_tab, switch_editor_tab,
};
use super::win32_canvas::editor_canvas_wnd_proc;
use super::win32_geom::{EditorHitTarget, ModernEditorGeometry, scroll_chrome_wheel};
use super::win32_layout::layout_editor_controls;
use super::win32_paint::paint_modern_editor_bars;
use super::{WinEditorTool, WinEditorWorkspace};
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::{
    WM_MOUSELEAVE_MSG, apply_modern_window_chrome, border_resize_hit, set_interactive_cursor,
    set_resize_cursor, track_mouse_leave,
};
use crate::screen::{rgba_to_bgra, to_wide_null};
use crate::state::{shortcut_badge, wtr_args};
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted, get_window_dpi,
};
use crate::ui::scale_for_dpi;

/// Identifies which toolbar popover dropdown is currently expanded in the Editor window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditorDropdown {
    Stroke,
    LineStyle,
    FontFamily,
    FontSize,
    BeautifyBackdrop,
    BeautifyAspect,
}

/// Complete state for the single shared multi-tab Win32 annotation editor window.
pub(super) struct EditorWindowState {
    pub(super) hwnd: HWND,
    pub(super) canvas_hwnd: HWND,
    pub(super) workspace: WinEditorWorkspace,
    pub(super) geom: ModernEditorGeometry,
    pub(super) ui_font: HFONT,
    pub(super) status_font: HFONT,
    pub(super) dpi: u32,
    pub(super) stroke_idx: usize,
    pub(super) line_style_idx: usize,
    pub(super) font_family_idx: usize,
    pub(super) font_size_idx: usize,
    pub(super) active_dropdown: Option<EditorDropdown>,
    pub(super) hovered: Option<EditorHitTarget>,
    pub(super) pressed: Option<EditorHitTarget>,
    pub(super) status_text: String,
    pub(super) rendered_bgra: std::sync::Arc<Vec<u8>>,
    pub(super) stroke_points: Vec<Point2D>,
    pub(super) dragging_selection: bool,
    /// Index of the panel tab currently being dragged, if a tab-body drag is active.
    pub(super) dragging_tab: Option<usize>,
    /// Pill index the pointer would drop onto. Equal to [`Self::dragging_tab`] until the pointer moves.
    pub(super) drag_tab_target: Option<usize>,
    pub(super) last_select_pt: Point2D,
    pub(super) resizing_handle: Option<riftshot_core::capture_math::ResizeHandle>,
    pub(super) last_resize_pt: Point2D,
    /// True while Space-drag or middle-drag is panning the canvas.
    pub(super) canvas_panning: bool,
    /// Last client X used to compute a pan delta.
    pub(super) pan_last_x: i32,
    /// Last client Y used to compute a pan delta.
    pub(super) pan_last_y: i32,
    /// Hovered image-space coordinate on the canvas (used for the feathered Eraser brush circle).
    pub(super) hover_image_pt: Option<Point2D>,
    /// Resize handle currently under the pointer in Select mode, if any.
    pub(super) hover_handle: Option<riftshot_core::capture_math::ResizeHandle>,
    /// True when the pointer is over a selected annotation's dashed outline.
    pub(super) hover_outline: bool,
    /// Dashed preview of the unselected annotation under the pointer in Select mode.
    pub(super) hover_preview_outline: Option<riftshot_core::annotate::SelectionOutline>,
    /// Click-sized annotation created by the latest canvas click, if any.
    ///
    /// Stores `(tab_id, annotation_id, point, undo_count)` so a double-click can tell whether
    /// that click is still the latest edit on the same tab.
    pub(super) last_click_commit: Option<(u64, u64, Point2D, usize)>,
    /// True after `TrackMouseEvent(TME_LEAVE)` has been armed for `canvas_hwnd`.
    pub(super) tracking_canvas_leave: bool,
    /// True while the compact Beautify drawer is open above the bottom bar.
    pub(super) beautify_drawer_open: bool,
    /// Horizontal scroll of the tab strip in pixels. `0` shows the first tab.
    pub(super) tab_scroll_x: i32,
    /// Horizontal scroll of the single tool row in pixels.
    pub(super) tool_scroll_x: i32,
    /// Horizontal scroll of the single style row in pixels.
    pub(super) style_scroll_x: i32,
}

thread_local! {
    /// Single shared Editor window instance hosting multiple panel tabs.
    pub(super) static EDITOR: RefCell<Option<EditorWindowState>> = const { RefCell::new(None) };
}

/// Maps an optional font family name to its dropdown index (`0` = System Default, `1..` = `WINDOWS_FONT_FAMILIES`).
///
/// # Arguments
/// * `family` - Optional font family name.
///
/// # Returns
/// * `usize` - Matching dropdown index (`0` if `None` or unrecognized).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let idx = font_family_index_for(Some("Consolas"));
/// ```
pub(super) fn font_family_index_for(family: Option<&str>) -> usize {
    let Some(name) = family.map(str::trim).filter(|s| !s.is_empty()) else {
        return 0;
    };
    WINDOWS_FONT_FAMILIES
        .iter()
        .position(|&f| f.eq_ignore_ascii_case(name))
        .map_or(0, |pos| pos + 1)
}

/// Maps a font size in pixels to the nearest index in [`FONT_SIZE_PRESETS`].
///
/// # Arguments
/// * `size` - Character height in pixels.
///
/// # Returns
/// * `usize` - Closest preset index.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let idx = font_size_index_for(20.0);
/// ```
pub(super) fn font_size_index_for(size: f32) -> usize {
    let mut best_idx = 0usize;
    let mut best_diff = f32::MAX;
    for (idx, &preset) in FONT_SIZE_PRESETS.iter().enumerate() {
        let diff = (preset - size).abs();
        if diff < best_diff {
            best_diff = diff;
            best_idx = idx;
        }
    }
    best_idx
}

/// Formats the localized ready status string for the active tool.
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
pub(super) fn format_ready_status(tool: WinEditorTool) -> String {
    wtr_args(
        "editor.status.ready",
        &[
            ("tool", tool.localized_label()),
            ("undo", &shortcut_badge(ShortcutAction::EditorUndo)),
            ("copy", &shortcut_badge(ShortcutAction::EditorCopy)),
        ],
    )
}

/// Formats the localized Editor window caption reflecting active image dimensions and panel tab count.
///
/// # Arguments
/// * `ws` - Active multi-tab [`WinEditorWorkspace`].
///
/// # Returns
/// * `String` - Localized window caption (`RiftShot Editor — W × H px` or `... (N tabs)`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let title = format_editor_title(&ws);
/// ```
pub(super) fn format_editor_title(ws: &WinEditorWorkspace) -> String {
    let tab_count = ws.tabs().len();
    let Some(tab) = ws.active_tab() else {
        return crate::state::wtr("app.name").to_string();
    };
    let (img_w, img_h) = tab.ctrl.image_dimensions();
    if tab_count > 1 {
        wtr_args(
            "editor.window_title_tabs",
            &[
                ("title", &tab.title),
                ("width", &img_w.to_string()),
                ("height", &img_h.to_string()),
                ("index", &(ws.active_index() + 1).to_string()),
                ("total", &tab_count.to_string()),
            ],
        )
    } else {
        wtr_args(
            "editor.window_title",
            &[
                ("width", &img_w.to_string()),
                ("height", &img_h.to_string()),
            ],
        )
    }
}

/// Updates the top-level Win32 Editor window title bar to match the active tab's dimensions and tab count.
///
/// # Arguments
/// * `hwnd` - Live top-level Editor window handle.
///
/// # Returns
/// * `()` - Updates window caption via `SetWindowTextW`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// update_editor_window_title(hwnd);
/// ```
pub(super) fn update_editor_window_title(hwnd: HWND) {
    let title_opt = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|ed| ed.hwnd == hwnd)
            .map(|ed| format_editor_title(&ed.workspace))
    });
    if let Some(title) = title_opt {
        let wide = to_wide_null(&title);
        // SAFETY: Validating live window handle before updating caption text.
        unsafe {
            if IsWindow(hwnd) != 0 {
                SetWindowTextW(hwnd, wide.as_ptr());
            }
        }
    }
}

/// Opens `image` inside the single shared multi-tab Win32 annotation editor window.
///
/// If the Editor window is already open, appends `image` as a new panel tab inside the existing
/// window and focuses it instead of spawning a second Editor window instance.
///
/// # Arguments
/// * `image` - Captured, imported, or stitched RGBA8 image to annotate.
/// * `title` - Optional explicit panel tab title (defaults to localized `"Capture #N"`).
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the editor window is visible and focused on the new tab.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// open_editor_window(img, Some("Shot A".into()))?;
/// ```
pub fn open_editor_window(image: RgbaImage, title: Option<String>) -> Result<()> {
    // Reuse existing single Editor window instance by appending a new panel tab
    let existing = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| (ed.hwnd, ed.canvas_hwnd)));
    if let Some((hwnd, canvas_hwnd)) = existing {
        // SAFETY: Checking whether the cached single Editor HWND is still alive.
        if unsafe { IsWindow(hwnd) } != 0 {
            super::inline_text::commit_if_active();
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut() {
                    ed.workspace.open_tab(image, title);
                    ed.stroke_points.clear();
                    ed.dragging_selection = false;
                    ed.active_dropdown = None;
                    ed.beautify_drawer_open = false;
                    if let Some(tab) = ed.workspace.active_tab() {
                        ed.rendered_bgra =
                            std::sync::Arc::new(rgba_to_bgra(&tab.render_display_image()));
                        ed.status_text = wtr_args(
                            "editor.status.tab_added",
                            &[
                                ("title", &tab.title),
                                ("count", &ed.workspace.tabs().len().to_string()),
                            ],
                        );
                    }
                }
            });
            update_editor_window_title(hwnd);
            layout_editor_controls(hwnd);
            // SAFETY: Restoring if minimized, bringing single Editor window to front, and focusing canvas.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                SetForegroundWindow(hwnd);
                SetFocus(canvas_hwnd);
                InvalidateRect(hwnd, ptr::null(), 0);
                InvalidateRect(canvas_hwnd, ptr::null(), 0);
            }
            return Ok(());
        }
        // Stale entry cleanup before creating fresh window
        EDITOR.with(|slot| {
            *slot.borrow_mut() = None;
        });
    }

    let img_w = image.width();
    let img_h = image.height();
    let mut workspace = WinEditorWorkspace::new();
    workspace.open_tab(image, title);
    let rendered_bgra = std::sync::Arc::new(
        workspace
            .active_tab()
            .map(|t| rgba_to_bgra(&t.ctrl.render()))
            .unwrap_or_default(),
    );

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
        style: windows_sys::Win32::UI::WindowsAndMessaging::CS_DBLCLKS,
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

    let win_title = to_wide_null(&format_editor_title(&workspace));
    // SAFETY: Creating single resizable top-level multi-tab Editor window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            main_cls.as_ptr(),
            win_title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            100,
            100,
            1140,
            740,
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
    let min_w = scale_for_dpi(1100, dpi);
    let max_w = scale_for_dpi(1520, dpi);
    let min_h = scale_for_dpi(600, dpi);
    let max_h = scale_for_dpi(960, dpi);
    let win_w = (img_w as i32 + scale_for_dpi(100, dpi)).clamp(min_w, max_w);
    let win_h = (img_h as i32 + scale_for_dpi(210, dpi)).clamp(min_h, max_h);
    // SAFETY: `hwnd` is a newly created valid window handle on this UI thread.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS_PARCHMENT));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
    }

    let ui_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);
    let status_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);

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

    let init_status = format_ready_status(workspace.tool());
    let init_font_size_idx = font_size_index_for(workspace.font_size());
    EDITOR.with(|slot| {
        *slot.borrow_mut() = Some(EditorWindowState {
            hwnd,
            canvas_hwnd,
            workspace,
            geom: ModernEditorGeometry::default(),
            ui_font,
            status_font,
            dpi,
            stroke_idx: 1, // "3px" default matching macOS
            line_style_idx: 0,
            font_family_idx: 0,
            font_size_idx: init_font_size_idx,
            active_dropdown: None,
            hovered: None,
            pressed: None,
            status_text: init_status,
            rendered_bgra,
            stroke_points: Vec::new(),
            dragging_selection: false,
            dragging_tab: None,
            drag_tab_target: None,
            last_select_pt: Point2D::new(0.0, 0.0),
            resizing_handle: None,
            last_resize_pt: Point2D::new(0.0, 0.0),
            canvas_panning: false,
            pan_last_x: 0,
            pan_last_y: 0,
            hover_image_pt: None,
            hover_handle: None,
            hover_outline: false,
            hover_preview_outline: None,
            last_click_commit: None,
            tracking_canvas_leave: false,
            beautify_drawer_open: false,
            tab_scroll_x: 0,
            tool_scroll_x: 0,
            style_scroll_x: 0,
        });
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

/// Refreshes window title, localized tab/pill geometry, status text, and repaints the open Editor window.
///
/// Called immediately when the user switches interface language or modifies shortcuts in Settings.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Updates and repaints the Editor window if open.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_all_editors_i18n();
/// ```
pub fn refresh_all_editors_i18n() {
    let hwnd_opt = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut()?;
        ed.status_text = format_ready_status(ed.workspace.tool());
        Some(ed.hwnd)
    });

    if let Some(hwnd) = hwnd_opt {
        update_editor_window_title(hwnd);
        layout_editor_controls(hwnd);
        // SAFETY: Scheduling full tab/toolbar/bottom-bar repaint.
        unsafe {
            if IsWindow(hwnd) != 0 {
                InvalidateRect(hwnd, ptr::null(), 0);
            }
        }
    }
}

/// Destroys the open Editor window cleanly during application shutdown.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Closes the single Editor window if active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_all_editor_windows();
/// ```
pub fn close_all_editor_windows() {
    let hwnd_opt = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd));
    if let Some(h) = hwnd_opt {
        // SAFETY: Destroying live editor window during shutdown.
        unsafe {
            if IsWindow(h) != 0 {
                DestroyWindow(h);
            }
        }
    }
}

/// Runs the existing all-dirty Editor close preflight before tray Quit or an updater relaunch.
///
/// Restores a minimized Editor first, then commits any in-progress inline text and prompts once
/// when any tab is dirty. Cancel or a cancelled/failed save returns `false` so the caller aborts
/// teardown. Shutdown still destroys the Editor with [`close_all_editor_windows`] and does not
/// send `WM_CLOSE`, so this preflight is the only prompt.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` when it is safe to tear down, `false` when the user cancelled or a save failed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if confirm_editor_quit_preflight() {
///     // destroy the tray coordinator
/// }
/// ```
pub fn confirm_editor_quit_preflight() -> bool {
    let hwnd_opt = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd));
    match hwnd_opt {
        Some(hwnd) => {
            // SAFETY: `hwnd` is the live Editor window; restore it so the owned confirm
            // dialog is not centered on a minimized off-screen owner.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
            super::win32_actions::confirm_close_all_dirty(hwnd)
        }
        None => true,
    }
}

/// Marks every open Editor tab clean after a successful update preflight.
///
/// Discard leaves tabs dirty for a normal close. After the user accepts Save or Discard
/// before an update starts, those tabs are marked clean so the later relaunch preflight
/// prompts only if new edits appear during download or install.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Clears the dirty flag on every tab in the open Editor, if any.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if confirm_editor_quit_preflight() {
///     acknowledge_editor_update_preflight();
/// }
/// ```
pub fn acknowledge_editor_update_preflight() {
    let hwnd_opt = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut()?;
        let count = ed.workspace.tabs().len();
        for index in 0..count {
            if let Some(tab) = ed.workspace.tab_mut(index) {
                tab.mark_clean();
            }
        }
        Some(ed.hwnd)
    });
    if let Some(hwnd) = hwnd_opt {
        // SAFETY: `hwnd` is the live Editor window after the dirty flags were cleared.
        unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }
}

/// Intercepts `WM_KEYDOWN` / `WM_SYSKEYDOWN` messages targeting the Editor window or its canvas
/// so customizable shortcuts, `Ctrl+W`, and single-key tool hotkeys always work regardless of focus.
///
/// # Arguments
/// * `msg_hwnd` - Target window handle from `MSG::hwnd`.
/// * `msg` - Win32 message ID (`WM_KEYDOWN` or `WM_SYSKEYDOWN`).
/// * `wparam` - Virtual key code from `MSG::wParam`.
/// * `lparam` - Message `LPARAM`, including the auto-repeat bit.
///
/// # Returns
/// * `bool` - `true` if the Editor window consumed the shortcut.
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
/// if unsafe { try_dispatch_editor_shortcut(msg.hwnd, msg.message, msg.wParam, msg.lParam) } { continue; }
/// ```
pub unsafe fn try_dispatch_editor_shortcut(
    msg_hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> bool {
    if (msg != WM_KEYDOWN && msg != WM_SYSKEYDOWN) || msg_hwnd.is_null() {
        return false;
    }
    // SAFETY: `msg_hwnd` is live from `GetMessageW`.
    let root = unsafe { GetAncestor(msg_hwnd, GA_ROOT) };
    if root.is_null() {
        return false;
    }
    let is_editor = EDITOR.with(|slot| slot.borrow().as_ref().is_some_and(|ed| ed.hwnd == root));
    if !is_editor {
        return false;
    }
    handle_editor_keydown(root, wparam, lparam)
}

/// Win32 window procedure for the single top-level multi-tab modern annotation editor window.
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
        super::inline_text::WM_INLINE_TEXT_COMMIT => {
            super::inline_text::finish(true);
            0
        }
        WM_SIZE => {
            layout_editor_controls(hwnd);
            0
        }
        WM_GETMINMAXINFO => {
            if lparam != 0 {
                let dpi = EDITOR.with(|slot| slot.borrow().as_ref().map_or(96, |ed| ed.dpi));
                // SAFETY: `lparam` points to a valid writable `MINMAXINFO` struct.
                let mmi = unsafe { &mut *(lparam as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = scale_for_dpi(840, dpi);
                mmi.ptMinTrackSize.y = scale_for_dpi(500, dpi);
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
            let on_hit = EDITOR.with(|slot| {
                slot.borrow().as_ref().is_some_and(|ed| {
                    ed.hovered.is_some_and(|tgt| {
                        tgt != EditorHitTarget::StitchAllTabs || ed.workspace.can_stitch_tabs()
                    })
                })
            });
            // SAFETY: Updating cursor inside tab strip / toolbar / bottom-bar client area.
            unsafe { set_interactive_cursor(on_hit) };
            1
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16;
            let mut pt = POINT {
                x: (lparam & 0xFFFF) as i16 as i32,
                y: ((lparam >> 16) & 0xFFFF) as i16 as i32,
            };
            // SAFETY: `WM_MOUSEWHEEL` `lparam` is in screen coordinates.
            unsafe { ScreenToClient(hwnd, &mut pt) };
            if scroll_chrome_wheel(hwnd, pt.x, pt.y, delta) {
                return 0;
            }
            // SAFETY: The pointer is not over a scrolling strip.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ed) = guard.as_mut() else {
                    return false;
                };
                if ed.dragging_tab.is_some() {
                    let spans: Vec<(i32, i32)> = ed
                        .geom
                        .tab_pills
                        .iter()
                        .map(|(rc, _)| (rc.x, rc.right()))
                        .collect();
                    let target = WinEditorWorkspace::tab_drop_index(mx, &spans);
                    if ed.drag_tab_target != target {
                        ed.drag_tab_target = target;
                        return true;
                    }
                    return false;
                }
                let hit = ed.geom.hit_test(mx, my);
                if ed.hovered != hit {
                    ed.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover highlight or the tab drop indicator.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                if let Some(ed) = guard.as_mut()
                    && ed.dragging_tab.is_none()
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
            super::inline_text::commit_if_active();
            let tab_drag = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let ed = guard.as_mut()?;
                let hit = ed.geom.hit_test(mx, my).filter(|&tgt| {
                    tgt != EditorHitTarget::StitchAllTabs || ed.workspace.can_stitch_tabs()
                });
                if let Some(EditorHitTarget::Tab(idx)) = hit {
                    ed.pressed = None;
                    ed.dragging_tab = Some(idx);
                    ed.drag_tab_target = Some(idx);
                    return Some(Some(idx));
                }
                ed.dragging_tab = None;
                ed.drag_tab_target = None;
                ed.pressed = hit;
                hit.is_some().then_some(None)
            });
            match tab_drag {
                Some(Some(idx)) => {
                    // SAFETY: Capturing the pointer so a tab drag can leave the tab strip.
                    unsafe { SetCapture(hwnd) };
                    switch_editor_tab(hwnd, idx);
                    // SAFETY: Repainting the grabbed tab before the pointer moves.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                Some(None) => {
                    // SAFETY: Repainting pressed pill state.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                None => {}
            }
            0
        }
        WM_LBUTTONUP => {
            let dragged = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let ed = guard.as_mut()?;
                let from = ed.dragging_tab.take()?;
                let to = ed.drag_tab_target.take().unwrap_or(from);
                Some((from, to))
            });
            if let Some((from, to)) = dragged {
                // SAFETY: Releasing the capture taken when the tab drag started.
                // `WM_CAPTURECHANGED` runs before this returns; drag state is already cleared.
                unsafe { ReleaseCapture() };
                if from != to {
                    reorder_editor_tab(hwnd, from, to);
                } else {
                    // SAFETY: Clearing the drop indicator after a click that did not move.
                    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                }
                return 0;
            }
            // SAFETY: A cancelled tab drag can leave thread capture set after the flags were cleared.
            unsafe { ReleaseCapture() };
            let clicked = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let ed = guard.as_mut()?;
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
        WM_CAPTURECHANGED => {
            let cleared = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(ed) = guard.as_mut() else {
                    return false;
                };
                if ed.dragging_tab.is_some() || ed.drag_tab_target.is_some() {
                    ed.dragging_tab = None;
                    ed.drag_tab_target = None;
                    return true;
                }
                false
            });
            if cleared {
                // SAFETY: Repainting after an external capture loss cancels the tab drag.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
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

            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow().as_ref() {
                    // SAFETY: `hdc` is live from `BeginPaint`.
                    unsafe { paint_modern_editor_bars(hdc, ed, cw, ch) };
                }
            });

            // SAFETY: Completing paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let _ = handle_editor_keydown(hwnd, wparam, lparam);
            0
        }
        windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE => {
            super::inline_text::commit_if_active();
            if super::win32_actions::confirm_close_all_dirty(hwnd) {
                // SAFETY: Destroying the live editor window after confirmation.
                unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd) };
            }
            0
        }
        WM_DESTROY => {
            let removed = EDITOR.with(|slot| {
                let mut guard = slot.borrow_mut();
                if guard.as_ref().is_some_and(|ed| ed.hwnd == hwnd) {
                    guard.take()
                } else {
                    None
                }
            });
            if let Some(ed) = removed {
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
            // Never call `PostQuitMessage` here so closing the editor does not kill the tray app.
            0
        }
        _ => {
            // SAFETY: Forward unhandled messages.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
