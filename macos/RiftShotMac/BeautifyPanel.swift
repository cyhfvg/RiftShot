import AppKit
import Foundation

/// Compact Beautify settings drawer shown above the editor bottom bar.
///
/// Hosts the enable switch, padding and radius pill steppers, the shadow chip,
/// the three backdrop preset chips, and the four aspect preset chips. Every edit
/// is reported through `onConfigChange` so the owning `EditorWindowController`
/// can store the configuration on the active panel tab.
@MainActor
public final class BeautifyPanelView: NSView {
    /// Emitted whenever the user edits any beautify control.
    public var onConfigChange: ((BeautifyConfigDTO) -> Void)?
    /// Emitted when the drawer requests a different height (user drag-resize).
    public var onHeightChange: ((CGFloat) -> Void)?

    /// Current frame configuration mirrored from the active panel tab.
    public var config: BeautifyConfigDTO {
        didSet { refreshControls(from: config) }
    }

    /// Whether the beautify frame is applied to copied and saved output.
    public var enabled: Bool {
        didSet { enableChip.buttonStyle = .optionChip(selected: enabled) }
    }

    private let enableChip = AppleActionButton(style: .optionChip(selected: true), size: .compact)
    private let enableLabel = NSTextField(labelWithString: "")
    private let paddingRow = BeautifyStepperRow()
    private let radiusRow = BeautifyStepperRow()
    private let shadowChip = AppleActionButton(style: .optionChip(selected: true), size: .compact)
    private let backdropChips: [AppleActionButton] = (0...2).map { _ in
        AppleActionButton(style: .optionChip(selected: false), size: .compact)
    }
    private let aspectChips: [AppleActionButton] = (0...3).map { _ in
        AppleActionButton(style: .optionChip(selected: false), size: .compact)
    }

    private let contentStack = NSStackView()

    /// Creates the beautify settings drawer with the supplied initial configuration.
    ///
    /// - Parameters:
    ///   - config: Initial frame configuration (defaults to the core default).
    ///   - enabled: Whether the beautify frame starts applied.
    /// - Returns: Initialized `BeautifyPanelView`.
    /// - Throws: Never.
    /// - Example: `let drawer = BeautifyPanelView(config: cfg, enabled: true)`
    public init(config: BeautifyConfigDTO = BeautifyConfigDTO(), enabled: Bool = true) {
        self.config = config
        self.enabled = enabled
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = DesignColors.canvasParchment.cgColor

        enableLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("editor.beautify.enable"),
            color: DesignColors.inkMuted80
        )
        enableChip.title = L.tr("editor.beautify.enable")
        enableChip.onPress = { [weak self] in self?.toggleEnabled() }

        paddingRow.onChange = { [weak self] value in self?.updatePadding(value) }
        radiusRow.onChange = { [weak self] value in self?.updateRadius(value) }

        shadowChip.onPress = { [weak self] in self?.toggleShadow() }
        for (index, chip) in backdropChips.enumerated() {
            chip.onPress = { [weak self] in self?.selectBackdrop(index) }
        }
        for (index, chip) in aspectChips.enumerated() {
            chip.onPress = { [weak self] in self?.selectAspect(index) }
        }

        contentStack.orientation = .vertical
        contentStack.alignment = .leading
        contentStack.spacing = 8
        contentStack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(contentStack)
        NSLayoutConstraint.activate([
            contentStack.topAnchor.constraint(equalTo: topAnchor, constant: 12),
            contentStack.leadingAnchor.constraint(equalTo: leadingAnchor, constant: 16),
            contentStack.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -16),
            contentStack.bottomAnchor.constraint(equalTo: bottomAnchor, constant: -10),
        ])

        rebuildRows()
        refreshControls(from: config)
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(config:enabled:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Rebuilds every row in the drawer for the current language.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init` and `refreshLocalizedStrings`.
    public func refreshLocalizedStrings() {
        enableLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("editor.beautify.enable"),
            color: DesignColors.inkMuted80
        )
        enableChip.title = L.tr("editor.beautify.enable")
        enableChip.onPress = { [weak self] in self?.toggleEnabled() }
        paddingRow.setTitle(L.tr("editor.beautify.padding"))
        radiusRow.setTitle(L.tr("editor.beautify.radius"))
        shadowChip.title = L.tr("editor.beautify.shadow")
        let backdrops = [
            L.tr("editor.beautify.backdrop.parchment"),
            L.tr("editor.beautify.backdrop.white"),
            L.tr("editor.beautify.backdrop.dark"),
        ]
        for (index, chip) in backdropChips.enumerated() {
            chip.title = backdrops[index]
        }
        let aspects = [
            L.tr("editor.beautify.aspect.none"),
            L.tr("editor.beautify.aspect.wide"),
            L.tr("editor.beautify.aspect.classic"),
            L.tr("editor.beautify.aspect.square"),
        ]
        for (index, chip) in aspectChips.enumerated() {
            chip.title = aspects[index]
        }
        refreshControls(from: config)
    }

    /// Flips the enable switch and reports the new configuration.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by `enableChip`.
    public func toggleEnabled() {
        enabled.toggle()
        enableChip.buttonStyle = .optionChip(selected: enabled)
        reportConfig()
    }

    /// Applies a new padding value from the pill stepper.
    ///
    /// - Parameters:
    ///   - value: New padding in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `paddingRow.onChange`.
    private func updatePadding(_ value: UInt32) {
        config = BeautifyConfigDTO(
            padding: value,
            corner_radius: config.corner_radius,
            shadow: config.shadow,
            backdrop: config.backdrop,
            aspect: config.aspect
        )
        reportConfig()
    }

    /// Applies a new corner radius value from the pill stepper.
    ///
    /// - Parameters:
    ///   - value: New corner radius in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `radiusRow.onChange`.
    private func updateRadius(_ value: UInt32) {
        config = BeautifyConfigDTO(
            padding: config.padding,
            corner_radius: value,
            shadow: config.shadow,
            backdrop: config.backdrop,
            aspect: config.aspect
        )
        reportConfig()
    }

    /// Flips the shadow chip and reports the new configuration.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by `shadowChip`.
    private func toggleShadow() {
        config = BeautifyConfigDTO(
            padding: config.padding,
            corner_radius: config.corner_radius,
            shadow: !config.shadow,
            backdrop: config.backdrop,
            aspect: config.aspect
        )
        shadowChip.buttonStyle = .optionChip(selected: config.shadow)
        reportConfig()
    }

    /// Selects one backdrop preset chip and reports the new configuration.
    ///
    /// - Parameters:
    ///   - index: Backdrop preset index (`0` parchment, `1` white, `2` dark).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by one of `backdropChips`.
    private func selectBackdrop(_ index: Int) {
        let fills: [BackdropFillDTO] = [
            .parchmentGradient,
            .solidWhite,
            .solidDark,
        ]
        config = BeautifyConfigDTO(
            padding: config.padding,
            corner_radius: config.corner_radius,
            shadow: config.shadow,
            backdrop: fills[index],
            aspect: config.aspect
        )
        for (chipIndex, chip) in backdropChips.enumerated() {
            chip.buttonStyle = .optionChip(selected: chipIndex == index)
        }
        reportConfig()
    }

    /// Selects one aspect preset chip and reports the new configuration.
    ///
    /// - Parameters:
    ///   - index: Aspect preset index (`0` none, `1` 16:9, `2` 4:3, `3` 1:1).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by one of `aspectChips`.
    private func selectAspect(_ index: Int) {
        let presets: [AspectPresetDTO?] = [nil, .wide, .classic, .square]
        config = BeautifyConfigDTO(
            padding: config.padding,
            corner_radius: config.corner_radius,
            shadow: config.shadow,
            backdrop: config.backdrop,
            aspect: presets[index]
        )
        for (chipIndex, chip) in aspectChips.enumerated() {
            chip.buttonStyle = .optionChip(selected: chipIndex == index)
        }
        reportConfig()
    }

    /// Rebuilds the row stack in the current language.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init` and `refreshLocalizedStrings`.
    private func rebuildRows() {
        for view in contentStack.arrangedSubviews {
            contentStack.removeArrangedSubview(view)
            view.removeFromSuperview()
        }

        let enableRow = NSStackView(views: [enableLabel, NSView(), enableChip])
        enableRow.orientation = .horizontal
        enableRow.alignment = .centerY
        enableRow.spacing = 8

        let paddingRowView = paddingRow
        let radiusRowView = radiusRow
        let shadowRow = NSStackView(views: [shadowChip])
        shadowRow.orientation = .horizontal
        shadowRow.spacing = 8

        let backdropRow = NSStackView(views: backdropChips)
        backdropRow.orientation = .horizontal
        backdropRow.spacing = 8
        let aspectRow = NSStackView(views: aspectChips)
        aspectRow.orientation = .horizontal
        aspectRow.spacing = 8

        contentStack.addArrangedSubview(enableRow)
        contentStack.addArrangedSubview(paddingRowView)
        contentStack.addArrangedSubview(radiusRowView)
        contentStack.addArrangedSubview(shadowRow)
        contentStack.addArrangedSubview(backdropRow)
        contentStack.addArrangedSubview(aspectRow)
    }

    /// Synchronizes every control with `newConfig`.
    ///
    /// - Parameters:
    ///   - newConfig: Frame configuration to mirror.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called whenever `config` is assigned.
    private func refreshControls(from newConfig: BeautifyConfigDTO) {
        paddingRow.value = newConfig.padding
        radiusRow.value = newConfig.corner_radius
        shadowChip.buttonStyle = .optionChip(selected: newConfig.shadow)
        let backdropIndex = backdropIndex(of: newConfig.backdrop)
        for (chipIndex, chip) in backdropChips.enumerated() {
            chip.buttonStyle = .optionChip(selected: chipIndex == backdropIndex)
        }
        let aspectIndex = aspectIndex(of: newConfig.aspect)
        for (chipIndex, chip) in aspectChips.enumerated() {
            chip.buttonStyle = .optionChip(selected: chipIndex == aspectIndex)
        }
    }

    /// Returns the backdrop preset index matching `fill`.
    ///
    /// - Parameters:
    ///   - fill: Backdrop fill to locate.
    /// - Returns: Index (`0` parchment, `1` white, `2` dark).
    /// - Throws: Never.
    /// - Example: `BackdropPanelHelpers.backdropIndex(of: .solidWhite)` -> `1`
    private func backdropIndex(of fill: BackdropFillDTO) -> Int {
        switch fill {
        case .solidWhite: return 1
        case .solidDark: return 2
        default: return 0
        }
    }

    /// Returns the aspect preset index matching `aspect`.
    ///
    /// - Parameters:
    ///   - aspect: Optional aspect preset to locate.
    /// - Returns: Index (`0` none, `1` wide, `2` classic, `3` square).
    /// - Throws: Never.
    /// - Example: `aspectIndex(of: .square)` -> `3`
    private func aspectIndex(of aspect: AspectPresetDTO?) -> Int {
        switch aspect {
        case .wide: return 1
        case .classic: return 2
        case .square: return 3
        default: return 0
        }
    }

    /// Emits the current configuration through `onConfigChange`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after every user edit.
    private func reportConfig() {
        onConfigChange?(config)
    }
}

/// One row label in the beautify drawer rendered in `caption` muted ink.
@MainActor
final class BeautifyPanelRowTitle: NSTextField {
    /// Creates a muted row label for one beautify control.
    ///
    /// - Parameters:
    ///   - text: Localized row label.
    /// - Returns: Initialized `BeautifyPanelRowTitle`.
    /// - Throws: Never.
    /// - Example: `BeautifyPanelRowTitle(text: L.tr("editor.beautify.padding"))`
    init(text: String) {
        super.init(frame: .zero)
        stringValue = text
        attributedStringValue = DesignTextStyle.caption.attributed(
            text,
            color: DesignColors.inkMuted80
        )
        translatesAutoresizingMaskIntoConstraints = false
        setContentHuggingPriority(.required, for: .horizontal)
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(text:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }
}

/// Pill input flanked by decrement and increment pearl capsule steppers.
@MainActor
final class BeautifyStepperRow: NSView {
    /// Emitted whenever the committed value changes.
    var onChange: ((UInt32) -> Void)?

    /// Current numeric value shown in the pill input.
    var value: UInt32 = 64 {
        didSet {
            guard oldValue != value else { return }
            input.textField.stringValue = "\(value)"
        }
    }

    /// Creates one pill stepper row with localized title.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `BeautifyStepperRow`.
    /// - Throws: Never.
    /// - Example: `let row = BeautifyStepperRow()`
    var title = BeautifyPanelRowTitle(text: "")
    /// Updates the localized row label.
    ///
    /// - Parameters:
    ///   - text: Localized row label.
    /// - Returns: None.
    /// - Throws: Never.
    func setTitle(_ text: String) {
        title.stringValue = text
        title.attributedStringValue = DesignTextStyle.caption.attributed(text, color: DesignColors.inkMuted80)
    }

    private let decBtn = AppleActionButton(title: "−", style: .pearlCapsule, size: .compact)
    private let incBtn = AppleActionButton(title: "+", style: .pearlCapsule, size: .compact)

    /// Creates one pill stepper row with localized title.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `BeautifyStepperRow`.
    /// - Throws: Never.
    /// - Example: `let row = BeautifyStepperRow()`
    private let input = ApplePillInputView(
        initialText: "64",
        placeholder: "64",
        height: 26,
        textStyle: .navLink,
        tabularDigits: true
    )

    init() {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false

        decBtn.onPress = { [weak self] in self?.step(by: -1) }
        incBtn.onPress = { [weak self] in self?.step(by: 1) }
        input.onCommit = { [weak self] raw in self?.commit(raw) }

        let stack = NSStackView(views: [title, decBtn, input, incBtn])
        stack.orientation = .horizontal
        stack.alignment = .centerY
        stack.spacing = 8
        stack.translatesAutoresizingMaskIntoConstraints = false
        addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: topAnchor),
            stack.leadingAnchor.constraint(equalTo: leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init()`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Applies a signed delta to the current value and emits it.
    ///
    /// - Parameters:
    ///   - delta: `-1` or `+1` step delta.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `decBtn` / `incBtn`.
    private func step(by delta: Int) {
        let next = UInt32(max(0, min(512, Int(value) + delta)))
        value = next
        onChange?(next)
    }

    /// Parses a committed pill string, clamps it to `0...512`, and emits it.
    ///
    /// - Parameters:
    ///   - raw: Raw pill text (e.g. `"64"` or `"64px"`).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `input.onCommit`.
    private func commit(_ raw: String) {
        let cleaned = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "px", with: "", options: .caseInsensitive)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if let parsed = UInt32(cleaned), parsed <= 512 {
            value = parsed
            onChange?(parsed)
        } else {
            input.textField.stringValue = "\(value)"
        }
    }
}
