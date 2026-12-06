import AppKit
import Foundation

/// Result returned by `EditorTextPromptPanel` when the user confirms a text annotation.
public struct EditorTextPromptResult: Sendable {
    /// Trimmed non-empty text string entered by the user.
    public let text: String
    /// Selected macOS font family name (`nil` for System Default).
    public let fontFamily: String?
    /// Validated font size in pixels/points (`8...200`).
    public let fontSize: Float
}

/// Modal `DESIGN.md`-compliant sheet/panel for authoring a Text annotation with live Font Family & Size preview.
///
/// Replaces generic `NSAlert` dialogs with a Parchment (`#f5f5f7`) canvas, flat `18px` white
/// `store-utility-card` (`1px #e0e0e0`), `configurator-option-chip` font controls, and Action Blue pill CTA.
@MainActor
public final class EditorTextPromptPanel: NSObject, NSTextFieldDelegate, NSWindowDelegate {
    private static let fontSizePresets: [Int] = [12, 14, 16, 18, 20, 24, 28, 32, 36, 48, 64, 72]

    private let installedFontFamilies: [String]
    private var chosenFontFamily: String?
    private var chosenFontSize: Float
    private let textColor: NSColor

    private let panel: NSPanel
    private let fontDropdown = AppleDropdownChip(size: .compact)
    private let sizeDropdown = AppleDropdownChip(size: .compact)
    private let sizeInput: ApplePillInputView
    private let textField = NSTextField()
    private var accepted: Bool = false
    private var modalStopped: Bool = false

    /// Presents the modal text annotation prompt synchronously and returns the entered text and synchronized style.
    ///
    /// - Parameters:
    ///   - installedFontFamilies: Installed macOS font family names.
    ///   - initialFontFamily: Active editor font family (`nil` for System Default).
    ///   - initialFontSize: Active editor font size in pixels.
    ///   - textColor: Active editor annotation ink color.
    /// - Returns: `EditorTextPromptResult` if confirmed with non-empty text, or `nil` if cancelled.
    /// - Throws: Never.
    /// - Example: `if let res = EditorTextPromptPanel.runModal(installedFontFamilies: fams, initialFontFamily: nil, initialFontSize: 20, textColor: .red) { ... }`
    public static func runModal(
        installedFontFamilies: [String],
        initialFontFamily: String?,
        initialFontSize: Float,
        textColor: NSColor,
        initialText: String = ""
    ) -> EditorTextPromptResult? {
        let controller = EditorTextPromptPanel(
            installedFontFamilies: installedFontFamilies,
            initialFontFamily: initialFontFamily,
            initialFontSize: initialFontSize,
            textColor: textColor,
            initialText: initialText
        )
        return controller.present()
    }

    /// Initializes the modal panel controls and layout.
    ///
    /// - Parameters:
    ///   - installedFontFamilies: Installed macOS font families.
    ///   - initialFontFamily: Starting font family.
    ///   - initialFontSize: Starting font size.
    ///   - textColor: Preview ink color.
    /// - Returns: Initialized `EditorTextPromptPanel`.
    /// - Throws: Never.
    /// - Example: Called internally by `runModal(...)`.
    private init(
        installedFontFamilies: [String],
        initialFontFamily: String?,
        initialFontSize: Float,
        textColor: NSColor,
        initialText: String
    ) {
        self.installedFontFamilies = installedFontFamilies
        self.chosenFontFamily = initialFontFamily
        self.chosenFontSize = max(8.0, min(200.0, initialFontSize))
        self.textColor = textColor
        self.sizeInput = ApplePillInputView(
            initialText: "\(Int(initialFontSize.rounded()))",
            placeholder: "20",
            height: 26,
            textStyle: .navLink,
            tabularDigits: true
        )
        self.panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 472, height: 274),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        super.init()
        DesignWindow.configure(panel, backgroundColor: DesignColors.canvasParchment)
        panel.delegate = self
        panel.title = L.tr("editor.text_prompt.title")
        panel.center()
        setupUI()
        textField.stringValue = initialText
    }

    /// Runs the modal event loop until the user confirms (`Add` / `Return`) or dismisses (`Cancel` / `Esc`).
    ///
    /// - Parameters: None.
    /// - Returns: `EditorTextPromptResult` if confirmed with non-empty text, else `nil`.
    /// - Throws: Never.
    /// - Example: Called from `runModal(...)`.
    private func present() -> EditorTextPromptResult? {
        panel.makeFirstResponder(textField)
        NSApp.runModal(for: panel)
        panel.orderOut(nil)
        guard accepted else { return nil }
        let trimmed = textField.stringValue.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else { return nil }
        return EditorTextPromptResult(
            text: trimmed,
            fontFamily: chosenFontFamily,
            fontSize: chosenFontSize
        )
    }

    /// Builds the Parchment modal body, `store-utility-card` editor surface, and pill CTA buttons.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupUI() {
        let root = AppleTileView(backgroundColor: DesignColors.canvasParchment)
        root.translatesAutoresizingMaskIntoConstraints = true
        root.frame = panel.contentView?.bounds ?? .zero
        root.autoresizingMask = [.width, .height]

        let titleLabel = NSTextField(labelWithString: "")
        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        titleLabel.attributedStringValue = DesignTextStyle.tagline.attributed(
            L.tr("editor.text_prompt.title"),
            color: DesignColors.ink
        )

        let hintLabel = NSTextField(labelWithString: "")
        hintLabel.translatesAutoresizingMaskIntoConstraints = false
        hintLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.text_prompt.hint_mac"),
            color: DesignColors.inkMuted48
        )

        let card = AppleUtilityCard()

        let fontLbl = NSTextField(labelWithString: "")
        fontLbl.translatesAutoresizingMaskIntoConstraints = false
        fontLbl.attributedStringValue = DesignTextStyle.navLink.attributed(
            L.tr("editor.text_prompt.font_label"),
            color: DesignColors.inkMuted48
        )

        var fontOpts = [AppleDropdownOption(title: L.tr("editor.font_default"), value: "")]
        var selFontIdx = 0
        for (idx, fam) in installedFontFamilies.enumerated() {
            fontOpts.append(AppleDropdownOption(title: fam, value: fam))
            if fam == chosenFontFamily {
                selFontIdx = idx + 1
            }
        }
        fontDropdown.setOptions(fontOpts, selectedIndex: selFontIdx)
        fontDropdown.onSelect = { [weak self] _, opt in
            guard let self else { return }
            self.chosenFontFamily = opt.value.isEmpty ? nil : opt.value
            self.refreshPreviewFont()
            self.panel.makeFirstResponder(self.textField)
        }

        let sizeLbl = NSTextField(labelWithString: "")
        sizeLbl.translatesAutoresizingMaskIntoConstraints = false
        sizeLbl.attributedStringValue = DesignTextStyle.navLink.attributed(
            L.tr("editor.text_prompt.size_label"),
            color: DesignColors.inkMuted48
        )

        let sizeOpts = Self.fontSizePresets.map { AppleDropdownOption(title: "\($0)px", value: "\($0)") }
        let nearestIdx = Self.nearestPresetIndex(for: chosenFontSize)
        sizeDropdown.setOptions(sizeOpts, selectedIndex: nearestIdx)
        sizeDropdown.onSelect = { [weak self] _, opt in
            guard let self, let val = Float(opt.value) else { return }
            // Move focus out of `sizeInput` first so its end-editing commit does not overwrite the chosen preset.
            self.panel.makeFirstResponder(self.textField)
            self.chosenFontSize = val
            self.sizeInput.textField.stringValue = "\(Int(val.rounded()))"
            self.refreshPreviewFont()
        }

        sizeInput.onChange = { [weak self] raw in
            if let parsed = Self.parseFontSize(raw) {
                self?.chosenFontSize = parsed
                self?.refreshPreviewFont()
            }
        }
        sizeInput.onCommit = { [weak self] raw in
            guard let self else { return }
            if let parsed = Self.parseFontSize(raw) {
                self.chosenFontSize = parsed
                self.sizeInput.textField.stringValue = "\(Int(parsed.rounded()))"
                self.sizeDropdown.select(index: Self.nearestPresetIndex(for: parsed))
                self.refreshPreviewFont()
            } else {
                self.sizeInput.textField.stringValue = "\(Int(self.chosenFontSize.rounded()))"
            }
        }

        let rowDivider = AppleHairlineView(color: DesignColors.dividerSoft)

        textField.translatesAutoresizingMaskIntoConstraints = false
        textField.placeholderString = L.tr("editor.text_prompt.placeholder")
        textField.isBordered = false
        textField.drawsBackground = false
        textField.focusRingType = .none
        textField.textColor = textColor
        textField.delegate = self
        textField.target = self
        textField.action = #selector(submitClicked)
        refreshPreviewFont()

        card.addSubview(fontLbl)
        card.addSubview(fontDropdown)
        card.addSubview(sizeLbl)
        card.addSubview(sizeDropdown)
        card.addSubview(sizeInput)
        card.addSubview(rowDivider)
        card.addSubview(textField)

        let cancelBtn = AppleActionButton(
            title: L.tr("editor.text_prompt.cancel"),
            style: .secondaryPill,
            size: .regular
        ) { [weak self] in
            self?.cancelClicked()
        }
        cancelBtn.keyEquivalent = "\u{1b}"

        let addBtn = AppleActionButton(
            title: L.tr("editor.text_prompt.add"),
            style: .primary,
            size: .regular
        ) { [weak self] in
            self?.submitClicked()
        }
        addBtn.keyEquivalent = "\r"

        let btnRow = NSStackView(views: [cancelBtn, addBtn])
        btnRow.orientation = .horizontal
        btnRow.spacing = DesignSpacing.xs
        btnRow.translatesAutoresizingMaskIntoConstraints = false

        root.addSubview(titleLabel)
        root.addSubview(hintLabel)
        root.addSubview(card)
        root.addSubview(btnRow)

        NSLayoutConstraint.activate([
            titleLabel.topAnchor.constraint(equalTo: root.topAnchor, constant: 18),
            titleLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 24),
            titleLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -24),

            hintLabel.topAnchor.constraint(equalTo: titleLabel.bottomAnchor, constant: 4),
            hintLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 24),
            hintLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -24),

            card.topAnchor.constraint(equalTo: hintLabel.bottomAnchor, constant: 14),
            card.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 24),
            card.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -24),
            card.bottomAnchor.constraint(equalTo: btnRow.topAnchor, constant: -16),

            fontLbl.topAnchor.constraint(equalTo: card.topAnchor, constant: 16),
            fontLbl.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 14),

            fontDropdown.centerYAnchor.constraint(equalTo: fontLbl.centerYAnchor),
            fontDropdown.leadingAnchor.constraint(equalTo: fontLbl.trailingAnchor, constant: 6),
            fontDropdown.widthAnchor.constraint(equalToConstant: 162),
            fontDropdown.heightAnchor.constraint(equalToConstant: 26),

            sizeLbl.centerYAnchor.constraint(equalTo: fontLbl.centerYAnchor),
            sizeLbl.leadingAnchor.constraint(equalTo: fontDropdown.trailingAnchor, constant: 10),

            sizeDropdown.centerYAnchor.constraint(equalTo: fontLbl.centerYAnchor),
            sizeDropdown.leadingAnchor.constraint(equalTo: sizeLbl.trailingAnchor, constant: 6),
            sizeDropdown.widthAnchor.constraint(equalToConstant: 72),
            sizeDropdown.heightAnchor.constraint(equalToConstant: 26),

            sizeInput.centerYAnchor.constraint(equalTo: fontLbl.centerYAnchor),
            sizeInput.leadingAnchor.constraint(equalTo: sizeDropdown.trailingAnchor, constant: 6),
            sizeInput.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -14),

            rowDivider.topAnchor.constraint(equalTo: fontDropdown.bottomAnchor, constant: 12),
            rowDivider.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 14),
            rowDivider.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -14),
            rowDivider.heightAnchor.constraint(equalToConstant: 1.0),

            textField.topAnchor.constraint(equalTo: rowDivider.bottomAnchor, constant: 12),
            textField.leadingAnchor.constraint(equalTo: card.leadingAnchor, constant: 16),
            textField.trailingAnchor.constraint(equalTo: card.trailingAnchor, constant: -16),
            textField.bottomAnchor.constraint(equalTo: card.bottomAnchor, constant: -12),

            btnRow.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -24),
            btnRow.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -18),
        ])

        panel.contentView = root
    }

    /// Updates `textField.font` live using the selected font family and clamped preview size.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshPreviewFont()`
    private func refreshPreviewFont() {
        let previewPt = CGFloat(max(12.0, min(28.0, chosenFontSize)))
        textField.font = MacScreenCapture.resolveFont(family: chosenFontFamily, size: previewPt)
    }

    /// Confirms the prompt and exits modal execution.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by `Add` button or `Return`.
    @objc private func submitClicked() {
        if let parsed = Self.parseFontSize(sizeInput.textField.stringValue) {
            chosenFontSize = parsed
        }
        accepted = true
        stopModalOnce()
    }

    /// Cancels the prompt and exits modal execution.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by `Cancel` button or `Esc`.
    private func cancelClicked() {
        accepted = false
        stopModalOnce()
    }

    /// Stops the active modal session idempotently so closing the panel via titlebar, `Esc`, or CTA cannot double-stop.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `stopModalOnce()`
    private func stopModalOnce() {
        guard !modalStopped else { return }
        modalStopped = true
        NSApp.stopModal()
    }

    /// Dismisses the modal loop cleanly if the user clicks the panel's red titlebar close button.
    ///
    /// - Parameters:
    ///   - notification: AppKit window-will-close notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSWindowDelegate`.
    public func windowWillClose(_ notification: Notification) {
        if !modalStopped {
            accepted = false
            stopModalOnce()
        }
    }

    /// Intercepts `Escape` while editing `textField` to dismiss the modal cleanly.
    ///
    /// - Parameters:
    ///   - control: Active control.
    ///   - textView: Field editor.
    ///   - commandSelector: Key command selector.
    /// - Returns: `true` if handled.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSTextFieldDelegate`.
    public func control(_ control: NSControl, textView: NSTextView, doCommandBy commandSelector: Selector) -> Bool {
        if commandSelector == #selector(NSResponder.cancelOperation(_:)) {
            cancelClicked()
            return true
        }
        return false
    }

    /// Parses a numeric font size string (`"24"` or `"24px"`) clamped to `8...200`.
    ///
    /// - Parameters:
    ///   - raw: Raw text field content.
    /// - Returns: Clamped float size, or `nil` if unparseable.
    /// - Throws: Never.
    /// - Example: `EditorTextPromptPanel.parseFontSize("24px")` -> `24.0`
    private static func parseFontSize(_ raw: String) -> Float? {
        let cleaned = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "px", with: "", options: .caseInsensitive)
            .replacingOccurrences(of: "pt", with: "", options: .caseInsensitive)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        guard let val = Float(cleaned), val.isFinite else { return nil }
        return max(8.0, min(200.0, val))
    }

    /// Returns the index in `fontSizePresets` closest to `size`.
    ///
    /// - Parameters:
    ///   - size: Target font size.
    /// - Returns: Closest preset index.
    /// - Throws: Never.
    /// - Example: `EditorTextPromptPanel.nearestPresetIndex(for: 20)` -> `4`
    private static func nearestPresetIndex(for size: Float) -> Int {
        var bestIdx = 0
        var bestDiff = Float.greatestFiniteMagnitude
        for (idx, preset) in fontSizePresets.enumerated() {
            let diff = abs(Float(preset) - size)
            if diff < bestDiff {
                bestDiff = diff
                bestIdx = idx
            }
        }
        return bestIdx
    }
}
