import AppKit
import CoreGraphics
import Foundation

/// Zoomable, pannable dark-studio preview canvas for the macOS Multi-Image Stitcher.
///
/// Displays the full-resolution stitched `CGImage` in a scaled thumbnail ("Fit") view by default so
/// tall or wide multi-image outputs never stretch the Stitcher window, while allowing smooth zoom
/// in/out (`+`/`-`, `Fit`, `100%`, trackpad pinch, `⌘` + scroll wheel) and drag-to-pan inspection
/// without altering or reducing the full-resolution image used for Copy/Edit/Save.
@MainActor
public final class StitchPreviewView: NSView {
    /// Callback invoked whenever the effective zoom readout text changes (e.g. `"Fit (24%)"` or `"100%"`).
    public var onZoomChanged: ((String) -> Void)?

    private let scrollView = StitchPreviewScrollView()
    private let documentView = StitchPreviewDocumentView()
    private let emptyLabel = NSTextField(labelWithString: "")

    private var sourceImage: CGImage?
    private var hasTransparency: Bool = false
    private var isFitMode: Bool = true
    private var manualScale: CGFloat = 1.0

    private let minZoomScale: CGFloat = 0.05
    private let maxZoomScale: CGFloat = 4.0
    private let padding: CGFloat = 16.0

    /// Creates a clipped, scrollable thumbnail preview container that never drives parent window expansion.
    ///
    /// - Parameters:
    ///   - frameRect: Initial frame rectangle.
    /// - Returns: Initialized `StitchPreviewView`.
    /// - Throws: Never.
    /// - Example: `let preview = StitchPreviewView()`
    public override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupView()
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Declares no intrinsic content size so Auto Layout never stretches the Stitcher window to fit huge images.
    ///
    /// - Parameters: None.
    /// - Returns: `(noIntrinsicMetric, noIntrinsicMetric)`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit Auto Layout.
    public override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: NSView.noIntrinsicMetric)
    }

    /// Recomputes fit-to-viewport scaling smoothly whenever the Stitcher window is resized.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit layout pass.
    public override func layout() {
        super.layout()
        applyCurrentZoom(preserveCenter: false)
    }

    /// Updates the localized placeholder caption shown when the stitch queue is empty.
    ///
    /// - Parameters:
    ///   - text: Localized placeholder string.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `previewView.setEmptyPlaceholder(L.tr("stitch.preview.empty"))`
    public func setEmptyPlaceholder(_ text: String) {
        emptyLabel.stringValue = text
    }

    /// Displays a newly rendered full-resolution stitched image while keeping the window size fixed.
    ///
    /// Preserves Fit (thumbnail) mode automatically; when cleared (`nil`), resets to Fit mode.
    ///
    /// - Parameters:
    ///   - cgImage: Full-resolution stitched `CGImage`, or `nil` when queue is empty.
    ///   - hasTransparency: Whether to draw a checkerboard backdrop behind transparent pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `previewView.setImage(rendered.toCGImage(), hasTransparency: bg.a < 255)`
    public func setImage(_ cgImage: CGImage?, hasTransparency: Bool) {
        sourceImage = cgImage
        self.hasTransparency = hasTransparency
        if cgImage == nil {
            isFitMode = true
            manualScale = 1.0
        }
        emptyLabel.isHidden = cgImage != nil
        applyCurrentZoom(preserveCenter: false)
    }

    /// Zooms in one multiplicative step (`×1.25`) centered on the current viewport.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `previewView.zoomIn()`
    public func zoomIn() {
        guard sourceImage != nil else { return }
        let base = effectiveScale()
        setManualScale(base * 1.25, preserveCenter: true)
    }

    /// Zooms out one multiplicative step (`÷1.25`) centered on the current viewport.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `previewView.zoomOut()`
    public func zoomOut() {
        guard sourceImage != nil else { return }
        let base = effectiveScale()
        setManualScale(base / 1.25, preserveCenter: true)
    }

    /// Resets the preview to proportional Fit (thumbnail) mode inside the available viewport.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `previewView.zoomToFit()`
    public func zoomToFit() {
        isFitMode = true
        applyCurrentZoom(preserveCenter: false)
    }

    /// Sets the preview to exact 1:1 actual pixel scale (`100%`) for inspecting fine details.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `previewView.zoomToActualSize()`
    public func zoomToActualSize() {
        guard sourceImage != nil else { return }
        setManualScale(1.0, preserveCenter: true)
    }

    /// Returns whether the preview currently holds a rendered image.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if an image is loaded.
    /// - Throws: Never.
    /// - Example: `if previewView.hasImage { ... }`
    public var hasImage: Bool {
        sourceImage != nil
    }

    /// Returns the localized human-readable zoom percentage readout (e.g. `"Fit (24%)"` or `"100%"`).
    ///
    /// - Parameters: None.
    /// - Returns: Localized zoom readout string.
    /// - Throws: Never.
    /// - Example: `zoomLabel.stringValue = previewView.zoomStatusText()`
    public func zoomStatusText() -> String {
        guard sourceImage != nil else {
            return L.tr("stitch.zoom.fit")
        }
        let pct = max(1, Int((effectiveScale() * 100.0).rounded()))
        if isFitMode {
            return L.tr("stitch.zoom.fit_pct", ["pct": "\(pct)"])
        }
        return L.tr("stitch.zoom.pct", ["pct": "\(pct)"])
    }

    /// Configures scroll view, studio dark backdrop, empty placeholder, and gesture callbacks.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init(frame:)`.
    private func setupView() {
        wantsLayer = true
        layer?.backgroundColor = NSColor(white: 0.14, alpha: 1.0).cgColor
        layer?.cornerRadius = 6
        layer?.masksToBounds = true

        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = true
        scrollView.backgroundColor = NSColor(white: 0.14, alpha: 1.0)
        scrollView.documentView = documentView
        scrollView.onMagnifyDelta = { [weak self] factor in
            guard let self, self.sourceImage != nil else { return }
            let next = self.effectiveScale() * factor
            self.setManualScale(next, preserveCenter: true)
        }
        scrollView.onZoomCommand = { [weak self] cmd in
            guard let self else { return }
            switch cmd {
            case .zoomIn: self.zoomIn()
            case .zoomOut: self.zoomOut()
            case .zoomFit: self.zoomToFit()
            case .zoomActual: self.zoomToActualSize()
            }
        }

        emptyLabel.translatesAutoresizingMaskIntoConstraints = false
        emptyLabel.font = NSFont.systemFont(ofSize: 13)
        emptyLabel.textColor = NSColor(white: 0.65, alpha: 1.0)
        emptyLabel.alignment = .center
        emptyLabel.lineBreakMode = .byWordWrapping
        emptyLabel.maximumNumberOfLines = 2

        addSubview(scrollView)
        addSubview(emptyLabel)

        NSLayoutConstraint.activate([
            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomAnchor),

            emptyLabel.centerXAnchor.constraint(equalTo: centerXAnchor),
            emptyLabel.centerYAnchor.constraint(equalTo: centerYAnchor),
            emptyLabel.leadingAnchor.constraint(greaterThanOrEqualTo: leadingAnchor, constant: 16),
            emptyLabel.trailingAnchor.constraint(lessThanOrEqualTo: trailingAnchor, constant: -16),
        ])
    }

    /// Computes the proportional thumbnail fit scale for `sourceImage` inside the current clip viewport.
    ///
    /// - Parameters: None.
    /// - Returns: Scale factor (`<= 1.0`, `>= 0.01`).
    /// - Throws: Never.
    /// - Example: `let fit = computeFitScale()`
    private func computeFitScale() -> CGFloat {
        guard let cg = sourceImage else { return 1.0 }
        let vp = scrollView.contentView.bounds.size
        let availW = max(24.0, vp.width - padding * 2.0)
        let availH = max(24.0, vp.height - padding * 2.0)
        let imgW = max(1.0, CGFloat(cg.width))
        let imgH = max(1.0, CGFloat(cg.height))
        let scale = min(availW / imgW, availH / imgH, 1.0)
        return max(0.01, scale)
    }

    /// Returns the currently active render scale (either Fit thumbnail scale or user manual zoom scale).
    ///
    /// - Parameters: None.
    /// - Returns: Active scale factor.
    /// - Throws: Never.
    /// - Example: `let s = effectiveScale()`
    private func effectiveScale() -> CGFloat {
        if isFitMode {
            return computeFitScale()
        }
        let minAllowed = min(minZoomScale, computeFitScale() * 0.5)
        return max(minAllowed, min(maxZoomScale, manualScale))
    }

    /// Switches out of Fit mode and applies a clamped manual zoom scale.
    ///
    /// - Parameters:
    ///   - scale: Desired scale factor relative to full-resolution pixels.
    ///   - preserveCenter: Whether to preserve the current visual center point inside the viewport.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `setManualScale(1.5, preserveCenter: true)`
    private func setManualScale(_ scale: CGFloat, preserveCenter: Bool) {
        let minAllowed = min(minZoomScale, computeFitScale() * 0.5)
        isFitMode = false
        manualScale = max(minAllowed, min(maxZoomScale, scale))
        applyCurrentZoom(preserveCenter: preserveCenter)
    }

    /// Updates `documentView` frame, draw rect, scroll center preservation, and zoom readout callback.
    ///
    /// - Parameters:
    ///   - preserveCenter: Whether to keep the previous center pixel centered after scaling.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyCurrentZoom(preserveCenter: true)`
    private func applyCurrentZoom(preserveCenter: Bool) {
        let vpSize = scrollView.contentView.bounds.size
        guard vpSize.width > 1, vpSize.height > 1 else {
            onZoomChanged?(zoomStatusText())
            return
        }

        guard let cg = sourceImage else {
            documentView.configure(
                image: nil,
                imageRect: .zero,
                hasTransparency: false,
                canPan: false
            )
            documentView.frame = NSRect(origin: .zero, size: vpSize)
            onZoomChanged?(zoomStatusText())
            return
        }

        let oldDocSize = documentView.frame.size
        let oldVis = scrollView.documentVisibleRect
        let centerFracX: CGFloat = oldDocSize.width > 1 ? oldVis.midX / oldDocSize.width : 0.5
        let centerFracY: CGFloat = oldDocSize.height > 1 ? oldVis.midY / oldDocSize.height : 0.5

        let scale = effectiveScale()
        let scaledW = max(1.0, (CGFloat(cg.width) * scale).rounded())
        let scaledH = max(1.0, (CGFloat(cg.height) * scale).rounded())

        let docW = max(vpSize.width, scaledW + padding * 2.0)
        let docH = max(vpSize.height, scaledH + padding * 2.0)
        let imgX = ((docW - scaledW) * 0.5).rounded()
        let imgY = ((docH - scaledH) * 0.5).rounded()
        let canPan = docW > vpSize.width + 1.0 || docH > vpSize.height + 1.0

        documentView.frame = NSRect(x: 0, y: 0, width: docW, height: docH)
        documentView.configure(
            image: cg,
            imageRect: NSRect(x: imgX, y: imgY, width: scaledW, height: scaledH),
            hasTransparency: hasTransparency,
            canPan: canPan
        )

        if preserveCenter && canPan {
            let targetX = max(0, min(docW - vpSize.width, centerFracX * docW - vpSize.width * 0.5))
            let targetY = max(0, min(docH - vpSize.height, centerFracY * docH - vpSize.height * 0.5))
            scrollView.contentView.scroll(to: NSPoint(x: targetX, y: targetY))
            scrollView.reflectScrolledClipView(scrollView.contentView)
        } else if !canPan {
            scrollView.contentView.scroll(to: .zero)
            scrollView.reflectScrolledClipView(scrollView.contentView)
        }

        onZoomChanged?(zoomStatusText())
    }
}

/// Keyboard zoom actions dispatched by `StitchPreviewScrollView`.
private enum StitchZoomCommand {
    case zoomIn
    case zoomOut
    case zoomFit
    case zoomActual
}

/// Custom `NSScrollView` forwarding trackpad pinch, `⌘`/`⌥` + scroll-wheel, and `⌘+`/`⌘-`/`⌘0`/`⌘1` zoom shortcuts.
@MainActor
private final class StitchPreviewScrollView: NSScrollView {
    var onMagnifyDelta: ((CGFloat) -> Void)?
    var onZoomCommand: ((StitchZoomCommand) -> Void)?

    /// Handles `⌘+`/`⌘=` (zoom in), `⌘-` (zoom out), `⌘0` (Fit thumbnail), and `⌘1` (100% actual size)
    /// whenever a text field is not actively editing.
    ///
    /// - Parameters:
    ///   - event: Incoming key equivalent event.
    /// - Returns: `true` if a preview zoom shortcut matched.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func performKeyEquivalent(with event: NSEvent) -> Bool {
        if window?.firstResponder is NSText {
            return super.performKeyEquivalent(with: event)
        }
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        guard mods == .command || mods == [.command, .shift] else {
            return super.performKeyEquivalent(with: event)
        }
        switch event.charactersIgnoringModifiers {
        case "+", "=":
            onZoomCommand?(.zoomIn)
            return true
        case "-":
            onZoomCommand?(.zoomOut)
            return true
        case "0":
            onZoomCommand?(.zoomFit)
            return true
        case "1":
            onZoomCommand?(.zoomActual)
            return true
        default:
            return super.performKeyEquivalent(with: event)
        }
    }

    /// Intercepts trackpad pinch-to-zoom events cleanly.
    ///
    /// - Parameters:
    ///   - event: AppKit magnification event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func magnify(with event: NSEvent) {
        let factor = max(0.5, min(2.0, 1.0 + event.magnification))
        onMagnifyDelta?(factor)
    }

    /// Intercepts `⌘` or `⌥` + scroll wheel as zoom while preserving normal wheel scrolling for panning.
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
                onMagnifyDelta?(step)
            }
            return
        }
        super.scrollWheel(with: event)
    }
}

/// Flipped document canvas drawing the scaled stitched preview, optional checkerboard backdrop, and drag-panning.
@MainActor
private final class StitchPreviewDocumentView: NSView {
    private var cgImage: CGImage?
    private var imageRect: NSRect = .zero
    private var hasTransparency: Bool = false
    private var canPan: Bool = false
    private var isPanning: Bool = false
    private var panLastWindowPoint: NSPoint = .zero

    /// Uses top-left flipped coordinates so vertical scroll begins cleanly at the top of long stitched images.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var isFlipped: Bool { true }

    /// Updates rendered image metadata and schedules redraw.
    ///
    /// - Parameters:
    ///   - image: Full-resolution `CGImage` to draw at `imageRect`.
    ///   - imageRect: Destination rectangle in document coordinates.
    ///   - hasTransparency: Whether to render a checkerboard pattern beneath the image.
    ///   - canPan: Whether drag-to-pan cursor & gestures are active.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called by `StitchPreviewView.applyCurrentZoom`.
    func configure(image: CGImage?, imageRect: NSRect, hasTransparency: Bool, canPan: Bool) {
        self.cgImage = image
        self.imageRect = imageRect
        self.hasTransparency = hasTransparency
        self.canPan = canPan
        window?.invalidateCursorRects(for: self)
        needsDisplay = true
    }

    /// Shows an open-hand cursor when the zoomed preview can be dragged to pan.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func resetCursorRects() {
        super.resetCursorRects()
        if canPan {
            addCursorRect(bounds, cursor: isPanning ? .closedHand : .openHand)
        }
    }

    /// Renders the studio background, checkerboard transparency grid, crisp scaled image, and subtle border.
    ///
    /// - Parameters:
    ///   - dirtyRect: Dirty region requested by AppKit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        NSColor(white: 0.14, alpha: 1.0).setFill()
        dirtyRect.fill()

        guard let cg = cgImage, imageRect.width > 0, imageRect.height > 0 else { return }
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }

        if hasTransparency {
            drawCheckerboard(in: imageRect, ctx: ctx)
        }

        ctx.saveGState()
        ctx.interpolationQuality = .high
        // Undo flipped view transform locally so `CGContext.draw` draws the image upright
        ctx.translateBy(x: imageRect.minX, y: imageRect.maxY)
        ctx.scaleBy(x: 1.0, y: -1.0)
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: imageRect.width, height: imageRect.height))
        ctx.restoreGState()

        NSColor(white: 0.36, alpha: 0.85).setStroke()
        let borderPath = NSBezierPath(rect: imageRect.insetBy(dx: -0.5, dy: -0.5))
        borderPath.lineWidth = 1.0
        borderPath.stroke()
    }

    /// Begins drag-to-pan when the zoomed stitched preview extends beyond the viewport.
    ///
    /// - Parameters:
    ///   - event: Mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        guard canPan else {
            super.mouseDown(with: event)
            return
        }
        isPanning = true
        panLastWindowPoint = event.locationInWindow
        NSCursor.closedHand.push()
    }

    /// Scrolls the enclosing `NSScrollView` smoothly while dragging the zoomed preview.
    ///
    /// - Parameters:
    ///   - event: Mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        guard isPanning, let scroll = enclosingScrollView else {
            super.mouseDragged(with: event)
            return
        }
        let cur = event.locationInWindow
        let dx = cur.x - panLastWindowPoint.x
        let dy = cur.y - panLastWindowPoint.y
        panLastWindowPoint = cur

        let clip = scroll.contentView
        let vis = clip.bounds
        let maxX = max(0, bounds.width - vis.width)
        let maxY = max(0, bounds.height - vis.height)
        // Window Y increases upward while flipped document Y increases downward
        let nextX = max(0, min(maxX, vis.origin.x - dx))
        let nextY = max(0, min(maxY, vis.origin.y + dy))
        clip.scroll(to: NSPoint(x: nextX, y: nextY))
        scroll.reflectScrolledClipView(clip)
    }

    /// Ends drag-to-pan and restores cursor state.
    ///
    /// - Parameters:
    ///   - event: Mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if isPanning {
            isPanning = false
            NSCursor.pop()
            window?.invalidateCursorRects(for: self)
        } else {
            super.mouseUp(with: event)
        }
    }

    /// Draws an alternating light/dark checkerboard behind transparent stitched outputs.
    ///
    /// - Parameters:
    ///   - rect: Image bounds in document coordinates.
    ///   - ctx: Active CoreGraphics context.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `draw(_:)`.
    private func drawCheckerboard(in rect: NSRect, ctx: CGContext) {
        let cell: CGFloat = 10.0
        ctx.saveGState()
        ctx.clip(to: rect)
        let light = NSColor(white: 0.85, alpha: 1.0).cgColor
        let dark = NSColor(white: 0.72, alpha: 1.0).cgColor
        let cols = Int(ceil(rect.width / cell))
        let rows = Int(ceil(rect.height / cell))
        for r in 0..<rows {
            for c in 0..<cols {
                ctx.setFillColor((r + c).isMultiple(of: 2) ? light : dark)
                let tile = CGRect(
                    x: rect.minX + CGFloat(c) * cell,
                    y: rect.minY + CGFloat(r) * cell,
                    width: cell,
                    height: cell
                )
                ctx.fill(tile)
            }
        }
        ctx.restoreGState()
    }
}
