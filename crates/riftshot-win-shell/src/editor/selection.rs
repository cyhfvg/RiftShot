//! Extra selected annotations for shift-click and duplicate-on-copy.

use riftshot_core::annotate::{AnnotationKind, TextBoxStyle};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaColor;

use super::WinEditorController;

/// Selects every annotation whose selection outline intersects the marquee rectangle `(x0, y0)..(x1, y1)`.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `x0` - First corner X in image pixels.
/// * `y0` - First corner Y in image pixels.
/// * `x1` - Opposite corner X in image pixels.
/// * `y1` - Opposite corner Y in image pixels.
///
/// # Returns
/// * `usize` - Number of annotations selected inside the marquee.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let count = select_in_marquee(&mut ctrl, 10.0, 10.0, 200.0, 150.0);
/// ```
#[cfg(windows)]
pub(super) fn select_in_marquee(
    editor: &mut WinEditorController,
    x0: f32,
    y0: f32,
    x1: f32,
    y1: f32,
) -> usize {
    use riftshot_core::annotate::SelectionOutline;

    let left = x0.min(x1);
    let right = x0.max(x1);
    let top = y0.min(y1);
    let bottom = y0.max(y1);
    let mut matched = Vec::new();
    for item in editor.session.items() {
        let Some(outline) = editor.session.selection_outline(item.id) else {
            continue;
        };
        let (il, it, ir, ib) = match outline {
            SelectionOutline::Rect { x, y, w, h } => (
                x as f32,
                y as f32,
                x.saturating_add(w) as f32,
                y.saturating_add(h) as f32,
            ),
            SelectionOutline::Line { start, end } => (
                start.x.min(end.x),
                start.y.min(end.y),
                start.x.max(end.x),
                start.y.max(end.y),
            ),
        };
        if ir >= left && il <= right && ib >= top && it <= bottom {
            matched.push(item.id);
        }
    }
    editor.extra_ids.clear();
    if let Some((&first, rest)) = matched.split_first() {
        editor.selected_id = Some(first);
        editor.extra_ids.extend_from_slice(rest);
    } else {
        editor.selected_id = None;
    }
    matched.len()
}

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
/// Highlighter marks keep their current nib width so a color-only change does not shrink the tint.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `color` - New stroke or fill color.
/// * `stroke_width` - New stroke width in image pixels for non-highlighter marks.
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
    restyle_selected_with_width(editor, color, stroke_width, line_style, false)
}

/// Restyles the selection and maps a toolbar stroke preset onto highlighter nib width.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `color` - New stroke or fill color.
/// * `stroke_width` - Toolbar stroke preset in image pixels.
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
/// let changed = restyle_selected_from_toolbar(&mut ctrl, RgbaColor::red(), 8.0, LineStyle::Solid)?;
/// ```
pub(super) fn restyle_selected_from_toolbar(
    editor: &mut WinEditorController,
    color: RgbaColor,
    stroke_width: f32,
    line_style: riftshot_core::annotate::LineStyle,
) -> CoreResult<bool> {
    restyle_selected_with_width(editor, color, stroke_width, line_style, true)
}

/// Restyles selected items, optionally remapping highlighter width from a toolbar preset.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `color` - New stroke or fill color.
/// * `stroke_width` - Stroke width or toolbar preset in image pixels.
/// * `line_style` - Solid or dashed stroke style.
/// * `map_highlighter_from_toolbar` - When `true`, highlighter width becomes [`riftshot_core::annotate::highlighter_nib_width`].
///
/// # Returns
/// * `CoreResult<bool>` - `true` when at least one selected item was restyled.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError`] when a selected item cannot be restyled.
///
/// # Examples
/// ```ignore
/// restyle_selected_with_width(&mut ctrl, RgbaColor::red(), 8.0, LineStyle::Solid, true)?;
/// ```
fn restyle_selected_with_width(
    editor: &mut WinEditorController,
    color: RgbaColor,
    stroke_width: f32,
    line_style: riftshot_core::annotate::LineStyle,
    map_highlighter_from_toolbar: bool,
) -> CoreResult<bool> {
    use riftshot_core::annotate::{AnnotationKind, highlighter_nib_width};

    let ids = selected_ids(editor);
    if ids.is_empty() {
        return Ok(false);
    }
    editor.session.begin_gesture();
    let mut changed = false;
    for id in ids {
        let item_width = editor
            .session
            .items()
            .iter()
            .find(|item| item.id == id)
            .map(|item| match &item.kind {
                AnnotationKind::Highlighter {
                    stroke_width: current,
                    ..
                } => {
                    if map_highlighter_from_toolbar {
                        highlighter_nib_width(stroke_width)
                    } else {
                        *current
                    }
                }
                _ => stroke_width,
            })
            .unwrap_or(stroke_width);
        let current = editor
            .session
            .items()
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.kind.clone());
        let kind = editor
            .session
            .update_selected_style(id, color, item_width, line_style)?;
        if current.as_ref() == Some(&kind) {
            continue;
        }
        editor.session.update_item_coalesced(id, kind)?;
        changed = true;
    }
    editor.session.end_gesture();
    Ok(changed)
}

/// Hit-tests `(x, y)` and replaces or toggles membership in the multi-selection set when `extend` is `true`.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `x` - Image pixel X coordinate.
/// * `y` - Image pixel Y coordinate.
/// * `extend` - `true` when `Shift` is held to toggle multi-selection membership.
/// * `outline_tol` - Maximum image-pixel distance for matching a dashed selection outline.
///
/// # Returns
/// * `Option<u64>` - Active primary or hit annotation ID, if any.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let hit = select_extending(&mut ctrl, 40.0, 40.0, true, 8.0);
/// ```
#[cfg(windows)]
pub(super) fn select_extending(
    editor: &mut WinEditorController,
    x: f32,
    y: f32,
    extend: bool,
    outline_tol: f32,
) -> Option<u64> {
    let hit = editor
        .session
        .hit_test(x, y, outline_tol)
        .or_else(|| hit_test_selected_outline(editor, x, y, outline_tol));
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

/// Returns the first currently selected annotation (primary first, then extras) whose dashed
/// selection outline is within `tol` image pixels of `(x, y)`, or `None`.
///
/// # Arguments
/// * `editor` - Immutable editor controller reference.
/// * `x` - Image pixel X coordinate.
/// * `y` - Image pixel Y coordinate.
/// * `tol` - Maximum distance from the outline in image pixels.
///
/// # Returns
/// * `Option<u64>` - Selected annotation ID whose outline matches, if any.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let id = hit_test_selected_outline(&ctrl, 40.0, 40.0, 8.0);
/// ```
#[cfg(windows)]
fn hit_test_selected_outline(
    editor: &WinEditorController,
    x: f32,
    y: f32,
    tol: f32,
) -> Option<u64> {
    for id in selected_ids(editor) {
        if let Some(outline) = editor.session.selection_outline(id)
            && outline.hit_test(x, y, tol)
        {
            return Some(id);
        }
    }
    None
}

/// Returns the bubble preset stored on the primary selected callout.
///
/// # Arguments
/// * `editor` - Editor controller.
///
/// # Returns
/// * `Option<TextBoxStyle>` - The primary callout's style, or `None` when the primary selection is not a callout.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let style = primary_callout_style(&ctrl);
/// ```
#[must_use]
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn primary_callout_style(editor: &WinEditorController) -> Option<TextBoxStyle> {
    let id = editor.selected_id?;
    editor
        .session
        .items()
        .iter()
        .find(|item| item.id == id)
        .and_then(|item| match &item.kind {
            AnnotationKind::Callout { style, .. } => Some(*style),
            _ => None,
        })
}

/// Returns the next Callout bubble preset after `style`.
///
/// # Arguments
/// * `style` - Current bubble preset.
///
/// # Returns
/// * `TextBoxStyle` - The preset that follows `style`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(next_callout_style(TextBoxStyle::LightCard), TextBoxStyle::TransparentHalo);
/// ```
#[must_use]
pub(super) fn next_callout_style(style: TextBoxStyle) -> TextBoxStyle {
    match style {
        TextBoxStyle::TransparentHalo => TextBoxStyle::SolidPill,
        TextBoxStyle::SolidPill => TextBoxStyle::LightCard,
        TextBoxStyle::LightCard => TextBoxStyle::TransparentHalo,
    }
}

/// Copies the primary selected callout's preset onto the workspace style chip.
///
/// # Arguments
/// * `workspace` - Editor workspace whose active tab is inspected.
///
/// # Returns
/// * `bool` - `true` when the chip changed to the primary callout's preset.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let changed = sync_selected_callout_style(&mut workspace);
/// ```
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn sync_selected_callout_style(workspace: &mut super::WinEditorWorkspace) -> bool {
    let Some(style) = workspace
        .active_tab()
        .and_then(|tab| primary_callout_style(&tab.ctrl))
    else {
        return false;
    };
    if workspace.callout_style() == style {
        return false;
    }
    workspace.set_callout_style(style);
    true
}

/// Writes `style` onto every selected callout as one undo step.
///
/// Text and other shapes are left unchanged. The glyph bitmap stays in place because the
/// bubble preset only changes the chrome around it.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
/// * `style` - Callout bubble preset from the style chip.
///
/// # Returns
/// * `CoreResult<bool>` - `true` when at least one callout style changed.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError`] when an updated callout fails validation.
///
/// # Examples
/// ```ignore
/// apply_callout_style_to_selected(&mut ctrl, TextBoxStyle::SolidPill)?;
/// ```
#[cfg_attr(not(windows), allow(dead_code))]
pub(super) fn apply_callout_style_to_selected(
    editor: &mut WinEditorController,
    style: TextBoxStyle,
) -> CoreResult<bool> {
    let ids = selected_ids(editor);
    if ids.is_empty() {
        return Ok(false);
    }
    editor.session.begin_gesture();
    let mut changed = false;
    for id in ids {
        let Some(mut kind) = editor
            .session
            .items()
            .iter()
            .find(|item| item.id == id)
            .map(|item| item.kind.clone())
        else {
            continue;
        };
        let AnnotationKind::Callout { style: slot, .. } = &mut kind else {
            continue;
        };
        if *slot == style {
            continue;
        }
        *slot = style;
        editor.session.update_item_coalesced(id, kind)?;
        changed = true;
    }
    editor.session.end_gesture();
    Ok(changed)
}

/// True when a live canvas gesture should keep the copy shortcut from duplicating.
///
/// A selection move, handle resize, drawing stroke, crop rectangle, or marquee
/// owns the pointer. Duplicating then would change the selection underneath it.
///
/// # Arguments
/// * `dragging_selection` - `true` while a selection move is in progress.
/// * `resizing` - `true` while a handle resize is in progress.
/// * `stroke_or_marquee` - `true` while a stroke, crop, or marquee drag is in progress.
///
/// # Returns
/// * `bool` - `true` when duplication must be skipped.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(copy_shortcut_gesture_blocks_duplicate(false, false, true));
/// ```
#[cfg(any(windows, test))]
pub(super) fn copy_shortcut_gesture_blocks_duplicate(
    dragging_selection: bool,
    resizing: bool,
    stroke_or_marquee: bool,
) -> bool {
    dragging_selection || resizing || stroke_or_marquee
}

/// Duplicates a multi-selection 16 pixels down and right as one undo step.
///
/// A single selection is left unchanged. The copies become the new selection.
///
/// # Arguments
/// * `editor` - Mutable editor controller.
///
/// # Returns
/// * `CoreResult<bool>` - `true` when two or more annotations were duplicated.
///
/// # Errors / Exceptions
/// * Returns [`riftshot_core::error::CoreError`] when a selected annotation cannot be cloned.
///
/// # Examples
/// ```ignore
/// let _ = duplicate_multi_selection(&mut ctrl)?;
/// ```
#[cfg(any(windows, test))]
pub(super) fn duplicate_multi_selection(editor: &mut WinEditorController) -> CoreResult<bool> {
    let ids = selected_ids(editor);
    if ids.len() < 2 {
        return Ok(false);
    }
    editor.session.begin_gesture();
    let mut created = Vec::new();
    let mut first_err = None;
    for id in ids {
        match riftshot_core::annotate::duplicate_item(&mut editor.session, id, 16.0, 16.0) {
            Ok(copy) => created.push(copy),
            Err(err) if first_err.is_none() => first_err = Some(err),
            Err(_) => {}
        }
    }
    editor.session.end_gesture();
    if let Some(err) = first_err {
        return Err(err);
    }
    if created.is_empty() {
        return Ok(false);
    }
    editor.selected_id = created.first().copied();
    editor.extra_ids = created.into_iter().skip(1).collect();
    Ok(true)
}
