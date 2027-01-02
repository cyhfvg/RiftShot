import AppKit
import Foundation

/// Single queued image entry managed by the macOS multi-image stitcher panel.
public struct StitchQueueEntry: Sendable {
    /// Display label shown in the queue table (e.g. `"Capture #1"` or imported filename).
    public let label: String
    /// Raw RGBA8 image payload.
    public let image: CoreImageData
}

/// Multi-image stitching panel adhering to `DESIGN.md`: Parchment (`#f5f5f7`) configurator column with flat
/// `18px` `store-utility-card` containers and `configurator-option-chip` controls paired with a `#272729`
/// dark-gallery preview canvas and Action Blue (`#0066cc`) primary CTA.
@MainActor
public final class StitchWindowController: NSWindowController, NSWindowDelegate, NSTableViewDataSource, NSTableViewDelegate {
    var entries: [StitchQueueEntry] = []
    let onRequestCapture: () -> Void
    let onOpenInEditor: (CoreImageData) -> Void

    let queueTitleLabel = NSTextField(labelWithString: "")
    let queueCountChip = AppleUtilityCard(
        backgroundColor: DesignColors.canvasParchment,
        borderColor: nil,
        cornerRadius: DesignRadius.pillRadius(forHeight: 20)
    )
    let queueCountLabel = NSTextField(labelWithString: "0")
    let tableView = StitchQueueTableView()

    let paramSectionLabel = NSTextField(labelWithString: "")
    let summaryCard = AppleUtilityCard()
    let summaryLabel = NSTextField(labelWithString: "")
    let previewView = StitchPreviewView()

    let btnZoomOut = AppleActionButton(title: "−", style: .circularIcon, size: .circular(diameter: 28))
    let zoomBadgeCard = AppleUtilityCard(
        backgroundColor: DesignColors.canvas,
        borderColor: DesignColors.hairline,
        cornerRadius: DesignRadius.pillRadius(forHeight: 28)
    )
    let zoomReadoutLabel = NSTextField(labelWithString: "")
    let btnZoomIn = AppleActionButton(title: "+", style: .circularIcon, size: .circular(diameter: 28))
    let btnZoomFit = AppleActionButton(style: .optionChip(selected: true), size: .compact)
    let btnZoomActual = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    let zoomHintLabel = NSTextField(labelWithString: "")

    let btnCaptureAdd = AppleActionButton(style: .primary, size: .compact)
    let btnImport = AppleActionButton(style: .pearlCapsule, size: .compact)
    let btnClear = AppleActionButton(style: .pearlCapsule, size: .compact)
    let btnUp = AppleActionButton(style: .pearlCapsule, size: .compact)
    let btnDown = AppleActionButton(style: .pearlCapsule, size: .compact)
    let btnRemove = AppleActionButton(style: .pearlCapsule, size: .compact)

    let dirLabel = NSTextField(labelWithString: "")
    let alignLabel = NSTextField(labelWithString: "")
    let resizeLabel = NSTextField(labelWithString: "")
    let gapLabel = NSTextField(labelWithString: "")
    let padLabel = NSTextField(labelWithString: "")
    let bgLabel = NSTextField(labelWithString: "")
    let overlapLabel = NSTextField(labelWithString: "")

    let directionDropdown = AppleDropdownChip(size: .compact)
    let alignmentDropdown = AppleDropdownChip(size: .compact)
    let resizeDropdown = AppleDropdownChip(size: .compact)
    let gapField = ApplePillInputView(initialText: "8", placeholder: "0", height: 26, textStyle: .navLink, tabularDigits: true)
    let paddingField = ApplePillInputView(initialText: "12", placeholder: "0", height: 26, textStyle: .navLink, tabularDigits: true)
    let bgDropdown = AppleDropdownChip(size: .compact)
    let overlapDropdown = AppleDropdownChip(size: .compact)
    let customBgWell = NSColorWell()

    let btnRefresh = AppleActionButton(style: .pearlCapsule, size: .regular)
    let btnCopy = AppleActionButton(style: .pearlCapsule, size: .regular)
    let btnOpenEditor = AppleActionButton(style: .secondaryPill, size: .regular)
    let btnSave = AppleActionButton(style: .primary, size: .regular)

    var lastRendered: CoreImageData?
    var lastRenderedConfig: StitchConfigDTO?
    var previewHandle: OpaquePointer?
    var queueGeneration: UInt64 = 0
    var previewCacheKey: StitchPreviewCacheKey?
    let dragPasteboardType = NSPasteboard.PasteboardType("com.riftshot.stitch.row")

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
        let initW = min(1040, max(880, screenSize.width - 80))
        let initH = min(700, max(600, screenSize.height - 80))
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: initW, height: initH),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        DesignWindow.configure(win, backgroundColor: DesignColors.canvasParchment)
        win.minSize = NSSize(width: 860, height: 590)
        win.center()
        win.isReleasedWhenClosed = false
        super.init(window: win)
        win.delegate = self
        previewHandle = CoreBridge.stitchPreviewCreate()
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

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(onSave:onCopy:onEdit:)`.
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
        invalidateStitchPreviewCache()
        tableView.reloadData()
        selectLastQueueRow()
        refreshQueueCountBadge()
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
        invalidateStitchPreviewCache()
        previewView.zoomToFit()
        tableView.reloadData()
        selectLastQueueRow()
        refreshQueueCountBadge()
        refreshEstimateAndPreview()
    }

    /// Constructs the two-column `DESIGN.md` layout: Parchment configurator sidebar with two `18px`
    /// `store-utility-card` surfaces on the left and a `#272729` gallery preview + zoom/export bars on the right.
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

        // Left Configurator Column
        let leftCol = NSView()
        leftCol.translatesAutoresizingMaskIntoConstraints = false

        // Card 1: Image Queue (`store-utility-card`)
        let queueCard = AppleUtilityCard()
        queueTitleLabel.translatesAutoresizingMaskIntoConstraints = false
        queueTitleLabel.lineBreakMode = .byTruncatingTail

        queueCountLabel.translatesAutoresizingMaskIntoConstraints = false
        queueCountLabel.alignment = .center
        queueCountChip.addSubview(queueCountLabel)
        NSLayoutConstraint.activate([
            queueCountChip.widthAnchor.constraint(greaterThanOrEqualToConstant: 28),
            queueCountChip.heightAnchor.constraint(equalToConstant: 20),
            queueCountLabel.leadingAnchor.constraint(equalTo: queueCountChip.leadingAnchor, constant: 8),
            queueCountLabel.trailingAnchor.constraint(equalTo: queueCountChip.trailingAnchor, constant: -8),
            queueCountLabel.centerYAnchor.constraint(equalTo: queueCountChip.centerYAnchor),
        ])

        let queueWell = AppleUtilityCard(
            backgroundColor: DesignColors.surfacePearl,
            borderColor: DesignColors.hairline,
            cornerRadius: DesignRadius.md
        )
        let col = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("item"))
        col.width = 258
        tableView.addTableColumn(col)
        tableView.headerView = nil
        tableView.backgroundColor = DesignColors.surfacePearl
        tableView.rowHeight = 28
        tableView.selectionHighlightStyle = .regular
        tableView.dataSource = self
        tableView.delegate = self
        tableView.onDeleteRow = { [weak self] in self?.removeSelected() }
        tableView.registerForDraggedTypes([dragPasteboardType])

        let tableScroll = NSScrollView()
        tableScroll.translatesAutoresizingMaskIntoConstraints = false
        tableScroll.borderType = .noBorder
        tableScroll.drawsBackground = true
        tableScroll.backgroundColor = DesignColors.surfacePearl
        tableScroll.hasVerticalScroller = true
        tableScroll.autohidesScrollers = true
        tableScroll.documentView = tableView
        queueWell.addSubview(tableScroll)
        NSLayoutConstraint.activate([
            tableScroll.topAnchor.constraint(equalTo: queueWell.topAnchor, constant: 4),
            tableScroll.leadingAnchor.constraint(equalTo: queueWell.leadingAnchor, constant: 4),
            tableScroll.trailingAnchor.constraint(equalTo: queueWell.trailingAnchor, constant: -4),
            tableScroll.bottomAnchor.constraint(equalTo: queueWell.bottomAnchor, constant: -4),
        ])

        btnCaptureAdd.onPress = { [weak self] in self?.requestCapture() }
        btnImport.onPress = { [weak self] in self?.importFiles() }
        btnClear.onPress = { [weak self] in self?.clearQueue() }
        btnUp.onPress = { [weak self] in self?.moveSelectedUp() }
        btnDown.onPress = { [weak self] in self?.moveSelectedDown() }
        btnRemove.onPress = { [weak self] in self?.removeSelected() }

        let addRow = NSStackView(views: [btnCaptureAdd, btnImport, btnClear])
        addRow.orientation = .horizontal
        addRow.distribution = .fillEqually
        addRow.spacing = 6
        addRow.translatesAutoresizingMaskIntoConstraints = false

        let orderRow = NSStackView(views: [btnUp, btnDown, btnRemove])
        orderRow.orientation = .horizontal
        orderRow.distribution = .fillEqually
        orderRow.spacing = 6
        orderRow.translatesAutoresizingMaskIntoConstraints = false

        queueCard.addSubview(queueTitleLabel)
        queueCard.addSubview(queueCountChip)
        queueCard.addSubview(queueWell)
        queueCard.addSubview(addRow)
        queueCard.addSubview(orderRow)

        NSLayoutConstraint.activate([
            queueTitleLabel.topAnchor.constraint(equalTo: queueCard.topAnchor, constant: 14),
            queueTitleLabel.leadingAnchor.constraint(equalTo: queueCard.leadingAnchor, constant: 16),
            queueTitleLabel.trailingAnchor.constraint(lessThanOrEqualTo: queueCountChip.leadingAnchor, constant: -8),

            queueCountChip.centerYAnchor.constraint(equalTo: queueTitleLabel.centerYAnchor),
            queueCountChip.trailingAnchor.constraint(equalTo: queueCard.trailingAnchor, constant: -14),

            queueWell.topAnchor.constraint(equalTo: queueTitleLabel.bottomAnchor, constant: 10),
            queueWell.leadingAnchor.constraint(equalTo: queueCard.leadingAnchor, constant: 14),
            queueWell.trailingAnchor.constraint(equalTo: queueCard.trailingAnchor, constant: -14),
            queueWell.bottomAnchor.constraint(equalTo: addRow.topAnchor, constant: -10),

            addRow.leadingAnchor.constraint(equalTo: queueCard.leadingAnchor, constant: 14),
            addRow.trailingAnchor.constraint(equalTo: queueCard.trailingAnchor, constant: -14),
            addRow.bottomAnchor.constraint(equalTo: orderRow.topAnchor, constant: -6),

            orderRow.leadingAnchor.constraint(equalTo: queueCard.leadingAnchor, constant: 14),
            orderRow.trailingAnchor.constraint(equalTo: queueCard.trailingAnchor, constant: -14),
            orderRow.bottomAnchor.constraint(equalTo: queueCard.bottomAnchor, constant: -14),
        ])

        // Card 2: Layout & Background Configurator (`store-utility-card`)
        let paramCard = AppleUtilityCard()
        paramSectionLabel.translatesAutoresizingMaskIntoConstraints = false

        directionDropdown.onSelect = { [weak self] _, _ in
            self?.syncOverlapControlAvailability()
            self?.configChanged()
        }
        alignmentDropdown.onSelect = { [weak self] _, _ in self?.configChanged() }
        resizeDropdown.onSelect = { [weak self] _, _ in self?.configChanged() }
        bgDropdown.onSelect = { [weak self] _, _ in self?.configChanged() }
        overlapDropdown.onSelect = { [weak self] _, _ in self?.configChanged() }
        gapField.onCommit = { [weak self] _ in self?.configChanged() }
        paddingField.onCommit = { [weak self] _ in self?.configChanged() }

        customBgWell.color = DesignColors.canvas
        customBgWell.target = self
        customBgWell.action = #selector(colorWellChanged)
        customBgWell.translatesAutoresizingMaskIntoConstraints = false
        customBgWell.widthAnchor.constraint(equalToConstant: 32).isActive = true
        customBgWell.heightAnchor.constraint(equalToConstant: 26).isActive = true

        let bgControlRow = NSStackView(views: [bgDropdown, customBgWell])
        bgControlRow.orientation = .horizontal
        bgControlRow.alignment = .centerY
        bgControlRow.spacing = 6
        bgControlRow.translatesAutoresizingMaskIntoConstraints = false

        let paramRowsStack = NSStackView(views: [
            makeParamRow(dirLabel, directionDropdown),
            makeParamRow(alignLabel, alignmentDropdown),
            makeParamRow(resizeLabel, resizeDropdown),
            makeParamRow(gapLabel, gapField),
            makeParamRow(padLabel, paddingField),
            makeParamRow(bgLabel, bgControlRow),
            makeParamRow(overlapLabel, overlapDropdown),
        ])
        paramRowsStack.orientation = .vertical
        paramRowsStack.alignment = .leading
        paramRowsStack.spacing = 8
        paramRowsStack.translatesAutoresizingMaskIntoConstraints = false

        paramCard.addSubview(paramSectionLabel)
        paramCard.addSubview(paramRowsStack)

        NSLayoutConstraint.activate([
            paramSectionLabel.topAnchor.constraint(equalTo: paramCard.topAnchor, constant: 14),
            paramSectionLabel.leadingAnchor.constraint(equalTo: paramCard.leadingAnchor, constant: 16),
            paramSectionLabel.trailingAnchor.constraint(equalTo: paramCard.trailingAnchor, constant: -16),

            paramRowsStack.topAnchor.constraint(equalTo: paramSectionLabel.bottomAnchor, constant: 12),
            paramRowsStack.leadingAnchor.constraint(equalTo: paramCard.leadingAnchor, constant: 14),
            paramRowsStack.trailingAnchor.constraint(equalTo: paramCard.trailingAnchor, constant: -14),
            paramRowsStack.bottomAnchor.constraint(equalTo: paramCard.bottomAnchor, constant: -14),
        ])

        leftCol.addSubview(queueCard)
        leftCol.addSubview(paramCard)
        NSLayoutConstraint.activate([
            queueCard.topAnchor.constraint(equalTo: leftCol.topAnchor),
            queueCard.leadingAnchor.constraint(equalTo: leftCol.leadingAnchor),
            queueCard.trailingAnchor.constraint(equalTo: leftCol.trailingAnchor),
            queueCard.bottomAnchor.constraint(equalTo: paramCard.topAnchor, constant: -12),

            paramCard.leadingAnchor.constraint(equalTo: leftCol.leadingAnchor),
            paramCard.trailingAnchor.constraint(equalTo: leftCol.trailingAnchor),
            paramCard.bottomAnchor.constraint(equalTo: leftCol.bottomAnchor),
        ])

        // Right Gallery Column
        let rightCol = NSView()
        rightCol.translatesAutoresizingMaskIntoConstraints = false

        summaryLabel.lineBreakMode = .byWordWrapping
        summaryLabel.maximumNumberOfLines = 2
        summaryLabel.translatesAutoresizingMaskIntoConstraints = false
        summaryLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)
        summaryCard.addSubview(summaryLabel)
        NSLayoutConstraint.activate([
            summaryCard.heightAnchor.constraint(greaterThanOrEqualToConstant: 44),
            summaryLabel.topAnchor.constraint(equalTo: summaryCard.topAnchor, constant: 11),
            summaryLabel.bottomAnchor.constraint(equalTo: summaryCard.bottomAnchor, constant: -11),
            summaryLabel.leadingAnchor.constraint(equalTo: summaryCard.leadingAnchor, constant: 16),
            summaryLabel.trailingAnchor.constraint(equalTo: summaryCard.trailingAnchor, constant: -16),
        ])

        previewView.translatesAutoresizingMaskIntoConstraints = false
        previewView.onZoomChanged = { [weak self] text in
            self?.updateZoomReadout(text)
            self?.updateZoomControlStates()
        }

        btnZoomOut.onPress = { [weak self] in self?.previewView.zoomOut() }
        btnZoomIn.onPress = { [weak self] in self?.previewView.zoomIn() }
        btnZoomFit.onPress = { [weak self] in self?.previewView.zoomToFit() }
        btnZoomActual.onPress = { [weak self] in self?.previewView.zoomToActualSize() }

        zoomReadoutLabel.translatesAutoresizingMaskIntoConstraints = false
        zoomReadoutLabel.alignment = .center
        zoomBadgeCard.addSubview(zoomReadoutLabel)
        NSLayoutConstraint.activate([
            zoomBadgeCard.heightAnchor.constraint(equalToConstant: 28),
            zoomBadgeCard.widthAnchor.constraint(greaterThanOrEqualToConstant: 84),
            zoomReadoutLabel.leadingAnchor.constraint(equalTo: zoomBadgeCard.leadingAnchor, constant: 12),
            zoomReadoutLabel.trailingAnchor.constraint(equalTo: zoomBadgeCard.trailingAnchor, constant: -12),
            zoomReadoutLabel.centerYAnchor.constraint(equalTo: zoomBadgeCard.centerYAnchor),
        ])

        zoomHintLabel.lineBreakMode = .byTruncatingTail
        zoomHintLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let zoomSpacer = NSView()
        zoomSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)
        let zoomRow = NSStackView(views: [
            btnZoomOut,
            zoomBadgeCard,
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

        btnRefresh.onPress = { [weak self] in self?.configChanged() }
        btnCopy.onPress = { [weak self] in self?.copyStitched() }
        btnOpenEditor.onPress = { [weak self] in self?.editStitched() }
        btnSave.keyEquivalent = "\r"
        btnSave.onPress = { [weak self] in self?.saveStitched() }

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

        rightCol.addSubview(summaryCard)
        rightCol.addSubview(previewView)
        rightCol.addSubview(zoomRow)
        rightCol.addSubview(exportRow)

        root.addSubview(leftCol)
        root.addSubview(rightCol)

        NSLayoutConstraint.activate([
            leftCol.topAnchor.constraint(equalTo: root.topAnchor, constant: 16),
            leftCol.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 16),
            leftCol.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -16),
            leftCol.widthAnchor.constraint(equalToConstant: 326),

            rightCol.topAnchor.constraint(equalTo: root.topAnchor, constant: 16),
            rightCol.leadingAnchor.constraint(equalTo: leftCol.trailingAnchor, constant: 16),
            rightCol.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -16),
            rightCol.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -16),

            summaryCard.topAnchor.constraint(equalTo: rightCol.topAnchor),
            summaryCard.leadingAnchor.constraint(equalTo: rightCol.leadingAnchor),
            summaryCard.trailingAnchor.constraint(equalTo: rightCol.trailingAnchor),

            previewView.topAnchor.constraint(equalTo: summaryCard.bottomAnchor, constant: 12),
            previewView.leadingAnchor.constraint(equalTo: rightCol.leadingAnchor),
            previewView.trailingAnchor.constraint(equalTo: rightCol.trailingAnchor),
            previewView.bottomAnchor.constraint(equalTo: zoomRow.topAnchor, constant: -10),

            zoomRow.leadingAnchor.constraint(equalTo: rightCol.leadingAnchor),
            zoomRow.trailingAnchor.constraint(equalTo: rightCol.trailingAnchor),
            zoomRow.bottomAnchor.constraint(equalTo: exportRow.topAnchor, constant: -10),

            exportRow.leadingAnchor.constraint(equalTo: rightCol.leadingAnchor),
            exportRow.trailingAnchor.constraint(equalTo: rightCol.trailingAnchor),
            exportRow.bottomAnchor.constraint(equalTo: rightCol.bottomAnchor),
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
        queueTitleLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            L.tr("stitch.queue_title"),
            color: DesignColors.ink
        )
        refreshQueueCountBadge()
        paramSectionLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            L.tr("stitch.param.section"),
            color: DesignColors.ink
        )

        btnCaptureAdd.title = L.tr("stitch.btn.capture_add")
        btnImport.title = L.tr("stitch.btn.import")
        btnClear.title = L.tr("stitch.btn.clear")
        btnUp.title = L.tr("stitch.btn.up")
        btnDown.title = L.tr("stitch.btn.down")
        btnRemove.title = L.tr("stitch.btn.remove")

        dirLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.direction"), color: DesignColors.inkMuted48)
        alignLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.alignment"), color: DesignColors.inkMuted48)
        resizeLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.resize"), color: DesignColors.inkMuted48)
        gapLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.gap"), color: DesignColors.inkMuted48)
        padLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.padding"), color: DesignColors.inkMuted48)
        bgLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.background"), color: DesignColors.inkMuted48)
        overlapLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.smart_overlap"), color: DesignColors.inkMuted48)

        repopulateDropdown(overlapDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.param.overlap_off"), value: "off"),
            AppleDropdownOption(title: L.tr("stitch.param.overlap_auto"), value: "auto"),
        ], defaultIndex: 0)

        repopulateDropdown(directionDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.dir.vertical"), value: "vertical"),
            AppleDropdownOption(title: L.tr("stitch.dir.horizontal"), value: "horizontal"),
        ], defaultIndex: 0)
        syncOverlapControlAvailability()

        repopulateDropdown(alignmentDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.align.start"), value: "start"),
            AppleDropdownOption(title: L.tr("stitch.align.center"), value: "center"),
            AppleDropdownOption(title: L.tr("stitch.align.end"), value: "end"),
        ], defaultIndex: 1)

        repopulateDropdown(resizeDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.resize.none"), value: "none"),
            AppleDropdownOption(title: L.tr("stitch.resize.match_max"), value: "match_max"),
            AppleDropdownOption(title: L.tr("stitch.resize.match_min"), value: "match_min"),
            AppleDropdownOption(title: L.tr("stitch.resize.match_first"), value: "match_first"),
        ], defaultIndex: 0)

        repopulateDropdown(bgDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.bg.white"), value: "white"),
            AppleDropdownOption(title: L.tr("stitch.bg.dark_gray"), value: "dark_gray"),
            AppleDropdownOption(title: L.tr("stitch.bg.transparent"), value: "transparent"),
            AppleDropdownOption(title: L.tr("stitch.bg.custom"), value: "custom"),
        ], defaultIndex: 0)

        btnRefresh.title = L.tr("stitch.btn.refresh")
        btnCopy.title = L.tr("stitch.btn.copy")
        btnCopy.toolTip = AppStateManager.shared.copyTooltipText()
        btnOpenEditor.title = L.tr("stitch.btn.open_editor")
        btnSave.title = L.tr("stitch.btn.save")
        btnSave.toolTip = AppStateManager.shared.saveTooltipText()
        btnZoomFit.title = L.tr("stitch.zoom.fit")
        btnZoomActual.title = L.tr("stitch.zoom.actual")
        zoomHintLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("stitch.zoom.hint"),
            color: DesignColors.inkMuted48
        )
        previewView.setEmptyPlaceholder(L.tr("stitch.preview.empty"))
        updateZoomReadout(previewView.zoomStatusText())
        updateZoomControlStates()
    }

    /// Refreshes the tabular queue entry count chip.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshQueueCountBadge()`
    func refreshQueueCountBadge() {
        queueCountLabel.attributedStringValue = DesignTextStyle.navLink.attributed(
            "\(entries.count)",
            color: DesignColors.inkMuted80,
            alignment: .center,
            tabularDigits: true
        )
    }

    /// Updates the zoom percentage readout chip text with tabular numerals.
    ///
    /// - Parameters:
    ///   - text: Formatted zoom status text.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateZoomReadout("Fit (50%)")`
    private func updateZoomReadout(_ text: String) {
        let ready = lastRendered != nil && previewView.hasImage
        zoomReadoutLabel.attributedStringValue = DesignTextStyle.navLink.attributed(
            text,
            color: ready ? DesignColors.ink : DesignColors.inkMuted48,
            alignment: .center,
            tabularDigits: true
        )
    }

    /// Updates enabled & selected chip states for preview zoom and export controls.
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
        btnZoomFit.buttonStyle = .optionChip(selected: ready && previewView.isInFitMode)
        btnZoomActual.buttonStyle = .optionChip(selected: ready && previewView.isActualSize)
        btnCopy.isEnabled = ready
        btnOpenEditor.isEnabled = ready
        btnSave.isEnabled = ready
    }

    /// Replaces `dropdown` options while preserving the active index (or selecting `defaultIndex` on first load).
    ///
    /// - Parameters:
    ///   - dropdown: Target `AppleDropdownChip`.
    ///   - options: Localized option items.
    ///   - defaultIndex: Initial index when empty.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `repopulateDropdown(directionDropdown, options: [...], defaultIndex: 0)`
    private func repopulateDropdown(
        _ dropdown: AppleDropdownChip,
        options: [AppleDropdownOption],
        defaultIndex: Int
    ) {
        let idx = dropdown.selectedOption == nil ? defaultIndex : dropdown.selectedIndex
        dropdown.setOptions(options, selectedIndex: idx)
    }

    /// Updates `summaryCard` and `summaryLabel` with normal utility-card or dark-tile alert styling.
    ///
    /// - Parameters:
    ///   - text: Localized summary message.
    ///   - isMuted: Uses muted ink when queue is empty.
    ///   - isBlocked: Switches to dark `surfaceTile1` (`#272729`) high-contrast banner when safety limit blocks.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `setSummary("Output: 800 × 600 px", isMuted: false, isBlocked: false)`
    func setSummary(_ text: String, isMuted: Bool = false, isBlocked: Bool = false) {
        if isBlocked {
            summaryCard.setSurface(backgroundColor: DesignColors.surfaceTile1, borderColor: nil)
            summaryLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
                text,
                color: DesignColors.onDark,
                lineBreakMode: .byWordWrapping,
                tabularDigits: true
            )
        } else {
            summaryCard.setSurface(backgroundColor: DesignColors.canvas, borderColor: DesignColors.hairline)
            let style: DesignTextStyle = isMuted ? .caption : .captionStrong
            let ink = isMuted ? DesignColors.inkMuted48 : DesignColors.ink
            summaryLabel.attributedStringValue = style.attributed(
                text,
                color: ink,
                lineBreakMode: .byWordWrapping,
                tabularDigits: true
            )
        }
    }

    /// Recomputes live output dimensions and updates the preview from cached overlap-trimmed pixels.
    ///
    /// Reuses `lastRendered` when the queue and full stitch config are unchanged. Gap, padding,
    /// alignment, background, and resize edits restitch from the cached trimmed pixels. Queue,
    /// direction, or overlap changes rebuild that cache.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; memory-limit or layout errors are shown directly in `summaryCard`.
    /// - Example: `refreshEstimateAndPreview()`
    func refreshEstimateAndPreview() {
        guard !entries.isEmpty else {
            lastRendered = nil
            lastRenderedConfig = nil
            previewCacheKey = nil
            previewView.setImage(nil, hasTransparency: false)
            setSummary(L.tr("stitch.summary.empty"), isMuted: true, isBlocked: false)
            updateZoomReadout(previewView.zoomStatusText())
            updateZoomControlStates()
            return
        }

        let cfg = currentConfig()
        if lastRendered != nil, lastRenderedConfig == cfg, previewCacheMatches(cfg) {
            logStitchPreview("reused last rendered")
            updateZoomReadout(previewView.zoomStatusText())
            updateZoomControlStates()
            return
        }
        do {
            let handle = ensurePreviewHandle()
            let rebuiltOverlap = !previewCacheMatches(cfg)
            if rebuiltOverlap {
                try CoreBridge.stitchPreviewPrepare(
                    handle: handle,
                    images: entries.map(\.image),
                    direction: cfg.direction,
                    overlapMode: cfg.overlap_mode
                )
                previewCacheKey = StitchPreviewCacheKey(
                    queueGeneration: queueGeneration,
                    direction: cfg.direction,
                    overlapMode: cfg.overlap_mode
                )
            }
            let plan = try CoreBridge.stitchPreviewEstimate(handle: handle, config: cfg)
            let rendered = try CoreBridge.stitchPreviewRender(handle: handle, config: cfg)
            lastRendered = rendered
            lastRenderedConfig = cfg
            if rebuiltOverlap {
                logStitchPreview("rebuilt overlap-trimmed cache")
            } else {
                logStitchPreview("restitched from cached overlap-trimmed pixels")
            }
            let outW = plan.output_width
            let outH = plan.output_height
            let outBytes = plan.estimated_bytes
            let mb = String(format: "%.2f", Double(outBytes) / (1024.0 * 1024.0))
            setSummary(
                L.tr(
                    "stitch.summary.output",
                    [
                        "width": "\(outW)",
                        "height": "\(outH)",
                        "mb": mb,
                        "count": "\(entries.count)",
                    ]
                ),
                isMuted: false,
                isBlocked: false
            )
            previewView.setImage(rendered.toCGImage(), hasTransparency: cfg.background.a < 255)
            updateZoomReadout(previewView.zoomStatusText())
            updateZoomControlStates()
        } catch {
            lastRendered = nil
            lastRenderedConfig = nil
            previewView.setImage(nil, hasTransparency: false)
            setSummary(
                L.tr("stitch.summary.blocked", ["error": error.localizedDescription]),
                isMuted: false,
                isBlocked: true
            )
            updateZoomReadout(previewView.zoomStatusText())
            updateZoomControlStates()
        }
    }

    /// Recomputes layout when the custom background `NSColorWell` changes.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `customBgWell`.
    @objc private func colorWellChanged() {
        bgDropdown.select(index: 3)
        refreshEstimateAndPreview()
    }

    /// Recomputes layout when any stitch parameter control changes.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by UI controls.
    private func configChanged() {
        let gap = min(512, max(0, Int(gapField.textField.stringValue) ?? 0))
        let padding = min(512, max(0, Int(paddingField.textField.stringValue) ?? 0))
        gapField.textField.stringValue = "\(gap)"
        paddingField.textField.stringValue = "\(padding)"
        syncOverlapControlAvailability()
        refreshEstimateAndPreview()
    }

    /// Clears the stitch queue whenever the Stitcher window closes so the next `Stitch+` session starts fresh.
    ///
    /// Temporary hiding during `Capture+` uses `orderOut(nil)` and does not trigger this delegate callback.
    ///
    /// - Parameters:
    ///   - notification: AppKit window-close notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit when the user closes the Stitcher window.
    public func windowWillClose(_ notification: Notification) {
        clearQueue()
        CoreBridge.stitchPreviewDestroy(previewHandle)
        previewHandle = nil
    }

    /// Focuses the queue table when the Stitcher becomes key, unless a text field is editing.
    ///
    /// - Parameters:
    ///   - notification: AppKit window-key notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit when the Stitcher window becomes key.
    public func windowDidBecomeKey(_ notification: Notification) {
        if window?.firstResponder is NSTextView || window?.firstResponder is NSTextField {
            return
        }
        window?.makeFirstResponder(tableView)
    }

    /// Closes the Stitcher window and clears its queue when `Esc` is pressed outside an active text editor.
    ///
    /// - Parameters:
    ///   - sender: AppKit responder sender.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit on `Esc`.
    public override func cancelOperation(_ sender: Any?) {
        window?.close()
    }

}
