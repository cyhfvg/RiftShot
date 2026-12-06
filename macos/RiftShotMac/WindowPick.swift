import AppKit
import ApplicationServices
import CoreGraphics

/// How the frozen overlay chooses its rectangle before the user confirms.
public enum OverlayPickMode: String, Sendable {
    /// Drag a rectangle. Existing behavior.
    case region
    /// Highlight the front-most normal window under the pointer.
    case window
    /// Highlight the accessibility control under the pointer, or the window if that fails.
    case control
}

/// Resolves a window or control rectangle in an overlay view's local coordinates.
enum WindowPicker {
    /// Returns the local rectangle to highlight, clipped to `view`.
    ///
    /// - Parameters:
    ///   - screenPoint: Pointer in AppKit screen coordinates (bottom-left origin).
    ///   - view: Overlay view that will draw the highlight.
    ///   - mode: `window` or `control`. `region` returns `nil`.
    /// - Returns: Local rectangle, or `nil` when nothing selectable is under the pointer.
    /// - Throws: Never. Accessibility failures fall back to the window rectangle or `nil`.
    /// - Example: `WindowPicker.localRect(at: point, in: overlayView, mode: .window)`
    static func localRect(at screenPoint: NSPoint, in view: NSView, mode: OverlayPickMode) -> NSRect? {
        guard mode != .region else { return nil }
        guard let screenRect = screenRect(at: screenPoint, mode: mode),
              let window = view.window else {
            return nil
        }
        let inWindow = window.convertFromScreen(screenRect)
        let local = view.convert(inWindow, from: nil)
        let clipped = local.intersection(view.bounds)
        guard clipped.width >= 1, clipped.height >= 1, !clipped.isNull, !clipped.isInfinite else {
            return nil
        }
        return clipped
    }

    /// Returns the picked rectangle in AppKit screen coordinates.
    ///
    /// - Parameters:
    ///   - screenPoint: Pointer in AppKit screen coordinates (bottom-left origin).
    ///   - mode: Selection mode (`.window` or `.control`).
    /// - Returns: Matching screen-space rectangle, or `nil` if no target window exists.
    /// - Throws: Never.
    /// - Example: `WindowPicker.screenRect(at: point, mode: .window)`
    private static func screenRect(at screenPoint: NSPoint, mode: OverlayPickMode) -> NSRect? {
        guard let window = frontWindow(containing: screenPoint) else { return nil }
        if mode == .control, let control = controlRect(at: screenPoint, ownerPid: window.pid) {
            return control
        }
        return window.rect
    }

    /// Front-most normal on-screen window whose bounds contain `screenPoint`.
    ///
    /// - Parameters:
    ///   - screenPoint: Pointer in AppKit screen coordinates (bottom-left origin).
    /// - Returns: Tuple of window frame and owning PID, or `nil` if none matches.
    /// - Throws: Never.
    /// - Example: `WindowPicker.frontWindow(containing: point)`
    private static var cachedWindowInfo: [[String: Any]]?

    /// Freezes the visible-window list once at overlay start so hover never races the frozen frame.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `WindowPicker.primeSnapshot()`
    public static func primeSnapshot() {
        cachedWindowInfo = CGWindowListCopyWindowInfo(
            [.optionOnScreenOnly, .excludeDesktopElements],
            kCGNullWindowID
        ) as? [[String: Any]]
    }

    private static func frontWindow(containing screenPoint: NSPoint) -> (rect: NSRect, pid: pid_t)? {
        if cachedWindowInfo == nil { primeSnapshot() }
        guard let info = cachedWindowInfo else {
            return nil
        }
        let ownPid = pid_t(ProcessInfo.processInfo.processIdentifier)
        for entry in info {
            let layer = (entry[kCGWindowLayer as String] as? NSNumber)?.intValue ?? 0
            if layer != 0 {
                continue
            }
            let alpha = (entry[kCGWindowAlpha as String] as? NSNumber)?.doubleValue ?? 1
            if alpha <= 0.01 {
                continue
            }
            let pid = pid_t((entry[kCGWindowOwnerPID as String] as? NSNumber)?.int32Value ?? -1)
            if pid == ownPid {
                continue
            }
            guard let rect = appKitRect(fromWindowBounds: entry[kCGWindowBounds as String]) else {
                continue
            }
            if rect.width < 8 || rect.height < 8 || !rect.contains(screenPoint) {
                continue
            }
            return (rect, pid)
        }
        return nil
    }

    /// Accessibility element frame under `screenPoint` inside `ownerPid`'s tree.
    ///
    /// - Parameters:
    ///   - screenPoint: Pointer in AppKit screen coordinates (bottom-left origin).
    ///   - ownerPid: Process identifier of the window owner.
    /// - Returns: Control rectangle in AppKit screen coordinates, or `nil` if unavailable.
    /// - Throws: Never.
    /// - Example: `WindowPicker.controlRect(at: point, ownerPid: pid)`
    private static func controlRect(at screenPoint: NSPoint, ownerPid: pid_t) -> NSRect? {
        guard ownerPid > 0 else { return nil }
        let app = AXUIElementCreateApplication(ownerPid)
        let ax = axPoint(from: screenPoint)
        var element: AXUIElement?
        guard AXUIElementCopyElementAtPosition(app, Float(ax.x), Float(ax.y), &element) == .success,
              let element else {
            return nil
        }
        return appKitRect(fromAxElement: element)
    }

    /// Converts a `kCGWindowBounds` dictionary from top-left main-display space into AppKit space.
    ///
    /// - Parameters:
    ///   - bounds: Raw `kCGWindowBounds` dictionary value from `CGWindowListCopyWindowInfo`.
    /// - Returns: Converted `NSRect` in AppKit coordinates, or `nil` if malformed.
    /// - Throws: Never.
    /// - Example: `WindowPicker.appKitRect(fromWindowBounds: entry[kCGWindowBounds as String])`
    private static func appKitRect(fromWindowBounds bounds: Any?) -> NSRect? {
        guard let dict = bounds as? [String: Any] else { return nil }
        guard let x = cgFloat(dict["X"]),
              let y = cgFloat(dict["Y"]),
              let width = cgFloat(dict["Width"]),
              let height = cgFloat(dict["Height"]) else {
            return nil
        }
        return appKitRect(topLeftX: x, topLeftY: y, width: width, height: height)
    }

    /// Reads `kAXPosition` and `kAXSize` and converts them into AppKit screen space.
    ///
    /// - Parameters:
    ///   - element: Accessibility UI element to inspect.
    /// - Returns: Element frame in AppKit screen coordinates, or `nil` when attributes are missing.
    /// - Throws: Never.
    /// - Example: `WindowPicker.appKitRect(fromAxElement: element)`
    private static func appKitRect(fromAxElement element: AXUIElement) -> NSRect? {
        guard let position = axPointValue(element, attribute: kAXPositionAttribute as CFString),
              let size = axSizeValue(element, attribute: kAXSizeAttribute as CFString) else {
            return nil
        }
        return appKitRect(topLeftX: position.x, topLeftY: position.y, width: size.width, height: size.height)
    }

    /// Flips a top-left main-display rectangle into AppKit's bottom-left screen space.
    ///
    /// - Parameters:
    ///   - topLeftX: Left coordinate in top-left display space.
    ///   - topLeftY: Top coordinate in top-left display space.
    ///   - width: Rectangle width in points.
    ///   - height: Rectangle height in points.
    /// - Returns: Equivalent `NSRect` in AppKit screen coordinates.
    /// - Throws: Never.
    /// - Example: `WindowPicker.appKitRect(topLeftX: 0, topLeftY: 0, width: 200, height: 100)`
    private static func appKitRect(topLeftX: CGFloat, topLeftY: CGFloat, width: CGFloat, height: CGFloat) -> NSRect {
        NSRect(
            x: topLeftX,
            y: primaryHeight() - topLeftY - height,
            width: width,
            height: height
        )
    }

    /// Converts an AppKit screen point into accessibility top-left coordinates.
    ///
    /// - Parameters:
    ///   - point: Point in AppKit bottom-left screen coordinates.
    /// - Returns: Equivalent `CGPoint` in top-left accessibility coordinates.
    /// - Throws: Never.
    /// - Example: `WindowPicker.axPoint(from: screenPoint)`
    private static func axPoint(from point: NSPoint) -> CGPoint {
        CGPoint(x: point.x, y: primaryHeight() - point.y)
    }

    /// Height of the display whose AppKit origin is zero. That display is the flip origin.
    ///
    /// - Parameters: None.
    /// - Returns: Primary display height in points, or `0` if unavailable.
    /// - Throws: Never.
    /// - Example: `let h = WindowPicker.primaryHeight()`
    private static func primaryHeight() -> CGFloat {
        NSScreen.screens.first { $0.frame.origin == .zero }?.frame.height
            ?? NSScreen.main?.frame.height
            ?? 0
    }

    /// Extracts a `CGFloat` from an optional bridged numeric value.
    ///
    /// - Parameters:
    ///   - value: Bridged dictionary value expected to be an `NSNumber`.
    /// - Returns: Converted `CGFloat`, or `nil` when `value` is not numeric.
    /// - Throws: Never.
    /// - Example: `WindowPicker.cgFloat(dict["X"])`
    private static func cgFloat(_ value: Any?) -> CGFloat? {
        (value as? NSNumber).map { CGFloat($0.doubleValue) }
    }

    /// Reads a `CGPoint` accessibility attribute from `element`.
    ///
    /// - Parameters:
    ///   - element: Target accessibility UI element.
    ///   - attribute: Accessibility attribute name such as `kAXPositionAttribute`.
    /// - Returns: Decoded `CGPoint`, or `nil` if the attribute is missing or not an `AXValue`.
    /// - Throws: Never.
    /// - Example: `WindowPicker.axPointValue(element, attribute: kAXPositionAttribute as CFString)`
    private static func axPointValue(_ element: AXUIElement, attribute: CFString) -> CGPoint? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute, &ref) == .success, let ref else {
            return nil
        }
        guard CFGetTypeID(ref) == AXValueGetTypeID() else { return nil }
        var point = CGPoint.zero
        return AXValueGetValue(unsafeDowncast(ref, to: AXValue.self), .cgPoint, &point) ? point : nil
    }

    /// Reads a `CGSize` accessibility attribute from `element`.
    ///
    /// - Parameters:
    ///   - element: Target accessibility UI element.
    ///   - attribute: Accessibility attribute name such as `kAXSizeAttribute`.
    /// - Returns: Decoded `CGSize`, or `nil` if the attribute is missing or not an `AXValue`.
    /// - Throws: Never.
    /// - Example: `WindowPicker.axSizeValue(element, attribute: kAXSizeAttribute as CFString)`
    private static func axSizeValue(_ element: AXUIElement, attribute: CFString) -> CGSize? {
        var ref: CFTypeRef?
        guard AXUIElementCopyAttributeValue(element, attribute, &ref) == .success, let ref else {
            return nil
        }
        guard CFGetTypeID(ref) == AXValueGetTypeID() else { return nil }
        var size = CGSize.zero
        return AXValueGetValue(unsafeDowncast(ref, to: AXValue.self), .cgSize, &size) ? size : nil
    }
}
