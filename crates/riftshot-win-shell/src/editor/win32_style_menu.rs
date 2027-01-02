//! Style dropdown menus and live selected-text restyling for the Windows annotation editor.

use std::ptr;

use riftshot_core::annotate::LineStyle;
use riftshot_core::capture_math::ResizeHandle;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;

use super::tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES};
use super::win32::{
    EDITOR, EditorDropdown, EditorWindowState, font_family_index_for, font_size_index_for,
    show_error_box,
};
use super::win32_actions::refresh_editor_canvas;
use super::win32_geom::{LINE_STYLE_KEYS, STROKE_LABELS, STROKE_PRESETS, stroke_index_for};
use crate::modern_ui::win32::show_modern_dropdown_menu;
use crate::state::{wtr, wtr_args};
use crate::ui::gdi::rasterize_text_gdi;

/// Copies the primary selection onto the style chips and their painted indices.
///
/// # Arguments
/// * `ed` - Live editor window state.
///
/// # Returns
/// * `bool` - `true` when a chip or its index changed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let changed = sync_toolbar_from_selection(ed);
/// ```
pub(super) fn sync_toolbar_from_selection(ed: &mut EditorWindowState) -> bool {
    let text = ed
        .workspace
        .active_tab()
        .and_then(|tab| tab.ctrl.selected_text_style());
    let shape = ed
        .workspace
        .active_tab()
        .and_then(|tab| tab.ctrl.selected_shape_style());
    let mut changed = ed.workspace.sync_shared_styles_from_selection();
    if let Some((_, fam, size, _)) = text {
        let fam_idx = font_family_index_for(fam.as_deref());
        let size_idx = font_size_index_for(size);
        if ed.font_family_idx != fam_idx || ed.font_size_idx != size_idx {
            ed.font_family_idx = fam_idx;
            ed.font_size_idx = size_idx;
            changed = true;
        }
    }
    if let Some((_, width, dash)) = shape {
        let stroke_idx = stroke_index_for(width);
        if ed.stroke_idx != stroke_idx {
            ed.stroke_idx = stroke_idx;
            changed = true;
        }
        if let Some(style) = dash {
            let line_idx = usize::from(style == LineStyle::Dashed);
            if ed.line_style_idx != line_idx {
                ed.line_style_idx = line_idx;
                changed = true;
            }
        }
    }
    changed
}

/// Re-rasterizes the selected text or callout at its current size after a handle resize.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `handle` - Handle that was dragged, used to keep the opposite corner fixed.
///
/// # Returns
/// * `bool` - `true` when a selected text or callout bitmap was replaced.
///
/// # Errors / Exceptions
/// * Validation errors are displayed via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// let _ = rerasterize_selected_text_after_resize(hwnd, ResizeHandle::BottomRight);
/// ```
pub(super) fn rerasterize_selected_text_after_resize(
    editor_hwnd: HWND,
    handle: ResizeHandle,
) -> bool {
    let style_ctx = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        tab.ctrl.selected_text_style()
    });
    let Some((text, fam, size, color)) = style_ctx else {
        return false;
    };
    let Some(bmp) = rasterize_text_gdi(&text, fam.as_deref(), size, color) else {
        return false;
    };
    let res = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab_mut()?;
        Some(tab.ctrl.replace_selected_text_bitmap(handle, bmp))
    });
    match res {
        Some(Ok(true)) => true,
        Some(Err(err)) => {
            // SAFETY: `editor_hwnd` is the live editor window.
            unsafe { show_error_box(editor_hwnd, &err.to_string()) };
            false
        }
        _ => false,
    }
}

/// Re-rasterizes every selected text or callout.
///
/// A color edit keeps each annotation's own font. A font edit keeps each annotation's own color.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
/// * `toolbar_font` - `true` when the font family or size chip changed.
///
/// # Returns
/// * `bool` - `true` if at least one selected text or callout was restyled and redrawn.
///
/// # Errors / Exceptions
/// * Validation errors are displayed via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// let updated = restyle_selected_text_if_any(hwnd, false);
/// ```
pub(super) fn restyle_selected_text_if_any(editor_hwnd: HWND, toolbar_font: bool) -> bool {
    let style_ctx = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        let texts = tab.ctrl.selected_text_contents();
        if texts.is_empty() {
            return None;
        }
        Some((
            texts,
            ed.workspace.font_family().map(str::to_string),
            ed.workspace.font_size(),
            ed.workspace.color(),
        ))
    });
    let Some((texts, toolbar_family, toolbar_size, toolbar_color)) = style_ctx else {
        return false;
    };
    let rasters: Vec<_> = texts
        .iter()
        .map(|(id, text, own_family, own_size, own_color)| {
            let (family, size, color) = if toolbar_font {
                (toolbar_family.as_deref(), toolbar_size, *own_color)
            } else {
                (own_family.as_deref(), *own_size, toolbar_color)
            };
            (*id, rasterize_text_gdi(text, family, size, color))
        })
        .collect();
    let res = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab_mut()?;
        Some(tab.ctrl.apply_style_to_text_ids(&rasters, toolbar_font))
    });
    match res {
        Some(Ok(true)) => {
            let font_label = toolbar_family
                .as_deref()
                .unwrap_or_else(|| wtr("editor.font_default"));
            refresh_editor_canvas(
                editor_hwnd,
                Some(wtr_args(
                    "editor.status.text_updated",
                    &[
                        ("font", font_label),
                        ("size", &(toolbar_size.round() as u32).to_string()),
                    ],
                )),
            );
            true
        }
        Some(Err(err)) => {
            // SAFETY: `editor_hwnd` is the live editor window.
            unsafe { show_error_box(editor_hwnd, &err.to_string()) };
            false
        }
        _ => false,
    }
}

/// Opens a modern popover dropdown for Stroke Width, Font Family, or Font Size and applies selection.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `dropdown` - Which [`EditorDropdown`] pill was clicked.
///
/// # Returns
/// * `()` - Shows anchored popover, updates workspace style, and restyles selected Text if applicable.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_style_dropdown(hwnd, EditorDropdown::FontFamily);
/// ```
pub(super) fn open_style_dropdown(hwnd: HWND, dropdown: EditorDropdown) {
    match dropdown {
        EditorDropdown::BeautifyBackdrop => {
            return super::beautify_actions::open_beautify_dropdown(
                hwnd,
                super::beautify_actions::BeautifyDropdown::Backdrop,
            );
        }
        EditorDropdown::BeautifyAspect => {
            return super::beautify_actions::open_beautify_dropdown(
                hwnd,
                super::beautify_actions::BeautifyDropdown::Aspect,
            );
        }
        _ => {}
    }
    let popup_ctx = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        ed.active_dropdown = Some(dropdown);
        let (pill_rc, items, cur_idx) = match dropdown {
            EditorDropdown::Stroke => (
                ed.geom.stroke_pill,
                STROKE_LABELS.iter().map(|&s| s.to_string()).collect(),
                ed.stroke_idx,
            ),
            EditorDropdown::LineStyle => (
                ed.geom.line_style_pill,
                LINE_STYLE_KEYS
                    .iter()
                    .map(|&k| wtr(k).to_string())
                    .collect(),
                if ed.workspace.line_style() == LineStyle::Dashed {
                    1
                } else {
                    0
                },
            ),
            EditorDropdown::FontFamily => {
                let mut list = Vec::with_capacity(WINDOWS_FONT_FAMILIES.len() + 1);
                list.push(wtr("editor.font_default").to_string());
                for &fam in &WINDOWS_FONT_FAMILIES {
                    list.push(fam.to_string());
                }
                (ed.geom.font_family_pill, list, ed.font_family_idx)
            }
            EditorDropdown::FontSize => (
                ed.geom.font_size_pill,
                FONT_SIZE_PRESETS
                    .iter()
                    .map(|&sz| format!("{}px", sz.round() as u32))
                    .collect(),
                ed.font_size_idx,
            ),
            EditorDropdown::BeautifyBackdrop | EditorDropdown::BeautifyAspect => return None,
        };
        Some((pill_rc, items, cur_idx, ed.dpi, ed.canvas_hwnd))
    });
    // SAFETY: Highlighting active dropdown border.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };

    let Some((pill_rc, items, cur_idx, dpi, canvas_hwnd)) = popup_ctx else {
        return;
    };
    // SAFETY: Opening modern macOS-styled popover menu anchored at `pill_rc`.
    let chosen = unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &items, cur_idx, dpi) };
    let mut should_restyle_text = false;
    let mut should_refresh_canvas = false;
    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == hwnd
        {
            ed.active_dropdown = None;
            if let Some(idx) = chosen {
                match dropdown {
                    EditorDropdown::Stroke => {
                        let clamped = idx.min(STROKE_PRESETS.len() - 1);
                        ed.stroke_idx = clamped;
                        ed.workspace.set_stroke_width(STROKE_PRESETS[clamped]);
                        let _ = ed.workspace.active_tab_mut().map(|tab| {
                            tab.ctrl
                                .restroke_selected_from_toolbar(STROKE_PRESETS[clamped])
                        });
                        should_refresh_canvas = true;
                    }
                    EditorDropdown::LineStyle => {
                        let style = if idx == 0 {
                            LineStyle::Solid
                        } else {
                            LineStyle::Dashed
                        };
                        ed.line_style_idx = idx.min(1);
                        ed.workspace.set_line_style(style);
                        let _ = ed
                            .workspace
                            .active_tab_mut()
                            .map(|tab| tab.ctrl.redash_selected(style));
                        should_refresh_canvas = true;
                    }
                    EditorDropdown::FontFamily => {
                        let max_idx = WINDOWS_FONT_FAMILIES.len();
                        let clamped = idx.min(max_idx);
                        ed.font_family_idx = clamped;
                        let fam = if clamped == 0 {
                            None
                        } else {
                            Some(WINDOWS_FONT_FAMILIES[clamped - 1].to_string())
                        };
                        ed.workspace.set_font_family(fam);
                        should_restyle_text = true;
                    }
                    EditorDropdown::FontSize => {
                        let clamped = idx.min(FONT_SIZE_PRESETS.len() - 1);
                        ed.font_size_idx = clamped;
                        ed.workspace.set_font_size(FONT_SIZE_PRESETS[clamped]);
                        should_restyle_text = true;
                    }
                    EditorDropdown::BeautifyBackdrop | EditorDropdown::BeautifyAspect => {}
                }
            }
        }
    });

    if should_restyle_text {
        let _ = restyle_selected_text_if_any(hwnd, true);
    } else if should_refresh_canvas {
        refresh_editor_canvas(hwnd, None);
    }
    // SAFETY: Repainting closed dropdown pill, canvas (e.g. Eraser nib circle), and returning focus.
    unsafe {
        InvalidateRect(hwnd, ptr::null(), 0);
        InvalidateRect(canvas_hwnd, ptr::null(), 0);
        SetFocus(canvas_hwnd);
    }
}

/// Applies a toolbar color to the current selection and rebuilds the canvas bitmap.
///
/// Each selected shape keeps its own stroke width and dash. Selected text and callouts keep
/// their own fonts. Shapes and text share one undo step.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `chosen` - Color picked from the toolbar well.
///
/// # Returns
/// * `()` - Recolors the selection when one exists, then refreshes the canvas after a real edit.
///
/// # Errors / Exceptions
/// * Restyle errors are displayed via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// apply_toolbar_color(hwnd, RgbaColor::rgb(0, 122, 255));
/// ```
pub(super) fn apply_toolbar_color(hwnd: HWND, chosen: riftshot_core::image_buf::RgbaColor) {
    let texts = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        ed.workspace.set_color(chosen);
        let tab = ed.workspace.active_tab()?;
        Some(tab.ctrl.selected_text_contents())
    });
    let Some(texts) = texts else {
        return;
    };
    let rasters: Vec<_> = texts
        .iter()
        .map(|(id, text, own_family, own_size, _)| {
            (
                *id,
                rasterize_text_gdi(text, own_family.as_deref(), *own_size, chosen),
            )
        })
        .collect();
    let res = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let ed = guard.as_mut().filter(|e| e.hwnd == hwnd)?;
        let tab = ed.workspace.active_tab_mut()?;
        Some(if rasters.is_empty() {
            tab.ctrl.recolor_selected(chosen)
        } else {
            tab.ctrl.recolor_selected_with_text(chosen, &rasters)
        })
    });
    match res {
        Some(Ok(true)) => refresh_editor_canvas(hwnd, None),
        Some(Err(err)) => {
            // SAFETY: `hwnd` is the live editor window.
            unsafe { show_error_box(hwnd, &err.to_string()) };
        }
        _ => {}
    }
    let canvas = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|e| e.hwnd == hwnd)
            .map(|ed| ed.canvas_hwnd)
    });
    if let Some(canvas_hwnd) = canvas {
        // SAFETY: Repainting the color swatch and returning focus to the canvas.
        unsafe {
            InvalidateRect(hwnd, ptr::null(), 0);
            SetFocus(canvas_hwnd);
        }
    }
}
