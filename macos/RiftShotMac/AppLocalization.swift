import AppKit
import Carbon
import Foundation

/// Notification posted on the main actor whenever active language (`i18n`) or shortcut settings change.
public extension Notification.Name {
    static let riftShotSettingsChanged = Notification.Name("dev.csan.riftshot.settingsChanged")
}

/// DTO matching `LocaleDescriptor` returned by `riftshot_i18n_locales_json`.
public struct LocaleDescriptorDTO: Codable, Sendable, Equatable {
    public let code: String
    public let native_name: String
    public let english_name: String
}

/// DTO matching `TranslationBundle` returned by `riftshot_i18n_bundle_json`.
public struct TranslationBundleDTO: Codable, Sendable {
    public let code: String
    public let native_name: String
    public let english_name: String
    public let strings: [String: String]
}

/// DTO matching `AboutMetadata` returned by `riftshot_about_metadata_json`.
public struct AboutMetadataDTO: Codable, Sendable {
    public let name: String
    public let version: String
    public let slogan: String
    public let author: String
    public let repository: String
}

/// DTO matching `ShortcutModifiers` in `riftshot-core`.
public struct ShortcutModifiersDTO: Codable, Sendable, Equatable {
    public var ctrl: Bool
    public var alt: Bool
    public var shift: Bool
    public var meta: Bool
}

/// DTO matching `KeyCombo` in `riftshot-core`.
public struct KeyComboDTO: Codable, Sendable, Equatable {
    public var modifiers: ShortcutModifiersDTO
    public var key: String
}

/// DTO matching `AppSettings` in `riftshot-core`.
public struct AppSettingsDTO: Codable, Sendable, Equatable {
    public var language: String
    public var copy_quality: OutputQualityMode
    public var save_quality: OutputQualityMode
    public var capture_delay_secs: UInt32
    public var save_directory: String
    public var filename_template: String
    public var history_enabled: Bool
    public var history_limit: UInt32
    public var shortcuts: [String: KeyComboDTO]
    /// Last committed capture rectangle in virtual-desktop logical points, reused by repeat-region capture.
    public var last_region: LogicalRectDTO?
    /// Whether RiftShot registers as a per-user login item after relaunch.
    public var launch_at_login: Bool

    /// Creates an `AppSettingsDTO` with language, quality, freeze delay, and shortcuts.
    ///
    /// - Parameters:
    ///   - language: BCP-47 locale code (defaults to `"en"`).
    ///   - copy_quality: Clipboard copy quality preference (defaults to `.compressed`).
    ///   - save_quality: File save quality preference (defaults to `.original`).
    ///   - capture_delay_secs: Seconds before the desktop freezes (defaults to `3`, clamped `0...30` by core).
    ///   - shortcuts: Shortcut bindings map.
    /// - Returns: Initialized `AppSettingsDTO`.
    /// - Throws: Never.
    /// - Example: `AppSettingsDTO(language: "en", capture_delay_secs: 3, shortcuts: [:])`
    public init(
        language: String = "en",
        copy_quality: OutputQualityMode = .compressed,
        save_quality: OutputQualityMode = .original,
        capture_delay_secs: UInt32 = 3,
        save_directory: String = "",
        filename_template: String = "RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}",
        history_enabled: Bool = false,
        history_limit: UInt32 = 20,
        shortcuts: [String: KeyComboDTO] = [:]
    ) {
        self.language = language
        self.copy_quality = copy_quality
        self.save_quality = save_quality
        self.capture_delay_secs = capture_delay_secs
        self.save_directory = save_directory
        self.filename_template = filename_template
        self.history_enabled = history_enabled
        self.history_limit = history_limit
        self.shortcuts = shortcuts
        self.last_region = nil
        self.launch_at_login = false
    }
}

/// Precomputed native macOS Carbon keybinding and human-readable badge for one shortcut action.
public struct ResolvedMacShortcutDTO: Codable, Sendable, Equatable {
    public let display: String
    public let carbon_modifiers: UInt32
    public let carbon_keycode: UInt32
}

/// Enriched settings payload returned across FFI by `riftshot_settings_*_json`.
public struct MacSettingsSnapshotDTO: Codable, Sendable, Equatable {
    public var settings: AppSettingsDTO
    public var resolved: [String: ResolvedMacShortcutDTO]
}

/// Central main-actor localization (`i18n`) and customizable shortcut state manager backed by `riftshot-core`.
@MainActor
public final class AppStateManager {
    /// Shared singleton coordinator.
    public static let shared = AppStateManager()

    /// All compiled-in locales discovered at build time (`en` first).
    public private(set) var availableLocales: [LocaleDescriptorDTO] = []
    /// Active resolved translation bundle (merged over English fallback).
    public private(set) var bundle: TranslationBundleDTO
    /// Active settings and precomputed Carbon shortcut descriptors.
    public private(set) var snapshot: MacSettingsSnapshotDTO

    /// Initializes localization and shortcut settings from `riftshot-core` (defaulting to `"en"`).
    ///
    /// - Parameters: None.
    /// - Returns: Initialized `AppStateManager`.
    /// - Throws: Never; falls back cleanly to built-in defaults if config loading fails.
    /// - Example: `let mgr = AppStateManager.shared`
    private init() {
        let locales = Self.fetchAvailableLocales()
        self.availableLocales = locales
        let loadedSnap = (try? Self.fetchSettingsSnapshot(defaultOnly: false))
            ?? (try? Self.fetchSettingsSnapshot(defaultOnly: true))
            ?? MacSettingsSnapshotDTO(
                settings: AppSettingsDTO(language: "en", shortcuts: [:]),
                resolved: [:]
            )
        self.snapshot = loadedSnap
        self.bundle = Self.fetchBundle(for: loadedSnap.settings.language)
    }

    /// Returns the currently active locale code (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
    ///
    /// - Parameters: None.
    /// - Returns: Canonical locale code string.
    /// - Throws: Never.
    /// - Example: `let code = AppStateManager.shared.currentLanguage`
    public var currentLanguage: String {
        snapshot.settings.language
    }

    /// Returns the user's preferred clipboard copy quality (defaults to `.compressed`).
    ///
    /// - Parameters: None.
    /// - Returns: Active `OutputQualityMode` for Copy actions.
    /// - Throws: Never.
    /// - Example: `let q = AppStateManager.shared.copyQuality`
    public var copyQuality: OutputQualityMode {
        snapshot.settings.copy_quality
    }

    /// Returns the user's preferred file save quality (defaults to `.original`).
    ///
    /// - Parameters: None.
    /// - Returns: Active `OutputQualityMode` for Save actions.
    /// - Throws: Never.
    /// - Example: `let q = AppStateManager.shared.saveQuality`
    public var saveQuality: OutputQualityMode {
        snapshot.settings.save_quality
    }

    /// Returns whether the macOS `⌥ Option` modifier key is currently held down.
    ///
    /// - Parameters: None.
    /// - Returns: `true` when `NSEvent.modifierFlags` contains `.option`.
    /// - Throws: Never.
    /// - Example: `let invert = AppStateManager.isOptionOverridePressed()`
    public static func isOptionOverridePressed() -> Bool {
        NSEvent.modifierFlags.contains(.option)
    }

    /// Resolves the effective clipboard copy quality, inverting the default when `optionOverride` is `true`.
    ///
    /// - Parameters:
    ///   - optionOverride: `true` when the user held `⌥` during click activation.
    /// - Returns: Effective `OutputQualityMode`.
    /// - Throws: Never.
    /// - Example: `let q = AppStateManager.shared.effectiveCopyQuality(optionOverride: true)`
    public func effectiveCopyQuality(optionOverride: Bool = false) -> OutputQualityMode {
        optionOverride ? copyQuality.toggled : copyQuality
    }

    /// Resolves the effective file save quality, inverting the default when `optionOverride` is `true`.
    ///
    /// - Parameters:
    ///   - optionOverride: `true` when the user held `⌥` during click activation.
    /// - Returns: Effective `OutputQualityMode`.
    /// - Throws: Never.
    /// - Example: `let q = AppStateManager.shared.effectiveSaveQuality(optionOverride: false)`
    public func effectiveSaveQuality(optionOverride: Bool = false) -> OutputQualityMode {
        optionOverride ? saveQuality.toggled : saveQuality
    }

    /// Returns the concise localized label (`"Compressed"` / `"Original"`, etc.) for `quality`.
    ///
    /// - Parameters:
    ///   - quality: Output quality variant.
    /// - Returns: Localized short mode label.
    /// - Throws: Never.
    /// - Example: `AppStateManager.shared.qualityShortLabel(.compressed)`
    public func qualityShortLabel(_ quality: OutputQualityMode) -> String {
        tr(quality == .compressed ? "quality.short.compressed" : "quality.short.original")
    }

    /// Builds the localized hover tooltip for Copy buttons reflecting active preference and `⌥` override.
    ///
    /// - Parameters: None.
    /// - Returns: Tooltip string.
    /// - Throws: Never.
    /// - Example: `copyBtn.toolTip = AppStateManager.shared.copyTooltipText()`
    public func copyTooltipText() -> String {
        tr(
            "tooltip.copy_quality",
            [
                "mode": qualityShortLabel(copyQuality),
                "mod": "⌥",
                "alt": qualityShortLabel(copyQuality.toggled),
            ]
        )
    }

    /// Builds the localized hover tooltip for Save buttons reflecting active preference and `⌥` override.
    ///
    /// - Parameters: None.
    /// - Returns: Tooltip string.
    /// - Throws: Never.
    /// - Example: `saveBtn.toolTip = AppStateManager.shared.saveTooltipText()`
    public func saveTooltipText() -> String {
        tr(
            "tooltip.save_quality",
            [
                "mode": qualityShortLabel(saveQuality),
                "mod": "⌥",
                "alt": qualityShortLabel(saveQuality.toggled),
            ]
        )
    }

    /// Translates `key` in the active language with automatic English fallback.
    ///
    /// - Parameters:
    ///   - key: Dot-separated translation key.
    /// - Returns: Localized string.
    /// - Throws: Never.
    /// - Example: `let copyText = AppStateManager.shared.tr("overlay.copy")`
    public func tr(_ key: String) -> String {
        bundle.strings[key] ?? key
    }

    /// Translates `key` in the active language and replaces `{placeholder}` tokens with `args`.
    ///
    /// - Parameters:
    ///   - key: Dot-separated translation key.
    ///   - args: Dictionary of placeholder names to replacement strings.
    /// - Returns: Formatted localized string.
    /// - Throws: Never.
    /// - Example: `let title = AppStateManager.shared.tr("overlay.copied_color", ["hex": "#FF0000"])`
    public func tr(_ key: String, _ args: [String: String]) -> String {
        var result = tr(key)
        for (token, value) in args {
            result = result.replacingOccurrences(of: "{\(token)}", with: value)
        }
        return result
    }

    /// Returns the human-readable shortcut badge (e.g. `"⌃⌘A"`) for `actionKey`.
    ///
    /// - Parameters:
    ///   - actionKey: Snake-case shortcut action name (e.g. `"capture_area"`).
    /// - Returns: Formatted shortcut string.
    /// - Throws: Never.
    /// - Example: `let badge = AppStateManager.shared.shortcutDisplay("capture_area")`
    public func shortcutDisplay(_ actionKey: String) -> String {
        snapshot.resolved[actionKey]?.display ?? ""
    }

    /// Tests whether an AppKit `NSEvent` matches the configured shortcut for `actionKey`.
    ///
    /// - Parameters:
    ///   - actionKey: Snake-case shortcut action name (e.g. `"editor_undo"`).
    ///   - event: Incoming key-down `NSEvent`.
    /// - Returns: `true` if the event matches the bound key and modifiers.
    /// - Throws: Never.
    /// - Example: `if AppStateManager.shared.matchesShortcut("editor_undo", event: event) { ... }`
    public func matchesShortcut(_ actionKey: String, event: NSEvent) -> Bool {
        guard let target = snapshot.resolved[actionKey] else { return false }
        let mods = UInt32(event.carbonModifierMask)
        let code = UInt32(event.keyCode)
        if mods == target.carbon_modifiers && code == target.carbon_keycode {
            return true
        }
        // Treat Backspace (0x33) and Forward Delete (0x75) interchangeably when un-modified delete is bound
        if actionKey == "editor_delete" && target.carbon_modifiers == 0 && mods == 0 {
            let isDelTarget = target.carbon_keycode == 0x33 || target.carbon_keycode == 0x75
            let isDelPressed = code == 0x33 || code == 0x75
            if isDelTarget && isDelPressed {
                return true
            }
        }
        return false
    }

    /// Switches the active interface language, persists settings, and notifies all open windows.
    ///
    /// - Parameters:
    ///   - localeCode: Target locale code (e.g. `"en"`, `"zh-CN"`, `"zh-TW"`, `"ja"`).
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if saving fails.
    /// - Example: `try AppStateManager.shared.setLanguage("zh-CN")`
    public func setLanguage(_ localeCode: String) throws {
        var updated = snapshot.settings
        updated.language = localeCode
        try saveAndApply(settings: updated)
    }

    /// Validates, persists, and broadcasts a new `AppSettingsDTO`, refreshing translations and hotkeys.
    ///
    /// - Parameters:
    ///   - settings: Updated settings object.
    /// - Returns: None.
    /// - Throws: `CoreBridgeError` if validation or disk write fails.
    /// - Example: `try AppStateManager.shared.saveAndApply(settings: draft.settings)`
    public func saveAndApply(settings: AppSettingsDTO) throws {
        let cfgJson = try CoreBridge.encodeJSON(settings)
        let savedData = try "macos".withCString { platPtr in
            try cfgJson.withCString { cfgPtr in
                try CoreBridge.consumeResult(riftshot_settings_save_json(platPtr, cfgPtr))
            }
        }
        let newSnapshot = try CoreBridge.decodeJSON(MacSettingsSnapshotDTO.self, from: savedData)
        self.snapshot = newSnapshot
        self.bundle = Self.fetchBundle(for: newSnapshot.settings.language)
        NotificationCenter.default.post(name: .riftShotSettingsChanged, object: nil)
    }

    /// Persists an updated `last_region` rectangle without broadcasting `.riftShotSettingsChanged`.
    ///
    /// Avoids re-registering global Carbon hotkeys or re-rendering open Stitcher queues on every capture.
    ///
    /// - Parameters:
    ///   - region: Newly committed virtual-desktop selection rectangle.
    /// - Returns: None.
    /// - Throws: Never; disk write failures leave the previous persisted state intact.
    /// - Example: `AppStateManager.shared.persistLastRegionSilently(region)`
    public func persistLastRegionSilently(_ region: LogicalRectDTO) {
        if snapshot.settings.last_region == region {
            return
        }
        var updated = snapshot.settings
        updated.last_region = region
        guard let cfgJson = try? CoreBridge.encodeJSON(updated),
              let savedData = try? "macos".withCString({ platPtr in
                  try cfgJson.withCString { cfgPtr in
                      try CoreBridge.consumeResult(riftshot_settings_save_json(platPtr, cfgPtr))
                  }
              }),
              let newSnapshot = try? CoreBridge.decodeJSON(MacSettingsSnapshotDTO.self, from: savedData)
        else {
            return
        }
        self.snapshot = newSnapshot
    }

    /// Returns a fresh default `MacSettingsSnapshotDTO` (`language = "en"`, macOS default shortcuts).
    ///
    /// - Parameters: None.
    /// - Returns: Default settings snapshot.
    /// - Throws: `CoreBridgeError` on unexpected FFI failure.
    /// - Example: `let defaults = try AppStateManager.shared.defaultSnapshot()`
    public func defaultSnapshot() throws -> MacSettingsSnapshotDTO {
        try Self.fetchSettingsSnapshot(defaultOnly: true)
    }

    /// Applies and validates a recorded macOS key press against `draft` without saving to disk yet.
    ///
    /// - Parameters:
    ///   - draft: Current draft settings in the Settings window.
    ///   - actionKey: Snake-case action name (e.g. `"capture_area"`).
    ///   - keyCode: `NSEvent.keyCode` (`kVK_*`).
    ///   - carbonModifiers: Carbon modifier mask.
    /// - Returns: Validated updated `MacSettingsSnapshotDTO`.
    /// - Throws: `CoreBridgeError` containing a localized validation error if invalid or conflicting.
    /// - Example: `let next = try AppStateManager.shared.recordShortcut(draft: d, actionKey: "capture_area", keyCode: 7, carbonModifiers: 0x0900)`
    public func recordShortcut(
        draft: AppSettingsDTO,
        actionKey: String,
        keyCode: UInt16,
        carbonModifiers: UInt16
    ) throws -> MacSettingsSnapshotDTO {
        let cfgJson = try CoreBridge.encodeJSON(draft)
        let data = try cfgJson.withCString { cfgPtr in
            try actionKey.withCString { actPtr in
                try CoreBridge.consumeResult(
                    riftshot_settings_set_shortcut_macos_json(cfgPtr, actPtr, keyCode, carbonModifiers)
                )
            }
        }
        return try CoreBridge.decodeJSON(MacSettingsSnapshotDTO.self, from: data)
    }

    /// Queries localized `AboutMetadataDTO` (`name`, `version`, `slogan`, `author`, `repository`) from `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: Localized 5-field About metadata.
    /// - Throws: Never.
    /// - Example: `let info = AppStateManager.shared.aboutMetadata()`
    public func aboutMetadata() -> AboutMetadataDTO {
        if let data = try? currentLanguage.withCString({ ptr in
            try CoreBridge.consumeResult(riftshot_about_metadata_json(ptr))
        }),
            let dto = try? CoreBridge.decodeJSON(AboutMetadataDTO.self, from: data)
        {
            return dto
        }
        return AboutMetadataDTO(
            name: "RiftShot",
            version: CoreBridge.version(),
            slogan: tr("app.slogan"),
            author: "cSan",
            repository: "https://github.com/cyhfvg/RiftShot"
        )
    }

    /// Fetches all compiled-in locales from `riftshot-core`.
    ///
    /// - Parameters: None.
    /// - Returns: Array of `LocaleDescriptorDTO`.
    /// - Throws: Never.
    /// - Example: `let list = Self.fetchAvailableLocales()`
    private static func fetchAvailableLocales() -> [LocaleDescriptorDTO] {
        guard let data = try? CoreBridge.consumeResult(riftshot_i18n_locales_json()),
              let list = try? CoreBridge.decodeJSON([LocaleDescriptorDTO].self, from: data)
        else {
            return [LocaleDescriptorDTO(code: "en", native_name: "English", english_name: "English")]
        }
        return list
    }

    /// Fetches a resolved `TranslationBundleDTO` for `localeCode` from `riftshot-core`.
    ///
    /// - Parameters:
    ///   - localeCode: Target locale tag.
    /// - Returns: Resolved `TranslationBundleDTO`.
    /// - Throws: Never.
    /// - Example: `let b = Self.fetchBundle(for: "en")`
    private static func fetchBundle(for localeCode: String) -> TranslationBundleDTO {
        if let data = try? localeCode.withCString({ ptr in
            try CoreBridge.consumeResult(riftshot_i18n_bundle_json(ptr))
        }),
            let b = try? CoreBridge.decodeJSON(TranslationBundleDTO.self, from: data)
        {
            return b
        }
        return TranslationBundleDTO(code: "en", native_name: "English", english_name: "English", strings: [:])
    }

    /// Fetches either persisted user settings or built-in defaults from `riftshot-core`.
    ///
    /// - Parameters:
    ///   - defaultOnly: `true` for factory defaults, `false` to load from user disk config.
    /// - Returns: Decoded `MacSettingsSnapshotDTO`.
    /// - Throws: `CoreBridgeError` if decoding fails.
    /// - Example: `let snap = try Self.fetchSettingsSnapshot(defaultOnly: false)`
    private static func fetchSettingsSnapshot(defaultOnly: Bool) throws -> MacSettingsSnapshotDTO {
        let data = try "macos".withCString { platPtr in
            let raw = defaultOnly
                ? riftshot_settings_default_json(platPtr)
                : riftshot_settings_load_json(platPtr)
            return try CoreBridge.consumeResult(raw)
        }
        return try CoreBridge.decodeJSON(MacSettingsSnapshotDTO.self, from: data)
    }
}

/// Concise main-actor shorthand namespace for localized string lookups.
@MainActor
public enum L {
    /// Looks up a localized UI string for `key` (defaulting to English).
    ///
    /// - Parameters:
    ///   - key: Translation key.
    /// - Returns: Localized string.
    /// - Throws: Never.
    /// - Example: `L.tr("menu.quit")`
    public static func tr(_ key: String) -> String {
        AppStateManager.shared.tr(key)
    }

    /// Looks up a localized UI string for `key` and substitutes `{placeholder}` values.
    ///
    /// - Parameters:
    ///   - key: Translation key.
    ///   - args: Placeholder replacement dictionary.
    /// - Returns: Formatted localized string.
    /// - Throws: Never.
    /// - Example: `L.tr("menu.capture_area", ["shortcut": "⌃⌘A"])`
    public static func tr(_ key: String, _ args: [String: String]) -> String {
        AppStateManager.shared.tr(key, args)
    }
}

/// Loads embedded and bundled multi-resolution RiftShot icons on macOS.
@MainActor
public enum AppIcons {
    /// Builds the multi-resolution application icon (`16`–`512` px) from `.app` resources or embedded core PNGs.
    ///
    /// - Parameters: None.
    /// - Returns: Multi-representation `NSImage` for `NSApp.applicationIconImage` and About window.
    /// - Throws: Never.
    /// - Example: `NSApp.applicationIconImage = AppIcons.applicationIcon()`
    public static func applicationIcon() -> NSImage {
        if let bundled = Bundle.main.image(forResource: "AppIcon") {
            return bundled
        }
        let image = NSImage(size: NSSize(width: 256, height: 256))
        let sizes: [(UInt32, CGFloat)] = [
            (16, 16), (32, 16), (32, 32), (64, 32), (128, 128), (256, 128), (256, 256), (512, 256),
        ]
        for (px, pt) in sizes {
            if let data = try? CoreBridge.consumeResult(riftshot_app_icon_png(px)),
               let rep = NSBitmapImageRep(data: data)
            {
                rep.size = NSSize(width: pt, height: pt)
                image.addRepresentation(rep)
            }
        }
        return image
    }

    /// Builds a crisp `18×18` pt (`@1x` + `@2x` Retina) status bar icon from embedded core PNGs.
    ///
    /// - Parameters: None.
    /// - Returns: Non-template `NSImage` sized for `NSStatusBar`.
    /// - Throws: Never.
    /// - Example: `button.image = AppIcons.menuBarIcon()`
    public static func menuBarIcon() -> NSImage {
        let icon = NSImage(size: NSSize(width: 18, height: 18))
        for px: UInt32 in [16, 32] {
            if let data = try? CoreBridge.consumeResult(riftshot_app_icon_png(px)),
               let rep = NSBitmapImageRep(data: data)
            {
                rep.size = NSSize(width: 18, height: 18)
                icon.addRepresentation(rep)
            }
        }
        icon.isTemplate = false
        return icon
    }
}

public extension NSEvent {
    /// Converts `NSEvent.modifierFlags` into a Carbon `RegisterEventHotKey` modifier bitmask.
    ///
    /// - Parameters: None.
    /// - Returns: `UInt16` Carbon modifier flags (`cmdKey`, `shiftKey`, `optionKey`, `controlKey`).
    /// - Throws: Never.
    /// - Example: `let mask = event.carbonModifierMask`
    var carbonModifierMask: UInt16 {
        let flags = modifierFlags.intersection(.deviceIndependentFlagsMask)
        var mask: UInt16 = 0
        if flags.contains(.command) { mask |= UInt16(cmdKey) }
        if flags.contains(.shift) { mask |= UInt16(shiftKey) }
        if flags.contains(.option) { mask |= UInt16(optionKey) }
        if flags.contains(.control) { mask |= UInt16(controlKey) }
        return mask
    }
}
