import AppKit

/// Always-on-top floating image. Drag moves it, the scroll wheel zooms it, and Escape closes it.
@MainActor
final class PinWindowController {
    static let shared = PinWindowController()

    private var windows: [PinWindow] = []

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
            }
        )
        windows.append(window)
        window.center()
        window.makeKeyAndOrderFront(nil)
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

    override func keyDown(with event: NSEvent) {
        if event.keyCode == 53 {
            closePin()
        } else {
            super.keyDown(with: event)
        }
    }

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

    override func close() {
        let notify = onClose
        super.close()
        notify(self)
    }

    private func closePin() {
        close()
    }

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

    init(image: NSImage) {
        super.init(frame: NSRect(origin: .zero, size: image.size))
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

    @available(*, unavailable)
    required init?(coder: NSCoder) { nil }

    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        owner = window as? PinWindow
    }

    override func rightMouseDown(with event: NSEvent) {
        let menu = NSMenu()
        menu.addItem(item("overlay.copy", #selector(copyPin)))
        menu.addItem(item("overlay.save", #selector(savePin)))
        menu.addItem(item("overlay.edit", #selector(editPin)))
        menu.addItem(item("pin.click_through", #selector(toggleClickThrough)))
        menu.addItem(item("pin.opacity", #selector(showOpacityMenu)))
        menu.addItem(item("pin.close", #selector(closePin)))
        NSMenu.popUpContextMenu(menu, with: event, for: self)
    }

    private func item(_ key: String, _ action: Selector) -> NSMenuItem {
        let entry = NSMenuItem(title: L.tr(key), action: action, keyEquivalent: "")
        entry.target = self
        return entry
    }

    @objc private func toggleClickThrough() {
        guard let owner else { return }
        owner.clickThroughEnabled.toggle()
    }

    @objc private func showOpacityMenu() {
        guard let owner, let event = NSApp.currentEvent, event.type == .rightMouseUp else { return }
        let menu = NSMenu()
        for percent in [100, 80, 60, 40, 20] {
            let entry = NSMenuItem(title: "\(percent)%", action: #selector(setOpacity(_:)), keyEquivalent: "")
            entry.target = self
            entry.tag = percent
            if Int(owner.pinOpacity * 100) == percent {
                entry.state = .on
            }
            menu.addItem(entry)
        }
        let top = NSMenuItem(title: L.tr("pin.opacity"), action: nil, keyEquivalent: "")
        top.isEnabled = false
        menu.insertItem(top, at: 0)
        NSMenu.popUpContextMenu(menu, with: event, for: self)
    }

    @objc private func setOpacity(_ sender: NSMenuItem) {
        guard let owner else { return }
        owner.pinOpacity = CGFloat(sender.tag) / 100
    }

    @objc private func copyPin() { owner?.performCopy() }
    @objc private func savePin() { owner?.performSave() }
    @objc private func editPin() { owner?.performEdit() }
    @objc private func closePin() { onClose?() }
}

extension PinWindow {
    fileprivate func performCopy() { onCopy(source) }
    fileprivate func performSave() { onSave(source) }
    fileprivate func performEdit() { onEdit(source) }

}
