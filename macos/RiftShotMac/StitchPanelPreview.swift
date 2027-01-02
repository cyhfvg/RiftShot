import Foundation

/// Cache bookkeeping for live stitch preview refreshes.
extension StitchWindowController {
    /// Writes a stitch-preview cache event for live diagnostics.
    ///
    /// - Parameters:
    ///   - event: Short event name such as `"reused last rendered"`.
    /// - Returns: None.
    /// - Throws: Never. File write failures are ignored so preview refresh still completes.
    /// - Example: `logStitchPreview("restitched from cached overlap-trimmed pixels")`
    func logStitchPreview(_ event: String) {
        let line = "riftshot stitch preview: \(event)"
        NSLog("%@", line)
        if let path = ProcessInfo.processInfo.environment["RIFTSHOT_STITCH_PREVIEW_LOG"] {
            let url = URL(fileURLWithPath: path)
            if let data = (line + "\n").data(using: .utf8) {
                if FileManager.default.fileExists(atPath: path) {
                    if let handle = try? FileHandle(forWritingTo: url) {
                        defer { try? handle.close() }
                        _ = try? handle.seekToEnd()
                        try? handle.write(contentsOf: data)
                    }
                } else {
                    try? data.write(to: url)
                }
            }
        }
    }

    /// Returns the live preview cache handle, creating one if the stitcher was closed and reused.
    ///
    /// - Parameters: None.
    /// - Returns: Opaque preview cache handle.
    /// - Throws: Never.
    /// - Example: `let handle = ensurePreviewHandle()`
    func ensurePreviewHandle() -> OpaquePointer {
        if let previewHandle {
            return previewHandle
        }
        let handle = CoreBridge.stitchPreviewCreate()
        previewHandle = handle
        previewCacheKey = nil
        return handle
    }

    /// Bumps the queue generation so the next preview refresh rebuilds overlap-trimmed pixels.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called after append, remove, reorder, replace, or clear.
    func invalidateStitchPreviewCache() {
        queueGeneration &+= 1
        previewCacheKey = nil
        lastRenderedConfig = nil
    }

    /// Returns whether the overlap-trimmed cache already matches the current queue, axis, and overlap policy.
    ///
    /// - Parameters:
    ///   - config: Current stitch configuration.
    /// - Returns: `true` when prepare can be skipped.
    /// - Throws: Never.
    /// - Example: `if previewCacheMatches(cfg) { ... }`
    func previewCacheMatches(_ config: StitchConfigDTO) -> Bool {
        previewCacheKey == StitchPreviewCacheKey(
            queueGeneration: queueGeneration,
            direction: config.direction,
            overlapMode: config.overlap_mode
        )
    }
}

/// Identity of a prepared overlap-trimmed pixel cache.
struct StitchPreviewCacheKey: Equatable {
    let queueGeneration: UInt64
    let direction: String
    let overlapMode: String
}
