//! Shared per-pin state and lifecycle entry points for always-on-top pin windows.

use std::cell::RefCell;
use std::collections::HashMap;

use riftshot_core::codec::OutputQuality;
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, POINT, RECT};

use crate::screen::rgba_to_bgra;
use crate::screen::to_wide_null;
use crate::state::{current_copy_quality, current_save_quality, resolve_effective_quality, wtr};
use crate::ui::gdi::show_error_box;
use riftshot_core::annotate::{AnnotationKind, AnnotationSession, Point2D};
use riftshot_core::image_buf::RgbaColor;

use super::paint;
use super::titlebar;

/// Command id for the right-click "Copy" action.
pub(super) const PIN_COPY: usize = 1;
/// Command id for the right-click "Save" action.
pub(super) const PIN_SAVE: usize = 2;
/// Command id for the right-click "Edit" action.
pub(super) const PIN_EDIT: usize = 3;
/// Command id for the right-click "Close" action.
pub(super) const PIN_CLOSE: usize = 4;
/// Command id for the right-click "Click-Through" toggle.
pub(super) const PIN_CLICK_THROUGH: usize = 5;
/// Base command id for the opacity preset submenu (`+0..4` indexes the presets).
pub(super) const PIN_OPACITY_BASE: usize = 100;
/// Command id for the right-click "Drop Shadow" toggle.
pub(super) const PIN_SHADOW: usize = 6;
/// Command id for the right-click "Fold to Capsule" action.
pub(super) const PIN_FOLD: usize = 7;
/// Right-click command: toggle the highlighter markup tool.
pub(super) const PIN_MARK_HIGHLIGHT: usize = 8;
/// Right-click command: toggle the rectangle markup tool.
pub(super) const PIN_MARK_RECT: usize = 9;
/// Right-click command: toggle the arrow markup tool.
pub(super) const PIN_MARK_ARROW: usize = 10;
/// Right-click command: undo the last inline markup stroke.
pub(super) const PIN_MARK_UNDO: usize = 11;
/// Right-click command: drop every inline markup stroke.
pub(super) const PIN_MARK_CLEAR: usize = 12;
/// Minimum zoom scale (`0.2`).
pub(super) const MIN_SCALE: f64 = 0.2;
/// Maximum zoom scale (`4.0`).
pub(super) const MAX_SCALE: f64 = 4.0;
/// Default window alpha (`255` = fully opaque).
pub(super) const DEFAULT_OPACITY: u8 = 255;
/// Alpha (`0..=255`) and display percentage pairs matching macOS (`100/80/60/40/20%`).
pub(super) const OPACITY_PRESETS: [(u8, u32); 5] =
    [(255, 100), (204, 80), (153, 60), (102, 40), (51, 20)];
/// Window alpha at the `15%` opacity floor (`0.15 * 255` rounded).
pub(super) const MIN_OPACITY: u8 = 38;
/// Window alpha at the `100%` opacity ceiling.
pub(super) const MAX_OPACITY: u8 = 255;
/// Percentage points added or removed per `Ctrl + wheel` step.
pub(super) const OPACITY_STEP_PCT: u32 = 5;

/// Markup tool selectable while pin markup mode is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PinMarkTool {
    /// Semi-transparent yellow highlighter stroke.
    Highlighter,
    /// Solid rounded rectangle outline.
    Rect,
    /// Solid arrow from drag start to drag end.
    Arrow,
}

/// In-place annotation state attached to a single pin window.
pub(super) struct PinMarkup {
    /// Annotation session layered over the pinned screenshot.
    pub(super) session: AnnotationSession,
    /// Tool used for the next drag.
    pub(super) tool: PinMarkTool,
    /// Whether left-click dragging draws markup (`false` returns to normal pin move/zoom while preserving drawn strokes).
    pub(super) active: bool,
    /// Points collected for the stroke currently being dragged.
    pub(super) stroke: Vec<Point2D>,
}

/// Per-pin geometry, gesture, and chrome state kept while the window lives.
pub(super) struct PinState {
    /// Cropped RGBA8 screenshot shown in the window.
    pub(super) image: RgbaImage,
    /// Pre-converted top-down 32bpp BGRA pixel buffer for `StretchDIBits`.
    pub(super) bgra: Vec<u8>,
    /// Active zoom factor (`0.2..=4.0`).
    pub(super) scale: f64,
    /// Cursor origin recorded when the current drag or resize began.
    pub(super) drag_origin: Option<POINT>,
    /// Window origin recorded when the current drag began.
    pub(super) window_origin: Option<POINT>,
    /// Active edge resize grip (`HTLEFT`..=`HTBOTTOMRIGHT`); `None` while moving or idle.
    pub(super) resize_hit: Option<crate::ui::border::BorderGrip>,
    /// Outer frame captured when an edge resize began.
    pub(super) resize_frame: Option<RECT>,
    /// Whether mouse clicks pass through to windows underneath.
    pub(super) click_through: bool,
    /// Window alpha in `0..=255`.
    pub(super) opacity: u8,
    /// Whether the pinned image casts a soft drop shadow.
    pub(super) shadow: bool,
    /// Last window rect before folding into the capsule (`None` while unfolded).
    pub(super) folded_rect: Option<RECT>,
    /// Last zoom scale before folding into the capsule.
    pub(super) folded_scale: f64,
    /// Opacity percentage currently shown in the transient badge.
    pub(super) badge_pct: Option<u32>,
    /// Monotonic timestamp (ms) when the opacity badge expires.
    pub(super) badge_until: i64,
    /// Active in-place markup session (`None` while markup mode is off).
    pub(super) markup: Option<PinMarkup>,
}

thread_local! {
    /// Live pin states keyed by raw `HWND`, shared with the paint/resize/titlebar submodules.
    pub(super) static PINS: RefCell<HashMap<isize, PinState>> = RefCell::new(HashMap::new());
}

/// Opens an always-on-top window showing `image`.
///
/// Drag the image or its hover titlebar to move the window. Drag an edge or corner to resize it.
/// The mouse wheel zooms it; `Ctrl` + wheel adjusts opacity in `5%` steps. Double-click the
/// titlebar or press `M` to fold the pin into a capsule; double-click again to restore it.
/// Right-click copies, saves, edits, toggles click-through and drop shadow, selects opacity
/// (`100`/`80`/`60`/`40`/`20%`), or closes it. Escape destroys only this pin.
///
/// # Arguments
/// * `image` - Cropped RGBA8 screenshot to keep on screen.
///
/// # Returns
/// * `()` - Shows the pin window, or does nothing when the image has no pixels.
///
/// # Errors / Exceptions
/// * Copy, save, and edit failures are reported with a message box. A failed window create returns quietly.
///
/// # Examples
/// ```ignore
/// show_pin_window(image);
/// ```
pub fn show_pin_window(image: RgbaImage) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CS_DBLCLKS, CreateWindowExW, IDC_ARROW, LoadCursorW, RegisterClassW, SW_SHOW,
        SetForegroundWindow, ShowWindow, WNDCLASSW, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
        WS_VISIBLE,
    };

    if image.width() == 0 || image.height() == 0 {
        return;
    }
    let scale = super::interact::initial_scale(image.width(), image.height());
    let bgra = rgba_to_bgra(&image);
    let class_name = to_wide_null("RiftShotPinWindowClass");
    // SAFETY: Process module handle for class registration.
    let hinstance = unsafe { GetModuleHandleW(std::ptr::null()) };
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(super::interact::pin_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: std::ptr::null_mut(),
        // SAFETY: Stock arrow cursor.
        hCursor: unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) },
        hbrBackground: std::ptr::null_mut(),
        lpszMenuName: std::ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: `wc` is fully initialized. Registering twice returns zero and is ignored.
    unsafe { RegisterClassW(&wc) };

    let (win_w, win_h) = super::interact::scaled_size(image.width(), image.height(), scale);
    let existing = PINS.with(|slot| slot.borrow().len());
    let (spawn_x, spawn_y) = paint::initial_pin_origin(win_w, win_h, existing);
    let title = to_wide_null(wtr("pin.window_title"));
    // SAFETY: Creating a topmost popup on the UI thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            spawn_x,
            spawn_y,
            win_w,
            win_h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return;
    }
    PINS.with(|slot| {
        slot.borrow_mut().insert(
            hwnd as isize,
            PinState {
                image,
                bgra,
                scale,
                drag_origin: None,
                window_origin: None,
                resize_hit: None,
                resize_frame: None,
                click_through: false,
                opacity: DEFAULT_OPACITY,
                shadow: false,
                folded_rect: None,
                folded_scale: scale,
                badge_pct: None,
                badge_until: 0,
                markup: None,
            },
        );
    });
    // SAFETY: `hwnd` is the window just created.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
    super::interact::apply_pin_extended_style(hwnd, false, DEFAULT_OPACITY);
    titlebar::attach(hwnd);
}

/// Returns `(total_pins, click_through_pins)` across all currently open desktop pin windows.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `(usize, usize)` - Total open pin count and count of pins with Click-Through active.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (total, locked) = active_pin_counts();
/// ```
pub fn active_pin_counts() -> (usize, usize) {
    PINS.with(|slot| {
        let map = slot.borrow();
        let total = map.len();
        let ct = map.values().filter(|p| p.click_through).count();
        (total, ct)
    })
}

/// Disables Click-Through (`WS_EX_TRANSPARENT`) on every open pin window so the user can interact with or close them.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Restores normal mouse hit-testing on all open pins while preserving their opacity.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unlock_all_click_through_pins();
/// ```
pub fn unlock_all_click_through_pins() {
    let targets: Vec<(HWND, u8)> = PINS.with(|slot| {
        let mut map = slot.borrow_mut();
        let mut out = Vec::new();
        for (&raw_hwnd, pin) in map.iter_mut() {
            if pin.click_through {
                pin.click_through = false;
                out.push((raw_hwnd as HWND, pin.opacity));
            }
        }
        out
    });
    for (hwnd, opacity) in targets {
        super::interact::apply_pin_extended_style(hwnd, false, opacity);
    }
}

/// Closes and destroys all currently open desktop pin windows.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Destroys every live pin `HWND`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// close_all_pins();
/// ```
pub fn close_all_pins() {
    let hwnds: Vec<HWND> = PINS.with(|slot| {
        slot.borrow()
            .keys()
            .copied()
            .map(|raw| raw as HWND)
            .collect()
    });
    for hwnd in hwnds {
        if !hwnd.is_null() {
            // SAFETY: Each `hwnd` is an active pin window created on this UI thread.
            unsafe {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hwnd);
            }
        }
    }
}

/// Reports whether `hwnd` is currently passing clicks through to windows underneath.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `bool` - `true` when click-through is enabled. Missing windows return `false`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let locked = pin_is_click_through(hwnd);
/// ```
pub(super) fn pin_is_click_through(hwnd: HWND) -> bool {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .is_some_and(|pin| pin.click_through)
    })
}

/// Clones the pinned [`RgbaImage`] associated with `hwnd`, if still open.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `Option<RgbaImage>` - Cloned screenshot buffer, or `None` if `hwnd` was destroyed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if let Some(img) = with_image(hwnd) { ... }
/// ```
pub(super) fn with_image(hwnd: HWND) -> Option<RgbaImage> {
    PINS.with(|slot| slot.borrow().get(&(hwnd as isize)).map(display_image))
}

/// Resolves effective Copy/Save [`OutputQuality`] honoring the `Alt` temporary inversion modifier.
///
/// # Arguments
/// * `saved` - Persisted quality preference.
///
/// # Returns
/// * [`OutputQuality`] - Active quality mode for the current action.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let q = quality_now(OutputQuality::Compressed);
/// ```
pub(super) fn quality_now(saved: OutputQuality) -> OutputQuality {
    resolve_effective_quality(saved, crate::screen::win32::is_alt_key_down())
}

/// Copies the pinned screenshot to the Windows clipboard using the effective Copy quality preference.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Writes DIB + PNG file drop onto the clipboard or displays an error box.
///
/// # Errors / Exceptions
/// * Clipboard errors are surfaced via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// copy_pin(hwnd);
/// ```
/// Returns the image a pin should display, copy, or save.
///
/// # Arguments
/// * `pin` - Live pin state.
///
/// # Returns
/// * `RgbaImage` - Composited screenshot including any inline markup.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let img = display_image(&pin);
/// ```
pub(super) fn display_image(pin: &PinState) -> RgbaImage {
    match pin.markup.as_ref() {
        Some(markup) if !markup.session.items().is_empty() => markup.session.render_composited(),
        _ => pin.image.clone(),
    }
}

/// Rebuilds the cached BGRA buffer from the composited pin image.
///
/// # Arguments
/// * `pin` - Live pin state whose `bgra` cache is refreshed.
///
/// # Returns
/// * `()` - Updates `pin.bgra` in place.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_markup_bgra(&mut pin);
/// ```
pub(super) fn refresh_markup_bgra(pin: &mut PinState) {
    pin.bgra = rgba_to_bgra(&display_image(pin));
}

/// Enables in-place markup with `tool`, or exits markup mode when it is already active.
///
/// # Arguments
/// * `pin` - Live pin state.
/// * `tool` - Tool selected for the next drag.
///
/// # Returns
/// * `()` - Toggles `pin.markup`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// toggle_markup(&mut pin, PinMarkTool::Highlighter);
/// ```
pub(super) fn toggle_markup(pin: &mut PinState, tool: PinMarkTool) {
    match pin.markup.as_mut() {
        Some(markup) if markup.active && markup.tool == tool => {
            markup.active = false;
            markup.stroke.clear();
        }
        Some(markup) => {
            markup.tool = tool;
            markup.active = true;
            markup.stroke.clear();
        }
        None => {
            pin.markup = Some(PinMarkup {
                session: AnnotationSession::new(pin.image.clone(), 32),
                tool,
                active: true,
                stroke: Vec::new(),
            });
        }
    }
}

/// Commits the in-progress drag as an annotation on the pin.
///
/// # Arguments
/// * `pin` - Live pin state.
///
/// # Returns
/// * `()` - Adds the pending stroke, or drops it when it is degenerate.
///
/// # Errors / Exceptions
/// * Invalid geometry is reported through `tracing::warn!`; the pin stays usable.
///
/// # Examples
/// ```ignore
/// commit_markup_stroke(&mut pin);
/// ```
pub(super) fn commit_markup_stroke(pin: &mut PinState) {
    let Some(markup) = pin.markup.as_mut() else {
        return;
    };
    let points = std::mem::take(&mut markup.stroke);
    let Some(&start) = points.first() else {
        return;
    };
    let end = points.last().copied().unwrap_or(start);
    let kind = match markup.tool {
        PinMarkTool::Highlighter => AnnotationKind::Highlighter {
            points,
            color: RgbaColor::new(255, 214, 10, 145),
            stroke_width: 14.0,
        },
        PinMarkTool::Rect => {
            let x = start.x.min(end.x);
            let y = start.y.min(end.y);
            let w = (end.x - start.x).abs().max(2.0);
            let h = (end.y - start.y).abs().max(2.0);
            AnnotationKind::Rect {
                x,
                y,
                width: w,
                height: h,
                stroke_color: RgbaColor::rgb(0, 102, 204),
                stroke_width: 3.0,
                fill_color: None,
                line_style: riftshot_core::annotate::LineStyle::Solid,
                corner_radius: 4.0,
            }
        }
        PinMarkTool::Arrow => AnnotationKind::Arrow {
            start,
            end,
            color: RgbaColor::rgb(0, 102, 204),
            stroke_width: 3.0,
            head_length: 18.0,
            head_width: 9.0,
            line_style: riftshot_core::annotate::LineStyle::Solid,
        },
    };
    if let Err(err) = markup.session.add_item(kind) {
        tracing::warn!("pin markup rejected: {err}");
    }
    refresh_markup_bgra(pin);
}

/// Undoes the newest inline markup stroke on a pin.
///
/// # Arguments
/// * `pin` - Live pin state.
///
/// # Returns
/// * `()` - Reverts the last annotation and refreshes the cached pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// undo_markup(&mut pin);
/// ```
pub(super) fn undo_markup(pin: &mut PinState) {
    if let Some(markup) = pin.markup.as_mut() {
        let _ = markup.session.undo();
    }
    refresh_markup_bgra(pin);
}

/// Drops every inline markup stroke on a pin.
///
/// # Arguments
/// * `pin` - Live pin state.
///
/// # Returns
/// * `()` - Empties the session and refreshes the cached pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clear_markup(&mut pin);
/// ```
pub(super) fn clear_markup(pin: &mut PinState) {
    if let Some(markup) = pin.markup.as_mut() {
        markup.session = AnnotationSession::new(pin.image.clone(), 32);
        markup.stroke.clear();
    }
    refresh_markup_bgra(pin);
}

/// Copies the pinned image (including any inline markup) to the Windows clipboard.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Encodes and copies the pin image to clipboard.
///
/// # Errors / Exceptions
/// * Clipboard errors are reported via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// copy_pin(hwnd);
/// ```
pub(super) fn copy_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    let quality = quality_now(current_copy_quality());
    // SAFETY: `hwnd` is the live pin window owning the clipboard operation.
    let copy_err = unsafe { crate::screen::win32::copy_image_to_clipboard(hwnd, &image, quality) };
    if let Err(err) = copy_err {
        // SAFETY: `hwnd` is live.
        unsafe { show_error_box(hwnd, &err.to_string()) };
    }
}

/// Prompts the user to save the pinned screenshot using the effective Save quality preference.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Opens Save dialog and writes selected format to disk.
///
/// # Errors / Exceptions
/// * Codec or I/O errors are surfaced via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// save_pin(hwnd);
/// ```
pub(super) fn save_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    let quality = quality_now(current_save_quality());
    // SAFETY: `hwnd` owns the save dialog.
    let save_err =
        unsafe { crate::screen::win32::save_image_dialog(hwnd, &image, "RiftShot.png", quality) };
    if let Err(err) = save_err {
        // SAFETY: `hwnd` is live.
        unsafe { show_error_box(hwnd, &err.to_string()) };
    }
}

/// Opens the pinned screenshot as a new tab inside the single shared Annotation Editor window.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Opens or activates the Editor window.
///
/// # Errors / Exceptions
/// * Window creation errors are surfaced via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// edit_pin(hwnd);
/// ```
pub(super) fn edit_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    if let Err(err) = crate::editor::win32::open_editor_window(image, None) {
        // SAFETY: `hwnd` is live.
        unsafe { show_error_box(hwnd, &err.to_string()) };
    }
}

/// Removes `hwnd`'s state when the window is destroyed.
///
/// # Arguments
/// * `hwnd` - Pin window handle being destroyed.
///
/// # Returns
/// * `()` - Drops the entry so tray counts and menus see a closed pin.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// forget_pin(hwnd);
/// ```
pub(super) fn forget_pin(hwnd: HWND) {
    PINS.with(|slot| {
        slot.borrow_mut().remove(&(hwnd as isize));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Verifies the `Ctrl + wheel` opacity floor and ceiling are the documented `15%..=100%`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Asserts the alpha constants match the percentage contract.
    ///
    /// # Errors / Exceptions
    /// * Panics when a constant drifts from the `15%..=100%` range.
    ///
    /// # Examples
    /// ```ignore
    /// tests::assert_opacity_constants();
    /// ```
    #[test]
    fn opacity_constants_cover_documented_range() {
        assert_eq!(MIN_OPACITY, 38);
        assert_eq!(MAX_OPACITY, 255);
        assert_eq!(OPACITY_STEP_PCT, 5);
        assert_eq!(OPACITY_PRESETS.len(), 5);
    }
}
