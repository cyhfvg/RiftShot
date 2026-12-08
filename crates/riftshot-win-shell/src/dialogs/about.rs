//! Modern Windows About `RiftShot` window (Name, Version, localized Slogan, Author, Repository).

use std::cell::RefCell;
use std::ptr;

use anyhow::{Result, anyhow};
use riftshot_core::image_buf::RgbaImage;
use riftshot_core::settings::AboutMetadata;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, DT_CENTER, DT_NOPREFIX, DT_WORDBREAK, DeleteObject, DrawTextW, EndPaint, HFONT,
    InvalidateRect, PAINTSTRUCT, SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{VK_ESCAPE, VK_RETURN};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, IDC_ARROW, IsIconic, IsWindow,
    LoadCursorW, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow, SetWindowTextW,
    ShowWindow, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WNDCLASSW, WS_CAPTION, WS_OVERLAPPED, WS_SYSMENU,
};

use crate::icons::load_icon_rgba;
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::win32::{
    OffscreenDib, WM_MOUSELEAVE_MSG, apply_modern_window_chrome, draw_left_label,
    set_interactive_cursor, track_mouse_leave,
};
use crate::modern_ui::{ButtonVisualStyle, DesignRadius, DesignTokens};
use crate::screen::to_wide_null;
use crate::state::{current_settings, wtr};
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted,
    draw_centered_display_label, draw_centered_label, get_window_dpi, show_error_box, to_win_rect,
};
use crate::ui::{UiRect, estimate_pill_width_96, rgb_to_colorref, scale_for_dpi};

#[derive(Clone, Copy, PartialEq, Eq)]
enum AboutHitTarget {
    RepoLink,
    CheckUpdates,
    CloseButton,
}

struct AboutWindowState {
    hwnd: HWND,
    dpi: u32,
    hero_icon: Option<RgbaImage>,
    title_font: HFONT,
    sub_font: HFONT,
    body_font: HFONT,
    bold_font: HFONT,
    hovered: Option<AboutHitTarget>,
    pressed: Option<AboutHitTarget>,
    repo_rect: UiRect,
    update_rect: UiRect,
    close_rect: UiRect,
}

thread_local! {
    static ABOUT_WIN: RefCell<Option<AboutWindowState>> = const { RefCell::new(None) };
}

/// Opens or brings to front the modern About `RiftShot` window.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once visible and focused.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// show_about_window()?;
/// ```
pub fn show_about_window() -> Result<()> {
    let existing = ABOUT_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(hwnd) = existing {
        // SAFETY: Validating live window handle before restoring/focusing.
        if unsafe { IsWindow(hwnd) } != 0 {
            refresh_about_if_open();
            // SAFETY: Bringing existing About window to foreground.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                SetForegroundWindow(hwnd);
            }
            return Ok(());
        }
    }

    // SAFETY: Current module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let cls = to_wide_null("RiftShotModernAboutClass");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(about_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: hinstance,
        hIcon: ptr::null_mut(),
        // SAFETY: Standard arrow cursor.
        hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
        hbrBackground: ptr::null_mut(),
        lpszMenuName: ptr::null(),
        lpszClassName: cls.as_ptr(),
    };
    // SAFETY: Valid `WNDCLASSW`.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null(wtr("about.window_title"));
    // SAFETY: Creating fixed-size modern About window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            100,
            100,
            440,
            340,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed for About window"));
    }

    // SAFETY: Querying DPI, attaching app icons, rounding corners, and centering.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let win_w = scale_for_dpi(468, dpi);
    let win_h = scale_for_dpi(436, dpi);
    // SAFETY: `hwnd` is a newly created valid window handle on this UI thread.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
    }

    let icon_px = scale_for_dpi(84, dpi).clamp(32, 256) as u32;
    let hero_icon = load_icon_rgba(icon_px).ok();
    let title_font = create_ui_font_weighted(scale_for_dpi(34, dpi), UiFontWeight::Semibold, false);
    let sub_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let body_font = create_ui_font_weighted(scale_for_dpi(17, dpi), UiFontWeight::Regular, false);
    let bold_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);

    ABOUT_WIN.with(|slot| {
        *slot.borrow_mut() = Some(AboutWindowState {
            hwnd,
            dpi,
            hero_icon,
            title_font,
            sub_font,
            body_font,
            bold_font,
            hovered: None,
            pressed: None,
            repo_rect: UiRect::default(),
            update_rect: UiRect::default(),
            close_rect: UiRect::default(),
        });
    });

    // SAFETY: Presenting and focusing About window.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// Refreshes the About window caption and repaints localized fields if currently open.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Updates title and schedules repaint.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// refresh_about_if_open();
/// ```
pub fn refresh_about_if_open() {
    let hwnd = ABOUT_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = hwnd {
        // SAFETY: Checking live window handle before updating title & repainting.
        unsafe {
            if IsWindow(h) != 0 {
                let t = to_wide_null(wtr("about.window_title"));
                SetWindowTextW(h, t.as_ptr());
                InvalidateRect(h, ptr::null(), 0);
            }
        }
    }
}

/// Destroys the About window and frees its GDI fonts on shutdown.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Releases window and font handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// destroy_about_window();
/// ```
pub fn destroy_about_window() {
    let state = ABOUT_WIN.with(|slot| slot.borrow_mut().take());
    if let Some(s) = state {
        // SAFETY: Destroying owned window and GDI fonts.
        unsafe {
            if IsWindow(s.hwnd) != 0 {
                DestroyWindow(s.hwnd);
            }
            for f in [s.title_font, s.sub_font, s.body_font, s.bold_font] {
                if !f.is_null() {
                    DeleteObject(f);
                }
            }
        }
    }
}

/// Opens the repository URL in the default browser on Windows via `ShellExecuteW`.
///
/// # Arguments
/// * `hwnd` - Owner window handle.
/// * `url` - Target HTTPS URL string.
///
/// # Returns
/// * `()` - Delegates URL launch to the Windows shell.
///
/// # Errors / Exceptions
/// * None. Shell launch errors are ignored cleanly by the OS shell.
///
/// # Examples
/// ```ignore
/// open_url_in_browser(hwnd, "https://github.com/cyhfvg/RiftShot");
/// ```
fn open_url_in_browser(hwnd: HWND, url: &str) {
    let op = to_wide_null("open");
    let target = to_wide_null(url);
    // SAFETY: Valid NUL-terminated UTF-16 verb and URL strings.
    unsafe {
        ShellExecuteW(
            hwnd,
            op.as_ptr(),
            target.as_ptr(),
            ptr::null(),
            ptr::null(),
            SW_SHOW,
        );
    }
}

/// Win32 window procedure for the modern About `RiftShot` window.
///
/// # Arguments
/// * `hwnd` - About window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message result code.
///
/// # Safety
/// * Invoked by the Win32 window manager on the owning UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(about_wnd_proc);
/// ```
unsafe extern "system" fn about_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let on_hit =
                ABOUT_WIN.with(|slot| slot.borrow().as_ref().is_some_and(|s| s.hovered.is_some()));
            // SAFETY: Updating cursor inside client area.
            unsafe { set_interactive_cursor(on_hit) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = ABOUT_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let hit = if s.repo_rect.contains(mx, my) {
                    Some(AboutHitTarget::RepoLink)
                } else if s.update_rect.contains(mx, my) {
                    Some(AboutHitTarget::CheckUpdates)
                } else if s.close_rect.contains(mx, my) {
                    Some(AboutHitTarget::CloseButton)
                } else {
                    None
                };
                if s.hovered != hit {
                    s.hovered = hit;
                    true
                } else {
                    false
                }
            });
            if changed {
                // SAFETY: Repainting hover state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = ABOUT_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                if let Some(s) = guard.as_mut()
                    && (s.hovered.is_some() || s.pressed.is_some())
                {
                    s.hovered = None;
                    s.pressed = None;
                    return true;
                }
                false
            });
            if changed {
                // SAFETY: Repainting.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            let changed = ABOUT_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                s.pressed = s.hovered;
                s.pressed.is_some()
            });
            if changed {
                // SAFETY: Repainting press state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let action = ABOUT_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let s = guard.as_mut()?;
                let p = s.pressed.take()?;
                (s.hovered == Some(p)).then_some(p)
            });
            // SAFETY: Repainting button release.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            match action {
                Some(AboutHitTarget::RepoLink) => {
                    let meta = AboutMetadata::localized(&current_settings().language);
                    open_url_in_browser(hwnd, &meta.repository);
                }
                Some(AboutHitTarget::CheckUpdates) => {
                    if let Err(err) = super::update_win::show_update_window() {
                        // SAFETY: `hwnd` is the live About window.
                        unsafe { show_error_box(hwnd, &err.to_string()) };
                    }
                }
                Some(AboutHitTarget::CloseButton) => {
                    // SAFETY: Hiding reusable About window.
                    unsafe { ShowWindow(hwnd, SW_HIDE) };
                }
                None => {}
            }
            0
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            if vk == VK_ESCAPE || vk == VK_RETURN {
                // SAFETY: Hiding reusable About window.
                unsafe { ShowWindow(hwnd, SW_HIDE) };
            }
            0
        }
        WM_CLOSE => {
            // SAFETY: Hiding reusable About window without destroying main tray loop.
            unsafe { ShowWindow(hwnd, SW_HIDE) };
            0
        }
        WM_PAINT => {
            // SAFETY: `PAINTSTRUCT` is valid when zero-initialized.
            let mut ps: PAINTSTRUCT = unsafe { std::mem::zeroed() };
            // SAFETY: Paired with `EndPaint`.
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

            let cfg = current_settings();
            let meta = AboutMetadata::localized(&cfg.language);

            ABOUT_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return;
                };
                let dpi = s.dpi;
                let pad = scale_for_dpi(24, dpi);
                let icon_h = s
                    .hero_icon
                    .as_ref()
                    .map_or(scale_for_dpi(84, dpi), |i| i.height() as i32);
                let icon_w = s
                    .hero_icon
                    .as_ref()
                    .map_or(scale_for_dpi(84, dpi), |i| i.width() as i32);
                let icon_x = (cw - icon_w) / 2;
                let icon_y = scale_for_dpi(24, dpi);

                let name_rc = UiRect::new(
                    pad,
                    icon_y + icon_h + scale_for_dpi(12, dpi),
                    cw - pad * 2,
                    scale_for_dpi(40, dpi),
                );
                let ver_rc = UiRect::new(
                    pad,
                    name_rc.bottom() + scale_for_dpi(2, dpi),
                    cw - pad * 2,
                    scale_for_dpi(20, dpi),
                );
                let slogan_rc = UiRect::new(
                    pad,
                    ver_rc.bottom() + scale_for_dpi(10, dpi),
                    cw - pad * 2,
                    scale_for_dpi(48, dpi),
                );
                let hero_bottom = slogan_rc.bottom() + scale_for_dpi(16, dpi);
                let hero_tile = UiRect::new(0, 0, cw, hero_bottom);
                let footer_tile = UiRect::new(0, hero_bottom, cw, (ch - hero_bottom).max(1));

                let card_y = hero_bottom + scale_for_dpi(16, dpi);
                let row_h = scale_for_dpi(34, dpi);
                let card_rc =
                    UiRect::new(pad, card_y, cw - pad * 2, row_h * 2 + scale_for_dpi(8, dpi));

                let btn_w = scale_for_dpi(estimate_pill_width_96(wtr("about.close"), 28, 96), dpi);
                let update_w = scale_for_dpi(
                    estimate_pill_width_96(wtr("menu.check_updates"), 28, 124),
                    dpi,
                );
                let btn_h = scale_for_dpi(34, dpi);
                let btn_gap = scale_for_dpi(10, dpi);
                let btn_y = (ch - scale_for_dpi(20, dpi) - btn_h)
                    .max(card_rc.bottom() + scale_for_dpi(14, dpi));
                let total_w = update_w + btn_gap + btn_w;
                let btn_start_x = (cw - total_w) / 2;
                let update_rc = UiRect::new(btn_start_x, btn_y, update_w, btn_h);
                let close_rc = UiRect::new(btn_start_x + update_w + btn_gap, btn_y, btn_w, btn_h);

                let lbl_col_w = scale_for_dpi(96, dpi);
                let author_lbl_rc = UiRect::new(
                    card_rc.x + scale_for_dpi(16, dpi),
                    card_rc.y + scale_for_dpi(4, dpi),
                    lbl_col_w,
                    row_h,
                );
                let author_val_rc = UiRect::new(
                    author_lbl_rc.right() + scale_for_dpi(6, dpi),
                    author_lbl_rc.y,
                    (card_rc.right() - author_lbl_rc.right() - scale_for_dpi(18, dpi)).max(10),
                    row_h,
                );
                let repo_lbl_rc =
                    UiRect::new(author_lbl_rc.x, author_lbl_rc.bottom(), lbl_col_w, row_h);
                let repo_val_rc =
                    UiRect::new(author_val_rc.x, repo_lbl_rc.y, author_val_rc.width, row_h);

                s.repo_rect = repo_val_rc;
                s.update_rect = update_rc;
                s.close_rect = close_rc;

                // SAFETY: Offscreen 32bpp DIB rendering.
                if let Some(mut dib) = unsafe { OffscreenDib::create(hdc, cw, ch) } {
                    let (update_fg, close_fg) = {
                        let mut surf = dib.surface();
                        // Alternating `product-tile-light` (`#ffffff`) -> `product-tile-parchment` (`#f5f5f7`)
                        surf.fill_rect(hero_tile, DesignTokens::CANVAS);
                        surf.fill_rect(footer_tile, DesignTokens::CANVAS_PARCHMENT);
                        if let Some(ref icon_img) = s.hero_icon {
                            let icon_rc = UiRect::new(icon_x, icon_y, icon_w, icon_h);
                            surf.draw_product_shadow(
                                icon_rc,
                                scale_for_dpi(DesignRadius::LG, dpi) as f32,
                                dpi,
                            );
                            surf.blit_rgba(icon_x, icon_y, icon_img);
                        }
                        surf.draw_utility_card(
                            card_rc,
                            scale_for_dpi(DesignRadius::LG, dpi) as f32,
                        );
                        surf.fill_rect(
                            UiRect::new(
                                card_rc.x + scale_for_dpi(16, dpi),
                                author_lbl_rc.bottom(),
                                (card_rc.width - scale_for_dpi(32, dpi)).max(1),
                                1,
                            ),
                            DesignTokens::DIVIDER_SOFT,
                        );
                        let update_fg = surf.draw_button(
                            update_rc,
                            dpi,
                            ButtonVisualStyle::SecondaryPill,
                            s.pressed == Some(AboutHitTarget::CheckUpdates),
                        );
                        let close_fg = surf.draw_button(
                            close_rc,
                            dpi,
                            ButtonVisualStyle::Primary,
                            s.pressed == Some(AboutHitTarget::CloseButton),
                        );
                        (update_fg, close_fg)
                    };

                    let dc = dib.hdc();
                    let ver_str = format!("{} {}", wtr("about.version_label"), meta.version);
                    // SAFETY: Drawing localized ClearType labels onto `dc`.
                    unsafe {
                        draw_centered_display_label(
                            dc,
                            name_rc,
                            &meta.name,
                            s.title_font,
                            DesignTokens::INK,
                            -1,
                        );
                        draw_centered_label(
                            dc,
                            ver_rc,
                            &ver_str,
                            s.sub_font,
                            DesignTokens::INK_MUTED_48,
                        );

                        // Multi-line centered 17px body slogan
                        let wide_slogan = to_wide_null(&meta.slogan);
                        let mut sl_rc = to_win_rect(slogan_rc);
                        let old_f = SelectObject(dc, s.body_font);
                        SetBkMode(dc, TRANSPARENT as i32);
                        SetTextColor(dc, rgb_to_colorref(DesignTokens::BODY));
                        DrawTextW(
                            dc,
                            wide_slogan.as_ptr(),
                            (wide_slogan.len().saturating_sub(1)) as i32,
                            &mut sl_rc,
                            DT_CENTER | DT_WORDBREAK | DT_NOPREFIX,
                        );
                        if !old_f.is_null() {
                            SelectObject(dc, old_f);
                        }

                        draw_left_label(
                            dc,
                            author_lbl_rc,
                            wtr("about.author_label"),
                            s.sub_font,
                            DesignTokens::INK_MUTED_48,
                        );
                        draw_left_label(
                            dc,
                            author_val_rc,
                            &meta.author,
                            s.bold_font,
                            DesignTokens::INK,
                        );
                        draw_left_label(
                            dc,
                            repo_lbl_rc,
                            wtr("about.repo_label"),
                            s.sub_font,
                            DesignTokens::INK_MUTED_48,
                        );
                        draw_left_label(
                            dc,
                            repo_val_rc,
                            &meta.repository,
                            s.sub_font,
                            DesignTokens::PRIMARY,
                        );
                        draw_centered_label(
                            dc,
                            update_rc,
                            wtr("menu.check_updates"),
                            s.sub_font,
                            update_fg,
                        );
                        draw_centered_label(dc, close_rc, wtr("about.close"), s.sub_font, close_fg);
                        dib.present(hdc);
                    }
                }
            });

            // SAFETY: Ending paint cycle.
            unsafe { EndPaint(hwnd, &ps) };
            0
        }
        WM_DESTROY => 0,
        _ => {
            // SAFETY: Default handler.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}

// =========================================================================
// 2. Modern Settings & Shortcuts Window
// =========================================================================
