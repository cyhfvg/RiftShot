import AppKit
import Foundation

/// Swift wrapper around the `riftshot_crop_virtual_desktop` C ABI export.
///
/// Crops a selection rectangle expressed in virtual-desktop logical coordinates across one or
/// more frozen per-display captures, so a drag that straddles monitor boundaries still yields
/// one seamless RGBA8 image sampled at the highest intersected scale factor.
public enum VirtualDesktopCrop {
    /// Crops `selection` across `displays` using frozen per-display RGBA8 captures.
    ///
    /// - Parameters:
    ///   - displays: Captured displays in virtual-desktop order.
    ///   - selection: Selection rectangle in virtual-desktop logical coordinates.
    /// - Returns: Seamlessly composited `CoreImageData` covering every intersected display.
    /// - Throws: `CoreBridgeError` when the selection is empty, a monitor scale is invalid,
    ///   or an RGBA buffer size does not match its dimensions.
    /// - Example: `let crop = try VirtualDesktopCrop.crop(displays: ds, selection: rect)`
    public static func crop(
        displays: [CapturedDisplay],
        selection: LogicalRectDTO
    ) throws -> CoreImageData {
        let selJson = try CoreBridge.encodeJSON(selection)
        var frames: [RiftShotMonitorFrame] = []
        frames.reserveCapacity(displays.count)
        for display in displays {
            let image = display.image
            var slice = RiftShotRgbaSlice(
                data: nil,
                len: 0,
                width: image.width,
                height: image.height
            )
            image.rgba.withUnsafeBytes { raw in
                let buf = raw.bindMemory(to: UInt8.self)
                slice = RiftShotRgbaSlice(
                    data: buf.baseAddress,
                    len: buf.count,
                    width: image.width,
                    height: image.height
                )
            }
            frames.append(
                RiftShotMonitorFrame(
                    image: slice,
                    origin_x: display.geometry.origin_x,
                    origin_y: display.geometry.origin_y,
                    width: display.geometry.width,
                    height: display.geometry.height,
                    scale_factor: display.geometry.scale_factor
                )
            )
        }
        return try frames.withUnsafeBufferPointer { framesPtr in
            try selJson.withCString { selPtr in
                let raw = riftshot_crop_virtual_desktop(
                    selPtr,
                    framesPtr.baseAddress,
                    framesPtr.count
                )
                return try CoreBridge.consumeImageResult(raw)
            }
        }
    }
}
