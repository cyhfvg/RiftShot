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
public struct DisplayGeometryDTO: Codable, Sendable, Equatable {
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
public struct StitchLimitsDTO: Codable, Sendable, Equatable {
    public let max_width: UInt32
    public let max_height: UInt32
    public let max_pixels: UInt64
    public let max_bytes: UInt64
}

/// JSON DTO matching `ResizeStrategy` in `riftshot-core`.
public struct ResizeStrategyDTO: Codable, Sendable, Equatable {
    public let mode: String
    public let target: UInt32?
}

/// JSON DTO matching `StitchConfig` in `riftshot-core`.
public struct StitchConfigDTO: Codable, Sendable, Equatable {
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
struct RawSelectionOutlineDTO: Decodable {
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

/// One resize handle returned by `riftshot_session_resize_handles`.
public struct ResizeHandlePointDTO: Codable, Sendable, Equatable {
    public let handle: String
    public let point: Point2DDTO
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
