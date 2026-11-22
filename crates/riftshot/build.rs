//! Build script compiling and statically linking the macOS Swift thin shell (`macos/RiftShotMac`)
//! into the unified single-file `RiftShot` binary when building on macOS with `feature = "macos-shell"`.

use std::env;
use std::error::Error;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Swift source files constituting the macOS thin shell (excluding `MainEntry.swift` because Rust owns `fn main`).
const MACOS_SWIFT_SOURCES: &[&str] = &[
    "CoreBridge.swift",
    "ScreenCapture.swift",
    "OverlayWindow.swift",
    "EditorView.swift",
    "StitchPanel.swift",
    "AppDelegate.swift",
];

/// Runs platform-specific native shell compilation steps during `cargo build`.
///
/// # Arguments
/// * None. Reads Cargo build environment variables (`CARGO_CFG_TARGET_OS`, `CARGO_MANIFEST_DIR`, `OUT_DIR`, `PROFILE`).
///
/// # Returns
/// * `Result<(), Box<dyn Error>>` - `Ok(())` after emitting Cargo linker directives.
///
/// # Errors / Exceptions
/// * Returns an error if `xcrun`, `swiftc`, or `ar` fails while compiling the macOS Swift thin shell.
///
/// # Examples
/// ```text
/// cargo build --release
/// ```
fn main() -> Result<(), Box<dyn Error>> {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let macos_shell_enabled = env::var_os("CARGO_FEATURE_MACOS_SHELL").is_some();

    if target_os != "macos" || !macos_shell_enabled {
        return Ok(());
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("crates/riftshot must reside two levels below workspace root")?
        .to_path_buf();

    let swift_dir = workspace_root.join("macos").join("RiftShotMac");
    let info_plist_path = swift_dir.join("Info.plist");
    let header_path = workspace_root
        .join("crates")
        .join("riftshot-core")
        .join("include")
        .join("riftshot_core.h");

    println!("cargo:rerun-if-changed={}", header_path.display());
    println!("cargo:rerun-if-changed={}", info_plist_path.display());
    let mut source_paths = Vec::with_capacity(MACOS_SWIFT_SOURCES.len());
    for file in MACOS_SWIFT_SOURCES {
        let full = swift_dir.join(file);
        println!("cargo:rerun-if-changed={}", full.display());
        source_paths.push(full);
    }

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let module_cache = out_dir.join("swift-module-cache");
    std::fs::create_dir_all(&module_cache)?;

    let sdk_path = resolve_macos_sdk_path()?;
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_else(|_| "aarch64".to_string());
    let swift_arch = match target_arch.as_str() {
        "aarch64" => "arm64",
        other => other,
    };
    let swift_target = format!("{swift_arch}-apple-macosx14.0");
    let profile = env::var("PROFILE").unwrap_or_else(|_| "debug".to_string());

    let obj_path = out_dir.join("riftshot_mac_shell.o");
    let lib_path = out_dir.join("libriftshot_mac_shell.a");

    let mut swiftc = Command::new("swiftc");
    swiftc
        .arg("-parse-as-library")
        .arg("-module-name")
        .arg("RiftShotMac")
        .arg("-emit-object")
        .arg("-whole-module-optimization")
        .arg(if profile == "release" { "-O" } else { "-Onone" })
        .arg("-target")
        .arg(&swift_target)
        .arg("-sdk")
        .arg(&sdk_path)
        .arg("-module-cache-path")
        .arg(&module_cache)
        .arg("-import-objc-header")
        .arg(&header_path)
        .arg("-o")
        .arg(&obj_path);

    for src in &source_paths {
        swiftc.arg(src);
    }

    let status = swiftc.status()?;
    if !status.success() {
        return Err(
            format!("swiftc failed to compile macOS thin shell (exit status: {status})").into(),
        );
    }

    let ar_status = Command::new("ar")
        .arg("rcs")
        .arg(&lib_path)
        .arg(&obj_path)
        .status()?;
    if !ar_status.success() {
        return Err(format!(
            "ar failed to archive libriftshot_mac_shell.a (exit status: {ar_status})"
        )
        .into());
    }

    println!("cargo:rustc-link-search=native={}", out_dir.display());
    println!("cargo:rustc-link-lib=static=riftshot_mac_shell");
    println!("cargo:rustc-link-search=native=/usr/lib/swift");
    println!("cargo:rustc-link-arg=-Wl,-rpath,/usr/lib/swift");
    // Embed Info.plist directly into the single-file Mach-O binary so macOS TCC / Bundle APIs
    // see a stable CFBundleIdentifier (`dev.csan.riftshot`) and NSScreenCaptureUsageDescription.
    println!(
        "cargo:rustc-link-arg=-Wl,-sectcreate,__TEXT,__info_plist,{}",
        info_plist_path.display()
    );
    if profile == "release" {
        // Strip local/debug symbols directly inside Apple ld64 without invoking rust-objcopy.
        println!("cargo:rustc-link-arg=-Wl,-S");
        println!("cargo:rustc-link-arg=-Wl,-x");
    }

    for framework in [
        "Foundation",
        "AppKit",
        "CoreGraphics",
        "ScreenCaptureKit",
        "Carbon",
        "UniformTypeIdentifiers",
        "QuartzCore",
    ] {
        println!("cargo:rustc-link-lib=framework={framework}");
    }

    Ok(())
}

/// Resolves the active macOS SDK path via `xcrun --show-sdk-path`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<String, Box<dyn Error>>` - Absolute path to `MacOSX.sdk`.
///
/// # Errors / Exceptions
/// * Returns an error if `xcrun` fails or prints an empty SDK path.
///
/// # Examples
/// ```ignore
/// let sdk = resolve_macos_sdk_path()?;
/// ```
fn resolve_macos_sdk_path() -> Result<String, Box<dyn Error>> {
    let output = Command::new("xcrun").args(["--show-sdk-path"]).output()?;
    if !output.status.success() {
        return Err(format!(
            "`xcrun --show-sdk-path` failed: {}",
            String::from_utf8_lossy(&output.stderr)
        )
        .into());
    }
    let path = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if path.is_empty() {
        return Err("`xcrun --show-sdk-path` returned empty output".into());
    }
    Ok(path)
}
