//! Auto-scrolling long-screenshot workflow for the Windows shell.
//!
//! The user selects a region once; the shell then scrolls that region with synthetic wheel
//! events, captures each step, and feeds the frames into
//! [`riftshot_core::scroll_capture::ScrollStitchSession`] until the content stops moving.

use anyhow::Result;

/// Number of wheel notches injected per step.
#[cfg(windows)]
const SCROLL_NOTCHES: i32 = 3;

/// Delay between a wheel injection and the follow-up capture, in milliseconds.
#[cfg(windows)]
const FRAME_DELAY_MS: u64 = 260;

/// Maximum number of stacked frames before the session stops (`0` means only stop on duplicates).
#[cfg(windows)]
const MAX_FRAMES: usize = 60;

/// Runs the interactive scroll-capture flow: select a region, auto-scroll, stitch, open the editor.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the stitched image was handed to the editor, or when the user
///   cancelled the initial region selection.
///
/// # Errors / Exceptions
/// * Returns an error when the region cannot be captured, the wheel event cannot be injected, or
///   the session has no frames to render.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::scroll_capture::start_scroll_capture()?;
/// ```
#[cfg(windows)]
pub fn start_scroll_capture() -> Result<()> {
    use riftshot_core::capture_math::LogicalRect;
    use riftshot_core::scroll_capture::{ScrollFrameStatus, ScrollStitchSession};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        INPUT, INPUT_0, INPUT_MOUSE, MOUSEEVENTF_WHEEL, MOUSEINPUT, SendInput,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;

    use crate::overlay::WinOverlayAction;
    use crate::overlay::win32::run_selection_overlay;
    use crate::screen::win32::capture_virtual_rect_rgba;

    let Some((first, _action, region)) = run_selection_overlay(WinOverlayAction::Edit)? else {
        return Ok(());
    };
    let LogicalRect {
        x,
        y,
        width,
        height,
    } = region;
    let left = x.round() as i32;
    let top = y.round() as i32;
    let px_width = width.round().max(1.0) as u32;
    let px_height = height.round().max(1.0) as u32;
    let center_x = left + i32::try_from(px_width / 2).unwrap_or(0);
    let center_y = top + i32::try_from(px_height / 2).unwrap_or(0);

    let mut session = ScrollStitchSession::new(0);
    session.push_frame(first);
    // SAFETY: Moving the pointer onto the captured region so wheel events reach its window.
    unsafe { SetCursorPos(center_x, center_y) };

    for _ in 0..MAX_FRAMES {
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
        // SAFETY: `input` is a valid single mouse event for the current thread's input queue.
        let sent = unsafe { SendInput(1, &raw mut input, size_of::<INPUT>() as i32) };
        if sent != 1 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(FRAME_DELAY_MS));
        let frame = capture_virtual_rect_rgba(left, top, px_width, px_height)?;
        match session.push_frame(frame) {
            ScrollFrameStatus::Appended { new_rows, .. } if new_rows > 0 => {}
            ScrollFrameStatus::Appended { .. } | ScrollFrameStatus::Duplicate => break,
        }
    }

    let stitched = session.render()?;
    crate::tray::win32::open_editor_from_coordinator(stitched, None);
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
