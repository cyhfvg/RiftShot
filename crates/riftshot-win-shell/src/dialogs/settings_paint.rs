//! Flicker-free `OffscreenDib` + `AaSurface` renderer for the `DESIGN.md` Windows Settings & Shortcuts window.

use riftshot_core::codec::OutputQuality;
use riftshot_core::i18n::available_locales;
use riftshot_core::image_buf::RgbaColor;
use riftshot_core::settings::{CAPTURE_DELAY_PRESETS, PlatformKind, ShortcutAction};
use windows_sys::Win32::Graphics::Gdi::HDC;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow;

use super::SETTINGS_SHORTCUT_ROWS;
use super::settings_win::{SettingsHitTarget, SettingsWindowState};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::state::wtr;
use crate::ui::gdi::draw_centered_label;
use crate::ui::{UiRect, scale_for_dpi};

/// Computes card/pill bounds on `s` and renders the `DESIGN.md` Settings & Shortcuts window onto `hdc`.
///
/// Uses an alternating Pure White (`#ffffff`) header band over a Parchment (`#f5f5f7`) body with
/// flat `18px` `store-utility-card` containers, soft `#f0f0f0` row dividers, full-pill
/// `configurator-option-chip` shortcut recorders, and a high-contrast `#272729` validation banner.
///
/// # Arguments
/// * `hdc` - Active paint DC from `BeginPaint`.
/// * `s` - Mutable reference to [`SettingsWindowState`] (updates stored hit-test rectangles).
/// * `cw` - Client width in pixels.
/// * `ch` - Client height in pixels.
///
/// # Returns
/// * `()` - Blits the anti-aliased Settings cards, dropdown, shortcut pills, and labels onto `hdc`.
///
/// # Safety
/// * `hdc` and `s`'s `HFONT` handles must be valid live GDI handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_settings_frame(hdc, s, cw, ch) };
/// ```
pub(super) unsafe fn paint_settings_frame(hdc: HDC, s: &mut SettingsWindowState, cw: i32, ch: i32) {
    let dpi = s.dpi;
    let pad = scale_for_dpi(20, dpi);
    let card_w = (cw - pad * 2).max(160);
    let row_h = scale_for_dpi(34, dpi);
    let pill_w = scale_for_dpi(220, dpi);
    let pill_h = scale_for_dpi(28, dpi);
    let card_r = scale_for_dpi(DesignRadius::LG, dpi) as f32;

    // 1. Alternating Pure White header strip (`#ffffff`) with 1px `#e0e0e0` bottom hairline
    let header_h = scale_for_dpi(66, dpi);
    let header_rc = UiRect::new(0, 0, cw, header_h);
    let title_rc = UiRect::new(pad, scale_for_dpi(12, dpi), card_w, scale_for_dpi(26, dpi));
    let hint_rc = UiRect::new(
        pad,
        title_rc.bottom() + scale_for_dpi(2, dpi),
        card_w,
        scale_for_dpi(18, dpi),
    );

    // 2. General section card (Language + Copy Quality + Save Quality)
    let mut y = header_rc.bottom() + scale_for_dpi(12, dpi);
    let gen_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = gen_hdr_rc.bottom() + scale_for_dpi(6, dpi);
    let gen_row_h = scale_for_dpi(36, dpi);
    let gen_pad_y = scale_for_dpi(4, dpi);
    let gen_card = UiRect::new(pad, y, card_w, gen_row_h * 6 + gen_pad_y * 2);
    let row0_y = gen_card.y + gen_pad_y;
    let row1_y = row0_y + gen_row_h;
    let row2_y = row1_y + gen_row_h;
    let row3_y = row2_y + gen_row_h;
    let row4_y = row3_y + gen_row_h;
    let row5_y = row4_y + gen_row_h;
    let gen_lbl_w = (gen_card.width - pill_w - scale_for_dpi(38, dpi)).max(60);
    let lang_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row0_y,
        gen_lbl_w,
        gen_row_h,
    );
    let copy_q_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row1_y,
        gen_lbl_w,
        gen_row_h,
    );
    let save_q_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row2_y,
        gen_lbl_w,
        gen_row_h,
    );
    let delay_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row3_y,
        gen_lbl_w,
        gen_row_h,
    );
    let right_col_x = gen_card.right() - pill_w - scale_for_dpi(14, dpi);
    let lang_pill_rc = UiRect::new(
        right_col_x,
        row0_y + (gen_row_h - pill_h) / 2,
        pill_w,
        pill_h,
    );
    let seg_gap = scale_for_dpi(6, dpi);
    let seg_w = (pill_w - seg_gap) / 2;
    let copy_comp_rc = UiRect::new(
        right_col_x,
        row1_y + (gen_row_h - pill_h) / 2,
        seg_w,
        pill_h,
    );
    let copy_orig_rc = UiRect::new(
        copy_comp_rc.right() + seg_gap,
        copy_comp_rc.y,
        pill_w - seg_w - seg_gap,
        pill_h,
    );
    let save_comp_rc = UiRect::new(
        right_col_x,
        row2_y + (gen_row_h - pill_h) / 2,
        seg_w,
        pill_h,
    );
    let save_orig_rc = UiRect::new(
        save_comp_rc.right() + seg_gap,
        save_comp_rc.y,
        pill_w - seg_w - seg_gap,
        pill_h,
    );
    s.lang_pill_rect = lang_pill_rc;
    s.copy_compressed_rect = copy_comp_rc;
    s.copy_original_rect = copy_orig_rc;
    s.save_compressed_rect = save_comp_rc;
    s.save_original_rect = save_orig_rc;
    let delay_gap = scale_for_dpi(4, dpi);
    let delay_n = CAPTURE_DELAY_PRESETS.len() as i32;
    let delay_w = (pill_w - delay_gap * (delay_n - 1)) / delay_n.max(1);
    let delay_y = row3_y + (gen_row_h - pill_h) / 2;
    for (idx, _) in CAPTURE_DELAY_PRESETS.iter().enumerate() {
        let i = idx as i32;
        let chip_w = if idx + 1 == CAPTURE_DELAY_PRESETS.len() {
            pill_w - i * (delay_w + delay_gap)
        } else {
            delay_w
        };
        s.delay_chip_rects[idx] = UiRect::new(
            right_col_x + i * (delay_w + delay_gap),
            delay_y,
            chip_w.max(1),
            pill_h,
        );
    }
    let dir_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row4_y,
        gen_lbl_w,
        gen_row_h,
    );
    let template_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row5_y,
        gen_lbl_w,
        gen_row_h,
    );
    let dir_edit_rc = UiRect::new(
        right_col_x,
        row4_y + (gen_row_h - pill_h) / 2,
        pill_w,
        pill_h,
    );
    let template_edit_rc = UiRect::new(
        right_col_x,
        row5_y + (gen_row_h - pill_h) / 2,
        pill_w,
        pill_h,
    );
    let dir_inner = dir_edit_rc.inset(scale_for_dpi(12, dpi), scale_for_dpi(5, dpi));
    let template_inner = template_edit_rc.inset(scale_for_dpi(12, dpi), scale_for_dpi(5, dpi));
    // SAFETY: The edit handles belong to this Settings window and stay live while it is open.
    unsafe {
        if !s.dir_edit.is_null() {
            MoveWindow(
                s.dir_edit,
                dir_inner.x,
                dir_inner.y,
                dir_inner.width,
                dir_inner.height,
                1,
            );
        }
        if !s.template_edit.is_null() {
            MoveWindow(
                s.template_edit,
                template_inner.x,
                template_inner.y,
                template_inner.width,
                template_inner.height,
                1,
            );
        }
    }

    // 3. Global shortcuts card (2 rows)
    y = gen_card.bottom() + scale_for_dpi(14, dpi);
    let glob_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = glob_hdr_rc.bottom() + scale_for_dpi(6, dpi);
    let glob_card = UiRect::new(pad, y, card_w, row_h * 2 + scale_for_dpi(8, dpi));

    // 4. Editor & Overlay shortcuts card (7 rows)
    y = glob_card.bottom() + scale_for_dpi(14, dpi);
    let ed_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = ed_hdr_rc.bottom() + scale_for_dpi(6, dpi);
    let ed_card = UiRect::new(pad, y, card_w, row_h * 7 + scale_for_dpi(8, dpi));

    s.shortcut_rects.clear();
    for (idx, &act) in SETTINGS_SHORTCUT_ROWS.iter().enumerate() {
        let (base_card, local_idx) = if idx < 2 {
            (glob_card, idx as i32)
        } else {
            (ed_card, (idx - 2) as i32)
        };
        let ry = base_card.y + scale_for_dpi(4, dpi) + local_idx * row_h;
        let prc = UiRect::new(
            base_card.right() - pill_w - scale_for_dpi(14, dpi),
            ry + (row_h - pill_h) / 2,
            pill_w,
            pill_h,
        );
        s.shortcut_rects.push((act, prc));
    }

    // 5. Sticky bottom action bar (`#ffffff` with 1px `#e0e0e0` top hairline) + optional dark error banner
    let footer_h = scale_for_dpi(58, dpi);
    let footer_bar_rc = UiRect::new(0, (ch - footer_h).max(ed_card.bottom() + 8), cw, footer_h);
    let btn_h = scale_for_dpi(34, dpi);
    let footer_y = footer_bar_rc.y + (footer_bar_rc.height - btn_h) / 2;
    let reset_w = scale_for_dpi(132, dpi);
    let cancel_w = scale_for_dpi(96, dpi);
    let save_w = scale_for_dpi(134, dpi);
    s.reset_rect = UiRect::new(pad, footer_y, reset_w, btn_h);
    s.save_rect = UiRect::new(cw - pad - save_w, footer_y, save_w, btn_h);
    s.cancel_rect = UiRect::new(
        s.save_rect.x - scale_for_dpi(10, dpi) - cancel_w,
        footer_y,
        cancel_w,
        btn_h,
    );

    let err_banner_h = (footer_bar_rc.y - ed_card.bottom() - scale_for_dpi(14, dpi))
        .clamp(scale_for_dpi(26, dpi), scale_for_dpi(34, dpi));
    let err_banner_rc = UiRect::new(
        pad,
        ed_card.bottom() + scale_for_dpi(8, dpi),
        card_w,
        err_banner_h,
    );

    // SAFETY: Rendering complete frame into offscreen 32bpp DIB.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    let lang_txt_rc;
    let copy_comp_fg;
    let copy_orig_fg;
    let save_comp_fg;
    let save_orig_fg;
    let mut delay_fgs = [DesignTokens::INK; 4];
    let mut pill_fgs: Vec<(ShortcutAction, UiRect, RgbaColor)> =
        Vec::with_capacity(s.shortcut_rects.len());
    let reset_fg;
    let cancel_fg;
    let save_fg;

    {
        let mut surf = dib.surface();
        surf.clear(DesignTokens::CANVAS_PARCHMENT);

        // Alternating Pure White top header & bottom footer bands
        surf.fill_rect(header_rc, DesignTokens::CANVAS);
        surf.fill_rect(
            UiRect::new(0, header_rc.bottom() - 1, cw, 1),
            DesignTokens::HAIRLINE,
        );
        surf.fill_rect(footer_bar_rc, DesignTokens::CANVAS);
        surf.fill_rect(
            UiRect::new(0, footer_bar_rc.y, cw, 1),
            DesignTokens::HAIRLINE,
        );

        // Flat zero-shadow `18px` `store-utility-card` sections
        surf.draw_utility_card(gen_card, card_r);
        surf.draw_utility_card(glob_card, card_r);
        surf.draw_utility_card(ed_card, card_r);

        // Subtle `#f0f0f0` row dividers inside general & shortcut cards
        let div_inset = scale_for_dpi(16, dpi);
        for r in 1..6 {
            surf.fill_rect(
                UiRect::new(
                    gen_card.x + div_inset,
                    gen_card.y + gen_pad_y + r * gen_row_h,
                    card_w - div_inset * 2,
                    1,
                ),
                DesignTokens::DIVIDER_SOFT,
            );
        }
        surf.fill_rect(
            UiRect::new(
                glob_card.x + div_inset,
                glob_card.y + scale_for_dpi(4, dpi) + row_h,
                card_w - div_inset * 2,
                1,
            ),
            DesignTokens::DIVIDER_SOFT,
        );
        for r in 1..7 {
            surf.fill_rect(
                UiRect::new(
                    ed_card.x + div_inset,
                    ed_card.y + scale_for_dpi(4, dpi) + r * row_h,
                    card_w - div_inset * 2,
                    1,
                ),
                DesignTokens::DIVIDER_SOFT,
            );
        }

        // Full-pill Language configurator chip + Copy/Save quality option chips
        lang_txt_rc = surf.draw_dropdown_chip(
            lang_pill_rc,
            s.dropdown_open,
            s.pressed == Some(SettingsHitTarget::LanguageDropdown),
            scale_for_dpi(26, dpi),
        );
        // SAFETY: `GetFocus` queries active focus on this UI thread.
        let focused_hwnd = unsafe { GetFocus() };
        let edit_pill_r = DesignRadius::pill_radius(pill_h);
        let dir_border = if !s.dir_edit.is_null() && focused_hwnd == s.dir_edit {
            (DesignTokens::PRIMARY_FOCUS, 2.0)
        } else {
            (DesignTokens::HAIRLINE, 1.0)
        };
        let tpl_border = if !s.template_edit.is_null() && focused_hwnd == s.template_edit {
            (DesignTokens::PRIMARY_FOCUS, 2.0)
        } else {
            (DesignTokens::HAIRLINE, 1.0)
        };
        surf.draw_rounded_rect(
            dir_edit_rc,
            edit_pill_r,
            DesignTokens::CANVAS,
            Some(dir_border),
        );
        surf.draw_rounded_rect(
            template_edit_rc,
            edit_pill_r,
            DesignTokens::CANVAS,
            Some(tpl_border),
        );
        copy_comp_fg = surf.draw_button(
            copy_comp_rc,
            dpi,
            ButtonVisualStyle::OptionChip {
                selected: s.draft.copy_quality == OutputQuality::Compressed,
            },
            s.pressed == Some(SettingsHitTarget::CopyQuality(OutputQuality::Compressed)),
        );
        copy_orig_fg = surf.draw_button(
            copy_orig_rc,
            dpi,
            ButtonVisualStyle::OptionChip {
                selected: s.draft.copy_quality == OutputQuality::Original,
            },
            s.pressed == Some(SettingsHitTarget::CopyQuality(OutputQuality::Original)),
        );
        save_comp_fg = surf.draw_button(
            save_comp_rc,
            dpi,
            ButtonVisualStyle::OptionChip {
                selected: s.draft.save_quality == OutputQuality::Compressed,
            },
            s.pressed == Some(SettingsHitTarget::SaveQuality(OutputQuality::Compressed)),
        );
        save_orig_fg = surf.draw_button(
            save_orig_rc,
            dpi,
            ButtonVisualStyle::OptionChip {
                selected: s.draft.save_quality == OutputQuality::Original,
            },
            s.pressed == Some(SettingsHitTarget::SaveQuality(OutputQuality::Original)),
        );
        for (idx, preset) in CAPTURE_DELAY_PRESETS.iter().enumerate() {
            let rc = s.delay_chip_rects[idx];
            delay_fgs[idx] = surf.draw_button(
                rc,
                dpi,
                ButtonVisualStyle::OptionChip {
                    selected: s.draft.capture_delay_secs == *preset,
                },
                s.pressed == Some(SettingsHitTarget::CaptureDelay(*preset)),
            );
        }

        // Full-pill Shortcut recorder chips (`OptionChip` idle, `Primary` while recording)
        for &(act, prc) in &s.shortcut_rects {
            let is_rec = s.recording == Some(act);
            let style = if is_rec {
                ButtonVisualStyle::Primary
            } else {
                ButtonVisualStyle::OptionChip { selected: false }
            };
            let fg = surf.draw_button(
                prc,
                dpi,
                style,
                s.pressed == Some(SettingsHitTarget::ShortcutPill(act)),
            );
            pill_fgs.push((act, prc, fg));
        }

        // High-contrast `#272729` dark tile banner for validation errors (zero red accent)
        if s.error_msg.is_some() {
            surf.draw_rounded_rect(
                err_banner_rc,
                scale_for_dpi(DesignRadius::MD, dpi) as f32,
                DesignTokens::SURFACE_TILE_1,
                None,
            );
        }

        // Footer actions (`PearlCapsule` Reset, `SecondaryPill` Cancel, `Primary` Save)
        reset_fg = surf.draw_button(
            s.reset_rect,
            dpi,
            ButtonVisualStyle::PearlCapsule,
            s.pressed == Some(SettingsHitTarget::ResetDefaults),
        );
        cancel_fg = surf.draw_button(
            s.cancel_rect,
            dpi,
            ButtonVisualStyle::SecondaryPill,
            s.pressed == Some(SettingsHitTarget::Cancel),
        );
        save_fg = surf.draw_button(
            s.save_rect,
            dpi,
            ButtonVisualStyle::Primary,
            s.pressed == Some(SettingsHitTarget::SaveApply),
        );
    }

    let dc = dib.hdc();
    let locales = available_locales();
    let cur_lang_label = locales
        .iter()
        .find(|l| l.code == s.draft.language)
        .map_or_else(
            || "English".to_string(),
            |l| {
                if l.native_name == l.english_name {
                    l.native_name.clone()
                } else {
                    format!("{} ({})", l.native_name, l.english_name)
                }
            },
        );

    // SAFETY: Drawing localized ClearType labels onto `dc`.
    unsafe {
        draw_left_label(
            dc,
            title_rc,
            wtr("settings.window_title"),
            s.title_font,
            DesignTokens::INK,
        );
        draw_left_label(
            dc,
            hint_rc,
            wtr("settings.hint_click_record"),
            s.caption_font,
            DesignTokens::INK_MUTED_48,
        );

        draw_left_label(
            dc,
            gen_hdr_rc,
            wtr("settings.section.general"),
            s.sec_font,
            DesignTokens::INK,
        );
        draw_left_label(
            dc,
            lang_lbl_rc,
            wtr("settings.language_label"),
            s.body_font,
            DesignTokens::BODY,
        );
        draw_left_label(
            dc,
            lang_txt_rc,
            &cur_lang_label,
            s.body_font,
            DesignTokens::INK,
        );
        draw_left_label(
            dc,
            copy_q_lbl_rc,
            wtr("settings.copy_quality_label"),
            s.body_font,
            DesignTokens::BODY,
        );
        draw_centered_label(
            dc,
            copy_comp_rc,
            wtr("settings.quality.copy_compressed"),
            s.caption_font,
            copy_comp_fg,
        );
        draw_centered_label(
            dc,
            copy_orig_rc,
            wtr("settings.quality.copy_original"),
            s.caption_font,
            copy_orig_fg,
        );
        draw_left_label(
            dc,
            save_q_lbl_rc,
            wtr("settings.save_quality_label"),
            s.body_font,
            DesignTokens::BODY,
        );
        draw_centered_label(
            dc,
            save_comp_rc,
            wtr("settings.quality.save_compressed"),
            s.caption_font,
            save_comp_fg,
        );
        draw_centered_label(
            dc,
            save_orig_rc,
            wtr("settings.quality.save_original"),
            s.caption_font,
            save_orig_fg,
        );
        draw_left_label(
            dc,
            delay_lbl_rc,
            wtr("settings.capture_delay"),
            s.body_font,
            DesignTokens::BODY,
        );
        for (idx, preset) in CAPTURE_DELAY_PRESETS.iter().enumerate() {
            draw_centered_label(
                dc,
                s.delay_chip_rects[idx],
                &preset.to_string(),
                s.caption_font,
                delay_fgs[idx],
            );
        }
        draw_left_label(
            dc,
            dir_lbl_rc,
            wtr("settings.save_directory"),
            s.body_font,
            DesignTokens::BODY,
        );
        draw_left_label(
            dc,
            template_lbl_rc,
            wtr("settings.filename_template"),
            s.body_font,
            DesignTokens::BODY,
        );

        draw_left_label(
            dc,
            glob_hdr_rc,
            wtr("settings.section.global_shortcuts"),
            s.sec_font,
            DesignTokens::INK,
        );
        draw_left_label(
            dc,
            ed_hdr_rc,
            wtr("settings.section.editor_shortcuts"),
            s.sec_font,
            DesignTokens::INK,
        );

        for (idx, &(act, prc, fg)) in pill_fgs.iter().enumerate() {
            let (base_card, local_idx) = if idx < 2 {
                (glob_card, idx as i32)
            } else {
                (ed_card, (idx - 2) as i32)
            };
            let ry = base_card.y + scale_for_dpi(4, dpi) + local_idx * row_h;
            let lbl_rc = UiRect::new(
                base_card.x + scale_for_dpi(16, dpi),
                ry,
                (prc.x - base_card.x - scale_for_dpi(24, dpi)).max(40),
                row_h,
            );
            draw_left_label(
                dc,
                lbl_rc,
                wtr(act.i18n_key()),
                s.body_font,
                DesignTokens::BODY,
            );

            let badge = if s.recording == Some(act) {
                wtr("settings.recording_prompt").to_string()
            } else {
                s.draft
                    .shortcuts
                    .get(act)
                    .display_for_platform(PlatformKind::Windows)
            };
            let font_for_pill = if s.recording == Some(act) {
                s.sec_font
            } else {
                s.mono_font
            };
            draw_centered_label(dc, prc, &badge, font_for_pill, fg);
        }

        if let Some(ref err_txt) = s.error_msg {
            draw_left_label(
                dc,
                err_banner_rc.inset(scale_for_dpi(12, dpi), 0),
                err_txt,
                s.sec_font,
                DesignTokens::ON_DARK,
            );
        }

        draw_centered_label(
            dc,
            s.reset_rect,
            wtr("settings.btn.reset_defaults"),
            s.body_font,
            reset_fg,
        );
        draw_centered_label(
            dc,
            s.cancel_rect,
            wtr("settings.btn.cancel"),
            s.body_font,
            cancel_fg,
        );
        draw_centered_label(
            dc,
            s.save_rect,
            wtr("settings.btn.save"),
            s.sec_font,
            save_fg,
        );
        dib.present(hdc);
    }
}
