//! Multi-tab strip, segmented capsule toolbar, font style controls, and canvas scrollbar geometry for the modern Editor window.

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
use super::win32::EDITOR;
use crate::state::{wtr, wtr_args};
use crate::ui::{CanvasProjection, CanvasViewport, UiRect, estimate_pill_width_96, scale_for_dpi};

pub(super) const STROKE_LABELS: [&str; 6] = ["2px", "3px", "5px", "8px", "14px", "22px"];
pub(super) const STROKE_PRESETS: [f32; 6] = [2.0, 3.0, 5.0, 8.0, 14.0, 22.0];
pub(super) const LINE_STYLE_KEYS: [&str; 2] =
    ["editor.line_style.solid", "editor.line_style.dashed"];

/// Interactive tab, toolbar, style, and bottom-bar hit targets inside the Editor window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditorHitTarget {
    Tab(usize),
    TabClose(usize),
    Tool(WinEditorTool),
    ColorPicker,
    StrokeDropdown,
    LineStyleDropdown,
    FontFamilyDropdown,
    FontSizeDropdown,
    /// Cycles the Callout text-box preset (`TransparentHalo` → `SolidPill` → `LightCard`).
    CalloutStyle,
    Undo,
    Redo,
    Delete,
    Front,
    Back,
    Copy,
    SendToStitch,
    StitchAllTabs,
    Save,
    BeautifyToggle,
    BeautifyEnable,
    BeautifyPaddingMinus,
    BeautifyPaddingPlus,
    BeautifyRadiusMinus,
    BeautifyRadiusPlus,
    BeautifyShadow,
    BeautifyBackdrop,
    BeautifyAspect,
    MoreActions,
}

/// Computed `DESIGN.md` geometry for the Editor window's light Parchment tab strip, `sub-nav` toolbar, canvas, and bottom bar.
#[derive(Clone, Default)]
pub(super) struct ModernEditorGeometry {
    pub(super) tab_bar: UiRect,
    pub(super) tab_pills: Vec<(UiRect, UiRect)>,
    pub(super) top_bar: UiRect,
    pub(super) bottom_bar: UiRect,
    pub(super) tool_pills: Vec<(WinEditorTool, UiRect)>,
    pub(super) color_pill: UiRect,
    pub(super) stroke_pill: UiRect,
    pub(super) line_style_pill: UiRect,
    pub(super) font_family_pill: UiRect,
    pub(super) font_size_pill: UiRect,
    pub(super) callout_style_pill: UiRect,
    pub(super) undo_pill: UiRect,
    pub(super) redo_pill: UiRect,
    pub(super) delete_pill: UiRect,
    pub(super) front_pill: UiRect,
    pub(super) back_pill: UiRect,
    pub(super) status_rect: UiRect,
    pub(super) copy_pill: UiRect,
    pub(super) stitch_pill: UiRect,
    pub(super) stitch_tabs_pill: UiRect,
    pub(super) save_pill: UiRect,
    pub(super) beautify_pill: UiRect,
    pub(super) beautify_drawer: UiRect,
    pub(super) beautify_enable: UiRect,
    pub(super) beautify_padding_stepper: UiRect,
    pub(super) beautify_padding_value: UiRect,
    pub(super) beautify_radius_stepper: UiRect,
    pub(super) beautify_radius_value: UiRect,
    pub(super) beautify_shadow: UiRect,
    pub(super) beautify_backdrop_pill: UiRect,
    pub(super) beautify_aspect_pill: UiRect,
    pub(super) more_actions_pill: UiRect,
    pub(super) overflow_targets: Vec<EditorHitTarget>,
}

impl ModernEditorGeometry {
    /// Hit-tests `(mx, my)` against all interactive panel tabs and toolbar/bottom-bar pills.
    ///
    /// # Arguments
    /// * `mx` - Pointer X in Editor client coordinates.
    /// * `my` - Pointer Y in Editor client coordinates.
    ///
    /// # Returns
    /// * `Option<EditorHitTarget>` - Hovered tab, close button, tool segment, or action pill, if any.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let hit = geom.hit_test(mx, my);
    /// ```
    pub(super) fn hit_test(&self, mx: i32, my: i32) -> Option<EditorHitTarget> {
        for (idx, &(tab_rc, close_rc)) in self.tab_pills.iter().enumerate() {
            if close_rc.contains(mx, my) {
                return Some(EditorHitTarget::TabClose(idx));
            }
            if tab_rc.contains(mx, my) {
                return Some(EditorHitTarget::Tab(idx));
            }
        }
        for &(tool, rc) in &self.tool_pills {
            if rc.contains(mx, my) {
                return Some(EditorHitTarget::Tool(tool));
            }
        }
        let pills = [
            (self.color_pill, EditorHitTarget::ColorPicker),
            (self.stroke_pill, EditorHitTarget::StrokeDropdown),
            (self.line_style_pill, EditorHitTarget::LineStyleDropdown),
            (self.font_family_pill, EditorHitTarget::FontFamilyDropdown),
            (self.font_size_pill, EditorHitTarget::FontSizeDropdown),
            (self.callout_style_pill, EditorHitTarget::CalloutStyle),
            (self.undo_pill, EditorHitTarget::Undo),
            (self.redo_pill, EditorHitTarget::Redo),
            (self.delete_pill, EditorHitTarget::Delete),
            (self.front_pill, EditorHitTarget::Front),
            (self.back_pill, EditorHitTarget::Back),
            (self.copy_pill, EditorHitTarget::Copy),
            (self.stitch_pill, EditorHitTarget::SendToStitch),
            (self.stitch_tabs_pill, EditorHitTarget::StitchAllTabs),
            (self.save_pill, EditorHitTarget::Save),
            (self.beautify_pill, EditorHitTarget::BeautifyToggle),
            (self.more_actions_pill, EditorHitTarget::MoreActions),
        ];
        for (rc, tgt) in pills {
            if rc.contains(mx, my) {
                return Some(tgt);
            }
        }
        if self.beautify_drawer.contains(mx, my) {
            if self.beautify_enable.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyEnable);
            }
            if self.beautify_padding_stepper.contains(mx, my) {
                let s = self.beautify_padding_stepper;
                let btn_w = s.height.clamp(24, (s.width / 3).max(1));
                if mx < s.x + btn_w {
                    return Some(EditorHitTarget::BeautifyPaddingMinus);
                }
                if mx >= s.right() - btn_w {
                    return Some(EditorHitTarget::BeautifyPaddingPlus);
                }
                return None;
            }
            if self.beautify_radius_stepper.contains(mx, my) {
                let s = self.beautify_radius_stepper;
                let btn_w = s.height.clamp(24, (s.width / 3).max(1));
                if mx < s.x + btn_w {
                    return Some(EditorHitTarget::BeautifyRadiusMinus);
                }
                if mx >= s.right() - btn_w {
                    return Some(EditorHitTarget::BeautifyRadiusPlus);
                }
                return None;
            }
            if self.beautify_shadow.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyShadow);
            }
            if self.beautify_backdrop_pill.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyBackdrop);
            }
            if self.beautify_aspect_pill.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyAspect);
            }
        }
        None
    }
}

/// Computes width in 96-DPI pixels for each editor tool segment in the active `i18n` locale.
///
/// # Arguments
/// * `tool` - Target [`WinEditorTool`].
///
/// # Returns
/// * `i32` - Segment width in 96-DPI pixels accommodating ASCII and CJK labels.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let w = tool_segment_width_96(WinEditorTool::Arrow);
/// ```
fn tool_segment_width_96(tool: WinEditorTool) -> i32 {
    let floor = match tool {
        WinEditorTool::Select | WinEditorTool::Ellipse | WinEditorTool::MosaicRect => 52,
        WinEditorTool::MosaicBrush | WinEditorTool::BlurBrush => 60,
        WinEditorTool::RoundedRect | WinEditorTool::Arrow | WinEditorTool::StepNumber => 48,
        WinEditorTool::Rect
        | WinEditorTool::Line
        | WinEditorTool::Highlighter
        | WinEditorTool::Pen
        | WinEditorTool::Eraser
        | WinEditorTool::Text
        | WinEditorTool::BlurRect
        | WinEditorTool::Crop => 44,
        WinEditorTool::Spotlight | WinEditorTool::Mask | WinEditorTool::Callout => 56,
    };
    estimate_pill_width_96(tool.localized_label(), 16, floor)
}

/// Returns the localized caption for the bottom-bar `Stitch Tabs` pill given the open tab count.
///
/// # Arguments
/// * `tab_count` - Number of open panel tabs in the single Editor window.
///
/// # Returns
/// * `String` - Localized `Stitch Tabs` or `Stitch Tabs (N)` label.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let lbl = stitch_tabs_button_label(3);
/// ```
pub(super) fn stitch_tabs_button_label(tab_count: usize) -> String {
    if tab_count >= 2 {
        wtr_args(
            "editor.stitch_tabs_count",
            &[("count", &tab_count.to_string())],
        )
    } else {
        wtr("editor.stitch_tabs").to_string()
    }
}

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
    let Some((canvas_hwnd, dpi, tab_count, beautify_open)) = EDITOR.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|ed| ed.hwnd == hwnd)
            .map(|ed| {
                (
                    ed.canvas_hwnd,
                    ed.dpi,
                    ed.workspace.tabs().len(),
                    ed.beautify_drawer_open,
                )
            })
    }) else {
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
    let group_gap = scale_for_dpi(10, dpi);
    let chip_h = scale_for_dpi(28, dpi);
    let pill_h = scale_for_dpi(30, dpi);
    let row_step = scale_for_dpi(36, dpi);
    let max_x = (cw - pad).max(pad + 80);

    // 1. Light `#f5f5f7` Parchment `44px` panel tab strip at top of single Editor window
    let tab_bar_h = scale_for_dpi(44, dpi);
    let tab_bar = UiRect::new(0, 0, cw, tab_bar_h);
    let mut tab_pills = Vec::with_capacity(tab_count);
    if tab_count > 0 {
        let tab_gap = scale_for_dpi(8, dpi);
        let avail_w = (cw - pad * 2 - tab_gap * (tab_count as i32 - 1)).max(scale_for_dpi(72, dpi));
        let max_tab_w = scale_for_dpi(208, dpi);
        let min_tab_w = scale_for_dpi(80, dpi);
        let tab_w = (avail_w / tab_count as i32)
            .clamp(min_tab_w, max_tab_w)
            .min(avail_w.max(min_tab_w));
        let tab_h = scale_for_dpi(28, dpi);
        let tab_y = (tab_bar_h - tab_h) / 2;
        let close_sz = scale_for_dpi(18, dpi);
        let close_pad = scale_for_dpi(6, dpi);

        let mut tx = pad;
        for _ in 0..tab_count {
            let clamped_w = tab_w.min((cw - pad - tx).max(scale_for_dpi(54, dpi)));
            let t_rc = UiRect::new(tx, tab_y, clamped_w, tab_h);
            let c_rc = UiRect::new(
                t_rc.right() - close_pad - close_sz,
                t_rc.y + (t_rc.height - close_sz) / 2,
                close_sz,
                close_sz,
            );
            tab_pills.push((t_rc, c_rc));
            tx += clamped_w + tab_gap;
            if tx >= cw - pad {
                break;
            }
        }
    }

    // 2. Flow-wrapped full-pill `configurator-option-chip` tool selector on Parchment `sub-nav`
    let mut tool_pills = Vec::with_capacity(WinEditorTool::all().len());
    let mut x = pad;
    let mut y = tab_bar.bottom() + scale_for_dpi(10, dpi);
    let mut row_end_x = x;

    for &tool in WinEditorTool::all() {
        let bw = scale_for_dpi(tool_segment_width_96(tool) + 4, dpi);
        if x + bw > max_x && x > pad {
            x = pad;
            y += row_step;
        }
        let r = UiRect::new(x, y, bw, chip_h);
        tool_pills.push((tool, r));
        row_end_x = r.right();
        x += bw + chip_gap;
    }

    // 3. Independent style bar: Color + Stroke Width + Line Style + Font Family + Font Size + Callout Style
    // Flow-wrap per pill so narrow windows never clip controls off the right edge.
    let style_gap = scale_for_dpi(6, dpi);
    let color_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.color"), 38, 76), dpi);
    let stroke_w = scale_for_dpi(74, dpi);
    let line_style_w = scale_for_dpi(86, dpi);
    let font_fam_w = scale_for_dpi(152, dpi);
    let font_sz_w = scale_for_dpi(76, dpi);
    let callout_style_w = scale_for_dpi(132, dpi);

    let mut style_x = row_end_x + group_gap;
    let mut style_y = y;
    let mut place_style_pill = |bw: i32| -> UiRect {
        if style_x + bw > max_x && style_x > pad {
            style_x = pad;
            style_y += row_step;
        }
        let r = UiRect::new(style_x, style_y, bw, chip_h);
        style_x += bw + style_gap;
        r
    };
    let color_pill = place_style_pill(color_w);
    let stroke_pill = place_style_pill(stroke_w);
    let line_style_pill = place_style_pill(line_style_w);
    let font_family_pill = place_style_pill(font_fam_w);
    let font_size_pill = place_style_pill(font_sz_w);
    let callout_style_pill = place_style_pill(callout_style_w);

    let needed_top_h = callout_style_pill.bottom() + scale_for_dpi(10, dpi);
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
            ed.geom = ModernEditorGeometry {
                tab_bar,
                tab_pills,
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
