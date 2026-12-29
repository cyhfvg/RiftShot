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
    weak var statusHistorySubmenu: NSMenu?
    var overlayController: MultiDisplayOverlayController?
    /// Bumps on every capture start so a slow ScreenCaptureKit callback cannot open an overlay after a newer hotkey.
    var captureGeneration: UInt64 = 0
    var editorController: EditorWindowController?
    private var stitchController: StitchWindowController?
    var aboutController: AboutWindowController?
    private var settingsController: SettingsWindowController?
    var updateController: UpdateWindowController?
    internal var hotKeyRefs: [EventHotKeyRef] = []
    internal var eventHandlerRef: EventHandlerRef?
    var saveToastWindow: NSWindow?
    /// Set after the unsaved-tab preflight succeeds so terminate does not ask a second time.
    var unsavedQuitApproved = false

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
        NSApp.appearance = NSAppearance(named: .aqua)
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

    /// Asks about unsaved editor tabs before menu Quit, `⌘Q`, Dock quit, or updater relaunch.
    ///
    /// Cancel or a failed save returns `.terminateCancel` and leaves RiftShot open.
    /// A prior successful preflight skips a second prompt.
    ///
    /// - Parameters:
    ///   - sender: Shared `NSApplication` instance.
    /// - Returns: `.terminateNow` after a prior approval, otherwise `.terminateLater` until the alert finishes.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit from `NSApp.terminate(_:)`.
    public func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        if unsavedQuitApproved {
            return .terminateNow
        }
        // Ask after this callback returns so the unsaved alert can run a normal modal session.
        DispatchQueue.main.async { [weak self] in
            guard let self else {
                NSApp.reply(toApplicationShouldTerminate: true)
                return
            }
            let allowed = self.prepareForQuitPreservingUnsavedEdits()
            NSApp.reply(toApplicationShouldTerminate: allowed)
        }
        return .terminateLater
    }

    /// Runs the editor all-dirty preflight, including unfinished inline text, and records approval.
    ///
    /// The updater calls this before launching its swap helper so Cancel cannot leave a helper
    /// waiting to replace a still-running app. Closing the Editor window still uses the same
    /// preflight through `windowShouldClose`.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when quit or update may continue, `false` when the user cancels or a save fails.
    /// - Throws: Never.
    /// - Example: `guard delegate.prepareForQuitPreservingUnsavedEdits() else { throw CancellationError() }`
    func prepareForQuitPreservingUnsavedEdits() -> Bool {
        if unsavedQuitApproved {
            return true
        }
        if let editor = editorController, editor.hasOpenTabs {
            guard editor.confirmCloseAllDirtyTabs() else {
                return false
            }
            editor.skipUnsavedPromptAfterQuitApproval = true
        }
        unsavedQuitApproved = true
        return true
    }

    /// Clears quit approval after an update helper fails to launch so later closes still ask.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `delegate.clearUnsavedQuitApproval()`
    func clearUnsavedQuitApproval() {
        unsavedQuitApproved = false
        editorController?.skipUnsavedPromptAfterQuitApproval = false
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

    /// Lazily creates or returns the single shared multi-tab annotation editor window controller.
    ///
    /// - Parameters: None.
    /// - Returns: Single shared `EditorWindowController`.
    /// - Throws: Never.
    /// - Example: `let editor = ensureEditorController()`
    func ensureEditorController() -> EditorWindowController {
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
    func openEditor(with image: CoreImageData, title: String? = nil) {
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
    func ensureStitchController() -> StitchWindowController {
        if let existing = stitchController {
            return existing
        }
        let ctrl = StitchWindowController(
            onRequestCapture: { [weak self] in
                self?.startCapture(
                    defaultAction: .addToStitch,
                    onCancelRestore: { [weak self] in
                        self?.presentStandaloneWindow(self?.stitchController?.window)
                    }
                )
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

    /// Imports one or more existing PNG/JPEG/WebP image files directly into the multi-image stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; decode errors are shown via `NSAlert`.
    /// - Example: Wired to menu bar and Dock menu items.
    @objc func importImagesToStitchQueue() {
        NSApp.activate(ignoringOtherApps: true)
        do {
            let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: true)
            guard !loaded.isEmpty else { return }
            let stitcher = ensureStitchController()
            for (name, img) in loaded {
                stitcher.appendImage(img, label: name)
            }
            presentStandaloneWindow(stitcher.window)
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
