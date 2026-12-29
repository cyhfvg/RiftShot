//! Unsaved-edit preflight used before Windows tray Quit and Software Update replacement.

use std::cell::{Cell, RefCell};

use windows_sys::Win32::UI::WindowsAndMessaging::{
    IsIconic, SW_RESTORE, SetForegroundWindow, ShowWindow,
};

use super::WinBeautifyPanel;
use super::win32::EDITOR;

thread_local! {
    /// Tab id, session revision, and Beautify snapshot taken after Update Now preflight.
    static UPDATE_PREFLIGHT: RefCell<Option<Vec<(u64, u64, WinBeautifyPanel)>>> =
        const { RefCell::new(None) };
    /// Nested dirty-close and Save-dialog depth. Update relaunch waits until this is zero.
    static DIRTY_CLOSE_DEPTH: Cell<u32> = const { Cell::new(0) };
}

/// Holds update relaunch until a dirty-close prompt or Save dialog finishes.
///
/// `GetSaveFileNameW` pumps messages, so a deferred relaunch must not run between the
/// unsaved-edits prompt and the file write.
pub(super) struct DirtyCloseGuard;

impl DirtyCloseGuard {
    /// Marks a dirty-close or Save dialog as active on this UI thread.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`DirtyCloseGuard`] - Dropping the guard ends one nested dirty-close level.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let _guard = DirtyCloseGuard::enter();
    /// ```
    pub(super) fn enter() -> Self {
        DIRTY_CLOSE_DEPTH.with(|depth| depth.set(depth.get().saturating_add(1)));
        Self
    }
}

impl Drop for DirtyCloseGuard {
    fn drop(&mut self) {
        let remaining = DIRTY_CLOSE_DEPTH.with(|depth| {
            let next = depth.get().saturating_sub(1);
            depth.set(next);
            next
        });
        if remaining == 0 {
            crate::tray::win32::notify_confirm_closed();
        }
    }
}

/// Returns whether a dirty-close prompt or Save dialog is still running.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` while [`DirtyCloseGuard`] is held on this UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if is_dirty_close_active() { return; }
/// ```
#[must_use]
pub fn is_dirty_close_active() -> bool {
    DIRTY_CLOSE_DEPTH.with(Cell::get) > 0
}

/// Runs the existing all-dirty Editor close preflight before tray Quit or an updater relaunch.
///
/// Restores a minimized Editor first, then commits any in-progress inline text and prompts once
/// when any tab is dirty. Cancel or a cancelled/failed save returns `false` so the caller aborts
/// teardown. Shutdown still destroys the Editor with [`super::win32::close_all_editor_windows`]
/// and does not send `WM_CLOSE`, so this preflight is the only prompt.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` when it is safe to tear down, `false` when the user cancelled or a save failed.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if confirm_editor_quit_preflight() {
///     // destroy the tray coordinator
/// }
/// ```
pub fn confirm_editor_quit_preflight() -> bool {
    let _guard = DirtyCloseGuard::enter();
    let hwnd_opt = EDITOR.with(|slot| slot.borrow().as_ref().map(|ed| ed.hwnd));
    match hwnd_opt {
        Some(hwnd) => {
            // SAFETY: `hwnd` is the live Editor window; restore it so the owned confirm
            // dialog is not centered on a minimized off-screen owner.
            unsafe {
                if IsIconic(hwnd) != 0 {
                    ShowWindow(hwnd, SW_RESTORE);
                }
                SetForegroundWindow(hwnd);
            }
            super::win32_actions::confirm_close_all_dirty(hwnd)
        }
        None => true,
    }
}

/// Records the current Editor tab revisions after a successful Update Now preflight.
///
/// Discard leaves tabs dirty. The later relaunch preflight uses this snapshot so it
/// prompts only when a tab revision or Beautify state changed during download or install.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Stores the current tab fingerprint, or clears it when no Editor is open.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if confirm_editor_quit_preflight() {
///     snapshot_editor_update_preflight();
/// }
/// ```
pub fn snapshot_editor_update_preflight() {
    let fingerprint = EDITOR.with(|slot| {
        slot.borrow().as_ref().map(|ed| {
            ed.workspace
                .tabs()
                .iter()
                .map(|tab| (tab.id, tab.ctrl.session.revision(), tab.beautify))
                .collect::<Vec<_>>()
        })
    });
    UPDATE_PREFLIGHT.with(|slot| *slot.borrow_mut() = fingerprint);
}

/// Returns whether the Editor changed after the last Update Now preflight snapshot.
///
/// An open inline text overlay, including unfinished IME composition, counts as a change
/// even when tab revisions are unchanged, so relaunch still commits and prompts.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `true` when a relaunch preflight is still required.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if editor_changed_since_update_preflight() && !confirm_editor_quit_preflight() { return; }
/// ```
pub fn editor_changed_since_update_preflight() -> bool {
    if super::inline_text::is_active() {
        return true;
    }
    let current = EDITOR.with(|slot| {
        slot.borrow().as_ref().map(|ed| {
            ed.workspace
                .tabs()
                .iter()
                .map(|tab| (tab.id, tab.ctrl.session.revision(), tab.beautify))
                .collect::<Vec<_>>()
        })
    });
    UPDATE_PREFLIGHT.with(|slot| slot.borrow().as_ref() != current.as_ref())
}
