# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md) | [繁體中文](./README.zh-TW.md) | [日本語](./README.ja.md)

**清晰擷取，疾速標註，自在長圖拼接。**

**RiftShot** 是一款單一執行檔、跨平台的輕量螢幕截圖、FastStone Capture 風格標註與多圖拼接工具，採用 **「極薄原生殼層（macOS / Windows）+ 共享純 Rust 核心庫（`riftshot-core`）」** 架構設計。

## 核心特性

- **單一執行檔建置、內嵌多尺寸應用圖示、零外部動態連結庫**：
  - 不依賴 Electron、瀏覽器核心或第三方 `libwebp` / `libjpeg` / `OpenSSL` 動態庫。
  - 編譯期內嵌 macOS（`AppIcon.icns`，`16`–`1024` px）與 Windows（`app_icon.ico`，`16`–`256` px）完整多解析度圖示，自動套用至 `.exe` / `.app`、選單列 / 系統匣、視窗標題列與「關於」視窗。
- **內建多語系國際化（`i18n`，預設英文）與編譯期擴充預留**：
  - 原生內建 **English（`en`，預設）**、**简体中文（`zh-CN`）**、**繁體中文（`zh-TW`）**、**日本語（`ja`）** 四種介面語言，支援於選單列 / 系統匣或設定視窗即時切換。
  - `crates/riftshot-core/build.rs` 提供編譯期語系自動探索與 `RIFTSHOT_EXTRA_LOCALES_DIR` 預留方案（未翻譯鍵值自動回退至 `en`），日後新增語言僅需在 `resources/i18n/` 放入 `<code.json>` 重新編譯即可。
- **可自訂鍵盤快捷鍵**：
  - macOS 與 Windows 雙平台皆提供點擊錄製式「設定與快捷鍵」視窗（同時支援 `RiftShot settings` CLI），可自由修改全域擷取熱鍵、編輯器快捷鍵與選區吸色鍵，具備衝突檢查與系統熱鍵即時重新綁定。
- **多螢幕與高 DPI 精準矩形選區擷取**：
  - 統一處理邏輯座標與實體像素換算，完整支援 macOS Retina（`2x`/`3x`）與 Windows Per-Monitor DPI v2（`125%`/`150%`/`175%`）。
  - 支援任意方向拖曳框選、八方向控制點縮放、方向鍵 `1px`（`Shift+方向鍵` `10px`）微調、空白鍵平移、選區完成後自動呈現的靠右對齊懸浮功能列（拖曳框選時自動隱藏不遮擋，內建置中對齊的 `編輯` / `複製` / `拼接+` / `儲存` / `取消` 按鈕）、實體像素尺寸徽章、`9×9` 放大鏡與 `#RRGGBB` 色彩吸管。
- **macOS 與 Windows 視覺一致的現代標註編輯器與多圖拼接器**：
  - Windows 端全面採用與 macOS 一致的次像素抗鋸齒圓角卡片設計（內凹分段式 13 工具膠囊列、圓形色票按鈕、懸浮下拉選單、`[ - | px | + ]` 數值步進器、拖放排序佇列列、`#1E2127` 深色工作室畫布）。
  - 內建 13 種標註工具（選取、矩形、圓角矩形、橢圓、直線、箭頭、螢光筆、自動遞增序號、支援中日韓文字燒錄的文字標註、不可逆燒錄的矩形/筆刷馬賽克與模糊）、50 步復原/重做、垂直/水平拼接與配置前 **OOM 記憶體安全防護**。
- **純 Rust 編解碼與命令列模式（CLI）**：
  - 內建純 Rust PNG、Baseline JPEG 與無損 WebP（`VP8L`）編解碼，支援 GUI 與 CLI（`crop`、`annotate`、`stitch`、`convert`、`info`、`about`、`settings`）。

## 快速開始

### 從 GitHub Releases 安裝

- **macOS（Apple Silicon，macOS 14+）**：
  ```bash
  tar -xzf RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz
  mv RiftShot.app /Applications/
  xattr -dr com.apple.quarantine /Applications/RiftShot.app
  open /Applications/RiftShot.app
  ```
- **Windows（x64）**：
  1. 解壓縮 `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip`（免安裝單一檔案 `RiftShot.exe`，零外部 DLL）。
  2. 雙擊 `RiftShot.exe` 於系統匣常駐執行；亦可加入 `PATH` 使用 CLI 子命令。

### 從原始碼編譯

```bash
# 建置最佳化單一檔案 Release 執行檔
scripts/local_build.sh --release

# 啟動原生常駐應用（macOS 選單列 / Windows 系統匣）
./target/release/RiftShot

# macOS 封裝並啟動 dist/RiftShot.app（含 AppIcon.icns 與獨立螢幕錄製權限項目）
scripts/build_macos_app.sh && open dist/RiftShot.app
```

### 預設快捷鍵（可於「設定與快捷鍵」自訂）

| 功能 | 預設 macOS | 預設 Windows |
| :--- | :--- | :--- |
| 區域擷取 → 開啟標註編輯器 | `⌥⌘A` | `Ctrl+Alt+A` |
| 區域擷取 → 加入多圖拼接佇列 | `⌥⌘S` | `Ctrl+Alt+S` |
| 編輯器：復原 / 重做 | `⌘Z` / `⇧⌘Z` | `Ctrl+Z` / `Ctrl+Y` |
| 編輯器：複製 / 儲存 / 送至拼接器 | `⌘C` / `⌘S` / `⌘T` | `Ctrl+C` / `Ctrl+S` / `Ctrl+T` |
| 擷取選區：複製游標處 `#RRGGBB` 色碼 | `C` | `C` |

### CLI 命令列範例

```bash
./target/release/RiftShot about --lang zh-TW
./target/release/RiftShot settings --list-languages
./target/release/RiftShot settings --set-language zh-TW --set-shortcut capture-area="Ctrl+Shift+A"
./target/release/RiftShot stitch --inputs shot1.png shot2.png --direction vertical --gap 10 --padding 16 --output stitched.png
```

## 文件導覽

完整文件索引請參閱 [`docs/index.md`](./docs/index.md)：

- [架構與跨層邊界規範](./docs/architecture.md)
- [C ABI 與 JSON 協議規範](./docs/ffi-abi.md)
- [使用者指南](./docs/user-guide.md)
- [開發與建置指南](./docs/development.md)
- [新增 `i18n` 語系指南](./resources/i18n/README.md)

## 關於與授權條款

- **作者**：`cSan`
- **程式碼倉庫**：<https://github.com/cyhfvg/RiftShot>
- **授權條款**：[BSD 3-Clause License](./LICENSE)
