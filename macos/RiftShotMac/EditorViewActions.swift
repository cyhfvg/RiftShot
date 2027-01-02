import AppKit
import Foundation

extension EditorWindowController {
    /// Clears any primary or multi-selected annotation IDs that were removed by undo or redo.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after `performUndo` and `performRedo`.
    func clearSelectionIfAnnotationGone() {
        guard let tab = activeTab else { return }
        tab.extraSelectedIDs.removeAll { findAnnotationKindDict(in: tab.session, id: $0) == nil }
        if let id = tab.selectedAnnotationID, findAnnotationKindDict(in: tab.session, id: id) == nil {
            tab.selectedAnnotationID = tab.extraSelectedIDs.popLast()
        }
    }

    /// Undoes the last edit in the active tab via `riftshot-core`.
    ///
    /// An unfinished stroke or selection drag is cancelled first, so the undo applies
    /// to the document and does not leave that gesture running on the restored image.
    /// The toolbar is copied from the restored selection so the next color or font edit
    /// does not write the values from before the undo.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Undo button or configured Undo shortcut.
    func performUndo() {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
        guard let tab = activeTab else { return }
        do {
            let res = try tab.session.undo()
            setStatusText(
                res.changed
                    ? L.tr("editor.status.undo_left", ["count": "\(res.undo_count)"])
                    : L.tr("editor.status.undo_empty")
            )
            clearSelectionIfAnnotationGone()
            syncToolbarToActiveSelection()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            updateWindowTitleAndStitchTabsState()
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Redoes the last undone edit in the active tab via `riftshot-core`.
    ///
    /// An unfinished stroke or selection drag is cancelled first, so the redo applies
    /// to the document and does not leave that gesture running on the restored image.
    /// The toolbar is copied from the restored selection so the next color or font edit
    /// does not write the values from before the redo.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Redo button or configured Redo shortcut.
    func performRedo() {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
        guard let tab = activeTab else { return }
        do {
            let res = try tab.session.redo()
            setStatusText(
                res.changed
                    ? L.tr("editor.status.redo_left", ["count": "\(res.redo_count)"])
                    : L.tr("editor.status.redo_empty")
            )
            clearSelectionIfAnnotationGone()
            syncToolbarToActiveSelection()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            updateWindowTitleAndStitchTabsState()
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Rotates or flips the active tab and clears its selection.
    ///
    /// An unfinished stroke or selection drag is cancelled first, because rotate and
    /// flip change the image the gesture coordinates were measured against.
    ///
    /// - Parameters:
    ///   - flip: `true` mirrors horizontally. `false` rotates 90 degrees clockwise.
    /// - Returns: None.
    /// - Throws: Never. Failures are shown in an alert.
    /// - Example: `transformActiveTab(flip: false)`
    func transformActiveTab(flip: Bool) {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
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
    /// An unfinished stroke or selection drag is cancelled first, so Delete does not
    /// remove marks while that gesture is still moving them.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Delete button or configured Delete shortcut.
    func deleteSelected() {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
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
    func bringSelectedToFront() {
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
    func sendSelectedToBack() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        try? tab.session.reorder(id: id, opName: "send_to_back")
        setStatusText(L.tr("editor.status.back"))
        refreshRenderedImage()
    }

    /// Handles the keyboard Copy shortcut (`⌘C`): duplicates a multi-selection (if two or more annotations
    /// are selected) inside one undo gesture, refreshes the canvas, and copies the composited image.
    ///
    /// Auto-repeated key events only recopy the image. A live selection drag, handle resize,
    /// unfinished stroke or crop, or marquee is left alone so the copy shortcut does not steal
    /// that gesture.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `canvasView.onCopyShortcut`.
    func handleCopyShortcut() {
        flushPendingTextStyleIfNeeded()
        let isRepeat = NSApp.currentEvent?.isARepeat == true
        let gestureActive = canvasView.draggingSelection
            || canvasView.resizingHandle != nil
            || !canvasView.strokePoints.isEmpty
            || canvasView.marqueeStart != nil
            || canvasView.marqueeRect != nil
        if !isRepeat, !gestureActive, let tab = activeTab {
            duplicateMultiSelection(tab: tab)
            refreshRenderedImage()
        }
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
    func copyComposited(allowOptionOverride: Bool = false) {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        guard let tab = activeTab else { return }
        do {
            let img = try renderFinalTabRGBA(tab)
            let quality = AppStateManager.shared.effectiveCopyQuality(
                optionOverride: allowOptionOverride && AppStateManager.isOptionOverridePressed()
            )
            let bytes = try MacScreenCapture.copyImageToPasteboard(img, quality: quality)
            HistoryStore.recordIfEnabled(img)
            tab.markClean()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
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
    func duplicateMultiSelection(tab: EditorTabItem) {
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
    func sendToStitch() {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        guard let tab = activeTab else { return }
        do {
            let img = try renderFinalTabRGBA(tab)
            onSendToStitch(img, tab.title)
            setStatusText(L.tr("editor.status.sent_stitch"))
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Renders all open panel tabs (with annotations and Beautify framing burned in) and sends them directly to the Stitcher window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Stitch Tabs button.
    func stitchAllOpenTabs() {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        guard tabs.count >= 2 else { return }
        do {
            var rendered: [(label: String, image: CoreImageData)] = []
            rendered.reserveCapacity(tabs.count)
            for tab in tabs {
                let img = try renderFinalTabRGBA(tab)
                rendered.append((label: tab.title, image: img))
            }
            onStitchAllTabs(rendered)
            setStatusText(L.tr("editor.status.stitched_tabs", ["count": "\(rendered.count)"]))
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Saves one tab's composited image as PNG, JPEG, or WebP via `NSSavePanel`.
    ///
    /// `tabID == nil` saves the active tab. A specific id renders that tab and does not call `selectTab`.
    ///
    /// - Parameters:
    ///   - tabID: Tab to save. `nil` uses the active tab.
    ///   - allowOptionOverride: `true` for button clicks (honors `⌥` one-shot inversion); `false` for shortcuts and close.
    /// - Returns: `true` when the file was saved, `false` when cancelled, missing, or failed.
    /// - Throws: Never.
    /// - Example: `saveComposited(tabID: id, allowOptionOverride: false)`
    @discardableResult
    func saveComposited(tabID: UUID? = nil, allowOptionOverride: Bool = false) -> Bool {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        let tab: EditorTabItem
        if let tabID {
            guard let found = tabs.first(where: { $0.id == tabID }) else { return false }
            tab = found
        } else {
            guard let active = activeTab else { return false }
            tab = active
        }
        do {
            let img = try renderFinalTabRGBA(tab)
            let initialQuality = AppStateManager.shared.effectiveSaveQuality(
                optionOverride: allowOptionOverride && AppStateManager.isOptionOverridePressed()
            )
            if let saved = try MacScreenCapture.saveImageInteractive(
                img,
                defaultName: "RiftShot-\(tab.title)",
                initialQuality: initialQuality,
                parentWindow: window
            ) {
                HistoryStore.recordIfEnabled(img)
                tab.markClean()
                tabBar.reload(tabs: tabs, activeTabID: activeTabID)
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
                return true
            }
        } catch {
            NSAlert(error: error).runModal()
        }
        return false
    }

    /// Renders `tab`'s final RGBA8 output including annotations and optional Beautify frame.
    ///
    /// - Parameters:
    ///   - tab: Panel tab to render.
    /// - Returns: Final RGBA8 image ready for export, stitching, or canvas caching.
    /// - Throws: `CoreBridgeError` if annotation compositing or Beautify rendering fails.
    /// - Example: `let img = try renderFinalTabRGBA(tab)`
    func renderFinalTabRGBA(_ tab: EditorTabItem) throws -> CoreImageData {
        let raw = try tab.session.renderRGBA()
        tab.cachedAnnotatedRGBA = raw
        return try framedOutput(for: tab, raw: raw)
    }

    /// Renders the active tab through its remembered Beautify frame before saving.
    ///
    /// - Parameters:
    ///   - tab: Active panel tab whose beautify configuration applies.
    ///   - raw: Raw composited RGBA8 image from the annotation session.
    /// - Returns: The image that should be written to disk (`raw` when beautify is disabled).
    /// - Throws: `CoreBridgeError` if the beautify frame fails to render.
    /// - Example: `let framed = try framedOutput(for: tab, raw: raw)`
    func framedOutput(for tab: EditorTabItem, raw: CoreImageData) throws -> CoreImageData {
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
    func colorDict(_ c: RgbaColorDTO) -> [String: Int] {
        ["r": Int(c.r), "g": Int(c.g), "b": Int(c.b), "a": Int(c.a)]
    }

    /// Serializes a JSON object dictionary into a UTF-8 string.
    ///
    /// - Parameters:
    ///   - dict: JSON-compatible dictionary.
    /// - Returns: UTF-8 JSON string.
    /// - Throws: `CoreBridgeError` if serialization fails.
    /// - Example: `let s = try encodeDict(["type": "line", ...])`
    func encodeDict(_ dict: [String: Any]) throws -> String {
        let data = try JSONSerialization.data(withJSONObject: dict)
        guard let str = String(data: data, encoding: .utf8) else {
            throw CoreBridgeError(code: 3, message: "failed to encode annotation JSON")
        }
        return str
    }
}