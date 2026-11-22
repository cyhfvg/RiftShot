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

    private let tableView = NSTableView()
    private let previewView = NSImageView()
    private let summaryLabel = NSTextField(labelWithString: "Queue is empty. Add captures or import images.")

    private let directionPopup = NSPopUpButton()
    private let alignmentPopup = NSPopUpButton()
    private let resizePopup = NSPopUpButton()
    private let gapField = NSTextField(string: "8")
    private let paddingField = NSTextField(string: "12")
    private let bgPopup = NSPopUpButton()
    private let customBgWell = NSColorWell()

    private var lastRendered: CoreImageData?
    private let dragPasteboardType = NSPasteboard.PasteboardType("com.riftshot.stitch.row")

    /// Creates a new multi-image stitcher panel window controller.
    ///
    /// - Parameters:
    ///   - onRequestCapture: Triggered when the user clicks "Capture & Add".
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

        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 980, height: 640),
            styleMask: [.titled, .closable, .miniaturizable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.title = "RiftShot Multi-Image Stitcher"
        win.center()
        win.isReleasedWhenClosed = false
        super.init(window: win)
        setupUI(in: win)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Appends a screenshot or edited image to the stitch queue and refreshes the live layout estimate & preview.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to append.
    ///   - label: Optional label; defaults to `"Image #N"`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `stitcher.appendImage(img, label: "Step 1")`
    public func appendImage(_ image: CoreImageData, label: String? = nil) {
        let name = label ?? "Capture #\(entries.count + 1)"
        entries.append(StitchQueueEntry(label: name, image: image))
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

        // Left sidebar: queue list + reorder buttons + stitch parameters
        let leftPane = NSStackView()
        leftPane.orientation = .vertical
        leftPane.alignment = .leading
        leftPane.spacing = 8
        leftPane.edgeInsets = NSEdgeInsets(top: 10, left: 10, bottom: 10, right: 10)
        leftPane.translatesAutoresizingMaskIntoConstraints = false

        let queueTitle = NSTextField(labelWithString: "Image Queue (drag rows or use Up/Down)")
        queueTitle.font = NSFont.boldSystemFont(ofSize: 12)
        leftPane.addArrangedSubview(queueTitle)

        let col = NSTableColumn(identifier: NSUserInterfaceItemIdentifier("item"))
        col.title = "Queued Images"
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
        tableScroll.widthAnchor.constraint(equalToConstant: 270).isActive = true
        tableScroll.heightAnchor.constraint(equalToConstant: 230).isActive = true
        leftPane.addArrangedSubview(tableScroll)

        // Queue control row 1
        let addRow = NSStackView(views: [
            makeButton("Capture+", action: #selector(requestCapture)),
            makeButton("Import...", action: #selector(importFiles)),
            makeButton("Clear", action: #selector(clearQueue)),
        ])
        addRow.orientation = .horizontal
        addRow.spacing = 6
        leftPane.addArrangedSubview(addRow)

        // Queue control row 2
        let orderRow = NSStackView(views: [
            makeButton("Up", action: #selector(moveSelectedUp)),
            makeButton("Down", action: #selector(moveSelectedDown)),
            makeButton("Remove", action: #selector(removeSelected)),
        ])
        orderRow.orientation = .horizontal
        orderRow.spacing = 6
        leftPane.addArrangedSubview(orderRow)

        // Parameters grid
        directionPopup.addItems(withTitles: ["Vertical", "Horizontal"])
        directionPopup.target = self
        directionPopup.action = #selector(configChanged)

        alignmentPopup.addItems(withTitles: ["Start (Left/Top)", "Center", "End (Right/Bottom)"])
        alignmentPopup.selectItem(at: 1)
        alignmentPopup.target = self
        alignmentPopup.action = #selector(configChanged)

        resizePopup.addItems(withTitles: ["Original Size", "Match Max", "Match Min", "Match First"])
        resizePopup.target = self
        resizePopup.action = #selector(configChanged)

        bgPopup.addItems(withTitles: ["White", "Dark Gray", "Transparent", "Custom"])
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

        leftPane.addArrangedSubview(makeParamRow("Direction:", directionPopup))
        leftPane.addArrangedSubview(makeParamRow("Alignment:", alignmentPopup))
        leftPane.addArrangedSubview(makeParamRow("Resize:", resizePopup))
        leftPane.addArrangedSubview(makeParamRow("Gap (px):", gapField))
        leftPane.addArrangedSubview(makeParamRow("Padding (px):", paddingField))

        let bgRow = NSStackView(views: [NSTextField(labelWithString: "Background:"), bgPopup, customBgWell])
        bgRow.orientation = .horizontal
        bgRow.spacing = 6
        leftPane.addArrangedSubview(bgRow)

        // Right pane: summary/safety banner + preview + export actions
        let rightPane = NSStackView()
        rightPane.orientation = .vertical
        rightPane.spacing = 8
        rightPane.edgeInsets = NSEdgeInsets(top: 10, left: 6, bottom: 10, right: 10)
        rightPane.translatesAutoresizingMaskIntoConstraints = false

        summaryLabel.font = NSFont.monospacedSystemFont(ofSize: 12, weight: .medium)
        summaryLabel.lineBreakMode = .byWordWrapping
        summaryLabel.maximumNumberOfLines = 2
        rightPane.addArrangedSubview(summaryLabel)

        previewView.imageScaling = .scaleProportionallyDown
        previewView.imageAlignment = .alignCenter
        previewView.wantsLayer = true
        previewView.layer?.backgroundColor = NSColor(white: 0.14, alpha: 1.0).cgColor
        previewView.layer?.cornerRadius = 6
        previewView.translatesAutoresizingMaskIntoConstraints = false
        rightPane.addArrangedSubview(previewView)

        let exportRow = NSStackView(views: [
            makeButton("Refresh Preview", action: #selector(configChanged)),
            NSView(),
            makeButton("Copy", action: #selector(copyStitched)),
            makeButton("Open in Editor", action: #selector(editStitched)),
            makeButton("Save...", action: #selector(saveStitched)),
        ])
        exportRow.orientation = .horizontal
        exportRow.spacing = 8
        rightPane.addArrangedSubview(exportRow)

        root.addSubview(leftPane)
        root.addSubview(rightPane)

        NSLayoutConstraint.activate([
            leftPane.topAnchor.constraint(equalTo: root.topAnchor),
            leftPane.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            leftPane.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            leftPane.widthAnchor.constraint(equalToConstant: 292),

            rightPane.topAnchor.constraint(equalTo: root.topAnchor),
            rightPane.leadingAnchor.constraint(equalTo: leftPane.trailingAnchor),
            rightPane.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            rightPane.bottomAnchor.constraint(equalTo: root.bottomAnchor),

            previewView.widthAnchor.constraint(greaterThanOrEqualToConstant: 400),
            previewView.heightAnchor.constraint(greaterThanOrEqualToConstant: 360),
        ])

        win.contentView = root
    }

    /// Creates a compact rounded button bound to `self`.
    ///
    /// - Parameters:
    ///   - title: Button label.
    ///   - action: Target selector.
    /// - Returns: Configured `NSButton`.
    /// - Throws: Never.
    /// - Example: `let b = makeButton("Copy", action: #selector(copyStitched))`
    private func makeButton(_ title: String, action: Selector) -> NSButton {
        let btn = NSButton(title: title, target: self, action: action)
        btn.bezelStyle = .rounded
        btn.controlSize = .small
        return btn
    }

    /// Creates a labeled horizontal parameter row.
    ///
    /// - Parameters:
    ///   - title: Parameter label text.
    ///   - control: Control view placed to the right of the label.
    /// - Returns: Horizontal `NSStackView`.
    /// - Throws: Never.
    /// - Example: `makeParamRow("Gap (px):", gapField)`
    private func makeParamRow(_ title: String, _ control: NSView) -> NSStackView {
        let label = NSTextField(labelWithString: title)
        label.widthAnchor.constraint(equalToConstant: 86).isActive = true
        control.widthAnchor.constraint(equalToConstant: 170).isActive = true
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
            previewView.image = nil
            summaryLabel.textColor = .secondaryLabelColor
            summaryLabel.stringValue = "Queue is empty. Add captures or import images."
            return
        }

        let cfg = currentConfig()
        let dims = entries.map { ($0.image.width, $0.image.height) }
        do {
            let plan = try CoreBridge.stitchEstimate(dimensions: dims, config: cfg)
            let mb = Double(plan.estimated_bytes) / (1024.0 * 1024.0)
            summaryLabel.textColor = .labelColor
            summaryLabel.stringValue = String(
                format: "Output: %u × %u px (~%.2f MiB, %d images)",
                plan.output_width,
                plan.output_height,
                mb,
                entries.count
            )
            let rendered = try CoreBridge.stitch(images: entries.map(\.image), config: cfg)
            lastRendered = rendered
            previewView.image = rendered.toNSImage()
        } catch {
            lastRendered = nil
            previewView.image = nil
            summaryLabel.textColor = .systemRed
            summaryLabel.stringValue = "Blocked by safety limit: \(error.localizedDescription)"
        }
    }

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
            summaryLabel.stringValue = "Copied stitched image (\(img.width) × \(img.height) px) to clipboard"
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
                summaryLabel.stringValue = "Saved stitched image to \(url.lastPathComponent)"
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
