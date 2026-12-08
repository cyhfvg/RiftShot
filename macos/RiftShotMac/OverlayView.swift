import AppKit
import CoreGraphics
import Foundation

/// Interactive canvas rendering the frozen desktop screenshot, dimmed mask, selection handles,
/// pixel dimension badge, magnifier loupe, color picker, and post-selection floating action bar.
@MainActor
final class OverlayView: NSView {
    let displays: [CapturedDisplay]
    let displayOffsets: [CGDirectDisplayID: NSPoint]
    let defaultAction: OverlayConfirmAction
    let onSelectionBegan: () -> Void
    let onConfirm: (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void
    let onCancel: () -> Void
    let presetRegion: LogicalRectDTO?

    var selection: NSRect = .zero
    var hasSelection: Bool = false
    var dragMode: SelectionDragMode = .none
    var pickMode: OverlayPickMode
    var pickArmed = false
    var pickLocked = false
    var cursorPoint: NSPoint = .zero
    var spacePressed: Bool = false
    var lastPanPoint: NSPoint?
    var copiedHexFeedback: String?
    var trackingArea: NSTrackingArea?

    var actionBar: OverlayActionBarView?
    let handleSize: CGFloat = 8.0

    /// Creates an interactive `OverlayView` for the union of every captured display.
    ///
    /// - Parameters:
    ///   - displays: Captured display data in any order.
    ///   - displayOffsets: Offsets from the view origin to each display's AppKit frame.
    ///   - defaultAction: Default confirm action.
    ///   - onSelectionBegan: Callback clearing sibling selections before a new drag starts.
    ///   - onConfirm: Completion callback carrying the committed logical rectangle.
    ///   - onCancel: Cancellation callback.
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect.
    /// - Returns: Initialized `OverlayView`.
    /// - Throws: Never.
    /// - Example: Created by `OverlayWindow`.
    init(
        displays: [CapturedDisplay],
        displayOffsets: [CGDirectDisplayID: NSPoint],
        defaultAction: OverlayConfirmAction,
        onSelectionBegan: @escaping () -> Void,
        onConfirm: @escaping (CoreImageData, OverlayConfirmAction, LogicalRectDTO?) -> Void,
        onCancel: @escaping () -> Void,
        pickMode: OverlayPickMode = .region,
        presetRegion: LogicalRectDTO? = nil
    ) {
        self.displays = displays
        self.displayOffsets = displayOffsets
        self.defaultAction = defaultAction
        self.onSelectionBegan = onSelectionBegan
        self.onConfirm = onConfirm
        self.onCancel = onCancel
        self.presetRegion = presetRegion
        self.pickMode = pickMode
        super.init(frame: .zero)
        setupActionBar()
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(displays:displayOffsets:...)`.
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

    /// Starts selection drag immediately on the first click even before the window becomes key.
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

    /// Clears any active selection and hides the floating action toolbar.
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
    func setupActionBar() {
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
    var isSelectionGestureActive: Bool {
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
    func updateActionBarPosition() {
        guard let actionBar else { return }
        guard hasSelection,
              !isSelectionGestureActive,
              selection.width >= 4,
              selection.height >= 4
        else {
            actionBar.isHidden = true
            return
        }
        let displayBounds = activeDisplayBounds(for: selection)
        actionBar.frame = actionBar.computeFrame(forSelection: selection, inBounds: displayBounds)
        actionBar.isHidden = false
        window?.invalidateCursorRects(for: actionBar)
    }

    /// Resolves the view-space rectangle of the physical display owning `selection` so the floating
    /// toolbar never lands in the empty dead zone of an L-shaped multi-display layout.
    ///
    /// - Parameters:
    ///   - selection: Current selection rectangle in `OverlayView` flipped coordinates.
    /// - Returns: Owning physical display rectangle, falling back to `bounds`.
    /// - Throws: Never.
    /// - Example: `let db = activeDisplayBounds(for: selection)`
    private func activeDisplayBounds(for selection: NSRect) -> NSRect {
        let anchor = NSPoint(x: selection.maxX - 1, y: selection.maxY - 1)
        var bestRect: NSRect?
        var bestArea: CGFloat = 0
        for display in displays {
            guard let offset = displayOffsets[display.displayID] else { continue }
            let dRect = NSRect(
                x: offset.x,
                y: bounds.height - offset.y - display.appKitFrame.height,
                width: display.appKitFrame.width,
                height: display.appKitFrame.height
            )
            if dRect.contains(anchor) {
                return dRect
            }
            let inter = dRect.intersection(selection)
            if !inter.isNull {
                let area = inter.width * inter.height
                if area > bestArea {
                    bestArea = area
                    bestRect = dRect
                }
            }
        }
        return bestRect ?? bounds
    }

    /// Draws the full-desktop capture, darkened overlay outside selection, border, 8 handles,
    /// physical pixel size badge, and cursor magnifier loupe + color readout.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw region provided by AppKit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit display cycle.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }

        // Draw each captured display right-side-up inside the flipped view
        for display in displays {
            guard let offset = displayOffsets[display.displayID] else { continue }
            ctx.saveGState()
            ctx.translateBy(x: offset.x, y: bounds.height - offset.y)
            ctx.scaleBy(x: 1, y: -1)
            ctx.draw(display.cgImage, in: NSRect(origin: .zero, size: display.appKitFrame.size))
            ctx.restoreGState()
        }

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

    /// Draws the physical pixel size pill (`W ￗ H px`) above the selection rectangle using `DESIGN.md`
    /// Parchment full-pill styling (`#f5f5f7`, `1px rgba(0,0,0,0.08)` hairline, `#1d1d1f` tabular digits, zero shadow).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `draw(_:)`.
    func drawDimensionBadge() {
        let scale = displayScaleUnder(cursorPoint)
        let pw = Int((Double(selection.width) * scale).rounded())
        let ph = Int((Double(selection.height) * scale).rounded())
        let text = "\(pw) ￗ \(ph) px"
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

    /// Computes the bounding card rectangle of the 9ￗ9 magnifier loupe anchored near `point`.
    ///
    /// - Parameters:
    ///   - point: Cursor location in local view coordinates.
    /// - Returns: Clamped loupe card `NSRect`.
    /// - Throws: Never.
    /// - Example: `let rc = magnifierLoupeRect(for: cursorPoint)`
    func magnifierLoupeRect(for point: NSPoint) -> NSRect {
        let loupeW: CGFloat = 132
        let totalH: CGFloat = 154
        var lx = point.x + 22
        var ly = point.y + 22
        if lx + loupeW > bounds.width - 8 { lx = point.x - loupeW - 22 }
        if ly + totalH > bounds.height - 8 { ly = point.y - totalH - 22 }
        return NSRect(x: max(8, lx), y: max(8, ly), width: loupeW, height: totalH)
    }

    /// Draws a 9ￗ9 zoomed magnifier loupe and RGB/HEX color readout near the cursor using `DESIGN.md`
    /// Pure White card (`#ffffff`, `1px #e0e0e0` hairline, `rounded.md` `11px`, zero shadow).
    ///
    /// - Parameters:
    ///   - ctx: Active CoreGraphics drawing context.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `draw(_:)`.
    func drawMagnifierLoupe(in ctx: CGContext) {
        let cardRect = magnifierLoupeRect(for: cursorPoint)
        let loupeW = cardRect.width
        let gridH: CGFloat = 108
        let lx = cardRect.minX
        let ly = cardRect.minY

        let sampled = displayAndPixel(at: cursorPoint)
        let monitor = sampled?.0
        let pxX = sampled?.1 ?? 0
        let pxY = sampled?.2 ?? 0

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
                let sx = max(0, min(Int(monitor?.image.width ?? 0) - 1, pxX + dx))
                let sy = max(0, min(Int(monitor?.image.height ?? 0) - 1, pxY + dy))
                let c = monitor.flatMap { pixelAt(image: $0.image, x: sx, y: sy) } ?? RgbaColorDTO(r: 0, g: 0, b: 0, a: 255)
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
        let centerColor = monitor.flatMap { pixelAt(image: $0.image, x: pxX, y: pxY) } ?? RgbaColorDTO(r: 0, g: 0, b: 0, a: 255)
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
        let truncStyle = NSMutableParagraphStyle()
        truncStyle.lineBreakMode = .byTruncatingTail
        let hexAttrs: [NSAttributedString.Key: Any] = [
            .font: DesignTextStyle.microLegal.font(monospaced: true),
            .foregroundColor: DesignColors.ink,
            .paragraphStyle: truncStyle,
        ]
        let rgbAttrs: [NSAttributedString.Key: Any] = [
            .font: DesignTextStyle.microLegal.font(monospaced: true),
            .foregroundColor: DesignColors.inkMuted48,
            .paragraphStyle: truncStyle,
        ]
        (topLine as NSString).draw(
            in: NSRect(x: lx + 24, y: ly + gridH + 6, width: max(16, loupeW - 30), height: 16),
            withAttributes: hexAttrs
        )
        (rgb as NSString).draw(
            in: NSRect(x: lx + 8, y: ly + gridH + 25, width: max(16, loupeW - 16), height: 16),
            withAttributes: rgbAttrs
        )
    }

    /// Reads an RGBA pixel from `image` clamped to valid bounds.
    ///
    /// - Parameters:
    ///   - image: Captured display RGBA8 buffer.
    ///   - x: Physical pixel X coordinate.
    ///   - y: Physical pixel Y coordinate.
    /// - Returns: `RgbaColorDTO` at `(x, y)`.
    /// - Throws: Never.
    /// - Example: `let c = pixelAt(image: img, x: 10, y: 20)`
    func pixelAt(image: CoreImageData, x: Int, y: Int) -> RgbaColorDTO? {
        let w = Int(image.width)
        let h = Int(image.height)
        guard w > 0, h > 0 else { return nil }
        let cx = max(0, min(w - 1, x))
        let cy = max(0, min(h - 1, y))
        let off = (cy * w + cx) * 4
        guard off + 3 < image.rgba.count else {
            return RgbaColorDTO(r: 0, g: 0, b: 0, a: 255)
        }
        return RgbaColorDTO(
            r: image.rgba[off],
            g: image.rgba[off + 1],
            b: image.rgba[off + 2],
            a: image.rgba[off + 3]
        )
    }

    /// Computes the flipped view-space rectangle occupied by `display` inside the union overlay.
    ///
    /// - Parameters:
    ///   - display: Captured display entry.
    /// - Returns: Flipped `NSRect` matching the drawn `CGImage` bounds, or `nil` if unregistered.
    /// - Throws: Never.
    /// - Example: `if let frame = flippedDisplayFrame(for: display) { ... }`
    func flippedDisplayFrame(for display: CapturedDisplay) -> NSRect? {
        guard let offset = displayOffsets[display.displayID] else { return nil }
        return NSRect(
            x: offset.x,
            y: bounds.height - offset.y - display.appKitFrame.height,
            width: display.appKitFrame.width,
            height: display.appKitFrame.height
        )
    }

    /// Returns the display whose flipped union-local rectangle contains `point`, falling back to the first display.
    ///
    /// - Parameters:
    ///   - point: Cursor location in flipped union-local view coordinates.
    /// - Returns: Matching `CapturedDisplay`, or the first display when outside all display rects.
    /// - Throws: Never.
    /// - Example: `let display = displayUnder(cursorPoint)`
    func displayUnder(_ point: NSPoint) -> CapturedDisplay? {
        for display in displays {
            if let local = flippedDisplayFrame(for: display), local.contains(point) {
                return display
            }
        }
        return displays.first
    }

    /// Maps a flipped union-local view point to its owning display and clamped physical pixel coordinates.
    ///
    /// - Parameters:
    ///   - point: Cursor location in flipped union-local view coordinates.
    /// - Returns: Tuple `(display, pxX, pxY)` inside `display.image`, or `nil` when no display exists.
    /// - Throws: Never.
    /// - Example: `if let (monitor, pxX, pxY) = displayAndPixel(at: cursorPoint) { ... }`
    func displayAndPixel(at point: NSPoint) -> (CapturedDisplay, Int, Int)? {
        guard let monitor = displayUnder(point) else { return nil }
        let frame = flippedDisplayFrame(for: monitor) ?? NSRect(origin: .zero, size: monitor.appKitFrame.size)
        let scale = monitor.geometry.scale_factor
        let localX = point.x - frame.minX
        let localY = point.y - frame.minY
        let maxW = max(0, Int(monitor.image.width) - 1)
        let maxH = max(0, Int(monitor.image.height) - 1)
        let pxX = max(0, min(maxW, Int((Double(localX) * scale).rounded(.down))))
        let pxY = max(0, min(maxH, Int((Double(localY) * scale).rounded(.down))))
        return (monitor, pxX, pxY)
    }

    /// Returns the scale factor of the display under `point`, falling back to the first captured display.
    ///
    /// - Parameters:
    ///   - point: Cursor location in union-local view coordinates.
    /// - Returns: Backing scale factor used for loupe sampling and badge math.
    /// - Throws: Never.
    /// - Example: `let scale = displayScaleUnder(cursorPoint)`
    func displayScaleUnder(_ point: NSPoint) -> CGFloat {
        displayUnder(point)?.geometry.scale_factor ?? displays.first?.geometry.scale_factor ?? 2.0
    }

    /// Computes the drawing rectangle for one of the eight selection resize handles.
    ///
    /// - Parameters:
    ///   - handle: Handle corner or edge midpoint.
    /// - Returns: Local `NSRect` centered on the handle anchor.
    /// - Throws: Never.
    /// - Example: `let r = handleRect(for: .bottomRight)`
    func handleRect(for handle: HandleKind) -> NSRect {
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
    func hitTestHandle(at point: NSPoint) -> HandleKind? {
        for handle in HandleKind.allCases {
            if handleRect(for: handle).insetBy(dx: -4, dy: -4).contains(point) {
                return handle
            }
        }
        return nil
    }
}
