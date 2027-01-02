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

/// One tab's revision and Beautify configuration at the last successful quit preflight.
struct QuitApprovalTabState: Equatable {
    let revision: UInt64
    let beautifyConfig: BeautifyConfigDTO?
}

/// Toolbar style captured when a delayed text or callout restyle is scheduled.
struct PendingTextStyleRestyle {
    let tabID: UUID
    let id: UInt64
    let fontFamily: String?
    let fontSize: Float
    let color: NSColor
    let calloutStyle: String
}

/// Shared single-window, multi-tab annotation editor adhering to `DESIGN.md`:
/// light Parchment tab strip (`#f5f5f7`, `44px`, `1px #e0e0e0` bottom hairline) → Parchment `sub-nav` (`#f5f5f7`)
/// hosting `configurator-option-chip` tool/style selectors → `#f5f5f7` Parchment stage with signature
/// product drop-shadow → Parchment `floating-sticky-bar` footer with Action Blue primary Save pill.
@MainActor
public final class EditorWindowController: NSWindowController, NSWindowDelegate {
    static let strokePresets: [Float] = [2, 3, 5, 8, 14, 22]
    static let fontSizePresets: [Int] = [12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 64, 72]

    let onSendToStitch: (CoreImageData, String) -> Void
    let onStitchAllTabs: ([(label: String, image: CoreImageData)]) -> Void

    var tabs: [EditorTabItem] = []
    var activeTabID: UUID?
    var captureSequence: Int = 0
    var installedFontFamilies: [String] = []
    var suppressStyleCallbacks: Bool = false

    var activeTool: EditorTool = .arrow
    var activeColor: NSColor = NSColor(srgbRed: 0.92, green: 0.22, blue: 0.21, alpha: 1.0)
    var strokeSize: Float = 3.0
    var activeLineStyle: String = "solid"
    /// Bubble preset applied to new Callout annotations (`transparent_halo`, `solid_pill`, `light_card`).
    var activeCalloutStyle: String = "light_card"
    var activeFontFamily: String?
    var fontSize: Float = 20.0
    /// Toolbar font size captured when the in-place editor opened.
    var inlineEditorBaselineFontSize: Float?
    /// When `true`, the next size-field commit only refreshes the field text.
    var ignoreNextFontSizeFieldCommit = false
    /// Click-sized annotation created by the latest canvas click, if any.
    var lastClickCommit: (tabID: UUID, id: UInt64, point: CGPoint, undoCount: Int)?
    var styleDebounceWorkItem: DispatchWorkItem?
    /// Restyle that is still waiting for the 0.6s debounce, if any.
    var pendingTextStyleRestyle: PendingTextStyleRestyle?
    var beautifyDebounceWorkItem: DispatchWorkItem?
    let tabBar = EditorTabBarView()

    let toolScroll = NSScrollView()
    let toolStack = NSStackView()
    let styleScroll = NSScrollView()
    let styleStack = NSStackView()
    var styleScrollHeight: NSLayoutConstraint?
    let strokeStyleGroup = NSStackView()
    let fontStyleGroup = NSStackView()
    let fontSizeStyleGroup = NSStackView()
    let scrollView = NSScrollView()
    let canvasView = EditorCanvasView(imageWidth: 640, imageHeight: 400)
    let statusLabel = NSTextField(labelWithString: "")

    var toolButtons: [EditorTool: AppleActionButton] = [:]
    let colorWell = NSColorWell()
    let strokeLabel = NSTextField(labelWithString: "")
    let strokeDropdown = AppleDropdownChip(size: .compact)
    let lineStyleDropdown = AppleDropdownChip(size: .compact)
    let fontLabel = NSTextField(labelWithString: "")
    let fontFamilyDropdown = AppleDropdownChip(size: .compact)
    let fontSizeLabel = NSTextField(labelWithString: "")
    let fontSizeDropdown = AppleDropdownChip(size: .compact)
    let calloutStyleDropdown = AppleDropdownChip(size: .compact)
    let fontSizeInput = ApplePillInputView(
        initialText: "20",
        placeholder: "20",
        height: 26,
        textStyle: .navLink,
        tabularDigits: true
    )

    let undoBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let redoBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let delBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let frontBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let backBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let copyBtn = AppleActionButton(style: .secondaryPill, size: .compact)
    let moreActionsBtn = AppleActionButton(title: "⋯", style: .pearlCapsule, size: .compact)
    let stitchBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let beautifyBtn = AppleActionButton(style: .pearlCapsule, size: .compact)
    let beautifyPanel = BeautifyPanelView()
    var scrollBottomToFooter: NSLayoutConstraint?
    var scrollBottomToDrawer: NSLayoutConstraint?
    let stitchTabsBtn = AppleActionButton(style: .secondaryPill, size: .compact)
    let saveBtn = AppleActionButton(style: .primary, size: .regular)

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
    /// An unframed drag leaves live pixels on the current tab. Those pixels are stored
    /// before the new tab is shown, so returning later still shows the moved mark.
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
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
        storeLiveCompositeIfNeeded()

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

    /// Resets transient Space-panning state when the Editor window loses keyboard focus so the
    /// canvas never gets stuck in grab-hand mode after `⌘+Tab`.
    ///
    /// - Parameters:
    ///   - notification: `NSWindow.didResignKeyNotification`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func windowDidResignKey(_ notification: Notification) {
        if canvasView.spacePan || canvasView.handPanning {
            canvasView.spacePan = false
            canvasView.handPanning = false
            window?.invalidateCursorRects(for: canvasView)
        }
    }

    /// Presents the unsaved-annotations alert.
    ///
    /// A fresh unmodified Escape selects Discard (`.alertSecondButtonReturn`).
    /// Auto-repeated Escape is swallowed so the key-down that opened the alert cannot discard.
    /// Return still activates Save. The Cancel button still returns `.alertThirdButtonReturn`.
    ///
    /// - Parameters: None.
    /// - Returns: `.alertFirstButtonReturn` for Save, `.alertSecondButtonReturn` for Discard or Escape,
    ///   `.alertThirdButtonReturn` or `.cancel` for Cancel.
    /// - Throws: Never.
    /// - Example: `if runUnsavedAnnotationsAlert() == .alertSecondButtonReturn { return true }`
    func runUnsavedAnnotationsAlert() -> NSApplication.ModalResponse {
        let alert = NSAlert()
        alert.messageText = L.tr("editor.unsaved.title")
        alert.informativeText = L.tr("editor.unsaved.message")
        alert.addButton(withTitle: L.tr("editor.unsaved.save"))
        alert.addButton(withTitle: L.tr("editor.unsaved.discard"))
        alert.addButton(withTitle: L.tr("editor.unsaved.cancel"))
        let monitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { event in
            guard event.keyCode == 53,
                  event.modifierFlags.intersection(.deviceIndependentFlagsMask).isEmpty
            else { return event }
            if event.isARepeat { return nil }
            NSApp.stopModal(withCode: .alertSecondButtonReturn)
            return nil
        }
        defer { if let monitor { NSEvent.removeMonitor(monitor) } }
        return alert.runModal()
    }

    /// Tab revisions recorded after a successful quit or update preflight.
    var quitApprovalSnapshot: [UUID: QuitApprovalTabState]?

    /// Commits inline text, then asks once for every dirty tab before close or quit.
    ///
    /// Cancelling any save panel aborts. Tabs already saved stay clean.
    /// A fresh Escape on the unsaved alert discards every dirty tab and returns `true`.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when every dirty tab was saved or discarded, `false` when the user cancels
    ///   or a save fails.
    /// - Throws: Never.
    /// - Example: `if editor.confirmCloseAllDirtyTabs() { NSApp.terminate(nil) }`
    func confirmCloseAllDirtyTabs() -> Bool {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        guard tabs.contains(where: \.isDirty) else { return true }
        if let win = window {
            if win.isMiniaturized {
                win.deminiaturize(nil)
            }
            win.makeKeyAndOrderFront(nil)
            NSApp.activate(ignoringOtherApps: true)
        }
        switch runUnsavedAnnotationsAlert() {
        case .alertFirstButtonReturn:
            let dirtyIDs = tabs.filter(\.isDirty).map(\.id)
            for id in dirtyIDs {
                guard saveComposited(tabID: id, allowOptionOverride: false) else {
                    return false
                }
            }
            return true
        case .alertSecondButtonReturn:
            return true
        default:
            return false
        }
    }

    /// Records each open tab's revision and Beautify configuration after a successful preflight.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `editor.recordQuitApprovalSnapshot()`
    func recordQuitApprovalSnapshot() {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        var snapshot: [UUID: QuitApprovalTabState] = [:]
        for tab in tabs {
            snapshot[tab.id] = QuitApprovalTabState(
                revision: tab.session.revision,
                beautifyConfig: tab.beautifyConfig
            )
        }
        quitApprovalSnapshot = snapshot
    }

    /// Returns whether the editor still matches the last successful quit or update preflight.
    ///
    /// A later annotation, Beautify change, or newly committed inline text invalidates the snapshot
    /// so close and quit ask again.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when no tab changed since the recorded approval.
    /// - Throws: Never.
    /// - Example: `if editor.quitApprovalStillValid() { return true }`
    func quitApprovalStillValid() -> Bool {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        guard let snapshot = quitApprovalSnapshot, snapshot.count == tabs.count else {
            return false
        }
        for tab in tabs {
            guard let recorded = snapshot[tab.id],
                  recorded.revision == tab.session.revision,
                  recorded.beautifyConfig == tab.beautifyConfig
            else {
                return false
            }
        }
        return true
    }

    /// Saves each dirty tab through its own panel without changing the visible tab.
    ///
    /// Cancelling any panel aborts the close. Tabs already saved stay clean.
    /// A fresh Escape on the unsaved alert discards every dirty tab and returns `true`.
    /// After a successful quit or update preflight, this returns `true` without asking again
    /// only while every tab still matches that approval snapshot.
    ///
    /// - Parameters:
    ///   - sender: Editor window requesting close.
    /// - Returns: `true` to close, `false` when the user cancels.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func windowShouldClose(_ sender: NSWindow) -> Bool {
        if quitApprovalStillValid() {
            return true
        }
        return confirmCloseAllDirtyTabs()
    }

    /// Clears open tabs when the user closes the Editor window so sessions are released cleanly.
    ///
    /// - Parameters:
    ///   - notification: AppKit window close notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit via `NSWindowDelegate`.
    public func windowWillClose(_ notification: Notification) {
        _ = canvasView.cancelActiveGestureIfNeeded()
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
    var activeTab: EditorTabItem? {
        if let id = activeTabID, let found = tabs.first(where: { $0.id == id }) {
            return found
        }
        return tabs.first
    }


}