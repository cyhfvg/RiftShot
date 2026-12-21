//! Double-buffered Editor canvas frame painter, FastStone-style black dashed selection renderer,
//! and feathered circular Eraser brush overlay.

use std::mem::size_of;
use std::ptr;
use std::sync::Arc;

use riftshot_core::annotate::{
    DragPatch, Point2D, ResizeHandlePoint, SelectionOutline, eraser_nib_diameter,
};
use riftshot_core::capture_math::ResizeHandle;
use riftshot_core::image_buf::RgbaColor;
use windows_sys::Win32::Foundation::{POINT, RECT};
use windows_sys::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CreatePen, DIB_RGB_COLORS, DeleteObject, Ellipse,
    GetStockObject, HALFTONE, HDC, LineTo, MoveToEx, NULL_BRUSH, PS_DASH, Polyline, Rectangle,
    RoundRect, SRCCOPY, SelectObject, SetBkMode, SetStretchBltMode, StretchDIBits, TRANSPARENT,
};

use super::WinEditorTool;
use crate::modern_ui::DesignTokens;
use crate::modern_ui::win32::OffscreenDib;
use crate::ui::{CanvasViewport, UiRect, rgb_to_colorref, scale_for_dpi};

/// Immutable snapshot of active tab state required to paint one Editor canvas frame.
pub(super) struct CanvasPaintSnapshot {
    pub(super) img_w: i32,
    pub(super) img_h: i32,
    pub(super) dpi: u32,
    pub(super) rendered_bgra: Arc<Vec<u8>>,
    pub(super) preview_pts: Vec<Point2D>,
    pub(super) active_tool: WinEditorTool,
    pub(super) stroke_width: f32,
    pub(super) vp: CanvasViewport,
    pub(super) selected_outlines: Vec<SelectionOutline>,
    pub(super) selected_handles: Vec<ResizeHandlePoint>,
    pub(super) hover_handle: Option<ResizeHandle>,
    pub(super) hover_outline: bool,
    pub(super) hover_preview_outline: Option<SelectionOutline>,
    pub(super) hover_image_pt: Option<Point2D>,
}

/// Computes the zoomed screen-space radius (in client pixels) for the active Eraser nib.
///
/// # Arguments
/// * `stroke_width` - Selected toolbar stroke width in image pixels.
/// * `vp` - Active zoomed [`CanvasViewport`].
///
/// # Returns
/// * `f32` - Screen-space Eraser nib radius (`>= 2.0`).
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let r = eraser_screen_radius(5.0, &vp);
/// ```
pub(super) fn eraser_screen_radius(stroke_width: f32, vp: &CanvasViewport) -> f32 {
    let zoom = (vp.zoom_millis as f32 / 1000.0).max(0.1);
    (eraser_nib_diameter(stroke_width) * 0.5 * zoom).max(2.0)
}

/// Computes a padded Win32 client `RECT` enclosing the feathered Eraser circle around `image_pt`.
///
/// # Arguments
/// * `vp` - Active zoomed [`CanvasViewport`].
/// * `image_pt` - Circle center in image pixels.
/// * `stroke_width` - Selected toolbar stroke width in image pixels.
///
/// # Returns
/// * `RECT` - Client-space dirty rectangle suitable for `InvalidateRect`.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let rc = eraser_circle_dirty_rect(&vp, pt, 5.0);
/// ```
pub(super) fn eraser_circle_dirty_rect(
    vp: &CanvasViewport,
    image_pt: Point2D,
    stroke_width: f32,
) -> RECT {
    let (sx, sy) = vp.image_to_screen(image_pt.x, image_pt.y);
    let r = eraser_screen_radius(stroke_width, vp).ceil() as i32 + 10;
    RECT {
        left: sx.saturating_sub(r),
        top: sy.saturating_sub(r),
        right: sx.saturating_add(r),
        bottom: sy.saturating_add(r),
    }
}

/// Unions two Win32 client `RECT`s into their smallest enclosing rectangle.
///
/// # Arguments
/// * `a` - First rectangle.
/// * `b` - Second rectangle.
///
/// # Returns
/// * `RECT` - Bounding union rectangle.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// let combined = union_win_rects(r1, r2);
/// ```
pub(super) fn union_win_rects(a: RECT, b: RECT) -> RECT {
    RECT {
        left: a.left.min(b.left),
        top: a.top.min(b.top),
        right: a.right.max(b.right),
        bottom: a.bottom.max(b.bottom),
    }
}

/// Renders one complete double-buffered Editor canvas frame onto `hdc`.
///
/// Paints the `#f5f5f7` Parchment studio background, the single `DESIGN.md` product drop-shadow,
/// the composited screenshot, live gesture previews, FastStone-style black dashed selection
/// indicators, and the feathered circular Eraser cursor indicator.
///
/// # Arguments
/// * `hdc` - Paint device context returned by `BeginPaint`.
/// * `cw` - Canvas client width in pixels.
/// * `ch` - Canvas client height in pixels.
/// * `snap` - Optional active tab snapshot (`None` clears to Parchment).
///
/// # Returns
/// * `()` - Presents completed backbuffer onto `hdc`.
///
/// # Safety
/// * `hdc` must be a valid live GDI paint device context.
///
/// # Errors / Exceptions
/// * None.
///
/// # Examples
/// ```ignore
/// unsafe { paint_editor_canvas(hdc, cw, ch, paint_data) };
/// ```
pub(super) unsafe fn paint_editor_canvas(
    hdc: HDC,
    cw: i32,
    ch: i32,
    snap: Option<CanvasPaintSnapshot>,
) {
    // SAFETY: Allocating 32bpp top-down DIB compatible with `hdc`.
    let Some(mut dib) = (unsafe { OffscreenDib::create(hdc, cw, ch) }) else {
        return;
    };

    {
        let mut surf = dib.surface();
        surf.clear(DesignTokens::CANVAS_PARCHMENT);
        if let Some(ref s) = snap {
            surf.draw_product_shadow(
                UiRect::new(s.vp.origin_x, s.vp.origin_y, s.vp.draw_w, s.vp.draw_h),
                0.0,
                s.dpi,
            );
        }
    }

    if let Some(s) = snap {
        let mem_dc = dib.hdc();
        // SAFETY: Blitting composited BGRA screenshot and GDI rubber-band preview onto `mem_dc`.
        unsafe {
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
            bmi.bmiHeader.biWidth = s.img_w;
            bmi.bmiHeader.biHeight = -s.img_h;
            bmi.bmiHeader.biPlanes = 1;
            bmi.bmiHeader.biBitCount = 32;
            bmi.bmiHeader.biCompression = BI_RGB;

            SetStretchBltMode(mem_dc, HALFTONE);
            StretchDIBits(
                mem_dc,
                s.vp.origin_x,
                s.vp.origin_y,
                s.vp.draw_w,
                s.vp.draw_h,
                0,
                0,
                s.img_w,
                s.img_h,
                s.rendered_bgra.as_ptr().cast(),
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );

            if s.active_tool != WinEditorTool::Eraser
                && s.preview_pts.len() >= 2
                && let (Some(&first), Some(&last)) = (s.preview_pts.first(), s.preview_pts.last())
            {
                let pen = CreatePen(PS_DASH, 1, rgb_to_colorref(DesignTokens::PRIMARY));
                let old_pen = SelectObject(mem_dc, pen);
                let old_brush = SelectObject(mem_dc, GetStockObject(NULL_BRUSH));
                SetBkMode(mem_dc, TRANSPARENT as i32);

                match s.active_tool {
                    WinEditorTool::Highlighter
                    | WinEditorTool::Pen
                    | WinEditorTool::Eraser
                    | WinEditorTool::MosaicBrush
                    | WinEditorTool::BlurBrush => {
                        let win_pts: Vec<POINT> = s
                            .preview_pts
                            .iter()
                            .map(|p| {
                                let (sx, sy) = s.vp.image_to_screen(p.x, p.y);
                                POINT { x: sx, y: sy }
                            })
                            .collect();
                        Polyline(mem_dc, win_pts.as_ptr(), win_pts.len() as i32);
                    }
                    WinEditorTool::Line | WinEditorTool::Arrow => {
                        let (x0, y0) = s.vp.image_to_screen(first.x, first.y);
                        let (x1, y1) = s.vp.image_to_screen(last.x, last.y);
                        MoveToEx(mem_dc, x0, y0, ptr::null_mut());
                        LineTo(mem_dc, x1, y1);
                    }
                    WinEditorTool::Ellipse => {
                        let (x0, y0) = s.vp.image_to_screen(first.x, first.y);
                        let (x1, y1) = s.vp.image_to_screen(last.x, last.y);
                        Ellipse(mem_dc, x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
                    }
                    WinEditorTool::RoundedRect => {
                        let (x0, y0) = s.vp.image_to_screen(first.x, first.y);
                        let (x1, y1) = s.vp.image_to_screen(last.x, last.y);
                        let radius = scale_for_dpi(6, s.dpi);
                        RoundRect(
                            mem_dc,
                            x0.min(x1),
                            y0.min(y1),
                            x0.max(x1),
                            y0.max(y1),
                            radius,
                            radius,
                        );
                    }
                    _ => {
                        let (x0, y0) = s.vp.image_to_screen(first.x, first.y);
                        let (x1, y1) = s.vp.image_to_screen(last.x, last.y);
                        Rectangle(mem_dc, x0.min(x1), y0.min(y1), x0.max(x1), y0.max(y1));
                    }
                }

                SelectObject(mem_dc, old_pen);
                SelectObject(mem_dc, old_brush);
                if !pen.is_null() {
                    DeleteObject(pen);
                }
            }
        }

        // Sub-pixel AA overlay pass: Eraser stroke/feathered circle + FastStone black dashed selections
        {
            let mut surf = dib.surface();
            if s.active_tool == WinEditorTool::Eraser && s.preview_pts.len() >= 2 {
                let nib_diam = (eraser_screen_radius(s.stroke_width, &s.vp) * 2.0).max(4.0);
                let trail_col = RgbaColor::new(255, 255, 255, 118);
                for seg in s.preview_pts.windows(2) {
                    let (x0, y0) = s.vp.image_to_screen(seg[0].x, seg[0].y);
                    let (x1, y1) = s.vp.image_to_screen(seg[1].x, seg[1].y);
                    surf.draw_aa_line(
                        x0 as f32, y0 as f32, x1 as f32, y1 as f32, nib_diam, trail_col,
                    );
                }
            }

            if !s.selected_outlines.is_empty() || s.hover_preview_outline.is_some() {
                let dash_len = scale_for_dpi(4, s.dpi).max(3) as f32;
                let gap_len = scale_for_dpi(3, s.dpi).max(2) as f32;
                if let Some(preview) = s.hover_preview_outline {
                    match preview {
                        SelectionOutline::Rect { x, y, w, h } if w > 0 && h > 0 => {
                            let (x0, y0) = s.vp.image_to_screen(x as f32, y as f32);
                            let (x1, y1) = s.vp.image_to_screen((x + w) as f32, (y + h) as f32);
                            let left = x0.min(x1);
                            let top = y0.min(y1);
                            surf.draw_dashed_rect(
                                UiRect::new(
                                    left,
                                    top,
                                    (x0.max(x1) - left).max(1),
                                    (y0.max(y1) - top).max(1),
                                ),
                                dash_len,
                                gap_len,
                            );
                        }
                        SelectionOutline::Line { start, end } => {
                            let (x0, y0) = s.vp.image_to_screen(start.x, start.y);
                            let (x1, y1) = s.vp.image_to_screen(end.x, end.y);
                            surf.draw_dashed_line(
                                x0 as f32, y0 as f32, x1 as f32, y1 as f32, dash_len, gap_len,
                            );
                        }
                        SelectionOutline::Rect { .. } => {}
                    }
                }
                for outline in &s.selected_outlines {
                    match *outline {
                        SelectionOutline::Rect { x, y, w, h } => {
                            if w <= 0 || h <= 0 {
                                continue;
                            }
                            let (x0, y0) = s.vp.image_to_screen(x as f32, y as f32);
                            let (x1, y1) = s.vp.image_to_screen((x + w) as f32, (y + h) as f32);
                            let left = x0.min(x1);
                            let top = y0.min(y1);
                            let width = (x0.max(x1) - left).max(1);
                            let height = (y0.max(y1) - top).max(1);
                            surf.draw_dashed_rect(
                                UiRect::new(left, top, width, height),
                                dash_len,
                                gap_len,
                            );
                            if s.hover_outline {
                                surf.draw_dashed_rect(
                                    UiRect::new(
                                        left.saturating_sub(1),
                                        top.saturating_sub(1),
                                        width.saturating_add(2),
                                        height.saturating_add(2),
                                    ),
                                    dash_len,
                                    gap_len,
                                );
                            }
                        }
                        SelectionOutline::Line { start, end } => {
                            let (x0, y0) = s.vp.image_to_screen(start.x, start.y);
                            let (x1, y1) = s.vp.image_to_screen(end.x, end.y);
                            surf.draw_dashed_line(
                                x0 as f32, y0 as f32, x1 as f32, y1 as f32, dash_len, gap_len,
                            );
                            if s.hover_outline {
                                surf.draw_dashed_line(
                                    x0 as f32, y0 as f32, x1 as f32, y1 as f32, dash_len, gap_len,
                                );
                            }
                        }
                    }
                }
                if s.selected_outlines.len() == 1 {
                    for handle in &s.selected_handles {
                        let (sx, sy) = s.vp.image_to_screen(handle.point.x, handle.point.y);
                        let sx = sx as f32;
                        let sy = sy as f32;
                        let hovered = s.hover_handle == Some(handle.handle);
                        let half = scale_for_dpi(if hovered { 6 } else { 4 }, s.dpi).max(2) as f32;
                        let core_half =
                            scale_for_dpi(if hovered { 3 } else { 2 }, s.dpi).max(1) as f32;
                        surf.fill_rect(
                            UiRect::new(
                                (sx - half) as i32,
                                (sy - half) as i32,
                                (half * 2.0) as i32,
                                (half * 2.0) as i32,
                            ),
                            DesignTokens::PRIMARY,
                        );
                        surf.fill_rect(
                            UiRect::new(
                                (sx - core_half) as i32,
                                (sy - core_half) as i32,
                                (core_half * 2.0) as i32,
                                (core_half * 2.0) as i32,
                            ),
                            RgbaColor::white(),
                        );
                    }
                }
            }

            if s.active_tool == WinEditorTool::Eraser
                && let Some(pt) = s.hover_image_pt
            {
                let (hx, hy) = s.vp.image_to_screen(pt.x, pt.y);
                let radius = eraser_screen_radius(s.stroke_width, &s.vp);
                surf.draw_feathered_circle(hx as f32, hy as f32, radius);
            }
        }
    }

    // SAFETY: Blitting completed backbuffer onto `hdc`.
    unsafe {
        dib.present(hdc);
    }
}

/// Copies one RGBA drag patch into a tightly packed top-down BGRA buffer.
///
/// # Arguments
/// * `bgra` - Full-image BGRA8 pixels, `img_w * height * 4` bytes.
/// * `img_w` - Image width in pixels.
/// * `patch` - Dirty rectangle produced by [`DragPatch`].
///
/// # Returns
/// * `bool` - `true` when every patched row fit in `bgra`.
///
/// # Errors / Exceptions
/// * None. A short buffer or negative origin returns `false` without writing past `bgra`.
///
/// # Examples
/// ```ignore
/// patch_rendered_bgra(&mut rendered, width, &patch);
/// ```
pub(super) fn patch_rendered_bgra(bgra: &mut [u8], img_w: u32, patch: &DragPatch) -> bool {
    if patch.width == 0 || patch.height == 0 {
        return true;
    }
    if patch.x < 0 || patch.y < 0 {
        return false;
    }
    let row_bytes = patch.width as usize * 4;
    let stride = img_w as usize * 4;
    if patch.rgba.len() < row_bytes * patch.height as usize {
        return false;
    }
    for row in 0..patch.height as usize {
        let dst = (patch.y as usize + row) * stride + patch.x as usize * 4;
        let end = dst + row_bytes;
        if end > bgra.len() {
            return false;
        }
        let src = row * row_bytes;
        for col in 0..patch.width as usize {
            let s = src + col * 4;
            let d = dst + col * 4;
            bgra[d] = patch.rgba[s + 2];
            bgra[d + 1] = patch.rgba[s + 1];
            bgra[d + 2] = patch.rgba[s];
            bgra[d + 3] = patch.rgba[s + 3];
        }
    }
    true
}
