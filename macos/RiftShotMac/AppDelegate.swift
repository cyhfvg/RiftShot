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

/// Main macOS AppKit delegate managing the menu bar tray, global hotkeys, Screen Recording permissions,
/// multi-display capture overlay, FastStone-style editor windows, and stitcher panel.
@MainActor
public final class RiftShotAppDelegate: NSObject, NSApplicationDelegate {
    private var statusItem: NSStatusItem?
    private var overlayController: MultiDisplayOverlayController?
    private var editorControllers: [EditorWindowController] = []
    private var stitchController: StitchWindowController?
    private var hotKeyRefs: [EventHotKeyRef] = []
    private var eventHandlerRef: EventHandlerRef?

    /// Configures the menu bar status item and registers global hotkeys on launch without blocking startup.
    ///
    /// Screen Recording permission is validated authoritatively via `ScreenCaptureKit` when capturing
    /// or when the user chooses "Check Screen Recording Permission..." from the menu bar.
    ///
    /// - Parameters:
    ///   - notification: AppKit finish-launching notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSApplication.shared.run()`.
    public func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        setupStatusBarMenu()
        registerGlobalHotKeys()
    }

    /// Cleans up registered Carbon global hotkeys before application termination.
    ///
    /// - Parameters:
    ///   - notification: AppKit termination notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public func applicationWillTerminate(_ notification: Notification) {
        for ref in hotKeyRefs {
            UnregisterEventHotKey(ref)
        }
        hotKeyRefs.removeAll()
        if let handler = eventHandlerRef {
            RemoveEventHandler(handler)
            eventHandlerRef = nil
        }
    }

    /// Builds the persistent macOS menu bar status item and dropdown actions.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `applicationDidFinishLaunching(_:)`.
    private func setupStatusBarMenu() {
        let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
        if let button = item.button {
            if let sym = NSImage(systemSymbolName: "camera.viewfinder", accessibilityDescription: "RiftShot") {
                sym.isTemplate = true
                button.image = sym
            } else {
                button.title = "RiftShot"
            }
            button.toolTip = "RiftShot — Screenshot, Annotate & Stitch"
        }

        let menu = NSMenu()
        let captureItem = NSMenuItem(
            title: "Capture Area (⌥⌘A)",
            action: #selector(startCaptureArea),
            keyEquivalent: ""
        )
        captureItem.target = self
        menu.addItem(captureItem)

        let stitchCaptureItem = NSMenuItem(
            title: "Capture & Add to Stitcher (⌥⌘S)",
            action: #selector(startCaptureToStitch),
            keyEquivalent: ""
        )
        stitchCaptureItem.target = self
        menu.addItem(stitchCaptureItem)

        menu.addItem(.separator())

        let openStitchItem = NSMenuItem(
            title: "Open Multi-Image Stitcher...",
            action: #selector(openStitchPanel),
            keyEquivalent: ""
        )
        openStitchItem.target = self
        menu.addItem(openStitchItem)

        let openFileItem = NSMenuItem(
            title: "Open Image in Editor...",
            action: #selector(openImageInEditor),
            keyEquivalent: ""
        )
        openFileItem.target = self
        menu.addItem(openFileItem)

        menu.addItem(.separator())

        let permItem = NSMenuItem(
            title: "Check Screen Recording Permission...",
            action: #selector(checkPermissionMenuAction),
            keyEquivalent: ""
        )
        permItem.target = self
        menu.addItem(permItem)

        let aboutItem = NSMenuItem(
            title: "About RiftShot (Core v\(CoreBridge.version()))",
            action: #selector(showAbout),
            keyEquivalent: ""
        )
        aboutItem.target = self
        menu.addItem(aboutItem)

        menu.addItem(.separator())

        let quitItem = NSMenuItem(
            title: "Quit RiftShot",
            action: #selector(quitApp),
            keyEquivalent: "q"
        )
        quitItem.target = self
        menu.addItem(quitItem)

        item.menu = menu
        statusItem = item
    }

    /// Registers global hotkeys (`Option+Command+A` and `Option+Command+S`) via Carbon, reporting any conflicts gracefully.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `applicationDidFinishLaunching(_:)`.
    private func registerGlobalHotKeys() {
        var eventSpec = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        let installStatus = InstallEventHandler(
            GetApplicationEventTarget(),
            carbonHotKeyHandler,
            1,
            &eventSpec,
            selfPtr,
            &eventHandlerRef
        )
        guard installStatus == noErr else { return }

        let sig: OSType = 0x5246_5348 // 'RFSH'
        let modifiers = UInt32(optionKey | cmdKey)
        let bindings: [(GlobalHotKeyID, UInt32, String)] = [
            (.captureArea, UInt32(kVK_ANSI_A), "⌥⌘A"),
            (.captureToStitch, UInt32(kVK_ANSI_S), "⌥⌘S"),
        ]

        var conflicts: [String] = []
        for (hkID, keyCode, label) in bindings {
            var ref: EventHotKeyRef?
            let idStruct = EventHotKeyID(signature: sig, id: hkID.rawValue)
            let status = RegisterEventHotKey(
                keyCode,
                modifiers,
                idStruct,
                GetApplicationEventTarget(),
                0,
                &ref
            )
            if status == noErr, let validRef = ref {
                hotKeyRefs.append(validRef)
            } else {
                conflicts.append(label)
            }
        }

        if !conflicts.isEmpty {
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.messageText = "Global Hotkey Conflict"
            alert.informativeText =
                "Could not register shortcut(s): \(conflicts.joined(separator: ", ")). "
                + "You can still trigger capture from the RiftShot menu bar icon."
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

    /// Begins a multi-display rectangular capture session with default action `.edit`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by menu bar or `⌥⌘A`.
    @objc private func startCaptureArea() {
        startCapture(defaultAction: .edit)
    }

    /// Begins a multi-display rectangular capture session that appends directly into the Stitcher queue.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by menu bar or `⌥⌘S`.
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
                stitcher.appendImage(annotated, label: "Annotated")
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
                alert.messageText = "Screen Recording Permission Granted"
                alert.informativeText = "RiftShot is authorized to capture your displays via ScreenCaptureKit."
                alert.runModal()
            } else {
                MacScreenCapture.presentPermissionGuide()
            }
        }
    }

    /// Displays an About dialog showing the linked `riftshot-core` version and architecture summary.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to menu bar item.
    @objc private func showAbout() {
        let alert = NSAlert()
        alert.alertStyle = .informational
        alert.messageText = "RiftShot"
        alert.informativeText =
            "Version \(CoreBridge.version())\n"
            + "Thin native macOS shell (AppKit / ScreenCaptureKit) + shared pure-Rust riftshot-core.\n"
            + "Shortcuts: ⌥⌘A Capture Area · ⌥⌘S Capture to Stitcher"
        alert.runModal()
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
