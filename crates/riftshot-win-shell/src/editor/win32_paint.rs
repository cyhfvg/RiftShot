//! Flicker-free `OffscreenDib` + `AaSurface` renderer for the light Parchment Editor tab strip, `sub-nav`, and bottom bar.

use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Graphics::Gdi::HDC;

use super::WinBeautifyPanel;
use super::WinEditorTool;
use super::tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES};
use super::win32::{EditorDropdown, EditorWindowState};
use super::win32_geom::{
    EditorHitTarget, STROKE_LABELS, rects_intersect, stitch_tabs_button_label,
};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens, scale_rect_centered};
use crate::state::{
    current_copy_quality, current_save_quality, quality_short_label, wtr, wtr_args,
};
use crate::ui::gdi::draw_centered_label;
use crate::ui::{UiRect, estimate_pill_width_96, scale_for_dpi};

/// Renders the `#f5f5f7` Parchment panel tab strip, tool/style `sub-nav` bar, and bottom action bar onto `hdc`.
///
/// # Arguments
/// * `hdc` - Active paint DC for the top-level Editor window.
/// * `ed` - Immutable snapshot of [`EditorWindowState`].
/// * `cw` - Client width in pixels.
/// * `ch` - Client height in pixels.
///
/// # Returns
/// * `()` - Blits sub-pixel anti-aliased bars with zero chrome drop-shadows onto `hdc`.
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
    let chev_w = scale_for_dpi(22, dpi);

    let mut tool_fgs: Vec<(WinEditorTool, UiRect, bool, RgbaColor)> =
        Vec::with_capacity(g.tool_pills.len());
    let mut tab_draw_info: Vec<(UiRect, UiRect, String, bool)> =
        Vec::with_capacity(g.tab_pills.len());
    let color_txt_rc;
    let stroke_txt_rc;
    let line_style_txt_rc;
    let font_fam_txt_rc;
    let font_sz_txt_rc;
    let callout_style_txt_rc;
    let undo_fg;
    let redo_fg;
    let mut delete_fg = DesignTokens::INK;
    let mut front_fg = DesignTokens::INK;
    let mut back_fg = DesignTokens::INK;
    let mut copy_fg = DesignTokens::INK;
    let mut stitch_fg = DesignTokens::INK;
    let mut stitch_tabs_fg = DesignTokens::INK;
    let save_fg;
    let mut beautify_fg = DesignTokens::INK;
    let mut beautify_enable_fg = DesignTokens::INK;
    let mut beautify_shadow_fg = DesignTokens::INK;
    let mut beautify_pad_val_rc = g.beautify_padding_value;
    let mut beautify_rad_val_rc = g.beautify_radius_value;
    let mut beautify_backdrop_txt_rc = g.beautify_backdrop_pill;
    let mut beautify_aspect_txt_rc = g.beautify_aspect_pill;
    let mut more_fg = DesignTokens::INK;

    {
        let mut surf = dib.surface();
        surf.clear(DesignTokens::CANVAS_PARCHMENT);

        // 1. Light `#f5f5f7` Parchment Panel Tab Strip with `1px #e0e0e0` bottom hairline
        surf.fill_rect(g.tab_bar, DesignTokens::CANVAS_PARCHMENT);
        surf.fill_rect(
            UiRect::new(0, (g.tab_bar.bottom() - 1).max(0), g.tab_bar.width, 1),
            DesignTokens::HAIRLINE,
        );

        let bw = scale_for_dpi(1, dpi).max(1) as f32;
        for (idx, &(tab_rc, close_rc)) in g.tab_pills.iter().enumerate() {
            if !rects_intersect(tab_rc, g.tab_bar) && !rects_intersect(close_rc, g.tab_bar) {
                continue;
            }
            let is_active = idx == active_tab_idx;
            let is_tab_prs =
                ed.pressed == Some(EditorHitTarget::Tab(idx)) && ed.dragging_tab.is_none();
            let is_close_prs = ed.pressed == Some(EditorHitTarget::TabClose(idx));
            let draw_tab_rc = if is_tab_prs {
                scale_rect_centered(tab_rc, 0.95)
            } else {
                tab_rc
            };
            let pill_r = DesignRadius::pill_radius(draw_tab_rc.height);
            let (bg, border) = if is_active {
                (DesignTokens::PRIMARY, None)
            } else {
                (DesignTokens::CANVAS, Some((DesignTokens::HAIRLINE, bw)))
            };
            surf.draw_rounded_rect(draw_tab_rc, pill_r, bg, border);

            if is_close_prs {
                let close_prs_bg = if is_active {
                    DesignTokens::SURFACE_CHIP_TRANSLUCENT_ALPHA
                } else {
                    DesignTokens::DIVIDER_SOFT
                };
                let draw_close_rc = scale_rect_centered(close_rc, 0.95);
                surf.draw_rounded_rect(
                    draw_close_rc,
                    DesignRadius::pill_radius(draw_close_rc.height),
                    close_prs_bg,
                    None,
                );
            }

            let title = ed.workspace.tabs().get(idx).map_or_else(String::new, |t| {
                if t.is_dirty() {
                    format!("• {}", t.title)
                } else {
                    t.title.clone()
                }
            });
            tab_draw_info.push((draw_tab_rc, close_rc, title, is_active));
        }

        if let (Some(from), Some(to)) = (ed.dragging_tab, ed.drag_tab_target)
            && from != to
            && let Some(&(tab_rc, _)) = g.tab_pills.get(to)
            && rects_intersect(tab_rc, g.tab_bar)
        {
            let thickness = scale_for_dpi(2, dpi).max(2);
            let line_x = if to > from {
                tab_rc.right() - thickness
            } else {
                tab_rc.x
            };
            surf.fill_rect(
                UiRect::new(line_x, tab_rc.y, thickness, tab_rc.height),
                DesignTokens::PRIMARY,
            );
        }

        // Top `sub-nav` bottom hairline & bottom bar top hairline (`1px #e0e0e0`)
        surf.fill_rect(
            UiRect::new(0, (g.top_bar.bottom() - 1).max(0), g.top_bar.width, 1),
            DesignTokens::HAIRLINE,
        );
        surf.fill_rect(
            UiRect::new(0, g.bottom_bar.y, g.bottom_bar.width, 1),
            DesignTokens::HAIRLINE,
        );

        // 2. Full-pill `configurator-option-chip` tool selector (no recessed track)
        for &(tool, rc) in &g.tool_pills {
            if !rects_intersect(rc, g.tool_row) {
                continue;
            }
            let target = EditorHitTarget::Tool(tool);
            let selected = tool == active_tool;
            let fg = surf.draw_button(
                rc,
                dpi,
                ButtonVisualStyle::OptionChip { selected },
                ed.pressed == Some(target),
            );
            tool_fgs.push((tool, rc, selected, fg));
        }

        // 3. Independent style controls: Color + Stroke + Font Family + Font Size
        color_txt_rc = if rects_intersect(g.color_pill, g.style_row) {
            surf.draw_color_chip(
                g.color_pill,
                dpi,
                active_color,
                true,
                ed.pressed == Some(EditorHitTarget::ColorPicker),
            )
        } else {
            UiRect::default()
        };
        stroke_txt_rc = if rects_intersect(g.stroke_pill, g.style_row) {
            surf.draw_dropdown_chip(
                g.stroke_pill,
                ed.active_dropdown == Some(EditorDropdown::Stroke),
                ed.pressed == Some(EditorHitTarget::StrokeDropdown),
                chev_w,
            )
        } else {
            UiRect::default()
        };
        line_style_txt_rc = if rects_intersect(g.line_style_pill, g.style_row) {
            surf.draw_dropdown_chip(
                g.line_style_pill,
                ed.active_dropdown == Some(EditorDropdown::LineStyle),
                ed.pressed == Some(EditorHitTarget::LineStyleDropdown),
                chev_w,
            )
        } else {
            UiRect::default()
        };
        font_fam_txt_rc = if rects_intersect(g.font_family_pill, g.style_row) {
            surf.draw_dropdown_chip(
                g.font_family_pill,
                ed.active_dropdown == Some(EditorDropdown::FontFamily),
                ed.pressed == Some(EditorHitTarget::FontFamilyDropdown),
                chev_w,
            )
        } else {
            UiRect::default()
        };
        font_sz_txt_rc = if rects_intersect(g.font_size_pill, g.style_row) {
            surf.draw_dropdown_chip(
                g.font_size_pill,
                ed.active_dropdown == Some(EditorDropdown::FontSize),
                ed.pressed == Some(EditorHitTarget::FontSizeDropdown),
                chev_w,
            )
        } else {
            UiRect::default()
        };
        callout_style_txt_rc = if rects_intersect(g.callout_style_pill, g.style_row) {
            surf.draw_dropdown_chip(
                g.callout_style_pill,
                false,
                ed.pressed == Some(EditorHitTarget::CalloutStyle),
                chev_w,
            )
        } else {
            UiRect::default()
        };

        // 4. Bottom action pills (`PearlCapsule` utilities, `SecondaryPill` Stitch Tabs, `Primary` Save)
        let mut mk = |rc: UiRect, tgt: EditorHitTarget, style: ButtonVisualStyle| -> RgbaColor {
            surf.draw_button(rc, dpi, style, ed.pressed == Some(tgt))
        };
        undo_fg = mk(
            g.undo_pill,
            EditorHitTarget::Undo,
            ButtonVisualStyle::PearlCapsule,
        );
        redo_fg = mk(
            g.redo_pill,
            EditorHitTarget::Redo,
            ButtonVisualStyle::PearlCapsule,
        );
        if g.delete_pill.width > 0 {
            delete_fg = mk(
                g.delete_pill,
                EditorHitTarget::Delete,
                ButtonVisualStyle::PearlCapsule,
            );
        }
        if g.front_pill.width > 0 {
            front_fg = mk(
                g.front_pill,
                EditorHitTarget::Front,
                ButtonVisualStyle::PearlCapsule,
            );
        }
        if g.back_pill.width > 0 {
            back_fg = mk(
                g.back_pill,
                EditorHitTarget::Back,
                ButtonVisualStyle::PearlCapsule,
            );
        }
        if g.more_actions_pill.width > 0 {
            more_fg = mk(
                g.more_actions_pill,
                EditorHitTarget::MoreActions,
                ButtonVisualStyle::PearlCapsule,
            );
        }
        if g.copy_pill.width > 0 {
            copy_fg = mk(
                g.copy_pill,
                EditorHitTarget::Copy,
                ButtonVisualStyle::SecondaryPill,
            );
        }
        if g.stitch_pill.width > 0 {
            stitch_fg = mk(
                g.stitch_pill,
                EditorHitTarget::SendToStitch,
                ButtonVisualStyle::PearlCapsule,
            );
        }
        if g.stitch_tabs_pill.width > 0 {
            stitch_tabs_fg = mk(
                g.stitch_tabs_pill,
                EditorHitTarget::StitchAllTabs,
                if can_stitch_tabs {
                    ButtonVisualStyle::SecondaryPill
                } else {
                    ButtonVisualStyle::Disabled
                },
            );
        }
        save_fg = mk(
            g.save_pill,
            EditorHitTarget::Save,
            ButtonVisualStyle::Primary,
        );

        // 5. Beautify toggle chip + compact drawer above the bottom bar
        let beautify_enabled = ed
            .workspace
            .active_beautify_panel()
            .is_some_and(|panel| panel.enabled);
        if g.beautify_pill.width > 0 {
            beautify_fg = mk(
                g.beautify_pill,
                EditorHitTarget::BeautifyToggle,
                if beautify_enabled {
                    ButtonVisualStyle::Primary
                } else {
                    ButtonVisualStyle::PearlCapsule
                },
            );
        }

        if ed.beautify_drawer_open {
            let panel: WinBeautifyPanel = ed
                .workspace
                .active_beautify_panel()
                .copied()
                .unwrap_or_default();
            surf.fill_rect(g.beautify_drawer, DesignTokens::CANVAS_PARCHMENT);
            surf.fill_rect(
                UiRect::new(0, g.beautify_drawer.y, g.beautify_drawer.width, 1),
                DesignTokens::HAIRLINE,
            );
            surf.fill_rect(
                UiRect::new(
                    0,
                    g.beautify_drawer.bottom() - 1,
                    g.beautify_drawer.width,
                    1,
                ),
                DesignTokens::HAIRLINE,
            );
            beautify_enable_fg = surf.draw_button(
                g.beautify_enable,
                dpi,
                if panel.enabled {
                    ButtonVisualStyle::Primary
                } else {
                    ButtonVisualStyle::PearlCapsule
                },
                ed.pressed == Some(EditorHitTarget::BeautifyEnable),
            );
            let (_pad_minus, pad_value, _pad_plus) = surf.draw_stepper_chip(
                g.beautify_padding_stepper,
                false,
                ed.pressed == Some(EditorHitTarget::BeautifyPaddingMinus),
                ed.pressed == Some(EditorHitTarget::BeautifyPaddingPlus),
            );
            beautify_pad_val_rc = pad_value;
            let (_rad_minus, rad_value, _rad_plus) = surf.draw_stepper_chip(
                g.beautify_radius_stepper,
                false,
                ed.pressed == Some(EditorHitTarget::BeautifyRadiusMinus),
                ed.pressed == Some(EditorHitTarget::BeautifyRadiusPlus),
            );
            beautify_rad_val_rc = rad_value;
            beautify_shadow_fg = surf.draw_button(
                g.beautify_shadow,
                dpi,
                ButtonVisualStyle::OptionChip {
                    selected: panel.shadow,
                },
                ed.pressed == Some(EditorHitTarget::BeautifyShadow),
            );
            beautify_backdrop_txt_rc = surf.draw_dropdown_chip(
                g.beautify_backdrop_pill,
                ed.active_dropdown == Some(EditorDropdown::BeautifyBackdrop),
                ed.pressed == Some(EditorHitTarget::BeautifyBackdrop),
                chev_w,
            );
            beautify_aspect_txt_rc = surf.draw_dropdown_chip(
                g.beautify_aspect_pill,
                ed.active_dropdown == Some(EditorDropdown::BeautifyAspect),
                ed.pressed == Some(EditorHitTarget::BeautifyAspect),
                chev_w,
            );
        }
    }

    let dc = dib.hdc();
    let stroke_lbl = STROKE_LABELS[ed.stroke_idx.min(STROKE_LABELS.len() - 1)];
    let line_style_lbl = if ed.line_style_idx == 0 {
        wtr("editor.line_style.solid")
    } else {
        wtr("editor.line_style.dashed")
    };
    let font_fam_lbl = if ed.font_family_idx == 0 {
        wtr("editor.font_default")
    } else {
        WINDOWS_FONT_FAMILIES[(ed.font_family_idx - 1).min(WINDOWS_FONT_FAMILIES.len() - 1)]
    };
    let font_sz_lbl = format!(
        "{}px",
        FONT_SIZE_PRESETS[ed.font_size_idx.min(FONT_SIZE_PRESETS.len() - 1)].round() as u32
    );
    let callout_style_lbl = wtr(match ed.workspace.callout_style() {
        riftshot_core::annotate::TextBoxStyle::TransparentHalo => "editor.callout_style.halo",
        riftshot_core::annotate::TextBoxStyle::SolidPill => "editor.callout_style.pill",
        riftshot_core::annotate::TextBoxStyle::LightCard => "editor.callout_style.card",
    });
    let stitch_tabs_lbl = stitch_tabs_button_label(ed.workspace.tabs().len());

    // SAFETY: Rendering ClearType labels onto `dc` and blitting completed frame to `hdc`.
    unsafe {
        for (tab_rc, close_rc, title, is_active) in tab_draw_info {
            let lbl_rc = UiRect::new(
                tab_rc.x + scale_for_dpi(12, dpi),
                tab_rc.y,
                (close_rc.x - tab_rc.x - scale_for_dpi(14, dpi)).max(12),
                tab_rc.height,
            );
            let (title_fg, close_fg) = if is_active {
                (DesignTokens::ON_PRIMARY, DesignTokens::ON_PRIMARY)
            } else {
                (DesignTokens::INK_MUTED_80, DesignTokens::INK_MUTED_48)
            };
            draw_left_label(
                dc,
                lbl_rc,
                &title,
                if is_active {
                    ed.ui_font
                } else {
                    ed.status_font
                },
                title_fg,
            );
            draw_centered_label(dc, close_rc, "×", ed.status_font, close_fg);
        }

        for (tool, rc, selected, fg) in tool_fgs {
            let f = if selected { ed.ui_font } else { ed.status_font };
            draw_centered_label(dc, rc, tool.localized_label(), f, fg);
        }
        if color_txt_rc.width > 0 {
            draw_left_label(
                dc,
                color_txt_rc,
                wtr("editor.color"),
                ed.status_font,
                DesignTokens::INK,
            );
        }
        if stroke_txt_rc.width > 0 {
            draw_left_label(
                dc,
                stroke_txt_rc,
                stroke_lbl,
                ed.status_font,
                DesignTokens::INK,
            );
        }
        if line_style_txt_rc.width > 0 {
            draw_left_label(
                dc,
                line_style_txt_rc,
                line_style_lbl,
                ed.status_font,
                DesignTokens::INK,
            );
        }
        if font_fam_txt_rc.width > 0 {
            draw_left_label(
                dc,
                font_fam_txt_rc,
                font_fam_lbl,
                ed.status_font,
                DesignTokens::INK,
            );
        }
        if font_sz_txt_rc.width > 0 {
            draw_left_label(
                dc,
                font_sz_txt_rc,
                &font_sz_lbl,
                ed.status_font,
                DesignTokens::INK,
            );
        }
        if callout_style_txt_rc.width > 0 {
            draw_left_label(
                dc,
                callout_style_txt_rc,
                callout_style_lbl,
                ed.status_font,
                DesignTokens::INK,
            );
        }

        draw_centered_label(dc, g.undo_pill, wtr("editor.undo"), ed.status_font, undo_fg);
        draw_centered_label(dc, g.redo_pill, wtr("editor.redo"), ed.status_font, redo_fg);
        if g.delete_pill.width > 0 {
            draw_centered_label(
                dc,
                g.delete_pill,
                wtr("editor.delete"),
                ed.status_font,
                delete_fg,
            );
        }
        if g.front_pill.width > 0 {
            draw_centered_label(
                dc,
                g.front_pill,
                wtr("editor.front"),
                ed.status_font,
                front_fg,
            );
        }
        if g.back_pill.width > 0 {
            draw_centered_label(dc, g.back_pill, wtr("editor.back"), ed.status_font, back_fg);
        }

        let hover_hint = match ed.hovered {
            Some(EditorHitTarget::Copy) => {
                let cur = current_copy_quality();
                Some(wtr_args(
                    "tooltip.copy_quality",
                    &[
                        ("mode", quality_short_label(cur)),
                        ("mod", "Alt"),
                        ("alt", quality_short_label(cur.toggled())),
                    ],
                ))
            }
            Some(EditorHitTarget::Save) => {
                let cur = current_save_quality();
                Some(wtr_args(
                    "tooltip.save_quality",
                    &[
                        ("mode", quality_short_label(cur)),
                        ("mod", "Alt"),
                        ("alt", quality_short_label(cur.toggled())),
                    ],
                ))
            }
            _ => None,
        };
        let status_display = hover_hint.as_deref().unwrap_or(&ed.status_text);
        if g.status_rect.width > 8 {
            draw_left_label(
                dc,
                g.status_rect,
                status_display,
                ed.status_font,
                DesignTokens::INK_MUTED_48,
            );
        }

        if g.more_actions_pill.width > 0 {
            draw_centered_label(dc, g.more_actions_pill, "⋯", ed.status_font, more_fg);
        }
        if g.copy_pill.width > 0 {
            draw_centered_label(dc, g.copy_pill, wtr("editor.copy"), ed.status_font, copy_fg);
        }
        if g.stitch_pill.width > 0 {
            draw_centered_label(
                dc,
                g.stitch_pill,
                wtr("editor.send_to_stitch"),
                ed.status_font,
                stitch_fg,
            );
        }
        if g.stitch_tabs_pill.width > 0 {
            draw_centered_label(
                dc,
                g.stitch_tabs_pill,
                &stitch_tabs_lbl,
                ed.status_font,
                stitch_tabs_fg,
            );
        }
        draw_centered_label(dc, g.save_pill, wtr("editor.save"), ed.ui_font, save_fg);
        if g.beautify_pill.width > 0 {
            draw_centered_label(
                dc,
                g.beautify_pill,
                wtr("editor.beautify"),
                ed.status_font,
                beautify_fg,
            );
        }

        if ed.beautify_drawer_open {
            let panel: WinBeautifyPanel = ed
                .workspace
                .active_beautify_panel()
                .copied()
                .unwrap_or_default();
            let pad_label = format!("{}px", panel.padding);
            let rad_label = format!("{}px", panel.corner_radius);
            draw_centered_label(
                dc,
                g.beautify_enable,
                wtr("editor.beautify.enable"),
                ed.status_font,
                beautify_enable_fg,
            );
            let pad_lbl_w = scale_for_dpi(
                estimate_pill_width_96(wtr("editor.beautify.padding"), 8, 48),
                dpi,
            );
            let rad_lbl_w = scale_for_dpi(
                estimate_pill_width_96(wtr("editor.beautify.radius"), 8, 48),
                dpi,
            );
            let pad_lbl_rc = UiRect::new(
                g.beautify_padding_stepper.x - scale_for_dpi(8, dpi) - pad_lbl_w,
                g.beautify_padding_stepper.y,
                pad_lbl_w,
                g.beautify_padding_stepper.height,
            );
            let rad_lbl_rc = UiRect::new(
                g.beautify_radius_stepper.x - scale_for_dpi(8, dpi) - rad_lbl_w,
                g.beautify_radius_stepper.y,
                rad_lbl_w,
                g.beautify_radius_stepper.height,
            );
            draw_left_label(
                dc,
                pad_lbl_rc,
                wtr("editor.beautify.padding"),
                ed.status_font,
                DesignTokens::INK_MUTED_48,
            );
            draw_left_label(
                dc,
                rad_lbl_rc,
                wtr("editor.beautify.radius"),
                ed.status_font,
                DesignTokens::INK_MUTED_48,
            );
            draw_centered_label(
                dc,
                beautify_pad_val_rc,
                &pad_label,
                ed.status_font,
                DesignTokens::INK,
            );
            draw_centered_label(
                dc,
                beautify_rad_val_rc,
                &rad_label,
                ed.status_font,
                DesignTokens::INK,
            );
            draw_centered_label(
                dc,
                g.beautify_shadow,
                wtr("editor.beautify.shadow"),
                ed.status_font,
                beautify_shadow_fg,
            );
            draw_left_label(
                dc,
                beautify_backdrop_txt_rc,
                panel.backdrop.label(),
                ed.status_font,
                DesignTokens::INK,
            );
            draw_left_label(
                dc,
                beautify_aspect_txt_rc,
                panel.aspect.label(),
                ed.status_font,
                DesignTokens::INK,
            );
        }
        // Simple rectangles avoid a full-client `BitBlt` through the canvas child's clip hole,
        // which leaves the style row partially unpainted until a later zoom or resize.
        dib.present_rect(hdc, g.top_bar);
        dib.present_rect(hdc, g.bottom_bar);
        dib.present_rect(hdc, g.beautify_drawer);
    }
}
