# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md) | [繁體中文](./README.zh-TW.md) | [日本語](./README.ja.md)

**清晰擷取，疾速標註，自在長圖拼接。**

**RiftShot** 是一款單一執行檔、跨平台的輕量螢幕截圖、標註與多圖拼接工具，採用 **「極薄原生殼層（macOS / Windows）+ 共享純 Rust 核心庫（`riftshot-core`）」** 架構設計。

> **說明**：此應用程式是使用 AI 生成編寫。

<p align="center">
  <img src="./resources/Windows/png/icon_256x256.png" alt="RiftShot" width="128">
</p>

## 核心特性

- **單一執行檔建置、內嵌多尺寸應用圖示、零外部動態連結庫**：
  - 不依賴 Electron、瀏覽器核心或第三方 `libwebp` / `libjpeg` / `OpenSSL` 動態庫。
  - 編譯期內嵌 macOS（`AppIcon.icns`，`16`–`1024` px）與 Windows（`app_icon.ico`，`16`–`256` px）完整多解析度圖示，自動套用至 `.exe` / `.app`、選單列 / 系統匣、視窗標題列與「關於」視窗。
- **內建多語系國際化（`i18n`，預設英文）與編譯期擴充預留**：
  - 原生內建 **English（`en`，預設）**、**简体中文（`zh-CN`）**、**繁體中文（`zh-TW`）**、**日本語（`ja`）** 四種介面語言，支援於選單列 / 系統匣或設定視窗即時切換。
  - `crates/riftshot-core/build.rs` 提供編譯期語系自動探索與 `RIFTSHOT_EXTRA_LOCALES_DIR` 預留方案（未翻譯鍵值自動回退至 `en`），日後新增語言僅需在 `resources/i18n/` 放入 `<code.json>` 重新編譯即可。
- **可自訂鍵盤快捷鍵**：
  - macOS 與 Windows 雙平台皆提供點擊錄製式「設定與快捷鍵」視窗（同時支援 `RiftShot settings` CLI），可自由修改七個全域動作熱鍵（區域擷取、擷取並加入拼接、重複上次選區、視窗擷取、捲動長擷取、快速貼圖、貼圖剪貼簿圖片）、編輯器快捷鍵與選區吸色鍵，具備衝突檢查與系統熱鍵即時重新綁定。
- **多螢幕與高 DPI 精準矩形選區擷取**：
  - 統一處理邏輯座標與實體像素換算，完整支援 macOS Retina（`2x`/`3x`）與 Windows Per-Monitor DPI v2（`125%`/`150%`/`175%`）。
  - 支援任意方向拖曳框選、八方向控制點縮放、方向鍵 `1px`（`Shift+方向鍵` `10px`）微調、空白鍵平移、選區完成後自動呈現的靠右對齊懸浮功能列（拖曳框選時自動隱藏不遮擋，內建置中對齊的 `編輯` / `複製` / `拼接+` / `儲存` / `貼圖` / `取消` 按鈕）、實體像素尺寸徽章、`9×9` 放大鏡與 `#RRGGBB` 色彩吸管。
  - **延時截圖**：依設定中的凍結延時（`0` / `3` / `5` / `10` 秒，預設 `3` 秒）倒數，視窗關閉後再凍結桌面並拖曳框選。倒數期間按 `Esc` 取消。
  - **視窗截圖**與**控制項截圖**：凍結桌面後反白指標下最前面的視窗或控制項，單擊或按 Enter 確認。
  - **重複上次選區**會帶著上次的矩形重新開啟選取遮罩；**捲動長截圖**只需框選一次，程式注入滾輪事件逐屏擷取並依重疊區自動去重拼接，直到內容不再捲動後在編輯器中開啟長圖。若擷取寬度發生變化，會提示寬度已變並停止，而不會把該幀當成未變化畫面。
  - **貼圖**：確認後的截圖附帶 `1px` 細邊框釘在螢幕最前。游標懸停顯示標題列，可拖曳移動，穿透點擊時仍可右鍵；`⌘`/`Ctrl`+滾輪以 `5%` 步進調整透明度（`15`–`100%`）並短暫顯示百分比徽章，一般滾輪仍為縮放；雙擊標題列或按 `M` 摺疊為 `140×28pt` 膠囊，展開後回到原本位置與縮放；按 `H`/`R`/`A` 可直接在貼圖上用螢光筆、方框或箭頭原位標註（`⌘Z`/`Ctrl+Z` 復原最近一筆，`Esc` 離開標註模式，複製與儲存輸出合成後的像素）；右鍵選單可切換投影陰影並選擇透明度（`100`/`80`/`60`/`40`/`20%`）；拖曳邊緣或角落可縮放，指標距邊框 `6px` 內會變成縮放游標。右鍵可切換穿透點擊、選擇透明度（`100`/`80`/`60`/`40`/`20%`），或複製、儲存、編輯。關閉與「關閉全部貼圖」只關閉貼圖視窗，不結束 RiftShot。當有貼圖開啟時，macOS 選單列/Dock 與 Windows 系統匣亦提供「解鎖穿透貼圖」與「關閉全部貼圖」。
  - **截圖歷史**：預設關閉。開啟「保留本機截圖歷史」後，依設定中的筆數保留最近截圖（預設 20，範圍 `0`–`100`），檔名為 `riftshot-YYYYMMDD_HHMMSS.png`，可從選單列或系統匣開啟。
  - **快速儲存**：確認後的截圖依本機本地時間寫入設定中的儲存目錄（目錄為空時使用 `Pictures/RiftShot`，預設範本 `RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}`，支援 `{index}` 自動避重）。
  - **貼上、可復原裁剪與變換、多選操作**：可把剪貼簿圖片（`PNG`、24/32 位元 `CF_DIB` 或複製的圖片檔）貼進編輯器或拼接佇列；裁剪工具拖曳裁切、按 `⌘R` / `Ctrl+R` 順時針旋轉 90 度、按 `⌘F` / `Ctrl+F` 水平翻轉皆支援單步復原。Windows 和 macOS 上拖到截圖最外沿時，可以包含最後一行和最後一列像素。從該邊緣或最後一像素內開始的 Shift 約束裁剪、形狀、直線或箭頭會留在截圖範圍內。點擊空心矩形或橢圓內部即可選取。Shift 點選可多選標註。Windows 上，開啟 Beautify 後用選擇工具拖曳標註，或按住 Shift 拖曳第二個標註時，繪製像素會跟隨指標，放開或失去滑鼠擷取後仍停在最終位置。單選時縮放控制點落在虛線選框上，繪製完成後不必切回選擇工具即可立刻看到控制點；懸停控制點或邊框會切換對應游標。Windows 上，控制點命中範圍會隨顯示器 DPI 放大，高解析螢幕上懸停變大後的控制點仍然點得到。相鄰控制點的命中範圍重疊時，取距離最近的那個控制點。懸停未選取標註時會顯示較淡的虛線預覽。方向鍵可將選取項微移 1 像素（按住 Shift 為 10 像素）。拖曳文字或對話框控制點時控制點跟隨指標，字級保持在 8 到 200 像素，放開後依最終字級重新點陣化，避免反覆縮放變糊。拖曳步驟徽章控制點會同時縮放圓與數字，已經大於 96 像素的徽章不會被縮小。雙擊文字或對話框會重新開啟原位編輯器，即使目前不是選擇工具。刪除可一次復原移除全部選取項，`⌘C` / `Ctrl+C` 會將多選標註複製一份並複製影像，點擊底部「複製」按鈕則僅複製影像不改動畫面。變更選取螢光筆的顏色時保留半透明與目前筆寬；變更描邊檔位時依繪製時的同一規則重算筆寬。macOS 上選取形狀會同步工具列，只改顏色時不會改虛線與筆寬。延遲落地的文字樣式會寫回開始改樣式時選取的那條標註，已經完成的改樣式不會在下次切分頁或儲存時再寫一遍。新開一張截圖或開始拖曳選取項之前，會先把這次改樣式落地。macOS 上，美化畫布上的拖曳和多選拖曳會一直跟隨指標直到放開，一次復原即可還原整次移動。未開美化時的單選拖曳仍就地修補畫布；再加入一張截圖或打開美化後，標註會停在新位置。延遲文字樣式若在新筆畫進行中落地，該筆畫會保持完整。復原、重做、刪除、旋轉和翻轉會取消尚未完成的筆畫或拖曳；美化邊距或畫框變化導致畫布尺寸改變時也會取消。Windows 上改顏色、描邊或虛線後畫布會立刻重繪。混選時只改使用者點選的那一項屬性，其餘屬性保持各自原樣。改描邊或虛線時，不會改寫選取的文字或對話框；改顏色會改到全部選取的文字和對話框並保留各自字體；文字和圖形一起改色只需復原一次；對話框樣式芯片會在點選、框選、切換分頁或復原/重做後跟隨選取的對話框，下一次點擊從該對話框自己的樣式往後切換。復原、重做與 Windows 框選還會把字體、字級、顏色、描邊和虛線抄回樣式列；macOS 的復原和重做同樣如此。馬賽克與模糊的尺寸即強度，範圍 `1` 到 `32`。馬賽克的每一格是固定的不透明色塊，顏色只由格子在網格上的位置決定，與被蓋住的像素無關，因此同一塊遮罩在任何原圖上都會得到相同的像素。
- **單視窗多分頁標註編輯器、可縮放縮圖拼接器與 macOS 單實例動態 Dock 圖示**：
  - **單實例多面板分頁編輯器**：連續擷取多張截圖進入編輯時，會在同一個編輯器視窗中以多個 Panel 分頁開啟（各分頁獨立保存 50 步復原/重做與捲動位置，支援拖曳調整分頁順序，以及 `×` 與 `⌘W` / `Ctrl+W` 關閉目前分頁）；當開啟 2 個以上分頁時，底部「拼接全部分頁」按鈕自動啟用，可一鍵將全部分頁圖片直接送入拼接器。「送入拼接」和「拼接全部分頁」都會保留各分頁已啟用的美化畫框。拖曳標註過程中複製或儲存會把當時畫面標為已儲存；若繼續同一拖曳後再關閉分頁，會提示儲存之後的移動。macOS 上結束、`⌘Q` 與手動更新會先送出原位文字，並就所有未儲存分頁詢問一次；取消或儲存失敗時應用程式保持開啟。
  - **編輯器畫布縮放與平移**：macOS 用捏合或 `⌘`+滾輪，Windows 用 `Ctrl`+滾輪，繞著指標縮放。`⌘+` / `⌘-` / `⌘0` / `⌘1`（Windows 為 `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+1`）分別放大、縮小、適應視窗與 100%。按住空白鍵拖曳或中鍵拖曳可平移。每個分頁各自記住縮放。複製與儲存仍是原始解析度。
  - **獨立線條樣式、文字字體與字級設定**：內建多語系「實線 / 虛線」切換，並為「文字」工具提供獨立的字體與字級選擇器（支援原生 CoreText / Win32 GDI 中英日韓清晰算繪），支援選取既有文字標註後即時更改字體、字級與顏色。macOS 上這次修改會落在開始改樣式時選取的那條文字或對話框上。
  - **拼接器縮圖預覽與無損縮放檢視**：多圖拼接預覽預設依視窗比例以縮圖（適應視窗）顯示，避免長圖或寬圖撐爆視窗；支援 `−`/`+`/`適應`/`100%`/捏合/滾輪縮放與拖曳平移檢視細節，且不影響複製、編輯與儲存時的原始無損畫質。關閉拼接器視窗時會自動清空拼接佇列歷史，讓下一次 `Stitch+` 從全新佇列開始（視窗內點擊 `Capture+` 暫時隱藏時仍保留目前佇列）。macOS 上拖曳重排後，被移動的那一列保持選取。只改間距等編排參數時，預覽會用快取的重疊裁切像素重新拼接；佇列或重疊策略變化時才重建該快取。
  - **智慧去重拼接**：拼接器參數列的**重疊**開關可在「保留全部像素」與「自動裁掉相鄰捲動截圖中重複的列」之間切換。自動去重只用於縱向拼接；橫向拼接時該控件不可用。
  - **macOS 獨立視窗單實例 Dock 圖示**：當編輯、拼接、設定、關於等獨立視窗開啟時，以單系統實例於 macOS Dock 與 `⌘Tab` 切換器中顯示且僅顯示一個 RiftShot 圖示（多視窗共用單一圖示，並提供完整本地化的原生選單與點擊 Dock 喚回）；所有獨立視窗關閉後自動隱藏 Dock 圖示並維持選單列常駐。
  - **統一的 Apple 美術館畫廊設計系統（`DESIGN.md`）**：macOS（`DesignTokens.swift` / `DesignComponents.swift`）與 Windows（次像素 SDF `modern_ui`）全介面嚴格遵循不跟隨系統深色主題的統一淺色視覺規範——協調一致的 `#ffffff` / `#f5f5f7` 羊皮紙淺色標題列、工具列與編輯畫布、`#fafafc` 珍珠膠囊（`3px #f0f0f0` 描邊）、單一主色體系（`#0066cc` / `#0071e3` / `#2997ff`）、零控制項陰影的 `18px` 扁平功能卡片、僅保留給截圖與圖示的畫廊投影、全膠囊選項晶片與輸入框、`2px #0071e3` 鍵盤焦點環與 `scale(0.95)` 按壓回饋。
  - **原位內嵌文字與氣泡**：選擇**文字**或**氣泡**工具後，直接在畫布落點開啟無邊框多行輸入框（不再是強制回應對話框）；`Enter` 換行，`⌘`/`Ctrl+Enter` 送出，`Esc` 取消，點擊畫布其他位置送出非空文字。Windows 上送出後，輸入的文字會和其他標註一起留在畫布上。切換分頁、關閉、複製、儲存、傳送到拼接器、選擇 Windows 系統匣**結束**、按下 Windows **立即更新**，或在 Windows 軟體更新後重新啟動時，會先送出這個原位輸入框；Windows 上還會先完成尚未確認的中文或日文輸入法組字，並只保留一次在原本的截圖上。在該未儲存提示選擇取消會保持 RiftShot 開啟；若是在**立即更新**時取消，已安裝的程式檔保持不變。macOS 上重新編輯時點擊字體、字級、顏色或對話框樣式芯片，會保持原位輸入框焦點並更新正在輸入的文字。氣泡尖角指向你開始拖曳的控制項。
  - **內建 19 種編輯與標註工具**：選取、聚光燈、遮罩、裁剪、矩形、圓角矩形、橢圓、直線、箭頭、鋼筆、橡皮（精準還原底層原圖像素）、螢光筆、自動遞增序號、文字、氣泡、矩形/筆刷馬賽克與模糊，配合垂直/水平拼接與配置前 **OOM 記憶體安全防護**。
- **純手動軟體更新（macOS 螢幕錄製權限免重授 & 純 Rust SHA-256 校驗）**：
  - **無任何自動背景偵測或靜默更新**：僅於使用者手動開啟「關於 RiftShot」→「檢查更新...」→「立即更新」（macOS 與 Windows 雙端）或執行 `RiftShot update --check` / `--apply` 時觸發。
  - 使用作業系統原生 HTTPS（macOS `URLSession`、Windows `WinHTTP`）與純 Rust FIPS 180-4 SHA-256 驗證 `SHA256SUMS.txt`，Windows 端內建純 Rust 進程內 ZIP 解壓（不依賴 `PowerShell`/`tar.exe`/`cmd.exe`），支援原路徑原子替換與失敗自動回復，零外部動態連結庫。
  - 在 macOS 端，透過固定 Bundle Designated Requirement（`designated => identifier "dev.csan.riftshot"`）或 Apple Developer ID 簽章搭配原地原子替換 `.app`，升級後自動保留系統 TCC 螢幕錄製權限，無需重新授權。
- **純 Rust 編解碼、複製/儲存品質偏好與命令列模式（CLI）**：
  - 內建純 Rust 無損 RGB/RGBA PNG、保質 256 色索引 PNG8（保留原解析度與文字銳利度）、Baseline JPEG 與無損 WebP（`VP8L`）編解碼，支援 GUI 與 CLI（`crop`、`annotate`、`stitch`、`beautify`、`convert`、`info`、`about`、`settings`、`update`）。
  - 於「設定」中獨立配置**複製偏好品質**（預設「壓縮複製」）與**儲存偏好品質**（預設「原圖儲存」）：日常點擊零額外操作，按住 **`⌥`（macOS）/ `Alt`（Windows）** 點擊可單次臨時切換，狀態列即時顯示體積回饋，macOS 儲存對話框內建快捷切換。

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

> macOS 無法連結 `x86_64-pc-windows-msvc`（缺少 Windows 的 `link.exe`），因此本機交叉檢查不會產生 `RiftShot.exe`。若區網 Gitea 已有 Windows runner，可用 `scripts/win_ci_loop.sh` 載入 `scripts/ci.env`，把快照推到 Windows 跑 format、Clippy、測試與 release 連結（`CARGO_TARGET_DIR` 與 sccache 放在工作區外，重複編譯會沿用上次產物）。本機門檻仍是 `scripts/pre_commit_check.sh`，說明見 [`docs/development.md`](docs/development.md)。

### 預設快捷鍵（可於「設定與快捷鍵」自訂）

| 功能 | 預設 macOS | 預設 Windows |
| :--- | :--- | :--- |
| 區域擷取 → 開啟標註編輯器 | `⌃⌘A` | `Ctrl+Alt+A` |
| 區域擷取 → 加入多圖拼接佇列 | `⌃⌘S` | `Ctrl+Alt+S` |
| 編輯器：復原 / 重做 | `⌘Z` / `⇧⌘Z` | `Ctrl+Z` / `Ctrl+Y` |
| 編輯器：複製 / 儲存 / 送至拼接器 | `⌘C` / `⌘S` / `⌘T` | `Ctrl+C` / `Ctrl+S` / `Ctrl+T` |
| 擷取選區：複製游標處 `#RRGGBB` 色碼 | `C` | `C` |

### CLI 命令列範例

```bash
./target/release/RiftShot update --check
./target/release/RiftShot update --apply
./target/release/RiftShot about --lang zh-TW
./target/release/RiftShot settings --list-languages
./target/release/RiftShot settings --set-language zh-TW --set-history-enabled true --set-shortcut capture-area="Ctrl+Shift+A"
./target/release/RiftShot beautify --input shot1.png --output framed.png --padding 64 --radius 16 --backdrop dark --shadow true --aspect wide
./target/release/RiftShot stitch --inputs shot1.png shot2.png --direction vertical --gap 10 --padding 16 --output stitched.png
./target/release/RiftShot convert --input stitched.png --output stitched-small.png --png-compressed
```

## 文件導覽

完整文件索引請參閱 [`docs/index.md`](./docs/index.md)：

- [架構與跨層邊界規範](./docs/architecture.md)
- [UI 設計系統規範（`DESIGN.md`）](./DESIGN.md)
- [C ABI 與 JSON 協議規範](./docs/ffi-abi.md)
- [使用者指南](./docs/user-guide.md)
- [開發與建置指南](./docs/development.md)
- [全量程式碼審查報告與 UX 修復方案](./docs/code-review-report.md)
- [功能路線圖（FEAT-01–FEAT-06 已在 0.2.x 交付）](./docs/feature-roadmap.md)
- [增量實作 Diff 審查報告與修復驗收清單](./docs/post-impl-diff-review.md)
- [全量程式碼審查與五階段修復報告](./docs/full-codebase-review.md)
- [新增 `i18n` 語系指南](./resources/i18n/README.md)

## 關於與授權條款

- **作者**：`cSan`
- **程式碼倉庫**：<https://github.com/cyhfvg/RiftShot>
- **授權條款**：[BSD 3-Clause License](./LICENSE)
