//! Revision tracking for coalesced drag gestures, mid-gesture Copy, and undo/redo.

use super::*;
use crate::annotate::LineStyle;
use crate::capture_math::ResizeHandle;
use crate::image_buf::RgbaColor;

/// Builds a session with one rectangle annotation.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `(AnnotationSession, u64)` - Session and the rectangle identifier.
///
/// # Errors / Exceptions
/// * Panics if image allocation or annotation insertion fails.
///
/// # Examples
/// ```ignore
/// let (session, id) = rect_session();
/// ```
fn rect_session() -> (AnnotationSession, u64) {
    let mut session =
        AnnotationSession::new(RgbaImage::filled(80, 80, RgbaColor::white()).unwrap(), 50);
    let id = session
        .add_item(AnnotationKind::Rect {
            x: 10.0,
            y: 10.0,
            width: 20.0,
            height: 20.0,
            stroke_color: RgbaColor::black(),
            stroke_width: 2.0,
            fill_color: None,
            line_style: LineStyle::Solid,
            corner_radius: 0.0,
        })
        .expect("add");
    (session, id)
}

#[test]
fn later_drag_writes_advance_revision_after_mid_gesture_copy() {
    let (mut session, id) = rect_session();
    session.begin_gesture();
    session.move_item(id, 5.0, 0.0).expect("first move");
    let copied_revision = session.revision();
    assert_ne!(copied_revision, 0);

    session.move_item(id, 4.0, 1.0).expect("later move");
    session.move_item(id, 0.0, 0.0).expect("zero move");
    let after_drag = session.revision();
    session.end_gesture();

    assert_ne!(after_drag, copied_revision);
    assert_eq!(session.snapshot().undo_count, 2);

    assert!(session.undo());
    match &session.items()[0].kind {
        AnnotationKind::Rect { x, y, .. } => assert_eq!((*x, *y), (10.0, 10.0)),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(session.snapshot().undo_count, 1);

    assert!(session.redo());
    match &session.items()[0].kind {
        AnnotationKind::Rect { x, y, .. } => assert_eq!((*x, *y), (19.0, 11.0)),
        other => panic!("unexpected {other:?}"),
    }
    assert_eq!(session.revision(), after_drag);
}

#[test]
fn gesture_without_movement_keeps_revision_and_history() {
    let (mut session, id) = rect_session();
    let clean = session.revision();
    session.begin_gesture();
    session.move_item(id, 0.0, 0.0).expect("no-op");
    session
        .update_item_coalesced(
            id,
            AnnotationKind::Rect {
                x: 10.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
                stroke_color: RgbaColor::black(),
                stroke_width: 2.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            },
        )
        .expect("identical");
    session.end_gesture();
    assert_eq!(session.revision(), clean);
    assert_eq!(session.snapshot().undo_count, 1);
    assert!(!session.can_redo());
}

#[test]
fn later_coalesced_style_write_advances_revision_once_undone() {
    let (mut session, id) = rect_session();
    session.begin_gesture();
    session
        .update_item_coalesced(
            id,
            AnnotationKind::Rect {
                x: 10.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
                stroke_color: RgbaColor::rgb(255, 0, 0),
                stroke_width: 2.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            },
        )
        .expect("first restyle");
    let copied_revision = session.revision();
    session
        .update_item_coalesced(
            id,
            AnnotationKind::Rect {
                x: 10.0,
                y: 10.0,
                width: 20.0,
                height: 20.0,
                stroke_color: RgbaColor::rgb(0, 0, 255),
                stroke_width: 2.0,
                fill_color: None,
                line_style: LineStyle::Solid,
                corner_radius: 0.0,
            },
        )
        .expect("later restyle");
    session.end_gesture();
    assert_ne!(session.revision(), copied_revision);
    assert_eq!(session.snapshot().undo_count, 2);
    assert!(session.undo());
    match &session.items()[0].kind {
        AnnotationKind::Rect { stroke_color, .. } => {
            assert_eq!(*stroke_color, RgbaColor::black());
        }
        other => panic!("unexpected {other:?}"),
    }
}

#[test]
fn clamped_later_resize_keeps_copied_revision() {
    let (mut session, id) = rect_session();
    session.begin_gesture();
    session
        .resize_item(id, ResizeHandle::BottomRight, -18.0, -18.0)
        .expect("shrink to minimum");
    match &session.items()[0].kind {
        AnnotationKind::Rect { width, height, .. } => {
            assert_eq!((*width, *height), (2.0, 2.0));
        }
        other => panic!("unexpected {other:?}"),
    }
    let copied_revision = session.revision();
    session
        .resize_item(id, ResizeHandle::BottomRight, -1.0, -1.0)
        .expect("clamped no-op");
    session.end_gesture();
    assert_eq!(session.revision(), copied_revision);
    assert_eq!(session.snapshot().undo_count, 2);
    match &session.items()[0].kind {
        AnnotationKind::Rect { width, height, .. } => {
            assert_eq!((*width, *height), (2.0, 2.0));
        }
        other => panic!("unexpected {other:?}"),
    }
}
