//! Helper utilities for the Windows Settings window: native folder picker (`SHBrowseForFolderW`)
//! and live filename template preview formatting.

use std::ptr;

use riftshot_core::codec::OutputQuality;
use riftshot_core::settings::CAPTURE_DELAY_PRESETS;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::UI::Shell::{
    BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS, BROWSEINFOW, SHBrowseForFolderW, SHGetPathFromIDListW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow;

use super::settings_win::{SettingsHitTarget, SettingsWindowState};
use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::ui::{UiRect, estimate_pill_width_96, scale_for_dpi};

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
    if s.history_off_rect.contains(mx, my) {
        return Some(SettingsHitTarget::HistoryEnabled(false));
    }
    if s.history_on_rect.contains(mx, my) {
        return Some(SettingsHitTarget::HistoryEnabled(true));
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

/// Repositions and viewport-clips the native Win32 `EDIT` child controls so they never bleed over
/// the fixed top header or bottom footer while scrolling.
///
/// # Arguments
/// * `s` - Mutable [`SettingsWindowState`] whose child `EDIT` handles are updated.
/// * `cw` - Current client width in pixels.
/// * `ch` - Current client height in pixels.
///
/// # Returns
/// * `()` - Moves and clips `s.dir_edit` and `s.template_edit`.
///
/// # Safety
/// * `s.dir_edit` and `s.template_edit` must be null or valid child `HWND`s on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { reposition_settings_edits(s, cw, ch) };
/// ```
pub(super) unsafe fn reposition_settings_edits(s: &mut SettingsWindowState, cw: i32, ch: i32) {
    let dpi = s.dpi;
    let pad = scale_for_dpi(20, dpi);
    let card_w = (cw - pad * 2).max(160);
    let pill_w = scale_for_dpi(220, dpi);
    let pill_h = scale_for_dpi(28, dpi);
    let header_h = scale_for_dpi(66, dpi);
    let viewport_top = header_h;
    let footer_h = scale_for_dpi(58, dpi);
    let footer_y = (ch - footer_h).max(viewport_top);
    let gen_row_h = scale_for_dpi(36, dpi);

    let gen_hdr_y = viewport_top + scale_for_dpi(12, dpi);
    let gen_card_y = gen_hdr_y + scale_for_dpi(20, dpi) + scale_for_dpi(6, dpi);
    let right_col_x = pad + card_w - pill_w - scale_for_dpi(14, dpi);
    let row0_y = gen_card_y + scale_for_dpi(4, dpi);
    let row4_y = row0_y + gen_row_h * 4;
    let row5_y = row0_y + gen_row_h * 5;
    let scroll = s.scroll_y;
    let browse_gap = scale_for_dpi(6, dpi);
    let browse_w = scale_for_dpi(estimate_pill_width_96(wtr("settings.browse"), 20, 68), dpi);
    let dir_w = (pill_w - browse_w - browse_gap).max(scale_for_dpi(80, dpi));
    let dir_inner = UiRect::new(
        right_col_x,
        row4_y + (gen_row_h - pill_h) / 2 - scroll,
        dir_w,
        pill_h,
    )
    .inset(scale_for_dpi(12, dpi), scale_for_dpi(5, dpi));
    let template_inner = UiRect::new(
        right_col_x,
        row5_y + (gen_row_h - pill_h) / 2 - scroll,
        pill_w,
        pill_h,
    )
    .inset(scale_for_dpi(12, dpi), scale_for_dpi(5, dpi));
    let row7_y = row0_y + gen_row_h * 7;
    let limit_w = scale_for_dpi(72, dpi);
    let hist_gap = scale_for_dpi(6, dpi);
    let hist_seg = ((pill_w - limit_w - hist_gap * 2) / 2).max(scale_for_dpi(36, dpi));
    let history_on_right = right_col_x + hist_seg + hist_gap + hist_seg;
    let history_limit_inner = UiRect::new(
        history_on_right + hist_gap,
        row7_y + (gen_row_h - pill_h) / 2 - scroll,
        (right_col_x + pill_w - history_on_right - hist_gap).max(scale_for_dpi(48, dpi)),
        pill_h,
    )
    .inset(scale_for_dpi(8, dpi), scale_for_dpi(4, dpi));

    /// Moves and viewport-clips a single child `EDIT` handle to `[viewport_top, footer_y]`.
    ///
    /// # Arguments
    /// * `edit` - Child `EDIT` window handle.
    /// * `rc` - Desired inner client rectangle for the control.
    /// * `viewport_top` - Upper scrollable viewport boundary in client Y pixels.
    /// * `footer_y` - Lower scrollable viewport boundary in client Y pixels.
    ///
    /// # Returns
    /// * `()` - Updates the control's position and clipping region in place.
    ///
    /// # Safety
    /// * `edit` must be null or a live child `HWND` belonging to this Settings window on the UI thread.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// unsafe { place_clipped_edit(s.dir_edit, dir_inner, viewport_top, footer_y) };
    /// ```
    unsafe fn place_clipped_edit(edit: HWND, rc: UiRect, viewport_top: i32, footer_y: i32) {
        if edit.is_null() {
            return;
        }
        let vis_top = rc.y.max(viewport_top);
        let vis_bot = rc.bottom().min(footer_y);
        if vis_bot <= vis_top || rc.width <= 0 || rc.height <= 0 {
            // SAFETY: Moving off-viewport child edit outside client bounds.
            unsafe {
                MoveWindow(edit, -2000, -2000, 1, 1, 0);
                SetWindowRgn(edit, ptr::null_mut(), 0);
            }
            return;
        }
        // SAFETY: Positioning child edit and clipping protruding top/bottom edges via window region.
        unsafe {
            MoveWindow(edit, rc.x, rc.y, rc.width, rc.height, 0);
            if vis_top > rc.y || vis_bot < rc.bottom() {
                let rgn = CreateRectRgn(0, vis_top - rc.y, rc.width, vis_bot - rc.y);
                if !rgn.is_null() {
                    SetWindowRgn(edit, rgn, 1);
                }
            } else {
                SetWindowRgn(edit, ptr::null_mut(), 1);
            }
        }
    }

    // SAFETY: Child edits belong to this Settings window.
    unsafe {
        place_clipped_edit(s.dir_edit, dir_inner, viewport_top, footer_y);
        place_clipped_edit(s.template_edit, template_inner, viewport_top, footer_y);
        place_clipped_edit(
            s.history_limit_edit,
            history_limit_inner,
            viewport_top,
            footer_y,
        );
    }
    s.last_edit_scroll = s.scroll_y;
    s.last_edit_cw = cw;
    s.last_edit_ch = ch;
}
