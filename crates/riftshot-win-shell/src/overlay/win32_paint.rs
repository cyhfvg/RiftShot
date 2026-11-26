//! Flicker-free Win32 overlay frame compositor, floating action bar, dimension pill, and 9×9 magnifier loupe.

use std::ptr;

use riftshot_core::capture_math::ResizeHandle;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
use riftshot_core::settings::ShortcutAction;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DeleteObject, DrawTextW, GetTextExtentPoint32W,
    HDC, SRCCOPY, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, LoadCursorW, SetCursor,
};

use super::win32::CURRENT_OVERLAY;
use super::win32_buffers::ActiveOverlay;
use crate::modern_ui::win32::OffscreenDib;
use crate::modern_ui::{ModernPalette, PillVisualStyle};
use crate::screen::to_wide_null;
use crate::state::shortcut_badge;
use crate::ui::gdi::{
    create_ui_font, draw_centered_label, draw_modern_button, draw_rounded_panel, draw_stroked_rect,
    fill_solid_rect, to_win_rect,
};
use crate::ui::{
    OverlayToolbarButtonKind, OverlayToolbarLayout, UiRect, compute_dimension_badge_rect,
    compute_magnifier_loupe_rect, rgb_to_colorref, scale_for_dpi,
};

/// Renders the complete overlay frame into `ov.buffers.back_dc` and blits it atomically onto `hdc`.
///
/// # Arguments
/// * `hdc` - Live `WM_PAINT` device context.
/// * `ov` - Active overlay state and precomputed DIB surfaces.
///
/// # Returns
/// * `()` - Presents the composited overlay frame with zero flicker.
///
/// # Safety
/// * `hdc` must be an active paint DC from `BeginPaint`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is provided by `BeginPaint`.
/// unsafe { paint_overlay_frame(hdc, ov) };
/// ```
pub(super) unsafe fn paint_overlay_frame(hdc: HDC, ov: &ActiveOverlay) {
    let back_dc = ov.buffers.back_dc;
    let w = ov.buffers.width;
    let h = ov.buffers.height;

    // 1. Fast blit of pre-dimmed desktop background
    // SAFETY: `back_dc` and `dimmed_dc` are live DCs matching `(w, h)`.
    unsafe {
        BitBlt(back_dc, 0, 0, w, h, ov.buffers.dimmed_dc, 0, 0, SRCCOPY);
    }

    let (cur_lx, cur_ly) = ov.state.cursor();
    let cur_x = (cur_lx - ov.state.display().origin_x).round() as i32;
    let cur_y = (cur_ly - ov.state.display().origin_y).round() as i32;

    // 2. Bright selection cutout + cyan outline + 8 handles + dimension pill + floating toolbar
    let mut hovering_toolbar = false;
    if let Some(sel) = ov.selection_client_rect() {
        let sx = sel.x.clamp(0, w);
        let sy = sel.y.clamp(0, h);
        let sr = sel.right().clamp(0, w);
        let sb = sel.bottom().clamp(0, h);
        let sw = (sr - sx).max(0);
        let sh = (sb - sy).max(0);

        if sw > 0 && sh > 0 {
            // SAFETY: Blitting bright pixels only inside the active selection rectangle.
            unsafe {
                BitBlt(
                    back_dc,
                    sx,
                    sy,
                    sw,
                    sh,
                    ov.buffers.bright_dc,
                    sx,
                    sy,
                    SRCCOPY,
                );
            }

            let (mon_bounds, dpi) = ov.monitor_bounds_and_dpi_at(sx + sw / 2, sy + sh / 2);
            let accent = RgbaColor::rgb(41, 184, 255);
            let border_px = scale_for_dpi(2, dpi).max(1);
            // SAFETY: `back_dc` is a live offscreen DC.
            unsafe {
                draw_stroked_rect(back_dc, UiRect::new(sx, sy, sw, sh), border_px, accent);
            }

            // Eight corner & edge resize handles
            let hs = scale_for_dpi(8, dpi).max(6);
            let half = hs / 2;
            let mid_x = sx + sw / 2;
            let mid_y = sy + sh / 2;
            let anchors = [
                (sx, sy),
                (mid_x, sy),
                (sr, sy),
                (sr, mid_y),
                (sr, sb),
                (mid_x, sb),
                (sx, sb),
                (sx, mid_y),
            ];
            for (ax, ay) in anchors {
                let hr = UiRect::new(ax - half, ay - half, hs, hs);
                // SAFETY: `back_dc` is a live offscreen DC.
                unsafe {
                    fill_solid_rect(back_dc, hr, RgbaColor::white());
                    draw_stroked_rect(back_dc, hr, 1, accent);
                }
            }

            // Dimension badge pill ("W × H px")
            // SAFETY: `back_dc` is a live offscreen DC.
            unsafe {
                paint_dimension_badge(back_dc, UiRect::new(sx, sy, sw, sh), mon_bounds, dpi);
            }
        }

        // Floating action toolbar (shown once selection >= 4x4 and pointer is not dragging)
        if let Some((toolbar, dpi)) = ov.toolbar_layout() {
            hovering_toolbar = toolbar.contains_with_halo(cur_x, cur_y, dpi);
            // SAFETY: `back_dc` is a live offscreen DC.
            unsafe {
                paint_floating_toolbar(back_dc, &toolbar, ov.hovered_btn, ov.pressed_btn, dpi);
            }
        }
    }

    // 3. 9x9 Magnifier Loupe + live RGB/HEX color readout (hidden when hovering action bar)
    if !hovering_toolbar {
        let (mon_bounds, dpi) = ov.monitor_bounds_and_dpi_at(cur_x, cur_y);
        // SAFETY: `back_dc` is a live offscreen DC.
        unsafe {
            paint_magnifier_loupe(
                back_dc,
                &ov.framebuffer,
                cur_x,
                cur_y,
                mon_bounds,
                dpi,
                ov.copied_hex_hint.as_deref(),
            );
        }
    }

    // 4. Atomic blit to screen DC
    // SAFETY: `hdc` and `back_dc` are valid DCs covering `(w, h)`.
    unsafe {
        BitBlt(hdc, 0, 0, w, h, back_dc, 0, 0, SRCCOPY);
    }
}

/// Paints the frosted-light pixel dimension badge (`W × H px`) above the selection rectangle.
///
/// # Arguments
/// * `hdc` - Offscreen paint DC.
/// * `sel` - Selection rectangle in client pixels.
/// * `mon_bounds` - Containing monitor bounds in client pixels.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `()` - Draws badge onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI DC.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is a live back-buffer DC.
/// unsafe { paint_dimension_badge(hdc, sel, bounds, 96) };
/// ```
unsafe fn paint_dimension_badge(hdc: HDC, sel: UiRect, mon_bounds: UiRect, dpi: u32) {
    let label = format!("{} × {} px", sel.width, sel.height);
    let wide = to_wide_null(&label);
    let font = create_ui_font(scale_for_dpi(13, dpi), true, true);
    let mut sz = SIZE { cx: 80, cy: 16 };
    // SAFETY: Measuring text width/height with temporary font, restored & deleted below.
    unsafe {
        let old_font = SelectObject(hdc, font);
        GetTextExtentPoint32W(
            hdc,
            wide.as_ptr(),
            (wide.len().saturating_sub(1)) as i32,
            &mut sz,
        );
        SelectObject(hdc, old_font);
    }
    let pill = compute_dimension_badge_rect(sel, mon_bounds, sz.cx, sz.cy, dpi);
    // SAFETY: Drawing frosted-light badge pill and centered monospace text.
    unsafe {
        draw_rounded_panel(
            hdc,
            pill,
            scale_for_dpi(6, dpi),
            RgbaColor::rgb(247, 250, 252),
            RgbaColor::rgb(203, 213, 225),
        );
        draw_centered_label(hdc, pill, &label, font, RgbaColor::rgb(30, 36, 46));
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

/// Paints the macOS-matching floating action toolbar (`Edit`, `Copy`, `Stitch+`, `Save`, `|`, `Cancel`).
///
/// # Arguments
/// * `hdc` - Offscreen paint DC.
/// * `toolbar` - Computed floating toolbar layout.
/// * `hovered` - Currently hovered toolbar button, if any.
/// * `pressed` - Currently pressed toolbar button, if any.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `()` - Draws toolbar card, divider, and all 5 action buttons onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI DC.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is a live back-buffer DC.
/// unsafe { paint_floating_toolbar(hdc, &toolbar, hovered, pressed, dpi) };
/// ```
unsafe fn paint_floating_toolbar(
    hdc: HDC,
    toolbar: &OverlayToolbarLayout,
    hovered: Option<OverlayToolbarButtonKind>,
    pressed: Option<OverlayToolbarButtonKind>,
    dpi: u32,
) {
    let font = create_ui_font(scale_for_dpi(13, dpi), true, false);
    let shadow_margin = scale_for_dpi(12, dpi);
    let patch = toolbar.bar_rect.inset(-shadow_margin, -shadow_margin);

    // Composite anti-aliased frosted card & pills seamlessly over the underlying desktop patch
    // SAFETY: `hdc` is the live offscreen back-buffer DC.
    if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, patch.width, patch.height) } {
        // SAFETY: Copying underlying desktop pixels so soft shadow & rounded corners blend naturally.
        unsafe {
            BitBlt(
                dib.hdc(),
                0,
                0,
                patch.width,
                patch.height,
                hdc,
                patch.x,
                patch.y,
                SRCCOPY,
            );
        }

        let local_bar = UiRect::new(
            toolbar.bar_rect.x - patch.x,
            toolbar.bar_rect.y - patch.y,
            toolbar.bar_rect.width,
            toolbar.bar_rect.height,
        );
        let card_r = scale_for_dpi(10, dpi) as f32;
        let pill_r = scale_for_dpi(7, dpi) as f32;
        let div_pad = scale_for_dpi(9, dpi);

        let mut fgs = Vec::with_capacity(toolbar.buttons.len());
        {
            let mut surf = dib.surface();
            surf.draw_soft_shadow(local_bar, card_r, 6.0, 2.5, 34);
            surf.draw_rounded_rect(
                local_bar,
                card_r,
                RgbaColor::new(247, 250, 253, 246),
                Some((ModernPalette::CARD_BORDER, 1.0)),
            );
            surf.fill_rect(
                UiRect::new(
                    toolbar.divider_x - patch.x,
                    local_bar.y + div_pad,
                    1,
                    (local_bar.height - div_pad * 2).max(4),
                ),
                ModernPalette::DIVIDER,
            );
            for btn in &toolbar.buttons {
                let local_btn = UiRect::new(
                    btn.rect.x - patch.x,
                    btn.rect.y - patch.y,
                    btn.rect.width,
                    btn.rect.height,
                );
                let style = if btn.is_primary {
                    PillVisualStyle::Primary
                } else if btn.kind.is_destructive() {
                    PillVisualStyle::Destructive
                } else {
                    PillVisualStyle::Secondary
                };
                let fg = surf.draw_pill(
                    local_btn,
                    pill_r,
                    style,
                    hovered == Some(btn.kind),
                    pressed == Some(btn.kind),
                );
                fgs.push((local_btn, btn.kind.localized_label(), fg));
            }
        }

        // SAFETY: Rendering localized ClearType labels and blitting completed patch back onto `hdc`.
        unsafe {
            for (rc_btn, lbl, fg) in fgs {
                draw_centered_label(dib.hdc(), rc_btn, lbl, font, fg);
            }
            BitBlt(
                hdc,
                patch.x,
                patch.y,
                patch.width,
                patch.height,
                dib.hdc(),
                0,
                0,
                SRCCOPY,
            );
            if !font.is_null() {
                DeleteObject(font);
            }
        }
        return;
    }

    // GDI fallback if DIB allocation ever fails
    let card_bg = RgbaColor::rgb(247, 250, 252);
    let card_border = RgbaColor::rgb(190, 202, 218);
    let radius = scale_for_dpi(10, dpi);
    // SAFETY: Fallback GDI drawing onto `hdc`.
    unsafe {
        draw_rounded_panel(hdc, toolbar.bar_rect, radius, card_bg, card_border);
        for btn in &toolbar.buttons {
            draw_modern_button(
                hdc,
                btn.rect,
                btn.kind.localized_label(),
                font,
                btn.is_primary,
                pressed == Some(btn.kind),
                hovered == Some(btn.kind),
                btn.kind.is_destructive(),
                card_bg,
            );
        }
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

/// Paints the 9×9 zoomed magnifier loupe and live RGB/HEX color readout card near the cursor.
///
/// # Arguments
/// * `hdc` - Offscreen paint DC.
/// * `fb` - Captured full-desktop RGBA8 framebuffer.
/// * `cur_x` - Cursor X in overlay client pixels.
/// * `cur_y` - Cursor Y in overlay client pixels.
/// * `mon_bounds` - Containing monitor bounds in overlay client pixels.
/// * `dpi` - Effective monitor DPI.
/// * `copied_hint` - Optional `"Copied #RRGGBB"` confirmation string after pressing `C`.
///
/// # Returns
/// * `()` - Draws loupe card onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI DC.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// // SAFETY: `hdc` is a live back-buffer DC.
/// unsafe { paint_magnifier_loupe(hdc, &fb, 200, 200, bounds, 96, None) };
/// ```
unsafe fn paint_magnifier_loupe(
    hdc: HDC,
    fb: &RgbaImage,
    cur_x: i32,
    cur_y: i32,
    mon_bounds: UiRect,
    dpi: u32,
    copied_hint: Option<&str>,
) {
    let (card, grid_h) = compute_magnifier_loupe_rect(cur_x, cur_y, mon_bounds, dpi);
    let radius = scale_for_dpi(8, dpi);
    let card_bg = RgbaColor::rgb(247, 250, 252);
    let card_border = RgbaColor::rgb(185, 196, 212);

    let fb_w = fb.width() as i32;
    let fb_h = fb.height() as i32;
    let px_x = cur_x.clamp(0, (fb_w - 1).max(0));
    let px_y = cur_y.clamp(0, (fb_h - 1).max(0));

    // SAFETY: Drawing loupe card background and 9x9 zoomed pixel grid.
    unsafe {
        draw_rounded_panel(hdc, card, radius, card_bg, card_border);
    }

    let grid_inset = 2;
    let gx = card.x + grid_inset;
    let gy = card.y + grid_inset;
    let gw = (card.width - grid_inset * 2).max(9);
    let gh = (grid_h - grid_inset).max(9);
    let cell_w = gw / 9;
    let cell_h = gh / 9;
    let half = 4i32;

    for dy in -half..=half {
        for dx in -half..=half {
            let sx = (px_x + dx).clamp(0, (fb_w - 1).max(0)) as u32;
            let sy = (px_y + dy).clamp(0, (fb_h - 1).max(0)) as u32;
            let color = fb.pixel(sx, sy).unwrap_or(RgbaColor::black());
            let cell_rect = UiRect::new(
                gx + (dx + half) * cell_w,
                gy + (dy + half) * cell_h,
                cell_w,
                cell_h,
            );
            // SAFETY: `hdc` is a live offscreen DC.
            unsafe { fill_solid_rect(hdc, cell_rect, color) };
        }
    }

    // Center pixel crosshair highlight + horizontal divider
    let center_rect = UiRect::new(gx + half * cell_w, gy + half * cell_h, cell_w, cell_h);
    let center_color = fb
        .pixel(px_x as u32, px_y as u32)
        .unwrap_or(RgbaColor::black());
    let copy_badge = shortcut_badge(ShortcutAction::OverlayCopyColor);
    let hex_line = copied_hint.map_or_else(
        || {
            format!(
                "#{:02X}{:02X}{:02X} [{}]",
                center_color.r, center_color.g, center_color.b, copy_badge
            )
        },
        ToString::to_string,
    );
    let rgb_line = format!(
        "RGB({},{},{})",
        center_color.r, center_color.g, center_color.b
    );

    let hex_font = create_ui_font(scale_for_dpi(11, dpi), true, true);
    let rgb_font = create_ui_font(scale_for_dpi(10, dpi), false, true);

    // SAFETY: Drawing crosshair, separator, color swatch, and monospace HEX/RGB readouts.
    unsafe {
        draw_stroked_rect(
            hdc,
            center_rect,
            scale_for_dpi(2, dpi).max(1),
            RgbaColor::rgb(20, 128, 250),
        );
        fill_solid_rect(
            hdc,
            UiRect::new(card.x + 1, card.y + grid_h, card.width - 2, 1),
            RgbaColor::rgb(212, 220, 232),
        );

        let sw = scale_for_dpi(10, dpi);
        let swatch = UiRect::new(
            card.x + scale_for_dpi(8, dpi),
            card.y + grid_h + scale_for_dpi(7, dpi),
            sw,
            sw,
        );
        draw_rounded_panel(hdc, swatch, 2, center_color, RgbaColor::rgb(120, 132, 148));

        SetBkMode(hdc, TRANSPARENT as i32);

        let old_f = SelectObject(hdc, hex_font);
        SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(24, 30, 40)));
        let w_hex = to_wide_null(&hex_line);
        let mut rc_hex = to_win_rect(UiRect::new(
            swatch.right() + scale_for_dpi(5, dpi),
            card.y + grid_h + scale_for_dpi(4, dpi),
            (card.right() - swatch.right() - scale_for_dpi(8, dpi)).max(1),
            scale_for_dpi(18, dpi),
        ));
        DrawTextW(
            hdc,
            w_hex.as_ptr(),
            (w_hex.len().saturating_sub(1)) as i32,
            &mut rc_hex,
            DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
        );

        SelectObject(hdc, rgb_font);
        SetTextColor(hdc, rgb_to_colorref(RgbaColor::rgb(86, 96, 110)));
        let w_rgb = to_wide_null(&rgb_line);
        let mut rc_rgb = to_win_rect(UiRect::new(
            card.x + scale_for_dpi(8, dpi),
            card.y + grid_h + scale_for_dpi(24, dpi),
            (card.width - scale_for_dpi(12, dpi)).max(1),
            scale_for_dpi(18, dpi),
        ));
        DrawTextW(
            hdc,
            w_rgb.as_ptr(),
            (w_rgb.len().saturating_sub(1)) as i32,
            &mut rc_rgb,
            DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
        );

        SelectObject(hdc, old_f);
        if !hex_font.is_null() {
            DeleteObject(hex_font);
        }
        if !rgb_font.is_null() {
            DeleteObject(rgb_font);
        }
    }
}

/// Selects the appropriate native Win32 cursor shape for the current overlay pointer position.
///
/// # Arguments
/// * `client_x` - Cursor X in overlay client coordinates.
/// * `client_y` - Cursor Y in overlay client coordinates.
///
/// # Returns
/// * `()` - Updates active Win32 cursor via `SetCursor`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// update_overlay_cursor(400, 300);
/// ```
pub(super) fn update_overlay_cursor(client_x: i32, client_y: i32) {
    let cursor_res = CURRENT_OVERLAY.with(|slot| {
        let guard = slot.borrow();
        let Some(ov) = guard.as_ref() else {
            return IDC_CROSS;
        };
        if let Some((toolbar, _)) = ov.toolbar_layout() {
            if toolbar.hit_test(client_x, client_y).is_some() {
                return IDC_HAND;
            }
            if toolbar.bar_rect.contains(client_x, client_y) {
                return IDC_ARROW;
            }
        }
        let (_, dpi) = ov.monitor_bounds_and_dpi_at(client_x, client_y);
        let tol = f64::from(scale_for_dpi(10, dpi));
        let lx = ov.state.display().origin_x + f64::from(client_x);
        let ly = ov.state.display().origin_y + f64::from(client_y);
        match ov.state.hit_test_handle(lx, ly, tol) {
            ResizeHandle::TopLeft | ResizeHandle::BottomRight => IDC_SIZENWSE,
            ResizeHandle::TopRight | ResizeHandle::BottomLeft => IDC_SIZENESW,
            ResizeHandle::Top | ResizeHandle::Bottom => IDC_SIZENS,
            ResizeHandle::Left | ResizeHandle::Right => IDC_SIZEWE,
            ResizeHandle::Move => IDC_SIZEALL,
            ResizeHandle::None => IDC_CROSS,
        }
    });
    // SAFETY: Loading standard system cursor resource and setting it on the current thread.
    unsafe {
        let hcur = LoadCursorW(ptr::null_mut(), cursor_res);
        if !hcur.is_null() {
            SetCursor(hcur);
        }
    }
}
