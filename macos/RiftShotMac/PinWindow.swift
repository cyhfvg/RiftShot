import AppKit
import Foundation

extension Notification.Name {
    static let riftShotPinsChanged = Notification.Name("dev.csan.riftshot.pinsChanged")
}

/// Always-on-top floating image. Drag moves it, the scroll wheel zooms it, and Escape closes it.
@MainActor
final class PinWindowController {
    static let shared = PinWindowController()

    private var windows: [PinWindow] = []

    /// Number of currently open desktop pin windows.
    ///
    /// - Parameters: None.
    /// - Returns: Count of live `PinWindow` instances.
    /// - Throws: Never.
    /// - Example: `let count = PinWindowController.shared.pinCount`
    var pinCount: Int { windows.count }

    /// Number of open desktop pin windows with Click-Through currently enabled.
    ///
    /// - Parameters: None.
    /// - Returns: Count of click-through `PinWindow` instances.
    /// - Throws: Never.
    /// - Example: `let locked = PinWindowController.shared.clickThroughCount`
    var clickThroughCount: Int {
        windows.filter(\.clickThroughEnabled).count
    }

    /// Shows `image` pinned above other windows.
    ///
    /// - Parameters:
    ///   - image: Cropped screenshot.
    ///   - onCopy: Copies the original pixels.
    ///   - onSave: Opens the save panel for the original pixels.
    ///   - onEdit: Opens the original pixels in the editor.
    /// - Returns: None.
    /// - Throws: Never. A failed bitmap is ignored.
    /// - Example: `PinWindowController.shared.pin(image, onCopy: copy, onSave: save, onEdit: edit)`
    func pin(
        _ image: CoreImageData,
        onCopy: @escaping (CoreImageData) -> Void,
        onSave: @escaping (CoreImageData) -> Void,
        onEdit: @escaping (CoreImageData) -> Void
    ) {
        guard let cg = image.toCGImage() else { return }
        let window = PinWindow(
            image: image,
            bitmap: cg,
            onCopy: onCopy,
            onSave: onSave,
            onEdit: onEdit,
            onClose: { [weak self] closed in
                self?.windows.removeAll { $0 === closed }
                NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
            }
        )
        windows.append(window)
        window.center()
        window.makeKeyAndOrderFront(nil)
        NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
    }

    /// Disables Click-Through (`ignoresMouseEvents`) on every open pin window so the user can drag or close them.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `PinWindowController.shared.unlockAllClickThroughPins()`
    func unlockAllClickThroughPins() {
        for win in windows where win.clickThroughEnabled {
            win.clickThroughEnabled = false
        }
        NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
    }

    /// Closes all currently open desktop pin windows.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `PinWindowController.shared.closeAllPins()`
    func closeAllPins() {
        let current = windows
        for win in current {
            win.close()
        }
    }
}

@MainActor
private final class PinWindow: NSWindow {
    private let source: CoreImageData
    private let onCopy: (CoreImageData) -> Void
    private let onSave: (CoreImageData) -> Void
    private let onEdit: (CoreImageData) -> Void
    private let onClose: (PinWindow) -> Void
    private let pixelSize: NSSize
    private var scale: CGFloat
    /// When true the window ignores mouse events so clicks reach windows underneath.
    private var clickThrough = false
    /// Window alpha in `0...1` (`1` is fully opaque).
    private var opacity: CGFloat = 1

    /// Creates a borderless always-on-top window displaying `bitmap` with context menu actions.
    ///
    /// - Parameters:
    ///   - image: Original RGBA pixel data passed to action callbacks.
    ///   - bitmap: Rendered `CGImage` used to size and display the pinned window.
    ///   - onCopy: Callback invoked when the user chooses Copy.
    ///   - onSave: Callback invoked when the user chooses Save.
    ///   - onEdit: Callback invoked when the user chooses Edit.
    ///   - onClose: Callback invoked after the window closes so the controller drops its reference.
    /// - Returns: Initialized `PinWindow`.
    /// - Throws: Never.
    /// - Example: `PinWindow(image: img, bitmap: cg, onCopy: copy, onSave: save, onEdit: edit, onClose: cleanup)`
    init(
        image: CoreImageData,
        bitmap: CGImage,
        onCopy: @escaping (CoreImageData) -> Void,
        onSave: @escaping (CoreImageData) -> Void,
        onEdit: @escaping (CoreImageData) -> Void,
        onClose: @escaping (PinWindow) -> Void
    ) {
        self.source = image
        self.onCopy = onCopy
        self.onSave = onSave
        self.onEdit = onEdit
        self.onClose = onClose
        pixelSize = NSSize(width: CGFloat(bitmap.width), height: CGFloat(bitmap.height))
        scale = PinWindow.fitScale(pixelSize)
        let content = PinContentView(image: NSImage(cgImage: bitmap, size: pixelSize))
        let size = NSSize(width: pixelSize.width * scale, height: pixelSize.height * scale)
        super.init(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false
        )
        contentView = content
        content.onClose = { [weak self] in self?.closePin() }
        isOpaque = false
        backgroundColor = .clear
        // `DESIGN.md`: the single system shadow is reserved for product imagery
        // rendered inside a canvas (see `DesignShadow`); pinned window chrome stays flat.
        hasShadow = false
        level = .floating
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        isMovableByWindowBackground = true
        alphaValue = 1
        title = L.tr("pin.window_title")
    }

    override var canBecomeKey: Bool { true }
    override var canBecomeMain: Bool { false }

    /// When true the window passes mouse events through to windows underneath.
    var clickThroughEnabled: Bool {
        get { clickThrough }
        set {
            clickThrough = newValue
            ignoresMouseEvents = newValue
            NotificationCenter.default.post(name: .riftShotPinsChanged, object: nil)
        }
    }

    /// Window alpha in `0...1` (`1` is fully opaque).
    var pinOpacity: CGFloat {
        get { opacity }
        set {
            opacity = min(max(newValue, 0.05), 1)
            alphaValue = opacity
        }
    }

    /// Closes the pinned window when Escape (`keyCode == 53`) is pressed.
    ///
    /// - Parameters:
    ///   - event: AppKit key-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 {
            closePin()
        } else {
            super.keyDown(with: event)
        }
    }

    /// Zooms the pinned window around its center within `0.2x...4.0x` on scroll wheel input.
    ///
    /// - Parameters:
    ///   - event: AppKit scroll-wheel event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func scrollWheel(with event: NSEvent) {
        let factor: CGFloat = event.scrollingDeltaY > 0 ? 1.1 : 1.0 / 1.1
        let next = min(max(scale * factor, 0.2), 4.0)
        guard abs(next - scale) > 0.001 else { return }
        let newSize = NSSize(width: pixelSize.width * next, height: pixelSize.height * next)
        var frame = frame
        frame.origin.x += (frame.width - newSize.width) / 2
        frame.origin.y += (frame.height - newSize.height) / 2
        frame.size = newSize
        setFrame(frame, display: true)
        scale = next
    }

    /// Closes the window and notifies `onClose` so `PinWindowController` releases it.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pinWindow.close()`
    override func close() {
        let notify = onClose
        super.close()
        notify(self)
    }

    /// Closes the pinned window from internal callbacks.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `closePin()`
    private func closePin() {
        close()
    }

    /// Computes an initial display scale that fits `size` inside a `1200x800` bounding box without upscaling.
    ///
    /// - Parameters:
    ///   - size: Bitmap dimensions in points/pixels.
    /// - Returns: Scale factor in `(0, 1]`, or `1` for degenerate dimensions.
    /// - Throws: Never.
    /// - Example: `PinWindow.fitScale(NSSize(width: 2400, height: 1200))`
    private static func fitScale(_ size: NSSize) -> CGFloat {
        guard size.width > 0, size.height > 0 else { return 1 }
        let fitW = 1200 / size.width
        let fitH = 800 / size.height
        return min(1, fitW, fitH)
    }
}

@MainActor
private final class PinContentView: NSView {
    private let imageView = NSImageView()
    var onClose: (() -> Void)?
    private weak var owner: PinWindow?

    /// Creates the image-backed content view for a `PinWindow`.
    ///
    /// - Parameters:
    ///   - image: `NSImage` rendered edge-to-edge inside the pinned window.
    /// - Returns: Initialized `PinContentView`.
    /// - Throws: Never.
    /// - Example: `PinContentView(image: nsImage)`
    init(image: NSImage) {
        super.init(frame: NSRect(origin: .zero, size: image.size))
        wantsLayer = true
        layer?.borderWidth = 1.0
        layer?.borderColor = DesignColors.hairline.cgColor
        imageView.image = image
        imageView.imageScaling = .scaleProportionallyUpOrDown
        imageView.imageFrameStyle = .none
        imageView.translatesAutoresizingMaskIntoConstraints = false
        addSubview(imageView)
        NSLayoutConstraint.activate([
            imageView.leadingAnchor.constraint(equalTo: leadingAnchor),
            imageView.trailingAnchor.constraint(equalTo: trailingAnchor),
            imageView.topAnchor.constraint(equalTo: topAnchor),
            imageView.bottomAnchor.constraint(equalTo: bottomAnchor),
        ])
    }

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init(image:)`.
    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    /// Caches the enclosing `PinWindow` reference once attached to its window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit.
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        owner = window as? PinWindow
    }

    /// Presents the right-click context menu for Copy, Save, Edit, Click-Through, Opacity, and Close.
    ///
    /// - Parameters:
    ///   - event: AppKit right-mouse-down event.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Delivered automatically by AppKit.
    override func rightMouseDown(with event: NSEvent) {
        let menu = NSMenu()
        menu.addItem(item("overlay.copy", #selector(copyPin)))
        menu.addItem(item("overlay.save", #selector(savePin)))
        menu.addItem(item("overlay.edit", #selector(editPin)))

        let ctItem = item("pin.click_through", #selector(toggleClickThrough))
        ctItem.state = (owner?.clickThroughEnabled == true) ? .on : .off
        menu.addItem(ctItem)

        let opacityItem = NSMenuItem(title: L.tr("pin.opacity"), action: nil, keyEquivalent: "")
        let opacitySubmenu = NSMenu(title: L.tr("pin.opacity"))
        let currentPct = Int(((owner?.pinOpacity ?? 1.0) * 100.0).rounded())
        for percent in [100, 80, 60, 40, 20] {
            let entry = NSMenuItem(title: "\(percent)%", action: #selector(setOpacity(_:)), keyEquivalent: "")
            entry.target = self
            entry.tag = percent
            entry.state = (currentPct == percent) ? .on : .off
            opacitySubmenu.addItem(entry)
        }
        opacityItem.submenu = opacitySubmenu
        menu.addItem(opacityItem)

        menu.addItem(item("pin.close", #selector(closePin)))
        NSMenu.popUpContextMenu(menu, with: event, for: self)
    }

    /// Builds a localized `NSMenuItem` targeting `self`.
    ///
    /// - Parameters:
    ///   - key: Localization lookup key.
    ///   - action: Selector dispatched to `self`.
    /// - Returns: Configured `NSMenuItem`.
    /// - Throws: Never.
    /// - Example: `item("overlay.copy", #selector(copyPin))`
    private func item(_ key: String, _ action: Selector) -> NSMenuItem {
        let entry = NSMenuItem(title: L.tr(key), action: action, keyEquivalent: "")
        entry.target = self
        return entry
    }

    /// Toggles mouse click-through mode on the owning `PinWindow`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the Click-Through context menu item.
    @objc private func toggleClickThrough() {
        guard let owner else { return }
        owner.clickThroughEnabled.toggle()
    }

    /// Applies the selected opacity percentage stored in `sender.tag` to the owning `PinWindow`.
    ///
    /// - Parameters:
    ///   - sender: Menu item whose `tag` encodes an opacity percentage (`20...100`).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to opacity percentage menu items.
    @objc private func setOpacity(_ sender: NSMenuItem) {
        guard let owner else { return }
        owner.pinOpacity = CGFloat(sender.tag) / 100
    }

    /// Forwards the Copy context menu action to the owning `PinWindow`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the Copy context menu item.
    @objc private func copyPin() { owner?.performCopy() }

    /// Forwards the Save context menu action to the owning `PinWindow`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the Save context menu item.
    @objc private func savePin() { owner?.performSave() }

    /// Forwards the Edit context menu action to the owning `PinWindow`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the Edit context menu item.
    @objc private func editPin() { owner?.performEdit() }

    /// Invokes `onClose` to close the pinned window from its context menu.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to the Close context menu item.
    @objc private func closePin() { onClose?() }
}

extension PinWindow {
    /// Invokes `onCopy` with the pinned window's original pixel data.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.performCopy()`
    fileprivate func performCopy() { onCopy(source) }

    /// Invokes `onSave` with the pinned window's original pixel data.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.performSave()`
    fileprivate func performSave() { onSave(source) }

    /// Invokes `onEdit` with the pinned window's original pixel data.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `owner?.performEdit()`
    fileprivate func performEdit() { onEdit(source) }

}
