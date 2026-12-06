import AppKit
import CoreGraphics
import Foundation

/// Outcome of appending one scroll frame to [`ScrollStitchSessionBridge`].
public enum ScrollFrameStatus: Sendable {
    /// Frame appended after trimming `overlapRows` shared rows.
    case appended(newRows: UInt32, overlapRows: UInt32)
    /// Frame was identical to the previous capture; the session is complete.
    case duplicate
}

/// JSON payload returned by `riftshot_scroll_session_push_frame`.
private struct ScrollFrameStatusDTO: Codable, Sendable {
    let status: String
    let new_rows: UInt32
    let overlap_rows: UInt32
}

/// RAII Swift wrapper managing an opaque `RiftShotScrollSessionHandle` for long-screenshot stitching.
public final class ScrollStitchSessionBridge {
    private var handle: OpaquePointer?

    /// Number of frames accepted so far.
    public private(set) var frameCount: UInt32 = 0

    /// Creates an empty scroll-stitch session capped at `maxRows` output rows (`0` means unlimited).
    ///
    /// - Parameters:
    ///   - maxRows: Maximum stitched output height in pixel rows.
    /// - Returns: Initialized session bridge.
    /// - Throws: `CoreBridgeError` when session allocation fails.
    /// - Example: `let session = try ScrollStitchSessionBridge()`
    public init(maxRows: UInt32 = 0) throws {
        handle = riftshot_scroll_session_create(maxRows)
        guard handle != nil else {
            throw CoreBridgeError(code: 4, message: "failed to create scroll stitch session")
        }
    }

    /// Destroys the underlying Rust scroll session exactly once.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Released automatically when the bridge is deallocated.
    deinit {
        if let validHandle = handle {
            riftshot_scroll_session_destroy(validHandle)
        }
    }

    /// Appends one captured frame, trimming rows shared with the previous capture.
    ///
    /// - Parameters:
    ///   - image: New scroll frame.
    /// - Returns: `.appended(newRows:overlapRows:)` or `.duplicate` when content stopped moving.
    /// - Throws: `CoreBridgeError` on invalid frame dimensions or FFI failure.
    /// - Example: `let status = try session.pushFrame(image: frame)`
    public func pushFrame(image: CoreImageData) throws -> ScrollFrameStatus {
        guard let validHandle = handle else {
            throw CoreBridgeError(code: 1, message: "scroll session destroyed")
        }
        let data = try image.rgba.withUnsafeBytes { raw in
            let buf = raw.bindMemory(to: UInt8.self)
            return try CoreBridge.consumeResult(
                riftshot_scroll_session_push_frame(
                    validHandle, buf.baseAddress, buf.count, image.width, image.height
                )
            )
        }
        let dto = try CoreBridge.decodeJSON(ScrollFrameStatusDTO.self, from: data)
        switch dto.status {
        case "appended":
            frameCount &+= 1
            return .appended(newRows: dto.new_rows, overlapRows: dto.overlap_rows)
        case "duplicate":
            return .duplicate
        default:
            throw CoreBridgeError(code: 3, message: "unknown scroll frame status: \(dto.status)")
        }
    }

    /// Renders all accepted frames into one vertically stitched RGBA8 image.
    ///
    /// - Parameters: None.
    /// - Returns: Stitched `CoreImageData`.
    /// - Throws: `CoreBridgeError` when no frame was accepted or rendering fails.
    /// - Example: `let stitched = try session.render()`
    public func render() throws -> CoreImageData {
        guard let validHandle = handle else {
            throw CoreBridgeError(code: 1, message: "scroll session destroyed")
        }
        return try CoreBridge.consumeImageResult(riftshot_scroll_session_render(validHandle))
    }
}

/// Auto-scrolling long-screenshot workflow for the macOS shell.
///
/// The user selects a region once; the shell then scrolls that region with synthetic wheel
/// events, recaptures each step from the frozen display images, and feeds the frames into
/// `riftshot_core::scroll_capture::ScrollStitchSession` until the content stops moving.
public enum ScrollCapture {
    /// Number of wheel notches injected per scroll step (mirrors the Windows shell).
    private static let scrollNotches = 3
    /// Delay between a wheel injection and the follow-up capture, in milliseconds.
    private static let frameDelayMS: UInt64 = 260
    /// Maximum number of stacked frames before the session stops.
    private static let maxFrames = 60

    /// Runs the interactive scroll-capture flow: select a region, auto-scroll, stitch, open the editor.
    ///
    /// - Parameters:
    ///   - onOpenEditor: Main-actor callback receiving the stitched image.
    /// - Returns: None.
    /// - Throws: Never; failures are surfaced via `NSAlert` or silently abort the flow.
    /// - Example: `ScrollCapture.start { stitched in editor.addTab(image: stitched) }`
    @MainActor
    public static func start(onOpenEditor: @escaping @MainActor (CoreImageData) -> Void) {
        MacScreenCapture.captureAllDisplays { result in
            switch result {
            case .failure(let err):
                if case MacCaptureError.permissionDenied = err {
                    MacScreenCapture.presentPermissionGuide()
                } else {
                    NSAlert(error: err).runModal()
                }
            case .success(let displays):
                let controller = MultiDisplayOverlayController(
                    displays: displays,
                    defaultAction: .edit,
                    pickMode: .region,
                    onComplete: { _, _, region in
                        Task.detached(priority: .userInitiated) {
                            guard let region,
                                  let stitched = await Self.runScrollLoop(
                                displays: displays,
                                region: region
                            ) else {
                                return
                            }
                            await MainActor.run { onOpenEditor(stitched) }
                        }
                    },
                    onCancel: { }
                )
                controller.show()
            }
        }
    }

    /// Scrolls `region` incrementally, captures live display frames via `ScreenCaptureKit`, and stitches them.
    ///
    /// - Parameters:
    ///   - displays: Initial display snapshots used to locate the target display and seed frame 0.
    ///   - region: Committed selection rectangle in virtual-desktop top-left logical points.
    /// - Returns: Stitched `CoreImageData`, or `nil` when the region cannot be served.
    /// - Throws: Never; capture or core errors stop scrolling and return the frames gathered so far.
    /// - Example: Called from the overlay completion callback on a detached async task.
    private static func runScrollLoop(
        displays: [CapturedDisplay],
        region: LogicalRectDTO
    ) async -> CoreImageData? {
        guard
            let display = displays.first(where: { d in
                region.x >= d.geometry.origin_x
                    && region.y >= d.geometry.origin_y
                    && region.x + region.width <= d.geometry.origin_x + d.geometry.width
                    && region.y + region.height <= d.geometry.origin_y + d.geometry.height
            }),
            let first = cropRegion(display: display, region: region)
        else {
            return nil
        }

        let session: ScrollStitchSessionBridge
        do {
            session = try ScrollStitchSessionBridge()
            let _ = try session.pushFrame(image: first)
        } catch {
            return nil
        }

        // `CGEvent.location` uses Quartz top-left global coordinates, matching `region`.
        let wheelLocation = CGPoint(
            x: CGFloat(region.x + region.width / 2),
            y: CGFloat(region.y + region.height / 2)
        )
        let settleNanos = UInt64(frameDelayMS) * 1_000_000
        var consecutiveDuplicates = 0

        for _ in 0..<maxFrames {
            postScrollWheel(at: wheelLocation)
            try? await Task.sleep(nanoseconds: settleNanos)
            guard let liveDisplay = try? await MacScreenCapture.captureDisplayLive(matching: display),
                  let frame = cropRegion(display: liveDisplay, region: region)
            else {
                break
            }
            do {
                let status = try session.pushFrame(image: frame)
                switch status {
                case .duplicate:
                    consecutiveDuplicates += 1
                    if consecutiveDuplicates >= 2 {
                        return try? session.render()
                    }
                case .appended(let newRows, _):
                    if newRows == 0 {
                        consecutiveDuplicates += 1
                        if consecutiveDuplicates >= 2 {
                            return try? session.render()
                        }
                    } else {
                        consecutiveDuplicates = 0
                    }
                }
            } catch {
                break
            }
        }

        return try? session.render()
    }

    /// Crops `region` from one frozen display snapshot through `riftshot-core` DPI math.
    ///
    /// - Parameters:
    ///   - display: Frozen display snapshot captured before scrolling started.
    ///   - region: Selection rectangle in virtual-desktop logical points.
    /// - Returns: Cropped `CoreImageData`, or `nil` when cropping fails.
    /// - Throws: Never; core errors are swallowed and surface as a missing frame.
    /// - Example: `let frame = cropRegion(display: display, region: region)`
    private static func cropRegion(
        display: CapturedDisplay,
        region: LogicalRectDTO
    ) -> CoreImageData? {
        try? CoreBridge.cropRGBA(image: display.image, display: display.geometry, selection: region)
    }

    /// Posts one downward scroll-wheel event at `location`.
    ///
    /// A negative `wheel1` value scrolls the content under the region downward.
    ///
    /// - Parameters:
    ///   - location: Screen-space point (bottom-left origin) over the captured region.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `postScrollWheel(at: CGPoint(x: 100, y: 200))`
    private static func postScrollWheel(at location: CGPoint) {
        let event = CGEvent(
            scrollWheelEvent2Source: nil,
            units: .pixel,
            wheelCount: 1,
            wheel1: -Int32(scrollNotches) * 120,
            wheel2: 0,
            wheel3: 0
        )
        event?.location = location
        event?.post(tap: .cgSessionEventTap)
    }
}
