import AppKit
import CoreGraphics
import Foundation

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
            if event.modifierFlags.contains(.shift), let first = strokePoints.first {
                let dx = constrained.x - first.x
                let dy = constrained.y - first.y
                if activeTool == .line || activeTool == .arrow {
                    let snapped = (atan2(dy, dx) / (.pi / 4.0)).rounded() * (.pi / 4.0)
                    let len = hypot(dx, dy)
                    constrained = CGPoint(x: first.x + cos(snapped) * len, y: first.y + sin(snapped) * len)
                } else {
                    let side = max(abs(dx), abs(dy))
                    constrained = CGPoint(
                        x: first.x + (dx < 0 ? -side : side),
                        y: first.y + (dy < 0 ? -side : side)
                    )
                }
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
            onFinishResize?(handle)
            return
        }
        if activeTool == .select {
            if draggingSelection {
                onEndSelectionDrag?()
            } else if let marquee = marqueeRect {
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