//! Copy, Save, Send to Stitcher, and Stitch Tabs commands for the Windows Editor.
//!
//! Extracted from `win32_actions` so the editor action dispatcher stays under the 1000-line cap.

use riftshot_core::codec::format_byte_size;
use windows_sys::Win32::Foundation::HWND;

use super::selection::{copy_shortcut_gesture_blocks_duplicate, duplicate_multi_selection};
use super::win32::{EDITOR, show_error_box};
use super::win32_actions::{refresh_editor_canvas, set_editor_status};
use crate::screen::win32::{copy_image_to_clipboard, is_alt_key_down, save_image_dialog};
use crate::state::{
    current_copy_quality, current_save_quality, quality_short_label, resolve_effective_quality,
    wtr, wtr_args,
};

/// Saves the composited image for one tab without changing the visible tab.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `index` - Zero-based tab index.
/// * `allow_alt_override` - `true` to honor `Alt` temporary quality inversion.
///
/// # Returns
/// * `bool` - `true` when a file was saved, `false` if cancelled, missing, or failed.
///
/// # Errors / Exceptions
/// * Save failures are surfaced via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// let saved = execute_save_action_at(hwnd, 1, false);
/// ```
pub(super) fn execute_save_action_at(hwnd: HWND, index: usize, allow_alt_override: bool) -> bool {
    let _guard = super::win32_quit::DirtyCloseGuard::enter();
    super::inline_text::commit_if_active();
    let title = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .and_then(|ed| ed.workspace.tabs().get(index))
            .map(|tab| tab.title.clone())
    });
    let Some(title) = title else {
        return false;
    };
    let Some(rendered) = super::beautify_actions::export_tab_image_at(hwnd, index) else {
        return false;
    };
    let quality = resolve_effective_quality(
        current_save_quality(),
        allow_alt_override && is_alt_key_down(),
    );
    let default_file = save_dialog_filename(&title);
    // SAFETY: `hwnd` is the live editor window.
    match unsafe { save_image_dialog(hwnd, &rendered, &default_file, quality) } {
        Ok(Some((path, bytes))) => {
            crate::history_menu::record_exported_history(&rendered);
            EDITOR.with(|slot| {
                if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == hwnd)
                    && let Some(tab) = ed.workspace.tab_mut(index)
                {
                    tab.mark_clean();
                }
            });
            let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
            set_editor_status(
                hwnd,
                wtr_args(
                    "editor.status.saved_detail",
                    &[
                        ("mode", quality_short_label(quality)),
                        ("size", &format_byte_size(bytes)),
                        ("file", name),
                    ],
                ),
            );
            true
        }
        Ok(None) => false,
        Err(err) => {
            // SAFETY: `hwnd` is the live editor window.
            unsafe { show_error_box(hwnd, &err.to_string()) };
            false
        }
    }
}

/// Builds the Save dialog's default PNG name from a tab title.
///
/// Characters that Windows forbids in file names become `_`. An empty title uses the annotated label.
///
/// # Arguments
/// * `title` - Tab caption.
///
/// # Returns
/// * `String` - `RiftShot-{title}.png`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let name = save_dialog_filename("Capture #1");
/// ```
fn save_dialog_filename(title: &str) -> String {
    let cleaned: String = title
        .chars()
        .map(|ch| match ch {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            other => other,
        })
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        format!("RiftShot-{}.png", wtr("editor.annotated_label"))
    } else {
        format!("RiftShot-{cleaned}.png")
    }
}

/// Saves the active tab's composited image via the Save dialog and clears its dirty flag on success.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `allow_alt_override` - `true` to honor `Alt` temporary quality inversion.
///
/// # Returns
/// * `bool` - `true` when a file was saved, `false` if cancelled or failed.
///
/// # Errors / Exceptions
/// * Save failures are surfaced via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// let saved = execute_save_action(hwnd, true);
/// ```
pub(super) fn execute_save_action(hwnd: HWND, allow_alt_override: bool) -> bool {
    let Some(index) = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .map(|ed| ed.workspace.active_index())
    }) else {
        return false;
    };
    execute_save_action_at(hwnd, index, allow_alt_override)
}

/// Copies the active tab composited image to the Windows clipboard and clears its dirty flag.
///
/// `Ctrl+C` first duplicates a multi-selection 16 pixels down and right. Auto-repeated
/// presses, a live selection drag or handle resize, and an unfinished stroke, crop, or
/// marquee skip that duplicate. The Copy button copies the image without changing the canvas.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `from_shortcut` - `true` when invoked via keyboard shortcut.
/// * `from_repeat` - `true` when the shortcut is an auto-repeated key event.
/// * `allow_alt_override` - `true` to honor `Alt` temporary quality inversion.
///
/// # Returns
/// * `()` - Copies image to clipboard and updates status text.
///
/// # Errors / Exceptions
/// * Clipboard errors are reported via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// execute_copy_action(hwnd, false, false, true);
/// ```
pub(super) fn execute_copy_action(
    hwnd: HWND,
    from_shortcut: bool,
    from_repeat: bool,
    allow_alt_override: bool,
) {
    super::inline_text::commit_if_active();
    if from_shortcut && !from_repeat {
        let duplicated = EDITOR.with(|slot| {
            let mut guard = slot.borrow_mut();
            let Some(ed) = guard.as_mut().filter(|e| e.hwnd == hwnd) else {
                return false;
            };
            // A live move, resize, stroke, crop, or marquee owns the pointer.
            // Duplicating now would switch the selection onto the copies.
            if copy_shortcut_gesture_blocks_duplicate(
                ed.dragging_selection,
                ed.resizing_handle.is_some(),
                !ed.stroke_points.is_empty(),
            ) {
                return false;
            }
            let Some(tab) = ed.workspace.active_tab_mut() else {
                return false;
            };
            duplicate_multi_selection(&mut tab.ctrl).unwrap_or(false)
        });
        if duplicated {
            refresh_editor_canvas(hwnd, None);
        }
    }
    let img = super::beautify_actions::export_active_tab_image(hwnd);
    if let Some(rendered) = img {
        let quality = resolve_effective_quality(
            current_copy_quality(),
            allow_alt_override && is_alt_key_down(),
        );
        // SAFETY: `hwnd` is the live editor window; no `RefCell` borrow held.
        match unsafe { copy_image_to_clipboard(hwnd, &rendered, quality) } {
            Ok(bytes) => {
                crate::history_menu::record_exported_history(&rendered);
                EDITOR.with(|slot| {
                    if let Some(ed) = slot.borrow_mut().as_mut().filter(|e| e.hwnd == hwnd)
                        && let Some(tab) = ed.workspace.active_tab_mut()
                    {
                        tab.mark_clean();
                    }
                });
                set_editor_status(
                    hwnd,
                    wtr_args(
                        "editor.status.copied_detail",
                        &[
                            ("mode", quality_short_label(quality)),
                            ("size", &format_byte_size(bytes)),
                        ],
                    ),
                );
            }
            Err(err) => {
                // SAFETY: `hwnd` is the live editor window.
                unsafe { show_error_box(hwnd, &err.to_string()) };
            }
        }
    }
}

/// Appends the active tab's export image, including Beautify, to the Stitcher queue.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Opens the Stitcher on success. A failed export leaves the queue unchanged.
///
/// # Errors / Exceptions
/// * Beautify render errors are surfaced by [`super::beautify_actions::export_active_tab_image`].
///
/// # Examples
/// ```ignore
/// execute_send_to_stitch(hwnd);
/// ```
pub(super) fn execute_send_to_stitch(hwnd: HWND) {
    let title = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .and_then(|ed| ed.workspace.active_tab())
            .map(|tab| tab.title.clone())
    });
    let Some(title) = title else {
        return;
    };
    let Some(rendered) = super::beautify_actions::export_active_tab_image(hwnd) else {
        return;
    };
    crate::tray::win32::send_image_to_stitcher(rendered, Some(title));
    set_editor_status(hwnd, wtr("editor.status.sent_stitch").to_string());
}

/// Replaces the Stitcher queue with every open tab's export image, including per-tab Beautify frames.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Opens the Stitcher on success. A failed tab export leaves the queue unchanged.
///
/// # Errors / Exceptions
/// * Beautify render errors are surfaced by [`super::beautify_actions::export_tab_image_at`].
///
/// # Examples
/// ```ignore
/// execute_stitch_all_tabs(hwnd);
/// ```
pub(super) fn execute_stitch_all_tabs(hwnd: HWND) {
    let Some(tab_images) = super::beautify_actions::export_all_tabs_for_stitch(hwnd) else {
        return;
    };
    let count = tab_images.len();
    crate::tray::win32::stitch_editor_tabs(tab_images);
    set_editor_status(
        hwnd,
        wtr_args(
            "editor.status.stitched_tabs",
            &[("count", &count.to_string())],
        ),
    );
}
