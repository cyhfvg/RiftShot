//! IMM32 helpers that keep unfinished inline-editor composition on commit.

use std::cell::RefCell;
use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Input::Ime::{
    CPS_CANCEL, CPS_COMPLETE, GCS_COMPSTR, GCS_RESULTSTR, ImmGenerateMessage,
    ImmGetCompositionStringW, ImmGetContext, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, PM_REMOVE, PeekMessageW, TranslateMessage,
};

use crate::ui::gdi::read_window_text;

thread_local! {
    // Last unfinished composition seen on the inline editor, used when IMM32 is gone at commit.
    static CACHED_IME_COMPOSITION: RefCell<String> = const { RefCell::new(String::new()) };
}

/// Stores the current unfinished composition from the inline editor.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that received an IME composition message.
///
/// # Returns
/// * `()` - Cache holds the latest `GCS_COMPSTR`, or stays unchanged when that string is empty.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// cache_inline_ime_composition(edit_hwnd);
/// ```
pub(super) fn cache_inline_ime_composition(edit_hwnd: HWND) {
    let composition = read_ime_string(edit_hwnd, GCS_COMPSTR);
    if !composition.is_empty() {
        CACHED_IME_COMPOSITION.with(|slot| *slot.borrow_mut() = composition);
    }
}

/// Clears the cached unfinished composition after the overlay commits or restarts.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Cache is empty.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// clear_inline_ime_composition();
/// ```
pub(super) fn clear_inline_ime_composition() {
    CACHED_IME_COMPOSITION.with(|slot| slot.borrow_mut().clear());
}

/// Returns the cached unfinished composition, if any.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `String` - Last cached `GCS_COMPSTR`, or empty.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let composition = cached_inline_ime_composition();
/// ```
fn cached_inline_ime_composition() -> String {
    CACHED_IME_COMPOSITION.with(|slot| slot.borrow().clone())
}

/// Merges an `EDIT` caption with any IME composition that never landed in that caption.
///
/// # Arguments
/// * `before` - Caption read before completing the IME.
/// * `after` - Caption read after completing the IME and flushing its messages.
/// * `composition` - Unfinished composition string, such as Pinyin `ni'hao`.
/// * `result` - IME result string, if the input context already produced one.
///
/// # Returns
/// * `String` - Caption to commit. A changed caption wins; otherwise a missing result or
///   composition string is appended.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let text = merge_ime_commit_text("", "", "ni'hao", "");
/// assert_eq!(text, "ni'hao");
/// ```
pub(super) fn merge_ime_commit_text(
    before: &str,
    after: &str,
    composition: &str,
    result: &str,
) -> String {
    if after != before {
        return after.to_owned();
    }
    if !result.is_empty() && !after.contains(result) {
        return format!("{after}{result}");
    }
    if !composition.is_empty() && !after.contains(composition) {
        return format!("{after}{composition}");
    }
    after.to_owned()
}

/// Reads one IMM32 composition or result string from the inline editor.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that owns the input context.
/// * `kind` - `GCS_COMPSTR` or `GCS_RESULTSTR`.
///
/// # Returns
/// * `String` - UTF-16 IME string, or empty when no context or string exists.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread. `ImmGetContext` is paired with
///   `ImmReleaseContext`.
///
/// # Errors / Exceptions
/// * None. A missing context or a negative IMM32 length returns an empty string.
///
/// # Examples
/// ```ignore
/// let composition = read_ime_string(edit_hwnd, GCS_COMPSTR);
/// ```
fn read_ime_string(edit_hwnd: HWND, kind: u32) -> String {
    // SAFETY: `edit_hwnd` is the live inline editor. The context is released before return.
    unsafe {
        let himc = ImmGetContext(edit_hwnd);
        if himc.is_null() {
            return String::new();
        }
        let nbytes = ImmGetCompositionStringW(himc, kind, ptr::null_mut(), 0);
        let text = if nbytes > 0 {
            let mut buf = vec![0u16; (nbytes as usize / 2) + 1];
            let copied =
                ImmGetCompositionStringW(himc, kind, buf.as_mut_ptr().cast(), nbytes as u32);
            if copied > 0 {
                String::from_utf16_lossy(&buf[..(copied as usize / 2)])
            } else {
                String::new()
            }
        } else {
            String::new()
        };
        ImmReleaseContext(edit_hwnd, himc);
        text
    }
}

/// Dispatches queued messages for the inline `EDIT` so an IME result can reach the caption.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control whose queue should be drained.
///
/// # Returns
/// * `()` - Pending messages for that control have been translated and dispatched.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// flush_inline_edit_messages(edit_hwnd);
/// ```
pub(super) fn flush_inline_edit_messages(edit_hwnd: HWND) {
    // SAFETY: Zeroed `MSG` is a valid empty message buffer for `PeekMessageW`.
    let mut msg = unsafe { std::mem::zeroed::<MSG>() };
    loop {
        // SAFETY: `edit_hwnd` is the live overlay; only that control's queue is drained.
        let pending = unsafe { PeekMessageW(&mut msg, edit_hwnd, 0, 0, PM_REMOVE) };
        if pending == 0 {
            break;
        }
        // SAFETY: `msg` was filled by `PeekMessageW`.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Ends any in-progress IME composition so the following text read includes confirmed characters.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that owns the composition.
///
/// # Returns
/// * `()` - Composition is completed when an input context exists.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread. `ImmGetContext` is paired with
///   `ImmReleaseContext`.
///
/// # Errors / Exceptions
/// * None. A missing input context leaves the control unchanged.
///
/// # Examples
/// ```ignore
/// complete_ime_composition(edit_hwnd);
/// ```
pub(super) fn complete_ime_composition(edit_hwnd: HWND) {
    notify_ime_composition(edit_hwnd, CPS_COMPLETE);
}

/// Cancels leftover IME composition so a late result cannot land on another tab.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that still owns an input context.
///
/// # Returns
/// * `()` - Composition is cancelled when an input context exists.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread. `ImmGetContext` is paired with
///   `ImmReleaseContext`.
///
/// # Errors / Exceptions
/// * None. A missing input context leaves the control unchanged.
///
/// # Examples
/// ```ignore
/// cancel_ime_composition(edit_hwnd);
/// ```
fn cancel_ime_composition(edit_hwnd: HWND) {
    notify_ime_composition(edit_hwnd, CPS_CANCEL);
}

/// Sends one `NI_COMPOSITIONSTR` notification and generates the resulting IME messages.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that owns the input context.
/// * `index` - `CPS_COMPLETE` or `CPS_CANCEL`.
///
/// # Returns
/// * `()` - The IME is notified when an input context exists.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread. `ImmGetContext` is paired with
///   `ImmReleaseContext`.
///
/// # Errors / Exceptions
/// * None. A missing input context leaves the control unchanged.
///
/// # Examples
/// ```ignore
/// notify_ime_composition(edit_hwnd, CPS_COMPLETE);
/// ```
fn notify_ime_composition(edit_hwnd: HWND, index: u32) {
    // SAFETY: `edit_hwnd` is the live inline editor. The context is released before return.
    unsafe {
        let himc = ImmGetContext(edit_hwnd);
        if !himc.is_null() {
            ImmNotifyIME(himc, NI_COMPOSITIONSTR, index, 0);
            ImmGenerateMessage(himc);
            ImmReleaseContext(edit_hwnd, himc);
        }
    }
}

/// Reads the inline editor caption, keeping unfinished IME composition when the caption lags.
///
/// Completing a Chinese or Japanese composition can post the result after the current
/// message returns. The composition string is snapshotted first, IME messages are flushed
/// into the `EDIT`, and a still-unchanged caption keeps that snapshot so a tab switch
/// cannot drop `ni'hao` or paste it onto the next screenshot.
///
/// # Arguments
/// * `edit_hwnd` - Live inline `EDIT` control.
///
/// # Returns
/// * `String` - Confirmed caption, including unfinished composition when needed.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let text = read_inline_edit_commit_text(edit_hwnd);
/// ```
pub(super) fn read_inline_edit_commit_text(edit_hwnd: HWND) -> String {
    // SAFETY: `edit_hwnd` is the live `EDIT` control owned by this thread.
    let before = unsafe { read_window_text(edit_hwnd) };
    let mut composition = read_ime_string(edit_hwnd, GCS_COMPSTR);
    if composition.is_empty() {
        composition = cached_inline_ime_composition();
    }
    let result = read_ime_string(edit_hwnd, GCS_RESULTSTR);
    complete_ime_composition(edit_hwnd);
    flush_inline_edit_messages(edit_hwnd);
    // SAFETY: `edit_hwnd` is still the live overlay while the commit text is read.
    let after = unsafe { read_window_text(edit_hwnd) };
    let merged = merge_ime_commit_text(&before, &after, &composition, &result);
    if merged != after {
        cancel_ime_composition(edit_hwnd);
        flush_inline_edit_messages(edit_hwnd);
    }
    merged
}

#[cfg(test)]
mod tests {
    use super::merge_ime_commit_text;

    /// An unfinished Pinyin composition is kept when completing the IME leaves the caption empty.
    #[test]
    fn unfinished_pinyin_is_kept_when_the_caption_does_not_change() {
        assert_eq!(merge_ime_commit_text("", "", "ni'hao", ""), "ni'hao");
        assert_eq!(
            merge_ime_commit_text("Hello ", "Hello ", "ni'hao", ""),
            "Hello ni'hao"
        );
    }

    /// A converted IME result already in the caption is not mixed with the old composition.
    #[test]
    fn converted_ime_result_replaces_the_unfinished_composition() {
        assert_eq!(merge_ime_commit_text("", "你好", "ni'hao", ""), "你好");
        assert_eq!(merge_ime_commit_text("", "", "ni'hao", "你好"), "你好");
    }
}
