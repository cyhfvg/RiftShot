//! Clockwise rotation and horizontal flip for RGBA8 images.

use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

/// Rotates `image` 90 degrees clockwise.
///
/// # Arguments
/// * `image` - Source image. It is not modified.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - A new image whose width is the source height.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError`] when the destination buffer cannot be built.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::RgbaImage;
/// use riftshot_core::image_transform::rotate_clockwise;
///
/// let src = RgbaImage::new(2, 1, vec![1, 0, 0, 255, 0, 1, 0, 255]).unwrap();
/// let turned = rotate_clockwise(&src).unwrap();
/// assert_eq!((turned.width(), turned.height()), (1, 2));
/// assert_eq!(&turned.as_bytes()[0..4], &[1, 0, 0, 255]);
/// ```
pub fn rotate_clockwise(image: &RgbaImage) -> CoreResult<RgbaImage> {
    let src_w = image.width();
    let src_h = image.height();
    let mut data = vec![0u8; image.as_bytes().len()];
    let src = image.as_bytes();
    for y in 0..src_h {
        for x in 0..src_w {
            let src_i = ((y as usize * src_w as usize) + x as usize) * 4;
            let dst_x = src_h - 1 - y;
            let dst_y = x;
            let dst_i = ((dst_y as usize * src_h as usize) + dst_x as usize) * 4;
            data[dst_i..dst_i + 4].copy_from_slice(&src[src_i..src_i + 4]);
        }
    }
    RgbaImage::new(src_h, src_w, data)
}

/// Mirrors `image` left to right.
///
/// # Arguments
/// * `image` - Source image. It is not modified.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - A new image with the same dimensions.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError`] when the destination buffer cannot be built.
///
/// # Examples
/// ```
/// use riftshot_core::image_buf::RgbaImage;
/// use riftshot_core::image_transform::flip_horizontal;
///
/// let src = RgbaImage::new(2, 1, vec![1, 0, 0, 255, 0, 1, 0, 255]).unwrap();
/// let flipped = flip_horizontal(&src).unwrap();
/// assert_eq!(&flipped.as_bytes()[0..4], &[0, 1, 0, 255]);
/// ```
pub fn flip_horizontal(image: &RgbaImage) -> CoreResult<RgbaImage> {
    let width = image.width();
    let height = image.height();
    let mut data = vec![0u8; image.as_bytes().len()];
    let src = image.as_bytes();
    for y in 0..height {
        for x in 0..width {
            let src_i = ((y as usize * width as usize) + x as usize) * 4;
            let dst_x = width - 1 - x;
            let dst_i = ((y as usize * width as usize) + dst_x as usize) * 4;
            data[dst_i..dst_i + 4].copy_from_slice(&src[src_i..src_i + 4]);
        }
    }
    RgbaImage::new(width, height, data)
}
