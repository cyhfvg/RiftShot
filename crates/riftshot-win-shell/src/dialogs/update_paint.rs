//! Offscreen DIB rendering and UI state helpers for the modern Windows manual Software Update window.

use riftshot_core::image_buf::RgbaImage;
use riftshot_core::settings::APP_VERSION;
use riftshot_core::update::UpdateCheckResult;
use windows_sys::Win32::Foundation::{HWND, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DT_END_ELLIPSIS, DT_LEFT, DT_NOPREFIX, DT_WORDBREAK, DrawTextW, EndPaint, HFONT,
    PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

use crate::modern_ui::win32::{OffscreenDib, draw_left_label};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::screen::to_wide_null;
use crate::state::{wtr, wtr_args};
use crate::ui::gdi::{draw_centered_label, to_win_rect};
use crate::ui::{UiRect, estimate_pill_width_96, rgb_to_colorref, scale_for_dpi};

/// Interactive pill buttons inside the manual Software Update window.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum UpdateHitTarget {
    CheckAgain,
    ReleasePage,
    Close,
    UpdateNow,
}

/// Lifecycle phase displayed in the manual Software Update window.
#[derive(Clone)]
pub(super) enum UpdatePhase {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading {
        file_name: String,
        written: u64,
        total: u64,
    },
    Verifying,
    Installing,
    Failed(String),
}

/// UI state owned by the thread-local manual Software Update window.
pub(super) struct UpdateWindowState {
    pub(super) hwnd: HWND,
    pub(super) dpi: u32,
    pub(super) hero_icon: Option<RgbaImage>,
    pub(super) title_font: HFONT,
    pub(super) sub_font: HFONT,
    pub(super) body_font: HFONT,
    pub(super) bold_font: HFONT,
    pub(super) phase: UpdatePhase,
    pub(super) last_result: Option<UpdateCheckResult>,
    pub(super) pulse_tick: u32,
    pub(super) pulse_active: bool,
    pub(super) hovered: Option<UpdateHitTarget>,
    pub(super) pressed: Option<UpdateHitTarget>,
    pub(super) check_rect: UiRect,
    pub(super) release_rect: UiRect,
    pub(super) close_rect: UiRect,
    pub(super) update_rect: UiRect,
    /// `true` after the new executable is installed and a relaunch was cancelled.
    pub(super) pending_restart: bool,
}

impl UpdateWindowState {
    /// Returns whether a manual check, download, checksum verification, or install is running.
    ///
    /// # Arguments
    /// * `&self` - Current window state.
    ///
    /// # Returns
    /// * `bool` - `true` while background work is active.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if !state.is_busy() { start_manual_check(state.hwnd); }
    /// ```
    pub(super) fn is_busy(&self) -> bool {
        matches!(
            self.phase,
            UpdatePhase::Checking
                | UpdatePhase::Downloading { .. }
                | UpdatePhase::Verifying
                | UpdatePhase::Installing
        )
    }

    /// Returns whether the primary **Update Now** button should be enabled.
    ///
    /// # Arguments
    /// * `&self` - Current window state.
    ///
    /// # Returns
    /// * `bool` - `true` only when an update, platform asset, and `SHA256SUMS.txt` are available and idle.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let enabled = state.can_install();
    /// ```
    pub(super) fn can_install(&self) -> bool {
        !self.is_busy()
            && !self.pending_restart
            && self
                .last_result
                .as_ref()
                .is_some_and(|r| r.has_update && r.asset.is_some() && r.checksums_url.is_some())
    }

    /// Returns whether a given hit target is currently interactive.
    ///
    /// # Arguments
    /// * `&self` - Current window state.
    /// * `target` - Candidate UI control.
    ///
    /// # Returns
    /// * `bool` - `true` when clicking `target` performs an action.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if state.is_target_enabled(UpdateHitTarget::UpdateNow) { ... }
    /// ```
    pub(super) fn is_target_enabled(&self, target: UpdateHitTarget) -> bool {
        match target {
            UpdateHitTarget::CheckAgain => !self.is_busy(),
            UpdateHitTarget::ReleasePage | UpdateHitTarget::Close => true,
            UpdateHitTarget::UpdateNow => self.can_install(),
        }
    }

    /// Formats the localized status text for the current update lifecycle phase.
    ///
    /// # Arguments
    /// * `&self` - Current window state.
    ///
    /// # Returns
    /// * `String` - Human-readable localized status line.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let text = state.status_text();
    /// ```
    pub(super) fn status_text(&self) -> String {
        match &self.phase {
            UpdatePhase::Idle => wtr("update.status.idle").to_string(),
            UpdatePhase::Checking => wtr("update.status.checking").to_string(),
            UpdatePhase::UpToDate => {
                wtr_args("update.status.up_to_date", &[("version", APP_VERSION)])
            }
            UpdatePhase::Available => {
                if let Some(res) = &self.last_result {
                    if res.asset.is_some() && res.checksums_url.is_some() {
                        wtr_args(
                            "update.status.available",
                            &[("latest", &res.latest_version), ("current", APP_VERSION)],
                        )
                    } else {
                        wtr_args("update.status.no_asset", &[("latest", &res.latest_version)])
                    }
                } else {
                    wtr("update.status.idle").to_string()
                }
            }
            UpdatePhase::Downloading {
                file_name,
                written,
                total,
            } => {
                if let Some(raw_pct) = (*written).saturating_mul(100).checked_div(*total) {
                    let pct = raw_pct.min(100);
                    wtr_args(
                        "update.status.downloading",
                        &[("file", file_name), ("pct", &pct.to_string())],
                    )
                } else {
                    let kb = written / 1024;
                    wtr_args(
                        "update.status.downloading_unknown",
                        &[("file", file_name), ("kb", &kb.to_string())],
                    )
                }
            }
            UpdatePhase::Verifying => wtr("update.status.verifying").to_string(),
            UpdatePhase::Installing => wtr("update.status.installing").to_string(),
            UpdatePhase::Failed(err) => wtr_args("update.status.failed", &[("error", err)]),
        }
    }
}

/// Paints the modern macOS-styled manual Software Update window onto an offscreen 32bpp DIB.
///
/// # Arguments
/// * `hwnd` - Live Update window handle.
/// * `s` - Mutable window state (updated with computed hit-test pill bounds).
///
/// # Returns
/// * `()` - Presents anti-aliased UI cards, progress bar, release notes, and action buttons.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// paint_update_state(hwnd, state);
/// ```
pub(super) fn paint_update_state(hwnd: HWND, s: &mut UpdateWindowState) {
    // SAFETY: `PAINTSTRUCT` is valid when zero-initialized.
    let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
    // SAFETY: Paired with `EndPaint` below.
    let hdc = unsafe { BeginPaint(hwnd, &mut ps) };
    let mut rc = RECT {
        left: 0,
        top: 0,
        right: 0,
        bottom: 0,
    };
    // SAFETY: Querying client bounds.
    unsafe { GetClientRect(hwnd, &mut rc) };
    let cw = (rc.right - rc.left).max(1);
    let ch = (rc.bottom - rc.top).max(1);

    let dpi = s.dpi;
    let pad = scale_for_dpi(24, dpi);
    let icon_w = s
        .hero_icon
        .as_ref()
        .map_or(scale_for_dpi(56, dpi), |i| i.width() as i32);
    let icon_h = s
        .hero_icon
        .as_ref()
        .map_or(scale_for_dpi(56, dpi), |i| i.height() as i32);
    let icon_x = pad;
    let icon_y = scale_for_dpi(20, dpi);

    let hdr_x = icon_x + icon_w + scale_for_dpi(14, dpi);
    let hdr_w = (cw - hdr_x - pad).max(40);
    let title_rc = UiRect::new(
        hdr_x,
        icon_y + scale_for_dpi(4, dpi),
        hdr_w,
        scale_for_dpi(26, dpi),
    );
    let ver_rc = UiRect::new(
        hdr_x,
        title_rc.bottom() + scale_for_dpi(2, dpi),
        hdr_w,
        scale_for_dpi(20, dpi),
    );

    let status_rc = UiRect::new(
        pad,
        icon_y + icon_h + scale_for_dpi(14, dpi),
        cw - pad * 2,
        scale_for_dpi(38, dpi),
    );
    let bar_h = scale_for_dpi(6, dpi).max(4);
    let bar_rc = UiRect::new(
        pad,
        status_rc.bottom() + scale_for_dpi(8, dpi),
        cw - pad * 2,
        bar_h,
    );
    let hero_bottom = bar_rc.bottom() + scale_for_dpi(16, dpi);
    let hero_tile = UiRect::new(0, 0, cw, hero_bottom);
    let footer_h = scale_for_dpi(58, dpi);
    let footer_y = (ch - footer_h).max(hero_bottom + scale_for_dpi(100, dpi));

    let btn_h = scale_for_dpi(32, dpi);
    let btn_y = footer_y + (footer_h - btn_h) / 2;
    let gap = scale_for_dpi(8, dpi);
    let check_w = scale_for_dpi(
        estimate_pill_width_96(wtr("update.btn.check_again"), 24, 96),
        dpi,
    );
    let rel_w = scale_for_dpi(
        estimate_pill_width_96(wtr("update.btn.release_page"), 24, 96),
        dpi,
    );
    let upd_w = scale_for_dpi(
        estimate_pill_width_96(wtr("update.btn.update_now"), 24, 96),
        dpi,
    );
    let close_w = scale_for_dpi(estimate_pill_width_96(wtr("about.close"), 24, 78), dpi);

    let check_rc = UiRect::new(pad, btn_y, check_w, btn_h);
    let rel_rc = UiRect::new(check_rc.right() + gap, btn_y, rel_w, btn_h);
    let upd_rc = UiRect::new(cw - pad - upd_w, btn_y, upd_w, btn_h);
    let close_rc = UiRect::new(upd_rc.x - gap - close_w, btn_y, close_w, btn_h);

    let notes_y = hero_bottom + scale_for_dpi(16, dpi);
    let notes_h = (footer_y - scale_for_dpi(16, dpi) - notes_y).max(scale_for_dpi(80, dpi));
    let notes_card = UiRect::new(pad, notes_y, cw - pad * 2, notes_h);
    let notes_hdr_rc = UiRect::new(
        notes_card.x + scale_for_dpi(16, dpi),
        notes_card.y + scale_for_dpi(10, dpi),
        notes_card.width - scale_for_dpi(32, dpi),
        scale_for_dpi(22, dpi),
    );
    let notes_body_rc = UiRect::new(
        notes_hdr_rc.x,
        notes_hdr_rc.bottom() + scale_for_dpi(8, dpi),
        notes_hdr_rc.width,
        (notes_card.bottom() - notes_hdr_rc.bottom() - scale_for_dpi(16, dpi)).max(20),
    );

    s.check_rect = check_rc;
    s.release_rect = rel_rc;
    s.close_rect = close_rc;
    s.update_rect = upd_rc;

    let check_style = if s.is_target_enabled(UpdateHitTarget::CheckAgain) {
        ButtonVisualStyle::PearlCapsule
    } else {
        ButtonVisualStyle::Disabled
    };
    let update_style = if s.can_install() {
        ButtonVisualStyle::Primary
    } else {
        ButtonVisualStyle::Disabled
    };

    // SAFETY: Offscreen 32bpp DIB rendering.
    if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
        let (check_fg, rel_fg, close_fg, upd_fg) = {
            let mut surf = dib.surface();
            // Alternating `product-tile-dark` (`#272729`) hero -> `canvas-parchment` (`#f5f5f7`) body
            surf.clear(DesignTokens::CANVAS_PARCHMENT);
            surf.fill_rect(hero_tile, DesignTokens::SURFACE_TILE_1);
            if let Some(ref icon_img) = s.hero_icon {
                surf.draw_product_shadow(
                    UiRect::new(icon_x, icon_y, icon_w, icon_h),
                    scale_for_dpi(DesignRadius::MD, dpi) as f32,
                    dpi,
                );
                surf.blit_rgba(icon_x, icon_y, icon_img);
            }

            let bar_rad = DesignRadius::pill_radius(bar_h);
            surf.draw_rounded_rect(bar_rc, bar_rad, DesignTokens::SURFACE_TILE_3, None);
            match &s.phase {
                UpdatePhase::Downloading { written, total, .. } if *total > 0 => {
                    let frac = (*written as f64 / *total as f64).clamp(0.0, 1.0);
                    let fill_w = ((bar_rc.width as f64) * frac).round() as i32;
                    if fill_w > 2 {
                        surf.draw_rounded_rect(
                            UiRect::new(
                                bar_rc.x,
                                bar_rc.y,
                                fill_w.min(bar_rc.width),
                                bar_rc.height,
                            ),
                            bar_rad,
                            DesignTokens::PRIMARY_ON_DARK,
                            None,
                        );
                    }
                }
                UpdatePhase::Checking
                | UpdatePhase::Downloading { .. }
                | UpdatePhase::Verifying
                | UpdatePhase::Installing => {
                    let seg_w = (bar_rc.width / 3).max(24);
                    let travel = (bar_rc.width - seg_w).max(1);
                    let phase_step = (s.pulse_tick % 40) as f32 / 40.0;
                    let ping_pong = if phase_step <= 0.5 {
                        phase_step * 2.0
                    } else {
                        (1.0 - phase_step) * 2.0
                    };
                    let seg_x = bar_rc.x + ((travel as f32) * ping_pong).round() as i32;
                    surf.draw_rounded_rect(
                        UiRect::new(seg_x, bar_rc.y, seg_w, bar_rc.height),
                        bar_rad,
                        DesignTokens::PRIMARY_ON_DARK,
                        None,
                    );
                }
                _ => {}
            }

            surf.draw_utility_card(notes_card, scale_for_dpi(DesignRadius::LG, dpi) as f32);
            surf.fill_rect(
                UiRect::new(
                    notes_card.x + scale_for_dpi(16, dpi),
                    notes_hdr_rc.bottom() + scale_for_dpi(3, dpi),
                    (notes_card.width - scale_for_dpi(32, dpi)).max(1),
                    1,
                ),
                DesignTokens::DIVIDER_SOFT,
            );

            // Top 1px hairline above bottom action bar
            surf.fill_rect(UiRect::new(0, footer_y, cw, 1), DesignTokens::HAIRLINE);

            let c_fg = surf.draw_button(
                check_rc,
                dpi,
                check_style,
                s.pressed == Some(UpdateHitTarget::CheckAgain),
            );
            let r_fg = surf.draw_button(
                rel_rc,
                dpi,
                ButtonVisualStyle::PearlCapsule,
                s.pressed == Some(UpdateHitTarget::ReleasePage),
            );
            let cl_fg = surf.draw_button(
                close_rc,
                dpi,
                ButtonVisualStyle::SecondaryPill,
                s.pressed == Some(UpdateHitTarget::Close),
            );
            let u_fg = surf.draw_button(
                upd_rc,
                dpi,
                update_style,
                s.pressed == Some(UpdateHitTarget::UpdateNow),
            );
            (c_fg, r_fg, cl_fg, u_fg)
        };

        let dc = dib.hdc();
        let current_ver = wtr_args("update.current_version", &[("version", APP_VERSION)]);
        let status_str = s.status_text();
        let status_color = match s.phase {
            UpdatePhase::Failed(_) => DesignTokens::BODY_MUTED,
            UpdatePhase::Available => DesignTokens::PRIMARY_ON_DARK,
            _ => DesignTokens::BODY_ON_DARK,
        };
        let notes_text = s
            .last_result
            .as_ref()
            .map(|r| r.release_notes.trim())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| wtr("update.notes_empty"));

        // SAFETY: Drawing localized ClearType labels onto offscreen `dc`.
        unsafe {
            draw_left_label(
                dc,
                title_rc,
                wtr("update.window_title"),
                s.title_font,
                DesignTokens::ON_DARK,
            );
            draw_left_label(
                dc,
                ver_rc,
                &current_ver,
                s.sub_font,
                DesignTokens::BODY_MUTED,
            );

            let wide_status = to_wide_null(&status_str);
            let mut st_rc = to_win_rect(status_rc);
            let old_f = SelectObject(dc, s.bold_font);
            SetBkMode(dc, TRANSPARENT as i32);
            SetTextColor(dc, rgb_to_colorref(status_color));
            DrawTextW(
                dc,
                wide_status.as_ptr(),
                (wide_status.len().saturating_sub(1)) as i32,
                &mut st_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS,
            );

            draw_left_label(
                dc,
                notes_hdr_rc,
                wtr("update.notes_title"),
                s.bold_font,
                DesignTokens::INK,
            );

            let wide_notes = to_wide_null(notes_text);
            let mut nt_rc = to_win_rect(notes_body_rc);
            SelectObject(dc, s.body_font);
            SetTextColor(dc, rgb_to_colorref(DesignTokens::INK_MUTED_80));
            DrawTextW(
                dc,
                wide_notes.as_ptr(),
                (wide_notes.len().saturating_sub(1)) as i32,
                &mut nt_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_END_ELLIPSIS,
            );
            if !old_f.is_null() {
                SelectObject(dc, old_f);
            }

            draw_centered_label(
                dc,
                check_rc,
                wtr("update.btn.check_again"),
                s.body_font,
                check_fg,
            );
            draw_centered_label(
                dc,
                rel_rc,
                wtr("update.btn.release_page"),
                s.body_font,
                rel_fg,
            );
            draw_centered_label(dc, close_rc, wtr("update.btn.close"), s.body_font, close_fg);
            draw_centered_label(
                dc,
                upd_rc,
                wtr("update.btn.update_now"),
                s.body_font,
                upd_fg,
            );
            dib.present(hdc);
        }
    }

    // SAFETY: Ending paint cycle paired with `BeginPaint`.
    unsafe { EndPaint(hwnd, &ps) };
}
