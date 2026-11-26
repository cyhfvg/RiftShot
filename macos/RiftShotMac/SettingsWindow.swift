import AppKit
import Foundation

/// Ordered shortcut row metadata rendered inside `SettingsWindowController`.
private struct ShortcutRowSpec {
    let actionKey: String
    let labelKey: String
    let isGlobal: Bool
}

/// Native macOS Settings & Shortcuts window supporting live language (`i18n`) selection
/// and click-to-record global/editor/overlay shortcut customization.
@MainActor
public final class SettingsWindowController: NSWindowController {
    private let rows: [ShortcutRowSpec] = [
        ShortcutRowSpec(actionKey: "capture_area", labelKey: "settings.shortcut.capture_area", isGlobal: true),
        ShortcutRowSpec(actionKey: "capture_stitch_alias", labelKey: "settings.shortcut.capture_stitch", isGlobal: true),
        ShortcutRowSpec(actionKey: "editor_undo", labelKey: "settings.shortcut.editor_undo", isGlobal: false),
        ShortcutRowSpec(actionKey: "editor_redo", labelKey: "settings.shortcut.editor_redo", isGlobal: false),
        ShortcutRowSpec(actionKey: "editor_copy", labelKey: "settings.shortcut.editor_copy", isGlobal: false),
        ShortcutRowSpec(actionKey: "editor_save", labelKey: "settings.shortcut.editor_save", isGlobal: false),
        ShortcutRowSpec(actionKey: "editor_send_to_stitch", labelKey: "settings.shortcut.editor_stitch", isGlobal: false),
        ShortcutRowSpec(actionKey: "editor_delete", labelKey: "settings.shortcut.editor_delete", isGlobal: false),
        ShortcutRowSpec(actionKey: "overlay_copy_color", labelKey: "settings.shortcut.overlay_color", isGlobal: false),
    ]

    private var draftSnapshot: MacSettingsSnapshotDTO
    private var recordingActionKey: String?
    private var keyMonitor: Any?
    private let onShortcutsApplied: () -> Void

    private let generalHeaderLabel = NSTextField(labelWithString: "")
    private let languageTitleLabel = NSTextField(labelWithString: "")
    private let languagePopup = NSPopUpButton()

    private let globalHeaderLabel = NSTextField(labelWithString: "")
    private let editorHeaderLabel = NSTextField(labelWithString: "")
    private let hintLabel = NSTextField(wrappingLabelWithString: "")
    private let feedbackLabel = NSTextField(wrappingLabelWithString: "")

    private var rowTitleLabels: [String: NSTextField] = [:]
    private var rowPillButtons: [String: ShortcutPillButton] = [:]

    private let resetButton = NSButton()
    private let cancelButton = NSButton()
    private let saveButton = NSButton()

    /// Creates the Settings & Shortcuts window controller.
    ///
    /// - Parameters:
    ///   - onShortcutsApplied: Callback invoked after settings are saved so `AppDelegate` re-registers hotkeys.
    /// - Returns: Initialized `SettingsWindowController`.
    /// - Throws: Never.
    /// - Example: `let win = SettingsWindowController(onShortcutsApplied: { ... })`
    public init(onShortcutsApplied: @escaping () -> Void) {
        self.draftSnapshot = AppStateManager.shared.snapshot
        self.onShortcutsApplied = onShortcutsApplied

        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 540, height: 540),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        win.center()
        win.isReleasedWhenClosed = false
        super.init(window: win)
        setupUI(in: win)
        installKeyMonitor()
        reloadFromCurrentState()

        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshLabelsOnly()
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    deinit {
        if let mon = keyMonitor {
            NSEvent.removeMonitor(mon)
        }
    }

    /// Resets the draft to the currently saved `AppStateManager.shared.snapshot` before presenting the window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `settingsCtrl.reloadFromCurrentState()`
    public func reloadFromCurrentState() {
        recordingActionKey = nil
        draftSnapshot = AppStateManager.shared.snapshot
        feedbackLabel.stringValue = ""
        populateLanguagePopup()
        refreshLabelsOnly()
    }

    /// Resolves canonical `riftshot-core` action key for a `ShortcutRowSpec`.
    ///
    /// - Parameters:
    ///   - raw: Spec action key.
    /// - Returns: Canonical `ShortcutAction` snake-case key.
    /// - Throws: Never.
    /// - Example: `canonicalKey("capture_stitch_alias")` -> `"capture_to_stitch"`
    private func canonicalKey(_ raw: String) -> String {
        raw == "capture_stitch_alias" ? "capture_to_stitch" : raw
    }

    /// Builds the structured Settings & Shortcuts form layout.
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        let mainStack = NSStackView()
        mainStack.orientation = .vertical
        mainStack.alignment = .leading
        mainStack.spacing = 10
        mainStack.edgeInsets = NSEdgeInsets(top: 16, left: 20, bottom: 16, right: 20)
        mainStack.translatesAutoresizingMaskIntoConstraints = false

        generalHeaderLabel.font = NSFont.systemFont(ofSize: 13, weight: .bold)
        mainStack.addArrangedSubview(generalHeaderLabel)

        languageTitleLabel.font = NSFont.systemFont(ofSize: 13, weight: .regular)
        languagePopup.target = self
        languagePopup.action = #selector(languageSelectionChanged(_:))
        languagePopup.widthAnchor.constraint(equalToConstant: 220).isActive = true

        let langRow = NSStackView(views: [languageTitleLabel, NSView(), languagePopup])
        langRow.orientation = .horizontal
        langRow.alignment = .centerY
        langRow.translatesAutoresizingMaskIntoConstraints = false
        mainStack.addArrangedSubview(langRow)
        langRow.widthAnchor.constraint(equalToConstant: 500).isActive = true

        let sep1 = NSBox()
        sep1.boxType = .separator
        sep1.translatesAutoresizingMaskIntoConstraints = false
        sep1.widthAnchor.constraint(equalToConstant: 500).isActive = true
        mainStack.addArrangedSubview(sep1)

        hintLabel.font = NSFont.systemFont(ofSize: 12)
        hintLabel.textColor = .secondaryLabelColor
        hintLabel.preferredMaxLayoutWidth = 500
        mainStack.addArrangedSubview(hintLabel)

        globalHeaderLabel.font = NSFont.systemFont(ofSize: 13, weight: .bold)
        mainStack.addArrangedSubview(globalHeaderLabel)

        for spec in rows where spec.isGlobal {
            mainStack.addArrangedSubview(makeShortcutRow(spec: spec))
        }

        let sep2 = NSBox()
        sep2.boxType = .separator
        sep2.translatesAutoresizingMaskIntoConstraints = false
        sep2.widthAnchor.constraint(equalToConstant: 500).isActive = true
        mainStack.addArrangedSubview(sep2)

        editorHeaderLabel.font = NSFont.systemFont(ofSize: 13, weight: .bold)
        mainStack.addArrangedSubview(editorHeaderLabel)

        for spec in rows where !spec.isGlobal {
            mainStack.addArrangedSubview(makeShortcutRow(spec: spec))
        }

        feedbackLabel.font = NSFont.systemFont(ofSize: 12, weight: .medium)
        feedbackLabel.textColor = .systemRed
        feedbackLabel.preferredMaxLayoutWidth = 500
        mainStack.addArrangedSubview(feedbackLabel)

        resetButton.bezelStyle = .rounded
        resetButton.target = self
        resetButton.action = #selector(resetToDefaults)

        cancelButton.bezelStyle = .rounded
        cancelButton.keyEquivalent = "\u{1b}"
        cancelButton.target = self
        cancelButton.action = #selector(cancelChanges)

        saveButton.bezelStyle = .rounded
        saveButton.keyEquivalent = "\r"
        saveButton.target = self
        saveButton.action = #selector(saveChanges)

        let footer = NSStackView(views: [resetButton, NSView(), cancelButton, saveButton])
        footer.orientation = .horizontal
        footer.spacing = 8
        footer.translatesAutoresizingMaskIntoConstraints = false
        mainStack.addArrangedSubview(footer)
        footer.widthAnchor.constraint(equalToConstant: 500).isActive = true

        root.addSubview(mainStack)
        NSLayoutConstraint.activate([
            mainStack.topAnchor.constraint(equalTo: root.topAnchor),
            mainStack.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            mainStack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            mainStack.bottomAnchor.constraint(lessThanOrEqualTo: root.bottomAnchor),
        ])
        win.contentView = root
    }

    /// Creates one horizontal row pairing an action label with a clickable `ShortcutPillButton`.
    ///
    /// - Parameters:
    ///   - spec: Row descriptor.
    /// - Returns: Configured `NSStackView`.
    /// - Throws: Never.
    /// - Example: `let row = makeShortcutRow(spec: spec)`
    private func makeShortcutRow(spec: ShortcutRowSpec) -> NSStackView {
        let key = canonicalKey(spec.actionKey)
        let lbl = NSTextField(labelWithString: "")
        lbl.font = NSFont.systemFont(ofSize: 13)
        rowTitleLabels[key] = lbl

        let pill = ShortcutPillButton(actionKey: key, target: self, action: #selector(shortcutPillClicked(_:)))
        rowPillButtons[key] = pill

        let row = NSStackView(views: [lbl, NSView(), pill])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.translatesAutoresizingMaskIntoConstraints = false
        row.widthAnchor.constraint(equalToConstant: 500).isActive = true
        return row
    }

    /// Populates `languagePopup` dynamically from all compiled-in locales in `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateLanguagePopup()`
    private func populateLanguagePopup() {
        languagePopup.removeAllItems()
        let locales = AppStateManager.shared.availableLocales
        var selectedIdx = 0
        for (idx, loc) in locales.enumerated() {
            let title = loc.native_name == loc.english_name
                ? loc.native_name
                : "\(loc.native_name) (\(loc.english_name))"
            languagePopup.addItem(withTitle: title)
            languagePopup.lastItem?.representedObject = loc.code
            if loc.code == draftSnapshot.settings.language {
                selectedIdx = idx
            }
        }
        if languagePopup.numberOfItems > 0 {
            languagePopup.selectItem(at: selectedIdx)
        }
    }

    /// Refreshes all localized text labels and shortcut pill captions without discarding draft edits.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLabelsOnly()`
    private func refreshLabelsOnly() {
        window?.title = L.tr("settings.window_title")
        generalHeaderLabel.stringValue = L.tr("settings.section.general")
        languageTitleLabel.stringValue = L.tr("settings.language_label")
        hintLabel.stringValue = L.tr("settings.hint_click_record")
        globalHeaderLabel.stringValue = L.tr("settings.section.global_shortcuts")
        editorHeaderLabel.stringValue = L.tr("settings.section.editor_shortcuts")
        resetButton.title = L.tr("settings.btn.reset_defaults")
        cancelButton.title = L.tr("settings.btn.cancel")
        saveButton.title = L.tr("settings.btn.save")

        for spec in rows {
            let key = canonicalKey(spec.actionKey)
            rowTitleLabels[key]?.stringValue = L.tr(spec.labelKey)
            if let pill = rowPillButtons[key] {
                let isRec = recordingActionKey == key
                let text = isRec
                    ? L.tr("settings.recording_prompt")
                    : (draftSnapshot.resolved[key]?.display ?? "")
                pill.updateState(title: text, isRecording: isRec)
            }
        }
    }

    /// Installs a local key-down event monitor that captures keystrokes while a shortcut pill is recording.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func installKeyMonitor() {
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, self.window?.isKeyWindow == true, let actionKey = self.recordingActionKey else {
                return event
            }
            if event.keyCode == 53 { // Esc cancels active recording
                self.recordingActionKey = nil
                self.feedbackLabel.stringValue = ""
                self.refreshLabelsOnly()
                return nil
            }
            do {
                let updated = try AppStateManager.shared.recordShortcut(
                    draft: self.draftSnapshot.settings,
                    actionKey: actionKey,
                    keyCode: event.keyCode,
                    carbonModifiers: event.carbonModifierMask
                )
                self.draftSnapshot = updated
                self.recordingActionKey = nil
                self.feedbackLabel.textColor = .secondaryLabelColor
                self.feedbackLabel.stringValue = ""
                self.refreshLabelsOnly()
            } catch let err as CoreBridgeError {
                self.feedbackLabel.textColor = .systemRed
                self.feedbackLabel.stringValue = err.message
            } catch {
                self.feedbackLabel.textColor = .systemRed
                self.feedbackLabel.stringValue = error.localizedDescription
            }
            return nil
        }
    }

    /// Applies the newly chosen language immediately so the user sees live localized labels right away.
    ///
    /// - Parameters:
    ///   - sender: `NSPopUpButton` emitting selection change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `languagePopup`.
    @objc private func languageSelectionChanged(_ sender: NSPopUpButton) {
        guard let code = sender.selectedItem?.representedObject as? String else { return }
        draftSnapshot.settings.language = code
        try? AppStateManager.shared.setLanguage(code)
        refreshLabelsOnly()
    }

    /// Toggles active shortcut recording mode for the clicked `ShortcutPillButton`.
    ///
    /// - Parameters:
    ///   - sender: Clicked `ShortcutPillButton`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to each row's pill button.
    @objc private func shortcutPillClicked(_ sender: ShortcutPillButton) {
        if recordingActionKey == sender.actionKey {
            recordingActionKey = nil
        } else {
            recordingActionKey = sender.actionKey
        }
        feedbackLabel.stringValue = ""
        refreshLabelsOnly()
    }

    /// Restores default shortcuts and English (`"en"`) language in the draft form.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Reset Defaults button.
    @objc private func resetToDefaults() {
        recordingActionKey = nil
        if let defaults = try? AppStateManager.shared.defaultSnapshot() {
            draftSnapshot = defaults
            populateLanguagePopup()
            feedbackLabel.stringValue = ""
            refreshLabelsOnly()
        }
    }

    /// Cancels unsaved shortcut edits and closes the window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Cancel button.
    @objc private func cancelChanges() {
        recordingActionKey = nil
        window?.close()
    }

    /// Saves draft language & shortcuts to disk, re-registers global hotkeys, and closes the window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; validation errors are shown inline.
    /// - Example: Triggered by Save & Apply button.
    @objc private func saveChanges() {
        recordingActionKey = nil
        do {
            try AppStateManager.shared.saveAndApply(settings: draftSnapshot.settings)
            onShortcutsApplied()
            window?.close()
        } catch let err as CoreBridgeError {
            feedbackLabel.textColor = .systemRed
            feedbackLabel.stringValue = err.message
        } catch {
            feedbackLabel.textColor = .systemRed
            feedbackLabel.stringValue = error.localizedDescription
        }
    }
}

/// Styled rounded pill button displaying a shortcut badge or active recording prompt.
@MainActor
private final class ShortcutPillButton: NSButton {
    let actionKey: String

    /// Creates a shortcut recorder pill button for `actionKey`.
    ///
    /// - Parameters:
    ///   - actionKey: Canonical `ShortcutAction` key.
    ///   - target: Click target.
    ///   - action: Click selector.
    /// - Returns: Configured `ShortcutPillButton`.
    /// - Throws: Never.
    /// - Example: `ShortcutPillButton(actionKey: "capture_area", target: self, action: #selector(...))`
    init(actionKey: String, target: AnyObject?, action: Selector?) {
        self.actionKey = actionKey
        super.init(frame: .zero)
        self.target = target
        self.action = action
        self.isBordered = false
        self.wantsLayer = true
        self.layer?.cornerRadius = 7
        self.layer?.borderWidth = 1.0
        self.translatesAutoresizingMaskIntoConstraints = false
        self.widthAnchor.constraint(greaterThanOrEqualToConstant: 150).isActive = true
        self.heightAnchor.constraint(equalToConstant: 26).isActive = true
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Updates pill caption, border, and fill colors for normal vs active recording state.
    ///
    /// - Parameters:
    ///   - title: Shortcut badge or recording prompt text.
    ///   - isRecording: `true` while awaiting user key press.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pill.updateState(title: "⌥⌘A", isRecording: false)`
    func updateState(title: String, isRecording: Bool) {
        let fg: NSColor = isRecording ? .white : .labelColor
        let bg: NSColor = isRecording
            ? NSColor.controlAccentColor
            : NSColor.controlBackgroundColor
        let border: NSColor = isRecording
            ? NSColor.controlAccentColor
            : NSColor.separatorColor
        layer?.backgroundColor = bg.cgColor
        layer?.borderColor = border.cgColor
        attributedTitle = NSAttributedString(
            string: "  \(title)  ",
            attributes: [
                .font: NSFont.monospacedSystemFont(ofSize: 12, weight: .semibold),
                .foregroundColor: fg,
            ]
        )
    }
}
