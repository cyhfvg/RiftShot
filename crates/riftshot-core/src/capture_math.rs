//! Multi-monitor logical-to-physical DPI coordinate math, selection editing, and pixel cropping.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::RgbaImage;

/// Logical geometry and DPI scaling metadata of a single display monitor.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct DisplayGeometry {
    /// Display top-left origin X in virtual desktop logical points/DIPs.
    pub origin_x: f64,
    /// Display top-left origin Y in virtual desktop logical points/DIPs.
    pub origin_y: f64,
    /// Display width in logical points/DIPs.
    pub width: f64,
    /// Display height in logical points/DIPs.
    pub height: f64,
    /// DPI / backing scale factor (`backingScaleFactor` on macOS, `dpi / 96.0` on Windows).
    pub scale_factor: f64,
}

impl DisplayGeometry {
    /// Creates a new [`DisplayGeometry`] record.
    ///
    /// # Arguments
    /// * `origin_x` - Monitor origin X in logical coordinates.
    /// * `origin_y` - Monitor origin Y in logical coordinates.
    /// * `width` - Monitor width in logical points.
    /// * `height` - Monitor height in logical points.
    /// * `scale_factor` - Positive finite DPI scale factor (for example `2.0` on Retina or `1.5` at 150% Windows DPI).
    ///
    /// # Returns
    /// * [`DisplayGeometry`] - Constructed monitor descriptor.
    ///
    /// # Errors / Exceptions
    /// * None. Validation occurs when converting coordinates via [`logical_to_physical`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    ///
    /// let display = DisplayGeometry::new(0.0, 0.0, 1512.0, 982.0, 2.0);
    /// assert_eq!(display.scale_factor, 2.0);
    /// ```
    #[must_use]
    pub const fn new(
        origin_x: f64,
        origin_y: f64,
        width: f64,
        height: f64,
        scale_factor: f64,
    ) -> Self {
        Self {
            origin_x,
            origin_y,
            width,
            height,
            scale_factor,
        }
    }

    /// Computes the display's physical pixel dimensions `(px_width, px_height)`.
    ///
    /// # Arguments
    /// * `&self` - Monitor geometry.
    ///
    /// # Returns
    /// * `CoreResult<(u32, u32)>` - Rounded physical pixel width and height.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidScaleFactor`] if `scale_factor` is not finite or `<= 0.0`.
    /// * Returns [`CoreError::InvalidDimensions`] if logical `width` or `height` is not positive/finite or rounds to zero.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::DisplayGeometry;
    ///
    /// let display = DisplayGeometry::new(-1920.0, 0.0, 1920.0, 1080.0, 1.25);
    /// assert_eq!(display.physical_size().unwrap(), (2400, 1350));
    /// ```
    pub fn physical_size(&self) -> CoreResult<(u32, u32)> {
        validate_scale(self.scale_factor)?;
        if !self.width.is_finite()
            || !self.height.is_finite()
            || self.width <= 0.0
            || self.height <= 0.0
        {
            return Err(CoreError::InvalidDimensions {
                width: 0,
                height: 0,
            });
        }
        let pw = (self.width * self.scale_factor).round();
        let ph = (self.height * self.scale_factor).round();
        if pw < 1.0 || ph < 1.0 || pw > f64::from(u32::MAX) || ph > f64::from(u32::MAX) {
            return Err(CoreError::InvalidDimensions {
                width: 0,
                height: 0,
            });
        }
        Ok((pw as u32, ph as u32))
    }

    /// Returns the display's logical bounding rectangle.
    ///
    /// # Arguments
    /// * `&self` - Monitor geometry.
    ///
    /// # Returns
    /// * [`LogicalRect`] - Display bounds in virtual desktop logical coordinates.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible accessor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect};
    ///
    /// let display = DisplayGeometry::new(100.0, 50.0, 1440.0, 900.0, 2.0);
    /// assert_eq!(display.logical_bounds(), LogicalRect::new(100.0, 50.0, 1440.0, 900.0));
    /// ```
    #[must_use]
    pub const fn logical_bounds(&self) -> LogicalRect {
        LogicalRect {
            x: self.origin_x,
            y: self.origin_y,
            width: self.width,
            height: self.height,
        }
    }
}

/// Rectangle in virtual desktop logical coordinates (points / DIPs).
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct LogicalRect {
    /// Top-left X coordinate in logical points.
    pub x: f64,
    /// Top-left Y coordinate in logical points.
    pub y: f64,
    /// Rectangle width in logical points.
    pub width: f64,
    /// Rectangle height in logical points.
    pub height: f64,
}

impl LogicalRect {
    /// Creates a new [`LogicalRect`].
    ///
    /// # Arguments
    /// * `x` - Left X coordinate.
    /// * `y` - Top Y coordinate.
    /// * `width` - Rectangle width.
    /// * `height` - Rectangle height.
    ///
    /// # Returns
    /// * [`LogicalRect`] - Constructed logical rectangle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::LogicalRect;
    ///
    /// let r = LogicalRect::new(10.0, 20.0, 300.0, 200.0);
    /// assert_eq!(r.right(), 310.0);
    /// ```
    #[must_use]
    pub const fn new(x: f64, y: f64, width: f64, height: f64) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Returns the right edge `x + width`.
    ///
    /// # Arguments
    /// * `&self` - Logical rectangle.
    ///
    /// # Returns
    /// * `f64` - Right X coordinate.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible computation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::LogicalRect;
    ///
    /// assert_eq!(LogicalRect::new(5.0, 10.0, 20.0, 30.0).right(), 25.0);
    /// ```
    #[must_use]
    pub fn right(&self) -> f64 {
        self.x + self.width
    }

    /// Returns the bottom edge `y + height`.
    ///
    /// # Arguments
    /// * `&self` - Logical rectangle.
    ///
    /// # Returns
    /// * `f64` - Bottom Y coordinate.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible computation.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::LogicalRect;
    ///
    /// assert_eq!(LogicalRect::new(5.0, 10.0, 20.0, 30.0).bottom(), 40.0);
    /// ```
    #[must_use]
    pub fn bottom(&self) -> f64 {
        self.y + self.height
    }
}

/// Rectangle in physical pixel coordinates relative to a display framebuffer.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PhysicalRect {
    /// Left X coordinate in physical pixels.
    pub x: u32,
    /// Top Y coordinate in physical pixels.
    pub y: u32,
    /// Width in physical pixels.
    pub width: u32,
    /// Height in physical pixels.
    pub height: u32,
}

impl PhysicalRect {
    /// Creates a new [`PhysicalRect`].
    ///
    /// # Arguments
    /// * `x` - Left X pixel offset.
    /// * `y` - Top Y pixel offset.
    /// * `width` - Width in physical pixels.
    /// * `height` - Height in physical pixels.
    ///
    /// # Returns
    /// * [`PhysicalRect`] - Constructed physical pixel rectangle.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_math::PhysicalRect;
    ///
    /// let r = PhysicalRect::new(10, 20, 400, 300);
    /// assert_eq!(r.width, 400);
    /// ```
    #[must_use]
    pub const fn new(x: u32, y: u32, width: u32, height: u32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }
}

/// Interactive resize or move handle hit on a selection rectangle or annotation bounding box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResizeHandle {
    /// No handle hit.
    None,
    /// Interior drag (moves the entire rectangle).
    Move,
    /// Top-left corner handle.
    TopLeft,
    /// Top edge midpoint handle.
    Top,
    /// Top-right corner handle.
    TopRight,
    /// Right edge midpoint handle.
    Right,
    /// Bottom-right corner handle.
    BottomRight,
    /// Bottom edge midpoint handle.
    Bottom,
    /// Bottom-left corner handle.
    BottomLeft,
    /// Left edge midpoint handle.
    Left,
}

/// Normalizes an arbitrary drag gesture `(start -> end)` into a non-negative width/height [`LogicalRect`].
///
/// # Arguments
/// * `start_x` - Drag start X in logical points.
/// * `start_y` - Drag start Y in logical points.
/// * `end_x` - Drag end X in logical points.
/// * `end_y` - Drag end Y in logical points.
///
/// # Returns
/// * [`LogicalRect`] - Normalized rectangle with `width >= 0.0` and `height >= 0.0`.
///
/// # Errors / Exceptions
/// * None. Infallible normalization.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{LogicalRect, normalize_drag_rect};
///
/// let rect = normalize_drag_rect(300.0, 200.0, 100.0, 50.0);
/// assert_eq!(rect, LogicalRect::new(100.0, 50.0, 200.0, 150.0));
/// ```
#[must_use]
pub fn normalize_drag_rect(start_x: f64, start_y: f64, end_x: f64, end_y: f64) -> LogicalRect {
    let x = start_x.min(end_x);
    let y = start_y.min(end_y);
    let width = (end_x - start_x).abs();
    let height = (end_y - start_y).abs();
    LogicalRect {
        x,
        y,
        width,
        height,
    }
}

/// Converts a logical selection rectangle to clamped physical pixels using the `RiftShot` DPI formula:
///
/// `dx = x - sx`, `dy = y - sy`,
/// `px_x = round(dx * s)`, `px_y = round(dy * s)`,
/// `px_w = round(w * s)`, `px_h = round(h * s)`.
///
/// # Arguments
/// * `display` - Monitor logical origin, logical dimensions, and DPI scale factor `s`.
/// * `selection` - Selection rectangle in virtual desktop logical coordinates (negative widths/heights are normalized automatically).
///
/// # Returns
/// * `CoreResult<PhysicalRect>` - Clamped, non-empty physical pixel rectangle inside the display framebuffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidScaleFactor`] if `display.scale_factor` is non-positive or non-finite.
/// * Returns [`CoreError::InvalidDimensions`] if `display` dimensions are invalid.
/// * Returns [`CoreError::EmptySelection`] if the selection width or height is non-positive or rounds to zero pixels.
/// * Returns [`CoreError::CropOutOfBounds`] if the selection does not overlap the display bounds at all.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect, PhysicalRect, logical_to_physical};
///
/// let display = DisplayGeometry::new(-1920.0, 0.0, 1920.0, 1080.0, 1.5);
/// let sel = LogicalRect::new(-1820.0, 100.0, 200.0, 100.0);
/// let px = logical_to_physical(display, sel).unwrap();
/// assert_eq!(px, PhysicalRect::new(150, 150, 300, 150));
/// ```
pub fn logical_to_physical(
    display: DisplayGeometry,
    selection: LogicalRect,
) -> CoreResult<PhysicalRect> {
    let (disp_w, disp_h) = display.physical_size()?;
    if !selection.x.is_finite()
        || !selection.y.is_finite()
        || !selection.width.is_finite()
        || !selection.height.is_finite()
    {
        return Err(CoreError::InvalidArgument {
            detail: "selection coordinates must be finite".to_string(),
        });
    }

    let norm = normalize_drag_rect(
        selection.x,
        selection.y,
        selection.x + selection.width,
        selection.y + selection.height,
    );
    if norm.width <= 0.0 || norm.height <= 0.0 {
        return Err(CoreError::EmptySelection);
    }

    let dx = norm.x - display.origin_x;
    let dy = norm.y - display.origin_y;
    let s = display.scale_factor;

    let raw_x = (dx * s).round();
    let raw_y = (dy * s).round();
    let raw_w = (norm.width * s).round();
    let raw_h = (norm.height * s).round();

    if raw_w < 1.0 || raw_h < 1.0 {
        return Err(CoreError::EmptySelection);
    }

    let raw_right = raw_x + raw_w;
    let raw_bottom = raw_y + raw_h;

    let max_x = f64::from(disp_w);
    let max_y = f64::from(disp_h);

    let clamped_left = raw_x.clamp(0.0, max_x);
    let clamped_top = raw_y.clamp(0.0, max_y);
    let clamped_right = raw_right.clamp(0.0, max_x);
    let clamped_bottom = raw_bottom.clamp(0.0, max_y);

    if clamped_right <= clamped_left || clamped_bottom <= clamped_top {
        return Err(CoreError::CropOutOfBounds {
            rect: format!(
                "({:.1}, {:.1}, {:.1}x{:.1})",
                norm.x, norm.y, norm.width, norm.height
            ),
            image_width: disp_w,
            image_height: disp_h,
        });
    }

    Ok(PhysicalRect {
        x: clamped_left as u32,
        y: clamped_top as u32,
        width: (clamped_right - clamped_left) as u32,
        height: (clamped_bottom - clamped_top) as u32,
    })
}

/// Converts a display-relative physical pixel rectangle back into virtual desktop logical coordinates.
///
/// # Arguments
/// * `display` - Monitor logical origin and DPI scale factor.
/// * `rect` - Physical pixel rectangle relative to the display's top-left corner.
///
/// # Returns
/// * `CoreResult<LogicalRect>` - Equivalent logical rectangle.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidScaleFactor`] if `display.scale_factor` is invalid.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect, PhysicalRect, physical_to_logical};
///
/// let display = DisplayGeometry::new(100.0, 200.0, 1440.0, 900.0, 2.0);
/// let logical = physical_to_logical(display, PhysicalRect::new(20, 40, 400, 200)).unwrap();
/// assert_eq!(logical, LogicalRect::new(110.0, 220.0, 200.0, 100.0));
/// ```
pub fn physical_to_logical(
    display: DisplayGeometry,
    rect: PhysicalRect,
) -> CoreResult<LogicalRect> {
    validate_scale(display.scale_factor)?;
    let s = display.scale_factor;
    Ok(LogicalRect {
        x: display.origin_x + f64::from(rect.x) / s,
        y: display.origin_y + f64::from(rect.y) / s,
        width: f64::from(rect.width) / s,
        height: f64::from(rect.height) / s,
    })
}

/// Validates and clamps a [`PhysicalRect`] against actual image pixel bounds.
///
/// # Arguments
/// * `rect` - Requested physical pixel rectangle.
/// * `image_width` - Source image width in pixels.
/// * `image_height` - Source image height in pixels.
///
/// # Returns
/// * `CoreResult<PhysicalRect>` - Non-empty rectangle guaranteed to fit within `0..image_width` and `0..image_height`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptySelection`] if `rect.width == 0` or `rect.height == 0`.
/// * Returns [`CoreError::CropOutOfBounds`] if `rect.x >= image_width` or `rect.y >= image_height`.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{PhysicalRect, clamp_physical_rect};
///
/// let clamped = clamp_physical_rect(PhysicalRect::new(80, 90, 50, 50), 100, 100).unwrap();
/// assert_eq!(clamped, PhysicalRect::new(80, 90, 20, 10));
/// ```
pub fn clamp_physical_rect(
    rect: PhysicalRect,
    image_width: u32,
    image_height: u32,
) -> CoreResult<PhysicalRect> {
    if rect.width == 0 || rect.height == 0 {
        return Err(CoreError::EmptySelection);
    }
    if rect.x >= image_width || rect.y >= image_height {
        return Err(CoreError::CropOutOfBounds {
            rect: format!("({}, {}, {}x{})", rect.x, rect.y, rect.width, rect.height),
            image_width,
            image_height,
        });
    }
    let width = rect.width.min(image_width - rect.x);
    let height = rect.height.min(image_height - rect.y);
    if width == 0 || height == 0 {
        return Err(CoreError::EmptySelection);
    }
    Ok(PhysicalRect {
        x: rect.x,
        y: rect.y,
        width,
        height,
    })
}

/// Crops an [`RgbaImage`] directly by a physical pixel rectangle.
///
/// # Arguments
/// * `image` - Source RGBA8 image buffer.
/// * `rect` - Physical pixel crop region (clamped if right/bottom extends slightly beyond image bounds).
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Newly allocated cropped RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptySelection`] if `rect` has zero width or height.
/// * Returns [`CoreError::CropOutOfBounds`] if `rect` origin lies outside `image`.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{PhysicalRect, crop_rgba_physical};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let mut img = RgbaImage::filled(4, 4, RgbaColor::black()).unwrap();
/// img.set_pixel(2, 1, RgbaColor::white());
/// let cropped = crop_rgba_physical(&img, PhysicalRect::new(2, 1, 2, 2)).unwrap();
/// assert_eq!((cropped.width(), cropped.height()), (2, 2));
/// assert_eq!(cropped.pixel(0, 0), Some(RgbaColor::white()));
/// ```
pub fn crop_rgba_physical(image: &RgbaImage, rect: PhysicalRect) -> CoreResult<RgbaImage> {
    let clamped = clamp_physical_rect(rect, image.width(), image.height())?;
    let src_stride = (image.width() as usize) * 4;
    let dst_row_bytes = (clamped.width as usize) * 4;
    let mut out = Vec::with_capacity(dst_row_bytes * (clamped.height as usize));
    let src = image.as_bytes();

    for row in 0..clamped.height {
        let src_y = (clamped.y + row) as usize;
        let src_start = src_y * src_stride + (clamped.x as usize) * 4;
        out.extend_from_slice(&src[src_start..src_start + dst_row_bytes]);
    }

    RgbaImage::new(clamped.width, clamped.height, out)
}

/// Converts a logical selection rectangle using display DPI geometry and crops the display framebuffer.
///
/// # Arguments
/// * `image` - Captured full-display RGBA8 framebuffer in physical pixels.
/// * `display` - Monitor logical origin, logical size, and DPI scale factor.
/// * `selection` - User selection rectangle in virtual desktop logical coordinates.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Pixel-accurate cropped RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidScaleFactor`], [`CoreError::InvalidDimensions`],
///   [`CoreError::EmptySelection`], or [`CoreError::CropOutOfBounds`] on invalid inputs.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{DisplayGeometry, LogicalRect, crop_display_rgba};
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
///
/// let img = RgbaImage::filled(200, 100, RgbaColor::rgb(12, 34, 56)).unwrap();
/// let display = DisplayGeometry::new(0.0, 0.0, 100.0, 50.0, 2.0);
/// let cropped = crop_display_rgba(&img, display, LogicalRect::new(10.0, 5.0, 25.0, 15.0)).unwrap();
/// assert_eq!((cropped.width(), cropped.height()), (50, 30));
/// ```
pub fn crop_display_rgba(
    image: &RgbaImage,
    display: DisplayGeometry,
    selection: LogicalRect,
) -> CoreResult<RgbaImage> {
    let physical = logical_to_physical(display, selection)?;
    crop_rgba_physical(image, physical)
}

/// Nudges a logical selection rectangle by an integer number of **physical** pixels (e.g., arrow key `1px` fine-tune).
///
/// # Arguments
/// * `rect` - Current logical selection rectangle.
/// * `dx_px` - Horizontal delta in physical pixels (`-1`, `1`, etc.).
/// * `dy_px` - Vertical delta in physical pixels (`-1`, `1`, etc.).
/// * `scale_factor` - Monitor DPI scale factor.
/// * `bounds` - Clamping bounds (typically display logical bounds).
///
/// # Returns
/// * `CoreResult<LogicalRect>` - Shifted rectangle clamped within `bounds`.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidScaleFactor`] if `scale_factor` is non-positive or non-finite.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{LogicalRect, nudge_logical_rect};
///
/// let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
/// let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);
/// let nudged = nudge_logical_rect(rect, 1, -1, 2.0, bounds).unwrap();
/// assert!((nudged.x - 100.5).abs() < 1e-9);
/// assert!((nudged.y - 99.5).abs() < 1e-9);
/// ```
pub fn nudge_logical_rect(
    rect: LogicalRect,
    dx_px: i32,
    dy_px: i32,
    scale_factor: f64,
    bounds: LogicalRect,
) -> CoreResult<LogicalRect> {
    validate_scale(scale_factor)?;
    let dx = f64::from(dx_px) / scale_factor;
    let dy = f64::from(dy_px) / scale_factor;
    Ok(pan_logical_rect(rect, dx, dy, bounds))
}

/// Translates a logical selection rectangle while keeping its width and height constant and clamped within `bounds`.
///
/// # Arguments
/// * `rect` - Current logical selection rectangle.
/// * `dx` - Horizontal offset in logical points.
/// * `dy` - Vertical offset in logical points.
/// * `bounds` - Outer clamping rectangle.
///
/// # Returns
/// * [`LogicalRect`] - Translated rectangle clamped to `bounds`.
///
/// # Errors / Exceptions
/// * None. Infallible clamping operation.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{LogicalRect, pan_logical_rect};
///
/// let bounds = LogicalRect::new(0.0, 0.0, 500.0, 400.0);
/// let rect = LogicalRect::new(450.0, 350.0, 100.0, 100.0);
/// let panned = pan_logical_rect(rect, 20.0, 20.0, bounds);
/// assert_eq!(panned.x, 400.0);
/// assert_eq!(panned.y, 300.0);
/// ```
#[must_use]
pub fn pan_logical_rect(rect: LogicalRect, dx: f64, dy: f64, bounds: LogicalRect) -> LogicalRect {
    let max_x = (bounds.right() - rect.width).max(bounds.x);
    let max_y = (bounds.bottom() - rect.height).max(bounds.y);
    LogicalRect {
        x: (rect.x + dx).clamp(bounds.x, max_x),
        y: (rect.y + dy).clamp(bounds.y, max_y),
        width: rect.width,
        height: rect.height,
    }
}

/// Determines which corner/edge resize handle or interior move region is under pointer `(px, py)`.
///
/// # Arguments
/// * `rect` - Active selection rectangle in logical coordinates.
/// * `px` - Pointer X coordinate in logical points.
/// * `py` - Pointer Y coordinate in logical points.
/// * `handle_radius` - Hit-test radius around corners and edges in logical points.
///
/// # Returns
/// * [`ResizeHandle`] - The hit handle, [`ResizeHandle::Move`] if inside, or [`ResizeHandle::None`] if outside.
///
/// # Errors / Exceptions
/// * None. Infallible geometric check.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{LogicalRect, ResizeHandle, hit_test_selection_handle};
///
/// let r = LogicalRect::new(100.0, 100.0, 200.0, 100.0);
/// assert_eq!(hit_test_selection_handle(r, 100.0, 100.0, 8.0), ResizeHandle::TopLeft);
/// assert_eq!(hit_test_selection_handle(r, 200.0, 150.0, 8.0), ResizeHandle::Move);
/// assert_eq!(hit_test_selection_handle(r, 10.0, 10.0, 8.0), ResizeHandle::None);
/// ```
#[must_use]
pub fn hit_test_selection_handle(
    rect: LogicalRect,
    px: f64,
    py: f64,
    handle_radius: f64,
) -> ResizeHandle {
    let r = handle_radius.max(1.0);
    let left = rect.x;
    let right = rect.right();
    let top = rect.y;
    let bottom = rect.bottom();
    let mid_x = (left + right) * 0.5;
    let mid_y = (top + bottom) * 0.5;

    let near = |ax: f64, ay: f64| (px - ax).abs() <= r && (py - ay).abs() <= r;

    if near(left, top) {
        return ResizeHandle::TopLeft;
    }
    if near(right, top) {
        return ResizeHandle::TopRight;
    }
    if near(right, bottom) {
        return ResizeHandle::BottomRight;
    }
    if near(left, bottom) {
        return ResizeHandle::BottomLeft;
    }
    if near(mid_x, top) || ((py - top).abs() <= r && px >= left && px <= right) {
        return ResizeHandle::Top;
    }
    if near(mid_x, bottom) || ((py - bottom).abs() <= r && px >= left && px <= right) {
        return ResizeHandle::Bottom;
    }
    if near(left, mid_y) || ((px - left).abs() <= r && py >= top && py <= bottom) {
        return ResizeHandle::Left;
    }
    if near(right, mid_y) || ((px - right).abs() <= r && py >= top && py <= bottom) {
        return ResizeHandle::Right;
    }
    if px >= left && px <= right && py >= top && py <= bottom {
        return ResizeHandle::Move;
    }
    ResizeHandle::None
}

/// Applies an interactive resize or move delta to a [`LogicalRect`] while clamping to `bounds`.
///
/// Each moved edge is clamped into `bounds` before the size is derived, so the anchored edge stays
/// fixed when the pointer runs past the monitor. A drag that crosses the anchored edge while both
/// edges remain inside `bounds` still flips. Non-finite deltas leave `rect` unchanged. The result
/// is at least `1.0` by `1.0` when `bounds` can contain that size.
///
/// # Arguments
/// * `rect` - Initial selection rectangle.
/// * `handle` - Active resize/move handle being dragged.
/// * `dx` - Pointer horizontal movement delta in logical points.
/// * `dy` - Pointer vertical movement delta in logical points.
/// * `bounds` - Clamping bounds (monitor logical rectangle).
///
/// # Returns
/// * [`LogicalRect`] - Updated normalized rectangle with minimum size `1.0x1.0`.
///
/// # Errors / Exceptions
/// * None. Infallible geometry update.
///
/// # Examples
/// ```
/// use riftshot_core::capture_math::{LogicalRect, ResizeHandle, apply_handle_resize};
///
/// let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
/// let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);
/// let resized = apply_handle_resize(rect, ResizeHandle::BottomRight, 50.0, -25.0, bounds);
/// assert_eq!(resized, LogicalRect::new(100.0, 100.0, 250.0, 125.0));
/// ```
#[must_use]
pub fn apply_handle_resize(
    rect: LogicalRect,
    handle: ResizeHandle,
    dx: f64,
    dy: f64,
    bounds: LogicalRect,
) -> LogicalRect {
    if !dx.is_finite() || !dy.is_finite() {
        return rect;
    }
    if handle == ResizeHandle::Move {
        return pan_logical_rect(rect, dx, dy, bounds);
    }

    let mut left = rect.x;
    let mut top = rect.y;
    let mut right = rect.right();
    let mut bottom = rect.bottom();

    match handle {
        ResizeHandle::TopLeft => {
            left += dx;
            top += dy;
        }
        ResizeHandle::Top => {
            top += dy;
        }
        ResizeHandle::TopRight => {
            right += dx;
            top += dy;
        }
        ResizeHandle::Right => {
            right += dx;
        }
        ResizeHandle::BottomRight => {
            right += dx;
            bottom += dy;
        }
        ResizeHandle::Bottom => {
            bottom += dy;
        }
        ResizeHandle::BottomLeft => {
            left += dx;
            bottom += dy;
        }
        ResizeHandle::Left => {
            left += dx;
        }
        ResizeHandle::Move | ResizeHandle::None => {}
    }

    let bounds_left = bounds.x;
    let bounds_right = bounds.right();
    let bounds_top = bounds.y;
    let bounds_bottom = bounds.bottom();
    left = clamp_axis(left, bounds_left, bounds_right);
    right = clamp_axis(right, bounds_left, bounds_right);
    top = clamp_axis(top, bounds_top, bounds_bottom);
    bottom = clamp_axis(bottom, bounds_top, bounds_bottom);

    let x0 = clamp_axis(left.min(right), bounds_left, bounds_right);
    let x1 = clamp_axis(left.max(right), bounds_left, bounds_right);
    let y0 = clamp_axis(top.min(bottom), bounds_top, bounds_bottom);
    let y1 = clamp_axis(top.max(bottom), bounds_top, bounds_bottom);
    let (x, width) = fit_min_span(x0, x1, bounds_left, bounds_right);
    let (y, height) = fit_min_span(y0, y1, bounds_top, bounds_bottom);

    LogicalRect {
        x,
        y,
        width,
        height,
    }
}

/// Clamps `value` into the closed interval spanning `a` and `b`, without panicking when the ends are reversed.
///
/// # Arguments
/// * `value` - Candidate coordinate.
/// * `a` - One end of the allowed interval.
/// * `b` - The other end of the allowed interval.
///
/// # Returns
/// * `f64` - `value` clamped into `min(a, b)..=max(a, b)`. Non-finite inputs are returned unchanged.
///
/// # Errors / Exceptions
/// * None. Infallible. Does not panic when `a > b`.
///
/// # Examples
/// ```ignore
/// let x = clamp_axis(-20.0, 0.0, 1000.0);
/// assert_eq!(x, 0.0);
/// ```
fn clamp_axis(value: f64, a: f64, b: f64) -> f64 {
    if !value.is_finite() || !a.is_finite() || !b.is_finite() {
        return value;
    }
    let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
    value.clamp(lo, hi)
}

/// Builds a span of at least `1.0` from already-clamped edges `start` and `end`.
///
/// When the edges collapse on the far bound, the origin shifts backward so the span stays inside
/// `[lo, hi]` whenever that interval is at least `1.0` wide.
///
/// # Arguments
/// * `start` - Lower edge, already inside the bounds interval.
/// * `end` - Upper edge, already inside the bounds interval.
/// * `lo` - Bounds minimum.
/// * `hi` - Bounds maximum.
///
/// # Returns
/// * `(f64, f64)` - Origin and length. Length is at least `1.0` when the inputs are finite.
///
/// # Errors / Exceptions
/// * None. Infallible.
///
/// # Examples
/// ```ignore
/// let (origin, length) = fit_min_span(1000.0, 1000.0, 0.0, 1000.0);
/// assert_eq!((origin, length), (999.0, 1.0));
/// ```
fn fit_min_span(start: f64, end: f64, lo: f64, hi: f64) -> (f64, f64) {
    if !start.is_finite() || !end.is_finite() || !lo.is_finite() || !hi.is_finite() {
        return (start, (end - start).abs().max(1.0));
    }
    let (lo, hi) = if lo <= hi { (lo, hi) } else { (hi, lo) };
    let mut origin = start.min(end);
    let mut length = (end - start).abs().max(1.0);
    let room = hi - lo;
    if room >= 1.0 && origin + length > hi {
        length = length.min(room);
        origin = (hi - length).max(lo);
    }
    (origin, length)
}

/// Validates that a display DPI scale factor is finite and strictly positive.
///
/// # Arguments
/// * `scale` - Candidate DPI scale factor.
///
/// # Returns
/// * `CoreResult<()>` - `Ok(())` when valid.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidScaleFactor`] if `scale` is NaN, infinite, or `<= 0.0`.
///
/// # Examples
/// ```ignore
/// validate_scale(2.0)?;
/// ```
fn validate_scale(scale: f64) -> CoreResult<()> {
    if !scale.is_finite() || scale <= 0.0 {
        return Err(CoreError::InvalidScaleFactor { scale });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image_buf::RgbaColor;

    #[test]
    fn retina_and_windows_fractional_dpi_math_matches_spec() {
        // macOS Retina 2x secondary display at negative X origin
        let mac_secondary = DisplayGeometry::new(-1440.0, 0.0, 1440.0, 900.0, 2.0);
        let sel = LogicalRect::new(-1340.5, 49.5, 100.0, 50.0);
        let px = logical_to_physical(mac_secondary, sel).expect("valid conversion");
        assert_eq!(px, PhysicalRect::new(199, 99, 200, 100));

        // Windows 125% DPI monitor
        let win_125 = DisplayGeometry::new(1920.0, -200.0, 1536.0, 864.0, 1.25);
        let sel_win = LogicalRect::new(2020.0, -100.0, 200.0, 120.0);
        let px_win = logical_to_physical(win_125, sel_win).expect("valid conversion");
        assert_eq!(px_win, PhysicalRect::new(125, 125, 250, 150));
    }

    #[test]
    fn reverse_drag_normalizes_and_crops_accurately() {
        let display = DisplayGeometry::new(0.0, 0.0, 100.0, 100.0, 2.0);
        let mut fb = RgbaImage::filled(200, 200, RgbaColor::black()).expect("valid");
        let marker = RgbaColor::rgb(255, 64, 32);
        fb.set_pixel(40, 60, marker);

        // Drag bottom-right to top-left (negative width/height)
        let sel = LogicalRect::new(50.0, 60.0, -30.0, -30.0);
        let cropped = crop_display_rgba(&fb, display, sel).expect("crop succeeds");
        assert_eq!((cropped.width(), cropped.height()), (60, 60));
        assert_eq!(cropped.pixel(0, 0), Some(marker));
    }

    #[test]
    fn invalid_scale_and_empty_selection_fail_cleanly() {
        let bad_display = DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 0.0);
        assert!(logical_to_physical(bad_display, LogicalRect::new(0.0, 0.0, 10.0, 10.0)).is_err());

        let ok_display = DisplayGeometry::new(0.0, 0.0, 1920.0, 1080.0, 2.0);
        assert!(logical_to_physical(ok_display, LogicalRect::new(10.0, 10.0, 0.0, 10.0)).is_err());
        assert!(
            logical_to_physical(ok_display, LogicalRect::new(5000.0, 5000.0, 50.0, 50.0)).is_err()
        );
    }

    #[test]
    fn handle_hit_test_and_resize_work_for_all_handles() {
        let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
        let rect = LogicalRect::new(100.0, 100.0, 200.0, 100.0);

        assert_eq!(
            hit_test_selection_handle(rect, 300.0, 200.0, 6.0),
            ResizeHandle::BottomRight
        );
        assert_eq!(
            hit_test_selection_handle(rect, 200.0, 100.0, 6.0),
            ResizeHandle::Top
        );

        let moved = apply_handle_resize(rect, ResizeHandle::Move, 25.0, -10.0, bounds);
        assert_eq!(moved, LogicalRect::new(125.0, 90.0, 200.0, 100.0));

        let shrunk = apply_handle_resize(rect, ResizeHandle::Left, 40.0, 0.0, bounds);
        assert_eq!(shrunk, LogicalRect::new(140.0, 100.0, 160.0, 100.0));
    }

    #[test]
    fn resize_past_monitor_edge_keeps_anchored_edge() {
        let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
        let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);

        let toward_origin =
            apply_handle_resize(rect, ResizeHandle::TopLeft, -500.0, -500.0, bounds);
        assert_eq!(toward_origin, LogicalRect::new(0.0, 0.0, 300.0, 250.0));

        let toward_far =
            apply_handle_resize(rect, ResizeHandle::BottomRight, 5_000.0, 5_000.0, bounds);
        assert_eq!(toward_far, LogicalRect::new(100.0, 100.0, 900.0, 700.0));
    }

    #[test]
    fn resize_across_anchor_still_flips_inside_bounds() {
        let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
        let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);
        let flipped = apply_handle_resize(rect, ResizeHandle::Left, 250.0, 0.0, bounds);
        assert_eq!(flipped, LogicalRect::new(300.0, 100.0, 50.0, 150.0));
    }

    #[test]
    fn resize_collapsed_on_far_edge_stays_inside_bounds() {
        let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
        let rect = LogicalRect::new(999.0, 100.0, 1.0, 150.0);
        let collapsed = apply_handle_resize(rect, ResizeHandle::Left, 50.0, 0.0, bounds);
        assert_eq!(collapsed, LogicalRect::new(999.0, 100.0, 1.0, 150.0));
    }

    #[test]
    fn non_finite_resize_delta_keeps_original_rect() {
        let bounds = LogicalRect::new(0.0, 0.0, 1000.0, 800.0);
        let rect = LogicalRect::new(100.0, 100.0, 200.0, 150.0);
        assert_eq!(
            apply_handle_resize(rect, ResizeHandle::Right, f64::NAN, 10.0, bounds),
            rect
        );
    }
}
