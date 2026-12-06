import AppKit
import CoreGraphics
import Foundation
import QuartzCore

/// Visual component grammar mapped directly from `DESIGN.md` `components:`.
public enum AppleButtonStyle: Equatable, Sendable {
    /// `button-primary` — Action Blue (`#0066cc`), Paper White text, full pill (`rounded.pill`).
    case primary
    /// `button-secondary-pill` — Pure White / transparent fill, Action Blue (`#0066cc`) text + 1px border, full pill.
    case secondaryPill
    /// `button-pearl-capsule` — Pearl (`#fafafc`), Ink Muted 80 (`#333333`) text, soft 3px `#f0f0f0` ring, `rounded.md` (`11px`).
    case pearlCapsule
    /// `button-dark-utility` — Near-Black Ink (`#1d1d1f`), White text, `rounded.sm` (`8px`).
    case darkUtility
    /// `configurator-option-chip` / `-selected` — Pure White (`#ffffff`), `1px #e0e0e0` (or `2px #0071e3` when selected), full pill.
    case optionChip(selected: Bool)
    /// `button-icon-circular` — Translucent Chip Gray (`rgba(210,210,215,0.64)`), Near-Black Ink glyph, full circle.
    case circularIcon
    /// `text-link` / `text-link-on-dark` — Transparent inline link in `#0066cc` (light) or `#2997ff` (dark).
    case textLink(onDark: Bool)
}

/// Padding and typographic sizing tier for `AppleActionButton`.
public enum AppleButtonSize: Sendable {
    /// Dialog & hero CTA proportions (`button-primary` / `button-secondary-pill` / `button-pearl-capsule`).
    case regular
    /// Compact utility proportions for dense toolbars, zoom strips, and sidebar rows.
    case compact
    /// Fixed circular icon chip (`32×32` or `44×44` via `button-icon-circular`).
    case circular(diameter: CGFloat)
}

/// Applies or clears the system-wide `DESIGN.md` `transform: scale(0.95)` active/press micro-interaction
/// symmetrically around `view.bounds` center without mutating Auto Layout frames or `anchorPoint`.
///
/// - Parameters:
///   - view: Layer-backed `NSView` undergoing press or release.
///   - pressed: `true` to scale to `0.95`; `false` to restore identity.
/// - Returns: None.
/// - Throws: Never.
/// - Example: `applyApplePressScale(to: self, pressed: true)`
@MainActor
public func applyApplePressScale(to view: NSView, pressed: Bool) {
    guard let layer = view.layer else { return }
    CATransaction.begin()
    CATransaction.setAnimationDuration(0.08)
    CATransaction.setAnimationTimingFunction(CAMediaTimingFunction(name: .easeOut))
    if pressed && view.bounds.width > 0 && view.bounds.height > 0 {
        let cx = view.bounds.midX
        let cy = view.bounds.midY
        var t = CATransform3DIdentity
        t = CATransform3DTranslate(t, cx, cy, 0)
        t = CATransform3DScale(t, 0.95, 0.95, 1.0)
        t = CATransform3DTranslate(t, -cx, -cy, 0)
        layer.transform = t
    } else {
        layer.transform = CATransform3DIdentity
    }
    CATransaction.commit()
}

/// Zero-shadow, pixel-aligned interactive button implementing every button grammar from `DESIGN.md`.
///
/// Enforces the single Action Blue (`#0066cc`) accent, `2px` Focus Blue (`#0071e3`) focus/selected ring,
/// exact border radius tokens (`0 / 5 / 8 / 11 / 18 / pill`), strict `300 / 400 / 600 / 700` font weights,
/// and the system-wide `transform: scale(0.95)` active press micro-interaction.
@MainActor
public final class AppleActionButton: NSControl {
    /// Active component style from `DESIGN.md`.
    public var buttonStyle: AppleButtonStyle {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    /// Sizing density tier.
    public var buttonSize: AppleButtonSize {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    /// Localized caption rendered inside the button.
    public var title: String {
        didSet {
            setAccessibilityLabel(title)
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    /// Optional SF Symbol name drawn ahead of `title`.
    public var symbolName: String? {
        didSet {
            rebuildSymbolImage()
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    /// Optional keyboard equivalent (e.g. `"\r"` or `"\u{1b}"`) honored by `performKeyEquivalent(with:)`.
    public var keyEquivalent: String = ""

    /// Renders `title` in SF Mono when `true` (e.g. shortcut recorder chips).
    public var usesMonospacedFont: Bool = false {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    /// Renders `title` with tabular numerals when `true`.
    public var usesTabularDigits: Bool = false {
        didSet {
            invalidateIntrinsicContentSize()
            needsDisplay = true
        }
    }

    /// Underlines `title` when styled as `.textLink`.
    public var underlinesTextLink: Bool = false {
        didSet {
            needsDisplay = true
        }
    }

    /// Optional minimum width floor in points.
    public var minimumWidth: CGFloat = 0 {
        didSet {
            invalidateIntrinsicContentSize()
        }
    }

    /// Optional callback closure invoked alongside `target`/`action`.
    public var onPress: (() -> Void)?

    private var symbolImage: NSImage?
    private var isPressed: Bool = false
    private var isKeyboardFocused: Bool = false

    /// Creates a new `DESIGN.md`-compliant button.
    ///
    /// - Parameters:
    ///   - title: Initial button caption.
    ///   - style: Visual style token from `AppleButtonStyle`.
    ///   - size: Sizing density (defaults to `.regular`).
    ///   - symbolName: Optional SF Symbol name.
    ///   - onPress: Optional activation handler.
    /// - Returns: Initialized `AppleActionButton`.
    /// - Throws: Never.
    /// - Example: `let save = AppleActionButton(title: "Save...", style: .primary) { ... }`
    public init(
        title: String = "",
        style: AppleButtonStyle = .pearlCapsule,
        size: AppleButtonSize = .regular,
        symbolName: String? = nil,
        onPress: (() -> Void)? = nil
    ) {
        self.title = title
        self.buttonStyle = style
        self.buttonSize = size
        self.symbolName = symbolName
        self.onPress = onPress
        super.init(frame: .zero)
        self.wantsLayer = true
        self.layer?.masksToBounds = false
        self.translatesAutoresizingMaskIntoConstraints = false
        self.setAccessibilityRole(.button)
        self.setAccessibilityLabel(title)
        rebuildSymbolImage()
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

    /// Uses top-left flipped coordinates for symmetric optical centering.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override var isFlipped: Bool { true }

    /// Forces crisp CoreGraphics drawing in `draw(_:)`.
    ///
    /// - Parameters: None.
    /// - Returns: Always `false`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override var wantsUpdateLayer: Bool { false }

    /// Allows clicking directly on the first click even in non-key windows.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse-down event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    public override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Redraws immediately when `isEnabled` toggles.
    ///
    /// - Parameters: None.
    /// - Returns: Enabled state boolean.
    /// - Throws: Never.
    /// - Example: `btn.isEnabled = false`
    public override var isEnabled: Bool {
        didSet {
            if !isEnabled && isPressed {
                isPressed = false
                applyApplePressScale(to: self, pressed: false)
            }
            window?.invalidateCursorRects(for: self)
            needsDisplay = true
        }
    }

    /// Participates in Tab keyboard focus traversal when enabled.
    ///
    /// - Parameters: None.
    /// - Returns: `true` while enabled.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit key-view loop.
    public override var acceptsFirstResponder: Bool { isEnabled }

    /// Updates keyboard focus ring visibility on focus acquisition.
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

    /// Activates the focused button when `Space` or `Return` is pressed via keyboard navigation.
    ///
    /// - Parameters:
    ///   - event: Incoming keyboard event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit responder chain.
    public override func keyDown(with event: NSEvent) {
        guard isEnabled else {
            super.keyDown(with: event)
            return
        }
        if event.keyCode == 49 || event.keyCode == 36 {
            applyApplePressScale(to: self, pressed: true)
            triggerActivation()
            applyApplePressScale(to: self, pressed: false)
            return
        }
        super.keyDown(with: event)
    }

    /// Displays the pointing-hand cursor over enabled interactive buttons.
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

    /// Triggers the button when a matching `keyEquivalent` (`Return` or `Esc`) arrives cleanly.
    ///
    /// - Parameters:
    ///   - event: Incoming key equivalent event.
    /// - Returns: `true` if consumed and activated.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func performKeyEquivalent(with event: NSEvent) -> Bool {
        guard isEnabled, !isHiddenOrHasHiddenAncestor, !keyEquivalent.isEmpty else {
            return super.performKeyEquivalent(with: event)
        }
        let mods = event.modifierFlags.intersection(.deviceIndependentFlagsMask)
        guard mods.isEmpty, event.charactersIgnoringModifiers == keyEquivalent else {
            return super.performKeyEquivalent(with: event)
        }
        if keyEquivalent == "\r", window?.firstResponder is NSTextView {
            return super.performKeyEquivalent(with: event)
        }
        triggerActivation()
        return true
    }

    /// Computes exact Auto Layout intrinsic size matching `DESIGN.md` padding and typography tokens.
    ///
    /// - Parameters: None.
    /// - Returns: Ideal `NSSize`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit Auto Layout.
    public override var intrinsicContentSize: NSSize {
        if case .circular(let d) = buttonSize {
            return NSSize(width: d, height: d)
        }
        let pad = contentInsets()
        let iconSz = fittedIconSize()
        let txtSz = measuredTitleSize()
        let iconGap: CGFloat = (iconSz.width > 0 && !title.isEmpty) ? 5.0 : 0.0
        let rawW = ceil(pad.left + iconSz.width + iconGap + txtSz.width + pad.right)
        let rawH = resolvedHeight(textHeight: txtSz.height, pad: pad)
        return NSSize(width: max(minimumWidth, rawW), height: rawH)
    }

    /// Enters `scale(0.95)` active press state on mouse down.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    public override func mouseDown(with event: NSEvent) {
        guard isEnabled else { return }
        isPressed = true
        applyApplePressScale(to: self, pressed: true)
        needsDisplay = true
    }

    /// Tracks whether pointer stays inside `bounds` during click-hold drag.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    public override func mouseDragged(with event: NSEvent) {
        guard isEnabled else { return }
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        if isPressed != inside {
            isPressed = inside
            applyApplePressScale(to: self, pressed: inside)
            needsDisplay = true
        }
    }

    /// Restores identity scale and triggers activation if released inside `bounds`.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    public override func mouseUp(with event: NSEvent) {
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        let shouldFire = isEnabled && isPressed && inside
        isPressed = false
        applyApplePressScale(to: self, pressed: false)
        needsDisplay = true
        if shouldFire {
            triggerActivation()
        }
    }

    /// Supports VoiceOver keyboard/accessibility press activation.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if enabled and triggered.
    /// - Throws: Never.
    /// - Example: Invoked by macOS Accessibility.
    public override func accessibilityPerformPress() -> Bool {
        guard isEnabled else { return false }
        triggerActivation()
        return true
    }

    /// Draws the zero-shadow pill/capsule surface, crisp border/ring, symbol, and optically centered label.
    ///
    /// - Parameters:
    ///   - dirtyRect: Dirty region marked by AppKit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit display cycle.
    public override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let (fill, border, borderW, fg) = resolvedAppearance()
        let cornerR = resolvedCornerRadius()
        let drawRect = bounds.insetBy(dx: borderW * 0.5, dy: borderW * 0.5)

        if fill.alphaComponent > 0.001 {
            let path = NSBezierPath(roundedRect: drawRect, xRadius: cornerR, yRadius: cornerR)
            fill.setFill()
            path.fill()
        }

        if let borderColor = border, borderW > 0 {
            let path = NSBezierPath(roundedRect: drawRect, xRadius: cornerR, yRadius: cornerR)
            borderColor.setStroke()
            path.lineWidth = borderW
            path.stroke()
        }

        if isKeyboardFocused && isEnabled {
            let focusRect = bounds.insetBy(dx: 1.0, dy: 1.0)
            let focusPath = NSBezierPath(roundedRect: focusRect, xRadius: cornerR, yRadius: cornerR)
            DesignColors.primaryFocus.setStroke()
            focusPath.lineWidth = 2.0
            focusPath.stroke()
        }

        let iconSz = fittedIconSize()
        let attrs = titleAttributes(foreground: fg)
        let attrStr = NSAttributedString(string: title, attributes: attrs)
        let textSz = title.isEmpty ? .zero : attrStr.size()
        let hasIcon = symbolImage != nil && iconSz.width > 0
        let gap: CGFloat = (hasIcon && !title.isEmpty) ? 5.0 : 0.0
        let totalW = (hasIcon ? iconSz.width : 0) + gap + textSz.width
        let startX = ((bounds.width - totalW) * 0.5).rounded()

        var textX = startX
        if hasIcon, let sym = symbolImage {
            let iconY = ((bounds.height - iconSz.height) * 0.5).rounded()
            let iconRect = NSRect(x: startX, y: iconY, width: iconSz.width, height: iconSz.height)
            ctx.saveGState()
            ctx.beginTransparencyLayer(auxiliaryInfo: nil)
            sym.draw(
                in: iconRect,
                from: .zero,
                operation: .sourceOver,
                fraction: 1.0,
                respectFlipped: true,
                hints: nil
            )
            ctx.setBlendMode(.sourceIn)
            ctx.setFillColor(fg.cgColor)
            ctx.fill(iconRect.insetBy(dx: -1, dy: -1))
            ctx.endTransparencyLayer()
            ctx.restoreGState()
            textX = startX + iconSz.width + gap
        }

        if !title.isEmpty {
            let textY = ((bounds.height - textSz.height) * 0.5).rounded()
            attrStr.draw(at: NSPoint(x: textX, y: textY))
        }
    }

    /// Invokes `onPress` and forwards `action` to `target` if wired.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `mouseUp(with:)` or `performKeyEquivalent(with:)`.
    private func triggerActivation() {
        onPress?()
        if let act = action {
            sendAction(act, to: target)
        }
    }

    /// Rebuilds the cached SF Symbol image matching the current typographic style.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called when `symbolName` changes.
    private func rebuildSymbolImage() {
        guard let name = symbolName, !name.isEmpty,
              let base = NSImage(systemSymbolName: name, accessibilityDescription: title)
        else {
            symbolImage = nil
            return
        }
        let pt: CGFloat = {
            switch buttonSize {
            case .regular: return 13.5
            case .compact: return 12.0
            case .circular(let d): return max(12.0, d * 0.42)
            }
        }()
        let cfg = NSImage.SymbolConfiguration(pointSize: pt, weight: textStyle().weight)
        symbolImage = base.withSymbolConfiguration(cfg)
    }

    /// Maps `(buttonStyle, buttonSize)` to the exact `DesignTextStyle` token.
    ///
    /// - Parameters: None.
    /// - Returns: Active `DesignTextStyle`.
    /// - Throws: Never.
    /// - Example: `let ts = textStyle()`
    private func textStyle() -> DesignTextStyle {
        switch buttonStyle {
        case .optionChip(let selected):
            if case .compact = buttonSize {
                return .navLink
            }
            return selected ? .captionStrong : .caption
        case .primary, .secondaryPill:
            switch buttonSize {
            case .regular: return .buttonUtility
            case .compact: return .captionStrong
            case .circular: return .captionStrong
            }
        case .pearlCapsule, .darkUtility:
            switch buttonSize {
            case .regular: return .buttonUtility
            case .compact: return .navLink
            case .circular: return .captionStrong
            }
        case .circularIcon:
            return .captionStrong
        case .textLink:
            switch buttonSize {
            case .regular: return .caption
            case .compact: return .navLink
            case .circular: return .caption
            }
        }
    }

    /// Returns horizontal and vertical content padding matching `DESIGN.md`.
    ///
    /// - Parameters: None.
    /// - Returns: `NSEdgeInsets` padding around icon + label.
    /// - Throws: Never.
    /// - Example: `let pad = contentInsets()`
    private func contentInsets() -> NSEdgeInsets {
        switch (buttonStyle, buttonSize) {
        case (.textLink, _):
            return NSEdgeInsets(top: 4, left: 4, bottom: 4, right: 4)
        case (.primary, .regular), (.secondaryPill, .regular):
            return NSEdgeInsets(top: 8, left: 20, bottom: 8, right: 20)
        case (.pearlCapsule, .regular):
            return NSEdgeInsets(top: 8, left: 14, bottom: 8, right: 14)
        case (.darkUtility, .regular):
            return NSEdgeInsets(top: 8, left: 15, bottom: 8, right: 15)
        case (.optionChip, .regular):
            return NSEdgeInsets(top: 7, left: 14, bottom: 7, right: 14)
        case (.optionChip, .compact):
            return NSEdgeInsets(top: 5, left: 10, bottom: 5, right: 10)
        case (_, .compact):
            return NSEdgeInsets(top: 5, left: 12, bottom: 5, right: 12)
        case (.circularIcon, .regular), (_, .circular):
            return NSEdgeInsets(top: 0, left: 0, bottom: 0, right: 0)
        }
    }

    /// Resolves final control height honoring padding and clean minimum target proportions.
    ///
    /// - Parameters:
    ///   - textHeight: Measured caption height.
    ///   - pad: Content padding insets.
    /// - Returns: Whole-point control height.
    /// - Throws: Never.
    /// - Example: `let h = resolvedHeight(textHeight: 16, pad: pad)`
    private func resolvedHeight(textHeight: CGFloat, pad: NSEdgeInsets) -> CGFloat {
        let minH: CGFloat = {
            switch (buttonStyle, buttonSize) {
            case (.textLink, _): return 22.0
            case (_, .regular): return 34.0
            case (_, .compact): return 26.0
            case (_, .circular(let d)): return d
            }
        }()
        return max(minH, ceil(textHeight + pad.top + pad.bottom))
    }

    /// Resolves exact corner radius from `DesignRadius` without mixing intermediate radii.
    ///
    /// - Parameters: None.
    /// - Returns: Corner radius in points.
    /// - Throws: Never.
    /// - Example: `let r = resolvedCornerRadius()`
    private func resolvedCornerRadius() -> CGFloat {
        switch buttonStyle {
        case .primary, .secondaryPill, .optionChip, .circularIcon:
            return DesignRadius.pillRadius(forHeight: bounds.height)
        case .pearlCapsule:
            return DesignRadius.md
        case .darkUtility:
            return DesignRadius.sm
        case .textLink:
            return DesignRadius.xs
        }
    }

    /// Resolves `(fill, borderColor, borderWidth, foregroundColor)` strictly from `DesignColors`.
    ///
    /// - Parameters: None.
    /// - Returns: Appearance tuple for current style and enabled state.
    /// - Throws: Never.
    /// - Example: `let (bg, border, bw, fg) = resolvedAppearance()`
    private func resolvedAppearance() -> (NSColor, NSColor?, CGFloat, NSColor) {
        if !isEnabled {
            if case .textLink = buttonStyle {
                return (.clear, nil, 0, DesignColors.inkMuted48)
            }
            return (DesignColors.canvasParchment, DesignColors.hairline, 1.0, DesignColors.inkMuted48)
        }

        switch buttonStyle {
        case .primary:
            return (DesignColors.primary, nil, 0, DesignColors.onPrimary)
        case .secondaryPill:
            return (DesignColors.canvas, DesignColors.primary, 1.0, DesignColors.primary)
        case .pearlCapsule:
            return (DesignColors.surfacePearl, DesignColors.dividerSoft, 3.0, DesignColors.inkMuted80)
        case .darkUtility:
            return (DesignColors.ink, nil, 0, DesignColors.onDark)
        case .optionChip(let selected):
            if selected {
                return (DesignColors.canvas, DesignColors.primaryFocus, 2.0, DesignColors.primary)
            }
            return (DesignColors.canvas, DesignColors.hairline, 1.0, DesignColors.ink)
        case .circularIcon:
            return (DesignColors.surfaceChipTranslucentAlpha, nil, 0, DesignColors.ink)
        case .textLink(let onDark):
            let ink = onDark ? DesignColors.primaryOnDark : DesignColors.primary
            return (.clear, nil, 0, ink)
        }
    }

    /// Builds attributed string dictionary for button label measurement and rendering.
    ///
    /// - Parameters:
    ///   - foreground: Foreground ink color.
    /// - Returns: Attribute dictionary matching `DESIGN.md` typography.
    /// - Throws: Never.
    /// - Example: `let attrs = titleAttributes(foreground: DesignColors.onPrimary)`
    private func titleAttributes(foreground: NSColor) -> [NSAttributedString.Key: Any] {
        let style = textStyle()
        let showUnderline: Bool
        if case .textLink = buttonStyle {
            showUnderline = underlinesTextLink
        } else {
            showUnderline = false
        }
        return style.attributes(
            color: foreground,
            alignment: .center,
            lineBreakMode: .byClipping,
            tabularDigits: usesTabularDigits,
            monospaced: usesMonospacedFont,
            underline: showUnderline
        )
    }

    /// Measures single-line bounding box of `title`.
    ///
    /// - Parameters: None.
    /// - Returns: Measured `NSSize`.
    /// - Throws: Never.
    /// - Example: `let sz = measuredTitleSize()`
    private func measuredTitleSize() -> NSSize {
        guard !title.isEmpty else { return .zero }
        let attrs = titleAttributes(foreground: DesignColors.ink)
        return NSAttributedString(string: title, attributes: attrs).size()
    }

    /// Computes aspect-preserving draw bounds for `symbolImage`.
    ///
    /// - Parameters: None.
    /// - Returns: Fitted `NSSize`.
    /// - Throws: Never.
    /// - Example: `let sz = fittedIconSize()`
    private func fittedIconSize() -> NSSize {
        guard let sym = symbolImage, sym.size.width > 0, sym.size.height > 0 else {
            return .zero
        }
        let maxDim: CGFloat = {
            switch buttonSize {
            case .regular: return 15.0
            case .compact: return 13.5
            case .circular(let d): return max(12.0, d * 0.45)
            }
        }()
        let ratio = min(1.0, min(maxDim / sym.size.width, maxDim / sym.size.height))
        return NSSize(width: sym.size.width * ratio, height: sym.size.height * ratio)
    }
}
