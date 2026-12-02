# Release {{ version }}

## Changes

{{ changelog }}

## Build Targets & Assets

| Platform | Target | Asset | Contents |
| :--- | :--- | :--- | :--- |
| **Windows (x64)** | `x86_64-pc-windows-msvc` | `RiftShot-{{ version }}-x86_64-pc-windows-msvc.zip` | Single-file `RiftShot.exe` + docs |
| **macOS (Apple Silicon)** | `aarch64-apple-darwin` | `RiftShot-{{ version }}-aarch64-apple-darwin.tar.gz` | Standalone `RiftShot.app` (single-file binary inside) + docs |
| **Checksums** | All | `SHA256SUMS.txt` | SHA-256 verification manifest |

## Installation & Quick Start

### macOS (Apple Silicon, macOS 14+)

```bash
tar -xzf RiftShot-{{ version }}-aarch64-apple-darwin.tar.gz
mv RiftShot.app /Applications/
# Release builds are ad-hoc signed (not Apple-notarized); clear Gatekeeper quarantine once:
xattr -dr com.apple.quarantine /Applications/RiftShot.app
open /Applications/RiftShot.app
```

- On first capture (`⌃⌘A` or menu bar icon), enable **RiftShot** in **System Settings → Privacy & Security → Screen Recording**, then relaunch `RiftShot.app`.
- Optional CLI symlink:
  ```bash
  sudo ln -sf /Applications/RiftShot.app/Contents/MacOS/RiftShot /usr/local/bin/RiftShot
  ```

### Windows (x64)

1. Extract `RiftShot-{{ version }}-x86_64-pc-windows-msvc.zip` to a folder (e.g., `C:\Tools\RiftShot`).
2. Double-click `RiftShot.exe` to start in the Windows system tray (`Ctrl+Alt+A` Capture Area, `Ctrl+Alt+S` Capture to Stitcher).
   - If Windows SmartScreen warns on an unsigned binary, click **More info → Run anyway**.
3. Optional: add the folder to `PATH` to use `RiftShot.exe crop|annotate|stitch|convert|info` from PowerShell/CMD.

## Verify Downloads

```bash
# Linux / Git Bash
sha256sum --check SHA256SUMS.txt

# macOS
shasum -a 256 -c SHA256SUMS.txt
```

## Notes

- Tag format must match `v*.*.*` (for example `v0.1.0`).
- Release artifacts are tested and published automatically by GitHub Actions after pushing a tag.
