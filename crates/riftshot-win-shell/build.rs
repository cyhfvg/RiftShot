//! Build script embedding `resources/Windows/app_icon.ico` into the standalone `riftshot-win-shell.exe`
//! PE `.rsrc` section when building for Windows MSVC targets without requiring external resource tools.

use std::env;
use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

/// Generates a Win32 `.res` icon resource file from `app_icon.ico` and links it into Windows binaries.
///
/// # Arguments
/// * None. Reads `CARGO_CFG_TARGET_OS`, `CARGO_CFG_TARGET_ENV`, `CARGO_MANIFEST_DIR`, and `OUT_DIR`.
///
/// # Returns
/// * `Result<(), Box<dyn Error>>` - `Ok(())` on completion.
///
/// # Errors / Exceptions
/// * Returns an error if `resources/Windows/app_icon.ico` is missing or malformed when targeting Windows.
///
/// # Examples
/// ```text
/// cargo build -p riftshot-win-shell --release
/// ```
fn main() -> Result<(), Box<dyn Error>> {
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();
    if target_os != "windows" || target_env != "msvc" {
        return Ok(());
    }

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR")?);
    let workspace_root = manifest_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("crates/riftshot-win-shell must reside two levels below workspace root")?;
    let ico_path = workspace_root
        .join("resources")
        .join("Windows")
        .join("app_icon.ico");
    println!("cargo:rerun-if-changed={}", ico_path.display());

    let out_dir = PathBuf::from(env::var("OUT_DIR")?);
    let res_path = out_dir.join("riftshot_win_shell_icon.res");
    write_win32_icon_res(&ico_path, &res_path)?;
    println!("cargo:rustc-link-arg-bins={}", res_path.display());
    Ok(())
}

/// Converts a standard `.ico` file into a 32-bit Win32 `.res` binary containing `RT_ICON` and `RT_GROUP_ICON`.
///
/// # Arguments
/// * `ico_path` - Source `.ico` file path.
/// * `res_path` - Destination `.res` file path.
///
/// # Returns
/// * `Result<(), Box<dyn Error>>` - `Ok(())` when written cleanly.
///
/// # Errors / Exceptions
/// * Returns an error if the `.ico` header or entry offsets are invalid or I/O fails.
///
/// # Examples
/// ```ignore
/// write_win32_icon_res(Path::new("app_icon.ico"), Path::new("app_icon.res"))?;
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
    // Standard 32-byte null header marking a 32-bit Win32 .res stream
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
        // RT_ICON = 3, MOVEABLE | DISCARDABLE = 0x1010, Neutral/English = 0x0409
        append_res_record(&mut out, 3, icon_id, 0x1010, 0x0409, &ico[img_off..img_end]);

        grp_data.extend_from_slice(&entry[0..12]);
        grp_data.extend_from_slice(&icon_id.to_le_bytes());
    }

    // RT_GROUP_ICON = 14, ID = 1 (primary Explorer/Taskbar icon), MOVEABLE | PURE | DISCARDABLE = 0x1030
    append_res_record(&mut out, 14, 1, 0x1030, 0x0409, &grp_data);
    fs::write(res_path, out)?;
    Ok(())
}

/// Appends one DWORD-aligned ordinal Win32 resource record to `out`.
///
/// # Arguments
/// * `out` - Output `.res` byte buffer.
/// * `res_type` - Ordinal resource type (`0` for header, `3` for `RT_ICON`, `14` for `RT_GROUP_ICON`).
/// * `res_id` - Ordinal resource identifier.
/// * `memory_flags` - Win32 resource memory flags.
/// * `language_id` - Win32 LANGID (`0x0409` for `en-US`).
/// * `data` - Resource payload bytes.
///
/// # Returns
/// * `()` - Appends header, payload, and 4-byte alignment padding.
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
    out.extend_from_slice(&(data.len() as u32).to_le_bytes()); // DataSize
    out.extend_from_slice(&32u32.to_le_bytes()); // HeaderSize (ordinal Type + ordinal Name = 32 bytes)
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_type.to_le_bytes());
    out.extend_from_slice(&0xFFFFu16.to_le_bytes());
    out.extend_from_slice(&res_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // DataVersion
    out.extend_from_slice(&memory_flags.to_le_bytes());
    out.extend_from_slice(&language_id.to_le_bytes());
    out.extend_from_slice(&0u32.to_le_bytes()); // Version
    out.extend_from_slice(&0u32.to_le_bytes()); // Characteristics
    out.extend_from_slice(data);
    while out.len() % 4 != 0 {
        out.push(0);
    }
}
