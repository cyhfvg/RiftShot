//! Enumerates on-screen Win32 windows under the frozen overlay and picks a capture rectangle.
//!
//! `WindowFromPoint` cannot be used while the overlay covers the desktop, so this module walks
//! Z-order with `EnumWindows` and skips the overlay itself.

use riftshot_core::capture_math::LogicalRect;
use riftshot_core::capture_pick::{PickRect, tightest_containing_rect};
use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
use windows_sys::Win32::Graphics::Dwm::{
    DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS, DwmGetWindowAttribute,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetWindowRect, IsIconic, IsWindowVisible,
};

use super::OverlayPickMode;

const MIN_PICK_PX: i32 = 8;

struct TopSearch {
    overlay: HWND,
    x: i32,
    y: i32,
    found: HWND,
}

struct ChildCollect {
    overlay: HWND,
    rects: Vec<PickRect>,
}

/// Returns the screen rectangle to highlight for `mode` at `(x, y)`.
///
/// Window mode uses the front-most visible window. Control mode uses the tightest visible
/// child inside that window, falling back to the window itself.
///
/// # Arguments
/// * `mode` - `Window` or `Control`. `Region` returns `None`.
/// * `x` - Screen X in physical pixels.
/// * `y` - Screen Y in physical pixels.
/// * `overlay` - Overlay window to ignore.
///
/// # Returns
/// * `Option<LogicalRect>` - Rectangle in the same pixel space as the Windows overlay.
///
/// # Errors / Exceptions
/// * None. Enumeration failure or an empty hit returns `None`.
///
/// # Examples
/// ```ignore
/// let _ = pick_logical_rect(OverlayPickMode::Window, 10, 10, hwnd);
/// ```
pub(super) fn pick_logical_rect(
    mode: OverlayPickMode,
    x: i32,
    y: i32,
    overlay: HWND,
) -> Option<LogicalRect> {
    if mode == OverlayPickMode::Region {
        return None;
    }
    let mut search = TopSearch {
        overlay,
        x,
        y,
        found: std::ptr::null_mut(),
    };
    // SAFETY: `search` stays alive for the duration of `EnumWindows`.
    unsafe {
        EnumWindows(
            Some(find_top_window),
            &mut search as *mut TopSearch as LPARAM,
        );
    }
    if search.found.is_null() {
        return None;
    }
    let picked = match mode {
        OverlayPickMode::Region => return None,
        OverlayPickMode::Window => visible_pick_rect(search.found, overlay)?,
        OverlayPickMode::Control => tightest_in_window(search.found, overlay, x, y)?,
    };
    Some(LogicalRect::new(
        f64::from(picked.x),
        f64::from(picked.y),
        f64::from(picked.width),
        f64::from(picked.height),
    ))
}

/// Finds the smallest visible child control rectangle inside `root` containing virtual-screen point `(x, y)`.
///
/// # Arguments
/// * `root` - Top-level window handle under the cursor.
/// * `overlay` - Capture overlay window handle to exclude.
/// * `x` - Cursor X in virtual-screen physical pixels.
/// * `y` - Cursor Y in virtual-screen physical pixels.
///
/// # Returns
/// * `Option<PickRect>` - Tightest visible child or root rectangle containing `(x, y)`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rect = tightest_in_window(root_hwnd, overlay_hwnd, 400, 300);
/// ```
fn tightest_in_window(root: HWND, overlay: HWND, x: i32, y: i32) -> Option<PickRect> {
    let mut collect = ChildCollect {
        overlay,
        rects: Vec::new(),
    };
    if let Some(rect) = visible_pick_rect(root, overlay) {
        collect.rects.push(rect);
    }
    // SAFETY: `collect` stays alive for the duration of `EnumChildWindows`.
    unsafe {
        EnumChildWindows(
            root,
            Some(collect_child),
            &mut collect as *mut ChildCollect as LPARAM,
        );
    }
    let idx = tightest_containing_rect(x, y, &collect.rects)?;
    collect.rects.get(idx).copied()
}

/// Returns the screen bounding box of `hwnd` when it is visible, unminimized, uncloaked, and not `overlay`.
///
/// # Arguments
/// * `hwnd` - Candidate window or control handle.
/// * `overlay` - Capture overlay handle to skip.
///
/// # Returns
/// * `Option<PickRect>` - Validated screen rectangle (`>= MIN_PICK_PX`), or `None`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = visible_pick_rect(hwnd, overlay);
/// ```
fn visible_pick_rect(hwnd: HWND, overlay: HWND) -> Option<PickRect> {
    if hwnd.is_null() || hwnd == overlay {
        return None;
    }
    // SAFETY: `hwnd` came from the window enumerator or is the overlay handle.
    let visible = unsafe { IsWindowVisible(hwnd) } != 0;
    // SAFETY: `hwnd` came from the window enumerator or is the overlay handle.
    let iconic = unsafe { IsIconic(hwnd) } != 0;
    if !visible || iconic || is_cloaked(hwnd) {
        return None;
    }
    let mut rect = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: `hwnd` is a live window handle from the enumerator; `rect` is a stack buffer.
    let dwm_ok = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS as u32,
            (&mut rect as *mut RECT).cast(),
            std::mem::size_of::<RECT>() as u32,
        )
    } == 0;
    // SAFETY: `rect` is a stack buffer owned by this call; `hwnd` outlives it.
    if !dwm_ok && unsafe { GetWindowRect(hwnd, &mut rect) } == 0 {
        return None;
    }
    let width = rect.right.saturating_sub(rect.left);
    let height = rect.bottom.saturating_sub(rect.top);
    if width < MIN_PICK_PX || height < MIN_PICK_PX {
        return None;
    }
    Some(PickRect::new(rect.left, rect.top, width, height))
}

/// Checks whether DWM has cloaked `hwnd` (e.g., hidden UWP background shell or inactive virtual desktop window).
///
/// # Arguments
/// * `hwnd` - Candidate window handle.
///
/// # Returns
/// * `bool` - `true` when `DWMWA_CLOAKED` is non-zero.
///
/// # Errors / Exceptions
/// * None. Failed attribute queries return `false`.
///
/// # Examples
/// ```ignore
/// if is_cloaked(hwnd) { return None; }
/// ```
fn is_cloaked(hwnd: HWND) -> bool {
    let mut cloaked = 0u32;
    // SAFETY: `cloaked` is a writable `u32` and `hwnd` is a window handle.
    let hr = unsafe {
        DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED as u32,
            &mut cloaked as *mut u32 as *mut core::ffi::c_void,
            4,
        )
    };
    hr == 0 && cloaked != 0
}

/// `EnumWindows` callback recording the frontmost visible top-level window containing `(search.x, search.y)`.
///
/// # Arguments
/// * `hwnd` - Enumerated top-level window handle.
/// * `lparam` - Pointer to mutable `TopSearch` state.
///
/// # Returns
/// * `BOOL` - `0` once a matching window is found (stopping enumeration); `1` to continue.
///
/// # Safety
/// * `lparam` must be a valid non-null `*mut TopSearch` passed by `EnumWindows`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { EnumWindows(Some(find_top_window), ptr) };
/// ```
unsafe extern "system" fn find_top_window(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `TopSearch` pointer passed to `EnumWindows`.
    let search = unsafe { &mut *(lparam as *mut TopSearch) };
    if let Some(rect) = visible_pick_rect(hwnd, search.overlay)
        && rect.contains(search.x, search.y)
    {
        search.found = hwnd;
        return 0;
    }
    1
}

/// `EnumChildWindows` callback appending each visible child control's screen rectangle to `ChildCollect`.
///
/// # Arguments
/// * `hwnd` - Enumerated child window handle.
/// * `lparam` - Pointer to mutable `ChildCollect` state.
///
/// # Returns
/// * `BOOL` - Always `1` (`TRUE`) to visit all descendants.
///
/// # Safety
/// * `lparam` must be a valid non-null `*mut ChildCollect` passed by `EnumChildWindows`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { EnumChildWindows(root, Some(collect_child), ptr) };
/// ```
unsafe extern "system" fn collect_child(hwnd: HWND, lparam: LPARAM) -> BOOL {
    // SAFETY: `lparam` is the `ChildCollect` pointer passed to `EnumChildWindows`.
    let collect = unsafe { &mut *(lparam as *mut ChildCollect) };
    if let Some(rect) = visible_pick_rect(hwnd, collect.overlay) {
        collect.rects.push(rect);
    }
    1
}
