//! Extra selected annotations for shift-click and duplicate-on-copy.

use riftshot_core::image_buf::RgbaColor;
use riftshot_core::error::CoreResult;

use super::WinEditorController;

/// Moves the primary selection and every shift-clicked annotation by `(dx, dy)` pixels.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `dx` - Horizontal translation delta in image pixels.
/// * `dy` - Vertical translation delta in image pixels.
///
/// # Returns
/// * `CoreResult<bool>` - `true` when at least one selected item was moved.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if a selected ID is stale.
///
/// # Examples
/// ```ignore
/// let moved = move_selected(&mut ctrl, 10.0, 5.0)?;
/// ```
pub(super) fn move_selected(
    editor: &mut WinEditorController,
    dx: f32,
    dy: f32,
) -> CoreResult<bool> {
    if dx.abs() < 0.01 && dy.abs() < 0.01 {
        return Ok(false);
    }
    let ids = selected_ids(editor);
    if ids.is_empty() {
        return Ok(false);
    }
    for id in ids {
        editor.session.move_item(id, dx, dy)?;
    }
    Ok(true)
}

/// Resizes the primary selection through a named [`riftshot_core::capture_math::ResizeHandle`].
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `handle` - Resize handle hit on the primary selection.
/// * `dx` - Horizontal delta in image pixels.
/// * `dy` - Vertical delta in image pixels.
///
/// # Returns
/// * `CoreResult<bool>` - `true` when the selected item was resized.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] when the selection is stale.
///
/// # Examples
/// ```ignore
/// let resized = resize_selected(&mut ctrl, ResizeHandle::BottomRight, 10.0, 5.0)?;
/// ```
pub(super) fn resize_selected(
    editor: &mut WinEditorController,
    handle: riftshot_core::capture_math::ResizeHandle,
    dx: f32,
    dy: f32,
) -> CoreResult<bool> {
    let Some(id) = editor.selected_id() else {
        return Ok(false);
    };
    editor.session.resize_item(id, handle, dx, dy)?;
    Ok(true)
}

/// Restyles every selected annotation with the active color, stroke width, and line style.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `color` - New stroke or fill color.
/// * `stroke_width` - New stroke width in image pixels.
/// * `line_style` - Solid or dashed stroke style.
///
/// # Returns
/// * `CoreResult<bool>` - `true` when at least one selected item was restyled.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError`] when a selected item cannot be restyled.
///
/// # Examples
/// ```ignore
/// let changed = restyle_selected(&mut ctrl, RgbaColor::red(), 4.0, LineStyle::Solid)?;
/// ```
pub(super) fn restyle_selected(
    editor: &mut WinEditorController,
    color: RgbaColor,
    stroke_width: f32,
    line_style: riftshot_core::annotate::LineStyle,
) -> CoreResult<bool> {
    let ids = selected_ids(editor);
    if ids.is_empty() {
        return Ok(false);
    }
    editor.session.begin_gesture();
    for id in ids {
        let kind = editor.session.update_selected_style(id, color, stroke_width, line_style)?;
        editor.session.update_item_coalesced(id, kind)?;
    }
    editor.session.end_gesture();
    Ok(true)
}

/// Hit-tests `(x, y)` and replaces or toggles membership in the multi-selection set when `extend` is `true`.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `x` - Image pixel X coordinate.
/// * `y` - Image pixel Y coordinate.
/// * `extend` - `true` when `Shift` is held to toggle multi-selection membership.
///
/// # Returns
/// * `Option<u64>` - Active primary or hit annotation ID, if any.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let hit = select_extending(&mut ctrl, 40.0, 40.0, true);
/// ```
#[cfg(windows)]
pub(super) fn select_extending(
    editor: &mut WinEditorController,
    x: f32,
    y: f32,
    extend: bool,
) -> Option<u64> {
    let hit = editor.session.hit_test(x, y, 8.0);
    if !extend {
        editor.extra_ids.clear();
        editor.selected_id = hit;
        return hit;
    }
    let Some(hit) = hit else {
        return editor.selected_id;
    };
    if editor.selected_id == Some(hit) {
        editor.selected_id = editor.extra_ids.pop();
        return editor.selected_id;
    }
    if let Some(pos) = editor.extra_ids.iter().position(|id| *id == hit) {
        editor.extra_ids.remove(pos);
        return editor.selected_id;
    }
    if editor.selected_id.is_none() {
        editor.selected_id = Some(hit);
    } else {
        editor.extra_ids.push(hit);
    }
    Some(hit)
}

/// Duplicates all selected annotations offset by `(16, 16)` when at least two annotations are selected.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
///
/// # Returns
/// * `CoreResult<usize>` - Number of duplicated annotations (`0` when fewer than 2 are selected).
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if any selected ID is missing.
///
/// # Examples
/// ```ignore
/// let count = duplicate_selected(&mut ctrl)?;
/// ```
#[cfg(windows)]
pub(super) fn duplicate_selected(editor: &mut WinEditorController) -> CoreResult<usize> {
    let ids = selected_ids(editor);
    if ids.len() < 2 {
        return Ok(0);
    }
    editor.session.begin_gesture();
    let mut created = Vec::with_capacity(ids.len());
    let mut first_err = None;
    for id in &ids {
        match riftshot_core::annotate::duplicate_item(&mut editor.session, *id, 16.0, 16.0) {
            Ok(copy_id) => created.push(copy_id),
            Err(err) => {
                first_err = Some(err);
                break;
            }
        }
    }
    editor.session.end_gesture();
    if let Some(err) = first_err {
        return Err(err);
    }
    editor.selected_id = created.first().copied();
    editor.extra_ids = created.into_iter().skip(1).collect();
    Ok(ids.len())
}

/// Collects all currently selected annotation IDs (primary anchor followed by shift-selected extras).
///
/// # Arguments
/// * `editor` - Immutable editor controller reference.
///
/// # Returns
/// * `Vec<u64>` - Ordered list of selected annotation IDs.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let ids = selected_ids(&ctrl);
/// ```
pub(super) fn selected_ids(editor: &WinEditorController) -> Vec<u64> {
    let mut ids = Vec::new();
    if let Some(id) = editor.selected_id {
        ids.push(id);
    }
    ids.extend(editor.extra_ids.iter().copied());
    ids
}
