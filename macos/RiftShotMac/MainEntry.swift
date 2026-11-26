import Foundation

/// Standalone executable entry point used only when compiling `RiftShotMac` directly with `swiftc`
/// (excluded when statically linked into the unified Cargo `RiftShot` binary).
@main
enum RiftShotMacStandaloneMain {
    /// Starts the standalone `AppKit` menu-bar runtime and terminates with its exit code.
    ///
    /// - Parameters: None.
    /// - Returns: Never returns until the `AppKit` run loop terminates.
    /// - Throws: Never.
    /// - Example: Invoked automatically by Swift runtime when launched standalone.
    static func main() {
        exit(riftshotMacRunApp())
    }
}
