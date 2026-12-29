import AppKit
import Foundation

extension EditorWindowController {
    /// Writes the active tab composite to a temporary PNG for a file drag.
    ///
    /// - Parameters: None.
    /// - Returns: The file URL, or `nil` when there is no image.
    /// - Throws: Never.
    /// - Example: Assigned to `canvasView.onExportDragFile`.
    func exportDragFile() -> URL? {
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        guard let tab = activeTab,
              let rendered = try? renderFinalTabRGBA(tab),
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
    func saveCurrentTabScrollOrigin() {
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
    func applyCanvasZoom(_ command: EditorCanvasZoomCommand) {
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
    func canvasZoomAnchor() -> NSPoint {
        NSPoint(x: scrollView.bounds.midX, y: scrollView.bounds.midY)
    }

    /// Copies the session composite into the active tab cache while the canvas is showing drag pixels.
    ///
    /// The unframed drag path patches the canvas in place, so `cachedCGImage` and
    /// `cachedAnnotatedRGBA` stay at the pre-drag pixels until this store runs.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session leaves the previous cache in place.
    /// - Example: `storeLiveCompositeIfNeeded()`
    func storeLiveCompositeIfNeeded() {
        guard canvasView.hasLivePixels, let tab = activeTab else { return }
        guard let rendered = try? renderFinalTabRGBA(tab) else { return }
        tab.cachedCGImage = rendered.toCGImage()
    }

    /// Switches the active panel tab to `id`, restoring its image buffer and scroll position.
    ///
    /// - Parameters:
    ///   - id: Target tab UUID.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `selectTab(id: tab.id)`
    func selectTab(id: UUID) {
        guard id != activeTabID, tabs.contains(where: { $0.id == id }) else { return }
        saveCurrentTabScrollOrigin()
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
        storeLiveCompositeIfNeeded()
        activeTabID = id
        reloadActiveTabCanvas(reRender: false)
        syncToolbarToActiveSelection()
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
        syncBeautifyPanel(for: activeTab)
        window?.makeFirstResponder(canvasView)
    }

    /// Closes the panel tab identified by `id`; closes the Editor window when the last tab is closed.
    ///
    /// A fresh Escape on the unsaved alert discards that tab. The editor window closes only when it was the last tab.
    ///
    /// - Parameters:
    ///   - id: Tab UUID to close.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `closeTab(id: tab.id)`
    func closeTab(id: UUID) {
        guard let idx = tabs.firstIndex(where: { $0.id == id }) else { return }
        if tabs[idx].id == activeTabID {
            commitInlineEditorIfNeeded()
            flushPendingTextStyleIfNeeded()
            _ = canvasView.cancelActiveGestureIfNeeded()
        }
        if tabs[idx].isDirty {
            switch runUnsavedAnnotationsAlert() {
            case .alertFirstButtonReturn:
                if tabs[idx].id != activeTabID {
                    selectTab(id: tabs[idx].id)
                }
                guard saveComposited(allowOptionOverride: false) else {
                    return
                }
            case .alertSecondButtonReturn:
                break
            default:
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
            syncToolbarToActiveSelection()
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
    func moveTab(id: UUID, to index: Int) {
        guard let from = tabs.firstIndex(where: { $0.id == id }) else { return }
        saveCurrentTabScrollOrigin()
        commitInlineEditorIfNeeded()
        flushPendingTextStyleIfNeeded()
        _ = canvasView.cancelActiveGestureIfNeeded()
        storeLiveCompositeIfNeeded()
        if from != index, tabs.indices.contains(index) {
            let item = tabs.remove(at: from)
            tabs.insert(item, at: index)
        }
        if activeTabID != id {
            activeTabID = id
            reloadActiveTabCanvas(reRender: false)
            syncToolbarToActiveSelection()
        }
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
        window?.makeFirstResponder(canvasView)
    }

    /// Re-renders (or restores cached) composited pixels for the active tab onto `canvasView`.
    ///
    /// A same-tab refresh keeps an unfinished stroke or selection drag only while the
    /// canvas size, source size, and Beautify offset stay the same. A frame change
    /// cancels that gesture so the next pointer sample is not measured from a new origin.
    ///
    /// - Parameters:
    ///   - reRender: `true` to re-render fresh RGBA bytes from `riftshot-core`; `false` reuses cached `CGImage` if present.
    ///   - resetTransientGesture: `true` to drop an unfinished stroke or selection drag. Same-tab refreshes pass `false`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `reloadActiveTabCanvas(reRender: true)`
    func reloadActiveTabCanvas(reRender: Bool, resetTransientGesture: Bool = true) {
        guard let tab = activeTab else {
            canvasView.setImage(nil, width: 1, height: 1)
            return
        }
        if reRender || tab.cachedCGImage == nil {
            do {
                let rendered = try tab.session.renderRGBA()
                tab.cachedAnnotatedRGBA = rendered
                let display = try framedOutput(for: tab, raw: rendered)
                tab.cachedCGImage = display.toCGImage()
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        let imgW = tab.cachedCGImage?.width ?? Int(tab.session.width)
        let imgH = tab.cachedCGImage?.height ?? Int(tab.session.height)
        let srcW = Int(tab.session.width)
        let srcH = Int(tab.session.height)
        let offset = tab.beautifyConfig != nil
            ? CGPoint(x: max(0, (imgW - srcW) / 2), y: max(0, (imgH - srcH) / 2))
            : .zero
        let sourceSize = NSSize(width: max(1, srcW), height: max(1, srcH))
        if !resetTransientGesture,
           canvasView.imageSize != NSSize(width: CGFloat(max(1, imgW)), height: CGFloat(max(1, imgH)))
            || canvasView.contentSize != sourceSize
            || canvasView.contentOffset != offset {
            _ = canvasView.cancelActiveGestureIfNeeded()
        }
        canvasView.setImage(
            tab.cachedCGImage,
            width: imgW,
            height: imgH,
            contentOffset: offset,
            contentSize: sourceSize,
            resetTransientGesture: resetTransientGesture
        )
        syncCanvasSelection(tab: tab)
        scrollView.magnification = tab.magnification
        scrollView.contentView.scroll(to: tab.scrollOrigin)
        scrollView.reflectScrolledClipView(scrollView.contentView)
    }
}