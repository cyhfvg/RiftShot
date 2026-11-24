# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md)

**RiftShot** 是一款单文件、跨平台的轻量截图、FastStone Capture 风格标注与多截图拼接工具，采用 **“极薄原生壳（macOS / Windows）+ 共享纯 Rust 核心库（`riftshot-core`）”** 架构设计。

## 核心特性

- **单文件构建、零外部动态链接库**：不依赖 Electron、浏览器内核或第三方 `libwebp`/`libjpeg`/`OpenSSL` 动态库。在 macOS 上通过 `build.rs` 将 Swift / AppKit / ScreenCaptureKit 原生壳与 `riftshot-core` 静态链接为单个 `RiftShot` 可执行文件；在 Windows 上编译为单个 `RiftShot.exe`。
- **多屏与高 DPI 精准矩形选区截图**：
  - 在 `riftshot-core` 中统一完成逻辑坐标（Points/DIPs）与物理像素（Pixels）换算，兼容 macOS Retina（`2x`/`3x`）与 Windows Per-Monitor DPI Aware v2（`125%`/`150%`/`175%`），杜绝高分屏选区偏移或模糊。
  - macOS 与 Windows 双端均支持任意方向拖拽框选、八方向手柄缩放、方向键 `1px`（`Shift+方向键` `10px`）物理像素微调、空格键平移选区、`Esc` 取消、`Enter`/双击确认、选区旁悬浮操作工具栏（`Edit` / `Copy` / `Stitch+` / `Save` / `Cancel`）、实时物理像素尺寸徽章、`9×9` 放大镜及 `#RRGGBB` 吸色器（按 `C` 复制色值）。
- **FastStone Capture 风格轻量标注编辑**：
  - 双端均提供完整可点击 13 工具顶部工具栏、原生调色盘、线宽/字号选择器、可滚动画布实时虚线预览与底部操作状态栏，内置基础图形（矩形、圆角矩形、椭圆、直线、箭头）、荧光高亮笔、自增步骤序号（`1, 2, 3...`）、文字标注（支持底色与圆角背景，macOS 原生 CoreText 与 Windows 原生 GDI 均支持中文/Unicode 烧录）及敏感信息**马赛克 / 模糊**（矩形区域与自由笔刷，导出/复制时不可逆烧录进最终像素）。
  - 支持点击命中选中、移动、缩放/端点调整、删除、图层前后置、最多 50 步 Undo/Redo 历史栈、一键复制到剪贴板、导出 PNG / JPEG / WebP 以及一键送入拼图窗口。
- **FastStone Capture 风格多截图拼接**：
  - macOS 与 Windows 双端均内置常驻多图拼接窗口，支持垂直/水平拼接、左/中/右与顶/中/底对齐、图间间距（`gap`）、外边距（`padding`）、背景色（透明、纯白、深灰、自定义调色盘）及等比尺寸对齐策略（原尺寸、匹配最大、匹配最小、匹配首图、固定跨轴尺寸）。
  - 支持连续框选加入队列（`Capture+`）、导入外部图片、上移/下移排序、删除与清空、实时拼图预览与一键复制/送入编辑器/保存，并在分配画布前基于 `width * height * 4` 执行 **OOM 内存安全上限拦截**。
- **纯 Rust 编解码与命令行模式（CLI）**：
  - 内置纯 Rust PNG、Baseline JPEG 与无损 WebP（`VP8L`）编解码，支持原生托盘 GUI 与无头命令行（`crop`、`annotate`、`stitch`、`convert`、`info`）。

## 架构总览

```text
+-------------------------------------------------------------------+
|                        平台原生极薄壳 (Thin Shell)                  |
|  [macOS: Swift / AppKit / ScreenCaptureKit / Carbon]              |
|  [Windows: Rust / Win32 / Per-Monitor DPI Aware v2 / GDI]         |
+---------------------------------+---------------------------------+
                                  | C ABI (`riftshot_core.h`) / Rust API
                                  v
+-------------------------------------------------------------------+
|                   共享纯 Rust 核心库 (`riftshot-core`)              |
|  capture_math | annotate | text_render | stitch | codec | ffi     |
+-------------------------------------------------------------------+
```

## 快速开始

### 从 GitHub Releases 安装使用

前往仓库 **Releases** 页面下载对应平台压缩包：

- **macOS（Apple Silicon，macOS 14+）**：
  ```bash
  tar -xzf RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz
  mv RiftShot.app /Applications/
  # 未经 Apple 公证的 ad-hoc 签名包首次需移除下载隔离属性：
  xattr -dr com.apple.quarantine /Applications/RiftShot.app
  open /Applications/RiftShot.app
  # 可选：建立命令行软链以使用 CLI 模式
  sudo ln -sf /Applications/RiftShot.app/Contents/MacOS/RiftShot /usr/local/bin/RiftShot
  ```
- **Windows（x64）**：
  1. 解压 `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip`（绿色单文件 `RiftShot.exe`，零外部 DLL 依赖）。
  2. 双击 `RiftShot.exe` 直接托盘常驻运行（若出现 SmartScreen 提示，点击「更多信息 → 仍要运行」）；如需命令行模式，将所在目录加入 `PATH`。

### 从源码编译单文件可执行程序

```bash
# 构建优化后的单文件 Release 程序（target/release/RiftShot 或 RiftShot.exe）
scripts/local_build.sh --release

# 启动原生托盘常驻应用（macOS 顶部状态栏 / Windows 系统托盘）
./target/release/RiftShot

# 可选：在 macOS 打包并启动 dist/RiftShot.app（推荐，拥有独立的屏幕录制权限条目）
scripts/build_macos_app.sh && open dist/RiftShot.app

# 可选：在 macOS/Linux 上交叉校验 Windows Win32 原生壳编译与 Clippy
rustup target add x86_64-pc-windows-msvc && cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
```

> **macOS 屏幕录制权限说明**：在终端直接运行裸二进制 `./target/release/RiftShot` 时，macOS TCC 会将屏幕录制权限归属到**父级终端应用**（如 Terminal / iTerm2 / Ghostty / VS Code），而非二进制路径本身。请在系统设置中勾选对应的终端应用并重启终端，或使用 `scripts/build_macos_app.sh && open dist/RiftShot.app` 以独立 App 身份获取专属权限条目（`dev.csan.riftshot`）。

### 默认全局快捷键

| 功能 | macOS | Windows |
| :--- | :--- | :--- |
| 矩形选区截图 → 打开标注编辑器 | `⌥⌘A` | `Ctrl+Alt+A` |
| 矩形选区截图 → 加入多图拼接队列 | `⌥⌘S` | `Ctrl+Alt+S` |

### CLI 命令行示例

```bash
# 查看图片格式与尺寸信息
./target/release/RiftShot info --input sample.png

# 按逻辑坐标与 2x Retina 缩放比裁剪
./target/release/RiftShot crop --input display.png --output region.png \
  --scale 2.0 --x 100 --y 50 --width 640 --height 400

# 根据 JSON 标注定义烧录标注并导出无损 WebP
./target/release/RiftShot annotate --input region.png --annotations notes.json --output annotated.webp

# 垂直拼接多张截图（居中对齐、间距 10px、外边距 16px、深灰背景）
./target/release/RiftShot stitch --inputs shot1.png shot2.png \
  --direction vertical --alignment center --gap 10 --padding 16 \
  --background "#202225FF" --resize match-max --output stitched.png

# 格式互转（PNG / JPEG / WebP）
./target/release/RiftShot convert --input stitched.png --output stitched.jpg --quality 90
```

## 文档导航

完整文档索引请查看 [`docs/index.md`](./docs/index.md)：

- [架构与跨层边界协议](./docs/architecture.md)
- [C ABI 与 JSON 协议规范](./docs/ffi-abi.md)
- [用户使用指南（macOS / Windows / CLI）](./docs/user-guide.md)
- [开发、测试与构建指南](./docs/development.md)
- [原始技术设计方案](./docs/design-goal.md)

## 许可证

本项目遵循 [BSD 3-Clause License](./LICENSE) 开源协议。
