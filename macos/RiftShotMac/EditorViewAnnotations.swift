import AppKit
import Foundation

extension EditorWindowController {
    /// Translates a completed mouse stroke into an `AnnotationKind` JSON payload and commits it to the active tab.
    ///
    /// - Parameters:
    ///   - points: Ordered gesture coordinates in image pixels.
    /// - Returns: None.
    /// - Throws: Never; core errors are displayed via `NSAlert`.
    /// - Example: Invoked when user finishes dragging an arrow or placing text.
    func commitToolGesture(points: [CGPoint]) {
        flushPendingTextStyleIfNeeded()
        guard let tab = activeTab, let first = points.first, let last = points.last else { return }
        let color = RgbaColorDTO.from(nsColor: activeColor)
        let constrainedLast = constrainEditorDrawPoint(
            tool: activeTool,
            start: first,
            end: last,
            shift: NSEvent.modifierFlags.contains(.shift),
            size: canvasView.contentSize
        )
        let minX = Float(min(first.x, constrainedLast.x))
        let minY = Float(min(first.y, constrainedLast.y))
        let width = Float(abs(constrainedLast.x - first.x))
        let height = Float(abs(constrainedLast.y - first.y))

        do {
            func redactionPixels(_ stroke: Float) -> UInt32 {
                let curve: [(Float, Float)] = [
                    (2, 10), (3, 16), (5, 22), (8, 30), (14, 42), (22, 56),
                ]
                let width = min(32, max(1, stroke))
                if width <= curve[0].0 { return UInt32(curve[0].1) }
                for index in 0..<(curve.count - 1) {
                    let (x0, y0) = curve[index]
                    let (x1, y1) = curve[index + 1]
                    if width <= x1 {
                        let t = (width - x0) / (x1 - x0)
                        return UInt32((y0 + (y1 - y0) * t).rounded())
                    }
                }
                return 56
            }
            var jsonPayload: String?
            switch activeTool {
            case .select:
                return
            case .spotlight:
                guard width >= 4, height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "spotlight",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "mask_color": ["r": 0, "g": 0, "b": 0, "a": 90],
                ])
            case .mask:
                guard width >= 4, height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "mask",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "mask_color": ["r": 0, "g": 0, "b": 0, "a": 120],
                ])
            case .crop:
                guard width >= 2, height >= 2 else { return }
                let left = Int32(minX.rounded())
                let top = Int32(minY.rounded())
                let right = Int32((minX + width).rounded())
                let bottom = Int32((minY + height).rounded())
                let cropW = right - left
                let cropH = bottom - top
                guard cropW >= 2, cropH >= 2 else { return }
                try tab.session.crop(x: left, y: top, width: UInt32(cropW), height: UInt32(cropH))
                tab.selectedAnnotationID = nil
                tab.extraSelectedIDs.removeAll()
                tabBar.reload(tabs: tabs, activeTabID: activeTabID)
                updateWindowTitleAndStitchTabsState()
                refreshRenderedImage()
                return
            case .rect:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "rect",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                    "corner_radius": Float(0),
                ])
            case .roundedRect:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "rect",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                    "corner_radius": Float(10),
                ])
            case .ellipse:
                guard width >= 2 || height >= 2 else { return }
                jsonPayload = try encodeDict([
                    "type": "ellipse",
                    "x": minX, "y": minY, "width": max(2, width), "height": max(2, height),
                    "stroke_color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                ])
            case .line:
                guard hypot(constrainedLast.x - first.x, constrainedLast.y - first.y) >= 1.5 else { return }
                jsonPayload = try encodeDict([
                    "type": "line",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(constrainedLast.x), "y": Float(constrainedLast.y)],
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                ])
            case .arrow:
                guard hypot(constrainedLast.x - first.x, constrainedLast.y - first.y) >= 1.5 else { return }
                jsonPayload = try encodeDict([
                    "type": "arrow",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(constrainedLast.x), "y": Float(constrainedLast.y)],
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                    "head_length": max(14, strokeSize * 5.0),
                    "head_width": max(10, strokeSize * 3.6),
                    "line_style": activeLineStyle,
                ])
            case .pen:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "pen",
                    "points": pts,
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                ])
            case .eraser:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "eraser",
                    "points": pts,
                    "stroke_width": Float(CoreBridge.eraserNibDiameter(for: strokeSize)),
                ])
            case .highlighter:
                let hiColor = RgbaColorDTO(r: color.r, g: color.g, b: color.b, a: 145)
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "highlighter",
                    "points": pts,
                    "color": colorDict(hiColor),
                    "stroke_width": max(14, strokeSize * 4.5),
                ])
            case .stepNumber:
                let badgeRadius = max(13, fontSize * 0.72)
                jsonPayload = try encodeDict([
                    "type": "step_number",
                    "center": ["x": Float(first.x), "y": Float(first.y)],
                    "number": UInt32(0),
                    "radius": badgeRadius,
                    "fill_color": colorDict(color),
                    "text_color": colorDict(RgbaColorDTO(r: 255, g: 255, b: 255, a: 255)),
                    "border_color": colorDict(RgbaColorDTO(r: 255, g: 255, b: 255, a: 255)),
                    "font_size": fontSize,
                ])
            case .text:
                presentInlineTextEditor(
                    anchor: first,
                    width: max(160, CGFloat(width)),
                    height: max(24, CGFloat(height)),
                    style: .transparentHalo,
                    isCallout: false,
                    commit: { [weak self] text, family, size in
                        guard let self,
                              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        else { return }
                        let json = try self.buildTextAnnotationJSON(
                            x: Float(first.x),
                            y: Float(first.y),
                            text: text,
                            fontFamily: family,
                            fontSize: size,
                            color: self.activeColor
                        )
                        try self.commitNewAnnotationJSON(json, in: tab)
                    }
                )
                return
            case .callout:
                // Drag starts at the target control (tail tip) and ends where the
                // bubble body should appear; a plain click defaults the tail below-left.
                let dragDist = hypot(constrainedLast.x - first.x, constrainedLast.y - first.y)
                let bubbleAnchor = dragDist >= 6.0 ? constrainedLast : first
                let tailTip = dragDist >= 6.0
                    ? first
                    : CGPoint(
                        x: min(max(0, first.x - 24), canvasView.contentSize.width),
                        y: min(max(0, first.y + CGFloat(fontSize) + 26), canvasView.contentSize.height)
                    )
                presentInlineTextEditor(
                    anchor: bubbleAnchor,
                    width: max(160, CGFloat(width)),
                    height: max(24, CGFloat(height)),
                    style: textBoxStyleBridge(for: activeCalloutStyle),
                    isCallout: true,
                    commit: { [weak self] text, family, size in
                        guard let self,
                              !text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
                        else { return }
                        let json = try self.buildCalloutAnnotationJSON(
                            x: Float(bubbleAnchor.x),
                            y: Float(bubbleAnchor.y),
                            text: text,
                            fontFamily: family,
                            fontSize: size,
                            color: self.activeColor,
                            tailTip: tailTip,
                            style: self.activeCalloutStyle
                        )
                        try self.commitNewAnnotationJSON(json, in: tab)
                    }
                )
                return
            case .mosaicRect:
                guard width >= 4 && height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "mosaic_rect",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "block_size": redactionPixels(strokeSize),
                ])
            case .mosaicBrush:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "mosaic_brush",
                    "points": pts,
                    "radius": max(8, strokeSize),
                    "block_size": redactionPixels(strokeSize),
                ])
            case .blurRect:
                guard width >= 4 && height >= 4 else { return }
                jsonPayload = try encodeDict([
                    "type": "blur_rect",
                    "x": minX, "y": minY, "width": width, "height": height,
                    "radius": redactionPixels(strokeSize),
                ])
            case .blurBrush:
                let pts = points.map { ["x": Float($0.x), "y": Float($0.y)] }
                jsonPayload = try encodeDict([
                    "type": "blur_brush",
                    "points": pts,
                    "brush_radius": max(8, strokeSize),
                    "blur_radius": redactionPixels(strokeSize),
                ])
            }

            if let json = jsonPayload {
                try commitNewAnnotationJSON(json, in: tab)
                let click = activeTool == .stepNumber || hypot(last.x - first.x, last.y - first.y) < 4
                if click, let id = tab.selectedAnnotationID {
                    lastClickCommit = (tab.id, id, first, sessionUndoCount(tab.session))
                } else {
                    lastClickCommit = nil
                }
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Appends a serialized annotation JSON payload to `tab`, selects the created item, and refreshes the canvas.
    ///
    /// - Parameters:
    ///   - json: Serialized `AnnotationKind` JSON payload.
    ///   - tab: Target `EditorTabItem` receiving the annotation.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if `riftshot-core` rejects the annotation payload.
    /// - Example: `try commitNewAnnotationJSON(json, in: tab)`
    func commitNewAnnotationJSON(_ json: String, in tab: EditorTabItem) throws {
        let added = try tab.session.addAnnotationJSON(json)
        tab.selectedAnnotationID = added.id
        tab.extraSelectedIDs.removeAll()
        setStatusText(
            L.tr("editor.status.added", ["id": "\(added.id)", "next": "\(added.next_step_number)"])
        )
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        refreshRenderedImage()
    }

    /// Performs top-most hit testing via `riftshot-core` when clicking in Select mode and syncs Text style controls.
    ///
    /// - Parameters:
    ///   - pt: Click location in image pixels.
    /// - Returns: `true` if an annotation was selected.
    /// - Throws: Never.
    /// - Example: Called by `EditorCanvasView`.
    func handleSelectHit(at pt: CGPoint) -> Bool {
        guard let tab = activeTab else { return false }
        let extend = NSApp.currentEvent?.modifierFlags.contains(.shift) == true
        do {
            let mag = max(canvasView.enclosingScrollView?.magnification ?? 1.0, 0.01)
            let hitTol = Float(min(32.0, max(3.0, 8.0 / mag)))
            var hit = try tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: hitTol)
            if hit == nil {
                // Allow dragging any currently selected annotation by its dashed selection outline.
                let selectedList = (tab.selectedAnnotationID.map { [$0] } ?? []) + tab.extraSelectedIDs
                for id in selectedList {
                    guard let outline = try? tab.session.selectionOutline(id: id) else { continue }
                    if Self.outlineMatchesPoint(outline, pt: pt, tolerance: CGFloat(hitTol)) {
                        hit = id
                        break
                    }
                }
            }
            if extend {
                applyExtendedSelection(tab: tab, hit: hit)
            } else if !(hit.map { tab.selectedAnnotationID == $0 || tab.extraSelectedIDs.contains($0) } ?? false) {
                tab.extraSelectedIDs.removeAll()
                tab.selectedAnnotationID = hit
            }
            syncCanvasSelection(tab: tab)
            let selectedCount = (tab.selectedAnnotationID == nil ? 0 : 1) + tab.extraSelectedIDs.count
            if let id = tab.selectedAnnotationID {
                syncStyleControlsIfTextSelected(tab: tab, id: id)
                syncStyleControlsIfShapeSelected(tab: tab, id: id)
                setStatusText(
                    selectedCount > 1
                        ? L.tr("editor.status.selected_multi", ["id": "\(id)", "count": "\(selectedCount)"])
                        : L.tr("editor.status.selected", ["id": "\(id)"])
                )
                return true
            }
            setStatusText(L.tr("editor.status.none_selected"))
            return false
        } catch {
            return false
        }
    }

    /// Hit-tests `pt` (image pixels) against the edges of a `CoreSelectionOutline`.
    ///
    /// - Parameters:
    ///   - outline: Selection outline returned by `riftshot-core`.
    ///   - pt: Pointer location in image pixels.
    ///   - tolerance: Edge proximity tolerance in pixels.
    /// - Returns: `true` if `pt` lies within `tolerance` of the outline border or line segment.
    /// - Throws: Never.
    /// - Example: `Self.outlineMatchesPoint(outline, pt: pt, tolerance: 8.0)`
    private static func outlineMatchesPoint(
        _ outline: SelectionOutlineDTO,
        pt: CGPoint,
        tolerance: CGFloat
    ) -> Bool {
        switch outline {
        case let .rect(x, y, w, h):
            let r = CGRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h))
            let outer = r.insetBy(dx: -tolerance, dy: -tolerance)
            let inner = r.insetBy(dx: tolerance, dy: tolerance)
            if !outer.contains(pt) { return false }
            if inner.width > 0 && inner.height > 0 && inner.contains(pt) { return false }
            return true
        case let .line(start, end):
            let ax = CGFloat(start.x), ay = CGFloat(start.y), bx = CGFloat(end.x), by = CGFloat(end.y)
            let dx = bx - ax, dy = by - ay
            let lenSq = dx * dx + dy * dy
            let t = lenSq > 1e-6 ? max(0, min(1, ((pt.x - ax) * dx + (pt.y - ay) * dy) / lenSq)) : 0
            let px = ax + t * dx, py = ay + t * dy
            return hypot(pt.x - px, pt.y - py) <= tolerance
        }
    }

    /// Pushes the active tab's selection into `canvasView` so the Select tool draws FastStone-style black dashed outlines.
    ///
    /// Recomputes view-space selection outlines (`.rect` or `.line`) for every selected id via
    /// `riftshot_session_selection_outline`, then invalidates the canvas.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab whose selection state changed.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `handleSelectHit(at:)` and after delete/reorder operations.
    func syncCanvasSelection(tab: EditorTabItem) {
        let ids = (tab.selectedAnnotationID.map { [$0] } ?? []) + tab.extraSelectedIDs
        let origin = canvasView.contentOrigin
        var outlines: [CanvasSelectionOutline] = []
        for id in ids {
            guard let outline = try? tab.session.selectionOutline(id: id) else { continue }
            switch outline {
            case let .rect(x, y, w, h):
                outlines.append(
                    .rect(NSRect(x: origin.x + CGFloat(x), y: origin.y + CGFloat(y), width: CGFloat(w), height: CGFloat(h)))
                )
            case let .line(start, end):
                outlines.append(
                    .line(
                        NSPoint(x: origin.x + CGFloat(start.x), y: origin.y + CGFloat(start.y)),
                        NSPoint(x: origin.x + CGFloat(end.x), y: origin.y + CGFloat(end.y))
                    )
                )
            }
        }
        canvasView.selectedOutlines = outlines
        var handles: [(String, CGPoint)] = []
        if ids.count == 1, let id = ids.first, let points = try? tab.session.resizeHandles(id: id) {
            handles = points.map { item in
                (
                    item.handle,
                    CGPoint(
                        x: origin.x + CGFloat(item.point.x),
                        y: origin.y + CGFloat(item.point.y)
                    )
                )
            }
        }
        canvasView.selectedHandles = handles
        canvasView.needsDisplay = true
    }

    /// Adds or removes `hit` from the shift-click selection.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab whose selection state is updated.
    ///   - hit: Annotation identifier under the pointer, or `nil` when clicking empty space.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyExtendedSelection(tab: tab, hit: hitID)`
    func applyExtendedSelection(tab: EditorTabItem, hit: UInt64?) {
        guard let hit else { return }
        if tab.selectedAnnotationID == hit {
            tab.selectedAnnotationID = tab.extraSelectedIDs.popLast()
            return
        }
        if let index = tab.extraSelectedIDs.firstIndex(of: hit) {
            tab.extraSelectedIDs.remove(at: index)
            return
        }
        if tab.selectedAnnotationID == nil {
            tab.selectedAnnotationID = hit
        } else {
            tab.extraSelectedIDs.append(hit)
        }
    }

    /// Finds the JSON dictionary of an annotation item's `kind` inside `session` by `id`.
    ///
    /// - Parameters:
    ///   - session: Target `AnnotationSessionBridge`.
    ///   - id: Annotation identifier to locate.
    /// - Returns: Parsed `kind` JSON dictionary, or `nil` if absent.
    /// - Throws: Never.
    /// - Example: `let kind = findAnnotationKindDict(in: tab.session, id: 1)`
    func findAnnotationKindDict(in session: AnnotationSessionBridge, id: UInt64) -> [String: Any]? {
        guard let data = try? session.snapshotJSON(),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = root["items"] as? [[String: Any]]
        else { return nil }
        for item in items {
            if let itemID = (item["id"] as? NSNumber)?.uint64Value, itemID == id {
                return item["kind"] as? [String: Any]
            }
        }
        return nil
    }

    /// Moves the currently selected annotation by `(dx, dy)` pixels via `riftshot-core`.
    ///
    /// - Parameters:
    ///   - dx: Horizontal delta in pixels.
    ///   - dy: Vertical delta in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called when dragging a selected annotation.
    func handleMoveSelected(dx: CGFloat, dy: CGFloat) {
        guard let tab = activeTab else { return }
        var ids: [UInt64] = []
        if let id = tab.selectedAnnotationID {
            ids.append(id)
        }
        ids.append(contentsOf: tab.extraSelectedIDs)
        guard !ids.isEmpty else { return }
        do {
            for id in ids {
                try tab.session.move(id: id, dx: Float(dx), dy: Float(dy))
            }
            if ids.count >= 2 || tab.beautifyConfig != nil {
                if ids.count == 1 {
                    _ = try? tab.session.patchDrag()
                }
                refreshRenderedImage()
                return
            }
            if let patch = try? tab.session.patchDrag() {
                if patch.width > 0 && patch.height > 0 {
                    let applied = canvasView.patchImage(
                        x: Int(patch.x),
                        y: Int(patch.y),
                        width: Int(patch.width),
                        height: Int(patch.height),
                        rgba: patch.rgba
                    )
                    if applied {
                        tab.cachedAnnotatedRGBA = nil
                        tab.cachedCGImage = nil
                        syncCanvasSelection(tab: tab)
                    } else {
                        refreshRenderedImage()
                    }
                } else {
                    syncCanvasSelection(tab: tab)
                }
            } else {
                refreshRenderedImage()
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Resizes the selected annotation through a named handle.
    ///
    /// - Parameters:
    ///   - handle: Snake-case resize handle name (e.g. `"bottom_right"`, `"line_start"`).
    ///   - dx: Horizontal delta in pixels.
    ///   - dy: Vertical delta in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called while dragging a selection handle.
    func handleResizeSelected(handle: String, dx: CGFloat, dy: CGFloat) {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        do {
            try tab.session.resize(id: id, handleName: handle, dx: Float(dx), dy: Float(dy))
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Applies one style-bar change to every selected stylable annotation.
    ///
    /// Color, stroke, and line style are independent: a color-only edit keeps each mark's current
    /// width and dash. Highlighter marks keep their translucent tint alpha. Their nib width stays
    /// unchanged unless `remapStroke` is true, in which case it follows `max(14, strokeSize * 4.5)`.
    ///
    /// - Parameters:
    ///   - recolor: When `true`, rewrite stroke, fill, or text colors from the toolbar well.
    ///   - remapStroke: When `true`, rewrite stroke and highlighter nib widths from the toolbar chip.
    ///   - remapLineStyle: When `true`, rewrite solid or dashed style from the toolbar chip.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyStyleToSelection(recolor: false, remapStroke: true)` after changing the stroke chip.
    func applyStyleToSelection(
        recolor: Bool = true,
        remapStroke: Bool = false,
        remapLineStyle: Bool = false
    ) {
        guard let tab = activeTab else { return }
        var ids = tab.selectedAnnotationID.map { [$0] } ?? []
        ids.append(contentsOf: tab.extraSelectedIDs)
        guard !ids.isEmpty else { return }
        do {
            try tab.session.beginGesture()
            for id in ids {
                guard var kind = findAnnotationKindDict(in: tab.session, id: id) else { continue }
                let type = kind["type"] as? String
                let colorKey: String? = switch type {
                case "rect", "ellipse": "stroke_color"
                case "step_number": "fill_color"
                case "text", "callout": "text_color"
                case "mask": "mask_color"
                case "line", "arrow", "pen", "highlighter": "color"
                default: nil
                }
                var changed = false
                if recolor, let colorKey {
                    var dto = RgbaColorDTO.from(nsColor: activeColor)
                    if type == "highlighter" {
                        let existingAlpha = ((kind["color"] as? [String: Any])?["a"] as? NSNumber)?
                            .uint8Value ?? 145
                        dto = RgbaColorDTO(
                            r: dto.r,
                            g: dto.g,
                            b: dto.b,
                            a: existingAlpha == 0 ? 145 : existingAlpha
                        )
                    }
                    kind[colorKey] = colorDict(dto)
                    changed = true
                }
                if recolor, (type == "text" || type == "callout"),
                   let text = kind["text"] as? String
                {
                    let fam = kind["font_family"] as? String
                    let fs = (kind["font_size"] as? NSNumber)?.doubleValue ?? Double(fontSize)
                    if let bmp = MacScreenCapture.rasterizeNativeText(
                        text,
                        fontFamily: fam,
                        fontSize: CGFloat(fs),
                        color: activeColor
                    ) {
                        kind["raster_bitmap"] = [
                            "width": bmp.width,
                            "height": bmp.height,
                            "rgba": bmp.rgba.base64EncodedString(),
                        ]
                        changed = true
                    }
                }
                if type == "rect" || type == "ellipse" || type == "line" || type == "arrow" {
                    if remapStroke {
                        kind["stroke_width"] = strokeSize
                        changed = true
                    }
                    if remapLineStyle {
                        kind["line_style"] = activeLineStyle
                        changed = true
                    }
                }
                if remapStroke, type == "pen" {
                    kind["stroke_width"] = strokeSize
                    changed = true
                }
                if remapStroke, type == "highlighter" {
                    kind["stroke_width"] = max(14, strokeSize * 4.5)
                    changed = true
                }
                guard changed else { continue }
                let json = try encodeDict(kind)
                try tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: json)
            }
            try tab.session.endGesture()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Selects every annotation whose geometry intersects the marquee rectangle.
    ///
    /// - Parameters:
    ///   - rect: Marquee rectangle in image coordinates.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after a Select-tool rubber-band drag.
    func selectAnnotations(in rect: NSRect) {
        guard let tab = activeTab,
              let data = try? tab.session.snapshotJSON(),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let items = root["items"] as? [[String: Any]]
        else { return }
        var selected: [UInt64] = []
        for item in items {
            guard let id = (item["id"] as? NSNumber)?.uint64Value,
                  let outline = try? tab.session.selectionOutline(id: id)
            else { continue }
            let frame: NSRect
            switch outline {
            case let .rect(x, y, w, h):
                frame = NSRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h))
            case let .line(start, end):
                frame = NSRect(
                    x: CGFloat(min(start.x, end.x)),
                    y: CGFloat(min(start.y, end.y)),
                    width: max(1.0, CGFloat(abs(end.x - start.x))),
                    height: max(1.0, CGFloat(abs(end.y - start.y)))
                )
            }
            if frame.intersects(rect) {
                selected.append(id)
            }
        }
        if selected.isEmpty {
            tab.selectedAnnotationID = nil
            tab.extraSelectedIDs.removeAll()
            syncCanvasSelection(tab: tab)
            return
        }
        tab.selectedAnnotationID = selected[0]
        tab.extraSelectedIDs = Array(selected.dropFirst())
        syncCanvasSelection(tab: tab)
        if let id = tab.selectedAnnotationID {
            syncStyleControlsIfTextSelected(tab: tab, id: id)
            syncStyleControlsIfShapeSelected(tab: tab, id: id)
        }
    }

    /// Syncs toolbar color, stroke, and dash controls to the selected shape annotation.
    ///
    /// Highlighter nib widths are not reversed onto the stroke chip: both the 2px and 3px
    /// presets store a 14px nib, so rewriting the chip would change later drawing.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab.
    ///   - id: Newly selected annotation ID.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `handleSelectHit(at:)` after a shape is selected.
    func syncStyleControlsIfShapeSelected(tab: EditorTabItem, id: UInt64) {
        guard let kind = findAnnotationKindDict(in: tab.session, id: id),
              let type = kind["type"] as? String
        else { return }
        let colorKey: String? = switch type {
        case "rect", "ellipse": "stroke_color"
        case "step_number": "fill_color"
        case "line", "arrow", "pen", "highlighter": "color"
        default: nil
        }
        guard let colorKey else { return }

        suppressStyleCallbacks = true
        defer { suppressStyleCallbacks = false }

        if let col = kind[colorKey] as? [String: Any],
           let r = (col["r"] as? NSNumber)?.doubleValue,
           let g = (col["g"] as? NSNumber)?.doubleValue,
           let b = (col["b"] as? NSNumber)?.doubleValue
        {
            let nsCol = NSColor(srgbRed: r / 255.0, green: g / 255.0, blue: b / 255.0, alpha: 1.0)
            activeColor = nsCol
            colorWell.color = nsCol
        }
        if type != "highlighter", let width = (kind["stroke_width"] as? NSNumber)?.floatValue {
            let idx = Self.nearestStrokePresetIndex(for: width)
            strokeSize = Self.strokePresets[idx]
            strokeDropdown.select(index: idx)
            canvasView.eraserNibDiameter = CoreBridge.eraserNibDiameter(for: strokeSize)
        }
        if let style = kind["line_style"] as? String, style == "solid" || style == "dashed" {
            activeLineStyle = style
            lineStyleDropdown.select(index: style == "dashed" ? 1 : 0)
        }
    }

    /// Syncs the shared toolbar to the active tab's current text or shape selection.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after switching tabs restores another tab's selection.
    func syncToolbarToActiveSelection() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID else { return }
        syncStyleControlsIfTextSelected(tab: tab, id: id)
        syncStyleControlsIfShapeSelected(tab: tab, id: id)
    }

    /// Returns the index in `strokePresets` closest to `size`.
    ///
    /// - Parameters:
    ///   - size: Toolbar stroke width in pixels.
    /// - Returns: Closest preset index.
    /// - Throws: Never.
    /// - Example: `EditorWindowController.nearestStrokePresetIndex(for: 8)` -> `3`
    static func nearestStrokePresetIndex(for size: Float) -> Int {
        var bestIdx = 0
        var bestDiff = Float.greatestFiniteMagnitude
        for (idx, preset) in strokePresets.enumerated() {
            let diff = abs(preset - size)
            if diff < bestDiff {
                bestDiff = diff
                bestIdx = idx
            }
        }
        return bestIdx
    }

    /// Opens one undo group for the selection drag that is about to start.
    ///
    /// A pending text restyle is written first, so its gesture cannot close the drag group early.
    /// The refresh keeps the live scroll and zoom, so the pointer sample from this mouse-down stays aligned.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session is reported with an alert.
    /// - Example: Called from `EditorCanvasView.mouseDown`.
    func beginSelectionDrag() {
        flushPendingTextStyleIfNeeded()
        guard let tab = activeTab else { return }
        do {
            try tab.session.beginGesture()
        } catch {
            NSAlert(error: error).runModal()
            return
        }
        if let id = tab.selectedAnnotationID, tab.extraSelectedIDs.isEmpty {
            try? tab.session.beginDrag(id: id)
        }
    }

    /// Closes the undo group opened for the current selection drag.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session is reported with an alert.
    /// - Example: Called from `EditorCanvasView.mouseUp`.
    func endSelectionDrag() {
        guard let tab = activeTab else { return }
        try? tab.session.endDrag()
        do {
            try tab.session.endGesture()
        } catch {
            NSAlert(error: error).runModal()
        }
        if tab.beautifyConfig != nil || !tab.extraSelectedIDs.isEmpty {
            refreshRenderedImage()
        } else {
            syncCanvasSelection(tab: tab)
        }
    }

    /// Returns a view-space dashed preview for the unselected annotation under `pt`.
    ///
    /// - Parameters:
    ///   - pt: Pointer location in image pixels.
    /// - Returns: View-space outline, or `nil` when nothing unselected is under the pointer.
    /// - Throws: Never.
    /// - Example: Called from `EditorCanvasView.updateSelectionHover`.
    func hoverPreviewOutline(at pt: CGPoint) -> CanvasSelectionOutline? {
        guard let tab = activeTab else { return nil }
        let mag = max(canvasView.enclosingScrollView?.magnification ?? 1.0, 0.01)
        let hitTol = Float(min(32.0, max(3.0, 8.0 / mag)))
        guard let id = try? tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: hitTol)
        else { return nil }
        let selected = (tab.selectedAnnotationID.map { [$0] } ?? []) + tab.extraSelectedIDs
        if selected.contains(id) { return nil }
        guard let outline = try? tab.session.selectionOutline(id: id) else { return nil }
        let origin = canvasView.contentOrigin
        switch outline {
        case let .rect(x, y, w, h):
            return .rect(NSRect(
                x: origin.x + CGFloat(x),
                y: origin.y + CGFloat(y),
                width: CGFloat(w),
                height: CGFloat(h)
            ))
        case let .line(start, end):
            return .line(
                NSPoint(x: origin.x + CGFloat(start.x), y: origin.y + CGFloat(start.y)),
                NSPoint(x: origin.x + CGFloat(end.x), y: origin.y + CGFloat(end.y))
            )
        }
    }

    /// Nudges the current selection by `(dx, dy)` image pixels as one undo step.
    ///
    /// - Parameters:
    ///   - dx: Horizontal nudge in image pixels.
    ///   - dy: Vertical nudge in image pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from arrow-key handling on the canvas.
    func nudgeSelected(dx: CGFloat, dy: CGFloat) {
        guard let tab = activeTab else { return }
        let ids = (tab.selectedAnnotationID.map { [$0] } ?? []) + tab.extraSelectedIDs
        guard !ids.isEmpty else { return }
        do {
            try tab.session.beginGesture()
            for id in ids {
                try tab.session.move(id: id, dx: Float(dx), dy: Float(dy))
            }
            try tab.session.endGesture()
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Re-rasterizes a resized text or callout at the final font size, then closes the undo group.
    ///
    /// Handle drags bilinear-scale the previous bitmap for live preview. Replacing that bitmap on
    /// mouse-up keeps repeated resizes sharp.
    ///
    /// - Parameters:
    ///   - handle: Snake-case handle that was dragged.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `EditorCanvasView.mouseUp` after a handle drag.
    func finishSelectedTextResize(handle: String) {
        guard let tab = activeTab, let id = tab.selectedAnnotationID,
              var kind = findAnnotationKindDict(in: tab.session, id: id),
              let type = kind["type"] as? String,
              type == "text" || type == "callout",
              let text = kind["text"] as? String
        else {
            endSelectionDrag()
            return
        }
        let family = kind["font_family"] as? String
        let size = (kind["font_size"] as? NSNumber)?.floatValue ?? fontSize
        let color: NSColor = {
            guard let col = kind["text_color"] as? [String: Any],
                  let r = (col["r"] as? NSNumber)?.doubleValue,
                  let g = (col["g"] as? NSNumber)?.doubleValue,
                  let b = (col["b"] as? NSNumber)?.doubleValue,
                  let a = (col["a"] as? NSNumber)?.doubleValue
            else { return activeColor }
            return NSColor(srgbRed: r / 255.0, green: g / 255.0, blue: b / 255.0, alpha: a / 255.0)
        }()
        if let bmp = MacScreenCapture.rasterizeNativeText(
            text,
            fontFamily: family,
            fontSize: CGFloat(size),
            color: color
        ) {
            let oldW = ((kind["raster_bitmap"] as? [String: Any])?["width"] as? NSNumber)?.floatValue
                ?? Float(bmp.width)
            let oldH = ((kind["raster_bitmap"] as? [String: Any])?["height"] as? NSNumber)?.floatValue
                ?? Float(bmp.height)
            var x = (kind["x"] as? NSNumber)?.floatValue ?? 0
            var y = (kind["y"] as? NSNumber)?.floatValue ?? 0
            if handle == "top_left" || handle == "left" || handle == "bottom_left" {
                x -= Float(bmp.width) - oldW
            }
            if handle == "top_left" || handle == "top" || handle == "top_right" {
                y -= Float(bmp.height) - oldH
            }
            kind["x"] = x
            kind["y"] = y
            kind["raster_bitmap"] = [
                "width": bmp.width,
                "height": bmp.height,
                "rgba": bmp.rgba.base64EncodedString(),
            ]
            if let json = try? encodeDict(kind) {
                try? tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: json)
            }
        }
        endSelectionDrag()
        refreshRenderedImage()
    }

    /// Parses and applies a user-entered font size string (such as `"24"` or `"24px"`) clamped to `8...200`.
    ///
    /// After an inline editor commits or cancels, the next field commit only refreshes
    /// the displayed size so a rounded field value cannot restyle the annotation.
    ///
    /// - Parameters:
    ///   - raw: Raw text from `fontSizeInput`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyFontSizeString("24px")`
    func applyFontSizeString(_ raw: String) {
        if ignoreNextFontSizeFieldCommit {
            ignoreNextFontSizeFieldCommit = false
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
            fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
            return
        }
        let cleaned = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "px", with: "", options: .caseInsensitive)
            .replacingOccurrences(of: "pt", with: "", options: .caseInsensitive)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if let val = Float(cleaned), val.isFinite {
            let next = max(8.0, min(200.0, val))
            let unchanged = abs(next - fontSize) < 0.01
            fontSize = next
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
            fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
            if !unchanged {
                updateSelectedTextAnnotationIfNeeded()
            }
        } else {
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
        }
    }

    /// Returns the index in `fontSizePresets` closest to `size`.
    ///
    /// - Parameters:
    ///   - size: Target character height.
    /// - Returns: Closest preset index.
    /// - Throws: Never.
    /// - Example: `EditorWindowController.nearestFontSizePresetIndex(for: 20)` -> `4`
    static func nearestFontSizePresetIndex(for size: Float) -> Int {
        var bestIdx = 0
        var bestDiff = Float.greatestFiniteMagnitude
        for (idx, preset) in fontSizePresets.enumerated() {
            let diff = abs(Float(preset) - size)
            if diff < bestDiff {
                bestDiff = diff
                bestIdx = idx
            }
        }
        return bestIdx
    }

    /// Re-renders the active tab's composited image from `riftshot-core` and updates `canvasView`.
    ///
    /// The live scroll and zoom are stored first. Reloading the canvas restores those values,
    /// so a restyle does not jump the viewport back to an older saved position.
    /// An unfinished stroke or drag stays active when the canvas geometry is unchanged.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after every annotation mutation or undo/redo.
    func refreshRenderedImage() {
        saveCurrentTabScrollOrigin()
        reloadActiveTabCanvas(reRender: true, resetTransientGesture: false)
    }
}