import AppKit
import Foundation

/// Native macOS About window displaying strictly Software Name, Version, One-Sentence Slogan, Author, and Repository.
@MainActor
public final class AboutWindowController: NSWindowController {
    private let iconView = NSImageView()
    private let nameLabel = NSTextField(labelWithString: "")
    private let versionLabel = NSTextField(labelWithString: "")
    private let sloganLabel = NSTextField(wrappingLabelWithString: "")
    private let authorTitleLabel = NSTextField(labelWithString: "")
    private let authorValueLabel = NSTextField(labelWithString: "")
    private let repoTitleLabel = NSTextField(labelWithString: "")
    private let repoLinkButton = NSButton()
    private let closeButton = NSButton()
    private var repoURLString: String = "https://github.com/cyhfvg/RiftShot"

    /// Creates a reusable centered About window controller.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `AboutWindowController`.
    /// - Throws: Never.
    /// - Example: `let about = AboutWindowController()`
    public init() {
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 420, height: 300),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        win.center()
        win.isReleasedWhenClosed = false
        super.init(window: win)
        setupUI(in: win)
        refreshLocalizedStrings()

        NotificationCenter.default.addObserver(
            forName: .riftShotSettingsChanged,
            object: nil,
            queue: .main
        ) { [weak self] _ in
            Task { @MainActor in
                self?.refreshLocalizedStrings()
            }
        }
    }

    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Constructs the centered vertical layout containing icon, name, version, slogan, author, and repository.
    ///
    /// - Parameters:
    ///   - win: Hosting `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init()`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        iconView.image = AppIcons.applicationIcon()
        iconView.imageScaling = .scaleProportionallyUpOrDown
        iconView.translatesAutoresizingMaskIntoConstraints = false
        iconView.widthAnchor.constraint(equalToConstant: 80).isActive = true
        iconView.heightAnchor.constraint(equalToConstant: 80).isActive = true

        nameLabel.font = NSFont.systemFont(ofSize: 20, weight: .bold)
        nameLabel.alignment = .center

        versionLabel.font = NSFont.monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        versionLabel.textColor = .secondaryLabelColor
        versionLabel.alignment = .center

        sloganLabel.font = NSFont.systemFont(ofSize: 13, weight: .regular)
        sloganLabel.textColor = .labelColor
        sloganLabel.alignment = .center
        sloganLabel.maximumNumberOfLines = 2
        sloganLabel.preferredMaxLayoutWidth = 360

        let divider = NSBox()
        divider.boxType = .separator
        divider.translatesAutoresizingMaskIntoConstraints = false
        divider.widthAnchor.constraint(equalToConstant: 340).isActive = true

        authorTitleLabel.font = NSFont.systemFont(ofSize: 12, weight: .medium)
        authorTitleLabel.textColor = .secondaryLabelColor
        authorValueLabel.font = NSFont.systemFont(ofSize: 12, weight: .semibold)
        authorValueLabel.textColor = .labelColor

        let authorRow = NSStackView(views: [authorTitleLabel, authorValueLabel])
        authorRow.orientation = .horizontal
        authorRow.spacing = 6

        repoTitleLabel.font = NSFont.systemFont(ofSize: 12, weight: .medium)
        repoTitleLabel.textColor = .secondaryLabelColor

        repoLinkButton.isBordered = false
        repoLinkButton.target = self
        repoLinkButton.action = #selector(openRepository)

        let repoRow = NSStackView(views: [repoTitleLabel, repoLinkButton])
        repoRow.orientation = .horizontal
        repoRow.spacing = 6

        closeButton.bezelStyle = .rounded
        closeButton.controlSize = .regular
        closeButton.keyEquivalent = "\r"
        closeButton.target = self
        closeButton.action = #selector(closeAbout)

        let stack = NSStackView(views: [
            iconView,
            nameLabel,
            versionLabel,
            sloganLabel,
            divider,
            authorRow,
            repoRow,
            closeButton,
        ])
        stack.orientation = .vertical
        stack.alignment = .centerX
        stack.spacing = 9
        stack.edgeInsets = NSEdgeInsets(top: 18, left: 24, bottom: 18, right: 24)
        stack.translatesAutoresizingMaskIntoConstraints = false

        root.addSubview(stack)
        NSLayoutConstraint.activate([
            stack.topAnchor.constraint(equalTo: root.topAnchor),
            stack.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            stack.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            stack.bottomAnchor.constraint(equalTo: root.bottomAnchor),
        ])
        win.contentView = root
    }

    /// Refreshes all visible text fields from `AppStateManager.shared` in the active language.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `refreshLocalizedStrings()`
    public func refreshLocalizedStrings() {
        let meta = AppStateManager.shared.aboutMetadata()
        window?.title = L.tr("about.window_title")
        nameLabel.stringValue = meta.name
        versionLabel.stringValue = "\(L.tr("about.version_label")) \(meta.version)"
        sloganLabel.stringValue = meta.slogan
        authorTitleLabel.stringValue = "\(L.tr("about.author_label")):"
        authorValueLabel.stringValue = meta.author
        repoTitleLabel.stringValue = "\(L.tr("about.repo_label")):"
        repoURLString = meta.repository
        repoLinkButton.attributedTitle = NSAttributedString(
            string: meta.repository,
            attributes: [
                .font: NSFont.systemFont(ofSize: 12, weight: .medium),
                .foregroundColor: NSColor.linkColor,
                .underlineStyle: NSUnderlineStyle.single.rawValue,
            ]
        )
        closeButton.title = L.tr("about.close")
    }

    /// Opens the RiftShot repository URL in the user's default web browser.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by clicking the repository link.
    @objc private func openRepository() {
        if let url = URL(string: repoURLString) {
            NSWorkspace.shared.open(url)
        }
    }

    /// Closes the About window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Close button or `Return`/`Esc`.
    @objc private func closeAbout() {
        window?.close()
    }
}
