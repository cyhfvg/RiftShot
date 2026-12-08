import AppKit
import Foundation

/// Native macOS About window adhering to `DESIGN.md`'s alternating light-hero / parchment-footer rhythm.
///
/// Displays strictly Software Name, Version, One-Sentence Slogan, Author, and Repository.
@MainActor
public final class AboutWindowController: NSWindowController {
    private let heroIconView = AppleProductShadowImageView(image: AppIcons.applicationIcon(), size: 84)
    private let nameLabel = NSTextField(labelWithString: "")
    private let versionLabel = NSTextField(labelWithString: "")
    private let sloganLabel = NSTextField(wrappingLabelWithString: "")

    private let authorTitleLabel = NSTextField(labelWithString: "")
    private let authorValueLabel = NSTextField(labelWithString: "")
    private let repoTitleLabel = NSTextField(labelWithString: "")
    private let repoLinkButton = AppleActionButton(style: .textLink(onDark: false), size: .regular)
    private let checkUpdatesButton = AppleActionButton(style: .secondaryPill, size: .regular)
    private let closeButton = AppleActionButton(style: .primary, size: .regular)
    private var repoURLString: String = "https://github.com/cyhfvg/RiftShot"

    /// Optional callback triggered when the user clicks "Check for Updates..." inside the About window.
    public var onCheckForUpdates: (() -> Void)?

    /// Creates a reusable centered About window controller.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `AboutWindowController`.
    /// - Throws: Never.
    /// - Example: `let about = AboutWindowController()`
    public init() {
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 460, height: 420),
            styleMask: [.titled, .closable],
            backing: .buffered,
            defer: false
        )
        DesignWindow.configure(win, backgroundColor: DesignColors.canvasParchment)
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

    /// Unavailable Interface Builder initializer.
    ///
    /// - Parameters:
    ///   - coder: Archive decoder.
    /// - Returns: Always `nil`.
    /// - Throws: Never.
    /// - Example: Not supported; instantiate programmatically with `init()`.
    @available(*, unavailable)
    required init?(coder: NSCoder) {
        nil
    }

    /// Builds the alternating `product-tile-light` hero (`#ffffff`) and `product-tile-parchment` footer (`#f5f5f7`)
    /// housing a `store-utility-card` (`18px` radius, `1px #e0e0e0` hairline, zero shadow) and primary blue pill CTA.
    ///
    /// - Parameters:
    ///   - win: Hosting `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init()`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        // 1. Top Hero Tile (`product-tile-light`: pure white `#ffffff`, zero radius)
        let heroTile = AppleTileView(backgroundColor: DesignColors.canvas)

        nameLabel.translatesAutoresizingMaskIntoConstraints = false
        nameLabel.alignment = .center

        versionLabel.translatesAutoresizingMaskIntoConstraints = false
        versionLabel.alignment = .center

        sloganLabel.translatesAutoresizingMaskIntoConstraints = false
        sloganLabel.alignment = .center
        sloganLabel.maximumNumberOfLines = 2
        sloganLabel.preferredMaxLayoutWidth = 380

        heroTile.addSubview(heroIconView)
        heroTile.addSubview(nameLabel)
        heroTile.addSubview(versionLabel)
        heroTile.addSubview(sloganLabel)

        // 2. Bottom Metadata & Action Tile (`product-tile-parchment`: `#f5f5f7`, surface shift IS the divider)
        let footerTile = AppleTileView(backgroundColor: DesignColors.canvasParchment)
        let infoCard = AppleUtilityCard()

        authorTitleLabel.translatesAutoresizingMaskIntoConstraints = false
        authorValueLabel.translatesAutoresizingMaskIntoConstraints = false
        repoTitleLabel.translatesAutoresizingMaskIntoConstraints = false

        repoLinkButton.underlinesTextLink = false
        repoLinkButton.onPress = { [weak self] in
            self?.openRepository()
        }

        let rowDivider = AppleHairlineView(color: DesignColors.dividerSoft)

        infoCard.addSubview(authorTitleLabel)
        infoCard.addSubview(authorValueLabel)
        infoCard.addSubview(rowDivider)
        infoCard.addSubview(repoTitleLabel)
        infoCard.addSubview(repoLinkButton)

        checkUpdatesButton.minimumWidth = 128
        checkUpdatesButton.onPress = { [weak self] in
            self?.onCheckForUpdates?()
        }

        closeButton.keyEquivalent = "\r"
        closeButton.minimumWidth = 112
        closeButton.onPress = { [weak self] in
            self?.closeAbout()
        }

        let buttonRow = NSStackView(views: [checkUpdatesButton, closeButton])
        buttonRow.orientation = .horizontal
        buttonRow.alignment = .centerY
        buttonRow.spacing = DesignSpacing.sm
        buttonRow.translatesAutoresizingMaskIntoConstraints = false

        footerTile.addSubview(infoCard)
        footerTile.addSubview(buttonRow)

        root.addSubview(heroTile)
        root.addSubview(footerTile)

        NSLayoutConstraint.activate([
            heroTile.topAnchor.constraint(equalTo: root.topAnchor),
            heroTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            heroTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            heroIconView.topAnchor.constraint(equalTo: heroTile.topAnchor, constant: DesignSpacing.lg),
            heroIconView.centerXAnchor.constraint(equalTo: heroTile.centerXAnchor),

            nameLabel.topAnchor.constraint(equalTo: heroIconView.bottomAnchor, constant: DesignSpacing.sm),
            nameLabel.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.lg),
            nameLabel.trailingAnchor.constraint(equalTo: heroTile.trailingAnchor, constant: -DesignSpacing.lg),

            versionLabel.topAnchor.constraint(equalTo: nameLabel.bottomAnchor, constant: 2),
            versionLabel.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.lg),
            versionLabel.trailingAnchor.constraint(equalTo: heroTile.trailingAnchor, constant: -DesignSpacing.lg),

            sloganLabel.topAnchor.constraint(equalTo: versionLabel.bottomAnchor, constant: DesignSpacing.sm),
            sloganLabel.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.xl),
            sloganLabel.trailingAnchor.constraint(equalTo: heroTile.trailingAnchor, constant: -DesignSpacing.xl),
            sloganLabel.bottomAnchor.constraint(equalTo: heroTile.bottomAnchor, constant: -DesignSpacing.lg),

            footerTile.topAnchor.constraint(equalTo: heroTile.bottomAnchor),
            footerTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            footerTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            footerTile.bottomAnchor.constraint(equalTo: root.bottomAnchor),

            infoCard.topAnchor.constraint(equalTo: footerTile.topAnchor, constant: DesignSpacing.md),
            infoCard.leadingAnchor.constraint(equalTo: footerTile.leadingAnchor, constant: DesignSpacing.lg),
            infoCard.trailingAnchor.constraint(equalTo: footerTile.trailingAnchor, constant: -DesignSpacing.lg),

            authorTitleLabel.topAnchor.constraint(equalTo: infoCard.topAnchor, constant: DesignSpacing.sm),
            authorTitleLabel.leadingAnchor.constraint(equalTo: infoCard.leadingAnchor, constant: DesignSpacing.md),
            authorTitleLabel.widthAnchor.constraint(equalToConstant: 88),

            authorValueLabel.centerYAnchor.constraint(equalTo: authorTitleLabel.centerYAnchor),
            authorValueLabel.leadingAnchor.constraint(equalTo: authorTitleLabel.trailingAnchor, constant: DesignSpacing.xs),
            authorValueLabel.trailingAnchor.constraint(lessThanOrEqualTo: infoCard.trailingAnchor, constant: -DesignSpacing.md),

            rowDivider.topAnchor.constraint(equalTo: authorTitleLabel.bottomAnchor, constant: DesignSpacing.sm),
            rowDivider.leadingAnchor.constraint(equalTo: infoCard.leadingAnchor, constant: DesignSpacing.md),
            rowDivider.trailingAnchor.constraint(equalTo: infoCard.trailingAnchor, constant: -DesignSpacing.md),
            rowDivider.heightAnchor.constraint(equalToConstant: 1.0),

            repoTitleLabel.topAnchor.constraint(equalTo: rowDivider.bottomAnchor, constant: DesignSpacing.sm),
            repoTitleLabel.leadingAnchor.constraint(equalTo: infoCard.leadingAnchor, constant: DesignSpacing.md),
            repoTitleLabel.widthAnchor.constraint(equalToConstant: 88),
            repoTitleLabel.bottomAnchor.constraint(equalTo: infoCard.bottomAnchor, constant: -DesignSpacing.sm),

            repoLinkButton.centerYAnchor.constraint(equalTo: repoTitleLabel.centerYAnchor),
            repoLinkButton.leadingAnchor.constraint(equalTo: repoTitleLabel.trailingAnchor, constant: DesignSpacing.xxs),
            repoLinkButton.trailingAnchor.constraint(lessThanOrEqualTo: infoCard.trailingAnchor, constant: -DesignSpacing.md),

            buttonRow.topAnchor.constraint(greaterThanOrEqualTo: infoCard.bottomAnchor, constant: DesignSpacing.md),
            buttonRow.centerXAnchor.constraint(equalTo: footerTile.centerXAnchor),
            buttonRow.bottomAnchor.constraint(equalTo: footerTile.bottomAnchor, constant: -DesignSpacing.lg),
        ])

        win.contentView = root
    }

    /// Refreshes all visible text fields from `AppStateManager.shared` in the active language using `DESIGN.md` typography.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `aboutController.refreshLocalizedStrings()`
    public func refreshLocalizedStrings() {
        let meta = AppStateManager.shared.aboutMetadata()
        window?.title = L.tr("about.window_title")

        nameLabel.attributedStringValue = DesignTextStyle.displayMd.attributed(
            meta.name,
            color: DesignColors.ink,
            alignment: .center
        )
        versionLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            "\(L.tr("about.version_label")) \(meta.version)",
            color: DesignColors.inkMuted48,
            alignment: .center,
            tabularDigits: true
        )
        sloganLabel.attributedStringValue = DesignTextStyle.body.attributed(
            meta.slogan,
            color: DesignColors.body,
            alignment: .center,
            lineBreakMode: .byWordWrapping
        )
        authorTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("about.author_label"),
            color: DesignColors.inkMuted48
        )
        authorValueLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            meta.author,
            color: DesignColors.ink
        )
        repoTitleLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("about.repo_label"),
            color: DesignColors.inkMuted48
        )
        repoURLString = meta.repository
        repoLinkButton.title = meta.repository
        checkUpdatesButton.title = L.tr("menu.check_updates")
        closeButton.title = L.tr("about.close")
    }

    /// Opens the RiftShot repository URL in the user's default web browser.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by clicking the Action Blue repository link.
    private func openRepository() {
        if let url = URL(string: repoURLString) {
            NSWorkspace.shared.open(url)
        }
    }

    /// Closes the About window.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Triggered by Close button or `Return`.
    private func closeAbout() {
        window?.close()
    }
}
