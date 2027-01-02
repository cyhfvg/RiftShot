//! Style-bar restyle tests for mixed Windows selections.

use crate::editor::{WinEditorController, WinEditorTool};
use riftshot_core::annotate::{AnnotationKind, LineStyle, Point2D};
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

fn rect_style(editor: &WinEditorController, id: u64) -> (RgbaColor, f32, LineStyle) {
    let item = editor
        .session
        .items()
        .iter()
        .find(|item| item.id == id)
        .expect("rect");
    match &item.kind {
        AnnotationKind::Rect {
            stroke_color,
            stroke_width,
            line_style,
            ..
        } => (*stroke_color, *stroke_width, *line_style),
        other => panic!("expected rect, got {other:?}"),
    }
}

#[test]
fn color_edit_keeps_each_selected_mark_stroke_and_dash() {
    let base = RgbaImage::filled(160, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    editor.set_color(RgbaColor::rgb(200, 0, 0));
    editor.set_stroke_width(3.0);
    editor.set_line_style(LineStyle::Solid);
    let first = editor
        .commit_stroke(
            &[Point2D::new(8.0, 8.0), Point2D::new(40.0, 28.0)],
            None,
            None,
        )
        .expect("first")
        .expect("id");
    editor.set_color(RgbaColor::rgb(0, 0, 200));
    editor.set_stroke_width(8.0);
    editor.set_line_style(LineStyle::Dashed);
    let second = editor
        .commit_stroke(
            &[Point2D::new(60.0, 12.0), Point2D::new(100.0, 36.0)],
            None,
            None,
        )
        .expect("second")
        .expect("id");
    editor.selected_id = Some(first);
    editor.extra_ids.push(second);
    editor.set_color(RgbaColor::rgb(0, 140, 40));
    editor.set_stroke_width(3.0);
    editor.set_line_style(LineStyle::Solid);
    assert!(
        editor
            .recolor_selected(RgbaColor::rgb(0, 140, 40))
            .expect("recolor")
    );
    assert_eq!(
        rect_style(&editor, first),
        (RgbaColor::rgb(0, 140, 40), 3.0, LineStyle::Solid)
    );
    assert_eq!(
        rect_style(&editor, second),
        (RgbaColor::rgb(0, 140, 40), 8.0, LineStyle::Dashed)
    );
}

#[test]
fn stroke_edit_keeps_each_selected_mark_color_and_dash() {
    let base = RgbaImage::filled(160, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    editor.set_color(RgbaColor::rgb(200, 0, 0));
    editor.set_stroke_width(3.0);
    editor.set_line_style(LineStyle::Solid);
    let first = editor
        .commit_stroke(
            &[Point2D::new(8.0, 8.0), Point2D::new(40.0, 28.0)],
            None,
            None,
        )
        .expect("first")
        .expect("id");
    editor.set_color(RgbaColor::rgb(0, 0, 200));
    editor.set_stroke_width(8.0);
    editor.set_line_style(LineStyle::Dashed);
    let second = editor
        .commit_stroke(
            &[Point2D::new(60.0, 12.0), Point2D::new(100.0, 36.0)],
            None,
            None,
        )
        .expect("second")
        .expect("id");
    editor.selected_id = Some(first);
    editor.extra_ids.push(second);
    assert!(editor.restroke_selected_from_toolbar(14.0).expect("stroke"));
    assert_eq!(
        rect_style(&editor, first),
        (RgbaColor::rgb(200, 0, 0), 14.0, LineStyle::Solid)
    );
    assert_eq!(
        rect_style(&editor, second),
        (RgbaColor::rgb(0, 0, 200), 14.0, LineStyle::Dashed)
    );
}

#[test]
fn mixed_text_and_shape_recolor_is_one_undo_step() {
    let base = RgbaImage::filled(180, 80, RgbaColor::white()).expect("valid");
    let mut editor = WinEditorController::new(base);
    editor.set_tool(WinEditorTool::Rect);
    editor.set_color(RgbaColor::rgb(200, 0, 0));
    editor.set_stroke_width(4.0);
    let shape = editor
        .commit_stroke(
            &[Point2D::new(8.0, 8.0), Point2D::new(48.0, 32.0)],
            None,
            None,
        )
        .expect("rect")
        .expect("id");
    editor.set_tool(WinEditorTool::Text);
    editor.set_color(RgbaColor::rgb(10, 20, 30));
    let text = editor
        .commit_drag(
            Point2D::new(70.0, 12.0),
            Point2D::new(70.0, 12.0),
            Some("Hi".into()),
        )
        .expect("text")
        .expect("id");
    editor.selected_id = Some(shape);
    editor.extra_ids.push(text);
    assert!(
        editor
            .recolor_selected_with_text(RgbaColor::rgb(0, 90, 200), &[(text, None)])
            .expect("mixed recolor")
    );
    assert_eq!(rect_style(&editor, shape).0, RgbaColor::rgb(0, 90, 200));
    assert_eq!(rect_style(&editor, shape).1, 4.0);
    let text_color = editor
        .session
        .items()
        .iter()
        .find(|item| item.id == text)
        .and_then(|item| match &item.kind {
            AnnotationKind::Text { text_color, .. } => Some(*text_color),
            _ => None,
        })
        .expect("text color");
    assert_eq!(text_color, RgbaColor::rgb(0, 90, 200));
    assert!(editor.undo());
    assert_eq!(rect_style(&editor, shape).0, RgbaColor::rgb(200, 0, 0));
    let restored = editor
        .session
        .items()
        .iter()
        .find(|item| item.id == text)
        .and_then(|item| match &item.kind {
            AnnotationKind::Text { text_color, .. } => Some(*text_color),
            _ => None,
        })
        .expect("restored text");
    assert_eq!(restored, RgbaColor::rgb(10, 20, 30));
}
