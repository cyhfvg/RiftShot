import AppKit
import ApplicationServices
import Carbon
import Foundation

/// Hotkey identifiers registered with macOS Carbon `RegisterEventHotKey`.
private enum GlobalHotKeyID: UInt32 {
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
private func carbonHotKeyHandler(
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
    private var statusItem: NSStatusItem?
    private var overlayController: MultiDisplayOverlayController?
    /// Bumps on every capture start so a slow ScreenCaptureKit callback cannot open an overlay after a newer hotkey.
    private var captureGeneration: UInt64 = 0
    private var editorController: EditorWindowController?
    private var stitchController: StitchWindowController?
    private var aboutController: AboutWindowController?
    private var settingsController: SettingsWindowController?
    private var updateController: UpdateWindowController?
    private var hotKeyRefs: [EventHotKeyRef] = []
    private var eventHandlerRef: EventHandlerRef?
    private var saveToastWindow: NSWindow?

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

    /// Provides quick localized actions when the user right-clicks RiftShot's single Dock icon.
    ///
    /// - Parameters:
    ///   - sender: Shared `NSApplication` instance.
    /// - Returns: Configured `NSMenu` with capture and window actions.
    /// - Throws: Never.
    /// - Example: Queried automatically by macOS Dock.
    public func applicationDockMenu(_ sender: NSApplication) -> NSMenu? {
        let mgr = AppStateManager.shared
        let menu = NSMenu()

        let captureItem = NSMenuItem(
            title: L.tr("menu.capture_area", ["shortcut": mgr.shortcutDisplay("capture_area")]),
            action: #selector(startCaptureArea),
            keyEquivalent: ""
        )
        captureItem.target = self
        menu.addItem(captureItem)

        let stitchCaptureItem = NSMenuItem(
            title: L.tr("menu.capture_stitch", ["shortcut": mgr.shortcutDisplay("capture_to_stitch")]),
            action: #selector(startCaptureToStitch),
            keyEquivalent: ""
        )
        stitchCaptureItem.target = self
        menu.addItem(stitchCaptureItem)

        let delayedItem = NSMenuItem(
            title: L.tr(
                "menu.capture_delayed",
                ["seconds": "\(mgr.snapshot.settings.capture_delay_secs)"]
            ),
            action: #selector(startDelayedCapture),
            keyEquivalent: ""
        )
        delayedItem.target = self
        menu.addItem(delayedItem)

        let windowItem = NSMenuItem(
            title: L.tr("menu.capture_window"),
            action: #selector(startCaptureWindow),
            keyEquivalent: ""
        )
        windowItem.target = self
        menu.addItem(windowItem)

        let controlItem = NSMenuItem(
            title: L.tr("menu.capture_control"),
            action: #selector(startCaptureControl),
            keyEquivalent: ""
        )
        controlItem.target = self
        menu.addItem(controlItem)

        menu.addItem(.separator())

        let repeatRegionItem = NSMenuItem(
            title: L.tr(
                "menu.repeat_region",
                ["shortcut": mgr.shortcutDisplay("repeat_last_region")]
            ),
            action: #selector(repeatLastRegionCapture),
            keyEquivalent: ""
        )
        repeatRegionItem.target = self
        menu.addItem(repeatRegionItem)

        let scrollCaptureItem = NSMenuItem(
            title: L.tr("menu.scroll_capture"),
            action: #selector(startScrollCapture),
            keyEquivalent: ""
        )
        scrollCaptureItem.target = self
        menu.addItem(scrollCaptureItem)

        let quickPinItem = NSMenuItem(
            title: L.tr("menu.quick_pin"),
            action: #selector(quickPinCapture),
            keyEquivalent: ""
        )
        quickPinItem.target = self
        menu.addItem(quickPinItem)

        let pastePinItem = NSMenuItem(
            title: L.tr("menu.paste_pin"),
            action: #selector(pasteClipboardPin),
            keyEquivalent: ""
        )
        pastePinItem.target = self
        menu.addItem(pastePinItem)

        let historyParent = NSMenuItem(title: L.tr("menu.history"), action: nil, keyEquivalent: "")
        historyParent.submenu = HistoryStore.submenu(target: self, action: #selector(openHistoryItem(_:)))
        menu.addItem(historyParent)

        let pasteEditorItem = NSMenuItem(
            title: L.tr("menu.paste_editor"),
            action: #selector(pasteClipboardToEditor),
            keyEquivalent: ""
        )
        pasteEditorItem.target = self
        menu.addItem(pasteEditorItem)
        let pasteStitchItem = NSMenuItem(
            title: L.tr("menu.paste_stitch"),
            action: #selector(pasteClipboardToStitch),
            keyEquivalent: ""
        )
        pasteStitchItem.target = self
        menu.addItem(pasteStitchItem)

        appendPinManagementItems(to: menu)

        menu.addItem(.separator())
        let loginItem = NSMenuItem(
            title: L.tr("menu.launch_at_login"),
            action: #selector(toggleLaunchAtLogin(_:)),
            keyEquivalent: ""
        )
        loginItem.target = self
        loginItem.state = LaunchAtLogin.isEnabled ? .on : .off
        menu.addItem(loginItem)


        if let editor = editorController, editor.hasOpenTabs {
            let showEditorItem = NSMenuItem(
                title: L.tr("menu.open_editor_window"),
                action: #selector(showExistingEditorWindow),
                keyEquivalent: ""
            )
            showEditorItem.target = self
            menu.addItem(showEditorItem)
        }

        let openStitchItem = NSMenuItem(
            title: L.tr("menu.open_stitcher"),
            action: #selector(openStitchPanel),
            keyEquivalent: ""
        )
        openStitchItem.target = self
        menu.addItem(openStitchItem)

        let settingsItem = NSMenuItem(
            title: L.tr("menu.settings_shortcuts"),
            action: #selector(openSettingsWindow),
            keyEquivalent: ""
        )
        settingsItem.target = self
        menu.addItem(settingsItem)

        let updateItem = NSMenuItem(
            title: L.tr("menu.check_updates"),
            action: #selector(checkForUpdatesMenuAction),
            keyEquivalent: ""
        )
        updateItem.target = self
        menu.addItem(updateItem)

        return menu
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
    private func presentStandaloneWindow(_ window: NSWindow?) {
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

    /// Installs or refreshes the native macOS application `mainMenu` (`RiftShot`, `Edit`, `Window`)
    /// so `.regular` Dock mode supports standard `⌘C`/`⌘V`/`⌘A`/`⌘W`/`⌘M` and native window switching.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `rebuildMainMenu()`
    private func rebuildMainMenu() {
        let mainMenu = NSMenu()

        // Application menu
        let appMenuItem = NSMenuItem()
        let appMenu = NSMenu(title: L.tr("app.name"))
        let aboutItem = NSMenuItem(title: L.tr("menu.about"), action: #selector(showAbout), keyEquivalent: "")
        aboutItem.target = self
        appMenu.addItem(aboutItem)

        let updateAppItem = NSMenuItem(
            title: L.tr("menu.check_updates"),
            action: #selector(checkForUpdatesMenuAction),
            keyEquivalent: ""
        )
        updateAppItem.target = self
        appMenu.addItem(updateAppItem)
        appMenu.addItem(.separator())

        let settingsItem = NSMenuItem(
            title: L.tr("menu.settings_shortcuts"),
            action: #selector(openSettingsWindow),
            keyEquivalent: ","
        )
        settingsItem.target = self
        appMenu.addItem(settingsItem)
        appMenu.addItem(.separator())

        let hideItem = NSMenuItem(
            title: L.tr("menu.hide_app", ["app": L.tr("app.name")]),
            action: #selector(NSApplication.hide(_:)),
            keyEquivalent: "h"
        )
        appMenu.addItem(hideItem)
        let hideOthersItem = NSMenuItem(
            title: L.tr("menu.hide_others"),
            action: #selector(NSApplication.hideOtherApplications(_:)),
            keyEquivalent: "h"
        )
        hideOthersItem.keyEquivalentModifierMask = [.command, .option]
        appMenu.addItem(hideOthersItem)
        appMenu.addItem(
            NSMenuItem(
                title: L.tr("menu.show_all"),
                action: #selector(NSApplication.unhideAllApplications(_:)),
                keyEquivalent: ""
            )
        )
        appMenu.addItem(.separator())

        let quitItem = NSMenuItem(title: L.tr("menu.quit"), action: #selector(quitApp), keyEquivalent: "q")
        quitItem.target = self
        appMenu.addItem(quitItem)
        appMenuItem.submenu = appMenu
        mainMenu.addItem(appMenuItem)

        // Edit menu (enables native Cut/Copy/Paste/Select All inside text prompt & numeric fields)
        let editMenuItem = NSMenuItem()
        let editMenu = NSMenu(title: L.tr("menu.edit"))
        editMenu.addItem(NSMenuItem(title: L.tr("menu.cut"), action: #selector(NSText.cut(_:)), keyEquivalent: "x"))
        editMenu.addItem(NSMenuItem(title: L.tr("menu.copy"), action: #selector(NSText.copy(_:)), keyEquivalent: "c"))
        editMenu.addItem(NSMenuItem(title: L.tr("menu.paste"), action: #selector(NSText.paste(_:)), keyEquivalent: "v"))
        editMenu.addItem(NSMenuItem(title: L.tr("menu.select_all"), action: #selector(NSText.selectAll(_:)), keyEquivalent: "a"))
        editMenuItem.submenu = editMenu
        mainMenu.addItem(editMenuItem)

        // Window menu (automatically lists all open RiftShot standalone windows for easy switching)
        let windowMenuItem = NSMenuItem()
        let windowMenu = NSMenu(title: L.tr("menu.window"))
        windowMenu.addItem(
            NSMenuItem(
                title: L.tr("menu.minimize"),
                action: #selector(NSWindow.performMiniaturize(_:)),
                keyEquivalent: "m"
            )
        )
        let closeItem = NSMenuItem(
            title: L.tr("menu.close_window"),
            action: #selector(closeActiveTabOrKeyWindow),
            keyEquivalent: "w"
        )
        closeItem.target = self
        windowMenu.addItem(closeItem)
        windowMenu.addItem(.separator())
        windowMenu.addItem(
            NSMenuItem(
                title: L.tr("menu.bring_all_front"),
                action: #selector(NSApplication.arrangeInFront(_:)),
                keyEquivalent: ""
            )
        )
        windowMenuItem.submenu = windowMenu
        mainMenu.addItem(windowMenuItem)

        NSApp.mainMenu = mainMenu
        NSApp.windowsMenu = windowMenu
    }

    /// Creates the persistent macOS menu bar status item with the embedded RiftShot icon.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `applicationDidFinishLaunching(_:)`.
    private func setupStatusBarMenu() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let button = item.button {
            button.image = AppIcons.menuBarIcon()
        }
        statusItem = item
        rebuildStatusBarMenu()
    }

    /// Rebuilds the status bar dropdown menu to reflect active localized strings and shortcut badges.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called on launch and whenever language, open windows, or shortcuts change.
    private func rebuildStatusBarMenu() {
        guard let item = statusItem else { return }
        let mgr = AppStateManager.shared
        let capShort = mgr.shortcutDisplay("capture_area")
        let stitchShort = mgr.shortcutDisplay("capture_to_stitch")

        item.button?.toolTip = L.tr(
            "app.tray_tooltip",
            ["capture": capShort, "stitch": stitchShort]
        )

        let menu = NSMenu()
        let captureItem = NSMenuItem(
            title: L.tr("menu.capture_area", ["shortcut": capShort]),
            action: #selector(startCaptureArea),
            keyEquivalent: ""
        )
        captureItem.target = self
        menu.addItem(captureItem)

        let stitchCaptureItem = NSMenuItem(
            title: L.tr("menu.capture_stitch", ["shortcut": stitchShort]),
            action: #selector(startCaptureToStitch),
            keyEquivalent: ""
        )
        stitchCaptureItem.target = self
        menu.addItem(stitchCaptureItem)

        let delayedItem = NSMenuItem(
            title: L.tr(
                "menu.capture_delayed",
                ["seconds": "\(mgr.snapshot.settings.capture_delay_secs)"]
            ),
            action: #selector(startDelayedCapture),
            keyEquivalent: ""
        )
        delayedItem.target = self
        menu.addItem(delayedItem)

        let windowItem = NSMenuItem(
            title: L.tr("menu.capture_window"),
            action: #selector(startCaptureWindow),
            keyEquivalent: ""
        )
        windowItem.target = self
        menu.addItem(windowItem)

        let controlItem = NSMenuItem(
            title: L.tr("menu.capture_control"),
            action: #selector(startCaptureControl),
            keyEquivalent: ""
        )
        controlItem.target = self
        menu.addItem(controlItem)

        menu.addItem(.separator())

        let repeatRegionItem = NSMenuItem(
            title: L.tr(
                "menu.repeat_region",
                ["shortcut": mgr.shortcutDisplay("repeat_last_region")]
            ),
            action: #selector(repeatLastRegionCapture),
            keyEquivalent: ""
        )
        repeatRegionItem.target = self
        menu.addItem(repeatRegionItem)

        let scrollCaptureItem = NSMenuItem(
            title: L.tr("menu.scroll_capture"),
            action: #selector(startScrollCapture),
            keyEquivalent: ""
        )
        scrollCaptureItem.target = self
        menu.addItem(scrollCaptureItem)

        let quickPinItem = NSMenuItem(
            title: L.tr("menu.quick_pin"),
            action: #selector(quickPinCapture),
            keyEquivalent: ""
        )
        quickPinItem.target = self
        menu.addItem(quickPinItem)

        let pastePinItem = NSMenuItem(
            title: L.tr("menu.paste_pin"),
            action: #selector(pasteClipboardPin),
            keyEquivalent: ""
        )
        pastePinItem.target = self
        menu.addItem(pastePinItem)

        let historyParent = NSMenuItem(title: L.tr("menu.history"), action: nil, keyEquivalent: "")
        historyParent.submenu = HistoryStore.submenu(target: self, action: #selector(openHistoryItem(_:)))
        menu.addItem(historyParent)

        let pasteEditorItem = NSMenuItem(
            title: L.tr("menu.paste_editor"),
            action: #selector(pasteClipboardToEditor),
            keyEquivalent: ""
        )
        pasteEditorItem.target = self
        menu.addItem(pasteEditorItem)
        let pasteStitchItem = NSMenuItem(
            title: L.tr("menu.paste_stitch"),
            action: #selector(pasteClipboardToStitch),
            keyEquivalent: ""
        )
        pasteStitchItem.target = self
        menu.addItem(pasteStitchItem)

        appendPinManagementItems(to: menu)

        menu.addItem(.separator())

        if let editor = editorController, editor.hasOpenTabs {
            let showEditorItem = NSMenuItem(
                title: L.tr("menu.open_editor_window"),
                action: #selector(showExistingEditorWindow),
                keyEquivalent: ""
            )
            showEditorItem.target = self
            menu.addItem(showEditorItem)
        }

        let openStitchItem = NSMenuItem(
            title: L.tr("menu.open_stitcher"),
            action: #selector(openStitchPanel),
            keyEquivalent: ""
        )
        openStitchItem.target = self
        menu.addItem(openStitchItem)

        let openFileItem = NSMenuItem(
            title: L.tr("menu.open_editor"),
            action: #selector(openImageInEditor),
            keyEquivalent: ""
        )
        openFileItem.target = self
        menu.addItem(openFileItem)

        menu.addItem(.separator())

        let settingsItem = NSMenuItem(
            title: L.tr("menu.settings_shortcuts"),
            action: #selector(openSettingsWindow),
            keyEquivalent: ","
        )
        settingsItem.target = self
        menu.addItem(settingsItem)

        // Dynamic Language submenu populated from all compiled-in locales
        let langSubmenu = NSMenu()
        for loc in mgr.availableLocales {
            let label = loc.native_name == loc.english_name
                ? loc.native_name
                : "\(loc.native_name) (\(loc.english_name))"
            let langEntry = NSMenuItem(
                title: label,
                action: #selector(selectLanguageFromMenu(_:)),
                keyEquivalent: ""
            )
            langEntry.target = self
            langEntry.representedObject = loc.code
            langEntry.state = (loc.code == mgr.currentLanguage) ? .on : .off
            langSubmenu.addItem(langEntry)
        }
        let langParentItem = NSMenuItem(title: L.tr("menu.language"), action: nil, keyEquivalent: "")
        langParentItem.submenu = langSubmenu
        menu.addItem(langParentItem)

        let permItem = NSMenuItem(
            title: L.tr("menu.check_permission"),
            action: #selector(checkPermissionMenuAction),
            keyEquivalent: ""
        )
        permItem.target = self
        menu.addItem(permItem)

        let checkUpdatesItem = NSMenuItem(
            title: L.tr("menu.check_updates"),
            action: #selector(checkForUpdatesMenuAction),
            keyEquivalent: ""
        )
        checkUpdatesItem.target = self
        menu.addItem(checkUpdatesItem)

        let aboutItem = NSMenuItem(
            title: L.tr("menu.about"),
            action: #selector(showAbout),
            keyEquivalent: ""
        )
        aboutItem.target = self
        menu.addItem(aboutItem)

        menu.addItem(.separator())

        let quitItem = NSMenuItem(
            title: L.tr("menu.quit"),
            action: #selector(quitApp),
            keyEquivalent: "q"
        )
        quitItem.target = self
        menu.addItem(quitItem)

        item.menu = menu
    }

    /// Installs the Carbon hotkey event handler once for the application lifetime.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `installCarbonEventHandlerIfNeeded()`
    private func installCarbonEventHandlerIfNeeded() {
        guard eventHandlerRef == nil else { return }
        var eventSpec = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        _ = InstallEventHandler(
            GetApplicationEventTarget(),
            carbonHotKeyHandler,
            1,
            &eventSpec,
            selfPtr,
            &eventHandlerRef
        )
    }

    /// Unregisters all currently active Carbon global hotkeys.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `unregisterGlobalHotKeys()`
    private func unregisterGlobalHotKeys() {
        for ref in hotKeyRefs {
            UnregisterEventHotKey(ref)
        }
        hotKeyRefs.removeAll()
    }

    /// Registers global hotkeys from `AppStateManager.shared.snapshot`, replacing any prior registrations.
    ///
    /// - Parameters:
    ///   - showConflictAlert: Whether to display a modal warning if another process holds a shortcut.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `registerGlobalHotKeys(showConflictAlert: true)`
    private func registerGlobalHotKeys(showConflictAlert: Bool) {
        unregisterGlobalHotKeys()
        guard eventHandlerRef != nil else { return }

        let sig: OSType = 0x5246_5348 // 'RFSH'
        let resolved = AppStateManager.shared.snapshot.resolved
        let specs: [(GlobalHotKeyID, String)] = [
            (.captureArea, "capture_area"),
            (.captureToStitch, "capture_to_stitch"),
            (.repeatLastRegion, "repeat_last_region"),
            (.windowPick, "window_pick"),
            (.scrollCapture, "scroll_capture"),
            (.quickPin, "quick_pin"),
            (.pasteClipboardPin, "clipboard_pin"),
        ]

        var conflicts: [String] = []
        for (hkID, key) in specs {
            guard let binding = resolved[key] else { continue }
            var ref: EventHotKeyRef?
            let idStruct = EventHotKeyID(signature: sig, id: hkID.rawValue)
            let status = RegisterEventHotKey(
                binding.carbon_keycode,
                binding.carbon_modifiers,
                idStruct,
                GetApplicationEventTarget(),
                0,
                &ref
            )
            if status == noErr, let validRef = ref {
                hotKeyRefs.append(validRef)
            } else {
                conflicts.append(binding.display)
            }
        }

        if showConflictAlert && !conflicts.isEmpty {
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.icon = AppIcons.applicationIcon()
            alert.messageText = L.tr("hotkey.conflict_title")
            alert.informativeText = L.tr(
                "hotkey.conflict_body",
                ["shortcuts": conflicts.joined(separator: ", ")]
            )
            alert.runModal()
        }
    }

    /// Dispatches a received Carbon global hotkey identifier on the main actor.
    ///
    /// - Parameters:
    ///   - id: Raw `GlobalHotKeyID` value.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `carbonHotKeyHandler`.
    public func handleGlobalHotKey(id: UInt32) {
        switch GlobalHotKeyID(rawValue: id) {
        case .captureArea:
            startCapture(defaultAction: .edit)
        case .captureToStitch:
            startCapture(defaultAction: .addToStitch)
        case .repeatLastRegion:
            repeatLastRegionCapture()
        case .windowPick:
            startCapture(defaultAction: .edit, pickMode: .window)
        case .scrollCapture:
            startScrollCapture()
        case .quickPin:
            quickPinCapture()
        case .pasteClipboardPin:
            pasteClipboardPin()
        case nil:
            break
        }
    }

    /// Switches active UI language from the Menu Bar Language submenu.
    ///
    /// - Parameters:
    ///   - sender: Clicked `NSMenuItem` whose `representedObject` holds the locale code.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Language submenu items.
    @objc private func selectLanguageFromMenu(_ sender: NSMenuItem) {
        guard let code = sender.representedObject as? String else { return }
        try? AppStateManager.shared.setLanguage(code)
    }

    /// Opens the Settings & Shortcuts standalone window with Dock icon visibility.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Settings & Shortcuts menu item.
    @objc private func openSettingsWindow() {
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
    @objc private func startCaptureArea() {
        startCapture(defaultAction: .edit)
    }

    /// Begins a multi-display rectangular capture session that appends directly into the Stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by menu bar or global stitch shortcut.
    @objc private func startCaptureToStitch() {
        startCapture(defaultAction: .addToStitch)
    }

    /// Counts down using the saved freeze delay, then starts a rectangular capture into the editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the menu bar Delayed Capture item.
    @objc private func startDelayedCapture() {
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
    @objc private func startCaptureWindow() {
        startCapture(defaultAction: .edit, pickMode: .window)
    }

    /// Freezes the desktop and click-selects the control under the pointer.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the Capture Control menu item.
    @objc private func startCaptureControl() {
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
    @objc private func repeatLastRegionCapture() {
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
    @objc private func startScrollCapture() {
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
    @objc private func quickPinCapture() {
        let last = AppStateManager.shared.snapshot.settings.last_region
        startCapture(defaultAction: .pin, presetRegion: last)
    }

    /// Pins the current pasteboard image without any capture step.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by the paste-clipboard-pin global hotkey.
    @objc private func pasteClipboardPin() {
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
    @objc private func openHistoryItem(_ sender: NSMenuItem) {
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
    @objc private func pasteClipboardToEditor() {
        guard let image = clipboardImage() else { return }
        openEditor(with: image, title: nil)
    }

    /// Pastes a clipboard image into the stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Paste to Stitcher.
    @objc private func pasteClipboardToStitch() {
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
    private func startCapture(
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
    @objc private func toggleLaunchAtLogin(_ sender: NSMenuItem) {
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
    @objc private func showExistingEditorWindow() {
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
    @objc private func openStitchPanel() {
        let ctrl = ensureStitchController()
        presentStandaloneWindow(ctrl.window)
    }

    /// Opens one or more existing PNG/JPEG/WebP image files as tabs in the single shared annotation editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc private func openImageInEditor() {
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

    /// Shows the live `ScreenCaptureKit` authorization status or opens System Settings guidance.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc private func checkPermissionMenuAction() {
        MacScreenCapture.probeScreenCapturePermission { granted in
            if granted {
                let alert = NSAlert()
                alert.alertStyle = .informational
                alert.icon = AppIcons.applicationIcon()
                alert.messageText = L.tr("perm.granted_title")
                alert.informativeText = L.tr("perm.granted_body")
                alert.runModal()
            } else {
                MacScreenCapture.presentPermissionGuide()
            }
        }
    }

    /// Presents the manual Software Update window and triggers a one-shot release check.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Menu Bar, Application menu, and Dock menu.
    @objc private func checkForUpdatesMenuAction() {
        if updateController == nil {
            updateController = UpdateWindowController()
        }
        guard let ctrl = updateController else { return }
        ctrl.refreshLocalizedStrings()
        presentStandaloneWindow(ctrl.window)
        ctrl.beginManualCheck()
    }

    /// Presents the clean About standalone window (Software Name, Version, Slogan, Author, Repository).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to About menu item.
    @objc private func showAbout() {
        if aboutController == nil {
            aboutController = AboutWindowController()
        }
        aboutController?.refreshLocalizedStrings()
        presentStandaloneWindow(aboutController?.window)
    }

    /// Closes the active panel tab when the multi-tab Editor is key, or closes the active standalone window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `Window -> Close Window` (`⌘W`).
    @objc private func closeActiveTabOrKeyWindow() {
        if let editor = editorController,
           let editorWin = editor.window,
           NSApp.keyWindow === editorWin,
           editor.tabCount > 1
        {
            editor.closeActiveTab()
            return
        }
        NSApp.keyWindow?.performClose(nil)
    }

    /// Appends **Unlock Click-Through Pins** and **Close All Pins** items to `menu` when pins are active.
    ///
    /// - Parameters:
    ///   - menu: Target status bar or Dock `NSMenu`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `appendPinManagementItems(to: menu)`
    private func appendPinManagementItems(to menu: NSMenu) {
        let total = PinWindowController.shared.pinCount
        guard total > 0 else { return }
        menu.addItem(.separator())
        if PinWindowController.shared.clickThroughCount > 0 {
            let unlockItem = NSMenuItem(
                title: L.tr("menu.pin_unlock_all"),
                action: #selector(unlockClickThroughPinsAction),
                keyEquivalent: ""
            )
            unlockItem.target = self
            menu.addItem(unlockItem)
        }
        let closePinsItem = NSMenuItem(
            title: L.tr("menu.pin_close_all", ["count": "\(total)"]),
            action: #selector(closeAllPinsAction),
            keyEquivalent: ""
        )
        closePinsItem.target = self
        menu.addItem(closePinsItem)
    }

    /// Disables Click-Through on every open pin window so they can be dragged or closed again.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Menu Bar and Dock menu.
    @objc private func unlockClickThroughPinsAction() {
        PinWindowController.shared.unlockAllClickThroughPins()
    }

    /// Closes every currently open desktop pin window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Menu Bar and Dock menu.
    @objc private func closeAllPinsAction() {
        PinWindowController.shared.closeAllPins()
    }

    /// Terminates the macOS RiftShot application.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to Quit menu item.
    @objc private func quitApp() {
        NSApp.terminate(nil)
    }

    /// Shows a transient non-blocking toast with the saved path and a Finder reveal action.
    ///
    /// - Parameters:
    ///   - path: Absolute path of the file just written.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `showSaveToast(path: "/Users/me/Pictures/RiftShot/a.png")`
    private func showSaveToast(path: String) {
        saveToastWindow?.close()
        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 72),
            styleMask: [.nonactivatingPanel, .borderless],
            backing: .buffered,
            defer: false
        )
        panel.isFloatingPanel = true
        panel.level = .floating
        panel.backgroundColor = .clear
        panel.hasShadow = true

        let card = NSView(frame: panel.contentView?.bounds ?? .zero)
        card.wantsLayer = true
        card.layer?.backgroundColor = NSColor.windowBackgroundColor.cgColor
        card.layer?.cornerRadius = 12
        card.autoresizingMask = [.width, .height]

        let title = NSTextField(labelWithString: URL(fileURLWithPath: path).lastPathComponent)
        title.frame = NSRect(x: 16, y: 38, width: 288, height: 20)
        title.font = .systemFont(ofSize: 13, weight: .semibold)
        let subtitle = NSTextField(labelWithString: URL(fileURLWithPath: path).deletingLastPathComponent().path)
        subtitle.frame = NSRect(x: 16, y: 18, width: 220, height: 16)
        subtitle.font = .systemFont(ofSize: 11)
        subtitle.textColor = .secondaryLabelColor
        subtitle.lineBreakMode = .byTruncatingMiddle
        let reveal = NSButton(title: L.tr("editor.status.reveal"), target: self, action: #selector(revealSavedFile(_:)))
        reveal.frame = NSRect(x: 240, y: 14, width: 68, height: 24)
        reveal.bezelStyle = .inline
        reveal.identifier = NSUserInterfaceItemIdentifier(path)
        card.addSubview(title)
        card.addSubview(subtitle)
        card.addSubview(reveal)
        panel.contentView = card

        if let screen = NSScreen.main {
            let frame = screen.visibleFrame
            panel.setFrameOrigin(NSPoint(x: frame.maxX - 340, y: frame.maxY - 100))
        }
        panel.orderFrontRegardless()
        saveToastWindow = panel
        DispatchQueue.main.asyncAfter(deadline: .now() + 4.0) { [weak panel] in
            panel?.close()
        }
    }

    /// Reveals the file referenced by the clicked toast button in Finder.
    ///
    /// - Parameters:
    ///   - sender: Toast reveal button.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the toast button.
    @objc private func revealSavedFile(_ sender: NSButton) {
        guard let path = sender.identifier?.rawValue else { return }
        NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
        saveToastWindow?.close()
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
