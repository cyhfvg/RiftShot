//  PinInlineAnnotator.swift
//  Lightweight in-place markup session for a pinned screenshot (FEAT-05 Phase 3).

import AppKit

/// Markup tool available on a pinned screenshot.
enum PinMarkupTool {
    /// Semi-transparent yellow highlighter stroke.
    case highlighter
    /// Solid Action Blue rectangle outline.
    case rect
    /// Solid Action Blue arrow from drag start to drag end.
    case arrow
}

/// Hosts an `AnnotationSessionBridge` so pins can be marked up without opening the editor.
@MainActor
final class PinInlineAnnotator {
    private let session: AnnotationSessionBridge
    private var stroke: [CGPoint] = []

    /// Tool used for the next drag.
    private(set) var tool: PinMarkupTool = .highlighter
    /// Whether markup mode currently captures mouse drags.
    private(set) var isActive = false

    /// Creates an annotator over the pinned image.
    ///
    /// - Parameters:
    ///   - image: Base pinned screenshot.
    /// - Returns: Initialized annotator.
    /// - Throws: `CoreBridgeError` when the session cannot be allocated.
    /// - Example: `let annotator = try PinInlineAnnotator(image: img)`
    init(image: CoreImageData) throws {
        self.session = try AnnotationSessionBridge(baseImage: image)
    }

    /// Number of markup strokes currently committed.
    private var strokeCount = 0

    /// Whether at least one markup stroke exists.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when the pin carries markup.
    /// - Throws: Never.
    /// - Example: `annotator.hasMarkup`
    var hasMarkup: Bool { strokeCount > 0 }

    /// Arms markup mode with `tool`, or leaves it when the same tool is requested twice.
    ///
    /// - Parameters:
    ///   - tool: Tool to arm.
    /// - Returns: `true` while markup mode is active afterwards.
    /// - Throws: Never.
    /// - Example: `annotator.toggle(.rect)`
    func toggle(_ tool: PinMarkupTool) -> Bool {
        if isActive && self.tool == tool {
            isActive = false
            stroke.removeAll()
            return false
        }
        self.tool = tool
        isActive = true
        stroke.removeAll()
        return true
    }

    /// Leaves markup mode and drops the pending stroke.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `annotator.deactivate()`
    func deactivate() {
        isActive = false
        stroke.removeAll()
    }

    /// Starts a stroke at `point` (image coordinates).
    ///
    /// - Parameters:
    ///   - point: Press location inside the pinned image.
    /// - Returns: `true` when markup mode captured the gesture.
    /// - Throws: Never.
    /// - Example: `annotator.begin(CGPoint(x: 12, y: 20))`
    func begin(_ point: CGPoint) -> Bool {
        guard isActive else { return false }
        stroke = [point]
        return true
    }

    /// Appends `point` to the pending stroke.
    ///
    /// - Parameters:
    ///   - point: Drag location inside the pinned image.
    /// - Returns: `true` when the point was appended.
    /// - Throws: Never.
    /// - Example: `annotator.extend(CGPoint(x: 40, y: 60))`
    func extend(_ point: CGPoint) -> Bool {
        guard isActive, let last = stroke.last else { return false }
        guard abs(last.x - point.x) >= 1 || abs(last.y - point.y) >= 1 else { return false }
        stroke.append(point)
        return true
    }

    /// Draws a live preview of the in-progress drag stroke onto `ctx` in unflipped AppKit view coordinates.
    ///
    /// - Parameters:
    ///   - ctx: Active CoreGraphics context of `PinContentView`.
    ///   - bounds: Destination view bounds.
    ///   - imageSize: Source pinned image pixel dimensions.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `annotator.drawPreview(in: ctx, bounds: bounds, imageSize: size)`
    func drawPreview(in ctx: CGContext, bounds: NSRect, imageSize: NSSize) {
        guard isActive, stroke.count >= 2, imageSize.width > 0, imageSize.height > 0 else { return }
        let sx = bounds.width / imageSize.width
        let sy = bounds.height / imageSize.height
        let mapPt: (CGPoint) -> CGPoint = { pt in
            CGPoint(x: pt.x * sx, y: bounds.height - pt.y * sy)
        }

        ctx.saveGState()
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        switch tool {
        case .highlighter:
            ctx.setStrokeColor(NSColor(srgbRed: 1.0, green: 0.84, blue: 0.04, alpha: 0.55).cgColor)
            ctx.setLineWidth(max(4.0, 14.0 * min(sx, sy)))
            ctx.beginPath()
            ctx.move(to: mapPt(stroke[0]))
            for pt in stroke.dropFirst() {
                ctx.addLine(to: mapPt(pt))
            }
            ctx.strokePath()
        case .rect:
            let a = mapPt(stroke[0])
            let b = mapPt(stroke[stroke.count - 1])
            let rect = CGRect(
                x: min(a.x, b.x),
                y: min(a.y, b.y),
                width: max(2.0, abs(b.x - a.x)),
                height: max(2.0, abs(b.y - a.y))
            )
            ctx.setStrokeColor(DesignColors.primary.cgColor)
            ctx.setLineWidth(max(1.5, 3.0 * min(sx, sy)))
            ctx.stroke(rect)
        case .arrow:
            let a = mapPt(stroke[0])
            let b = mapPt(stroke[stroke.count - 1])
            ctx.setStrokeColor(DesignColors.primary.cgColor)
            ctx.setLineWidth(max(1.5, 3.0 * min(sx, sy)))
            ctx.beginPath()
            ctx.move(to: a)
            ctx.addLine(to: b)
            ctx.strokePath()
        }
        ctx.restoreGState()
    }

    /// Commits the pending stroke into the session.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when an annotation was added.
    /// - Throws: `CoreBridgeError` when the annotation JSON is rejected.
    /// - Example: `try annotator.commit()`
    func commit() throws -> Bool {
        guard let first = stroke.first, let last = stroke.last else { return false }
        let json: [String: Any]
        switch tool {
        case .highlighter:
            json = [
                "type": "highlighter",
                "points": stroke.map { ["x": Float($0.x), "y": Float($0.y)] },
                "color": ["r": 255, "g": 214, "b": 10, "a": 255],
                "stroke_width": Float(14),
            ]
        case .rect:
            json = [
                "type": "rect",
                "x": Float(min(first.x, last.x)),
                "y": Float(min(first.y, last.y)),
                "width": Float(max(2, abs(last.x - first.x))),
                "height": Float(max(2, abs(last.y - first.y))),
                "stroke_color": ["r": 0, "g": 102, "b": 204, "a": 255],
                "stroke_width": Float(3),
                "line_style": "solid",
                "corner_radius": Float(4),
            ]
        case .arrow:
            json = [
                "type": "arrow",
                "start": ["x": Float(first.x), "y": Float(first.y)],
                "end": ["x": Float(last.x), "y": Float(last.y)],
                "color": ["r": 0, "g": 102, "b": 204, "a": 255],
                "stroke_width": Float(3),
                "line_style": "solid",
            ]
        }
        stroke.removeAll()
        let data = try JSONSerialization.data(withJSONObject: json)
        guard let str = String(data: data, encoding: .utf8) else { return false }
        _ = try session.addAnnotationJSON(str)
        strokeCount += 1
        return true
    }

    /// Undoes the newest markup stroke.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when something was reverted.
    /// - Throws: `CoreBridgeError` when the session rejects the undo.
    /// - Example: `try annotator.undo()`
    func undo() throws -> Bool {
        let result = try session.undo()
        if result.changed && strokeCount > 0 { strokeCount -= 1 }
        return result.changed
    }

    /// Renders the pinned image including markup.
    ///
    /// - Parameters: None.
    /// - Returns: Composited RGBA8 image, or `nil` when the session cannot render.
    /// - Throws: Never. Failures return `nil`.
    /// - Example: `annotator.composited()`
    func composited() -> CoreImageData? {
        try? session.renderRGBA()
    }
}
