import AppKit
import CoreGraphics
import Foundation

/// In-place markup session, markup helpers, and their stored state for `PinWindow`.
///
/// Extracted from `PinWindow.swift` so the annotation markup surface stays in one place.
@MainActor
extension PinWindow {
    /// Arms in-place markup and returns whether markup mode is active.
    ///
    /// - Parameters:
    ///   - tool: Markup tool to arm.
    /// - Returns: `true` while markup mode captures drags.
    /// - Throws: Never. A session allocation failure leaves markup off.
    /// - Example: `activateMarkup(.rect)`
    @discardableResult
    func activateMarkup(_ tool: PinMarkupTool) -> Bool {
        if annotator == nil {
            annotator = try? PinInlineAnnotator(image: source)
        }
        let active = annotator?.toggle(tool) ?? false
        if let contentView {
            invalidateCursorRects(for: contentView)
        }
        return active
    }

    /// Starts a markup stroke when markup mode is active.
    ///
    /// - Parameters:
    ///   - event: Mouse-down event inside `view`.
    ///   - view: Content view receiving the event.
    /// - Returns: `true` when markup mode consumed the gesture.
    /// - Throws: Never.
    /// - Example: `beginMarkupStroke(with: event, in: view)`
    func beginMarkupStroke(with event: NSEvent, in view: NSView) -> Bool {
        guard let annotator, annotator.isActive else { return false }
        return annotator.begin(imagePoint(event, in: view))
    }

    /// Extends the pending markup stroke.
    ///
    /// - Parameters:
    ///   - event: Mouse-dragged event inside `view`.
    ///   - view: Content view receiving the event.
    /// - Returns: `true` when a point was appended.
    /// - Throws: Never.
    /// - Example: `continueMarkupStroke(with: event, in: view)`
    func continueMarkupStroke(with event: NSEvent, in view: NSView) -> Bool {
        guard let annotator, annotator.isActive else { return false }
        let appended = annotator.extend(imagePoint(event, in: view))
        if appended { view.needsDisplay = true }
        return appended
    }

    /// Commits the pending markup stroke and refreshes the composited image.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when markup mode consumed the release.
    /// - Throws: Never. Rejected geometry leaves the pin unchanged.
    /// - Example: `endMarkupStroke()`
    func endMarkupStroke() -> Bool {
        guard let annotator, annotator.isActive else { return false }
        if (try? annotator.commit()) == true {
            markedImage = annotator.composited()
            refreshMarkedImage()
        }
        return true
    }

    /// Replaces the displayed bitmap with the composited markup image.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshMarkedImage()`
    func refreshMarkedImage() {
        guard let image = markedImage, let cg = image.toCGImage() else { return }
        (contentView as? PinContentView)?.replaceBitmap(cg)
        displayIfNeeded()
    }

    /// Maps an AppKit event location into pinned-image pixel coordinates.
    ///
    /// - Parameters:
    ///   - event: Mouse event delivered to `view`.
    ///   - view: Content view receiving the event.
    /// - Returns: Pixel position inside the pinned image.
    /// - Throws: Never.
    /// - Example: `imagePoint(event, in: view)`
    func imagePoint(_ event: NSEvent, in view: NSView) -> CGPoint {
        let local = view.convert(event.locationInWindow, from: nil)
        let bounds = view.bounds
        let scaleX = bounds.width > 0 ? CGFloat(source.width) / bounds.width : 1
        let scaleY = bounds.height > 0 ? CGFloat(source.height) / bounds.height : 1
        return CGPoint(x: local.x * scaleX, y: (bounds.height - local.y) * scaleY)
    }

    /// Handles `Esc` (close), `⌘C` (copy), `⌘S` (save), and `⌘0` (reset zoom to 100%).
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        let modsNow = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if event.keyCode == 53 {
            if annotator?.isActive == true {
                annotator?.deactivate()
                return
            }
            close()
            return
        }
        if modsNow == .command, event.charactersIgnoringModifiers?.lowercased() == "z",
           annotator?.hasMarkup == true {
            if (try? annotator?.undo()) != nil {
                markedImage = annotator?.composited()
                refreshMarkedImage()
            }
            return
        }
        if modsNow.isEmpty, let key = event.charactersIgnoringModifiers?.lowercased() {
            switch key {
            case "h":
                _ = activateMarkup(.highlighter)
                return
            case "r":
                _ = activateMarkup(.rect)
                return
            case "a":
                _ = activateMarkup(.arrow)
                return
            default:
                break
            }
        }
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        if mods.isEmpty, event.charactersIgnoringModifiers?.lowercased() == "m" {
            toggleFold()
            return
        }
        if mods == .command, let key = event.charactersIgnoringModifiers?.lowercased() {
            switch key {
            case "c":
                onCopy(markedImage ?? source)
                return
            case "s":
                onSave(markedImage ?? source)
                return
            case "0":
                resetScaleToActualSize()
                return
            default:
                break
            }
        }
        super.keyDown(with: event)
    }
}
