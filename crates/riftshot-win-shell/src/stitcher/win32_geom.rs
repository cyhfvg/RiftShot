//! Responsive card, queue list, dropdown, stepper, and pill geometry for the modern Stitcher window.

use crate::state::wtr;
use crate::ui::{StitcherLayout, UiRect, estimate_pill_width_96, scale_for_dpi};

/// Background preset selector index inside the Stitcher parameters card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum BgPreset {
    White = 0,
    DarkGray = 1,
    Transparent = 2,
    Custom = 3,
}

/// Numeric stepper field identifier (`Gap` vs `Padding`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StepperField {
    Gap,
    Padding,
}

/// Dropdown field identifier inside the Stitcher parameters card.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum DropdownField {
    Direction,
    Alignment,
    Resize,
    Background,
}

/// Interactive hit target inside the modern Stitcher window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StitchHitTarget {
    QueueRow(usize),
    CaptureAdd,
    Import,
    Clear,
    MoveUp,
    MoveDown,
    Remove,
    Dropdown(DropdownField),
    StepperMinus(StepperField),
    StepperValue(StepperField),
    StepperPlus(StepperField),
    BgColorSwatch,
    ToggleOverlap,
    ZoomOut,
    ZoomIn,
    ZoomFit,
    ZoomActual,
    RefreshPreview,
    Copy,
    OpenInEditor,
    Save,
}

/// Computed layout rectangles for every modern card, queue row, dropdown, stepper, zoom bar, and pill in the Stitcher window.
#[derive(Clone, Default)]
pub(super) struct ModernStitchGeometry {
    pub(super) queue_card: UiRect,
    pub(super) queue_hdr_rect: UiRect,
    pub(super) queue_badge_rect: UiRect,
    pub(super) queue_well: UiRect,
    pub(super) row_h: i32,
    pub(super) btn_capture: UiRect,
    pub(super) btn_import: UiRect,
    pub(super) btn_clear: UiRect,
    pub(super) btn_up: UiRect,
    pub(super) btn_down: UiRect,
    pub(super) btn_remove: UiRect,
    pub(super) param_card: UiRect,
    pub(super) param_hdr_rect: UiRect,
    pub(super) lbl_dir: UiRect,
    pub(super) dd_dir: UiRect,
    pub(super) lbl_align: UiRect,
    pub(super) dd_align: UiRect,
    pub(super) lbl_resize: UiRect,
    pub(super) dd_resize: UiRect,
    pub(super) lbl_gap: UiRect,
    pub(super) step_gap: UiRect,
    pub(super) lbl_pad: UiRect,
    pub(super) step_pad: UiRect,
    pub(super) lbl_bg: UiRect,
    pub(super) dd_bg: UiRect,
    pub(super) lbl_overlap: UiRect,
    pub(super) btn_overlap: UiRect,
    pub(super) btn_bg_color: UiRect,
    pub(super) summary_card: UiRect,
    pub(super) preview_card: UiRect,
    pub(super) btn_zoom_out: UiRect,
    pub(super) zoom_readout_rect: UiRect,
    pub(super) btn_zoom_in: UiRect,
    pub(super) btn_zoom_fit: UiRect,
    pub(super) btn_zoom_actual: UiRect,
    pub(super) zoom_hint_rect: UiRect,
    pub(super) btn_refresh: UiRect,
    pub(super) btn_copy: UiRect,
    pub(super) btn_edit: UiRect,
    pub(super) btn_save: UiRect,
}

impl ModernStitchGeometry {
    /// Computes all card and control bounds for client dimensions `(cw, ch)` at `dpi`.
    ///
    /// # Arguments
    /// * `cw` - Client width in pixels.
    /// * `ch` - Client height in pixels.
    /// * `dpi` - Effective monitor DPI (`96` = 100%).
    ///
    /// # Returns
    /// * [`ModernStitchGeometry`] - Complete responsive card & control layout.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let geom = ModernStitchGeometry::compute(1020, 670, 96);
    /// ```
    pub(super) fn compute(cw: i32, ch: i32, dpi: u32) -> Self {
        let base = StitcherLayout::compute(cw, ch, dpi);
        let pad = scale_for_dpi(12, dpi);
        let inner_pad = scale_for_dpi(14, dpi);
        let pill_h = scale_for_dpi(28, dpi);
        let form_row_h = scale_for_dpi(33, dpi);

        // Parameter card anchored at bottom of left sidebar
        let param_h = scale_for_dpi(38, dpi) + form_row_h * 7 + scale_for_dpi(10, dpi);
        let sidebar_x = pad;
        let sidebar_w = (base.sidebar.width - pad).max(scale_for_dpi(220, dpi));
        let param_y = (ch - pad - param_h).max(scale_for_dpi(210, dpi));
        let param_card = UiRect::new(sidebar_x, param_y, sidebar_w, param_h);

        // Queue card fills top of left sidebar above parameter card
        let queue_h = (param_card.y - pad - scale_for_dpi(10, dpi)).max(scale_for_dpi(180, dpi));
        let queue_card = UiRect::new(sidebar_x, pad, sidebar_w, queue_h);

        let badge_w = scale_for_dpi(30, dpi);
        let queue_hdr_rect = UiRect::new(
            queue_card.x + inner_pad,
            queue_card.y + scale_for_dpi(8, dpi),
            (queue_card.width - inner_pad * 2 - badge_w - scale_for_dpi(4, dpi)).max(40),
            scale_for_dpi(22, dpi),
        );
        let queue_badge_rect = UiRect::new(
            queue_card.right() - inner_pad - badge_w,
            queue_card.y + scale_for_dpi(9, dpi),
            badge_w,
            scale_for_dpi(20, dpi),
        );

        let btn_gap = scale_for_dpi(6, dpi);
        let row2_y = queue_card.bottom() - inner_pad - pill_h;
        let row1_y = row2_y - btn_gap - pill_h;
        let well_y = queue_hdr_rect.bottom() + scale_for_dpi(6, dpi);
        let well_h = (row1_y - well_y - scale_for_dpi(8, dpi)).max(scale_for_dpi(44, dpi));
        let queue_well = UiRect::new(
            queue_card.x + inner_pad,
            well_y,
            (queue_card.width - inner_pad * 2).max(60),
            well_h,
        );

        let col3_w = ((queue_well.width - btn_gap * 2) / 3).max(scale_for_dpi(44, dpi));
        let c0 = queue_well.x;
        let c1 = c0 + col3_w + btn_gap;
        let c2 = c1 + col3_w + btn_gap;
        let c2_w = (queue_well.right() - c2).max(col3_w);

        let btn_capture = UiRect::new(c0, row1_y, col3_w, pill_h);
        let btn_import = UiRect::new(c1, row1_y, col3_w, pill_h);
        let btn_clear = UiRect::new(c2, row1_y, c2_w, pill_h);
        let btn_up = UiRect::new(c0, row2_y, col3_w, pill_h);
        let btn_down = UiRect::new(c1, row2_y, col3_w, pill_h);
        let btn_remove = UiRect::new(c2, row2_y, c2_w, pill_h);

        // Parameters card rows
        let param_hdr_rect = UiRect::new(
            param_card.x + inner_pad,
            param_card.y + scale_for_dpi(8, dpi),
            param_card.width - inner_pad * 2,
            scale_for_dpi(22, dpi),
        );
        let lbl_w = scale_for_dpi(90, dpi);
        let ctrl_x = param_card.x + inner_pad + lbl_w + scale_for_dpi(6, dpi);
        let ctrl_w = (param_card.right() - inner_pad - ctrl_x).max(scale_for_dpi(80, dpi));
        let row_y = |i: i32| param_hdr_rect.bottom() + scale_for_dpi(4, dpi) + i * form_row_h;
        let pill_y = |i: i32| row_y(i) + (form_row_h - pill_h) / 2;

        let lbl_dir = UiRect::new(param_card.x + inner_pad, row_y(0), lbl_w, form_row_h);
        let dd_dir = UiRect::new(ctrl_x, pill_y(0), ctrl_w, pill_h);
        let lbl_align = UiRect::new(param_card.x + inner_pad, row_y(1), lbl_w, form_row_h);
        let dd_align = UiRect::new(ctrl_x, pill_y(1), ctrl_w, pill_h);
        let lbl_resize = UiRect::new(param_card.x + inner_pad, row_y(2), lbl_w, form_row_h);
        let dd_resize = UiRect::new(ctrl_x, pill_y(2), ctrl_w, pill_h);
        let lbl_gap = UiRect::new(param_card.x + inner_pad, row_y(3), lbl_w, form_row_h);
        let step_gap = UiRect::new(ctrl_x, pill_y(3), ctrl_w, pill_h);
        let lbl_pad = UiRect::new(param_card.x + inner_pad, row_y(4), lbl_w, form_row_h);
        let step_pad = UiRect::new(ctrl_x, pill_y(4), ctrl_w, pill_h);
        let lbl_bg = UiRect::new(param_card.x + inner_pad, row_y(5), lbl_w, form_row_h);
        let swatch_w = scale_for_dpi(34, dpi);
        let dd_bg_w = (ctrl_w - swatch_w - scale_for_dpi(6, dpi)).max(scale_for_dpi(54, dpi));
        let dd_bg = UiRect::new(ctrl_x, pill_y(5), dd_bg_w, pill_h);
        let lbl_overlap = UiRect::new(param_card.x + inner_pad, row_y(6), lbl_w, form_row_h);
        let btn_overlap = UiRect::new(ctrl_x, pill_y(6), ctrl_w, pill_h);
        let btn_bg_color = UiRect::new(
            dd_bg.right() + scale_for_dpi(6, dpi),
            pill_y(5),
            swatch_w,
            pill_h,
        );

        // Right pane: Summary card, Dark gallery preview card, Zoom controls, and Export pill bar
        let summary_card = base.summary;
        let zoom_h = scale_for_dpi(28, dpi);
        let zoom_gap = scale_for_dpi(8, dpi);
        let preview_h = (base.preview.height - zoom_h - zoom_gap).max(scale_for_dpi(120, dpi));
        let preview_card = UiRect::new(
            base.preview.x,
            base.preview.y,
            base.preview.width,
            preview_h,
        );

        let zy = preview_card.bottom() + zoom_gap;
        let z_gap = scale_for_dpi(6, dpi);
        let z_btn_w = zoom_h; // True circular icon (`button-icon-circular`)
        let z_readout_w = scale_for_dpi(90, dpi);
        let z_fit_w = scale_for_dpi(estimate_pill_width_96(wtr("stitch.zoom.fit"), 22, 48), dpi);
        let z_actual_w = scale_for_dpi(
            estimate_pill_width_96(wtr("stitch.zoom.actual"), 22, 54),
            dpi,
        );
        let btn_zoom_out = UiRect::new(preview_card.x, zy, z_btn_w, zoom_h);
        let zoom_readout_rect = UiRect::new(btn_zoom_out.right() + z_gap, zy, z_readout_w, zoom_h);
        let btn_zoom_in = UiRect::new(zoom_readout_rect.right() + z_gap, zy, z_btn_w, zoom_h);
        let btn_zoom_fit = UiRect::new(btn_zoom_in.right() + z_gap * 2, zy, z_fit_w, zoom_h);
        let btn_zoom_actual = UiRect::new(btn_zoom_fit.right() + z_gap, zy, z_actual_w, zoom_h);
        let hint_x = btn_zoom_actual.right() + scale_for_dpi(10, dpi);
        let zoom_hint_rect =
            UiRect::new(hint_x, zy, (preview_card.right() - hint_x).max(0), zoom_h);

        let exp_h = scale_for_dpi(32, dpi);
        let exp_y = base.export_bar.y + (base.export_bar.height - exp_h) / 2;
        let exp_gap = scale_for_dpi(8, dpi);

        let save_w = scale_for_dpi(estimate_pill_width_96(wtr("stitch.btn.save"), 28, 86), dpi);
        let edit_w = scale_for_dpi(
            estimate_pill_width_96(wtr("stitch.btn.open_editor"), 26, 116),
            dpi,
        );
        let copy_w = scale_for_dpi(estimate_pill_width_96(wtr("stitch.btn.copy"), 26, 76), dpi);
        let ref_w = scale_for_dpi(
            estimate_pill_width_96(wtr("stitch.btn.refresh"), 26, 118),
            dpi,
        );

        let btn_save = UiRect::new(base.export_bar.right() - save_w, exp_y, save_w, exp_h);
        let btn_edit = UiRect::new(btn_save.x - exp_gap - edit_w, exp_y, edit_w, exp_h);
        let btn_copy = UiRect::new(btn_edit.x - exp_gap - copy_w, exp_y, copy_w, exp_h);
        let btn_refresh = UiRect::new(btn_copy.x - exp_gap - ref_w, exp_y, ref_w, exp_h);

        Self {
            queue_card,
            queue_hdr_rect,
            queue_badge_rect,
            queue_well,
            row_h: scale_for_dpi(28, dpi).max(20),
            btn_capture,
            btn_import,
            btn_clear,
            btn_up,
            btn_down,
            btn_remove,
            param_card,
            param_hdr_rect,
            lbl_dir,
            dd_dir,
            lbl_align,
            dd_align,
            lbl_resize,
            dd_resize,
            lbl_gap,
            step_gap,
            lbl_pad,
            step_pad,
            lbl_bg,
            dd_bg,
            btn_bg_color,
            lbl_overlap,
            btn_overlap,
            summary_card,
            preview_card,
            btn_zoom_out,
            zoom_readout_rect,
            btn_zoom_in,
            btn_zoom_fit,
            btn_zoom_actual,
            zoom_hint_rect,
            btn_refresh,
            btn_copy,
            btn_edit,
            btn_save,
        }
    }

    /// Hit-tests `(mx, my)` against all interactive elements in the Stitcher window.
    ///
    /// # Arguments
    /// * `mx` - Pointer X in client coordinates.
    /// * `my` - Pointer Y in client coordinates.
    /// * `queue_len` - Number of items currently in the stitch queue.
    /// * `scroll_y` - Vertical scroll offset inside `queue_well`.
    /// * `overlap_available` - When `false`, the overlap button is not a hit target.
    ///
    /// # Returns
    /// * `Option<StitchHitTarget>` - Hovered row, button, dropdown, or stepper zone, if any.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let hit = geom.hit_test(mx, my, qlen, scroll_y, true);
    /// ```
    pub(super) fn hit_test(
        &self,
        mx: i32,
        my: i32,
        queue_len: usize,
        scroll_y: i32,
        overlap_available: bool,
    ) -> Option<StitchHitTarget> {
        if self.queue_well.contains(mx, my) {
            let rel_y = my - self.queue_well.y + scroll_y;
            if rel_y >= 0 && self.row_h > 0 {
                let idx = (rel_y / self.row_h) as usize;
                if idx < queue_len {
                    return Some(StitchHitTarget::QueueRow(idx));
                }
            }
            return None;
        }
        let buttons = [
            (self.btn_capture, StitchHitTarget::CaptureAdd),
            (self.btn_import, StitchHitTarget::Import),
            (self.btn_clear, StitchHitTarget::Clear),
            (self.btn_up, StitchHitTarget::MoveUp),
            (self.btn_down, StitchHitTarget::MoveDown),
            (self.btn_remove, StitchHitTarget::Remove),
            (
                self.dd_dir,
                StitchHitTarget::Dropdown(DropdownField::Direction),
            ),
            (
                self.dd_align,
                StitchHitTarget::Dropdown(DropdownField::Alignment),
            ),
            (
                self.dd_resize,
                StitchHitTarget::Dropdown(DropdownField::Resize),
            ),
            (
                self.dd_bg,
                StitchHitTarget::Dropdown(DropdownField::Background),
            ),
            (self.btn_bg_color, StitchHitTarget::BgColorSwatch),
            (self.btn_overlap, StitchHitTarget::ToggleOverlap),
            (self.btn_zoom_out, StitchHitTarget::ZoomOut),
            (self.btn_zoom_in, StitchHitTarget::ZoomIn),
            (self.btn_zoom_fit, StitchHitTarget::ZoomFit),
            (self.btn_zoom_actual, StitchHitTarget::ZoomActual),
            (self.btn_refresh, StitchHitTarget::RefreshPreview),
            (self.btn_copy, StitchHitTarget::Copy),
            (self.btn_edit, StitchHitTarget::OpenInEditor),
            (self.btn_save, StitchHitTarget::Save),
        ];
        for (rc, tgt) in buttons {
            if tgt == StitchHitTarget::ToggleOverlap && !overlap_available {
                continue;
            }
            if rc.contains(mx, my) {
                return Some(tgt);
            }
        }
        for (rc, field) in [
            (self.step_gap, StepperField::Gap),
            (self.step_pad, StepperField::Padding),
        ] {
            if rc.contains(mx, my) {
                let btn_w = rc.height.clamp(24, (rc.width / 3).max(24));
                if mx < rc.x + btn_w {
                    return Some(StitchHitTarget::StepperMinus(field));
                }
                if mx >= rc.right() - btn_w {
                    return Some(StitchHitTarget::StepperPlus(field));
                }
                return Some(StitchHitTarget::StepperValue(field));
            }
        }
        None
    }
}
