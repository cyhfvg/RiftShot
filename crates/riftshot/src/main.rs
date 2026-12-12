//! Unified single-file `RiftShot` binary entry point.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used))]
#![cfg_attr(windows, windows_subsystem = "windows")]

mod cli;
mod macos_bridge;
mod update_cli;

use std::process::ExitCode;

use clap::Parser;

/// Parses command-line arguments and executes the selected `RiftShot` GUI or CLI command.
///
/// # Arguments
/// * None. Reads process arguments via `std::env::args_os`.
///
/// # Returns
/// * `ExitCode` - `ExitCode::SUCCESS` on success, or `ExitCode::FAILURE` if an error occurs.
///
/// # Errors / Exceptions
/// * Never panics; runtime errors are printed to stderr with cause chain context.
///
/// # Examples
/// ```text
/// RiftShot
/// RiftShot --help
/// ```
fn main() -> ExitCode {
    #[cfg(windows)]
    riftshot_win_shell::attach_parent_console();

    let _ = tracing_subscriber::fmt()
        .with_env_filter(tracing_subscriber::EnvFilter::from_default_env())
        .try_init();

    #[cfg(windows)]
    riftshot_win_shell::update::win32::cleanup_stale_update_backups_once();

    let args = cli::Cli::parse();
    match cli::execute(args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            eprintln!("RiftShot error: {err:#}");
            ExitCode::FAILURE
        }
    }
}
