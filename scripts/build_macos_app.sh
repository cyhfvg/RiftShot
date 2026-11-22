#!/usr/bin/env bash
set -Eeuo pipefail

readonly SCRIPT_NAME="$(basename "$0")"
readonly SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
readonly PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd -P)"
readonly BIN_NAME="RiftShot"
readonly BUNDLE_DIR="${PROJECT_ROOT}/dist/${BIN_NAME}.app"

# Prints usage help for packaging the macOS .app bundle from the single-file RiftShot binary.
# Arguments: none.
# Returns: 0.
# Errors/Exceptions: none.
# Example: scripts/build_macos_app.sh --help
usage() {
    cat <<EOF
Usage: ${SCRIPT_NAME} [OPTIONS]

Build the single-file ${BIN_NAME} release binary on macOS and package an optional
dist/${BIN_NAME}.app bundle with Screen Recording usage metadata.

Options:
  --debug      Package from target/debug/${BIN_NAME} instead of release.
  -h, --help   Print this help message.
EOF
}

# Entry point for building and bundling RiftShot.app on macOS.
# Arguments: CLI flags (--debug, --help).
# Returns: 0 on success, non-zero on build/copy failure.
# Errors/Exceptions: exits immediately on failed commands via set -Eeuo pipefail.
# Example: scripts/build_macos_app.sh
main() {
    local profile="release"
    while [[ "$#" -gt 0 ]]; do
        case "$1" in
            --debug)
                profile="debug"
                shift
                ;;
            -h | --help)
                usage
                exit 0
                ;;
            *)
                printf "[build_macos_app] error: unknown argument '%s'\n" "$1" >&2
                exit 1
                ;;
        esac
    done

    if [[ "${profile}" == "release" ]]; then
        "${SCRIPT_DIR}/local_build.sh" --release
    else
        "${SCRIPT_DIR}/local_build.sh"
    fi

    local target_dir="${CARGO_TARGET_DIR:-${PROJECT_ROOT}/target}"
    local bin_path="${target_dir}/${profile}/${BIN_NAME}"
    [[ -x "${bin_path}" ]] || {
        printf "[build_macos_app] error: missing binary at %s\n" "${bin_path}" >&2
        exit 1
    }

    rm -rf "${BUNDLE_DIR}"
    mkdir -p "${BUNDLE_DIR}/Contents/MacOS" "${BUNDLE_DIR}/Contents/Resources"
    cp "${bin_path}" "${BUNDLE_DIR}/Contents/MacOS/${BIN_NAME}"

    cat <<'PLIST' > "${BUNDLE_DIR}/Contents/Info.plist"
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
    <key>CFBundleDevelopmentRegion</key>
    <string>en</string>
    <key>CFBundleExecutable</key>
    <string>RiftShot</string>
    <key>CFBundleIdentifier</key>
    <string>dev.csan.riftshot</string>
    <key>CFBundleInfoDictionaryVersion</key>
    <string>6.0</string>
    <key>CFBundleName</key>
    <string>RiftShot</string>
    <key>CFBundlePackageType</key>
    <string>APPL</string>
    <key>CFBundleShortVersionString</key>
    <string>0.1.0</string>
    <key>CFBundleVersion</key>
    <string>1</string>
    <key>LSMinimumSystemVersion</key>
    <string>14.0</string>
    <key>LSUIElement</key>
    <true/>
    <key>NSHighResolutionCapable</key>
    <true/>
    <key>NSScreenCaptureUsageDescription</key>
    <string>RiftShot requires Screen Recording access to capture rectangular screen regions for annotation and stitching.</string>
</dict>
</plist>
PLIST

    printf "[build_macos_app] packaged %s\n" "${BUNDLE_DIR}"
}

main "$@"
