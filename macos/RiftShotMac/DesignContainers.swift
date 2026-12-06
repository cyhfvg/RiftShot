import AppKit
import Foundation
import QuartzCore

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
