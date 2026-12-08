//! Helper utilities for the Windows Settings window: native folder picker (`SHBrowseForFolderW`)
//! and live filename template preview formatting.

use std::ptr;

use riftshot_core::codec::OutputQuality;
use riftshot_core::settings::CAPTURE_DELAY_PRESETS;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
};

use super::settings_win::{SettingsHitTarget, SettingsWindowState};
use crate::screen::to_wide_null;

/// Opens the native Win32 folder browser dialog and returns the selected directory path.
///
/// # Arguments
/// * `owner` - Owning Settings window handle.
/// * `title` - Localized prompt displayed above the folder tree.
///
/// # Returns
/// * `Option<String>` - Chosen directory path, or `None` if the user cancelled.
///
/// # Errors / Exceptions
/// * None. Cancelled or failed shell dialogs return `None`.
///
/// # Examples
/// ```ignore
/// if let Some(dir) = browse_save_directory(hwnd, "Choose Folder") { ... }
/// ```
pub(super) fn browse_save_directory(owner: HWND, title: &str) -> Option<String> {
    let title_w = to_wide_null(title);
    let mut display_name = [0u16; 260];
    let bi = BROWSEINFOW {
        hwndOwner: owner,
        pidlRoot: ptr::null_mut(),
        pszDisplayName: display_name.as_mut_ptr(),
        lpszTitle: title_w.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE,
        lpfn: None,
        lParam: 0,
        iImage: 0,
    };
    // SAFETY: `bi` holds valid stack buffers and `owner` is a live window on this UI thread.
    let pidl = unsafe { SHBrowseForFolderW(&bi) };
    if pidl.is_null() {
        return None;
    }
    let mut path_buf = [0u16; 32768];
    // SAFETY: `pidl` was returned by `SHBrowseForFolderW`; always freed via `CoTaskMemFree`.
    let ok = unsafe { SHGetPathFromIDListW(pidl, path_buf.as_mut_ptr()) };
    // SAFETY: Freeing shell-allocated PIDL.
    unsafe { CoTaskMemFree(pidl.cast()) };
    if ok == 0 {
        return None;
    }
    let len = path_buf
        .iter()
        .position(|&c| c == 0)
        .unwrap_or(path_buf.len());
    let path = String::from_utf16_lossy(&path_buf[..len]);
    if path.is_empty() { None } else { Some(path) }
}

/// Renders a live filename preview for the Settings template field using the active save quality.
///
/// # Arguments
/// * `template` - Raw filename template string from the edit control.
/// * `save_quality` - Active quick-save quality (`Compressed` → `.jpg`, `Original` → `.png`).
///
/// # Returns
/// * `String` - Preview string such as `"RiftShot_20260409_001.jpg"`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let preview = preview_filename_template("RiftShot_{yyyy}{mm}{dd}_{index}", OutputQuality::Compressed);
/// ```
pub(super) fn preview_filename_template(template: &str, save_quality: OutputQuality) -> String {
    let stem = riftshot_core::save_name::render_filename(template, 1);
    let ext = match save_quality {
        OutputQuality::Compressed => "jpg",
        OutputQuality::Original => "png",
    };
    format!("{stem}.{ext}")
}

/// Hit-tests client coordinates `(mx, my)` against all interactive Settings controls.
///
/// # Arguments
/// * `s` - Active settings window geometry and state.
/// * `mx` - Pointer X in client coordinates.
/// * `my` - Pointer Y in client coordinates.
///
/// # Returns
/// * `Option<SettingsHitTarget>` - Hovered interactive control, if any.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let hit = hit_test_settings(&state, mx, my);
/// ```
pub(super) fn hit_test_settings(
    s: &SettingsWindowState,
    mx: i32,
    my: i32,
) -> Option<SettingsHitTarget> {
    // Fixed bottom footer always wins over scrolled content behind it.
    if s.reset_rect.contains(mx, my) {
        return Some(SettingsHitTarget::ResetDefaults);
    }
    if s.cancel_rect.contains(mx, my) {
        return Some(SettingsHitTarget::Cancel);
    }
    if s.save_rect.contains(mx, my) {
        return Some(SettingsHitTarget::SaveApply);
    }
    // Reject hits inside the fixed header or footer bands.
    if my < s.viewport_top || my >= s.viewport_bottom {
        return None;
    }
    if s.lang_pill_rect.contains(mx, my) {
        return Some(SettingsHitTarget::LanguageDropdown);
    }
    if s.copy_compressed_rect.contains(mx, my) {
        return Some(SettingsHitTarget::CopyQuality(OutputQuality::Compressed));
    }
    if s.copy_original_rect.contains(mx, my) {
        return Some(SettingsHitTarget::CopyQuality(OutputQuality::Original));
    }
    if s.save_compressed_rect.contains(mx, my) {
        return Some(SettingsHitTarget::SaveQuality(OutputQuality::Compressed));
    }
    if s.save_original_rect.contains(mx, my) {
        return Some(SettingsHitTarget::SaveQuality(OutputQuality::Original));
    }
    if s.launch_off_rect.contains(mx, my) {
        return Some(SettingsHitTarget::LaunchAtLogin(false));
    }
    if s.launch_on_rect.contains(mx, my) {
        return Some(SettingsHitTarget::LaunchAtLogin(true));
    }
    if s.browse_dir_rect.contains(mx, my) {
        return Some(SettingsHitTarget::BrowseDirectory);
    }
    for (idx, rc) in s.delay_chip_rects.iter().enumerate() {
        if rc.contains(mx, my) {
            return Some(SettingsHitTarget::CaptureDelay(CAPTURE_DELAY_PRESETS[idx]));
        }
    }
    for &(action, rc) in &s.shortcut_rects {
        if rc.contains(mx, my) {
            return Some(SettingsHitTarget::ShortcutPill(action));
        }
    }
    None
}
