//! Border proximity hit testing and aspect-locked frame resize.

/// Pointer proximity, in physical pixels, that still counts as gripping a window edge.
pub const BORDER_PROXIMITY_PX: i32 = 6;

/// Edge or corner of a window frame that can be dragged to resize it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BorderGrip {
    /// Left edge.
    Left,
    /// Right edge.
    Right,
    /// Top edge.
    Top,
    /// Bottom edge.
    Bottom,
    /// Top-left corner.
    TopLeft,
    /// Top-right corner.
    TopRight,
    /// Bottom-left corner.
    BottomLeft,
    /// Bottom-right corner.
    BottomRight,
}

/// Maps a point to a resize grip when it lies inside the `pad`-wide band around a frame.
///
/// # Arguments
/// * `x` - Pointer X in the same space as the frame.
/// * `y` - Pointer Y in the same space as the frame.
/// * `left` - Frame left edge.
/// * `top` - Frame top edge.
/// * `right` - Frame right edge (exclusive).
/// * `bottom` - Frame bottom edge (exclusive).
/// * `pad` - Proximity band width in the same units. Points up to `pad` outside the frame still hit.
///
/// # Returns
/// * `Option<BorderGrip>` - The gripped edge or corner, or `None` when the point is outside the band.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::border::{BorderGrip, classify_border_hit};
///
/// assert_eq!(classify_border_hit(2, 40, 0, 0, 100, 80, 6), Some(BorderGrip::Left));
/// assert_eq!(classify_border_hit(50, 40, 0, 0, 100, 80, 6), None);
/// ```
#[must_use]
pub fn classify_border_hit(
    x: i32,
    y: i32,
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    pad: i32,
) -> Option<BorderGrip> {
    if x < left - pad || x >= right + pad || y < top - pad || y >= bottom + pad {
        return None;
    }
    let on_left = x < left + pad;
    let on_right = x >= right - pad;
    let on_top = y < top + pad;
    let on_bottom = y >= bottom - pad;
    Some(match (on_left, on_right, on_top, on_bottom) {
        (true, _, true, _) => BorderGrip::TopLeft,
        (_, true, true, _) => BorderGrip::TopRight,
        (true, _, _, true) => BorderGrip::BottomLeft,
        (_, true, _, true) => BorderGrip::BottomRight,
        (true, _, _, _) => BorderGrip::Left,
        (_, true, _, _) => BorderGrip::Right,
        (_, _, true, _) => BorderGrip::Top,
        (_, _, _, true) => BorderGrip::Bottom,
        _ => return None,
    })
}

/// Uniform scale after dragging `grip` by `(dx, dy)` from a frame showing `content_w` by `content_h`.
///
/// Horizontal grips follow the width change, vertical grips follow the height change, and corners
/// follow whichever axis grew more, so the image aspect ratio stays intact.
///
/// # Arguments
/// * `dx` - Horizontal pointer delta since the gesture began.
/// * `dy` - Vertical pointer delta since the gesture began.
/// * `frame_w` - Frame width when the gesture began.
/// * `frame_h` - Frame height when the gesture began.
/// * `content_w` - Unscaled content width. Zero is treated as one.
/// * `content_h` - Unscaled content height. Zero is treated as one.
/// * `grip` - Edge or corner being dragged.
/// * `min_scale` - Lower clamp.
/// * `max_scale` - Upper clamp.
///
/// # Returns
/// * `f64` - Clamped scale relative to the content size.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::border::{BorderGrip, resize_scale};
///
/// let scale = resize_scale(20, 0, 100, 80, 100, 50, BorderGrip::Right, 0.2, 4.0);
/// assert!((scale - 1.2).abs() < 1e-9);
/// ```
#[must_use]
#[allow(clippy::too_many_arguments)]
pub fn resize_scale(
    dx: i32,
    dy: i32,
    frame_w: i32,
    frame_h: i32,
    content_w: u32,
    content_h: u32,
    grip: BorderGrip,
    min_scale: f64,
    max_scale: f64,
) -> f64 {
    let content_w = content_w.max(1);
    let content_h = content_h.max(1);
    let width = match grip {
        BorderGrip::Left | BorderGrip::TopLeft | BorderGrip::BottomLeft => frame_w - dx,
        BorderGrip::Right | BorderGrip::TopRight | BorderGrip::BottomRight => frame_w + dx,
        BorderGrip::Top | BorderGrip::Bottom => frame_w,
    }
    .max(1);
    let height = match grip {
        BorderGrip::Top | BorderGrip::TopLeft | BorderGrip::TopRight => frame_h - dy,
        BorderGrip::Bottom | BorderGrip::BottomLeft | BorderGrip::BottomRight => frame_h + dy,
        BorderGrip::Left | BorderGrip::Right => frame_h,
    }
    .max(1);
    let scale = match grip {
        BorderGrip::Left | BorderGrip::Right => f64::from(width) / f64::from(content_w),
        BorderGrip::Top | BorderGrip::Bottom => f64::from(height) / f64::from(content_h),
        _ => {
            let sx = f64::from(width) / f64::from(content_w);
            let sy = f64::from(height) / f64::from(content_h);
            sx.max(sy)
        }
    };
    scale.clamp(min_scale, max_scale)
}

/// Places a `win_w` by `win_h` window so the corner opposite `grip` stays on the original frame.
///
/// Pure left/right grips also center the height change. Pure top/bottom grips center the width change.
///
/// # Arguments
/// * `left` - Frame left when the gesture began.
/// * `top` - Frame top when the gesture began.
/// * `right` - Frame right when the gesture began.
/// * `bottom` - Frame bottom when the gesture began.
/// * `win_w` - Aspect-corrected window width.
/// * `win_h` - Aspect-corrected window height.
/// * `grip` - Edge or corner being dragged.
///
/// # Returns
/// * `(i32, i32)` - Window origin.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```
/// use riftshot_win_shell::ui::border::{BorderGrip, anchored_origin};
///
/// assert_eq!(
///     anchored_origin(10, 20, 110, 100, 120, 90, BorderGrip::BottomRight),
///     (10, 20)
/// );
/// ```
#[must_use]
pub fn anchored_origin(
    left: i32,
    top: i32,
    right: i32,
    bottom: i32,
    win_w: i32,
    win_h: i32,
    grip: BorderGrip,
) -> (i32, i32) {
    let anchor_right = matches!(
        grip,
        BorderGrip::Left | BorderGrip::TopLeft | BorderGrip::BottomLeft
    );
    let anchor_bottom = matches!(
        grip,
        BorderGrip::Top | BorderGrip::TopLeft | BorderGrip::TopRight
    );
    let mut x = if anchor_right { right - win_w } else { left };
    let mut y = if anchor_bottom { bottom - win_h } else { top };
    if matches!(grip, BorderGrip::Left | BorderGrip::Right) {
        y = top + (bottom - top - win_h) / 2;
    }
    if matches!(grip, BorderGrip::Top | BorderGrip::Bottom) {
        x = left + (right - left - win_w) / 2;
    }
    (x, y)
}

#[cfg(test)]
mod tests {
    use super::{BorderGrip, anchored_origin, classify_border_hit, resize_scale};

    fn hit(x: i32, y: i32) -> Option<BorderGrip> {
        classify_border_hit(x, y, 0, 0, 100, 80, 6)
    }

    #[test]
    fn near_edge_is_a_resize_grip() {
        assert_eq!(hit(3, 40), Some(BorderGrip::Left));
        assert_eq!(hit(97, 40), Some(BorderGrip::Right));
        assert_eq!(hit(50, 2), Some(BorderGrip::Top));
        assert_eq!(hit(50, 76), Some(BorderGrip::Bottom));
    }

    #[test]
    fn just_outside_the_frame_still_grips() {
        assert_eq!(hit(-4, 40), Some(BorderGrip::Left));
        assert_eq!(hit(103, 40), Some(BorderGrip::Right));
        assert_eq!(hit(50, -3), Some(BorderGrip::Top));
        assert_eq!(hit(50, 84), Some(BorderGrip::Bottom));
    }

    #[test]
    fn corners_win_over_edges() {
        assert_eq!(hit(2, 2), Some(BorderGrip::TopLeft));
        assert_eq!(hit(98, 1), Some(BorderGrip::TopRight));
        assert_eq!(hit(1, 78), Some(BorderGrip::BottomLeft));
        assert_eq!(hit(99, 79), Some(BorderGrip::BottomRight));
    }

    #[test]
    fn interior_and_far_points_are_not_grips() {
        assert_eq!(hit(50, 40), None);
        assert_eq!(hit(20, 20), None);
        assert_eq!(hit(-7, 40), None);
        assert_eq!(hit(106, 40), None);
        assert_eq!(hit(50, 86), None);
    }

    #[test]
    fn horizontal_drag_scales_from_content_width_and_keeps_the_opposite_edge() {
        let scale = resize_scale(40, 0, 200, 100, 100, 50, BorderGrip::Right, 0.2, 4.0);
        assert!((scale - 2.4).abs() < 1e-9);
        assert_eq!(
            anchored_origin(10, 30, 210, 130, 240, 120, BorderGrip::Right),
            (10, 20)
        );
        let scale = resize_scale(40, 0, 200, 100, 100, 50, BorderGrip::Left, 0.2, 4.0);
        assert!((scale - 1.6).abs() < 1e-9);
        assert_eq!(
            anchored_origin(10, 30, 210, 130, 160, 80, BorderGrip::Left),
            (50, 40)
        );
    }

    #[test]
    fn vertical_drag_scales_from_content_height() {
        let scale = resize_scale(0, -30, 200, 100, 100, 50, BorderGrip::Top, 0.2, 4.0);
        assert!((scale - 2.6).abs() < 1e-9);
    }

    #[test]
    fn corner_drag_follows_the_larger_axis_and_scale_stays_inside_bounds() {
        let scale = resize_scale(500, 0, 100, 80, 100, 50, BorderGrip::BottomRight, 0.2, 4.0);
        assert!((scale - 4.0).abs() < 1e-9);
        let shrunk = resize_scale(-500, 0, 100, 80, 100, 50, BorderGrip::Right, 0.2, 4.0);
        assert!((shrunk - 0.2).abs() < 1e-9);
    }
}
