import AppKit
import ApplicationServices
import Carbon
import Foundation

/// Provides quick localized actions when the user right-clicks RiftShot's single Dock icon.
///
/// - Parameters:
///   - sender: Shared `NSApplication` instance.
/// - Returns: Configured `NSMenu` with capture and window actions.
/// - Throws: Never.
/// - Example: Queried automatically by macOS Dock.
extension RiftShotAppDelegate: NSMenuDelegate {
    /// Refreshes the status bar History submenu on every open so newly recorded or cleared items appear immediately.
    ///
    /// - Parameters:
    ///   - menu: Menu about to open.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit when the user hovers over History.
    public func menuWillOpen(_ menu: NSMenu) {
        if menu === statusHistorySubmenu {
            HistoryStore.populate(menu: menu, target: self, action: #selector(openHistoryItem(_:)))
        }
    }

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

        let repeatRegionItem = NSMenuItem(
            title: L.tr("menu.repeat_region"),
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

        let historyParent = NSMenuItem(title: L.tr("menu.history"), action: nil, keyEquivalent: "")
        historyParent.submenu = HistoryStore.submenu(target: self, action: #selector(openHistoryItem(_:)))
        menu.addItem(historyParent)

        menu.addItem(.separator())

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

        let pastePinItem = NSMenuItem(
            title: L.tr("menu.paste_pin"),
            action: #selector(pasteClipboardPin),
            keyEquivalent: ""
        )
        pastePinItem.target = self
        menu.addItem(pastePinItem)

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

        let importStitchItem = NSMenuItem(
            title: L.tr("menu.import_to_stitcher"),
            action: #selector(importImagesToStitchQueue),
            keyEquivalent: ""
        )
        importStitchItem.target = self
        menu.addItem(importStitchItem)

        menu.addItem(.separator())

        let settingsItem = NSMenuItem(
            title: L.tr("menu.settings_shortcuts"),
            action: #selector(openSettingsWindow),
            keyEquivalent: ""
        )
        settingsItem.target = self
        menu.addItem(settingsItem)

        menu.addItem(launchAtLoginMenuItem())

        let aboutItem = NSMenuItem(
            title: L.tr("menu.about"),
            action: #selector(showAbout),
            keyEquivalent: ""
        )
        aboutItem.target = self
        menu.addItem(aboutItem)

        return menu
    }

    /// Installs or refreshes the native macOS application `mainMenu` (`RiftShot`, `Edit`, `Window`)
    /// so `.regular` Dock mode supports standard `⌘C`/`⌘V`/`⌘A`/`⌘W`/`⌘M` and native window switching.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `rebuildMainMenu()`
    func rebuildMainMenu() {
        let mainMenu = NSMenu()

        // Application menu
        let appMenuItem = NSMenuItem()
        let appMenu = NSMenu(title: L.tr("app.name"))
        let aboutItem = NSMenuItem(title: L.tr("menu.about"), action: #selector(showAbout), keyEquivalent: "")
        aboutItem.target = self
        appMenu.addItem(aboutItem)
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
    func setupStatusBarMenu() {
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
    func rebuildStatusBarMenu() {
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

        let repeatRegionItem = NSMenuItem(
            title: L.tr("menu.repeat_region"),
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

        let historyParent = NSMenuItem(title: L.tr("menu.history"), action: nil, keyEquivalent: "")
        let historySubmenu = HistoryStore.submenu(target: self, action: #selector(openHistoryItem(_:)))
        historySubmenu.delegate = self
        statusHistorySubmenu = historySubmenu
        historyParent.submenu = historySubmenu
        menu.addItem(historyParent)

        menu.addItem(.separator())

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

        let pastePinItem = NSMenuItem(
            title: L.tr("menu.paste_pin"),
            action: #selector(pasteClipboardPin),
            keyEquivalent: ""
        )
        pastePinItem.target = self
        menu.addItem(pastePinItem)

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

        let importStitchItem = NSMenuItem(
            title: L.tr("menu.import_to_stitcher"),
            action: #selector(importImagesToStitchQueue),
            keyEquivalent: ""
        )
        importStitchItem.target = self
        menu.addItem(importStitchItem)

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

        menu.addItem(launchAtLoginMenuItem())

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

    /// Builds the checkable Launch at Login item shared by the menu bar and Dock menu.
    ///
    /// - Parameters: None.
    /// - Returns: Menu item whose state matches `LaunchAtLogin.isEnabled`.
    /// - Throws: Never.
    /// - Example: `menu.addItem(launchAtLoginMenuItem())`
    private func launchAtLoginMenuItem() -> NSMenuItem {
        let item = NSMenuItem(
            title: L.tr("menu.launch_at_login"),
            action: #selector(toggleLaunchAtLoginMenu),
            keyEquivalent: ""
        )
        item.target = self
        item.state = LaunchAtLogin.isEnabled ? .on : .off
        return item
    }

    /// Flips launch at login, stores `launch_at_login`, and rebuilds the menu bar.
    ///
    /// On `LaunchAtLogin.set` failure the stored setting is left unchanged.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. Failures are shown with `NSAlert`.
    /// - Example: Wired to the Launch at Login menu item.
    @objc private func toggleLaunchAtLoginMenu() {
        let next = !LaunchAtLogin.isEnabled
        do {
            try LaunchAtLogin.set(next)
            var settings = AppStateManager.shared.snapshot.settings
            settings.launch_at_login = next
            try AppStateManager.shared.saveAndApply(settings: settings)
            rebuildStatusBarMenu()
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
            let about = AboutWindowController()
            about.onCheckForUpdates = { [weak self] in
                self?.checkForUpdatesMenuAction()
            }
            aboutController = about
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
    /// `NSApp.terminate` asks `applicationShouldTerminate` first, which runs the unsaved-tab
    /// preflight for menu Quit and `⌘Q`.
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
    func showSaveToast(path: String) {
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
        panel.appearance = NSAppearance(named: .aqua)
        panel.hasShadow = true

        let card = NSView(frame: panel.contentView?.bounds ?? .zero)
        card.wantsLayer = true
        card.layer?.backgroundColor = DesignColors.canvas.cgColor
        card.layer?.cornerRadius = DesignRadius.lg
        card.layer?.borderWidth = 1.0
        card.layer?.borderColor = DesignColors.hairline.cgColor
        card.autoresizingMask = [.width, .height]

        let title = NSTextField(labelWithString: URL(fileURLWithPath: path).lastPathComponent)
        title.frame = NSRect(x: 16, y: 38, width: 288, height: 20)
        title.font = .systemFont(ofSize: 13, weight: .semibold)
        title.textColor = DesignColors.ink
        let subtitle = NSTextField(labelWithString: URL(fileURLWithPath: path).deletingLastPathComponent().path)
        subtitle.frame = NSRect(x: 16, y: 18, width: 208, height: 16)
        subtitle.font = .systemFont(ofSize: 11)
        subtitle.textColor = DesignColors.inkMuted48
        subtitle.lineBreakMode = .byTruncatingMiddle
        let reveal = AppleActionButton(
            title: L.tr("editor.status.reveal"),
            style: .primary,
            size: .compact
        ) { [weak self] in
            NSWorkspace.shared.activateFileViewerSelecting([URL(fileURLWithPath: path)])
            self?.saveToastWindow?.close()
            self?.saveToastWindow = nil
        }
        reveal.translatesAutoresizingMaskIntoConstraints = true
        reveal.frame = NSRect(x: 230, y: 12, width: 78, height: 26)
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
