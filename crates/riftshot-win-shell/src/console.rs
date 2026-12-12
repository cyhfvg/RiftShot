//! Parent-console attach for GUI-subsystem `RiftShot` binaries.

use std::fs::OpenOptions;
use std::mem::forget;
use std::os::windows::io::AsRawHandle;

use windows_sys::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows_sys::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetConsoleMode, GetStdHandle, STD_ERROR_HANDLE,
    STD_HANDLE, STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, SetStdHandle,
};

/// Attaches to the parent process console when present and rebinds stdio handles
/// so CLI output works for a `windows_subsystem = "windows"` binary.
///
/// Handles that are already pipes or files (shell redirection, `Command::output`)
/// stay in place. Rebinding those to `CONOUT$` would drop captured stdout.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - No-op when no parent console exists (Explorer / autostart launch),
///   or when both stdout and stderr are already redirected.
///
/// # Errors / Exceptions
/// * None. Failures of `AttachConsole`, `GetStdHandle`, `GetConsoleMode`,
///   `SetStdHandle`, or `OpenOptions` are ignored.
///
/// # Examples
/// ```ignore
/// riftshot_win_shell::attach_parent_console();
/// ```
pub fn attach_parent_console() {
    let stdout_redirected = std_handle_is_redirected(STD_OUTPUT_HANDLE);
    let stderr_redirected = std_handle_is_redirected(STD_ERROR_HANDLE);
    let stdin_redirected = std_handle_is_redirected(STD_INPUT_HANDLE);
    if stdout_redirected && stderr_redirected {
        return;
    }
    // SAFETY: `AttachConsole` has no preconditions. A zero return means no parent console.
    if unsafe { AttachConsole(ATTACH_PARENT_PROCESS) } == 0 {
        return;
    }
    if !stdout_redirected {
        rebind_stdio_handle("CONOUT$", true, STD_OUTPUT_HANDLE);
    }
    if !stderr_redirected {
        rebind_stdio_handle("CONOUT$", true, STD_ERROR_HANDLE);
    }
    if !stdin_redirected {
        rebind_stdio_handle("CONIN$", false, STD_INPUT_HANDLE);
    }
}

/// Reports whether a standard handle is a pipe or file rather than a console.
///
/// # Arguments
/// * `std_handle` - `STD_OUTPUT_HANDLE`, `STD_ERROR_HANDLE`, or `STD_INPUT_HANDLE`.
///
/// # Returns
/// * `bool` - `true` when the handle is open and `GetConsoleMode` fails (pipe or file).
///   `false` when the handle is missing or is a console buffer.
///
/// # Errors / Exceptions
/// * None. `GetStdHandle` and `GetConsoleMode` failures are treated as "not redirected"
///   only when the handle itself is null or invalid.
///
/// # Examples
/// ```ignore
/// let captured = std_handle_is_redirected(STD_OUTPUT_HANDLE);
/// ```
fn std_handle_is_redirected(std_handle: STD_HANDLE) -> bool {
    // SAFETY: `GetStdHandle` accepts a standard-handle id and has no preconditions.
    let handle = unsafe { GetStdHandle(std_handle) };
    if handle.is_null() || handle == INVALID_HANDLE_VALUE {
        return false;
    }
    let mut mode = 0u32;
    // SAFETY: `handle` is a live standard handle. `mode` is a valid `u32` out-pointer.
    // Failure means the handle is not a console buffer (pipe, file, or other).
    let is_console = unsafe { GetConsoleMode(handle, &mut mode) };
    is_console == 0
}

/// Opens a console device and installs its handle as a process standard handle.
///
/// # Arguments
/// * `device` - Console device name (`CONOUT$` or `CONIN$`).
/// * `write` - When true, open the device for reading and writing; otherwise read-only.
/// * `std_handle` - `STD_OUTPUT_HANDLE`, `STD_ERROR_HANDLE`, or `STD_INPUT_HANDLE`.
///
/// # Returns
/// * `()` - The standard handle is replaced, or left unchanged if open or `SetStdHandle` fails.
///
/// # Errors / Exceptions
/// * None. Open and `SetStdHandle` failures are ignored. A failed `SetStdHandle` drops the
///   opened file so the extra kernel handle is closed.
///
/// # Examples
/// ```ignore
/// rebind_stdio_handle("CONOUT$", true, STD_OUTPUT_HANDLE);
/// ```
fn rebind_stdio_handle(device: &str, write: bool, std_handle: STD_HANDLE) {
    let mut options = OpenOptions::new();
    options.read(true);
    if write {
        options.write(true);
    }
    let Ok(file) = options.open(device) else {
        return;
    };
    let handle: HANDLE = file.as_raw_handle();
    // SAFETY: `handle` is an open kernel handle for `device`. On success, ownership moves
    // to the process standard-handle table and `file` is forgotten so `Drop` does not close it.
    let installed = unsafe { SetStdHandle(std_handle, handle) };
    if installed != 0 {
        forget(file);
    }
}
