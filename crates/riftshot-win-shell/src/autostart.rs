//! Per-user Windows autostart registration under `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`.
//!
//! The entry needs no elevation: it only writes a single string value for the current user, and
//! Windows launches the shell at sign-in exactly as if the user had started the executable.

#[cfg(windows)]
use std::os::windows::ffi::OsStrExt;

#[cfg(windows)]
use anyhow::anyhow;

use anyhow::Result;
#[cfg(windows)]
use windows_sys::Win32::Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS};
#[cfg(windows)]
use windows_sys::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegCreateKeyExW,
    RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW,
};

/// Registry key path holding per-user startup entries.
#[cfg(windows)]
const RUN_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

/// Registry value name identifying this application.
#[cfg(windows)]
const VALUE_NAME: &str = "RiftShot";

/// Returns whether the current user's startup entry exists and points at this executable.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` when `HKCU\...\Run\RiftShot` holds the canonical quoted executable path.
///
/// # Errors / Exceptions
/// * None. Registry failures report `false`.
///
/// # Examples
/// ```ignore
/// if !riftshot_win_shell::autostart::is_enabled() {
///     riftshot_win_shell::autostart::set_enabled(true)?;
/// }
/// ```
#[cfg(windows)]
#[must_use]
pub fn is_enabled() -> bool {
    let Some(expected) = launch_command() else {
        return false;
    };
    read_value().is_some_and(|value| value == expected)
}

/// Creates or removes the per-user startup entry for the current executable.
///
/// # Arguments
/// * `enabled` - `true` writes the quoted executable path, `false` deletes the value.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the registry now reflects `enabled`.
///
/// # Errors / Exceptions
/// * Returns an error when the executable path cannot be resolved, the registry key cannot be
///   opened for writing, or the value write/delete fails.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::autostart::set_enabled(cfg.launch_at_login)?;
/// ```
#[cfg(windows)]
pub fn set_enabled(enabled: bool) -> Result<()> {
    if enabled {
        let command =
            launch_command().ok_or_else(|| anyhow!("unable to resolve executable path"))?;
        write_value(&command)
    } else {
        delete_value()
    }
}

/// Builds the quoted command line Windows should launch at sign-in.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<String>` - Quoted absolute executable path, or `None` when resolution fails.
///
/// # Errors / Exceptions
/// * None. Resolution failures yield `None`.
///
/// # Examples
/// ```ignore
/// assert!(riftshot_win_shell::autostart::launch_command().is_some());
/// ```
#[cfg(windows)]
#[must_use]
fn launch_command() -> Option<String> {
    let exe = std::env::current_exe().ok()?;
    Some(format!("\"{}\"", exe.display()))
}

/// Reads the current startup value as UTF-16-decoded text.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<String>` - Stored value, or `None` when the key/value is absent or unreadable.
///
/// # Errors / Exceptions
/// * None. Registry failures yield `None`.
///
/// # Examples
/// ```ignore
/// let _ = riftshot_win_shell::autostart::read_value();
/// ```
#[cfg(windows)]
#[must_use]
fn read_value() -> Option<String> {
    let key = open_run_key(KEY_QUERY_VALUE)?;
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: `key` is an open registry handle, `buf`/`size` describe a live writable buffer.
    let status = unsafe {
        RegQueryValueExW(
            key,
            to_wide(VALUE_NAME).as_ptr(),
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            buf.as_mut_ptr().cast(),
            &raw mut size,
        )
    };
    // SAFETY: Closing the handle opened by `open_run_key`.
    unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return None;
    }
    let len = (size as usize / 2).min(buf.len());
    let end = buf[..len].iter().position(|&c| c == 0).unwrap_or(len);
    Some(String::from_utf16_lossy(&buf[..end]))
}

/// Writes the quoted executable path into the startup key.
///
/// # Arguments
/// * `command` - Command line string stored as `REG_SZ`.
///
/// # Returns
/// * `Result<()>` - `Ok(())` after the value is committed.
///
/// # Errors / Exceptions
/// * Returns an error when the key cannot be created or the value cannot be written.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::autostart::write_value("\"C:\\RiftShot\\RiftShot.exe\"")?;
/// ```
#[cfg(windows)]
fn write_value(command: &str) -> Result<()> {
    let mut key: HKEY = std::ptr::null_mut();
    let mut disposition = 0u32;
    // SAFETY: `key` receives an owned handle; the remaining arguments are valid descriptors.
    let status = unsafe {
        RegCreateKeyExW(
            HKEY_CURRENT_USER,
            to_wide(RUN_KEY).as_ptr(),
            0,
            std::ptr::null_mut(),
            0,
            KEY_SET_VALUE,
            std::ptr::null_mut(),
            &raw mut key,
            &raw mut disposition,
        )
    };
    if status != ERROR_SUCCESS {
        return Err(anyhow!("unable to open HKCU Run key (status {status})"));
    }
    let mut data: Vec<u16> = command.encode_utf16().collect();
    data.push(0);
    let bytes = (data.len() * 2) as u32;
    // SAFETY: `key` is a live writable handle and `data` outlives the call.
    let status = unsafe {
        RegSetValueExW(
            key,
            to_wide(VALUE_NAME).as_ptr(),
            0,
            REG_SZ,
            data.as_ptr().cast(),
            bytes,
        )
    };
    // SAFETY: Closing the handle created above.
    unsafe { RegCloseKey(key) };
    if status != ERROR_SUCCESS {
        return Err(anyhow!("unable to write HKCU Run value (status {status})"));
    }
    Ok(())
}

/// Deletes the startup value when present.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` when the value is absent afterwards.
///
/// # Errors / Exceptions
/// * Returns an error when the key cannot be opened or the delete fails for a reason other than
///   the value not existing.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::autostart::delete_value()?;
/// ```
#[cfg(windows)]
fn delete_value() -> Result<()> {
    let key = open_run_key(KEY_SET_VALUE).ok_or_else(|| anyhow!("unable to open HKCU Run key"))?;
    // SAFETY: `key` is an open writable handle.
    let status = unsafe { RegDeleteValueW(key, to_wide(VALUE_NAME).as_ptr()) };
    // SAFETY: Closing the handle opened by `open_run_key`.
    unsafe { RegCloseKey(key) };
    if status == ERROR_SUCCESS || status == ERROR_FILE_NOT_FOUND {
        Ok(())
    } else {
        Err(anyhow!("unable to delete HKCU Run value (status {status})"))
    }
}

/// Opens the per-user startup key with the requested access rights.
///
/// # Arguments
/// * `access` - Win32 access mask (`KEY_QUERY_VALUE` or `KEY_SET_VALUE`).
///
/// # Returns
/// * `Option<HKEY>` - Open handle owned by the caller, or `None` when the key is missing.
///
/// # Errors / Exceptions
/// * None. Failures yield `None`.
///
/// # Examples
/// ```ignore
/// let key = riftshot_win_shell::autostart::open_run_key(windows_sys::Win32::System::Registry::KEY_QUERY_VALUE);
/// ```
#[cfg(windows)]
#[must_use]
fn open_run_key(access: u32) -> Option<HKEY> {
    let mut key: HKEY = std::ptr::null_mut();
    // SAFETY: `key` receives an owned handle; the path buffer is NUL-terminated.
    let status = unsafe {
        RegOpenKeyExW(
            HKEY_CURRENT_USER,
            to_wide(RUN_KEY).as_ptr(),
            0,
            access,
            &raw mut key,
        )
    };
    if status == ERROR_SUCCESS {
        Some(key)
    } else {
        None
    }
}

/// Converts a Rust string into a NUL-terminated UTF-16 buffer.
///
/// # Arguments
/// * `value` - Source text.
///
/// # Returns
/// * `Vec<u16>` - UTF-16 code units followed by a terminating NUL.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let wide = riftshot_win_shell::autostart::to_wide("RiftShot");
/// ```
#[cfg(windows)]
fn to_wide(value: &str) -> Vec<u16> {
    std::ffi::OsStr::new(value)
        .encode_wide()
        .chain(std::iter::once(0))
        .collect()
}

/// Reports that autostart registration is only implemented on Windows.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - Always `false` on non-Windows targets.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// assert!(!riftshot_win_shell::autostart::is_enabled());
/// ```
#[cfg(not(windows))]
#[must_use]
pub fn is_enabled() -> bool {
    false
}

/// Reports that autostart registration is only implemented on Windows.
///
/// # Arguments
/// * `enabled` - Requested autostart state (ignored).
///
/// # Returns
/// * `Result<()>` - Always `Ok(())` on non-Windows targets.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// riftshot_win_shell::autostart::set_enabled(true).unwrap();
/// ```
#[cfg(not(windows))]
pub fn set_enabled(_enabled: bool) -> Result<()> {
    Ok(())
}
