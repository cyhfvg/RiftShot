//! `FastStone` Capture-style multi-image stitching layout, alignment, scaling, queue management, and OOM protection.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::{RgbaColor, RgbaImage};
use crate::stitch_overlap::detect_pair_overlap;

/// Default maximum single-axis output dimension (`16384` pixels).
pub const DEFAULT_STITCH_MAX_DIMENSION: u32 = 16_384;
/// Default maximum output pixel count (`64_000_000` pixels = 64 MP).
pub const DEFAULT_STITCH_MAX_PIXELS: u64 = 64_000_000;
/// Default maximum raw RGBA8 memory footprint (`256 MiB`).
pub const DEFAULT_STITCH_MAX_BYTES: u64 = 256 * 1024 * 1024;

/// Stitching layout direction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StitchDirection {
    /// Stack images top-to-bottom vertically.
    #[default]
    Vertical,
    /// Arrange images left-to-right horizontally.
    Horizontal,
}

/// Cross-axis alignment rule for stitched images of differing sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StitchAlignment {
    /// Left-align in vertical mode, or top-align in horizontal mode.
    Start,
    /// Center along the cross axis.
    #[default]
    Center,
    /// Right-align in vertical mode, or bottom-align in horizontal mode.
    End,
}

/// Optional aspect-ratio-preserving scaling policy applied to images along the cross axis before stitching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(tag = "mode", content = "target", rename_all = "snake_case")]
pub enum ResizeStrategy {
    /// Keep each image at its native pixel dimensions.
    #[default]
    None,
    /// Scale all images to match the largest cross-axis dimension (width in vertical, height in horizontal).
    MatchMax,
    /// Scale all images to match the smallest cross-axis dimension.
    MatchMin,
    /// Scale all images to match the first image's cross-axis dimension.
    MatchFirst,
    /// Scale all images to a fixed cross-axis pixel size (`>= 1`).
    FixedCrossAxis(u32),
}

/// Memory and dimension guardrails evaluated before allocating a stitched output canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StitchMemoryLimits {
    /// Maximum allowed output width in pixels.
    #[serde(default = "default_max_dim")]
    pub max_width: u32,
    /// Maximum allowed output height in pixels.
    #[serde(default = "default_max_dim")]
    pub max_height: u32,
    /// Maximum allowed total output pixel count (`width * height`).
    #[serde(default = "default_max_pixels")]
    pub max_pixels: u64,
    /// Maximum allowed raw RGBA8 byte footprint (`width * height * 4`).
    #[serde(default = "default_max_bytes")]
    pub max_bytes: u64,
}

/// Default single-axis limit helper for serde.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `u32` - [`DEFAULT_STITCH_MAX_DIMENSION`].
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_max_dim(), 16_384);
/// ```
const fn default_max_dim() -> u32 {
    DEFAULT_STITCH_MAX_DIMENSION
}

/// Default pixel limit helper for serde.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `u64` - [`DEFAULT_STITCH_MAX_PIXELS`].
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_max_pixels(), 64_000_000);
/// ```
const fn default_max_pixels() -> u64 {
    DEFAULT_STITCH_MAX_PIXELS
}

/// Default byte limit helper for serde.
///
/// # Arguments
/// * None.
///
/// # Returns
/// * `u64` - [`DEFAULT_STITCH_MAX_BYTES`].
///
/// # Errors / Exceptions
/// * None. Constant helper.
///
/// # Examples
/// ```ignore
/// assert_eq!(default_max_bytes(), 256 * 1024 * 1024);
/// ```
const fn default_max_bytes() -> u64 {
    DEFAULT_STITCH_MAX_BYTES
}

impl Default for StitchMemoryLimits {
    /// Returns the default `RiftShot` stitch safety limits (`16384` max axis, `64 MP`, `256 MiB`).
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`StitchMemoryLimits`] - Default safety thresholds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::StitchMemoryLimits;
    ///
    /// let limits = StitchMemoryLimits::default();
    /// assert_eq!(limits.max_width, 16_384);
    /// ```
    fn default() -> Self {
        Self {
            max_width: DEFAULT_STITCH_MAX_DIMENSION,
            max_height: DEFAULT_STITCH_MAX_DIMENSION,
            max_pixels: DEFAULT_STITCH_MAX_PIXELS,
            max_bytes: DEFAULT_STITCH_MAX_BYTES,
        }
    }
}

/// Trims rows shared between consecutive vertically stacked screenshots.
///
/// Feeds each adjacent pair through [`crate::stitch_overlap::detect_pair_overlap`] and drops the
/// duplicated top rows of the later image, so a scroll-capture sequence stitches without the
/// repeated band. Pairs whose widths differ or that share fewer than eight rows are left intact.
///
/// # Arguments
/// * `images` - Owned screenshots in scroll order; later entries are trimmed in place.
///
/// # Returns
/// * `usize` - Total number of rows removed across all images.
///
/// # Errors / Exceptions
/// * None. Images that cannot be re-sliced keep their original pixels.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::trim_overlaps;
///
/// let top = RgbaImage::filled(10, 20, RgbaColor::white()).unwrap();
/// let bottom = RgbaImage::filled(10, 20, RgbaColor::black()).unwrap();
/// let mut images = vec![top, bottom];
/// assert_eq!(trim_overlaps(&mut images), 0);
/// assert_eq!(images.len(), 2);
/// ```
pub fn trim_overlaps(images: &mut [RgbaImage]) -> usize {
    let mut removed = 0usize;
    for index in 1..images.len() {
        let Some(seam) = detect_pair_overlap(&images[index - 1], &images[index], 8) else {
            continue;
        };
        let width = images[index].width() as usize;
        let height = images[index].height();
        let trimmed = seam.overlap_px.min(height.saturating_sub(2));
        if trimmed == 0 {
            continue;
        }
        let bytes = images[index].as_bytes();
        let start = trimmed as usize * width * 4;
        let data = bytes[start..].to_vec();
        if let Ok(cropped) = RgbaImage::new(images[index].width(), height - trimmed, data) {
            images[index] = cropped;
            removed += trimmed as usize;
        }
    }
    removed
}

/// Complete layout and styling configuration for multi-image stitching.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StitchConfig {
    /// Vertical or horizontal stitching axis.
    #[serde(default)]
    pub direction: StitchDirection,
    /// Cross-axis alignment (`start`, `center`, `end`).
    #[serde(default)]
    pub alignment: StitchAlignment,
    /// Spacing between consecutive images in pixels.
    #[serde(default)]
    pub gap: u32,
    /// Outer margin around the entire canvas in pixels.
    #[serde(default)]
    pub padding: u32,
    /// Background fill color (transparent, white, dark gray, or custom).
    #[serde(default = "RgbaColor::white")]
    pub background: RgbaColor,
    /// Optional aspect-ratio-preserving cross-axis resize strategy.
    #[serde(default)]
    pub resize_strategy: ResizeStrategy,
    /// Pre-allocation dimension and memory guardrails.
    #[serde(default)]
    pub limits: StitchMemoryLimits,
}

impl Default for StitchConfig {
    /// Returns default vertical centered stitching with 0 gap, 0 padding, and white background.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`StitchConfig`] - Default stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::{StitchConfig, StitchDirection};
    ///
    /// let cfg = StitchConfig::default();
    /// assert_eq!(cfg.direction, StitchDirection::Vertical);
    /// ```
    fn default() -> Self {
        Self {
            direction: StitchDirection::Vertical,
            alignment: StitchAlignment::Center,
            gap: 0,
            padding: 0,
            background: RgbaColor::white(),
            resize_strategy: ResizeStrategy::None,
            limits: StitchMemoryLimits::default(),
        }
    }
}

/// Computed placement rectangle of a single source image inside the stitched canvas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct StitchPlacement {
    /// Zero-based index into the input image slice.
    pub index: usize,
    /// Destination top-left X coordinate on the stitched canvas.
    pub x: u32,
    /// Destination top-left Y coordinate on the stitched canvas.
    pub y: u32,
    /// Target width after applying [`ResizeStrategy`].
    pub width: u32,
    /// Target height after applying [`ResizeStrategy`].
    pub height: u32,
}

/// Pre-allocation layout plan and memory footprint estimate for a stitch operation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StitchPlan {
    /// Final stitched canvas width in pixels.
    pub output_width: u32,
    /// Final stitched canvas height in pixels.
    pub output_height: u32,
    /// Estimated raw RGBA8 memory footprint (`output_width * output_height * 4`).
    pub estimated_bytes: u64,
    /// Placement coordinates and scaled dimensions for each input image.
    pub placements: Vec<StitchPlacement>,
}

/// Computes the exact layout plan and enforces memory limits without allocating any image buffer.
///
/// # Arguments
/// * `dimensions` - Slice of `(width, height)` pixel dimensions for each input image in order.
/// * `config` - Stitching direction, alignment, spacing, scaling strategy, and safety limits.
///
/// # Returns
/// * `CoreResult<StitchPlan>` - Validated canvas dimensions, byte estimate, and per-image placements.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] if `dimensions` is empty.
/// * Returns [`CoreError::InvalidDimensions`] if any input dimension or fixed resize target is zero.
/// * Returns [`CoreError::StitchMemoryLimitExceeded`] if estimated dimensions, pixel count, or raw RGBA bytes
///   exceed `config.limits` (or overflow `u32`/`u64`).
///
/// # Examples
/// ```
/// use riftshot_core::stitch::{StitchAlignment, StitchConfig, StitchDirection, plan_stitch};
///
/// let cfg = StitchConfig {
///     direction: StitchDirection::Vertical,
///     alignment: StitchAlignment::Center,
///     gap: 10,
///     padding: 20,
///     ..StitchConfig::default()
/// };
/// let plan = plan_stitch(&[(200, 100), (100, 50)], &cfg).unwrap();
/// assert_eq!((plan.output_width, plan.output_height), (240, 200));
/// assert_eq!(plan.placements[1].x, 70);
/// assert_eq!(plan.placements[1].y, 130);
/// ```
pub fn plan_stitch(dimensions: &[(u32, u32)], config: &StitchConfig) -> CoreResult<StitchPlan> {
    if dimensions.is_empty() {
        return Err(CoreError::EmptyStitchInput);
    }
    for &(w, h) in dimensions {
        if w == 0 || h == 0 {
            return Err(CoreError::InvalidDimensions {
                width: w,
                height: h,
            });
        }
    }

    let scaled = compute_scaled_dimensions(dimensions, config.direction, config.resize_strategy)?;

    let mut content_w: u64 = 0;
    let mut content_h: u64 = 0;
    let gap = u64::from(config.gap);
    let pad = u64::from(config.padding);

    match config.direction {
        StitchDirection::Vertical => {
            for (i, &(w, h)) in scaled.iter().enumerate() {
                content_w = content_w.max(u64::from(w));
                content_h = content_h.saturating_add(u64::from(h));
                if i > 0 {
                    content_h = content_h.saturating_add(gap);
                }
            }
        }
        StitchDirection::Horizontal => {
            for (i, &(w, h)) in scaled.iter().enumerate() {
                content_h = content_h.max(u64::from(h));
                content_w = content_w.saturating_add(u64::from(w));
                if i > 0 {
                    content_w = content_w.saturating_add(gap);
                }
            }
        }
    }

    let max_dim = config.limits.max_width.min(config.limits.max_height);
    let overflow = || CoreError::StitchMemoryLimitExceeded {
        estimated_width: u32::MAX,
        estimated_height: u32::MAX,
        estimated_bytes: u64::MAX,
        max_bytes: config.limits.max_bytes,
        max_dimension: max_dim,
    };
    let pad2 = pad.checked_mul(2).ok_or_else(overflow)?;
    let total_w = content_w.checked_add(pad2).ok_or_else(overflow)?;
    let total_h = content_h.checked_add(pad2).ok_or_else(overflow)?;
    let pixels = total_w.checked_mul(total_h).ok_or_else(overflow)?;
    let bytes = pixels.checked_mul(4).ok_or_else(overflow)?;

    if total_w > u64::from(config.limits.max_width)
        || total_h > u64::from(config.limits.max_height)
        || pixels > config.limits.max_pixels
        || bytes > config.limits.max_bytes
    {
        return Err(CoreError::StitchMemoryLimitExceeded {
            estimated_width: total_w.min(u64::from(u32::MAX)) as u32,
            estimated_height: total_h.min(u64::from(u32::MAX)) as u32,
            estimated_bytes: bytes,
            max_bytes: config.limits.max_bytes,
            max_dimension: max_dim,
        });
    }

    let output_width =
        u32::try_from(total_w).map_err(|_| CoreError::StitchMemoryLimitExceeded {
            estimated_width: u32::MAX,
            estimated_height: total_h.min(u64::from(u32::MAX)) as u32,
            estimated_bytes: bytes,
            max_bytes: config.limits.max_bytes,
            max_dimension: max_dim,
        })?;
    let output_height =
        u32::try_from(total_h).map_err(|_| CoreError::StitchMemoryLimitExceeded {
            estimated_width: output_width,
            estimated_height: u32::MAX,
            estimated_bytes: bytes,
            max_bytes: config.limits.max_bytes,
            max_dimension: max_dim,
        })?;

    let mut placements = Vec::with_capacity(scaled.len());
    let mut cursor = config.padding;
    let content_w_u32 = content_w as u32;
    let content_h_u32 = content_h as u32;

    for (index, &(w, h)) in scaled.iter().enumerate() {
        let (x, y) = match config.direction {
            StitchDirection::Vertical => {
                let x_off = align_offset(content_w_u32, w, config.alignment);
                let pos = (config.padding + x_off, cursor);
                cursor = cursor.saturating_add(h).saturating_add(config.gap);
                pos
            }
            StitchDirection::Horizontal => {
                let y_off = align_offset(content_h_u32, h, config.alignment);
                let pos = (cursor, config.padding + y_off);
                cursor = cursor.saturating_add(w).saturating_add(config.gap);
                pos
            }
        };
        placements.push(StitchPlacement {
            index,
            x,
            y,
            width: w,
            height: h,
        });
    }

    Ok(StitchPlan {
        output_width,
        output_height,
        estimated_bytes: bytes,
        placements,
    })
}

/// Stitches a slice of [`RgbaImage`] references into a single composited [`RgbaImage`].
///
/// Validates [`StitchMemoryLimits`] via [`plan_stitch`] before allocating the destination buffer.
///
/// # Arguments
/// * `images` - Ordered slice of source image references to stitch.
/// * `config` - Stitching parameters, background color, alignment, scaling, and memory limits.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Stitched RGBA8 image.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] if `images` is empty.
/// * Returns [`CoreError::StitchMemoryLimitExceeded`] if estimated output exceeds safety limits.
/// * Returns [`CoreError::InvalidDimensions`] if resizing parameters are invalid.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::{StitchConfig, StitchDirection, stitch_images};
///
/// let a = RgbaImage::filled(10, 20, RgbaColor::rgb(255, 0, 0)).unwrap();
/// let b = RgbaImage::filled(10, 30, RgbaColor::rgb(0, 0, 255)).unwrap();
/// let out = stitch_images(&[&a, &b], &StitchConfig {
///     direction: StitchDirection::Vertical,
///     gap: 4,
///     ..StitchConfig::default()
/// }).unwrap();
/// assert_eq!((out.width(), out.height()), (10, 54));
/// assert_eq!(out.pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
/// assert_eq!(out.pixel(0, 24), Some(RgbaColor::rgb(0, 0, 255)));
/// ```
pub fn stitch_images(images: &[&RgbaImage], config: &StitchConfig) -> CoreResult<RgbaImage> {
    let dims: Vec<(u32, u32)> = images
        .iter()
        .map(|img| (img.width(), img.height()))
        .collect();
    let plan = plan_stitch(&dims, config)?;

    let mut canvas = RgbaImage::filled(plan.output_width, plan.output_height, config.background)?;
    for placement in &plan.placements {
        let src = images[placement.index];
        if src.width() == placement.width && src.height() == placement.height {
            canvas.blit_over(src, placement.x, placement.y);
        } else {
            let resized = src.resize_bilinear(placement.width, placement.height)?;
            canvas.blit_over(&resized, placement.x, placement.y);
        }
    }
    Ok(canvas)
}

/// Stateful queue of images prepared for multi-screenshot stitching (add, reorder, delete, clear, live estimate).
#[derive(Debug, Clone, Default)]
pub struct StitchQueue {
    items: Vec<RgbaImage>,
}

impl StitchQueue {
    /// Creates an empty [`StitchQueue`].
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`StitchQueue`] - Empty queue.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let queue = StitchQueue::new();
    /// assert!(queue.is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self { items: Vec::new() }
    }

    /// Appends an image to the end of the stitch queue.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable queue.
    /// * `image` - Image to append.
    ///
    /// # Returns
    /// * `usize` - Zero-based index of the inserted image.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible append.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// assert_eq!(q.push(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap()), 0);
    /// ```
    pub fn push(&mut self, image: RgbaImage) -> usize {
        let idx = self.items.len();
        self.items.push(image);
        idx
    }

    /// Removes and returns the image at `index`, if present.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable queue.
    /// * `index` - Zero-based item index.
    ///
    /// # Returns
    /// * `Option<RgbaImage>` - Removed image, or `None` if `index` is out of range.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds indices return `None`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(4, 4, RgbaColor::white()).unwrap());
    /// assert!(q.remove(0).is_some());
    /// assert!(q.is_empty());
    /// ```
    pub fn remove(&mut self, index: usize) -> Option<RgbaImage> {
        if index < self.items.len() {
            Some(self.items.remove(index))
        } else {
            None
        }
    }

    /// Moves the image at `index` one slot toward the beginning of the queue.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable queue.
    /// * `index` - Zero-based index of the item to move up.
    ///
    /// # Returns
    /// * `bool` - `true` if the item moved; `false` if already at index `0` or out of bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible check.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(10, 10, RgbaColor::black()).unwrap());
    /// q.push(RgbaImage::filled(20, 20, RgbaColor::white()).unwrap());
    /// assert!(q.move_up(1));
    /// assert_eq!(q.dimensions(), vec![(20, 20), (10, 10)]);
    /// ```
    pub fn move_up(&mut self, index: usize) -> bool {
        if index > 0 && index < self.items.len() {
            self.items.swap(index, index - 1);
            true
        } else {
            false
        }
    }

    /// Moves the image at `index` one slot toward the end of the queue.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable queue.
    /// * `index` - Zero-based index of the item to move down.
    ///
    /// # Returns
    /// * `bool` - `true` if the item moved; `false` if already last or out of bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible check.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(10, 10, RgbaColor::black()).unwrap());
    /// q.push(RgbaImage::filled(20, 20, RgbaColor::white()).unwrap());
    /// assert!(q.move_down(0));
    /// assert_eq!(q.dimensions(), vec![(20, 20), (10, 10)]);
    /// ```
    pub fn move_down(&mut self, index: usize) -> bool {
        if index + 1 < self.items.len() {
            self.items.swap(index, index + 1);
            true
        } else {
            false
        }
    }

    /// Moves an item from index `from` to index `to` (drag-and-drop reorder).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable queue.
    /// * `from` - Source index.
    /// * `to` - Target index.
    ///
    /// # Returns
    /// * `bool` - `true` when both indices are valid and an item was reordered.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds indices return `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(1, 1, RgbaColor::black()).unwrap());
    /// q.push(RgbaImage::filled(2, 2, RgbaColor::black()).unwrap());
    /// q.push(RgbaImage::filled(3, 3, RgbaColor::black()).unwrap());
    /// assert!(q.reorder(2, 0));
    /// assert_eq!(q.dimensions(), vec![(3, 3), (1, 1), (2, 2)]);
    /// ```
    pub fn reorder(&mut self, from: usize, to: usize) -> bool {
        if from >= self.items.len() || to >= self.items.len() || from == to {
            return false;
        }
        let item = self.items.remove(from);
        self.items.insert(to, item);
        true
    }

    /// Removes all images from the queue.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable queue.
    ///
    /// # Returns
    /// * `()` - Empties the queue.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible clear.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// q.clear();
    /// assert!(q.is_empty());
    /// ```
    pub fn clear(&mut self) {
        self.items.clear();
    }

    /// Returns the number of queued images.
    ///
    /// # Arguments
    /// * `&self` - Queue reference.
    ///
    /// # Returns
    /// * `usize` - Image count.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// assert_eq!(StitchQueue::new().len(), 0);
    /// ```
    #[must_use]
    pub fn len(&self) -> usize {
        self.items.len()
    }

    /// Returns whether the queue contains zero images.
    ///
    /// # Arguments
    /// * `&self` - Queue reference.
    ///
    /// # Returns
    /// * `bool` - `true` when empty.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// assert!(StitchQueue::new().is_empty());
    /// ```
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    /// Borrows every queued image in order.
    ///
    /// # Arguments
    /// * `&self` - Queue reference.
    ///
    /// # Returns
    /// * `&[RgbaImage]` - Queued images in stitch order.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut queue = StitchQueue::new();
    /// queue.push(RgbaImage::filled(4, 4, RgbaColor::white()).unwrap());
    /// assert_eq!(queue.images().len(), 1);
    /// ```
    #[must_use]
    pub fn images(&self) -> &[RgbaImage] {
        &self.items
    }

    /// Returns `(width, height)` tuples for all queued images in order.
    ///
    /// # Arguments
    /// * `&self` - Queue reference.
    ///
    /// # Returns
    /// * `Vec<(u32, u32)>` - Dimensions of each queued image.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible projection.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::StitchQueue;
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(12, 8, RgbaColor::white()).unwrap());
    /// assert_eq!(q.dimensions(), vec![(12, 8)]);
    /// ```
    #[must_use]
    pub fn dimensions(&self) -> Vec<(u32, u32)> {
        self.items.iter().map(|i| (i.width(), i.height())).collect()
    }

    /// Estimates output dimensions and memory usage for the current queue under `config`.
    ///
    /// # Arguments
    /// * `&self` - Queue reference.
    /// * `config` - Stitching configuration and memory limits.
    ///
    /// # Returns
    /// * `CoreResult<StitchPlan>` - Validated stitch layout plan.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::EmptyStitchInput`] or [`CoreError::StitchMemoryLimitExceeded`] when applicable.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::{StitchConfig, StitchQueue};
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(100, 50, RgbaColor::white()).unwrap());
    /// let plan = q.estimate(&StitchConfig::default()).unwrap();
    /// assert_eq!((plan.output_width, plan.output_height), (100, 50));
    /// ```
    pub fn estimate(&self, config: &StitchConfig) -> CoreResult<StitchPlan> {
        plan_stitch(&self.dimensions(), config)
    }

    /// Renders all queued images into a single stitched [`RgbaImage`].
    ///
    /// # Arguments
    /// * `&self` - Queue reference.
    /// * `config` - Stitching configuration and memory limits.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Stitched RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::EmptyStitchInput`] or [`CoreError::StitchMemoryLimitExceeded`] when applicable.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::{StitchConfig, StitchQueue};
    ///
    /// let mut q = StitchQueue::new();
    /// q.push(RgbaImage::filled(20, 10, RgbaColor::white()).unwrap());
    /// q.push(RgbaImage::filled(20, 15, RgbaColor::black()).unwrap());
    /// let out = q.render(&StitchConfig::default()).unwrap();
    /// assert_eq!((out.width(), out.height()), (20, 25));
    /// ```
    pub fn render(&self, config: &StitchConfig) -> CoreResult<RgbaImage> {
        let refs: Vec<&RgbaImage> = self.items.iter().collect();
        stitch_images(&refs, config)
    }
}

/// Computes target `(width, height)` for each input image after applying [`ResizeStrategy`].
///
/// # Arguments
/// * `dimensions` - Original `(width, height)` list.
/// * `direction` - Stitching axis determining which axis is the cross axis.
/// * `strategy` - Cross-axis scaling policy.
///
/// # Returns
/// * `CoreResult<Vec<(u32, u32)>>` - Target dimensions preserving aspect ratio.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidDimensions`] if `FixedCrossAxis(0)` is requested.
///
/// # Examples
/// ```ignore
/// let scaled = compute_scaled_dimensions(&[(100, 50), (200, 100)], StitchDirection::Vertical, ResizeStrategy::MatchMax)?;
/// assert_eq!(scaled, vec![(200, 100), (200, 100)]);
/// ```
fn compute_scaled_dimensions(
    dimensions: &[(u32, u32)],
    direction: StitchDirection,
    strategy: ResizeStrategy,
) -> CoreResult<Vec<(u32, u32)>> {
    let cross_target: Option<u32> = match strategy {
        ResizeStrategy::None => None,
        ResizeStrategy::MatchMax => dimensions
            .iter()
            .map(|&(w, h)| match direction {
                StitchDirection::Vertical => w,
                StitchDirection::Horizontal => h,
            })
            .max(),
        ResizeStrategy::MatchMin => dimensions
            .iter()
            .map(|&(w, h)| match direction {
                StitchDirection::Vertical => w,
                StitchDirection::Horizontal => h,
            })
            .min(),
        ResizeStrategy::MatchFirst => dimensions.first().map(|&(w, h)| match direction {
            StitchDirection::Vertical => w,
            StitchDirection::Horizontal => h,
        }),
        ResizeStrategy::FixedCrossAxis(0) => {
            return Err(CoreError::InvalidDimensions {
                width: 0,
                height: 0,
            });
        }
        ResizeStrategy::FixedCrossAxis(t) => Some(t),
    };

    let Some(target) = cross_target else {
        return Ok(dimensions.to_vec());
    };

    let mut out = Vec::with_capacity(dimensions.len());
    for &(w, h) in dimensions {
        let pair = match direction {
            StitchDirection::Vertical => {
                let new_h = ((f64::from(h) * f64::from(target)) / f64::from(w))
                    .round()
                    .clamp(1.0, f64::from(u32::MAX)) as u32;
                (target, new_h)
            }
            StitchDirection::Horizontal => {
                let new_w = ((f64::from(w) * f64::from(target)) / f64::from(h))
                    .round()
                    .clamp(1.0, f64::from(u32::MAX)) as u32;
                (new_w, target)
            }
        };
        out.push(pair);
    }
    Ok(out)
}

/// Computes the cross-axis pixel offset for `item_extent` inside `container_extent`.
///
/// # Arguments
/// * `container_extent` - Available cross-axis span in pixels.
/// * `item_extent` - Item cross-axis span in pixels (`<= container_extent`).
/// * `alignment` - Desired [`StitchAlignment`].
///
/// # Returns
/// * `u32` - Pixel offset from the container's leading edge.
///
/// # Errors / Exceptions
/// * None. Saturates cleanly if `item_extent > container_extent`.
///
/// # Examples
/// ```ignore
/// assert_eq!(align_offset(200, 100, StitchAlignment::Center), 50);
/// ```
fn align_offset(container_extent: u32, item_extent: u32, alignment: StitchAlignment) -> u32 {
    let slack = container_extent.saturating_sub(item_extent);
    match alignment {
        StitchAlignment::Start => 0,
        StitchAlignment::Center => slack / 2,
        StitchAlignment::End => slack,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn memory_limit_guard_blocks_oversized_canvas_before_allocation() {
        let cfg = StitchConfig {
            direction: StitchDirection::Vertical,
            limits: StitchMemoryLimits {
                max_width: 4096,
                max_height: 4096,
                max_pixels: 8_000_000,
                max_bytes: 32 * 1024 * 1024,
            },
            ..StitchConfig::default()
        };
        let err = plan_stitch(&[(3000, 3000), (3000, 3000)], &cfg).expect_err("must reject OOM");
        assert!(matches!(err, CoreError::StitchMemoryLimitExceeded { .. }));
    }

    #[test]
    fn horizontal_alignment_and_resize_strategy_work() {
        let a = RgbaImage::filled(100, 50, RgbaColor::rgb(255, 0, 0)).expect("valid");
        let b = RgbaImage::filled(60, 100, RgbaColor::rgb(0, 255, 0)).expect("valid");

        // MatchMax in horizontal mode scales image `a` height 50->100 (width 100->200)
        let cfg = StitchConfig {
            direction: StitchDirection::Horizontal,
            alignment: StitchAlignment::End,
            gap: 10,
            padding: 5,
            background: RgbaColor::dark_gray(),
            resize_strategy: ResizeStrategy::MatchMax,
            limits: StitchMemoryLimits::default(),
        };
        let stitched = stitch_images(&[&a, &b], &cfg).expect("stitch ok");
        assert_eq!(
            (stitched.width(), stitched.height()),
            (200 + 60 + 10 + 10, 100 + 10)
        );
        // Outer padding is dark gray
        assert_eq!(stitched.pixel(0, 0), Some(RgbaColor::dark_gray()));
        // First image starts at (5, 5)
        assert_eq!(stitched.pixel(5, 5), Some(RgbaColor::rgb(255, 0, 0)));
        // Gap between images at x = 205..215
        assert_eq!(stitched.pixel(207, 50), Some(RgbaColor::dark_gray()));
        // Second image starts at (215, 5)
        assert_eq!(stitched.pixel(215, 5), Some(RgbaColor::rgb(0, 255, 0)));
    }
    #[test]
    fn pixel_product_overflow_is_rejected_even_when_limits_are_unbounded() {
        let cfg = StitchConfig {
            limits: StitchMemoryLimits {
                max_width: u32::MAX,
                max_height: u32::MAX,
                max_pixels: u64::MAX,
                max_bytes: u64::MAX,
            },
            ..StitchConfig::default()
        };
        let err = plan_stitch(&[(1 << 31, 1 << 31)], &cfg).expect_err("overflow");
        assert!(matches!(err, CoreError::StitchMemoryLimitExceeded { .. }));
    }
}
