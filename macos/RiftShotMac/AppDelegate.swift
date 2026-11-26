import AppKit
import Carbon
import Foundation

/// Hotkey identifiers registered with macOS Carbon `RegisterEventHotKey`.
private enum GlobalHotKeyID: UInt32 {
    case captureArea = 1
    case captureToStitch = 2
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

/// Main macOS AppKit delegate managing the menu bar tray, icons, i18n language switching,
/// customizable global hotkeys, Screen Recording permissions, multi-display capture overlay,
/// FastStone-style editor windows, stitcher panel, Settings window, and About window.
@MainActor
public final class RiftShotAppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem?
    private var overlayController: MultiDisplayOverlayController?
    private var editorControllers: [EditorWindowController] = []
    private var stitchController: StitchWindowController?
    private var aboutController: AboutWindowController?
    private var settingsController: SettingsWindowController?
    private var hotKeyRefs: [EventHotKeyRef] = []
    private var eventHandlerRef: EventHandlerRef?

    /// Configures application icons, loads persisted settings (`"en"` default), builds the menu bar,
    /// and registers global hotkeys on launch without blocking startup.
    ///
    /// - Parameters:
    ///   - notification: AppKit finish-launching notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSApplication.shared.run()`.
    public func applicationDidFinishLaunching(_ notification: Notification) {
        _ = AppStateManager.shared
        NSApp.setActivationPolicy(.accessory)
        NSApp.applicationIconImage = AppIcons.applicationIcon()
        setupStatusBarMenu()
        installCarbonEventHandlerIfNeeded()
        registerGlobalHotKeys(showConflictAlert: true)

        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.rebuildStatusBarMenu()
                self?.registerGlobalHotKeys(showConflictAlert: false)
            }
        }
    }

    /// Cleans up registered Carbon global hotkeys before application termination.
    ///
    /// - Parameters:
    ///   - notification: AppKit termination notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func applicationWillTerminate(_ notification: Notification) {
        unregisterGlobalHotKeys()
        if let handler = eventHandlerRef {
            RemoveEventHandler(handler)
            eventHandlerRef = nil
        }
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
    /// - Example: Called on launch and whenever language or shortcuts change.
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

        menu.addItem(.separator())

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

    /// Opens the Settings & Shortcuts window.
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
        NSApp.activate(ignoringOtherApps: true)
        settingsController?.showWindow(nil)
        settingsController?.window?.makeKeyAndOrderFront(nil)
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

    /// Captures all displays via `ScreenCaptureKit` and presents the multi-monitor selection overlay.
    ///
    /// - Parameters:
    ///   - defaultAction: Action executed on `Enter` or double-click.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `startCapture(defaultAction: .edit)`
    private func startCapture(defaultAction: OverlayConfirmAction) {
        overlayController?.dismissAll()
        overlayController = nil

        MacScreenCapture.captureAllDisplays { [weak self] result in
            guard let self else { return }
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
                    onComplete: { [weak self] cropped, action in
                        self?.overlayController = nil
                        self?.handleCapturedImage(cropped, action: action)
                    },
                    onCancel: { [weak self] in
                        self?.overlayController = nil
                    }
                )
                self.overlayController = ctrl
                ctrl.show()
            }
        }
    }

    /// Routes a cropped screenshot to clipboard, annotation editor, stitcher queue, or save panel.
    ///
    /// - Parameters:
    ///   - image: Cropped RGBA8 image returned by `riftshot-core`.
    ///   - action: User-selected confirm action.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `handleCapturedImage(img, action: .edit)`
    private func handleCapturedImage(_ image: CoreImageData, action: OverlayConfirmAction) {
        switch action {
        case .copy:
            do {
                try MacScreenCapture.copyImageToPasteboard(image)
            } catch {
                NSAlert(error: error).runModal()
            }
        case .edit:
            openEditor(with: image)
        case .addToStitch:
            let stitcher = ensureStitchController()
            stitcher.appendImage(image)
            NSApp.activate(ignoringOtherApps: true)
            stitcher.showWindow(nil)
            stitcher.window?.makeKeyAndOrderFront(nil)
        case .save:
            do {
                _ = try MacScreenCapture.saveImageInteractive(image)
            } catch {
                NSAlert(error: error).runModal()
            }
        }
    }

    /// Opens a new FastStone-style annotation editor window for `image`.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to edit.
    /// - Returns: None.
    /// - Throws: Never; errors are displayed in an alert.
    /// - Example: `openEditor(with: cropped)`
    private func openEditor(with image: CoreImageData) {
        do {
            let editor = try EditorWindowController(image: image) { [weak self] annotated in
                guard let self else { return }
                let stitcher = self.ensureStitchController()
                stitcher.appendImage(annotated, label: L.tr("editor.annotated_label"))
                NSApp.activate(ignoringOtherApps: true)
                stitcher.showWindow(nil)
                stitcher.window?.makeKeyAndOrderFront(nil)
            }
            editorControllers.append(editor)
            NSApp.activate(ignoringOtherApps: true)
            editor.showWindow(nil)
            editor.window?.makeKeyAndOrderFront(nil)
        } catch {
            NSAlert(error: error).runModal()
        }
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
                self?.openEditor(with: stitched)
            }
        )
        stitchController = ctrl
        return ctrl
    }

    /// Opens the multi-image stitcher window from the menu bar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc private func openStitchPanel() {
        let ctrl = ensureStitchController()
        NSApp.activate(ignoringOtherApps: true)
        ctrl.showWindow(nil)
        ctrl.window?.makeKeyAndOrderFront(nil)
    }

    /// Opens an existing PNG/JPEG/WebP image file directly in the annotation editor.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc private func openImageInEditor() {
        do {
            let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: false)
            if let first = loaded.first {
                openEditor(with: first.1)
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

    /// Presents the clean About window (Software Name, Version, Slogan, Author, Repository).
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
        NSApp.activate(ignoringOtherApps: true)
        aboutController?.showWindow(nil)
        aboutController?.window?.makeKeyAndOrderFront(nil)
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
