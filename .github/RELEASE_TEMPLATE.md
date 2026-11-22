# Release {{ version }}

## Changes

{{ changelog }}

## Build Targets

- `x86_64-pc-windows-msvc` (`windows-latest`)
- `aarch64-apple-darwin` (`macos-latest`, Apple Silicon)

## Assets

- `RiftShot-{{ version }}-x86_64-pc-windows-msvc.zip`
- `RiftShot-{{ version }}-aarch64-apple-darwin.tar.gz`
- `SHA256SUMS.txt`

## Verify Downloads

Download the release archives and `SHA256SUMS.txt`, then run:

```bash
sha256sum --check SHA256SUMS.txt
```

On macOS, `shasum` can be used instead:

```bash
shasum -a 256 -c SHA256SUMS.txt
```

## Notes

- Tag format must be `v*`, for example `v0.1.0`.
- Release artifacts are published automatically by GitHub Actions after the tag is pushed.
