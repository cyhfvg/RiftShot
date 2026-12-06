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
public final class StitchWindowController: NSWindowController, NSTableViewDataSource, NSTableViewDelegate {
    private var entries: [StitchQueueEntry] = []
    private let onRequestCapture: () -> Void
    private let onOpenInEditor: (CoreImageData) -> Void

    private let queueTitleLabel = NSTextField(labelWithString: "")
    private let queueCountChip = AppleUtilityCard(
        backgroundColor: DesignColors.canvasParchment,
        borderColor: nil,
        cornerRadius: DesignRadius.pillRadius(forHeight: 20)
    )
    private let queueCountLabel = NSTextField(labelWithString: "0")
    private let tableView = NSTableView()

    private let paramSectionLabel = NSTextField(labelWithString: "")
    private let summaryCard = AppleUtilityCard()
    private let summaryLabel = NSTextField(labelWithString: "")
    private let previewView = StitchPreviewView()

    private let btnZoomOut = AppleActionButton(title: "−", style: .circularIcon, size: .circular(diameter: 28))
    private let zoomBadgeCard = AppleUtilityCard(
        backgroundColor: DesignColors.canvas,
        borderColor: DesignColors.hairline,
        cornerRadius: DesignRadius.pillRadius(forHeight: 28)
    )
    private let zoomReadoutLabel = NSTextField(labelWithString: "")
    private let btnZoomIn = AppleActionButton(title: "+", style: .circularIcon, size: .circular(diameter: 28))
    private let btnZoomFit = AppleActionButton(style: .optionChip(selected: true), size: .compact)
    private let btnZoomActual = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let zoomHintLabel = NSTextField(labelWithString: "")

    private let btnCaptureAdd = AppleActionButton(style: .primary, size: .compact)
    private let btnImport = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let btnClear = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let btnUp = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let btnDown = AppleActionButton(style: .pearlCapsule, size: .compact)
    private let btnRemove = AppleActionButton(style: .pearlCapsule, size: .compact)

    private let dirLabel = NSTextField(labelWithString: "")
    private let alignLabel = NSTextField(labelWithString: "")
    private let resizeLabel = NSTextField(labelWithString: "")
    private let gapLabel = NSTextField(labelWithString: "")
    private let padLabel = NSTextField(labelWithString: "")
    private let bgLabel = NSTextField(labelWithString: "")
    private let overlapLabel = NSTextField(labelWithString: "")

    private let directionDropdown = AppleDropdownChip(size: .compact)
    private let alignmentDropdown = AppleDropdownChip(size: .compact)
    private let resizeDropdown = AppleDropdownChip(size: .compact)
    private let gapField = ApplePillInputView(initialText: "8", placeholder: "0", height: 26, textStyle: .navLink, tabularDigits: true)
    private let paddingField = ApplePillInputView(initialText: "12", placeholder: "0", height: 26, textStyle: .navLink, tabularDigits: true)
    private let bgDropdown = AppleDropdownChip(size: .compact)
    private let overlapDropdown = AppleDropdownChip(size: .compact)
    private let customBgWell = NSColorWell()

    private let btnRefresh = AppleActionButton(style: .pearlCapsule, size: .regular)
    private let btnCopy = AppleActionButton(style: .pearlCapsule, size: .regular)
    private let btnOpenEditor = AppleActionButton(style: .secondaryPill, size: .regular)
    private let btnSave = AppleActionButton(style: .primary, size: .regular)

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
        tableView.reloadData()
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
        previewView.zoomToFit()
        tableView.reloadData()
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

        directionDropdown.onSelect = { [weak self] _, _ in self?.configChanged() }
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
        overlapLabel.attributedStringValue = DesignTextStyle.navLink.attributed(L.tr("stitch.param.overlap"), color: DesignColors.inkMuted48)

        repopulateDropdown(overlapDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.param.overlap_off"), value: "off"),
            AppleDropdownOption(title: L.tr("stitch.param.overlap_auto"), value: "auto"),
        ], defaultIndex: 0)

        repopulateDropdown(directionDropdown, options: [
            AppleDropdownOption(title: L.tr("stitch.dir.vertical"), value: "vertical"),
            AppleDropdownOption(title: L.tr("stitch.dir.horizontal"), value: "horizontal"),
        ], defaultIndex: 0)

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
    private func refreshQueueCountBadge() {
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

    /// Creates a labeled horizontal parameter row inside the Layout & Background `store-utility-card`.
    ///
    /// - Parameters:
    ///   - label: Parameter label field.
    ///   - control: Control view placed to the right of the label.
    /// - Returns: Horizontal `NSStackView`.
    /// - Throws: Never.
    /// - Example: `makeParamRow(gapLabel, gapField)`
    private func makeParamRow(_ label: NSTextField, _ control: NSView) -> NSStackView {
        label.translatesAutoresizingMaskIntoConstraints = false
        label.widthAnchor.constraint(equalToConstant: 96).isActive = true
        control.translatesAutoresizingMaskIntoConstraints = false
        control.widthAnchor.constraint(equalToConstant: 196).isActive = true
        let row = NSStackView(views: [label, control])
        row.orientation = .horizontal
        row.alignment = .centerY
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
        let direction = directionDropdown.selectedIndex == 1 ? "horizontal" : "vertical"
        let alignment: String
        switch alignmentDropdown.selectedIndex {
        case 0: alignment = "start"
        case 2: alignment = "end"
        default: alignment = "center"
        }
        let resize: ResizeStrategyDTO
        switch resizeDropdown.selectedIndex {
        case 1: resize = ResizeStrategyDTO(mode: "match_max", target: nil)
        case 2: resize = ResizeStrategyDTO(mode: "match_min", target: nil)
        case 3: resize = ResizeStrategyDTO(mode: "match_first", target: nil)
        default: resize = ResizeStrategyDTO(mode: "none", target: nil)
        }
        let gap = UInt32(max(0, Int(gapField.textField.stringValue) ?? 0))
        let padding = UInt32(max(0, Int(paddingField.textField.stringValue) ?? 0))
        let bg: RgbaColorDTO
        switch bgDropdown.selectedIndex {
        case 1: bg = RgbaColorDTO.from(nsColor: DesignColors.surfaceTile1)
        case 2: bg = RgbaColorDTO.from(nsColor: DesignColors.surfaceBlack.withAlphaComponent(0.0))
        case 3: bg = RgbaColorDTO.from(nsColor: customBgWell.color)
        default: bg = RgbaColorDTO.from(nsColor: DesignColors.canvas)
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
            limits: limits,
            overlap_mode: overlapDropdown.selectedIndex == 1 ? "auto" : "off"
        )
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
    private func setSummary(_ text: String, isMuted: Bool = false, isBlocked: Bool = false) {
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

    /// Recomputes live output dimensions/memory guard via `CoreBridge.stitchEstimate` and updates preview.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; memory-limit or layout errors are shown directly in `summaryCard`.
    /// - Example: `refreshEstimateAndPreview()`
    private func refreshEstimateAndPreview() {
        guard !entries.isEmpty else {
            lastRendered = nil
            previewView.setImage(nil, hasTransparency: false)
            setSummary(L.tr("stitch.summary.empty"), isMuted: true, isBlocked: false)
            updateZoomReadout(previewView.zoomStatusText())
            updateZoomControlStates()
            return
        }

        let cfg = currentConfig()
        let dims = entries.map { ($0.image.width, $0.image.height) }
        do {
            let plan = try CoreBridge.stitchEstimate(dimensions: dims, config: cfg)
            let mb = String(format: "%.2f", Double(plan.estimated_bytes) / (1024.0 * 1024.0))
            setSummary(
                L.tr(
                    "stitch.summary.output",
                    [
                        "width": "\(plan.output_width)",
                        "height": "\(plan.output_height)",
                        "mb": mb,
                        "count": "\(entries.count)",
                    ]
                ),
                isMuted: false,
                isBlocked: false
            )
            let rendered = try CoreBridge.stitch(images: entries.map(\.image), config: cfg)
            lastRendered = rendered
            previewView.setImage(rendered.toCGImage(), hasTransparency: cfg.background.a < 255)
            updateZoomReadout(previewView.zoomStatusText())
            updateZoomControlStates()
        } catch {
            lastRendered = nil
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
    private func configChanged() { refreshEstimateAndPreview() }

    /// Triggers a new capture-to-stitch selection session.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Capture+ button.
    private func requestCapture() {
        let wasVisible = window?.isVisible ?? false
        window?.orderOut(nil)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) { [weak self] in
            self?.onRequestCapture()
            if wasVisible {
                DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) {
                    self?.window?.makeKeyAndOrderFront(nil)
                }
            }
        }
    }

    /// Imports external PNG/JPEG/WebP files into the stitch queue via `NSOpenPanel`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; decode errors are shown via `NSAlert`.
    /// - Example: Triggered by Import... button.
    private func importFiles() {
        do {
            let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: true)
            for (name, img) in loaded {
                entries.append(StitchQueueEntry(label: name, image: img))
            }
            tableView.reloadData()
            refreshQueueCountBadge()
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
    private func moveSelectedUp() {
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
    private func moveSelectedDown() {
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
    private func removeSelected() {
        let row = tableView.selectedRow
        guard row >= 0 && row < entries.count else { return }
        entries.remove(at: row)
        tableView.reloadData()
        refreshQueueCountBadge()
        refreshEstimateAndPreview()
    }

    /// Clears all images from the stitch queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Clear button.
    private func clearQueue() {
        entries.removeAll()
        tableView.reloadData()
        refreshQueueCountBadge()
        refreshEstimateAndPreview()
    }

    /// Copies the stitched image to the macOS clipboard using the effective quality preference (honors `⌥` override).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Copy button.
    private func copyStitched() {
        guard let img = lastRendered else { return }
        do {
            let quality = AppStateManager.shared.effectiveCopyQuality(
                optionOverride: AppStateManager.isOptionOverridePressed()
            )
            let bytes = try MacScreenCapture.copyImageToPasteboard(img, quality: quality)
            setSummary(
                L.tr(
                    "stitch.summary.copied_detail",
                    [
                        "width": "\(img.width)",
                        "height": "\(img.height)",
                        "mode": AppStateManager.shared.qualityShortLabel(quality),
                        "size": CoreBridge.formatByteSize(bytes),
                    ]
                )
            )
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Opens the stitched image inside the annotation editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Open in Editor button.
    private func editStitched() {
        guard let img = lastRendered else { return }
        onOpenInEditor(img)
    }

    /// Saves the stitched image to PNG, JPEG, or WebP via `NSSavePanel` using the effective quality preference (honors `⌥` override).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Save... button.
    private func saveStitched() {
        guard let img = lastRendered else { return }
        do {
            let initialQuality = AppStateManager.shared.effectiveSaveQuality(
                optionOverride: AppStateManager.isOptionOverridePressed()
            )
            if let saved = try MacScreenCapture.saveImageInteractive(
                img,
                defaultName: "RiftShot-Stitched",
                initialQuality: initialQuality,
                parentWindow: window
            ) {
                setSummary(
                    L.tr(
                        "stitch.summary.saved_detail",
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
        let cell = NSTextField(labelWithString: "")
        cell.attributedStringValue = DesignTextStyle.navLink.attributed(
            "\(row + 1). \(entry.label)  (\(entry.image.width)×\(entry.image.height))",
            color: DesignColors.ink,
            lineBreakMode: .byTruncatingMiddle,
            tabularDigits: true
        )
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
