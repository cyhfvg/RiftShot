//! Single panel tab state (`WinEditorTab`) for the multi-tab Windows Editor workspace.

use riftshot_core::beautify::{compute_beautify_layout, render_beautified};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaImage;

use super::{WinBeautifyPanel, WinEditorController};

/// Single panel tab entry inside [`super::WinEditorWorkspace`].
#[derive(Debug)]
pub struct WinEditorTab {
    /// Stable monotonic tab identifier.
    pub id: u64,
    /// Display caption shown in the panel tab strip (e.g. `"Capture #1"` or filename).
    pub title: String,
    /// Independent annotation editing controller with its own 50-step Undo/Redo history.
    pub ctrl: WinEditorController,
    /// Saved horizontal canvas scroll offset for this tab.
    pub scroll_x: i32,
    /// Saved vertical canvas scroll offset for this tab.
    pub scroll_y: i32,
    /// Saved canvas zoom in thousandths (`1000` = 100%).
    pub zoom_millis: i32,
    /// Per-tab Beautify panel configuration.
    pub beautify: WinBeautifyPanel,
    /// Session revision captured at creation or the most recent Copy/Save export.
    saved_revision: u64,
    /// Beautify configuration captured at creation or the most recent Copy/Save export.
    saved_beautify: WinBeautifyPanel,
}

impl WinEditorTab {
    /// Creates a fresh clean [`WinEditorTab`] with default Beautify settings and zeroed scroll offsets.
    ///
    /// # Arguments
    /// * `id` - Stable monotonic tab identifier.
    /// * `title` - Initial display caption.
    /// * `ctrl` - Owning [`WinEditorController`] for this tab's screenshot.
    ///
    /// # Returns
    /// * [`Self`] - Newly initialized clean tab.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let tab = WinEditorTab::new(1, "Capture #1".to_string(), ctrl);
    /// assert!(!tab.is_dirty());
    /// ```
    #[must_use]
    pub fn new(id: u64, title: String, ctrl: WinEditorController) -> Self {
        let saved_revision = ctrl.session.revision();
        let beautify = WinBeautifyPanel::default();
        Self {
            id,
            title,
            ctrl,
            scroll_x: 0,
            scroll_y: 0,
            zoom_millis: 1000,
            beautify,
            saved_revision,
            saved_beautify: beautify,
        }
    }

    /// Returns whether this tab has unsaved annotation, transform, or Beautify changes since last export.
    ///
    /// # Arguments
    /// * `&self` - Tab reference.
    ///
    /// # Returns
    /// * `bool` - `true` when the session revision or Beautify configuration differs from the last clean state.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// if tab.is_dirty() { ... }
    /// ```
    #[must_use]
    pub fn is_dirty(&self) -> bool {
        self.ctrl.session.revision() != self.saved_revision || self.beautify != self.saved_beautify
    }

    /// Marks the tab's current session revision and Beautify configuration as cleanly exported.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable tab reference.
    ///
    /// # Returns
    /// * `()` - Updates clean snapshot markers.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// tab.mark_clean();
    /// ```
    pub fn mark_clean(&mut self) {
        self.saved_revision = self.ctrl.session.revision();
        self.saved_beautify = self.beautify;
    }

    /// Returns `(display_width, display_height, content_x, content_y)` for this tab's canvas.
    ///
    /// When Beautify is enabled, returns the framed output dimensions and centered screenshot
    /// origin; otherwise returns the raw screenshot dimensions with `(0, 0)` offset.
    ///
    /// # Arguments
    /// * `&self` - Tab reference.
    ///
    /// # Returns
    /// * `(u32, u32, u32, u32)` - `(disp_w, disp_h, content_x, content_y)`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let (dw, dh, ox, oy) = tab.display_layout();
    /// ```
    #[must_use]
    pub fn display_layout(&self) -> (u32, u32, u32, u32) {
        let (iw, ih) = self.ctrl.image_dimensions();
        if !self.beautify.enabled {
            return (iw, ih, 0, 0);
        }
        let cfg = self.beautify.to_core_config();
        let layout = compute_beautify_layout(iw, ih, &cfg);
        (
            layout.out_width,
            layout.out_height,
            layout.content_x,
            layout.content_y,
        )
    }

    /// Renders this tab's export image, applying Beautify framing when that tab enables it.
    ///
    /// # Arguments
    /// * `&self` - Tab reference.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Raw annotated image, or the framed render when Beautify is enabled.
    ///
    /// # Errors / Exceptions
    /// * Returns the Beautify renderer error when framing is enabled and the framed canvas cannot be allocated.
    ///
    /// # Examples
    /// ```ignore
    /// let img = tab.export_image()?;
    /// ```
    pub fn export_image(&self) -> CoreResult<RgbaImage> {
        let raw = self.ctrl.render();
        if !self.beautify.enabled {
            return Ok(raw);
        }
        render_beautified(&raw, &self.beautify.to_core_config())
    }

    /// Renders this tab's composited RGBA8 image, applying Beautify framing when enabled.
    ///
    /// # Arguments
    /// * `&self` - Tab reference.
    ///
    /// # Returns
    /// * [`RgbaImage`] - Composited (and optionally beautified) RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to the raw composited image if Beautify rendering fails.
    ///
    /// # Examples
    /// ```ignore
    /// let img = tab.render_display_image();
    /// ```
    #[must_use]
    pub fn render_display_image(&self) -> RgbaImage {
        self.export_image().unwrap_or_else(|_| self.ctrl.render())
    }
}
