import AppKit
import Foundation

/// Local screenshot history backed by `riftshot-core`.
@MainActor
enum HistoryStore {
    struct Entry: Decodable {
        let name: String
        let path: String
    }

    /// Writes `image` on a background queue when local history is enabled.
    ///
    /// - Parameters:
    ///   - image: Final exported screenshot. Raw captures that still need redaction must not be passed.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `HistoryStore.recordIfEnabled(exported)`
    static func recordIfEnabled(_ image: CoreImageData) {
        guard AppStateManager.shared.snapshot.settings.history_enabled else { return }
        DispatchQueue.global(qos: .utility).async {
            image.rgba.withUnsafeBytes { raw in
                guard let base = raw.baseAddress?.assumingMemoryBound(to: UInt8.self) else { return }
                let result = riftshot_history_record_rgba(base, raw.count, image.width, image.height)
                riftshot_free_result(result)
            }
        }
    }

    /// Returns the newest saved screenshots, up to 20.
    ///
    /// - Parameters: None.
    /// - Returns: History entries, newest first.
    /// - Throws: Never.
    /// - Example: `let items = HistoryStore.entries()`
    static func entries() -> [Entry] {
        guard let data = try? CoreBridge.consumeResult(riftshot_history_list_json()) else {
            return []
        }
        return (try? JSONDecoder().decode([Entry].self, from: data)) ?? []
    }

    /// Builds a menu of saved screenshots. `representedObject` is the file path.
    ///
    /// - Parameters:
    ///   - target: Menu item target.
    ///   - action: Selector that opens the chosen file.
    /// - Returns: A menu with one item per screenshot, or a disabled empty item.
    /// - Throws: Never.
    /// - Example: `HistoryStore.submenu(target: self, action: #selector(openHistoryItem(_:)))`
    static func submenu(target: AnyObject, action: Selector) -> NSMenu {
        let menu = NSMenu()
        populate(menu: menu, target: target, action: action)
        return menu
    }

    /// Replaces all items in `menu` with the latest saved screenshots and history management controls.
    ///
    /// - Parameters:
    ///   - menu: Target `NSMenu` to refresh in place.
    ///   - target: Menu item target.
    ///   - action: Selector that opens the chosen file.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `HistoryStore.populate(menu: menu, target: self, action: #selector(openHistoryItem(_:)))`
    static func populate(menu: NSMenu, target: AnyObject, action: Selector) {
        menu.removeAllItems()
        let items = entries()
        if items.isEmpty {
            let empty = NSMenuItem(title: L.tr("menu.history_empty"), action: nil, keyEquivalent: "")
            empty.isEnabled = false
            menu.addItem(empty)
        } else {
            for entry in items {
                let item = NSMenuItem(title: entry.name, action: action, keyEquivalent: "")
                item.target = target
                item.representedObject = entry.path
                menu.addItem(item)
            }
        }
        menu.addItem(.separator())
        let openItem = NSMenuItem(
            title: L.tr("menu.history_open_folder"),
            action: #selector(RiftShotAppDelegate.openHistoryFolder(_:)),
            keyEquivalent: ""
        )
        openItem.target = target
        menu.addItem(openItem)
        let clearItem = NSMenuItem(
            title: L.tr("menu.history_clear"),
            action: #selector(RiftShotAppDelegate.clearScreenshotHistory(_:)),
            keyEquivalent: ""
        )
        clearItem.target = target
        menu.addItem(clearItem)
        let toggle = NSMenuItem(
            title: L.tr("menu.history_enabled"),
            action: #selector(RiftShotAppDelegate.toggleHistoryEnabled(_:)),
            keyEquivalent: ""
        )
        toggle.target = target
        toggle.state = AppStateManager.shared.snapshot.settings.history_enabled ? NSControl.StateValue.on : NSControl.StateValue.off
        menu.addItem(toggle)
    }

    /// Loads a history PNG.
    ///
    /// - Parameters:
    ///   - path: Absolute path returned by [`entries`].
    /// - Returns: Decoded image, or `nil` when the file cannot be read.
    /// - Throws: Never.
    /// - Example: `HistoryStore.load(path: entry.path)`
    static func load(path: String) -> CoreImageData? {
        guard let data = try? Data(contentsOf: URL(fileURLWithPath: path)) else { return nil }
        return try? CoreBridge.decode(data: data)
    }
}
