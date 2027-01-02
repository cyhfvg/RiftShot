import AppKit

/// Cancelable countdown panel. On zero it hides itself, waits for the compositor, then runs `onFire`.
@MainActor
public final class CaptureDelayController {
    /// Shared countdown. A newer `begin` cancels the previous one.
    public static let shared = CaptureDelayController()

    private var panel: NSPanel?
    private var numberLabel = NSTextField(labelWithString: "")
    private var hintLabel = NSTextField(wrappingLabelWithString: "")
    private var timer: Timer?
    private var keyMonitor: Any?
    private var remaining = 0
    private var onFire: (() -> Void)?
    private var fireWork: DispatchWorkItem?

    /// Shows `seconds` and calls `onFire` after the countdown and a short hide delay.
    ///
    /// - Parameters:
    ///   - seconds: Countdown length. `0` calls `onFire` immediately. Values above `30` clamp to `30`.
    ///   - onFire: Invoked on the main actor after the panel has left the screen.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `CaptureDelayController.shared.begin(seconds: 3) { startCapture() }`
    public func begin(seconds: Int, onFire: @escaping () -> Void) {
        cancel()
        let secs = min(max(seconds, 0), 30)
        if secs == 0 {
            onFire()
            return
        }
        self.onFire = onFire
        remaining = secs
        ensurePanel()
        refresh()
        panel?.center()
        NSApp.activate(ignoringOtherApps: true)
        panel?.makeKeyAndOrderFront(nil)
        timer = Timer.scheduledTimer(withTimeInterval: 1.0, repeats: true) { [weak self] _ in
            Task { @MainActor in
                self?.tick()
            }
        }
        keyMonitor = NSEvent.addLocalMonitorForEvents(matching: .keyDown) { [weak self] event in
            guard let self, self.panel?.isVisible == true else { return event }
            if event.keyCode == 53 {
                self.cancel()
                return nil
            }
            return event
        }
    }

    /// Hides the countdown and drops the pending capture, including one already waiting out the short hide delay.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `CaptureDelayController.shared.cancel()`
    public func cancel() {
        timer?.invalidate()
        timer = nil
        if let keyMonitor {
            NSEvent.removeMonitor(keyMonitor)
            self.keyMonitor = nil
        }
        panel?.orderOut(nil)
        onFire = nil
        fireWork?.cancel()
        fireWork = nil
    }

    /// Decrements the visible second. At zero, hides the panel before invoking `onFire`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked every second by the countdown `Timer`.
    private func tick() {
        remaining -= 1
        if remaining <= 0 {
            let fire = onFire
            cancel()
            let work = DispatchWorkItem {
                fire?()
            }
            fireWork = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.12, execute: work)
        } else {
            refresh()
        }
    }

    /// Builds the parchment countdown panel once.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `ensurePanel()`
    private func ensurePanel() {
        if panel != nil {
            return
        }
        let panel = NSPanel(
            contentRect: NSRect(x: 0, y: 0, width: 320, height: 168),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        DesignWindow.configure(panel, backgroundColor: DesignColors.canvasParchment)
        panel.level = .floating
        panel.isReleasedWhenClosed = false
        panel.hidesOnDeactivate = false
        panel.delegate = CountdownCloseProxy.shared

        numberLabel.translatesAutoresizingMaskIntoConstraints = false
        numberLabel.alignment = .center
        hintLabel.translatesAutoresizingMaskIntoConstraints = false
        hintLabel.alignment = .center
        hintLabel.maximumNumberOfLines = 2

        let root = NSView()
        root.addSubview(numberLabel)
        root.addSubview(hintLabel)
        NSLayoutConstraint.activate([
            numberLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 16),
            numberLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -16),
            numberLabel.topAnchor.constraint(equalTo: root.topAnchor, constant: 18),
            hintLabel.leadingAnchor.constraint(equalTo: root.leadingAnchor, constant: 16),
            hintLabel.trailingAnchor.constraint(equalTo: root.trailingAnchor, constant: -16),
            hintLabel.topAnchor.constraint(equalTo: numberLabel.bottomAnchor, constant: 8),
            hintLabel.bottomAnchor.constraint(equalTo: root.bottomAnchor, constant: -16),
        ])
        panel.contentView = root
        self.panel = panel
    }

    /// Refreshes the localized title, remaining seconds, and cancel hint.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refresh()`
    private func refresh() {
        panel?.title = L.tr("capture.delay_window")
        numberLabel.attributedStringValue = DesignTextStyle.displayLg.attributed(
            "\(remaining)",
            color: DesignColors.ink
        )
        hintLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("capture.delay_hint"),
            color: DesignColors.inkMuted48,
            lineBreakMode: .byWordWrapping
        )
    }
}

/// Routes the panel close button to [`CaptureDelayController.cancel`].
@MainActor
private final class CountdownCloseProxy: NSObject, NSWindowDelegate {
    static let shared = CountdownCloseProxy()

    /// Cancels the active countdown when the user clicks the panel close button.
    ///
    /// - Parameters:
    ///   - sender: Countdown `NSPanel` attempting to close.
    /// - Returns: Always `false` because `cancel()` orders the panel out directly.
    /// - Throws: Never.
    /// - Example: Delivered automatically by `NSWindowDelegate`.
    func windowShouldClose(_ sender: NSWindow) -> Bool {
        CaptureDelayController.shared.cancel()
        return false
    }
}
