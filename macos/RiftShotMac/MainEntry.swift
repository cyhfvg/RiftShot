import Foundation

/// Standalone executable entry point used only when compiling `RiftShotMac` directly with `swiftc`
/// (excluded when statically linked into the unified Cargo `RiftShot` binary).
///
/// - Parameters: None.
/// - Returns: Never returns until the AppKit run loop exits.
/// - Throws: Never.
/// - Example: Built via `scripts/build_macos_app.sh`.
@main
enum RiftShotMacStandaloneMain {
    static func main() {
        exit(riftshotMacRunApp())
    }
}
