//! Annotation tool enum and font/size presets shared across the Windows Editor controller and Win32 toolbar.

/// Curated system font families offered in the Windows annotation editor's Text font picker.
pub const WINDOWS_FONT_FAMILIES: [&str; 10] = [
    "Segoe UI",
    "Microsoft YaHei UI",
    "SimSun",
    "SimHei",
    "Arial",
    "Calibri",
    "Georgia",
    "Times New Roman",
    "Consolas",
    "Courier New",
];

/// Independent text font size presets (in pixels) offered in the Editor font-size selector.
pub const FONT_SIZE_PRESETS: [f32; 12] = [
    12.0, 14.0, 16.0, 18.0, 20.0, 24.0, 28.0, 32.0, 36.0, 48.0, 64.0, 72.0,
];

/// Active annotation drawing tool in the Windows thin shell editor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WinEditorTool {
    /// Click to select, drag to move, or delete existing annotations.
    Select,
    /// Axis-aligned rectangle outline.
    Rect,
    /// Rounded-corner rectangle outline.
    RoundedRect,
    /// Ellipse outline.
    Ellipse,
    /// Straight line segment.
    Line,
    /// Directional arrow.
    Arrow,
    /// Semi-transparent fluorescent highlighter stroke.
    Highlighter,
    /// Freehand pen stroke with a solid round nib.
    Pen,
    /// Freehand eraser stroke that reveals the base image.
    Eraser,
    /// Auto-incrementing numbered step badge (`1, 2, 3...`).
    StepNumber,
    /// Text annotation box.
    Text,
    /// Rectangular mosaic redaction.
    MosaicRect,
    /// Freehand brush mosaic redaction.
    MosaicBrush,
    /// Rectangular blur redaction.
    BlurRect,
    /// Freehand brush blur redaction.
    BlurBrush,
    /// Spotlight: dims everything outside the drag rectangle.
    Spotlight,
    /// Mask: covers the drag rectangle with a translucent veil.
    Mask,
    /// Speech-bubble callout: rounded text box with a tail pointer.
    Callout,
    /// Drag a rectangle and crop the image to it.
    Crop,
}

impl WinEditorTool {
    /// Returns all annotation tools in macOS/Windows toolbar order.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static [Self]` - Ordered slice of all editor tools.
    ///
    /// # Errors / Exceptions
    /// * None. Constant slice.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    ///
    /// assert_eq!(WinEditorTool::all().len(), 19);
    /// ```
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Select,
            Self::Rect,
            Self::RoundedRect,
            Self::Ellipse,
            Self::Line,
            Self::Arrow,
            Self::Highlighter,
            Self::Pen,
            Self::Eraser,
            Self::StepNumber,
            Self::Text,
            Self::MosaicRect,
            Self::MosaicBrush,
            Self::BlurRect,
            Self::BlurBrush,
            Self::Spotlight,
            Self::Mask,
            Self::Callout,
            Self::Crop,
        ]
    }

    /// Returns the concise default English button caption for this tool.
    ///
    /// # Arguments
    /// * `&self` - Tool variant.
    ///
    /// # Returns
    /// * `&'static str` - Default English button label matching the macOS editor toolbar.
    ///
    /// # Errors / Exceptions
    /// * None. Constant match.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    ///
    /// assert_eq!(WinEditorTool::StepNumber.label(), "1,2,3");
    /// assert_eq!(WinEditorTool::MosaicBrush.label(), "M-Brush");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Select => "Select",
            Self::Rect => "Rect",
            Self::RoundedRect => "Round",
            Self::Ellipse => "Ellipse",
            Self::Line => "Line",
            Self::Arrow => "Arrow",
            Self::Highlighter => "High",
            Self::Pen => "Pen",
            Self::Eraser => "Erase",
            Self::StepNumber => "1,2,3",
            Self::Text => "Text",
            Self::MosaicRect => "Mosaic",
            Self::MosaicBrush => "M-Brush",
            Self::BlurRect => "Blur",
            Self::BlurBrush => "B-Brush",
            Self::Spotlight => "Spotlight",
            Self::Mask => "Mask",
            Self::Callout => "Callout",
            Self::Crop => "Crop",
        }
    }

    /// Returns the localized button caption for this tool in the active `i18n` locale.
    ///
    /// # Arguments
    /// * `self` - Tool variant.
    ///
    /// # Returns
    /// * `&'static str` - Localized tool label.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to English automatically.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    /// use riftshot_win_shell::state::switch_language;
    ///
    /// switch_language("en");
    /// assert_eq!(WinEditorTool::Arrow.localized_label(), "Arrow");
    /// ```
    #[must_use]
    pub fn localized_label(self) -> &'static str {
        let key = match self {
            Self::Select => "editor.tool.select",
            Self::Rect => "editor.tool.rect",
            Self::RoundedRect => "editor.tool.round",
            Self::Ellipse => "editor.tool.ellipse",
            Self::Line => "editor.tool.line",
            Self::Arrow => "editor.tool.arrow",
            Self::Highlighter => "editor.tool.highlighter",
            Self::Pen => "editor.tool.pen",
            Self::Eraser => "editor.tool.eraser",
            Self::StepNumber => "editor.tool.step",
            Self::Text => "editor.tool.text",
            Self::MosaicRect => "editor.tool.mosaic",
            Self::MosaicBrush => "editor.tool.mosaic_brush",
            Self::BlurRect => "editor.tool.blur",
            Self::BlurBrush => "editor.tool.blur_brush",
            Self::Spotlight => "editor.tool.spotlight",
            Self::Mask => "editor.tool.mask",
            Self::Callout => "editor.tool.callout",
            Self::Crop => "editor.tool.crop",
        };
        crate::state::wtr(key)
    }

    /// Returns whether this tool collects freehand multi-point polyline strokes during dragging.
    ///
    /// # Arguments
    /// * `&self` - Tool variant.
    ///
    /// # Returns
    /// * `bool` - `true` for `Highlighter`, `Pen`, `Eraser`, `MosaicBrush`, and `BlurBrush`.
    ///
    /// # Errors / Exceptions
    /// * None. Constant predicate.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorTool;
    ///
    /// assert!(WinEditorTool::Highlighter.is_freehand());
    /// assert!(!WinEditorTool::Arrow.is_freehand());
    /// ```
    #[must_use]
    pub const fn is_freehand(self) -> bool {
        matches!(
            self,
            Self::Highlighter | Self::Pen | Self::Eraser | Self::MosaicBrush | Self::BlurBrush
        )
    }
}

/// Style control shown beside the active annotation tool.
#[cfg(windows)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum StyleKind {
    /// Stroke and fill color.
    Color,
    /// Stroke width.
    Stroke,
    /// Solid or dashed stroke.
    LineStyle,
    /// Text font family.
    FontFamily,
    /// Text font size.
    FontSize,
    /// Callout text-box preset.
    CalloutStyle,
}

/// Returns the style controls that apply to `tool`, in toolbar order.
///
/// Select and Crop show nothing. Hidden kinds are omitted so the style row lays out only the
/// active tool's controls.
///
/// # Arguments
/// * `tool` - Active [`WinEditorTool`].
///
/// # Returns
/// * `&'static [StyleKind]` - Visible style kinds. Empty for Select and Crop.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert!(style_kinds(WinEditorTool::Select).is_empty());
/// assert_eq!(style_kinds(WinEditorTool::Eraser), &[StyleKind::Stroke]);
/// ```
#[cfg(windows)]
#[must_use]
pub(super) fn style_kinds(tool: WinEditorTool) -> &'static [StyleKind] {
    const NONE: &[StyleKind] = &[];
    const STROKE: &[StyleKind] = &[StyleKind::Stroke];
    const COLOR: &[StyleKind] = &[StyleKind::Color];
    const STEP: &[StyleKind] = &[StyleKind::Color, StyleKind::FontSize];
    const TEXT: &[StyleKind] = &[StyleKind::Color, StyleKind::FontFamily, StyleKind::FontSize];
    const CALLOUT: &[StyleKind] = &[
        StyleKind::Color,
        StyleKind::FontFamily,
        StyleKind::FontSize,
        StyleKind::CalloutStyle,
    ];
    const BRUSH: &[StyleKind] = &[StyleKind::Color, StyleKind::Stroke];
    const SHAPE: &[StyleKind] = &[StyleKind::Color, StyleKind::Stroke, StyleKind::LineStyle];
    match tool {
        WinEditorTool::Select | WinEditorTool::Crop => NONE,
        WinEditorTool::Eraser => STROKE,
        WinEditorTool::Spotlight
        | WinEditorTool::Mask
        | WinEditorTool::MosaicRect
        | WinEditorTool::BlurRect => COLOR,
        WinEditorTool::StepNumber => STEP,
        WinEditorTool::Text => TEXT,
        WinEditorTool::Callout => CALLOUT,
        WinEditorTool::Highlighter
        | WinEditorTool::Pen
        | WinEditorTool::MosaicBrush
        | WinEditorTool::BlurBrush => BRUSH,
        WinEditorTool::Rect
        | WinEditorTool::RoundedRect
        | WinEditorTool::Ellipse
        | WinEditorTool::Line
        | WinEditorTool::Arrow => SHAPE,
    }
}

/// Crops the session to the drag rectangle and clears the selection.
///
/// # Arguments
/// * `session` - Active annotation session.
/// * `selected_id` - Selection cleared after a successful crop.
/// * `x` - Left edge in image pixels.
/// * `y` - Top edge in image pixels.
/// * `raw_w` - Drag width in pixels.
/// * `raw_h` - Drag height in pixels.
///
/// Edges are rounded to the nearest pixel so a drag that ends between pixels
/// keeps the covered area instead of truncating toward zero.
///
/// # Returns
/// * `CoreResult<Option<u64>>` - `Ok(None)` when the drag is too small or the crop is applied.
///
/// # Errors / Exceptions
/// * Returns an error when the rectangle does not fit the image.
///
/// # Examples
/// ```ignore
/// let _ = apply_editor_crop(&mut session, &mut selected, 0.0, 0.0, 10.0, 10.0)?;
/// ```
pub(super) fn apply_editor_crop(
    session: &mut riftshot_core::annotate::AnnotationSession,
    selected_id: &mut Option<u64>,
    x: f32,
    y: f32,
    raw_w: f32,
    raw_h: f32,
) -> riftshot_core::error::CoreResult<Option<u64>> {
    if raw_w < 2.0 || raw_h < 2.0 {
        return Ok(None);
    }
    let left = x.round() as i32;
    let top = y.round() as i32;
    let right = (x + raw_w).round() as i32;
    let bottom = (y + raw_h).round() as i32;
    let width = right.saturating_sub(left);
    let height = bottom.saturating_sub(top);
    if width < 2 || height < 2 {
        return Ok(None);
    }
    session.crop(left, top, width as u32, height as u32)?;
    *selected_id = None;
    Ok(None)
}

/// Rotates or flips the editor image and clears the selection.
///
/// # Arguments
/// * `editor` - Active editor tab controller.
/// * `flip` - `true` mirrors horizontally. `false` rotates 90 degrees clockwise.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` after the session is replaced.
///
/// # Errors / Exceptions
/// * Returns an error when the composite cannot be rendered.
///
/// # Examples
/// ```ignore
/// apply_editor_transform(editor, false)?;
/// ```
#[cfg(windows)]
pub(super) fn apply_editor_transform(
    editor: &mut super::WinEditorController,
    flip: bool,
) -> riftshot_core::error::CoreResult<()> {
    if flip {
        editor.session.flip_horizontal()?;
    } else {
        editor.session.rotate_cw()?;
    }
    editor.selected_id = None;
    editor.extra_ids.clear();
    Ok(())
}

#[cfg(all(test, windows))]
mod tests {
    use super::{StyleKind, WinEditorTool, style_kinds};

    #[test]
    fn style_kinds_follow_the_active_tool() {
        assert!(style_kinds(WinEditorTool::Select).is_empty());
        assert!(style_kinds(WinEditorTool::Crop).is_empty());
        assert_eq!(style_kinds(WinEditorTool::Eraser), &[StyleKind::Stroke]);
        assert_eq!(
            style_kinds(WinEditorTool::Callout),
            &[
                StyleKind::Color,
                StyleKind::FontFamily,
                StyleKind::FontSize,
                StyleKind::CalloutStyle
            ]
        );
        assert_eq!(
            style_kinds(WinEditorTool::Rect),
            &[StyleKind::Color, StyleKind::Stroke, StyleKind::LineStyle]
        );
    }
}
