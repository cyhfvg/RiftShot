import AppKit
import ApplicationServices
import Carbon
import Foundation

extension RiftShotAppDelegate {
    /// Installs the Carbon hotkey event handler once for the application lifetime.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `installCarbonEventHandlerIfNeeded()`
    func installCarbonEventHandlerIfNeeded() {
        guard eventHandlerRef == nil else { return }
        var eventSpec = EventTypeSpec(
            eventClass: OSType(kEventClassKeyboard),
            eventKind: UInt32(kEventHotKeyPressed)
        )
        let selfPtr = Unmanaged.passUnretained(self).toOpaque()
        _ = InstallEventHandler(
            GetApplicationEventTarget(),
            carbonHotKeyHandler,
            1,
            &eventSpec,
            selfPtr,
            &eventHandlerRef
        )
    }

    /// Unregisters all currently active Carbon global hotkeys.
    ///
    /// - Parameters: None.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `unregisterGlobalHotKeys()`
    func unregisterGlobalHotKeys() {
        for ref in hotKeyRefs {
            UnregisterEventHotKey(ref)
        }
        hotKeyRefs.removeAll()
    }

    /// Registers global hotkeys from `AppStateManager.shared.snapshot`, replacing any prior registrations.
    ///
    /// - Parameters:
    ///   - showConflictAlert: Whether to display a modal warning if another process holds a shortcut.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: `registerGlobalHotKeys(showConflictAlert: true)`
    func registerGlobalHotKeys(showConflictAlert: Bool) {
        unregisterGlobalHotKeys()
        guard eventHandlerRef != nil else { return }

        let sig: OSType = 0x5246_5348 // 'RFSH'
        let resolved = AppStateManager.shared.snapshot.resolved
        let specs: [(GlobalHotKeyID, String)] = [
            (.captureArea, "capture_area"),
            (.captureToStitch, "capture_to_stitch"),
            (.repeatLastRegion, "repeat_last_region"),
            (.windowPick, "window_pick"),
            (.scrollCapture, "scroll_capture"),
            (.quickPin, "quick_pin"),
            (.pasteClipboardPin, "paste_clipboard_pin"),
        ]

        var conflicts: [String] = []
        for (hkID, key) in specs {
            guard let binding = resolved[key] else { continue }
            var ref: EventHotKeyRef?
            let idStruct = EventHotKeyID(signature: sig, id: hkID.rawValue)
            let status = RegisterEventHotKey(
                binding.carbon_keycode,
                binding.carbon_modifiers,
                idStruct,
                GetApplicationEventTarget(),
                0,
                &ref
            )
            if status == noErr, let validRef = ref {
                hotKeyRefs.append(validRef)
            } else {
                conflicts.append(binding.display)
            }
        }

        if showConflictAlert && !conflicts.isEmpty {
            let alert = NSAlert()
            alert.alertStyle = .warning
            alert.icon = AppIcons.applicationIcon()
            alert.messageText = L.tr("hotkey.conflict_title")
            alert.informativeText = L.tr(
                "hotkey.conflict_body",
                ["shortcuts": conflicts.joined(separator: ", ")]
            )
            alert.runModal()
        }
    }

    /// Dispatches a received Carbon global hotkey identifier on the main actor.
    ///
    /// - Parameters:
    ///   - id: Raw `GlobalHotKeyID` value.
    /// - Returns: None.
    /// - Throws: Never.
    /// - Example: Called from `carbonHotKeyHandler`.
    public func handleGlobalHotKey(id: UInt32) {
        switch GlobalHotKeyID(rawValue: id) {
        case .captureArea:
            startCapture(defaultAction: .edit)
        case .captureToStitch:
            startCapture(defaultAction: .addToStitch)
        case .repeatLastRegion:
            repeatLastRegionCapture()
        case .windowPick:
            startCapture(defaultAction: .edit, pickMode: .window)
        case .scrollCapture:
            startScrollCapture()
        case .quickPin:
            quickPinCapture()
        case .pasteClipboardPin:
            pasteClipboardPin()
        case nil:
            break
        }
    }
}
