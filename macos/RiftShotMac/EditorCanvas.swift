import AppKit
import CoreGraphics
import Foundation


/// Interactive flipped `NSView` rendering the screenshot artifact on a `#f5f5f7` (`canvas-parchment`)
/// studio mat with the ONE signature `DESIGN.md` product drop-shadow (`rgba(0,0,0,0.22) 3px 5px 30px`),
/// FastStone-style black dashed selection indicators, and a feathered circular brush indicator for Eraser.
@MainActor
final class EditorCanvasView: NSView, NSDraggingSource {
    /// Generous gallery whitespace pedestal framing the screenshot so the product shadow breathes cleanly.
    /// Gallery pedestal padding in points (shared with `EditorView` for selection highlight outlines).
    static let pedestalPadding: CGFloat = 28.0

    var displayImage: CGImage?
    var activeTool: EditorTool = .arrow {
        didSet {
            guard oldValue != activeTool else { return }
            if activeTool == .eraser, let win = window {
                let local = convert(win.mouseLocationOutsideOfEventStream, from: nil)
                let origin = contentOrigin
                updateHoverEraserPoint(CGPoint(x: local.x - origin.x, y: local.y - origin.y))
            } else {
                updateHoverEraserPoint(nil)
            }
            needsDisplay = true
        }
    }
    /// Eraser circular nib diameter in image pixels, synced with toolbar stroke size.
    var eraserNibDiameter: CGFloat = CoreBridge.eraserNibDiameter(for: 3.0) {
        didSet {
            guard abs(oldValue - eraserNibDiameter) > 0.01 else { return }
            if let pt = hoverImagePoint {
                let maxDiam = max(oldValue, eraserNibDiameter)
                invalidateEraserCircle(at: pt, diameter: maxDiam)
            }
        }
    }
    /// View-space FastStone-style selection outlines for selected annotations.
    var selectedOutlines: [CanvasSelectionOutline] = []
    /// View-space resize handles for a single selected annotation.
    var selectedHandles: [(String, CGPoint)] = []
    /// Handle name currently under the pointer, if any.
    var hoverHandle: String?
    /// True when the pointer is over a selected dashed outline.
    var hoverOutline = false
    /// View-space dashed preview of the unselected annotation under the pointer.
    var hoverPreviewOutline: CanvasSelectionOutline?

    var onToolGestureFinished: (([CGPoint]) -> Void)?
    var onSelectHitTest: ((CGPoint) -> Bool)?
    var onMoveSelected: ((CGFloat, CGFloat) -> Void)?
    var onBeginSelectionDrag: (() -> Void)?
    var onEndSelectionDrag: (() -> Void)?
    var onFinishResize: ((String) -> Void)?
    var onResizeSelected: ((String, CGFloat, CGFloat) -> Void)?
    var onDoubleClick: (() -> Void)?
    /// Selects a Text or Callout under `pt` and reopens the inline editor. Returns `true` when editing started.
    var onDoubleClickAt: ((CGPoint) -> Bool)?
    /// Selects an existing Text or Callout under `pt` so a Text/Callout click does not spawn a new editor.
    var onSelectExistingText: ((CGPoint) -> Bool)?
    var onMarqueeSelect: ((NSRect) -> Void)?
    var onHoverPreview: ((CGPoint) -> CanvasSelectionOutline?)?
    var onNudgeSelected: ((CGFloat, CGFloat) -> Void)?
    var onExportDragFile: (() -> URL?)?
    var onUndoShortcut: (() -> Void)?
    var onRedoShortcut: (() -> Void)?
    var onDeleteShortcut: (() -> Void)?
    var onCopyShortcut: (() -> Void)?
    var onSaveShortcut: (() -> Void)?
    var onSendToStitchShortcut: (() -> Void)?
    var onCloseTabShortcut: (() -> Void)?
    var onEscapeShortcut: (() -> Void)?
    var onRotateShortcut: (() -> Void)?
    var onFlipShortcut: (() -> Void)?
    var onZoomCommand: ((EditorCanvasZoomCommand) -> Void)?

    var spacePan = false
    var handPanning = false
    var panAnchor = NSPoint.zero

    var imageSize: NSSize
    /// Pixel offset of the inner screenshot inside `displayImage` (`(0, 0)` when Beautify is disabled).
    var contentOffset: CGPoint = .zero
    /// Source screenshot dimensions in pixels (equal to `imageSize` when Beautify is disabled).
    var contentSize: NSSize
    /// View-space origin of the inner screenshot (`pedestalPadding + contentOffset`).
    var contentOrigin: CGPoint {
        CGPoint(x: Self.pedestalPadding + contentOffset.x, y: Self.pedestalPadding + contentOffset.y)
    }
    var strokePoints: [CGPoint] = []
    var draggingSelection: Bool = false
    var lastSelectDragPt: CGPoint = .zero
    var resizingHandle: String?
    var lastResizeDragPt: CGPoint = .zero
    /// True after a handle drag actually moved, so Esc without movement does not rewrite text.
    var resizeMoved = false
    var marqueeStart: CGPoint?
    var marqueeRect: NSRect?
    var fileDragArmed = false
    var fileDragOrigin: CGPoint = .zero
    var hoverTrackingArea: NSTrackingArea?
    var hoverImagePoint: CGPoint?
    /// CoreGraphics-owned bitmap. `makeImage()` snapshots are copy-on-write, so released frames never dangle.
    var bitmapContext: CGContext?
    /// True after a drag patch owns the bitmap context. Tab switches must refresh the cached image first.
    var hasLivePixels: Bool { bitmapContext != nil }

    /// Cancels any in-progress stroke, selection drag, handle resize, or marquee box.
    ///
    /// A cancelled text or callout resize that actually moved still re-rasterizes at the
    /// current size so the live preview does not stay blurry. A handle click with no
    /// movement only closes the undo group and leaves the annotation unchanged.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if an active transient gesture was cancelled.
    /// - Throws: Never.
    /// - Example: `if canvasView.cancelActiveGestureIfNeeded() { return }`
    func cancelActiveGestureIfNeeded() -> Bool {
        let active = !strokePoints.isEmpty || draggingSelection || resizingHandle != nil || marqueeStart != nil || marqueeRect != nil || fileDragArmed
        guard active else { return false }
        let cancelledResize = resizingHandle
        let resizeDidMove = resizeMoved
        let wasDragging = draggingSelection || cancelledResize != nil
        strokePoints.removeAll()
        draggingSelection = false
        resizingHandle = nil
        resizeMoved = false
        marqueeStart = nil
        marqueeRect = nil
        fileDragArmed = false
        if let handle = cancelledResize, resizeDidMove {
            onFinishResize?(handle)
        } else if wasDragging {
            onEndSelectionDrag?()
        }
        needsDisplay = true
        return true
    }

    /// Creates a canvas view sized to the pixel dimensions of the screenshot plus gallery pedestal padding.
    ///
    /// - Parameters:
    ///   - imageWidth: Screenshot width in pixels.
    ///   - imageHeight: Screenshot height in pixels.
    /// - Returns: Initialized `EditorCanvasView`.
    /// - Throws: Never.
    /// - Example: `EditorCanvasView(imageWidth: 800, imageHeight: 600)`
    init(imageWidth: Int, imageHeight: Int) {
        let w = CGFloat(max(1, imageWidth))
        let h = CGFloat(max(1, imageHeight))
        self.imageSize = NSSize(width: w, height: h)
        self.contentSize = NSSize(width: w, height: h)
        let pad = Self.pedestalPadding
        super.init(frame: NSRect(x: 0, y: 0, width: w + pad * 2, height: h + pad * 2))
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

    deinit {
        displayImage = nil
        bitmapContext = nil
    }

    /// Updates displayed bitmap and canvas frame dimensions cleanly when switching between panel tabs.
    ///
    /// A same-tab refresh can keep an in-progress selection drag or stroke when the
    /// image size and Beautify offset stay the same. Tab switches still reset those
    /// gestures after the editor cancels them on purpose.
    ///
    /// - Parameters:
    ///   - image: Composited `CGImage` for the active tab.
    ///   - width: Image width in pixels.
    ///   - height: Image height in pixels.
    ///   - contentOffset: Pixel offset of the inner screenshot inside `image`.
    ///   - contentSize: Source screenshot size in pixels, or `nil` to use `width` and `height`.
    ///   - resetTransientGesture: `true` to drop an unfinished stroke or selection drag.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `canvasView.setImage(cg, width: 1200, height: 800)`
    func setImage(
        _ image: CGImage?,
        width: Int,
        height: Int,
        contentOffset: CGPoint = .zero,
        contentSize: NSSize? = nil,
        resetTransientGesture: Bool = true
    ) {
        displayImage = nil
        bitmapContext = nil
        if resetTransientGesture {
            strokePoints.removeAll()
            draggingSelection = false
        }
        displayImage = image
        let w = CGFloat(max(1, width))
        let h = CGFloat(max(1, height))
        imageSize = NSSize(width: w, height: h)
        self.contentOffset = contentOffset
        self.contentSize = contentSize ?? NSSize(width: w, height: h)
        let pad = Self.pedestalPadding
        frame = NSRect(x: 0, y: 0, width: w + pad * 2, height: h + pad * 2)
        needsDisplay = true
    }
    /// Copies a dirty straight-RGBA rectangle into the CoreGraphics bitmap and redraws only that view rect.
    ///
    /// Straight RGBA8 is wrapped in a `CFData`-backed `CGImage`, then drawn into a premultiplied context.
    /// `makeImage()` returns a copy-on-write snapshot, so AppKit may keep the previous frame safely.
    ///
    /// - Parameters:
    ///   - x: Left edge in image pixels (top-left origin).
    ///   - y: Top edge in image pixels.
    ///   - width: Patch width in pixels.
    ///   - height: Patch height in pixels.
    ///   - rgba: Tightly packed straight RGBA8, `width * height * 4` bytes.
    /// - Returns: `false` when the bitmap context could not be created or the patch is out of range.
    /// - Throws: Never.
    /// - Example: `canvasView.patchImage(x: 10, y: 12, width: 40, height: 24, rgba: patch.rgba)`
    @discardableResult
    func patchImage(x: Int, y: Int, width: Int, height: Int, rgba: Data) -> Bool {
        if bitmapContext == nil, let cg = displayImage {
            bitmapContext = rebuildBitmapContext(from: cg)
        }
        guard let ctx = bitmapContext, width > 0, height > 0 else { return false }
        let canvasW = ctx.width
        let canvasH = ctx.height
        let dstX = x + Int(contentOffset.x)
        let dstY = y + Int(contentOffset.y)
        guard dstX >= 0, dstY >= 0, dstX + width <= canvasW, dstY + height <= canvasH else { return false }
        guard rgba.count == width * height * 4 else { return false }
        guard let patch = straightRGBAImage(rgba: rgba, width: width, height: height) else { return false }
        let dest = CGRect(
            x: CGFloat(dstX),
            y: CGFloat(canvasH - dstY - height),
            width: CGFloat(width),
            height: CGFloat(height)
        )
        ctx.saveGState()
        ctx.interpolationQuality = .none
        ctx.setBlendMode(.copy)
        ctx.clear(dest)
        ctx.draw(patch, in: dest)
        ctx.restoreGState()
        guard let image = ctx.makeImage() else { return false }
        displayImage = image
        let origin = contentOrigin
        setNeedsDisplay(
            NSRect(
                x: origin.x + CGFloat(x) - 2,
                y: origin.y + CGFloat(y) - 2,
                width: CGFloat(width) + 4,
                height: CGFloat(height) + 4
            )
        )
        return true
    }

    /// Creates or recreates the CoreGraphics-managed RGBA bitmap context for incremental patch updates.
    ///
    /// - Parameters:
    ///   - cg: Source `CGImage` drawn into the fresh bitmap context.
    /// - Returns: Initialized `CGContext`, or `nil` when dimensions are invalid.
    /// - Throws: Never.
    /// - Example: `let ctx = rebuildBitmapContext(from: image)`
    func rebuildBitmapContext(from cg: CGImage) -> CGContext? {
        let w = cg.width
        let h = cg.height
        guard w > 0, h > 0 else { return nil }
        guard let ctx = CGContext(
            data: nil,
            width: w,
            height: h,
            bitsPerComponent: 8,
            bytesPerRow: w * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        ) else {
            return nil
        }
        ctx.interpolationQuality = .none
        ctx.draw(cg, in: CGRect(x: 0, y: 0, width: CGFloat(w), height: CGFloat(h)))
        return ctx
    }

    /// Wraps a straight RGBA8 buffer in a `CGImage` whose bytes are owned by `CFData`.
    ///
    /// - Parameters:
    ///   - rgba: Tightly packed straight RGBA8.
    ///   - width: Image width in pixels.
    ///   - height: Image height in pixels.
    /// - Returns: `CGImage` using `kCGImageAlphaLast`, or `nil` when the provider cannot be created.
    /// - Throws: Never.
    /// - Example: `let patch = straightRGBAImage(rgba: rgba, width: 8, height: 8)`
    func straightRGBAImage(rgba: Data, width: Int, height: Int) -> CGImage? {
        guard width > 0, height > 0, rgba.count == width * height * 4 else { return nil }
        guard let provider = CGDataProvider(data: rgba as CFData) else { return nil }
        return CGImage(
            width: width,
            height: height,
            bitsPerComponent: 8,
            bitsPerPixel: 32,
            bytesPerRow: width * 4,
            space: CGColorSpaceCreateDeviceRGB(),
            bitmapInfo: CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue),
            provider: provider,
            decode: nil,
            shouldInterpolate: false,
            intent: .defaultIntent
        )
    }


}