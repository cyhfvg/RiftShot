//! Flicker-free `OffscreenDib` + `AaSurface` renderer for the modern Editor tab strip, top toolbar, and bottom bar.

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Graphics::Gdi::HDC;

use super::WinEditorTool;
use super::tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES};
use super::win32::{EditorDropdown, EditorWindowState};
use super::win32_geom::{EditorHitTarget, STROKE_LABELS, stitch_tabs_button_label};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ModernPalette, PillVisualStyle};
use crate::state::wtr;
use crate::ui::gdi::draw_centered_label;
use crate::ui::{UiRect, scale_for_dpi};

/// Renders the panel tab strip, top segmented toolbar with font controls, and bottom action bar onto `hdc`.
///
/// # Arguments
/// * `hdc` - Active paint DC for the top-level Editor window.
/// * `ed` - Immutable snapshot of [`EditorWindowState`].
/// * `cw` - Client width in pixels.
/// * `ch` - Client height in pixels.
///
/// # Returns
/// * `()` - Blits sub-pixel anti-aliased tab strip, top toolbar, and bottom bar onto `hdc`.
///
/// # Safety
/// * `hdc` and `ed`'s `HFONT` handles must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_modern_editor_bars(hdc, ed, cw, ch) };
/// ```
pub(super) unsafe fn paint_modern_editor_bars(hdc: HDC, ed: &EditorWindowState, cw: i32, ch: i32) {
    // SAFETY: Allocating offscreen 32bpp DIB for crisp sub-pixel anti-aliased rendering.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    let dpi = ed.dpi;
    let g = &ed.geom;
    let active_tool = ed.workspace.tool();
    let active_color = ed.workspace.color();
    let active_tab_idx = ed.workspace.active_index();
    let can_stitch_tabs = ed.workspace.can_stitch_tabs();
    let track_r = scale_for_dpi(8, dpi) as f32;
    let seg_r = scale_for_dpi(6, dpi) as f32;
    let pill_r = scale_for_dpi(7, dpi) as f32;
    let chev_w = scale_for_dpi(20, dpi);

    let mut tool_fgs: Vec<(WinEditorTool, UiRect, RgbaColor)> =
        Vec::with_capacity(g.tool_pills.len());
    let mut tab_draw_info: Vec<(UiRect, UiRect, String, bool, bool)> =
        Vec::with_capacity(g.tab_pills.len());
    let color_txt_rc;
    let stroke_txt_rc;
    let font_fam_txt_rc;
    let font_sz_txt_rc;
    let undo_fg;
    let redo_fg;
    let delete_fg;
    let front_fg;
    let back_fg;
    let copy_fg;
    let stitch_fg;
    let stitch_tabs_fg;
    let save_fg;

    {
        let mut surf = dib.surface();
        surf.clear(ModernPalette::BAR_BG);

        // 1. Panel Tab Strip background + bottom divider
        surf.fill_rect(g.tab_bar, ModernPalette::SEGMENT_TRACK);
        surf.fill_rect(
            UiRect::new(0, (g.tab_bar.bottom() - 1).max(0), g.tab_bar.width, 1),
            ModernPalette::DIVIDER,
        );

        for (idx, &(tab_rc, close_rc)) in g.tab_pills.iter().enumerate() {
            let is_active = idx == active_tab_idx;
            let is_hov = ed.hovered == Some(EditorHitTarget::Tab(idx));
            let is_close_hov = ed.hovered == Some(EditorHitTarget::TabClose(idx));
            let is_close_prs = ed.pressed == Some(EditorHitTarget::TabClose(idx));

            let (bg, border) = if is_active {
                (ModernPalette::CARD_BG, Some((ModernPalette::ACCENT, 1.25)))
            } else if is_hov {
                (
                    ModernPalette::PILL_HOVER_BG,
                    Some((ModernPalette::PILL_HOVER_BORDER, 1.0)),
                )
            } else {
                (
                    ModernPalette::BAR_BG,
                    Some((ModernPalette::CARD_BORDER, 1.0)),
                )
            };
            surf.draw_rounded_rect(tab_rc, seg_r, bg, border);
            if is_active {
                let ind_h = scale_for_dpi(2, dpi).max(2);
                surf.fill_rect(
                    UiRect::new(
                        tab_rc.x + scale_for_dpi(8, dpi),
                        tab_rc.bottom() - ind_h - 1,
                        (tab_rc.width - scale_for_dpi(16, dpi)).max(4),
                        ind_h,
                    ),
                    ModernPalette::ACCENT,
                );
            }
            if is_close_hov || is_close_prs {
                let cbg = if is_close_prs {
                    ModernPalette::DANGER_PRESS_BG
                } else {
                    ModernPalette::DANGER_HOVER_BG
                };
                surf.draw_rounded_rect(close_rc, close_rc.height as f32 * 0.5, cbg, None);
            }

            let title = ed
                .workspace
                .tabs()
                .get(idx)
                .map_or_else(String::new, |t| t.title.clone());
            tab_draw_info.push((
                tab_rc,
                close_rc,
                title,
                is_active,
                is_close_hov || is_close_prs,
            ));
        }

        // Top & bottom 1px hairline dividers
        surf.fill_rect(
            UiRect::new(0, (g.top_bar.bottom() - 1).max(0), g.top_bar.width, 1),
            ModernPalette::DIVIDER,
        );
        surf.fill_rect(
            UiRect::new(0, g.bottom_bar.y, g.bottom_bar.width, 1),
            ModernPalette::DIVIDER,
        );

        // 2. Recessed macOS segmented capsule track(s) & individual tool segments
        for &trk in &g.segment_tracks {
            surf.draw_rounded_rect(
                trk,
                track_r,
                ModernPalette::SEGMENT_TRACK,
                Some((ModernPalette::SEGMENT_BORDER, 1.0)),
            );
        }
        for &(tool, rc) in &g.tool_pills {
            let target = EditorHitTarget::Tool(tool);
            let fg = surf.draw_pill(
                rc,
                seg_r,
                PillVisualStyle::Segment {
                    selected: tool == active_tool,
                },
                ed.hovered == Some(target),
                ed.pressed == Some(target),
            );
            tool_fgs.push((tool, rc, fg));
        }

        // 3. Independent style controls: Color + Stroke + Font Family + Font Size
        color_txt_rc = surf.draw_color_pill(
            g.color_pill,
            pill_r,
            active_color,
            true,
            ed.hovered == Some(EditorHitTarget::ColorPicker),
            ed.pressed == Some(EditorHitTarget::ColorPicker),
        );
        stroke_txt_rc = surf.draw_dropdown_pill(
            g.stroke_pill,
            pill_r,
            ed.hovered == Some(EditorHitTarget::StrokeDropdown),
            ed.active_dropdown == Some(EditorDropdown::Stroke),
            chev_w,
        );
        font_fam_txt_rc = surf.draw_dropdown_pill(
            g.font_family_pill,
            pill_r,
            ed.hovered == Some(EditorHitTarget::FontFamilyDropdown),
            ed.active_dropdown == Some(EditorDropdown::FontFamily),
            chev_w,
        );
        font_sz_txt_rc = surf.draw_dropdown_pill(
            g.font_size_pill,
            pill_r,
            ed.hovered == Some(EditorHitTarget::FontSizeDropdown),
            ed.active_dropdown == Some(EditorDropdown::FontSize),
            chev_w,
        );

        // 4. Bottom action pills (Stitch Tabs disabled when < 2 tabs)
        let mut mk = |rc: UiRect, tgt: EditorHitTarget, style: PillVisualStyle| -> RgbaColor {
            surf.draw_pill(
                rc,
                pill_r,
                style,
                ed.hovered == Some(tgt),
                ed.pressed == Some(tgt),
            )
        };
        undo_fg = mk(
            g.undo_pill,
            EditorHitTarget::Undo,
            PillVisualStyle::Secondary,
        );
        redo_fg = mk(
            g.redo_pill,
            EditorHitTarget::Redo,
            PillVisualStyle::Secondary,
        );
        delete_fg = mk(
            g.delete_pill,
            EditorHitTarget::Delete,
            PillVisualStyle::Destructive,
        );
        front_fg = mk(
            g.front_pill,
            EditorHitTarget::Front,
            PillVisualStyle::Secondary,
        );
        back_fg = mk(
            g.back_pill,
            EditorHitTarget::Back,
            PillVisualStyle::Secondary,
        );
        copy_fg = mk(
            g.copy_pill,
            EditorHitTarget::Copy,
            PillVisualStyle::Secondary,
        );
        stitch_fg = mk(
            g.stitch_pill,
            EditorHitTarget::SendToStitch,
            PillVisualStyle::Secondary,
        );
        stitch_tabs_fg = mk(
            g.stitch_tabs_pill,
            EditorHitTarget::StitchAllTabs,
            if can_stitch_tabs {
                PillVisualStyle::Secondary
            } else {
                PillVisualStyle::Disabled
            },
        );
        save_fg = mk(g.save_pill, EditorHitTarget::Save, PillVisualStyle::Primary);
    }

    let dc = dib.hdc();
    let stroke_lbl = STROKE_LABELS[ed.stroke_idx.min(STROKE_LABELS.len() - 1)];
    let font_fam_lbl = if ed.font_family_idx == 0 {
        wtr("editor.font_default")
    } else {
        WINDOWS_FONT_FAMILIES[(ed.font_family_idx - 1).min(WINDOWS_FONT_FAMILIES.len() - 1)]
    };
    let font_sz_lbl = format!(
        "{}px",
        FONT_SIZE_PRESETS[ed.font_size_idx.min(FONT_SIZE_PRESETS.len() - 1)].round() as u32
    );
    let stitch_tabs_lbl = stitch_tabs_button_label(ed.workspace.tabs().len());

    // SAFETY: Rendering ClearType labels onto `dc` and blitting completed frame to `hdc`.
    unsafe {
        for (tab_rc, close_rc, title, is_active, close_hot) in tab_draw_info {
            let lbl_rc = UiRect::new(
                tab_rc.x + scale_for_dpi(8, dpi),
                tab_rc.y,
                (close_rc.x - tab_rc.x - scale_for_dpi(10, dpi)).max(12),
                tab_rc.height,
            );
            draw_left_label(
                dc,
                lbl_rc,
                &title,
                if is_active {
                    ed.ui_font
                } else {
                    ed.status_font
                },
                if is_active {
                    ModernPalette::TEXT_PRIMARY
                } else {
                    ModernPalette::TEXT_SECONDARY
                },
            );
            draw_centered_label(
                dc,
                close_rc,
                "×",
                ed.ui_font,
                if close_hot {
                    ModernPalette::DANGER_TEXT
                } else {
                    ModernPalette::TEXT_MUTED
                },
            );
        }

        for (tool, rc, fg) in tool_fgs {
            draw_centered_label(dc, rc, tool.localized_label(), ed.ui_font, fg);
        }
        draw_left_label(
            dc,
            color_txt_rc,
            wtr("editor.color"),
            ed.ui_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            stroke_txt_rc,
            stroke_lbl,
            ed.ui_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            font_fam_txt_rc,
            font_fam_lbl,
            ed.status_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            font_sz_txt_rc,
            &font_sz_lbl,
            ed.ui_font,
            ModernPalette::TEXT_PRIMARY,
        );

        draw_centered_label(dc, g.undo_pill, wtr("editor.undo"), ed.ui_font, undo_fg);
        draw_centered_label(dc, g.redo_pill, wtr("editor.redo"), ed.ui_font, redo_fg);
        draw_centered_label(
            dc,
            g.delete_pill,
            wtr("editor.delete"),
            ed.ui_font,
            delete_fg,
        );
        draw_centered_label(dc, g.front_pill, wtr("editor.front"), ed.ui_font, front_fg);
        draw_centered_label(dc, g.back_pill, wtr("editor.back"), ed.ui_font, back_fg);

        draw_left_label(
            dc,
            g.status_rect,
            &ed.status_text,
            ed.status_font,
            ModernPalette::TEXT_SECONDARY,
        );

        draw_centered_label(dc, g.copy_pill, wtr("editor.copy"), ed.ui_font, copy_fg);
        draw_centered_label(
            dc,
            g.stitch_pill,
            wtr("editor.send_to_stitch"),
            ed.ui_font,
            stitch_fg,
        );
        draw_centered_label(
            dc,
            g.stitch_tabs_pill,
            &stitch_tabs_lbl,
            ed.ui_font,
            stitch_tabs_fg,
        );
        draw_centered_label(dc, g.save_pill, wtr("editor.save"), ed.ui_font, save_fg);

        dib.present(hdc);
    }
}
