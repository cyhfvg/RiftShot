//! Editor chrome layout and canvas scrollbar sync for the Windows Editor.
//!
//! Extracted from `win32_geom` so hit-testing and strip scrolling stay under the 1000-line cap.

use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, MoveWindow, SB_HORZ, SB_VERT, SCROLLINFO, SIF_ALL,
};

use super::WinEditorTool;
use super::beautify::{WinAspectPreset, WinBackdropPreset};
use super::tool::{StyleKind, style_kinds};
use super::win32::EDITOR;
use super::win32_geom::{
    EditorHitTarget, ModernEditorGeometry, clamp_strip_scroll, layout_tab_strip,
    stitch_tabs_button_label, tool_segment_width_96,
};
use crate::state::wtr;
use crate::ui::{CanvasProjection, CanvasViewport, UiRect, estimate_pill_width_96, scale_for_dpi};

/// Recomputes panel tab strip, segmented tool & font style pills, bottom bar, and repositions `canvas_hwnd`.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Updates stored [`ModernEditorGeometry`], resizes canvas, and syncs scrollbars.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// layout_editor_controls(hwnd);
/// ```
pub(super) fn layout_editor_controls(hwnd: HWND) {
    let Some((
        canvas_hwnd,
        dpi,
        tab_count,
        beautify_open,
        active_tool,
        tab_scroll_x,
        tool_scroll_x,
        style_scroll_x,
    )) = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|ed| ed.hwnd == hwnd)
            .map(|ed| {
                (
                    ed.canvas_hwnd,
                    ed.dpi,
                    ed.workspace.tabs().len(),
                    ed.beautify_drawer_open,
                    ed.workspace.tool(),
                    ed.tab_scroll_x,
                    ed.tool_scroll_x,
                    ed.style_scroll_x,
                )
            })
    })
    else {
        return;
    };

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live editor client bounds.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let pad = scale_for_dpi(12, dpi);
    let chip_gap = scale_for_dpi(4, dpi);
    let chip_h = scale_for_dpi(28, dpi);
    let pill_h = scale_for_dpi(30, dpi);

    let tab_bar = UiRect::new(0, 0, cw, scale_for_dpi(44, dpi));

    let (_, tab_span) = layout_tab_strip(tab_count, cw, 0, dpi);
    let tab_scroll = clamp_strip_scroll(tab_scroll_x, tab_span, cw);
    let (tab_pills, tab_content_span) = layout_tab_strip(tab_count, cw, tab_scroll, dpi);

    let tool_y = tab_bar.bottom() + scale_for_dpi(10, dpi);
    let tools = WinEditorTool::all();
    let mut tool_unclipped = pad;
    let mut tool_layout = Vec::with_capacity(tools.len());
    for (i, &tool) in tools.iter().enumerate() {
        let bw = scale_for_dpi(tool_segment_width_96(tool), dpi);
        tool_layout.push((tool, tool_unclipped, bw));
        tool_unclipped += bw;
        if i + 1 != tools.len() {
            tool_unclipped += chip_gap;
        }
    }
    let tool_content_span = tool_layout
        .last()
        .map(|(_, x, bw)| x.saturating_add(*bw).saturating_add(pad))
        .unwrap_or(0);
    let tool_scroll = clamp_strip_scroll(tool_scroll_x, tool_content_span, cw);
    let tool_pills: Vec<(WinEditorTool, UiRect)> = tool_layout
        .into_iter()
        .map(|(tool, x, bw)| (tool, UiRect::new(x - tool_scroll, tool_y, bw, chip_h)))
        .collect();
    let tool_row = UiRect::new(0, tool_y, cw, chip_h);

    let style_y = tool_y + chip_h + scale_for_dpi(10, dpi);
    let style_gap = scale_for_dpi(6, dpi);
    let visible = style_kinds(active_tool);
    let style_specs: [(StyleKind, i32); 6] = [
        (
            StyleKind::Color,
            scale_for_dpi(estimate_pill_width_96(wtr("editor.color"), 38, 76), dpi),
        ),
        (StyleKind::Stroke, scale_for_dpi(74, dpi)),
        (StyleKind::LineStyle, scale_for_dpi(86, dpi)),
        (StyleKind::FontFamily, scale_for_dpi(152, dpi)),
        (StyleKind::FontSize, scale_for_dpi(76, dpi)),
        (StyleKind::CalloutStyle, scale_for_dpi(132, dpi)),
    ];
    let mut style_unclipped = pad;
    let mut style_layout = Vec::new();
    for (idx, (kind, bw)) in style_specs.iter().copied().enumerate() {
        if !visible.contains(&kind) {
            continue;
        }
        style_layout.push((idx, style_unclipped, bw));
        style_unclipped += bw + style_gap;
    }
    let style_content_span = style_layout
        .last()
        .map(|(_, x, bw)| x.saturating_add(*bw).saturating_add(pad))
        .unwrap_or(0);
    let style_scroll = clamp_strip_scroll(style_scroll_x, style_content_span, cw);
    let mut style_rects = [UiRect::default(); 6];
    for (idx, x, bw) in style_layout {
        style_rects[idx] = UiRect::new(x - style_scroll, style_y, bw, chip_h);
    }
    let [
        color_pill,
        stroke_pill,
        line_style_pill,
        font_family_pill,
        font_size_pill,
        callout_style_pill,
    ] = style_rects;
    let any_style = style_content_span > 0;
    let style_row = if any_style {
        UiRect::new(0, style_y, cw, chip_h)
    } else {
        UiRect::default()
    };
    let needed_top_h = if any_style {
        style_y + chip_h + scale_for_dpi(10, dpi)
    } else {
        tool_y + chip_h + scale_for_dpi(10, dpi)
    };
    let bottom_h = scale_for_dpi(54, dpi);
    let drawer_h = scale_for_dpi(78, dpi);
    let reserve = if beautify_open { drawer_h } else { 0 };
    let canvas_h = (ch - needed_top_h - bottom_h - reserve).max(1);
    let top_bar = UiRect::new(0, 0, cw, needed_top_h);
    let canvas = UiRect::new(0, needed_top_h, cw, canvas_h);
    let bottom_y = (ch - bottom_h).max(canvas.bottom() + reserve);
    let bottom_bar = UiRect::new(0, bottom_y, cw, (ch - bottom_y).max(bottom_h));

    // 4. Bottom action & export bar (includes Stitch Tabs enabled at >= 2 tabs)
    let by = bottom_bar.y + (bottom_bar.height - pill_h) / 2;
    let btn_gap = scale_for_dpi(6, dpi);
    let min_gap = scale_for_dpi(16, dpi);

    let undo_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.undo"), 22, 54), dpi);
    let redo_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.redo"), 22, 54), dpi);
    let delete_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.delete"), 22, 60), dpi);
    let front_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.front"), 22, 54), dpi);
    let back_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.back"), 22, 54), dpi);

    let stitch_tabs_lbl = stitch_tabs_button_label(tab_count);
    let save_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.save"), 28, 80), dpi);
    let stitch_tabs_w = scale_for_dpi(estimate_pill_width_96(&stitch_tabs_lbl, 26, 102), dpi);
    let stitch_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.send_to_stitch"), 24, 106),
        dpi,
    );
    let copy_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.copy"), 24, 66), dpi);
    let beautify_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.beautify"), 22, 66), dpi);

    // Greedy two-end layout: undo/redo on the left and stitch/save on the right are always
    // Tier 0 (always visible): Undo, Redo, Copy, Save.
    // Collapsible secondary controls move into the `⋯` overflow menu when narrow.
    // `Stitch Tabs` is only applicable when `tab_count >= 2`.
    let has_multi_tabs = tab_count >= 2;
    let mut keep_delete = true;
    let mut keep_front = true;
    let mut keep_back = true;
    let mut keep_stitch = true;
    let mut keep_stitch_tabs = has_multi_tabs;
    let mut keep_beautify = true;

    let more_w = scale_for_dpi(36, dpi);
    let mut undo_pill;
    let mut redo_pill;
    let mut delete_pill;
    let mut front_pill;
    let mut back_pill;
    let mut more_actions_pill;
    let mut copy_pill;
    let mut stitch_pill;
    let mut stitch_tabs_pill;
    let mut save_pill;
    let mut beautify_pill;
    let mut overflow_targets: Vec<EditorHitTarget>;
    let mut lx;
    let mut rx;

    loop {
        overflow_targets = Vec::new();
        if !keep_delete {
            overflow_targets.push(EditorHitTarget::Delete);
        }
        if !keep_front {
            overflow_targets.push(EditorHitTarget::Front);
        }
        if !keep_back {
            overflow_targets.push(EditorHitTarget::Back);
        }
        if !keep_beautify {
            overflow_targets.push(EditorHitTarget::BeautifyToggle);
        }
        if !keep_stitch {
            overflow_targets.push(EditorHitTarget::SendToStitch);
        }
        if has_multi_tabs && !keep_stitch_tabs {
            overflow_targets.push(EditorHitTarget::StitchAllTabs);
        }

        lx = pad;
        undo_pill = UiRect::new(lx, by, undo_w, pill_h);
        lx += undo_w + btn_gap;
        redo_pill = UiRect::new(lx, by, redo_w, pill_h);
        lx += redo_w + btn_gap;
        delete_pill = if keep_delete {
            let r = UiRect::new(lx, by, delete_w, pill_h);
            lx += delete_w + btn_gap;
            r
        } else {
            UiRect::default()
        };
        front_pill = if keep_front {
            let r = UiRect::new(lx, by, front_w, pill_h);
            lx += front_w + btn_gap;
            r
        } else {
            UiRect::default()
        };
        back_pill = if keep_back {
            let r = UiRect::new(lx, by, back_w, pill_h);
            lx += back_w + btn_gap;
            r
        } else {
            UiRect::default()
        };
        more_actions_pill = if !overflow_targets.is_empty() {
            let r = UiRect::new(lx, by, more_w, pill_h);
            lx += more_w + btn_gap;
            r
        } else {
            UiRect::default()
        };

        // Right group (left-to-right: beautify, stitch, stitch_tabs, copy, save)
        // with Copy (SecondaryPill) and Save (Primary) always pinned on the right.
        save_pill = UiRect::new(cw - pad - save_w, by, save_w, pill_h);
        let mut cursor = save_pill.x - btn_gap;
        copy_pill = UiRect::new(cursor - copy_w, by, copy_w, pill_h);
        cursor = copy_pill.x - btn_gap;
        stitch_tabs_pill = if keep_stitch_tabs {
            let r = UiRect::new(cursor - stitch_tabs_w, by, stitch_tabs_w, pill_h);
            cursor = r.x - btn_gap;
            r
        } else {
            UiRect::default()
        };
        stitch_pill = if keep_stitch {
            let r = UiRect::new(cursor - stitch_w, by, stitch_w, pill_h);
            cursor = r.x - btn_gap;
            r
        } else {
            UiRect::default()
        };
        beautify_pill = if keep_beautify {
            UiRect::new(cursor - beautify_w, by, beautify_w, pill_h)
        } else {
            UiRect::default()
        };
        rx = if keep_beautify {
            beautify_pill.x
        } else if keep_stitch {
            stitch_pill.x
        } else if keep_stitch_tabs {
            stitch_tabs_pill.x
        } else {
            copy_pill.x
        };

        if rx >= lx + min_gap {
            break;
        }
        if keep_stitch_tabs {
            keep_stitch_tabs = false;
        } else if keep_back {
            keep_back = false;
        } else if keep_front {
            keep_front = false;
        } else if keep_stitch {
            keep_stitch = false;
        } else if keep_beautify && !beautify_open {
            keep_beautify = false;
        } else if keep_delete {
            keep_delete = false;
        } else if keep_beautify {
            keep_beautify = false;
        } else {
            break;
        }
    }

    let status_x = lx + scale_for_dpi(8, dpi);
    let status_w = (rx - lx - scale_for_dpi(16, dpi)).max(0);
    let status_rect = UiRect::new(status_x, by, status_w, pill_h);

    // 5. Compact Beautify drawer positioned strictly between canvas and bottom_bar
    let beautify_drawer = if beautify_open {
        UiRect::new(0, canvas.bottom(), cw, drawer_h)
    } else {
        UiRect::default()
    };
    let drawer_pad = scale_for_dpi(10, dpi);
    let drawer_gap = scale_for_dpi(8, dpi);
    let drawer_chip_h = scale_for_dpi(26, dpi);
    let stepper_w = scale_for_dpi(120, dpi);
    let chev_w = scale_for_dpi(20, dpi);
    let enable_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.beautify.enable"), 24, 68),
        dpi,
    );
    let backdrop_w = [
        WinBackdropPreset::Parchment,
        WinBackdropPreset::White,
        WinBackdropPreset::Dark,
    ]
    .into_iter()
    .map(|p| scale_for_dpi(estimate_pill_width_96(p.label(), 22, 92), dpi) + chev_w)
    .max()
    .unwrap_or_else(|| scale_for_dpi(120, dpi));
    let aspect_w = [
        WinAspectPreset::None,
        WinAspectPreset::Wide,
        WinAspectPreset::Classic,
        WinAspectPreset::Square,
    ]
    .into_iter()
    .map(|p| scale_for_dpi(estimate_pill_width_96(p.label(), 22, 72), dpi) + chev_w)
    .max()
    .unwrap_or_else(|| scale_for_dpi(96, dpi));

    // Row 1: on/off toggle + padding label + padding stepper + radius label + radius stepper
    let enable_rc = UiRect::new(
        drawer_pad,
        beautify_drawer.y + drawer_pad,
        enable_w,
        drawer_chip_h,
    );
    let pad_lbl_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.beautify.padding"), 8, 48),
        dpi,
    );
    let pad_lbl_rc = UiRect::new(
        enable_rc.right() + drawer_gap,
        enable_rc.y,
        pad_lbl_w,
        drawer_chip_h,
    );
    let padding_stepper = UiRect::new(
        pad_lbl_rc.right() + drawer_gap,
        enable_rc.y,
        stepper_w,
        drawer_chip_h,
    );
    let rad_lbl_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.beautify.radius"), 8, 48),
        dpi,
    );
    let rad_lbl_rc = UiRect::new(
        padding_stepper.right() + drawer_gap,
        enable_rc.y,
        rad_lbl_w,
        drawer_chip_h,
    );
    let radius_stepper = UiRect::new(
        rad_lbl_rc.right() + drawer_gap,
        enable_rc.y,
        stepper_w,
        drawer_chip_h,
    );

    // Row 2: shadow checkbox chip + backdrop preset dropdown chip + aspect dropdown chip
    let shadow_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.beautify.shadow"), 20, 64),
        dpi,
    );
    let shadow_rc = UiRect::new(
        drawer_pad,
        enable_rc.bottom() + drawer_gap,
        shadow_w,
        drawer_chip_h,
    );
    let backdrop_rc = UiRect::new(
        shadow_rc.right() + drawer_gap,
        enable_rc.bottom() + drawer_gap,
        backdrop_w,
        drawer_chip_h,
    );
    let aspect_rc = UiRect::new(
        backdrop_rc.right() + drawer_gap,
        enable_rc.bottom() + drawer_gap,
        aspect_w,
        drawer_chip_h,
    );

    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == hwnd
        {
            ed.tab_scroll_x = tab_scroll;
            ed.tool_scroll_x = tool_scroll;
            ed.style_scroll_x = style_scroll;
            ed.geom = ModernEditorGeometry {
                tab_bar,
                tab_pills,
                tab_content_span,
                tool_row,
                style_row,
                tool_content_span,
                style_content_span,
                top_bar,
                bottom_bar,
                tool_pills,
                color_pill,
                stroke_pill,
                line_style_pill,
                font_family_pill,
                font_size_pill,
                callout_style_pill,
                undo_pill,
                redo_pill,
                delete_pill,
                front_pill,
                back_pill,
                status_rect,
                copy_pill,
                stitch_pill,
                stitch_tabs_pill,
                save_pill,
                beautify_pill,
                beautify_drawer,
                beautify_enable: enable_rc,
                beautify_padding_stepper: padding_stepper,
                beautify_padding_value: UiRect::new(
                    padding_stepper.x,
                    padding_stepper.y,
                    padding_stepper.width,
                    padding_stepper.height,
                ),
                beautify_radius_stepper: radius_stepper,
                beautify_radius_value: UiRect::new(
                    radius_stepper.x,
                    radius_stepper.y,
                    radius_stepper.width,
                    radius_stepper.height,
                ),
                beautify_shadow: shadow_rc,
                beautify_backdrop_pill: backdrop_rc,
                beautify_aspect_pill: aspect_rc,
                more_actions_pill,
                overflow_targets,
            };
        }
    });

    if !canvas_hwnd.is_null() {
        // SAFETY: Positioning studio canvas child window inside `hwnd`.
        unsafe {
            MoveWindow(
                canvas_hwnd,
                canvas.x,
                canvas.y,
                canvas.width.max(1),
                canvas.height.max(1),
                1,
            );
            InvalidateRect(hwnd, ptr::null(), 0);
        }
    }
    sync_canvas_scrollbars(hwnd);
}

/// Recomputes and applies Win32 horizontal and vertical scrollbar ranges for the active tab's canvas.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Clamps scroll positions on the active tab and updates `SCROLLINFO` on `canvas_hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// sync_canvas_scrollbars(hwnd);
/// ```
pub(super) fn sync_canvas_scrollbars(editor_hwnd: HWND) {
    let Some((canvas_hwnd, img_w, img_h, cur_sx, cur_sy, zoom, dpi)) = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == editor_hwnd)?;
        let tab = ed.workspace.active_tab()?;
        let (iw, ih, _, _) = tab.display_layout();
        Some((
            ed.canvas_hwnd,
            iw as i32,
            ih as i32,
            tab.scroll_x,
            tab.scroll_y,
            tab.zoom_millis,
            ed.dpi,
        ))
    }) else {
        return;
    };

    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying live canvas client size.
    unsafe { GetClientRect(canvas_hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);
    let pad = scale_for_dpi(28, dpi);
    let vp = CanvasViewport::compute_zoomed(CanvasProjection {
        client_w: cw,
        client_h: ch,
        img_w,
        img_h,
        scroll_x: cur_sx,
        scroll_y: cur_sy,
        pad,
        zoom_millis: zoom,
    });

    EDITOR.with(|slot| {
        if let Some(ed) = slot.borrow_mut().as_mut()
            && ed.hwnd == editor_hwnd
            && let Some(tab) = ed.workspace.active_tab_mut()
        {
            tab.scroll_x = vp.scroll_x;
            tab.scroll_y = vp.scroll_y;
        }
    });

    let si_h = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        nMin: 0,
        nMax: (vp.content_w - 1).max(0),
        nPage: cw as u32,
        nPos: vp.scroll_x,
        nTrackPos: 0,
    };
    let si_v = SCROLLINFO {
        cbSize: size_of::<SCROLLINFO>() as u32,
        fMask: SIF_ALL,
        nMin: 0,
        nMax: (vp.content_h - 1).max(0),
        nPage: ch as u32,
        nPos: vp.scroll_y,
        nTrackPos: 0,
    };
    // SAFETY: Applying horizontal & vertical `SCROLLINFO` on live canvas child window.
    unsafe {
        SetScrollInfo(canvas_hwnd, SB_HORZ, &si_h, 1);
        SetScrollInfo(canvas_hwnd, SB_VERT, &si_v, 1);
        InvalidateRect(canvas_hwnd, ptr::null(), 0);
    }
}

/// Invalidates only the editor top bar so the style row repaints as one simple rectangle.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Marks [`ModernEditorGeometry::top_bar`] dirty, or does nothing when the editor is gone.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// invalidate_editor_top_bar(editor_hwnd);
/// ```
pub(super) fn invalidate_editor_top_bar(hwnd: HWND) {
    let rect = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|ed| ed.hwnd == hwnd)
            .map(|ed| ed.geom.top_bar)
    });
    let Some(rect) = rect else {
        return;
    };
    if rect.width <= 0 || rect.height <= 0 {
        return;
    }
    let rc = RECT {
        left: rect.x,
        top: rect.y,
        right: rect.right(),
        bottom: rect.bottom(),
    };
    // SAFETY: `hwnd` is the live editor window. `rc` is a simple client rectangle above the canvas.
    unsafe {
        InvalidateRect(hwnd, &rc, 0);
    }
}
