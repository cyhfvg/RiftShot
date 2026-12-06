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

    /// Creates the overlay with zero frame; call `start(on:anchor:...)` to mount it.
    ///
    /// - Parameters:
    ///   - fontFamily: Starting font family (`nil` uses the system font).
    ///   - fontSize: Starting font size in pixels/points.
    ///   - color: Foreground ink color.
    ///   - style: `TextBoxStyleBridge` controlling corner radius of the committed bubble.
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
        super.init(frame: .zero)
        wantsLayer = true
        layer?.isOpaque = false
        autoresizingMask = [.minXMargin, .maxXMargin, .width, .minYMargin, .maxYMargin, .height]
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
    public func start(on host: NSView, anchor: CGPoint, width: CGFloat, height: CGFloat) {
        let pad = EditorCanvasView.pedestalPadding
        let w = max(Self.minimumWidth, width)
        let h = max(Self.lineGrowthStep, height)
        frame = NSRect(
            x: anchor.x + pad - Self.annotationPadding,
            y: anchor.y + pad - Self.annotationPadding,
            width: w + Self.annotationPadding * 2,
            height: h + Self.annotationPadding * 2
        )
        host.addSubview(self)
        host.window?.makeFirstResponder(textView)
        textView.scrollToVisible(.zero)
        textView.setSelectedRange(NSRange(location: 0, length: 0))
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
        let result = InlineTextEditorResult(
            text: trimmed,
            fontFamily: fontFamily,
            fontSize: Float(fontSize)
        )
        removeFromSuperview()
        onCommit?(result)
    }

    /// Grows the editable box while the user types past the current height.
    ///
    /// - Parameters:
    ///   - textView: The embedded editor receiving the change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by `NSTextViewDelegate`.
    public func textDidChange(_ notification: Notification) {
        guard let host = superview else { return }
        let needed = textView.frame.height + Self.lineGrowthStep
        guard needed > frame.height else { return }
        frame = NSRect(
            x: frame.minX,
            y: frame.minY,
            width: frame.width,
            height: min(needed, host.bounds.height - frame.minY)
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

    /// Commits when a mouse-down lands outside the overlay.
    ///
    /// - Parameters:
    ///   - event: Incoming window mouse-down event.
    /// - Returns: `true` when the overlay consumed the click (click inside the text view).
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    public override func hitTest(_ point: NSPoint) -> NSView? {
        guard !isCommitted else { return nil }
        let local = convert(point, from: superview)
        guard bounds.contains(local) else {
            commit()
            return nil
        }
        return super.hitTest(point)
    }

    /// Builds the borderless transparent `NSTextView` with word wrap and annotation-padded insets.
    ///
    /// - Parameters:
    ///   - color: Foreground ink color.
    ///   - style: Style driving the (invisible) bubble corner radius hint.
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
        textView.textColor = color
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
