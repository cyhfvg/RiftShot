//! Auto-scrolling long-screenshot workflow for the Windows shell.
//!
//! The user selects a region once on the UI thread; the scroll-and-capture loop then runs on a
//! dedicated background worker thread so the Win32 message pump stays responsive and `Esc` can
//! stop capture early while keeping all frames gathered so far.

use anyhow::Result;

/// Number of wheel notches injected per step.
#[cfg(windows)]
const SCROLL_NOTCHES: i32 = 3;

/// Delay between a wheel injection and the follow-up capture, in milliseconds.
#[cfg(windows)]
const FRAME_DELAY_MS: u64 = 260;

/// Polling quantum during inter-frame delay so `Esc` and HUD clicks stop in `< 20ms`.
#[cfg(windows)]
const POLL_SLICE_MS: u64 = 20;

/// Maximum number of stacked frames before the session stops.
#[cfg(windows)]
const MAX_FRAMES: usize = 60;

#[cfg(windows)]
static SCROLL_IN_FLIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
static SCROLL_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
type ScrollOutcome = Result<(
    riftshot_core::image_buf::RgbaImage,
    crate::overlay::WinOverlayAction,
    riftshot_core::capture_math::LogicalRect,
)>;

#[cfg(windows)]
static SCROLL_RESULT: std::sync::Mutex<Option<ScrollOutcome>> = std::sync::Mutex::new(None);

#[cfg(windows)]
static SCROLL_WIDTH_CHANGED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
static SCROLL_COMPLETION_DEFERRED: std::sync::atomic::AtomicBool =
    std::sync::atomic::AtomicBool::new(false);

/// Requests an active Windows scroll-capture worker to stop early and emit its stitched frames.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Sets the cooperative stop flag checked between frames.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::scroll_capture::request_stop();
/// ```
#[cfg(windows)]
pub(crate) fn request_stop() {
    SCROLL_STOP.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// Takes the completed scroll-capture image or error produced by the background worker.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<Result<riftshot_core::image_buf::RgbaImage>>` - Pending completion payload, if any.
///
/// # Errors / Exceptions
/// * None. Recovers cleanly from a poisoned mutex by taking the inner value.
///
/// # Examples
/// ```ignore
/// if let Some(res) = riftshot_win_shell::scroll_capture::drain_completed_result() { /* ... */ }
/// ```
#[cfg(windows)]
pub(crate) fn drain_completed_result() -> Option<ScrollOutcome> {
    match SCROLL_RESULT.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

/// Takes whether the last completed scroll capture stopped because the frame width changed.
///
/// The flag stays set until this drain runs, so a later capture start cannot hide the alert
/// while the previous completion is still queued.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` when the worker reported [`riftshot_core::scroll_capture::ScrollFrameStatus::WidthMismatch`].
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if riftshot_win_shell::scroll_capture::drain_width_changed() { /* tell the user */ }
/// ```
#[cfg(windows)]
pub(crate) fn drain_width_changed() -> bool {
    SCROLL_WIDTH_CHANGED.swap(false, std::sync::atomic::Ordering::AcqRel)
}

/// Remembers that scroll-capture completion arrived while a selection overlay was open.
///
/// The result stays queued until [`repost_deferred_completion`] runs after the overlay closes.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Marks the completion as deferred.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::scroll_capture::defer_completion();
/// ```
#[cfg(windows)]
pub(crate) fn defer_completion() {
    SCROLL_COMPLETION_DEFERRED.store(true, std::sync::atomic::Ordering::Release);
}

/// Posts `WM_SCROLL_CAPTURE_DONE` again when a completion was deferred behind an overlay.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Posts the tray completion message when a deferral was pending.
///
/// # Errors / Exceptions
/// * None. A missing tray window leaves the result queued for the next completion message.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::scroll_capture::repost_deferred_completion();
/// ```
#[cfg(windows)]
pub(crate) fn repost_deferred_completion() {
    if !SCROLL_COMPLETION_DEFERRED.swap(false, std::sync::atomic::Ordering::AcqRel) {
        return;
    }
    let notify_hwnd = crate::tray::win32::tray_owner_hwnd();
    if notify_hwnd.is_null() {
        SCROLL_COMPLETION_DEFERRED.store(true, std::sync::atomic::Ordering::Release);
        return;
    }
    // SAFETY: Posting completion notification back to the UI thread's hidden tray window.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW(
            notify_hwnd,
            crate::tray::win32::WM_SCROLL_CAPTURE_DONE,
            0,
            0,
        );
    }
}

/// Runs the interactive scroll-capture flow: select a region, auto-scroll off-thread, stitch, open the editor.
///
/// Stops after two unchanged frames, or immediately when a later frame's width differs from the previous capture.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the background worker has been launched, or when the user
///   cancelled the initial region selection. A later width mismatch stops the worker and is
///   reported to the user on the UI thread.
///
/// # Errors / Exceptions
/// * Returns an error when the initial selection overlay fails.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::scroll_capture::start_scroll_capture()?;
/// ```
#[cfg(windows)]
pub fn start_scroll_capture() -> Result<()> {
    use std::sync::atomic::Ordering;

    use riftshot_core::capture_math::LogicalRect;
    use riftshot_core::scroll_capture::{ScrollFrameStatus, ScrollStitchSession};
    use windows_sys::Win32::Foundation::HWND;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
        VK_ESCAPE,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, PostMessageW, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN,
        SM_YVIRTUALSCREEN, SetCursorPos,
    };

    use crate::overlay::WinOverlayAction;
    use crate::overlay::win32::run_selection_overlay;
    use crate::screen::win32::capture_virtual_rect_rgba;

    if SCROLL_IN_FLIGHT.swap(true, Ordering::AcqRel) {
        request_stop();
        return Ok(());
    }
    SCROLL_STOP.store(false, Ordering::Relaxed);

    // The overlay freezes the desktop before the user finishes the selection, so the
    // coverage baseline must be the monitor layout from that same moment.
    let initial_monitors = crate::screen::win32::enumerate_monitors().unwrap_or_default();

    let selection = match run_selection_overlay(WinOverlayAction::Edit) {
        Ok(Some(sel)) => sel,
        Ok(None) => {
            SCROLL_IN_FLIGHT.store(false, Ordering::Release);
            return Ok(());
        }
        Err(err) => {
            SCROLL_IN_FLIGHT.store(false, Ordering::Release);
            return Err(err);
        }
    };

    let (first, action, region) = selection;
    let notify_hwnd_raw = crate::tray::win32::tray_owner_hwnd() as isize;
    let LogicalRect {
        x,
        y,
        width,
        height,
    } = region;
    // SAFETY: Querying virtual-desktop physical bounds to clamp mixed-DPI scroll regions safely.
    let (vx, vy, vw, vh) = unsafe {
        (
            GetSystemMetrics(SM_XVIRTUALSCREEN),
            GetSystemMetrics(SM_YVIRTUALSCREEN),
            GetSystemMetrics(SM_CXVIRTUALSCREEN).max(1),
            GetSystemMetrics(SM_CYVIRTUALSCREEN).max(1),
        )
    };
    let left = (x.round() as i32).clamp(vx, vx.saturating_add(vw - 1));
    let top = (y.round() as i32).clamp(vy, vy.saturating_add(vh - 1));
    let max_w = vx.saturating_add(vw).saturating_sub(left).max(1) as u32;
    let max_h = vy.saturating_add(vh).saturating_sub(top).max(1) as u32;
    let px_width = (width.round().max(1.0) as u32).min(max_w);
    let px_height = (height.round().max(1.0) as u32).min(max_h);
    let center_x = left + i32::try_from(px_width / 2).unwrap_or(0);
    let center_y = top + i32::try_from(px_height / 2).unwrap_or(0);

    std::thread::spawn(move || {
        let mut session = ScrollStitchSession::new(0);
        session.push_frame(first);
        let hud = create_scroll_hud(left + i32::try_from(px_width).unwrap_or(0), top);
        // Clear any stale Esc transition bit before entering the capture loop.
        // SAFETY: `GetAsyncKeyState` is thread-safe and has no preconditions.
        unsafe {
            let _ = GetAsyncKeyState(i32::from(VK_ESCAPE));
            SetCursorPos(center_x, center_y);
        }

        let mut consecutive_duplicates = 0u32;
        let mut frames_captured = 1usize;
        let mut width_changed = false;
        update_scroll_hud(hud, frames_captured);
        let outcome: ScrollOutcome = (|| {
            for _ in 0..MAX_FRAMES {
                if scroll_should_stop(hud) {
                    break;
                }
                let mut input = INPUT {
                    r#type: INPUT_MOUSE,
                    Anonymous: INPUT_0 {
                        mi: MOUSEINPUT {
                            dx: 0,
                            dy: 0,
                            mouseData: (-120i32 * SCROLL_NOTCHES) as u32,
                            dwFlags: MOUSEEVENTF_WHEEL,
                            time: 0,
                            dwExtraInfo: 0,
                        },
                    },
                };
                // SAFETY: `input` is a valid single mouse event.
                let sent = unsafe { SendInput(1, &raw mut input, size_of::<INPUT>() as i32) };
                if sent != 1 {
                    break;
                }
                let mut elapsed = 0u64;
                let mut stopped_during_wait = false;
                while elapsed < FRAME_DELAY_MS {
                    std::thread::sleep(std::time::Duration::from_millis(POLL_SLICE_MS));
                    elapsed += POLL_SLICE_MS;
                    if scroll_should_stop(hud) {
                        stopped_during_wait = true;
                        break;
                    }
                }
                if stopped_during_wait {
                    break;
                }
                if !scroll_region_fits_desktop(left, top, px_width, px_height, &initial_monitors) {
                    width_changed = true;
                    break;
                }
                let frame = capture_virtual_rect_rgba(left, top, px_width, px_height)?;
                match session.push_frame(frame) {
                    ScrollFrameStatus::Appended { new_rows, .. } if new_rows > 0 => {
                        consecutive_duplicates = 0;
                        frames_captured += 1;
                        update_scroll_hud(hud, frames_captured);
                    }
                    ScrollFrameStatus::Appended { .. } | ScrollFrameStatus::Duplicate => {
                        consecutive_duplicates += 1;
                        if consecutive_duplicates >= 2 {
                            break;
                        }
                    }
                    ScrollFrameStatus::WidthMismatch => {
                        width_changed = true;
                        break;
                    }
                }
            }
            Ok((session.render()?, action, region))
        })();

        SCROLL_WIDTH_CHANGED.store(width_changed, Ordering::Release);

        destroy_scroll_hud(hud);

        match SCROLL_RESULT.lock() {
            Ok(mut guard) => *guard = Some(outcome),
            Err(poisoned) => *poisoned.into_inner() = Some(outcome),
        }
        SCROLL_IN_FLIGHT.store(false, Ordering::Release);

        let notify_hwnd = notify_hwnd_raw as HWND;
        if !notify_hwnd.is_null() {
            // SAFETY: Posting completion notification back to the UI thread's hidden tray window.
            unsafe {
                PostMessageW(
                    notify_hwnd,
                    crate::tray::win32::WM_SCROLL_CAPTURE_DONE,
                    0,
                    0,
                );
            }
        }
    });

    Ok(())
}

/// Returns whether every part of the original scroll rectangle that started on a monitor is still on one.
///
/// A selection may include a virtual-desktop gap between monitors. Those gap pixels were never on a
/// display, so an unchanged layout must not stop capture. Capture stops when a pixel that started on
/// a monitor is no longer covered, without shifting or clipping the rectangle.
///
/// # Arguments
/// * `left` - Original capture left edge in virtual-screen pixels.
/// * `top` - Original capture top edge in virtual-screen pixels.
/// * `px_width` - Original capture width in pixels.
/// * `px_height` - Original capture height in pixels.
/// * `initial_monitors` - Monitor rectangles recorded when scrolling capture started.
///
/// # Returns
/// * `bool` - `true` when the starting on-monitor pixels are still covered.
///
/// # Errors / Exceptions
/// * None. A failed monitor enumeration is treated as the region no longer fitting.
///
/// # Examples
/// ```ignore
/// if !scroll_region_fits_desktop(left, top, px_width, px_height, &initial_monitors) { /* stop */ }
/// ```
#[cfg(windows)]
fn scroll_region_fits_desktop(
    left: i32,
    top: i32,
    px_width: u32,
    px_height: u32,
    initial_monitors: &[crate::screen::MonitorInfo],
) -> bool {
    let Ok(monitors) = crate::screen::win32::enumerate_monitors() else {
        return false;
    };
    if initial_monitors.is_empty() {
        return region_covered_by_monitors(left, top, px_width, px_height, &monitors);
    }
    region_coverage_preserved(left, top, px_width, px_height, initial_monitors, &monitors)
}

/// Returns whether every region pixel covered at capture start is still covered now.
///
/// # Arguments
/// * `left` - Region left edge in virtual-screen pixels.
/// * `top` - Region top edge in virtual-screen pixels.
/// * `px_width` - Region width in pixels.
/// * `px_height` - Region height in pixels.
/// * `initial_monitors` - Monitors present when capture started.
/// * `current_monitors` - Monitors present now.
///
/// # Returns
/// * `bool` - `true` when no starting on-monitor pixel has fallen off every current monitor.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(region_coverage_preserved(0, 0, 100, 100, &start, &now));
/// ```
#[cfg(windows)]
fn region_coverage_preserved(
    left: i32,
    top: i32,
    px_width: u32,
    px_height: u32,
    initial_monitors: &[crate::screen::MonitorInfo],
    current_monitors: &[crate::screen::MonitorInfo],
) -> bool {
    let right = left.saturating_add(i32::try_from(px_width).unwrap_or(i32::MAX));
    let bottom = top.saturating_add(i32::try_from(px_height).unwrap_or(i32::MAX));
    if right <= left || bottom <= top {
        return false;
    }

    let mut uncovered = vec![(left, top, right, bottom)];
    for monitor in current_monitors {
        let mut next = Vec::new();
        for rect in uncovered {
            subtract_monitor_rect(rect, monitor_rect(monitor), &mut next);
        }
        uncovered = next;
        if uncovered.is_empty() {
            return true;
        }
    }
    uncovered
        .iter()
        .all(|piece| !rect_intersects_any_monitor(*piece, initial_monitors))
}

/// Returns the virtual-screen pixel rectangle of one monitor.
///
/// # Arguments
/// * `monitor` - Monitor whose physical bounds should be returned.
///
/// # Returns
/// * `(i32, i32, i32, i32)` - `(left, top, right, bottom)` in virtual-screen pixels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let bounds = monitor_rect(&monitor);
/// ```
#[cfg(windows)]
fn monitor_rect(monitor: &crate::screen::MonitorInfo) -> (i32, i32, i32, i32) {
    (
        monitor.physical_x,
        monitor.physical_y,
        monitor
            .physical_x
            .saturating_add(i32::try_from(monitor.physical_width).unwrap_or(i32::MAX)),
        monitor
            .physical_y
            .saturating_add(i32::try_from(monitor.physical_height).unwrap_or(i32::MAX)),
    )
}

/// Returns whether `rect` overlaps any monitor rectangle.
///
/// # Arguments
/// * `rect` - Piece as `(left, top, right, bottom)`.
/// * `monitors` - Monitor rectangles to test.
///
/// # Returns
/// * `bool` - `true` when the piece overlaps at least one monitor.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(rect_intersects_any_monitor((0, 0, 10, 10), &monitors));
/// ```
#[cfg(windows)]
fn rect_intersects_any_monitor(
    rect: (i32, i32, i32, i32),
    monitors: &[crate::screen::MonitorInfo],
) -> bool {
    let (left, top, right, bottom) = rect;
    monitors.iter().any(|monitor| {
        let (monitor_left, monitor_top, monitor_right, monitor_bottom) = monitor_rect(monitor);
        left < monitor_right && right > monitor_left && top < monitor_bottom && bottom > monitor_top
    })
}

/// Returns whether `left/top/px_width/px_height` is fully covered by the given monitor rectangles.
///
/// The virtual-screen bounding box can contain gaps between monitors. Coverage is checked against
/// each monitor rectangle so a region in such a gap does not count as still on the desktop.
///
/// # Arguments
/// * `left` - Region left edge in virtual-screen pixels.
/// * `top` - Region top edge in virtual-screen pixels.
/// * `px_width` - Region width in pixels.
/// * `px_height` - Region height in pixels.
/// * `monitors` - Current monitor rectangles in the same virtual-screen pixel space.
///
/// # Returns
/// * `bool` - `true` when the monitor union covers the whole region.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(region_covered_by_monitors(0, 0, 100, 100, &monitors));
/// ```
#[cfg(windows)]
fn region_covered_by_monitors(
    left: i32,
    top: i32,
    px_width: u32,
    px_height: u32,
    monitors: &[crate::screen::MonitorInfo],
) -> bool {
    let right = left.saturating_add(i32::try_from(px_width).unwrap_or(i32::MAX));
    let bottom = top.saturating_add(i32::try_from(px_height).unwrap_or(i32::MAX));
    if right <= left || bottom <= top {
        return false;
    }

    let mut uncovered = vec![(left, top, right, bottom)];
    for monitor in monitors {
        let monitor_right = monitor
            .physical_x
            .saturating_add(i32::try_from(monitor.physical_width).unwrap_or(i32::MAX));
        let monitor_bottom = monitor
            .physical_y
            .saturating_add(i32::try_from(monitor.physical_height).unwrap_or(i32::MAX));
        let mut next = Vec::new();
        for rect in uncovered {
            subtract_monitor_rect(
                rect,
                (
                    monitor.physical_x,
                    monitor.physical_y,
                    monitor_right,
                    monitor_bottom,
                ),
                &mut next,
            );
        }
        uncovered = next;
        if uncovered.is_empty() {
            return true;
        }
    }
    uncovered.is_empty()
}

/// Removes the overlap with `monitor` from `rect` and appends any leftover pieces to `out`.
///
/// # Arguments
/// * `rect` - Uncovered piece as `(left, top, right, bottom)`.
/// * `monitor` - Monitor rectangle as `(left, top, right, bottom)`.
/// * `out` - Destination for the pieces of `rect` that the monitor does not cover.
///
/// # Returns
/// * `()` - Appends zero or more leftover rectangles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// subtract_monitor_rect((0, 0, 10, 10), (0, 0, 4, 10), &mut leftovers);
/// ```
#[cfg(windows)]
fn subtract_monitor_rect(
    rect: (i32, i32, i32, i32),
    monitor: (i32, i32, i32, i32),
    out: &mut Vec<(i32, i32, i32, i32)>,
) {
    let (left, top, right, bottom) = rect;
    let (monitor_left, monitor_top, monitor_right, monitor_bottom) = monitor;
    let overlap_left = left.max(monitor_left);
    let overlap_top = top.max(monitor_top);
    let overlap_right = right.min(monitor_right);
    let overlap_bottom = bottom.min(monitor_bottom);
    if overlap_left >= overlap_right || overlap_top >= overlap_bottom {
        out.push(rect);
        return;
    }
    if top < overlap_top {
        out.push((left, top, right, overlap_top));
    }
    if overlap_bottom < bottom {
        out.push((left, overlap_bottom, right, bottom));
    }
    if left < overlap_left {
        out.push((left, overlap_top, overlap_left, overlap_bottom));
    }
    if overlap_right < right {
        out.push((overlap_right, overlap_top, right, overlap_bottom));
    }
}

/// Captures `WDA_EXCLUDEFROMCAPTURE` (`0x00000011`) constant so the floating HUD never appears in screenshots.
#[cfg(windows)]
const WDA_EXCLUDE_FROM_CAPTURE: u32 = 0x0000_0011;

/// Atomic frame counter displayed by the floating scroll-capture HUD.
#[cfg(windows)]
static SCROLL_HUD_FRAMES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(1);

/// Creates a lightweight capture-excluded floating pill HUD showing frame count and click-to-stop.
///
/// # Arguments
/// * `anchor_right` - Virtual-screen right edge of the captured region in pixels.
/// * `anchor_top` - Virtual-screen top edge of the captured region in pixels.
///
/// # Returns
/// * `windows_sys::Win32::Foundation::HWND` - Live HUD window handle, or null on failure.
///
/// # Errors / Exceptions
/// * None. Failures return a null handle so scroll capture still proceeds cleanly.
///
/// # Examples
/// ```ignore
/// let hud = create_scroll_hud(1200, 100);
/// ```
#[cfg(windows)]
fn create_scroll_hud(anchor_right: i32, anchor_top: i32) -> windows_sys::Win32::Foundation::HWND {
    use std::ptr;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, IDC_HAND, LoadCursorW, RegisterClassW, SW_SHOWNOACTIVATE,
        SetWindowDisplayAffinity, ShowWindow, WNDCLASSW, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TOPMOST, WS_POPUP,
    };

    let class_name = crate::screen::to_wide_null("RiftShotScrollHudWnd");
    // SAFETY: Current module handle has no preconditions.
    let hinst = unsafe { GetModuleHandleW(ptr::null()) };
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(scroll_hud_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinst,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard hand cursor indicating click-to-stop.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_HAND) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: class_name.as_ptr(),
    };
    // SAFETY: Valid `WNDCLASSW`.
    unsafe { RegisterClassW(&wc) };

    let w = 230;
    let h = 34;
    let x = (anchor_right - w - 12).max(12);
    let y = (anchor_top - h - 8).max(12);
    let empty = crate::screen::to_wide_null("");
    // SAFETY: Creating a non-activating topmost HUD popup on the worker thread.
    let hwnd = unsafe {
        CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name.as_ptr(),
            empty.as_ptr(),
            WS_POPUP,
            x,
            y,
            w,
            h,
            ptr::null_mut(),
            ptr::null_mut(),
            hinst,
            ptr::null(),
        )
    };
    if !hwnd.is_null() {
        // SAFETY: Excludes the HUD from `BitBlt` / desktop capture on Windows 10 2004+.
        unsafe {
            let _ = SetWindowDisplayAffinity(hwnd, WDA_EXCLUDE_FROM_CAPTURE);
            crate::modern_ui::win32::apply_modern_window_chrome(hwnd, true, None);
            ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        }
    }
    hwnd
}

/// Updates the floating scroll-capture HUD with the latest captured frame count.
///
/// # Arguments
/// * `hud` - HUD window handle (may be null).
/// * `frames` - Total frames stitched so far.
///
/// # Returns
/// * `()` - Stores count and triggers a repaint.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// update_scroll_hud(hud, 5);
/// ```
#[cfg(windows)]
fn update_scroll_hud(hud: windows_sys::Win32::Foundation::HWND, frames: usize) {
    SCROLL_HUD_FRAMES.store(frames, std::sync::atomic::Ordering::Relaxed);
    if !hud.is_null() {
        // SAFETY: Invalidating the worker-owned HUD window.
        unsafe { windows_sys::Win32::Graphics::Gdi::InvalidateRect(hud, std::ptr::null(), 0) };
    }
}

/// Pumps HUD messages and checks whether `Esc` was pressed or a stop was requested.
///
/// # Arguments
/// * `hud` - HUD window handle (may be null).
///
/// # Returns
/// * `bool` - `true` if scroll capture should stop immediately.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if scroll_should_stop(hud) { break; }
/// ```
#[cfg(windows)]
fn scroll_should_stop(hud: windows_sys::Win32::Foundation::HWND) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
    };

    if !hud.is_null() {
        // SAFETY: Zero-initialized `MSG` for pumping worker-thread HUD clicks/paints.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        // SAFETY: Non-blocking message pump on the worker thread's own HUD window.
        while unsafe { PeekMessageW(&mut msg, hud, 0, 0, PM_REMOVE) } != 0 {
            // SAFETY: Standard Win32 dispatch pair.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
    // Check both current held bit (0x8000) and edge-triggered bit (0x0001) so quick Esc taps are never missed.
    // SAFETY: `GetAsyncKeyState` is thread-safe and has no preconditions.
    let esc_state = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) } as u16;
    (esc_state & 0x8001) != 0 || SCROLL_STOP.load(std::sync::atomic::Ordering::Relaxed)
}

/// Destroys the worker-thread floating scroll-capture HUD window if created.
///
/// # Arguments
/// * `hud` - HUD window handle (may be null).
///
/// # Returns
/// * `()` - Releases the window handle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// destroy_scroll_hud(hud);
/// ```
#[cfg(windows)]
fn destroy_scroll_hud(hud: windows_sys::Win32::Foundation::HWND) {
    if !hud.is_null() {
        // SAFETY: Destroying the worker-thread HUD window before the thread exits.
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(hud) };
    }
}

/// Win32 window procedure for the floating scroll-capture HUD pill.
///
/// # Arguments
/// * `hwnd` - HUD window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `windows_sys::Win32::Foundation::LRESULT` - Standard Win32 message result.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(scroll_hud_wnd_proc);
/// ```
#[cfg(windows)]
unsafe extern "system" fn scroll_hud_wnd_proc(
    hwnd: windows_sys::Win32::Foundation::HWND,
    msg: u32,
    wparam: windows_sys::Win32::Foundation::WPARAM,
    lparam: windows_sys::Win32::Foundation::LPARAM,
) -> windows_sys::Win32::Foundation::LRESULT {
    use windows_sys::Win32::Foundation::RECT;
    use windows_sys::Win32::Graphics::Gdi::{BeginPaint, DeleteObject, EndPaint, PAINTSTRUCT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        DefWindowProcW, GetClientRect, WM_ERASEBKGND, WM_LBUTTONDOWN, WM_PAINT,
    };

    match msg {
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            request_stop();
            0
        }
        WM_PAINT => {
            // SAFETY: Standard paint pair on the HUD window.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint`.
            let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
            let mut rc = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            // SAFETY: Querying client rect of live HUD window.
            unsafe { GetClientRect(hwnd, &mut rc) };
            let cw = (rc.right - rc.left).max(1);
            let ch = (rc.bottom - rc.top).max(1);
            // SAFETY: Offscreen 32bpp DIB rendering.
            let dib_opt = unsafe { crate::modern_ui::win32::OffscreenDib::create(hdc, cw, ch) };
            if let Some(mut dib) = dib_opt {
                {
                    let mut surf = dib.surface();
                    surf.clear(crate::modern_ui::DesignTokens::SURFACE_TILE_1);
                }
                let frames = SCROLL_HUD_FRAMES.load(std::sync::atomic::Ordering::Relaxed);
                let label =
                    crate::state::wtr_args("scroll.hud.status", &[("frames", &frames.to_string())]);
                let font = crate::ui::gdi::create_ui_font_weighted(
                    13,
                    crate::ui::gdi::UiFontWeight::Semibold,
                    false,
                );
                // SAFETY: Drawing centered label on `dib.hdc()` and presenting to `hdc`.
                unsafe {
                    crate::ui::gdi::draw_centered_label(
                        dib.hdc(),
                        crate::ui::UiRect::new(0, 0, cw, ch),
                        &label,
                        font,
                        crate::modern_ui::DesignTokens::ON_DARK,
                    );
                    if !font.is_null() {
                        DeleteObject(font);
                    }
                    dib.present(hdc);
                }
            }
            // SAFETY: Matches `BeginPaint`.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        // SAFETY: Forwarding unhandled messages to default window proc.
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

/// Reports that scroll capture requires the native Windows shell.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - Always an error on non-Windows targets.
///
/// # Errors / Exceptions
/// * Always returns an error describing the platform restriction.
///
/// # Examples
/// ```
/// assert!(riftshot_win_shell::scroll_capture::start_scroll_capture().is_err());
/// ```
#[cfg(not(windows))]
pub fn start_scroll_capture() -> Result<()> {
    Err(anyhow::anyhow!(
        "scroll capture requires the native Windows shell"
    ))
}

#[cfg(all(test, windows))]
mod tests {
    use super::region_covered_by_monitors;
    use crate::screen::MonitorInfo;
    use riftshot_core::capture_math::DisplayGeometry;

    fn monitor(x: i32, y: i32, width: u32, height: u32) -> MonitorInfo {
        MonitorInfo {
            id: 0,
            name: "DISPLAY".to_string(),
            geometry: DisplayGeometry::new(
                f64::from(x),
                f64::from(y),
                f64::from(width),
                f64::from(height),
                1.0,
            ),
            physical_x: x,
            physical_y: y,
            physical_width: width,
            physical_height: height,
            is_primary: x == 0 && y == 0,
        }
    }

    #[test]
    fn region_in_a_monitor_gap_is_not_covered() {
        let monitors = [monitor(0, 0, 1920, 1080), monitor(1920, 200, 1280, 880)];
        assert!(!region_covered_by_monitors(2000, 0, 400, 120, &monitors));
        assert!(region_covered_by_monitors(100, 100, 400, 300, &monitors));
        assert!(region_covered_by_monitors(1800, 240, 240, 200, &monitors));
    }

    #[test]
    fn unchanged_gap_selection_keeps_starting_coverage() {
        let monitors = [monitor(0, 0, 1920, 1080), monitor(1920, 200, 1280, 880)];
        assert!(super::region_coverage_preserved(
            1800, 0, 400, 400, &monitors, &monitors
        ));
        // Width 640 still covers this region, which ends at x=2200. Width 200 ends at
        // x=2120, so the strip from 2120 to 2200 is a real coverage loss.
        let still_covered = [monitor(0, 0, 1920, 1080), monitor(1920, 200, 640, 880)];
        assert!(super::region_coverage_preserved(
            1800,
            240,
            400,
            200,
            &monitors,
            &still_covered
        ));
        let shrunk = [monitor(0, 0, 1920, 1080), monitor(1920, 200, 200, 880)];
        assert!(!super::region_coverage_preserved(
            1800, 240, 400, 200, &monitors, &shrunk
        ));
    }
}
