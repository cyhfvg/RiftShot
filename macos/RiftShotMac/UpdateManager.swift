import AppKit
import Foundation

/// Errors thrown during manual update checking, SHA-256 verification, or macOS in-place installation.
public enum MacUpdateError: LocalizedError, Sendable {
    case invalidEndpoint(String)
    case httpStatus(Int)
    case missingAsset
    case missingChecksums
    case extractionFailed(String)
    case missingExtractedBundle
    case signingFailed(String)
    case installFailed(String)

    /// Returns the localized software-update failure shown in the update window.
    ///
    /// - Parameters: None.
    /// - Returns: Translated `update.error.*` text, or `nil` if none applies.
    /// - Throws: Never.
    /// - Example: `updateWindow.setStatusText(error.localizedDescription)`
    public var errorDescription: String? {
        MainActor.assumeIsolated {
            switch self {
            case .invalidEndpoint(let url):
                return L.tr("update.error.invalid_endpoint", ["url": url])
            case .httpStatus(let code):
                return L.tr("update.error.http_status", ["code": String(code)])
            case .missingAsset:
                return L.tr("update.error.missing_asset")
            case .missingChecksums:
                return L.tr("update.error.missing_checksums")
            case .extractionFailed(let detail):
                return L.tr("update.error.extract", ["detail": detail])
            case .missingExtractedBundle:
                return L.tr("update.error.missing_bundle")
            case .signingFailed(let detail):
                return L.tr("update.error.signing", ["detail": detail])
            case .installFailed(let detail):
                return L.tr("update.error.install", ["detail": detail])
            }
        }
    }
}

/// Progress phase reported by `MacUpdateManager` during manual download and installation.
public enum MacUpdatePhase: Sendable {
    case downloading(fileName: String, writtenBytes: Int64, totalBytes: Int64)
    case verifying
    case installing
}

/// Summary of a macOS bundle or binary's code signature inspected via `/usr/bin/codesign`.
private struct CodeSignatureInfo: Sendable {
    let isAdHoc: Bool
    let hasCdhashDR: Bool
    let authority: String?
    let teamID: String?
}

/// Streaming download delegate forwarding byte counts safely to the update UI.
private final class DownloadProgressDelegate: NSObject, URLSessionDownloadDelegate, Sendable {
    private let onProgress: @Sendable (Int64, Int64) -> Void

    /// Initializes a download progress forwarder.
    ///
    /// - Parameters:
    ///   - onProgress: Closure invoked with `(bytesWritten, expectedTotalBytes)`.
    /// - Returns: Configured `DownloadProgressDelegate`.
    /// - Throws: Never.
    /// - Example: `DownloadProgressDelegate { written, total in ... }`
    init(onProgress: @escaping @Sendable (Int64, Int64) -> Void) {
        self.onProgress = onProgress
    }

    /// Required completion delegate hook (handled via the async `URLSession.download(for:delegate:)` return value).
    ///
    /// - Parameters:
    ///   - session: Active URL session.
    ///   - downloadTask: Completed download task.
    ///   - location: Temporary downloaded file URL.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by Foundation.
    nonisolated func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didFinishDownloadingTo location: URL
    ) {}

    /// Forwards incremental download byte progress to `onProgress`.
    ///
    /// - Parameters:
    ///   - session: Active URL session.
    ///   - downloadTask: Active download task.
    ///   - bytesWritten: Bytes written in this chunk.
    ///   - totalBytesWritten: Cumulative bytes written so far.
    ///   - totalBytesExpectedToWrite: Expected content length (`-1` if unknown).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Invoked automatically by Foundation.
    nonisolated func urlSession(
        _ session: URLSession,
        downloadTask: URLSessionDownloadTask,
        didWriteData bytesWritten: Int64,
        totalBytesWritten: Int64,
        totalBytesExpectedToWrite: Int64
    ) {
        onProgress(totalBytesWritten, totalBytesExpectedToWrite)
    }
}

/// Manual-only macOS software update engine preserving TCC Screen Recording permissions across updates.
///
/// Never runs automatically in the background: checks and downloads execute strictly when triggered
/// by the user. Preserves macOS TCC permissions by:
/// 1. Verifying every downloaded `.tar.gz` archive against `SHA256SUMS.txt` via `riftshot-core`.
/// 2. Clearing `com.apple.quarantine` prior to installation.
/// 3. Preserving official Developer ID / local persistent certificate signatures, or enforcing an
///    identifier-based Designated Requirement (`designated => identifier "dev.csan.riftshot"`)
///    instead of a volatile `cdhash` on ad-hoc builds.
/// 4. Atomically swapping `RiftShot.app` in-place at its exact existing path with automatic rollback.
public enum MacUpdateManager {
    private static let bundleIdentifier = "dev.csan.riftshot"
    private static let stableDesignatedRequirement = "designated => identifier \"dev.csan.riftshot\""

    /// Inspects the currently running `.app` bundle (if packaged) to determine whether it still uses a
    /// legacy `cdhash`-pinned ad-hoc signature from pre-`v0.1.5` builds.
    ///
    /// - Parameters: None.
    /// - Returns: `true` if running from a `.app` bundle whose Designated Requirement pins `cdhash`.
    /// - Throws: Never.
    /// - Example: `if MacUpdateManager.currentInstallHasLegacyCdhashDR() { ... }`
    private static let legacyCdhashLock = NSLock()
    private static var legacyCdhashCache: Bool?

    /// Returns whether the installed app still pins a legacy `cdhash` Designated Requirement.
    ///
    /// The first call runs `codesign` and caches the result. Call it off the main thread.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when the packaged app is ad-hoc signed with a `cdhash` requirement.
    /// - Throws: Never.
    /// - Example: `DispatchQueue.global().async { _ = MacUpdateManager.currentInstallHasLegacyCdhashDR() }`
    public static func currentInstallHasLegacyCdhashDR() -> Bool {
        legacyCdhashLock.lock()
        if let legacyCdhashCache {
            legacyCdhashLock.unlock()
            return legacyCdhashCache
        }
        legacyCdhashLock.unlock()
        let value = computeLegacyCdhashDR()
        legacyCdhashLock.lock()
        legacyCdhashCache = value
        legacyCdhashLock.unlock()
        return value
    }

    /// Runs `codesign` against the current bundle.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when the Designated Requirement still pins `cdhash`.
    /// - Throws: Never.
    /// - Example: `let legacy = computeLegacyCdhashDR()`
    private static func computeLegacyCdhashDR() -> Bool {
        guard let target = currentAppBundleURL() else { return false }
        let sig = inspectSignature(at: target)
        return sig.isAdHoc && sig.hasCdhashDR
    }

    /// Returns whether a download URL is HTTPS without userinfo, or loopback HTTP.
    ///
    /// - Parameters:
    ///   - raw: Candidate download URL.
    /// - Returns: `true` when the URL is allowed for an update download.
    /// - Throws: Never.
    /// - Example: `isSafeDownloadURL("https://github.com/a.zip")`
    private static func isSafeDownloadURL(_ raw: String) -> Bool {
        let trimmed = raw.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let comps = URLComponents(string: trimmed),
              let scheme = comps.scheme?.lowercased(),
              let host = comps.host?.lowercased(),
              !host.isEmpty,
              comps.user == nil,
              comps.password == nil
        else {
            return false
        }
        if scheme == "https" {
            return true
        }
        if scheme == "http" {
            return host == "127.0.0.1" || host == "localhost" || host == "::1"
        }
        return false
    }

    /// Manually queries GitHub Releases for the latest published version and evaluates it via `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: Evaluated `UpdateCheckResultDTO` comparing the current version with the latest release.
    /// - Throws: `MacUpdateError`, `CoreBridgeError`, or `URLError` on network/parse failures.
    /// - Example: `let result = try await MacUpdateManager.checkForUpdates()`
    public static func checkForUpdates() async throws -> UpdateCheckResultDTO {
        let cfg = try CoreBridge.updateConfig()
        guard let url = URL(string: cfg.api_url) else {
            throw MacUpdateError.invalidEndpoint(cfg.api_url)
        }
        var request = URLRequest(url: url, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
        request.setValue("RiftShot/\(cfg.current_version)", forHTTPHeaderField: "User-Agent")
        request.setValue("application/vnd.github+json", forHTTPHeaderField: "Accept")

        let (data, response) = try await URLSession.shared.data(for: request)
        if let http = response as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            throw MacUpdateError.httpStatus(http.statusCode)
        }
        guard let body = String(data: data, encoding: .utf8) else {
            throw CoreBridgeError(code: 2, message: "GitHub Releases response was not valid UTF-8")
        }
        return try CoreBridge.evaluateUpdateRelease(
            currentVersion: cfg.current_version,
            targetTriple: cfg.target_triple,
            releaseJSON: body
        )
    }

    /// Downloads, SHA-256 verifies, prepares a TCC-stable signature for, and atomically installs `update` in-place.
    ///
    /// Upon handing off to the detached swap helper script, terminates the current app cleanly so the
    /// helper swaps the bundle/binary at the exact same path and relaunches the updated version.
    /// Unsaved editor tabs, including unfinished inline text, are confirmed before the helper starts.
    ///
    /// - Parameters:
    ///   - update: Evaluated update result returned by `checkForUpdates()`.
    ///   - onPhase: Progress callback dispatched on the main actor.
    /// - Returns: None (requests clean application termination right after launching the swap helper).
    /// - Throws: `MacUpdateError`, `CoreBridgeError`, or `CancellationError` if aborted or failed.
    /// - Example: `try await MacUpdateManager.downloadAndInstall(update: res) { phase in ... }`
    public static func downloadAndInstall(
        update: UpdateCheckResultDTO,
        onPhase: @escaping @MainActor @Sendable (MacUpdatePhase) -> Void
    ) async throws {
        guard let asset = update.asset, let assetURL = URL(string: asset.download_url) else {
            throw MacUpdateError.missingAsset
        }
        guard let checksumsStr = update.checksums_url, let checksumsURL = URL(string: checksumsStr) else {
            throw MacUpdateError.missingChecksums
        }
        guard isSafeDownloadURL(asset.download_url), isSafeDownloadURL(checksumsStr) else {
            throw MacUpdateError.invalidEndpoint(asset.download_url)
        }
        let safeName = URL(fileURLWithPath: asset.name).lastPathComponent
        guard safeName == asset.name,
              !safeName.isEmpty,
              !safeName.contains(".."),
              safeName.hasSuffix(".zip") || safeName.hasSuffix(".tar.gz")
        else {
            throw MacUpdateError.missingAsset
        }

        let stagingRoot = FileManager.default.temporaryDirectory
            .appendingPathComponent("RiftShot-Update-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: stagingRoot, withIntermediateDirectories: true)

        var keepStagingForHelper = false
        defer {
            if !keepStagingForHelper {
                try? FileManager.default.removeItem(at: stagingRoot)
            }
        }

        await onPhase(.downloading(fileName: asset.name, writtenBytes: 0, totalBytes: Int64(asset.size)))

        let cfg = try CoreBridge.updateConfig()
        let userAgent = "RiftShot/\(cfg.current_version)"

        // 1. Download SHA256SUMS.txt manifest first
        var sumReq = URLRequest(url: checksumsURL, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 20)
        sumReq.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        let (sumData, sumResp) = try await URLSession.shared.data(for: sumReq)
        if let http = sumResp as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            throw MacUpdateError.httpStatus(http.statusCode)
        }
        guard let manifestText = String(data: sumData, encoding: .utf8) else {
            throw MacUpdateError.missingChecksums
        }

        // 2. Stream release archive to staging directory with real-time progress
        var archiveReq = URLRequest(url: assetURL, cachePolicy: .reloadIgnoringLocalCacheData, timeoutInterval: 180)
        archiveReq.setValue(userAgent, forHTTPHeaderField: "User-Agent")
        let assetName = asset.name
        let expectedFallback = Int64(asset.size)
        let progressDelegate = DownloadProgressDelegate { written, total in
            let resolvedTotal = total > 0 ? total : expectedFallback
            Task { @MainActor in
                onPhase(.downloading(fileName: assetName, writtenBytes: written, totalBytes: resolvedTotal))
            }
        }
        let (downloadedTmp, archiveResp) = try await URLSession.shared.download(
            for: archiveReq,
            delegate: progressDelegate
        )
        if let http = archiveResp as? HTTPURLResponse, !(200...299).contains(http.statusCode) {
            throw MacUpdateError.httpStatus(http.statusCode)
        }
        try Task.checkCancellation()

        let archivePath = stagingRoot.appendingPathComponent(safeName)
        if FileManager.default.fileExists(atPath: archivePath.path) {
            try FileManager.default.removeItem(at: archivePath)
        }
        try FileManager.default.moveItem(at: downloadedTmp, to: archivePath)

        // 3. Mandatory pure-Rust SHA-256 verification via riftshot-core
        await onPhase(.verifying)
        let archiveBytes = try Data(contentsOf: archivePath)
        if sumData.count > 2 * 1024 * 1024 || archiveBytes.count > 128 * 1024 * 1024 {
            throw MacUpdateError.installFailed("update download exceeded the size limit")
        }
        _ = try CoreBridge.verifyUpdateSHA256(
            archiveData: archiveBytes,
            manifestText: manifestText,
            assetName: safeName
        )
        try Task.checkCancellation()

        // 4. Extract archive and stabilize code signature off the cooperative thread pool
        await onPhase(.installing)
        let extractDir = stagingRoot.appendingPathComponent("extracted", isDirectory: true)
        try FileManager.default.createDirectory(at: extractDir, withIntermediateDirectories: true)
        let currentApp = currentAppBundleURL()
        let stagedAppURL: URL = try await withCheckedThrowingContinuation { continuation in
            DispatchQueue.global(qos: .userInitiated).async {
                do {
                    let tarResult = runProcess(
                        "/usr/bin/tar",
                        arguments: ["-xzf", archivePath.path, "-C", extractDir.path]
                    )
                    guard tarResult.exitCode == 0 else {
                        throw MacUpdateError.extractionFailed(tarResult.output)
                    }
                    let appURL = extractDir.appendingPathComponent("RiftShot.app", isDirectory: true)
                    guard FileManager.default.fileExists(atPath: appURL.path) else {
                        throw MacUpdateError.missingExtractedBundle
                    }
                    // Remove quarantine flags before installing so Gatekeeper does not re-quarantine the update
                    _ = runProcess("/usr/bin/xattr", arguments: ["-dr", "com.apple.quarantine", appURL.path])
                    try stabilizeSignatureForTCC(stagedAppURL: appURL, currentAppURL: currentApp)
                    continuation.resume(returning: appURL)
                } catch {
                    continuation.resume(throwing: error)
                }
            }
        }

        // 5. Confirm unsaved editor tabs before launching the helper that replaces this process.
        let quitAllowed = await MainActor.run { () -> Bool in
            guard let delegate = NSApp.delegate as? RiftShotAppDelegate else { return true }
            return delegate.prepareForQuitPreservingUnsavedEdits()
        }
        guard quitAllowed else {
            throw CancellationError()
        }

        // 6. Perform atomic in-place replacement at the exact existing install path and relaunch
        do {
            if let targetApp = currentApp {
                try launchInPlaceAppBundleReplacement(
                    stagedAppURL: stagedAppURL,
                    targetAppURL: targetApp,
                    stagingRoot: stagingRoot
                )
            } else if let targetBin = Bundle.main.executableURL?.standardizedFileURL {
                let stagedBin = stagedAppURL.appendingPathComponent("Contents/MacOS/RiftShot")
                guard FileManager.default.fileExists(atPath: stagedBin.path) else {
                    throw MacUpdateError.missingExtractedBundle
                }
                try launchInPlaceBinaryReplacement(
                    stagedBinURL: stagedBin,
                    targetBinURL: targetBin,
                    stagingRoot: stagingRoot
                )
            } else {
                throw MacUpdateError.installFailed("Unable to determine current executable path.")
            }
        } catch {
            await MainActor.run {
                (NSApp.delegate as? RiftShotAppDelegate)?.clearUnsavedQuitApproval()
            }
            throw error
        }

        keepStagingForHelper = true
        await MainActor.run {
            NSApp.terminate(nil)
        }
    }

    /// Returns the currently running `.app` bundle URL if RiftShot is packaged inside an application bundle.
    ///
    /// - Parameters: None.
    /// - Returns: Standardized `.app` bundle URL, or `nil` when running as a bare CLI binary.
    /// - Throws: Never.
    /// - Example: `if let appURL = currentAppBundleURL() { ... }`
    private static func currentAppBundleURL() -> URL? {
        let url = Bundle.main.bundleURL.standardizedFileURL
        guard url.pathExtension.lowercased() == "app" else { return nil }
        return url
    }

    /// Ensures `stagedAppURL` carries a TCC-stable code signature (Developer ID, existing local certificate,
    /// or stable identifier-based Designated Requirement) and passes strict `codesign --verify`.
    ///
    /// - Parameters:
    ///   - stagedAppURL: Extracted `RiftShot.app` in staging directory.
    ///   - currentAppURL: Currently installed `RiftShot.app`, if running from a bundle.
    /// - Returns: None.
    /// - Throws: `MacUpdateError.signingFailed` if signing or verification fails.
    /// - Example: `try stabilizeSignatureForTCC(stagedAppURL: staged, currentAppURL: current)`
    private static func stabilizeSignatureForTCC(stagedAppURL: URL, currentAppURL: URL?) throws {
        let stagedSig = inspectSignature(at: stagedAppURL)
        // Official Apple Developer ID / certificate-backed signature: preserve untouched
        if !stagedSig.isAdHoc && stagedSig.teamID != nil {
            guard Bundle(url: stagedAppURL)?.bundleIdentifier == Bundle.main.bundleIdentifier else {
                throw MacUpdateError.signingFailed("staged bundle identifier does not match the installed app")
            }
            if let currentAppURL {
                let currentSig = inspectSignature(at: currentAppURL)
                if let currentTeam = currentSig.teamID, stagedSig.teamID != currentTeam {
                    throw MacUpdateError.signingFailed("staged team identifier does not match the installed app")
                }
            }
            let verify = runProcess("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", stagedAppURL.path])
            guard verify.exitCode == 0 else {
                throw MacUpdateError.signingFailed(verify.output)
            }
            return
        }

        // If user's installed app was signed with a persistent local Keychain certificate, reuse it
        if let currentAppURL {
            let currentSig = inspectSignature(at: currentAppURL)
            if !currentSig.isAdHoc, let localAuthority = currentSig.authority, !localAuthority.isEmpty {
                let reSign = runProcess(
                    "/usr/bin/codesign",
                    arguments: [
                        "--force", "--deep", "--options", "runtime",
                        "--sign", localAuthority,
                        "--identifier", bundleIdentifier,
                        stagedAppURL.path,
                    ]
                )
                if reSign.exitCode == 0 {
                    let verify = runProcess("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", stagedAppURL.path])
                    if verify.exitCode == 0 {
                        return
                    }
                }
            }
        }

        // Default ad-hoc path: enforce stable identifier-based Designated Requirement (never volatile cdhash)
        if stagedSig.hasCdhashDR || !stagedSig.isAdHoc {
            let sign = runProcess(
                "/usr/bin/codesign",
                arguments: [
                    "--force", "--deep", "--sign", "-",
                    "--identifier", bundleIdentifier,
                    "-r=\(stableDesignatedRequirement)",
                    stagedAppURL.path,
                ]
            )
            guard sign.exitCode == 0 else {
                throw MacUpdateError.signingFailed(sign.output)
            }
        }

        let verify = runProcess("/usr/bin/codesign", arguments: ["--verify", "--deep", "--strict", stagedAppURL.path])
        guard verify.exitCode == 0 else {
            throw MacUpdateError.signingFailed(verify.output)
        }
    }

    /// Inspects `codesign -dv -r -` output for `targetURL` to identify ad-hoc vs certificate signing and DR stability.
    ///
    /// - Parameters:
    ///   - targetURL: `.app` bundle or Mach-O binary URL.
    /// - Returns: Parsed `CodeSignatureInfo`.
    /// - Throws: Never.
    /// - Example: `let info = inspectSignature(at: appURL)`
    private static func inspectSignature(at targetURL: URL) -> CodeSignatureInfo {
        let res = runProcess("/usr/bin/codesign", arguments: ["-dv", "-r", "-", targetURL.path])
        let lines = res.output.split(whereSeparator: \.isNewline).map(String.init)
        var isAdHoc = false
        var hasCdhashDR = false
        var authority: String?
        var teamID: String?

        for line in lines {
            let trimmed = line.trimmingCharacters(in: .whitespaces)
            if trimmed == "Signature=adhoc" {
                isAdHoc = true
            } else if trimmed.hasPrefix("Authority=") && authority == nil {
                authority = String(trimmed.dropFirst("Authority=".count))
            } else if trimmed.hasPrefix("TeamIdentifier=") {
                let val = String(trimmed.dropFirst("TeamIdentifier=".count))
                if val != "not set" && !val.isEmpty {
                    teamID = val
                }
            } else if trimmed.contains("designated =>") && trimmed.contains("cdhash") {
                hasCdhashDR = true
            }
        }
        return CodeSignatureInfo(
            isAdHoc: isAdHoc,
            hasCdhashDR: hasCdhashDR,
            authority: authority,
            teamID: teamID
        )
    }

    /// Launches a detached helper script that waits for the current process to exit, atomically replaces
    /// `targetAppURL` in-place with `stagedAppURL` (rolling back on error), and relaunches the updated app.
    ///
    /// - Parameters:
    ///   - stagedAppURL: Verified and TCC-signed staged `RiftShot.app`.
    ///   - targetAppURL: Existing `RiftShot.app` install path (e.g. `/Applications/RiftShot.app`).
    ///   - stagingRoot: Temporary staging directory to clean up after swap.
    /// - Returns: None.
    /// - Throws: `MacUpdateError.installFailed` if launching the helper fails or admin elevation is cancelled.
    /// - Example: `try launchInPlaceAppBundleReplacement(stagedAppURL: s, targetAppURL: t, stagingRoot: root)`
    private static func launchInPlaceAppBundleReplacement(
        stagedAppURL: URL,
        targetAppURL: URL,
        stagingRoot: URL
    ) throws {
        let pid = ProcessInfo.processInfo.processIdentifier
        let parentDir = targetAppURL.deletingLastPathComponent()
        let backupURL = parentDir.appendingPathComponent(".\(targetAppURL.lastPathComponent).update-backup.\(pid)")

        let qStaged = shellQuote(stagedAppURL.path)
        let qTarget = shellQuote(targetAppURL.path)
        let qBackup = shellQuote(backupURL.path)
        let qRoot = shellQuote(stagingRoot.path)

        let swapBody = """
        set -eu
        i=0
        while kill -0 \(pid) 2>/dev/null && [ "$i" -lt 150 ]; do
          sleep 0.1
          i=$((i + 1))
        done
        rm -rf \(qBackup)
        mv \(qTarget) \(qBackup)
        if mv \(qStaged) \(qTarget); then
          rm -rf \(qBackup) \(qRoot)
          /usr/bin/open -n \(qTarget)
        else
          mv \(qBackup) \(qTarget) || true
          rm -rf \(qRoot)
          /usr/bin/open -n \(qTarget)
          exit 1
        fi
        """

        if FileManager.default.isWritableFile(atPath: parentDir.path)
            && FileManager.default.isWritableFile(atPath: targetAppURL.path)
        {
            try spawnDetachedShellScript(swapBody)
        } else {
            let swapOnly = """
            rm -rf \(qBackup) && mv \(qTarget) \(qBackup) && if mv \(qStaged) \(qTarget); then rm -rf \(qBackup) \(qRoot); else mv \(qBackup) \(qTarget); rm -rf \(qRoot); exit 1; fi
            """
            let escapedAppleScript = swapOnly
                .replacingOccurrences(of: "\\", with: "\\\\")
                .replacingOccurrences(of: "\"", with: "\\\"")
            let auth = runProcess(
                "/usr/bin/osascript",
                arguments: ["-e", "do shell script \"\(escapedAppleScript)\" with administrator privileges"]
            )
            guard auth.exitCode == 0 else {
                throw MacUpdateError.installFailed(auth.output.isEmpty ? "Administrator authorization was cancelled." : auth.output)
            }
            let relaunch = """
            i=0
            while kill -0 \(pid) 2>/dev/null && [ "$i" -lt 100 ]; do
              sleep 0.1
              i=$((i + 1))
            done
            /usr/bin/open -n \(qTarget)
            """
            try spawnDetachedShellScript(relaunch)
        }
    }

    /// Launches a detached helper script that atomically replaces a standalone `RiftShot` Mach-O binary in-place.
    ///
    /// If the replacement `mv` fails, the script restores the previous binary and launches it again.
    ///
    /// - Parameters:
    ///   - stagedBinURL: Extracted `RiftShot` executable inside staged `.app`.
    ///   - targetBinURL: Currently running standalone `RiftShot` binary path.
    ///   - stagingRoot: Temporary staging directory to clean up after swap.
    /// - Returns: None.
    /// - Throws: `MacUpdateError.installFailed` if the target directory is not writable or spawning fails.
    /// - Example: `try launchInPlaceBinaryReplacement(stagedBinURL: s, targetBinURL: t, stagingRoot: root)`
    private static func launchInPlaceBinaryReplacement(
        stagedBinURL: URL,
        targetBinURL: URL,
        stagingRoot: URL
    ) throws {
        let parentDir = targetBinURL.deletingLastPathComponent()
        guard FileManager.default.isWritableFile(atPath: parentDir.path) else {
            throw MacUpdateError.installFailed("No write permission for \(parentDir.path).")
        }
        let pid = ProcessInfo.processInfo.processIdentifier
        let backupURL = parentDir.appendingPathComponent(".\(targetBinURL.lastPathComponent).update-backup.\(pid)")
        let qStaged = shellQuote(stagedBinURL.path)
        let qTarget = shellQuote(targetBinURL.path)
        let qBackup = shellQuote(backupURL.path)
        let qRoot = shellQuote(stagingRoot.path)

        let script = """
        set -eu
        i=0
        while kill -0 \(pid) 2>/dev/null && [ "$i" -lt 150 ]; do
          sleep 0.1
          i=$((i + 1))
        done
        chmod 755 \(qStaged)
        rm -f \(qBackup)
        mv \(qTarget) \(qBackup)
        if mv \(qStaged) \(qTarget); then
          rm -f \(qBackup)
          rm -rf \(qRoot)
          \(qTarget) >/dev/null 2>&1 &
        else
          if mv \(qBackup) \(qTarget); then
            \(qTarget) >/dev/null 2>&1 &
          fi
          rm -rf \(qRoot)
          exit 1
        fi
        """
        try spawnDetachedShellScript(script)
    }

    /// Spawns a detached `/bin/sh -c` process with standard I/O redirected to `/dev/null`.
    ///
    /// - Parameters:
    ///   - script: POSIX shell script content.
    /// - Returns: None.
    /// - Throws: `MacUpdateError.installFailed` if process launch fails.
    /// - Example: `try spawnDetachedShellScript("sleep 1 && open -n /Applications/RiftShot.app")`
    private static func spawnDetachedShellScript(_ script: String) throws {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: "/bin/sh")
        proc.arguments = ["-c", script]
        proc.standardInput = FileHandle.nullDevice
        proc.standardOutput = FileHandle.nullDevice
        proc.standardError = FileHandle.nullDevice
        do {
            try proc.run()
        } catch {
            throw MacUpdateError.installFailed(error.localizedDescription)
        }
    }

    /// Runs a short synchronous system utility and returns its exit code and combined stdout/stderr output.
    ///
    /// - Parameters:
    ///   - executablePath: Full path to executable (e.g. `/usr/bin/codesign`).
    ///   - arguments: Command-line arguments.
    /// - Returns: Tuple `(exitCode, output)`.
    /// - Throws: Never.
    /// - Example: `let res = runProcess("/usr/bin/tar", arguments: ["-xzf", src, "-C", dst])`
    private static func runProcess(_ executablePath: String, arguments: [String]) -> (exitCode: Int32, output: String) {
        let proc = Process()
        proc.executableURL = URL(fileURLWithPath: executablePath)
        proc.arguments = arguments
        let pipe = Pipe()
        proc.standardOutput = pipe
        proc.standardError = pipe
        do {
            try proc.run()
            let data = pipe.fileHandleForReading.readDataToEndOfFile()
            proc.waitUntilExit()
            let text = String(data: data, encoding: .utf8) ?? ""
            return (proc.terminationStatus, text.trimmingCharacters(in: .whitespacesAndNewlines))
        } catch {
            return (-1, error.localizedDescription)
        }
    }

    /// Safely single-quotes a path or string for POSIX `/bin/sh`.
    ///
    /// - Parameters:
    ///   - value: Raw path string.
    /// - Returns: Single-quoted shell-safe string.
    /// - Throws: Never.
    /// - Example: `shellQuote("/Applications/RiftShot.app")` -> `"'/Applications/RiftShot.app'"`
    private static func shellQuote(_ value: String) -> String {
        "'" + value.replacingOccurrences(of: "'", with: "'\\''") + "'"
    }
}
