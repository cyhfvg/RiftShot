# RiftShot Compile-Time i18n Catalog (`resources/i18n/`)

RiftShot embeds all locale files directly into the single-file binary at compile time via [`crates/riftshot-core/build.rs`](../../crates/riftshot-core/build.rs), preserving zero external runtime file dependencies while making new languages effortless to add.

## Built-in Locales

| File | Code | Native Name | Role |
| :--- | :--- | :--- | :--- |
| [`en.json`](./en.json) | `en` | `English` | **Default** language & canonical fallback catalog |
| [`zh-CN.json`](./zh-CN.json) | `zh-CN` | `简体中文` | Simplified Chinese |
| [`zh-TW.json`](./zh-TW.json) | `zh-TW` | `繁體中文` | Traditional Chinese |
| [`ja.json`](./ja.json) | `ja` | `日本語` | Japanese |

## Adding a New Language (Zero Code Changes Required)

1. Copy [`en.json`](./en.json) (or [`locale.template.json.example`](./locale.template.json.example)) to `resources/i18n/<bcp47-code>.json` (for example `resources/i18n/ko.json` or `resources/i18n/fr.json`).
2. Set `"code"`, `"native_name"`, `"english_name"`, and translate entries under `"strings"`.
   - Placeholder tokens in `{braces}` (such as `{shortcut}`, `{width}`, `{height}`, `{count}`) must keep the same placeholder names.
   - Any key omitted from a new locale automatically falls back to `en.json` at runtime without failing or displaying raw key IDs.
3. Run `cargo test` and `cargo build --release`:
   - `crates/riftshot-core/build.rs` automatically discovers every `*.json` file in `resources/i18n/` (and any optional build-time directory passed via `RIFTSHOT_EXTRA_LOCALES_DIR`), embeds them with `include_str!`, and exposes the new language automatically in both the macOS Menu Bar, Windows System Tray, and Settings & Shortcuts UI.
