import AppKit
import CoreGraphics
import Foundation

extension OverlayView {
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

    /// Replaces the selection with the picked window or control, clipped to the union bounds.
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

    /// Updates the active `NSCursor` based on whether `pt` hovers a selection resize handle, the selection interior, or outside.
    ///
    /// - Parameters:
    ///   - pt: Cursor location in flipped overlay view coordinates.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateOverlayCursor(at: pt)`
    func updateOverlayCursor(at pt: NSPoint) {
        if hasSelection && selection.width > 0 && selection.height > 0 {
            if let handle = hitTestHandle(at: pt) {
                switch handle {
                case .top, .bottom:
                    NSCursor.resizeUpDown.set()
                case .left, .right:
                    NSCursor.resizeLeftRight.set()
                case .topLeft, .bottomRight, .topRight, .bottomLeft:
                    NSCursor.pointingHand.set()
                }
                return
            }
            if selection.contains(pt) {
                NSCursor.openHand.set()
                return
            }
        }
        NSCursor.crosshair.set()
    }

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
        updateOverlayCursor(at: pt)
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

        if pickMode != .region && !pickLocked {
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
        let logicalStep = stepPx / CGFloat(displayScaleUnder(cursorPoint))

        switch event.keyCode {
        case 48: // Tab toggles Window <-> Control pick granularity
            if pickMode != .region {
                pickMode = (pickMode == .window) ? .control : .window
                pickLocked = false
                if let window {
                    let screen = window.convertToScreen(NSRect(origin: cursorPoint, size: .zero)).origin
                    applyPick(at: screen)
                } else {
                    seedPick()
                }
                updateActionBarPosition()
                needsDisplay = true
            }
        case 53: // Esc
            if hasSelection && !event.modifierFlags.contains(.shift) {
                pickLocked = false
                hasSelection = false
                selection = .zero
                dragMode = .none
                if pickMode != .region {
                    seedPick()
                }
                updateActionBarPosition()
                needsDisplay = true
            } else {
                onCancel()
            }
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
                if let (monitor, pxX, pxY) = displayAndPixel(at: cursorPoint),
                   let c = pixelAt(image: monitor.image, x: pxX, y: pxY) {
                    let hex = String(format: "#%02X%02X%02X", c.r, c.g, c.b)
                    MacScreenCapture.copyTextToPasteboard(hex)
                    copiedHexFeedback = L.tr("overlay.copied_color", ["hex": hex])
                    needsDisplay = true
                }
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

    /// Nudges the selection rectangle by `(dx, dy)` logical points while keeping it inside the union bounds.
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

    /// Virtual-desktop origin of the union window's top-left corner, in logical points.
    ///
    /// Derived from the captured displays' virtual origins so selections map 1:1 into `riftshot-core`
    /// regardless of which display hosts the union origin.
    ///
    /// - Parameters: None.
    /// - Returns: Union virtual origin `(x, y)`.
    /// - Throws: Never.
    /// - Example: `let origin = unionVirtualOrigin`
    private var unionVirtualOrigin: NSPoint {
        guard !displays.isEmpty else { return .zero }
        let minX = displays.map { Double($0.virtualOrigin.x) }.min() ?? 0
        let minY = displays.map { Double($0.virtualOrigin.y) }.min() ?? 0
        return NSPoint(x: minX, y: minY)
    }

    /// Preselects `presetRegion` (virtual-desktop logical points) as the active selection inside the union bounds.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called during `OverlayView` initialization when repeat-region capture supplies a preset.
    func applyPresetRegion() {
        guard let preset = presetRegion else { return }
        guard displays.count > 0 else { return }
        let virtualOrigin = unionVirtualOrigin
        let localX = preset.x - virtualOrigin.x
        let localY = preset.y - virtualOrigin.y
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

    /// Returns the single display whose logical bounds fully contain `selection`, or `nil` when the
    /// selection straddles displays (or sits outside every captured display).
    ///
    /// - Parameters:
    ///   - selection: Selection rectangle in virtual-desktop logical coordinates.
    /// - Returns: Fully containing `CapturedDisplay`, or `nil` for cross-monitor selections.
    /// - Throws: Never.
    /// - Example: `let display = displayFullyContaining(selection: rect)`
    private func displayFullyContaining(selection: LogicalRectDTO) -> CapturedDisplay? {
        var contained: CapturedDisplay?
        var count = 0
        for display in displays {
            let bounds = display.geometry
            let inside =
                selection.x >= bounds.origin_x
                && selection.y >= bounds.origin_y
                && selection.x + selection.width <= bounds.origin_x + bounds.width
                && selection.y + selection.height <= bounds.origin_y + bounds.height
            if inside {
                contained = display
                count += 1
            }
        }
        return count == 1 ? contained : nil
    }

    /// Crops the selected region across every intersected display through `riftshot-core` and delivers the result to `onConfirm`.
    ///
    /// - Parameters:
    ///   - action: Chosen output action (`.edit`, `.copy`, `.addToStitch`, `.save`, or `.pin`).
    /// - Returns: None.
    /// - Throws: Never; core errors are displayed via `NSAlert`.
    /// - Example: `confirmSelection(action: .copy)`
    func confirmSelection(action: OverlayConfirmAction) {
        guard hasSelection, selection.width >= 1, selection.height >= 1 else { return }
        guard displays.count > 0 else { return }
        let virtualOrigin = unionVirtualOrigin
        let globalLogical = LogicalRectDTO(
            x: virtualOrigin.x + Double(selection.minX),
            y: virtualOrigin.y + Double(selection.minY),
            width: Double(selection.width),
            height: Double(selection.height)
        )
        do {
            // A selection fully inside one display keeps the exact legacy single-display crop
            // path (nearest-neighbor physical rows) so output stays byte-identical to today.
            // Selections straddling displays go through the seamless virtual-desktop composite.
            let cropped: CoreImageData
            if let contained = displayFullyContaining(selection: globalLogical) {
                cropped = try CoreBridge.cropRGBA(
                    image: contained.image,
                    display: contained.geometry,
                    selection: globalLogical
                )
            } else {
                cropped = try VirtualDesktopCrop.crop(displays: displays, selection: globalLogical)
            }
            onConfirm(cropped, action, globalLogical)
        } catch {
            let alert = NSAlert(error: error)
            alert.runModal()
        }
    }
}
