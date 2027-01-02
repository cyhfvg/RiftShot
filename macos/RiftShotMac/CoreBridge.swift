import AppKit
import CoreGraphics
import Foundation

/// Memory-safe namespace bridging Swift calls to the `riftshot-core` C ABI.
public enum CoreBridge {
    /// Returns the semantic version string of the linked `riftshot-core` static library.
    ///
    /// - Parameters: None.
    /// - Returns: Version string such as `"0.1.0"`.
    /// - Throws: Never.
    /// - Example: `let ver = CoreBridge.version()`
    public static func version() -> String {
        guard let ptr = riftshot_core_version() else { return "unknown" }
        return String(cString: ptr)
    }

    /// Converts a logical selection rectangle to physical pixels via `riftshot-core`.
    ///
    /// - Parameters:
    ///   - display: Monitor logical origin, logical size, and backing scale factor.
    ///   - selection: Selection rectangle in virtual desktop logical points.
    /// - Returns: Clamped physical pixel rectangle.
    /// - Throws: `CoreBridgeError` if inputs are invalid or selection is empty/out-of-bounds.
    /// - Example: `let px = try CoreBridge.logicalToPhysical(display: d, selection: s)`
    public static func logicalToPhysical(
        display: DisplayGeometryDTO,
        selection: LogicalRectDTO
    ) throws -> PhysicalRectDTO {
        let dispJson = try encodeJSON(display)
        let selJson = try encodeJSON(selection)
        let data = try dispJson.withCString { dPtr in
            try selJson.withCString { sPtr in
                let raw = riftshot_logical_to_physical_json(dPtr, sPtr)
                return try consumeResult(raw)
            }
        }
        return try decodeJSON(PhysicalRectDTO.self, from: data)
    }

    /// Crops a full-display RGBA8 capture using display DPI metadata and a logical selection rectangle.
    ///
    /// - Parameters:
    ///   - image: Full-display captured RGBA8 framebuffer.
    ///   - display: Monitor DPI geometry.
    ///   - selection: Selection rectangle in virtual desktop logical points.
    /// - Returns: Pixel-accurate cropped `CoreImageData`.
    /// - Throws: `CoreBridgeError` if cropping fails.
    /// - Example: `let cropped = try CoreBridge.cropRGBA(image: fb, display: d, selection: s)`
    public static func cropRGBA(
        image: CoreImageData,
        display: DisplayGeometryDTO,
        selection: LogicalRectDTO
    ) throws -> CoreImageData {
        let dispJson = try encodeJSON(display)
        let selJson = try encodeJSON(selection)
        return try image.rgba.withUnsafeBytes { raw in
            let buf = raw.bindMemory(to: UInt8.self)
            return try dispJson.withCString { dPtr in
                try selJson.withCString { sPtr in
                    let raw = riftshot_crop_rgba(
                        buf.baseAddress,
                        buf.count,
                        image.width,
                        image.height,
                        dPtr,
                        sPtr
                    )
                    return try consumeImageResult(raw)
                }
            }
        }
    }

    /// Encodes a `CoreImageData` into PNG, JPEG, or WebP bytes using `riftshot-core`.
    ///
    /// - Parameters:
    ///   - image: Source RGBA8 image.
    ///   - format: `"png"`, `"jpeg"`, or `"webp"`.
    ///   - quality: Quality (`1...100`, used for JPEG).
    ///   - outputQuality: Fidelity preference (`.original` lossless or `.compressed` 256-color PNG8 / compact JPEG).
    /// - Returns: Encoded binary file `Data`.
    /// - Throws: `CoreBridgeError` if encoding fails.
    /// - Example: `let png = try CoreBridge.encode(image: img, format: "png", outputQuality: .compressed)`
    public static func encode(
        image: CoreImageData,
        format: String,
        quality: UInt8 = 90,
        outputQuality: OutputQualityMode = .original
    ) throws -> Data {
        let optsJson = try encodeJSON(
            EncodeOptionsDTO(format: format, quality: quality, outputQuality: outputQuality)
        )
        return try image.rgba.withUnsafeBytes { raw in
            let buf = raw.bindMemory(to: UInt8.self)
            return try optsJson.withCString { oPtr in
                let raw = riftshot_encode_rgba(buf.baseAddress, buf.count, image.width, image.height, oPtr)
                return try consumeResult(raw)
            }
        }
    }

    /// Returns the circular eraser nib diameter in image pixels matching `riftshot-core::annotate::eraser_nib_diameter`.
    ///
    /// - Parameters:
    ///   - strokeSize: Selected toolbar stroke width in pixels.
    /// - Returns: Effective eraser nib diameter (`>= 4.0`).
    /// - Throws: Never.
    /// - Example: `let d = CoreBridge.eraserNibDiameter(for: 5.0)`
    public static func eraserNibDiameter(for strokeSize: Float) -> CGFloat {
        guard strokeSize.isFinite else { return 8.0 }
        return CGFloat(max(4.0, strokeSize * 1.8))
    }

    /// Formats an encoded byte count as a concise human-readable string (`B`, `KB`, or `MB`).
    ///
    /// - Parameters:
    ///   - bytes: Encoded payload length in bytes.
    /// - Returns: Formatted string such as `"148 KB"` or `"1.24 MB"`.
    /// - Throws: Never.
    /// - Example: `CoreBridge.formatByteSize(151_552)` -> `"148 KB"`
    public static func formatByteSize(_ bytes: Int) -> String {
        let b = max(0, bytes)
        let kb = 1024.0
        let mb = 1024.0 * 1024.0
        if b < 1024 {
            return "\(b) B"
        } else if Double(b) < mb {
            let val = Double(b) / kb
            return val >= 100.0 ? String(format: "%.0f KB", val) : String(format: "%.1f KB", val)
        } else {
            return String(format: "%.2f MB", Double(b) / mb)
        }
    }

    /// Decodes PNG, JPEG, or lossless WebP bytes via `riftshot-core`.
    ///
    /// - Parameters:
    ///   - data: Encoded file bytes.
    /// - Returns: Decoded RGBA8 `CoreImageData`.
    /// - Throws: `CoreBridgeError` if the format is unsupported or corrupted.
    /// - Example: `let img = try CoreBridge.decode(data: fileData)`
    public static func decode(data: Data) throws -> CoreImageData {
        try data.withUnsafeBytes { rawBuf in
            let ptr = rawBuf.bindMemory(to: UInt8.self).baseAddress
            let raw = riftshot_decode_image(ptr, rawBuf.count)
            return try consumeImageResult(raw)
        }
    }

    /// Estimates output dimensions and raw memory footprint for stitching without allocating pixels.
    ///
    /// - Parameters:
    ///   - dimensions: List of `(width, height)` tuples for queued images.
    ///   - config: Stitch configuration and safety limits.
    /// - Returns: Validated `StitchPlanDTO`.
    /// - Throws: `CoreBridgeError` (including code `12` when memory/dimension limits are exceeded).
    /// - Example: `let plan = try CoreBridge.stitchEstimate(dimensions: [(800, 600)], config: cfg)`
    public static func stitchEstimate(
        dimensions: [(UInt32, UInt32)],
        config: StitchConfigDTO
    ) throws -> StitchPlanDTO {
        struct DimEntry: Encodable {
            let width: UInt32
            let height: UInt32
        }
        let dimsJson = try encodeJSON(dimensions.map { DimEntry(width: $0.0, height: $0.1) })
        let cfgJson = try encodeJSON(config)
        let data = try dimsJson.withCString { dPtr in
            try cfgJson.withCString { cPtr in
                let raw = riftshot_stitch_estimate_json(dPtr, cPtr)
                return try consumeResult(raw)
            }
        }
        return try decodeJSON(StitchPlanDTO.self, from: data)
    }

    /// Estimates a stitch plan from image pixels, applying Auto overlap trim when requested.
    ///
    /// - Parameters:
    ///   - images: Ordered array of source RGBA8 images.
    ///   - config: Stitch configuration and safety limits.
    /// - Returns: Validated `StitchPlanDTO` after any Auto overlap trim.
    /// - Throws: `CoreBridgeError` (including code `12` when memory/dimension limits are exceeded).
    /// - Example: `let plan = try CoreBridge.stitchEstimate(images: queue, config: cfg)`
    public static func stitchEstimate(
        images: [CoreImageData],
        config: StitchConfigDTO
    ) throws -> StitchPlanDTO {
        let cfgJson = try encodeJSON(config)
        let pinnedData: [Data] = images.map(\.rgba)
        var slices: [RiftShotRgbaSlice] = []
        slices.reserveCapacity(images.count)

        let buffers: [UnsafeMutableBufferPointer<UInt8>] = pinnedData.indices.map { i in
            let count = pinnedData[i].count
            let ptr = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: count)
            _ = pinnedData[i].copyBytes(to: ptr)
            return ptr
        }
        defer {
            for b in buffers {
                b.deallocate()
            }
        }

        for i in images.indices {
            slices.append(
                RiftShotRgbaSlice(
                    data: UnsafePointer(buffers[i].baseAddress),
                    len: buffers[i].count,
                    width: images[i].width,
                    height: images[i].height
                )
            )
        }

        let data = try slices.withUnsafeBufferPointer { sliceBuf in
            try cfgJson.withCString { cPtr in
                let raw = riftshot_stitch_estimate_rgba(sliceBuf.baseAddress, sliceBuf.count, cPtr)
                return try consumeResult(raw)
            }
        }
        return try decodeJSON(StitchPlanDTO.self, from: data)
    }

    /// Stitches multiple `CoreImageData` buffers into one image via `riftshot-core`.
    ///
    /// - Parameters:
    ///   - images: Ordered array of source RGBA8 images.
    ///   - config: Stitch layout, alignment, spacing, background, scaling, and memory limits.
    /// - Returns: Stitched `CoreImageData`.
    /// - Throws: `CoreBridgeError` if the queue is empty or safety limits are exceeded.
    /// - Example: `let combined = try CoreBridge.stitch(images: queue, config: cfg)`
    public static func stitch(images: [CoreImageData], config: StitchConfigDTO) throws -> CoreImageData {
        let cfgJson = try encodeJSON(config)
        let pinnedData: [Data] = images.map(\.rgba)
        var slices: [RiftShotRgbaSlice] = []
        slices.reserveCapacity(images.count)

        // Pin all buffers for the duration of the FFI call using temporary contiguous allocation
        let buffers: [UnsafeMutableBufferPointer<UInt8>] = pinnedData.indices.map { i in
            let count = pinnedData[i].count
            let ptr = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: count)
            _ = pinnedData[i].copyBytes(to: ptr)
            return ptr
        }
        defer {
            for b in buffers {
                b.deallocate()
            }
        }

        for i in images.indices {
            slices.append(
                RiftShotRgbaSlice(
                    data: UnsafePointer(buffers[i].baseAddress),
                    len: buffers[i].count,
                    width: images[i].width,
                    height: images[i].height
                )
            )
        }

        return try slices.withUnsafeBufferPointer { sliceBuf in
            try cfgJson.withCString { cPtr in
                let raw = riftshot_stitch_rgba(sliceBuf.baseAddress, sliceBuf.count, cPtr)
                return try consumeImageResult(raw)
            }
        }
    }

    /// Pins `images` into temporary RGBA slices for one FFI call.
    ///
    /// - Parameters:
    ///   - images: Ordered source images.
    ///   - body: Closure that receives the pinned slice buffer.
    /// - Returns: The closure result.
    /// - Throws: Any error thrown by `body`.
    /// - Example: `try CoreBridge.withPinnedSlices(images) { buf in ... }`
    private static func withPinnedSlices<T>(
        _ images: [CoreImageData],
        _ body: (UnsafeBufferPointer<RiftShotRgbaSlice>) throws -> T
    ) throws -> T {
        let pinnedData: [Data] = images.map(\.rgba)
        var slices: [RiftShotRgbaSlice] = []
        slices.reserveCapacity(images.count)
        let buffers: [UnsafeMutableBufferPointer<UInt8>] = pinnedData.indices.map { i in
            let count = pinnedData[i].count
            let ptr = UnsafeMutableBufferPointer<UInt8>.allocate(capacity: count)
            _ = pinnedData[i].copyBytes(to: ptr)
            return ptr
        }
        defer {
            for buffer in buffers {
                buffer.deallocate()
            }
        }
        for i in images.indices {
            slices.append(
                RiftShotRgbaSlice(
                    data: UnsafePointer(buffers[i].baseAddress),
                    len: buffers[i].count,
                    width: images[i].width,
                    height: images[i].height
                )
            )
        }
        return try slices.withUnsafeBufferPointer(body)
    }

    /// Creates an empty stitch preview cache that can keep overlap-trimmed pixels across layout edits.
    ///
    /// - Parameters: None.
    /// - Returns: Opaque preview cache handle.
    /// - Throws: Never.
    /// - Example: `let handle = CoreBridge.stitchPreviewCreate()`
    public static func stitchPreviewCreate() -> OpaquePointer {
        riftshot_stitch_preview_create()
    }

    /// Destroys a stitch preview cache created by ``stitchPreviewCreate()``.
    ///
    /// - Parameters:
    ///   - handle: Live preview cache handle, or `nil`.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `CoreBridge.stitchPreviewDestroy(handle)`
    public static func stitchPreviewDestroy(_ handle: OpaquePointer?) {
        riftshot_stitch_preview_destroy(handle)
    }

    /// Rebuilds overlap-trimmed source pixels for the current queue, axis, and overlap policy.
    ///
    /// - Parameters:
    ///   - handle: Live preview cache handle.
    ///   - images: Ordered source images.
    ///   - direction: `vertical` or `horizontal`.
    ///   - overlapMode: `off` or `auto`.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` when the queue is empty or pixels are invalid.
    /// - Example: `try CoreBridge.stitchPreviewPrepare(handle: handle, images: queue, direction: "vertical", overlapMode: "auto")`
    public static func stitchPreviewPrepare(
        handle: OpaquePointer,
        images: [CoreImageData],
        direction: String,
        overlapMode: String
    ) throws {
        try withPinnedSlices(images) { sliceBuf in
            try direction.withCString { dirPtr in
                try overlapMode.withCString { overlapPtr in
                    let raw = riftshot_stitch_preview_prepare(
                        handle,
                        sliceBuf.baseAddress,
                        sliceBuf.count,
                        dirPtr,
                        overlapPtr
                    )
                    _ = try consumeResult(raw)
                }
            }
        }
    }

    /// Estimates a stitch plan from cached overlap-trimmed pixels.
    ///
    /// - Parameters:
    ///   - handle: Live preview cache handle with a prepared queue.
    ///   - config: Current layout, spacing, background, and limits.
    /// - Returns: Validated `StitchPlanDTO`.
    /// - Throws: `CoreBridgeError` when the cache is empty or limits are exceeded.
    /// - Example: `let plan = try CoreBridge.stitchPreviewEstimate(handle: handle, config: cfg)`
    public static func stitchPreviewEstimate(
        handle: OpaquePointer,
        config: StitchConfigDTO
    ) throws -> StitchPlanDTO {
        let cfgJson = try encodeJSON(config)
        let data = try cfgJson.withCString { cPtr in
            let raw = riftshot_stitch_preview_estimate(handle, cPtr)
            return try consumeResult(raw)
        }
        return try decodeJSON(StitchPlanDTO.self, from: data)
    }

    /// Stitches cached overlap-trimmed pixels with the current layout config.
    ///
    /// - Parameters:
    ///   - handle: Live preview cache handle with a prepared queue.
    ///   - config: Current layout, spacing, background, and limits.
    /// - Returns: Stitched `CoreImageData`.
    /// - Throws: `CoreBridgeError` when the cache is empty or limits are exceeded.
    /// - Example: `let img = try CoreBridge.stitchPreviewRender(handle: handle, config: cfg)`
    public static func stitchPreviewRender(
        handle: OpaquePointer,
        config: StitchConfigDTO
    ) throws -> CoreImageData {
        let cfgJson = try encodeJSON(config)
        return try cfgJson.withCString { cPtr in
            let raw = riftshot_stitch_preview_render(handle, cPtr)
            return try consumeImageResult(raw)
        }
    }

    /// Applies padding, rounded corners, a drop shadow, and a backdrop fill to an RGBA8 screenshot.
    ///
    /// - Parameters:
    ///   - image: Source RGBA8 screenshot at its original resolution.
    ///   - config: Beautify frame configuration (`padding`, `corner_radius`, `shadow`, `backdrop`, `aspect`).
    /// - Returns: Framed `CoreImageData` with fresh RGBA8 pixels.
    /// - Throws: `CoreBridgeError` if rendering fails (null pointers, size mismatch, or invalid config JSON).
    /// - Example: `let framed = try CoreBridge.renderBeautified(image: shot, config: cfg)`
    public static func renderBeautified(
        image: CoreImageData,
        config: BeautifyConfigDTO
    ) throws -> CoreImageData {
        let configJson = try encodeJSON(config)
        return try image.rgba.withUnsafeBytes { raw in
            let buf = raw.bindMemory(to: UInt8.self)
            return try configJson.withCString { cfgPtr in
                let result = riftshot_beautify_rgba(buf.baseAddress, buf.count, image.width, image.height, cfgPtr)
                return try consumeImageResult(result)
            }
        }
    }

    /// Returns the default beautify configuration for shell UIs.
    ///
    /// - Parameters: None.
    /// - Returns: `BeautifyConfigDTO` matching `BeautifyConfig::default` in `riftshot-core`.
    /// - Throws: `CoreBridgeError` if decoding the core default JSON fails.
    /// - Example: `let cfg = try CoreBridge.beautifyDefaults()`
    public static func beautifyDefaults() throws -> BeautifyConfigDTO {
        let data = try consumeResult(riftshot_beautify_defaults_json())
        return try decodeJSON(BeautifyConfigDTO.self, from: data)
    }

    /// Returns manual update configuration (`current_version`, `api_url`, `releases_url`, `target_triple`).
    ///
    /// - Parameters: None.
    /// - Returns: Decoded `UpdateConfigDTO`.
    /// - Throws: `CoreBridgeError` if decoding fails.
    /// - Example: `let cfg = try CoreBridge.updateConfig()`
    public static func updateConfig() throws -> UpdateConfigDTO {
        let data = try consumeResult(riftshot_update_config_json())
        return try decodeJSON(UpdateConfigDTO.self, from: data)
    }

    /// Evaluates a GitHub Releases API JSON response against `currentVersion` and `targetTriple`.
    ///
    /// - Parameters:
    ///   - currentVersion: Running version string (e.g. `"0.1.5"`).
    ///   - targetTriple: Target platform identifier (e.g. `"aarch64-apple-darwin"`).
    ///   - releaseJSON: Raw UTF-8 JSON body from GitHub's `/releases/latest` endpoint.
    /// - Returns: Evaluated `UpdateCheckResultDTO`.
    /// - Throws: `CoreBridgeError` if parsing or SemVer evaluation fails.
    /// - Example: `let check = try CoreBridge.evaluateUpdateRelease(currentVersion: "0.1.5", targetTriple: "aarch64-apple-darwin", releaseJSON: body)`
    public static func evaluateUpdateRelease(
        currentVersion: String,
        targetTriple: String,
        releaseJSON: String
    ) throws -> UpdateCheckResultDTO {
        let data = try currentVersion.withCString { vPtr in
            try targetTriple.withCString { tPtr in
                try releaseJSON.withCString { jPtr in
                    try consumeResult(riftshot_update_evaluate_release_json(vPtr, tPtr, jPtr))
                }
            }
        }
        return try decodeJSON(UpdateCheckResultDTO.self, from: data)
    }

    /// Verifies downloaded release archive bytes against `SHA256SUMS.txt` using pure-Rust SHA-256 in `riftshot-core`.
    ///
    /// - Parameters:
    ///   - archiveData: Downloaded `.tar.gz` bytes.
    ///   - manifestText: UTF-8 contents of `SHA256SUMS.txt`.
    ///   - assetName: Expected filename inside `SHA256SUMS.txt`.
    /// - Returns: Verified `Sha256VerifiedDTO`.
    /// - Throws: `CoreBridgeError` if the asset is missing from `manifestText` or the SHA-256 digest mismatches.
    /// - Example: `let ok = try CoreBridge.verifyUpdateSHA256(archiveData: data, manifestText: sums, assetName: name)`
    public static func verifyUpdateSHA256(
        archiveData: Data,
        manifestText: String,
        assetName: String
    ) throws -> Sha256VerifiedDTO {
        let data: Data = try archiveData.withUnsafeBytes { rawBuf in
            let bytePtr = rawBuf.bindMemory(to: UInt8.self).baseAddress
            return try manifestText.withCString { mPtr in
                try assetName.withCString { aPtr in
                    try consumeResult(riftshot_update_verify_sha256(bytePtr, archiveData.count, mPtr, aPtr))
                }
            }
        }
        return try decodeJSON(Sha256VerifiedDTO.self, from: data)
    }

    /// Consumes a `RiftShotResult`, freeing Rust-owned heap memory unconditionally before returning or throwing.
    ///
    /// - Parameters:
    ///   - result: Raw C ABI `RiftShotResult` returned by Rust.
    /// - Returns: Copied Swift `Data` payload.
    /// - Throws: `CoreBridgeError` if `result.code != 0`.
    /// - Example: `let bytes = try CoreBridge.consumeResult(raw)`
    static func consumeResult(_ result: RiftShotResult) throws -> Data {
        defer { riftshot_free_result(result) }
        if result.code != 0 {
            let msg = result.error_message.map { String(cString: $0) } ?? "unknown core error"
            throw CoreBridgeError(code: result.code, message: msg)
        }
        if let ptr = result.buffer.data, result.buffer.len > 0 {
            return Data(bytes: ptr, count: result.buffer.len)
        }
        return Data()
    }

    /// Consumes a `RiftShotImageResult`, freeing Rust-owned heap memory unconditionally before returning or throwing.
    ///
    /// - Parameters:
    ///   - result: Raw C ABI `RiftShotImageResult` returned by Rust.
    /// - Returns: Copied `CoreImageData`.
    /// - Throws: `CoreBridgeError` if `result.code != 0`.
    /// - Example: `let img = try CoreBridge.consumeImageResult(raw)`
    /// Consumes a `RiftShotImageResult`, freeing Rust-owned heap memory unconditionally before returning or throwing.
    ///
    /// - Parameters:
    ///   - result: Raw C ABI `RiftShotImageResult` returned by Rust.
    /// - Returns: Copied `CoreImageData`.
    /// - Throws: `CoreBridgeError` if `result.code != 0`.
    /// - Example: `let img = try CoreBridge.consumeImageResult(raw)`
    internal static func consumeImageResult(_ result: RiftShotImageResult) throws -> CoreImageData {
        defer { riftshot_free_image_result(result) }
        if result.code != 0 {
            let msg = result.error_message.map { String(cString: $0) } ?? "unknown core image error"
            throw CoreBridgeError(code: result.code, message: msg)
        }
        var bytes = [UInt8](repeating: 0, count: result.rgba.len)
        if let ptr = result.rgba.data, result.rgba.len > 0 {
            bytes.withUnsafeMutableBytes { dst in
                if let base = dst.baseAddress {
                    memcpy(base, ptr, result.rgba.len)
                }
            }
        }
        return CoreImageData(width: result.width, height: result.height, rgba: bytes)
    }

    /// Serializes an `Encodable` value to a UTF-8 JSON string.
    ///
    /// - Parameters:
    ///   - value: Value to encode.
    /// - Returns: UTF-8 JSON string.
    /// - Throws: `CoreBridgeError` if encoding fails.
    /// - Example: `let json = try CoreBridge.encodeJSON(opts)`
    static func encodeJSON<T: Encodable>(_ value: T) throws -> String {
        do {
            let data = try JSONEncoder().encode(value)
            guard let str = String(data: data, encoding: .utf8) else {
                throw CoreBridgeError(code: 3, message: "failed to convert JSON bytes to UTF-8")
            }
            return str
        } catch let err as CoreBridgeError {
            throw err
        } catch {
            throw CoreBridgeError(code: 3, message: error.localizedDescription)
        }
    }

    /// Deserializes a `Decodable` value from UTF-8 JSON `Data`.
    ///
    /// - Parameters:
    ///   - type: Target Swift type.
    ///   - data: UTF-8 JSON bytes.
    /// - Returns: Decoded value.
    /// - Throws: `CoreBridgeError` if decoding fails.
    /// - Example: `let plan = try CoreBridge.decodeJSON(StitchPlanDTO.self, from: data)`
    static func decodeJSON<T: Decodable>(_ type: T.Type, from data: Data) throws -> T {
        do {
            return try JSONDecoder().decode(type, from: data)
        } catch {
            throw CoreBridgeError(code: 3, message: error.localizedDescription)
        }
    }
}

/// RAII Swift wrapper managing an opaque `RiftShotSessionHandle` for stateful FastStone-style annotation editing.
public final class AnnotationSessionBridge {
    private var handle: OpaquePointer?
    /// Width of the base screenshot in pixels.
    public private(set) var width: UInt32
    /// Height of the base screenshot in pixels.
    public private(set) var height: UInt32

    /// Creates a new annotation editing session in `riftshot-core`.
    ///
    /// - Parameters:
    ///   - baseImage: Base captured RGBA8 screenshot.
    ///   - maxHistory: Maximum undo/redo depth (default `50`).
    /// - Returns: Initialized `AnnotationSessionBridge`.
    /// - Throws: `CoreBridgeError` if session allocation fails.
    /// - Example: `let session = try AnnotationSessionBridge(baseImage: img)`
    public init(baseImage: CoreImageData, maxHistory: Int = 50) throws {
        self.width = baseImage.width
        self.height = baseImage.height
        let ptr: OpaquePointer? = baseImage.rgba.withUnsafeBytes { raw in
            let buf = raw.bindMemory(to: UInt8.self)
            return riftshot_session_create(
                buf.baseAddress,
                buf.count,
                baseImage.width,
                baseImage.height,
                maxHistory
            )
        }
        guard let validPtr = ptr else {
            throw CoreBridgeError(code: 4, message: "failed to create annotation session")
        }
        self.handle = validPtr
    }

    /// Current content revision counter (starts at `0`, advances on mutation, restored by undo/redo).
    public var revision: UInt64 {
        guard let h = handle else { return 0 }
        return riftshot_session_revision(h)
    }

    /// Returns the resize handles that should be drawn for annotation `id`.
    ///
    /// - Parameters:
    ///   - id: Annotation identifier.
    /// - Returns: Handle centers in image pixels. Empty when the annotation can only move.
    /// - Throws: `CoreBridgeError` when the session is closed or `id` is absent.
    /// - Example: `let handles = try session.resizeHandles(id: 1)`
    public func resizeHandles(id: UInt64) throws -> [ResizeHandlePointDTO] {
        guard let handle else {
            throw CoreBridgeError(code: 4, message: "annotation session is closed")
        }
        return try CoreBridge.decodeJSON(
            [ResizeHandlePointDTO].self,
            from: try CoreBridge.consumeResult(riftshot_session_resize_handles(handle, id))
        )
    }

    /// Returns the FastStone-style `SelectionOutlineDTO` for one annotation by `id`.
    ///
    /// - Parameters:
    ///   - id: Annotation identifier.
    /// - Returns: `.rect` or `.line` selection outline, or `nil` when the annotation is absent.
    /// - Throws: `CoreBridgeError` when the session is closed.
    /// - Example: `let outline = try session.selectionOutline(id: 1)`
    public func selectionOutline(id: UInt64) throws -> SelectionOutlineDTO? {
        guard let handle else {
            throw CoreBridgeError(code: 4, message: "annotation session is closed")
        }
        do {
            let raw = try CoreBridge.decodeJSON(
                RawSelectionOutlineDTO.self,
                from: try CoreBridge.consumeResult(riftshot_session_selection_outline(handle, id))
            )
            if raw.shape == "line", let start = raw.start, let end = raw.end {
                return .line(start: start, end: end)
            }
            if raw.shape == "rect",
               let x = raw.x,
               let y = raw.y,
               let w = raw.w,
               let h = raw.h
            {
                return .rect(x: x, y: y, w: w, h: h)
            }
            return nil
        } catch {
            return nil
        }
    }

    /// Crops the composited image and shifts annotations into the new bounds.
    ///
    /// - Parameters:
    ///   - x: Left edge in image pixels.
    ///   - y: Top edge in image pixels.
    ///   - width: Crop width. Must be at least 2.
    ///   - height: Crop height. Must be at least 2.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` when the rectangle is invalid.
    /// - Example: `try session.crop(x: 10, y: 10, width: 80, height: 40)`
    public func crop(x: Int32, y: Int32, width: UInt32, height: UInt32) throws {
        guard let handle else {
            throw CoreBridgeError(code: 4, message: "annotation session is closed")
        }
        let result = riftshot_session_crop(handle, x, y, width, height)
        _ = try CoreBridge.consumeResult(result)
        self.width = width
        self.height = height
    }

    /// Duplicates one annotation and shifts the copy.
    ///
    /// - Parameters:
    ///   - id: Annotation to copy.
    ///   - dx: Horizontal offset in pixels.
    ///   - dy: Vertical offset in pixels.
    /// - Returns: The new annotation id.
    /// - Throws: `CoreBridgeError` when `id` is missing.
    /// - Example: `let copy = try session.duplicate(id: 1, dx: 16, dy: 16)`
    public func duplicate(id: UInt64, dx: Float, dy: Float) throws -> UInt64 {
        guard let handle else {
            throw CoreBridgeError(code: 4, message: "annotation session is closed")
        }
        let result = riftshot_session_duplicate(handle, id, dx, dy)
        let data = try CoreBridge.consumeResult(result)
        let text = String(data: data, encoding: .utf8) ?? "0"
        return UInt64(text) ?? 0
    }

    /// Rotates the composite 90 degrees clockwise and bakes annotations.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` when the session cannot be rendered.
    /// - Example: `try session.rotateClockwise()`
    public func rotateClockwise() throws {
        guard let handle else {
            throw CoreBridgeError(code: 4, message: "annotation session is closed")
        }
        let result = riftshot_session_rotate_cw(handle)
        _ = try CoreBridge.consumeResult(result)
        let oldWidth = width
        width = height
        height = oldWidth
    }

    /// Mirrors the composite left to right and bakes annotations.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` when the session cannot be rendered.
    /// - Example: `try session.flipHorizontal()`
    public func flipHorizontal() throws {
        guard let handle else {
            throw CoreBridgeError(code: 4, message: "annotation session is closed")
        }
        let result = riftshot_session_flip_horizontal(handle)
        _ = try CoreBridge.consumeResult(result)
    }

    /// Releases the underlying Rust session handle automatically on deallocation.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called automatically by Swift ARC.
    deinit {
        if let h = handle {
            riftshot_session_destroy(h)
            handle = nil
        }
    }

    /// Adds a JSON-encoded `AnnotationKind` primitive to the session.
    ///
    /// - Parameters:
    ///   - kindJSON: UTF-8 JSON payload matching `AnnotationKind` in `riftshot-core`.
    /// - Returns: Assigned annotation ID and next auto-incrementing step number.
    /// - Throws: `CoreBridgeError` if validation or JSON decoding fails.
    /// - Example: `let added = try session.addAnnotationJSON(json)`
    public func addAnnotationJSON(_ kindJSON: String) throws -> AddAnnotationResultDTO {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let data = try kindJSON.withCString { ptr in
            try CoreBridge.consumeResult(riftshot_session_add_json(h, ptr))
        }
        return try CoreBridge.decodeJSON(AddAnnotationResultDTO.self, from: data)
    }

    /// Replaces an existing annotation's geometry/style by `id` using a JSON-encoded `AnnotationKind`.
    ///
    /// - Parameters:
    ///   - id: Target annotation identifier.
    ///   - kindJSON: Updated UTF-8 JSON payload matching `AnnotationKind` in `riftshot-core`.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if `id` is missing or validation fails.
    /// - Example: `try session.updateAnnotationJSON(id: 1, kindJSON: json)`
    public func updateAnnotationJSON(id: UInt64, kindJSON: String) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try kindJSON.withCString { ptr in
            try CoreBridge.consumeResult(riftshot_session_update_json(h, id, ptr))
        }
    }

    /// Replaces an annotation inside an open gesture without adding another undo snapshot.
    ///
    /// - Parameters:
    ///   - id: Target annotation identifier.
    ///   - kindJSON: Updated UTF-8 JSON payload matching `AnnotationKind` in `riftshot-core`.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if `id` is missing or validation fails.
    /// - Example: `try session.updateAnnotationJSONCoalesced(id: 1, kindJSON: json)`
    public func updateAnnotationJSONCoalesced(id: UInt64, kindJSON: String) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try kindJSON.withCString { ptr in
            try CoreBridge.consumeResult(riftshot_session_update_coalesced_json(h, id, ptr))
        }
    }

    /// Returns the serialized `SessionSnapshot` JSON bytes for inspecting current annotations.
    ///
    /// - Parameters: None.
    /// - Returns: UTF-8 JSON `Data` describing active `items`, `next_step_number`, and history counts.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `let snapData = try session.snapshotJSON()`
    public func snapshotJSON() throws -> Data {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        return try CoreBridge.consumeResult(riftshot_session_snapshot_json(h))
    }

    /// Deletes an annotation by identifier.
    ///
    /// - Parameters:
    ///   - id: Annotation identifier to delete.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the identifier does not exist.
    /// - Example: `try session.delete(id: 3)`
    public func delete(id: UInt64) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try CoreBridge.consumeResult(riftshot_session_delete(h, id))
    }

    /// Translates an annotation by `(dx, dy)` pixels.
    ///
    /// - Parameters:
    ///   - id: Target annotation identifier.
    ///   - dx: Horizontal pixel delta.
    ///   - dy: Vertical pixel delta.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` on missing id or non-finite delta.
    /// - Example: `try session.move(id: 1, dx: 12, dy: -4)`
    public func move(id: UInt64, dx: Float, dy: Float) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try CoreBridge.consumeResult(riftshot_session_move(h, id, dx, dy))
    }

    /// Opens a pointer-drag undo group so later moves share one undo step.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `try session.beginGesture()`
    public func beginGesture() throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try CoreBridge.consumeResult(riftshot_session_begin_gesture(h))
    }

    /// Closes the pointer-drag undo group opened by `beginGesture()`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `try session.endGesture()`
    public func endGesture() throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try CoreBridge.consumeResult(riftshot_session_end_gesture(h))
    }

    /// RGBA8 rectangle changed by one selection-drag step.
    public struct SessionDragPatch {
        public var x: Int32
        public var y: Int32
        public var width: UInt32
        public var height: UInt32
        public var rgba: Data
    }

    /// Caches an underlay so a selection drag can patch one annotation.
    ///
    /// - Parameters:
    ///   - id: Annotation that will be dragged.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the session is closed or `id` is missing.
    /// - Example: `try session.beginDrag(id: 4)`
    public func beginDrag(id: UInt64) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try CoreBridge.consumeResult(riftshot_session_begin_drag(h, id))
    }

    /// Drops the drag-preview cache opened by `beginDrag(id:)`.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `try session.endDrag()`
    public func endDrag() throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        _ = try CoreBridge.consumeResult(riftshot_session_end_drag(h))
    }

    /// Returns the RGBA8 pixels changed by the latest selection move.
    ///
    /// - Parameters: None.
    /// - Returns: Dirty rectangle. `width` or `height` of `0` means nothing visible changed.
    /// - Throws: `CoreBridgeError` if no drag preview is active.
    /// - Example: `let patch = try session.patchDrag()`
    public func patchDrag() throws -> SessionDragPatch {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        var x: Int32 = 0
        var y: Int32 = 0
        var width: UInt32 = 0
        var height: UInt32 = 0
        let rgba = try CoreBridge.consumeResult(riftshot_session_patch_drag(h, &x, &y, &width, &height))
        return SessionDragPatch(x: x, y: y, width: width, height: height, rgba: rgba)
    }

    /// Resizes an annotation (or drags line/arrow endpoints) using a named resize handle.
    ///
    /// - Parameters:
    ///   - id: Target annotation identifier.
    ///   - handleName: Snake-case handle name such as `"bottom_right"` or `"top_left"`.
    ///   - dx: Horizontal pixel delta.
    ///   - dy: Vertical pixel delta.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if handle name or id is invalid.
    /// - Example: `try session.resize(id: 1, handleName: "bottom_right", dx: 20, dy: 10)`
    public func resize(id: UInt64, handleName: String, dx: Float, dy: Float) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let quoted = "\"\(handleName)\""
        _ = try quoted.withCString { ptr in
            try CoreBridge.consumeResult(riftshot_session_resize(h, id, ptr, dx, dy))
        }
    }

    /// Reorders an annotation in the Z-order stack.
    ///
    /// - Parameters:
    ///   - id: Target annotation identifier.
    ///   - opName: `"bring_forward"`, `"send_backward"`, `"bring_to_front"`, or `"send_to_back"`.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the op name or id is invalid.
    /// - Example: `try session.reorder(id: 2, opName: "bring_to_front")`
    public func reorder(id: UInt64, opName: String) throws {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let quoted = "\"\(opName)\""
        _ = try quoted.withCString { ptr in
            try CoreBridge.consumeResult(riftshot_session_reorder(h, id, ptr))
        }
    }

    /// Hit-tests annotations top-most-first at image coordinate `(x, y)`.
    ///
    /// - Parameters:
    ///   - x: Pixel X coordinate.
    ///   - y: Pixel Y coordinate.
    ///   - tolerance: Extra hit tolerance in pixels.
    /// - Returns: Top-most hit annotation ID, or `nil`.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `let hitId = try session.hitTest(x: 42, y: 18)`
    public func hitTest(x: Float, y: Float, tolerance: Float = 8.0) throws -> UInt64? {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let data = try CoreBridge.consumeResult(riftshot_session_hit_test(h, x, y, tolerance))
        return try CoreBridge.decodeJSON(HitTestResultDTO.self, from: data).id
    }

    /// Copies `width` and `height` from the session's current composited image.
    ///
    /// Undo and redo restore `base_image` pixels in `riftshot-core` without updating this
    /// wrapper's cached dimensions. Canvas hit testing, the window title, and Beautify
    /// offsets all read those cached values, so they must match the restored image.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if the session is closed or cannot render.
    /// - Example: `try session.syncDimensionsFromRenderedImage()`
    public func syncDimensionsFromRenderedImage() throws {
        let image = try renderRGBA()
        width = image.width
        height = image.height
    }

    /// Undoes the latest edit in the session.
    ///
    /// After a successful history restore, both cached dimensions are copied from the
    /// post-history composited image so a later crop, rotate, or annotation uses the
    /// restored canvas size.
    ///
    /// - Parameters: None.
    /// - Returns: Updated history counts and whether state changed.
    /// - Throws: `CoreBridgeError` if the session is closed or cannot render.
    /// - Example: `let res = try session.undo()`
    public func undo() throws -> HistoryActionResultDTO {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let data = try CoreBridge.consumeResult(riftshot_session_undo(h))
        let result = try CoreBridge.decodeJSON(HistoryActionResultDTO.self, from: data)
        try syncDimensionsFromRenderedImage()
        return result
    }

    /// Redoes the latest undone edit in the session.
    ///
    /// After a successful history restore, both cached dimensions are copied from the
    /// post-history composited image so a later crop, rotate, or annotation uses the
    /// restored canvas size.
    ///
    /// - Parameters: None.
    /// - Returns: Updated history counts and whether state changed.
    /// - Throws: `CoreBridgeError` if the session is closed or cannot render.
    /// - Example: `let res = try session.redo()`
    public func redo() throws -> HistoryActionResultDTO {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let data = try CoreBridge.consumeResult(riftshot_session_redo(h))
        let result = try CoreBridge.decodeJSON(HistoryActionResultDTO.self, from: data)
        try syncDimensionsFromRenderedImage()
        return result
    }

    /// Renders and burns all active annotations into an RGBA8 image.
    ///
    /// - Parameters: None.
    /// - Returns: Composited `CoreImageData`.
    /// - Throws: `CoreBridgeError` if rendering fails.
    /// - Example: `let composited = try session.renderRGBA()`
    public func renderRGBA() throws -> CoreImageData {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        return try CoreBridge.consumeImageResult(riftshot_session_render_rgba(h))
    }

    /// Renders and encodes the session into PNG, JPEG, or WebP bytes.
    ///
    /// - Parameters:
    ///   - format: `"png"`, `"jpeg"`, or `"webp"`.
    ///   - quality: Quality (`1...100`, used for JPEG).
    /// - Returns: Encoded binary file data.
    /// - Throws: `CoreBridgeError` if export fails.
    /// - Example: `let pngBytes = try session.exportEncoded(format: "png")`
    public func exportEncoded(
        format: String,
        quality: UInt8 = 90,
        outputQuality: OutputQualityMode = .original
    ) throws -> Data {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let optsJson = try CoreBridge.encodeJSON(
            EncodeOptionsDTO(format: format, quality: quality, outputQuality: outputQuality)
        )
        return try optsJson.withCString { ptr in
            try CoreBridge.consumeResult(riftshot_session_export_encoded(h, ptr))
        }
    }
}
