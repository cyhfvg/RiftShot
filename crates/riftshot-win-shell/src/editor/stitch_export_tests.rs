//! Stitch export tests for per-tab Beautify frames and fail-closed queue updates.

use crate::editor::WinEditorWorkspace;
use crate::stitcher::WinStitchController;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

/// Replaces `queue` only when every tab export succeeds.
///
/// # Arguments
/// * `workspace` - Editor workspace whose tabs are exported.
/// * `queue` - Stitcher controller standing in for the live queue.
///
/// # Returns
/// * `bool` - `true` when the queue was replaced.
///
/// # Errors / Exceptions
/// * None. Export errors leave `queue` unchanged and return `false`.
///
/// # Examples
/// ```ignore
/// let replaced = replace_queue_from_tabs(&workspace, &mut queue);
/// ```
fn replace_queue_from_tabs(
    workspace: &WinEditorWorkspace,
    queue: &mut WinStitchController,
) -> bool {
    let Ok(items) = workspace.export_all_tabs() else {
        return false;
    };
    queue.clear();
    for (label, image) in items {
        queue.push_labeled(image, Some(label));
    }
    true
}

#[test]
fn mixed_tabs_export_each_visible_beautify_frame() {
    let mut ws = WinEditorWorkspace::new();
    ws.open_tab(
        RgbaImage::filled(100, 60, RgbaColor::rgb(29, 78, 216)).expect("tab a"),
        Some("Shot A".to_string()),
    );
    ws.open_tab(
        RgbaImage::filled(80, 40, RgbaColor::rgb(4, 120, 87)).expect("tab b"),
        Some("Shot B".to_string()),
    );

    {
        let tab_a = ws.tab_mut(0).expect("tab a mut");
        tab_a.beautify.enabled = true;
        tab_a.beautify.padding = 16;
        tab_a.beautify.shadow = false;
    }
    {
        let tab_b = ws.tab_mut(1).expect("tab b mut");
        tab_b.beautify.enabled = true;
        tab_b.beautify.padding = 32;
        tab_b.beautify.shadow = false;
    }

    let exported = ws.export_all_tabs().expect("mixed export");
    assert_eq!(exported.len(), 2);
    assert_eq!(exported[0].0, "Shot A");
    assert_eq!(exported[1].0, "Shot B");
    assert_eq!(
        (exported[0].1.width(), exported[0].1.height()),
        (132, 92),
        "tab A keeps its 16px Beautify padding"
    );
    assert_eq!(
        (exported[1].1.width(), exported[1].1.height()),
        (144, 104),
        "tab B keeps its 32px Beautify padding"
    );

    ws.tab_mut(1).expect("tab b raw").beautify.enabled = false;
    let mixed = ws.export_all_tabs().expect("one framed tab");
    assert_eq!((mixed[0].1.width(), mixed[0].1.height()), (132, 92));
    assert_eq!((mixed[1].1.width(), mixed[1].1.height()), (80, 40));
}

#[test]
fn stitch_export_error_does_not_mutate_queue() {
    crate::state::switch_language("en");
    let mut ws = WinEditorWorkspace::new();
    ws.open_tab(
        RgbaImage::filled(40, 20, RgbaColor::white()).expect("ok tab"),
        Some("Good".to_string()),
    );
    ws.open_tab(
        RgbaImage::filled(40, 20, RgbaColor::black()).expect("bad tab"),
        Some("Bad".to_string()),
    );
    ws.tab_mut(1).expect("bad").beautify.enabled = true;
    ws.tab_mut(1).expect("bad").beautify.padding = u32::MAX;

    let mut queue = WinStitchController::new();
    queue.push_labeled(
        RgbaImage::filled(12, 8, RgbaColor::rgb(1, 2, 3)).expect("prior"),
        Some("Keep".to_string()),
    );
    let before = queue.entries_summary();

    assert!(ws.export_all_tabs().is_err());
    assert!(!replace_queue_from_tabs(&ws, &mut queue));
    assert_eq!(queue.entries_summary(), before);
}
