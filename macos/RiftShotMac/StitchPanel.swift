import AppKit
import Foundation

/// Single queued image entry managed by the macOS FastStone-style multi-image stitcher panel.
public struct StitchQueueEntry: Sendable {
    /// Display label shown in the queue table (e.g. `"Capture #1"` or imported filename).
    public let label: String
    /// Raw RGBA8 image payload.
    public let image: CoreImageData
}

/// FastStone Capture-style multi-image stitching panel backed by `CoreBridge.stitchEstimate` and `CoreBridge.stitch`.
@MainActor
public final class StitchWindowController: NSWindowController, NSTableViewDataSource, NSTableViewDelegate {
    private var entries: [StitchQueueEntry] = []
    private let onRequestCapture: () -> Void
    private let onOpenInEditor: (CoreImageData) -> Void

    private let queueTitleLabel = NSTextField(labelWithString: "")
    private let tableView = NSTableView()
    private let previewView = StitchPreviewView()
    private let summaryLabel = NSTextField(labelWithString: "")

    private let btnZoomOut = NSButton()
    private let zoomReadoutLabel = NSTextField(labelWithString: "")
    private let btnZoomIn = NSButton()
    private let btnZoomFit = NSButton()
    private let btnZoomActual = NSButton()
    private let zoomHintLabel = NSTextField(labelWithString: "")

    private let btnCaptureAdd = NSButton()
    private let btnImport = NSButton()
    private let btnClear = NSButton()
    private let btnUp = NSButton()
    private let btnDown = NSButton()
    private let btnRemove = NSButton()

    private let dirLabel = NSTextField(labelWithString: "")
    private let alignLabel = NSTextField(labelWithString: "")
    private let resizeLabel = NSTextField(labelWithString: "")
    private let gapLabel = NSTextField(labelWithString: "")
    private let padLabel = NSTextField(labelWithString: "")
    private let bgLabel = NSTextField(labelWithString: "")

    private let directionPopup = NSPopUpButton()
    private let alignmentPopup = NSPopUpButton()
    private let resizePopup = NSPopUpButton()
    private let gapField = NSTextField(string: "8")
    private let paddingField = NSTextField(string: "12")
    private let bgPopup = NSPopUpButton()
    private let customBgWell = NSColorWell()

    private let btnRefresh = NSButton()
    private let btnCopy = NSButton()
    private let btnOpenEditor = NSButton()
    private let btnSave = NSButton()

    private var lastRendered: CoreImageData?
    private let dragPasteboardType = NSPasteboard.PasteboardType("com.riftshot.stitch.row")

    /// Creates a new multi-image stitcher panel window controller.
    ///
    /// - Parameters:
    ///   - onRequestCapture: Triggered when the user clicks "Capture+".
    ///   - onOpenInEditor: Triggered when the user sends a stitched result into the annotation editor.
    /// - Returns: Initialized `StitchWindowController`.
    /// - Throws: Never.
    /// - Example: `let stitcher = StitchWindowController(onRequestCapture: ..., onOpenInEditor: ...)`
    public init(
        onRequestCapture: @escaping () -> Void,
        onOpenInEditor: @escaping (CoreImageData) -> Void
    ) {
        self.onRequestCapture = onRequestCapture
        self.onOpenInEditor = onOpenInEditor

        let screenSize = NSScreen.main?.visibleFrame.size ?? NSSize(width: 1280, height: 800)
        let initW = min(980, max(820, screenSize.width - 80))
        let initH = min(660, max(560, screenSize.height - 80))
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: initW, height: initH),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.minSize = NSSize(width: 820, height: 560)
        win.center()
        win.isReleasedWhenClosed = false
        super.init(window: win)
        setupUI(in: win)
        refreshLocalizedStrings()
        refreshEstimateAndPreview()

        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshLocalizedStrings()
                self?.refreshEstimateAndPreview()
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Appends a screenshot or edited image to the stitch queue and refreshes the live layout estimate & preview.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to append.
    ///   - label: Optional label; defaults to localized `"Capture #N"`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `stitcher.appendImage(img, label: "Step 1")`
    public func appendImage(_ image: CoreImageData, label: String? = nil) {
        let name = label ?? L.tr("stitch.capture_item", ["index": "\(entries.count + 1)"])
        entries.append(StitchQueueEntry(label: name, image: image))
        tableView.reloadData()
        refreshEstimateAndPreview()
    }

    /// Replaces the entire stitch queue with an ordered batch of labeled images (e.g. from multi-tab Editor)
    /// and resets the preview into proportional thumbnail Fit mode.
    ///
    /// - Parameters:
    ///   - items: Ordered `(label, image)` pairs to stitch.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `stitcher.replaceImages([("Capture #1", img1), ("Capture #2", img2)])`
    public func replaceImages(_ items: [(label: String, image: CoreImageData)]) {
        entries = items.map { StitchQueueEntry(label: $0.label, image: $0.image) }
        previewView.zoomToFit()
        tableView.reloadData()
        refreshEstimateAndPreview()
    }

    /// Constructs the two-column stitcher UI (left queue + parameters, right live preview + export bar).
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        let leftPane = NSStackView()
        leftPane.orientation = .vertical
        leftPane.alignment = .leading
        leftPane.spacing = 8
        leftPane.edgeInsets = NSEdgeInsets(top: 10, left: 10, bottom: 10, right: 10)
        leftPane.translatesAutoresizingMaskIntoConstraints = false

        queueTitleLabel.font = NSFont.boldSystemFont(ofSize: 12)
        leftPane.addArrangedSubview(queueTitleLabel)

        let col = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("item"))
        col.width = 250
        tableView.addTableColumn(col)
        tableView.headerView = nil
        tableView.dataSource = self
        tableView.delegate = self
        tableView.registerForDraggedTypes([dragPasteboardType])

        let tableScroll = NSScrollView()
        tableScroll.documentView = tableView
        tableScroll.hasVerticalScroller = true
        tableScroll.translatesAutoresizingMaskIntoConstraints = false
        tableScroll.widthAnchor.constraint(equalToConstant: 278).isActive = true
        tableScroll.heightAnchor.constraint(equalToConstant: 230).isActive = true
        leftPane.addArrangedSubview(tableScroll)

        configureButton(btnCaptureAdd, action: #selector(requestCapture))
        configureButton(btnImport, action: #selector(importFiles))
        configureButton(btnClear, action: #selector(clearQueue))
        let addRow = NSStackView(views: [btnCaptureAdd, btnImport, btnClear])
        addRow.orientation = .horizontal
        addRow.spacing = 6
        leftPane.addArrangedSubview(addRow)

        configureButton(btnUp, action: #selector(moveSelectedUp))
        configureButton(btnDown, action: #selector(moveSelectedDown))
        configureButton(btnRemove, action: #selector(removeSelected))
        let orderRow = NSStackView(views: [btnUp, btnDown, btnRemove])
        orderRow.orientation = .horizontal
        orderRow.spacing = 6
        leftPane.addArrangedSubview(orderRow)

        directionPopup.target = self
        directionPopup.action = #selector(configChanged)
        alignmentPopup.target = self
        alignmentPopup.action = #selector(configChanged)
        resizePopup.target = self
        resizePopup.action = #selector(configChanged)
        bgPopup.target = self
        bgPopup.action = #selector(configChanged)

        customBgWell.color = .white
        customBgWell.target = self
        customBgWell.action = #selector(configChanged)
        customBgWell.widthAnchor.constraint(equalToConstant: 36).isActive = true

        gapField.target = self
        gapField.action = #selector(configChanged)
        paddingField.target = self
        paddingField.action = #selector(configChanged)

        leftPane.addArrangedSubview(makeParamRow(dirLabel, directionPopup))
        leftPane.addArrangedSubview(makeParamRow(alignLabel, alignmentPopup))
        leftPane.addArrangedSubview(makeParamRow(resizeLabel, resizePopup))
        leftPane.addArrangedSubview(makeParamRow(gapLabel, gapField))
        leftPane.addArrangedSubview(makeParamRow(padLabel, paddingField))

        bgLabel.widthAnchor.constraint(equalToConstant: 92).isActive = true
        bgPopup.widthAnchor.constraint(equalToConstant: 132).isActive = true
        let bgRow = NSStackView(views: [bgLabel, bgPopup, customBgWell])
        bgRow.orientation = .horizontal
        bgRow.spacing = 6
        leftPane.addArrangedSubview(bgRow)

        let rightPane = NSView()
        rightPane.translatesAutoresizingMaskIntoConstraints = false

        summaryLabel.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .medium)
        summaryLabel.lineBreakMode = .byWordWrapping
        summaryLabel.maximumNumberOfLines = 2
        summaryLabel.translatesAutoresizingMaskIntoConstraints = false
        summaryLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        previewView.translatesAutoresizingMaskIntoConstraints = false
        previewView.onZoomChanged = { [weak self] text in
            self?.zoomReadoutLabel.stringValue = text
            self?.updateZoomControlStates()
        }

        configureButton(btnZoomOut, action: #selector(zoomOutPreview))
        btnZoomOut.title = "−"
        configureButton(btnZoomIn, action: #selector(zoomInPreview))
        btnZoomIn.title = "+"
        configureButton(btnZoomFit, action: #selector(zoomFitPreview))
        configureButton(btnZoomActual, action: #selector(zoomActualPreview))

        zoomReadoutLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 11, weight: .semibold)
        zoomReadoutLabel.alignment = .center
        zoomReadoutLabel.translatesAutoresizingMaskIntoConstraints = false
        zoomReadoutLabel.widthAnchor.constraint(greaterThanOrEqualToConstant: 74).isActive = true

        zoomHintLabel.font = NSFont.systemFont(ofSize: 11)
        zoomHintLabel.textColor = .secondaryLabelColor
        zoomHintLabel.lineBreakMode = .byTruncatingTail
        zoomHintLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let zoomSpacer = NSView()
        zoomSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let zoomRow = NSStackView(views: [
            btnZoomOut,
            zoomReadoutLabel,
            btnZoomIn,
            btnZoomFit,
            btnZoomActual,
            zoomSpacer,
            zoomHintLabel,
        ])
        zoomRow.orientation = .horizontal
        zoomRow.alignment = .centerY
        zoomRow.spacing = 6
        zoomRow.translatesAutoresizingMaskIntoConstraints = false

        configureButton(btnRefresh, action: #selector(configChanged))
        configureButton(btnCopy, action: #selector(copyStitched))
        configureButton(btnOpenEditor, action: #selector(editStitched))
        configureButton(btnSave, action: #selector(saveStitched))

        let exportSpacer = NSView()
        exportSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let exportRow = NSStackView(views: [
            btnRefresh,
            exportSpacer,
            btnCopy,
            btnOpenEditor,
            btnSave,
        ])
        exportRow.orientation = .horizontal
        exportRow.alignment = .centerY
        exportRow.spacing = 8
        exportRow.translatesAutoresizingMaskIntoConstraints = false

        rightPane.addSubview(summaryLabel)
        rightPane.addSubview(previewView)
        rightPane.addSubview(zoomRow)
        rightPane.addSubview(exportRow)

        root.addSubview(leftPane)
        root.addSubview(rightPane)

        NSLayoutConstraint.activate([
            leftPane.topAnchor.constraint(equalTo: root.topAnchor),
            leftPane.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            leftPane.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            leftPane.widthAnchor.constraint(equalToConstant: 300),

            rightPane.topAnchor.constraint(equalTo: root.topAnchor),
            rightPane.leadingAnchor.constraint(equalTo: leftPane.trailingAnchor),
            rightPane.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            rightPane.bottomAnchor.constraint(equalTo: root.bottomAnchor),

            summaryLabel.topAnchor.constraint(equalTo: rightPane.topAnchor, constant: 10),
            summaryLabel.leadingAnchor.constraint(equalTo: rightPane.leadingAnchor, constant: 6),
            summaryLabel.trailingAnchor.constraint(equalTo: rightPane.trailingAnchor, constant: -10),

            previewView.topAnchor.constraint(equalTo: summaryLabel.bottomAnchor, constant: 8),
            previewView.leadingAnchor.constraint(equalTo: rightPane.leadingAnchor, constant: 6),
            previewView.trailingAnchor.constraint(equalTo: rightPane.trailingAnchor, constant: -10),
            previewView.bottomAnchor.constraint(equalTo: zoomRow.topAnchor, constant: -8),

            zoomRow.leadingAnchor.constraint(equalTo: rightPane.leadingAnchor, constant: 6),
            zoomRow.trailingAnchor.constraint(equalTo: rightPane.trailingAnchor, constant: -10),
            zoomRow.bottomAnchor.constraint(equalTo: exportRow.topAnchor, constant: -8),

            exportRow.leadingAnchor.constraint(equalTo: rightPane.leadingAnchor, constant: 6),
            exportRow.trailingAnchor.constraint(equalTo: rightPane.trailingAnchor, constant: -10),
            exportRow.bottomAnchor.constraint(equalTo: rightPane.bottomAnchor, constant: -10),
        ])

        win.contentView = root
    }

    /// Updates all window titles, labels, buttons, and dropdown choices for the active language while preserving selections.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    private func refreshLocalizedStrings() {
        window?.title = L.tr("stitch.window_title")
        queueTitleLabel.stringValue = L.tr("stitch.queue_title")
        btnCaptureAdd.title = L.tr("stitch.btn.capture_add")
        btnImport.title = L.tr("stitch.btn.import")
        btnClear.title = L.tr("stitch.btn.clear")
        btnUp.title = L.tr("stitch.btn.up")
        btnDown.title = L.tr("stitch.btn.down")
        btnRemove.title = L.tr("stitch.btn.remove")

        dirLabel.stringValue = "\(L.tr("stitch.param.direction")):"
        alignLabel.stringValue = "\(L.tr("stitch.param.alignment")):"
        resizeLabel.stringValue = "\(L.tr("stitch.param.resize")):"
        gapLabel.stringValue = "\(L.tr("stitch.param.gap")):"
        padLabel.stringValue = "\(L.tr("stitch.param.padding")):"
        bgLabel.stringValue = "\(L.tr("stitch.param.background")):"

        repopulatePopup(directionPopup, titles: [
            L.tr("stitch.dir.vertical"),
            L.tr("stitch.dir.horizontal"),
        ], defaultIndex: 0)

        repopulatePopup(alignmentPopup, titles: [
            L.tr("stitch.align.start"),
            L.tr("stitch.align.center"),
            L.tr("stitch.align.end"),
        ], defaultIndex: 1)

        repopulatePopup(resizePopup, titles: [
            L.tr("stitch.resize.none"),
            L.tr("stitch.resize.match_max"),
            L.tr("stitch.resize.match_min"),
            L.tr("stitch.resize.match_first"),
        ], defaultIndex: 0)

        repopulatePopup(bgPopup, titles: [
            L.tr("stitch.bg.white"),
            L.tr("stitch.bg.dark_gray"),
            L.tr("stitch.bg.transparent"),
            L.tr("stitch.bg.custom"),
        ], defaultIndex: 0)

        btnRefresh.title = L.tr("stitch.btn.refresh")
        btnCopy.title = L.tr("stitch.btn.copy")
        btnOpenEditor.title = L.tr("stitch.btn.open_editor")
        btnSave.title = L.tr("stitch.btn.save")
        btnZoomFit.title = L.tr("stitch.zoom.fit")
        btnZoomActual.title = L.tr("stitch.zoom.actual")
        zoomHintLabel.stringValue = L.tr("stitch.zoom.hint")
        previewView.setEmptyPlaceholder(L.tr("stitch.preview.empty"))
        zoomReadoutLabel.stringValue = previewView.zoomStatusText()
        updateZoomControlStates()
    }

    /// Updates enabled state of preview zoom and export controls depending on whether a stitched image is loaded.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateZoomControlStates()`
    private func updateZoomControlStates() {
        let ready = lastRendered != nil && previewView.hasImage
        btnZoomOut.isEnabled = ready
        btnZoomIn.isEnabled = ready
        btnZoomFit.isEnabled = ready
        btnZoomActual.isEnabled = ready
        btnCopy.isEnabled = ready
        btnOpenEditor.isEnabled = ready
        btnSave.isEnabled = ready
    }

    /// Replaces `popup` item titles while preserving the active index (or selecting `defaultIndex` on first load).
    ///
    /// - Parameters:
    ///   - popup: Target `NSPopUpButton`.
    ///   - titles: Localized item labels.
    ///   - defaultIndex: Initial index when `popup` was empty.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `repopulatePopup(directionPopup, titles: [...], defaultIndex: 0)`
    private func repopulatePopup(_ popup: NSPopUpButton, titles: [String], defaultIndex: Int) {
        let prev = popup.numberOfItems > 0 ? popup.indexOfSelectedItem : defaultIndex
        popup.removeAllItems()
        popup.addItems(withTitles: titles)
        let clamped = max(0, min(titles.count - 1, prev))
        popup.selectItem(at: clamped)
    }

    /// Configures a compact rounded `NSButton` bound to `self`.
    ///
    /// - Parameters:
    ///   - btn: Button instance.
    ///   - action: Target selector.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `configureButton(btnCopy, action: #selector(copyStitched))`
    private func configureButton(_ btn: NSButton, action: Selector) {
        btn.target = self
        btn.action = action
        btn.bezelStyle = .rounded
        btn.controlSize = .small
    }

    /// Creates a labeled horizontal parameter row.
    ///
    /// - Parameters:
    ///   - label: Parameter label field.
    ///   - control: Control view placed to the right of the label.
    /// - Returns: Horizontal `NSStackView`.
    /// - Throws: Never.
    /// - Example: `makeParamRow(gapLabel, gapField)`
    private func makeParamRow(_ label: NSTextField, _ control: NSView) -> NSStackView {
        label.widthAnchor.constraint(equalToConstant: 92).isActive = true
        control.widthAnchor.constraint(equalToConstant: 174).isActive = true
        let row = NSStackView(views: [label, control])
        row.orientation = .horizontal
        row.spacing = 6
        return row
    }

    /// Builds the current `StitchConfigDTO` from UI controls.
    ///
    /// - Parameters: None.
    /// - Returns: Current `StitchConfigDTO` ready for `CoreBridge`.
    /// - Throws: Never.
    /// - Example: `let cfg = currentConfig()`
    private func currentConfig() -> StitchConfigDTO {
        let direction = directionPopup.indexOfSelectedItem == 1 ? "horizontal" : "vertical"
        let alignment: String
        switch alignmentPopup.indexOfSelectedItem {
        case 0: alignment = "start"
        case 2: alignment = "end"
        default: alignment = "center"
        }
        let resize: ResizeStrategyDTO
        switch resizePopup.indexOfSelectedItem {
        case 1: resize = ResizeStrategyDTO(mode: "match_max", target: nil)
        case 2: resize = ResizeStrategyDTO(mode: "match_min", target: nil)
        case 3: resize = ResizeStrategyDTO(mode: "match_first", target: nil)
        default: resize = ResizeStrategyDTO(mode: "none", target: nil)
        }
        let gap = UInt32(max(0, Int(gapField.stringValue) ?? 0))
        let padding = UInt32(max(0, Int(paddingField.stringValue) ?? 0))
        let bg: RgbaColorDTO
        switch bgPopup.indexOfSelectedItem {
        case 1: bg = RgbaColorDTO(r: 32, g: 34, b: 37, a: 255)
        case 2: bg = RgbaColorDTO(r: 0, g: 0, b: 0, a: 0)
        case 3: bg = RgbaColorDTO.from(nsColor: customBgWell.color)
        default: bg = RgbaColorDTO(r: 255, g: 255, b: 255, a: 255)
        }
        let limits = StitchLimitsDTO(
            max_width: 16_384,
            max_height: 16_384,
            max_pixels: 64_000_000,
            max_bytes: 256 * 1024 * 1024
        )
        return StitchConfigDTO(
            direction: direction,
            alignment: alignment,
            gap: gap,
            padding: padding,
            background: bg,
            resize_strategy: resize,
            limits: limits
        )
    }

    /// Recomputes live output dimensions/memory guard via `CoreBridge.stitchEstimate` and updates preview.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; memory-limit or layout errors are shown directly in `summaryLabel`.
    /// - Example: `refreshEstimateAndPreview()`
    private func refreshEstimateAndPreview() {
        guard !entries.isEmpty else {
            lastRendered = nil
            previewView.setImage(nil, hasTransparency: false)
            summaryLabel.textColor = .secondaryLabelColor
            summaryLabel.stringValue = L.tr("stitch.summary.empty")
            updateZoomControlStates()
            return
        }

        let cfg = currentConfig()
        let dims = entries.map { ($0.image.width, $0.image.height) }
        do {
            let plan = try CoreBridge.stitchEstimate(dimensions: dims, config: cfg)
            let mb = String(format: "%.2f", Double(plan.estimated_bytes) / (1024.0 * 1024.0))
            summaryLabel.textColor = .labelColor
            summaryLabel.stringValue = L.tr(
                "stitch.summary.output",
                [
                    "width": "\(plan.output_width)",
                    "height": "\(plan.output_height)",
                    "mb": mb,
                    "count": "\(entries.count)",
                ]
            )
            let rendered = try CoreBridge.stitch(images: entries.map(\.image), config: cfg)
            lastRendered = rendered
            previewView.setImage(rendered.toCGImage(), hasTransparency: cfg.background.a < 255)
            updateZoomControlStates()
        } catch {
            lastRendered = nil
            previewView.setImage(nil, hasTransparency: false)
            summaryLabel.textColor = .systemRed
            summaryLabel.stringValue = L.tr("stitch.summary.blocked", ["error": error.localizedDescription])
            updateZoomControlStates()
        }
    }

    /// Zooms the stitched thumbnail preview out by one step without altering full-resolution export data.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `−` zoom button.
    @objc private func zoomOutPreview() { previewView.zoomOut() }

    /// Zooms the stitched thumbnail preview in by one step without altering full-resolution export data.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `+` zoom button.
    @objc private func zoomInPreview() { previewView.zoomIn() }

    /// Resets the stitched preview to proportional Fit (thumbnail) scale.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `Fit` button.
    @objc private func zoomFitPreview() { previewView.zoomToFit() }

    /// Sets the stitched preview to 100% actual pixel scale for detailed inspection.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `100%` button.
    @objc private func zoomActualPreview() { previewView.zoomToActualSize() }

    /// Recomputes layout when any stitch parameter control changes.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by UI controls.
    @objc private func configChanged() { refreshEstimateAndPreview() }

    /// Triggers a new capture-to-stitch selection session.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Capture+ button.
    @objc private func requestCapture() { onRequestCapture() }

    /// Imports external PNG/JPEG/WebP files into the stitch queue via `NSOpenPanel`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; decode errors are shown via `NSAlert`.
    /// - Example: Triggered by Import... button.
    @objc private func importFiles() {
        do {
            let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: true)
            for (name, img) in loaded {
                entries.append(StitchQueueEntry(label: name, image: img))
            }
            tableView.reloadData()
            refreshEstimateAndPreview()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Moves the currently selected queue row up one slot.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Up button.
    @objc private func moveSelectedUp() {
        let row = tableView.selectedRow
        guard row > 0 && row < entries.count else { return }
        entries.swapAt(row, row - 1)
        tableView.reloadData()
        tableView.selectRowIndexes(IndexSet(integer: row - 1), byExtendingSelection: false)
        refreshEstimateAndPreview()
    }

    /// Moves the currently selected queue row down one slot.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Down button.
    @objc private func moveSelectedDown() {
        let row = tableView.selectedRow
        guard row >= 0 && row + 1 < entries.count else { return }
        entries.swapAt(row, row + 1)
        tableView.reloadData()
        tableView.selectRowIndexes(IndexSet(integer: row + 1), byExtendingSelection: false)
        refreshEstimateAndPreview()
    }

    /// Removes the selected image from the stitch queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Remove button.
    @objc private func removeSelected() {
        let row = tableView.selectedRow
        guard row >= 0 && row < entries.count else { return }
        entries.remove(at: row)
        tableView.reloadData()
        refreshEstimateAndPreview()
    }

    /// Clears all images from the stitch queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Clear button.
    @objc private func clearQueue() {
        entries.removeAll()
        tableView.reloadData()
        refreshEstimateAndPreview()
    }

    /// Copies the stitched image to the macOS clipboard.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Copy button.
    @objc private func copyStitched() {
        guard let img = lastRendered else { return }
        do {
            try MacScreenCapture.copyImageToPasteboard(img)
            summaryLabel.stringValue = L.tr(
                "stitch.summary.copied",
                ["width": "\(img.width)", "height": "\(img.height)"]
            )
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Opens the stitched image inside the FastStone-style annotation editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Open in Editor button.
    @objc private func editStitched() {
        guard let img = lastRendered else { return }
        onOpenInEditor(img)
    }

    /// Saves the stitched image to PNG, JPEG, or WebP via `NSSavePanel`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Save... button.
    @objc private func saveStitched() {
        guard let img = lastRendered else { return }
        do {
            if let url = try MacScreenCapture.saveImageInteractive(img, defaultName: "RiftShot-Stitched", parentWindow: window) {
                summaryLabel.stringValue = L.tr("stitch.summary.saved", ["file": url.lastPathComponent])
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    // MARK: - NSTableViewDataSource / Delegate (including drag-and-drop reorder)

    /// Returns the number of queued images for `tableView`.
    ///
    /// - Parameters:
    ///   - tableView: Queue table view.
    /// - Returns: Entry count.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public func numberOfRows(in tableView: NSTableView) -> Int {
        entries.count
    }

    /// Produces a cell view displaying each queued image's index, label, and pixel dimensions.
    ///
    /// - Parameters:
    ///   - tableView: Queue table view.
    ///   - tableColumn: Target column.
    ///   - row: Zero-based row index.
    /// - Returns: Configured `NSTextField` cell view.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public func tableView(_ tableView: NSTableView, viewFor tableColumn: NSTableColumn?, row: Int) -> NSView? {
        let entry = entries[row]
        let cell = NSTextField(
            labelWithString: "\(row + 1). \(entry.label)  (\(entry.image.width)×\(entry.image.height))"
        )
        cell.lineBreakMode = .byTruncatingMiddle
        cell.font = NSFont.systemFont(ofSize: 12)
        return cell
    }

    /// Provides drag-and-drop pasteboard payload for row reordering.
    ///
    /// - Parameters:
    ///   - tableView: Queue table view.
    ///   - row: Dragged row index.
    /// - Returns: `NSPasteboardItem` storing the source row index.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit drag initiation.
    public func tableView(_ tableView: NSTableView, pasteboardWriterForRow row: Int) -> (any NSPasteboardWriting)? {
        let item = NSPasteboardItem()
        item.setString(String(row), forType: dragPasteboardType)
        return item
    }

    /// Validates drop targets during drag-and-drop row reordering.
    ///
    /// - Parameters:
    ///   - tableView: Queue table view.
    ///   - info: Dragging session info.
    ///   - row: Proposed insertion index.
    ///   - dropOperation: Proposed drop operation.
    /// - Returns: `.move` when dropping between rows.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func tableView(
        _ tableView: NSTableView,
        validateDrop info: any NSDraggingInfo,
        proposedRow row: Int,
        proposedDropOperation dropOperation: NSTableView.DropOperation
    ) -> NSDragOperation {
        dropOperation == .above ? .move : []
    }

    /// Commits a drag-and-drop reorder inside `entries` and refreshes the stitched preview.
    ///
    /// - Parameters:
    ///   - tableView: Queue table view.
    ///   - info: Dragging session info.
    ///   - row: Destination insertion row.
    ///   - dropOperation: Drop operation.
    /// - Returns: `true` if reordered successfully.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit on drop.
    public func tableView(
        _ tableView: NSTableView,
        acceptDrop info: any NSDraggingInfo,
        row: Int,
        dropOperation: NSTableView.DropOperation
    ) -> Bool {
        guard let str = info.draggingPasteboard.string(forType: dragPasteboardType),
              let srcRow = Int(str),
              srcRow >= 0, srcRow < entries.count
        else { return false }

        let moved = entries.remove(at: srcRow)
        let target = srcRow < row ? row - 1 : row
        entries.insert(moved, at: max(0, min(entries.count, target)))
        tableView.reloadData()
        refreshEstimateAndPreview()
        return true
    }
}
