import AppKit
import Foundation

/// Parameter-card construction helpers for `StitchWindowController`.
///
/// Extracted from `StitchPanel.swift` so the configurator card construction stays in one place.
extension StitchWindowController {
    /// Creates a labeled horizontal parameter row inside the Layout & Background `store-utility-card`.
    ///
    /// - Parameters:
    ///   - label: Parameter label field.
    ///   - control: Control view placed to the right of the label.
    /// - Returns: Horizontal `NSStackView`.
    /// - Throws: Never.
    /// - Example: `makeParamRow(gapLabel, gapField)`
    func makeParamRow(_ label: NSTextField, _ control: NSView) -> NSStackView {
        label.translatesAutoresizingMaskIntoConstraints = false
        label.widthAnchor.constraint(equalToConstant: 96).isActive = true
        control.translatesAutoresizingMaskIntoConstraints = false
        control.widthAnchor.constraint(equalToConstant: 196).isActive = true
        let row = NSStackView(views: [label, control])
        row.orientation = .horizontal
        row.alignment = .centerY
        row.spacing = 6
        return row
    }

    /// Builds the current `StitchConfigDTO` from UI controls.
    ///
    /// - Parameters: None.
    /// - Returns: Current `StitchConfigDTO` ready for `CoreBridge`.
    /// - Throws: Never.
    /// - Example: `let cfg = currentConfig()`
    func currentConfig() -> StitchConfigDTO {
        let direction = directionDropdown.selectedIndex == 1 ? "horizontal" : "vertical"
        let alignment: String
        switch alignmentDropdown.selectedIndex {
        case 0: alignment = "start"
        case 2: alignment = "end"
        default: alignment = "center"
        }
        let resize: ResizeStrategyDTO
        switch resizeDropdown.selectedIndex {
        case 1: resize = ResizeStrategyDTO(mode: "match_max", target: nil)
        case 2: resize = ResizeStrategyDTO(mode: "match_min", target: nil)
        case 3: resize = ResizeStrategyDTO(mode: "match_first", target: nil)
        default: resize = ResizeStrategyDTO(mode: "none", target: nil)
        }
        let gap = UInt32(min(512, max(0, Int(gapField.textField.stringValue) ?? 0)))
        let padding = UInt32(min(512, max(0, Int(paddingField.textField.stringValue) ?? 0)))
        let bg: RgbaColorDTO
        switch bgDropdown.selectedIndex {
        case 1: bg = RgbaColorDTO.from(nsColor: DesignColors.surfaceTile1)
        case 2: bg = RgbaColorDTO.from(nsColor: DesignColors.surfaceBlack.withAlphaComponent(0.0))
        case 3: bg = RgbaColorDTO.from(nsColor: customBgWell.color)
        default: bg = RgbaColorDTO.from(nsColor: DesignColors.canvas)
        }
        let limits = StitchLimitsDTO(
            max_width: 16_384,
            max_height: 16_384,
            max_pixels: 64_000_000,
            max_bytes: 256 * 1024 * 1024
        )
        return StitchConfigDTO(
            direction: direction,
            alignment: alignment,
            gap: gap,
            padding: padding,
            background: bg,
            resize_strategy: resize,
            limits: limits,
            overlap_mode: direction == "vertical" && overlapDropdown.selectedIndex == 1 ? "auto" : "off"
        )
    }

    /// Disables Auto trim while Direction is Horizontal and restores the control for Vertical.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `syncOverlapControlAvailability()`
    func syncOverlapControlAvailability() {
        let vertical = directionDropdown.selectedIndex != 1
        if !vertical {
            overlapDropdown.select(index: 0)
        }
        overlapDropdown.isEnabled = vertical
    }
}
