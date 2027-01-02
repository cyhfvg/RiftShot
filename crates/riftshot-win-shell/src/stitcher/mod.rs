//! Windows macOS-aligned modern multi-image stitcher controller and persistent native Win32 Stitcher window.

#[cfg(windows)]
pub mod win32;
#[cfg(windows)]
mod win32_actions;
#[cfg(windows)]
mod win32_geom;
#[cfg(windows)]
mod win32_paint;
#[cfg(windows)]
mod win32_wnd;

use riftshot_core::error::CoreResult;
use riftshot_core::image_buf::RgbaImage;
use std::cell::Cell;

use riftshot_core::stitch::{
    StitchConfig, StitchDirection, StitchPlan, StitchQueue, stitch_owned_images,
};
use riftshot_core::stitch_overlap::StitchOverlapMode;
use riftshot_core::stitch_overlap::trim_overlaps;

/// Portable controller wrapping [`StitchQueue`], [`StitchConfig`], and display labels for the Windows Stitcher window.
#[derive(Debug, Default)]
pub struct WinStitchController {
    queue: StitchQueue,
    labels: Vec<String>,
    config: StitchConfig,
    overlap_mode: StitchOverlapMode,
    last_trim_rows: Cell<u32>,
}

impl WinStitchController {
    /// Creates an empty [`WinStitchController`] with default vertical centered settings.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * [`WinStitchController`] - Initialized stitcher state.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible constructor.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let ctrl = WinStitchController::new();
    /// assert!(ctrl.queue().is_empty());
    /// ```
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Borrows the underlying [`StitchQueue`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `&StitchQueue` - Queue reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// assert_eq!(WinStitchController::new().queue().len(), 0);
    /// ```
    #[must_use]
    pub const fn queue(&self) -> &StitchQueue {
        &self.queue
    }

    /// Mutably borrows the underlying [`StitchQueue`] for direct add/reorder/remove/clear operations.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `&mut StitchQueue` - Mutable queue reference.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap());
    /// assert_eq!(ctrl.queue().len(), 1);
    /// ```
    pub fn queue_mut(&mut self) -> &mut StitchQueue {
        &mut self.queue
    }

    /// Borrows the active [`StitchConfig`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `&StitchConfig` - Active stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// assert_eq!(WinStitchController::new().config().gap, 0);
    /// ```
    #[must_use]
    pub const fn config(&self) -> &StitchConfig {
        &self.config
    }

    /// Mutably borrows the active [`StitchConfig`].
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `&mut StitchConfig` - Mutable stitch configuration.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.config_mut().gap = 12;
    /// ```
    pub fn config_mut(&mut self) -> &mut StitchConfig {
        &mut self.config
    }

    /// Synchronizes internal label metadata length with `self.queue.len()`.
    ///
    /// Ensures callers that mutate [`Self::queue_mut`] directly still see localized fallback labels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - Adjusts `self.labels` length in place.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible sync.
    ///
    /// # Examples
    /// ```ignore
    /// ctrl.sync_labels();
    /// ```
    fn sync_labels(&mut self) {
        let qlen = self.queue.len();
        if self.labels.len() > qlen {
            self.labels.truncate(qlen);
        }
        while self.labels.len() < qlen {
            let idx = self.labels.len() + 1;
            let name =
                crate::state::wtr_args("stitch.capture_item", &[("index", &idx.to_string())]);
            self.labels.push(name);
        }
    }

    /// Appends an image with an optional display label to the stitch queue.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `image` - RGBA8 image to enqueue.
    /// * `label` - Optional entry name (defaults to localized `"Capture #N"`).
    ///
    /// # Returns
    /// * `usize` - Zero-based index of the inserted entry.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible append.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::state::switch_language;
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// switch_language("en");
    /// let mut ctrl = WinStitchController::new();
    /// let idx = ctrl.push_labeled(RgbaImage::filled(100, 50, RgbaColor::white()).unwrap(), None);
    /// assert_eq!(idx, 0);
    /// assert_eq!(ctrl.entries_summary(), vec!["1. Capture #1  (100×50)"]);
    /// ```
    pub fn push_labeled(&mut self, image: RgbaImage, label: Option<String>) -> usize {
        self.sync_labels();
        let idx = self.queue.push(image);
        let name = label.unwrap_or_else(|| {
            crate::state::wtr_args("stitch.capture_item", &[("index", &(idx + 1).to_string())])
        });
        self.labels.push(name);
        idx
    }

    /// Moves the queued entry at `index` up one slot while keeping its label synchronized.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `index` - Zero-based index to move upward.
    ///
    /// # Returns
    /// * `bool` - `true` when the item moved.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds or index `0` returns `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), Some("A".into()));
    /// ctrl.push_labeled(RgbaImage::filled(20, 20, RgbaColor::black()).unwrap(), Some("B".into()));
    /// assert!(ctrl.move_up(1));
    /// assert_eq!(ctrl.entries_summary()[0], "1. B  (20×20)");
    /// ```
    pub fn move_up(&mut self, index: usize) -> bool {
        self.sync_labels();
        if self.queue.move_up(index) {
            self.labels.swap(index, index - 1);
            true
        } else {
            false
        }
    }

    /// Moves the queued entry at `index` down one slot while keeping its label synchronized.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `index` - Zero-based index to move downward.
    ///
    /// # Returns
    /// * `bool` - `true` when the item moved.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds or last index returns `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), Some("A".into()));
    /// ctrl.push_labeled(RgbaImage::filled(20, 20, RgbaColor::black()).unwrap(), Some("B".into()));
    /// assert!(ctrl.move_down(0));
    /// assert_eq!(ctrl.entries_summary()[0], "1. B  (20×20)");
    /// ```
    pub fn move_down(&mut self, index: usize) -> bool {
        self.sync_labels();
        if self.queue.move_down(index) {
            self.labels.swap(index, index + 1);
            true
        } else {
            false
        }
    }

    /// Reorders the queued entry from `from_index` to `to_index` (used by drag-and-drop row reordering).
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `from_index` - Source zero-based queue index.
    /// * `to_index` - Destination zero-based queue index.
    ///
    /// # Returns
    /// * `bool` - `true` if the queue order changed.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds or no-op moves return `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// for lbl in ["A", "B", "C"] {
    ///     ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), Some(lbl.into()));
    /// }
    /// assert!(ctrl.move_item(0, 2));
    /// assert_eq!(ctrl.entries_summary()[2], "3. A  (10×10)");
    /// ```
    pub fn move_item(&mut self, from_index: usize, to_index: usize) -> bool {
        let len = self.queue.len();
        if from_index >= len || to_index >= len || from_index == to_index {
            return false;
        }
        let mut cur = from_index;
        while cur < to_index {
            let _ = self.move_down(cur);
            cur += 1;
        }
        while cur > to_index {
            let _ = self.move_up(cur);
            cur -= 1;
        }
        true
    }

    /// Removes the queued entry at `index` and its associated label.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    /// * `index` - Zero-based index to remove.
    ///
    /// # Returns
    /// * `bool` - `true` if an entry was removed.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds returns `false`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(10, 10, RgbaColor::white()).unwrap(), None);
    /// assert!(ctrl.remove_at(0));
    /// assert!(ctrl.queue().is_empty());
    /// ```
    pub fn remove_at(&mut self, index: usize) -> bool {
        self.sync_labels();
        if self.queue.remove(index).is_some() {
            if index < self.labels.len() {
                self.labels.remove(index);
            }
            true
        } else {
            false
        }
    }

    /// Clears all queued images and their labels.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable controller.
    ///
    /// # Returns
    /// * `()` - Empties the queue and labels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible clear.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.clear();
    /// assert!(ctrl.queue().is_empty());
    /// ```
    pub fn clear(&mut self) {
        self.queue.clear();
        self.labels.clear();
    }

    /// Formats human-readable queue rows (`"1. Capture #1  (800×600)"`) for UI list rendering.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `Vec<String>` - Ordered list of formatted display lines matching the stitch queue.
    ///
    /// # Errors / Exceptions
    /// * None. Synthesizes localized fallback labels if any entry lacks an explicit label.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.push_labeled(RgbaImage::filled(320, 240, RgbaColor::white()).unwrap(), Some("shot.png".into()));
    /// assert_eq!(ctrl.entries_summary(), vec!["1. shot.png  (320×240)"]);
    /// ```
    #[must_use]
    pub fn entries_summary(&self) -> Vec<String> {
        self.queue
            .dimensions()
            .into_iter()
            .enumerate()
            .map(|(idx, (w, h))| {
                let fallback = crate::state::wtr_args(
                    "stitch.capture_item",
                    &[("index", &(idx + 1).to_string())],
                );
                let label = self
                    .labels
                    .get(idx)
                    .map_or(fallback.as_str(), String::as_str);
                format!("{}. {}  ({}×{})", idx + 1, label, w, h)
            })
            .collect()
    }

    /// Estimates output dimensions and checks memory safety limits before rendering.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `CoreResult<StitchPlan>` - Validated stitch layout plan.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptyStitchInput`] or
    ///   [`riftshot_core::error::CoreError::StitchMemoryLimitExceeded`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(100, 40, RgbaColor::white()).unwrap());
    /// let plan = ctrl.estimate().unwrap();
    /// assert_eq!((plan.output_width, plan.output_height), (100, 40));
    /// ```
    pub fn estimate(&self) -> CoreResult<StitchPlan> {
        self.queue.estimate(&self.effective_config())
    }

    /// Renders all queued images into one stitched [`RgbaImage`].
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Stitched output image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`riftshot_core::error::CoreError::EmptyStitchInput`] or
    ///   [`riftshot_core::error::CoreError::StitchMemoryLimitExceeded`].
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.queue_mut().push(RgbaImage::filled(20, 10, RgbaColor::white()).unwrap());
    /// ctrl.queue_mut().push(RgbaImage::filled(20, 15, RgbaColor::black()).unwrap());
    /// let out = ctrl.render().unwrap();
    /// assert_eq!(out.height(), 25);
    /// ```
    pub fn render(&self) -> CoreResult<RgbaImage> {
        let config = self.effective_config();
        if config.direction == StitchDirection::Vertical
            && config.overlap_mode == StitchOverlapMode::Auto
        {
            let mut images = self.queue.images().to_vec();
            let trimmed = trim_overlaps(&mut images);
            self.last_trim_rows
                .set(u32::try_from(trimmed).unwrap_or(u32::MAX));
            let stitch_config = StitchConfig {
                overlap_mode: StitchOverlapMode::Off,
                ..config
            };
            let refs: Vec<&RgbaImage> = images.iter().collect();
            return riftshot_core::stitch::stitch_images(&refs, &stitch_config);
        }
        self.last_trim_rows.set(0);
        stitch_owned_images(
            self.queue.images().to_vec(),
            &StitchConfig {
                overlap_mode: StitchOverlapMode::Off,
                ..config
            },
        )
    }

    /// Builds a [`StitchConfig`] that includes the controller overlap policy.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`StitchConfig`] - Layout settings plus the active [`StitchOverlapMode`].
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// let config = ctrl.effective_config();
    /// ```
    fn effective_config(&self) -> StitchConfig {
        StitchConfig {
            overlap_mode: self.overlap_mode,
            ..self.config
        }
    }

    /// Returns whether Auto trim can be offered for the current stitch direction.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * `bool` - `true` only for vertical stitches; horizontal stitches keep every pixel.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let ctrl = WinStitchController::new();
    /// assert!(ctrl.overlap_trim_available());
    /// ```
    #[must_use]
    pub const fn overlap_trim_available(&self) -> bool {
        matches!(self.config.direction, StitchDirection::Vertical)
    }

    /// Sets stitch direction and turns Auto trim off when the stitch is horizontal.
    ///
    /// # Arguments
    /// * `direction` - Vertical or horizontal layout.
    ///
    /// # Returns
    /// * `()` - Stores the direction and clears Auto trim for horizontal stitches.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch::StitchDirection;
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.set_overlap_mode(StitchOverlapMode::Auto);
    /// ctrl.set_direction(StitchDirection::Horizontal);
    /// assert_eq!(ctrl.overlap_mode(), StitchOverlapMode::Off);
    /// assert!(!ctrl.overlap_trim_available());
    /// ```
    pub fn set_direction(&mut self, direction: StitchDirection) {
        self.config.direction = direction;
        if direction == StitchDirection::Horizontal {
            self.set_overlap_mode(StitchOverlapMode::Off);
        }
    }

    /// Returns how many duplicated rows the last [`Self::render`] trimmed.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `u32` - Row count removed by the last auto overlap pass (`0` when overlap is off).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let ctrl = WinStitchController::new();
    /// assert_eq!(ctrl.last_trim_rows(), 0);
    /// ```
    #[must_use]
    pub fn last_trim_rows(&self) -> u32 {
        self.last_trim_rows.get()
    }

    /// Returns the active overlap-trimming policy.
    ///
    /// # Arguments
    /// * `&self` - Controller reference.
    ///
    /// # Returns
    /// * [`StitchOverlapMode`] - `Off` (full images) or `Auto` (trim shared rows).
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let ctrl = WinStitchController::new();
    /// assert_eq!(ctrl.overlap_mode(), StitchOverlapMode::Off);
    /// ```
    #[must_use]
    pub const fn overlap_mode(&self) -> StitchOverlapMode {
        self.overlap_mode
    }

    /// Sets the overlap-trimming policy applied by [`Self::render`].
    ///
    /// Horizontal stitches ignore `Auto` and store [`StitchOverlapMode::Off`].
    ///
    /// # Arguments
    /// * `mode` - New trimming policy.
    ///
    /// # Returns
    /// * `()` - Stores the policy for the next render.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// ctrl.set_overlap_mode(StitchOverlapMode::Auto);
    /// assert_eq!(ctrl.overlap_mode(), StitchOverlapMode::Auto);
    /// ```
    pub fn set_overlap_mode(&mut self, mode: StitchOverlapMode) {
        let mode = if self.overlap_trim_available() {
            mode
        } else {
            StitchOverlapMode::Off
        };
        self.overlap_mode = mode;
        self.config.overlap_mode = mode;
    }

    /// Toggles between full-image and auto-trimmed stitching.
    ///
    /// Horizontal stitches keep [`StitchOverlapMode::Off`] and do not toggle.
    ///
    /// # Arguments
    /// * `&mut self` - Controller reference.
    ///
    /// # Returns
    /// * [`StitchOverlapMode`] - Policy in effect after the toggle.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::stitch_overlap::StitchOverlapMode;
    /// use riftshot_win_shell::stitcher::WinStitchController;
    ///
    /// let mut ctrl = WinStitchController::new();
    /// assert_eq!(ctrl.toggle_overlap_mode(), StitchOverlapMode::Auto);
    /// ```
    pub fn toggle_overlap_mode(&mut self) -> StitchOverlapMode {
        if !self.overlap_trim_available() {
            self.set_overlap_mode(StitchOverlapMode::Off);
            return self.overlap_mode;
        }
        self.set_overlap_mode(match self.overlap_mode {
            StitchOverlapMode::Off => StitchOverlapMode::Auto,
            StitchOverlapMode::Auto => StitchOverlapMode::Off,
        });
        self.overlap_mode
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use riftshot_core::image_buf::RgbaColor;

    #[test]
    fn labeled_stitch_queue_supports_reorder_remove_and_fallback_labels() {
        crate::state::switch_language("en");
        let mut ctrl = WinStitchController::new();
        ctrl.push_labeled(
            RgbaImage::filled(100, 50, RgbaColor::white()).expect("img"),
            Some("First.png".to_string()),
        );
        ctrl.push_labeled(
            RgbaImage::filled(200, 80, RgbaColor::black()).expect("img"),
            None,
        );
        assert_eq!(
            ctrl.entries_summary(),
            vec!["1. First.png  (100×50)", "2. Capture #2  (200×80)"]
        );
        assert!(ctrl.move_up(1));
        assert_eq!(
            ctrl.entries_summary(),
            vec!["1. Capture #2  (200×80)", "2. First.png  (100×50)"]
        );
        assert!(ctrl.move_down(0));
        assert!(ctrl.move_item(0, 1));
        assert_eq!(
            ctrl.entries_summary(),
            vec!["1. Capture #2  (200×80)", "2. First.png  (100×50)"]
        );
        assert!(ctrl.remove_at(1));
        assert_eq!(ctrl.entries_summary(), vec!["1. Capture #2  (200×80)"]);
    }

    #[test]
    fn clear_resets_stitch_history_for_fresh_session() {
        crate::state::switch_language("en");
        let mut ctrl = WinStitchController::new();
        ctrl.push_labeled(
            RgbaImage::filled(100, 50, RgbaColor::white()).expect("img"),
            None,
        );
        ctrl.push_labeled(
            RgbaImage::filled(120, 60, RgbaColor::black()).expect("img"),
            Some("Old.png".to_string()),
        );
        assert_eq!(ctrl.queue().len(), 2);

        ctrl.clear();
        assert!(ctrl.queue().is_empty());
        assert!(ctrl.entries_summary().is_empty());

        let idx = ctrl.push_labeled(
            RgbaImage::filled(80, 40, RgbaColor::white()).expect("img"),
            None,
        );
        assert_eq!(idx, 0);
        assert_eq!(ctrl.entries_summary(), vec!["1. Capture #1  (80×40)"]);
    }

    fn textured_scroll_pair() -> (RgbaImage, RgbaImage) {
        let width = 80;
        let height = 200;
        let scroll = 40;
        let mut first = RgbaImage::filled(width, height, RgbaColor::white()).expect("first");
        let mut second = RgbaImage::filled(width, height, RgbaColor::white()).expect("second");
        for y in 0..height {
            for x in 0..width {
                let r = ((x.wrapping_mul(17) ^ y.wrapping_mul(31)) & 0xFF) as u8;
                let g = ((x.wrapping_mul(7).wrapping_add(y.wrapping_mul(13))) & 0xFF) as u8;
                let b = ((y.wrapping_mul(23).wrapping_add(x)) & 0xFF) as u8;
                let _ = first.set_pixel(x, y, RgbaColor::rgb(r, g, b));
                let sy = y + scroll;
                let r2 = ((x.wrapping_mul(17) ^ sy.wrapping_mul(31)) & 0xFF) as u8;
                let g2 = ((x.wrapping_mul(7).wrapping_add(sy.wrapping_mul(13))) & 0xFF) as u8;
                let b2 = ((sy.wrapping_mul(23).wrapping_add(x)) & 0xFF) as u8;
                let _ = second.set_pixel(x, y, RgbaColor::rgb(r2, g2, b2));
            }
        }
        (first, second)
    }

    #[test]
    fn auto_overlap_estimate_matches_trimmed_vertical_render() {
        let (first, second) = textured_scroll_pair();
        let mut ctrl = WinStitchController::new();
        ctrl.queue_mut().push(first);
        ctrl.queue_mut().push(second);
        ctrl.set_overlap_mode(StitchOverlapMode::Auto);
        let plan = ctrl.estimate().expect("plan");
        let rendered = ctrl.render().expect("render");
        assert_eq!(
            (plan.output_width, plan.output_height),
            (rendered.width(), rendered.height())
        );
        assert!(
            rendered.height() < 400,
            "auto overlap should drop shared rows, got height {}",
            rendered.height()
        );
        assert!(ctrl.last_trim_rows() > 0);
    }

    #[test]
    fn auto_overlap_does_not_trim_horizontal_stitches() {
        let (first, second) = textured_scroll_pair();
        let first_h = first.height();
        let second_h = second.height();
        let mut ctrl = WinStitchController::new();
        ctrl.queue_mut().push(first);
        ctrl.queue_mut().push(second);
        ctrl.set_direction(StitchDirection::Horizontal);
        ctrl.set_overlap_mode(StitchOverlapMode::Auto);
        assert_eq!(ctrl.overlap_mode(), StitchOverlapMode::Off);
        assert!(!ctrl.overlap_trim_available());
        let rendered = ctrl.render().expect("render");
        assert_eq!(rendered.height(), first_h.max(second_h));
        assert_eq!(ctrl.last_trim_rows(), 0);
        let plan = ctrl.estimate().expect("plan");
        assert_eq!(
            (plan.output_width, plan.output_height),
            (rendered.width(), rendered.height())
        );
    }
}
