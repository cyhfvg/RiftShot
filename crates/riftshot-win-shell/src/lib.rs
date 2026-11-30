//! `riftshot-win-shell`: Thin native Windows shell (Win32 / Per-Monitor DPI v2 / GDI capture /
//! tray / customizable global & editor hotkeys / `i18n` / modern macOS-aligned overlay, editor,
//! stitcher, About, Settings, and manual Software Update windows) backed by `riftshot-core`.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]

#[cfg(windows)]
pub mod capture_delay;
#[cfg(windows)]
mod clipboard_file;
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
pub mod state;
pub mod stitcher;
pub mod tray;
#[cfg(windows)]
mod tray_menu;
pub mod ui;
pub mod update;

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
        tray::win32::run_tray_event_loop()
    }
    #[cfg(not(windows))]
    {
        Err(anyhow::anyhow!(
            "riftshot-win-shell native UI is only supported on Windows targets"
        ))
    }
}
