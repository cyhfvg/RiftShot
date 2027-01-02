//! Windows macOS-aligned modern annotation editor controller, multi-tab workspace, and native Win32 Editor window.

mod beautify;
#[cfg(windows)]
mod beautify_actions;
#[cfg(windows)]
mod canvas_zoom;
mod controller_ops;
mod controller_style;
#[cfg(test)]
mod copy_shortcut_tests;
mod gesture;
#[cfg(windows)]
mod inline_text;
#[cfg(windows)]
mod inline_text_ime;
mod selection;
#[cfg(test)]
mod stitch_export_tests;
#[cfg(test)]
mod style_tests;
#[cfg(test)]
mod tests;
mod tool;
#[cfg(windows)]
pub mod win32;
#[cfg(windows)]
mod win32_actions;
#[cfg(windows)]
mod win32_export;
#[cfg(windows)]
mod win32_quit;

#[cfg(windows)]
mod win32_canvas;
#[cfg(windows)]
mod win32_canvas_chrome;
#[cfg(windows)]
mod win32_canvas_paint;
#[cfg(windows)]
mod win32_canvas_scroll;
#[cfg(windows)]
mod win32_geom;
#[cfg(windows)]
mod win32_layout;

#[cfg(windows)]
mod win32_keys;
#[cfg(windows)]
mod win32_paint;
#[cfg(windows)]
mod win32_style_menu;
mod workspace;
mod workspace_tab;
pub use crate::stitcher::WinStitchController;
pub use beautify::{
    WinAspectPreset, WinBackdropPreset, WinBeautifyPanel, clamp_beautify_step, framed_size,
};
pub use gesture::{clamp_draw_point, constrain_draw_point};
use riftshot_core::annotate::{AnnotationSession, DEFAULT_MAX_HISTORY, LineStyle, TextBoxStyle};
use riftshot_core::image_buf::{RgbaColor, RgbaImage};
pub use tool::{FONT_SIZE_PRESETS, WINDOWS_FONT_FAMILIES, WinEditorTool};
pub use workspace::{WinEditorTab, WinEditorWorkspace};

/// Portable controller wrapping [`AnnotationSession`] for one tab inside the Windows annotation editor.
#[derive(Debug)]
pub struct WinEditorController {
    pub(super) session: AnnotationSession,
    pub(super) tool: WinEditorTool,
    pub(super) color: RgbaColor,
    pub(super) stroke_width: f32,
    pub(super) line_style: LineStyle,
    pub(super) font_family: Option<String>,
    pub(super) font_size: f32,
    pub(super) callout_style: TextBoxStyle,
    pub(super) selected_id: Option<u64>,
    pub(super) extra_ids: Vec<u64>,
}

impl WinEditorController {
    /// Creates a new [`WinEditorController`] around a captured screenshot bitmap.
    ///
    /// # Arguments
    /// * `image` - Captured RGBA8 screenshot.
    ///
    /// # Returns
    /// * [`WinEditorController`] - Initialized controller with 50-step Undo/Redo history.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(100, 80, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.tool(), WinEditorTool::Arrow);
    /// ```
    #[must_use]
    pub fn new(image: RgbaImage) -> Self {
        Self {
            session: AnnotationSession::new(image, DEFAULT_MAX_HISTORY),
            tool: WinEditorTool::Arrow,
            color: RgbaColor::rgb(235, 55, 50),
            stroke_width: 3.0,
            line_style: LineStyle::Solid,
            font_family: None,
            font_size: 20.0,
            callout_style: TextBoxStyle::LightCard,
            selected_id: None,
            extra_ids: Vec::new(),
        }
    }

    /// Returns the base screenshot dimensions `(width, height)` in pixels.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `(u32, u32)` - Image `(width, height)`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.image_dimensions(), (120, 80));
    /// ```
    #[must_use]
    pub fn image_dimensions(&self) -> (u32, u32) {
        let base = self.session.base_image();
        (base.width(), base.height())
    }

    /// Returns the currently active [`WinEditorTool`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`WinEditorTool`] - Active drawing tool.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::StepNumber);
    /// assert_eq!(ctrl.tool(), WinEditorTool::StepNumber);
    /// ```
    #[must_use]
    pub const fn tool(&self) -> WinEditorTool {
        self.tool
    }

    /// Switches the active drawing tool.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `tool` - Newly selected tool.
    ///
    /// # Returns
    /// * `()` - Updates active tool.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible setter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::MosaicRect);
    /// ```
    pub fn set_tool(&mut self, tool: WinEditorTool) {
        self.tool = tool;
    }

    /// Returns the active stroke/fill/text color.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`RgbaColor`] - Active annotation color.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_color(RgbaColor::rgb(0, 120, 255));
    /// assert_eq!(ctrl.color(), RgbaColor::rgb(0, 120, 255));
    /// ```
    #[must_use]
    pub const fn color(&self) -> RgbaColor {
        self.color
    }

    /// Updates the active stroke/fill/text color.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New RGBA color.
    ///
    /// # Returns
    /// * `()` - Updates active color.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible setter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_color(RgbaColor::rgb(0, 120, 255));
    /// ```
    pub fn set_color(&mut self, color: RgbaColor) {
        self.color = color;
    }

    /// Returns the active stroke thickness in pixels.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `f32` - Active stroke thickness.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_stroke_width(5.0);
    /// assert_eq!(ctrl.stroke_width(), 5.0);
    /// ```
    #[must_use]
    pub const fn stroke_width(&self) -> f32 {
        self.stroke_width
    }

    /// Updates active stroke thickness independently of text font size.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `stroke_width` - Stroke width in pixels (`1.0..=64.0`).
    ///
    /// # Returns
    /// * `()` - Updates active stroke width.
    ///
    /// # Errors / Exceptions
    /// * None. Clamps invalid values safely.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_stroke_width(8.0);
    /// assert_eq!(ctrl.stroke_width(), 8.0);
    /// assert_eq!(ctrl.font_size(), 20.0);
    /// ```
    pub fn set_stroke_width(&mut self, stroke_width: f32) {
        self.stroke_width = stroke_width.clamp(1.0, 64.0);
    }

    /// Updates the active dash style.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `line_style` - New dash style.
    ///
    /// # Returns
    /// * `()` - Updates active dash style.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LineStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_line_style(LineStyle::Dashed);
    /// ```
    /// Updates the text-box preset applied to new Callout annotations.
    ///
    /// # Arguments
    /// * `style` - Bubble preset (`TransparentHalo`, `SolidPill`, or `LightCard`).
    ///
    /// # Returns
    /// * `()` - Stores the preset for the next committed Callout.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_callout_style(TextBoxStyle::SolidPill);
    /// assert_eq!(ctrl.callout_style(), TextBoxStyle::SolidPill);
    /// ```
    pub const fn set_callout_style(&mut self, style: TextBoxStyle) {
        self.callout_style = style;
    }

    /// Reads the text-box preset applied to new Callout annotations.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`TextBoxStyle`] - Active bubble preset.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::TextBoxStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.callout_style(), TextBoxStyle::LightCard);
    /// ```
    #[must_use]
    pub const fn callout_style(&self) -> TextBoxStyle {
        self.callout_style
    }

    /// Updates the active dash style.
    ///
    /// # Arguments
    /// * `line_style` - New dash style (`Solid` or `Dashed`).
    ///
    /// # Returns
    /// * `()` - Stores the dash style used by the next committed stroke.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LineStyle;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_line_style(LineStyle::Dashed);
    /// ```
    pub fn set_line_style(&mut self, line_style: LineStyle) {
        self.line_style = line_style;
    }

    /// Returns the active text font family (`None` selects the platform default font).
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<&str>` - Selected font family name.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_font_family(Some("Consolas".to_string()));
    /// assert_eq!(ctrl.font_family(), Some("Consolas"));
    /// ```
    #[must_use]
    pub fn font_family(&self) -> Option<&str> {
        self.font_family.as_deref()
    }

    /// Updates the active text font family (`None` or blank selects the system default font).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `font_family` - Optional font family name.
    ///
    /// # Returns
    /// * `()` - Updates active font family.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_font_family(Some("Georgia".to_string()));
    /// assert_eq!(ctrl.font_family(), Some("Georgia"));
    /// ```
    pub fn set_font_family(&mut self, font_family: Option<String>) {
        self.font_family = font_family
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty());
    }

    /// Returns the active text / step badge font size in pixels.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `f32` - Active font size.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.font_size(), 20.0);
    /// ```
    #[must_use]
    pub const fn font_size(&self) -> f32 {
        self.font_size
    }

    /// Updates active text / step badge font size independently of stroke width.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `font_size` - Font height in pixels (`8.0..=200.0`).
    ///
    /// # Returns
    /// * `()` - Updates active font size.
    ///
    /// # Errors / Exceptions
    /// * None. Clamps invalid values safely.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.set_font_size(36.0);
    /// assert_eq!(ctrl.font_size(), 36.0);
    /// assert_eq!(ctrl.stroke_width(), 3.0);
    /// ```
    pub fn set_font_size(&mut self, font_size: f32) {
        self.font_size = font_size.clamp(8.0, 200.0);
    }
}
