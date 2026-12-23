import AppKit
import CoreGraphics
import Foundation

/// Remaining room from `start` toward the origin or the far edge.
///
/// - Parameters:
///   - start: Drag start on this axis, in image pixels.
///   - limit: Far edge of the screenshot on this axis (`width` or `height`).
///   - sign: Negative to grow toward the origin, otherwise toward the far edge.
/// - Returns: Non-negative distance that stays inside `0...limit`.
/// - Throws: Never.
/// - Example: `axisRoom(start: 99.5, limit: 100, sign: 1)` -> `0.5`
private func axisRoom(start: CGFloat, limit: CGFloat, sign: CGFloat) -> CGFloat {
    if sign > 0 {
        return max(0, limit - start)
    }
    return max(0, start)
}

/// Picks the Shift-square expansion sign for one axis.
///
/// A drag keeps its own direction. A zero delta, or a start whose remaining room is below
/// the 2px crop minimum, grows toward the side with more room so a press inside the last
/// pixel still produces an inward square.
///
/// - Parameters:
///   - delta: Pointer delta on this axis, in image pixels.
///   - start: Drag start on this axis, in image pixels.
///   - limit: Far edge of the screenshot on this axis.
///   - requested: Unconstrained square side length in image pixels.
/// - Returns: `-1` to expand toward the origin, otherwise `1`.
/// - Throws: Never.
/// - Example: `expandSign(delta: 0, start: 99.5, limit: 100, requested: 20)` -> `-1`
private func expandSign(delta: CGFloat, start: CGFloat, limit: CGFloat, requested: CGFloat) -> CGFloat {
    let roomPos = axisRoom(start: start, limit: limit, sign: 1)
    let roomNeg = axisRoom(start: start, limit: limit, sign: -1)
    var sign: CGFloat
    if delta < 0 {
        sign = -1
    } else if delta > 0 {
        sign = 1
    } else if roomPos < roomNeg {
        sign = -1
    } else {
        sign = 1
    }
    let room = axisRoom(start: start, limit: limit, sign: sign)
    let other = axisRoom(start: start, limit: limit, sign: -sign)
    if room < min(requested, 2) && other > room {
        sign = -sign
    }
    return sign
}

/// Returns a unit direction for a Shift-snapped angle.
///
/// Axis-aligned snaps use exact `0`/`±1` components so `sin`/`cos` noise cannot push a
/// horizontal or vertical line off the screenshot edge.
///
/// - Parameters:
///   - snapped: Angle in radians after snapping to a multiple of 45 degrees.
/// - Returns: Unit direction `(dx, dy)`.
/// - Throws: Never.
/// - Example: `snappedUnitDirection(.pi)` -> `(-1, 0)`
private func snappedUnitDirection(_ snapped: CGFloat) -> (CGFloat, CGFloat) {
    let octant = Int((snapped / (.pi / 4)).rounded())
    let diag = CGFloat(1) / sqrt(2)
    switch ((octant % 8) + 8) % 8 {
    case 0: return (1, 0)
    case 1: return (diag, diag)
    case 2: return (0, 1)
    case 3: return (-diag, diag)
    case 4: return (-1, 0)
    case 5: return (-diag, -diag)
    case 6: return (0, -1)
    default: return (diag, -diag)
    }
}

/// Returns how far a ray can travel from `start` before leaving the screenshot.
///
/// - Parameters:
///   - start: Ray origin in image pixels.
///   - dirX: Unit direction on X.
///   - dirY: Unit direction on Y.
///   - width: Screenshot width in pixels.
///   - height: Screenshot height in pixels.
/// - Returns: Non-negative travel distance that stays inside the image.
/// - Throws: Never.
/// - Example: `maxRayLength(start: CGPoint(x: 100, y: 40), dirX: 1, dirY: 0, width: 100, height: 80)` -> `0`
private func maxRayLength(start: CGPoint, dirX: CGFloat, dirY: CGFloat, width: CGFloat, height: CGFloat) -> CGFloat {
    let axisEps: CGFloat = 1e-6
    var travel = CGFloat.infinity
    if dirX > axisEps {
        travel = min(travel, (width - start.x) / dirX)
    } else if dirX < -axisEps {
        travel = min(travel, (0 - start.x) / dirX)
    }
    if dirY > axisEps {
        travel = min(travel, (height - start.y) / dirY)
    } else if dirY < -axisEps {
        travel = min(travel, (0 - start.y) / dirY)
    }
    return max(0, travel)
}

/// Applies `Shift` aspect or angle constraints and keeps the result on the screenshot.
///
/// Squares and circles grow inward when the drag starts on the far edge or inside the last
/// pixel. Lines and arrows keep the snapped angle and shorten if the unconstrained end would
/// leave the image.
///
/// - Parameters:
///   - tool: Active annotation drawing tool.
///   - start: Drag start coordinate in image pixels.
///   - end: Raw drag end coordinate in image pixels.
///   - shift: `true` while Shift is held.
///   - size: Screenshot size in pixels.
/// - Returns: Constrained drag end, clamped to the screenshot.
/// - Throws: Never.
/// - Example: `constrainEditorDrawPoint(tool: .crop, start: pt, end: pt, shift: true, size: size)`
func constrainEditorDrawPoint(
    tool: EditorTool,
    start: CGPoint,
    end: CGPoint,
    shift: Bool,
    size: NSSize
) -> CGPoint {
    let width = size.width
    let height = size.height
    let clamped = CGPoint(
        x: max(0, min(width, end.x)),
        y: max(0, min(height, end.y))
    )
    if !shift {
        return clamped
    }
    let origin = CGPoint(
        x: max(0, min(width, start.x)),
        y: max(0, min(height, start.y))
    )
    let dx = clamped.x - origin.x
    let dy = clamped.y - origin.y
    switch tool {
    case .line, .arrow:
        let step = CGFloat.pi / 4
        let snapped = (atan2(dy, dx) / step).rounded() * step
        let (dirX, dirY) = snappedUnitDirection(snapped)
        let len = min(hypot(dx, dy), maxRayLength(start: origin, dirX: dirX, dirY: dirY, width: width, height: height))
        return CGPoint(
            x: max(0, min(width, origin.x + dirX * len)),
            y: max(0, min(height, origin.y + dirY * len))
        )
    case .rect, .roundedRect, .ellipse, .mosaicRect, .blurRect, .spotlight, .mask, .crop:
        let requested = max(abs(dx), abs(dy))
        let signX = expandSign(delta: dx, start: origin.x, limit: width, requested: requested)
        let signY = expandSign(delta: dy, start: origin.y, limit: height, requested: requested)
        let maxX = axisRoom(start: origin.x, limit: width, sign: signX)
        let maxY = axisRoom(start: origin.y, limit: height, sign: signY)
        let side = min(requested, min(maxX, maxY))
        return CGPoint(x: origin.x + signX * side, y: origin.y + signY * side)
    default:
        return clamped
    }
}

extension EditorCanvasView {
    /// Begins an annotation stroke or selects an existing annotation under the cursor.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        window?.makeFirstResponder(self)
        if beginHandPan(with: event) {
            return
        }
        let rawPt = imagePoint(from: event, clampToImage: false)
        if event.clickCount == 2 {
            strokePoints.removeAll()
            resizingHandle = nil
            if onDoubleClickAt?(rawPt) == true {
                return
            }
            if activeTool == .select {
                onDoubleClick?()
                return
            }
        }
        if let handle = handleHit(at: rawPt) {
            resizingHandle = handle
            lastResizeDragPt = rawPt
            resizeMoved = false
            onBeginSelectionDrag?()
            return
        }
        if activeTool == .select {
            draggingSelection = onSelectHitTest?(rawPt) ?? false
            lastSelectDragPt = rawPt
            fileDragArmed = false
            if draggingSelection {
                onBeginSelectionDrag?()
            } else if event.modifierFlags.contains(.option) {
                fileDragArmed = true
                fileDragOrigin = rawPt
            } else {
                marqueeStart = rawPt
                marqueeRect = nil
            }
            return
        }
        if (activeTool == .text || activeTool == .callout), onSelectExistingText?(rawPt) == true {
            return
        }
        guard rawPt.x >= -12, rawPt.x <= contentSize.width + 12,
              rawPt.y >= -12, rawPt.y <= contentSize.height + 12
        else { return }
        let pt = imagePoint(from: event, clampToImage: true)
        if activeTool == .eraser {
            updateHoverEraserPoint(pt)
        }
        strokePoints = [pt]
        needsDisplay = true
    }

    /// Tracks pointer hover movement across the canvas so the Eraser tool displays its feathered circle.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-moved event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit via `NSTrackingArea`.
    override func mouseMoved(with event: NSEvent) {
        let rawPt = imagePoint(from: event, clampToImage: false)
        if activeTool == .eraser {
            updateHoverEraserPoint(rawPt)
        } else if hoverImagePoint != nil {
            updateHoverEraserPoint(nil)
        }
        updateSelectionHover(at: rawPt)
        updateCanvasCursor(at: rawPt)
        super.mouseMoved(with: event)
    }

    /// Clears the hovered Eraser brush circle when the cursor exits the canvas view.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-exited event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit via `NSTrackingArea`.
    override func mouseExited(with event: NSEvent) {
        if hoverImagePoint != nil {
            updateHoverEraserPoint(nil)
        }
        if hoverHandle != nil || hoverOutline || hoverPreviewOutline != nil {
            hoverHandle = nil
            hoverOutline = false
            hoverPreviewOutline = nil
            needsDisplay = true
        }
        super.mouseExited(with: event)
    }

    /// Maintains a visible-rect tracking area so hover movement updates the Eraser brush circle cleanly.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit when bounds or visible rect change.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = hoverTrackingArea {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseMoved, .mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        hoverTrackingArea = area
    }

    /// Extends the active rubber-band preview or drags a selected annotation.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        if handPanning {
            dragHandPan(with: event)
            return
        }
        if let handle = resizingHandle {
            let pt = imagePoint(from: event, clampToImage: false)
            let dx = pt.x - lastResizeDragPt.x
            let dy = pt.y - lastResizeDragPt.y
            lastResizeDragPt = pt
            if dx != 0 || dy != 0 {
                resizeMoved = true
            }
            onResizeSelected?(handle, dx, dy)
            return
        }
        if activeTool == .select {
            let pt = imagePoint(from: event, clampToImage: false)
            if draggingSelection {
                let dx = pt.x - lastSelectDragPt.x
                let dy = pt.y - lastSelectDragPt.y
                lastSelectDragPt = pt
                onMoveSelected?(dx, dy)
            } else if fileDragArmed {
                let dx = pt.x - fileDragOrigin.x
                let dy = pt.y - fileDragOrigin.y
                if dx * dx + dy * dy > 36 {
                    fileDragArmed = false
                    beginFileDrag(with: event)
                }
            } else if let start = marqueeStart {
                marqueeRect = rect(start, pt)
                needsDisplay = true
            }
            return
        }
        guard !strokePoints.isEmpty else { return }
        let pt = imagePoint(from: event, clampToImage: true)
        if activeTool == .eraser {
            updateHoverEraserPoint(pt)
        }
        switch activeTool {
        case .highlighter, .mosaicBrush, .blurBrush, .pen, .eraser:
            strokePoints.append(pt)
        default:
            var constrained = pt
            if let first = strokePoints.first {
                constrained = constrainEditorDrawPoint(
                    tool: activeTool,
                    start: first,
                    end: pt,
                    shift: event.modifierFlags.contains(.shift),
                    size: contentSize
                )
            }
            if strokePoints.count >= 2 {
                strokePoints[1] = constrained
            } else {
                strokePoints.append(constrained)
            }
        }
        needsDisplay = true
    }

    /// Starts a Finder file drag of a temporary PNG for the current image.
    ///
    /// - Parameters:
    ///   - event: Mouse-dragged event initiating the AppKit dragging session.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `beginFileDrag(with: event)`
    func beginFileDrag(with event: NSEvent) {
        guard let url = onExportDragFile?() else { return }
        let item = NSDraggingItem(pasteboardWriter: url as NSURL)
        item.setDraggingFrame(NSRect(x: 0, y: 0, width: 96, height: 96), contents: nil)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    /// Reports supported drag operations for exported temporary screenshot file drags.
    ///
    /// - Parameters:
    ///   - session: Active AppKit dragging session.
    ///   - context: Drag destination context (within or outside the application).
    /// - Returns: Always `.copy`.
    /// - Throws: Never.
    /// - Example: Queried automatically by `NSDraggingSource`.
    func draggingSession(
        _ session: NSDraggingSession,
        sourceOperationMaskFor context: NSDraggingContext
    ) -> NSDragOperation {
        .copy
    }

    /// Finishes the current stroke and forwards image-space points to the editor controller.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if handPanning {
            endHandPan()
            return
        }
        if let handle = resizingHandle {
            resizingHandle = nil
            resizeMoved = false
            onFinishResize?(handle)
            return
        }
        if activeTool == .select {
            if draggingSelection {
                onEndSelectionDrag?()
            } else if let marquee = marqueeRect, marquee.width >= 4 || marquee.height >= 4 {
                onMarqueeSelect?(marquee)
            }
            marqueeStart = nil
            marqueeRect = nil
            draggingSelection = false
            fileDragArmed = false
            return
        }
        let committed = strokePoints
        strokePoints.removeAll()
        needsDisplay = true
        if !committed.isEmpty {
            onToolGestureFinished?(committed)
        }
    }

    /// Starts a Space-drag or middle-button pan without drawing an annotation.
    ///
    /// - Parameters:
    ///   - event: Mouse-down event.
    /// - Returns: `true` when the event starts panning.
    /// - Throws: Never.
    /// - Example: `if beginHandPan(with: event) { return }`
    func beginHandPan(with event: NSEvent) -> Bool {
        guard spacePan || event.buttonNumber == 2 else { return false }
        handPanning = true
        panAnchor = event.locationInWindow
        window?.invalidateCursorRects(for: self)
        return true
    }

    /// Scrolls the enclosing canvas while the hand pan is active.
    ///
    /// - Parameters:
    ///   - event: Mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `mouseDragged`.
    func dragHandPan(with event: NSEvent) {
        guard let scroll = enclosingScrollView else { return }
        let current = event.locationInWindow
        let mag = max(scroll.magnification, 0.01)
        let dx = (current.x - panAnchor.x) / mag
        let dy = (current.y - panAnchor.y) / mag
        panAnchor = current
        let clip = scroll.contentView
        let visible = clip.bounds
        let maxX = max(0, bounds.width - visible.width)
        let maxY = max(0, bounds.height - visible.height)
        let origin = NSPoint(
            x: min(maxX, max(0, visible.origin.x - dx)),
            y: min(maxY, max(0, visible.origin.y + dy))
        )
        clip.scroll(to: origin)
        scroll.reflectScrolledClipView(clip)
    }

    /// Ends a hand pan and restores the canvas cursor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `mouseUp`.
    func endHandPan() {
        handPanning = false
        window?.invalidateCursorRects(for: self)
    }

    /// Pans with the middle mouse button.
    ///
    /// - Parameters:
    ///   - event: Middle-button mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func otherMouseDown(with event: NSEvent) {
        if !beginHandPan(with: event) {
            super.otherMouseDown(with: event)
        }
    }

    /// Continues a middle-button pan.
    ///
    /// - Parameters:
    ///   - event: Middle-button drag event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func otherMouseDragged(with event: NSEvent) {
        if handPanning {
            dragHandPan(with: event)
        } else {
            super.otherMouseDragged(with: event)
        }
    }

    /// Ends a middle-button pan.
    ///
    /// - Parameters:
    ///   - event: Middle-button mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func otherMouseUp(with event: NSEvent) {
        if handPanning {
            endHandPan()
        } else {
            super.otherMouseUp(with: event)
        }
    }

    /// Zooms with a trackpad pinch around the cursor.
    ///
    /// - Parameters:
    ///   - event: AppKit magnification event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func magnify(with event: NSEvent) {
        let factor = max(0.5, min(2.0, 1.0 + event.magnification))
        onZoomCommand?(.multiply(factor, event.locationInWindow))
    }

    /// Treats Command or Option plus the scroll wheel as zoom. Other wheels scroll.
    ///
    /// - Parameters:
    ///   - event: AppKit scroll-wheel event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func scrollWheel(with event: NSEvent) {
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if mods.contains(.command) || mods.contains(.option) {
            let delta = event.scrollingDeltaY
            if abs(delta) > 0.01 {
                let step: CGFloat = delta > 0 ? 1.12 : (1.0 / 1.12)
                onZoomCommand?(.multiply(step, event.locationInWindow))
            }
            return
        }
        super.scrollWheel(with: event)
    }

    /// Shows an open or closed hand while Space-drag panning is armed.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called by AppKit after `invalidateCursorRects`.
    override func resetCursorRects() {
        let cursor: NSCursor
        if handPanning {
            cursor = .closedHand
        } else if spacePan {
            cursor = .openHand
        } else {
            if hoverHandle != nil || (hoverOutline && activeTool == .select) {
                cursor = selectionCursor()
            } else {
                switch activeTool {
                case .select:
                    cursor = selectionCursor()
                case .text, .callout:
                    cursor = .iBeam
                default:
                    cursor = .crosshair
                }
            }
        }
        addCursorRect(bounds, cursor: cursor)
    }

    /// Updates hovered handle/outline state so the selection chrome can enlarge under the pointer.
    ///
    /// - Parameters:
    ///   - pt: Pointer location in image pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateSelectionHover(at: pt)`
    func updateSelectionHover(at pt: CGPoint) {
        let nextHandle = handleHit(at: pt)
        var nextOutline = false
        if nextHandle == nil {
            let origin = contentOrigin
            let viewPt = CGPoint(x: pt.x + origin.x, y: pt.y + origin.y)
            let mag = max(enclosingScrollView?.magnification ?? 1.0, 0.01)
            let tol = min(32.0, max(3.0, 8.0 / mag))
            for outline in selectedOutlines {
                switch outline {
                case let .rect(rect):
                    let outer = rect.insetBy(dx: -tol, dy: -tol)
                    let inner = rect.insetBy(dx: tol, dy: tol)
                    if outer.contains(viewPt) && !(inner.width > 0 && inner.height > 0 && inner.contains(viewPt)) {
                        nextOutline = true
                        break
                    }
                case let .line(start, end):
                    let dx = end.x - start.x
                    let dy = end.y - start.y
                    let lenSq = dx * dx + dy * dy
                    let t = lenSq > 1e-6 ? max(0, min(1, ((viewPt.x - start.x) * dx + (viewPt.y - start.y) * dy) / lenSq)) : 0
                    if hypot(viewPt.x - (start.x + t * dx), viewPt.y - (start.y + t * dy)) <= tol {
                        nextOutline = true
                        break
                    }
                }
            }
        }
        let nextPreview: CanvasSelectionOutline?
        if nextHandle == nil, !nextOutline {
            nextPreview = onHoverPreview?(pt)
        } else {
            nextPreview = nil
        }
        if hoverHandle != nextHandle || hoverOutline != nextOutline || hoverPreviewOutline != nextPreview {
            hoverHandle = nextHandle
            hoverOutline = nextOutline
            hoverPreviewOutline = nextPreview
            needsDisplay = true
            window?.invalidateCursorRects(for: self)
        }
    }

    /// Applies the live Select-tool cursor for the current hover handle or outline.
    ///
    /// - Parameters:
    ///   - pt: Pointer location in image pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateCanvasCursor(at: pt)`
    func updateCanvasCursor(at pt: CGPoint) {
        _ = pt
        if handPanning {
            NSCursor.closedHand.set()
        } else if spacePan {
            NSCursor.openHand.set()
        } else if hoverHandle != nil || activeTool == .select {
            selectionCursor().set()
        }
    }

    /// Returns the Select-tool cursor matching the hovered handle or outline.
    ///
    /// - Parameters: None.
    /// - Returns: Resize, move, or arrow cursor.
    /// - Throws: Never.
    /// - Example: `selectionCursor().set()`
    func selectionCursor() -> NSCursor {
        switch hoverHandle {
        case "top", "bottom":
            return .resizeUpDown
        case "left", "right":
            return .resizeLeftRight
        case "top_left", "top_right", "bottom_left", "bottom_right", "line_start", "line_end":
            return .crosshair
        default:
            return hoverOutline ? .openHand : .arrow
        }
    }

    /// Intercepts configured editor shortcuts (`⌘C`, `⌘Z`, `⇧⌘Z`, `⌘S`, `⌘T`, etc.) before `NSApp.mainMenu`
    /// whenever the canvas itself is first responder, while leaving text fields free to handle standard Cut/Copy/Paste.
    ///
    /// - Parameters:
    ///   - event: Incoming key equivalent event.
    /// - Returns: `true` if the canvas consumed the shortcut.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit during key equivalent dispatch.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard window?.firstResponder === self else {
            return super.performKeyEquivalent(with: event)
        }
        return dispatchEditorShortcut(event) ? true : super.performKeyEquivalent(with: event)
    }

    /// Dispatches user-customizable editor shortcuts plus `⌘W` to close the active panel tab.
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 && event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty {
            onEscapeShortcut?()
            return
        }
        if event.keyCode == 49 && event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty {
            spacePan = true
            window?.invalidateCursorRects(for: self)
            return
        }
        let mods = event.modifierFlags
            .intersection(.deviceIndependentFlagsMask)
            .subtracting([.function, .numericPad, .capsLock])
        if mods.subtracting(.shift).isEmpty {
            let step: CGFloat = mods.contains(.shift) ? 10.0 : 1.0
            let delta: (CGFloat, CGFloat)?
            switch event.keyCode {
            case 123: delta = (-step, 0)
            case 124: delta = (step, 0)
            case 126: delta = (0, -step)
            case 125: delta = (0, step)
            default: delta = nil
            }
            if let (dx, dy) = delta {
                onNudgeSelected?(dx, dy)
                return
            }
        }
        if !dispatchEditorShortcut(event) {
            super.keyDown(with: event)
        }
    }

    /// Routes standard macOS `Escape` (`cancelOperation:`) through the 4-level progressive Escape ladder.
    ///
    /// - Parameters:
    ///   - sender: AppKit action sender.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit on `Esc`.
    override func cancelOperation(_ sender: Any?) {
        onEscapeShortcut?()
    }

    /// Arms or releases Space-drag panning.
    ///
    /// - Parameters:
    ///   - event: AppKit key-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyUp(with event: NSEvent) {
        if event.keyCode == 49 {
            spacePan = false
            if !handPanning {
                window?.invalidateCursorRects(for: self)
            }
            return
        }
        super.keyUp(with: event)
    }

    /// Matches and executes a configured editor shortcut, `⌘W` tab close, `⌘R` rotate, or `⌘F` flip.
    ///
    /// Bare `R` and `F` are not shortcuts. Rotate and flip require Command with no Option, Control, or Shift.
    ///
    /// - Parameters:
    ///   - event: Incoming AppKit key event.
    /// - Returns: `true` if a shortcut matched and ran.
    /// - Throws: Never.
    /// - Example: `if dispatchEditorShortcut(event) { return true }`
    func dispatchEditorShortcut(_ event: NSEvent) -> Bool {
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if mods.contains(.command) && !mods.contains(.option) && !mods.contains(.control) {
            switch event.keyCode {
            case 24, 69:
                onZoomCommand?(.multiply(1.25, nil))
                return true
            case 27, 78:
                onZoomCommand?(.multiply(0.8, nil))
                return true
            case 29, 82:
                onZoomCommand?(.fit)
                return true
            case 18, 83:
                onZoomCommand?(.actual)
                return true
            default:
                break
            }
        }
        if mods == .command && event.charactersIgnoringModifiers?.lowercased() == "w" {
            onCloseTabShortcut?()
            return true
        }
        let mgr = AppStateManager.shared
        if mgr.matchesShortcut("editor_undo", event: event) {
            onUndoShortcut?()
            return true
        }
        if mgr.matchesShortcut("editor_redo", event: event) {
            onRedoShortcut?()
            return true
        }
        if mgr.matchesShortcut("editor_copy", event: event) {
            onCopyShortcut?()
            return true
        }
        if mgr.matchesShortcut("editor_save", event: event) {
            onSaveShortcut?()
            return true
        }
        if mgr.matchesShortcut("editor_send_to_stitch", event: event) {
            onSendToStitchShortcut?()
            return true
        }
        if mgr.matchesShortcut("editor_delete", event: event) {
            onDeleteShortcut?()
            return true
        }
        if mods == .command && event.charactersIgnoringModifiers?.lowercased() == "r" {
            onRotateShortcut?()
            return true
        }
        if mods == .command && event.charactersIgnoringModifiers?.lowercased() == "f" {
            onFlipShortcut?()
            return true
        }
        return false
    }
}