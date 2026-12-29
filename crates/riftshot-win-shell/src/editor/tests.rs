//! Unit tests for `WinEditorController`, `WinEditorWorkspace`, and responsive `EditorLayout`.

use crate::editor::{WinEditorController, WinEditorTool, WinEditorWorkspace};
use crate::stitcher::WinStitchController;
use crate::ui::EditorLayout;
use riftshot_core::annotate::Point2D;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

#[test]
fn windows_draw_clamp_includes_the_far_image_edge() {
    let edge = crate::editor::clamp_draw_point(140.0, 90.0, 100, 80);
    assert_eq!((edge.x, edge.y), (100.0, 80.0));

    let base = RgbaImage::filled(100, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Crop);
    editor
        .commit_stroke(
            &[Point2D::new(0.0, 0.0), Point2D::new(100.0, 80.0)],
            None,
            None,
        )
        .expect("crop");
    assert_eq!(editor.image_dimensions(), (100, 80));

    let base = RgbaImage::filled(100, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    let id = editor
        .commit_stroke(
            &[Point2D::new(0.0, 0.0), Point2D::new(100.0, 80.0)],
            None,
            None,
        )
        .expect("rect")
        .expect("id");
    match &editor.session.items()[0].kind {
        riftshot_core::annotate::AnnotationKind::Rect { width, height, .. } => {
            assert_eq!((*width, *height), (100.0, 80.0));
        }
        other => panic!("expected rect {id}, got {other:?}"),
    }
}

#[test]
fn windows_shift_constrain_from_the_far_edge_stays_inside() {
    let start = Point2D::new(100.0, 80.0);
    let held =
        crate::editor::constrain_draw_point(WinEditorTool::Crop, start, start, true, 100, 80);
    assert_eq!((held.x, held.y), (100.0, 80.0));

    let inward = crate::editor::constrain_draw_point(
        WinEditorTool::Crop,
        start,
        Point2D::new(90.0, 70.0),
        true,
        100,
        80,
    );
    assert_eq!((inward.x, inward.y), (90.0, 70.0));

    let left_only = crate::editor::constrain_draw_point(
        WinEditorTool::Rect,
        start,
        Point2D::new(90.0, 80.0),
        true,
        100,
        80,
    );
    assert_eq!((left_only.x, left_only.y), (90.0, 70.0));

    let base = RgbaImage::filled(100, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Crop);
    editor
        .commit_stroke(&[start, inward], None, None)
        .expect("shift crop from the far edge stays in bounds");
    assert_eq!(editor.image_dimensions(), (10, 10));

    let line_end = crate::editor::constrain_draw_point(
        WinEditorTool::Line,
        start,
        Point2D::new(110.0, 80.0),
        true,
        100,
        80,
    );
    assert!(line_end.x <= 100.0 && line_end.y <= 80.0);
}

#[test]
fn windows_shift_square_from_inside_the_last_pixel_grows_inward() {
    let start = Point2D::new(99.5, 40.0);
    let end = crate::editor::constrain_draw_point(
        WinEditorTool::Crop,
        start,
        Point2D::new(99.5, 60.0),
        true,
        100,
        80,
    );
    assert_eq!((end.x, end.y), (79.5, 60.0));

    let base = RgbaImage::filled(100, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Crop);
    editor
        .commit_stroke(&[start, end], None, None)
        .expect("border shift crop stays above the 2px minimum");
    assert_eq!(editor.image_dimensions(), (20, 20));
}

#[test]
fn windows_shift_axis_line_on_the_image_edge_keeps_its_length() {
    let top_leftward = crate::editor::constrain_draw_point(
        WinEditorTool::Line,
        Point2D::new(40.0, 0.0),
        Point2D::new(10.0, 0.0),
        true,
        100,
        80,
    );
    assert_eq!((top_leftward.x, top_leftward.y), (10.0, 0.0));

    let left_downward = crate::editor::constrain_draw_point(
        WinEditorTool::Arrow,
        Point2D::new(0.0, 20.0),
        Point2D::new(0.0, 50.0),
        true,
        100,
        80,
    );
    assert_eq!((left_downward.x, left_downward.y), (0.0, 50.0));
}

#[test]
fn win_editor_and_stitch_controllers_operate_end_to_end() {
    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::StepNumber);
    let id = editor
        .commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None)
        .expect("commit")
        .expect("id");
    assert_eq!(id, 1);

    let annotated = editor.render();
    let mut stitch = WinStitchController::new();
    stitch.config_mut().gap = 10;
    stitch.queue_mut().push(annotated.clone());
    stitch.queue_mut().push(annotated);
    let plan = stitch.estimate().expect("plan");
    assert_eq!((plan.output_width, plan.output_height), (120, 170));
    let stitched = stitch.render().expect("render");
    assert_eq!((stitched.width(), stitched.height()), (120, 170));
}

#[test]
fn win_editor_supports_all_tools_and_brush_polylines() {
    assert_eq!(WinEditorTool::all().len(), 19);
    let base = RgbaImage::filled(160, 120, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_stroke_width(5.0);
    editor.set_font_size(22.0);
    assert_eq!(editor.stroke_width(), 5.0);
    assert_eq!(editor.font_size(), 22.0);

    editor.set_tool(WinEditorTool::MosaicBrush);
    let mb_id = editor
        .commit_stroke(
            &[
                Point2D::new(10.0, 10.0),
                Point2D::new(30.0, 25.0),
                Point2D::new(50.0, 40.0),
            ],
            None,
            None,
        )
        .expect("mosaic brush");
    assert_eq!(mb_id, Some(1));

    editor.set_tool(WinEditorTool::BlurBrush);
    let bb_id = editor
        .commit_stroke(
            &[Point2D::new(60.0, 20.0), Point2D::new(90.0, 60.0)],
            None,
            None,
        )
        .expect("blur brush");
    assert_eq!(bb_id, Some(2));

    editor.set_tool(WinEditorTool::Text);
    editor.set_font_family(Some("Consolas".to_string()));
    let txt_id = editor
        .commit_stroke(&[Point2D::new(20.0, 70.0)], Some("Hello".to_string()), None)
        .expect("text");
    assert_eq!(txt_id, Some(3));
    assert!(editor.select_at(25.0, 75.0).is_some());
    assert!(editor.move_selected(5.0, 5.0).expect("move"));
    editor.set_tool(WinEditorTool::Pen);
    let pen_id = editor
        .commit_stroke(
            &[
                Point2D::new(15.0, 15.0),
                Point2D::new(35.0, 20.0),
                Point2D::new(55.0, 30.0),
            ],
            None,
            None,
        )
        .expect("pen");
    assert_eq!(pen_id, Some(4));
    let rendered = editor.render();
    assert_eq!(rendered.pixel(15, 15), Some(RgbaColor::rgb(235, 55, 50)));

    editor.set_tool(WinEditorTool::Eraser);
    editor.set_stroke_width(20.0);
    let erased = editor
        .commit_stroke(
            &[Point2D::new(15.0, 15.0), Point2D::new(35.0, 20.0)],
            None,
            None,
        )
        .expect("eraser");
    assert_eq!(erased, Some(5));
    let after = editor.render();
    assert_eq!(after.pixel(15, 15), Some(RgbaColor::white()));
    assert_eq!(after.pixel(55, 30), Some(RgbaColor::rgb(235, 55, 50)));

    editor.set_tool(WinEditorTool::Crop);
    editor.set_stroke_width(3.0);
    let cropped = editor
        .commit_stroke(
            &[Point2D::new(4.0, 4.0), Point2D::new(40.0, 30.0)],
            None,
            None,
        )
        .expect("crop");
    assert!(cropped.is_none());
}

#[test]
fn editor_crop_rounds_fractional_drag_edges() {
    let base = RgbaImage::filled(40, 30, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Crop);
    editor
        .commit_stroke(
            &[Point2D::new(4.6, 5.4), Point2D::new(20.4, 18.6)],
            None,
            None,
        )
        .expect("crop");
    assert_eq!(editor.image_dimensions(), (15, 14));
}

#[test]
fn selection_drag_undoes_as_one_step() {
    let base = RgbaImage::filled(160, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::StepNumber);
    editor
        .commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None)
        .expect("commit")
        .expect("id");
    assert!(editor.select_at(40.0, 40.0).is_some());
    editor.begin_move_gesture();
    assert!(editor.move_selected(20.0, 0.0).expect("move"));
    assert!(editor.move_selected(20.0, 0.0).expect("move"));
    editor.end_move_gesture();
    assert!(editor.select_at(40.0, 40.0).is_none());
    assert!(editor.undo());
    assert!(
        editor.select_at(40.0, 40.0).is_some(),
        "one undo must restore the pre-drag step badge"
    );
}

#[test]
fn ending_a_move_gesture_lets_the_next_edit_undo_on_its_own() {
    let base = RgbaImage::filled(160, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::StepNumber);
    editor
        .commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None)
        .expect("commit")
        .expect("id");
    assert!(editor.select_at(40.0, 40.0).is_some());
    editor.begin_move_gesture();
    assert!(editor.move_selected(20.0, 0.0).expect("move"));
    editor.end_move_gesture();
    editor.set_tool(WinEditorTool::Rect);
    editor
        .commit_drag(Point2D::new(10.0, 10.0), Point2D::new(40.0, 30.0), None)
        .expect("rect")
        .expect("id");
    assert!(editor.undo());
    assert_eq!(
        editor.session.items().len(),
        1,
        "undo after a closed move must remove only the later rectangle"
    );
    assert!(editor.select_at(60.0, 40.0).is_some());
}

#[test]
fn undo_of_removed_shape_clears_the_selection() {
    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    let id = editor
        .commit_drag(Point2D::new(10.0, 10.0), Point2D::new(40.0, 30.0), None)
        .expect("commit")
        .expect("id");
    assert_eq!(editor.selected_id(), Some(id));
    editor.begin_move_gesture();
    assert!(editor.move_selected(8.0, 0.0).expect("move"));
    editor.end_move_gesture();
    assert!(editor.undo());
    assert_eq!(editor.selected_id(), Some(id));
    assert!(editor.undo());
    assert!(editor.selected_id().is_none());
    assert!(!editor.delete_selected().expect("delete"));
}

#[test]
fn text_font_family_and_size_are_independent_of_stroke_and_restyle_selected_text() {
    let base = RgbaImage::filled(200, 120, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_stroke_width(14.0);
    editor.set_font_family(Some("Georgia".to_string()));
    editor.set_font_size(32.0);
    assert_eq!(editor.stroke_width(), 14.0);
    assert_eq!(editor.font_family(), Some("Georgia"));
    assert_eq!(editor.font_size(), 32.0);

    editor.set_tool(WinEditorTool::Text);
    editor
        .commit_stroke(
            &[Point2D::new(24.0, 24.0)],
            Some("Headline".to_string()),
            None,
        )
        .expect("commit text");
    let (txt, fam, size, col) = editor.selected_text_style().expect("selected text");
    assert_eq!(txt, "Headline");
    assert_eq!(fam.as_deref(), Some("Georgia"));
    assert_eq!(size, 32.0);
    assert_eq!(col, RgbaColor::rgb(235, 55, 50));

    // Restyle selected Text annotation live and verify Undo/Redo restores prior style
    editor.set_font_family(Some("Consolas".to_string()));
    editor.set_font_size(48.0);
    editor.set_color(RgbaColor::rgb(10, 132, 255));
    assert!(editor.apply_style_to_selected_text(None).expect("restyle"));
    let (_, fam2, size2, col2) = editor.selected_text_style().expect("updated text");
    assert_eq!(fam2.as_deref(), Some("Consolas"));
    assert_eq!(size2, 48.0);
    assert_eq!(col2, RgbaColor::rgb(10, 132, 255));

    assert!(editor.undo());
    let (_, fam_undo, size_undo, _) = editor.selected_text_style().expect("undone text");
    assert_eq!(fam_undo.as_deref(), Some("Georgia"));
    assert_eq!(size_undo, 32.0);
}

#[test]
fn shared_style_chips_follow_the_selected_annotation() {
    use riftshot_core::annotate::LineStyle;

    let mut ws = WinEditorWorkspace::new();
    ws.open_tab(
        RgbaImage::filled(200, 120, RgbaColor::white()).expect("img"),
        Some("A".into()),
    );
    ws.set_font_family(Some("Georgia".into()));
    ws.set_font_size(32.0);
    ws.set_tool(WinEditorTool::Text);
    ws.active_tab_mut()
        .expect("tab")
        .ctrl
        .commit_stroke(&[Point2D::new(24.0, 24.0)], Some("Headline".into()), None)
        .expect("text");
    ws.set_font_family(Some("Consolas".into()));
    ws.set_font_size(12.0);
    assert!(ws.sync_shared_styles_from_selection());
    assert_eq!(ws.font_family(), Some("Georgia"));
    assert_eq!(ws.font_size(), 32.0);
    assert!(!ws.sync_shared_styles_from_selection());

    ws.set_tool(WinEditorTool::Rect);
    ws.set_color(RgbaColor::rgb(1, 2, 3));
    ws.set_stroke_width(8.0);
    ws.set_line_style(LineStyle::Dashed);
    ws.active_tab_mut()
        .expect("tab")
        .ctrl
        .commit_drag(Point2D::new(8.0, 8.0), Point2D::new(40.0, 30.0), None)
        .expect("rect");
    ws.set_color(RgbaColor::rgb(9, 9, 9));
    ws.set_stroke_width(2.0);
    ws.set_line_style(LineStyle::Solid);
    assert!(ws.sync_shared_styles_from_selection());
    assert_eq!(ws.color(), RgbaColor::rgb(1, 2, 3));
    assert_eq!(ws.stroke_width(), 8.0);
    assert_eq!(ws.line_style(), LineStyle::Dashed);
}

#[test]
fn callout_chip_follows_selection_after_tab_switch_and_undo() {
    use riftshot_core::annotate::RasterTextBitmap;
    use riftshot_core::annotate::TextBoxStyle;

    let bmp = RasterTextBitmap {
        width: 8,
        height: 8,
        rgba: std::sync::Arc::from([0, 0, 0, 255].repeat(64)),
    };
    let mut ws = WinEditorWorkspace::new();
    ws.open_tab(
        RgbaImage::filled(220, 120, RgbaColor::white()).expect("img"),
        Some("A".into()),
    );
    ws.set_tool(WinEditorTool::Callout);
    ws.active_tab_mut()
        .expect("tab")
        .ctrl
        .commit_stroke(
            &[Point2D::new(10.0, 80.0), Point2D::new(40.0, 20.0)],
            Some("Card".into()),
            Some(bmp.clone()),
        )
        .expect("callout")
        .expect("id");
    ws.set_callout_style(TextBoxStyle::SolidPill);
    assert!(super::selection::sync_selected_callout_style(&mut ws));
    assert_eq!(ws.callout_style(), TextBoxStyle::LightCard);

    ws.open_tab(
        RgbaImage::filled(220, 120, RgbaColor::white()).expect("img2"),
        Some("B".into()),
    );
    ws.set_callout_style(TextBoxStyle::SolidPill);
    ws.set_tool(WinEditorTool::Callout);
    ws.active_tab_mut()
        .expect("tab b")
        .ctrl
        .commit_stroke(
            &[Point2D::new(12.0, 80.0), Point2D::new(48.0, 24.0)],
            Some("Pill".into()),
            Some(bmp),
        )
        .expect("second")
        .expect("id");
    assert!(ws.select_tab(0));
    ws.set_callout_style(TextBoxStyle::TransparentHalo);
    assert!(super::selection::sync_selected_callout_style(&mut ws));
    assert_eq!(ws.callout_style(), TextBoxStyle::LightCard);
    assert!(ws.select_tab(1));
    assert!(super::selection::sync_selected_callout_style(&mut ws));
    assert_eq!(ws.callout_style(), TextBoxStyle::SolidPill);

    assert!(
        super::selection::apply_callout_style_to_selected(
            &mut ws.active_tab_mut().expect("tab b").ctrl,
            TextBoxStyle::LightCard,
        )
        .expect("restyle")
    );
    ws.set_callout_style(TextBoxStyle::LightCard);
    assert!(ws.active_tab_mut().expect("tab b").ctrl.undo());
    assert!(super::selection::sync_selected_callout_style(&mut ws));
    assert_eq!(ws.callout_style(), TextBoxStyle::SolidPill);
}

#[test]
fn callout_style_chip_updates_selected_callouts_only() {
    use riftshot_core::annotate::RasterTextBitmap;
    use riftshot_core::annotate::TextBoxStyle;

    let base = RgbaImage::filled(220, 120, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    let bmp = RasterTextBitmap {
        width: 8,
        height: 8,
        rgba: std::sync::Arc::from([0, 0, 0, 255].repeat(64)),
    };
    editor.set_tool(WinEditorTool::Callout);
    let first = editor
        .commit_stroke(
            &[Point2D::new(10.0, 80.0), Point2D::new(30.0, 20.0)],
            Some("One".into()),
            Some(bmp.clone()),
        )
        .expect("first")
        .expect("id");
    editor.selected_id = None;
    let second = editor
        .commit_stroke(
            &[Point2D::new(120.0, 80.0), Point2D::new(140.0, 20.0)],
            Some("Two".into()),
            Some(bmp),
        )
        .expect("second")
        .expect("id");
    editor.set_tool(WinEditorTool::Text);
    editor
        .commit_drag(
            Point2D::new(8.0, 8.0),
            Point2D::new(8.0, 8.0),
            Some("Plain".into()),
        )
        .expect("text")
        .expect("id");
    editor.selected_id = Some(first);
    editor.extra_ids = vec![second];
    editor.set_callout_style(TextBoxStyle::SolidPill);
    let current = super::selection::primary_callout_style(&editor).expect("callout");
    assert_eq!(current, TextBoxStyle::LightCard);
    assert!(
        super::selection::apply_callout_style_to_selected(
            &mut editor,
            super::selection::next_callout_style(current),
        )
        .expect("style")
    );
    for id in [first, second] {
        match &editor
            .session
            .items()
            .iter()
            .find(|item| item.id == id)
            .unwrap()
            .kind
        {
            riftshot_core::annotate::AnnotationKind::Callout { style, text, .. } => {
                assert_eq!(*style, TextBoxStyle::TransparentHalo);
                assert!(text == "One" || text == "Two");
            }
            other => panic!("expected callout, got {other:?}"),
        }
    }
    assert!(editor.undo());
    match &editor
        .session
        .items()
        .iter()
        .find(|item| item.id == second)
        .unwrap()
        .kind
    {
        riftshot_core::annotate::AnnotationKind::Callout { style, .. } => {
            assert_ne!(*style, TextBoxStyle::TransparentHalo);
        }
        other => panic!("expected callout, got {other:?}"),
    }
}

#[test]
fn selected_callout_style_and_resize_bitmap_replace_keep_the_anchor() {
    use riftshot_core::annotate::RasterTextBitmap;
    use riftshot_core::capture_math::ResizeHandle;

    let base = RgbaImage::filled(160, 120, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Callout);
    editor
        .commit_stroke(
            &[Point2D::new(20.0, 80.0), Point2D::new(40.0, 30.0)],
            Some("Note".to_string()),
            Some(RasterTextBitmap {
                width: 20,
                height: 10,
                rgba: std::sync::Arc::from([255, 0, 0, 255].repeat(200)),
            }),
        )
        .expect("commit callout");
    let (txt, _, _, _) = editor.selected_text_style().expect("callout style");
    assert_eq!(txt, "Note");

    editor.begin_move_gesture();
    editor
        .resize_selected(ResizeHandle::TopLeft, -4.0, -4.0)
        .expect("resize");
    let replaced = editor
        .replace_selected_text_bitmap(
            ResizeHandle::TopLeft,
            RasterTextBitmap {
                width: 24,
                height: 12,
                rgba: std::sync::Arc::from([0, 255, 0, 255].repeat(288)),
            },
        )
        .expect("replace bitmap");
    editor.end_move_gesture();
    assert!(replaced);
    match &editor.session.items()[0].kind {
        riftshot_core::annotate::AnnotationKind::Callout {
            raster_bitmap: Some(bmp),
            ..
        } => {
            assert_eq!((bmp.width, bmp.height), (24, 12));
        }
        other => panic!("expected callout, got {other:?}"),
    }
}

#[test]
fn multi_tab_editor_workspace_isolates_history_and_exports_tabs_for_stitching() {
    crate::state::switch_language("en");
    let mut ws = WinEditorWorkspace::new();
    assert!(!ws.can_stitch_tabs());

    let idx0 = ws.open_tab(
        RgbaImage::filled(100, 60, RgbaColor::white()).expect("img0"),
        Some("Shot A".to_string()),
    );
    assert_eq!(idx0, 0);
    assert!(!ws.can_stitch_tabs());

    // Add an annotation to Tab 0
    ws.set_tool(WinEditorTool::StepNumber);
    ws.active_tab_mut()
        .expect("tab0")
        .ctrl
        .commit_drag(Point2D::new(30.0, 30.0), Point2D::new(30.0, 30.0), None)
        .expect("step");

    // Open Tab 1 -> Stitch Tabs becomes enabled (>= 2 tabs)
    let idx1 = ws.open_tab(
        RgbaImage::filled(100, 80, RgbaColor::rgb(240, 244, 248)).expect("img1"),
        Some("Shot B".to_string()),
    );
    assert_eq!(idx1, 1);
    assert!(ws.can_stitch_tabs());
    assert_eq!(ws.active_index(), 1);
    // Active tool/style propagated to new tab while Tab 1's own Undo stack is empty
    assert_eq!(
        ws.active_tab().expect("tab1").ctrl.tool(),
        WinEditorTool::StepNumber
    );
    assert!(!ws.active_tab_mut().expect("tab1").ctrl.undo());

    // Render all tabs preserves tab order, titles, and dimensions
    let rendered = ws.export_all_tabs().expect("export");
    assert_eq!(rendered.len(), 2);
    assert_eq!(rendered[0].0, "Shot A");
    assert_eq!((rendered[0].1.width(), rendered[0].1.height()), (100, 60));
    assert_eq!(rendered[1].0, "Shot B");
    assert_eq!((rendered[1].1.width(), rendered[1].1.height()), (100, 80));

    // Verify rendered tabs stitch cleanly end-to-end
    let mut stitch = WinStitchController::new();
    for (label, img) in rendered {
        stitch.push_labeled(img, Some(label));
    }
    let stitched = stitch.render().expect("stitch");
    assert_eq!((stitched.width(), stitched.height()), (100, 140));

    // Switch back to Tab 0 and undo only Tab 0
    assert!(ws.select_tab(0));
    assert!(ws.active_tab_mut().expect("tab0").ctrl.undo());

    // Closing tabs disables Stitch Tabs below 2 and reports empty on last tab
    assert!(ws.close_tab(0));
    assert!(!ws.can_stitch_tabs());
    assert_eq!(ws.tabs().len(), 1);
    assert!(!ws.close_tab(0));
    assert!(ws.tabs().is_empty());
}

#[test]
fn editor_tabs_move_preserves_active_session_scroll_and_stitch_order() {
    let mut ws = WinEditorWorkspace::new();
    ws.open_tab(
        RgbaImage::filled(40, 20, RgbaColor::white()).expect("a"),
        Some("A".to_string()),
    );
    ws.open_tab(
        RgbaImage::filled(40, 20, RgbaColor::black()).expect("b"),
        Some("B".to_string()),
    );
    ws.open_tab(
        RgbaImage::filled(40, 20, RgbaColor::rgb(1, 2, 3)).expect("c"),
        Some("C".to_string()),
    );

    assert!(ws.select_tab(0));
    ws.set_tool(WinEditorTool::StepNumber);
    ws.active_tab_mut()
        .expect("tab A")
        .ctrl
        .commit_drag(Point2D::new(8.0, 8.0), Point2D::new(8.0, 8.0), None)
        .expect("step");
    ws.active_tab_mut().expect("tab A").scroll_x = 15;

    assert!(ws.move_tab(0, 2));
    assert_eq!(
        ws.tabs()
            .iter()
            .map(|tab| tab.title.as_str())
            .collect::<Vec<_>>(),
        ["B", "C", "A"]
    );
    assert_eq!(ws.active_index(), 2);
    assert_eq!(ws.active_tab().expect("active").scroll_x, 15);
    assert!(ws.active_tab_mut().expect("active").ctrl.undo());

    assert!(ws.move_tab(0, 2));
    assert_eq!(
        ws.tabs()
            .iter()
            .map(|tab| tab.title.as_str())
            .collect::<Vec<_>>(),
        ["C", "A", "B"]
    );
    assert_eq!(ws.active_tab().expect("active").title, "A");
    assert_eq!(ws.active_index(), 1);

    assert!(ws.move_tab(2, 0));
    assert_eq!(
        ws.tabs()
            .iter()
            .map(|tab| tab.title.as_str())
            .collect::<Vec<_>>(),
        ["B", "C", "A"]
    );
    assert_eq!(ws.active_index(), 2);
    assert_eq!(
        ws.export_all_tabs()
            .expect("export")
            .into_iter()
            .map(|(title, _)| title)
            .collect::<Vec<_>>(),
        ["B", "C", "A"]
    );

    assert!(!ws.move_tab(0, 0));
    assert!(!ws.move_tab(9, 0));
    assert!(!ws.move_tab(0, 9));

    let spans = [(0, 40), (48, 88), (96, 136)];
    assert_eq!(WinEditorWorkspace::tab_drop_index(5, &spans), Some(0));
    assert_eq!(WinEditorWorkspace::tab_drop_index(100, &spans), Some(2));
    assert_eq!(WinEditorWorkspace::tab_drop_index(-20, &spans), Some(0));
    assert_eq!(WinEditorWorkspace::tab_drop_index(400, &spans), Some(2));
    assert_eq!(WinEditorWorkspace::tab_drop_index(44, &spans), Some(0));
    assert_eq!(WinEditorWorkspace::tab_drop_index(0, &[]), None);
}

#[test]
fn editor_layout_accommodates_all_toolbar_buttons_at_wide_and_narrow_widths() {
    let wide = EditorLayout::compute(1040, 700, 96);
    assert_eq!(wide.top_bar.height, 42);
    assert_eq!(wide.canvas.y, 42);
    assert_eq!(wide.bottom_bar.bottom(), 700);

    let narrow = EditorLayout::compute(720, 500, 96);
    assert_eq!(narrow.top_bar.height, 76);
    assert_eq!(narrow.canvas.y, 76);
    assert_eq!(narrow.bottom_bar.bottom(), 500);
}

#[test]
fn selected_shape_style_reports_color_width_and_dash() {
    use riftshot_core::annotate::LineStyle;

    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    editor.set_color(RgbaColor::rgb(1, 2, 3));
    editor.set_stroke_width(8.0);
    editor.set_line_style(LineStyle::Dashed);
    editor
        .commit_drag(Point2D::new(10.0, 10.0), Point2D::new(40.0, 30.0), None)
        .expect("commit")
        .expect("id");
    let (color, width, style) = editor.selected_shape_style().expect("shape style");
    assert_eq!(color, RgbaColor::rgb(1, 2, 3));
    assert_eq!(width, 8.0);
    assert_eq!(style, Some(LineStyle::Dashed));
}

#[test]
fn rewrite_text_annotation_keeps_the_overlay_style() {
    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Text);
    editor.set_font_family(Some("Arial".to_string()));
    editor.set_font_size(28.0);
    editor.set_color(RgbaColor::rgb(10, 20, 30));
    let id = editor
        .commit_drag(
            Point2D::new(20.0, 20.0),
            Point2D::new(20.0, 20.0),
            Some("Hello".into()),
        )
        .expect("commit")
        .expect("id");
    editor.set_font_family(Some("Georgia".to_string()));
    editor.set_font_size(16.0);
    editor.set_color(RgbaColor::rgb(200, 0, 0));
    assert!(
        editor
            .rewrite_text_annotation(
                id,
                "Hi".into(),
                Some("Arial".to_string()),
                28.0,
                RgbaColor::rgb(10, 20, 30),
                None,
            )
            .expect("rewrite")
    );
    let (txt, fam, size, col) = editor.selected_text_style().expect("rewritten text");
    assert_eq!(txt, "Hi");
    assert_eq!(fam.as_deref(), Some("Arial"));
    assert_eq!(size, 28.0);
    assert_eq!(col, RgbaColor::rgb(10, 20, 30));
}

#[test]
fn restyle_highlighter_keeps_width_until_toolbar_stroke_changes() {
    use riftshot_core::annotate::{AnnotationKind, LineStyle, highlighter_nib_width};

    let base = RgbaImage::filled(120, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Highlighter);
    editor.set_color(RgbaColor::rgb(255, 220, 0));
    editor.set_stroke_width(3.0);
    editor
        .commit_drag(Point2D::new(10.0, 20.0), Point2D::new(80.0, 20.0), None)
        .expect("commit")
        .expect("id");
    editor
        .restyle_selected(RgbaColor::rgb(0, 120, 255), 3.0, LineStyle::Solid)
        .expect("color restyle");
    match &editor.session.items()[0].kind {
        AnnotationKind::Highlighter {
            color,
            stroke_width,
            ..
        } => {
            assert_eq!(*color, RgbaColor::new(0, 120, 255, 145));
            assert_eq!(*stroke_width, highlighter_nib_width(3.0));
        }
        other => panic!("expected highlighter, got {other:?}"),
    }
    editor
        .restyle_selected_from_toolbar(RgbaColor::rgb(0, 120, 255), 8.0, LineStyle::Solid)
        .expect("stroke restyle");
    match &editor.session.items()[0].kind {
        AnnotationKind::Highlighter { stroke_width, .. } => {
            assert_eq!(*stroke_width, highlighter_nib_width(8.0));
        }
        other => panic!("expected highlighter, got {other:?}"),
    }
}

#[test]
fn stroke_or_dash_restyle_does_not_rewrite_selected_text() {
    use riftshot_core::annotate::LineStyle;

    let base = RgbaImage::filled(160, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Text);
    editor.set_font_size(20.0);
    editor.set_color(RgbaColor::rgb(10, 20, 30));
    editor
        .commit_drag(
            Point2D::new(12.0, 12.0),
            Point2D::new(12.0, 12.0),
            Some("Hi".into()),
        )
        .expect("commit")
        .expect("id");
    let before = editor.selected_text_style().expect("text");
    let changed = editor
        .restyle_selected_from_toolbar(RgbaColor::rgb(255, 0, 0), 22.0, LineStyle::Dashed)
        .expect("stroke");
    assert!(!changed);
    assert_eq!(editor.selected_text_style().expect("still text"), before);
    assert!(editor.undo());
    assert!(editor.selected_text_style().is_none());
}

#[test]
fn color_restyle_updates_every_selected_text() {
    let base = RgbaImage::filled(200, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Text);
    editor.set_color(RgbaColor::rgb(10, 20, 30));
    let primary = editor
        .commit_drag(
            Point2D::new(8.0, 8.0),
            Point2D::new(8.0, 8.0),
            Some("A".into()),
        )
        .expect("commit")
        .expect("id");
    editor.selected_id = None;
    let extra = editor
        .commit_drag(
            Point2D::new(80.0, 8.0),
            Point2D::new(80.0, 8.0),
            Some("B".into()),
        )
        .expect("commit")
        .expect("id");
    editor.selected_id = Some(primary);
    editor.extra_ids.push(extra);
    editor.set_font_family(Some("Consolas".to_string()));
    editor.set_font_size(48.0);
    editor.set_color(RgbaColor::rgb(0, 90, 200));
    let before: Vec<_> = editor
        .selected_text_contents()
        .into_iter()
        .map(|(id, _, family, size, _)| (id, family, size))
        .collect();
    let rasters: Vec<_> = before.iter().map(|(id, _, _)| (*id, None)).collect();
    assert_eq!(rasters.len(), 2);
    assert!(
        editor
            .apply_style_to_text_ids(&rasters, false)
            .expect("recolor both")
    );
    for (id, family, size) in &before {
        let item = editor
            .session
            .items()
            .iter()
            .find(|item| item.id == *id)
            .expect("text");
        match &item.kind {
            riftshot_core::annotate::AnnotationKind::Text {
                text_color,
                font_family,
                font_size,
                ..
            } => {
                assert_eq!(*text_color, RgbaColor::rgb(0, 90, 200));
                assert_eq!(font_family, family);
                assert_eq!(*font_size, *size);
            }
            other => panic!("expected text, got {other:?}"),
        }
    }
    assert!(editor.undo());
    let restored = editor
        .session
        .items()
        .iter()
        .find(|item| item.id == extra)
        .and_then(|item| match &item.kind {
            riftshot_core::annotate::AnnotationKind::Text { text_color, .. } => Some(*text_color),
            _ => None,
        })
        .expect("extra text");
    assert_eq!(restored, RgbaColor::rgb(10, 20, 30));
}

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
