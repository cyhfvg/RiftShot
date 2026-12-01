//! Perimeter gauge calculation and dash-gap modulation for rounded rectangles and ellipses.

/// Nearest-point helper signature for one edge or quarter-arc piece of a rounded rectangle.
type Piece = fn(f32, f32, f32, f32, f32, f32, f32) -> (f32, f32);

/// Computes the perimeter position (gauge) and total perimeter length of the nearest outline
/// point on a rounded rectangle, walking clockwise from the top-left corner.
///
/// # Arguments
/// * `px` - Sample point X coordinate.
/// * `py` - Sample point Y coordinate.
/// * `x` - Rectangle left X coordinate.
/// * `y` - Rectangle top Y coordinate.
/// * `w` - Rectangle width in pixels.
/// * `h` - Rectangle height in pixels.
/// * `r` - Corner radius clamped to `min(w, h) * 0.5`.
///
/// # Returns
/// * `(f32, f32)` - `(gauge, perimeter)`; `(0.0, 0.0)` when the shape is degenerate.
///
/// # Errors / Exceptions
/// * None. Infallible geometry.
///
/// # Examples
/// ```ignore
/// let (gauge, per) = rounded_rect_outline_gauge(50.0, 50.0, 0.0, 0.0, 100.0, 100.0, 4.0);
/// assert!(gauge >= 0.0 && gauge <= per);
/// ```
pub(super) fn rounded_rect_outline_gauge(
    px: f32,
    py: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 {
        return (0.0, 0.0);
    }
    let r = r.clamp(0.0, (w * 0.5).min(h * 0.5));
    let straight_top = (w - 2.0 * r).max(0.0);
    let straight_side = (h - 2.0 * r).max(0.0);
    let arc = r * std::f32::consts::FRAC_PI_2;
    let perimeter = 2.0 * straight_top + 2.0 * straight_side + 4.0 * arc;
    if perimeter <= 0.0 {
        return (0.0, 0.0);
    }

    // Outline pieces in clockwise order: top edge, top-right arc, right edge,
    // bottom-right arc, bottom edge, bottom-left arc, left edge, top-left arc.
    // Each entry: (gauge at piece start, nearest point fn).
    let pieces: [(f32, Piece); 8] = [
        (0.0, piece_top),
        (straight_top + arc, piece_tr_arc),
        (straight_top + 2.0 * arc, piece_right),
        (straight_top + 2.0 * arc + straight_side, piece_br_arc),
        (straight_top + 2.0 * arc + straight_side + arc, piece_bottom),
        (
            straight_top + 2.0 * arc + straight_side + arc + straight_top,
            piece_bl_arc,
        ),
        (
            straight_top + 2.0 * arc + straight_side + 2.0 * arc + straight_top,
            piece_left,
        ),
        (perimeter - arc, piece_tl_arc),
    ];

    let mut best_gauge = 0.0;
    let mut best_d2 = f32::INFINITY;
    for &(base, piece) in &pieces {
        let (nx, ny) = piece(px, py, x, y, w, h, r);
        let d2 = (px - nx).powi(2) + (py - ny).powi(2);
        if d2 < best_d2 {
            best_d2 = d2;
            best_gauge = base + gauge_offset(piece, px, py, nx, ny, x, y, w, h, r);
        }
    }
    (best_gauge, perimeter)
}

/// Computes the clockwise swept angle in `0.0..=FRAC_PI_2` for a quarter-arc starting at `start_angle`.
///
/// # Arguments
/// * `dx` - Horizontal offset from corner arc center (`px - ccx`).
/// * `dy` - Vertical offset from corner arc center (`py - ccy`).
/// * `start_angle` - Clockwise start angle in screen-space radians (`+x` right, `+y` down).
///
/// # Returns
/// * `f32` - Clamped clockwise swept angle in `[0.0, FRAC_PI_2]`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let swept = quarter_arc_swept(0.0, -4.0, -std::f32::consts::FRAC_PI_2);
/// assert!(swept.abs() < 1e-5);
/// ```
#[inline]
fn quarter_arc_swept(dx: f32, dy: f32, start_angle: f32) -> f32 {
    let phi = dy.atan2(dx);
    let delta = (phi - start_angle).rem_euclid(std::f32::consts::TAU);
    if delta <= std::f32::consts::FRAC_PI_2 {
        delta
    } else if delta < 5.0 * std::f32::consts::FRAC_PI_4 {
        std::f32::consts::FRAC_PI_2
    } else {
        0.0
    }
}

/// Computes the distance along the winning outline piece from the piece's clockwise start point.
///
/// Straight edges contribute the coordinate delta and corner arcs contribute the swept angle.
///
/// # Arguments
/// * `piece` - Winning piece nearest-point function.
/// * `_px` - Sample point X (reserved for arc symmetry).
/// * `_py` - Sample point Y (reserved for arc symmetry).
/// * `nx` - Nearest outline point X.
/// * `ny` - Nearest outline point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `f32` - Offset along the piece in pixels.
///
/// # Errors / Exceptions
/// * None. Infallible geometry.
///
/// # Examples
/// ```ignore
/// let off = gauge_offset(piece_top, 50.0, 20.5, 50.0, 20.0, 20.0, 20.0, 60.0, 40.0, 0.0);
/// assert_eq!(off, 30.0);
/// ```
#[allow(clippy::too_many_arguments)]
fn gauge_offset(
    piece: Piece,
    _px: f32,
    _py: f32,
    nx: f32,
    ny: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    r: f32,
) -> f32 {
    let is = |f: Piece| std::ptr::eq(piece as *const (), f as *const ());
    if is(piece_top) {
        (nx - (x + r)).max(0.0)
    } else if is(piece_right) {
        (ny - (y + r)).max(0.0)
    } else if is(piece_bottom) {
        ((x + w - r) - nx).max(0.0)
    } else if is(piece_left) {
        ((y + h - r) - ny).max(0.0)
    } else if r > 0.0 {
        let (ccx, ccy, start_angle) = if is(piece_tr_arc) {
            (x + w - r, y + r, -std::f32::consts::FRAC_PI_2)
        } else if is(piece_br_arc) {
            (x + w - r, y + h - r, 0.0)
        } else if is(piece_bl_arc) {
            (x + r, y + h - r, std::f32::consts::FRAC_PI_2)
        } else {
            (x + r, y + r, std::f32::consts::PI)
        };
        r * quarter_arc_swept(nx - ccx, ny - ccy, start_angle)
    } else {
        0.0
    }
}

/// Returns the nearest outline point on the top straight edge of a rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `_py` - Sample point Y (unused).
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `_h` - Rectangle height (unused).
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point `(nx, ny)` on the top straight span.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(piece_top(50.0, 12.0, 10.0, 10.0, 80.0, 40.0, 4.0), (50.0, 10.0));
/// ```
#[inline]
fn piece_top(px: f32, _py: f32, x: f32, y: f32, w: f32, _h: f32, r: f32) -> (f32, f32) {
    let inner_l = x + r;
    let inner_r = x + w - r;
    (px.clamp(inner_l, inner_r), y)
}

/// Returns the nearest outline point on the right straight edge of a rounded rectangle.
///
/// # Arguments
/// * `_px` - Sample point X (unused).
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point `(nx, ny)` on the right straight span.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(piece_right(88.0, 25.0, 10.0, 10.0, 80.0, 40.0, 4.0), (90.0, 25.0));
/// ```
#[inline]
fn piece_right(_px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> (f32, f32) {
    let inner_t = y + r;
    let inner_b = y + h - r;
    (x + w, py.clamp(inner_t, inner_b))
}

/// Returns the nearest outline point on the bottom straight edge of a rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `_py` - Sample point Y (unused).
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point `(nx, ny)` on the bottom straight span.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(piece_bottom(50.0, 48.0, 10.0, 10.0, 80.0, 40.0, 4.0), (50.0, 50.0));
/// ```
#[inline]
fn piece_bottom(px: f32, _py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> (f32, f32) {
    let inner_l = x + r;
    let inner_r = x + w - r;
    (px.clamp(inner_l, inner_r), y + h)
}

/// Returns the nearest outline point on the left straight edge of a rounded rectangle.
///
/// # Arguments
/// * `_px` - Sample point X (unused).
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `_w` - Rectangle width (unused).
/// * `h` - Rectangle height.
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point `(nx, ny)` on the left straight span.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// assert_eq!(piece_left(12.0, 25.0, 10.0, 10.0, 80.0, 40.0, 4.0), (10.0, 25.0));
/// ```
#[inline]
fn piece_left(_px: f32, py: f32, x: f32, y: f32, _w: f32, h: f32, r: f32) -> (f32, f32) {
    let inner_t = y + r;
    let inner_b = y + h - r;
    (x, py.clamp(inner_t, inner_b))
}

/// Returns the nearest outline point on the top-right quarter arc of a rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `_h` - Rectangle height (unused).
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point on the top-right quarter arc.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = piece_tr_arc(89.0, 11.0, 10.0, 10.0, 80.0, 40.0, 4.0);
/// ```
#[inline]
fn piece_tr_arc(px: f32, py: f32, x: f32, y: f32, w: f32, _h: f32, r: f32) -> (f32, f32) {
    arc_point(px, py, x + w - r, y + r, r, 1)
}

/// Returns the nearest outline point on the bottom-right quarter arc of a rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `w` - Rectangle width.
/// * `h` - Rectangle height.
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point on the bottom-right quarter arc.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = piece_br_arc(89.0, 49.0, 10.0, 10.0, 80.0, 40.0, 4.0);
/// ```
#[inline]
fn piece_br_arc(px: f32, py: f32, x: f32, y: f32, w: f32, h: f32, r: f32) -> (f32, f32) {
    arc_point(px, py, x + w - r, y + h - r, r, 2)
}

/// Returns the nearest outline point on the bottom-left quarter arc of a rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `_w` - Rectangle width (unused).
/// * `h` - Rectangle height.
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point on the bottom-left quarter arc.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = piece_bl_arc(11.0, 49.0, 10.0, 10.0, 80.0, 40.0, 4.0);
/// ```
#[inline]
fn piece_bl_arc(px: f32, py: f32, x: f32, y: f32, _w: f32, h: f32, r: f32) -> (f32, f32) {
    arc_point(px, py, x + r, y + h - r, r, 3)
}

/// Returns the nearest outline point on the top-left quarter arc of a rounded rectangle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Rectangle left X.
/// * `y` - Rectangle top Y.
/// * `_w` - Rectangle width (unused).
/// * `_h` - Rectangle height (unused).
/// * `r` - Clamped corner radius.
///
/// # Returns
/// * `(f32, f32)` - Nearest point on the top-left quarter arc.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let pt = piece_tl_arc(11.0, 11.0, 10.0, 10.0, 80.0, 40.0, 4.0);
/// ```
#[inline]
fn piece_tl_arc(px: f32, py: f32, x: f32, y: f32, _w: f32, _h: f32, r: f32) -> (f32, f32) {
    arc_point(px, py, x + r, y + r, r, 0)
}

/// Nearest point on one quarter arc of a rounded-rectangle corner circle.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `ccx` - Corner circle center X.
/// * `ccy` - Corner circle center Y.
/// * `r` - Corner radius.
/// * `quadrant` - `0` top-left, `1` top-right, `2` bottom-right, `3` bottom-left.
///
/// # Returns
/// * `(f32, f32)` - Nearest outline point on the arc.
///
/// # Errors / Exceptions
/// * None. Infallible geometry.
///
/// # Examples
/// ```ignore
/// let p = arc_point(5.0, 5.0, 10.0, 10.0, 4.0, 0);
/// ```
#[inline]
fn arc_point(px: f32, py: f32, ccx: f32, ccy: f32, r: f32, quadrant: u32) -> (f32, f32) {
    if r <= 0.0 {
        return (ccx, ccy);
    }
    let start_angle = match quadrant {
        0 => std::f32::consts::PI,
        1 => -std::f32::consts::FRAC_PI_2,
        2 => 0.0,
        _ => std::f32::consts::FRAC_PI_2,
    };
    let theta = start_angle + quarter_arc_swept(px - ccx, py - ccy, start_angle);
    (ccx + r * theta.cos(), ccy + r * theta.sin())
}

/// Returns `1.0` inside a dash run and `0.0` inside a gap for the given perimeter gauge.
///
/// The dash runs `3 * stroke_width` long and the gaps `2 * stroke_width`, with the
/// period clamped to a minimum of `6` pixels so thin strokes stay visible.
///
/// # Arguments
/// * `gauge` - Perimeter position in pixels.
/// * `perimeter` - Total outline length in pixels.
/// * `stroke_width` - Stroke thickness used to derive the dash period.
///
/// # Returns
/// * `f32` - Dash modulation factor in `0.0..=1.0`.
///
/// # Errors / Exceptions
/// * None. Infallible arithmetic.
///
/// # Examples
/// ```ignore
/// assert_eq!(dash_pattern(0.0, 100.0, 4.0), 1.0);
/// ```
pub(super) fn dash_pattern(gauge: f32, perimeter: f32, stroke_width: f32) -> f32 {
    if perimeter <= 0.0 || stroke_width <= 0.0 {
        return 1.0;
    }
    let period = (5.0 * stroke_width).max(6.0);
    let pos = (gauge / period).rem_euclid(1.0);
    let dash = (3.0 * stroke_width).max(2.0) / period;
    if pos < dash { 1.0 } else { 0.0 }
}

/// Computes the perimeter position (gauge) and total perimeter length of the nearest outline
/// point on an ellipse, walking clockwise from the top.
///
/// # Arguments
/// * `px` - Sample point X.
/// * `py` - Sample point Y.
/// * `x` - Bounding box left X.
/// * `y` - Bounding box top Y.
/// * `w` - Bounding box width.
/// * `h` - Bounding box height.
///
/// # Returns
/// * `(f32, f32)` - `(gauge, perimeter)`; `(0.0, 0.0)` when the shape is degenerate.
///
/// # Errors / Exceptions
/// * None. Infallible geometry.
///
/// # Examples
/// ```ignore
/// let (gauge, per) = ellipse_outline_gauge(50.0, 30.0, 20.0, 10.0, 60.0, 40.0);
/// ```
pub(super) fn ellipse_outline_gauge(
    px: f32,
    py: f32,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
) -> (f32, f32) {
    if w <= 0.0 || h <= 0.0 {
        return (0.0, 0.0);
    }
    let rx = w * 0.5;
    let ry = h * 0.5;
    let perimeter = std::f32::consts::PI * (rx + ry);
    if perimeter <= 0.0 {
        return (0.0, 0.0);
    }
    let cx = x + rx;
    let cy = y + ry;
    let phi = ((py - cy) / ry).atan2((px - cx) / rx);
    // Gauge starts at the top (phi = -pi/2) and wraps into [0, TAU) clockwise.
    let swept = (phi + std::f32::consts::FRAC_PI_2).rem_euclid(std::f32::consts::TAU);
    let gauge = swept * (perimeter / std::f32::consts::TAU);
    (gauge, perimeter)
}
