import AppKit
import ApplicationServices
import Carbon
import Foundation

/// Hotkey identifiers registered with macOS Carbon `RegisterEventHotKey`.
internal enum GlobalHotKeyID: UInt32 {
    case captureArea = 1
    case captureToStitch = 2
    case repeatLastRegion = 3
    case windowPick = 4
    case scrollCapture = 5
    case quickPin = 6
    case pasteClipboardPin = 7
}

/// Distributed notification name posted when a secondary RiftShot GUI launch hands focus to the primary instance.
private extension Notification.Name {
    static let riftShotActivateExistingInstance = Notification.Name("dev.csan.riftshot.activateExistingInstance")
}

/// Global C callback trampoline bridging Carbon hotkey events back to `RiftShotAppDelegate`.
///
/// - Parameters:
///   - nextHandler: Next Carbon event handler ref.
///   - event: Incoming Carbon event ref.
///   - userData: Unretained pointer to `RiftShotAppDelegate`.
/// - Returns: `OSStatus` (`noErr` when handled).
/// - Throws: Never.
/// - Example: Registered via `InstallEventHandler`.
internal func carbonHotKeyHandler(
    _ nextHandler: EventHandlerCallRef?,
    _ event: EventRef?,
    _ userData: UnsafeMutableRawPointer?
) -> OSStatus {
    guard let event, let userData else { return OSStatus(eventNotHandledErr) }
    var hotKeyID = EventHotKeyID()
    let status = GetEventParameter(
        event,
        EventParamName(kEventParamDirectObject),
        EventParamType(typeEventHotKeyID),
        nil,
        MemoryLayout<EventHotKeyID>.size,
        nil,
        &hotKeyID
    )
    guard status == noErr else { return status }

    let delegate = Unmanaged<RiftShotAppDelegate>.fromOpaque(userData).takeUnretainedValue()
    let idRaw = hotKeyID.id
    DispatchQueue.main.async {
        delegate.handleGlobalHotKey(id: idRaw)
    }
    return noErr
}

/// Main macOS AppKit delegate managing the single-instance lifecycle, dynamic Dock icon activation policy,
/// menu bar tray, icons, i18n language switching, customizable global hotkeys, Screen Recording permissions,
/// multi-display capture overlay, single-window multi-tab editor, stitcher panel, Settings, and About windows.
@MainActor
public final class RiftShotAppDelegate: NSObject, NSApplicationDelegate {
    var statusItem: NSStatusItem?
    private var overlayController: MultiDisplayOverlayController?
    /// Bumps on every capture start so a slow ScreenCaptureKit callback cannot open an overlay after a newer hotkey.
    private var captureGeneration: UInt64 = 0
    var editorController: EditorWindowController?
    private var stitchController: StitchWindowController?
    var aboutController: AboutWindowController?
    private var settingsController: SettingsWindowController?
    var updateController: UpdateWindowController?
    internal var hotKeyRefs: [EventHotKeyRef] = []
    internal var eventHandlerRef: EventHandlerRef?
    var saveToastWindow: NSWindow?

    /// Enforces single-instance GUI startup, configures icons & main menu, loads persisted settings (`"en"` default),
    /// builds the menu bar, registers global hotkeys, and observes standalone window lifecycle for Dock visibility.
    ///
    /// - Parameters:
    ///   - notification: AppKit finish-launching notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSApplication.shared.run()`.
    public func applicationDidFinishLaunching(_ notification: Notification) {
        if handOffToExistingInstanceIfRunning() {
            NSApp.terminate(nil)
            return
        }

        _ = AppStateManager.shared
        NSApp.setActivationPolicy(.accessory)
        NSApp.applicationIconImage = AppIcons.applicationIcon()
        rebuildMainMenu()
        setupStatusBarMenu()
        installCarbonEventHandlerIfNeeded()
        registerGlobalHotKeys(showConflictAlert: true)
        installWindowAndInstanceObservers()
    }

    /// Keeps the menu-bar resident application alive after all standalone windows are closed.
    ///
    /// - Parameters:
    ///   - sender: Shared `NSApplication` instance.
    /// - Returns: Always `false`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit when the last window closes.
    public func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool {
        false
    }

    /// Restores and brings open standalone RiftShot windows to front when the user clicks the Dock icon.
    ///
    /// - Parameters:
    ///   - sender: Shared `NSApplication` instance.
    ///   - flag: Whether AppKit reports visible windows.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit on Dock icon click.
    public func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        bringStandaloneWindowsToFront()
        return true
    }


    /// Cleans up registered Carbon global hotkeys and distributed observers before application termination.
    ///
    /// - Parameters:
    ///   - notification: AppKit termination notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func applicationWillTerminate(_ notification: Notification) {
        DistributedNotificationCenter.default().removeObserver(self)
        unregisterGlobalHotKeys()
        if let handler = eventHandlerRef {
            RemoveEventHandler(handler)
            eventHandlerRef = nil
        }
    }

    /// Detects an already-running RiftShot GUI instance (`dev.csan.riftshot`), activates it, and requests handoff.
    ///
    /// Guarantees a single macOS system application instance and strictly one Dock icon even if launched twice.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if another RiftShot instance was found and activated.
    /// - Throws: Never.
    /// - Example: `if handOffToExistingInstanceIfRunning() { NSApp.terminate(nil) }`
    private func handOffToExistingInstanceIfRunning() -> Bool {
        let bundleID = Bundle.main.bundleIdentifier ?? "dev.csan.riftshot"
        let currentExec = Bundle.main.executableURL?.standardizedFileURL
        let currentPID = NSRunningApplication.current.processIdentifier
        let existing = NSWorkspace.shared.runningApplications.first { app in
            guard app.processIdentifier != currentPID, !app.isTerminated else { return false }
            if app.bundleIdentifier == bundleID {
                return true
            }
            if let currentExec, app.executableURL?.standardizedFileURL == currentExec {
                return true
            }
            return false
        }
        guard let existing else {
            return false
        }
        existing.activate(options: [.activateAllWindows])
        DistributedNotificationCenter.default().postNotificationName(
            .riftShotActivateExistingInstance,
            object: nil,
            userInfo: nil,
            deliverImmediately: true
        )
        return true
    }

    /// Registers observers for settings changes, standalone window closure/minimization, and single-instance activation.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `applicationDidFinishLaunching(_:)`.
    private func installWindowAndInstanceObservers() {
        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.rebuildMainMenu()
                self?.rebuildStatusBarMenu()
                self?.registerGlobalHotKeys(showConflictAlert: false)
            }
        }

        NotificationCenter.default.addObserver(
            forName: NSWindow.willCloseNotification,
            object: nil,
            queue: .main
        ) { [weak self] note in
            let closingWindow = note.object as? NSWindow
            Task { @MainActor in
                guard let self, let win = closingWindow, self.isStandaloneWindow(win) else { return }
                self.syncDockActivationPolicy(excluding: win)
                self.rebuildStatusBarMenu()
            }
        }

        NotificationCenter.default.addObserver(
            forName: NSWindow.didMiniaturizeNotification,
            object: nil,
            queue: .main
        ) { [weak self] note in
            let target = note.object as? NSWindow
            Task { @MainActor in
                guard let self, let win = target, self.isStandaloneWindow(win) else { return }
                self.syncDockActivationPolicy(excluding: nil)
            }
        }

        NotificationCenter.default.addObserver(
            forName: .riftShotPinsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.rebuildStatusBarMenu()
            }
        }

        DistributedNotificationCenter.default().addObserver(
            forName: .riftShotActivateExistingInstance,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.bringStandaloneWindowsToFront()
            }
        }
    }

    /// Returns all instantiated standalone RiftShot windows that participate in macOS Dock icon visibility.
    ///
    /// Transient fullscreen capture overlays are intentionally excluded.
    ///
    /// - Parameters: None.
    /// - Returns: Array of standalone `NSWindow` instances.
    /// - Throws: Never.
    /// - Example: `let windows = standaloneWindows()`
    private func standaloneWindows() -> [NSWindow] {
        [
            editorController?.window,
            stitchController?.window,
            settingsController?.window,
            aboutController?.window,
            updateController?.window,
        ].compactMap { $0 }
    }

    /// Checks whether `window` is one of RiftShot's managed standalone windows.
    ///
    /// - Parameters:
    ///   - window: Candidate `NSWindow`.
    /// - Returns: `true` if `window` belongs to Editor, Stitcher, Settings, or About.
    /// - Throws: Never.
    /// - Example: `if isStandaloneWindow(win) { ... }`
    private func isStandaloneWindow(_ window: NSWindow) -> Bool {
        standaloneWindows().contains { $0 === window }
    }

    /// Returns whether at least one standalone window (other than `excluding`) is currently open or miniaturized.
    ///
    /// - Parameters:
    ///   - excluding: Optional window currently in the process of closing.
    /// - Returns: `true` if any standalone window remains open or minimized to the Dock.
    /// - Throws: Never.
    /// - Example: `if hasOpenStandaloneWindow(excluding: closingWin) { ... }`
    private func hasOpenStandaloneWindow(excluding: NSWindow?) -> Bool {
        standaloneWindows().contains { win in
            if let excluded = excluding, win === excluded {
                return false
            }
            return win.isVisible || win.isMiniaturized
        }
    }

    /// Synchronizes `NSApp.activationPolicy` so the macOS Dock displays one RiftShot icon whenever any
    /// standalone window is open or minimized, and hides the Dock icon once all standalone windows close.
    ///
    /// - Parameters:
    ///   - excluding: Optional window currently closing via `NSWindow.willCloseNotification`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `syncDockActivationPolicy(excluding: closingWindow)`
    private func syncDockActivationPolicy(excluding: NSWindow?) {
        let shouldShowDock = hasOpenStandaloneWindow(excluding: excluding)
        if shouldShowDock {
            if NSApp.activationPolicy() != .regular {
                NSApp.setActivationPolicy(.regular)
                NSApp.applicationIconImage = AppIcons.applicationIcon()
                NSApp.dockTile.display()
            }
        } else if NSApp.activationPolicy() != .accessory {
            NSApp.setActivationPolicy(.accessory)
        }
    }

    /// Presents a standalone window with native macOS `.regular` Dock activation and foreground focus.
    ///
    /// A mouse-up inside the Editor returns key status to the Editor after the action returns.
    /// This method orders `window` front immediately and again on the next main-queue turn so the
    /// newly opened window (Stitcher, Settings, About, Editor) stays in front.
    ///
    /// - Parameters:
    ///   - window: Standalone `NSWindow` to show and focus.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `presentStandaloneWindow(stitchController?.window)`
    func presentStandaloneWindow(_ window: NSWindow?) {
        guard let win = window else { return }
        let promotedFromAccessory = NSApp.activationPolicy() != .regular
        if promotedFromAccessory {
            NSApp.setActivationPolicy(.regular)
            NSApp.applicationIconImage = AppIcons.applicationIcon()
            NSApp.dockTile.display()
        }
        if win.isMiniaturized {
            win.deminiaturize(nil)
        }
        win.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
        DispatchQueue.main.async {
            guard win.isVisible || win.isMiniaturized else { return }
            if promotedFromAccessory {
                NSApp.applicationIconImage = AppIcons.applicationIcon()
                NSApp.dockTile.display()
            }
            NSApp.activate(ignoringOtherApps: true)
            if win.isMiniaturized {
                win.deminiaturize(nil)
            }
            win.makeKeyAndOrderFront(nil)
        }
    }

    /// Restores miniaturized standalone windows and brings all open standalone windows to front.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `applicationShouldHandleReopen(_:hasVisibleWindows:)`.
    private func bringStandaloneWindowsToFront() {
        let openWindows = standaloneWindows().filter { $0.isVisible || $0.isMiniaturized }
        guard !openWindows.isEmpty else { return }
        if NSApp.activationPolicy() != .regular {
            NSApp.setActivationPolicy(.regular)
            NSApp.applicationIconImage = AppIcons.applicationIcon()
            NSApp.dockTile.display()
        }
        for win in openWindows {
            if win.isMiniaturized {
                win.deminiaturize(nil)
            }
            win.orderFront(nil)
        }
        openWindows.first?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    /// Switches active UI language from the Menu Bar Language submenu.
    ///
    /// - Parameters:
    ///   - sender: Clicked `NSMenuItem` whose `representedObject` holds the locale code.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Language submenu items.
    @objc func selectLanguageFromMenu(_ sender: NSMenuItem) {
        guard let code = sender.representedObject as? String else { return }
        try? AppStateManager.shared.setLanguage(code)
    }

    /// Opens the Settings & Shortcuts standalone window with Dock icon visibility.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Settings & Shortcuts menu item.
    @objc func openSettingsWindow() {
        if settingsController == nil {
            settingsController = SettingsWindowController { [weak self] in
                self?.registerGlobalHotKeys(showConflictAlert: true)
                self?.rebuildStatusBarMenu()
            }
        }
        settingsController?.reloadFromCurrentState()
        presentStandaloneWindow(settingsController?.window)
    }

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

    /// Re-captures the last committed selection rectangle without a fresh selection step.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the repeat-region global hotkey.
    @objc func repeatLastRegionCapture() {
        let last = AppStateManager.shared.snapshot.settings.last_region
        guard last != nil else { return }
        startCapture(defaultAction: .edit, presetRegion: last)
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

    /// Captures the last region (or a fresh selection when none) straight into a pin window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the quick-pin global hotkey.
    @objc func quickPinCapture() {
        let last = AppStateManager.shared.snapshot.settings.last_region
        startCapture(defaultAction: .pin, presetRegion: last)
    }

    /// Pins the current pasteboard image without any capture step.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the paste-clipboard-pin global hotkey.
    @objc func pasteClipboardPin() {
        guard let image = clipboardImage() else { return }
        handleCapturedImage(image, action: .pin, region: nil)
    }

    /// Persists the committed capture rectangle into settings so repeat-region capture can reuse it.
    ///
    /// - Parameters:
    ///   - region: Committed selection rectangle, or `nil` when unavailable.
    /// - Returns: None.
    /// - Throws: Never; a failed save leaves the previous settings in place.
    /// - Example: Called from `handleCapturedImage` after every successful capture.
    private func persistLastRegion(_ region: LogicalRectDTO?) {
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
    private func clipboardImage() -> CoreImageData? {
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
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `startCapture(defaultAction: .edit)`
    func startCapture(
        defaultAction: OverlayConfirmAction,
        pickMode: OverlayPickMode = .region,
        presetRegion: LogicalRectDTO? = nil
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
    private func handleCapturedImage(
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

    /// Opens the local history directory in Finder.
    ///
    /// - Parameters:
    ///   - sender: Menu item. Unused.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to History > Open History Folder.
    @objc func openHistoryFolder(_ sender: Any?) {
        guard let data = try? CoreBridge.consumeResult(riftshot_history_dir_utf8()),
              let path = String(data: data, encoding: .utf8),
              !path.isEmpty
        else { return }
        let url = URL(fileURLWithPath: path)
        try? FileManager.default.createDirectory(at: url, withIntermediateDirectories: true)
        NSWorkspace.shared.open(url)
    }

    /// Deletes every PNG in the local history directory.
    ///
    /// - Parameters:
    ///   - sender: Menu item. Unused.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to History > Clear History.
    @objc func clearScreenshotHistory(_ sender: Any?) {
        let result = riftshot_history_clear()
        riftshot_free_result(result)
    }

    /// Toggles whether exported screenshots are written to the local history.
    ///
    /// - Parameters:
    ///   - sender: Menu item. Unused.
    /// - Returns: None.
    /// - Throws: Never. A failed save leaves the previous settings in place.
    /// - Example: Wired to History > Keep Local History.
    @objc func toggleHistoryEnabled(_ sender: Any?) {
        var settings = AppStateManager.shared.snapshot.settings
        settings.history_enabled.toggle()
        try? AppStateManager.shared.saveAndApply(settings: settings)
    }
    @objc func toggleLaunchAtLogin(_ sender: NSMenuItem) {
        let next = !LaunchAtLogin.isEnabled
        do {
            try LaunchAtLogin.set(next)
            var settings = AppStateManager.shared.snapshot.settings
            settings.launch_at_login = next
            try AppStateManager.shared.saveAndApply(settings: settings)
            sender.state = next ? .on : .off
        } catch {
            NSAlert(error: error).runModal()
        }
    }


    /// Lazily creates or returns the single shared multi-tab annotation editor window controller.
    ///
    /// - Parameters: None.
    /// - Returns: Single shared `EditorWindowController`.
    /// - Throws: Never.
    /// - Example: `let editor = ensureEditorController()`
    private func ensureEditorController() -> EditorWindowController {
        if let existing = editorController {
            return existing
        }
        let ctrl = EditorWindowController(
            onSendToStitch: { [weak self] annotated, label in
                guard let self else { return }
                let stitcher = self.ensureStitchController()
                stitcher.appendImage(annotated, label: label)
                self.presentStandaloneWindow(stitcher.window)
            },
            onStitchAllTabs: { [weak self] tabImages in
                guard let self else { return }
                let stitcher = self.ensureStitchController()
                stitcher.replaceImages(tabImages)
                self.presentStandaloneWindow(stitcher.window)
            }
        )
        editorController = ctrl
        return ctrl
    }

    /// Adds `image` as a new panel tab inside the single shared annotation editor window and focuses it.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to edit.
    ///   - title: Optional tab caption (defaults to localized `"Capture #N"`).
    /// - Returns: None.
    /// - Throws: Never; errors are displayed in an alert.
    /// - Example: `openEditor(with: cropped, title: nil)`
    private func openEditor(with image: CoreImageData, title: String? = nil) {
        do {
            let editor = ensureEditorController()
            try editor.addTab(image: image, title: title)
            presentStandaloneWindow(editor.window)
            rebuildStatusBarMenu()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Brings the existing shared multi-tab Editor window back to front when open tabs exist.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Menu Bar & Dock menu.
    @objc func showExistingEditorWindow() {
        guard let editor = editorController, editor.hasOpenTabs else { return }
        presentStandaloneWindow(editor.window)
    }

    /// Lazily creates or returns the shared multi-image stitcher window controller.
    ///
    /// - Parameters: None.
    /// - Returns: Active `StitchWindowController`.
    /// - Throws: Never.
    /// - Example: `let stitcher = ensureStitchController()`
    private func ensureStitchController() -> StitchWindowController {
        if let existing = stitchController {
            return existing
        }
        let ctrl = StitchWindowController(
            onRequestCapture: { [weak self] in
                self?.startCapture(defaultAction: .addToStitch)
            },
            onOpenInEditor: { [weak self] stitched in
                self?.openEditor(with: stitched, title: L.tr("editor.tab_stitched"))
            }
        )
        stitchController = ctrl
        return ctrl
    }

    /// Opens the multi-image stitcher window from the menu bar or Dock menu.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc func openStitchPanel() {
        let ctrl = ensureStitchController()
        presentStandaloneWindow(ctrl.window)
    }

    /// Opens one or more existing PNG/JPEG/WebP image files as tabs in the single shared annotation editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc func openImageInEditor() {
        NSApp.activate(ignoringOtherApps: true)
        do {
            let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: true)
            for (name, img) in loaded {
                openEditor(with: img, title: name)
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

}

/// C ABI entry point invoked by the unified single-file `RiftShot` binary to start the native macOS AppKit shell.
///
/// - Parameters: None.
/// - Returns: Process exit code (`0` on clean exit).
/// - Throws: Never.
/// - Example: `unsafe { riftshot_mac_run_app() }` from Rust `main.rs`.
@_cdecl("riftshot_mac_run_app")
public func riftshotMacRunApp() -> Int32 {
    MainActor.assumeIsolated {
        let app = NSApplication.shared
        let delegate = RiftShotAppDelegate()
        app.delegate = delegate
        withExtendedLifetime(delegate) {
            app.run()
        }
    }
    return 0
}
