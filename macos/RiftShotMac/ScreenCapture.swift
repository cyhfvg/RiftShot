import AppKit
import CoreGraphics
import Foundation
import ScreenCaptureKit
import UniformTypeIdentifiers

/// Captured display snapshot paired with its logical geometry and backing scale factor.
public struct CapturedDisplay: Sendable {
    /// macOS display identifier (`CGDirectDisplayID`).
    public let displayID: CGDirectDisplayID
    /// AppKit screen frame in global AppKit coordinates (origin at bottom-left of primary screen).
    public let appKitFrame: NSRect
    /// Top-left virtual desktop geometry passed directly into `riftshot-core`.
    public let geometry: DisplayGeometryDTO
    /// Full-display physical RGBA8 capture buffer.
    public let image: CoreImageData
    /// Overlay image viewing the same bytes as `image`. Not a second pixel buffer.
    public let cgImage: CGImage
    /// Virtual-desktop origin of this display, i.e. `geometry.origin_x` / `geometry.origin_y`.
    /// Derived from `appKitFrame` against the primary screen's AppKit origin so captures taken
    /// while displays are rearranged still line up with the frozen snapshots.
    public let virtualOrigin: NSPoint
}

/// Errors raised by macOS screen capture, permissions, clipboard, or file dialogs.
public enum MacCaptureError: Error, LocalizedError {
    case permissionDenied
    case noDisplaysFound
    case captureFailed(String)

    /// Returns a human-readable localized error description.
    ///
    /// - Parameters: None.
    /// - Returns: Error message text.
    /// - Throws: Never.
    /// - Example: `let msg = err.localizedDescription`
    public var errorDescription: String? {
        switch self {
        case .permissionDenied:
            return "Screen Recording permission is required. Open System Settings -> Privacy & Security -> Screen Recording and enable RiftShot."
        case .noDisplaysFound:
            return "No active display was found to capture."
        case .captureFailed(let detail):
            return "Screen capture failed: \(detail)"
        }
    }
}

/// macOS platform services for ScreenCaptureKit capture, Screen Recording permissions, clipboard, and save/open panels.
public enum MacScreenCapture {
    /// Checks whether the process currently holds macOS Screen Recording permission.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if Screen Recording access is already granted.
    /// - Throws: Never.
    /// - Example: `if !MacScreenCapture.hasScreenRecordingPermission() { ... }`
    public static func hasScreenRecordingPermission() -> Bool {
        CGPreflightScreenCaptureAccess()
    }

    /// Triggers the macOS system prompt for Screen Recording permission and returns current status.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if permission is granted.
    /// - Throws: Never.
    /// - Example: `let ok = MacScreenCapture.requestScreenRecordingPermission()`
    @discardableResult
    public static func requestScreenRecordingPermission() -> Bool {
        CGRequestScreenCaptureAccess()
    }

    /// Opens macOS System Settings directly to Privacy & Security -> Screen Recording.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `MacScreenCapture.openScreenRecordingSettings()`
    public static func openScreenRecordingSettings() {
        if let url = URL(string: "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture") {
            NSWorkspace.shared.open(url)
        }
    }

    /// Runs an authoritative asynchronous `ScreenCaptureKit` probe to verify live Screen Recording access.
    ///
    /// Unlike `CGPreflightScreenCaptureAccess()`, this reflects permissions inherited from a parent
    /// terminal (when running the bare single-file binary) and never returns stale preflight denials.
    ///
    /// - Parameters:
    ///   - completion: Main-actor callback receiving `true` when Screen Recording is permitted.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `MacScreenCapture.probeScreenCapturePermission { granted in ... }`
    @MainActor
    public static func probeScreenCapturePermission(
        completion: @escaping @MainActor (Bool) -> Void
    ) {
        if #available(macOS 14.0, *) {
            Task {
                do {
                    _ = try await SCShareableContent.excludingDesktopWindows(
                        false,
                        onScreenWindowsOnly: true
                    )
                    await MainActor.run { completion(true) }
                } catch {
                    await MainActor.run { completion(false) }
                }
            }
        } else {
            completion(hasScreenRecordingPermission())
        }
    }

    /// Shows a native guidance alert explaining how to grant macOS Screen Recording permission,
    /// including terminal parent-process attribution when running the bare single-file binary.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `MacScreenCapture.presentPermissionGuide()`
    @MainActor
    public static func presentPermissionGuide() {
        _ = requestScreenRecordingPermission()
        let isAppBundle = Bundle.main.bundlePath.hasSuffix(".app")
        let termProgram = ProcessInfo.processInfo.environment["TERM_PROGRAM"]
        let execPath = Bundle.main.executablePath ?? CommandLine.arguments.first ?? "RiftShot"

        let detail: String
        if !isAppBundle {
            let hostDesc = termProgram.map { " (\($0))" } ?? ""
            detail = L.tr("perm.guide_cli", ["host": hostDesc, "path": execPath])
        } else {
            detail = L.tr("perm.guide_bundle")
        }

        let alert = NSAlert()
        alert.alertStyle = .informational
        alert.icon = AppIcons.applicationIcon()
        alert.messageText = L.tr("perm.required_title")
        alert.informativeText = detail
        alert.addButton(withTitle: L.tr("perm.open_settings"))
        alert.addButton(withTitle: L.tr("overlay.cancel"))
        if alert.runModal() == .alertFirstButtonReturn {
            openScreenRecordingSettings()
        }
    }

    /// Detects whether a `ScreenCaptureKit` error indicates macOS TCC Screen Recording denial.
    ///
    /// - Parameters:
    ///   - error: Error thrown by `SCShareableContent` or `SCScreenshotManager`.
    /// - Returns: `true` if the failure was caused by missing Screen Recording authorization.
    /// - Throws: Never.
    /// - Example: `if MacScreenCapture.isPermissionDeniedError(err) { ... }`
    private static func isPermissionDeniedError(_ error: Error) -> Bool {
        let nsErr = error as NSError
        // SCStreamError.userDeclined == -3801 in com.apple.ScreenCaptureKit.SCStreamErrorDomain
        if nsErr.domain == SCStreamErrorDomain && nsErr.code == SCStreamError.userDeclined.rawValue {
            return true
        }
        let lower = nsErr.localizedDescription.lowercased()
        return lower.contains("declined") || lower.contains("tcc") || lower.contains("permission")
    }

    /// Captures all active displays concurrently using `ScreenCaptureKit` (`SCScreenshotManager` on macOS 14+).
    ///
    /// Each display keeps one RGBA buffer. The overlay `CGImage` views those bytes.
    /// Calls `SCShareableContent` directly without gating on `CGPreflightScreenCaptureAccess()`,
    /// avoiding false negatives on macOS 15+ when permission is granted to the parent terminal or ad-hoc binary.
    /// - Parameters:
    ///   - completion: Main-actor callback receiving either the list of captured displays or an error.
    /// - Returns: None.
    /// - Throws: Never; failures are delivered via `completion(.failure(...))`.
    /// - Example: `MacScreenCapture.captureAllDisplays { result in ... }`
    @MainActor
    public static func captureAllDisplays(
        completion: @escaping @MainActor (Result<[CapturedDisplay], Error>) -> Void
    ) {
        let screens = NSScreen.screens
        guard let primaryScreen = screens.first else {
            completion(.failure(MacCaptureError.noDisplaysFound))
            return
        }
        let primaryFrame = primaryScreen.frame

        if #available(macOS 14.0, *) {
            var jobs: [DisplayCaptureJob] = []
            jobs.reserveCapacity(screens.count)
            for (index, screen) in screens.enumerated() {
                guard let num = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else {
                    continue
                }
                jobs.append(
                    DisplayCaptureJob(
                        index: index,
                        displayID: CGDirectDisplayID(num.uint32Value),
                        frame: screen.frame,
                        scale: max(1.0, Double(screen.backingScaleFactor))
                    )
                )
            }
            Task.detached {
                do {
                    let content = try await SCShareableContent.excludingDesktopWindows(
                        false,
                        onScreenWindowsOnly: true
                    )
                    let results = try await withThrowingTaskGroup(of: (Int, CapturedDisplay)?.self) { group in
                        for job in jobs {
                            guard let scDisplay = content.displays.first(where: { $0.displayID == job.displayID }) else {
                                continue
                            }
                            group.addTask {
                                guard let shot = try await MacScreenCapture.captureDisplay(
                                    job: job,
                                    display: scDisplay,
                                    primaryFrame: primaryFrame
                                ) else {
                                    return nil
                                }
                                return (job.index, shot)
                            }
                        }
                        var found: [(Int, CapturedDisplay)] = []
                        for try await item in group {
                            if let item {
                                found.append(item)
                            }
                        }
                        found.sort { $0.0 < $1.0 }
                        return found.map(\.1)
                    }
                    await MainActor.run {
                        if results.isEmpty {
                            completion(.failure(MacCaptureError.noDisplaysFound))
                        } else {
                            completion(.success(results))
                        }
                    }
                } catch {
                    let mapped: Error = isPermissionDeniedError(error)
                        ? MacCaptureError.permissionDenied
                        : MacCaptureError.captureFailed(error.localizedDescription)
                    await MainActor.run {
                        completion(.failure(mapped))
                    }
                }
            }
        } else {
            completion(.failure(MacCaptureError.captureFailed("macOS 14.0+ ScreenCaptureKit is required")))
        }
    }

    /// One display to capture. Values are copied off the main actor before the parallel tasks start.
    private struct DisplayCaptureJob: Sendable {
        let index: Int
        let displayID: CGDirectDisplayID
        let frame: CGRect
        let scale: Double
    }

    /// Captures one display into a single RGBA buffer and a `CGImage` that views those bytes.
    ///
    /// - Parameters:
    ///   - job: Display id, frame, scale, and result order.
    ///   - display: ScreenCaptureKit display to shoot.
    ///   - primaryFrame: Primary screen AppKit frame used to convert AppKit bottom-left
    ///     frames into Quartz top-left virtual-desktop coordinates (`primary.origin = (0, 0)`).
    /// - Returns: The captured display, or `nil` when the RGBA buffer cannot be built.
    /// - Throws: ScreenCaptureKit errors from `SCScreenshotManager.captureImage`.
    /// - Example: `let shot = try await MacScreenCapture.captureDisplay(job: job, display: screen, primaryFrame: screenFrame)`
    @available(macOS 14.0, *)
    private static func captureDisplay(
        job: DisplayCaptureJob,
        display: SCDisplay,
        primaryFrame: CGRect
    ) async throws -> CapturedDisplay? {
        let config = SCStreamConfiguration()
        config.width = Int((Double(job.frame.width) * job.scale).rounded())
        config.height = Int((Double(job.frame.height) * job.scale).rounded())
        config.showsCursor = false
        config.capturesAudio = false
        let filter = SCContentFilter(display: display, excludingWindows: [])
        let shot = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
        guard let image = CoreImageData.from(cgImage: shot), let cgImage = image.toCGImage() else {
            return nil
        }
        let virtualOriginX = Double(job.frame.origin.x - primaryFrame.origin.x)
        let virtualOriginY = Double(primaryFrame.maxY - job.frame.maxY)
        return CapturedDisplay(
            displayID: job.displayID,
            appKitFrame: job.frame,
            geometry: DisplayGeometryDTO(
                origin_x: virtualOriginX,
                origin_y: virtualOriginY,
                width: Double(job.frame.width),
                height: Double(job.frame.height),
                scale_factor: job.scale
            ),
            image: image,
            cgImage: cgImage,
            virtualOrigin: NSPoint(x: virtualOriginX, y: virtualOriginY)
        )
    }

    /// Reads the current virtual-desktop geometry of `displayID` on the main actor.
    ///
    /// AppKit screen state is queried only on the main thread. Scrolling capture uses this to
    /// detect a mid-session origin, size, or scale change before cropping the next frame.
    ///
    /// - Parameters:
    ///   - displayID: Display whose current geometry should be read.
    /// - Returns: Current `DisplayGeometryDTO`, or `nil` when the display is gone.
    /// - Throws: Never.
    /// - Example: `let live = await MacScreenCapture.currentGeometry(for: display.displayID)`
    @MainActor
    public static func currentGeometry(for displayID: CGDirectDisplayID) -> DisplayGeometryDTO? {
        let screens = NSScreen.screens
        guard
            let primaryFrame = screens.first?.frame,
            let screen = screens.first(where: { candidate in
                guard let num = candidate.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else {
                    return false
                }
                return CGDirectDisplayID(num.uint32Value) == displayID
            })
        else {
            return nil
        }
        let frame = screen.frame
        return DisplayGeometryDTO(
            origin_x: Double(frame.origin.x - primaryFrame.origin.x),
            origin_y: Double(primaryFrame.maxY - frame.maxY),
            width: Double(frame.width),
            height: Double(frame.height),
            scale_factor: max(1.0, Double(screen.backingScaleFactor))
        )
    }

    /// Captures a fresh live RGBA8 frame of the display identified by `reference`, excluding RiftShot's own windows.
    ///
    /// Used by scrolling capture loops so each scroll tick inspects newly rendered pixels on screen
    /// rather than reusing the pre-overlay frozen snapshot.
    ///
    /// - Parameters:
    ///   - reference: Initial `CapturedDisplay` whose display ID, frame, and geometry identify the target display.
    /// - Returns: Fresh `CapturedDisplay` with updated pixels, or `nil` if the display is unavailable.
    /// - Throws: `ScreenCaptureKit` or `MacCaptureError` when live capture fails.
    /// - Example: `let live = try await MacScreenCapture.captureDisplayLive(matching: display)`
    public static func captureDisplayLive(matching reference: CapturedDisplay) async throws -> CapturedDisplay? {
        guard #available(macOS 14.0, *) else {
            throw MacCaptureError.captureFailed("macOS 14.0+ ScreenCaptureKit is required")
        }
        let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
        guard let scDisplay = content.displays.first(where: { $0.displayID == reference.displayID }) else {
            return nil
        }
        let ownPID = ProcessInfo.processInfo.processIdentifier
        let ownApps = content.applications.filter { $0.processID == ownPID }
        let filter = SCContentFilter(
            display: scDisplay,
            excludingApplications: ownApps,
            exceptingWindows: []
        )
        let config = SCStreamConfiguration()
        config.width = Int((reference.geometry.width * reference.geometry.scale_factor).rounded())
        config.height = Int((reference.geometry.height * reference.geometry.scale_factor).rounded())
        config.showsCursor = false
        config.capturesAudio = false
        let shot = try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: config)
        guard let image = CoreImageData.from(cgImage: shot), let cgImage = image.toCGImage() else {
            return nil
        }
        return CapturedDisplay(
            displayID: reference.displayID,
            appKitFrame: reference.appKitFrame,
            geometry: reference.geometry,
            image: image,
            cgImage: cgImage,
            virtualOrigin: reference.virtualOrigin
        )
    }

    /// Copies a `CoreImageData` image to the macOS general clipboard (`NSPasteboard`) according to `quality`.
    ///
    /// In `.compressed` mode, writes a visually lossless 256-color PNG8 without attaching an uncompressed
    /// TIFF representation so pasted files stay compact across chat and web applications.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to place on the clipboard.
    ///   - quality: Desired output quality mode (defaults to `AppStateManager.shared.copyQuality`).
    /// - Returns: Encoded PNG byte length written to the clipboard.
    /// - Throws: `CoreBridgeError` if PNG encoding fails.
    /// - Example: `let bytes = try MacScreenCapture.copyImageToPasteboard(img, quality: .compressed)`
    @MainActor
    @discardableResult
    public static func copyImageToPasteboard(
        _ image: CoreImageData,
        quality: OutputQualityMode? = nil
    ) throws -> Int {
        let mode = quality ?? AppStateManager.shared.copyQuality
        let pngData = try CoreBridge.encode(
            image: image,
            format: "png",
            quality: 100,
            outputQuality: mode
        )
        let pb = NSPasteboard.general
        pb.clearContents()
        let item = NSPasteboardItem()
        item.setData(pngData, forType: .png)
        if mode == .original, let nsImg = image.toNSImage(), let tiff = nsImg.tiffRepresentation {
            item.setData(tiff, forType: .tiff)
        }
        if let fileURL = writeTempPng(pngData) {
            item.setString(fileURL.absoluteString, forType: .fileURL)
        }
        pb.writeObjects([item])
        return pngData.count
    }

    /// Writes PNG bytes to a unique file in the temporary `RiftShot` directory and prunes stale files.
    ///
    /// - Parameters:
    ///   - data: Encoded PNG bytes.
    /// - Returns: The file URL, or `nil` when the write fails.
    /// - Throws: Never.
    /// - Example: `let url = MacScreenCapture.writeTempPng(pngData)`
    public static func writeTempPng(_ data: Data) -> URL? {
        let fm = FileManager.default
        let dir = fm.temporaryDirectory.appendingPathComponent("RiftShot", isDirectory: true)
        do {
            try fm.createDirectory(at: dir, withIntermediateDirectories: true)
            let url = dir.appendingPathComponent("riftshot-\(UUID().uuidString).png")
            try data.write(to: url)
            pruneTempPngs(in: dir, keep: 20)
            return url
        } catch {
            return nil
        }
    }

    /// Retains at most `keep` recent `riftshot-*.png` files inside `dir`, deleting older files best-effort.
    ///
    /// - Parameters:
    ///   - dir: Temporary `RiftShot` directory URL.
    ///   - keep: Maximum number of temporary PNG files to keep.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `pruneTempPngs(in: tempDir, keep: 20)`
    private static func pruneTempPngs(in dir: URL, keep: Int) {
        let fm = FileManager.default
        guard let urls = try? fm.contentsOfDirectory(
            at: dir,
            includingPropertiesForKeys: [.contentModificationDateKey],
            options: [.skipsHiddenFiles]
        ) else {
            return
        }
        let matching = urls.filter {
            $0.lastPathComponent.hasPrefix("riftshot-") && $0.pathExtension.lowercased() == "png"
        }
        guard matching.count > keep else { return }
        let sorted = matching.sorted { a, b in
            let da = (try? a.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            let db = (try? b.resourceValues(forKeys: [.contentModificationDateKey]).contentModificationDate) ?? .distantPast
            return da < db
        }
        for stale in sorted.prefix(matching.count - keep) {
            try? fm.removeItem(at: stale)
        }
    }

    /// Copies plain UTF-8 text (such as a picked hex color) to the macOS general clipboard.
    ///
    /// - Parameters:
    ///   - text: String to copy.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `MacScreenCapture.copyTextToPasteboard("#FF3B30")`
    @MainActor
    public static func copyTextToPasteboard(_ text: String) {
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setString(text, forType: .string)
    }

    /// Formats a default save filename stem with a local `YYYYMMDD_HHMMSS` timestamp suffix.
    ///
    /// Uses an explicit Gregorian calendar and local time zone so the numeric suffix is always
    /// zero-padded ASCII `YYYYMMDD_HHMMSS` regardless of macOS calendar or 12-hour locale preferences.
    ///
    /// - Parameters:
    ///   - baseName: Base filename stem (optional trailing extension is stripped cleanly).
    ///   - date: Timestamp to format (defaults to current local date/time).
    /// - Returns: Timestamped filename stem (e.g. `"RiftShot_20261129_201321"`).
    /// - Throws: Never.
    /// - Example: `MacScreenCapture.timestampedDefaultName("RiftShot-Annotated")`
    public static func timestampedDefaultName(_ baseName: String, at date: Date = Date()) -> String {
        let trimmed = baseName.trimmingCharacters(in: .whitespacesAndNewlines)
        let stripped = (trimmed as NSString).deletingPathExtension
            .trimmingCharacters(in: .whitespacesAndNewlines)
        let stem = stripped.isEmpty ? "RiftShot" : stripped
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = .current
        let c = calendar.dateComponents([.year, .month, .day, .hour, .minute, .second], from: date)
        let suffix = String(
            format: "%04d%02d%02d_%02d%02d%02d",
            c.year ?? 0,
            c.month ?? 0,
            c.day ?? 0,
            c.hour ?? 0,
            c.minute ?? 0,
            c.second ?? 0
        )
        return "\(stem)_\(suffix)"
    }

    /// Result returned by `saveImageInteractive` containing the saved path, byte count, and effective quality mode.
    public struct InteractiveSaveResult: Sendable {
        /// Destination file URL chosen by the user.
        public let url: URL
        /// Encoded file size written to disk in bytes.
        public let byteCount: Int
        /// Effective output quality mode applied during export.
        public let quality: OutputQualityMode
    }

    /// Presents a native `NSSavePanel` with format selection (`PNG`, `JPEG`, `WebP`) and an inline
    /// `Compressed` / `Original` quick-toggle initialized from the user's save preference (or `⌥` override).
    ///
    /// Automatically appends a local `_YYYYMMDD_HHMMSS` timestamp suffix to `defaultName`
    /// (for example `"RiftShot"` becomes `"RiftShot_20261129_201321.png"`).
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to export.
    ///   - defaultName: Base filename stem without extension.
    ///   - initialQuality: Optional starting output quality mode; defaults to `AppStateManager.shared.saveQuality`.
    ///   - parentWindow: Optional window to anchor the panel.
    /// - Returns: `InteractiveSaveResult`, or `nil` if cancelled.
    /// - Throws: `CoreBridgeError` or filesystem `Error` if encoding or writing fails.
    /// - Example: `let saved = try MacScreenCapture.saveImageInteractive(img, defaultName: "RiftShot")`
    @MainActor
    @discardableResult
    public static func saveImageInteractive(
        _ image: CoreImageData,
        defaultName: String = "RiftShot",
        initialQuality: OutputQualityMode? = nil,
        parentWindow: NSWindow? = nil
    ) throws -> InteractiveSaveResult? {
        var chosenQuality = initialQuality ?? AppStateManager.shared.saveQuality
        let stampedStem = timestampedDefaultName(defaultName)
        let panel = NSSavePanel()
        panel.title = L.tr("dialog.save_title")
        panel.nameFieldStringValue = "\(stampedStem).png"
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false

        let accessory = NSView(frame: NSRect(x: 0, y: 0, width: 516, height: 42))
        let label = NSTextField(labelWithString: "")
        label.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("dialog.format_label"),
            color: DesignColors.inkMuted80
        )
        label.frame = NSRect(x: 8, y: 11, width: 58, height: 20)
        let formatChip = AppleDropdownChip(size: .compact)
        formatChip.translatesAutoresizingMaskIntoConstraints = true
        formatChip.frame = NSRect(x: 68, y: 8, width: 176, height: 26)
        formatChip.setOptions([
            AppleDropdownOption(title: "PNG", value: "png"),
            AppleDropdownOption(title: "JPEG", value: "jpeg"),
            AppleDropdownOption(title: L.tr("dialog.format_webp_lossless"), value: "webp"),
        ], selectedIndex: 0)
        formatChip.onSelect = { _, opt in
            let current = panel.nameFieldStringValue
            let stem = (current as NSString).deletingPathExtension
            let nextExt = (opt.value == "jpeg") ? "jpg" : opt.value
            let base = stem.isEmpty ? stampedStem : stem
            panel.nameFieldStringValue = "\(base).\(nextExt)"
        }

        let qualityLabel = NSTextField(labelWithString: "")
        qualityLabel.attributedStringValue = DesignTextStyle.caption.attributed(
            L.tr("dialog.quality_label"),
            color: DesignColors.inkMuted80
        )
        qualityLabel.frame = NSRect(x: 256, y: 11, width: 58, height: 20)

        let compressedChip = AppleActionButton(
            title: L.tr("quality.short.compressed"),
            style: .optionChip(selected: chosenQuality == .compressed),
            size: .compact
        )
        compressedChip.translatesAutoresizingMaskIntoConstraints = true
        compressedChip.frame = NSRect(x: 318, y: 8, width: 92, height: 26)

        let originalChip = AppleActionButton(
            title: L.tr("quality.short.original"),
            style: .optionChip(selected: chosenQuality == .original),
            size: .compact
        )
        originalChip.translatesAutoresizingMaskIntoConstraints = true
        originalChip.frame = NSRect(x: 416, y: 8, width: 92, height: 26)

        compressedChip.onPress = {
            chosenQuality = .compressed
            compressedChip.buttonStyle = .optionChip(selected: true)
            originalChip.buttonStyle = .optionChip(selected: false)
        }
        originalChip.onPress = {
            chosenQuality = .original
            compressedChip.buttonStyle = .optionChip(selected: false)
            originalChip.buttonStyle = .optionChip(selected: true)
        }

        accessory.addSubview(label)
        accessory.addSubview(formatChip)
        accessory.addSubview(qualityLabel)
        accessory.addSubview(compressedChip)
        accessory.addSubview(originalChip)
        panel.accessoryView = accessory

        let response = panel.runModal()
        guard response == .OK, var url = panel.url else {
            return nil
        }

        let extLower = url.pathExtension.lowercased()
        let format: String
        let ext: String
        if extLower == "jpg" || extLower == "jpeg" {
            format = "jpeg"
            ext = extLower
        } else if extLower == "webp" {
            format = "webp"
            ext = "webp"
        } else if extLower == "png" {
            format = "png"
            ext = "png"
        } else {
            switch formatChip.selectedIndex {
            case 1:
                format = "jpeg"
                ext = "jpg"
            case 2:
                format = "webp"
                ext = "webp"
            default:
                format = "png"
                ext = "png"
            }
            url = url.deletingPathExtension().appendingPathExtension(ext)
        }

        let encoded = try CoreBridge.encode(
            image: image,
            format: format,
            quality: chosenQuality.defaultJpegQuality,
            outputQuality: chosenQuality
        )
        try encoded.write(to: url, options: .atomic)
        _ = parentWindow
        return InteractiveSaveResult(url: url, byteCount: encoded.count, quality: chosenQuality)
    }

    /// Presents a native `NSOpenPanel` allowing the user to pick PNG/JPEG/WebP files decoded via `riftshot-core`.
    ///
    /// - Parameters:
    ///   - allowMultiple: Whether multiple files may be selected (used by the Stitcher).
    /// - Returns: Array of `(filename, CoreImageData)` pairs.
    /// - Throws: `CoreBridgeError` or I/O error if a selected file cannot be read or decoded.
    /// - Example: `let loaded = try MacScreenCapture.openImagesInteractive(allowMultiple: true)`
    @MainActor
    public static func openImagesInteractive(allowMultiple: Bool) throws -> [(String, CoreImageData)] {
        let panel = NSOpenPanel()
        panel.title = allowMultiple ? L.tr("dialog.open_stitch_title") : L.tr("dialog.open_editor_title")
        panel.allowsMultipleSelection = allowMultiple
        panel.canChooseDirectories = false
        panel.canChooseFiles = true
        var allowed: [UTType] = [.png, .jpeg]
        if let webp = UTType(filenameExtension: "webp") {
            allowed.append(webp)
        }
        panel.allowedContentTypes = allowed

        guard panel.runModal() == .OK else { return [] }
        var loaded: [(String, CoreImageData)] = []
        for url in panel.urls {
            let data = try Data(contentsOf: url)
            let img = try CoreBridge.decode(data: data)
            loaded.append((url.lastPathComponent, img))
        }
        return loaded
    }

    /// Returns installed macOS font family names with popular Latin & CJK families prioritized first.
    ///
    /// - Parameters: None.
    /// - Returns: Deduplicated ordered array of font family names.
    /// - Throws: Never.
    /// - Example: `let families = MacScreenCapture.availableFontFamilies()`
    @MainActor
    public static func availableFontFamilies() -> [String] {
        let installed = NSFontManager.shared.availableFontFamilies
        let installedSet = Set(installed)
        let preferred = [
            "PingFang SC",
            "PingFang TC",
            "Hiragino Sans",
            "Helvetica Neue",
            "Arial",
            "Georgia",
            "Times New Roman",
            "Avenir Next",
            "Menlo",
            "Courier New",
        ]
        var result: [String] = []
        var seen = Set<String>()
        for name in preferred where installedSet.contains(name) {
            result.append(name)
            seen.insert(name)
        }
        for name in installed.sorted() where !seen.contains(name) {
            result.append(name)
            seen.insert(name)
        }
        return result
    }

    /// Resolves an `NSFont` for the requested optional font family and point size, falling back safely to system font.
    ///
    /// - Parameters:
    ///   - family: Optional macOS font family name (`nil` or empty selects system semibold font).
    ///   - size: Desired font size in points (clamped to `8...200`).
    /// - Returns: Resolved `NSFont`.
    /// - Throws: Never.
    /// - Example: `let font = MacScreenCapture.resolveFont(family: "PingFang SC", size: 24)`
    public static func resolveFont(family: String?, size: CGFloat) -> NSFont {
        let clamped = max(8.0, min(200.0, size))
        if let fam = family?.trimmingCharacters(in: .whitespacesAndNewlines), !fam.isEmpty {
            if let f = NSFontManager.shared.font(withFamily: fam, traits: [], weight: 6, size: clamped) {
                return f
            }
            if let f = NSFontManager.shared.font(withFamily: fam, traits: [], weight: 5, size: clamped) {
                return f
            }
            if let f = NSFont(name: fam, size: clamped) {
                return f
            }
        }
        return NSFont.systemFont(ofSize: clamped, weight: .semibold)
    }

    /// Rasterizes a UTF-8 string using native macOS AppKit/CoreText into a `CoreImageData` bitmap
    /// so custom font families, font sizes, and CJK/Emoji annotations burn accurately into exported images.
    ///
    /// - Parameters:
    ///   - text: Text string to rasterize.
    ///   - fontFamily: Optional macOS font family name (`nil` uses the system font).
    ///   - fontSize: Font point size.
    ///   - color: Foreground `NSColor`.
    /// - Returns: Rasterized RGBA8 bitmap, or `nil` if empty.
    /// - Throws: Never.
    /// - Example: `let bmp = MacScreenCapture.rasterizeNativeText("步骤一", fontFamily: "PingFang SC", fontSize: 24, color: .red)`
    public static func rasterizeNativeText(
        _ text: String,
        fontFamily: String? = nil,
        fontSize: CGFloat,
        color: NSColor
    ) -> CoreImageData? {
        guard !text.isEmpty else { return nil }
        let font = resolveFont(family: fontFamily, size: fontSize)
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: color,
        ]
        let attrStr = NSAttributedString(string: text, attributes: attrs)
        let bounds = attrStr.boundingRect(
            with: NSSize(width: 4096, height: 4096),
            options: [.usesLineFragmentOrigin, .usesFontLeading]
        )
        let padX: CGFloat = 4
        let padY: CGFloat = 4
        let w = max(1, Int(ceil(bounds.width)) + Int(padX * 2) + 2)
        let h = max(1, Int(ceil(bounds.height)) + Int(padY * 2) + 2)

        let rep = NSBitmapImageRep(
            bitmapDataPlanes: nil,
            pixelsWide: w,
            pixelsHigh: h,
            bitsPerSample: 8,
            samplesPerPixel: 4,
            hasAlpha: true,
            isPlanar: false,
            colorSpaceName: .deviceRGB,
            bytesPerRow: w * 4,
            bitsPerPixel: 32
        )
        guard let bitmap = rep, let ctx = NSGraphicsContext(bitmapImageRep: bitmap) else {
            return nil
        }
        NSGraphicsContext.saveGraphicsState()
        NSGraphicsContext.current = ctx
        NSColor.clear.setFill()
        NSRect(x: 0, y: 0, width: w, height: h).fill()
        let drawRect = NSRect(
            x: padX - bounds.origin.x,
            y: padY - bounds.origin.y,
            width: ceil(bounds.width) + 2,
            height: ceil(bounds.height) + 2
        )
        attrStr.draw(in: drawRect)
        NSGraphicsContext.restoreGraphicsState()

        guard let cg = bitmap.cgImage else { return nil }
        return CoreImageData.from(cgImage: cg)
    }
}
