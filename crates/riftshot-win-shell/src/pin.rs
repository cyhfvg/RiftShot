//! Always-on-top window that keeps a captured image pinned on the desktop.

use std::cell::RefCell;
use std::collections::HashMap;
use std::mem::{size_of, zeroed};
use std::ptr;

use riftshot_core::codec::OutputQuality;
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BeginPaint, DIB_RGB_COLORS, EndPaint, FillRect,
    GetStockObject, PAINTSTRUCT, SRCCOPY, SetStretchBltMode, StretchDIBits, WHITE_BRUSH,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_ESCAPE, VK_LBUTTON,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CheckMenuItem, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu,
    DestroyWindow, GWLP_EXSTYLE, GetClientRect, GetCursorPos, GetWindowLongPtrW, GetWindowRect,
    HMENU, IDC_ARROW, LWA_ALPHA, LoadCursorW, MF_BYPOSITION, MF_CHECKED, MF_STRING, RegisterClassW,
    SW_SHOW, SWP_FRAMECHANGED, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetLayeredWindowAttributes,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, TrackPopupMenu, WM_CLOSE, WM_COMMAND, WM_DESTROY,
    WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT,
    WM_RBUTTONUP, WNDCLASSW, WS_EX_LAYERED, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_EX_TRANSPARENT,
    WS_POPUP, WS_VISIBLE,
};

use crate::screen::rgba_to_bgra;
use crate::screen::to_wide_null;
use crate::screen::win32::{copy_image_to_clipboard, is_alt_key_down, save_image_dialog};
use crate::state::{current_copy_quality, current_save_quality, resolve_effective_quality, wtr};
use crate::ui::gdi::show_error_box;

const PIN_COPY: usize = 1;
const PIN_SAVE: usize = 2;
const PIN_EDIT: usize = 3;
const PIN_CLOSE: usize = 4;
const PIN_CLICK_THROUGH: usize = 5;
const PIN_OPACITY: usize = 6;
const MIN_SCALE: f64 = 0.2;
const MAX_SCALE: f64 = 4.0;
/// Default window alpha (`255` = fully opaque).
const DEFAULT_OPACITY: u8 = 255;
/// Click-through preset in the opacity menu: `100..=255`.
const OPACITY_PRESETS: [u8; 5] = [255, 200, 150, 100, 60];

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
/// Drag moves the window. The mouse wheel zooms it. Right-click copies, saves, edits, or closes it.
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
        style: 0,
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
    let title = to_wide_null(wtr("pin.window_title"));
    // SAFETY: Creating a topmost popup on the UI thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            80,
            80,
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
}

fn initial_scale(width: u32, height: u32) -> f64 {
    let fit_w = 1200.0 / f64::from(width.max(1));
    let fit_h = 800.0 / f64::from(height.max(1));
    fit_w.min(fit_h).clamp(MIN_SCALE, 1.0)
}

fn scaled_size(width: u32, height: u32, scale: f64) -> (i32, i32) {
    let w = (f64::from(width) * scale).round().max(1.0) as i32;
    let h = (f64::from(height) * scale).round().max(1.0) as i32;
    (w, h)
}

fn quality_now(saved: OutputQuality) -> OutputQuality {
    resolve_effective_quality(saved, is_alt_key_down())
}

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
        WM_MOUSEMOVE => {
            if (wparam & usize::from(VK_LBUTTON)) != 0 {
                drag_pin(hwnd);
            }
            0
        }
        WM_LBUTTONUP => {
            PINS.with(|slot| {
                if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
                    pin.drag_origin = None;
                    pin.window_origin = None;
                }
            });
            // SAFETY: Releasing capture taken on mouse down.
            unsafe { ReleaseCapture() };
            0
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) as i16) as i32;
            if delta != 0 {
                let factor = if delta > 0 { 1.1 } else { 1.0 / 1.1 };
                resize_about_center(hwnd, factor);
            }
            0
        }
        WM_RBUTTONUP => {
            show_pin_menu(hwnd);
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                // SAFETY: Closing this pin only.
                unsafe { DestroyWindow(hwnd) };
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: Close from the menu.
            unsafe { DestroyWindow(hwnd) };
            0
        }
        WM_COMMAND => {
            match wparam & 0xFFFF {
                PIN_COPY => copy_pin(hwnd),
                PIN_SAVE => save_pin(hwnd),
                PIN_EDIT => edit_pin(hwnd),
                PIN_CLICK_THROUGH => toggle_click_through(hwnd),
                PIN_OPACITY => show_opacity_menu(hwnd),
                // SAFETY: Menu close destroys only this pin window.
                PIN_CLOSE => unsafe {
                    DestroyWindow(hwnd);
                },
                _ => {}
            }
            0
        }
        WM_PAINT => {
            paint_pin(hwnd);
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

fn begin_drag(hwnd: HWND) {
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
        SetCapture(hwnd);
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
        }
    }
}

fn resize_about_center(hwnd: HWND, factor: f64) {
    let next = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let pin = guard.get_mut(&(hwnd as isize))?;
        pin.scale = (pin.scale * factor).clamp(MIN_SCALE, MAX_SCALE);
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
    }
}

fn show_pin_menu(hwnd: HWND) {
    // SAFETY: Popup menu destroyed after `TrackPopupMenu` returns.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    append_pin_item(menu, PIN_COPY, wtr("overlay.copy"));
    append_pin_item(menu, PIN_SAVE, wtr("overlay.save"));
    append_pin_item(menu, PIN_EDIT, wtr("overlay.edit"));
    append_pin_item(menu, PIN_CLICK_THROUGH, wtr("pin.click_through"));
    append_pin_item(menu, PIN_OPACITY, wtr("pin.opacity"));
    append_pin_item(menu, PIN_CLOSE, wtr("pin.close"));
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Standard cursor popup on the pin window.
    unsafe {
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, 0, pt.x, pt.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
    }
}

/// Flips click-through mode: the pin stops swallowing mouse events and passes
/// them to the window underneath while keeping the image visible.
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
    let enabled = PINS.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(pin) = guard.get_mut(&(hwnd as isize)) else {
            return false;
        };
        pin.click_through = !pin.click_through;
        Some(pin.click_through)
    });
    let Some(enabled) = enabled else {
        return;
    };
    // SAFETY: `hwnd` is the live pin window owned by this procedure.
    unsafe { apply_pin_extended_style(hwnd, enabled, u8::MAX) };
    if enabled {
        // SAFETY: Releasing capture taken by a prior drag.
        unsafe { ReleaseCapture() };
    }
}

/// Shows the opacity submenu with preset alpha steps.
///
/// # Arguments
/// * `hwnd` - Pin window handle.
///
/// # Returns
/// * `()` - Popup menu shown.
///
/// # Errors / Exceptions
/// * None. Menu creation failure returns quietly.
///
/// # Examples
/// ```ignore
/// show_opacity_menu(hwnd);
/// ```
fn show_opacity_menu(hwnd: HWND) {
    // SAFETY: Popup menu destroyed after `TrackPopupMenu` returns.
    let menu = unsafe { CreatePopupMenu() };
    if menu.is_null() {
        return;
    }
    for alpha in OPACITY_PRESETS {
        let label = format!("{}%", (f64::from(alpha) / 2.55) as i32);
        append_pin_item(menu, PIN_OPACITY, &label);
        // SAFETY: `menu` is a live popup.
        unsafe {
            let checked = PINS.with(|slot| {
                slot.borrow()
                    .get(&(hwnd as isize))
                    .is_some_and(|p| p.opacity == alpha)
            });
            if checked {
                // SAFETY: Checking the active preset.
                CheckMenuItem(menu, PIN_OPACITY, MF_BYPOSITION | MF_CHECKED);
            }
        }
    }
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Standard cursor popup on the pin window.
    unsafe {
        GetCursorPos(&mut pt);
        SetForegroundWindow(hwnd);
        TrackPopupMenu(menu, 0, pt.x, pt.y, 0, hwnd, ptr::null());
        DestroyMenu(menu);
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
    let ex_style = unsafe { GetWindowLongPtrW(hwnd, GWLP_EXSTYLE) } as u32;
    let mut next = ex_style;
    if click_through {
        next |= WS_EX_TRANSPARENT;
    } else {
        next &= !WS_EX_TRANSPARENT;
    }
    if opacity < 255 {
        next |= WS_EX_LAYERED;
    } else {
        next &= !WS_EX_LAYERED;
    }
    if next == ex_style && !click_through {
        return;
    }
    // SAFETY: Writing the extended style back and forcing a frame change.
    unsafe {
        SetWindowLongPtrW(hwnd, GWLP_EXSTYLE, next as isize);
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
    if opacity < 255 {
        // SAFETY: Setting per-window alpha for the layered pin.
        unsafe { SetLayeredWindowAttributes(hwnd, 0, opacity, LWA_ALPHA) };
    }
    PINS.with(|slot| {
        if let Some(pin) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            pin.opacity = opacity;
        }
    });
}

fn append_pin_item(menu: HMENU, id: usize, label: &str) {
    let wide = to_wide_null(label);
    // SAFETY: `menu` is a live popup and `wide` is NUL-terminated.
    unsafe { AppendMenuW(menu, MF_STRING, id, wide.as_ptr()) };
}

fn with_image(hwnd: HWND) -> Option<RgbaImage> {
    PINS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .map(|pin| pin.image.clone())
    })
}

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

fn edit_pin(hwnd: HWND) {
    let Some(image) = with_image(hwnd) else {
        return;
    };
    if let Err(err) = crate::editor::win32::open_editor_window(image, None) {
        // SAFETY: `hwnd` is live.
        unsafe { show_error_box(hwnd, &err.to_string()) };
    }
}

fn paint_pin(hwnd: HWND) {
    let mut ps = PAINTSTRUCT {
        hdc: ptr::null_mut(),
        fErase: 0,
        rcPaint: RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        },
        fRestore: 0,
        fIncUpdate: 0,
        rgbReserved: [0; 32],
    };
    // SAFETY: Standard paint pair.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    if hdc.is_null() {
        return;
    }
    PINS.with(|slot| {
        let guard = slot.borrow();
        let Some(pin) = guard.get(&(hwnd as isize)) else {
            return;
        };
        let mut client = RECT {
            left: 0,
            top: 0,
            right: 0,
            bottom: 0,
        };
        // SAFETY: Painting this pin's pixels into its client area. `pin.bgra` stays borrowed.
        unsafe {
            GetClientRect(hwnd, &mut client);
            let brush = GetStockObject(WHITE_BRUSH);
            FillRect(hdc, &client, brush);
            SetStretchBltMode(hdc, 3);
            let mut bmi: BITMAPINFO = zeroed();
            bmi.bmiHeader.biSize = u32::try_from(size_of::<BITMAPINFOHEADER>()).unwrap_or(40);
            bmi.bmiHeader.biWidth = i32::try_from(pin.image.width()).unwrap_or(1);
            bmi.bmiHeader.biHeight = -i32::try_from(pin.image.height()).unwrap_or(1);
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;
            StretchDIBits(
                hdc,
                0,
                0,
                client.right,
                client.bottom,
                0,
                0,
                bmi.bmiHeader.biWidth,
                i32::try_from(pin.image.height()).unwrap_or(1),
                pin.bgra.as_ptr().cast(),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
        }
    });
    // SAFETY: Matches `BeginPaint`.
    unsafe { EndPaint(hwnd, &ps) };
}
