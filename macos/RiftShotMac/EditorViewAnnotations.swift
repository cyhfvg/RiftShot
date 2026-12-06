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
        guard let tab = activeTab, let first = points.first, let last = points.last else { return }
        let color = RgbaColorDTO.from(nsColor: activeColor)
        let minX = Float(min(first.x, last.x))
        let minY = Float(min(first.y, last.y))
        let width = Float(abs(last.x - first.x))
        let height = Float(abs(last.y - first.y))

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
                try tab.session.crop(x: Int32(minX), y: Int32(minY), width: UInt32(width), height: UInt32(height))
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
                jsonPayload = try encodeDict([
                    "type": "line",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(last.x), "y": Float(last.y)],
                    "color": colorDict(color),
                    "stroke_width": strokeSize,
                    "line_style": activeLineStyle,
                ])
            case .arrow:
                jsonPayload = try encodeDict([
                    "type": "arrow",
                    "start": ["x": Float(first.x), "y": Float(first.y)],
                    "end": ["x": Float(last.x), "y": Float(last.y)],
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
                    commit: { [self] text, family, size in
                        jsonPayload = try buildTextAnnotationJSON(
                            x: Float(first.x),
                            y: Float(first.y),
                            text: text,
                            fontFamily: family,
                            fontSize: size,
                            color: activeColor
                        )
                    }
                )
            case .callout:
                guard width >= 24 && height >= 12 else { return }
                // Drag starts at the target control (tail tip) and ends where the
                // bubble body should appear; the bubble anchors at the drag end.
                presentInlineTextEditor(
                    anchor: first,
                    width: max(160, CGFloat(width)),
                    height: max(24, CGFloat(height)),
                    style: .lightCard,
                    commit: { [self] text, family, size in
                        jsonPayload = try buildCalloutAnnotationJSON(
                            x: minX, y: minY,
                            text: text,
                            fontFamily: family,
                            fontSize: size,
                            color: activeColor,
                            tailTip: first,
                            style: activeCalloutStyle
                        )
                    }
                )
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
                let added = try tab.session.addAnnotationJSON(json)
                tab.selectedAnnotationID = added.id
                tab.extraSelectedIDs.removeAll()
                setStatusText(
                    L.tr("editor.status.added", ["id": "\(added.id)", "next": "\(added.next_step_number)"])
                )
                tab.isDirty = true
                refreshRenderedImage()
            }
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Mounts the inline WYSIWYG text editor at `anchor` canvas pixels and routes its commit callback.
    ///
    /// The overlay commits through `commit` (which assigns `jsonPayload` inside the enclosing
    /// `do` block so the shared add/refresh tail runs unchanged); cancelling leaves the payload
    /// `nil` and the gesture is dropped.
    ///
    /// - Parameters:
    ///   - anchor: Drag start / click position in image pixels.
    ///   - width: Preferred editable width in pixels.
    ///   - height: Preferred editable height in pixels.
    ///   - style: `TextBoxStyleBridge` for the committed annotation.
    ///   - commit: Builds the JSON payload from the typed text, family, and size.
    /// - Returns: None.
    /// - Throws: Never; payload serialization errors surface in the enclosing `catch`.
    /// - Example: Called for the `.text` and `.callout` tool cases.
    func presentInlineTextEditor(
        anchor: CGPoint,
        width: CGFloat,
        height: CGFloat,
        style: TextBoxStyleBridge,
        commit: @escaping (String, String?, Float) throws -> Void
    ) {
        let overlay = InlineTextEditorOverlay(
            fontFamily: activeFontFamily,
            fontSize: CGFloat(fontSize),
            color: activeColor,
            style: style
        )
        overlay.onCommit = { [weak self] result in
            self?.syncToolbarAfterTextPrompt(fontFamily: result.fontFamily, fontSize: result.fontSize)
            do {
                try commit(result.text ?? "", result.fontFamily, result.fontSize)
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        overlay.onCancel = { [weak self] in
            self?.setStatusText(L.tr("editor.status.none_selected"))
        }
        overlay.start(on: canvasView, anchor: anchor, width: width, height: height)
    }

    /// Synchronizes toolbar font family & font size controls after confirming text input.
    ///
    /// - Parameters:
    ///   - fontFamily: Chosen font family name (`nil` for System Default).
    ///   - fontSize: Chosen font size in pixels.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `syncToolbarAfterTextPrompt(fontFamily: "Menlo", fontSize: 24)`
    func syncToolbarAfterTextPrompt(fontFamily: String?, fontSize newSize: Float) {
        suppressStyleCallbacks = true
        defer { suppressStyleCallbacks = false }
        activeFontFamily = fontFamily
        fontSize = newSize
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)
        fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
        fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
    }

    /// Builds a JSON payload for a native-rasterized `AnnotationKind::Text` preserving chosen font family and size.
    ///
    /// - Parameters:
    ///   - x: Anchor X coordinate in pixels.
    ///   - y: Anchor Y coordinate in pixels.
    ///   - text: UTF-8 text content.
    ///   - fontFamily: Optional macOS font family name (`nil` uses system font).
    ///   - fontSize: Character size in pixels/points.
    ///   - color: Foreground `NSColor`.
    /// - Returns: Serialized JSON string ready for `riftshot_session_add_json` / `update_json`.
    /// - Throws: `CoreBridgeError` if JSON serialization fails.
    /// - Example: `let json = try buildTextAnnotationJSON(x: 20, y: 20, text: "Hi", fontFamily: "Menlo", fontSize: 24, color: .red)`
    func buildTextAnnotationJSON(
        x: Float,
        y: Float,
        text: String,
        fontFamily: String?,
        fontSize: Float,
        color: NSColor
    ) throws -> String {
        let dtoColor = RgbaColorDTO.from(nsColor: color)
        var dict: [String: Any] = [
            "type": "text",
            "x": x,
            "y": y,
            "text": text,
            "font_size": fontSize,
            "text_color": colorDict(dtoColor),
            "padding": Float(6),
            "corner_radius": Float(4),
        ]
        if let fam = fontFamily, !fam.isEmpty {
            dict["font_family"] = fam
        }
        if let bmp = MacScreenCapture.rasterizeNativeText(
            text,
            fontFamily: fontFamily,
            fontSize: CGFloat(fontSize),
            color: color
        ) {
            dict["raster_bitmap"] = [
                "width": bmp.width,
                "height": bmp.height,
                "rgba": bmp.rgba.map { Int($0) },
            ]
        }
        return try encodeDict(dict)
    }

    /// Builds the JSON payload for a `Callout` speech-bubble annotation.
    ///
    /// - Parameters:
    ///   - x: Bubble body anchor X in pixels.
    ///   - y: Bubble body anchor Y in pixels.
    ///   - text: UTF-8 bubble text.
    ///   - fontFamily: Optional macOS font family name.
    ///   - fontSize: Character size in pixels.
    ///   - color: Foreground `NSColor`.
    ///   - tailTip: Apex point the bubble tail points at.
    /// - Returns: Serialized JSON string ready for `riftshot_session_add_json`.
    /// - Throws: `CoreBridgeError` if JSON serialization fails.
    /// - Example: `try buildCalloutAnnotationJSON(x: 20, y: 20, text: "Hi", fontFamily: nil, fontSize: 24, color: .red, tailTip: CGPoint(x: 5, y: 5))`
    func buildCalloutAnnotationJSON(
        x: Float,
        y: Float,
        text: String,
        fontFamily: String?,
        fontSize: Float,
        color: NSColor,
        tailTip: CGPoint,
        style: String
    ) throws -> String {
        let dtoColor = RgbaColorDTO.from(nsColor: color)
        var dict: [String: Any] = [
            "type": "callout",
            "x": x,
            "y": y,
            "text": text,
            "font_size": fontSize,
            "text_color": colorDict(dtoColor),
            "padding": Float(6),
            "corner_radius": Float(8),
            "style": style,
            "tail_tip": ["x": Float(tailTip.x), "y": Float(tailTip.y)],
        ]
        if let fam = fontFamily, !fam.isEmpty {
            dict["font_family"] = fam
        }
        if let bmp = MacScreenCapture.rasterizeNativeText(
            text,
            fontFamily: fontFamily,
            fontSize: CGFloat(fontSize),
            color: color
        ) {
            dict["raster_bitmap"] = [
                "width": bmp.width,
                "height": bmp.height,
                "rgba": bmp.rgba.base64EncodedString(),
            ]
        }
        return try encodeDict(dict)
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
            let hit = try tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: 8.0)
            if extend {
                applyExtendedSelection(tab: tab, hit: hit)
            } else {
                tab.extraSelectedIDs.removeAll()
                tab.selectedAnnotationID = hit
            }
            syncCanvasSelection(tab: tab)
            let selectedCount = (tab.selectedAnnotationID == nil ? 0 : 1) + tab.extraSelectedIDs.count
            if let id = tab.selectedAnnotationID {
                syncStyleControlsIfTextSelected(tab: tab, id: id)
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
        let pad = EditorCanvasView.pedestalPadding
        var outlines: [CanvasSelectionOutline] = []
        for id in ids {
            guard let outline = try? tab.session.selectionOutline(id: id) else { continue }
            switch outline {
            case let .rect(x, y, w, h):
                outlines.append(
                    .rect(NSRect(x: pad + CGFloat(x), y: pad + CGFloat(y), width: CGFloat(w), height: CGFloat(h)))
                )
            case let .line(start, end):
                outlines.append(
                    .line(
                        NSPoint(x: pad + CGFloat(start.x), y: pad + CGFloat(start.y)),
                        NSPoint(x: pad + CGFloat(end.x), y: pad + CGFloat(end.y))
                    )
                )
            }
        }
        canvasView.selectedOutlines = outlines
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

    /// Inspects `tab.session` snapshot for `id` and syncs toolbar font/size/color controls if it is a Text annotation.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab.
    ///   - id: Newly selected annotation ID.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `handleSelectHit(at:)`.
    func syncStyleControlsIfTextSelected(tab: EditorTabItem, id: UInt64) {
        guard let kind = findAnnotationKindDict(in: tab.session, id: id),
              (kind["type"] as? String) == "text"
        else { return }

        suppressStyleCallbacks = true
        defer { suppressStyleCallbacks = false }

        if let fs = (kind["font_size"] as? NSNumber)?.floatValue {
            fontSize = max(8.0, min(200.0, fs))
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
            fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
        }
        let fam = kind["font_family"] as? String
        activeFontFamily = (fam?.isEmpty == false) ? fam : nil
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)

        if let col = kind["text_color"] as? [String: Any],
           let r = (col["r"] as? NSNumber)?.doubleValue,
           let g = (col["g"] as? NSNumber)?.doubleValue,
           let b = (col["b"] as? NSNumber)?.doubleValue,
           let a = (col["a"] as? NSNumber)?.doubleValue
        {
            let nsCol = NSColor(srgbRed: r / 255.0, green: g / 255.0, blue: b / 255.0, alpha: a / 255.0)
            activeColor = nsCol
            colorWell.color = nsCol
        }
    }

    /// Re-rasterizes and updates the currently selected Text annotation live when font family, size, or color changes.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after changing `fontFamilyDropdown`, `fontSizeInput`, or `colorWell`.
    func updateSelectedTextAnnotationIfNeeded() {
        guard !suppressStyleCallbacks,
              let tab = activeTab,
              let id = tab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              (kind["type"] as? String) == "text",
              let text = kind["text"] as? String,
              let x = (kind["x"] as? NSNumber)?.floatValue,
              let y = (kind["y"] as? NSNumber)?.floatValue
        else { return }

        let apply = { [weak self] in
            guard let self, let tab = self.activeTab, let id = tab.selectedAnnotationID else { return }
            do {
                try tab.session.beginGesture()
                let updatedJSON = try self.buildTextAnnotationJSON(
                    x: x,
                    y: y,
                    text: text,
                    fontFamily: self.activeFontFamily,
                    fontSize: self.fontSize,
                    color: self.activeColor
                )
                try tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: updatedJSON)
                try tab.session.endGesture()
                tab.isDirty = true
                self.refreshRenderedImage()
                let fontName = self.activeFontFamily ?? L.tr("editor.font_default")
                self.setStatusText(
                    L.tr("editor.status.text_updated", ["font": fontName, "size": "\(Int(self.fontSize.rounded()))"])
                )
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        styleDebounceWorkItem?.cancel()
        let workItem = DispatchWorkItem(block: apply)
        styleDebounceWorkItem = workItem
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: workItem)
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
            if ids.count >= 2 {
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
            if let patch = try? tab.session.patchDrag() {
                if patch.width > 0 && patch.height > 0 {
                    _ = canvasView.patchImage(
                        x: Int(patch.x),
                        y: Int(patch.y),
                        width: Int(patch.width),
                        height: Int(patch.height),
                        rgba: patch.rgba
                    )
                }
            }
            tab.isDirty = true
            syncCanvasSelection(tab: tab)
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Opens one undo group for the selection drag that is about to start.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. A closed session is reported with an alert.
    /// - Example: Called from `EditorCanvasView.mouseDown`.

    /// Opens the text prompt pre-filled with the selected Text annotation for inline re-editing.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked on double-click over a selected Text annotation.
    func editSelectedText() {
        guard let tab = activeTab, let id = tab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              (kind["type"] as? String) == "text",
              let text = kind["text"] as? String,
              let x = (kind["x"] as? NSNumber)?.floatValue,
              let y = (kind["y"] as? NSNumber)?.floatValue
        else { return }
        let family = kind["font_family"] as? String
        let size = (kind["font_size"] as? NSNumber)?.floatValue ?? fontSize
        guard let prompt = EditorTextPromptPanel.runModal(
            installedFontFamilies: installedFontFamilies,
            initialFontFamily: family,
            initialFontSize: size,
            textColor: activeColor,
            initialText: text
        ) else { return }
        syncToolbarAfterTextPrompt(fontFamily: prompt.fontFamily, fontSize: prompt.fontSize)
        do {
            let json = try buildTextAnnotationJSON(
                x: x,
                y: y,
                text: prompt.text,
                fontFamily: prompt.fontFamily,
                fontSize: prompt.fontSize,
                color: activeColor
            )
            try tab.session.updateAnnotationJSON(id: id, kindJSON: json)
            tab.isDirty = true
            refreshRenderedImage()
        } catch {
            NSAlert(error: error).runModal()
        }
    }

    /// Applies the active color, stroke width, and line style to every selected stylable annotation.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after changing color, stroke, or dash controls.
    func applyStyleToSelection() {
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
                case "line", "arrow", "pen", "highlighter", "text": "color"
                default: nil
                }
                if let colorKey {
                    kind[colorKey] = colorDict(RgbaColorDTO.from(nsColor: activeColor))
                }
                if type == "rect" || type == "ellipse" || type == "line" || type == "arrow" {
                    kind["stroke_width"] = strokeSize
                    kind["line_style"] = activeLineStyle
                }
                if type == "pen" || type == "highlighter" {
                    kind["stroke_width"] = strokeSize
                }
                let json = try encodeDict(kind)
                try tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: json)
            }
            try tab.session.endGesture()
            tab.isDirty = true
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
                  let kind = item["kind"] as? [String: Any],
                  let type = kind["type"] as? String
            else { continue }
            let frame: NSRect? = switch type {
            case "rect", "ellipse", "mosaic_rect", "blur_rect", "spotlight", "mask":
                if let x = (kind["x"] as? NSNumber)?.floatValue,
                   let y = (kind["y"] as? NSNumber)?.floatValue,
                   let w = (kind["width"] as? NSNumber)?.floatValue,
                   let h = (kind["height"] as? NSNumber)?.floatValue
                { NSRect(x: CGFloat(x), y: CGFloat(y), width: CGFloat(w), height: CGFloat(h)) } else { nil }
            case "line", "arrow":
                if let s = kind["start"] as? [String: Any], let e = kind["end"] as? [String: Any],
                   let x0 = (s["x"] as? NSNumber)?.floatValue,
                   let y0 = (s["y"] as? NSNumber)?.floatValue,
                   let x1 = (e["x"] as? NSNumber)?.floatValue,
                   let y1 = (e["y"] as? NSNumber)?.floatValue
                {
                    NSRect(x: CGFloat(min(x0, x1)), y: CGFloat(min(y0, y1)),
                           width: CGFloat(abs(x1 - x0)), height: CGFloat(abs(y1 - y0)))
                } else { nil }
            case "step_number":
                if let c = kind["center"] as? [String: Any],
                   let x = (c["x"] as? NSNumber)?.floatValue,
                   let y = (c["y"] as? NSNumber)?.floatValue
                { NSRect(x: CGFloat(x), y: CGFloat(y), width: 1, height: 1) } else { nil }
            case "text":
                if let x = (kind["x"] as? NSNumber)?.floatValue,
                   let y = (kind["y"] as? NSNumber)?.floatValue
                { NSRect(x: CGFloat(x), y: CGFloat(y), width: 20, height: 20) } else { nil }
            default: nil
            }
            if let frame, frame.intersects(rect) {
                selected.append(id)
            }
        }
        if selected.isEmpty { return }
        tab.selectedAnnotationID = selected[0]
        tab.extraSelectedIDs = Array(selected.dropFirst())
        syncCanvasSelection(tab: tab)
    }

    func beginSelectionDrag() {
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
        syncCanvasSelection(tab: tab)
    }

    /// Parses and applies a user-entered font size string (such as `"24"` or `"24px"`) clamped to `8...200`.
    ///
    /// - Parameters:
    ///   - raw: Raw text from `fontSizeInput`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyFontSizeString("24px")`
    func applyFontSizeString(_ raw: String) {
        let cleaned = raw
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .replacingOccurrences(of: "px", with: "", options: .caseInsensitive)
            .replacingOccurrences(of: "pt", with: "", options: .caseInsensitive)
            .trimmingCharacters(in: .whitespacesAndNewlines)
        if let val = Float(cleaned), val.isFinite {
            fontSize = max(8.0, min(200.0, val))
            fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
            fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
            updateSelectedTextAnnotationIfNeeded()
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
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after every annotation mutation or undo/redo.
    func refreshRenderedImage() {
        reloadActiveTabCanvas(reRender: true)
    }
}