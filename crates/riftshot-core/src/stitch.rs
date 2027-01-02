//! `FastStone` Capture-style multi-image stitching layout, alignment, scaling, queue management, and OOM protection.

use serde::{Deserialize, Serialize};

use crate::error::{CoreError, CoreResult};
use crate::image_buf::{RgbaColor, RgbaImage};
pub use crate::stitch_overlap::trim_overlaps;
use crate::stitch_overlap::{StitchOverlapMode, detect_pair_overlap};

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
    /// Overlap policy applied by [`stitch_owned_images`] (`off` keeps every pixel).
    #[serde(default)]
    pub overlap_mode: StitchOverlapMode,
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
            overlap_mode: StitchOverlapMode::Off,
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
pub use crate::stitch_queue::StitchQueue;

/// Stitches owned images, trimming shared rows first when `config.overlap_mode` is `Auto`.
///
/// Use this entry point when the caller already owns the screenshots (stitcher queues, C ABI
/// slices); the borrowed [`stitch_images`] entry point cannot trim in place.
///
/// # Arguments
/// * `images` - Owned screenshots in stitch order.
/// * `config` - Direction, spacing, styling, limits, and overlap policy.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Stitched canvas at full resolution.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] when `images` is empty and
///   [`CoreError::StitchMemoryLimitExceeded`] when the plan exceeds `config.limits`.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::{StitchConfig, stitch_owned_images};
///
/// let images = vec![
///     RgbaImage::filled(20, 10, RgbaColor::white()).unwrap(),
///     RgbaImage::filled(20, 10, RgbaColor::black()).unwrap(),
/// ];
/// let out = stitch_owned_images(images, &StitchConfig::default()).unwrap();
/// assert_eq!(out.height(), 20);
/// ```
pub fn stitch_owned_images(
    mut images: Vec<RgbaImage>,
    config: &StitchConfig,
) -> CoreResult<RgbaImage> {
    if config.direction == StitchDirection::Vertical
        && config.overlap_mode == StitchOverlapMode::Auto
    {
        let _ = trim_overlaps(&mut images);
    }
    let refs: Vec<&RgbaImage> = images.iter().collect();
    stitch_images(&refs, config)
}

/// Overlap-trimmed source pixels that can be restitched after gap, padding, or other layout edits.
#[derive(Debug, Clone)]
pub struct PreparedStitchImages {
    images: Vec<RgbaImage>,
    trim_rows: u32,
    direction: StitchDirection,
    overlap_mode: StitchOverlapMode,
}

impl PreparedStitchImages {
    /// Borrows the prepared source images in stitch order.
    ///
    /// # Arguments
    /// * `&self` - Prepared pixel cache.
    ///
    /// # Returns
    /// * `&[RgbaImage]` - Images after any Auto overlap trim.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::prepare_stitch_images;
    /// use riftshot_core::stitch::StitchDirection;
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    ///
    /// let images = [RgbaImage::filled(8, 8, RgbaColor::white()).unwrap()];
    /// let prepared = prepare_stitch_images(&images, StitchDirection::Vertical, StitchOverlapMode::Off);
    /// assert_eq!(prepared.images().len(), 1);
    /// ```
    #[must_use]
    pub fn images(&self) -> &[RgbaImage] {
        &self.images
    }

    /// Returns how many rows Auto overlap removed while preparing these pixels.
    ///
    /// # Arguments
    /// * `&self` - Prepared pixel cache.
    ///
    /// # Returns
    /// * `u32` - Trimmed row count (`0` when overlap is off or no seam matched).
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::prepare_stitch_images;
    /// use riftshot_core::stitch::StitchDirection;
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    ///
    /// let images = [RgbaImage::filled(8, 8, RgbaColor::white()).unwrap()];
    /// let prepared = prepare_stitch_images(&images, StitchDirection::Vertical, StitchOverlapMode::Off);
    /// assert_eq!(prepared.trim_rows(), 0);
    /// ```
    #[must_use]
    pub const fn trim_rows(&self) -> u32 {
        self.trim_rows
    }

    /// Returns whether this cache was built for `direction` and `overlap_mode`.
    ///
    /// # Arguments
    /// * `&self` - Prepared pixel cache.
    /// * `direction` - Current stitch axis.
    /// * `overlap_mode` - Current overlap policy.
    ///
    /// # Returns
    /// * `bool` - `true` when the cache can be reused without another overlap detect.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_core::stitch::prepare_stitch_images;
    /// use riftshot_core::stitch::StitchDirection;
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    ///
    /// let images = [RgbaImage::filled(8, 8, RgbaColor::white()).unwrap()];
    /// let prepared = prepare_stitch_images(&images, StitchDirection::Vertical, StitchOverlapMode::Off);
    /// assert!(prepared.matches(StitchDirection::Vertical, StitchOverlapMode::Off));
    /// ```
    #[must_use]
    pub fn matches(&self, direction: StitchDirection, overlap_mode: StitchOverlapMode) -> bool {
        self.direction == direction && self.overlap_mode == overlap_mode
    }
}

/// Copies queue pixels and applies Auto overlap trim when the axis and policy require it.
///
/// Layout-only edits such as gap or padding can reuse the returned pixels and skip a second
/// overlap detect. Rebuild when the queue, direction, or overlap mode changes.
///
/// # Arguments
/// * `images` - Screenshots in stitch order.
/// * `direction` - Vertical or horizontal stitch axis. Auto trim applies only to vertical stitches.
/// * `overlap_mode` - `Off` keeps every pixel; `Auto` trims shared rows.
///
/// # Returns
/// * [`PreparedStitchImages`] - Cached source pixels ready for layout estimate and stitch.
///
/// # Errors / Exceptions
/// * None. Images that cannot be trimmed keep their original pixels.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::prepare_stitch_images;
/// use riftshot_core::stitch::StitchDirection;
/// use riftshot_core::stitch_overlap::StitchOverlapMode;
///
/// let images = [
///     RgbaImage::filled(12, 10, RgbaColor::white()).unwrap(),
///     RgbaImage::filled(12, 10, RgbaColor::black()).unwrap(),
/// ];
/// let prepared = prepare_stitch_images(&images, StitchDirection::Vertical, StitchOverlapMode::Off);
/// assert_eq!(prepared.trim_rows(), 0);
/// ```
#[must_use]
pub fn prepare_stitch_images(
    images: &[RgbaImage],
    direction: StitchDirection,
    overlap_mode: StitchOverlapMode,
) -> PreparedStitchImages {
    let mut prepared = images.to_vec();
    let trim_rows = if direction == StitchDirection::Vertical
        && overlap_mode == StitchOverlapMode::Auto
        && prepared.len() >= 2
    {
        u32::try_from(trim_overlaps(&mut prepared)).unwrap_or(u32::MAX)
    } else {
        0
    };
    PreparedStitchImages {
        images: prepared,
        trim_rows,
        direction,
        overlap_mode,
    }
}

/// Builds a layout config that composites already-trimmed pixels without running overlap again.
///
/// # Arguments
/// * `config` - Caller layout, spacing, background, resize, and limits.
///
/// # Returns
/// * [`StitchConfig`] - Same layout fields with overlap forced to [`StitchOverlapMode::Off`].
///
/// # Errors / Exceptions
/// * None. Infallible helper.
///
/// # Examples
/// ```ignore
/// let layout = layout_config_without_overlap(&cfg);
/// ```
fn layout_config_without_overlap(config: &StitchConfig) -> StitchConfig {
    StitchConfig {
        overlap_mode: StitchOverlapMode::Off,
        ..*config
    }
}

/// Estimates a stitch plan from previously prepared overlap-trimmed pixels.
///
/// # Arguments
/// * `prepared` - Cache produced by [`prepare_stitch_images`].
/// * `config` - Current layout, spacing, styling, and limits. Overlap is ignored because trim already ran.
///
/// # Returns
/// * `CoreResult<StitchPlan>` - Output size, placements, and memory estimate.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] when `prepared` is empty and
///   [`CoreError::StitchMemoryLimitExceeded`] when the plan exceeds `config.limits`.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::{StitchConfig, StitchDirection, estimate_prepared_images, prepare_stitch_images};
/// use riftshot_core::stitch_overlap::StitchOverlapMode;
///
/// let images = [RgbaImage::filled(20, 10, RgbaColor::white()).unwrap()];
/// let prepared = prepare_stitch_images(&images, StitchDirection::Vertical, StitchOverlapMode::Off);
/// let plan = estimate_prepared_images(&prepared, &StitchConfig::default()).unwrap();
/// assert_eq!((plan.output_width, plan.output_height), (20, 10));
/// ```
pub fn estimate_prepared_images(
    prepared: &PreparedStitchImages,
    config: &StitchConfig,
) -> CoreResult<StitchPlan> {
    let dims: Vec<(u32, u32)> = prepared
        .images
        .iter()
        .map(|image| (image.width(), image.height()))
        .collect();
    plan_stitch(&dims, &layout_config_without_overlap(config))
}

/// Stitches previously prepared overlap-trimmed pixels with the current layout controls.
///
/// # Arguments
/// * `prepared` - Cache produced by [`prepare_stitch_images`].
/// * `config` - Current layout, spacing, styling, and limits. Overlap is ignored because trim already ran.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Stitched canvas at full resolution.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] when `prepared` is empty and
///   [`CoreError::StitchMemoryLimitExceeded`] when the plan exceeds `config.limits`.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::{StitchConfig, StitchDirection, prepare_stitch_images, stitch_prepared_images};
/// use riftshot_core::stitch_overlap::StitchOverlapMode;
///
/// let images = [
///     RgbaImage::filled(20, 10, RgbaColor::white()).unwrap(),
///     RgbaImage::filled(20, 10, RgbaColor::black()).unwrap(),
/// ];
/// let prepared = prepare_stitch_images(&images, StitchDirection::Vertical, StitchOverlapMode::Off);
/// let out = stitch_prepared_images(&prepared, &StitchConfig { gap: 4, ..StitchConfig::default() }).unwrap();
/// assert_eq!(out.height(), 24);
/// ```
pub fn stitch_prepared_images(
    prepared: &PreparedStitchImages,
    config: &StitchConfig,
) -> CoreResult<RgbaImage> {
    let refs: Vec<&RgbaImage> = prepared.images.iter().collect();
    stitch_images(&refs, &layout_config_without_overlap(config))
}

/// Estimates a stitch plan from image pixels, trimming shared rows first when overlap is `Auto`.
///
/// Dimension-only [`plan_stitch`] cannot see shared rows. Callers that already have the
/// screenshots should use this so Auto overlap does not overstate height or memory.
///
/// # Arguments
/// * `images` - Screenshots in stitch order.
/// * `config` - Direction, spacing, styling, limits, and overlap policy.
///
/// # Returns
/// * `CoreResult<StitchPlan>` - Output size, placements, and memory estimate after any Auto trim.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::EmptyStitchInput`] when `images` is empty and
///   [`CoreError::StitchMemoryLimitExceeded`] when the plan exceeds `config.limits`.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
/// use riftshot_core::stitch::{StitchConfig, estimate_owned_images};
///
/// let images = [
///     RgbaImage::filled(20, 10, RgbaColor::white()).unwrap(),
///     RgbaImage::filled(20, 10, RgbaColor::black()).unwrap(),
/// ];
/// let plan = estimate_owned_images(&images, &StitchConfig::default()).unwrap();
/// assert_eq!((plan.output_width, plan.output_height), (20, 20));
/// ```
pub fn estimate_owned_images(
    images: &[RgbaImage],
    config: &StitchConfig,
) -> CoreResult<StitchPlan> {
    let mut dims: Vec<(u32, u32)> = images
        .iter()
        .map(|image| (image.width(), image.height()))
        .collect();
    if config.direction == StitchDirection::Vertical
        && config.overlap_mode == StitchOverlapMode::Auto
        && images.len() >= 2
    {
        for idx in 1..images.len() {
            if let Some(seam) = detect_pair_overlap(&images[idx - 1], &images[idx], 8) {
                if seam.bottom_static_px > 0 {
                    let trim = seam.bottom_static_px.min(dims[idx - 1].1.saturating_sub(2));
                    dims[idx - 1].1 = dims[idx - 1].1.saturating_sub(trim);
                }
                let skip = seam
                    .top_static_px
                    .saturating_add(seam.overlap_px)
                    .min(dims[idx].1.saturating_sub(2));
                dims[idx].1 = dims[idx].1.saturating_sub(skip);
            }
        }
    }
    plan_stitch(&dims, config)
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
mod tests;
