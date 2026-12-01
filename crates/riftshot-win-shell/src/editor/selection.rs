//! Extra selected annotations for shift-click and duplicate-on-copy.

use riftshot_core::error::CoreResult;

use super::WinEditorController;

/// Moves the primary selection and every shift-clicked annotation.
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

/// Hit-tests `(x, y)`. Shift adds or removes the hit from the extra set.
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

/// Duplicates the selection when at least two annotations are selected.
#[cfg(windows)]
pub(super) fn duplicate_selected(editor: &mut WinEditorController) -> CoreResult<usize> {
    let ids = selected_ids(editor);
    if ids.len() < 2 {
        return Ok(0);
    }
    let mut created = Vec::with_capacity(ids.len());
    for id in &ids {
        created.push(riftshot_core::annotate::duplicate_item(
            &mut editor.session,
            *id,
            16.0,
            16.0,
        )?);
    }
    editor.selected_id = created.first().copied();
    editor.extra_ids = created.into_iter().skip(1).collect();
    Ok(ids.len())
}

pub(super) fn selected_ids(editor: &WinEditorController) -> Vec<u64> {
    let mut ids = Vec::new();
    if let Some(id) = editor.selected_id {
        ids.push(id);
    }
    ids.extend(editor.extra_ids.iter().copied());
    ids
}
