//! Multi-tab strip, segmented capsule toolbar, font style controls, and hit-test geometry for the modern Editor window.
//!
//! Layout and scrollbar sync live in `win32_layout` so this module stays under the 1000-line cap.

use windows_sys::Win32::Foundation::HWND;

use super::WinEditorTool;
use super::win32::EDITOR;
use super::win32_layout::layout_editor_controls;
use crate::state::{wtr, wtr_args};
use crate::ui::{UiRect, estimate_pill_width_96, scale_for_dpi};

pub(super) const STROKE_LABELS: [&str; 6] = ["2px", "3px", "5px", "8px", "14px", "22px"];
pub(super) const STROKE_PRESETS: [f32; 6] = [2.0, 3.0, 5.0, 8.0, 14.0, 22.0];
pub(super) const LINE_STYLE_KEYS: [&str; 2] =
    ["editor.line_style.solid", "editor.line_style.dashed"];

/// Maps a stroke width in pixels to the nearest index in [`STROKE_PRESETS`].
///
/// # Arguments
/// * `width` - Stroke thickness in pixels.
///
/// # Returns
/// * `usize` - Closest preset index.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(stroke_index_for(8.0), 3);
/// ```
#[must_use]
pub(super) fn stroke_index_for(width: f32) -> usize {
    let mut best_idx = 0usize;
    let mut best_diff = f32::MAX;
    for (idx, &preset) in STROKE_PRESETS.iter().enumerate() {
        let diff = (preset - width).abs();
        if diff < best_diff {
            best_diff = diff;
            best_idx = idx;
        }
    }
    best_idx
}

/// Interactive tab, toolbar, style, and bottom-bar hit targets inside the Editor window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum EditorHitTarget {
    Tab(usize),
    TabClose(usize),
    Tool(WinEditorTool),
    ColorPicker,
    StrokeDropdown,
    LineStyleDropdown,
    FontFamilyDropdown,
    FontSizeDropdown,
    /// Cycles the Callout text-box preset (`TransparentHalo` → `SolidPill` → `LightCard`).
    CalloutStyle,
    Undo,
    Redo,
    Delete,
    Front,
    Back,
    Copy,
    SendToStitch,
    StitchAllTabs,
    Save,
    BeautifyToggle,
    BeautifyEnable,
    BeautifyPaddingMinus,
    BeautifyPaddingPlus,
    BeautifyRadiusMinus,
    BeautifyRadiusPlus,
    BeautifyShadow,
    BeautifyBackdrop,
    BeautifyAspect,
    MoreActions,
}

/// Computed `DESIGN.md` geometry for the Editor window's light Parchment tab strip, `sub-nav` toolbar, canvas, and bottom bar.
#[derive(Clone, Default)]
pub(super) struct ModernEditorGeometry {
    pub(super) tab_bar: UiRect,
    pub(super) tab_pills: Vec<(UiRect, UiRect)>,
    /// Unscrolled width of the tab strip, including the leading pad after the last tab.
    pub(super) tab_content_span: i32,
    /// Visible horizontal band that owns tool-row wheel scrolling.
    pub(super) tool_row: UiRect,
    /// Visible horizontal band that owns style-row wheel scrolling. Height is `0` when no style applies.
    pub(super) style_row: UiRect,
    /// Unscrolled width of the tool row, including the leading pad after the last pill.
    pub(super) tool_content_span: i32,
    /// Unscrolled width of the visible style pills. `0` when the active tool shows none.
    pub(super) style_content_span: i32,
    pub(super) top_bar: UiRect,
    pub(super) bottom_bar: UiRect,
    pub(super) tool_pills: Vec<(WinEditorTool, UiRect)>,
    pub(super) color_pill: UiRect,
    pub(super) stroke_pill: UiRect,
    pub(super) line_style_pill: UiRect,
    pub(super) font_family_pill: UiRect,
    pub(super) font_size_pill: UiRect,
    pub(super) callout_style_pill: UiRect,
    pub(super) undo_pill: UiRect,
    pub(super) redo_pill: UiRect,
    pub(super) delete_pill: UiRect,
    pub(super) front_pill: UiRect,
    pub(super) back_pill: UiRect,
    pub(super) status_rect: UiRect,
    pub(super) copy_pill: UiRect,
    pub(super) stitch_pill: UiRect,
    pub(super) stitch_tabs_pill: UiRect,
    pub(super) save_pill: UiRect,
    pub(super) beautify_pill: UiRect,
    pub(super) beautify_drawer: UiRect,
    pub(super) beautify_enable: UiRect,
    pub(super) beautify_padding_stepper: UiRect,
    pub(super) beautify_padding_value: UiRect,
    pub(super) beautify_radius_stepper: UiRect,
    pub(super) beautify_radius_value: UiRect,
    pub(super) beautify_shadow: UiRect,
    pub(super) beautify_backdrop_pill: UiRect,
    pub(super) beautify_aspect_pill: UiRect,
    pub(super) more_actions_pill: UiRect,
    pub(super) overflow_targets: Vec<EditorHitTarget>,
}

impl ModernEditorGeometry {
    /// Hit-tests `(mx, my)` against all interactive panel tabs and toolbar/bottom-bar pills.
    ///
    /// # Arguments
    /// * `mx` - Pointer X in Editor client coordinates.
    /// * `my` - Pointer Y in Editor client coordinates.
    ///
    /// # Returns
    /// * `Option<EditorHitTarget>` - Hovered tab, close button, tool segment, or action pill, if any.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let hit = geom.hit_test(mx, my);
    /// ```
    pub(super) fn hit_test(&self, mx: i32, my: i32) -> Option<EditorHitTarget> {
        for (idx, &(tab_rc, close_rc)) in self.tab_pills.iter().enumerate() {
            let tab_visible = rects_intersect(tab_rc, self.tab_bar);
            let close_visible = rects_intersect(close_rc, self.tab_bar);
            if close_visible && close_rc.contains(mx, my) {
                return Some(EditorHitTarget::TabClose(idx));
            }
            if tab_visible && tab_rc.contains(mx, my) {
                return Some(EditorHitTarget::Tab(idx));
            }
        }
        for &(tool, rc) in &self.tool_pills {
            if rc.contains(mx, my) {
                return Some(EditorHitTarget::Tool(tool));
            }
        }
        let pills = [
            (self.color_pill, EditorHitTarget::ColorPicker),
            (self.stroke_pill, EditorHitTarget::StrokeDropdown),
            (self.line_style_pill, EditorHitTarget::LineStyleDropdown),
            (self.font_family_pill, EditorHitTarget::FontFamilyDropdown),
            (self.font_size_pill, EditorHitTarget::FontSizeDropdown),
            (self.callout_style_pill, EditorHitTarget::CalloutStyle),
            (self.undo_pill, EditorHitTarget::Undo),
            (self.redo_pill, EditorHitTarget::Redo),
            (self.delete_pill, EditorHitTarget::Delete),
            (self.front_pill, EditorHitTarget::Front),
            (self.back_pill, EditorHitTarget::Back),
            (self.copy_pill, EditorHitTarget::Copy),
            (self.stitch_pill, EditorHitTarget::SendToStitch),
            (self.stitch_tabs_pill, EditorHitTarget::StitchAllTabs),
            (self.save_pill, EditorHitTarget::Save),
            (self.beautify_pill, EditorHitTarget::BeautifyToggle),
            (self.more_actions_pill, EditorHitTarget::MoreActions),
        ];
        for (rc, tgt) in pills {
            if rc.contains(mx, my) {
                return Some(tgt);
            }
        }
        if self.beautify_drawer.contains(mx, my) {
            if self.beautify_enable.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyEnable);
            }
            if self.beautify_padding_stepper.contains(mx, my) {
                let s = self.beautify_padding_stepper;
                let btn_w = s.height.clamp(24, (s.width / 3).max(1));
                if mx < s.x + btn_w {
                    return Some(EditorHitTarget::BeautifyPaddingMinus);
                }
                if mx >= s.right() - btn_w {
                    return Some(EditorHitTarget::BeautifyPaddingPlus);
                }
                return None;
            }
            if self.beautify_radius_stepper.contains(mx, my) {
                let s = self.beautify_radius_stepper;
                let btn_w = s.height.clamp(24, (s.width / 3).max(1));
                if mx < s.x + btn_w {
                    return Some(EditorHitTarget::BeautifyRadiusMinus);
                }
                if mx >= s.right() - btn_w {
                    return Some(EditorHitTarget::BeautifyRadiusPlus);
                }
                return None;
            }
            if self.beautify_shadow.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyShadow);
            }
            if self.beautify_backdrop_pill.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyBackdrop);
            }
            if self.beautify_aspect_pill.contains(mx, my) {
                return Some(EditorHitTarget::BeautifyAspect);
            }
        }
        None
    }
}

/// Computes the 96-DPI tool-pill width from the localized label.
///
/// The per-tool floors are not used. `44` is only a minimum, so CJK and the full English names are not clipped.
///
/// # Arguments
/// * `tool` - Target [`WinEditorTool`].
///
/// # Returns
/// * `i32` - Pill width at 96 DPI, at least `44`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let w = tool_segment_width_96(WinEditorTool::Arrow);
/// ```
pub(super) fn tool_segment_width_96(tool: WinEditorTool) -> i32 {
    estimate_pill_width_96(tool.localized_label(), 16, 44)
}

/// Returns the localized caption for the bottom-bar `Stitch Tabs` pill given the open tab count.
///
/// # Arguments
/// * `tab_count` - Number of open panel tabs in the single Editor window.
///
/// # Returns
/// * `String` - Localized `Stitch Tabs` or `Stitch Tabs (N)` label.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let lbl = stitch_tabs_button_label(3);
/// ```
pub(super) fn stitch_tabs_button_label(tab_count: usize) -> String {
    if tab_count >= 2 {
        wtr_args(
            "editor.stitch_tabs_count",
            &[("count", &tab_count.to_string())],
        )
    } else {
        wtr("editor.stitch_tabs").to_string()
    }
}

/// Returns whether `a` and `b` overlap on both axes.
///
/// Empty rectangles do not intersect.
///
/// # Arguments
/// * `a` - First rectangle.
/// * `b` - Second rectangle.
///
/// # Returns
/// * `bool` - `true` when the rectangles share any pixel.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(rects_intersect(UiRect::new(0, 0, 10, 10), UiRect::new(5, 5, 10, 10)));
/// ```
pub(super) fn rects_intersect(a: UiRect, b: UiRect) -> bool {
    a.width > 0
        && a.height > 0
        && b.width > 0
        && b.height > 0
        && a.x < b.right()
        && b.x < a.right()
        && a.y < b.bottom()
        && b.y < a.bottom()
}

/// Lays out every editor tab on one horizontal strip.
///
/// `content_width` is the visible bar width. Tabs are never dropped or shrunk to fit it; callers
/// scroll with `scroll_x` and clip painting to the bar.
///
/// # Arguments
/// * `tab_count` - Number of open tabs. The returned vector always has this length.
/// * `content_width` - Visible tab-bar width in pixels. Does not omit tabs.
/// * `scroll_x` - Horizontal scroll in pixels. Positive values move tabs left.
/// * `dpi` - Effective DPI. `96` is unscaled.
///
/// # Returns
/// * `(Vec<(UiRect, UiRect)>, i32)` - `(tab rect, close rect)` for every tab, and the unscrolled
///   content width (`0` when there are no tabs).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let (pills, span) = layout_tab_strip(12, 200, 0, 96);
/// assert_eq!(pills.len(), 12);
/// assert!(span > 200);
/// ```
pub(super) fn layout_tab_strip(
    tab_count: usize,
    #[allow(unused_variables)] content_width: i32,
    scroll_x: i32,
    dpi: u32,
) -> (Vec<(UiRect, UiRect)>, i32) {
    let left_pad = scale_for_dpi(8, dpi);
    let tab_w = scale_for_dpi(140, dpi).max(scale_for_dpi(80, dpi));
    let gap = left_pad;
    let tab_bar_h = scale_for_dpi(44, dpi);
    let tab_h = scale_for_dpi(28, dpi);
    let tab_y = (tab_bar_h - tab_h) / 2;
    let close_sz = scale_for_dpi(18, dpi);
    let close_pad = scale_for_dpi(6, dpi);
    let mut pills = Vec::with_capacity(tab_count);
    for i in 0..tab_count {
        let x = left_pad - scroll_x + (i as i32).saturating_mul(tab_w.saturating_add(gap));
        let tab_rc = UiRect::new(x, tab_y, tab_w, tab_h);
        let close_rc = UiRect::new(
            tab_rc.right() - close_pad - close_sz,
            tab_rc.y + (tab_rc.height - close_sz) / 2,
            close_sz,
            close_sz,
        );
        pills.push((tab_rc, close_rc));
    }
    let content_span = if tab_count == 0 {
        0
    } else {
        let last_right =
            left_pad + (tab_count as i32 - 1).saturating_mul(tab_w.saturating_add(gap)) + tab_w;
        last_right.saturating_add(left_pad)
    };
    (pills, content_span)
}

/// Clamps a horizontal strip scroll so the content stays inside the visible width.
///
/// # Arguments
/// * `scroll_x` - Requested scroll in pixels.
/// * `content_span` - Unscrolled content width.
/// * `view_width` - Visible width of the strip.
///
/// # Returns
/// * `i32` - Scroll in `0..=max(0, content_span - view_width)`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(clamp_strip_scroll(80, 100, 200), 0);
/// ```
pub(super) fn clamp_strip_scroll(scroll_x: i32, content_span: i32, view_width: i32) -> i32 {
    scroll_x.clamp(0, (content_span - view_width).max(0))
}

/// Scrolls `index` into the tab bar without changing which tab is active.
///
/// # Arguments
/// * `index` - Zero-based tab index.
/// * `tab_count` - Number of open tabs.
/// * `bar_width` - Visible tab-bar width in pixels.
/// * `scroll_x` - Current tab-strip scroll.
/// * `dpi` - Effective DPI.
///
/// # Returns
/// * `i32` - Scroll that places the tab's left edge at the pad, or its right edge at `bar_width - pad`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let scroll = tab_scroll_to_reveal(11, 12, 200, 0, 96);
/// ```
pub(super) fn tab_scroll_to_reveal(
    index: usize,
    tab_count: usize,
    bar_width: i32,
    scroll_x: i32,
    dpi: u32,
) -> i32 {
    if tab_count == 0 || index >= tab_count {
        return clamp_strip_scroll(scroll_x, 0, bar_width);
    }
    let pad = scale_for_dpi(8, dpi);
    let tab_w = scale_for_dpi(140, dpi).max(scale_for_dpi(80, dpi));
    let stride = tab_w.saturating_add(pad);
    let unclipped_x = pad + (index as i32).saturating_mul(stride);
    let unclipped_right = unclipped_x.saturating_add(tab_w);
    let visible_left = unclipped_x - scroll_x;
    let visible_right = unclipped_right - scroll_x;
    let next = if visible_left < pad {
        unclipped_x - pad
    } else if visible_right > bar_width - pad {
        unclipped_right - (bar_width - pad)
    } else {
        scroll_x
    };
    let (_, span) = layout_tab_strip(tab_count, bar_width, 0, dpi);
    clamp_strip_scroll(next, span, bar_width)
}

/// Scrolls the tab, tool, or style strip under `(mx, my)` and does not zoom the canvas.
///
/// A positive wheel delta (away from the user) decreases the strip scroll.
///
/// # Arguments
/// * `hwnd` - Top-level Editor window handle.
/// * `mx` - Pointer X in Editor client coordinates.
/// * `my` - Pointer Y in Editor client coordinates.
/// * `delta` - `WM_MOUSEWHEEL` delta. One notch is `120`.
///
/// # Returns
/// * `bool` - `true` when the pointer was over a strip, even if the scroll did not change.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// if scroll_chrome_wheel(hwnd, mx, my, delta) { return 0; }
/// ```
pub(super) fn scroll_chrome_wheel(hwnd: HWND, mx: i32, my: i32, delta: i16) -> bool {
    let adjustment = EDITOR.with(|slot| {
        let guard = slot.borrow();
        let ed = guard.as_ref().filter(|e| e.hwnd == hwnd)?;
        let step = scale_for_dpi(48, ed.dpi).saturating_mul(i32::from(delta) / 120);
        let g = &ed.geom;
        if g.tab_bar.contains(mx, my) {
            return Some((
                0u8,
                ed.tab_scroll_x.saturating_sub(step),
                g.tab_content_span,
                g.tab_bar.width,
            ));
        }
        if g.tool_row.contains(mx, my) {
            return Some((
                1u8,
                ed.tool_scroll_x.saturating_sub(step),
                g.tool_content_span,
                g.tool_row.width,
            ));
        }
        if g.style_row.height > 0 && g.style_row.contains(mx, my) {
            return Some((
                2u8,
                ed.style_scroll_x.saturating_sub(step),
                g.style_content_span,
                g.style_row.width,
            ));
        }
        None
    });
    let Some((which, raw, span, view)) = adjustment else {
        return false;
    };
    let next = clamp_strip_scroll(raw, span, view);
    let changed = EDITOR.with(|slot| {
        let mut guard = slot.borrow_mut();
        let Some(ed) = guard.as_mut().filter(|e| e.hwnd == hwnd) else {
            return false;
        };
        let slot_scroll = match which {
            0 => &mut ed.tab_scroll_x,
            1 => &mut ed.tool_scroll_x,
            _ => &mut ed.style_scroll_x,
        };
        if *slot_scroll == next {
            return false;
        }
        *slot_scroll = next;
        true
    });
    if changed {
        layout_editor_controls(hwnd);
    }
    true
}

#[cfg(test)]
mod tests {
    use super::layout_tab_strip;

    #[test]
    fn layout_tab_strip_keeps_every_tab_when_the_bar_is_narrow() {
        let (pills, span) = layout_tab_strip(12, 200, 0, 96);
        assert_eq!(pills.len(), 12);
        assert!(
            pills.iter().any(|(tab, _)| tab.right() > 200),
            "narrow bars scroll; they do not drop tabs"
        );
        assert!(span > 200);
        let (empty, empty_span) = layout_tab_strip(0, 200, 0, 96);
        assert!(empty.is_empty());
        assert_eq!(empty_span, 0);
    }
}
