import AppKit
import CoreGraphics
import Foundation

extension EditorCanvasView {
    /// Uses top-left origin coordinates matching `riftshot-core` image pixels.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var isFlipped: Bool { true }

    /// Accepts customizable keyboard shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: Always `true`.
    /// - Throws: Never.
    /// - Example: Queried automatically by AppKit.
    override var acceptsFirstResponder: Bool { true }

    /// Draws the `#f5f5f7` Parchment canvas background, signature product drop-shadow under the screenshot,
    /// crisp composited bitmap, and `#0066cc` live rubber-band gesture preview.
    ///
    /// - Parameters:
    ///   - dirtyRect: Redraw rectangle.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func draw(_ dirtyRect: NSRect) {
        DesignColors.canvasParchment.setFill()
        dirtyRect.fill()

        guard let ctx = NSGraphicsContext.current?.cgContext else { return }
        let pad = Self.pedestalPadding
        let imgRect = NSRect(x: pad, y: pad, width: imageSize.width, height: imageSize.height)

        if let cg = displayImage {
            // Single signature `DESIGN.md` product drop-shadow (`rgba(0,0,0,0.22) 3px 5px 30px`)
            ctx.saveGState()
            DesignShadow.applyProductShadow(in: ctx, isFlipped: true)
            ctx.setFillColor(DesignColors.canvas.cgColor)
            ctx.fill(imgRect)
            ctx.restoreGState()

            ctx.saveGState()
            ctx.translateBy(x: imgRect.minX, y: imgRect.maxY)
            ctx.scaleBy(x: 1, y: -1)
            ctx.draw(cg, in: CGRect(x: 0, y: 0, width: imgRect.width, height: imgRect.height))
            ctx.restoreGState()
        }

        let origin = contentOrigin
        let invMag = 1.0 / max(enclosingScrollView?.magnification ?? 1.0, 0.1)
        if let marquee = marqueeRect {
            DesignColors.primary.setStroke()
            let path = NSBezierPath(rect: marquee.offsetBy(dx: origin.x, dy: origin.y))
            path.lineWidth = 1.5 * invMag
            path.stroke()
        }

        if activeTool == .select, !selectedOutlines.isEmpty {
            drawSelectionHighlight(in: ctx, invMag: invMag)
        }

        if strokePoints.count >= 2, let first = strokePoints.first, let last = strokePoints.last {
            let p0 = NSPoint(x: first.x + origin.x, y: first.y + origin.y)
            let p1 = NSPoint(x: last.x + origin.x, y: last.y + origin.y)
            if activeTool == .eraser {
                drawEraserStrokePreview(in: ctx, origin: origin)
            } else {
                DesignColors.primary.setStroke()
                let path = NSBezierPath()
                path.lineWidth = 1.5 * invMag
                let dash: [CGFloat] = [5 * invMag, 3 * invMag]
                path.setLineDash(dash, count: 2, phase: 0)
                switch activeTool {
                case .highlighter, .mosaicBrush, .blurBrush, .pen, .eraser:
                    path.move(to: p0)
                    for p in strokePoints.dropFirst() {
                        path.line(to: NSPoint(x: p.x + origin.x, y: p.y + origin.y))
                    }
                case .line:
                    path.move(to: p0)
                    path.line(to: p1)
                case .arrow:
                    let dx = p1.x - p0.x
                    let dy = p1.y - p0.y
                    let len = hypot(dx, dy)
                    if len > 0.01 {
                        let ux = dx / len
                        let uy = dy / len
                        let head = min(14.0, len * 0.4)
                        let base = NSPoint(x: p1.x - ux * head, y: p1.y - uy * head)
                        path.move(to: p0)
                        path.line(to: p1)
                        path.move(to: p1)
                        path.line(to: NSPoint(x: base.x - uy * head * 0.35, y: base.y + ux * head * 0.35))
                        path.move(to: p1)
                        path.line(to: NSPoint(x: base.x + uy * head * 0.35, y: base.y - ux * head * 0.35))
                    }
                case .ellipse:
                    path.appendOval(in: rect(p0, p1))
                case .roundedRect:
                    path.appendRoundedRect(rect(p0, p1), xRadius: 6, yRadius: 6)
                case .mosaicRect:
                    let r = rect(p0, p1)
                    path.appendRect(r)
                    let step = max(8, eraserNibDiameter * 0.5)
                    var gx = r.minX + step
                    while gx < r.maxX {
                        path.move(to: NSPoint(x: gx, y: r.minY))
                        path.line(to: NSPoint(x: gx, y: r.maxY))
                        gx += step
                    }
                    var gy = r.minY + step
                    while gy < r.maxY {
                        path.move(to: NSPoint(x: r.minX, y: gy))
                        path.line(to: NSPoint(x: r.maxX, y: gy))
                        gy += step
                    }
                default:
                    path.appendRect(rect(p0, p1))
                }
                path.stroke()
            }
        }

        if activeTool == .eraser, let pt = hoverImagePoint, isNearImage(pt) {
            drawEraserFeatheredCircle(
                in: ctx,
                center: NSPoint(x: pt.x + origin.x, y: pt.y + origin.y),
                radius: max(2.0, eraserNibDiameter * 0.5),
                invMag: invMag
            )
        }
    }

    /// Returns the normalized rectangle between two points.
    ///
    /// - Parameters:
    ///   - a: First point.
    ///   - b: Second point.
    /// - Returns: Positive-width, positive-height `NSRect`.
    /// - Throws: Never.
    /// - Example: `let r = rect(p0, p1)`
    func rect(_ a: NSPoint, _ b: NSPoint) -> NSRect {
        NSRect(
            x: min(a.x, b.x),
            y: min(a.y, b.y),
            width: abs(b.x - a.x),
            height: abs(b.y - a.y)
        )
    }

    /// Draws a faded black dashed selection indicator at `1pt` screen thickness.
    ///
    /// Gaps stay transparent. Rectangular annotations get a dashed box. `Line` and `Arrow` get a
    /// dashed segment along `start -> end`, not a bounding rectangle.
    ///
    /// - Parameters:
    ///   - ctx: Active flipped graphics context.
    ///   - invMag: Inverse scroll-view magnification (`1 / magnification`) keeping strokes `1pt` thick.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `drawSelectionHighlight(in: ctx, invMag: 1.0)`
    func drawSelectionHighlight(in ctx: CGContext, invMag: CGFloat) {
        let halo = DesignColors.surfaceBlack.withAlphaComponent(0.18).cgColor
        let dashInk = DesignColors.surfaceBlack.withAlphaComponent(0.62).cgColor
        let dashPattern: [CGFloat] = [4.0 * invMag, 3.0 * invMag]

        for outline in selectedOutlines {
            ctx.saveGState()
            ctx.setLineCap(.butt)
            ctx.setLineJoin(.miter)
            ctx.setLineDash(phase: 0, lengths: dashPattern)
            switch outline {
            case let .rect(rect):
                ctx.setLineWidth(2.6 * invMag)
                ctx.setStrokeColor(halo)
                ctx.stroke(rect)
                ctx.setLineWidth(invMag)
                ctx.setStrokeColor(dashInk)
                ctx.stroke(rect)
            case let .line(start, end):
                ctx.setLineWidth(2.6 * invMag)
                ctx.setStrokeColor(halo)
                ctx.strokeLineSegments(between: [start, end])
                ctx.setLineWidth(invMag)
                ctx.setStrokeColor(dashInk)
                ctx.strokeLineSegments(between: [start, end])
            }
            ctx.restoreGState()
        }
        if selectedOutlines.count == 1, let outline = selectedOutlines.first {
            for (_, point) in handlePoints(for: outline) {
                let dot = CGRect(x: point.x - 4.0 * invMag, y: point.y - 4.0 * invMag,
                                 width: 8.0 * invMag, height: 8.0 * invMag)
                ctx.setFillColor(NSColor.white.cgColor)
                ctx.fillEllipse(in: dot)
                ctx.setStrokeColor(DesignColors.primary.cgColor)
                ctx.setLineWidth(1.5 * invMag)
                ctx.strokeEllipse(in: dot)
            }
        }
    }

    /// Returns screen-space handle points for one selection outline.
    ///
    /// - Parameters:
    ///   - outline: Selected annotation outline.
    /// - Returns: Handle label and point pairs in image coordinates.
    /// - Throws: Never.
    /// - Example: `for (name, pt) in handlePoints(for: outline) { ... }`
    func handlePoints(for outline: CanvasSelectionOutline) -> [(String, CGPoint)] {
        switch outline {
        case let .rect(rect):
            let xs = [rect.minX, rect.midX, rect.maxX]
            let ys = [rect.minY, rect.midY, rect.maxY]
            let names = [
                "top_left", "top", "top_right",
                "left", nil, "right",
                "bottom_left", "bottom", "bottom_right",
            ]
            var index = 0
            var result: [(String, CGPoint)] = []
            for (row, y) in ys.enumerated() {
                for (col, x) in xs.enumerated() {
                    if let name = names[row * 3 + col] {
                        result.append((name, CGPoint(x: x, y: y)))
                    }
                    index += 1
                }
            }
            return result
        case let .line(start, end):
            return [("line_start", start), ("line_end", end)]
        }
    }

    /// Returns the handle name under `pt`, if any.
    ///
    /// - Parameters:
    ///   - pt: Query point in image coordinates.
    /// - Returns: Handle label, or `nil`.
    /// - Throws: Never.
    /// - Example: `if let handle = handleHit(at: pt) { ... }`
    func handleHit(at pt: CGPoint) -> String? {
        let mag = enclosingScrollView?.magnification ?? 1.0
        let radius = 10.0 / max(mag, 0.01)
        guard selectedOutlines.count == 1, let outline = selectedOutlines.first else {
            return nil
        }
        let origin = contentOrigin
        let viewPt = CGPoint(x: pt.x + origin.x, y: pt.y + origin.y)
        for (name, point) in handlePoints(for: outline) {
            if abs(viewPt.x - point.x) <= radius && abs(viewPt.y - point.y) <= radius {
                return name
            }
        }
        return nil
    }

    /// Draws a soft translucent capsule trail matching `eraserNibDiameter` while dragging with the Eraser tool.
    ///
    /// - Parameters:
    ///   - ctx: Active flipped graphics context.
    ///   - origin: View-space origin of the inner screenshot (`pedestalPadding + contentOffset`).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `drawEraserStrokePreview(in: ctx, origin: contentOrigin)`
    func drawEraserStrokePreview(in ctx: CGContext, origin: CGPoint) {
        guard let first = strokePoints.first else { return }
        ctx.saveGState()
        ctx.setLineCap(.round)
        ctx.setLineJoin(.round)
        ctx.setLineWidth(max(4.0, eraserNibDiameter))
        ctx.setStrokeColor(DesignColors.canvas.withAlphaComponent(0.48).cgColor)
        ctx.beginPath()
        ctx.move(to: CGPoint(x: first.x + origin.x, y: first.y + origin.y))
        for p in strokePoints.dropFirst() {
            ctx.addLine(to: CGPoint(x: p.x + origin.x, y: p.y + origin.y))
        }
        ctx.strokePath()
        ctx.restoreGState()
    }

    /// Renders a soft feathered circular brush indicator (`虚化圆形`) showing the exact Eraser nib radius.
    ///
    /// Combines a radial gradient halo with a subtle dual-contrast feathered rim so the brush boundary
    /// remains legible over both pure-white and pure-black screenshot regions.
    ///
    /// - Parameters:
    ///   - ctx: Active flipped graphics context.
    ///   - center: Circle center in view coordinates.
    ///   - radius: Eraser nib radius in image pixels.
    ///   - invMag: Inverse scroll-view magnification keeping outer feather crisp across zoom levels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `drawEraserFeatheredCircle(in: ctx, center: pt, radius: 9.0, invMag: 1.0)`
    func drawEraserFeatheredCircle(
        in ctx: CGContext,
        center: NSPoint,
        radius: CGFloat,
        invMag: CGFloat
    ) {
        let feather = max(2.2 * invMag, min(6.0 * invMag, radius * 0.35))
        let outerR = radius + feather
        let rimStop = max(0.15, min(0.92, radius / max(outerR, 0.1)))
        let midStop = rimStop * 0.68

        ctx.saveGState()
        let space = CGColorSpaceCreateDeviceRGB()
        let colors = [
            DesignColors.canvas.withAlphaComponent(0.42).cgColor,
            DesignColors.inkMuted48.withAlphaComponent(0.18).cgColor,
            DesignColors.ink.withAlphaComponent(0.34).cgColor,
            DesignColors.ink.withAlphaComponent(0.0).cgColor,
        ] as CFArray
        let locations: [CGFloat] = [0.0, midStop, rimStop, 1.0]
        if let gradient = CGGradient(colorsSpace: space, colors: colors, locations: locations) {
            ctx.drawRadialGradient(
                gradient,
                startCenter: center,
                startRadius: 0,
                endCenter: center,
                endRadius: outerR,
                options: []
            )
        }

        let ringRect = CGRect(
            x: center.x - radius,
            y: center.y - radius,
            width: radius * 2.0,
            height: radius * 2.0
        )
        let innerInset = 0.75 * invMag
        if radius > innerInset * 2.0 {
            ctx.setLineWidth(invMag)
            ctx.setStrokeColor(DesignColors.canvas.withAlphaComponent(0.55).cgColor)
            ctx.strokeEllipse(in: ringRect.insetBy(dx: innerInset, dy: innerInset))
        }
        ctx.setLineWidth(invMag)
        ctx.setStrokeColor(DesignColors.ink.withAlphaComponent(0.42).cgColor)
        ctx.strokeEllipse(in: ringRect)
        ctx.restoreGState()
    }

    /// Returns whether `pt` in image space lies inside or within `12px` of the screenshot bounds.
    ///
    /// - Parameters:
    ///   - pt: Candidate image-space point.
    /// - Returns: `true` if `pt` is over or immediately adjacent to the screenshot.
    /// - Throws: Never.
    /// - Example: `if isNearImage(pt) { ... }`
    func isNearImage(_ pt: CGPoint) -> Bool {
        pt.x >= -12 && pt.x <= contentSize.width + 12 && pt.y >= -12 && pt.y <= contentSize.height + 12
    }

    /// Marks the view region enclosing an eraser circle at `imagePt` as needing display.
    ///
    /// - Parameters:
    ///   - imagePt: Circle center in image pixels.
    ///   - diameter: Nib diameter in image pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `invalidateEraserCircle(at: pt, diameter: eraserNibDiameter)`
    func invalidateEraserCircle(at imagePt: CGPoint, diameter: CGFloat) {
        let origin = contentOrigin
        let invMag = 1.0 / max(enclosingScrollView?.magnification ?? 1.0, 0.1)
        let r = max(2.0, diameter * 0.5) + 8.0 * invMag
        setNeedsDisplay(
            NSRect(
                x: imagePt.x + origin.x - r,
                y: imagePt.y + origin.y - r,
                width: r * 2.0,
                height: r * 2.0
            )
        )
    }

    /// Updates the hovered eraser circle position and dirty-invalidates only the previous and new circle bounds.
    ///
    /// - Parameters:
    ///   - nextPoint: New image-space pointer location, or `nil` when leaving the canvas.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateHoverEraserPoint(pt)`
    func updateHoverEraserPoint(_ nextPoint: CGPoint?) {
        let filtered = nextPoint.flatMap { isNearImage($0) ? $0 : nil }
        if hoverImagePoint == filtered {
            return
        }
        if let prev = hoverImagePoint {
            invalidateEraserCircle(at: prev, diameter: eraserNibDiameter)
        }
        hoverImagePoint = filtered
        if let cur = filtered {
            invalidateEraserCircle(at: cur, diameter: eraserNibDiameter)
        }
    }

    /// Converts an `NSEvent` location into image-space pixel coordinates accounting for gallery pedestal padding.
    ///
    /// - Parameters:
    ///   - event: Incoming mouse event.
    ///   - clampToImage: Clamps coordinates into `0...imageSize` when `true`.
    /// - Returns: Image-space `CGPoint`.
    /// - Throws: Never.
    /// - Example: `let pt = imagePoint(from: event, clampToImage: true)`
    func imagePoint(from event: NSEvent, clampToImage: Bool) -> CGPoint {
        let local = convert(event.locationInWindow, from: nil)
        let origin = contentOrigin
        let ix = local.x - origin.x
        let iy = local.y - origin.y
        if clampToImage {
            return CGPoint(
                x: max(0, min(contentSize.width, ix)),
                y: max(0, min(contentSize.height, iy))
            )
        }
        return CGPoint(x: ix, y: iy)
    }
}