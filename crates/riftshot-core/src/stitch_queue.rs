//! Stateful multi-image stitcher queue (`StitchQueue`) used by macOS and Windows Stitcher panels.

use crate::error::CoreResult;
use crate::image_buf::RgbaImage;
use crate::stitch::{
    StitchConfig, StitchDirection, StitchPlan, plan_stitch, stitch_images, stitch_owned_images,
};
use crate::stitch_overlap::{StitchOverlapMode, detect_pair_overlap};

/// Stateful multi-image queue supporting reorder, live dimension estimation, and final rendering.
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
        let mut dims = self.dimensions();
        if config.direction == StitchDirection::Vertical
            && config.overlap_mode == StitchOverlapMode::Auto
            && self.items.len() >= 2
        {
            for idx in 1..self.items.len() {
                if let Some(seam) = detect_pair_overlap(&self.items[idx - 1], &self.items[idx], 8) {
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
        if config.direction == StitchDirection::Vertical
            && config.overlap_mode == StitchOverlapMode::Auto
            && self.items.len() >= 2
        {
            return stitch_owned_images(self.items.clone(), config);
        }
        let refs: Vec<&RgbaImage> = self.items.iter().collect();
        stitch_images(&refs, config)
    }
}
