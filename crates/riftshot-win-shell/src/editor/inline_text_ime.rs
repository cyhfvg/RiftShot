//! IMM32 helpers that keep unfinished inline-editor composition on commit.

use std::cell::{Cell, RefCell};
use std::ptr;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::UI::Controls::EM_GETSEL;
use windows_sys::Win32::UI::Input::Ime::{
    CPS_CANCEL, CPS_COMPLETE, GCS_COMPSTR, GCS_RESULTSTR, ImmGenerateMessage,
    ImmGetCompositionStringW, ImmGetContext, ImmNotifyIME, ImmReleaseContext, NI_COMPOSITIONSTR,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, MSG, PM_NOREMOVE, PM_REMOVE, PeekMessageW, SendMessageW, TranslateMessage,
    WM_CHAR, WM_IME_COMPOSITION, WM_IME_ENDCOMPOSITION, WM_IME_KEYDOWN, WM_IME_KEYUP,
    WM_IME_REQUEST, WM_IME_SETCONTEXT, WM_IME_STARTCOMPOSITION,
};

use crate::ui::gdi::read_window_text;

thread_local! {
    // Live unfinished composition, cleared when that composition is confirmed or cancelled.
    static CACHED_IME_COMPOSITION: RefCell<String> = const { RefCell::new(String::new()) };
    // Composition saved before focus loss can cancel it, used by the following overlay commit.
    static PRESERVED_IME_COMPOSITION: RefCell<String> = const { RefCell::new(String::new()) };
    // Caption captured before focus loss completes the IME, so a later commit can see that write.
    static PRE_COMMIT_CAPTION: RefCell<Option<String>> = const { RefCell::new(None) };
    // Caption and caret captured before the IME writes composition into the EDIT, so a lagging
    // caption can be distinguished from composition that is already visible.
    static COMPOSITION_START_CAPTION: RefCell<Option<String>> = const { RefCell::new(None) };
    static COMPOSITION_START_SEL: RefCell<(u32, u32)> = const { RefCell::new((0, 0)) };
    // True while the current composition is still open. A later composition replaces the snapshot.
    static COMPOSITION_ACTIVE: Cell<bool> = const { Cell::new(false) };
    // True while overlay commit is reading IME state, so a nested start cannot replace the snapshot.
    static COMPOSITION_COMMIT_LOCK: Cell<bool> = const { Cell::new(false) };
}

/// Holds the composition-start snapshot while overlay commit reads IME state.
struct CompositionCommitLock;

impl Drop for CompositionCommitLock {
    fn drop(&mut self) {
        COMPOSITION_COMMIT_LOCK.with(|flag| flag.set(false));
    }
}

/// Stores the current unfinished composition from the inline editor.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that received an IME composition message.
///
/// # Returns
/// * `()` - Cache holds the latest `GCS_COMPSTR`, including an empty string when composition ended.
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
    CACHED_IME_COMPOSITION.with(|slot| *slot.borrow_mut() = composition);
}

/// Returns whether a new composition should replace the saved start caption and caret.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `bool` - `false` while overlay commit is reading IME state, or while the current
///   composition is still open. `true` when the next composition needs a fresh snapshot.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let replace = composition_start_snapshot_should_replace();
/// ```
fn composition_start_snapshot_should_replace() -> bool {
    if COMPOSITION_COMMIT_LOCK.with(Cell::get) {
        return false;
    }
    let has_snapshot = COMPOSITION_START_CAPTION.with(|slot| slot.borrow().is_some());
    let active = COMPOSITION_ACTIVE.with(Cell::get);
    !(has_snapshot && active)
}

/// Saves the `EDIT` caption before the IME inserts composition into the control.
///
/// A repeated `WM_IME_STARTCOMPOSITION` during the same composition keeps the first
/// snapshot. After that composition ends, the next start replaces the snapshot with
/// the current caption and caret. Overlay commit keeps the snapshot until it finishes
/// reading IME state.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that is about to start composition.
///
/// # Returns
/// * `()` - Later commit can tell a lagging caption from composition already on screen.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// snapshot_inline_ime_start_caption(edit_hwnd);
/// ```
pub(super) fn snapshot_inline_ime_start_caption(edit_hwnd: HWND) {
    if !composition_start_snapshot_should_replace() {
        return;
    }
    // SAFETY: `edit_hwnd` is the live `EDIT` control owned by this thread.
    let caption = unsafe { read_window_text(edit_hwnd) };
    let selection = inline_edit_selection(edit_hwnd);
    COMPOSITION_START_CAPTION.with(|slot| *slot.borrow_mut() = Some(caption));
    COMPOSITION_START_SEL.with(|slot| *slot.borrow_mut() = selection);
    COMPOSITION_ACTIVE.with(|flag| flag.set(true));
}

/// Returns whether `caption` already shows `composition` from the saved composition start.
///
/// A caption change alone is not enough. The text that replaced the saved selection must
/// end with the unfinished string, so a partial conversion can keep a visible remainder
/// without treating a lagging caption as already written.
///
/// # Arguments
/// * `caption` - Current `EDIT` caption.
/// * `composition` - Unfinished composition or remainder string.
///
/// # Returns
/// * `bool` - `true` when the saved selection was replaced by text that ends with `composition`.
///
/// # Errors / Exceptions
/// * None. A missing start snapshot is treated as composition not yet written into the caption.
///
/// # Examples
/// ```ignore
/// let visible = composition_is_in_caption("ni'hao", "ni'hao");
/// ```
fn composition_is_in_caption(caption: &str, composition: &str) -> bool {
    if composition.is_empty() {
        return false;
    }
    COMPOSITION_START_CAPTION.with(|slot| {
        let Some(start) = slot.borrow().clone() else {
            return false;
        };
        let (sel_start, sel_end) = COMPOSITION_START_SEL.with(|sel| *sel.borrow());
        composition_occupies_start_selection(caption, &start, composition, sel_start, sel_end)
    })
}

/// Returns whether the saved selection in `start_caption` was replaced by text ending in `composition`.
///
/// # Arguments
/// * `caption` - Current `EDIT` caption.
/// * `start_caption` - Caption saved when composition started.
/// * `composition` - Unfinished composition or remainder string.
/// * `sel_start` - UTF-16 selection start saved when composition started.
/// * `sel_end` - UTF-16 selection end saved when composition started.
///
/// # Returns
/// * `bool` - `true` when the caption still has the saved prefix and suffix, and the replaced
///   span ends with `composition`.
///
/// # Errors / Exceptions
/// * None. Out-of-range selection indices are clamped to the start caption.
///
/// # Examples
/// ```ignore
/// let visible = composition_occupies_start_selection("你hao", "", "hao", 0, 0);
/// assert!(visible);
/// ```
fn composition_occupies_start_selection(
    caption: &str,
    start_caption: &str,
    composition: &str,
    sel_start: u32,
    sel_end: u32,
) -> bool {
    let caption_wide: Vec<u16> = caption.encode_utf16().collect();
    let start_wide: Vec<u16> = start_caption.encode_utf16().collect();
    let composition_wide: Vec<u16> = composition.encode_utf16().collect();
    let start = (sel_start as usize).min(start_wide.len());
    let end = (sel_end as usize).min(start_wide.len()).max(start);
    let prefix = &start_wide[..start];
    let suffix = &start_wide[end..];
    if caption_wide.len() < prefix.len() + suffix.len() + composition_wide.len() {
        return false;
    }
    if !caption_wide.starts_with(prefix) || !caption_wide.ends_with(suffix) {
        return false;
    }
    let middle = &caption_wide[prefix.len()..caption_wide.len() - suffix.len()];
    middle.ends_with(&composition_wide)
}

/// Returns whether a partial-conversion remainder is already visible in `after`.
///
/// # Arguments
/// * `before` - Caption read before completing the IME.
/// * `after` - Caption read after completing the IME.
/// * `original` - Composition captured before completing the IME.
/// * `remainder` - Unfinished remainder still reported by `GCS_COMPSTR`.
/// * `sel_start` - UTF-16 caret or selection start after completion.
/// * `sel_end` - UTF-16 caret or selection end after completion.
///
/// # Returns
/// * `bool` - `true` when the original composition was visible and `after` already shows the remainder.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let visible = remainder_is_in_caption("nihao", "你hao", "nihao", "hao", 4, 4);
/// ```
fn remainder_is_in_caption(
    before: &str,
    after: &str,
    original: &str,
    remainder: &str,
    sel_start: u32,
    sel_end: u32,
) -> bool {
    if remainder.is_empty() || !composition_is_in_caption(before, original) {
        return false;
    }
    let wide: Vec<u16> = after.encode_utf16().collect();
    let insert_wide: Vec<u16> = remainder.encode_utf16().collect();
    let start = (sel_start as usize).min(wide.len());
    let end = (sel_end as usize).min(wide.len()).max(start);
    start == end
        && start >= insert_wide.len()
        && wide[start - insert_wide.len()..start] == insert_wide
}

/// Saves the current composition before focus loss can cancel it.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that is about to lose focus or commit.
///
/// # Returns
/// * `()` - Preserved composition is the live `GCS_COMPSTR`, or the cache when IMM32 is empty.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// preserve_inline_ime_composition(edit_hwnd);
/// ```
pub(super) fn preserve_inline_ime_composition(edit_hwnd: HWND) {
    let mut composition = read_ime_string(edit_hwnd, GCS_COMPSTR);
    if composition.is_empty() {
        composition = cached_inline_ime_composition();
    }
    if !composition.is_empty() {
        PRESERVED_IME_COMPOSITION.with(|slot| *slot.borrow_mut() = composition);
    }
}

/// Clears cached and preserved composition after the overlay commits, cancels, or confirms text.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `()` - Both composition stores are empty.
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
    PRESERVED_IME_COMPOSITION.with(|slot| slot.borrow_mut().clear());
    PRE_COMMIT_CAPTION.with(|slot| *slot.borrow_mut() = None);
    COMPOSITION_START_CAPTION.with(|slot| *slot.borrow_mut() = None);
    COMPOSITION_START_SEL.with(|slot| *slot.borrow_mut() = (0, 0));
    COMPOSITION_ACTIVE.with(|flag| flag.set(false));
    COMPOSITION_COMMIT_LOCK.with(|flag| flag.set(false));
}

/// Saves the `EDIT` caption before focus loss completes the IME.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that is about to lose focus.
///
/// # Returns
/// * `()` - Later commit can compare against this caption.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// snapshot_inline_edit_caption(edit_hwnd);
/// ```
pub(super) fn snapshot_inline_edit_caption(edit_hwnd: HWND) {
    // SAFETY: `edit_hwnd` is the live `EDIT` control owned by this thread.
    let caption = unsafe { read_window_text(edit_hwnd) };
    PRE_COMMIT_CAPTION.with(|slot| *slot.borrow_mut() = Some(caption));
}

/// Returns the caption saved before focus loss, if any.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `Option<String>` - Saved caption, or `None` when focus loss did not snapshot one.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let caption = pre_commit_caption();
/// ```
fn pre_commit_caption() -> Option<String> {
    PRE_COMMIT_CAPTION.with(|slot| slot.borrow().clone())
}

/// Returns whether focus loss already wrote the finished composition into the caption.
///
/// A leftover `GCS_COMPSTR` that still matches the preserved unfinished string must not be
/// inserted again after that write. A remaining composition that no longer matches the
/// preserved string is still unfinished and is kept.
///
/// # Arguments
/// * `snapshot` - Caption saved before focus loss, if any.
/// * `after` - Caption read after completing the IME and flushing its messages.
/// * `live_composition` - Current `GCS_COMPSTR`, or empty.
/// * `preserved` - Composition saved before focus loss.
///
/// # Returns
/// * `bool` - `true` when the changed caption should be committed without inserting leftover text.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(focus_loss_already_stored_composition(Some(""), "你好", "ni'hao", "ni'hao"));
/// ```
fn focus_loss_already_stored_composition(
    snapshot: Option<&str>,
    after: &str,
    live_composition: &str,
    preserved: &str,
) -> bool {
    let Some(snapshot) = snapshot else {
        return false;
    };
    if snapshot == after {
        return false;
    }
    if live_composition.is_empty() {
        return true;
    }
    // The original unfinished string is leftover only after the caption left that string.
    live_composition == preserved && after != live_composition
}

/// Drops a cancelled composition that never produced a result string.
///
/// The start caption and caret stay until overlay commit finishes reading them.
/// The next composition replaces that snapshot because this composition is no longer active.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control that received `WM_IME_ENDCOMPOSITION`.
///
/// # Returns
/// * `()` - Cache is cleared when no unfinished `GCS_COMPSTR` remains.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// finish_inline_ime_composition(edit_hwnd);
/// ```
pub(super) fn finish_inline_ime_composition(edit_hwnd: HWND) {
    if read_ime_string(edit_hwnd, GCS_COMPSTR).is_empty() {
        CACHED_IME_COMPOSITION.with(|slot| slot.borrow_mut().clear());
    }
    COMPOSITION_ACTIVE.with(|flag| flag.set(false));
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

/// Returns the composition preserved for the current overlay commit, if any.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `String` - Preserved composition, or empty.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let composition = preserved_inline_ime_composition();
/// ```
fn preserved_inline_ime_composition() -> String {
    PRESERVED_IME_COMPOSITION.with(|slot| slot.borrow().clone())
}

/// Inserts unfinished IME text at the `EDIT` caret or selection.
///
/// # Arguments
/// * `caption` - Current `EDIT` caption.
/// * `insert` - Composition or result string to keep.
/// * `start` - UTF-16 selection start from `EM_GETSEL`.
/// * `end` - UTF-16 selection end from `EM_GETSEL`.
/// * `composition_in_caption` - `true` when the `EDIT` already shows the unfinished composition.
///
/// # Returns
/// * `String` - Caption with `insert` placed at the selection, unless that span already holds it.
///
/// # Errors / Exceptions
/// * None. Out-of-range selection indices are clamped to the caption.
///
/// # Examples
/// ```ignore
/// let text = insert_ime_at_selection("ab", "ni'hao", 1, 1, false);
/// assert_eq!(text, "ani'haob");
/// ```
pub(super) fn insert_ime_at_selection(
    caption: &str,
    insert: &str,
    start: u32,
    end: u32,
    composition_in_caption: bool,
) -> String {
    if insert.is_empty() {
        return caption.to_owned();
    }
    let mut wide: Vec<u16> = caption.encode_utf16().collect();
    let insert_wide: Vec<u16> = insert.encode_utf16().collect();
    let start = (start as usize).min(wide.len());
    let end = (end as usize).min(wide.len()).max(start);
    if end > start && wide[start..end] == insert_wide {
        return caption.to_owned();
    }
    // Inline composition sits before a collapsed caret only when the EDIT already shows it.
    // Matching committed text, such as a repeated `ni'hao`, must still keep the new composition.
    if composition_in_caption
        && start == end
        && start >= insert_wide.len()
        && wide[start - insert_wide.len()..start] == insert_wide
    {
        return caption.to_owned();
    }
    wide.splice(start..end, insert_wide);
    String::from_utf16_lossy(&wide)
}

/// Inputs used to merge an `EDIT` caption with unfinished IME text.
pub(super) struct ImeCommitMerge<'a> {
    /// Caption read before completing the IME.
    before: &'a str,
    /// Caption read after completing the IME and flushing its messages.
    after: &'a str,
    /// Unfinished composition string, such as Pinyin `ni'hao` or a remainder `hao`.
    composition: &'a str,
    /// Composition string captured before completing the IME.
    original_composition: &'a str,
    /// IME result string produced by completing the current composition.
    result: &'a str,
    /// UTF-16 caret or selection start.
    sel_start: u32,
    /// UTF-16 caret or selection end.
    sel_end: u32,
    /// `true` when the unchanged caption already shows the composition.
    composition_in_caption: bool,
}

/// Merges an `EDIT` caption with any IME composition that never landed in that caption.
///
/// # Arguments
/// * `input` - Captions, composition strings, result, caret, and whether composition is visible.
///
/// # Returns
/// * `String` - Caption to commit. A changed caption keeps a leftover original composition out,
///   but a remaining unfinished string is still inserted. An unchanged caption keeps the current
///   result or composition at the saved caret or selection.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let text = merge_ime_commit_text(&ImeCommitMerge {
///     before: "",
///     after: "",
///     composition: "ni'hao",
///     original_composition: "ni'hao",
///     result: "",
///     sel_start: 0,
///     sel_end: 0,
///     composition_in_caption: false,
/// });
/// assert_eq!(text, "ni'hao");
/// ```
pub(super) fn merge_ime_commit_text(input: &ImeCommitMerge<'_>) -> String {
    if input.after != input.before {
        // A partial conversion can write a prefix and leave a remainder in GCS_COMPSTR.
        if !input.composition.is_empty() && input.composition != input.original_composition {
            return insert_ime_at_selection(
                input.after,
                input.composition,
                input.sel_start,
                input.sel_end,
                input.composition_in_caption,
            );
        }
        return input.after.to_owned();
    }
    let insert = if !input.composition.is_empty() {
        input.composition
    } else {
        input.result
    };
    insert_ime_at_selection(
        input.after,
        insert,
        input.sel_start,
        input.sel_end,
        input.composition_in_caption,
    )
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

/// Reads the `EDIT` caret or selection as UTF-16 indices.
///
/// # Arguments
/// * `edit_hwnd` - Live inline `EDIT` control.
///
/// # Returns
/// * `(u32, u32)` - Selection start and end, or `(0, 0)` when the control cannot be queried.
///
/// # Safety
/// * `edit_hwnd` must be a live window on the UI thread.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (start, end) = inline_edit_selection(edit_hwnd);
/// ```
fn inline_edit_selection(edit_hwnd: HWND) -> (u32, u32) {
    let mut start = 0u32;
    let mut end = 0u32;
    // SAFETY: `edit_hwnd` is the live overlay; `EM_GETSEL` writes the two UTF-16 indices.
    unsafe {
        SendMessageW(
            edit_hwnd,
            EM_GETSEL,
            &mut start as *mut u32 as usize,
            &mut end as *mut u32 as isize,
        );
    }
    (start, end)
}

/// Dispatches queued IME messages for the inline `EDIT` so a result can reach the caption.
///
/// Non-IME messages stay in the queue, so a pending `Escape` cannot cancel the overlay
/// while focus loss is committing it.
///
/// # Arguments
/// * `edit_hwnd` - Inline `EDIT` control whose IME messages should be drained.
///
/// # Returns
/// * `()` - Pending IME messages for that control have been translated and dispatched.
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
        // SAFETY: Inspect the next queued message without removing later keyboard input.
        let pending = unsafe { PeekMessageW(&mut msg, edit_hwnd, 0, 0, PM_NOREMOVE) };
        if pending == 0 || !is_ime_flush_message(msg.message) {
            break;
        }
        // SAFETY: The same IME message is now removed and dispatched in queue order.
        let removed = unsafe { PeekMessageW(&mut msg, edit_hwnd, 0, 0, PM_REMOVE) };
        if removed == 0 {
            break;
        }
        // SAFETY: `msg` was filled by `PeekMessageW`.
        unsafe {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// Returns whether `msg` is an IME or IME-generated character message.
///
/// # Arguments
/// * `msg` - Window message id.
///
/// # Returns
/// * `bool` - `true` when the flush loop should dispatch the message.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(is_ime_flush_message(WM_CHAR));
/// ```
fn is_ime_flush_message(msg: u32) -> bool {
    msg == WM_CHAR
        || (WM_IME_STARTCOMPOSITION..=WM_IME_COMPOSITION).contains(&msg)
        || msg == WM_IME_ENDCOMPOSITION
        || (WM_IME_SETCONTEXT..=WM_IME_REQUEST).contains(&msg)
        || (WM_IME_KEYDOWN..=WM_IME_KEYUP).contains(&msg)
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
/// into the `EDIT`, and a still-unchanged caption keeps that snapshot at the caret so a tab
/// switch cannot drop `ni'hao` or paste it onto the next screenshot.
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
    COMPOSITION_COMMIT_LOCK.with(|flag| flag.set(true));
    let _commit_lock = CompositionCommitLock;
    preserve_inline_ime_composition(edit_hwnd);
    // SAFETY: `edit_hwnd` is the live `EDIT` control owned by this thread.
    let before = unsafe { read_window_text(edit_hwnd) };
    let (sel_start, sel_end) = inline_edit_selection(edit_hwnd);
    let mut composition = read_ime_string(edit_hwnd, GCS_COMPSTR);
    if composition.is_empty() {
        composition = preserved_inline_ime_composition();
    }
    let had_composition = !composition.is_empty();
    let original_composition = composition.clone();
    // Capture visibility before completing the IME. ENDCOMPOSITION can clear GCS_COMPSTR
    // during that completion, and the start snapshot must still be available.
    let original_in_caption = composition_is_in_caption(&before, &original_composition);
    complete_ime_composition(edit_hwnd);
    flush_inline_edit_messages(edit_hwnd);
    // SAFETY: `edit_hwnd` is still the live overlay while the commit text is read.
    let after = unsafe { read_window_text(edit_hwnd) };
    let live_composition = read_ime_string(edit_hwnd, GCS_COMPSTR);
    let preserved = preserved_inline_ime_composition();
    if focus_loss_already_stored_composition(
        pre_commit_caption().as_deref(),
        &after,
        &live_composition,
        &preserved,
    ) {
        // Focus loss already wrote the finished composition. Keep that caption even if
        // GCS_COMPSTR still holds the old unfinished string.
        if !live_composition.is_empty() {
            cancel_ime_composition(edit_hwnd);
            flush_inline_edit_messages(edit_hwnd);
            // SAFETY: `edit_hwnd` is still the live overlay after leftover composition is cancelled.
            return unsafe { read_window_text(edit_hwnd) };
        }
        return after;
    }
    // Read the result only after completing this composition, and only when that
    // composition is gone, so a leftover earlier result cannot replace `ni'hao`.
    let result = if had_composition && after == before && live_composition.is_empty() {
        read_ime_string(edit_hwnd, GCS_RESULTSTR)
    } else {
        String::new()
    };
    if !live_composition.is_empty() {
        composition = live_composition;
    }
    let (merge_start, merge_end) = if after != before {
        inline_edit_selection(edit_hwnd)
    } else {
        (sel_start, sel_end)
    };
    let composition_in_caption = if after != before && composition != original_composition {
        remainder_is_in_caption(
            &before,
            &after,
            &original_composition,
            &composition,
            merge_start,
            merge_end,
        )
    } else {
        original_in_caption
    };
    let merged = merge_ime_commit_text(&ImeCommitMerge {
        before: &before,
        after: &after,
        composition: &composition,
        original_composition: &original_composition,
        result: &result,
        sel_start: merge_start,
        sel_end: merge_end,
        composition_in_caption,
    });
    if merged != after {
        cancel_ime_composition(edit_hwnd);
        flush_inline_edit_messages(edit_hwnd);
    }
    merged
}

#[cfg(test)]
#[path = "inline_text_ime_tests.rs"]
mod tests;
