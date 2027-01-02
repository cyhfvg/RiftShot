//! Unit tests for copy-shortcut multi-select duplicate and unfinished-gesture skip.

use crate::editor::{WinEditorController, WinEditorTool};
use riftshot_core::annotate::Point2D;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

#[test]
fn copy_shortcut_duplicates_a_multi_selection_as_one_undo_step() {
    let base = RgbaImage::filled(80, 60, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    let first = editor
        .commit_stroke(
            &[Point2D::new(4.0, 4.0), Point2D::new(20.0, 16.0)],
            None,
            None,
        )
        .expect("first")
        .expect("id");
    let second = editor
        .commit_stroke(
            &[Point2D::new(30.0, 8.0), Point2D::new(48.0, 22.0)],
            None,
            None,
        )
        .expect("second")
        .expect("id");
    editor.selected_id = Some(first);
    editor.extra_ids = vec![second];
    assert!(super::selection::duplicate_multi_selection(&mut editor).expect("duplicate"));
    assert_eq!(editor.session.items().len(), 4);
    assert_eq!(editor.selected_count(), 2);
    assert!(editor.undo());
    assert_eq!(editor.session.items().len(), 2);
}

#[test]
fn copy_shortcut_skips_duplicate_during_an_unfinished_stroke() {
    assert!(!super::selection::copy_shortcut_gesture_blocks_duplicate(
        false, false, false
    ));
    assert!(super::selection::copy_shortcut_gesture_blocks_duplicate(
        true, false, false
    ));
    assert!(super::selection::copy_shortcut_gesture_blocks_duplicate(
        false, true, false
    ));
    assert!(super::selection::copy_shortcut_gesture_blocks_duplicate(
        false, false, true
    ));
}
