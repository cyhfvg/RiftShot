//! Flicker-free `OffscreenDib` + `AaSurface` card renderer for the Windows Settings & Shortcuts window.

use riftshot_core::i18n::available_locales;
use riftshot_core::image_buf::RgbaColor;
use riftshot_core::settings::{PlatformKind, ShortcutAction};
use windows_sys::Win32::Graphics::Gdi::HDC;

use super::SETTINGS_SHORTCUT_ROWS;
use super::settings_win::{SettingsHitTarget, SettingsWindowState};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ModernPalette, PillVisualStyle};
use crate::state::wtr;
use crate::ui::gdi::draw_centered_label;
use crate::ui::{UiRect, scale_for_dpi};

/// Computes card/pill bounds on `s` and renders the Settings & Shortcuts window onto `hdc`.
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
    let pad = scale_for_dpi(16, dpi);
    let card_w = (cw - pad * 2).max(120);
    let row_h = scale_for_dpi(32, dpi);
    let pill_w = scale_for_dpi(210, dpi);
    let pill_h = scale_for_dpi(26, dpi);
    let card_r = scale_for_dpi(10, dpi) as f32;
    let pill_r = scale_for_dpi(7, dpi) as f32;

    // General section card
    let mut y = scale_for_dpi(12, dpi);
    let gen_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = gen_hdr_rc.bottom() + scale_for_dpi(4, dpi);
    let gen_card = UiRect::new(pad, y, card_w, scale_for_dpi(42, dpi));
    let lang_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(14, dpi),
        gen_card.y,
        (gen_card.width - pill_w - scale_for_dpi(34, dpi)).max(60),
        gen_card.height,
    );
    let lang_pill_rc = UiRect::new(
        gen_card.right() - pill_w - scale_for_dpi(12, dpi),
        gen_card.y + (gen_card.height - pill_h) / 2,
        pill_w,
        pill_h,
    );
    s.lang_pill_rect = lang_pill_rc;

    y = gen_card.bottom() + scale_for_dpi(8, dpi);
    let hint_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(18, dpi),
    );

    // Global shortcuts card (2 rows)
    y = hint_rc.bottom() + scale_for_dpi(6, dpi);
    let glob_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = glob_hdr_rc.bottom() + scale_for_dpi(4, dpi);
    let glob_card = UiRect::new(pad, y, card_w, row_h * 2 + scale_for_dpi(8, dpi));

    // Editor & Overlay shortcuts card (7 rows)
    y = glob_card.bottom() + scale_for_dpi(10, dpi);
    let ed_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = ed_hdr_rc.bottom() + scale_for_dpi(4, dpi);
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
            base_card.right() - pill_w - scale_for_dpi(12, dpi),
            ry + (row_h - pill_h) / 2,
            pill_w,
            pill_h,
        );
        s.shortcut_rects.push((act, prc));
    }

    // Footer buttons + optional error banner
    let btn_h = scale_for_dpi(30, dpi);
    let footer_y =
        (ch - scale_for_dpi(14, dpi) - btn_h).max(ed_card.bottom() + scale_for_dpi(12, dpi));
    let reset_w = scale_for_dpi(118, dpi);
    let cancel_w = scale_for_dpi(92, dpi);
    let save_w = scale_for_dpi(122, dpi);
    s.reset_rect = UiRect::new(pad, footer_y, reset_w, btn_h);
    s.save_rect = UiRect::new(cw - pad - save_w, footer_y, save_w, btn_h);
    s.cancel_rect = UiRect::new(
        s.save_rect.x - scale_for_dpi(8, dpi) - cancel_w,
        footer_y,
        cancel_w,
        btn_h,
    );

    let err_banner_rc = UiRect::new(
        pad,
        ed_card.bottom() + scale_for_dpi(6, dpi),
        card_w,
        (footer_y - ed_card.bottom() - scale_for_dpi(12, dpi)).max(scale_for_dpi(22, dpi)),
    );

    // SAFETY: Rendering complete frame into offscreen 32bpp DIB.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    let lang_txt_rc;
    let mut pill_fgs: Vec<(ShortcutAction, UiRect, RgbaColor)> =
        Vec::with_capacity(s.shortcut_rects.len());
    let reset_fg;
    let cancel_fg;
    let save_fg;

    {
        let mut surf = dib.surface();
        surf.clear(ModernPalette::WINDOW_BG);
        surf.draw_elevated_card(gen_card, card_r);
        surf.draw_elevated_card(glob_card, card_r);
        surf.draw_elevated_card(ed_card, card_r);

        surf.fill_rect(
            UiRect::new(
                glob_card.x + scale_for_dpi(12, dpi),
                glob_card.y + scale_for_dpi(4, dpi) + row_h,
                card_w - scale_for_dpi(24, dpi),
                1,
            ),
            ModernPalette::CARD_BORDER,
        );
        for r in 1..7 {
            surf.fill_rect(
                UiRect::new(
                    ed_card.x + scale_for_dpi(12, dpi),
                    ed_card.y + scale_for_dpi(4, dpi) + r * row_h,
                    card_w - scale_for_dpi(24, dpi),
                    1,
                ),
                ModernPalette::CARD_BORDER,
            );
        }

        lang_txt_rc = surf.draw_dropdown_pill(
            lang_pill_rc,
            pill_r,
            s.hovered == Some(SettingsHitTarget::LanguageDropdown),
            s.dropdown_open,
            scale_for_dpi(24, dpi),
        );

        for &(act, prc) in &s.shortcut_rects {
            let is_rec = s.recording == Some(act);
            let style = if is_rec {
                PillVisualStyle::Primary
            } else {
                PillVisualStyle::Secondary
            };
            let fg = surf.draw_pill(
                prc,
                pill_r,
                style,
                s.hovered == Some(SettingsHitTarget::ShortcutPill(act)),
                s.pressed == Some(SettingsHitTarget::ShortcutPill(act)),
            );
            pill_fgs.push((act, prc, fg));
        }

        if s.error_msg.is_some() {
            surf.draw_rounded_rect(
                err_banner_rc,
                scale_for_dpi(6, dpi) as f32,
                ModernPalette::ERROR_BANNER_BG,
                Some((ModernPalette::ERROR_BANNER_BORDER, 1.0)),
            );
        }

        reset_fg = surf.draw_pill(
            s.reset_rect,
            pill_r,
            PillVisualStyle::Secondary,
            s.hovered == Some(SettingsHitTarget::ResetDefaults),
            s.pressed == Some(SettingsHitTarget::ResetDefaults),
        );
        cancel_fg = surf.draw_pill(
            s.cancel_rect,
            pill_r,
            PillVisualStyle::Secondary,
            s.hovered == Some(SettingsHitTarget::Cancel),
            s.pressed == Some(SettingsHitTarget::Cancel),
        );
        save_fg = surf.draw_pill(
            s.save_rect,
            pill_r,
            PillVisualStyle::Primary,
            s.hovered == Some(SettingsHitTarget::SaveApply),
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
            gen_hdr_rc,
            wtr("settings.section.general"),
            s.sec_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            lang_lbl_rc,
            wtr("settings.language_label"),
            s.body_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            lang_txt_rc,
            &cur_lang_label,
            s.body_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            hint_rc,
            wtr("settings.hint_click_record"),
            s.body_font,
            ModernPalette::TEXT_SECONDARY,
        );
        draw_left_label(
            dc,
            glob_hdr_rc,
            wtr("settings.section.global_shortcuts"),
            s.sec_font,
            ModernPalette::TEXT_PRIMARY,
        );
        draw_left_label(
            dc,
            ed_hdr_rc,
            wtr("settings.section.editor_shortcuts"),
            s.sec_font,
            ModernPalette::TEXT_PRIMARY,
        );

        for (idx, &(act, prc, fg)) in pill_fgs.iter().enumerate() {
            let (base_card, local_idx) = if idx < 2 {
                (glob_card, idx as i32)
            } else {
                (ed_card, (idx - 2) as i32)
            };
            let ry = base_card.y + scale_for_dpi(4, dpi) + local_idx * row_h;
            let lbl_rc = UiRect::new(
                base_card.x + scale_for_dpi(14, dpi),
                ry,
                (prc.x - base_card.x - scale_for_dpi(20, dpi)).max(40),
                row_h,
            );
            draw_left_label(
                dc,
                lbl_rc,
                wtr(act.i18n_key()),
                s.body_font,
                ModernPalette::TEXT_PRIMARY,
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
                s.body_font
            } else {
                s.mono_font
            };
            draw_centered_label(dc, prc, &badge, font_for_pill, fg);
        }

        if let Some(ref err_txt) = s.error_msg {
            draw_left_label(
                dc,
                err_banner_rc.inset(scale_for_dpi(10, dpi), 0),
                err_txt,
                s.body_font,
                ModernPalette::DANGER_TEXT,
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
