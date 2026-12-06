import AppKit
import Foundation
import QuartzCore

/// Option descriptor displayed inside an `AppleDropdownChip`.
public struct AppleDropdownOption: Sendable {
    /// Localized visible row label.
    public let title: String
    /// Underlying identifier/value associated with the option.
    public let value: String

    /// Creates a dropdown option pair.
    ///
    /// - Parameters:
    ///   - title: Visible text.
    ///   - value: Canonical payload string.
    /// - Returns: Initialized `AppleDropdownOption`.
    /// - Throws: Never.
    /// - Example: `AppleDropdownOption(title: "Vertical", value: "vertical")`
    public init(title: String, value: String) {
        self.title = title
        self.value = value
    }
}

/// Pill-shaped `configurator-option-chip` selector that presents a native `NSMenu` dropdown cleanly below itself.
///
/// Replaces beveled Aqua `NSPopUpButton` chrome with `#ffffff` + `1px #e0e0e0` (`2px #0071e3` when open)
/// + `rounded.pill` + `scale(0.95)` press feedback.
@MainActor
public final class AppleDropdownChip: NSControl {
    /// Callback invoked with `(selectedIndex, selectedOption)` whenever the user picks an item.
    public var onSelect: ((Int, AppleDropdownOption) -> Void)?

    /// Sizing tier (`.regular` or `.compact`).
    public var chipSize: AppleButtonSize {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    private var options: [AppleDropdownOption] = []
    private var currentIndex: Int = 0
    private var isMenuOpen: Bool = false
    private var isPressed: Bool = false
    private var isKeyboardFocused: Bool = false

    /// Currently selected zero-based option index.
    ///
    /// - Parameters: None.
    /// - Returns: Active index (`0` when empty).
    /// - Throws: Never.
    /// - Example: `let idx = dropdown.selectedIndex`
    public var selectedIndex: Int { currentIndex }

    /// Currently selected option value, if available.
    ///
    /// - Parameters: None.
    /// - Returns: Selected `AppleDropdownOption`, or `nil` if empty.
    /// - Throws: Never.
    /// - Example: `let val = dropdown.selectedOption?.value`
    public var selectedOption: AppleDropdownOption? {
        guard currentIndex >= 0 && currentIndex < options.count else { return nil }
        return options[currentIndex]
    }

    /// Creates a pill dropdown selector chip.
    ///
    /// - Parameters:
    ///   - size: Sizing density (defaults to `.regular`).
    ///   - onSelect: Selection change handler.
    /// - Returns: Initialized `AppleDropdownChip`.
    /// - Throws: Never.
    /// - Example: `let dd = AppleDropdownChip(size: .compact) { idx, opt in ... }`
    public init(size: AppleButtonSize = .regular, onSelect: ((Int, AppleDropdownOption) -> Void)? = nil) {
        self.chipSize = size
        self.onSelect = onSelect
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.masksToBounds = false
        setAccessibilityRole(.popUpButton)
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(...)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Uses top-left flipped coordinates for symmetric chevron and label alignment.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override var isFlipped: Bool { true }

    /// Allows popup `NSMenu` items targeting this control to remain enabled and dispatch actions inside
    /// modal panels (`NSApp.runModal(for:)` and `NSSavePanel` accessory views).
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit's modal menu action validator.
    @objc public var worksWhenModal: Bool { true }

    /// Forces CoreGraphics rendering in `draw(_:)`.
    ///
    /// - Parameters: None.
    /// - Returns: Always `false`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override var wantsUpdateLayer: Bool { false }

    /// Participates in keyboard Tab focus traversal when enabled.
    ///
    /// - Parameters: None.
    /// - Returns: `true` while enabled.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit key-view loop.
    public override var acceptsFirstResponder: Bool { isEnabled }

    /// Displays `2px #0071e3` keyboard focus ring when focused via Tab navigation.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if focus was accepted.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func becomeFirstResponder() -> Bool {
        isKeyboardFocused = true
        needsDisplay = true
        return super.becomeFirstResponder()
    }

    /// Clears keyboard focus ring on focus loss.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if focus was resigned.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func resignFirstResponder() -> Bool {
        isKeyboardFocused = false
        needsDisplay = true
        return super.resignFirstResponder()
    }

    /// Opens the popup `NSMenu` when `Space`, `Return`, or `DownArrow` is pressed while focused.
    ///
    /// - Parameters:
    ///   - event: Incoming keyboard event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit responder chain.
    public override func keyDown(with event: NSEvent) {
        guard isEnabled, !options.isEmpty else {
            super.keyDown(with: event)
            return
        }
        if event.keyCode == 49 || event.keyCode == 36 || event.keyCode == 125 {
            presentDropdownMenu()
            return
        }
        super.keyDown(with: event)
    }

    /// Shows pointing-hand cursor over enabled dropdown chips.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func resetCursorRects() {
        super.resetCursorRects()
        if isEnabled {
            addCursorRect(bounds, cursor: .pointingHand)
        }
    }

    /// Replaces the option list and selects `selectedIndex` (clamped to valid range).
    ///
    /// - Parameters:
    ///   - newOptions: Ordered `AppleDropdownOption` entries.
    ///   - selectedIndex: Desired active zero-based index.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `dd.setOptions(opts, selectedIndex: 0)`
    public func setOptions(_ newOptions: [AppleDropdownOption], selectedIndex: Int) {
        options = newOptions
        if options.isEmpty {
            currentIndex = 0
        } else {
            currentIndex = max(0, min(options.count - 1, selectedIndex))
        }
        setAccessibilityLabel(selectedOption?.title ?? "")
        needsDisplay = true
    }

    /// Updates the selected index programmatically without firing `onSelect`.
    ///
    /// - Parameters:
    ///   - index: Target zero-based option index.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `dd.select(index: 2)`
    public func select(index: Int) {
        guard !options.isEmpty else { return }
        currentIndex = max(0, min(options.count - 1, index))
        setAccessibilityLabel(selectedOption?.title ?? "")
        needsDisplay = true
    }

    /// Returns fixed vertical height matching `configurator-option-chip` while letting width flex via constraints.
    ///
    /// - Parameters: None.
    /// - Returns: Intrinsic size with flexible width and exact pill height.
    /// - Throws: Never.
    /// - Example: Queried automatically by Auto Layout.
    public override var intrinsicContentSize: NSSize {
        let h: CGFloat
        switch chipSize {
        case .regular: h = 34.0
        case .compact: h = 26.0
        case .circular(let d): h = d
        }
        return NSSize(width: NSView.noIntrinsicMetric, height: h)
    }

    /// Applies `scale(0.95)` press feedback and opens the anchored `NSMenu` on press.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    public override func mouseDown(with event: NSEvent) {
        presentDropdownMenu()
    }

    /// Presents the anchored popup `NSMenu` with visible `scale(0.95)` press feedback and `2px #0071e3` active ring.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `presentDropdownMenu()`
    private func presentDropdownMenu() {
        guard isEnabled, !options.isEmpty else { return }
        isPressed = true
        isMenuOpen = true
        applyApplePressScale(to: self, pressed: true)
        needsDisplay = true
        CATransaction.flush()

        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.appearance = NSAppearance(named: .aqua)
        for (idx, opt) in options.enumerated() {
            let item = NSMenuItem(
                title: opt.title,
                action: #selector(menuItemPicked(_:)),
                keyEquivalent: ""
            )
            item.target = self
            item.tag = idx
            item.isEnabled = true
            item.state = (idx == currentIndex) ? .on : .off
            menu.addItem(item)
        }

        let anchor = NSPoint(x: 0, y: bounds.height + 4.0)
        menu.popUp(positioning: menu.item(at: currentIndex), at: anchor, in: self)
        isPressed = false
        isMenuOpen = false
        applyApplePressScale(to: self, pressed: false)
        needsDisplay = true
    }

    /// Handles user selection from the popup `NSMenu`.
    ///
    /// - Parameters:
    ///   - sender: Chosen `NSMenuItem`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired internally to popup menu items.
    @objc private func menuItemPicked(_ sender: NSMenuItem) {
        let idx = sender.tag
        guard idx >= 0 && idx < options.count else { return }
        currentIndex = idx
        setAccessibilityLabel(options[idx].title)
        needsDisplay = true
        onSelect?(idx, options[idx])
    }

    /// Renders the pill container, crisp hairline or `2px #0071e3` active ring, label, and downward chevron.
    ///
    /// - Parameters:
    ///   - dirtyRect: Dirty region marked by AppKit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func draw(_ dirtyRect: NSRect) {
        let showFocus = isMenuOpen || (isKeyboardFocused && isEnabled)
        let borderW: CGFloat = showFocus ? 2.0 : 1.0
        let borderColor: NSColor = showFocus ? DesignColors.primaryFocus : DesignColors.hairline
        let fillColor: NSColor = isEnabled ? DesignColors.canvas : DesignColors.canvasParchment
        let fgColor: NSColor = isEnabled ? DesignColors.ink : DesignColors.inkMuted48
        let r = DesignRadius.pillRadius(forHeight: bounds.height)
        let rect = bounds.insetBy(dx: borderW * 0.5, dy: borderW * 0.5)

        let path = NSBezierPath(roundedRect: rect, xRadius: r, yRadius: r)
        fillColor.setFill()
        path.fill()
        borderColor.setStroke()
        path.lineWidth = borderW
        path.stroke()

        let chevAreaW: CGFloat = 24.0
        let leftPad: CGFloat = {
            if case .compact = chipSize { return 11.0 }
            return 14.0
        }()
        let textStyle: DesignTextStyle = {
            if case .compact = chipSize { return .navLink }
            return .caption
        }()
        let titleText = selectedOption?.title ?? ""
        let attrs = textStyle.attributes(
            color: fgColor,
            alignment: .left,
            lineBreakMode: .byTruncatingTail
        )
        let attrStr = NSAttributedString(string: titleText, attributes: attrs)
        let textH = attrStr.size().height
        let textRect = NSRect(
            x: leftPad,
            y: ((bounds.height - textH) * 0.5).rounded(),
            width: max(8, bounds.width - leftPad - chevAreaW),
            height: ceil(textH)
        )
        attrStr.draw(in: textRect)

        // Crisp vector downward chevron
        let cx = bounds.width - 13.0
        let cy = bounds.height * 0.5
        let arm: CGFloat = 3.5
        let chev = NSBezierPath()
        chev.move(to: NSPoint(x: cx - arm, y: cy - 1.5))
        chev.line(to: NSPoint(x: cx, y: cy + 2.0))
        chev.line(to: NSPoint(x: cx + arm, y: cy - 1.5))
        (isMenuOpen ? DesignColors.primary : DesignColors.inkMuted48).setStroke()
        chev.lineWidth = 1.4
        chev.lineCapStyle = .round
        chev.lineJoinStyle = .round
        chev.stroke()
    }
}
