import AppKit
import CoreGraphics
import Foundation

/// Outcome of appending one scroll frame to [`ScrollStitchSessionBridge`].
public enum ScrollFrameStatus: Sendable {
    /// Frame appended after trimming `overlapRows` shared rows.
    case appended(newRows: UInt32, overlapRows: UInt32)
    /// Frame was identical to the previous capture; the session is complete.
    case duplicate
    /// Frame width differed from the previous capture, so stitching cannot continue.
    case widthMismatch
}

/// JSON payload returned by `riftshot_scroll_session_push_frame`.
private struct ScrollFrameStatusDTO: Codable, Sendable {
    let status: String
    let new_rows: UInt32?
    let overlap_rows: UInt32?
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
    /// - Returns: `.appended(newRows:overlapRows:)`, `.duplicate` when content stopped moving, or `.widthMismatch` when the frame width changed.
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
            return .appended(newRows: dto.new_rows ?? 0, overlapRows: dto.overlap_rows ?? 0)
        case "duplicate":
            return .duplicate
        case "width_mismatch":
            return .widthMismatch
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

/// Thread-safe cooperative stop signal shared between the scroll-capture HUD and async worker.
private final class ScrollStopFlag: @unchecked Sendable {
    private let lock = NSLock()
    private var stopped = false

    /// Marks the scroll session as stopped by the user.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `flag.stop()`
    func stop() {
        lock.lock()
        stopped = true
        lock.unlock()
    }

    /// Returns whether early completion has been requested.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if the user pressed `Esc` or clicked the HUD finish pill.
    /// - Throws: Never.
    /// - Example: `if flag.isStopped { break }`
    var isStopped: Bool {
        lock.lock()
        defer { lock.unlock() }
        return stopped
    }
}

/// Capture-excluded floating status pill shown during macOS auto-scrolling capture.
@MainActor
private final class ScrollCaptureHUD {
    private let window: NSWindow
    private let label: NSTextField
    private let stopButton: AppleActionButton
    private var globalKeyMonitor: Any?
    private var localKeyMonitor: Any?

    /// Creates and displays the floating HUD pill anchored near the top-center of the primary screen.
    ///
    /// The stop button title is `scroll.hud.finish`. The counter stays `menu.scroll_capture`.
    ///
    /// - Parameters:
    ///   - onStop: Callback invoked when the user presses `Esc` or clicks the Finish button.
    /// - Returns: Presented `ScrollCaptureHUD`.
    /// - Throws: Never.
    /// - Example: `let hud = ScrollCaptureHUD { stopFlag.stop() }`
    init(onStop: @escaping @Sendable () -> Void) {
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 40),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        win.isOpaque = false
        win.backgroundColor = .clear
        win.level = .floating
        win.hasShadow = true
        win.sharingType = .none
        win.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]

        let container = NSView(frame: NSRect(x: 0, y: 0, width: 320, height: 40))
        container.wantsLayer = true
        container.layer?.backgroundColor = DesignColors.surfaceBlack.withAlphaComponent(0.86).cgColor
        container.layer?.cornerRadius = 20

        let lbl = NSTextField(labelWithString: "\(L.tr("menu.scroll_capture")): 1")
        lbl.textColor = .white
        lbl.font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        lbl.translatesAutoresizingMaskIntoConstraints = false

        let btn = AppleActionButton(style: .primary, size: .compact)
        btn.title = L.tr("scroll.hud.finish")
        btn.onPress = { onStop() }
        btn.translatesAutoresizingMaskIntoConstraints = false

        container.addSubview(lbl)
        container.addSubview(btn)
        NSLayoutConstraint.activate([
            lbl.leadingAnchor.constraint(equalTo: container.leadingAnchor, constant: 16),
            lbl.centerYAnchor.constraint(equalTo: container.centerYAnchor),
            btn.trailingAnchor.constraint(equalTo: container.trailingAnchor, constant: -10),
            btn.centerYAnchor.constraint(equalTo: container.centerYAnchor),
        ])
        win.contentView = container
        if let screen = NSScreen.main ?? NSScreen.screens.first {
            let f = screen.visibleFrame
            win.setFrameOrigin(NSPoint(x: f.midX - 160, y: f.maxY - 64))
        }
        win.orderFrontRegardless()

        self.window = win
        self.label = lbl
        self.stopButton = btn

        self.globalKeyMonitor = NSEvent.addGlobalMonitorForEvents(matching: .keyDown) { ev in
            if ev.keyCode == 53 { onStop() }
        }
        self.localKeyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { ev in
            if ev.keyCode == 53 {
                onStop()
                return nil
            }
            return ev
        }
    }

    /// Updates the displayed frame counter on the floating HUD pill.
    ///
    /// - Parameters:
    ///   - frames: Number of frames accumulated so far.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `hud.update(frames: 5)`
    func update(frames: Int) {
        label.stringValue = "\(L.tr("menu.scroll_capture")): \(frames)"
    }

    /// Removes key monitors and closes the HUD window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `hud.close()`
    func close() {
        if let m = globalKeyMonitor { NSEvent.removeMonitor(m) }
        if let m = localKeyMonitor { NSEvent.removeMonitor(m) }
        globalKeyMonitor = nil
        localKeyMonitor = nil
        window.orderOut(nil)
    }
}

/// Auto-scrolling long-screenshot workflow for the macOS shell.
///
/// The user selects a region once; the shell then scrolls that region with synthetic wheel
/// events, captures live display frames via `ScreenCaptureKit`, and feeds them into
/// `riftshot_core::scroll_capture::ScrollStitchSession` until the content stops moving or `Esc` is pressed.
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
    /// - Throws: Never; failures are surfaced via `NSAlert` or silently abort the flow. A mid-capture width change also shows an informational alert and keeps the frames gathered so far. The selection overlay stays retained on the app delegate until it is confirmed or cancelled. A newer capture start ignores an older scroll overlay callback, and starting scroll capture cancels a pending delayed capture.
    /// - Example: `ScrollCapture.start { stitched in editor.addTab(image: stitched) }`
    @MainActor
    public static func start(onOpenEditor: @escaping @MainActor (CoreImageData) -> Void) {
        // The overlay confirm closure captures the controller weakly, so the controller
        // must stay on the app delegate until the selection is confirmed or cancelled.
        CaptureDelayController.shared.cancel()
        let delegate = NSApp.delegate as? RiftShotAppDelegate
        delegate?.overlayController?.dismissAll()
        delegate?.overlayController = nil
        delegate?.captureGeneration &+= 1
        let generation = delegate?.captureGeneration
        MacScreenCapture.captureAllDisplays { result in
            guard let delegate = NSApp.delegate as? RiftShotAppDelegate,
                  delegate.captureGeneration == generation else { return }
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
                        (NSApp.delegate as? RiftShotAppDelegate)?.overlayController = nil
                        guard let region else { return }
                        let stopFlag = ScrollStopFlag()
                        let hud = ScrollCaptureHUD { stopFlag.stop() }
                        Task.detached(priority: .userInitiated) {
                            let (stitched, widthChanged) = await Self.runScrollLoop(
                                displays: displays,
                                region: region,
                                stopFlag: stopFlag,
                                onFrameCount: { count in
                                    Task { @MainActor in hud.update(frames: count) }
                                }
                            )
                            await MainActor.run {
                                hud.close()
                                if widthChanged {
                                    let alert = NSAlert()
                                    alert.alertStyle = .informational
                                    alert.messageText = L.tr("scroll.width_changed_title")
                                    alert.informativeText = L.tr("scroll.width_changed_body")
                                    alert.runModal()
                                }
                                if let stitched {
                                    onOpenEditor(stitched)
                                }
                            }
                        }
                    },
                    onCancel: {
                        (NSApp.delegate as? RiftShotAppDelegate)?.overlayController = nil
                    }
                )
                delegate.overlayController = controller
                controller.show()
            }
        }
    }

    /// Scrolls `region` incrementally, captures live display frames via `ScreenCaptureKit`, and stitches them.
    ///
    /// - Parameters:
    ///   - displays: Initial display snapshots used to locate the target display and seed frame 0.
    ///   - region: Committed selection rectangle in virtual-desktop top-left logical points.
    /// - Returns: Stitched `CoreImageData` (or `nil` when the region cannot be served) and whether capture stopped because the frame width changed.
    /// - Throws: Never; capture or core errors stop scrolling and return the frames gathered so far. If the original region no longer fits the live display, capture stops and reports a width change.
    /// - Example: Called from the overlay completion callback on a detached async task.
    private static func runScrollLoop(
        displays: [CapturedDisplay],
        region: LogicalRectDTO,
        stopFlag: ScrollStopFlag,
        onFrameCount: @escaping @Sendable (Int) -> Void
    ) async -> (CoreImageData?, Bool) {
        guard
            let display = displays.first(where: { d in
                region.x >= d.geometry.origin_x
                    && region.y >= d.geometry.origin_y
                    && region.x + region.width <= d.geometry.origin_x + d.geometry.width
                    && region.y + region.height <= d.geometry.origin_y + d.geometry.height
            }),
            let first = cropRegion(display: display, region: region)
        else {
            return (nil, false)
        }

        let session: ScrollStitchSessionBridge
        do {
            session = try ScrollStitchSessionBridge()
            let _ = try session.pushFrame(image: first)
            onFrameCount(1)
        } catch {
            return (nil, false)
        }

        // `CGEvent.location` uses Quartz top-left global coordinates, matching `region`.
        let wheelLocation = CGPoint(
            x: CGFloat(region.x + region.width / 2),
            y: CGFloat(region.y + region.height / 2)
        )
        let settleNanos = UInt64(frameDelayMS) * 1_000_000
        var consecutiveDuplicates = 0

        for _ in 0..<maxFrames {
            if stopFlag.isStopped {
                break
            }
            postScrollWheel(at: wheelLocation)
            try? await Task.sleep(nanoseconds: settleNanos)
            if stopFlag.isStopped {
                break
            }
            guard let liveGeometry = await MacScreenCapture.currentGeometry(for: display.displayID) else {
                return (try? session.render(), true)
            }
            if liveGeometry != display.geometry {
                return (try? session.render(), true)
            }
            guard let liveDisplay = try? await MacScreenCapture.captureDisplayLive(matching: display),
                  let frame = cropRegion(display: liveDisplay, region: region)
            else {
                let failedGeometry = await MacScreenCapture.currentGeometry(for: display.displayID)
                if failedGeometry != display.geometry {
                    return (try? session.render(), true)
                }
                break
            }
            guard let capturedGeometry = await MacScreenCapture.currentGeometry(for: display.displayID) else {
                return (try? session.render(), true)
            }
            if capturedGeometry != display.geometry {
                return (try? session.render(), true)
            }
            do {
                let status = try session.pushFrame(image: frame)
                onFrameCount(Int(session.frameCount))
                switch status {
                case .duplicate:
                    consecutiveDuplicates += 1
                    if consecutiveDuplicates >= 2 {
                        return (try? session.render(), false)
                    }
                case .widthMismatch:
                    return (try? session.render(), true)
                case .appended(let newRows, _):
                    if newRows == 0 {
                        consecutiveDuplicates += 1
                        if consecutiveDuplicates >= 2 {
                            return (try? session.render(), false)
                        }
                    } else {
                        consecutiveDuplicates = 0
                    }
                }
            } catch {
                break
            }
        }

        return (try? session.render(), false)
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
