import AppKit
import Foundation

extension EditorWindowController {
    /// Mounts the inline WYSIWYG text editor at `anchor` canvas pixels and routes its async commit callback.
    ///
    /// When the user confirms input, `commit` builds and persists the annotation into the active tab;
    /// cancelling drops the gesture without modifying the session.
    ///
    /// - Parameters:
    ///   - anchor: Drag start / click position in image pixels.
    ///   - width: Preferred editable width in pixels.
    ///   - height: Preferred editable height in pixels.
    ///   - style: `TextBoxStyleBridge` for the committed annotation.
    ///   - initialText: Prefill string when re-editing an existing annotation.
    ///   - fontFamily: Optional font family override; `nil` uses the toolbar family.
    ///   - fontSize: Optional font size override; `nil` uses the toolbar size.
    ///   - isCallout: `true` when the overlay is editing a callout bubble.
    ///   - commit: Async closure persisting the annotation from typed text, family, and size.
    /// - Returns: None.
    /// - Throws: Never; commit errors are presented in an `NSAlert`.
    /// - Example: Called for the `.text` and `.callout` tool cases.
    func presentInlineTextEditor(
        anchor: CGPoint,
        width: CGFloat,
        height: CGFloat,
        style: TextBoxStyleBridge,
        initialText: String = "",
        fontFamily: String? = nil,
        fontSize: Float? = nil,
        isCallout: Bool = false,
        commit: @escaping (String, String?, Float) throws -> Void
    ) {
        flushPendingTextStyleIfNeeded()
        for subview in canvasView.subviews {
            if let existing = subview as? InlineTextEditorOverlay {
                existing.commit()
            }
        }
        inlineEditorBaselineFontSize = self.fontSize
        ignoreNextFontSizeFieldCommit = false
        let overlay = InlineTextEditorOverlay(
            fontFamily: fontFamily ?? activeFontFamily,
            fontSize: CGFloat(fontSize ?? self.fontSize),
            color: activeColor,
            style: style,
            isCallout: isCallout
        )
        overlay.onCommit = { [weak self] result in
            self?.armIgnoreNextFontSizeFieldCommitIfNeeded()
            self?.inlineEditorBaselineFontSize = nil
            self?.syncToolbarAfterTextPrompt(fontFamily: result.fontFamily, fontSize: result.fontSize)
            do {
                try commit(result.text ?? "", result.fontFamily, result.fontSize)
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        overlay.onBeforeCommit = { [weak self] in
            self?.flushPendingFontSizeInputIfNeeded()
        }
        overlay.onBeforeCancel = { [weak self] in
            self?.discardPendingFontSizeInputIfNeeded()
        }
        overlay.onCancel = { [weak self] in
            self?.setStatusText(L.tr("editor.status.none_selected"))
        }
        overlay.shouldKeepEditingOnOutsideClick = { [weak self] event in
            self?.inlineEditorShouldKeepOpen(for: event) ?? false
        }
        overlay.start(
            on: canvasView,
            anchor: anchor,
            width: width,
            height: height,
            initialText: initialText
        )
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
                "rgba": bmp.rgba.base64EncodedString(),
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



    /// Maps a canonical snake-case `TextBoxStyle` string to its `TextBoxStyleBridge` counterpart.
    ///
    /// - Parameters:
    ///   - raw: Style identifier (`"transparent_halo"`, `"solid_pill"`, or `"light_card"`).
    /// - Returns: Matching `TextBoxStyleBridge` (defaults to `.lightCard`).
    /// - Throws: Never.
    /// - Example: `textBoxStyleBridge(for: "solid_pill")` -> `.solidPill`
    func textBoxStyleBridge(for raw: String) -> TextBoxStyleBridge {
        switch raw {
        case "transparent_halo": return .transparentHalo
        case "solid_pill": return .solidPill
        default: return .lightCard
        }
    }

    /// Returns whether the active tab's primary selected annotation is a `text` or `callout` item.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if the selected annotation is `"text"` or `"callout"`.
    /// - Throws: Never.
    /// - Example: `if isSelectedTextOrCallout() { updateSelectedTextAnnotationIfNeeded() }`
    func isSelectedTextOrCallout() -> Bool {
        guard let tab = activeTab,
              let id = tab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              let type = kind["type"] as? String
        else { return false }
        return type == "text" || type == "callout"
    }

    /// Inspects `tab.session` snapshot for `id` and syncs toolbar font/size/color/callout controls if it is a Text or Callout annotation.
    ///
    /// - Parameters:
    ///   - tab: Active editor tab.
    ///   - id: Newly selected annotation ID.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `handleSelectHit(at:)`.
    func syncStyleControlsIfTextSelected(tab: EditorTabItem, id: UInt64) {
        guard let kind = findAnnotationKindDict(in: tab.session, id: id),
              let type = kind["type"] as? String,
              type == "text" || type == "callout"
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
        if type == "callout", let styleStr = kind["style"] as? String {
            activeCalloutStyle = styleStr
            let idx = ["transparent_halo", "solid_pill", "light_card"].firstIndex(of: styleStr) ?? 2
            calloutStyleDropdown.select(index: idx)
        }
    }

    /// Schedules a delayed restyle of the currently selected Text or Callout annotation.
    ///
    /// The pending restyle keeps the annotation id and toolbar style from this moment.
    /// If another text annotation already has a pending restyle, that earlier restyle is
    /// flushed first so it is not cancelled.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after changing `fontFamilyDropdown`, `fontSizeInput`, `calloutStyleDropdown`, or `colorWell`.
    func updateSelectedTextAnnotationIfNeeded() {
        guard !suppressStyleCallbacks,
              !hasActiveInlineTextEditor(),
              let targetTab = activeTab,
              let targetID = targetTab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: targetTab.session, id: targetID),
              let type = kind["type"] as? String,
              type == "text" || type == "callout"
        else { return }

        if let pending = pendingTextStyleRestyle,
           pending.tabID != targetTab.id || pending.id != targetID
        {
            flushPendingTextStyleIfNeeded()
        }

        pendingTextStyleRestyle = PendingTextStyleRestyle(
            tabID: targetTab.id,
            id: targetID,
            fontFamily: activeFontFamily,
            fontSize: fontSize,
            color: activeColor,
            calloutStyle: activeCalloutStyle
        )

        let apply = { [weak self] in
            guard let self else { return }
            self.styleDebounceWorkItem = nil
            self.applyPendingTextStyleIfNeeded()
        }
        styleDebounceWorkItem?.cancel()
        let workItem = DispatchWorkItem(block: apply)
        styleDebounceWorkItem = workItem
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.6, execute: workItem)
    }

    /// Returns whether an in-canvas text or callout editor is currently mounted.
    ///
    /// - Parameters: None.
    /// - Returns: `true` while an `InlineTextEditorOverlay` is a canvas subview.
    /// - Throws: Never.
    /// - Example: `if hasActiveInlineTextEditor() { return }`
    func hasActiveInlineTextEditor() -> Bool {
        activeInlineTextEditor() != nil
    }

    /// Returns the mounted in-canvas text or callout editor, if one is open.
    ///
    /// - Parameters: None.
    /// - Returns: The live `InlineTextEditorOverlay`, or `nil` when none is mounted.
    /// - Throws: Never.
    /// - Example: `activeInlineTextEditor()?.restoreTypingFocus()`
    func activeInlineTextEditor() -> InlineTextEditorOverlay? {
        canvasView.subviews.compactMap { $0 as? InlineTextEditorOverlay }.first
    }

    /// Returns whether an outside click landed on the style bar and should leave the overlay open.
    ///
    /// - Parameters:
    ///   - event: Mouse-down event delivered to the overlay monitor.
    /// - Returns: `true` when the click hit the style row, including font, size, color, and callout chips.
    /// - Throws: Never.
    /// - Example: Called from the overlay outside-click monitor.
    func inlineEditorShouldKeepOpen(for event: NSEvent) -> Bool {
        guard let content = window?.contentView else { return false }
        // `hitTest` expects a point in the receiver's superview coordinates.
        let point = content.superview?.convert(event.locationInWindow, from: nil) ?? event.locationInWindow
        guard let hit = content.hitTest(point) else { return false }
        return hit === styleScroll || hit.isDescendant(of: styleScroll)
    }

    /// Applies the current toolbar text style to the live overlay.
    ///
    /// The annotation under the overlay stays unchanged until the overlay commits.
    ///
    /// - Parameters:
    ///   - restoreFocus: When `true`, returns typing focus to the overlay. Color-panel edits pass `false`.
    /// - Returns: `true` when an overlay was updated.
    /// - Throws: Never.
    /// - Example: Called after a font, size, color, or callout-style chip change.
    @discardableResult
    func applyToolbarStyleToActiveInlineEditorIfNeeded(restoreFocus: Bool = true) -> Bool {
        guard let overlay = activeInlineTextEditor() else { return false }
        let calloutStyle: TextBoxStyleBridge? = overlay.isCallout
            ? textBoxStyleBridge(for: activeCalloutStyle)
            : nil
        overlay.applyLiveStyle(
            fontFamily: activeFontFamily,
            fontSize: CGFloat(fontSize),
            color: activeColor,
            style: calloutStyle
        )
        if restoreFocus {
            overlay.restoreTypingFocus()
        }
        return true
    }

    /// Applies a typed custom font size to the live overlay before it commits.
    ///
    /// An outside click can commit the overlay before `fontSizeInput` ends editing.
    /// Flushing first keeps that typed size on the committed annotation.
    /// A field that still shows the rounded current size is left alone, so a
    /// fractional handle size is not snapped on commit.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from the overlay `onBeforeCommit` handler.
    func flushPendingFontSizeInputIfNeeded() {
        let displayed = "\(Int(fontSize.rounded()))"
        let raw = fontSizeInput.textField.stringValue
            .trimmingCharacters(in: .whitespacesAndNewlines)
        // The field shows a rounded size. Leave a fractional handle size alone
        // unless the user actually typed a different value.
        if raw != displayed {
            applyFontSizeString(raw)
        }
        _ = applyToolbarStyleToActiveInlineEditorIfNeeded(restoreFocus: false)
    }

    /// Drops an uncommitted custom font size when the overlay is cancelled.
    ///
    /// The toolbar size is restored to the value from when the overlay opened, and
    /// the field is reset first so a later focus-loss commit cannot restyle the
    /// annotation that the cancelled edit left unchanged.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from the overlay `onBeforeCancel` handler.
    func discardPendingFontSizeInputIfNeeded() {
        if let baseline = inlineEditorBaselineFontSize {
            fontSize = baseline
        }
        inlineEditorBaselineFontSize = nil
        armIgnoreNextFontSizeFieldCommitIfNeeded()
        fontSizeInput.textField.stringValue = "\(Int(fontSize.rounded()))"
        fontSizeDropdown.select(index: Self.nearestFontSizePresetIndex(for: fontSize))
    }

    /// Ignores the size field's imminent focus-loss commit when that field is still editing.
    ///
    /// An outside click can commit or cancel the overlay before the size field ends
    /// editing. Skipping that later commit keeps a rounded field value from restyling
    /// the annotation. If the field is not editing, the next size change still applies.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after the overlay commits or cancels.
    func armIgnoreNextFontSizeFieldCommitIfNeeded() {
        ignoreNextFontSizeFieldCommit = fontSizeInput.textField.currentEditor() != nil
    }

    /// Applies any delayed text or callout restyle immediately.
    ///
    /// The restyle is written to the annotation captured when the debounce was scheduled,
    /// using the toolbar style from that same moment. A completed restyle leaves no pending
    /// work, so a later tab switch, close, or export does not rewrite the annotation again.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called before switching tabs so a pending font change is not lost.
    func flushPendingTextStyleIfNeeded() {
        guard pendingTextStyleRestyle != nil else { return }
        styleDebounceWorkItem?.cancel()
        styleDebounceWorkItem = nil
        applyPendingTextStyleIfNeeded()
    }

    /// Commits any in-canvas text or callout overlay before the workspace changes.
    ///
    /// Tab switches, closes, Copy, Save, and stitch exports must land the typed
    /// string on the current tab first. A missing overlay is a no-op.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; commit errors are presented by the overlay callback.
    /// - Example: Called before switching tabs so typed text stays on that screenshot.
    func commitInlineEditorIfNeeded() {
        for subview in canvasView.subviews {
            if let overlay = subview as? InlineTextEditorOverlay {
                overlay.commit()
            }
        }
    }

    /// Writes the captured toolbar style onto the annotation that scheduled the debounce.
    ///
    /// Geometry and text are re-read from the session so a move during the delay is kept.
    /// If that annotation is gone, the pending restyle is dropped.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; session errors are shown in an alert.
    /// - Example: Called by the delayed text-style debounce and by `flushPendingTextStyleIfNeeded`.
    func applyPendingTextStyleIfNeeded() {
        guard let pending = pendingTextStyleRestyle else { return }
        if hasActiveInlineTextEditor() {
            return
        }
        pendingTextStyleRestyle = nil
        guard let tab = tabs.first(where: { $0.id == pending.tabID }),
              let kind = findAnnotationKindDict(in: tab.session, id: pending.id),
              let type = kind["type"] as? String,
              type == "text" || type == "callout",
              let text = kind["text"] as? String,
              let x = (kind["x"] as? NSNumber)?.floatValue,
              let y = (kind["y"] as? NSNumber)?.floatValue
        else { return }
        let tailTip: CGPoint? = {
            guard type == "callout",
                  let tip = kind["tail_tip"] as? [String: Any],
                  let tx = (tip["x"] as? NSNumber)?.doubleValue,
                  let ty = (tip["y"] as? NSNumber)?.doubleValue
            else { return nil }
            return CGPoint(x: tx, y: ty)
        }()
        applySelectedTextStyleNow(
            tab: tab,
            id: pending.id,
            type: type,
            text: text,
            x: x,
            y: y,
            tailTip: tailTip,
            fontFamily: pending.fontFamily,
            fontSize: pending.fontSize,
            color: pending.color,
            calloutStyle: pending.calloutStyle
        )
    }

    /// Writes one captured toolbar text style onto a text or callout annotation.
    ///
    /// - Parameters:
    ///   - tab: Tab that owns the annotation.
    ///   - id: Annotation identifier.
    ///   - type: `"text"` or `"callout"`.
    ///   - text: Current annotation string.
    ///   - x: Annotation origin X in image pixels.
    ///   - y: Annotation origin Y in image pixels.
    ///   - tailTip: Callout tail tip, or `nil` for plain text.
    ///   - fontFamily: Font family captured for this restyle.
    ///   - fontSize: Font size captured for this restyle.
    ///   - color: Text color captured for this restyle.
    ///   - calloutStyle: Callout bubble preset captured for this restyle.
    /// - Returns: None.
    /// - Throws: Never; session errors are shown in an alert.
    /// - Example: Called by `applyPendingTextStyleIfNeeded`.
    func applySelectedTextStyleNow(
        tab: EditorTabItem,
        id: UInt64,
        type: String,
        text: String,
        x: Float,
        y: Float,
        tailTip: CGPoint?,
        fontFamily: String?,
        fontSize: Float,
        color: NSColor,
        calloutStyle: String
    ) {
        do {
            try tab.session.beginGesture()
            let updatedJSON: String
            if type == "callout", let tip = tailTip {
                updatedJSON = try buildCalloutAnnotationJSON(
                    x: x,
                    y: y,
                    text: text,
                    fontFamily: fontFamily,
                    fontSize: fontSize,
                    color: color,
                    tailTip: tip,
                    style: calloutStyle
                )
            } else {
                updatedJSON = try buildTextAnnotationJSON(
                    x: x,
                    y: y,
                    text: text,
                    fontFamily: fontFamily,
                    fontSize: fontSize,
                    color: color
                )
            }
            try tab.session.updateAnnotationJSONCoalesced(id: id, kindJSON: updatedJSON)
            try tab.session.endGesture()
            tabBar.reload(tabs: tabs, activeTabID: activeTabID)
            if activeTab?.id == tab.id {
                refreshRenderedImage()
            } else {
                tab.cachedCGImage = nil
                tab.cachedAnnotatedRGBA = nil
            }
            let fontName = fontFamily ?? L.tr("editor.font_default")
            setStatusText(
                L.tr("editor.status.text_updated", ["font": fontName, "size": "\(Int(fontSize.rounded()))"])
            )
        } catch {
            NSAlert(error: error).runModal()
        }
    }


    /// Selects the Text or Callout under `pt` when the pointer hits editable text.
    ///
    /// - Parameters:
    ///   - pt: Click location in image pixels.
    /// - Returns: `true` when a Text or Callout annotation was selected.
    /// - Throws: Never.
    /// - Example: `if selectExistingTextOrCallout(at: pt) { return }`
    func selectExistingTextOrCallout(at pt: CGPoint) -> Bool {
        guard let tab = activeTab else { return false }
        let mag = max(canvasView.enclosingScrollView?.magnification ?? 1.0, 0.01)
        let hitTol = Float(min(32.0, max(3.0, 8.0 / mag)))
        guard let id = try? tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: hitTol),
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              let type = kind["type"] as? String,
              type == "text" || type == "callout"
        else { return false }
        tab.extraSelectedIDs.removeAll()
        tab.selectedAnnotationID = id
        syncCanvasSelection(tab: tab)
        syncStyleControlsIfTextSelected(tab: tab, id: id)
        setStatusText(L.tr("editor.status.selected", ["id": "\(id)"]))
        return true
    }

    /// Selects and reopens the Text or Callout under `pt`.
    ///
    /// - Parameters:
    ///   - pt: Double-click location in image pixels.
    /// - Returns: `true` when the inline editor was opened for that annotation.
    /// - Throws: Never.
    /// - Example: `if editTextOrCallout(at: pt) { return }`
    func editTextOrCallout(at pt: CGPoint) -> Bool {
        if !selectExistingTextOrCallout(at: pt) {
            guard activeTool != .select, undoClickCommitCoveringText(near: pt) else {
                return false
            }
        }
        lastClickCommit = nil
        editSelectedText()
        return true
    }

    /// Returns the session undo depth stored in the current snapshot.
    ///
    /// - Parameters:
    ///   - session: Session whose history counts are read.
    /// - Returns: Undo count, or `0` when the snapshot cannot be parsed.
    /// - Throws: Never.
    /// - Example: `sessionUndoCount(tab.session)`
    func sessionUndoCount(_ session: AnnotationSessionBridge) -> Int {
        guard let data = try? session.snapshotJSON(),
              let root = try? JSONSerialization.jsonObject(with: data) as? [String: Any],
              let count = (root["undo_count"] as? NSNumber)?.intValue
        else { return 0 }
        return count
    }

    /// Undoes a click-sized annotation only when it is covering text that the double-click should reopen.
    ///
    /// - Parameters:
    ///   - pt: Double-click location in image pixels.
    /// - Returns: `true` when the covering click was undone and the text or callout was selected.
    /// - Throws: Never.
    /// - Example: `if undoClickCommitCoveringText(near: pt) { ... }`
    func undoClickCommitCoveringText(near pt: CGPoint) -> Bool {
        guard let tab = activeTab, let commit = lastClickCommit else { return false }
        let mag = max(canvasView.enclosingScrollView?.magnification ?? 1.0, 0.01)
        let tol = min(32.0, max(3.0, 8.0 / mag))
        guard hypot(commit.point.x - pt.x, commit.point.y - pt.y) <= tol else { return false }
        guard tab.id == commit.tabID,
              tab.selectedAnnotationID == commit.id,
              sessionUndoCount(tab.session) == commit.undoCount,
              (try? tab.session.hitTest(x: Float(pt.x), y: Float(pt.y), tolerance: Float(tol))) == commit.id
        else { return false }
        do {
            _ = try tab.session.undo()
            if selectExistingTextOrCallout(at: pt) {
                lastClickCommit = nil
                return true
            }
            _ = try tab.session.redo()
            tab.extraSelectedIDs.removeAll()
            tab.selectedAnnotationID = commit.id
            syncCanvasSelection(tab: tab)
            refreshRenderedImage()
            return false
        } catch {
            lastClickCommit = nil
            return false
        }
    }

    /// Opens the text prompt pre-filled with the selected Text or Callout annotation for re-editing.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked on double-click over a selected Text or Callout annotation.
    func editSelectedText() {
        flushPendingTextStyleIfNeeded()
        guard let tab = activeTab, let id = tab.selectedAnnotationID,
              let kind = findAnnotationKindDict(in: tab.session, id: id),
              let type = kind["type"] as? String,
              type == "text" || type == "callout",
              let text = kind["text"] as? String,
              let x = (kind["x"] as? NSNumber)?.floatValue,
              let y = (kind["y"] as? NSNumber)?.floatValue
        else { return }
        let family = kind["font_family"] as? String
        let size = (kind["font_size"] as? NSNumber)?.floatValue ?? fontSize
        let styleStr = (kind["style"] as? String) ?? activeCalloutStyle
        let tailTip: CGPoint? = {
            guard type == "callout",
                  let tip = kind["tail_tip"] as? [String: Any],
                  let tx = (tip["x"] as? NSNumber)?.doubleValue,
                  let ty = (tip["y"] as? NSNumber)?.doubleValue
            else { return nil }
            return CGPoint(x: tx, y: ty)
        }()
        let style = textBoxStyleBridge(for: styleStr)
        let bitmap = kind["raster_bitmap"] as? [String: Any]
        let bmpW = CGFloat((bitmap?["width"] as? NSNumber)?.doubleValue ?? 0)
        let bmpH = CGFloat((bitmap?["height"] as? NSNumber)?.doubleValue ?? 0)
        let outline = try? tab.session.selectionOutline(id: id)
        let outlineW: CGFloat
        let outlineH: CGFloat
        if case let .rect(_, _, w, h) = outline {
            outlineW = CGFloat(w)
            outlineH = CGFloat(h)
        } else {
            outlineW = 0
            outlineH = 0
        }
        let bubbleW = type == "callout" ? bmpW + 12 : max(bmpW + 12, outlineW)
        let bubbleH = type == "callout" ? bmpH + 12 : max(bmpH + 12, outlineH)
        presentInlineTextEditor(
            anchor: CGPoint(x: CGFloat(x), y: CGFloat(y)),
            width: max(220, bubbleW),
            height: max(CGFloat(size) + 12, bubbleH),
            style: type == "callout" ? style : .transparentHalo,
            initialText: text,
            fontFamily: family,
            fontSize: size,
            isCallout: type == "callout"
        ) { [weak self] newText, newFamily, newSize in
            guard let self,
                  !newText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            else { return }
            let json: String
            if type == "callout", let tip = tailTip {
                json = try self.buildCalloutAnnotationJSON(
                    x: x,
                    y: y,
                    text: newText,
                    fontFamily: newFamily ?? family,
                    fontSize: newSize,
                    color: self.activeColor,
                    tailTip: tip,
                    style: self.activeCalloutStyle
                )
            } else {
                json = try self.buildTextAnnotationJSON(
                    x: x,
                    y: y,
                    text: newText,
                    fontFamily: newFamily ?? family,
                    fontSize: newSize,
                    color: self.activeColor
                )
            }
            try tab.session.updateAnnotationJSON(id: id, kindJSON: json)
            self.tabBar.reload(tabs: self.tabs, activeTabID: self.activeTabID)
            self.refreshRenderedImage()
        }
    }

}
