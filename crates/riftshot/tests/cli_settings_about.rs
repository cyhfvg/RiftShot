//! End-to-end CLI integration tests for `RiftShot about` and `RiftShot settings`.

use std::path::Path;
use std::process::{Command, Output};

use anyhow::{Context, Result, anyhow};
use serde_json::Value;
use tempfile::tempdir;

/// Executes the compiled `RiftShot` binary with an isolated `RIFTSHOT_CONFIG_PATH`.
///
/// # Arguments
/// * `config_path` - Isolated temporary settings JSON path for this invocation.
/// * `args` - Command-line arguments passed to `RiftShot`.
///
/// # Returns
/// * `Result<Output>` - Captured process status, stdout, and stderr.
///
/// # Errors / Exceptions
/// * Returns an error if spawning the `RiftShot` binary fails.
///
/// # Examples
/// ```ignore
/// let out = run_riftshot(Path::new("/tmp/cfg.json"), &["about", "--lang", "en"])?;
/// ```
fn run_riftshot(config_path: &Path, args: &[&str]) -> Result<Output> {
    Command::new(env!("CARGO_BIN_EXE_RiftShot"))
        .env("RIFTSHOT_CONFIG_PATH", config_path)
        .args(args)
        .output()
        .context("failed to spawn RiftShot binary")
}

#[test]
fn cli_about_and_settings_subcommands_work_end_to_end() -> Result<()> {
    let dir = tempdir().context("failed to create tempdir")?;
    let cfg_path = dir.path().join("settings.json");

    // 1. `about --lang zh-CN` returns strictly the 5 required localized metadata fields
    let about_out = run_riftshot(&cfg_path, &["about", "--lang", "zh-CN"])?;
    assert!(
        about_out.status.success(),
        "about failed: {}",
        String::from_utf8_lossy(&about_out.stderr)
    );
    let about_json: Value =
        serde_json::from_slice(&about_out.stdout).context("invalid about JSON")?;
    assert_eq!(about_json["name"].as_str(), Some("RiftShot"));
    assert_eq!(about_json["author"].as_str(), Some("cSan"));
    assert_eq!(
        about_json["repository"].as_str(),
        Some("https://github.com/cyhfvg/RiftShot")
    );
    assert_eq!(
        about_json.as_object().map(serde_json::Map::len),
        Some(5),
        "AboutMetadata must contain strictly 5 fields"
    );

    // 2. `settings --list-languages` lists all 4 compiled-in locales with `en` first
    let langs_out = run_riftshot(&cfg_path, &["settings", "--list-languages"])?;
    assert!(langs_out.status.success());
    let langs: Value = serde_json::from_slice(&langs_out.stdout).context("invalid locales JSON")?;
    let arr = langs
        .as_array()
        .ok_or_else(|| anyhow!("locales output is not a JSON array"))?;
    assert!(arr.len() >= 4);
    assert_eq!(arr[0]["code"].as_str(), Some("en"));

    // 3. Default `settings` prints `en` defaults (`compressed` copy, `original` save) without mutating disk
    let show_out = run_riftshot(&cfg_path, &["settings"])?;
    assert!(show_out.status.success());
    let initial: Value =
        serde_json::from_slice(&show_out.stdout).context("invalid initial settings JSON")?;
    assert_eq!(initial["language"].as_str(), Some("en"));
    assert_eq!(initial["copy_quality"].as_str(), Some("compressed"));
    assert_eq!(initial["save_quality"].as_str(), Some("original"));
    assert!(!cfg_path.exists());

    // 4. Update language, output quality preferences, and customizable shortcuts
    let update_out = run_riftshot(
        &cfg_path,
        &[
            "settings",
            "--set-language",
            "ja",
            "--set-copy-quality",
            "original",
            "--set-save-quality",
            "compressed",
            "--set-shortcut",
            "capture-area=Ctrl+Shift+A",
            "--set-shortcut",
            "editor_copy=Ctrl+Shift+C",
        ],
    )?;
    assert!(
        update_out.status.success(),
        "settings update failed: {}",
        String::from_utf8_lossy(&update_out.stderr)
    );
    let updated: Value =
        serde_json::from_slice(&update_out.stdout).context("invalid updated settings JSON")?;
    assert_eq!(updated["language"].as_str(), Some("ja"));
    assert_eq!(updated["copy_quality"].as_str(), Some("original"));
    assert_eq!(updated["save_quality"].as_str(), Some("compressed"));
    assert_eq!(
        updated["shortcuts"]["capture_area"]["key"].as_str(),
        Some("A")
    );
    assert_eq!(
        updated["shortcuts"]["capture_area"]["modifiers"]["ctrl"].as_bool(),
        Some(true)
    );
    assert_eq!(
        updated["shortcuts"]["capture_area"]["modifiers"]["shift"].as_bool(),
        Some(true)
    );
    assert!(cfg_path.is_file());

    // 5. Conflicting global shortcut fails with non-zero status
    let conflict_out = run_riftshot(
        &cfg_path,
        &[
            "settings",
            "--set-shortcut",
            "capture_to_stitch=Ctrl+Shift+A",
        ],
    )?;
    assert!(!conflict_out.status.success());

    // 6. `--reset` restores English (`en`), default quality preferences, and platform default shortcuts
    let reset_out = run_riftshot(&cfg_path, &["settings", "--reset"])?;
    assert!(reset_out.status.success());
    let reset_json: Value =
        serde_json::from_slice(&reset_out.stdout).context("invalid reset settings JSON")?;
    assert_eq!(reset_json["language"].as_str(), Some("en"));
    assert_eq!(reset_json["copy_quality"].as_str(), Some("compressed"));
    assert_eq!(reset_json["save_quality"].as_str(), Some("original"));
    Ok(())
}
