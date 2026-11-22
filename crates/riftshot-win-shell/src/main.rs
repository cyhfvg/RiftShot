//! Standalone entry point for the Windows native thin shell (`riftshot-win-shell`).

use std::process::ExitCode;

/// Runs the standalone Windows thin shell binary and maps fatal startup errors to a non-zero exit code.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `ExitCode` - `ExitCode::SUCCESS` on clean exit, or `ExitCode::FAILURE` on error.
///
/// # Errors / Exceptions
/// * Never panics; startup errors are written to stderr.
///
/// # Examples
/// ```text
/// riftshot-win-shell.exe
/// ```
fn main() -> ExitCode {
    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    match riftshot_win_shell::run_windows_shell() {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("riftshot-win-shell error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
