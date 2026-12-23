//! Unit tests for unfinished IME composition commit merging.

use super::{
    COMPOSITION_ACTIVE, COMPOSITION_COMMIT_LOCK, COMPOSITION_START_CAPTION, COMPOSITION_START_SEL,
    ImeCommitMerge, composition_is_in_caption, composition_start_snapshot_should_replace,
    focus_loss_already_stored_composition, insert_ime_at_selection, merge_ime_commit_text,
    remainder_is_in_caption,
};

/// Clears composition-start state so one test cannot leak into the next.
fn reset_composition_start() {
    COMPOSITION_START_CAPTION.with(|slot| *slot.borrow_mut() = None);
    COMPOSITION_START_SEL.with(|slot| *slot.borrow_mut() = (0, 0));
    COMPOSITION_ACTIVE.with(|flag| flag.set(false));
    COMPOSITION_COMMIT_LOCK.with(|flag| flag.set(false));
}

/// An unfinished Pinyin composition is kept when completing the IME leaves the caption empty.
#[test]
fn unfinished_pinyin_is_kept_when_the_caption_does_not_change() {
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "",
            after: "",
            composition: "ni'hao",
            original_composition: "ni'hao",
            result: "",
            sel_start: 0,
            sel_end: 0,
            composition_in_caption: false,
        }),
        "ni'hao"
    );
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "Hello ",
            after: "Hello ",
            composition: "ni'hao",
            original_composition: "ni'hao",
            result: "",
            sel_start: 6,
            sel_end: 6,
            composition_in_caption: false,
        }),
        "Hello ni'hao"
    );
}

/// A converted IME result already in the caption is not mixed with the old composition.
#[test]
fn converted_ime_result_replaces_the_unfinished_composition() {
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "",
            after: "你好",
            composition: "ni'hao",
            original_composition: "ni'hao",
            result: "",
            sel_start: 0,
            sel_end: 0,
            composition_in_caption: true,
        }),
        "你好"
    );
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "",
            after: "",
            composition: "",
            original_composition: "",
            result: "你好",
            sel_start: 0,
            sel_end: 0,
            composition_in_caption: false,
        }),
        "你好"
    );
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "",
            after: "",
            composition: "ni'hao",
            original_composition: "ni'hao",
            result: "你好",
            sel_start: 0,
            sel_end: 0,
            composition_in_caption: false,
        }),
        "ni'hao"
    );
}

/// Earlier caption text that happens to match the composition does not hide new input.
#[test]
fn earlier_matching_text_does_not_drop_unfinished_composition() {
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "ni'hao ",
            after: "ni'hao ",
            composition: "ni'hao",
            original_composition: "ni'hao",
            result: "",
            sel_start: 7,
            sel_end: 7,
            composition_in_caption: false,
        }),
        "ni'hao ni'hao"
    );
}

/// Unfinished composition is inserted at the caret and replaces the current selection.
#[test]
fn unfinished_composition_is_inserted_at_the_caret() {
    assert_eq!(
        insert_ime_at_selection("ab", "ni'hao", 1, 1, false),
        "ani'haob"
    );
    assert_eq!(
        insert_ime_at_selection("abcd", "ni'hao", 1, 3, false),
        "ani'haod"
    );
}

/// Text after a collapsed caret is not treated as the unfinished composition.
#[test]
fn matching_text_after_the_caret_does_not_hide_composition() {
    assert_eq!(
        insert_ime_at_selection("ni'hao", "ni'hao", 0, 0, false),
        "ni'haoni'hao"
    );
    assert_eq!(
        insert_ime_at_selection("ni'hao", "ni'hao", 6, 6, true),
        "ni'hao"
    );
}

/// A repeated unfinished composition is kept when the caption still holds the earlier text.
#[test]
fn repeated_composition_is_kept_when_the_caption_lags() {
    assert_eq!(
        insert_ime_at_selection("ni'hao", "ni'hao", 6, 6, false),
        "ni'haoni'hao"
    );
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "ni'hao",
            after: "ni'hao",
            composition: "ni'hao",
            original_composition: "ni'hao",
            result: "",
            sel_start: 6,
            sel_end: 6,
            composition_in_caption: false,
        }),
        "ni'haoni'hao"
    );
}

/// A partial conversion keeps the unfinished remainder after the converted prefix.
#[test]
fn partial_conversion_keeps_the_unfinished_remainder() {
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "",
            after: "你",
            composition: "hao",
            original_composition: "nihao",
            result: "",
            sel_start: 1,
            sel_end: 1,
            composition_in_caption: false,
        }),
        "你hao"
    );
}

/// A remainder already shown before the caret is not inserted a second time.
#[test]
fn visible_remainder_is_not_inserted_twice() {
    assert_eq!(
        merge_ime_commit_text(&ImeCommitMerge {
            before: "nihao",
            after: "你hao",
            composition: "hao",
            original_composition: "nihao",
            result: "",
            sel_start: 4,
            sel_end: 4,
            composition_in_caption: true,
        }),
        "你hao"
    );
}

/// Composition visibility requires the unfinished string, not just a caption change.
#[test]
fn caption_change_alone_does_not_mark_composition_visible() {
    reset_composition_start();
    COMPOSITION_START_CAPTION.with(|slot| *slot.borrow_mut() = Some("hao".to_owned()));
    COMPOSITION_START_SEL.with(|slot| *slot.borrow_mut() = (3, 3));
    assert!(!composition_is_in_caption("你hao", "hao"));
    assert!(composition_is_in_caption("haonihao", "nihao"));
    reset_composition_start();
}

/// A partial conversion still treats a visible remainder as already in the caption.
#[test]
fn partial_conversion_keeps_a_visible_remainder_in_the_caption() {
    reset_composition_start();
    COMPOSITION_START_CAPTION.with(|slot| *slot.borrow_mut() = Some(String::new()));
    COMPOSITION_START_SEL.with(|slot| *slot.borrow_mut() = (0, 0));
    assert!(composition_is_in_caption("你hao", "hao"));
    assert!(!composition_is_in_caption("你", "hao"));
    assert!(remainder_is_in_caption(
        "nihao", "你hao", "nihao", "hao", 4, 4
    ));
    reset_composition_start();
}

/// After one composition ends, the next start replaces the saved caption and caret.
#[test]
fn finished_composition_allows_a_new_start_snapshot() {
    reset_composition_start();
    COMPOSITION_START_CAPTION.with(|slot| *slot.borrow_mut() = Some(String::new()));
    COMPOSITION_START_SEL.with(|slot| *slot.borrow_mut() = (0, 0));
    COMPOSITION_ACTIVE.with(|flag| flag.set(true));
    assert!(!composition_start_snapshot_should_replace());
    COMPOSITION_ACTIVE.with(|flag| flag.set(false));
    assert!(composition_start_snapshot_should_replace());
    COMPOSITION_COMMIT_LOCK.with(|flag| flag.set(true));
    assert!(!composition_start_snapshot_should_replace());
    reset_composition_start();
}

/// A leftover composition string is ignored after focus loss already stored the result.
#[test]
fn leftover_composition_is_ignored_after_focus_loss_wrote_the_result() {
    assert!(focus_loss_already_stored_composition(
        Some(""),
        "你好",
        "ni'hao",
        "ni'hao"
    ));
    assert!(focus_loss_already_stored_composition(
        Some("ni'hao"),
        "你好",
        "",
        "ni'hao"
    ));
}

/// A remaining composition that no longer matches the preserved string is still kept.
#[test]
fn remaining_composition_is_kept_when_the_caption_changed_partially() {
    assert!(!focus_loss_already_stored_composition(
        Some(""),
        "你",
        "hao",
        "ni'hao"
    ));
    assert!(!focus_loss_already_stored_composition(
        Some("ni'hao"),
        "ni'hao",
        "ni'hao",
        "ni'hao"
    ));
}
