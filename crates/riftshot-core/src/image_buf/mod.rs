//! RGBA8 pixel buffer representation, color utilities, alpha blending, and resampling.

mod color;

pub use color::RgbaColor;

use crate::error::{CoreError, CoreResult};

/// Validated RGBA8 image buffer stored in row-major top-down order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RgbaImage {
    width: u32,
    height: u32,
    data: Vec<u8>,
}

impl RgbaImage {
    /// Creates a new [`RgbaImage`] after validating non-zero dimensions and exact byte length.
    ///
    /// # Arguments
    /// * `width` - Image width in pixels (must be `>= 1`).
    /// * `height` - Image height in pixels (must be `>= 1`).
    /// * `data` - Row-major RGBA8 pixel bytes (`width * height * 4` bytes).
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Validated image buffer.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `width == 0`, `height == 0`, or byte count overflows `usize`.
    /// * Returns [`CoreError::BufferSizeMismatch`] if `data.len() != width * height * 4`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::RgbaImage;
    ///
    /// let img = RgbaImage::new(2, 2, vec![255; 16]).unwrap();
    /// assert_eq!((img.width(), img.height()), (2, 2));
    /// ```
    pub fn new(width: u32, height: u32, data: Vec<u8>) -> CoreResult<Self> {
        let expected = checked_rgba_len(width, height)?;
        if data.len() != expected {
            return Err(CoreError::BufferSizeMismatch {
                expected,
                actual: data.len(),
            });
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Creates a new [`RgbaImage`] filled uniformly with a single color.
    ///
    /// # Arguments
    /// * `width` - Image width in pixels (must be `>= 1`).
    /// * `height` - Image height in pixels (must be `>= 1`).
    /// * `color` - Fill color applied to every pixel.
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Newly allocated image filled with `color`.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `width == 0`, `height == 0`, or size overflows `usize`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(4, 3, RgbaColor::white()).unwrap();
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::white()));
    /// ```
    pub fn filled(width: u32, height: u32, color: RgbaColor) -> CoreResult<Self> {
        let expected = checked_rgba_len(width, height)?;
        let mut data = vec![0u8; expected];
        let px = color.to_array();
        for chunk in data.chunks_exact_mut(4) {
            chunk.copy_from_slice(&px);
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Creates a new fully transparent [`RgbaImage`].
    ///
    /// # Arguments
    /// * `width` - Image width in pixels (must be `>= 1`).
    /// * `height` - Image height in pixels (must be `>= 1`).
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Zero-initialized transparent image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `width == 0`, `height == 0`, or size overflows `usize`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::transparent(2, 2).unwrap();
    /// assert_eq!(img.pixel(1, 1), Some(RgbaColor::transparent()));
    /// ```
    pub fn transparent(width: u32, height: u32) -> CoreResult<Self> {
        let expected = checked_rgba_len(width, height)?;
        Ok(Self {
            width,
            height,
            data: vec![0; expected],
        })
    }

    /// Returns the image width in pixels.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    ///
    /// # Returns
    /// * `u32` - Width in pixels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(10, 5, RgbaColor::black()).unwrap();
    /// assert_eq!(img.width(), 10);
    /// ```
    #[must_use]
    pub const fn width(&self) -> u32 {
        self.width
    }

    /// Returns the image height in pixels.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    ///
    /// # Returns
    /// * `u32` - Height in pixels.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(10, 5, RgbaColor::black()).unwrap();
    /// assert_eq!(img.height(), 5);
    /// ```
    #[must_use]
    pub const fn height(&self) -> u32 {
        self.height
    }

    /// Borrows the raw RGBA8 byte buffer.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    ///
    /// # Returns
    /// * `&[u8]` - Contiguous row-major RGBA8 slice.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(2, 2, RgbaColor::black()).unwrap();
    /// assert_eq!(img.as_bytes().len(), 16);
    /// ```
    #[must_use]
    pub fn as_bytes(&self) -> &[u8] {
        &self.data
    }

    /// Mutably borrows the raw RGBA8 byte buffer.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable image reference.
    ///
    /// # Returns
    /// * `&mut [u8]` - Contiguous mutable row-major RGBA8 slice.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible getter.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(1, 1, RgbaColor::black()).unwrap();
    /// img.as_bytes_mut()[0] = 42;
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::rgb(42, 0, 0)));
    /// ```
    #[must_use]
    pub fn as_bytes_mut(&mut self) -> &mut [u8] {
        &mut self.data
    }

    /// Consumes the image and returns its backing RGBA8 byte vector.
    ///
    /// # Arguments
    /// * `self` - Owned image buffer.
    ///
    /// # Returns
    /// * `Vec<u8>` - Underlying row-major RGBA8 bytes.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible conversion.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let bytes = RgbaImage::filled(1, 1, RgbaColor::white()).unwrap().into_bytes();
    /// assert_eq!(bytes, vec![255, 255, 255, 255]);
    /// ```
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.data
    }

    /// Reads the pixel at `(x, y)`, returning `None` if out of bounds.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    /// * `x` - Horizontal pixel coordinate (`0..width`).
    /// * `y` - Vertical pixel coordinate (`0..height`).
    ///
    /// # Returns
    /// * `Option<RgbaColor>` - Pixel color if in bounds, or `None` otherwise.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds reads return `None`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let img = RgbaImage::filled(2, 2, RgbaColor::rgb(10, 20, 30)).unwrap();
    /// assert_eq!(img.pixel(1, 1), Some(RgbaColor::rgb(10, 20, 30)));
    /// assert_eq!(img.pixel(2, 0), None);
    /// ```
    #[must_use]
    #[inline]
    pub fn pixel(&self, x: u32, y: u32) -> Option<RgbaColor> {
        let idx = self.pixel_offset(x, y)?;
        Some(RgbaColor::new(
            self.data[idx],
            self.data[idx + 1],
            self.data[idx + 2],
            self.data[idx + 3],
        ))
    }

    /// Overwrites the pixel at `(x, y)` directly if in bounds.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable image reference.
    /// * `x` - Horizontal pixel coordinate.
    /// * `y` - Vertical pixel coordinate.
    /// * `color` - Replacement RGBA color.
    ///
    /// # Returns
    /// * `bool` - `true` if the pixel was in bounds and written; `false` otherwise.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds writes are safely ignored.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::transparent(2, 2).unwrap();
    /// assert!(img.set_pixel(0, 1, RgbaColor::white()));
    /// assert!(!img.set_pixel(5, 5, RgbaColor::white()));
    /// ```
    #[inline]
    pub fn set_pixel(&mut self, x: u32, y: u32, color: RgbaColor) -> bool {
        let Some(idx) = self.pixel_offset(x, y) else {
            return false;
        };
        self.data[idx] = color.r;
        self.data[idx + 1] = color.g;
        self.data[idx + 2] = color.b;
        self.data[idx + 3] = color.a;
        true
    }

    /// Alpha-blends `color` over the existing pixel at `(x, y)` using Porter-Duff source-over compositing.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable target image.
    /// * `x` - Signed horizontal coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `y` - Signed vertical coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `color` - Source RGBA color.
    /// * `coverage` - Additional anti-aliasing coverage in `0.0..=1.0`.
    ///
    /// # Returns
    /// * `()` - Updates pixel in place when in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Coordinates outside image bounds are safely clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(4, 4, RgbaColor::black()).unwrap();
    /// img.blend_pixel_coverage(1, 1, RgbaColor::new(255, 0, 0, 255), 0.5);
    /// let px = img.pixel(1, 1).unwrap();
    /// assert!(px.r >= 127 && px.r <= 128);
    /// ```
    #[inline]
    pub fn blend_pixel_coverage(&mut self, x: i32, y: i32, color: RgbaColor, coverage: f32) {
        if x < 0 || y < 0 || coverage <= 0.0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        let Some(idx) = self.pixel_offset(ux, uy) else {
            return;
        };

        let sa = (f32::from(color.a) / 255.0) * coverage.clamp(0.0, 1.0);
        if sa <= 0.0 {
            return;
        }
        if sa >= 1.0 {
            self.data[idx] = color.r;
            self.data[idx + 1] = color.g;
            self.data[idx + 2] = color.b;
            self.data[idx + 3] = 255;
            return;
        }

        let da = f32::from(self.data[idx + 3]) / 255.0;
        let out_a = sa + da * (1.0 - sa);
        if out_a <= 0.0 {
            return;
        }

        let sr = f32::from(color.r);
        let sg = f32::from(color.g);
        let sb = f32::from(color.b);
        let dr = f32::from(self.data[idx]);
        let dg = f32::from(self.data[idx + 1]);
        let db = f32::from(self.data[idx + 2]);

        let inv_sa = 1.0 - sa;
        let r = (sr * sa + dr * da * inv_sa) / out_a;
        let g = (sg * sa + dg * da * inv_sa) / out_a;
        let b = (sb * sa + db * da * inv_sa) / out_a;

        self.data[idx] = r.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Restores the pixel at `(x, y)` toward `base` by `coverage` (`0.0..=1.0`), erasing overlaid annotations.
    ///
    /// Interpolates in premultiplied RGBA space so opaque screenshots stay fully opaque (`a = 255`)
    /// without dark fringes along anti-aliased eraser edges.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable target composite image.
    /// * `x` - Signed horizontal coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `y` - Signed vertical coordinate (negative or out-of-bounds coordinates are clipped).
    /// * `base` - Original unmodified base screenshot pixel at `(x, y)`.
    /// * `coverage` - Erase strength in `0.0..=1.0` (`1.0` fully restores `base`).
    ///
    /// # Returns
    /// * `()` - Updates pixel in place when in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Coordinates outside image bounds are safely clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(2, 2, RgbaColor::black()).unwrap();
    /// img.restore_pixel_coverage(0, 0, RgbaColor::white(), 1.0);
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::white()));
    /// ```
    #[inline]
    pub fn restore_pixel_coverage(&mut self, x: i32, y: i32, base: RgbaColor, coverage: f32) {
        if x < 0 || y < 0 || coverage <= 0.0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        let Some(idx) = self.pixel_offset(ux, uy) else {
            return;
        };

        let cov = coverage.clamp(0.0, 1.0);
        if cov >= 1.0 {
            self.data[idx] = base.r;
            self.data[idx + 1] = base.g;
            self.data[idx + 2] = base.b;
            self.data[idx + 3] = base.a;
            return;
        }

        let keep = 1.0 - cov;
        let da = f32::from(self.data[idx + 3]) / 255.0;
        let ba = f32::from(base.a) / 255.0;
        let out_a = da * keep + ba * cov;
        if out_a <= 0.0 {
            self.data[idx] = 0;
            self.data[idx + 1] = 0;
            self.data[idx + 2] = 0;
            self.data[idx + 3] = 0;
            return;
        }

        let r = (f32::from(self.data[idx]) * da * keep + f32::from(base.r) * ba * cov) / out_a;
        let g = (f32::from(self.data[idx + 1]) * da * keep + f32::from(base.g) * ba * cov) / out_a;
        let b = (f32::from(self.data[idx + 2]) * da * keep + f32::from(base.b) * ba * cov) / out_a;

        self.data[idx] = r.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 1] = g.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = b.round().clamp(0.0, 255.0) as u8;
        self.data[idx + 3] = (out_a * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Blends a fluorescent highlighter tint over `(x, y)` using multiply-style darkening so dark text remains crisp.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable target image.
    /// * `x` - Signed horizontal coordinate.
    /// * `y` - Signed vertical coordinate.
    /// * `color` - Highlighter color (alpha controls tint strength).
    /// * `coverage` - Anti-aliasing coverage in `0.0..=1.0`.
    ///
    /// # Returns
    /// * `()` - Updates pixel in place when in bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Out-of-bounds coordinates are clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(2, 2, RgbaColor::white()).unwrap();
    /// img.blend_highlighter_pixel(0, 0, RgbaColor::new(255, 255, 0, 128), 1.0);
    /// let px = img.pixel(0, 0).unwrap();
    /// assert_eq!(px.r, 255);
    /// assert!(px.b < 200);
    /// ```
    #[inline]
    pub fn blend_highlighter_pixel(&mut self, x: i32, y: i32, color: RgbaColor, coverage: f32) {
        if x < 0 || y < 0 || coverage <= 0.0 {
            return;
        }
        let ux = x as u32;
        let uy = y as u32;
        let Some(idx) = self.pixel_offset(ux, uy) else {
            return;
        };

        let strength = (f32::from(color.a) / 255.0) * coverage.clamp(0.0, 1.0);
        if strength <= 0.0 {
            return;
        }

        let dr = f32::from(self.data[idx]) / 255.0;
        let dg = f32::from(self.data[idx + 1]) / 255.0;
        let db = f32::from(self.data[idx + 2]) / 255.0;
        let sr = f32::from(color.r) / 255.0;
        let sg = f32::from(color.g) / 255.0;
        let sb = f32::from(color.b) / 255.0;

        let mr = dr * sr;
        let mg = dg * sg;
        let mb = db * sb;

        let out_r = dr + (mr - dr) * strength;
        let out_g = dg + (mg - dg) * strength;
        let out_b = db + (mb - db) * strength;

        self.data[idx] = (out_r * 255.0).round().clamp(0.0, 255.0) as u8;
        self.data[idx + 1] = (out_g * 255.0).round().clamp(0.0, 255.0) as u8;
        self.data[idx + 2] = (out_b * 255.0).round().clamp(0.0, 255.0) as u8;
    }

    /// Copies pixels from `src` onto `self` starting at `(dst_x, dst_y)` using Porter-Duff source-over blending.
    ///
    /// # Arguments
    /// * `&mut self` - Destination image buffer.
    /// * `src` - Source image to blit.
    /// * `dst_x` - Destination top-left X pixel coordinate.
    /// * `dst_y` - Destination top-left Y pixel coordinate.
    ///
    /// # Returns
    /// * `()` - Copies all overlapping pixels into `self`.
    ///
    /// # Errors / Exceptions
    /// * None. Pixels outside destination bounds are safely clipped.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut dst = RgbaImage::filled(4, 4, RgbaColor::black()).unwrap();
    /// let src = RgbaImage::filled(2, 2, RgbaColor::white()).unwrap();
    /// dst.blit_over(&src, 1, 1);
    /// assert_eq!(dst.pixel(1, 1), Some(RgbaColor::white()));
    /// assert_eq!(dst.pixel(0, 0), Some(RgbaColor::black()));
    /// ```
    pub fn blit_over(&mut self, src: &Self, dst_x: u32, dst_y: u32) {
        if dst_x >= self.width || dst_y >= self.height || src.width == 0 || src.height == 0 {
            return;
        }
        let copy_w = src.width.min(self.width - dst_x) as usize;
        let copy_h = src.height.min(self.height - dst_y) as usize;
        let src_stride = src.width as usize * 4;
        let dst_stride = self.width as usize * 4;
        let dst_x = dst_x as usize;
        let dst_y = dst_y as usize;
        for row in 0..copy_h {
            let src_off = row * src_stride;
            let dst_off = (dst_y + row) * dst_stride + dst_x * 4;
            let mut col = 0usize;
            while col < copy_w {
                let alpha = src.data[src_off + col * 4 + 3];
                if alpha == 255 {
                    let start = col;
                    col += 1;
                    while col < copy_w && src.data[src_off + col * 4 + 3] == 255 {
                        col += 1;
                    }
                    let nbytes = (col - start) * 4;
                    let from = src_off + start * 4;
                    let to = dst_off + start * 4;
                    self.data[to..to + nbytes].copy_from_slice(&src.data[from..from + nbytes]);
                } else if alpha > 0 {
                    let at = src_off + col * 4;
                    let color =
                        RgbaColor::new(src.data[at], src.data[at + 1], src.data[at + 2], alpha);
                    self.blend_pixel_coverage(
                        (dst_x + col) as i32,
                        (dst_y + row) as i32,
                        color,
                        1.0,
                    );
                    col += 1;
                } else {
                    col += 1;
                }
            }
        }
    }

    /// Writes `count` copies of `color` along one row, clipped to the image width.
    ///
    /// # Arguments
    /// * `&mut self` - Destination image.
    /// * `x` - First pixel column.
    /// * `y` - Row.
    /// * `count` - Number of pixels to write.
    /// * `color` - Color copied into every pixel of the span.
    ///
    /// # Returns
    /// * `()` - Overwrites the clipped span.
    ///
    /// # Errors / Exceptions
    /// * None. A span past the right edge is shortened. An out-of-range row is ignored.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let mut img = RgbaImage::filled(4, 1, RgbaColor::black()).unwrap();
    /// img.fill_span(1, 0, 2, RgbaColor::white());
    /// assert_eq!(img.pixel(1, 0), Some(RgbaColor::white()));
    /// assert_eq!(img.pixel(0, 0), Some(RgbaColor::black()));
    /// ```
    pub fn fill_span(&mut self, x: u32, y: u32, count: u32, color: RgbaColor) {
        if count == 0 || y >= self.height || x >= self.width {
            return;
        }
        let count = (count as usize).min(self.width as usize - x as usize);
        let start = (y as usize * self.width as usize + x as usize) * 4;
        let pixel = [color.r, color.g, color.b, color.a];
        for chunk in self.data[start..start + count * 4].chunks_exact_mut(4) {
            chunk.copy_from_slice(&pixel);
        }
    }

    /// Resizes the image to `(new_width, new_height)` using bilinear interpolation.
    ///
    /// # Arguments
    /// * `&self` - Source image buffer.
    /// * `new_width` - Target width in pixels (`>= 1`).
    /// * `new_height` - Target height in pixels (`>= 1`).
    ///
    /// # Returns
    /// * `CoreResult<RgbaImage>` - Resampled RGBA8 image.
    ///
    /// # Errors / Exceptions
    /// * Returns [`CoreError::InvalidDimensions`] if `new_width == 0`, `new_height == 0`, or size overflows `usize`.
    ///
    /// # Examples
    /// ```
    /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
    ///
    /// let src = RgbaImage::filled(4, 4, RgbaColor::rgb(100, 150, 200)).unwrap();
    /// let resized = src.resize_bilinear(8, 2).unwrap();
    /// assert_eq!((resized.width(), resized.height()), (8, 2));
    /// assert_eq!(resized.pixel(3, 1), Some(RgbaColor::rgb(100, 150, 200)));
    /// ```
    pub fn resize_bilinear(&self, new_width: u32, new_height: u32) -> CoreResult<Self> {
        if new_width == self.width && new_height == self.height {
            return Ok(self.clone());
        }
        let byte_len = checked_rgba_len(new_width, new_height)?;
        let mut out = vec![0u8; byte_len];

        let scale_x = f64::from(self.width) / f64::from(new_width);
        let scale_y = f64::from(self.height) / f64::from(new_height);
        let max_sx = self.width - 1;
        let max_sy = self.height - 1;
        let src_stride = (self.width as usize) * 4;
        let dst_stride = (new_width as usize) * 4;
        let sample = |row: &[u8], off: usize| -> [f32; 4] {
            let a = f32::from(row[off + 3]) / 255.0;
            [
                f32::from(row[off]) * a,
                f32::from(row[off + 1]) * a,
                f32::from(row[off + 2]) * a,
                f32::from(row[off + 3]),
            ]
        };

        // Precompute per-axis tap weights: exact area coverage for downsampling (`scale > 1.0`),
        // linear interpolation for upsampling or 1:1 (`scale <= 1.0`).
        let axis_taps = |dst_len: u32, src_len: u32, scale: f64| -> Vec<Vec<(u32, f32)>> {
            let max_s = src_len - 1;
            (0..dst_len)
                .map(|d| {
                    if scale > 1.0 {
                        let a = f64::from(d) * scale;
                        let b = (f64::from(d) + 1.0) * scale;
                        let s0 = (a.floor().max(0.0) as u32).min(max_s);
                        let s1_excl = (b.ceil() as u32).clamp(s0 + 1, src_len);
                        let mut taps = Vec::with_capacity((s1_excl - s0) as usize);
                        let mut total = 0.0f64;
                        for s in s0..s1_excl {
                            let cov = (b.min(f64::from(s + 1)) - a.max(f64::from(s))).max(0.0);
                            if cov > 0.0 {
                                taps.push((s, cov as f32));
                                total += cov;
                            }
                        }
                        if total > 0.0 {
                            let inv = (1.0 / total) as f32;
                            for (_, w) in &mut taps {
                                *w *= inv;
                            }
                        }
                        taps
                    } else {
                        let src_pos =
                            ((f64::from(d) + 0.5) * scale - 0.5).clamp(0.0, f64::from(max_s));
                        let s0 = src_pos.floor() as u32;
                        let s1 = (s0 + 1).min(max_s);
                        let f = (src_pos - f64::from(s0)) as f32;
                        if s0 == s1 || f <= 0.0 {
                            vec![(s0, 1.0)]
                        } else {
                            vec![(s0, 1.0 - f), (s1, f)]
                        }
                    }
                })
                .collect()
        };

        let x_taps = axis_taps(new_width, self.width, scale_x);
        let y_taps = axis_taps(new_height, self.height, scale_y);
        let _ = (max_sx, max_sy);

        for (dy, yt) in y_taps.iter().enumerate() {
            for (dx, xt) in x_taps.iter().enumerate() {
                let mut sum = [0.0f32; 4];
                for &(sy, wy) in yt {
                    let row = &self.data[sy as usize * src_stride..];
                    for &(sx, wx) in xt {
                        let w = wx * wy;
                        let s = sample(row, sx as usize * 4);
                        for ch in 0..4 {
                            sum[ch] += s[ch] * w;
                        }
                    }
                }
                let dst_off = dy * dst_stride + dx * 4;
                Self::write_straight(&mut out, dst_off, sum);
            }
        }

        Ok(Self {
            width: new_width,
            height: new_height,
            data: out,
        })
    }

    /// Writes a straight RGBA8 pixel directly at index `offset` inside `self.data`.
    ///
    /// # Arguments
    /// * `&mut self` - Mutable image buffer.
    /// * `offset` - Byte offset aligned to a 4-byte pixel boundary.
    /// * `color` - RGBA8 color value to store.
    ///
    /// # Returns
    /// * `()` - Updates four bytes in place.
    ///
    /// # Errors / Exceptions
    /// * None.
    ///
    /// # Examples
    /// ```ignore
    /// self.write_straight(0, RgbaColor::white());
    /// ```
    fn write_straight(out: &mut [u8], offset: usize, premul: [f32; 4]) {
        let alpha = premul[3].clamp(0.0, 255.0);
        for ch in 0..3 {
            let straight = if alpha > 0.0 {
                (premul[ch] * 255.0 / alpha).clamp(0.0, 255.0)
            } else {
                0.0
            };
            out[offset + ch] = straight.round() as u8;
        }
        out[offset + 3] = alpha.round() as u8;
    }

    /// Computes the byte offset for pixel `(x, y)` if in bounds.
    ///
    /// # Arguments
    /// * `&self` - Image reference.
    /// * `x` - Horizontal pixel coordinate.
    /// * `y` - Vertical pixel coordinate.
    ///
    /// # Returns
    /// * `Option<usize>` - Starting byte index in `self.data`, or `None` if out of bounds.
    ///
    /// # Errors / Exceptions
    /// * None. Infallible bounds check.
    ///
    /// # Examples
    /// ```ignore
    /// let off = img.pixel_offset(0, 0);
    /// assert_eq!(off, Some(0));
    /// ```
    #[inline]
    fn pixel_offset(&self, x: u32, y: u32) -> Option<usize> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let row = (y as usize).checked_mul(self.width as usize)?;
        let pixel_idx = row.checked_add(x as usize)?;
        pixel_idx.checked_mul(4)
    }
}

/// Computes `width * height * 4` with overflow and zero-dimension checks.
///
/// # Arguments
/// * `width` - Image width in pixels.
/// * `height` - Image height in pixels.
///
/// # Returns
/// * `CoreResult<usize>` - Exact byte length for an RGBA8 buffer.
///
/// # Errors / Exceptions
/// * Returns [`CoreError::InvalidDimensions`] if either dimension is zero or multiplication overflows `usize`.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::checked_rgba_len;
///
/// assert_eq!(checked_rgba_len(10, 20).unwrap(), 800);
/// assert!(checked_rgba_len(0, 20).is_err());
/// ```
pub fn checked_rgba_len(width: u32, height: u32) -> CoreResult<usize> {
    if width == 0 || height == 0 {
        return Err(CoreError::InvalidDimensions { width, height });
    }
    let w = usize::try_from(width).map_err(|_| CoreError::InvalidDimensions { width, height })?;
    let h = usize::try_from(height).map_err(|_| CoreError::InvalidDimensions { width, height })?;
    w.checked_mul(h)
        .and_then(|px| px.checked_mul(4))
        .ok_or(CoreError::InvalidDimensions { width, height })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_parsing_and_formatting_round_trip() {
        let parsed = RgbaColor::from_hex("#1A2B3C").expect("valid 6-digit hex");
        assert_eq!(parsed, RgbaColor::new(0x1A, 0x2B, 0x3C, 0xFF));
        assert_eq!(parsed.to_hex(), "#1A2B3CFF");

        let with_alpha = RgbaColor::from_hex("1a2b3c80").expect("valid 8-digit hex");
        assert_eq!(with_alpha.a, 0x80);
        assert!(RgbaColor::from_hex("#12345").is_err());
        assert!(RgbaColor::from_hex("#GGGGGG").is_err());
    }

    #[test]
    fn image_validation_rejects_bad_dimensions_and_lengths() {
        assert!(RgbaImage::new(0, 10, vec![]).is_err());
        assert!(RgbaImage::new(2, 2, vec![0; 12]).is_err());
    }

    #[test]
    fn bilinear_resize_preserves_solid_color() {
        let solid = RgbaImage::filled(5, 3, RgbaColor::new(40, 120, 220, 255)).expect("valid");
        let resized = solid.resize_bilinear(13, 7).expect("resize succeeds");
        assert_eq!((resized.width(), resized.height()), (13, 7));
        for y in 0..7 {
            for x in 0..13 {
                assert_eq!(resized.pixel(x, y), Some(RgbaColor::new(40, 120, 220, 255)));
            }
        }
    }

    #[test]
    fn exact_2x_downsample_has_zero_cross_cell_bleed() {
        // Top-left 2x2 is pure red, top-right 2x2 is pure green, bottom-left pure blue, bottom-right white.
        let mut img = RgbaImage::filled(4, 4, RgbaColor::white()).expect("valid");
        for y in 0..2 {
            for x in 0..2 {
                let _ = img.set_pixel(x, y, RgbaColor::rgb(255, 0, 0));
                let _ = img.set_pixel(x + 2, y, RgbaColor::rgb(0, 255, 0));
                let _ = img.set_pixel(x, y + 2, RgbaColor::rgb(0, 0, 255));
            }
        }
        let down = img.resize_bilinear(2, 2).expect("downsample");
        assert_eq!(down.pixel(0, 0), Some(RgbaColor::rgb(255, 0, 0)));
        assert_eq!(down.pixel(1, 0), Some(RgbaColor::rgb(0, 255, 0)));
        assert_eq!(down.pixel(0, 1), Some(RgbaColor::rgb(0, 0, 255)));
        assert_eq!(down.pixel(1, 1), Some(RgbaColor::white()));
    }
}
