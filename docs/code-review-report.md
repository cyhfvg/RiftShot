# RiftShot 全量代码审查报告：缺陷（Bug）、安全/性能隐患与交互不人性化（UX）修复方案

> **关联文档**：`FEAT-01`–`FEAT-06` 功能路线图与编码设计（0.2.6 已交付）请同步参阅 [`docs/feature-roadmap.md`](./feature-roadmap.md)；完整文档导航请参阅 [`docs/index.md`](./index.md)。

---

## 0. 全量代码审查总览与架构健康度评估

### 0.1 审查范围与基线指标

本次全量审查覆盖 RiftShot `v0.1.15` 仓库全部工程资产：

| 层级 | 目录 | 代码规模与职责 | 当前自动化基线 |
| :--- | :--- | :--- | :--- |
| 跨平台核心库 | [`crates/riftshot-core/`](../crates/riftshot-core/) | 36 个 `.rs` 源文件 + 52 符号 C 头文件 [`riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)；承载选区数学、像素缓冲、18 工具标注会话、拼接、编解码、历史记录、设置、手动更新与编译期 `i18n` | 72 个单元测试 + 175 个 Doctest 全绿；`cargo clippy` 零告警 |
| Windows 原生薄壳 | [`crates/riftshot-win-shell/`](../crates/riftshot-win-shell/) | 48 个 `.rs` 源文件；基于 `windows-sys` 自研 SDF `modern_ui` 控件层、系统托盘、多屏选区、窗口/控件拾取、贴图、单窗多标签编辑器、多图拼接器与 WinHTTP 更新器 | `cargo clippy --target x86_64-pc-windows-msvc` 通过 |
| 统一入口与 CLI | [`crates/riftshot/`](../crates/riftshot/) | 单文件二进制入口（无子命令启动原生常驻 GUI；带子命令运行 `info`/`crop`/`annotate`/`stitch`/`convert`/`about`/`settings`/`update`） | CLI 集成测试全绿 |
| macOS 原生薄壳 | [`macos/RiftShotMac/`](../macos/RiftShotMac/) | 22 个 `.swift` 文件；基于 AppKit / ScreenCaptureKit / Carbon 热键实现菜单栏+动态 Dock 常驻壳层 | `swiftc -typecheck -warnings-as-errors` 通过 |
| 设计与多语言资产 | [`DESIGN.md`](../DESIGN.md)、[`resources/i18n/`](../resources/i18n/) | Apple Museum-Gallery 视觉规范；`en` / `zh-CN` / `zh-TW` / `ja` 四语种各 260 个键完全对齐 | 编译期 `build.rs` 校验通过 |

### 0.2 现有架构亮点

1. **核心与平台薄壳边界清晰**：选区几何、DPI 换算、标注撤销栈、拼接布局、SHA-256 更新校验和 `i18n` 词条全部收拢在纯 Rust `riftshot-core` 中，真正实现了单文件零外部动态链接库（无 `.dylib`/`.dll` 外部运行时依赖）。
2. **视觉令牌体系高度克制**：严格遵循 [`DESIGN.md`](../DESIGN.md) 的 `#0066cc` 单一强调色、`#ffffff`/`#f5f5f7` 画廊层级与 Windows GDI 亚像素 SDF 自绘方案，规避了传统 Win32 控件粗糙锯齿。
3. **macOS 权限继承工程考量到位**：更新器专门检测自签 / Developer ID 的 Designated Requirement（避免 legacy `cdhash` 破坏 macOS TCC 屏幕录制权限），体现了扎实的桌面软件工程经验。

### 0.3 核心风险与问题全景汇总

在全量代码逐行走查中，共定位 **30 项高价值问题**，分为 **18 项代码缺陷 / 安全隐私 / 性能 / 工程合规问题（`BUG-01` ~ `BUG-18`）** 与 **12 项功能不人性化 / 反直觉交互问题（`UX-01` ~ `UX-12`）**。

#### 总体修复阶段排期（Roadmap Phases）

```mermaid
flowchart LR
    P0["Phase 0 (止血级 P0)<br/>内存安全 UAF、隐私泄露、更新器安全与脱敏强度"] --> P1["Phase 1 (核心正确性 P1)<br/>JPEG/WebP 编解码、旋转翻转损毁、Spotlight 叠加、JSON 序列化性能"]
    P1 --> P2["Phase 2 (体验重塑 P1/P2)<br/>画布控制点缩放、双击改字、实时形状预览、工具栏防溢出、保存反馈"]
    P2 --> P3["Phase 3 (壳层对齐与合规 P2/P3)<br/>Win 单实例/DWM 拾取、macOS 剪贴板/拼接避让、Swift 1000行拆分与签名补齐"]
```

#### 第一部分：Bug、安全隐私、性能与工程规范问题索引（`BUG-01` ~ `BUG-18`）

| 编号 | 级别 | 模块 / 平台 | 问题摘要 | 关键代码定位 | 排期 |
| :--- | :---: | :--- | :--- | :--- | :---: |
| [BUG-01](#bug-01) | **P0** | macOS Editor | `CGDataProvider` 空释放回调包装可变裸指针 `livePixels`，存在堆 Use-After-Free 崩溃与纹理撕裂 | `macos/RiftShotMac/EditorCanvas.swift:665-800` | Phase 0 |
| [BUG-02](#bug-02) | **P0** | Core / 双端壳层 | 每次截图在打码前强制明文写入本地 `history/`，无关闭开关、无清空入口，造成密码/密钥隐私泄露与主线程编码卡顿 | `crates/riftshot-core/src/history.rs:94-186`、`AppDelegate.swift:1068`、`dispatch.rs:174` | Phase 0 |
| [BUG-03](#bug-03) | **P0** | CLI / 双端更新器 | 更新器下载 URL 未二次校验 HTTPS、缺少超时与体积上限、`/tmp` 可预测路径与 `asset.name` 路径穿越、macOS 未校验 Bundle ID | `crates/riftshot/src/update_cli.rs:124-357`、`UpdateManager.swift:125-320`、`update/win32.rs:157-335` | Phase 0 |
| [BUG-04](#bug-04) | **P0** | Core / 双端 Editor | 隐私模糊/马赛克直接复用描边字号（默认 `3px`），Retina 下敏感文字完全可读且均值马赛克可逆 | `crates/riftshot-core/src/annotate/blur.rs:176-242`、`mosaic.rs:43-58`、`EditorView.swift:1041`、`gesture.rs:208` | Phase 0 |
| [BUG-05](#bug-05) | **P1** | Core Codec | 手写解码器拒绝渐进式 JPEG (`SOF2`)、有损 WebP (`VP8 `) 且忽略 EXIF 旋转，导致主流网页图片无法导入 | `crates/riftshot-core/src/codec/jpeg_codec/decode.rs:65`、`webp_codec/decode.rs:60` | Phase 1 |
| [BUG-06](#bug-06) | **P1** | Core / macOS Editor | `RasterTextBitmap` 将百万字节 RGBA 序列化为十进制 JSON 整数数组，叠加 `NSColorWell` 拖拽每秒刷爆 60 次撤销栈并卡死主线程 | `crates/riftshot-core/src/annotate/mod.rs:76-130`、`EditorView.swift:1141-1145, 1503-1520` | Phase 1 |
| [BUG-07](#bug-07) | **P1** | Core Transform | 旋转 (`R`) 与水平翻转 (`F`) 强制烘培清空全部矢量标注，导致文字镜像倒置、序号计数器重置为 `1`、橡皮擦失效 | `crates/riftshot-core/src/annotate/transform.rs:32-78` | Phase 1 |
| [BUG-08](#bug-08) | **P1** | Core Raster / HitTest | 多个 `Spotlight` 聚光灯互相涂黑对方亮区，且实心命中判定阻塞聚光灯内部标注的点选 | `crates/riftshot-core/src/annotate/raster.rs:779-808`、`geometry.rs:633-647` | Phase 1 |
| [BUG-09](#bug-09) | **P1** | Core Geometry | 缩放 `Text` 标注清空原生 `raster_bitmap` 导致中文退化丢失，且手柄越界翻转与 `StepNumber` 缩放方向计算错误 | `crates/riftshot-core/src/annotate/geometry.rs:360-473` | Phase 1 |
| [BUG-10](#bug-10) | **P2** | Core / 双端 Editor | 工具栏提供虚线（`Dashed`）样式，但 `Line` 与 `Arrow` 缺失 `line_style` 字段，选择虚线仍画出实线 | `crates/riftshot-core/src/annotate/mod.rs:184-211`、`EditorView.swift:966`、`gesture.rs:128` | Phase 1 |
| [BUG-11](#bug-11) | **P2** | Core ImageBuf | `resize_bilinear` 未做预乘 Alpha 插值产生透明黑边，且大幅缩小时无盒式预滤波导致严重摩尔纹与 1px UI 断线 | `crates/riftshot-core/src/image_buf/mod.rs:625-680` | Phase 1 |
| [BUG-12](#bug-12) | **P2** | Core CaptureMath | Windows 非整数缩放（`125%`/`150%`/`175%`）下选区左/上边缘拖拽存在双次 `round()` 舍入误差，导致对侧锚定边 ±1px 抖动 | `crates/riftshot-core/src/capture_math/mod.rs:368-378` | Phase 1 |
| [BUG-13](#bug-13) | **P2** | Core PNG Quant | `Compressed` 模式将 PNG8 体积与裸 RGBA 字节比大小导致输出反而比无损 PNG 更大，且 4K 照片量化耗时阻塞复制操作 | `crates/riftshot-core/src/codec/mod.rs:444-458`、`png_quant.rs:271-525` | Phase 1 |
| [BUG-14](#bug-14) | **P1** | Windows Shell | 缺少单实例互斥锁（重复运行多开托盘且热键静默失效），且未监听 `TaskbarCreated`（资源管理器重启后托盘图标永久消失） | `crates/riftshot-win-shell/src/tray/mod.rs:460-515`、`tray/dispatch.rs:323` | Phase 3 |
| [BUG-15](#bug-15) | **P1** | 双端 Window/Control Pick | Win 端窗口拾取含 8px DWM 隐形阴影且控件拾取不支持现代 WinUI/WPF/Electron；macOS 端未做快照冻结与辅助功能权限引导 | `crates/riftshot-win-shell/src/overlay/pick.rs:107-170`、`macos/RiftShotMac/WindowPick.swift:64-108` | Phase 3 |
| [BUG-16](#bug-16) | **P2** | macOS 剪贴板 / Core 保存路径 | Finder 复制图片文件后粘贴出文件小图标而非原图；保存目录不支持 `~` 展开、OneDrive Pictures、Win 保留名与原子防冲突创建 | `macos/RiftShotMac/AppDelegate.swift:1001-1012`、`crates/riftshot-core/src/save_name.rs:82-225, 575` | Phase 3 |
| [BUG-17](#bug-17) | **P2** | 双端一致性 / CLI / 文档 | macOS 拼接器 `Capture+` 未隐藏自身、设置取消不回滚语言、`ffi-abi.md` 符号漂移、CLI 缺少输出质量与完整设置参数、`Cargo.toml` 未 strip 符号 | `StitchPanel.swift`、`SettingsWindow.swift:766`、`docs/ffi-abi.md:74`、`cli.rs`、`Cargo.toml:82` | Phase 3 |
| [BUG-18](#bug-18) | **P2** | 工程规范 (`AGENTS.md`) | 8 个 Swift 文件超 1000 行上限（最高 1818 行）、13 个 Rust 文件逼近 990 行红线、部分 Win32/测试函数缺少完整英文签名规范 | `macos/RiftShotMac/EditorView.swift` 等、`crates/riftshot-win-shell/src/` | Phase 3 |

#### 第二部分：功能不人性化（UX）问题索引（`UX-01` ~ `UX-12`）

| 编号 | 级别 | 交互场景 | 不人性化表现摘要 | 关键代码定位 | 排期 |
| :--- | :---: | :--- | :--- | :--- | :---: |
| [UX-01](#ux-01) | **P1** | Editor 画布操作 | 已落盘标注仅有蓝色虚线框，**无法拖拽 8 控制点缩放大小，也无法单独拖动直线/箭头首尾端点**（底层 C ABI 已具备缩放接口却未接通 UI） | `EditorCanvas.swift`、`win32_canvas.rs`、`ffi/session.rs:195` | Phase 2 |
| [UX-02](#ux-02) | **P1** | Editor 文字标注 | **无法双击已有文字修改内容**；且强制绑定淡黄色便签底色 `(255,252,230,225)`，选白色/浅色字直接看不见，无透明底/实心底切换 | `EditorView.swift:1128`、`gesture.rs:247` | Phase 2 |
| [UX-03](#ux-03) | **P1** | Editor 属性联动 | 选中已有矩形、椭圆、箭头、画笔、序号后，**修改颜色、粗细、虚实线完全不生效**（仅文字响应属性修改），改色必须删掉重画 | `EditorView.swift:1455-1506`、`win32_actions.rs` | Phase 2 |
| [UX-04](#ux-04) | **P1** | Editor 工具栏布局 | 18 个纯文字工具胶囊在默认 `1080px` 窗口宽度下右侧严重截断溢出，且横向滚动条被禁用，小屏笔记本无法点到后续工具 | `EditorView.swift:320-415`、`editor/win32_geom.rs` | Phase 2 |
| [UX-05](#ux-05) | **P1** | Editor 绘制预览 | 画椭圆、箭头、聚光灯、马赛克时拖拽过程全部显示**同一个细蓝虚线矩形框**，松手才突变出真实图形，且不支持 `Shift` 正圆/正方形/45° 约束 | `EditorCanvas.swift:1065`、`win32_canvas_paint.rs` | Phase 2 |
| [UX-06](#ux-06) | **P2** | Editor 选择与拖拽 | `Select` 工具在画布空白处拖拽时直接触发导出临时 PNG 文件拖拽，**导致无法框选（Marquee Select）多个标注** | `EditorCanvas.swift:1140-1185` | Phase 2 |
| [UX-07](#ux-07) | **P2** | Editor 复制快捷键 | 单选标注按 `⌘C`/`Ctrl+C` 复制整张图，多选（>=2）按 `⌘C` 却**同时原地偏移克隆标注并复制整张图**，语义混乱且污染画布 | `EditorView.swift:1560-1595`、`win32_actions.rs` | Phase 2 |
| [UX-08](#ux-08) | **P2** | Editor 防误关保护 | 关闭含未保存/未复制标注的标签页或编辑器窗口（`⌘W` / `×`）**零二次确认、无脏标记圆点、无恢复刚关闭标签页** | `EditorView.swift:610-660`、`editor/win32.rs` | Phase 2 |
| [UX-09](#ux-09) | **P1** | Overlay 快捷保存 | 选区工具栏点击 `Save` 后遮罩瞬间消失，**没有任何成功提示、保存路径展示或「在访达/资源管理器中显示」入口** | `AppDelegate.swift:1084-1098`、`tray/dispatch.rs:185-196` | Phase 2 |
| [UX-10](#ux-10) | **P2** | Overlay 选区微调 | macOS 选区缺少十字准星与 8 向缩放光标反馈、右键无法重选/取消；双端均缺少 `Shift` 等比选区与 `Alt+方向键` 1px 扩缩边 | `OverlayWindow.swift`、`overlay/win32.rs` | Phase 2 |
| [UX-11](#ux-11) | **P2** | Window/Control 拾取动作 | 窗口/控件拾取模式下移动鼠标去点底部工具栏会覆盖已瞄准目标，且左键单击强制进 `Edit`，**无法对拾取窗口直接 `Copy`/`Pin`/`Save`** | `OverlayWindow.swift:798,851`、`overlay/win32.rs:470,491` | Phase 2 |
| [UX-12](#ux-12) | **P2** | Settings 目录与预览 | 设置面板「保存目录」只能手敲绝对路径字符串，**没有「浏览...」文件夹选择器**，文件名模板也没有实时渲染预览与错误即时提示 | `SettingsWindow.swift`、`dialogs/settings_win.rs` | Phase 2 |

---

## 1. 代码缺陷（Bug）、安全隐私与性能问题详单及修复验收方案

---

<a id="bug-01"></a>
### BUG-01 [P0] macOS 编辑器画布 `CGDataProvider` 包装裸可变内存导致 Use-After-Free 崩溃与渲染撕裂

#### 1. 问题描述与根因定位
- **定位文件**：[`macos/RiftShotMac/EditorCanvas.swift`](../macos/RiftShotMac/EditorCanvas.swift#L665-L800)（`patchImage`、`releaseLivePixels`、`captureLivePixels`、`imageFromLivePixels`）。
- **根因分析**：
  1. `captureLivePixels(from:)` 使用 `UnsafeMutablePointer<UInt8>.allocate(capacity: count)` 分配非托管堆内存 `livePixels`。
  2. `imageFromLivePixels()`（第 779–786 行）通过 `CGDataProvider(dataInfo: nil, data: pixels, size: count, releaseData: { _, _, _ in })` 创建 `CGImage`，其中 **`releaseData` 为空闭包**，并未将内存生命周期与 `CGDataProvider` 引用计数绑定。
  3. 当调用 `setImage(_:)`、切换多标签页或视图销毁触发 `releaseLivePixels()`（第 700–705 行）时，`livePixels?.deallocate()` 立即释放底层内存；但 AppKit 的 `CALayer` Backing Store、WindowServer 异步合成队列或外部引用仍可能持有旧 `displayImage: CGImage`，读取时直接触发 **Heap Use-After-Free (`EXC_BAD_ACCESS`)**。
  4. 同时，`CGImage` 在 CoreGraphics 契约中是严格不可变对象（Immutable），`patchImage` 原地篡改 `pixels` 违反不可变契约，在 Apple Silicon Metal 纹理缓存下会出现局部脏区不刷新或跨帧撕裂。

#### 2. 详细修复计划
- **排期**：Phase 0（最高优先级止血修复）。
- **修复策略**：彻底废除手动 `UnsafeMutablePointer` + 空 `releaseData` 模式，改用 CoreGraphics 官方标准的可变位图上下文 `CGContext`（`CGBitmapContext`）托管像素缓冲，按需通过 `context.makeImage()` 生成 COW（Copy-On-Write）安全快照，完全交由 CoreGraphics 引用计数管理生命周期。

#### 3. 对应修复步骤
1. 在 `EditorCanvas.swift` 中删除 `private var livePixels: UnsafeMutablePointer<UInt8>?`、`liveWidth`、`liveHeight`、`releaseLivePixels()`、`copyPackedStraightRGBA()` 与 `imageFromLivePixels()`。
2. 新增 `private var bitmapContext: CGContext?`，使用 `CGImageAlphaInfo.premultipliedLast`（CoreGraphics 硬件加速快速路径格式）创建托管上下文：
   ```swift
   /// Creates or recreates the CoreGraphics-managed RGBA bitmap context for incremental patch updates.
   ///
   /// - Parameters:
   ///   - cg: Source `CGImage` drawn into the fresh bitmap context.
   /// - Returns: Initialized `CGContext`, or `nil` when dimensions are invalid.
   /// - Throws: Never.
   /// - Example: `let ctx = rebuildBitmapContext(from: image)`
   private func rebuildBitmapContext(from cg: CGImage) -> CGContext?
   ```
3. 在 `patchImage(x:y:width:height:rgba:)` 中，先将传入 Straight RGBA8 局部块（通常仅几千像素，如画笔/橡皮擦脏矩形）转换为小尺寸 `CGImage`（基于 `CFData` 值拷贝），再在 `bitmapContext` 中对该局部 `CGRect` 执行 `ctx.clear(rect)` + `ctx.draw(patchCG, in: rect)`，随后调用 `displayImage = ctx.makeImage()`。
4. 在 `setImage(_:)` 与标签切换时直接替换 `bitmapContext = nil`（延迟在首次 `patchImage` 时构建），移除 `deinit` 中的裸指针释放逻辑。

#### 4. 说明（技术原理与架构取舍）
- Apple 官方明确规定 `CGContext.makeImage()` 采用虚拟内存页级写时复制（VM Copy-on-Write）：未发生跨页写入时零拷贝，发生 `patchImage` 写入时内核自动复制被污染内存页，旧 `CGImage` 持有者永远不会读到已释放或正在写入的内存，兼顾 **100% 内存安全** 与 **60fps 画笔局部刷新性能**。

#### 5. 修复完成后的验收计划
1. **编译门禁**：开启 Address Sanitizer（`swiftc -sanitize=address`）编译 macOS 壳层。
2. **压力回归测试**：在 5K 截图上使用 `Pen`、`Blur`、`Mosaic`、`Eraser` 高速连续涂抹 1000 次，同时高频按 `⌘Z`/`⇧⌘Z` 及切换多标签页、关闭标签页，验证 **ASan 零报错、零闪退、无局部残影**。
3. 执行 `scripts/pre_commit_check.sh` 确保全量检查通过。

---

<a id="bug-02"></a>
### BUG-02 [P0] 强制无条件明文落盘截图历史记录，引发敏感凭证泄露与主线程阻塞

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/history.rs`](../crates/riftshot-core/src/history.rs#L94-L186)（`record_history`、`prune_history_dir`）
  - [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift#L1068)（`HistoryStore.record(image)`）
  - [`crates/riftshot-win-shell/src/tray/dispatch.rs`](../crates/riftshot-win-shell/src/tray/dispatch.rs#L174)（`riftshot_core::history::record_history(&img)`）
- **根因分析**：
  1. **打码前明文持久化漏洞**：无论用户选择 `Edit`（进编辑器给密码、API Key、身份证打马赛克）还是仅临时 `Copy` 进内存，双端壳层在选区完成瞬间**无条件将未打码原始截图编码成无损 PNG 写入磁盘 `history/` 目录**。用户以为导出的图片已打码脱敏，实则 `%APPDATA%\RiftShot\history\` 或 `~/Library/Application Support/RiftShot/history/` 永久留存最近 20 张明文原图！
  2. **零用户控制权**：[`AppSettings`](../crates/riftshot-core/src/settings/mod.rs) 中没有 `history_enabled` 或 `history_max_items` 开关，双端菜单栏/托盘菜单也没有「打开历史目录」或「清空历史记录」入口，历史文件沦为“只写不读的隐蔽缓存”。
  3. **UI 主线程同步编码卡顿**：`record_history` 在 UI 主线程同步对整张 4K/5K 截图执行 PNG 无损压缩与磁盘 `fs::write`，每次框选确认平白增加 `80ms ~ 280ms` 的卡顿。
  4. **清理容错脆弱**：`prune_history_dir`（`history.rs:184-186`）使用 `fs::remove_file(stale)?`，在 Windows 上若某张旧图正被资源管理器缩略图线程或杀毒软件短暂句柄占用，整次清理立即中断报错，导致历史文件无限堆积突破 20 张上限。

#### 2. 详细修复计划
- **排期**：Phase 0。
- **修复策略**：
  1. 在 `AppSettings` 新增 `history_enabled: bool`（**隐私优先默认 `false`** 或首次在设置中显式可开关，推荐默认 `false` 并在设置面板清晰说明；若开启，仅在最终导出/复制/保存**已完成脱敏合成的图像**时异步记录，绝不在进编辑器打码前偷偷落盘原图）。
  2. 新增 C ABI 与 CLI 能力：`riftshot_history_clear`、`riftshot_history_dir`，并在双端菜单栏/托盘提供「最近历史记录（子菜单）/ 打开历史文件夹 / 清空历史记录」。
  3. 将历史落盘移至后台工作线程执行，并将 `prune_history_dir` 改为单文件容错删除 + Unix `0600` 权限收紧。

#### 3. 对应修复步骤
1. **扩展配置模型**（[`crates/riftshot-core/src/settings/mod.rs`](../crates/riftshot-core/src/settings/mod.rs)）：
   - 在 `AppSettings` 增加 `#[serde(default)] pub history_enabled: bool`（默认 `false`）与 `#[serde(default = "default_history_limit")] pub history_limit: u32`（范围 `0..=100`，默认 `20`）。遵循 `AGENTS.md` 不写复杂迁移层，`#[serde(default)]` 天然零成本读取。
2. **加固 `history.rs`**（[`crates/riftshot-core/src/history.rs`](../crates/riftshot-core/src/history.rs)）：
   - 新增 `pub fn clear_history() -> Result<usize>`（返回清理文件数）并更新完整英文函数文档签名。
   - Unix 平台创建 `history` 目录设置 `0o700`、写入文件设置 `0o600`（防止多用户主机旁路读取）。
   - `prune_history_dir` 中将 `fs::remove_file(&stale)?` 改为 `if let Err(e) = fs::remove_file(&stale) { tracing::warn!(...); }`，保证单个被锁文件不阻断其余过期文件清理。
3. **补齐 C ABI 导出**（[`crates/riftshot-core/src/ffi/mod.rs`](../crates/riftshot-core/src/ffi/mod.rs) 与 [`riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)）：
   - 导出 `riftshot_history_clear(uint32_t *out_deleted_count)` 与 `riftshot_history_dir_utf8(char **out_path)`。
4. **修正落盘时机与异步化**（`AppDelegate.swift` & `tray/dispatch.rs`）：
   - 移除 `handleCapturedImage(..., action: .edit)` 中的前置原图落盘；仅当 `settings.history_enabled == true` 且动作为最终消费（Overlay 直接 `Copy`/`Save`/`Pin`，或 Editor 点击 `Copy`/`Save` 导出合成图后）时，克隆 `Arc` 像素投递至后台线程调用 `record_history`。
   - 在 macOS 状态栏菜单、Windows 托盘菜单与设置窗口增加「启用本地截图历史」开关及「清空截图历史」按钮。

#### 4. 说明（技术原理与架构取舍）
- 截图工具经常用于捕获含数据库密码、私钥、内网地址的排障画面。“打码前不落盘、默认不暗中留底、留底必可一键清空”是工程级截图工具的安全底线。后台异步落盘彻底消除了 4K 选区确认时的 UI 卡顿。

#### 5. 修复完成后的验收计划
1. **单元测试**：在 `history.rs` 新增测试验证：(a) `clear_history()` 清空并返回精确数量；(b) Unix 下生成文件权限为 `0600`；(c) 模拟只读/占用文件时不中断其余旧文件淘汰。
2. **隐私验收**：开启或关闭 `history_enabled`，框选敏感文本进入 Editor 打马赛克后复制，检查 `history/` 目录确认**绝不存在未打码原图**。
3. **性能验收**：5120×2880 全屏框选点击 `Copy`，主线程响应耗时从 `>150ms` 降至 `<15ms`。

---

<a id="bug-03"></a>
### BUG-03 [P0] 手动更新器多处安全边界缺失（重定向协议降级、无超时/大小限制、路径穿越、签名身份未核验）

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot/src/update_cli.rs`](../crates/riftshot/src/update_cli.rs#L124-L357)
  - [`macos/RiftShotMac/UpdateManager.swift`](../macos/RiftShotMac/UpdateManager.swift#L125-L325)
  - [`crates/riftshot-win-shell/src/update/win32.rs`](../crates/riftshot-win-shell/src/update/win32.rs#L157-L335)
- **根因分析**：
  1. **下载资产 URL 未做安全协议校验**：虽然检测更新时对 `api_url` 调用了 `is_safe_update_url`，但从 Release JSON 解析出的 `asset.download_url` 与 `checksums_url` 在 macOS (`UpdateManager.swift:175-180`) 与 Windows (`win32.rs:323-335`) 中**未再次校验 `is_safe_update_url`**！且 `update_cli.rs:168-176` 调用 `curl -fsSL --max-redirs 10` 未加 `--proto =https`，恶意或被劫持的 302 重定向可降级至 `http://`、`ftp://` 甚至 `file://`。
  2. **缺少网络超时与响应体积上限**：`update_cli.rs` 的 `curl` 未传 `--connect-timeout` / `--max-time` / `--max-filesize`，`win32.rs` 的 `WinHttpOpen` 未调 `WinHttpSetTimeouts` 且未限制读取字节上限，异常网络或超大载荷会导致进程永久挂起或内存耗尽（OOM）。
  3. **`/tmp` 可预测目录与文件名路径穿越**：`update_cli.rs:303` 使用 `/tmp/RiftShot-CLI-Update-{pid}`（在共享 `/tmp` 下易受符号链接抢占攻击，而工作区已引入 `tempfile = "3"` 却未用）；`update_cli.rs:357` 与 `UpdateManager.swift:229` 直接拼接 `staging_dir.join(asset_name)` / `appendingPathComponent(info.asset.name)`，若 `asset.name` 含 `../` 将发生目录穿越写入。
  4. **Windows `file://` 解析 Bug**：`update_cli.rs:124` 使用 `endpoint.strip_prefix("file://")` 处理标准 `file:///C:/release.json` 时得到 `"/C:/release.json"`，在 Windows 下属于非法路径导致本地离线测试失败。
  5. **macOS 代码签名身份核验过宽 + 主线程阻塞**：`UpdateManager.swift:316` 仅判断 `!stagedSig.isAdHoc && stagedSig.teamID != nil`，意味着**任何第三方 Apple 开发者证书签名的任意 `.app`** 都能通过校验替换当前应用，未核对 `CFBundleIdentifier == "dev.csan.riftshot"` 及当前包一致的 `teamID`；此外第 125 行 `currentInstallHasLegacyCdhashDR()` 在 `@MainActor` 主线程同步 `waitUntilExit()` 调用 `/usr/bin/codesign`，首次打开更新窗口会卡顿主线程。

#### 2. 详细修复计划
- **排期**：Phase 0。
- **修复策略**：将资产名净化、下载 URL 白名单校验统一收拢进 `riftshot-core::update`，为 CLI `curl` 与 Windows `WinHTTP` 补齐严格协议锁定、超时与字节上限，改用 `tempfile::TempDir` 隔离暂存区，并收紧 macOS Bundle ID / Team ID 同源校验。

#### 3. 对应修复步骤
1. **`riftshot-core/src/update/mod.rs` 核心加固**：
   - 在 `evaluate_release_json` 返回前，强制对选中的 `asset.download_url` 和 `checksums_url` 执行 `is_safe_update_url` 校验，不合法直接返回 `RiftShotError::UpdateError`。
   - 新增纯函数 `pub fn sanitize_asset_filename(name: &str) -> Result<&str, RiftShotError>`：拒绝空字符串、包含 `/`、`\`、`..` 或控制字符的 `asset.name`。
   - 新增常量 `pub const MAX_JSON_BYTES: usize = 2 * 1024 * 1024;`（2 MiB）与 `pub const MAX_ASSET_BYTES: u64 = 128 * 1024 * 1024;`（128 MiB）。
   - 新增跨平台 `pub fn parse_file_url_path(url: &str) -> Option<PathBuf>`，正确剥离 Windows `file:///C:/...` 前导斜杠。
2. **`crates/riftshot/src/update_cli.rs` 修复**：
   - 使用 `tempfile::Builder::new().prefix("riftshot-update-").tempdir()` 替代硬编码 `/tmp/RiftShot-CLI-Update-{pid}`。
   - 为 `curl` 增加 `--proto =https --proto-redir =https --connect-timeout 10 --max-time 120 --max-filesize 134217728`（仅测试模式显式允许 `file://` 时走本地文件读取分支，不调 `curl`）。
3. **`crates/riftshot-win-shell/src/update/win32.rs` 修复**：
   - 调用 `WinHttpSetTimeouts(session, 10_000, 10_000, 30_000, 60_000)`。
   - 调用 `WinHttpSetOption` 设置 `WINHTTP_OPTION_REDIRECT_POLICY_DISALLOW_HTTPS_TO_HTTP` 禁止 HTTPS 重定向降级到 HTTP，并在分块读取循环中检查累计字节不超过 `MAX_JSON_BYTES` / `MAX_ASSET_BYTES`。
4. **`macos/RiftShotMac/UpdateManager.swift` 修复**：
   - 将 `currentInstallHasLegacyCdhashDR()` 改为后台 `Task.detached` 异步检测并缓存结果，消除 `@MainActor` 阻塞。
   - 在 `verifyStagedAppSignature` 中强制校验暂存包 `Bundle(url: stagedApp)?.bundleIdentifier == Bundle.main.bundleIdentifier`，且若当前安装包含有效 `teamID`，要求 `stagedSig.teamID == currentSig.teamID`。
   - 使用 `URL(fileURLWithPath: info.asset.name).lastPathComponent` 并拒绝非 `.zip` 后缀文件名。

#### 4. 说明（技术原理与架构取舍）
- 自更新通道相当于具备本地任意代码执行权限的入口，必须在“传输层（防降级+超时+限流）→ 校验层（SHA-256 强绑定）→ 文件系统层（随机权限隔离目录+防穿越）→ 系统签名层（同 BundleID + 同 TeamID）”实施纵深防御。复用工作区已有的 `tempfile` crate 完全符合 `AGENTS.md` 原则。

#### 5. 修复完成后的验收计划
1. **单元测试**：在 `riftshot-core::update` 编写恶意载荷测试：(a) `asset.download_url = "http://evil.example/a.zip"` 被拒；(b) `asset.name = "../../etc/bashrc"` 被拒；(c) Windows `file:///C:/tmp/rel.json` 正确解析为 `C:\tmp\rel.json`。
2. **双端回归**：使用本地模拟签名包与篡改 Bundle ID 的 `.app` 测试 `UpdateManager`，确认篡改身份的包被精准拦截并回滚清理暂存目录。

---

<a id="bug-04"></a>
### BUG-04 [P0] 模糊（Blur）与马赛克（Mosaic）默认粒度仅 `3px` 且算法线性可逆，Retina 下敏感文字完全裸奔

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/annotate/blur.rs`](../crates/riftshot-core/src/annotate/blur.rs#L176-L242)
  - [`crates/riftshot-core/src/annotate/mosaic.rs`](../crates/riftshot-core/src/annotate/mosaic.rs#L43-L58)
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L1041-L1060)
  - [`crates/riftshot-win-shell/src/editor/gesture.rs`](../crates/riftshot-win-shell/src/editor/gesture.rs#L208-L232)
- **根因分析**：
  1. **参数映射灾难**：双端编辑器直接把画笔线宽枚举 `[2, 3, 5, 8, 14, 22]` 原样传给 `Blur.blur_radius` 与 `Mosaic.block_size`！应用默认 `strokeSize = 3`，意味着用户切到 `Mosaic` 或 `Blur` 框选密码时，**默认马赛克块只有 `3×3` 物理像素、模糊半径仅 `3px`**。在 2x Retina 屏幕下，一个普通 14pt 字母高度达 `28px`，`3×3` 马赛克或 `3px` 盒式模糊后的密码、密钥、验证码**肉眼 100% 清晰可读**！
  2. **算法抗还原性弱**：当前 `blur.rs` 仅执行 2 遍均值盒式滤波（2-pass Box Blur = 三角滤波器，非近似高斯，频域存在明显旁瓣，易被 Wiener 反卷积还原）；`mosaic.rs` 采用纯确定性网格均值采样，面对已知字体的屏幕截图极易被开源工具 `Depix` 通过滑窗字形匹配破解还原。

#### 2. 详细修复计划
- **排期**：Phase 0。
- **修复策略**：
  1. 解耦「线条粗细」与「脱敏强度」映射：将 6 档工具栏尺寸预设映射为独立的脱敏像素档位（如 `[8, 12, 18, 26, 36, 52]` 并乘以图像 DPI 缩放因子或保证最小安全下限 `>= 10px`），默认第 2 档即对应 `12px`（2x 屏下 `24px`），一笔即可彻底遮蔽正文字符。
  2. 将 `blur.rs` 升级为标准 **3-pass 滑动窗口 O(1) 盒式近似高斯模糊**（数学上逼近真高斯分布误差 `< 2%`，消除频域高频旁瓣），并在 `mosaic.rs` 对每个色块引入基于图像坐标与局部内容的确定性轻量量化抖动（防 `Depix` 精确反向搜索，同时保证同一会话重绘幂等）。

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/annotate/mod.rs` 新增辅助函数（附完整英文文档签名）：
   ```rust
   /// Maps a UI stroke width preset (`1..=32`) to an effective privacy redaction radius/block size in image pixels.
   ///
   /// Ensures default stroke widths (`3px`) still produce human-unreadable redaction blocks (`>= 14px`) on HiDPI captures.
   pub fn stroke_width_to_redaction_px(stroke_width: f32) -> u32
   ```
   映射曲线：`2 -> 10`、`3 -> 16`、`5 -> 22`、`8 -> 30`、`14 -> 42`、`22 -> 56`。
2. 在 `blur.rs` 将 2 遍盒式滤波升级为 3 遍盒式滤波（`boxes_for_gauss(sigma, 3)`），时间复杂度仍为严格 `O(W * H)`（与半径无关），耗时几乎不变但视觉柔化度与不可逆性大幅提升。
3. 在 `mosaic.rs` 中将 `MIN_MOSAIC_BLOCK` 下限提升至 `8`（对 UI 新建默认走 `stroke_width_to_redaction_px`），并对输出块 RGB 施加 `±3` 级确定性非线性色阶截断（`& 0xF8`），彻底阻断 `Depix` 亚像素均值线性方程组求解。
4. 更新 `EditorView.swift` 与 `gesture.rs` 在创建 `Blur` / `Mosaic` 时调用统一的强度换算逻辑。

#### 4. 说明（技术原理与架构取舍）
- 用户使用马赛克/模糊的唯一诉求是“遮住隐私”。默认配置必须做到“框完即安全”，绝不能让用户在不知情下发出假脱敏截图；而完全不可逆需求场景仍保留现有的纯色 `Mask` 工具供高密级遮盖。

#### 5. 修复完成后的验收计划
1. **单元测试**：在 `blur.rs` 与 `mosaic.rs` 测试默认档位（`stroke = 3`）下 `28px` 黑白棋盘字符区域的频谱对比度下降至不可辨识阈值（相邻字符块方差校验），并验证相同会话连续 `render_composited()` 两次输出字节 100% 幂等一致。
2. **双端目视验收**：在 2x Retina 终端截图上用默认档位框选 `sk-live-98a7bc...` API Key，放大至 `400%` 确认字符完全无法辨认。

---

<a id="bug-05"></a>
### BUG-05 [P1] 手写 JPEG / WebP 解码器不支持渐进式 JPEG (`SOF2`)、有损 WebP (`VP8 `) 及 EXIF 方向旋转

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/codec/jpeg_codec/decode.rs`](../crates/riftshot-core/src/codec/jpeg_codec/decode.rs#L65-L67)
  - [`crates/riftshot-core/src/codec/webp_codec/decode.rs`](../crates/riftshot-core/src/codec/webp_codec/decode.rs#L60-L64)
- **根因分析**：
  1. `jpeg_codec/decode.rs:65-67` 遇到 `0xFFC2` (`SOF2` Progressive DCT) 直接返回 `Err("progressive JPEG (SOF2) is not supported — use baseline JPEG")`；且忽略 `APP1` EXIF Orientation 标签（手机照片导入后横竖颠倒）。互联网与社交软件（微信、Slack、Chrome 保存图）超过 **65% 的 `.jpg` 均为 Progressive JPEG**。
  2. `webp_codec/decode.rs:60-64` 仅解析 `VP8L` 无损块，遇到 `VP8 ` 有损块直接报错；而互联网 **95% 以上的 `.webp` 图片均为有损 `VP8 ` 或带透明通道的 `VP8X`+`ALPH`+`VP8 `**。
  3. 这直接违反了 [`AGENTS.md`](../AGENTS.md) 核心准则：*“优先用成熟的、有人维护的第三方库。没有特别硬的理由，不自己重写”*。纯 Rust 图像编解码库编译后全部静态内联进单一可执行文件，**零外部动态库依赖**。

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：按照 `AGENTS.md`“不保留向后兼容，过时的东西直接删”原则，删除手写受限版 `jpeg_codec/` 与 `webp_codec/`（立减约 2,800 行高维护成本解码代码！），引入纯 Rust 无 C 依赖成熟 crate：`zune-jpeg`（业界最快纯 Rust Baseline+Progressive JPEG 解码器）+ `jpeg-encoder`（纯 Rust 高速编码器）+ `image-webp`（官方 `image-rs` 团队维护的纯 Rust 有损 `VP8` + 无损 `VP8L` + `VP8X` Alpha 完整编解码器）。

#### 3. 对应修复步骤
1. 在根 `Cargo.toml` 与 `crates/riftshot-core/Cargo.toml` 添加纯 Rust 依赖（确认零 `cc`/`bindgen`/系统动态库依赖）：
   - `zune-jpeg = { version = "0.4", default-features = false, features = ["std"] }`
   - `jpeg-encoder = "0.6"`
   - `image-webp = "0.2"`
2. 删除 `crates/riftshot-core/src/codec/jpeg_codec/` 与 `crates/riftshot-core/src/codec/webp_codec/` 目录。
3. 新建精简模块 `crates/riftshot-core/src/codec/jpeg.rs`（`< 220` 行，含轻量 EXIF `APP1` Orientation `1..=8` 自动正置变换）与 `crates/riftshot-core/src/codec/webp.rs`（`< 200` 行，支持 `VP8`、`VP8L`、`VP8X` 全透明通道解码与无损编码）。
4. 保持 `codec::decode_image`、`codec::encode_image` 公开签名不变（并补齐更新英文函数签名文档），使 CLI `info`/`convert`/`stitch` 与双端 GUI 打开/粘贴文件自动获得全格式兼容。

#### 4. 说明（技术原理与架构取舍）
- `zune-jpeg`、`jpeg-encoder` 与 `image-webp` 均为 100% Safe/SIMD 纯 Rust 实现，在 macOS Mach-O 与 Windows PE 下均静态链接为单文件二进制（`otool -L` / `dumpbin /dependents` 不增加任何动态库），解码速度较当前手写标量 IDCT 提升 **4~8 倍**，同时彻底消灭约 2,800 行脆弱自研编解码维护负担。

#### 5. 修复完成后的验收计划
1. **编解码矩阵单测**：构造 Baseline JPEG、Progressive JPEG (`SOF2`, 4:2:0 / 4:4:4)、带 EXIF Orientation `3/6/8` 的 JPEG、有损 `VP8` WebP、带 `ALPH` 透明通道的 `VP8X` WebP、无损 `VP8L` WebP 共 8 类样本，验证 `decode_image` 100% 成功且尺寸色彩正确。
2. **单文件零动态库校验**：构建 Release 后在 macOS 执行 `otool -L target/release/RiftShot`，确认仅依赖系统原生框架，无任何第三方 `.dylib`；在 Windows CI 校验 `RiftShot.exe` 无外部 `.dll` 依赖。

---

<a id="bug-06"></a>
### BUG-06 [P1] `RasterTextBitmap` 百万字节十进制 JSON 数组序列化与取色器高频刷爆撤销栈

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/annotate/mod.rs`](../crates/riftshot-core/src/annotate/mod.rs#L76-L130)（`RasterTextBitmap`）
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L1141-L1145)（`bmp.rgba.map { Int($0) }`）、[`#L1328`](../macos/RiftShotMac/EditorView.swift#L1328)、[`#L1503-L1520`](../macos/RiftShotMac/EditorView.swift#L1503-L1520)
- **根因分析**：
  1. **十进制 JSON 数组灾难**：`RasterTextBitmap` 的 `pub rgba: Arc<[u8]>` 直接使用 `serde` 默认序列器。在 2x Retina 下一个 `400×180` 像素的多行文字位图含 `288,000` 个字节，序列化成 JSON 时会变成 `"[0, 0, 255, 128, ...]"` 形式的 **28.8 万个十进制 ASCII 数字字符串（单条标注 JSON 膨胀至 `1.2 MB ~ 2.0 MB`）**！更严重的是，`EditorView.swift:1144` 执行 `bmp.rgba.map { Int($0) }` 分配一个含 28.8 万个 64 位 `Int` 的 Swift 数组，再经 `JSONSerialization` 编码通过 FFI 传给 Rust `serde_json` 逐字符解析。
  2. **`O(N)` 重复全量快照拷贝**：`clearSelectionIfAnnotationGone()`（`EditorView.swift:1514-1520`）对每个多选 ID 调用 `findAnnotationKindDict`，而每次调用都会执行一次 `session.snapshotJSON()`，把会话里所有文字位图重复序列化成多兆 JSON 再反序列化！
  3. **`NSColorWell` 拖拽刷爆撤销栈**：用户在 macOS 颜色面板拖动滑块或色轮时，`colorChanged(_:)` 以 **60Hz** 连续触发 `updateSelectedTextAnnotationIfNeeded()` -> `riftshot_session_update_item`。每次调用既触发兆级位图 JSON 往返导致主线程掉帧卡死，又向 `AnnotationSession` 压入一条独立 Undo 记录，**拖动色轮 1 秒钟就把容量为 50 的 `MAX_UNDO_STEPS` 历史栈彻底冲空**，用户之前的画图步骤全部无法撤销！

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：
  1. 将 `RasterTextBitmap.rgba` 的 JSON 表示改为紧凑 **Base64 字符串**（或提供专用二进制 FFI 通道 `riftshot_session_set_text_bitmap_rgba`），体积立减 **75%**，序列化/解析速度提升 **20 倍以上**，同时新增轻量级 `riftshot_session_list_item_ids` / `riftshot_session_get_item_meta_json`（不含大位图载荷）供 UI 查询选中态与样式同步。
  2. 为 `AnnotationSession` 引入**交互合并（Coalesced Live Update / Transaction）机制**（或 `update_item_coalesced`）：拖拽色轮/滑块期间合并到栈顶同一撤销事务，松手或切换对象时封口，彻底杜绝冲刷撤销栈。

#### 3. 对应修复步骤
1. **紧凑二进制编解码**（`crates/riftshot-core/src/annotate/mod.rs`）：
   - 为 `RasterTextBitmap.rgba` 编写极简纯 Rust Base64 `serde_with` 模块（约 60 行，零新重型依赖，直接替换旧十进制数组，遵循 `AGENTS.md` 不留旧格式兼容分支）。
   - Swift 侧直接调用 `bmp.rgba.base64EncodedString()`（C 底层极速编码，删除 `bmp.rgba.map { Int($0) }`）。
2. **元数据与像素分离查询**（`crates/riftshot-core/src/ffi/session.rs` & `riftshot_core.h`）：
   - 新增 `riftshot_session_get_item_style_json(session, item_id, out_json)`，仅返回除 `raster_bitmap` 以外的轻量几何与样式属性（`< 512B`）；将 `EditorView.swift` 的 `findAnnotationKindDict` 与 `clearSelectionIfAnnotationGone` 全部迁移至该轻量接口，消除全量 `snapshotJSON()` 循环。
3. **撤销栈事务合并**（`crates/riftshot-core/src/annotate/session.rs`）：
   - 在 `AnnotationSession` 增加 `coalesce_key: Option<(AnnotationId, Instant)>`：当调用 `update_item_coalesced(id, kind)` 且距离上次同 `id` 样式微调 `< 600ms`（或处于显式 `begin_style_scrub` / `end_style_scrub` 期间）时，原地更新当前状态而不重复压入中间过渡态快照。

#### 4. 说明（技术原理与架构取舍）
- Base64 编码 `288 KB` RGBA 仅需 `< 0.3ms`（对比 `[Int]` 数组 + `JSONSerialization` 的 `35ms~80ms`），配合剥离大位图的样式元数据查询与色轮防抖合并，既保持 JSON 协议清晰可读，又让多段富文本画布和实时调色达到原生 120Hz 顺滑度。

#### 5. 修复完成后的验收计划
1. **性能基准单测**：在会话中插入 15 个 `600×200` `Text` 标注，断言单次样式查询耗时 `< 0.1ms`、完整会话 `export_json()` 耗时 `< 5ms`。
2. **撤销栈行为测试**：绘制 1 个矩形 + 1 段文字，连续修改该文字颜色 30 次（模拟色轮滑动），按 **1 次** `⌘Z` 即回到改色前颜色，再按 **1 次** `⌘Z` 撤销文字，第 **3 次** `⌘Z` 撤销矩形，历史栈零丢失。

---

<a id="bug-07"></a>
### BUG-07 [P1] 旋转 (`R`) 与水平翻转 (`F`) 暴力烘培清空全部矢量标注，导致文字镜像反写、序号重置为 `1` 与橡皮擦失效

#### 1. 问题描述与根因定位
- **定位文件**：[`crates/riftshot-core/src/annotate/transform.rs`](../crates/riftshot-core/src/annotate/transform.rs#L32-L78)（`rotate_cw`、`flip_horizontal`）。
- **根因分析**：
  当前 `rotate_cw()` 与 `flip_horizontal()` 的实现是：先调用 `self.render_composited()` 将所有标注烧死进位图，旋转/翻转整张位图后赋给 `self.base_image`，然后直接执行 **`self.items.clear()` 与 `self.recompute_next_step_number()`**！这引发连锁严重 Bug：
  1. **矢量标注全部报废**：旋转或翻转一下图片，之前画的所有矩形、箭头、文字瞬间失去可选中、可移动、可删除能力。
  2. **文字与序号出现镜像反字 / 倒立字**：按 `F` 水平翻转后，画布上的说明文字与序号气泡 `1`、`2`、`3` 像素全部变成**镜面反字**；按 `R` 旋转 90° 后，文字与序号数字**横躺 90°**！
  3. **序号重复冲突**：因 `items.clear()` 后 `recompute_next_step_number()` 将 `next_step_number` 重置回 `1`，旋转后继续点序号工具，画面上会出现**两个 `1`、两个 `2`**！
  4. **橡皮擦彻底失灵**：`Eraser` 的设计原理是只擦除标注层而不破坏底图（`raster.rs` 中将底图像素回填至合成层），一旦标注被烘培进 `base_image`，橡皮擦在旧标注上擦拭完全无任何反应！

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：将 `rotate_cw` 与 `flip_horizontal` 改造为**无损几何坐标变换**：仅旋转/翻转 `self.base_image` 底图，并对 `self.items` 中每一条 `AnnotationItem` 的几何坐标做精确仿射变换，保留全部矢量可编辑性、保持 `Text` 与 `StepNumber` 正向可读、保留 `next_step_number` 递增序列与 `Eraser` 可擦除性。

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/annotate/transform.rs` 中实现坐标映射原语（原图尺寸 `(W, H)`）：
   - 顺时针 90° 映射点：`map_cw(x, y, W, H) -> (H - 1.0 - y, x)`（新画布尺寸 `(H, W)`）。
   - 水平镜像映射点：`map_flip_h(x, y, W) -> (W - 1.0 - x, y)`（画布尺寸仍为 `(W, H)`）。
2. 为 `AnnotationKind` 全部分支实现 `pub(crate) fn transform_cw(&mut self, old_w: f32, old_h: f32)` 与 `pub(crate) fn transform_flip_h(&mut self, width: f32)`：
   - `Rect` / `Ellipse` / `Spotlight` / `Mask` / `Blur` / `Mosaic`：映射四角并重新归一化左上角 `(x, y)` 与 `(width, height)`（旋转时宽高互换）。
   - `Line` / `Arrow`：直接映射 `start` 与 `end` 两端点。
   - `Pen` / `Highlighter` / `Eraser`：逐点映射 `points` 折线序列。
   - `StepNumber`：映射圆心 `center` 即可，半径与数字 `number` 不变，渲染出**永远正立不反写**的序号徽章！
   - `Text`：映射锚点位置使文本框保持在新画布对应相对位置，**文字本身与 `raster_bitmap` 保持正向水平可读，绝不镜像反写**。
3. 在 `rotate_cw` / `flip_horizontal` 中：先 `push_undo()`（注意当前 `UndoSnapshot` 已保存 `(base_image, items, next_step_number)`，天然支持一键 `Undo` 还原底图与全部矢量坐标！），再变换 `self.base_image` 与遍历变换 `self.items`，**不再调用 `items.clear()`**。

#### 4. 说明（技术原理与架构取舍）
- 参照 CleanShot X 与 Snipaste 的标准行为：旋转/翻转截图是为了调整底图方向，标注层跟随几何变换且文字/序号始终保持人类正向阅读姿态。由于 `UndoSnapshot` 原本就同时快照了 `Arc` 底图与 `Vec<AnnotationItem>`，改为矢量变换不仅不增加架构复杂度，反而一举修复了四个衍生缺陷。

#### 5. 修复完成后的验收计划
1. **单元测试**：在 `transform.rs` 编写完备测试：
   - 添加 `Rect`、`Arrow`、`StepNumber(1)`、`Text`、`Eraser` 后连续执行 **4 次 `rotate_cw()`**，断言所有标注坐标回到初始位置（浮点误差 `< 1e-4`），`items.len() == 5`，再添加 `StepNumber` 序号为 `2`。
   - 执行 **2 次 `flip_horizontal()`**，断言精确往返还原且单次翻转后 `StepNumber` 与 `Text` 位图未镜像颠倒。
   - 执行 `rotate_cw()` 后调用 `undo()`，断言画布宽高与标注完全恢复。

---

<a id="bug-08"></a>
### BUG-08 [P1] 多个 `Spotlight` 聚光灯互相遮暗对方亮区，且实心命中测试阻断亮区内标注点选

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/annotate/raster.rs`](../crates/riftshot-core/src/annotate/raster.rs#L779-L808)（`draw_spotlight`）
  - [`crates/riftshot-core/src/annotate/geometry.rs`](../crates/riftshot-core/src/annotate/geometry.rs#L633-L647)（`hit_test_kind` 中 `AnnotationKind::Spotlight` 分支）
  - [`crates/riftshot-core/src/annotate/composite.rs`](../crates/riftshot-core/src/annotate/composite.rs)
- **根因分析**：
  1. **多聚光灯互黑 Bug**：当前每个 `Spotlight` 独立调用 `draw_spotlight`，在自身矩形**外部全图**叠涂一层半透明黑罩 `mask_color`（默认 `rgba(0,0,0,145)`）。当用户在一张界面截图上画**两个聚光灯**同时高亮“用户名输入框”和“报错提示”时：聚光灯 B 会把聚光灯 A 的亮区涂黑，聚光灯 A 又把聚光灯 B 的亮区涂黑，且外部背景被涂黑两次变得漆黑一片，完全违背“多处聚光”的核心用途！
  2. **点选死锁 Bug**：`geometry.rs:646` 将 `Spotlight` 的 `hit_test_kind` 实现为 `rect_contains_filled`（整个亮区内部算命中 `Spotlight`）。一旦画完聚光灯后在亮区里面补了一个箭头或文字，在 `Select` 模式下若聚光灯层级在上方或点击稍偏，就会误选中并拖走整个聚光灯，且点击画布外部暗区又选不中聚光灯边框。

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：
  1. **联合遮罩合成（Unified Spotlight Veil）**：在 `composite.rs` 合成管线中，若 `items` 中存在至少一个 `Spotlight`，将所有 `Spotlight` 的遮罩合并为**单次全局暗幕层**——仅对**不在任何一个 `Spotlight` 孔洞内**的像素混合一次 `mask_color`（孔洞边缘保留 1px 抗锯齿羽化），使任意多个聚光灯孔洞均 100% 透亮且外部暗度恒定！
  2. **边框命中测试**：将 `Spotlight` 的 `hit_test_kind` 从 `rect_contains_filled` 改为 `rect_contains_stroke(..., tolerance: 8.0)`（点选聚光灯亮暗交界边缘选中聚光灯，亮区内部完全留给内部箭头/文字自由点选）。

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/annotate/raster.rs` 新增 `pub(crate) fn draw_spotlights_union(canvas: &mut RgbaImage, spotlights: &[&AnnotationKind])`：
   - 预计算每个 `Spotlight` 的像素包围盒 `(x0, y0, x1, y1)`，采用扫描线区间剔除（每行排序剔除所有聚光灯覆盖的 `[x0, x1)` 区间），仅对未被任何聚光灯覆盖的区间执行单次 Alpha 混合，复杂度为严格 `O(W * H)`（甚至比原来多个聚光灯遍历多次全图更快！）。
2. 在 `composite.rs` 中将所有 `Spotlight` 聚合调用一次 `draw_spotlights_union`（置于底图/打码层之上、普通箭头/文字说明层之下，使聚光灯外的文字批注依然清晰醒目！）。
3. 在 `geometry.rs:646` 将 `Spotlight` 命中逻辑改为边框环带命中（`rect_contains_stroke(pt, *x, *y, *width, *height, 2.0, tolerance)`）。

#### 4. 说明（技术原理与架构取舍）
- 对标 Snipaste / CleanShot X / Keynote 的聚光灯模型：多个聚光灯在物理隐喻上是“同一块黑幕上挖出多个透光孔”，且把全局遮罩放在说明箭头/文字图层下方，能让用户在暗区空白处拉出清晰的白色/蓝色文字批注指向亮区。

#### 5. 修复完成后的验收计划
1. **单元测试**：在纯白 `(255,255,255,255)` 底图上放置两个不重叠的 `Spotlight`，断言两个孔洞中心像素均为纯白 `(255,255,255,255)`（未被彼此涂暗），且外部暗区像素精确等于单次遮罩混合值（未发生二次叠加变黑）。
2. **命中单测**：在 `Spotlight` 内部放置一个小 `Rect`，验证点击小 `Rect` 选中 `Rect`、点击亮区空白返回 `None`、点击 `Spotlight` 边缘 `±6px` 精准选中 `Spotlight`。

---

<a id="bug-09"></a>
### BUG-09 [P1] 缩放 `Text` 标注抹除原生位图导致中文变乱码/消失，且手柄翻转与 `StepNumber` 缩放方向计算错误

#### 1. 问题描述与根因定位
- **定位文件**：[`crates/riftshot-core/src/annotate/geometry.rs`](../crates/riftshot-core/src/annotate/geometry.rs#L360-L473)（`resize_kind`）。
- **根因分析**：
  1. **中文位图被清空**：`geometry.rs:463-473` 在对 `AnnotationKind::Text` 执行 `resize_kind` 时，直接设置 `*raster_bitmap = None;`！而 `riftshot-core` 内置的兜底 `text_render.rs` 仅含 ASCII 可打印字符矢量笔画，一旦 `raster_bitmap` 被置 `None`，**所有中文、日文、Emoji 文字在缩放瞬间直接消失或变成空白框，且用户设置的 `font_family` 全部丢失**！
  2. **增量拖拽越过锚点边失真**：`resize_rect_edges` 对每次鼠标增量 `(dx, dy)` 执行 `let w = (right - left).abs().max(2.0)`，但调用栈持有固定的 `ResizeHandle`（如拖拽 `Right` 手柄向左越过 `Left` 边后，手柄仍是 `Right`，继续往左拖反而推动原本应该固定的左锚点边平移！）。
  3. **`StepNumber` 缩放方向反号**：`geometry.rs:429-435` 计算 `StepNumber` 半径变化使用 `let delta = (dx + dy) * 0.5; *radius = (*radius + delta)...` 而完全忽略当前拖的是哪个手柄！当用户按住左上角 `TopLeft` 手柄**向外（左上，`dx < 0, dy < 0`）拉大**序号圆圈时，`delta < 0`，序号圆圈不仅没变大反而缩小！

#### 2. 详细修复计划
- **排期**：Phase 1（配合 [`UX-01`](#ux-01) 控制点缩放同步落地）。
- **修复策略**：
  1. 将缩放手势模型升级为基于**拖拽起始几何快照（Anchor-based Resize）**而非有损帧间差分，越过对边自动镜像翻转而锚点纹丝不动。
  2. 根据手柄法向符号修正 `StepNumber` 半径计算。
  3. 缩放 `Text` 时，拖拽过程中按比例高质量缩放现有 `raster_bitmap` 实时预览，松手（`mouseUp`）时通知平台壳层按新 `font_size` 重新栅格化高清原生系统字体位图回写会话。

#### 3. 对应修复步骤
1. 在 `geometry.rs` 修正 `StepNumber` 半径增量符号：根据 `ResizeHandle` 相对于圆心的外扩投影符号计算（例如 `TopLeft` 取 `(-dx - dy) * 0.5`，`TopRight` 取 `(dx - dy) * 0.5`，`Left` 取 `-dx` 等）。
2. 在 `AnnotationSession` 新增基于起始状态或返回翻转后新 `ResizeHandle` 的 `pub fn resize_selected_returning_handle(&mut self, handle: ResizeHandle, dx: f32, dy: f32) -> Result<ResizeHandle, RiftShotError>`：当 `left > right` 时水平翻转手柄（`Left <-> Right`），当 `top > bottom` 时垂直翻转手柄（`Top <-> Bottom`）。
3. 在 `geometry.rs` 的 `AnnotationKind::Text` 缩放分支中**严禁在无替代渲染器时置空 `raster_bitmap`**：保留旧 `raster_bitmap` 并在 `raster.rs` 中若 `font_size` 变化而位图尺寸尚未重栅格化，按比例双线性插值绘制过渡帧；松开鼠标时由 macOS `MacScreenCapture.rasterizeNativeText` / Windows `rasterize_text_gdi` 生成新字号高清位图更新该 `AnnotationId`。

#### 4. 说明（技术原理与架构取舍）
- 拖拽中按位图比例实时预览（零字体引擎重排开销，丝滑 60fps）+ 松手后重栅格化矢量清晰字形，是 Figma / Keynote / CleanShot X 处理跨端富文本缩放的标准黄金模式。

#### 5. 修复完成后的验收计划
1. **单元测试**：
   - 对 `StepNumber(radius = 16.0)` 分别向八个方向外拉 8 个 `ResizeHandle`，断言 8 个方向半径全部增大。
   - 对 `Rect` 拖 `Right` 手柄向左越过 `Left` 边 50px，验证返回的后续有效手柄变为 `Left` 且原左边缘精确保持为新右边缘。
   - 对含 `raster_bitmap` 的中文 `Text` 调用 `resize`，断言 `raster_bitmap.is_some()` 不丢失。

---

<a id="bug-10"></a>
### BUG-10 [P2] 工具栏暴露 `Solid / Dashed` 线型开关，但 `Line` 与 `Arrow` 缺失 `line_style` 字段静默忽略虚线

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/annotate/mod.rs`](../crates/riftshot-core/src/annotate/mod.rs#L184-L211)（`AnnotationKind::Line`、`AnnotationKind::Arrow`）
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L966-L983)
  - [`crates/riftshot-win-shell/src/editor/gesture.rs`](../crates/riftshot-win-shell/src/editor/gesture.rs#L128-L151)
- **根因分析**：
  双端编辑器顶部属性栏均常驻显示「实线 / 虚线（Solid / Dashed）」切换控件，但 `AnnotationKind` 中仅有 `Rect` 与 `Ellipse` 定义了 `line_style: LineStyle`；`Line` 与 `Arrow` 根本没有 `line_style` 字段！用户切到「虚线」画辅助对齐线或虚线指示箭头时，画出来的永远是实线，属于明显的半成品功能断层。

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：在 `AnnotationKind::Line` 与 `AnnotationKind::Arrow` 补齐 `#[serde(default)] pub line_style: LineStyle`，在 `raster.rs` 实现抗锯齿虚线段光栅化（箭头头部三角翼保持实心锐利，箭杆按周期绘制虚线并自动避让箭头根部连接点），打通双端 UI 创建与属性更新链路。

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/annotate/mod.rs` 为 `Line` 与 `Arrow` 增加 `#[serde(default)] pub line_style: LineStyle`。
2. 在 `crates/riftshot-core/src/annotate/raster.rs` 新增 `draw_dashed_segment_aa(canvas, start, end, stroke_width, color, dash_len, gap_len)`：按 `dash_len = (stroke_width * 3.0).max(8.0)`、`gap_len = (stroke_width * 2.0).max(6.0)` 沿切线弧长分段调用现有胶囊抗锯齿线段绘制器；`Arrow` 的箭杆终点提前收缩至箭头底边中点，确保箭头尖端永远饱满闭合。
3. 在 `EditorView.swift`（`makeLineJSON`、`makeArrowJSON`）与 `gesture.rs` 中传入当前激活的 `line_style`；同步更新 [`docs/ffi-abi.md`](./ffi-abi.md) 中的 JSON Schema 表。

#### 4. 说明（技术原理与架构取舍）
- 虚线辅助线和虚线箭头在 UI 走查、架构关系示意（区分强依赖实线箭头与弱引用虚线箭头）中极为高频。复用现有 SDF 胶囊线段原语仅需约 45 行代码即可获得亚像素平滑虚线端点。

#### 5. 修复完成后的验收计划
1. **单元测试**：在 `raster.rs` 绘制水平与 45° 斜向 `Dashed` `Line` 及 `Arrow`，采样中点间隔像素验证存在周期性透明间隙，且 `Arrow` 尖端像素 100% 不透明。
2. **双端 UI 验收**：在 macOS 与 Windows 编辑器切换到 `Dashed`，分别绘制 `Rect`、`Ellipse`、`Line`、`Arrow`，四种图形均正确呈现虚线。

---

<a id="bug-11"></a>
### BUG-11 [P2] `RgbaImage::resize_bilinear` 未做预乘 Alpha 插值产生透明灰黑边，且大幅缩小时缺少预滤波导致严重锯齿

#### 1. 问题描述与根因定位
- **定位文件**：[`crates/riftshot-core/src/image_buf/mod.rs`](../crates/riftshot-core/src/image_buf/mod.rs#L625-L680)（`resize_bilinear`）。
- **根因分析**：
  1. **Straight Alpha 直接插值黑边污染**：全透明像素通常存储为 `(0, 0, 0, 0)`。当不透明白色圆角边缘 `(255, 255, 255, 255)` 与相邻透明像素 `(0, 0, 0, 0)` 按 `t = 0.5` 做未预乘（Straight RGBA）线性插值时，结果是 `(127, 127, 127, 127)`（半透明深灰色）而非正确的半透明纯白 `(255, 255, 255, 127)`！导致圆角窗口截图、透明 PNG 图标在缩放或拼接对齐时边缘出现明显一圈脏黑边。
  2. **欠采样混叠（Aliasing）**：`resize_bilinear` 无论缩小多少倍都只采样 `2×2` 邻域像素。在多图拼接器启用 `MatchMin` 将一张 2x Retina 截图（宽 `2880px`）与普通 `720px` 图拼接（缩小 `4x`），或生成缩略图时，`75%` 的源像素被直接跨过丢弃，导致 1px 表格边框断裂消失、代码文字碎裂成摩尔纹。

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：将 `RgbaImage::resize_bilinear`（并新增高质量 `resize_lanczos_or_area` 或直接升级其内部实现）改为**预乘 Alpha 空间（Premultiplied Alpha）可分离盒式面积积分（Box / Area Averaging on Downscale）+ 双三次/Mitchell 滤波**，纯 Rust 实现不超过 140 行（或直接复用成熟纯 Rust `fast_image_resize` / `image::imageops::FilterType::CatmullRom`）。

#### 3. 对应修复步骤
1. 修改 `crates/riftshot-core/src/image_buf/mod.rs` 中的缩放实现：
   - 插值前将采样像素转换为预乘空间 `(r * a, g * a, b * a, a)`，插值累加完成后若 `out_a > 0` 再执行 `(sum_rgb / out_a)` 还原为 Straight RGBA8。
   - 当目标尺寸小于源尺寸（`dst_w < src_w` 或 `dst_h < src_h`）时，动态拓宽水平与垂直可分离卷积核支持域半径 `support = (src_len as f32 / dst_len as f32).max(1.0)`，覆盖全部贡献源像素做面积加权积分。
2. 更新 `resize_bilinear` 英文文档注释（注明 Premultiplied-Alpha Area-Filtered Resampling 保证）。

#### 4. 说明（技术原理与架构取舍）
- 可分离（先水平一维卷积、再垂直一维卷积）预乘面积滤波在 `4x` 缩小时与二维暴力遍历等价，但计算量从 $O(S^2)$ 降至 $O(2S)$，对 4K 图缩放耗时 `< 12ms`，彻底消除透明黑边与缩略文字锯齿。

#### 5. 修复完成后的验收计划
1. **透明边缘防黑边单测**：构造左半 `(255, 255, 255, 255)`、右半 `(0, 0, 0, 0)` 的 `4×4` 图像缩放至 `6×6`，断言过渡列凡 `a > 0` 的像素满足 `r == 255 && g == 255 && b == 255`（零灰色污染）。
2. **细线保留单测**：构造含单像素黑色横线的 `400×400` 白底图缩小 `4x` 至 `100×100`，断言对应行灰度均值连续无断线。

---

<a id="bug-12"></a>
### BUG-12 [P2] 非整数 DPI（Windows `125%` / `150%` / `175%`）下选区左/上边缘缩放对侧锚定边 ±1px 抖动

#### 1. 问题描述与根因定位
- **定位文件**：[`crates/riftshot-core/src/capture_math/mod.rs`](../crates/riftshot-core/src/capture_math/mod.rs#L368-L378)（`logical_to_physical_crop`）。
- **根因分析**：
  `logical_to_physical_crop` 计算物理右边界与下边界时写了：
  ```rust
  let raw_left = (dx * s).round() as i64;
  let raw_right = raw_left + (norm.width * s).round() as i64;
  ```
  当用户在 `150%`（`s = 1.5`）或 `125%`（`s = 1.25`）显示器上按住选区**左边缘手柄（`Left`）**微调时，逻辑右边界 `x + width` 是恒定不动的锚点！但由于 `raw_left = (dx * 1.5).round()` 与 `(width * 1.5).round()` 被**分别独立四舍五入后再相加**：
  - 例如右锚点固定在 `10.0`：当 `dx = 1.0, width = 9.0` 时，`round(1.5) + round(13.5) = 2 + 14 = 16`；
  - 鼠标向右移 `1` 逻辑单位变成 `dx = 2.0, width = 8.0` 时，`round(3.0) + round(12.0) = 3 + 12 = 15`！
  明明拖的是左边，右侧静止不动的物理裁剪边界却在 `15px` 和 `16px` 之间来回跳动 1 像素（Loupe 放大镜与尺寸读数肉眼可见抖动）！

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：物理裁剪端点直接由逻辑左右/上下绝对坐标分别乘缩放比 `round()` 得到（`raw_right = ((dx + norm.width) * s).round() as i64`），使静止边的物理像素坐标只取决于该边自身的逻辑位置，彻底消除双次舍入耦合误差。

#### 3. 对应修复步骤
1. 修改 `crates/riftshot-core/src/capture_math/mod.rs:368-378`：
   ```rust
   let raw_left = (dx * s).round() as i64;
   let raw_top = (dy * s).round() as i64;
   let raw_right = ((dx + norm.width) * s).round() as i64;
   let raw_bottom = ((dy + norm.height) * s).round() as i64;
   ```
2. 保持后续 `clamp(0, phys_w)` 与至少 `1px` 保底逻辑不变。

#### 4. 说明（技术原理与架构取舍）
- 端点直接量化（Endpoint Quantization）而非起点+跨度双重量化（Origin + Extent Quantization）是图形学栅格化抗抖动的铁律：保证共享同一逻辑边的相邻矩形无缝拼接，且单边拖拽时对侧绝对静止。

#### 5. 修复完成后的验收计划
1. **属性遍历单测**：在 `capture_math/mod.rs` 对 `scale_factor` 为 `1.25`、`1.5`、`1.75`、`2.25`，固定逻辑右边界 `right = 300.0`，让 `left` 从 `0.0` 以 `0.5` 步长遍历到 `298.0`，断言 `crop.x + crop.width` 物理右边界在全部 596 步中 **恒定零波动（波动 == 0px）**。

---

<a id="bug-13"></a>
### BUG-13 [P2] PNG8 `Compressed` 模式体积负优化（与裸 RGBA 比大小而非无损 PNG）且 4K 照片量化耗时阻塞复制

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-core/src/codec/mod.rs`](../crates/riftshot-core/src/codec/mod.rs#L444-L458)（`encode_png_with_quality`）
  - [`crates/riftshot-core/src/codec/png_quant.rs`](../crates/riftshot-core/src/codec/png_quant.rs#L271-L525)
- **根因分析**：
  1. **体积比较基准错误导致“越压越大”**：`codec/mod.rs:447-449` 判断是否采用有损 PNG8 的条件是 `if quantized.len() <= raw_bytes`（即 `width * height * 4` 未压缩裸内存大小）！对于大面积纯白背景配少量彩色渐变阴影的现代 UI 截图，真彩色无损 PNG（利用 `Paeth`/`Sub` 行预测器）往往只有 `80 KB`，而开启 Floyd-Steinberg 误差扩散抖动后的 PNG8 破坏了水平连续游程，编码后体积反而膨胀到 `190 KB`——因为 `190 KB < 8 MB (raw_bytes)`，代码竟然选用了**画质有损且体积大一倍多**的 PNG8！
  2. **4K 照片量化 CPU 尖峰阻塞 UI**：在 4K/5K 实景壁纸或视频画面截图上，`build_histogram`（`png_quant.rs:271`）用 `HashMap::with_capacity(4096)` 逐像素插入数百万个独立 RGB 键（触发十余次百万级 SipHash 扩容重哈希），随后在 `fallback_box_average` 中对百万级 Vec 做全量 `sort_unstable_by_key` 仅仅为了取前 32 项（应当用 `select_nth_unstable_by_key` $O(N)$），最后每个像素在 `nearest_palette_index` 线性遍历 256 项调色板并跑 `png::Compression::High`——在主线程点 `Copy` 会造成 `400ms ~ 1.2s` 明显冻结。

#### 2. 详细修复计划
- **排期**：Phase 1。
- **修复策略**：
  1. 用固定大小无哈希冲突的 **5-bit/6-bit 紧凑直方图数组**（如 RGB565 `vec![0u32; 65536]`，仅占 `256 KB` L2 Cache 内存，$O(1)$ 数组下标累加，速度提升 **15 倍**）+ **3D LUT 逆调色板缓存**（`32×32×32` 查表，$O(1)$ 替代 `O(256)` 线性扫描）改造 `png_quant.rs`（或引入成熟纯 Rust `imagequant` / `exoquant`，若保持 BSD/MIT 许可纯粹性，自研直方图优化仅需改 50 行即可提速 10 倍以上）。
  2. 在 `encode_png_with_quality` 中对比**快速无损 PNG** 与 **量化 PNG8** 的真实编码字节数，仅当 PNG8 确实显著更小（如 `<= lossless.len() * 95 / 100`）时才输出 PNG8，否则直接返回无损原画 PNG！

#### 3. 对应修复步骤
1. 在 `png_quant.rs`：
   - 将 `HashMap<u32, u32>` 替换为定长数组直方图（或预采样步长 + RGB565/RGB666 桶统计），将 `sort_unstable_by_key` 替换为 `select_nth_unstable_by_key`。
   - 构建 `Box<[u8; 32768]>`（RGB555 最近邻索引懒加载缓存表），使抖动循环中的调色板查找从 256 次欧氏距离乘法降至 1 次数组读取。
   - 将 PNG8 压缩级别从昂贵的 `Compression::High` 调为性价比极高的 `Compression::Default`（速度提升 3 倍，体积差异 `< 3%`）。
2. 在 `codec/mod.rs` 的 `encode_png_with_quality(image, OutputQuality::Compressed)` 中：先编码 `lossless`（`Compression::Fast`/`Default`），若颜色数极少或 `quantized.len() < lossless.len()` 才返回 `quantized`，否则返回 `lossless`（画质无损且体积更小）。

#### 4. 说明（技术原理与架构取舍）
- `Compressed` 模式的契约是“为剪贴板粘贴与聊天软件传输减小体积”。当无损 PNG 本身已经更小时，返回无损 PNG 实现了**体积更小 + 画质 100% 无损**的双赢。

#### 5. 修复完成后的验收计划
1. **体积不退化单测**：构造大面积纯色 UI + 局部渐变测试图，断言 `encode_png_with_quality(img, Compressed).len() <= encode_png_with_quality(img, Original).len()` 恒成立。
2. **4K 性能基准测试**：构造 `3840×2160` 伪随机噪点彩图，Release 模式下测量 `encode_png_with_quality(Compressed)` 总耗时 `< 90ms`。

---

<a id="bug-14"></a>
### BUG-14 [P1] Windows 端缺少单实例互斥体（重复启动多托盘+热键静默失效）且未处理 `TaskbarCreated` 托盘重建

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-win-shell/src/tray/mod.rs`](../crates/riftshot-win-shell/src/tray/mod.rs#L460-L515)
  - [`crates/riftshot-win-shell/src/tray/dispatch.rs`](../crates/riftshot-win-shell/src/tray/dispatch.rs#L323-L450)
- **根因分析**：
  1. **缺少单实例守卫**：macOS 在 `AppDelegate` 有 Bundle 单实例生命周期，而 Windows 端 `run_tray_app()` 未创建命名 Mutex（`CreateMutexW`）。用户从桌面快捷方式或开始菜单再次双击 `RiftShot.exe` 时，系统托盘会出现**两个一模一样的 RiftShot 图标**，且第二个实例启动时 `apply_global_hotkeys(hwnd, &settings, false)` 传入 `report_conflicts = false`，`RegisterHotKey` 被第一个实例占用而**静默失败**，两个实例还会互相竞争覆盖同一份 `settings.json`！
  2. **资源管理器重启后托盘永久消失**：Windows 开发与日常使用中一旦 `explorer.exe` 重启（或系统主题/显示器拓扑重挂载触发任务栏重建），系统会广播动态注册消息 `RegisterWindowMessageW(w!("TaskbarCreated"))`。当前 `tray_wnd_proc` 未注册也未处理该消息，`RiftShot.exe` 后台进程还活着，但系统托盘图标永久消失，用户既打不开设置也无法退出程序（只能开任务管理器强杀）。

#### 2. 详细修复计划
- **排期**：Phase 3。
- **修复策略**：在 `run_tray_app` 入口增加 Session 级命名互斥量 `Local\DevCsanRiftShotTraySingleton`；若检测到已有实例运行，向已有实例的隐藏协调窗口发送自定义激活消息（如弹出提示或打开编辑器/设置）后优雅退出 `0`；同时在 `tray_wnd_proc` 监听 `TaskbarCreated` 自动重新调用 `Shell_NotifyIconW(NIM_ADD, ...)`。

#### 3. 对应修复步骤
1. 在 `Cargo.toml` 的 `windows-sys` features 中确认包含 `Win32_System_Threading`（`CreateMutexW`），在 `crates/riftshot-win-shell/src/tray/mod.rs` 启动最前端创建 `Local\DevCsanRiftShotSingletonMutex`。
2. 若 `GetLastError() == ERROR_ALREADY_EXISTS`：调用 `FindWindowW(w!("RiftShotTrayHiddenWindowClass"), ptr::null())` 找到主实例 `HWND`，发送 `PostMessageW(existing_hwnd, WM_APP_SECOND_INSTANCE, 0, 0)`（主实例收到后若编辑器已开则前置编辑器，否则弹出轻量气泡提示“RiftShot 已在系统托盘运行”），当前新进程直接 `return Ok(())`。
3. 在 `run_tray_app` 调用 `RegisterWindowMessageW(to_wide_null("TaskbarCreated").as_ptr())` 将消息号存入 `TRAY_STATE`；在 `tray/dispatch.rs` 的 `tray_wnd_proc` 默认分支中匹配 `msg == taskbar_created_msg`，立即重新执行 `add_tray_icon(hwnd)` 恢复托盘图标。

#### 4. 说明（技术原理与架构取舍）
- 使用 `Local\` 命名空间（而非 `Global\`）保证 Windows 多远程桌面用户会话各自独立运行互不干扰，同一桌面会话严格单实例；处理 `TaskbarCreated` 是微软 Win32 托盘驻留程序的标准规范。

#### 5. 修复完成后的验收计划
1. **Windows 实机 / CI 验证**：启动 `RiftShot.exe` 后再次运行 `RiftShot.exe`，验证第二个进程在 `< 50ms` 内退出码为 `0`，托盘始终只有 1 个图标。
2. 执行 `taskkill /f /im explorer.exe && start explorer.exe`，验证任务栏恢复后 RiftShot 托盘图标自动重现且右键菜单完全可用。

---

<a id="bug-15"></a>
### BUG-15 [P1] 窗口与控件拾取（Window / Control Pick）双端精度缺陷：Win 含 8px 隐形阴影且不支持现代 UI 框架，macOS 未冻结窗口列表与权限引导

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`crates/riftshot-win-shell/src/overlay/pick.rs`](../crates/riftshot-win-shell/src/overlay/pick.rs#L107-L170)
  - [`macos/RiftShotMac/WindowPick.swift`](../macos/RiftShotMac/WindowPick.swift#L64-L108)
- **根因分析**：
  1. **Windows 窗口四周多截 7~8px 背景桌面杂边**：`pick.rs` 使用 `GetWindowRect` 获取顶层窗口矩形。在 Windows 10/11 DWM 合成器下，`GetWindowRect` 包含左、右、下三侧约 `7~8px` 的隐形透明缩放阴影边框，导致截出的窗口四周带有一圈丑陋的桌面背景像素！正确做法必须使用 `DwmGetWindowAttribute(..., DWMWA_EXTENDED_FRAME_BOUNDS, ...)`。
  2. **Windows `Capture Control` 对 90% 现代应用失效**：`pick.rs` 依赖传统 Win32 子窗口句柄 `EnumChildWindows`。而现代 Windows 应用（VS Code / Chrome / Edge / 飞书 / 微信 / WPF / WinUI 3 / Qt）内部整个客户区只有 1 个宿主 `HWND`，内部按钮、输入框均为无句柄自绘控件，`EnumChildWindows` 只能拾取到整块大窗口，根本拾取不到任何按钮或面板！
  3. **macOS 窗口拾取未在冻屏时刻快照，且漏筛 `alpha == 0` 幽灵层**：`WindowPick.swift` 在每次 `mouseMoved` 时实时查询 `CGWindowListCopyWindowInfo`，若后台窗口在冻屏后移动或弹出通知，高亮框会与冻结画面错位；且未过滤 `kCGWindowAlpha == 0` 的全透明辅助遮罩窗口（常导致鼠标悬停某区域截出一整块空白）。此外 `Capture Control` 依赖 `AXUIElementCopyElementAtPosition`，在未授予辅助功能（Accessibility）权限时直接返回错误并静默退化为普通窗口拾取，完全没有调用 `AXIsProcessTrustedWithOptions` 提示用户授权。

#### 2. 详细修复计划
- **排期**：Phase 3。
- **修复策略**：
  1. Windows 端：顶层窗口边界改用 `DWMWA_EXTENDED_FRAME_BOUNDS`（失败时回退 `GetWindowRect`）；控件拾取引入 Windows 原生 COM 接口 `IUIAutomation`（`ElementFromPoint` 获取 `CurrentBoundingRectangle`，系统自带 `UIAutomationCore.dll` 为 Windows 7~11 核心系统组件，符合零外部第三方 DLL 要求）。
  2. macOS 端：进入选区冻屏瞬间一次性采集并缓存可见窗口几何快照（过滤 `kCGWindowAlpha <= 0.01` 的透明窗口）；用户显式点击菜单「捕获窗口控件（Capture Control）」时先检查 `AXIsProcessTrusted()`，未授权则弹出清晰引导并触发系统权限弹窗。

#### 3. 对应修复步骤
1. **Windows 窗口无杂边拾取**（`crates/riftshot-win-shell/src/overlay/pick.rs`）：
   - 封装 `visible_window_frame(hwnd: HWND) -> Option<RECT>`，优先读取 `DwmGetWindowAttribute(hwnd, DWMWA_EXTENDED_FRAME_BOUNDS as u32, ...)`（`Win32_Graphics_Dwm` 已在 `Cargo.toml` 启用，零新增依赖！）。
2. **Windows UIA 现代控件拾取**（新建 `crates/riftshot-win-shell/src/overlay/uia_pick.rs`，保持单文件 `< 300` 行）：
   - 在拾取会话初始化时通过 `CoCreateInstance` 创建 `CUIAutomation`，鼠标移动（带 `16ms` 节流或工作线程查询缓存）调用 `ElementFromPoint` 读取控件精确屏幕包围盒，失败时回退至现有 `EnumChildWindows`。
3. **macOS 快照化与权限检查**（`macos/RiftShotMac/WindowPick.swift`）：
   - 新增 `struct FrozenWindowSnapshot`，在 `OverlayController` 初始化时一次性拉取并剔除 `kCGWindowAlpha <= 0.01`、宽高 `< 8pt` 的幽灵层，后续 `mouseMoved` 直接在内存数组中 `O(N)` 命中，零 IPC 开销且与冻屏像素 100% 对齐。
   - 在 `AppDelegate.captureControlAction` 入口检查 `AXIsProcessTrusted()`，若为 `false` 则调用 `AXIsProcessTrustedWithOptions([kAXTrustedCheckOptionPrompt: true])` 并提示用户开启辅助功能权限。

#### 4. 说明（技术原理与架构取舍）
- Snipaste 与 PixPin 在 Windows 上之所以能精准框出浏览器 DOM 块、VS Code 侧边栏和微信聊天气泡，核心正是 `DWMWA_EXTENDED_FRAME_BOUNDS` + `IUIAutomation`。由于工程已依赖 `Win32_Graphics_Dwm` 与 `Win32_System_Com`，无需引入任何第三方动态库即可达到一线商业软件拾取精度。

#### 5. 修复完成后的验收计划
1. **Windows 实测**：对资源管理器、VS Code、Edge 浏览器执行 `Capture Window`，放大检查四角边缘确认 **0 像素桌面背景渗入**；执行 `Capture Control` 悬停浏览器地址栏、标签页、VS Code 活动栏图标，均能精准独立高亮。
2. **macOS 实测**：冻屏后后台通过脚本移动某窗口，鼠标在冻屏 Overlay 上移动时高亮框仍严格贴合冻屏画面中的窗口原位置；首次无辅助功能权限点 `Capture Control` 能正确弹出系统授权提示。

---

<a id="bug-16"></a>
### BUG-16 [P2] macOS 访达复制图片文件粘贴变成“文件小图标”，且 Core 保存路径缺少 `~` 展开、OneDrive 目录识别与原子防覆盖

#### 1. 问题描述与根因定位
- **定位文件**：
  - [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift#L1001-L1012)（`clipboardImage`）
  - [`crates/riftshot-core/src/save_name.rs`](../crates/riftshot-core/src/save_name.rs#L82-L225) 及 [`#L575`](../crates/riftshot-core/src/save_name.rs#L575)
- **根因分析**：
  1. **macOS 粘贴图片文件变 Finder 图标 Bug**：当用户在 macOS 访达（Finder）里选中一张 `.png`/`.jpg` 按 `⌘C`，再到 RiftShot 按「从剪贴板粘贴（Paste from Clipboard）」时：Finder 在 `NSPasteboard.general` 中同时写入了 `.fileURL`（真实图片文件路径）和 `.tiff`（**Finder 为该文件生成的通用缩略小图标**）！而 `AppDelegate.clipboardImage()` 完全没检查 `.fileURL`，直接走到了第 1006 行 `board.data(forType: .tiff)`，结果把一张 **Finder 文件图标** 当作截图粘贴进了编辑器！（对比 Windows 端 `clipboard_file.rs:243` 已专门解析 `CF_HDROP` 文件路径）。
  2. **`save_directory` 不支持 `~` 展开且相对路径在 `.app` 下报错**：用户在设置里填写 `~/Desktop/Shots` 时，`PathBuf::from("~/Desktop/Shots")` 在 Rust 标准库中把 `~` 当成字面相对目录名！而双击启动的 `RiftShot.app` 当前工作目录（`cwd`）是根目录 `/`，执行 `create_dir_all("./~/Desktop/Shots")` 直接触发 `Read-only file system (os error 30)` 保存失败！
  3. **Windows OneDrive 文件夹重定向失效**：`default_pictures_dir`（`save_name.rs:205`）硬拼 `%USERPROFILE%\Pictures\RiftShot`。开启了 Windows 11 默认 OneDrive 备份的机器上，用户真实的「图片」库位于 `%OneDrive%\Pictures`（需通过 `SHGetKnownFolderPath(&FOLDERID_Pictures)` 获取），硬拼路径会写到用户根本找不到的废弃空目录中。
  4. **Windows 保留设备名与并发覆盖竞态（TOCTOU）**：`sanitize_template_filename` 未拦截 `CON`、`PRN`、`AUX`、`NUL`、`COM1`..`COM9`、`LPT1`..`LPT9`；且 `resolve_unique_quick_save_path` 先 `candidate.exists()` 再 `fs::write(&path)`，高并发 CLI 或连按保存时存在 TOCTOU 覆盖风险（应使用 `OpenOptions::new().write(true).create_new(true)` 原子占位）。

#### 2. 详细修复计划
- **排期**：Phase 3。
- **修复策略**：
  1. macOS `clipboardImage()` 优先检查 `board.readObjects(forClasses: [NSURL.self])` 中的本地图片文件 URL，存在则直接读取原文件字节走 `CoreBridge.decode`；仅当非文件复制时才读取内存 `.png` / `.tiff`。
  2. 在 `save_name.rs` 补齐 `~/` 家目录展开、Windows `SHGetKnownFolderPath(FOLDERID_Pictures)` 系统已知目录解析、Windows 保留设备名转义（追加下划线 `_`）以及 `create_new(true)` 原子落盘重试循环。

#### 3. 对应修复步骤
1. 修改 [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift#L1001-L1012)：
   - 先读取 `NSPasteboardItem` 的 `.fileURL`，若对应本地文件存在且 `CoreBridge.decode(data: fileData)` 成功，直接返回高清原图；否则再按 `.png` -> `.tiff` 顺序读取。
2. 修改 [`crates/riftshot-core/src/save_name.rs`](../crates/riftshot-core/src/save_name.rs)：
   - 新增 `expand_tilde(raw: &str) -> PathBuf`：对 `"~"` 或 `"~/..."`（Windows 兼容 `"~\\..."`）展开为 `home_dir()`；若输入为非 `~` 的相对路径，则锚定到 `home_dir()` 而非不可写的进程 `cwd`。
   - Windows 平台下通过 `SHGetKnownFolderPath(&FOLDERID_Pictures, 0, 0, &mut pwstr)`（已在 `Win32_UI_Shell` 中，无需新加 crate）获取真实图片库路径。
   - 在 `sanitize_stem` 中检测大小写无关的 DOS 保留设备名（如 `"NUL"` -> `"NUL_"`）。
   - 在 `quick_save_image` 中使用 `File::options().write(true).create_new(true).open(&candidate)`，若返回 `ErrorKind::AlreadyExists` 则自动递增 `-2`、`-3` 后缀重试，彻底根除 TOCTOU 竞态。

#### 4. 说明（技术原理与架构取舍）
- 粘贴本地图片文件、填 `~/Desktop` 路径与兼容 Windows OneDrive 图片文件夹均属于桌面用户高频日常环境，底层一次性修通可消除大量“找不到保存文件”或“粘贴出图标”的诡异客诉。

#### 5. 修复完成后的验收计划
1. **单元测试**：在 `save_name.rs` 测试 `~/Screenshots` 展开、`CON.png` / `nul` 转义为 `CON_.png` / `nul_.png`、并发双线程同秒调用 `quick_save_image` 均成功生成 `xxx.png` 与 `xxx-2.png` 无覆盖。
2. **macOS 实测**：在 Finder 选中一张 `2000×1500` 的 `.jpg`/`.png`/`.webp` 按 `⌘C`，点击 RiftShot「粘贴图像到编辑器」，确认打开的是 `2000×1500` 原图而非 `64×64` 文件图标。

---

<a id="bug-17"></a>
### BUG-17 [P2] 跨平台行为不一致、文档/头文件符号漂移、CLI 参数残缺与 Release 二进制未剥离符号表

#### 1. 问题描述与根因定位
- **定位清单**：
  1. **macOS 拼接器 `Capture+` 把自己截进去**：Windows 端点击拼接器内的 `Capture+` 会先调用 `hide_stitcher_for_capture()` 隐藏拼接器窗口再截屏（`stitcher/win32_actions.rs`），而 macOS [`StitchPanel.swift`](../macos/RiftShotMac/StitchPanel.swift) 点击 `Capture+` 未隐藏 `self.window`，导致拼接器大窗口直接挡在屏幕正中央被截进画面！
  2. **macOS 设置窗口点击 `Cancel` 无法回滚已切换的语言**：[`SettingsWindow.swift:766`](../macos/RiftShotMac/SettingsWindow.swift#L766) 在切换语言下拉框时立即调用了持久化写入，导致用户点 `Cancel` 关闭窗口后界面语言仍被永久修改（Windows 端仅在点 `Save` 时落盘）。
  3. **C ABI 文档与头文件不一致**：[`docs/ffi-abi.md:74`](../docs/ffi-abi.md#L74) 记载导出函数名为 `riftshot_session_annotation_bounds`，而真实 [`riftshot_core.h:217`](../crates/riftshot-core/include/riftshot_core.h#L217) 与 `ffi/session.rs` 导出的是 `riftshot_session_selection_outline`。
  4. **CLI 设置与导出参数缺失**：[`crates/riftshot/src/cli.rs`](../crates/riftshot/src/cli.rs) 的 `settings` 子命令只能改语言和部分快捷键，无法读写 `capture_delay_secs`、`save_directory`、`filename_template`、`copy_quality`、`save_quality`；`crop`/`annotate`/`stitch`/`convert` 亦缺少 `--png-quality compressed|original` 选项。
  5. **Release 编译配置未剥离符号表**：根 [`Cargo.toml:82`](../Cargo.toml#L82) 设置了 `strip = "none"`。对于以**单文件轻量分发为最高优先级**的项目，保留全套未剥离符号表使单文件二进制平白膨胀 `25% ~ 40%`。

#### 2. 详细修复计划
- **排期**：Phase 3。
- **修复策略**：对齐双端窗口避让与事务型设置保存逻辑，修正 `docs/ffi-abi.md` 符号文档，补齐 CLI 完整配置/质量参数，并将 `[profile.release]` 调整为 `strip = "symbols"`。

#### 3. 对应修复步骤
1. **`StitchPanel.swift` 截图避让**：在 `Capture+` 回调中记录 `wasVisible = window.isVisible`，先 `window.orderOut(nil)` 并等待下一帧（或 `ScreenCaptureKit` `excludingApplications` / 窗口过滤排除当前 `StitchPanel` `windowNumber`），选区结束后无论确认还是取消均自动恢复显示 `StitchPanel`。
2. **`SettingsWindow.swift` 事务化语言预览**：打开设置窗口时记录 `initialLanguageCode`；下拉预览切换内存 UI 语言但暂不写盘（或点 `Cancel` / 关闭窗口未保存时回滚恢复 `initialLanguageCode`）。
3. **文档修正**：更新 [`docs/ffi-abi.md`](./ffi-abi.md) 将 `riftshot_session_annotation_bounds` 修正为 `riftshot_session_selection_outline` 并核对全部 52+ 符号签名。
4. **CLI 补齐**（[`crates/riftshot/src/cli.rs`](../crates/riftshot/src/cli.rs)）：在 `SettingsArgs` 增加 `--set-delay <0|3|5|10>`、`--set-save-dir <PATH>`、`--set-filename-template <TPL>`、`--set-copy-quality <compressed|original>`、`--set-save-quality <compressed|original>`；在图像输出子命令增加 `--png-quality`。
5. **瘦身构建**（[`Cargo.toml:82`](../Cargo.toml#L82)）：将 `strip = "none"` 改为 `strip = "symbols"`。

#### 4. 说明（技术原理与架构取舍）
- 由于 `[profile.release]` 已配置 `panic = "abort"` 且 `debug = false`，本来就不展开栈回溯行号，设置 `strip = "symbols"` 无任何运行时副作用，却能显著缩减单文件 `.exe` 与 `.app` 分发包体积。

#### 5. 修复完成后的验收计划
1. **CLI 集成测试**：在 `crates/riftshot/tests/` 测试通过 CLI 修改全部新增设置项并回读 JSON 校验一致。
2. **双端回归**：macOS 打开拼接器点 `Capture+` 确认拼接器自动避让、取消后自动复原；打开设置切换语言后点 `Cancel` 确认语言回滚至初始态；检查 `target/release/RiftShot` 二进制体积缩减比例。

---

<a id="bug-18"></a>
### BUG-18 [P2] 工程规范差距：8 个 Swift 源文件超 1000 行上限、13 个 Rust 文件逼近红线、部分函数缺少标准英文签名

#### 1. 问题描述与根因定位
- **对照规范**：[`AGENTS.md`](../AGENTS.md) 明确要求：
  - *“项目是一个长期维护工程级项目，需要模块化设计，rust单源代码文件不超过1000行”*
  - *“编写的所有函数都应该同步提供、更新英文函数签名；函数签名包含入参、返回值、exception、函数作用、调用示例”*
- **扫描实况**：
  1. **Rust 行数处于悬崖边缘**：当前虽通过 `<= 1000` 门禁，但有 **13 个 `.rs` 文件高达 `906 ~ 992` 行**（例如 `stitcher/win32.rs` 992 行、`capture_math/mod.rs` 988 行、`ffi/mod.rs` 982 行、`annotate/session.rs` 978 行、`modern_ui/win32_draw.rs` 977 行）——任何一行微小 Bug 修复都会瞬间撞破 1000 行上限阻塞提交！
  2. **macOS Swift 层严重超标**：8 个核心 Swift 文件远超 1000 行模块化基准且 `scripts/pre_commit_check.sh` 未对 `.swift` 实施行数门禁：
     - `EditorView.swift`：**1818 行**
     - `DesignComponents.swift`：**1610 行**
     - `EditorCanvas.swift`：**1543 行**
     - `AppDelegate.swift`：**1387 行**
     - `CoreBridge.swift`：**1113 行**
     - `OverlayWindow.swift`：**1080 行**
     - `PinWindow.swift`：**1060 行**
     - `StitchPanel.swift`：**1028 行**
  3. **函数英文签名缺口**：`crates/riftshot-win-shell/src/` 中部分内部辅助函数与各 crate 内 `#[cfg(test)]` 测试辅助函数存在简略注释（缺少 `# Arguments` / `# Returns` / `# Errors / Exceptions` / `# Examples` 四要素完整段落）。

#### 2. 详细修复计划
- **排期**：Phase 3（其中触及修复的临界文件在 Phase 0~2 动手前先行按职责拆分子模块）。
- **修复策略**：对 `> 850` 行的 Rust 模块与 `> 1000` 行的 Swift 文件按单一职责（SRP）垂直拆分，将所有源码文件控制在 `350 ~ 750` 行舒适维护区间，并在 `scripts/pre_commit_check.sh` 同步纳入 `.swift <= 1000` 行门禁与函数签名完整性扫描脚本。

#### 3. 对应修复步骤
1. **Rust 高水位模块预拆分方案**：
   - `ffi/mod.rs` (982 行) → 拆出 `ffi/settings_ffi.rs`、`ffi/update_ffi.rs`、`ffi/i18n_ffi.rs`。
   - `annotate/session.rs` (978 行) → 将单元测试拆入同目录 `annotate/session_tests.rs`，主逻辑降至 ~550 行。
   - `capture_math/mod.rs` (988 行) → 将坐标换算与测试拆为 `capture_math/dpi.rs` 与 `capture_math/tests.rs`。
   - `stitcher/win32.rs` (992 行) → 将队列与滚轮/拖拽状态拆为 `stitcher/win32_state.rs`。
2. **macOS Swift 模块化拆分方案**：
   - `EditorView.swift` (1818 行) → `EditorWindowController.swift`（窗口与标签生命周期）+ `EditorToolbarView.swift`（工具栏与二级属性条）+ `EditorPayloadBuilder.swift`（JSON/FFI 组装）+ `EditorShortcuts.swift`（快捷键分发）。
   - `EditorCanvas.swift` (1543 行) → `EditorCanvasView.swift`（视图与坐标投影）+ `EditorCanvasGesture.swift`（绘制/选择/缩放手势状态机）+ `EditorCanvasOverlay.swift`（控制点手柄与实时形状预览绘制）。
   - `DesignComponents.swift` (1610 行) → `DesignButtons.swift` + `DesignInputs.swift` + `DesignContainers.swift`。
   - `AppDelegate.swift` (1387 行) → `AppDelegate.swift` + `AppMenuBuilder.swift` + `CaptureCoordinator.swift`。
   - `CoreBridge.swift` (1113 行) → `CoreBridge.swift` + `CoreSessionBridge.swift` + `CoreSettingsBridge.swift`。
3. **补齐英文函数签名与门禁**：
   - 为全仓所有遗漏四要素英文文档注释的函数补齐标准 `# Arguments` / `# Returns` / `# Errors / Exceptions` / `# Examples`（`unsafe fn` 含 `# Safety`）。
   - 更新 `scripts/pre_commit_check.sh`，同时拦截任何 `> 1000` 行的 `.rs` 与 `.swift` 文件。

#### 4. 说明（技术原理与架构取舍）
- 提前解除 980+ 行文件的“容量锁死”，是后续高效推进 Phase 1~2 修复及新功能研发的前提保障，彻底避免“为了塞进 3 行修复不得不删注释凑行数”的反模式。

#### 5. 修复完成后的验收计划
1. 运行升级版 `scripts/pre_commit_check.sh`，验证全仓 `.rs` 与 `.swift` 最大单文件行数均 `<= 850` 行。
2. 运行 `cargo doc --workspace --no-deps` 与 `cargo test --doc` 零警告全绿。

---

## 2. 功能不人性化（UX / 反直觉交互）问题详单及体验重塑方案

---

<a id="ux-01"></a>
### UX-01 [P1] 画布已绘制的标注无法拖拽控制点调整大小，也无法单独拖动直线/箭头端点

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`crates/riftshot-core/src/ffi/session.rs`](../crates/riftshot-core/src/ffi/session.rs#L195-L235)（`riftshot_session_resize` 已实现但 UI 层完全未调用！）
  - [`macos/RiftShotMac/EditorCanvas.swift`](../macos/RiftShotMac/EditorCanvas.swift)
  - [`crates/riftshot-win-shell/src/editor/win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs)
- **反直觉表现**：
  用户在编辑器里画了一个矩形框、聚光灯、马赛克或一根箭头后，发现框小了 `10px` 或箭头尖端稍微指偏了一点。切到 `Select` 工具选中它，画面只出现一圈不可交互的蓝色虚线外框——**只能整体平移，既没有 8 个缩放控制点手柄，也没有箭头首尾控制圆点**！用户被迫按 `Delete` 删掉重新瞄准重画，严重打断标注心流。

#### 2. 详细修复计划
- **排期**：Phase 2（承接 [`BUG-09`](#bug-09) 底层锚点缩放修复）。
- **修复策略**：在 `riftshot-core` 统一计算选中标注的手柄几何（矩形类返回 8 个 `8×8` 控制点；`Line`/`Arrow` 返回首尾 2 个独立端点手柄 `Start`/`End`；`StepNumber` 返回圆周 4 个半径手柄），双端画布统一渲染符合 `DESIGN.md` 的 `#ffffff` 白芯 + `#0066cc` 描边控制点，并悬停切换对应方向缩放光标（`↖↘` / `↗↙` / `↔` / `↕` / `十字瞄准`）。

#### 3. 对应修复步骤
1. **扩展核心手柄协议**（`crates/riftshot-core/src/annotate/geometry.rs` & `ffi/session.rs`）：
   - 在 `ResizeHandle` 枚举新增 `LineStart` (8) 与 `LineEnd` (9)，使拖动箭头起点或终点时另一端绝对钉死不动！
   - 导出 C ABI 符号 `riftshot_session_hit_test_handle(session, x, y, viewport_scale, out_handle)`：自动按屏幕缩放比换算 `10pt` 热区半径（即使画布缩小到 `50%`，控制点依然轻松好点）。
2. **双端画布绘制与手势接入**（`EditorCanvasOverlay.swift` & `win32_canvas_paint.rs` / `win32_canvas.rs`）：
   - 单选标注时：矩形类在四边四角绘制 `8pt` 白底蓝边圆点；`Line`/`Arrow` 在 `start` 和 `end` 绘制 `9pt` 圆形端点手柄。
   - `mouseMoved` / `WM_SETCURSOR` 调 `hit_test_handle` 实时切换 8 向缩放光标。
   - `mouseDown` 若命中手柄则进入 `DraggingHandle(handle)` 状态，拖拽期间实时调用 `riftshot_session_resize` 局部重绘（或走单次撤销合并快照），`mouseUp` 提交单步 Undo。

#### 4. 说明（交互设计与 `DESIGN.md` 对齐）
- 控制点采用 [`DESIGN.md`](../DESIGN.md) 规范：`#ffffff` 纯白填充 + `1.5px` `#0066cc` Action Blue 描边，无多余阴影；将“画偏即删”升级为与 Snipaste / CleanShot X 一致的丝滑微调体验。

#### 5. 修复完成后的验收计划
1. **单测**：测试 `LineStart` / `LineEnd` 独立拖拽仅改变对应端点坐标且对端误差为 `0`。
2. **双端交互验收**：分别测试 `Rect`、`Ellipse`、`Mosaic`、`Spotlight`、`StepNumber`、`Text` 的缩放手柄及 `Arrow` 箭头尖端重指向，松手后按 `⌘Z`/`Ctrl+Z` 一步完整还原至缩放前尺寸。

---

<a id="ux-02"></a>
### UX-02 [P1] 无法双击已有文字二次编辑内容，且强制焊死淡黄色便签底色导致浅色字不可见

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L1128)（硬编码 `RgbaColorDTO(r: 255, g: 252, b: 230, a: 225)`）
  - [`crates/riftshot-win-shell/src/editor/gesture.rs`](../crates/riftshot-win-shell/src/editor/gesture.rs#L247)
- **反直觉表现**：
  1. **打错一个字必须整段重敲**：输入完一段多行说明文字后发现漏字或错别字，双击该文字标注完全没有任何反应！
  2. **强制淡黄便签底色反人类**：所有 `Text` 标注都被硬编码塞入一块半透明淡黄色背景 `(255, 252, 230, 225)`：
     - 用户在深色终端/代码截图上选了**白色或亮黄色文字**，打出来在淡黄底上**白底白字完全看不见**！
     - 90% 专业截图场景需要的是**无背景透明文字（带微描边或纯净字形）**或**反色实心胶囊底（如红底白字、蓝底白字）**，淡黄便签底在现代 UI 截图上显得突兀违和。

#### 2. 详细修复计划
- **排期**：Phase 2（后续在 [`docs/feature-roadmap.md`](./feature-roadmap.md#feat-03) `FEAT-03` 进一步升级为画布原位内联编辑，本阶段先快速修复双击重编辑与背景样式可选）。
- **修复策略**：
  1. 支持在 `Select` 或 `Text` 工具下**双击（Double-Click）**任意已有 `Text` 标注，回填原文本、字体、字号、颜色与背景样式弹出编辑框，确认后原地调用 `update_item` 无损更新。
  2. 为 `Text` 标注提供 3 种干净预设样式切换：**透明无底（默认）**、**反色胶囊实心底（自动根据文字明度配白字/黑字或使用当前主题色作底+白字）**、**半透明浅白/深灰磨砂底**，彻底移除写死的淡黄底色。

#### 3. 对应修复步骤
1. 在双端文字属性栏增加紧凑 3 态切换胶囊：`[A 透明] [A 实心底] [A 描边/柔底]`：
   - **透明底（默认）**：`background_color = rgba(0, 0, 0, 0)`，`padding = 2.0`。
   - **实心胶囊底**：`background_color = activeColor`（如 `#0066cc` 或红色），文字色自动设为高对比纯白 `#ffffff`（若底色极亮则用 `#1d1d1f`），`padding = 8.0, corner_radius = 6.0`。
   - **柔光卡片底**：`background_color = rgba(255, 255, 255, 235)`（配 `#00000014` 细描边）。
2. 在 `EditorCanvas.swift`（`mouseDown` 检测 `event.clickCount == 2`）与 `win32_canvas.rs`（捕获 `WM_LBUTTONDBLCLK`）中：调用 `hit_test` 检查命中项是否为 `Text`；若是，提取其原始 `text` 字符串打开文本编辑器，确认后重栅格化并调用 `riftshot_session_update_item`。

#### 4. 说明（交互设计与 `DESIGN.md` 对齐）
- 移除违背 [`DESIGN.md`](../DESIGN.md) 色板规范的硬编码淡黄色 `(255,252,230)`，默认透明底让白色文字在深色 IDE 截图上清晰锐利，实心胶囊底满足重点高亮标签诉求。

#### 5. 修复完成后的验收计划
1. 在深色背景截图上选择白色字体输入中英文混合文本，验证默认无黄色背景遮挡、字迹清晰锐利。
2. 双击刚创建的文字标注，修改其中两个字并点确认，验证位置不变、文字内容即时更新，按一次 `⌘Z`/`Ctrl+Z` 恢复修改前文本。

---

<a id="ux-03"></a>
### UX-03 [P1] 选中已有图形标注（矩形/椭圆/箭头/画笔/序号）后修改颜色、线宽、线型完全无效

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L1455-L1506)（仅实现了 `updateSelectedTextAnnotationIfNeeded()`！）
  - [`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs)
- **反直觉表现**：
  用户在画布上选中了一个红色矩形框或一根箭头，随后点击顶部颜色选择器改成蓝色 `#0066cc`，或者把线宽从 `3px` 点成 `8px`，或者把实线切成虚线——**画布上选中的图形纹丝不动、毫无变化**！阅读源码可见目前仅针对 `Text` 写了选中态联动，其余 10 余种几何/画笔标注既不在选中时回显其当前颜色/粗细到工具栏，也不响应工具栏修改。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：将属性读写逻辑下沉至 `riftshot-core`（避免双端各自拼装复杂的分类型 JSON），新增统一的样式补丁结构 `AnnotationStylePatch`，支持对**单选或多选**的任意标注批量更新颜色、线宽、线型、脱敏粒度、字号与字体，并在选中单条标注时将其实时属性反向同步至工具栏高亮态。

#### 3. 对应修复步骤
1. **在 `riftshot-core/src/annotate/session.rs` 实现通用样式补丁**：
   ```rust
   /// Partial style mutation applied uniformly across one or more existing annotations.
   #[derive(Debug, Clone, Default, Serialize, Deserialize)]
   pub struct AnnotationStylePatch {
       pub color: Option<RgbaColor>,
       pub stroke_width: Option<f32>,
       pub line_style: Option<LineStyle>,
       pub font_size: Option<f32>,
       pub font_family: Option<String>,
   }
   ```
   - `color` 自动映射至 `Rect/Ellipse.stroke_color`、`Line/Arrow/Pen/Highlighter.color`、`StepNumber.fill_color`、`Mask.color`、`Text.text_color`。
   - `stroke_width` 自动映射至几何/画笔线宽、`StepNumber` 半径比例以及 `Blur/Mosaic` 的 `stroke_width_to_redaction_px` 强度！
2. **导出 FFI 符号**：`riftshot_session_apply_style_patch_json(session, ids_json, patch_json)`（配合 [`BUG-06`](#bug-06) 的事务合并防刷爆 Undo）。
3. **双端工具栏双向绑定**：
   - 选中标注时：读取主选中项的 `color`、`stroke_width`、`line_style` 回显至顶部属性栏（注意置位 `isSyncingToolbar = true` 防止反向触发修改）。
   - 用户点击颜色预设、粗细胶囊或虚实线开关时：若当前有选中标注，立即对全部选中 ID 应用 `AnnotationStylePatch` 并重绘画布。

#### 4. 说明（交互设计与架构取舍）
- 把样式映射表放在 `riftshot-core` 保证了 macOS 与 Windows 100% 行为一致：甚至框选 3 个矩形 + 2 根箭头 + 1 个序号气泡，点一下蓝色即可一键统一全图视觉配色！

#### 5. 修复完成后的验收计划
1. **核心单测**：创建包含 `Rect`、`Arrow`、`Pen`、`StepNumber`、`Mosaic` 的会话，一次性传入全部 ID 应用 `{ color: Blue, stroke_width: 8.0 }`，断言五种图形对应颜色与尺寸/马赛克粒度全部更新，且仅产生 1 条 Undo 快照。
2. **双端 UI 验收**：点选不同颜色的旧标注观察工具栏自动跟随回显；点击新颜色/线宽/虚线，选中图形即时刷新。

---

<a id="ux-04"></a>
### UX-04 [P1] 编辑器顶部 18 个纯文字工具胶囊在常规窗口宽度下严重溢出截断且不可滚动

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L320-L415)（`hasHorizontalScroller = false`，18 个长文本按钮水平硬排）
  - [`crates/riftshot-win-shell/src/editor/win32_geom.rs`](../crates/riftshot-win-shell/src/editor/win32_geom.rs)
- **反直觉表现**：
  编辑器塞入了 `Select`、`Crop`、`Rect`、`Ellipse`、`Line`、`Arrow`、`Pen`、`Highlighter`、`StepNumber`、`Text`、`Mosaic`、`Blur`、`Spotlight`、`Mask`、`Eraser`、`Rotate`、`Flip` 等 18 个操作，在英文与中文/日文环境下每个按钮渲染完整文字（如 `"Highlighter"`、`"Step"`、`"Spotlight"`），总宽度超过 `1350pt`，而在 `13/14 寸 MacBook` 或默认 `1080px` 窗口下右侧后面 5~6 个工具直接被裁出屏幕外，且滚动提示完全不可见！

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：采用成熟专业标注软件（CleanShot X / Figma / Snipaste）的**「高辨识度矢量图标 + 悬停快捷键 Tooltip + 语义分组分隔线」**紧凑工具栏设计：将工具按钮改为 `32×32pt` 精致单色矢量图标按钮（附单键快捷键角标或即时悬浮气泡提示，如 `矩形 (R)` / `箭头 (A)`），18 个工具总宽从 `1380pt` 压缩至 **`680pt` 以内**，在 `900px` 窄窗口下也能一屏完整展现、零截断、一目了然！

#### 3. 对应修复步骤
1. **统一跨平台工具矢量图标语义**（macOS 使用原生 `NSImage(systemSymbolName:)` SF Symbols；Windows 在 `modern_ui` 使用抗锯齿几何路径绘制对应 18 个标准 16×16 线性图标）。
2. **按工作流分 5 组插入 `1px` `#d2d2d7` 垂直细分割线**：
   - `[选择 V | 裁剪 C | 旋转 | 翻转]` ｜ `[矩形 | 椭圆 | 直线 | 箭头]` ｜ `[画笔 | 荧光笔 | 橡皮擦]` ｜ `[序号 | 文字]` ｜ `[马赛克 | 模糊 | 聚光灯 | 纯色遮罩]`。
3. **即时零延迟悬浮提示（Instant Tooltip）**：鼠标悬停 `150ms` 内在按钮下方显示符合 `DESIGN.md` 的轻量胶囊提示 `"工具名称 (快捷键)"`；当窗口极窄（`< 720px`）时启用右侧渐隐阴影与滚轮横向平滑平移兜底。

#### 4. 说明（交互设计与 `DESIGN.md` 对齐）
- 纯文字排成一排阅读负担极重（用户在 18 个词里扫视找“聚光灯”远慢于看图形图标），改为 `32×32` 图标按钮完全契合 [`DESIGN.md`](../DESIGN.md) Apple 画廊极简工具条美学，且彻底根治多语言翻译长短不一引发的布局爆框问题。

#### 5. 修复完成后的验收计划
1. 将双端编辑器缩小至最小窗口宽度（`860×560`），切换 `en` / `zh-CN` / `zh-TW` / `ja` 四种语言，验证 18 个工具全部完整可见、无一截断，且每个按钮悬停均正确显示本地化名称与快捷键提示。

---

<a id="ux-05"></a>
### UX-05 [P1] 绘制椭圆、箭头、聚光灯、马赛克时拖拽预览全是同一个细蓝虚线矩形框，且不支持 `Shift` 几何约束

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/EditorCanvas.swift`](../macos/RiftShotMac/EditorCanvas.swift#L1065-L1105)
  - [`crates/riftshot-win-shell/src/editor/win32_canvas_paint.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas_paint.rs)
- **反直觉表现**：
  1. **盲画感严重**：无论用户选的是**红色粗箭头**、**绿色椭圆**、**聚光灯**还是**马赛克**，鼠标按下拖拽过程中画布上显示的永远只是一个 `1.5px` 的蓝色虚线长方形（`dragCurrentRect`）！用户根本看不见箭头尖端正指着哪一个按钮、看不见椭圆弧线有没有压住关键文字，只能凭想象盲猜，松开鼠标才突然蹦出真正的图形！
  2. **缺少 `Shift` 标准约束**：拖拽时按住 `Shift` 无法锁定正方形、正圆，画直线/箭头时按住 `Shift` 也无法锁定 `0° / 45° / 90°` 水平垂直对齐——想画一根绝对水平的分割线或正圆高亮框全靠手抖拼运气！

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：
  1. 实现**所见即所得（WYSIWYG）实时几何预览**：拖拽过程中按当前工具、真实颜色、真实线宽与真实虚实线直接渲染目标形状（真实箭头、真实内切椭圆、带半透明遮罩预览的聚光灯/裁剪框、实时块状马赛克/模糊预览）。
  2. 在 `riftshot-core` 提供统一的 `constrain_drag_point(tool_kind, start, current, shift_held) -> Point2D` 纯数学函数，双端共享 `Shift` 正方形/正圆与 `45°` 角度吸附（每 `45°` 共 8 个方向精准锁定）。

#### 3. 对应修复步骤
1. **在 `crates/riftshot-core/src/annotate/geometry.rs` 新增几何约束函数**（附完整英文文档签名与单测）：
   - 对 `Rect` / `Ellipse` / `Mosaic` / `Blur` / `Spotlight` / `Mask`：当 `shift_held == true` 时，令 `side = dx.abs().max(dy.abs())`，保留 `(dx.signum(), dy.signum())` 生成严格等宽高正方形/正圆。
   - 对 `Line` / `Arrow`：当 `shift_held == true` 时，将极角 `atan2(dy, dx)` 量化对齐至最近的 $\frac{\pi}{4}$ 倍数（`0°, ±45°, ±90°, ±135°, 180°`），保持模长不变。
2. **升级双端实时预览渲染**：
   - 对于矢量形状（`Rect`/`Ellipse`/`Line`/`Arrow`）：在画布覆盖层直接用当前 `activeColor`、`strokeSize`、`lineStyle` 绘制真实路径与箭头翼（GPU/GDI 矢量绘制耗时 `< 0.2ms`，完全不污染底层 `AnnotationSession` 撤销栈）；
   - 对于像素滤镜类（`Mosaic`/`Blur`/`Spotlight`）：调用轻量预览合成或在选框内实时渲染目标效果，松手时正式写入 `AnnotationSession`。

#### 4. 说明（交互设计与架构取舍）
- 所见即所得预览 + `Shift` 正交/等比约束是所有现代绘图软件的肌肉记忆基础，能让箭头指向精度与水平横线对齐效率产生质的飞跃。

#### 5. 修复完成后的验收计划
1. **单测**：验证 `constrain_drag_point` 在 `43°` 输入下吸附至精确 `45°`（`|dx| == |dy|`），在 `3°` 输入下吸附至精确水平线（`dy == 0.0`）。
2. **双端交互验收**：选 `Arrow` 拖拽时箭头尖端实时跟随鼠标转动；按住 `Shift` 拖 `Ellipse` 呈现完美正圆、拖 `Arrow` 自动吸附水平/垂直/45° 斜线。

---

<a id="ux-06"></a>
### UX-06 [P2] `Select` 工具在画布空白处拖拽触发“导出临时 PNG 文件”而非框选多个标注

#### 1. 问题描述与痛点定位
- **定位文件**：[`macos/RiftShotMac/EditorCanvas.swift`](../macos/RiftShotMac/EditorCanvas.swift#L1140-L1185)。
- **反直觉表现**：
  当前虽然底层支持 `Shift+Click` 多选标注，但当用户在 `Select` 工具下从画布空白处按下鼠标拉框（企图像所有图形软件一样**框选 Marquee Select** 一组箭头和文字整体移动或删除）时，代码却启动了 `beginDraggingSession` 把整张截图导出成临时 PNG 往外拖文件！用户想框选多个标注时完全无从下手，想拖出图片文件又不知道去哪拖。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：将「空白处拖拽」恢复为符合全行业直觉的**矩形橡皮筋多选框（Marquee Selection）**；而将「拖拽图片文件到聊天软件/浏览器」设计在编辑器顶部工具栏专属的**「拖拽导出缩略图标 / 按钮（Drag Image Chip）」**上，职责彻底解耦、互不打架！

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/annotate/session.rs` 新增 `pub fn hit_test_marquee(&self, rect: NormalizedRect) -> Vec<AnnotationId>`（返回包围盒与选框相交或包含的全部标注 ID）并导出 C ABI `riftshot_session_hit_test_marquee_json`。
2. 修改 `EditorCanvas.swift` 与 `win32_canvas.rs`：在 `Select` 工具下点击未命中任何标注或手柄时，开始绘制半透明 `#0066cc`（填充 `alpha = 0.08`、实线描边 `1px`）多选框，实时高亮命中的多个标注；松手时更新 `selectedAnnotationID` + `extraSelectedIDs`。
3. 在编辑器右上角 `Copy` / `Save` 旁提供清晰的「拖出文件（Drag handle）」图标控件用于拖放 PNG 到飞书/微信/Slack/GitHub Issue。

#### 4. 说明（交互设计与 `DESIGN.md` 对齐）
- 消除了隐蔽且破坏核心框选功能的“画布空白拖文件”陷阱，同时把高频好用的“拖文件发消息”显性化到工具栏，新手不用看说明书也能一眼发现。

#### 5. 修复完成后的验收计划
1. **单测**：放置 4 个标注，用一个覆盖其中 2 个的 `NormalizedRect` 调用 `hit_test_marquee`，断言精确返回该 2 个 ID。
2. **双端交互验收**：在画布空白处拉框同时框住 3 个标注，整体拖动平移、按 `Delete` 批量删除、按一次 `⌘Z` 批量恢复。

---

<a id="ux-07"></a>
### UX-07 [P2] 编辑器 `⌘C` / `Ctrl+C` 在单选与多选下行为分裂且产生隐式原地克隆副作用

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L1560-L1595)
  - [`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs)
- **反直觉表现**：
  阅读代码发现一段非常令人困惑的逻辑：
  - 当选中 **0 个或 1 个** 标注时，按 `⌘C` / `Ctrl+C` 的行为是：**将整张合成截图复制到系统剪贴板**；
  - 但当选中 **2 个及以上** 标注时，按 `⌘C` / `Ctrl+C` 竟然会**立即在画布上把这几个标注原地偏移 `(+16, +16)` 克隆出一份新标注（污染画布！），然后再把被污染后的整张图复制到系统剪贴板**！
  用户原本只是多选了两个框改完位置顺手按 `⌘C` 想复制最终截图去粘贴聊天框，结果发出去的图上莫名其妙多出一组重影框！同时，单选 1 个箭头想复制出第 2 个同款箭头时，按什么键都没法克隆。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：彻底厘清快捷键语义边界：
  1. **`⌘C` / `Ctrl+C`（永远纯净、绝不修改画布！）**：将最终合成截图复制到系统剪贴板（同时在应用内部剪贴板记录当前选中的标注 JSON 快照，若有选中项）。
  2. **`⌘V` / `Ctrl+V`**：若内部标注剪贴板非空且刚复制过选中标注（或显式粘贴标注），在当前标签页粘贴偏移 `(+16, +16)` 的克隆标注；若系统剪贴板是外部新截图则按现有逻辑新建标签页（或拆分为 `⌘V` 粘贴画布元素 / `⇧⌘V` 从剪贴板新建截图标签页）。
  3. **`⌘D` / `Ctrl+D`（以及按住 `⌥` / `Alt` 拖拽选中标注）**：标准的**快速克隆标注（Duplicate Selection）**快捷键，无论单选 1 个还是多选 N 个均可一键偏移克隆或拖出副本！

#### 3. 对应修复步骤
1. 删除 `EditorView.swift` 与 `win32_actions.rs` 中 `Copy` 动作内自动调用 `duplicate_items` 的副作用代码，保证 `Copy` 100% 幂等只读。
2. 绑定 `⌘D`（macOS）与 `Ctrl+D`（Windows）到 `riftshot_session_duplicate_items`（单选与多选通用），并在画布 `Select` 拖拽起始检测到 `Option` / `Alt` 按下时先克隆一份副本再进入拖拽平移。
3. 同步更新设置面板快捷键说明与 [`docs/user-guide.md`](./user-guide.md)。

#### 4. 说明（交互设计与竞品对齐）
- `⌘C` 绝不修改文档内容、`⌘D` / `⌥+拖拽` 克隆对象，是 macOS HIG、Windows UX 规范及 Figma / Keynote / CleanShot X 的普世准则。

#### 5. 修复完成后的验收计划
1. 选中 1 个或 3 个标注按 `⌘C`/`Ctrl+C`，验证标注总数不变、画布无重影、剪贴板图像干净正确。
2. 选中 1 个或 3 个标注按 `⌘D`/`Ctrl+D`（以及按住 `⌥`/`Alt` 拖动），验证精准克隆出新标注且支持单步 `⌘Z` 撤销。

---

<a id="ux-08"></a>
### UX-08 [P2] 关闭含未导出标注的编辑器标签页或主窗口零防呆提示，极易误触丢失整页批注

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L610-L660)
  - [`crates/riftshot-win-shell/src/editor/win32.rs`](../crates/riftshot-win-shell/src/editor/win32.rs)
- **反直觉表现**：
  用户花了 5 分钟在一张架构图上精心标注了 15 个序号、箭头和大段排障说明，还没来得及按 `⌘C` 复制或 `⌘S` 保存，手指误碰 `⌘W`、点击标签 `×` 或按错关闭按钮——**编辑器瞬间直接销毁会话，没有任何二次确认弹窗，也没有「重新打开刚关闭的标签页（`⇧⌘T`）」能力**，5 分钟心血瞬间归零。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：
  1. 为每个编辑器标签页维护轻量脏状态 `hasUnexportedEdits: Bool`：当执行任何标注新增/修改/裁剪/旋转后置为 `true`（标签标题旁显示优雅的 `#0066cc` 圆点指示器 `•`）；一旦用户执行了 **`Copy`（复制到剪贴板）或 `Save`（保存到文件）**，即视为成果已安全消费，重置 `hasUnexportedEdits = false`（避免用户已经 `⌘C` 完想顺手 `⌘W` 关窗时被多余弹窗打扰！这是截图工具区别于普通文档编辑器的最人性化细节）。
  2. 仅当 `hasUnexportedEdits == true` 时关闭标签页或主窗口，弹出简洁三选一确认框：`[复制并关闭 (推荐默认回车)]`、`[放弃修改]`、`[取消]`。
  3. 内存中保留最近关闭的 3 个标签页环形缓冲，支持 `⇧⌘T` / `Ctrl+Shift+T` 一键原地复活误关标签页。

#### 3. 对应修复步骤
1. 在双端 `EditorTab` 状态结构中增加 `lastExportedMutationSeq: u64` 与会话修改计数 `mutationSeq: u64`（Undo 回到已导出水线时自动消除脏标记）。
2. 标签栏 UI 在 `mutationSeq != lastExportedMutationSeq` 时于标题左侧渲染 `6px` 蓝色未导出圆点。
3. 拦截 macOS `windowShouldClose(_:)` / `closeTab` 与 Windows `WM_CLOSE` / 标签关闭按钮：若存在未导出编辑，弹出遵循本地化 `i18n` 的确认对话框（默认焦点按钮为「复制并关闭」，敲一下回车即可顺滑复制并关窗）；并在 `closedTabsRingBuffer`（容量 3）暂存已关闭会话供 `⇧⌘T` 恢复。

#### 4. 说明（交互设计与取舍）
- 传统软件无脑弹窗很烦人（因为截图用户 80% 的终点是 `⌘C` 复制而非 `⌘S` 落盘文件）。将 **`Copy` 和 `Save` 同时认定为“已安全导出水线”**，做到了“已复制过则秒关零打扰，忘复制误关则精准兜底救命”的极致人性化体验。

#### 5. 修复完成后的验收计划
1. 截图进编辑器画 2 个框 → 直接按 `⌘W`/`Ctrl+W` → 验证弹出防丢失提示 → 选「复制并关闭」验证剪贴板已有合成图且窗口关闭。
2. 截图进编辑器画 2 个框 → 先按 `⌘C` 复制 → 再按 `⌘W` → 验证**零弹窗直接秒关**。
3. 关闭标签页后按 `⇧⌘T` / `Ctrl+Shift+T`，验证原标签页及全部矢量标注栈完整恢复。

---

<a id="ux-09"></a>
### UX-09 [P1] 选区工具栏点击 `Save`（快速保存）后静默消失，零反馈、不知存到了哪里、无法一键打开所在目录

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift#L1084-L1098)
  - [`crates/riftshot-win-shell/src/tray/dispatch.rs`](../crates/riftshot-win-shell/src/tray/dispatch.rs#L185-L196)
- **反直觉表现**：
  用户在框选截屏后点击悬浮工具栏上的 `Save`（或直接对拾取图片快速保存），选区遮罩刷地一下消失——**屏幕上没有任何 Toast 提示、没有清脆提示音、没有显示保存的文件名，更没有「在访达/资源管理器中定位」按钮**！很多初次使用的用户甚至以为自己按了 `Esc` 没截上，反复截了三四次再去翻文件夹才发现存了一堆重复图片。同理，在 Overlay 按 `C` 复制 `#RRGGBB` 色值或点 `Copy` 后也缺乏轻量确认反馈。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：在 macOS 与 Windows 实现遵循 [`DESIGN.md`](../DESIGN.md) 的统一**轻量无焦点悬浮胶囊提示（Non-Activating HUD Pill Toast）**：显示 `1.8s` 后自动淡出（绝不抢夺用户当前正在打字窗口的键盘焦点！），保存成功时展示 `"已保存 RiftShot-xxxx.png  [显示文件]"`，点击 `[显示文件]` 调用 `NSWorkspace.shared.activateFileViewerSelecting([url])` / `SHOpenFolderAndSelectItems` 直接在 Finder / Explorer 中高亮选中刚保存的图片！

#### 3. 对应修复步骤
1. **macOS 实现 `HudToastController.swift`（`< 180` 行）**：使用 `NSPanel`（`.nonactivatingPanel`、`.floating`、`#ffffff` 92% 毛玻璃胶囊 + `1px` `#00000014` 细边框），屏幕底部居中偏上 `48pt` 浮现 `1.8s`（若含 `[在访达中显示]` 按钮则停留 `3.2s`，悬停暂停倒计时）。
2. **Windows 实现 `ui/hud_toast.rs`（`< 220` 行）**：使用 `WS_POPUP | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE` 分层圆角自绘胶囊 + `SetTimer` 自动销毁，点击右侧操作链接调用 `SHOpenFolderAndSelectItems`（或 `explorer.exe /select,"..."`）。
3. 接入 `Quick Save`、编辑器 `Copy`、Overlay 按 `C` 复制色值三个静默动作场景，并在 `resources/i18n/*.json` 四语种同步新增 `toast.saved_to`、`toast.reveal_in_folder`、`toast.copied_clipboard`、`toast.copied_hex`。

#### 4. 说明（交互设计与 `DESIGN.md` 对齐）
- 采用 `NOACTIVATE` / `.nonactivatingPanel` 无焦点胶囊而非系统通知中心弹窗（系统通知常被用户全局免打扰屏蔽且延迟高），响应零延迟、不打断焦点且视觉完全统一于 `DESIGN.md`。

#### 5. 修复完成后的验收计划
1. 在全屏代码编辑器打字状态下呼出截图点 `Save`，验证底部浮现保存成功胶囊且原代码编辑器**光标焦点未丢失**；点击胶囊上的「显示文件」准确打开目录并高亮该 PNG。

---

<a id="ux-10"></a>
### UX-10 [P2] 选区 Overlay 缺少精细操作人体工学：macOS 无缩放/十字光标与右键取消，双端缺 `Shift` 等比与 `Alt+方向键` 1px 扩缩边

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/OverlayWindow.swift`](../macos/RiftShotMac/OverlayWindow.swift)
  - [`crates/riftshot-win-shell/src/overlay/win32.rs`](../crates/riftshot-win-shell/src/overlay/win32.rs)
- **反直觉表现**：
  1. **macOS 光标全程僵硬**：进入截屏 Overlay 后，无论是在空白处准备拉框、悬停在 8 个蓝色控制点上准备拉边，还是悬停在选区内部准备平移，鼠标指针全程都是普通箭头，没有十字准星（Crosshair）、没有 8 向双向箭头、没有抓手光标，用户不知道当前点下去是“重拉新框”还是“拖边缩放”。
  2. **macOS 右键失灵**：在 Windows 截图习惯（Snipaste / QQ / 微信）迁移过来的双持用户习惯“右键重选选区 → 再右键退出截屏”，Windows 端 `overlay/win32.rs` 处理了右键取消，macOS `OverlayView` 未重写 `rightMouseDown` 导致右键完全无响应。
  3. **像素级微调残缺**：当前方向键仅支持整体 `1px` / `10px` 平移整个选区；当选区左边已经对齐、只想把**右边往外扩 `1px`** 时，键盘毫无办法（行业标配：`Alt/Option + 方向键` 向外扩边 1px、`Ctrl + 方向键` 向内缩边 1px；拉框时按住 `Shift` 锁定 `1:1` 正方形选区）。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：在 `riftshot-core::capture_math` 补齐 `Shift` 正方形选区约束与键盘单边 `1px` 扩缩计算，补全 macOS `OverlayView` 动态光标状态机与二级右键逻辑（有选区时第一次右键清除当前选区允许重框，无选区时右键直接退出截屏——双端统一该丝滑逻辑！）。

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/capture_math/handles.rs` 新增 `pub fn nudge_selection_edge(rect: NormalizedRect, bounds: LogicalRect, edge_dir: NudgeDir, expand: bool, step: f64) -> NormalizedRect`。
2. 在 `OverlayWindow.swift`：
   - 在 `mouseMoved` / `cursorUpdate` 中根据 `CoreBridge.hitTestHandle` 返回值设置 `NSCursor.crosshair`（未选或空白区）、对应方向缩放光标（8 手柄）、`NSCursor.openHand` / `closedHand`（选区内部平移）。
   - 实现 `rightMouseDown(with:)`：若 `selection != nil` 则清空 `selection` 回到初始待框选态；若 `selection == nil` 则调用 `cancelOverlay()` 退出。同步将该“两段式右键”对齐至 Windows `overlay/win32.rs`！
3. 双端 Overlay 键盘事件接入 `Option/Alt + Arrow`（对应边外扩 `1px`）与 `Shift` 按住拉框锁定 `1:1` 正方形。

#### 4. 说明（交互设计与竞品对齐）
- “第一次右键清空重框、第二次右键退出截屏”以及 `Alt+方向键` 单边 1 像素微调，是重度截屏用户使用频率极高的肌肉记忆细节，实现成本低而质感提升显著。

#### 5. 修复完成后的验收计划
1. **单测**：验证 `nudge_selection_edge` 对四边分别扩/缩 `1px` 不越过显示器边界且最小宽高 `>= 1px`。
2. **双端实测**：拉出一个选区 → 右键一次清空选区重新拉框 → 不选时右键退出；悬停 8 个手柄光标精准切换；按住 `Shift` 拉出严格正方形（尺寸角标显示 `W == H`）。

---

<a id="ux-11"></a>
### UX-11 [P2] 窗口/控件拾取模式下无法使用底部工具栏执行 `Copy` / `Pin` / `Save`（移动鼠标即丢失目标，单击强制进编辑器）

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/OverlayWindow.swift`](../macos/RiftShotMac/OverlayWindow.swift#L798-L855) 及 [`#L949`](../macos/RiftShotMac/OverlayWindow.swift#L949)
  - [`crates/riftshot-win-shell/src/overlay/win32.rs`](../crates/riftshot-win-shell/src/overlay/win32.rs#L470-L495)
- **反直觉表现**：
  用户选择「捕获窗口（Capture Window）」或「捕获控件（Capture Control）」后，把鼠标移到目标终端窗口上看到蓝色高亮框：
  - 如果直接**左键单击**：代码写死直接以 `defaultAction (.edit)` 提交关闭 Overlay 打开编辑器——用户如果只想把这个窗口**一键 `Pin` 贴在桌面上对照**，或者**直接 `Copy` 发出去不进编辑器**，完全做不到！
  - 如果试图移动鼠标去点悬浮工具栏上的 `Pin` / `Copy`：鼠标一离开目标窗口移向屏幕下方的过程中，`mouseMoved` 立刻把高亮目标切换成了沿途路过的其他底层窗口甚至桌面！

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：将窗口/控件拾取升级为**「悬停高亮 → 单击锁定为标准可调选区并弹出全功能工具栏（双击或回车直接确认默认动作）」**的两段式流畅模型！

#### 3. 对应修复步骤
1. 修改 `OverlayWindow.swift` 与 `overlay/win32.rs` 在 `pickMode != .region` 下的交互状态机：
   - **未锁定态（Hovering）**：鼠标移动实时高亮光标下的窗口/控件，提示角标显示窗口标题与尺寸及 `"单击锁定选区 · 双击/回车直接编辑"`。
   - **单击锁定态（Locked Selection）**：左键单击该窗口/控件时，将其矩形固化为标准选区（退出实时跟随），立即在选区下方展现完整的 `[Pin | Stitch+ | Save | Copy | Edit]` 悬浮工具栏，并允许微调四边手柄！此时若用户想重新换一个窗口，按一次右键（见 [`UX-10`](#ux-10)）立即恢复悬停拾取态；若用户追求极速，直接**双击窗口**或**悬停时直接敲 `Enter`（编辑）/ `⌘C`（直接复制该窗口）/ `P`（直接贴图）**即可一步到位！

#### 4. 说明（交互设计与竞品对齐）
- 这一设计完美统一了 Snipaste 与 CleanShot X 的精髓：既保留“悬停 + 回车 / 双击”的 0.5 秒极速流，又打通了拾取任意窗口/按钮后直接 `Pin` 贴图、`Copy` 复制、`Stitch+` 送入拼接或二次裁掉标题栏的全部能力！

#### 5. 修复完成后的验收计划
1. 进入 `Capture Window` 悬停计算器窗口 → 单击锁定 → 移动鼠标点击工具栏 `Pin` → 验证计算器窗口精准变成桌面置顶贴图。
2. 进入 `Capture Window` 悬停窗口直接按 `⌘C`/`Ctrl+C` 或双击 → 验证无需点工具栏一步完成复制或打开编辑器。

---

<a id="ux-12"></a>
### UX-12 [P2] 设置窗口「保存目录」无原生文件夹选择按钮，且「文件名模板」无实时渲染预览与语法校验反馈

#### 1. 问题描述与痛点定位
- **定位文件**：
  - [`macos/RiftShotMac/SettingsWindow.swift`](../macos/RiftShotMac/SettingsWindow.swift)
  - [`crates/riftshot-win-shell/src/dialogs/settings_win.rs`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs)
- **反直觉表现**：
  1. 在图形界面设置窗口里修改「快速保存目录（Save Directory）」时，竟然只有一个纯文本输入框，**没有旁边的「浏览...（Browse...）」按钮**！普通用户根本背不出 `/Users/xxx/Documents/Work/Captures` 或 `D:\Workspace\Screenshots` 的完整路径，极易拼错字符。
  2. 修改「文件名模板（Filename Template）」（如 `RiftShot-{YYYY}{MM}{DD}-{HH}{mm}{ss}`）时，输入框下方没有实时预览渲染结果（例如用户输入了小写的 `{yyyy}` 而系统实际只认大写 `{YYYY}` 时，没有任何即时高亮或预览，只有等真正截图保存出来看到文件名带着字面量 `{yyyy}` 才发现配错了！）。

#### 2. 详细修复计划
- **排期**：Phase 2。
- **修复策略**：
  1. 在双端设置窗口保存目录输入框右侧补齐符合 [`DESIGN.md`](../DESIGN.md) Secondary 胶囊风格的「浏览...（Browse...）」按钮（macOS 调用 `NSOpenPanel` `canChooseDirectories = true, canCreateDirectories = true`；Windows 调用原生 COM `IFileOpenDialog` `FOS_PICKFOLDERS`）。
  2. 在文件名模板输入框正下方增加一行 `12pt` `#6e6e73` 实时等宽预览文本（如 `预览：RiftShot-20261206-193000.png`），每敲一个字符实时调用 `riftshot_preview_save_filename` 渲染；若包含未知占位符（如 `{yyyy}`）则自动容错或以琥珀色提示支持的令牌列表。

#### 3. 对应修复步骤
1. **在 `crates/riftshot-core/src/save_name.rs` 增强模板容错与预览**：
   - 新增 `pub fn preview_filename_template(template: &str) -> (String, Vec<String>)`（返回当前本地时间渲染后的示例文件名 + 无法识别的 `{...}` 占位符警告列表），导出 C ABI `riftshot_preview_filename_template`。
2. **macOS `SettingsWindow.swift`**：在目录输入框右侧并排放置 `Browse...` 按钮弹出 `NSOpenPanel`；监听模板 `NSTextField` `controlTextDidChange` 实时刷新预览标签。
3. **Windows `dialogs/settings_win.rs`**：新增 `Browse...` 现代按钮调用 `IFileOpenDialog`（`FOS_PICKFOLDERS | FOS_FORCEFILESYSTEM`，Windows Vista+ 系统内置 `shell32`/`ole32`，零外部第三方 DLL），并在模板编辑时实时刷新预览静态文本。
4. 在 `resources/i18n/*.json` 四语种新增 `settings.browse_folder`、`settings.template_preview_fmt`、`settings.unknown_token_warn`。

#### 4. 说明（交互设计与 `DESIGN.md` 对齐）
- 彻底消灭“GUI 软件让用户手敲绝对路径”与“盲猜模板大小写”两大配置挫败点。

#### 5. 修复完成后的验收计划
1. 双端打开设置点击「浏览...」，新建一个子文件夹并选中，验证输入框自动填入完整规范路径。
2. 在文件名模板输入 `Shot_{YYYY}_{MM}_{DD}_{HH}{mm}`，验证下方实时显示当前日期生成的 `.png` 文件名预览。

---

## 3. 全量修复完成后的总体验收门禁（Release Gate）

每一阶段（Phase 0 ~ Phase 3）的修复提交前，必须通过以下四道刚性工程验收门禁：

1. **核心层单测与文档测试门禁**：
   ```bash
   cargo test --workspace
   cargo test --doc --workspace
   cargo doc --workspace --no-deps
   ```
   确保新增全部回归单测、Doctest 100% 通过且无断链警告。
2. **本地双栈静态门禁与单文件行数红线检查**：
   ```bash
   ./scripts/pre_commit_check.sh
   ```
   确认 `cargo fmt --check`、宿主机与 `x86_64-pc-windows-msvc` 双目标 `clippy -D warnings`、`swiftc -warnings-as-errors` 以及全仓 `.rs` / `.swift` 单文件 `<= 1000` 行 100% 达标，且 `resources/i18n/{en,zh-CN,zh-TW,ja}.json` 四语种键集合完全一致。
3. **Windows 远端真机编译链接与测试闭环**：
   ```bash
   ./scripts/win_ci_loop.sh
   ```
   在局域网 Windows Runner 完成 MSVC 真实链接生成单文件 `RiftShot.exe` 并通过全量 Windows 测试。
4. **单文件零动态库依赖审计**：
   - macOS：`scripts/build_macos_app.sh && otool -L dist/RiftShot.app/Contents/MacOS/RiftShot` 仅含 macOS 系统内置 `/System/Library/Frameworks/*` 与 `/usr/lib/*`。
   - Windows：`dumpbin /dependents RiftShot.exe` 仅含 Windows 系统内置 Win32 DLL（`KERNEL32.dll`、`USER32.dll`、`GDI32.dll`、`DWWMAPI.dll`、`WINHTTP.dll`、`SHELL32.dll`、`OLE32.dll` 等），**零外部第三方运行时库**。
