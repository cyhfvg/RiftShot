//! C ABI export for cross-monitor virtual-desktop cropping.

use crate::capture_math::LogicalRect;
use crate::error::CoreResult;
use crate::image_buf::RgbaImage;
use crate::virtual_desktop::{MonitorFrame, crop_virtual_desktop_selection};

use super::{RiftShotImageResult, RiftShotRgbaSlice, ffi_guard_image, read_bytes, read_c_str};

/// One physical monitor passed from Swift into [`riftshot_crop_virtual_desktop`].
///
/// Field order mirrors [`RiftShotRgbaSlice`] followed by the monitor's logical geometry
/// and scale factor so Swift can build the array without a per-monitor struct type.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
pub struct RiftShotMonitorFrame {
    /// Pointer to row-major RGBA8 pixels (`width * height * 4` bytes).
    pub image: RiftShotRgbaSlice,
    /// Monitor top-left origin X in virtual desktop logical points.
    pub origin_x: f64,
    /// Monitor top-left origin Y in virtual desktop logical points.
    pub origin_y: f64,
    /// Monitor width in logical points.
    pub width: f64,
    /// Monitor height in logical points.
    pub height: f64,
    /// Backing pixel scale factor (`1.0`, `1.5`, `2.0`, ...).
    pub scale_factor: f64,
}

impl RiftShotMonitorFrame {
    /// Converts C ABI fields into a borrowed [`MonitorFrame`].
    ///
    /// # Arguments
    /// * `selection` - Selection rectangle in global virtual-desktop logical coordinates.
    ///
    /// # Returns
    /// * `CoreResult<MonitorFrame>` - Borrowed monitor descriptor ready for cropping.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::BufferSizeMismatch`] when the RGBA slice length does not
    ///   match `width * height * 4`.
    ///
    /// # Examples
    /// ```ignore
    /// let frame = RiftShotMonitorFrame::borrow(monitors[0])?;
    /// ```
    /// Returns the monitor's frozen RGBA8 image.
    ///
    /// # Arguments
    /// * None. Reads `self.image`.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Owned monitor capture.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::BufferSizeMismatch`] when the RGBA slice length does not
    ///   match `width * height * 4`.
    ///
    /// # Examples
    /// ```ignore
    /// let image = RiftShotMonitorFrame::borrow_image(monitors[0])?;
    /// ```
    unsafe fn borrow_image(&self) -> CoreResult<RgbaImage> {
        // SAFETY: Caller guarantees `self.image` is readable for `self.image.len` bytes.
        let slice = unsafe { read_bytes(self.image.data, self.image.len, "monitor image")? };
        RgbaImage::new(self.image.width, self.image.height, slice.to_vec())
    }
}

/// Crops a selection rectangle that may span multiple monitors using frozen per-display captures.
///
/// Builds [`MonitorFrame`] descriptors from the supplied C ABI array and delegates to
/// [`crop_virtual_desktop_selection`], which composites the intersected regions onto a canvas
/// sampled at the highest intersected scale factor.
///
/// # Arguments
/// * `selection_json` - NUL-terminated UTF-8 JSON for [`LogicalRect`] in virtual-desktop coordinates.
/// * `monitors` - Pointer to `count` [`RiftShotMonitorFrame`] entries covering the desktop.
/// * `count` - Number of monitor frames in `monitors`.
///
/// # Returns
/// * [`RiftShotImageResult`] - Seamlessly composited RGBA8 crop on success.
///
/// # Safety
/// * `selection_json` must be a valid NUL-terminated C string, and every `monitors[i].image`
///   pointer must be readable for `monitors[i].image.len` bytes for the duration of the call.
///
/// # Errors / Exceptions
/// * Returns non-zero `code` (`NullPointer`, `InvalidUtf8`, `InvalidJson`, `BufferSizeMismatch`,
///   `EmptySelection`, `InvalidScaleFactor`) on invalid input.
///
/// # Examples
/// ```ignore
/// let res = unsafe { riftshot_crop_virtual_desktop(sel_cstr, monitors.as_ptr(), monitors.len()) };
/// ```
#[unsafe(no_mangle)]
pub unsafe extern "C" fn riftshot_crop_virtual_desktop(
    selection_json: *const std::ffi::c_char,
    monitors: *const RiftShotMonitorFrame,
    count: usize,
) -> RiftShotImageResult {
    ffi_guard_image(|| {
        // SAFETY: Caller guarantees a valid NUL-terminated C string.
        let sel_str = unsafe { read_c_str(selection_json, "selection_json") }?;
        let selection: LogicalRect = serde_json::from_str(sel_str)?;

        if monitors.is_null() {
            return Err(crate::error::CoreError::NullPointer {
                name: "monitors".to_string(),
            });
        }
        // SAFETY: Caller guarantees `count` valid, contiguous, aligned `RiftShotMonitorFrame` entries.
        let frames = unsafe { std::slice::from_raw_parts(monitors, count) };
        let mut images: Vec<RgbaImage> = Vec::with_capacity(count);
        for frame in frames {
            // SAFETY: `frame.image` is valid for `frame.image.len` bytes for the call duration.
            images.push(unsafe { frame.borrow_image() }?);
        }
        let borrowed: Vec<MonitorFrame> = frames
            .iter()
            .zip(images.iter())
            .map(|(frame, image)| MonitorFrame {
                logical_bounds: LogicalRect::new(
                    frame.origin_x,
                    frame.origin_y,
                    frame.width,
                    frame.height,
                ),
                scale_factor: frame.scale_factor,
                image,
            })
            .collect();
        crop_virtual_desktop_selection(selection, &borrowed)
    })
}
