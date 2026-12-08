import AppKit
import Foundation

/// Companion borderless floating titlebar window that auto-shows on hover and stays clickable even during Click-Through.
@MainActor
final class PinTitlebarWindow: NSPanel {
    private let barView = PinTitlebarView()

    /// Creates the non-activating floating `DESIGN.md` Parchment hover titlebar window.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `PinTitlebarWindow`.
    /// - Throws: Never.
    /// - Example: `let bar = PinTitlebarWindow()`
    init() {
        super.init(
            contentRect: NSRect(x: 0, y: 0, width: 180, height: PinWindow.titlebarHeight),
            styleMask: [.borderless, .nonactivatingPanel],
            backing: .buffered,
            defer: false
        )
        isReleasedWhenClosed = false
        isFloatingPanel = true
        becomesKeyOnlyIfNeeded = true
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        ignoresMouseEvents = false
        level = NSWindow.Level(rawValue: NSWindow.Level.floating.rawValue + 1)
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        contentView = barView
    }

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    /// Connects drag, right-click, scroll-zoom, and close callbacks to `owner`.
    ///
    /// - Parameters:
    ///   - owner: Owning `PinWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `titlebarWindow.bind(to: pinWindow)`
    func bind(to owner: PinWindow) {
        barView.owner = owner
    }

    /// Detaches the `PinWindow` reference prior to closing.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `titlebarWindow.unbind()`
    func unbind() {
        barView.owner = nil
    }

    /// Updates the displayed caption and click-through accent state on `barView`.
    ///
    /// - Parameters:
    ///   - text: Localized titlebar caption.
    ///   - clickThroughActive: Whether Click-Through is active on the owning Pin.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `titlebarWindow.updateTitle("Pinned Screenshot", clickThroughActive: false)`
    func updateTitle(_ text: String, clickThroughActive: Bool) {
        barView.updateTitle(text, clickThroughActive: clickThroughActive)
    }
}

/// `DESIGN.md`-compliant Parchment (`#f5f5f7`) auto-hiding Pin titlebar hosting a drag grip, title, right-click menu, and `×` close pill.
@MainActor
final class PinTitlebarView: NSView {
    weak var owner: PinWindow?

    private var caption: String = ""
    private var clickThroughActive: Bool = false
    private var closePressed: Bool = false

    /// Initializes the hover titlebar view.
    ///
    /// - Parameters:
    ///   - frameRect: Initial frame rectangle.
    /// - Returns: Initialized `PinTitlebarView`.
    /// - Throws: Never.
    /// - Example: `let view = PinTitlebarView()`
    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(frame:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Accepts immediate click/drag/right-click interaction without requiring prior app activation.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse event.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override func acceptsFirstMouse(for event: NSEvent?) -> Bool { true }

    /// Updates the displayed caption and redraws the bar.
    ///
    /// - Parameters:
    ///   - text: Localized titlebar caption.
    ///   - clickThroughActive: Whether Click-Through is currently enabled.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `barView.updateTitle("Pinned Screenshot", clickThroughActive: true)`
    func updateTitle(_ text: String, clickThroughActive: Bool) {
        self.caption = text
        self.clickThroughActive = clickThroughActive
        needsDisplay = true
    }

    /// Computes the circular `×` close button rect on the trailing edge of the titlebar.
    ///
    /// - Parameters: None.
    /// - Returns: Close button hit/draw rectangle in view coordinates.
    /// - Throws: Never.
    /// - Example: `let rc = closeButtonRect()`
    private func closeButtonRect() -> NSRect {
        let size: CGFloat = 18.0
        return NSRect(
            x: max(4.0, bounds.maxX - size - 6.0),
            y: (bounds.height - size) * 0.5,
            width: size,
            height: size
        )
    }

    /// Draws the flat frosted Parchment bar (`#f5f5f7`), `1px #e0e0e0` hairline, 6-dot grip, caption, and `×` close button.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw rectangle.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        ctx.saveGState()

        let bgRect = bounds.insetBy(dx: 0.5, dy: 0.5)
        let path = CGPath(
            roundedRect: bgRect,
            cornerWidth: DesignRadius.sm,
            cornerHeight: DesignRadius.sm,
            transform: nil
        )
        ctx.addPath(path)
        ctx.setFillColor(DesignColors.canvasParchment.withAlphaComponent(0.94).cgColor)
        ctx.fillPath()

        ctx.addPath(path)
        ctx.setStrokeColor(DesignColors.hairline.cgColor)
        ctx.setLineWidth(1.0)
        ctx.strokePath()

        // Subtle 6-dot drag grip on leading edge
        ctx.setFillColor(DesignColors.inkMuted48.cgColor)
        let dotDiameter: CGFloat = 2.5
        let startX: CGFloat = 10.0
        let centerY = bounds.midY
        for col in 0..<2 {
            for row in -1...1 {
                let dx = startX + CGFloat(col) * 4.5
                let dy = centerY + CGFloat(row) * 4.5 - dotDiameter * 0.5
                ctx.fillEllipse(in: CGRect(x: dx, y: dy, width: dotDiameter, height: dotDiameter))
            }
        }

        let closeRect = closeButtonRect()
        let drawClose = closePressed ? closeRect.insetBy(dx: 0.8, dy: 0.8) : closeRect
        ctx.setFillColor(
            (closePressed ? DesignColors.surfaceChipTranslucent : DesignColors.dividerSoft).cgColor
        )
        ctx.fillEllipse(in: drawClose)

        // Crisp `×` glyph inside `drawClose`
        let crossHalf: CGFloat = 3.6
        let cx = drawClose.midX
        let cy = drawClose.midY
        ctx.setStrokeColor(DesignColors.inkMuted80.cgColor)
        ctx.setLineWidth(1.3)
        ctx.setLineCap(.round)
        ctx.strokeLineSegments(between: [
            CGPoint(x: cx - crossHalf, y: cy - crossHalf),
            CGPoint(x: cx + crossHalf, y: cy + crossHalf),
            CGPoint(x: cx - crossHalf, y: cy + crossHalf),
            CGPoint(x: cx + crossHalf, y: cy - crossHalf),
        ])
        ctx.restoreGState()

        // Title label between grip and close button
        let textLeft: CGFloat = 23.0
        let textRight = max(textLeft + 10.0, closeRect.minX - 6.0)
        let titleColor = clickThroughActive ? DesignColors.ink : DesignColors.inkMuted80
        let attr = DesignTextStyle.navLink.attributed(
            caption,
            color: titleColor,
            alignment: .left,
            lineBreakMode: .byTruncatingTail
        )
        let textSize = attr.size()
        let textRect = NSRect(
            x: textLeft,
            y: ((bounds.height - textSize.height) * 0.5).rounded(),
            width: textRight - textLeft,
            height: ceil(textSize.height)
        )
        attr.draw(in: textRect)
    }

    /// Starts either a `×` button press or an interactive Pin window drag on left mouse down.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDown(with event: NSEvent) {
        let local = convert(event.locationInWindow, from: nil)
        if closeButtonRect().insetBy(dx: -2, dy: -2).contains(local) {
            closePressed = true
            needsDisplay = true
            return
        }
        if event.clickCount == 2 {
            owner?.toggleFold()
            return
        }
        owner?.beginInteractiveMove()
    }

    /// Updates `×` button press state or moves the owning `PinWindow` during left drag.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-dragged event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseDragged(with event: NSEvent) {
        if closePressed {
            return
        }
        owner?.continueInteractiveMove()
    }

    /// Completes `×` close click or finishes dragging the owning `PinWindow`.
    ///
    /// - Parameters:
    ///   - event: AppKit mouse-up event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func mouseUp(with event: NSEvent) {
        if closePressed {
            let local = convert(event.locationInWindow, from: nil)
            let hitClose = closeButtonRect().insetBy(dx: -3, dy: -3).contains(local)
            closePressed = false
            needsDisplay = true
            if hitClose {
                let targetOwner = owner
                DispatchQueue.main.async {
                    targetOwner?.close()
                }
            }
            return
        }
        owner?.endInteractiveMove()
    }

    /// Opens the full Pin context menu on right-click — accessible even while Click-Through is active on the Pin body.
    ///
    /// - Parameters:
    ///   - event: AppKit right-mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func rightMouseDown(with event: NSEvent) {
        owner?.presentContextMenu(with: event, in: self)
    }

    /// Forwards scroll-wheel zoom gestures from the hover titlebar to the owning `PinWindow`.
    ///
    /// - Parameters:
    ///   - event: AppKit scroll-wheel event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func scrollWheel(with event: NSEvent) {
        owner?.scrollWheel(with: event)
    }
}
