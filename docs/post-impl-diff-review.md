# RiftShot 增量提交（`3e39c0d5..HEAD`）全量 Diff 代码审查、问题清单与修复验收方案

- **审查范围**：`3e39c0d53efd9b80ec3f038c641600b0001bd491..98ae781`（共 **65 个提交**、**160 个文件变更**，`+23,351 / -13,133` 行）
- **覆盖层**：`crates/riftshot-core`（共享纯 Rust 内核 + C ABI）、`crates/riftshot`（统一单二进制入口 + CLI）、`crates/riftshot-win-shell`（Windows Win32 原生薄壳）、`macos/RiftShotMac`（macOS AppKit/ScreenCaptureKit 原生薄壳）、`resources/i18n` 与 `docs/`
- **审查基准规范**：[`AGENTS.md`](../AGENTS.md)、[`DESIGN.md`](../DESIGN.md)、[`docs/code-review-report.md`](./code-review-report.md)、[`docs/feature-roadmap.md`](./feature-roadmap.md)

---

## 目录

- [0. 审查总览与基线核验结论](#0-审查总览与基线核验结论)
  - [0.1 自动化构建与静态门禁现状](#01-自动化构建与静态门禁现状)
  - [0.2 原计划与新特性落地闭环审计矩阵](#02-原计划与新特性落地闭环审计矩阵)
  - [0.3 全量发现问题总表（32 项）](#03-全量发现问题总表32-项)
  - [0.4 推荐修复批次路线图](#04-推荐修复批次路线图)
- [1. 功能性与内存安全 Bug（`DIFF-BUG-01` ～ `DIFF-BUG-13`）](#1-功能性与内存安全-bugdiff-bug-01--diff-bug-13)
- [2. 代码质量、安全边界与规范合规问题（`DIFF-CODE-01` ～ `DIFF-CODE-06`）](#2-代码质量安全边界与规范合规问题diff-code-01--diff-code-06)
- [3. 性能与系统资源管理问题（`DIFF-PERF-01` ～ `DIFF-PERF-05`）](#3-性能与系统资源管理问题diff-perf-01--diff-perf-05)
- [4. 功能人性化与跨平台体验问题（`DIFF-UX-01` ～ `DIFF-UX-08`）](#4-功能人性化与跨平台体验问题diff-ux-01--diff-ux-08)

---

## 0. 审查总览与基线核验结论

### 0.1 自动化构建与静态门禁现状

| 检查维度 | 核验结果 | 备注 |
| :--- | :--- | :--- |
| `cargo test --workspace` & `--doc` | ✅ 通过 | 单元测试与文档测试全部绿灯，但多处 UI 薄壳交互与跨层契约缺乏端到端覆盖 |
| `cargo clippy`（Host + `x86_64-pc-windows-msvc` `-D warnings`） | ✅ 通过 | 双端静态编译无警告 |
| `./scripts/pre_commit_check.sh` | ✅ 通过 | 所有 `.rs`/`.swift` 文件 `<= 1000` 行，但 `editor/mod.rs` 已达 `999` 行临界值 |
| 纯 Rust 单二进制依赖核查 | ✅ 通过 | 新增 `base64`、`dirs`、`image-webp`、`jpeg-encoder`、`zune-jpeg` 均为纯 Rust，零外部 `.dylib`/`.dll`、零 `[patch]` |
| 四语 `i18n` 键值对齐（`en`/`zh-CN`/`zh-TW`/`ja`） | ✅ 通过 | 四套语言包键集合 100% 一致 |
| 真实运行时端到端功能闭环 | ❌ 存在 **6 项 P0 级阻断缺陷** | macOS 文字/气泡无法落盘、macOS 滚动截图永远停在第 1 帧、macOS 美化面板无工具栏入口、Swift 悬垂指针 UB、重叠匹配 >50% 失效、气泡尾巴完全透明 |

### 0.2 原计划与新特性落地闭环审计矩阵

| 模块 / 计划编号 | 落地状态 | 审计结论摘要 |
| :--- | :---: | :--- |
| 原 `BUG-01..06`（C 头文件、更新器 loopback 校验、Windows 单实例、WinHTTP 大包、JPEG/WebP 接入） | ⚠️ 大部完成 | Rust 内核与 C 头文件已对齐，但 JPEG/WebP 解码前未校验尺寸上限（[`DIFF-CODE-01`](#diff-code-01)），Swift 侧 `isSafeDownloadURL` 仍缺端口边界检查（[`DIFF-CODE-03`](#diff-code-03)） |
| 原 `BUG-07..12`（Base64 序列化、旋转翻转、选区缩放手柄、多显示器裁剪） | ❌ 引入严重回归 | Rust `RasterTextBitmap` 改为 Base64 后 macOS 仍发整数数组导致反序列化报错（[`DIFF-BUG-01`](#diff-bug-01)）；`VirtualDesktopCrop.swift` 引入悬垂指针 UB（[`DIFF-BUG-03`](#diff-bug-03)）；双端控制柄缩放均存在坐标/事件顺序 Bug（[`DIFF-BUG-07`](#diff-bug-07)、[`DIFF-BUG-08`](#diff-bug-08)）；翻转文字仍变镜像反字（[`DIFF-BUG-09`](#diff-bug-09)） |
| `FEAT-01` 智能去重长图拼接（`stitch_overlap`） | ⚠️ 核心算法有缺陷 | 仅扫描 `<= 50%` 重叠且无纯色方差门控与固定顶底栏剔除，空白边距会 `0.0` 误差抢占，大重叠帧直接漏检（[`DIFF-BUG-04`](#diff-bug-04)、[`DIFF-PERF-03`](#diff-perf-03)、[`DIFF-PERF-04`](#diff-perf-04)） |
| `FEAT-02` 自动滚动长截图（`scroll_capture`） | ❌ 核心路径失效 | macOS 循环内重复裁剪同一张静态帧永远 1 帧退出（[`DIFF-BUG-02`](#diff-bug-02)）；Windows 在 UI 主线程同步 `sleep` 最长卡死 15.6 秒且滚轮步进重叠 `>50%` 无法去重（[`DIFF-PERF-02`](#diff-perf-02)、[`DIFF-UX-04`](#diff-ux-04)） |
| `FEAT-03` 画布内联文本编辑与 `Callout` 气泡标注 | ❌ 核心路径失效 | macOS 异步提交写死局部变量导致新建文字/气泡完全消失（[`DIFF-BUG-01`](#diff-bug-01)）；`Callout` 三角尾巴内部 alpha 计算反转为 `0` 导致尾巴全透明（[`DIFF-BUG-05`](#diff-bug-05)）；Windows 内联编辑框泄漏 GDI `HBRUSH`/`HFONT`（[`DIFF-PERF-01`](#diff-perf-01)） |
| `FEAT-04` 截图美化装裱工作台（`beautify`） | ❌ macOS 无入口 / 渲染缺陷 | macOS `beautifyBtn` 未挂入底部视图栈且开关按钮失效（[`DIFF-BUG-06`](#diff-bug-06)）；投影绘制成未模糊直角灰块刺穿圆角（[`DIFF-BUG-12`](#diff-bug-12)） |
| `FEAT-05` 高级贴图增强（透明度滚轮、折叠、阴影、贴图内标注） | ⚠️ 部分缺陷 | Windows 贴图内按 `Esc` 退出标注模式会误删全部已画标注（[`DIFF-BUG-11`](#diff-bug-11)）；双端贴图绘制过程缺少实时笔迹预览（[`DIFF-UX-06`](#diff-ux-06)） |
| `FEAT-06` 效率增强套件（开机自启、重复选区、快速贴图、剪贴板贴图） | ⚠️ 跨端行为偏差 | Windows 端实现完整；macOS 端「重复上次区域」和「快速贴图」仍弹出遮罩层等待手动确认而非静默秒截（[`DIFF-UX-01`](#diff-ux-01)） |

### 0.3 全量发现问题总表（32 项）

| 编号 | 级别 | 类别 | 模块 | 问题简述 |
| :--- | :---: | :---: | :--- | :--- |
| [`DIFF-BUG-01`](#diff-bug-01) | **P0** | Bug | macOS Editor | `Text`/`Callout` 异步闭包赋值死局部变量 + `rgba` 未迁 Base64，新建文字消失、改字号/重编辑必报错 |
| [`DIFF-BUG-02`](#diff-bug-02) | **P0** | Bug | macOS ScrollCapture | 循环内重复裁剪遮罩前冻结快照 + 后台线程读 `NSScreen.screens`，滚动截图永远 1 帧终止 |
| [`DIFF-BUG-03`](#diff-bug-03) | **P0** | Memory Safety | macOS FFI | `VirtualDesktopCrop.swift` 在 `withUnsafeBytes` 闭包外逃逸保存 `baseAddress` 悬垂指针（UB/UAF） |
| [`DIFF-BUG-04`](#diff-bug-04) | **P0** | Bug | `riftshot-core` | `detect_pair_overlap` 50% 上限漏检正常滚轮帧、纯色空白边 `0.0` 假匹配抢占、未剔除固定顶底栏 |
| [`DIFF-BUG-05`](#diff-bug-05) | **P0** | Bug | Core + 双端 Editor | `Callout` 三角尾巴内部 alpha 公式反转导致完全透明、基座漏减 `padding`、双端手势未分离尾尖与气泡 |
| [`DIFF-BUG-06`](#diff-bug-06) | **P0** | Bug | macOS Beautify | `beautifyBtn` 未加入 `bottomBar` 导致面板无法打开，且 `BeautifyPanel` 开关无标题/无事件无法关闭 |
| [`DIFF-BUG-07`](#diff-bug-07) | **P1** | Bug | macOS Canvas | 缩放手柄命中混用 `28pt` 边距坐标系，且拖拽缩放未重绘位图、未合并 Undo 手势 |
| [`DIFF-BUG-08`](#diff-bug-08) | **P1** | Bug | Win32 Canvas | `WM_LBUTTONDOWN` 先跑图形命中导致点击角点手柄先取消选中、漏调 `SetCapture` 且泄漏预览态 |
| [`DIFF-BUG-09`](#diff-bug-09) | **P1** | Bug | `riftshot-core` | 水平翻转/旋转将文字位图镜像成反字或倒置、矩形变换 `-1px` 漂移、裁剪/复制漏平移 `Callout.tail_tip` |
| [`DIFF-BUG-10`](#diff-bug-10) | **P1** | Bug | Core + 双端 Editor | 文字/序号缩放方向反直觉且反复重采样糊化、`Callout` 缺手柄、改色漏刷位图、`Spotlight` 压暗前景标注 |
| [`DIFF-BUG-11`](#diff-bug-11) | **P1** | Bug | Win32 Pin | Pin 标注模式下按 `Esc` 退出会调用 `clear_markup` 清空所有已绘标注（与 macOS 语义相反） |
| [`DIFF-BUG-12`](#diff-bug-12) | **P1** | Bug | `riftshot-core` | `beautify` 阴影画成直角实心块刺出圆角四角，圆角硬裁剪有锯齿且透明像素直写穿透背景 |
| [`DIFF-BUG-13`](#diff-bug-13) | **P1** | Bug | macOS Overlay | 多屏副显示器放大镜与 `C` 取色未减去显示器逻辑偏移，`displayUnder` Y 轴翻转方向错误 |
| [`DIFF-CODE-01`](#diff-code-01) | **P1** | Security | `riftshot-core` | JPEG/WebP 解码与 Beautify 渲染在检查 `MAX_IMAGE_BYTES` 前先行分配全量内存，存在解压炸弹 OOM |
| [`DIFF-CODE-02`](#diff-code-02) | **P2** | Code | `riftshot-core` | JPEG `exif_orientation` 未兼容连续 `0xFF` 填充字节与 `RSTn` 无长度标记 |
| [`DIFF-CODE-03`](#diff-code-03) | **P2** | Security/Code | macOS / Core | Swift `isSafeDownloadURL` loopback 前缀缺端口分隔校验；`resolve_save_directory` 漏处理裸 `~` 与 `~\` |
| [`DIFF-CODE-04`](#diff-code-04) | **P2** | Compliance | 双端壳层 + Core | `editor/mod.rs`（999 行）等 7 个文件逼近 1000 行红线，后续修复极易触发门禁失败 |
| [`DIFF-CODE-05`](#diff-code-05) | **P2** | Compliance | Rust Workspace | 增量修改的 51 个非测试 Rust 函数缺失完整的 `AGENTS.md` 四段式英文文档签名 |
| [`DIFF-CODE-06`](#diff-code-06) | **P2** | Compliance | `docs/` + `README*` | `docs/ffi-abi.md` 漏记 4 个新 C ABI 符号，`docs/index.md` 与四语 `README*.md` 未同步新特性 |
| [`DIFF-PERF-01`](#diff-perf-01) | **P1** | Perf/Leak | Win32 Editor | 内联编辑框每次 `WM_CTLCOLOREDIT` 泄漏 `HBRUSH` 且销毁漏删 `HFONT`，引发 GDI 句柄耗尽 |
| [`DIFF-PERF-02`](#diff-perf-02) | **P1** | Perf/Freeze | Win32 Scroll | 托盘 UI 主线程同步执行 `60 × 260ms` `sleep` 阻塞消息循环最长 15.6 秒 |
| [`DIFF-PERF-03`](#diff-perf-03) | **P1** | Perf | `riftshot-core` | 重叠检测全分辨率 $O(H^2 W)$ 逐像素扫描，`ScrollStitchSession` 驻留全部原始帧并重复计算重叠 |
| [`DIFF-PERF-04`](#diff-perf-04) | **P2** | Perf/Logic | Core + Stitcher | `StitchQueue::estimate` 忽略 `Auto` 重叠裁切导致尺寸预估失真，且主线程同步合成大图卡顿 |
| [`DIFF-PERF-05`](#diff-perf-05) | **P2** | Perf | macOS Editor | 调节美化滑块或拖拽标注时每帧全量重跑整图美化合成与 CPU 拷贝 |
| [`DIFF-UX-01`](#diff-ux-01) | **P1** | UX | macOS Workflow | `repeatLastRegionCapture` 与 `quickPinCapture` 未直接静默裁剪，无历史区域时按键毫无反馈 |
| [`DIFF-UX-02`](#diff-ux-02) | **P1** | UX | 双端 Editor | macOS 保存/复制后未重置 `isDirty` 导致误弹未保存警告；Windows 关闭脏标签页仍无防误关提示 |
| [`DIFF-UX-03`](#diff-ux-03) | **P1** | UX | macOS Stitcher | 点击 `Capture+` 后硬编码 `0.6s` 定时器强行唤醒拼接窗，打断正在框选的截图遮罩 |
| [`DIFF-UX-04`](#diff-ux-04) | **P2** | UX | 双端 ScrollCapture | 滚动截图无实时帧数/高度悬浮条、无法主动按 `Esc`/点击完成保留已截内容、Windows 混排 DPI 偏移 |
| [`DIFF-UX-05`](#diff-ux-05) | **P2** | UX | Win32 InlineText | 内联编辑框字号未乘画布缩放比例且带垂直滚动条，输入态与落盘文字大小/换行不一致 |
| [`DIFF-UX-06`](#diff-ux-06) | **P2** | UX | 双端 Pin | 贴图轻量标注拖拽过程中无实时图形/荧光笔预览轨迹，松手才突然出现 |
| [`DIFF-UX-07`](#diff-ux-07) | **P2** | UX Parity | Win32 Shell | Windows 缺快捷保存成功气泡、画布空白拉框多选（Marquee）与 `Shift` 正交/等比绘制约束 |
| [`DIFF-UX-08`](#diff-ux-08) | **P2** | UX | macOS Overlay/Editor | macOS 19 个纯文字工具在窄窗口下隐藏溢出无视觉提示；选区遮罩 8 个手柄缺方向缩放光标 |

### 0.4 推荐修复批次路线图

```mermaid
flowchart LR
    B0["Batch 0: 先拆分超长临界文件<br/>DIFF-CODE-04"] --> B1["Batch 1: P0 阻断与内存安全清零<br/>DIFF-BUG-01..06"]
    B1 --> B2["Batch 2: P1 几何/GDI泄漏/解码安全<br/>DIFF-BUG-07..13, DIFF-CODE-01, DIFF-PERF-01..03"]
    B2 --> B3["Batch 3: P1/P2 人性化与双端对等<br/>DIFF-UX-01..08, DIFF-PERF-04..05"]
    B3 --> B4["Batch 4: 规范签名与文档全量收口<br/>DIFF-CODE-02..03, DIFF-CODE-05..06"]
```

---

## 1. 功能性与内存安全 Bug（`DIFF-BUG-01` ～ `DIFF-BUG-13`）

---

### <a id="diff-bug-01"></a>【DIFF-BUG-01】[P0] macOS `Text` 与 `Callout` 工具异步闭包写死局部变量 + `RasterTextBitmap.rgba` 未迁移至 Base64，导致文字/气泡无法创建且重编辑必报错

- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift)（第 `150-228`、`325-345`、`535-560`、`695-725` 行）
  - [`crates/riftshot-core/src/annotate/mod.rs`](../crates/riftshot-core/src/annotate/mod.rs)（第 `126-135`、`180-198` 行）
- **问题现象与根因分析**：
  1. **异步闭包写死已退栈的局部变量**：在 `commitToolGesture()`（第 `150-228` 行）中，代码声明了局部变量 `var jsonPayload: String?`，随后在 `.text`（第 `155` 行）和 `.callout`（第 `172` 行）分支中调用 `presentInlineTextEditor(...)`。`presentInlineTextEditor` 仅将 `InlineTextEditorOverlay` 挂载到画布上并**立即同步返回**，此时 `jsonPayload` 仍为 `nil`，外层 `if let json = jsonPayload` 判断为假后直接退出函数。当用户稍后按 `⌘+Enter` 或点击外部触发逃逸闭包 `commit: { text in ... }` 时，闭包仅执行了 `jsonPayload = try self.buildTextAnnotationJSON(...)`——把 JSON 写进了早已无人读取的捕获局部变量中，**既未调用 `tab.session.addAnnotationJSON(json)`，也未调用 `refreshRenderedImage()`**！导致 macOS 上新建 `Text` 和 `Callout` 标注 100% 消失。
  2. **JSON 协议不兼容引发反序列化崩溃弹窗**：Rust 内核 `RasterTextBitmap.rgba`（`annotate/mod.rs:130, 180-189`）已在本次重构中升级为 **Base64 字符串**（`base64_rgba` serde 模块，且不保留数组回退兼容）。但 Swift 侧 `buildTextAnnotationJSON`（第 `337` 行）仍然输出 `"rgba": bmp.rgba.map { Int($0) }`（JSON 整数数组），而 `buildCalloutAnnotationJSON`（第 `395` 行）却用了 `Data(bmp.rgba).base64EncodedString()`。一旦走入 `Text` 落盘、选中文字调整字号/字体（`updateSelectedTextAnnotationIfNeeded`，第 `551` 行）或双击重编辑（`editSelectedText`，第 `710` 行），Rust `serde_json` 立即抛出 `invalid type: sequence, expected a string` 错误并弹出模态 `NSAlert`！
- **详细修复说明**：
  1. 在 `EditorViewAnnotations.swift` 中统一将 `buildTextAnnotationJSON` 的 `"rgba"` 字段改为 `Data(bmp.rgba).base64EncodedString()`，彻底删除 `bmp.rgba.map { Int($0) }`（不仅修复协议报错，还将 JSON 体积缩小约 75%）。
  2. 新增统一落盘辅助方法 `appendCommittedAnnotationJSON(_ json: String, in tab: EditorTab)`：内部执行 `let newId = try tab.session.addAnnotationJSON(json)`、`selectedIds = [newId]`、`tab.isDirty = true`、`refreshRenderedImage()` 及状态栏刷新。
  3. 在 `commitToolGesture()` 的 `.text` 与 `.callout` 分支中，捕获当前 `tab` 引用，在 `presentInlineTextEditor` 的 `commit` 闭包内直接构造 JSON 并调用 `appendCommittedAnnotationJSON(json, in: tab)`，最后直接 `return`，不再依赖外层同步的 `jsonPayload` 变量。
- **验收列表**：
  - [ ] 在 macOS 编辑器选择 `Text` 工具点击画布，输入中英文多行文本，按 `⌘+Enter` 或点击画布空白处，文字立即清晰渲染在画布上且自动处于选中态。
  - [ ] 选中刚创建的 `Text` 标注，切换字体（System / Serif / Mono）与字号滑块，画布文字实时更新且零 `NSAlert` 报错。
  - [ ] 双击已有 `Text` 标注进入内联重编辑，修改内容后提交，原位置文字更新且 `⌘Z` 可一步撤销回修改前内容。
  - [ ] 选择 `Callout` 工具拖拽并输入文字提交，气泡与文字正常落盘显示、支持选中与 `⌘Z` 撤销。

---

### <a id="diff-bug-02"></a>【DIFF-BUG-02】[P0] macOS `ScrollCapture` 循环内重复裁剪遮罩前的同一张冻结快照 + 后台线程越权读取 `NSScreen.screens`，导致滚动截图永远在第 1 帧终止

- **涉及文件**：
  - [`macos/RiftShotMac/ScrollCapture.swift`](../macos/RiftShotMac/ScrollCapture.swift)（第 `115-225` 行）
- **问题现象与根因分析**：
  1. **数据源完全冻结**：`ScrollCapture.start`（第 `120` 行）在弹出框选遮罩前调用了一次 `MacScreenCapture.captureAllDisplays` 得到静态数组 `displays`，随后将 `displays` 原封不动传入 `runScrollLoop(displays: displays, region: region, ...)`（第 `143` 行）。在 `for _ in 0..<maxFrames` 循环内（第 `192-203` 行），每次发送 `postScrollWheel` 并 `Thread.sleep(0.26)` 后，代码调用的是 `cropRegion(display: display, region: region)`——**裁剪的仍然是内存里最初那张从未更新过的 `display.image` 结构体**！因此第 0 次循环裁出的字节与初始帧 `first` 100% 逐字节相同，Rust `riftshot_scroll_session_push_rgba` 立即返回 `RIFTSHOT_SCROLL_DUPLICATE (1)` 并触发 `break`，macOS 滚动截图永远只能截到初始单屏画面！
  2. **AppKit 线程安全违规**：`runScrollLoop` 运行在 `Task.detached(priority: .userInitiated)` 后台线程中（第 `142` 行），却在第 `186` 行直接读取 `@MainActor` 隔离属性 `NSScreen.screens.first?.frame.height`，在开启 Main Thread Checker 时会直接触发运行时违规警告甚至崩溃。
- **详细修复说明**：
  1. 在主线程启动滚动循环前预先缓存主屏高度 `let primaryHeight = NSScreen.screens.first?.frame.height ?? 0` 以及目标 `CGDirectDisplayID`（`display.displayID`），严禁在后台线程访问 `NSScreen`。
  2. 为 `MacScreenCapture` 增加基于 `SCScreenshotManager.captureImage(contentFilter:configuration:)` 的单显示器或指定逻辑矩形实时异步抓帧方法 `captureDisplayLive(displayID: CGDirectDisplayID) async throws -> CapturedDisplay`（排除 RiftShot 自身窗口）。
  3. 将 `runScrollLoop` 改为真正的 `async` 任务：每轮先调用 `postScrollWheel(at: centerGlobal, primaryScreenHeight: primaryHeight)`，执行 `try await Task.sleep(nanoseconds: 250_000_000)`，再调用 `try await MacScreenCapture.captureDisplayLive(displayID: targetDisplayID)` 获取滚动后的**实时新帧**并裁剪推入 `riftshot_scroll_session_push_rgba`。
  4. 连续遇到 2 次 `.duplicate`（给慢速异步加载网页留出 1 次缓冲重试）才判定触底结束循环。
- **验收列表**：
  - [ ] 在 macOS 打开浏览器长网页或长代码文件，触发「滚动截图」框选内容区，应用自动向下滚动多屏并生成完整长图打开于编辑器中（输出高度显著大于单屏选区高度）。
  - [ ] 滚动到底部无法继续滚动时，自动检测到底部重复帧并在 0.6 秒内平滑结束合成，不陷入死循环。
  - [ ] 在 Xcode / `SWIFT_STRICT_CONCURRENCY` 下运行滚动截图，零后台线程访问 AppKit API 警告。

---

### <a id="diff-bug-03"></a>【DIFF-BUG-03】[P0] `VirtualDesktopCrop.swift` 在 `Data.withUnsafeBytes` 闭包外逃逸保存 `baseAddress` 裸指针（Use-After-Free 未定义行为）

- **涉及文件**：
  - [`macos/RiftShotMac/VirtualDesktopCrop.swift`](../macos/RiftShotMac/VirtualDesktopCrop.swift)（第 `34-62` 行）
- **问题现象与根因分析**：
  在 `VirtualDesktopCrop.crop(displays:region:)` 中（第 `35-48` 行）：
  ```swift
  for display in displays {
      var slice = RiftShotRgbaSlice(...)
      display.image.rgba.withUnsafeBytes { raw in
          let buf = raw.bindMemory(to: UInt8.self)
          slice = RiftShotRgbaSlice(data: buf.baseAddress, len: display.image.rgba.count, ...)
      }
      frames.append( RiftShotDisplayFrame(..., pixels: slice, ...) )
  }
  return try frames.withUnsafeBufferPointer { framesPtr in
      let res = riftshot_crop_virtual_desktop(framesPtr.baseAddress, framesPtr.count, rect)
      ...
  ```
  Swift 官方内存模型明确规定：`Data.withUnsafeBytes` 提供的 `UnsafeRawBufferPointer.baseAddress` **仅在该闭包执行期间有效**（对于内联小 `Data`、切片 `Data` 或桥接 `NSData`，闭包退出后临时固定缓冲区即失效释放）。将其存入 `frames` 数组并在闭包退出后传给 C FFI `riftshot_crop_virtual_desktop` 读取，属于典型的**指针逃逸 / Use-After-Free 未定义行为（UB）**，在 AddressSanitizer 或特定内存布局下会读取垃圾像素或直接 `EXC_BAD_ACCESS` 崩溃。
- **详细修复说明**：
  编写递归嵌套固定辅助函数 `withLockedDisplayFrames(_ displays: [CapturedDisplay], index: Int = 0, accumulated: inout [RiftShotDisplayFrame], body: ([RiftShotDisplayFrame]) throws -> CoreImageData) rethrows -> CoreImageData`：在递归栈帧中依次嵌套打开每个 `displays[index].image.rgba.withUnsafeBytes`，直到所有显示器像素指针全部处于激活固定期（Pinned Scope）内时，在最内层调用 `frames.withUnsafeBufferPointer { riftshot_crop_virtual_desktop(...) }`。由于显示器数量通常仅 `1..6` 台，递归深度极浅且 100% 符合 Swift 严格指针生命周期保证。
- **验收列表**：
  - [ ] 代码中不存在任何将 `withUnsafeBytes` / `withUnsafeBufferPointer` 的 `baseAddress` 赋值给外部变量并在闭包外消费的写法。
  - [ ] 单屏及双屏/三屏跨显示器框选截图各连续执行 20 次，裁剪图像边缘严丝合缝、无花屏或崩溃。
  - [ ] 使用 `-sanitize=address` 编译 Swift 壳层执行多屏裁剪，ASan 零报错。

---

### <a id="diff-bug-04"></a>【DIFF-BUG-04】[P0] `detect_pair_overlap` 50% 重叠上限漏检正常滚轮帧、纯色空白边 `0.0` 误差假匹配抢占、且未剔除固定顶栏/底栏

- **涉及文件**：
  - [`crates/riftshot-core/src/stitch_overlap/matcher.rs`](../crates/riftshot-core/src/stitch_overlap/matcher.rs)（第 `12-66` 行）
  - [`crates/riftshot-core/src/scroll_capture.rs`](../crates/riftshot-core/src/scroll_capture.rs)（第 `59-98` 行）
- **问题现象与根因分析**：
  1. **50% 重叠上限与滚动步进严重冲突**：`matcher.rs:35` 硬编码了 `let max_overlap = (first.height().min(second.height()) / 2) as usize;`（最多只搜 50% 高度重叠）。然而双端自动滚动长截图每次仅滚动 `3` 个滚轮刻度（约移动窗口高度的 `15%～25%`），相邻两帧的实际重叠高达 **`75%～85%`**！由于搜索上限卡死在 `50%`，`detect_pair_overlap` 必然返回 `None`，随后 `ScrollStitchSession::push_frame`（`scroll_capture.rs:80-85`）把未匹配帧当作 `overlap_rows: 0` 全帧原样拼接，导致滚轮截出的长图每隔 200px 就把整屏内容重复堆叠一遍！
  2. **纯色/空白边缘 `mean == 0.0` 假阳性死锁**：匹配循环从 `overlap = min_overlap (8)` 从小到大遍历，采用严格小于 `if mean < best_diff` 更新最优解，且**没有任何纹理信息量（方差/梯度）校验**。只要上一帧底部 8 行与下一帧顶部 8 行恰好是纯白网页留白或纯黑编辑器背景，在 `overlap = 8` 时就会算出 `mean = 0.0`；此后哪怕真正的图文重叠在 `overlap = 240`（`mean = 0.2`），因为不可能 `< 0.0`，算法永远死锁在 `overlap = 8`！反之，两张完全不相关的白底文档也会因为上下各有 8px 白边而被误判重叠。
  3. **固定顶栏/底栏（Sticky Header / Footer）干扰**：现代网页、IDE 标签栏、聊天窗口输入框在滚动时保持像素静止。当前算法强制从 `first` 的最后一行（`height - overlap`）和 `second` 的第 `0` 行开始比对，只要存在 `40px` 固定导航栏或底部状态栏，滚动内容区永远无法对齐。
- **详细修复说明**：
  1. **放宽重叠搜索上限**：为匹配参数增加场景配置（或在通用匹配中将 `max_overlap` 提升至 `min_h * 92 / 100`，仅保留至少 `max(16, min_h * 8 / 100)` 的有效新增步进，避免 `100%` 静止帧与正常微滚混淆）。
  2. **自动剥离静止顶底栏（Sticky Margin Detection）**：在相邻帧宽度相同时，先从顶部向下、从底部向上逐行比对 `first[y]` 与 `second[y]`，若行均色差 `< 2.0`，分别记为静止顶栏 `top_static`（上限 `height / 3`）和静止底栏 `bottom_static`（上限 `height / 3`）。重叠搜索在有效滚动视口 `first[top_static .. h1 - bottom_static]` 的尾部与 `second[top_static .. h2 - bottom_static]` 的头部之间进行；合成时第一帧保留顶栏、中间帧裁去 `top_static + overlap` 与 `bottom_static`、最后一帧保留底栏。
  3. **引入行纹理方差门控与大重叠优先平局策略**：预计算每行的水平梯度能量（相邻像素差绝对值均值）。若重叠窗口内的平均纹理能量低于阈值（纯色块），禁止仅凭纯色匹配胜出；同时对误差同处于极低置信区间（如 `mean <= 1.5`）的候选重叠行数，优先选择**重叠面积更大 / 纹理特征更丰富**的对齐位置，彻底消除 `8px` 白边抢占。
- **验收列表**：
  - [ ] 新增单元测试：两张 `800×600` 图像滚动 `120px`（即 `480px = 80%` 重叠），`detect_pair_overlap` 精确返回 `480`。
  - [ ] 新增单元测试：上下各有 `24px` 纯白留白、真实图文重叠为 `220px` 的两张截图，精确返回 `220` 而非 `8` 或 `24`；两张内容完全不同但上下各有 `30px` 纯白边距的截图，返回 `None`（不误裁）。
  - [ ] 新增单元测试：顶部带 `48px` 固定导航栏、底部带 `32px` 固定状态栏的两帧滚动截图，去重合成后中间不出现重复导航栏或断裂文字。

---

### <a id="diff-bug-05"></a>【DIFF-BUG-05】[P0] `Callout` 气泡标注三角形尾巴内部计算公式反转导致 100% 透明、基座坐标漏减 `padding`、且双端交互无法拉开尾尖与气泡

- **涉及文件**：
  - [`crates/riftshot-core/src/annotate/callout.rs`](../crates/riftshot-core/src/annotate/callout.rs)（第 `175-210` 行）
  - [`crates/riftshot-core/src/annotate/raster.rs`](../crates/riftshot-core/src/annotate/raster.rs)（第 `244-275` 行）
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift)（第 `170-185`、`369-413` 行）
  - [`crates/riftshot-win-shell/src/editor/win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs)（第 `366-381` 行）
  - [`crates/riftshot-win-shell/src/editor/inline_text.rs`](../crates/riftshot-win-shell/src/editor/inline_text.rs)（第 `418-435` 行）
- **问题现象与根因分析**：
  1. **尾巴内部 Alpha 公式写反 + 未除以边长归一化**：在 `fill_callout_tail`（`callout.rs:202`）中：
     ```rust
     let fade = 1.0f32 - (e0.abs().min(e1.abs()).min(e2.abs())).min(1.0);
     let alpha = (f32::from(fill.a) * fade).round().clamp(0.0, 255.0) as u8;
     ```
     首先，`e0, e1, e2` 是未经边长归一化的二维叉积（量纲为 `边长 × 像素距离`，在 `80px` 长的尾巴内部轻易达到 `500.0` 以上）；其次，抗锯齿本应是距离边界越远越不透明（`signed_dist.clamp(0.0, 1.0)`），这里却写成了 **`1.0 - min_e.min(1.0)`**！导致三角形内部所有满足 `min(|e|) >= 1.0` 的像素全部算出 `fade = 0.0`（`alpha = 0`），**整个对话框尾巴内部 100% 透明消失**！
  2. **尾巴基座矩形漏减 `padding`**：在 `raster.rs:247-260` 中，圆角气泡背景绘制在 `(*x - *padding, *y - *padding, tw + 2*padding, th + 2*padding)`，而紧接着第 `254` 行调用 `compute_callout_tail_base` 传入的却是 `(*x, *y, tw + 2*padding, th + 2*padding)`（左上角漏减了 `*padding`），导致尾巴根部相对气泡向右下偏移了 `(padding, padding)`，当尾尖在左侧或上方时尾巴与气泡之间直接悬空脱节！
  3. **双端创建手势均无法正常设置尾尖**：
     - **Windows 端**（`win32_canvas.rs:366-381`）：左键刚按下（`WM_LBUTTONDOWN`）就直接弹出了内联编辑框，把 `anchor` 和 `tail_anchor` 都设成了同一个点击点 `clamped_pt`（`inline_text.rs:424` 传入 `tail_tip: anchor`），尾尖永远插在气泡左上角内部，根本没有尾巴！
     - **macOS 端**（`EditorViewAnnotations.swift:172-184`）：虽然采集了拖拽起点 `first` 与终点 `last`，却把文本输入框定位在了尾尖 `first` 处，且在 `buildCalloutAnnotationJSON` 中把气泡坐标设成了 `min(first, last)` 而非 `last`，导致向右下方拖拽时气泡左上角与尾尖 `first` 完全重合！
- **详细修复说明**：
  1. **修复 `fill_callout_tail` 抗锯齿光栅化**：预先计算三角形三条有向边的单位长度 `len0, len1, len2`（若退化 `< 1e-3` 直接返回），对采样点 `(px + 0.5, py + 0.5)` 计算归一化有向边距离 `d0 = orient * e0 / len0`、`d1 = orient * e1 / len1`、`d2 = orient * e2 / len2`（其中 `orient` 为三角形绕向符号 `signum(edge_fn(b0, b1, tip))`），当 `min_d = d0.min(d1).min(d2)` 满足 `min_d > -0.5` 时，覆盖率 `coverage = (min_d + 0.5).clamp(0.0, 1.0)`，以此乘上 `fill.a` 进行 `blend_pixel` 混合，同时可选沿着两条外侧边 `b0->tip`、`b1->tip` 绘制与气泡一致的描边。
  2. **对齐基座矩形**：在 `raster.rs:254` 将 `compute_callout_tail_base` 的前两个参数修正为 `*x - *padding, *y - *padding`。
  3. **统一双端拖拽创建手势**：规定 `Callout` 创建手势为「**按下处 `first` = 箭头指向的尾尖 `tail_tip`，拖拽释放处 `last` = 气泡文本锚点 `(x, y)`**（若用户仅单击未拖拽，即 `dist(first, last) < 6px`，默认将尾尖自动偏置到气泡左下方 `(x - 24, y + h + 20)`）」。拖拽过程中实时绘制从 `first` 指向光标的气泡预览虚线/轮廓，松开鼠标（`mouseUp` / `WM_LBUTTONUP`）后在 `last` 位置弹出内联文本编辑框。
- **验收列表**：
  - [ ] 新增单元测试：渲染一个填充色 `#FF3B30FF` 的 `Callout`（气泡在 `(120, 80)`，尾尖在 `(40, 40)`），采样尾巴三角形质心像素，断言其色彩等于 `#FF3B30FF`（完全不透明），且尾巴根部与圆角气泡无缝衔接无空隙。
  - [ ] 在 macOS 与 Windows 编辑器选择 `Callout`，从目标按钮按下拖向空白处松手，输入框出现在松手处；输入文字确认后，实心气泡位于松手处、尖角精准指向按下处。
  - [ ] 单击不拖拽直接输入文字确认，自动生成带默认左下指向尾巴的标准对话框气泡。

---

### <a id="diff-bug-06"></a>【DIFF-BUG-06】[P0] macOS 美化装裱按钮未挂载到工具栏视图层级，且 `BeautifyPanel` 启用开关缺失标题与点击绑定

- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewToolbar.swift`](../macos/RiftShotMac/EditorViewToolbar.swift)（第 `195-228` 行）
  - [`macos/RiftShotMac/BeautifyPanel.swift`](../macos/RiftShotMac/BeautifyPanel.swift)（第 `25-30`、`62-88`、`105-135` 行）
- **问题现象与根因分析**：
  1. **入口按钮完全丢失**：在 `EditorViewToolbar.swift:200` 中虽然配置了 `configureActionButton(beautifyBtn, key: "beautify.button", action: #selector(toggleBeautifyDrawer))`，但在第 `212-224` 行构建底部操作栏 `NSStackView(views: [...])` 时**漏掉了 `beautifyBtn`**！整个 macOS 编辑器界面没有任何按钮或菜单项能打开美化抽屉面板，`FEAT-04` 在 macOS 上对用户完全不可见。
  2. **面板内启用开关残缺**：在 `BeautifyPanel.swift` 中，`private let enableChip = EditorToolbarButton(frame: .zero)`（第 `27` 行）既没有设置 `enableChip.title`，也没有绑定 `enableChip.onPress = { [weak self] in self?.toggleEnabled() }`（第 `62-87` 行），而 `toggleEnabled()` 方法虽已定义却从未被调用。一旦用户点了预设色块开启美化后，在面板内根本无法点击开关将其关闭还原！
- **详细修复说明**：
  1. 在 `EditorViewToolbar.swift:212-224` 的底部操作栏 `NSStackView` 中将 `beautifyBtn` 插入 `stitchTabsBtn` 左侧（或与 Windows 一致置于主操作组旁），并为其补充快捷键（如 `⌘B`）及激活态高亮（当 `tab.beautifyEnabled == true` 时按钮呈 `isSelected = true`）。
  2. 在 `BeautifyPanel.swift` 初始化与 `applyLocalizedStrings()` 中为 `enableChip` 设置本地化标题 `L.tr("beautify.enable")`，绑定 `enableChip.onPress = { [weak self] in self?.toggleEnabled() }`，并在 `syncControls()` 中同步 `enableChip.isSelected = config.enabled`。
- **验收列表**：
  - [ ] 打开 macOS 标注编辑器，底部工具栏清晰显示「美化 / Beautify」按钮，点击后右侧/底部美化抽屉平滑展开。
  - [ ] 点击任一渐变预设或阴影/内边距/圆角滑块，画布实时渲染装裱背景且工具栏「美化」按钮同步高亮。
  - [ ] 点击美化面板内的「启用美化」开关芯片可随时一键关闭装裱恢复原图，再次点击可恢复刚才的装裱参数。

---

### <a id="diff-bug-07"></a>【DIFF-BUG-07】[P1] macOS 控制柄缩放存在 `(28pt, 28pt)` 坐标系错位，且拖拽缩放未重绘位图、未合并撤销手势

- **涉及文件**：
  - [`macos/RiftShotMac/EditorCanvasDrawing.swift`](../macos/RiftShotMac/EditorCanvasDrawing.swift)（第 `240-262` 行）
  - [`macos/RiftShotMac/EditorCanvasInteraction.swift`](../macos/RiftShotMac/EditorCanvasInteraction.swift)（第 `15-32` 行）
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift)（第 `451-466`、`656-678` 行）
- **问题现象与根因分析**：
  1. **坐标系混用错位 `28pt`**：`EditorCanvasDrawing.swift` 在计算选中框 `selectedOutlines` 时已经加上了画布底座内边距 `pedestalPadding = 28`（视图坐标系），但 `EditorCanvasInteraction.mouseDown`（第 `19` 行）调用 `handleHit(at: imagePoint)` 传入的却是减去了底座偏移后的**图像坐标系点**！导致用户必须往左上方偏离 `28pt` 空点才能命中右下角缩放手柄，直接点击可见的小白方块手柄反而点不中！
  2. **拖拽缩放画面不刷新且污染撤销栈**：`handleResizeSelected`（`EditorViewAnnotations.swift:656-676`）在每次 `mouseDragged` 时直接调用 `tab.session.resizeSelected(...)`，既没有在按下手柄时调用 `tab.session.beginGesture()` / 松手时调用 `endGesture()`（若用普通更新每移 1px 压入一条 Undo；若用 `resizeSelected` 则因缺少快照无法一步撤销），更糟糕的是第 `669` 行调用了 `tab.session.patchDrag()`（该函数仅对 `beginDrag` 移动手势有效，此时返回空补丁！）且**从未调用 `refreshRenderedImage()`**！结果拖拽手柄时只有外框虚线动，底下的矩形/椭圆/箭头位图纹丝不动！
- **详细修复说明**：
  1. 废弃 Swift 侧自行拼凑的视图空间手柄命中，直接在 `EditorCanvasInteraction.mouseDown` 中将图像坐标 `imagePoint` 与当前缩放反算的容差半径 `tolerance = 8.0 / zoomScale` 传给 Rust 内核 `tab.session.hitTestHandle(x: imagePoint.x, y: imagePoint.y, tolerance: tolerance)`（复用 Core 精确的 8 向 + 起止点手柄命中逻辑），并在 `mouseMoved` 中同步更新 8 向缩放鼠标光标。
  2. 在开始拖拽手柄（`mouseDown` 命中手柄）时调用 `tab.session.beginGesture()`，在 `handleResizeSelected` 中调用 `tab.session.resizeSelected(...)` 后调用 `refreshRenderedImage()`（或局部脏区合成），在 `mouseUp` 结束拖拽时调用 `tab.session.endGesture()` 并标记 `tab.isDirty = true`。
- **验收列表**：
  - [ ] 在 macOS 编辑器绘制矩形、椭圆、箭头、马赛克后切到 `Select` 工具，精准点击任一可见白色控制柄即可拖动缩放/改端点，不同缩放倍率（`50%`、`100%`、`200%`）下均零偏移命中。
  - [ ] 拖动控制柄过程中图形本体与选中轮廓实时同步变形，松手后按一次 `⌘Z` 即可完整还原到拖拽前的尺寸。

---

### <a id="diff-bug-08"></a>【DIFF-BUG-08】[P1] Windows 编辑器 `WM_LBUTTONDOWN` 先执行形状命中再测控制柄，导致点击角点手柄先取消选中、漏调 `SetCapture` 且泄漏预览状态

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs)（第 `318-355`、`405-425` 行）
- **问题现象与根因分析**：
  1. **事件判定顺序颠倒**：在 `Select` 工具的 `WM_LBUTTONDOWN` 分支（第 `320-333` 行）中，代码**先**执行了 `let hit = selection::select_extending(&mut tab.session, img_pt, shift)`，**后**判断 `if hit.is_some()` 才去调用 `tab.session.hit_test_handle(img_pt.x, img_pt.y, tol)`！对于已选中的 `Ellipse`（椭圆四角包围盒手柄位于椭圆弧线外部）、`Arrow` 端点外侧或带 `6px` 外扩边距的选中框手柄，用户点击角点手柄时 `hit_test_kind` 返回 `None`，`select_extending` 当场**清空选中集**，紧接着 `hit_test_handle` 因无选中项直接失效！用户永远点不到椭圆或小图形的四角缩放手柄！
  2. **缺少鼠标捕获与预览状态泄漏**：命中手柄分支（第 `325-332` 行）提前 `break` 或跳过 `dragging_selection = true`，导致第 `410` 行的 `if should_capture { SetCapture(hwnd); }` 条件不成立（鼠标一旦拖出画布窗口松开就卡死在缩放态）；若误入后续 `begin_drag_preview` 分支还会在会话中残留未关闭的 `drag_preview`。
- **详细修复说明**：
  1. 在 `Select` 工具收到 `WM_LBUTTONDOWN` 且未按 `Shift` 时，**第一步优先调用 `tab.session.hit_test_handle(img_pt.x, img_pt.y, handle_tol)`**（其中 `handle_tol = (8.0 / viewport.zoom).max(4.0)`）。
  2. 若命中手柄：保留当前选中项不变，调用 `tab.session.begin_gesture()`，记录 `resizing_handle = Some(handle)`、`last_drag_pt = Some(img_pt)`，立即调用 `SetCapture(hwnd)` 并直接返回，绝不调用 `select_extending` 或 `begin_drag_preview`。
  3. 未命中手柄时，才走原有的 `select_extending` 选中切换与移动拖拽逻辑；在 `WM_LBUTTONUP` 与 `WM_CAPTURECHANGED` 中对称调用 `end_gesture()`、清理 `resizing_handle = None` 并调用 `ReleaseCapture()`。
- **验收列表**：
  - [ ] 在 Windows 编辑器绘制椭圆、聚光灯、矩形与箭头，选中后直接点击包围盒四角白色手柄（尤其是椭圆弧外的四角），100% 进入缩放态而非取消选中。
  - [ ] 按住手柄快速拖出画布边界再松开鼠标，缩放正常结束且鼠标不再粘连跟随。
  - [ ] 缩放完成后按一次 `Ctrl+Z` 可一步撤销整次缩放手势。

---

### <a id="diff-bug-09"></a>【DIFF-BUG-09】[P1] `transform.rs` 水平翻转/旋转将 `Text` 与 `Callout` 字形位图镜像成反字或倒置、矩形变换存在 `-1px` 漂移、且裁剪/复制漏平移 `Callout.tail_tip`

- **涉及文件**：
  - [`crates/riftshot-core/src/annotate/transform.rs`](../crates/riftshot-core/src/annotate/transform.rs)（第 `170-221`、`355-398`、`616-655` 行）
  - [`crates/riftshot-core/src/annotate/geometry.rs`](../crates/riftshot-core/src/annotate/geometry.rs)（第 `345-365` 行）
- **问题现象与根因分析**：
  1. **文字位图镜像变反字 / 倒置**：`flip_horizontal`（第 `616-655` 行）对 `Text` 和 `Callout` 的 `raster_bitmap` 直接调用了 `flip_bitmap(bmp)`，将每一个汉字/英文字母像素左右翻转成了镜面反字！同时 `rotate_cw` 将文字竖着转成 90°/180° 倒置（而无 `raster_bitmap` 的内置矢量字体却保持水平正向阅读，同一会话两种路径行为完全分裂）。在截图工具中旋转或镜像底图时，标注框的锚点位置应随画布做几何变换，但文本框内的文字本身必须保持正向可读！
  2. **矩形旋转/翻转 `-1px` 累积漂移**：`rotate_rect`（第 `184` 行）使用了连续区间上错误的离散下标公式 `let new_x = height.saturating_sub(1) as f32 - (y + h);`（正确连续几何变换应为 `height as f32 - (y + h)`；同理 `flip_rect` 第 `189` 行应为 `width as f32 - (x + w)`）。例如在 `100×100` 画布上对位于 `(0, 0, 100, 100)` 的全屏马赛克连续旋转 4 次 90°，坐标会漂移成 `(-2, -2, 100, 100)`，右侧和底边露出 `2px` 未打码的原图隐私像素！
  3. **裁剪与复制漏平移 `Callout.tail_tip`**：`geometry.rs:355` 的 `translate_kind` 在 `AnnotationKind::Callout` 分支中只平移了 `*x += dx; *y += dy;`，**漏掉了 `tail_tip.x += dx; tail_tip.y += dy;`**！（注意 `session.rs` 拖拽移动单独写了平移，所以普通拖动看似正常，但 `crop.rs:62` 画布裁剪与 `duplicate.rs:64` `⌘D`/`Ctrl+D` 复制标注均依赖 `translate_kind`！）一旦裁剪画布或复制气泡，气泡飞到了新位置，尾巴尖却死死钉在裁剪前的旧坐标上拉出横跨全图的畸形长刺！
- **详细修复说明**：
  1. 在 `geometry.rs:355` 的 `translate_kind` 中补齐 `tail_tip.x += dx; tail_tip.y += dy;`。
  2. 将 `transform.rs` 中的 `rotate_rect` 与 `flip_rect` 修正为精确连续边界公式：`new_x = height as f32 - (y + h)` 与 `new_x = width as f32 - (x + w)`（对点坐标 `rotate_pt`/`flip_pt` 同步审视连续像素中心与边界一致性，确保连续 4 次 90° 旋转或 2 次水平翻转后所有标注坐标误差 `< 1e-4`）。
  3. 在 `transform.rs` 处理 `Text` 与 `Callout` 时，仅将其外接锚点矩形 `(x, y, bw, bh)`（以及 `Callout` 的 `tail_tip`）变换到新画布对应位置，**保留 `raster_bitmap` 本身正向不翻转、不倒置**。
- **验收列表**：
  - [ ] 新增单元测试：含全部 11 种 `AnnotationKind`（含带 `raster_bitmap` 的 `Text` 和 `Callout`）的画布，连续执行 4 次 `rotate_cw` 或 2 次 `flip_horizontal` 后，所有标注几何坐标与初始值完全一致（零 `-1px` 漂移），且翻转后 `raster_bitmap` 字节保持正向未镜像。
  - [ ] 新增单元测试：对含 `Callout` 的会话执行 `crop` 与 `duplicate_selected`，断言 `tail_tip` 与 `(x, y)` 同步偏移 `(dx, dy)`，相对向量 `(tail_tip.x - x, tail_tip.y - y)` 严格不变。

---

### <a id="diff-bug-10"></a>【DIFF-BUG-10】[P1] `StepNumber`/`Text`/`Callout` 缩放方向与糊化问题、`Callout` 缺失控制柄、选中改色漏刷位图、以及 `Spotlight` 遮罩压暗前景标注

- **涉及文件**：
  - [`crates/riftshot-core/src/annotate/geometry.rs`](../crates/riftshot-core/src/annotate/geometry.rs)（第 `500-548` 行）
  - [`crates/riftshot-core/src/annotate/hit_test.rs`](../crates/riftshot-core/src/annotate/hit_test.rs)（第 `62-85`、`118-135` 行）
  - [`crates/riftshot-core/src/annotate/session_style.rs`](../crates/riftshot-core/src/annotate/session_style.rs)（第 `105-135` 行）
  - [`crates/riftshot-core/src/annotate/raster_veil.rs`](../crates/riftshot-core/src/annotate/raster_veil.rs)（第 `110-132` 行）
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift)（第 `735-775` 行）
- **问题现象与根因分析**：
  1. **反向手柄拖拽方向颠倒 & 位图反复重采样糊化**：`geometry.rs:502-545` 在缩放 `StepNumber`、`Text`、`Callout` 时忽略了 `handle` 枚举值，一律用 `let delta = if dx.abs() >= dy.abs() { dx } else { dy }` 乘进半径或字号。当用户向左上角外侧拉动 `TopLeft` / `Left` / `Top` 手柄试图**放大**序号或文字时，因为 `dx < 0, dy < 0`，图形反而**缩小**！同时 `Text`/`Callout` 在每次鼠标移动事件中对 `bmp` 原地调用 `resize_bilinear`，来回缩放两三次后原生高清字体即退化成一团模糊马赛克。
  2. **`Callout` 无任何控制柄 & `Text` 手柄框漏算 `padding`**：`hit_test.rs:78` 对 `Callout` 直接走了 `_ => return None`，导致无法通过手柄拖动调整 `Callout` 尾尖指向或气泡大小；且 `Text` 分支（第 `66` 行）未减去背景块 `*padding`。
  3. **选中改色（Restyle）失效**：
     - `EditorViewAnnotations.swift:745` 在修改选中 `"text"` 颜色时写的是 `kind["color"] = rgbaDict(currentColor)`，而 `AnnotationKind::Text` 的字段名是 **`"text_color"`**！同时完全漏掉了 `"callout"`、`"mask"`、`"mosaic_rect"`、`"blur_rect"`，且未重新用新颜色渲染 `raster_bitmap`。
     - Rust 侧 `session_style.rs:112` 虽然改了 `*text_color = c`，但保留了旧颜色烘焙的 `raster_bitmap`，由于 `raster.rs` 优先直接贴 `raster_bitmap`，画面上文字颜色根本不会变！
  4. **`Spotlight` 聚光灯遮罩压暗前景标注且无法被橡皮擦擦除**：`raster_veil.rs:110-130` 在画完所有前景标注（箭头、气泡、文字）和 `Eraser` 之后，才在最顶层叠画 `draw_spotlights_union` 半透明黑幕！导致用户为了给聚光灯外的区域做解释而画在暗区的红色箭头、白色文字或 `Callout` 气泡全部被黑幕压暗发灰，且 `Eraser` 擦不掉聚光灯。
- **详细修复说明**：
  1. **修正手柄投影符号**：根据 `ResizeHandle` 的方位对 `(dx, dy)` 取外法向符号（例如 `Left`/`TopLeft`/`BottomLeft` 对 `dx` 取 `-dx`；`Top`/`TopLeft`/`TopRight` 对 `dy` 取 `-dy`），并在缩放 `Top`/`Left` 侧手柄时同步锚定对侧边不跳动；拖拽结束（`mouseUp`）时在薄壳层根据最新 `font_size` 重新用原生 CoreText / DirectWrite（GDI）生成高清 `raster_bitmap`。
  2. **为 `Callout` 增加尾尖控制柄与四角手柄**：在 `ResizeHandle` 中增加 `TailTip`（或复用 `Start` 对应 `tail_tip`），使选中 `Callout` 后可直接拖动尾尖指向任意目标位置，同时修正 `Text` / `Callout` 包围盒含 `padding` 偏移。
  3. **统一走 Core `restyle_selected` 并在位图重着色**：在 `session_style.rs` 修改 `Text`/`Callout` 的 `text_color` 时，同步遍历 `raster_bitmap` 像素将 RGB 通道替换为新 `text_color`（保留原字形抗锯齿 `alpha` 通道！无需跨 FFI 即可零失真即时变色！），macOS 直接调用 `riftshot_session_restyle_selected` 替代手工拼 JSON。
  4. **调整 `Spotlight` 图层合成顺序**：在 `raster_veil.rs` 中先按底层遮罩层绘制 `Mosaic`/`Blur`/`Spotlight` 联合暗幕，再按序绘制前景几何/文字/气泡标注；或仅对位于 `Spotlight` 图层下标之前的标注应用暗幕，使聚光灯之后添加的说明箭头与 `Callout` 保持 100% 高亮锐利。
- **验收列表**：
  - [ ] 向外拉动 `StepNumber`、`Text` 的左上角/左侧/顶部手柄时图形正常放大，松手后字体笔画依然锐利无糊化。
  - [ ] 选中 `Callout` 后可单独拖动尾尖控制柄自由改变箭头指向位置。
  - [ ] 选中已落盘的 `Text` 或 `Callout`，点击调色盘切换红/蓝/绿颜色，文字与气泡色彩立即同步更新。
  - [ ] 先拉一个 `Spotlight` 聚光灯，再在暗区画指向亮区的红色箭头与白色 `Callout` 气泡，箭头与气泡保持鲜亮原色不被暗幕遮暗。

---

### <a id="diff-bug-11"></a>【DIFF-BUG-11】[P1] Windows 贴图（Pin）标注模式下按 `Esc` 退出会误调 `clear_markup` 清空所有已绘标注

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/pin/markup.rs`](../crates/riftshot-win-shell/src/pin/markup.rs)（第 `220-235`、`268-285` 行）
  - 对比参考：[`macos/RiftShotMac/PinWindowMarkup.swift`](../macos/RiftShotMac/PinWindowMarkup.swift)（第 `104-110` 行）
- **问题现象与根因分析**：
  用户在 Windows 贴图窗口上开启荧光笔/矩形/箭头工具画完多处重点标记后，习惯性按 `Esc` 退出「绘制模式」回到正常的「拖动/滚轮缩放贴图模式」。但在 `pin/markup.rs:229` 中，`VK_ESCAPE` 调用了 `exit_mode(hwnd)`，而 `exit_mode`（第 `270-280` 行）直接执行了 **`clear_markup(pin); pin.markup = None;`**——把用户刚辛辛苦苦画在贴图上的所有标记一次性全部删光了！（而在 macOS `PinWindowMarkup.swift:107` 中，按 `Esc` 调用的是 `annotator?.deactivate()`，仅退出画笔工具态，已画在贴图上的标记完整保留，只有右键点「清空标记」才会删除）。
- **详细修复说明**：
  1. 在 `PinMarkup` 结构体中增加 `pub(super) active: bool` 字段区分「是否存在已绘标记会话」与「当前鼠标左键是否处于画笔绘制模式」。
  2. 按下 `Esc`（当 `markup.active == true` 时）或再次点击当前已激活的画笔菜单项时，仅将 `markup.active = false`、`markup.stroke.clear()` 并刷新光标/标题栏提示，**完整保留 `markup.session` 中已绘制的标注以及合成后的 `pin.bgra` 图像**；当 `markup.active == false` 时再按 `Esc`，才走原有的关闭贴图窗口逻辑。
  3. 仅在右键菜单明确点击 `PIN_MARK_CLEAR`（「清空标记」）时才调用 `clear_markup(pin)` 清空会话。
- **验收列表**：
  - [ ] 在 Windows 贴图上用荧光笔和箭头画出 3 处标记，按一次 `Esc`：已画标记 100% 保留在贴图上，此时左键拖动贴图可正常移动窗口位置，右键复制/保存贴图时包含这 3 处标记。
  - [ ] 在非绘制模式下再按一次 `Esc`，该贴图窗口正常关闭；右键点击「清空标记」可清空标记保留原贴图。

---

### <a id="diff-bug-12"></a>【DIFF-BUG-12】[P1] `beautify` 渲染器将阴影画成未模糊直角灰块刺穿圆角四角，且圆角二值硬裁剪有锯齿、透明像素直写穿透背景

- **涉及文件**：
  - [`crates/riftshot-core/src/beautify/render.rs`](../crates/riftshot-core/src/beautify/render.rs)（第 `42-99` 行）
- **问题现象与根因分析**：
  1. **直角硬块假阴影刺穿圆角**：在 `render_beautified`（第 `43-54` 行）中，`if config.shadow` 分支只是用一个双重 `for` 循环在 `(pad + 6, pad + 10)` 处画了一个**没有任何高斯/盒式模糊、且没有圆角裁剪的纯直角半透明黑框**！当截图圆角 `corner_radius = 12..24` 时，截图左上、右上、左下、右下四个圆角弧线外侧会直接刺出四个尖锐的 90° 灰色直角块，视觉观感极差，完全违背 [`DESIGN.md`](../DESIGN.md) 的柔和弥散投影规范。
  2. **圆角边缘锯齿（Aliasing）**：`blit_rounded`（第 `91` 行）使用整数平方比较 `dx * dx + dy * dy > r * r` 直接 `continue` 丢弃像素，圆角弧线呈明显阶梯状锯齿。
  3. **透明像素穿透渐变背景**：第 `95` 行直接调用 `dst.set_pixel(..., src.pixel(sx, sy))` 覆盖目标缓冲而非 Alpha Over 混合。若输入截图本身带有透明圆角（如 macOS 窗口抓取自带透明边缘或 PNG 透明图标），截图透明区域的 `alpha = 0` 会直接把底下刚铺好的渐变背景擦成透明破洞！
- **详细修复说明**：
  1. **实现基于圆角矩形有向距离场（Rounded-Rect SDF）的解析式柔和投影与抗锯齿裁剪**：
     - 定义圆角矩形 SDF 函数 `rounded_rect_sdf(px: f32, py: f32, cx: f32, cy: f32, half_w: f32, half_h: f32, radius: f32) -> f32`。
     - **绘制柔和弥散阴影**：当 `config.shadow == true` 时，围绕偏移中心 `(cx, cy + shadow_offset_y)`（如 `offset_y = 10.0, blur_sigma = 18.0`）在阴影包围盒内用 `sdf` 计算平滑衰减（如近似高斯积分 `erfc` 或二次平滑阶跃 `smoothstep(0.0, blur_radius, -sdf)`），将柔和圆角阴影以 Alpha Over 叠合到渐变底板上——既零额外全图缓冲分配、算法复杂度仅与阴影边缘带宽相关，又能生成媲美 macOS 原生窗口丝滑无棱角的圆角弥散投影！
     - **抗锯齿圆角贴图与 Alpha Over 合成**：在 `blit_rounded` 中计算采样点 `(sx + 0.5, sy + 0.5)` 到内截图圆角矩形的 `sdf`，取圆角遮罩覆盖率 `mask_alpha = (0.5 - sdf).clamp(0.0, 1.0)`，将源像素有效透明度设为 `src.a * mask_alpha`，再与底板目标像素执行标准 Porter-Duff `source-over` 混合（绝不直接 `set_pixel` 覆盖）。
- **验收列表**：
  - [ ] 开启 `shadow = true` 且 `corner_radius = 24` 渲染美化图，放大 400% 检查四角：无任何直角灰块露出，阴影随圆角柔和向外渐变衰减，圆角弧线平滑无阶梯锯齿。
  - [ ] 输入一张带半透明边缘/透明背景的 PNG 图像开启渐变美化，透明区域正常透出底板渐变色彩，输出图像四角不出现 `alpha = 0` 破洞。

---

### <a id="diff-bug-13"></a>【DIFF-BUG-13】[P1] macOS 多显示器选区遮罩在副屏上放大镜取样与 `C` 键取色漏减副屏逻辑原点偏移，且 `displayUnder` Y 轴方向错误

- **涉及文件**：
  - [`macos/RiftShotMac/OverlayView.swift`](../macos/RiftShotMac/OverlayView.swift)（第 `225-236`、`345-360`、`472-492` 行）
  - [`macos/RiftShotMac/OverlayViewInteraction.swift`](../macos/RiftShotMac/OverlayViewInteraction.swift)（第 `336-352` 行）
- **问题现象与根因分析**：
  1. **`displayUnder` 混用翻转与非翻转 Y 坐标**：`OverlayView` 声明了 `override var isFlipped: Bool { true }`（左上角为 `(0, 0)`，Y 轴向下递增），其中 `cursorPoint` 处于 flipped 联合桌面坐标系，但 `displayUnder(point:)`（`OverlayView.swift:228`）构建的 `rect` 用的却是 `CGPoint(x: display.logicalFrame.origin.x - unionOrigin.x, y: display.logicalFrame.origin.y - unionOrigin.y)`（AppKit 未翻转左下角原点坐标系）！在上下排列或不同分辨率左右排列的多显示器环境下，光标所在显示器判定直接错乱。
  2. **放大镜与 `C` 键取色漏减副屏局部偏移**：在 `drawMagnifierLoupe`（`OverlayView.swift:349-350`）与 `copyHoveredHexColor`（`OverlayViewInteraction.swift:341-342`）中，代码直接写了 `let pxX = Int((cursorPoint.x * display.scaleFactor).rounded(.down))`！在右副屏（例如 `cursorPoint.x = 2200`，而副屏自身像素宽度为 `1920`）上，`pxX = 4400` 被 `min(w - 1, ...)` 死死钳制在 `1919`——导致整个副屏上的放大镜画面冻结在右边缘最后一列像素，`C` 键复制的永远是错误的边缘色值！
- **详细修复说明**：
  1. 在 `OverlayView` 初始化时，为每个 `CapturedDisplay` 预计算其在 `OverlayView` flipped 坐标系下的精确 `flippedLocalFrame: CGRect`（与 `drawFrozenDisplays` 绘制各屏底图所用的矩形完全共用同一套几何换算函数）。
  2. `displayUnder(point:)` 直接使用 `flippedLocalFrame.contains(point)` 匹配当前显示器。
  3. 放大镜 `samplePixel` 与 `C` 键取色统一使用显示器局部坐标：`localX = cursorPoint.x - displayFlippedFrame.minX`、`localY = cursorPoint.y - displayFlippedFrame.minY`，再乘上 `display.scaleFactor` 取样 `display.image.rgba`。
- **验收列表**：
  - [ ] 在双显示器（左右排列 + 上下错位排列，且主屏 Retina `2.0x`、副屏 `1.0x`）环境下启动截图遮罩，将鼠标移至副屏中心图标上：放大镜中心十字准星显示的像素与底下冻结画面 100% 对齐，按 `C` 复制的 `#RRGGBB` 色值与目标图标真实色值完全一致。

---

## 2. 代码质量、安全边界与规范合规问题（`DIFF-CODE-01` ～ `DIFF-CODE-06`）

---

### <a id="diff-code-01"></a>【DIFF-CODE-01】[P1] JPEG / WebP 解码器与 Beautify 渲染在校验 `MAX_IMAGE_DIM` / `MAX_IMAGE_BYTES` 前先行分配全量内存，存在畸形头解压炸弹（Decompression Bomb OOM）风险

- **涉及文件**：
  - [`crates/riftshot-core/src/codec/jpeg.rs`](../crates/riftshot-core/src/codec/jpeg.rs)（第 `33-46` 行）
  - [`crates/riftshot-core/src/codec/webp.rs`](../crates/riftshot-core/src/codec/webp.rs)（第 `33-46` 行）
  - [`crates/riftshot-core/src/beautify/render.rs`](../crates/riftshot-core/src/beautify/render.rs)（第 `35-38` 行）
  - 对比安全基线：[`crates/riftshot-core/src/codec/mod.rs`](../crates/riftshot-core/src/codec/mod.rs)（PNG 解码在 `reader.next_frame` 分配缓冲前先校验宽高与字节上限）
- **问题现象与根因分析**：
  1. **JPEG 解码先分配后检查**：`decode_jpeg`（`jpeg.rs:37`）直接调用 `decoder.decode()`，直到全量像素缓冲与 `expand_to_rgba`（再分配一份 `w * h * 4` 缓冲）全部分配完毕后，才在第 `44` 行通过 `RgbaImage::from_rgba8(w, h, rgba)` 检查 `MAX_IMAGE_DIM (16_384)` 与 `MAX_IMAGE_BYTES (256 MiB)`！一张仅数 KB、文件头声明为 `65535 × 65535` 的恶意/损坏 JPEG（例如用户复制网页图片后触发剪贴板解码或打开图片）会在触及 `RgbaImage` 校验前瞬间尝试分配 **`~12.8 GB + 17.1 GB`** 堆内存，直接导致常驻托盘进程 OOM 崩溃！
  2. **WebP 解码同理**：`decode_webp`（`webp.rs:37-43`）在拿到 `let (width, height) = decoder.dimensions();` 后没有立即校验 `validate_dimensions(width, height)`，而是直接按 `decoder.output_buffer_size()` 分配了 `vec![0u8; buf_size]` 并调用 `read_image`。
  3. **Beautify 渲染同理**：`render_beautified`（`beautify/render.rs:37`）先执行 `vec![0u8; (width as usize) * (height as usize) * 4]`，第 `38` 行才调 `RgbaImage::from_rgba8(width, height, pixels)?` 做边界拦截。
- **详细修复说明**：
  1. 在 `RgbaImage`（`crates/riftshot-core/src/image_buf/mod.rs`）中公开（`pub(crate)`）纯元数据预检函数 `RgbaImage::validate_dimensions(width: u32, height: u32) -> Result<usize, CoreError>`（检查非零、`<= MAX_IMAGE_DIM` 且 `width * height * 4 <= MAX_IMAGE_BYTES`）。
  2. **JPEG**：先调用 `decoder.decode_headers()`，通过 `decoder.dimensions()` 拿到 `(w, h)` 后立即调用 `RgbaImage::validate_dimensions(w as u32, h as u32)?`，并为 `DecoderOptions` 设置 `max_width` / `max_height` 为 `MAX_IMAGE_DIM as usize`，通过后再执行 `decoder.decode()`。
  3. **WebP**：在 `let (width, height) = decoder.dimensions();` 下一行立即执行 `let expected = RgbaImage::validate_dimensions(width, height)?;`，并校验 `buf_size <= expected` 后再分配 `raw`。
  4. **Beautify**：先调用 `let mut dst = RgbaImage::new(width, height)?;`（由构造函数先行完成上限校验再分配清零缓冲），删除手工 `vec![0u8; ...]`。
- **验收列表**：
  - [ ] 新增安全单元测试：构造 `SOF0` 声明 `32768 × 32768` 的最小合法头 JPEG 字节流与声明超限尺寸的 WebP RIFF/VP8X 头字节流，断言 `decode_jpeg` 与 `decode_webp` 在 `< 1ms` 内且峰值分配 `< 1 MiB` 下返回 `CoreError::InvalidDimensions`，不触发内存暴涨或 panic。
  - [ ] 对接近 `16384` 边缘的图像叠加超大 `padding` 调用 `render_beautified`，在分配缓冲前干净返回 `CoreError::InvalidDimensions`。

---

### <a id="diff-code-02"></a>【DIFF-CODE-02】[P2] JPEG `exif_orientation` 段扫描未处理合法连续 `0xFF` 填充字节与无载荷标记（`RST0..RST7` / `TEM`）

- **涉及文件**：
  - [`crates/riftshot-core/src/codec/jpeg.rs`](../crates/riftshot-core/src/codec/jpeg.rs)（第 `119-145` 行）
- **问题现象与根因分析**：
  ITU-T T.81（JPEG 标准 B.1.1.2 节）规定任何标记前允许出现任意数量的 `0xFF` 填充字节（Fill Bytes），且 `0xD0..=0xD7`（`RSTn`）、`0x01`（`TEM`）等独立标记不携带 2 字节长度字段。当前 `exif_orientation`（第 `124-135` 行）写死 `let marker = bytes[i + 1];` 并对所有非 `SOI`/`EOI`/`SOS` 标记无条件读取 2 字节长度。遇到相机固件写入 `FF FF E1` 对齐填充的实拍照片时，第 `125` 行把第二个 `0xFF` 当成 marker、把 `E1 <len_hi>` 当成段长跳飞，直接漏掉 `APP1` EXIF 方向标签，导致竖拍照片导入后横躺显示。
- **详细修复说明**：
  在段循环中：先验证 `bytes[i] == 0xFF`，随后用 `while i < bytes.len() && bytes[i] == 0xFF { i += 1; }` 跳过全部连续 `0xFF` 取到真实 `marker = bytes[i]`（并 `i += 1`）；跳过 `0x00`（字节塞入）以及无长度独立标记 `0x01 | 0xD0..=0xD7`；遇到 `0xD9 (EOI)` 或 `0xDA (SOS)` 终止扫描；其余标记安全读取 `u16::from_be_bytes([bytes[i], bytes[i + 1]])`（校验 `seg_len >= 2` 且不越界）。
- **验收列表**：
  - [ ] 新增单元测试：在测试 JPEG 的 `SOI` 与 `APP1 (FFE1)` 之间插入 3 个连续 `0xFF` 填充字节且设置 EXIF `Orientation = 6`（顺时针 90°），断言 `decode_jpeg` 依然正确识别并自动旋转为竖幅图像。

---

### <a id="diff-code-03"></a>【DIFF-CODE-03】[P2] macOS `UpdateManager.isSafeDownloadURL` 对 Loopback HTTP 缺少主机边界分隔校验，且 `resolve_save_directory` 漏处理裸 `"~"` 与 Windows `"~\\"`

- **涉及文件**：
  - [`macos/RiftShotMac/UpdateManager.swift`](../macos/RiftShotMac/UpdateManager.swift)（第 `175-182` 行）
  - [`crates/riftshot-core/src/save_name.rs`](../crates/riftshot-core/src/save_name.rs)（第 `84-94` 行）
- **问题现象与根因分析**：
  1. **Swift 侧 URL 校验存在子域名绕过写法**：Rust 内核 `update/mod.rs` 已修复了 `loopback_http_url` 的主机边界校验，但 Swift 薄壳 `UpdateManager.isSafeDownloadURL`（第 `178` 行）仍保留了旧写法 `url.hasPrefix("http://127.0.0.1") || url.hasPrefix("http://localhost")`，对恶意构造的明文域名 `http://localhost.attacker.example/pkg.zip` 或 `http://127.0.0.1.evil.tld/pkg.zip` 会返回 `true`（尽管上游经过 Core 过滤，防御纵深层仍不应保留有漏洞的校验函数）。
  2. **家目录波浪号展开不完整**：`resolve_save_directory`（`save_name.rs:86`）仅写了 `if let Some(rest) = trimmed.strip_prefix("~/")`。当用户在设置中填写裸 `"~"`（希望直接保存到用户主目录）或在 Windows 上填写 `"~\\Pictures\\RiftShot"` 时，`strip_prefix("~/")` 匹配失败，最终在当前工作目录下创建名为 `~` 的字面量文件夹！
- **详细修复说明**：
  1. 在 `UpdateManager.swift` 中改用 `URLComponents(string: url)` 解析，要求 `scheme == "https"`，或 `scheme == "http"` 且 `host` 严格等于 `"127.0.0.1"`、`"localhost"` 或 `"::1"`。
  2. 在 `save_name.rs` 的 `resolve_save_directory` 中同时处理 `trimmed == "~"`（直接返回 `home`）、`trimmed.strip_prefix("~/")` 与 `trimmed.strip_prefix("~\\")`。
- **验收列表**：
  - [ ] `isSafeDownloadURL("http://localhost.evil.com/a.zip")` 与 `isSafeDownloadURL("http://127.0.0.1.evil.com/a.zip")` 均返回 `false`，而 `http://127.0.0.1:8080/a.zip` 返回 `true`。
  - [ ] 单元测试覆盖 `resolve_save_directory("~")`、`resolve_save_directory("~/Shots")` 与 `resolve_save_directory("~\\Shots")`，均正确展开至系统主目录。

---

### <a id="diff-code-04"></a>【DIFF-CODE-04】[P2] 7 个核心与薄壳源码文件逼近 `AGENTS.md` 单文件 1000 行硬红线（最高 `999` 行），随时阻断后续维护提交

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/mod.rs`](../crates/riftshot-win-shell/src/editor/mod.rs)（**`999` 行**，距上限仅 **1 行**）
  - [`macos/RiftShotMac/StitchPanel.swift`](../macos/RiftShotMac/StitchPanel.swift)（**`982` 行**）
  - [`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs)（**`964` 行**）
  - [`crates/riftshot-core/src/annotate/session.rs`](../crates/riftshot-core/src/annotate/session.rs)（**`960` 行**）
  - [`crates/riftshot-core/src/stitch.rs`](../crates/riftshot-core/src/stitch.rs)（**`955` 行**）
  - [`crates/riftshot-core/src/update/mod.rs`](../crates/riftshot-core/src/update/mod.rs)（**`953` 行**）
  - [`crates/riftshot-win-shell/src/pin/interact.rs`](../crates/riftshot-win-shell/src/pin/interact.rs)（**`951` 行**）
- **问题现象与根因分析**：
  `AGENTS.md` 明确规定：「项目是一个长期维护工程级项目，需要模块化设计，rust单源代码文件不超过1000行」，且 `./scripts/pre_commit_check.sh` 对 `.rs` 与 `.swift` 执行严格的 `<= 1000` 行门禁。上述 7 个文件为了塞入本次新特性已被推高至 `951～999` 行区间——在修复本报告中任何一个 Bug 或补齐文档注释时，哪怕增加 2 行代码都会立刻触发门禁报错，迫使开发者压缩可读性或删减注释。
- **详细修复说明**：
  在启动 Batch 1 功能修复前，先行按职责边界完成无行为变更的模块化拆分（目标每个文件回落至 `<= 750` 行安全水位）：
  1. `win-shell/src/editor/mod.rs`（999 行）→ 拆出标签栏状态与管理逻辑至 `editor/tabs.rs`，或将底部动作条布局拆至 `editor/toolbar_layout.rs`。
  2. `win-shell/src/editor/win32_actions.rs`（964 行）→ 将美化抽屉动作与快捷键分发拆至 `editor/shortcuts.rs`。
  3. `macos/RiftShotMac/StitchPanel.swift`（982 行）→ 将预览画布 `StitchPreviewView` 独立拆为 `macos/RiftShotMac/StitchPreviewView.swift`（同步更新 `scripts/compile_macos_shell.sh` 源码列表）。
  4. `core/src/annotate/session.rs`（960 行）、`core/src/stitch.rs`（955 行）、`core/src/update/mod.rs`（953 行）→ 将内联 `#[cfg(test)] mod tests` 拆至各自同目录的独立 `tests.rs` 子模块文件。
  5. `win-shell/src/pin/interact.rs`（951 行）→ 将右键上下文菜单构建与命令路由拆至 `pin/menu.rs`。
- **验收列表**：
  - [ ] 全仓所有 `.rs` 与 `.swift` 源码文件行数均 `<= 850` 行，为后续功能迭代预留至少 `150` 行余量。
  - [ ] `./scripts/pre_commit_check.sh`、`cargo test --workspace` 与 Windows 交叉 Clippy 100% 通过。

---

### <a id="diff-code-05"></a>【DIFF-CODE-05】[P2] 增量修改中 51 个非测试 Rust 函数缺失或未补全 `AGENTS.md` 强制要求的英文四段式函数签名文档

- **涉及文件**（典型代表，共涉及 16 个 `.rs` 文件中的 51 个非测试函数）：
  - [`crates/riftshot-core/src/annotate/transform.rs`](../crates/riftshot-core/src/annotate/transform.rs)（`rotate_pt`、`flip_pt`、`rotate_rect`、`flip_rect`、`rotate_bitmap`、`flip_bitmap`、`transform_kind_cw`、`transform_kind_flip_h` 完全无文档注释）
  - [`crates/riftshot-core/src/beautify/render.rs`](../crates/riftshot-core/src/beautify/render.rs)（`fill_backdrop`、`lerp`、`blit_rounded` 无文档注释）
  - [`crates/riftshot-core/src/codec/jpeg.rs`](../crates/riftshot-core/src/codec/jpeg.rs) & [`webp.rs`](../crates/riftshot-core/src/codec/webp.rs)（`expand_to_rgba`、`apply_orientation`、`exif_orientation`、`orientation_in_exif`、`jpeg_err`、`webp_err` 无文档注释）
  - [`crates/riftshot-core/src/scroll_capture.rs`](../crates/riftshot-core/src/scroll_capture.rs)（`frame_count`、`clear`、`push_frame`、`render` 缺少 `# Arguments` / `# Returns` / `# Examples`）
  - [`crates/riftshot-core/src/history.rs`](../crates/riftshot-core/src/history.rs) & [`save_name.rs`](../crates/riftshot-core/src/save_name.rs)（`record_history_limited`、`list_limited`、`remove_history_file`、`write_png_unique`）
  - [`crates/riftshot-win-shell/src/pin/titlebar.rs`](../crates/riftshot-win-shell/src/pin/titlebar.rs)、[`pin/state.rs`](../crates/riftshot-win-shell/src/pin/state.rs)、[`history_menu.rs`](../crates/riftshot-win-shell/src/history_menu.rs)、[`lib.rs`](../crates/riftshot-win-shell/src/lib.rs)
- **问题现象与根因分析**：
  `AGENTS.md` 明确规定：「编写的所有函数都应该同步提供、更新英文函数签名；函数签名包含入参、返回值、exception、函数作用、调用示例」。增量提交中虽然公开 API 大多写了文档注释，但拆分出的大量内部核心函数省略了 `///` 注释或漏写了 `# Arguments` / `# Returns` / `# Errors`（或 `# Panics` / `# Safety`） / `# Examples` 四要素。
- **详细修复说明**：
  按模块逐一为全部非测试函数补齐标准英文 Rustdoc 签名模板（包含功能摘要、`# Arguments`、`# Returns`、`# Errors / Exceptions`、以及可编译或带 `ignore` 标记的 `# Examples`），并在 `scripts/pre_commit_check.sh` 中可选增加函数级文档覆盖静态扫描提示，防止后续增量回退。
- **验收列表**：
  - [ ] 运行文档完整性扫描脚本，全工作区非 `#[cfg(test)]` 函数的四段式英文文档注释覆盖率达到 100%。
  - [ ] `cargo test --doc --workspace` 全部通过。

---

### <a id="diff-code-06"></a>【DIFF-CODE-06】[P2] 新增 C ABI 符号与 6 大功能模块后，`docs/ffi-abi.md`、`docs/index.md` 与多语言 `README*.md` 未按 `AGENTS.md` 同步更新

- **涉及文件**：
  - [`crates/riftshot-core/include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)
  - [`docs/ffi-abi.md`](./ffi-abi.md)
  - [`docs/index.md`](./index.md)
  - [`docs/architecture.md`](./architecture.md)、[`docs/user-guide.md`](./user-guide.md)
  - [`README.md`](../README.md)、[`README.zh-CN.md`](../README.zh-CN.md)、[`README.zh-TW.md`](../README.zh-TW.md)、[`README.ja.md`](../README.ja.md)
- **问题现象与根因分析**：
  `AGENTS.md` 要求：「代码修改后需要同步修改文档，包括docs/index.md（文档索引）、多种语言的README.md等」。核查当前仓库发现：
  1. `riftshot_core.h` 已扩展至 **64 个 C ABI 函数**，但 `docs/ffi-abi.md` 仍遗漏了 `riftshot_history_clear`、`riftshot_history_dir_utf8`、`riftshot_session_hit_test_handle`、`riftshot_session_update_coalesced_json` 四个符号，且 `docs/index.md` 第 17 行仍写着 `"Complete 52-symbol C ABI reference"`。
  2. 编辑器工具已从 18 个扩展为 **19 个**（新增 `Callout` 对话框气泡），同时新增了智能重叠去重拼接（`Auto Overlap`）、自动滚动长截图（`Scroll Capture`）、截图美化装裱（`Beautify`）、高级贴图（滚轮调透明度、胶囊折叠、阴影、贴图内轻量标注）及效率快捷键（重复上次区域、快速贴图、剪贴板贴图、开机自启），但 `docs/index.md` 仍写着 `"18-tool multi-tab Editor"`，四语 `README*.md` 的特性列表与默认快捷键表也未同步补充。
- **详细修复说明**：
  1. 在 `docs/ffi-abi.md` 补全缺失的 4 个 C ABI 函数签名、参数、返回值与内存释放约定，并校对符号总数（64 个）。
  2. 更新 `docs/index.md`、`docs/architecture.md`、`docs/user-guide.md` 以及 `README.md`、`README.zh-CN.md`、`README.zh-TW.md`、`README.ja.md` 中的工具数量（19 工具）、C ABI 符号计数、新增快捷键与新特性说明。
- **验收列表**：
  - [ ] 脚本自动比对 `riftshot_core.h` 所有 `riftshot_*` 函数名在 `docs/ffi-abi.md` 中 100% 出现。
  - [ ] `docs/index.md` 与四语 `README*.md` 的特性计数、链接与实际代码完全一致，零死链。

---

## 3. 性能与系统资源管理问题（`DIFF-PERF-01` ～ `DIFF-PERF-05`）

---

### <a id="diff-perf-01"></a>【DIFF-PERF-01】[P1] Windows 画布内联文本编辑器每次 `WM_CTLCOLOREDIT` 泄漏 `HBRUSH` 且销毁时漏释放 `HFONT`，引发 GDI 句柄耗尽

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/inline_text.rs`](../crates/riftshot-win-shell/src/editor/inline_text.rs)（第 `55-82`、`235-248`、`290-315` 行）
- **问题现象与根因分析**：
  1. **每次按键/光标闪烁泄漏一个 `HBRUSH`**：在 `on_ctl_coloredit`（第 `237-244` 行）中，每当子 `EDIT` 控件重绘背景（每次敲击键盘、移动光标、甚至每 500ms 光标闪烁一次都会触发 `WM_CTLCOLOREDIT`），代码都直接调用 **`unsafe { CreateSolidBrush(bg) }`** 返回新画刷，却从不缓存也从不释放！根据 Win32 GDI 规范，系统**绝不会**自动销毁 `WM_CTLCOLOREDIT` 返回的应用程序画刷。由于 Windows 单进程硬性上限仅为 `10,000` 个 GDI 句柄，常驻托盘进程在几次较长文本输入后就会持续累积泄露，最终导致整个 RiftShot 界面黑屏、绘制失败甚至崩溃！
  2. **每次新建内联编辑框泄漏一个 `HFONT`**：`InlineTextState` 创建时调用 `gdi::create_ui_font_weighted(...)`（第 `172` 行）创建了 `HFONT` 并保存在 `state.font` 中，但在 `destroy_inline_text`（`finish` / `cancel`，第 `294-310` 行）销毁 `EDIT` 窗口并清空状态时，**从未调用 `DeleteObject(state.font)`**！
- **详细修复说明**：
  1. 在 `InlineTextState` 结构体中新增 `bg_brush: HBRUSH` 字段，在创建编辑框时调用一次 `CreateSolidBrush(bg)` 存入 `state.bg_brush`；`on_ctl_coloredit` 直接返回已缓存的 `state.bg_brush`。
  2. 为 `InlineTextState` 实现 `Drop`（或在统一的销毁清理路径中：先调用 `DestroyWindow(state.hwnd)` 确保控件不再引用字体与画刷，紧接着对非空的 `state.font` 与 `state.bg_brush` 调用 `unsafe { DeleteObject(...) }`）。
- **验收列表**：
  - [ ] 打开 Windows 任务管理器「详细信息」面板勾选「GDI 对象」列，在编辑器内连续打开/输入 200 个字符/提交/取消 `Text` 与 `Callout` 编辑框 30 次：操作前后进程的 GDI 对象计数保持平稳回落（净增长为 `0`）。

---

### <a id="diff-perf-02"></a>【DIFF-PERF-02】[P1] Windows 滚动长截图在托盘 UI 主线程同步执行 `60 × 260ms` `thread::sleep`（最长冻结 15.6 秒）

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/scroll_capture.rs`](../crates/riftshot-win-shell/src/scroll_capture.rs)（第 `64-105` 行）
- **问题现象与根因分析**：
  `capture_scrolling_region` 直接运行在 Win32 托盘消息循环所在的**主 UI 线程**上（第 `72-97` 行）：
  ```rust
  for _ in 0..MAX_FRAMES { // MAX_FRAMES = 60
      send_wheel_down(center_x, center_y);
      thread::sleep(Duration::from_millis(SCROLL_SETTLE_MS)); // 260ms!
      let next = capture_rect(rx, ry, rw, rh)?;
      ...
  }
  ```
  在长达 `60 × 0.26s = 15.6 秒`（加上抓屏与重叠计算可达 **20 秒以上**）的时间里，主线程完全卡死在 `thread::sleep` 中，不再泵取任何 Win32 消息（`GetMessageW` / `DispatchMessageW`）！这会导致：
  1. 若已打开编辑器、贴图或拼接台窗口，Windows DWM 会在 5 秒后将其标记为「**未响应（Not Responding）**」泛白冻结；
  2. 全局热键、托盘图标点击与 `Esc` 中止键在此期间全部死锁无响应；
  3. 若用户滚动的目标恰好是同一进程或需要跨线程消息配合的窗口，还会造成输入挂起。
- **详细修复说明**：
  1. 将滚动采样循环移入独立工作线程 `std::thread::spawn`，主 UI 线程保持正常 Win32 消息泵畅通，并在屏幕角落展示一个轻量级无焦点悬浮状态小窗（HUD，显示当前已截帧数及「点击或按 `Esc` 完成」按钮，同时设置 `WDA_EXCLUDEFROMCAPTURE` 使其不被截入画面）。
  2. 通过 `Arc<AtomicBool>` 共享 `stop_requested` 标志（用户按 `Esc` 或点击完成按钮时置 `true`）；工作线程每轮完成后通过 `PostMessageW(notify_hwnd, WM_APP_SCROLL_PROGRESS, ...)` 更新帧数，结束合成后将结果存入互斥槽并 `PostMessageW(notify_hwnd, WM_APP_SCROLL_DONE, ...)` 通知主线程打开编辑器。
- **验收列表**：
  - [ ] 在长页面启动 Windows 滚动截图并持续滚动超过 10 秒：已有贴图窗口和系统托盘全程流畅响应不泛白，随时按 `Esc` 可在 `< 300ms` 内立即停止滚动并将当前已采集帧合成送入编辑器。

---

### <a id="diff-perf-03"></a>【DIFF-PERF-03】[P1] `detect_pair_overlap` 全分辨率二维逐像素暴力扫描开销过高，且 `ScrollStitchSession` 全量驻留原始帧并在 `render()` 二次重算重叠度

- **涉及文件**：
  - [`crates/riftshot-core/src/stitch_overlap/matcher.rs`](../crates/riftshot-core/src/stitch_overlap/matcher.rs)（第 `35-62` 行）
  - [`crates/riftshot-core/src/scroll_capture.rs`](../crates/riftshot-core/src/scroll_capture.rs)（第 `22-30`、`67-88`、`100-135` 行）
- **问题现象与根因分析**：
  1. **$O(H^2 \cdot W)$ 全像素暴力循环**：在 `matcher.rs:38-55` 中，假设截取 4K Retina 窗口（`W = 2400, H = 2000`），放宽重叠上限后候选行数约 `1800` 个，每个候选行遍历平均 `900 × 2400` 个像素——**仅仅比对两帧就需要执行约 `3.8 × 10^9` 次内层循环迭代（约百亿次字节运算）**！60 帧滚动截图在实时采集阶段就会因 CPU 算力瓶颈严重掉帧卡顿。
  2. **重复计算 + 内存无界驻留**：
     - `ScrollStitchSession::push_frame`（`scroll_capture.rs:67`）在推入每一帧时已经算过一次 `detect_pair_overlap(prev, &frame)`，却**丢弃了计算出的 `overlap_rows`**，等到最后调用 `render()`（第 `110` 行）时又把所有相邻帧重新跑了一遍 `detect_pair_overlap`（耗时直接翻倍）！
     - 同时 `self.frames: Vec<RgbaImage>` 把最多 60 帧全尺寸未裁切 RGBA8 原图全部留在内存里（例如 `2400×2000×4 × 60 ≈ 1.15 GB`），而且即使 `total_rows` 已达到 `max_rows` 上限，`push_frame` 第 `82` 行在返回 `LimitReached` 前仍然把超限帧 `push` 进了 `Vec` 中。
- **详细修复说明**：
  1. **两阶段「行特征指纹粗筛 + 抽样精排」加速匹配（提速 50x～200x）**：
     - **阶段一（$O(H \cdot W)$ 预提取一维行特征）**：对每张图像仅遍历一次像素，提取每行的 `8` 段水平分块 RGB 均值签名 `[u16; 24]` 与行纹理梯度能量 `u16`（一帧仅几 KB）。先在一维行签名序列上做滑动窗口 L1 匹配（纯缓存友好的 24 字节向量运算），筛出误差最小的前 `K = 6` 个候选重叠位置。
     - **阶段二（稀疏列步进像素精验）**：仅对这 `K` 个候选位置（及其 `±2` 行邻域）在原始 RGBA 缓冲上按列步长 `step_x = max(1, width / 512)` 精算平均像素色差，校验 `<= 6.0` 阈值。单对 4K 图像匹配耗时可从数百毫秒压降至 **`< 2ms`**！
  2. **`ScrollStitchSession` 增量裁切存储**：`push_frame` 计算出与上一帧的 `overlap_rows`（及顶底静止栏高度）后，只把当前帧**新增的非重叠有效条带（Strip）**存入缓冲（或缓存每帧精确裁切区间 `[start_y..end_y]`），使 `render()` 只需一次顺序 `memcpy` 拼接即可完成，零重复匹配计算，内存占用降低 `75%` 以上。
- **验收列表**：
  - [ ] 新增性能基准测试（Release 模式）：两张 `2560 × 1600` RGBA8 截图执行 `detect_pair_overlap` 单次耗时 `< 5 ms`。
  - [ ] 60 帧滚动采集会话峰值内存仅与最终输出长图尺寸成正比，`render()` 阶段不再调用 `detect_pair_overlap`（耗时 `< 15 ms`）。

---

### <a id="diff-perf-04"></a>【DIFF-PERF-04】[P2] `StitchQueue::estimate` 未计入 `Auto` 重叠裁切行数导致尺寸栏与预览图不一致，且双端 Stitcher 在主线程同步执行大图去重合成

- **涉及文件**：
  - [`crates/riftshot-core/src/stitch.rs`](../crates/riftshot-core/src/stitch.rs)（第 `765-808` 行）
  - [`macos/RiftShotMac/StitchPanel.swift`](../macos/RiftShotMac/StitchPanel.swift)（第 `660-688` 行）
  - [`crates/riftshot-win-shell/src/stitcher/mod.rs`](../crates/riftshot-win-shell/src/stitcher/mod.rs)（第 `585-625` 行）
- **问题现象与根因分析**：
  1. **预估尺寸与实际输出脱节**：`StitchQueue::estimate(&options)`（`stitch.rs:780`）完全忽略了 `options.overlap_mode == OverlapMode::Auto`，永远按未裁切全图高度累加！于是当用户在拼接台开启「自动重叠去重」后，右侧预览画布显示的是裁掉重叠后的紧凑长图（例如 `800 × 1420`），而顶部信息栏却写着错误的 `800 × 2400`！
  2. **UI 主线程同步阻塞**：在 macOS `StitchPanel.refreshPreview()` 与 Windows `stitcher` 中，每次拖动间隙滑块、切换背景色或排序列表项时，都会在主线程同步调用 `stitchRender` 全量重跑多图重叠检测与大图内存合成，拖滑块时明显掉帧卡顿。
- **详细修复说明**：
  1. 在 `StitchQueue` 内部按相邻图像 ID 对缓存重叠检测结果 `HashMap<(u64, u64, ResizePolicy), usize>`（仅当图像增删改序或 `resize_policy` 变化时按需计算一次，调节 `gap`/`padding`/`background` 滑块时直接命中 O(1) 缓存！）。
  2. 让 `StitchQueue::estimate` 在 `Direction::Vertical && OverlapMode::Auto` 下同步读取该缓存减去重叠行数，使预估尺寸与最终渲染像素 100% 一致。
  3. 结合 `DIFF-PERF-03` 的行指纹加速与重叠缓存，滑块调节仅执行纯内存贴图；对超大分辨率队列预览可将渲染放到后台队列并在最新版本号匹配时回主线程刷图。
- **验收列表**：
  - [ ] 在拼接台导入 3 张有重叠的截图并开启 `Auto Overlap`：顶部尺寸预估显示的宽高与右侧预览图及最终导出 PNG 的像素尺寸 100% 一致，且报告已自动裁掉的重叠总像素提示。
  - [ ] 开启 `Auto Overlap` 后连续快速拖动间距/内边距滑块，界面保持 60fps 跟手无卡顿。

---

### <a id="diff-perf-05"></a>【DIFF-PERF-05】[P2] macOS 编辑器调节美化参数或拖拽标注预览时频繁触发整图全量美化重渲染与 CPU 缓冲拷贝

- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift)（第 `588-618` 行）
  - [`macos/RiftShotMac/BeautifyPanel.swift`](../macos/RiftShotMac/BeautifyPanel.swift)（第 `140-175` 行）
- **问题现象与根因分析**：
  在 `refreshRenderedImage()`（`EditorViewAnnotations.swift:593-605`）中，每当开启美化后画布有任何刷新（包括拖动任意标注、修改字号、甚至连续拖动美化面板的圆角/内边距 `NSSlider` 每毫秒派发一次事件），都会先完整执行 `tab.session.renderImage()` 拿到全图 RGBA，再跨 FFI 传入 `CoreBridge.beautifyRender(image: raw, config: tab.beautify)` 重新生成整张外扩渐变背景 + 阴影 + 圆角贴图并构造 `CGImage`。在 5K Retina 全屏截图（`5120×2880`）下每次调用拷贝超 `120 MB` 像素，滑块拖动明显粘滞。
- **详细修复说明**：
  1. **分离标注层与美化外壳层的预览**：当仅拖动美化滑块时，直接使用已缓存的当前标注合成图 `tab.cachedAnnotatedImage` 调用 `beautifyRender`（跳过重复的 `session.renderImage()`），并对滑块连续事件做 `16ms` 帧率节流合并。
  2. 当仅在画布上拖拽几何标注（`mouseDragged`）时，保持已有画布 CoreGraphics 矢量悬浮层实时预览，仅在 `mouseUp` 提交手势时触发一次底层 `beautifyRender` 合成；或者缓存渐变+阴影静态底板图层，内层截图变化时只重贴内层圆角区域。
- **验收列表**：
  - [ ] 在 4K/5K 全屏截图标签页开启美化装裱后，连续拖动内边距/圆角滑块以及在图上拖拽绘制矩形和箭头，帧率稳定流畅无延迟感。

---

## 4. 功能人性化与跨平台体验问题（`DIFF-UX-01` ～ `DIFF-UX-08`）

---

### <a id="diff-ux-01"></a>【DIFF-UX-01】[P1] macOS「重复上次选区截图」与「快速贴图」仍弹出交互遮罩而非静默秒截，且无历史选区时按键毫无反馈

- **涉及文件**：
  - [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift)（第 `464-508` 行）
  - 对比参考：[`crates/riftshot-win-shell/src/tray/dispatch.rs`](../crates/riftshot-win-shell/src/tray/dispatch.rs)（第 `102-135` 行）
- **问题现象与根因分析**：
  1. **违背「一键无感复截」核心人性化初衷**：`AppDelegate.swift:464` 的函数注释明确写着 `"Re-captures the last committed selection rectangle without a fresh selection step"`，且 Windows 端 `handle_repeat_last_region` 在检测到 `last_region` 存在时直接后台静默抓屏裁剪并打开编辑器/生成贴图（耗时 `< 100ms`，完全不打断用户视线）。但 macOS 端 `repeatLastRegionCapture()`（第 `473` 行）和 `quickPinCapture()`（第 `496` 行）却调用了 `startCapture(..., presetRegion: last)`——每次仍然全屏变暗弹出冻结遮罩和工具条，逼着用户再按一次回车确认！对于高频对比网页/UI 改动的开发者而言，这多出来的一次全屏闪烁+回车彻底破坏了「Repeat Last Region」的效率价值。
  2. **空状态静默吞键**：当应用首次启动尚未截过图（`last_region == nil`）时，macOS 的 `repeatLastRegionCapture()` 执行 `guard last != nil else { return }` **什么都不做、也不给任何提示**（用户以为热键坏了）；而 Windows 端则会人性化地自动回退到普通区域框选以建立首次记忆选区。同理，`pasteClipboardPin()` / `pasteClipboardToEditor()` 在剪贴板无图片时也静默无反馈。
- **详细修复说明**：
  1. 新增静默直截方法 `captureRegionImmediately(_ region: LogicalRectDTO, action: OverlayConfirmAction)`：调用 `MacScreenCapture.captureAllDisplays` 拿到显示器帧后，先校验 `region` 与当前在线显示器联合区域有有效交集；若有交集，直接调用 `VirtualDesktopCrop.crop(displays:region:)` 并传入 `handleCapturedImage(cropped, action: action, region: region)`（零遮罩弹窗！）；若外接显示器已拔出导致旧区域越界，则平滑回退到 `startCapture(defaultAction: action)` 让用户重新框选。
  2. `repeatLastRegionCapture()`：当 `last != nil` 时调用 `captureRegionImmediately(last, action: .edit)`；当 `last == nil` 时自动回退调用 `startCapture(defaultAction: .edit)`（与 Windows 行为 100% 统一）。
  3. `quickPinCapture()`：既然菜单已有普通截图贴图，快捷键「快速贴图」当无历史区域或作为独立入口时应弹出区域框选且松开鼠标/回车直出贴图；若用户期望秒贴上次区域则保持清晰一致语义，并在剪贴板为空触发「剪贴板贴图 / 粘贴到编辑器」时给出轻柔的非模态浮层 Toast 提示（`"剪贴板中没有可用图片"`）而非静默吞键。
- **验收列表**：
  - [ ] 在 macOS 先框选一次区域，随后修改底下窗口内容并按下「重复上次区域截图」快捷键：屏幕不出现全屏变暗遮罩，新截图直接秒进编辑器新标签页。
  - [ ] 清空配置中的 `last_region` 后首次按下「重复上次区域截图」，自动进入区域框选流程（不再无反应）。
  - [ ] 复制纯文本后点击「粘贴剪贴板为贴图」，屏幕弹出轻量级自动消失提示告知剪贴板中无图像。

---

### <a id="diff-ux-02"></a>【DIFF-UX-02】[P1] macOS 编辑器复制/保存成功后未清除 `isDirty` 导致误弹未保存警告、警告窗缺少「保存并关闭」，且 Windows 编辑器关闭脏标签页仍无防误关确认

- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewActions.swift`](../macos/RiftShotMac/EditorViewActions.swift)（第 `162-186`、`259-290` 行）
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift)（第 `265-282` 行）
  - [`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs)（第 `225-255` 行）
  - [`crates/riftshot-win-shell/src/editor/mod.rs`](../crates/riftshot-win-shell/src/editor/mod.rs)（`WM_CLOSE` 处理分支）
- **问题现象与根因分析**：
  1. **已保存/已复制仍被弹窗骚扰（狼来了效应）**：在 macOS 编辑器中，用户画完标注按 `⌘S` 保存文件或按 `⌘C` 复制到剪贴板后，紧接着按 `⌘W` 关闭标签页或关窗——系统居然还是弹出 `"此标签页包含未保存的标注，确定丢弃？"` 模态框！原因是 `copyComposited()`（`EditorViewActions.swift:162`）和 `saveComposited()`（第 `259` 行）在成功导出后**漏写了 `tab.isDirty = false`（及刷新标签圆点指示）**！此外，当用户撤销回 0 个标注且未裁剪变换时，`isDirty` 也未自动归位。
  2. **未保存弹窗按钮设计不人性化**：macOS `confirmDiscardIfDirty`（`EditorView.swift:268-274`）只提供了 `[丢弃]` 和 `[取消]` 两个按钮，且将破坏性操作「丢弃」设为了默认回车按钮！符合 Apple HIG 的标准三按钮设计应为 **`[保存…]`（默认主按钮）/ `[不保存（丢弃）]` / `[取消]`**。
  3. **Windows 端完全缺失未保存拦截**：Windows 编辑器关闭单个脏标签页（`win32_actions.rs:230`）或点击窗口右上角 `×` 关闭整个多标签窗口时，没有任何脏状态检查，误点一下瞬间丢失全部精修标注。
- **详细修复说明**：
  1. 在 macOS `saveComposited()` 与 `copyComposited()` 成功写入磁盘/剪贴板后，设置 `tab.isDirty = false` 并刷新标签页标题栏未保存小圆点指示；在标签页标签上为 `isDirty == true` 显示醒目圆点 `•`。
  2. 将 macOS 未保存确认弹窗升级为标准三按钮：`[保存]`（执行保存成功后自动继续关闭）、`[不保存]`（直接关闭）、`[取消]`（中止关闭）。
  3. 在 Windows `EditorTab` 中同步维护 `is_dirty: bool`（增删改标注、裁剪旋转或修改美化时置 `true`，`Copy`/`Save` 成功后置 `false`），在关闭脏标签页或 `WM_CLOSE` 关闭含脏标签的编辑器窗口时弹出统一的保存/不保存/取消确认框。
- **验收列表**：
  - [ ] 双端编辑器添加标注后标签名旁显示未保存标记；按 `⌘S`/`Ctrl+S` 保存或 `⌘C`/`Ctrl+C` 复制成功后未保存标记消失，此时关闭标签页或窗口直接顺畅关闭，零多余弹窗。
  - [ ] 添加标注但未保存/未复制时点关闭标签页或窗口，双端均弹出「保存 / 不保存 / 取消」三选一对话框，点「保存」落盘后自动完成关闭。

---

### <a id="diff-ux-03"></a>【DIFF-UX-03】[P1] macOS 拼接台点击 `Capture+` 后硬编码 `0.6s` 定时器强行拉起拼接窗，打断正在进行的截图框选

- **涉及文件**：
  - [`macos/RiftShotMac/StitchPanel.swift`](../macos/RiftShotMac/StitchPanel.swift)（第 `720-733` 行）
  - [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift)（第 `628-638`、`847-861` 行）
- **问题现象与根因分析**：
  在 `StitchWindowController.requestCapture()`（`StitchPanel.swift:722-732`）中：
  ```swift
  window?.orderOut(nil)
  DispatchQueue.main.asyncAfter(deadline: .now() + 0.15) { [weak self] in
      self?.onRequestCapture()
      DispatchQueue.main.asyncAfter(deadline: .now() + 0.6) { [weak self] in
          self?.window?.makeKeyAndOrderFront(nil)
      }
  }
  ```
  这段代码假设截图只需要 `0.6 秒`！实际上 `onRequestCapture()` 启动的是**交互式全屏区域框选遮罩**，用户通常需要花 `2～10 秒` 仔细瞄准放大镜并拖拽选区。结果用户刚进入截图遮罩 `0.6 秒`，底下的定时器就准时触发 `makeKeyAndOrderFront`，把拼接台窗口突兀地弹回前台抢走键盘焦点（或当用户按 `Esc` 取消截图时逻辑混乱）！
- **详细修复说明**：
  1. 彻底删除 `StitchPanel.swift:727-729` 硬编码的 `asyncAfter(.now() + 0.6)`！
  2. 通过明确的生命周期回调闭环管理窗口显隐：`AppDelegate.handleCapturedImage` 在 `.addToStitch` 分支（第 `670-673` 行）本身就已经会调用 `presentStandaloneWindow(stitcher.window)` 把新图追加并重新展示拼接窗；只需在 `startCapture` 增加可选 `onCancelRestore: (() -> Void)?`（当从拼接台 `Capture+` 发起截图且用户按 `Esc` 取消框选时，在 `onCancel` 回调中恢复显示拼接台窗口）。
- **验收列表**：
  - [ ] 打开 macOS 拼接台点击 `Capture+`，拼接台立即隐藏；在截图遮罩中停留 5 秒从容微调选区，期间拼接台绝不提前弹出干扰；回车确认后新图自动追加且拼接台回到前台；若按 `Esc` 取消框选，拼接台也平滑恢复显示原队列。

---

### <a id="diff-ux-04"></a>【DIFF-UX-04】[P2] 双端滚动长截图缺少实时进度悬浮提示与主动「完成/中止」交互，且 Windows 混排 DPI 下选区坐标未统一校验

- **涉及文件**：
  - [`macos/RiftShotMac/ScrollCapture.swift`](../macos/RiftShotMac/ScrollCapture.swift)（第 `135-221` 行）
  - [`crates/riftshot-win-shell/src/scroll_capture.rs`](../crates/riftshot-win-shell/src/scroll_capture.rs)（第 `42-105` 行）
- **问题现象与根因分析**：
  1. **黑盒盲滚体验焦虑**：触发滚动截图框选后，遮罩消失、页面开始自己往下跳动，但屏幕上**没有任何视觉边框标识当前正在抓取的区域，也没有任何小浮窗显示「已采集 N 帧 · 按 Esc 或点击此处完成」**！面对无限加载流网页（如微博、Twitter/X、长日志终端），用户根本无法在中途觉得够长时主动停下并拿到已截好的长图——只能被迫等它滚满 60 帧上限！
  2. **鼠标误动破坏拼接**：滚动期间若用户不知情移动了鼠标或滚动了滚轮，会导致页面偏移或悬停菜单弹出破坏重叠匹配。
  3. **Windows 混排高分屏坐标校验**：需确保 `run_capture_overlay` 返回给 `capture_scrolling_region` 的 `LogicalRect` 与 `GetDC(NULL)` `BitBlt` 及 `SetCursorPos` 在 Per-Monitor DPI v2 多屏异构缩放（如主屏 `150%`、副屏 `100%`）下严格处于同一虚拟桌面物理像素空间，并对最小宽高做边界钳制。
- **详细修复说明**：
  1. 双端在滚动采集期间，围绕目标选区外围 2px 绘制穿透鼠标且从截图过滤掉（macOS `sharingType = .none` / SCContentFilter 排除自身窗口；Windows `SetWindowDisplayAffinity(..., WDA_EXCLUDEFROMCAPTURE)`）的细线取景框 + 底部胶囊状态栏：`正在滚动截图（第 N 帧，高度 H px） [完成 (Esc / 单击)]`。
  2. 监听全局 `Esc` 键与胶囊「完成」按钮（以及用户主动向反方向拨动鼠标滚轮）：一旦触发立即结束循环，将当前会话已积累的所有帧渲染输出到编辑器（而非丢弃作废！）；若在 `0` 帧阶段取消才放弃。
- **验收列表**：
  - [ ] 双端启动滚动长截图后，选区外侧有清晰的非侵入式状态胶囊实时跳动帧数，且最终合成出的长图中不包含该状态框本身。
  - [ ] 在无限滚动网页滚到第 5 屏时按下 `Esc` 或点击「完成」，立即停止滚动并将这 5 屏合成的长图完好打开在编辑器中。

---

### <a id="diff-ux-05"></a>【DIFF-UX-05】[P2] Windows 画布内联文本编辑框字号未乘画布缩放倍率且带多余垂直滚动条，输入态与落盘效果脱节

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/inline_text.rs`](../crates/riftshot-win-shell/src/editor/inline_text.rs)（第 `145-195` 行）
- **问题现象与根因分析**：
  1. **字号忽视画布缩放（Zoom Scale）**：在 `begin_at`（第 `172` 行）创建字体时直接传入了图像像素字号 `font_size.round() as i32` 而未乘上当前画布视口缩放 `vp.zoom`！当一张 4K 大图自适应缩放到 `zoom = 0.5` 显示在窗口中时，输入时编辑框里的字是 `24px` 巨大字体，一按回车烧录进图像按 `0.5x` 显示瞬间缩水成 `12px`（反之放大到 `200%` 精修时输入框里的字又小了一半），完全破坏了「所见即所得（WYSIWYG）」体验！
  2. **多余的原生滚动条遮挡文字**：窗口样式添加了 `WS_VSCROLL`（第 `161` 行），导致窄小文本框右侧挂着一条突兀的传统 Win32 灰色垂直滚动条，既违背 [`DESIGN.md`](../DESIGN.md) 画廊极简美学，又挤占有效排版宽度导致换行位置与最终无滚动条光栅化结果不一致。
- **详细修复说明**：
  1. 内联编辑框显示字号按 `(font_size * vp.zoom).round().max(9.0) as i32` 创建预览 `HFONT`（而提交给内核光栅化的仍为原始图像空间 `font_size`），并在画布缩放变化时自动同步或先提交当前编辑。
  2. 移除 `WS_VSCROLL`，保留 `ES_MULTILINE | ES_AUTOVSCROLL`，监听 `EN_CHANGE` 根据文本当前行数与最长行宽度动态自适应扩大 `EDIT` 控件宽高（与 macOS `InlineTextEditorOverlay.resizeToFitText()` 体验完全对齐）。
- **验收列表**：
  - [ ] 在 Windows 编辑器将画布分别缩放到 `50%`、`100%`、`200%` 点击输入文字：输入框无垂直滚动条、随打字自动增高增宽，且按下 `Ctrl+Enter` 提交前后文字在屏幕上的视觉大小与换行位置基本无缝重合。

---

### <a id="diff-ux-06"></a>【DIFF-UX-06】[P2] 双端贴图（Pin）轻量标注拖拽绘制过程中无实时笔迹预览，松开鼠标图形才突然闪现

- **涉及文件**：
  - [`macos/RiftShotMac/PinInlineAnnotator.swift`](../macos/RiftShotMac/PinInlineAnnotator.swift)（第 `82-125` 行）
  - [`crates/riftshot-win-shell/src/pin/markup.rs`](../crates/riftshot-win-shell/src/pin/markup.rs)（第 `135-195` 行）
  - [`crates/riftshot-win-shell/src/pin/paint.rs`](../crates/riftshot-win-shell/src/pin/paint.rs)
- **问题现象与根因分析**：
  双端在贴图窗口进入标注模式后，`mouseDragged` / `WM_MOUSEMOVE` 仅仅往内存数组 `currentPoints` / `markup.stroke` 里 `append` 坐标点，**完全没有重绘当前拖拽中的矩形框、箭头或荧光笔轨迹**！用户在贴图上按住左键拉框圈重点时，鼠标走过的地方一片空白，根本不知道框到了哪一行字、箭头指到了哪里，直到松开鼠标左键图形才冷不丁冒出来，选偏了只能右键点撤销重画。
- **详细修复说明**：
  1. **macOS 端**：在 `PinInlineAnnotator`（或覆盖在 `PinContentView` 顶层的轻量透明 `CAShapeLayer` / `draw(_:)` 叠加层）中，当 `currentPoints.count >= 2` 时，实时按视图坐标绘制当前工具的半透明荧光笔折线、圆角矩形框或带箭头线段，并在 `mouseDragged` 触发 `needsDisplay = true`，`mouseUp` 提交进 `session` 后清空临时预览轨迹。
  2. **Windows 端**：在 `pin/markup.rs` 的 `on_mouse_move` 追加采样点后调用 `InvalidateRect(hwnd, null, FALSE)`；在 `pin/paint.rs` 双缓冲绘制完 `pin.bgra` 后，若 `markup.stroke.len() >= 2`，使用 GDI+ / `AaSurface` 在内存 DC 上叠加绘制当前未松手的预览矩形/箭头/荧光笔带。
- **验收列表**：
  - [ ] 在 macOS 与 Windows 贴图窗口分别选择荧光笔、矩形、箭头在贴图上按住左键缓慢拖动：笔迹/框线/箭头全程 60fps 紧跟光标实时预览，松手后平滑转为正式标注。

---

### <a id="diff-ux-07"></a>【DIFF-UX-07】[P2] Windows 与 macOS 人性化体验对等缺口：缺少快捷保存成功气泡、空白处拉框多选与 `Shift` 绘制约束

- **涉及文件**：
  - [`crates/riftshot-win-shell/src/tray/dispatch.rs`](../crates/riftshot-win-shell/src/tray/dispatch.rs)（第 `279-295` 行）
  - [`crates/riftshot-win-shell/src/editor/win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs)（第 `355-365`、`575-610` 行）
- **问题现象与根因分析**：
  1. **Windows 快捷保存仍为「静默黑盒」**：macOS 已实现了优雅的右下角胶囊浮层（显示文件名 + 「在 Finder 中显示」按钮，见 `AppDelegate.swift:280-360`），但 Windows 端 `quick_save_and_record`（`tray/dispatch.rs:279-293`）写完 PNG 后仍然直接返回，用户按完保存不知道存成功没有、也不知道存去了哪个文件夹。
  2. **Windows 画布缺少空白拖拽框选（Marquee Multi-Selection）**：Rust 内核早已提供现成的 `session.select_in_rect(...)` 接口且 macOS 已接通，但 Windows `win32_canvas.rs:359` 在 `Select` 工具点击空白处时什么都不做，用户想批量移动或删除 5 个标注只能按住 `Shift` 一个个瞄准去点。
  3. **Windows 画布缺少 `Shift` 正交/等比绘制约束**：按住 `Shift` 拖画矩形/椭圆不能锁定正方形/正圆，画直线/箭头不能锁定 `0° / 45° / 90°` 水平垂直正交角（macOS 已在 `EditorCanvasInteraction.constrainPoint` 实现）。
- **详细修复说明**：
  1. 在 `riftshot-win-shell/src/ui/` 新增轻量无焦点分层置顶 Toast 窗口 `toast.rs`（`WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE`，遵循 `DESIGN.md` 圆角卡片风格，3 秒 `SetTimer` 自动淡出销毁），展示已保存文件名及可点击的「打开所在文件夹」按钮（调用 `explorer.exe /select,"<path>"`）。
  2. 在 `win32_canvas.rs` 的 `Select` 工具空白处按下拖拽时记录 `marquee_rect`，渲染半透明蓝色虚线选框，松手时调用 `tab.session.select_in_rect(...)`。
  3. 在 `win32_canvas.rs` 构建预览/提交图形坐标前检测 `GetKeyState(VK_SHIFT) < 0`：对 `Rect`/`Ellipse`/`Mosaic`/`Blur`/`Spotlight` 取 `max(|dx|, |dy|)` 锁定等比正方/正圆；对 `Line`/`Arrow` 按 `45°` 扇区量化终点角度。
- **验收列表**：
  - [ ] 在 Windows 选区工具条点击「快捷保存」，屏幕右下角弹出不抢焦点的精致保存提示卡片，点击卡片按钮可直接打开资源管理器并高亮选中刚保存的截图文件，不点击则 3 秒后自动消失。
  - [ ] 在 Windows 编辑器用 `Select` 工具从画布空白处拉框扫过多个标注，可一次性框选并整体拖动/改色/删除。
  - [ ] 在 Windows 编辑器按住 `Shift` 绘制矩形、椭圆、箭头，准确锁定正方形、正圆及 `0°/45°/90°` 角度。

---

### <a id="diff-ux-08"></a>【DIFF-UX-08】[P2] macOS 编辑器顶部 19 个纯文字工具在窄窗口下隐藏溢出无提示，且选区遮罩 8 个手柄悬停缺少双向缩放光标

- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewToolbar.swift`](../macos/RiftShotMac/EditorViewToolbar.swift)（第 `35-75` 行）
  - [`macos/RiftShotMac/OverlayViewInteraction.swift`](../macos/RiftShotMac/OverlayViewInteraction.swift)（第 `45-68` 行）
- **问题现象与根因分析**：
  1. **工具栏右侧工具「隐身」**：顶部工具栏现已塞入 19 个纯文字芯片按钮（总自然宽度超 `1250pt`），包裹在 `autohidesScrollers = true` 的水平 `NSScrollView` 中且右侧没有任何渐变遮罩或 `›` 溢出指示箭头。在常规 `1080px` 默认编辑器窗口宽度下，排在后半段的 `Callout`、`Spotlight`、`Mask`、`Crop`、`Rotate`、`Flip` 被静默截断在视口之外，使用鼠标（非触控板双指横滑）的用户甚至不知道右边还有 6 个工具！
  2. **选区微调手柄缺少方向光标反馈**：在 macOS 截图遮罩层框选完区域后，鼠标悬停在选区 8 个边缘/角落微调控制柄上时，`OverlayViewInteraction.swift:50` 依然保持全局十字准星 `.crosshair`（Windows 端早已按 `HTTOPLEFT..HTRIGHT` 切换双箭头光标），用户难以直观感知此刻按下是重新拉框、平移选区还是单边微调。
- **详细修复说明**：
  1. 为 macOS 顶部工具栏按钮统一配置精炼的 SF Symbols 矢量图标（`NSImage(systemSymbolName:accessibilityDescription:)`）搭配紧凑文案与完整悬浮 Tooltip（含单键快捷键提示，如 `Callout (K)`），或将画布变换类工具（`Crop` / `Rotate` / `Flip`）分组收敛并增加左右边缘半透明渐隐遮罩与滚轮横向滚动转发（将工具栏上的纵向鼠标滚轮 `scrollWheel` 映射为横向滚动 `deltaX`）。
  2. 在 `OverlayViewInteraction.mouseMoved` 中根据 `OverlayDragHandle` 命中结果动态切换光标：选区内部切换为 `.openHand`（拖拽中 `.closedHand`），上下边切换为 `.resizeUpDown`，左右边切换为 `.resizeLeftRight`，四角切换为对应对角缩放光标，外部保持 `.crosshair`。
- **验收列表**：
  - [ ] 在 `1040pt` 宽度的默认 macOS 编辑器窗口下，全部 19 个工具直观可见或可通过普通鼠标滚轮平滑横滚浏览且有明确边缘视觉提示，悬停任一工具均显示名称与快捷键 Tooltip。
  - [ ] 在 macOS 截图遮罩框选区域后，鼠标移过选区内部、四边、四角及外部时，鼠标指针精准切换为手型、双向缩放箭头与十字准星。

---

## 5. 全量修复收口总验收清单（Release Gate Checklist）

在完成以上 4 大类共 32 项问题的修复后，合并主干前必须逐项通过以下工程总门禁：

- [ ] **模块化行数门禁**：全仓所有 `.rs` 与 `.swift` 文件均 `<= 1000` 行（且原临界文件均回落至 `<= 850` 行安全区间）。
- [ ] **单二进制零外部动态库门禁**：`cargo build --release` 产出的 `RiftShot` 在 macOS 下 `otool -L` 仅依赖系统自带框架/libSystem，在 Windows 下仅依赖系统自带 Win32 DLL，无任何第三方 `.dylib` / `.dll` 或 `[patch]`。
- [ ] **静态分析与全量测试门禁**：
  - [ ] `./scripts/pre_commit_check.sh` 退出码为 `0`
  - [ ] `cargo test --workspace` 与 `cargo test --doc --workspace` 100% 通过（含本次新增的重叠去重、气泡尾巴光栅化、变换零漂移、JPEG/WebP 解压炸弹拦截、EXIF 填充字节等回归单测）
  - [ ] `cargo clippy --locked --all-targets --all-features --target x86_64-pc-windows-msvc -- -D warnings` 零警告
- [ ] **函数文档与项目文档同步门禁**：
  - [ ] 所有新增/修改函数均具备完整英文四段式签名注释（参数、返回值、异常/安全、用途与示例）
  - [ ] `docs/ffi-abi.md`、`docs/index.md`、`docs/user-guide.md` 与 `README.md` / `README.zh-CN.md` / `README.zh-TW.md` / `README.ja.md` 全量同步更新且零死链
- [ ] **双端核心用户旅程实机冒烟门禁（macOS + Windows）**：
  - [ ] 多屏异构 DPI 下框选、放大镜取色、重复上次区域秒截、快速贴图、快捷保存气泡跳转
  - [ ] 编辑器内新建/双击重编辑/改色/缩放/旋转翻转 `Text` 与 `Callout` 气泡标注，撤销重做一步到位
  - [ ] 开启 `Beautify` 渐变背景、柔和圆角弥散阴影与开关切换，导出 PNG / JPEG / WebP
  - [ ] 长网页自动滚动长截图（含中途 `Esc` 提前完成）与 Stitcher 智能重叠去重拼接（含固定顶底栏场景）
  - [ ] 贴图滚轮透明度、胶囊折叠、贴图内实时预览绘制标注并按 `Esc` 保留标记退出绘制态、以及进程 GDI 句柄零泄漏验证
