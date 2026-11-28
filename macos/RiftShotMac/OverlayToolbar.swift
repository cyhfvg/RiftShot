import AppKit
import CoreGraphics
import Foundation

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
    let isDestructive: Bool
}

/// Frosted floating HUD toolbar displayed beneath (or above) a completed rectangular capture selection.
///
/// Uses deterministic pixel-aligned button sizing and layout instead of Auto Layout gravity areas so
/// icons, localized labels, separators, and outer margins remain symmetrically aligned across all locales
/// and Retina scale factors.
@MainActor
final class OverlayActionBarView: NSView {
    private static let cornerRadius: CGFloat = 10.0
    private static let paddingH: CGFloat = 6.0
    private static let paddingV: CGFloat = 5.0
    private static let buttonHeight: CGFloat = 28.0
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

    /// Creates a floating capture action toolbar configured with `defaultAction` primary styling.
    ///
    /// - Parameters:
    ///   - defaultAction: Primary confirm action highlighted in accent blue.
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

    /// Displays the standard arrow cursor over non-button padding/divider regions of the HUD card.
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
        updateShadowGeometry()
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
    /// Right-aligns the toolbar card with `selection.maxX`, places it below `selection` when space permits,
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
            // Full-height selection: anchor inside bottom-right near cursor and away from top-left size badge.
            bx = min(maxX, max(minX, selection.maxX - barSize.width - margin))
            by = min(maxY, max(containerBounds.minY + margin, selection.maxY - barSize.height - gap))
        }

        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0
        let snappedX = Self.snapToPixel(bx, scale: scale)
        let snappedY = Self.snapToPixel(by, scale: scale)
        return NSRect(origin: NSPoint(x: snappedX, y: snappedY), size: barSize)
    }

    /// Configures the shadow-casting outer container, clipped frosted `NSVisualEffectView`, hairline border,
    /// separator line, and five localized `OverlayToolbarButton` controls.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupLayersAndControls() {
        wantsLayer = true
        layer?.masksToBounds = false
        layer?.shadowColor = NSColor.black.cgColor
        layer?.shadowOpacity = 0.22
        layer?.shadowRadius = 10.0
        updateShadowGeometry()

        backdropView.material = .popover
        backdropView.blendingMode = .withinWindow
        backdropView.state = .active
        backdropView.appearance = NSAppearance(named: .aqua)
        backdropView.wantsLayer = true
        backdropView.layer?.cornerRadius = Self.cornerRadius
        backdropView.layer?.masksToBounds = true
        addSubview(backdropView)

        tintSurfaceView.wantsLayer = true
        tintSurfaceView.layer?.cornerRadius = Self.cornerRadius
        tintSurfaceView.layer?.masksToBounds = true
        tintSurfaceView.layer?.backgroundColor = NSColor(
            srgbRed: 0.97, green: 0.98, blue: 0.99, alpha: 0.92
        ).cgColor
        addSubview(tintSurfaceView)

        dividerView.wantsLayer = true
        dividerView.layer?.backgroundColor = NSColor(srgbRed: 0.08, green: 0.12, blue: 0.18, alpha: 0.14).cgColor
        addSubview(dividerView)

        let specs: [OverlayActionItemSpec] = [
            OverlayActionItemSpec(
                i18nKey: "overlay.edit",
                symbolName: "pencil.tip.crop.circle",
                confirmAction: .edit,
                isDestructive: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.copy",
                symbolName: "doc.on.doc",
                confirmAction: .copy,
                isDestructive: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.stitch_add",
                symbolName: "rectangle.stack.badge.plus",
                confirmAction: .addToStitch,
                isDestructive: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.save",
                symbolName: "square.and.arrow.down",
                confirmAction: .save,
                isDestructive: false
            ),
            OverlayActionItemSpec(
                i18nKey: "overlay.cancel",
                symbolName: "xmark",
                confirmAction: nil,
                isDestructive: true
            ),
        ]

        for spec in specs {
            let isPrimary = spec.confirmAction == defaultAction
            let btn = OverlayToolbarButton(
                i18nKey: spec.i18nKey,
                symbolName: spec.symbolName,
                isPrimary: isPrimary,
                isDestructive: spec.isDestructive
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
        borderOverlayView.layer?.cornerRadius = Self.cornerRadius
        borderOverlayView.layer?.masksToBounds = true
        borderOverlayView.layer?.borderWidth = 1.0
        borderOverlayView.layer?.borderColor = NSColor(
            srgbRed: 0.74, green: 0.79, blue: 0.86, alpha: 0.85
        ).cgColor
        addSubview(borderOverlayView)
    }

    /// Keeps the elevation drop shadow pointing downward regardless of layer geometry flip state.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateShadowGeometry()`
    private func updateShadowGeometry() {
        guard let layer else { return }
        let downY: CGFloat = layer.isGeometryFlipped ? 3.0 : -3.0
        layer.shadowOffset = NSSize(width: 0, height: downY)
        if bounds.width > 0 && bounds.height > 0 {
            layer.shadowPath = CGPath(
                roundedRect: bounds,
                cornerWidth: Self.cornerRadius,
                cornerHeight: Self.cornerRadius,
                transform: nil
            )
        }
    }

    /// Computes the exact outer `NSSize` required to house all buttons, symmetric gaps, and the vertical divider.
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

    /// Positions the clipped backdrop, border ring, vertical divider, and every `OverlayToolbarButton` deterministically.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `layoutControls()`
    private func layoutControls() {
        let size = bounds.width > 0 && bounds.height > 0 ? bounds.size : preferredBarSize()
        let fullRect = NSRect(origin: .zero, size: size)
        backdropView.frame = fullRect
        tintSurfaceView.frame = fullRect
        borderOverlayView.frame = fullRect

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

/// Custom-drawn rounded pill button with optically centered SF Symbol icon and localized caption.
///
/// Renders directly in `draw(_:)` without `NSButtonCell` bezel/title-rect heuristics so every button
/// maintains identical vertical alignment and symmetric horizontal padding.
@MainActor
private final class OverlayToolbarButton: NSControl {
    private static let pillCornerRadius: CGFloat = 7.0
    private static let horizontalPadding: CGFloat = 11.0
    private static let iconTitleGap: CGFloat = 5.0
    private static let maxIconDimension: CGFloat = 14.5
    private static let minPillWidth: CGFloat = 64.0

    private let i18nKey: String
    private let symbolName: String
    private let isPrimary: Bool
    private let isDestructive: Bool
    private let onActivate: () -> Void

    private var titleText: String
    private let labelFont: NSFont
    private let symbolImage: NSImage?

    private var isHovered: Bool = false
    private var isPressed: Bool = false
    private var hoverTrackingArea: NSTrackingArea?

    /// Creates a custom-drawn floating toolbar pill button.
    ///
    /// - Parameters:
    ///   - i18nKey: Translation key for the button caption (e.g. `"overlay.edit"`).
    ///   - symbolName: macOS SF Symbol identifier.
    ///   - isPrimary: Highlights the button with system accent blue when `true`.
    ///   - isDestructive: Applies subtle red destructive hover/press styling when `true`.
    ///   - onActivate: Closure invoked when clicked and released inside bounds.
    /// - Returns: Initialized `OverlayToolbarButton`.
    /// - Throws: Never.
    /// - Example: `OverlayToolbarButton(i18nKey: "overlay.copy", symbolName: "doc.on.doc", isPrimary: false, isDestructive: false) { ... }`
    init(
        i18nKey: String,
        symbolName: String,
        isPrimary: Bool,
        isDestructive: Bool,
        onActivate: @escaping () -> Void
    ) {
        self.i18nKey = i18nKey
        self.symbolName = symbolName
        self.isPrimary = isPrimary
        self.isDestructive = isDestructive
        self.onActivate = onActivate
        self.titleText = L.tr(i18nKey)
        self.labelFont = NSFont.systemFont(ofSize: 12, weight: isPrimary ? .semibold : .medium)

        if let baseSym = NSImage(systemSymbolName: symbolName, accessibilityDescription: self.titleText) {
            let cfg = NSImage.SymbolConfiguration(pointSize: 12, weight: isPrimary ? .semibold : .medium)
            self.symbolImage = baseSym.withSymbolConfiguration(cfg)
        } else {
            self.symbolImage = nil
        }

        super.init(frame: .zero)
        self.wantsLayer = true
        self.setAccessibilityRole(.button)
        self.setAccessibilityLabel(self.titleText)
    }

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

    /// Forces AppKit to invoke `draw(_:)` rather than `updateLayer()` for crisp CoreGraphics text and symbol rendering.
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
        needsDisplay = true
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

    /// Updates hover tracking area and synchronizes hover state if the cursor is already inside `bounds`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit when frame changes.
    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let existing = hoverTrackingArea {
            removeTrackingArea(existing)
        }
        let area = NSTrackingArea(
            rect: bounds,
            options: [.activeAlways, .mouseEnteredAndExited, .inVisibleRect],
            owner: self,
            userInfo: nil
        )
        addTrackingArea(area)
        hoverTrackingArea = area

        if let win = window {
            let localPt = convert(win.mouseLocationOutsideOfEventStream, from: nil)
            let nowHovered = bounds.contains(localPt)
            if isHovered != nowHovered {
                isHovered = nowHovered
                needsDisplay = true
            }
        }
    }

    /// Highlights the pill background when the pointer enters the button.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-entered event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseEntered(with event: NSEvent) {
        isHovered = true
        needsDisplay = true
    }

    /// Restores resting pill styling when the pointer exits the button.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-exited event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseExited(with event: NSEvent) {
        isHovered = false
        needsDisplay = true
    }

    /// Enters tactile pressed state when the left mouse button goes down inside the button.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        isPressed = true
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
            needsDisplay = true
        }
    }

    /// Fires `onActivate` if the mouse button is released inside `bounds`.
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
        isHovered = inside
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

    /// Renders the anti-aliased pill background, monochrome-tinted SF Symbol, and centered localized title.
    ///
    /// - Parameters:
    ///   - dirtyRect: Region marked for redraw.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit display cycle.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let (bgColor, fgColor) = resolvedColors()

        if bgColor.alphaComponent > 0.001 {
            let pillPath = NSBezierPath(
                roundedRect: bounds,
                xRadius: Self.pillCornerRadius,
                yRadius: Self.pillCornerRadius
            )
            bgColor.setFill()
            pillPath.fill()
        }

        let scale = window?.backingScaleFactor ?? NSScreen.main?.backingScaleFactor ?? 2.0
        let iconSize = fittedIconSize()
        let textSize = measuredTitleSize()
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
        let attrs: [NSAttributedString.Key: Any] = [
            .font: labelFont,
            .foregroundColor: fgColor,
        ]
        (titleText as NSString).draw(at: NSPoint(x: textX, y: textY), withAttributes: attrs)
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

    /// Measures the single-line typographic bounding size of `titleText` using `labelFont`.
    ///
    /// - Parameters: None.
    /// - Returns: Measured `NSSize`.
    /// - Throws: Never.
    /// - Example: `let textSz = measuredTitleSize()`
    private func measuredTitleSize() -> NSSize {
        (titleText as NSString).size(withAttributes: [.font: labelFont])
    }

    /// Resolves `(backgroundColor, foregroundColor)` for resting, hovered, and pressed visual states.
    ///
    /// - Parameters: None.
    /// - Returns: Tuple of `(pillBackground, contentForeground)`.
    /// - Throws: Never.
    /// - Example: `let (bg, fg) = resolvedColors()`
    private func resolvedColors() -> (NSColor, NSColor) {
        if isPrimary {
            let bg: NSColor
            if isPressed {
                bg = NSColor(srgbRed: 0.03, green: 0.38, blue: 0.82, alpha: 1.0)
            } else if isHovered {
                bg = NSColor(srgbRed: 0.05, green: 0.45, blue: 0.93, alpha: 1.0)
            } else {
                bg = NSColor(srgbRed: 0.08, green: 0.50, blue: 0.98, alpha: 1.0)
            }
            return (bg, .white)
        }

        if isDestructive {
            if isPressed {
                return (
                    NSColor(srgbRed: 0.90, green: 0.20, blue: 0.18, alpha: 0.24),
                    NSColor(srgbRed: 0.72, green: 0.10, blue: 0.10, alpha: 1.0)
                )
            }
            if isHovered {
                return (
                    NSColor(srgbRed: 0.92, green: 0.24, blue: 0.22, alpha: 0.15),
                    NSColor(srgbRed: 0.80, green: 0.14, blue: 0.14, alpha: 1.0)
                )
            }
            return (
                .clear,
                NSColor(srgbRed: 0.28, green: 0.31, blue: 0.36, alpha: 1.0)
            )
        }

        let fg = NSColor(srgbRed: 0.13, green: 0.15, blue: 0.20, alpha: 1.0)
        if isPressed {
            return (NSColor(srgbRed: 0.06, green: 0.08, blue: 0.12, alpha: 0.14), fg)
        }
        if isHovered {
            return (NSColor(srgbRed: 0.06, green: 0.08, blue: 0.12, alpha: 0.08), fg)
        }
        return (.clear, fg)
    }
}
