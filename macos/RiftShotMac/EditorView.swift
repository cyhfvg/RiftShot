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

/// Shared single-window, multi-tab FastStone Capture-style annotation editor backed by `AnnotationSessionBridge`.
///
/// Manages multiple open screenshots as independent panel tabs inside one window instance, provides
/// dedicated font family and font size controls for Text annotations (including live re-styling of
/// selected text callouts), and offers a `Stitch Tabs` button enabled whenever 2+ tabs are open.
@MainActor
public final class EditorWindowController: NSWindowController, NSWindowDelegate, NSComboBoxDelegate {
    private static let strokePresets: [Float] = [2, 3, 5, 8, 14, 22]
    private static let fontSizePresets: [Int] = [12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 64, 72]

    private let onSendToStitch: (CoreImageData, String) -> Void
    private let onStitchAllTabs: ([(label: String, image: CoreImageData)]) -> Void

    private var tabs: [EditorTabItem] = []
    private var activeTabID: UUID?
    private var captureSequence: Int = 0
    private var installedFontFamilies: [String] = []
    private var suppressStyleCallbacks: Bool = false

    private var activeTool: EditorTool = .arrow
    private var activeColor: NSColor = NSColor(srgbRed: 0.92, green: 0.22, blue: 0.21, alpha: 1.0)
    private var strokeSize: Float = 3.0
    private var activeFontFamily: String?
    private var fontSize: Float = 20.0

    private let tabBar = EditorTabBarView()
    private let scrollView = NSScrollView()
    private let canvasView = EditorCanvasView(imageWidth: 640, imageHeight: 400)
    private let statusLabel = NSTextField(labelWithString: "")

    private var toolButtons: [EditorTool: NSButton] = [:]
    private let colorWell = NSColorWell()
    private let strokeLabel = NSTextField(labelWithString: "")
    private let strokePopup = NSPopUpButton()
    private let fontLabel = NSTextField(labelWithString: "")
    private let fontFamilyPopup = NSPopUpButton()
    private let fontSizeLabel = NSTextField(labelWithString: "")
    private let fontSizeCombo = NSComboBox()

    private let undoBtn = NSButton()
    private let redoBtn = NSButton()
    private let delBtn = NSButton()
    private let frontBtn = NSButton()
    private let backBtn = NSButton()
    private let copyBtn = NSButton()
    private let stitchBtn = NSButton()
    private let stitchTabsBtn = NSButton()
    private let saveBtn = NSButton()

    /// Creates the single shared multi-tab editor window controller.
    ///
    /// - Parameters:
    ///   - onSendToStitch: Callback appending the active tab's composited image into the stitcher queue.
    ///   - onStitchAllTabs: Callback replacing the stitcher queue with all open editor tabs and opening Stitcher.
    /// - Returns: Initialized `EditorWindowController`.
    /// - Throws: Never.
    /// - Example: `let editor = EditorWindowController(onSendToStitch: { ... }, onStitchAllTabs: { ... })`
    public init(
        onSendToStitch: @escaping (CoreImageData, String) -> Void,
        onStitchAllTabs: @escaping ([(label: String, image: CoreImageData)]) -> Void
    ) {
        self.onSendToStitch = onSendToStitch
        self.onStitchAllTabs = onStitchAllTabs
        self.installedFontFamilies = MacScreenCapture.availableFontFamilies()

        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 1020, height: 660),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.minSize = NSSize(width: 860, height: 520)
        win.center()
        win.isReleasedWhenClosed = false

        super.init(window: win)
        win.delegate = self
        setupUI(in: win)
        wireCallbacks()
        refreshLocalizedStrings()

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

    /// Returns whether at least one panel tab is currently open in the editor window.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if `tabs` is non-empty.
    /// - Throws: Never.
    /// - Example: `if editor.hasOpenTabs { ... }`
    public var hasOpenTabs: Bool {
        !tabs.isEmpty
    }

    /// Returns the number of currently open panel tabs in the single Editor window.
    ///
    /// - Parameters: None.
    /// - Returns: Open tab count.
    /// - Throws: Never.
    /// - Example: `if editor.tabCount > 1 { ... }`
    public var tabCount: Int {
        tabs.count
    }

    /// Closes the currently active panel tab (or the Editor window if it is the last open tab).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `editor.closeActiveTab()`
    public func closeActiveTab() {
        if let id = activeTab?.id {
            closeTab(id: id)
        } else {
            window?.performClose(nil)
        }
    }

    /// Appends a screenshot or loaded image as a new panel tab inside the single Editor window and activates it.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to edit.
    ///   - title: Optional display title; defaults to localized `"Capture #N"`.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the underlying Rust editing session fails to initialize.
    /// - Example: `try editor.addTab(image: cropped, title: nil)`
    public func addTab(image: CoreImageData, title: String? = nil) throws {
        let session = try AnnotationSessionBridge(baseImage: image, maxHistory: 50)
        let tabTitle: String
        if let explicit = title?.trimmingCharacters(in: .whitespacesAndNewlines), !explicit.isEmpty {
            tabTitle = explicit
        } else {
            captureSequence += 1
            tabTitle = L.tr("editor.tab_capture", ["index": "\(captureSequence)"])
        }

        let isFirstTab = tabs.isEmpty
        saveCurrentTabScrollOrigin()

        let item = EditorTabItem(title: tabTitle, session: session)
        tabs.append(item)
        activeTabID = item.id

        if isFirstTab, let win = window {
            let screenSize = NSScreen.main?.visibleFrame.size ?? NSSize(width: 1280, height: 800)
            let winW = max(960, min(screenSize.width - 80, CGFloat(image.width) + 64))
            let winH = max(580, min(screenSize.height - 80, CGFloat(image.height) + 204))
            win.setContentSize(NSSize(width: winW, height: winH))
            win.center()
        }

        reloadActiveTabCanvas(reRender: true)
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()

        if tabs.count > 1 {
            statusLabel.stringValue = L.tr(
                "editor.status.tab_added",
                ["title": tabTitle, "count": "\(tabs.count)"]
            )
        } else {
            refreshReadyStatusLabel()
        }
        window?.makeFirstResponder(canvasView)
    }

    /// Clears open tabs when the user closes the Editor window so sessions are released cleanly.
    ///
    /// - Parameters:
    ///   - notification: AppKit window close notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit via `NSWindowDelegate`.
    public func windowWillClose(_ notification: Notification) {
        tabs.removeAll()
        activeTabID = nil
        captureSequence = 0
        canvasView.setImage(nil, width: 1, height: 1)
        tabBar.reload(tabs: [], activeTabID: nil)
        updateWindowTitleAndStitchTabsState()
    }

    /// Returns the currently active `EditorTabItem`, if any.
    ///
    /// - Parameters: None.
    /// - Returns: Active `EditorTabItem`, or `nil` if no tabs are open.
    /// - Throws: Never.
    /// - Example: `guard let tab = activeTab else { return }`
    private var activeTab: EditorTabItem? {
        if let id = activeTabID, let found = tabs.first(where: { $0.id == id }) {
            return found
        }
        return tabs.first
    }

    /// Builds the panel tab bar, 13-tool bar, dedicated stroke/font style bar, scrollable canvas, and bottom action bar.
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        tabBar.translatesAutoresizingMaskIntoConstraints = false

        let toolBar = NSStackView()
        toolBar.orientation = .horizontal
        toolBar.alignment = .centerY
        toolBar.spacing = 4
        toolBar.edgeInsets = NSEdgeInsets(top: 6, left: 8, bottom: 4, right: 8)
        toolBar.translatesAutoresizingMaskIntoConstraints = false

        for tool in EditorTool.allCases {
            let btn = NSButton(title: L.tr(tool.i18nKey), target: self, action: #selector(selectToolButton(_:)))
            btn.bezelStyle = .rounded
            btn.controlSize = .small
            btn.setButtonType(.pushOnPushOff)
            btn.state = tool == activeTool ? .on : .off
            btn.identifier = NSUserInterfaceItemIdentifier(tool.rawValue)
            toolButtons[tool] = btn
            toolBar.addArrangedSubview(btn)
        }

        let styleBar = NSStackView()
        styleBar.orientation = .horizontal
        styleBar.alignment = .centerY
        styleBar.spacing = 8
        styleBar.edgeInsets = NSEdgeInsets(top: 2, left: 10, bottom: 6, right: 10)
        styleBar.translatesAutoresizingMaskIntoConstraints = false

        colorWell.color = activeColor
        colorWell.target = self
        colorWell.action = #selector(colorChanged(_:))
        colorWell.translatesAutoresizingMaskIntoConstraints = false
        colorWell.widthAnchor.constraint(equalToConstant: 32).isActive = true
        colorWell.heightAnchor.constraint(equalToConstant: 22).isActive = true

        strokeLabel.font = NSFont.systemFont(ofSize: 11, weight: .medium)
        strokeLabel.textColor = .secondaryLabelColor
        strokePopup.addItems(withTitles: ["2px", "3px", "5px", "8px", "14px", "22px"])
        strokePopup.selectItem(at: 1)
        strokePopup.controlSize = .small
        strokePopup.target = self
        strokePopup.action = #selector(strokeSizeChanged(_:))

        let styleSep = NSBox()
        styleSep.boxType = .separator
        styleSep.translatesAutoresizingMaskIntoConstraints = false
        styleSep.widthAnchor.constraint(equalToConstant: 1).isActive = true
        styleSep.heightAnchor.constraint(equalToConstant: 18).isActive = true

        fontLabel.font = NSFont.systemFont(ofSize: 11, weight: .medium)
        fontLabel.textColor = .secondaryLabelColor

        fontFamilyPopup.controlSize = .small
        fontFamilyPopup.target = self
        fontFamilyPopup.action = #selector(fontFamilyChanged(_:))
        fontFamilyPopup.translatesAutoresizingMaskIntoConstraints = false
        fontFamilyPopup.widthAnchor.constraint(equalToConstant: 184).isActive = true
        populateFontFamilyPopup(fontFamilyPopup, selectedFamily: activeFontFamily)

        fontSizeLabel.font = NSFont.systemFont(ofSize: 11, weight: .medium)
        fontSizeLabel.textColor = .secondaryLabelColor

        fontSizeCombo.controlSize = .small
        fontSizeCombo.isEditable = true
        fontSizeCombo.completes = false
        fontSizeCombo.usesDataSource = false
        fontSizeCombo.addItems(withObjectValues: Self.fontSizePresets.map { "\($0)" })
        fontSizeCombo.stringValue = "\(Int(fontSize))"
        fontSizeCombo.delegate = self
        fontSizeCombo.target = self
        fontSizeCombo.action = #selector(fontSizeEdited(_:))
        fontSizeCombo.translatesAutoresizingMaskIntoConstraints = false
        fontSizeCombo.widthAnchor.constraint(equalToConstant: 66).isActive = true

        let styleSpacer = NSView()
        styleSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        styleBar.addArrangedSubview(colorWell)
        styleBar.addArrangedSubview(strokeLabel)
        styleBar.addArrangedSubview(strokePopup)
        styleBar.addArrangedSubview(styleSep)
        styleBar.addArrangedSubview(fontLabel)
        styleBar.addArrangedSubview(fontFamilyPopup)
        styleBar.addArrangedSubview(fontSizeLabel)
        styleBar.addArrangedSubview(fontSizeCombo)
        styleBar.addArrangedSubview(styleSpacer)

        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.drawsBackground = true
        scrollView.backgroundColor = NSColor(white: 0.14, alpha: 1.0)
        scrollView.documentView = canvasView

        let bottomBar = NSStackView()
        bottomBar.orientation = .horizontal
        bottomBar.alignment = .centerY
        bottomBar.spacing = 6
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
        stitchTabsBtn.target = self
        stitchTabsBtn.action = #selector(stitchAllOpenTabs)
        saveBtn.target = self
        saveBtn.action = #selector(saveComposited)
        saveBtn.keyEquivalent = "\r"

        for b in [undoBtn, redoBtn, delBtn, frontBtn, backBtn, copyBtn, stitchBtn, stitchTabsBtn, saveBtn] {
            b.bezelStyle = .rounded
            b.controlSize = .regular
        }

        statusLabel.font = NSFont.systemFont(ofSize: 11)
        statusLabel.textColor = .secondaryLabelColor
        statusLabel.lineBreakMode = .byTruncatingTail
        statusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let bottomSpacer = NSView()
        bottomSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        bottomBar.addArrangedSubview(undoBtn)
        bottomBar.addArrangedSubview(redoBtn)
        bottomBar.addArrangedSubview(delBtn)
        bottomBar.addArrangedSubview(frontBtn)
        bottomBar.addArrangedSubview(backBtn)
        bottomBar.addArrangedSubview(statusLabel)
        bottomBar.addArrangedSubview(bottomSpacer)
        bottomBar.addArrangedSubview(copyBtn)
        bottomBar.addArrangedSubview(stitchBtn)
        bottomBar.addArrangedSubview(stitchTabsBtn)
        bottomBar.addArrangedSubview(saveBtn)

        root.addSubview(tabBar)
        root.addSubview(toolBar)
        root.addSubview(styleBar)
        root.addSubview(scrollView)
        root.addSubview(bottomBar)

        NSLayoutConstraint.activate([
            tabBar.topAnchor.constraint(equalTo: root.topAnchor),
            tabBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            tabBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            toolBar.topAnchor.constraint(equalTo: tabBar.bottomAnchor),
            toolBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            toolBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            styleBar.topAnchor.constraint(equalTo: toolBar.bottomAnchor),
            styleBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            styleBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            scrollView.topAnchor.constraint(equalTo: styleBar.bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomBar.topAnchor),

            bottomBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bottomBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottomBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])

        win.contentView = root
    }

    /// Populates a font family `NSPopUpButton` with localized `"System Default"` followed by installed macOS families.
    ///
    /// - Parameters:
    ///   - popup: Target `NSPopUpButton`.
    ///   - selectedFamily: Optional currently selected font family name (`nil` selects System Default).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateFontFamilyPopup(fontFamilyPopup, selectedFamily: activeFontFamily)`
    private func populateFontFamilyPopup(_ popup: NSPopUpButton, selectedFamily: String?) {
        popup.removeAllItems()
        popup.addItem(withTitle: L.tr("editor.font_default"))
        popup.lastItem?.representedObject = ""
        for fam in installedFontFamilies {
            popup.addItem(withTitle: fam)
            popup.lastItem?.representedObject = fam
        }
        if let selectedFamily, !selectedFamily.isEmpty,
           let idx = installedFontFamilies.firstIndex(of: selectedFamily)
        {
            popup.selectItem(at: idx + 1)
        } else {
            popup.selectItem(at: 0)
        }
    }

    /// Updates all window titles, button captions, font labels, and status hints to the active language & shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    private func refreshLocalizedStrings() {
        for (tool, btn) in toolButtons {
            btn.title = L.tr(tool.i18nKey)
        }
        strokeLabel.stringValue = "\(L.tr("editor.stroke_size")):"
        fontLabel.stringValue = "\(L.tr("editor.font_family")):"
        fontSizeLabel.stringValue = "\(L.tr("editor.font_size")):"
        populateFontFamilyPopup(fontFamilyPopup, selectedFamily: activeFontFamily)

        undoBtn.title = L.tr("editor.undo")
        redoBtn.title = L.tr("editor.redo")
        delBtn.title = L.tr("editor.delete")
        frontBtn.title = L.tr("editor.front")
        backBtn.title = L.tr("editor.back")
        copyBtn.title = L.tr("editor.copy")
        stitchBtn.title = L.tr("editor.send_to_stitch")
        saveBtn.title = L.tr("editor.save")

        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
    }

    /// Refreshes the window caption and updates `stitchTabsBtn` caption and enabled state (`tabs.count >= 2`).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateWindowTitleAndStitchTabsState()`
    private func updateWindowTitleAndStitchTabsState() {
        let canStitchTabs = tabs.count >= 2
        stitchTabsBtn.isEnabled = canStitchTabs
        stitchTabsBtn.title = canStitchTabs
            ? L.tr("editor.stitch_tabs_count", ["count": "\(tabs.count)"])
            : L.tr("editor.stitch_tabs")

        guard let tab = activeTab else {
            window?.title = L.tr("app.name")
            return
        }
        if tabs.count > 1, let idx = tabs.firstIndex(where: { $0.id == tab.id }) {
            window?.title = L.tr(
                "editor.window_title_tabs",
                [
                    "title": tab.title,
                    "width": "\(tab.session.width)",
                    "height": "\(tab.session.height)",
                    "index": "\(idx + 1)",
                    "total": "\(tabs.count)",
                ]
            )
        } else {
            window?.title = L.tr(
                "editor.window_title",
                ["width": "\(tab.session.width)", "height": "\(tab.session.height)"]
            )
        }
    }

    /// Updates `statusLabel` with the localized ready hint showing active tool and Undo/Copy shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshReadyStatusLabel()`
    private func refreshReadyStatusLabel() {
        let undoShort = AppStateManager.shared.shortcutDisplay("editor_undo")
        let copyShort = AppStateManager.shared.shortcutDisplay("editor_copy")
        statusLabel.stringValue = L.tr(
            "editor.status.ready",
            ["tool": L.tr(activeTool.i18nKey), "undo": undoShort, "copy": copyShort]
        )
    }

    /// Connects tab bar and canvas gesture callbacks to `EditorWindowController` handlers.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func wireCallbacks() {
        tabBar.onSelectTab = { [weak self] id in
            self?.selectTab(id: id)
        }
        tabBar.onCloseTab = { [weak self] id in
            self?.closeTab(id: id)
        }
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
        canvasView.onCloseTabShortcut = { [weak self] in
            if let id = self?.activeTab?.id {
                self?.closeTab(id: id)
            }
        }
    }

    /// Saves the active tab's current scroll origin before switching away to another tab.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `saveCurrentTabScrollOrigin()`
    private func saveCurrentTabScrollOrigin() {
        guard let current = activeTab else { return }
        current.scrollOrigin = scrollView.contentView.bounds.origin
    }

    /// Switches the active panel tab to `id`, restoring its image buffer and scroll position.
    ///
    /// - Parameters:
    ///   - id: Target tab UUID.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `selectTab(id: tab.id)`
    private func selectTab(id: UUID) {
        guard id != activeTabID, tabs.contains(where: { $0.id == id }) else { return }
        saveCurrentTabScrollOrigin()
        activeTabID = id
        reloadActiveTabCanvas(reRender: false)
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
        window?.makeFirstResponder(canvasView)
    }

    /// Closes the panel tab identified by `id`; closes the Editor window when the last tab is closed.
    ///
    /// - Parameters:
    ///   - id: Tab UUID to close.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `closeTab(id: tab.id)`
    private func closeTab(id: UUID) {
        guard let idx = tabs.firstIndex(where: { $0.id == id }) else { return }
        let closingActive = tabs[idx].id == activeTabID
        tabs.remove(at: idx)
        if tabs.isEmpty {
            activeTabID = nil
            window?.close()
            return
        }
        if closingActive {
            let nextIdx = min(idx, tabs.count - 1)
            activeTabID = tabs[nextIdx].id
            reloadActiveTabCanvas(reRender: false)
        }
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        window?.makeFirstResponder(canvasView)
    }

    /// Re-renders (or restores cached) composited pixels for the active tab onto `canvasView`.
    ///
    /// - Parameters:
    ///   - reRender: `true` to re-render fresh RGBA bytes from `riftshot-core`; `false` reuses cached `CGImage` if present.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `reloadActiveTabCanvas(reRender: true)`
    private func reloadActiveTabCanvas(reRender: Bool) {
        guard let tab = activeTab else {
            canvasView.setImage(nil, width: 1, height: 1)
            return
        }
        if reRender || tab.cachedCGImage == nil {
            do {
                let rendered = try tab.session.renderRGBA()
                tab.cachedCGImage = rendered.toCGImage()
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        canvasView.setImage(
            tab.cachedCGImage,
            width: Int(tab.session.width),
            height: Int(tab.session.height)
        )
        scrollView.contentView.scroll(to: tab.scrollOrigin)
        scrollView.reflectScrolledClipView(scrollView.contentView)
    }

    /// Translates a completed mouse stroke into an `AnnotationKind` JSON payload and commits it to the active tab.
    ///
    /// - Parameters:
    ///   - points: Ordered gesture coordinates in image pixels.
    /// - Returns: None.
    /// - Throws: Never; core errors are displayed via `NSAlert`.
    /// - Example: Invoked when user finishes dragging an arrow or placing text.
    private func commitToolGesture(points: [CGPoint]) {
        guard let tab = activeTab, let first = points.first, let last = points.last else { return }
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
                jsonPayload = try buildTextAnnotationJSON(
                    x: Float(first.x),
                    y: Float(first.y),
                    text: entered,
                    fontFamily: activeFontFamily,
                    fontSize: fontSize,
                    color: activeColor
                )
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
                let added = try tab.session.addAnnotationJSON(json)
                tab.selectedAnnotationID = added.id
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

    /// Builds a JSON payload for a native-rasterized `AnnotationKind::Text` preserving chosen font family and size.
    ///
    /// - Parameters:
    ///   - x: Anchor X coordinate in pixels.
    ///   - y: Anchor Y coordinate in pixels.
    ///   - text: UTF-8 text content.
    ///   - fontFamily: Optional macOS font family name (`nil` uses system font).
    ///   - fontSize: Character size in pixels/points.
    ///   - color: Foreground `NSColor`.
    /// - Returns: Serialized JSON string ready for `riftshot_session_add_json` / `update_json`.
    /// - Throws: `CoreBridgeError` if JSON serialization fails.
    /// - Example: `let json = try buildTextAnnotationJSON(x: 20, y: 20, text: "Hi", fontFamily: "Menlo", fontSize: 24, color: .red)`
    private func buildTextAnnotationJSON(
        x: Float,
        y: Float,
        text: String,
        fontFamily: String?,
        fontSize: Float,
        color: NSColor
    ) throws -> String {
        let dtoColor = RgbaColorDTO.from(nsColor: color)
        var dict: [String: Any] = [
            "type": "text",
            "x": x,
            "y": y,
            "text": text,
            "font_size": fontSize,
            "text_color": colorDict(dtoColor),
            "background_color": colorDict(RgbaColorDTO(r: 255, g: 252, b: 230, a: 225)),
            "padding": Float(6),
            "corner_radius": Float(4),
        ]
        if let fam = fontFamily, !fam.isEmpty {
            dict["font_family"] = fam
        }
        // Always rasterize with native CoreText/AppKit font so chosen font family & size apply to both ASCII and CJK
        if let bmp = MacScreenCapture.rasterizeNativeText(
            text,
            fontFamily: fontFamily,
            fontSize: CGFloat(fontSize),
            color: color
        ) {
            dict["raster_bitmap"] = [
                "width": bmp.width,
                "height": bmp.height,
                "rgba": bmp.rgba.map { Int($0) },
            ]
        }
        return try encodeDict(dict)
    }

    /// Performs top-most hit testing via `riftshot-core` when clicking in Select mode and syncs Text style controls.
    ///
    /// - Parameters:
    ///   - pt: Click location in image pixels.
    /// - Returns: `true` if an annotation was selected.
    /// - Throws: Never.
    /// - Example: Called by `EditorCanvasView`.
    private func handleSelectHit(at pt: CGPoint) -> Bool {
        guard let tab = activeTab else { return false }
        do {
            tab.selectedAnnotationID = try tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: 8.0)
            if let id = tab.selectedAnnotationID {
                syncStyleControlsIfTextSelected(tab: tab, id: id)
                statusLabel.stringValue = L.tr("editor.status.selected", ["id": "\(id)"])
                return true
            }
            statusLabel.stringValue = L.tr("editor.status.none_selected")
            return false
        } catch {
            return false
        }
    }

    /// Inspects `tab.session` snapshot for `id` and syncs toolbar font/size/color controls if it is a Text annotation.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab.
    ///   - id: Newly selected annotation ID.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `handleSelectHit(at:)`.
    private func syncStyleControlsIfTextSelected(tab: EditorTabItem, id: UInt64) {
        guard let kind = findAnnotationKindDict(in: tab.session, id: id),
              (kind["type"] as? String) == "text"
        else { return }

        suppressStyleCallbacks = true
        defer { suppressStyleCallbacks = false }

        if let fs = (kind["font_size"] as? NSNumber)?.floatValue {
            fontSize = max(8.0, min(200.0, fs))
            fontSizeCombo.stringValue = "\(Int(fontSize.rounded()))"
        }
        let fam = kind["font_family"] as? String
        activeFontFamily = (fam?.isEmpty == false) ? fam : nil
        populateFontFamilyPopup(fontFamilyPopup, selectedFamily: activeFontFamily)

        if let col = kind["text_color"] as? [String: Any],
           let r = (col["r"] as? NSNumber)?.doubleValue,
           let g = (col["g"] as? NSNumber)?.doubleValue,
           let b = (col["b"] as? NSNumber)?.doubleValue,
           let a = (col["a"] as? NSNumber)?.doubleValue
        {
            let nsCol = NSColor(srgbRed: r / 255.0, green: g / 255.0, blue: b / 255.0, alpha: a / 255.0)
            activeColor = nsCol
            colorWell.color = nsCol
        }
    }

    /// Re-rasterizes and updates the currently selected Text annotation live when font family, size, or color changes.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after changing `fontFamilyPopup`, `fontSizeCombo`, or `colorWell`.
    private func updateSelectedTextAnnotationIfNeeded() {
        guard !suppressStyleCallbacks,
              let tab = activeTab,
              let id = tab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              (kind["type"] as? String) == "text",
              let text = kind["text"] as? String,
              let x = (kind["x"] as? NSNumber)?.floatValue,
              let y = (kind["y"] as? NSNumber)?.floatValue
        else { return }

        do {
            let updatedJSON = try buildTextAnnotationJSON(
                x: x,
                y: y,
                text: text,
                fontFamily: activeFontFamily,
                fontSize: fontSize,
                color: activeColor
            )
            try tab.session.updateAnnotationJSON(id: id, kindJSON: updatedJSON)
            refreshRenderedImage()
            let fontName = activeFontFamily ?? L.tr("editor.font_default")
            statusLabel.stringValue = L.tr(
                "editor.status.text_updated",
                ["font": fontName, "size": "\(Int(fontSize.rounded()))"]
            )
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Finds the JSON dictionary of an annotation item's `kind` inside `session` by `id`.
    ///
    /// - Parameters:
    ///   - session: Target `AnnotationSessionBridge`.
    ///   - id: Annotation identifier to locate.
    /// - Returns: Parsed `kind` JSON dictionary, or `nil` if absent.
    /// - Throws: Never.
    /// - Example: `let kind = findAnnotationKindDict(in: tab.session, id: 1)`
    private func findAnnotationKindDict(in session: AnnotationSessionBridge, id: UInt64) -> [String: Any]? {
        guard let data = try? session.snapshotJSON(),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = root["items"] as? [[String: Any]]
        else { return nil }
        for item in items {
            if let itemID = (item["id"] as? NSNumber)?.uint64Value, itemID == id {
                return item["kind"] as? [String: Any]
            }
        }
        return nil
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
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        do {
            try tab.session.move(id: id, dx: Float(dx), dy: Float(dy))
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Prompts the user for annotation text with synchronized live Font Family & Font Size selectors.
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

        let accessory = NSView(frame: NSRect(x: 0, y: 0, width: 380, height: 84))

        let dlgFontLbl = NSTextField(labelWithString: L.tr("editor.text_prompt.font_label"))
        dlgFontLbl.font = NSFont.systemFont(ofSize: 12)
        dlgFontLbl.frame = NSRect(x: 0, y: 58, width: 42, height: 20)

        let dlgFontPopup = NSPopUpButton(frame: NSRect(x: 44, y: 55, width: 196, height: 24), pullsDown: false)
        dlgFontPopup.controlSize = .small
        populateFontFamilyPopup(dlgFontPopup, selectedFamily: activeFontFamily)

        let dlgSizeLbl = NSTextField(labelWithString: L.tr("editor.text_prompt.size_label"))
        dlgSizeLbl.font = NSFont.systemFont(ofSize: 12)
        dlgSizeLbl.frame = NSRect(x: 248, y: 58, width: 40, height: 20)

        let dlgSizeCombo = NSComboBox(frame: NSRect(x: 290, y: 55, width: 88, height: 24))
        dlgSizeCombo.controlSize = .small
        dlgSizeCombo.isEditable = true
        dlgSizeCombo.addItems(withObjectValues: Self.fontSizePresets.map { "\($0)" })
        dlgSizeCombo.stringValue = "\(Int(fontSize.rounded()))"

        let field = NSTextField(frame: NSRect(x: 0, y: 4, width: 378, height: 42))
        field.placeholderString = L.tr("editor.text_prompt.placeholder")
        field.font = MacScreenCapture.resolveFont(
            family: activeFontFamily,
            size: min(26.0, max(12.0, CGFloat(fontSize)))
        )
        field.textColor = activeColor

        let liveSync = TextPromptStyleProxy(
            fontPopup: dlgFontPopup,
            sizeCombo: dlgSizeCombo,
            textField: field
        )
        dlgFontPopup.target = liveSync
        dlgFontPopup.action = #selector(TextPromptStyleProxy.styleChanged)
        dlgSizeCombo.target = liveSync
        dlgSizeCombo.action = #selector(TextPromptStyleProxy.styleChanged)
        dlgSizeCombo.delegate = liveSync

        accessory.addSubview(dlgFontLbl)
        accessory.addSubview(dlgFontPopup)
        accessory.addSubview(dlgSizeLbl)
        accessory.addSubview(dlgSizeCombo)
        accessory.addSubview(field)

        alert.accessoryView = accessory
        alert.addButton(withTitle: L.tr("editor.text_prompt.add"))
        alert.addButton(withTitle: L.tr("editor.text_prompt.cancel"))
        alert.window.initialFirstResponder = field

        let response = withExtendedLifetime(liveSync) {
            alert.runModal()
        }
        guard response == .alertFirstButtonReturn else { return nil }

        // Sync any font/size adjustments made inside the text prompt back to the toolbar
        let chosenFam = (dlgFontPopup.selectedItem?.representedObject as? String) ?? ""
        activeFontFamily = chosenFam.isEmpty ? nil : chosenFam
        if let parsedSize = parseFontSizeString(dlgSizeCombo.stringValue) {
            fontSize = parsedSize
        }
        suppressStyleCallbacks = true
        populateFontFamilyPopup(fontFamilyPopup, selectedFamily: activeFontFamily)
        fontSizeCombo.stringValue = "\(Int(fontSize.rounded()))"
        suppressStyleCallbacks = false

        let trimmed = field.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        return trimmed.isEmpty ? nil : trimmed
    }

    /// Parses a user-entered font size string (such as `"24"` or `"24px"`) clamped to `8...200`.
    ///
    /// - Parameters:
    ///   - raw: Raw text from `NSComboBox`.
    /// - Returns: Validated float size, or `nil` if unparseable.
    /// - Throws: Never.
    /// - Example: `parseFontSizeString("24px")` -> `24.0`
    private func parseFontSizeString(_ raw: String) -> Float? {
        let cleaned = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "px", with: "", options: .caseInsensitive)
            .replacingOccurrences(of: "pt", with: "", options: .caseInsensitive)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard let val = Float(cleaned), val.isFinite else { return nil }
        return max(8.0, min(200.0, val))
    }

    /// Re-renders the active tab's composited image from `riftshot-core` and updates `canvasView`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after every annotation mutation or undo/redo.
    private func refreshRenderedImage() {
        reloadActiveTabCanvas(reRender: true)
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
        window?.makeFirstResponder(canvasView)
    }

    /// Updates the active stroke/fill/text color from `colorWell` and live-updates selected Text annotations.
    ///
    /// - Parameters:
    ///   - sender: `NSColorWell` emitting the change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `colorWell`.
    @objc private func colorChanged(_ sender: NSColorWell) {
        activeColor = sender.color
        updateSelectedTextAnnotationIfNeeded()
    }

    /// Updates stroke width independently from `strokePopup` without altering the user's chosen text font size.
    ///
    /// - Parameters:
    ///   - sender: `NSPopUpButton` emitting the change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `strokePopup`.
    @objc private func strokeSizeChanged(_ sender: NSPopUpButton) {
        let idx = max(0, min(Self.strokePresets.count - 1, sender.indexOfSelectedItem))
        strokeSize = Self.strokePresets[idx]
        window?.makeFirstResponder(canvasView)
    }

    /// Updates the active Text font family from `fontFamilyPopup` and live-updates selected Text annotations.
    ///
    /// - Parameters:
    ///   - sender: `NSPopUpButton` emitting the font family selection.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `fontFamilyPopup`.
    @objc private func fontFamilyChanged(_ sender: NSPopUpButton) {
        let chosen = (sender.selectedItem?.representedObject as? String) ?? ""
        activeFontFamily = chosen.isEmpty ? nil : chosen
        updateSelectedTextAnnotationIfNeeded()
        window?.makeFirstResponder(canvasView)
    }

    /// Applies typed or selected font size from `fontSizeCombo` and live-updates selected Text annotations.
    ///
    /// - Parameters:
    ///   - sender: `NSComboBox` emitting the font size edit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `fontSizeCombo`.
    @objc private func fontSizeEdited(_ sender: NSComboBox) {
        applyFontSizeFromCombo(sender)
        window?.makeFirstResponder(canvasView)
    }

    /// Responds immediately when the user picks a preset item from `fontSizeCombo`'s dropdown list.
    ///
    /// - Parameters:
    ///   - notification: Combo box selection notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit `NSComboBoxDelegate`.
    public func comboBoxSelectionDidChange(_ notification: Notification) {
        guard let combo = notification.object as? NSComboBox, combo === fontSizeCombo else { return }
        let idx = combo.indexOfSelectedItem
        if idx >= 0 && idx < Self.fontSizePresets.count {
            fontSize = Float(Self.fontSizePresets[idx])
            combo.stringValue = "\(Self.fontSizePresets[idx])"
            updateSelectedTextAnnotationIfNeeded()
        }
    }

    /// Validates and commits the current string in `combo` into `fontSize`.
    ///
    /// - Parameters:
    ///   - combo: Font size combo box.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyFontSizeFromCombo(fontSizeCombo)`
    private func applyFontSizeFromCombo(_ combo: NSComboBox) {
        if let parsed = parseFontSizeString(combo.stringValue) {
            fontSize = parsed
            combo.stringValue = "\(Int(parsed.rounded()))"
            updateSelectedTextAnnotationIfNeeded()
        } else {
            combo.stringValue = "\(Int(fontSize.rounded()))"
        }
    }

    /// Undoes the last edit in the active tab via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Undo button or configured Undo shortcut.
    @objc private func performUndo() {
        guard let tab = activeTab else { return }
        do {
            let res = try tab.session.undo()
            statusLabel.stringValue = res.changed
                ? L.tr("editor.status.undo_left", ["count": "\(res.undo_count)"])
                : L.tr("editor.status.undo_empty")
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Redoes the last undone edit in the active tab via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Redo button or configured Redo shortcut.
    @objc private func performRedo() {
        guard let tab = activeTab else { return }
        do {
            let res = try tab.session.redo()
            statusLabel.stringValue = res.changed
                ? L.tr("editor.status.redo_left", ["count": "\(res.redo_count)"])
                : L.tr("editor.status.redo_empty")
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Deletes the currently selected annotation in the active tab via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Delete button or configured Delete shortcut.
    @objc private func deleteSelected() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        do {
            try tab.session.delete(id: id)
            tab.selectedAnnotationID = nil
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
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        try? tab.session.reorder(id: id, opName: "bring_to_front")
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
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        try? tab.session.reorder(id: id, opName: "send_to_back")
        statusLabel.stringValue = L.tr("editor.status.back")
        refreshRenderedImage()
    }

    /// Copies the active tab's composited (burned-in) image to the macOS clipboard.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Copy button or configured Copy shortcut.
    @objc private func copyComposited() {
        guard let tab = activeTab else { return }
        do {
            let img = try tab.session.renderRGBA()
            try MacScreenCapture.copyImageToPasteboard(img)
            statusLabel.stringValue = L.tr("editor.status.copied")
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Appends the active tab's composited image to the Multi-Image Stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Send to Stitch button or configured shortcut.
    @objc private func sendToStitch() {
        guard let tab = activeTab else { return }
        do {
            let img = try tab.session.renderRGBA()
            onSendToStitch(img, tab.title)
            statusLabel.stringValue = L.tr("editor.status.sent_stitch")
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Renders all open panel tabs (with annotations burned in) and sends them directly to the Stitcher window.
    ///
    /// Enabled only when two or more panel tabs are open in the Editor window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Stitch Tabs button.
    @objc private func stitchAllOpenTabs() {
        guard tabs.count >= 2 else { return }
        do {
            var rendered: [(label: String, image: CoreImageData)] = []
            rendered.reserveCapacity(tabs.count)
            for tab in tabs {
                let img = try tab.session.renderRGBA()
                rendered.append((label: tab.title, image: img))
            }
            onStitchAllTabs(rendered)
            statusLabel.stringValue = L.tr(
                "editor.status.stitched_tabs",
                ["count": "\(rendered.count)"]
            )
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Saves the active tab's composited image as PNG, JPEG, or WebP via `NSSavePanel`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Save button or configured Save shortcut.
    @objc private func saveComposited() {
        guard let tab = activeTab else { return }
        do {
            let img = try tab.session.renderRGBA()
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

/// Helper target keeping the modal Text prompt's preview field synchronized with live Font Family & Size changes.
@MainActor
private final class TextPromptStyleProxy: NSObject, NSComboBoxDelegate {
    private unowned let fontPopup: NSPopUpButton
    private unowned let sizeCombo: NSComboBox
    private unowned let textField: NSTextField

    /// Creates a style synchronization proxy for the Text annotation prompt sheet.
    ///
    /// - Parameters:
    ///   - fontPopup: Prompt font family selector.
    ///   - sizeCombo: Prompt font size combo box.
    ///   - textField: Live text entry field whose display font updates automatically.
    /// - Returns: Initialized `TextPromptStyleProxy`.
    /// - Throws: Never.
    /// - Example: `TextPromptStyleProxy(fontPopup: p, sizeCombo: c, textField: f)`
    init(fontPopup: NSPopUpButton, sizeCombo: NSComboBox, textField: NSTextField) {
        self.fontPopup = fontPopup
        self.sizeCombo = sizeCombo
        self.textField = textField
    }

    /// Updates `textField.font` immediately whenever the user picks a font family or edits font size.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `fontPopup` and `sizeCombo`.
    @objc func styleChanged() {
        applyPreviewFont()
    }

    /// Synchronizes live preview font when selecting an item from the prompt's font size dropdown.
    ///
    /// - Parameters:
    ///   - notification: Combo box selection notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit `NSComboBoxDelegate`.
    func comboBoxSelectionDidChange(_ notification: Notification) {
        if let val = sizeCombo.objectValueOfSelectedItem as? String {
            sizeCombo.stringValue = val
        }
        applyPreviewFont()
    }

    /// Resolves the chosen font family and clamped preview size and applies it to `textField`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyPreviewFont()`
    private func applyPreviewFont() {
        let fam = (fontPopup.selectedItem?.representedObject as? String) ?? ""
        let raw = sizeCombo.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        let parsed = Double(raw) ?? 20.0
        let previewPt = CGFloat(max(12.0, min(26.0, parsed)))
        textField.font = MacScreenCapture.resolveFont(
            family: fam.isEmpty ? nil : fam,
            size: previewPt
        )
    }
}
