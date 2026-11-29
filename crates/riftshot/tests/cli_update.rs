//! End-to-end offline CLI integration tests for manual `RiftShot update`.

use std::path::Path;
use std::process::{Command, Output};

use anyhow::{Context, Result};
use riftshot_core::settings::APP_VERSION;
use serde_json::Value;
use tempfile::tempdir;

/// Executes the compiled `RiftShot` binary with an optional `RIFTSHOT_UPDATE_API_URL` override.
///
/// # Arguments
/// * `args` - Command-line arguments passed to `RiftShot`.
/// * `env_api_url` - Optional `RIFTSHOT_UPDATE_API_URL` environment variable value.
///
/// # Returns
/// * `Result<Output>` - Captured process status, stdout, and stderr.
///
/// # Errors / Exceptions
/// * Returns an error if spawning the compiled `RiftShot` binary fails.
///
/// # Examples
/// ```ignore
/// let out = run_riftshot_update(&["update", "--check"], Some("file:///tmp/release.json"))?;
/// ```
fn run_riftshot_update(args: &[&str], env_api_url: Option<&str>) -> Result<Output> {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_RiftShot"));
    cmd.args(args);
    if let Some(url) = env_api_url {
        cmd.env("RIFTSHOT_UPDATE_API_URL", url);
    } else {
        cmd.env_remove("RIFTSHOT_UPDATE_API_URL");
    }
    cmd.output().context("failed to spawn RiftShot binary")
}

/// Converts a temporary file path into a `file://` URL accepted by `--api-url`.
///
/// # Arguments
/// * `path` - Existing local JSON file path.
///
/// # Returns
/// * `String` - Local `file://` URI string.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let uri = path_to_file_url(Path::new("/tmp/release.json"));
/// ```
fn path_to_file_url(path: &Path) -> String {
    format!("file://{}", path.display())
}

#[test]
fn cli_update_check_detects_newer_release_and_up_to_date_and_rejects_unsafe_url() -> Result<()> {
    let dir = tempdir().context("failed to create tempdir")?;

    // 1. Newer release v9.9.9 with both macOS & Windows assets (matching release.yml) and SHA256SUMS.txt
    let newer_json = dir.path().join("release_newer.json");
    std::fs::write(
        &newer_json,
        r####"{
  "tag_name": "v9.9.9",
  "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v9.9.9",
  "published_at": "2026-11-30T00:00:00Z",
  "body": "### Highlights\n- Manual updater with macOS TCC permission preservation.",
  "draft": false,
  "assets": [
    {
      "name": "RiftShot-v9.9.9-aarch64-apple-darwin.tar.gz",
      "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v9.9.9/RiftShot-v9.9.9-aarch64-apple-darwin.tar.gz",
      "size": 4194304
    },
    {
      "name": "RiftShot-v9.9.9-x86_64-pc-windows-msvc.zip",
      "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v9.9.9/RiftShot-v9.9.9-x86_64-pc-windows-msvc.zip",
      "size": 3145728
    },
    {
      "name": "SHA256SUMS.txt",
      "browser_download_url": "https://github.com/cyhfvg/RiftShot/releases/download/v9.9.9/SHA256SUMS.txt",
      "size": 256
    }
  ]
}"####,
    )
    .context("failed to write newer release fixture")?;

    let newer_url = path_to_file_url(&newer_json);
    let check_out = run_riftshot_update(&["update", "--check", "--api-url", &newer_url], None)?;
    assert!(
        check_out.status.success(),
        "update --check failed: {}",
        String::from_utf8_lossy(&check_out.stderr)
    );
    let parsed: Value =
        serde_json::from_slice(&check_out.stdout).context("invalid update check JSON")?;
    assert_eq!(parsed["has_update"].as_bool(), Some(true));
    assert_eq!(parsed["current_version"].as_str(), Some(APP_VERSION));
    assert_eq!(parsed["latest_version"].as_str(), Some("9.9.9"));
    assert_eq!(
        parsed["checksums_url"].as_str(),
        Some("https://github.com/cyhfvg/RiftShot/releases/download/v9.9.9/SHA256SUMS.txt")
    );
    #[cfg(all(target_os = "macos", target_arch = "aarch64"))]
    assert_eq!(
        parsed["asset"]["name"].as_str(),
        Some("RiftShot-v9.9.9-aarch64-apple-darwin.tar.gz")
    );
    #[cfg(all(target_os = "windows", target_arch = "x86_64"))]
    assert_eq!(
        parsed["asset"]["name"].as_str(),
        Some("RiftShot-v9.9.9-x86_64-pc-windows-msvc.zip")
    );

    // 2. Current version via RIFTSHOT_UPDATE_API_URL reports up to date (`has_update == false`)
    let current_json = dir.path().join("release_current.json");
    std::fs::write(
        &current_json,
        format!(
            r#"{{"tag_name": "v{APP_VERSION}", "html_url": "https://github.com/cyhfvg/RiftShot/releases/tag/v{APP_VERSION}", "body": "Current release", "assets": []}}"#
        ),
    )
    .context("failed to write current release fixture")?;
    let current_url = path_to_file_url(&current_json);
    let up_to_date_out = run_riftshot_update(&["update", "--apply"], Some(&current_url))?;
    assert!(
        up_to_date_out.status.success(),
        "update --apply on up-to-date release failed: {}",
        String::from_utf8_lossy(&up_to_date_out.stderr)
    );
    let current_val: Value =
        serde_json::from_slice(&up_to_date_out.stdout).context("invalid up-to-date JSON")?;
    assert_eq!(current_val["has_update"].as_bool(), Some(false));
    assert_eq!(current_val["latest_version"].as_str(), Some(APP_VERSION));

    // 3. Unsafe URL scheme is rejected cleanly
    let bad_out = run_riftshot_update(
        &["update", "--check", "--api-url", "ftp://example.com/latest"],
        None,
    )?;
    assert!(!bad_out.status.success());

    Ok(())
}
