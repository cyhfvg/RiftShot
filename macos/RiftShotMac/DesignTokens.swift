import AppKit
import CoreGraphics
import Foundation
import QuartzCore

/// Centralized Apple museum-gallery color tokens verbatim from `DESIGN.md`.
///
/// Every UI surface, control, border, and ink value in the macOS thin shell references these
/// constants directly — no inline hex literals, no secondary brand accents, and no decorative gradients.
public enum DesignColors {
    // MARK: - Brand & Accent

    /// Action Blue (`#0066cc`) — the single interactive brand accent on light surfaces.
    public static let primary = srgb(0x00, 0x66, 0xCC)
    /// Focus Blue (`#0071e3`) — 2px keyboard focus ring and selected configurator chip border.
    public static let primaryFocus = srgb(0x00, 0x71, 0xE3)
    /// Sky Link Blue (`#2997ff`) — interactive links, selection outlines, and highlights strictly on dark surfaces.
    public static let primaryOnDark = srgb(0x29, 0x97, 0xFF)

    // MARK: - Text Ink

    /// Near-Black Ink (`#1d1d1f`) — primary headlines, body copy, and dark utility button fill.
    public static let ink = srgb(0x1D, 0x1D, 0x1F)
    /// Body (`#1d1d1f`) — all primary reading copy on light surfaces.
    public static let body = srgb(0x1D, 0x1D, 0x1F)
    /// Body On Dark (`#ffffff`) — primary text on dark tiles and the global black navigation bar.
    public static let bodyOnDark = srgb(0xFF, 0xFF, 0xFF)
    /// Body Muted (`#cccccc`) — secondary copy on dark tiles.
    public static let bodyMuted = srgb(0xCC, 0xCC, 0xCC)
    /// Ink Muted 80 (`#333333`) — secondary button ink (Pearl capsule) and footer copy.
    public static let inkMuted80 = srgb(0x33, 0x33, 0x33)
    /// Ink Muted 48 (`#7a7a7a`) — disabled text, hints, captions, and fine-print.
    public static let inkMuted48 = srgb(0x7A, 0x7A, 0x7A)

    // MARK: - Hairlines & Dividers

    /// Divider Soft (`#f0f0f0`) — subtle row divider and Pearl capsule 3px soft ring.
    public static let dividerSoft = srgb(0xF0, 0xF0, 0xF0)
    /// Soft translucent ring shadow (`rgba(0, 0, 0, 0.04)`) used on secondary pearl capsules.
    public static let dividerSoftAlpha = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.04)
    /// Hairline (`#e0e0e0`) — 1px border on store utility cards and configurator option chips.
    public static let hairline = srgb(0xE0, 0xE0, 0xE0)
    /// Soft translucent hairline (`rgba(0, 0, 0, 0.08)`) for frosted sub-nav, sticky bars, and pill inputs.
    public static let hairlineTranslucent = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: 0.08)

    // MARK: - Surfaces

    /// Pure White (`#ffffff`) — dominant light canvas, utility cards, option chips, and inputs.
    public static let canvas = srgb(0xFF, 0xFF, 0xFF)
    /// Parchment (`#f5f5f7`) — signature Apple off-white for alternating light tiles, utility pages, and footers.
    public static let canvasParchment = srgb(0xF5, 0xF5, 0xF7)
    /// Soft Studio Light Gray (`#e8e8ed`) — gentle neutral light canvas for the image editing area.
    public static let canvasStudioLight = srgb(0xE8, 0xE8, 0xED)
    /// Parchment at 80% opacity (`rgba(245, 245, 247, 0.80)`) for frosted sub-nav and floating sticky bars.
    public static let canvasParchmentFrosted = srgb(0xF5, 0xF5, 0xF7, alpha: 0.80)
    /// Pearl Button (`#fafafc`) — near-white secondary capsule fill distinct against Parchment.
    public static let surfacePearl = srgb(0xFA, 0xFA, 0xFC)
    /// Near-Black Tile 1 (`#272729`) — primary dark gallery studio tile.
    public static let surfaceTile1 = srgb(0x27, 0x27, 0x29)
    /// Near-Black Tile 2 (`#2a2a2c`) — micro-step lighter dark tile for adjacent dark surface separation.
    public static let surfaceTile2 = srgb(0x2A, 0x2A, 0x2C)
    /// Near-Black Tile 3 (`#252527`) — micro-step darker dark tile for embedded viewer wells and progress tracks.
    public static let surfaceTile3 = srgb(0x25, 0x25, 0x27)
    /// Pure Black (`#000000`) — true void reserved for `global-nav` and photographic overlay dim masks.
    public static let surfaceBlack = srgb(0x00, 0x00, 0x00)
    /// Translucent Chip Gray (`#d2d2d7`) — base hex for circular floating control chips.
    public static let surfaceChipTranslucent = srgb(0xD2, 0xD2, 0xD7)
    /// Translucent Chip Gray at 64% alpha (`rgba(210, 210, 215, 0.64)`) floating over photography.
    public static let surfaceChipTranslucentAlpha = srgb(0xD2, 0xD2, 0xD7, alpha: 0.64)
    /// Text/icon color on Action Blue (`#ffffff`).
    public static let onPrimary = srgb(0xFF, 0xFF, 0xFF)
    /// Text/icon color on dark surfaces (`#ffffff`).
    public static let onDark = srgb(0xFF, 0xFF, 0xFF)

    /// Constructs an sRGB `NSColor` from 8-bit RGB channels and optional opacity.
    ///
    /// - Parameters:
    ///   - r: Red channel (`0...255`).
    ///   - g: Green channel (`0...255`).
    ///   - b: Blue channel (`0...255`).
    ///   - alpha: Opacity (`0.0...1.0`, defaults to `1.0`).
    /// - Returns: Calibrated sRGB `NSColor`.
    /// - Throws: Never.
    /// - Example: `DesignColors.srgb(0x00, 0x66, 0xCC)`
    public static func srgb(_ r: Int, _ g: Int, _ b: Int, alpha: CGFloat = 1.0) -> NSColor {
        NSColor(
            srgbRed: CGFloat(r) / 255.0,
            green: CGFloat(g) / 255.0,
            blue: CGFloat(b) / 255.0,
            alpha: alpha
        )
    }
}

/// Border radius tokens matching the strict `DESIGN.md` radii grammar.
///
/// Never mix arbitrary intermediate radii (`6px`, `7px`, `10px`); use only this scale.
public enum DesignRadius {
    /// `0px` — full-bleed product tiles and edge-to-edge navigation bands.
    public static let none: CGFloat = 0.0
    /// `5px` — small inline chips and color swatches.
    public static let xs: CGFloat = 5.0
    /// `8px` — dark utility buttons (`button-dark-utility`) and inline card imagery.
    public static let sm: CGFloat = 8.0
    /// `11px` — white Pearl capsule secondary buttons (`button-pearl-capsule`).
    public static let md: CGFloat = 11.0
    /// `18px` — store utility cards (`store-utility-card`) and modal content cards.
    public static let lg: CGFloat = 18.0
    /// Full capsule radius (`9999px` conceptually; resolved to `height / 2`).
    public static let pill: CGFloat = 9999.0
    /// Full circle radius (`50%` for circular control chips).
    public static let full: CGFloat = 9999.0

    /// Resolves the exact capsule corner radius (`height * 0.5`) for a pill-shaped surface.
    ///
    /// - Parameters:
    ///   - height: Surface height in points.
    /// - Returns: Half of `height` clamped to `>= 0`.
    /// - Throws: Never.
    /// - Example: `let r = DesignRadius.pillRadius(forHeight: 34)`
    public static func pillRadius(forHeight height: CGFloat) -> CGFloat {
        max(0.0, height * 0.5)
    }
}

/// Spacing rhythm tokens from `DESIGN.md` anchored on the 8px structural grid.
public enum DesignSpacing {
    /// `4px` — tight typographic adjustments.
    public static let xxs: CGFloat = 4.0
    /// `8px` — base spacing unit.
    public static let xs: CGFloat = 8.0
    /// `12px` — control gaps and compact padding.
    public static let sm: CGFloat = 12.0
    /// `17px` — body reading rhythm constant.
    public static let md: CGFloat = 17.0
    /// `24px` — standard `store-utility-card` padding and grid gutter.
    public static let lg: CGFloat = 24.0
    /// `32px` — horizontal bar margins and generous gutters.
    public static let xl: CGFloat = 32.0
    /// `48px` — compact tile vertical padding.
    public static let xxl: CGFloat = 48.0
    /// `80px` — full-bleed product tile vertical pedestal padding.
    public static let section: CGFloat = 80.0
}

/// The single system drop-shadow permitted by `DESIGN.md` (`rgba(0, 0, 0, 0.22) 3px 5px 30px`).
///
/// Applied exclusively to photographic product imagery resting on a surface (screenshots in the
/// Editor, stitched previews in the Stitcher, and the app icon render in About/Update) — never
/// to cards, buttons, toolbars, or text.
public enum DesignShadow {
    /// Product shadow opacity (`0.22`).
    public static let productOpacity: Float = 0.22
    /// Product shadow horizontal offset (`3px`).
    public static let productOffsetX: CGFloat = 3.0
    /// Product shadow vertical downward offset (`5px`).
    public static let productOffsetY: CGFloat = 5.0
    /// Product shadow blur radius (`30px`, CoreGraphics/CALayer radius `15pt` -> ~30px CSS spread).
    public static let productBlurRadius: CGFloat = 15.0

    /// Applies the signature product-render drop-shadow onto a `CALayer`.
    ///
    /// - Parameters:
    ///   - layer: Target layer hosting photographic/product imagery.
    ///   - isFlipped: Whether the layer uses top-left flipped coordinates.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `DesignShadow.applyProductShadow(to: layer, isFlipped: true)`
    public static func applyProductShadow(to layer: CALayer, isFlipped: Bool) {
        layer.masksToBounds = false
        layer.shadowColor = DesignColors.surfaceBlack.cgColor
        layer.shadowOpacity = productOpacity
        layer.shadowRadius = productBlurRadius
        layer.shadowOffset = NSSize(
            width: productOffsetX,
            height: isFlipped ? productOffsetY : -productOffsetY
        )
    }

    /// Configures the signature product-render drop-shadow inside an active `CGContext`.
    ///
    /// - Parameters:
    ///   - ctx: Active CoreGraphics drawing context (caller should wrap in `saveGState`/`restoreGState`).
    ///   - isFlipped: `true` when drawing inside a flipped `NSView` (`y` increases downward).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `DesignShadow.applyProductShadow(in: ctx, isFlipped: true)`
    public static func applyProductShadow(in ctx: CGContext, isFlipped: Bool) {
        let color = NSColor(srgbRed: 0, green: 0, blue: 0, alpha: CGFloat(productOpacity)).cgColor
        let offset = CGSize(
            width: productOffsetX,
            height: isFlipped ? productOffsetY : -productOffsetY
        )
        ctx.setShadow(offset: offset, blur: 30.0, color: color)
    }
}

/// Complete typographic scale from `DESIGN.md` using Apple's SF Pro Display / SF Pro Text
/// and the strict `300 / 400 / 600 / 700` weight ladder (weight `500` / `.medium` is absent).
public enum DesignTextStyle: Sendable {
    /// `56px` / weight `600` / line-height `1.07` / tracking `-0.28px`.
    case heroDisplay
    /// `40px` / weight `600` / line-height `1.10` / tracking `0px`.
    case displayLg
    /// `34px` / weight `600` / line-height `1.47` / tracking `-0.374px`.
    case displayMd
    /// `28px` / weight `400` / line-height `1.14` / tracking `+0.196px`.
    case lead
    /// `24px` / weight `300` / line-height `1.50` / tracking `0px`.
    case leadAiry
    /// `21px` / weight `600` / line-height `1.19` / tracking `+0.231px`.
    case tagline
    /// `17px` / weight `600` / line-height `1.24` / tracking `-0.374px`.
    case bodyStrong
    /// `17px` / weight `400` / line-height `1.47` / tracking `-0.374px`.
    case body
    /// `17px` / weight `400` / line-height `2.41` / tracking `0px`.
    case denseLink
    /// `14px` / weight `400` / line-height `1.43` / tracking `-0.224px`.
    case caption
    /// `14px` / weight `600` / line-height `1.29` / tracking `-0.224px`.
    case captionStrong
    /// `18px` / weight `300` / line-height `1.00` / tracking `0px`.
    case buttonLarge
    /// `14px` / weight `400` / line-height `1.29` / tracking `-0.224px`.
    case buttonUtility
    /// `12px` / weight `400` / line-height `1.00` / tracking `-0.12px`.
    case finePrint
    /// `10px` / weight `400` / line-height `1.30` / tracking `-0.08px`.
    case microLegal
    /// `12px` / weight `400` / line-height `1.00` / tracking `-0.12px`.
    case navLink
    /// `12px` / weight `600` / line-height `1.00` / tracking `-0.12px` (emphasized compact nav/tab caption).
    case navLinkStrong

    /// Point size specified by `DESIGN.md`.
    ///
    /// - Parameters: None.
    /// - Returns: Font size in points.
    /// - Throws: Never.
    /// - Example: `DesignTextStyle.body.fontSize` -> `17.0`
    public var fontSize: CGFloat {
        switch self {
        case .heroDisplay: return 56.0
        case .displayLg: return 40.0
        case .displayMd: return 34.0
        case .lead: return 28.0
        case .leadAiry: return 24.0
        case .tagline: return 21.0
        case .bodyStrong, .body, .denseLink: return 17.0
        case .caption, .captionStrong, .buttonUtility: return 14.0
        case .buttonLarge: return 18.0
        case .finePrint, .navLink, .navLinkStrong: return 12.0
        case .microLegal: return 10.0
        }
    }

    /// Strict Apple weight ladder (`300 .light`, `400 .regular`, `600 .semibold`, `700 .bold`; never `.medium`).
    ///
    /// - Parameters: None.
    /// - Returns: `NSFont.Weight` matching `DESIGN.md`.
    /// - Throws: Never.
    /// - Example: `DesignTextStyle.displayMd.weight` -> `.semibold`
    public var weight: NSFont.Weight {
        switch self {
        case .leadAiry, .buttonLarge:
            return .light
        case .lead, .body, .denseLink, .caption, .buttonUtility, .finePrint, .microLegal, .navLink:
            return .regular
        case .heroDisplay, .displayLg, .displayMd, .tagline, .bodyStrong, .captionStrong, .navLinkStrong:
            return .semibold
        }
    }

    /// Line-height multiplier from `DESIGN.md`.
    ///
    /// - Parameters: None.
    /// - Returns: Line-height ratio relative to `fontSize`.
    /// - Throws: Never.
    /// - Example: `DesignTextStyle.body.lineHeightMultiple` -> `1.47`
    public var lineHeightMultiple: CGFloat {
        switch self {
        case .heroDisplay: return 1.07
        case .displayLg: return 1.10
        case .displayMd: return 1.47
        case .lead: return 1.14
        case .leadAiry: return 1.50
        case .tagline: return 1.19
        case .bodyStrong: return 1.24
        case .body: return 1.47
        case .denseLink: return 2.41
        case .caption: return 1.43
        case .captionStrong: return 1.29
        case .buttonLarge: return 1.00
        case .buttonUtility: return 1.29
        case .finePrint, .navLink, .navLinkStrong: return 1.00
        case .microLegal: return 1.30
        }
    }

    /// Letter-spacing (kerning) in points from `DESIGN.md` for signature "Apple tight" cadence.
    ///
    /// - Parameters: None.
    /// - Returns: Horizontal kern adjustment in points.
    /// - Throws: Never.
    /// - Example: `DesignTextStyle.body.letterSpacing` -> `-0.374`
    public var letterSpacing: CGFloat {
        switch self {
        case .heroDisplay: return -0.28
        case .displayLg, .leadAiry, .denseLink, .buttonLarge: return 0.0
        case .displayMd, .bodyStrong, .body: return -0.374
        case .lead: return 0.196
        case .tagline: return 0.231
        case .caption, .captionStrong, .buttonUtility: return -0.224
        case .finePrint, .navLink, .navLinkStrong: return -0.12
        case .microLegal: return -0.08
        }
    }

    /// Resolves the macOS SF Pro (`systemFont` or `monospacedDigitSystemFont`) instance for this token.
    ///
    /// - Parameters:
    ///   - tabularDigits: Uses tabular numerals when `true` for numeric readouts, versions, and dimensions.
    ///   - monospaced: Uses SF Mono when `true` for HEX/RGB and keyboard shortcut badges.
    /// - Returns: Configured `NSFont`.
    /// - Throws: Never.
    /// - Example: `let f = DesignTextStyle.caption.font(tabularDigits: true)`
    public func font(tabularDigits: Bool = false, monospaced: Bool = false) -> NSFont {
        if monospaced {
            return NSFont.monospacedSystemFont(ofSize: fontSize, weight: weight)
        }
        if tabularDigits {
            return NSFont.monospacedDigitSystemFont(ofSize: fontSize, weight: weight)
        }
        return NSFont.systemFont(ofSize: fontSize, weight: weight)
    }

    /// Builds an `NSAttributedString` dictionary applying font, foreground color, tracking, and paragraph line-height.
    ///
    /// - Parameters:
    ///   - color: Foreground `NSColor` from `DesignColors`.
    ///   - alignment: Text alignment (defaults to `.left`).
    ///   - lineBreakMode: Truncation or wrapping behavior (defaults to `.byTruncatingTail`).
    ///   - tabularDigits: Enables monospaced digits when `true`.
    ///   - monospaced: Uses SF Mono when `true`.
    ///   - underline: Applies single underline when `true`.
    /// - Returns: Dictionary of `NSAttributedString.Key` attributes.
    /// - Throws: Never.
    /// - Example: `let attrs = DesignTextStyle.body.attributes(color: DesignColors.ink)`
    public func attributes(
        color: NSColor,
        alignment: NSTextAlignment = .left,
        lineBreakMode: NSLineBreakMode = .byTruncatingTail,
        tabularDigits: Bool = false,
        monospaced: Bool = false,
        underline: Bool = false
    ) -> [NSAttributedString.Key: Any] {
        let paragraph = NSMutableParagraphStyle()
        paragraph.alignment = alignment
        paragraph.lineBreakMode = lineBreakMode
        let targetLineHeight = (fontSize * lineHeightMultiple).rounded()
        if lineHeightMultiple > 1.05 {
            paragraph.minimumLineHeight = targetLineHeight
            paragraph.maximumLineHeight = targetLineHeight
        }

        var attrs: [NSAttributedString.Key: Any] = [
            .font: font(tabularDigits: tabularDigits, monospaced: monospaced),
            .foregroundColor: color,
            .paragraphStyle: paragraph,
        ]
        if abs(letterSpacing) > 0.001 && !monospaced {
            attrs[.kern] = letterSpacing
        }
        if underline {
            attrs[.underlineStyle] = NSUnderlineStyle.single.rawValue
        }
        return attrs
    }

    /// Creates a styled `NSAttributedString` for `text` using this typographic token.
    ///
    /// - Parameters:
    ///   - text: Display text.
    ///   - color: Foreground `NSColor`.
    ///   - alignment: Text alignment.
    ///   - lineBreakMode: Wrapping or truncation mode.
    ///   - tabularDigits: Enables tabular figures when `true`.
    ///   - monospaced: Uses monospace font when `true`.
    ///   - underline: Underlines text when `true`.
    /// - Returns: Styled `NSAttributedString`.
    /// - Throws: Never.
    /// - Example: `label.attributedStringValue = DesignTextStyle.displayMd.attributed("RiftShot", color: DesignColors.ink)`
    public func attributed(
        _ text: String,
        color: NSColor,
        alignment: NSTextAlignment = .left,
        lineBreakMode: NSLineBreakMode = .byTruncatingTail,
        tabularDigits: Bool = false,
        monospaced: Bool = false,
        underline: Bool = false
    ) -> NSAttributedString {
        NSAttributedString(
            string: text,
            attributes: attributes(
                color: color,
                alignment: alignment,
                lineBreakMode: lineBreakMode,
                tabularDigits: tabularDigits,
                monospaced: monospaced,
                underline: underline
            )
        )
    }
}

/// Shared window chrome helper enforcing `DESIGN.md`'s daytime gallery appearance and surface color.
@MainActor
public enum DesignWindow {
    /// Configures a standalone `NSWindow` with the daytime Aqua appearance and specified surface background.
    ///
    /// - Parameters:
    ///   - window: Target `NSWindow`.
    ///   - backgroundColor: Surface canvas color (defaults to `DesignColors.canvasParchment`).
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `DesignWindow.configure(win, backgroundColor: DesignColors.canvasParchment)`
    public static func configure(_ window: NSWindow, backgroundColor: NSColor = DesignColors.canvasParchment) {
        window.appearance = NSAppearance(named: .aqua)
        window.backgroundColor = backgroundColor
        window.titlebarAppearsTransparent = false
    }
}
