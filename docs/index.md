# RiftShot Documentation Index

Welcome to the engineering and user documentation for **RiftShot** — a single-file cross-platform screenshot, annotation, and multi-image stitching tool built with thin native shells (macOS / Windows) over a shared pure-Rust core library (`riftshot-core`).

## Quick Navigation

| Document | Audience | Description |
| :--- | :--- | :--- |
| [README.md](../README.md) | Everyone (English) | English project overview, highlights, quick start, shortcuts, and CLI reference |
| [README.zh-CN.md](../README.zh-CN.md) | Everyone (简体中文) | 简体中文项目总览、核心特性、快速开始、快捷键与 CLI 用法 |
| [README.zh-TW.md](../README.zh-TW.md) | Everyone (繁體中文) | 繁體中文專案總覽、核心特性、快速開始、快捷鍵與 CLI 用法 |
| [README.ja.md](../README.ja.md) | Everyone (日本語) | 日本語プロジェクト概要、主な機能、クイックスタート、ショートカット、CLI リファレンス |
| [resources/i18n/README.md](../resources/i18n/README.md) | Translators & Contributors | Compile-time `i18n` auto-discovery protocol and guide for adding new languages |
| [DESIGN.md](../DESIGN.md) | Designers & UI Engineers | Canonical Apple museum-gallery design system (color tokens, typography ladder, radius grammar, elevation rules, and component specs shared by macOS & Windows) |
| [design-goal.md](./design-goal.md) | Architects & Contributors | Original technical design blueprint and phased roadmap |
| [architecture.md](./architecture.md) | Engineers | Layered architecture, module boundaries, unified `DESIGN.md` UI system across macOS & Windows, manual-only Software Updater & macOS TCC preservation, macOS single-instance Dock lifecycle, drag-reorderable multi-tab Editor, zoomable Stitcher preview, embedded icons, compile-time `i18n`, customizable shortcuts, and DPI math |
| [ffi-abi.md](./ffi-abi.md) | Native Shell Developers | C ABI reference (`riftshot_core.h`), `i18n` / icon / About / settings / manual update (`riftshot_update_*`) exports, `AnnotationKind::Text` (`font_family`), memory rules, error codes, and JSON schemas |
| [user-guide.md](./user-guide.md) | End Users | Multi-language switching (`en` / `zh-CN` / `zh-TW` / `ja`), Copy/Save output quality preferences (`Compressed` PNG8 / `Original` + `⌥`/`Alt` override), freeze-delay capture (`0`/`3`/`5`/`10`s), window and control pick, pin, history, quick save, clipboard paste, crop, rotate, flip, customizable shortcuts, capture overlay, single-window drag-reorderable multi-tab Editor, zoomable Stitcher preview, manual Software Updates & macOS TCC Screen Recording preservation, macOS Dock switching, and CLI recipes |
| [development.md](./development.md) | Contributors | Local builds, `<1000`-line modular standard, `DESIGN.md` UI conformance, macOS stable Designated Requirement / Developer ID signing, adding new `i18n` locales, pre-commit checks, Swift & Windows cross-target verification, and `.app`/`.exe` packaging |

## Source Layout Map

- [`crates/riftshot-core/`](../crates/riftshot-core/) — Shared pure-Rust core library (`rlib` + `staticlib`), compile-time `i18n` catalog generator (`build.rs`), embedded multi-size icons (`src/icons.rs`), persistent settings & shortcut validation (`src/settings/`), pure-Rust manual update engine & FIPS 180-4 SHA-256 verifier (`src/update/`), modularized annotation/codec/FFI engines, and C header [`include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)
- [`crates/riftshot-win-shell/`](../crates/riftshot-win-shell/) — Thin native Windows shell (Win32 / Per-Monitor DPI v2 / embedded `.res` icon / `DESIGN.md`-compliant sub-pixel SDF `modern_ui` (`DesignTokens`, `DesignRadius`, `ButtonVisualStyle`, `AaSurface`) with theme-independent light DWM chrome / frosted full-pill floating-toolbar overlay & `9×9` loupe / delayed-capture countdown (`capture_delay`) / window and control pick (`overlay/pick.rs`) / single-window multi-tab 13-tool Editor with light `#f5f5f7` tab bar, `#e8e8ed` soft light gray canvas, Font Family & Size + `Stitch Tabs` / zoomable drag-and-drop Multi-Image Stitcher / `WinHTTP` + pure-Rust ZIP in-place manual Software Update, About & Settings windows)
- [`macos/RiftShotMac/`](../macos/RiftShotMac/) — Thin native macOS shell (Swift / AppKit / ScreenCaptureKit / Carbon hotkeys / `DESIGN.md` token & component layer (`DesignTokens.swift`, `DesignComponents.swift`, `EditorTextPrompt.swift`) / single-instance dynamic Dock icon & `mainMenu` / `AppIcon.icns` / live `AppLocalization` / multi-display overlay & frosted full-pill `OverlayToolbar` / delayed-capture countdown (`CaptureDelay.swift`) / window and control pick (`WindowPick.swift`) / single-window multi-tab 13-tool Editor with light `#f5f5f7` tab bar, `#e8e8ed` soft light gray canvas, Font Family & Size + `Stitch Tabs` / zoomable `StitchPreviewView` Stitcher / TCC-preserving manual Software Update (`UpdateManager.swift`, `UpdateWindow.swift`), About & Settings windows)
- [`crates/riftshot/`](../crates/riftshot/) — Unified single-file `RiftShot` binary crate (statically embeds the platform thin shell + Win32 `.exe` icon resource + headless CLI including `RiftShot update`)
- [`resources/`](../resources/) — Multi-size macOS (`AppIcon.icns`, `AppIcon.iconset/*`) & Windows (`app_icon.ico`, `png/*`) icons and compile-time `i18n` locale JSON files (`en.json`, `zh-CN.json`, `zh-TW.json`, `ja.json`, `locale.template.json.example`)
- [`docs/riftshot_screenshot.png`](./riftshot_screenshot.png) — Compressed static README showcase screenshot (`1600×1137` indexed PNG)
- [`scripts/`](../scripts/) — Local build, pre-commit verification, and macOS `.app` bundle packaging scripts
