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

/// Pure White `store-utility-card` container (`#ffffff`, `1px #e0e0e0` hairline, `18px` radius, zero shadow).
@MainActor
public final class AppleUtilityCard: NSView {
    /// Creates a flat utility card conforming strictly to `DESIGN.md`'s `store-utility-card`.
    ///
    /// - Parameters:
    ///   - backgroundColor: Card fill color (defaults to `DesignColors.canvas`).
    ///   - borderColor: 1px hairline border color (defaults to `DesignColors.hairline`).
    ///   - cornerRadius: Corner radius (defaults to `DesignRadius.lg` = `18px`).
    /// - Returns: Initialized `AppleUtilityCard`.
    /// - Throws: Never.
    /// - Example: `let card = AppleUtilityCard()`
    public init(
        backgroundColor: NSColor = DesignColors.canvas,
        borderColor: NSColor? = DesignColors.hairline,
        cornerRadius: CGFloat = DesignRadius.lg
    ) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = backgroundColor.cgColor
        layer?.cornerRadius = cornerRadius
        layer?.masksToBounds = true
        if let borderColor {
            layer?.borderWidth = 1.0
            layer?.borderColor = borderColor.cgColor
        } else {
            layer?.borderWidth = 0.0
        }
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

    /// Updates card background and border colors cleanly (e.g. toggling normal vs alert state).
    ///
    /// - Parameters:
    ///   - backgroundColor: New background fill color.
    ///   - borderColor: New optional 1px border color.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `card.setSurface(backgroundColor: DesignColors.surfaceTile1, borderColor: nil)`
    public func setSurface(backgroundColor: NSColor, borderColor: NSColor?) {
        layer?.backgroundColor = backgroundColor.cgColor
        if let borderColor {
            layer?.borderWidth = 1.0
            layer?.borderColor = borderColor.cgColor
        } else {
            layer?.borderWidth = 0.0
        }
    }
}

/// Full-bleed rectangular tile surface (`rounded.none` = `0px`) used for alternating light/dark sections
/// (`product-tile-light`, `product-tile-parchment`, `product-tile-dark`, `global-nav`).
@MainActor
public final class AppleTileView: NSView {
    /// Creates an edge-to-edge zero-radius tile surface with optional top/bottom 1px hairlines.
    ///
    /// - Parameters:
    ///   - backgroundColor: Surface token from `DesignColors`.
    ///   - topHairline: Optional 1px top hairline border color.
    ///   - bottomHairline: Optional 1px bottom hairline border color.
    /// - Returns: Initialized `AppleTileView`.
    /// - Throws: Never.
    /// - Example: `let hero = AppleTileView(backgroundColor: DesignColors.canvas)`
    public init(
        backgroundColor: NSColor,
        topHairline: NSColor? = nil,
        bottomHairline: NSColor? = nil
    ) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = backgroundColor.cgColor
        layer?.cornerRadius = DesignRadius.none

        if let topColor = topHairline {
            let line = AppleHairlineView(color: topColor)
            addSubview(line)
            NSLayoutConstraint.activate([
                line.topAnchor.constraint(equalTo: topAnchor),
                line.leadingAnchor.constraint(equalTo: leadingAnchor),
                line.trailingAnchor.constraint(equalTo: trailingAnchor),
                line.heightAnchor.constraint(equalToConstant: 1.0),
            ])
        }
        if let bottomColor = bottomHairline {
            let line = AppleHairlineView(color: bottomColor)
            addSubview(line)
            NSLayoutConstraint.activate([
                line.bottomAnchor.constraint(equalTo: bottomAnchor),
                line.leadingAnchor.constraint(equalTo: leadingAnchor),
                line.trailingAnchor.constraint(equalTo: trailingAnchor),
                line.heightAnchor.constraint(equalToConstant: 1.0),
            ])
        }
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
}

/// Frosted Parchment (`#f5f5f7` @ 80% + backdrop blur) bar matching `sub-nav-frosted` and `floating-sticky-bar`.
@MainActor
public final class AppleFrostedBarView: NSView {
    private let effectView = NSVisualEffectView()
    private let tintView = NSView()

    /// Creates a full-bleed frosted parchment navigation or sticky bar with optional 1px hairline separators.
    ///
    /// - Parameters:
    ///   - topHairline: Whether to draw a `1px` soft hairline along the top edge.
    ///   - bottomHairline: Whether to draw a `1px` soft hairline along the bottom edge.
    /// - Returns: Initialized `AppleFrostedBarView`.
    /// - Throws: Never.
    /// - Example: `let bar = AppleFrostedBarView(topHairline: true, bottomHairline: false)`
    public init(topHairline: Bool = false, bottomHairline: Bool = false) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true

        effectView.material = .popover
        effectView.blendingMode = .withinWindow
        effectView.state = .active
        effectView.appearance = NSAppearance(named: .aqua)
        effectView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(effectView)

        tintView.wantsLayer = true
        tintView.layer?.backgroundColor = DesignColors.canvasParchmentFrosted.cgColor
        tintView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(tintView)

        NSLayoutConstraint.activate([
            effectView.topAnchor.constraint(equalTo: topAnchor),
            effectView.leadingAnchor.constraint(equalTo: leadingAnchor),
            effectView.trailingAnchor.constraint(equalTo: trailingAnchor),
            effectView.bottomAnchor.constraint(equalTo: bottomAnchor),

            tintView.topAnchor.constraint(equalTo: topAnchor),
            tintView.leadingAnchor.constraint(equalTo: leadingAnchor),
            tintView.trailingAnchor.constraint(equalTo: trailingAnchor),
            tintView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])

        if topHairline {
            let line = AppleHairlineView(color: DesignColors.hairline)
            addSubview(line)
            NSLayoutConstraint.activate([
                line.topAnchor.constraint(equalTo: topAnchor),
                line.leadingAnchor.constraint(equalTo: leadingAnchor),
                line.trailingAnchor.constraint(equalTo: trailingAnchor),
                line.heightAnchor.constraint(equalToConstant: 1.0),
            ])
        }
        if bottomHairline {
            let line = AppleHairlineView(color: DesignColors.hairline)
            addSubview(line)
            NSLayoutConstraint.activate([
                line.bottomAnchor.constraint(equalTo: bottomAnchor),
                line.leadingAnchor.constraint(equalTo: leadingAnchor),
                line.trailingAnchor.constraint(equalTo: trailingAnchor),
                line.heightAnchor.constraint(equalToConstant: 1.0),
            ])
        }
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
}

/// Crisp `1px` hairline separator (`#e0e0e0` or `#f0f0f0`) with zero elevation shadow.
@MainActor
public final class AppleHairlineView: NSView {
    /// Creates a 1px hairline separator view.
    ///
    /// - Parameters:
    ///   - color: Hairline color token (defaults to `DesignColors.hairline`).
    /// - Returns: Initialized `AppleHairlineView`.
    /// - Throws: Never.
    /// - Example: `let div = AppleHairlineView(color: DesignColors.dividerSoft)`
    public init(color: NSColor = DesignColors.hairline) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = color.cgColor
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
}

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

/// Pill-shaped text input matching `DESIGN.md` `search-input` (`#ffffff`, `1px rgba(0,0,0,0.08)` border,
/// `2px #0071e3` when focused, full pill radius, zero shadow).
@MainActor
public final class ApplePillInputView: NSView, NSTextFieldDelegate {
    /// Embedded borderless `NSTextField` for keyboard input.
    public let textField = NSTextField()
    /// Invoked whenever text commits on `Return` or focus loss.
    public var onCommit: ((String) -> Void)?
    /// Invoked live as the user types.
    public var onChange: ((String) -> Void)?

    private var isFocused: Bool = false
    private let targetHeight: CGFloat
    private let usesPillRadius: Bool

    /// Creates a pill or card-shaped Apple-spec input field.
    ///
    /// - Parameters:
    ///   - initialText: Initial field string.
    ///   - placeholder: Placeholder string.
    ///   - height: Target control height (`34px` default, `26px` compact, `44px` hero search).
    ///   - textStyle: Typography token (defaults to `.caption`).
    ///   - pillRadius: Uses full capsule radius when `true`, or `DesignRadius.md` (`11px`) when `false`.
    ///   - tabularDigits: Enables tabular digits when `true`.
    /// - Returns: Initialized `ApplePillInputView`.
    /// - Throws: Never.
    /// - Example: `let field = ApplePillInputView(initialText: "8", placeholder: "px", height: 26)`
    public init(
        initialText: String = "",
        placeholder: String = "",
        height: CGFloat = 34.0,
        textStyle: DesignTextStyle = .caption,
        pillRadius: Bool = true,
        tabularDigits: Bool = false
    ) {
        self.targetHeight = height
        self.usesPillRadius = pillRadius
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        layer?.backgroundColor = DesignColors.canvas.cgColor
        layer?.borderWidth = 1.0
        layer?.borderColor = DesignColors.hairline.cgColor
        layer?.masksToBounds = true

        textField.stringValue = initialText
        textField.placeholderString = placeholder
        textField.isBordered = false
        textField.drawsBackground = false
        textField.focusRingType = .none
        textField.font = textStyle.font(tabularDigits: tabularDigits)
        textField.textColor = DesignColors.ink
        textField.delegate = self
        textField.target = self
        textField.action = #selector(fieldSubmitted)
        textField.translatesAutoresizingMaskIntoConstraints = false

        addSubview(textField)
        let padH: CGFloat = pillRadius ? 12.0 : 10.0
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: height),
            textField.leadingAnchor.constraint(equalTo: leadingAnchor, constant: padH),
            textField.trailingAnchor.constraint(equalTo: trailingAnchor, constant: -padH),
            textField.centerYAnchor.constraint(equalTo: centerYAnchor),
        ])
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

    /// Keeps corner radius synchronized with bounds height (`pill` or `11px`).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func layout() {
        super.layout()
        layer?.cornerRadius = usesPillRadius
            ? DesignRadius.pillRadius(forHeight: bounds.height)
            : DesignRadius.md
    }

    /// Updates border ring to `2px #0071e3` (`primary-focus`) while text field is being edited.
    ///
    /// - Parameters:
    ///   - obj: Editing begin notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by `NSTextFieldDelegate`.
    public func controlTextDidBeginEditing(_ obj: Notification) {
        isFocused = true
        updateBorderAppearance()
    }

    /// Emits `onChange` as text changes.
    ///
    /// - Parameters:
    ///   - obj: Text change notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by `NSTextFieldDelegate`.
    public func controlTextDidChange(_ obj: Notification) {
        onChange?(textField.stringValue)
    }

    /// Restores 1px hairline border and commits text on focus loss.
    ///
    /// - Parameters:
    ///   - obj: Editing end notification.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by `NSTextFieldDelegate`.
    public func controlTextDidEndEditing(_ obj: Notification) {
        isFocused = false
        updateBorderAppearance()
        onCommit?(textField.stringValue)
    }

    /// Commits text when user presses `Return`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `textField.action`.
    @objc private func fieldSubmitted() {
        onCommit?(textField.stringValue)
    }

    /// Updates container border color and stroke width between resting and focused states.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateBorderAppearance()`
    private func updateBorderAppearance() {
        layer?.borderWidth = isFocused ? 2.0 : 1.0
        layer?.borderColor = (isFocused ? DesignColors.primaryFocus : DesignColors.hairline).cgColor
    }
}

/// Product imagery render view hosting the ONE signature `DESIGN.md` drop-shadow
/// (`rgba(0, 0, 0, 0.22) 3px 5px 30px`) for app icons and product renders resting on a tile.
@MainActor
public final class AppleProductShadowImageView: NSView {
    private let imageView = NSImageView()

    /// Creates a fixed-size product image view with the signature system product shadow.
    ///
    /// - Parameters:
    ///   - image: Product or app icon `NSImage`.
    ///   - size: Square display dimensions in points.
    /// - Returns: Initialized `AppleProductShadowImageView`.
    /// - Throws: Never.
    /// - Example: `let heroIcon = AppleProductShadowImageView(image: AppIcons.applicationIcon(), size: 84)`
    public init(image: NSImage?, size: CGFloat) {
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        if let layer {
            DesignShadow.applyProductShadow(to: layer, isFlipped: false)
        }

        imageView.image = image
        imageView.imageScaling = .scaleProportionallyUpOrDown
        imageView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(imageView)

        NSLayoutConstraint.activate([
            widthAnchor.constraint(equalToConstant: size),
            heightAnchor.constraint(equalToConstant: size),
            imageView.topAnchor.constraint(equalTo: topAnchor),
            imageView.leadingAnchor.constraint(equalTo: leadingAnchor),
            imageView.trailingAnchor.constraint(equalTo: trailingAnchor),
            imageView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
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
}

/// Minimal pill-shaped progress bar for dark or light tiles (`#252527` track + `#2997ff` fill on dark).
@MainActor
public final class AppleProgressBarView: NSView {
    private let trackColor: NSColor
    private let fillColor: NSColor
    private var progressFraction: Double = 0.0
    private var isIndeterminate: Bool = false
    private var pulsePhase: CGFloat = 0.0
    private var pulseTimer: Timer?

    /// Creates a flat pill progress track.
    ///
    /// - Parameters:
    ///   - onDark: Uses `surfaceTile3` + `primaryOnDark` on dark tiles, or `dividerSoft` + `primary` on light.
    /// - Returns: Initialized `AppleProgressBarView`.
    /// - Throws: Never.
    /// - Example: `let bar = AppleProgressBarView(onDark: true)`
    public init(onDark: Bool = true) {
        self.trackColor = onDark ? DesignColors.surfaceTile3 : DesignColors.dividerSoft
        self.fillColor = onDark ? DesignColors.primaryOnDark : DesignColors.primary
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        wantsLayer = true
        NSLayoutConstraint.activate([
            heightAnchor.constraint(equalToConstant: 6.0),
        ])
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

    /// Updates determinate completion fraction (`0.0...1.0`) and stops indeterminate animation.
    ///
    /// - Parameters:
    ///   - fraction: Clamped completion value in `0.0...1.0`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `progressBar.setDeterminate(fraction: 0.45)`
    public func setDeterminate(fraction: Double) {
        stopAnimation()
        isIndeterminate = false
        progressFraction = max(0.0, min(1.0, fraction))
        needsDisplay = true
    }

    /// Starts smooth ping-pong indeterminate animation.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `progressBar.startIndeterminate()`
    public func startIndeterminate() {
        isIndeterminate = true
        if pulseTimer == nil {
            pulseTimer = Timer.scheduledTimer(withTimeInterval: 1.0 / 30.0, repeats: true) { [weak self] _ in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    self.pulsePhase += 0.025
                    if self.pulsePhase >= 1.0 {
                        self.pulsePhase -= 1.0
                    }
                    self.needsDisplay = true
                }
            }
        }
        needsDisplay = true
    }

    /// Stops any active indeterminate timer cleanly.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `progressBar.stopAnimation()`
    public func stopAnimation() {
        pulseTimer?.invalidate()
        pulseTimer = nil
        isIndeterminate = false
    }

    /// Draws the rounded full-pill progress track and active fill bar.
    ///
    /// - Parameters:
    ///   - dirtyRect: Dirty area requested by AppKit.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func draw(_ dirtyRect: NSRect) {
        let r = DesignRadius.pillRadius(forHeight: bounds.height)
        let trackPath = NSBezierPath(roundedRect: bounds, xRadius: r, yRadius: r)
        trackColor.setFill()
        trackPath.fill()

        if isIndeterminate {
            let segW = max(32.0, bounds.width * 0.30)
            let travel = max(0.0, bounds.width - segW)
            let t = pulsePhase <= 0.5 ? pulsePhase * 2.0 : (1.0 - pulsePhase) * 2.0
            let segRect = NSRect(x: travel * t, y: 0, width: segW, height: bounds.height)
            let segPath = NSBezierPath(roundedRect: segRect, xRadius: r, yRadius: r)
            fillColor.setFill()
            segPath.fill()
        } else if progressFraction > 0.001 {
            let fillW = max(bounds.height, bounds.width * CGFloat(progressFraction))
            let fillRect = NSRect(x: 0, y: 0, width: min(bounds.width, fillW), height: bounds.height)
            let fillPath = NSBezierPath(roundedRect: fillRect, xRadius: r, yRadius: r)
            fillColor.setFill()
            fillPath.fill()
        }
    }
}
