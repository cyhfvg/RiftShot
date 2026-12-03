//! Always-on-top window that keeps a captured image pinned on the desktop.

use std::cell::RefCell;
use std::collections::HashMap;

use std::ptr;

use riftshot_core::codec::OutputQuality;
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};

use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_LBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CS_DBLCLKS, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWL_EXSTYLE, GetCursorPos, GetWindowLongPtrW, GetWindowRect, HMENU, IDC_ARROW,
    LWA_ALPHA, LoadCursorW, MF_CHECKED, MF_POPUP, MF_SEPARATOR, MF_STRING, RegisterClassW, SW_SHOW,
    SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetForegroundWindow,
    SetLayeredWindowAttributes, SetWindowLongPtrW, SetWindowPos, ShowWindow, TPM_RETURNCMD,
    TrackPopupMenu, WM_CAPTURECHANGED, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_VISIBLE,
};

use crate::screen::rgba_to_bgra;
use crate::screen::to_wide_null;
use crate::screen::win32::{copy_image_to_clipboard, is_alt_key_down, save_image_dialog};
use crate::state::{current_copy_quality, current_save_quality, resolve_effective_quality, wtr};
use crate::ui::gdi::show_error_box;

#[path = "pin_paint.rs"]
mod pin_paint;
#[path = "pin_titlebar.rs"]
mod pin_titlebar;

const PIN_COPY: usize = 1;
const PIN_SAVE: usize = 2;
const PIN_EDIT: usize = 3;
const PIN_CLOSE: usize = 4;
const PIN_CLICK_THROUGH: usize = 5;
const PIN_OPACITY_BASE: usize = 100;
const MIN_SCALE: f64 = 0.2;
const MAX_SCALE: f64 = 4.0;
/// Default window alpha (`255` = fully opaque).
const DEFAULT_OPACITY: u8 = 255;
/// Alpha (`0..=255`) and display percentage pairs matching macOS (`100/80/60/40/20%`).
const OPACITY_PRESETS: [(u8, u32); 5] = [(255, 100), (204, 80), (153, 60), (102, 40), (51, 20)];

struct PinState {
    image: RgbaImage,
    bgra: Vec<u8>,
    scale: f64,
    drag_origin: Option<POINT>,
    window_origin: Option<POINT>,
    click_through: bool,
    opacity: u8,
}

thread_local! {
    static PINS: RefCell<HashMap<isize, PinState>> = RefCell::new(HashMap::new());
}

/// Opens an always-on-top window showing `image`.
///
/// Drag the image or its hover titlebar to move the window. The mouse wheel zooms it. Right-click
/// copies, saves, edits, toggles click-through, selects opacity (`100/80/60/40/20%`), or closes it.
/// Escape destroys only this pin.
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
    if image.width() == 0 || image.height() == 0 {
        return;
    }
    let scale = initial_scale(image.width(), image.height());
    let bgra = rgba_to_bgra(&image);
    let class_name = to_wide_null("RiftShotPinWindowClass");
    // SAFETY: Process module handle for class registration.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: CS_DBLCLKS,
        lpfnWndProc: Some(pin_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Stock arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: `wc` is fully initialized. Registering twice returns zero and is ignored.
    unsafe { RegisterClassW(&wc) };

    let (win_w, win_h) = scaled_size(image.width(), image.height(), scale);
    let existing = PINS.with(|slot| slot.borrow().len());
    let (spawn_x, spawn_y) = pin_paint::initial_pin_origin(win_w, win_h, existing);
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
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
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
                click_through: false,
                opacity: DEFAULT_OPACITY,
            },
        );
    });
    // SAFETY: `hwnd` is the window just created.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
    apply_pin_extended_style(hwnd, false, DEFAULT_OPACITY);
    pin_titlebar::attach(hwnd);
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
        apply_pin_extended_style(hwnd, false, opacity);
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
                DestroyWindow(hwnd);
            }
        }
    }
}

/// Computes the initial scale factor (`0.2..=1.0`) so large captures fit within `1200x800` pixels.
///
/// # Arguments
/// * `width` - Source image width in pixels.
/// * `height` - Source image height in pixels.
///
/// # Returns
/// * `f64` - Clamped initial zoom scale.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let s = initial_scale(2400, 1600);
/// assert_eq!(s, 0.5);
/// ```
fn initial_scale(width: u32, height: u32) -> f64 {
    let fit_w = 1200.0 / f64::from(width.max(1));
    let fit_h = 800.0 / f64::from(height.max(1));
    fit_w.min(fit_h).clamp(MIN_SCALE, 1.0)
}

/// Computes non-zero window dimensions `(width, height)` for `scale`.
///
/// # Arguments
/// * `width` - Source image width in pixels.
/// * `height` - Source image height in pixels.
/// * `scale` - Active zoom factor.
///
/// # Returns
/// * `(i32, i32)` - Scaled client width and height (`>= 1`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(scaled_size(100, 50, 2.0), (200, 100));
/// ```
fn scaled_size(width: u32, height: u32, scale: f64) -> (i32, i32) {
    let w = (f64::from(width) * scale).round().max(1.0) as i32;
    let h = (f64::from(height) * scale).round().max(1.0) as i32;
    (w, h)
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
fn quality_now(saved: OutputQuality) -> OutputQuality {
    resolve_effective_quality(saved, is_alt_key_down())
}

/// Win32 window procedure for pinned screenshot windows.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `msg` - Win32 message code.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message handling status.
///
/// # Safety
/// * Invoked by the Win32 window manager on the UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(pin_wnd_proc);
/// ```
unsafe extern "system" fn pin_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            begin_drag(hwnd);
            0
        }
        WM_LBUTTONDBLCLK => {
            resize_about_center(hwnd, None);
            0
        }
        WM_MOUSEMOVE => {
            if (wparam & usize::from(VK_LBUTTON)) != 0 {
                drag_pin(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            end_drag(hwnd);
            0
        }
        WM_CAPTURECHANGED => {
            clear_drag_state(hwnd);
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as i32;
            if delta != 0 {
                let factor = if delta > 0 { 1.1 } else { 1.0 / 1.1 };
                resize_about_center(hwnd, Some(factor));
            }
            0
        }
        WM_RBUTTONUP => {
            show_pin_menu(hwnd);
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            // SAFETY: Reading synchronous modifier key state on the UI thread.
            let ctrl = unsafe { (GetKeyState(i32::from(VK_CONTROL)) as u16 & 0x8000) != 0 };
            if vk == VK_ESCAPE {
                // SAFETY: Closing this pin only.
                unsafe { DestroyWindow(hwnd) };
            } else if ctrl && vk == u16::from(b'C') {
                copy_pin(hwnd);
            } else if ctrl && vk == u16::from(b'S') {
                save_pin(hwnd);
            } else if ctrl && vk == u16::from(b'0') {
                resize_about_center(hwnd, None);
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: Close from the menu.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_COMMAND => {
            dispatch_pin_command(hwnd, wparam & 0xFFFF);
            0
        }
        WM_PAINT => {
            pin_paint::paint_pin(hwnd);
            0
        }
        WM_DESTROY => {
            PINS.with(|slot| {
                slot.borrow_mut().remove(&(hwnd as isize));
            });
            0
        }
        // SAFETY: Unhandled messages use the default procedure. `hwnd` is this pin window.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Records the cursor and window origin for a drag without capturing the mouse.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Stores drag origins. The caller captures either the pin or its titlebar.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// arm_drag(hwnd);
/// ```
fn arm_drag(hwnd: HWND) {
    let mut cursor = POINT { x: 0, y: 0 };
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Cursor and window rectangle queries on the pin window.
    unsafe {
        GetCursorPos(&mut cursor);
        GetWindowRect(hwnd, &mut frame);
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.drag_origin = Some(cursor);
            pin.window_origin = Some(POINT {
                x: frame.left,
                y: frame.top,
            });
        }
    });
}

/// Captures the cursor and records initial window and cursor origins for a left-button drag.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Arms window move state and keeps the hover titlebar visible.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// begin_drag(hwnd);
/// ```
fn begin_drag(hwnd: HWND) {
    arm_drag(hwnd);
    // SAFETY: Capture stays on the pin body for this gesture.
    unsafe { SetCapture(hwnd) };
    pin_titlebar::set_dragging(hwnd, true);
}

/// Ends a pin drag started on the image or the hover titlebar.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Clears drag origins and releases mouse capture. Does not close the window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// end_drag(hwnd);
/// ```
fn end_drag(hwnd: HWND) {
    clear_drag_state(hwnd);
    // SAFETY: Releasing capture taken by the pin body or its titlebar.
    unsafe { ReleaseCapture() };
}

/// Clears active drag origins and notifies the hover titlebar without releasing capture.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Resets drag state safely during `WM_CAPTURECHANGED` or `end_drag`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clear_drag_state(hwnd);
/// ```
fn clear_drag_state(hwnd: HWND) {
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.drag_origin = None;
            pin.window_origin = None;
        }
    });
    pin_titlebar::set_dragging(hwnd, false);
}

/// Moves `hwnd` by the cursor delta relative to [`begin_drag`].
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Repositions the pin window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// drag_pin(hwnd);
/// ```
fn drag_pin(hwnd: HWND) {
    let mut cursor = POINT { x: 0, y: 0 };
    // SAFETY: Reading the cursor for a drag that began on this window.
    unsafe { GetCursorPos(&mut cursor) };
    let delta = PINS.with(|slot| {
        let guard = slot.borrow();
        let pin = guard.get(&(hwnd as isize))?;
        Some((pin.drag_origin?, pin.window_origin?))
    });
    if let Some((origin, window_origin)) = delta {
        // SAFETY: Moving the pin window that owns this procedure.
        unsafe {
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                window_origin.x + cursor.x - origin.x,
                window_origin.y + cursor.y - origin.y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER,
            );
            pin_titlebar::sync(hwnd);
        }
    }
}

/// Scales `hwnd` around its current screen center by `factor`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `factor` - Multiplicative zoom step.
///
/// # Returns
/// * `()` - Updates stored scale and resizes window.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// resize_about_center(hwnd, 1.1);
/// ```
fn resize_about_center(hwnd: HWND, factor: Option<f64>) {
    let next = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        pin.scale = match factor {
            Some(f) => (pin.scale * f).clamp(MIN_SCALE, MAX_SCALE),
            None => 1.0,
        };
        Some((pin.image.width(), pin.image.height(), pin.scale))
    });
    let Some((width, height, scale)) = next else {
        return;
    };
    let (win_w, win_h) = scaled_size(width, height, scale);
    let mut frame = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Resizing the pin window around its current center.
    unsafe {
        GetWindowRect(hwnd, &mut frame);
        let cx = (frame.left + frame.right) / 2;
        let cy = (frame.top + frame.bottom) / 2;
        SetWindowPos(
            hwnd,
            ptr::null_mut(),
            cx - win_w / 2,
            cy - win_h / 2,
            win_w,
            win_h,
            SWP_NOZORDER,
        );
        pin_titlebar::sync(hwnd);
    }
}

/// Displays the right-click context menu with Copy, Save, Edit, Click-Through, Opacity submenu, and Close.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Tracks popup menu at cursor and destroys menu handles on close.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// show_pin_menu(hwnd);
/// ```
fn show_pin_menu(hwnd: HWND) {
    // SAFETY: Popup menu destroyed after `TrackPopupMenu` returns (`DestroyMenu` frees submenus recursively).
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    let (click_through, cur_opacity) = PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .map_or((false, DEFAULT_OPACITY), |p| (p.click_through, p.opacity))
    });

    append_pin_item(menu, PIN_COPY, wtr("overlay.copy"), false);
    append_pin_item(menu, PIN_SAVE, wtr("overlay.save"), false);
    append_pin_item(menu, PIN_EDIT, wtr("overlay.edit"), false);
    append_pin_item(
        menu,
        PIN_CLICK_THROUGH,
        wtr("pin.click_through"),
        click_through,
    );

    // SAFETY: Attached submenu destroyed recursively by `DestroyMenu(menu)`.
    let opacity_menu = unsafe { CreatePopupMenu() };
    if !opacity_menu.is_null() {
        for (idx, &(alpha, pct)) in OPACITY_PRESETS.iter().enumerate() {
            let label = format!("{pct}%");
            append_pin_item(
                opacity_menu,
                PIN_OPACITY_BASE + idx,
                &label,
                cur_opacity == alpha,
            );
        }
        let wide_opacity = to_wide_null(wtr("pin.opacity"));
        // SAFETY: Attaching live `opacity_menu` popup to `menu`.
        unsafe {
            AppendMenuW(menu, MF_POPUP, opacity_menu as usize, wide_opacity.as_ptr());
        }
    }

    // SAFETY: `menu` is a live popup menu handle.
    unsafe { AppendMenuW(menu, MF_SEPARATOR, 0, ptr::null()) };
    append_pin_item(menu, PIN_CLOSE, wtr("pin.close"), false);
    pin_titlebar::set_menu_open(hwnd, true);
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: `TPM_RETURNCMD` returns the command id. Close therefore runs only after the menu
    // unwinds, so destroying the pin cannot post a thread quit.
    let selected = unsafe {
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD, pt.x, pt.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
        cmd
    };
    pin_titlebar::set_menu_open(hwnd, false);
    if selected != 0 {
        dispatch_pin_command(hwnd, selected as usize);
    }
}

/// Runs one pin context-menu command. Close destroys only `hwnd`.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `cmd` - Menu command id (`PIN_COPY` … opacity presets).
///
/// # Returns
/// * `()` - Performs the command, or does nothing for an unknown id.
///
/// # Errors / Exceptions
/// * None. Copy, save, and edit failures are reported by those commands.
///
/// # Examples
/// ```ignore
/// dispatch_pin_command(hwnd, PIN_CLOSE);
/// ```
fn dispatch_pin_command(hwnd: HWND, cmd: usize) {
    match cmd {
        PIN_COPY => copy_pin(hwnd),
        PIN_SAVE => save_pin(hwnd),
        PIN_EDIT => edit_pin(hwnd),
        PIN_CLICK_THROUGH => toggle_click_through(hwnd),
        // SAFETY: Menu close destroys only this pin window, never the process.
        PIN_CLOSE => unsafe {
            DestroyWindow(hwnd);
        },
        id if (PIN_OPACITY_BASE..PIN_OPACITY_BASE + OPACITY_PRESETS.len()).contains(&id) => {
            let alpha = OPACITY_PRESETS[id - PIN_OPACITY_BASE].0;
            set_pin_opacity(hwnd, alpha);
        }
        _ => {}
    }
}

/// Flips click-through mode while preserving the pin's current opacity.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Extended style and capture state updated.
///
/// # Errors / Exceptions
/// * None. A failed style set is ignored.
///
/// # Examples
/// ```ignore
/// toggle_click_through(hwnd);
/// ```
fn toggle_click_through(hwnd: HWND) {
    let state = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        pin.click_through = !pin.click_through;
        Some((pin.click_through, pin.opacity))
    });
    let Some((enabled, opacity)) = state else {
        return;
    };
    apply_pin_extended_style(hwnd, enabled, opacity);
    if enabled {
        // SAFETY: Releasing capture taken by a prior drag.
        unsafe { ReleaseCapture() };
    }
}

/// Updates the pin window's alpha (`0..=255`) while preserving its click-through state.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `opacity` - Target window alpha (`0..=255`).
///
/// # Returns
/// * `()` - Applies layered alpha style.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// set_pin_opacity(hwnd, 204);
/// ```
fn set_pin_opacity(hwnd: HWND, opacity: u8) {
    let click_through =
        PINS.with(|slot| slot.borrow().get(&(hwnd as isize)).map(|p| p.click_through));
    if let Some(ct) = click_through {
        apply_pin_extended_style(hwnd, ct, opacity);
    }
}

/// Applies click-through (`WS_EX_TRANSPARENT`) and alpha (`WS_EX_LAYERED` + `LWA_ALPHA`)
/// to a pin window in one pass.
///
/// Both styles live in the extended window style, so setting them requires
/// `SetWindowLongPtrW` plus a `SWP_FRAMECHANGED` pass to make the shell re-read them.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
/// * `click_through` - `true` passes mouse events through to windows underneath.
/// * `opacity` - Window alpha in `0..=255` (`0` is invisible).
///
/// # Returns
/// * `()` - Extended style and alpha updated.
///
/// # Errors / Exceptions
/// * None. A failed style or alpha set is ignored.
///
/// # Examples
/// ```ignore
/// apply_pin_extended_style(hwnd, true, 128);
/// ```
fn apply_pin_extended_style(hwnd: HWND, click_through: bool, opacity: u8) {
    // SAFETY: Reading the live extended style of this pin window.
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWL_EXSTYLE) } as u32;
    let mut next = ex_style;
    if click_through {
        next |= WS_EX_TRANSPARENT | WS_EX_LAYERED;
    } else {
        next &= !WS_EX_TRANSPARENT;
        if opacity == 255 {
            next &= !WS_EX_LAYERED;
        }
    }
    if opacity < 255 {
        next |= WS_EX_LAYERED;
    }
    if next != ex_style {
        // SAFETY: Writing the extended style back and forcing a frame change.
        unsafe {
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, next as isize);
            SetWindowPos(
                hwnd,
                ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_FRAMECHANGED,
            );
        }
    }
    if (next & WS_EX_LAYERED) != 0 {
        // SAFETY: Setting per-window alpha for the layered pin.
        unsafe { SetLayeredWindowAttributes(hwnd, 0, opacity, LWA_ALPHA) };
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.opacity = opacity;
        }
    });
    pin_titlebar::invalidate(hwnd);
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
fn pin_is_click_through(hwnd: HWND) -> bool {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .is_some_and(|pin| pin.click_through)
    })
}

/// Appends a localized menu item to `menu` with an optional checkmark.
///
/// # Arguments
/// * `menu` - Target Win32 popup menu handle.
/// * `id` - Command identifier delivered via `WM_COMMAND`.
/// * `label` - UTF-8 menu caption.
/// * `checked` - Whether to display a checkmark beside the item.
///
/// # Returns
/// * `()` - Appends item to `menu`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// append_pin_item(menu, PIN_COPY, "Copy", false);
/// ```
fn append_pin_item(menu: HMENU, id: usize, label: &str, checked: bool) {
    let wide = to_wide_null(label);
    let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
    // SAFETY: `menu` is a live popup and `wide` is NUL-terminated.
    unsafe { AppendMenuW(menu, flags, id, wide.as_ptr()) };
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
fn with_image(hwnd: HWND) -> Option<RgbaImage> {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .map(|pin| pin.image.clone())
    })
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
fn copy_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    let quality = quality_now(current_copy_quality());
    // SAFETY: `hwnd` is the live pin window.
    if let Err(err) = unsafe { copy_image_to_clipboard(hwnd, &image, quality) } {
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
fn save_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    let quality = quality_now(current_save_quality());
    // SAFETY: `hwnd` owns the save dialog.
    if let Err(err) = unsafe { save_image_dialog(hwnd, &image, "RiftShot.png", quality) } {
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
fn edit_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    if let Err(err) = crate::editor::win32::open_editor_window(image, None) {
        // SAFETY: `hwnd` is live.
        unsafe { show_error_box(hwnd, &err.to_string()) };
    }
}
