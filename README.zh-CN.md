# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md) | [繁體中文](./README.zh-TW.md) | [日本語](./README.ja.md)

**清晰捕捉，疾速标注，自在长图拼接。**

**RiftShot** 是一款单文件、跨平台的轻量截图、标注与多截图拼接工具，采用 **“极薄原生壳（macOS / Windows）+ 共享纯 Rust 核心库（`riftshot-core`）”** 架构设计。

> **说明**：此应用是使用 AI 生成编写。

<p align="center">
  <img src="./resources/Windows/png/icon_256x256.png" alt="RiftShot" width="128">
</p>

## 核心特性

- **单文件构建、内置多尺寸应用图标、零外部动态链接库**：
  - 不依赖 Electron、浏览器内核或第三方 `libwebp`/`libjpeg`/`OpenSSL` 动态库。
  - 编译期内嵌 macOS（`AppIcon.icns`，`16`–`1024` px）与 Windows（`app_icon.ico`，`16`–`256` px）全套高清图标，自动覆盖 `.exe`/`.app` 文件图标、菜单栏/系统托盘、窗口标题栏、任务栏与「关于」窗口。
- **内置多语言国际化（`i18n`，默认英语）与编译期语言扩展预留**：
  - 原生内置 **English（`en`，默认）**、**简体中文（`zh-CN`）**、**繁體中文（`zh-TW`）**、**日本語（`ja`）** 四种界面语言，支持在托盘菜单或设置窗口中实时无缝切换。
  - `crates/riftshot-core/build.rs` 提供编译期语言包自动扫描与 `RIFTSHOT_EXTRA_LOCALES_DIR` 扩展预留机制（缺失词条自动回退至 `en`），后续新增语种只需在 `resources/i18n/` 下放入 `<code.json>` 重新编译即可生效。
- **全功能自定义快捷键**：
  - macOS 与 Windows 双端均内置点击录制式「设置与快捷键」窗口（同时支持 `RiftShot settings` CLI），可自定义七个全局动作热键（区域截图、截图加入拼接队列、重复上次选区、窗口截图、滚动长截图、快速贴图、贴图剪贴板图片）、编辑器快捷键（撤销、重做、复制、保存、送入拼接器、删除）与选区吸色快捷键，内置冲突校验并实时热重载系统全局热键。
- **多屏与高 DPI 精准矩形选区截图**：
  - 统一逻辑坐标（Points/DIPs）与物理像素（Pixels）换算，完美兼容 macOS Retina（`2x`/`3x`）与 Windows Per-Monitor DPI v2（`125%`/`150%`/`175%`）。
  - 支持任意方向拖拽框选、八方向手柄缩放、方向键 `1px`（`Shift+方向键` `10px`）微调、空格键平移、选区结束自动呈现的右对齐悬浮操作条（划区拖拽时自动隐藏无遮挡，内置居中对齐的 `编辑` / `复制` / `拼接+` / `保存` / `贴图` / `取消` 按钮）、物理像素尺寸徽章、`9×9` 像素放大镜与 `#RRGGBB` 吸色器。
  - **延时截图**：按设置中的冻结延时（`0` / `3` / `5` / `10` 秒，默认 `3` 秒）倒计时，窗口关闭后再冻结桌面并拖拽框选。倒计时期间按 `Esc` 取消。
  - **窗口截图**与**控件截图**：冻结桌面后高亮指针下最前的窗口或控件，单击或按 Enter 确认。
  - **重复上次选区**直接静默复用上次的矩形秒截进编辑器（无历史选区时自动回退交互框选）；**滚动长截图**只需框选一次，程序注入滚轮事件并显示不入镜进度胶囊（按 `Esc` 或点击按钮可随时提前完成并保留已截画面），逐屏自动去重与剥离固定顶底栏后在编辑器中打开长图。若捕获宽度发生变化，会提示宽度已变并停止，而不会把该帧当成未变化画面。
  - **贴图**：确认后的截图带 `1px` 细边框钉在屏幕最前。光标悬停显示标题栏，可拖拽移动，穿透点击时仍可右击；`⌘`/`Ctrl`+滚轮以 `5%` 步进调整透明度（`15`–`100%`）并短暂显示百分比徽标，普通滚轮仍是缩放；双击标题栏或按 `M` 折叠为 `140×28pt` 胶囊，展开后恢复原始窗口位置与缩放；按 `H`/`R`/`A` 可直接在贴图上用荧光笔、方框或箭头原位标注（`⌘Z`/`Ctrl+Z` 撤销最近一笔，`Esc` 退出标注模式，复制与保存输出合成后的像素）；右键菜单可切换投影阴影并选择透明度（`100`/`80`/`60`/`40`/`20%`）；拖动边缘或角落可缩放，指针距边框 `6px` 内会变成缩放光标。右键可切换穿透点击、选择透明度（`100`/`80`/`60`/`40`/`20%`），或复制、保存、编辑。关闭与「关闭全部贴图」只关闭贴图窗口，不退出 RiftShot。当存在贴图窗口时，macOS 菜单栏/Dock 与 Windows 托盘菜单还提供「解锁穿透贴图」与「关闭全部贴图」。
  - **截图历史**：默认关闭。开启「保留本地截图历史」后，按设置中的条数保留最近截图（默认 20，范围 `0`–`100`），文件名为 `riftshot-YYYYMMDD_HHMMSS.png`，可从菜单栏或托盘打开。
  - **快速保存**：确认后的截图按本机本地时间写入设置中的保存目录（目录为空时使用 `Pictures/RiftShot`，默认模板 `RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}`，支持 `{index}` 自动避重）。
  - **粘贴、可撤销裁剪与变换、多选操作**：可把剪贴板图片（`PNG`、24/32 位 `CF_DIB` 或复制的图片文件）贴进编辑器或拼接队列；裁剪工具拖拽裁切、按 `⌘R` / `Ctrl+R` 顺时针旋转 90 度、按 `⌘F` / `Ctrl+F` 水平翻转均支持一键撤销。Windows 和 macOS 上拖到截图最外沿时，可以包含最后一行和最后一列像素。从该边缘或最后一像素内开始的 Shift 约束裁剪、形状、直线或箭头会留在截图范围内。点击空心矩形或椭圆内部即可选中。Shift 点击可多选标注。Windows 上，开启 Beautify 后用选择工具拖动标注，或按住 Shift 拖动第二个标注时，绘制像素会跟随指针，松开或失去鼠标捕获后仍停在最终位置。单选时缩放手柄落在虚线选框上，绘制完成后无需切回选择工具即可立刻看到手柄；悬停手柄或边框会切换对应光标。Windows 上，手柄命中范围会随显示器 DPI 放大，高分屏上悬停变大后的手柄仍然点得到。相邻手柄的命中范围重叠时，取距离最近的那个手柄。悬停未选中标注时会显示较淡的虚线预览。方向键可将选中项微移 1 像素（按住 Shift 为 10 像素）。拖动文字或气泡手柄时手柄跟随指针，字号保持在 8 到 200 像素，松手后按最终字号重新光栅化，避免反复缩放发糊。拖动步骤徽章手柄会同时缩放圆和数字，已经大于 96 像素的徽章不会被缩小。双击文字或气泡会重新打开原位编辑器，即使当前不是选择工具。删除可一次撤销移除全部选中项，`⌘C` / `Ctrl+C` 会将多选标注复制一份并复制图像，而点击底部「复制」按钮仅复制图像不改动画面。改选中荧光笔的颜色时保留半透明和当前笔宽；改描边档位时按绘制时的同一规则重算笔宽。macOS 上选中形状会同步工具栏，只改颜色时不会改虚线和笔宽。延迟落地的文字样式会写回开始改样式时选中的那条标注，已经完成的改样式不会在下次切标签或保存时再写一遍。新开一张截图或开始拖拽选中项之前，会先把这次改样式落地。macOS 上，美化画布上的拖动和多选拖动会一直跟随指针直到松手，一次撤销即可还原整次移动。未开美化时的单选拖动仍就地修补画布；再添加一张截图或打开美化后，标注会停在新位置。延迟文字样式若在新笔画进行中落地，该笔画会保持完整。撤销、重做、删除、旋转和翻转会取消尚未完成的笔画或拖动；美化边距或画框变化导致画布尺寸改变时也会取消。Windows 上改颜色、描边或虚线后画布会立刻重绘。混选时只改用户点选的那一项属性，其余属性保持各自原样。改描边或虚线时，不会改写选中的文字或气泡；改颜色会改到全部选中的文字和气泡并保留各自字体；文字和图形一起改色只需撤销一次；气泡样式芯片会在点选、框选、切换标签或撤销/重做后跟随选中的气泡，下一次点击从该气泡自己的样式往后切换。撤销、重做和 Windows 框选还会把字体、字号、颜色、描边和虚线抄回样式栏；macOS 的撤销和重做同样如此。马赛克和模糊的尺寸档位即为强度，范围 `1` 到 `32`。马赛克的每一格是固定的不透明色块，颜色只由格子在网格上的位置决定，与被盖住的像素无关，因此同一块遮罩在任何原图上都会得到相同的像素。
- **单窗口多标签标注编辑器、可缩放缩略图拼接器与 macOS 单实例动态 Dock 图标**：
  - **单实例多面板标签编辑器**：连续截取多张截图进入编辑时，会在同一个编辑器窗口中以多个 Panel 标签页打开（每个标签独立维护 50 步 Undo/Redo 与滚动位置，支持拖拽调整标签顺序，以及 `×` 与 `⌘W` / `Ctrl+W` 关闭当前标签）；当打开 ≥2 个标签时，底部「拼接全部标签」按钮自动启用，可一键将多个标签图片烧录标注后直接送入拼接器。「送入拼接」和「拼接全部标签」都会保留各标签已启用的美化画框。拖动标注过程中复制或保存会把当时画面标为已保存；若继续同一拖动后再关闭标签，会提示保存之后的移动。macOS 上退出、`⌘Q` 和手动更新会先提交原位文字，并就所有未保存标签询问一次；取消或保存失败时应用保持打开。
  - **编辑器画布缩放与平移**：macOS 用捏合或 `⌘`+滚轮，Windows 用 `Ctrl`+滚轮，围绕指针缩放。`⌘+` / `⌘-` / `⌘0` / `⌘1`（Windows 为 `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+1`）分别放大、缩小、适应窗口和 100%。按住空格拖拽或中键拖拽可平移。每个标签各自记住缩放。复制和保存仍是原始分辨率。
  - **独立线条样式、文字字体与字号设置**：内置多语言「实线 / 虚线」切换，并为「文字」工具提供独立的字体族与字号选择器（支持原生 CoreText / Win32 GDI 中英日韩高清渲染），支持选中已有文字标注后实时修改字体、字号与颜色。macOS 上这次修改会落在开始改样式时选中的那条文字或气泡上。
  - **拼接器缩略图预览与无损缩放查看**：多图拼接预览默认按窗口比例以缩略图（Fit）适配显示，不再因长图/宽图撑爆窗口；支持 `−`/`+`/`适应`/`100%`/捏合/滚轮缩放及拖拽平移查看细节，且不影响复制、编辑与保存时的原始无损画质。关闭拼接器窗口时会自动清空拼接队列历史，让下一次 `Stitch+` 从干净队列开始（窗口内点击 `Capture+` 临时隐藏时仍保留当前队列）。macOS 上拖拽重排后，被移动的那一行保持选中。只改间距等排版参数时，预览会用缓存的重叠裁切像素重新拼接；队列或重叠策略变化时才重建该缓存。
  - **智能去重拼接**：拼接器参数栏的**重叠**开关可在「保留全部像素」与「自动裁掉相邻滚动截图中重复的行」之间切换。自动去重只用于纵向拼接；横向拼接时该控件不可用。
  - **macOS 独立窗口单实例 Dock 图标**：当编辑、拼接、设置、关于等独立窗口开启时，系统以单实例方式在 macOS Dock 栏与 `⌘Tab` 切换器中提供且仅提供一个 RiftShot 应用图标（多窗口共享同一图标，并支持完整本地化的原生菜单与点击 Dock 一键唤回）；全部独立窗口关闭后自动收回 Dock 图标并保持菜单栏常驻。
  - **统一的 Apple 美术馆画廊设计体系（`DESIGN.md`）**：macOS（`DesignTokens.swift` / `DesignComponents.swift`）与 Windows（亚像素 SDF `modern_ui`）全界面严格遵循不跟随系统深色主题的统一浅色视觉规范——和谐统一的 `#ffffff` / `#f5f5f7` 羊皮纸浅色标题栏、工具栏与编辑画布、`#fafafc` 珍珠胶囊（`3px #f0f0f0` 描边）、单一主色体系（`#0066cc` / `#0071e3` / `#2997ff`）、零控件阴影的 `18px` 扁平功能卡片、仅用于截图与图标的画廊质感投影、全胶囊选项芯片与输入框、`2px #0071e3` 键盘焦点环以及 `scale(0.95)` 按压反馈。
  - **19 种编辑与标注工具**：选择、聚光灯、遮罩、裁剪、矩形、圆角矩形、椭圆、直线、箭头、钢笔、橡皮（精准还原底层原图像素）、荧光笔、自增序号、文字、气泡、矩形/画笔马赛克与模糊，配合垂直/水平多图拼接与分配前 **OOM 内存安全守卫**。
  - **原位内联文字与气泡**：选择**文字**或**气泡**工具后，直接在画布落点弹出无边框多行输入框（不再是模态弹窗）；`Enter` 换行，`⌘`/`Ctrl+Enter` 提交，`Esc` 取消，点击画布其他位置提交非空文字。Windows 上提交后，输入的文字会和其他标注一起留在画布上。切换标签、关闭、复制、保存、发送到拼接器、选择 Windows 托盘**退出**、点击 Windows **立即更新**，或在 Windows 软件更新后重启时，会先提交这个原位输入框；Windows 上还会先完成尚未确认的中文或日文输入法组字，并只保留一次在原来的截图上。该未保存提示上选择取消会保持 RiftShot 打开；若是在**立即更新**时取消，已安装的程序文件保持不变。macOS 上重新编辑时点击字体、字号、颜色或气泡样式芯片，会保持原位输入框焦点并更新正在输入的文字。气泡的尖角指向你开始拖拽的控件。
- **纯手动软件更新（macOS 屏幕录制权限免重授 & 纯 Rust SHA-256 校验）**：
  - **无任何自动后台检测与静默更新**：仅在用户手动打开「关于 RiftShot」→「检查更新...」→「立即更新」（macOS 与 Windows 双端）或执行 `RiftShot update --check` / `--apply` 时触发。
  - 使用系统原生 HTTPS（macOS `URLSession`、Windows `WinHTTP`）与纯 Rust FIPS 180-4 SHA-256 校验 `SHA256SUMS.txt`，Windows 端内置纯 Rust 进程内 ZIP 解压（不依赖 `PowerShell`/`tar.exe`/`cmd.exe`），采用同路径原子替换与失败自动回滚，零第三方动态库依赖。
  - 在 macOS 端，通过固定 Bundle Designated Requirement（`designated => identifier "dev.csan.riftshot"`）或 Apple Developer ID 签名配合原地原子替换 `.app`，升级后自动保留系统 TCC「屏幕录制」授权，无需重新授权。
- **纯 Rust 编解码、复制/保存质量偏好与命令行模式（CLI）**：
  - 内置纯 Rust 无损 RGB/RGBA PNG、保质 256 色索引 PNG8（保留原分辨率与文字锐度）、Baseline JPEG 与无损 WebP（`VP8L`）编解码，支持原生 GUI 与无头 CLI（`crop`、`annotate`、`stitch`、`beautify`、`convert`、`info`、`about`、`settings`、`update`）。
  - 在「设置」中独立配置**复制偏好质量**（默认「压缩复制」）与**保存偏好质量**（默认「原图保存」）：日常 1 次点击零干扰；按住 **`⌥`（macOS）/ `Alt`（Windows）** 点击可单次临时反选；状态栏即时反馈模式与体积，macOS 保存弹窗内置快捷切换。

## 架构总览

```text
+-------------------------------------------------------------------+
|                        平台原生极薄壳 (Thin Shell)                  |
|  [macOS: Swift / AppKit / ScreenCaptureKit / Carbon]              |
|  [Windows: Rust / Win32 / Per-Monitor DPI v2 / SDF modern_ui]     |
+---------------------------------+---------------------------------+
                                  | C ABI (`riftshot_core.h`) / Rust API
                                  v
+-------------------------------------------------------------------+
|                   共享纯 Rust 核心库 (`riftshot-core`)              |
| capture_math | annotate | stitch | codec | i18n | settings | update | ffi |
+-------------------------------------------------------------------+
```

## 快速开始

### 从 GitHub Releases 安装使用

- **macOS（Apple Silicon，macOS 14+）**：
  ```bash
  tar -xzf RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz
  mv RiftShot.app /Applications/
  xattr -dr com.apple.quarantine /Applications/RiftShot.app
  open /Applications/RiftShot.app
  # 可选：建立命令行软链
  sudo ln -sf /Applications/RiftShot.app/Contents/MacOS/RiftShot /usr/local/bin/RiftShot
  ```
- **Windows（x64）**：
  1. 解压 `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip`（绿色单文件 `RiftShot.exe`，零外部 DLL 依赖）。
  2. 双击 `RiftShot.exe` 直接在系统托盘常驻运行；如需 CLI 模式可将所在目录加入 `PATH`。

### 从源码编译单文件可执行程序

```bash
# 构建优化后的单文件 Release 程序（target/release/RiftShot 或 RiftShot.exe）
scripts/local_build.sh --release

# 启动原生托盘常驻应用（macOS 顶部状态栏 / Windows 系统托盘）
./target/release/RiftShot

# 可选：在 macOS 打包并启动 dist/RiftShot.app（含 AppIcon.icns 与独立屏幕录制权限条目）
scripts/build_macos_app.sh && open dist/RiftShot.app

# 可选：在 macOS/Linux 上交叉校验 Windows Win32 原生壳编译与 Clippy
rustup target add x86_64-pc-windows-msvc && cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings
```

> macOS 无法链接 `x86_64-pc-windows-msvc`（缺少 Windows 的 `link.exe`）。上面的 Clippy 目标检查不会生成 `RiftShot.exe`。局域网 Gitea 上已有 Windows runner 时，用 `scripts/win_ci_loop.sh` 加载 `scripts/ci.env`，把快照推到 Windows 上跑 format、Clippy、测试和 release 链接（`CARGO_TARGET_DIR` 与 sccache 放在工作区外，重复编译会复用上次产物）。本地门禁仍是 `scripts/pre_commit_check.sh`，说明见 [`docs/development.md`](docs/development.md)。

> **macOS 屏幕录制权限说明**：在终端直接运行裸二进制 `./target/release/RiftShot` 时，macOS TCC 会将屏幕录制权限归属到**父级终端应用**。请勾选对应终端应用并重启终端，或使用 `scripts/build_macos_app.sh && open dist/RiftShot.app` 以独立 App 身份获取专属权限条目（`dev.csan.riftshot`）。

### 默认快捷键（可在「设置与快捷键」中自由修改）

| 功能 | 默认 macOS | 默认 Windows |
| :--- | :--- | :--- |
| 矩形选区截图 → 打开标注编辑器 | `⌃⌘A` | `Ctrl+Alt+A` |
| 矩形选区截图 → 加入多图拼接队列 | `⌃⌘S` | `Ctrl+Alt+S` |
| 编辑器：撤销 / 重做 | `⌘Z` / `⇧⌘Z` | `Ctrl+Z` / `Ctrl+Y` |
| 编辑器：复制 / 保存 / 送入拼接器 | `⌘C` / `⌘S` / `⌘T` | `Ctrl+C` / `Ctrl+S` / `Ctrl+T` |
| 截图选区：复制光标处 `#RRGGBB` 色值 | `C` | `C` |

### CLI 命令行示例

```bash
# 手动检测更新或校验并原地安装更新（绝不自动后台更新）
./target/release/RiftShot update --check
./target/release/RiftShot update --apply

# 查看关于信息与管理多语言/历史记录/开机自启/快捷键配置
./target/release/RiftShot about --lang zh-CN
./target/release/RiftShot settings --list-languages
./target/release/RiftShot settings --set-language zh-CN --set-history-enabled true --set-shortcut capture-area="Ctrl+Shift+A"

# 查看图片格式与尺寸信息
./target/release/RiftShot info --input sample.png

# 按逻辑坐标与 2x Retina 缩放比裁剪
./target/release/RiftShot crop --input display.png --output region.png \
  --scale 2.0 --x 100 --y 50 --width 640 --height 400

# 根据 JSON 标注定义烧录标注并导出无损 WebP
./target/release/RiftShot annotate --input region.png --annotations notes.json --output annotated.webp

# 为截图添加美化装裱（内边距、圆角、深色背景预设、投影开关与 16:9 画幅）
./target/release/RiftShot beautify --input region.png --output framed.png \
  --padding 64 --radius 16 --backdrop dark --shadow true --aspect wide

# 垂直拼接多张截图（居中对齐、间距 10px、外边距 16px、深灰背景）
./target/release/RiftShot stitch --inputs shot1.png shot2.png \
  --direction vertical --alignment center --gap 10 --padding 16 \
  --background "#202225FF" --resize match-max --output stitched.png

# 格式互转（PNG 原图或 --png-compressed PNG8 / JPEG / 无损 WebP）
./target/release/RiftShot convert --input stitched.png --output stitched.jpg --quality 90
```

## 文档导航

完整文档索引请查看 [`docs/index.md`](./docs/index.md)：

- [架构与跨层边界协议](./docs/architecture.md)
- [UI 设计系统规范（`DESIGN.md`）](./DESIGN.md)
- [C ABI 与 JSON 协议规范](./docs/ffi-abi.md)
- [用户使用指南（macOS / Windows / 快捷键 / 多语言 / CLI）](./docs/user-guide.md)
- [开发、测试与构建指南](./docs/development.md)
- [全量代码审查与五阶段修复报告](./docs/full-codebase-review.md)
- [全量代码审查报告与 UX 修复方案](./docs/code-review-report.md)
- [功能路线图（FEAT-01–FEAT-06 已在 0.2.x 交付）](./docs/feature-roadmap.md)
- [增量实现 Diff 审查报告与修复验收清单](./docs/post-impl-diff-review.md)
- [新增 `i18n` 语言指南](./resources/i18n/README.md)

## 关于与许可证

- **作者**：`cSan`
- **仓库**：<https://github.com/cyhfvg/RiftShot>
- **开源协议**：[BSD 3-Clause License](./LICENSE)
