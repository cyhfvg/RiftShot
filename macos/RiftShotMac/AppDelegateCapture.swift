import AppKit
import ApplicationServices
import Foundation

extension RiftShotAppDelegate {
    /// Begins a multi-display rectangular capture session with default action `.edit`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by menu bar or global capture shortcut.
    @objc func startCaptureArea() {
        startCapture(defaultAction: .edit)
    }

    /// Begins a multi-display rectangular capture session that appends directly into the Stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by menu bar or global stitch shortcut.
    @objc func startCaptureToStitch() {
        startCapture(defaultAction: .addToStitch)
    }

    /// Counts down using the saved freeze delay, then starts a rectangular capture into the editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the menu bar Delayed Capture item.
    @objc func startDelayedCapture() {
        let secs = Int(AppStateManager.shared.snapshot.settings.capture_delay_secs)
        CaptureDelayController.shared.begin(seconds: secs) { [weak self] in
            self?.startCapture(defaultAction: .edit)
        }
    }

    /// Freezes the desktop and click-selects the front-most window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the Capture Window menu item.
    @objc func startCaptureWindow() {
        startCapture(defaultAction: .edit, pickMode: .window)
    }

    /// Freezes the desktop and click-selects the control under the pointer.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the Capture Control menu item.
    @objc func startCaptureControl() {
        if !AXIsProcessTrusted() {
            let options = [kAXTrustedCheckOptionPrompt.takeUnretainedValue() as String: true] as CFDictionary
            _ = AXIsProcessTrustedWithOptions(options)
            let alert = NSAlert()
            alert.messageText = L.tr("overlay.accessibility.title")
            alert.informativeText = L.tr("overlay.accessibility.message")
            alert.addButton(withTitle: L.tr("overlay.accessibility.open"))
            alert.addButton(withTitle: L.tr("settings.btn.cancel"))
            if alert.runModal() == .alertFirstButtonReturn,
               let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility") {
                NSWorkspace.shared.open(url)
            }
            return
        }
        startCapture(defaultAction: .edit, pickMode: .control)
    }

    /// Re-captures the last committed selection rectangle silently without showing the selection overlay.
    ///
    /// Falls back to an interactive rectangular capture when no previous region has been recorded yet.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the repeat-region global hotkey.
    @objc func repeatLastRegionCapture() {
        if let last = AppStateManager.shared.snapshot.settings.last_region {
            captureRegionImmediately(last, action: .edit)
        } else {
            startCapture(defaultAction: .edit)
        }
    }

    /// Begins the auto-scrolling long-screenshot workflow on the selected region.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the scroll-capture global hotkey or menu item.
    @objc func startScrollCapture() {
        ScrollCapture.start { [weak self] stitched in
            self?.openEditor(with: stitched, title: L.tr("editor.tab_stitched"))
        }
    }

    /// Captures the last region silently into a pin window, or starts an interactive pin selection when none exists.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the quick-pin global hotkey.
    @objc func quickPinCapture() {
        if let last = AppStateManager.shared.snapshot.settings.last_region {
            captureRegionImmediately(last, action: .pin)
        } else {
            startCapture(defaultAction: .pin)
        }
    }

    /// Silently captures all displays and crops `region` directly into `action`, falling back to interactive selection if out of bounds.
    ///
    /// - Parameters:
    ///   - region: Previously committed virtual-desktop selection rectangle.
    ///   - action: Target confirm action (`.edit`, `.pin`, etc.).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `captureRegionImmediately(last, action: .edit)`
    func captureRegionImmediately(_ region: LogicalRectDTO, action: OverlayConfirmAction) {
        CaptureDelayController.shared.cancel()
        overlayController?.dismissAll()
        overlayController = nil
        captureGeneration &+= 1
        let generation = captureGeneration

        MacScreenCapture.captureAllDisplays { [weak self] result in
            guard let self, self.captureGeneration == generation else { return }
            switch result {
            case .failure(let err):
                if case MacCaptureError.permissionDenied = err {
                    MacScreenCapture.presentPermissionGuide()
                } else {
                    NSAlert(error: err).runModal()
                }
            case .success(let displays):
                if let cropped = try? VirtualDesktopCrop.crop(displays: displays, selection: region) {
                    self.handleCapturedImage(cropped, action: action, region: region)
                } else {
                    self.startCapture(defaultAction: action)
                }
            }
        }
    }

    /// Pins the current pasteboard image without any capture step, beeping when the clipboard has no image.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the paste-clipboard-pin global hotkey.
    @objc func pasteClipboardPin() {
        guard let image = clipboardImage() else {
            NSSound.beep()
            return
        }
        handleCapturedImage(image, action: .pin, region: nil)
    }

    /// Persists the committed capture rectangle into settings so repeat-region capture can reuse it.
    ///
    /// - Parameters:
    ///   - region: Committed selection rectangle, or `nil` when unavailable.
    /// - Returns: None.
    /// - Throws: Never; a failed save leaves the previous settings in place.
    /// - Example: Called from `handleCapturedImage` after every successful capture.
    func persistLastRegion(_ region: LogicalRectDTO?) {
        guard let region else { return }
        var settings = AppStateManager.shared.snapshot.settings
        if settings.last_region == region {
            return
        }
        settings.last_region = region
        try? AppStateManager.shared.saveAndApply(settings: settings)
    }

    /// Opens a screenshot chosen from the History menu.
    ///
    /// - Parameters:
    ///   - sender: Menu item whose `representedObject` is a PNG path.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the History submenu.
    @objc func openHistoryItem(_ sender: NSMenuItem) {
        guard let path = sender.representedObject as? String,
              let image = HistoryStore.load(path: path) else { return }
        openEditor(with: image, title: sender.title)
    }

    /// Pastes a clipboard image into a new editor tab.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Paste to Editor.
    @objc func pasteClipboardToEditor() {
        guard let image = clipboardImage() else { return }
        openEditor(with: image, title: nil)
    }

    /// Pastes a clipboard image into the stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Paste to Stitcher.
    @objc func pasteClipboardToStitch() {
        guard let image = clipboardImage() else { return }
        let stitcher = ensureStitchController()
        stitcher.appendImage(image)
        presentStandaloneWindow(stitcher.window)
    }

    /// Reads a PNG or TIFF image from the general pasteboard.
    ///
    /// - Parameters: None.
    /// - Returns: Decoded `CoreImageData`, or `nil` when no supported image is on the pasteboard.
    /// - Throws: Never.
    /// - Example: `if let image = clipboardImage() { ... }`
    func clipboardImage() -> CoreImageData? {
        let board = NSPasteboard.general
        if let urls = board.readObjects(forClasses: [NSURL.self], options: nil) as? [URL] {
            for url in urls where url.isFileURL {
                if let data = try? Data(contentsOf: url),
                   let image = try? CoreBridge.decode(data: data) {
                    return image
                }
            }
        }
        if let data = board.data(forType: .png) {
            return try? CoreBridge.decode(data: data)
        }
        if let data = board.data(forType: .tiff),
           let rep = NSBitmapImageRep(data: data),
           let png = rep.representation(using: .png, properties: [:]) {
            return try? CoreBridge.decode(data: png)
        }
        return nil
    }

    /// Captures all displays via `ScreenCaptureKit` and presents the multi-monitor selection overlay.
    ///
    /// A newer call invalidates an in-flight capture. The stale callback returns without opening a window,
    /// so a repeated hotkey cannot leave an overlay that `overlayController` no longer owns.
    ///
    /// - Parameters:
    ///   - defaultAction: Action executed on `Enter` or double-click.
    ///   - pickMode: Window/control pick mode (defaults to region selection).
    ///   - presetRegion: Optional selection in virtual-desktop logical points to preselect.
    ///   - onCancelRestore: Optional callback run when capture is cancelled or fails to restore a hidden caller window.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `startCapture(defaultAction: .edit)`
    func startCapture(
        defaultAction: OverlayConfirmAction,
        pickMode: OverlayPickMode = .region,
        presetRegion: LogicalRectDTO? = nil,
        onCancelRestore: (() -> Void)? = nil
    ) {
        CaptureDelayController.shared.cancel()
        overlayController?.dismissAll()
        overlayController = nil
        captureGeneration &+= 1
        let generation = captureGeneration

        MacScreenCapture.captureAllDisplays { [weak self] result in
            guard let self, self.captureGeneration == generation else { return }
            switch result {
            case .failure(let err):
                onCancelRestore?()
                if case MacCaptureError.permissionDenied = err {
                    MacScreenCapture.presentPermissionGuide()
                } else {
                    NSAlert(error: err).runModal()
                }
            case .success(let displays):
                let ctrl = MultiDisplayOverlayController(
                    displays: displays,
                    defaultAction: defaultAction,
                    pickMode: pickMode,
                    onComplete: { [weak self] cropped, action, region in
                        self?.overlayController = nil
                        self?.handleCapturedImage(cropped, action: action, region: region)
                    },
                    onCancel: { [weak self] in
                        self?.overlayController = nil
                        onCancelRestore?()
                    },
                    presetRegion: presetRegion
                )
                self.overlayController = ctrl
                ctrl.show()
            }
        }
    }

    /// Routes a cropped screenshot to clipboard, single-window tabbed editor, stitcher queue, or save panel.
    ///
    /// - Parameters:
    ///   - image: Cropped RGBA8 image returned by `riftshot-core`.
    ///   - action: User-selected confirm action.
    ///   - region: Committed selection rectangle in virtual-desktop logical points.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `handleCapturedImage(img, action: .edit, region: region)`
    func handleCapturedImage(
        _ image: CoreImageData,
        action: OverlayConfirmAction,
        region: LogicalRectDTO?
    ) {
        let optionOverride = AppStateManager.isOptionOverridePressed()
        persistLastRegion(region)
        switch action {
        case .copy:
            do {
                let quality = AppStateManager.shared.effectiveCopyQuality(optionOverride: optionOverride)
                _ = try MacScreenCapture.copyImageToPasteboard(image, quality: quality)
                HistoryStore.recordIfEnabled(image)
            } catch {
                NSAlert(error: error).runModal()
            }
        case .edit:
            openEditor(with: image, title: nil)
        case .addToStitch:
            let stitcher = ensureStitchController()
            stitcher.appendImage(image)
            presentStandaloneWindow(stitcher.window)
        case .save:
            let settings = AppStateManager.shared.snapshot.settings
            let original: Int32 = AppStateManager.shared.effectiveSaveQuality(optionOverride: optionOverride) == .original ? 1 : 0
            image.rgba.withUnsafeBytes { raw in
                guard let ptr = raw.bindMemory(to: UInt8.self).baseAddress else { return }
                settings.save_directory.withCString { dir in
                    settings.filename_template.withCString { template in
                        let result = riftshot_quick_save_rgba(
                            ptr, image.rgba.count, image.width, image.height, dir, template, original
                        )
                        do {
                            let data = try CoreBridge.consumeResult(result)
                            let path = String(data: data, encoding: .utf8) ?? ""
                            HistoryStore.recordIfEnabled(image)
                            if !path.isEmpty {
                                self.showSaveToast(path: path)
                            }
                        } catch {
                            NSAlert(error: error).runModal()
                        }
                    }
                }
            }
        case .pin:
            HistoryStore.recordIfEnabled(image)
            PinWindowController.shared.pin(
                image,
                onCopy: { img in
                    let quality = AppStateManager.shared.effectiveCopyQuality(
                        optionOverride: AppStateManager.isOptionOverridePressed()
                    )
                    do {
                        _ = try MacScreenCapture.copyImageToPasteboard(img, quality: quality)
                    } catch {
                        NSAlert(error: error).runModal()
                    }
                },
                onSave: { img in
                    let quality = AppStateManager.shared.effectiveSaveQuality(
                        optionOverride: AppStateManager.isOptionOverridePressed()
                    )
                    do {
                        _ = try MacScreenCapture.saveImageInteractive(img, initialQuality: quality)
                    } catch {
                        NSAlert(error: error).runModal()
                    }
                },
                onEdit: { [weak self] img in
                    self?.openEditor(with: img, title: nil)
                }
            )
        }
    }

}
