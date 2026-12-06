//! Interactive selection rectangle panning, handle hit-testing, and clamped handle resizing.

use serde::{Deserialize, Serialize};

use super::LogicalRect;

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
    /// Line or arrow start endpoint handle.
    LineStart,
    /// Line or arrow end endpoint handle.
    LineEnd,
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
        ResizeHandle::Move
        | ResizeHandle::None
        | ResizeHandle::LineStart
        | ResizeHandle::LineEnd => {}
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
