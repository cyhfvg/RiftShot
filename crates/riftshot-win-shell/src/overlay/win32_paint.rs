//! Flicker-free `DESIGN.md` Win32 overlay frame compositor, frosted full-pill action bar, dimension badge, and 9×9 magnifier loupe.

use std::ptr;

use riftshot_core::capture_math::ResizeHandle;
use riftshot_core::image_buf::RgbaColor;
use riftshot_core::settings::ShortcutAction;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::{
    BitBlt, CreatePen, CreateSolidBrush, DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DeleteObject,
    DrawTextW, Ellipse, GetTextExtentPoint32W, HDC, PS_SOLID, SRCCOPY, SelectObject, SetBkMode,
    SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    IDC_ARROW, IDC_CROSS, IDC_HAND, IDC_SIZEALL, IDC_SIZENESW, IDC_SIZENS, IDC_SIZENWSE,
    IDC_SIZEWE, LoadCursorW, SetCursor,
};

use super::win32::CURRENT_OVERLAY;
use super::win32_buffers::{ActiveOverlay, OverlayGdiBuffers};
use crate::modern_ui::win32::OffscreenDib;
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::screen::to_wide_null;
use crate::state::shortcut_badge;
use crate::ui::gdi::{
    UiFontWeight, create_ui_font_weighted, draw_centered_label, draw_stroked_rect, fill_solid_rect,
    to_win_rect,
};
use crate::ui::{
    OverlayToolbarButtonKind, OverlayToolbarLayout, UiRect, compute_dimension_badge_rect,
    compute_magnifier_loupe_rect, rgb_to_colorref, scale_for_dpi,
};

/// Renders the complete `DESIGN.md` overlay frame into `ov.buffers.back_dc` and blits it atomically onto `hdc`.
///
/// Uses `#2997ff` (`PRIMARY_ON_DARK`) selection outline with circular white resize handles, a
/// zero-shadow full-pill frosted Parchment dimension badge and floating HUD toolbar with `scale(0.95)`
/// press feedback, and a flat `#ffffff` `11px` 9×9 magnifier loupe card.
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

    // 1. Fast blit of pre-dimmed desktop background (`#000000` dim mask)
    // SAFETY: `back_dc` and `dimmed_dc` are live DCs matching `(w, h)`.
    unsafe {
        BitBlt(back_dc, 0, 0, w, h, ov.buffers.dimmed_dc, 0, 0, SRCCOPY);
    }

    let (cur_lx, cur_ly) = ov.state.cursor();
    let cur_x = (cur_lx - ov.state.display().origin_x).round() as i32;
    let cur_y = (cur_ly - ov.state.display().origin_y).round() as i32;

    // 2. Bright selection cutout + `#2997ff` outline + 8 circular handles + dimension pill + floating toolbar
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
            let accent = DesignTokens::PRIMARY_ON_DARK;
            let border_px = scale_for_dpi(2, dpi).max(1);
            // SAFETY: `back_dc` is a live offscreen DC.
            unsafe {
                draw_stroked_rect(back_dc, UiRect::new(sx, sy, sw, sh), border_px, accent);
            }

            // Eight circular corner & edge resize handles (`#ffffff` fill + `#2997ff` stroke)
            let hs = scale_for_dpi(10, dpi).max(8);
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
            // SAFETY: Drawing circular resize handles with GDI pen & brush, cleaned up immediately.
            unsafe {
                let brush = CreateSolidBrush(rgb_to_colorref(DesignTokens::CANVAS));
                let pen = CreatePen(
                    PS_SOLID,
                    scale_for_dpi(1, dpi).max(1),
                    rgb_to_colorref(accent),
                );
                let old_b = SelectObject(back_dc, brush);
                let old_p = SelectObject(back_dc, pen);
                for (ax, ay) in anchors {
                    Ellipse(back_dc, ax - half, ay - half, ax + half, ay + half);
                }
                SelectObject(back_dc, old_b);
                SelectObject(back_dc, old_p);
                if !brush.is_null() {
                    DeleteObject(brush);
                }
                if !pen.is_null() {
                    DeleteObject(pen);
                }
            }

            // Full-pill frosted Parchment dimension badge ("W × H px")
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
                &ov.buffers,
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

/// Paints the zero-shadow full-pill frosted Parchment pixel dimension badge (`W × H px`) above the selection.
///
/// # Arguments
/// * `hdc` - Offscreen paint DC.
/// * `sel` - Selection rectangle in client pixels.
/// * `mon_bounds` - Containing monitor bounds in client pixels.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `()` - Draws full-pill anti-aliased badge onto `hdc`.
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
    let font = create_ui_font_weighted(scale_for_dpi(12, dpi), UiFontWeight::Semibold, true);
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
    // SAFETY: Compositing anti-aliased full-pill frosted Parchment badge over underlying pixels.
    if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, pill.width, pill.height) } {
        // SAFETY: Reading background pixels under `pill` for clean frosted blending.
        unsafe {
            BitBlt(
                dib.hdc(),
                0,
                0,
                pill.width,
                pill.height,
                hdc,
                pill.x,
                pill.y,
                SRCCOPY,
            );
        }
        let local = UiRect::new(0, 0, pill.width, pill.height);
        {
            let mut surf = dib.surface();
            surf.draw_rounded_rect(
                local,
                DesignRadius::pill_radius(local.height),
                DesignTokens::CANVAS_PARCHMENT_FROSTED,
                Some((DesignTokens::HAIRLINE_TRANSLUCENT, 1.0)),
            );
        }
        // SAFETY: Drawing ClearType monospace text and blitting completed pill onto `hdc`.
        unsafe {
            draw_centered_label(dib.hdc(), local, &label, font, DesignTokens::INK);
            BitBlt(
                hdc,
                pill.x,
                pill.y,
                pill.width,
                pill.height,
                dib.hdc(),
                0,
                0,
                SRCCOPY,
            );
        }
    }
    // SAFETY: Cleaning up temporary font handle.
    unsafe {
        if !font.is_null() {
            DeleteObject(font);
        }
    }
}

/// Paints the zero-shadow concentric full-pill frosted Parchment floating action bar (`Edit`, `Copy`, `Stitch+`, `Save`, `|`, `Cancel`).
///
/// # Arguments
/// * `hdc` - Offscreen paint DC.
/// * `toolbar` - Computed floating toolbar layout.
/// * `_hovered` - Currently hovered toolbar button (unused for color flash per `DESIGN.md`; cursor handled by `update_overlay_cursor`).
/// * `pressed` - Currently pressed toolbar button (receives `scale(0.95)` shrink).
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `()` - Draws frosted full-pill toolbar, hairline divider, and all 5 action buttons onto `hdc`.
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
    _hovered: Option<OverlayToolbarButtonKind>,
    pressed: Option<OverlayToolbarButtonKind>,
    dpi: u32,
) {
    let font_regular =
        create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let font_semi = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);
    let patch = toolbar.bar_rect.inset(-2, -2);

    // SAFETY: `hdc` is the live offscreen back-buffer DC.
    if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, patch.width, patch.height) } {
        // SAFETY: Copying underlying desktop pixels so translucent frosted Parchment blends cleanly.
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
        let div_pad = scale_for_dpi(9, dpi);

        let mut fgs = Vec::with_capacity(toolbar.buttons.len());
        {
            let mut surf = dib.surface();
            // Zero-shadow frosted Parchment full-pill HUD bar (`rgba(245,245,247,0.80)` + `1px rgba(0,0,0,0.08)`)
            surf.draw_rounded_rect(
                local_bar,
                DesignRadius::pill_radius(local_bar.height),
                DesignTokens::CANVAS_PARCHMENT_FROSTED,
                Some((DesignTokens::HAIRLINE_TRANSLUCENT, 1.0)),
            );
            surf.fill_rect(
                UiRect::new(
                    toolbar.divider_x - patch.x,
                    local_bar.y + div_pad,
                    1,
                    (local_bar.height - div_pad * 2).max(4),
                ),
                DesignTokens::HAIRLINE,
            );
            for btn in &toolbar.buttons {
                let local_btn = UiRect::new(
                    btn.rect.x - patch.x,
                    btn.rect.y - patch.y,
                    btn.rect.width,
                    btn.rect.height,
                );
                let style = if btn.is_primary {
                    ButtonVisualStyle::Primary
                } else if btn.kind.is_destructive() {
                    ButtonVisualStyle::PearlCapsule
                } else {
                    ButtonVisualStyle::OptionChip { selected: false }
                };
                let fg = surf.draw_button(local_btn, dpi, style, pressed == Some(btn.kind));
                fgs.push((local_btn, btn.kind.localized_label(), btn.is_primary, fg));
            }
        }

        // SAFETY: Rendering localized ClearType labels and blitting completed patch back onto `hdc`.
        unsafe {
            for (rc_btn, lbl, is_primary, fg) in fgs {
                let f = if is_primary { font_semi } else { font_regular };
                draw_centered_label(dib.hdc(), rc_btn, lbl, f, fg);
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
        }
    }

    // SAFETY: Releasing temporary GDI fonts.
    unsafe {
        if !font_regular.is_null() {
            DeleteObject(font_regular);
        }
        if !font_semi.is_null() {
            DeleteObject(font_semi);
        }
    }
}

/// Paints the flat `DESIGN.md` `#ffffff` (`11px` radius, zero shadow) 9×9 zoomed magnifier loupe and live HEX/RGB readout card.
///
/// # Arguments
/// * `hdc` - Offscreen paint DC.
/// * `pixels` - Captured desktop pixels stored in the bright overlay DIB.
/// * `cur_x` - Cursor X in overlay client pixels.
/// * `cur_y` - Cursor Y in overlay client pixels.
/// * `mon_bounds` - Containing monitor bounds in overlay client pixels.
/// * `dpi` - Effective monitor DPI.
/// * `copied_hint` - Optional `"Copied #RRGGBB"` confirmation string after pressing `C`.
///
/// # Returns
/// * `()` - Draws zero-shadow loupe card onto `hdc`.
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
    pixels: &OverlayGdiBuffers,
    cur_x: i32,
    cur_y: i32,
    mon_bounds: UiRect,
    dpi: u32,
    copied_hint: Option<&str>,
) {
    let (card, grid_h) = compute_magnifier_loupe_rect(cur_x, cur_y, mon_bounds, dpi);
    let fb_w = pixels.width;
    let fb_h = pixels.height;
    let px_x = cur_x.clamp(0, (fb_w - 1).max(0));
    let px_y = cur_y.clamp(0, (fb_h - 1).max(0));
    let center_color = pixels.rgba_at(px_x, px_y).unwrap_or(RgbaColor::black());

    // SAFETY: Compositing anti-aliased `11px` Pure White loupe card over underlying overlay pixels.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, card.width, card.height) }) else {
        return;
    };
    // SAFETY: Copying background behind rounded corners so alpha edges composite cleanly.
    unsafe {
        BitBlt(
            dib.hdc(),
            0,
            0,
            card.width,
            card.height,
            hdc,
            card.x,
            card.y,
            SRCCOPY,
        );
    }

    let local_card = UiRect::new(0, 0, card.width, card.height);
    let grid_inset = scale_for_dpi(3, dpi).max(2);
    let gx = grid_inset;
    let gy = grid_inset;
    let gw = (card.width - grid_inset * 2).max(9);
    let gh = (grid_h - grid_inset).max(9);
    let cell_w = gw / 9;
    let cell_h = gh / 9;
    let half = 4i32;

    let sw = scale_for_dpi(12, dpi);
    let swatch = UiRect::new(
        scale_for_dpi(8, dpi),
        grid_h + scale_for_dpi(6, dpi),
        sw,
        sw,
    );

    {
        let mut surf = dib.surface();
        surf.draw_rounded_rect(
            local_card,
            scale_for_dpi(DesignRadius::MD, dpi) as f32,
            DesignTokens::CANVAS,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );
        // 1px hairline divider between zoomed pixel grid and HEX/RGB readout footer
        surf.fill_rect(
            UiRect::new(1, grid_h, (card.width - 2).max(1), 1),
            DesignTokens::HAIRLINE,
        );
        // 5px (`DesignRadius::XS`) color swatch chip
        surf.draw_rounded_rect(
            swatch,
            scale_for_dpi(DesignRadius::XS, dpi) as f32,
            center_color,
            Some((DesignTokens::HAIRLINE, 1.0)),
        );
    }

    let dc = dib.hdc();
    for dy in -half..=half {
        for dx in -half..=half {
            let sx = (px_x + dx).clamp(0, (fb_w - 1).max(0)) as u32;
            let sy = (px_y + dy).clamp(0, (fb_h - 1).max(0)) as u32;
            let color = pixels
                .rgba_at(sx as i32, sy as i32)
                .unwrap_or(RgbaColor::black());
            let cell_rect = UiRect::new(
                gx + (dx + half) * cell_w,
                gy + (dy + half) * cell_h,
                cell_w,
                cell_h,
            );
            // SAFETY: `dc` is our live offscreen DIB DC.
            unsafe { fill_solid_rect(dc, cell_rect, color) };
        }
    }

    let center_rect = UiRect::new(gx + half * cell_w, gy + half * cell_h, cell_w, cell_h);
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

    let hex_font = create_ui_font_weighted(scale_for_dpi(12, dpi), UiFontWeight::Semibold, true);
    let rgb_font = create_ui_font_weighted(scale_for_dpi(10, dpi), UiFontWeight::Regular, true);

    // SAFETY: Drawing center crosshair (`#2997ff` + inner `#ffffff`), HEX/RGB labels, and presenting onto `hdc`.
    unsafe {
        draw_stroked_rect(
            dc,
            center_rect,
            scale_for_dpi(2, dpi).max(1),
            DesignTokens::PRIMARY_ON_DARK,
        );
        draw_stroked_rect(dc, center_rect.inset(2, 2), 1, DesignTokens::CANVAS);

        SetBkMode(dc, TRANSPARENT as i32);

        let old_f = SelectObject(dc, hex_font);
        SetTextColor(dc, rgb_to_colorref(DesignTokens::INK));
        let w_hex = to_wide_null(&hex_line);
        let mut rc_hex = to_win_rect(UiRect::new(
            swatch.right() + scale_for_dpi(6, dpi),
            grid_h + scale_for_dpi(4, dpi),
            (card.width - swatch.right() - scale_for_dpi(10, dpi)).max(1),
            scale_for_dpi(18, dpi),
        ));
        DrawTextW(
            dc,
            w_hex.as_ptr(),
            (w_hex.len().saturating_sub(1)) as i32,
            &mut rc_hex,
            DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
        );

        SelectObject(dc, rgb_font);
        SetTextColor(dc, rgb_to_colorref(DesignTokens::INK_MUTED_48));
        let w_rgb = to_wide_null(&rgb_line);
        let mut rc_rgb = to_win_rect(UiRect::new(
            scale_for_dpi(8, dpi),
            grid_h + scale_for_dpi(24, dpi),
            (card.width - scale_for_dpi(12, dpi)).max(1),
            scale_for_dpi(18, dpi),
        ));
        DrawTextW(
            dc,
            w_rgb.as_ptr(),
            (w_rgb.len().saturating_sub(1)) as i32,
            &mut rc_rgb,
            DT_LEFT | DT_SINGLELINE | DT_NOPREFIX,
        );

        SelectObject(dc, old_f);
        if !hex_font.is_null() {
            DeleteObject(hex_font);
        }
        if !rgb_font.is_null() {
            DeleteObject(rgb_font);
        }

        BitBlt(
            hdc,
            card.x,
            card.y,
            card.width,
            card.height,
            dc,
            0,
            0,
            SRCCOPY,
        );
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
            ResizeHandle::LineStart | ResizeHandle::LineEnd => IDC_SIZEALL,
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
