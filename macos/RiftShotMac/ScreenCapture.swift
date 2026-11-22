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
    /// Backing `CGImage` used for crisp live overlay rendering and loupe magnification.
    public let cgImage: CGImage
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
            detail =
                "RiftShot was launched as a standalone CLI binary from a terminal\(hostDesc):\n"
                + "\(execPath)\n\n"
                + "On macOS, Screen Recording permission for bare binaries is attributed to the parent terminal app, not the binary itself.\n\n"
                + "Choose either option:\n"
                + "1. Enable your terminal app\(hostDesc) in System Settings → Privacy & Security → Screen Recording, then quit and reopen the terminal.\n"
                + "2. Or launch the packaged app bundle so RiftShot has its own permission entry:\n"
                + "   ./scripts/build_macos_app.sh && open dist/RiftShot.app"
        } else {
            detail =
                "RiftShot requires Screen Recording access to capture your displays.\n\n"
                + "1. Open System Settings → Privacy & Security → Screen Recording.\n"
                + "2. Enable RiftShot (if you rebuilt RiftShot, remove the old entry with '-' and re-add dist/RiftShot.app).\n"
                + "3. Quit and reopen RiftShot."
        }

        let alert = NSAlert()
        alert.alertStyle = .informational
        alert.messageText = "Screen Recording Permission Required"
        alert.informativeText = detail
        alert.addButton(withTitle: "Open System Settings")
        alert.addButton(withTitle: "Cancel")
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

    /// Captures all active displays using `ScreenCaptureKit` (`SCScreenshotManager` on macOS 14+).
    ///
    /// Calls `SCShareableContent` directly without gating on `CGPreflightScreenCaptureAccess()`,
    /// avoiding false negatives on macOS 15+ when permission is granted to the parent terminal or ad-hoc binary.
    ///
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
        let primaryHeight = primaryScreen.frame.height

        if #available(macOS 14.0, *) {
            Task {
                do {
                    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                    var results: [CapturedDisplay] = []

                    for screen in screens {
                        guard let num = screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as? NSNumber else {
                            continue
                        }
                        let dispID = CGDirectDisplayID(num.uint32Value)
                        guard let scDisplay = content.displays.first(where: { $0.displayID == dispID }) else {
                            continue
                        }
                        let scale = max(1.0, Double(screen.backingScaleFactor))
                        let config = SCStreamConfiguration()
                        config.width = Int((Double(screen.frame.width) * scale).rounded())
                        config.height = Int((Double(screen.frame.height) * scale).rounded())
                        config.showsCursor = false
                        config.capturesAudio = false

                        let filter = SCContentFilter(display: scDisplay, excludingWindows: [])
                        let cgImage = try await SCScreenshotManager.captureImage(
                            contentFilter: filter,
                            configuration: config
                        )
                        guard let coreImg = CoreImageData.from(cgImage: cgImage) else {
                            continue
                        }

                        // Convert AppKit bottom-left frame to top-left virtual desktop logical coordinates
                        let topLeftY = Double(primaryHeight - (screen.frame.origin.y + screen.frame.height))
                        let geom = DisplayGeometryDTO(
                            origin_x: Double(screen.frame.origin.x),
                            origin_y: topLeftY,
                            width: Double(screen.frame.width),
                            height: Double(screen.frame.height),
                            scale_factor: scale
                        )
                        results.append(
                            CapturedDisplay(
                                displayID: dispID,
                                appKitFrame: screen.frame,
                                geometry: geom,
                                image: coreImg,
                                cgImage: cgImage
                            )
                        )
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

    /// Copies a `CoreImageData` image to the macOS general clipboard (`NSPasteboard`) as PNG and TIFF.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to place on the clipboard.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if PNG encoding fails.
    /// - Example: `try MacScreenCapture.copyImageToPasteboard(img)`
    @MainActor
    public static func copyImageToPasteboard(_ image: CoreImageData) throws {
        let pngData = try CoreBridge.encode(image: image, format: "png", quality: 100)
        let pb = NSPasteboard.general
        pb.clearContents()
        pb.setData(pngData, forType: .png)
        if let nsImg = image.toNSImage(), let tiff = nsImg.tiffRepresentation {
            pb.setData(tiff, forType: .tiff)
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

    /// Presents a native `NSSavePanel` with format selection (`PNG`, `JPEG`, `WebP`) and saves encoded bytes.
    ///
    /// - Parameters:
    ///   - image: RGBA8 image to export.
    ///   - defaultName: Suggested filename stem without extension.
    ///   - parentWindow: Optional window to anchor the panel.
    /// - Returns: Saved file `URL`, or `nil` if cancelled.
    /// - Throws: `CoreBridgeError` or filesystem `Error` if encoding or writing fails.
    /// - Example: `let saved = try MacScreenCapture.saveImageInteractive(img, defaultName: "RiftShot")`
    @MainActor
    @discardableResult
    public static func saveImageInteractive(
        _ image: CoreImageData,
        defaultName: String = "RiftShot",
        parentWindow: NSWindow? = nil
    ) throws -> URL? {
        let panel = NSSavePanel()
        panel.title = "Save Screenshot"
        panel.nameFieldStringValue = "\(defaultName).png"
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false

        let accessory = NSView(frame: NSRect(x: 0, y: 0, width: 280, height: 34))
        let label = NSTextField(labelWithString: "Format:")
        label.frame = NSRect(x: 8, y: 8, width: 58, height: 20)
        let popup = NSPopUpButton(frame: NSRect(x: 70, y: 5, width: 190, height: 26), pullsDown: false)
        popup.addItems(withTitles: ["PNG (Lossless)", "JPEG (Quality 90)", "WebP (Lossless)"])
        accessory.addSubview(label)
        accessory.addSubview(popup)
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
            switch popup.indexOfSelectedItem {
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

        let encoded = try CoreBridge.encode(image: image, format: format, quality: 90)
        try encoded.write(to: url, options: .atomic)
        _ = parentWindow
        return url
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
        panel.title = allowMultiple ? "Import Images for Stitching" : "Open Image in Editor"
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

    /// Rasterizes a UTF-8 string using native macOS AppKit/CoreText into a `CoreImageData` bitmap
    /// so non-ASCII/CJK/Emoji annotations burn accurately into exported images.
    ///
    /// - Parameters:
    ///   - text: Text string to rasterize.
    ///   - fontSize: Font point size.
    ///   - color: Foreground `NSColor`.
    /// - Returns: Rasterized RGBA8 bitmap, or `nil` if empty.
    /// - Throws: Never.
    /// - Example: `let bmp = MacScreenCapture.rasterizeNativeText("步骤一", fontSize: 18, color: .red)`
    public static func rasterizeNativeText(
        _ text: String,
        fontSize: CGFloat,
        color: NSColor
    ) -> CoreImageData? {
        guard !text.isEmpty else { return nil }
        let font = NSFont.systemFont(ofSize: max(8.0, fontSize), weight: .semibold)
        let attrs: [NSAttributedString.Key: Any] = [
            .font: font,
            .foregroundColor: color,
        ]
        let attrStr = NSAttributedString(string: text, attributes: attrs)
        let bounds = attrStr.boundingRect(
            with: NSSize(width: 2048, height: 2048),
            options: [.usesLineFragmentOrigin, .usesFontLeading]
        )
        let w = max(1, Int(ceil(bounds.width)) + 4)
        let h = max(1, Int(ceil(bounds.height)) + 4)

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
        attrStr.draw(in: NSRect(x: 2, y: 2, width: w - 4, height: h - 4))
        NSGraphicsContext.restoreGraphicsState()

        guard let cg = bitmap.cgImage else { return nil }
        return CoreImageData.from(cgImage: cg)
    }
}
