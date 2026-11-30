//! Hit-testing for click-to-capture window and control rectangles.
//!
//! Shells enumerate OS windows into [`PickRect`] values. This module only chooses which
//! rectangle contains the pointer: the front-most one for windows, or the tightest one inside
//! that window for controls.

/// Integer screen rectangle used while choosing a window or control to capture.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PickRect {
    /// Left edge in the caller's pixel space.
    pub x: i32,
    /// Top edge in the caller's pixel space.
    pub y: i32,
    /// Width in pixels. Non-positive rectangles never contain a point.
    pub width: i32,
    /// Height in pixels. Non-positive rectangles never contain a point.
    pub height: i32,
}

impl PickRect {
    /// Creates a pick rectangle.
    ///
    /// # Arguments
    /// * `x` - Left edge.
    /// * `y` - Top edge.
    /// * `width` - Width in pixels.
    /// * `height` - Height in pixels.
    ///
    /// # Returns
    /// * [`PickRect`] - The constructed rectangle.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_pick::PickRect;
    ///
    /// let rect = PickRect::new(10, 20, 30, 40);
    /// assert!(rect.contains(10, 20));
    /// assert!(!rect.contains(40, 20));
    /// ```
    #[must_use]
    pub const fn new(x: i32, y: i32, width: i32, height: i32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    /// Reports whether `(x, y)` lies inside this rectangle.
    ///
    /// The right and bottom edges are exclusive. Non-positive sizes contain nothing.
    ///
    /// # Arguments
    /// * `x` - Point X.
    /// * `y` - Point Y.
    ///
    /// # Returns
    /// * `bool` - `true` when the point is inside.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_pick::PickRect;
    ///
    /// assert!(!PickRect::new(0, 0, 0, 10).contains(0, 0));
    /// ```
    #[must_use]
    pub const fn contains(self, x: i32, y: i32) -> bool {
        if self.width <= 0 || self.height <= 0 {
            return false;
        }
        let right = self.x.saturating_add(self.width);
        let bottom = self.y.saturating_add(self.height);
        x >= self.x && y >= self.y && x < right && y < bottom
    }

    /// Returns the rectangle area, or `0` when either side is non-positive.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `i64` - `width * height`, or `0`.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::capture_pick::PickRect;
    ///
    /// assert_eq!(PickRect::new(0, 0, 3, 4).area(), 12);
    /// ```
    #[must_use]
    pub fn area(self) -> i64 {
        if self.width <= 0 || self.height <= 0 {
            0
        } else {
            i64::from(self.width) * i64::from(self.height)
        }
    }
}

/// Returns the first rectangle that contains `(x, y)`.
///
/// Callers pass rectangles in front-to-back order, so the first hit is the topmost window.
///
/// # Arguments
/// * `x` - Point X.
/// * `y` - Point Y.
/// * `rects` - Front-to-back rectangles.
///
/// # Returns
/// * `Option<usize>` - Index of the topmost containing rectangle, or `None`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::capture_pick::{PickRect, topmost_containing_rect};
///
/// let rects = [PickRect::new(0, 0, 100, 100), PickRect::new(0, 0, 10, 10)];
/// assert_eq!(topmost_containing_rect(1, 1, &rects), Some(0));
/// ```
#[must_use]
pub fn topmost_containing_rect(x: i32, y: i32, rects: &[PickRect]) -> Option<usize> {
    rects.iter().position(|rect| rect.contains(x, y))
}

/// Returns the smallest rectangle that contains `(x, y)`.
///
/// Equal areas keep the earlier rectangle, which is the topmost one when the input is
/// front-to-back. Non-positive rectangles are ignored.
///
/// # Arguments
/// * `x` - Point X.
/// * `y` - Point Y.
/// * `rects` - Candidate rectangles, typically one window and its controls.
///
/// # Returns
/// * `Option<usize>` - Index of the tightest containing rectangle, or `None`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_core::capture_pick::{PickRect, tightest_containing_rect};
///
/// let rects = [PickRect::new(0, 0, 100, 100), PickRect::new(10, 10, 20, 20)];
/// assert_eq!(tightest_containing_rect(15, 15, &rects), Some(1));
/// ```
#[must_use]
pub fn tightest_containing_rect(x: i32, y: i32, rects: &[PickRect]) -> Option<usize> {
    let mut best: Option<(usize, i64)> = None;
    for (idx, rect) in rects.iter().enumerate() {
        let area = rect.area();
        if area <= 0 || !rect.contains(x, y) {
            continue;
        }
        let replace = match best {
            Some((_, best_area)) => area < best_area,
            None => true,
        };
        if replace {
            best = Some((idx, area));
        }
    }
    best.map(|(idx, _)| idx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn topmost_prefers_the_front_rectangle() {
        let rects = [PickRect::new(0, 0, 50, 50), PickRect::new(0, 0, 10, 10)];
        assert_eq!(topmost_containing_rect(3, 3, &rects), Some(0));
        assert_eq!(topmost_containing_rect(80, 80, &rects), None);
    }

    #[test]
    fn tightest_prefers_the_smallest_nested_rectangle() {
        let rects = [
            PickRect::new(0, 0, 200, 200),
            PickRect::new(5, 5, 40, 40),
            PickRect::new(8, 8, 10, 10),
        ];
        assert_eq!(tightest_containing_rect(9, 9, &rects), Some(2));
        assert_eq!(tightest_containing_rect(20, 20, &rects), Some(1));
        assert_eq!(tightest_containing_rect(100, 100, &rects), Some(0));
    }

    #[test]
    fn equal_area_keeps_the_earlier_rectangle() {
        let rects = [PickRect::new(0, 0, 10, 10), PickRect::new(0, 0, 10, 10)];
        assert_eq!(tightest_containing_rect(1, 1, &rects), Some(0));
    }
}
