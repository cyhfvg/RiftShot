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
    /// Cached un-beautified composited RGBA image so Beautify slider tweaks skip `session.renderRGBA()`.
    var cachedAnnotatedRGBA: CoreImageData?
    /// Session revision captured at creation or the most recent Copy/Save export.
    var savedRevision: UInt64 = 0
    /// Beautify frame configuration captured at creation or the most recent Copy/Save export.
    var savedBeautifyConfig: BeautifyConfigDTO?
    /// True when the session revision or Beautify configuration differs from the last clean export.
    var isDirty: Bool {
        session.revision != savedRevision || beautifyConfig != savedBeautifyConfig
    }
    /// Beautify frame configuration remembered per tab (`nil` disables beautified output).
    var beautifyConfig: BeautifyConfigDTO?
    /// Last beautify drawer height so reopening the drawer restores the previous size.
    var beautifyDrawerHeight: CGFloat = 132

    /// Records the tab's current session revision and Beautify configuration as cleanly exported.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `tab.markClean()`
    func markClean() {
        savedRevision = session.revision
        savedBeautifyConfig = beautifyConfig
    }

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

    var modelTabs: [EditorTabItem] = []
    var modelActiveTabID: UUID?

    let scrollView = NSScrollView()
    let stackView = NSStackView()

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
                title: tab.isDirty ? "• \(tab.title)" : tab.title,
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
    func trackTabDrag(tabID: UUID, startEvent: NSEvent) {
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
    func destinationIndex(mouseX: CGFloat, pill: NSView) -> Int {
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
    func moveArranged(_ pill: NSView, to index: Int) {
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
    func autoscrollTabs(with event: NSEvent) {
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
    func setupView() {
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
    let isSelectedTab: Bool
    let onSelect: (UUID) -> Void
    let onClose: (UUID) -> Void
    let onDrag: (UUID, NSEvent) -> Void
    let closeButton: NSButton
    var isKeyboardFocused: Bool = false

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
    func updateBorderRing() {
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
    @objc func closeClicked() {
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
enum CanvasSelectionOutline: Equatable {
    /// Padded axis-aligned bounding rectangle in `EditorCanvasView` coordinates.
    case rect(NSRect)
    /// Two-point segment in `EditorCanvasView` coordinates (used for `Line` and `Arrow`).
    case line(NSPoint, NSPoint)
}
