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
    private let pickMode: OverlayPickMode
    private let onComplete: (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void
    private let onCancel: () -> Void
    private let presetRegion: LogicalRectDTO?
    private var settingsObserver: NSObjectProtocol?

    /// Creates a multi-monitor overlay controller for the captured display snapshots.
    ///
    /// - Parameters:
    ///   - displays: Captured snapshots of all active displays.
    ///   - defaultAction: Action triggered by `Enter` or double-click (`.edit` for normal capture, `.addToStitch` for stitch capture).
    ///   - onComplete: Callback invoked with cropped `CoreImageData`, chosen action, and committed `LogicalRectDTO?`.
    ///   - onCancel: Callback invoked when cancelled via `Esc` or Cancel button.
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect on every display.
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
        self.defaultAction = defaultAction
        self.pickMode = pickMode
        self.onComplete = onComplete
        self.onCancel = onCancel
        self.presetRegion = presetRegion

        for disp in displays {
            var createdWin: OverlayWindow?
            let win = OverlayWindow(
                display: disp,
                defaultAction: defaultAction,
                pickMode: pickMode,
                onSelectionBegan: { [weak self] in
                    guard let self, let active = createdWin else { return }
                    self.clearSelections(except: active)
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
            createdWin = win
            windows.append(win)
        }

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
        let keyWin = activeWin ?? windows.first
        keyWin?.makeKeyAndOrderFront(nil)
        keyWin?.seedPick()
    }

    /// Closes and releases all active overlay windows and detaches settings observers.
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
        for win in windows {
            win.orderOut(nil)
            win.close()
        }
        windows.removeAll()
    }

    /// Clears any prior selection and floating toolbar on monitors other than `activeWindow`.
    ///
    /// - Parameters:
    ///   - activeWindow: Monitor window where the user just started interacting.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `clearSelections(except: win)`
    private func clearSelections(except activeWindow: OverlayWindow) {
        for win in windows where win !== activeWindow {
            win.clearSelection()
        }
    }

    /// Refreshes localized captions across all active display overlay windows.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    private func refreshLocalizedStrings() {
        for win in windows {
            win.refreshLocalizedStrings()
        }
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
    ///   - onSelectionBegan: Invoked when the user begins interacting on this display.
    ///   - onConfirm: Invoked with cropped image and action when confirmed.
    ///   - onCancel: Invoked when cancelled via `Esc` or Cancel button.
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect.
    /// - Returns: Configured `OverlayWindow`.
    /// - Throws: Never.
    /// - Example: `let win = OverlayWindow(display: d, defaultAction: .edit, onSelectionBegan: {}, onConfirm: ..., onCancel: ...)`
    public init(
        display: CapturedDisplay,
        defaultAction: OverlayConfirmAction,
        pickMode: OverlayPickMode = .region,
        onSelectionBegan: @escaping () -> Void = {},
        onConfirm: @escaping (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void,
        onCancel: @escaping () -> Void,
        presetRegion: LogicalRectDTO? = nil
    ) {
        self.overlayView = OverlayView(
            frame: NSRect(origin: .zero, size: display.appKitFrame.size),
            display: display,
            defaultAction: defaultAction,
            onSelectionBegan: onSelectionBegan,
            onConfirm: onConfirm,
            onCancel: onCancel,
            pickMode: pickMode,
            presetRegion: presetRegion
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

    /// Clears any active selection and hides the floating toolbar on this display window.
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

/// Interactive canvas rendering the frozen display screenshot, dimmed mask, selection handles,
/// pixel dimension badge, magnifier loupe, color picker, and post-selection floating action bar.
@MainActor
private final class OverlayView: NSView {
    private let display: CapturedDisplay
    private let defaultAction: OverlayConfirmAction
    private let onSelectionBegan: () -> Void
    private let onConfirm: (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void
    private let onCancel: () -> Void
    private let presetRegion: LogicalRectDTO?

    private var selection: NSRect = .zero
    private var hasSelection: Bool = false
    private var dragMode: SelectionDragMode = .none
    private let pickMode: OverlayPickMode
    private var pickArmed = false
    private var pickLocked = false
    private var cursorPoint: NSPoint = .zero
    private var spacePressed: Bool = false
    private var lastPanPoint: NSPoint?
    private var copiedHexFeedback: String?
    private var trackingArea: NSTrackingArea?

    private var actionBar: OverlayActionBarView?
    private let handleSize: CGFloat = 8.0

    /// Creates an interactive `OverlayView` for a single monitor snapshot.
    ///
    /// - Parameters:
    ///   - frame: Local view bounds matching the monitor logical size.
    ///   - display: Captured display data.
    ///   - defaultAction: Default confirm action.
    ///   - onSelectionBegan: Callback clearing selections on sibling monitors.
    ///   - onConfirm: Completion callback carrying the committed logical rectangle.
    ///   - onCancel: Cancellation callback.
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect.
    /// - Returns: Initialized `OverlayView`.
    /// - Throws: Never.
    /// - Example: Created by `OverlayWindow`.
    init(
        frame: NSRect,
        display: CapturedDisplay,
        defaultAction: OverlayConfirmAction,
        onSelectionBegan: @escaping () -> Void,
        onConfirm: @escaping (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void,
        onCancel: @escaping () -> Void,
        pickMode: OverlayPickMode = .region,
        presetRegion: LogicalRectDTO? = nil
    ) {
        self.display = display
        self.defaultAction = defaultAction
        self.pickMode = pickMode
        self.onSelectionBegan = onSelectionBegan
        self.onConfirm = onConfirm
        self.onCancel = onCancel
        self.presetRegion = presetRegion
        super.init(frame: frame)
        setupActionBar()
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(frame:display:...)`.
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

    /// Starts selection drag immediately on the first click even on non-key secondary monitor windows.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse-down event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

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

    /// Clears any active selection on this monitor and hides the floating action toolbar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayView.clearSelection()`
    func clearSelection() {
        guard hasSelection || actionBar?.isHidden == false else { return }
        hasSelection = false
        selection = .zero
        dragMode = .none
        spacePressed = false
        lastPanPoint = nil
        actionBar?.isHidden = true
        needsDisplay = true
    }

    /// Refreshes localized captions on the floating toolbar and repositions it if currently visible.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayView.refreshLocalizedStrings()`
    func refreshLocalizedStrings() {
        actionBar?.refreshLocalizedStrings()
        updateActionBarPosition()
        needsDisplay = true
    }

    /// Instantiates the post-selection frosted floating action toolbar (`OverlayActionBarView`).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupActionBar() {
        let handlers = OverlayActionBarHandlers(
            onConfirm: { [weak self] action in
                self?.confirmSelection(action: action)
            },
            onCancel: { [weak self] in
                self?.onCancel()
            }
        )
        let bar = OverlayActionBarView(defaultAction: defaultAction, handlers: handlers)
        self.actionBar = bar
        addSubview(bar)
    }

    /// Returns whether an interactive selection drag (`.creating`, `.moving`, `.resizing`) or Spacebar pan is active.
    ///
    /// While `true`, the floating action toolbar stays hidden so it never obstructs dragging.
    ///
    /// - Parameters: None.
    /// - Returns: `true` during active pointer drag or Spacebar panning.
    /// - Throws: Never.
    /// - Example: `if isSelectionGestureActive { ... }`
    private var isSelectionGestureActive: Bool {
        if spacePressed {
            return true
        }
        if case .none = dragMode {
            return false
        }
        return true
    }

    /// Shows and positions the floating action toolbar strictly after selection finishes, or hides it during drags.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateActionBarPosition()`
    private func updateActionBarPosition() {
        guard let actionBar else { return }
        guard hasSelection,
              !isSelectionGestureActive,
              selection.width >= 4,
              selection.height >= 4
        else {
            actionBar.isHidden = true
            return
        }
        actionBar.frame = actionBar.computeFrame(forSelection: selection, inBounds: bounds)
        actionBar.isHidden = false
        window?.invalidateCursorRects(for: actionBar)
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

        // Dim exterior using pure black `#000000` even-odd mask around selection cutout
        let maskPath = CGMutablePath()
        maskPath.addRect(bounds)
        if hasSelection && selection.width > 0 && selection.height > 0 {
            maskPath.addRect(selection)
        }
        ctx.saveGState()
        ctx.setFillColor(DesignColors.surfaceBlack.withAlphaComponent(0.45).cgColor)
        ctx.addPath(maskPath)
        ctx.fillPath(using: .evenOdd)
        ctx.restoreGState()

        if hasSelection && selection.width > 0 && selection.height > 0 {
            // Sky Link Blue (`#2997ff` `primary-on-dark`) selection outline over dark photographic overlay
            DesignColors.primaryOnDark.setStroke()
            let border = NSBezierPath(rect: selection)
            border.lineWidth = 1.5
            border.stroke()

            // Eight circular (`rounded.full`) pure white handles with `#2997ff` stroke
            for handle in HandleKind.allCases {
                let rect = handleRect(for: handle)
                DesignColors.canvas.setFill()
                DesignColors.primaryOnDark.setStroke()
                let path = NSBezierPath(ovalIn: rect)
                path.fill()
                path.lineWidth = 1.5
                path.stroke()
            }

            drawDimensionBadge()
        }

        let hoveringActionBar = actionBar.map { bar in
            !bar.isHidden && bar.frame.insetBy(dx: -8, dy: -8).contains(cursorPoint)
        } ?? false
        if !hoveringActionBar {
            drawMagnifierLoupe(in: ctx)
        }
    }

    /// Draws the physical pixel size pill (`W × H px`) above the selection rectangle using `DESIGN.md`
    /// Parchment full-pill styling (`#f5f5f7`, `1px rgba(0,0,0,0.08)` hairline, `#1d1d1f` tabular digits, zero shadow).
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
        let attrStr = DesignTextStyle.captionStrong.attributed(
            text,
            color: DesignColors.ink,
            alignment: .center,
            tabularDigits: true
        )
        let size = attrStr.size()
        let pillW = ceil(size.width + 20)
        let pillH = ceil(size.height + 10)
        let px = max(8, min(bounds.width - pillW - 8, selection.minX))
        var py = selection.minY >= pillH + 10 ? selection.minY - pillH - 8 : selection.minY + 8
        var pill = NSRect(x: px, y: py, width: pillW, height: pillH)

        if let actionBar, !actionBar.isHidden && pill.intersects(actionBar.frame.insetBy(dx: -6, dy: -4)) {
            py = min(bounds.height - pillH - 8, max(8, selection.minY + 8))
            pill = NSRect(x: px, y: py, width: pillW, height: pillH)
        }

        let r = DesignRadius.pillRadius(forHeight: pill.height)
        let path = NSBezierPath(roundedRect: pill, xRadius: r, yRadius: r)
        DesignColors.canvasParchment.withAlphaComponent(0.92).setFill()
        path.fill()
        DesignColors.hairlineTranslucent.setStroke()
        path.lineWidth = 1.0
        path.stroke()
        attrStr.draw(at: NSPoint(x: px + (pillW - size.width) * 0.5, y: py + (pillH - size.height) * 0.5))
    }

    /// Computes the bounding card rectangle of the 9×9 magnifier loupe anchored near `point`.
    ///
    /// - Parameters:
    ///   - point: Cursor location in local view coordinates.
    /// - Returns: Clamped loupe card `NSRect`.
    /// - Throws: Never.
    /// - Example: `let rc = magnifierLoupeRect(for: cursorPoint)`
    private func magnifierLoupeRect(for point: NSPoint) -> NSRect {
        let loupeW: CGFloat = 132
        let totalH: CGFloat = 154
        var lx = point.x + 22
        var ly = point.y + 22
        if lx + loupeW > bounds.width - 8 { lx = point.x - loupeW - 22 }
        if ly + totalH > bounds.height - 8 { ly = point.y - totalH - 22 }
        return NSRect(x: max(8, lx), y: max(8, ly), width: loupeW, height: totalH)
    }

    /// Draws a 9×9 zoomed magnifier loupe and RGB/HEX color readout near the cursor using `DESIGN.md`
    /// Pure White card (`#ffffff`, `1px #e0e0e0` hairline, `rounded.md` `11px`, zero shadow).
    ///
    /// - Parameters:
    ///   - ctx: Active CoreGraphics drawing context.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `draw(_:)`.
    private func drawMagnifierLoupe(in ctx: CGContext) {
        let cardRect = magnifierLoupeRect(for: cursorPoint)
        let loupeW = cardRect.width
        let gridH: CGFloat = 108
        let lx = cardRect.minX
        let ly = cardRect.minY

        let scale = display.geometry.scale_factor
        let pxX = max(0, min(Int(display.image.width) - 1, Int((Double(cursorPoint.x) * scale).rounded())))
        let pxY = max(0, min(Int(display.image.height) - 1, Int((Double(cursorPoint.y) * scale).rounded())))

        let cardPath = NSBezierPath(roundedRect: cardRect, xRadius: DesignRadius.md, yRadius: DesignRadius.md)
        DesignColors.canvas.setFill()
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
                    red: CGFloat(c.r) / 255.0,
                    green: CGFloat(c.g) / 255.0,
                    blue: CGFloat(c.b) / 255.0,
                    alpha: 1.0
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

        // 1px `#e0e0e0` hairline separator between zoomed grid and color footer
        DesignColors.hairline.setFill()
        NSRect(x: lx, y: ly + gridH, width: loupeW, height: 1).fill()

        // Center pixel crosshair highlight in Sky Link Blue (`#2997ff`) with white inner contrast ring
        let centerRect = NSRect(
            x: lx + CGFloat(half) * cellSize,
            y: ly + CGFloat(half) * cellH,
            width: cellSize,
            height: cellH
        )
        DesignColors.canvas.setStroke()
        let innerCross = NSBezierPath(rect: centerRect.insetBy(dx: 1.0, dy: 1.0))
        innerCross.lineWidth = 1.0
        innerCross.stroke()

        DesignColors.primaryOnDark.setStroke()
        let cross = NSBezierPath(rect: centerRect)
        cross.lineWidth = 1.5
        cross.stroke()

        // 1px `#e0e0e0` card hairline border
        DesignColors.hairline.setStroke()
        cardPath.lineWidth = 1.0
        cardPath.stroke()

        // Live color swatch (`rounded.xs` `5px`) + readout
        let centerColor = pixelAt(x: pxX, y: pxY)
        let swatchRect = NSRect(x: lx + 8, y: ly + gridH + 8, width: 11, height: 11)
        NSColor(
            srgbRed: CGFloat(centerColor.r) / 255.0,
            green: CGFloat(centerColor.g) / 255.0,
            blue: CGFloat(centerColor.b) / 255.0,
            alpha: 1.0
        ).setFill()
        let swatchPath = NSBezierPath(roundedRect: swatchRect, xRadius: DesignRadius.xs, yRadius: DesignRadius.xs)
        swatchPath.fill()
        DesignColors.hairline.setStroke()
        swatchPath.lineWidth = 1.0
        swatchPath.stroke()

        let hex = String(format: "#%02X%02X%02X", centerColor.r, centerColor.g, centerColor.b)
        let copyBadge = AppStateManager.shared.shortcutDisplay("overlay_copy_color")
        let topLine = copiedHexFeedback ?? "\(hex) [\(copyBadge)]"
        let rgb = "RGB(\(centerColor.r),\(centerColor.g),\(centerColor.b))"
        let hexAttrs: [NSAttributedString.Key: Any] = [
            .font: DesignTextStyle.microLegal.font(monospaced: true),
            .foregroundColor: DesignColors.ink,
        ]
        let rgbAttrs: [NSAttributedString.Key: Any] = [
            .font: DesignTextStyle.microLegal.font(monospaced: true),
            .foregroundColor: DesignColors.inkMuted48,
        ]
        (topLine as NSString).draw(at: NSPoint(x: lx + 24, y: ly + gridH + 6), withAttributes: hexAttrs)
        (rgb as NSString).draw(at: NSPoint(x: lx + 8, y: ly + gridH + 25), withAttributes: rgbAttrs)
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
    /// Highlights the window or control currently under the pointer.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlayView.seedPick()`
    func seedPick() {
        guard pickMode != .region else { return }
        WindowPicker.primeSnapshot()
        pickLocked = false
        applyPick(at: NSEvent.mouseLocation)
    }

    /// Replaces the selection with the picked window or control, clipped to this display.
    ///
    /// - Parameters:
    ///   - screenPoint: Pointer in AppKit screen coordinates.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyPick(at: NSEvent.mouseLocation)`
    private func applyPick(at screenPoint: NSPoint) {
        guard let rect = WindowPicker.localRect(at: screenPoint, in: self, mode: pickMode) else {
            hasSelection = false
            selection = .zero
            updateActionBarPosition()
            needsDisplay = true
            return
        }
        if !hasSelection || selection != rect {
            onSelectionBegan()
        }
        selection = rect
        hasSelection = true
        updateActionBarPosition()
        needsDisplay = true
    }

    /// Updates hover highlight in window/control pick mode, pans the selection when Space is held,
    /// and refreshes the cursor magnifier loupe.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-moved event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.

    /// Shows a crosshair cursor across the frozen overlay so precise selection is obvious.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func resetCursorRects() {
        addCursorRect(bounds, cursor: .crosshair)
    }

    /// Right-click clears the current selection and returns to pick mode, or cancels when idle.
    ///
    /// - Parameters:
    ///   - event: AppKit right-mouse event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func rightMouseDown(with event: NSEvent) {
        if hasSelection {
            pickLocked = false
            hasSelection = false
            selection = .zero
            dragMode = .none
            if pickMode != .region {
                seedPick()
            }
            updateActionBarPosition()
            needsDisplay = true
            return
        }
        onCancel()
    }
    override func mouseMoved(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        if pickMode != .region && !spacePressed {
            copiedHexFeedback = nil
            cursorPoint = pt
            lastPanPoint = pt
            if pickLocked {
                return
            }
            if let window {
                let screen = window.convertToScreen(NSRect(origin: event.locationInWindow, size: .zero)).origin
                applyPick(at: screen)
            }
            return
        }
        let oldLoupe = magnifierLoupeRect(for: cursorPoint).insetBy(dx: -4, dy: -4)
        if copiedHexFeedback != nil && (abs(pt.x - cursorPoint.x) >= 1.0 || abs(pt.y - cursorPoint.y) >= 1.0) {
            copiedHexFeedback = nil
        }
        let panned = spacePressed && hasSelection && lastPanPoint != nil
        if spacePressed, hasSelection, let prev = lastPanPoint {
            let dx = pt.x - prev.x
            let dy = pt.y - prev.y
            selection.origin.x = max(0, min(bounds.width - selection.width, selection.origin.x + dx))
            selection.origin.y = max(0, min(bounds.height - selection.height, selection.origin.y + dy))
            updateActionBarPosition()
        }
        lastPanPoint = pt
        cursorPoint = pt
        if panned {
            needsDisplay = true
        } else {
            let newLoupe = magnifierLoupeRect(for: pt).insetBy(dx: -4, dy: -4)
            setNeedsDisplay(oldLoupe.union(newLoupe))
        }
    }

    /// Starts creating, resizing, or moving a selection rectangle while hiding the action bar until drag ends;
    /// double-clicking inside an active selection confirms immediately.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        window?.makeKeyAndOrderFront(nil)
        window?.makeFirstResponder(self)
        onSelectionBegan()

        let pt = convert(event.locationInWindow, from: nil)
        cursorPoint = pt
        copiedHexFeedback = nil

        if let actionBar, !actionBar.isHidden && actionBar.frame.contains(pt) {
            return
        }

        if pickMode != .region {
            if pickLocked && hasSelection {
                if event.clickCount == 2 {
                    confirmSelection(action: defaultAction)
                }
                return
            }
            pickArmed = true
            return
        }

        if hasSelection && event.clickCount == 2 && selection.contains(pt) {
            confirmSelection(action: defaultAction)
            return
        }

        if hasSelection, let handle = hitTestHandle(at: pt) {
            dragMode = .resizing(handle: handle, startMouse: pt, initialRect: selection)
            updateActionBarPosition()
            needsDisplay = true
            return
        }
        if hasSelection && selection.contains(pt) {
            dragMode = .moving(startMouse: pt, initialRect: selection)
            updateActionBarPosition()
            needsDisplay = true
            return
        }

        hasSelection = true
        selection = NSRect(origin: pt, size: .zero)
        dragMode = .creating(origin: pt)
        updateActionBarPosition()
        needsDisplay = true
    }

    /// Updates selection bounds smoothly during pointer drag while keeping the floating action bar hidden.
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
            var width = abs(clampedX - origin.x)
            var height = abs(clampedY - origin.y)
            if event.modifierFlags.contains(.shift) {
                let side = max(width, height)
                width = side
                height = side
            }
            selection = NSRect(
                x: clampedX >= origin.x ? origin.x : origin.x - width,
                y: clampedY >= origin.y ? origin.y : origin.y - height,
                width: width,
                height: height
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

    /// Finalizes the active drag operation and reveals the floating action toolbar beneath the completed selection.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if pickArmed {
            pickArmed = false
            dragMode = .none
            if hasSelection && selection.width >= 1 && selection.height >= 1 {
                pickLocked = true
                updateActionBarPosition()
                needsDisplay = true
            }
            return
        }
        let wasCreating: Bool
        if case .creating = dragMode {
            wasCreating = true
        } else {
            wasCreating = false
        }
        dragMode = .none

        if wasCreating && (selection.width < 2 || selection.height < 2) {
            hasSelection = false
            selection = .zero
        }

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
        if event.modifierFlags.contains(.command),
           let key = event.charactersIgnoringModifiers?.lowercased(),
           hasSelection
        {
            switch key {
            case "c":
                confirmSelection(action: .copy)
                return
            case "s":
                confirmSelection(action: .save)
                return
            case "p":
                confirmSelection(action: .pin)
                return
            default:
                break
            }
        }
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
            if !spacePressed {
                spacePressed = true
                lastPanPoint = cursorPoint
                updateActionBarPosition()
                needsDisplay = true
            }
        case 123: // Left arrow
            if event.modifierFlags.contains(.option) {
                resizeSelectionEdges(dx: -logicalStep, dy: 0)
            } else {
                nudgeSelection(dx: -logicalStep, dy: 0)
            }
        case 124: // Right arrow
            if event.modifierFlags.contains(.option) {
                resizeSelectionEdges(dx: logicalStep, dy: 0)
            } else {
                nudgeSelection(dx: logicalStep, dy: 0)
            }
        case 125: // Down arrow
            if event.modifierFlags.contains(.option) {
                resizeSelectionEdges(dx: 0, dy: logicalStep)
            } else {
                nudgeSelection(dx: 0, dy: logicalStep)
            }
        case 126: // Up arrow
            if event.modifierFlags.contains(.option) {
                resizeSelectionEdges(dx: 0, dy: -logicalStep)
            } else {
                nudgeSelection(dx: 0, dy: -logicalStep)
            }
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

    /// Releases Spacebar pan mode and restores the floating action bar when the space key is lifted.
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
            updateActionBarPosition()
            needsDisplay = true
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

    /// Expands or shrinks the selection by dragging one edge with `Option`+arrow keys.
    ///
    /// - Parameters:
    ///   - dx: Horizontal edge delta in logical points.
    ///   - dy: Vertical edge delta in logical points.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `resizeSelectionEdges(dx: 1, dy: 0)`
    private func resizeSelectionEdges(dx: CGFloat, dy: CGFloat) {
        guard hasSelection else { return }
        if dx > 0 {
            selection.size.width = min(bounds.width - selection.minX, selection.width + dx)
        } else if dx < 0 {
            selection.origin.x = max(0, selection.origin.x + dx)
            selection.size.width = max(1, selection.width - dx)
        }
        if dy > 0 {
            selection.size.height = min(bounds.height - selection.minY, selection.height + dy)
        } else if dy < 0 {
            selection.origin.y = max(0, selection.origin.y + dy)
            selection.size.height = max(1, selection.height - dy)
        }
        updateActionBarPosition()
        needsDisplay = true
    }

    /// Preselects `presetRegion` (virtual-desktop logical points) as the active selection on this display.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called during `OverlayView` initialization when repeat-region capture supplies a preset.
    func applyPresetRegion() {
        guard let preset = presetRegion else { return }
        let localX = preset.x - display.geometry.origin_x
        let localY = preset.y - display.geometry.origin_y
        guard localX >= 0, localY >= 0 else { return }
        let localW = preset.width
        let localH = preset.height
        guard
            localX + localW <= Double(bounds.width),
            localY + localH <= Double(bounds.height),
            localW >= 1, localH >= 1
        else { return }
        selection = NSRect(
            x: localX,
            y: localY,
            width: localW,
            height: localH
        )
        hasSelection = true
        needsDisplay = true
        updateActionBarPosition()
    }

    /// Crops the selected region through `riftshot-core` DPI math and delivers the result to `onConfirm`.
    ///
    /// - Parameters:
    ///   - action: Chosen output action (`.edit`, `.copy`, `.addToStitch`, `.save`, or `.pin`).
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
            onConfirm(cropped, action, globalLogical)
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }
}
