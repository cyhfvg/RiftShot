//! Beautify drawer commands (enable, steppers, backdrop and aspect presets) for the Windows Editor.
//!
//! Extracted from `win32_actions` so the editor action dispatcher stays under the 1000-line cap.

use std::ptr;

use riftshot_core::image_buf::RgbaImage;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;

use super::beautify::clamp_beautify_step;
use super::win32::{EDITOR, EditorDropdown};
use super::win32_actions::refresh_editor_canvas;
use super::win32_layout::sync_canvas_scrollbars;
use super::{WinAspectPreset, WinBackdropPreset};
use crate::modern_ui::win32::show_modern_dropdown_menu;

use crate::ui::gdi::show_error_box;

/// Resolves the active tab's export image, applying Beautify framing when the per-tab panel is enabled.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `Option<RgbaImage>` - Raw annotated image, or the framed render when Beautify is enabled.
///
/// # Errors / Exceptions
/// * Beautify render errors are surfaced via [`show_error_box`] and yield `None`.
///
/// # Examples
/// ```ignore
/// let img = export_active_tab_image(hwnd);
/// ```
pub(super) fn export_active_tab_image(hwnd: HWND) -> Option<RgbaImage> {
    let index = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .map(|ed| ed.workspace.active_index())
    })?;
    export_tab_image_at(hwnd, index)
}

/// Resolves the export image for the tab at `index`, including Beautify when that tab enables it.
///
/// Does not change the active tab.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `index` - Zero-based tab index.
///
/// # Returns
/// * `Option<RgbaImage>` - Raw annotated image, or the framed render when Beautify is enabled.
///
/// # Errors / Exceptions
/// * Beautify render errors are surfaced via [`show_error_box`] and yield `None`.
/// * Returns `None` when `index` is out of range.
///
/// # Examples
/// ```ignore
/// let img = export_tab_image_at(hwnd, 1);
/// ```
pub(super) fn export_tab_image_at(hwnd: HWND, index: usize) -> Option<RgbaImage> {
    let exported = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == hwnd)?;
        let tab = ed.workspace.tabs().get(index)?;
        Some(tab.export_image())
    })?;
    match exported {
        Ok(image) => Some(image),
        Err(err) => {
            // SAFETY: `hwnd` is the live editor window.
            unsafe { show_error_box(hwnd, &format!("beautify render failed: {err}")) };
            None
        }
    }
}

/// Exports every open tab through [`export_tab_image_at`] without changing the active tab.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `Option<Vec<(String, RgbaImage)>>` - Ordered `(tab_title, export_image)` entries when every tab succeeds.
///
/// # Errors / Exceptions
/// * Returns `None` when fewer than two tabs are open, a tab is missing, or any tab export fails.
/// * A Beautify render error is surfaced via [`show_error_box`]. The Stitcher queue is not touched.
///
/// # Examples
/// ```ignore
/// let items = export_all_tabs_for_stitch(hwnd);
/// ```
pub(super) fn export_all_tabs_for_stitch(hwnd: HWND) -> Option<Vec<(String, RgbaImage)>> {
    let count = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == hwnd)?;
        if !ed.workspace.can_stitch_tabs() {
            return None;
        }
        Some(ed.workspace.tabs().len())
    })?;
    let mut items = Vec::with_capacity(count);
    for index in 0..count {
        let title = EDITOR.with(|slot| {
            slot.borrow()
                .as_ref()
                .filter(|e| e.hwnd == hwnd)
                .and_then(|ed| ed.workspace.tabs().get(index))
                .map(|tab| tab.title.clone())
        })?;
        let image = export_tab_image_at(hwnd, index)?;
        items.push((title, image));
    }
    Some(items)
}

/// Beautify numeric field identifier (padding vs corner radius).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BeautifyField {
    /// Uniform padding around the screenshot.
    Padding,
    /// Screenshot corner radius.
    Radius,
}

/// Steps a Beautify numeric field (padding or radius) by `delta`, clamped to `0..=512`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `field` - Target Beautify field (`padding` or `corner_radius`).
/// * `delta` - Signed step applied to the current value.
///
/// # Returns
/// * `()` - Updates the active tab's Beautify panel and repaints the drawer.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// step_beautify_field(hwnd, BeautifyField::Padding, 8);
/// ```
pub(super) fn step_beautify_field(hwnd: HWND, field: BeautifyField, delta: i32) {
    let changed = EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == hwnd
            && let Some(panel) = ed.workspace.active_beautify_panel_mut()
        {
            let next = match field {
                BeautifyField::Padding => clamp_beautify_step(panel.padding, delta),
                BeautifyField::Radius => clamp_beautify_step(panel.corner_radius, delta),
            };
            match field {
                BeautifyField::Padding => panel.padding = next,
                BeautifyField::Radius => panel.corner_radius = next,
            }
            panel.enabled = true;
            return true;
        }
        false
    });
    if changed {
        refresh_editor_canvas(hwnd, None);
        sync_canvas_scrollbars(hwnd);
    }
    // SAFETY: Repainting the Beautify drawer after a stepper change.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}

/// Beautify dropdown selector inside the drawer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BeautifyDropdown {
    /// Backdrop preset selector.
    Backdrop,
    /// Aspect preset selector.
    Aspect,
}

/// Opens the Beautify backdrop or aspect dropdown and applies the chosen preset.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `dropdown` - Which Beautify dropdown was clicked.
///
/// # Returns
/// * `()` - Updates the active tab's Beautify panel and repaints the drawer.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_beautify_dropdown(hwnd, BeautifyDropdown::Backdrop);
/// ```
pub(super) fn open_beautify_dropdown(hwnd: HWND, dropdown: BeautifyDropdown) {
    let popup_ctx = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        ed.active_dropdown = Some(match dropdown {
            BeautifyDropdown::Backdrop => EditorDropdown::BeautifyBackdrop,
            BeautifyDropdown::Aspect => EditorDropdown::BeautifyAspect,
        });
        let (pill_rc, items, cur_idx) = match dropdown {
            BeautifyDropdown::Backdrop => {
                let presets = [
                    WinBackdropPreset::Parchment,
                    WinBackdropPreset::White,
                    WinBackdropPreset::Dark,
                ];
                let items: Vec<String> = presets.iter().map(|p| p.label().to_string()).collect();
                let cur = presets
                    .iter()
                    .position(|p| {
                        ed.workspace
                            .active_beautify_panel()
                            .is_some_and(|panel| panel.backdrop == *p)
                    })
                    .unwrap_or(0);
                (ed.geom.beautify_backdrop_pill, items, cur)
            }
            BeautifyDropdown::Aspect => {
                let presets = [
                    WinAspectPreset::None,
                    WinAspectPreset::Wide,
                    WinAspectPreset::Classic,
                    WinAspectPreset::Square,
                ];
                let items = presets.iter().map(|p| p.label().to_string()).collect();
                let cur = presets
                    .iter()
                    .position(|p| {
                        ed.workspace
                            .active_beautify_panel()
                            .is_some_and(|panel| panel.aspect == *p)
                    })
                    .unwrap_or(0);
                (ed.geom.beautify_aspect_pill, items, cur)
            }
        };
        Some((pill_rc, items, cur_idx, ed.dpi))
    });
    // SAFETY: Highlighting the active Beautify dropdown border.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };

    let Some((pill_rc, items, cur_idx, dpi)) = popup_ctx else {
        return;
    };
    // SAFETY: Opening modern popover dropdown for Beautify preset selection.
    let chosen = unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &items, cur_idx, dpi) };
    let applied = EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == hwnd
        {
            ed.active_dropdown = None;
            if let Some(idx) = chosen
                && let Some(panel) = ed.workspace.active_beautify_panel_mut()
            {
                match dropdown {
                    BeautifyDropdown::Backdrop => {
                        let presets = [
                            WinBackdropPreset::Parchment,
                            WinBackdropPreset::White,
                            WinBackdropPreset::Dark,
                        ];
                        if let Some(&preset) = presets.get(idx) {
                            panel.backdrop = preset;
                            panel.enabled = true;
                            return true;
                        }
                    }
                    BeautifyDropdown::Aspect => {
                        let presets = [
                            WinAspectPreset::None,
                            WinAspectPreset::Wide,
                            WinAspectPreset::Classic,
                            WinAspectPreset::Square,
                        ];
                        if let Some(&preset) = presets.get(idx) {
                            panel.aspect = preset;
                            panel.enabled = true;
                            return true;
                        }
                    }
                };
            }
        }
        false
    });
    if applied {
        refresh_editor_canvas(hwnd, None);
        sync_canvas_scrollbars(hwnd);
    }
    // SAFETY: Repainting the Beautify drawer after a preset change.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
}
