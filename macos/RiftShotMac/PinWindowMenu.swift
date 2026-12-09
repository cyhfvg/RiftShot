//! Pin context menu: copy, save, edit, click-through, opacity, fold, shadow, and close actions.
//!
//! The menu is built in an extension so the `PinWindow` class body stays focused on window
//! lifecycle and hit-testing.

import AppKit

@MainActor
extension PinWindow {
    /// Presents the localized Pin context menu anchored to `anchorView` for `event`.
    ///
    /// Works identically from both the pin image body and the auto-hiding titlebar (including when
    /// `clickThroughEnabled` is `true`).
    ///
    /// - Parameters:
    ///   - event: Right-click mouse event.
    ///   - anchorView: View receiving the popup menu.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.presentContextMenu(with: event, in: self)`
    func presentContextMenu(with event: NSEvent, in anchorView: NSView) {
        guard !isClosedPin else { return }
        let menu = NSMenu()
        menu.autoenablesItems = false
        menu.addItem(makeMenuItem("overlay.copy", #selector(copyPinMenuAction)))
        menu.addItem(makeMenuItem("overlay.save", #selector(savePinMenuAction)))
        menu.addItem(makeMenuItem("overlay.edit", #selector(editPinMenuAction)))
        let foldItem = makeMenuItem("pin.fold", #selector(toggleFoldMenuAction))
        foldItem.state = isFoldedPin ? .on : .off
        menu.addItem(foldItem)
        let shadowItem = makeMenuItem("pin.shadow", #selector(toggleShadowMenuAction))
        shadowItem.state = pinShadowEnabled ? .on : .off
        menu.addItem(shadowItem)

        let ctItem = makeMenuItem("pin.click_through", #selector(toggleClickThroughMenuAction))
        ctItem.state = clickThroughEnabled ? .on : .off
        menu.addItem(ctItem)

        let opacityItem = NSMenuItem(title: L.tr("pin.opacity"), action: nil, keyEquivalent: "")
        let opacitySubmenu = NSMenu(title: L.tr("pin.opacity"))
        let currentPct = Int((pinOpacity * 100.0).rounded())
        for percent in [100, 80, 60, 40, 20] {
            let entry = NSMenuItem(
                title: "\(percent)%",
                action: #selector(setOpacityMenuAction(_:)),
                keyEquivalent: ""
            )
            entry.target = self
            entry.tag = percent
            entry.state = (currentPct == percent) ? .on : .off
            opacitySubmenu.addItem(entry)
        }
        opacityItem.submenu = opacitySubmenu
        menu.addItem(opacityItem)

        menu.addItem(.separator())
        let activeMarkup = (annotator?.isActive == true) ? annotator?.tool : nil
        let hasMarkup = (annotator?.hasMarkup == true)
        let hiItem = makeMenuItem("pin.mark.highlight", #selector(markHighlightMenuAction))
        hiItem.state = (activeMarkup == .highlighter) ? .on : .off
        menu.addItem(hiItem)
        let rectItem = makeMenuItem("pin.mark.rect", #selector(markRectMenuAction))
        rectItem.state = (activeMarkup == .rect) ? .on : .off
        menu.addItem(rectItem)
        let arrowItem = makeMenuItem("pin.mark.arrow", #selector(markArrowMenuAction))
        arrowItem.state = (activeMarkup == .arrow) ? .on : .off
        menu.addItem(arrowItem)
        let undoItem = makeMenuItem("pin.mark.undo", #selector(markUndoMenuAction))
        undoItem.isEnabled = hasMarkup
        menu.addItem(undoItem)
        let clearItem = makeMenuItem("pin.mark.clear", #selector(markClearMenuAction))
        clearItem.isEnabled = hasMarkup
        menu.addItem(clearItem)
        menu.addItem(.separator())
        menu.addItem(makeMenuItem("pin.close", #selector(closePinMenuAction)))

        isShowingContextMenu = true
        NSMenu.popUpContextMenu(menu, with: event, for: anchorView)
        isShowingContextMenu = false
        if !isClosedPin {
            updateHoverState(cursorScreenPoint: NSEvent.mouseLocation)
        }
    }

    /// Creates a localized `NSMenuItem` targeting this `PinWindow`.
    ///
    /// - Parameters:
    ///   - key: Localization lookup key.
    ///   - action: Action selector on `PinWindow`.
    /// - Returns: Configured `NSMenuItem`.
    /// - Throws: Never.
    /// - Example: `makeMenuItem("pin.close", #selector(closePinMenuAction))`
    private func makeMenuItem(_ key: String, _ action: Selector) -> NSMenuItem {
        let entry = NSMenuItem(title: L.tr(key), action: action, keyEquivalent: "")
        entry.target = self
        return entry
    }

    /// Copies the pinned screenshot's original pixels to the pasteboard.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to context menu Copy item.
    @objc private func copyPinMenuAction() {
        onCopy(markedImage ?? source)
    }

    /// Opens the interactive save sheet for the pinned screenshot's composited pixels.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to context menu Save item.
    @objc private func savePinMenuAction() {
        onSave(markedImage ?? source)
    }

    /// Opens the pinned screenshot's composited pixels as a new Editor tab.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to context menu Edit item.
    @objc private func editPinMenuAction() {
        onEdit(markedImage ?? source)
    }

    /// Toggles mouse click-through mode on the pin body while keeping the hover titlebar interactive.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to context menu Click Through item.
    @objc private func toggleClickThroughMenuAction() {
        clickThroughEnabled.toggle()
    }

    /// Applies the selected opacity percentage (`20...100`) from `sender.tag`.
    ///
    /// - Parameters:
    ///   - sender: Clicked opacity submenu item.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to opacity submenu entries.
    @objc private func setOpacityMenuAction(_ sender: NSMenuItem) {
        pinOpacity = CGFloat(sender.tag) / 100.0
    }
    /// Folds the pin into its capsule or restores the exact prior frame.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the context menu Fold item.
    @objc private func toggleFoldMenuAction() {
        toggleFold()
    }

    /// Toggles the flat drop shadow around the pinned screenshot.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the context menu Drop Shadow item.
    @objc private func toggleShadowMenuAction() {
        setPinShadow(!pinShadowEnabled)
    }

    /// Schedules closing ONLY this pin window on the next main-loop turn after `NSMenu.popUpContextMenu` unwinds.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to context menu Close item.
    @objc private func closePinMenuAction() {
        DispatchQueue.main.async { [weak self] in
            self?.close()
        }
    }

    /// Arms the highlighter markup tool from the context menu.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered by the menu item.
    @objc private func markHighlightMenuAction() {
        activateMarkup(.highlighter)
    }

    /// Arms the rectangle markup tool from the context menu.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered by the menu item.
    @objc private func markRectMenuAction() {
        activateMarkup(.rect)
    }

    /// Arms the arrow markup tool from the context menu.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered by the menu item.
    @objc private func markArrowMenuAction() {
        activateMarkup(.arrow)
    }

    /// Undoes the newest markup stroke from the context menu.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never. Rejected undo leaves the pin unchanged.
    /// - Example: Delivered by the menu item.
    @objc private func markUndoMenuAction() {
        guard let annotator, annotator.hasMarkup else { return }
        if (try? annotator.undo()) != nil {
            markedImage = annotator.composited()
            refreshMarkedImage()
        }
    }

    /// Clears all pin markup strokes and restores the original pinned image.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered by the `pin.mark.clear` context menu item.
    @objc private func markClearMenuAction() {
        annotator = nil
        markedImage = nil
        refreshMarkedImage()
        if let contentView {
            invalidateCursorRects(for: contentView)
        }
    }
}
