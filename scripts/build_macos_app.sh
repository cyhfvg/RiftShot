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
    # Dereference symlinks (e.g. mbx-managed target/release/RiftShot) into a real standalone binary inside the bundle.
    cp -L "${bin_path}" "${BUNDLE_DIR}/Contents/MacOS/${BIN_NAME}"
    cp "${PROJECT_ROOT}/macos/RiftShotMac/Info.plist" "${BUNDLE_DIR}/Contents/Info.plist"

    # Keep Info.plist CFBundleShortVersionString synchronized with Cargo.toml workspace version.
    local pkg_ver
    pkg_ver="$(awk -F'"' '/^version = "/ { print $2; exit }' "${PROJECT_ROOT}/Cargo.toml")"
    if [[ -n "${pkg_ver}" ]] && command -v /usr/libexec/PlistBuddy >/dev/null 2>&1; then
        /usr/libexec/PlistBuddy -c "Set :CFBundleShortVersionString ${pkg_ver}" "${BUNDLE_DIR}/Contents/Info.plist"
    fi

    if [[ -f "${PROJECT_ROOT}/resources/macOS/AppIcon.icns" ]]; then
        cp "${PROJECT_ROOT}/resources/macOS/AppIcon.icns" "${BUNDLE_DIR}/Contents/Resources/AppIcon.icns"
    fi

    if command -v codesign >/dev/null 2>&1; then
        local sign_identity="${RIFTSHOT_CODESIGN_IDENTITY:--}"
        if [[ "${sign_identity}" == "-" ]]; then
            # Pin the Designated Requirement to the bundle identifier rather than a volatile cdhash so
            # macOS TCC Screen Recording permissions survive subsequent in-place updates.
            codesign --force --deep --sign - --identifier "dev.csan.riftshot" \
                -r='designated => identifier "dev.csan.riftshot"' \
                "${BUNDLE_DIR}"
        else
            codesign --force --deep --options runtime --sign "${sign_identity}" \
                --identifier "dev.csan.riftshot" "${BUNDLE_DIR}"
        fi
        codesign --verify --deep --strict "${BUNDLE_DIR}"
    fi

    printf "[build_macos_app] packaged %s\n" "${BUNDLE_DIR}"
}

main "$@"
