# RiftShot 全量代码审查报告：功能性 Bug、UI Bug 与交互不人性化（UX）问题清单及修复验收方案

- **审查基线**：`main` 分支 `HEAD`（提交 `0e6f83d`，`v0.1.15+2`，总计约 `87,486` 行源码）
- **审查覆盖范围**：
  - 共享纯 Rust 核心库与 C ABI：[`crates/riftshot-core/`](../crates/riftshot-core/)（64 个导出 C FFI 符号 + [`include/riftshot_core.h`](../crates/riftshot-core/include/riftshot_core.h)）
  - 统一单文件入口与无头 CLI：[`crates/riftshot/`](../crates/riftshot/)
  - Windows Win32 原生薄壳：[`crates/riftshot-win-shell/`](../crates/riftshot-win-shell/)（Per-Monitor DPI v2 + 自研亚像素 SDF `modern_ui`）
  - macOS AppKit / ScreenCaptureKit 原生薄壳：[`macos/RiftShotMac/`](../macos/RiftShotMac/)
  - 多语言词条、视觉设计规范与工程文档：[`resources/i18n/`](../resources/i18n/)、[`DESIGN.md`](../DESIGN.md)、[`AGENTS.md`](../AGENTS.md)、[`docs/`](./index.md)
- **关联文档**：完整文档索引请参阅 [`docs/index.md`](./index.md)；历史审查归档可参阅 [`docs/code-review-report.md`](./code-review-report.md) 与 [`docs/post-impl-diff-review.md`](./post-impl-diff-review.md)。

---

## 目录

- [0. 全量代码审查总览与排期路线图](#0-全量代码审查总览与排期路线图)
  - [0.1 静态编译、测试与规范门禁基线](#01-静态编译测试与规范门禁基线)
  - [0.2 总体分阶段修复路线图（Phase 0 ～ Phase 4）](#02-总体分阶段修复路线图phase-0--phase-4)
  - [0.3 全量问题总表（共 32 项：15 项功能性 Bug + 10 项 UI Bug + 7 项功能不人性化与合规问题）](#03-全量问题总表共-32-项15-项功能性-bug--10-项-ui-bug--7-项功能不人性化与合规问题)
- [1. 第一部分：功能性 Bug 详单与修复验收方案（`FUNC-01` ～ `FUNC-15`）](#1-第一部分功能性-bug-详单与修复验收方案func-01--func-15)
- [2. 第二部分：UI 与视觉渲染 Bug 详单与修复验收方案（`UI-01` ～ `UI-10`）](#2-第二部分ui-与视觉渲染-bug-详单与修复验收方案ui-01--ui-10)
- [3. 第三部分：功能不人性化（UX）、跨端体验与工程合规问题详单与修复验收方案（`UX-01` ～ `UX-07`）](#3-第三部分功能不人性化ux跨端体验与工程合规问题详单与修复验收方案ux-01--ux-07)
- [4. 全量修复收口总验收门禁（Release Gate）](#4-全量修复收口总验收门禁release-gate)

---

## 0. 全量代码审查总览与排期路线图

### 0.1 静态编译、测试与规范门禁基线

在逐模块深入走查前，对当前仓库执行了全套静态分析、测试与合规扫描，基线数据如下：

| 核验维度 | 当前结果 | 关键结论 |
| :--- | :---: | :--- |
| Rust 工作区编译与 `cargo fmt --check` | ✅ 通过 | 格式零偏差 |
| `cargo clippy --all-targets --all-features -- -D warnings` | ✅ 通过 | 静态 Lint 零告警 |
| `cargo test --workspace` & `--doc` | ✅ 通过 | 139 个单元/集成测试 + 433 个 Doctest 通过，但多处 UI 几何、合成帧重建与跨层序列化缺少端到端断言 |
| `swiftc -typecheck -warnings-as-errors` | ✅ 通过 | 42 个 Swift 文件与 `riftshot_core.h` 桥接类型检查通过 |
| 64 个 C ABI 符号一致性 | ✅ 对齐 | `ffi/*.rs`、`riftshot_core.h` 与 `docs/ffi-abi.md` 64 符号逐一对齐，但 `ensure_ffi_symbols_linked()` 漏锚定 3 个 `riftshot_beautify_*` 符号 |
| 单文件 `<= 1000` 行红线（`AGENTS.md`） | ⚠️ 临界预警 | 当前 0 个文件超 1000 行，但 **7 个核心文件已达 `933~992` 行**（`stitcher/win32.rs` 992 行、`PinWindow.swift` 982 行），修复前须先拆分 |
| Rust 函数 4 段式英文文档签名（`AGENTS.md`） | ❌ 13 处缺失 | 989 个非测试函数中，11 个私有辅助函数无文档注释，2 个函数缺少 `# Arguments` 或 `# Errors / Exceptions` + `# Examples` |
| 四语 `i18n` 词条与引用完备性 | ❌ 2 处漏键 | 四语 JSON 各 304 键对齐，但 Swift 引用了不存在的 `"common.cancel"` 与 `"editor.btn.save"`（UI 直接裸露原始键名），另有 8 个悬空未使用键 |
| 运行时功能、UI 布局与交互闭环 | ❌ 10 项 **P0** 阻断 | 旋转/翻转清空合成层导致全标注与马赛克消失、配置重载丢失自启与上次选区、负坐标回绕 OOM 崩溃、macOS 内联文本移出即消失、macOS 滚动截图负 Y 坐标滚不动、Win 确认框按 `Esc` 直接丢弃未保存修改、双端美化抽屉与设置卡片严重遮挡溢出 |

### 0.2 总体分阶段修复路线图（Phase 0 ～ Phase 4）

严格遵循 [`AGENTS.md`](../AGENTS.md)「模块化 `<1000` 行上限」、「不保留向后兼容层，过时逻辑直接删改」、「先跑通最小端到端路径（Tracer Bullet）再分层生长」三大工程准则，全部 32 项问题划分为 **5 个有序实施批次（Phase 0 ~ Phase 4）**：

```mermaid
flowchart LR
    P0["Phase 0 (前置减容与止血 P0)<br/>UX-07(拆分990行文件)<br/>FUNC-01..06 (崩溃/丢数据/功能瘫痪)"] --> P1["Phase 1 (核心 UI 遮挡清零 P0/P1)<br/>UI-01..05 (双端美化抽屉/设置卡片溢出/空白胶囊/漏键)"]
    P1 --> P2["Phase 2 (跨端核心功能闭环 P1)<br/>FUNC-07..13, UI-06..08<br/>(美化预览坐标/热键/贴图状态机/脏标记/更新取消)"]
    P2 --> P3["Phase 3 (交互人性化重塑 P1/P2)<br/>UX-01..06, UI-09..10<br/>(渐进Esc/底栏防丢按钮/静默复截/Win滚屏HUD/多屏避让)"]
    P3 --> P4["Phase 4 (持久化/CLI/文档收口 P2)<br/>FUNC-14..15, UX-07(签名与多语文档同步)"]
```

| 阶段 | 目标定位 | 包含问题编号 | 核心交付物与退出标准 |
| :---: | :--- | :--- | :--- |
| **Phase 0** | **前置拆分 + P0 数据安全与崩溃止血** | `UX-07`(文件拆分)、`FUNC-01`、`FUNC-02`、`FUNC-03`、`FUNC-04`、`FUNC-05`、`FUNC-06` | 所有源文件降至 `< 850` 行；消灭旋转/翻转丢标注、重启丢配置、画笔下溢崩溃、PNG 解压炸弹、macOS 文本消失、macOS 滚动失效与 Win `Esc` 误丢弃 |
| **Phase 1** | **P0/P1 严重 UI 遮挡与破损修复** | `UI-01`、`UI-02`、`UI-03`、`UI-04`、`UI-05` | 双端美化抽屉独立占高零遮挡；双端设置页完整渲染 14 项快捷键且滚动/焦点裁剪正常；消除空白自启胶囊与裸露 `i18n` 键名 |
| **Phase 2** | **P1 功能正确性与渲染精度闭环** | `FUNC-07`～`FUNC-13`、`UI-06`～`UI-08` | 双端美化实时画布预览与坐标精确对齐；`paste_clipboard_pin` 热键生效；Pin 右键/折叠/阴影/拖动无泄漏；Stitcher 透明棋盘 Alpha 混合正确；关闭更新窗必取消后台安装 |
| **Phase 3** | **P1/P2 人性化体验与双端特性对齐** | `UX-01`～`UX-06`、`UI-09`、`UI-10` | 建立四级渐进 `Esc` 规范；窄窗口工具栏 `⋯` 溢出保护；Win 静默复截/控件拾取切换/目录浏览/滚屏 HUD 对齐 macOS；Mac 关于/设置/虚线框拖拽对齐 Win |
| **Phase 4** | **P2 边界加固、CLI 补齐与全量文档收口** | `FUNC-14`、`FUNC-15`、`UX-07`(签名与文档) | 原子安全持久化、Win32 `WM_CAPTURECHANGED` 全覆盖、CLI 参数补齐、989+ 函数 100% 四段式英文签名、`docs/index.md` 与四语 `README*.md` 全面同步 |

---

### 0.3 全量问题总表（共 32 项：15 项功能性 Bug + 10 项 UI Bug + 7 项功能不人性化与合规问题）

#### 第一部分：功能性 Bug 索引（`FUNC-01` ～ `FUNC-15`）

| 编号 | 级别 | 排期 | 所属模块 / 平台 | 问题核心摘要 | 关键代码定位 |
| :--- | :---: | :---: | :--- | :--- | :--- |
| [`FUNC-01`](#func-01) | **P0** | Phase 0 | Core Annotate | `rotate_cw` / `flip_horizontal` 重置空白 `CompositeFrame` 后漏调 `rebuild_composite()`，旋转/翻转后所有标注与打码在画面和导出中全部消失；独立会话构造器漏同步 `next_id` | `annotate/transform.rs:43-169`、`annotate/crop.rs:140-144` |
| [`FUNC-02`](#func-02) | **P0** | Phase 0 | Core Settings | `AppSettings::load_from_path` 的 `PartialSettings` 漏写 `launch_at_login` 与 `last_region`，每次重启或调 CLI 配置都会把开机自启和上次选区清零 | `settings/mod.rs:739-776` |
| [`FUNC-03`](#func-03) | **P0** | Phase 0 | Core Mosaic / Codec / Math | `apply_mosaic_brush` 负坐标 `i32 -> u32` 回绕触发百亿数组分配秒崩；`decode_png` 缺尺寸上限预检存在解压炸弹 OOM；`capture_math`/`virtual_desktop` 未拦截 `NaN`/`Inf` | `annotate/mosaic.rs:97-111`、`codec/png_codec.rs:95-110`、`virtual_desktop.rs:73-101` |
| [`FUNC-04`](#func-04) | **P0** | Phase 0 | macOS Editor | `InlineTextEditorOverlay.hitTest(_:)` 在鼠标仅移过外部（未点击）时直接 `commit()`/`cancel()` 导致输入框瞬间消失；`textDidChange` 每敲 1 字高度暴涨 `+24pt` | `InlineTextEditorOverlay.swift:175-185, 221-229` |
| [`FUNC-05`](#func-05) | **P0** | Phase 0 | macOS ScrollCapture | `ScreenCapture.swift` 计算 `virtualOriginY` 缺少主屏高度基准得出负 Y 坐标，`ScrollCapture` 向屏幕上方负坐标注入滚轮导致长截图完全滚不动 | `ScreenCapture.swift:185, 289-290`、`ScrollCapture.swift:329-332` |
| [`FUNC-06`](#func-06) | **P0** | Phase 0 | Win32 Confirm / Keys | 未保存确认框将 `Esc` 映射为 `Secondary`（**直接丢弃不保存**），配合编辑器按 `Esc` 触发关闭，连按或长按 `Esc` 直接销毁全部未保存标注 | `dialogs/confirm.rs:408-410`、`editor/win32_keys.rs:65-73` |
| [`FUNC-07`](#func-07) | **P1** | Phase 2 | Win32 Beautify / Callout | 美化内边距/圆角点「`-`」负数强转 `u32` 直接跳满 `512px`；开关美化/阴影不重绘且画布无实时装裱预览；取消下拉框被重置首项；切换 `callout_style` 未同步控制器 | `editor/beautify_actions.rs:86-93, 193-203`、`win32_actions.rs:51, 458-503`、`workspace.rs:880-895` |
| [`FUNC-08`](#func-08) | **P1** | Phase 2 | macOS Beautify / Stitch | 开启美化后画布含外框偏移但点击/选框/控制柄/`patchDrag` 仍用无偏移原图坐标导致严重错位；切标签与 `Send to Stitch` / `Stitch Tabs` 漏调 `framedOutput` 丢失美化边框 | `EditorViewTabs.swift:80-83, 180-197`、`EditorViewActions.swift:220-251` |
| [`FUNC-09`](#func-09) | **P1** | Phase 2 | macOS HotKeys / Text | 全局热键查找错键名 `"clipboard_pin"`（应为 `"paste_clipboard_pin"`）致热键永不生效；文字 `0.6s` 防抖闭包动态读选中 ID 引发跨标注覆写，且双击/改样式忽略 `Callout` | `AppDelegateHotKeys.swift:63`、`EditorViewTextAnnotations.swift:178-293` |
| [`FUNC-10`](#func-10) | **P1** | Phase 2 | 双端 Pin 贴图 | Win 退出贴图标注后 `finish_stroke` 仍吞掉所有 `WM_LBUTTONUP` 破坏拖动且荧光笔 `a=255` 遮死文字；Mac 右键复制/保存/编辑丢弃全部贴图标注；双端折叠态双击/滚轮拉坏胶囊尺寸 | `pin/markup.rs:196`、`pin/state.rs:503`、`pin/interact.rs:75-137`、`PinWindowMenu.swift:89-111` |
| [`FUNC-11`](#func-11) | **P1** | Phase 2 | 双端 Editor 脏状态 | Win 硬算 `is_dirty` 致保存后移动/缩放及纯裁剪/旋转不标脏；Mac 裁剪/旋转/翻转/移动均漏标 `isDirty` 且多标签关窗点「保存」静默丢弃后台脏标签 | `editor/win32_actions.rs:51`、`EditorView.swift:267-283`、`EditorViewActions.swift:74-90` |
| [`FUNC-12`](#func-12) | **P1** | Phase 2 | 双端 Update 生命周期 | 双端在下载/校验/安装阶段关闭更新窗口均未取消后台任务，下载完成后会在后台静默强退并重启整个应用 | `dialogs/update_win.rs:512-581`、`UpdateWindow.swift:443-526` |
| [`FUNC-13`](#func-13) | **P1** | Phase 2 | Core FFI / Raster / Stitch | `ensure_ffi_symbols_linked` 漏 3 个 `beautify` 符号；小半径画笔脏区夹紧不一致留残影；多 `Spotlight` 乱序压暗中间层；`Callout` 尾巴点不中；`resize_bilinear` 混轴失真；`stitch_encoded` 忽略 `Auto` 去重 | `ffi/mod.rs:660-727`、`annotate/composite.rs:278-318`、`raster_veil.rs:57-142`、`image_buf/mod.rs:638-680` |
| [`FUNC-14`](#func-14) | **P2** | Phase 4 | 双端 Settings / Win32 事件 | Win 设置改语言点取消不回滚、先写注册表后校验配置、另存为选 JPEG/WebP 仍存成 `.png`、多窗口缺 `WM_CAPTURECHANGED`、文本提交丢焦点；Mac 设置点胶囊清空目录输入草稿 | `dialogs/settings_win.rs:538-780`、`screen/dialogs.rs:288-324`、`SettingsWindow.swift:720-725` |
| [`FUNC-15`](#func-15) | **P2** | Phase 4 | CLI / Core I/O / 通知 | CLI `beautify --shadow` 无法关闭且缺背景/PNG8/历史/自启配置；`history.rs` 存在 TOCTOU 覆写与 `0644` 窗口；`save_name.rs` 失败留空文件；Mac 每次截图广播全局设置变更重绑全部热键 | `crates/riftshot/src/cli.rs:158-221`、`history.rs:125-131`、`AppDelegateCapture.swift:170-178` |

#### 第二部分：UI 与视觉渲染 Bug 索引（`UI-01` ～ `UI-10`）

| 编号 | 级别 | 排期 | 所属模块 / 平台 | UI 缺陷核心摘要 | 关键代码定位 |
| :--- | :---: | :---: | :--- | :--- | :--- |
| [`UI-01`](#ui-01) | **P0** | Phase 1 | Win32 Beautify Drawer | 美化抽屉坐标二次扣减落入 `canvas_hwnd` 底下**被 100% 遮挡不可见**，底栏膨胀至 `186px`；抽屉内标题压盖开关按钮、蓝底按钮画黑字、下拉文字压盖箭头、步进器点击区错位 | `editor/win32_geom.rs:150-163, 392-406, 535-621`、`editor/win32_paint.rs:307-638` |
| [`UI-02`](#ui-02) | **P0** | Phase 1 | 双端 Settings 布局与滚动 | Win 设置卡片仍按 `2+7` 行硬编码高度，14 项快捷键中后 5 项溢出卡片 `170px` 悬空重叠且滚不到、点击底栏 `Save` 穿透误触隐藏胶囊、`EDIT` 浮穿固定顶底栏、触控板滑不动；Mac 设置漏掉 5 个全局快捷键；双端窗口高度在小屏笔记本溢出屏幕 | `dialogs/settings_paint.rs:222-351`、`dialogs/settings_win.rs:376-415, 604-625`、`SettingsWindow.swift:16-26, 91-96` |
| [`UI-03`](#ui-03) | **P0** | Phase 1 | Win32 Settings | 「开机自动启动」右侧 `220×28px` 胶囊绘制空字符串 `""`，界面呈现为空白无字椭圆框 | `dialogs/settings_paint.rs:215-220, 490-497, 707` |
| [`UI-04`](#ui-04) | **P0** | Phase 1 | macOS Beautify Drawer | `beautifyPanel` 层级置于不透明 `scrollView` 下方且未收缩画布高度，6 行控件被硬锁在 `132pt` 内严重挤压裁切，首行重复显示两个相同标签 | `EditorView.swift:118`、`EditorViewToolbar.swift:238-274`、`BeautifyPanel.swift:265-289` |
| [`UI-05`](#ui-05) | **P1** | Phase 1 | macOS `i18n` 弹窗按钮 | 未保存标签与窗口关闭弹窗引用不存在的 `"common.cancel"` 与 `"editor.btn.save"`，按钮直接裸露英文原始键名 | `EditorViewTabs.swift:119`、`EditorView.swift:272` |
| [`UI-06`](#ui-06) | **P1** | Phase 2 | Win32 Stitcher 预览 | 透明背景模式下用 `StretchDIBits(SRCCOPY)` 将 `(0,0,0,0)` 透明像素画成纯黑色直接盖死棋盘格 | `stitcher/win32_paint.rs:609-644` |
| [`UI-07`](#ui-07) | **P1** | Phase 2 | 双端 Pin 视觉渲染 | Win 贴图阴影画在客户区外 `(-1,-1)` 完全不可见、绘屏无双缓冲闪烁、标题栏用锯齿 GDI `RoundRect`；Mac 折叠圆胶囊残留直角矩形边框且透明度徽标画在 `bounds` 外被裁切 | `pin/paint.rs:80-116, 301-338`、`pin/titlebar_paint.rs:64`、`PinWindowFold.swift:156-329` |
| [`UI-08`](#ui-08) | **P1** | Phase 2 | 双端弹窗与样式栏溢出 | Win `confirm.rs` 单行 `20px` 截断说明文字且缺悬停反馈，About/Update/下拉菜单低估多语与 CJK 宽度；双端 Editor 二级 `styleBar` 在窄窗口下右侧直接裁切出界，Mac 顶部滚动条压盖工具胶囊 | `dialogs/confirm.rs:446-505`、`modern_ui/win32.rs:536`、`editor/win32_geom.rs:342-390`、`EditorViewToolbar.swift:49-65, 145-172` |
| [`UI-09`](#ui-09) | **P2** | Phase 3 | macOS `DESIGN.md` 外观 | 系统暗色模式下快捷保存 Toast 浮窗、原生「浏览」按钮与 `NSAlert` 泄漏系统深色背景/原生 Aqua 控件，违背 `DESIGN.md` 浅色画廊一致性 | `AppDelegateMenus.swift:638-670`、`SettingsWindow.swift:276-278` |
| [`UI-10`](#ui-10) | **P2** | Phase 3 | macOS Overlay / 光标状态 | 多屏异形排列时 Overlay 浮动工具栏按并集矩形夹紧落入无屏幕死区；放大镜复制提示文字溢出卡片；Stitcher `NSCursor.push/pop` 与双端 `Space` 切窗存在抓手光标卡死 | `OverlayToolbar.swift:170-197`、`OverlayView.swift:428-438`、`StitchPreviewView.swift:548` |

#### 第三部分：功能不人性化（UX）、跨端体验与工程合规问题索引（`UX-01` ～ `UX-07`）

| 编号 | 级别 | 排期 | 体验场景 | 不人性化表现与工程差距摘要 | 关键代码定位 |
| :--- | :---: | :---: | :--- | :--- | :--- |
| [`UX-01`](#ux-01) | **P1** | Phase 3 | `Esc` 键行为阶梯 | Win 编辑器无论是否有选中项/展开抽屉/正在绘制，按 `Esc` 直接关窗；Mac 编辑器与拼接器按 `Esc` 无反应，Mac 遮罩按 `Esc` 不先清空选区直接退出 | `editor/win32_keys.rs:65-73`、`EditorCanvasInteraction.swift`、`OverlayViewInteraction.swift:330` |
| [`UX-02`](#ux-02) | **P1** | Phase 3 | 窄窗口底栏操作可达性 | Win 编辑器窄窗口贪心隐藏**优先砍掉最高频的 `Copy` 与 `Beautify`** 且无 `⋯` 溢出菜单，导致鼠标用户无法复制或无法关闭已打开的美化抽屉 | `editor/win32_geom.rs:426-529`、`EditorViewToolbar.swift:215-271` |
| [`UX-03`](#ux-03) | **P1** | Phase 3 | 复截、窗口/控件拾取与目录选择 | Win 重复选区/快速贴图未静默秒截（且托盘复截未等菜单淡出）；Win 删除托盘项后控件拾取沦为死代码且拾取无法用底部工具栏直接复制/贴图；Win 设置无「浏览...」选目录且不支持 `Tab` 切焦点 | `tray/dispatch.rs:151-167, 490`、`overlay/win32.rs:477-551`、`dialogs/settings_win.rs` |
| [`UX-04`](#ux-04) | **P1** | Phase 3 | 双端功能入口与历史开关 | Mac 关于页缺「检查更新」、设置页与菜单栏缺「开机自启」；双端设置页均无「启用截图历史 & 数量上限」开关，用户无法在 GUI 开启/关闭本地历史落盘 | `AboutWindow.swift`、`SettingsWindow.swift`、`AppDelegateMenus.swift`、`dialogs/settings_win.rs` |
| [`UX-05`](#ux-05) | **P1** | Phase 3 | 滚屏盲截、拼接卡顿与步进粒度 | Win 滚动截图最长 15s 后台静默无帧数 HUD、无完成按钮、短按 `Esc` 易漏检且忽略工具栏动作；Win 拼接器每次微调参数在主线程同步全尺寸合成卡顿；Mac 美化步进器每点仅 `±1px` | `win-shell/src/scroll_capture.rs:128-200`、`stitcher/win32.rs:653`、`BeautifyPanel.swift:441, 479` |
| [`UX-06`](#ux-06) | **P2** | Phase 3 | 画布与贴图微交互打磨 | Mac 未接通虚线框边缘拖拽、框选漏掉气泡与全部画笔、缺少十字/I-Beam 绘制光标、点工具栏丢画布焦点；Win 多选画全部手柄却只能拖主选；文字左上角缩放锚点不固定且反复重采样变糊；Pin 标注态无提示且缺「清空标注」菜单 | `EditorViewAnnotations.swift:268, 535`、`EditorCanvasInteraction.swift:370`、`annotate/geometry.rs:513-564`、`PinWindowMenu.swift:53` |
| [`UX-07`](#ux-07) | **P2** | Phase 0 & 4 | `AGENTS.md` 工程与文档规范 | 7 个源文件达 `933~992` 行逼近 1000 行上限；13 个 Rust 函数缺完整 4 段式英文签名；`f07489d`/`0e6f83d` 改动后未同步 `docs/` 与四语 `README*.md`，存在 8 个未使用 `i18n` 词条与 C 头文件过期注释 | `stitcher/win32.rs`、`PinWindow.swift`、`annotate/transform.rs`、`docs/`、`README*.md` |

---

## 1. 第一部分：功能性 Bug 详单与修复验收方案（`FUNC-01` ～ `FUNC-15`）

---

### <a id="func-01"></a>【FUNC-01】[P0] `rotate_cw` 与 `flip_horizontal` 重置空白合成帧后漏调 `rebuild_composite()`，导致旋转/翻转后全部标注与隐私打码瞬间消失；独立会话构造器漏同步 `next_id`

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-core/src/annotate/transform.rs`](../crates/riftshot-core/src/annotate/transform.rs#L43-L169)（`rotate_cw`、`flip_horizontal`、`rotated_session`、`flipped_session`）
  - [`crates/riftshot-core/src/annotate/crop.rs`](../crates/riftshot-core/src/annotate/crop.rs#L75-L78) 与 [`#L139-L144`](../crates/riftshot-core/src/annotate/crop.rs#L139-L144)（`crop`、`crop_session`）
  - [`crates/riftshot-core/src/annotate/session_history.rs`](../crates/riftshot-core/src/annotate/session_history.rs#L135-L137)（`render_composited`）
- **根因分析**：
  1. **合成缓存清空后未重绘**：`AnnotationSession::render_composited()` 直接克隆返回缓存帧 `self.composite.image().clone()`。在 `crop.rs:75-77` 中，代码正确执行了 `self.composite = CompositeFrame::new(self.base_image.as_ref()); self.recompute_next_step_number(); self.rebuild_composite();`；然而在 `transform.rs` 的 `rotate_cw`（第 `53` 行）、`flip_horizontal`（第 `89` 行）、`rotated_session`（第 `131` 行）和 `flipped_session`（第 `167` 行）四个函数中，虽然无损变换了 `self.items` 中所有标注的几何坐标，却只将 `self.composite` 替换为了仅含底图的空白 `CompositeFrame::new(...)`，**漏掉了 `self.rebuild_composite()` / `next.rebuild_composite()`**！
  2. **严重后果（含隐私泄露）**：用户在 macOS 或 Windows 编辑器画完箭头、文字或给密码/密钥打完马赛克/模糊后，一旦按 `R`（顺时针旋转 90°）或 `F`（水平翻转），画布上所有标注与马赛克立即全部消失，此时点击 `Copy` 或 `Save` 导出的图像是**完全没有任何打码和标注的裸原图**！现有单元测试 `transform_tests.rs` 仅断言了 `session.items()` 的几何坐标，未检查 `session.render_composited()` 的像素输出，因此未能拦截该回归。
  3. **`next_id` 重置引发 ID 碰撞**：`crop_session`（`crop.rs:140-141`）、`rotated_session`（`transform.rs:117-130`）与 `flipped_session`（`transform.rs:157-166`）新建了 `AnnotationSession::new(...)`（内部 `next_id = 1`），然后直接将旧会话的 `items`（其 `id` 可能为 `2, 5, 8`）赋给新会话而未推进 `next_id`。后续向该新会话调用 `add_item` 会从 `id = 1, 2...` 重新分配，产生重复的 `AnnotationId`，导致按 ID 查找、删除、改样式和撤销命中错误对象。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 0** 第一顺位止血修复。
- **修复范围**：仅修改 `crates/riftshot-core/src/annotate/transform.rs`、`crop.rs`、`session.rs` 及 `transform_tests.rs`，不涉及 FFI 签名变更，修复后双端 GUI 与 CLI 自动受益。

#### 3. 对应修复步骤
1. 在 `crates/riftshot-core/src/annotate/session.rs` 为 `AnnotationSession` 新增内部不变量同步方法（附完整 4 段式英文文档签名）：
   ```rust
   /// Synchronizes `next_id`, `next_step_number`, and rebuilds the `CompositeFrame` after bulk item replacement.
   pub(super) fn finalize_bulk_transform(&mut self) {
       self.next_id = self.items.iter().map(|it| it.id).max().unwrap_or(0).saturating_add(1);
       self.composite = CompositeFrame::new(self.base_image.as_ref());
       self.recompute_next_step_number();
       self.rebuild_composite();
   }
   ```
2. 在 `transform.rs` 的 `rotate_cw`、`flip_horizontal`、`rotated_session`、`flipped_session` 以及 `crop.rs` 的 `crop`（原位裁剪保留递增 `self.next_id = self.next_id.max(...)`）和 `crop_session` 中统一调用 `finalize_bulk_transform()`。
3. 同步修正 `crates/riftshot-core/include/riftshot_core.h` 第 `225`、`229` 行遗留的过期注释（将 `"and bakes annotations"` 更新为 `"preserving vector annotations"`）。

#### 4. 修复说明（技术原理与架构取舍）
- 将 `next_id` 推进、`CompositeFrame` 重置、`next_step_number` 重算与 `rebuild_composite()` 收拢进单一原子辅助函数 `finalize_bulk_transform()`，从架构上消除了多处变换路径手工维护缓存帧时的遗漏风险（Make Illegal States Unrepresentable）。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] 在 `transform_tests.rs` 新增像素级测试：在纯白底图上添加红色 `Rect`、`Mosaic` 与 `Text`，分别调用 `rotate_cw()`、`flip_horizontal()`、`rotated_session()`、`flipped_session()`，断言 `render_composited()` 在变换后的目标坐标处像素为红色/马赛克色（绝非纯白底图）。
  - [ ] 新增 ID 单调性测试：向含 `id = 5` 的会话执行 `crop_session` / `rotated_session` 后再 `add_item`，断言新返回 ID `>= 6`，无任何重复 ID。
- **双端手工验收**：
  - [ ] 在 macOS 与 Windows 编辑器画箭头、文字、马赛克后按 `R` 连转 4 次、按 `F` 连翻 2 次，每次画面标注与马赛克均实时可见，且 `Copy`/`Save` 输出包含全部标注。

---

### <a id="func-02"></a>【FUNC-02】[P0] `AppSettings::load_from_path` 的 `PartialSettings` 漏反序列化 `launch_at_login` 与 `last_region`，导致配置加载与重启时状态永久丢失

#### 1. 问题描述与根因定位
- **涉及文件**：[`crates/riftshot-core/src/settings/mod.rs`](../crates/riftshot-core/src/settings/mod.rs#L499-L533) 与 [`#L735-L800`](../crates/riftshot-core/src/settings/mod.rs#L735-L800)。
- **根因分析**：
  `AppSettings` 结构体（第 `499-533` 行）包含 `pub last_region: Option<LogicalRect>` 与 `pub launch_at_login: bool` 字段，`save_to_path` 也正确将它们写入了 `settings.json`。但 `load_from_path`（第 `739-750` 行）为了做字段级容错合并，手写了一个镜像结构体 `PartialSettings`，**其中漏写了 `last_region` 和 `launch_at_login` 两个字段**！
  导致每一次读取 `settings.json`（包括应用重启、macOS `AppStateManager` 重载、CLI 执行任意 `RiftShot settings` 命令）都会把磁盘上已为 `true` 的 `launch_at_login` 读回默认值 `false`，把 `last_region` 读回 `None`；一旦随后触发保存，磁盘上的真实配置也被彻底抹除！

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 0**。
- **修复策略**：在 `PartialSettings` 中补齐 `last_region: Option<LogicalRect>` 与 `launch_at_login: Option<bool>`（对 `last_region` 增加有限正数合法性校验，防止手工篡改 JSON 注入 `NaN` 或 `<= 0` 尺寸），并编写全字段往返（Round-Trip）单测锁死所有 `AppSettings` 字段。

#### 3. 对应修复步骤
1. 在 [`crates/riftshot-core/src/settings/mod.rs`](../crates/riftshot-core/src/settings/mod.rs#L739-L777) 的 `PartialSettings` 中补充：
   ```rust
   last_region: Option<crate::capture_math::LogicalRect>,
   launch_at_login: Option<bool>,
   ```
2. 在合并逻辑中应用这两个字段，并在 `AppSettings::normalize(&mut self)` 中增加校验：若 `last_region` 的 `x/y/width/height` 任一 `!is_finite()` 或 `width < 1.0 || height < 1.0`，自动归一为 `None`。
3. 在 `crates/riftshot-core/src/settings/tests.rs` 中新增 `app_settings_round_trip_preserves_every_non_default_field` 测试，翻转 `AppSettings` 的**每一个字段**为非默认值，写入临时文件再 `load_from_path`，直接执行 `assert_eq!(loaded, original)`。

#### 4. 修复说明（技术原理与架构取舍）
- 之所以保留 `PartialSettings` 而不是直接在 `AppSettings` 上 `serde_json::from_str`，是因为 `shortcuts` 需要在部分键缺失或单个快捷键损坏时回退默认而不丢弃用户的语言与保存目录设置；通过整结构体相等性 Round-Trip 单测即可永久防止未来新增字段漏进 `PartialSettings`。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] `cargo test -p riftshot-core settings` 全绿，验证 `launch_at_login = true` 与 `last_region = Some(LogicalRect { x: -400.0, y: 120.0, width: 800.0, height: 600.0 })` 写入磁盘重载后 100% 保留。
- **双端手工验收**：
  - [ ] 在 Windows 设置页勾选开机自启并保存，退出并重启 `RiftShot.exe`，再次打开设置页确认开机自启仍处于激活态，按「重复上次选区」仍能准确命中退出前最后一次截图框。

---

### <a id="func-03"></a>【FUNC-03】[P0] `apply_mosaic_brush` 负坐标 `i32 -> u32` 下溢回绕崩溃、`decode_png` 缺少尺寸炸弹拦截、以及虚拟桌面裁剪未过滤 `NaN`/`Inf`

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-core/src/annotate/mosaic.rs`](../crates/riftshot-core/src/annotate/mosaic.rs#L97-L111)
  - [`crates/riftshot-core/src/codec/png_codec.rs`](../crates/riftshot-core/src/codec/png_codec.rs#L95-L116)
  - [`crates/riftshot-core/src/capture_math/mod.rs`](../crates/riftshot-core/src/capture_math/mod.rs#L88-L109) 与 [`#L380-L401`](../crates/riftshot-core/src/capture_math/mod.rs#L380-L401)
  - [`crates/riftshot-core/src/virtual_desktop.rs`](../crates/riftshot-core/src/virtual_desktop.rs#L73-L105)
- **根因分析**：
  1. **马赛克画笔负坐标下溢 OOM 秒崩**：`mosaic.rs:98,100` 计算包围盒右/下界时写成了 `let max_x = ((max_xf + radius).ceil() as i32).min(canvas.width() as i32) as u32;`（漏掉了 `.max(0)`，对比 `blur.rs:90-93` 则用了 `.clamp(0, ...)`）。当用户将一笔 `MosaicBrush` 拖到画布左/上边界之外，或执行 `crop` 后某笔涂抹整体位于负坐标区（`max_xf + radius < 0.0`）时，负数 `i32` 强转 `u32` 回绕为 `~4,294,967,294`，`min_x >= max_x` 保护失效，第 `111` 行 `vec![None; nx * ny]` 试图分配逾 `10^17` 字节内存，在 Release `panic = "abort"` 配置下导致整个常驻进程瞬间崩溃退出！
  2. **PNG 解码器缺失解压炸弹门禁**：此前 JPEG（`jpeg.rs:48`）与 WebP（`webp.rs:38`）均在分配像素缓冲前调用了 `validate_decode_dimensions(w, h)`（限制单边 `<= 16,384`、总内存 `<= 256 MiB`），唯独 `png_codec.rs:98-109` 在 `decoder.read_info()` 后未校验 `reader.info().width / height` 就直接执行 `vec![0u8; buf_size]`！一张仅几百字节但伪造超大 `IHDR` 宽高的恶意剪贴板/导入 PNG 即可触发进程 OOM 崩溃。
  3. **FFI / 坐标数学 `NaN` 穿透**：Rust 中 `f64::NAN.clamp(a, b)` 返回 `NaN` 且所有 `<`/`<=` 比较均为 `false`。`DisplayGeometry` 未校验 `origin_x.is_finite() && origin_y.is_finite()`，`crop_virtual_desktop_selection` 未校验 `selection` 四分量 `is_finite()` 及输出总像素上限 `MAX_DECODE_BYTES`，一旦异常 FFI 调用传入 `NaN` 或 `1e12` 逻辑尺寸，会绕过 `< 1.0` 检查产生 `0×0` 非法矩形或超大内存分配。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 0**。
- **修复策略**：统一收口核心库所有的整数边界转换、图像解码预检与浮点几何入口校验。

#### 3. 对应修复步骤
1. **`mosaic.rs` 边界加固**：在第 `97-103` 行先在 `i32` 域内完成夹紧与空集早退，再安全转为 `u32`：
   ```rust
   let cw = canvas.width() as i32;
   let ch = canvas.height() as i32;
   let min_xi = ((min_xf - radius).floor() as i32).clamp(0, cw);
   let max_xi = ((max_xf + radius).ceil() as i32).clamp(0, cw);
   let min_yi = ((min_yf - radius).floor() as i32).clamp(0, ch);
   let max_yi = ((max_yf + radius).ceil() as i32).clamp(0, ch);
   if min_xi >= max_xi || min_yi >= max_yi {
       return;
   }
   let (min_x, max_x, min_y, max_y) = (min_xi as u32, max_xi as u32, min_yi as u32, max_yi as u32);
   ```
2. **`png_codec.rs` 尺寸炸弹预检**：在 `let mut reader = decoder.read_info()...` 之后、`vec![0u8; buf_size]` 之前，立即调用：
   ```rust
   let (info_w, info_h) = (reader.info().width, reader.info().height);
   super::validate_decode_dimensions(info_w, info_h)?;
   ```
3. **`capture_math` 与 `virtual_desktop` 有限数与内存上限门禁**：
   - 在 `DisplayGeometry::physical_size` 与 `logical_to_physical` 入口校验 `origin_x.is_finite() && origin_y.is_finite()` 及 `rect` 四分量 `is_finite()`。
   - 在 `crop_virtual_desktop_selection` 入口校验 `selection` 四分量及所有显示器 `logical_bounds` 均为有限浮点数，并对计算出的目标画布 `(out_w, out_h)` 调用 `codec::validate_decode_dimensions(out_w, out_h)`。

#### 4. 修复说明（技术原理与架构取舍）
- Rust 中 `float as i32` 已是饱和转换（`f32::NAN as i32 == 0`），真正的陷阱在于**负数 `i32` 未经 `.max(0)` 直接 `as u32`** 以及 **`f64::NAN.clamp(...)` 仍为 `NaN`**。在 `i32` 有符号空间先判 `min_xi >= max_xi` 并在所有解码器与裁剪器共享同一套 `validate_decode_dimensions` 门禁，零性能开销即可彻底根除整数回绕与解压炸弹。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] 在 `annotate/tests.rs` 新增单测：构造 `points = [(-50.0, -50.0), (-20.0, -20.0)]` 的 `MosaicBrush` 与 `BlurBrush` 调用 `render_composited()`，断言零 panic 且画布像素不变。
  - [ ] 在 `codec/mod.rs` 新增单测：手工构造 `IHDR` 为 `30000 × 30000` 的极小 PNG 头部字节流传入 `decode_image`，断言立即返回 `Err(CoreError::InvalidDimensions { .. })` 且不分配大缓冲。
  - [ ] 在 `capture_math/tests.rs` 与 `virtual_desktop.rs` 新增 `f64::NAN` / `f64::INFINITY` 输入负向单测，断言全部返回 `Err`。

---

### <a id="func-04"></a>【FUNC-04】[P0] macOS 内联文本编辑器 `InlineTextEditorOverlay` 在 `hitTest(_:)` 中误调 `commit()` 导致鼠标移出即消失，且敲字时高度死循环暴涨

#### 1. 问题描述与根因定位
- **涉及文件**：[`macos/RiftShotMac/InlineTextEditorOverlay.swift`](../macos/RiftShotMac/InlineTextEditorOverlay.swift#L175-L185) 与 [`#L221-L268`](../macos/RiftShotMac/InlineTextEditorOverlay.swift#L221-L268)。
- **根因分析**：
  1. **把 `hitTest(_:)` 当成了「鼠标外部点击回调」**：第 `221-229` 行重写了 `NSView.hitTest(_ point: NSPoint)`：
     ```swift
     let local = convert(point, from: superview)
     guard bounds.contains(local) else {
         commit()
         return nil
     }
     ```
     在 AppKit 事件架构中，**每一次鼠标移动（`mouseMoved`）、光标矩形刷新、滚轮事件乃至系统悬停探测都会高频调用 `window.contentView?.hitTest(_:)`**！用户用 `Text` 或 `Callout` 工具在画布点一下弹出输入框后，只要手稍微碰一下触控板/鼠标使光标移出 `160×36pt` 的小框（尚未敲任何字），AppKit 触发 `hitTest` → `bounds.contains(local) == false` → `commit()` → 因文本为空转调 `cancel()` → **输入框当场凭空消失**！若敲了几个字再稍微移一下鼠标，还没打完字就被强制提前提交落盘！
  2. **敲字高度无限膨胀 Bug**：第 `262-267` 行将 `textView` 的上下左右四边用 Auto Layout 锁死在 `InlineTextEditorOverlay` 上（因此 `textView.frame.height` 永远恒等于 `self.frame.height`）。而第 `175-185` 行 `textDidChange` 却写成了：
     ```swift
     let needed = textView.frame.height + Self.lineGrowthStep
     guard needed > frame.height else { return }
     frame = NSRect(..., height: min(needed, ...))
     ```
     由于 `frame.height + 24 > frame.height` **永远为真**，用户在同一行每敲 1 个字母（例如输入 `"Hello World"` 11 个字符），输入框高度就会无条件向下暴涨 `11 × 24 = +264pt`！
  3. **编辑态零视觉边界且忽略缩放倍率**：`setupTextView` 中 `drawsBackground = false` 且 `InlineTextEditorOverlay` 未绘制虚线编辑框或 `TextBoxStyleBridge` 卡片底色/光晕，白色背景上输入浅色字完全看不见光标框；且 `start(on:anchor:)` 未结合 `NSScrollView.magnification` 调整或限制边界。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 0**。
- **修复策略**：彻底删除错误的 `hitTest(_:)` 重写，改用 AppKit 标准的局部鼠标按下监听器（`NSEvent.addLocalMonitorForEvents(matching: [.leftMouseDown, .rightMouseDown])`）处理外部点击提交；基于 `NSLayoutManager.usedRect(for:)` 精确测量真实文字排版宽高驱动自适应扩张；并为编辑框绘制与 `TextBoxStyleBridge` 一致的实时背景卡片与 `#0071e3` 焦点边框。

#### 3. 对应修复步骤
1. **移除 `hitTest(_:)` 副作用，改用点击事件监听**：
   - 删除 `InlineTextEditorOverlay.swift:221-229` 的 `override func hitTest(_:)`。
   - 新增 `private var mouseDownMonitor: Any?`，在 `start(on:anchor:width:height:)` 中注册 `.leftMouseDown` / `.rightMouseDown` 本地监听器：仅当 `event.window === self.window` 且 `self.convert(event.locationInWindow, from: nil)` 不在 `self.bounds` 内时，调用 `self.commit()`（不吞掉事件或按需消费）；在 `commit()`、`cancel()` 与 `deinit` 中调用 `NSEvent.removeMonitor` 释放监听器。
2. **基于 `NSLayoutManager` 精确自适应尺寸**：
   - 在 `textDidChange` 中调用 `layoutManager.ensureLayout(for: container)`，读取 `let used = layoutManager.usedRect(for: container)`，计算 `let neededH = ceil(used.height + Self.annotationPadding * 2 + 4)`（以及可选横向在未达画布右边界前自动拓宽），仅当 `abs(neededH - frame.height) > 1` 时平滑更新 `frame.size.height`。
3. **补齐编辑态所见即所得视觉反馈**：
   - 根据传入的 `style: TextBoxStyleBridge` 设置 `layer?.cornerRadius = style.cornerRadius`、`layer?.borderWidth = 1.5`、`layer?.borderColor = DesignColors.primaryFocus.cgColor`，并在 `.lightCard` 时填充 `#FFFFFFF0`、`.solidPill` 时填充当前主题色、`.transparentHalo` 时填充半透明微衬底 `rgba(0,0,0,0.06)`，让用户清晰看到正在输入的文本框范围。

#### 4. 修复说明（技术原理与架构取舍）
- `NSView.hitTest(_:)` 在 Cocoa 框架契约中必须是**纯只读无副作用函数（Pure Query）**。将其替换为显式 `mouseDown` 监听器后，鼠标自由移动、悬停查看工具栏或滚动滚轮均不会误关输入框，而点击画布任意其他位置仍能直觉地完成落盘。

#### 5. 修复完成后的验收计划
- **手工端到端验收**：
  - [ ] 选择 `Text` 工具点击画布，将鼠标大幅移到窗口边缘甚至屏幕另一侧，确认输入框与闪烁光标保持稳定不消失。
  - [ ] 连续输入同一行 20 个英文字符，确认输入框单行高度保持稳定不随按键暴涨；按 `Enter` 换行时才按真实行高平滑增高一行的高度。
  - [ ] 按 `⌘+Enter` 或点击输入框外画布空白处，文本准确落盘且位置与输入态字形像素严丝合缝；按 `Esc` 则干净取消不产生空标注。

---

### <a id="func-05"></a>【FUNC-05】[P0] macOS `ScreenCapture.swift` 虚拟桌面 Y 原点翻转漏加主屏高度得出负坐标，导致 `ScrollCapture` 滚轮事件打在屏幕外无法滚动

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/ScreenCapture.swift`](../macos/RiftShotMac/ScreenCapture.swift#L180-L186) 与 [`#L289-L304`](../macos/RiftShotMac/ScreenCapture.swift#L289-L304)
  - [`macos/RiftShotMac/ScrollCapture.swift`](../macos/RiftShotMac/ScrollCapture.swift#L307-L333)
  - 对比正确实现：[`macos/RiftShotMac/WindowPick.swift`](../macos/RiftShotMac/WindowPick.swift#L174-L177)
- **根因分析**：
  AppKit `NSScreen.frame` 采用**主显示器左下角为 `(0, 0)`、Y 轴向上为正**的坐标系；而 Quartz / CoreGraphics（`CGEvent.location`、`CGWindowListCopyWindowInfo`）采用**主显示器左上角为 `(0, 0)`、Y 轴向下为正**的坐标系。两者标准换算公式为：
  `quartz_y = primaryScreen.frame.height - (screen.frame.origin.y + screen.frame.height)`（此时主屏 `quartz_y == 0`）。
  然而 `ScreenCapture.swift:185, 290` 写成了：
  ```swift
  let primaryOrigin = primaryScreen.frame.origin // 恒为 (0, 0)！
  ...
  let virtualOriginY = Double(primaryOrigin.y - (job.frame.origin.y + job.frame.height))
  ```
  对于分辨率 `1512×982` 的主显示器，`virtualOriginY` 算出来不是 `0.0`，而是 **`-982.0`**！因此框选遮罩返回的 `region.y` 全部落在 `[-982, 0]` 负区间（例如屏幕正中央的 `region` 中心点 `y = -491`）。
  在普通框选截图中，因为 `VirtualDesktopCrop` 内部同样用 `-982` 的 `display.geometry.origin_y` 相减，负偏移刚好相互抵消；但在 `ScrollCapture.swift:329-332` 中：
  ```swift
  let wheelLocation = CGPoint(x: CGFloat(region.x + region.width / 2), y: CGFloat(region.y + region.height / 2))
  postScrollWheel(at: wheelLocation)
  ```
  `CGEvent` 将 `y = -491` 解释为**主屏幕顶部往上 `491pt` 的屏幕外虚空区域**（或上方外接副屏）！滚轮事件根本没有发给框选的目标窗口，导致 `captureDisplayLive` 抓回来的新帧与第一帧完全相同，连续两次 `duplicate` 后直接退出——**macOS 自动滚动长截图功能完全失效**！

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 0**。
- **修复策略**：将 `ScreenCapture.swift` 的 `primaryOrigin: NSPoint` 修正为 `primaryHeight: CGFloat = primaryScreen.frame.height`，使 `CapturedDisplay.geometry` 与 Quartz 全局左上角坐标系 100% 统一（主显示器左上角恒为 `(0, 0)`，同时与 `WindowPick.swift:175` 的窗口拾取坐标系彻底对齐！）。

#### 3. 对应修复步骤
1. 修改 [`macos/RiftShotMac/ScreenCapture.swift`](../macos/RiftShotMac/ScreenCapture.swift#L185)：
   - 将 `let primaryOrigin = primaryScreen.frame.origin` 替换为 `let primaryFrame = primaryScreen.frame`。
   - 在 `captureDisplay(job:display:primaryFrame:)`（第 `289-290` 行）中统一使用标准 Quartz 翻转公式：
     ```swift
     let virtualOriginX = Double(job.frame.origin.x - primaryFrame.origin.x)
     let virtualOriginY = Double(primaryFrame.maxY - job.frame.maxY)
     ```
2. 检查 `captureDisplayLive(matching:)`（第 `307-360` 行），确保实时重抓帧继承相同的 `reference.geometry` 与 `reference.virtualOrigin`。
3. 核查 `WindowPick.swift`、`OverlayView.swift`、`ScrollCapture.swift` 三处消费者：确认主屏 `virtualOrigin == (0, 0)` 后，`WindowPick` 拾取框、`OverlayView` 跨屏坐标与 `ScrollCapture` 的 `wheelLocation` 三者在同一 Quartz 全局坐标系下完全自洽。

#### 4. 修复说明（技术原理与架构取舍）
- 此前 `WindowPick.swift` 用的是 `primaryHeight - frame.maxY`（主屏 `0..H`），而 `ScreenCapture.swift` 用的是 `0 - frame.maxY`（主屏 `-H..0`），两套坐标系相差整整一个 `primaryHeight`（此前全靠 `OverlayView` 内部额外求 `unionVirtualOrigin` 强行平移遮掩）。统一为标准 Quartz 左上原点 `(0, 0)` 后，全链路消除隐式负偏移，一举修好滚动长截图与多屏窗口拾取对齐。

#### 5. 修复完成后的验收计划
- **双端 / 多屏手工验收**：
  - [ ] 在 macOS 主屏幕打开 Safari 长网页或 Xcode 长源码，启动「滚动截图」框选内容区，确认页面自动平滑向下滚动多屏，HUD 帧数递增，最终在编辑器生成完整无缝长图。
  - [ ] 在外接副屏（置于主屏上方、右侧或左侧）上分别测试普通框选、窗口拾取与滚动长截图，确认滚轮精确注入副屏选区中心且裁剪零偏移。

---

### <a id="func-06"></a>【FUNC-06】[P0] Windows 未保存确认弹窗将 `Esc` 映射为「不保存直接丢弃（`Secondary`）」，导致连按或长按 `Esc` 直接销毁全部未保存标注

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/dialogs/confirm.rs`](../crates/riftshot-win-shell/src/dialogs/confirm.rs#L36-L44) 与 [`#L400-L414`](../crates/riftshot-win-shell/src/dialogs/confirm.rs#L400-L414)
  - [`crates/riftshot-win-shell/src/editor/win32_keys.rs`](../crates/riftshot-win-shell/src/editor/win32_keys.rs#L65-L73)
  - [`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs#L183-L202)
- **根因分析**：
  1. 在 `win32_actions.rs:188-201` 中，三按钮确认弹窗定义为：`Primary = Save（保存）`、`Secondary = Discard（不保存/丢弃）`、`Cancel = Cancel（取消关闭）`。就连 `ConfirmResult::Cancel` 自身的文档注释（`confirm.rs:42`）也写着：`/// The cancel (left-most) button, Esc, or WM_CLOSE was chosen.`。
  2. 然而在最近提交 `0e6f83d` 中，`confirm.rs:408-410` 被改成了：
     ```rust
     } else if vk == VK_ESCAPE {
         s.choice = Some(ConfirmResult::Secondary);
     }
     ```
  3. **灾难级连锁数据丢失**：`win32_keys.rs:65-73` 规定在编辑器里按 `Esc` 立即同步发送 `SendMessageW(hwnd, WM_CLOSE, 0, 0)` 弹出该确认框。当用户在画完大量标注后习惯性连敲两下 `Esc`（试图取消工具/取消选中），或者手指按住 `Esc` 超过 `250ms` 触发系统键盘自动连发（Auto-Repeat）时：第 1 个 `VK_ESCAPE` 弹出「未保存的更改」确认框，紧接着队列里的第 2 个 `VK_ESCAPE` 被 `confirm_wnd_proc` 消费并返回 `ConfirmResult::Secondary`（**不保存**），**确认框甚至来不及被人眼看清就一闪而过，整个编辑器多标签工作区瞬间销毁，用户所有未保存心血荡然无存**！

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 0**（配合 Phase 3 的 [`UX-01`](#ux-01) 渐进式 `Esc` 一起构成双重防误关保护）。
- **修复策略**：在 `confirm.rs` 中严格恢复全平台模态确认框铁律——**`VK_ESCAPE` 必须且只能返回 `ConfirmResult::Cancel`（中止破坏性操作，安全留在原窗口）**，同时忽略自动连发的重复按键（检查 `lparam` 第 30 位 `KF_REPEAT`），并支持 `Tab` / 左右方向键在三个按钮间切换键盘焦点。

#### 3. 对应修复步骤
1. 修改 [`crates/riftshot-win-shell/src/dialogs/confirm.rs`](../crates/riftshot-win-shell/src/dialogs/confirm.rs#L400-L414)：
   - 将 `vk == VK_ESCAPE` 分支改为 `s.choice = Some(ConfirmResult::Cancel);`。
   - 检查 `(lparam & (1 << 30)) != 0`：对于刚接管前台的模态弹窗，忽略按下弹窗前已处于按住连发状态的首次 `KF_REPEAT` `WM_KEYDOWN`，防止长按误触。
2. 为 `ConfirmState` 增加 `focused_btn: ConfirmResult`（默认 `ConfirmResult::Primary`），支持 `Left`/`Right`/`Tab` 移动 `2px #0071e3` 键盘焦点环，`Enter`/`Space` 触发当前聚焦按钮（这样习惯纯键盘不保存退出的用户可按 `Esc -> Left -> Enter` 或显式快捷键安全丢弃，绝不与取消键冲突）。

#### 4. 修复说明（技术原理与架构取舍）
- 无论是 Microsoft Windows UX Guidelines 还是 Apple macOS HIG，防丢数据确认弹窗存在的唯一意义就是**打断意外的退出动作**。将 `Esc` 绑定到破坏性的「丢弃数据」彻底摧毁了安全阀本身，必须无条件映射回 `ConfirmResult::Cancel`。

#### 5. 修复完成后的验收计划
- **手工与边界验收**：
  - [ ] 在 Windows 编辑器绘制标注后按住 `Esc` 键不放 2 秒钟：弹出「未保存」确认框并稳稳停住（或按一次 `Esc` 弹出、再按一次 `Esc` 安全关闭确认框回到编辑器画布），画布标注 100% 完好无损。
  - [ ] 在确认框打开时按 `Enter` 正常弹出另存为对话框；点击「不保存」按钮正常丢弃并关闭。

---

### <a id="func-07"></a>【FUNC-07】[P1] Windows 编辑器美化抽屉减号按钮整数下溢跳满 `512px`、开关不重绘且画布无实时预览、取消下拉框误重置、以及气泡样式未同步控制器

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/beautify_actions.rs`](../crates/riftshot-win-shell/src/editor/beautify_actions.rs#L80-L98) 与 [`#L179-L209`](../crates/riftshot-win-shell/src/editor/beautify_actions.rs#L179-L209)
  - [`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs#L50-L53) 与 [`#L458-L503`](../crates/riftshot-win-shell/src/editor/win32_actions.rs#L458-L503)
  - [`crates/riftshot-win-shell/src/editor/workspace.rs`](../crates/riftshot-win-shell/src/editor/workspace.rs#L880-L895)
- **根因分析**：
  1. **减号步进负数强转 `u32` 下溢**：`win32_actions.rs:471, 485` 传入 `delta = -8`（内边距减）和 `delta = -4`（圆角减），而 `beautify_actions.rs:87-88` 写成了：
     `panel.padding.saturating_add(delta as u32).min(512)`！
     在 Rust 中 `(-8i32) as u32 == 4_294_967_288`，与当前值 `saturating_add` 饱和到 `u32::MAX`，再 `.min(512)` 直接变成 **`512`**！用户点一下「`-`」想减小内边距，内边距瞬间飙到最大值 `512px` 且再也减不下来！
  2. **切换美化启用/阴影开关零重绘 & 画布完全无所见即所得预览**：`win32_actions.rs:458-466`（`BeautifyEnable`）和 `495-503`（`BeautifyShadow`）翻转布尔值后**既没调 `InvalidateRect`，也没调 `refresh_editor_canvas`**，点击按钮界面纹丝不动；更深层的是，`refresh_editor_canvas`（第 `52` 行）只渲染 `tab.ctrl.render()`（裸标注图），从未在画布上合成 `render_beautified`，用户在 Windows 上调节所有美化参数时画布完全看不到任何装裱效果（盲调）！
  3. **取消下拉菜单误重置为第 0 项**：`beautify_actions.rs:193, 202` 在 `show_modern_dropdown_menu` 返回 `chosen: Option<usize>` 后写成了 `panel.backdrop = presets[chosen.unwrap_or(0)]`。当用户原本选了「深色背景」或「16:9」，点开下拉菜单后按 `Esc` 或点击空白处取消（`chosen == None`）时，`unwrap_or(0)` 会强行把配置篡改回第 0 项！
  4. **气泡样式（`CalloutStyle`）断路**：`workspace.rs:880-895` 的 `sync_active_tab_styles` 同步了工具、颜色、线宽、虚实线、字体、字号，**唯独漏掉了 `tab.ctrl.set_callout_style(self.callout_style)`**！导致用户点击样式栏切换 `Halo / Solid Pill / Light Card` 时，画布上画出的 `Callout` 永远是初始默认样式。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**（在 Phase 1 修好 [`UI-01`](#ui-01) 抽屉遮挡后紧接打通美化与气泡全功能闭环，并与 [`FUNC-08`](#func-08) 共享 `riftshot-core::beautify` 偏移几何原语）。

#### 3. 对应修复步骤
1. **修复有符号步进算术**（`beautify_actions.rs:86-94`）：
   改为 `let next = (panel.padding as i32 + delta).clamp(0, 512) as u32;`（圆角同理），并在修改参数后自动将 `panel.enabled = true`（符合直觉：调节边距/背景即代表希望看到美化效果），随后调用 `refresh_editor_canvas(hwnd, None)` + `InvalidateRect(hwnd, ptr::null(), 0)`。
2. **修复下拉菜单取消保护与开关刷新**：
   - 在 `open_beautify_dropdown` 中改为 `if let Some(idx) = chosen { panel.backdrop = presets[idx]; ... refresh_editor_canvas(hwnd, None); }`。
   - 在 `BeautifyEnable` 与 `BeautifyShadow` 分支末尾统一调用 `refresh_editor_canvas(hwnd, None)`、`sync_canvas_scrollbars(hwnd)` 与 `InvalidateRect(hwnd, ptr::null(), 0)`。
3. **接入 Windows 画布实时美化装裱预览**（与 [`FUNC-08`](#func-08) 联动）：
   - 在 `riftshot-core::beautify` 新增 `pub fn compute_beautify_layout(src_w: u32, src_h: u32, cfg: &BeautifyConfig) -> CoreResult<BeautifyLayout>`（返回 `out_width`, `out_height`, `content_x`, `content_y`）。
   - Windows `refresh_editor_canvas` 在 `tab.beautify.enabled` 时缓存装裱后的 `rendered_bgra` 及 `content_offset = (content_x, content_y)`；`CanvasViewport` 显示装裱全图，鼠标输入 `screen_to_image` 减去 `content_offset`、选中轮廓/手柄/橡皮擦光标 `image_to_screen` 加上 `content_offset`，实现零错位的真 WYSIWYG 装裱画布！
4. **补齐 `callout_style` 同步**：在 `workspace.rs:894` 补充 `tab.ctrl.set_callout_style(self.callout_style);`，并在 `cycle_callout_style` 时若当前选中了已有 `Callout` 标注则同步原地更新其背景样式。

#### 4. 修复说明（技术原理与架构取舍）
- 通过 `riftshot-core::beautify::compute_beautify_layout` 暴露确定性内容偏移量 `(content_x, content_y)`，既不必把 `Beautify` 混入底图像素污染 `AnnotationSession` 撤销栈，又能让 Windows 与 macOS 双端画布同时拥有 100% 所见即所得的装裱预览与像素级精准标注坐标。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] 新增 `step_beautify_field` 逻辑单测：`padding = 64` 步进 `-8` 得 `56`，`padding = 4` 步进 `-8` 夹紧为 `0`（绝不跳至 `512`）。
  - [ ] 新增 `WinEditorWorkspace` 单测：调用 `cycle_callout_style()` 后新建 `Callout`，断言生成的 `AnnotationKind::Callout.style` 与当前样式栏一致。
- **手工验收**：
  - [ ] 在 Windows 编辑器打开美化抽屉，点击启用、阴影、`+`/`-` 步进、切换深色背景与 `16:9` 比例，画布实时显示圆角阴影装裱且可在装裱态下精准点击选中和继续绘制箭头；打开下拉框按 `Esc` 不改变原选项。

---

### <a id="func-08"></a>【FUNC-08】[P1] macOS 开启美化装裱后画布交互与选框坐标全部错位，且切换标签与「送入拼接 / 拼接全部标签」丢失美化边框

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewTabs.swift`](../macos/RiftShotMac/EditorViewTabs.swift#L80-L83) 与 [`#L180-L197`](../macos/RiftShotMac/EditorViewTabs.swift#L180-L197)
  - [`macos/RiftShotMac/EditorViewActions.swift`](../macos/RiftShotMac/EditorViewActions.swift#L220-L251)
  - [`macos/RiftShotMac/EditorCanvas.swift`](../macos/RiftShotMac/EditorCanvas.swift#L150-L190)
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift#L307-L329)
- **根因分析**：
  1. **显示图像与会话坐标系脱节**：当 `tab.beautifyConfig != nil`（例如 `padding = 64`、比例 `16:9`）时，`reloadActiveTabCanvas`（`EditorViewTabs.swift:184-196`）将装裱放大后的 `display` 图像传给 `canvasView.setImage(..., width: imgW, height: imgH)`。截图本体实际位于 `display` 内部的 `(offsetX, offsetY)`（例如 `(140, 64)`），但 `EditorCanvasInteraction` 将鼠标坐标仅减去 `pedestalPadding (28pt)` 就直接当作 `(0, 0)` 原图坐标传给 `tab.session`！导致：
     - 点击画布上的标注全部点偏 `(offsetX, offsetY)`；
     - `syncCanvasSelection` 画出的黑色虚线框和控制柄全部飘在左上角装裱背景边上；
     - 画笔/橡皮擦与拖拽移动触发增量 `patchImage(x:y:...)` 时，把原图局部块直接贴到了左上角背景渐变上，造成严重画面撕裂！
  2. **多处导出与缓存路径漏调 `framedOutput`**：
     - `storeLiveCompositeIfNeeded()`（`EditorViewTabs.swift:80-83`）：画完画笔后切去别的标签再切回来，直接用裸 `tab.session.renderRGBA()` 覆盖 `tab.cachedCGImage`，美化外框凭空消失！
     - `sendToStitch()`（`EditorViewActions.swift:223`）、`stitchAllOpenTabs()`（第 `243` 行）以及画布拖拽导出临时文件（`EditorCanvasTabs.swift`）：全部直接调 `tab.session.renderRGBA()` 而未调 `framedOutput(for: tab, raw:)`，导致精心调好的美化装裱图送进拼接器后外框全部丢失（与 Windows `export_active_tab_image` 行为不一致）。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**（与 [`FUNC-07`](#func-07) 同步实施）。
- **修复策略**：在 `EditorCanvasView` 引入 `contentImageOffset: CGPoint`（由 `riftshot-core` 统一计算装裱内图偏移），所有画布输入、虚线选框、内联输入框锚点与 `patchImage` 统一叠加 `contentImageOffset`，并将所有导出/切标签入口收拢到唯一的 `renderTabOutputRGBA(for:)` 辅助方法。

#### 3. 对应修复步骤
1. 在 `riftshot-core` C ABI 补充轻量计算或随 `riftshot_beautify_rgba` / 纯 Swift 等价公式（与 `crates/riftshot-core/src/beautify/render.rs` 完全一致的整数居中公式）计算 `beautifyContentOffset(imageWidth:imageHeight:config:) -> CGPoint`。
2. 在 `EditorCanvasView` 新增 `var contentOffset: CGPoint = .zero`：
   - `viewPointToImagePoint(_:)` 减去 `pedestalPadding + contentOffset`；
   - `imagePointToViewPoint(_:)`、`syncCanvasSelection`、`InlineTextEditorOverlay.start` 以及 `patchImage(x: Int(patch.x) + Int(contentOffset.x), y: Int(patch.y) + Int(contentOffset.y), ...)` 全部加上 `contentOffset`！
3. 在 `EditorViewActions.swift` 封装 `func renderFinalTabRGBA(_ tab: EditorTabItem) throws -> CoreImageData`（内部串联 `session.renderRGBA()` + `framedOutput`），替换 `copyComposited`、`saveComposited`、`sendToStitch`、`stitchAllOpenTabs`、`storeLiveCompositeIfNeeded` 与拖拽导出中的裸 `renderRGBA()` 调用。

#### 4. 修复说明（技术原理与架构取舍）
- 装裱（Beautify）本质上是渲染管线末端的一层**视口平移变换（Translation Transform）**。只要在 `EditorCanvasView` 坐标桥接点注入 `contentOffset`，底下 19 种标注工具无需感知美化层的存在即可 100% 精准交互。

#### 5. 修复完成后的验收计划
- **手工端到端验收**：
  - [ ] 在 macOS 开启美化（`Padding = 80px`、`16:9` 宽屏），在截图内画矩形、用画笔涂抹、点选已有箭头并拖动控制柄缩放：确认落笔点、虚线选中框、8 个控制柄和增量局部刷新与鼠标光标 **0 像素偏差**。
  - [ ] 开启美化后执行①切换标签再切回、②点击 `Send to Stitch`、③点击 `Stitch Tabs`，确认三处结果均完整保留美化圆角阴影背景。

---

### <a id="func-09"></a>【FUNC-09】[P1] macOS 全局热键键名拼写错误致「剪贴板贴图」热键永不生效，且文字防抖更新存在跨对象覆写竞态、双击/改样式完全忽略 `Callout`

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/AppDelegateHotKeys.swift`](../macos/RiftShotMac/AppDelegateHotKeys.swift#L56-L65)
  - [`macos/RiftShotMac/EditorViewTextAnnotations.swift`](../macos/RiftShotMac/EditorViewTextAnnotations.swift#L177-L294)
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift#L179-L185)
  - [`macos/RiftShotMac/EditorViewToolbar.swift`](../macos/RiftShotMac/EditorViewToolbar.swift#L136-L140) 与 [`#L583-L587`](../macos/RiftShotMac/EditorViewToolbar.swift#L583-L587)
- **根因分析**：
  1. **全局热键键名不匹配**：Rust 核心 `ShortcutAction::PasteClipboardPin`（`settings/mod.rs:159, 174`）序列化键名为 `"paste_clipboard_pin"`；但 `AppDelegateHotKeys.swift:63` 写成了 `(.pasteClipboardPin, "clipboard_pin")`！字典查找 `resolved["clipboard_pin"]` 永远返回 `nil`，导致 macOS 上「将剪贴板贴图」全局快捷键（默认 `⌃⇧⌘V`）从头到尾从未向系统注册！
  2. **`0.6s` 异步防抖竞态覆写其他文字标注**：`updateSelectedTextAnnotationIfNeeded()`（`EditorViewTextAnnotations.swift:212-251`）在调度前提前捕获了当前标注 A 的局部变量 `text`, `x`, `y`；但在 `0.6s` 后执行的异步闭包第 `224` 行却重新读取了运行时的 `let tab = self.activeTab, let id = tab.selectedAnnotationID`！如果用户改完文字 A 的字号/颜色后在 `0.6s` 内点选了文字 B（或切换了标签页），定时器触发时会**把文字 B 的内容和坐标强行篡改成文字 A 的文字和坐标**！此外 `colorChanged(_:)` 同时同步调用 `applyStyleToSelection()` 和延迟 `0.6s` 调用 `updateSelectedTextAnnotationIfNeeded()`，造成双重重复写栈。
  3. **`Callout` 气泡标注成为「一次性死对象」**：
     - 创建 `Callout` 时（`EditorViewAnnotations.swift:179-184`）硬编码传入 `style: .lightCard`，无视工具栏选中的 `activeCalloutStyle`；
     - 选中已有 `Callout` 时，`syncStyleControlsIfTextSelected`、`updateSelectedTextAnnotationIfNeeded`、`editSelectedText` 全部写死 `(kind["type"] as? String) == "text"`，切换 `calloutStyleDropdown`（`EditorViewToolbar.swift:136-140`）也未触发更新，导致 **`Callout` 落盘后既不能双击改字，也不能改字体、字号、颜色或气泡样式**！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。
- **修复策略**：修正 `"paste_clipboard_pin"` 键名；绑定防抖任务时的目标 `(tabID, annotationID)` 快照消除竞态；将 `Text` 与 `Callout` 统一纳入双击内联重编辑与实时样式联动管线（同时废弃双击时弹出的旧版模态弹窗 `EditorTextPromptPanel.runModal`，统一使用画布原位 `InlineTextEditorOverlay`）。

#### 3. 对应修复步骤
1. **修正热键键名**：将 `AppDelegateHotKeys.swift:63` 的 `"clipboard_pin"` 修正为 `"paste_clipboard_pin"`。
2. **锁定防抖目标快照并统一支持 `Text` + `Callout`**：
   - 在 `updateSelectedTextAnnotationIfNeeded()` 调度瞬间捕获 `let targetTab = tab` 与 `let targetID = id`。`0.6s` 闭包执行时直接读取 `targetTab.session` 中 `targetID` 的最新 `kind` 字典（若 `targetID` 已被删除则安全早退），既绝不错写到新选中的标注 B，也能拿到 `targetID` 在这 `0.6s` 内可能发生的位置移动。
   - 扩展 `syncStyleControlsIfTextSelected`、`updateSelectedTextAnnotationIfNeeded` 与 `calloutStyleDropdown.onSelect` 同时处理 `"text"` 与 `"callout"`（保留 `Callout` 原有的 `tail_tip` 与更新后的 `style` 重新光栅化字形位图）。
   - 修改 `EditorViewAnnotations.swift:179` 根据 `activeCalloutStyle` 映射对应的 `TextBoxStyleBridge`（`.transparentHalo` / `.solidPill` / `.lightCard`）。
3. **统一双击原位内联重编辑**：在 `editSelectedText()` 中同时支持 `"text"` 与 `"callout"`，在原坐标 `(x, y)` 处挂载预填了旧文本 `initialText` 的 `InlineTextEditorOverlay`，提交时调用 `updateAnnotationJSON` 原地更新。

#### 4. 修复说明（技术原理与架构取舍）
- 按照 [`AGENTS.md`](../AGENTS.md)「过时的东西直接删，不留备用回退方案」，既然已经实现了所见即所得的 `InlineTextEditorOverlay`，双击重编辑就不应再退回突兀的旧模态对话框 `EditorTextPromptPanel`，新建与重编辑共用同一套原位编辑器，代码更少、体验完全一致。

#### 5. 修复完成后的验收计划
- **手工端到端验收**：
  - [ ] 复制一张图片到剪贴板，在任意桌面应用下按 `⌃⇧⌘V`（或自定义的 `paste_clipboard_pin` 热键），屏幕立即弹出对应贴图窗口。
  - [ ] 创建两个文本标注 A 与 B，修改 A 的字号后立即（`< 0.3s`）点击选中 B，等待 1 秒确认 A 字号更新且 B 的文本与位置毫发无损。
  - [ ] 选中 `Callout` 工具切换 `Halo` / `Solid Pill` / `Light Card` 绘制气泡；双击已有 `Callout` 原位修改文字、切换字体字号与气泡样式，确认尾巴指向不变、文字与气泡实时刷新且 `⌘Z` 一步可撤。

---

### <a id="func-10"></a>【FUNC-10】[P1] 双端 Pin 贴图状态机缺陷：Win 退出标注后吞掉所有鼠标释放事件且荧光笔遮死底字、Mac 右键菜单丢弃全部贴图标注、双端折叠态双击/滚轮拉坏胶囊尺寸

#### 1. 问题描述与根因定位
- **涉及文件**：
  - Windows：[`crates/riftshot-win-shell/src/pin/markup.rs`](../crates/riftshot-win-shell/src/pin/markup.rs#L190-L210)、[`pin/state.rs`](../crates/riftshot-win-shell/src/pin/state.rs#L503)、[`pin/interact.rs`](../crates/riftshot-win-shell/src/pin/interact.rs#L75-L137)、[`pin/paint.rs`](../crates/riftshot-win-shell/src/pin/paint.rs#L43-L46)
  - macOS：[`macos/RiftShotMac/PinWindowMenu.swift`](../macos/RiftShotMac/PinWindowMenu.swift#L89-L111)、[`macos/RiftShotMac/PinWindow.swift`](../macos/RiftShotMac/PinWindow.swift#L618-L625)
- **根因分析**：
  1. **Windows 贴图标注退出后永久劫持 `WM_LBUTTONUP`**：`begin_stroke` 与 `extend_stroke` 均正确检查了 `if !markup.active { return false; }`；但 `finish_stroke`（`markup.rs:196`）只写了 `if pin.markup.is_none() { return false; }`！当用户在贴图上画了一笔后按 `Esc` 退出标注模式时（`pin.markup` 为 `Some(MarkupState { active: false, ... })`），此后用户每次正常左键拖动移动贴图或拖边框缩放贴图，松开鼠标时的 `WM_LBUTTONUP`（`interact.rs:80`）都会被 `finish_stroke` 返回 `true` 截胡吞掉！`super::resize::end_drag(hwnd)` 永远不再执行，导致内部 `drag_origin` / `resize_hit` 泄漏黏连！
  2. **Windows 贴图荧光笔完全不透明遮死文字**：`pin/state.rs:503` 创建荧光笔传入了 `RgbaColor::rgb(255, 214, 10)`（`alpha = 255`），而在核心库 `blend_highlighter_pixel` 中 `strength = (color.a / 255.0) * coverage`（编辑器荧光笔使用的是 `alpha = 145`）。`alpha = 255` 使贴图荧光笔退化为实心油漆笔，把浅色背景或彩色高亮字涂成不透明黄条。
  3. **macOS 贴图右键菜单丢失所有贴图标注**：在 `PinWindowMarkup.swift:144-147` 中，按快捷键 `⌘C`/`⌘S` 正确传了 `markedImage ?? source`；但 `PinWindowMenu.swift:89-111` 的右键菜单动作 `copyPinMenuAction`、`savePinMenuAction`、`editPinMenuAction` 全部传的是未标注原图 `source`！用户在贴图上辛苦画完重点框和箭头，右键点击「复制」或「保存」或「编辑」，画的标注全部被丢弃！
  4. **双端折叠胶囊态（Folded Capsule）被双击与滚轮拉坏**：
     - Windows `pin/interact.rs:75-78, 111-113, 135-136`：在 `pin.folded_rect.is_some()` 折叠成小胶囊条时，双击、`Ctrl+0` 或不按 `Ctrl` 滚轮会直接调用 `resize_about_center`，把小胶囊窗口强行拉大成 `800×600` 原图尺寸，而 `WM_PAINT` 因为 `folded_rect.is_some()` 仍在这个巨型窗口里画一个变形巨型大药丸！且关闭贴图时 `forget_pin` 从未清理 `CAPSULE_GEOM` 哈希表导致句柄键泄漏。
     - macOS `PinWindow.swift:620-623` 存在一模一样的 Bug：双击折叠胶囊触发 `resetScaleToActualSize()` 而非展开（`toggleFold()`），把 `160×34pt` 的小胶囊硬生生拉伸成巨型胶囊条！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。
- **修复策略**：修复双端 Pin 状态机正交性（折叠态 vs 缩放态、标注激活态 vs 普通拖拽态），统一导出合成像素 `markedImage ?? source`。

#### 3. 对应修复步骤
1. **Windows `pin/` 修复**：
   - 在 `pin/markup.rs:196` 改为 `let Some(markup) = pin.markup.as_mut() else { return false; }; if !markup.active || markup.stroke.is_empty() { return false; }`，并补充 `WM_CAPTURECHANGED` 清理正在绘制的残余 `stroke.clear()`。
   - 将 `pin/state.rs:503` 荧光笔颜色改为 `RgbaColor::new(255, 214, 10, 145)`（与编辑器荧光笔对齐）。
   - 在 `pin/interact.rs` 中：当 `pin.folded_rect.is_some()` 时，双击左键（`WM_LBUTTONDBLCLK`）直接调用 `toggle_fold(hwnd)` 展开贴图（直觉且人性化！），普通滚轮缩放与 `Ctrl+0` 在折叠态下忽略（仅保留 `Ctrl+滚轮` 调节透明度）；在 `forget_pin` 中同步清理 `CAPSULE_GEOM` 条目。
2. **macOS `PinWindow*.swift` 修复**：
   - 将 `PinWindowMenu.swift:90, 100, 110` 的 `source` 全部替换为 `markedImage ?? source`。
   - 在 `PinWindow.swift:620` 双击处理中：若 `isFolded == true`，调用 `toggleFold()` 展开恢复原窗口而非 `resetScaleToActualSize()`；在 `scrollWheel` 缩放分支中当 `isFolded` 为真时跳过尺寸缩放。

#### 4. 修复说明（技术原理与架构取舍）
- 用户把贴图折叠成悬浮小胶囊后，**双击胶囊即展开还原**是桌面贴图工具（如 Snipaste）最符合肌肉记忆的自然手势，既消除了拉伸胶囊纹理的 Bug，又省去了必须右键找菜单展开的繁琐操作。

#### 5. 修复完成后的验收计划
- **自动化与手工验收**：
  - [ ] Windows：在贴图上按 `H` 用荧光笔划过黑色与深蓝文字确认底字清晰透出；按 `Esc` 退出标注后左键正常拖动贴图并松手，移开鼠标确认贴图不再黏连跟随光标。
  - [ ] macOS：在贴图上画矩形与箭头，右键点击「复制」、「保存」、「在编辑器中打开」，确认剪贴板、落盘文件与编辑器新标签均包含所画标注。
  - [ ] 双端：按 `M` 将贴图折叠为胶囊，滚动滚轮确认胶囊不变形，**双击胶囊**确认立即平滑展开回折叠前的位置与尺寸。

---

### <a id="func-11"></a>【FUNC-11】[P1] 双端 Editor `isDirty` 脏状态判定失准及多标签关窗「保存」静默丢弃后台脏标签

#### 1. 问题描述与根因定位
- **涉及文件**：
  - Windows：[`crates/riftshot-win-shell/src/editor/win32_actions.rs`](../crates/riftshot-win-shell/src/editor/win32_actions.rs#L51) 与 [`#L183-L202`](../crates/riftshot-win-shell/src/editor/win32_actions.rs#L183-L202)、[`win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs#L688-L703)、[`win32.rs`](../crates/riftshot-win-shell/src/editor/win32.rs#L655-L670)
  - macOS：[`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L267-L283)、[`EditorViewActions.swift`](../macos/RiftShotMac/EditorViewActions.swift#L74-L90)、[`EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift#L56-L63)
- **根因分析**：
  1. **Windows 静态推导 `is_dirty` 的三大盲区**：`win32_actions.rs:51` 没有维护真实的「相对上次导出版本是否发生变更」，而是每次刷新时硬算 `tab.is_dirty = !tab.ctrl.session.items().is_empty() || tab.beautify.enabled;`：
     - **盲区 A**：用户画完标注后点击 `Copy` 或 `Save`（`is_dirty` 被清为 `false`），随后用 `Select` 工具**拖动标注位置或拉手柄改大小**——`win32_canvas.rs:688-703` 在 `WM_LBUTTONUP` 时不调 `refresh_editor_canvas`，`is_dirty` 仍为 `false`！此时关窗零提示直接丢失移动/缩放修改！
     - **盲区 B**：用户对一张截图**未加标注，但执行了裁剪（`Crop`）、顺时针旋转（`R`）或水平翻转（`F`）**——因为 `items().is_empty() == true`，`is_dirty` 被算成 `false`，关窗直接静默丢弃裁剪/旋转结果！
     - **盲区 C**：用户导出后又对其他属性做了修改再撤销回非导出态，或刚导出完随便切一下样式触发 `refresh_editor_canvas` 又把已保存未改动的标签重新标脏误弹警告！
  2. **macOS 多处变更漏设 `isDirty = true`**：`EditorViewAnnotations.swift:56-63`（执行 `Crop` 裁剪）、`EditorViewActions.swift:74-90`（`R` 旋转与 `F` 翻转）、以及拖拽移动已有标注与 `Undo`/`Redo` 后均未设置 `tab.isDirty = true`。
  3. **双端多标签关闭整个编辑器窗口时静默丢弃后台脏标签**：当窗口内打开了 Tab 1（脏）与 Tab 2（脏，当前激活），用户点击窗口右上角 `×` 触发 `windowShouldClose` / `WM_CLOSE`，弹窗提示「有未保存的标注」并点击 **「保存（Save）」** 时，双端代码只对**当前激活的 Tab 2** 调用了一次 `saveComposited` / `execute_save_action`，保存成功后立即返回 `true` 销毁整个窗口——**后台未保存的 Tab 1 没给任何保存机会就被直接销毁了**！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。
- **修复策略**：在 `riftshot-core::annotate::AnnotationSession` 引入轻量单调递增版本号 `revision: u64`（每次发生真实内容/几何/裁剪/旋转/撤销重做变更时 `+1`），每个标签记录 `clean_revision: (u64, BeautifyConfigSnapshot)`，`is_dirty` 精确定义为 `current_state != clean_state`；关窗点「保存」时遍历所有脏标签依次激活并弹出保存，任一标签取消保存则中止关窗。

#### 3. 对应修复步骤
1. **Core 会话修订号（Revision Counter）**：
   - 在 `AnnotationSession` 增加 `revision: u64`（初始 `0`，`push_undo_snapshot` / 实际变更发生时递增，`undo`/`redo` 恢复对应历史帧的 `revision`！这意味着：**画一笔再按 `Ctrl+Z` 撤销回初始原图状态时，`revision` 自动回到 `0 == clean_revision`，`is_dirty` 自动变回 `false`，就像 VS Code / Photoshop 一样聪明！**），并通过 `pub const fn revision(&self) -> u64` 与 C ABI `riftshot_session_revision(session)` 暴露。
2. **双端标签脏状态精确化 & 标题圆点指示**：
   - 双端每个 Tab 记录 `saved_revision: u64` 与 `saved_beautify: Option<BeautifyConfig>`（新建标签以及每次成功 `Copy` / `Save` 后更新为当前快照）。
   - `tab.is_dirty` 实时由 `session.revision() != tab.saved_revision || current_beautify != tab.saved_beautify` 计算，彻底消除漏标脏与误标脏；同时在脏标签胶囊标题前显示 `• ` 脏标记圆点提示。
3. **多标签关窗逐一保存保护**：
   - 在 macOS `windowShouldClose`、`EditorViewTabs.closeTab`（也将单标签关闭升级为统一的「保存 / 不保存 / 取消」三按钮确认！）与 Windows `WM_CLOSE` 中：若用户选择「保存」，循环遍历所有 `tab.is_dirty == true` 的标签，先切换到该标签让用户看清画面再弹出保存对话框；若中途任一标签点击取消，则保留剩余未保存标签并中止关窗。

#### 4. 修复说明（技术原理与架构取舍）
- 用会话历史帧绑定的 `revision: u64` 替代在几十个 UI 事件分支手工散落 `tab.isDirty = true`，不仅零遗漏覆盖了裁剪、旋转、翻转、移动、缩放、改色，还免费获得了「撤销回保存点自动消除脏标记」的专业编辑器体验。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] 在 `riftshot-core` 单测验证：初始 `revision() == 0` → `add_item` 后 `> 0` → `undo()` 后回到 `0`；`rotate_cw()` / `crop()` 后 `revision()` 递增 → `undo()` 后回到 `0`。
- **双端手工验收**：
  - [ ] 截图进编辑器仅做一次 `Crop` 或按 `R` 旋转（不画标注），直接关闭标签：确认弹出未保存提醒；若按 `⌘Z`/`Ctrl+Z` 撤销回原图再关，则直接干净关闭不打扰。
  - [ ] 打开 2 个均做了标注的未保存标签，点窗口右上角 `×` 并选「保存」，确认依次引导保存完两个标签后才关闭窗口。

---

### <a id="func-12"></a>【FUNC-12】[P1] 双端软件更新窗口在下载/安装中途被关闭时未取消后台任务，导致稍后无预警强退重启应用

#### 1. 问题描述与根因定位
- **涉及文件**：
  - Windows：[`crates/riftshot-win-shell/src/dialogs/update_win.rs`](../crates/riftshot-win-shell/src/dialogs/update_win.rs#L512-L516) 与 [`#L569-L581`](../crates/riftshot-win-shell/src/dialogs/update_win.rs#L569-L581)
  - macOS：[`macos/RiftShotMac/UpdateWindow.swift`](../macos/RiftShotMac/UpdateWindow.swift#L443-L468) 与 [`#L511-L526`](../macos/RiftShotMac/UpdateWindow.swift#L511-L526)、[`UpdateManager.swift`](../macos/RiftShotMac/UpdateManager.swift#L386-L457)
- **根因分析**：
  1. **Windows 端**：`hide_update_window`（`update_win.rs:572-575`）只写了 `if matches!(s.phase, UpdatePhase::Checking) { ACTIVE_GENERATION.fetch_add(1, ...); }`。如果用户点击了「立即更新」进入 `Downloading` / `Verifying` 阶段，觉得下载太慢随手点了更新窗口的 `×` 或 `Close` 关闭窗口去继续截图标注，后台 WinHTTP 下载线程完全没有收到代数失效信号，几秒或几十秒下载解压完成后，投递回主线程直接触发第 `515` 行 `request_quit_for_update(target_exe)`——**在用户毫无防备时直接强杀当前进程并重启新版本**！
  2. **macOS 端**：`UpdateWindowController` 虽然为底部「取消」按钮写了 `activeTask?.cancel()`，但未实现 `NSWindowDelegate.windowWillClose(_:)`（或 `windowShouldClose`）！当用户点击 macOS 窗口左上角红色关闭圆点 `×` 时，窗口隐藏但 `activeTask` 继续在后台下载、挂载替换 `.app` 并调用 `NSApp.terminate(nil)` 强退应用！此外 `UpdateManager.swift:386` 在 Swift 协作线程池上同步调 `Process.waitUntilExit()` 存在线程饥饿隐患。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。
- **修复策略**：下载与校验阶段关闭窗口一律递增 `ACTIVE_GENERATION` / 调用 `activeTask?.cancel()` 中止后台下载并清理临时目录；一旦进入不可中断的最后一步原子文件替换（`Installing`，仅耗时 `< 1s`），禁用关闭按钮并在替换重启前检查编辑器是否存在未保存脏标签。

#### 3. 对应修复步骤
1. **Windows `update_win.rs` + `update/win32.rs`**：
   - 在 `hide_update_window` 中：当 `matches!(s.phase, UpdatePhase::Checking | UpdatePhase::Downloading { .. } | UpdatePhase::Verifying)` 时，一律执行 `ACTIVE_GENERATION.fetch_add(1, Ordering::SeqCst)` 并重置 `s.phase = UpdatePhase::Idle`。
   - 将当前 `generation` 传入 `update/win32.rs` 的 WinHTTP 分块下载循环（每读 `32 KiB` 检查一次 `ACTIVE_GENERATION.load() != gen`），一旦取消立即断开连接并删除 `TempDir`；当 `s.phase == UpdatePhase::Installing` 时忽略 `WM_CLOSE` 防止写出半截二进制。
2. **macOS `UpdateWindow.swift` + `UpdateManager.swift`**：
   - 让 `UpdateWindowController` 遵循 `NSWindowDelegate`，在 `windowShouldClose` 中若处于 `Installing` 最后替换态则阻止关闭，若处于 `Checking`/`Downloading`/`Verifying` 则调用 `activeTask?.cancel()` 并清理状态。
   - 在 `UpdateManager.runProcess` 中改用 `process.terminationHandler` + `withTaskCancellationHandler` 异步非阻塞等待（取消时自动 `process.terminate()`），消除协作线程池阻塞。

#### 4. 修复说明（技术原理与架构取舍）
- 关闭窗口在用户心智中等同于「取消当前更新向导」。在网络流读取循环中检查原子代数 / `Task.isCancelled` 成本为零，却能彻底避免后台幽灵安装器突然强杀用户正在编辑的工作区。

#### 5. 修复完成后的验收计划
- **手工与模拟慢网验收**：
  - [ ] 在双端开始下载更新包时点击窗口右上角 `×` 关闭更新窗：确认网络下载立即中断、临时暂存目录被清理、后续继续使用编辑器绝不会发生突然自动退出重启；再次打开检查更新可重新正常发起检测。

---

### <a id="func-13"></a>【FUNC-13】[P1] `riftshot-core` 多项渲染、几何、拼接与 FFI 边界缺陷合集（`beautify` 符号锚定、画笔脏区残影、多聚光灯乱序、气泡尾巴命中、混轴缩放与拼接去重）

#### 1. 问题描述与根因定位
- **涉及文件**：
  1. **FFI 符号防裁剪遗漏**：[`crates/riftshot-core/src/ffi/mod.rs`](../crates/riftshot-core/src/ffi/mod.rs#L660-L727) — `ensure_ffi_symbols_linked()` 仅锚定了 `27 + 34 = 61` 个符号，漏掉了 [`ffi/beautify.rs`](../crates/riftshot-core/src/ffi/beautify.rs) 中的 `riftshot_beautify_rgba`、`riftshot_beautify_defaults_json`、`riftshot_beautify_backdrop_json` 三个导出函数，在开启 `-Wl,-dead_strip` / Fat LTO 静态链接时存在被链接器裁掉的风险。
  2. **模糊/马赛克画笔脏区夹紧不一致留残影**：[`annotate/raster.rs`](../crates/riftshot-core/src/annotate/raster.rs#L193-L212) 将 `block_size` 强制 `.max(8)`、`blur_radius` 强制 `.clamp(8, 64)`，但 [`annotate/composite.rs`](../crates/riftshot-core/src/annotate/composite.rs#L278-L318) 的 `annotation_bounds` 却按未夹紧的原始值（如 JSON/CLI 传入的 `2..7`）计算脏矩形！导致移动或删除该涂抹时局部重绘框偏小，画布边缘残留未擦净的马赛克/模糊脏像素。
  3. **多 `Spotlight` 聚光灯 Z 序错乱与 `alpha=0` 失效**：[`annotate/raster_veil.rs`](../crates/riftshot-core/src/annotate/raster_veil.rs#L57-L142) 将所有 `Spotlight` 合并到**最后一个**聚光灯的层级统一盖黑纱，且直接取 `regions.last()` 的 `veil_color`：若用户在 `Spotlight 1` 上画了红色箭头提示，之后在别处补画了 `Spotlight 2`，原先画在 `Spotlight 1` 之上的红色箭头会被后移的黑纱一并压暗！且若最后一个聚光灯 `veil_color.a == 0`，前面所有正常聚光灯全部失效。
  4. **`Callout` 气泡尾巴无法点击选中**：[`annotate/hit_test.rs`](../crates/riftshot-core/src/annotate/hit_test.rs#L341-L344) 写成了 `polyline_distance(&[*tail_tip, *tail_tip], px, py) <= tol + 6.0`（退化为仅测尾尖单个点），点击长尾巴三角形躯干完全无法选中该气泡。
  5. **`resize_bilinear` 单轴缩放失真与 `..=` 多算 1 像素偏移**：[`image_buf/mod.rs`](../crates/riftshot-core/src/image_buf/mod.rs#L638-L680) 用 `scale_x > 1.0 || scale_y > 1.0` 决定双轴同时走无权重整数盒式平均（一轴放大一轴缩小时放大轴出现严重锯齿），且 `end = ((dy + 1) * scale_y).ceil() as u32` 搭配闭区间 `for sy in src_y0..=src_y1` 使整 2 倍缩小多采样了下一格的首像素（采样了 `3×3` 而非 `2×2`），造成半像素右下偏移和模糊！
  6. **拼接与滚动去重契约不一致**：[`ffi/stitch_settings.rs:106`](../crates/riftshot-core/src/ffi/stitch_settings.rs#L106) 的 `riftshot_stitch_encoded` 调了 `stitch_images` 而非 `stitch_owned_images` 导致静默忽略 `overlap_mode == Auto`；`stitch.rs:492` 在 `Horizontal` 横向拼接时误跑纵向行重叠裁切；[`scroll_capture.rs:167-178`](../crates/riftshot-core/src/scroll_capture.rs#L167-L178) 在判断 `if new_rows == 0` 前提前执行 `trim_tail_rows` 破坏了已存条带。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2** 统一加固 `riftshot-core`。

#### 3. 对应修复步骤
1. **`ffi/mod.rs`**：将 `extra` 数组长度扩为 `37`，补入 `riftshot_beautify_rgba`、`riftshot_beautify_defaults_json`、`riftshot_beautify_backdrop_json`，并在测试中断言数组总元素数等于 `riftshot_core.h` 声明的导出符号数（`64`）。
2. **`annotate/composite.rs` & `geometry.rs`**：提取共享常量函数 `effective_blur_radius(r: u32) -> u32 { r.clamp(8, 64) }` 与 `effective_mosaic_block(b: u32) -> u32 { b.max(8) }`，在 `raster.rs`、`composite::annotation_bounds` 与 `geometry::bounding_box` 三处统一调用。
3. **`annotate/raster_veil.rs`**：聚光灯遮罩定位在**第一个**（或按连续组）聚光灯底图层级并取最大非零 `veil_color.a`，确保所有后画在聚光灯之上的前景箭头/文字即使后续新增第 2 个聚光灯也永远保持高亮清晰不发暗。
4. **`annotate/hit_test.rs`**：在 `Callout` 分支复用 `callout::compute_callout_tail_base` 算出尾巴三角形三顶点 `(b0, b1, *tail_tip)`，增加点在三角形内或距三边 `<= tol` 的几何命中判定。
5. **`image_buf/mod.rs`**：将 `resize_bilinear` 升级为可分离双轴核（或修正盒式下采样为精确面积权重覆盖积分 `[dy * scale_y, (dy + 1) * scale_y)` 半开区间 `src_y0..src_y1_exclusive`，单轴放大时在该轴保持线性插值）。
6. **`stitch` & `scroll_capture`**：`stitch_owned_images` 仅在 `config.direction == StitchDirection::Vertical && config.overlap_mode == OverlapMode::Auto` 时执行纵向重叠去重；`riftshot_stitch_encoded` 统一改调 `stitch_owned_images`；`scroll_capture.rs` 将 `if new_rows == 0 { return ScrollFrameStatus::Duplicate; }` 移至 `self.trim_tail_rows(...)` **之前**。

#### 4. 修复说明（技术原理与架构取舍）
- 这 6 项均属于纯函数内核层边界条件收口，单点改动均不超过 25 行代码，无新外部依赖，修复后可显著提升核心库在极端图像比例、多聚光灯教学图和长图拼接场景下的数学严谨性。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] 为上述 6 个子项各补齐 1 个回归单元测试（① `ensure_ffi_symbols_linked` 64 符号核验；② `block_size = 3` 涂抹删除后像素 100% 还原底图；③ `Spotlight1 -> RedArrow -> Spotlight2` 红色箭头像素保持 `(255, 0, 0)` 不被压暗；④ 点击 `Callout` 尾巴质心命中返回 `Some(id)`；⑤ `4×4` 棋盘格 2x 缩小到 `2×2` 无跨格串色偏移；⑥ `riftshot_stitch_encoded` 开启 `Auto` 重叠正确去重）。

---

### <a id="func-14"></a>【FUNC-14】[P2] 双端设置草稿状态污染、Windows 另存为忽略 JPEG/WebP 过滤器后缀、以及多窗口缺失 `WM_CAPTURECHANGED` 与焦点归还

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/dialogs/settings_win.rs`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs#L538-L563)、[`#L772-L780`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs#L772-L780)、[`#L856-L885`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs#L856-L885)
  - [`crates/riftshot-win-shell/src/screen/dialogs.rs`](../crates/riftshot-win-shell/src/screen/dialogs.rs#L288-L324)
  - [`crates/riftshot-win-shell/src/editor/inline_text.rs`](../crates/riftshot-win-shell/src/editor/inline_text.rs#L402-L481)、[`editor/win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs)、[`overlay/win32.rs`](../crates/riftshot-win-shell/src/overlay/win32.rs)、[`stitcher/win32.rs`](../crates/riftshot-win-shell/src/stitcher/win32.rs)
  - [`macos/RiftShotMac/SettingsWindow.swift`](../macos/RiftShotMac/SettingsWindow.swift#L475-L485) 与 [`#L720-L725`](../macos/RiftShotMac/SettingsWindow.swift#L720-L725)
- **根因分析**：
  1. **Windows 设置页取消不回滚语言 & 注册表写入早于校验**：选择语言下拉框时立即调用了全局 `switch_language`，但点 `Cancel` / 按 `Esc` / 关窗时未恢复 `current_settings().language`；点 `Save` 时先写 `HKCU\...\Run` 注册表再调 `apply_and_save_settings(draft)`，若保存目录或文件名模板非法报错，注册表已被错误改写！且重开设置窗时残留上次的 `scroll_y` 与 `hovered/pressed`，打开时还直接读缓存 `draft.launch_at_login` 而未与真实注册表 `autostart::is_enabled()` 对齐。
  2. **macOS 设置页点击胶囊冲掉输入框草稿**：用户在 `saveDirInput` 或 `templateInput` 修改了文字后去点下方的画质/延时胶囊，`saveDirInput` 失焦使 `currentEditor() == nil`，紧接着 `refreshLabelsOnly()`（第 `720-725` 行）把旧的 `draftSnapshot.settings.save_directory` 重新写回输入框，用户刚敲的路径瞬间被清空还原！且 `chooseSaveDirectory` 在路径为空时传入 `URL(fileURLWithPath: "")` 指向错误工作目录。
  3. **Windows「另存为」选 JPEG / WebP 仍存成 PNG**：`screen/dialogs.rs:288` 硬设了 `ofn.lpstrDefExt = png_ext.as_ptr()`。用户在保存对话框将格式过滤器切到 `JPEG (*.jpg)` 或 `WebP (*.webp)` 并输入不含后缀的文件名 `demo` 点保存时，Win32 `GetSaveFileNameW` 自动拼上 `.png` 得到 `demo.png`，导致后续 `ImageFormat::from_path` 识别为 PNG 格式编码落盘！
  4. **Win32 鼠标捕获与键盘焦点泄漏**：`editor/win32_canvas.rs`、`overlay/win32.rs`、`stitcher/win32.rs` 调用 `SetCapture(hwnd)` 后均未处理 `WM_CAPTURECHANGED`（拖拽中途若弹系统通知、`Alt+Tab` 切窗，内部拖拽状态永久卡死），`modern_ui/win32.rs:775` 下拉浮层未校验 `WM_LBUTTONDOWN` 即在任意 `WM_LBUTTONUP` 误触发选中；且 `inline_text.rs` 按 `Ctrl+Enter`/`Esc` 销毁子 `EDIT` 后未调 `SetFocus(canvas_hwnd)`，导致单键工具快捷键（`1`~`9`, `T`, `R`, `F`）全部失灵。

#### 2. 详细修复计划
- **优先级与排期**：**P2**，纳入 **Phase 4** 系统稳定性收口。

#### 3. 对应修复步骤
1. **双端设置页事务一致性**：
   - Windows：在 `show_settings_window` 打开时重置 `scroll_y = 0`、`hovered = None`、`pressed = None`，同步 `draft.launch_at_login = crate::autostart::is_enabled().unwrap_or(draft.launch_at_login)`；点 `Cancel`/`Esc`/`WM_CLOSE` 时若 `active_language != current_settings().language` 则调用 `switch_language(&current_settings().language)` 回滚；在 `commit_settings_save` 中**先校验/保存 `apply_and_save_settings`（或预校验 `draft.validate()`），通过后再执行 `autostart::set_enabled`**。
   - macOS：在 `ApplePillInputView` 文本变更（`controlTextDidChange`）时实时同步更新 `draftSnapshot.settings.save_directory` 与 `filename_template`；`chooseSaveDirectory` 在路径为空时默认定位到系统 `Pictures` 目录。
2. **修复 Windows `save_image_dialog` 格式后缀解析**（`screen/dialogs.rs`）：
   - 将 `ofn.lpstrDefExt` 设为 `ptr::null()`，在 `GetSaveFileNameW` 返回后检查用户输入的原始路径是否自带已知图片后缀（`.png`/`.jpg`/`.jpeg`/`.webp`）；若无后缀，严格依据 `ofn.nFilterIndex`（`1 -> .png`、`2 -> .jpg`、`3 -> .webp`）补齐扩展名并以对应格式编码。
3. **补齐 Win32 `WM_CAPTURECHANGED` 与 `SetFocus(canvas_hwnd)`**：
   - 在 `win32_canvas.rs`、`overlay/win32.rs`、`stitcher/win32.rs` 补齐 `WM_CAPTURECHANGED` 分支，安全清理拖拽/缩放/框选/平移标志位并闭合未完结的 `end_gesture()`。
   - 在 `inline_text.rs` 的 `finish()` 销毁编辑框后立即调用 `SetFocus(canvas_hwnd)`；在 `modern_ui/win32.rs` 下拉弹窗记录 `pressed_idx` 后仅在配对的 `WM_LBUTTONUP` 提交选择。

#### 4. 修复说明（技术原理与架构取舍）
- Win32 `GetSaveFileNameW` 的 `lpstrDefExt` 是上世纪单格式对话框时代的遗留字段，多格式过滤器对话框必须将 `lpstrDefExt` 置空并由应用层根据 `nFilterIndex` 决定默认扩展名，才能保证所选即所得。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] Windows「另存为」选择 `JPEG (*.jpg)` 输入 `test_shot` 回车，确认生成文件为 `test_shot.jpg` 且文件魔数为 `FF D8 FF` 真 JPEG。
  - [ ] Windows 设置页切换语言后按 `Esc` 取消，确认托盘与已开窗口立即恢复原语言；输入非法文件名模板同时勾选开机自启点保存，确认报错拦截且注册表未被提前写入。
  - [ ] Windows 内联输入文字按 `Ctrl+Enter` 提交后不点鼠标直接按 `1` / `2` / `R`，确认快捷键立即响应；macOS 设置页敲入保存目录后点击画质胶囊，目录文本不丢失。

---

### <a id="func-15"></a>【FUNC-15】[P2] CLI 参数损坏与能力缺失、历史文件 TOCTOU 权限窗口、以及 macOS 每次截图误触发全局热键重绑

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot/src/cli.rs`](../crates/riftshot/src/cli.rs#L142-L221)、[`#L369-L404`](../crates/riftshot/src/cli.rs#L369-L404)、[`#L627-L630`](../crates/riftshot/src/cli.rs#L627-L630)
  - [`crates/riftshot-core/src/history.rs`](../crates/riftshot-core/src/history.rs#L125-L131)
  - [`crates/riftshot-core/src/save_name.rs`](../crates/riftshot-core/src/save_name.rs#L163-L200)
  - [`crates/riftshot-core/src/settings/mod.rs`](../crates/riftshot-core/src/settings/mod.rs#L871-L884)
  - [`crates/riftshot-core/src/update/mod.rs`](../crates/riftshot-core/src/update/mod.rs#L511-L516)
  - [`macos/RiftShotMac/AppDelegateCapture.swift`](../macos/RiftShotMac/AppDelegateCapture.swift#L170-L178)
- **根因分析**：
  1. **CLI `beautify --shadow` 参数死锁 & 选项残缺**：`cli.rs:159-160` 写了 `#[arg(long, default_value_t = true)] shadow: bool;`。在 `clap v4` 中，`bool` 默认动作是无参 `ArgAction::SetTrue`，当默认值已经是 `true` 时，用户无论传 `--shadow false` 还是不传都无法将其置为 `false`！此外 `beautify` 缺少 `--backdrop`（无法选纯白/深色背景），所有导出命令硬编码 `OutputQuality::Original`（无法在 CLI 触发 256 色 `PNG8` 压缩），`settings` 子命令缺少 `--set-history-enabled`、`--set-history-limit`、`--set-launch-at-login`。
  2. **文件持久化竞态与残余空文件**：
     - `history.rs:125-131` 先调 `!path.exists()` 再调 `fs::write(&path, &bytes)` 最后才 `restrict_file(&path)`：既存在同秒并发覆写 TOCTOU，又使隐私截图在落盘瞬间以默认 umask（`0644` 全机可读）裸露！
     - `save_name.rs:163-200` 在 `create_new(true)` 创建文件后若 `write_all` 失败（如磁盘满），未删除已创建的 0 字节损坏 `.png` 文件；且 `{index}` 模板冲突时拼成了 `Shot-2-1.png` 而非递增序号 `Shot-3.png`。
     - `settings/mod.rs:871` 使用固定临时名 `settings.json.tmp` 存在多线程写冲突；`update/mod.rs:511` 校验 URL 时 `trim()` 了空白但保存进 `UpdateAsset.download_url` 时未 `trim()`。
  3. **macOS 每次截图全量注销重绑热键与重算拼接**：`AppDelegateCapture.swift:170-178` 的 `persistLastRegion` 每次截图完成都调用 `saveAndApply(settings:)`，无差别广播 `.riftShotSettingsChanged`，导致每次截完一张图都会把全系统 7 个 Carbon 全局热键全部注销再重注册一遍，还触发后台 `StitchWindowController` 把整个拼接队列重新渲染一遍！

#### 2. 详细修复计划
- **优先级与排期**：**P2**，纳入 **Phase 4**。

#### 3. 对应修复步骤
1. **CLI 补齐与修复**（`crates/riftshot/src/cli.rs`）：
   - 将 `shadow` 改为 `#[arg(long, default_value_t = true, action = clap::ArgAction::Set)] shadow: bool`（或提供 `--no-shadow`），并为 `Beautify` 增加 `--backdrop <parchment|white|dark|#RRGGBB>`。
   - 为 `Crop` / `Annotate` / `Stitch` / `Beautify` / `Convert` 增加 `--png-compressed`（启用 `OutputQuality::Compressed` PNG8 量化），为 `Settings` 增加 `--set-history-enabled <bool>`、`--set-history-limit <0..100>`；当 `Stitch --direction horizontal --auto-overlap` 同时传入时打印明确提示或返回参数错误而非静默吞掉。
2. **原子安全落盘**（`history.rs`、`save_name.rs`、`settings/mod.rs`、`update/mod.rs`）：
   - `history.rs`：Unix 下使用 `OpenOptions::new().write(true).create_new(true).mode(0o600)` 一步创建私有文件，遇到 `AlreadyExists` 自动递增后缀重试，彻底消除 `0644` 窗口与覆写竞态。
   - `save_name.rs`：`write_all` 失败时立即 `let _ = fs::remove_file(&candidate);` 清理 0 字节残骸；含 `{index}` 模板遇到 `AlreadyExists` 时递增 `index` 重渲染文件名。
   - `settings/mod.rs`：使用同目录下的 `tempfile::NamedTempFile::new_in(parent)` + `persist(path)` 替代固定 `.json.tmp`；`update/mod.rs` 存储 `download_url.trim().to_string()`。
3. **macOS 轻量保存 `last_region`**：在 `AppStateManager` 新增 `persistLastRegionSilently(_ region: LogicalRectDTO)`，仅更新内存 `snapshot.settings.last_region` 并落盘 JSON，**不广播 `.riftShotSettingsChanged`**，避免无谓的热键闪断与拼接重算。

#### 4. 修复说明（技术原理与架构取舍）
- 工作区已依赖 `tempfile = "3"`，`NamedTempFile::new_in` 在同一文件系统内天然设置 `0600` 权限并提供原子 `persist()` 重命名，比手写 `.tmp` 更短、更安全且完全跨平台。

#### 5. 修复完成后的验收计划
- **自动化测试**：
  - [ ] 在 `crates/riftshot/tests/cli_settings_about.rs` 新增 CLI 集成测试：验证 `RiftShot beautify --shadow false --backdrop dark`、`RiftShot convert --png-compressed` 及 `RiftShot settings --set-history-enabled true --set-history-limit 30` 全链路执行成功。
  - [ ] Unix 权限测试断言 `record_history` 创建瞬间即为 `0o600`。

---

## 2. 第二部分：UI 与视觉渲染 Bug 详单与修复验收方案（`UI-01` ～ `UI-10`）

---

### <a id="ui-01"></a>【UI-01】[P0] Windows 编辑器美化抽屉坐标二次扣减导致被 `canvas_hwnd` 100% 遮挡不可见、底栏畸形膨胀至 `186px`，且抽屉内文字重叠、蓝底黑字、压盖下拉箭头

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/win32_geom.rs`](../crates/riftshot-win-shell/src/editor/win32_geom.rs#L150-L163)、[`#L392-L406`](../crates/riftshot-win-shell/src/editor/win32_geom.rs#L392-L406)、[`#L535-L621`](../crates/riftshot-win-shell/src/editor/win32_geom.rs#L535-L621)
  - [`crates/riftshot-win-shell/src/editor/win32_paint.rs`](../crates/riftshot-win-shell/src/editor/win32_paint.rs#L307-L350) 与 [`#L542-L638`](../crates/riftshot-win-shell/src/editor/win32_paint.rs#L542-L638)
- **根因分析**：
  1. **纵向坐标二次扣减导致抽屉完全藏在画布子窗口底下**：在 `win32_geom.rs:392-403` 中：
     ```rust
     let bottom_h = scale_for_dpi(54, dpi);
     let drawer_h = scale_for_dpi(132, dpi);
     let reserve = if beautify_open { drawer_h } else { 0 };
     let canvas_h = (ch - needed_top_h - bottom_h - reserve).max(1);
     let canvas = UiRect::new(0, needed_top_h, cw, canvas_h);
     let bottom_bar = UiRect::new(0, needed_top_h + canvas_h, cw, (ch - needed_top_h - canvas_h).max(0));
     ```
     假设 `ch = 800, needed_top_h = 150`：当 `beautify_open == true` 时，`canvas_h = 464`，`canvas` 占据 `y = 150..614`；`bottom_bar.y` 被设成 `needed_top_h + canvas_h = 614`，高度变成 `186px (54 + 132)`，所有底栏按钮悬浮在 `186px` 空旷大灰条正中央！更致命的是第 `536-538` 行：
     ```rust
     let beautify_drawer = UiRect::new(0, bottom_bar.y - drawer_h, cw, drawer_h);
     ```
     `bottom_bar.y - drawer_h = 614 - 132 = 482`，即 `y = 482..614`——**100% 落在 `canvas_hwnd`（`y = 150..614`）内部**！由于父窗口带 `WS_CLIPCHILDREN`，`canvas_hwnd` 子窗口把整个美化抽屉严严实实盖在底下，**Windows 用户点击「美化」按钮后只看到底栏莫名变粗，美化抽屉完全看不见也点不到**！
  2. **抽屉内部四大绘制与命中重叠 Bug**：
     - **标题与开关按钮重叠**：`win32_geom.rs:559-564` 将 `enable_rc` 放在 `(10, drawer.y + 10, w, 24)`，而 `win32_paint.rs:550-561` 又在 `(10, drawer.y + 4, 140, 18)` 画了标题 `"Beautify"`，文字直接叠压在开关按钮上半截！
     - **`#0066cc` 蓝底画 `#1d1d1f` 黑字违反 `DESIGN.md`**：`win32_paint.rs:307` 的 `let _beautify_enable_fg = surf.draw_button(...)` 故意用下划线丢弃了激活态返回的白色前景 `DesignTokens::ON_PRIMARY`，然后在第 `567` 行硬传 `DesignTokens::INK`（近黑字），导致开启美化时蓝底黑字极度模糊难辨！
     - **下拉胶囊文字压盖右侧箭头**：第 `337`、`343` 行同样丢弃了 `draw_dropdown_chip` 返回的扣除箭头区后的左文本矩形 `_backdrop_chip` / `_aspect_chip`，在第 `624-637` 行对整颗胶囊调 `draw_centered_label`，导致文字直接撞上右侧下拉 `⌄` 箭头！且 `backdrop_w` 仅按 `"Parchment"` 一个词条宽度估算，切到更长译文即截断。
     - **步进器点击区与视觉线不符**：`modern_ui/chips.rs:129` 绘制左右 `−`/`+` 按钮宽度为 `24px`，但 `win32_geom.rs:151-162` 按 `width / 3 (40px)` 切分且把中间数值显示区全部判给了 `Plus`（点中间数值误触发加号）。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 1** 首要 UI 修复。

#### 3. 对应修复步骤
1. **修正三段式垂直布局几何**（`win32_geom.rs:392-406, 535-545`）：
   - 紧凑化双行抽屉高度 `let drawer_h = scale_for_dpi(78, dpi);`（无需预留重复标题行与 `58px` 死白边）。
   - 严格自上而下排布：
     - `canvas = UiRect::new(0, needed_top_h, cw, canvas_h)`；
     - `beautify_drawer = if beautify_open { UiRect::new(0, canvas.bottom(), cw, drawer_h) } else { UiRect::default() }`；
     - `bottom_bar = UiRect::new(0, ch - bottom_h, cw, bottom_h)`（底栏永远固定 `54px` 贴底！）。
2. **修复抽屉内绘制令牌与对齐**（`win32_paint.rs` & `win32_geom.rs`）：
   - 删除压盖开关按钮的冗余 `draw_left_label(..., wtr("editor.beautify.title"), ...)`。
   - 保留并使用 `beautify_enable_fg`、`beautify_shadow_fg` 绘制开关文字（激活态蓝底配纯白字 `#ffffff`）；保留并使用 `backdrop_txt_rc`、`aspect_txt_rc` 调用 `draw_left_label`（与顶部样式栏下拉芯片 100% 统一）；`backdrop_w` 与 `aspect_w` 取各自全部枚举译文的最大 `estimate_pill_width_96` + `chev_w`。
   - 步进器命中测试改为：左侧 `btn_w = rect.height.clamp(24, rect.width / 3)` 命中 `Minus`，右侧 `rect.right() - btn_w` 命中 `Plus`，中间数值区点击不误触。

#### 4. 修复说明（技术原理与架构取舍）
- `top_bar` → `canvas_hwnd` → `beautify_drawer`（仅打开时占 `78px`）→ `bottom_bar`（恒定 `54px`）构成无重叠分区划分（Partition），既彻底消灭 `WS_CLIPCHILDREN` 子窗口遮挡，又严格遵守 `DESIGN.md` 色彩对比度与组件间距语法。

#### 5. 修复完成后的验收计划
- **手工与多 DPI 验收**：
  - [ ] 在 `100%`、`150%`、`200%` DPI 与四语（`en`/`zh-CN`/`zh-TW`/`ja`）下打开 Windows 编辑器点击「美化」：确认抽屉清晰出现在画布与底栏之间、画布自动收缩不遮挡、底栏保持 `54px` 标准高度、激活态按钮为蓝底白字、下拉框文字不压箭头、点击步进器中间数字不误跳变。

---

### <a id="ui-02"></a>【UI-02】[P0] 双端 Settings 快捷键卡片崩溃与滚动穿透：Win 14 项快捷键硬塞进 `2+7` 行卡片致后 5 项悬空溢出滚不到、点击底栏 `Save` 穿透误触隐藏胶囊、`EDIT` 浮穿顶底栏、触控板滑不动；Mac 漏掉 5 个全局快捷键且小屏溢出

#### 1. 问题描述与根因定位
- **涉及文件**：
  - Windows：[`crates/riftshot-win-shell/src/dialogs/settings_paint.rs`](../crates/riftshot-win-shell/src/dialogs/settings_paint.rs#L222-L351)、[`dialogs/settings_win.rs`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs#L376-L415) 与 [`#L604-L625`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs#L604-L625)
  - macOS：[`macos/RiftShotMac/SettingsWindow.swift`](../macos/RiftShotMac/SettingsWindow.swift#L16-L26) 与 [`#L91-L96`](../macos/RiftShotMac/SettingsWindow.swift#L91-L96)
- **根因分析**：
  1. **Windows 快捷键卡片行数硬编码滞后导致严重破版**：`ShortcutAction::all()` 已扩展至 **14 项**（前 **7 项**为全局快捷键，后 **7 项**为编辑器/遮罩快捷键）。但 `settings_paint.rs:231-251` 仍写死 `glob_card` 高度为 **`2 行`**、`ed_card` 高度为 **`7 行`**，且用 `if idx < 2` 分组！结果：
     - `RepeatLastRegion`、`WindowPick`、`ScrollCapture`、`QuickPin`、`PasteClipboardPin` 这 5 个全局快捷键被错误归入「编辑器与选区快捷键」卡片；
     - `ed_card` 塞入了 `12` 行却只画了 `7` 行高的白底圆角框和分隔线，最后 5 项（`EditorCopy`、`EditorSave`、`EditorSendToStitch`、`EditorDelete`、`OverlayCopyColor`）**直接悬空画在卡片下方裸背景上、与 `err_banner_rc` 重叠，且因 `scroll_max = ed_card.bottom() - footer_bar_rc.y` 未计入溢出区，永远无法滚动看到或点击**！
  2. **Windows 固定顶栏/底栏点击穿透 Bug**：`hit_test_settings`（`settings_win.rs:376-415`）既未过滤滚动视口范围 `[viewport_top, footer_bar_rc.y)`，又把 `shortcut_rects` 放在 `reset_rect`/`cancel_rect`/`save_rect` **之前**检测！当页面滚动使某个快捷键胶囊正好滚到底栏 `Save` 按钮背后时，用户点击可见的 `Save` 按钮会直接命中背后的隐藏快捷键胶囊进入「请按下快捷键...」录制态，根本点不到保存！
  3. **原生 `EDIT` 子窗口浮穿顶底栏 + `WM_PAINT` 内调 `MoveWindow`**：`settings_paint.rs:321,337` 仅在 `dir_inner` **完全**滚出视口时才移走 `EDIT`，半滚入顶栏或底栏时 Win32 子窗口直接盖在固定白底标题栏/底栏上面；且在 `WM_PAINT` 中调用 `MoveWindow(..., 1)` 会重入触发脏区刷新。
  4. **精确触控板完全滑不动 + 最小高度锁死 `894px` 溢出笔记本屏幕**：`WM_MOUSEWHEEL`（`settings_win.rs:606`）使用整数除法 `(delta / 120) * 60`，现代 Windows 精确触控板每次上报 `delta = 15~30`，`15 / 120 == 0`，触控板双指滑动 **100% 无响应**！同时 `WM_GETMINMAXINFO` 锁死最小高度 `scale_for_dpi(894, dpi)`（`1080p @ 150%` 屏物理高仅 `1080px`，窗口最小高达 `1341px`，底栏保存按钮永远掉在任务栏下方屏幕外！）。
  5. **macOS 设置页缺失 5 个全局快捷键 + 窗口不可缩放溢出小屏**：`SettingsWindow.swift:16-26` 只写了 9 行（漏掉 `repeat_last_region`、`window_pick`、`scroll_capture`、`quick_pin`、`paste_clipboard_pin`），且窗口 `styleMask` 无 `.resizable`、固定高 `794pt`（含标题栏 `822pt`），在 13 寸 MacBook Air（可视高度 `~760pt`）上溢出屏幕。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 1**。

#### 3. 对应修复步骤
1. **动态化双端 14 项快捷键分组**：
   - 在 `riftshot-core::settings::ShortcutAction` 提供 `pub const fn is_global(self) -> bool`（或直接分别遍历 `ShortcutAction::globals()` 7 项与非全局 7 项）。
   - Windows `settings_paint.rs`：`glob_rows = ShortcutAction::globals().len() as i32`（`7` 行），`ed_rows = (SETTINGS_SHORTCUT_ROWS.len() - 7) as i32`（`7` 行），动态计算 `glob_card`、`ed_card` 高度与分隔线循环 `1..glob_rows` / `1..ed_rows`；将 `scroll_max` 计算终点修正为 `(content_bottom + scale_for_dpi(16, dpi) - footer_bar_rc.y).max(0)`（当 `error_msg.is_some()` 时 `content_bottom = err_banner_rc.bottom()`，否则 `ed_card.bottom()`），并在右侧绘制 `4px` 半透明胶囊滚动条指示器。
   - macOS `SettingsWindow.swift`：补齐全部 7 个全局快捷键 `ShortcutRowSpec`（复用四语 `i18n` 已有的词条，对缺失标签补齐四语 JSON）。
2. **修复 Windows 视口点击裁剪、子 `EDIT` 裁剪与触控板平滑滚动**：
   - 在 `hit_test_settings` 中：**第一步先检测固定底栏 `reset_rect`、`cancel_rect`、`save_rect`**；若 `my < viewport_top || my >= footer_bar_rc.y` 直接返回 `None`，随后才检测滚动区内的卡片胶囊，彻底杜绝底栏/顶栏点击穿透！
   - 将 `MoveWindow(dir_edit / template_edit)` 从 `WM_PAINT` 抽离到独立的 `reposition_settings_edits(s)`（在 `WM_SIZE` 与 `WM_MOUSEWHEEL` 中调用），并为子 `EDIT` 动态应用 `SetWindowRgn` 将超出 `[viewport_top, footer_bar_rc.y]` 的部分精确裁剪（半滚入顶/底栏时平滑截断，绝不浮穿顶/底栏！）。
   - 在 `SettingsWindowState` 增加 `wheel_accum: i32` 余数累加器：`let px = -(i32::from(delta) * scale_for_dpi(48, dpi)) / 120;`（或累加 `delta` 按像素平滑换算），使高精度触控板拥有丝滑像素级滚动。
3. **降低双端设置窗最小高度适配所有笔记本屏幕**：
   - Windows `WM_GETMINMAXINFO` 最小高度降至 `scale_for_dpi(480, dpi)`，初始高度设为 `scale_for_dpi(760, dpi).min(monitor_work_h - scale_for_dpi(48, dpi))`。
   - macOS `SettingsWindow.swift` 增加 `.resizable` 样式掩码，`minSize = NSSize(width: 580, height: 480)`，初始高度取 `min(760, visibleFrame.height - 60)`。

#### 4. 修复说明（技术原理与架构取舍）
- 由 `ShortcutAction::globals()` 单一事实源驱动卡片行数，未来再增删快捷键永远不会出现数组越界出框；`SetWindowRgn` 是 Win32 混合自绘固定顶栏与原生 `EDIT` 子控件时零闪烁裁剪的标准工程模式。

#### 5. 修复完成后的验收计划
- **双端验收**：
  - [ ] 打开 Windows 与 macOS 设置窗口：确认「全局快捷键」卡片完整显示 7 项、「编辑器与选区快捷键」卡片完整显示 7 项，全部框在白色圆角卡片内且带行分隔线。
  - [ ] 将设置窗缩矮至 `500px` 高，用鼠标滚轮和笔记本触控板上下滚动：确认 `EDIT` 输入框滚过顶栏/底栏边缘时被整齐裁剪不外溢；滚到底部点击 `Save`/`Cancel` 100% 触发保存/取消而非误触背后快捷键胶囊；触发快捷键冲突报错时可滚到底完整看清深色错误横幅。

---

### <a id="ui-03"></a>【UI-03】[P0] Windows 设置面板「开机自动启动」胶囊渲染空字符串 `""`，界面呈现为空白无字椭圆框

#### 1. 问题描述与根因定位
- **涉及文件**：[`crates/riftshot-win-shell/src/dialogs/settings_paint.rs`](../crates/riftshot-win-shell/src/dialogs/settings_paint.rs#L215-L220)、[`#L490-L497`](../crates/riftshot-win-shell/src/dialogs/settings_paint.rs#L490-L497)、[`#L707`](../crates/riftshot-win-shell/src/dialogs/settings_paint.rs#L707)。
- **根因分析**：
  `settings_paint.rs:490-497` 在「开机自动启动」右侧画了一颗 `220×28px` 的 `ButtonVisualStyle::OptionChip { selected: s.draft.launch_at_login }`（白底细灰边椭圆胶囊），紧接着在第 `707` 行调用了：
  `draw_centered_label(dc, launch_rect, "", s.caption_font, launch_fg);`
  **文本参数直接传了空字符串 `""`！** 由于它紧挨在「保存目录」和「文件名模板」两个 `220×28px` 白底椭圆输入框正下方，未开启时看起来完全就像**第三个空白坏掉的文本输入框**，开启时也只是边框变蓝、内部依旧空无一字，用户完全无法理解该控件的当前状态和交互方式。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 1**。
- **修复策略**：与上方「复制偏好质量 / 保存偏好质量」两行保持 100% 一致的 `DESIGN.md` 双段式 `configurator-option-chip` 语法（左侧胶囊「关闭 / Off」，右侧胶囊「开启 / On」），让当前状态与点击切换一目了然。

#### 3. 对应修复步骤
1. 在四语 `resources/i18n/{en,zh-CN,zh-TW,ja}.json` 新增一对通用状态词条（例如 `"common.on": "On" / "开启" / "開啟" / "オン"` 与 `"common.off": "Off" / "关闭" / "關閉" / "オフ"`）。
2. 在 `settings_paint.rs` 与 `settings_win.rs` 将 `launch_at_login_rect` 拆为与画质行同宽对齐的左右双胶囊 `launch_off_rc` 与 `launch_on_rc`（或单颗胶囊内明确显示带选中态的本地化 `On / Off` 文本；双胶囊分段切换器与紧邻的画质行视觉节奏最为统一）。

#### 4. 修复说明（技术原理与架构取舍）
- 在 `DESIGN.md` 规范中，`OptionChip` 通过 `2px #0071e3` 边框标识选中项，必须配合非空文字标签或成对互斥选项才能传达布尔状态，双胶囊 `[ 关闭 ] [ 开启 ]` 零学习成本且完全复用现有 `seg_w` 布局代码。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] 打开 Windows（及同步补齐后的 macOS）设置页，四语切换下「开机自动启动」行的开启/关闭文字清晰居中显示、选中态高亮明确。

---

### <a id="ui-04"></a>【UI-04】[P0] macOS 编辑器美化抽屉被压在不透明 `scrollView` 下方 / 遮挡画布底部，且 6 行控件被硬锁在 `132pt` 高度内严重挤压截断

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L117-L119)
  - [`macos/RiftShotMac/EditorViewToolbar.swift`](../macos/RiftShotMac/EditorViewToolbar.swift#L234-L275)
  - [`macos/RiftShotMac/BeautifyPanel.swift`](../macos/RiftShotMac/BeautifyPanel.swift#L57-L62) 与 [`#L259-L290`](../macos/RiftShotMac/BeautifyPanel.swift#L259-L290)
- **根因分析**：
  1. **视图 Z 序颠倒 & 画布底边未避让抽屉**：`EditorViewToolbar.swift:238-243` 先执行 `root.addSubview(beautifyPanel)`，后执行 `root.addSubview(scrollView)`，且第 `257` 行将 `scrollView.bottomAnchor` 死绑在 `bottomTile.topAnchor` 上！由于 `scrollView` 开启了 `drawsBackground = true`（不透明 `#f5f5f7` 背景）且 Z 序高于 `beautifyPanel`，`beautifyPanel` 被压在 `scrollView` 底下（即便调整 Z 序浮在上面，也会直接盖住画布底部 `132pt` 内容与横向滚动条）！
  2. **6 行垂直堆栈塞进 `132pt` 触发 Auto Layout 挤压截断**：`BeautifyPanel.swift:283-288` 将 `enableRow`、`paddingRow`、`radiusRow`、`shadowRow`、`backdropRow`、`aspectRow` 排成 **6 行垂直 `NSStackView`**（自然所需高度 `6 × 28 + 5 × 8 + 22 = 230pt`），而 `EditorView.swift:118` 与 `EditorViewToolbar.swift:265` 却硬锁 `beautifyPanel.heightAnchor.constraint(equalToConstant: 132)`，直接截断/挤扁近 `100pt` 的控件！
  3. **同一行重复显示两遍相同文案**：`BeautifyPanel.swift:57-61, 265` 左边放了 `enableLabel`（显示 `"美化边框"`），右边又放了 `enableChip`（标题还是 `"美化边框"`）。

#### 2. 详细修复计划
- **优先级与排期**：**P0**，纳入 **Phase 1**。
- **修复策略**：将 `BeautifyPanelView` 重构为与 Windows 对齐的**紧凑双行横向流式工具条（高度 `78pt`）** + `1px #e0e0e0` 顶部细分隔线，并用动态切换的 Auto Layout 底部约束（关闭时 `scrollView.bottom == bottomTile.top`，展开时 `scrollView.bottom == beautifyPanel.top`）彻底消除遮挡与截断。

#### 3. 对应修复步骤
1. **重构 `BeautifyPanel.swift` 为紧凑双行布局**：
   - 删除冗余重复的 `enableLabel`；
   - **第 1 行**：`[美化边框(开关)]` · `内边距 [- 64 +]` · `圆角 [- 16 +]` · `[投影(开关)]`；
   - **第 2 行**：`背景:` `[羊皮纸渐变] [纯白] [深色]` · `比例:` `[原始] [16:9] [4:3] [1:1]`；
   - 移除死高度硬编码，由双行 `contentStack` 的固有内容高度（约 `76~80pt`）自然撑开 `beautifyPanel`，顶部添加 `AppleHairlineView(color: DesignColors.hairline)`。
2. **动态切换 `scrollView` 底部约束**（`EditorView.swift` & `EditorViewToolbar.swift`）：
   - 保存两条互斥约束 `scrollBottomToFooter` 与 `scrollBottomToDrawer`；在 `toggleBeautifyDrawer()` 中随 `beautifyPanel.isHidden` 切换激活状态，使画布视口与滚动条在抽屉展开时干净上收。

#### 4. 修复说明（技术原理与架构取舍）
- 6 行高表单占掉了小屏编辑器近 1/3 的宝贵画布高度，压缩为紧凑双行工具抽屉（`~78pt`）后，所有参数依然一屏直达（无需二次点开下拉菜单），同时多留出 `150pt` 的画布编辑视野。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] 在 macOS 编辑器点击底部「美化」按钮：抽屉在底栏上方平滑展开、画布与横向滚动条同步上移零遮挡、两行所有按钮与数值框完整清晰无截断、无 Auto Layout 控制台约束冲突告警。

---

### <a id="ui-05"></a>【UI-05】[P1] macOS 未保存确认弹窗引用不存在的 `"common.cancel"` 与 `"editor.btn.save"`，按钮直接裸露原始英文键名

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewTabs.swift`](../macos/RiftShotMac/EditorViewTabs.swift#L115-L120)
  - [`macos/RiftShotMac/EditorView.swift`](../macos/RiftShotMac/EditorView.swift#L269-L275)
  - [`resources/i18n/en.json`](../resources/i18n/en.json)（及 `zh-CN.json`、`zh-TW.json`、`ja.json`）
- **根因分析**：
  - `EditorViewTabs.swift:119` 调用 `L.tr("common.cancel")`；
  - `EditorView.swift:272` 调用 `L.tr("editor.btn.save")`；
  - 经全量 `i18n` 词典扫描，四语 JSON 中实际定义的键名为 `"editor.unsaved.save"`、`"editor.unsaved.discard"` 与 `"editor.unsaved.cancel"`，**根本不存在 `"common.cancel"` 和 `"editor.btn.save"`**！导致用户在中文/日文/英文下关闭含未保存标注的标签页或窗口时，系统弹窗按钮直接显示突兀的代码键名 `"common.cancel"` 和 `"editor.btn.save"`！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 1**（5 分钟速修，并补齐编译期/单测级 `L.tr` 词条存在性门禁防止复发）。

#### 3. 对应修复步骤
1. 在 `EditorView.swift:272-274` 统一改用 `L.tr("editor.unsaved.save")`、`L.tr("editor.unsaved.discard")`、`L.tr("editor.unsaved.cancel")`。
2. 在 `EditorViewTabs.swift:115-123` 将单标签关闭弹窗同步升级为相同的三按钮（`editor.unsaved.save` / `editor.unsaved.discard` / `editor.unsaved.cancel`），使关闭单个脏标签时也能一键保存而非只有「丢弃 / 取消」。
3. 在 `scripts/pre_commit_check.sh`（或 `riftshot-core` 集成测试）中增加一条静态扫描检查：提取 `macos/RiftShotMac/*.swift` 与 `crates/**/*.rs` 中所有字面量 `L.tr("...")` / `wtr("...")` 键名并与 `resources/i18n/en.json` 比对，发现不存在的键直接门禁报错。

#### 4. 修复说明（技术原理与架构取舍）
- Rust 侧虽然有编译期 `i18n` 目录生成，但运行时字符串键查找（尤其是 Swift 侧 `L.tr("...")`）不会触发编译器报错。将 `L.tr` / `wtr` 字面量键校验写入 `pre_commit_check.sh` 可在提交前 100% 杜绝漏键裸露。

#### 5. 修复完成后的验收计划
- **自动化与手工验收**：
  - [ ] 运行增强后的 `scripts/pre_commit_check.sh` 确认 Swift + Rust 全部 `i18n` 引用键缺失数为 `0`。
  - [ ] 在 `zh-CN` 与 `ja` 语言下关闭脏标签页与脏编辑器窗口，确认三个按钮分别准确显示「保存 / 不保存 / 取消」及对应日文。

---

### <a id="ui-06"></a>【UI-06】[P1] Windows 拼接器「透明背景」模式下预览图用 `SRCCOPY` 将全透明像素画成纯黑色遮死棋盘格

#### 1. 问题描述与根因定位
- **涉及文件**：[`crates/riftshot-win-shell/src/stitcher/win32_paint.rs`](../crates/riftshot-win-shell/src/stitcher/win32_paint.rs#L609-L645)。
- **根因分析**：
  当用户在拼接器将背景设为 `Transparent`（`background.a == 0`）且队列图片宽度不一产生透明留边或间距时，`win32_paint.rs:617` 先在预览区绘制了灰白相间的透明棋盘格 `draw_checkerboard`，但紧接着第 `630-644` 行却调用了 **`StretchDIBits(..., SRCCOPY)`**！
  Win32 GDI 的 `StretchDIBits(SRCCOPY)` 完全忽略 32bpp 位图的 Alpha 通道，把 RGBA `(0, 0, 0, 0)` 的透明留白像素当作**不透明纯黑 `RGB(0, 0, 0)`** 直接拷贝覆盖在目标 DC 上，把刚画好的透明棋盘格盖得一干二净，用户看到的透明背景全是一片漆黑！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。
- **修复策略**：在生成预览缓存或合成到 `OffscreenDib` 时执行真正的预乘 Alpha 混合（`AlphaBlend` with `AC_SRC_OVER | AC_SRC_ALPHA`，或直接在 CPU 端用 `AaSurface` 在棋盘格上进行 Alpha-Over 采样合成）。

#### 3. 对应修复步骤
1. 当 `rt.ctrl.config().background.a < 255` 时，在生成 `rt.preview_bgra`（或借助 `GdiAlphaBlend`）时将直通 RGBA 转为**预乘 BGRA（Premultiplied BGRA：`b = b * a / 255`）**；
2. 在 `win32_paint.rs:630`：若 `background.a == 255` 保持高速 `StretchDIBits(..., SRCCOPY)`；若 `background.a < 255`，将预乘 BGRA 选入临时内存兼容 DC 并调用 `windows_sys::Win32::Graphics::Gdi::GdiAlphaBlend`（`AC_SRC_OVER`, `SourceConstantAlpha = 255`, `AlphaFormat = AC_SRC_ALPHA`）叠加到已画好棋盘格的 `dc` 上（`gdi32.dll` 为 Windows 核心系统库，无需新增外部动态库依赖）。

#### 4. 修复说明（技术原理与架构取舍）
- `GdiAlphaBlend` 由 `gdi32.dll` 原生硬件加速支持，配合预乘 BGRA 缓存可在缩放与拖拽平移预览时以 60fps 呈现通透干净的透明棋盘格效果，与 macOS CoreGraphics 预览完全一致。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] 在 Windows 拼接器导入两张宽度不同的截图，背景切换为「透明（Transparent）」，设置 `Gap = 16px, Padding = 20px`，确认预览区留白与间距处清晰显示灰白透明棋盘格而非黑色块，且导出 PNG 保留真实透明通道。

---

### <a id="ui-07"></a>【UI-07】[P1] 双端 Pin 贴图视觉渲染缺陷：Win 阴影画在客户区外完全不可见、无双缓冲闪烁、标题栏锯齿严重；Mac 折叠圆胶囊残留直角黑框且透明度徽标被裁切

#### 1. 问题描述与根因定位
- **涉及文件**：
  - Windows：[`crates/riftshot-win-shell/src/pin/paint.rs`](../crates/riftshot-win-shell/src/pin/paint.rs#L80-L116) 与 [`#L301-L338`](../crates/riftshot-win-shell/src/pin/paint.rs#L301-L338)、[`pin/titlebar.rs`](../crates/riftshot-win-shell/src/pin/titlebar.rs#L321)、[`pin/titlebar_paint.rs`](../crates/riftshot-win-shell/src/pin/titlebar_paint.rs#L64)
  - macOS：[`macos/RiftShotMac/PinWindowFold.swift`](../macos/RiftShotMac/PinWindowFold.swift#L156-L163) 与 [`#L277-L329`](../macos/RiftShotMac/PinWindowFold.swift#L277-L329)、[`PinWindow.swift`](../macos/RiftShotMac/PinWindow.swift#L589-L609)
- **根因分析**：
  1. **Windows「贴图阴影」100% 不可见假实现**：`pin/paint.rs:333` 在 `BeginPaint(hwnd)` 返回的**窗口内部客户区 DC** 上调用 `Rectangle(hdc, -1, -1, w + 1, h + 1)`，且传给 `CreatePen` 的 `rgb_to_colorref` 丢弃了 `SHADOW_ALPHA`！客户区 DC 被系统严格裁剪在 `[0, 0, w, h)` 内，画在 `(-1, -1, w+1, h+1)` 的 `1px` 线框 **100% 落在裁剪区外，屏幕上连 1 个像素都画不出来**！导致右键菜单切换「阴影」毫无变化。
  2. **Windows 贴图无离屏双缓冲且悬浮标题栏锯齿严重**：`paint_pin` 直接往屏幕 `hdc` 顺序调 `StretchDIBits` → `paint_markup_preview` → `draw_stroked_rect` → `paint_badge`，拖拽画框和缩放时产生明显闪烁；且 `pin/titlebar.rs` 使用传统 GDI `CreateRoundRectRgn` + `RoundRect` 绘制悬浮操作条，圆角边缘呈阶梯状锯齿，违背 `DESIGN.md` 亚像素抗锯齿规范。
  3. **macOS 折叠圆胶囊四角刺出直角矩形黑框 + 透明度徽标被裁掉**：
     - `PinWindowFold.swift:158` 在 `contentView?.layer` 上设置了直角 `layer.borderWidth = 1`。当贴图按 `M` 折叠成圆头胶囊（`cornerRadius = height / 2`）时，`layer` 的 `cornerRadius` 仍为 `0`，导致圆润的胶囊外面套着一个刺眼的直角长方形黑框/蓝框！
     - `drawOpacityBadge`（第 `306` 行）把透明度百分比徽标放在 `y: pill.maxY + 2.0`——而 `pill` 已经是 `bounds.insetBy(0.5, 0.5)`，**`pill.maxY + 2.0` 完全在视图 `bounds` 外部**，被直接裁剪隐身！且未折叠展开态（`PinWindow.swift:589-609`）压根没调 `drawOpacityBadge`，导致 macOS 无论折叠还是展开调透明度都看不到任何百分比反馈！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。

#### 3. 对应修复步骤
1. **Windows 贴图原生 DWM 阴影与双缓冲升级**：
   - 删掉无效的 `paint_shadow` GDI 画框代码；改用 Windows 10/11 原生 DWM 窗口投影：在 `apply_pin_shadow(hwnd, enabled)` 中通过 `DwmSetWindowAttribute(hwnd, DWMWA_NCRENDERING_POLICY, &(if enabled { DWMNCRP_ENABLED } else { DWMNCRP_DISABLED }), 4)` 配合 `DwmExtendFrameIntoClientArea`（`MARGINS { 0, 0, 0, 1 }` 或 `DWMWA_WINDOW_CORNER_PREFERENCE`），由系统合成器在窗口外部渲染柔和真实的硬件阴影，开关即时生效！
   - 将 `paint_pin` 包裹进 `OffscreenDib` 离屏缓冲一次呈现，并将 `pin/titlebar_paint.rs` 迁移到 `AaSurface` SDF 抗锯齿渲染（使用 `WS_EX_LAYERED` `UpdateLayeredWindow` 实现边缘无锯齿圆角悬浮条）。
2. **macOS 折叠边框与透明度徽标修复**：
   - 在 `updateFocusBorder()`（`PinWindowFold.swift:156`）中：当 `isFolded == true` 时设置 `layer.borderWidth = 0`（改由 `drawFoldedCapsule` 内部的圆胶囊路径在聚焦时描 `1.5pt DesignColors.primary` 边，失焦描 `1pt hairline` 边）；展开态恢复 `layer.borderWidth = 1`。
   - 将 `drawOpacityBadge` 的 `y` 修正为胶囊内部垂直居中偏右 `pill.midY - badgeH * 0.5`；并在未折叠展开态的 `PinContentView.draw(_:)` 右上角 `(bounds.maxX - badgeW - 8, bounds.maxY - badgeH - 8)` 同样调用 `drawOpacityBadge`，让 `⌘+滚轮` 调透明度在所有状态下都有清晰即时的百分比胶囊提示。

#### 4. 修复说明（技术原理与架构取舍）
- 无边框 `WS_POPUP` 窗口无法向自身客户区外画像素，唯有委托 Windows DWM 窗口管理器合成外部阴影才是零额外窗口开销且不遮挡贴图边缘像素的正解。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] Windows：右键贴图切换「阴影」，确认窗口四周柔和投影即时出现与消失；在贴图上快速拖动标注箭头无闪烁；悬浮标题栏圆角平滑无锯齿。
  - [ ] macOS：按 `M` 折叠贴图，确认胶囊四周圆滑无直角矩形外框；在展开态和折叠态按住 `⌘` 滚动滚轮，右上角/胶囊右侧均清晰浮现 `85%` 透明度徽标并在 `0.6s` 后自动淡出。

---

### <a id="ui-08"></a>【UI-08】[P1] 双端弹窗与编辑器二级样式栏截断溢出：Win `confirm.rs` 单行截断且无悬停反馈、下拉菜单低估中文宽度；双端 `styleBar` 在窄窗口下右侧直接裁切出界

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/dialogs/confirm.rs`](../crates/riftshot-win-shell/src/dialogs/confirm.rs#L148-L149)、[`#L327-L348`](../crates/riftshot-win-shell/src/dialogs/confirm.rs#L327-L348)、[`#L446-L528`](../crates/riftshot-win-shell/src/dialogs/confirm.rs#L446-L528)
  - [`crates/riftshot-win-shell/src/dialogs/about.rs`](../crates/riftshot-win-shell/src/dialogs/about.rs#L483-L484)、[`dialogs/update_paint.rs`](../crates/riftshot-win-shell/src/dialogs/update_paint.rs#L283-L286)、[`modern_ui/win32.rs`](../crates/riftshot-win-shell/src/modern_ui/win32.rs#L536)
  - [`crates/riftshot-win-shell/src/editor/win32_geom.rs`](../crates/riftshot-win-shell/src/editor/win32_geom.rs#L342-L390)
  - [`macos/RiftShotMac/EditorViewToolbar.swift`](../macos/RiftShotMac/EditorViewToolbar.swift#L49-L65) 与 [`#L145-L172`](../macos/RiftShotMac/EditorViewToolbar.swift#L145-L172)
- **根因分析**：
  1. **Windows `confirm.rs` 说明文字被单行砍断 + 悬停死逻辑**：弹窗宽仅 `360px`（内宽 `320px`），`msg_rc` 高度写死为单行 `20px` 并调单行 `draw_left_label`，导致英文/日文未保存说明长句直接被腰斩为 `...`；底部三个按钮写死 `btn_w = 96px` 未按文字估算宽度；且 `WM_MOUSEMOVE` 更新了 `s.hovered` 并重绘，但 `WM_PAINT` 完全没读 `s.hovered`，也未处理 `WM_SETCURSOR` 切换手型光标！
  2. **Windows 下拉浮层与弹窗硬编码宽度截断多语言文本**：`modern_ui/win32.rs:536` 用 `44 + max_chars * 8` 计算下拉菜单宽度（按英文字符 `8px` 算，而中文/日文字符在 14px 字体下宽达 `14px`），纯中文选项极易右侧截断；`about.rs`（`update_w = 140`）、`update_paint.rs`（`check_w = 108`）、`capture_delay.rs:344`（漏乘 `scale_for_dpi`）均硬编码了窄像素宽度。
  3. **双端 Editor 二级样式栏（`styleBar`）不换行不滚动**：
     - Windows `win32_geom.rs:357-390` 把 6 颗样式控件当成总宽 `~626px` 的死整体，窗口窄于 `650px` 时右侧字号和气泡样式胶囊直接伸出窗口外被裁掉；
     - macOS `EditorViewToolbar.swift:145-172` 的 `styleBar` 塞入 12 个子视图（总宽 `~820pt`）既未包裹在 `HorizontalWheelScrollView` 中也不换行，且上方 `toolScroll` 高仅 `38pt` 却强制 `autohidesScrollers = false`，常驻横向滚动条直接压在 `26pt` 工具胶囊底边上！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 2**。

#### 3. 对应修复步骤
1. **升级 `confirm.rs` 自适应多行排版与悬停交互**：
   - 弹窗基准宽度扩至 `420px`，`msg_rc` 使用 `DrawTextW(..., DT_LEFT | DT_WORDBREAK | DT_NOPREFIX)` 支持 2~3 行自然折行测量高度；三个按钮宽度使用 `estimate_pill_width_96(label, 24, 92)` 自适应；补齐 `WM_SETCURSOR`（悬停按钮显示手型光标）及悬停微高亮反馈。
2. **统一全弹窗动态词条测宽**：
   - 将 `modern_ui/win32.rs:536` 下拉菜单宽度改为 `items.iter().map(|s| estimate_pill_width_96(s, 48, 110)).max()`（自动识别 CJK 双宽字符）；将 `about.rs`、`update_paint.rs`、`stitcher/win32_geom.rs` 中的固定按钮宽度全部替换为 `estimate_pill_width_96`，并将 `capture_delay.rs:344, 353` 的裸常数包裹 `scale_for_dpi`。
3. **修复双端 Editor 样式栏响应式布局**：
   - Windows `win32_geom.rs:357-390`：让样式栏的 6 颗胶囊像上方工具胶囊一样**逐颗流式自动折行（Per-Pill Flow Wrap）**，窄窗口下自动优雅折为两行，绝不出界。
   - macOS `EditorViewToolbar.swift`：将 `toolScroll` 高度增至 `44pt` 并开启 `autohidesScrollers = true`（消除滚动条压边），同时将 `styleBar` 同样装入 `HorizontalWheelScrollView`（或按当前选中工具智能隐藏无关控件：仅在 `Text`/`Callout`/`StepNumber` 工具或选中文本标注时展开字体/字号/气泡样式组，平时只显示颜色/线宽/虚实线，界面瞬间清爽一半！）。

#### 4. 修复说明（技术原理与架构取舍）
- 上下文感知样式栏（Contextual Style Controls）+ 流式折行/横向滚轮兜底，既能解决窄屏截断 Bug，又完美契合 `DESIGN.md`「低密度、克制不拥挤」的博物馆画廊美学。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] 切换四语逐一打开 Windows 确认框、关于窗、更新窗与各下拉菜单，确认零文字截断 `...`、按钮悬停有手型光标。
  - [ ] 将双端编辑器缩窄至最小宽度，确认顶部工具栏与样式栏所有控件均可通过折行或滚轮完整访问，滚动条绝不压盖胶囊边框。

---

### <a id="ui-09"></a>【UI-09】[P2] macOS 系统暗色模式（Dark Mode）下快捷保存 Toast、原生「浏览」按钮与系统弹窗外观泄漏，违背 `DESIGN.md` 浅色画廊一致性

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/AppDelegateMenus.swift`](../macos/RiftShotMac/AppDelegateMenus.swift#L638-L670)
  - [`macos/RiftShotMac/SettingsWindow.swift`](../macos/RiftShotMac/SettingsWindow.swift#L276-L278)
  - [`macos/RiftShotMac/AppDelegate.swift`](../macos/RiftShotMac/AppDelegate.swift)
- **根因分析**：
  RiftShot 双端在架构上遵循 [`DESIGN.md`](../DESIGN.md) 统一的日间浅色博物馆画廊体系（各主窗口通过 `DesignWindow.configure` 强制设置了 `.aqua` 外观与 `#ffffff`/`#f5f5f7` 背景）。然而当用户的 macOS 系统处于 **Dark Mode** 时：
  1. `showSaveToast`（`AppDelegateMenus.swift:638-670`）创建的悬浮通知 `NSPanel` 未调用 `DesignWindow.configure`，直接使用了动态语义色 `NSColor.windowBackgroundColor.cgColor`、`.labelColor` 和原生 `.inline` `NSButton`，呈现出深灰毛玻璃块配杂乱系统按钮；
  2. `SettingsWindow.swift:276-277` 的「浏览...」按钮直接用了 `NSButton(..., bezelStyle: .rounded)` 原生 Aqua 按钮而非 `AppleActionButton(style: .pearlCapsule, size: .compact)`，在整页精致圆胶囊卡片中显得格格不入；
  3. 由于未在 `applicationDidFinishLaunching` 设置 `NSApp.appearance = NSAppearance(named: .aqua)`，从浅色画廊编辑器弹出的所有 `NSAlert` 模态框瞬间变成纯黑暗色框，视觉强烈割裂。

#### 2. 详细修复计划
- **优先级与排期**：**P2**，纳入 **Phase 3**。

#### 3. 对应修复步骤
1. 在 `AppDelegate.swift` 启动初始化时设置 `NSApp.appearance = NSAppearance(named: .aqua)`，使所有弹窗、菜单面板与主窗口保持统一的 `DESIGN.md` 浅色画廊基调。
2. 重构 `AppDelegateMenus.swift:638-670` 的 `showSaveToast`：使用 `DesignColors.canvas` 纯白圆角卡片（`18pt` `DesignRadius.lg` + `1pt DesignColors.hairline` 细边）配 `#1d1d1f` 文件名与 `AppleActionButton(style: .primary, size: .compact)` 的「在访达中显示」胶囊按钮。
3. 将 `SettingsWindow.swift:276` 的 `browseButton` 替换为 `AppleActionButton(title: L.tr("settings.browse"), style: .pearlCapsule, size: .compact)`。

#### 4. 修复说明（技术原理与架构取舍）
- `DESIGN.md` 明确指出整个系统是单一固定的浅色主导画廊体系（仅拼接预览舞台使用 `#272729` 深色产品磁贴衬托图像）。在 `NSApp` 级统一固定 `.aqua` 并替换最后一颗裸 `NSButton`，即可消除全部暗色泄漏角落。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] 将 macOS 系统外观切换为「深色（Dark）」，分别测试快捷保存 Toast 提示、设置页「浏览」按钮、编辑器未保存提示框，确认所有控件严格呈现 `DESIGN.md` 浅色画廊令牌样式。

---

### <a id="ui-10"></a>【UI-10】[P2] macOS 多屏异形排列时 Overlay 浮动工具栏落入屏幕外死区、放大镜文字出界、以及抓手/空格平移光标卡死

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/OverlayToolbar.swift`](../macos/RiftShotMac/OverlayToolbar.swift#L170-L197)
  - [`macos/RiftShotMac/OverlayView.swift`](../macos/RiftShotMac/OverlayView.swift#L428-L438)
  - [`macos/RiftShotMac/StitchPreviewView.swift`](../macos/RiftShotMac/StitchPreviewView.swift#L548-L590)
  - [`macos/RiftShotMac/EditorCanvasInteraction.swift`](../macos/RiftShotMac/EditorCanvasInteraction.swift#L398-L421)
- **根因分析**：
  1. **多显示器 L 型排列工具栏掉进不可见死区**：当一台高分辨率横屏与一台竖屏（或笔记本小屏与 4K 大屏）组成非矩形 L 型桌面时，`OverlayActionBarView.computeFrame` 对所有屏幕的外接大矩形并集 `bounds` 做夹紧，而非对**选区终点/光标所在的那台物理显示器的 `displayFrame`** 做夹紧！当选区靠近小屏底边时，工具栏被放到小屏下方的大矩形空白象限中，物理屏幕上完全看不见工具栏！
  2. **放大镜复制色值提示溢出**：`drawMagnifierLoupe`（`OverlayView.swift:428-438`）调用无宽度限制的 `NSString.draw(at:)` 绘制 `copiedHexFeedback`，长译文直接刺出 `132pt` 放大镜卡片右边界。
  3. **光标栈与 `Space` 状态泄漏**：`StitchPreviewView` 在 `mouseDown` 调 `NSCursor.closedHand.push()`、在 `mouseUp` 调 `pop()`——若拖拽中途被快捷键或弹窗打断未收到配对 `mouseUp`，全应用光标永久卡死成握拳小手！同理在编辑器或遮罩按住 `Space` 时 `⌘+Tab` 切走窗口丢失 `keyUp`，切回来后不按空格鼠标也一直卡死在抓手平移态。

#### 2. 详细修复计划
- **优先级与排期**：**P2**，纳入 **Phase 3**。

#### 3. 对应修复步骤
1. 修改 `OverlayToolbar.swift:170-197`（并同步核查尺寸徽标与放大镜避让）：传入当前选区活动角点（或光标）所属显示器的有效可视矩形 `activeDisplayBounds`，严格将浮动工具栏夹紧在该单台物理显示器边界内。
2. 修改 `OverlayView.swift:428-438`：改用带 `lineBreakMode: .byTruncatingTail` 的 `draw(in: loupeTextRect)` 限制在卡片内宽。
3. 废除 `StitchPreviewView` 中的 `NSCursor.push()/pop()`，改用幂等的 `NSCursor.closedHand.set()` + `window?.invalidateCursorRects(for: self)`；在 `EditorWindowController`（`windowDidResignKey`）与 `OverlayWindow` 失焦时自动重置 `isSpacePanning = false`（Windows 侧在 `WM_KILLFOCUS` 同步清理空格平移标志）。

#### 4. 修复说明（技术原理与架构取舍）
- Apple 官方文档明确不建议在拖拽手势中使用非幂等的 `NSCursor.push/pop` 栈；改用幂等 `set()` + `windowDidResignKey` 状态复位可 100% 免疫任何异常焦点切换导致的光标卡死。

#### 5. 修复完成后的验收计划
- **手工验收**：
  - [ ] 在双屏高度不齐（底部阶梯状错开）的 macOS 桌面上，在较矮屏幕底边拉满选区，确认浮动工具栏自动翻折吸附在该屏幕内部可见区域，绝不掉入屏幕下方死区。
  - [ ] 在编辑器按住 `Space` 拖动时按 `⌘+Tab` 切到其他应用松开空格再切回，确认画布立即恢复正常绘制/选择模式，不卡死在抓手平移态。

---

## 3. 第三部分：功能不人性化（UX）、跨端体验与工程合规问题详单与修复验收方案（`UX-01` ～ `UX-07`）

---

### <a id="ux-01"></a>【UX-01】[P1] `Esc` 键交互缺乏渐进式上下文阶梯：Win 编辑器一键粗暴关窗，Mac 编辑器/拼接器按 `Esc` 毫无反应，Mac 遮罩按 `Esc` 不先清空选区

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/win32_keys.rs`](../crates/riftshot-win-shell/src/editor/win32_keys.rs#L65-L73)
  - [`macos/RiftShotMac/EditorCanvasInteraction.swift`](../macos/RiftShotMac/EditorCanvasInteraction.swift)
  - [`macos/RiftShotMac/StitchPanel.swift`](../macos/RiftShotMac/StitchPanel.swift)
  - [`macos/RiftShotMac/OverlayViewInteraction.swift`](../macos/RiftShotMac/OverlayViewInteraction.swift#L88-L102) 与 [`#L330`](../macos/RiftShotMac/OverlayViewInteraction.swift#L330)
- **不人性化表现分析**：
  1. **Windows 编辑器 `Esc` 过于激进**：当用户正在拉拽画一个箭头发现起点歪了想中途取消这一笔、或者打开了美化抽屉想收起抽屉、或者选中了 3 个标注想取消选中、或者切到了马赛克工具想退回 `Select` 工具时，只要习惯性按一下 `Esc`，`win32_keys.rs:71` **不分青红皂白直接发送 `WM_CLOSE` 关闭整个编辑器窗口**！打断心流且极易吓到用户。
  2. **macOS 编辑器与拼接器 `Esc` 完全哑巴**：与 Windows 相反，macOS 用户快速截完一张图看完或复制完想按 `Esc` 随手关掉编辑器/隐藏拼接器时，按 `Esc` 没有任何反应（甚至会发出刺耳的系统 `Funk` 错误提示音）。
  3. **选区遮罩（Overlay）`Esc` 与右键逻辑分裂**：在 Overlay 框选了区域微调不满意想重新框选时，右键点击是「第 1 下清空当前选区重选 → 第 2 下退出截图」，而按 `Esc` 却是直接彻底退出整次截图（不得不重新按全局热键冻结屏幕）。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 3** 核心体验升级。
- **修复策略**：对标 CleanShot X / Snipaste / Figma 业界最佳实践，在 macOS 与 Windows 双端统一建立**四级渐进式 `Esc` 退出阶梯（Progressive Escape Ladder）**。

#### 3. 对应修复步骤
1. **双端 Editor 四级渐进 `Esc` 状态机**：
   - **Level 1（中止瞬态手势/输入）**：若内联文本输入框激活 → 取消输入；若鼠标正在拖拽绘制/移动/缩放（`!stroke_points.is_empty() || dragging_selection || resizing_handle.is_some()`）→ 取消当前未松手手势并回滚预览，保持窗口打开；
   - **Level 2（收起展开的辅助抽屉）**：若美化抽屉（`beautify_drawer_open` / `!beautifyPanel.isHidden`）打开 → 收起美化抽屉；
   - **Level 3（清空当前选中集 / 退回选择工具）**：若当前有已选中的标注（`selected_id.is_some()`）→ 清空选中虚线框；
   - **Level 4（请求关闭窗口）**：当前既无进行中手势、无展开抽屉、也无选中标注时 → 触发标准 `performClose` / `WM_CLOSE`（干净窗口秒关；有未保存修改安全弹出三按钮确认框，且确认框内按 `Esc` 取消关闭留在编辑器）。
2. **双端 Stitcher `Esc` 对齐**：在 `StitchPanel.swift` 监听无状态输入框聚焦时的 `Esc` 键，隐藏拼接器窗口（与 Windows `stitcher/win32_actions.rs` 完全一致）。
3. **双端 Overlay `Esc` 渐进重选（可选或 `Shift+Esc` 强退）**：在 Overlay 中若正在拖拽选框按 `Esc` 先取消当前选框回到自由瞄准态，无选框时按 `Esc` 立即退出截图。

#### 4. 修复说明（技术原理与架构取舍）
- 渐进式 `Esc` 既完美满足了重度效率用户「复制完连按 `Esc` 秒关窗口」的肌肉记忆，又保护了精细标注用户「按 `Esc` 取消刚画歪的一笔 / 取消选中 / 关抽屉」的预期，彻底统一双端键盘体感。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] 在双端编辑器：拖拽画矩形中途不松鼠标按 `Esc` → 矩形预览消失不落盘；打开美化抽屉并选中一个标注，第 1 下 `Esc` 关抽屉 → 第 2 下 `Esc` 取消标注选中 → 第 3 下 `Esc` 请求关闭编辑器窗口。

---

### <a id="ux-02"></a>【UX-02】[P1] 窄窗口下编辑器底栏贪心隐藏算法优先砍掉最高频的「复制（Copy）」与「美化（Beautify）」，且无 `⋯` 溢出收纳菜单

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/editor/win32_geom.rs`](../crates/riftshot-win-shell/src/editor/win32_geom.rs#L426-L529)
  - [`macos/RiftShotMac/EditorViewToolbar.swift`](../macos/RiftShotMac/EditorViewToolbar.swift#L215-L271)
- **不人性化表现分析**：
  1. 在截图工具的真实使用漏斗中，**90% 以上的编辑会话最终动作是点击「复制（Copy）」粘贴到聊天/文档，远高于「送入拼接（Send to Stitch）」和「拼接标签（Stitch Tabs）」**。
  2. 然而 `win32_geom.rs:514-528` 的窄窗口淘汰顺序却是：
     **第 1 个砍掉 `Beautify` → 第 2 个砍掉 `Copy` → 第 3 个才砍 `Stitch Tabs` → 第 4/5/6 个砍 `Back`/`Front`/`Delete` → 而低频的 `Send to Stitch` 居然永不隐藏！**
  3. 这导致两个荒谬现象：
     - 用户截了一张小尺寸窗口图，编辑器窗口较窄时，底栏**有「送入拼接」和「保存」，唯独最常用的「复制」按钮不见了**！
     - 用户在宽窗口点开「美化」抽屉后把窗口稍微拉窄一点，「美化」开关按钮被砍掉消失，**抽屉开在那里却再也找不到按钮把它关掉**！
     - 被隐藏的按钮直接设为 `UiRect::default()` 凭空蒸发，没有任何 `⋯`（更多操作）溢出下拉菜单承接。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 3**。
- **修复策略**：反转按钮保留优先级（**`Copy` 与 `Save` 並列最高优永不隐藏**），并为空间不足折叠掉的次级操作自动生成一颗 `⋯` 现代弹出溢出胶囊（`show_modern_dropdown_menu` / `NSMenu`）。

#### 3. 对应修复步骤
1. **重排底栏核心保留优先级**（双端统一）：
   - **永驻核心层（Tier 0，永不隐藏）**：左侧 `Undo`、`Redo`；右侧 **`Copy`**、**`Save`**（将 `Copy` 升级为 `ButtonVisualStyle::SecondaryPill` 蓝字幽灵胶囊紧邻 `Primary` 实心蓝 `Save`，严格契合 `DESIGN.md:441`「双主行动点一蓝实心一幽灵蓝胶囊」规范！）。
   - **可折叠次级层（按低频到高频依次收入 `⋯` 菜单）**：`Stitch Tabs`（仅 `tab_count >= 2` 时才显示，单标签时直接隐藏省出 `110px` 空间！）→ `Back` → `Front` → `Send to Stitch` → `Beautify`（当 `beautify_open == true` 时锁定不隐藏）→ `Delete`。
2. **新增 `⋯` 溢出菜单胶囊（`EditorHitTarget::MoreActions`）**：
   - 当任一次级按钮因窗口宽度不足被折叠时，在左侧组末尾显示一颗 `36px` 宽的 `⋯` 胶囊，点击弹出 `show_modern_dropdown_menu` / `NSMenu` 列出所有被折叠的操作项及其快捷键提示，确保 **100% 功能在任何窗口宽度下鼠标可达**。

#### 4. 修复说明（技术原理与架构取舍）
- 单标签时隐藏无意义的灰态 `Stitch Tabs` 直接释放逾 `110px` 宽度，使绝大多数常规窗口连 `⋯` 都不必触发即可排下全部按钮；极端窄窗下由 `⋯` 兜底 + `Copy`/`Save` 永驻，兼顾极致简洁与零功能丢失。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] 单标签打开编辑器：底栏不出现冗余的禁用态 `Stitch Tabs`，打开第 2 个标签时自动浮现 `Stitch Tabs (2)`。
  - [ ] 将编辑器拉窄至最小宽度：`Undo`、`Redo`、`Copy`、`Save` 始终醒目可见，其余收纳项点击 `⋯` 均可正常触发。

---

### <a id="ux-03"></a>【UX-03】[P1] 双端高频工作流体验断层：Windows「重复选区/快速贴图」未静默秒截、删除托盘项后控件拾取沦为死代码且拾取无法用工具栏、设置页无「浏览...」选目录且 `Tab` 键失效

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/tray/dispatch.rs`](../crates/riftshot-win-shell/src/tray/dispatch.rs#L151-L167) 与 [`#L490-L492`](../crates/riftshot-win-shell/src/tray/dispatch.rs#L490-L492)
  - [`crates/riftshot-win-shell/src/overlay/win32.rs`](../crates/riftshot-win-shell/src/overlay/win32.rs#L477-L551)
  - [`macos/RiftShotMac/OverlayViewInteraction.swift`](../macos/RiftShotMac/OverlayViewInteraction.swift#L162-L171)
  - [`crates/riftshot-win-shell/src/dialogs/settings_win.rs`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs)
- **不人性化表现分析**：
  1. **Windows 重复上次区域 & 快速贴图「假快捷」+ 托盘菜单残影**：
     [`docs/index.md`](./index.md#L18) 明确宣称支持 *"silent repeat-last-region & quick-pin"*，macOS 也确实实现了按下热键**零遮罩瞬间裁剪进编辑器/贴图**。但在 Windows `tray/dispatch.rs:151-167` 中，按 `RepeatLastRegion` 或 `QuickPin` 仍然会全屏冻结并弹出交互遮罩，逼迫用户再多按一次回车或鼠标点击！而且从托盘菜单点击 `RepeatLastRegion`（第 `492` 行）传了 `wait_settle = false`，未等 `70ms` 让刚关闭的托盘菜单淡出，直接把半透明托盘菜单残影截进了画面！
  2. **窗口/控件拾取交互僵硬且 Windows 控件拾取入口彻底丢失**：
     - 提交 `0e6f83d` 从托盘删掉 `CaptureControl` 后，`OverlayPickMode::Control` 在整个 Windows GUI 中**彻底没有任何触发入口**（近 270 行 `overlay/pick.rs` 子控件探测沦为不可达死代码）！
     - 在 Windows 窗口拾取模式下，左键单击立即写死确认进 `Edit`，用户**没法在拾取到一个窗口后直接点底部浮动工具栏执行 `Copy`、`Pin` 或 `Save`**；而在 macOS 窗口拾取模式下，左键单击锁定窗口后虽然弹出了带 8 个手柄的选框和工具栏，`OverlayViewInteraction.swift:162-168` 却直接 `return` 拦截了拖拽，导致画了 8 个缩放手柄和缩放光标却根本拖不动！
  3. **Windows 设置页保存目录只能手敲路径 + 无文件名实时预览 + `Tab` 键失灵**：
     macOS 设置页已有「浏览...」选文件夹按钮，而 Windows 用户仍必须在 `220px` 窄文本框里手敲 `C:\Users\...\Pictures\RiftShot`，且未接入 `IsDialogMessageW`/`VK_TAB` 导致按 `Tab` 键无法在「保存目录」与「文件名模板」之间切换焦点，修改 `{yyyy}{mm}{dd}_{index}` 模板时也看不到最终生成的文件名长什么样。

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 3**。

#### 3. 对应修复步骤
1. **Windows 静默秒截对齐 macOS**（`tray/dispatch.rs`）：
   - 新增 `capture_region_silently(region: LogicalRect, action: WinOverlayAction, wait_settle: bool)`：当 `last_region` 存在且与当前虚拟桌面有合法交集时（托盘触发时 `wait_settle = true` 等待菜单消隐），直接静默 `BitBlt` 裁剪该物理矩形并路由至 `open_editor_from_coordinator` 或 `pin::show_pin_window`，全程零遮罩闪烁；仅当 `last_region` 为 `None` 或越界（如拔掉了外接显示器）时才回退打开交互遮罩。
2. **重塑双端丝滑「窗口 / 子控件拾取」交互**（对标 Snipaste 智能拾取体验）：
   - **一键 `Tab` 切换窗口/子控件粒度**：在双端进入 Window Pick 模式（甚至普通框选模式尚未按下鼠标移动悬停时，或在 Window Pick 遮罩顶部提示胶囊显示 `Tab: 切换窗口 / 控件拾取`）按 `Tab` 键即可在 `Window`（整窗）与 `Control`（按钮/面板子控件）之间丝滑切换，彻底复活 Windows `OverlayPickMode::Control` 且不增加托盘菜单臃肿度！
   - **单击锁定 → 可微调 8 手柄 / 可任选工具栏动作 / 双击或回车秒进默认动作**：双端统一为「移动悬停高亮目标 → **左键单击锁定选区并浮现底部 `Copy / Pin / Save / Stitch / Edit` 工具栏（同时允许拖拽 8 个手柄微调边缘）** → 双击或按 `Enter` 直接执行默认动作，右键解锁重新瞄准其他窗口」。
3. **Windows 设置页补齐「浏览...」目录选择器、文件名预览与 `Tab` 焦点循环**：
   - 在 `dir_edit` 右侧增加 `Browse...` 胶囊按钮，点击调用 `SHBrowseForFolderW`（或 COM `IFileOpenDialog(FOS_PICKFOLDERS)`，`shell32.dll`/`ole32.dll` 系统原生，零第三方依赖）选择文件夹回填。
   - 在「文件名模板」下方用 `12px` 次级灰字实时渲染一行预览（调用 `riftshot_core::save_name::preview_filename(&template)`，例如 `预览: RiftShot_2026-12-08_001.png`），双端同步提供。
   - 在 `settings_wnd_proc` / `EDIT` 子类中处理 `VK_TAB` / `Shift+VK_TAB` 在 `dir_edit` 与 `template_edit` 之间顺畅切换焦点。

#### 4. 修复说明（技术原理与架构取舍）
- 把「控件拾取」做成窗口拾取态下的 `Tab` 键粒度切换，比在托盘塞满十几个菜单项高级且顺手得多；「单击锁定选工具栏、双击秒确认」更是一举打通了「拾取单个窗口直接贴图（Pin）或直接复制（Copy）」的高频刚需。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] Windows：框选一次后按 `RepeatLastRegion` 与 `QuickPin` 热键，确认屏幕不闪遮罩、直接在新标签/贴图中出现最新画面；从托盘点击「重复上次区域」截图中绝无托盘菜单残影。
  - [ ] 双端：启动「窗口截图」，移动鼠标高亮目标窗口，按 `Tab` 切换高亮内部子控件，单击锁定后既能拖边缘手柄扩缩，也能直接点工具栏 `Pin` 将该窗口贴在桌面上。
  - [ ] Windows 设置页：点击「浏览...」弹出原生文件夹选择框并正确回填路径，按 `Tab` 切到文件名模板输入 `{yyyy}-{mm}-{dd}`，下方实时更新预览文件名。

---

### <a id="ux-04"></a>【UX-04】[P1] 双端菜单、关于与设置功能入口不对等，且双端 GUI 均未暴露「本地截图历史开关与保留上限」配置

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/AboutWindow.swift`](../macos/RiftShotMac/AboutWindow.swift)
  - [`macos/RiftShotMac/SettingsWindow.swift`](../macos/RiftShotMac/SettingsWindow.swift)
  - [`macos/RiftShotMac/AppDelegateMenus.swift`](../macos/RiftShotMac/AppDelegateMenus.swift#L120-L128) 与 [`#L293-L450`](../macos/RiftShotMac/AppDelegateMenus.swift#L293-L450)
  - [`crates/riftshot-win-shell/src/dialogs/settings_win.rs`](../crates/riftshot-win-shell/src/dialogs/settings_win.rs)
- **不人性化表现分析**：
  1. **跨端入口错位迷宫**：提交 `0e6f83d` 在 Windows 上把「检查更新」移进了 **关于（About）** 窗口、把「开机自启」移进了 **设置（Settings）** 窗口；但 macOS 上：
     - 「关于」窗口里**没有**「检查更新」按钮；
     - 「设置」窗口里**没有**「开机自启」开关；
     - 更奇怪的是，macOS 的「开机自启」开关**只存在于 Dock 图标右键菜单（`applicationDockMenu:120`）中，而常驻顶部菜单栏图标菜单（`rebuildStatusBarMenu`）里居然没有**！当没有打开独立窗口、RiftShot 处于无 Dock 图标的 `.accessory` 后台常驻态时，macOS 用户在整套界面上**没有任何地方能开关开机自启**！
  2. **本地截图历史（`history_enabled` / `history_limit`）在双端 GUI 中完全不可配置**：
     `riftshot-core` 已经完整实现了 `history_enabled`（默认 `false` 保护隐私）和 `history_limit`（默认 `20`），双端菜单也挂了「历史记录」子菜单；但**双端「设置」窗口里根本没有「启用本地截图历史」的开关**！普通用户看到菜单里的「历史记录（空 / 未启用）」，点进设置面板翻遍全身也找不到在哪里开启它！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 3**。
- **修复策略**：拉齐 macOS 与 Windows 的「关于」和「设置」信息架构，并在双端设置页通用卡片中正式开放「本地截图历史（开关 + 保留张数）」配置。

#### 3. 对应修复步骤
1. **macOS `AboutWindow.swift` 对齐 Windows**：在底部操作栏并排放置 `SecondaryPill`「检查更新...」胶囊按钮与 `Primary`「关闭」胶囊按钮。
2. **macOS `SettingsWindow.swift` 对齐 Windows**：在「通用」卡片补齐「登录时启动（Launch at Login）」分段开关（底层调用 `LaunchAtLogin.setEnabled` 并同步 `draftSnapshot.settings.launch_at_login`）。
3. **双端 `Settings` 开放「截图历史记录」开关**：
   - 在双端设置页「通用」卡片新增「保存最近截图历史（Local History）」`[关闭] [开启]` 分段胶囊（以及可选保留上限 `10 / 20 / 50` 档位）；当菜单中点击未启用状态下的「历史记录」提示项时，一键直达打开设置窗口引导开启。

#### 4. 修复说明（技术原理与架构取舍）
- 把低频配置项（开机自启、历史记录开关）统一归口至「设置」，把版本相关动作（检查更新）统一归口至「关于」（macOS 同时保留标准顶栏 `RiftShot -> 检查更新...` 菜单项符合苹果习惯），让常驻菜单清爽聚焦于高频截图动作，同时彻底打通历史记录功能的启用闭环。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] macOS 无窗口后台常驻态下，从菜单栏打开「设置」可正常开启/关闭登录自启与截图历史；打开「关于」可直接点击「检查更新」。
  - [ ] 双端在设置中开启「截图历史」后截图复制，菜单「历史记录」子菜单立即列出刚才导出的截图并可点击重开或一键清空。

---

### <a id="ux-05"></a>【UX-05】[P1] Windows 滚动长截图最长 15 秒无实时 HUD 与停止按钮且易漏检 `Esc`、拼接器主线程同步全分辨率合成卡顿、以及 macOS 美化步进器每点仅增减 `1px`

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`crates/riftshot-win-shell/src/scroll_capture.rs`](../crates/riftshot-win-shell/src/scroll_capture.rs#L128-L200)
  - [`crates/riftshot-win-shell/src/stitcher/win32.rs`](../crates/riftshot-win-shell/src/stitcher/win32.rs#L645-L670)
  - [`macos/RiftShotMac/BeautifyPanel.swift`](../macos/RiftShotMac/BeautifyPanel.swift#L441-L442) 与 [`#L478-L482`](../macos/RiftShotMac/BeautifyPanel.swift#L478-L482)
- **不人性化表现分析**：
  1. **Windows 滚动长截图「黑盒盲滚」**：macOS 滚动截图已配备排除在截图外的悬浮药丸 HUD（实时显示 `已捕获 N 帧 · 点击完成 / Esc`）；而 Windows `scroll_capture.rs` 框选完后遮罩消失，屏幕开始自己往下滚最长 15.6 秒，**界面上没有任何正在录制的视觉标志、看不到截了几帧、也没有鼠标「点击完成」按钮**！更糟的是第 `163` 行仅在每 `260ms` 睡眠醒来瞬间查一次 `GetAsyncKeyState(VK_ESCAPE) < 0`（高位当前按下态，未查低位 `& 1` 过渡态或原子标志），用户快速敲一下 `Esc`（持续约 `60ms`）极大概率落在 `sleep(260ms)` 期间被直接漏掉停不下来！且框选结束时第 `128` 行 `let (first, _action, region) = selection;` 直接丢弃了用户在工具栏点的动作（例如用户点的是 `Copy` 或 `Save`，滚完还是强行塞进 `Editor`）。
  2. **Windows 拼接器 UI 主线程卡顿**：`stitcher/win32.rs:653` 的 `refresh_estimate_and_preview` 在每次用户点一下间距 `+2px`、改一下背景色或拖动列表行排序时，都在 **Win32 UI 主线程同步执行全尺寸 `rt.ctrl.render()` + 全图 `rgba_to_bgra` 拷贝**！当队列中有 6 张 4K Retina 截图（合成后 `3840 × 12000`，约 `184 MB` RGBA）时，每点一下按钮窗口就卡顿假死数百毫秒。
  3. **macOS 美化步进器 `±1px` 反人类粒度**：`BeautifyPanel.swift:441-442` 将内边距（范围 `0..512px`，默认 `64px`）和圆角步进量写成了 `step(by: -1)` / `step(by: 1)`！用户想把默认 `64px` 内边距调小到 `16px`，需要**连续点击鼠标 48 次**（对比 Windows 端内边距步进为 `±8px`、圆角为 `±4px`）！

#### 2. 详细修复计划
- **优先级与排期**：**P1**，纳入 **Phase 3**。

#### 3. 对应修复步骤
1. **为 Windows 滚动截图补齐排除捕获的实时 HUD 与可靠停止机制**：
   - 创建一个轻量置顶圆角胶囊状态小窗 `ScrollHudWindow`（调用 `SetWindowDisplayAffinity(hud_hwnd, WDA_EXCLUDEFROMCAPTURE)`，Windows 10 2004+ 系统级保证 `BitBlt` 抓屏时自动隐身不入画！），实时显示 `正在滚动捕获 (N 帧) ·[完成 (Esc)]` 按钮。
   - 同时支持点击 HUD「完成」按钮、HUD 窗口按键以及 `GetAsyncKeyState(VK_ESCAPE) != 0`（检查高位 `< 0` **或** 低位过渡位 `& 1 != 0`，并在 `260ms` 等待期拆为 `13 × 20ms` 轮询提前唤醒），实现 `< 20ms` 瞬时响应停止！并根据框选时用户点击的 `action`（`Copy`/`Save`/`Pin`/`AddToStitch`/`Edit`）精准路由合成后的长图。
2. **Windows 拼接器预览降采样与防抖异步化**：
   - 在拖拽/连点参数期间使用 `80ms` `WM_TIMER` 合并重绘，或为预览区维护缩略级（最大边 `<= 2048px`）快速预览缓冲，仅在实际点击 `Copy` / `Save` / `Open in Editor` 时才按原始全分辨率合成导出，使参数调节达到 60fps 零卡顿。
3. **对齐 macOS 美化步进粒度**：在 `BeautifyStepperRow` 增加 `stepSize: Int` 参数，内边距行设为 `stepSize = 8`（按住 `⌥ Option` 微调时 `±1`），圆角行设为 `stepSize = 4`，与 Windows 完全一致。

#### 4. 修复说明（技术原理与架构取舍）
- Win32 原生 API `SetWindowDisplayAffinity(hwnd, WDA_EXCLUDEFROMCAPTURE)`（`0x00000011`）与 macOS `ScreenCaptureKit` 窗口排除过滤器异曲同工，由 DWM 内核层直接将 HUD 从屏幕捕获缓冲中剔除，无需反复隐藏/闪烁 HUD 窗口即可实现丝滑实时进度展示。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] Windows 启动滚动截图：右上角显示实时帧数 HUD（且最终合成长图中绝无 HUD 残影），轻敲一下 `Esc` 或点击 HUD「完成」立即在 `< 50ms` 内停止并按所选动作导出。
  - [ ] Windows 拼接器导入 6 张大图连续快速点击 Gap `+`/`-`：界面流畅不卡顿；macOS 美化面板点内边距 `-` 每次步进 `8px`。

---

### <a id="ux-06"></a>【UX-06】[P2] 画布与贴图微交互细节打磨：Mac 缺虚线框边缘拖拽/框选漏类型/缺工具光标/丢焦点、Win 多选副手柄不可拖、文字反向手柄缩放偏移且变糊、Pin 标注态缺视觉提示与「清空标注」

#### 1. 问题描述与根因定位
- **涉及文件**：
  - [`macos/RiftShotMac/EditorViewAnnotations.swift`](../macos/RiftShotMac/EditorViewAnnotations.swift#L268-L295) 与 [`#L535-L563`](../macos/RiftShotMac/EditorViewAnnotations.swift#L535-L563)
  - [`macos/RiftShotMac/EditorCanvasInteraction.swift`](../macos/RiftShotMac/EditorCanvasInteraction.swift#L370-L373)
  - [`crates/riftshot-win-shell/src/editor/win32_canvas_paint.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas_paint.rs#L301-L348)
  - [`crates/riftshot-core/src/annotate/geometry.rs`](../crates/riftshot-core/src/annotate/geometry.rs#L513-L564)
  - [`macos/RiftShotMac/PinWindowMenu.swift`](../macos/RiftShotMac/PinWindowMenu.swift#L53-L58)、[`crates/riftshot-win-shell/src/pin/menu.rs`](../crates/riftshot-win-shell/src/pin/menu.rs)
- **不人性化表现分析**：
  1. **macOS 缺失虚线选框拖拽与完整拉框多选**：`f07489d` 为核心库新增了 `SelectionOutline::hit_test` 并在 Windows 支持了「点击已选中图形的黑色虚线外框即可拖动」，但 macOS `handleSelectHit` 尚未接入；且 macOS 空白处拉框多选（`selectAnnotations(in:)`，第 `535-563` 行）手写了一半 JSON 解析，漏掉了 `"callout"`、`"pen"`、`"highlighter"`、`"eraser"`、`"mosaic_brush"`、`"blur_brush"`，导致框选完只有矩形被选中、旁边的荧光笔和气泡全选不中！
  2. **macOS 画布光标单一 & 点工具栏后丢失键盘焦点**：无论切换到十字绘制工具（矩形/箭头/裁剪）、文本工具（`Text`/`Callout`）还是橡皮擦，`resetCursorRects` 永远只显示普通大箭头 `.arrow`；且点击底部/顶部按钮（如 `Undo`、`Color`、`Beautify`）后焦点停在按钮上，再按 `R`、`F`、`Delete`、`1~9` 快捷键失灵。
  3. **Windows 多选手柄视觉欺骗**：框选多个图形时，`win32_canvas_paint.rs` 给**每一个**图形都画了 8 个白色缩放手柄（给人一种都能拖的错觉），但 `win32_canvas.rs` 只对主选 `selected_id` 做手柄命中测试，点次选图形的手柄直接导致全部取消选中！
  4. **文字/气泡左上角缩放锚点不固定 & 反复重采样糊化**：`geometry.rs:513-564` 拖动 `Text`/`Callout` 的 `TopLeft`/`Top`/`Left` 手柄放大字号时，没有同步向左上方移动锚点 `(x, y)`，导致明明往左上角拉手柄，文本框却往右下方膨胀！同时在拖拽的每一帧对 `raster_bitmap` 原地双线性缩放，来回拖两下高清文字就糊成马赛克。
  5. **双端 Pin 贴图标注模式无状态提示 & 缺「清空全部标注」菜单**：在贴图上按 `H`/`R`/`A` 进入标注模式后，光标既没变十字、角落也没有工具徽标，用户分不清当前左键按下是移动贴图还是往上画线；且 `resources/i18n/*.json` 中早已准备好了 `"pin.mark.clear"`（清空标注）词条，双端右键菜单却都漏了挂载该菜单项（还漏了当前激活标注工具的对勾 `.on` / `MF_CHECKED` 标记）。

#### 2. 详细修复计划
- **优先级与排期**：**P2**，纳入 **Phase 3** 精细体验打磨。

#### 3. 对应修复步骤
1. **macOS 虚线框命中、完整框选、工具光标与焦点归还**：
   - 在 `handleSelectHit` 未直接命中图形本体时，遍历当前已选中项的 `selectionOutline` 执行边缘命中判定（与 Windows `selection.rs:204` 对齐）；将 `selectAnnotations(in:)` 改为直接查询 `session.selectionOutline(id:)` 外接框做矩形相交测试，一行代码自动覆盖全部 19 种标注类型！
   - 按 `activeTool` 动态切换画布光标：`.select` 用 `.arrow`（悬停图形为 `.openHand`、悬停 8 手柄为对应方向缩放光标）、`.text`/`.callout` 用 `.iBeam`、`.eraser` 隐藏箭头或用细中心点准星、其余形状工具用 `.crosshair`；所有工具栏按钮点击回调末尾统一执行 `window?.makeFirstResponder(canvasView)`。
2. **多选缩放手柄视觉契约统一**：当选中项数量 `>= 2` 时，双端统一仅绘制黑色虚线选中框、**隐藏单对象 8 缩放手柄**（避免不可拖手柄误导用户；单选时才显示并启用 8 控制柄）。
3. **文字/气泡锚定缩放与无损重光栅化**：
   - 在 `geometry.rs:513-564` 根据 `handle` 是否包含 `Left` / `Top` 分量，按缩放前后宽高差 `(dw, dh)` 反向补偿 `x -= dw` / `y -= dh`，使对侧角点严格钉死不动。
   - 在拖拽缩放结束松开鼠标（`mouseUp` / `WM_LBUTTONUP`）时，双端壳层用最终 `font_size` 调用原生 CoreText / GDI 重新光栅化一次高清 `RasterTextBitmap` 写回会话，使任意倍率缩放后的文字永远保持视网膜矢量锐度！
4. **双端 Pin 标注态提示与「清空标注」菜单**：
   - 当 Pin `markup.active == true` 时将窗口光标切换为十字准星（`IDC_CROSS` / `.crosshair`），在右键菜单中为当前激活的标注工具打勾（再次点击同一项可退出标注模式），并在「撤销标注」下方挂载 `pin.mark.clear`（「清空标注」，有标注时可用）。

#### 4. 修复说明（技术原理与架构取舍）
- 「拖拽过程轻量位图预览保证 120Hz 跟手，松手瞬间一次原生字体矢量重光栅化恢复锐度」是桌面图像编辑器兼顾实时帧率与字体清晰度的黄金模式。

#### 5. 修复完成后的验收计划
- **双端手工验收**：
  - [ ] macOS：拉框同时框选矩形、气泡与荧光笔，3 项全部选中且仅显示虚线框（不画误导性手柄）；单选文字拖左上角手柄放大再缩小，右下角锚定不动且松手后文字边缘锐利如初。
  - [ ] 双端 Pin：按 `R` 进入矩形标注态，光标变为十字准星、右键菜单「矩形标注」带勾，点击「清空标注」一键恢复纯净贴图。

---

### <a id="ux-07"></a>【UX-07】[P2] `AGENTS.md` 工程与文档规范收口：7 个源文件逼近 1000 行红线、13 个 Rust 函数缺完整 4 段式英文签名、多语文档与 `i18n` 未使用词条待同步

#### 1. 问题描述与根因定位
- **涉及文件**：
  1. **逼近 1000 行红线的 7 个临界文件**（一旦在后续修复中直接加代码即会冲破 [`AGENTS.md`](../AGENTS.md) 单文件 `<= 1000` 行硬门禁）：
     - [`crates/riftshot-win-shell/src/stitcher/win32.rs`](../crates/riftshot-win-shell/src/stitcher/win32.rs)（**`992` 行**）
     - [`macos/RiftShotMac/PinWindow.swift`](../macos/RiftShotMac/PinWindow.swift)（**`982` 行**）
     - [`crates/riftshot-win-shell/src/pin/titlebar.rs`](../crates/riftshot-win-shell/src/pin/titlebar.rs)（**`951` 行**）
     - [`crates/riftshot-win-shell/src/modern_ui/win32.rs`](../crates/riftshot-win-shell/src/modern_ui/win32.rs)（**`943` 行**）
     - [`crates/riftshot-win-shell/src/modern_ui/surface.rs`](../crates/riftshot-win-shell/src/modern_ui/surface.rs)（**`939` 行**）
     - [`crates/riftshot-core/src/ffi/mod.rs`](../crates/riftshot-core/src/ffi/mod.rs)（**`939` 行**）
     - [`crates/riftshot-win-shell/src/editor/win32_canvas.rs`](../crates/riftshot-win-shell/src/editor/win32_canvas.rs)（**`933` 行**）
  2. **13 个非测试 Rust 函数缺失或不完整 4 段式英文文档签名**：
     - 完全缺失文档注释（11 处）：[`crates/riftshot-core/src/history.rs`](../crates/riftshot-core/src/history.rs#L325-L336)（`ensure_private_dir`, `restrict_file`）、[`crates/riftshot-core/src/annotate/transform.rs`](../crates/riftshot-core/src/annotate/transform.rs#L171-L474)（`rotate_pt`, `flip_pt`, `rotate_rect`, `flip_rect`, `text_box_size`, `rotate_upright_box`, `flip_upright_box`, `transform_kind_cw`, `transform_kind_flip_h`）。
     - 缺少 `# Errors / Exceptions` / `# Examples` 或 `# Arguments` 标题（2 处）：[`crates/riftshot-core/src/annotate/mod.rs`](../crates/riftshot-core/src/annotate/mod.rs#L643)（`SelectionOutline::hit_test`）、[`crates/riftshot-win-shell/src/editor/selection.rs`](../crates/riftshot-win-shell/src/editor/selection.rs#L197)（`select_extending`）。
  3. **文档与未使用 `i18n` 词条漂移**：
     - 提交 `f07489d` 与 `0e6f83d` 落地了虚线框拖拽、自定义三按钮确认弹窗、`Esc` 退出、设置滚动、关于页检查更新、设置页开机自启及底栏紧凑化，但尚未同步至 [`docs/user-guide.md`](./user-guide.md)、[`docs/architecture.md`](./architecture.md)、[`docs/index.md`](./index.md) 与四语 [`README.md`](../README.md) / [`README.zh-CN.md`](../README.zh-CN.md) / [`README.zh-TW.md`](../README.zh-TW.md) / [`README.ja.md`](../README.ja.md)。
     - `resources/i18n/*.json` 存在 8 个不再被引用的遗留词条（`editor.status.copied`、`editor.status.saved`、`editor.text_prompt.hint_win`、`stitch.param.overlap`、`stitch.seam_low_confidence`、`stitch.summary.copied`、`stitch.summary.saved`、`settings.saved_ok`）。

#### 2. 详细修复计划
- **优先级与排期**：
  - **文件拆分**前置在 **Phase 0 第一步**执行（为后续所有模块修复腾出充足行数余量）；
  - **函数英文文档签名补齐、废弃 `i18n` 清理与全套多语文档同步**在 **Phase 4** 收口完成。

#### 3. 对应修复步骤
1. **Phase 0 前置模块化减容拆分（目标单文件全部 `< 750` 行）**：
   - `stitcher/win32.rs` (`992` 行) → 拆出 `stitcher/win32_preview.rs`（预览缓存、异步防抖与拖放生命周期）；
   - `macos/RiftShotMac/PinWindow.swift` (`982` 行) → 拆出 `PinWindowInteraction.swift`（鼠标拖拽、缩放、键盘与滚轮事件）；
   - `pin/titlebar.rs` (`951` 行) → 拆出 `pin/titlebar_geom.rs`（悬停动画定时器与按钮布局几何）；
   - `modern_ui/win32.rs` (`943` 行) → 拆出 `modern_ui/popover.rs`（现代下拉弹出菜单独立模块）；
   - `modern_ui/surface.rs` (`939` 行) → 拆出 `modern_ui/buttons.rs`（按钮样式状态表与胶囊绘制）；
   - `riftshot-core/src/ffi/mod.rs` (`939` 行) → 拆出 `ffi/codec_crop.rs`（编解码与图像裁剪导出符号）；
   - `editor/win32_canvas.rs` (`933` 行) → 拆出 `editor/win32_canvas_input.rs`（鼠标捕获、手势分发与滚轮缩放）。
2. **Phase 4 函数签名与死词条清理**：
   - 为上述 13 个 Rust 函数及本次修复新增/改动的所有函数补齐标准 4 段式英文文档注释（`# Arguments`、`# Returns`、`# Errors / Exceptions`、`# Examples`）。
   - 按照 `AGENTS.md`「过时的东西直接删」原则，清理 `resources/i18n/*.json` 中确认废弃的孤立词条（或将 `stitch.seam_low_confidence` 接通至拼接器低置信度接缝提示）。
3. **Phase 4 全语种文档同步**：
   - 更新 `docs/index.md`、`docs/architecture.md`、`docs/ffi-abi.md`（若新增 `riftshot_session_revision` 等符号）、`docs/user-guide.md` 以及 `README.md`、`README.zh-CN.md`、`README.zh-TW.md`、`README.ja.md`，确保文档描述与最新交互 100% 一致。

#### 4. 修复说明（技术原理与架构取舍）
- 先做纯结构化文件拆分（零行为变更，单独立一个 `refactor` Angular Commit），可以让后续每一个 `fix` / `feat` Commit 的 Git Diff 极度干净聚焦，彻底杜绝边修 Bug 边被迫凑行数的工程变形。

#### 5. 修复完成后的验收计划
- **自动化门禁验收**：
  - [ ] 全仓没有任何 `.rs` 或 `.swift` 文件超过 `850` 行（距 `1000` 行红线保有 `>= 150` 行安全缓冲）。
  - [ ] 全仓非测试 Rust 函数 4 段式英文文档签名覆盖率达 **100%**。
  - [ ] 四语 `README*.md`、`docs/index.md` 与 `resources/i18n/*.json` 键值、引用、功能描述 100% 同步。

---

## 4. 全量修复收口总验收门禁（Release Gate）

在按 **Phase 0 → Phase 4** 全部实施完毕后，必须一次性通过以下五道发布级验收门禁：

1. **静态门禁与跨端交叉检查（零告警）**：
   - `./scripts/pre_commit_check.sh` 全绿通过（含 `<= 1000` 行检查、`cargo fmt --check`、宿主机 `cargo clippy --all-targets -- -D warnings`、`x86_64-pc-windows-msvc` 交叉 Clippy、以及 `swiftc -warnings-as-errors`）。
   - 新增的 `i18n` 引用完整性静态校验（零缺失键、零悬空死键）与 64+ C ABI 符号锚定校验全部通过。
2. **自动化测试套件全绿**：
   - `cargo test --workspace` 与 `cargo test --workspace --doc` 100% 通过（覆盖新增的旋转/翻转合成像素测试、`AppSettings` 全字段往返测试、负坐标画笔与 PNG 解压炸弹防御测试、会话 `revision` 脏状态测试、CLI 参数集成测试）。
   - Windows 局域网 CI（`./scripts/win_ci_loop.sh`）在真实 Windows 环境下通过 `fmt` + `clippy` + `test` + `release` 单文件构建。
3. **单文件零动态库产物核验**：
   - macOS Release 二进制 `otool -L` 仅链接 Apple 系统原生 Framework，无任何第三方 `.dylib`；
   - Windows Release `RiftShot.exe` `dumpbin /dependents` 仅链接 Windows 系统原生 DLL，无任何外部运行时依赖。
4. **双端核心用户旅程（Golden Path E2E）手工走查**：
   - **选区与拾取**：多屏/混合 DPI 框选、窗口拾取按 `Tab` 切子控件并直接 `Pin`/`Copy`、静默「重复上次选区」与「快速贴图」、带实时 HUD 的可中断自动滚动长截图。
   - **19 工具编辑器与美化工作台**：内联文本与 `Callout` 创建/双击改字/改气泡样式、马赛克/模糊打码后按 `R`/`F` 旋转翻转导出、开启美化装裱实时画布预览并在其上精准标注与送入拼接、窄窗口 `⋯` 溢出菜单与四级渐进 `Esc` + 防误丢确认框。
   - **贴图、拼接、设置与更新**：贴图折叠双击展开、右键导出保留贴图标注、系统阴影与透明度徽标；拼接器透明背景棋盘格实时预览；设置页 14 项快捷键完整滚动配置、历史记录开关、目录浏览与文件名预览；更新窗中途关闭立即取消后台下载。
5. **Git 提交与文档规范**：
   - 所有提交严格遵循 AngularJS Git Commit Message Conventions（`refactor(...)` / `fix(...)` / `feat(...)` / `docs(...)` / `test(...)`），且 [`docs/index.md`](./index.md) 与多语种 `README*.md` 完整同步。
