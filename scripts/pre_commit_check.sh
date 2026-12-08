#!/usr/bin/env bash
set -Eeuo pipefail

readonly SCRIPT_NAME="$(basename "$0")"
readonly SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd -P)"
readonly PROJECT_ROOT="$(cd -- "${SCRIPT_DIR}/.." && pwd -P)"
readonly MANIFEST_PATH="${PROJECT_ROOT}/Cargo.toml"

if [[ -d "${HOME}/.cargo/bin" && ":${PATH}:" != *":${HOME}/.cargo/bin:"* ]]; then
    export PATH="${HOME}/.cargo/bin:${PATH}"
fi

usage() {
    cat <<EOF
Usage: ${SCRIPT_NAME} [OPTIONS]

Run the local checks required before committing changes.

Options:
  --fix      Format Rust sources before running checks.
  -h, --help Print this help message.

Checks:
  bash syntax, protocol labs stay out of workflows, rustfmt, <=1000-line Rust file limit, clippy,
  Windows MSVC clippy cross-check, macOS Swift strict typecheck, tests, and a debug build.
EOF
}

log() {
    printf "[pre_commit] %s\n" "$*"
}

die() {
    printf "[pre_commit] error: %s\n" "$*" >&2
    exit 1
}

on_error() {
    local exit_code="$?"
    local line_number="$1"

    printf "[pre_commit] error: check failed near line %s (exit %s)\n" \
        "${line_number}" "${exit_code}" >&2
    exit "${exit_code}"
}

trap "on_error \${LINENO}" ERR

require_command() {
    command -v "$1" >/dev/null 2>&1 || die "required command not found: $1"
}

main() {
    local format_mode="check"

    while [[ "$#" -gt 0 ]]; do
        case "$1" in
            --fix)
                format_mode="write"
                shift
                ;;
            -h | --help)
                usage
                exit 0
                ;;
            *)
                die "unknown argument: $1; use --help to see supported options"
                ;;
        esac
    done

    require_command bash
    require_command cargo
    [[ -f "${MANIFEST_PATH}" ]] || die "missing manifest: ${MANIFEST_PATH}"

    log "checking shell script syntax"
    bash -n "${SCRIPT_DIR}/"*.sh "${SCRIPT_DIR}/ci.env"

    log "keeping protocol labs out of CI workflows"
    local workflow
    for workflow in "${PROJECT_ROOT}/.github/workflows/"*.yml "${PROJECT_ROOT}/.gitea/workflows/"*.yml; do
        [[ -f "${workflow}" ]] || continue
        if grep -E -n 'tests/docker|docker-compose|docker compose' "${workflow}"; then
            die "protocol docker labs must stay out of ${workflow}"
        fi
    done

    if [[ "${format_mode}" == "write" ]]; then
        log "formatting Rust sources"
        cargo fmt --all --manifest-path "${MANIFEST_PATH}"
    else
        log "checking Rust formatting"
        cargo fmt --all --manifest-path "${MANIFEST_PATH}" --check
    fi

    log "checking Rust source file line limit (<= 1000 lines)"
    local rs_file line_count over_limit=0
    while IFS= read -r -d '' rs_file; do
        line_count="$(wc -l < "${rs_file}" | tr -d '[:space:]')"
        if (( line_count > 1000 )); then
            printf "[pre_commit] error: %s has %s lines (max 1000)\n" \
                "${rs_file#"${PROJECT_ROOT}/"}" "${line_count}" >&2
            over_limit=1
        fi
    done < <(find "${PROJECT_ROOT}/crates" -type f -name '*.rs' -print0)
    if (( over_limit != 0 )); then
        die "one or more Rust source files exceed the 1000-line limit"
    fi

    log "checking literal i18n keys against resources/i18n/en.json"
    if command -v python3 >/dev/null 2>&1; then
        python3 - "${PROJECT_ROOT}" <<'PY'
import json, pathlib, re, sys

root = pathlib.Path(sys.argv[1])
en = json.loads((root / "resources/i18n/en.json").read_text(encoding="utf-8"))["strings"]
missing = []
swift_re = re.compile(r'\bL\.tr\(\s*"([^"]+)"')
rust_re = re.compile(r'\bwtr(?:_args)?\(\s*"([^"]+)"')

for path in sorted((root / "macos/RiftShotMac").glob("*.swift")):
    text = path.read_text(encoding="utf-8")
    for m in swift_re.finditer(text):
        key = m.group(1)
        if key not in en:
            missing.append((str(path.relative_to(root)), key))

for path in sorted((root / "crates").rglob("*.rs")):
    text = path.read_text(encoding="utf-8")
    for m in rust_re.finditer(text):
        key = m.group(1)
        if key not in en:
            missing.append((str(path.relative_to(root)), key))

if missing:
    for rel, key in missing:
        print(f"[pre_commit] error: missing i18n key '{key}' referenced in {rel}", file=sys.stderr)
    sys.exit(1)
PY
    fi

    log "running Clippy"
    cargo clippy --manifest-path "${MANIFEST_PATH}" --locked --all-targets --all-features -- -D warnings

    log "checking Windows MSVC target with Clippy"
    readonly WINDOWS_TARGET="x86_64-pc-windows-msvc"
    if ! command -v rustup >/dev/null 2>&1 || ! rustup target list --installed 2>/dev/null | grep -qx "${WINDOWS_TARGET}"; then
        log "warning: ${WINDOWS_TARGET} target not installed; skipping Windows cross-check"
    elif ! cargo clippy --manifest-path "${MANIFEST_PATH}" --locked --target "${WINDOWS_TARGET}" \
        --all-targets --all-features -- -D warnings; then
        die "Windows MSVC target Clippy check failed for ${WINDOWS_TARGET}"
    fi

    if [[ "$(uname -s)" == "Darwin" ]] && command -v swiftc >/dev/null 2>&1; then
        log "running strict Swift typecheck for macOS thin shell"
        local swift_cache="${TMPDIR:-/tmp}/riftshot-swift-module-cache"
        mkdir -p "${swift_cache}"
        swiftc -module-cache-path "${swift_cache}" \
            -parse-as-library -module-name RiftShotMac \
            -typecheck -warnings-as-errors \
            -import-objc-header "${PROJECT_ROOT}/crates/riftshot-core/include/riftshot_core.h" \
            "${PROJECT_ROOT}/macos/RiftShotMac/"*.swift
    fi

    log "running tests"
    cargo test --manifest-path "${MANIFEST_PATH}" --locked

    log "verifying debug build"
    cargo build --manifest-path "${MANIFEST_PATH}" --locked

    log "all checks passed"
}

main "$@"
