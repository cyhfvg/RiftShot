import AppKit
import CoreGraphics
import Foundation

/// Per-panel tab state held inside the single shared macOS `EditorWindowController`.
@MainActor
final class EditorTabItem {
    let id: UUID
    var title: String
    let session: AnnotationSessionBridge
    var selectedAnnotationID: UInt64?
    var extraSelectedIDs: [UInt64] = []
    var scrollOrigin: NSPoint = .zero
    /// Saved canvas magnification. `1` is 100%.
    var magnification: CGFloat = 1
    var cachedCGImage: CGImage?
    /// True after an annotation edit that has not been saved.
    var isDirty = false
    /// Beautify frame configuration remembered per tab (`nil` disables beautified output).
    var beautifyConfig: BeautifyConfigDTO?
    /// Last beautify drawer height so reopening the drawer restores the previous size.
    var beautifyDrawerHeight: CGFloat = 132

    /// Creates a new editor panel tab backed by an independent `AnnotationSessionBridge`.
    ///
    /// - Parameters:
    ///   - title: Display caption shown in the tab strip (e.g. `"Capture #1"` or filename).
    ///   - session: Independent Rust annotation session with 50-step Undo/Redo history.
    /// - Returns: Initialized `EditorTabItem`.
    /// - Throws: Never.
    /// - Example: `let tab = EditorTabItem(title: "Capture #1", session: session)`
    init(title: String, session: AnnotationSessionBridge) {
        self.id = UUID()
        self.title = title
        self.session = session
    }
}

/// Light Parchment (`#f5f5f7`) horizontal panel tab strip (`44px` height, `1px #e0e0e0` bottom hairline)
/// pinned to the top edge of the single macOS Editor window. Drag a tab horizontally to change its order.
@MainActor
final class EditorTabBarView: NSView {
    var onSelectTab: ((UUID) -> Void)?
    var onCloseTab: ((UUID) -> Void)?
    var onMoveTab: ((UUID, Int) -> Void)?

    private var modelTabs: [EditorTabItem] = []
    private var modelActiveTabID: UUID?

    private let scrollView = NSScrollView()
    private let stackView = NSStackView()

    /// Initializes the light Parchment tab bar with horizontal overflow scrolling.
    ///
    /// - Parameters:
    ///   - frameRect: Initial frame rectangle.
    /// - Returns: Initialized `EditorTabBarView`.
    /// - Throws: Never.
    /// - Example: `let tabBar = EditorTabBarView()`
    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setupView()
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(...)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Rebuilds visible tab pills matching the current ordered list of `tabs` and `activeTabID`.
    ///
    /// - Parameters:
    ///   - tabs: Ordered open editor panel tabs.
    ///   - activeTabID: Currently active tab identifier.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `tabBar.reload(tabs: tabs, activeTabID: activeTabID)`
    func reload(tabs: [EditorTabItem], activeTabID: UUID?) {
        modelTabs = tabs
        modelActiveTabID = activeTabID
        for view in stackView.arrangedSubviews {
            stackView.removeArrangedSubview(view)
            view.removeFromSuperview()
        }

        var activePill: NSView?
        for tab in tabs {
            let isSelected = tab.id == activeTabID
            let pill = EditorTabPillView(
                tabID: tab.id,
                title: tab.title,
                tooltip: "\(tab.title) — \(tab.session.width) × \(tab.session.height) px",
                isSelected: isSelected,
                onSelect: { [weak self] id in self?.onSelectTab?(id) },
                onClose: { [weak self] id in self?.onCloseTab?(id) },
                onDrag: { [weak self] id, event in
                    self?.trackTabDrag(tabID: id, startEvent: event)
                }
            )
            stackView.addArrangedSubview(pill)
            if isSelected {
                activePill = pill
            }
        }

        layoutSubtreeIfNeeded()
        if let activePill {
            stackView.scrollToVisible(activePill.frame.insetBy(dx: -8, dy: 0))
        }
    }

    /// Tracks a horizontal tab drag, live-reordering pills, then commits or cancels.
    ///
    /// - Parameters:
    ///   - tabID: Identifier of the grabbed tab.
    ///   - startEvent: `mouseDown` event that began the gesture.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `EditorTabPillView.mouseDown`.
    private func trackTabDrag(tabID: UUID, startEvent: NSEvent) {
        guard let window,
              let pill = stackView.arrangedSubviews.first(where: { ($0 as? EditorTabPillView)?.tabID == tabID })
        else {
            return
        }
        let startX = startEvent.locationInWindow.x
        var dragged = false
        var cancelled = false
        var latestIndex = stackView.arrangedSubviews.firstIndex(of: pill) ?? 0
        let mask: NSEvent.EventTypeMask = [.leftMouseDragged, .leftMouseUp, .keyDown]

        while let event = window.nextEvent(matching: mask, until: .distantFuture, inMode: .default, dequeue: true) {
            if event.type == .keyDown && event.keyCode == 53 {
                cancelled = true
                break
            }
            if event.type == .leftMouseUp {
                break
            }
            if event.type != .leftMouseDragged {
                continue
            }
            let dx = event.locationInWindow.x - startX
            if !dragged && abs(dx) < 4 {
                continue
            }
            if !dragged {
                applyApplePressScale(to: pill, pressed: false)
            }
            dragged = true
            NSCursor.closedHand.set()
            let mouseX = stackView.convert(event.locationInWindow, from: nil).x
            let dest = destinationIndex(mouseX: mouseX, pill: pill)
            if dest != latestIndex {
                moveArranged(pill, to: dest)
                latestIndex = stackView.arrangedSubviews.firstIndex(of: pill) ?? dest
                window.displayIfNeeded()
            }
            autoscrollTabs(with: event)
        }

        NSCursor.pointingHand.set()
        if cancelled {
            reload(tabs: modelTabs, activeTabID: modelActiveTabID)
            return
        }
        if dragged {
            onMoveTab?(tabID, latestIndex)
        } else {
            onSelectTab?(tabID)
        }
    }

    /// Computes the arranged-subview index `pill` should occupy for a pointer at `mouseX`.
    ///
    /// - Parameters:
    ///   - mouseX: Pointer X in `stackView` coordinates.
    ///   - pill: The view being dragged.
    /// - Returns: Clamped destination index in the current arranged-subview list.
    /// - Throws: Never.
    /// - Example: `let dest = destinationIndex(mouseX: mouseX, pill: pill)`
    private func destinationIndex(mouseX: CGFloat, pill: NSView) -> Int {
        let views = stackView.arrangedSubviews
        guard let current = views.firstIndex(of: pill) else { return 0 }
        var raw = views.count
        for (index, view) in views.enumerated() {
            if mouseX < view.frame.midX {
                raw = index
                break
            }
        }
        let dest = raw > current ? raw - 1 : raw
        return min(max(dest, 0), max(views.count - 1, 0))
    }

    /// Moves `pill` to arranged index `index` without changing the editor model.
    ///
    /// - Parameters:
    ///   - pill: Tab pill to move.
    ///   - index: Destination arranged-subview index.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `moveArranged(pill, to: dest)`
    private func moveArranged(_ pill: NSView, to index: Int) {
        guard let current = stackView.arrangedSubviews.firstIndex(of: pill), current != index else { return }
        stackView.removeArrangedSubview(pill)
        pill.removeFromSuperview()
        let clamped = min(max(index, 0), stackView.arrangedSubviews.count)
        stackView.insertArrangedSubview(pill, at: clamped)
        layoutSubtreeIfNeeded()
    }

    /// Scrolls the tab strip when the pointer sits near either visible edge during a drag.
    ///
    /// - Parameters:
    ///   - event: Current drag event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `autoscrollTabs(with: event)`
    private func autoscrollTabs(with event: NSEvent) {
        let clip = scrollView.contentView
        let local = clip.convert(event.locationInWindow, from: nil)
        let margin: CGFloat = 28
        var origin = clip.bounds.origin
        let maxOriginX = max(0, stackView.frame.width - clip.bounds.width)
        if local.x < margin {
            origin.x = max(0, origin.x - 16)
        } else if local.x > clip.bounds.width - margin {
            origin.x = min(maxOriginX, origin.x + 16)
        } else {
            return
        }
        guard origin.x != clip.bounds.origin.x else { return }
        clip.scroll(to: origin)
        scrollView.reflectScrolledClipView(clip)
    }


    /// Configures the light Parchment (`#f5f5f7`) tab strip at exact `44px` height with a `1px #e0e0e0` bottom hairline.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init(frame:)`.
    private func setupView() {
        wantsLayer = true
        layer?.backgroundColor = DesignColors.canvasParchment.cgColor

        stackView.orientation = .horizontal
        stackView.alignment = .centerY
        stackView.spacing = DesignSpacing.xs
        stackView.edgeInsets = NSEdgeInsets(top: 7, left: 12, bottom: 7, right: 12)
        stackView.translatesAutoresizingMaskIntoConstraints = false

        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasHorizontalScroller = false
        scrollView.hasVerticalScroller = false
        scrollView.documentView = stackView

        let bottomHairline = AppleHairlineView(color: DesignColors.hairline)

        addSubview(scrollView)
        addSubview(bottomHairline)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 44),

            scrollView.topAnchor.constraint(equalTo: topAnchor),
            scrollView.leadingAnchor.constraint(equalTo: leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomHairline.topAnchor),

            stackView.heightAnchor.constraint(equalTo: scrollView.heightAnchor),

            bottomHairline.leadingAnchor.constraint(equalTo: leadingAnchor),
            bottomHairline.trailingAnchor.constraint(equalTo: trailingAnchor),
            bottomHairline.bottomAnchor.constraint(equalTo: bottomAnchor),
            bottomHairline.heightAnchor.constraint(equalToConstant: 1),
        ])
    }
}

/// Full-pill clickable tab inside the light Parchment `EditorTabBarView` (`#0066cc` active / `#ffffff` + `1px #e0e0e0` inactive).
@MainActor
private final class EditorTabPillView: NSView {
    fileprivate let tabID: UUID
    private let isSelectedTab: Bool
    private let onSelect: (UUID) -> Void
    private let onClose: (UUID) -> Void
    private let onDrag: (UUID, NSEvent) -> Void
    private let closeButton: NSButton
    private var isKeyboardFocused: Bool = false

    /// Constructs a full-pill tab representing one open Editor panel tab.
    ///
    /// - Parameters:
    ///   - tabID: Tab unique identifier.
    ///   - title: Display caption.
    ///   - tooltip: Hover tooltip showing title and pixel dimensions.
    ///   - isSelected: Whether this tab is currently active.
    ///   - onSelect: Keyboard activation callback.
    ///   - onClose: Close callback.
    ///   - onDrag: `mouseDown` callback. The tab bar distinguishes a click from a horizontal drag.
    /// - Returns: Configured `EditorTabPillView`.
    /// - Throws: Never.
    /// - Example: `EditorTabPillView(tabID: id, title: "Capture #1", ...)`
    init(
        tabID: UUID,
        title: String,
        tooltip: String,
        isSelected: Bool,
        onSelect: @escaping (UUID) -> Void,
        onClose: @escaping (UUID) -> Void,
        onDrag: @escaping (UUID, NSEvent) -> Void
    ) {
        self.tabID = tabID
        self.isSelectedTab = isSelected
        self.onSelect = onSelect
        self.onClose = onClose
        self.onDrag = onDrag
        let closeBtn = NSButton()
        self.closeButton = closeBtn
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.masksToBounds = false
        toolTip = tooltip
        setAccessibilityRole(.radioButton)
        setAccessibilityLabel(title)

        let pillH: CGFloat = 28.0
        layer?.cornerRadius = DesignRadius.pillRadius(forHeight: pillH)
        layer?.backgroundColor = (isSelected ? DesignColors.primary : DesignColors.canvas).cgColor
        updateBorderRing()

        let titleStyle: DesignTextStyle = isSelected ? .captionStrong : .navLink
        let fgColor: NSColor = isSelected ? DesignColors.onPrimary : DesignColors.inkMuted80
        let titleBtn = NSButton()
        titleBtn.isBordered = false
        titleBtn.refusesFirstResponder = true
        titleBtn.attributedTitle = titleStyle.attributed(title, color: fgColor)
        titleBtn.lineBreakMode = .byTruncatingTail
        titleBtn.translatesAutoresizingMaskIntoConstraints = false

        closeBtn.isBordered = false
        closeBtn.target = self
        closeBtn.action = #selector(closeClicked)
        closeBtn.refusesFirstResponder = true
        closeBtn.attributedTitle = DesignTextStyle.captionStrong.attributed(
            "×",
            color: isSelected ? DesignColors.onPrimary.withAlphaComponent(0.9) : DesignColors.inkMuted48
        )
        closeBtn.translatesAutoresizingMaskIntoConstraints = false

        addSubview(titleBtn)
        addSubview(closeBtn)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: pillH),
            widthAnchor.constraint(lessThanOrEqualToConstant: 224),

            titleBtn.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 12),
            titleBtn.centerYAnchor.constraint(equalTo: centerYAnchor),

            closeBtn.leadingAnchor.constraint(equalTo: titleBtn.trailingAnchor, constant: 6),
            closeBtn.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -8),
            closeBtn.centerYAnchor.constraint(equalTo: centerYAnchor),
            closeBtn.widthAnchor.constraint(equalToConstant: 16),
            closeBtn.heightAnchor.constraint(equalToConstant: 16),
        ])
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(...)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Routes the close button to itself and the rest of the pill to the drag/click handler.
    ///
    /// - Parameters:
    ///   - point: Hit point in the superview's coordinate space.
    /// - Returns: The close button, this pill, or `nil` when `point` is outside `bounds`.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func hitTest(_ point: NSPoint) -> NSView? {
        let local = convert(point, from: superview)
        guard bounds.contains(local) else { return nil }
        if closeButton.frame.contains(local) {
            return closeButton
        }
        return self
    }

    /// Shows pointing-hand cursor over clickable tab pills.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func resetCursorRects() {
        super.resetCursorRects()
        addCursorRect(bounds, cursor: .pointingHand)
    }

    /// Participates in keyboard Tab focus traversal.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit key-view loop.
    override var acceptsFirstResponder: Bool { true }

    /// Applies `2px #0071e3` (`primary-focus`) focus ring on keyboard focus acquisition.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if focus was accepted.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func becomeFirstResponder() -> Bool {
        isKeyboardFocused = true
        updateBorderRing()
        return super.becomeFirstResponder()
    }

    /// Restores idle border appearance on keyboard focus loss.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if focus was resigned.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func resignFirstResponder() -> Bool {
        isKeyboardFocused = false
        updateBorderRing()
        return super.resignFirstResponder()
    }

    /// Activates the tab when `Space` or `Return` is pressed while focused.
    ///
    /// - Parameters:
    ///   - event: Incoming keyboard event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit responder chain.
    override func keyDown(with event: NSEvent) {
        if event.keyCode == 49 || event.keyCode == 36 {
            applyApplePressScale(to: self, pressed: true)
            onSelect(tabID)
            applyApplePressScale(to: self, pressed: false)
            return
        }
        super.keyDown(with: event)
    }

    /// Synchronizes pill border width and color with selection and keyboard focus states.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateBorderRing()`
    private func updateBorderRing() {
        if isKeyboardFocused {
            layer?.borderWidth = 2.0
            layer?.borderColor = DesignColors.primaryFocus.cgColor
        } else if isSelectedTab {
            layer?.borderWidth = 0.0
            layer?.borderColor = nil
        } else {
            layer?.borderWidth = 1.0
            layer?.borderColor = DesignColors.hairline.cgColor
        }
    }

    /// Starts a click-or-drag gesture for this tab with `scale(0.95)` press feedback.
    ///
    /// - Parameters:
    ///   - event: Mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        applyApplePressScale(to: self, pressed: true)
        CATransaction.flush()
        onDrag(tabID, event)
        applyApplePressScale(to: self, pressed: false)
    }

    /// Invokes `onClose` when the tab's `×` close button is clicked.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `closeButton`.
    @objc private func closeClicked() {
        onClose(tabID)
    }
}

/// Zoom command sent from the editor canvas to the window controller.
enum EditorCanvasZoomCommand {
    /// Multiply the current magnification. The point is in window coordinates, or `nil` to use the center.
    case multiply(CGFloat, NSPoint?)
    /// Fit the screenshot inside the viewport at or below 100%.
    case fit
    /// Reset magnification to 100%.
    case actual
}

/// View-space FastStone-style selection outline for a selected annotation.
enum CanvasSelectionOutline {
    /// Padded axis-aligned bounding rectangle in `EditorCanvasView` coordinates.
    case rect(NSRect)
    /// Two-point segment in `EditorCanvasView` coordinates (used for `Line` and `Arrow`).
    case line(NSPoint, NSPoint)
}

/// Interactive flipped `NSView` rendering the screenshot artifact on a `#f5f5f7` (`canvas-parchment`)
/// studio mat with the ONE signature `DESIGN.md` product drop-shadow (`rgba(0,0,0,0.22) 3px 5px 30px`),
/// FastStone-style black dashed selection indicators, and a feathered circular brush indicator for Eraser.
@MainActor
final class EditorCanvasView: NSView, NSDraggingSource {
    /// Generous gallery whitespace pedestal framing the screenshot so the product shadow breathes cleanly.
    /// Gallery pedestal padding in points (shared with `EditorView` for selection highlight outlines).
    static let pedestalPadding: CGFloat = 28.0

    var displayImage: CGImage?
    var activeTool: EditorTool = .arrow {
        didSet {
            guard oldValue != activeTool else { return }
            if activeTool == .eraser, let win = window {
                let local = convert(win.mouseLocationOutsideOfEventStream, from: nil)
                let pad = Self.pedestalPadding
                updateHoverEraserPoint(CGPoint(x: local.x - pad, y: local.y - pad))
            } else {
                updateHoverEraserPoint(nil)
            }
            needsDisplay = true
        }
    }
    /// Eraser circular nib diameter in image pixels, synced with toolbar stroke size.
    var eraserNibDiameter: CGFloat = CoreBridge.eraserNibDiameter(for: 3.0) {
        didSet {
            guard abs(oldValue - eraserNibDiameter) > 0.01 else { return }
            if let pt = hoverImagePoint {
                let maxDiam = max(oldValue, eraserNibDiameter)
                invalidateEraserCircle(at: pt, diameter: maxDiam)
            }
        }
    }
    /// View-space FastStone-style selection outlines for selected annotations.
    var selectedOutlines: [CanvasSelectionOutline] = []

    var onToolGestureFinished: (([CGPoint]) -> Void)?
    var onSelectHitTest: ((CGPoint) -> Bool)?
    var onMoveSelected: ((CGFloat, CGFloat) -> Void)?
    var onBeginSelectionDrag: (() -> Void)?
    var onEndSelectionDrag: (() -> Void)?
    var onResizeSelected: ((String, CGFloat, CGFloat) -> Void)?
    var onDoubleClick: (() -> Void)?
    var onMarqueeSelect: ((NSRect) -> Void)?
    var onExportDragFile: (() -> URL?)?
    var onUndoShortcut: (() -> Void)?
    var onRedoShortcut: (() -> Void)?
    var onDeleteShortcut: (() -> Void)?
    var onCopyShortcut: (() -> Void)?
    var onSaveShortcut: (() -> Void)?
    var onSendToStitchShortcut: (() -> Void)?
    var onCloseTabShortcut: (() -> Void)?
    var onRotateShortcut: (() -> Void)?
    var onFlipShortcut: (() -> Void)?
    var onZoomCommand: ((EditorCanvasZoomCommand) -> Void)?

    private var spacePan = false
    private var handPanning = false
    private var panAnchor = NSPoint.zero

    private var imageSize: NSSize
    private var strokePoints: [CGPoint] = []
    private var draggingSelection: Bool = false
    private var lastSelectDragPt: CGPoint = .zero
    private var resizingHandle: String?
    private var lastResizeDragPt: CGPoint = .zero
    private var marqueeStart: CGPoint?
    private var marqueeRect: NSRect?
    private var fileDragArmed = false
    private var fileDragOrigin: CGPoint = .zero
    private var hoverTrackingArea: NSTrackingArea?
    private var hoverImagePoint: CGPoint?
    /// CoreGraphics-owned bitmap. `makeImage()` snapshots are copy-on-write, so released frames never dangle.
    private var bitmapContext: CGContext?
    /// True after a drag patch owns the bitmap context. Tab switches must refresh the cached image first.
    var hasLivePixels: Bool { bitmapContext != nil }

    /// Creates a canvas view sized to the pixel dimensions of the screenshot plus gallery pedestal padding.
    ///
    /// - Parameters:
    ///   - imageWidth: Screenshot width in pixels.
    ///   - imageHeight: Screenshot height in pixels.
    /// - Returns: Initialized `EditorCanvasView`.
    /// - Throws: Never.
    /// - Example: `EditorCanvasView(imageWidth: 800, imageHeight: 600)`
    init(imageWidth: Int, imageHeight: Int) {
        let w = CGFloat(max(1, imageWidth))
        let h = CGFloat(max(1, imageHeight))
        self.imageSize = NSSize(width: w, height: h)
        let pad = Self.pedestalPadding
        super.init(frame: NSRect(x: 0, y: 0, width: w + pad * 2, height: h + pad * 2))
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(...)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    deinit {
        displayImage = nil
        bitmapContext = nil
    }

    /// Updates displayed bitmap and canvas frame dimensions cleanly when switching between panel tabs.
    ///
    /// - Parameters:
    ///   - image: Composited `CGImage` for the active tab.
    ///   - width: Image width in pixels.
    ///   - height: Image height in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `canvasView.setImage(cg, width: 1200, height: 800)`
    func setImage(_ image: CGImage?, width: Int, height: Int) {
        displayImage = nil
        bitmapContext = nil
        strokePoints.removeAll()
        draggingSelection = false
        displayImage = image
        let w = CGFloat(max(1, width))
        let h = CGFloat(max(1, height))
        imageSize = NSSize(width: w, height: h)
        let pad = Self.pedestalPadding
        frame = NSRect(x: 0, y: 0, width: w + pad * 2, height: h + pad * 2)
        needsDisplay = true
    }
    /// Copies a dirty straight-RGBA rectangle into the CoreGraphics bitmap and redraws only that view rect.
    ///
    /// Straight RGBA8 is wrapped in a `CFData`-backed `CGImage`, then drawn into a premultiplied context.
    /// `makeImage()` returns a copy-on-write snapshot, so AppKit may keep the previous frame safely.
    ///
    /// - Parameters:
    ///   - x: Left edge in image pixels (top-left origin).
    ///   - y: Top edge in image pixels.
    ///   - width: Patch width in pixels.
    ///   - height: Patch height in pixels.
    ///   - rgba: Tightly packed straight RGBA8, `width * height * 4` bytes.
    /// - Returns: `false` when the bitmap context could not be created or the patch is out of range.
    /// - Throws: Never.
    /// - Example: `canvasView.patchImage(x: 10, y: 12, width: 40, height: 24, rgba: patch.rgba)`
    @discardableResult
    func patchImage(x: Int, y: Int, width: Int, height: Int, rgba: Data) -> Bool {
        if bitmapContext == nil, let cg = displayImage {
            bitmapContext = rebuildBitmapContext(from: cg)
        }
        guard let ctx = bitmapContext, width > 0, height > 0 else { return false }
        let canvasW = ctx.width
        let canvasH = ctx.height
        guard x >= 0, y >= 0, x + width <= canvasW, y + height <= canvasH else { return false }
        guard rgba.count == width * height * 4 else { return false }
        guard let patch = straightRGBAImage(rgba: rgba, width: width, height: height) else { return false }
        let dest = CGRect(
            x: CGFloat(x),
            y: CGFloat(canvasH - y - height),
            width: CGFloat(width),
            height: CGFloat(height)
        )
        ctx.saveGState()
        ctx.interpolationQuality = .none
        ctx.setBlendMode(.copy)
        ctx.clear(dest)
        ctx.draw(patch, in: dest)
        ctx.restoreGState()
        guard let image = ctx.makeImage() else { return false }
        displayImage = image
        let pad = Self.pedestalPadding
        setNeedsDisplay(
            NSRect(
                x: pad + CGFloat(x) - 2,
                y: pad + CGFloat(y) - 2,
                width: CGFloat(width) + 4,
                height: CGFloat(height) + 4
            )
        )
        return true
    }

    /// Creates or recreates the CoreGraphics-managed RGBA bitmap context for incremental patch updates.
    ///
    /// - Parameters:
    ///   - cg: Source `CGImage` drawn into the fresh bitmap context.
    /// - Returns: Initialized `CGContext`, or `nil` when dimensions are invalid.
    /// - Throws: Never.
    /// - Example: `let ctx = rebuildBitmapContext(from: image)`
    private func rebuildBitmapContext(from cg: CGImage) -> CGContext? {
        let w = cg.width
        let h = cg.height
        guard w > 0, h > 0 else { return nil }
        guard let ctx = CGContext(
            data: nil,
            width: w,
            height: h,
            bitsPerComponent: 8,
            bytesPerRow: w * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        ) else {
            return nil
        }
        ctx.interpolationQuality = .none
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: CGFloat(w), height: CGFloat(h)))
        return ctx
    }

    /// Wraps a straight RGBA8 buffer in a `CGImage` whose bytes are owned by `CFData`.
    ///
    /// - Parameters:
    ///   - rgba: Tightly packed straight RGBA8.
    ///   - width: Image width in pixels.
    ///   - height: Image height in pixels.
    /// - Returns: `CGImage` using `kCGImageAlphaLast`, or `nil` when the provider cannot be created.
    /// - Throws: Never.
    /// - Example: `let patch = straightRGBAImage(rgba: rgba, width: 8, height: 8)`
    private func straightRGBAImage(rgba: Data, width: Int, height: Int) -> CGImage? {
        guard width > 0, height > 0, rgba.count == width * height * 4 else { return nil }
        guard let provider = CGDataProvider(data: rgba as CFData) else { return nil }
        return CGImage(
            width: width,
            height: height,
            bitsPerComponent: 8,
            bitsPerPixel: 32,
            bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        )
    }

    /// Uses top-left origin coordinates matching `riftshot-core` image pixels.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var isFlipped: Bool { true }

    /// Accepts customizable keyboard shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var acceptsFirstResponder: Bool { true }

    /// Draws the `#f5f5f7` Parchment canvas background, signature product drop-shadow under the screenshot,
    /// crisp composited bitmap, and `#0066cc` live rubber-band gesture preview.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw rectangle.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        DesignColors.canvasParchment.setFill()
        dirtyRect.fill()

        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let pad = Self.pedestalPadding
        let imgRect = NSRect(x: pad, y: pad, width: imageSize.width, height: imageSize.height)

        if let cg = displayImage {
            // Single signature `DESIGN.md` product drop-shadow (`rgba(0,0,0,0.22) 3px 5px 30px`)
            ctx.saveGState()
            DesignShadow.applyProductShadow(in: ctx, isFlipped: true)
            ctx.setFillColor(DesignColors.canvas.cgColor)
            ctx.fill(imgRect)
            ctx.restoreGState()

            ctx.saveGState()
            ctx.translateBy(x: imgRect.minX, y: imgRect.maxY)
            ctx.scaleBy(x: 1, y: -1)
            ctx.draw(cg, in: CGRect(x: 0, y: 0, width: imgRect.width, height: imgRect.height))
            ctx.restoreGState()
        }

        let invMag = 1.0 / max(enclosingScrollView?.magnification ?? 1.0, 0.1)
        if let marquee = marqueeRect {
            DesignColors.primary.setStroke()
            let path = NSBezierPath(rect: marquee.offsetBy(dx: Self.pedestalPadding, dy: Self.pedestalPadding))
            path.lineWidth = 1.5 * invMag
            path.stroke()
        }

        if activeTool == .select, !selectedOutlines.isEmpty {
            drawSelectionHighlight(in: ctx, invMag: invMag)
        }

        if strokePoints.count >= 2, let first = strokePoints.first, let last = strokePoints.last {
            let p0 = NSPoint(x: first.x + pad, y: first.y + pad)
            let p1 = NSPoint(x: last.x + pad, y: last.y + pad)
            if activeTool == .eraser {
                drawEraserStrokePreview(in: ctx, pad: pad)
            } else {
                DesignColors.primary.setStroke()
                let path = NSBezierPath()
                path.lineWidth = 1.5 * invMag
                let dash: [CGFloat] = [5 * invMag, 3 * invMag]
                path.setLineDash(dash, count: 2, phase: 0)
                switch activeTool {
                case .highlighter, .mosaicBrush, .blurBrush, .pen, .eraser:
                    path.move(to: p0)
                    for p in strokePoints.dropFirst() {
                        path.line(to: NSPoint(x: p.x + pad, y: p.y + pad))
                    }
                case .line:
                    path.move(to: p0)
                    path.line(to: p1)
                case .arrow:
                    let dx = p1.x - p0.x
                    let dy = p1.y - p0.y
                    let len = hypot(dx, dy)
                    if len > 0.01 {
                        let ux = dx / len
                        let uy = dy / len
                        let head = min(14.0, len * 0.4)
                        let base = NSPoint(x: p1.x - ux * head, y: p1.y - uy * head)
                        path.move(to: p0)
                        path.line(to: p1)
                        path.move(to: p1)
                        path.line(to: NSPoint(x: base.x - uy * head * 0.35, y: base.y + ux * head * 0.35))
                        path.move(to: p1)
                        path.line(to: NSPoint(x: base.x + uy * head * 0.35, y: base.y - ux * head * 0.35))
                    }
                case .ellipse:
                    path.appendOval(in: rect(p0, p1))
                case .roundedRect:
                    path.appendRoundedRect(rect(p0, p1), xRadius: 6, yRadius: 6)
                case .mosaicRect:
                    let r = rect(p0, p1)
                    path.appendRect(r)
                    let step = max(8, eraserNibDiameter * 0.5)
                    var gx = r.minX + step
                    while gx < r.maxX {
                        path.move(to: NSPoint(x: gx, y: r.minY))
                        path.line(to: NSPoint(x: gx, y: r.maxY))
                        gx += step
                    }
                    var gy = r.minY + step
                    while gy < r.maxY {
                        path.move(to: NSPoint(x: r.minX, y: gy))
                        path.line(to: NSPoint(x: r.maxX, y: gy))
                        gy += step
                    }
                default:
                    path.appendRect(rect(p0, p1))
                }
                path.stroke()
            }
        }

        if activeTool == .eraser, let pt = hoverImagePoint, isNearImage(pt) {
            drawEraserFeatheredCircle(
                in: ctx,
                center: NSPoint(x: pt.x + pad, y: pt.y + pad),
                radius: max(2.0, eraserNibDiameter * 0.5),
                invMag: invMag
            )
        }
    }

    /// Returns the normalized rectangle between two points.
    ///
    /// - Parameters:
    ///   - a: First point.
    ///   - b: Second point.
    /// - Returns: Positive-width, positive-height `NSRect`.
    /// - Throws: Never.
    /// - Example: `let r = rect(p0, p1)`
    private func rect(_ a: NSPoint, _ b: NSPoint) -> NSRect {
        NSRect(
            x: min(a.x, b.x),
            y: min(a.y, b.y),
            width: abs(b.x - a.x),
            height: abs(b.y - a.y)
        )
    }

    /// Draws a faded black dashed selection indicator at `1pt` screen thickness.
    ///
    /// Gaps stay transparent. Rectangular annotations get a dashed box. `Line` and `Arrow` get a
    /// dashed segment along `start -> end`, not a bounding rectangle.
    ///
    /// - Parameters:
    ///   - ctx: Active flipped graphics context.
    ///   - invMag: Inverse scroll-view magnification (`1 / magnification`) keeping strokes `1pt` thick.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `drawSelectionHighlight(in: ctx, invMag: 1.0)`
    private func drawSelectionHighlight(in ctx: CGContext, invMag: CGFloat) {
        let halo = DesignColors.surfaceBlack.withAlphaComponent(0.18).cgColor
        let dashInk = DesignColors.surfaceBlack.withAlphaComponent(0.62).cgColor
        let dashPattern: [CGFloat] = [4.0 * invMag, 3.0 * invMag]

        for outline in selectedOutlines {
            ctx.saveGState()
            ctx.setLineCap(.butt)
            ctx.setLineJoin(.miter)
            ctx.setLineDash(phase: 0, lengths: dashPattern)
            switch outline {
            case let .rect(rect):
                ctx.setLineWidth(2.6 * invMag)
                ctx.setStrokeColor(halo)
                ctx.stroke(rect)
                ctx.setLineWidth(invMag)
                ctx.setStrokeColor(dashInk)
                ctx.stroke(rect)
            case let .line(start, end):
                ctx.setLineWidth(2.6 * invMag)
                ctx.setStrokeColor(halo)
                ctx.strokeLineSegments(between: [start, end])
                ctx.setLineWidth(invMag)
                ctx.setStrokeColor(dashInk)
                ctx.strokeLineSegments(between: [start, end])
            }
            ctx.restoreGState()
        }
        for outline in selectedOutlines {
            for (_, point) in handlePoints(for: outline) {
                let dot = CGRect(x: point.x - 4.0 * invMag, y: point.y - 4.0 * invMag,
                                 width: 8.0 * invMag, height: 8.0 * invMag)
                ctx.setFillColor(NSColor.white.cgColor)
                ctx.fillEllipse(in: dot)
                ctx.setStrokeColor(DesignColors.primary.cgColor)
                ctx.setLineWidth(1.5 * invMag)
                ctx.strokeEllipse(in: dot)
            }
        }
    }

    /// Returns screen-space handle points for one selection outline.
    ///
    /// - Parameters:
    ///   - outline: Selected annotation outline.
    /// - Returns: Handle label and point pairs in image coordinates.
    /// - Throws: Never.
    /// - Example: `for (name, pt) in handlePoints(for: outline) { ... }`
    private func handlePoints(for outline: CanvasSelectionOutline) -> [(String, CGPoint)] {
        switch outline {
        case let .rect(rect):
            let xs = [rect.minX, rect.midX, rect.maxX]
            let ys = [rect.minY, rect.midY, rect.maxY]
            let names = [
                "top_left", "top", "top_right",
                "left", nil, "right",
                "bottom_left", "bottom", "bottom_right",
            ]
            var index = 0
            var result: [(String, CGPoint)] = []
            for (row, y) in ys.enumerated() {
                for (col, x) in xs.enumerated() {
                    if let name = names[row * 3 + col] {
                        result.append((name, CGPoint(x: x, y: y)))
                    }
                    index += 1
                }
            }
            return result
        case let .line(start, end):
            return [("line_start", start), ("line_end", end)]
        }
    }

    /// Returns the handle name under `pt`, if any.
    ///
    /// - Parameters:
    ///   - pt: Query point in image coordinates.
    /// - Returns: Handle label, or `nil`.
    /// - Throws: Never.
    /// - Example: `if let handle = handleHit(at: pt) { ... }`
    private func handleHit(at pt: CGPoint) -> String? {
        let mag = enclosingScrollView?.magnification ?? 1.0
        let radius = 10.0 / max(mag, 0.01)
        for outline in selectedOutlines {
            for (name, point) in handlePoints(for: outline) {
                if abs(pt.x - point.x) <= radius && abs(pt.y - point.y) <= radius {
                    return name
                }
            }
        }
        return nil
    }

    /// Draws a soft translucent capsule trail matching `eraserNibDiameter` while dragging with the Eraser tool.
    ///
    /// - Parameters:
    ///   - ctx: Active flipped graphics context.
    ///   - pad: Gallery pedestal padding in points.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `drawEraserStrokePreview(in: ctx, pad: Self.pedestalPadding)`
    private func drawEraserStrokePreview(in ctx: CGContext, pad: CGFloat) {
        guard let first = strokePoints.first else { return }
        ctx.saveGState()
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        ctx.setLineWidth(max(4.0, eraserNibDiameter))
        ctx.setStrokeColor(DesignColors.canvas.withAlphaComponent(0.48).cgColor)
        ctx.beginPath()
        ctx.move(to: CGPoint(x: first.x + pad, y: first.y + pad))
        for p in strokePoints.dropFirst() {
            ctx.addLine(to: CGPoint(x: p.x + pad, y: p.y + pad))
        }
        ctx.strokePath()
        ctx.restoreGState()
    }

    /// Renders a soft feathered circular brush indicator (`虚化圆形`) showing the exact Eraser nib radius.
    ///
    /// Combines a radial gradient halo with a subtle dual-contrast feathered rim so the brush boundary
    /// remains legible over both pure-white and pure-black screenshot regions.
    ///
    /// - Parameters:
    ///   - ctx: Active flipped graphics context.
    ///   - center: Circle center in view coordinates.
    ///   - radius: Eraser nib radius in image pixels.
    ///   - invMag: Inverse scroll-view magnification keeping outer feather crisp across zoom levels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `drawEraserFeatheredCircle(in: ctx, center: pt, radius: 9.0, invMag: 1.0)`
    private func drawEraserFeatheredCircle(
        in ctx: CGContext,
        center: NSPoint,
        radius: CGFloat,
        invMag: CGFloat
    ) {
        let feather = max(2.2 * invMag, min(6.0 * invMag, radius * 0.35))
        let outerR = radius + feather
        let rimStop = max(0.15, min(0.92, radius / max(outerR, 0.1)))
        let midStop = rimStop * 0.68

        ctx.saveGState()
        let space = CGColorSpaceCreateDeviceRGB()
        let colors = [
            DesignColors.canvas.withAlphaComponent(0.42).cgColor,
            DesignColors.inkMuted48.withAlphaComponent(0.18).cgColor,
            DesignColors.ink.withAlphaComponent(0.34).cgColor,
            DesignColors.ink.withAlphaComponent(0.0).cgColor,
        ] as CFArray
        let locations: [CGFloat] = [0.0, midStop, rimStop, 1.0]
        if let gradient = CGGradient(colorsSpace: space, colors: colors, locations: locations) {
            ctx.drawRadialGradient(
                gradient,
                startCenter: center,
                startRadius: 0,
                endCenter: center,
                endRadius: outerR,
                options: []
            )
        }

        let ringRect = CGRect(
            x: center.x - radius,
            y: center.y - radius,
            width: radius * 2.0,
            height: radius * 2.0
        )
        let innerInset = 0.75 * invMag
        if radius > innerInset * 2.0 {
            ctx.setLineWidth(invMag)
            ctx.setStrokeColor(DesignColors.canvas.withAlphaComponent(0.55).cgColor)
            ctx.strokeEllipse(in: ringRect.insetBy(dx: innerInset, dy: innerInset))
        }
        ctx.setLineWidth(invMag)
        ctx.setStrokeColor(DesignColors.ink.withAlphaComponent(0.42).cgColor)
        ctx.strokeEllipse(in: ringRect)
        ctx.restoreGState()
    }

    /// Returns whether `pt` in image space lies inside or within `12px` of the screenshot bounds.
    ///
    /// - Parameters:
    ///   - pt: Candidate image-space point.
    /// - Returns: `true` if `pt` is over or immediately adjacent to the screenshot.
    /// - Throws: Never.
    /// - Example: `if isNearImage(pt) { ... }`
    private func isNearImage(_ pt: CGPoint) -> Bool {
        pt.x >= -12 && pt.x <= imageSize.width + 12 && pt.y >= -12 && pt.y <= imageSize.height + 12
    }

    /// Marks the view region enclosing an eraser circle at `imagePt` as needing display.
    ///
    /// - Parameters:
    ///   - imagePt: Circle center in image pixels.
    ///   - diameter: Nib diameter in image pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `invalidateEraserCircle(at: pt, diameter: eraserNibDiameter)`
    private func invalidateEraserCircle(at imagePt: CGPoint, diameter: CGFloat) {
        let pad = Self.pedestalPadding
        let invMag = 1.0 / max(enclosingScrollView?.magnification ?? 1.0, 0.1)
        let r = max(2.0, diameter * 0.5) + 8.0 * invMag
        setNeedsDisplay(
            NSRect(
                x: imagePt.x + pad - r,
                y: imagePt.y + pad - r,
                width: r * 2.0,
                height: r * 2.0
            )
        )
    }

    /// Updates the hovered eraser circle position and dirty-invalidates only the previous and new circle bounds.
    ///
    /// - Parameters:
    ///   - nextPoint: New image-space pointer location, or `nil` when leaving the canvas.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateHoverEraserPoint(pt)`
    private func updateHoverEraserPoint(_ nextPoint: CGPoint?) {
        let filtered = nextPoint.flatMap { isNearImage($0) ? $0 : nil }
        if hoverImagePoint == filtered {
            return
        }
        if let prev = hoverImagePoint {
            invalidateEraserCircle(at: prev, diameter: eraserNibDiameter)
        }
        hoverImagePoint = filtered
        if let cur = filtered {
            invalidateEraserCircle(at: cur, diameter: eraserNibDiameter)
        }
    }

    /// Converts an `NSEvent` location into image-space pixel coordinates accounting for gallery pedestal padding.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse event.
    ///   - clampToImage: Clamps coordinates into `0...imageSize` when `true`.
    /// - Returns: Image-space `CGPoint`.
    /// - Throws: Never.
    /// - Example: `let pt = imagePoint(from: event, clampToImage: true)`
    private func imagePoint(from event: NSEvent, clampToImage: Bool) -> CGPoint {
        let local = convert(event.locationInWindow, from: nil)
        let pad = Self.pedestalPadding
        let ix = local.x - pad
        let iy = local.y - pad
        if clampToImage {
            return CGPoint(
                x: max(0, min(imageSize.width, ix)),
                y: max(0, min(imageSize.height, iy))
            )
        }
        return CGPoint(x: ix, y: iy)
    }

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
        if activeTool == .select {
            if let handle = handleHit(at: rawPt) {
                resizingHandle = handle
                lastResizeDragPt = rawPt
                return
            }
            draggingSelection = onSelectHitTest?(rawPt) ?? false
            lastSelectDragPt = rawPt
            if draggingSelection {
                onBeginSelectionDrag?()
            } else if event.modifierFlags.contains(.option) {
                fileDragArmed = true
                fileDragOrigin = rawPt
            } else {
                marqueeStart = rawPt
                marqueeRect = nil
            }
            if event.clickCount == 2 {
                onDoubleClick?()
            }
            return
        }
        guard rawPt.x >= -12, rawPt.x <= imageSize.width + 12,
              rawPt.y >= -12, rawPt.y <= imageSize.height + 12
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
        if activeTool == .eraser {
            let rawPt = imagePoint(from: event, clampToImage: false)
            updateHoverEraserPoint(rawPt)
        }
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
        if activeTool == .select {
            let pt = imagePoint(from: event, clampToImage: false)
            if let handle = resizingHandle {
                let dx = pt.x - lastResizeDragPt.x
                let dy = pt.y - lastResizeDragPt.y
                lastResizeDragPt = pt
                onResizeSelected?(handle, dx, dy)
            } else if draggingSelection {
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
    private func beginFileDrag(with event: NSEvent) {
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
        if activeTool == .select {
            if resizingHandle != nil {
                resizingHandle = nil
            } else if draggingSelection {
                onEndSelectionDrag?()
            } else if let marquee = marqueeRect {
                onMarqueeSelect?(marquee)
            }
            marqueeStart = nil
            marqueeRect = nil
            draggingSelection = false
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
    private func beginHandPan(with event: NSEvent) -> Bool {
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
    private func dragHandPan(with event: NSEvent) {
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
    private func endHandPan() {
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
        let cursor: NSCursor = handPanning ? .closedHand : (spacePan ? .openHand : .arrow)
        addCursorRect(bounds, cursor: cursor)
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
        if event.keyCode == 49 && event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty {
            spacePan = true
            window?.invalidateCursorRects(for: self)
            return
        }
        if !dispatchEditorShortcut(event) {
            super.keyDown(with: event)
        }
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

    /// Matches and executes a configured editor shortcut or `⌘W` tab close for `event`.
    ///
    /// - Parameters:
    ///   - event: Incoming AppKit key event.
    /// - Returns: `true` if a shortcut matched and ran.
    /// - Throws: Never.
    /// - Example: `if dispatchEditorShortcut(event) { return true }`
    private func dispatchEditorShortcut(_ event: NSEvent) -> Bool {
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
        if mods.isEmpty && event.charactersIgnoringModifiers?.lowercased() == "r" {
            onRotateShortcut?()
            return true
        }
        if mods.isEmpty && event.charactersIgnoringModifiers?.lowercased() == "f" {
            onFlipShortcut?()
            return true
        }
        return false
    }
}
