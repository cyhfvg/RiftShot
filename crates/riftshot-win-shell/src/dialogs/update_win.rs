//! Modern Windows manual Software Update window lifecycle, event queue, and Win32 message dispatch.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::ptr;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock};

use anyhow::{Result, anyhow};
use riftshot_core::update::DEFAULT_RELEASES_PAGE_URL;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{DeleteObject, InvalidateRect};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, VK_ESCAPE};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, IDC_ARROW, IsIconic, IsWindow, KillTimer,
    LoadCursorW, PostMessageW, RegisterClassW, SW_HIDE, SW_RESTORE, SW_SHOW, SetForegroundWindow,
    SetTimer, SetWindowTextW, ShowWindow, WM_APP, WM_CLOSE, WM_DESTROY, WM_ERASEBKGND, WM_KEYDOWN,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_PAINT, WM_SETCURSOR, WM_TIMER, WNDCLASSW,
    WS_CAPTION, WS_OVERLAPPED, WS_SYSMENU,
};

use super::update_paint::{UpdateHitTarget, UpdatePhase, UpdateWindowState, paint_update_state};
use crate::icons::load_icon_rgba;
use crate::icons::win32::apply_window_icons;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::{
    WM_MOUSELEAVE_MSG, apply_modern_window_chrome, set_interactive_cursor, track_mouse_leave,
};
use crate::screen::to_wide_null;
use crate::state::wtr;
use crate::ui::gdi::{
    UiFontWeight, center_window_on_cursor_monitor, create_ui_font_weighted, get_window_dpi,
};
use crate::ui::{UiRect, scale_for_dpi};
use crate::update::UpdateWorkerEvent;
use crate::update::win32::{check_for_updates_sync, download_and_install_update_sync};

const WM_UPDATE_EVENT: u32 = WM_APP + 12;
const TIMER_PULSE_ID: usize = 9001;
const PULSE_INTERVAL_MS: u32 = 55;

struct QueuedWorkerEvent {
    generation: u64,
    event: UpdateWorkerEvent,
}

static UPDATE_EVENTS: OnceLock<Mutex<VecDeque<QueuedWorkerEvent>>> = OnceLock::new();
static ACTIVE_GENERATION: AtomicU64 = AtomicU64::new(0);

thread_local! {
    static UPDATE_WIN: RefCell<Option<UpdateWindowState>> = const { RefCell::new(None) };
}

/// Returns the shared cross-thread queue used by update worker threads to notify the Win32 UI thread.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `&'static Mutex<VecDeque<QueuedWorkerEvent>>` - Singleton worker event queue.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let q = event_queue();
/// ```
fn event_queue() -> &'static Mutex<VecDeque<QueuedWorkerEvent>> {
    UPDATE_EVENTS.get_or_init(|| Mutex::new(VecDeque::new()))
}

/// Enqueues a worker event and wakes the update window via `PostMessageW`.
///
/// # Arguments
/// * `hwnd_raw` - Target update window handle encoded as `isize`.
/// * `generation` - Operation generation token preventing stale events from applying.
/// * `event` - Progress or completion event.
///
/// # Returns
/// * `()` - Enqueues and signals UI thread.
///
/// # Errors / Exceptions
/// * None. Poisoned locks or already-destroyed windows are handled gracefully.
///
/// # Examples
/// ```ignore
/// post_worker_event(hwnd as isize, gen, UpdateWorkerEvent::Verifying);
/// ```
fn post_worker_event(hwnd_raw: isize, generation: u64, event: UpdateWorkerEvent) {
    if let Ok(mut queue) = event_queue().lock() {
        queue.push_back(QueuedWorkerEvent { generation, event });
    }
    // SAFETY: `PostMessageW` is thread-safe and harmlessly returns `0` if `hwnd` was destroyed.
    unsafe {
        PostMessageW(hwnd_raw as HWND, WM_UPDATE_EVENT, 0, 0);
    }
}

/// Starts or stops the pulse animation timer for indeterminate progress phases.
///
/// # Arguments
/// * `state` - Mutable update window state.
/// * `active` - Whether the indeterminate pulse timer should run.
///
/// # Returns
/// * `()` - Synchronizes Win32 timer state with `state.pulse_active`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// set_pulse_timer(state, true);
/// ```
fn set_pulse_timer(state: &mut UpdateWindowState, active: bool) {
    if active && !state.pulse_active {
        // SAFETY: `state.hwnd` is live on the owning UI thread.
        unsafe {
            SetTimer(state.hwnd, TIMER_PULSE_ID, PULSE_INTERVAL_MS, None);
        }
        state.pulse_active = true;
    } else if !active && state.pulse_active {
        // SAFETY: `state.hwnd` is live on the owning UI thread.
        unsafe {
            KillTimer(state.hwnd, TIMER_PULSE_ID);
        }
        state.pulse_active = false;
    }
}

/// Opens (or focuses) the manual Software Update window and triggers a single manual check if idle.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Result<()>` - `Ok(())` once the window is displayed.
///
/// # Errors / Exceptions
/// * Returns an error if Win32 window creation fails.
///
/// # Examples
/// ```ignore
/// show_update_window()?;
/// ```
pub fn show_update_window() -> Result<()> {
    let existing = UPDATE_WIN.with(|slot| slot.borrow().as_ref().map(|s| (s.hwnd, s.is_busy())));
    if let Some((hwnd, busy)) = existing {
        // SAFETY: Validating live window handle before restoring and focusing.
        if unsafe { IsWindow(hwnd) } != 0 {
            refresh_update_if_open();
            // SAFETY: Presenting existing Update window on foreground.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                } else {
                    ShowWindow(hwnd, SW_SHOW);
                }
                SetForegroundWindow(hwnd);
            }
            if !busy {
                start_manual_check(hwnd);
            }
            return Ok(());
        }
    }

    // SAFETY: Current module handle.
    let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
    let cls = to_wide_null("RiftShotModernUpdateClass");
    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(update_wnd_proc),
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
    // SAFETY: Valid `WNDCLASSW` descriptor.
    unsafe { RegisterClassW(&wc) };

    let title = to_wide_null(wtr("update.window_title"));
    // SAFETY: Creating fixed-size modern Software Update window.
    let hwnd = unsafe {
        CreateWindowExW(
            0,
            cls.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU,
            100,
            100,
            520,
            436,
            ptr::null_mut(),
            ptr::null_mut(),
            hinstance,
            ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err(anyhow!("CreateWindowExW failed for Update window"));
    }

    // SAFETY: Querying DPI, applying app icons, rounded modern chrome, and centering on monitor.
    let dpi = unsafe { get_window_dpi(hwnd) };
    let win_w = scale_for_dpi(556, dpi);
    let win_h = scale_for_dpi(468, dpi);
    // SAFETY: `hwnd` is a newly created valid window on this UI thread.
    unsafe {
        apply_window_icons(hwnd, dpi);
        apply_modern_window_chrome(hwnd, false, Some(DesignTokens::CANVAS_PARCHMENT));
        center_window_on_cursor_monitor(hwnd, win_w, win_h);
    }

    let icon_px = scale_for_dpi(56, dpi).clamp(32, 128) as u32;
    let hero_icon = load_icon_rgba(icon_px).ok();
    let title_font = create_ui_font_weighted(scale_for_dpi(21, dpi), UiFontWeight::Semibold, false);
    let sub_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let body_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Regular, false);
    let bold_font = create_ui_font_weighted(scale_for_dpi(14, dpi), UiFontWeight::Semibold, false);

    UPDATE_WIN.with(|slot| {
        *slot.borrow_mut() = Some(UpdateWindowState {
            hwnd,
            dpi,
            hero_icon,
            title_font,
            sub_font,
            body_font,
            bold_font,
            phase: UpdatePhase::Idle,
            last_result: None,
            pulse_tick: 0,
            pulse_active: false,
            hovered: None,
            pressed: None,
            check_rect: UiRect::default(),
            release_rect: UiRect::default(),
            close_rect: UiRect::default(),
            update_rect: UiRect::default(),
            pending_restart: false,
        });
    });

    // SAFETY: Presenting and focusing Update window.
    unsafe {
        ShowWindow(hwnd, SW_SHOW);
        SetForegroundWindow(hwnd);
    }
    start_manual_check(hwnd);
    Ok(())
}

/// Refreshes the Update window title and repaints localized labels if currently created.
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
/// refresh_update_if_open();
/// ```
pub fn refresh_update_if_open() {
    let hwnd = UPDATE_WIN.with(|slot| slot.borrow().as_ref().map(|s| s.hwnd));
    if let Some(h) = hwnd {
        // SAFETY: Validating live handle before refreshing localized title and redrawing.
        unsafe {
            if IsWindow(h) != 0 {
                let t = to_wide_null(wtr("update.window_title"));
                SetWindowTextW(h, t.as_ptr());
                InvalidateRect(h, ptr::null(), 0);
            }
        }
    }
}

/// Destroys the Update window, cancels any active pulse timer, and frees GDI fonts on shutdown.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Releases window and GDI font handles.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// destroy_update_window();
/// ```
pub fn destroy_update_window() {
    ACTIVE_GENERATION.fetch_add(1, Ordering::SeqCst);
    let state = UPDATE_WIN.with(|slot| slot.borrow_mut().take());
    if let Some(mut s) = state {
        set_pulse_timer(&mut s, false);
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

/// Spawns a background thread to manually check GitHub Releases for a newer Windows release.
///
/// # Arguments
/// * `hwnd` - Live Update window handle.
///
/// # Returns
/// * `()` - Transitions UI to `Checking` and posts completion event on finish.
///
/// # Errors / Exceptions
/// * Network or JSON errors are reported back as [`UpdateWorkerEvent::CheckFailed`].
///
/// # Examples
/// ```ignore
/// start_manual_check(hwnd);
/// ```
fn start_manual_check(hwnd: HWND) {
    let generation = ACTIVE_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    UPDATE_WIN.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            s.phase = UpdatePhase::Checking;
            s.pulse_tick = 0;
            set_pulse_timer(s, true);
        }
    });
    // SAFETY: Triggering repaint of checking state.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };

    let hwnd_raw = hwnd as isize;
    std::thread::spawn(move || match check_for_updates_sync(None) {
        Ok(res) => post_worker_event(
            hwnd_raw,
            generation,
            UpdateWorkerEvent::CheckSucceeded(Box::new(res)),
        ),
        Err(err) => post_worker_event(
            hwnd_raw,
            generation,
            UpdateWorkerEvent::CheckFailed(format!("{err:#}")),
        ),
    });
}

/// Spawns a background thread to download, SHA-256 verify, extract in pure Rust, and atomically replace `RiftShot.exe`.
///
/// Runs the Editor all-dirty preflight first, including in-progress inline text. Cancel or a
/// failed save returns immediately so the installed binary is left unchanged.
///
/// # Arguments
/// * `hwnd` - Live Update window handle.
///
/// # Returns
/// * `()` - Transitions UI to `Downloading` and posts progress/completion events. Does nothing when the preflight is cancelled.
///
/// # Errors / Exceptions
/// * Download, checksum, extraction, or replacement errors are reported via [`UpdateWorkerEvent::InstallFailed`].
///
/// # Examples
/// ```ignore
/// start_manual_install(hwnd);
/// ```
fn start_manual_install(hwnd: HWND) {
    let can_start = UPDATE_WIN.with(|slot| {
        slot.borrow()
            .as_ref()
            .is_some_and(|s| s.can_install() && s.last_result.is_some())
    });
    if !can_start {
        return;
    }
    // SAFETY: Disable the Update window so Check Again, Update Now, and Close cannot
    // reenter while the unsaved-edits prompt is open.
    unsafe { EnableWindow(hwnd, 0) };
    let accepted = crate::editor::win32::confirm_editor_quit_preflight();
    // SAFETY: Re-enable the Update window after the modal preflight.
    unsafe { EnableWindow(hwnd, 1) };
    if !accepted {
        return;
    }
    let maybe_result = UPDATE_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let s = guard.as_mut()?;
        if !s.can_install() {
            return None;
        }
        let res = s.last_result.clone()?;
        let file_name = res
            .asset
            .as_ref()
            .map(|a| a.name.clone())
            .unwrap_or_default();
        let total = res.asset.as_ref().map_or(0, |a| a.size);
        s.phase = UpdatePhase::Downloading {
            file_name,
            written: 0,
            total,
        };
        s.pulse_tick = 0;
        set_pulse_timer(s, total == 0);
        Some(res)
    });
    let Some(res) = maybe_result else {
        return;
    };
    crate::editor::win32::snapshot_editor_update_preflight();
    // SAFETY: Triggering repaint of download state.
    unsafe { InvalidateRect(hwnd, ptr::null(), 0) };

    let generation = ACTIVE_GENERATION.fetch_add(1, Ordering::SeqCst) + 1;
    let hwnd_raw = hwnd as isize;
    std::thread::spawn(move || {
        let install_res = download_and_install_update_sync(
            &res,
            |ev| {
                post_worker_event(hwnd_raw, generation, ev);
            },
            || ACTIVE_GENERATION.load(Ordering::SeqCst) != generation,
        );
        match install_res {
            Ok(installed) => post_worker_event(
                hwnd_raw,
                generation,
                UpdateWorkerEvent::ReadyToRestart(installed.target_exe),
            ),
            Err(err) => post_worker_event(
                hwnd_raw,
                generation,
                UpdateWorkerEvent::InstallFailed(format!("{err:#}")),
            ),
        }
    });
}

/// Drains queued worker events on the Win32 UI thread and updates window state accordingly.
///
/// # Arguments
/// * `hwnd` - Live Update window handle.
///
/// # Returns
/// * `()` - Updates UI state, repaints, and requests clean exit + relaunch on [`UpdateWorkerEvent::ReadyToRestart`].
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// drain_worker_events(hwnd);
/// ```
fn drain_worker_events(hwnd: HWND) {
    let current_gen = ACTIVE_GENERATION.load(Ordering::SeqCst);
    let drained: Vec<QueuedWorkerEvent> = event_queue()
        .lock()
        .map(|mut q| q.drain(..).collect())
        .unwrap_or_default();
    if drained.is_empty() {
        return;
    }

    let mut relaunch_exe = None;
    UPDATE_WIN.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(s) = guard.as_mut() else {
            return;
        };
        for item in drained {
            if item.generation != current_gen {
                continue;
            }
            match item.event {
                UpdateWorkerEvent::CheckSucceeded(res) => {
                    s.phase = if res.has_update {
                        UpdatePhase::Available
                    } else {
                        UpdatePhase::UpToDate
                    };
                    s.last_result = Some(*res);
                    set_pulse_timer(s, false);
                }
                UpdateWorkerEvent::CheckFailed(err) => {
                    s.phase = UpdatePhase::Failed(err);
                    set_pulse_timer(s, false);
                }
                UpdateWorkerEvent::DownloadProgress {
                    file_name,
                    written,
                    total,
                } => {
                    s.phase = UpdatePhase::Downloading {
                        file_name,
                        written,
                        total,
                    };
                    set_pulse_timer(s, total == 0);
                }
                UpdateWorkerEvent::Verifying => {
                    s.phase = UpdatePhase::Verifying;
                    set_pulse_timer(s, true);
                }
                UpdateWorkerEvent::Installing => {
                    s.phase = UpdatePhase::Installing;
                    set_pulse_timer(s, true);
                }
                UpdateWorkerEvent::ReadyToRestart(target_exe) => {
                    set_pulse_timer(s, false);
                    relaunch_exe = Some(target_exe);
                }
                UpdateWorkerEvent::InstallFailed(err) => {
                    s.phase = UpdatePhase::Failed(err);
                    set_pulse_timer(s, false);
                }
            }
        }
    });

    if let Some(target_exe) = relaunch_exe {
        // Preflight runs inside `request_quit_for_update` before the relaunch is scheduled.
        // Keep this window visible when Cancel or a failed save aborts the relaunch.
        crate::tray::win32::request_quit_for_update(target_exe);
        // Install already finished. Leave Installing so Close/Esc can dismiss the window,
        // and keep Update Now disabled so the new binary is not replaced again.
        UPDATE_WIN.with(|slot| {
            if let Some(s) = slot.borrow_mut().as_mut() {
                s.phase = UpdatePhase::Idle;
                s.pending_restart = true;
                set_pulse_timer(s, false);
            }
        });
        // SAFETY: Repainting if the dirty-tab preflight aborted the relaunch.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    } else {
        // SAFETY: Repainting updated progress/status.
        unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
    }
}

/// Opens a release URL in the user's default browser via `ShellExecuteW`.
///
/// # Arguments
/// * `hwnd` - Owner window handle.
/// * `url` - Target HTTPS release page URL.
///
/// # Returns
/// * `()` - Delegates URL launch to the Windows shell.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// open_release_page(hwnd, "https://github.com/cyhfvg/RiftShot/releases");
/// ```
fn open_release_page(hwnd: HWND, url: &str) {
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

/// Cancels any active check generation, stops pulse timer, and hides the reusable Update window.
///
/// # Arguments
/// * `hwnd` - Live Update window handle.
///
/// # Returns
/// * `()` - Hides the window cleanly without terminating the tray shell.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// hide_update_window(hwnd);
/// ```
fn hide_update_window(hwnd: HWND) {
    let blocked = UPDATE_WIN.with(|slot| {
        if let Some(s) = slot.borrow_mut().as_mut() {
            if matches!(s.phase, UpdatePhase::Installing) {
                return true;
            }
            if matches!(
                s.phase,
                UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Verifying
            ) {
                ACTIVE_GENERATION.fetch_add(1, Ordering::SeqCst);
                s.phase = UpdatePhase::Idle;
            }
            set_pulse_timer(s, false);
        }
        false
    });
    if blocked {
        return;
    }
    // SAFETY: Hiding reusable Update window.
    unsafe { ShowWindow(hwnd, SW_HIDE) };
}

/// Win32 window procedure for the modern manual Software Update window.
///
/// # Arguments
/// * `hwnd` - Update window handle.
/// * `msg` - Win32 message identifier.
/// * `wparam` - Message `WPARAM`.
/// * `lparam` - Message `LPARAM`.
///
/// # Returns
/// * `LRESULT` - Message processing result.
///
/// # Safety
/// * Invoked by the Win32 window manager on the owning UI thread with a valid `hwnd`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// wc.lpfnWndProc = Some(update_wnd_proc);
/// ```
unsafe extern "system" fn update_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let mx = (lparam & 0xFFFF) as i16 as i32;
    let my = ((lparam >> 16) & 0xFFFF) as i16 as i32;

    match msg {
        WM_ERASEBKGND => 1,
        WM_UPDATE_EVENT => {
            drain_worker_events(hwnd);
            0
        }
        WM_TIMER => {
            if wparam == TIMER_PULSE_ID {
                UPDATE_WIN.with(|slot| {
                    if let Some(s) = slot.borrow_mut().as_mut() {
                        s.pulse_tick = s.pulse_tick.wrapping_add(1);
                    }
                });
                // SAFETY: Repainting indeterminate progress animation.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_SETCURSOR => {
            let on_hit = UPDATE_WIN.with(|slot| {
                slot.borrow()
                    .as_ref()
                    .is_some_and(|s| s.hovered.is_some_and(|h| s.is_target_enabled(h)))
            });
            // SAFETY: Updating cursor inside client area.
            unsafe { set_interactive_cursor(on_hit) };
            1
        }
        WM_MOUSEMOVE => {
            // SAFETY: Arming `WM_MOUSELEAVE`.
            unsafe { track_mouse_leave(hwnd) };
            let changed = UPDATE_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                let hit = if s.check_rect.contains(mx, my) {
                    Some(UpdateHitTarget::CheckAgain)
                } else if s.release_rect.contains(mx, my) {
                    Some(UpdateHitTarget::ReleasePage)
                } else if s.close_rect.contains(mx, my) {
                    Some(UpdateHitTarget::Close)
                } else if s.update_rect.contains(mx, my) {
                    Some(UpdateHitTarget::UpdateNow)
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
                // SAFETY: Repainting hover highlight.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_MOUSELEAVE_MSG => {
            let changed = UPDATE_WIN.with(|slot| {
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
                // SAFETY: Repainting cleared hover state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONDOWN => {
            let changed = UPDATE_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let Some(s) = guard.as_mut() else {
                    return false;
                };
                s.pressed = s.hovered.filter(|&h| s.is_target_enabled(h));
                s.pressed.is_some()
            });
            if changed {
                // SAFETY: Repainting pressed pill state.
                unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            }
            0
        }
        WM_LBUTTONUP => {
            let action = UPDATE_WIN.with(|slot| {
                let mut guard = slot.borrow_mut();
                let s = guard.as_mut()?;
                let p = s.pressed.take()?;
                (s.hovered == Some(p) && s.is_target_enabled(p)).then_some(p)
            });
            // SAFETY: Repainting button release.
            unsafe { InvalidateRect(hwnd, ptr::null(), 0) };
            match action {
                Some(UpdateHitTarget::CheckAgain) => start_manual_check(hwnd),
                Some(UpdateHitTarget::ReleasePage) => {
                    let url = UPDATE_WIN.with(|slot| {
                        slot.borrow()
                            .as_ref()
                            .and_then(|s| s.last_result.as_ref())
                            .map(|r| r.html_url.clone())
                            .unwrap_or_else(|| DEFAULT_RELEASES_PAGE_URL.to_string())
                    });
                    open_release_page(hwnd, &url);
                }
                Some(UpdateHitTarget::Close) => hide_update_window(hwnd),
                Some(UpdateHitTarget::UpdateNow) => start_manual_install(hwnd),
                None => {}
            }
            0
        }
        WM_KEYDOWN => {
            if wparam as u16 == VK_ESCAPE {
                hide_update_window(hwnd);
            }
            0
        }
        WM_CLOSE => {
            hide_update_window(hwnd);
            0
        }
        WM_PAINT => {
            UPDATE_WIN.with(|slot| {
                if let Some(s) = slot.borrow_mut().as_mut() {
                    paint_update_state(hwnd, s);
                }
            });
            0
        }
        WM_DESTROY => 0,
        _ => {
            // SAFETY: Default Win32 message processing.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }
}
