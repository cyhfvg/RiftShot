//! Unit tests for `WinEditorController` and responsive `EditorLayout`.

use crate::editor::{WinEditorController, WinEditorTool};
use crate::stitcher::WinStitchController;
use crate::ui::EditorLayout;
use riftshot_core::annotate::Point2D;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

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
fn win_editor_supports_all_13_tools_and_brush_polylines() {
    assert_eq!(WinEditorTool::all().len(), 13);
    let base = RgbaImage::filled(160, 120, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_stroke_and_font_size(5.0, 22.0);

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
    let txt_id = editor
        .commit_stroke(&[Point2D::new(20.0, 70.0)], Some("Hello".to_string()), None)
        .expect("text");
    assert_eq!(txt_id, Some(3));
    assert!(editor.select_at(25.0, 75.0).is_some());
    assert!(editor.move_selected(5.0, 5.0).expect("move"));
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
