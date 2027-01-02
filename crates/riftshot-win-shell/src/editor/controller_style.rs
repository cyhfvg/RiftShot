//! Color, stroke, and dash restyles for [`WinEditorController`].

use riftshot_core::annotate::{LineStyle, RasterTextBitmap};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaColor;

use super::{WinEditorController, selection};

impl WinEditorController {
    /// Recolors every selected shape. Each mark keeps its own stroke width and dash.
    ///
    /// Highlighter marks keep their current nib width. Text and callout glyphs are rewritten
    /// separately by [`Self::recolor_selected_with_text`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New stroke or fill color.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when at least one selected item changed.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when a selected item cannot be restyled.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.recolor_selected(RgbaColor::red())?;
    /// ```
    pub fn recolor_selected(&mut self, color: RgbaColor) -> CoreResult<bool> {
        selection::recolor_selected(self, color)
    }

    /// Recolors selected shapes and selected text or callouts as one undo step.
    ///
    /// Each shape keeps its own stroke width and dash. Each text or callout keeps its own font.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New stroke, fill, or text color.
    /// * `rasters` - `(id, bitmap)` pairs for selected text and callouts, rasterized at `color`.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when at least one selected item changed.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when a selected item cannot be restyled.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.recolor_selected_with_text(RgbaColor::red(), &[(id, None)])?;
    /// ```
    pub fn recolor_selected_with_text(
        &mut self,
        color: RgbaColor,
        rasters: &[(u64, Option<RasterTextBitmap>)],
    ) -> CoreResult<bool> {
        self.set_color(color);
        self.session.begin_gesture();
        let result = (|| {
            let shapes =
                selection::apply_style_change(self, selection::StyleChange::Color(color), false)?;
            let texts = self.apply_style_to_text_ids_in_open_gesture(rasters, false)?;
            Ok(shapes || texts)
        })();
        self.session.end_gesture();
        result
    }

    /// Applies a toolbar stroke preset. Each mark keeps its own color and dash.
    ///
    /// Highlighter nib width follows [`riftshot_core::annotate::highlighter_nib_width`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `stroke_width` - Toolbar stroke preset in image pixels.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when at least one selected item changed.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when a selected item cannot be restyled.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.restroke_selected_from_toolbar(8.0)?;
    /// ```
    pub fn restroke_selected_from_toolbar(&mut self, stroke_width: f32) -> CoreResult<bool> {
        selection::restroke_selected_from_toolbar(self, stroke_width)
    }

    /// Applies solid or dashed style. Each mark keeps its own color and stroke width.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `line_style` - Solid or dashed stroke style.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when at least one selected item changed.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when a selected item cannot be restyled.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.redash_selected(LineStyle::Dashed)?;
    /// ```
    pub fn redash_selected(&mut self, line_style: LineStyle) -> CoreResult<bool> {
        selection::redash_selected(self, line_style)
    }
}
