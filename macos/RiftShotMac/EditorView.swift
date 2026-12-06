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
    case pen
    case eraser
    case stepNumber
    case text
    case mosaicRect
    case mosaicBrush
    case blurRect
    case blurBrush
    case spotlight
    case mask
    case callout
    case crop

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
        case .pen: return "editor.tool.pen"
        case .eraser: return "editor.tool.eraser"
        case .stepNumber: return "editor.tool.step"
        case .text: return "editor.tool.text"
        case .mosaicRect: return "editor.tool.mosaic"
        case .mosaicBrush: return "editor.tool.mosaic_brush"
        case .blurRect: return "editor.tool.blur"
        case .blurBrush: return "editor.tool.blur_brush"
        case .spotlight: return "editor.tool.spotlight"
        case .mask: return "editor.tool.mask"
        case .callout: return "editor.tool.callout"
        case .crop: return "editor.tool.crop"
        }
    }
}

/// Shared single-window, multi-tab annotation editor adhering to `DESIGN.md`:
/// light Parchment tab strip (`#f5f5f7`, `44px`, `1px #e0e0e0` bottom hairline) → Parchment `sub-nav` (`#f5f5f7`)
/// hosting `configurator-option-chip` tool/style selectors → `#f5f5f7` Parchment stage with signature
/// product drop-shadow → Parchment `floating-sticky-bar` footer with Action Blue primary Save pill.
@MainActor
public final class EditorWindowController: NSWindowController, NSWindowDelegate {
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
    private var activeLineStyle: String = "solid"
    /// Bubble preset applied to new Callout annotations (`transparent_halo`, `solid_pill`, `light_card`).
    private var activeCalloutStyle: String = "light_card"
    private var activeFontFamily: String?
    private var fontSize: Float = 20.0
    private var styleDebounceWorkItem: DispatchWorkItem?

    private let tabBar = EditorTabBarView()
    private let scrollView = NSScrollView()
    private let canvasView = EditorCanvasView(imageWidth: 640, imageHeight: 400)
    private let statusLabel = NSTextField(labelWithString: "")

    private var toolButtons: [EditorTool: AppleActionButton] = [:]
    private let colorWell = NSColorWell()
    private let strokeLabel = NSTextField(labelWithString: "")
    private let strokeDropdown = AppleDropdownChip(size: .compact)
    private let lineStyleDropdown = AppleDropdownChip(size: .compact)
    private let fontLabel = NSTextField(labelWithString: "")
    private let fontFamilyDropdown = AppleDropdownChip(size: .compact)
    private let fontSizeLabel = NSTextField(labelWithString: "")
    private let fontSizeDropdown = AppleDropdownChip(size: .compact)
    private let calloutStyleDropdown = AppleDropdownChip(size: .compact)
    private let fontSizeInput = ApplePillInputView(
        initialText: "20",
        placeholder: "20",
        height: 26,
        textStyle: .navLink,
        tabularDigits: true
    )

    private let undoBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let redoBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let delBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let frontBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let backBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let copyBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let stitchBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let beautifyBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let beautifyPanel = BeautifyPanelView()
    private var beautifyDrawerHeight: CGFloat = 132
    private let stitchTabsBtn = AppleActionButton(style: .secondaryPill, size: .compact)
    private let saveBtn = AppleActionButton(style: .primary, size: .regular)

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
            contentRect: NSRect(x: 0, y: 0, width: 1080, height: 700),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        DesignWindow.configure(win, backgroundColor: DesignColors.canvasParchment)
        win.minSize = NSSize(width: 900, height: 540)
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
            let winW = max(1000, min(screenSize.width - 80, CGFloat(image.width) + 96))
            let winH = max(620, min(screenSize.height - 80, CGFloat(image.height) + 244))
            win.setContentSize(NSSize(width: winW, height: winH))
            win.center()
        }

        reloadActiveTabCanvas(reRender: true)
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        syncBeautifyPanel(for: activeTab)

        if tabs.count > 1 {
            setStatusText(
                L.tr("editor.status.tab_added", ["title": tabTitle, "count": "\(tabs.count)"])
            )
        } else {
            refreshReadyStatusLabel()
        }
        window?.makeFirstResponder(canvasView)
    }

    /// Confirms before closing the Editor window with unsaved annotation edits.
    ///
    /// - Parameters:
    ///   - sender: Editor window requesting close.
    /// - Returns: `true` to close, `false` when the user cancels.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func windowShouldClose(_ sender: NSWindow) -> Bool {
        guard tabs.contains(where: \.isDirty) else { return true }
        let alert = NSAlert()
        alert.messageText = L.tr("editor.unsaved.title")
        alert.informativeText = L.tr("editor.unsaved.message")
        alert.addButton(withTitle: L.tr("editor.unsaved.discard"))
        alert.addButton(withTitle: L.tr("settings.btn.cancel"))
        return alert.runModal() == .alertFirstButtonReturn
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

    /// Builds the light Parchment tab bar, Parchment `sub-nav` tool/style surface, `#f5f5f7` Parchment canvas,
    /// and Parchment `floating-sticky-bar` bottom action bar.
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI(in win: NSWindow) {
        let root = AppleTileView(backgroundColor: DesignColors.canvasParchment)
        root.translatesAutoresizingMaskIntoConstraints = true
        root.frame = win.contentView?.bounds ?? .zero
        root.autoresizingMask = [.width, .height]

        tabBar.translatesAutoresizingMaskIntoConstraints = false

        // Row 2: Parchment `sub-nav` hosting 13 `configurator-option-chip` tools + independent style controls
        let subNavTile = AppleTileView(
            backgroundColor: DesignColors.canvasParchment,
            bottomHairline: DesignColors.hairline
        )

        let toolBar = NSStackView()
        toolBar.orientation = .horizontal
        toolBar.alignment = .centerY
        toolBar.spacing = 4
        toolBar.edgeInsets = NSEdgeInsets(top: 8, left: 12, bottom: 4, right: 12)
        toolBar.translatesAutoresizingMaskIntoConstraints = false
        toolBar.setContentHuggingPriority(.required, for: .horizontal)

        for tool in EditorTool.allCases {
            let btn = AppleActionButton(
                title: L.tr(tool.i18nKey),
                style: .optionChip(selected: tool == activeTool),
                size: .compact
            ) { [weak self] in
                self?.selectTool(tool)
            }
            toolButtons[tool] = btn
            toolBar.addArrangedSubview(btn)
        }

        let toolScroll = NSScrollView()
        toolScroll.translatesAutoresizingMaskIntoConstraints = false
        toolScroll.drawsBackground = false
        toolScroll.borderType = .noBorder
        toolScroll.hasHorizontalScroller = true
        toolScroll.hasVerticalScroller = false
        toolScroll.autohidesScrollers = true
        toolScroll.documentView = toolBar

        let styleBar = NSStackView()
        styleBar.orientation = .horizontal
        styleBar.alignment = .centerY
        styleBar.spacing = 8
        styleBar.edgeInsets = NSEdgeInsets(top: 4, left: 12, bottom: 8, right: 12)
        styleBar.translatesAutoresizingMaskIntoConstraints = false

        colorWell.color = activeColor
        colorWell.target = self
        colorWell.action = #selector(colorChanged(_:))
        colorWell.translatesAutoresizingMaskIntoConstraints = false
        colorWell.widthAnchor.constraint(equalToConstant: 34).isActive = true
        colorWell.heightAnchor.constraint(equalToConstant: 24).isActive = true

        strokeDropdown.setOptions(
            Self.strokePresets.map { AppleDropdownOption(title: "\(Int($0))px", value: "\(Int($0))") },
            selectedIndex: 1
        )
        strokeDropdown.widthAnchor.constraint(equalToConstant: 72).isActive = true
        strokeDropdown.onSelect = { [weak self] idx, _ in
            guard let self else { return }
            let clamped = max(0, min(Self.strokePresets.count - 1, idx))
            self.strokeSize = Self.strokePresets[clamped]
            self.canvasView.eraserNibDiameter = CoreBridge.eraserNibDiameter(for: self.strokeSize)
            self.applyStyleToSelection()
        }

        populateLineStyleDropdown()
        lineStyleDropdown.widthAnchor.constraint(equalToConstant: 96).isActive = true
        lineStyleDropdown.onSelect = { [weak self] idx, _ in
            guard let self else { return }
            self.activeLineStyle = idx == 1 ? "dashed" : "solid"
            self.applyStyleToSelection()
        }

        let styleSep = AppleHairlineView(color: DesignColors.hairline)
        styleSep.widthAnchor.constraint(equalToConstant: 1).isActive = true
        styleSep.heightAnchor.constraint(equalToConstant: 18).isActive = true

        fontFamilyDropdown.widthAnchor.constraint(equalToConstant: 184).isActive = true
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)
        fontFamilyDropdown.onSelect = { [weak self] _, opt in
            guard let self else { return }
            self.activeFontFamily = opt.value.isEmpty ? nil : opt.value
            self.updateSelectedTextAnnotationIfNeeded()
            self.window?.makeFirstResponder(self.canvasView)
        }

        fontSizeDropdown.setOptions(
            Self.fontSizePresets.map { AppleDropdownOption(title: "\($0)px", value: "\($0)") },
            selectedIndex: Self.nearestFontSizePresetIndex(for: fontSize)
        )
        fontSizeDropdown.widthAnchor.constraint(equalToConstant: 72).isActive = true
        fontSizeDropdown.onSelect = { [weak self] idx, _ in
            guard let self, idx >= 0, idx < Self.fontSizePresets.count else { return }
            self.fontSize = Float(Self.fontSizePresets[idx])
            self.fontSizeInput.textField.stringValue = "\(Self.fontSizePresets[idx])"
            self.updateSelectedTextAnnotationIfNeeded()
            self.window?.makeFirstResponder(self.canvasView)
        }

        fontSizeInput.widthAnchor.constraint(equalToConstant: 52).isActive = true
        fontSizeInput.onCommit = { [weak self] raw in
            guard let self else { return }
            self.applyFontSizeString(raw)
            self.window?.makeFirstResponder(self.canvasView)
        }

        calloutStyleDropdown.setOptions(
            [
                AppleDropdownOption(title: L.tr("editor.callout_style.halo"), value: "transparent_halo"),
                AppleDropdownOption(title: L.tr("editor.callout_style.pill"), value: "solid_pill"),
                AppleDropdownOption(title: L.tr("editor.callout_style.card"), value: "light_card"),
            ],
            selectedIndex: 2
        )
        calloutStyleDropdown.widthAnchor.constraint(equalToConstant: 96).isActive = true
        calloutStyleDropdown.onSelect = { [weak self] _, opt in
            guard let self else { return }
            self.activeCalloutStyle = opt.value
            self.window?.makeFirstResponder(self.canvasView)
        }

        let styleSpacer = NSView()
        styleSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        styleBar.addArrangedSubview(colorWell)
        styleBar.addArrangedSubview(strokeLabel)
        styleBar.addArrangedSubview(strokeDropdown)
        styleBar.addArrangedSubview(lineStyleDropdown)
        styleBar.addArrangedSubview(styleSep)
        styleBar.addArrangedSubview(fontLabel)
        styleBar.addArrangedSubview(fontFamilyDropdown)
        styleBar.addArrangedSubview(fontSizeLabel)
        styleBar.addArrangedSubview(fontSizeDropdown)
        styleBar.addArrangedSubview(fontSizeInput)
        styleBar.addArrangedSubview(calloutStyleDropdown)
        styleBar.addArrangedSubview(styleSpacer)

        subNavTile.addSubview(toolScroll)
        subNavTile.addSubview(styleBar)

        NSLayoutConstraint.activate([
            toolScroll.topAnchor.constraint(equalTo: subNavTile.topAnchor),
            toolScroll.leadingAnchor.constraint(equalTo: subNavTile.leadingAnchor),
            toolScroll.trailingAnchor.constraint(equalTo: subNavTile.trailingAnchor),
            toolScroll.heightAnchor.constraint(equalToConstant: 38),
            toolBar.heightAnchor.constraint(equalTo: toolScroll.heightAnchor),

            styleBar.topAnchor.constraint(equalTo: toolScroll.bottomAnchor),
            styleBar.leadingAnchor.constraint(equalTo: subNavTile.leadingAnchor),
            styleBar.trailingAnchor.constraint(equalTo: subNavTile.trailingAnchor),
            styleBar.bottomAnchor.constraint(equalTo: subNavTile.bottomAnchor),
        ])

        // Center Parchment Studio Canvas (`#f5f5f7`)
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = true
        scrollView.backgroundColor = DesignColors.canvasParchment
        scrollView.documentView = canvasView
        scrollView.allowsMagnification = true
        scrollView.minMagnification = 0.1
        scrollView.maxMagnification = 8

        // Bottom Bar (`floating-sticky-bar`: `#f5f5f7` + 1px `#e0e0e0` top hairline)
        let bottomTile = AppleTileView(
            backgroundColor: DesignColors.canvasParchment,
            topHairline: DesignColors.hairline
        )

        undoBtn.onPress = { [weak self] in self?.performUndo() }
        redoBtn.onPress = { [weak self] in self?.performRedo() }
        delBtn.onPress = { [weak self] in self?.deleteSelected() }
        frontBtn.onPress = { [weak self] in self?.bringSelectedToFront() }
        backBtn.onPress = { [weak self] in self?.sendSelectedToBack() }
        copyBtn.onPress = { [weak self] in
            self?.copyComposited(allowOptionOverride: true)
        }
        stitchBtn.onPress = { [weak self] in self?.sendToStitch() }
        stitchTabsBtn.onPress = { [weak self] in self?.stitchAllOpenTabs() }
        beautifyBtn.onPress = { [weak self] in self?.toggleBeautifyDrawer() }
        saveBtn.keyEquivalent = "\r"
        saveBtn.onPress = { [weak self] in
            self?.saveComposited(allowOptionOverride: true)
        }

        statusLabel.lineBreakMode = .byTruncatingTail
        statusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let bottomSpacer = NSView()
        bottomSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        let bottomBar = NSStackView(views: [
            undoBtn,
            redoBtn,
            delBtn,
            frontBtn,
            backBtn,
            statusLabel,
            bottomSpacer,
            copyBtn,
            stitchBtn,
            stitchTabsBtn,
            saveBtn,
        ])
        bottomBar.orientation = .horizontal
        bottomBar.alignment = .centerY
        bottomBar.spacing = 6
        bottomBar.translatesAutoresizingMaskIntoConstraints = false
        bottomTile.addSubview(bottomBar)
        beautifyPanel.isHidden = true
        beautifyPanel.onConfigChange = { [weak self] newConfig in
            self?.applyBeautifyConfig(newConfig)
        }
        root.addSubview(beautifyPanel)

        root.addSubview(tabBar)
        root.addSubview(subNavTile)
        root.addSubview(scrollView)
        root.addSubview(bottomTile)

        NSLayoutConstraint.activate([
            tabBar.topAnchor.constraint(equalTo: root.topAnchor),
            tabBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            tabBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            subNavTile.topAnchor.constraint(equalTo: tabBar.bottomAnchor),
            subNavTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            subNavTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            scrollView.topAnchor.constraint(equalTo: subNavTile.bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            scrollView.bottomAnchor.constraint(equalTo: bottomTile.topAnchor),

            bottomTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bottomTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottomTile.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            bottomTile.heightAnchor.constraint(equalToConstant: 56),

            bottomBar.leadingAnchor.constraint(equalTo: bottomTile.leadingAnchor, constant: 12),
            beautifyPanel.heightAnchor.constraint(equalToConstant: beautifyDrawerHeight),
            beautifyPanel.bottomAnchor.constraint(equalTo: bottomTile.topAnchor),
            beautifyPanel.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            beautifyPanel.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottomBar.trailingAnchor.constraint(equalTo: bottomTile.trailingAnchor, constant: -12),
            bottomBar.centerYAnchor.constraint(equalTo: bottomTile.centerYAnchor),
        ])

        win.contentView = root
            beautifyPanel.isHidden = true
    }

    /// Populates `lineStyleDropdown` with localized Solid and Dashed options while preserving selection.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateLineStyleDropdown()`
    private func populateLineStyleDropdown() {
        lineStyleDropdown.setOptions(
            [
                AppleDropdownOption(title: L.tr("editor.line_style.solid"), value: "solid"),
                AppleDropdownOption(title: L.tr("editor.line_style.dashed"), value: "dashed"),
            ],
            selectedIndex: activeLineStyle == "dashed" ? 1 : 0
        )
    }

    /// Populates `fontFamilyDropdown` with localized `"System Default"` followed by installed macOS families.
    ///
    /// - Parameters:
    ///   - selectedFamily: Optional currently selected font family name (`nil` selects System Default).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateFontFamilyDropdown(selectedFamily: activeFontFamily)`
    private func populateFontFamilyDropdown(selectedFamily: String?) {
        var opts = [AppleDropdownOption(title: L.tr("editor.font_default"), value: "")]
        var selectedIdx = 0
        for (idx, fam) in installedFontFamilies.enumerated() {
            opts.append(AppleDropdownOption(title: fam, value: fam))
            if fam == selectedFamily {
                selectedIdx = idx + 1
            }
        }
        fontFamilyDropdown.setOptions(opts, selectedIndex: selectedIdx)
    }

    /// Applies `finePrint` muted styling to `statusLabel`.
    ///
    /// - Parameters:
    ///   - text: Status hint string.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `setStatusText("Copied composited image")`
    private func setStatusText(_ text: String) {
        statusLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            text,
            color: DesignColors.inkMuted48,
            tabularDigits: true
        )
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
        strokeLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.stroke_size"),
            color: DesignColors.inkMuted48
        )
        fontLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.font_family"),
            color: DesignColors.inkMuted48
        )
        fontSizeLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.font_size"),
            color: DesignColors.inkMuted48
        )
        populateLineStyleDropdown()
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)

        undoBtn.title = L.tr("editor.undo")
        redoBtn.title = L.tr("editor.redo")
        delBtn.title = L.tr("editor.delete")
        frontBtn.title = L.tr("editor.front")
        backBtn.title = L.tr("editor.back")
        copyBtn.title = L.tr("editor.copy")
        copyBtn.toolTip = AppStateManager.shared.copyTooltipText()
        stitchBtn.title = L.tr("editor.send_to_stitch")
        saveBtn.title = L.tr("editor.save")
        saveBtn.toolTip = AppStateManager.shared.saveTooltipText()
        beautifyBtn.title = L.tr("editor.beautify.title")
        beautifyPanel.refreshLocalizedStrings()

        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
    }

    /// Toggles the compact Beautify drawer above the bottom bar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by `beautifyBtn`.
    private func toggleBeautifyDrawer() {
        beautifyPanel.isHidden.toggle()
        if beautifyPanel.isHidden == false {
            syncBeautifyPanel(for: activeTab)
        }
    }

    /// Mirrors `tab`'s remembered beautify configuration into the drawer controls.
    ///
    /// - Parameters:
    ///   - tab: Active panel tab whose configuration should be mirrored (`nil` clears the drawer).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `selectTab`, `addTab`, and `toggleBeautifyDrawer`.
    private func syncBeautifyPanel(for tab: EditorTabItem?) {
        guard let tab else {
            beautifyPanel.config = BeautifyConfigDTO()
            beautifyPanel.enabled = false
            return
        }
        let cfg = tab.beautifyConfig ?? BeautifyConfigDTO()
        beautifyPanel.config = cfg
        beautifyPanel.enabled = tab.beautifyConfig != nil
    }

    /// Stores a drawer-edited configuration on the active tab and keeps the drawer enabled.
    ///
    /// - Parameters:
    ///   - newConfig: Configuration edited in the Beautify drawer.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `beautifyPanel.onConfigChange`.
    private func applyBeautifyConfig(_ newConfig: BeautifyConfigDTO) {
        guard let tab = activeTab else { return }
        tab.beautifyConfig = newConfig
        beautifyPanel.enabled = true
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
        setStatusText(
            L.tr(
                "editor.status.ready",
                ["tool": L.tr(activeTool.i18nKey), "undo": undoShort, "copy": copyShort]
            )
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
        tabBar.onMoveTab = { [weak self] id, index in
            self?.moveTab(id: id, to: index)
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
        canvasView.onBeginSelectionDrag = { [weak self] in
            self?.beginSelectionDrag()
        }
        canvasView.onExportDragFile = { [weak self] in
            self?.exportDragFile()
        }
        canvasView.onEndSelectionDrag = { [weak self] in
            self?.endSelectionDrag()
        }
        canvasView.onResizeSelected = { [weak self] handle, dx, dy in
            self?.handleResizeSelected(handle: handle, dx: dx, dy: dy)
        }
        canvasView.onDoubleClick = { [weak self] in
            self?.editSelectedText()
        }
        canvasView.onMarqueeSelect = { [weak self] rect in
            self?.selectAnnotations(in: rect)
        }
        canvasView.onUndoShortcut = { [weak self] in self?.performUndo() }
        canvasView.onRedoShortcut = { [weak self] in self?.performRedo() }
        canvasView.onDeleteShortcut = { [weak self] in self?.deleteSelected() }
        canvasView.onRotateShortcut = { [weak self] in self?.transformActiveTab(flip: false) }
        canvasView.onFlipShortcut = { [weak self] in self?.transformActiveTab(flip: true) }
        canvasView.onCopyShortcut = { [weak self] in self?.handleCopyShortcut() }
        canvasView.onSaveShortcut = { [weak self] in self?.saveComposited(allowOptionOverride: false) }
        canvasView.onSendToStitchShortcut = { [weak self] in self?.sendToStitch() }
        canvasView.onCloseTabShortcut = { [weak self] in
            if let id = self?.activeTab?.id {
                self?.closeTab(id: id)
            }
        }
        canvasView.onZoomCommand = { [weak self] command in
            self?.applyCanvasZoom(command)
        }
    }

    /// Writes the active tab composite to a temporary PNG for a file drag.
    ///
    /// - Parameters: None.
    /// - Returns: The file URL, or `nil` when there is no image.
    /// - Throws: Never.
    /// - Example: Assigned to `canvasView.onExportDragFile`.
    private func exportDragFile() -> URL? {
        guard let tab = activeTab,
              let rendered = try? tab.session.renderRGBA(),
              let png = try? CoreBridge.encode(
                image: rendered,
                format: "png",
                quality: 100,
                outputQuality: .original
              )
        else { return nil }
        return MacScreenCapture.writeTempPng(png)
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
        current.magnification = scrollView.magnification
    }

    /// Zooms the active canvas and stores the magnification on the active tab.
    ///
    /// - Parameters:
    ///   - command: Fit, actual size, or a multiplicative zoom. Wheel and pinch anchors are window points.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyCanvasZoom(.fit)`
    private func applyCanvasZoom(_ command: EditorCanvasZoomCommand) {
        switch command {
        case let .multiply(factor, windowPoint):
            let next = min(8, max(0.1, scrollView.magnification * factor))
            let anchor = windowPoint.map { scrollView.convert($0, from: nil) } ?? canvasZoomAnchor()
            scrollView.setMagnification(next, centeredAt: anchor)
        case .fit:
            let doc = canvasView.frame.size
            let viewport = scrollView.contentView.frame.size
            guard doc.width > 1, doc.height > 1, viewport.width > 1, viewport.height > 1 else { return }
            let fit = min(viewport.width / doc.width, viewport.height / doc.height, 1)
            scrollView.setMagnification(max(0.1, fit), centeredAt: canvasZoomAnchor())
        case .actual:
            scrollView.setMagnification(1, centeredAt: canvasZoomAnchor())
        }
        activeTab?.magnification = scrollView.magnification
        let percent = Int((scrollView.magnification * 100).rounded())
        setStatusText(L.tr("editor.status.zoom", ["percent": String(percent)]))
    }

    /// Returns the canvas center in the scroll view's coordinate system.
    ///
    /// - Parameters: None.
    /// - Returns: Center point used when a zoom shortcut has no cursor anchor.
    /// - Throws: Never.
    /// - Example: `scrollView.setMagnification(1, centeredAt: canvasZoomAnchor())`
    private func canvasZoomAnchor() -> NSPoint {
        NSPoint(x: scrollView.bounds.midX, y: scrollView.bounds.midY)
    }

    /// Copies the session composite into the active tab cache while the canvas is showing drag pixels.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session leaves the previous cache in place.
    /// - Example: `storeLiveCompositeIfNeeded()`
    private func storeLiveCompositeIfNeeded() {
        guard canvasView.hasLivePixels, let tab = activeTab else { return }
        guard let rendered = try? tab.session.renderRGBA() else { return }
        tab.cachedCGImage = rendered.toCGImage()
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
        storeLiveCompositeIfNeeded()
        saveCurrentTabScrollOrigin()
        activeTabID = id
        reloadActiveTabCanvas(reRender: false)
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
        syncBeautifyPanel(for: activeTab)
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
        if tabs[idx].isDirty {
            let alert = NSAlert()
            alert.messageText = L.tr("editor.unsaved.title")
            alert.informativeText = L.tr("editor.unsaved.message")
            alert.addButton(withTitle: L.tr("editor.unsaved.discard"))
            alert.addButton(withTitle: L.tr("common.cancel"))
            if alert.runModal() != .alertFirstButtonReturn {
                return
            }
        }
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
        syncBeautifyPanel(for: activeTab)
    }

    /// Moves the panel tab `id` to `index` and activates it. Stitch Tabs follows this order.
    ///
    /// - Parameters:
    ///   - id: Tab UUID to move.
    ///   - index: Destination index in the final tab order.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `moveTab(id: tab.id, to: 0)`
    private func moveTab(id: UUID, to index: Int) {
        guard let from = tabs.firstIndex(where: { $0.id == id }) else { return }
        storeLiveCompositeIfNeeded()
        if from != index, tabs.indices.contains(index) {
            let item = tabs.remove(at: from)
            tabs.insert(item, at: index)
        }
        if activeTabID != id {
            saveCurrentTabScrollOrigin()
            activeTabID = id
            reloadActiveTabCanvas(reRender: false)
        }
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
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
        syncCanvasSelection(tab: tab)
        scrollView.magnification = tab.magnification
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
            func redactionPixels(_ stroke: Float) -> UInt32 {
                let curve: [(Float, Float)] = [
                    (2, 10), (3, 16), (5, 22), (8, 30), (14, 42), (22, 56),
                ]
                let width = min(32, max(1, stroke))
                if width <= curve[0].0 { return UInt32(curve[0].1) }
                for index in 0..<(curve.count - 1) {
                    let (x0, y0) = curve[index]
                    let (x1, y1) = curve[index + 1]
                    if width <= x1 {
                        let t = (width - x0) / (x1 - x0)
                        return UInt32((y0 + (y1 - y0) * t).rounded())
                    }
                }
                return 56
            }
            var jsonPayload: String?
            switch activeTool {
            case .select:
                return
            case .spotlight:
                guard width >= 4, height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "spotlight",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "mask_color": ["r": 0, "g": 0, "b": 0, "a": 90],
                ])
            case .mask:
                guard width >= 4, height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "mask",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "mask_color": ["r": 0, "g": 0, "b": 0, "a": 120],
                ])
            case .crop:
                guard width >= 2, height >= 2 else { return }
                try tab.session.crop(x: Int32(minX), y: Int32(minY), width: UInt32(width), height: UInt32(height))
                tab.selectedAnnotationID = nil
                tab.extraSelectedIDs.removeAll()
                tabBar.reload(tabs: tabs, activeTabID: activeTabID)
                updateWindowTitleAndStitchTabsState()
                refreshRenderedImage()
                return
            case .rect:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "rect",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                    "corner_radius": Float(0),
                ])
            case .roundedRect:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "rect",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                    "corner_radius": Float(10),
                ])
            case .ellipse:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "ellipse",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                ])
            case .line:
                jsonPayload = try encodeDict([
                    "type": "line",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(last.x), "y": Float(last.y)],
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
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
                    "line_style": activeLineStyle,
                ])
            case .pen:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "pen",
                    "points": pts,
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                ])
            case .eraser:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "eraser",
                    "points": pts,
                    "stroke_width": Float(CoreBridge.eraserNibDiameter(for: strokeSize)),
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
                presentInlineTextEditor(
                    anchor: first,
                    width: max(160, CGFloat(width)),
                    height: max(24, CGFloat(height)),
                    style: .transparentHalo,
                    commit: { [self] text, family, size in
                        jsonPayload = try buildTextAnnotationJSON(
                            x: Float(first.x),
                            y: Float(first.y),
                            text: text,
                            fontFamily: family,
                            fontSize: size,
                            color: activeColor
                        )
                    }
                )
            case .callout:
                guard width >= 24 && height >= 12 else { return }
                // Drag starts at the target control (tail tip) and ends where the
                // bubble body should appear; the bubble anchors at the drag end.
                presentInlineTextEditor(
                    anchor: first,
                    width: max(160, CGFloat(width)),
                    height: max(24, CGFloat(height)),
                    style: .lightCard,
                    commit: { [self] text, family, size in
                        jsonPayload = try buildCalloutAnnotationJSON(
                            x: minX, y: minY,
                            text: text,
                            fontFamily: family,
                            fontSize: size,
                            color: activeColor,
                            tailTip: first,
                            style: activeCalloutStyle
                        )
                    }
                )
            case .mosaicRect:
                guard width >= 4 && height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "mosaic_rect",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "block_size": redactionPixels(strokeSize),
                ])
            case .mosaicBrush:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "mosaic_brush",
                    "points": pts,
                    "radius": max(8, strokeSize),
                    "block_size": redactionPixels(strokeSize),
                ])
            case .blurRect:
                guard width >= 4 && height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "blur_rect",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "radius": redactionPixels(strokeSize),
                ])
            case .blurBrush:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "blur_brush",
                    "points": pts,
                    "brush_radius": max(8, strokeSize),
                    "blur_radius": redactionPixels(strokeSize),
                ])
            }

            if let json = jsonPayload {
                let added = try tab.session.addAnnotationJSON(json)
                tab.selectedAnnotationID = added.id
                tab.extraSelectedIDs.removeAll()
                setStatusText(
                    L.tr("editor.status.added", ["id": "\(added.id)", "next": "\(added.next_step_number)"])
                )
                tab.isDirty = true
                refreshRenderedImage()
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Mounts the inline WYSIWYG text editor at `anchor` canvas pixels and routes its commit callback.
    ///
    /// The overlay commits through `commit` (which assigns `jsonPayload` inside the enclosing
    /// `do` block so the shared add/refresh tail runs unchanged); cancelling leaves the payload
    /// `nil` and the gesture is dropped.
    ///
    /// - Parameters:
    ///   - anchor: Drag start / click position in image pixels.
    ///   - width: Preferred editable width in pixels.
    ///   - height: Preferred editable height in pixels.
    ///   - style: `TextBoxStyleBridge` for the committed annotation.
    ///   - commit: Builds the JSON payload from the typed text, family, and size.
    /// - Returns: None.
    /// - Throws: Never; payload serialization errors surface in the enclosing `catch`.
    /// - Example: Called for the `.text` and `.callout` tool cases.
    private func presentInlineTextEditor(
        anchor: CGPoint,
        width: CGFloat,
        height: CGFloat,
        style: TextBoxStyleBridge,
        commit: @escaping (String, String?, Float) throws -> Void
    ) {
        let overlay = InlineTextEditorOverlay(
            fontFamily: activeFontFamily,
            fontSize: CGFloat(fontSize),
            color: activeColor,
            style: style
        )
        overlay.onCommit = { [weak self] result in
            self?.syncToolbarAfterTextPrompt(fontFamily: result.fontFamily, fontSize: result.fontSize)
            do {
                try commit(result.text ?? "", result.fontFamily, result.fontSize)
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        overlay.onCancel = { [weak self] in
            self?.setStatusText(L.tr("editor.status.none_selected"))
        }
        overlay.start(on: canvasView, anchor: anchor, width: width, height: height)
    }

    /// Synchronizes toolbar font family & font size controls after confirming text input.
    ///
    /// - Parameters:
    ///   - fontFamily: Chosen font family name (`nil` for System Default).
    ///   - fontSize: Chosen font size in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `syncToolbarAfterTextPrompt(fontFamily: "Menlo", fontSize: 24)`
    private func syncToolbarAfterTextPrompt(fontFamily: String?, fontSize newSize: Float) {
        suppressStyleCallbacks = true
        defer { suppressStyleCallbacks = false }
        activeFontFamily = fontFamily
        fontSize = newSize
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)
        fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
        fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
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
            "padding": Float(6),
            "corner_radius": Float(4),
        ]
        if let fam = fontFamily, !fam.isEmpty {
            dict["font_family"] = fam
        }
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

    /// Builds the JSON payload for a `Callout` speech-bubble annotation.
    ///
    /// - Parameters:
    ///   - x: Bubble body anchor X in pixels.
    ///   - y: Bubble body anchor Y in pixels.
    ///   - text: UTF-8 bubble text.
    ///   - fontFamily: Optional macOS font family name.
    ///   - fontSize: Character size in pixels.
    ///   - color: Foreground `NSColor`.
    ///   - tailTip: Apex point the bubble tail points at.
    /// - Returns: Serialized JSON string ready for `riftshot_session_add_json`.
    /// - Throws: `CoreBridgeError` if JSON serialization fails.
    /// - Example: `try buildCalloutAnnotationJSON(x: 20, y: 20, text: "Hi", fontFamily: nil, fontSize: 24, color: .red, tailTip: CGPoint(x: 5, y: 5))`
    private func buildCalloutAnnotationJSON(
        x: Float,
        y: Float,
        text: String,
        fontFamily: String?,
        fontSize: Float,
        color: NSColor,
        tailTip: CGPoint,
        style: String
    ) throws -> String {
        let dtoColor = RgbaColorDTO.from(nsColor: color)
        var dict: [String: Any] = [
            "type": "callout",
            "x": x,
            "y": y,
            "text": text,
            "font_size": fontSize,
            "text_color": colorDict(dtoColor),
            "padding": Float(6),
            "corner_radius": Float(8),
            "style": style,
            "tail_tip": ["x": Float(tailTip.x), "y": Float(tailTip.y)],
        ]
        if let fam = fontFamily, !fam.isEmpty {
            dict["font_family"] = fam
        }
        if let bmp = MacScreenCapture.rasterizeNativeText(
            text,
            fontFamily: fontFamily,
            fontSize: CGFloat(fontSize),
            color: color
        ) {
            dict["raster_bitmap"] = [
                "width": bmp.width,
                "height": bmp.height,
                "rgba": bmp.rgba.base64EncodedString(),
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
        let extend = NSApp.currentEvent?.modifierFlags.contains(.shift) == true
        do {
            let hit = try tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: 8.0)
            if extend {
                applyExtendedSelection(tab: tab, hit: hit)
            } else {
                tab.extraSelectedIDs.removeAll()
                tab.selectedAnnotationID = hit
            }
            syncCanvasSelection(tab: tab)
            let selectedCount = (tab.selectedAnnotationID == nil ? 0 : 1) + tab.extraSelectedIDs.count
            if let id = tab.selectedAnnotationID {
                syncStyleControlsIfTextSelected(tab: tab, id: id)
                setStatusText(
                    selectedCount > 1
                        ? L.tr("editor.status.selected_multi", ["id": "\(id)", "count": "\(selectedCount)"])
                        : L.tr("editor.status.selected", ["id": "\(id)"])
                )
                return true
            }
            setStatusText(L.tr("editor.status.none_selected"))
            return false
        } catch {
            return false
        }
    }

    /// Pushes the active tab's selection into `canvasView` so the Select tool draws FastStone-style black dashed outlines.
    ///
    /// Recomputes view-space selection outlines (`.rect` or `.line`) for every selected id via
    /// `riftshot_session_selection_outline`, then invalidates the canvas.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab whose selection state changed.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `handleSelectHit(at:)` and after delete/reorder operations.
    private func syncCanvasSelection(tab: EditorTabItem) {
        let ids = (tab.selectedAnnotationID.map { [$0] } ?? []) + tab.extraSelectedIDs
        let pad = EditorCanvasView.pedestalPadding
        var outlines: [CanvasSelectionOutline] = []
        for id in ids {
            guard let outline = try? tab.session.selectionOutline(id: id) else { continue }
            switch outline {
            case let .rect(x, y, w, h):
                outlines.append(
                    .rect(NSRect(x: pad + CGFloat(x), y: pad + CGFloat(y), width: CGFloat(w), height: CGFloat(h)))
                )
            case let .line(start, end):
                outlines.append(
                    .line(
                        NSPoint(x: pad + CGFloat(start.x), y: pad + CGFloat(start.y)),
                        NSPoint(x: pad + CGFloat(end.x), y: pad + CGFloat(end.y))
                    )
                )
            }
        }
        canvasView.selectedOutlines = outlines
        canvasView.needsDisplay = true
    }

    /// Adds or removes `hit` from the shift-click selection.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab whose selection state is updated.
    ///   - hit: Annotation identifier under the pointer, or `nil` when clicking empty space.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyExtendedSelection(tab: tab, hit: hitID)`
    private func applyExtendedSelection(tab: EditorTabItem, hit: UInt64?) {
        guard let hit else { return }
        if tab.selectedAnnotationID == hit {
            tab.selectedAnnotationID = tab.extraSelectedIDs.popLast()
            return
        }
        if let index = tab.extraSelectedIDs.firstIndex(of: hit) {
            tab.extraSelectedIDs.remove(at: index)
            return
        }
        if tab.selectedAnnotationID == nil {
            tab.selectedAnnotationID = hit
        } else {
            tab.extraSelectedIDs.append(hit)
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
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
            fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
        }
        let fam = kind["font_family"] as? String
        activeFontFamily = (fam?.isEmpty == false) ? fam : nil
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)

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
    /// - Example: Called after changing `fontFamilyDropdown`, `fontSizeInput`, or `colorWell`.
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

        let apply = { [weak self] in
            guard let self, let tab = self.activeTab, let id = tab.selectedAnnotationID else { return }
            do {
                try tab.session.beginGesture()
                let updatedJSON = try self.buildTextAnnotationJSON(
                    x: x,
                    y: y,
                    text: text,
                    fontFamily: self.activeFontFamily,
                    fontSize: self.fontSize,
                    color: self.activeColor
                )
                try tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: updatedJSON)
                try tab.session.endGesture()
                tab.isDirty = true
                self.refreshRenderedImage()
                let fontName = self.activeFontFamily ?? L.tr("editor.font_default")
                self.setStatusText(
                    L.tr("editor.status.text_updated", ["font": fontName, "size": "\(Int(self.fontSize.rounded()))"])
                )
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        styleDebounceWorkItem?.cancel()
        let workItem = DispatchWorkItem(block: apply)
        styleDebounceWorkItem = workItem
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: workItem)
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
        guard let tab = activeTab else { return }
        var ids: [UInt64] = []
        if let id = tab.selectedAnnotationID {
            ids.append(id)
        }
        ids.append(contentsOf: tab.extraSelectedIDs)
        guard !ids.isEmpty else { return }
        do {
            for id in ids {
                try tab.session.move(id: id, dx: Float(dx), dy: Float(dy))
            }
            if ids.count >= 2 {
                refreshRenderedImage()
                return
            }
            if let patch = try? tab.session.patchDrag() {
                if patch.width > 0 && patch.height > 0 {
                    let applied = canvasView.patchImage(
                        x: Int(patch.x),
                        y: Int(patch.y),
                        width: Int(patch.width),
                        height: Int(patch.height),
                        rgba: patch.rgba
                    )
                    if applied {
                        syncCanvasSelection(tab: tab)
                    } else {
                        refreshRenderedImage()
                    }
                } else {
                    syncCanvasSelection(tab: tab)
                }
            } else {
                refreshRenderedImage()
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Resizes the selected annotation through a named handle.
    ///
    /// - Parameters:
    ///   - handle: Snake-case resize handle name (e.g. `"bottom_right"`, `"line_start"`).
    ///   - dx: Horizontal delta in pixels.
    ///   - dy: Vertical delta in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called while dragging a selection handle.
    private func handleResizeSelected(handle: String, dx: CGFloat, dy: CGFloat) {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        do {
            try tab.session.resize(id: id, handleName: handle, dx: Float(dx), dy: Float(dy))
            if let patch = try? tab.session.patchDrag() {
                if patch.width > 0 && patch.height > 0 {
                    _ = canvasView.patchImage(
                        x: Int(patch.x),
                        y: Int(patch.y),
                        width: Int(patch.width),
                        height: Int(patch.height),
                        rgba: patch.rgba
                    )
                }
            }
            tab.isDirty = true
            syncCanvasSelection(tab: tab)
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Opens one undo group for the selection drag that is about to start.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session is reported with an alert.
    /// - Example: Called from `EditorCanvasView.mouseDown`.

    /// Opens the text prompt pre-filled with the selected Text annotation for inline re-editing.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked on double-click over a selected Text annotation.
    private func editSelectedText() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              (kind["type"] as? String) == "text",
              let text = kind["text"] as? String,
              let x = (kind["x"] as? NSNumber)?.floatValue,
              let y = (kind["y"] as? NSNumber)?.floatValue
        else { return }
        let family = kind["font_family"] as? String
        let size = (kind["font_size"] as? NSNumber)?.floatValue ?? fontSize
        guard let prompt = EditorTextPromptPanel.runModal(
            installedFontFamilies: installedFontFamilies,
            initialFontFamily: family,
            initialFontSize: size,
            textColor: activeColor,
            initialText: text
        ) else { return }
        syncToolbarAfterTextPrompt(fontFamily: prompt.fontFamily, fontSize: prompt.fontSize)
        do {
            let json = try buildTextAnnotationJSON(
                x: x,
                y: y,
                text: prompt.text,
                fontFamily: prompt.fontFamily,
                fontSize: prompt.fontSize,
                color: activeColor
            )
            try tab.session.updateAnnotationJSON(id: id, kindJSON: json)
            tab.isDirty = true
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Applies the active color, stroke width, and line style to every selected stylable annotation.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after changing color, stroke, or dash controls.
    private func applyStyleToSelection() {
        guard let tab = activeTab else { return }
        var ids = tab.selectedAnnotationID.map { [$0] } ?? []
        ids.append(contentsOf: tab.extraSelectedIDs)
        guard !ids.isEmpty else { return }
        do {
            try tab.session.beginGesture()
            for id in ids {
                guard var kind = findAnnotationKindDict(in: tab.session, id: id) else { continue }
                let type = kind["type"] as? String
                let colorKey: String? = switch type {
                case "rect", "ellipse": "stroke_color"
                case "step_number": "fill_color"
                case "line", "arrow", "pen", "highlighter", "text": "color"
                default: nil
                }
                if let colorKey {
                    kind[colorKey] = colorDict(RgbaColorDTO.from(nsColor: activeColor))
                }
                if type == "rect" || type == "ellipse" || type == "line" || type == "arrow" {
                    kind["stroke_width"] = strokeSize
                    kind["line_style"] = activeLineStyle
                }
                if type == "pen" || type == "highlighter" {
                    kind["stroke_width"] = strokeSize
                }
                let json = try encodeDict(kind)
                try tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: json)
            }
            try tab.session.endGesture()
            tab.isDirty = true
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Selects every annotation whose geometry intersects the marquee rectangle.
    ///
    /// - Parameters:
    ///   - rect: Marquee rectangle in image coordinates.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after a Select-tool rubber-band drag.
    private func selectAnnotations(in rect: NSRect) {
        guard let tab = activeTab,
              let data = try? tab.session.snapshotJSON(),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = root["items"] as? [[String: Any]]
        else { return }
        var selected: [UInt64] = []
        for item in items {
            guard let id = (item["id"] as? NSNumber)?.uint64Value,
                  let kind = item["kind"] as? [String: Any],
                  let type = kind["type"] as? String
            else { continue }
            let frame: NSRect? = switch type {
            case "rect", "ellipse", "mosaic_rect", "blur_rect", "spotlight", "mask":
                if let x = (kind["x"] as? NSNumber)?.floatValue,
                   let y = (kind["y"] as? NSNumber)?.floatValue,
                   let w = (kind["width"] as? NSNumber)?.floatValue,
                   let h = (kind["height"] as? NSNumber)?.floatValue
                { NSRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h)) } else { nil }
            case "line", "arrow":
                if let s = kind["start"] as? [String: Any], let e = kind["end"] as? [String: Any],
                   let x0 = (s["x"] as? NSNumber)?.floatValue,
                   let y0 = (s["y"] as? NSNumber)?.floatValue,
                   let x1 = (e["x"] as? NSNumber)?.floatValue,
                   let y1 = (e["y"] as? NSNumber)?.floatValue
                {
                    NSRect(x: CGFloat(min(x0, x1)), y: CGFloat(min(y0, y1)),
                           width: CGFloat(abs(x1 - x0)), height: CGFloat(abs(y1 - y0)))
                } else { nil }
            case "step_number":
                if let c = kind["center"] as? [String: Any],
                   let x = (c["x"] as? NSNumber)?.floatValue,
                   let y = (c["y"] as? NSNumber)?.floatValue
                { NSRect(x: CGFloat(x), y: CGFloat(y), width: 1, height: 1) } else { nil }
            case "text":
                if let x = (kind["x"] as? NSNumber)?.floatValue,
                   let y = (kind["y"] as? NSNumber)?.floatValue
                { NSRect(x: CGFloat(x), y: CGFloat(y), width: 20, height: 20) } else { nil }
            default: nil
            }
            if let frame, frame.intersects(rect) {
                selected.append(id)
            }
        }
        if selected.isEmpty { return }
        tab.selectedAnnotationID = selected[0]
        tab.extraSelectedIDs = Array(selected.dropFirst())
        syncCanvasSelection(tab: tab)
    }
    private func beginSelectionDrag() {
        guard let tab = activeTab else { return }
        do {
            try tab.session.beginGesture()
        } catch {
            NSAlert(error: error).runModal()
            return
        }
        if let id = tab.selectedAnnotationID, tab.extraSelectedIDs.isEmpty {
            try? tab.session.beginDrag(id: id)
        }
    }

    /// Closes the undo group opened for the current selection drag.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session is reported with an alert.
    /// - Example: Called from `EditorCanvasView.mouseUp`.
    private func endSelectionDrag() {
        guard let tab = activeTab else { return }
        try? tab.session.endDrag()
        do {
            try tab.session.endGesture()
        } catch {
            NSAlert(error: error).runModal()
        }
        syncCanvasSelection(tab: tab)
    }

    /// Parses and applies a user-entered font size string (such as `"24"` or `"24px"`) clamped to `8...200`.
    ///
    /// - Parameters:
    ///   - raw: Raw text from `fontSizeInput`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyFontSizeString("24px")`
    private func applyFontSizeString(_ raw: String) {
        let cleaned = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "px", with: "", options: .caseInsensitive)
            .replacingOccurrences(of: "pt", with: "", options: .caseInsensitive)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if let val = Float(cleaned), val.isFinite {
            fontSize = max(8.0, min(200.0, val))
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
            fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
            updateSelectedTextAnnotationIfNeeded()
        } else {
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
        }
    }

    /// Returns the index in `fontSizePresets` closest to `size`.
    ///
    /// - Parameters:
    ///   - size: Target character height.
    /// - Returns: Closest preset index.
    /// - Throws: Never.
    /// - Example: `EditorWindowController.nearestFontSizePresetIndex(for: 20)` -> `4`
    private static func nearestFontSizePresetIndex(for size: Float) -> Int {
        var bestIdx = 0
        var bestDiff = Float.greatestFiniteMagnitude
        for (idx, preset) in fontSizePresets.enumerated() {
            let diff = abs(Float(preset) - size)
            if diff < bestDiff {
                bestDiff = diff
                bestIdx = idx
            }
        }
        return bestIdx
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

    /// Switches the active annotation tool and updates `configurator-option-chip` selected states.
    ///
    /// - Parameters:
    ///   - tool: Newly chosen `EditorTool`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `selectTool(.arrow)`
    private func selectTool(_ tool: EditorTool) {
        activeTool = tool
        canvasView.eraserNibDiameter = CoreBridge.eraserNibDiameter(for: strokeSize)
        canvasView.activeTool = tool
        for (t, btn) in toolButtons {
            btn.buttonStyle = .optionChip(selected: t == tool)
        }
        setStatusText(L.tr("editor.status.tool", ["tool": L.tr(tool.i18nKey)]))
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
        applyStyleToSelection()
        updateSelectedTextAnnotationIfNeeded()
    }

    /// Clears any primary or multi-selected annotation IDs that were removed by undo or redo.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after `performUndo` and `performRedo`.
    private func clearSelectionIfAnnotationGone() {
        guard let tab = activeTab else { return }
        tab.extraSelectedIDs.removeAll { findAnnotationKindDict(in: tab.session, id: $0) == nil }
        if let id = tab.selectedAnnotationID, findAnnotationKindDict(in: tab.session, id: id) == nil {
            tab.selectedAnnotationID = tab.extraSelectedIDs.popLast()
        }
    }

    /// Undoes the last edit in the active tab via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Undo button or configured Undo shortcut.
    private func performUndo() {
        guard let tab = activeTab else { return }
        do {
            let res = try tab.session.undo()
            setStatusText(
                res.changed
                    ? L.tr("editor.status.undo_left", ["count": "\(res.undo_count)"])
                    : L.tr("editor.status.undo_empty")
            )
            clearSelectionIfAnnotationGone()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            updateWindowTitleAndStitchTabsState()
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
    private func performRedo() {
        guard let tab = activeTab else { return }
        do {
            let res = try tab.session.redo()
            setStatusText(
                res.changed
                    ? L.tr("editor.status.redo_left", ["count": "\(res.redo_count)"])
                    : L.tr("editor.status.redo_empty")
            )
            clearSelectionIfAnnotationGone()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            updateWindowTitleAndStitchTabsState()
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Rotates or flips the active tab and clears its selection.
    ///
    /// - Parameters:
    ///   - flip: `true` mirrors horizontally. `false` rotates 90 degrees clockwise.
    /// - Returns: None.
    /// - Throws: Never. Failures are shown in an alert.
    /// - Example: `transformActiveTab(flip: false)`
    private func transformActiveTab(flip: Bool) {
        guard let tab = activeTab else { return }
        do {
            if flip {
                try tab.session.flipHorizontal()
            } else {
                try tab.session.rotateClockwise()
            }
            tab.selectedAnnotationID = nil
            tab.extraSelectedIDs.removeAll()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            updateWindowTitleAndStitchTabsState()
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Deletes all currently selected annotations in the active tab as a single undo step via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Delete button or configured Delete shortcut.
    private func deleteSelected() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        let ids = [id] + tab.extraSelectedIDs
        do {
            try tab.session.beginGesture()
            defer { try? tab.session.endGesture() }
            for targetID in ids {
                try tab.session.delete(id: targetID)
            }
            tab.selectedAnnotationID = nil
            tab.extraSelectedIDs.removeAll()
            syncCanvasSelection(tab: tab)
            setStatusText(L.tr("editor.status.deleted", ["id": "\(id)"]))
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
    private func bringSelectedToFront() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        try? tab.session.reorder(id: id, opName: "bring_to_front")
        setStatusText(L.tr("editor.status.front"))
        refreshRenderedImage()
    }

    /// Moves the selected annotation to the bottom of the Z-order stack.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Back button.
    private func sendSelectedToBack() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        try? tab.session.reorder(id: id, opName: "send_to_back")
        setStatusText(L.tr("editor.status.back"))
        refreshRenderedImage()
    }

    /// Handles the keyboard Copy shortcut (`⌘C`): duplicates a multi-selection (if two or more annotations
    /// are selected) inside one undo gesture, refreshes the canvas, and copies the composited image.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `canvasView.onCopyShortcut`.
    private func handleCopyShortcut() {
        copyComposited(allowOptionOverride: false)
    }

    /// Copies the active tab's composited (burned-in) image to the macOS clipboard using the effective quality mode
    /// without mutating annotations on the canvas.
    ///
    /// - Parameters:
    ///   - allowOptionOverride: `true` for button clicks (honors `⌥` one-shot inversion); `false` for shortcuts.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by bottom-bar Copy button or `handleCopyShortcut()`.
    private func copyComposited(allowOptionOverride: Bool = false) {
        guard let tab = activeTab else { return }
        do {
            let raw = try tab.session.renderRGBA()
            let img = try framedOutput(for: tab, raw: raw)
            let quality = AppStateManager.shared.effectiveCopyQuality(
                optionOverride: allowOptionOverride && AppStateManager.isOptionOverridePressed()
            )
            let bytes = try MacScreenCapture.copyImageToPasteboard(img, quality: quality)
            HistoryStore.recordIfEnabled(img)
            setStatusText(
                L.tr(
                    "editor.status.copied_detail",
                    [
                        "mode": AppStateManager.shared.qualityShortLabel(quality),
                        "size": CoreBridge.formatByteSize(bytes),
                    ]
                )
            )
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Duplicates the selection as a single undo step when two or more annotations are selected.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab containing the multi-selection.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `duplicateMultiSelection(tab: tab)`
    private func duplicateMultiSelection(tab: EditorTabItem) {
        var ids: [UInt64] = []
        if let id = tab.selectedAnnotationID {
            ids.append(id)
        }
        ids.append(contentsOf: tab.extraSelectedIDs)
        guard ids.count >= 2 else { return }
        try? tab.session.beginGesture()
        defer { try? tab.session.endGesture() }
        var created: [UInt64] = []
        for id in ids {
            if let copy = try? tab.session.duplicate(id: id, dx: 16, dy: 16) {
                created.append(copy)
            }
        }
        guard !created.isEmpty else { return }
        tab.selectedAnnotationID = created.first
        tab.extraSelectedIDs = Array(created.dropFirst())
    }

    /// Appends the active tab's composited image to the Multi-Image Stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Send to Stitch button or configured shortcut.
    private func sendToStitch() {
        guard let tab = activeTab else { return }
        do {
            let img = try tab.session.renderRGBA()
            onSendToStitch(img, tab.title)
            setStatusText(L.tr("editor.status.sent_stitch"))
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Renders all open panel tabs (with annotations burned in) and sends them directly to the Stitcher window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Stitch Tabs button.
    private func stitchAllOpenTabs() {
        guard tabs.count >= 2 else { return }
        do {
            var rendered: [(label: String, image: CoreImageData)] = []
            rendered.reserveCapacity(tabs.count)
            for tab in tabs {
                let img = try tab.session.renderRGBA()
                rendered.append((label: tab.title, image: img))
            }
            onStitchAllTabs(rendered)
            setStatusText(L.tr("editor.status.stitched_tabs", ["count": "\(rendered.count)"]))
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Saves the active tab's composited image as PNG, JPEG, or WebP via `NSSavePanel` using the effective quality mode.
    ///
    /// - Parameters:
    ///   - allowOptionOverride: `true` for button clicks (honors `⌥` one-shot inversion); `false` for shortcuts.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Save button or configured Save shortcut.
    private func saveComposited(allowOptionOverride: Bool = false) {
        guard let tab = activeTab else { return }
        do {
            let raw = try tab.session.renderRGBA()
            let img = try framedOutput(for: tab, raw: raw)
            let initialQuality = AppStateManager.shared.effectiveSaveQuality(
                optionOverride: allowOptionOverride && AppStateManager.isOptionOverridePressed()
            )
            if let saved = try MacScreenCapture.saveImageInteractive(
                img,
                defaultName: "RiftShot-\(L.tr("editor.annotated_label"))",
                initialQuality: initialQuality,
                parentWindow: window
            ) {
                HistoryStore.recordIfEnabled(img)
                setStatusText(
                    L.tr(
                        "editor.status.saved_detail",
                        [
                            "mode": AppStateManager.shared.qualityShortLabel(saved.quality),
                            "size": CoreBridge.formatByteSize(saved.byteCount),
                            "file": saved.url.lastPathComponent,
                        ]
                    )
                )
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Renders the active tab through its remembered Beautify frame before saving.
    ///
    /// - Parameters:
    ///   - tab: Active panel tab whose beautify configuration applies.
    ///   - raw: Raw composited RGBA8 image from the annotation session.
    /// - Returns: The image that should be written to disk (`raw` when beautify is disabled).
    /// - Throws: `CoreBridgeError` if the beautify frame fails to render.
    /// - Example: `let framed = try framedOutput(for: tab, raw: raw)`
    private func framedOutput(for tab: EditorTabItem, raw: CoreImageData) throws -> CoreImageData {
        guard let config = tab.beautifyConfig else { return raw }
        return try CoreBridge.renderBeautified(image: raw, config: config)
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
