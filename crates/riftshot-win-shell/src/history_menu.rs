//! Tray submenu for the newest local screenshots.

use std::cell::RefCell;
use std::fs;
use std::path::Path;

use riftshot_core::codec::decode_image;
use riftshot_core::history::{clear_history, history_directory, list_history, record_history};
use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreatePopupMenu, HMENU, MF_CHECKED, MF_GRAYED, MF_POPUP, MF_SEPARATOR, MF_STRING,
};

use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::tray::escape_win32_menu_amp;

/// First `WM_COMMAND` id reserved for history entries.
pub const HISTORY_ID_BASE: u16 = 1600;
/// Number of history slots. Matches `riftshot_core::history::HISTORY_LIMIT`.
pub const HISTORY_ID_COUNT: u16 = 20;
const HISTORY_CMD_OPEN: u16 = 1580;
const HISTORY_CMD_CLEAR: u16 = 1581;
const HISTORY_CMD_TOGGLE: u16 = 1582;

thread_local! {
    static HISTORY_PATHS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}

/// Appends a History popup to `hmenu`.
///
/// # Arguments
/// * `hmenu` - Tray popup menu.
///
/// # Returns
/// * `()` - Adds the submenu. An empty history shows one disabled item.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// append_history_submenu(hmenu);
/// ```
pub(crate) fn append_history_submenu(hmenu: HMENU) {
    let entries = list_history();
    HISTORY_PATHS.with(|slot| {
        *slot.borrow_mut() = entries.iter().map(|entry| entry.path.clone()).collect();
    });
    // SAFETY: Submenu is attached to `hmenu` and destroyed with it.
    let submenu = unsafe { CreatePopupMenu() };
    if submenu.is_null() {
        return;
    }
    if entries.is_empty() {
        append_item(submenu, 0, wtr("menu.history_empty"), MF_GRAYED | MF_STRING);
    } else {
        for (idx, entry) in entries
            .iter()
            .enumerate()
            .take(usize::from(HISTORY_ID_COUNT))
        {
            let id = usize::from(HISTORY_ID_BASE) + idx;
            append_item(submenu, id, &entry.name, MF_STRING);
        }
    }
    append_item(submenu, 0, "", MF_SEPARATOR);
    append_item(
        submenu,
        usize::from(HISTORY_CMD_OPEN),
        wtr("menu.history_open_folder"),
        MF_STRING,
    );
    append_item(
        submenu,
        usize::from(HISTORY_CMD_CLEAR),
        wtr("menu.history_clear"),
        MF_STRING,
    );
    let toggle_flags = if crate::state::current_settings().history_enabled {
        MF_STRING | MF_CHECKED
    } else {
        MF_STRING
    };
    append_item(
        submenu,
        usize::from(HISTORY_CMD_TOGGLE),
        wtr("menu.history_enabled"),
        toggle_flags,
    );
    let title = to_wide_null(&escape_win32_menu_amp(wtr("menu.history")));
    // SAFETY: Attaching the history popup to the tray menu.
    unsafe { AppendMenuW(hmenu, MF_POPUP, submenu as usize, title.as_ptr()) };
}

/// Opens a history screenshot in the editor when `cmd` is a history id.
///
/// # Arguments
/// * `cmd` - `WM_COMMAND` id.
///
/// # Returns
/// * `bool` - `true` when the id belonged to the history menu.
///
/// # Errors / Exceptions
/// * A missing or corrupt file is ignored.
///
/// # Examples
/// ```ignore
/// let _ = open_history_command(1600);
/// ```
pub(crate) fn open_history_command(cmd: u16) -> bool {
    if cmd == HISTORY_CMD_OPEN {
        open_history_folder();
        return true;
    }
    if cmd == HISTORY_CMD_CLEAR {
        let _ = clear_history();
        return true;
    }
    if cmd == HISTORY_CMD_TOGGLE {
        toggle_history_enabled();
        return true;
    }
    if !(HISTORY_ID_BASE..HISTORY_ID_BASE + HISTORY_ID_COUNT).contains(&cmd) {
        return false;
    }
    let index = usize::from(cmd - HISTORY_ID_BASE);
    let path = HISTORY_PATHS.with(|slot| slot.borrow().get(index).cloned());
    if let Some(path) = path {
        open_history_file(&path);
    }
    true
}

/// Archives `image` on a background thread when local history is enabled.
///
/// # Arguments
/// * `image` - Final exported RGBA8 screenshot.
///
/// # Returns
/// * `()` - Returns immediately. Encoding happens off the UI thread.
///
/// # Errors / Exceptions
/// * None. Disk errors are ignored.
///
/// # Examples
/// ```ignore
/// record_exported_history(&image);
/// ```
pub(crate) fn record_exported_history(image: &RgbaImage) {
    if !crate::state::current_settings().history_enabled {
        return;
    }
    let image = image.clone();
    std::thread::spawn(move || {
        let _ = record_history(&image);
    });
}

/// Opens the local screenshot history directory in Windows Explorer.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Creates the history directory if absent and launches Explorer.
///
/// # Errors / Exceptions
/// * None. Shell launch failures are logged and ignored.
///
/// # Examples
/// ```ignore
/// open_history_folder();
/// ```
fn open_history_folder() {
    let Some(dir) = history_directory() else {
        return;
    };
    let _ = fs::create_dir_all(&dir);
    let _ = std::process::Command::new("explorer").arg(&dir).spawn();
}

/// Toggles whether exported screenshots are saved to local history and persists settings.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Flips `history_enabled` in settings.
///
/// # Errors / Exceptions
/// * None. Persistence errors are logged and leave prior settings intact.
///
/// # Examples
/// ```ignore
/// toggle_history_enabled();
/// ```
fn toggle_history_enabled() {
    let mut settings = crate::state::current_settings();
    settings.history_enabled = !settings.history_enabled;
    let _ = crate::state::apply_and_save_settings(settings);
}

/// Decodes a history PNG file at `path` and opens it as a tab in the Editor window.
///
/// # Arguments
/// * `path` - Filesystem path to the saved history `.png` file.
///
/// # Returns
/// * `()` - Opens the image in the Editor when readable and valid; silently ignores missing files.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_history_file("C:\\Users\\demo\\AppData\\Roaming\\RiftShot\\history\\shot.png");
/// ```
fn open_history_file(path: &str) {
    let Ok(bytes) = fs::read(path) else {
        return;
    };
    let Ok(image) = decode_image(&bytes) else {
        return;
    };
    let name = Path::new(path)
        .file_name()
        .and_then(|name| name.to_str())
        .unwrap_or("riftshot.png")
        .to_string();
    let _ = crate::editor::win32::open_editor_window(image, Some(name));
}

/// Appends a UTF-8 menu entry (with `&` escaped) onto `menu`.
///
/// # Arguments
/// * `menu` - Destination Win32 `HMENU` handle.
/// * `id` - Menu command identifier.
/// * `label` - Raw UTF-8 item text.
/// * `flags` - Win32 `MF_*` item flags.
///
/// # Returns
/// * `()` - Mutates `menu` in place.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// append_item(submenu, 1500, "shot-1.png", MF_STRING);
/// ```
fn append_item(menu: HMENU, id: usize, label: &str, flags: u32) {
    let wide = to_wide_null(&escape_win32_menu_amp(label));
    // SAFETY: `menu` is live and `wide` is NUL-terminated.
    unsafe { AppendMenuW(menu, flags, id, wide.as_ptr()) };
}
