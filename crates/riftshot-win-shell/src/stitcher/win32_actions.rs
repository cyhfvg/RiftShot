//! Stitcher command dispatch, modern popover dropdowns, and numeric stepper mutations.

use std::ptr;

use anyhow::Result;
use riftshot_core::codec::format_byte_size;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use riftshot_core::stitch::{ResizeStrategy, StitchAlignment, StitchDirection};
use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::Graphics::Gdi::{InvalidateRect, ScreenToClient};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    SetFocus, VK_BACK, VK_DELETE, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;

use super::win32::{
    DARK_GRAY_BG, STITCHER, clear_stitch_queue, close_stitcher_window, ensure_selected_row_visible,
    refresh_estimate_and_preview,
};
use super::win32_geom::{BgPreset, DropdownField, StepperField, StitchHitTarget};
use crate::modern_ui::win32::show_modern_dropdown_menu;
use crate::screen::win32::{
    copy_image_to_clipboard, is_alt_key_down, open_images_dialog, save_image_dialog,
};
use crate::state::{
    current_copy_quality, current_save_quality, quality_short_label, resolve_effective_quality,
    wtr, wtr_args,
};
use crate::ui::gdi::{choose_color_dialog, show_error_box};
use crate::ui::scale_for_dpi;

/// Commits any active numeric keyboard edit buffer (`focused_stepper`) into `StitchConfig`.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Parses typed digits (`0..=512`), clears edit focus, and refreshes preview if changed.
///
/// # Errors / Exceptions
/// * Unparseable text is discarded cleanly without altering the previous numeric value.
///
/// # Examples
/// ```ignore
/// commit_focused_stepper_buffer();
/// ```
pub(super) fn commit_focused_stepper_buffer() {
    let changed = STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let Some(field) = rt.focused_stepper.take() else {
            return false;
        };
        if let Ok(parsed) = rt.stepper_edit_buf.trim().parse::<u32>() {
            let clamped = parsed.min(512);
            match field {
                StepperField::Gap => rt.ctrl.config_mut().gap = clamped,
                StepperField::Padding => rt.ctrl.config_mut().padding = clamped,
            }
            rt.stepper_edit_buf.clear();
            true
        } else {
            rt.stepper_edit_buf.clear();
            false
        }
    });
    if changed {
        refresh_estimate_and_preview();
    }
}

/// Adjusts `field` (`Gap` or `Padding`) by `delta` pixels (`0..=512`) and refreshes the preview.
///
/// # Arguments
/// * `field` - Target [`StepperField`] (`Gap` or `Padding`).
/// * `delta` - Signed pixel delta (e.g. `-2` or `+2`).
///
/// # Returns
/// * `()` - Clamps updated value to `0..=512` and refreshes preview.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// step_numeric_field(StepperField::Gap, 2);
/// ```
pub(super) fn step_numeric_field(field: StepperField, delta: i32) {
    commit_focused_stepper_buffer();
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let cur = match field {
            StepperField::Gap => rt.ctrl.config().gap as i32,
            StepperField::Padding => rt.ctrl.config().padding as i32,
        };
        let next = (cur + delta).clamp(0, 512) as u32;
        match field {
            StepperField::Gap => rt.ctrl.config_mut().gap = next,
            StepperField::Padding => rt.ctrl.config_mut().padding = next,
        }
    });
    refresh_estimate_and_preview();
}

/// Opens a modern macOS-styled popover dropdown for `field` and applies the chosen option.
///
/// # Arguments
/// * `hwnd` - Stitcher window handle.
/// * `field` - Clicked [`DropdownField`] (`Direction`, `Alignment`, `Resize`, or `Background`).
///
/// # Returns
/// * `()` - Displays anchored popover menu and updates `StitchConfig` on selection.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_stitch_dropdown(hwnd, DropdownField::Direction);
/// ```
fn open_stitch_dropdown(hwnd: HWND, field: DropdownField) {
    commit_focused_stepper_buffer();
    let popup_ctx = STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.active_dropdown = Some(field);
        let dpi = rt.dpi;
        let (pill_rc, items, cur_idx) = match field {
            DropdownField::Direction => {
                let cur = match rt.ctrl.config().direction {
                    StitchDirection::Vertical => 0,
                    StitchDirection::Horizontal => 1,
                };
                (
                    rt.geom.dd_dir,
                    vec![
                        wtr("stitch.dir.vertical").to_string(),
                        wtr("stitch.dir.horizontal").to_string(),
                    ],
                    cur,
                )
            }
            DropdownField::Alignment => {
                let cur = match rt.ctrl.config().alignment {
                    StitchAlignment::Start => 0,
                    StitchAlignment::Center => 1,
                    StitchAlignment::End => 2,
                };
                (
                    rt.geom.dd_align,
                    vec![
                        wtr("stitch.align.start").to_string(),
                        wtr("stitch.align.center").to_string(),
                        wtr("stitch.align.end").to_string(),
                    ],
                    cur,
                )
            }
            DropdownField::Resize => {
                let cur = match rt.ctrl.config().resize_strategy {
                    ResizeStrategy::None => 0,
                    ResizeStrategy::MatchMax => 1,
                    ResizeStrategy::MatchMin => 2,
                    ResizeStrategy::MatchFirst | ResizeStrategy::FixedCrossAxis(_) => 3,
                };
                (
                    rt.geom.dd_resize,
                    vec![
                        wtr("stitch.resize.none").to_string(),
                        wtr("stitch.resize.match_max").to_string(),
                        wtr("stitch.resize.match_min").to_string(),
                        wtr("stitch.resize.match_first").to_string(),
                    ],
                    cur,
                )
            }
            DropdownField::Background => (
                rt.geom.dd_bg,
                vec![
                    wtr("stitch.bg.white").to_string(),
                    wtr("stitch.bg.dark_gray").to_string(),
                    wtr("stitch.bg.transparent").to_string(),
                    wtr("stitch.bg.custom").to_string(),
                ],
                rt.bg_preset as usize,
            ),
        };
        (pill_rc, items, cur_idx, dpi)
    });

    // SAFETY: Highlighting active dropdown pill border.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    let (pill_rc, items, cur_idx, dpi) = popup_ctx;
    // SAFETY: Opening sleek macOS-style floating popover selector on `hwnd`.
    let chosen = unsafe { show_modern_dropdown_menu(hwnd, pill_rc, &items, cur_idx, dpi) };

    let mut pick_custom_color = false;
    STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        rt.active_dropdown = None;
        if let Some(idx) = chosen {
            match field {
                DropdownField::Direction => {
                    rt.ctrl.set_direction(if idx == 1 {
                        StitchDirection::Horizontal
                    } else {
                        StitchDirection::Vertical
                    });
                }
                DropdownField::Alignment => {
                    rt.ctrl.config_mut().alignment = match idx {
                        0 => StitchAlignment::Start,
                        2 => StitchAlignment::End,
                        _ => StitchAlignment::Center,
                    };
                }
                DropdownField::Resize => {
                    rt.ctrl.config_mut().resize_strategy = match idx {
                        1 => ResizeStrategy::MatchMax,
                        2 => ResizeStrategy::MatchMin,
                        3 => ResizeStrategy::MatchFirst,
                        _ => ResizeStrategy::None,
                    };
                }
                DropdownField::Background => match idx {
                    0 => {
                        rt.bg_preset = BgPreset::White;
                        rt.ctrl.config_mut().background = RgbaColor::white();
                    }
                    1 => {
                        rt.bg_preset = BgPreset::DarkGray;
                        rt.ctrl.config_mut().background = DARK_GRAY_BG;
                    }
                    2 => {
                        rt.bg_preset = BgPreset::Transparent;
                        rt.ctrl.config_mut().background = RgbaColor::transparent();
                    }
                    _ => {
                        rt.bg_preset = BgPreset::Custom;
                        let custom = rt.custom_bg;
                        rt.ctrl.config_mut().background = custom;
                        pick_custom_color = true;
                    }
                },
            }
        }
    });

    if pick_custom_color {
        choose_stitch_bg_color(hwnd);
    } else if chosen.is_some() {
        refresh_estimate_and_preview();
    } else {
        // SAFETY: Clearing active dropdown border when dismissed without selection.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }
}

/// Opens the native color dialog to pick a custom background color and sets `BgPreset::Custom`.
///
/// # Arguments
/// * `hwnd` - Stitcher window handle.
///
/// # Returns
/// * `()` - Updates `custom_bg` and `StitchConfig::background` when confirmed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// choose_stitch_bg_color(hwnd);
/// ```
fn choose_stitch_bg_color(hwnd: HWND) {
    let initial = STITCHER.with(|slot| slot.borrow().custom_bg);
    // SAFETY: `hwnd` is the live Stitcher window; no `RefCell` borrow held.
    if let Some(chosen) = unsafe { choose_color_dialog(hwnd, initial) } {
        STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            rt.custom_bg = chosen;
            rt.bg_preset = BgPreset::Custom;
            rt.ctrl.config_mut().background = chosen;
        });
        refresh_estimate_and_preview();
    } else {
        refresh_estimate_and_preview();
    }
}

/// Obtains the latest stitched image (using cached `last_rendered` or rendering freshly).
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<RgbaImage>` - Composited stitched RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns an error if the queue is empty or exceeds OOM safety limits.
///
/// # Examples
/// ```ignore
/// let img = current_or_render_stitched()?;
/// ```
fn current_or_render_stitched() -> Result<RgbaImage> {
    STITCHER.with(|slot| {
        let rt = slot.borrow();
        if let Some(ref cached) = rt.last_rendered {
            Ok(cached.clone())
        } else {
            Ok(rt.ctrl.render()?)
        }
    })
}

/// Executes a clicked [`StitchHitTarget`] action inside `hwnd`.
///
/// # Arguments
/// * `hwnd` - Stitcher window handle.
/// * `target` - Clicked [`StitchHitTarget`].
///
/// # Returns
/// * `()` - Mutates queue/parameters, opens popovers/dialogs, or exports stitched output.
///
/// # Errors / Exceptions
/// * Any render, clipboard, or save error is surfaced via [`show_error_box`].
///
/// # Examples
/// ```ignore
/// execute_stitch_target(hwnd, StitchHitTarget::RefreshPreview);
/// ```
pub(super) fn execute_stitch_target(hwnd: HWND, target: StitchHitTarget) {
    if !matches!(target, StitchHitTarget::StepperValue(_)) {
        commit_focused_stepper_buffer();
    }

    match target {
        StitchHitTarget::QueueRow(idx) => {
            STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if idx < rt.ctrl.queue().len() {
                    rt.selected_idx = Some(idx);
                }
            });
            // SAFETY: Repainting selected row highlight.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
        StitchHitTarget::CaptureAdd => {
            crate::tray::win32::start_capture_from_stitcher();
        }
        StitchHitTarget::Import => {
            // SAFETY: `hwnd` is the live Stitcher window; no `RefCell` borrow held.
            match unsafe { open_images_dialog(hwnd, true) } {
                Ok(imgs) => {
                    if !imgs.is_empty() {
                        STITCHER.with(|slot| {
                            let mut rt = slot.borrow_mut();
                            let mut last = None;
                            for (name, img) in imgs {
                                last = Some(rt.ctrl.push_labeled(img, Some(name)));
                            }
                            rt.selected_idx = last;
                        });
                        ensure_selected_row_visible();
                        refresh_estimate_and_preview();
                    }
                }
                Err(err) => {
                    // SAFETY: `hwnd` is live.
                    unsafe { show_error_box(hwnd, &err.to_string()) };
                }
            }
        }
        StitchHitTarget::Clear => {
            clear_stitch_queue();
        }
        StitchHitTarget::MoveUp => {
            let moved = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let Some(sel) = rt.selected_idx else {
                    return false;
                };
                if rt.ctrl.move_up(sel) {
                    rt.selected_idx = Some(sel - 1);
                    true
                } else {
                    false
                }
            });
            if moved {
                ensure_selected_row_visible();
                refresh_estimate_and_preview();
            }
        }
        StitchHitTarget::MoveDown => {
            let moved = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let Some(sel) = rt.selected_idx else {
                    return false;
                };
                if rt.ctrl.move_down(sel) {
                    rt.selected_idx = Some(sel + 1);
                    true
                } else {
                    false
                }
            });
            if moved {
                ensure_selected_row_visible();
                refresh_estimate_and_preview();
            }
        }
        StitchHitTarget::Remove => {
            let removed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let Some(sel) = rt.selected_idx else {
                    return false;
                };
                if rt.ctrl.remove_at(sel) {
                    let qlen = rt.ctrl.queue().len();
                    rt.selected_idx = if qlen == 0 {
                        None
                    } else {
                        Some(sel.min(qlen - 1))
                    };
                    true
                } else {
                    false
                }
            });
            if removed {
                ensure_selected_row_visible();
                refresh_estimate_and_preview();
            }
        }
        StitchHitTarget::ToggleOverlap => {
            let available = STITCHER.with(|slot| slot.borrow().ctrl.overlap_trim_available());
            if !available {
                return;
            }
            STITCHER.with(|slot| {
                slot.borrow_mut().ctrl.toggle_overlap_mode();
            });
            refresh_estimate_and_preview();
            // SAFETY: `hwnd` is the live Stitcher window; repaint after toggling.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
        StitchHitTarget::Dropdown(field) => {
            open_stitch_dropdown(hwnd, field);
        }
        StitchHitTarget::StepperMinus(field) => {
            step_numeric_field(field, -2);
        }
        StitchHitTarget::StepperPlus(field) => {
            step_numeric_field(field, 2);
        }
        StitchHitTarget::StepperValue(field) => {
            STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let cur = match field {
                    StepperField::Gap => rt.ctrl.config().gap,
                    StepperField::Padding => rt.ctrl.config().padding,
                };
                rt.focused_stepper = Some(field);
                rt.stepper_edit_buf = cur.to_string();
            });
            // SAFETY: Focusing Stitcher window for direct digit entry and repainting focus border.
            unsafe {
                SetFocus(hwnd);
                InvalidateRect(hwnd, ptr::null(), 0);
            }
        }
        StitchHitTarget::BgColorSwatch => {
            choose_stitch_bg_color(hwnd);
        }
        StitchHitTarget::ZoomOut => {
            apply_preview_zoom_factor(hwnd, 0.8);
        }
        StitchHitTarget::ZoomIn => {
            apply_preview_zoom_factor(hwnd, 1.25);
        }
        StitchHitTarget::ZoomFit => {
            let changed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                if rt.preview_bgra.is_none() {
                    return false;
                }
                rt.preview_zoom.zoom_to_fit();
                true
            });
            if changed {
                // SAFETY: Repainting fitted thumbnail preview and zoom bar.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
        }
        StitchHitTarget::ZoomActual => {
            let changed = STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                let Some((iw, ih, _)) = rt.preview_bgra.as_ref() else {
                    return false;
                };
                let (iw, ih) = (*iw, *ih);
                let card = rt.geom.preview_card;
                let pad = scale_for_dpi(16, rt.dpi);
                rt.preview_zoom.zoom_to_actual();
                rt.preview_zoom.clamp_pan(card, iw, ih, pad);
                true
            });
            if changed {
                // SAFETY: Repainting 100% actual-size preview and zoom bar.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
        }
        StitchHitTarget::RefreshPreview => {
            refresh_estimate_and_preview();
        }
        StitchHitTarget::Copy => match current_or_render_stitched() {
            Ok(img) => {
                let quality = resolve_effective_quality(current_copy_quality(), is_alt_key_down());
                // SAFETY: `hwnd` is live; no `RefCell` borrow held.
                match unsafe { copy_image_to_clipboard(hwnd, &img, quality) } {
                    Ok(bytes) => {
                        let msg = wtr_args(
                            "stitch.summary.copied_detail",
                            &[
                                ("width", &img.width().to_string()),
                                ("height", &img.height().to_string()),
                                ("mode", quality_short_label(quality)),
                                ("size", &format_byte_size(bytes)),
                            ],
                        );
                        STITCHER.with(|slot| {
                            let mut rt = slot.borrow_mut();
                            rt.summary_is_error = false;
                            rt.summary_text = msg;
                        });
                        // SAFETY: Repainting summary banner.
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                    Err(err) => {
                        // SAFETY: `hwnd` is live.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
            Err(err) => {
                // SAFETY: `hwnd` is live.
                unsafe { show_error_box(hwnd, &err.to_string()) };
            }
        },
        StitchHitTarget::OpenInEditor => match current_or_render_stitched() {
            Ok(img) => {
                crate::tray::win32::open_editor_from_coordinator(
                    img,
                    Some(wtr("editor.tab_stitched").to_string()),
                );
            }
            Err(err) => {
                // SAFETY: `hwnd` is live.
                unsafe { show_error_box(hwnd, &err.to_string()) };
            }
        },
        StitchHitTarget::Save => match current_or_render_stitched() {
            Ok(img) => {
                let quality = resolve_effective_quality(current_save_quality(), is_alt_key_down());
                // SAFETY: `hwnd` is live.
                match unsafe { save_image_dialog(hwnd, &img, "RiftShot-Stitched.png", quality) } {
                    Ok(Some((path, bytes))) => {
                        let name = path.file_name().and_then(|n| n.to_str()).unwrap_or("file");
                        let msg = wtr_args(
                            "stitch.summary.saved_detail",
                            &[
                                ("mode", quality_short_label(quality)),
                                ("size", &format_byte_size(bytes)),
                                ("file", name),
                            ],
                        );
                        STITCHER.with(|slot| {
                            let mut rt = slot.borrow_mut();
                            rt.summary_is_error = false;
                            rt.summary_text = msg;
                        });
                        // SAFETY: Repainting summary banner.
                        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
                    }
                    Ok(None) => {}
                    Err(err) => {
                        // SAFETY: `hwnd` is live.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
            }
            Err(err) => {
                // SAFETY: `hwnd` is live.
                unsafe { show_error_box(hwnd, &err.to_string()) };
            }
        },
    }
}

/// Applies a multiplicative zoom `factor` to the Stitcher thumbnail preview without altering full-res exports.
///
/// # Arguments
/// * `hwnd` - Live Stitcher window handle.
/// * `factor` - Positive zoom multiplier (`> 1.0` zooms in, `< 1.0` zooms out).
///
/// # Returns
/// * `()` - Updates `preview_zoom` and schedules a repaint when an image is present.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// apply_preview_zoom_factor(hwnd, 1.25);
/// ```
fn apply_preview_zoom_factor(hwnd: HWND, factor: f64) {
    let changed = STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let Some((iw, ih, _)) = rt.preview_bgra.as_ref() else {
            return false;
        };
        let (iw, ih) = (*iw, *ih);
        let card = rt.geom.preview_card;
        let pad = scale_for_dpi(16, rt.dpi);
        rt.preview_zoom.zoom_by(factor, card, iw, ih, pad);
        true
    });
    if changed {
        // SAFETY: Repainting zoomed thumbnail preview and readout.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }
}

/// Handles `WM_MOUSEWHEEL` inside the Stitcher window: zooms the preview when the pointer is over
/// `preview_card`, otherwise scrolls the image queue list.
///
/// # Arguments
/// * `hwnd` - Live Stitcher window handle.
/// * `delta` - Signed wheel delta from `WM_MOUSEWHEEL` high word.
///
/// # Returns
/// * `()` - Zooms preview or scrolls queue well and repaints when changed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// handle_stitch_mouse_wheel(hwnd, delta);
/// ```
pub(super) fn handle_stitch_mouse_wheel(hwnd: HWND, delta: i16) {
    let mut pt = POINT { x: 0, y: 0 };
    // SAFETY: Reading cursor screen position and converting into `hwnd` client coordinates.
    unsafe {
        GetCursorPos(&mut pt);
        ScreenToClient(hwnd, &mut pt);
    }

    let over_preview = STITCHER.with(|slot| {
        let rt = slot.borrow();
        rt.preview_bgra.is_some() && rt.geom.preview_card.contains(pt.x, pt.y)
    });
    if over_preview {
        let steps = (f64::from(delta) / 120.0).clamp(-4.0, 4.0);
        if steps.abs() > 0.01 {
            let factor = 1.2_f64.powf(steps);
            apply_preview_zoom_factor(hwnd, factor);
        }
        return;
    }

    let over_queue = STITCHER.with(|slot| {
        let rt = slot.borrow();
        rt.geom.queue_well.contains(pt.x, pt.y)
    });
    if !over_queue {
        return;
    }

    let scrolled = STITCHER.with(|slot| {
        let mut rt = slot.borrow_mut();
        let total_h = (rt.ctrl.queue().len() as i32) * rt.geom.row_h;
        let max_scroll = (total_h - rt.geom.queue_well.height).max(0);
        if max_scroll <= 0 {
            return false;
        }
        let step = -(i32::from(delta) / 120) * (rt.geom.row_h * 2);
        let next = (rt.queue_scroll_y + step).clamp(0, max_scroll);
        if next != rt.queue_scroll_y {
            rt.queue_scroll_y = next;
            true
        } else {
            false
        }
    });
    if scrolled {
        // SAFETY: Repainting scrolled queue well.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }
}

/// Handles `WM_KEYDOWN` in the Stitcher window for focused numeric steppers, queue navigation, and preview zoom keys.
///
/// # Arguments
/// * `hwnd` - Live Stitcher window handle.
/// * `vk` - Virtual key code from `WM_KEYDOWN`.
///
/// # Returns
/// * `()` - Mutates focused stepper, queue selection, or preview zoom and repaints.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// handle_stitch_keydown(hwnd, wparam as u16);
/// ```
pub(super) fn handle_stitch_keydown(hwnd: HWND, vk: u16) {
    let stepper = STITCHER.with(|slot| slot.borrow().focused_stepper);
    if let Some(field) = stepper {
        if vk == VK_RETURN {
            commit_focused_stepper_buffer();
            // SAFETY: Repainting committed stepper.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        } else if vk == VK_ESCAPE {
            STITCHER.with(|slot| {
                let mut rt = slot.borrow_mut();
                rt.focused_stepper = None;
                rt.stepper_edit_buf.clear();
            });
            // SAFETY: Repainting cancelled stepper edit.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        } else if vk == VK_BACK {
            STITCHER.with(|slot| {
                slot.borrow_mut().stepper_edit_buf.pop();
            });
            // SAFETY: Repainting updated digit buffer.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        } else if vk == VK_UP {
            step_numeric_field(field, 2);
        } else if vk == VK_DOWN {
            step_numeric_field(field, -2);
        }
        return;
    }

    if vk == VK_ESCAPE {
        // Esc closes the Stitcher session and clears its queue, matching WM_CLOSE.
        close_stitcher_window(hwnd);
    } else if vk == VK_DELETE || vk == VK_BACK {
        execute_stitch_target(hwnd, StitchHitTarget::Remove);
    } else if vk == VK_UP {
        let changed = STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            if let Some(sel) = rt.selected_idx
                && sel > 0
            {
                rt.selected_idx = Some(sel - 1);
                return true;
            }
            false
        });
        if changed {
            ensure_selected_row_visible();
            // SAFETY: Repainting selection change.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    } else if vk == VK_DOWN {
        let changed = STITCHER.with(|slot| {
            let mut rt = slot.borrow_mut();
            let qlen = rt.ctrl.queue().len();
            if let Some(sel) = rt.selected_idx
                && sel + 1 < qlen
            {
                rt.selected_idx = Some(sel + 1);
                return true;
            }
            false
        });
        if changed {
            ensure_selected_row_visible();
            // SAFETY: Repainting selection change.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
        }
    } else if vk == 0xBB || vk == 0x6B {
        execute_stitch_target(hwnd, StitchHitTarget::ZoomIn);
    } else if vk == 0xBD || vk == 0x6D {
        execute_stitch_target(hwnd, StitchHitTarget::ZoomOut);
    } else if vk == 0x30 || vk == 0x60 {
        execute_stitch_target(hwnd, StitchHitTarget::ZoomFit);
    } else if vk == 0x31 || vk == 0x61 {
        execute_stitch_target(hwnd, StitchHitTarget::ZoomActual);
    }
}
