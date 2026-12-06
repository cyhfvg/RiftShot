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
        return try withPinnedMonitorFrames(displays: displays, index: 0, frames: &frames) { pinned in
            try pinned.withUnsafeBufferPointer { framesPtr in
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

    /// Recursively pins every display RGBA8 `Data` buffer so raw pointers remain valid during the FFI call.
    ///
    /// - Parameters:
    ///   - displays: Captured displays whose backing `Data` buffers must remain pinned.
    ///   - index: Current recursion index into `displays`.
    ///   - frames: Accumulated `RiftShotMonitorFrame` descriptors built inside nested `withUnsafeBytes` scopes.
    ///   - body: Closure invoked once all display buffers are simultaneously pinned.
    /// - Returns: Result returned by `body`.
    /// - Throws: Rethrows any error raised by `body`.
    /// - Example: `try withPinnedMonitorFrames(displays: ds, index: 0, frames: &buf) { ... }`
    private static func withPinnedMonitorFrames<T>(
        displays: [CapturedDisplay],
        index: Int,
        frames: inout [RiftShotMonitorFrame],
        body: ([RiftShotMonitorFrame]) throws -> T
    ) throws -> T {
        if index == displays.count {
            return try body(frames)
        }
        let display = displays[index]
        let image = display.image
        return try image.rgba.withUnsafeBytes { raw in
            let buf = raw.bindMemory(to: UInt8.self)
            let slice = RiftShotRgbaSlice(
                data: buf.baseAddress,
                len: buf.count,
                width: image.width,
                height: image.height
            )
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
            return try withPinnedMonitorFrames(
                displays: displays,
                index: index + 1,
                frames: &frames,
                body: body
            )
        }
    }
}
