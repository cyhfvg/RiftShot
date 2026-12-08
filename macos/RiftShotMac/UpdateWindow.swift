import AppKit
import Foundation

/// Native macOS manual Software Update window adhering to `DESIGN.md`'s dark-hero (`#272729`)
/// and parchment-utility (`#f5f5f7` + `18px` white `store-utility-card`) gallery architecture.
@MainActor
public final class UpdateWindowController: NSWindowController, NSWindowDelegate {
    private let heroIconView = AppleProductShadowImageView(image: AppIcons.applicationIcon(), size: 56)
    private let titleLabel = NSTextField(labelWithString: "")
    private let currentVersionLabel = NSTextField(labelWithString: "")
    private let statusLabel = NSTextField(wrappingLabelWithString: "")
    private let tccNoteLabel = NSTextField(wrappingLabelWithString: "")
    private let progressBar = AppleProgressBarView(onDark: true)

    private let notesHeaderLabel = NSTextField(labelWithString: "")
    private let notesTextView = NSTextView()

    private let checkButton = AppleActionButton(style: .pearlCapsule, size: .regular)
    private let releasePageButton = AppleActionButton(style: .textLink(onDark: false), size: .regular)
    private let closeButton = AppleActionButton(style: .secondaryPill, size: .regular)
    private let updateNowButton = AppleActionButton(style: .primary, size: .regular)

    private var activeTask: Task<Void, Never>?
    private var latestResult: UpdateCheckResultDTO?
    private var isBusy: Bool = false
    private var isInstallingFinalSwap: Bool = false
    private var hasLegacyCdhashDR: Bool = false

    /// Creates a reusable centered Software Update standalone window controller.
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `UpdateWindowController`.
    /// - Throws: Never.
    /// - Example: `let updater = UpdateWindowController()`
    public init() {
        let win = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 560, height: 472),
            styleMask: [.titled, .closable, .miniaturizable],
            backing: .buffered,
            defer: false
        )
        DesignWindow.configure(win, backgroundColor: DesignColors.canvasParchment)
        win.center()
        win.isReleasedWhenClosed = false
        super.init(window: win)
        win.delegate = self
        DispatchQueue.global(qos: .utility).async { [weak self] in
            let legacy = MacUpdateManager.currentInstallHasLegacyCdhashDR()
            DispatchQueue.main.async {
                self?.hasLegacyCdhashDR = legacy
                self?.refreshLocalizedStrings()
            }
        }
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

    /// Triggers a single manual check against GitHub Releases when opened or clicked by the user.
    ///
    /// Never downloads or installs automatically; the user must explicitly click **Update Now**.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; network or parse failures are displayed directly in `statusLabel`.
    /// - Example: `updateController.beginManualCheck()`
    public func beginManualCheck() {
        guard !isBusy else { return }
        activeTask?.cancel()
        latestResult = nil
        isBusy = true

        setStatusText(L.tr("update.status.checking"), color: DesignColors.bodyOnDark)
        notesTextView.string = ""
        progressBar.isHidden = false
        progressBar.startIndeterminate()
        updateButtonStates()

        activeTask = Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                let result = try await MacUpdateManager.checkForUpdates()
                guard !Task.isCancelled else { return }
                self.latestResult = result
                self.isBusy = false
                self.progressBar.stopAnimation()
                self.progressBar.isHidden = true
                self.applyEvaluatedResult(result)
                self.updateButtonStates()
            } catch {
                guard !Task.isCancelled else { return }
                self.isBusy = false
                self.progressBar.stopAnimation()
                self.progressBar.isHidden = true
                self.setStatusText(
                    L.tr("update.status.failed", ["error": error.localizedDescription]),
                    color: DesignColors.bodyMuted
                )
                self.updateButtonStates()
            }
        }
    }

    /// Refreshes all localized window labels and buttons when the active `i18n` locale changes.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateController.refreshLocalizedStrings()`
    public func refreshLocalizedStrings() {
        window?.title = L.tr("update.window_title")
        titleLabel.attributedStringValue = DesignTextStyle.tagline.attributed(
            L.tr("app.name"),
            color: DesignColors.onDark
        )
        currentVersionLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("update.current_version", ["version": CoreBridge.version()]),
            color: DesignColors.bodyMuted,
            tabularDigits: true
        )
        notesHeaderLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            L.tr("update.notes_title"),
            color: DesignColors.ink
        )
        tccNoteLabel.attributedStringValue = DesignTextStyle.finePrint.attributed(
            hasLegacyCdhashDR ? L.tr("update.mac_tcc_migration") : L.tr("update.mac_tcc_preserved"),
            color: DesignColors.bodyMuted,
            lineBreakMode: .byWordWrapping
        )

        checkButton.title = L.tr("update.btn.check_again")
        releasePageButton.title = L.tr("update.btn.release_page")
        updateNowButton.title = L.tr("update.btn.update_now")
        closeButton.title = isBusy ? L.tr("update.btn.cancel") : L.tr("update.btn.close")

        if let res = latestResult, !isBusy {
            applyEvaluatedResult(res)
        } else if !isBusy && statusLabel.stringValue.isEmpty {
            setStatusText(L.tr("update.status.idle"), color: DesignColors.bodyOnDark)
        }
        updateButtonStates()
    }

    /// Builds the alternating dark hero band (`#272729`), parchment notes region (`#f5f5f7`),
    /// `store-utility-card` (`18px` radius), and bottom sticky action strip.
    ///
    /// - Parameters:
    ///   - win: Hosting `NSWindow`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `init()`.
    private func setupUI(in win: NSWindow) {
        let root = NSView(frame: win.contentView?.bounds ?? .zero)
        root.autoresizingMask = [.width, .height]

        // 1. Dark Hero Header Tile (`product-tile-dark`: `#272729`, zero radius)
        let heroTile = AppleTileView(backgroundColor: DesignColors.surfaceTile1)

        titleLabel.translatesAutoresizingMaskIntoConstraints = false
        currentVersionLabel.translatesAutoresizingMaskIntoConstraints = false

        let titleStack = NSStackView(views: [titleLabel, currentVersionLabel])
        titleStack.orientation = .vertical
        titleStack.alignment = .leading
        titleStack.spacing = 4
        titleStack.translatesAutoresizingMaskIntoConstraints = false

        statusLabel.maximumNumberOfLines = 3
        statusLabel.preferredMaxLayoutWidth = 512
        statusLabel.translatesAutoresizingMaskIntoConstraints = false

        tccNoteLabel.maximumNumberOfLines = 2
        tccNoteLabel.preferredMaxLayoutWidth = 512
        tccNoteLabel.translatesAutoresizingMaskIntoConstraints = false

        progressBar.isHidden = true

        heroTile.addSubview(heroIconView)
        heroTile.addSubview(titleStack)
        heroTile.addSubview(statusLabel)
        heroTile.addSubview(tccNoteLabel)
        heroTile.addSubview(progressBar)

        // 2. Parchment Body Band (`canvas-parchment`: `#f5f5f7`) hosting `store-utility-card`
        let bodyTile = AppleTileView(backgroundColor: DesignColors.canvasParchment)
        let notesCard = AppleUtilityCard()
        let notesDivider = AppleHairlineView(color: DesignColors.dividerSoft)

        notesHeaderLabel.translatesAutoresizingMaskIntoConstraints = false

        notesTextView.isEditable = false
        notesTextView.isSelectable = true
        notesTextView.drawsBackground = true
        notesTextView.backgroundColor = DesignColors.canvas
        notesTextView.textColor = DesignColors.inkMuted80
        notesTextView.font = DesignTextStyle.caption.font()
        notesTextView.textContainerInset = NSSize(width: 14, height: 12)
        notesTextView.autoresizingMask = [.width]

        let notesScroll = NSScrollView()
        notesScroll.translatesAutoresizingMaskIntoConstraints = false
        notesScroll.hasVerticalScroller = true
        notesScroll.borderType = .noBorder
        notesScroll.drawsBackground = true
        notesScroll.backgroundColor = DesignColors.canvas
        notesScroll.documentView = notesTextView

        notesCard.addSubview(notesHeaderLabel)
        notesCard.addSubview(notesDivider)
        notesCard.addSubview(notesScroll)

        bodyTile.addSubview(notesCard)

        // 3. Bottom Action Bar (`floating-sticky-bar`: `#f5f5f7` + 1px `#e0e0e0` top hairline)
        let actionBar = AppleTileView(
            backgroundColor: DesignColors.canvasParchment,
            topHairline: DesignColors.hairline
        )

        checkButton.onPress = { [weak self] in self?.checkAgainClicked() }
        releasePageButton.onPress = { [weak self] in self?.openReleasePageClicked() }

        closeButton.keyEquivalent = "\u{1b}"
        closeButton.onPress = { [weak self] in self?.closeOrCancelClicked() }

        updateNowButton.keyEquivalent = "\r"
        updateNowButton.onPress = { [weak self] in self?.updateNowClicked() }

        let spacer = NSView()
        spacer.setContentHuggingPriority(.defaultLow, for: .horizontal)

        let buttonRow = NSStackView(views: [
            checkButton,
            releasePageButton,
            spacer,
            closeButton,
            updateNowButton,
        ])
        buttonRow.orientation = .horizontal
        buttonRow.alignment = .centerY
        buttonRow.spacing = DesignSpacing.xs
        buttonRow.translatesAutoresizingMaskIntoConstraints = false
        actionBar.addSubview(buttonRow)

        root.addSubview(heroTile)
        root.addSubview(bodyTile)
        root.addSubview(actionBar)

        NSLayoutConstraint.activate([
            heroTile.topAnchor.constraint(equalTo: root.topAnchor),
            heroTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            heroTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),

            heroIconView.topAnchor.constraint(equalTo: heroTile.topAnchor, constant: 20),
            heroIconView.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.lg),

            titleStack.centerYAnchor.constraint(equalTo: heroIconView.centerYAnchor),
            titleStack.leadingAnchor.constraint(equalTo: heroIconView.trailingAnchor, constant: 14),
            titleStack.trailingAnchor.constraint(lessThanOrEqualTo: heroTile.trailingAnchor, constant: -DesignSpacing.lg),

            statusLabel.topAnchor.constraint(equalTo: heroIconView.bottomAnchor, constant: 14),
            statusLabel.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.lg),
            statusLabel.trailingAnchor.constraint(equalTo: heroTile.trailingAnchor, constant: -DesignSpacing.lg),

            tccNoteLabel.topAnchor.constraint(equalTo: statusLabel.bottomAnchor, constant: 6),
            tccNoteLabel.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.lg),
            tccNoteLabel.trailingAnchor.constraint(equalTo: heroTile.trailingAnchor, constant: -DesignSpacing.lg),

            progressBar.topAnchor.constraint(equalTo: tccNoteLabel.bottomAnchor, constant: DesignSpacing.sm),
            progressBar.leadingAnchor.constraint(equalTo: heroTile.leadingAnchor, constant: DesignSpacing.lg),
            progressBar.trailingAnchor.constraint(equalTo: heroTile.trailingAnchor, constant: -DesignSpacing.lg),
            progressBar.bottomAnchor.constraint(equalTo: heroTile.bottomAnchor, constant: -16),

            bodyTile.topAnchor.constraint(equalTo: heroTile.bottomAnchor),
            bodyTile.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            bodyTile.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            bodyTile.bottomAnchor.constraint(equalTo: actionBar.topAnchor),

            notesCard.topAnchor.constraint(equalTo: bodyTile.topAnchor, constant: DesignSpacing.md),
            notesCard.leadingAnchor.constraint(equalTo: bodyTile.leadingAnchor, constant: DesignSpacing.lg),
            notesCard.trailingAnchor.constraint(equalTo: bodyTile.trailingAnchor, constant: -DesignSpacing.lg),
            notesCard.bottomAnchor.constraint(equalTo: bodyTile.bottomAnchor, constant: -DesignSpacing.md),

            notesHeaderLabel.topAnchor.constraint(equalTo: notesCard.topAnchor, constant: DesignSpacing.sm),
            notesHeaderLabel.leadingAnchor.constraint(equalTo: notesCard.leadingAnchor, constant: DesignSpacing.md),
            notesHeaderLabel.trailingAnchor.constraint(equalTo: notesCard.trailingAnchor, constant: -DesignSpacing.md),

            notesDivider.topAnchor.constraint(equalTo: notesHeaderLabel.bottomAnchor, constant: DesignSpacing.xs),
            notesDivider.leadingAnchor.constraint(equalTo: notesCard.leadingAnchor, constant: DesignSpacing.md),
            notesDivider.trailingAnchor.constraint(equalTo: notesCard.trailingAnchor, constant: -DesignSpacing.md),
            notesDivider.heightAnchor.constraint(equalToConstant: 1.0),

            notesScroll.topAnchor.constraint(equalTo: notesDivider.bottomAnchor, constant: 2),
            notesScroll.leadingAnchor.constraint(equalTo: notesCard.leadingAnchor),
            notesScroll.trailingAnchor.constraint(equalTo: notesCard.trailingAnchor),
            notesScroll.bottomAnchor.constraint(equalTo: notesCard.bottomAnchor),

            actionBar.leadingAnchor.constraint(equalTo: root.leadingAnchor),
            actionBar.trailingAnchor.constraint(equalTo: root.trailingAnchor),
            actionBar.bottomAnchor.constraint(equalTo: root.bottomAnchor),
            actionBar.heightAnchor.constraint(equalToConstant: 60),

            buttonRow.leadingAnchor.constraint(equalTo: actionBar.leadingAnchor, constant: DesignSpacing.lg),
            buttonRow.trailingAnchor.constraint(equalTo: actionBar.trailingAnchor, constant: -DesignSpacing.lg),
            buttonRow.centerYAnchor.constraint(equalTo: actionBar.centerYAnchor),
        ])

        win.contentView = root
    }

    /// Updates `statusLabel` with `captionStrong` (`14px` / 600) attributed styling on the dark hero tile.
    ///
    /// - Parameters:
    ///   - text: Status message text.
    ///   - color: Foreground color from `DesignColors` (`bodyOnDark`, `primaryOnDark`, or `bodyMuted`).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `setStatusText("Checking...", color: DesignColors.bodyOnDark)`
    private func setStatusText(_ text: String, color: NSColor) {
        statusLabel.attributedStringValue = DesignTextStyle.captionStrong.attributed(
            text,
            color: color,
            lineBreakMode: .byWordWrapping,
            tabularDigits: true
        )
    }

    /// Populates status banner and release notes box from an evaluated `UpdateCheckResultDTO`.
    ///
    /// - Parameters:
    ///   - res: Evaluated manual check result from `riftshot-core`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `applyEvaluatedResult(result)`
    private func applyEvaluatedResult(_ res: UpdateCheckResultDTO) {
        if res.has_update {
            if res.asset != nil && res.checksums_url != nil {
                setStatusText(
                    L.tr(
                        "update.status.available",
                        ["latest": res.latest_version, "current": res.current_version]
                    ),
                    color: DesignColors.primaryOnDark
                )
            } else {
                setStatusText(
                    L.tr("update.status.no_asset", ["latest": res.latest_version]),
                    color: DesignColors.bodyMuted
                )
            }
        } else {
            setStatusText(
                L.tr("update.status.up_to_date", ["version": res.current_version]),
                color: DesignColors.bodyOnDark
            )
        }

        let notes = res.release_notes.trimmingCharacters(in: .whitespacesAndNewlines)
        let displayNotes = notes.isEmpty ? L.tr("update.notes_empty") : notes
        let styledNotes = DesignTextStyle.caption.attributed(
            displayNotes,
            color: DesignColors.inkMuted80,
            lineBreakMode: .byWordWrapping
        )
        notesTextView.textStorage?.setAttributedString(styledNotes)
    }

    /// Enables or disables action buttons based on current check/download/install state.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `updateButtonStates()`
    private func updateButtonStates() {
        let canInstall = !isBusy
            && (latestResult?.has_update == true)
            && (latestResult?.asset != nil)
            && (latestResult?.checksums_url != nil)

        checkButton.isEnabled = !isBusy
        updateNowButton.isEnabled = canInstall
        closeButton.title = isBusy ? L.tr("update.btn.cancel") : L.tr("update.btn.close")
    }

    /// Starts a fresh manual release check when the user clicks **Check Again**.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `checkButton`.
    private func checkAgainClicked() {
        beginManualCheck()
    }

    /// Opens the GitHub Releases page in the user's default browser.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `releasePageButton`.
    private func openReleasePageClicked() {
        let urlStr = latestResult?.html_url
            ?? (try? CoreBridge.updateConfig().releases_url)
            ?? "https://github.com/cyhfvg/RiftShot/releases"
        if let url = URL(string: urlStr) {
            NSWorkspace.shared.open(url)
        }
    }

    /// Explicitly starts manual download, SHA-256 verification, TCC-safe re-signing, and in-place installation.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never; errors are displayed inside `statusLabel`.
    /// - Example: Wired to `updateNowButton`.
    private func updateNowClicked() {
        guard !isBusy, let update = latestResult, update.has_update else { return }
        activeTask?.cancel()
        isBusy = true
        progressBar.isHidden = false
        progressBar.setDeterminate(fraction: 0.0)
        updateButtonStates()

        activeTask = Task { @MainActor [weak self] in
            guard let self else { return }
            do {
                try await MacUpdateManager.downloadAndInstall(update: update) { phase in
                    self.handleProgressPhase(phase)
                }
            } catch is CancellationError {
                self.isBusy = false
                self.isInstallingFinalSwap = false
                self.progressBar.stopAnimation()
                self.progressBar.isHidden = true
                if let res = self.latestResult {
                    self.applyEvaluatedResult(res)
                }
                self.updateButtonStates()
            } catch {
                self.isBusy = false
                self.isInstallingFinalSwap = false
                self.progressBar.stopAnimation()
                self.progressBar.isHidden = true
                self.setStatusText(
                    L.tr("update.status.failed", ["error": error.localizedDescription]),
                    color: DesignColors.bodyMuted
                )
                self.updateButtonStates()
            }
        }
    }

    /// Updates progress bar and localized status string during download, verification, and installation phases.
    ///
    /// - Parameters:
    ///   - phase: Active `MacUpdatePhase`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called on MainActor from `MacUpdateManager.downloadAndInstall`.
    private func handleProgressPhase(_ phase: MacUpdatePhase) {
        switch phase {
        case .downloading(let fileName, let written, let total):
            if total > 0 {
                let frac = min(1.0, max(0.0, Double(written) / Double(total)))
                let pct = Int((frac * 100.0).rounded())
                progressBar.setDeterminate(fraction: frac)
                setStatusText(
                    L.tr("update.status.downloading", ["file": fileName, "pct": "\(pct)"]),
                    color: DesignColors.primaryOnDark
                )
            } else {
                progressBar.startIndeterminate()
                let kb = max(0, written / 1024)
                setStatusText(
                    L.tr("update.status.downloading_unknown", ["file": fileName, "kb": "\(kb)"]),
                    color: DesignColors.primaryOnDark
                )
            }
        case .verifying:
            progressBar.startIndeterminate()
            setStatusText(L.tr("update.status.verifying"), color: DesignColors.bodyOnDark)
        case .installing:
            isInstallingFinalSwap = true
            progressBar.startIndeterminate()
            setStatusText(L.tr("update.status.installing"), color: DesignColors.bodyOnDark)
        }
    }

    /// Cancels in-flight checks/downloads if the user closes the window via the titlebar close button,
    /// while blocking closure during the final atomic bundle swap.
    ///
    /// - Parameters:
    ///   - sender: Update window requesting close.
    /// - Returns: `false` during the final atomic swap, `true` otherwise.
    /// - Throws: Never.
    /// - Example: Invoked automatically by AppKit via `NSWindowDelegate`.
    public func windowShouldClose(_ sender: NSWindow) -> Bool {
        if isInstallingFinalSwap {
            return false
        }
        if isBusy {
            activeTask?.cancel()
            isBusy = false
            progressBar.stopAnimation()
            progressBar.isHidden = true
            updateButtonStates()
        }
        return true
    }

    /// Cancels an active check/download task or closes the Software Update window when idle.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Wired to `closeButton`.
    private func closeOrCancelClicked() {
        if isBusy {
            activeTask?.cancel()
            isBusy = false
            progressBar.stopAnimation()
            progressBar.isHidden = true
            if let res = latestResult {
                applyEvaluatedResult(res)
            } else {
                setStatusText(L.tr("update.status.idle"), color: DesignColors.bodyOnDark)
            }
            updateButtonStates()
        } else {
            window?.close()
        }
    }
}
