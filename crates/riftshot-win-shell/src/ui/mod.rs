//! Portable UI layout math and Win32 GDI/dialog helpers shared across the Windows overlay, editor, and stitcher.

pub mod border;
#[cfg(windows)]
pub mod gdi;
mod layouts;
#[cfg(windows)]
#[cfg(windows)]
mod text_raster;
mod viewport;

pub use border::{
    BORDER_PROXIMITY_PX, BorderGrip, anchored_origin, classify_border_hit, resize_scale,
};
pub use layouts::{EditorLayout, StitchPreviewZoom, StitcherLayout, fit_aspect_rect};
pub use viewport::{CanvasProjection, CanvasViewport};

use riftshot_core::image_buf::RgbaColor;

use crate::overlay::WinOverlayAction;
use crate::screen::WINDOWS_BASE_DPI;

/// Axis-aligned integer rectangle in pixel coordinates used for Win32 layout and hit testing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct UiRect {
    /// Left X coordinate in pixels.
    pub x: i32,
    /// Top Y coordinate in pixels.
    pub y: i32,
    /// Rectangle width in pixels (`>= 0`).
    pub width: i32,
    /// Rectangle height in pixels (`>= 0`).
    pub height: i32,
}

impl UiRect {
    /// Creates a new [`UiRect`] with non-negative dimensions.
    ///
    /// # Arguments
    /// * `x` - Left X coordinate.
    /// * `y` - Top Y coordinate.
    /// * `width` - Width in pixels (clamped to `>= 0`).
    /// * `height` - Height in pixels (clamped to `>= 0`).
    ///
    /// # Returns
    /// * [`UiRect`] - Constructed integer rectangle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let r = UiRect::new(10, 20, 100, 40);
    /// assert_eq!(r.right(), 110);
    /// assert_eq!(r.bottom(), 60);
    /// ```
    #[must_use]
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width: if width < 0 { 0 } else { width },
            height: if height < 0 { 0 } else { height },
        }
    }

    /// Returns the right edge (`x + width`) using saturating arithmetic.
    ///
    /// # Arguments
    /// * `&self` - Rectangle reference.
    ///
    /// # Returns
    /// * `i32` - Exclusive right X coordinate.
    ///
    /// # Errors / Exceptions
    /// * None. Uses saturating addition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// assert_eq!(UiRect::new(5, 0, 20, 10).right(), 25);
    /// ```
    #[must_use]
    pub const fn right(&self) -> i32 {
        self.x.saturating_add(self.width)
    }

    /// Returns the bottom edge (`y + height`) using saturating arithmetic.
    ///
    /// # Arguments
    /// * `&self` - Rectangle reference.
    ///
    /// # Returns
    /// * `i32` - Exclusive bottom Y coordinate.
    ///
    /// # Errors / Exceptions
    /// * None. Uses saturating addition.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// assert_eq!(UiRect::new(0, 8, 20, 12).bottom(), 20);
    /// ```
    #[must_use]
    pub const fn bottom(&self) -> i32 {
        self.y.saturating_add(self.height)
    }

    /// Tests whether `(px, py)` falls inside this rectangle (`[x, right) × [y, bottom)`).
    ///
    /// # Arguments
    /// * `&self` - Rectangle reference.
    /// * `px` - Test X coordinate.
    /// * `py` - Test Y coordinate.
    ///
    /// # Returns
    /// * `bool` - `true` when `(px, py)` lies inside the rectangle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible hit test.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let r = UiRect::new(10, 10, 50, 30);
    /// assert!(r.contains(10, 10));
    /// assert!(!r.contains(60, 10));
    /// ```
    #[must_use]
    pub const fn contains(&self, px: i32, py: i32) -> bool {
        px >= self.x && px < self.right() && py >= self.y && py < self.bottom()
    }

    /// Returns a rectangle expanded (negative) or inset (positive) by `(dx, dy)` on each side.
    ///
    /// # Arguments
    /// * `&self` - Source rectangle.
    /// * `dx` - Horizontal inset in pixels (negative expands).
    /// * `dy` - Vertical inset in pixels (negative expands).
    ///
    /// # Returns
    /// * [`UiRect`] - Adjusted rectangle with dimensions clamped to `>= 0`.
    ///
    /// # Errors / Exceptions
    /// * None. Uses saturating arithmetic.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::UiRect;
    ///
    /// let expanded = UiRect::new(10, 10, 20, 20).inset(-4, -4);
    /// assert_eq!(expanded, UiRect::new(6, 6, 28, 28));
    /// ```
    #[must_use]
    pub const fn inset(&self, dx: i32, dy: i32) -> Self {
        let nx = self.x.saturating_add(dx);
        let ny = self.y.saturating_add(dy);
        let nw = self.width.saturating_sub(dx.saturating_mul(2));
        let nh = self.height.saturating_sub(dy.saturating_mul(2));
        Self::new(nx, ny, nw, nh)
    }
}

/// Scales a 96-DPI pixel measurement to the monitor's effective DPI with rounding.
///
/// # Arguments
/// * `px_at_96` - Size in pixels at standard 100% (`96` DPI) scaling.
/// * `dpi` - Target monitor effective DPI (`0` falls back to `96`).
///
/// # Returns
/// * `i32` - Scaled pixel dimension preserving sign.
///
/// # Errors / Exceptions
/// * None. Uses `i64` intermediate arithmetic to avoid overflow.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::scale_for_dpi;
///
/// assert_eq!(scale_for_dpi(100, 96), 100);
/// assert_eq!(scale_for_dpi(100, 144), 150);
/// assert_eq!(scale_for_dpi(100, 192), 200);
/// ```
#[must_use]
pub const fn scale_for_dpi(px_at_96: i32, dpi: u32) -> i32 {
    let eff = if dpi == 0 { WINDOWS_BASE_DPI } else { dpi } as i64;
    let base = WINDOWS_BASE_DPI as i64;
    let scaled = (px_at_96 as i64) * eff;
    let rounded = if scaled >= 0 {
        (scaled + base / 2) / base
    } else {
        (scaled - base / 2) / base
    };
    rounded as i32
}

/// Returns the viewport scale Windows passes to annotation handle hit-testing.
///
/// Core keeps a `10` screen-pixel hit square at the supplied scale. Windows paints
/// selection handles in physical pixels and enlarges a hovered handle to
/// `scale_for_dpi(6, dpi)` half-size, so above 150% DPI the painted handle extends
/// past that square. This scale widens the square just enough to cover the hovered
/// handle, while leaving the 96-DPI radius unchanged.
///
/// # Arguments
/// * `zoom` - Canvas zoom (`zoom_millis / 1000`).
/// * `dpi` - Effective monitor DPI of the editor window.
///
/// # Returns
/// * `f32` - Scale for [`riftshot_core::annotate::AnnotationSession::hit_test_handle`].
///
/// # Errors / Exceptions
/// * None. Non-positive zoom is treated as `0.01`.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::{handle_hit_viewport_scale, scale_for_dpi};
///
/// assert!((handle_hit_viewport_scale(1.0, 96) - 1.0).abs() < f32::EPSILON);
/// let radius = 10.0 / handle_hit_viewport_scale(1.0, 192);
/// assert!(radius >= scale_for_dpi(6, 192) as f32);
/// ```
#[must_use]
pub fn handle_hit_viewport_scale(zoom: f32, dpi: u32) -> f32 {
    let zoom = zoom.max(0.01);
    let hovered_half = scale_for_dpi(6, dpi).max(2) as f32;
    let screen_radius = 10.0_f32.max(hovered_half + 1.0);
    10.0 * zoom / screen_radius
}

/// Converts an [`RgbaColor`] to a Win32 `COLORREF` (`0x00BBGGRR`).
///
/// # Arguments
/// * `color` - Source RGBA color.
///
/// # Returns
/// * `u32` - Win32 `COLORREF` value (`R | (G << 8) | (B << 16)`).
///
/// # Errors / Exceptions
/// * None. Infallible bit packing.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::RgbaColor;
/// use riftshot_win_shell::ui::rgb_to_colorref;
///
/// assert_eq!(rgb_to_colorref(RgbaColor::rgb(0x12, 0x34, 0x56)), 0x0056_3412);
/// ```
#[must_use]
pub const fn rgb_to_colorref(color: RgbaColor) -> u32 {
    (color.r as u32) | ((color.g as u32) << 8) | ((color.b as u32) << 16)
}

/// Converts a Win32 `COLORREF` (`0x00BBGGRR`) back into an opaque [`RgbaColor`].
///
/// # Arguments
/// * `colorref` - Win32 `COLORREF` integer.
///
/// # Returns
/// * [`RgbaColor`] - Opaque RGBA8 color (`a = 255`).
///
/// # Errors / Exceptions
/// * None. Infallible bit extraction.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::RgbaColor;
/// use riftshot_win_shell::ui::colorref_to_rgb;
///
/// assert_eq!(colorref_to_rgb(0x0056_3412), RgbaColor::rgb(0x12, 0x34, 0x56));
/// ```
#[must_use]
pub const fn colorref_to_rgb(colorref: u32) -> RgbaColor {
    RgbaColor::rgb(
        (colorref & 0xFF) as u8,
        ((colorref >> 8) & 0xFF) as u8,
        ((colorref >> 16) & 0xFF) as u8,
    )
}

/// Button kinds shown on the Windows floating selection overlay action toolbar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum OverlayToolbarButtonKind {
    /// Open cropped selection in the annotation editor.
    Edit,
    /// Copy cropped selection directly to the Windows clipboard.
    Copy,
    /// Append cropped selection directly into the multi-image stitcher queue and open the Stitcher.
    AddToStitch,
    /// Prompt to save cropped selection as PNG, JPEG, or WebP.
    Save,
    /// Keep the cropped selection in an always-on-top window.
    Pin,
    /// Cancel capture and dismiss overlay.
    Cancel,
}

impl OverlayToolbarButtonKind {
    /// Returns the ordered list of buttons rendered on the floating overlay action bar.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `&'static [Self]` - Ordered toolbar button kinds matching macOS (`Edit`, `Copy`, `Stitch+`, `Save`, `Pin`, `Cancel`).
    ///
    /// # Errors / Exceptions
    /// * None. Constant slice.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::OverlayToolbarButtonKind;
    ///
    /// assert_eq!(OverlayToolbarButtonKind::all().len(), 6);
    /// ```
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Edit,
            Self::Copy,
            Self::AddToStitch,
            Self::Save,
            Self::Pin,
            Self::Cancel,
        ]
    }

    /// Returns the default English text label for this button.
    ///
    /// # Arguments
    /// * `&self` - Button kind.
    ///
    /// # Returns
    /// * `&'static str` - Default English button caption.
    ///
    /// # Errors / Exceptions
    /// * None. Constant match.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::OverlayToolbarButtonKind;
    ///
    /// assert_eq!(OverlayToolbarButtonKind::AddToStitch.label(), "Stitch+");
    /// ```
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Edit => "Edit",
            Self::Copy => "Copy",
            Self::AddToStitch => "Stitch+",
            Self::Save => "Save",
            Self::Pin => "Pin",
            Self::Cancel => "Cancel",
        }
    }

    /// Returns the localized user-facing text label for this button in the active `i18n` locale.
    ///
    /// # Arguments
    /// * `self` - Button kind.
    ///
    /// # Returns
    /// * `&'static str` - Localized button caption.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to English automatically.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::state::switch_language;
    /// use riftshot_win_shell::ui::OverlayToolbarButtonKind;
    ///
    /// switch_language("en");
    /// assert_eq!(OverlayToolbarButtonKind::Edit.localized_label(), "Edit");
    /// ```
    #[must_use]
    pub fn localized_label(self) -> &'static str {
        let key = match self {
            Self::Edit => "overlay.edit",
            Self::Copy => "overlay.copy",
            Self::AddToStitch => "overlay.stitch_add",
            Self::Save => "overlay.save",
            Self::Pin => "overlay.pin",
            Self::Cancel => "overlay.cancel",
        };
        crate::state::wtr(key)
    }

    /// Maps this button to a [`WinOverlayAction`], or `None` for [`Self::Cancel`].
    ///
    /// # Arguments
    /// * `&self` - Button kind.
    ///
    /// # Returns
    /// * `Option<WinOverlayAction>` - Confirm action, or `None` if Cancel.
    ///
    /// # Errors / Exceptions
    /// * None. Constant match.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::overlay::WinOverlayAction;
    /// use riftshot_win_shell::ui::OverlayToolbarButtonKind;
    ///
    /// assert_eq!(OverlayToolbarButtonKind::Copy.action(), Some(WinOverlayAction::Copy));
    /// assert_eq!(OverlayToolbarButtonKind::Cancel.action(), None);
    /// ```
    #[must_use]
    pub const fn action(self) -> Option<WinOverlayAction> {
        match self {
            Self::Edit => Some(WinOverlayAction::Edit),
            Self::Copy => Some(WinOverlayAction::Copy),
            Self::AddToStitch => Some(WinOverlayAction::AddToStitch),
            Self::Save => Some(WinOverlayAction::Save),
            Self::Pin => Some(WinOverlayAction::Pin),
            Self::Cancel => None,
        }
    }

    /// Returns whether this button represents a destructive / cancel action.
    ///
    /// # Arguments
    /// * `&self` - Button kind.
    ///
    /// # Returns
    /// * `bool` - `true` for [`Self::Cancel`].
    ///
    /// # Errors / Exceptions
    /// * None. Constant predicate.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::OverlayToolbarButtonKind;
    ///
    /// assert!(OverlayToolbarButtonKind::Cancel.is_destructive());
    /// assert!(!OverlayToolbarButtonKind::Edit.is_destructive());
    /// ```
    #[must_use]
    pub const fn is_destructive(self) -> bool {
        matches!(self, Self::Cancel)
    }
}

/// Positioned button slot inside [`OverlayToolbarLayout`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OverlayToolbarButtonRect {
    /// Button action kind.
    pub kind: OverlayToolbarButtonKind,
    /// Bounding rectangle in overlay client pixel coordinates.
    pub rect: UiRect,
    /// Whether this button matches the overlay's default confirm action (highlighted in accent blue).
    pub is_primary: bool,
}

/// Complete geometry for the floating selection overlay action toolbar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OverlayToolbarLayout {
    /// Outer rounded toolbar card bounding box in overlay client pixel coordinates.
    pub bar_rect: UiRect,
    /// X coordinate of the vertical separator line preceding the Cancel button.
    pub divider_x: i32,
    /// Ordered clickable buttons inside the toolbar.
    pub buttons: Vec<OverlayToolbarButtonRect>,
}

impl OverlayToolbarLayout {
    /// Hit-tests which floating toolbar button (if any) lies under `(px, py)`.
    ///
    /// # Arguments
    /// * `&self` - Computed toolbar layout.
    /// * `px` - Cursor client X coordinate.
    /// * `py` - Cursor client Y coordinate.
    ///
    /// # Returns
    /// * `Option<OverlayToolbarButtonKind>` - Matched button kind, or `None`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible hit test.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::overlay::WinOverlayAction;
    /// use riftshot_win_shell::ui::{OverlayToolbarButtonKind, UiRect, compute_overlay_toolbar_layout};
    ///
    /// let layout = compute_overlay_toolbar_layout(
    ///     UiRect::new(100, 100, 400, 200),
    ///     UiRect::new(0, 0, 1920, 1080),
    ///     WinOverlayAction::Edit,
    ///     96,
    /// );
    /// let first = layout.buttons[0];
    /// assert_eq!(
    ///     layout.hit_test(first.rect.x + 4, first.rect.y + 4),
    ///     Some(OverlayToolbarButtonKind::Edit)
    /// );
    /// ```
    #[must_use]
    pub fn hit_test(&self, px: i32, py: i32) -> Option<OverlayToolbarButtonKind> {
        self.buttons
            .iter()
            .find(|b| b.rect.contains(px, py))
            .map(|b| b.kind)
    }

    /// Returns whether `(px, py)` hovers the toolbar card or its immediate 8px halo.
    ///
    /// Used to hide the magnifier loupe cleanly while the pointer interacts with toolbar buttons.
    ///
    /// # Arguments
    /// * `&self` - Computed toolbar layout.
    /// * `px` - Cursor client X coordinate.
    /// * `py` - Cursor client Y coordinate.
    /// * `dpi` - Effective monitor DPI.
    ///
    /// # Returns
    /// * `bool` - `true` when pointer is over or near the toolbar.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible check.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::overlay::WinOverlayAction;
    /// use riftshot_win_shell::ui::{UiRect, compute_overlay_toolbar_layout};
    ///
    /// let layout = compute_overlay_toolbar_layout(
    ///     UiRect::new(100, 100, 400, 200),
    ///     UiRect::new(0, 0, 1920, 1080),
    ///     WinOverlayAction::Edit,
    ///     96,
    /// );
    /// assert!(layout.contains_with_halo(layout.bar_rect.x, layout.bar_rect.y, 96));
    /// ```
    #[must_use]
    pub fn contains_with_halo(&self, px: i32, py: i32, dpi: u32) -> bool {
        let halo = scale_for_dpi(8, dpi);
        self.bar_rect.inset(-halo, -halo).contains(px, py)
    }
}

/// Estimates the 96-DPI pill width required to display `label` without truncation across Latin and CJK scripts.
///
/// # Arguments
/// * `label` - Button or segment caption text.
/// * `pad_96` - Horizontal left+right padding at 96 DPI.
/// * `min_w96` - Minimum width floor at 96 DPI.
///
/// # Returns
/// * `i32` - Recommended button width at 96 DPI.
///
/// # Errors / Exceptions
/// * None. Infallible character width estimation.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::estimate_pill_width_96;
///
/// assert!(estimate_pill_width_96("Arrow", 20, 48) >= 48);
/// assert!(estimate_pill_width_96("キャンバスの送信", 20, 48) > 100);
/// ```
#[must_use]
pub fn estimate_pill_width_96(label: &str, pad_96: i32, min_w96: i32) -> i32 {
    let mut text_px: i32 = 0;
    for ch in label.chars() {
        text_px += if ch.is_ascii() { 7 } else { 14 };
    }
    (text_px + pad_96).max(min_w96)
}

/// Computes the macOS-matching floating action toolbar layout below (or above) the active selection rectangle.
///
/// Right-aligns the toolbar with `selection_client`, flips above the selection if insufficient room
/// exists below, and clamps cleanly inside `clamp_bounds`.
///
/// # Arguments
/// * `selection_client` - Active selection rectangle in overlay client coordinates.
/// * `clamp_bounds` - Containing monitor (or virtual desktop) rectangle in overlay client coordinates.
/// * `default_action` - Primary confirm action highlighted in accent blue.
/// * `dpi` - Effective monitor DPI for scaling button metrics.
///
/// # Returns
/// * [`OverlayToolbarLayout`] - Positioned toolbar card, divider X, and per-button hit rects.
///
/// # Errors / Exceptions
/// * None. Infallible geometry calculation.
///
/// # Examples
/// ```
/// use riftshot_win_shell::overlay::WinOverlayAction;
/// use riftshot_win_shell::ui::{UiRect, compute_overlay_toolbar_layout};
///
/// let layout = compute_overlay_toolbar_layout(
///     UiRect::new(200, 900, 300, 150),
///     UiRect::new(0, 0, 1920, 1080),
///     WinOverlayAction::AddToStitch,
///     96,
/// );
/// // Near bottom edge -> flips above selection
/// assert!(layout.bar_rect.bottom() <= 900);
/// assert!(layout.buttons[2].is_primary);
/// ```
#[must_use]
pub fn compute_overlay_toolbar_layout(
    selection_client: UiRect,
    clamp_bounds: UiRect,
    default_action: WinOverlayAction,
    dpi: u32,
) -> OverlayToolbarLayout {
    let pad_x = scale_for_dpi(8, dpi);
    let pad_y = scale_for_dpi(6, dpi);
    let gap = scale_for_dpi(6, dpi);
    let divider_gap = scale_for_dpi(10, dpi);
    let btn_h = scale_for_dpi(28, dpi);
    let margin = scale_for_dpi(8, dpi);
    let offset_y = scale_for_dpi(10, dpi);

    let base_mins: [(OverlayToolbarButtonKind, i32); 6] = [
        (OverlayToolbarButtonKind::Edit, 62),
        (OverlayToolbarButtonKind::Copy, 62),
        (OverlayToolbarButtonKind::AddToStitch, 78),
        (OverlayToolbarButtonKind::Save, 62),
        (OverlayToolbarButtonKind::Pin, 62),
        (OverlayToolbarButtonKind::Cancel, 68),
    ];
    let widths_96: [(OverlayToolbarButtonKind, i32); 6] = base_mins.map(|(kind, min_w)| {
        (
            kind,
            estimate_pill_width_96(kind.localized_label(), 24, min_w),
        )
    });

    let mut content_w = pad_x * 2;
    for (idx, &(_, w96)) in widths_96.iter().enumerate() {
        content_w += scale_for_dpi(w96, dpi);
        if idx + 1 < widths_96.len() {
            if idx == widths_96.len() - 2 {
                content_w += divider_gap;
            } else {
                content_w += gap;
            }
        }
    }
    let bar_h = btn_h + pad_y * 2;

    let min_x = clamp_bounds.x + margin;
    let max_x = (clamp_bounds.right() - content_w - margin).max(min_x);
    let bx = (selection_client.right() - content_w).clamp(min_x, max_x);

    let below_y = selection_client.bottom() + offset_y;
    let by = if below_y + bar_h <= clamp_bounds.bottom() - margin {
        below_y
    } else {
        let above_y = selection_client.y - bar_h - offset_y;
        let min_y = clamp_bounds.y + margin;
        let max_y = (clamp_bounds.bottom() - bar_h - margin).max(min_y);
        above_y.clamp(min_y, max_y)
    };

    let bar_rect = UiRect::new(bx, by, content_w, bar_h);
    let mut buttons = Vec::with_capacity(widths_96.len());
    let mut cursor_x = bx + pad_x;
    let mut divider_x = bx + pad_x;
    for (idx, &(kind, w96)) in widths_96.iter().enumerate() {
        let bw = scale_for_dpi(w96, dpi);
        buttons.push(OverlayToolbarButtonRect {
            kind,
            rect: UiRect::new(cursor_x, by + pad_y, bw, btn_h),
            is_primary: kind.action() == Some(default_action),
        });
        cursor_x += bw;
        if idx == widths_96.len() - 2 {
            divider_x = cursor_x + divider_gap / 2;
            cursor_x += divider_gap;
        } else if idx + 1 < widths_96.len() {
            cursor_x += gap;
        }
    }

    OverlayToolbarLayout {
        bar_rect,
        divider_x,
        buttons,
    }
}

/// Computes the pixel dimension badge pill rectangle above (or inside top-left of) the selection.
///
/// # Arguments
/// * `selection_client` - Active selection rectangle in overlay client coordinates.
/// * `clamp_bounds` - Containing monitor/desktop bounds.
/// * `text_w` - Measured label width in pixels.
/// * `text_h` - Measured label height in pixels.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * [`UiRect`] - Pill rectangle in overlay client coordinates.
///
/// # Errors / Exceptions
/// * None. Infallible layout math.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::{UiRect, compute_dimension_badge_rect};
///
/// let pill = compute_dimension_badge_rect(
///     UiRect::new(100, 100, 300, 200),
///     UiRect::new(0, 0, 1920, 1080),
///     80,
///     16,
///     96,
/// );
/// assert!(pill.bottom() < 100);
/// ```
#[must_use]
pub fn compute_dimension_badge_rect(
    selection_client: UiRect,
    clamp_bounds: UiRect,
    text_w: i32,
    text_h: i32,
    dpi: u32,
) -> UiRect {
    let pad_x = scale_for_dpi(8, dpi);
    let pad_y = scale_for_dpi(4, dpi);
    let margin = scale_for_dpi(8, dpi);
    let pill_w = text_w + pad_x * 2;
    let pill_h = text_h + pad_y * 2;

    let min_x = clamp_bounds.x + margin;
    let max_x = (clamp_bounds.right() - pill_w - margin).max(min_x);
    let px = selection_client.x.clamp(min_x, max_x);

    let above_y = selection_client.y - pill_h - margin;
    let py = if above_y >= clamp_bounds.y + margin {
        above_y
    } else {
        (selection_client.y + margin).clamp(
            clamp_bounds.y + margin,
            (clamp_bounds.bottom() - pill_h - margin).max(clamp_bounds.y + margin),
        )
    };
    UiRect::new(px, py, pill_w, pill_h)
}

/// Computes the 9×9 magnifier loupe + color readout card rectangle near the cursor without clipping offscreen.
///
/// # Arguments
/// * `cursor_x` - Cursor X in overlay client coordinates.
/// * `cursor_y` - Cursor Y in overlay client coordinates.
/// * `clamp_bounds` - Containing monitor/desktop bounds.
/// * `dpi` - Effective monitor DPI.
///
/// # Returns
/// * `(UiRect, i32)` - Tuple of `(card_rect, grid_height)` in overlay client pixels.
///
/// # Errors / Exceptions
/// * None. Infallible layout math.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::{UiRect, compute_magnifier_loupe_rect};
///
/// let (card, grid_h) = compute_magnifier_loupe_rect(1900, 1060, UiRect::new(0, 0, 1920, 1080), 96);
/// assert!(card.right() <= 1920);
/// assert!(card.bottom() <= 1080);
/// assert!(grid_h > 0);
/// ```
#[must_use]
pub fn compute_magnifier_loupe_rect(
    cursor_x: i32,
    cursor_y: i32,
    clamp_bounds: UiRect,
    dpi: u32,
) -> (UiRect, i32) {
    let cell = scale_for_dpi(14, dpi).max(8);
    let loupe_w = cell * 9;
    let grid_h = scale_for_dpi(12, dpi).max(8) * 9;
    let info_h = scale_for_dpi(46, dpi);
    let total_h = grid_h + info_h;
    let offset = scale_for_dpi(22, dpi);
    let margin = scale_for_dpi(8, dpi);

    let mut lx = cursor_x + offset;
    let mut ly = cursor_y + offset;
    if lx + loupe_w > clamp_bounds.right() - margin {
        lx = cursor_x - loupe_w - offset;
    }
    if ly + total_h > clamp_bounds.bottom() - margin {
        ly = cursor_y - total_h - offset;
    }

    let min_x = clamp_bounds.x + margin;
    let max_x = (clamp_bounds.right() - loupe_w - margin).max(min_x);
    let min_y = clamp_bounds.y + margin;
    let max_y = (clamp_bounds.bottom() - total_h - margin).max(min_y);
    lx = lx.clamp(min_x, max_x);
    ly = ly.clamp(min_y, max_y);

    (UiRect::new(lx, ly, loupe_w, total_h), grid_h)
}

#[cfg(test)]
mod tests {
    use super::{handle_hit_viewport_scale, scale_for_dpi};

    #[test]
    fn handle_hit_scale_covers_dpi_scaled_hovered_handle() {
        assert!((handle_hit_viewport_scale(1.0, 96) - 1.0).abs() < f32::EPSILON);
        let radius_192 = 10.0 / handle_hit_viewport_scale(1.0, 192);
        assert!(
            radius_192 >= scale_for_dpi(6, 192) as f32,
            "192 DPI hovered handle half-size is {}, hit radius stayed {radius_192}",
            scale_for_dpi(6, 192)
        );
        let radius_288 = 10.0 / handle_hit_viewport_scale(1.0, 288);
        assert!(radius_288 >= scale_for_dpi(6, 288) as f32);
        let zoomed = 10.0 / handle_hit_viewport_scale(2.0, 192) * 2.0;
        assert!((zoomed - radius_192).abs() < 1e-4);
    }
}
