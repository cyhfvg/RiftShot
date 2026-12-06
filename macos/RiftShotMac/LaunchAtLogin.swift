import Foundation
import ServiceManagement

/// Launch-at-login controller backed by `SMAppService.mainApp`.
enum LaunchAtLogin {
    /// Whether RiftShot is currently registered to launch at login.
    static var isEnabled: Bool {
        SMAppService.mainApp.status == .enabled
    }

    /// Enables or disables launch at login.
    ///
    /// - Parameters:
    ///   - enabled: Desired registration state.
    /// - Returns: None.
    /// - Throws: `SMAppService` registration errors.
    /// - Example: `try LaunchAtLogin.set(true)`
    static func set(_ enabled: Bool) throws {
        if enabled {
            try SMAppService.mainApp.register()
        } else {
            try SMAppService.mainApp.unregister()
        }
    }
}
