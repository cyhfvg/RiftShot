//! Bridge invoking the statically linked macOS Swift thin shell (`macos/RiftShotMac`).

use anyhow::{Result, anyhow};

#[cfg(all(target_os = "macos", feature = "macos-shell"))]
unsafe extern "C" {
    /// Entry point exported via `@_cdecl("riftshot_mac_run_app")` in `macos/RiftShotMac/AppDelegate.swift`.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `i32` - `0` on clean exit, non-zero on initialization failure.
    ///
    /// # Safety
    /// * Must be called on the macOS main thread with `libriftshot_mac_shell.a` linked.
    ///
    /// # Errors / Exceptions
    /// * Never unwinds across the C ABI boundary.
    ///
    /// # Examples
    /// ```ignore
    /// let status = unsafe { riftshot_mac_run_app() };
    /// ```
    fn riftshot_mac_run_app() -> i32;
}

/// Launches the native macOS Swift / `AppKit` / `ScreenCaptureKit` thin shell.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the `AppKit` run loop exits with status `0`.
///
/// # Errors / Exceptions
/// * Returns an error if built without `macos-shell` support, invoked on a non-macOS OS,
///   or if `riftshot_mac_run_app` returns a non-zero exit status.
///
/// # Examples
/// ```ignore
/// macos_bridge::run_macos_shell()?;
/// ```
pub fn run_macos_shell() -> Result<()> {
    // Keep all C ABI symbols in riftshot-core strongly linked for Swift FFI callers.
    riftshot_core::ffi::ensure_ffi_symbols_linked();

    #[cfg(all(target_os = "macos", feature = "macos-shell"))]
    {
        // SAFETY: `riftshot_mac_run_app` is statically linked from `libriftshot_mac_shell.a`
        // and runs on the process main thread.
        let code = unsafe { riftshot_mac_run_app() };
        if code == 0 {
            Ok(())
        } else {
            Err(anyhow!("macOS shell exited with code {code}"))
        }
    }

    #[cfg(not(all(target_os = "macos", feature = "macos-shell")))]
    {
        Err(anyhow!(
            "macOS native GUI shell is only available on macOS builds with the `macos-shell` feature enabled"
        ))
    }
}
