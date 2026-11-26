import AppKit
import CoreGraphics
import Foundation

/// Action selected by the user upon confirming a rectangular capture selection.
public enum OverlayConfirmAction: Sendable {
    /// Copy cropped screenshot directly to clipboard.
    case copy
    /// Open cropped screenshot in the FastStone-style annotation editor.
    case edit
    /// Append cropped screenshot directly to the multi-image stitcher queue.
    case addToStitch
    /// Open the Save dialog immediately for PNG/JPEG/WebP export.
    case save
}

/// Interactive handle state for selection manipulation inside `OverlayView`.
private enum SelectionDragMode {
    case none
    case creating(origin: NSPoint)
    case moving(startMouse: NSPoint, initialRect: NSRect)
    case resizing(handle: HandleKind, startMouse: NSPoint, initialRect: NSRect)
}

/// Eight corner/edge resize handles around an active selection rectangle.
private enum HandleKind: CaseIterable {
    case topLeft, top, topRight, right, bottomRight, bottom, bottomLeft, left
}

/// Manages synchronized full-screen translucent selection overlay windows across all connected monitors.
@MainActor
public final class MultiDisplayOverlayController {
    private var windows: [OverlayWindow] = []
    private let defaultAction: OverlayConfirmAction
    private let onComplete: (CoreImageData, OverlayConfirmAction) -> Void
    private let onCancel: () -> Void

    /// Creates a multi-monitor overlay controller for the captured display snapshots.
    ///
    /// - Parameters:
    ///   - displays: Captured snapshots of all active displays.
    ///   - defaultAction: Action triggered by `Enter` or double-click (`.edit` for normal capture, `.addToStitch` for stitch capture).
    ///   - onComplete: Callback invoked with cropped `CoreImageData` and chosen action.
    ///   - onCancel: Callback invoked when cancelled via `Esc` or Cancel button.
    /// - Returns: Initialized overlay controller.
    /// - Throws: Never.
    /// - Example: `let ctrl = MultiDisplayOverlayController(displays: ds, defaultAction: .edit, onComplete: ..., onCancel: ...)`
    public init(
        displays: [CapturedDisplay],
        defaultAction: OverlayConfirmAction = .edit,
        onComplete: @escaping (CoreImageData, OverlayConfirmAction) -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.defaultAction = defaultAction
        self.onComplete = onComplete
        self.onCancel = onCancel

        for disp in displays {
            let win = OverlayWindow(
                display: disp,
                defaultAction: defaultAction,
                onConfirm: { [weak self] cropped, action in
                    self?.dismissAll()
                    self?.onComplete(cropped, action)
                },
                onCancel: { [weak self] in
                    self?.dismissAll()
                    self?.onCancel()
                }
            )
            windows.append(win)
        }
    }

    /// Shows all display overlay windows and activates the one under the current mouse cursor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayController.show()`
    public func show() {
        let mouseLoc = NSEvent.mouseLocation
        NSApp.activate(ignoringOtherApps: true)
        var activeWin: OverlayWindow?
        for win in windows {
            win.orderFrontRegardless()
            if win.frame.contains(mouseLoc) {
                activeWin = win
            }
        }
        (activeWin ?? windows.first)?.makeKeyAndOrderFront(nil)
    }

    /// Closes and releases all active overlay windows.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayController.dismissAll()`
    public func dismissAll() {
        for win in windows {
            win.orderOut(nil)
            win.close()
        }
        windows.removeAll()
    }
}

/// Borderless screen-saver-level window hosting an interactive selection overlay for one monitor.
@MainActor
public final class OverlayWindow: NSWindow {
    private let overlayView: OverlayView

    /// Initializes a full-screen borderless overlay window matching `display.appKitFrame`.
    ///
    /// - Parameters:
    ///   - display: Captured display snapshot and DPI metadata.
    ///   - defaultAction: Default confirm action for `Enter` / double-click.
    ///   - onConfirm: Invoked with cropped image and action when confirmed.
    ///   - onCancel: Invoked when cancelled via `Esc`.
    /// - Returns: Configured `OverlayWindow`.
    /// - Throws: Never.
    /// - Example: `let win = OverlayWindow(display: d, defaultAction: .edit, onConfirm: ..., onCancel: ...)`
    public init(
        display: CapturedDisplay,
        defaultAction: OverlayConfirmAction,
        onConfirm: @escaping (CoreImageData, OverlayConfirmAction) -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.overlayView = OverlayView(
            frame: NSRect(origin: .zero, size: display.appKitFrame.size),
            display: display,
            defaultAction: defaultAction,
            onConfirm: onConfirm,
            onCancel: onCancel
        )
        super.init(
            contentRect: display.appKitFrame,
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        self.isReleasedWhenClosed = false
        self.level = .screenSaver
        self.isOpaque = true
        self.hasShadow = false
        self.backgroundColor = .black
        self.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .stationary]
        self.acceptsMouseMovedEvents = true
        self.contentView = overlayView
        self.makeFirstResponder(overlayView)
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
}

/// Interactive canvas rendering the frozen display screenshot, dimmed mask, selection handles,
/// pixel dimension badge, magnifier loupe, color picker, and floating action bar.
@MainActor
private final class OverlayView: NSView {
    private let display: CapturedDisplay
    private let defaultAction: OverlayConfirmAction
    private let onConfirm: (CoreImageData, OverlayConfirmAction) -> Void
    private let onCancel: () -> Void

    private var selection: NSRect = .zero
    private var hasSelection: Bool = false
    private var dragMode: SelectionDragMode = .none
    private var cursorPoint: NSPoint = .zero
    private var spacePressed: Bool = false
    private var lastPanPoint: NSPoint?
    private var copiedHexFeedback: String?
    private var trackingArea: NSTrackingArea?

    private let actionBarContainer = NSVisualEffectView()
    private let actionBar = NSStackView()
    private let handleSize: CGFloat = 8.0

    /// Creates an interactive `OverlayView` for a single monitor snapshot.
    ///
    /// - Parameters:
    ///   - frame: Local view bounds matching the monitor logical size.
    ///   - display: Captured display data.
    ///   - defaultAction: Default confirm action.
    ///   - onConfirm: Completion callback.
    ///   - onCancel: Cancellation callback.
    /// - Returns: Initialized `OverlayView`.
    /// - Throws: Never.
    /// - Example: Created by `OverlayWindow`.
    init(
        frame: NSRect,
        display: CapturedDisplay,
        defaultAction: OverlayConfirmAction,
        onConfirm: @escaping (CoreImageData, OverlayConfirmAction) -> Void,
        onCancel: @escaping () -> Void
    ) {
        self.display = display
        self.defaultAction = defaultAction
        self.onConfirm = onConfirm
        self.onCancel = onCancel
        super.init(frame: frame)
        setupActionBar()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Uses top-left flipped coordinates so logical points align 1:1 with `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit layout/drawing.
    override var isFlipped: Bool { true }

    /// Accepts first responder status to receive arrow-key nudge, Space pan, `C` color copy, `Enter`, and `Esc`.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var acceptsFirstResponder: Bool { true }

    /// Configures tracking areas to receive live mouse movement for the magnifier loupe and color readout.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit on view resize.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = trackingArea {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.activeAlways, .mouseMoved, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        trackingArea = area
    }

    /// Builds a bright, frosted macOS-native floating action toolbar positioned beneath the active selection.
    ///
    /// Uses a translucent light frosted surface with crisp border, soft elevation shadow, SF Symbols,
    /// hover states, and an accent highlight on the active default confirm action.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupActionBar() {
        actionBarContainer.material = .popover
        actionBarContainer.blendingMode = .withinWindow
        actionBarContainer.state = .active
        actionBarContainer.appearance = NSAppearance(named: .aqua)
        actionBarContainer.wantsLayer = true
        actionBarContainer.layer?.cornerRadius = 10
        actionBarContainer.layer?.masksToBounds = false
        actionBarContainer.layer?.backgroundColor = NSColor(
            srgbRed: 0.97, green: 0.98, blue: 0.99, alpha: 0.93
        ).cgColor
        actionBarContainer.layer?.borderWidth = 1.0
        actionBarContainer.layer?.borderColor = NSColor(white: 1.0, alpha: 0.75).cgColor
        actionBarContainer.layer?.shadowColor = NSColor.black.cgColor
        actionBarContainer.layer?.shadowOpacity = 0.24
        actionBarContainer.layer?.shadowRadius = 10
        actionBarContainer.layer?.shadowOffset = NSSize(width: 0, height: -3)
        actionBarContainer.isHidden = true

        actionBar.orientation = .horizontal
        actionBar.alignment = .centerY
        actionBar.spacing = 4
        actionBar.edgeInsets = NSEdgeInsets(top: 5, left: 6, bottom: 5, right: 6)
        actionBar.translatesAutoresizingMaskIntoConstraints = false

        let items: [(String, String, OverlayConfirmAction?, Selector, Bool)] = [
            (L.tr("overlay.edit"), "pencil.tip.crop.circle", .edit, #selector(handleEditAction), false),
            (L.tr("overlay.copy"), "doc.on.doc", .copy, #selector(handleCopyAction), false),
            (L.tr("overlay.stitch_add"), "rectangle.stack.badge.plus", .addToStitch, #selector(handleStitchAction), false),
            (L.tr("overlay.save"), "square.and.arrow.down", .save, #selector(handleSaveAction), false),
            (L.tr("overlay.cancel"), "xmark", nil, #selector(handleCancelAction), true),
        ]

        for (index, item) in items.enumerated() {
            if index == items.count - 1 {
                let divider = NSView()
                divider.wantsLayer = true
                divider.layer?.backgroundColor = NSColor(white: 0.0, alpha: 0.12).cgColor
                divider.translatesAutoresizingMaskIntoConstraints = false
                divider.widthAnchor.constraint(equalToConstant: 1).isActive = true
                divider.heightAnchor.constraint(equalToConstant: 18).isActive = true
                actionBar.addArrangedSubview(divider)
            }
            let isPrimary = item.2 == defaultAction
            let btn = OverlayToolbarButton(
                title: item.0,
                symbolName: item.1,
                isPrimary: isPrimary,
                isDestructive: item.4,
                target: self,
                action: item.3
            )
            actionBar.addArrangedSubview(btn)
        }

        actionBarContainer.addSubview(actionBar)
        NSLayoutConstraint.activate([
            actionBar.topAnchor.constraint(equalTo: actionBarContainer.topAnchor),
            actionBar.bottomAnchor.constraint(equalTo: actionBarContainer.bottomAnchor),
            actionBar.leadingAnchor.constraint(equalTo: actionBarContainer.leadingAnchor),
            actionBar.trailingAnchor.constraint(equalTo: actionBarContainer.trailingAnchor),
        ])
        addSubview(actionBarContainer)
    }

    /// Repositions the floating action toolbar cleanly below (or above) the active selection rectangle.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called whenever `selection` changes.
    private func updateActionBarPosition() {
        guard hasSelection, selection.width >= 4, selection.height >= 4 else {
            actionBarContainer.isHidden = true
            return
        }
        let fit = actionBar.fittingSize
        let barSize = NSSize(width: max(360, fit.width), height: max(36, fit.height))
        var bx = selection.maxX - barSize.width
        bx = max(8, min(bounds.width - barSize.width - 8, bx))
        var by = selection.maxY + 10
        if by + barSize.height > bounds.height - 8 {
            by = max(8, selection.minY - barSize.height - 10)
        }
        actionBarContainer.frame = NSRect(origin: NSPoint(x: bx, y: by), size: barSize)
        actionBarContainer.isHidden = false
    }

    /// Draws the full-display capture, darkened overlay outside selection, border, 8 handles,
    /// physical pixel size badge, and cursor magnifier loupe + color readout.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw region provided by AppKit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit display cycle.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }

        // Draw captured screenshot right-side-up inside flipped NSView
        ctx.saveGState()
        ctx.translateBy(x: 0, y: bounds.height)
        ctx.scaleBy(x: 1, y: -1)
        ctx.draw(display.cgImage, in: bounds)
        ctx.restoreGState()

        // Dim exterior using even-odd fill around selection cutout
        let maskPath = CGMutablePath()
        maskPath.addRect(bounds)
        if hasSelection && selection.width > 0 && selection.height > 0 {
            maskPath.addRect(selection)
        }
        ctx.saveGState()
        ctx.setFillColor(NSColor(white: 0.0, alpha: 0.45).cgColor)
        ctx.addPath(maskPath)
        ctx.fillPath(using: .evenOdd)
        ctx.restoreGState()

        if hasSelection && selection.width > 0 && selection.height > 0 {
            // Crisp cyan selection outline
            NSColor(srgbRed: 0.16, green: 0.72, blue: 1.0, alpha: 1.0).setStroke()
            let border = NSBezierPath(rect: selection)
            border.lineWidth = 1.5
            border.stroke()

            // Eight corner and edge handles
            for handle in HandleKind.allCases {
                let rect = handleRect(for: handle)
                NSColor.white.setFill()
                NSColor(srgbRed: 0.16, green: 0.72, blue: 1.0, alpha: 1.0).setStroke()
                let path = NSBezierPath(rect: rect)
                path.fill()
                path.lineWidth = 1.0
                path.stroke()
            }

            drawDimensionBadge()
        }

        let hoveringActionBar = !actionBarContainer.isHidden
            && actionBarContainer.frame.insetBy(dx: -8, dy: -8).contains(cursorPoint)
        if !hoveringActionBar {
            drawMagnifierLoupe(in: ctx)
        }
    }

    /// Draws the physical pixel size pill (`W × H px`) above the selection rectangle in matching frosted styling.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `draw(_:)`.
    private func drawDimensionBadge() {
        let scale = display.geometry.scale_factor
        let pw = Int((Double(selection.width) * scale).rounded())
        let ph = Int((Double(selection.height) * scale).rounded())
        let text = "\(pw) × \(ph) px"
        let attrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedSystemFont(ofSize: 12, weight: .semibold),
            .foregroundColor: NSColor(srgbRed: 0.12, green: 0.14, blue: 0.18, alpha: 1.0),
        ]
        let size = (text as NSString).size(withAttributes: attrs)
        let pillW = size.width + 16
        let pillH = size.height + 8
        let px = max(8, min(bounds.width - pillW - 8, selection.minX))
        let py = selection.minY >= pillH + 10 ? selection.minY - pillH - 8 : selection.minY + 8
        let pill = NSRect(x: px, y: py, width: pillW, height: pillH)

        let path = NSBezierPath(roundedRect: pill, xRadius: 6, yRadius: 6)
        NSColor(srgbRed: 0.97, green: 0.98, blue: 0.99, alpha: 0.94).setFill()
        path.fill()
        NSColor(white: 0.0, alpha: 0.14).setStroke()
        path.lineWidth = 1.0
        path.stroke()
        (text as NSString).draw(at: NSPoint(x: px + 8, y: py + 4), withAttributes: attrs)
    }

    /// Draws a 9×9 zoomed magnifier loupe and RGB/HEX color readout near the cursor.
    ///
    /// - Parameters:
    ///   - ctx: Active CoreGraphics drawing context.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `draw(_:)`.
    private func drawMagnifierLoupe(in ctx: CGContext) {
        let loupeW: CGFloat = 126
        let gridH: CGFloat = 108
        let infoH: CGFloat = 44
        let totalH = gridH + infoH

        var lx = cursorPoint.x + 22
        var ly = cursorPoint.y + 22
        if lx + loupeW > bounds.width - 8 { lx = cursorPoint.x - loupeW - 22 }
        if ly + totalH > bounds.height - 8 { ly = cursorPoint.y - totalH - 22 }
        lx = max(8, lx)
        ly = max(8, ly)

        let scale = display.geometry.scale_factor
        let pxX = max(0, min(Int(display.image.width) - 1, Int((Double(cursorPoint.x) * scale).rounded())))
        let pxY = max(0, min(Int(display.image.height) - 1, Int((Double(cursorPoint.y) * scale).rounded())))

        let cardRect = NSRect(x: lx, y: ly, width: loupeW, height: totalH)
        let cardPath = NSBezierPath(roundedRect: cardRect, xRadius: 8, yRadius: 8)
        NSColor(srgbRed: 0.97, green: 0.98, blue: 0.99, alpha: 0.95).setFill()
        cardPath.fill()

        // 9x9 zoomed pixel cells clipped to the top rounded corners of the card
        ctx.saveGState()
        cardPath.addClip()
        let cells = 9
        let cellSize = loupeW / CGFloat(cells)
        let cellH = gridH / CGFloat(cells)
        let half = cells / 2
        for dy in -half...half {
            for dx in -half...half {
                let sx = max(0, min(Int(display.image.width) - 1, pxX + dx))
                let sy = max(0, min(Int(display.image.height) - 1, pxY + dy))
                let c = pixelAt(x: sx, y: sy)
                ctx.setFillColor(
                    NSColor(
                        srgbRed: CGFloat(c.r) / 255.0,
                        green: CGFloat(c.g) / 255.0,
                        blue: CGFloat(c.b) / 255.0,
                        alpha: 1.0
                    ).cgColor
                )
                let cellRect = CGRect(
                    x: lx + CGFloat(dx + half) * cellSize,
                    y: ly + CGFloat(dy + half) * cellH,
                    width: cellSize,
                    height: cellH
                )
                ctx.fill(cellRect)
            }
        }
        ctx.restoreGState()

        // Subtle separator between zoomed grid and color footer
        NSColor(white: 0.0, alpha: 0.12).setFill()
        NSRect(x: lx, y: ly + gridH, width: loupeW, height: 1).fill()

        // Center pixel crosshair highlight
        let centerRect = NSRect(
            x: lx + CGFloat(half) * cellSize,
            y: ly + CGFloat(half) * cellH,
            width: cellSize,
            height: cellH
        )
        NSColor(srgbRed: 0.08, green: 0.50, blue: 0.98, alpha: 1.0).setStroke()
        let cross = NSBezierPath(rect: centerRect)
        cross.lineWidth = 1.5
        cross.stroke()

        // Crisp card border
        NSColor(white: 0.0, alpha: 0.16).setStroke()
        cardPath.lineWidth = 1.0
        cardPath.stroke()

        // Live color swatch + readout
        let centerColor = pixelAt(x: pxX, y: pxY)
        let swatchRect = NSRect(x: lx + 8, y: ly + gridH + 7, width: 10, height: 10)
        NSColor(
            srgbRed: CGFloat(centerColor.r) / 255.0,
            green: CGFloat(centerColor.g) / 255.0,
            blue: CGFloat(centerColor.b) / 255.0,
            alpha: 1.0
        ).setFill()
        let swatchPath = NSBezierPath(roundedRect: swatchRect, xRadius: 2, yRadius: 2)
        swatchPath.fill()
        NSColor(white: 0.0, alpha: 0.2).setStroke()
        swatchPath.lineWidth = 0.75
        swatchPath.stroke()

        let hex = String(format: "#%02X%02X%02X", centerColor.r, centerColor.g, centerColor.b)
        let copyBadge = AppStateManager.shared.shortcutDisplay("overlay_copy_color")
        let topLine = copiedHexFeedback ?? "\(hex) [\(copyBadge)]"
        let rgb = "RGB(\(centerColor.r),\(centerColor.g),\(centerColor.b))"
        let hexAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedSystemFont(ofSize: 10, weight: .semibold),
            .foregroundColor: NSColor(srgbRed: 0.12, green: 0.14, blue: 0.18, alpha: 1.0),
        ]
        let rgbAttrs: [NSAttributedString.Key: Any] = [
            .font: NSFont.monospacedSystemFont(ofSize: 9.5, weight: .regular),
            .foregroundColor: NSColor(srgbRed: 0.34, green: 0.37, blue: 0.42, alpha: 1.0),
        ]
        (topLine as NSString).draw(at: NSPoint(x: lx + 23, y: ly + gridH + 5), withAttributes: hexAttrs)
        (rgb as NSString).draw(at: NSPoint(x: lx + 8, y: ly + gridH + 23), withAttributes: rgbAttrs)
    }

    /// Reads an RGBA pixel from `display.image` clamped to valid bounds.
    ///
    /// - Parameters:
    ///   - x: Physical pixel X coordinate.
    ///   - y: Physical pixel Y coordinate.
    /// - Returns: `RgbaColorDTO` at `(x, y)`.
    /// - Throws: Never.
    /// - Example: `let c = pixelAt(x: 10, y: 20)`
    private func pixelAt(x: Int, y: Int) -> RgbaColorDTO {
        let w = Int(display.image.width)
        let h = Int(display.image.height)
        let cx = max(0, min(w - 1, x))
        let cy = max(0, min(h - 1, y))
        let off = (cy * w + cx) * 4
        guard off + 3 < display.image.rgba.count else {
            return RgbaColorDTO(r: 0, g: 0, b: 0, a: 255)
        }
        return RgbaColorDTO(
            r: display.image.rgba[off],
            g: display.image.rgba[off + 1],
            b: display.image.rgba[off + 2],
            a: display.image.rgba[off + 3]
        )
    }

    /// Computes the drawing rectangle for one of the eight selection resize handles.
    ///
    /// - Parameters:
    ///   - handle: Handle corner or edge midpoint.
    /// - Returns: Local `NSRect` centered on the handle anchor.
    /// - Throws: Never.
    /// - Example: `let r = handleRect(for: .bottomRight)`
    private func handleRect(for handle: HandleKind) -> NSRect {
        let midX = selection.midX
        let midY = selection.midY
        let pt: NSPoint
        switch handle {
        case .topLeft: pt = NSPoint(x: selection.minX, y: selection.minY)
        case .top: pt = NSPoint(x: midX, y: selection.minY)
        case .topRight: pt = NSPoint(x: selection.maxX, y: selection.minY)
        case .right: pt = NSPoint(x: selection.maxX, y: midY)
        case .bottomRight: pt = NSPoint(x: selection.maxX, y: selection.maxY)
        case .bottom: pt = NSPoint(x: midX, y: selection.maxY)
        case .bottomLeft: pt = NSPoint(x: selection.minX, y: selection.maxY)
        case .left: pt = NSPoint(x: selection.minX, y: midY)
        }
        return NSRect(x: pt.x - handleSize * 0.5, y: pt.y - handleSize * 0.5, width: handleSize, height: handleSize)
    }

    /// Hit-tests which handle (if any) lies under `point`.
    ///
    /// - Parameters:
    ///   - point: Local view coordinates.
    /// - Returns: Matched `HandleKind` or `nil`.
    /// - Throws: Never.
    /// - Example: `if let h = hitTestHandle(at: pt) { ... }`
    private func hitTestHandle(at point: NSPoint) -> HandleKind? {
        for handle in HandleKind.allCases {
            if handleRect(for: handle).insetBy(dx: -4, dy: -4).contains(point) {
                return handle
            }
        }
        return nil
    }

    /// Updates cursor coordinates for the magnifier loupe and pans selection when Spacebar is held.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-moved event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseMoved(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        if spacePressed, hasSelection, let prev = lastPanPoint {
            let dx = pt.x - prev.x
            let dy = pt.y - prev.y
            selection.origin.x = max(0, min(bounds.width - selection.width, selection.origin.x + dx))
            selection.origin.y = max(0, min(bounds.height - selection.height, selection.origin.y + dy))
            updateActionBarPosition()
        }
        lastPanPoint = pt
        cursorPoint = pt
        needsDisplay = true
    }

    /// Starts creating, resizing, or moving a selection rectangle; double-click inside selection confirms immediately.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        cursorPoint = pt

        if hasSelection && event.clickCount == 2 && selection.contains(pt) {
            confirmSelection(action: defaultAction)
            return
        }

        if hasSelection, let handle = hitTestHandle(at: pt) {
            dragMode = .resizing(handle: handle, startMouse: pt, initialRect: selection)
            return
        }
        if hasSelection && selection.contains(pt) {
            dragMode = .moving(startMouse: pt, initialRect: selection)
            return
        }

        hasSelection = true
        selection = NSRect(origin: pt, size: .zero)
        dragMode = .creating(origin: pt)
        actionBarContainer.isHidden = true
        needsDisplay = true
    }

    /// Updates selection bounds smoothly during pointer drag in any direction.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        cursorPoint = pt

        switch dragMode {
        case .none:
            break
        case .creating(let origin):
            let clampedX = max(0, min(bounds.width, pt.x))
            let clampedY = max(0, min(bounds.height, pt.y))
            selection = NSRect(
                x: min(origin.x, clampedX),
                y: min(origin.y, clampedY),
                width: abs(clampedX - origin.x),
                height: abs(clampedY - origin.y)
            )
        case .moving(let startMouse, let initial):
            let dx = pt.x - startMouse.x
            let dy = pt.y - startMouse.y
            selection = NSRect(
                x: max(0, min(bounds.width - initial.width, initial.origin.x + dx)),
                y: max(0, min(bounds.height - initial.height, initial.origin.y + dy)),
                width: initial.width,
                height: initial.height
            )
        case .resizing(let handle, let startMouse, let initial):
            let dx = pt.x - startMouse.x
            let dy = pt.y - startMouse.y
            var left = initial.minX
            var top = initial.minY
            var right = initial.maxX
            var bottom = initial.maxY
            switch handle {
            case .topLeft: left += dx; top += dy
            case .top: top += dy
            case .topRight: right += dx; top += dy
            case .right: right += dx
            case .bottomRight: right += dx; bottom += dy
            case .bottom: bottom += dy
            case .bottomLeft: left += dx; bottom += dy
            case .left: left += dx
            }
            let x0 = max(0, min(bounds.width, min(left, right)))
            let y0 = max(0, min(bounds.height, min(top, bottom)))
            let x1 = max(0, min(bounds.width, max(left, right)))
            let y1 = max(0, min(bounds.height, max(top, bottom)))
            selection = NSRect(x: x0, y: y0, width: max(1, x1 - x0), height: max(1, y1 - y0))
        }

        updateActionBarPosition()
        needsDisplay = true
    }

    /// Finalizes the active drag operation and shows the floating action toolbar.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        dragMode = .none
        updateActionBarPosition()
        needsDisplay = true
    }

    /// Handles `Esc` cancel, `Enter` confirm, `Space` pan, `C` hex color copy, and arrow key `1px` fine-tune.
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        let stepPx: CGFloat = event.modifierFlags.contains(.shift) ? 10.0 : 1.0
        let logicalStep = stepPx / CGFloat(display.geometry.scale_factor)

        switch event.keyCode {
        case 53: // Esc
            onCancel()
        case 36, 76: // Return / Enter
            if hasSelection && selection.width >= 1 && selection.height >= 1 {
                confirmSelection(action: defaultAction)
            }
        case 49: // Spacebar pan
            spacePressed = true
            lastPanPoint = cursorPoint
        case 123: // Left arrow
            nudgeSelection(dx: -logicalStep, dy: 0)
        case 124: // Right arrow
            nudgeSelection(dx: logicalStep, dy: 0)
        case 125: // Down arrow
            nudgeSelection(dx: 0, dy: logicalStep)
        case 126: // Up arrow
            nudgeSelection(dx: 0, dy: -logicalStep)
        default:
            if AppStateManager.shared.matchesShortcut("overlay_copy_color", event: event) {
                let scale = display.geometry.scale_factor
                let pxX = Int((Double(cursorPoint.x) * scale).rounded())
                let pxY = Int((Double(cursorPoint.y) * scale).rounded())
                let c = pixelAt(x: pxX, y: pxY)
                let hex = String(format: "#%02X%02X%02X", c.r, c.g, c.b)
                MacScreenCapture.copyTextToPasteboard(hex)
                copiedHexFeedback = L.tr("overlay.copied_color", ["hex": hex])
                needsDisplay = true
            }
        }
    }

    /// Releases Spacebar pan mode when the space key is lifted.
    ///
    /// - Parameters:
    ///   - event: AppKit key-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyUp(with event: NSEvent) {
        if event.keyCode == 49 {
            spacePressed = false
            lastPanPoint = nil
        }
    }

    /// Nudges the selection rectangle by `(dx, dy)` logical points while keeping it inside monitor bounds.
    ///
    /// - Parameters:
    ///   - dx: Logical X shift.
    ///   - dy: Logical Y shift.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `nudgeSelection(dx: 0.5, dy: 0)`
    private func nudgeSelection(dx: CGFloat, dy: CGFloat) {
        guard hasSelection else { return }
        selection.origin.x = max(0, min(bounds.width - selection.width, selection.origin.x + dx))
        selection.origin.y = max(0, min(bounds.height - selection.height, selection.origin.y + dy))
        updateActionBarPosition()
        needsDisplay = true
    }

    /// Crops the selected region through `riftshot-core` DPI math and delivers the result to `onConfirm`.
    ///
    /// - Parameters:
    ///   - action: Chosen output action (`.edit`, `.copy`, `.addToStitch`, or `.save`).
    /// - Returns: None.
    /// - Throws: Never; core errors are displayed via `NSAlert`.
    /// - Example: `confirmSelection(action: .copy)`
    private func confirmSelection(action: OverlayConfirmAction) {
        guard hasSelection, selection.width >= 1, selection.height >= 1 else { return }
        let globalLogical = LogicalRectDTO(
            x: display.geometry.origin_x + Double(selection.minX),
            y: display.geometry.origin_y + Double(selection.minY),
            width: Double(selection.width),
            height: Double(selection.height)
        )
        do {
            let cropped = try CoreBridge.cropRGBA(
                image: display.image,
                display: display.geometry,
                selection: globalLogical
            )
            onConfirm(cropped, action)
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }

    /// Action handler for the Edit button.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by floating action toolbar.
    @objc private func handleEditAction() { confirmSelection(action: .edit) }

    /// Action handler for the Copy button.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by floating action toolbar.
    @objc private func handleCopyAction() { confirmSelection(action: .copy) }

    /// Action handler for the Stitch+ button.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by floating action toolbar.
    @objc private func handleStitchAction() { confirmSelection(action: .addToStitch) }

    /// Action handler for the Save button.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by floating action toolbar.
    @objc private func handleSaveAction() { confirmSelection(action: .save) }

    /// Action handler for the Cancel button.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by floating action toolbar.
    @objc private func handleCancelAction() { onCancel() }
}

/// Custom flat-pill button with SF Symbol icon, clean hover fill, and accent styling for the overlay HUD toolbar.
@MainActor
private final class OverlayToolbarButton: NSButton {
    private let isPrimary: Bool
    private let isDestructive: Bool
    private var isHovered: Bool = false
    private var hoverTrackingArea: NSTrackingArea?

    /// Creates a styled floating toolbar action button with an SF Symbol icon and text label.
    ///
    /// - Parameters:
    ///   - title: Visible action label.
    ///   - symbolName: macOS SF Symbol name.
    ///   - isPrimary: Highlights the button with system blue accent styling when `true`.
    ///   - isDestructive: Uses subtle red hover styling for Cancel when `true`.
    ///   - target: Action target object.
    ///   - action: Target selector.
    /// - Returns: Configured `OverlayToolbarButton`.
    /// - Throws: Never.
    /// - Example: `OverlayToolbarButton(title: "Edit", symbolName: "pencil", isPrimary: true, isDestructive: false, target: self, action: #selector(handleEditAction))`
    init(
        title: String,
        symbolName: String,
        isPrimary: Bool,
        isDestructive: Bool,
        target: AnyObject?,
        action: Selector?
    ) {
        self.isPrimary = isPrimary
        self.isDestructive = isDestructive
        super.init(frame: .zero)
        self.target = target
        self.action = action
        self.isBordered = false
        self.wantsLayer = true
        self.layer?.cornerRadius = 7
        self.imagePosition = .imageLeading
        self.font = NSFont.systemFont(ofSize: 12, weight: isPrimary ? .semibold : .medium)

        if let sym = NSImage(systemSymbolName: symbolName, accessibilityDescription: title) {
            let cfg = NSImage.SymbolConfiguration(pointSize: 12, weight: .medium)
            self.image = sym.withSymbolConfiguration(cfg)
        }

        let fgColor: NSColor = isPrimary
            ? .white
            : NSColor(srgbRed: 0.14, green: 0.16, blue: 0.20, alpha: 1.0)
        self.contentTintColor = fgColor
        self.attributedTitle = NSAttributedString(
            string: " \(title)",
            attributes: [
                .font: self.font ?? NSFont.systemFont(ofSize: 12, weight: .medium),
                .foregroundColor: fgColor,
            ]
        )

        self.translatesAutoresizingMaskIntoConstraints = false
        self.heightAnchor.constraint(equalToConstant: 26).isActive = true
        updateVisualState()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Adds comfortable horizontal pill padding around the icon and text label.
    ///
    /// - Parameters: None.
    /// - Returns: Padded intrinsic content size.
    /// - Throws: Never.
    /// - Example: Queried automatically by Auto Layout.
    override var intrinsicContentSize: NSSize {
        let base = super.intrinsicContentSize
        return NSSize(width: base.width + 16, height: 26)
    }

    /// Registers mouse hover tracking for smooth pill feedback.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let area = hoverTrackingArea {
            removeTrackingArea(area)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.activeAlways, .mouseEnteredAndExited, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        hoverTrackingArea = area
    }

    /// Activates hovered pill background when pointer enters the button.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-entered event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseEntered(with event: NSEvent) {
        isHovered = true
        updateVisualState()
    }

    /// Restores resting pill background when pointer exits the button.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-exited event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseExited(with event: NSEvent) {
        isHovered = false
        updateVisualState()
    }

    /// Updates background fill color for primary, destructive, hovered, and resting states.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called on hover enter/exit and initialization.
    private func updateVisualState() {
        let bg: NSColor
        if isPrimary {
            bg = isHovered
                ? NSColor(srgbRed: 0.04, green: 0.44, blue: 0.92, alpha: 1.0)
                : NSColor(srgbRed: 0.08, green: 0.50, blue: 0.98, alpha: 1.0)
        } else if isDestructive {
            bg = isHovered
                ? NSColor(srgbRed: 0.92, green: 0.24, blue: 0.22, alpha: 0.16)
                : .clear
            let fg: NSColor = isHovered
                ? NSColor(srgbRed: 0.80, green: 0.14, blue: 0.14, alpha: 1.0)
                : NSColor(srgbRed: 0.32, green: 0.34, blue: 0.38, alpha: 1.0)
            contentTintColor = fg
            attributedTitle = NSAttributedString(
                string: attributedTitle.string,
                attributes: [
                    .font: font ?? NSFont.systemFont(ofSize: 12, weight: .medium),
                    .foregroundColor: fg,
                ]
            )
        } else {
            bg = isHovered
                ? NSColor(srgbRed: 0.0, green: 0.0, blue: 0.0, alpha: 0.08)
                : .clear
        }
        layer?.backgroundColor = bg.cgColor
    }
}
