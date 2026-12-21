import AppKit
import CoreGraphics
import Foundation

/// Visual background treatment shared by `Text` and `Callout` annotations (`riftshot-core` `TextBoxStyle`).
///
/// Phase 1 of FEAT-03 only renders the `LightCard` variant for `Callout`; the other variants exist so the
/// inline editor can grow into them without another type churn.
public enum TextBoxStyleBridge: String, Sendable {
    /// Transparent background with a subtle high-contrast text halo.
    case transparentHalo
    /// Solid accent pill with high-contrast foreground text.
    case solidPill
    /// Crisp `#FFFFFF` card with a `1px` hairline border.
    case lightCard

    /// Returns the bubble body corner radius in pixels used when rasterizing this style.
    ///
    /// - Parameters: None.
    /// - Returns: Corner radius in image pixels (`4` for transparent halo, `8` for the light card).
    /// - Throws: Never.
    /// - Example: `TextBoxStyleBridge.lightCard.cornerRadius` -> `8.0`
    public var cornerRadius: CGFloat {
        switch self {
        case .transparentHalo: return 4.0
        case .solidPill, .lightCard: return 8.0
        }
    }
}

/// Result handed back to `EditorView` when the inline editor is dismissed.
public struct InlineTextEditorResult: Sendable {
    /// Trimmed non-empty text the user typed, or `nil` when dismissed without committing.
    public let text: String?
    /// Font family chosen in the editor (`nil` for System Default).
    public let fontFamily: String?
    /// Font size in pixels/points.
    public let fontSize: Float
}

/// Transparent, borderless, multi-line `NSTextView` mounted as a subview of the editor canvas so text is
/// typed exactly where the burned glyphs will land (FEAT-03 Phase 1 inline WYSIWYG editor).
///
/// Esc cancels, `⌘+Enter` commits, a click outside the overlay commits, and plain `Enter` inserts a
/// newline. Empty text commits nothing.
@MainActor
public final class InlineTextEditorOverlay: NSView, NSTextViewDelegate {
    /// Annotation padding in points shared with `riftshot-core` (`padding: 6` on Text/Callout).
    static let annotationPadding: CGFloat = 6.0
    /// Minimum editable width so a click without a drag still gives a usable line box.
    static let minimumWidth: CGFloat = 160.0
    /// Height growth step when the user types past the first line.
    static let lineGrowthStep: CGFloat = 24.0

    /// Commits with non-empty text.
    public var onCommit: ((InlineTextEditorResult) -> Void)?
    /// Cancels (Esc or empty text committed).
    public var onCancel: (() -> Void)?

    private let textView = NSTextView()
    private var isCommitted = false
    private var fontFamily: String?
    private var fontSize: CGFloat
    private let style: TextBoxStyleBridge
    private var minimumHeight: CGFloat = InlineTextEditorOverlay.lineGrowthStep + InlineTextEditorOverlay.annotationPadding * 2
    private nonisolated(unsafe) var mouseDownMonitor: Any?

    deinit {
        if let monitor = mouseDownMonitor {
            NSEvent.removeMonitor(monitor)
        }
    }

    /// Creates the overlay with zero frame; call `start(on:anchor:...)` to mount it.
    ///
    /// - Parameters:
    ///   - fontFamily: Starting font family (`nil` uses the system font).
    ///   - fontSize: Starting font size in pixels/points.
    ///   - color: Foreground ink color.
    ///   - style: `TextBoxStyleBridge` controlling corner radius and backdrop of the editing box.
    /// - Returns: Initialized `InlineTextEditorOverlay`.
    /// - Throws: Never.
    /// - Example: `let overlay = InlineTextEditorOverlay(fontFamily: nil, fontSize: 20, color: .red, style: .lightCard)`
    public init(
        fontFamily: String?,
        fontSize: CGFloat,
        color: NSColor,
        style: TextBoxStyleBridge
    ) {
        self.fontFamily = fontFamily
        self.fontSize = max(8.0, min(200.0, fontSize))
        self.style = style
        super.init(frame: .zero)
        wantsLayer = true
        layer?.isOpaque = false
        layer?.cornerRadius = style.cornerRadius
        layer?.borderWidth = 1.5
        layer?.borderColor = DesignColors.primaryFocus.cgColor
        switch style {
        case .lightCard:
            layer?.backgroundColor = NSColor.white.withAlphaComponent(0.94).cgColor
        case .solidPill:
            layer?.backgroundColor = color.cgColor
        case .transparentHalo:
            layer?.backgroundColor = NSColor.white.withAlphaComponent(0.92).cgColor
        }
        autoresizingMask = []
        setupTextView(color: color, style: style)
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

    /// Mounts the overlay on `host` (the editor canvas view) with its caret at `anchor` canvas pixels.
    ///
    /// The host is flipped with top-left origin, so canvas pixels map to view points by adding
    /// `EditorCanvasView.pedestalPadding`; the text inset then offsets the glyph origin by the annotation
    /// `padding` so typed glyphs land exactly where `MacScreenCapture.rasterizeNativeText` burns them.
    ///
    /// - Parameters:
    ///   - host: `EditorCanvasView` (or any flipped canvas subview host).
    ///   - anchor: Click/drag position in image pixels.
    ///   - width: Preferred editable width in pixels (callout bubble body width).
    ///   - height: Preferred editable height in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlay.start(on: canvasView, anchor: pt, width: 220, height: 60)`
    public func start(
        on host: NSView,
        anchor: CGPoint,
        width: CGFloat,
        height: CGFloat,
        initialText: String = ""
    ) {
        let origin: CGPoint
        if let canvas = host as? EditorCanvasView {
            origin = canvas.contentOrigin
        } else {
            let pad = EditorCanvasView.pedestalPadding
            origin = CGPoint(x: pad, y: pad)
        }
        let w = max(Self.minimumWidth, width)
        let h = max(Self.lineGrowthStep, height)
        let boxH = h + Self.annotationPadding * 2
        minimumHeight = boxH
        frame = NSRect(
            x: anchor.x + origin.x - Self.annotationPadding,
            y: anchor.y + origin.y - Self.annotationPadding,
            width: w + Self.annotationPadding * 2,
            height: boxH
        )
        host.addSubview(self)
        if !initialText.isEmpty {
            // Cover the original glyphs. Solid-pill callouts keep their fill so light ink stays readable.
            if style != .solidPill {
                layer?.backgroundColor = NSColor.white.cgColor
                layer?.isOpaque = true
            }
            textView.string = initialText
            textDidChange(Notification(name: NSText.didChangeNotification))
        }
        host.window?.makeFirstResponder(textView)
        textView.scrollToVisible(.zero)
        textView.setSelectedRange(NSRange(location: 0, length: 0))
        installMouseDownMonitor()
    }

    /// Removes the local mouse-down event monitor if currently installed.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called internally by `commit()` and `cancel()`.
    private func removeMouseDownMonitor() {
        if let monitor = mouseDownMonitor {
            NSEvent.removeMonitor(monitor)
            mouseDownMonitor = nil
        }
    }

    /// Installs a local mouse-down monitor that commits when the user clicks outside the overlay.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called internally by `start(on:anchor:width:height:)`.
    private func installMouseDownMonitor() {
        removeMouseDownMonitor()
        mouseDownMonitor = NSEvent.addLocalMonitorForEvents(
            matching: [.leftMouseDown, .rightMouseDown]
        ) { [weak self] event in
            guard let self, !self.isCommitted else { return event }
            guard event.window === self.window else { return event }
            let local = self.convert(event.locationInWindow, from: nil)
            if !self.bounds.contains(local) {
                self.commit()
            }
            return event
        }
    }

    /// Tears the overlay down without committing.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlay.cancel()`
    public func cancel() {
        guard !isCommitted else { return }
        isCommitted = true
        removeMouseDownMonitor()
        removeFromSuperview()
        onCancel?()
    }

    /// Commits the current text when non-empty.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `overlay.commit()`
    public func commit() {
        guard !isCommitted else { return }
        let trimmed = textView.string.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty else {
            cancel()
            return
        }
        isCommitted = true
        removeMouseDownMonitor()
        let result = InlineTextEditorResult(
            text: trimmed,
            fontFamily: fontFamily,
            fontSize: Float(fontSize)
        )
        removeFromSuperview()
        onCommit?(result)
    }

    /// Grows or shrinks the editable box to match the real laid-out glyph height.
    ///
    /// - Parameters:
    ///   - notification: Change notification from the embedded `NSTextView`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSTextViewDelegate`.
    public func textDidChange(_ notification: Notification) {
        guard let host = superview,
              let layoutManager = textView.layoutManager,
              let container = textView.textContainer
        else { return }
        layoutManager.ensureLayout(for: container)
        let used = layoutManager.usedRect(for: container)
        let maxAllowed = max(minimumHeight, host.bounds.height - frame.minY)
        let neededH = min(
            maxAllowed,
            max(minimumHeight, ceil(used.height + Self.annotationPadding * 2 + 4.0))
        )
        guard abs(neededH - frame.height) > 1.0 else { return }
        frame = NSRect(
            x: frame.minX,
            y: frame.minY,
            width: frame.width,
            height: neededH
        )
    }

    /// Intercepts Esc (cancel) and `⌘+Enter` (commit) before the text view handles them.
    ///
    /// - Parameters:
    ///   - textView: The embedded editor requesting the command.
    ///   - commandSelector: Selector the text view was asked to perform.
    /// - Returns: `true` when the overlay consumed the command.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSTextViewDelegate`.
    public func textView(
        _ textView: NSTextView,
        doCommandBy commandSelector: Selector
    ) -> Bool {
        switch commandSelector {
        case #selector(NSResponder.cancelOperation(_:)):
            cancel()
            return true
        case #selector(NSResponder.insertNewline(_:)):
            if NSApp.currentEvent?.modifierFlags.contains(.command) == true {
                commit()
                return true
            }
            return false
        default:
            return false
        }
    }

    /// Builds the borderless transparent `NSTextView` with word wrap and annotation-padded insets.
    ///
    /// - Parameters:
    ///   - color: Foreground ink color.
    ///   - style: Style driving the bubble text ink contrast.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    private func setupTextView(color: NSColor, style: TextBoxStyleBridge) {
        textView.isRichText = false
        textView.isAutomaticQuoteSubstitutionEnabled = false
        textView.isAutomaticDashSubstitutionEnabled = false
        textView.isAutomaticSpellingCorrectionEnabled = false
        textView.isAutomaticLinkDetectionEnabled = false
        textView.drawsBackground = false
        textView.focusRingType = .none
        textView.textContainerInset = NSSize(
            width: Self.annotationPadding,
            height: Self.annotationPadding
        )
        textView.textContainer?.lineBreakMode = .byWordWrapping
        textView.textContainer?.widthTracksTextView = true
        textView.textContainer?.containerSize = NSSize(
            width: CGFloat.greatestFiniteMagnitude,
            height: CGFloat.greatestFiniteMagnitude
        )
        if style == .solidPill, let rgb = color.usingColorSpace(.sRGB) {
            let luma = 0.299 * rgb.redComponent + 0.587 * rgb.greenComponent + 0.114 * rgb.blueComponent
            textView.textColor = luma > 0.62 ? DesignColors.ink : DesignColors.onPrimary
            textView.insertionPointColor = textView.textColor ?? DesignColors.onPrimary
        } else {
            textView.textColor = color
            textView.insertionPointColor = color
        }
        textView.font = MacScreenCapture.resolveFont(family: fontFamily, size: fontSize)
        textView.delegate = self
        textView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(textView)
        NSLayoutConstraint.activate([
            textView.leadingAnchor.constraint(equalTo: leadingAnchor),
            textView.trailingAnchor.constraint(equalTo: trailingAnchor),
            textView.topAnchor.constraint(equalTo: topAnchor),
            textView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }
}
