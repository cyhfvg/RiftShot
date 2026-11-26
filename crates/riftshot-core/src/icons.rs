//! Compile-time embedded multi-resolution application icons for macOS and Windows single-file builds.
//!
//! Embeds the multi-DPI transparent PNG icon assets from `resources/macOS/` and `resources/Windows/`
//! directly into `riftshot-core` so both standalone single-file executables (`RiftShot`, `RiftShot.exe`)
//! and packaged bundles (`RiftShot.app`) render crisp icons at every DPI scale without external files.

use crate::codec::decode_image;
use crate::error::CoreResult;
use crate::image_buf::RgbaImage;

const WIN_ICON_16: &[u8] = include_bytes!("../../../resources/Windows/png/icon_16x16.png");
const WIN_ICON_20: &[u8] = include_bytes!("../../../resources/Windows/png/icon_20x20.png");
const WIN_ICON_24: &[u8] = include_bytes!("../../../resources/Windows/png/icon_24x24.png");
const WIN_ICON_32: &[u8] = include_bytes!("../../../resources/Windows/png/icon_32x32.png");
const WIN_ICON_40: &[u8] = include_bytes!("../../../resources/Windows/png/icon_40x40.png");
const WIN_ICON_48: &[u8] = include_bytes!("../../../resources/Windows/png/icon_48x48.png");
const WIN_ICON_64: &[u8] = include_bytes!("../../../resources/Windows/png/icon_64x64.png");
const WIN_ICON_96: &[u8] = include_bytes!("../../../resources/Windows/png/icon_96x96.png");
const WIN_ICON_128: &[u8] = include_bytes!("../../../resources/Windows/png/icon_128x128.png");
const WIN_ICON_256: &[u8] = include_bytes!("../../../resources/Windows/png/icon_256x256.png");

const MAC_ICON_16: &[u8] =
    include_bytes!("../../../resources/macOS/AppIcon.iconset/icon_16x16.png");
const MAC_ICON_32: &[u8] =
    include_bytes!("../../../resources/macOS/AppIcon.iconset/icon_16x16@2x.png");
const MAC_ICON_64: &[u8] =
    include_bytes!("../../../resources/macOS/AppIcon.iconset/icon_32x32@2x.png");
const MAC_ICON_128: &[u8] =
    include_bytes!("../../../resources/macOS/AppIcon.iconset/icon_128x128.png");
const MAC_ICON_256: &[u8] =
    include_bytes!("../../../resources/macOS/AppIcon.iconset/icon_128x128@2x.png");
const MAC_ICON_512: &[u8] =
    include_bytes!("../../../resources/macOS/AppIcon.iconset/icon_256x256@2x.png");

/// Available Windows icon pixel sizes embedded in the binary.
pub const WINDOWS_ICON_SIZES: &[u32] = &[16, 20, 24, 32, 40, 48, 64, 96, 128, 256];

/// Available macOS icon pixel sizes embedded in the binary (`@1x` and `@2x` representations).
pub const MACOS_ICON_SIZES: &[u32] = &[16, 32, 64, 128, 256, 512];

/// Selects the best-matching embedded Windows PNG icon byte slice for `target_px`.
///
/// Chooses the smallest embedded size `>= target_px` (or `256` if `target_px > 256`) so high-DPI
/// tray and window icons never upscale a smaller bitmap.
///
/// # Arguments
/// * `target_px` - Desired icon width/height in physical pixels (e.g. `16`, `20`, `24`, `32`, `48`, `64`).
///
/// # Returns
/// * `&'static [u8]` - Embedded PNG file bytes.
///
/// # Errors / Exceptions
/// * None. Infallible static lookup.
///
/// # Examples
/// ```
/// use riftshot_core::icons::windows_icon_png;
///
/// assert!(!windows_icon_png(16).is_empty());
/// assert!(!windows_icon_png(256).is_empty());
/// ```
#[must_use]
pub const fn windows_icon_png(target_px: u32) -> &'static [u8] {
    if target_px <= 16 {
        WIN_ICON_16
    } else if target_px <= 20 {
        WIN_ICON_20
    } else if target_px <= 24 {
        WIN_ICON_24
    } else if target_px <= 32 {
        WIN_ICON_32
    } else if target_px <= 40 {
        WIN_ICON_40
    } else if target_px <= 48 {
        WIN_ICON_48
    } else if target_px <= 64 {
        WIN_ICON_64
    } else if target_px <= 96 {
        WIN_ICON_96
    } else if target_px <= 128 {
        WIN_ICON_128
    } else {
        WIN_ICON_256
    }
}

/// Decodes the best-matching embedded Windows PNG icon for `target_px` into an [`RgbaImage`].
///
/// # Arguments
/// * `target_px` - Desired icon edge length in physical pixels.
///
/// # Returns
/// * `CoreResult<RgbaImage>` - Decoded RGBA8 icon bitmap.
///
/// # Errors / Exceptions
/// * Returns [`crate::error::CoreError::CodecError`] only if embedded PNG decoding fails.
///
/// # Examples
/// ```
/// use riftshot_core::icons::decode_windows_icon;
///
/// let icon = decode_windows_icon(32).unwrap();
/// assert_eq!((icon.width(), icon.height()), (32, 32));
/// ```
pub fn decode_windows_icon(target_px: u32) -> CoreResult<RgbaImage> {
    decode_image(windows_icon_png(target_px))
}

/// Selects the best-matching embedded macOS PNG icon byte slice for `target_px`.
///
/// # Arguments
/// * `target_px` - Desired pixel size (`16`, `32`, `64`, `128`, `256`, or `512`).
///
/// # Returns
/// * `&'static [u8]` - Embedded PNG file bytes from `AppIcon.iconset`.
///
/// # Errors / Exceptions
/// * None. Infallible static lookup.
///
/// # Examples
/// ```
/// use riftshot_core::icons::macos_icon_png;
///
/// assert!(!macos_icon_png(32).is_empty());
/// assert!(!macos_icon_png(256).is_empty());
/// ```
#[must_use]
pub const fn macos_icon_png(target_px: u32) -> &'static [u8] {
    if target_px <= 16 {
        MAC_ICON_16
    } else if target_px <= 32 {
        MAC_ICON_32
    } else if target_px <= 64 {
        MAC_ICON_64
    } else if target_px <= 128 {
        MAC_ICON_128
    } else if target_px <= 256 {
        MAC_ICON_256
    } else {
        MAC_ICON_512
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn all_embedded_windows_and_macos_icons_decode_with_exact_dimensions() {
        for &size in WINDOWS_ICON_SIZES {
            let img = decode_windows_icon(size).expect("decode windows icon");
            assert_eq!((img.width(), img.height()), (size, size));
        }
        for &size in MACOS_ICON_SIZES {
            let img = decode_image(macos_icon_png(size)).expect("decode macos icon");
            assert_eq!((img.width(), img.height()), (size, size));
        }
    }
}
