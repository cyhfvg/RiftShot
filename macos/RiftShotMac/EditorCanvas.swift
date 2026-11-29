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
    var scrollOrigin: NSPoint = .zero
    var cachedCGImage: CGImage?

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

/// Horizontal scrollable panel tab bar rendered at the top of the single macOS Editor window.
@MainActor
final class EditorTabBarView: NSView {
    var onSelectTab: ((UUID) -> Void)?
    var onCloseTab: ((UUID) -> Void)?

    private let scrollView = NSScrollView()
    private let stackView = NSStackView()
    private let bottomHairline = NSView()

    /// Initializes the panel tab bar with a clean hairline divider and horizontal overflow scrolling.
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
                onClose: { [weak self] id in self?.onCloseTab?(id) }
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

    /// Builds the scroll container, horizontal tab stack, and bottom hairline separator.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init(frame:)`.
    private func setupView() {
        wantsLayer = true
        layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor

        stackView.orientation = .horizontal
        stackView.alignment = .centerY
        stackView.spacing = 6
        stackView.edgeInsets = NSEdgeInsets(top: 5, left: 8, bottom: 5, right: 8)
        stackView.translatesAutoresizingMaskIntoConstraints = false

        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.drawsBackground = false
        scrollView.borderType = .noBorder
        scrollView.hasHorizontalScroller = false
        scrollView.hasVerticalScroller = false
        scrollView.documentView = stackView

        bottomHairline.translatesAutoresizingMaskIntoConstraints = false
        bottomHairline.wantsLayer = true
        bottomHairline.layer?.backgroundColor = NSColor.separatorColor.cgColor

        addSubview(scrollView)
        addSubview(bottomHairline)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 36),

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

/// Individual clickable tab pill with title caption and `×` close button inside `EditorTabBarView`.
@MainActor
private final class EditorTabPillView: NSView {
    private let tabID: UUID
    private let onSelect: (UUID) -> Void
    private let onClose: (UUID) -> Void

    /// Constructs a rounded pill representing one open Editor panel tab.
    ///
    /// - Parameters:
    ///   - tabID: Tab unique identifier.
    ///   - title: Display caption.
    ///   - tooltip: Hover tooltip showing title and pixel dimensions.
    ///   - isSelected: Whether this tab is currently active.
    ///   - onSelect: Selection callback.
    ///   - onClose: Close callback.
    /// - Returns: Configured `EditorTabPillView`.
    /// - Throws: Never.
    /// - Example: `EditorTabPillView(tabID: id, title: "Capture #1", ...)`
    init(
        tabID: UUID,
        title: String,
        tooltip: String,
        isSelected: Bool,
        onSelect: @escaping (UUID) -> Void,
        onClose: @escaping (UUID) -> Void
    ) {
        self.tabID = tabID
        self.onSelect = onSelect
        self.onClose = onClose
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        toolTip = tooltip

        layer?.cornerRadius = 6
        layer?.borderWidth = 1
        if isSelected {
            layer?.backgroundColor = NSColor.controlAccentColor.cgColor
            layer?.borderColor = NSColor.controlAccentColor.cgColor
        } else {
            layer?.backgroundColor = NSColor.controlBackgroundColor.cgColor
            layer?.borderColor = NSColor.separatorColor.cgColor
        }

        let fgColor: NSColor = isSelected ? .white : .labelColor
        let titleBtn = NSButton()
        titleBtn.isBordered = false
        titleBtn.target = self
        titleBtn.action = #selector(selectClicked)
        titleBtn.attributedTitle = NSAttributedString(
            string: title,
            attributes: [
                .font: NSFont.systemFont(ofSize: 12, weight: isSelected ? .semibold : .regular),
                .foregroundColor: fgColor,
            ]
        )
        titleBtn.lineBreakMode = .byTruncatingTail
        titleBtn.translatesAutoresizingMaskIntoConstraints = false

        let closeBtn = NSButton()
        closeBtn.isBordered = false
        closeBtn.target = self
        closeBtn.action = #selector(closeClicked)
        closeBtn.attributedTitle = NSAttributedString(
            string: "×",
            attributes: [
                .font: NSFont.systemFont(ofSize: 13, weight: .bold),
                .foregroundColor: isSelected ? NSColor.white.withAlphaComponent(0.9) : NSColor.secondaryLabelColor,
            ]
        )
        closeBtn.translatesAutoresizingMaskIntoConstraints = false

        addSubview(titleBtn)
        addSubview(closeBtn)

        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 24),
            widthAnchor.constraint(lessThanOrEqualToConstant: 210),

            titleBtn.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 9),
            titleBtn.centerYAnchor.constraint(equalTo: centerYAnchor),

            closeBtn.leadingAnchor.constraint(equalTo: titleBtn.trailingAnchor, constant: 5),
            closeBtn.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -6),
            closeBtn.centerYAnchor.constraint(equalTo: centerYAnchor),
            closeBtn.widthAnchor.constraint(equalToConstant: 16),
            closeBtn.heightAnchor.constraint(equalToConstant: 16),
        ])
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Invokes `onSelect` when the tab title is clicked.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `titleBtn`.
    @objc private func selectClicked() {
        onSelect(tabID)
    }

    /// Invokes `onClose` when the tab's `×` close button is clicked.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `closeBtn`.
    @objc private func closeClicked() {
        onClose(tabID)
    }
}

/// Interactive flipped `NSView` rendering the composited bitmap and live rubber-band gesture preview.
@MainActor
final class EditorCanvasView: NSView {
    var displayImage: CGImage?
    var activeTool: EditorTool = .arrow

    var onToolGestureFinished: (([CGPoint]) -> Void)?
    var onSelectHitTest: ((CGPoint) -> Bool)?
    var onMoveSelected: ((CGFloat, CGFloat) -> Void)?
    var onUndoShortcut: (() -> Void)?
    var onRedoShortcut: (() -> Void)?
    var onDeleteShortcut: (() -> Void)?
    var onCopyShortcut: (() -> Void)?
    var onSaveShortcut: (() -> Void)?
    var onSendToStitchShortcut: (() -> Void)?
    var onCloseTabShortcut: (() -> Void)?

    private var strokePoints: [CGPoint] = []
    private var draggingSelection: Bool = false
    private var lastSelectDragPt: CGPoint = .zero

    /// Creates a canvas view sized to the pixel dimensions of the screenshot.
    ///
    /// - Parameters:
    ///   - imageWidth: Screenshot width in pixels.
    ///   - imageHeight: Screenshot height in pixels.
    /// - Returns: Initialized `EditorCanvasView`.
    /// - Throws: Never.
    /// - Example: `EditorCanvasView(imageWidth: 800, imageHeight: 600)`
    init(imageWidth: Int, imageHeight: Int) {
        super.init(frame: NSRect(x: 0, y: 0, width: max(1, imageWidth), height: max(1, imageHeight)))
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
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
        strokePoints.removeAll()
        draggingSelection = false
        displayImage = image
        frame = NSRect(x: 0, y: 0, width: max(1, width), height: max(1, height))
        needsDisplay = true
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

    /// Draws the composited image and any in-progress drag preview outline.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw rectangle.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        if let cg = displayImage {
            ctx.saveGState()
            ctx.translateBy(x: 0, y: bounds.height)
            ctx.scaleBy(x: 1, y: -1)
            ctx.draw(cg, in: bounds)
            ctx.restoreGState()
        }

        if strokePoints.count >= 2, let first = strokePoints.first, let last = strokePoints.last {
            NSColor.systemCyan.setStroke()
            let path = NSBezierPath()
            path.lineWidth = 1.5
            let dash: [CGFloat] = [5, 3]
            path.setLineDash(dash, count: 2, phase: 0)
            switch activeTool {
            case .highlighter, .mosaicBrush, .blurBrush:
                path.move(to: first)
                for p in strokePoints.dropFirst() { path.line(to: p) }
            case .line, .arrow:
                path.move(to: first)
                path.line(to: last)
            default:
                let r = NSRect(
                    x: min(first.x, last.x),
                    y: min(first.y, last.y),
                    width: abs(last.x - first.x),
                    height: abs(last.y - first.y)
                )
                path.appendRect(r)
            }
            path.stroke()
        }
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
        let pt = convert(event.locationInWindow, from: nil)
        if activeTool == .select {
            draggingSelection = onSelectHitTest?(pt) ?? false
            lastSelectDragPt = pt
            return
        }
        strokePoints = [pt]
        needsDisplay = true
    }

    /// Extends the active rubber-band preview or drags a selected annotation.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        let pt = convert(event.locationInWindow, from: nil)
        if activeTool == .select {
            if draggingSelection {
                let dx = pt.x - lastSelectDragPt.x
                let dy = pt.y - lastSelectDragPt.y
                lastSelectDragPt = pt
                onMoveSelected?(dx, dy)
            }
            return
        }
        switch activeTool {
        case .highlighter, .mosaicBrush, .blurBrush:
            strokePoints.append(pt)
        default:
            if strokePoints.count >= 2 {
                strokePoints[1] = pt
            } else {
                strokePoints.append(pt)
            }
        }
        needsDisplay = true
    }

    /// Finishes the current stroke and forwards points to the editor controller.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if activeTool == .select {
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

    /// Dispatches user-customizable editor shortcuts (`editor_undo`, `editor_redo`, `editor_copy`,
    /// `editor_save`, `editor_send_to_stitch`, `editor_delete`) plus `⌘W` to close the active panel tab.
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        if !dispatchEditorShortcut(event) {
            super.keyDown(with: event)
        }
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
        return false
    }
}
