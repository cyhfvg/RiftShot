//! Flicker-free `OffscreenDib` + `AaSurface` renderer for the `DESIGN.md` Windows Settings & Shortcuts window.

use std::ptr;

use riftshot_core::codec::OutputQuality;
use riftshot_core::i18n::available_locales;
use riftshot_core::image_buf::RgbaColor;
use riftshot_core::settings::{CAPTURE_DELAY_PRESETS, PlatformKind, ShortcutAction};
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Graphics::Gdi::{
    CreateRectRgn, HDC, IntersectClipRect, RestoreDC, SaveDC, SetWindowRgn,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::MoveWindow;

use super::SETTINGS_SHORTCUT_ROWS;
use super::settings_win::{SettingsHitTarget, SettingsWindowState};
use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::state::wtr;
use crate::ui::gdi::draw_centered_label;
use crate::ui::{UiRect, scale_for_dpi};

/// Repositions and viewport-clips the native Win32 `EDIT` child controls so they never bleed over
/// the fixed top header or bottom footer while scrolling.
///
/// # Arguments
/// * `s` - Mutable [`SettingsWindowState`] whose child `EDIT` handles are updated.
/// * `cw` - Current client width in pixels.
/// * `ch` - Current client height in pixels.
///
/// # Returns
/// * `()` - Moves and clips `s.dir_edit` and `s.template_edit`.
///
/// # Safety
/// * `s.dir_edit` and `s.template_edit` must be null or valid child `HWND`s on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { reposition_settings_edits(s, cw, ch) };
/// ```
pub(super) unsafe fn reposition_settings_edits(s: &mut SettingsWindowState, cw: i32, ch: i32) {
    let dpi = s.dpi;
    let pad = scale_for_dpi(20, dpi);
    let card_w = (cw - pad * 2).max(160);
    let pill_w = scale_for_dpi(220, dpi);
    let pill_h = scale_for_dpi(28, dpi);
    let header_h = scale_for_dpi(66, dpi);
    let viewport_top = header_h;
    let footer_h = scale_for_dpi(58, dpi);
    let footer_y = (ch - footer_h).max(viewport_top);
    let gen_row_h = scale_for_dpi(38, dpi);

    let gen_hdr_y = viewport_top + scale_for_dpi(12, dpi);
    let gen_card_y = gen_hdr_y + scale_for_dpi(20, dpi) + scale_for_dpi(6, dpi);
    let right_col_x = pad + card_w - pill_w - scale_for_dpi(14, dpi);
    let row0_y = gen_card_y + scale_for_dpi(6, dpi);
    let row4_y = row0_y + gen_row_h * 4;
    let row5_y = row0_y + gen_row_h * 5;
    let scroll = s.scroll_y;
    let browse_gap = scale_for_dpi(6, dpi);
    let browse_w = scale_for_dpi(
        crate::ui::estimate_pill_width_96(wtr("settings.browse"), 20, 68),
        dpi,
    );
    let dir_w = (pill_w - browse_w - browse_gap).max(scale_for_dpi(80, dpi));
    let dir_inner = UiRect::new(
        right_col_x,
        row4_y + (gen_row_h - pill_h) / 2 - scroll,
        dir_w,
        pill_h,
    )
    .inset(scale_for_dpi(12, dpi), scale_for_dpi(5, dpi));
    let template_inner = UiRect::new(
        right_col_x,
        row5_y + (gen_row_h - pill_h) / 2 - scroll,
        pill_w,
        pill_h,
    )
    .inset(scale_for_dpi(12, dpi), scale_for_dpi(5, dpi));

    // SAFETY: Moves and clips a single child EDIT handle to `[viewport_top, footer_y]`.
    unsafe fn place_clipped_edit(edit: HWND, rc: UiRect, viewport_top: i32, footer_y: i32) {
        if edit.is_null() {
            return;
        }
        let vis_top = rc.y.max(viewport_top);
        let vis_bot = rc.bottom().min(footer_y);
        if vis_bot <= vis_top || rc.width <= 0 || rc.height <= 0 {
            // SAFETY: Moving off-viewport child edit outside client bounds.
            unsafe {
                MoveWindow(edit, -2000, -2000, 1, 1, 0);
                SetWindowRgn(edit, ptr::null_mut(), 0);
            }
            return;
        }
        // SAFETY: Positioning child edit and clipping protruding top/bottom edges via window region.
        unsafe {
            MoveWindow(edit, rc.x, rc.y, rc.width, rc.height, 0);
            if vis_top > rc.y || vis_bot < rc.bottom() {
                let rgn = CreateRectRgn(0, vis_top - rc.y, rc.width, vis_bot - rc.y);
                if !rgn.is_null() {
                    // Windows takes ownership of `rgn` when `SetWindowRgn` succeeds.
                    SetWindowRgn(edit, rgn, 1);
                }
            } else {
                SetWindowRgn(edit, ptr::null_mut(), 1);
            }
        }
    }

    // SAFETY: Child edits belong to this Settings window.
    unsafe {
        place_clipped_edit(s.dir_edit, dir_inner, viewport_top, footer_y);
        place_clipped_edit(s.template_edit, template_inner, viewport_top, footer_y);
    }
    s.last_edit_scroll = s.scroll_y;
    s.last_edit_cw = cw;
    s.last_edit_ch = ch;
}

/// Computes card/pill bounds on `s` and renders the `DESIGN.md` Settings & Shortcuts window onto `hdc`.
///
/// Uses an alternating Pure White (`#ffffff`) header band over a Parchment (`#f5f5f7`) body with
/// flat `18px` `store-utility-card` containers, soft `#f0f0f0` row dividers, full-pill
/// `configurator-option-chip` shortcut recorders, and a high-contrast `#272729` validation banner.
///
/// The header and footer bands stay pinned at any client height; the cards between them scroll
/// vertically through the mouse wheel (`s.scroll_y` clamped to `[0, s.scroll_max]`).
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

    // 1. Alternating Pure White header strip (`#ffffff`) with 1px `#e0e0e0` bottom hairline (fixed)
    let header_h = scale_for_dpi(66, dpi);
    let header_rc = UiRect::new(0, 0, cw, header_h);
    let viewport_top = header_h;
    let title_rc = UiRect::new(pad, scale_for_dpi(12, dpi), card_w, scale_for_dpi(26, dpi));
    let hint_rc = UiRect::new(
        pad,
        title_rc.bottom() + scale_for_dpi(2, dpi),
        card_w,
        scale_for_dpi(18, dpi),
    );

    // 5. Sticky bottom action bar (`#ffffff` with 1px `#e0e0e0` top hairline) (fixed)
    let footer_h = scale_for_dpi(58, dpi);
    let footer_bar_rc = UiRect::new(0, (ch - footer_h).max(viewport_top), cw, footer_h);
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

    // Scrollable content flows from below the fixed header. Lay everything out unscrolled first,
    // then derive `scroll_max` and shift the scrollable rects by `s.scroll_y`.
    let content_base = header_rc.bottom() + scale_for_dpi(12, dpi);

    // 2. General section card (Language + Copy Quality + Save Quality)
    let mut y = content_base;
    let gen_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = gen_hdr_rc.bottom() + scale_for_dpi(6, dpi);
    let gen_row_h = scale_for_dpi(36, dpi);
    let gen_pad_y = scale_for_dpi(4, dpi);
    let gen_card = UiRect::new(pad, y, card_w, gen_row_h * 7 + gen_pad_y * 2);
    let row0_y = gen_card.y + gen_pad_y;
    let row1_y = row0_y + gen_row_h;
    let row2_y = row1_y + gen_row_h;
    let row3_y = row2_y + gen_row_h;
    let row4_y = row3_y + gen_row_h;
    let row5_y = row4_y + gen_row_h;
    let row6_y = row5_y + gen_row_h;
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
    let delay_gap = scale_for_dpi(4, dpi);
    let delay_n = CAPTURE_DELAY_PRESETS.len() as i32;
    let delay_w = (pill_w - delay_gap * (delay_n - 1)) / delay_n.max(1);
    let delay_y = row3_y + (gen_row_h - pill_h) / 2;
    let mut delay_chip_raws = [UiRect::default(); 4];
    for (idx, _) in CAPTURE_DELAY_PRESETS.iter().enumerate() {
        let i = idx as i32;
        let chip_w = if idx + 1 == CAPTURE_DELAY_PRESETS.len() {
            pill_w - i * (delay_w + delay_gap)
        } else {
            delay_w
        };
        delay_chip_raws[idx] = UiRect::new(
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
    let browse_gap = scale_for_dpi(6, dpi);
    let browse_w = scale_for_dpi(
        crate::ui::estimate_pill_width_96(wtr("settings.browse"), 20, 68),
        dpi,
    );
    let dir_w = (pill_w - browse_w - browse_gap).max(scale_for_dpi(80, dpi));
    let dir_edit_rc = UiRect::new(
        right_col_x,
        row4_y + (gen_row_h - pill_h) / 2,
        dir_w,
        pill_h,
    );
    let browse_dir_rc = UiRect::new(
        dir_edit_rc.right() + browse_gap,
        dir_edit_rc.y,
        pill_w - dir_w - browse_gap,
        pill_h,
    );
    let template_edit_rc = UiRect::new(
        right_col_x,
        row5_y + (gen_row_h - pill_h) / 2,
        pill_w,
        pill_h,
    );
    let launch_lbl_rc = UiRect::new(
        gen_card.x + scale_for_dpi(16, dpi),
        row6_y,
        gen_lbl_w,
        gen_row_h,
    );
    let launch_off_rc = UiRect::new(
        right_col_x,
        row6_y + (gen_row_h - pill_h) / 2,
        seg_w,
        pill_h,
    );
    let launch_on_rc = UiRect::new(
        launch_off_rc.right() + seg_gap,
        launch_off_rc.y,
        pill_w - seg_w - seg_gap,
        pill_h,
    );

    // 3. Global shortcuts card (dynamic count from `ShortcutAction::globals()`)
    let glob_count = ShortcutAction::globals().len();
    let glob_rows = glob_count as i32;
    let ed_rows = SETTINGS_SHORTCUT_ROWS.len().saturating_sub(glob_count) as i32;

    y = gen_card.bottom() + scale_for_dpi(14, dpi);
    let glob_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = glob_hdr_rc.bottom() + scale_for_dpi(6, dpi);
    let glob_card = UiRect::new(pad, y, card_w, row_h * glob_rows + scale_for_dpi(8, dpi));

    // 4. Editor & Overlay shortcuts card (remaining rows)
    y = glob_card.bottom() + scale_for_dpi(14, dpi);
    let ed_hdr_rc = UiRect::new(
        pad + scale_for_dpi(4, dpi),
        y,
        card_w,
        scale_for_dpi(20, dpi),
    );
    y = ed_hdr_rc.bottom() + scale_for_dpi(6, dpi);
    let ed_card = UiRect::new(pad, y, card_w, row_h * ed_rows + scale_for_dpi(8, dpi));

    let mut shortcut_raws: Vec<(ShortcutAction, UiRect)> =
        Vec::with_capacity(SETTINGS_SHORTCUT_ROWS.len());
    for (idx, &act) in SETTINGS_SHORTCUT_ROWS.iter().enumerate() {
        let (base_card, local_idx) = if idx < glob_count {
            (glob_card, idx as i32)
        } else {
            (ed_card, (idx - glob_count) as i32)
        };
        let ry = base_card.y + scale_for_dpi(4, dpi) + local_idx * row_h;
        let prc = UiRect::new(
            base_card.right() - pill_w - scale_for_dpi(14, dpi),
            ry + (row_h - pill_h) / 2,
            pill_w,
            pill_h,
        );
        shortcut_raws.push((act, prc));
    }

    // Optional dark error banner below the Editor card
    let err_banner_h = scale_for_dpi(32, dpi);
    let err_banner_rc = UiRect::new(
        pad,
        ed_card.bottom() + scale_for_dpi(10, dpi),
        card_w,
        err_banner_h,
    );

    // Derive and clamp the vertical scroll offset, then shift every scrollable rect by `-scroll`.
    let content_bottom = if s.error_msg.is_some() {
        err_banner_rc.bottom()
    } else {
        ed_card.bottom()
    };
    let scroll_max = (content_bottom + scale_for_dpi(16, dpi) - footer_bar_rc.y).max(0);
    s.scroll_y = s.scroll_y.min(scroll_max);
    s.scroll_max = scroll_max;
    s.viewport_top = viewport_top;
    s.viewport_bottom = footer_bar_rc.y;
    let scroll = s.scroll_y;
    let shift = |rc: UiRect| UiRect::new(rc.x, rc.y - scroll, rc.width, rc.height);

    let gen_hdr_rc = shift(gen_hdr_rc);
    let gen_card = shift(gen_card);
    let lang_lbl_rc = shift(lang_lbl_rc);
    let copy_q_lbl_rc = shift(copy_q_lbl_rc);
    let save_q_lbl_rc = shift(save_q_lbl_rc);
    let delay_lbl_rc = shift(delay_lbl_rc);
    let dir_lbl_rc = shift(dir_lbl_rc);
    let template_lbl_rc = shift(template_lbl_rc);
    let launch_lbl_rc = shift(launch_lbl_rc);
    let launch_off_rc = shift(launch_off_rc);
    let launch_on_rc = shift(launch_on_rc);
    let lang_pill_rc = shift(lang_pill_rc);
    let copy_comp_rc = shift(copy_comp_rc);
    let copy_orig_rc = shift(copy_orig_rc);
    let save_comp_rc = shift(save_comp_rc);
    let save_orig_rc = shift(save_orig_rc);
    let dir_edit_rc = shift(dir_edit_rc);
    let browse_dir_rc = shift(browse_dir_rc);
    let template_edit_rc = shift(template_edit_rc);
    let glob_hdr_rc = shift(glob_hdr_rc);
    let glob_card = shift(glob_card);
    let ed_hdr_rc = shift(ed_hdr_rc);
    let ed_card = shift(ed_card);
    let err_banner_rc = shift(err_banner_rc);

    s.lang_pill_rect = lang_pill_rc;
    s.copy_compressed_rect = copy_comp_rc;
    s.copy_original_rect = copy_orig_rc;
    s.save_compressed_rect = save_comp_rc;
    s.save_original_rect = save_orig_rc;
    s.launch_off_rect = launch_off_rc;
    s.launch_on_rect = launch_on_rc;
    s.browse_dir_rect = browse_dir_rc;
    for (idx, raw) in delay_chip_raws.into_iter().enumerate() {
        s.delay_chip_rects[idx] = shift(raw);
    }
    s.shortcut_rects.clear();
    for (act, raw) in shortcut_raws {
        s.shortcut_rects.push((act, shift(raw)));
    }

    if s.last_edit_scroll != s.scroll_y || s.last_edit_cw != cw || s.last_edit_ch != ch {
        // SAFETY: Child edits belong to this Settings window; `bRepaint = 0` avoids WM_PAINT recursion.
        unsafe { reposition_settings_edits(s, cw, ch) };
    }

    // SAFETY: Rendering complete frame into offscreen 32bpp DIB.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    let lang_txt_rc;
    let browse_fg;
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
    let launch_off_fg;
    let launch_on_fg;

    {
        let mut surf = dib.surface();
        surf.clear(DesignTokens::CANVAS_PARCHMENT);
        // Continuous Pure White canvas behind the scrollable cards so the Editor card reads
        // straight to the footer without a Parchment seam or cut-off hairline.
        surf.fill_rect(
            UiRect::new(
                pad,
                viewport_top,
                card_w,
                (footer_bar_rc.y - viewport_top).max(1),
            ),
            DesignTokens::CANVAS,
        );

        // Flat zero-shadow `18px` `store-utility-card` sections (scrollable content first)
        surf.draw_utility_card(gen_card, card_r);
        surf.draw_utility_card(glob_card, card_r);
        surf.draw_utility_card(ed_card, card_r);

        // Subtle `#f0f0f0` row dividers inside general & shortcut cards
        let div_inset = scale_for_dpi(16, dpi);
        let gen_row_top = gen_card.y + scale_for_dpi(4, dpi);
        for r in 1..7 {
            surf.fill_rect(
                UiRect::new(
                    gen_card.x + div_inset,
                    gen_row_top + r * gen_row_h,
                    card_w - div_inset * 2,
                    1,
                ),
                DesignTokens::DIVIDER_SOFT,
            );
        }
        for r in 1..glob_rows {
            surf.fill_rect(
                UiRect::new(
                    glob_card.x + div_inset,
                    glob_card.y + scale_for_dpi(4, dpi) + r * row_h,
                    card_w - div_inset * 2,
                    1,
                ),
                DesignTokens::DIVIDER_SOFT,
            );
        }
        for r in 1..ed_rows {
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
        browse_fg = surf.draw_button(
            browse_dir_rc,
            dpi,
            ButtonVisualStyle::PearlCapsule,
            s.pressed == Some(SettingsHitTarget::BrowseDirectory),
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
        launch_off_fg = surf.draw_button(
            launch_off_rc,
            dpi,
            ButtonVisualStyle::OptionChip {
                selected: !s.draft.launch_at_login,
            },
            s.pressed == Some(SettingsHitTarget::LaunchAtLogin(false)),
        );
        launch_on_fg = surf.draw_button(
            launch_on_rc,
            dpi,
            ButtonVisualStyle::OptionChip {
                selected: s.draft.launch_at_login,
            },
            s.pressed == Some(SettingsHitTarget::LaunchAtLogin(true)),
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

        // Subtle 4px scroll indicator thumb on the right edge when scrollable
        if s.scroll_max > 0 {
            let track_pad = scale_for_dpi(6, dpi);
            let track_h = (footer_bar_rc.y - viewport_top - track_pad * 2).max(16);
            let total_h = (track_h + s.scroll_max).max(1);
            let thumb_h = ((track_h * track_h) / total_h).clamp(scale_for_dpi(28, dpi), track_h);
            let thumb_y =
                viewport_top + track_pad + ((track_h - thumb_h) * s.scroll_y) / s.scroll_max.max(1);
            let thumb_w = scale_for_dpi(4, dpi).max(3);
            let thumb_rc = UiRect::new(
                cw - thumb_w - scale_for_dpi(4, dpi),
                thumb_y,
                thumb_w,
                thumb_h,
            );
            surf.draw_rounded_rect(
                thumb_rc,
                (thumb_w as f32) * 0.5,
                RgbaColor::new(0x1D, 0x1D, 0x1F, 72),
                None,
            );
        }

        // Alternating Pure White top header & bottom footer bands (painted after cards)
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

        // SAFETY: Restrict scrolled label text to the area between header and footer.
        SaveDC(dc);
        IntersectClipRect(dc, 0, viewport_top, cw, footer_bar_rc.y);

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
        draw_centered_label(
            dc,
            browse_dir_rc,
            wtr("settings.browse"),
            s.caption_font,
            browse_fg,
        );
        let tpl_text = super::settings_edit::edit_text(s.template_edit);
        let tpl_src = if tpl_text.trim().is_empty() {
            s.draft.filename_template.as_str()
        } else {
            tpl_text.as_str()
        };
        let preview =
            super::settings_helpers::preview_filename_template(tpl_src, s.draft.save_quality);
        let tpl_label_top = UiRect::new(
            template_lbl_rc.x,
            template_lbl_rc.y,
            template_lbl_rc.width,
            template_lbl_rc.height / 2 + scale_for_dpi(2, dpi),
        );
        let tpl_preview_rc = UiRect::new(
            template_lbl_rc.x,
            tpl_label_top.bottom() - scale_for_dpi(2, dpi),
            template_lbl_rc.width,
            template_lbl_rc.height - tpl_label_top.height + scale_for_dpi(2, dpi),
        );
        draw_left_label(
            dc,
            tpl_label_top,
            wtr("settings.filename_template"),
            s.body_font,
            DesignTokens::BODY,
        );
        draw_left_label(
            dc,
            tpl_preview_rc,
            &preview,
            s.caption_font,
            DesignTokens::INK_MUTED_48,
        );
        draw_left_label(
            dc,
            launch_lbl_rc,
            wtr("settings.launch_at_login"),
            s.body_font,
            DesignTokens::BODY,
        );
        draw_centered_label(
            dc,
            launch_off_rc,
            wtr("common.off"),
            s.caption_font,
            launch_off_fg,
        );
        draw_centered_label(
            dc,
            launch_on_rc,
            wtr("common.on"),
            s.caption_font,
            launch_on_fg,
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
            let (base_card, local_idx) = if idx < glob_count {
                (glob_card, idx as i32)
            } else {
                (ed_card, (idx - glob_count) as i32)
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

        // SAFETY: Restore the DC clip before drawing fixed footer labels.
        RestoreDC(dc, -1);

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
