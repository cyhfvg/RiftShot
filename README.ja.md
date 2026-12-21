# RiftShot

[English](./README.md) | [简体中文](./README.zh-CN.md) | [繁體中文](./README.zh-TW.md) | [日本語](./README.ja.md)

**鮮明にキャプチャ、素早く注釈、軽快に画像結合。**

**RiftShot** は、**薄型ネイティブシェル（macOS / Windows）** と **共有純 Rust コアライブラリ（`riftshot-core`）** で構築された、単一バイナリ・クロスプラットフォーム対応の軽量スクリーンショット、注釈エディタ、および複数画像結合ツールです。

> **注記**：このアプリケーションは AI を使用して生成・作成されています。

<p align="center">
  <img src="./resources/Windows/png/icon_256x256.png" alt="RiftShot" width="128">
</p>

## 主な特徴

- **単一ファイルバイナリ・マルチサイズアイコン内蔵・外部動的ライブラリゼロ**：
  - Electron やブラウザエンジン、外部の `libwebp` / `libjpeg` / `OpenSSL` などの `.dylib` / `.dll` に一切依存しません。
  - macOS（`AppIcon.icns`、`16`〜`1024` px）および Windows（`app_icon.ico`、`16`〜`256` px）のマルチ DPI アイコンをバイナリに直接埋め込み、`.exe` / `.app`、メニューバー / システムトレイ、ウィンドウタイトルバー、「RiftShot について」ダイアログに自動反映します。
- **多言語対応（`i18n`、デフォルト英語）とコンパイル時拡張予約機構**：
  - **English（`en`、デフォルト）**、**简体中文（`zh-CN`）**、**繁體中文（`zh-TW`）**、**日本語（`ja`）** の 4 言語を標準内蔵し、再起動なしで即座に切り替え可能です。
  - `crates/riftshot-core/build.rs` による自動検出と `RIFTSHOT_EXTRA_LOCALES_DIR` 予約機構（未翻訳キーは自動的に `en` へフォールバック）により、`resources/i18n/<code.json>` を追加して再ビルドするだけで新しい言語を拡張できます。
- **カスタマイズ可能なキーボードショートカット**：
  - macOS / Windows 両対応のクリック録音式「設定とショートカット」ウィンドウ（および `RiftShot settings` CLI）を搭載。グローバルキャプチャ、注釈エディタ操作、カラーコードコピーのショートカットを競合チェック付きで自在に変更・即時反映できます。
- **マルチモニター & 高 DPI 対応の高精度矩形キャプチャ**：
  - macOS Retina（`2x`/`3x`）および Windows Per-Monitor DPI v2（`125%`/`150%`/`175%`）で座標ずれやぼやけを防ぎます。
  - 8 方向リサイズハンドル、矢印キー `1px`（`Shift+矢印` `10px`）微調整、`Space` 移動、選択完了後に右揃えで表示されるフローティングツールバー（ドラッグ中は非表示、`編集` / `コピー` / `結合+` / `保存` / `ピン留め` / `キャンセル` を均等中央配置）、`9×9` 拡大ルーペ、`#RRGGBB` カラーピッカーを備えています。
  - **遅延キャプチャ**: 設定の凍結待ち時間（`0` / `3` / `5` / `10` 秒、既定 `3` 秒）を数え、ウィンドウを閉じてからデスクトップを凍結し、同じ範囲選択を開きます。カウント中の `Esc` は取消です。
  - **ウィンドウキャプチャ**と**コントロールキャプチャ**: デスクトップを凍結し、ポインタ下の最前面ウィンドウまたはコントロールを強調します。クリックまたは Enter で確定します。
  - **前回の範囲を再撮影**は前回の矩形を読み込んだ状態で選択オーバーレイを開きます。**スクロール長撮影**は範囲を一度選ぶだけで、ホイールイベントを注入して画面ごとに取得し、重なり領域を自動で詰めて結合、スクロールが止まったら長いスクリーンショットをエディタで開きます。
  - **ピン留め**: 確定した画像を `1px` 細枠付きの最前面ウィンドウに固定します。ホバーでタイトルバーを表示してドラッグ移動でき、クリック透過中も右クリックできます。`⌘`/`Ctrl`+ホイールで不透明度を `5%` 刻み（`15`〜`100%`）に調整し、割合バッジを一時表示します（通常ホイールはズーム）。タイトルバーのダブルクリックまたは `M` キーで `140×28pt` のカプセルに折りたたみ、元の位置と拡大率に復元します。端または角から `6px` 以内ではサイズ変更カーソルになり、ドラッグで拡大縮小できます。`H`/`R`/`A` でピン上にその場で蛍光ペン・矩形・矢印の注釈を描けます（`⌘Z`/`Ctrl+Z` で直前のストロークを取り消し、`Esc` で注釈モードを終了、コピーと保存は合成後のピクセルを出力）。右クリックでクリック透過の切替・ドロップシャドウ切替・不透明度選択（`100`/`80`/`60`/`40`/`20%`）、コピー・保存・編集ができます。閉じる操作と「すべてのピンを閉じる」はピンウィンドウだけを閉じ、RiftShot は終了しません。ピン留め中は macOS メニューバー/Dock および Windows トレイから「透過ピンを解除」「すべてのピンを閉じる」が利用できます。
  - **履歴**: 確定したスクリーンショットを新しい順に 20 件まで `riftshot-YYYYMMDD_HHMMSS.png` として残し、メニューバーまたはトレイから開けます。
  - **クイック保存**: 確定した画像をローカル時刻で設定の保存フォルダへ直接書き込みます（空のときは `Pictures/RiftShot`、既定テンプレート `RiftShot-{yyyy}{MM}{dd}-{HH}{mm}{ss}`、`{index}` による重複回避対応）。
  - **貼り付け、元に戻せる切り抜き・変形、複数選択**: クリップボードの画像（`PNG`、24/32 ビット `CF_DIB`、画像ファイル）をエディタまたは結合へ貼り付けられます。切り抜きツール、`⌘R` / `Ctrl+R`（時計回りに 90 度回転）、`⌘F` / `Ctrl+F`（左右反転）はすべて 1 ステップで元に戻せます。中空の矩形や楕円は内側をクリックしても選択できます。Shift クリックで複数選択できます。単一選択ではリサイズハンドルが破線の選択枠上に乗り、描画直後でも選択ツールに戻さずハンドルが表示されます。ハンドルや枠にカーソルを合わせると対応するカーソルに切り替わります。未選択の注釈にカーソルを合わせると、薄い破線プレビューが表示されます。矢印キーで選択範囲を 1 ピクセル（Shift で 10 ピクセル）移動できます。テキストや吹き出しのハンドルはポインタに追従し、離すと最終サイズで再ラスタライズするため、繰り返し拡大してもぼやけません。テキストや吹き出しをダブルクリックすると、他のツールが選ばれていてもインライン編集が再開します。削除は一括で元に戻せ、`⌘C` / `Ctrl+C` は複数選択を複製してコピーします（下部「コピー」ボタンはキャンバスを変更せずコピーのみ行います）。選択中の蛍光ペンの色を変えても半透明と現在のペン幅を保ち、線幅チップを変えると描画時と同じ規則でペン幅を付け直します。macOS では図形を選択するとツールバーが同期し、色だけを変えても破線や線幅は変わりません。モザイクとぼかしのサイズは強さ（`1`〜`32`）です。モザイクの各マスは固定の不透明タイルで、色はマスの格子位置だけで決まり、覆われた画素には依存しません。そのため同じ範囲のマスクは、下の画像が違っても同じ画素になります。
- **単一ウィンドウ・マルチタブ注釈エディタ、ズーム対応サムネイル画像結合 & macOS 単一インスタンス動的 Dock アイコン**：
  - **単一ウィンドウの複数パネルタブ対応**：複数のキャプチャを編集画面へ送る際、新しいウィンドウを増やさず 1 つのエディタウィンドウ内にタブとして追加されます（タブごとに独立した 50 段階 Undo/Redo とスクロール位置を保持、ドラッグで順序変更、`×` や `⌘W` / `Ctrl+W` でタブを閉じる）。2 つ以上のタブが開いている場合、「全タブを結合」ボタンが有効になり、複数タブを一括で結合ウィンドウへ送れます。
  - **エディタキャンバスのズームとパン**：macOS はピンチまたは `⌘`+スクロール、Windows は `Ctrl`+ホイールで、ポインタを中心に拡大縮小します。`⌘+` / `⌘-` / `⌘0` / `⌘1`（Windows は `Ctrl++` / `Ctrl+-` / `Ctrl+0` / `Ctrl+1`）で拡大、縮小、フィット、100% です。スペースを押しながらのドラッグ、または中ボタンのドラッグでパンします。タブごとにズームを保持します。コピーと保存は元の解像度のままです。
  - **線種（実線 / 破線）・テキストフォント・フォントサイズ設定**：多言語対応の「実線 / 破線」切替に加え、「テキスト」ツール向けに専用のフォントファミリー・フォントサイズ選択を提供（CoreText / Win32 GDI による高精細な英数・日本語/CJK 描画）。選択中のテキスト注釈もリアルタイムにスタイル変更可能です。
  - **画像結合サムネイルプレビュー＆無劣化ズーム**：縦長・横長の結合画像でもウィンドウが極端に広がらないよう標準でフィット（サムネイル）表示し、`−`/`+`/`フィット`/`100%`/ピンチ/ホイールでの拡大縮小やドラッグ移動に対応。コピー・編集・保存時は元の無劣化フル解像度をそのまま出力します。結合ウィンドウを閉じるとキュー履歴が自動的にクリアされ、次回の `Stitch+` は新しいキューから開始されます（`Capture+` による一時非表示時は現在のキューを維持します）。macOS でドラッグ並べ替えしたあとも、移動した行の選択が残ります。
  - **重なり自動トリム結合**：結合パラメータの**重なり**スイッチで「全ピクセルを保持」と「連続スクロール画像で重複する行を自動的に詰める」を切り替えられます。
  - **macOS 独立ウィンドウ向け単一 Dock アイコン**：エディタや画像結合などの独立ウィンドウが開いている間のみ macOS の Dock および `⌘Tab` に RiftShot の単一アイコンを表示（複数ウィンドウを開いてもアイコンは 1 つ、ローカライズ済みネイティブメニュー・Dock クリックでの復帰に対応）。すべての独立ウィンドウを閉じると Dock アイコンを非表示にし、メニューバー常駐を維持します。
  - **統一 Apple ギャラリーデザインシステム（`DESIGN.md`）**：macOS（`DesignTokens.swift` / `DesignComponents.swift`）と Windows（サブピクセル SDF `modern_ui`）の全画面で OS テーマに左右されない一貫したライト外観を共有（調和した `#ffffff` / `#f5f5f7` パーチメントのタイトルバー・ツールバー・編集キャンバス、`#fafafc` パールカプセル（`3px #f0f0f0` 枠）、単一アクションブルー `#0066cc` / `#0071e3` / `#2997ff`、UI クローム影ゼロの `18px` フラットカード、スクリーンショット・アイコン専用ドロップシャドウ、フルピルチップ＆入力欄、`2px #0071e3` キーボードフォーカスリング、`scale(0.95)` 押下フィードバック）。
  - **キャンバス内インラインテキストと吹き出し**：**テキスト**または**吹き出し**ツールを選ぶと、注釈が入る位置に枠なしの複数行入力欄が開きます（モーダルダイアログではありません）。`Enter` で改行、`⌘`/`Ctrl+Enter` で確定、`Esc` で取消、キャンバスの別位置をクリックすると空でないテキストを確定します。吹き出しの尾はドラッグを始めたコントロールを指します。
  - **19 種類の編集・注釈ツール**（選択、スポットライト、マスク、切り抜き、四角形、角丸四角形、楕円、直線、矢印、ペン、元画像ピクセルを復元する消しゴム、蛍光ペン、連番、テキスト、吹き出し、矩形/ブラシのモザイク＆ぼかし）、縦・横画像結合と **事前 OOM メモリ保護**を搭載。
- **手動専用ソフトウェアアップデート（macOS 画面収録権限の自動維持 & 純 Rust SHA-256 検証）**：
  - **自動バックグラウンド確認・サイレント更新は一切行いません**：ユーザーが「RiftShot について」→「アップデートを確認...」→「今すぐアップデート」（macOS / Windows）または CLI（`RiftShot update --check` / `--apply`）を手動実行したときのみ動作します。
  - OS 標準 HTTPS（macOS `URLSession` / Windows `WinHTTP`）と純 Rust 製 FIPS 180-4 SHA-256 による `SHA256SUMS.txt` 検証、Windows 向けの純 Rust インプロセス ZIP 展開（`PowerShell`/`tar.exe`/`cmd.exe` 不要）および失敗時自動ロールバック付きのアトミックなインプレース置換を採用（外部動的ライブラリ不要）。
  - macOS では安定した Designated Requirement 署名（`designated => identifier "dev.csan.riftshot"`）または Apple Developer ID 署名と `.app` の同一パス置換により、アップデート後も TCC 画面収録権限の再許可が不要です。
- **純 Rust コーデック、コピー/保存画質設定 & ヘッドレス CLI**：
  - 純 Rust 製の可逆 RGB/RGBA PNG、高画質 256 色インデックス PNG8（元解像度維持・文字エッジ保護量子化）、Baseline JPEG、可逆 WebP（`VP8L`）エンコーダ/デコーダを内蔵し、GUI と CLI（`crop`、`annotate`、`stitch`、`convert`、`info`、`about`、`settings`、`update`）の両方で利用可能です。
  - 「設定」で**コピー画質**（既定：圧縮コピー）と**保存画質**（既定：オリジナル保存）を個別に指定可能。通常クリックは追加操作なし、**`⌥`（macOS）/ `Alt`（Windows）を押しながらクリック**で 1 回限り一時切替、ステータスバーに容量フィードバックを表示し、macOS 保存ダイアログ内でも直接切替できます。

## クイックスタート

### GitHub Releases からインストール

- **macOS（Apple Silicon、macOS 14 以降）**：
  ```bash
  tar -xzf RiftShot-vX.Y.Z-aarch64-apple-darwin.tar.gz
  mv RiftShot.app /Applications/
  xattr -dr com.apple.quarantine /Applications/RiftShot.app
  open /Applications/RiftShot.app
  ```
- **Windows（x64）**：
  1. `RiftShot-vX.Y.Z-x86_64-pc-windows-msvc.zip` を任意のフォルダに展開します（単一ファイル `RiftShot.exe`、外部 DLL 不要）。
  2. `RiftShot.exe` をダブルクリックするとシステムトレイに常駐します。

### ソースからビルド

```bash
# 単一ファイルのリリースバイナリをビルド
scripts/local_build.sh --release

# ネイティブ常駐アプリを起動（macOS メニューバー / Windows システムトレイ）
./target/release/RiftShot

# macOS .app バンドルを生成して起動（AppIcon.icns 同梱）
scripts/build_macos_app.sh && open dist/RiftShot.app
```

> macOS では `x86_64-pc-windows-msvc` をリンクできません（`link.exe` は Windows 専用です）。ローカルのクロスチェックでは `RiftShot.exe` は生成されません。LAN の Gitea に Windows runner がある場合、`scripts/win_ci_loop.sh` が `scripts/ci.env` を読み、スナップショットを push して Windows 上の format、Clippy、テスト、release リンクを待ちます（`CARGO_TARGET_DIR` と sccache はワークスペース外なので、次回のコンパイルは前回の成果物を再利用します）。ローカルゲートは `scripts/pre_commit_check.sh` です。手順は [`docs/development.md`](docs/development.md) を参照してください。

### デフォルトショートカット（「設定とショートカット」で変更可能）

| 操作 | デフォルト macOS | デフォルト Windows |
| :--- | :--- | :--- |
| 範囲キャプチャ → エディタを開く | `⌃⌘A` | `Ctrl+Alt+A` |
| 範囲キャプチャ → 結合キューに追加 | `⌃⌘S` | `Ctrl+Alt+S` |
| エディタ：元に戻す / やり直す | `⌘Z` / `⇧⌘Z` | `Ctrl+Z` / `Ctrl+Y` |
| エディタ：コピー / 保存 / 結合へ送る | `⌘C` / `⌘S` / `⌘T` | `Ctrl+C` / `Ctrl+S` / `Ctrl+T` |
| 選択オーバーレイ：`#RRGGBB` 色コピー | `C` | `C` |

### CLI 使用例

```bash
./target/release/RiftShot update --check
./target/release/RiftShot update --apply
./target/release/RiftShot about --lang ja
./target/release/RiftShot settings --list-languages
./target/release/RiftShot settings --set-language ja --set-history-enabled true --set-shortcut capture-area="Ctrl+Shift+A"
./target/release/RiftShot beautify --input shot1.png --output framed.png --padding 64 --radius 16 --backdrop dark --shadow true --aspect wide
./target/release/RiftShot stitch --inputs shot1.png shot2.png --direction vertical --gap 10 --padding 16 --output stitched.png
./target/release/RiftShot convert --input stitched.png --output stitched-small.png --png-compressed
```

## ドキュメント

詳細なドキュメント一覧は [`docs/index.md`](./docs/index.md) を参照してください：

- [アーキテクチャとレイヤー境界仕様](./docs/architecture.md)
- [デザインシステム仕様（`DESIGN.md`）](./DESIGN.md)
- [C ABI および JSON プロトコル仕様](./docs/ffi-abi.md)
- [ユーザーガイド](./docs/user-guide.md)
- [開発・ビルドガイド](./docs/development.md)
- [全量コードレビュー報告と UX 改善計画](./docs/code-review-report.md)
- [不足機能の整理と新機能研究開発ロードマップ](./docs/feature-roadmap.md)
- [差分実装コードレビュー報告と修正・検収チェックリスト](./docs/post-impl-diff-review.md)
- [全量コードベースレビューおよび 5 段階修正報告](./docs/full-codebase-review.md)
- [`i18n` 新規言語追加ガイド](./resources/i18n/README.md)

## RiftShot について & ライセンス

- **作者**：`cSan`
- **リポジトリ**：<https://github.com/cyhfvg/RiftShot>
- **ライセンス**：[BSD 3-Clause License](./LICENSE)
