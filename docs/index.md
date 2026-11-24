# RiftShot Documentation Index

Welcome to the engineering and user documentation for **RiftShot** — a single-file cross-platform screenshot, FastStone Capture-style annotation, and multi-image stitching tool built with thin native shells (macOS / Windows) over a shared pure-Rust core library (`riftshot-core`).

## Quick Navigation

| Document | Audience | Description |
| :--- | :--- | :--- |
| [README.md](../README.md) | Everyone | English project overview, features, quick start, and CLI reference |
| [README.zh-CN.md](../README.zh-CN.md) | Everyone (中文) | 简体中文项目总览、核心特性、快速开始与 CLI 用法 |
| [design-goal.md](./design-goal.md) | Architects & Contributors | Original technical design blueprint and phased roadmap |
| [architecture.md](./architecture.md) | Engineers | Layered architecture, module boundaries, DPI coordinate specification, and single-file static linking |
| [ffi-abi.md](./ffi-abi.md) | Native Shell Developers | C ABI reference (`riftshot_core.h`), explicit memory management rules, error codes, and JSON schemas |
| [user-guide.md](./user-guide.md) | End Users | macOS & Windows shortcuts, rectangular capture overlay, FastStone-style annotation editor, stitcher, and CLI recipes |
| [development.md](./development.md) | Contributors | Local builds, pre-commit checks, Windows cross-target verification, tests, Cargo target slimming, and release packaging |

## Source Layout Map

- [`crates/riftshot-core/`](../crates/riftshot-core/) — Shared pure-Rust core library (`rlib` + `staticlib`) and C header [`include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)
- [`crates/riftshot-win-shell/`](../crates/riftshot-win-shell/) — Thin native Windows shell (Win32 / Per-Monitor DPI v2 / GDI capture / tray / floating-toolbar overlay & loupe / 13-tool `FastStone`-style editor / persistent Multi-Image Stitcher)
- [`macos/RiftShotMac/`](../macos/RiftShotMac/) — Thin native macOS shell (Swift / AppKit / ScreenCaptureKit / Carbon hotkeys / overlay / editor / stitcher)
- [`crates/riftshot/`](../crates/riftshot/) — Unified single-file `RiftShot` binary crate (statically embeds the platform thin shell + full CLI)
- [`scripts/`](../scripts/) — Local build, pre-commit verification, and macOS `.app` packaging scripts
