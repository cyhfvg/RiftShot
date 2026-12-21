//! Selection, style updates, gesture transforms, and history operations for [`WinEditorController`].

use riftshot_core::annotate::{AnnotationKind, LayerOrderOp, LineStyle, Point2D, RasterTextBitmap};
use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::{RgbaColor, RgbaImage};

use super::{WinEditorController, selection};

impl WinEditorController {
    /// Returns text content and style metadata if the selected annotation is text or a callout.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<(String, Option<String>, f32, RgbaColor)>` - `(text, font_family, font_size, color)` of the selected Text item.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Text);
    /// ctrl.set_font_family(Some("Arial".to_string()));
    /// ctrl.set_font_size(28.0);
    /// ctrl.commit_drag(Point2D::new(20.0, 20.0), Point2D::new(20.0, 20.0), Some("Hello".into())).unwrap();
    /// let (txt, fam, size, _) = ctrl.selected_text_style().unwrap();
    /// assert_eq!(txt, "Hello");
    /// assert_eq!(fam.as_deref(), Some("Arial"));
    /// assert_eq!(size, 28.0);
    /// ```
    #[must_use]
    pub fn selected_text_style(&self) -> Option<(String, Option<String>, f32, RgbaColor)> {
        let sel_id = self.selected_id?;
        self.session
            .items()
            .iter()
            .find(|it| it.id == sel_id)
            .and_then(|it| match &it.kind {
                AnnotationKind::Text {
                    text,
                    font_family,
                    font_size,
                    text_color,
                    ..
                }
                | AnnotationKind::Callout {
                    text,
                    font_family,
                    font_size,
                    text_color,
                    ..
                } => Some((text.clone(), font_family.clone(), *font_size, *text_color)),
                _ => None,
            })
    }

    /// Returns color, stroke width, and dash of the primary selected shape.
    ///
    /// Rect, ellipse, line, and arrow include their dash style. Pen and highlighter report
    /// color and width with `line_style = None` because they have no dash.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<(RgbaColor, f32, Option<LineStyle>)>` - `(color, stroke_width, line_style)` when
    ///   the primary selection is a stroked mark. `None` for text, callout, or an empty selection.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::{LineStyle, Point2D};
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Rect);
    /// ctrl.set_color(RgbaColor::rgb(1, 2, 3));
    /// ctrl.set_stroke_width(8.0);
    /// ctrl.set_line_style(LineStyle::Dashed);
    /// ctrl.commit_drag(Point2D::new(10.0, 10.0), Point2D::new(40.0, 30.0), None).unwrap();
    /// let (color, width, style) = ctrl.selected_shape_style().unwrap();
    /// assert_eq!(color, RgbaColor::rgb(1, 2, 3));
    /// assert_eq!(width, 8.0);
    /// assert_eq!(style, Some(LineStyle::Dashed));
    /// ```
    #[must_use]
    pub fn selected_shape_style(&self) -> Option<(RgbaColor, f32, Option<LineStyle>)> {
        let sel_id = self.selected_id?;
        self.session
            .items()
            .iter()
            .find(|it| it.id == sel_id)
            .and_then(|it| match &it.kind {
                AnnotationKind::Rect {
                    stroke_color,
                    stroke_width,
                    line_style,
                    ..
                }
                | AnnotationKind::Ellipse {
                    stroke_color,
                    stroke_width,
                    line_style,
                    ..
                } => Some((*stroke_color, *stroke_width, Some(*line_style))),
                AnnotationKind::Line {
                    color,
                    stroke_width,
                    line_style,
                    ..
                }
                | AnnotationKind::Arrow {
                    color,
                    stroke_width,
                    line_style,
                    ..
                } => Some((*color, *stroke_width, Some(*line_style))),
                AnnotationKind::Pen {
                    color,
                    stroke_width,
                    ..
                }
                | AnnotationKind::Highlighter {
                    color,
                    stroke_width,
                    ..
                } => Some((*color, *stroke_width, None)),
                _ => None,
            })
    }

    /// Updates the currently selected [`AnnotationKind::Text`] item with the controller's active font family,
    /// font size, color, and freshly rasterized glyph bitmap, recording an undo step.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `raster_bitmap` - Optional freshly rasterized native glyph bitmap for the new style.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if a selected Text annotation existed and was updated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidAnnotation`] if the updated annotation fails validation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Text);
    /// ctrl.commit_drag(Point2D::new(10.0, 10.0), Point2D::new(10.0, 10.0), Some("Hi".into())).unwrap();
    /// ctrl.set_font_family(Some("Georgia".to_string()));
    /// ctrl.set_font_size(32.0);
    /// assert!(ctrl.apply_style_to_selected_text(None).unwrap());
    /// assert_eq!(ctrl.selected_text_style().unwrap().2, 32.0);
    /// ```
    pub fn apply_style_to_selected_text(
        &mut self,
        raster_bitmap: Option<RasterTextBitmap>,
    ) -> CoreResult<bool> {
        let Some(sel_id) = self.selected_id else {
            return Ok(false);
        };
        let Some(existing) = self
            .session
            .items()
            .iter()
            .find(|it| it.id == sel_id)
            .map(|it| it.kind.clone())
        else {
            return Ok(false);
        };
        let Some(updated) = restyle_text_kind(
            existing,
            self.font_family.clone(),
            self.font_size,
            self.color,
            raster_bitmap,
        ) else {
            return Ok(false);
        };
        self.session.update_item(sel_id, updated)?;
        Ok(true)
    }

    /// Returns each selected text or callout with the font stored on that annotation.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Vec<(u64, String, Option<String>, f32, RgbaColor)>` - `(id, text, font_family, font_size, color)`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let texts = ctrl.selected_text_contents();
    /// ```
    #[must_use]
    pub fn selected_text_contents(&self) -> Vec<(u64, String, Option<String>, f32, RgbaColor)> {
        selection::selected_ids(self)
            .into_iter()
            .filter_map(|id| {
                let kind = self
                    .session
                    .items()
                    .iter()
                    .find(|item| item.id == id)
                    .map(|item| item.kind.clone())?;
                match kind {
                    AnnotationKind::Text {
                        text,
                        font_family,
                        font_size,
                        text_color,
                        ..
                    }
                    | AnnotationKind::Callout {
                        text,
                        font_family,
                        font_size,
                        text_color,
                        ..
                    } => Some((id, text, font_family, font_size, text_color)),
                    _ => None,
                }
            })
            .collect()
    }

    /// Restyles every listed text or callout as one undo step.
    ///
    /// `toolbar_font` uses the controller font and keeps each annotation's color.
    /// Otherwise the new controller color is applied and each annotation keeps its own font.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `rasters` - `(id, bitmap)` pairs rasterized with the font and color that will be stored.
    /// * `toolbar_font` - `true` for a font-family or font-size edit. `false` for a color edit.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when at least one text or callout was updated.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidAnnotation`] if an updated annotation fails validation.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.apply_style_to_text_ids(&[(id, None)], false)?;
    /// ```
    pub fn apply_style_to_text_ids(
        &mut self,
        rasters: &[(u64, Option<RasterTextBitmap>)],
        toolbar_font: bool,
    ) -> CoreResult<bool> {
        if rasters.is_empty() {
            return Ok(false);
        }
        self.session.begin_gesture();
        let mut changed = false;
        for (id, raster) in rasters {
            let Some(existing) = self
                .session
                .items()
                .iter()
                .find(|item| item.id == *id)
                .map(|item| item.kind.clone())
            else {
                continue;
            };
            let (font_family, font_size, color) = match &existing {
                AnnotationKind::Text {
                    font_family,
                    font_size,
                    text_color,
                    ..
                }
                | AnnotationKind::Callout {
                    font_family,
                    font_size,
                    text_color,
                    ..
                } => {
                    if toolbar_font {
                        (self.font_family.clone(), self.font_size, *text_color)
                    } else {
                        (font_family.clone(), *font_size, self.color)
                    }
                }
                _ => continue,
            };
            let Some(updated) =
                restyle_text_kind(existing, font_family, font_size, color, raster.clone())
            else {
                continue;
            };
            self.session.update_item_coalesced(*id, updated)?;
            changed = true;
        }
        self.session.end_gesture();
        Ok(changed)
    }

    /// Rewrites the text and bitmap of an existing text or callout annotation.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `id` - Annotation identifier.
    /// * `text` - Replacement UTF-8 string.
    /// * `next_font_family` - Font family used to rasterize `raster_bitmap`.
    /// * `next_font_size` - Font size used to rasterize `raster_bitmap`.
    /// * `next_text_color` - Ink color used to rasterize `raster_bitmap`.
    /// * `raster_bitmap` - Fresh native glyph bitmap, if rasterization succeeded.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when `id` is a text or callout annotation.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError`] when the annotation is missing or invalid.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.rewrite_text_annotation(1, "Hello".into(), None, 20.0, RgbaColor::black(), bmp)?;
    /// ```
    pub fn rewrite_text_annotation(
        &mut self,
        id: u64,
        text: String,
        next_font_family: Option<String>,
        next_font_size: f32,
        next_text_color: RgbaColor,
        raster_bitmap: Option<RasterTextBitmap>,
    ) -> CoreResult<bool> {
        let Some(mut kind) = self
            .session
            .items()
            .iter()
            .find(|it| it.id == id)
            .map(|it| it.kind.clone())
        else {
            return Ok(false);
        };
        match &mut kind {
            AnnotationKind::Text {
                text: slot,
                font_family,
                font_size,
                text_color,
                raster_bitmap: bmp,
                ..
            }
            | AnnotationKind::Callout {
                text: slot,
                font_family,
                font_size,
                text_color,
                raster_bitmap: bmp,
                ..
            } => {
                *slot = text;
                *font_family = next_font_family;
                *font_size = next_font_size;
                *text_color = next_text_color;
                *bmp = raster_bitmap;
            }
            _ => return Ok(false),
        }
        self.session.update_item(id, kind)?;
        self.selected_id = Some(id);
        Ok(true)
    }

    /// Replaces the selected text or callout bitmap after a handle resize and keeps the anchored corner.
    ///
    /// Handle drags bilinear-scale the previous bitmap for live preview. This writes a freshly
    /// rasterized bitmap at the final `font_size` so repeated resizes stay sharp.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `handle` - Handle that was dragged, used to keep the opposite corner fixed.
    /// * `raster_bitmap` - Fresh native glyph bitmap at the current font size.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when a selected text or callout bitmap was replaced.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError`] when the updated annotation fails validation.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.replace_selected_text_bitmap(ResizeHandle::TopLeft, bmp)?;
    /// ```
    pub fn replace_selected_text_bitmap(
        &mut self,
        handle: riftshot_core::capture_math::ResizeHandle,
        raster_bitmap: RasterTextBitmap,
    ) -> CoreResult<bool> {
        let Some(sel_id) = self.selected_id else {
            return Ok(false);
        };
        let Some(mut kind) = self
            .session
            .items()
            .iter()
            .find(|it| it.id == sel_id)
            .map(|it| it.kind.clone())
        else {
            return Ok(false);
        };
        let (x, y, old_w, old_h, slot) = match &mut kind {
            AnnotationKind::Text {
                x,
                y,
                raster_bitmap: slot,
                ..
            }
            | AnnotationKind::Callout {
                x,
                y,
                raster_bitmap: slot,
                ..
            } => {
                let (old_w, old_h) = slot.as_ref().map_or(
                    (raster_bitmap.width as f32, raster_bitmap.height as f32),
                    |bmp| (bmp.width as f32, bmp.height as f32),
                );
                (x, y, old_w, old_h, slot)
            }
            _ => return Ok(false),
        };
        let new_w = raster_bitmap.width as f32;
        let new_h = raster_bitmap.height as f32;
        if matches!(
            handle,
            riftshot_core::capture_math::ResizeHandle::TopLeft
                | riftshot_core::capture_math::ResizeHandle::Left
                | riftshot_core::capture_math::ResizeHandle::BottomLeft
        ) {
            *x -= new_w - old_w;
        }
        if matches!(
            handle,
            riftshot_core::capture_math::ResizeHandle::TopLeft
                | riftshot_core::capture_math::ResizeHandle::Top
                | riftshot_core::capture_math::ResizeHandle::TopRight
        ) {
            *y -= new_h - old_h;
        }
        *slot = Some(raster_bitmap);
        self.session.update_item_coalesced(sel_id, kind)?;
        Ok(true)
    }

    /// Returns the next auto-incrementing step badge number (`1, 2, 3...`).
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `u32` - Next step number assigned to a newly placed step badge.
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
    /// assert_eq!(ctrl.next_step_number(), 1);
    /// ```
    #[must_use]
    pub const fn next_step_number(&self) -> u32 {
        self.session.next_step_number()
    }

    /// Returns the currently selected annotation ID, if any.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Option<u64>` - Selected annotation ID.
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
    /// assert!(ctrl.selected_id().is_none());
    /// ```
    #[must_use]
    pub const fn selected_id(&self) -> Option<u64> {
        self.selected_id
    }

    /// Returns how many annotations are currently selected (anchor + shift-click extras).
    ///
    /// # Arguments
    /// * `&self` - Immutable controller.
    ///
    /// # Returns
    /// * `usize` - Selected annotation count; `0` when nothing is selected.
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
    /// assert_eq!(ctrl.selected_count(), 0);
    /// ```
    #[must_use]
    pub fn selected_count(&self) -> usize {
        if self.selected_id.is_some() {
            1 + self.extra_ids.len()
        } else {
            0
        }
    }

    /// Hit-tests the top-most annotation under `(x, y)` and updates the active selection.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `x` - Image pixel X coordinate.
    /// * `y` - Image pixel Y coordinate.
    ///
    /// # Returns
    /// * `Option<u64>` - Newly selected annotation ID, or `None` if background was clicked.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible hit test.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::StepNumber);
    /// let id = ctrl.commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None).unwrap();
    /// assert_eq!(ctrl.select_at(40.0, 40.0), id);
    /// ```
    pub fn select_at(&mut self, x: f32, y: f32) -> Option<u64> {
        self.extra_ids.clear();
        self.selected_id = self.session.hit_test(x, y, 8.0);
        self.selected_id
    }

    /// Moves the currently selected annotation by `(dx, dy)` pixels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `dx` - Horizontal delta in image pixels.
    /// * `dy` - Vertical delta in image pixels.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if a selected annotation was moved.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if selected ID is stale.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::StepNumber);
    /// ctrl.commit_drag(Point2D::new(40.0, 40.0), Point2D::new(40.0, 40.0), None).unwrap();
    /// assert!(ctrl.move_selected(10.0, -5.0).unwrap());
    /// ```
    pub fn move_selected(&mut self, dx: f32, dy: f32) -> CoreResult<bool> {
        selection::move_selected(self, dx, dy)
    }

    /// Resizes the primary selection through a resize handle.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `handle` - Resize handle to apply.
    /// * `dx` - Horizontal delta in image pixels.
    /// * `dy` - Vertical delta in image pixels.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` when the selection was resized.
    ///
    /// # Errors / Exceptions
    /// * Returns an error when the selection is stale.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.resize_selected(ResizeHandle::BottomRight, 10.0, 5.0)?;
    /// ```
    pub fn resize_selected(
        &mut self,
        handle: riftshot_core::capture_math::ResizeHandle,
        dx: f32,
        dy: f32,
    ) -> CoreResult<bool> {
        selection::resize_selected(self, handle, dx, dy)
    }

    /// Restyles the current selection with the active color, stroke width, and line style.
    ///
    /// Highlighter marks keep their current nib width. Use [`Self::restyle_selected_from_toolbar`]
    /// when the stroke dropdown itself changed.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New stroke or fill color.
    /// * `stroke_width` - New stroke width in image pixels for non-highlighter marks.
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
    /// ctrl.restyle_selected(RgbaColor::red(), 4.0, LineStyle::Solid)?;
    /// ```
    pub fn restyle_selected(
        &mut self,
        color: RgbaColor,
        stroke_width: f32,
        line_style: LineStyle,
    ) -> CoreResult<bool> {
        selection::restyle_selected(self, color, stroke_width, line_style)
    }

    /// Restyles the current selection and maps a toolbar stroke preset onto highlighter width.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `color` - New stroke or fill color.
    /// * `stroke_width` - Toolbar stroke preset in image pixels.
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
    /// ctrl.restyle_selected_from_toolbar(RgbaColor::red(), 8.0, LineStyle::Solid)?;
    /// ```
    pub fn restyle_selected_from_toolbar(
        &mut self,
        color: RgbaColor,
        stroke_width: f32,
        line_style: LineStyle,
    ) -> CoreResult<bool> {
        selection::restyle_selected_from_toolbar(self, color, stroke_width, line_style)
    }

    /// Opens a pointer-drag undo group for the active annotation session.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - The session records one undo step for the following moves.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(8, 8, RgbaColor::white()).unwrap());
    /// ctrl.begin_move_gesture();
    /// ```
    pub fn begin_move_gesture(&mut self) {
        self.session.begin_gesture();
    }

    /// Closes the pointer-drag undo group opened by [`Self::begin_move_gesture`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - Later edits record their own undo steps.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state transition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(8, 8, RgbaColor::white()).unwrap());
    /// ctrl.end_move_gesture();
    /// ```
    pub fn end_move_gesture(&mut self) {
        self.session.end_gesture();
    }

    /// Commits a two-point pointer drag gesture `(start -> end)` according to the currently selected tool.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `start` - Gesture start pixel coordinate.
    /// * `end` - Gesture end pixel coordinate.
    /// * `text` - Optional text string used when `tool == WinEditorTool::Text`.
    ///
    /// # Returns
    /// * `CoreResult<Option<u64>>` - Assigned annotation ID, or `None` in Select mode.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::InvalidAnnotation`] if geometry is invalid.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::Point2D;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::{WinEditorController, WinEditorTool};
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(120, 80, RgbaColor::white()).unwrap());
    /// ctrl.set_tool(WinEditorTool::Rect);
    /// let id = ctrl.commit_drag(Point2D::new(10.0, 10.0), Point2D::new(60.0, 50.0), None).unwrap();
    /// assert_eq!(id, Some(1));
    /// ```
    pub fn commit_drag(
        &mut self,
        start: Point2D,
        end: Point2D,
        text: Option<String>,
    ) -> CoreResult<Option<u64>> {
        self.commit_stroke(&[start, end], text, None)
    }

    /// Undoes the most recent annotation edit.
    /// Drops the selection when that annotation is no longer in the session.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `bool` - `true` if state changed.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state update.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.undo());
    /// ```
    pub fn undo(&mut self) -> bool {
        let changed = self.session.undo();
        self.extra_ids
            .retain(|id| self.session.items().iter().any(|item| item.id == *id));
        self.selected_id = self
            .selected_id
            .filter(|id| self.session.items().iter().any(|item| item.id == *id))
            .or_else(|| self.extra_ids.pop());
        changed
    }

    /// Redoes the most recently undone annotation edit.
    /// Drops the selection when that annotation is no longer in the session.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `bool` - `true` if state changed.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible state update.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.redo());
    /// ```
    pub fn redo(&mut self) -> bool {
        let changed = self.session.redo();
        self.extra_ids
            .retain(|id| self.session.items().iter().any(|item| item.id == *id));
        self.selected_id = self
            .selected_id
            .filter(|id| self.session.items().iter().any(|item| item.id == *id))
            .or_else(|| self.extra_ids.pop());
        changed
    }

    /// Deletes all currently selected annotations (primary anchor + shift-selected extras) in one undo step.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `CoreResult<bool>` - `true` if at least one annotation was deleted.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if any selected ID no longer exists.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert!(!ctrl.delete_selected().unwrap());
    /// ```
    pub fn delete_selected(&mut self) -> CoreResult<bool> {
        let ids = selection::selected_ids(self);
        if ids.is_empty() {
            return Ok(false);
        }
        self.selected_id = None;
        self.extra_ids.clear();
        self.session.begin_gesture();
        let mut first_err = None;
        for id in ids {
            if let Err(err) = self.session.delete_item(id)
                && first_err.is_none()
            {
                first_err = Some(err);
            }
        }
        self.session.end_gesture();
        if let Some(err) = first_err {
            return Err(err);
        }
        Ok(true)
    }

    /// Reorders the currently selected annotation in Z-order.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `op` - Desired [`LayerOrderOp`].
    ///
    /// # Returns
    /// * `CoreResult<()>` - `Ok(())` on success or when nothing is selected.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::AnnotationNotFound`] if selected ID is stale.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::annotate::LayerOrderOp;
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let mut ctrl = WinEditorController::new(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// ctrl.reorder_selected(LayerOrderOp::BringToFront).unwrap();
    /// ```
    pub fn reorder_selected(&mut self, op: LayerOrderOp) -> CoreResult<()> {
        if let Some(id) = self.selected_id {
            self.session.reorder_item(id, op)?;
        }
        Ok(())
    }

    /// Renders and burns all annotations into a composited [`RgbaImage`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`RgbaImage`] - Composited output bitmap.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible rendering.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::editor::WinEditorController;
    ///
    /// let ctrl = WinEditorController::new(RgbaImage::filled(20, 20, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.render().width(), 20);
    /// ```
    #[must_use]
    pub fn render(&self) -> RgbaImage {
        self.session.render_composited()
    }
}

/// Rewrites font, size, color, and the glyph bitmap on a text or callout annotation.
///
/// # Arguments
/// * `kind` - Existing annotation.
/// * `font_family` - Font family to store.
/// * `font_size` - Font size in pixels.
/// * `color` - Text color.
/// * `raster_bitmap` - Fresh glyph bitmap for this annotation's own string.
///
/// # Returns
/// * `Option<AnnotationKind>` - Updated kind, or `None` when `kind` is not text or a callout.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let updated = restyle_text_kind(kind, None, 20.0, RgbaColor::black(), None);
/// ```
fn restyle_text_kind(
    kind: AnnotationKind,
    font_family: Option<String>,
    font_size: f32,
    color: RgbaColor,
    raster_bitmap: Option<RasterTextBitmap>,
) -> Option<AnnotationKind> {
    match kind {
        AnnotationKind::Text {
            x,
            y,
            text,
            background_color,
            padding,
            corner_radius,
            ..
        } => Some(AnnotationKind::Text {
            x,
            y,
            text,
            font_family,
            font_size,
            text_color: color,
            background_color,
            padding,
            corner_radius,
            raster_bitmap,
        }),
        AnnotationKind::Callout {
            x,
            y,
            text,
            background_color,
            padding,
            corner_radius,
            style,
            tail_tip,
            ..
        } => Some(AnnotationKind::Callout {
            x,
            y,
            text,
            font_family,
            font_size,
            text_color: color,
            background_color,
            padding,
            corner_radius,
            style,
            tail_tip,
            raster_bitmap,
        }),
        _ => None,
    }
}
