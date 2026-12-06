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

/// Maximum number of stacked frames before the session stops.
#[cfg(windows)]
const MAX_FRAMES: usize = 60;

#[cfg(windows)]
static SCROLL_IN_FLIGHT: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
static SCROLL_STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

#[cfg(windows)]
static SCROLL_RESULT: std::sync::Mutex<Option<Result<riftshot_core::image_buf::RgbaImage>>> =
    std::sync::Mutex::new(None);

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
pub(crate) fn drain_completed_result() -> Option<Result<riftshot_core::image_buf::RgbaImage>> {
    match SCROLL_RESULT.lock() {
        Ok(mut guard) => guard.take(),
        Err(poisoned) => poisoned.into_inner().take(),
    }
}

/// Runs the interactive scroll-capture flow: select a region, auto-scroll off-thread, stitch, open the editor.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the background worker has been launched, or when the user
///   cancelled the initial region selection.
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

    let (first, _action, region) = selection;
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
        // SAFETY: Moving the pointer onto the captured region so wheel events reach its window.
        unsafe { SetCursorPos(center_x, center_y) };

        let mut consecutive_duplicates = 0u32;
        let outcome: Result<riftshot_core::image_buf::RgbaImage> = (|| {
            for _ in 0..MAX_FRAMES {
                // SAFETY: `GetAsyncKeyState` is thread-safe and has no preconditions.
                let esc_pressed = unsafe { GetAsyncKeyState(i32::from(VK_ESCAPE)) } < 0;
                if esc_pressed || SCROLL_STOP.load(Ordering::Relaxed) {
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
                std::thread::sleep(std::time::Duration::from_millis(FRAME_DELAY_MS));
                let frame = capture_virtual_rect_rgba(left, top, px_width, px_height)?;
                match session.push_frame(frame) {
                    ScrollFrameStatus::Appended { new_rows, .. } if new_rows > 0 => {
                        consecutive_duplicates = 0;
                    }
                    ScrollFrameStatus::Appended { .. } | ScrollFrameStatus::Duplicate => {
                        consecutive_duplicates += 1;
                        if consecutive_duplicates >= 2 {
                            break;
                        }
                    }
                }
            }
            Ok(session.render()?)
        })();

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
