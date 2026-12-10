import AppKit
import Foundation

/// Ordered shortcut row metadata rendered inside `SettingsWindowController`.
private struct ShortcutRowSpec {
    let actionKey: String
    let labelKey: String
    let isGlobal: Bool
}

/// Native macOS Settings & Shortcuts window built with `DESIGN.md` Parchment (`#f5f5f7`) surfaces,
/// flat `store-utility-card` (`18px` radius, `1px #e0e0e0` hairline) sections, `configurator-option-chip`
/// shortcut recorders, and a `floating-sticky-bar` bottom action strip.
@MainActor
public final class SettingsWindowController: NSWindowController {
    private let rows: [ShortcutRowSpec] = [
        ShortcutRowSpec(actionKey: "capture_area", labelKey: "settings.shortcut.capture_area", isGlobal: true),
        ShortcutRowSpec(actionKey: "capture_stitch_alias", labelKey: "settings.shortcut.capture_stitch", isGlobal: true),
        ShortcutRowSpec(actionKey: "repeat_last_region", labelKey: "settings.shortcut.repeat_region", isGlobal: true),
        ShortcutRowSpec(actionKey: "window_pick", labelKey: "settings.shortcut.window_pick", isGlobal: true),
        ShortcutRowSpec(actionKey: "scroll_capture", labelKey: "settings.shortcut.scroll_capture", isGlobal: true),
        ShortcutRowSpec(actionKey: "quick_pin", labelKey: "settings.shortcut.quick_pin", isGlobal: true),
        ShortcutRowSpec(actionKey: "paste_clipboard_pin", labelKey: "settings.shortcut.clipboard_pin", isGlobal: true),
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

    private let headerTitleLabel = NSTextField(labelWithString: "")
    private let hintLabel = NSTextField(wrappingLabelWithString: "")

    private let generalHeaderLabel = NSTextField(labelWithString: "")
    private let languageTitleLabel = NSTextField(labelWithString: "")
    private let languageDropdown = AppleDropdownChip(size: .regular)
    private let copyQualityTitleLabel = NSTextField(labelWithString: "")
    private let copyCompressedButton = AppleActionButton(style: .optionChip(selected: true), size: .compact)
    private let copyOriginalButton = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let saveQualityTitleLabel = NSTextField(labelWithString: "")
    private let saveCompressedButton = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let saveOriginalButton = AppleActionButton(style: .optionChip(selected: true), size: .compact)
    private let delayTitleLabel = NSTextField(labelWithString: "")
    private let delayButtons: [AppleActionButton] = (0..<4).map { _ in
        AppleActionButton(style: .optionChip(selected: false), size: .compact)
    }
    private let delayPresets: [UInt32] = [0, 3, 5, 10]
    private let saveDirLabel = NSTextField(labelWithString: "")
    private let saveDirInput = ApplePillInputView(
        height: 28,
        textStyle: .finePrint,
        pillRadius: true
    )
    private let templateLabel = NSTextField(labelWithString: "")
    private let templateInput = ApplePillInputView(
        height: 28,
        textStyle: .finePrint,
        pillRadius: true
    )
    private let launchTitleLabel = NSTextField(labelWithString: "")
    private let launchOffButton = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let launchOnButton = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let historyTitleLabel = NSTextField(labelWithString: "")
    private let historyOffButton = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let historyOnButton = AppleActionButton(style: .optionChip(selected: false), size: .compact)
    private let historyLimitLabel = NSTextField(labelWithString: "")
    private let historyLimitHint = NSTextField(wrappingLabelWithString: "")
    private let historyLimitInput = ApplePillInputView(
        height: 28,
        textStyle: .finePrint,
        pillRadius: true
    )

    private let globalHeaderLabel = NSTextField(labelWithString: "")
    private let editorHeaderLabel = NSTextField(labelWithString: "")

    private let feedbackBanner = AppleUtilityCard(
        backgroundColor: DesignColors.surfaceTile1,
        borderColor: nil,
        cornerRadius: DesignRadius.md
    )
    private let feedbackLabel = NSTextField(wrappingLabelWithString: "")

    private var rowTitleLabels: [String: NSTextField] = [:]
    private var rowPillButtons: [String: AppleActionButton] = [:]

    private let resetButton = AppleActionButton(style: .pearlCapsule, size: .regular)
    private let cancelButton = AppleActionButton(style: .secondaryPill, size: .regular)
    private let saveButton = AppleActionButton(style: .primary, size: .regular)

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

        let screenMaxH = (NSScreen.main?.visibleFrame.height ?? 820) - 60
        let initialH = max(480, min(760, screenMaxH))
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: initialH),
            styleMask: [.titled, .closable, .resizable],
            backing: .buffered,
            defer: false
        )
        win.minSize = NSSize(width: 580, height: 480)
        DesignWindow.configure(win, backgroundColor: DesignColors.canvasParchment)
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

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(onSettingsApplied:)`.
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
        setFeedbackMessage(nil)
        populateLanguageDropdown()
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

    /// Builds the `DESIGN.md` Parchment configurator layout with flat `18px` white `store-utility-card` groups
    /// and a persistent `floating-sticky-bar` bottom action footer.
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        // 1. Top Sub-Nav Header Band (`sub-nav-frosted` / Pure White light header strip)
        let headerTile = AppleTileView(
            backgroundColor: DesignColors.canvas,
            bottomHairline: DesignColors.hairline
        )
        headerTitleLabel.translatesAutoresizingMaskIntoConstraints = false
        hintLabel.translatesAutoresizingMaskIntoConstraints = false
        hintLabel.maximumNumberOfLines = 2
        hintLabel.preferredMaxLayoutWidth = 552

        headerTile.addSubview(headerTitleLabel)
        headerTile.addSubview(hintLabel)

        // 2. Scrollable Parchment Body (`canvas-parchment` `#f5f5f7`)
        let bodyScroll = NSScrollView()
        bodyScroll.translatesAutoresizingMaskIntoConstraints = false
        bodyScroll.drawsBackground = true
        bodyScroll.backgroundColor = DesignColors.canvasParchment
        bodyScroll.borderType = .noBorder
        bodyScroll.hasVerticalScroller = true
        bodyScroll.autohidesScrollers = true

        let docView = FlippedContainerView()
        docView.translatesAutoresizingMaskIntoConstraints = false

        let contentStack = NSStackView()
        contentStack.orientation = .vertical
        contentStack.alignment = .leading
        contentStack.spacing = DesignSpacing.sm
        contentStack.edgeInsets = NSEdgeInsets(top: 16, left: 24, bottom: 16, right: 24)
        contentStack.translatesAutoresizingMaskIntoConstraints = false

        // General Section Card (Language + Copy Quality + Save Quality)
        generalHeaderLabel.translatesAutoresizingMaskIntoConstraints = false
        contentStack.addArrangedSubview(generalHeaderLabel)

        let generalCard = AppleUtilityCard()
        let genStack = NSStackView()
        genStack.orientation = .vertical
        genStack.alignment = .leading
        genStack.spacing = 0
        genStack.translatesAutoresizingMaskIntoConstraints = false

        let langRow = NSView()
        langRow.translatesAutoresizingMaskIntoConstraints = false
        languageTitleLabel.translatesAutoresizingMaskIntoConstraints = false
        languageDropdown.onSelect = { [weak self] _, opt in
            self?.languageSelected(code: opt.value)
        }
        langRow.addSubview(languageTitleLabel)
        langRow.addSubview(languageDropdown)
        NSLayoutConstraint.activate([
            langRow.widthAnchor.constraint(equalToConstant: 552),
            langRow.heightAnchor.constraint(equalToConstant: 46),
            languageTitleLabel.leadingAnchor.constraint(equalTo: langRow.leadingAnchor, constant: 18),
            languageTitleLabel.centerYAnchor.constraint(equalTo: langRow.centerYAnchor),
            languageDropdown.trailingAnchor.constraint(equalTo: langRow.trailingAnchor, constant: -14),
            languageDropdown.centerYAnchor.constraint(equalTo: langRow.centerYAnchor),
            languageDropdown.widthAnchor.constraint(equalToConstant: 236),
        ])

        copyCompressedButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.copy_quality = .compressed
            self?.refreshLabelsOnly()
        }
        copyOriginalButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.copy_quality = .original
            self?.refreshLabelsOnly()
        }
        let copyRow = buildQualityToggleRow(
            label: copyQualityTitleLabel,
            leftButton: copyCompressedButton,
            rightButton: copyOriginalButton
        )

        saveCompressedButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.save_quality = .compressed
            self?.refreshLabelsOnly()
        }
        saveOriginalButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.save_quality = .original
            self?.refreshLabelsOnly()
        }
        let saveRow = buildQualityToggleRow(
            label: saveQualityTitleLabel,
            leftButton: saveCompressedButton,
            rightButton: saveOriginalButton
        )
        for (idx, button) in delayButtons.enumerated() {
            let secs = delayPresets[idx]
            button.onPress = { [weak self] in
                self?.draftSnapshot.settings.capture_delay_secs = secs
                self?.refreshLabelsOnly()
            }
        }
        let delayRow = buildDelayRow()

        genStack.addArrangedSubview(langRow)
        genStack.addArrangedSubview(makeCardDivider())
        genStack.addArrangedSubview(copyRow)
        genStack.addArrangedSubview(makeCardDivider())
        genStack.addArrangedSubview(saveRow)
        genStack.addArrangedSubview(makeCardDivider())
        genStack.addArrangedSubview(delayRow)
        genStack.addArrangedSubview(makeCardDivider())
        let browseButton = AppleActionButton(
            title: L.tr("settings.browse"),
            style: .pearlCapsule,
            size: .compact
        ) { [weak self] in
            self?.chooseSaveDirectory()
        }
        saveDirInput.onChange = { [weak self] text in
            self?.draftSnapshot.settings.save_directory = text
        }
        templateInput.onChange = { [weak self] text in
            self?.draftSnapshot.settings.filename_template = text
        }
        genStack.addArrangedSubview(buildTextRow(label: saveDirLabel, input: saveDirInput, trailingButton: browseButton))
        genStack.addArrangedSubview(makeCardDivider())
        genStack.addArrangedSubview(buildTextRow(label: templateLabel, input: templateInput))
        genStack.addArrangedSubview(makeCardDivider())
        launchOffButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.launch_at_login = false
            self?.refreshLabelsOnly()
        }
        launchOnButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.launch_at_login = true
            self?.refreshLabelsOnly()
        }
        genStack.addArrangedSubview(buildQualityToggleRow(
            label: launchTitleLabel,
            leftButton: launchOffButton,
            rightButton: launchOnButton
        ))
        genStack.addArrangedSubview(makeCardDivider())
        historyOffButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.history_enabled = false
            self?.refreshLabelsOnly()
        }
        historyOnButton.onPress = { [weak self] in
            self?.draftSnapshot.settings.history_enabled = true
            self?.refreshLabelsOnly()
        }
        genStack.addArrangedSubview(buildQualityToggleRow(
            label: historyTitleLabel,
            leftButton: historyOffButton,
            rightButton: historyOnButton
        ))
        genStack.addArrangedSubview(makeCardDivider())
        genStack.addArrangedSubview(buildTextRow(label: historyLimitLabel, input: historyLimitInput))
        historyLimitHint.translatesAutoresizingMaskIntoConstraints = false
        genStack.addArrangedSubview(historyLimitHint)

        generalCard.addSubview(genStack)
        NSLayoutConstraint.activate([
            generalCard.widthAnchor.constraint(equalToConstant: 552),
            genStack.topAnchor.constraint(equalTo: generalCard.topAnchor, constant: 4),
            genStack.bottomAnchor.constraint(equalTo: generalCard.bottomAnchor, constant: -4),
            genStack.leadingAnchor.constraint(equalTo: generalCard.leadingAnchor),
            genStack.trailingAnchor.constraint(equalTo: generalCard.trailingAnchor),
        ])
        contentStack.addArrangedSubview(generalCard)

        // Global Shortcuts Card
        globalHeaderLabel.translatesAutoresizingMaskIntoConstraints = false
        contentStack.addArrangedSubview(globalHeaderLabel)
        let globalCard = buildShortcutCard(specs: rows.filter { $0.isGlobal })
        contentStack.addArrangedSubview(globalCard)

        // Editor & Overlay Shortcuts Card
        editorHeaderLabel.translatesAutoresizingMaskIntoConstraints = false
        contentStack.addArrangedSubview(editorHeaderLabel)
        let editorCard = buildShortcutCard(specs: rows.filter { !$0.isGlobal })
        contentStack.addArrangedSubview(editorCard)

        // High-contrast dark tile validation feedback banner (hidden when no error)
        feedbackLabel.translatesAutoresizingMaskIntoConstraints = false
        feedbackLabel.maximumNumberOfLines = 3
        feedbackLabel.preferredMaxLayoutWidth = 520
        feedbackBanner.addSubview(feedbackLabel)
        NSLayoutConstraint.activate([
            feedbackBanner.widthAnchor.constraint(equalToConstant: 552),
            feedbackLabel.topAnchor.constraint(equalTo: feedbackBanner.topAnchor, constant: 10),
            feedbackLabel.bottomAnchor.constraint(equalTo: feedbackBanner.bottomAnchor, constant: -10),
            feedbackLabel.leadingAnchor.constraint(equalTo: feedbackBanner.leadingAnchor, constant: 16),
            feedbackLabel.trailingAnchor.constraint(equalTo: feedbackBanner.trailingAnchor, constant: -16),
        ])
        feedbackBanner.isHidden = true
        contentStack.addArrangedSubview(feedbackBanner)

        docView.addSubview(contentStack)
        bodyScroll.documentView = docView

        // 3. Persistent Bottom Action Bar (`floating-sticky-bar`)
        let footerBar = AppleTileView(
            backgroundColor: DesignColors.canvasParchment,
            topHairline: DesignColors.hairline
        )

        resetButton.onPress = { [weak self] in self?.resetToDefaults() }
        cancelButton.keyEquivalent = "\u{1b}"
        cancelButton.onPress = { [weak self] in self?.cancelChanges() }
        saveButton.keyEquivalent = "\r"
        saveButton.onPress = { [weak self] in self?.saveChanges() }

        let footerSpacer = NSView()
        footerSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        let footerRow = NSStackView(views: [resetButton, footerSpacer, cancelButton, saveButton])
        footerRow.orientation = .horizontal
        footerRow.alignment = .centerY
        footerRow.spacing = DesignSpacing.xs
        footerRow.translatesAutoresizingMaskIntoConstraints = false
        footerBar.addSubview(footerRow)

        root.addSubview(headerTile)
        root.addSubview(bodyScroll)
        root.addSubview(footerBar)

        NSLayoutConstraint.activate([
            headerTile.topAnchor.constraint(equalTo: root.topAnchor),
            headerTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            headerTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            headerTitleLabel.topAnchor.constraint(equalTo: headerTile.topAnchor, constant: 14),
            headerTitleLabel.leadingAnchor.constraint(equalTo: headerTile.leadingAnchor, constant: 24),
            headerTitleLabel.trailingAnchor.constraint(equalTo: headerTile.trailingAnchor, constant: -24),

            hintLabel.topAnchor.constraint(equalTo: headerTitleLabel.bottomAnchor, constant: 4),
            hintLabel.leadingAnchor.constraint(equalTo: headerTile.leadingAnchor, constant: 24),
            hintLabel.trailingAnchor.constraint(equalTo: headerTile.trailingAnchor, constant: -24),
            hintLabel.bottomAnchor.constraint(equalTo: headerTile.bottomAnchor, constant: -12),

            bodyScroll.topAnchor.constraint(equalTo: headerTile.bottomAnchor),
            bodyScroll.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bodyScroll.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bodyScroll.bottomAnchor.constraint(equalTo: footerBar.topAnchor),

            docView.widthAnchor.constraint(equalTo: bodyScroll.widthAnchor),
            contentStack.topAnchor.constraint(equalTo: docView.topAnchor),
            contentStack.leadingAnchor.constraint(equalTo: docView.leadingAnchor),
            contentStack.trailingAnchor.constraint(equalTo: docView.trailingAnchor),
            contentStack.bottomAnchor.constraint(equalTo: docView.bottomAnchor),

            footerBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            footerBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            footerBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            footerBar.heightAnchor.constraint(equalToConstant: 60),

            footerRow.leadingAnchor.constraint(equalTo: footerBar.leadingAnchor, constant: 24),
            footerRow.trailingAnchor.constraint(equalTo: footerBar.trailingAnchor, constant: -24),
            footerRow.centerYAnchor.constraint(equalTo: footerBar.centerYAnchor),
        ])

        win.contentView = root
    }

    /// Builds a 2-option `configurator-option-chip` row aligned flush right inside `generalCard`.
    ///
    /// - Parameters:
    ///   - label: Left row title label.
    ///   - leftButton: Left (Compressed) option chip button.
    ///   - rightButton: Right (Original) option chip button.
    /// - Returns: Configured row `NSView`.
    /// - Throws: Never.
    /// - Example: `let row = buildQualityToggleRow(label: lbl, leftButton: a, rightButton: b)`
    private func buildQualityToggleRow(
        label: NSTextField,
        leftButton: AppleActionButton,
        rightButton: AppleActionButton
    ) -> NSView {
        let row = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        label.translatesAutoresizingMaskIntoConstraints = false

        let chipPair = NSStackView(views: [leftButton, rightButton])
        chipPair.orientation = .horizontal
        chipPair.distribution = .fillEqually
        chipPair.spacing = 6
        chipPair.translatesAutoresizingMaskIntoConstraints = false

        row.addSubview(label)
        row.addSubview(chipPair)
        NSLayoutConstraint.activate([
            row.widthAnchor.constraint(equalToConstant: 552),
            row.heightAnchor.constraint(equalToConstant: 42),
            label.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 18),
            label.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: chipPair.leadingAnchor, constant: -12),
            chipPair.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
            chipPair.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            chipPair.widthAnchor.constraint(equalToConstant: 236),
        ])
        return row
    }

    /// Builds a label plus a `DESIGN.md` full-pill text input inside the general card.
    ///
    /// - Parameters:
    ///   - label: Left caption.
    ///   - input: Editable full-pill input view (`#ffffff`, `1px #e0e0e0`, `2px #0071e3` focus ring).
    /// - Returns: The row view.
    /// - Throws: Never.
    /// - Example: `buildTextRow(label: saveDirLabel, input: saveDirInput)`
    private func buildTextRow(label: NSTextField, input: ApplePillInputView, trailingButton: NSView? = nil) -> NSView {
        let row = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        label.translatesAutoresizingMaskIntoConstraints = false
        input.textField.font = DesignTextStyle.finePrint.font(monospaced: true)
        row.addSubview(label)
        row.addSubview(input)
        var constraints = [
            row.widthAnchor.constraint(equalToConstant: 552),
            row.heightAnchor.constraint(equalToConstant: 42),
            label.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 18),
            label.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            label.trailingAnchor.constraint(lessThanOrEqualTo: input.leadingAnchor, constant: -12),
            input.centerYAnchor.constraint(equalTo: row.centerYAnchor),
        ]
        if let trailingButton {
            trailingButton.translatesAutoresizingMaskIntoConstraints = false
            row.addSubview(trailingButton)
            constraints.append(contentsOf: [
                trailingButton.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
                trailingButton.centerYAnchor.constraint(equalTo: row.centerYAnchor),
                input.trailingAnchor.constraint(equalTo: trailingButton.leadingAnchor, constant: -8),
                input.widthAnchor.constraint(equalToConstant: 220),
            ])
        } else {
            constraints.append(contentsOf: [
                input.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
                input.widthAnchor.constraint(equalToConstant: 280),
            ])
        }
        NSLayoutConstraint.activate(constraints)
        return row
    }

    /// Opens a folder picker for the quick-save directory.
    ///
    /// - Parameters:
    ///   - sender: Browse button.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the Browse button.
    private func chooseSaveDirectory() {
        let panel = NSOpenPanel()
        panel.canChooseDirectories = true
        panel.canChooseFiles = false
        panel.allowsMultipleSelection = false
        let trimmed = saveDirInput.textField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        if trimmed.isEmpty {
            panel.directoryURL = FileManager.default.urls(for: .picturesDirectory, in: .userDomainMask).first
        } else {
            panel.directoryURL = URL(fileURLWithPath: trimmed)
        }
        guard panel.runModal() == .OK, let url = panel.url else { return }
        saveDirInput.textField.stringValue = url.path
        draftSnapshot.settings.save_directory = url.path
    }
    /// Builds the capture delay option row containing the localized title label and delay chip stack.
    ///
    /// - Parameters: None.
    /// - Returns: Configured `NSView` row for the settings card.
    /// - Throws: Never.
    /// - Example: `stack.addArrangedSubview(buildDelayRow())`
    private func buildDelayRow() -> NSView {
        let row = NSView()
        row.translatesAutoresizingMaskIntoConstraints = false
        delayTitleLabel.translatesAutoresizingMaskIntoConstraints = false
        let chips = NSStackView(views: delayButtons)
        chips.orientation = .horizontal
        chips.distribution = .fillEqually
        chips.spacing = 4
        chips.translatesAutoresizingMaskIntoConstraints = false
        row.addSubview(delayTitleLabel)
        row.addSubview(chips)
        NSLayoutConstraint.activate([
            row.widthAnchor.constraint(equalToConstant: 552),
            row.heightAnchor.constraint(equalToConstant: 42),
            delayTitleLabel.leadingAnchor.constraint(equalTo: row.leadingAnchor, constant: 18),
            delayTitleLabel.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            delayTitleLabel.trailingAnchor.constraint(lessThanOrEqualTo: chips.leadingAnchor, constant: -12),
            chips.trailingAnchor.constraint(equalTo: row.trailingAnchor, constant: -14),
            chips.centerYAnchor.constraint(equalTo: row.centerYAnchor),
            chips.widthAnchor.constraint(equalToConstant: 236),
        ])
        return row
    }

    /// Creates a `1px` `#f0f0f0` soft horizontal divider inset cleanly inside a `store-utility-card`.
    ///
    /// - Parameters: None.
    /// - Returns: Divider wrapper `NSView`.
    /// - Throws: Never.
    /// - Example: `stack.addArrangedSubview(makeCardDivider())`
    private func makeCardDivider() -> NSView {
        let divWrap = NSView()
        divWrap.translatesAutoresizingMaskIntoConstraints = false
        let div = AppleHairlineView(color: DesignColors.dividerSoft)
        divWrap.addSubview(div)
        NSLayoutConstraint.activate([
            divWrap.widthAnchor.constraint(equalToConstant: 552),
            divWrap.heightAnchor.constraint(equalToConstant: 1),
            div.leadingAnchor.constraint(equalTo: divWrap.leadingAnchor, constant: 18),
            div.trailingAnchor.constraint(equalTo: divWrap.trailingAnchor, constant: -18),
            div.topAnchor.constraint(equalTo: divWrap.topAnchor),
            div.bottomAnchor.constraint(equalTo: divWrap.bottomAnchor),
        ])
        return divWrap
    }

    /// Constructs a flat `store-utility-card` (`18px` radius, `1px #e0e0e0` hairline) hosting grouped shortcut rows
    /// separated by `1px #f0f0f0` (`divider-soft`) hairlines.
    ///
    /// - Parameters:
    ///   - specs: Ordered shortcut row descriptors for this section.
    /// - Returns: Configured `AppleUtilityCard`.
    /// - Throws: Never.
    /// - Example: `let card = buildShortcutCard(specs: globalSpecs)`
    private func buildShortcutCard(specs: [ShortcutRowSpec]) -> AppleUtilityCard {
        let card = AppleUtilityCard()
        let rowsStack = NSStackView()
        rowsStack.orientation = .vertical
        rowsStack.alignment = .leading
        rowsStack.spacing = 0
        rowsStack.translatesAutoresizingMaskIntoConstraints = false

        for (idx, spec) in specs.enumerated() {
            let key = canonicalKey(spec.actionKey)
            let rowContainer = NSView()
            rowContainer.translatesAutoresizingMaskIntoConstraints = false

            let lbl = NSTextField(labelWithString: "")
            lbl.translatesAutoresizingMaskIntoConstraints = false
            rowTitleLabels[key] = lbl

            let pill = AppleActionButton(
                title: "",
                style: .optionChip(selected: false),
                size: .compact
            ) { [weak self] in
                self?.shortcutPillClicked(actionKey: key)
            }
            pill.usesMonospacedFont = true
            pill.minimumWidth = 178
            rowPillButtons[key] = pill

            rowContainer.addSubview(lbl)
            rowContainer.addSubview(pill)

            NSLayoutConstraint.activate([
                rowContainer.widthAnchor.constraint(equalToConstant: 552),
                rowContainer.heightAnchor.constraint(equalToConstant: 42),

                lbl.leadingAnchor.constraint(equalTo: rowContainer.leadingAnchor, constant: 18),
                lbl.centerYAnchor.constraint(equalTo: rowContainer.centerYAnchor),
                lbl.trailingAnchor.constraint(lessThanOrEqualTo: pill.leadingAnchor, constant: -12),

                pill.trailingAnchor.constraint(equalTo: rowContainer.trailingAnchor, constant: -14),
                pill.centerYAnchor.constraint(equalTo: rowContainer.centerYAnchor),
            ])

            rowsStack.addArrangedSubview(rowContainer)

            if idx + 1 < specs.count {
                let divWrap = NSView()
                divWrap.translatesAutoresizingMaskIntoConstraints = false
                let div = AppleHairlineView(color: DesignColors.dividerSoft)
                divWrap.addSubview(div)
                NSLayoutConstraint.activate([
                    divWrap.widthAnchor.constraint(equalToConstant: 552),
                    divWrap.heightAnchor.constraint(equalToConstant: 1),
                    div.leadingAnchor.constraint(equalTo: divWrap.leadingAnchor, constant: 18),
                    div.trailingAnchor.constraint(equalTo: divWrap.trailingAnchor, constant: -18),
                    div.topAnchor.constraint(equalTo: divWrap.topAnchor),
                    div.bottomAnchor.constraint(equalTo: divWrap.bottomAnchor),
                ])
                rowsStack.addArrangedSubview(divWrap)
            }
        }

        card.addSubview(rowsStack)
        NSLayoutConstraint.activate([
            card.widthAnchor.constraint(equalToConstant: 552),
            rowsStack.topAnchor.constraint(equalTo: card.topAnchor, constant: 4),
            rowsStack.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -4),
            rowsStack.leadingAnchor.constraint(equalTo: card.leadingAnchor),
            rowsStack.trailingAnchor.constraint(equalTo: card.trailingAnchor),
        ])
        return card
    }

    /// Populates `languageDropdown` dynamically from all compiled-in locales in `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateLanguageDropdown()`
    private func populateLanguageDropdown() {
        let locales = AppStateManager.shared.availableLocales
        var opts: [AppleDropdownOption] = []
        var selectedIdx = 0
        for (idx, loc) in locales.enumerated() {
            let title = loc.native_name == loc.english_name
                ? loc.native_name
                : "\(loc.native_name) (\(loc.english_name))"
            opts.append(AppleDropdownOption(title: title, value: loc.code))
            if loc.code == draftSnapshot.settings.language {
                selectedIdx = idx
            }
        }
        languageDropdown.setOptions(opts, selectedIndex: selectedIdx)
    }

    /// Updates the high-contrast validation feedback banner visibility and attributed text.
    ///
    /// - Parameters:
    ///   - message: Error or conflict message, or `nil` to hide the banner.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `setFeedbackMessage(nil)`
    private func setFeedbackMessage(_ message: String?) {
        if let msg = message, !msg.isEmpty {
            feedbackLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
                msg,
                color: DesignColors.onDark,
                lineBreakMode: .byWordWrapping
            )
            feedbackBanner.isHidden = false
        } else {
            feedbackLabel.stringValue = ""
            feedbackBanner.isHidden = true
        }
    }

    /// Refreshes all localized text labels and shortcut pill states without discarding draft edits.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLabelsOnly()`
    private func refreshLabelsOnly() {
        let winTitle = L.tr("settings.window_title")
        window?.title = winTitle
        headerTitleLabel.attributedStringValue = DesignTextStyle.tagline.attributed(
            winTitle,
            color: DesignColors.ink
        )
        hintLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.hint_click_record"),
            color: DesignColors.inkMuted48,
            lineBreakMode: .byWordWrapping
        )
        generalHeaderLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            L.tr("settings.section.general"),
            color: DesignColors.inkMuted80
        )
        languageTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.language_label"),
            color: DesignColors.ink
        )
        copyQualityTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.copy_quality_label"),
            color: DesignColors.ink
        )
        copyCompressedButton.title = L.tr("settings.quality.copy_compressed")
        copyCompressedButton.buttonStyle = .optionChip(selected: draftSnapshot.settings.copy_quality == .compressed)
        copyOriginalButton.title = L.tr("settings.quality.copy_original")
        copyOriginalButton.buttonStyle = .optionChip(selected: draftSnapshot.settings.copy_quality == .original)

        saveQualityTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.save_quality_label"),
            color: DesignColors.ink
        )
        saveCompressedButton.title = L.tr("settings.quality.save_compressed")
        saveCompressedButton.buttonStyle = .optionChip(selected: draftSnapshot.settings.save_quality == .compressed)
        saveOriginalButton.title = L.tr("settings.quality.save_original")
        saveOriginalButton.buttonStyle = .optionChip(selected: draftSnapshot.settings.save_quality == .original)
        delayTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.capture_delay"),
            color: DesignColors.ink
        )
        for (idx, button) in delayButtons.enumerated() {
            let secs = delayPresets[idx]
            button.title = "\(secs)"
            button.buttonStyle = .optionChip(selected: draftSnapshot.settings.capture_delay_secs == secs)
        }
        saveDirLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.save_directory"),
            color: DesignColors.ink
        )
        templateLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.filename_template"),
            color: DesignColors.ink
        )
        if saveDirInput.textField.currentEditor() == nil {
            saveDirInput.textField.stringValue = draftSnapshot.settings.save_directory
        }
        if templateInput.textField.currentEditor() == nil {
            templateInput.textField.stringValue = draftSnapshot.settings.filename_template
        }
        launchTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.launch_at_login"),
            color: DesignColors.ink
        )
        launchOffButton.title = L.tr("common.off")
        launchOffButton.buttonStyle = .optionChip(selected: !draftSnapshot.settings.launch_at_login)
        launchOnButton.title = L.tr("common.on")
        launchOnButton.buttonStyle = .optionChip(selected: draftSnapshot.settings.launch_at_login)

        historyTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("menu.history_enabled"),
            color: DesignColors.ink
        )
        historyOffButton.title = L.tr("common.off")
        historyOffButton.buttonStyle = .optionChip(selected: !draftSnapshot.settings.history_enabled)
        historyOnButton.title = L.tr("common.on")
        historyOnButton.buttonStyle = .optionChip(selected: draftSnapshot.settings.history_enabled)
        historyLimitLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("settings.history_limit"),
            color: DesignColors.ink
        )
        historyLimitHint.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("settings.history_limit_hint"),
            color: DesignColors.inkMuted48
        )
        if historyLimitInput.textField.currentEditor() == nil {
            historyLimitInput.textField.stringValue = "\(draftSnapshot.settings.history_limit)"
        }
        globalHeaderLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            L.tr("settings.section.global_shortcuts"),
            color: DesignColors.inkMuted80
        )
        editorHeaderLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            L.tr("settings.section.editor_shortcuts"),
            color: DesignColors.inkMuted80
        )

        resetButton.title = L.tr("settings.btn.reset_defaults")
        cancelButton.title = L.tr("settings.btn.cancel")
        saveButton.title = L.tr("settings.btn.save")

        for spec in rows {
            let key = canonicalKey(spec.actionKey)
            rowTitleLabels[key]?.attributedStringValue = DesignTextStyle.caption.attributed(
                L.tr(spec.labelKey),
                color: DesignColors.ink
            )
            if let pill = rowPillButtons[key] {
                let isRec = recordingActionKey == key
                pill.usesMonospacedFont = !isRec
                pill.buttonStyle = isRec ? .primary : .optionChip(selected: false)
                pill.title = isRec
                    ? L.tr("settings.recording_prompt")
                    : (draftSnapshot.resolved[key]?.display ?? "")
            }
        }
    }

    /// Installs a local key-down event monitor that captures keystrokes while a shortcut chip is recording.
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
            if event.keyCode == 53 {
                self.recordingActionKey = nil
                self.setFeedbackMessage(nil)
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
                self.setFeedbackMessage(nil)
                self.refreshLabelsOnly()
            } catch let err as CoreBridgeError {
                self.setFeedbackMessage(err.message)
            } catch {
                self.setFeedbackMessage(error.localizedDescription)
            }
            return nil
        }
    }

    /// Applies the newly chosen language immediately so the user sees live localized labels right away.
    ///
    /// - Parameters:
    ///   - code: Selected BCP-47 locale identifier.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `languageDropdown.onSelect`.
    private func languageSelected(code: String) {
        draftSnapshot.settings.language = code
        refreshLabelsOnly()
    }

    /// Toggles active shortcut recording mode for the clicked shortcut chip.
    ///
    /// - Parameters:
    ///   - actionKey: Canonical `ShortcutAction` key.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to each row's `AppleActionButton`.
    private func shortcutPillClicked(actionKey: String) {
        if recordingActionKey == actionKey {
            recordingActionKey = nil
        } else {
            recordingActionKey = actionKey
        }
        setFeedbackMessage(nil)
        refreshLabelsOnly()
    }

    /// Restores default shortcuts and English (`"en"`) language in the draft form.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Reset Defaults button.
    private func resetToDefaults() {
        recordingActionKey = nil
        if let defaults = try? AppStateManager.shared.defaultSnapshot() {
            draftSnapshot = defaults
            populateLanguageDropdown()
            setFeedbackMessage(nil)
            refreshLabelsOnly()
        }
    }

    /// Cancels unsaved shortcut edits and closes the window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Cancel button or `Esc`.
    private func cancelChanges() {
        recordingActionKey = nil
        window?.close()
    }

    /// Saves draft language & shortcuts to disk, re-registers global hotkeys, and closes the window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; validation errors are shown inline.
    /// - Example: Triggered by Save & Apply button.
    private func saveChanges() {
        recordingActionKey = nil
        draftSnapshot.settings.save_directory = saveDirInput.textField.stringValue
        draftSnapshot.settings.filename_template = templateInput.textField.stringValue
        let historyRaw = historyLimitInput.textField.stringValue
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard let historyLimit = UInt32(historyRaw), historyLimit <= 100 else {
            setFeedbackMessage(L.tr("settings.history_limit_invalid"))
            return
        }
        draftSnapshot.settings.history_limit = historyLimit
        do {
            try AppStateManager.shared.saveAndApply(settings: draftSnapshot.settings)
            try? LaunchAtLogin.set(draftSnapshot.settings.launch_at_login)
            onShortcutsApplied()
            window?.close()
        } catch let err as CoreBridgeError {
            setFeedbackMessage(err.message)
        } catch {
            setFeedbackMessage(error.localizedDescription)
        }
    }
}

/// Top-left flipped scroll document container so `NSScrollView` starts cleanly at the top edge.
@MainActor
private final class FlippedContainerView: NSView {
    /// Uses flipped top-left origin coordinates.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var isFlipped: Bool { true }
}
