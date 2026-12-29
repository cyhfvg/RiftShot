import AppKit
import Foundation

/// Queue table that removes the selected row on Delete or Backspace.
final class StitchQueueTableView: NSTableView {
    /// Invoked when the user presses Delete or Backspace.
    var onDeleteRow: (() -> Void)?

    /// Removes the selected queue row on Delete or Backspace.
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        if event.keyCode == 51 || event.keyCode == 117 {
            onDeleteRow?()
            return
        }
        super.keyDown(with: event)
    }
}

extension StitchWindowController {
    /// Triggers a new capture-to-stitch selection session.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Capture+ button.
    func requestCapture() {
        window?.orderOut(nil)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.12) { [weak self] in
            self?.onRequestCapture()
        }
    }

    /// Imports external PNG/JPEG/WebP files into the stitch queue via `NSOpenPanel`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; decode errors are shown via `NSAlert`.
    /// - Example: Triggered by Import... button.
    func importFiles() {
        do {
            let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: true)
            guard !loaded.isEmpty else { return }
            for (name, img) in loaded {
                entries.append(StitchQueueEntry(label: name, image: img))
            }
            invalidateStitchPreviewCache()
            tableView.reloadData()
            selectLastQueueRow()
            refreshQueueCountBadge()
            refreshEstimateAndPreview()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Selects the last queue row so Delete, Up, and Down act on a visible selection.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after appending, importing, or replacing stitch images.
    func selectLastQueueRow() {
        guard !entries.isEmpty else {
            tableView.deselectAll(nil)
            return
        }
        tableView.selectRowIndexes(IndexSet(integer: entries.count - 1), byExtendingSelection: false)
        tableView.scrollRowToVisible(entries.count - 1)
    }

    /// Moves the currently selected queue row up one slot.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Up button.
    func moveSelectedUp() {
        let row = tableView.selectedRow
        guard row > 0 && row < entries.count else { return }
        entries.swapAt(row, row - 1)
        invalidateStitchPreviewCache()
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
    func moveSelectedDown() {
        let row = tableView.selectedRow
        guard row >= 0 && row + 1 < entries.count else { return }
        entries.swapAt(row, row + 1)
        invalidateStitchPreviewCache()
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
    func removeSelected() {
        let row = tableView.selectedRow
        guard row >= 0 && row < entries.count else { return }
        entries.remove(at: row)
        invalidateStitchPreviewCache()
        tableView.reloadData()
        if entries.isEmpty {
            tableView.deselectAll(nil)
        } else {
            let next = min(row, entries.count - 1)
            tableView.selectRowIndexes(IndexSet(integer: next), byExtendingSelection: false)
        }
        refreshQueueCountBadge()
        refreshEstimateAndPreview()
    }

    /// Clears all images from the stitch queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Clear button.
    func clearQueue() {
        entries.removeAll()
        invalidateStitchPreviewCache()
        previewView.zoomToFit()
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
    func copyStitched() {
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
    func editStitched() {
        guard let img = lastRendered else { return }
        onOpenInEditor(img)
    }

    /// Saves the stitched image to PNG, JPEG, or WebP via `NSSavePanel` using the effective quality preference (honors `⌥` override).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Save... button.
    func saveStitched() {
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
        let dest = max(0, min(entries.count, target))
        entries.insert(moved, at: dest)
        invalidateStitchPreviewCache()
        tableView.reloadData()
        tableView.selectRowIndexes(IndexSet(integer: dest), byExtendingSelection: false)
        tableView.scrollRowToVisible(dest)
        refreshEstimateAndPreview()
        return true
    }
}
