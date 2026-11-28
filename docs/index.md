# RiftShot Documentation Index

Welcome to the engineering and user documentation for **RiftShot** — a single-file cross-platform screenshot, FastStone Capture-style annotation, and multi-image stitching tool built with thin native shells (macOS / Windows) over a shared pure-Rust core library (`riftshot-core`).

## Quick Navigation

| Document | Audience | Description |
| :--- | :--- | :--- |
| [README.md](../README.md) | Everyone (English) | English project overview, highlights, quick start, shortcuts, and CLI reference |
| [README.zh-CN.md](../README.zh-CN.md) | Everyone (简体中文) | 简体中文项目总览、核心特性、快速开始、快捷键与 CLI 用法 |
| [README.zh-TW.md](../README.zh-TW.md) | Everyone (繁體中文) | 繁體中文專案總覽、核心特性、快速開始、快捷鍵與 CLI 用法 |
| [README.ja.md](../README.ja.md) | Everyone (日本語) | 日本語プロジェクト概要、主な機能、クイックスタート、ショートカット、CLI リファレンス |
| [resources/i18n/README.md](../resources/i18n/README.md) | Translators & Contributors | Compile-time `i18n` auto-discovery protocol and guide for adding new languages |
| [design-goal.md](./design-goal.md) | Architects & Contributors | Original technical design blueprint and phased roadmap |
| [architecture.md](./architecture.md) | Engineers | Layered architecture, module boundaries, embedded multi-DPI icons, compile-time `i18n`, customizable shortcuts, modernized Windows SDF UI, and DPI math |
| [ffi-abi.md](./ffi-abi.md) | Native Shell Developers | C ABI reference (`riftshot_core.h`), `i18n` / icon / About / settings exports, memory rules, error codes, and JSON schemas |
| [user-guide.md](./user-guide.md) | End Users | Multi-language switching (`en` / `zh-CN` / `zh-TW` / `ja`), customizable shortcuts, capture overlay, modernized Editor & Stitcher, About, and CLI recipes |
| [development.md](./development.md) | Contributors | Local builds, `<1000`-line modular standard, adding new `i18n` locales, pre-commit checks, Windows cross-target verification, and `.app`/`.exe` packaging |

## Source Layout Map

- [`crates/riftshot-core/`](../crates/riftshot-core/) — Shared pure-Rust core library (`rlib` + `staticlib`), compile-time `i18n` catalog generator (`build.rs`), embedded multi-size icons (`src/icons.rs`), persistent settings & shortcut validation (`src/settings/`), modularized annotation/codec/FFI engines, and C header [`include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)
- [`crates/riftshot-win-shell/`](../crates/riftshot-win-shell/) — Thin native Windows shell (Win32 / Per-Monitor DPI v2 / embedded `.res` icon / floating-toolbar overlay & `9×9` loupe / macOS-aligned sub-pixel anti-aliased `modern_ui` / 13-tool Editor / drag-and-drop Multi-Image Stitcher / About & Settings windows)
- [`macos/RiftShotMac/`](../macos/RiftShotMac/) — Thin native macOS shell (Swift / AppKit / ScreenCaptureKit / Carbon hotkeys / `AppIcon.icns` / live `AppLocalization` / multi-display overlay & post-selection `OverlayToolbar` / 13-tool Editor / Stitcher / About & Settings windows)
- [`crates/riftshot/`](../crates/riftshot/) — Unified single-file `RiftShot` binary crate (statically embeds the platform thin shell + Win32 `.exe` icon resource + headless CLI)
- [`resources/`](../resources/) — Multi-size macOS (`AppIcon.icns`, `AppIcon.iconset/*`) & Windows (`app_icon.ico`, `png/*`) icons and compile-time `i18n` locale JSON files (`en.json`, `zh-CN.json`, `zh-TW.json`, `ja.json`, `locale.template.json.example`)
- [`scripts/`](../scripts/) — Local build, pre-commit verification, and macOS `.app` bundle packaging scripts
