import AppKit
import Foundation

/// Active annotation tool in the FastStone-style macOS editor.
public enum EditorTool: String, CaseIterable, Sendable {
    case select
    case rect
    case roundedRect
    case ellipse
    case line
    case arrow
    case highlighter
    case stepNumber
    case text
    case mosaicRect
    case mosaicBrush
    case blurRect
    case blurBrush

    /// Returns the `i18n` translation key for this tool's button label.
    ///
    /// - Parameters: None.
    /// - Returns: Translation key string.
    /// - Throws: Never.
    /// - Example: `EditorTool.arrow.i18nKey`
    public var i18nKey: String {
        switch self {
        case .select: return "editor.tool.select"
        case .rect: return "editor.tool.rect"
        case .roundedRect: return "editor.tool.round"
        case .ellipse: return "editor.tool.ellipse"
        case .line: return "editor.tool.line"
        case .arrow: return "editor.tool.arrow"
        case .highlighter: return "editor.tool.highlighter"
        case .stepNumber: return "editor.tool.step"
        case .text: return "editor.tool.text"
        case .mosaicRect: return "editor.tool.mosaic"
        case .mosaicBrush: return "editor.tool.mosaic_brush"
        case .blurRect: return "editor.tool.blur"
        case .blurBrush: return "editor.tool.blur_brush"
        }
    }
}

/// FastStone Capture-style lightweight annotation editor window backed by `AnnotationSessionBridge`.
@MainActor
public final class EditorWindowController: NSWindowController {
    private let session: AnnotationSessionBridge
    private let onSendToStitch: (CoreImageData) -> Void

    private var activeTool: EditorTool = .arrow
    private var activeColor: NSColor = NSColor(srgbRed: 0.92, green: 0.22, blue: 0.21, alpha: 1.0)
    private var strokeSize: Float = 3.0
    private var fontSize: Float = 20.0
    private var selectedAnnotationID: UInt64?

    private let canvasView: EditorCanvasView
    private let statusLabel = NSTextField(labelWithString: "")
    private let colorWell = NSColorWell()
    private let sizePopup = NSPopUpButton()
    private var toolButtons: [EditorTool: NSButton] = [:]

    private let undoBtn = NSButton()
    private let redoBtn = NSButton()
    private let delBtn = NSButton()
    private let frontBtn = NSButton()
    private let backBtn = NSButton()
    private let copyBtn = NSButton()
    private let stitchBtn = NSButton()
    private let saveBtn = NSButton()

    /// Creates an editor window around `image` and connects output actions to the app coordinator.
    ///
    /// - Parameters:
    ///   - image: Initial RGBA8 screenshot to annotate.
    ///   - onSendToStitch: Callback forwarding the composited image into the multi-image stitcher.
    /// - Returns: Initialized `EditorWindowController`.
    /// - Throws: `CoreBridgeError` if the underlying Rust editing session fails to initialize.
    /// - Example: `let editor = try EditorWindowController(image: img, onSendToStitch: { ... })`
    public init(image: CoreImageData, onSendToStitch: @escaping (CoreImageData) -> Void) throws {
        self.session = try AnnotationSessionBridge(baseImage: image, maxHistory: 50)
        self.onSendToStitch = onSendToStitch
        self.canvasView = EditorCanvasView(imageWidth: Int(image.width), imageHeight: Int(image.height))

        let screenSize = NSScreen.main?.visibleFrame.size ?? NSSize(width: 1280, height: 800)
        let winW = max(920, min(screenSize.width - 80, CGFloat(image.width) + 48))
        let winH = max(560, min(screenSize.height - 80, CGFloat(image.height) + 128))
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: winW, height: winH),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.center()
        win.isReleasedWhenClosed = false

        super.init(window: win)
        setupUI(in: win)
        wireCanvasCallbacks()
        refreshLocalizedStrings()
        refreshRenderedImage()

        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshLocalizedStrings()
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Builds the top annotation toolbar, scrollable canvas container, and bottom action/status bar.
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        let toolbar = NSStackView()
        toolbar.orientation = .horizontal
        toolbar.spacing = 4
        toolbar.edgeInsets = NSEdgeInsets(top: 6, left: 8, bottom: 6, right: 8)
        toolbar.translatesAutoresizingMaskIntoConstraints = false

        for tool in EditorTool.allCases {
            let btn = NSButton(title: L.tr(tool.i18nKey), target: self, action: #selector(selectToolButton(_:)))
            btn.bezelStyle = .rounded
            btn.controlSize = .small
            btn.setButtonType(.pushOnPushOff)
            btn.state = tool == activeTool ? .on : .off
            btn.identifier = NSUserInterfaceItemIdentifier(tool.rawValue)
            toolButtons[tool] = btn
            toolbar.addArrangedSubview(btn)
        }

        colorWell.color = activeColor
        colorWell.target = self
        colorWell.action = #selector(colorChanged(_:))
        colorWell.widthAnchor.constraint(equalToConstant: 32).isActive = true
        colorWell.heightAnchor.constraint(equalToConstant: 24).isActive = true
        toolbar.addArrangedSubview(colorWell)

        sizePopup.addItems(withTitles: ["2px", "3px", "5px", "8px", "14px", "22px"])
        sizePopup.selectItem(at: 1)
        sizePopup.controlSize = .small
        sizePopup.target = self
        sizePopup.action = #selector(sizeChanged(_:))
        toolbar.addArrangedSubview(sizePopup)

        let scroll = NSScrollView()
        scroll.translatesAutoresizingMaskIntoConstraints = false
        scroll.hasVerticalScroller = true
        scroll.hasHorizontalScroller = true
        scroll.drawsBackground = true
        scroll.backgroundColor = NSColor(white: 0.14, alpha: 1.0)
        scroll.documentView = canvasView

        let bottomBar = NSStackView()
        bottomBar.orientation = .horizontal
        bottomBar.spacing = 8
        bottomBar.edgeInsets = NSEdgeInsets(top: 6, left: 10, bottom: 6, right: 10)
        bottomBar.translatesAutoresizingMaskIntoConstraints = false

        undoBtn.target = self
        undoBtn.action = #selector(performUndo)
        redoBtn.target = self
        redoBtn.action = #selector(performRedo)
        delBtn.target = self
        delBtn.action = #selector(deleteSelected)
        frontBtn.target = self
        frontBtn.action = #selector(bringSelectedToFront)
        backBtn.target = self
        backBtn.action = #selector(sendSelectedToBack)
        copyBtn.target = self
        copyBtn.action = #selector(copyComposited)
        stitchBtn.target = self
        stitchBtn.action = #selector(sendToStitch)
        saveBtn.target = self
        saveBtn.action = #selector(saveComposited)
        saveBtn.keyEquivalent = "\r"

        for b in [undoBtn, redoBtn, delBtn, frontBtn, backBtn, copyBtn, stitchBtn, saveBtn] {
            b.bezelStyle = .rounded
            b.controlSize = .regular
        }

        statusLabel.font = NSFont.systemFont(ofSize: 11)
        statusLabel.textColor = .secondaryLabelColor
        statusLabel.lineBreakMode = .byTruncatingTail

        let spacer = NSView()
        bottomBar.addArrangedSubview(undoBtn)
        bottomBar.addArrangedSubview(redoBtn)
        bottomBar.addArrangedSubview(delBtn)
        bottomBar.addArrangedSubview(frontBtn)
        bottomBar.addArrangedSubview(backBtn)
        bottomBar.addArrangedSubview(statusLabel)
        bottomBar.addArrangedSubview(spacer)
        bottomBar.addArrangedSubview(copyBtn)
        bottomBar.addArrangedSubview(stitchBtn)
        bottomBar.addArrangedSubview(saveBtn)

        root.addSubview(toolbar)
        root.addSubview(scroll)
        root.addSubview(bottomBar)

        NSLayoutConstraint.activate([
            toolbar.topAnchor.constraint(equalTo: root.topAnchor),
            toolbar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            toolbar.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            scroll.topAnchor.constraint(equalTo: toolbar.bottomAnchor),
            scroll.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scroll.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scroll.bottomAnchor.constraint(equalTo: bottomBar.topAnchor),

            bottomBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bottomBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottomBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])

        win.contentView = root
    }

    /// Updates all window titles, button captions, and status hints to the active language & shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    private func refreshLocalizedStrings() {
        window?.title = L.tr(
            "editor.window_title",
            ["width": "\(session.width)", "height": "\(session.height)"]
        )
        for (tool, btn) in toolButtons {
            btn.title = L.tr(tool.i18nKey)
        }
        undoBtn.title = L.tr("editor.undo")
        redoBtn.title = L.tr("editor.redo")
        delBtn.title = L.tr("editor.delete")
        frontBtn.title = L.tr("editor.front")
        backBtn.title = L.tr("editor.back")
        copyBtn.title = L.tr("editor.copy")
        stitchBtn.title = L.tr("editor.send_to_stitch")
        saveBtn.title = L.tr("editor.save")

        let undoShort = AppStateManager.shared.shortcutDisplay("editor_undo")
        let copyShort = AppStateManager.shared.shortcutDisplay("editor_copy")
        statusLabel.stringValue = L.tr(
            "editor.status.ready",
            ["tool": L.tr(activeTool.i18nKey), "undo": undoShort, "copy": copyShort]
        )
    }

    /// Connects canvas gesture callbacks to `AnnotationSessionBridge` operations in `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func wireCanvasCallbacks() {
        canvasView.onToolGestureFinished = { [weak self] points in
            self?.commitToolGesture(points: points)
        }
        canvasView.onSelectHitTest = { [weak self] pt in
            self?.handleSelectHit(at: pt) ?? false
        }
        canvasView.onMoveSelected = { [weak self] dx, dy in
            self?.handleMoveSelected(dx: dx, dy: dy)
        }
        canvasView.onUndoShortcut = { [weak self] in self?.performUndo() }
        canvasView.onRedoShortcut = { [weak self] in self?.performRedo() }
        canvasView.onDeleteShortcut = { [weak self] in self?.deleteSelected() }
        canvasView.onCopyShortcut = { [weak self] in self?.copyComposited() }
        canvasView.onSaveShortcut = { [weak self] in self?.saveComposited() }
        canvasView.onSendToStitchShortcut = { [weak self] in self?.sendToStitch() }
    }

    /// Translates a completed mouse stroke into an `AnnotationKind` JSON payload and commits it to `riftshot-core`.
    ///
    /// - Parameters:
    ///   - points: Ordered gesture coordinates in image pixels.
    /// - Returns: None.
    /// - Throws: Never; core errors are displayed via `NSAlert`.
    /// - Example: Invoked when user finishes dragging an arrow or clicking a step badge.
    private func commitToolGesture(points: [CGPoint]) {
        guard let first = points.first, let last = points.last else { return }
        let color = RgbaColorDTO.from(nsColor: activeColor)
        let minX = Float(min(first.x, last.x))
        let minY = Float(min(first.y, last.y))
        let width = Float(abs(last.x - first.x))
        let height = Float(abs(last.y - first.y))

        do {
            var jsonPayload: String?
            switch activeTool {
            case .select:
                return
            case .rect:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "rect",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "corner_radius": Float(0),
                ])
            case .roundedRect:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "rect",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "corner_radius": Float(10),
                ])
            case .ellipse:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "ellipse",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                ])
            case .line:
                jsonPayload = try encodeDict([
                    "type": "line",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(last.x), "y": Float(last.y)],
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                ])
            case .arrow:
                jsonPayload = try encodeDict([
                    "type": "arrow",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(last.x), "y": Float(last.y)],
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                    "head_length": max(14, strokeSize * 5.0),
                    "head_width": max(10, strokeSize * 3.6),
                ])
            case .highlighter:
                let hiColor = RgbaColorDTO(r: color.r, g: color.g, b: color.b, a: 145)
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "highlighter",
                    "points": pts,
                    "color": colorDict(hiColor),
                    "stroke_width": max(14, strokeSize * 4.5),
                ])
            case .stepNumber:
                let badgeRadius = max(13, fontSize * 0.72)
                jsonPayload = try encodeDict([
                    "type": "step_number",
                    "center": ["x": Float(first.x), "y": Float(first.y)],
                    "number": UInt32(0),
                    "radius": badgeRadius,
                    "fill_color": colorDict(color),
                    "text_color": colorDict(RgbaColorDTO(r: 255, g: 255, b: 255, a: 255)),
                    "border_color": colorDict(RgbaColorDTO(r: 255, g: 255, b: 255, a: 255)),
                    "font_size": fontSize,
                ])
            case .text:
                guard let entered = promptForText() else { return }
                var dict: [String: Any] = [
                    "type": "text",
                    "x": Float(first.x),
                    "y": Float(first.y),
                    "text": entered,
                    "font_size": fontSize,
                    "text_color": colorDict(color),
                    "background_color": colorDict(RgbaColorDTO(r: 255, g: 252, b: 230, a: 225)),
                    "padding": Float(6),
                    "corner_radius": Float(4),
                ]
                if !entered.allSatisfy(\.isASCII),
                   let bmp = MacScreenCapture.rasterizeNativeText(entered, fontSize: CGFloat(fontSize), color: activeColor)
                {
                    dict["raster_bitmap"] = [
                        "width": bmp.width,
                        "height": bmp.height,
                        "rgba": bmp.rgba.map { Int($0) },
                    ]
                }
                jsonPayload = try encodeDict(dict)
            case .mosaicRect:
                guard width >= 4 && height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "mosaic_rect",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "block_size": UInt32(max(6, Int(strokeSize * 3.0))),
                ])
            case .mosaicBrush:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "mosaic_brush",
                    "points": pts,
                    "radius": max(10, strokeSize * 3.5),
                    "block_size": UInt32(max(6, Int(strokeSize * 2.5))),
                ])
            case .blurRect:
                guard width >= 4 && height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "blur_rect",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "radius": UInt32(max(4, Int(strokeSize * 2.0))),
                ])
            case .blurBrush:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "blur_brush",
                    "points": pts,
                    "brush_radius": max(10, strokeSize * 3.5),
                    "blur_radius": UInt32(max(4, Int(strokeSize * 2.0))),
                ])
            }

            if let json = jsonPayload {
                let added = try session.addAnnotationJSON(json)
                selectedAnnotationID = added.id
                statusLabel.stringValue = L.tr(
                    "editor.status.added",
                    ["id": "\(added.id)", "next": "\(added.next_step_number)"]
                )
                refreshRenderedImage()
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Performs top-most hit testing via `riftshot-core` when clicking in Select mode.
    ///
    /// - Parameters:
    ///   - pt: Click location in image pixels.
    /// - Returns: `true` if an annotation was selected.
    /// - Throws: Never.
    /// - Example: Called by `EditorCanvasView`.
    private func handleSelectHit(at pt: CGPoint) -> Bool {
        do {
            selectedAnnotationID = try session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: 8.0)
            if let id = selectedAnnotationID {
                statusLabel.stringValue = L.tr("editor.status.selected", ["id": "\(id)"])
                return true
            }
            statusLabel.stringValue = L.tr("editor.status.none_selected")
            return false
        } catch {
            return false
        }
    }

    /// Moves the currently selected annotation by `(dx, dy)` pixels via `riftshot-core`.
    ///
    /// - Parameters:
    ///   - dx: Horizontal delta in pixels.
    ///   - dy: Vertical delta in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called when dragging a selected annotation.
    private func handleMoveSelected(dx: CGFloat, dy: CGFloat) {
        guard let id = selectedAnnotationID else { return }
        do {
            try session.move(id: id, dx: Float(dx), dy: Float(dy))
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Prompts the user for annotation text using a localized modal input dialog.
    ///
    /// - Parameters: None.
    /// - Returns: Non-empty entered text string, or `nil` if cancelled.
    /// - Throws: Never.
    /// - Example: `if let text = promptForText() { ... }`
    private func promptForText() -> String? {
        let alert = NSAlert()
        alert.icon = AppIcons.applicationIcon()
        alert.messageText = L.tr("editor.text_prompt.title")
        alert.informativeText = L.tr("editor.text_prompt.hint_mac")
        let field = NSTextField(frame: NSRect(x: 0, y: 0, width: 320, height: 24))
        field.placeholderString = L.tr("editor.text_prompt.placeholder")
        alert.accessoryView = field
        alert.addButton(withTitle: L.tr("editor.text_prompt.add"))
        alert.addButton(withTitle: L.tr("editor.text_prompt.cancel"))
        alert.window.initialFirstResponder = field
        guard alert.runModal() == .alertFirstButtonReturn else { return nil }
        let trimmed = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// Re-renders the composited image from `riftshot-core` and updates `canvasView`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after every annotation mutation or undo/redo.
    private func refreshRenderedImage() {
        do {
            let rendered = try session.renderRGBA()
            canvasView.displayImage = rendered.toCGImage()
            canvasView.needsDisplay = true
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Switches the active annotation tool from toolbar buttons.
    ///
    /// - Parameters:
    ///   - sender: Clicked toolbar `NSButton`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to toolbar buttons.
    @objc private func selectToolButton(_ sender: NSButton) {
        guard let raw = sender.identifier?.rawValue, let tool = EditorTool(rawValue: raw) else { return }
        activeTool = tool
        canvasView.activeTool = tool
        for (t, btn) in toolButtons {
            btn.state = t == tool ? .on : .off
        }
        statusLabel.stringValue = L.tr("editor.status.tool", ["tool": L.tr(tool.i18nKey)])
    }

    /// Updates the active stroke/fill/text color from `colorWell`.
    ///
    /// - Parameters:
    ///   - sender: `NSColorWell` emitting the change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `colorWell`.
    @objc private func colorChanged(_ sender: NSColorWell) {
        activeColor = sender.color
    }

    /// Updates stroke thickness and text/step font size from `sizePopup`.
    ///
    /// - Parameters:
    ///   - sender: `NSPopUpButton` emitting the change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `sizePopup`.
    @objc private func sizeChanged(_ sender: NSPopUpButton) {
        let strokes: [Float] = [2, 3, 5, 8, 14, 22]
        let fonts: [Float] = [14, 18, 22, 28, 36, 48]
        let idx = max(0, min(strokes.count - 1, sender.indexOfSelectedItem))
        strokeSize = strokes[idx]
        fontSize = fonts[idx]
    }

    /// Undoes the last edit via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Undo button or configured Undo shortcut.
    @objc private func performUndo() {
        do {
            let res = try session.undo()
            statusLabel.stringValue = res.changed
                ? L.tr("editor.status.undo_left", ["count": "\(res.undo_count)"])
                : L.tr("editor.status.undo_empty")
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Redoes the last undone edit via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Redo button or configured Redo shortcut.
    @objc private func performRedo() {
        do {
            let res = try session.redo()
            statusLabel.stringValue = res.changed
                ? L.tr("editor.status.redo_left", ["count": "\(res.redo_count)"])
                : L.tr("editor.status.redo_empty")
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Deletes the currently selected annotation via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Delete button or configured Delete shortcut.
    @objc private func deleteSelected() {
        guard let id = selectedAnnotationID else { return }
        do {
            try session.delete(id: id)
            selectedAnnotationID = nil
            statusLabel.stringValue = L.tr("editor.status.deleted", ["id": "\(id)"])
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Moves the selected annotation to the top of the Z-order stack.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Front button.
    @objc private func bringSelectedToFront() {
        guard let id = selectedAnnotationID else { return }
        try? session.reorder(id: id, opName: "bring_to_front")
        statusLabel.stringValue = L.tr("editor.status.front")
        refreshRenderedImage()
    }

    /// Moves the selected annotation to the bottom of the Z-order stack.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Back button.
    @objc private func sendSelectedToBack() {
        guard let id = selectedAnnotationID else { return }
        try? session.reorder(id: id, opName: "send_to_back")
        statusLabel.stringValue = L.tr("editor.status.back")
        refreshRenderedImage()
    }

    /// Copies the composited (burned-in) image to the macOS clipboard.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Copy button or configured Copy shortcut.
    @objc private func copyComposited() {
        do {
            let img = try session.renderRGBA()
            try MacScreenCapture.copyImageToPasteboard(img)
            statusLabel.stringValue = L.tr("editor.status.copied")
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Sends the composited image directly into the multi-image stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Send to Stitch button or configured shortcut.
    @objc private func sendToStitch() {
        do {
            let img = try session.renderRGBA()
            onSendToStitch(img)
            statusLabel.stringValue = L.tr("editor.status.sent_stitch")
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Saves the composited image as PNG, JPEG, or WebP via `NSSavePanel`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Save button or configured Save shortcut.
    @objc private func saveComposited() {
        do {
            let img = try session.renderRGBA()
            if let url = try MacScreenCapture.saveImageInteractive(img, defaultName: "RiftShot-Annotated", parentWindow: window) {
                statusLabel.stringValue = L.tr("editor.status.saved", ["file": url.lastPathComponent])
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Converts an `RgbaColorDTO` into a dictionary suitable for `JSONSerialization`.
    ///
    /// - Parameters:
    ///   - c: Color DTO.
    /// - Returns: Dictionary with `r`, `g`, `b`, `a` entries.
    /// - Throws: Never.
    /// - Example: `let d = colorDict(color)`
    private func colorDict(_ c: RgbaColorDTO) -> [String: Int] {
        ["r": Int(c.r), "g": Int(c.g), "b": Int(c.b), "a": Int(c.a)]
    }

    /// Serializes a JSON object dictionary into a UTF-8 string.
    ///
    /// - Parameters:
    ///   - dict: JSON-compatible dictionary.
    /// - Returns: UTF-8 JSON string.
    /// - Throws: `CoreBridgeError` if serialization fails.
    /// - Example: `let s = try encodeDict(["type": "line", ...])`
    private func encodeDict(_ dict: [String: Any]) throws -> String {
        let data = try JSONSerialization.data(withJSONObject: dict)
        guard let str = String(data: data, encoding: .utf8) else {
            throw CoreBridgeError(code: 3, message: "failed to encode annotation JSON")
        }
        return str
    }
}

/// Interactive flipped `NSView` rendering the composited bitmap and live rubber-band gesture preview.
@MainActor
private final class EditorCanvasView: NSView {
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

    /// Dispatches user-customizable editor shortcuts (`editor_undo`, `editor_redo`, `editor_copy`, `editor_save`, `editor_send_to_stitch`, `editor_delete`).
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        let mgr = AppStateManager.shared
        if mgr.matchesShortcut("editor_undo", event: event) {
            onUndoShortcut?()
        } else if mgr.matchesShortcut("editor_redo", event: event) {
            onRedoShortcut?()
        } else if mgr.matchesShortcut("editor_copy", event: event) {
            onCopyShortcut?()
        } else if mgr.matchesShortcut("editor_save", event: event) {
            onSaveShortcut?()
        } else if mgr.matchesShortcut("editor_send_to_stitch", event: event) {
            onSendToStitchShortcut?()
        } else if mgr.matchesShortcut("editor_delete", event: event) {
            onDeleteShortcut?()
        } else {
            super.keyDown(with: event)
        }
    }
}
