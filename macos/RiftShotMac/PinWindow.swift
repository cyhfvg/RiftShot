import AppKit
import CoreGraphics
import Foundation

extension Notification.Name {
    static let riftShotPinsChanged = Notification.Name("dev.csan.riftshot.pinsChanged")
}

/// Coordinates always-on-top desktop Pin windows and their auto-hiding hover titlebars.
@MainActor
final class PinWindowController {
    static let shared = PinWindowController()

    private var windows: [PinWindow] = []
    private var hoverTimer: Timer?
    private var lastCursorLocation: NSPoint?

    /// Creates the singleton `PinWindowController` and subscribes to live localization updates.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `PinWindowController`.
    /// - Throws: Never.
    /// - Example: `let ctrl = PinWindowController.shared`
    private init() {
        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshLocalizedTitles()
            }
        }
    }

    /// Number of currently open desktop pin windows.
    ///
    /// - Parameters: None.
    /// - Returns: Count of live `PinWindow` instances.
    /// - Throws: Never.
    /// - Example: `let count = PinWindowController.shared.pinCount`
    var pinCount: Int { windows.count }

    /// Number of open desktop pin windows with Click-Through currently enabled.
    ///
    /// - Parameters: None.
    /// - Returns: Count of click-through `PinWindow` instances.
    /// - Throws: Never.
    /// - Example: `let locked = PinWindowController.shared.clickThroughCount`
    var clickThroughCount: Int {
        windows.filter(\.clickThroughEnabled).count
    }

    /// Shows `image` pinned above other windows with an auto-hiding hover titlebar.
    ///
    /// - Parameters:
    ///   - image: Cropped screenshot.
    ///   - onCopy: Copies the original pixels.
    ///   - onSave: Opens the save panel for the original pixels.
    ///   - onEdit: Opens the original pixels in the editor.
    /// - Returns: None.
    /// - Throws: Never. A failed bitmap is ignored.
    /// - Example: `PinWindowController.shared.pin(image, onCopy: copy, onSave: save, onEdit: edit)`
    func pin(
        _ image: CoreImageData,
        onCopy: @escaping (CoreImageData) -> Void,
        onSave: @escaping (CoreImageData) -> Void,
        onEdit: @escaping (CoreImageData) -> Void
    ) {
        guard let cg = image.toCGImage() else { return }
        let window = PinWindow(
            image: image,
            bitmap: cg,
            onCopy: onCopy,
            onSave: onSave,
            onEdit: onEdit,
            onClose: { [weak self] closed in
                guard let self else { return }
                self.windows.removeAll { $0 === closed }
                self.syncHoverTimerState()
                NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
            }
        )
        windows.append(window)
        window.center()
        window.makeKeyAndOrderFront(nil)
        window.syncTitlebarFrame()
        lastCursorLocation = nil
        window.updateHoverState(cursorScreenPoint: NSEvent.mouseLocation)
        syncHoverTimerState()
        NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
    }

    /// Disables Click-Through (`ignoresMouseEvents`) on every open pin window so the body can be clicked again.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `PinWindowController.shared.unlockAllClickThroughPins()`
    func unlockAllClickThroughPins() {
        for win in windows where win.clickThroughEnabled {
            win.clickThroughEnabled = false
        }
        NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
    }

    /// Closes all currently open desktop pin windows without terminating RiftShot.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `PinWindowController.shared.closeAllPins()`
    func closeAllPins() {
        let snapshot = windows
        for win in snapshot {
            win.close()
        }
    }

    /// Refreshes localized captions on all open pin windows and their hover titlebars.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedTitles()`
    private func refreshLocalizedTitles() {
        for win in windows {
            win.refreshLocalizedTitle()
        }
    }

    /// Starts the `50ms` hover-polling timer while at least one pin is open and stops it when all pins close.
    ///
    /// Polling `NSEvent.mouseLocation` works across spaces and even when `PinWindow.ignoresMouseEvents` is `true`
    /// without requiring macOS Accessibility permissions.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `syncHoverTimerState()`
    private func syncHoverTimerState() {
        if windows.isEmpty {
            hoverTimer?.invalidate()
            hoverTimer = nil
            lastCursorLocation = nil
            return
        }
        guard hoverTimer == nil else { return }
        let timer = Timer(timeInterval: 0.05, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let cursor = NSEvent.mouseLocation
                if self.lastCursorLocation == cursor {
                    return
                }
                self.lastCursorLocation = cursor
                for win in self.windows {
                    win.updateHoverState(cursorScreenPoint: cursor)
                }
            }
        }
        RunLoop.main.add(timer, forMode: .common)
        hoverTimer = timer
    }
}

/// Borderless always-on-top screenshot pin window paired with an auto-hiding `PinTitlebarWindow`.
@MainActor
final class PinWindow: NSWindow {
    static let titlebarHeight: CGFloat = 28.0
    static let minTitlebarWidth: CGFloat = 148.0

    let source: CoreImageData
    let onCopy: (CoreImageData) -> Void
    let onSave: (CoreImageData) -> Void
    let onEdit: (CoreImageData) -> Void
    let onClose: (PinWindow) -> Void
    private let pixelSize: NSSize
    /// In-place markup session, created on first annotation.
    var annotator: PinInlineAnnotator?
    /// Cached composited image including markup (`nil` while the pin is unmarked).
    var markedImage: CoreImageData?
    fileprivate let titlebarWindow: PinTitlebarWindow

    var scale: CGFloat
    var clickThrough = false
    var opacity: CGFloat = 1.0
    var isClosedPin = false
    var isDraggingWindow = false
    var isShowingContextMenu = false
    var dragMouseOrigin: NSPoint = .zero
    var dragWindowOrigin: NSPoint = .zero
    var isFolded = false
    var unfoldedFrame: NSRect?

    /// Whether the pin currently draws the flat drop shadow toggle.
    var pinShadowEnabled = false

    /// Deadline until which the transient opacity percentage badge stays visible.
    var opacityBadgeUntil: Date?

    /// One-shot timer that clears the opacity badge.
    var opacityBadgeTimer: Timer?

    /// Whether the app currently renders the edit cursor/badge with the focused border color.
    var pinHasKeyFocus = false

    /// Creates a borderless always-on-top window displaying `bitmap` with an auto-hiding hover titlebar.
    ///
    /// - Parameters:
    ///   - image: Original RGBA pixel data passed to action callbacks.
    ///   - bitmap: Rendered `CGImage` used to size and display the pinned window.
    ///   - onCopy: Callback invoked when the user chooses Copy.
    ///   - onSave: Callback invoked when the user chooses Save.
    ///   - onEdit: Callback invoked when the user chooses Edit.
    ///   - onClose: Callback invoked once after the window closes so the controller drops its reference.
    /// - Returns: Initialized `PinWindow`.
    /// - Throws: Never.
    /// - Example: `PinWindow(image: img, bitmap: cg, onCopy: copy, onSave: save, onEdit: edit, onClose: cleanup)`
    init(
        image: CoreImageData,
        bitmap: CGImage,
        onCopy: @escaping (CoreImageData) -> Void,
        onSave: @escaping (CoreImageData) -> Void,
        onEdit: @escaping (CoreImageData) -> Void,
        onClose: @escaping (PinWindow) -> Void
    ) {
        self.source = image
        self.onCopy = onCopy
        self.onSave = onSave
        self.onEdit = onEdit
        self.onClose = onClose
        self.pixelSize = NSSize(width: CGFloat(bitmap.width), height: CGFloat(bitmap.height))
        self.scale = PinWindow.fitScale(pixelSize)
        self.titlebarWindow = PinTitlebarWindow()

        let content = PinContentView(bitmap: bitmap)
        let size = NSSize(
            width: max(1, (pixelSize.width * scale).rounded()),
            height: max(1, (pixelSize.height * scale).rounded())
        )
        super.init(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )

        // Critical ARC safety: programmatic `NSWindow` defaults `isReleasedWhenClosed = true`, which would
        // over-release `self` when `PinWindowController` removes it from `windows`.
        isReleasedWhenClosed = false
        contentView = content
        content.owner = self

        titlebarWindow.bind(to: self)

        isOpaque = false
        backgroundColor = .clear
        // `DESIGN.md`: pinned window chrome stays flat (no decorative window drop-shadow).
        hasShadow = false
        level = .floating
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        alphaValue = 1.0
        content.wantsLayer = true
        content.layer?.borderWidth = 1
        content.layer?.borderColor = DesignColors.primary.withAlphaComponent(0.55).cgColor
        refreshLocalizedTitle()
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(pinWindowDidBecomeKey),
            name: NSWindow.didBecomeKeyNotification,
            object: self
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(pinWindowDidResignKey),
            name: NSWindow.didResignKeyNotification,
            object: self
        )
        updateFocusBorder()
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    /// When `true`, the image window passes mouse events through to windows underneath while the hover titlebar stays interactive.
    var clickThroughEnabled: Bool {
        get { clickThrough }
        set {
            clickThrough = newValue
            ignoresMouseEvents = newValue
            refreshLocalizedTitle()
            NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
        }
    }

    /// Window alpha in `0...1` (`1` is fully opaque).
    var pinOpacity: CGFloat {
        get { opacity }
        set {
            opacity = min(max(newValue, 0.05), 1.0)
            alphaValue = opacity
        }
    }

    /// Updates window and titlebar captions to match the active `i18n` locale and click-through state.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pinWindow.refreshLocalizedTitle()`
    func refreshLocalizedTitle() {
        let base = L.tr("pin.window_title")
        title = base
        let displayCaption = clickThrough
            ? "\(base) · \(L.tr("pin.click_through"))"
            : base
        titlebarWindow.updateTitle(displayCaption, clickThroughActive: clickThrough)
    }

    /// Repositions `titlebarWindow` flush along the top edge of this `PinWindow`, clamped inside the screen's visible frame.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pinWindow.syncTitlebarFrame()`
    func syncTitlebarFrame() {
        guard !isClosedPin else { return }
        let barFrame = computeTitlebarFrame()
        titlebarWindow.setFrame(barFrame, display: true)
    }

    /// Computes the screen-space frame for the auto-hiding titlebar relative to the current `frame`.
    ///
    /// Places the titlebar flush above the pin's top edge when space allows, or tucks it inside the top edge
    /// when the pin sits against the top of the monitor / macOS menu bar.
    ///
    /// - Parameters: None.
    /// - Returns: Screen-space `NSRect` for `titlebarWindow`.
    /// - Throws: Never.
    /// - Example: `let barRect = computeTitlebarFrame()`
    private func computeTitlebarFrame() -> NSRect {
        let pinFrame = frame
        let barW = max(pinFrame.width, Self.minTitlebarWidth)
        let barH = Self.titlebarHeight
        var barX = (pinFrame.midX - barW * 0.5).rounded()
        var barY = pinFrame.maxY

        let targetScreen = screen
            ?? NSScreen.screens.first(where: { $0.frame.intersects(pinFrame) })
            ?? NSScreen.main
        if let vis = targetScreen?.visibleFrame {
            barX = min(max(barX, vis.minX), max(vis.minX, vis.maxX - barW))
            if barY + barH > vis.maxY {
                barY = min(pinFrame.maxY - barH, vis.maxY - barH)
            }
            barY = max(vis.minY, barY)
        }
        return NSRect(x: barX, y: barY, width: barW, height: barH)
    }

    /// Shows or hides `titlebarWindow` depending on whether `cursorScreenPoint` hovers the pin or its titlebar.
    ///
    /// - Parameters:
    ///   - cursorScreenPoint: Current global mouse cursor position from `NSEvent.mouseLocation`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pinWindow.updateHoverState(cursorScreenPoint: NSEvent.mouseLocation)`
    func updateHoverState(cursorScreenPoint: NSPoint) {
        guard !isClosedPin else { return }
        if isDraggingWindow || isShowingContextMenu {
            showTitlebarIfNeeded()
            return
        }
        let barFrame = computeTitlebarFrame()
        let bridgeZone = frame.union(barFrame).insetBy(dx: -4, dy: -4)
        let hovered = frame.insetBy(dx: -2, dy: -2).contains(cursorScreenPoint)
            || (titlebarWindow.isVisible && bridgeZone.contains(cursorScreenPoint))
            || barFrame.insetBy(dx: -2, dy: -2).contains(cursorScreenPoint)
        if hovered {
            showTitlebarIfNeeded()
        } else if titlebarWindow.isVisible {
            titlebarWindow.orderOut(nil)
        }
    }

    /// Orders `titlebarWindow` above this pin window if it is not currently visible.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `showTitlebarIfNeeded()`
    private func showTitlebarIfNeeded() {
        syncTitlebarFrame()
        if !titlebarWindow.isVisible {
            titlebarWindow.orderFront(nil)
        }
    }

    /// Begins a smooth screen-space window move gesture from either the pin body or the hover titlebar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.beginInteractiveMove()`
    fileprivate func beginInteractiveMove() {
        isDraggingWindow = true
        dragMouseOrigin = NSEvent.mouseLocation
        dragWindowOrigin = frame.origin
        showTitlebarIfNeeded()
    }

    /// Updates the pin and titlebar window origins according to the current screen cursor delta.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.continueInteractiveMove()`
    fileprivate func continueInteractiveMove() {
        guard isDraggingWindow else { return }
        let cur = NSEvent.mouseLocation
        let nextOrigin = NSPoint(
            x: (dragWindowOrigin.x + cur.x - dragMouseOrigin.x).rounded(),
            y: (dragWindowOrigin.y + cur.y - dragMouseOrigin.y).rounded()
        )
        setFrameOrigin(nextOrigin)
        syncTitlebarFrame()
    }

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
        return annotator?.toggle(tool) ?? false
    }

    /// Starts a markup stroke when markup mode is active.
    ///
    /// - Parameters:
    ///   - event: Mouse-down event inside `view`.
    ///   - view: Content view receiving the event.
    /// - Returns: `true` when markup mode consumed the gesture.
    /// - Throws: Never.
    /// - Example: `beginMarkupStroke(with: event, in: view)`
    fileprivate func beginMarkupStroke(with event: NSEvent, in view: NSView) -> Bool {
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
    fileprivate func continueMarkupStroke(with event: NSEvent, in view: NSView) -> Bool {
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
    fileprivate func endMarkupStroke() -> Bool {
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
    fileprivate func imagePoint(_ event: NSEvent, in view: NSView) -> CGPoint {
        let local = view.convert(event.locationInWindow, from: nil)
        let bounds = view.bounds
        let scaleX = bounds.width > 0 ? CGFloat(source.width) / bounds.width : 1
        let scaleY = bounds.height > 0 ? CGFloat(source.height) / bounds.height : 1
        return CGPoint(x: local.x * scaleX, y: (bounds.height - local.y) * scaleY)
    }

    /// Ends an interactive window move gesture and re-evaluates titlebar hover visibility.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.endInteractiveMove()`
    fileprivate func endInteractiveMove() {
        isDraggingWindow = false
        updateHoverState(cursorScreenPoint: NSEvent.mouseLocation)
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

    /// Resets the pinned window zoom scale to `100%` (`1.0`) centered on its current screen position.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.resetScaleToActualSize()`
    fileprivate func resetScaleToActualSize() {
        let next: CGFloat = 1.0
        guard abs(next - scale) > 0.001 else { return }
        let newSize = NSSize(
            width: max(1, pixelSize.width.rounded()),
            height: max(1, pixelSize.height.rounded())
        )
        var nextFrame = frame
        nextFrame.origin.x = (nextFrame.origin.x + (nextFrame.width - newSize.width) * 0.5).rounded()
        nextFrame.origin.y = (nextFrame.origin.y + (nextFrame.height - newSize.height) * 0.5).rounded()
        nextFrame.size = newSize
        setFrame(nextFrame, display: true)
        scale = next
        syncTitlebarFrame()
    }

    /// Supports `⌘W` (`performClose`) cleanly on this borderless pin window without system beep.
    ///
    /// - Parameters:
    ///   - sender: Action sender.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pinWindow.performClose(nil)`
    override func performClose(_ sender: Any?) {
        close()
    }

    /// Zooms the pinned window around its center within `0.2x...4.0x` on scroll wheel input.
    ///
    /// - Parameters:
    ///   - event: AppKit scroll-wheel event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func scrollWheel(with event: NSEvent) {
        if event.modifierFlags.contains(.command) {
            let delta: CGFloat = event.scrollingDeltaY > 0 ? 0.05 : -0.05
            pinOpacity = min(1.0, max(0.15, opacity + delta))
            showOpacityBadge()
            return
        }
        guard abs(event.scrollingDeltaY) > 0.01 else { return }
        let factor: CGFloat = event.scrollingDeltaY > 0 ? 1.1 : 1.0 / 1.1
        let next = min(max(scale * factor, 0.2), 4.0)
        guard abs(next - scale) > 0.001 else { return }
        let newSize = NSSize(
            width: max(1, (pixelSize.width * next).rounded()),
            height: max(1, (pixelSize.height * next).rounded())
        )
        var nextFrame = frame
        nextFrame.origin.x = (nextFrame.origin.x + (nextFrame.width - newSize.width) * 0.5).rounded()
        nextFrame.origin.y = (nextFrame.origin.y + (nextFrame.height - newSize.height) * 0.5).rounded()
        nextFrame.size = newSize
        setFrame(nextFrame, display: true)
        scale = next
        syncTitlebarFrame()
    }


    /// Closes both the companion `titlebarWindow` and this `PinWindow` idempotently without affecting RiftShot's lifecycle.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pinWindow.close()`
    override func close() {
        guard !isClosedPin else { return }
        isClosedPin = true
        isDraggingWindow = false
        isShowingContextMenu = false

        titlebarWindow.unbind()
        titlebarWindow.orderOut(nil)
        titlebarWindow.close()

        orderOut(nil)
        super.close()
        onClose(self)
    }

    /// Computes an initial display scale that fits `size` inside a `1200x800` bounding box without upscaling.
    ///
    /// - Parameters:
    ///   - size: Bitmap dimensions in pixels.
    /// - Returns: Scale factor in `[0.2, 1.0]`.
    /// - Throws: Never.
    /// - Example: `PinWindow.fitScale(NSSize(width: 2400, height: 1200))`
    private static func fitScale(_ size: NSSize) -> CGFloat {
        guard size.width > 0, size.height > 0 else { return 1.0 }
        let fitW = 1200.0 / size.width
        let fitH = 800.0 / size.height
        return max(0.2, min(1.0, fitW, fitH))
    }
}

/// Interactive bitmap canvas for `PinWindow` supporting direct click-drag moving and right-click menus.
@MainActor
private final class PinContentView: NSView {
    private var bitmap: CGImage
    weak var owner: PinWindow?

    /// Creates the bitmap-backed content view for a `PinWindow`.
    ///
    /// - Parameters:
    ///   - bitmap: Captured `CGImage` drawn edge-to-edge.
    /// - Returns: Initialized `PinContentView`.
    /// - Throws: Never.
    /// - Example: `PinContentView(bitmap: cgImage)`
    init(bitmap: CGImage) {
        self.bitmap = bitmap
        super.init(frame: NSRect(x: 0, y: 0, width: bitmap.width, height: bitmap.height))
        wantsLayer = true
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(bitmap:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Allows dragging or right-clicking the pin immediately even when RiftShot is inactive.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse-down event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Renders the pinned screenshot smoothly across `bounds` with a `1px #e0e0e0` `DESIGN.md` hairline border.
    ///
    /// - Parameters:
    ///   - dirtyRect: Invalidated rect.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        if owner?.isFoldedPin == true {
            owner?.drawFoldedCapsule(in: bounds, bitmap: bitmap, context: ctx)
            return
        }
        ctx.saveGState()
        ctx.interpolationQuality = .high
        ctx.draw(bitmap, in: bounds)
        ctx.setStrokeColor(DesignColors.hairline.cgColor)
        ctx.setLineWidth(1.0)
        ctx.stroke(bounds.insetBy(dx: 0.5, dy: 0.5))
        ctx.restoreGState()
    }

    /// Resets zoom to `100%` on double-click or starts dragging the owning `PinWindow` on left mouse down.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        owner?.makeKey()
        if event.clickCount == 2 {
            owner?.resetScaleToActualSize()
            return
        }
        if owner?.beginMarkupStroke(with: event, in: self) == true {
            return
        }
        owner?.beginInteractiveMove()
    }

    /// Moves the owning `PinWindow` smoothly during a left-button drag.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        if owner?.continueMarkupStroke(with: event, in: self) == true {
            return
        }
        owner?.continueInteractiveMove()
    }

    /// Completes a left-button window drag gesture.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if owner?.endMarkupStroke() == true {
            needsDisplay = true
            return
        }
        owner?.endInteractiveMove()
    }

    /// Swaps the displayed bitmap after markup changes.
    ///
    /// - Parameters:
    ///   - image: New composited bitmap.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `view.replaceBitmap(cg)`
    fileprivate func replaceBitmap(_ image: CGImage) {
        bitmap = image
        needsDisplay = true
    }

    /// Presents the Pin context menu on right-click.
    ///
    /// - Parameters:
    ///   - event: AppKit right-mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func rightMouseDown(with event: NSEvent) {
        owner?.presentContextMenu(with: event, in: self)
    }
}

/// Companion borderless floating titlebar window that auto-shows on hover and stays clickable even during Click-Through.
@MainActor
final class PinTitlebarWindow: NSPanel {
    private let barView = PinTitlebarView()

    /// Creates the non-activating floating `DESIGN.md` Parchment hover titlebar window.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `PinTitlebarWindow`.
    /// - Throws: Never.
    /// - Example: `let bar = PinTitlebarWindow()`
    init() {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 180, height: PinWindow.titlebarHeight),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        isReleasedWhenClosed = false
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = true
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = false
        level = NSWindow.Level(rawValue: NSWindow.Level.floating.rawValue + 1)
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        contentView = barView
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// Connects drag, right-click, scroll-zoom, and close callbacks to `owner`.
    ///
    /// - Parameters:
    ///   - owner: Owning `PinWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `titlebarWindow.bind(to: pinWindow)`
    func bind(to owner: PinWindow) {
        barView.owner = owner
    }

    /// Detaches the `PinWindow` reference prior to closing.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `titlebarWindow.unbind()`
    func unbind() {
        barView.owner = nil
    }

    /// Updates the displayed caption and click-through accent state on `barView`.
    ///
    /// - Parameters:
    ///   - text: Localized titlebar caption.
    ///   - clickThroughActive: Whether Click-Through is active on the owning Pin.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `titlebarWindow.updateTitle("Pinned Screenshot", clickThroughActive: false)`
    func updateTitle(_ text: String, clickThroughActive: Bool) {
        barView.updateTitle(text, clickThroughActive: clickThroughActive)
    }
}

/// `DESIGN.md`-compliant Parchment (`#f5f5f7`) auto-hiding Pin titlebar hosting a drag grip, title, right-click menu, and `×` close pill.
@MainActor
final class PinTitlebarView: NSView {
    weak var owner: PinWindow?

    private var caption: String = ""
    private var clickThroughActive: Bool = false
    private var closePressed: Bool = false

    /// Initializes the hover titlebar view.
    ///
    /// - Parameters:
    ///   - frameRect: Initial frame rectangle.
    /// - Returns: Initialized `PinTitlebarView`.
    /// - Throws: Never.
    /// - Example: `let view = PinTitlebarView()`
    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(frame:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Accepts immediate click/drag/right-click interaction without requiring prior app activation.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Updates the displayed caption and redraws the bar.
    ///
    /// - Parameters:
    ///   - text: Localized titlebar caption.
    ///   - clickThroughActive: Whether Click-Through is currently enabled.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `barView.updateTitle("Pinned Screenshot", clickThroughActive: true)`
    func updateTitle(_ text: String, clickThroughActive: Bool) {
        self.caption = text
        self.clickThroughActive = clickThroughActive
        needsDisplay = true
    }

    /// Computes the circular `×` close button rect on the trailing edge of the titlebar.
    ///
    /// - Parameters: None.
    /// - Returns: Close button hit/draw rectangle in view coordinates.
    /// - Throws: Never.
    /// - Example: `let rc = closeButtonRect()`
    private func closeButtonRect() -> NSRect {
        let size: CGFloat = 18.0
        return NSRect(
            x: max(4.0, bounds.maxX - size - 6.0),
            y: (bounds.height - size) * 0.5,
            width: size,
            height: size
        )
    }

    /// Draws the flat frosted Parchment bar (`#f5f5f7`), `1px #e0e0e0` hairline, 6-dot grip, caption, and `×` close button.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw rectangle.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.saveGState()

        let bgRect = bounds.insetBy(dx: 0.5, dy: 0.5)
        let path = CGPath(
            roundedRect: bgRect,
            cornerWidth: DesignRadius.sm,
            cornerHeight: DesignRadius.sm,
            transform: nil
        )
        ctx.addPath(path)
        ctx.setFillColor(DesignColors.canvasParchment.withAlphaComponent(0.94).cgColor)
        ctx.fillPath()

        ctx.addPath(path)
        ctx.setStrokeColor(DesignColors.hairline.cgColor)
        ctx.setLineWidth(1.0)
        ctx.strokePath()

        // Subtle 6-dot drag grip on leading edge
        ctx.setFillColor(DesignColors.inkMuted48.cgColor)
        let dotDiameter: CGFloat = 2.5
        let startX: CGFloat = 10.0
        let centerY = bounds.midY
        for col in 0..<2 {
            for row in -1...1 {
                let dx = startX + CGFloat(col) * 4.5
                let dy = centerY + CGFloat(row) * 4.5 - dotDiameter * 0.5
                ctx.fillEllipse(in: CGRect(x: dx, y: dy, width: dotDiameter, height: dotDiameter))
            }
        }

        let closeRect = closeButtonRect()
        let drawClose = closePressed ? closeRect.insetBy(dx: 0.8, dy: 0.8) : closeRect
        ctx.setFillColor(
            (closePressed ? DesignColors.surfaceChipTranslucent : DesignColors.dividerSoft).cgColor
        )
        ctx.fillEllipse(in: drawClose)

        // Crisp `×` glyph inside `drawClose`
        let crossHalf: CGFloat = 3.6
        let cx = drawClose.midX
        let cy = drawClose.midY
        ctx.setStrokeColor(DesignColors.inkMuted80.cgColor)
        ctx.setLineWidth(1.3)
        ctx.setLineCap(.round)
        ctx.strokeLineSegments(between: [
            CGPoint(x: cx - crossHalf, y: cy - crossHalf),
            CGPoint(x: cx + crossHalf, y: cy + crossHalf),
            CGPoint(x: cx - crossHalf, y: cy + crossHalf),
            CGPoint(x: cx + crossHalf, y: cy - crossHalf),
        ])
        ctx.restoreGState()

        // Title label between grip and close button
        let textLeft: CGFloat = 23.0
        let textRight = max(textLeft + 10.0, closeRect.minX - 6.0)
        let titleColor = clickThroughActive ? DesignColors.ink : DesignColors.inkMuted80
        let attr = DesignTextStyle.navLink.attributed(
            caption,
            color: titleColor,
            alignment: .left,
            lineBreakMode: .byTruncatingTail
        )
        let textSize = attr.size()
        let textRect = NSRect(
            x: textLeft,
            y: ((bounds.height - textSize.height) * 0.5).rounded(),
            width: textRight - textLeft,
            height: ceil(textSize.height)
        )
        attr.draw(in: textRect)
    }

    /// Starts either a `×` button press or an interactive Pin window drag on left mouse down.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        let local = convert(event.locationInWindow, from: nil)
        if closeButtonRect().insetBy(dx: -2, dy: -2).contains(local) {
            closePressed = true
            needsDisplay = true
            return
        }
        if event.clickCount == 2 {
            owner?.toggleFold()
            return
        }
        owner?.beginInteractiveMove()
    }

    /// Updates `×` button press state or moves the owning `PinWindow` during left drag.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        if closePressed {
            return
        }
        owner?.continueInteractiveMove()
    }

    /// Completes `×` close click or finishes dragging the owning `PinWindow`.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if closePressed {
            let local = convert(event.locationInWindow, from: nil)
            let hitClose = closeButtonRect().insetBy(dx: -3, dy: -3).contains(local)
            closePressed = false
            needsDisplay = true
            if hitClose {
                let targetOwner = owner
                DispatchQueue.main.async {
                    targetOwner?.close()
                }
            }
            return
        }
        owner?.endInteractiveMove()
    }

    /// Opens the full Pin context menu on right-click — accessible even while Click-Through is active on the Pin body.
    ///
    /// - Parameters:
    ///   - event: AppKit right-mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func rightMouseDown(with event: NSEvent) {
        owner?.presentContextMenu(with: event, in: self)
    }

    /// Forwards scroll-wheel zoom gestures from the hover titlebar to the owning `PinWindow`.
    ///
    /// - Parameters:
    ///   - event: AppKit scroll-wheel event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func scrollWheel(with event: NSEvent) {
        owner?.scrollWheel(with: event)
    }
}
