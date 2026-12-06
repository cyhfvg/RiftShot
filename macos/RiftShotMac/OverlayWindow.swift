import AppKit
import CoreGraphics
import Foundation

/// Action selected by the user upon confirming a rectangular capture selection.
public enum OverlayConfirmAction: String, Sendable {
    case copy
    case edit
    case addToStitch
    case save
    case pin
}

/// Interactive handle state for selection manipulation inside `OverlayView`.
enum SelectionDragMode {
    case none
    case creating(origin: NSPoint)
    case moving(startMouse: NSPoint, initialRect: NSRect)
    case resizing(handle: HandleKind, startMouse: NSPoint, initialRect: NSRect)
}

/// Eight corner/edge resize handles around an active selection rectangle.
enum HandleKind: CaseIterable {
    case topLeft, top, topRight, right, bottomRight, bottom, bottomLeft, left
}

/// Union of every display frame, expressed in AppKit global coordinates (bottom-left origin).
public struct DesktopUnionFrame {
    /// Union rectangle covering every captured display.
    let rect: NSRect
    /// Offsets from the union origin to each display's AppKit frame origin.
    /// A nil entry means the display was skipped during capture.
    let displayOffsets: [CGDirectDisplayID: NSPoint]
}

/// Computes the union of every captured display frame plus per-display offsets from the union origin.
///
/// - Parameters:
///   - displays: Captured displays in any order.
/// - Returns: Union frame and per-display offsets, or `nil` when `displays` is empty.
/// - Throws: Never.
/// - Example: `let union = DesktopUnionFrame.compute(for: displays)`
public func desktopUnionFrame(for displays: [CapturedDisplay]) -> DesktopUnionFrame? {
    guard !displays.isEmpty else { return nil }
    var union = displays[0].appKitFrame
    for display in displays.dropFirst() {
        union = union.union(display.appKitFrame)
    }
    var offsets: [CGDirectDisplayID: NSPoint] = [:]
    offsets.reserveCapacity(displays.count)
    for display in displays {
        offsets[display.displayID] = NSPoint(
            x: display.appKitFrame.origin.x - union.origin.x,
            y: display.appKitFrame.origin.y - union.origin.y
        )
    }
    return DesktopUnionFrame(rect: union, displayOffsets: offsets)
}

/// Manages one borderless overlay window spanning the union of every connected monitor.
@MainActor
public final class MultiDisplayOverlayController {
    private var window: OverlayWindow?
    private let displays: [CapturedDisplay]
    private let defaultAction: OverlayConfirmAction
    private let pickMode: OverlayPickMode
    private let onComplete: (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void
    private let onCancel: () -> Void
    private let presetRegion: LogicalRectDTO?
    private var settingsObserver: NSObjectProtocol?

    /// Creates a full-desktop overlay controller for the captured display snapshots.
    ///
    /// - Parameters:
    ///   - displays: Captured snapshots of all active displays.
    ///   - defaultAction: Action triggered by `Enter` or double-click (`.edit` for normal capture, `.addToStitch` for stitch capture).
    ///   - onComplete: Callback invoked with cropped `CoreImageData`, chosen action, and committed `LogicalRectDTO?`.
    ///   - onCancel: Callback invoked when cancelled via `Esc` or Cancel button.
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect.
    /// - Returns: Initialized overlay controller.
    /// - Throws: Never.
    /// - Example: `let ctrl = MultiDisplayOverlayController(displays: ds, defaultAction: .edit, onComplete: ..., onCancel: ...)`
    public init(
        displays: [CapturedDisplay],
        defaultAction: OverlayConfirmAction = .edit,
        pickMode: OverlayPickMode = .region,
        onComplete: @escaping (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void,
        onCancel: @escaping () -> Void,
        presetRegion: LogicalRectDTO? = nil
    ) {
        self.displays = displays
        self.defaultAction = defaultAction
        self.pickMode = pickMode
        self.onComplete = onComplete
        self.onCancel = onCancel
        self.presetRegion = presetRegion

        guard let union = desktopUnionFrame(for: displays) else { return }
        window = OverlayWindow(
            displays: displays,
            unionFrame: union,
            defaultAction: defaultAction,
            pickMode: pickMode,
            onSelectionBegan: { [weak self] in
                self?.overlayView?.clearSelection()
            },
            onConfirm: { [weak self] cropped, action, region in
                self?.dismissAll()
                self?.onComplete(cropped, action, region)
            },
            onCancel: { [weak self] in
                self?.dismissAll()
                self?.onCancel()
            },
            presetRegion: presetRegion
        )

        settingsObserver = NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshLocalizedStrings()
            }
        }
    }

    /// Shows the full-desktop overlay window and activates it so keyboard shortcuts work.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayController.show()`
    public func show() {
        NSApp.activate(ignoringOtherApps: true)
        window?.orderFrontRegardless()
        window?.makeKeyAndOrderFront(nil)
        window?.seedPick()
    }

    /// Closes and releases the overlay window and detaches settings observers.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayController.dismissAll()`
    public func dismissAll() {
        if let obs = settingsObserver {
            NotificationCenter.default.removeObserver(obs)
            settingsObserver = nil
        }
        window?.orderOut(nil)
        window?.close()
        window = nil
    }

    /// Refreshes localized captions on the overlay view and floating toolbar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    private func refreshLocalizedStrings() {
        overlayView?.refreshLocalizedStrings()
    }

    /// The single full-desktop overlay view, or `nil` before creation completes.
    private var overlayView: OverlayView? { window?.contentView as? OverlayView }
}

/// Borderless screen-saver-level window hosting an interactive selection overlay across all monitors.
@MainActor
public final class OverlayWindow: NSWindow {
    private let overlayView: OverlayView

    /// Initializes one full-desktop borderless overlay window spanning every captured display.
    ///
    /// - Parameters:
    ///   - displays: Captured display snapshots in any order.
    ///   - unionFrame: Union AppKit frame and per-display offsets from the union origin.
    ///   - defaultAction: Default confirm action for `Enter` / double-click.
    ///   - onSelectionBegan: Invoked when the user begins interacting with the overlay.
    ///   - onConfirm: Invoked with cropped image and action when confirmed.
    ///   - onCancel: Invoked when cancelled via `Esc` or Cancel button.
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect.
    /// - Returns: Configured `OverlayWindow`.
    /// - Throws: Never.
    /// - Example: `let win = OverlayWindow(displays: ds, unionFrame: union, defaultAction: .edit, onSelectionBegan: {}, onConfirm: ..., onCancel: ...)`
    public init(
        displays: [CapturedDisplay],
        unionFrame: DesktopUnionFrame,
        defaultAction: OverlayConfirmAction,
        pickMode: OverlayPickMode = .region,
        onSelectionBegan: @escaping () -> Void = {},
        onConfirm: @escaping (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void,
        onCancel: @escaping () -> Void,
        presetRegion: LogicalRectDTO? = nil
    ) {
        self.overlayView = OverlayView(
            displays: displays,
            displayOffsets: unionFrame.displayOffsets,
            defaultAction: defaultAction,
            onSelectionBegan: onSelectionBegan,
            onConfirm: onConfirm,
            onCancel: onCancel,
            pickMode: pickMode,
            presetRegion: presetRegion
        )
        super.init(
            contentRect: unionFrame.rect,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        self.isReleasedWhenClosed = false
        self.level = .screenSaver
        self.isOpaque = true
        self.hasShadow = false
        self.backgroundColor = DesignColors.surfaceBlack
        self.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        self.acceptsMouseMovedEvents = true
        self.contentView = overlayView
        self.makeFirstResponder(overlayView)
        overlayView.applyPresetRegion()
    }

    /// Highlights the window or control under the cursor when pick mode is active.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `window.seedPick()`
    func seedPick() {
        overlayView.seedPick()
    }

    /// Allows the borderless overlay window to become key so keyboard shortcuts (`Esc`, `Enter`, arrows, `Space`) work.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override var canBecomeKey: Bool { true }

    /// Allows the borderless overlay window to become main window.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override var canBecomeMain: Bool { true }

    /// Clears any active selection and hides the floating toolbar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `win.clearSelection()`
    public func clearSelection() {
        overlayView.clearSelection()
    }

    /// Refreshes localized strings in the floating action bar and overlay view.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `win.refreshLocalizedStrings()`
    public func refreshLocalizedStrings() {
        overlayView.refreshLocalizedStrings()
    }
}

