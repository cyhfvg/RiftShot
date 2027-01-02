//! Flicker-free `OffscreenDib` + `AaSurface` renderer for the `DESIGN.md` Windows Stitcher cards and gallery preview.

use std::mem::size_of;
use std::ptr;

use riftshot_core::stitch::{ResizeStrategy, StitchAlignment, StitchDirection};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, DIB_RGB_COLORS,
    GdiAlphaBlend, HALFTONE, IntersectClipRect, RestoreDC, SRCCOPY, SaveDC, SetBrushOrgEx,
    SetStretchBltMode, StretchDIBits,
};

use super::win32::StitcherRuntime;
use super::win32_geom::{BgPreset, DropdownField, StepperField, StitchHitTarget};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::state::{wtr, wtr_args};
use crate::ui::gdi::{draw_centered_label, draw_checkerboard};
use crate::ui::{UiRect, scale_for_dpi};

/// Renders the entire `DESIGN.md` Stitcher interface onto `hdc` via a single flicker-free `OffscreenDib`.
///
/// Uses Parchment (`#f5f5f7`) outer canvas, flat zero-shadow `18px` `store-utility-card` left panels,
/// a `#272729` dark gallery preview pedestal with THE single signature product drop-shadow under the
/// stitched render, translucent circular `−`/`+` zoom buttons, and `PearlCapsule`/`SecondaryPill`/`Primary` exports.
///
/// # Arguments
/// * `hdc` - Active paint DC from `BeginPaint`.
/// * `rt` - Immutable snapshot of [`StitcherRuntime`].
/// * `cw` - Client width in pixels.
/// * `ch` - Client height in pixels.
///
/// # Returns
/// * `()` - Draws `DESIGN.md` utility cards, queue rows, configurator chips, gallery preview, and labels.
///
/// # Safety
/// * `hdc` and `rt`'s `HFONT` handles must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_modern_stitcher(hdc, &rt, cw, ch) };
/// ```
pub(super) unsafe fn paint_modern_stitcher(
    hdc: windows_sys::Win32::Graphics::Gdi::HDC,
    rt: &StitcherRuntime,
    cw: i32,
    ch: i32,
) {
    // SAFETY: Allocating 32bpp top-down DIB backbuffer.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    let dpi = rt.dpi;
    let g = &rt.geom;
    let card_r = scale_for_dpi(DesignRadius::LG, dpi) as f32;
    let well_r = scale_for_dpi(DesignRadius::MD, dpi) as f32;
    let chev = scale_for_dpi(22, dpi);
    let entries = rt.ctrl.entries_summary();
    let qlen = entries.len();

    let cap_fg;
    let imp_fg;
    let clr_fg;
    let up_fg;
    let dn_fg;
    let rm_fg;
    let dd_dir_txt;
    let dd_align_txt;
    let dd_resize_txt;
    let dd_bg_txt;
    let gap_val_rc;
    let pad_val_rc;
    let z_out_fg;
    let z_in_fg;
    let z_fit_fg;
    let z_actual_fg;
    let ref_fg;
    let cpy_fg;
    let edt_fg;
    let sav_fg;
    let ov_fg;
    let has_preview = rt.preview_bgra.is_some();
    let is_actual =
        has_preview && !rt.preview_zoom.is_fit && (rt.preview_zoom.manual_scale - 1.0).abs() < 0.01;
    let preview_pad = scale_for_dpi(16, dpi);
    let mut visible_rows: Vec<(usize, UiRect, String, bool)> = Vec::new();

    {
        let mut surf = dib.surface();
        surf.clear(DesignTokens::CANVAS_PARCHMENT);

        // 1. Flat zero-shadow `18px` `store-utility-card` left panels
        surf.draw_utility_card(g.queue_card, card_r);
        surf.draw_utility_card(g.param_card, card_r);

        // Queue count full-pill badge
        surf.draw_rounded_rect(
            g.queue_badge_rect,
            DesignRadius::pill_radius(g.queue_badge_rect.height),
            DesignTokens::CANVAS_PARCHMENT,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );

        // Queue rounded inner well (`#fafafc` Pearl + `1px #e0e0e0`)
        surf.draw_rounded_rect(
            g.queue_well,
            well_r,
            DesignTokens::SURFACE_PEARL,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );

        for (idx, line) in entries.into_iter().enumerate() {
            let ry = g.queue_well.y + (idx as i32) * g.row_h - rt.queue_scroll_y;
            let row_rc = UiRect::new(
                g.queue_well.x + 2,
                ry,
                (g.queue_well.width - 4).max(10),
                g.row_h,
            );
            if row_rc.bottom() <= g.queue_well.y + 2 || row_rc.y >= g.queue_well.bottom() - 2 {
                continue;
            }
            let clipped_top = row_rc.y.max(g.queue_well.y + 2);
            let clipped_bot = row_rc.bottom().min(g.queue_well.bottom() - 2);
            let draw_rc = UiRect::new(
                row_rc.x,
                clipped_top,
                row_rc.width,
                clipped_bot - clipped_top,
            );

            let is_sel = rt.selected_idx == Some(idx);
            let is_hov = rt.hovered == Some(StitchHitTarget::QueueRow(idx));
            if is_sel {
                surf.fill_rect(draw_rc, DesignTokens::CANVAS);
                surf.fill_rect(
                    UiRect::new(
                        draw_rc.x + 2,
                        draw_rc.y + 4,
                        scale_for_dpi(3, dpi).max(2),
                        (draw_rc.height - 8).max(2),
                    ),
                    DesignTokens::PRIMARY,
                );
            } else if is_hov {
                surf.fill_rect(draw_rc, DesignTokens::CANVAS_PARCHMENT);
            } else if idx > 0 && row_rc.y > g.queue_well.y + 2 {
                surf.fill_rect(
                    UiRect::new(
                        draw_rc.x + scale_for_dpi(8, dpi),
                        row_rc.y,
                        (draw_rc.width - scale_for_dpi(16, dpi)).max(4),
                        1,
                    ),
                    DesignTokens::DIVIDER_SOFT,
                );
            }

            if row_rc.y >= g.queue_well.y - 4 && row_rc.bottom() <= g.queue_well.bottom() + 4 {
                visible_rows.push((idx, row_rc, line, is_sel));
            }
        }

        // Drag-and-drop insertion indicator line (`#0066cc`)
        if let (Some(from), Some(to)) = (rt.dragging_row, rt.drag_drop_idx)
            && from != to
        {
            let line_y = if to > from {
                g.queue_well.y + ((to as i32 + 1) * g.row_h) - rt.queue_scroll_y
            } else {
                g.queue_well.y + ((to as i32) * g.row_h) - rt.queue_scroll_y
            }
            .clamp(g.queue_well.y + 2, g.queue_well.bottom() - 3);
            surf.fill_rect(
                UiRect::new(
                    g.queue_well.x + scale_for_dpi(6, dpi),
                    line_y,
                    (g.queue_well.width - scale_for_dpi(12, dpi)).max(8),
                    scale_for_dpi(2, dpi).max(2),
                ),
                DesignTokens::PRIMARY,
            );
        }

        // Subtle scrollbar thumb when queue overflows well
        let total_h = (qlen as i32) * g.row_h;
        if total_h > g.queue_well.height && g.queue_well.height > 16 {
            let track_h = g.queue_well.height - 8;
            let thumb_h = ((g.queue_well.height as i64 * track_h as i64) / total_h as i64)
                .clamp(16, track_h as i64) as i32;
            let max_scroll = (total_h - g.queue_well.height).max(1);
            let thumb_y = g.queue_well.y
                + 4
                + ((rt.queue_scroll_y as i64 * (track_h - thumb_h) as i64) / max_scroll as i64)
                    as i32;
            let sb_w = scale_for_dpi(4, dpi).max(3);
            surf.draw_rounded_rect(
                UiRect::new(g.queue_well.right() - sb_w - 3, thumb_y, sb_w, thumb_h),
                sb_w as f32 * 0.5,
                DesignTokens::SURFACE_CHIP_TRANSLUCENT_ALPHA,
                None,
            );
        }

        // Queue action buttons (`Primary` Capture+, `PearlCapsule` utilities — zero red)
        let draw_btn = |s: &mut crate::modern_ui::AaSurface<'_>,
                        rc: UiRect,
                        tgt: StitchHitTarget,
                        st: ButtonVisualStyle| {
            s.draw_button(rc, dpi, st, rt.pressed == Some(tgt))
        };
        cap_fg = draw_btn(
            &mut surf,
            g.btn_capture,
            StitchHitTarget::CaptureAdd,
            ButtonVisualStyle::Primary,
        );
        imp_fg = draw_btn(
            &mut surf,
            g.btn_import,
            StitchHitTarget::Import,
            ButtonVisualStyle::PearlCapsule,
        );
        clr_fg = draw_btn(
            &mut surf,
            g.btn_clear,
            StitchHitTarget::Clear,
            ButtonVisualStyle::PearlCapsule,
        );
        up_fg = draw_btn(
            &mut surf,
            g.btn_up,
            StitchHitTarget::MoveUp,
            ButtonVisualStyle::PearlCapsule,
        );
        dn_fg = draw_btn(
            &mut surf,
            g.btn_down,
            StitchHitTarget::MoveDown,
            ButtonVisualStyle::PearlCapsule,
        );
        rm_fg = draw_btn(
            &mut surf,
            g.btn_remove,
            StitchHitTarget::Remove,
            ButtonVisualStyle::PearlCapsule,
        );

        // Parameter full-pill `configurator-option-chip` dropdowns, steppers, and color swatch
        dd_dir_txt = surf.draw_dropdown_chip(
            g.dd_dir,
            rt.active_dropdown == Some(DropdownField::Direction),
            rt.pressed == Some(StitchHitTarget::Dropdown(DropdownField::Direction)),
            chev,
        );
        dd_align_txt = surf.draw_dropdown_chip(
            g.dd_align,
            rt.active_dropdown == Some(DropdownField::Alignment),
            rt.pressed == Some(StitchHitTarget::Dropdown(DropdownField::Alignment)),
            chev,
        );
        dd_resize_txt = surf.draw_dropdown_chip(
            g.dd_resize,
            rt.active_dropdown == Some(DropdownField::Resize),
            rt.pressed == Some(StitchHitTarget::Dropdown(DropdownField::Resize)),
            chev,
        );

        let (_, g_center, _) = surf.draw_stepper_chip(
            g.step_gap,
            rt.focused_stepper == Some(StepperField::Gap),
            rt.pressed == Some(StitchHitTarget::StepperMinus(StepperField::Gap)),
            rt.pressed == Some(StitchHitTarget::StepperPlus(StepperField::Gap)),
        );
        gap_val_rc = g_center;

        let (_, p_center, _) = surf.draw_stepper_chip(
            g.step_pad,
            rt.focused_stepper == Some(StepperField::Padding),
            rt.pressed == Some(StitchHitTarget::StepperMinus(StepperField::Padding)),
            rt.pressed == Some(StitchHitTarget::StepperPlus(StepperField::Padding)),
        );
        pad_val_rc = p_center;

        dd_bg_txt = surf.draw_dropdown_chip(
            g.dd_bg,
            rt.active_dropdown == Some(DropdownField::Background),
            rt.pressed == Some(StitchHitTarget::Dropdown(DropdownField::Background)),
            chev,
        );
        let swatch_col = if rt.ctrl.config().background.a == 0 {
            rt.custom_bg
        } else {
            rt.ctrl.config().background
        };
        let _ = surf.draw_color_chip(
            g.btn_bg_color,
            dpi,
            swatch_col,
            false,
            rt.pressed == Some(StitchHitTarget::BgColorSwatch),
        );
        ov_fg = draw_btn(
            &mut surf,
            g.btn_overlap,
            StitchHitTarget::ToggleOverlap,
            if rt.ctrl.overlap_trim_available() {
                ButtonVisualStyle::PearlCapsule
            } else {
                ButtonVisualStyle::Disabled
            },
        );

        // 2. Right Summary Card (`store-utility-card` or `#272729` high-contrast error card)
        if rt.summary_is_error {
            surf.draw_rounded_rect(g.summary_card, card_r, DesignTokens::SURFACE_TILE_1, None);
        } else {
            surf.draw_utility_card(g.summary_card, card_r);
        }

        // Right `#272729` Dark Gallery Preview Pedestal (ZERO chrome shadow!)
        surf.draw_rounded_rect(
            g.preview_card,
            card_r,
            DesignTokens::SURFACE_TILE_1,
            Some((DesignTokens::SURFACE_TILE_2, 1.0)),
        );

        // THE ONE signature `DESIGN.md` product drop-shadow strictly beneath the stitched preview image
        if let Some((iw, ih, _)) = rt.preview_bgra.as_ref() {
            let dst = rt
                .preview_zoom
                .compute_draw_rect(g.preview_card, *iw, *ih, preview_pad);
            if dst.width > 0
                && dst.height > 0
                && dst.x >= g.preview_card.x + 2
                && dst.y >= g.preview_card.y + 2
                && dst.right() <= g.preview_card.right() - 2
                && dst.bottom() <= g.preview_card.bottom() - 2
            {
                surf.draw_product_shadow(dst, 0.0, dpi);
            }
        }

        // Zoom controls strip (`CircularIcon` −/+, white full-pill readout, `OptionChip` Fit/100%)
        let circ_style = if has_preview {
            ButtonVisualStyle::CircularIcon
        } else {
            ButtonVisualStyle::Disabled
        };
        z_out_fg = draw_btn(
            &mut surf,
            g.btn_zoom_out,
            StitchHitTarget::ZoomOut,
            circ_style,
        );
        surf.draw_rounded_rect(
            g.zoom_readout_rect,
            DesignRadius::pill_radius(g.zoom_readout_rect.height),
            DesignTokens::CANVAS,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );
        z_in_fg = draw_btn(
            &mut surf,
            g.btn_zoom_in,
            StitchHitTarget::ZoomIn,
            circ_style,
        );
        z_fit_fg = draw_btn(
            &mut surf,
            g.btn_zoom_fit,
            StitchHitTarget::ZoomFit,
            if has_preview {
                ButtonVisualStyle::OptionChip {
                    selected: rt.preview_zoom.is_fit,
                }
            } else {
                ButtonVisualStyle::Disabled
            },
        );
        z_actual_fg = draw_btn(
            &mut surf,
            g.btn_zoom_actual,
            StitchHitTarget::ZoomActual,
            if has_preview {
                ButtonVisualStyle::OptionChip {
                    selected: is_actual,
                }
            } else {
                ButtonVisualStyle::Disabled
            },
        );

        // Export action row (`PearlCapsule`, `SecondaryPill`, `Primary`)
        ref_fg = draw_btn(
            &mut surf,
            g.btn_refresh,
            StitchHitTarget::RefreshPreview,
            ButtonVisualStyle::PearlCapsule,
        );
        cpy_fg = draw_btn(
            &mut surf,
            g.btn_copy,
            StitchHitTarget::Copy,
            ButtonVisualStyle::PearlCapsule,
        );
        edt_fg = draw_btn(
            &mut surf,
            g.btn_edit,
            StitchHitTarget::OpenInEditor,
            ButtonVisualStyle::SecondaryPill,
        );
        sav_fg = draw_btn(
            &mut surf,
            g.btn_save,
            StitchHitTarget::Save,
            ButtonVisualStyle::Primary,
        );
    }

    let dc = dib.hdc();
    let dir_str = match rt.ctrl.config().direction {
        StitchDirection::Vertical => wtr("stitch.dir.vertical"),
        StitchDirection::Horizontal => wtr("stitch.dir.horizontal"),
    };
    let align_str = match rt.ctrl.config().alignment {
        StitchAlignment::Start => wtr("stitch.align.start"),
        StitchAlignment::Center => wtr("stitch.align.center"),
        StitchAlignment::End => wtr("stitch.align.end"),
    };
    let resize_str = match rt.ctrl.config().resize_strategy {
        ResizeStrategy::None => wtr("stitch.resize.none"),
        ResizeStrategy::MatchMax => wtr("stitch.resize.match_max"),
        ResizeStrategy::MatchMin => wtr("stitch.resize.match_min"),
        ResizeStrategy::MatchFirst | ResizeStrategy::FixedCrossAxis(_) => {
            wtr("stitch.resize.match_first")
        }
    };
    let bg_str = match rt.bg_preset {
        BgPreset::White => wtr("stitch.bg.white"),
        BgPreset::DarkGray => wtr("stitch.bg.dark_gray"),
        BgPreset::Transparent => wtr("stitch.bg.transparent"),
        BgPreset::Custom => wtr("stitch.bg.custom"),
    };
    let gap_str = if rt.focused_stepper == Some(StepperField::Gap) {
        format!("{}|", rt.stepper_edit_buf)
    } else {
        rt.ctrl.config().gap.to_string()
    };
    let pad_str = if rt.focused_stepper == Some(StepperField::Padding) {
        format!("{}|", rt.stepper_edit_buf)
    } else {
        rt.ctrl.config().padding.to_string()
    };

    // SAFETY: Drawing localized ClearType labels and HALFTONE stitched preview onto `dc`.
    unsafe {
        draw_left_label(
            dc,
            g.queue_hdr_rect,
            wtr("stitch.queue_title"),
            rt.bold_font,
            DesignTokens::INK,
        );
        draw_centered_label(
            dc,
            g.queue_badge_rect,
            &qlen.to_string(),
            rt.mono_font,
            DesignTokens::INK_MUTED_48,
        );

        for (_idx, row_rc, line, is_sel) in visible_rows {
            let txt_rc = UiRect::new(
                row_rc.x + scale_for_dpi(10, dpi),
                row_rc.y,
                (row_rc.width - scale_for_dpi(18, dpi)).max(10),
                row_rc.height,
            );
            draw_left_label(
                dc,
                txt_rc,
                &line,
                if is_sel { rt.bold_font } else { rt.ui_font },
                DesignTokens::INK,
            );
        }

        draw_centered_label(
            dc,
            g.btn_capture,
            wtr("stitch.btn.capture_add"),
            rt.bold_font,
            cap_fg,
        );
        draw_centered_label(
            dc,
            g.btn_import,
            wtr("stitch.btn.import"),
            rt.ui_font,
            imp_fg,
        );
        draw_centered_label(dc, g.btn_clear, wtr("stitch.btn.clear"), rt.ui_font, clr_fg);
        draw_centered_label(dc, g.btn_up, wtr("stitch.btn.up"), rt.ui_font, up_fg);
        draw_centered_label(dc, g.btn_down, wtr("stitch.btn.down"), rt.ui_font, dn_fg);
        draw_centered_label(
            dc,
            g.btn_remove,
            wtr("stitch.btn.remove"),
            rt.ui_font,
            rm_fg,
        );

        draw_left_label(
            dc,
            g.param_hdr_rect,
            wtr("stitch.param.section"),
            rt.bold_font,
            DesignTokens::INK,
        );
        draw_left_label(
            dc,
            g.lbl_dir,
            wtr("stitch.param.direction"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        draw_left_label(dc, dd_dir_txt, dir_str, rt.ui_font, DesignTokens::INK);
        draw_left_label(
            dc,
            g.lbl_align,
            wtr("stitch.param.alignment"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        draw_left_label(dc, dd_align_txt, align_str, rt.ui_font, DesignTokens::INK);
        draw_left_label(
            dc,
            g.lbl_resize,
            wtr("stitch.param.resize"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        draw_left_label(dc, dd_resize_txt, resize_str, rt.ui_font, DesignTokens::INK);
        draw_left_label(
            dc,
            g.lbl_gap,
            wtr("stitch.param.gap"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        draw_centered_label(dc, gap_val_rc, &gap_str, rt.mono_font, DesignTokens::INK);
        draw_left_label(
            dc,
            g.lbl_pad,
            wtr("stitch.param.padding"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        draw_centered_label(dc, pad_val_rc, &pad_str, rt.mono_font, DesignTokens::INK);
        draw_left_label(
            dc,
            g.lbl_bg,
            wtr("stitch.param.background"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        draw_left_label(dc, dd_bg_txt, bg_str, rt.ui_font, DesignTokens::INK);
        draw_left_label(
            dc,
            g.lbl_overlap,
            wtr("stitch.smart_overlap"),
            rt.ui_font,
            DesignTokens::INK_MUTED_80,
        );
        let overlap_label = if !rt.ctrl.overlap_trim_available() {
            wtr("stitch.param.overlap_off").to_string()
        } else {
            match rt.ctrl.overlap_mode() {
                riftshot_core::stitch_overlap::StitchOverlapMode::Off => {
                    wtr("stitch.param.overlap_off").to_string()
                }
                riftshot_core::stitch_overlap::StitchOverlapMode::Auto => {
                    let rows = rt.ctrl.last_trim_rows();
                    if rows == 0 {
                        wtr("stitch.param.overlap_auto").to_string()
                    } else {
                        wtr_args("stitch.seam_matched_fmt", &[("rows", &rows.to_string())])
                    }
                }
            }
        };
        draw_centered_label(dc, g.btn_overlap, &overlap_label, rt.ui_font, ov_fg);

        let sum_col = if rt.summary_is_error {
            DesignTokens::ON_DARK
        } else {
            DesignTokens::INK
        };
        draw_left_label(
            dc,
            g.summary_card.inset(scale_for_dpi(16, dpi), 0),
            &rt.summary_text,
            rt.bold_font,
            sum_col,
        );

        // Live zoomed thumbnail preview bitmap clipped cleanly inside preview_card
        let zoom_readout = if let Some((iw, ih, ref bgra)) = rt.preview_bgra {
            let dst = rt
                .preview_zoom
                .compute_draw_rect(g.preview_card, iw, ih, preview_pad);
            if dst.width > 0 && dst.height > 0 {
                let clip = g.preview_card.inset(2, 2);
                let saved_dc = SaveDC(dc);
                IntersectClipRect(dc, clip.x, clip.y, clip.right(), clip.bottom());
                let transparent_bg = rt.ctrl.config().background.a < 255;
                if transparent_bg {
                    let cb_rc = UiRect::new(
                        dst.x.max(clip.x),
                        dst.y.max(clip.y),
                        (dst.right().min(clip.right()) - dst.x.max(clip.x)).max(0),
                        (dst.bottom().min(clip.bottom()) - dst.y.max(clip.y)).max(0),
                    );
                    if cb_rc.width > 0 && cb_rc.height > 0 {
                        draw_checkerboard(dc, cb_rc, scale_for_dpi(10, dpi));
                    }
                    if let Some(mut src_dib) = OffscreenDib::create(dc, iw as i32, ih as i32) {
                        premultiply_bgra_into(bgra, src_dib.pixels_mut());
                        let blend = BLENDFUNCTION {
                            BlendOp: AC_SRC_OVER as u8,
                            BlendFlags: 0,
                            SourceConstantAlpha: 255,
                            AlphaFormat: AC_SRC_ALPHA as u8,
                        };
                        GdiAlphaBlend(
                            dc,
                            dst.x,
                            dst.y,
                            dst.width,
                            dst.height,
                            src_dib.hdc(),
                            0,
                            0,
                            iw as i32,
                            ih as i32,
                            blend,
                        );
                    }
                } else {
                    let mut bmi: BITMAPINFO = std::mem::zeroed();
                    bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
                    bmi.bmiHeader.biWidth = iw as i32;
                    bmi.bmiHeader.biHeight = -(ih as i32);
                    bmi.bmiHeader.biPlanes = 1;
                    bmi.bmiHeader.biBitCount = 32;
                    bmi.bmiHeader.biCompression = BI_RGB;

                    SetStretchBltMode(dc, HALFTONE);
                    SetBrushOrgEx(dc, 0, 0, ptr::null_mut());
                    StretchDIBits(
                        dc,
                        dst.x,
                        dst.y,
                        dst.width,
                        dst.height,
                        0,
                        0,
                        iw as i32,
                        ih as i32,
                        bgra.as_ptr().cast(),
                        &bmi,
                        DIB_RGB_COLORS,
                        SRCCOPY,
                    );
                }
                if saved_dc != 0 {
                    RestoreDC(dc, saved_dc);
                }
            }
            let pct = rt
                .preview_zoom
                .zoom_percent(g.preview_card, iw, ih, preview_pad);
            if rt.preview_zoom.is_fit {
                wtr_args("stitch.zoom.fit_pct", &[("pct", &pct.to_string())])
            } else {
                wtr_args("stitch.zoom.pct", &[("pct", &pct.to_string())])
            }
        } else {
            draw_centered_label(
                dc,
                g.preview_card.inset(scale_for_dpi(16, dpi), 0),
                wtr("stitch.preview.empty"),
                rt.ui_font,
                DesignTokens::BODY_MUTED,
            );
            wtr("stitch.zoom.fit").to_string()
        };

        // Zoom strip labels
        draw_centered_label(dc, g.btn_zoom_out, "−", rt.bold_font, z_out_fg);
        draw_centered_label(
            dc,
            g.zoom_readout_rect,
            &zoom_readout,
            rt.mono_font,
            if has_preview {
                DesignTokens::INK
            } else {
                DesignTokens::INK_MUTED_48
            },
        );
        draw_centered_label(dc, g.btn_zoom_in, "+", rt.bold_font, z_in_fg);
        draw_centered_label(
            dc,
            g.btn_zoom_fit,
            wtr("stitch.zoom.fit"),
            if has_preview && rt.preview_zoom.is_fit {
                rt.bold_font
            } else {
                rt.ui_font
            },
            z_fit_fg,
        );
        draw_centered_label(
            dc,
            g.btn_zoom_actual,
            wtr("stitch.zoom.actual"),
            if is_actual { rt.bold_font } else { rt.ui_font },
            z_actual_fg,
        );
        if g.zoom_hint_rect.width >= scale_for_dpi(90, dpi) {
            draw_left_label(
                dc,
                g.zoom_hint_rect,
                wtr("stitch.zoom.hint"),
                rt.ui_font,
                DesignTokens::INK_MUTED_48,
            );
        }

        draw_centered_label(
            dc,
            g.btn_refresh,
            wtr("stitch.btn.refresh"),
            rt.ui_font,
            ref_fg,
        );
        draw_centered_label(dc, g.btn_copy, wtr("stitch.btn.copy"), rt.ui_font, cpy_fg);
        draw_centered_label(
            dc,
            g.btn_edit,
            wtr("stitch.btn.open_editor"),
            rt.ui_font,
            edt_fg,
        );
        draw_centered_label(dc, g.btn_save, wtr("stitch.btn.save"), rt.bold_font, sav_fg);

        dib.present(hdc);
    }
}

/// Converts straight BGRA8 pixels into premultiplied BGRA8 for `GdiAlphaBlend` (`AC_SRC_ALPHA`).
///
/// # Arguments
/// * `src` - Straight BGRA8 source pixel buffer.
/// * `dst` - Destination BGRA8 buffer of matching length.
///
/// # Returns
/// * `()` - Writes premultiplied BGRA8 pixels into `dst`.
///
/// # Errors / Exceptions
/// * None. Stops at the shorter of `src` and `dst`.
///
/// # Examples
/// ```ignore
/// premultiply_bgra_into(&bgra, src_dib.surface().bgra);
/// ```
fn premultiply_bgra_into(src: &[u8], dst: &mut [u8]) {
    for (s, d) in src.chunks_exact(4).zip(dst.chunks_exact_mut(4)) {
        let a = u16::from(s[3]);
        d[0] = ((u16::from(s[0]) * a + 127) / 255) as u8;
        d[1] = ((u16::from(s[1]) * a + 127) / 255) as u8;
        d[2] = ((u16::from(s[2]) * a + 127) / 255) as u8;
        d[3] = s[3];
    }
}
