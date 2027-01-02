//! Build script compiling and statically linking the macOS Swift thin shell (`macos/RiftShotMac`)
//! into the unified single-file `RiftShot` binary when building on macOS with `feature = "macos-shell"`.

use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Swift source files constituting the macOS thin shell (excluding `MainEntry.swift` because Rust owns `fn main`).
const MACOS_SWIFT_SOURCES: &[&str] = &[
    "CoreBridge.swift",
    "CoreBridgeDTOs.swift",
    "AppLocalization.swift",
    "DesignTokens.swift",
    "DesignComponents.swift",
    "DesignContainers.swift",
    "DesignChips.swift",
    "DesignInputs.swift",
    "ScreenCapture.swift",
    "VirtualDesktopCrop.swift",
    "ScrollCapture.swift",
    "OverlayToolbar.swift",
    "OverlayWindow.swift",
    "OverlayView.swift",
    "OverlayViewInteraction.swift",
    "EditorTextPrompt.swift",
    "EditorCanvas.swift",
    "EditorCanvasTabs.swift",
    "EditorCanvasDrawing.swift",
    "EditorCanvasInteraction.swift",
    "EditorView.swift",
    "EditorViewToolbar.swift",
    "EditorViewTabs.swift",
    "EditorViewAnnotations.swift",
    "EditorViewTextAnnotations.swift",
    "EditorViewActions.swift",
    "BeautifyPanel.swift",
    "InlineTextEditorOverlay.swift",
    "StitchPreviewView.swift",
    "StitchPanel.swift",
    "StitchPanelActions.swift",
    "StitchPanelParams.swift",
    "StitchPanelPreview.swift",
    "AboutWindow.swift",
    "SettingsWindow.swift",
    "UpdateManager.swift",
    "UpdateWindow.swift",
    "CaptureDelay.swift",
    "WindowPick.swift",
    "PinWindow.swift",
    "PinTitlebarWindow.swift",
    "PinWindowMarkup.swift",
    "PinInlineAnnotator.swift",
    "PinWindowMenu.swift",
    "PinWindowFold.swift",
    "HistoryStore.swift",
    "LaunchAtLogin.swift",
    "AppDelegate.swift",
    "AppDelegateCapture.swift",
    "AppDelegateMenus.swift",
    "AppDelegateHotKeys.swift",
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
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("crates/riftshot must reside two levels below workspace root")?
        .to_path_buf();
    let out_dir = PathBuf::from(env::var("OUT_DIR")?);

    if target_os == "windows" && target_env == "msvc" {
        let ico_path = workspace_root
            .join("resources")
            .join("Windows")
            .join("app_icon.ico");
        println!("cargo:rerun-if-changed={}", ico_path.display());
        let res_path = out_dir.join("riftshot_icon.res");
        write_win32_icon_res(&ico_path, &res_path)?;
        println!("cargo:rustc-link-arg-bins={}", res_path.display());
        return Ok(());
    }

    let macos_shell_enabled = env::var_os("CARGO_FEATURE_MACOS_SHELL").is_some();

    if target_os != "macos" || !macos_shell_enabled {
        return Ok(());
    }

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

/// Converts `resources/Windows/app_icon.ico` into a 32-bit Win32 `.res` resource stream (`RT_ICON` + `RT_GROUP_ICON`).
///
/// # Arguments
/// * `ico_path` - Source `.ico` path.
/// * `res_path` - Output `.res` path.
///
/// # Returns
/// * `Result<(), Box<dyn Error>>` - `Ok(())` when written cleanly.
///
/// # Errors / Exceptions
/// * Returns an error if the `.ico` header/offsets are invalid or file I/O fails.
///
/// # Examples
/// ```ignore
/// write_win32_icon_res(Path::new("app_icon.ico"), Path::new("riftshot_icon.res"))?;
/// ```
fn write_win32_icon_res(ico_path: &Path, res_path: &Path) -> Result<(), Box<dyn Error>> {
    let ico = fs::read(ico_path)?;
    if ico.len() < 6 {
        return Err("ICO file is shorter than 6-byte ICONDIR header".into());
    }
    let reserved = u16::from_le_bytes([ico[0], ico[1]]);
    let ico_type = u16::from_le_bytes([ico[2], ico[3]]);
    let count = usize::from(u16::from_le_bytes([ico[4], ico[5]]));
    if reserved != 0 || ico_type != 1 || count == 0 {
        return Err("invalid ICO header magic or zero icon count".into());
    }
    let dir_end = 6 + count * 16;
    if ico.len() < dir_end {
        return Err("ICO file truncated inside ICONDIRENTRY table".into());
    }

    let mut out = Vec::with_capacity(ico.len() + count * 48 + 128);
    append_res_record(&mut out, 0, 0, 0, 0, &[]);

    let mut grp_data = Vec::with_capacity(6 + count * 14);
    grp_data.extend_from_slice(&ico[0..6]);

    for idx in 0..count {
        let entry_off = 6 + idx * 16;
        let entry = &ico[entry_off..entry_off + 16];
        let bytes_in_res = u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]) as usize;
        let img_off = u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]) as usize;
        let img_end = img_off
            .checked_add(bytes_in_res)
            .ok_or("ICO image offset overflow")?;
        if img_end > ico.len() {
            return Err("ICO image slice exceeds file bounds".into());
        }

        let icon_id = (idx + 1) as u16;
        append_res_record(&mut out, 3, icon_id, 0x1010, 0x0409, &ico[img_off..img_end]);
        grp_data.extend_from_slice(&entry[0..12]);
        grp_data.extend_from_slice(&icon_id.to_le_bytes());
    }

    append_res_record(&mut out, 14, 1, 0x1030, 0x0409, &grp_data);
    fs::write(res_path, out)?;
    Ok(())
}

/// Appends one DWORD-aligned ordinal Win32 resource record to `out`.
///
/// # Arguments
/// * `out` - Output `.res` byte buffer.
/// * `res_type` - Ordinal resource type (`0`, `3`, or `14`).
/// * `res_id` - Ordinal resource ID.
/// * `memory_flags` - Win32 resource memory flags.
/// * `language_id` - Win32 LANGID (`0x0409`).
/// * `data` - Resource payload bytes.
///
/// # Returns
/// * `()` - Appends header, payload, and alignment padding.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// append_res_record(&mut buf, 0, 0, 0, 0, &[]);
/// ```
fn append_res_record(
    out: &mut Vec<u8>,
    res_type: u16,
    res_id: u16,
    memory_flags: u16,
    language_id: u16,
    data: &[u8],
) {
    out.extend_from_slice(&(data.len() as u32).to_le_bytes());
    out.extend_from_slice(&32u32.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&memory_flags.to_le_bytes());
    out.extend_from_slice(&language_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes());
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}
