import AppKit
import CoreGraphics
import Foundation
import QuartzCore

/// Action callback bundle connecting `OverlayActionBarView` buttons to the owning `OverlayView`.
@MainActor
struct OverlayActionBarHandlers {
    /// Invoked when a confirm action button (`Edit`, `Copy`, `Stitch+`, or `Save`) is clicked.
    let onConfirm: (OverlayConfirmAction) -> Void
    /// Invoked when the `Cancel` button is clicked.
    let onCancel: () -> Void
}

/// Metadata describing one action item rendered inside `OverlayActionBarView`.
private struct OverlayActionItemSpec {
    let i18nKey: String
    let symbolName: String
    let confirmAction: OverlayConfirmAction?
    let isCancel: Bool
}

/// Frosted full-pill floating HUD toolbar (`floating-sticky-bar` grammar) displayed beneath (or above)
/// a completed rectangular capture selection.
///
/// Follows `DESIGN.md` strictly: `#f5f5f7` at 80% opacity over `NSVisualEffectView` backdrop blur,
/// `1px` soft hairline (`rgba(0, 0, 0, 0.08)`), zero drop-shadow on chrome, concentric full-pill geometry,
/// single Action Blue (`#0066cc`) primary CTA, and `transform: scale(0.95)` active press feedback.
@MainActor
final class OverlayActionBarView: NSView {
    private static let paddingH: CGFloat = 6.0
    private static let paddingV: CGFloat = 6.0
    private static let buttonHeight: CGFloat = 32.0
    private static let buttonGap: CGFloat = 4.0
    private static let dividerGap: CGFloat = 6.0
    private static let dividerWidth: CGFloat = 1.0
    private static let dividerHeight: CGFloat = 18.0
    private static let screenMargin: CGFloat = 8.0
    private static let selectionVerticalGap: CGFloat = 8.0

    private let defaultAction: OverlayConfirmAction
    private let handlers: OverlayActionBarHandlers

    private let backdropView = NSVisualEffectView()
    private let tintSurfaceView = NSView()
    private let borderOverlayView = NSView()
    private let dividerView = NSView()
    private var buttons: [OverlayToolbarButton] = []

    /// Creates a floating capture action toolbar configured with `defaultAction` Action Blue primary styling.
    ///
    /// - Parameters:
    ///   - defaultAction: Primary confirm action highlighted in Action Blue (`#0066cc`).
    ///   - handlers: Confirm and cancel action callbacks.
    /// - Returns: Initialized `OverlayActionBarView` (hidden until a selection gesture completes).
    /// - Throws: Never.
    /// - Example: `let bar = OverlayActionBarView(defaultAction: .edit, handlers: handlers)`
    init(defaultAction: OverlayConfirmAction, handlers: OverlayActionBarHandlers) {
        self.defaultAction = defaultAction
        self.handlers = handlers
        super.init(frame: .zero)
        setupLayersAndControls()
        layoutControls()
        self.isHidden = true
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(defaultAction:handlers:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Uses top-left flipped coordinates matching `OverlayView`.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit layout and drawing.
    override var isFlipped: Bool { true }

    /// Allows clicking toolbar buttons directly on the first click even on secondary displays.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse-down event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Displays the standard arrow cursor over non-button padding/divider regions of the HUD bar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit cursor rect updates.
    override func resetCursorRects() {
        super.resetCursorRects()
        addCursorRect(bounds, cursor: .arrow)
    }

    /// Absorbs mouse-down events on toolbar padding or separator so clicks never leak through to `OverlayView`.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit responder dispatch.
    override func mouseDown(with event: NSEvent) {}

    /// Absorbs mouse-dragged events originating on toolbar padding or separator.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit responder dispatch.
    override func mouseDragged(with event: NSEvent) {}

    /// Absorbs mouse-up events originating on toolbar padding or separator.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit responder dispatch.
    override func mouseUp(with event: NSEvent) {}

    /// Updates internal backdrop, border, divider, and button frames whenever the toolbar bounds change.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit layout pass.
    override func layout() {
        super.layout()
        layoutControls()
    }

    /// Refreshes all button captions from `AppStateManager.shared` in the active `i18n` locale and relayouts.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `actionBar.refreshLocalizedStrings()`
    func refreshLocalizedStrings() {
        for btn in buttons {
            btn.refreshTitle()
        }
        layoutControls()
    }

    /// Computes the exact pixel-aligned frame for the floating toolbar relative to `selection` inside `containerBounds`.
    ///
    /// Right-aligns the toolbar capsule with `selection.maxX`, places it below `selection` when space permits,
    /// flips cleanly above `selection` near the bottom screen edge, and falls back inside the bottom-right
    /// corner of `selection` for full-height captures so it never collides with the top-left dimension pill.
    ///
    /// - Parameters:
    ///   - selection: Completed selection rectangle in `OverlayView` logical coordinates.
    ///   - containerBounds: Owning monitor view bounds in logical coordinates.
    /// - Returns: Positioned and clamped `NSRect` for `OverlayActionBarView`.
    /// - Throws: Never.
    /// - Example: `let frame = actionBar.computeFrame(forSelection: sel, inBounds: bounds)`
    func computeFrame(forSelection selection: NSRect, inBounds containerBounds: NSRect) -> NSRect {
        let barSize = preferredBarSize()
        let margin = Self.screenMargin
        let gap = Self.selectionVerticalGap

        let minX = containerBounds.minX + margin
        let maxX = max(minX, containerBounds.maxX - barSize.width - margin)
        var bx = min(maxX, max(minX, selection.maxX - barSize.width))

        let belowY = selection.maxY + gap
        let aboveY = selection.minY - gap - barSize.height
        let maxY = max(containerBounds.minY + margin, containerBounds.maxY - barSize.height - margin)

        let by: CGFloat
        if belowY + barSize.height <= containerBounds.maxY - margin {
            by = belowY
        } else if aboveY >= containerBounds.minY + margin {
            by = aboveY
        } else {
            bx = min(maxX, max(minX, selection.maxX - barSize.width - margin))
            by = min(maxY, max(containerBounds.minY + margin, selection.maxY - barSize.height - gap))
        }

        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0
        let snappedX = Self.snapToPixel(bx, scale: scale)
        let snappedY = Self.snapToPixel(by, scale: scale)
        return NSRect(origin: NSPoint(x: snappedX, y: snappedY), size: barSize)
    }

    /// Configures the zero-shadow frosted Parchment container, hairline border, divider, and five pill buttons.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupLayersAndControls() {
        wantsLayer = true
        layer?.masksToBounds = false

        backdropView.material = .popover
        backdropView.blendingMode = .withinWindow
        backdropView.state = .active
        backdropView.appearance = NSAppearance(named: .aqua)
        backdropView.wantsLayer = true
        backdropView.layer?.masksToBounds = true
        addSubview(backdropView)

        tintSurfaceView.wantsLayer = true
        tintSurfaceView.layer?.masksToBounds = true
        tintSurfaceView.layer?.backgroundColor = DesignColors.canvasParchmentFrosted.cgColor
        addSubview(tintSurfaceView)

        dividerView.wantsLayer = true
        dividerView.layer?.backgroundColor = DesignColors.hairline.cgColor
        addSubview(dividerView)

        let specs: [OverlayActionItemSpec] = [
            OverlayActionItemSpec(
                i18nKey: "overlay.edit",
                symbolName: "pencil.tip.crop.circle",
                confirmAction: .edit,
                isCancel: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.copy",
                symbolName: "doc.on.doc",
                confirmAction: .copy,
                isCancel: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.stitch_add",
                symbolName: "rectangle.stack.badge.plus",
                confirmAction: .addToStitch,
                isCancel: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.save",
                symbolName: "square.and.arrow.down",
                confirmAction: .save,
                isCancel: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.pin",
                symbolName: "pin",
                confirmAction: .pin,
                isCancel: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.cancel",
                symbolName: "xmark",
                confirmAction: nil,
                isCancel: true
            ),
        ]

        for spec in specs {
            let isPrimary = spec.confirmAction == defaultAction
            let btn = OverlayToolbarButton(
                i18nKey: spec.i18nKey,
                symbolName: spec.symbolName,
                isPrimary: isPrimary,
                isCancel: spec.isCancel
            ) { [weak self] in
                guard let self else { return }
                if let confirm = spec.confirmAction {
                    self.handlers.onConfirm(confirm)
                } else {
                    self.handlers.onCancel()
                }
            }
            buttons.append(btn)
            addSubview(btn)
        }

        borderOverlayView.wantsLayer = true
        borderOverlayView.layer?.masksToBounds = true
        borderOverlayView.layer?.borderWidth = 1.0
        borderOverlayView.layer?.borderColor = DesignColors.hairlineTranslucent.cgColor
        addSubview(borderOverlayView)
    }

    /// Computes the exact outer `NSSize` required to house all pills, symmetric gaps, and the vertical divider.
    ///
    /// - Parameters: None.
    /// - Returns: Exact `NSSize` with zero trailing slack space.
    /// - Throws: Never.
    /// - Example: `let sz = preferredBarSize()`
    private func preferredBarSize() -> NSSize {
        var totalW = Self.paddingH * 2.0
        for (idx, btn) in buttons.enumerated() {
            totalW += btn.preferredWidth()
            if idx + 1 < buttons.count {
                if idx == buttons.count - 2 {
                    totalW += Self.dividerGap * 2.0 + Self.dividerWidth
                } else {
                    totalW += Self.buttonGap
                }
            }
        }
        let totalH = Self.paddingV * 2.0 + Self.buttonHeight
        return NSSize(width: ceil(totalW), height: totalH)
    }

    /// Positions the concentric full-pill backdrop, border ring, vertical divider, and every pill button.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `layoutControls()`
    private func layoutControls() {
        let size = bounds.width > 0 && bounds.height > 0 ? bounds.size : preferredBarSize()
        let fullRect = NSRect(origin: .zero, size: size)
        let outerRadius = DesignRadius.pillRadius(forHeight: size.height)

        backdropView.frame = fullRect
        backdropView.layer?.cornerRadius = outerRadius
        tintSurfaceView.frame = fullRect
        tintSurfaceView.layer?.cornerRadius = outerRadius
        borderOverlayView.frame = fullRect
        borderOverlayView.layer?.cornerRadius = outerRadius

        var cursorX = Self.paddingH
        let buttonY = (size.height - Self.buttonHeight) * 0.5

        for (idx, btn) in buttons.enumerated() {
            let bw = btn.preferredWidth()
            btn.frame = NSRect(x: cursorX, y: buttonY, width: bw, height: Self.buttonHeight)
            cursorX += bw

            if idx == buttons.count - 2 {
                cursorX += Self.dividerGap
                let divY = (size.height - Self.dividerHeight) * 0.5
                dividerView.frame = NSRect(
                    x: cursorX,
                    y: divY,
                    width: Self.dividerWidth,
                    height: Self.dividerHeight
                )
                cursorX += Self.dividerWidth + Self.dividerGap
            } else if idx + 1 < buttons.count {
                cursorX += Self.buttonGap
            }
        }
    }

    /// Rounds a logical coordinate to the nearest physical backing pixel boundary.
    ///
    /// - Parameters:
    ///   - value: Logical coordinate in points.
    ///   - scale: Display backing scale factor (`>= 1.0`).
    /// - Returns: Pixel-aligned logical coordinate.
    /// - Throws: Never.
    /// - Example: `let px = OverlayActionBarView.snapToPixel(12.3, scale: 2.0)`
    fileprivate static func snapToPixel(_ value: CGFloat, scale: CGFloat) -> CGFloat {
        let s = max(1.0, scale)
        return (value * s).rounded() / s
    }
}

/// Custom-drawn full-pill button inside `OverlayActionBarView` with `DESIGN.md` colors,
/// SF Pro Text typography (strict `400 / 600` weight ladder), and `transform: scale(0.95)` press feedback.
@MainActor
private final class OverlayToolbarButton: NSControl {
    private static let horizontalPadding: CGFloat = 13.0
    private static let iconTitleGap: CGFloat = 5.0
    private static let maxIconDimension: CGFloat = 14.0
    private static let minPillWidth: CGFloat = 68.0

    private let i18nKey: String
    private let symbolName: String
    private let isPrimary: Bool
    private let isCancel: Bool
    private let onActivate: () -> Void

    private var titleText: String
    private let textStyle: DesignTextStyle
    private let symbolImage: NSImage?
    private var isPressed: Bool = false
    private var isKeyboardFocused: Bool = false

    /// Creates a custom-drawn floating toolbar pill button conforming to `DESIGN.md`.
    ///
    /// - Parameters:
    ///   - i18nKey: Translation key for the button caption (e.g. `"overlay.edit"`).
    ///   - symbolName: macOS SF Symbol identifier.
    ///   - isPrimary: Renders as `button-primary` (`#0066cc` Action Blue) when `true`.
    ///   - isCancel: Renders as quiet dark-ink / muted utility dismiss pill when `true`.
    ///   - onActivate: Closure invoked when clicked and released inside bounds.
    /// - Returns: Initialized `OverlayToolbarButton`.
    /// - Throws: Never.
    /// - Example: `OverlayToolbarButton(i18nKey: "overlay.copy", symbolName: "doc.on.doc", isPrimary: false, isCancel: false) { ... }`
    init(
        i18nKey: String,
        symbolName: String,
        isPrimary: Bool,
        isCancel: Bool,
        onActivate: @escaping () -> Void
    ) {
        self.i18nKey = i18nKey
        self.symbolName = symbolName
        self.isPrimary = isPrimary
        self.isCancel = isCancel
        self.onActivate = onActivate
        self.titleText = L.tr(i18nKey)
        self.textStyle = isPrimary ? .captionStrong : .buttonUtility

        if let baseSym = NSImage(systemSymbolName: symbolName, accessibilityDescription: self.titleText) {
            let cfg = NSImage.SymbolConfiguration(pointSize: 12.5, weight: self.textStyle.weight)
            self.symbolImage = baseSym.withSymbolConfiguration(cfg)
        } else {
            self.symbolImage = nil
        }

        super.init(frame: .zero)
        self.wantsLayer = true
        self.layer?.masksToBounds = false
        self.setAccessibilityRole(.button)
        self.setAccessibilityLabel(self.titleText)
        self.refreshToolTip()
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(symbolName:title:...)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Uses top-left flipped coordinates so icon and text centering math aligns with `OverlayActionBarView`.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var isFlipped: Bool { true }

    /// Forces AppKit to invoke `draw(_:)` for crisp CoreGraphics text and symbol rendering.
    ///
    /// - Parameters: None.
    /// - Returns: Always `false`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var wantsUpdateLayer: Bool { false }

    /// Allows single-click activation even when the hosting overlay window was not previously key.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse-down event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Participates in keyboard Tab focus traversal.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit key-view loop.
    override var acceptsFirstResponder: Bool { true }

    /// Displays `2px #0071e3` keyboard focus ring on focus acquisition.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if focus was accepted.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func becomeFirstResponder() -> Bool {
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
    override func resignFirstResponder() -> Bool {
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
    override func keyDown(with event: NSEvent) {
        if event.keyCode == 49 || event.keyCode == 36 {
            applyApplePressScale(to: self, pressed: true)
            onActivate()
            applyApplePressScale(to: self, pressed: false)
            return
        }
        super.keyDown(with: event)
    }

    /// Shows the macOS pointing-hand cursor over clickable toolbar buttons.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func resetCursorRects() {
        super.resetCursorRects()
        addCursorRect(bounds, cursor: .pointingHand)
    }

    /// Refreshes the localized caption and accessibility label from `L.tr(i18nKey)`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `button.refreshTitle()`
    func refreshTitle() {
        titleText = L.tr(i18nKey)
        setAccessibilityLabel(titleText)
        refreshToolTip()
        needsDisplay = true
    }

    /// Updates hover tooltip on Copy and Save buttons to show current default quality and `⌥` override hint.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshToolTip()`
    private func refreshToolTip() {
        if i18nKey == "overlay.copy" {
            toolTip = AppStateManager.shared.copyTooltipText()
        } else if i18nKey == "overlay.save" {
            toolTip = AppStateManager.shared.saveTooltipText()
        } else {
            toolTip = nil
        }
    }

    /// Computes the exact preferred pill width with symmetric left/right padding around `[icon + gap + label]`.
    ///
    /// - Parameters: None.
    /// - Returns: Whole-point pill width (`>= minPillWidth`).
    /// - Throws: Never.
    /// - Example: `let w = button.preferredWidth()`
    func preferredWidth() -> CGFloat {
        let iconSize = fittedIconSize()
        let textSize = measuredTitleSize()
        let contentWidth = (iconSize.width > 0 ? iconSize.width + Self.iconTitleGap : 0) + textSize.width
        return max(Self.minPillWidth, ceil(contentWidth + Self.horizontalPadding * 2.0))
    }

    /// Enters `transform: scale(0.95)` tactile pressed state on mouse down.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        isPressed = true
        applyApplePressScale(to: self, pressed: true)
        needsDisplay = true
    }

    /// Tracks whether the pointer remains inside `bounds` during a click-hold drag.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        if isPressed != inside {
            isPressed = inside
            applyApplePressScale(to: self, pressed: inside)
            needsDisplay = true
        }
    }

    /// Restores identity scale and fires `onActivate` if released inside `bounds`.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        let shouldTrigger = isPressed && inside
        isPressed = false
        applyApplePressScale(to: self, pressed: false)
        needsDisplay = true
        if shouldTrigger {
            onActivate()
        }
    }

    /// Supports VoiceOver keyboard/accessibility press activation.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Invoked by macOS Accessibility.
    override func accessibilityPerformPress() -> Bool {
        onActivate()
        return true
    }

    /// Renders the concentric full-pill surface, monochrome-tinted SF Symbol, and centered localized title.
    ///
    /// - Parameters:
    ///   - dirtyRect: Region marked for redraw.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit display cycle.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let (bgColor, borderColor, fgColor) = resolvedColors()
        let radius = DesignRadius.pillRadius(forHeight: bounds.height)

        if bgColor.alphaComponent > 0.001 {
            let pillPath = NSBezierPath(roundedRect: bounds, xRadius: radius, yRadius: radius)
            bgColor.setFill()
            pillPath.fill()
        }
        if let border = borderColor {
            let insetRect = bounds.insetBy(dx: 1.5, dy: 1.5)
            let borderPath = NSBezierPath(roundedRect: insetRect, xRadius: radius, yRadius: radius)
            border.setStroke()
            borderPath.lineWidth = 3.0
            borderPath.stroke()
        }
        if isKeyboardFocused {
            let focusRect = bounds.insetBy(dx: 1.0, dy: 1.0)
            let focusPath = NSBezierPath(roundedRect: focusRect, xRadius: radius, yRadius: radius)
            DesignColors.primaryFocus.setStroke()
            focusPath.lineWidth = 2.0
            focusPath.stroke()
        }

        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0
        let iconSize = fittedIconSize()
        let attrStr = NSAttributedString(
            string: titleText,
            attributes: textStyle.attributes(color: fgColor, alignment: .center, lineBreakMode: .byClipping)
        )
        let textSize = attrStr.size()
        let hasIcon = symbolImage != nil && iconSize.width > 0
        let totalContentW = (hasIcon ? iconSize.width + Self.iconTitleGap : 0) + textSize.width
        let startX = OverlayActionBarView.snapToPixel((bounds.width - totalContentW) * 0.5, scale: scale)

        var textX = startX
        if hasIcon, let sym = symbolImage {
            let iconY = OverlayActionBarView.snapToPixel((bounds.height - iconSize.height) * 0.5, scale: scale)
            let iconRect = NSRect(x: startX, y: iconY, width: iconSize.width, height: iconSize.height)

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
            ctx.setFillColor(fgColor.cgColor)
            ctx.fill(iconRect.insetBy(dx: -1, dy: -1))
            ctx.endTransparencyLayer()
            ctx.restoreGState()

            textX = OverlayActionBarView.snapToPixel(startX + iconSize.width + Self.iconTitleGap, scale: scale)
        }

        let textY = OverlayActionBarView.snapToPixel((bounds.height - textSize.height) * 0.5, scale: scale)
        attrStr.draw(at: NSPoint(x: textX, y: textY))
    }

    /// Computes aspect-preserving draw dimensions for `symbolImage` bounded to `maxIconDimension`.
    ///
    /// - Parameters: None.
    /// - Returns: Scaled `NSSize` (`.zero` if symbol is unavailable).
    /// - Throws: Never.
    /// - Example: `let iconSz = fittedIconSize()`
    private func fittedIconSize() -> NSSize {
        guard let sym = symbolImage, sym.size.width > 0, sym.size.height > 0 else {
            return .zero
        }
        let ratio = min(
            1.0,
            min(Self.maxIconDimension / sym.size.width, Self.maxIconDimension / sym.size.height)
        )
        return NSSize(width: sym.size.width * ratio, height: sym.size.height * ratio)
    }

    /// Measures the single-line typographic bounding size of `titleText` using `textStyle`.
    ///
    /// - Parameters: None.
    /// - Returns: Measured `NSSize`.
    /// - Throws: Never.
    /// - Example: `let textSz = measuredTitleSize()`
    private func measuredTitleSize() -> NSSize {
        let attrs = textStyle.attributes(color: DesignColors.ink, alignment: .center, lineBreakMode: .byClipping)
        return NSAttributedString(string: titleText, attributes: attrs).size()
    }

    /// Resolves `(backgroundColor, borderColor, foregroundColor)` strictly from `DesignColors`.
    ///
    /// - Parameters: None.
    /// - Returns: Tuple of `(pillBackground, optionalBorder, contentForeground)`.
    /// - Throws: Never.
    /// - Example: `let (bg, border, fg) = resolvedColors()`
    private func resolvedColors() -> (NSColor, NSColor?, NSColor) {
        if isPrimary {
            return (DesignColors.primary, nil, DesignColors.onPrimary)
        }
        if isCancel {
            return (.clear, nil, DesignColors.inkMuted80)
        }
        return (DesignColors.surfacePearl, DesignColors.dividerSoft, DesignColors.ink)
    }
}
