//! Portable UI layout math and Win32 GDI/dialog helpers shared across the Windows overlay, editor, and stitcher.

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
    /// * `&'static [Self]` - Ordered toolbar button kinds matching macOS (`Edit`, `Copy`, `Stitch+`, `Save`, `Cancel`).
    ///
    /// # Errors / Exceptions
    /// * None. Constant slice.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::OverlayToolbarButtonKind;
    ///
    /// assert_eq!(OverlayToolbarButtonKind::all().len(), 5);
    /// ```
    #[must_use]
    pub const fn all() -> &'static [Self] {
        &[
            Self::Edit,
            Self::Copy,
            Self::AddToStitch,
            Self::Save,
            Self::Cancel,
        ]
    }

    /// Returns the user-facing text label for this button.
    ///
    /// # Arguments
    /// * `&self` - Button kind.
    ///
    /// # Returns
    /// * `&'static str` - Button caption.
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
            Self::Cancel => "Cancel",
        }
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

    let widths_96: [(OverlayToolbarButtonKind, i32); 5] = [
        (OverlayToolbarButtonKind::Edit, 62),
        (OverlayToolbarButtonKind::Copy, 62),
        (OverlayToolbarButtonKind::AddToStitch, 78),
        (OverlayToolbarButtonKind::Save, 62),
        (OverlayToolbarButtonKind::Cancel, 68),
    ];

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

/// Scrollable & centered viewport projection between editor canvas pixels and image pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CanvasViewport {
    /// Image top-left X coordinate inside the canvas client area.
    pub origin_x: i32,
    /// Image top-left Y coordinate inside the canvas client area.
    pub origin_y: i32,
    /// Clamped horizontal scroll position in pixels.
    pub scroll_x: i32,
    /// Clamped vertical scroll position in pixels.
    pub scroll_y: i32,
    /// Maximum horizontal scroll position (`0` when image fits horizontally).
    pub max_scroll_x: i32,
    /// Maximum vertical scroll position (`0` when image fits vertically).
    pub max_scroll_y: i32,
    /// Total scrollable content width (`img_w + 2 * pad`).
    pub content_w: i32,
    /// Total scrollable content height (`img_h + 2 * pad`).
    pub content_h: i32,
}

impl CanvasViewport {
    /// Computes viewport origin and scroll bounds for an image displayed inside a canvas client area.
    ///
    /// Centers the image automatically along any axis that fits within the viewport; otherwise anchors
    /// it with `pad` margin and exposes scroll range `0..=max_scroll`.
    ///
    /// # Arguments
    /// * `client_w` - Canvas client width in pixels.
    /// * `client_h` - Canvas client height in pixels.
    /// * `img_w` - Image width in pixels.
    /// * `img_h` - Image height in pixels.
    /// * `scroll_x` - Requested horizontal scroll offset.
    /// * `scroll_y` - Requested vertical scroll offset.
    /// * `pad` - Visual margin around the image in pixels.
    ///
    /// # Returns
    /// * [`CanvasViewport`] - Clamped scroll positions and image origin.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible projection math.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// // Small image centers inside 800x600 viewport
    /// let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 16);
    /// assert_eq!((vp.origin_x, vp.origin_y), (200, 200));
    /// assert_eq!((vp.max_scroll_x, vp.max_scroll_y), (0, 0));
    ///
    /// // Large image scrolls cleanly
    /// let vp2 = CanvasViewport::compute(500, 400, 1000, 800, 120, 50, 16);
    /// assert_eq!(vp2.origin_x, 16 - 120);
    /// assert_eq!(vp2.max_scroll_x, 1032 - 500);
    /// ```
    #[must_use]
    pub fn compute(
        client_w: i32,
        client_h: i32,
        img_w: i32,
        img_h: i32,
        scroll_x: i32,
        scroll_y: i32,
        pad: i32,
    ) -> Self {
        let cw = client_w.max(1);
        let ch = client_h.max(1);
        let iw = img_w.max(1);
        let ih = img_h.max(1);
        let p = pad.max(0);

        let content_w = iw.saturating_add(p.saturating_mul(2));
        let content_h = ih.saturating_add(p.saturating_mul(2));
        let max_scroll_x = (content_w - cw).max(0);
        let max_scroll_y = (content_h - ch).max(0);
        let clamped_sx = scroll_x.clamp(0, max_scroll_x);
        let clamped_sy = scroll_y.clamp(0, max_scroll_y);

        let origin_x = if max_scroll_x == 0 {
            (cw - iw) / 2
        } else {
            p - clamped_sx
        };
        let origin_y = if max_scroll_y == 0 {
            (ch - ih) / 2
        } else {
            p - clamped_sy
        };

        Self {
            origin_x,
            origin_y,
            scroll_x: clamped_sx,
            scroll_y: clamped_sy,
            max_scroll_x,
            max_scroll_y,
            content_w,
            content_h,
        }
    }

    /// Converts canvas client pixel coordinates to image pixel coordinates.
    ///
    /// # Arguments
    /// * `&self` - Active viewport.
    /// * `sx` - Canvas client X coordinate.
    /// * `sy` - Canvas client Y coordinate.
    ///
    /// # Returns
    /// * `(f32, f32)` - Image-space `(x, y)` coordinates.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible translation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 16);
    /// assert_eq!(vp.screen_to_image(250, 230), (50.0, 30.0));
    /// ```
    #[must_use]
    pub fn screen_to_image(&self, sx: i32, sy: i32) -> (f32, f32) {
        ((sx - self.origin_x) as f32, (sy - self.origin_y) as f32)
    }

    /// Converts image pixel coordinates back into canvas client coordinates.
    ///
    /// # Arguments
    /// * `&self` - Active viewport.
    /// * `ix` - Image X coordinate.
    /// * `iy` - Image Y coordinate.
    ///
    /// # Returns
    /// * `(i32, i32)` - Canvas client `(x, y)` pixels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible translation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::CanvasViewport;
    ///
    /// let vp = CanvasViewport::compute(800, 600, 400, 200, 0, 0, 16);
    /// assert_eq!(vp.image_to_screen(50.0, 30.0), (250, 230));
    /// ```
    #[must_use]
    pub fn image_to_screen(&self, ix: f32, iy: f32) -> (i32, i32) {
        (
            ix.round() as i32 + self.origin_x,
            iy.round() as i32 + self.origin_y,
        )
    }
}

/// Computes an aspect-ratio-preserving centered destination rectangle fitting `(img_w, img_h)` inside `container`.
///
/// Images smaller than the padded container are rendered at 1:1 native scale without upscaling;
/// larger images are scaled down proportionally.
///
/// # Arguments
/// * `container` - Available preview area rectangle.
/// * `img_w` - Source image width in pixels.
/// * `img_h` - Source image height in pixels.
/// * `pad` - Inner margin around the preview image in pixels.
///
/// # Returns
/// * [`UiRect`] - Centered destination rectangle inside `container`.
///
/// # Errors / Exceptions
/// * None. Returns an empty rectangle if inputs are zero.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::{UiRect, fit_aspect_rect};
///
/// let dst = fit_aspect_rect(UiRect::new(0, 0, 420, 220), 800, 400, 10);
/// assert_eq!(dst, UiRect::new(10, 10, 400, 200));
/// ```
#[must_use]
pub fn fit_aspect_rect(container: UiRect, img_w: u32, img_h: u32, pad: i32) -> UiRect {
    if img_w == 0 || img_h == 0 || container.width <= 0 || container.height <= 0 {
        return UiRect::new(container.x, container.y, 0, 0);
    }
    let inner = container.inset(pad.max(0), pad.max(0));
    if inner.width <= 0 || inner.height <= 0 {
        return UiRect::new(container.x, container.y, 0, 0);
    }
    let scale_x = f64::from(inner.width) / f64::from(img_w);
    let scale_y = f64::from(inner.height) / f64::from(img_h);
    let scale = scale_x.min(scale_y).min(1.0);
    let dst_w = (f64::from(img_w) * scale).round().max(1.0) as i32;
    let dst_h = (f64::from(img_h) * scale).round().max(1.0) as i32;
    let dx = inner.x + (inner.width - dst_w) / 2;
    let dy = inner.y + (inner.height - dst_h) / 2;
    UiRect::new(dx, dy, dst_w, dst_h)
}

/// Top-level vertical band layout for the Windows `FastStone`-style annotation editor window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct EditorLayout {
    /// Top tool & style bar area.
    pub top_bar: UiRect,
    /// Center scrollable image canvas area.
    pub canvas: UiRect,
    /// Bottom history, status, and export action bar area.
    pub bottom_bar: UiRect,
}

impl EditorLayout {
    /// Computes the responsive three-band layout for an editor client area of size `(width, height)`.
    ///
    /// Automatically uses a taller two-row top toolbar if the window is narrow so every button stays
    /// visible and clickable.
    ///
    /// # Arguments
    /// * `width` - Editor window client width in pixels.
    /// * `height` - Editor window client height in pixels.
    /// * `dpi` - Effective window DPI.
    ///
    /// # Returns
    /// * [`EditorLayout`] - Top toolbar, center canvas, and bottom action bar bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible layout calculation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::EditorLayout;
    ///
    /// let layout = EditorLayout::compute(1080, 720, 96);
    /// assert_eq!(layout.top_bar.y, 0);
    /// assert_eq!(layout.canvas.y, layout.top_bar.bottom());
    /// assert_eq!(layout.bottom_bar.bottom(), 720);
    /// ```
    #[must_use]
    pub fn compute(width: i32, height: i32, dpi: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let single_row_threshold = scale_for_dpi(960, dpi);
        let top_h = if w >= single_row_threshold {
            scale_for_dpi(42, dpi)
        } else {
            scale_for_dpi(76, dpi)
        };
        let bottom_h = scale_for_dpi(44, dpi);
        let canvas_h = (h - top_h - bottom_h).max(1);

        Self {
            top_bar: UiRect::new(0, 0, w, top_h),
            canvas: UiRect::new(0, top_h, w, canvas_h),
            bottom_bar: UiRect::new(0, top_h + canvas_h, w, (h - top_h - canvas_h).max(0)),
        }
    }
}

/// Two-column responsive layout for the Windows multi-image stitcher window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct StitcherLayout {
    /// Left queue and parameters sidebar.
    pub sidebar: UiRect,
    /// Top summary / OOM safety banner on the right pane.
    pub summary: UiRect,
    /// Live stitched image preview canvas on the right pane.
    pub preview: UiRect,
    /// Bottom export action bar on the right pane.
    pub export_bar: UiRect,
}

impl StitcherLayout {
    /// Computes the two-column stitcher window layout for client dimensions `(width, height)`.
    ///
    /// # Arguments
    /// * `width` - Stitcher window client width in pixels.
    /// * `height` - Stitcher window client height in pixels.
    /// * `dpi` - Effective window DPI.
    ///
    /// # Returns
    /// * [`StitcherLayout`] - Left sidebar and right summary/preview/export bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible layout math.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::ui::StitcherLayout;
    ///
    /// let layout = StitcherLayout::compute(980, 640, 96);
    /// assert!(layout.preview.width > 500);
    /// assert_eq!(layout.sidebar.x, 0);
    /// ```
    #[must_use]
    pub fn compute(width: i32, height: i32, dpi: u32) -> Self {
        let w = width.max(1);
        let h = height.max(1);
        let pad = scale_for_dpi(10, dpi);
        let sidebar_w = scale_for_dpi(304, dpi).min((w / 2).max(scale_for_dpi(240, dpi)));
        let summary_h = scale_for_dpi(36, dpi);
        let export_h = scale_for_dpi(38, dpi);

        let right_x = sidebar_w + pad;
        let right_w = (w - right_x - pad).max(1);
        let summary_y = pad;
        let export_y = (h - pad - export_h).max(summary_y + summary_h + pad);
        let preview_y = summary_y + summary_h + scale_for_dpi(6, dpi);
        let preview_h = (export_y - preview_y - scale_for_dpi(8, dpi)).max(1);

        Self {
            sidebar: UiRect::new(0, 0, sidebar_w, h),
            summary: UiRect::new(right_x, summary_y, right_w, summary_h),
            preview: UiRect::new(right_x, preview_y, right_w, preview_h),
            export_bar: UiRect::new(right_x, export_y, right_w, export_h),
        }
    }
}

/// Native Win32 GDI drawing primitives, color chooser, modal text prompt, and system-font text rasterizer.
#[cfg(windows)]
pub mod gdi {
    use std::cell::RefCell;
    use std::ffi::c_void;
    use std::mem::size_of;
    use std::ptr;

    use riftshot_core::annotate::RasterTextBitmap;
    use riftshot_core::image_buf::RgbaColor;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        ANTIALIASED_QUALITY, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY,
        CLIP_DEFAULT_PRECIS, CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen,
        CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DT_CALCRECT, DT_CENTER,
        DT_LEFT, DT_NOPREFIX, DT_SINGLELINE, DT_VCENTER, DT_WORDBREAK, DeleteDC, DeleteObject,
        DrawTextW, FF_MODERN, FF_SWISS, FW_BOLD, FW_NORMAL, FW_SEMIBOLD, FillRect, GetDC,
        GetMonitorInfoW, GetStockObject, HDC, HFONT, MONITOR_DEFAULTTONEAREST, MONITORINFO,
        MonitorFromPoint, NULL_BRUSH, OUT_DEFAULT_PRECIS, PS_SOLID, ReleaseDC, RoundRect,
        SelectObject, SetBkMode, SetTextColor, TRANSPARENT,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Controls::Dialogs::{
        CC_FULLOPEN, CC_RGBINIT, CHOOSECOLORW, ChooseColorW,
    };
    use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        EnableWindow, GetKeyState, SetFocus, VK_ESCAPE, VK_RETURN, VK_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        BN_CLICKED, BS_DEFPUSHBUTTON, BS_PUSHBUTTON, CallWindowProcW, CreateWindowExW,
        DefWindowProcW, DestroyWindow, DispatchMessageW, ES_AUTOVSCROLL, ES_MULTILINE,
        ES_WANTRETURN, GWLP_WNDPROC, GetClientRect, GetCursorPos, GetMessageW,
        GetWindowTextLengthW, GetWindowTextW, IDC_ARROW, LoadCursorW, MB_ICONERROR,
        MB_ICONINFORMATION, MB_OK, MSG, MessageBoxW, PostMessageW, RegisterClassW, SW_SHOW,
        SWP_NOZORDER, SendMessageW, SetForegroundWindow, SetWindowLongPtrW, SetWindowPos,
        ShowWindow, TranslateMessage, WM_CLOSE, WM_COMMAND, WM_DESTROY, WM_KEYDOWN, WM_NULL,
        WM_SETFONT, WNDCLASSW, WNDPROC, WS_BORDER, WS_CAPTION, WS_CHILD, WS_EX_CLIENTEDGE,
        WS_EX_DLGMODALFRAME, WS_POPUP, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
    };

    use super::{UiRect, colorref_to_rgb, rgb_to_colorref, scale_for_dpi};
    use crate::screen::{WINDOWS_BASE_DPI, to_wide_null};

    /// Preset 16 custom colors displayed in Win32 `ChooseColorW` dialogs (in `0x00BBGGRR` order).
    const DEFAULT_CUSTOM_COLORS: [u32; 16] = [
        rgb_to_colorref(RgbaColor::rgb(235, 55, 50)),   // Red
        rgb_to_colorref(RgbaColor::rgb(249, 115, 22)),  // Orange
        rgb_to_colorref(RgbaColor::rgb(250, 204, 21)),  // Yellow
        rgb_to_colorref(RgbaColor::rgb(34, 197, 94)),   // Green
        rgb_to_colorref(RgbaColor::rgb(6, 182, 212)),   // Cyan
        rgb_to_colorref(RgbaColor::rgb(37, 99, 235)),   // Blue
        rgb_to_colorref(RgbaColor::rgb(147, 51, 234)),  // Purple
        rgb_to_colorref(RgbaColor::rgb(236, 72, 153)),  // Pink
        rgb_to_colorref(RgbaColor::rgb(255, 255, 255)), // White
        rgb_to_colorref(RgbaColor::rgb(226, 232, 240)), // Slate 200
        rgb_to_colorref(RgbaColor::rgb(148, 163, 184)), // Slate 400
        rgb_to_colorref(RgbaColor::rgb(71, 85, 105)),   // Slate 600
        rgb_to_colorref(RgbaColor::rgb(32, 34, 37)),    // Dark Gray
        rgb_to_colorref(RgbaColor::rgb(15, 23, 42)),    // Slate 900
        rgb_to_colorref(RgbaColor::rgb(0, 0, 0)),       // Black
        rgb_to_colorref(RgbaColor::rgb(255, 252, 230)), // Warm Note
    ];

    thread_local! {
        static CUSTOM_COLORS: RefCell<[u32; 16]> = const { RefCell::new(DEFAULT_CUSTOM_COLORS) };
    }

    /// Queries the effective DPI for `hwnd`, safely falling back to `96` if unavailable.
    ///
    /// # Arguments
    /// * `hwnd` - Live Win32 window handle (may be null).
    ///
    /// # Returns
    /// * `u32` - Effective DPI (`>= 96` in normal configurations).
    ///
    /// # Safety
    /// * `hwnd` must be null or a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to [`WINDOWS_BASE_DPI`].
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a live window handle.
    /// let dpi = unsafe { get_window_dpi(hwnd) };
    /// ```
    pub unsafe fn get_window_dpi(hwnd: HWND) -> u32 {
        if hwnd.is_null() {
            return WINDOWS_BASE_DPI;
        }
        // SAFETY: Caller guarantees `hwnd` is a valid live window handle.
        let dpi = unsafe { GetDpiForWindow(hwnd) };
        if dpi == 0 { WINDOWS_BASE_DPI } else { dpi }
    }

    /// Creates a crisp `ClearType` Win32 `HFONT` (`Segoe UI` or `Consolas`) sized in pixels.
    ///
    /// Caller owns the returned `HFONT` and must destroy it with `DeleteObject` when done.
    ///
    /// # Arguments
    /// * `height_px` - Positive character pixel height (negated for `CreateFontW`).
    /// * `bold` - `true` for semibold/bold weight, `false` for regular weight.
    /// * `monospace` - `true` for `Consolas`, `false` for `Segoe UI`.
    ///
    /// # Returns
    /// * `HFONT` - Allocated Win32 font handle (may be null if GDI fails).
    ///
    /// # Errors / Exceptions
    /// * None. Returns null handle on GDI exhaustion.
    ///
    /// # Examples
    /// ```ignore
    /// let font = create_ui_font(15, false, false);
    /// ```
    #[must_use]
    pub fn create_ui_font(height_px: i32, bold: bool, monospace: bool) -> HFONT {
        let face = to_wide_null(if monospace { "Consolas" } else { "Segoe UI" });
        let weight = if bold { FW_SEMIBOLD } else { FW_NORMAL } as i32;
        let pitch_and_family =
            (DEFAULT_PITCH | if monospace { FF_MODERN } else { FF_SWISS }) as u32;
        // SAFETY: `face` is NUL-terminated UTF-16 and all font parameters are valid GDI constants.
        unsafe {
            CreateFontW(
                -height_px.max(8),
                0,
                0,
                0,
                weight,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                CLEARTYPE_QUALITY as u32,
                pitch_and_family,
                face.as_ptr(),
            )
        }
    }

    /// Applies `font` to a Win32 child control via `WM_SETFONT`.
    ///
    /// # Arguments
    /// * `hwnd` - Child control window handle.
    /// * `font` - Live `HFONT` owned by the parent window.
    ///
    /// # Returns
    /// * `()` - Sends `WM_SETFONT` synchronously.
    ///
    /// # Safety
    /// * `hwnd` must be a valid live Win32 control handle and `font` must outlive the control.
    ///
    /// # Errors / Exceptions
    /// * None. No-op when either handle is null.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: Both `btn` and `font` are live handles on the UI thread.
    /// unsafe { apply_control_font(btn, font) };
    /// ```
    pub unsafe fn apply_control_font(hwnd: HWND, font: HFONT) {
        if !hwnd.is_null() && !font.is_null() {
            // SAFETY: Caller guarantees `hwnd` and `font` are valid live handles.
            unsafe { SendMessageW(hwnd, WM_SETFONT, font as usize, 1) };
        }
    }

    /// Converts a [`UiRect`] into a Win32 [`RECT`].
    ///
    /// # Arguments
    /// * `r` - Source integer rectangle.
    ///
    /// # Returns
    /// * `RECT` - Equivalent Win32 rectangle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible conversion.
    ///
    /// # Examples
    /// ```ignore
    /// let rc = to_win_rect(UiRect::new(0, 0, 100, 50));
    /// ```
    #[must_use]
    pub const fn to_win_rect(r: UiRect) -> RECT {
        RECT {
            left: r.x,
            top: r.y,
            right: r.right(),
            bottom: r.bottom(),
        }
    }

    /// Fills `rect` on `hdc` with a solid color and releases the temporary GDI brush deterministically.
    ///
    /// # Arguments
    /// * `hdc` - Active target GDI device context.
    /// * `rect` - Destination rectangle.
    /// * `color` - Solid fill color.
    ///
    /// # Returns
    /// * `()` - Draws onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI device context.
    ///
    /// # Errors / Exceptions
    /// * None. No-op if brush creation fails.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is an active paint DC.
    /// unsafe { fill_solid_rect(hdc, UiRect::new(0, 0, 20, 20), RgbaColor::white()) };
    /// ```
    pub unsafe fn fill_solid_rect(hdc: HDC, rect: UiRect, color: RgbaColor) {
        // SAFETY: `CreateSolidBrush` has no preconditions; paired with `DeleteObject`.
        let brush = unsafe { CreateSolidBrush(rgb_to_colorref(color)) };
        if brush.is_null() {
            return;
        }
        let rc = to_win_rect(rect);
        // SAFETY: `hdc` is valid per caller contract and `brush` is non-null.
        unsafe {
            FillRect(hdc, &rc, brush);
            DeleteObject(brush);
        }
    }

    /// Draws a filled rounded rectangle with a crisp border onto `hdc`.
    ///
    /// # Arguments
    /// * `hdc` - Active GDI device context.
    /// * `rect` - Panel bounding rectangle.
    /// * `radius` - Corner rounding radius in pixels.
    /// * `fill` - Interior fill color.
    /// * `border` - 1px border stroke color.
    ///
    /// # Returns
    /// * `()` - Draws onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI device context.
    ///
    /// # Errors / Exceptions
    /// * None. Cleans up temporary pen and brush before returning.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is an active offscreen DC.
    /// unsafe { draw_rounded_panel(hdc, rect, 8, fill, border) };
    /// ```
    pub unsafe fn draw_rounded_panel(
        hdc: HDC,
        rect: UiRect,
        radius: i32,
        fill: RgbaColor,
        border: RgbaColor,
    ) {
        // SAFETY: Valid GDI pen and brush creation, restored and deleted before return.
        unsafe {
            let pen = CreatePen(PS_SOLID, 1, rgb_to_colorref(border));
            let brush = CreateSolidBrush(rgb_to_colorref(fill));
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, brush);
            let diam = radius.max(0) * 2;
            RoundRect(hdc, rect.x, rect.y, rect.right(), rect.bottom(), diam, diam);
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_brush);
            if !pen.is_null() {
                DeleteObject(pen);
            }
            if !brush.is_null() {
                DeleteObject(brush);
            }
        }
    }

    /// Draws a hollow stroked rectangle outline with thickness `stroke_px` onto `hdc`.
    ///
    /// # Arguments
    /// * `hdc` - Active GDI device context.
    /// * `rect` - Outline bounds.
    /// * `stroke_px` - Border thickness in pixels (`>= 1`).
    /// * `color` - Border color.
    ///
    /// # Returns
    /// * `()` - Draws onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI device context.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is an active offscreen DC.
    /// unsafe { draw_stroked_rect(hdc, sel_rect, 2, RgbaColor::rgb(41, 184, 255)) };
    /// ```
    pub unsafe fn draw_stroked_rect(hdc: HDC, rect: UiRect, stroke_px: i32, color: RgbaColor) {
        // SAFETY: Valid GDI pen and stock `NULL_BRUSH`, restored and deleted cleanly.
        unsafe {
            let pen = CreatePen(PS_SOLID, stroke_px.max(1), rgb_to_colorref(color));
            let old_pen = SelectObject(hdc, pen);
            let old_brush = SelectObject(hdc, GetStockObject(NULL_BRUSH));
            windows_sys::Win32::Graphics::Gdi::Rectangle(
                hdc,
                rect.x,
                rect.y,
                rect.right(),
                rect.bottom(),
            );
            SelectObject(hdc, old_pen);
            SelectObject(hdc, old_brush);
            if !pen.is_null() {
                DeleteObject(pen);
            }
        }
    }

    /// Draws single-line centered text inside `rect` with transparent background mode.
    ///
    /// # Arguments
    /// * `hdc` - Active GDI device context.
    /// * `rect` - Target text box.
    /// * `text` - UTF-8 label string.
    /// * `font` - Optional `HFONT` (if null, keeps currently selected font).
    /// * `color` - Foreground text color.
    ///
    /// # Returns
    /// * `()` - Renders text onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI DC; `font` must be null or a valid live `HFONT`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` and `font` are live GDI handles.
    /// unsafe { draw_centered_label(hdc, btn_rect, "Edit", font, RgbaColor::white()) };
    /// ```
    pub unsafe fn draw_centered_label(
        hdc: HDC,
        rect: UiRect,
        text: &str,
        font: HFONT,
        color: RgbaColor,
    ) {
        let wide = to_wide_null(text);
        let mut rc = to_win_rect(rect);
        // SAFETY: Caller guarantees valid `hdc` and `font`; `wide` has length `>= 1`.
        unsafe {
            let old_font = if !font.is_null() {
                SelectObject(hdc, font)
            } else {
                ptr::null_mut()
            };
            SetBkMode(hdc, TRANSPARENT as i32);
            SetTextColor(hdc, rgb_to_colorref(color));
            DrawTextW(
                hdc,
                wide.as_ptr(),
                (wide.len().saturating_sub(1)) as i32,
                &mut rc,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX,
            );
            if !old_font.is_null() {
                SelectObject(hdc, old_font);
            }
        }
    }

    /// Renders a modern rounded owner-drawn Win32 toolbar or action button.
    ///
    /// # Arguments
    /// * `hdc` - Device context from `DRAWITEMSTRUCT::hDC` or overlay paint DC.
    /// * `rect` - Button bounding box.
    /// * `text` - Button label text.
    /// * `font` - UI font handle.
    /// * `active` - `true` when toggled/primary (vibrant accent blue fill).
    /// * `pressed` - `true` while mouse button is held down.
    /// * `hovered` - `true` when pointer hovers over the button.
    /// * `destructive` - `true` for cancel/delete accent styling on hover/press.
    /// * `parent_bg` - Background color behind the rounded corners.
    ///
    /// # Returns
    /// * `()` - Paints the complete button surface and label.
    ///
    /// # Safety
    /// * `hdc` and `font` must be valid live GDI handles.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` and `font` are live paint handles.
    /// unsafe { draw_modern_button(hdc, rect, "Arrow", font, true, false, false, false, bg) };
    /// ```
    #[allow(clippy::too_many_arguments)]
    pub unsafe fn draw_modern_button(
        hdc: HDC,
        rect: UiRect,
        text: &str,
        font: HFONT,
        active: bool,
        pressed: bool,
        hovered: bool,
        destructive: bool,
        parent_bg: RgbaColor,
    ) {
        // SAFETY: Caller guarantees live `hdc` and `font`.
        unsafe {
            fill_solid_rect(hdc, rect, parent_bg);
        }
        let (fill, border, text_color) = if active {
            if pressed {
                (
                    RgbaColor::rgb(13, 82, 200),
                    RgbaColor::rgb(10, 68, 170),
                    RgbaColor::white(),
                )
            } else if hovered {
                (
                    RgbaColor::rgb(29, 108, 240),
                    RgbaColor::rgb(20, 92, 215),
                    RgbaColor::white(),
                )
            } else {
                (
                    RgbaColor::rgb(22, 119, 255),
                    RgbaColor::rgb(18, 102, 224),
                    RgbaColor::white(),
                )
            }
        } else if destructive && (hovered || pressed) {
            if pressed {
                (
                    RgbaColor::rgb(254, 202, 202),
                    RgbaColor::rgb(239, 68, 68),
                    RgbaColor::rgb(185, 28, 28),
                )
            } else {
                (
                    RgbaColor::rgb(254, 226, 226),
                    RgbaColor::rgb(248, 113, 113),
                    RgbaColor::rgb(220, 38, 38),
                )
            }
        } else if pressed {
            (
                RgbaColor::rgb(214, 224, 238),
                RgbaColor::rgb(148, 163, 184),
                RgbaColor::rgb(15, 23, 42),
            )
        } else if hovered {
            (
                RgbaColor::rgb(232, 240, 250),
                RgbaColor::rgb(168, 184, 204),
                RgbaColor::rgb(15, 23, 42),
            )
        } else {
            (
                RgbaColor::rgb(255, 255, 255),
                RgbaColor::rgb(203, 213, 225),
                RgbaColor::rgb(30, 41, 59),
            )
        };

        let inner = rect.inset(1, 1);
        // SAFETY: Caller guarantees live `hdc` and `font`.
        unsafe {
            draw_rounded_panel(hdc, inner, 6, fill, border);
            draw_centered_label(hdc, inner, text, font, text_color);
        }
    }

    /// Renders an owner-drawn color picker button containing a live color swatch square and label.
    ///
    /// # Arguments
    /// * `hdc` - Active paint device context.
    /// * `rect` - Button bounding rectangle.
    /// * `swatch_color` - Currently chosen RGBA color.
    /// * `label` - Optional label displayed beside the swatch (may be empty for swatch-only).
    /// * `font` - UI font handle.
    /// * `pressed` - `true` while button is pressed.
    /// * `parent_bg` - Background color behind rounded corners.
    ///
    /// # Returns
    /// * `()` - Paints the color swatch button.
    ///
    /// # Safety
    /// * `hdc` and `font` must be valid live GDI handles.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` and `font` are live paint handles.
    /// unsafe { draw_color_swatch_button(hdc, rect, color, "Color", font, false, bg) };
    /// ```
    pub unsafe fn draw_color_swatch_button(
        hdc: HDC,
        rect: UiRect,
        swatch_color: RgbaColor,
        label: &str,
        font: HFONT,
        pressed: bool,
        parent_bg: RgbaColor,
    ) {
        let fill = if pressed {
            RgbaColor::rgb(220, 228, 240)
        } else {
            RgbaColor::rgb(255, 255, 255)
        };
        let border = RgbaColor::rgb(180, 192, 208);
        let inner = rect.inset(1, 1);
        // SAFETY: Caller guarantees valid `hdc` and `font`.
        unsafe {
            fill_solid_rect(hdc, rect, parent_bg);
            draw_rounded_panel(hdc, inner, 6, fill, border);
        }
        let sw_pad = 5;
        let sw_size = (inner.height - sw_pad * 2).max(10);
        let swatch_rect = if label.is_empty() {
            UiRect::new(
                inner.x + (inner.width - (inner.width - sw_pad * 2).max(10)) / 2,
                inner.y + sw_pad,
                (inner.width - sw_pad * 2).max(10),
                sw_size,
            )
        } else {
            UiRect::new(inner.x + sw_pad, inner.y + sw_pad, sw_size, sw_size)
        };
        // SAFETY: Caller guarantees valid `hdc` and `font`.
        unsafe {
            draw_rounded_panel(
                hdc,
                swatch_rect,
                3,
                swatch_color,
                RgbaColor::rgb(100, 116, 139),
            );
            if !label.is_empty() {
                let text_rect = UiRect::new(
                    swatch_rect.right() + 4,
                    inner.y,
                    (inner.right() - swatch_rect.right() - 6).max(1),
                    inner.height,
                );
                draw_centered_label(hdc, text_rect, label, font, RgbaColor::rgb(30, 41, 59));
            }
        }
    }

    /// Draws a light/dark checkerboard pattern inside `rect` to visualize transparent image regions.
    ///
    /// # Arguments
    /// * `hdc` - Active paint DC.
    /// * `rect` - Area to fill with checkerboard tiles.
    /// * `cell_size` - Tile square width/height in pixels (`>= 4`).
    ///
    /// # Returns
    /// * `()` - Draws onto `hdc`.
    ///
    /// # Safety
    /// * `hdc` must be a valid live GDI DC.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hdc` is an active offscreen DC.
    /// unsafe { draw_checkerboard(hdc, preview_rect, 10) };
    /// ```
    pub unsafe fn draw_checkerboard(hdc: HDC, rect: UiRect, cell_size: i32) {
        let step = cell_size.max(4);
        // SAFETY: Valid brushes paired with `DeleteObject` below.
        unsafe {
            let light = CreateSolidBrush(rgb_to_colorref(RgbaColor::rgb(218, 222, 228)));
            let dark = CreateSolidBrush(rgb_to_colorref(RgbaColor::rgb(184, 190, 198)));
            let mut y = rect.y;
            let mut row = 0;
            while y < rect.bottom() {
                let next_y = (y + step).min(rect.bottom());
                let mut x = rect.x;
                let mut col = 0;
                while x < rect.right() {
                    let next_x = (x + step).min(rect.right());
                    let rc = RECT {
                        left: x,
                        top: y,
                        right: next_x,
                        bottom: next_y,
                    };
                    FillRect(hdc, &rc, if (row + col) % 2 == 0 { light } else { dark });
                    x = next_x;
                    col += 1;
                }
                y = next_y;
                row += 1;
            }
            if !light.is_null() {
                DeleteObject(light);
            }
            if !dark.is_null() {
                DeleteObject(dark);
            }
        }
    }

    /// Opens the native Win32 color picker dialog (`ChooseColorW`) initialized to `initial`.
    ///
    /// # Arguments
    /// * `owner` - Parent window handle (may be null).
    /// * `initial` - Preselected RGBA color.
    ///
    /// # Returns
    /// * `Option<RgbaColor>` - Newly chosen opaque color, or `None` if cancelled.
    ///
    /// # Safety
    /// * `owner` must be null or a valid live Win32 `HWND` on the current thread.
    ///
    /// # Errors / Exceptions
    /// * None. Cancellation returns `None`.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is the live editor window handle.
    /// if let Some(c) = unsafe { choose_color_dialog(hwnd, current_color) } { ... }
    /// ```
    pub unsafe fn choose_color_dialog(owner: HWND, initial: RgbaColor) -> Option<RgbaColor> {
        let mut palette = CUSTOM_COLORS.with(|slot| *slot.borrow());
        // SAFETY: `CHOOSECOLORW` is a plain C struct valid when zero-initialized.
        let mut cc: CHOOSECOLORW = unsafe { std::mem::zeroed() };
        cc.lStructSize = size_of::<CHOOSECOLORW>() as u32;
        cc.hwndOwner = owner;
        cc.rgbResult = rgb_to_colorref(initial);
        cc.lpCustColors = palette.as_mut_ptr();
        cc.Flags = CC_RGBINIT | CC_FULLOPEN;

        // SAFETY: `cc` and `palette` remain valid for the synchronous `ChooseColorW` dialog call.
        let accepted = unsafe { ChooseColorW(&mut cc) } != 0;
        CUSTOM_COLORS.with(|slot| *slot.borrow_mut() = palette);
        if accepted {
            Some(colorref_to_rgb(cc.rgbResult))
        } else {
            None
        }
    }

    /// Reads the current UTF-8 text from any Win32 window or `EDIT` control.
    ///
    /// # Arguments
    /// * `hwnd` - Target control window handle.
    ///
    /// # Returns
    /// * `String` - Decoded UTF-8 string (empty if control is null or empty).
    ///
    /// # Safety
    /// * `hwnd` must be null or a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * None. Invalid UTF-16 surrogates are replaced lossily.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `edit_hwnd` is a live `EDIT` child control.
    /// let text = unsafe { read_window_text(edit_hwnd) };
    /// ```
    pub unsafe fn read_window_text(hwnd: HWND) -> String {
        if hwnd.is_null() {
            return String::new();
        }
        // SAFETY: Caller guarantees `hwnd` is valid.
        let len = unsafe { GetWindowTextLengthW(hwnd) };
        if len <= 0 {
            return String::new();
        }
        let mut buf = vec![0u16; (len as usize) + 1];
        // SAFETY: `buf` has capacity for `len + 1` UTF-16 code units.
        let copied = unsafe { GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32) };
        if copied <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..copied as usize])
    }

    /// Clamps `(width, height)` to the active cursor monitor's work area and centers `hwnd` inside it.
    ///
    /// Prevents high-DPI or small-screen windows from overflowing past the taskbar or screen edges.
    ///
    /// # Arguments
    /// * `hwnd` - Target top-level window handle.
    /// * `width` - Desired window width in physical pixels.
    /// * `height` - Desired window height in physical pixels.
    ///
    /// # Returns
    /// * `()` - Sizes and centers the window within the active monitor work area.
    ///
    /// # Safety
    /// * `hwnd` must be a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back gracefully if monitor lookup fails.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a newly created top-level window.
    /// unsafe { center_window_on_cursor_monitor(hwnd, 980, 640) };
    /// ```
    pub unsafe fn center_window_on_cursor_monitor(hwnd: HWND, width: i32, height: i32) {
        let mut pt = POINT { x: 0, y: 0 };
        // SAFETY: Valid `POINT` output pointer and `MONITORINFO` struct.
        unsafe {
            GetCursorPos(&mut pt);
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(hmon, &mut mi) != 0 {
                let wa = mi.rcWork;
                let wa_w = (wa.right - wa.left).max(320);
                let wa_h = (wa.bottom - wa.top).max(240);
                let fit_w = width.min((wa_w - 32).max(320)).max(240);
                let fit_h = height.min((wa_h - 32).max(240)).max(160);
                let x = wa.left + ((wa_w - fit_w) / 2).max(0);
                let y = wa.top + ((wa_h - fit_h) / 2).max(0);
                SetWindowPos(hwnd, ptr::null_mut(), x, y, fit_w, fit_h, SWP_NOZORDER);
            }
        }
    }

    /// Displays a native Win32 modal error dialog.
    ///
    /// # Arguments
    /// * `owner` - Owner window handle (may be null).
    /// * `message` - Error message text.
    ///
    /// # Returns
    /// * `()` - Blocks until dismissed.
    ///
    /// # Safety
    /// * `owner` must be null or a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible UI call.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a valid live window handle on the UI thread.
    /// unsafe { show_error_box(hwnd, "Operation failed") };
    /// ```
    pub unsafe fn show_error_box(owner: HWND, message: &str) {
        let title = to_wide_null("RiftShot Error");
        let body = to_wide_null(message);
        // SAFETY: Both UTF-16 slices are NUL-terminated and live across `MessageBoxW`.
        unsafe {
            MessageBoxW(owner, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONERROR);
        }
    }

    /// Displays a native Win32 informational dialog.
    ///
    /// # Arguments
    /// * `owner` - Owner window handle (may be null).
    /// * `title` - Dialog caption.
    /// * `message` - Dialog body text.
    ///
    /// # Returns
    /// * `()` - Blocks until dismissed.
    ///
    /// # Safety
    /// * `owner` must be null or a valid live Win32 `HWND`.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible UI call.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is a live window handle.
    /// unsafe { show_info_box(hwnd, "About RiftShot", "Version 0.1.1") };
    /// ```
    pub unsafe fn show_info_box(owner: HWND, title: &str, message: &str) {
        let w_title = to_wide_null(title);
        let w_body = to_wide_null(message);
        // SAFETY: Both UTF-16 slices are NUL-terminated and live across `MessageBoxW`.
        unsafe {
            MessageBoxW(
                owner,
                w_body.as_ptr(),
                w_title.as_ptr(),
                MB_OK | MB_ICONINFORMATION,
            );
        }
    }

    /// Rasterizes arbitrary UTF-8 text (including CJK and multi-line callouts) via native Win32 GDI
    /// into a straight-alpha [`RasterTextBitmap`] for crisp burn-in inside `riftshot-core`.
    ///
    /// Draws antialiased white glyphs onto a black 32bpp DIB using `Segoe UI` (with automatic Windows
    /// font-linking to `Microsoft YaHei UI` / CJK system fonts), then converts luminance to alpha so
    /// the resulting RGBA bitmap composites cleanly over any background color.
    ///
    /// # Arguments
    /// * `text` - UTF-8 annotation text (supports `\n` and `\r\n` line breaks).
    /// * `font_size` - Desired character height in pixels (`>= 8.0`).
    /// * `color` - Foreground text ink color.
    ///
    /// # Returns
    /// * `Option<RasterTextBitmap>` - Rasterized straight-alpha RGBA bitmap, or `None` if text is empty or GDI fails.
    ///
    /// # Errors / Exceptions
    /// * None. Falls back to `None` so `riftshot-core` can use its built-in stroke font.
    ///
    /// # Examples
    /// ```ignore
    /// let bmp = rasterize_text_gdi("标注 Step 1", 20.0, RgbaColor::rgb(235, 55, 50));
    /// ```
    #[must_use]
    pub fn rasterize_text_gdi(
        text: &str,
        font_size: f32,
        color: RgbaColor,
    ) -> Option<RasterTextBitmap> {
        let normalized = text.replace("\r\n", "\n");
        if normalized.trim().is_empty() {
            return None;
        }
        let wide: Vec<u16> = normalized.encode_utf16().collect();
        if wide.is_empty() {
            return None;
        }

        // SAFETY: `GetDC(null)` paired with `ReleaseDC`; `CreateCompatibleDC` paired with `DeleteDC`.
        let screen_dc = unsafe { GetDC(ptr::null_mut()) };
        if screen_dc.is_null() {
            return None;
        }
        // SAFETY: `screen_dc` is valid.
        let mem_dc = unsafe { CreateCompatibleDC(screen_dc) };
        if mem_dc.is_null() {
            // SAFETY: Releases `screen_dc`.
            unsafe { ReleaseDC(ptr::null_mut(), screen_dc) };
            return None;
        }

        let face = to_wide_null("Segoe UI");
        let px_h = -(font_size.round().clamp(10.0, 200.0) as i32);
        // SAFETY: `face` is NUL-terminated UTF-16; `ANTIALIASED_QUALITY` produces clean grayscale alpha.
        let font = unsafe {
            CreateFontW(
                px_h,
                0,
                0,
                0,
                FW_BOLD as i32,
                0,
                0,
                0,
                DEFAULT_CHARSET as u32,
                OUT_DEFAULT_PRECIS as u32,
                CLIP_DEFAULT_PRECIS as u32,
                ANTIALIASED_QUALITY as u32,
                (DEFAULT_PITCH | FF_SWISS) as u32,
                face.as_ptr(),
            )
        };
        if font.is_null() {
            // SAFETY: Clean up DCs.
            unsafe {
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
            }
            return None;
        }

        // SAFETY: Selecting `font` into `mem_dc`; restored before deletion.
        let old_font = unsafe { SelectObject(mem_dc, font) };

        let mut measure_rc = RECT {
            left: 0,
            top: 0,
            right: 2048,
            bottom: 0,
        };
        // SAFETY: `wide` slice and `measure_rc` are valid for `DT_CALCRECT`.
        unsafe {
            DrawTextW(
                mem_dc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut measure_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_CALCRECT,
            );
        }

        let bmp_w = (measure_rc.right - measure_rc.left + 8).clamp(2, 2048) as u32;
        let bmp_h = (measure_rc.bottom - measure_rc.top + 6).clamp(2, 2048) as u32;

        // SAFETY: `BITMAPINFO` is a plain C struct valid when zero-initialized.
        let mut bmi: BITMAPINFO = unsafe { std::mem::zeroed() };
        bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        bmi.bmiHeader.biWidth = bmp_w as i32;
        bmi.bmiHeader.biHeight = -(bmp_h as i32);
        bmi.bmiHeader.biPlanes = 1;
        bmi.bmiHeader.biBitCount = 32;
        bmi.bmiHeader.biCompression = BI_RGB;

        let mut bits_ptr: *mut c_void = ptr::null_mut();
        // SAFETY: Creating a top-down 32bpp DIB section on `mem_dc`.
        let hbmp = unsafe {
            CreateDIBSection(
                mem_dc,
                &bmi,
                DIB_RGB_COLORS,
                &mut bits_ptr,
                ptr::null_mut(),
                0,
            )
        };
        if hbmp.is_null() || bits_ptr.is_null() {
            // SAFETY: Clean up font and DCs.
            unsafe {
                SelectObject(mem_dc, old_font);
                DeleteObject(font);
                DeleteDC(mem_dc);
                ReleaseDC(ptr::null_mut(), screen_dc);
            }
            return None;
        }

        // SAFETY: Selecting `hbmp` into `mem_dc` and zeroing DIB memory to opaque black.
        let old_bmp = unsafe { SelectObject(mem_dc, hbmp) };
        let byte_len = (bmp_w as usize) * (bmp_h as usize) * 4;
        // SAFETY: `bits_ptr` points to `byte_len` writable bytes owned by `hbmp`.
        unsafe {
            ptr::write_bytes(bits_ptr.cast::<u8>(), 0, byte_len);
            SetBkMode(mem_dc, TRANSPARENT as i32);
            SetTextColor(mem_dc, 0x00FF_FFFF); // Pure white glyphs over black background
            let mut draw_rc = RECT {
                left: 4,
                top: 2,
                right: bmp_w as i32 - 2,
                bottom: bmp_h as i32,
            };
            DrawTextW(
                mem_dc,
                wide.as_ptr(),
                wide.len() as i32,
                &mut draw_rc,
                DT_LEFT | DT_WORDBREAK | DT_NOPREFIX,
            );
        }

        let mut rgba = Vec::with_capacity(byte_len);
        // SAFETY: `bits_ptr` remains valid until `hbmp` is deleted below.
        let src = unsafe { std::slice::from_raw_parts(bits_ptr.cast::<u8>(), byte_len) };
        let alpha_scale = u16::from(color.a);
        for px in src.chunks_exact(4) {
            let cov = u16::from(px[0]).max(u16::from(px[1])).max(u16::from(px[2]));
            let a = ((cov * alpha_scale + 127) / 255) as u8;
            rgba.extend_from_slice(&[color.r, color.g, color.b, a]);
        }

        // SAFETY: Restoring original GDI selections and freeing every allocated GDI object.
        unsafe {
            SelectObject(mem_dc, old_bmp);
            SelectObject(mem_dc, old_font);
            DeleteObject(hbmp);
            DeleteObject(font);
            DeleteDC(mem_dc);
            ReleaseDC(ptr::null_mut(), screen_dc);
        }

        Some(RasterTextBitmap {
            width: bmp_w,
            height: bmp_h,
            rgba,
        })
    }

    const TEXT_PROMPT_ADD_ID: u16 = 301;
    const TEXT_PROMPT_CANCEL_ID: u16 = 302;
    const TEXT_PROMPT_EDIT_ID: u16 = 303;

    /// Modal state for the native Win32 text annotation input popup window.
    struct TextPromptState {
        dlg_hwnd: HWND,
        edit_hwnd: HWND,
        orig_edit_proc: WNDPROC,
        font: HFONT,
        result: Option<String>,
        done: bool,
    }

    thread_local! {
        static TEXT_PROMPT: RefCell<Option<TextPromptState>> = const { RefCell::new(None) };
    }

    /// Shows a lightweight native Win32 modal popup to enter single- or multi-line annotation text.
    ///
    /// Press `Enter` (or click **Add**) to confirm, `Shift+Enter` to insert a new line, and `Esc` (or
    /// click **Cancel**) to dismiss. Does **not** call `PostQuitMessage` so the parent tray event loop
    /// is never disrupted.
    ///
    /// # Arguments
    /// * `owner` - Parent editor window handle.
    /// * `dpi` - Effective DPI of the parent window.
    ///
    /// # Returns
    /// * `Option<String>` - Trimmed non-empty user text, or `None` if cancelled or blank.
    ///
    /// # Safety
    /// * `owner` must be null or a valid live Win32 `HWND` on the current thread.
    ///
    /// # Errors / Exceptions
    /// * None. Window creation failures return `None`.
    ///
    /// # Examples
    /// ```ignore
    /// // SAFETY: `hwnd` is the live editor window handle.
    /// if let Some(text) = unsafe { prompt_text_dialog(hwnd, dpi) } { ... }
    /// ```
    pub unsafe fn prompt_text_dialog(owner: HWND, dpi: u32) -> Option<String> {
        let class_name = to_wide_null("RiftShotTextPromptClass");
        // SAFETY: Null returns current executable module handle.
        let hinstance = unsafe { GetModuleHandleW(ptr::null()) };
        let wc = WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(text_prompt_wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: ptr::null_mut(),
            // SAFETY: Standard Win32 arrow cursor.
            hCursor: unsafe { LoadCursorW(ptr::null_mut(), IDC_ARROW) },
            // COLOR_BTNFACE + 1 = 16 as HBRUSH
            hbrBackground: 16usize as *mut c_void,
            lpszMenuName: ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        // SAFETY: `wc` is fully initialized with a static window procedure.
        unsafe { RegisterClassW(&wc) };

        let dlg_w = scale_for_dpi(400, dpi);
        let dlg_h = scale_for_dpi(196, dpi);
        let title = to_wide_null("Add Text Annotation");
        // SAFETY: Valid registered class and modal popup style.
        let dlg_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_DLGMODALFRAME,
                class_name.as_ptr(),
                title.as_ptr(),
                WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE,
                0,
                0,
                dlg_w,
                dlg_h,
                owner,
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };
        if dlg_hwnd.is_null() {
            return None;
        }

        // SAFETY: Centering dialog within active monitor before querying exact client dimensions.
        unsafe { center_window_on_cursor_monitor(dlg_hwnd, dlg_w, dlg_h) };
        let mut client_rc = RECT {
            left: 0,
            top: 0,
            right: dlg_w,
            bottom: dlg_h,
        };
        // SAFETY: Querying exact client bounds of the newly created dialog window.
        unsafe { GetClientRect(dlg_hwnd, &mut client_rc) };
        let client_w = (client_rc.right - client_rc.left).max(120);
        let client_h = (client_rc.bottom - client_rc.top).max(100);

        let font = create_ui_font(scale_for_dpi(15, dpi), false, false);
        let pad = scale_for_dpi(12, dpi);
        let lbl_h = scale_for_dpi(20, dpi);
        let btn_w = scale_for_dpi(84, dpi);
        let btn_h = scale_for_dpi(28, dpi);
        let edit_y = pad + lbl_h + scale_for_dpi(6, dpi);
        let btn_y = (client_h - pad - btn_h).max(edit_y + scale_for_dpi(36, dpi));
        let edit_h = (btn_y - edit_y - scale_for_dpi(10, dpi)).max(scale_for_dpi(32, dpi));

        let static_cls = to_wide_null("STATIC");
        let hint = to_wide_null("Enter text (Enter to add, Shift+Enter for newline):");
        // SAFETY: Creating child label inside `dlg_hwnd`.
        let lbl_hwnd = unsafe {
            CreateWindowExW(
                0,
                static_cls.as_ptr(),
                hint.as_ptr(),
                WS_CHILD | WS_VISIBLE,
                pad,
                pad,
                client_w - pad * 2,
                lbl_h,
                dlg_hwnd,
                ptr::null_mut(),
                hinstance,
                ptr::null(),
            )
        };

        let edit_cls = to_wide_null("EDIT");
        let empty = to_wide_null("");
        // SAFETY: Creating multi-line `EDIT` control inside `dlg_hwnd`.
        let edit_hwnd = unsafe {
            CreateWindowExW(
                WS_EX_CLIENTEDGE,
                edit_cls.as_ptr(),
                empty.as_ptr(),
                WS_CHILD
                    | WS_VISIBLE
                    | WS_TABSTOP
                    | WS_VSCROLL
                    | WS_BORDER
                    | (ES_MULTILINE | ES_AUTOVSCROLL | ES_WANTRETURN) as u32,
                pad,
                pad + lbl_h + scale_for_dpi(6, dpi),
                client_w - pad * 2,
                edit_h,
                dlg_hwnd,
                usize::from(TEXT_PROMPT_EDIT_ID) as *mut c_void,
                hinstance,
                ptr::null(),
            )
        };

        let btn_cls = to_wide_null("BUTTON");
        let add_lbl = to_wide_null("Add");
        let cancel_lbl = to_wide_null("Cancel");
        // SAFETY: Creating Add and Cancel push buttons inside `dlg_hwnd`.
        let add_hwnd = unsafe {
            CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                add_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
                client_w - pad - btn_w * 2 - scale_for_dpi(8, dpi),
                btn_y,
                btn_w,
                btn_h,
                dlg_hwnd,
                usize::from(TEXT_PROMPT_ADD_ID) as *mut c_void,
                hinstance,
                ptr::null(),
            )
        };
        // SAFETY: Creating Cancel button inside `dlg_hwnd`.
        let cancel_hwnd = unsafe {
            CreateWindowExW(
                0,
                btn_cls.as_ptr(),
                cancel_lbl.as_ptr(),
                WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
                client_w - pad - btn_w,
                btn_y,
                btn_w,
                btn_h,
                dlg_hwnd,
                usize::from(TEXT_PROMPT_CANCEL_ID) as *mut c_void,
                hinstance,
                ptr::null(),
            )
        };

        // SAFETY: Applying UI font to all child controls created above.
        unsafe {
            apply_control_font(lbl_hwnd, font);
            apply_control_font(edit_hwnd, font);
            apply_control_font(add_hwnd, font);
            apply_control_font(cancel_hwnd, font);
        }

        // Subclass EDIT control so plain Enter submits and Esc cancels immediately.
        // SAFETY: `edit_hwnd` is a live EDIT control owned by this thread.
        let prev_proc_raw = unsafe {
            SetWindowLongPtrW(
                edit_hwnd,
                GWLP_WNDPROC,
                text_prompt_edit_subclass as *const () as isize,
            )
        };
        let orig_edit_proc: WNDPROC = if prev_proc_raw != 0 {
            // SAFETY: Transmuting non-zero Win32 `GWLP_WNDPROC` pointer back to `WNDPROC`.
            let proc_fn = unsafe {
                std::mem::transmute::<
                    isize,
                    unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT,
                >(prev_proc_raw)
            };
            Some(proc_fn)
        } else {
            None
        };

        TEXT_PROMPT.with(|slot| {
            *slot.borrow_mut() = Some(TextPromptState {
                dlg_hwnd,
                edit_hwnd,
                orig_edit_proc,
                font,
                result: None,
                done: false,
            });
        });

        if !owner.is_null() {
            // SAFETY: Disabling owner window for clean modal behavior; re-enabled before return.
            unsafe { EnableWindow(owner, 0) };
        }
        // SAFETY: Presenting modal popup and focusing the text box.
        unsafe {
            ShowWindow(dlg_hwnd, SW_SHOW);
            SetForegroundWindow(dlg_hwnd);
            SetFocus(edit_hwnd);
        }

        // Local modal loop driven by `done` flag (never calls `PostQuitMessage`).
        // SAFETY: `MSG` is a plain C struct valid when zero-initialized.
        let mut msg: MSG = unsafe { std::mem::zeroed() };
        loop {
            let is_done = TEXT_PROMPT.with(|slot| slot.borrow().as_ref().is_none_or(|s| s.done));
            if is_done {
                break;
            }
            // SAFETY: Standard Win32 message pump.
            let status = unsafe { GetMessageW(&mut msg, ptr::null_mut(), 0, 0) };
            if status <= 0 {
                break;
            }
            // SAFETY: Dispatching retrieved message.
            unsafe {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if !owner.is_null() {
            // SAFETY: Re-enabling and refocusing owner window after modal closes.
            unsafe {
                EnableWindow(owner, 1);
                SetForegroundWindow(owner);
            }
        }

        let (result, old_font) = TEXT_PROMPT.with(|slot| {
            slot.borrow_mut()
                .take()
                .map_or((None, ptr::null_mut()), |s| (s.result, s.font))
        });
        if !old_font.is_null() {
            // SAFETY: Releasing dialog font after dialog window has been destroyed.
            unsafe { DeleteObject(old_font) };
        }
        result
    }

    /// Commits or cancels the active text prompt dialog and wakes its local message loop.
    ///
    /// # Arguments
    /// * `accept` - `true` to read and store text from the `EDIT` control; `false` to cancel.
    ///
    /// # Returns
    /// * `()` - Closes the dialog window cleanly.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// finish_text_prompt(true);
    /// ```
    fn finish_text_prompt(accept: bool) {
        let handles = TEXT_PROMPT.with(|slot| {
            slot.borrow()
                .as_ref()
                .map(|s| (s.dlg_hwnd, s.edit_hwnd, s.orig_edit_proc))
        });
        let Some((dlg_hwnd, edit_hwnd, orig_proc)) = handles else {
            return;
        };

        let entered = if accept {
            // SAFETY: `edit_hwnd` is the live EDIT control owned by this thread.
            let raw = unsafe { read_window_text(edit_hwnd) };
            let trimmed = raw.trim().to_string();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed)
            }
        } else {
            None
        };

        if let Some(orig) = orig_proc {
            // SAFETY: Restoring original `EDIT` window procedure prior to destruction.
            unsafe {
                SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, orig as usize as isize);
            }
        }

        TEXT_PROMPT.with(|slot| {
            if let Some(ref mut s) = *slot.borrow_mut() {
                s.result = entered;
                s.done = true;
            }
        });

        // SAFETY: Destroying modal dialog and posting `WM_NULL` to wake `GetMessageW`.
        unsafe {
            DestroyWindow(dlg_hwnd);
            PostMessageW(ptr::null_mut(), WM_NULL, 0, 0);
        }
    }

    /// Subclassed window procedure for the text prompt `EDIT` box intercepting `Enter` and `Esc`.
    ///
    /// # Arguments
    /// * `hwnd` - `EDIT` control handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch for the subclassed `EDIT` control.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // Installed via `SetWindowLongPtrW(edit_hwnd, GWLP_WNDPROC, ...)`.
    /// ```
    unsafe extern "system" fn text_prompt_edit_subclass(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        if msg == WM_KEYDOWN {
            let vk = wparam as u16;
            if vk == VK_ESCAPE {
                finish_text_prompt(false);
                return 0;
            }
            if vk == VK_RETURN {
                // SAFETY: `GetKeyState` has no preconditions.
                let shift_down = unsafe { (GetKeyState(i32::from(VK_SHIFT)) as u16 & 0x8000) != 0 };
                if !shift_down {
                    finish_text_prompt(true);
                    return 0;
                }
            }
        }
        let orig = TEXT_PROMPT.with(|slot| slot.borrow().as_ref().and_then(|s| s.orig_edit_proc));
        if let Some(proc_fn) = orig {
            // SAFETY: Forwarding message to original `EDIT` window procedure.
            unsafe { CallWindowProcW(Some(proc_fn), hwnd, msg, wparam, lparam) }
        } else {
            // SAFETY: Default Win32 fallback.
            unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
        }
    }

    /// Window procedure for the modal text annotation input popup window.
    ///
    /// # Arguments
    /// * `hwnd` - Dialog window handle.
    /// * `msg` - Win32 message ID.
    /// * `wparam` - First message parameter.
    /// * `lparam` - Second message parameter.
    ///
    /// # Returns
    /// * `LRESULT` - Message processing result.
    ///
    /// # Safety
    /// * Invoked by Win32 message dispatch on the UI thread.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// // Registered on `RiftShotTextPromptClass`.
    /// ```
    unsafe extern "system" fn text_prompt_wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_COMMAND => {
                let id = (wparam & 0xFFFF) as u16;
                let code = ((wparam >> 16) & 0xFFFF) as u16;
                if code == BN_CLICKED as u16 {
                    if id == TEXT_PROMPT_ADD_ID {
                        finish_text_prompt(true);
                        return 0;
                    }
                    if id == TEXT_PROMPT_CANCEL_ID {
                        finish_text_prompt(false);
                        return 0;
                    }
                }
                0
            }
            WM_KEYDOWN => {
                if wparam as u16 == VK_ESCAPE {
                    finish_text_prompt(false);
                    return 0;
                }
                0
            }
            WM_CLOSE => {
                finish_text_prompt(false);
                0
            }
            WM_DESTROY => {
                TEXT_PROMPT.with(|slot| {
                    if let Some(ref mut s) = *slot.borrow_mut() {
                        s.done = true;
                    }
                });
                0
            }
            _ => {
                // SAFETY: Standard fallback window procedure.
                unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn overlay_toolbar_positions_below_and_flips_above_near_bottom() {
        let bounds = UiRect::new(0, 0, 1920, 1080);
        let below = compute_overlay_toolbar_layout(
            UiRect::new(300, 200, 400, 200),
            bounds,
            WinOverlayAction::Edit,
            96,
        );
        assert!(below.bar_rect.y > 400);
        assert_eq!(below.buttons.len(), 5);
        assert!(below.buttons[0].is_primary);
        assert!(!below.buttons[2].is_primary);

        let above = compute_overlay_toolbar_layout(
            UiRect::new(300, 920, 400, 140),
            bounds,
            WinOverlayAction::AddToStitch,
            96,
        );
        assert!(above.bar_rect.bottom() <= 920);
        assert!(above.buttons[2].is_primary);
        assert_eq!(
            above.hit_test(above.buttons[4].rect.x + 5, above.buttons[4].rect.y + 5),
            Some(OverlayToolbarButtonKind::Cancel)
        );
    }

    #[test]
    fn overlay_toolbar_clamps_on_left_edge_and_high_dpi() {
        let bounds = UiRect::new(0, 0, 1920, 1080);
        let layout = compute_overlay_toolbar_layout(
            UiRect::new(0, 50, 40, 40),
            bounds,
            WinOverlayAction::Edit,
            192,
        );
        assert!(layout.bar_rect.x >= 16);
        assert!(layout.bar_rect.right() <= bounds.right());
    }

    #[test]
    fn loupe_and_dimension_badge_stay_within_bounds() {
        let bounds = UiRect::new(0, 0, 1280, 720);
        let (loupe, grid_h) = compute_magnifier_loupe_rect(1270, 710, bounds, 144);
        assert!(loupe.x >= 0 && loupe.y >= 0);
        assert!(loupe.right() <= bounds.right());
        assert!(loupe.bottom() <= bounds.bottom());
        assert!(grid_h > 0 && grid_h < loupe.height);

        let badge = compute_dimension_badge_rect(UiRect::new(10, 4, 200, 100), bounds, 90, 18, 96);
        assert!(badge.y >= 8);
        assert!(badge.x >= 8);
    }

    #[test]
    fn canvas_viewport_and_aspect_fit_round_trip() {
        let vp = CanvasViewport::compute(600, 400, 1200, 800, 150, 80, 16);
        assert_eq!(vp.scroll_x, 150);
        assert_eq!(vp.scroll_y, 80);
        let (ix, iy) = vp.screen_to_image(100, 100);
        assert_eq!(vp.image_to_screen(ix, iy), (100, 100));

        let fitted = fit_aspect_rect(UiRect::new(0, 0, 420, 420), 200, 100, 10);
        assert_eq!((fitted.width, fitted.height), (200, 100));
        let shrunk = fit_aspect_rect(UiRect::new(0, 0, 220, 220), 800, 400, 10);
        assert_eq!((shrunk.width, shrunk.height), (200, 100));
    }

    #[test]
    fn colorref_and_dpi_scaling_round_trip() {
        let c = RgbaColor::rgb(235, 55, 50);
        assert_eq!(colorref_to_rgb(rgb_to_colorref(c)), c);
        assert_eq!(scale_for_dpi(100, 120), 125);
        assert_eq!(scale_for_dpi(100, 144), 150);
        assert_eq!(scale_for_dpi(100, 0), 100);
    }
}
