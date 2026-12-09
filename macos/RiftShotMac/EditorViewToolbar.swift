import AppKit
import Foundation

extension EditorWindowController {
    /// Builds the light Parchment tab bar, Parchment `sub-nav` tool/style surface, `#f5f5f7` Parchment canvas,
    /// and Parchment `floating-sticky-bar` bottom action bar.
    ///
    /// - Parameters:
    ///   - win: Target `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    func setupUI(in win: NSWindow) {
        let root = AppleTileView(backgroundColor: DesignColors.canvasParchment)
        root.translatesAutoresizingMaskIntoConstraints = true
        root.frame = win.contentView?.bounds ?? .zero
        root.autoresizingMask = [.width, .height]

        tabBar.translatesAutoresizingMaskIntoConstraints = false

        // Row 2: Parchment `sub-nav` hosting responsive flow-wrapping tool chips + independent style controls
        let subNavTile = AppleTileView(
            backgroundColor: DesignColors.canvasParchment,
            bottomHairline: DesignColors.hairline
        )

        var orderedTools: [NSView] = []
        for tool in EditorTool.allCases {
            let label = L.tr(tool.i18nKey)
            let btn = AppleActionButton(
                title: label,
                style: .optionChip(selected: tool == activeTool),
                size: .compact
            ) { [weak self] in
                self?.selectTool(tool)
            }
            btn.toolTip = label
            toolButtons[tool] = btn
            orderedTools.append(btn)
        }
        toolFlow.setArrangedSubviews(orderedTools)

        colorWell.color = activeColor
        colorWell.target = self
        colorWell.action = #selector(colorChanged(_:))
        colorWell.translatesAutoresizingMaskIntoConstraints = false
        colorWell.widthAnchor.constraint(equalToConstant: 34).isActive = true
        colorWell.heightAnchor.constraint(equalToConstant: 24).isActive = true

        strokeDropdown.setOptions(
            Self.strokePresets.map { AppleDropdownOption(title: "\(Int($0))px", value: "\(Int($0))") },
            selectedIndex: 1
        )
        strokeDropdown.widthAnchor.constraint(equalToConstant: 72).isActive = true
        strokeDropdown.onSelect = { [weak self] idx, _ in
            guard let self else { return }
            let clamped = max(0, min(Self.strokePresets.count - 1, idx))
            self.strokeSize = Self.strokePresets[clamped]
            self.canvasView.eraserNibDiameter = CoreBridge.eraserNibDiameter(for: self.strokeSize)
            self.applyStyleToSelection()
        }

        populateLineStyleDropdown()
        lineStyleDropdown.widthAnchor.constraint(equalToConstant: 96).isActive = true
        lineStyleDropdown.onSelect = { [weak self] idx, _ in
            guard let self else { return }
            self.activeLineStyle = idx == 1 ? "dashed" : "solid"
            self.applyStyleToSelection()
        }

        fontFamilyDropdown.widthAnchor.constraint(equalToConstant: 184).isActive = true
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)
        fontFamilyDropdown.onSelect = { [weak self] _, opt in
            guard let self else { return }
            self.activeFontFamily = opt.value.isEmpty ? nil : opt.value
            self.updateSelectedTextAnnotationIfNeeded()
            self.window?.makeFirstResponder(self.canvasView)
        }

        fontSizeDropdown.setOptions(
            Self.fontSizePresets.map { AppleDropdownOption(title: "\($0)px", value: "\($0)") },
            selectedIndex: Self.nearestFontSizePresetIndex(for: fontSize)
        )
        fontSizeDropdown.widthAnchor.constraint(equalToConstant: 72).isActive = true
        fontSizeDropdown.onSelect = { [weak self] idx, _ in
            guard let self, idx >= 0, idx < Self.fontSizePresets.count else { return }
            self.fontSize = Float(Self.fontSizePresets[idx])
            self.fontSizeInput.textField.stringValue = "\(Self.fontSizePresets[idx])"
            self.updateSelectedTextAnnotationIfNeeded()
            self.window?.makeFirstResponder(self.canvasView)
        }

        fontSizeInput.widthAnchor.constraint(equalToConstant: 52).isActive = true
        fontSizeInput.onCommit = { [weak self] raw in
            guard let self else { return }
            self.applyFontSizeString(raw)
            self.window?.makeFirstResponder(self.canvasView)
        }

        calloutStyleDropdown.setOptions(
            [
                AppleDropdownOption(title: L.tr("editor.callout_style.halo"), value: "transparent_halo"),
                AppleDropdownOption(title: L.tr("editor.callout_style.pill"), value: "solid_pill"),
                AppleDropdownOption(title: L.tr("editor.callout_style.card"), value: "light_card"),
            ],
            selectedIndex: 2
        )
        calloutStyleDropdown.widthAnchor.constraint(equalToConstant: 96).isActive = true
        calloutStyleDropdown.onSelect = { [weak self] _, opt in
            guard let self else { return }
            self.activeCalloutStyle = opt.value
            self.updateSelectedTextAnnotationIfNeeded()
            self.window?.makeFirstResponder(self.canvasView)
        }

        let makeStyleGroup: ([NSView]) -> NSStackView = { views in
            let stack = NSStackView(views: views)
            stack.orientation = .horizontal
            stack.alignment = .centerY
            stack.spacing = 6
            stack.translatesAutoresizingMaskIntoConstraints = false
            return stack
        }
        let strokeGroup = makeStyleGroup([strokeLabel, strokeDropdown])
        let fontGroup = makeStyleGroup([fontLabel, fontFamilyDropdown])
        let fontSizeGroup = makeStyleGroup([fontSizeLabel, fontSizeDropdown, fontSizeInput])

        styleFlow.setArrangedSubviews([
            colorWell,
            strokeGroup,
            lineStyleDropdown,
            fontGroup,
            fontSizeGroup,
            calloutStyleDropdown,
        ])

        subNavTile.addSubview(toolFlow)
        subNavTile.addSubview(styleFlow)

        NSLayoutConstraint.activate([
            toolFlow.topAnchor.constraint(equalTo: subNavTile.topAnchor),
            toolFlow.leadingAnchor.constraint(equalTo: subNavTile.leadingAnchor),
            toolFlow.trailingAnchor.constraint(equalTo: subNavTile.trailingAnchor),

            styleFlow.topAnchor.constraint(equalTo: toolFlow.bottomAnchor),
            styleFlow.leadingAnchor.constraint(equalTo: subNavTile.leadingAnchor),
            styleFlow.trailingAnchor.constraint(equalTo: subNavTile.trailingAnchor),
            styleFlow.bottomAnchor.constraint(equalTo: subNavTile.bottomAnchor),
        ])

        // Center Parchment Studio Canvas (`#f5f5f7`)
        scrollView.translatesAutoresizingMaskIntoConstraints = false
        scrollView.hasVerticalScroller = true
        scrollView.hasHorizontalScroller = true
        scrollView.autohidesScrollers = true
        scrollView.borderType = .noBorder
        scrollView.drawsBackground = true
        scrollView.backgroundColor = DesignColors.canvasParchment
        scrollView.documentView = canvasView
        scrollView.allowsMagnification = true
        scrollView.minMagnification = 0.1
        scrollView.maxMagnification = 8

        // Bottom Bar (`floating-sticky-bar`: `#f5f5f7` + 1px `#e0e0e0` top hairline)
        let bottomTile = AppleTileView(
            backgroundColor: DesignColors.canvasParchment,
            topHairline: DesignColors.hairline
        )

        undoBtn.onPress = { [weak self] in
            self?.performUndo()
            self?.window?.makeFirstResponder(self?.canvasView)
        }
        redoBtn.onPress = { [weak self] in
            self?.performRedo()
            self?.window?.makeFirstResponder(self?.canvasView)
        }
        delBtn.onPress = { [weak self] in
            self?.deleteSelected()
            self?.window?.makeFirstResponder(self?.canvasView)
        }
        frontBtn.onPress = { [weak self] in
            self?.bringSelectedToFront()
            self?.window?.makeFirstResponder(self?.canvasView)
        }
        backBtn.onPress = { [weak self] in
            self?.sendSelectedToBack()
            self?.window?.makeFirstResponder(self?.canvasView)
        }
        copyBtn.onPress = { [weak self] in
            self?.copyComposited(allowOptionOverride: true)
        }
        stitchBtn.onPress = { [weak self] in self?.sendToStitch() }
        stitchTabsBtn.onPress = { [weak self] in self?.stitchAllOpenTabs() }
        beautifyBtn.onPress = { [weak self] in self?.toggleBeautifyDrawer() }
        saveBtn.keyEquivalent = "\r"
        saveBtn.onPress = { [weak self] in
            self?.saveComposited(allowOptionOverride: true)
        }

        statusLabel.lineBreakMode = .byTruncatingTail
        statusLabel.setContentCompressionResistancePriority(.defaultLow, for: .horizontal)

        let bottomSpacer = NSView()
        bottomSpacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        undoBtn.setContentCompressionResistancePriority(.required, for: .horizontal)
        redoBtn.setContentCompressionResistancePriority(.required, for: .horizontal)
        copyBtn.setContentCompressionResistancePriority(.required, for: .horizontal)
        saveBtn.setContentCompressionResistancePriority(.required, for: .horizontal)
        moreActionsBtn.setContentCompressionResistancePriority(.required, for: .horizontal)
        moreActionsBtn.onPress = { [weak self] in self?.showMoreActionsMenu() }

        let bottomBar = NSStackView(views: [
            undoBtn,
            redoBtn,
            delBtn,
            frontBtn,
            backBtn,
            moreActionsBtn,
            statusLabel,
            bottomSpacer,
            beautifyBtn,
            stitchBtn,
            stitchTabsBtn,
            copyBtn,
            saveBtn,
        ])
        bottomBar.setVisibilityPriority(.detachOnlyIfNecessary, for: backBtn)
        bottomBar.setVisibilityPriority(.detachOnlyIfNecessary, for: frontBtn)
        bottomBar.setVisibilityPriority(.detachOnlyIfNecessary, for: delBtn)
        bottomBar.setVisibilityPriority(.detachOnlyIfNecessary, for: stitchBtn)
        bottomBar.setVisibilityPriority(.detachOnlyIfNecessary, for: beautifyBtn)
        bottomBar.setVisibilityPriority(.detachOnlyIfNecessary, for: statusLabel)
        bottomBar.orientation = .horizontal
        bottomBar.alignment = .centerY
        bottomBar.spacing = 6
        bottomBar.translatesAutoresizingMaskIntoConstraints = false
        bottomTile.addSubview(bottomBar)
        beautifyPanel.isHidden = true
        beautifyPanel.onConfigChange = { [weak self] newConfig in
            self?.applyBeautifyConfig(newConfig)
        }

        root.addSubview(tabBar)
        root.addSubview(subNavTile)
        root.addSubview(scrollView)
        root.addSubview(beautifyPanel)
        root.addSubview(bottomTile)

        let toFooter = scrollView.bottomAnchor.constraint(equalTo: bottomTile.topAnchor)
        let toDrawer = scrollView.bottomAnchor.constraint(equalTo: beautifyPanel.topAnchor)
        scrollBottomToFooter = toFooter
        scrollBottomToDrawer = toDrawer

        NSLayoutConstraint.activate([
            tabBar.topAnchor.constraint(equalTo: root.topAnchor),
            tabBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            tabBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            subNavTile.topAnchor.constraint(equalTo: tabBar.bottomAnchor),
            subNavTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            subNavTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            scrollView.topAnchor.constraint(equalTo: subNavTile.bottomAnchor),
            scrollView.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            scrollView.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            toFooter,

            beautifyPanel.bottomAnchor.constraint(equalTo: bottomTile.topAnchor),
            beautifyPanel.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            beautifyPanel.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            bottomTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bottomTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bottomTile.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            bottomTile.heightAnchor.constraint(equalToConstant: 56),

            bottomBar.leadingAnchor.constraint(equalTo: bottomTile.leadingAnchor, constant: 12),
            bottomBar.trailingAnchor.constraint(equalTo: bottomTile.trailingAnchor, constant: -12),
            bottomBar.centerYAnchor.constraint(equalTo: bottomTile.centerYAnchor),
        ])

        win.contentView = root
    }

    /// Populates `lineStyleDropdown` with localized Solid and Dashed options while preserving selection.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateLineStyleDropdown()`
    func populateLineStyleDropdown() {
        lineStyleDropdown.setOptions(
            [
                AppleDropdownOption(title: L.tr("editor.line_style.solid"), value: "solid"),
                AppleDropdownOption(title: L.tr("editor.line_style.dashed"), value: "dashed"),
            ],
            selectedIndex: activeLineStyle == "dashed" ? 1 : 0
        )
    }

    /// Populates `fontFamilyDropdown` with localized `"System Default"` followed by installed macOS families.
    ///
    /// - Parameters:
    ///   - selectedFamily: Optional currently selected font family name (`nil` selects System Default).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `populateFontFamilyDropdown(selectedFamily: activeFontFamily)`
    func populateFontFamilyDropdown(selectedFamily: String?) {
        var opts = [AppleDropdownOption(title: L.tr("editor.font_default"), value: "")]
        var selectedIdx = 0
        for (idx, fam) in installedFontFamilies.enumerated() {
            opts.append(AppleDropdownOption(title: fam, value: fam))
            if fam == selectedFamily {
                selectedIdx = idx + 1
            }
        }
        fontFamilyDropdown.setOptions(opts, selectedIndex: selectedIdx)
    }

    /// Applies `finePrint` muted styling to `statusLabel`.
    ///
    /// - Parameters:
    ///   - text: Status hint string.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `setStatusText("Copied composited image")`
    func setStatusText(_ text: String) {
        statusLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            text,
            color: DesignColors.inkMuted48,
            tabularDigits: true
        )
    }

    /// Updates all window titles, button captions, font labels, and status hints to the active language & shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    func refreshLocalizedStrings() {
        for (tool, btn) in toolButtons {
            btn.title = L.tr(tool.i18nKey)
        }
        strokeLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.stroke_size"),
            color: DesignColors.inkMuted48
        )
        fontLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.font_family"),
            color: DesignColors.inkMuted48
        )
        fontSizeLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            L.tr("editor.font_size"),
            color: DesignColors.inkMuted48
        )
        populateLineStyleDropdown()
        populateFontFamilyDropdown(selectedFamily: activeFontFamily)

        undoBtn.title = L.tr("editor.undo")
        redoBtn.title = L.tr("editor.redo")
        delBtn.title = L.tr("editor.delete")
        frontBtn.title = L.tr("editor.front")
        backBtn.title = L.tr("editor.back")
        copyBtn.title = L.tr("editor.copy")
        copyBtn.toolTip = AppStateManager.shared.copyTooltipText()
        stitchBtn.title = L.tr("editor.send_to_stitch")
        saveBtn.title = L.tr("editor.save")
        saveBtn.toolTip = AppStateManager.shared.saveTooltipText()
        beautifyBtn.title = L.tr("editor.beautify.title")
        beautifyPanel.refreshLocalizedStrings()

        updateWindowTitleAndStitchTabsState()
        refreshReadyStatusLabel()
        toolFlow.reflow()
        styleFlow.reflow()
    }

    /// Toggles the compact Beautify drawer above the bottom bar.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by `beautifyBtn`.
    func toggleBeautifyDrawer() {
        let show = beautifyPanel.isHidden
        beautifyPanel.isHidden = !show
        if show {
            scrollBottomToFooter?.isActive = false
            scrollBottomToDrawer?.isActive = true
            syncBeautifyPanel(for: activeTab)
        } else {
            scrollBottomToDrawer?.isActive = false
            scrollBottomToFooter?.isActive = true
        }
    }

    /// Mirrors `tab`'s remembered beautify configuration into the drawer controls.
    ///
    /// - Parameters:
    ///   - tab: Active panel tab whose configuration should be mirrored (`nil` clears the drawer).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `selectTab`, `addTab`, and `toggleBeautifyDrawer`.
    func syncBeautifyPanel(for tab: EditorTabItem?) {
        guard let tab else {
            beautifyPanel.config = BeautifyConfigDTO()
            beautifyPanel.enabled = false
            beautifyBtn.buttonStyle = .optionChip(selected: false)
            return
        }
        let cfg = tab.beautifyConfig ?? BeautifyConfigDTO()
        let isOn = tab.beautifyConfig != nil
        beautifyPanel.config = cfg
        beautifyPanel.enabled = isOn
        beautifyBtn.buttonStyle = .optionChip(selected: isOn)
    }

    /// Stores a drawer-edited configuration on the active tab (or clears it when disabled) and refreshes the canvas.
    ///
    /// - Parameters:
    ///   - newConfig: Configuration edited in the Beautify drawer.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `beautifyPanel.onConfigChange`.
    func applyBeautifyConfig(_ newConfig: BeautifyConfigDTO) {
        guard let tab = activeTab else { return }
        if beautifyPanel.enabled {
            tab.beautifyConfig = newConfig
            beautifyBtn.buttonStyle = .optionChip(selected: true)
        } else {
            tab.beautifyConfig = nil
            beautifyBtn.buttonStyle = .optionChip(selected: false)
        }
        tabBar.reload(tabs: tabs, activeTabID: activeTabID)
        beautifyDebounceWorkItem?.cancel()
        let work = DispatchWorkItem { [weak self, weak tab] in
            guard let self, let tab, self.activeTab?.id == tab.id else { return }
            do {
                let raw: CoreImageData
                if let cached = tab.cachedAnnotatedRGBA {
                    raw = cached
                } else {
                    let fresh = try tab.session.renderRGBA()
                    tab.cachedAnnotatedRGBA = fresh
                    raw = fresh
                }
                let display = try self.framedOutput(for: tab, raw: raw)
                tab.cachedCGImage = display.toCGImage()
                self.reloadActiveTabCanvas(reRender: false)
            } catch {
                NSAlert(error: error).runModal()
            }
        }
        beautifyDebounceWorkItem = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.016, execute: work)
    }


    /// Refreshes the window caption and updates `stitchTabsBtn` caption and enabled state (`tabs.count >= 2`).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateWindowTitleAndStitchTabsState()`
    func updateWindowTitleAndStitchTabsState() {
        let canStitchTabs = tabs.count >= 2
        stitchTabsBtn.isHidden = !canStitchTabs
        stitchTabsBtn.isEnabled = canStitchTabs
        stitchTabsBtn.title = canStitchTabs
            ? L.tr("editor.stitch_tabs_count", ["count": "\(tabs.count)"])
            : L.tr("editor.stitch_tabs")

        guard let tab = activeTab else {
            window?.title = L.tr("app.name")
            return
        }
        if tabs.count > 1, let idx = tabs.firstIndex(where: { $0.id == tab.id }) {
            window?.title = L.tr(
                "editor.window_title_tabs",
                [
                    "title": tab.title,
                    "width": "\(tab.session.width)",
                    "height": "\(tab.session.height)",
                    "index": "\(idx + 1)",
                    "total": "\(tabs.count)",
                ]
            )
        } else {
            window?.title = L.tr(
                "editor.window_title",
                ["width": "\(tab.session.width)", "height": "\(tab.session.height)"]
            )
        }
    }

    /// Updates `statusLabel` with the localized ready hint showing active tool and Undo/Copy shortcuts.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshReadyStatusLabel()`
    func refreshReadyStatusLabel() {
        let undoShort = AppStateManager.shared.shortcutDisplay("editor_undo")
        let copyShort = AppStateManager.shared.shortcutDisplay("editor_copy")
        setStatusText(
            L.tr(
                "editor.status.ready",
                ["tool": L.tr(activeTool.i18nKey), "undo": undoShort, "copy": copyShort]
            )
        )
    }

    /// Connects tab bar and canvas gesture callbacks to `EditorWindowController` handlers.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init`.
    func wireCallbacks() {
        tabBar.onSelectTab = { [weak self] id in
            self?.selectTab(id: id)
        }
        tabBar.onCloseTab = { [weak self] id in
            self?.closeTab(id: id)
        }
        tabBar.onMoveTab = { [weak self] id, index in
            self?.moveTab(id: id, to: index)
        }
        canvasView.onToolGestureFinished = { [weak self] points in
            self?.commitToolGesture(points: points)
        }
        canvasView.onSelectHitTest = { [weak self] pt in
            self?.handleSelectHit(at: pt) ?? false
        }
        canvasView.onMoveSelected = { [weak self] dx, dy in
            self?.handleMoveSelected(dx: dx, dy: dy)
        }
        canvasView.onBeginSelectionDrag = { [weak self] in
            self?.beginSelectionDrag()
        }
        canvasView.onExportDragFile = { [weak self] in
            self?.exportDragFile()
        }
        canvasView.onEndSelectionDrag = { [weak self] in
            self?.endSelectionDrag()
        }
        canvasView.onResizeSelected = { [weak self] handle, dx, dy in
            self?.handleResizeSelected(handle: handle, dx: dx, dy: dy)
        }
        canvasView.onDoubleClick = { [weak self] in
            self?.editSelectedText()
        }
        canvasView.onMarqueeSelect = { [weak self] rect in
            self?.selectAnnotations(in: rect)
        }
        canvasView.onUndoShortcut = { [weak self] in self?.performUndo() }
        canvasView.onRedoShortcut = { [weak self] in self?.performRedo() }
        canvasView.onDeleteShortcut = { [weak self] in self?.deleteSelected() }
        canvasView.onRotateShortcut = { [weak self] in self?.transformActiveTab(flip: false) }
        canvasView.onFlipShortcut = { [weak self] in self?.transformActiveTab(flip: true) }
        canvasView.onCopyShortcut = { [weak self] in self?.handleCopyShortcut() }
        canvasView.onSaveShortcut = { [weak self] in self?.saveComposited(allowOptionOverride: false) }
        canvasView.onSendToStitchShortcut = { [weak self] in self?.sendToStitch() }
        canvasView.onCloseTabShortcut = { [weak self] in
            if let id = self?.activeTab?.id {
                self?.closeTab(id: id)
            }
        }
        canvasView.onEscapeShortcut = { [weak self] in
            guard let self else { return }
            if self.canvasView.subviews.contains(where: { $0 is InlineTextEditorOverlay }) {
                return
            }
            if self.canvasView.cancelActiveGestureIfNeeded() {
                return
            }
            if !self.beautifyPanel.isHidden {
                self.toggleBeautifyDrawer()
                return
            }
            if let tab = self.activeTab,
               tab.selectedAnnotationID != nil || !tab.extraSelectedIDs.isEmpty {
                tab.selectedAnnotationID = nil
                tab.extraSelectedIDs.removeAll()
                self.syncCanvasSelection(tab: tab)
                self.setStatusText(L.tr("editor.status.none_selected"))
                return
            }
            self.window?.performClose(nil)
        }
        canvasView.onZoomCommand = { [weak self] command in
            self?.applyCanvasZoom(command)
        }
    }

    /// Switches the active annotation tool and updates `configurator-option-chip` selected states.
    ///
    /// - Parameters:
    ///   - tool: Newly chosen `EditorTool`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `selectTool(.arrow)`
    func selectTool(_ tool: EditorTool) {
        activeTool = tool
        canvasView.eraserNibDiameter = CoreBridge.eraserNibDiameter(for: strokeSize)
        canvasView.activeTool = tool
        window?.invalidateCursorRects(for: canvasView)
        for (t, btn) in toolButtons {
            btn.buttonStyle = .optionChip(selected: t == tool)
        }
        setStatusText(L.tr("editor.status.tool", ["tool": L.tr(tool.i18nKey)]))
        window?.makeFirstResponder(canvasView)
    }

    /// Updates the active stroke/fill/text color from `colorWell` and live-updates selected Text annotations.
    ///
    /// - Parameters:
    ///   - sender: `NSColorWell` emitting the change.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `colorWell`.
    @objc func colorChanged(_ sender: NSColorWell) {
        activeColor = sender.color
        if isSelectedTextOrCallout() {
            updateSelectedTextAnnotationIfNeeded()
        } else {
            applyStyleToSelection()
        }
    }

    /// Presents the `⋯` overflow menu for secondary bottom-bar actions on narrow windows.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `moreActionsBtn`.
    func showMoreActionsMenu() {
        let menu = NSMenu()
        let items: [(String, Selector, Bool)] = [
            (L.tr("editor.delete"), #selector(overflowDeleteAction), true),
            (L.tr("editor.front"), #selector(overflowFrontAction), true),
            (L.tr("editor.back"), #selector(overflowBackAction), true),
            (L.tr("editor.beautify"), #selector(overflowBeautifyAction), true),
            (L.tr("editor.send_to_stitch"), #selector(overflowStitchAction), true),
            (
                L.tr("editor.stitch_tabs", ["count": "\(tabs.count)"]),
                #selector(overflowStitchTabsAction),
                tabs.count >= 2
            ),
        ]
        for (title, sel, include) in items where include {
            let item = NSMenuItem(title: title, action: sel, keyEquivalent: "")
            item.target = self
            menu.addItem(item)
        }
        menu.popUp(positioning: nil, at: NSPoint(x: 0, y: moreActionsBtn.bounds.height + 4), in: moreActionsBtn)
    }

    @objc private func overflowDeleteAction() { deleteSelected() }
    @objc private func overflowFrontAction() { bringSelectedToFront() }
    @objc private func overflowBackAction() { sendSelectedToBack() }
    @objc private func overflowBeautifyAction() { toggleBeautifyDrawer() }
    @objc private func overflowStitchAction() { sendToStitch() }
    @objc private func overflowStitchTabsAction() { stitchAllOpenTabs() }
}

/// Responsive horizontal flow-wrap container that arranges subviews left-to-right and wraps
/// them onto additional rows whenever the container narrows along the X-axis.
@MainActor
final class FlowWrapView: NSView {
    private struct Item {
        let view: NSView
        let leading: NSLayoutConstraint
        let top: NSLayoutConstraint
    }

    private var items: [Item] = []
    private let horizontalSpacing: CGFloat
    private let verticalSpacing: CGFloat
    private let edgeInsets: NSEdgeInsets
    private var cachedHeight: CGFloat = 36

    /// Uses top-left flipped coordinates so `topAnchor` constants flow downward naturally.
    override var isFlipped: Bool { true }

    /// Reports the computed wrapped height to Auto Layout while keeping horizontal width flexible.
    override var intrinsicContentSize: NSSize {
        NSSize(width: NSView.noIntrinsicMetric, height: max(cachedHeight, 1))
    }

    /// Creates a responsive flow-wrap view with configurable spacing and padding.
    ///
    /// - Parameters:
    ///   - horizontalSpacing: Gap between adjacent items on the same row.
    ///   - verticalSpacing: Gap between wrapped rows.
    ///   - edgeInsets: Outer padding around the wrapped grid.
    /// - Returns: Initialized `FlowWrapView`.
    /// - Throws: Never.
    /// - Example: `let flow = FlowWrapView(horizontalSpacing: 4, verticalSpacing: 6)`
    init(
        horizontalSpacing: CGFloat = 4,
        verticalSpacing: CGFloat = 6,
        edgeInsets: NSEdgeInsets = NSEdgeInsets(top: 8, left: 12, bottom: 8, right: 12)
    ) {
        self.horizontalSpacing = horizontalSpacing
        self.verticalSpacing = verticalSpacing
        self.edgeInsets = edgeInsets
        super.init(frame: .zero)
        translatesAutoresizingMaskIntoConstraints = false
        setContentHuggingPriority(.required, for: .vertical)
        setContentCompressionResistancePriority(.required, for: .vertical)
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Replaces the arranged subviews managed by this flow-wrap container.
    ///
    /// - Parameters:
    ///   - views: Ordered subviews to lay out left-to-right with automatic wrapping.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `toolFlow.setArrangedSubviews(orderedTools)`
    func setArrangedSubviews(_ views: [NSView]) {
        for item in items {
            item.view.removeFromSuperview()
        }
        items.removeAll()
        for view in views {
            view.translatesAutoresizingMaskIntoConstraints = false
            addSubview(view)
            let leading = view.leadingAnchor.constraint(equalTo: leadingAnchor, constant: edgeInsets.left)
            let top = view.topAnchor.constraint(equalTo: topAnchor, constant: edgeInsets.top)
            NSLayoutConstraint.activate([leading, top])
            items.append(Item(view: view, leading: leading, top: top))
        }
        reflow()
    }

    /// Triggers a fresh wrap calculation (for example after localized button titles change).
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `toolFlow.reflow()`
    func reflow() {
        if bounds.width > 1 {
            updateWrappedLayout(forWidth: bounds.width)
        }
        needsLayout = true
    }

    /// Recomputes wrapped row coordinates whenever container bounds change.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit during window resize.
    override func layout() {
        if bounds.width > 1 {
            updateWrappedLayout(forWidth: bounds.width)
        }
        super.layout()
    }

    /// Computes wrapped `(x, y)` positions for all arranged items within `width` and updates `cachedHeight`.
    ///
    /// - Parameters:
    ///   - width: Available container width in points.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `layout()` and `reflow()`.
    private func updateWrappedLayout(forWidth width: CGFloat) {
        let maxX = max(edgeInsets.left + 40, width - edgeInsets.right)
        var x = edgeInsets.left
        var y = edgeInsets.top
        var rowHeight: CGFloat = 0
        var rowEntries: [(item: Item, x: CGFloat, height: CGFloat)] = []

        func flushRow() {
            for entry in rowEntries {
                entry.item.leading.constant = entry.x
                entry.item.top.constant = y + floor((rowHeight - entry.height) / 2.0)
            }
            rowEntries.removeAll(keepingCapacity: true)
        }

        for item in items {
            let fit = item.view.fittingSize
            let intr = item.view.intrinsicContentSize
            let itemW = ceil(fit.width > 0 ? fit.width : max(intr.width, 0))
            let itemH = ceil(fit.height > 0 ? fit.height : max(intr.height, 0))

            if !rowEntries.isEmpty && x + itemW > maxX {
                flushRow()
                x = edgeInsets.left
                y += rowHeight + verticalSpacing
                rowHeight = 0
            }
            rowEntries.append((item, x, itemH))
            rowHeight = max(rowHeight, itemH)
            x += itemW + horizontalSpacing
        }
        if !rowEntries.isEmpty {
            flushRow()
            y += rowHeight
        }

        let totalHeight = max(1, y + edgeInsets.bottom)
        if abs(totalHeight - cachedHeight) > 0.5 {
            cachedHeight = totalHeight
            invalidateIntrinsicContentSize()
        }
    }
}
