import AppKit
import Foundation

extension EditorWindowController {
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

}
