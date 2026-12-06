import AppKit
import CoreGraphics
import Foundation

/// Structured error propagated across the `riftshot-core` C ABI boundary.
public struct CoreBridgeError: Error, LocalizedError, Sendable {
    /// Stable integer error code matching `FfiErrorCode` in `riftshot-core`.
    public let code: Int32
    /// Human-readable UTF-8 diagnostic message returned by Rust.
    public let message: String

    /// Returns a formatted localized description suitable for native macOS alerts.
    ///
    /// - Parameters: None.
    /// - Returns: Formatted error string containing code and message.
    /// - Throws: Never.
    /// - Example: `let text = err.errorDescription`
    public var errorDescription: String? {
        "RiftShot Core Error (\(code)): \(message)"
    }
}

/// Owned RGBA8 image buffer decoded or produced by `riftshot-core`.
public struct CoreImageData: Sendable {
    /// Image width in physical pixels.
    public let width: UInt32
    /// Image height in physical pixels.
    public let height: UInt32
    /// Row-major unpremultiplied RGBA8 pixel data (`width * height * 4` bytes).
    /// `toCGImage()` views this buffer and does not copy it.
    public let rgba: Data

    /// Creates a new `CoreImageData` wrapper.
    ///
    /// - Parameters:
    ///   - width: Image width in pixels.
    ///   - height: Image height in pixels.
    ///   - rgba: Row-major RGBA8 pixel bytes.
    /// - Returns: Initialized `CoreImageData`.
    /// - Throws: Never.
    /// - Example: `let img = CoreImageData(width: 10, height: 10, rgba: bytes)`
    public init(width: UInt32, height: UInt32, rgba: [UInt8]) {
        self.width = width
        self.height = height
        self.rgba = Data(rgba)
    }

    /// Stores RGBA bytes that already exist in one `Data` buffer.
    ///
    /// - Parameters:
    ///   - width: Image width in pixels.
    ///   - height: Image height in pixels.
    ///   - rgba: Row-major RGBA8 bytes. Not copied.
    /// - Returns: Initialized `CoreImageData`.
    /// - Throws: Never.
    /// - Example: `let img = CoreImageData(width: 2, height: 2, sharedRGBA: data)`
    init(width: UInt32, height: UInt32, sharedRGBA rgba: Data) {
        self.width = width
        self.height = height
        self.rgba = rgba
    }

    /// Converts the RGBA8 pixel buffer into a macOS `CGImage`.
    ///
    /// - Parameters: None.
    /// - Returns: A newly constructed `CGImage`, or `nil` if creation fails.
    /// - Throws: Never.
    /// - Example: `if let cg = img.toCGImage() { ... }`
    public func toCGImage() -> CGImage? {
        let w = Int(width)
        let h = Int(height)
        guard w > 0, h > 0, rgba.count == w * h * 4 else { return nil }
        guard let provider = CGDataProvider(data: rgba as CFData) else { return nil }
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo = CGBitmapInfo(rawValue: CGImageAlphaInfo.last.rawValue)
        return CGImage(
            width: w,
            height: h,
            bitsPerComponent: 8,
            bitsPerPixel: 32,
            bytesPerRow: w * 4,
            space: colorSpace,
            bitmapInfo: bitmapInfo,
            provider: provider,
            decode: nil,
            shouldInterpolate: true,
            intent: .defaultIntent
        )
    }

    /// Converts the RGBA8 pixel buffer into an `NSImage`.
    ///
    /// - Parameters: None.
    /// - Returns: An `NSImage` sized in pixels, or `nil` if conversion fails.
    /// - Throws: Never.
    /// - Example: `let nsImg = img.toNSImage()`
    public func toNSImage() -> NSImage? {
        guard let cg = toCGImage() else { return nil }
        return NSImage(cgImage: cg, size: NSSize(width: Int(width), height: Int(height)))
    }

    /// Copies a `CGImage` into one owned RGBA8 buffer.
    ///
    /// - Parameters:
    ///   - cgImage: Source macOS `CGImage`.
    /// - Returns: Extracted `CoreImageData`, or `nil` if context creation fails.
    /// - Throws: Never.
    /// - Example: `let coreImg = CoreImageData.from(cgImage: captured)`
    public static func from(cgImage: CGImage) -> CoreImageData? {
        let w = cgImage.width
        let h = cgImage.height
        guard w > 0, h > 0 else { return nil }
        var rgba = Data(count: w * h * 4)
        let colorSpace = CGColorSpaceCreateDeviceRGB()
        let bitmapInfo = CGImageAlphaInfo.premultipliedLast.rawValue | CGBitmapInfo.byteOrder32Big.rawValue
        let drew = rgba.withUnsafeMutableBytes { raw -> Bool in
            guard let ptr = raw.baseAddress else { return false }
            guard let ctx = CGContext(
                data: ptr,
                width: w,
                height: h,
                bitsPerComponent: 8,
                bytesPerRow: w * 4,
                space: colorSpace,
                bitmapInfo: bitmapInfo
            ) else {
                return false
            }
            ctx.draw(cgImage, in: CGRect(x: 0, y: 0, width: w, height: h))
            let bytes = raw.bindMemory(to: UInt8.self)
            var idx = 0
            while idx + 3 < bytes.count {
                let a = bytes[idx + 3]
                if a > 0 && a < 255 {
                    let af = Float(a) / 255.0
                    bytes[idx] = UInt8(min(255.0, (Float(bytes[idx]) / af).rounded()))
                    bytes[idx + 1] = UInt8(min(255.0, (Float(bytes[idx + 1]) / af).rounded()))
                    bytes[idx + 2] = UInt8(min(255.0, (Float(bytes[idx + 2]) / af).rounded()))
                }
                idx += 4
            }
            return true
        }
        guard drew else { return nil }
        return CoreImageData(width: UInt32(w), height: UInt32(h), sharedRGBA: rgba)
    }
}

/// JSON DTO matching `DisplayGeometry` in `riftshot-core`.
public struct DisplayGeometryDTO: Codable, Sendable {
    public let origin_x: Double
    public let origin_y: Double
    public let width: Double
    public let height: Double
    public let scale_factor: Double
}

/// JSON DTO matching `LogicalRect` in `riftshot-core`.
public struct LogicalRectDTO: Codable, Sendable, Equatable {
    public let x: Double
    public let y: Double
    public let width: Double
    public let height: Double
}

/// JSON DTO matching `PhysicalRect` in `riftshot-core`.
public struct PhysicalRectDTO: Codable, Sendable {
    public let x: UInt32
    public let y: UInt32
    public let width: UInt32
    public let height: UInt32
}

/// JSON DTO matching `RgbaColor` in `riftshot-core`.
public struct RgbaColorDTO: Codable, Sendable, Equatable {
    public let r: UInt8
    public let g: UInt8
    public let b: UInt8
    public let a: UInt8

    /// Converts an AppKit `NSColor` into an sRGB `RgbaColorDTO`.
    ///
    /// - Parameters:
    ///   - color: AppKit color to convert.
    /// - Returns: Equivalent sRGB `RgbaColorDTO`.
    /// - Throws: Never.
    /// - Example: `let dto = RgbaColorDTO.from(nsColor: .systemRed)`
    public static func from(nsColor: NSColor) -> RgbaColorDTO {
        let rgb = nsColor.usingColorSpace(.sRGB) ?? NSColor(srgbRed: 1, green: 0, blue: 0, alpha: 1)
        return RgbaColorDTO(
            r: UInt8(max(0, min(255, Int((rgb.redComponent * 255.0).rounded())))),
            g: UInt8(max(0, min(255, Int((rgb.greenComponent * 255.0).rounded())))),
            b: UInt8(max(0, min(255, Int((rgb.blueComponent * 255.0).rounded())))),
            a: UInt8(max(0, min(255, Int((rgb.alphaComponent * 255.0).rounded()))))
        )
    }
}

/// Output quality mode matching `OutputQuality` in `riftshot-core`.
public enum OutputQualityMode: String, Codable, Sendable, Equatable {
    /// Lossless PNG/WebP or high-quality JPEG (`q = 95`) at original resolution.
    case original = "original"
    /// Visually lossless 256-color PNG8 or compact JPEG (`q = 80`) at original resolution.
    case compressed = "compressed"

    /// Returns the opposite output quality mode (used for `⌥` temporary override).
    ///
    /// - Parameters: None.
    /// - Returns: `.original` when `.compressed`, or `.compressed` when `.original`.
    /// - Throws: Never.
    /// - Example: `OutputQualityMode.compressed.toggled` -> `.original`
    public var toggled: OutputQualityMode {
        self == .compressed ? .original : .compressed
    }

    /// Returns the recommended JPEG quality factor (`95` original, `80` compressed).
    ///
    /// - Parameters: None.
    /// - Returns: JPEG quality factor (`1...100`).
    /// - Throws: Never.
    /// - Example: `OutputQualityMode.compressed.defaultJpegQuality` -> `80`
    public var defaultJpegQuality: UInt8 {
        self == .compressed ? 80 : 95
    }
}

/// JSON DTO matching `EncodeOptions` in `riftshot-core`.
public struct EncodeOptionsDTO: Codable, Sendable {
    public let format: String
    public let quality: UInt8
    public let output_quality: String

    /// Creates an `EncodeOptionsDTO`.
    ///
    /// - Parameters:
    ///   - format: Target format string (`"png"`, `"jpeg"`, or `"webp"`).
    ///   - quality: JPEG quality hint (`1...100`).
    ///   - outputQuality: Output fidelity mode (defaults to `.original`).
    /// - Returns: Initialized `EncodeOptionsDTO`.
    /// - Throws: Never.
    /// - Example: `EncodeOptionsDTO(format: "png", quality: 95, outputQuality: .compressed)`
    public init(format: String, quality: UInt8, outputQuality: OutputQualityMode = .original) {
        self.format = format
        self.quality = quality
        self.output_quality = outputQuality.rawValue
    }
}

/// JSON DTO matching `StitchMemoryLimits` in `riftshot-core`.
public struct StitchLimitsDTO: Codable, Sendable {
    public let max_width: UInt32
    public let max_height: UInt32
    public let max_pixels: UInt64
    public let max_bytes: UInt64
}

/// JSON DTO matching `ResizeStrategy` in `riftshot-core`.
public struct ResizeStrategyDTO: Codable, Sendable {
    public let mode: String
    public let target: UInt32?
}

/// JSON DTO matching `StitchConfig` in `riftshot-core`.
public struct StitchConfigDTO: Codable, Sendable {
    public let direction: String
    public let alignment: String
    public let gap: UInt32
    public let padding: UInt32
    public let background: RgbaColorDTO
    public let resize_strategy: ResizeStrategyDTO
    public let limits: StitchLimitsDTO
    /// Overlap policy: `off` keeps every pixel, `auto` trims shared rows.
    public let overlap_mode: String

    /// Creates a stitch configuration DTO.
    ///
    /// - Parameters:
    ///   - direction: `vertical` or `horizontal` layout axis.
    ///   - alignment: `start`, `center`, or `end` cross-axis alignment.
    ///   - gap: Spacing between consecutive images in pixels.
    ///   - padding: Outer margin around the stitched canvas in pixels.
    ///   - background: Backdrop fill for empty canvas areas.
    ///   - resize_strategy: Optional cross-axis resize strategy.
    ///   - limits: Memory guardrails for pre-allocation.
    ///   - overlap_mode: `off` or `auto`.
    /// - Returns: A configuration ready for `riftshot_stitch_rgba`.
    /// - Throws: Never.
    /// - Example: `StitchConfigDTO(direction: "vertical", ..., overlap_mode: "off")`
    public init(
        direction: String,
        alignment: String,
        gap: UInt32,
        padding: UInt32,
        background: RgbaColorDTO,
        resize_strategy: ResizeStrategyDTO,
        limits: StitchLimitsDTO,
        overlap_mode: String = "off"
    ) {
        self.direction = direction
        self.alignment = alignment
        self.gap = gap
        self.padding = padding
        self.background = background
        self.resize_strategy = resize_strategy
        self.limits = limits
        self.overlap_mode = overlap_mode
    }
}

/// JSON DTO matching `StitchPlan` in `riftshot-core`.
public struct StitchPlanDTO: Codable, Sendable {
    public let output_width: UInt32
    public let output_height: UInt32
    public let estimated_bytes: UInt64
}

/// JSON DTO matching `AddAnnotationResponse` returned by `riftshot_session_add_json`.
public struct AddAnnotationResultDTO: Codable, Sendable {
    public let id: UInt64
    public let next_step_number: UInt32
}

/// 2D point DTO matching `Point2D` in `riftshot-core`.
public struct Point2DDTO: Codable, Sendable, Equatable {
    public let x: Float
    public let y: Float
}

/// FastStone-style geometric selection indicator decoded from `riftshot_session_selection_outline`.
public enum SelectionOutlineDTO: Sendable, Equatable {
    /// Padded axis-aligned bounding rectangle `(x, y, w, h)` in image pixels.
    case rect(x: Int32, y: Int32, w: Int32, h: Int32)
    /// Two-point segment `(start -> end)` in image pixels (used for `Line` and `Arrow`).
    case line(start: Point2DDTO, end: Point2DDTO)
}

/// Raw tagged JSON wire envelope decoded from `riftshot_session_selection_outline`.
private struct RawSelectionOutlineDTO: Decodable {
    let shape: String
    let x: Int32?
    let y: Int32?
    let w: Int32?
    let h: Int32?
    let start: Point2DDTO?
    let end: Point2DDTO?
}

/// JSON DTO matching `HitTestResponse` returned by `riftshot_session_hit_test`.
public struct HitTestResultDTO: Codable, Sendable {
    public let id: UInt64?
}

/// JSON DTO matching `HistoryActionResponse` returned by undo/redo FFI calls.
public struct HistoryActionResultDTO: Codable, Sendable {
    public let changed: Bool
    public let undo_count: Int
    public let redo_count: Int
    public let next_step_number: UInt32
}

/// Configuration returned by `riftshot_update_config_json`.
public struct UpdateConfigDTO: Codable, Sendable {
    public let current_version: String
    public let api_url: String
    public let releases_url: String
    public let target_triple: String
}

/// Matched downloadable release archive metadata returned by `riftshot_update_evaluate_release_json`.
public struct ReleaseAssetDTO: Codable, Sendable {
    public let name: String
    public let download_url: String
    public let size: UInt64
}

/// Evaluated manual update check result returned by `riftshot_update_evaluate_release_json`.
public struct UpdateCheckResultDTO: Codable, Sendable {
    public let current_version: String
    public let latest_version: String
    public let tag_name: String
    public let has_update: Bool
    public let release_notes: String
    public let html_url: String
    public let published_at: String?
    public let asset: ReleaseAssetDTO?
    public let checksums_url: String?
    public let target_triple: String
}

/// SHA-256 verification confirmation returned by `riftshot_update_verify_sha256`.
public struct Sha256VerifiedDTO: Codable, Sendable {
    public let sha256: String
    public let verified: Bool
}
/// Backdrop fill DTO matching `BackdropFill` in `riftshot-core`.
public enum BackdropFillDTO: Sendable, Equatable {
    /// Solid backdrop color.
    case solid(RgbaColorDTO)
    /// Vertical gradient from `top` to `bottom`.
    case vertical(top: RgbaColorDTO, bottom: RgbaColorDTO)

    /// Default parchment gradient (`#f5f5f7` → `#e1e4e8`).
    public static let parchmentGradient = BackdropFillDTO.vertical(
        top: RgbaColorDTO(r: 245, g: 245, b: 247, a: 255),
        bottom: RgbaColorDTO(r: 225, g: 228, b: 232, a: 255)
    )

    /// Solid white backdrop (`#ffffff`).
    public static let solidWhite = BackdropFillDTO.solid(
        RgbaColorDTO(r: 255, g: 255, b: 255, a: 255)
    )

    /// Solid dark backdrop (`#272729`).
    public static let solidDark = BackdropFillDTO.solid(
        RgbaColorDTO(r: 39, g: 39, b: 41, a: 255)
    )

    /// Creates the backdrop fill for one core preset (`0` parchment gradient, `1` white, `2` dark).
    ///
    /// - Parameters:
    ///   - preset: Core backdrop preset identifier.
    /// - Returns: Matching `BackdropFillDTO`.
    /// - Throws: Never.
    /// - Example: `BackdropFillDTO.corePreset(1)` -> `.solidWhite`
    public static func corePreset(_ preset: UInt32) -> BackdropFillDTO {
        switch preset {
        case 1: return solidWhite
        case 2: return solidDark
        default: return parchmentGradient
        }
    }
}

/// `Codable` conformance for `BackdropFillDTO` matching the Rust `serde` JSON shape.
extension BackdropFillDTO: Codable {
    /// Coding keys matching the Rust `serde` field names.
    private enum CodingKeys: String, CodingKey {
        case solid
        case vertical
    }

    /// Coding keys for the `vertical` gradient payload.
    private enum VerticalCodingKeys: String, CodingKey {
        case top
        case bottom
    }

    /// Decodes a `BackdropFillDTO` from `{"solid":[r,g,b,a]}` or `{"vertical":{"top":[...],"bottom":[...]}}`.
    ///
    /// - Parameters:
    ///   - decoder: Decoder positioned on the backdrop JSON object.
    /// - Returns: Decoded `BackdropFillDTO`.
    /// - Throws: `DecodingError` when the shape does not match.
    /// - Example: `let fill = try JSONDecoder().decode(BackdropFillDTO.self, from: data)`
    public init(from decoder: Decoder) throws {
        let container = try decoder.container(keyedBy: CodingKeys.self)
        if container.contains(.solid) {
            self = .solid(try container.decode(RgbaColorDTO.self, forKey: .solid))
        } else {
            let vertical = try container.nestedContainer(keyedBy: VerticalCodingKeys.self, forKey: .vertical)
            self = .vertical(
                top: try vertical.decode(RgbaColorDTO.self, forKey: .top),
                bottom: try vertical.decode(RgbaColorDTO.self, forKey: .bottom)
            )
        }
    }

    /// Encodes a `BackdropFillDTO` into the Rust `serde` JSON shape.
    ///
    /// - Parameters:
    ///   - encoder: Encoder positioned on the backdrop JSON object.
    /// - Returns: None.
    /// - Throws: `EncodingError` when serialization fails (unreachable).
    /// - Example: `try JSONEncoder().encode(BackdropFillDTO.solidWhite)`
    public func encode(to encoder: Encoder) throws {
        var container = encoder.container(keyedBy: CodingKeys.self)
        switch self {
        case let .solid(color):
            try container.encode(color, forKey: .solid)
        case let .vertical(top, bottom):
            var vertical = container.nestedContainer(keyedBy: VerticalCodingKeys.self, forKey: .vertical)
            try vertical.encode(top, forKey: .top)
            try vertical.encode(bottom, forKey: .bottom)
        }
    }
}

/// Target aspect ratio DTO matching `AspectPreset` in `riftshot-core`.
public enum AspectPresetDTO: String, Codable, Sendable, Equatable {
    /// 16:9 widescreen.
    case wide = "wide"
    /// 4:3 classic.
    case classic = "classic"
    /// 1:1 square.
    case square = "square"
}

/// Beautified frame configuration DTO matching `BeautifyConfig` in `riftshot-core`.
public struct BeautifyConfigDTO: Codable, Sendable, Equatable {
    /// Uniform padding around the screenshot in pixels.
    public let padding: UInt32
    /// Screenshot corner radius in pixels.
    public let corner_radius: UInt32
    /// Draw a soft drop shadow under the screenshot.
    public let shadow: Bool
    /// Backdrop fill painted behind the framed screenshot.
    public let backdrop: BackdropFillDTO
    /// Optional target aspect ratio.
    public let aspect: AspectPresetDTO?

    /// Creates a beautify configuration matching `BeautifyConfig::default` in `riftshot-core`.
    ///
    /// - Parameters:
    ///   - padding: Uniform padding in pixels (defaults to `64`).
    ///   - corner_radius: Corner radius in pixels (defaults to `16`).
    ///   - shadow: Whether to draw the drop shadow (defaults to `true`).
    ///   - backdrop: Backdrop fill (defaults to the parchment gradient).
    ///   - aspect: Optional target aspect ratio (`nil` keeps the source ratio).
    /// - Returns: Initialized `BeautifyConfigDTO`.
    /// - Throws: Never.
    /// - Example: `let cfg = BeautifyConfigDTO()`
    public init(
        padding: UInt32 = 64,
        corner_radius: UInt32 = 16,
        shadow: Bool = true,
        backdrop: BackdropFillDTO = .parchmentGradient,
        aspect: AspectPresetDTO? = nil
    ) {
        self.padding = padding
        self.corner_radius = corner_radius
        self.shadow = shadow
        self.backdrop = backdrop
        self.aspect = aspect
    }
}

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

    /// Undoes the latest edit in the session.
    ///
    /// - Parameters: None.
    /// - Returns: Updated history counts and whether state changed.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `let res = try session.undo()`
    public func undo() throws -> HistoryActionResultDTO {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let data = try CoreBridge.consumeResult(riftshot_session_undo(h))
        return try CoreBridge.decodeJSON(HistoryActionResultDTO.self, from: data)
    }

    /// Redoes the latest undone edit in the session.
    ///
    /// - Parameters: None.
    /// - Returns: Updated history counts and whether state changed.
    /// - Throws: `CoreBridgeError` if the session is closed.
    /// - Example: `let res = try session.redo()`
    public func redo() throws -> HistoryActionResultDTO {
        guard let h = handle else { throw CoreBridgeError(code: 1, message: "session destroyed") }
        let data = try CoreBridge.consumeResult(riftshot_session_redo(h))
        return try CoreBridge.decodeJSON(HistoryActionResultDTO.self, from: data)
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
