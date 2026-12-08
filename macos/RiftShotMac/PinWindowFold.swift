//! Pin fold capsule, focus border, opacity badge, and drop shadow.
//!
//! Kept in an extension so `PinWindow.swift` stays under the roadmap's file-size guidance while
//! the capsule geometry and transient badge painting live together.

import AppKit

@MainActor
extension PinWindow {
    /// Folded capsule width in points (`140pt` at 100% DPI).
    static let foldedCapsuleWidth: CGFloat = 140.0

    /// Folded capsule height in points (`28pt`, matching the hover titlebar).
    static let foldedCapsuleHeight: CGFloat = 28.0

    /// Whether the pin is currently folded into its compact capsule.
    ///
    /// The image view reads this from `draw(_:)` to swap the full screenshot for the capsule.
    var isFoldedPin: Bool { isFolded }

    /// Toggles the folded capsule, restoring the exact prior frame and scale when unfolded.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Applies the new frame and repaints the pin.
    ///
    /// # Errors / Exceptions
    /// * Never. Missing `unfoldedFrame` leaves the window untouched.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.toggleFold()
    /// ```
    func toggleFold() {
        isFolded.toggle()
        if isFolded {
            unfoldedFrame = frame
            var folded = frame
            // Keep the capsule pinned to the top-right corner so it never covers content below.
            folded.origin.x += folded.width - Self.foldedCapsuleWidth
            folded.origin.y += folded.height - Self.foldedCapsuleHeight
            folded.size = NSSize(width: Self.foldedCapsuleWidth, height: Self.foldedCapsuleHeight)
            setFrame(folded, display: true)
        } else if let restored = unfoldedFrame {
            setFrame(restored, display: true)
        }
        updateFocusBorder()
        syncTitlebarFrame()
        contentView?.needsDisplay = true
    }

    /// Restores the pin opacity to fully opaque.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Sets `pinOpacity` to `1.0` and refreshes the badge.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.resetOpacity()
    /// ```
    func resetOpacity() {
        pinOpacity = 1.0
        showOpacityBadge()
    }

    /// Applies the drop-shadow toggle and repaints the pin.
    ///
    /// # Arguments
    /// * `enabled` - `true` draws the native window shadow, `false` keeps the flat macOS look.
    ///
    /// # Returns
    /// * `()` - Stores the flag and updates `hasShadow`.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.setPinShadow(true)
    /// ```
    func setPinShadow(_ enabled: Bool) {
        pinShadowEnabled = enabled
        hasShadow = enabled
        contentView?.needsDisplay = true
    }

    /// Shows the transient opacity percentage badge for `0.6` seconds.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Sets the badge deadline, repaints, and re-arms the clearing timer.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.showOpacityBadge()
    /// ```
    func showOpacityBadge() {
        opacityBadgeUntil = Date().addingTimeInterval(0.6)
        opacityBadgeTimer?.invalidate()
        opacityBadgeTimer = Timer.scheduledTimer(withTimeInterval: 0.6, repeats: false) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.opacityBadgeUntil = nil
                self?.contentView?.needsDisplay = true
            }
        }
        contentView?.needsDisplay = true
    }

    /// Returns the badge text (`"80%"`) while the badge is live.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `String?` - Percentage label, or `nil` once the badge has expired.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// if let badge = pinWindow.opacityBadgeText() { draw(badge) }
    /// ```
    func opacityBadgeText() -> String? {
        guard let until = opacityBadgeUntil, until > Date() else { return nil }
        return "\(Int((opacity * 100).rounded()))%"
    }

    /// Updates the `1px` content border from the current keyboard-focus state.
    ///
    /// # Arguments
    /// * None.
    ///
    /// # Returns
    /// * `()` - Sets the layer border to `#0066cc` when focused and `#00000024` otherwise.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.updateFocusBorder()
    /// ```
    func updateFocusBorder() {
        guard let layer = contentView?.layer else { return }
        if isFolded {
            layer.borderWidth = 0
            contentView?.needsDisplay = true
            return
        }
        layer.borderWidth = 1
        let color = pinHasKeyFocus
            ? DesignColors.primary
            : NSColor.black.withAlphaComponent(0.14)
        layer.borderColor = color.cgColor
    }

    /// Marks the pin as focused and refreshes its border.
    ///
    /// # Arguments
    /// * `notification` - `NSWindow.didBecomeKeyNotification` for this window.
    ///
    /// # Returns
    /// * `()` - Updates state and border color.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// NotificationCenter.default.post(name: NSWindow.didBecomeKeyNotification, object: pinWindow)
    /// ```
    @objc func pinWindowDidBecomeKey(_ notification: Notification) {
        guard (notification.object as? NSWindow) === self else { return }
        pinHasKeyFocus = true
        updateFocusBorder()
    }

    /// Marks the pin as unfocused and refreshes its border.
    ///
    /// # Arguments
    /// * `notification` - `NSWindow.didResignKeyNotification` for this window.
    ///
    /// # Returns
    /// * `()` - Updates state and border color.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: pinWindow)
    /// ```
    @objc func pinWindowDidResignKey(_ notification: Notification) {
        guard (notification.object as? NSWindow) === self else { return }
        pinHasKeyFocus = false
        updateFocusBorder()
    }

    /// Paints the folded capsule: parchment pill, Action Blue thumbnail, localized name, and badge.
    ///
    /// # Arguments
    /// * `bounds` - Content bounds of the pin's content view.
    /// * `bitmap` - Full-resolution screenshot used for the thumbnail.
    /// * `context` - Active Core Graphics context.
    ///
    /// # Returns
    /// * `()` - Draws directly into `context`.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.drawFoldedCapsule(in: bounds, bitmap: cgImage, context: ctx)
    /// ```
    func drawFoldedCapsule(in bounds: NSRect, bitmap: CGImage, context: CGContext) {
        context.saveGState()
        let pill = bounds.insetBy(dx: 0.5, dy: 0.5)
        let path = CGPath(
            roundedRect: pill,
            cornerWidth: pill.height * 0.5,
            cornerHeight: pill.height * 0.5,
            transform: nil
        )
        context.addPath(path)
        context.setFillColor(DesignColors.canvasParchment.cgColor)
        context.fillPath()
        context.addPath(path)
        context.setStrokeColor(
            (pinHasKeyFocus ? DesignColors.primary : DesignColors.hairline).cgColor
        )
        context.setLineWidth(pinHasKeyFocus ? 1.5 : 1.0)
        context.strokePath()

        let thumbSide = max(8.0, pill.height - 10.0)
        let thumb = NSRect(
            x: pill.minX + 5.0,
            y: pill.midY - thumbSide * 0.5,
            width: thumbSide,
            height: thumbSide
        )
        context.saveGState()
        let clip = CGPath(
            roundedRect: thumb,
            cornerWidth: 4.0,
            cornerHeight: 4.0,
            transform: nil
        )
        context.addPath(clip)
        context.clip()
        context.interpolationQuality = .medium
        context.draw(bitmap, in: thumb)
        context.restoreGState()

        let label = L.tr("pin.window_title")
        let attr = DesignTextStyle.navLink.attributed(
            label,
            color: DesignColors.ink,
            alignment: .left,
            lineBreakMode: .byTruncatingTail
        )
        let textHeight = attr.size().height
        let textRect = NSRect(
            x: thumb.maxX + 6.0,
            y: pill.midY - textHeight * 0.5,
            width: max(10.0, pill.maxX - thumb.maxX - 12.0),
            height: textHeight
        )
        attr.draw(in: textRect)

        if let badge = opacityBadgeText() {
            drawOpacityBadge(badge, in: pill, centeredVertically: true, context: context)
        }
        context.restoreGState()
    }

    /// Paints the transient percentage badge inside the capsule or unfolded pin top-right corner.
    ///
    /// # Arguments
    /// * `text` - Percentage label such as `"80%"`.
    /// * `rect` - Container rectangle used to anchor the badge within bounds.
    /// * `centeredVertically` - `true` for the folded capsule, `false` for top-right unfolded pins.
    /// * `context` - Active Core Graphics context.
    ///
    /// # Returns
    /// * `()` - Draws a rounded parchment pill with Action Blue text.
    ///
    /// # Errors / Exceptions
    /// * Never.
    ///
    /// # Examples
    /// ```ignore
    /// pinWindow.drawOpacityBadge("80%", in: pill, centeredVertically: true, context: ctx)
    /// ```
    func drawOpacityBadge(
        _ text: String,
        in rect: NSRect,
        centeredVertically: Bool,
        context: CGContext
    ) {
        let attr = DesignTextStyle.navLink.attributed(text, color: DesignColors.primary, alignment: .center)
        let size = attr.size()
        let badgeWidth = size.width + 10.0
        let badgeHeight = size.height + 4.0
        let marginX: CGFloat = centeredVertically ? 6.0 : 8.0
        let badgeY: CGFloat = centeredVertically
            ? rect.midY - badgeHeight * 0.5
            : rect.maxY - badgeHeight - 8.0
        let badgeRect = NSRect(
            x: max(rect.minX + 4.0, rect.maxX - badgeWidth - marginX),
            y: max(rect.minY + 2.0, badgeY),
            width: badgeWidth,
            height: badgeHeight
        )
        let badgePath = CGPath(
            roundedRect: badgeRect,
            cornerWidth: badgeRect.height * 0.5,
            cornerHeight: badgeRect.height * 0.5,
            transform: nil
        )
        context.addPath(badgePath)
        context.setFillColor(DesignColors.canvasParchment.withAlphaComponent(0.96).cgColor)
        context.fillPath()
        context.addPath(badgePath)
        context.setStrokeColor(DesignColors.dividerSoft.cgColor)
        context.setLineWidth(1.0)
        context.strokePath()
        attr.draw(in: NSRect(
            x: badgeRect.minX + 5.0,
            y: badgeRect.midY - size.height * 0.5,
            width: size.width,
            height: size.height
        ))
    }
}
