//! Single-window multi-tab workspace managing multiple open screenshots inside one Editor window.

use riftshot_core::annotate::{LineStyle, TextBoxStyle};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

pub use super::workspace_tab::WinEditorTab;
use super::{WinBeautifyPanel, WinEditorController, WinEditorTool};

/// Multi-panel tab manager backing the single shared Windows Editor window.
///
/// Synchronizes active tool, color, stroke thickness, font family, and font size across panel
/// tabs while preserving independent annotation sessions, Undo/Redo stacks, and scroll offsets per tab.
/// Display order is the Stitch Tabs order and changes through [`Self::move_tab`].
#[derive(Debug)]
pub struct WinEditorWorkspace {
    tabs: Vec<WinEditorTab>,
    active_index: usize,
    next_tab_id: u64,
    capture_seq: u32,
    tool: WinEditorTool,
    color: RgbaColor,
    stroke_width: f32,
    dash_style: LineStyle,
    callout_style: TextBoxStyle,
    font_family: Option<String>,
    font_size: f32,
}

impl Default for WinEditorWorkspace {
    /// Creates an empty [`WinEditorWorkspace`] with default Arrow tool and red ink styling.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Empty multi-tab editor workspace.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let ws = WinEditorWorkspace::default();
    /// assert!(ws.tabs().is_empty());
    /// assert!(!ws.can_stitch_tabs());
    /// ```
    fn default() -> Self {
        Self::new()
    }
}

impl WinEditorWorkspace {
    /// Creates a new empty [`WinEditorWorkspace`].
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`Self`] - Empty workspace with default tool & style settings.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let ws = WinEditorWorkspace::new();
    /// assert_eq!(ws.tabs().len(), 0);
    /// ```
    #[must_use]
    pub const fn new() -> Self {
        Self {
            tabs: Vec::new(),
            active_index: 0,
            next_tab_id: 1,
            capture_seq: 0,
            tool: WinEditorTool::Arrow,
            color: RgbaColor::rgb(235, 55, 50),
            stroke_width: 3.0,
            dash_style: LineStyle::Solid,
            callout_style: TextBoxStyle::LightCard,
            font_family: None,
            font_size: 20.0,
        }
    }

    /// Appends `image` as a new panel tab inside the single Editor window and activates it.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `image` - Captured, imported, or stitched RGBA8 bitmap.
    /// * `title` - Optional explicit tab title (defaults to localized `"Capture #N"`).
    ///
    /// # Returns
    /// * `usize` - Zero-based index of the newly opened active tab.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// let i0 = ws.open_tab(RgbaImage::filled(80, 60, RgbaColor::white()).unwrap(), None);
    /// let i1 = ws.open_tab(RgbaImage::filled(100, 50, RgbaColor::black()).unwrap(), Some("Shot B".into()));
    /// assert_eq!((i0, i1), (0, 1));
    /// assert!(ws.can_stitch_tabs());
    /// ```
    pub fn open_tab(&mut self, image: RgbaImage, title: Option<String>) -> usize {
        let mut ctrl = WinEditorController::new(image);
        ctrl.set_tool(self.tool);
        ctrl.set_color(self.color);
        ctrl.set_stroke_width(self.stroke_width);
        ctrl.set_line_style(self.dash_style);
        ctrl.set_callout_style(self.callout_style);
        ctrl.set_font_family(self.font_family.clone());
        ctrl.set_font_size(self.font_size);

        let resolved_title = title
            .map(|t| t.trim().to_string())
            .filter(|t| !t.is_empty())
            .unwrap_or_else(|| {
                self.capture_seq = self.capture_seq.saturating_add(1);
                crate::state::wtr_args(
                    "editor.tab_capture",
                    &[("index", &self.capture_seq.to_string())],
                )
            });

        let id = self.next_tab_id;
        self.next_tab_id = self.next_tab_id.saturating_add(1);
        self.tabs.push(WinEditorTab::new(id, resolved_title, ctrl));
        self.active_index = self.tabs.len() - 1;
        self.active_index
    }

    /// Borrows all open panel tabs in display order.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `&[WinEditorTab]` - Slice of open tabs.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert!(WinEditorWorkspace::new().tabs().is_empty());
    /// ```
    #[must_use]
    pub fn tabs(&self) -> &[WinEditorTab] {
        &self.tabs
    }

    /// Returns the zero-based index of the currently active panel tab.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `usize` - Active tab index (`0` when empty).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert_eq!(WinEditorWorkspace::new().active_index(), 0);
    /// ```
    #[must_use]
    pub const fn active_index(&self) -> usize {
        self.active_index
    }

    /// Borrows the currently active panel tab, if any.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `Option<&WinEditorTab>` - Active tab reference.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert!(WinEditorWorkspace::new().active_tab().is_none());
    /// ```
    #[must_use]
    pub fn active_tab(&self) -> Option<&WinEditorTab> {
        self.tabs.get(self.active_index)
    }

    /// Mutably borrows the currently active panel tab, if any.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    ///
    /// # Returns
    /// * `Option<&mut WinEditorTab>` - Mutable active tab reference.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert!(WinEditorWorkspace::new().active_tab_mut().is_none());
    /// ```
    pub fn active_tab_mut(&mut self) -> Option<&mut WinEditorTab> {
        self.tabs.get_mut(self.active_index)
    }

    /// Mutably borrows the panel tab at `index`.
    ///
    /// # Arguments
    /// * `index` - Zero-based tab index.
    ///
    /// # Returns
    /// * `Option<&mut WinEditorTab>` - Mutable tab, or `None` when `index` is out of range.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let _ = workspace.tab_mut(0);
    /// ```
    pub fn tab_mut(&mut self, index: usize) -> Option<&mut WinEditorTab> {
        self.tabs.get_mut(index)
    }

    /// Borrows the active tab's Beautify panel configuration, if a tab is open.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `Option<&WinBeautifyPanel>` - Active tab Beautify panel reference.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert!(WinEditorWorkspace::new().active_beautify_panel().is_none());
    /// ```
    #[must_use]
    pub fn active_beautify_panel(&self) -> Option<&WinBeautifyPanel> {
        self.active_tab().map(|tab| &tab.beautify)
    }

    /// Mutably borrows the active tab's Beautify panel configuration, if a tab is open.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    ///
    /// # Returns
    /// * `Option<&mut WinBeautifyPanel>` - Mutable active tab Beautify panel reference.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert!(WinEditorWorkspace::new().active_beautify_panel_mut().is_none());
    /// ```
    pub fn active_beautify_panel_mut(&mut self) -> Option<&mut WinBeautifyPanel> {
        self.active_tab_mut().map(|tab| &mut tab.beautify)
    }

    /// Switches active focus to the panel tab at `index` and synchronizes shared tool/style settings.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `index` - Target zero-based tab index.
    ///
    /// # Returns
    /// * `bool` - `true` if `index` was valid and activated.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds indices safely return `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.open_tab(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), Some("A".into()));
    /// ws.open_tab(RgbaImage::filled(20, 20, RgbaColor::black()).unwrap(), Some("B".into()));
    /// assert!(ws.select_tab(0));
    /// assert_eq!(ws.active_index(), 0);
    /// ```
    pub fn select_tab(&mut self, index: usize) -> bool {
        if index >= self.tabs.len() {
            return false;
        }
        self.active_index = index;
        self.sync_active_tab_styles();
        true
    }

    /// Closes the panel tab at `index` and adjusts active selection to an adjacent tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `index` - Zero-based tab index to remove.
    ///
    /// # Returns
    /// * `bool` - `true` if at least one tab remains open; `false` when the workspace is now empty.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds indices leave tabs unchanged.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.open_tab(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), None);
    /// ws.open_tab(RgbaImage::filled(10, 10, RgbaColor::black()).unwrap(), None);
    /// assert!(ws.close_tab(1));
    /// assert!(!ws.close_tab(0));
    /// ```
    pub fn close_tab(&mut self, index: usize) -> bool {
        if index >= self.tabs.len() {
            return !self.tabs.is_empty();
        }
        self.tabs.remove(index);
        if self.tabs.is_empty() {
            self.active_index = 0;
            self.capture_seq = 0;
            return false;
        }
        if self.active_index >= self.tabs.len() {
            self.active_index = self.tabs.len() - 1;
        } else if index < self.active_index {
            self.active_index -= 1;
        }
        self.sync_active_tab_styles();
        true
    }

    /// Moves the panel tab at `from` so it occupies final index `to`.
    ///
    /// The moved tab keeps its annotation session and scroll offsets. When that tab is active, it stays
    /// active at `to`. Moving a different tab adjusts [`Self::active_index`] so the previously active tab
    /// stays selected.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `from` - Zero-based index of the tab to move.
    /// * `to` - Zero-based destination index in the final order.
    ///
    /// # Returns
    /// * `bool` - `true` when the tab was moved. `false` when an index is out of bounds or `from == to`.
    ///
    /// # Errors / Exceptions
    /// * None. Invalid indices leave the workspace unchanged.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.open_tab(RgbaImage::filled(8, 8, RgbaColor::white()).unwrap(), Some("A".into()));
    /// ws.open_tab(RgbaImage::filled(8, 8, RgbaColor::black()).unwrap(), Some("B".into()));
    /// ws.open_tab(RgbaImage::filled(8, 8, RgbaColor::white()).unwrap(), Some("C".into()));
    /// assert!(ws.move_tab(2, 0));
    /// assert_eq!(ws.active_index(), 0);
    /// assert_eq!(ws.tabs()[0].title, "C");
    /// assert!(!ws.move_tab(0, 0));
    /// ```
    pub fn move_tab(&mut self, from: usize, to: usize) -> bool {
        let len = self.tabs.len();
        if from >= len || to >= len || from == to {
            return false;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        if self.active_index == from {
            self.active_index = to;
        } else if from < self.active_index && to >= self.active_index {
            self.active_index -= 1;
        } else if from > self.active_index && to <= self.active_index {
            self.active_index += 1;
        }
        true
    }

    /// Resolves which horizontal tab span should receive a pointer drop.
    ///
    /// A pointer inside `[left, right)` selects that span. A pointer in a gap, or outside every span,
    /// selects the span whose midpoint is nearest. Equal distances keep the earlier span.
    ///
    /// # Arguments
    /// * `x` - Pointer X in the same coordinate space as `spans`.
    /// * `spans` - Ordered `(left, right)` edges of the visible tab pills.
    ///
    /// # Returns
    /// * `Option<usize>` - Destination tab index, or `None` when `spans` is empty.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let spans = [(0, 40), (48, 88)];
    /// assert_eq!(WinEditorWorkspace::tab_drop_index(10, &spans), Some(0));
    /// assert_eq!(WinEditorWorkspace::tab_drop_index(60, &spans), Some(1));
    /// assert_eq!(WinEditorWorkspace::tab_drop_index(200, &spans), Some(1));
    /// assert_eq!(WinEditorWorkspace::tab_drop_index(0, &[]), None);
    /// ```
    #[must_use]
    pub fn tab_drop_index(x: i32, spans: &[(i32, i32)]) -> Option<usize> {
        if spans.is_empty() {
            return None;
        }
        if let Some(idx) = spans
            .iter()
            .position(|&(left, right)| x >= left && x < right)
        {
            return Some(idx);
        }
        let mut best = 0usize;
        let mut best_dist = i32::MAX;
        for (idx, &(left, right)) in spans.iter().enumerate() {
            let mid = left.saturating_add(right.saturating_sub(left) / 2);
            let dist = (x - mid).saturating_abs();
            if dist < best_dist {
                best_dist = dist;
                best = idx;
            }
        }
        Some(best)
    }

    /// Returns whether the Editor's multi-tab Stitcher action is enabled (`tabs.len() >= 2`).
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `bool` - `true` when two or more panel tabs are open.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.open_tab(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), None);
    /// assert!(!ws.can_stitch_tabs());
    /// ws.open_tab(RgbaImage::filled(10, 10, RgbaColor::black()).unwrap(), None);
    /// assert!(ws.can_stitch_tabs());
    /// ```
    #[must_use]
    pub fn can_stitch_tabs(&self) -> bool {
        self.tabs.len() >= 2
    }

    /// Exports every open panel tab in tab order, applying each tab's own Beautify frame.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `CoreResult<Vec<(String, RgbaImage)>>` - Ordered `(tab_title, export_image)` entries.
    ///
    /// # Errors / Exceptions
    /// * Returns the first tab export error. Callers must not mutate the Stitcher queue on `Err`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.open_tab(RgbaImage::filled(20, 10, RgbaColor::white()).unwrap(), Some("One".into()));
    /// ws.open_tab(RgbaImage::filled(20, 15, RgbaColor::black()).unwrap(), Some("Two".into()));
    /// let all = ws.export_all_tabs().unwrap();
    /// assert_eq!(all.len(), 2);
    /// assert_eq!(all[0].0, "One");
    /// ```
    pub fn export_all_tabs(&self) -> CoreResult<Vec<(String, RgbaImage)>> {
        self.tabs
            .iter()
            .map(|tab| Ok((tab.title.clone(), tab.export_image()?)))
            .collect()
    }

    /// Updates the shared active tool and applies it to the current tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `tool` - Newly selected [`WinEditorTool`].
    ///
    /// # Returns
    /// * `()` - Synchronizes tool state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::{WinEditorTool, WinEditorWorkspace};
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_tool(WinEditorTool::Text);
    /// assert_eq!(ws.tool(), WinEditorTool::Text);
    /// ```
    pub fn set_tool(&mut self, tool: WinEditorTool) {
        self.tool = tool;
        self.sync_active_tab_styles();
    }

    /// Returns the workspace's active [`WinEditorTool`].
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * [`WinEditorTool`] - Active tool.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::{WinEditorTool, WinEditorWorkspace};
    ///
    /// assert_eq!(WinEditorWorkspace::new().tool(), WinEditorTool::Arrow);
    /// ```
    #[must_use]
    pub const fn tool(&self) -> WinEditorTool {
        self.tool
    }

    /// Updates the shared ink color and applies it to the active tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `color` - New RGBA color.
    ///
    /// # Returns
    /// * `()` - Synchronizes color state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaColor;
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_color(RgbaColor::rgb(10, 132, 255));
    /// assert_eq!(ws.color(), RgbaColor::rgb(10, 132, 255));
    /// ```
    pub fn set_color(&mut self, color: RgbaColor) {
        self.color = color;
        self.sync_active_tab_styles();
    }

    /// Returns the workspace's active ink color.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Active RGBA color.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert_eq!(WinEditorWorkspace::new().color().r, 235);
    /// ```
    #[must_use]
    pub const fn color(&self) -> RgbaColor {
        self.color
    }

    /// Returns the workspace's active dash style.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * [`LineStyle`] - Active dash style.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LineStyle;
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert_eq!(WinEditorWorkspace::new().line_style(), LineStyle::Solid);
    /// ```
    #[must_use]
    pub const fn line_style(&self) -> LineStyle {
        self.dash_style
    }

    /// Updates the shared stroke dash style and applies it to the active tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `line_style` - New [`LineStyle`] (`Solid` or `Dashed`).
    ///
    /// # Returns
    /// * `()` - Synchronizes dash style state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LineStyle;
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_line_style(LineStyle::Dashed);
    /// assert_eq!(ws.line_style(), LineStyle::Dashed);
    /// ```
    pub fn set_line_style(&mut self, line_style: LineStyle) {
        self.dash_style = line_style;
        self.sync_active_tab_styles();
    }

    /// Reads the text-box style applied to new Callout annotations.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`TextBoxStyle`] - Active bubble preset (`TransparentHalo`, `SolidPill`, or `LightCard`).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert_eq!(WinEditorWorkspace::new().callout_style(), TextBoxStyle::LightCard);
    /// ```
    #[must_use]
    pub const fn callout_style(&self) -> TextBoxStyle {
        self.callout_style
    }

    /// Cycles the Callout bubble preset and returns the next style.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`TextBoxStyle`] - The newly selected preset.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// assert_eq!(ws.cycle_callout_style(), TextBoxStyle::TransparentHalo);
    /// ```
    pub fn cycle_callout_style(&mut self) -> TextBoxStyle {
        self.set_callout_style(super::selection::next_callout_style(self.callout_style));
        self.callout_style
    }

    /// Sets the Callout bubble preset used for new callouts and for the style chip.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `style` - Bubble preset to show and apply to the next callout.
    ///
    /// # Returns
    /// * `()` - Updates the workspace and the active tab controller.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_callout_style(TextBoxStyle::SolidPill);
    /// assert_eq!(ws.callout_style(), TextBoxStyle::SolidPill);
    /// ```
    pub fn set_callout_style(&mut self, style: TextBoxStyle) {
        self.callout_style = style;
        self.sync_active_tab_styles();
    }

    /// Reads the current pen / eraser stroke width.
    ///
    /// # Arguments
    /// * `&self` - Workspace.
    ///
    /// # Returns
    /// * `f32` - Current stroke width in image pixels.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let width = workspace.stroke_width();
    /// ```
    pub fn stroke_width(&self) -> f32 {
        self.stroke_width
    }

    /// Updates the shared stroke thickness and applies it to the active tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `stroke_width` - Stroke width in pixels (`1.0..=64.0`).
    ///
    /// # Returns
    /// * `()` - Synchronizes stroke width.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_stroke_width(8.0);
    /// ```
    pub fn set_stroke_width(&mut self, stroke_width: f32) {
        self.stroke_width = stroke_width.clamp(1.0, 64.0);
        self.sync_active_tab_styles();
    }

    /// Updates the shared text font family and applies it to the active tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `font_family` - Optional font family name (`None` selects System Default).
    ///
    /// # Returns
    /// * `()` - Synchronizes font family.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_font_family(Some("Consolas".to_string()));
    /// assert_eq!(ws.font_family(), Some("Consolas"));
    /// ```
    pub fn set_font_family(&mut self, font_family: Option<String>) {
        self.font_family = font_family
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
        self.sync_active_tab_styles();
    }

    /// Returns the workspace's active text font family (`None` for System Default).
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `Option<&str>` - Selected font family name.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert_eq!(WinEditorWorkspace::new().font_family(), None);
    /// ```
    #[must_use]
    pub fn font_family(&self) -> Option<&str> {
        self.font_family.as_deref()
    }

    /// Updates the shared text font size (independent of stroke width) and applies it to the active tab.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    /// * `font_size` - Character size in pixels (`8.0..=200.0`).
    ///
    /// # Returns
    /// * `()` - Synchronizes font size.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// let mut ws = WinEditorWorkspace::new();
    /// ws.set_font_size(32.0);
    /// assert_eq!(ws.font_size(), 32.0);
    /// ```
    pub fn set_font_size(&mut self, font_size: f32) {
        self.font_size = font_size.clamp(8.0, 200.0);
        self.sync_active_tab_styles();
    }

    /// Returns the workspace's active text font size in pixels.
    ///
    /// # Arguments
    /// * `&self` - Workspace reference.
    ///
    /// # Returns
    /// * `f32` - Active font size.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::editor::WinEditorWorkspace;
    ///
    /// assert_eq!(WinEditorWorkspace::new().font_size(), 20.0);
    /// ```
    #[must_use]
    pub const fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Copies the primary selection's font, size, color, stroke, dash, and callout preset
    /// onto the shared style chips.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    ///
    /// # Returns
    /// * `bool` - `true` when a chip value changed.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let changed = workspace.sync_shared_styles_from_selection();
    /// ```
    pub fn sync_shared_styles_from_selection(&mut self) -> bool {
        let text = self
            .active_tab()
            .and_then(|tab| tab.ctrl.selected_text_style());
        let shape = self
            .active_tab()
            .and_then(|tab| tab.ctrl.selected_shape_style());
        let callout = self
            .active_tab()
            .and_then(|tab| super::selection::primary_callout_style(&tab.ctrl));
        let mut changed = false;
        if let Some((_, fam, size, color)) = text {
            if self.font_family.as_deref() != fam.as_deref() {
                self.set_font_family(fam);
                changed = true;
            }
            if self.font_size != size {
                self.set_font_size(size);
                changed = true;
            }
            if self.color != color {
                self.set_color(color);
                changed = true;
            }
        }
        if let Some((color, width, dash)) = shape {
            if self.color != color {
                self.set_color(color);
                changed = true;
            }
            if self.stroke_width != width {
                self.set_stroke_width(width);
                changed = true;
            }
            if let Some(style) = dash
                && self.line_style() != style
            {
                self.set_line_style(style);
                changed = true;
            }
        }
        if let Some(style) = callout
            && self.callout_style != style
        {
            self.set_callout_style(style);
            changed = true;
        }
        changed
    }

    /// Propagates workspace-wide tool and style settings into the active tab's [`WinEditorController`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable workspace.
    ///
    /// # Returns
    /// * `()` - Updates active tab controller fields if a tab exists.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// self.sync_active_tab_styles();
    /// ```
    fn sync_active_tab_styles(&mut self) {
        let tool = self.tool;
        let color = self.color;
        let stroke = self.stroke_width;
        let dash = self.dash_style;
        let callout = self.callout_style;
        let fam = self.font_family.clone();
        let fsize = self.font_size;
        if let Some(tab) = self.tabs.get_mut(self.active_index) {
            tab.ctrl.set_tool(tool);
            tab.ctrl.set_color(color);
            tab.ctrl.set_stroke_width(stroke);
            tab.ctrl.set_line_style(dash);
            tab.ctrl.set_callout_style(callout);
            tab.ctrl.set_font_family(fam);
            tab.ctrl.set_font_size(fsize);
        }
    }
}
