//! Segmented capsule layout geometry and canvas scrollbar synchronization for the modern Editor window.

use std::mem::size_of;
use std::ptr;

use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::InvalidateRect;
use windows_sys::Win32::UI::Controls::SetScrollInfo;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    GetClientRect, MoveWindow, SB_HORZ, SB_VERT, SCROLLINFO, SIF_ALL,
};

use super::WinEditorTool;
use super::win32::EDITORS;
use crate::state::wtr;
use crate::ui::{CanvasViewport, EditorLayout, UiRect, estimate_pill_width_96, scale_for_dpi};

pub(super) const SIZE_LABELS: [&str; 6] = ["2px", "3px", "5px", "8px", "14px", "22px"];
pub(super) const STROKE_PRESETS: [f32; 6] = [2.0, 3.0, 5.0, 8.0, 14.0, 22.0];
pub(super) const FONT_PRESETS: [f32; 6] = [14.0, 18.0, 22.0, 28.0, 36.0, 48.0];

/// Interactive toolbar & bottom-bar hit targets inside an Editor window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditorHitTarget {
    Tool(WinEditorTool),
    ColorPicker,
    SizeDropdown,
    Undo,
    Redo,
    Delete,
    Front,
    Back,
    Copy,
    SendToStitch,
    Save,
}

/// Computed modern geometry for the Editor window's top segmented bar, center studio canvas, and bottom bar.
#[derive(Clone, Default)]
pub(super) struct ModernEditorGeometry {
    pub(super) top_bar: UiRect,
    pub(super) bottom_bar: UiRect,
    pub(super) segment_tracks: Vec<UiRect>,
    pub(super) tool_pills: Vec<(WinEditorTool, UiRect)>,
    pub(super) color_pill: UiRect,
    pub(super) size_pill: UiRect,
    pub(super) undo_pill: UiRect,
    pub(super) redo_pill: UiRect,
    pub(super) delete_pill: UiRect,
    pub(super) front_pill: UiRect,
    pub(super) back_pill: UiRect,
    pub(super) status_rect: UiRect,
    pub(super) copy_pill: UiRect,
    pub(super) stitch_pill: UiRect,
    pub(super) save_pill: UiRect,
}

impl ModernEditorGeometry {
    /// Hit-tests `(mx, my)` against all interactive pills in the top and bottom bars.
    ///
    /// # Arguments
    /// * `mx` - Pointer X in Editor client coordinates.
    /// * `my` - Pointer Y in Editor client coordinates.
    ///
    /// # Returns
    /// * `Option<EditorHitTarget>` - Hovered segment or action pill, if any.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let hit = geom.hit_test(mx, my);
    /// ```
    pub(super) fn hit_test(&self, mx: i32, my: i32) -> Option<EditorHitTarget> {
        for &(tool, rc) in &self.tool_pills {
            if rc.contains(mx, my) {
                return Some(EditorHitTarget::Tool(tool));
            }
        }
        if self.color_pill.contains(mx, my) {
            return Some(EditorHitTarget::ColorPicker);
        }
        if self.size_pill.contains(mx, my) {
            return Some(EditorHitTarget::SizeDropdown);
        }
        if self.undo_pill.contains(mx, my) {
            return Some(EditorHitTarget::Undo);
        }
        if self.redo_pill.contains(mx, my) {
            return Some(EditorHitTarget::Redo);
        }
        if self.delete_pill.contains(mx, my) {
            return Some(EditorHitTarget::Delete);
        }
        if self.front_pill.contains(mx, my) {
            return Some(EditorHitTarget::Front);
        }
        if self.back_pill.contains(mx, my) {
            return Some(EditorHitTarget::Back);
        }
        if self.copy_pill.contains(mx, my) {
            return Some(EditorHitTarget::Copy);
        }
        if self.stitch_pill.contains(mx, my) {
            return Some(EditorHitTarget::SendToStitch);
        }
        if self.save_pill.contains(mx, my) {
            return Some(EditorHitTarget::Save);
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
        | WinEditorTool::Text
        | WinEditorTool::BlurRect => 44,
    };
    estimate_pill_width_96(tool.localized_label(), 16, floor)
}

/// Recomputes modern segmented capsule & pill rectangles and repositions `canvas_hwnd`.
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
    let Some((canvas_hwnd, dpi)) = EDITORS.with(|slot| {
        slot.borrow()
            .get(&(hwnd as isize))
            .map(|ed| (ed.canvas_hwnd, ed.dpi))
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
    let base_layout = EditorLayout::compute(cw, ch, dpi);

    let pad = scale_for_dpi(10, dpi);
    let seg_gap = scale_for_dpi(2, dpi);
    let group_gap = scale_for_dpi(8, dpi);
    let seg_h = scale_for_dpi(26, dpi);
    let pill_h = scale_for_dpi(28, dpi);
    let row_step = scale_for_dpi(34, dpi);
    let track_pad = scale_for_dpi(3, dpi);
    let max_x = (cw - pad).max(pad + 60);

    // Flow-wrap tool segments and build recessed capsule tracks per row
    let mut tool_pills = Vec::with_capacity(WinEditorTool::all().len());
    let mut segment_tracks = Vec::new();
    let mut x = pad + track_pad;
    let mut y = scale_for_dpi(9, dpi);
    let mut row_start_x = x;
    let mut row_end_x = x;

    for &tool in WinEditorTool::all() {
        let bw = scale_for_dpi(tool_segment_width_96(tool), dpi);
        if x + bw + track_pad > max_x && x > pad + track_pad {
            segment_tracks.push(UiRect::new(
                row_start_x - track_pad,
                y - track_pad,
                (row_end_x - row_start_x) + track_pad * 2,
                seg_h + track_pad * 2,
            ));
            x = pad + track_pad;
            y += row_step;
            row_start_x = x;
        }
        let r = UiRect::new(x, y, bw, seg_h);
        tool_pills.push((tool, r));
        row_end_x = r.right();
        x += bw + seg_gap;
    }
    segment_tracks.push(UiRect::new(
        row_start_x - track_pad,
        y - track_pad,
        (row_end_x - row_start_x) + track_pad * 2,
        seg_h + track_pad * 2,
    ));

    let color_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.color"), 36, 74), dpi);
    let size_w = scale_for_dpi(68, dpi);
    let mut style_x = row_end_x + track_pad + group_gap;
    let mut style_y = y - scale_for_dpi(1, dpi);
    if style_x + color_w + scale_for_dpi(6, dpi) + size_w > max_x {
        style_x = pad;
        style_y = y + row_step - scale_for_dpi(1, dpi);
    }
    let color_pill = UiRect::new(style_x, style_y, color_w, pill_h);
    let size_pill = UiRect::new(
        color_pill.right() + scale_for_dpi(6, dpi),
        style_y,
        size_w,
        pill_h,
    );

    let needed_top_h = (size_pill.bottom() + scale_for_dpi(8, dpi)).max(base_layout.top_bar.height);
    let bottom_h = base_layout.bottom_bar.height;
    let canvas_h = (ch - needed_top_h - bottom_h).max(1);
    let top_bar = UiRect::new(0, 0, cw, needed_top_h);
    let canvas = UiRect::new(0, needed_top_h, cw, canvas_h);
    let bottom_bar = UiRect::new(
        0,
        needed_top_h + canvas_h,
        cw,
        (ch - needed_top_h - canvas_h).max(0),
    );

    // Bottom bar modern pills
    let by = bottom_bar.y + (bottom_bar.height - pill_h) / 2;
    let btn_gap = scale_for_dpi(6, dpi);
    let mut lx = pad;
    let mk_left = |lx_ref: &mut i32, key: &'static str, min_w: i32| -> UiRect {
        let bw = scale_for_dpi(estimate_pill_width_96(wtr(key), 22, min_w), dpi);
        let r = UiRect::new(*lx_ref, by, bw, pill_h);
        *lx_ref += bw + btn_gap;
        r
    };
    let undo_pill = mk_left(&mut lx, "editor.undo", 56);
    let redo_pill = mk_left(&mut lx, "editor.redo", 56);
    let delete_pill = mk_left(&mut lx, "editor.delete", 62);
    let front_pill = mk_left(&mut lx, "editor.front", 56);
    let back_pill = mk_left(&mut lx, "editor.back", 56);

    let save_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.save"), 26, 80), dpi);
    let stitch_w = scale_for_dpi(
        estimate_pill_width_96(wtr("editor.send_to_stitch"), 26, 114),
        dpi,
    );
    let copy_w = scale_for_dpi(estimate_pill_width_96(wtr("editor.copy"), 24, 66), dpi);

    let save_pill = UiRect::new(cw - pad - save_w, by, save_w, pill_h);
    let stitch_pill = UiRect::new(save_pill.x - btn_gap - stitch_w, by, stitch_w, pill_h);
    let copy_pill = UiRect::new(stitch_pill.x - btn_gap - copy_w, by, copy_w, pill_h);

    let status_x = lx + scale_for_dpi(8, dpi);
    let status_w = (copy_pill.x - status_x - scale_for_dpi(8, dpi)).max(16);
    let status_rect = UiRect::new(status_x, by, status_w, pill_h);

    EDITORS.with(|slot| {
        if let Some(ed) = slot.borrow_mut().get_mut(&(hwnd as isize)) {
            ed.geom = ModernEditorGeometry {
                top_bar,
                bottom_bar,
                segment_tracks,
                tool_pills,
                color_pill,
                size_pill,
                undo_pill,
                redo_pill,
                delete_pill,
                front_pill,
                back_pill,
                status_rect,
                copy_pill,
                stitch_pill,
                save_pill,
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

/// Recomputes and applies Win32 horizontal and vertical scrollbar ranges for the editor canvas.
///
/// # Arguments
/// * `editor_hwnd` - Top-level Editor window handle.
///
/// # Returns
/// * `()` - Clamps scroll positions and updates `SCROLLINFO` on `canvas_hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// sync_canvas_scrollbars(hwnd);
/// ```
pub(super) fn sync_canvas_scrollbars(editor_hwnd: HWND) {
    let Some((canvas_hwnd, img_w, img_h, cur_sx, cur_sy, dpi)) = EDITORS.with(|slot| {
        slot.borrow().get(&(editor_hwnd as isize)).map(|ed| {
            let (iw, ih) = ed.ctrl.image_dimensions();
            (
                ed.canvas_hwnd,
                iw as i32,
                ih as i32,
                ed.scroll_x,
                ed.scroll_y,
                ed.dpi,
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
    // SAFETY: Querying live canvas client size.
    unsafe { GetClientRect(canvas_hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);
    let pad = scale_for_dpi(20, dpi);
    let vp = CanvasViewport::compute(cw, ch, img_w, img_h, cur_sx, cur_sy, pad);

    EDITORS.with(|slot| {
        if let Some(ed) = slot.borrow_mut().get_mut(&(editor_hwnd as isize)) {
            ed.scroll_x = vp.scroll_x;
            ed.scroll_y = vp.scroll_y;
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
