//! `riftshot-win-shell`: Thin native Windows shell (Win32 / Per-Monitor DPI v2 / GDI capture /
//! tray / customizable global & editor hotkeys / `i18n` / modern macOS-aligned overlay, editor,
//! stitcher, About, Settings, and manual Software Update windows) backed by `riftshot-core`.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

pub mod autostart;
#[cfg(windows)]
pub mod capture_delay;
mod clipboard_file;
#[cfg(windows)]
pub mod console;
pub mod dialogs;
pub mod editor;
#[cfg(windows)]
mod history_menu;
pub mod icons;
pub mod modern_ui;
pub mod overlay;
#[cfg(windows)]
pub mod pin;
pub mod screen;
#[cfg(windows)]
pub mod scroll_capture;
pub mod state;
pub mod stitcher;
pub mod tray;
#[cfg(windows)]
mod tray_menu;
pub mod ui;
pub mod update;

#[cfg(windows)]
pub use console::attach_parent_console;

use anyhow::Result;

/// Launches the persistent native Windows thin shell (system tray, global hotkeys, overlay, editor, stitcher).
///
/// On non-Windows targets, returns an informative error explaining that the Win32 shell only runs on Windows.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the Windows event loop exits cleanly.
///
/// # Errors / Exceptions
/// * Returns an error on non-Windows platforms or if Win32 tray initialization fails.
///
/// # Examples
/// ```no_run
/// riftshot_win_shell::run_windows_shell().unwrap();
/// ```
pub fn run_windows_shell() -> Result<()> {
    #[cfg(windows)]
    {
        if !acquire_single_instance() {
            return Ok(());
        }
        match autostart::set_enabled(state::current_settings().launch_at_login) {
            Ok(()) => {}
            Err(err) => tracing::warn!(%err, "unable to sync autostart registration"),
        }
        tray::win32::run_tray_event_loop()
    }
    #[cfg(not(windows))]
    {
        Err(anyhow::anyhow!(
            "riftshot-win-shell native UI is only supported on Windows targets"
        ))
    }
}

/// Acquires the named per-user Windows single-instance mutex for `RiftShot`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<SingleInstanceGuard>` - Guard keeping the mutex alive, or `None` if another instance holds it.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let Some(_guard) = acquire_single_instance() else { return Ok(()); };
/// ```
#[cfg(windows)]
fn acquire_single_instance() -> bool {
    use windows_sys::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
    use windows_sys::Win32::System::Threading::CreateMutexW;

    let name: Vec<u16> = "Local\\RiftShot-Singleton\0".encode_utf16().collect();
    // SAFETY: The name is NUL-terminated and the returned handle stays alive for the process.
    let handle = unsafe { CreateMutexW(std::ptr::null(), 0, name.as_ptr()) };
    if handle.is_null() {
        return true;
    }
    // SAFETY: `GetLastError` has no preconditions.
    unsafe { GetLastError() != ERROR_ALREADY_EXISTS }
}
