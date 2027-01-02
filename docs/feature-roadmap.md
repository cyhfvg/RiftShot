# RiftShot 功能路线图与 FEAT-01–FEAT-06 编码设计（0.2.7 已交付）

> **关联文档**：存量代码缺陷（Bug）与功能不人性化（UX）审查及修复方案请同步参阅 [`docs/code-review-report.md`](./code-review-report.md)；完整文档导航请参阅 [`docs/index.md`](./index.md)。

---

## 0. 产品能力对标、架构基本法与研发排期总览

### 0.1 与行业标杆产品的能力矩阵对比

对标跨平台与各平台头部成熟截图工具（**CleanShot X**、**Snipaste**、**PixPin**、**Shottr**、**FastStone Capture**、**ShareX**）。下表记录 **RiftShot `0.2.7`** 的当前能力。`FEAT-01`–`FEAT-06` 已在 0.2.x 落地；后文章节保留当时的编码设计与验收方案，不再表示这些能力仍然缺失。

| 核心能力维度 | CleanShot X | Snipaste | PixPin | Shottr | RiftShot (当前 `v0.2.7`) | 规划新增特性编号 |
| :--- | :---: | :---: | :---: | :---: | :---: | :--- |
| 基础选区 / 窗口拾取 / 延时截屏 | ✅ | ✅ | ✅ | ✅ | ✅ | 见审查报告 `BUG-15`/`UX-11` |
| 多图手动队列纵横拼接 | ❌ | ❌ | ✅ | ❌ | ✅ | 已具备（RiftShot 差异化优势） |
| **连续截图智能去重重叠拼接** | ❌ | ❌ | ✅ | ✅ | ✅ | **[FEAT-01](#feat-01)** 已交付 |
| **原生自动滚动长截图** | ✅ | ❌ | ✅ | ✅ | ✅ | **[FEAT-02](#feat-02)** 已交付 |
| **画布原位内联打字 + 对话气泡标注** | ✅ | ✅ | ✅ | ✅ | ✅ | **[FEAT-03](#feat-03)** 已交付 |
| **截图美化衬底（渐变背景/圆角/比例画框）** | ✅ | ❌ | ❌ | ✅ | ✅ | **[FEAT-04](#feat-04)** 已交付 |
| **贴图窗口原位二次标注、折叠与阴影切换** | ✅ | ✅ | ✅ | ✅ | ✅ | **[FEAT-05](#feat-05)** 已交付 |
| **重复上次选区、跨屏无缝选区与开机自启** | ✅ | ✅ | ✅ | ✅ | ✅ | **[FEAT-06](#feat-06)** 已交付 |

### 0.2 研发不可妥协的架构铁律（源自 `AGENTS.md` & `DESIGN.md`）

本规划内所有新增功能的编码设计均严格受以下工程约束统领：
1. **单文件零动态库最高优先级**：所有新特性编译后必须保持 macOS / Windows 单一可执行文件，**严禁引入任何外部 `.dylib` / `.dll` 运行时依赖**，核心图像处理与算法全部以纯 Rust 静态链接实现。
2. **严格模块化与 `< 1000` 行红线**：所有新增代码按职责拆分为独立子模块，每个 `.rs` 与 `.swift` 源文件行数严格控制在 `300 ~ 700` 行，绝不触碰 `1000` 行上限。
3. **`Tracer Bullet`（曳光弹）分层生长**：每个功能点均先用最简设计跑通「Core 算法 → C ABI → 双端薄壳 UI → CLI」最小端到端闭环，验证跑通后再迭代丰富交互细节；绝不做预防性过度抽象，也不留历史兼容包袱。
4. **全量英文函数文档签名契约**：所有新增 Rust / C ABI / Swift 函数均同步提供包含 `# Arguments`、`# Returns`、`# Errors / Exceptions`（及 `unsafe` 的 `# Safety`）、函数职责与 `# Examples` 的完整英文签名文档。
5. **恪守 `DESIGN.md` 视觉语法**：坚持 `#ffffff`/`#f5f5f7` 画廊层级、唯一 `#0066cc` Action Blue 强调色、`300/400/600/700` 字重阶梯与无界面阴影克制美学。

### 0.3 新增功能研发路线图总表（`FEAT-01` ~ `FEAT-06`）

```mermaid
flowchart TD
    M1["Milestone 1: 核心差异化升级<br/>FEAT-01 智能去重拼接 + FEAT-03 内联文字与对话气泡"] --> M2["Milestone 2: 长图采集与视觉美化<br/>FEAT-02 自动滚动长截图 + FEAT-04 截图美化背景画框"]
    M2 --> M3["Milestone 3: 贴图生态与效率工作流闭环<br/>FEAT-05 贴图原位标注与折叠 + FEAT-06 重复选区/跨屏/开机自启"]
```

| 编号 | 功能名称 | 里程碑 | 核心所在层 | 预估新增模块规模 | 核心用户价值 |
| :--- | :--- | :---: | :--- | :--- | :--- |
| [FEAT-01](#feat-01) | 智能去重拼接引擎（Smart Auto-Overlap Stitcher） | **M1** | `riftshot-core::stitch_overlap` + 双端 Stitcher + CLI | Core ~480 行 / 双端各 ~180 行 | 多张连续滚动截屏一键自动识别吸顶栏与重叠区无缝合成长图 |
| [FEAT-02](#feat-02) | 原生自动滚动长截图（Scrolling Capture） | **M2** | 双端滚动帧采集器 + `riftshot-core` 流式拼接会话 | Core ~360 行 / 双端各 ~420 行 | 网页、聊天记录、长代码文件框选一次自动滚屏生成超清长截图 |
| [FEAT-03](#feat-03) | 画布原位内联文字编辑与对话气泡标注（Callout） | **M1** | `riftshot-core::annotate::callout` + 双端透明内联输入框 | Core ~380 行 / 双端各 ~350 行 | 点击画布直接打字所见即所得，支持带可拖拽指向尖角的说明气泡 |
| [FEAT-04](#feat-04) | 截图美化背景衬底与社交分享画框（Beautifier） | **M2** | `riftshot-core::beautify` + Editor 美化抽屉 + CLI | Core ~420 行 / 双端各 ~280 行 | 一键添加渐变/纯色画框、圆角裁切、自适应取色与 `16:9`/`1:1` 社媒比例 |
| [FEAT-05](#feat-05) | 贴图窗口增强（原位轻量标注、阴影边框、折叠胶囊） | **M3** | 双端 `PinWindow` 交互扩展 + Core `AnnotationSession` 复用 | 双端各 ~380 行 | 在置顶参考贴图上直接荧光笔圈重点、滚轮调透明度、双击折叠不挡屏 |
| [FEAT-06](#feat-06) | 效率工作流包（重复上次选区、跨屏无缝选区、开机自启与全热键） | **M3** | `riftshot-core::settings` + 双端热键/启动项/虚拟桌面画布 | Core ~260 行 / 双端各 ~320 行 | 同位置对比截图一键复现、跨两块屏幕拉框、开机静默常驻与全动作热键化 |

---

## 1. 逐项功能研发计划、编码详细设计与功能验收方案

---

<a id="feat-01"></a>
### FEAT-01 智能去重拼接引擎（Smart Auto-Overlap Stitcher）

#### 1. 研发计划（`Tracer Bullet` 分阶段排期）
- **Phase 1（曳光弹最小端到端闭环）**：在 `riftshot-core` 实现基于行特征指纹（Row Luminance + Gradient Hash）与归一化互相关（NCC / SAD）的垂直双图固定头尾剥离 + 重叠高度检测算法，打通 `RiftShot stitch --auto-overlap` CLI 命令并跑通真实网页分屏截图合成。
- **Phase 2（多图序列与双端 Stitcher UI 接入）**：在 macOS `StitchPanel` 与 Windows `stitcher` 参数栏新增 `Smart Overlap（智能去重）` 开关，自动将间距 `gap` 归零并无缝融合相邻帧重叠像素，在预览区用蓝色微光虚线标出识别到的拼接缝。
- **Phase 3（手动接缝微调兜底）**：当遇到纯色大留白或动态轮播图导致自动置信度低于阈值时，允许用户在拼接预览缝上上下拖动微调手柄（`±px` 偏移覆盖），兼顾 95% 全自动与 5% 人工精确兜底。

#### 2. 对应编码详细设计
- **模块拆分（严格 `< 1000` 行）**：
  - 新建 `crates/riftshot-core/src/stitch_overlap/mod.rs`（~260 行）：公开数据结构与多图重叠规划管线。
  - 新建 `crates/riftshot-core/src/stitch_overlap/matcher.rs`（~280 行）：固定吸顶/吸底栏剥离与一维投影哈希 + 二维块 SAD 精配准算法。
  - 修改 `crates/riftshot-core/src/stitch.rs`（当前 641 行 → ~710 行）：集成 `OverlapMode` 渲染分支。
- **核心算法设计**：
  1. **吸顶/吸底固定 UI 自动检测（Sticky Header / Footer Detection）**：对比图像 $A$ 与图像 $B$ 顶部连续行，若前 $H_{\text{top}}$ 行像素均方误差 $\text{MAE} < 3.0$，判定为浏览器/App 固定导航栏（仅在第 1 张图保留顶部 $H_{\text{top}}$，后续图裁去顶部 $H_{\text{top}}$）；同理仅在最后 1 张图保留底部固定状态栏 $H_{\text{bot}}$。
  2. **两级快速重叠搜索**：
     - **粗筛（$O(H)$）**：将每行压缩为 64 维水平均值灰度向量与边缘梯度特征，在有效内容区搜索图像 $A$ 尾部与图像 $B$ 头部的候选重叠高度 $k \in [16, \min(H_A, H_B) - H_{\text{top}} - H_{\text{bot}}]$（忽略纯色低方差行防止空白误匹配）。
     - **精校（Top-8 候选二维像素块核验）**：计算采样列条带的平均绝对差（SAD），选取最小误差且满足 `confidence >= 0.88` 的最佳重叠高度 `overlap_px`，并在接缝 `8px` 带宽内执行线性羽化过渡（Feather Blending）消除微弱抗锯齿差异。
- **核心数据结构与英文函数签名**：
  ```rust
  /// Controls how adjacent images in a stitch queue handle overlapping content.
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
  #[serde(rename_all = "snake_case")]
  pub enum StitchOverlapMode {
      /// Places images edge-to-edge with configured `gap` (classic manual collage).
      #[default]
      None,
      /// Automatically strips sticky headers/footers and deduplicates overlapping scroll regions.
      AutoDeduplicate,
  }

  /// Describes the detected seam geometry between image `index` and `index + 1`.
  #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
  pub struct OverlapSeam {
      /// Sticky header height stripped from the lower image in physical pixels.
      pub sticky_top_px: u32,
      /// Sticky footer height stripped from the upper image in physical pixels.
      pub sticky_bottom_px: u32,
      /// Overlapping content height merged between the two images in physical pixels.
      pub overlap_px: u32,
      /// Normalized match confidence in `0.0..=1.0`.
      pub confidence: f32,
  }

  /// Detects vertical or horizontal scroll overlap between `upper` and `lower` images.
  ///
  /// # Arguments
  /// * `upper` - Earlier frame in capture order.
  /// * `lower` - Subsequent scrolled frame in capture order; must match `upper` along the cross axis after resize.
  /// * `direction` - [`StitchDirection::Vertical`] or [`StitchDirection::Horizontal`].
  ///
  /// # Returns
  /// * `Result<OverlapSeam, RiftShotError>` - Detected sticky chrome bounds, overlap span, and match confidence.
  ///
  /// # Errors / Exceptions
  /// * Returns [`RiftShotError::InvalidDimensions`] when either image has zero width or height.
  ///
  /// # Examples
  /// ```
  /// use riftshot_core::image_buf::RgbaImage;
  /// use riftshot_core::stitch::StitchDirection;
  /// use riftshot_core::stitch_overlap::detect_pair_overlap;
  ///
  /// let a = RgbaImage::new(200, 300).unwrap();
  /// let b = RgbaImage::new(200, 300).unwrap();
  /// let seam = detect_pair_overlap(&a, &b, StitchDirection::Vertical).unwrap();
  /// assert!(seam.confidence >= 0.0);
  /// ```
  pub fn detect_pair_overlap(
      upper: &RgbaImage,
      lower: &RgbaImage,
      direction: StitchDirection,
  ) -> Result<OverlapSeam, RiftShotError>
  ```
- **C ABI 与双端壳层接入**：
  - 交付后的 `StitchConfig` JSON 使用 `"overlap_mode": "off" | "auto"`。下文原始设计稿中的 `"none" | "auto_deduplicate"` 与 `riftshot_stitch_images` 已被现有 `"off" | "auto"` 与 `riftshot_stitch_rgba` / `riftshot_stitch_estimate_json` 取代。
  - 双端 Stitcher 左侧控制栏增加 `Smart Overlap` 胶囊开关（遵循 `DESIGN.md` `#0066cc` 激活态）；开启时自动禁用 `Gap` 步进器并在状态栏展示 `"已自动去重 N 处重叠区域"`。
  - `resources/i18n/*.json` 新增 `stitch.smart_overlap`、`stitch.seam_matched_fmt`、`stitch.seam_low_confidence`。

#### 3. 说明（架构决策与竞品对标）
- 相比 CleanShot X 只能在滚动截屏模式内拼接、无法对已截取的多张历史图做智能去重，RiftShot 将智能重叠算法下沉到 `riftshot-core` 的通用 `Stitcher` 与 CLI 中，不仅自动服务于后续 `FEAT-02` 滚动长截图，还让用户用快捷键 `⌃⌘S` / `Ctrl+Alt+S` 手动连截三屏网页（甚至手机传过来的多张长聊天记录截屏）拖进拼接器即可一键完美去重合成长图，差异化优势极强。

#### 4. 功能验收计划
1. **算法单测**：
   - 合成一张 `800×2400` 含模拟固定 `64px` 顶部导航栏 + `40px` 底部栏的图文画布，按不同滚动步长（重叠 `25%`、`40%`、`65%`）切出 5 张 `800×900` 子图，送入 `AutoDeduplicate` 拼接，断言输出总高度与真实内容高度误差 `<= 1px` 且导航栏只出现 1 次。
   - 纯白背景长文档（大段空白行夹少量文字）防误吸测试，验证低纹理行跳过逻辑生效。
2. **性能指标**：5 张 `2560×1600` Retina 截图重叠计算 + 合成总耗时（Release 模式）`< 65ms`。
3. **CLI 与 GUI 验收**：验证 `RiftShot stitch --inputs s1.png s2.png s3.png --auto-overlap --output long.png` 及双端 Stitcher 面板开关行为一致。

---

<a id="feat-02"></a>
### FEAT-02 原生自动滚动长截图（Scrolling Capture / Long Screenshot）

#### 1. 研发计划（`Tracer Bullet` 分阶段排期）
- **Phase 1（曳光弹最小端到端闭环）**：在 `riftshot-core` 构建有状态的流式增量拼接会话 `ScrollStitchSession`（复用 `FEAT-01` 的 `detect_pair_overlap`，每推入一帧立即增量融合并检测“滚到底部画面不再变化”终止条件）；在 macOS（`CGEventCreateScrollWheelEvent` + `ScreenCaptureKit` 区域帧流）与 Windows（`SendInput` `MOUSEEVENTF_WHEEL` + `BitBlt`/DXGI 区域捕获）打通自动滚屏 → 结束进编辑器闭环。
- **Phase 2（实时长图缩略预览与手动滚轮混合模式）**：在选区右侧浮现符合 `DESIGN.md` 的窄条实时长图生长预览窗；若遇到特殊自定义滚动容器自动滚轮被拦截，无缝支持**用户自己拨动鼠标滚轮/触控板**由采集器按帧率被动抓帧拼接（CleanShot X 同款高可靠双模方案）。
- **Phase 3（异常保护与最大长度熔断）**：加入横向偏移校正、动态 GIF/视频区域抗干扰掩码、最大高度熔断（如 `32,000px` 或 `256 MB` 内存预算保护）以及随时点击/按 `Esc`/`Enter` 立即收尾保存。

#### 2. 对应编码详细设计
- **模块拆分（严格 `< 1000` 行）**：
  - 新建 `crates/riftshot-core/src/scroll_capture.rs`（~360 行）：跨平台流式帧接收状态机、触底静止检测、丢失同步（滚太快无重叠）告警与增量画布增长。
  - 新建 `crates/riftshot-core/src/ffi/scroll_ffi.rs`（~210 行）：导出 `RiftShotScrollSession` C ABI 生命周期。
  - 新建 `macos/RiftShotMac/ScrollingCaptureController.swift`（~420 行）：非阻塞穿透选区框、平滑滚轮事件注入、实时右侧预览条。
  - 新建 `crates/riftshot-win-shell/src/scroll_capture/mod.rs`（~430 行）：`WS_EX_TRANSPARENT` 镂空瞄准红框 + 定时器滚轮注入与 GDI 区域抓帧。
- **核心流式会话 API 与英文函数签名**：
  ```rust
  /// Outcome reported after feeding one newly captured viewport frame into [`ScrollStitchSession`].
  #[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
  pub enum ScrollFrameStatus {
      /// Frame was successfully matched and appended; returns updated total stitched height.
      Appended { total_height: u32, added_px: u32 },
      /// Frame is identical to the previous frame (page reached bottom or has not scrolled yet).
      Stationary { consecutive_stationary: u32 },
      /// User scrolled faster than viewport height leaving zero overlap; keeps prior progress intact.
      OverlapLost,
      /// Reached safe height/memory ceiling (`MAX_SCROLL_HEIGHT_PX`); session should finalize cleanly.
      ReachedLimit { total_height: u32 },
  }

  /// Stateful incremental vertical stitcher powering real-time scrolling capture.
  #[derive(Debug)]
  pub struct ScrollStitchSession { /* incremental tail strip + stitched chunks */ }

  impl ScrollStitchSession {
      /// Creates a new scrolling capture session seeded with the initial viewport frame.
      ///
      /// # Arguments
      /// * `initial_frame` - First cropped RGBA8 frame of the target scroll container.
      /// * `max_height_px` - Safety ceiling in physical pixels (clamped to `1024..=32768`).
      ///
      /// # Returns
      /// * `Result<Self, RiftShotError>` - Initialized streaming session.
      ///
      /// # Errors / Exceptions
      /// * Returns [`RiftShotError::InvalidDimensions`] if `initial_frame` is smaller than `32x32`.
      ///
      /// # Examples
      /// ```
      /// use riftshot_core::image_buf::RgbaImage;
      /// use riftshot_core::scroll_capture::ScrollStitchSession;
      ///
      /// let first = RgbaImage::new(400, 600).unwrap();
      /// let session = ScrollStitchSession::new(first, 16384).unwrap();
      /// assert_eq!(session.current_height(), 600);
      /// ```
      pub fn new(initial_frame: RgbaImage, max_height_px: u32) -> Result<Self, RiftShotError>

      /// Processes the next captured viewport frame and incrementally extends the stitched canvas.
      ///
      /// # Arguments
      /// * `next_frame` - Newly captured RGBA8 region of identical width and height as `initial_frame`.
      ///
      /// # Returns
      /// * `Result<ScrollFrameStatus, RiftShotError>` - Incremental status for HUD feedback and auto-stop logic.
      ///
      /// # Errors / Exceptions
      /// * Returns [`RiftShotError::InvalidDimensions`] when frame dimensions change mid-capture.
      ///
      /// # Examples
      /// ```
      /// # use riftshot_core::image_buf::RgbaImage;
      /// # use riftshot_core::scroll_capture::{ScrollStitchSession, ScrollFrameStatus};
      /// let frame = RgbaImage::new(400, 600).unwrap();
      /// let mut session = ScrollStitchSession::new(frame.clone(), 16384).unwrap();
      /// assert!(matches!(session.push_frame(&frame).unwrap(), ScrollFrameStatus::Stationary { .. }));
      /// ```
      pub fn push_frame(&mut self, next_frame: &RgbaImage) -> Result<ScrollFrameStatus, RiftShotError>
  }
  ```
- **C ABI 符号（追加至 `riftshot_core.h`）**：
  - `riftshot_scroll_session_new`、`riftshot_scroll_session_push_frame`、`riftshot_scroll_session_finish_rgba`、`riftshot_scroll_session_free`。
- **双端交互入口与 `DESIGN.md` 视觉**：
  - 在选区 Overlay 底部胶囊工具栏新增 `Scroll（长截图）` 按钮（位于 `Stitch+` 旁），同时在菜单栏/托盘增加直接入口。
  - 点击 `Scroll` 后，全屏冻屏遮罩切换为**选区内部镂空穿透（实时真画面）+ 选区外暗化边框**，右侧悬浮 `96pt` 宽深色托盘实时渲染向下生长的长图缩略图与当前像素高度（如 `1280 × 6420 px`）及 `[完成 Done]` 蓝色主按钮。连续 4 帧返回 `Stationary` 时自动优雅收尾并送入 Editor 或直接保存。

#### 3. 说明（架构决策与竞品对标）
- 纯自动滚轮注入在某些 Electron 自定义虚拟列表或权限受限窗口下可能滚不动，而 CleanShot X 广受好评的秘诀正是**“自动平滑滚轮 + 用户手动滚轮双模同构”**——底层 `ScrollStitchSession` 只认画面像素流变化，自动滚得动就全自动到底，滚不动提示用户手搓触控板/滚轮照样丝滑实时接长图，鲁棒性达到 100%。

#### 4. 功能验收计划
1. **核心状态机单测**：测试正常匀速推进、停顿 2 帧后继续推进、到底连续静止 4 帧触发自动停止、跨度过大触发 `OverlapLost` 提示放慢滚动且不破坏已拼好上半部分、达到 `max_height_px` 安全封顶不 OOM。
2. **双端真机场景验收**：分别对长网页（含吸顶 Header 与右下角悬浮客服图标）、VS Code 长代码文件、飞书/微信长聊天记录执行滚动长截图，检查接缝处文字无断行、无重影、无错位。

---

<a id="feat-03"></a>
### FEAT-03 画布原位内联文字编辑与对话气泡标注（Inline WYSIWYG Text & Callout Bubble Tool）

#### 1. 研发计划（`Tracer Bullet` 分阶段排期）
- **Phase 1（画布原位无弹窗内联打字曳光弹）**：废除打断视线的独立模态输入弹窗（`EditorTextPrompt` / `prompt_text_dialog`），在 macOS 画布点击处直接挂载透明无边框 `NSTextView` 子视图、在 Windows 画布挂载透明自绘/子类化多行编辑浮层，实现“点哪打哪、实时折行、点击画布外部自动落盘”的原生所见即所得输入体验。
- **Phase 2（新增 `Callout` 对话气泡 / 指向引线标注工具）**：在 `riftshot-core` 的 `AnnotationKind` 新增 `Callout` 变体（圆角矩形文本框 + 可 360° 自由拖拽指向任意按钮的三角形尖角尾巴 `tail_tip: Point2D`），一次绘制完成“箭头 + 文字框”两步动作。
- **Phase 3（丰富文字视觉预设）**：提供 **纯净无底（带可选 1.5px 高反差描边防花底看不清）**、**主题实心胶囊（`#0066cc` / 警示红底白字）**、**白瓷卡片（`#ffffff` + `#d2d2d7` 细描边）** 三种一键预设。

#### 2. 对应编码详细设计
- **模块拆分（严格 `< 1000` 行）**：
  - 新建 `crates/riftshot-core/src/annotate/callout.rs`（~320 行）：计算圆角气泡主体与指向尖角（自动吸附最近边并裁剪合并外轮廓 SDF 抗锯齿渲染与点击命中测试）。
  - 修改 `crates/riftshot-core/src/annotate/mod.rs`：在 `AnnotationKind` 增加 `Callout` 变体与 `TextBoxStyle` 枚举。
  - 新建 `macos/RiftShotMac/InlineTextEditorOverlay.swift`（~260 行）与 `crates/riftshot-win-shell/src/editor/inline_text.rs`（~310 行）：管理画布坐标与屏幕缩放比同步的原位多行文本输入控件（`Esc` 取消、`⌘+Enter`/`Ctrl+Enter` 或点击外部确认提交，`Enter` 正常换行）。
- **核心几何与光栅化接口（附完整英文函数签名）**：
  ```rust
  /// Visual background & contrast treatment shared by `Text` and `Callout` annotations.
  #[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
  #[serde(rename_all = "snake_case")]
  pub enum TextBoxStyle {
      /// Transparent background with subtle high-contrast text halo for legibility over any wallpaper.
      #[default]
      TransparentHalo,
      /// Solid accent pill (`fill_color`) with high-contrast foreground text.
      SolidPill,
      /// Crisp `#FFFFFF` card with `1px` hairline border.
      LightCard,
  }

  /// Computes the triangular pointer base vertices on `box_rect` pointing smoothly toward `tail_tip`.
  ///
  /// Clamps the base segment away from the rounded corners so the speech tail joins the bubble seamlessly.
  ///
  /// # Arguments
  /// * `box_rect` - Bubble body rectangle `(x, y, width, height)` in image pixels.
  /// * `corner_radius` - Bubble corner radius in pixels.
  /// * `tail_tip` - Target point in image pixels that the callout arrow points at.
  /// * `base_width` - Width of the tail attachment along the bubble edge in pixels.
  ///
  /// # Returns
  /// * `Option<(Point2D, Point2D)>` - Two base attachment points on the bubble perimeter, or `None` when `tail_tip` lies inside `box_rect`.
  ///
  /// # Errors / Exceptions
  /// * None.
  ///
  /// # Examples
  /// ```
  /// use riftshot_core::annotate::{Point2D, callout::compute_callout_tail_base};
  ///
  /// let base = compute_callout_tail_base((100.0, 100.0, 160.0, 60.0), 8.0, Point2D::new(50.0, 130.0), 16.0);
  /// assert!(base.is_some());
  /// ```
  pub fn compute_callout_tail_base(
      box_rect: (f32, f32, f32, f32),
      corner_radius: f32,
      tail_tip: Point2D,
      base_width: f32,
  ) -> Option<(Point2D, Point2D)>
  ```
- **交互细节设计**：
  - 选择 `Callout` 工具时：从目标按钮按下拖向空白处，起点自动成为 `tail_tip` 尖角指向点，终点自动展开气泡并立即激活原位光标等待打字。
  - 在 `Select` 模式下选中 `Callout` 时：除气泡本体 8 个缩放控制点外，`tail_tip` 尖端渲染独立蓝色圆点手柄（`ResizeHandle::CalloutTip`），随时自由拖动改指其他控件。

#### 3. 说明（架构决策与竞品对标）
- 技术文档与排障截图中 70% 的标注都是“一根箭头 + 一句说明”。`Callout` 对话气泡将原本需要频繁切换 `Arrow` 和 `Text` 两个工具、分别对齐颜色位置的繁琐操作浓缩为**一拖即写**，配合原位无弹窗输入，效率直接翻倍。

#### 4. 功能验收计划
1. **几何与渲染单测**：验证 `tail_tip` 围绕气泡上/下/左/右及四角 360° 旋转一周时，尖角根部始终平滑贴合直边不刺破圆角；当 `tail_tip` 拖入气泡内部时自动隐藏尾巴退化为圆角矩形。
2. **双端内联输入验收**：测试 `50%`、`100%`、`200%` 画布缩放比下原位输入框字号位置与落盘后位图 **0 像素跳变**；双击已有 `Text` 或 `Callout` 原地进入光标编辑态。

---

<a id="feat-04"></a>
### FEAT-04 截图美化背景衬底与社交分享画框（Background Beautifier & Aspect Frame）

#### 1. 研发计划（`Tracer Bullet` 分阶段排期）
- **Phase 1（曳光弹最小端到端闭环）**：在 `riftshot-core` 实现纯 Rust 高性能画框美化合成器 `beautify_image`（支持可调四周内边距 `padding`、截图本体圆角裁切 `inset_radius`、柔和投影层、6 款符合 `DESIGN.md` 审美的精选线性/径向网格渐变预设与纯色衬底），打通 CLI `RiftShot beautify` 与编辑器面板开关。
- **Phase 2（智能自适应取色与固定社媒画幅比）**：提取原截图四边主色调自动生成和谐背景衬底（Auto-Adaptive Backdrop），并支持 `Auto`、`16:9`（PPT/B站/YouTube）、`4:3`（小红书/文档）、`1:1`（正方形卡片）居中画幅锁定与对齐位置（居中/贴底展示窗口顶部留白）。
- **Phase 3（非破坏性实时调节）**：将 `CanvasFrameConfig` 作为 `AnnotationSession` 的独立非破坏性画框层（不破坏原始截图与矢量标注坐标，随时可调大/调小内边距甚至关掉衬底恢复原图）。

#### 2. 对应编码详细设计
- **模块拆分（严格 `< 1000` 行）**：
  - 新建 `crates/riftshot-core/src/beautify/mod.rs`（~260 行）：`BeautifyConfig`、`AspectPreset`、`BackdropFill` 定义与画幅布局计算。
  - 新建 `crates/riftshot-core/src/beautify/render.rs`（~310 行）：抗锯齿圆角遮罩裁切、抖动防色带（Dithered Gradient）渐变背景生成、3-pass 高斯环境柔和投影合成。
  - 修改 `crates/riftshot-core/src/annotate/session.rs`：挂载 `frame_config: Option<BeautifyConfig>`，在最终 `render_composited()` 尾部套用画框包装，使内部标注像素坐标始终锚定在原截图局部系中零偏移。
  - 新建双端紧凑弹出面板 `EditorBeautifyPopover.swift` / `editor/beautify_panel.rs`（各 ~250 行）。
- **核心配置与函数签名**：
  ```rust
  /// Backdrop fill specification for screenshot beautification frames.
  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  #[serde(tag = "kind", rename_all = "snake_case")]
  pub enum BackdropFill {
      /// Solid RGBA color fill.
      Solid { color: RgbaColor },
      /// Two-stop or three-stop linear gradient at `angle_deg` with ordered dithering to prevent 8-bit banding.
      LinearGradient {
          stops: Vec<(f32, RgbaColor)>,
          angle_deg: f32,
      },
      /// Automatically sampled dominant edge palette derived from the source screenshot.
      AutoAdaptive,
  }

  /// Non-destructive framing and backdrop configuration applied around the annotated screenshot.
  #[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
  pub struct BeautifyConfig {
      /// Minimum outer padding around the screenshot in pixels (`0..=240`).
      pub padding_px: u32,
      /// Rounded corner radius applied to the inner screenshot (`0..=64`).
      pub corner_radius_px: u32,
      /// Soft ambient drop shadow blur radius beneath the inset screenshot (`0` disables shadow).
      pub shadow_blur_px: u32,
      /// Optional target output aspect ratio (`(width_units, height_units)` such as `(16, 9)`).
      pub aspect_ratio: Option<(u32, u32)>,
      /// Background fill style.
      pub fill: BackdropFill,
  }

  /// Wraps `source` inside the configured rounded inset, soft elevation shadow, and aspect-locked backdrop.
  ///
  /// Applies spatial Bayer dithering (`±0.5 LSB`) on gradients so large retina backdrops exhibit zero color banding.
  ///
  /// # Arguments
  /// * `source` - Annotated foreground RGBA8 screenshot.
  /// * `config` - Framing, corner radius, shadow, and backdrop parameters.
  ///
  /// # Returns
  /// * `Result<RgbaImage, RiftShotError>` - Framed RGBA8 image ready for export.
  ///
  /// # Errors / Exceptions
  /// * Returns [`RiftShotError::AllocationLimitExceeded`] if the expanded canvas exceeds `MAX_IMAGE_BYTES`.
  ///
  /// # Examples
  /// ```
  /// use riftshot_core::beautify::{BeautifyConfig, BackdropFill, render_beautified};
  /// use riftshot_core::image_buf::{RgbaColor, RgbaImage};
  ///
  /// let shot = RgbaImage::filled(320, 200, RgbaColor::white()).unwrap();
  /// let cfg = BeautifyConfig {
  ///     padding_px: 32,
  ///     corner_radius_px: 12,
  ///     shadow_blur_px: 16,
  ///     aspect_ratio: None,
  ///     fill: BackdropFill::Solid { color: RgbaColor::new(245, 245, 247, 255) },
  /// };
  /// let out = render_beautified(&shot, &cfg).unwrap();
  /// assert_eq!((out.width(), out.height()), (384, 264));
  /// ```
  pub fn render_beautified(source: &RgbaImage, config: &BeautifyConfig) -> Result<RgbaImage, RiftShotError>
  ```

#### 3. 说明（架构决策与竞品对标）
- CleanShot X 与 Shottr 最出圈的口碑功能之一就是“随手截一张简陋的代码块或弹窗，点一下美化衬底立刻变成可直接发公众号、X/Twitter、周报 PPT 的精美宣传图”。把 `BeautifyConfig` 放在 `AnnotationSession` 合成管线最外层而非直接修改 `base_image`，保证了用户随时能关掉背景或换渐变色而绝不裁坏原图。

#### 4. 功能验收计划
1. **单测**：验证 `aspect_ratio: Some((16, 9))` 下输出图像严格满足 `width * 9 == height * 16`（±1px 整数对齐），验证圆角外侧像素精确等于衬底色、渐变色阶平滑无断层。
2. **性能与双端验收**：对 `2880×1800` 截图开启渐变 + 圆角 + 阴影，合成耗时 `< 35ms`；双端切换 6 款内置画廊渐变（Silver Mist、Gallery Parchment、Action Cobalt、Graphite Studio、Sunset Silk、Auto Adaptive）实时预览顺畅。

---

<a id="feat-05"></a>
### FEAT-05 贴图窗口增强工作流（Pin-Markup 原位轻量标注、阴影/描边切换、滚轮透明度与双击胶囊折叠）

#### 1. 研发计划（`Tracer Bullet` 分阶段排期）
- **Phase 1（视觉质感与滚轮修饰键升级）**：为双端贴图窗口（`PinWindow.swift` / `pin.rs`）补齐 `1px` 高反差精致外描边（防止白底贴图贴在白底网页上完全找不到边界）与可选窗口悬浮投影开关；支持 **`⌘/Ctrl + 鼠标滚轮` 无级平滑调节透明度（`15% ~ 100%`）**（直接滚轮仍为无级缩放大小，与 Snipaste 经典手感 100% 对齐）。
- **Phase 2（双击标题栏折叠为迷你悬浮胶囊 & 贴图组管理）**：当桌面贴了 4~5 张参考接口文档暂时挡视野时，按 `M` 或双击顶部悬浮条将贴图原地折叠为一个 `140×28pt` 的紧凑标题缩略胶囊（再次双击瞬间展开回原尺寸原位置）。
- **Phase 3（原位轻量画笔/荧光笔批注）**：右键或悬停工具条点「原位标注」即可直接在贴图窗口上用荧光笔涂重点、画方框与箭头（无需销毁贴图转跳大编辑器窗口），并支持 `⌘Z` / `Ctrl+Z` 撤销贴图上的涂鸦。

#### 2. 对应编码详细设计
- **模块拆分（严格 `< 1000` 行）**：
  - 注意当前 `macos/RiftShotMac/PinWindow.swift` 已达 `1060` 行、`crates/riftshot-win-shell/src/pin.rs` 已达 `874` 行。按 [`BUG-18`](./code-review-report.md#bug-18) 先行拆分：
    - macOS 拆分为 `PinWindowController.swift`（窗口/缩放/折叠状态，~420 行）、`PinOverlayBar.swift`（悬停微型工具条与右键菜单，~280 行）、`PinInlineAnnotator.swift`（挂载 `CoreSession` 原位涂鸦，~260 行）。
    - Windows 拆分为 `pin/mod.rs`（生命周期，~380 行）、`pin/paint.rs`（描边与折叠胶囊自绘，~280 行）、`pin/interact.rs`（缩放/`Ctrl+滚轮`透明度/原位标注手势，~320 行）。
- **核心交互状态模型**：
  - 正常滚轮：`scale = (scale * 1.1).clamp(0.15, 5.0)`。
  - `Ctrl` (Win) / `⌘` (macOS) + 滚轮：`opacity_pct = (opacity_pct ± 5).clamp(15, 100)`，实时在贴图右上角浮现 `0.6s` 微型百分比角标（如 `Opacity 65%`）。
  - 边框样式：默认围绕贴图外沿绘制 `1px` `#0066cc`（选中聚焦时）或 `#00000024`（非聚焦时）清晰分界线，彻底解决“白底截图贴在白底文档上融为一体找不到边”的痛点。

#### 3. 说明（架构决策与竞品对标）
- Snipaste 之所以成为程序员写代码对设计稿、财务对账单的高频利器，全靠极致的贴图手感：特别是“白底防丢描边”、“`Ctrl+滚轮` 半透明叠在代码编辑器上临摹对照 UI 像素误差（Pixel-Perfect Overlay Check）”以及“一键折叠收起”。这三项补齐后，RiftShot 贴图体验将直接追平行业标杆。

#### 4. 功能验收计划
1. 截取一块纯白背景区域点击 `Pin` 贴在纯白记事本背景上，验证 `1px` 分界描边清晰可见、四角边缘可轻松抓握缩放。
2. 按住 `⌘`/`Ctrl` 滚动滚轮，验证贴图从 `100%` 丝滑过渡到 `15%` 透明度，再开启「鼠标穿透（Click-Through）」，可在半透明设计稿下方直接敲代码或调 CSS 像素对齐。
3. 折叠贴图为迷你胶囊后拖到屏幕边角，再次双击验证精确恢复原缩放比与原图像内容。

---

<a id="feat-06"></a>
### FEAT-06 效率工作流包：重复上次选区截图、跨显示器无缝选区、开机自启与全动作全局热键矩阵

#### 1. 研发计划（`Tracer Bullet` 分阶段排期）
- **Phase 1（开机自启 + 全动作自定义全局快捷键矩阵）**：
  - 在 `AppSettings` 与双端设置面板补齐「登录时自动启动（Launch at Login）」（macOS 13+ 使用官方免 Helper 包的 `SMAppService.mainApp.register()`，单文件 `.app` 原生支持；Windows 写入当前用户注册表 `HKCU\Software\Microsoft\Windows\CurrentVersion\Run\RiftShot`，无需管理员 UAC 提权）。
  - 将全局可自定义快捷键从目前的 2 个（区域编辑、区域拼接）扩展至 **6 大高频直达动作**：`区域截图`、`区域加入拼接队列`、`重复上次选区截图`、`窗口/控件拾取`、`滚动长截图`、`区域直接贴图 (Quick Pin)`（以及 `粘贴剪贴板为贴图`）。
- **Phase 2（记忆并重复上次选区 `Repeat Last Region`）**：
  - 在 `riftshot-core` 持久化最近一次成功截屏的显示器标识与逻辑归一化选区矩形 `last_capture_region`：用户制作对比图（如改前 vs 改后 UI 对比、不同参数下的图表对比）时，按下快捷键一键截取**完全相同坐标与像素尺寸**的新画面（或进入 Overlay 默认预选中上次选区框，敲回车即得同尺寸截图）。
- **Phase 3（跨多显示器虚拟桌面无缝选区）**：
  - 解除当前 `capture_math` 将单次拖拽钳制在起始单块显示器 `bounds` 内的限制，引入统一虚拟桌面坐标系（Virtual Desktop Space）与跨屏混合 DPI 物理拼接合成，允许用户从左屏拖到右屏一次性框选横跨两块显示器的超宽对比画面。

#### 2. 对应编码详细设计
- **模块拆分（严格 `< 1000` 行）**：
  - 新建 `crates/riftshot-core/src/virtual_desktop.rs`（~260 行）：多显示器拓扑矩形求交、以最高 DPI 显示器为基准重采样拼接跨屏截取区域。
  - 修改 `crates/riftshot-core/src/settings/mod.rs` & `shortcuts.rs`：扩展 `ShortcutAction` 枚举、增加 `launch_at_login: bool` 与 `last_region: Option<SavedCaptureRegion>`。
  - 新建 `macos/RiftShotMac/LaunchAtLoginManager.swift`（~95 行）与 `crates/riftshot-win-shell/src/autostart.rs`（~130 行，使用 `Win32_System_Registry` `RegSetValueExW` / `RegDeleteValueW`）。
- **核心跨屏裁剪与重复选区签名**：
  ```rust
  /// Descriptor for one physical monitor participating in a multi-monitor virtual desktop capture.
  #[derive(Debug, Clone)]
  pub struct MonitorFrame<'a> {
      /// Monitor bounds in global virtual-desktop logical coordinates (`pt` / DIPs).
      pub logical_bounds: LogicalRect,
      /// Backing pixel scale factor (`1.0`, `1.5`, `2.0`, etc.).
      pub scale_factor: f64,
      /// Frozen physical RGBA8 screenshot captured from this monitor.
      pub image: &'a RgbaImage,
  }

  /// Crops a selection rectangle that may span across two or more monitors with differing DPI scales.
  ///
  /// Renders onto a unified canvas scaled to the maximum `scale_factor` among intersected monitors so
  /// HiDPI text never loses sharpness when a selection straddles a Retina + 1080p boundary.
  ///
  /// # Arguments
  /// * `selection` - Global virtual-desktop selection rectangle in logical coordinates.
  /// * `monitors` - Frozen monitor frames covering the desktop topology.
  ///
  /// # Returns
  /// * `Result<RgbaImage, RiftShotError>` - Seamlessly composited RGBA8 crop across monitor boundaries.
  ///
  /// # Errors / Exceptions
  /// * Returns [`RiftShotError::EmptySelection`] if `selection` does not intersect any monitor.
  ///
  /// # Examples
  /// ```
  /// use riftshot_core::capture_math::{LogicalRect, NormalizedRect};
  /// use riftshot_core::image_buf::RgbaImage;
  /// use riftshot_core::virtual_desktop::{MonitorFrame, crop_virtual_desktop_selection};
  ///
  /// let img_left = RgbaImage::new(1920, 1080).unwrap();
  /// let img_right = RgbaImage::new(1920, 1080).unwrap();
  /// let monitors = [
  ///     MonitorFrame { logical_bounds: LogicalRect::new(0.0, 0.0, 1920.0, 1080.0), scale_factor: 1.0, image: &img_left },
  ///     MonitorFrame { logical_bounds: LogicalRect::new(1920.0, 0.0, 1920.0, 1080.0), scale_factor: 1.0, image: &img_right },
  /// ];
  /// let sel = NormalizedRect::new(1800.0, 100.0, 240.0, 200.0).unwrap();
  /// let out = crop_virtual_desktop_selection(sel, &monitors).unwrap();
  /// assert_eq!((out.width(), out.height()), (240, 200));
  /// ```
  pub fn crop_virtual_desktop_selection(
      selection: NormalizedRect,
      monitors: &[MonitorFrame<'_>],
  ) -> Result<RgbaImage, RiftShotError>
  ```

#### 3. 说明（架构决策与竞品对标）
- **开机自启**是一款菜单栏/系统托盘常驻效率工具成为主力日用工具的必备基础设施（用户无需每次开机手动去点一次图标）；
- **重复上次选区**让写技术博客、做 Bug 修复前后对比图、录多步教程插图的用户彻底告别“每次截图宽高差几个像素导致排版参差不齐”的痛点；
- **跨屏混合 DPI 最高倍率对齐**确保横跨笔记本 2x 内屏与外接 1x 显示器截图时，Retina 侧像素保持 100% 原生锐度。

#### 4. 功能验收计划
1. **跨屏混合 DPI 单测**：构造左屏 `2x` (`1440×900` 逻辑 / `2880×1800` 物理) + 右屏 `1x` (`1920×1080` 逻辑 / `1920×1080` 物理)，框选横跨交界处的 `400×300` 逻辑矩形，断言输出物理尺寸为 `800×600`（按最高 `2.0x` 对齐）且交界线像素严丝合缝零错位。
2. **重复选区实测**：框选一块 `640×480` 区域保存 → 修改页面文字 → 按「重复上次选区」热键 → 验证新生成截图尺寸严格等于 `640×480` 且坐标分毫不差。
3. **开机自启验收**：双端勾选「开机自启」观察系统登录项 / `HKCU\...\Run` 注册成功，取消勾选后干净移除无残留注册表项。

---

## 2. 新特性研发质量保障与文档同步矩阵

根据 [`AGENTS.md`](../AGENTS.md) 工程准则，上述每一个 `FEAT-01` ~ `FEAT-06` 功能模块在合入主干时，必须同步完成以下交付物闭环：

| 交付检查项 | 强制标准与对应文件路径 |
| :--- | :--- |
| **单文件零动态库验证** | 编译产物仅含单一 `RiftShot` / `RiftShot.exe`，严禁引入任何外部 `.dylib` / `.dll`，严禁使用 Cargo vendor patch |
| **单源码文件行数门禁** | 所有新增与修改的 `.rs` 和 `.swift` 源文件均严格 `<= 1000` 行（目标控制在 `<= 750` 行） |
| **英文函数签名规范** | 100% 新增及修改函数均具备完整英文文档注释（含入参、返回值、异常/安全性说明、核心职责与可编译 Doctest 调用示例） |
| **多语言 `i18n` 同步** | [`resources/i18n/en.json`](../resources/i18n/en.json)、[`zh-CN.json`](../resources/i18n/zh-CN.json)、[`zh-TW.json`](../resources/i18n/zh-TW.json)、[`ja.json`](../resources/i18n/ja.json) 四语种词条同步增补且编译期零缺失 |
| **工程文档全量同步** | 同步更新 [`docs/index.md`](./index.md)、[`docs/architecture.md`](./architecture.md)、[`docs/ffi-abi.md`](./ffi-abi.md)、[`docs/user-guide.md`](./user-guide.md) 以及四语种 [`README.md`](../README.md) / [`README.zh-CN.md`](../README.zh-CN.md) / [`README.zh-TW.md`](../README.zh-TW.md) / [`README.ja.md`](../README.ja.md) |
| **提交规范与全量门禁** | 采用 AngularJS Git Commit 规范（如 `feat(stitch): add auto-overlap scroll deduplication`），并通过 `scripts/pre_commit_check.sh` 与 `scripts/win_ci_loop.sh` 双平台全绿验收 |
