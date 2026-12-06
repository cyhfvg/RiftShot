import AppKit
import Foundation
import QuartzCore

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
