//! Filename templates and the default quick-save directory.

use std::fs;
use std::path::{Path, PathBuf};
#[cfg(any(not(windows), test))]
use std::time::{SystemTime, UNIX_EPOCH};

use crate::codec::{EncodeOptions, ImageFormat, OutputQuality, encode_image};
use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Default filename template. Tokens are replaced in local time.
pub const DEFAULT_FILENAME_TEMPLATE: &str = "RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}";

/// Expands filename tokens in `template`.
///
/// Supported tokens are `{yyyy}`, `{MM}`, `{dd}`, `{HH}`, `{mm}`, `{ss}`, and `{index}`.
/// Unknown braces are left unchanged. Characters that are illegal in a file name become `_`.
///
/// # Arguments
/// * `template` - Pattern. An empty string uses [`DEFAULT_FILENAME_TEMPLATE`].
/// * `index` - Value substituted for `{index}`.
///
/// # Returns
/// * `String` - A single path component without an extension.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::save_name::render_filename;
///
/// let name = render_filename("Shot-{index}", 3);
/// assert_eq!(name, "Shot-3");
/// ```
#[must_use]
pub fn render_filename(template: &str, index: u32) -> String {
    let pattern = if template.trim().is_empty() {
        DEFAULT_FILENAME_TEMPLATE
    } else {
        template
    };
    let stamp = local_stamp();
    let mut out = pattern.to_string();
    let pairs = [
        ("{yyyy}", stamp.year),
        ("{MM}", stamp.month),
        ("{dd}", stamp.day),
        ("{HH}", stamp.hour),
        ("{mm}", stamp.minute),
        ("{ss}", stamp.second),
        ("{index}", format!("{index}")),
    ];
    for (token, value) in pairs {
        out = out.replace(token, &value);
    }
    sanitize_component(&out)
}

/// Returns the directory quick save should use.
///
/// A non-empty `configured` path wins. Otherwise the directory is `Pictures/RiftShot`
/// under the user profile, or the current directory when no profile exists.
///
/// # Arguments
/// * `configured` - Directory from settings. Empty means the default folder.
///
/// # Returns
/// * `PathBuf` - Directory path. It is not created.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::save_name::resolve_save_directory;
///
/// let dir = resolve_save_directory("  ");
/// assert!(dir.ends_with("RiftShot"));
/// ```
#[must_use]
pub fn resolve_save_directory(configured: &str) -> PathBuf {
    let trimmed = configured.trim();
    if !trimmed.is_empty() {
        return PathBuf::from(trimmed);
    }
    pictures_dir().join("RiftShot")
}

/// Writes `image` into the quick-save directory using `template` and returns the path.
///
/// The file is a PNG. When `template` contains `{index}`, sequential indices (`1, 2, 3...`) are
/// tried until a free filename is found; otherwise `-2`, `-3`, ... is appended on collision.
///
/// # Arguments
/// * `image` - RGBA8 image to encode.
/// * `directory` - Settings directory. Empty selects `Pictures/RiftShot`.
/// * `template` - Filename template. Empty selects [`DEFAULT_FILENAME_TEMPLATE`].
/// * `quality` - Original or compressed PNG.
///
/// # Returns
/// * `CoreResult<PathBuf>` - Path that was written.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] when the directory or file cannot be created.
/// * Returns a codec error when encoding fails.
///
/// # Examples
/// ```ignore
/// let path = quick_save_image(&image, "", "", OutputQuality::Original)?;
/// ```
pub fn quick_save_image(
    image: &RgbaImage,
    directory: &str,
    template: &str,
    quality: OutputQuality,
) -> CoreResult<PathBuf> {
    let dir = resolve_save_directory(directory);
    fs::create_dir_all(&dir).map_err(|err| CoreError::InvalidArgument {
        detail: format!("failed to create save directory {}: {err}", dir.display()),
    })?;
    let path = resolve_unique_quick_save_path(&dir, template)?;
    let bytes = encode_image(
        image,
        EncodeOptions {
            format: ImageFormat::Png,
            output_quality: quality,
            ..EncodeOptions::default()
        },
    )?;
    fs::write(&path, bytes).map_err(|err| CoreError::InvalidArgument {
        detail: format!("failed to write {}: {err}", path.display()),
    })?;
    Ok(path)
}

/// Resolves an unused `.png` file path under `dir` for `template`, advancing `{index}` (`1..10_000`)
/// when `template` contains `{index}` before falling back to `-{n}` suffix disambiguation.
///
/// # Arguments
/// * `dir` - Target output directory.
/// * `template` - Raw filename template from settings.
///
/// # Returns
/// * `CoreResult<PathBuf>` - Unused `.png` path under `dir`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if all `1..10_000` candidate names already exist.
///
/// # Examples
/// ```ignore
/// let path = resolve_unique_quick_save_path(Path::new("/tmp"), "Shot-{index}")?;
/// ```
fn resolve_unique_quick_save_path(dir: &Path, template: &str) -> CoreResult<PathBuf> {
    if template.contains("{index}") {
        for idx in 1..10_000u32 {
            let stem = render_filename(template, idx);
            let candidate = dir.join(format!("{stem}.png"));
            if !candidate.exists() {
                return Ok(candidate);
            }
        }
        let fallback_stem = render_filename(template, 1);
        return unique_png(dir, &fallback_stem);
    }
    let stem = render_filename(template, 1);
    unique_png(dir, &stem)
}

/// Finds the first unused `.png` file path for `stem` inside `dir` (`{stem}.png`, `{stem}-2.png`, ...).
///
/// # Arguments
/// * `dir` - Target output directory.
/// * `stem` - Sanitized filename stem without extension.
///
/// # Returns
/// * `CoreResult<PathBuf>` - Unused `.png` path under `dir`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidArgument`] if all `1..10_000` candidate names already exist.
///
/// # Examples
/// ```ignore
/// let path = unique_png(Path::new("/tmp"), "RiftShot-1")?;
/// ```
fn unique_png(dir: &Path, stem: &str) -> CoreResult<PathBuf> {
    let first = dir.join(format!("{stem}.png"));
    if !first.exists() {
        return Ok(first);
    }
    for n in 2..10_000 {
        let path = dir.join(format!("{stem}-{n}.png"));
        if !path.exists() {
            return Ok(path);
        }
    }
    Err(CoreError::InvalidArgument {
        detail: format!("no free filename for {stem} in {}", dir.display()),
    })
}

/// Resolves the user's `Pictures` directory from `USERPROFILE` or `HOME` (falling back to `.`).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `PathBuf` - User `Pictures` directory path.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pics = pictures_dir();
/// ```
fn pictures_dir() -> PathBuf {
    if let Some(user) = std::env::var_os("USERPROFILE").filter(|v| !v.is_empty()) {
        return PathBuf::from(user).join("Pictures");
    }
    if let Some(home) = std::env::var_os("HOME").filter(|v| !v.is_empty()) {
        return PathBuf::from(home).join("Pictures");
    }
    PathBuf::from(".")
}

struct Stamp {
    year: String,
    month: String,
    day: String,
    hour: String,
    minute: String,
    second: String,
}

/// Captures zero-padded local wall-clock date and time strings for filename token substitution.
///
/// Uses `localtime_r` on Unix (`libSystem` / `libc`) and `GetLocalTime` on Windows (`kernel32`),
/// falling back to UTC epoch arithmetic only if the OS local-time query is unavailable.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Stamp` - Formatted local `yyyy`, `MM`, `dd`, `HH`, `mm`, and `ss` strings.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let s = local_stamp();
/// assert_eq!(s.year.len(), 4);
/// ```
fn local_stamp() -> Stamp {
    #[cfg(windows)]
    {
        #[repr(C)]
        struct Win32SystemTime {
            year: u16,
            month: u16,
            day_of_week: u16,
            day: u16,
            hour: u16,
            minute: u16,
            second: u16,
            milliseconds: u16,
        }
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn GetLocalTime(lp_system_time: *mut Win32SystemTime);
        }
        let mut st = Win32SystemTime {
            year: 1970,
            month: 1,
            day_of_week: 0,
            day: 1,
            hour: 0,
            minute: 0,
            second: 0,
            milliseconds: 0,
        };
        // SAFETY: `st` is a valid initialized `SYSTEMTIME` stack struct populated by `GetLocalTime`.
        unsafe { GetLocalTime(&mut st) };
        Stamp {
            year: format!("{:04}", st.year),
            month: format!("{:02}", st.month),
            day: format!("{:02}", st.day),
            hour: format!("{:02}", st.hour),
            minute: format!("{:02}", st.minute),
            second: format!("{:02}", st.second),
        }
    }

    #[cfg(unix)]
    {
        #[repr(C)]
        struct PosixTm {
            tm_sec: core::ffi::c_int,
            tm_min: core::ffi::c_int,
            tm_hour: core::ffi::c_int,
            tm_mday: core::ffi::c_int,
            tm_mon: core::ffi::c_int,
            tm_year: core::ffi::c_int,
            tm_wday: core::ffi::c_int,
            tm_yday: core::ffi::c_int,
            tm_isdst: core::ffi::c_int,
            tm_gmtoff: core::ffi::c_long,
            tm_zone: *const core::ffi::c_char,
            _pad: [u64; 4],
        }
        unsafe extern "C" {
            fn localtime_r(timep: *const core::ffi::c_long, result: *mut PosixTm) -> *mut PosixTm;
        }
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs() as core::ffi::c_long)
            .unwrap_or(0);
        let mut tm = PosixTm {
            tm_sec: 0,
            tm_min: 0,
            tm_hour: 0,
            tm_mday: 1,
            tm_mon: 0,
            tm_year: 70,
            tm_wday: 0,
            tm_yday: 0,
            tm_isdst: 0,
            tm_gmtoff: 0,
            tm_zone: core::ptr::null(),
            _pad: [0; 4],
        };
        // SAFETY: Passing valid pointers to stack `secs` and `tm` into thread-safe POSIX `localtime_r`.
        let res = unsafe { localtime_r(&secs, &mut tm) };
        if !res.is_null() {
            let year = 1900 + tm.tm_year;
            let month = (tm.tm_mon + 1).clamp(1, 12) as u32;
            let day = tm.tm_mday.clamp(1, 31) as u32;
            let hour = tm.tm_hour.clamp(0, 23) as u32;
            let minute = tm.tm_min.clamp(0, 59) as u32;
            let second = tm.tm_sec.clamp(0, 60) as u32;
            return Stamp {
                year: format!("{year:04}"),
                month: format!("{month:02}"),
                day: format!("{day:02}"),
                hour: format!("{hour:02}"),
                minute: format!("{minute:02}"),
                second: format!("{second:02}"),
            };
        }
    }

    #[cfg(not(windows))]
    {
        utc_stamp_fallback()
    }
}

/// Computes a UTC date/time [`Stamp`] from [`SystemTime::now`] as a portable fallback.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Stamp` - Zero-padded UTC date/time fields.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let s = utc_stamp_fallback();
/// ```
#[cfg(not(windows))]
fn utc_stamp_fallback() -> Stamp {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let days = secs / 86_400;
    let tod = secs % 86_400;
    let (year, month, day) = civil_from_days(days as i64);
    Stamp {
        year: format!("{year:04}"),
        month: format!("{month:02}"),
        day: format!("{day:02}"),
        hour: format!("{:02}", tod / 3600),
        minute: format!("{:02}", (tod % 3600) / 60),
        second: format!("{:02}", tod % 60),
    }
}

/// Converts days since the Unix epoch (`1970-01-01`) into Gregorian `(year, month, day)` using Howard Hinnant's algorithm.
///
/// # Arguments
/// * `z` - Signed day count relative to `1970-01-01`.
///
/// # Returns
/// * `(i32, u32, u32)` - Calendar `(year, month, day)` with `month` in `1..=12` and `day` in `1..=31`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(civil_from_days(0), (1970, 1, 1));
/// ```
#[cfg(not(windows))]
fn civil_from_days(z: i64) -> (i32, u32, u32) {
    let z = z + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe as i64 + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };
    (y as i32, m as u32, d as u32)
}

/// Replaces illegal path/control characters in `raw` with `_` and falls back to `"RiftShot"` when empty.
///
/// # Arguments
/// * `raw` - Candidate filename stem.
///
/// # Returns
/// * `String` - Cross-platform safe single path component.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(sanitize_component("a/b:c"), "a_b_c");
/// ```
fn sanitize_component(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_control() || matches!(ch, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
            out.push('_');
        } else {
            out.push(ch);
        }
    }
    let trimmed = out.trim().trim_matches('.');
    if trimmed.is_empty() {
        "RiftShot".to_string()
    } else {
        trimmed.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn template_replaces_index_and_strips_separators() {
        assert_eq!(render_filename("Shot-{index}", 7), "Shot-7");
        assert_eq!(render_filename("a/b", 1), "a_b");
        assert!(!render_filename("   ", 1).is_empty());
    }

    #[test]
    fn configured_directory_wins_over_the_default() {
        assert_eq!(
            resolve_save_directory("/tmp/shots"),
            PathBuf::from("/tmp/shots")
        );
    }

    #[test]
    fn quick_save_increments_index_token_on_collision() {
        use crate::image_buf::RgbaColor;
        let unique_dir = std::env::temp_dir().join(format!(
            "riftshot-savename-test-{}",
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_nanos())
                .unwrap_or(1)
        ));
        let img = RgbaImage::filled(2, 2, RgbaColor::white()).unwrap();
        let dir_str = unique_dir.to_string_lossy();
        let p1 = quick_save_image(&img, &dir_str, "Shot-{index}", OutputQuality::Original).unwrap();
        let p2 = quick_save_image(&img, &dir_str, "Shot-{index}", OutputQuality::Original).unwrap();
        let p3 = quick_save_image(&img, &dir_str, "Shot-{index}", OutputQuality::Original).unwrap();
        assert_eq!(p1.file_name().and_then(|s| s.to_str()), Some("Shot-1.png"));
        assert_eq!(p2.file_name().and_then(|s| s.to_str()), Some("Shot-2.png"));
        assert_eq!(p3.file_name().and_then(|s| s.to_str()), Some("Shot-3.png"));
        let _ = fs::remove_dir_all(&unique_dir);
    }
}
