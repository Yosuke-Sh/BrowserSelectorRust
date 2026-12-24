# BrowserSelector Rust版 移行計画

作成日: 2026-12-04
移植元: `D:\Project\BrowserSelector`（WPF / .NET 10, v0.3.7, src 約21k行 / tests 約16k行）

## 1. 目的と前提

- **目的**: Rust学習 + トレイ常駐時のメモリ使用量最小化
- **最重要KPI**: 常駐アイドル時のメモリ（Private Working Set）
- **方針**: 既存WPF版の機能を段階的に移植。各フェーズ末に計測ゲートを置き、目標未達なら設計を見直す
- **役割分担**: 計画・レビュー = Opus / 実装 = Sonnet（フェーズ単位でサブエージェントに委譲し、完了ごとにOpusがレビュー）

### メモリ目標（推定値。Phase 0/3/4で実測し見直す）

| 状態 | 目標 (Private WS) | 参考: WPF版 |
|---|---|---|
| 常駐アイドル（ウィンドウなし） | ≤ 8 MB | 60〜100 MB |
| ピッカー表示中 | ≤ 35 MB | 同上 |
| ピッカー閉鎖後 | ≤ 10 MB | 同上 |
| 冷起動→ピッカー表示 | ≤ 150 ms | 数百ms〜1s超 |

> Phase 0 実測後の注記: 指標は Private Working Set（タスクマネージャの「メモリ」）で見る。目標値は現実的と判断し数値は変更しない（詳細は「Phase 0 結果」）。冷起動は OS のプロセス起動分（Defender 等で 130〜280ms）が支配的で、150ms 目標は常駐化（ゲート側）で達成する前提に読み替える。

## 2. 技術選定

| 領域 | 採用 | 理由 / 備考 |
|---|---|---|
| 言語/ツールチェーン | Rust stable, `x86_64-pc-windows-msvc` | 要 rustup + VS Build Tools (C++)。**現環境に未インストール** |
| GUI | **Slint 1.x**（`backend-winit` + `renderer-software`） | XAMLに近い宣言的DSLで学習効果大。ソフトウェアレンダラはGPUコンテキスト/ドライバDLLを読み込まず省メモリ |
| GUI（ガラス時の代替） | Slint `renderer-femtovg`（OpenGL） | ソフトウェアレンダラで透過合成できない場合のみ、ガラス有効時に実行時選択（`BackendSelector`）。Phase 0のスパイクで決定 |
| Win32 API | `windows` crate (windows-rs) | レジストリ, ExtractIconExW, DWM, ShellExecute, Mutex, NamedPipe, Monitor |
| トレイ | `tray-icon` | Slint(winit)のメインスレッドWin32メッセージループ上で動作 |
| 設定 | `serde` + `serde_json` | 既存JSON（PascalCase, enum=数値, Color=`{A,R,G,B}`）と互換 |
| CLI | `lexopt` | 依存最小。clapは不要 |
| ログ | `log` + 自前ファイルロガー（数十行） | 追加依存を避ける |
| HTTP/更新 | `ureq`（rustls） + `sha2` + `zip` + `self-replace` | 同期で十分。更新は別exe不要 |
| リソース埋込 | `winresource` (build.rs) | アイコン + app.manifest（PerMonitorV2 DPI） |
| テスト | 標準 `cargo test` | bs-coreに単体テスト集中。C#のUrlRule等テストケースを移植 |

### 採用しなかった案
- **Tauri**: WebView2常駐でメモリ大（目的に反する）
- **egui**: 即時モード + GPUコンテキスト常時、見た目調整コスト大
- **Win32直描画**: 最小メモリだが学習コストに対し工数過大。必要なら後でピッカーだけ置換可能な構成にする

## 3. メモリ設計（最重要）

1. **常駐プロセスはウィンドウを持たない**: アイドル時はトレイアイコン + パイプサーバースレッドのみ
2. **ウィンドウは毎回生成・破棄**: ピッカー/設定を閉じたらSlintコンポーネントをdropし、レンダラ資源を解放
3. **閉鎖後にワーキングセットをトリム**: `SetProcessWorkingSetSizeEx(-1,-1)` または `EmptyWorkingSet`
4. **アイコンはメモリキャッシュのみ・ピッカー存続中だけ保持**: 閉鎖時に破棄（再抽出は数ms）
5. **ソフトウェアレンダラ既定**: GPU/OpenGLドライバの読み込みを回避
6. **常駐スレッド最小**: メイン（UI/トレイ）+ パイプ待受1本。tokio等の非同期ランタイムは使わない
7. **計測を組み込む**: `GetProcessMemoryInfo` の値を状態遷移時にdebugログ出力（`--debug-mem`）

## 4. フォルダ構造

```
BrowserSelectorRust/
├── Cargo.toml                  # workspace定義, [profile.release] lto/strip/panic=abort/codegen-units=1
├── Cargo.lock
├── rust-toolchain.toml         # stable 固定
├── .gitignore
├── README.md
├── PLAN.md                     # 本書
├── CHANGELOG.md
│
├── crates/
│   ├── bs-core/                # 純粋ロジック。Windows依存なし → 高速にテスト可能
│   │   ├── Cargo.toml
│   │   ├── src/
│   │   │   ├── lib.rs
│   │   │   ├── model/
│   │   │   │   ├── mod.rs
│   │   │   │   ├── browser.rs        # Browser, BrowserType
│   │   │   │   ├── url_rule.rs       # UrlRule + マッチング（ワイルドカード, host/path）
│   │   │   │   ├── app_settings.rs
│   │   │   │   ├── visual_settings.rs
│   │   │   │   ├── log_settings.rs
│   │   │   │   └── color.rs          # {A,R,G,B} / "#AARRGGBB" 両対応のserde
│   │   │   ├── rules.rs              # 優先度順のルール評価
│   │   │   ├── cli.rs                # -d/-b/--silent/--auto-launch/--help/--version/URL
│   │   │   ├── url.rs                # URL正規化・検証（最大8191文字）
│   │   │   ├── i18n.rs               # ロケールJSON読み込み, キー→文字列
│   │   │   ├── settings_store.rs     # 読み書き（パス注入でテスト可能）, 旧版インポート
│   │   │   └── layout.rs             # タイル配置計算
│   │   └── tests/
│   │       └── fixtures/             # 既存WPF版のJSONサンプル（互換性テスト）
│   │
│   ├── bs-win/                 # windows-rs ラッパ。unsafeはここに閉じ込める
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── registry.rs           # ブラウザ検出（App Paths, StartMenuInternet）
│   │       ├── icon.rs               # ExtractIconExW → RGBA バッファ
│   │       ├── launch.rs             # ブラウザ起動（引数組立・エスケープ）
│   │       ├── single_instance.rs    # 名前付きMutex + NamedPipe（URL転送）
│   │       ├── dwm.rs                # Mica/Acrylic/MicaAlt, 角丸, ダークモード
│   │       ├── monitor.rs            # カーソル位置のモニタ取得
│   │       ├── memory.rs             # ワーキングセット計測・トリム
│   │       ├── protocol.rs           # カスタムプロトコル登録(HKCU)
│   │       ├── default_apps.rs       # ms-settings:defaultapps を開く
│   │       └── theme.rs              # システムのライト/ダーク取得
│   │
│   └── bs-app/                 # 実行ファイル（browser-selector.exe）
│       ├── Cargo.toml
│       ├── build.rs                  # slint-build + winresource
│       ├── app.manifest
│       ├── ui/                       # Slint DSL
│       │   ├── picker.slint          # ブラウザ選択画面
│       │   ├── settings.slint        # 設定画面（タブ）
│       │   ├── dialogs/
│       │   │   ├── browser_edit.slint
│       │   │   ├── rule_edit.slint
│       │   │   └── icon_select.slint
│       │   ├── components/
│       │   │   ├── browser_tile.slint
│       │   │   └── url_box.slint
│       │   └── theme.slint           # 色・寸法のglobal
│       └── src/
│           ├── main.rs               # #![windows_subsystem="windows"], 起動分岐
│           ├── app.rs                # 状態管理, ウィンドウ生成/破棄
│           ├── picker.rs             # ピッカーのRust側ロジック
│           ├── settings_window.rs
│           ├── tray.rs
│           ├── ipc.rs                # パイプ受信 → slint::invoke_from_event_loop
│           ├── updater.rs            # GitHub Releases, SHA256, self-replace
│           └── logging.rs
│
├── assets/
│   ├── icons/                  # app.ico, tray.ico（既存から流用）
│   └── locales/                # en-US.json, ja-JP.json, zh-CN.json（既存から流用）
│
├── installer/
│   └── BrowserSelector.iss     # 既存Inno Setupを流用（.NETチェック削除, 新AppId）
│
├── scripts/
│   └── measure-memory.ps1      # 状態ごとのメモリ計測
│
└── .github/workflows/
    ├── ci.yml                  # fmt / clippy -D warnings / test
    └── release.yml             # ビルド → インストーラ → SHA256SUMS.txt
```

crateを3つに分ける理由:
- `bs-core`: Slint/windows-rsのビルドを待たずに `cargo test -p bs-core` が数秒で回る
- `bs-win`: unsafeコードを1か所に隔離（学習上もレビュー上も明確）
- `bs-app`: UIと配線だけ

## 5. フェーズ計画

各フェーズ = Sonnetへの1委譲単位。完了条件を満たしたらOpusがレビューして次へ進む。

### Phase 0: 環境構築 + 技術スパイク
- rustup / MSVC Build Tools のインストール確認、`git init`
- workspace骨格、CI（fmt/clippy/test）
- **スパイク（最重要）**: Slintソフトウェアレンダラ + DWM Micaでの透過合成が成立するか検証
  - 成立 → ソフトウェアレンダラ一本
  - 不成立 → ガラス有効時のみfemtovgを実行時選択（メモリ差を実測して記録）
- スパイクで実測: 空ウィンドウ表示時/破棄後のメモリ、`tray-icon`のみのアイドルメモリ
- **完了条件**: 計測値をPLAN.mdに追記し、レンダラ方針を確定

### Phase 1: bs-core
- モデル + serde（既存JSONファイルをfixtureにした互換テスト）
- UrlRuleマッチング（C#版 `UrlRule.IsMatch` の挙動を完全移植、既存テストケースも移植）
- CLIパース、URL検証、i18n、settings_store（`%AppData%\BrowserSelector` からの読み込み）
- **設定の保存先**: 当面 `%AppData%\BrowserSelectorRust\`。初回起動時に旧版の設定をインポート（WPF版と並行稼働しても競合しない）
- **完了条件**: `cargo test -p bs-core` が全件成功、clippyで警告ゼロ

### Phase 2: bs-win
- ブラウザ検出（WPF版 `WindowsRegistryService` と同等の結果）、アイコン抽出、起動、単一インスタンス+パイプ、モニタ、メモリ計測
- **完了条件**: 実機で検出結果がWPF版と一致。単一インスタンスのテスト（2プロセス目のURLが転送される）

### Phase 3: ピッカーMVP
- タイル表示、クリック/Enter/矢印/Tab/Esc/ホットキー、URL入力欄、カウントダウン自動起動
- ルール一致時の自動起動（`CloseAfterUrlRuleMatch`）、`-b` / `-d` / `--silent` / `--auto-launch`
- カーソルのあるモニタに表示、AlwaysOnTop
- **ゲート**: 冷起動時間 ≤ 150ms、表示中 ≤ 35MB

### Phase 4: 常駐
- トレイ（メニュー: 開く/設定/終了）、パイプ経由でピッカー表示、閉じたら破棄 + ワーキングセットトリム
- `AlwaysResidentInTray` が無効なら従来どおり1回で終了
- **ゲート**: アイドル ≤ 8MB。開閉100回でメモリリークなし（`measure-memory.ps1`）

### Phase 5: 見た目
- バックドロップ（Mica/Acrylic/MicaAlt/半透明単色/不透明）、ライト/ダーク/システム追従
- VisualSettingsの反映（色、グラデーション、タイル寸法・角丸・立体表現、アイコン倍率、フォーカスリング）
- ホバーアニメーション（Slintの `animate`）

### Phase 6: 設定画面
> 実施順の注記: ユーザーの要望で Phase 5（見た目）より先に実施した（結果は「Phase 6 結果」）。
- タブ: 一般 / ブラウザ / URLルール / 表示 / 言語 / ログ / 更新
- ブラウザ編集・ルール編集・アイコン選択ダイアログ、並べ替え、インポート/エクスポート
- 「既定のブラウザに設定」ボタン（`ms-settings:defaultapps`）

### Phase 7: システム連携
- カスタムプロトコル登録（HKCU）、自動起動（スタートアップ登録）

### Phase 8: 自動更新
- GitHub Releasesの確認（間隔設定、プレリリース、スキップ版）、ダウンロード、`SHA256SUMS.txt`照合、`self-replace`で置換 → 再起動
- 非モーダル通知（トレイバルーン or ピッカー内バナー）

### Phase 9: 配布
- Inno Setup（既存の.issを流用: .NET Runtimeチェック削除、新AppId GUID、StartMenuInternet/Capabilities登録）
- release.yml、wingetマニフェスト

### Phase 10: 仕上げ
- README / USER_MANUAL、WPF版との機能差分表、v1.0.0

## 6. 移植しないもの（YAGNI）

- DIコンテナ / MVVMフレームワーク → Rustの構造体 + Slintのプロパティで足りる
- E2E / UI / Performance / Security の各テストプロジェクト → core単体テスト + 計測スクリプトに集約
- カスタム言語ファイル管理ダイアログ（LanguageManagementDialog）→ Phase 10以降で必要なら対応
- BenchmarkDotNet、SonarQube、StyleCop → `clippy` + `rustfmt` で代替
- MSI(WiX) → Inno Setupのみ

## 7. リスクと対策

| リスク | 影響 | 対策 |
|---|---|---|
| ソフトウェアレンダラでMica透過不可 | 見た目 or メモリの妥協 | Phase 0のスパイクで先に判定。レンダラを実行時切替 |
| Slintで複雑な設定画面の実装工数 | 遅延 | 設定画面はPhase 6に後回し。それまではJSON直接編集 + WPF版設定画面で代用可 |
| GPU/ウィンドウ資源が破棄後も残る | 常駐メモリ増 | Phase 4で開閉100回テスト。だめならピッカーを子プロセス化（常駐側はトレイのみ） |
| 旧設定JSONとの非互換 | 設定消失 | fixtureで互換テスト。インポートのみで旧ファイルは書き換えない |
| コード署名なし | SmartScreen警告 | 既存と同じ（SHA256検証を維持） |
| Rust学習曲線 | 速度低下 | unsafeはbs-winに隔離。各フェーズでOpusがレビュー＆解説 |

## 8. 進め方

1. この計画の承認
2. Phase 0（環境構築 + スパイク）をSonnetに委譲 → 結果を見てレンダラ方針を確定
3. 以降は1フェーズずつ委譲・レビュー・計測を繰り返す


## Phase 0 結果

実施日: 2026-12-04 / Slint 1.19.1, tray-icon 0.28.0, windows 0.101.0, Rust 1.100.1 (MSVC)。スパイクコードは `spikes/`（独立ワークスペース。`picker` は `--features sw|gl` でレンダラを切替）。すべて release ビルド（lto, panic=abort, strip）で計測。

### 計測結果

Private = `PrivateUsage`（コミット量）、WorkingSet = `WorkingSetSize`、いずれもプロセス内の `GetProcessMemoryInfo`。PrivateWS は外部から `Win32_PerfFormattedData_PerfProc_Process.WorkingSetPrivate`（タスクマネージャ相当）で取得。`Get-Process` の PrivateMemorySize64 / WorkingSet64 もプロセス内の値と一致した。

| シナリオ | Private | WorkingSet | PrivateWS (外部) |
|---|---|---|---|
| (a) トレイのみ・ウィンドウなし・3秒後（トリム前） | 2.1 MB | 11.8〜20 MB ※ | 約 0.1 MB※※ |
| (a) 同・WSトリム後 | 2.1 MB | 0.2 MB | 約 0.0 MB |
| (b) software + 表示中 | 4.6 MB | 19.1 MB | 3.9 MB |
| (b) 閉鎖後2秒（トリムなし） | 3.1 MB | 17.7 MB | － |
| (b) 閉鎖 + トリム後2秒 | 3.1 MB | 0.2 MB | 約 0.0 MB |
| (b) 20回開閉後（トリムなし） | 3.3 MB | 6.0 MB | － |
| (b) 20回開閉 + トリム後 | 3.3 MB | 0.3 MB | － |
| (c) femtovg + 表示中 | 158〜159 MB | 116.5 MB | 86.4 MB |
| (c) 閉鎖後2秒（トリムなし） | 90 MB | 75 MB | － |
| (c) 閉鎖 + トリム後2秒 | 85 MB | 0.2 MB | 約 0.1 MB |
| (c) 20回開閉後（トリムなし） | 89〜91 MB | 37.6 MB | － |
| (c) 20回開閉 + トリム後 | 85〜87 MB | 0.3 MB | － |

※ WorkingSet のばらつきは共有DLLページ（user32, shell32 等）の数え方による。初回実行は 20MB、2回目以降 11.8MB。
※※ 起動3.5秒時点の外部採取がトリム直後と重なったため、トリム前の PrivateWS 値は取れていない（Private=2.1MB が上限の目安）。常駐アイドルは Private 約2MB、トリム後の WS は 1MB 未満で、目標 ≤ 8MB を大きく下回る。

リーク確認: 20回開閉で software は Private 3.1 → 3.3 MB（+0.2MB、実質リークなし）。femtovg は 1回開いた後 85〜90MB が閉鎖後も戻らず（GL ドライバ/コンテキスト常駐）、以降の開閉では増えない。Phase 4 での100回テストは引き続き実施する。

### Mica / Acrylic の成否

- 設定: `background: transparent` + `no-frame: true`（Slint）、`DwmSetWindowAttribute(DWMWA_SYSTEMBACKDROP_TYPE)`、`DwmExtendFrameIntoClientArea(-1,-1,-1,-1)`、`DWMWA_USE_IMMERSIVE_DARK_MODE`、`DWMWA_WINDOW_CORNER_PREFERENCE=ROUND`。ウィンドウ生成後（`show()` から1回イベントループを回した後）に HWND を取得して適用。HWND は `raw-window-handle-06` feature で `window().window_handle()` から取得でき、winit に直接依存しなくてよい。
- **software レンダラ: 成立するとみられる**。透過背景でも DWM 属性の呼び出しはすべて成功。`PrintWindow(PW_RENDERFULLCONTENT)` で背景ピクセルを見ると、バックドロップ未指定では黒 (0,0,0)、Mica で (32,32,32)、Acrylic で (84,84,84)、Tabbed で (32,32,32)、Auto(0) で黒となり、バックドロップ種別の違いがピクセルに現れた。`DwmExtendFrameIntoClientArea` を使わない場合は黒のまま。仕組みは「ソフトウェアレンダラは alpha を出力せず、透明部分は黒で描かれる。DWM が拡張フレーム領域の黒をガラスとして扱う」ため。
  - 制約: タイルの半透明（alpha）は背景ではなく黒と合成される（例 `#e5484dcc` は暗くなる）。文字のアンチエイリアス縁も黒寄りになる。タイルは不透明色で設計すれば問題ない（半透明タイル越しにMicaを見せる表現は不可）。
- **femtovg**: 同じ設定で DWM 呼び出しは成功。ウィンドウ背景は Mica 色になったが、PrintWindow では GL の内容（タイル）を取得できず、見た目の確認は不能。`with_winit_window_attributes_hook(with_transparent(true))` の有無で差は検出できなかった。
- **未確認事項**: このセッションでは画面キャプチャ（`CopyFromScreen`）にウィンドウが写らず（壁紙のみ。メモ帳でも同様）、目視によるMicaの確認はできていない。上記は PrintWindow のピクセル値に基づく判断。実機で `spikes\target-sw\release\spike-picker.exe --backdrop=2 --dark`（要ビルド）を一度目視してほしい。

### 冷起動

- プロセス作成から `main` 先頭まで 130〜280ms（Slint を含む 8MB の exe。ローダ/Defender スキャン由来で、同環境の最小 Rust exe は起動〜終了 8ms なので、DLL数・サイズの影響が大きい）。
- `main` 先頭 → `show()` 完了は software で約 6ms、femtovg で約 110〜150ms。
- したがって software の「プロセス作成 → ウィンドウ表示要求完了」は約 260〜280ms。ただし最初のフレームが実際に描画された時刻は測れていない（software レンダラには RenderingNotifier がない）ため近似値。非常駐起動で ≤150ms を満たすのは難しく、常駐（プロセス起動コストなし）か、起動ゲートの目標を見直す必要がある。

### 結論

- **レンダラは software 一本で確定**（femtovg は表示中 +150MB、閉鎖後も +85MB 残るため不採用。実行時切替の必要もなし）。
- ウィンドウは毎回生成・破棄、閉鎖後に `K32EmptyWorkingSet` でトリムする方針（§3）は有効。トリム後の WS は 0.3MB まで落ちる（ただしこれは数値上の見え方で、再度ページインされる）。
- メモリ目標（§1）は据え置き。実測は目標を大きく下回っている。ピッカー表示中 Private 4.6MB / PrivateWS 3.9MB は、実アイコン・テキストが増えても ≤35MB に収まる見込み。

### 問題・注意点

1. **ビルド環境**: VS 18 Community（`C:\Program Files\Microsoft Visual Studio\18`）は x64 ライブラリが欠けており、Rust が最新の VS として選んでリンクエラー (`LNK1104: msvcrt.lib`) になる。回避策として VS 2019 Build Tools の `vcvars64.bat` を実行してから `cargo` を呼んだ（その際 `vswhere.exe` 未検出の警告が出るが無害）。恒久対策は VS 18 に「C++ x64 ツール」ワークロードを追加するか、2019 を常に vcvars 経由で使うこと。GitHub Actions では問題なし。
2. Slint 1.19 は `compat-1-18` feature の明示が必須（default-features を切る場合）。
3. Slint 1.19 にはネイティブの `system-tray` feature（`SystemTrayIcon`）があるが今回は未検証。Phase 4 で `tray-icon` と比較する価値あり（依存が減る可能性）。
4. 計測コード（`bs-win::memory`）は Phase 2 の `memory.rs` の先行実装として残した。


## Phase 1 結果

実施日: 2026-12-04 / `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` すべて成功（bs-core 60テスト）。

### 実装内容（`crates/bs-core`）
- `model/`: Browser, UrlRule, AppSettings, VisualSettings, LogSettings, Color。PascalCase・enum数値・Color `{A,R,G,B}`（読み込みは `#AARRGGBB` / `#RRGGBB` も可）。`#[serde(default)]` でC#の既定値を再現。未知キー（`IsValid`/`DisplayName`/`Sc*`）は無視、書き戻さない。日時は `String` のまま保持（日付計算なし）。
- `url.rs`: 小さなURLパーサ + `normalize` / `is_valid` / `extract_domain` / `add_protocol_if_needed`。
- `model/url_rule.rs` + `rules.rs`: `IsMatch(string)` / `IsMatch(Uri)` と優先度順の評価を移植。
- `cli.rs`（lexopt）、`i18n.rs`（`include_str!` で3言語を埋め込み、`Cow` で借用）、`settings_store.rs`（`&Path` 注入、temp+renameで保存、`import_legacy`）、`layout.rs`。
- fixture: `tests/fixtures/`（実ファイルのユーザー名のみ `testuser` に置換）。

### 追加した依存
`serde`, `serde_json`, `serde_repr`（数値enum）, `lexopt`, `uuid`（`serde`+`v4`）。chrono/time/url/tempfile は不使用。

### 差異・省略
- URLパーサは `scheme://host...` 形式のみ。.NET `Uri` のパーセントデコード、IDN、`..` 正規化、userinfo保持は未対応。`localhost:8080/x` のような `scheme:` のみの形は絶対URL扱いにせず `https://` を付与する。
- `find_matching_browser` は解釈できないURLで例外ではなく `None`（C#は `UriFormatException` が伝播）。
- CLI: URLのパーセントデコード結果がUTF-8でない場合は全体を未デコードのまま返す。8191は文字数（C#はUTF-16単位）。lexoptのため `-d5` / `--delay=5` / `-hv` など追加の書式も受理される。
- 保存時のリトライ（C#は3回）なし。`LogSettings.GetLogFilePath` / `GetDefaultLogFolder` は未移植（bs-app側で実装）。
- 大文字化は `to_uppercase`（Unicode全体）で、`ToUpperInvariant` と `ß` 等で差が出うる。

### 移植したC#の癖（バグ疑い含む）
- ワイルドカード: `*x*` は「x で終わる」扱い。`a*b*` は先頭 `a*b` をリテラル比較するため実質マッチしない。中間 `*` は先頭・末尾に固定されない（`a*b` は `xxaxxbxx` に一致）。
- `-d` / `-b` の値が不正だと値は消費されず、次の引数がURL等として解釈される。`--auto-launch` は Delay=0 を設定し、`-d` との順序で後勝ち。
- 正規化は ftp の既定ポート21を `ftp://host:21` と付ける。ポート80/443は scheme に関係なく非表示。
- ルールのブラウザ名が見つからない場合は次のルールへ継続。`IsEnabled` でないブラウザも対象。


## Phase 2 結果

実施日: 2026-12-04 / `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` すべて成功（bs-core 60 + bs-win 17テスト）。依存は `windows` 0.101（必要な feature のみ）と `bs-core` だけ。unsafe は bs-win に閉じ込め、全ブロックに `// SAFETY:` を付与。

### 実装内容（`crates/bs-win`）
- `registry.rs`: `detect_browsers() -> Vec<Browser>`。C# と同じ表（chrome/firefox/msedge/opera/brave/vivaldi、HKLM App Paths と WOW6432Node、DisplayOrder・名前も同一）。ファイル存在確認 → パス大文字化で重複除去（先勝ち）→ DisplayOrder で安定ソート。レジストリ/FS を注入できる `detect_with` でテスト。
- `icon.rs`: `extract(path, index) -> Option<Rgba>`（`ExtractIconExW` の大アイコン → `GetDIBits` で BGRA → RGBA、ストレートアルファ、上から下）。アルファが全部0のアイコンは AND マスクから透明度を生成。HICON/HBITMAP/DC は RAII で必ず解放。
- `launch.rs`: `launch(exe, extra_args, url)`。`std::process::Command::raw_arg`（CreateProcess、シェル不使用、unsafe なし）。`quote_arg` は CommandLineToArgvW 規則（`"` と直前のバックスラッシュ）。先頭が `-` / 制御文字 / 空の URL は拒否（引数注入対策）。
- `single_instance.rs`: 名前付き Mutex + 名前付きパイプ（`BrowserSelectorRust_SingleInstance_*`）。`acquire(handler) -> Instance::{Primary, Secondary}`、`Secondary::send(&str)`。1接続1メッセージ（UTF-8、64KiB 上限、空文字=「表示だけ」）。サーバは1スレッド、パイプインスタンスを再利用（接続待ちの隙間なし）。Primary の drop でスレッド停止。パイプは既定 DACL（所有者/SYSTEM/Administrators のみ書込可、他は読取のみ）+ `PIPE_REJECT_REMOTE_CLIENTS`。
- `monitor.rs`: `under_cursor() -> Option<MonitorInfo{work_area, scale}>`、`centered_position`（C# `CalculateCenteredPosition` 移植）。
- `dwm.rs`: `apply(hwnd: isize, BackdropMode, dark, Corner) -> bool`（ダークモード、角丸、`DWMWA_SYSTEMBACKDROP_TYPE`、成功時のみ `DwmExtendFrameIntoClientArea(-1)`）、`corner_for_radius`。
- `theme.rs` `system_is_dark()`、`protocol.rs` `register/unregister/is_registered/command`（HKCU のみ、名前検証付き）、`default_apps.rs` `open()`、`memory.rs` `current() -> MemoryInfo` / `trim()`（旧 `usage`/`trim_working_set` から改名。spike と bs-app を追従）。
- 内部 `reg.rs`: RegGetValueW / RegSetKeyValueW / RegDeleteTreeW の薄いラッパ（キーハンドルを持たない）。
- examples: `detect`（検出結果・メモリ表示）、`single_instance`（2プロセス確認用）。

### 検証
- 検出結果（Chrome / Edge / Brave の3件、パスとも）は WPF 版の `%APPDATA%\BrowserSelector\browsers.json` と一致。
- 2プロセス確認: `single_instance` example を2回起動し、2プロセス目の URL（日本語含む）と空メッセージが1プロセス目に届くことを確認。
- `detect` example の常駐想定メモリ: Private 約1.5MB / WS 約9.6MB（トリム前）。

### C# との差異・省略
- `StartMenuInternet` は C# も使っていないため未対応（Phase 9 の登録側で必要）。BrowserSelector 自身の除外ロジックも C# に無い。
- 起動: C# は URL のみ渡すが、本実装は `Browser.Arguments` を URL の前に付ける。URL は常に引用符で囲む（C# は無引用）。
- アイコン: C# の高解像度経路は無い（32px の大アイコンを拡大するだけ）ため同じ。ディスクキャッシュ、画像ファイル（png等）読込、`ExtractAssociatedIcon` フォールバックは未実装。モノクロアイコンは None。
- DWM: Windows 11 21H2 の `DWMWA_MICA_EFFECT` は未対応（22H2 未満は false を返す）。`SolidTranslucent` / `Opaque` は DWM バックドロップなし（false）。ハイコントラスト判定は呼び出し側。
- 単一インスタンス: Primary の drop は、接続したまま書込まないクライアントがいると join で待つ（終了時のみ想定）。

### 未検証
- `default_apps::open`（設定アプリが開くため自動テスト・手動とも未実行）、`dwm::apply` の実ウィンドウへの適用（無効 HWND での失敗のみテスト。spike で適用自体は検証済み）、`ExtractIconExW` の高DPI時サイズ、非 DPI 対応プロセスでの `monitor::scale`（manifest 無しの example では 1.0 が返った。bs-app で PerMonitorV2 manifest を付けてから再確認）。


## Phase 3 結果

実施日: 2026-12-04 / `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` すべて成功（bs-core 60 + bs-win 18 + bs-app 16テスト）。Slint 1.19.1（`default-features=false`, `compat-1-18`, `std`, `backend-winit`, `renderer-software`, `raw-window-handle-06`）。追加依存は `log`, `uuid`, `raw-window-handle`, build 側 `slint-build` / `winresource` のみ。実行ファイル名は `browser-selector.exe`。

### 実装内容（`crates/bs-app`）
- `build.rs`: slint-build + winresource（`assets/icons/app.ico` = 旧版の 256px アイコン、`app.manifest` = PerMonitorV2 + Common Controls v6 + asInvoker）。
- `ui/theme.slint`（`global Theme`: ライト/ダークの不透明色、寸法）、`ui/components/browser_tile.slint`（`BrowserItem` struct + タイル）、`ui/components/url_box.slint`（TextInput ベースの URL 欄。std-widgets は不使用）、`ui/picker.slint`（ウィンドウ本体。タイルは列数から x/y を計算する自前グリッド）。
- `src/app.rs`: 起動フロー。`decide()`（純粋関数、5テスト）が `Help / Version / Nothing / Direct(id) / Picker{focus, delay}` を返す。`launch_browser()` が起動 + `UseCount`/`LastUsed` 更新 + browsers.json 保存。初回は `import_legacy`、browsers.json が無い/空なら bs-win で検出して保存（壊れたファイルは上書きしない）。
- `src/picker.rs`: ウィンドウ配線。`key_action()`（キー → 動作、純粋関数）、`Countdown`（`CountdownController` の移植）、`Session`（コールバックの状態）。モニタ中央配置（物理px）、AlwaysOnTop、Mica 等は HWND 確定後に `bs_win::dwm::apply`。
- `src/logging.rs`（`log` ファサードのファイルロガー。`%APPDATA%\BrowserSelectorRust\logs\BrowserSelector_yyyyMMdd.log`、EnableLogging/LogLevel 反映）、`src/time.rs`（chrono なしの UTC 日時整形）。
- bs-win に追加: `message_box`（`--help`/`--version`/致命エラー用）、`memory::ms_since_process_start()`（`GetProcessTimes`）。unsafe は bs-win 内のみ。
- キー操作: Esc=閉じる、Enter/Space=フォーカス中を起動、矢印/Tab/Shift+Tab=移動（bs-core `layout::move_index`）、`1-9,A-Z`（位置バッジ）または `Browser.Hotkey`=起動、Ctrl+Enter / Ctrl+クリック=起動後も閉じない、Ctrl+, はログのみ（"settings not yet implemented"）。
- カウントダウン: `-d` または `DefaultDelay` 秒（URL がある時のみ）。右上に残り秒バッジ。キー入力・マウス移動で中止。IsDefault のブラウザ（無ければ先頭）を起動。
- `--debug-mem` / 環境変数 `BS_DEBUG_MEM`: main 先頭 / picker 表示後 / 終了前に `bs_win::memory::current()` をログ（このフラグ時はログを強制有効）。

### ゲート計測（release, lto/strip/panic=abort, exe 8.9 MB）
| 項目 | 結果 |
|---|---|
| 起動 → ピッカー表示（プロセス作成時刻基準） | 約 54〜58 ms（冷/温の区別なく 5 回とも 53〜58 ms。`main` 到達まで 12〜18 ms） |
| ピッカー表示中メモリ（実設定: 491x300, Chrome/Edge/Brave の3タイル, 実アイコン） | Private 4.4 MB / PrivateWS 3.7 MB / WorkingSet 20 MB |
| 同（既定 800x600, 1タイル） | Private 7.2 MB / PrivateWS 6.5 MB / WorkingSet 23 MB |
| 目標 ≤ 35 MB | 大幅にクリア |

計測方法: 「表示」= `show()` 後に 0ms の `slint::Timer::single_shot` を再試行しつつ回し、ネイティブ HWND が取れた時点（その直後に DWM 適用）で `ms_since_process_start()` をログ。最初のフレーム描画そのものではない近似（software レンダラに RenderingNotifier が無いため。通常は直後の同一ループ内で描画される）。冷起動は OS のファイルキャッシュを落とせないため「ビルド直後の初回起動」と区別できておらず、Phase 0 で見た 130〜280 ms のプロセス起動オーバーヘッドは今回の環境では出なかった（Defender の状態に依存すると思われる）。メモリは外部から `Win32_PerfFormattedData_PerfProc_Process.WorkingSetPrivate`（4 秒後）と `Get-Process`。

### 動作確認
- 一時 `APPDATA`（Edge のみ IsDefault の設定）で実施: `-d 3 URL` → 3 秒後に Edge 起動して終了（UseCount/LastUsed 更新を確認）。`-b <Edge GUID> URL`（97 ms で終了、Edge 起動）、`--silent URL`（Edge 起動）、Enter / `1` キー（`PostMessage` で WM_KEYDOWN を送信）で起動して終了、Esc で終了。`-v` は MessageBox 表示（閉じて終了）。開いた Edge ウィンドウは閉じた。
- `PrintWindow(PW_RENDERFULLCONTENT)`（DPI aware 化が必要）でレイアウトを PNG 化して目視確認できた（ライトテーマ、Mica 背景、タイル3つ、フォーカス枠、Default/ホットキーバッジ、カウントダウンバッジ）。

### 差異・省略（C# との違い）
- `--auto-launch` は C# 通り「delay=0 を設定する」だけ（= カウントダウン無効でピッカー表示）。名前から期待される即時自動起動にはならない C# の癖をそのまま移植。
- `-b` は URL がある場合は直接起動して終了（C# は選択するだけ）。URL なしならそのタイルを初期フォーカス。ルール一致 + `CloseAfterUrlRuleMatch` 無効の場合は、C# の「起動してウィンドウ維持」ではなく一致タイルを初期フォーカスにするだけ。
- 優先順位: `--help` → `--version` → `--silent` → URL ルール一致 → `-b` → ピッカー。URL は `add_protocol_if_needed` を通す。`--silent` は URL がなければ何もしない。
- ピッカー起動後の「起動後に閉じる」は `CloseAfterUrlRuleMatch` の値を使用（C# の `CloseAfterLaunch` チェックボックスは UI なし）。
- ログ: `LogOutputFolder` は無視（旧版の設定を取り込むと WPF 版のログフォルダを指すため）。時刻は UTC。保持日数・サイズによるローテーションは未実装。
- タイトルバー/ウィンドウ移動、VisualSettings の色・グラデーション・立体表現・フォーカス色は未対応（Phase 5）。使っているのは初期サイズ、ボタン寸法、アイコンサイズ×倍率、名前表示、URL 欄表示、フォーカス枠表示のみ。`WindowOpacity` / `ShowTitleBar` も未対応。
- タイルのスクロールなし（収まらない分は見切れる）。カウントダウンの表示は数字のみ（ロケールキーが無いため文言なし）。単一インスタンス・トレイ・IPC は Phase 4。

### 未検証 / 注意
- 実画面での目視（Mica の見た目）は不可。PrintWindow の画像上、フレームなしウィンドウの右上に最小化/最大化/閉じるのシステムキャプションボタンが描かれていた（`no-frame` + `DwmExtendFrameIntoClientArea` の副作用とみられる。実機での挙動と操作可否は未確認。バッジはそれを避けて配置）。
- マルチモニター / 異DPI 間の配置、ハイコントラスト、Ctrl+クリック、ホバー時の見た目は未確認。キーボード入力は SendKeys が使えず `PostMessage` で代替したため、実フォーカス状態（`SetForegroundWindow` 相当の前面化）は未検証。
- 計測は 150% スケールの1台構成のみ。ブラウザ数が多い場合のアイコン抽出時間は未計測。


## Phase 4 結果

実施日: 2026-12-05 / `cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` すべて成功（bs-core 60 + bs-win 18 + bs-app 19テスト）。

### トレイ実装の比較と選定

| 項目 | Slint 1.19 `SystemTrayIcon`（`system-tray` feature） | `tray-icon` 0.28（Phase 0 スパイク） |
|---|---|---|
| 追加クレート数 | **0**（`cargo tree` 330 → 330。Windows では既存の `windows` を使い `Shell_NotifyIconW` を直接呼ぶ。`ksni` 等は unix 専用） | 約10（tray-icon, muda ×2版, crossbeam-channel/-utils, keyboard-types, png など。スパイクのツリーは 319 で Slint 側と別構成） |
| アイドル Private | 2.2〜2.4 MB（実アプリ。パイプスレッド込み） | 2.1 MB（スパイク。パイプなし） |
| exe サイズ | 8.51 MB（release） | 未計測（依存が増える分、同等以上） |
| メニュー | `.slint` に宣言（`Menu`/`MenuItem`、プロパティ参照でローカライズ文字列を反映） | muda の API |
| クリック | `clicked`（左クリック、シングルのみ）。ダブルクリックのイベントは無い | 左/右/ダブルクリックを取得可 |
| ライフタイム | コンポーネントを drop すればアイコン削除 | 同様 |

**採用: Slint 内蔵**。依存ゼロ増・メモリ差なし・イベントも Slint のループ上で完結（チャネルのポーリング不要）。トレードオフはダブルクリック不可で、**左クリック1回でピッカーを開く**（C# はダブルクリック）。アイコン画像・ツールチップ・文言は Rust から `in property` で渡す（アイコンは exe 自身のリソースから `bs_win::icon::extract(exe, 0)` で取得するので画像ファイルを埋め込まない）。

### 実装内容（`crates/bs-app`, `crates/bs-win`）
- `src/ipc.rs`: コマンドライン転送のエンコード/デコード（引数を NUL 区切りで連結。空メッセージ＝引数なし）。単体テスト3件。
- `src/app.rs`: 起動フローを `App`（UIスレッドの `thread_local` に保持）に再構成。流れは「help/version → `single_instance::acquire` → 2つ目なら全引数を転送して即終了（Slint・設定読込の前）→ 1つ目ならログ/設定 → トレイ作成（`AlwaysResidentInTray` 時）→ `App::launch`」。`launch` は最初の起動も転送されたメッセージも同じ経路（`decide` → 直接起動 / ピッカー）で、**呼ばれるたびに全設定ファイルを読み直す**（設定の外部編集が再起動なしで反映）。ピッカーが既に開いている場合は閉じて新しい引数で開き直す（URL差し替え + 前面化相当）。
- `src/picker.rs`: `run`（イベントループを回す）を `open`（ウィンドウを作って `Picker` ハンドルを返す）に変更。閉じる操作（Esc / 起動後 / ✕）は `app::request_close()` 経由で `invoke_from_event_loop` に回し、コールバックの外で `Picker` を **drop**（hide ではない）→ `bs_win::memory::trim()`。非常駐なら続けて `quit_event_loop`。
- `src/tray.rs` + `ui/tray.slint`: メニューは 表示(`TrayMenu.Show`) / 設定（無効化。押されたら「not yet implemented」をログ。Phase 6 で有効化）/ 終了。左クリック = 表示。終了で `quit_event_loop` → トレイ・ピッカーを破棄 → 単一インスタンス枠（Mutex/パイプ）を解放して終了。
- 常駐の規則: `AlwaysResidentInTray=true` ならピッカー閉鎖後も `run_event_loop_until_quit` で生存。引数なしの起動はピッカーを表示（C# と同じ。常駐のみで開始したいときは `--silent`、URLなしなので何もせずトレイに待機）。`false` なら従来どおり1回で終了（ただしピッカー表示中は単一インスタンス枠を持つので、後続の起動は転送される）。ダイレクト起動で終わる場合は Slint のイベントループを始めずに終了。
- `bs-win::single_instance`: Primary の drop が、接続したまま書込まないクライアントでハングする問題を修正。`stop` を立てたあと、サーバスレッドが終わるまで（最大1秒）`CancelSynchronousIo` + ダミー接続を繰り返す。読取がキャンセルされた場合は偽メッセージとして処理しない。回帰テスト（接続だけして書かないクライアントがいても drop が2秒未満）を追加。
- `scripts/measure-memory.ps1`: 一時 APPDATA（実設定のコピー + `AlwaysResidentInTray=true`, `DefaultDelay=0`, URLルール空）で release exe を `--silent` 起動 → アイドル → N 回（既定100）「別プロセスで URL 転送 → ピッカー出現待ち → `WM_CLOSE`」を繰り返し、Private / PrivateWS / WorkingSet / ハンドル / GDI / USER / スレッド数を表示（10回ごと）。Enter は押さず、ルールは空なのでブラウザは起動しない。ピッカーは「タイトルが BrowserSelector の可視トップレベルウィンドウ」で識別（`Process.MainWindowHandle` は winit の隠しウィンドウを返すため不可）。

### ゲート計測（release、本スクリプトで実測、100サイクル）
| 状態 | Private | PrivateWS | WorkingSet | ハンドル | GDI | USER | スレッド |
|---|---|---|---|---|---|---|---|
| アイドル（起動3秒後、トレイのみ） | **2.4 MB** | 0.7 MB | 3.5 MB | 154 | 7 | 6 | 5 |
| ピッカー表示中 | 4.6 MB | 3.5 MB | 15.6 MB | 220 | 17 | 19 | 9 |
| 閉鎖 + トリム後（1回目） | 3.4 MB | 0.8 MB | 3.1 MB | 218 | 13 | 15 | 9 |
| 100回開閉後 | 3.85 MB | 0.8 MB | 2.9 MB | 218 | 13 | 15 | 9 |

- **アイドル Private ≤ 8 MB: 達成（2.4 MB）**。
- **100回開閉でリークなし: 達成**。サイクル10 → 100 で Private +0.19 MB（30回目以降は 3.85 MB で完全に横ばい）、ハンドル/GDI/USER は 218/13/15 で完全に一定（0増）。
- 1回目の開閉後にアイドルより増える分（Private +1.0 MB、ハンドル +64、GDI +6、USER +9、スレッド +4）は winit/Slint の初回初期化で、以降は増えない（常駐分として許容）。
- 非常駐で2つ目を起動: 転送クライアントは約24 ms で終了、ピッカーは新URLで開き直り、閉じるとプロセスが終了することを確認。

### C# との差異・省略
- トレイ: 左クリック1回で開く（C# はダブルクリック）。C# はピッカーが出ている間はトレイに何もなく、✕でトレイに「格納」する方式。本実装はトレイを常駐中ずっと表示し、✕ = ピッカーを破棄。メニューの「既定ブラウザで開く」は省略（YAGNI。必要なら Phase 6/7 で）。
- 転送されたURLはC#では既存ウィンドウのURL欄を差し替えるだけだが、本実装は「新規起動と同じ判定」（ルール一致なら直接起動、`-b`、`--silent` 等）を行い、ピッカーは開き直す。
- `AlwaysResidentInTray` は起動時の値で固定（常駐中に設定ファイルで変えても反映は再起動後。Phase 6 の設定画面で扱う）。トレイの言語も起動時の `Language`。
- C# の転送は先頭引数のURLのみ。本実装は全引数を転送する。

### 未検証
- トレイアイコン自体の表示、右クリックメニューの見た目、左クリックでの表示、メニューの「終了」クリック（このセッションでは画面操作不可。トレイ用の隠しウィンドウ `SlintSystemTrayWindow` が作られることまでは確認）。「終了」経路のコード（`quit_event_loop` → drop）は非常駐の終了と同じ。
- 設定ファイルが開閉中に書き換えられた場合の動作（毎回読み直すコード経路のみ）。マルチモニタ/ハイDPI、エクスプローラーの再起動後のアイコン復帰。
- 外部URLハンドラ登録（Phase 7）経由の実運用での転送。


## Phase 4.5 結果

実施日: 2026-12-05 / 手動テストのフィードバック対応。`cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` 成功。

### 1. キャプションボタン（`ShowTitleBar` 対応）
- 原因: `DwmExtendFrameIntoClientArea(-1)` を適用した窓に WS_SYSMENU 等が残り、DWM が最小化/最大化/閉じるを描画していたが、Slint の no-frame 窓は当たり判定を持たないため押せなかった。
- `ShowTitleBar=true`（C# 既定）: Slint `no-frame: false` の通常のタイトルバー付き窓。Mica はタイトルバー部分にも掛かる（PrintWindow で確認）。ピッカーに最大化は不要なので `WS_MAXIMIZEBOX` を外し、最小化と閉じるのみ有効（スクリーンショットで最大化がグレー表示）。`WM_SYSCOMMAND/SC_CLOSE` でプロセスが終了することも確認。
- `ShowTitleBar=false`: no-frame のまま `WS_SYSMENU/MINIMIZEBOX/MAXIMIZEBOX` を `bs-win::window::remove_caption_buttons` で除去。ボタンは描画されず、Mica・角丸・Esc は維持。C# は上端36pxを `WindowChrome.CaptionHeight` でドラッグ可能にしていたため、こちらは背景の左ボタン押下で `ReleaseCapture` + `WM_NCLBUTTONDOWN(HTCAPTION)` を送り移動できるようにした（`bs-win::window::start_drag`）。ドラッグ自体は自動テストできず未検証。
- C# の「タイトルバーなし時のハンバーガーメニュー」は未実装（YAGNI）。

### 2. 設定
- トレイメニュー「設定フォルダを開く」と `Ctrl+,` で `%APPDATA%\BrowserSelectorRust\` を Explorer で開く（暫定。`bs-win::shell::open`、i18n キー `TrayMenu.OpenSettingsFolder` を3言語に追加）。Phase 6 で設定ウィンドウに置換する。

### 3. `--tray` / `-t`
- その実行だけ常駐モードを強制し、URL がなければピッカーを出さずトレイで待機。URL があればピッカーを表示して常駐。`--help` に追記、`README.md` に「使い方」を追加。

### 4. ワイルドカード（C# と意図的に異なる）
- `UrlRule` の `*` を「任意の列（空を含む）」、全体一致・大文字小文字無視の単純な glob に変更（正規表現なし、新規依存なし）。C# の癖（`*x*` が「末尾一致」、`a*b*` が一致しない、中間 `*` が非アンカー）は **意図的に移植しない**。全URL → ホスト → ホスト+パスの評価順は不変。例: `*.example.com` は `www.example.com` に一致し `example.com` や `example.com.evil.net` には一致しない。Phase 1 の「移植したC#の癖」のワイルドカード項は本節で上書き。


## Phase 6 結果

実施日: 2026-12-05 / Phase 5 より先に実施（ユーザー要望: 設定画面がすぐ必要）。`cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace` 成功（bs-core 73 + bs-win 18 + bs-app 25 テスト）。

### 実装内容
- **構成**: `ui/app.slint`（build.rs が唯一コンパイルするエントリ。Picker / Tray / SettingsWindow と各 global を再エクスポート）、`ui/settings.slint`（TabWidget + 保存/キャンセル）、`ui/tabs/*.slint`（一般・ブラウザ・URLルール・表示・ログ・更新。各タブが自分の `global XxxData` を持ち Rust はそれを読み書き）、`ui/dialogs/*.slint`（ブラウザ編集・ルール編集・アイコン選択）、`ui/components/form.slint`（Page / Section / Row / NumberRow / Modal など再利用部品）、`color_field.slint`（スウォッチ + hex）、`ui/tr.slint`（`Tr.t("Key")` で bs-core i18n を呼ぶ `pure callback`。ラベルごとの property は不要）。スタイルは `slint_build::CompilerConfiguration::with_style("fluent")`。ダーク/ライトは `Palette.color-scheme` と DWM のダークタイトルバーで追従。
- **Rust**: `src/settings/{mod,forms,browsers,rules}.rs`。ウィンドウは開くたびに生成し閉じると drop → `bs_win::memory::trim()`（ピッカーと同じ方式）。編集は設定のコピー（`State`）に対して行い、**保存で初めてファイルへ書く**（キャンセル = 完全な取り消し。削除の確認ダイアログは不要）。保存は bs-core `settings_store`（temp + rename）で browsers / urlrules / appsettings / visualsettings / logsettings を書く。
- **ロジック（bs-core `settings_edit.rs`、単体テスト付き）**: 並べ替え + `DisplayOrder` 振り直し、再検出のマージ（実行ファイルパスが未登録のものだけ追加。ユーザー編集は保持。C# は一覧を丸ごと置換していた）、複製、既定ブラウザの排他設定、ブラウザ/ルール/プロトコル名/色の検証、パス+引数の重複検出、保存時に UseCount/LastUsed をディスク側の値で引き継ぐ（設定画面を開いている間にピッカーが更新した値を巻き戻さない）。`rules::find_matching`（ルール + ブラウザを返す。URLテスト欄用）、`Color::parse_hex/to_hex`、CLI `--settings`。
- **bs-win**: `file_dialog::open_file`（`GetOpenFileNameW`、モーダル）、`icon::count`、`window::bring_to_front`。
- **タブ**: 一般（言語・テーマ・常駐・ルール一致後に閉じる・遅延・常に前面・タイトルバー・ガラス/バックドロップ・不透明度・角丸・既定ブラウザ設定ボタン・プロトコル名 + 登録）、ブラウザ（一覧 + アイコン、有効チェック、追加/編集/複製/削除/上下/既定にする/再検出、ダブルクリックで編集）、URLルール（一覧、追加/編集/削除、URLテスト欄に一致ルール+ブラウザを表示）、表示（初期サイズ + 「現在のサイズを取得」、ボタン寸法・アイコン・角丸・不透明度・立体表現・名前/URL欄/ロゴ/フォーカス表示、5色の hex 入力 + スウォッチ）、ログ（有効・レベル・ログフォルダを開く）、更新（保存のみ）。ダイアログはウィンドウ内オーバーレイ（`if Dialog.open:` で開いている間だけ生成。背景のマウス操作は遮断）。ブラウザ編集の「参照」はネイティブのファイル選択、アイコン選択は 9 列グリッドで最大 256 個を抽出して表示（別ファイル参照も可）。
- **入口**: トレイ「設定」、ピッカーで `Ctrl+,`、ピッカー右下の歯車（Segoe MDL2 Assets の U+E713）、`--settings`（設定だけ開く。常駐中のプロセスへは転送される）。開いている場合は前面化（二重に開かない）。非常駐時はピッカーと設定の両方を閉じるとプロセス終了。ピッカーが開いている状態で設定を開くと、設定ウィンドウも最前面にする。
- **ウィンドウアイコン**: `assets/icons/app-48.png`（旧版の 48px PNG）を Slint の `Window.icon` に指定（ピッカーと設定の両方）。PrintWindow でタイトルバー左上に表示されることを確認。
- ロケール: 既存キーを再利用し、足りない 23 キー（テーマ名・バックドロップ名・立体表現・検証メッセージ等）を 3 言語に追加。bs-core のテストで「`.slint` 内の全 `Tr.t("…")` と検証メッセージのキーが全ロケールに存在する」ことを検査。

### 計測（release, `scripts/measure-memory.ps1 -Window Settings -Cycles 20`。常駐、一時 APPDATA）
| 状態 | Private | PrivateWS | WorkingSet | ハンドル | GDI | USER |
|---|---|---|---|---|---|---|
| 常駐アイドル | 2.25 MB | 0.71 MB | 3.5 MB | 156 | 7 | 6 |
| **設定ウィンドウ表示中（一般タブ）** | **10.2 MB** | **9.0 MB** | 22.9 MB | 221 | 20 | 19 |
| 閉鎖 + トリム後（1回目） | 4.4 MB | 0.9 MB | 3.0 MB | 219 | 13 | 15 |
| 20回開閉後 | 5.2 MB | 1.0 MB | 3.0 MB | 219 | 13 | 15 |

- 目標 35 MB 以下（PrivateWS 9.0 MB）。開閉サイクル 10 → 20 でハンドル/GDI/USER は増加なし、Private は +0.02 MB。ピッカー（30回）は従来どおり: 表示中 4.7 MB、閉鎖後 3.5 MB、30 回後 3.8 MB（リークなし）。
- exe サイズ 8.5 → 12.0 MB（fluent ウィジェット一式）。
- スクリプト修正: 一時 `appsettings.json` を BOM なしの最小 JSON で書く（Windows PowerShell 5.1 の `-Encoding UTF8` は BOM を付けて serde_json が拒否し、常駐せずに終了していた）。`-Window Settings` を追加。

### 設定は保存されるがピッカーにはまだ反映されないもの（Phase 5）
- 表示: ロゴ表示、ボタン角丸、ボタン不透明度、立体表現、フォーカス線幅、5色（背景・ボタン背景/文字・フォーカス・メッセージ文字）、`WindowOpacity`。
- 一般: `AlwaysOnTop`（ピッカーは常に最前面固定）。
- 更新タブの全項目（Phase 8）。プロトコルの起動時自動登録・自動起動（Phase 7）。保存時には、登録オンなら HKCU に登録、名前変更/オフなら（自分の exe を指している場合だけ）旧名を削除する。
- 反映済み: テーマ、言語、タイトルバー、ガラス/バックドロップ、窓の角丸、初期サイズ、ボタン寸法、アイコンサイズ×倍率、名前/URL欄/フォーカス表示、遅延、常駐（再起動後）、ブラウザの順序・有効・既定、URLルール。
- 保存済みだが画面にない項目（グラデーション等）は読み込んだ値のまま書き戻す。小数値（例 491.5）はスピンボックスで触らない限り変わらない。

### C# との差異・省略
- インポート/エクスポート、「適用」ボタン、グラデーション設定、言語管理ダイアログ、ログビューア/クリア、アクセシビリティ設定、バージョン情報は未実装（YAGNI）。保存 = 適用して閉じる。
- 色は hex 入力のみ（カラーピッカーなし。`#RRGGBB` / `#AARRGGBB`）。
- ブラウザ再検出はマージ（C# は置換）。重複の判定は実行ファイル+引数（C# と同じ）。
- 優先度は 1〜100（C# の説明文は 0-100 だが検証は設計指示どおり）。
- ダイアログは別ウィンドウではなくオーバーレイ。Esc でダイアログは閉じない。オーバーレイの下のコントロールへ Tab で移動できてしまう（マウスは遮断）。
- 言語/常駐の変更は保存後に「再起動が必要」のメッセージボックス。トレイメニューの文言は再起動まで旧言語のまま。
- トレイメニューの項目を「設定フォルダを開く」から「設定」に置換（`TrayMenu.OpenSettingsFolder` キーは未使用のまま残置）。

### 検証
- PrintWindow で全タブ・3つのダイアログ・ダーク・日本語・検証エラー表示を目視確認。クリック/文字入力は `PostMessage`（WM_LBUTTON*, WM_KEYDOWN+WM_CHAR）で駆動。
- 一時 APPDATA で UI から編集して保存し、JSON を確認: ブラウザの順序/有効/既定/複製/削除/再検出（DisplayOrder 1..n）、ルール追加、AlwaysResidentInTray 変更。ピッカーを再起動すると順序・無効が反映された。`--settings` の二重起動は転送されて 2 つ目は即終了。保存で非常駐プロセスが終了。
- 自動検証中に保存ボタンを押して実 HKCU に `browserselector` プロトコルが登録された（設定が `RegisterProtocol: true` だったため）ので、手動で削除済み。以降のテストは一時設定で `RegisterProtocol=false`。

### 未検証
- トレイ「設定」メニューの実クリック、実マウス/実キーボード操作（テストはメッセージ投入のみ）、ファイル選択ダイアログでファイルを選んだ後の動作（ダイアログがモーダルで開くことのみ確認）、「現在のサイズを取得」で値が変わるケース（窓がすでに設定と同じ寸法だった）、「既定のブラウザに設定」/「ログフォルダを開く」の実クリック、タスクバーのアイコン（タイトルバーは確認）、マルチモニタ/異DPI、スクリーンリーダー対応。


## Phase 6.5 結果

実施日: 2026-12-05 / メッセージボックス不具合の修正と E2E テストの追加。`cargo fmt --check`, `clippy --workspace --all-targets -D warnings`, `cargo test --workspace`、E2E（release）3 回連続成功。

### 1. 原因（確認済み）
- `bs-win::message_box` が `MessageBoxW(None, ...)` を所有者なし・TOPMOST なしで呼んでいた。ピッカーは常に最前面、設定ウィンドウもピッカー表示中は最前面なので、ボックスはそれらの背後に出る。UI スレッドはボックスのモーダルループ内にいるため、アプリが固まったように見えて操作もできなかった。レビューの診断どおり。
- E2E で実際に再現確認はしていない（修正済みの状態でテストを書いたため）。`--version` の箱が topmost であることはテストで保証している。

### 2. 修正
- `message_box::info/error(owner: Option<isize>, ...)`。常に `MB_SETFOREGROUND | MB_TOPMOST`、所有者がないときは `MB_TASKMODAL` も付ける。`App::owner()` が開いている設定/ピッカーの HWND を返す。
- 箱を残したのは窓がない場面（`--help`、`--version`、二重起動の失敗）と、窓の起動失敗・直接起動の失敗（所有者付き）のみ。ピッカーが開いているときの直接起動の失敗は、ピッカー内のエラー表示に出す。ピッカーでの起動失敗は元々インライン表示（確認済み）。
- 「再起動が必要」は箱をやめ、保存後に設定ウィンドウを閉じずにフッターへ注記を表示する（保存は完了済み。キャンセル/× で閉じる）。それ以外の保存は従来どおり閉じる。
- ファイル選択ダイアログは元から設定ウィンドウの HWND を所有者にしていた（問題なし）。
- ピッカーの `AlwaysOnTop` 設定を反映（以前は常に最前面）。
- 設定ウィンドウ: ダイアログ（オーバーレイ）表示中は Esc でダイアログだけ閉じる。Tab がオーバーレイの下のコントロールへ行く問題は、ダイアログ表示中は下のレイアウトを `visible: false`（Slint は不可視要素を Tab 巡回から外す。ソースで確認）にして解消。見た目は暗幕の下の設定画面が見えなくなる。
- E2E 用に環境変数 `BS_INSTANCE_NAME`（二重起動判定の名前を変更。実際に動いているインスタンスと干渉しない）を追加。

### 3. テスト（`crates/bs-app/tests/e2e.rs`、13 件）
実 exe を一時 `%APPDATA%`（`RegisterProtocol=false`、URL ルールなし、ブラウザは存在しない exe と `cmd /c exit`）で起動し、EnumWindows（プロセス ID で絞り込み）、WM_KEY*/WM_LBUTTON* の投入、PrintWindow の画素比較で確認。ガードの Drop で必ず kill。`Mutex` で直列化。
- `--version` の箱が topmost で、閉じるとプロセスが終了
- ピッカーでの起動失敗でメッセージボックスが出ず、ピッカーが残って Esc で閉じる（ログで起動試行も確認）
- ホットキーでダミーブラウザ起動 → 終了
- タイトルバーあり: CAPTION/SYSMENU/MINIMIZEBOX あり、MAXIMIZEBOX なし、アイコンあり。なし: SYSMENU/MIN/MAX なし
- AlwaysOnTop true/false と WS_EX_TOPMOST
- Esc でピッカー終了
- `--settings` の表示、アイコン、× で閉じてもファイルがバイト一致
- 設定の保存（変更なし）で JSON が有効のまま、保存ログあり
- ピッカーから転送された設定ウィンドウがピッカーより上（z 順）
- `--tray` が常駐しウィンドウなし → 2 つ目の起動が転送されて終了 → ピッカー表示 → Esc で閉じても常駐
- 常駐アイドルの Private < 8 MB（release のみ）
- 設定のダイアログを Esc で閉じてもウィンドウは残る
- CI: `cargo test --release -p bs-app --test e2e -- --test-threads=1` を追加。

### 4. テストできていないもの
- Tab 巡回がオーバーレイの下へ行かないこと（フォーカス位置を外から観測できない。Slint の仕様とソースの確認のみ）。
- 箱が前面（フォアグラウンド）になること自体（OS が背景プロセスへの前面化を拒否することがあるため topmost のみ検証）。
- 実機の実キーボード/マウス、トレイの実クリック、ファイル選択ダイアログの z 順、マルチモニタ/異 DPI、ピッカーでの起動失敗のエラーテキストの見た目（ログで起動試行のみ確認）。
- フレームなしピッカーは WS_CAPTION が残る（Slint の仕様。クライアント領域で覆われている）。


## Phase 5 結果

実施日: 2026-12-05 / ピッカーが保存済みの見た目設定をすべて反映するようになった。`cargo fmt --check`, `clippy --workspace --all-targets -D warnings` クリーン、`cargo test --workspace --release`（bs-core 82 + bs-win 19 + bs-app 26 + E2E 19）を 2 回連続で成功。

### 反映したもの
- **バックドロップ**: Mica / Acrylic / MicaAlt は DWM（`DWMSBT_MAINWINDOW/TRANSIENT/TABBED`）。SolidTranslucent と Opaque は C# と同じくバックドロップなしの不透明フォールバック（C# の SolidTranslucent も実体は不透明な単色 + `Window.Opacity`）。`EnableGlassEffect=false` は Opaque 扱い。
- **テーマ**: Light / Dark / System（システムはピッカーを開くたびに読む）。DWM のダークタイトルバー、`ui/theme.slint` のライト/ダークは C# の `Tokens.*.xaml` の値。
- **WindowOpacity**: `WS_EX_LAYERED` + `SetLayeredWindowAttributes`（0.3〜1.0 にクランプ、C# と同じ）。1.0 のときは何もしない（通常のウィンドウのまま）。
- **VisualSettings**: 背景色、グラデーション（開始/終了/縦・横・斜め）、メッセージ文字色、タイル寸法・背景/文字色・不透明度・角丸、立体表現 4 種、アイコンサイズ×倍率（名前非表示時は 1.5 倍、C# の `IconSizeConverter`）、名前表示、フォーカス枠（色・太さ・表示）、ロゴ（C# の `Logo2_SMALL.png` を 480px 幅に縮小して `assets/images/logo-small.png`）、URL 欄、初期サイズ、窓の角丸（DWM の none/small/round）、AlwaysOnTop、ShowTitleBar。
- **ロジックは bs-core の `appearance.rs`**（純関数 + テスト 10 件）: 設定 → 不透明な色への変換（`resolve`）、`blend`/`flatten`、`icon_px`、`gradient_angle`。bs-win に `window::opacity_alpha/set_opacity`、`dwm::query`（DWM 属性の読み出し。E2E 用）。bs-app に `Look` グローバル（Rust が算出値を流し込む）。
- **ホバー**: タイルの背景色と枠色を 120ms でアニメーション（色のみ）。
- **設定画面「表示」タブ**: グラデーションの有効チェック・方向・開始/終了色を追加（色欄は 5 → 7）。

### ソフトウェアレンダラによる近似・C# との差
- **アルファなし**: 半透明色は描画側で合成できないので、すべて `appearance::resolve` で不透明色に変換する。タイル背景が透明（alpha 0、WPF の既定）→ テーマのタイル色。半透明（0 < alpha < 255）→ ウィンドウ背景色に合成。「タイルの不透明度」→ タイル色をウィンドウ背景色へ寄せる（ブレンド）。アイコンや文字までは薄くならない（C# は Border 全体の `Opacity`）。
- **既定値 = テーマに従う**: C# は背景色（既定の白）を常に塗るので、Mica が見えずダークテーマでは文字と衝突する。背景色が白または alpha 0 のときは「カスタム背景なし」としてテーマ色 / バックドロップを使う。文字色（既定の黒）、フォーカス色（既定の青）も同様にテーマ色（文字色 / アクセント）へ置換。純白の背景を使いたい場合は `#FFFFFE` のようにする。
- **影**: Slint の `drop-shadow-*` は alpha 合成が前提で、Mica 上では黒（= DWM がガラス扱いにする色）になり見えない。そこで C# と同じ「ずらした不透明な角丸矩形」（+2, +3）にし、色はタイル色×0.55 をウィンドウ背景へ 40% 合成して求める。ぼかしなし。メモリも増えない。
- **ベベル**: グラデーション枠はソフトウェアレンダラが描けないため、上・左を明るく、下・右を暗くした 2px の帯 4 本で表現（角の円弧部分は帯なし）。Outline は 1.5px のアクセント色枠。
- **ホバー拡大（C# は 1.06 倍）**は省略（ソフトウェアレンダラでアイテムの拡大は不可）。背景/枠色の変化で代替。
- **WindowOpacity**: DWM バックドロップ併用時の見た目は未確認（下記）。Hamburger メニュー・更新バー・「起動後に閉じる」チェックボックス・URL 表示（読み取り専用）は C# にあるが未移植（範囲外）。
- 設定画面のライブプレビュー用タイルは作っていない（算出に Rust のコールバックが要り、安くないため）。

### メモリ（release、`--debug-mem` ではなく外部計測）
| 状態 | Private | PrivateWS | WorkingSet |
|---|---|---|---|
| ピッカー（グラデーション + 影 + ロゴ、491x300 相当、E2E） | 4.7 MB | － | － |
| 同（800x600、3 タイル） | 7.5 MB | 6.8 MB | 23.9 MB |
| 常駐アイドル（E2E） | < 8 MB（従来どおり 2 MB 台） | | |

35 MB の目標に対して十分に余裕。ロゴは 480x78 の PNG（組み込み約 90 KB）で、表示時のみ読み込まれる。

### 検証
- PrintWindow で確認（150% スケール）: ライト/ダーク、5 つのバックドロップ + ガラス無効、グラデーション（縦・斜め）、立体表現 4 種（影・ベベル・枠・なし）、名前非表示、URL 欄非表示、ロゴ（ライト/ダーク）、Default バッジ、フォーカス色/太さ/角丸 20/タイル不透明度 50%、設定「表示」タブの新項目。
- E2E 追加 6 件: バックドロップ種別と DWM 属性（`DwmGetWindowAttribute`）、ダークモード/角丸の DWM 属性、WindowOpacity と `WS_EX_LAYERED`/アルファ値、初期サイズ（クライアント領域 ±2px）、不透明モードのピクセル色（ライト/ダーク/カスタム背景/縦グラデーション）、グラデーション + 影 + ロゴでの Private < 35 MB。
- bs-app の単体テスト: `theme.slint` が Rust のパレット値を含むこと。

### 未検証
- Mica/Acrylic 上での WindowOpacity < 1（レイヤードウィンドウと DWM バックドロップの併用）。PrintWindow ではアルファが反映されず、実画面キャプチャも取れないため、目視していない。壊れる場合は Opacity を 1.0 に戻せば従来どおり。
- 実画面での Mica/Acrylic/MicaAlt の見た目と、窓の角丸 3 段階の見た目（DWM 属性の値のみ確認）。
- システムテーマ変更への追従（開くたびに読み取る実装。実際の切替は未確認）、ハイコントラスト、マルチモニタ/異 DPI。
- ホバーのアニメーションの見た目（静止画のみ）。


## Phase 7 結果

実施日: 2026-12-05 / システム連携（自動起動・ユーザー単位のブラウザ登録・プロトコルのパス更新）。

### 実装内容
- **自動起動**: `AppSettings.StartWithWindows`（既定 false、既存 JSON と互換）。`bs-win::autostart`（register / unregister / is_registered / is_current）が HKCU `Software\Microsoft\Windows\CurrentVersion\Run` の値 `BrowserSelectorRust` に `"<exe>" --tray` を書く。設定画面を開くときのチェック状態は**レジストリの実状態**から取り、保存時にチェックに合わせて登録/削除する（JSON の値はミラー）。
- **ユーザー単位のブラウザ登録**: `bs-win::browser_registration`。.iss と同じ構造を HKCU に書く（`Software\Clients\StartMenuInternet\<名>` + Capabilities の URLAssociations http/https・FileAssociations .htm/.html・DefaultIcon・shell\open\command、`Software\RegisteredApplications\<名>`、ProgID `<名>.http|https|htm|html` の `shell\open\command` = `"<exe>" "%1"`）。名前は `BrowserSelectorRust`（WPF 版と共存）。登録/解除後に `SHChangeNotify(SHCNE_ASSOCCHANGED)`。設定「一般」に「既定のブラウザとして登録」「登録解除」ボタン（即時実行、結果はステータス表示）。ロケール 3 言語に 6 キー追加。
- **CLI**: `--register` / `--unregister`（ヘルプにも記載。メッセージボックスはエラー時のみ。終了コード 0/1。インストーラ用）。
- **プロトコル**: 既存の HKCU 登録が `"<exe>" "%1"` を書くことを確認。`integration::refresh_stale` が起動時に、(a) RegisterProtocol が true でコマンドが現在の exe と違う、(b) 自動起動 / ブラウザ登録が**すでに存在**して exe パスが違う場合に再登録する（ユーザーが頼んでいない登録は作らない）。
- **exe パス**: すべて `std::env::current_exe()`。`bs-app/src/integration.rs` に集約。
- 環境変数 `BS_REG_NAME`: Run の値名とブラウザ登録名を差し替える（テスト用）。

### テスト
- 単体: autostart / browser_registration / protocol（使い捨て名、Drop ガードで後始末）、cli の新フラグ。
- E2E（2 件追加）: `--register` / `--unregister` でレジストリ状態が変わる、設定画面でチェック → 保存で Run 値が `"<exe>" --tray` になり JSON に反映、再度開くとチェック済み、外して保存で削除。Sandbox の Drop が使い捨て名の Run 値とブラウザ登録を必ず削除（全 E2E で `BS_REG_NAME` を設定するので、保存系テストが実際の値に触れない）。

### 未検証・注意
- Windows の「既定のアプリ」一覧に実際に表示されること、既定に設定した後のリンク起動（実機での手動確認が必要）。
- チェックボックスのクリック位置は固定座標（一般タブのレイアウトを変えるとテストの座標調整が必要）。
- Windows 11 では既定ブラウザの変更は「既定のアプリ」画面でユーザーが選ぶ必要がある（プログラムからは変更できない）。

## Phase 8 結果

実施日: 2026-12-05 / 自動更新（GitHub Releases の確認・ダウンロード・SHA256 照合・自己置換・再起動）。`fmt`, `clippy --workspace --all-targets -D warnings` クリーン、`cargo test --workspace --release`（bs-core 93 + bs-win 21 + bs-app 27 + E2E 21 + 更新 E2E 8）を 2 回連続で成功。

### 設計
- **リポジトリ**: 定数 `bs_core::update::DEFAULT_REPO = "Yosuke-Sh/BrowserSelectorRust"`（環境変数 `BS_UPDATE_REPO` で上書き）、API ベースは `DEFAULT_API`（`BS_UPDATE_API`）。リポジトリはまだ存在しないので、実 GitHub への通信は一切していない（テストの `Sandbox` は `BS_UPDATE_API` を閉じたループバックポートに固定）。
- **アセット構成**（`.github/workflows/release.yml` が生成、`bs-core/src/update.rs` の冒頭に仕様）: `browser-selector-<ver>-x64.zip`（中身は `browser-selector.exe`）、`BrowserSelectorRust-Setup-<ver>.exe`（Phase 9 で追加。ワークフローは TODO）、`SHA256SUMS.txt`（`<hex>  <ファイル名>`、C# と同形式）。**更新はzipを使う**（exe 単体より転送が小さく、ポータブル配布物と共通）。タグは `vX.Y.Z` / `vX.Y.Z-beta.1`（後者は prerelease）、Cargo.toml のバージョンとの一致を CI で検査。
- **ロジックは bs-core の `update.rs`**（I/O なし、単体テスト 11 件）: SemVer 2.0 の順序を持つ `Version`（`semver` クレートは使わず約 30 行。必要なのは比較だけ）、`select_update`（draft 除外、prerelease は設定次第、`-pre` 付きタグはフラグ忘れでも opt-in 扱い、スキップ版除外、最大版を選択）、アセット名一致、`parse_sums`/`verify`/`sha256_file`、`is_due`（間隔 1 時間以上、未来の時刻・解釈不能は「期限切れ」）、`url_allowed`（HTTPS かつ github.com / `*.githubusercontent.com` / API ホストのみ。平文 HTTP は `BS_UPDATE_API` 自体がループバック `http://` のときその同一ホストだけ）。
- **I/O は bs-app の `update.rs`**: `ureq` 3（rustls）を **呼び出しごとに生成して破棄**。非同期ランタイムなし、常駐スレッドなし。User-Agent `BrowserSelectorRust-Updater`、認証なし、`/repos/{repo}/releases?per_page=20`、本文サイズ上限（API 2 MB / sums 64 KB / zip 64 MB / インストーラ 128 MB）、`https_only`。403/429 を含む失敗はログのみ。ダウンロード先は `%LOCALAPPDATA%\BrowserSelectorRust\updates\`、SHA256SUMS 欠落・不一致はファイル削除して中止（コード署名なし。唯一の信頼の根は C# と同じ）。zip からは固定名 `browser-selector.exe` だけを取り出し（パス展開なし、書き込みサイズ上限、`MZ` 確認）、`self_replace` で置換。**置換に失敗したら**（Program Files で書込不可など）検証済みインストーラを `/SILENT` で起動（昇格が必要なら ShellExecute で通常起動）、なければリリースページを開く。旧 exe は置換成功時以外は触らない。
- **UI スレッド側は `update_ui.rs`**: 状態 `Idle/Checking/UpToDate/Available/Applying/Failed/PageOpened`。確認・適用はそれぞれ**都度起動して終わる**スレッド（結果は `invoke_from_event_loop`）。タイミングは、イベントループが回るとき（ダイレクト起動は対象外）に起動 8 秒後の 1 回、常駐ならさらに `slint::Timer` の 1 時間ごと。どちらも `CheckForUpdates` かつ `LastUpdateCheckUtc` から `UpdateCheckInterval` 時間以上のときだけ確認。成功時に `LastUpdateCheckUtc` を保存（失敗は保存しない = 次の tick で再試行）。見つかった更新は `update.json`（設定フォルダ）に保存し、非常駐でも次回のピッカーでバナーを出せる（起動時に現在版・スキップ版と照合して破棄）。
- **通知**: Slint の `SystemTrayIcon` にバルーン API はないので、**ピッカー下部の非モーダルバナー**（「v1.2.0 が利用可能 — 今すぐ更新 / このバージョンをスキップ / 後で」。ダウンロード中は文言のみ、失敗時は理由表示）。設定「更新」タブに現在版・最終確認（UTC）・状態・「今すぐ確認」「更新を適用」「スキップ」を追加（即時実行、保存不要）。「今すぐ確認」はスキップ版も報告する。メッセージボックスは使わない。ロケール 3 ファイルに 3 キー追加（`Settings.App.CurrentVersion`, `Update.Notification.Later`, `Update.Status.ReleasePageOpened`）。他は既存キーを流用。
- **再起動**: 置換後にイベントループを終了 → 単一インスタンス枠を解放 → 新 exe を起動（常駐なら `--tray`、非常駐は元のコマンドライン）。設定画面の保存は、更新タブが書く `LastUpdateCheckUtc`/`SkippedUpdateVersion` をディスクから読み直して上書きを防ぐ。
- **隠しフラグ**: `--print-version [ファイル]`（stdout またはファイルへバージョンだけ）、`--update-now [再起動引数…]`（間隔を無視して確認・適用し、置換後に `<exe> <引数>`（既定 `--tray`）を起動。失敗は終了コード 1）。どちらもヘルプには載せない。

### 追加した依存と exe サイズ
- `ureq 3.5`（`rustls`、ring + webpki-roots）、`sha2 0.11`（bs-core）、`zip 9.9`（`deflate-flate2` のみ。miniz_oxide）、`self-replace 1.5`、`serde_json`（bs-app にも。bs-core と同一）。クレート数（`cargo tree` の一意数）は 330 → 388。
- **release exe: 12,196,864 → 13,989,888 バイト（+1.79 MB、11.63 → 13.34 MiB）**。大半は rustls/ring と zip。

### メモリ（release、E2E `resident_check_finds_the_update_and_memory_returns_to_baseline`）
常駐（`--tray`、`CheckForUpdates=true`）の Private: **確認前（5 秒時点）2.34 MB → 確認完了 3 秒後 2.37 MB（+0.03 MB）**。確認スレッド・HTTP クライアント・TLS 状態は確認後に残らない。テストは確認後 < 8 MB、増分 < 1.5 MB を保証。ダウンロード・展開（zip 5 MB 級）中のピーク値は未計測。

### テスト
- 単体: `bs-core/src/update.rs` 11 件（SemVer 順序、不正バージョン、リリース選択、アセット名、JSON、sums、SHA-256、ISO8601、期限判定、URL ポリシー）。
- `crates/bs-app/tests/update.rs`（8 件、`std::net::TcpListener` の偽サーバー）: 更新検出 → ダウンロード → ハッシュ OK → **exe の複製を置換** → 再起動された新 exe が `--print-version` で 9.9.9 を出力（新 exe は実 exe のバージョン文字列を 9.9.9 にパッチしたもの）、ハッシュ不一致で中止し旧 exe がバイト一致で無傷、sums 欠落で zip を取りに行く前に中止、最新なら何もしない、常駐の自動確認（1 回の API 呼び出し、`LastUpdateCheckUtc` 保存、`update.json`、メモリ）、未来日時の時刻は期限切れ扱い、ピッカーのバナー表示と「後で」で消える、「スキップ」で `SkippedUpdateVersion` 保存。User-Agent も検証。
- CI: `ci.yml` に更新テストを追加、`release.yml`（タグ `v*` → ビルド → zip + `SHA256SUMS.txt` → GitHub Release）を新規追加。

### 未検証
- **実際の GitHub API / HTTPS / リダイレクト**（objects.githubusercontent.com 経由のダウンロード）。リポジトリ未作成のため。TLS（rustls）のハンドシェイク自体も通っていない（テストは平文ループバックのみ）。ルート証明書は webpki-roots（企業プロキシの独自 CA は未対応）。
- Program Files にインストールした exe での置換失敗 → インストーラ `/SILENT` / リリースページへのフォールバック（コードのみ。インストーラ自体は Phase 9）。
- 設定「更新」タブの見た目と 3 ボタンの実クリック（Slint のコンパイルと状態更新のコードのみ。ピッカーのバナーは画面キャプチャとクリックで確認済み）、ロケール 3 言語での文言の見た目（幅が狭いと文言が省略される）、バナーがタイルと重なる極小ウィンドウ。
- 非常駐で元のコマンドラインを使う再起動（URL 付きで開いたピッカーからの更新）、トレイのバルーン通知（Slint 非対応のため未実装）。
- 置換直後の旧 exe 削除ヘルパー（`self-replace` の `.__selfdelete__.exe`）は E2E で消えることを確認したが、ウイルス対策ソフトが介入する環境は未確認。


## Phase 9 結果

### 成果物
- `installer/BrowserSelectorRust.iss`（UTF-8 BOM 付き。日本語/英語）、`scripts/build-installer.ps1`（cargo build → ISCC → `dist/`。版は `crates/bs-app/Cargo.toml`）、`scripts/package-release.ps1`（zip + インストーラ + `SHA256SUMS.txt` を `dist/` に生成。ローカルと CI 共通）、`scripts/update-winget-manifest.ps1 -Version x.y.z`（`packaging/winget/` のテンプレートに `dist/SHA256SUMS.txt` の値を埋めて `dist/winget/<ver>/` に出力）。`dist/` は gitignore。
- インストーラ: **ユーザー単位（管理者権限なし）**、既定先 `%LOCALAPPDATA%\Programs\BrowserSelectorRust`、新 AppId `{06DFBE41-4A8D-4C77-9AD2-2C8156331EBF}`（変更禁止のコメント付き）、.NET チェックなし。タスク: デスクトップアイコン（オフ）、Windows 起動時に自動起動（オフ、`--enable-autostart`）、既定ブラウザ候補として登録（オン、`--register`）。完了ページの起動はサイレント時スキップ。`/SILENT`（アプリ内更新）のときだけ `--tray` で再起動、`/VERYSILENT` は起動しない。
- 上書き更新: 同一 AppId。`PrepareToInstall` で `--quit` を送って終了を待ち、`CloseApplications` は保険。アンインストール: `--quit` → `--unregister` → `--disable-autostart`、`updates` キャッシュ削除。`%APPDATA%\BrowserSelectorRust` は確認ダイアログ（既定「いいえ」）で、サイレント時は必ず残す。
- アプリ側に追加した CLI: `--enable-autostart` / `--disable-autostart`、`--quit`（パイプ経由で常駐側に終了を依頼。常駐がなければ何もしない）。ヘルプとテスト（cli 単体 + E2E 1 件）を追加。
- `release.yml`: タグ `v*` → バージョン一致検査（タグ = Cargo.toml）→ choco で Inno Setup → `package-release.ps1` → `softprops/action-gh-release`（タグに `-` があれば prerelease）。
- winget: `packaging/winget/YosukeSh.BrowserSelectorRust{,.installer,.locale.en-US}.yaml`（スキーマ 1.10.0、`InstallerType: inno`、`Scope: user`）。WPF リポジトリに winget マニフェストはなかったため識別子は新規。提出はしていない。
- バージョン: workspace の全クレートを **0.9.0** に（リリース候補として 1.0.0 は Phase 10 で）。CHANGELOG.md と README のインストール節を追加。

### 実機テスト（ユーザー環境で 1 回実施）
- `/VERYSILENT /SUPPRESSMSGBOXES /DIR=%TEMP%\bsinst /TASKS=` で導入: ファイル 6 つ、HKCU の Uninstall キー、スタートメニューのフォルダを確認、`--print-version` は 0.9.0。
- 常駐（`--tray`）中に同じインストーラで上書き: 常駐プロセスは終了コード 0 で終了し、置換成功。
- `/TASKS=register,autostart` で登録・Run 値が作成され、`unins000.exe /VERYSILENT` で全削除（ファイル、Uninstall キー、ショートカット、Run 値、登録キー）。`%APPDATA%\BrowserSelectorRust` は残った。テスト中は `BS_REG_NAME` / `BS_INSTANCE_NAME` で名前を分け、実際の `BrowserSelectorRust` 登録キーには触れていない。

### 未検証
- 実際の GitHub 上での release.yml 実行（リポジトリ未作成）、choco での Inno Setup 導入、winget validate / 提出、対話モードの画面（言語選択・タスクページ・アンインストール確認ダイアログ）、更新からの `/SILENT` 実行、Program Files など書込不可パスへの導入。LICENSE ファイルがリポジトリに無く、winget の `License: MIT` は WPF 版に合わせた仮置き。


## Phase 10 結果

実施日: 2026-12-05 / ドキュメント整備と仕上げ（新機能なし、バージョンは 0.9.0 のまま）。`cargo fmt --all --check`、`clippy --workspace --all-targets -D warnings` クリーン、`cargo test --workspace --release -- --test-threads=1`（bs-core 93 + bs-win 21 + bs-app 27 + E2E 22 + 更新 E2E 8 = 171 件）成功。

### 追加・更新したドキュメント
- `README.md`: 全面書き換え（特徴、インストール、CLI 表（`bs-core` の `HELP_TEXT` から作成）、設定の場所、メモリの実測値と測定方法、ビルド、テスト、構成、WPF 版との違い）。スクリーンショット欄は準備中。
- `docs/USER_MANUAL.md`: ピッカーの操作、設定画面（タブごと）、URL ルール（修正後のワイルドカードと例）、トレイ / 自動起動 / 既定のブラウザ、更新、トラブルシューティング（ログ、初期化、メッセージボックス、WPF 版へ戻す方法とプロトコル登録の注意）。
- `docs/MIGRATION_FROM_WPF.md`: 全フェーズの差異・省略を集約した機能差分表、設定の取り込み仕様、共存の仕組み。
- `docs/ARCHITECTURE.md`: クレートの責務、起動フロー、ウィンドウの寿命とメモリ設計、スレッド、`unsafe` の場所、Slint との結びつき、テスト戦略。
- `CHANGELOG.md`: 未リリースの項目を追加。

### コード整理（挙動の変更なし）
- `grep` で `TODO` / `FIXME` / `unimplemented` / 「not yet」を確認: 該当なし。非テストコードの `unwrap()` / `expect()` はなし（`build.rs` のビルド時 `expect` のみ）。`#[allow(dead_code)]` は E2E の共通コード（`tests/common/mod.rs`）のみ。`shortcut:` は 2 件（`settings_store.rs` の保存リトライなし、`url.rs` の URL パーサの制限）で、いずれも意図した制限。
- `--help` の使用法を `BrowserSelector.exe` → `browser-selector.exe` に修正。
- `clippy -W clippy::pedantic` を確認: 警告の大半は `must_use`（約 60）、数値キャスト（約 120。UI の座標計算など値域が明らかなもの）、`# Errors` 節、doc のバッククォート、`windows` crate 呼び出し周りの raw pointer 警告。バグにつながるものはなく、CI では有効にしない。有効にするなら `#![warn(clippy::pedantic)]` ではなく、`cast_*` と `must_use_candidate` を許可した上で `redundant_closure_for_method_calls` などを直すのが現実的。

### 残した課題（コード側）
- ロケールキー `TrayMenu.OpenSettingsFolder` は未使用（3 言語のファイルに残置）。
- 保存時のリトライなし、URL パーサの制限（パーセントデコード・IDN・`..` 正規化なし）、ログのローテーションなし、時刻は UTC。
- 更新テスト `picker_banner_shows_the_cached_update_and_later_hides_it` が、他の作業と並行したときに 1 回だけ「banner hidden」でタイムアウトした（単独の再実行と全体の再実行はいずれも成功）。実クリックの座標とタイミングに依存するため、PC を操作しながら E2E を流さないこと。

## 現状まとめ

### 完了したフェーズ
Phase 0（スパイク）〜 Phase 9（配布）と Phase 4.5 / 6.5（手動テストの修正）、Phase 10（ドキュメント）。実施順は Phase 6 が Phase 5 より先。バージョンは **0.9.0**（リリース候補）。

### 最終指標（release ビルド。測定方法は各フェーズの記録を参照）

| 項目 | 結果 | 目標 | 測定 |
|---|---|---|---|
| 常駐アイドル（トレイのみ） | Private 2.4 MB / PrivateWS 0.7 MB | ≤ 8 MB | Phase 4、`measure-memory.ps1`、起動 3 秒後 |
| ピッカー表示中 | Private 4.6 MB / PrivateWS 3.5 MB（Phase 5 の見た目込みで 約 4.7〜7.5 MB） | ≤ 35 MB | Phase 4 / 5、実設定 3 タイル |
| 設定画面表示中 | Private 10.2 MB / PrivateWS 9.0 MB | ≤ 35 MB | Phase 6、`-Window Settings` |
| 100 回開閉後 | Private 3.85 MB（増加 +0.19 MB、ハンドル / GDI / USER は増加なし） | リークなし | Phase 4 |
| 更新確認後の常駐 | 確認前 2.34 MB → 確認後 2.37 MB | 増分 < 1.5 MB | Phase 8 の E2E |
| 起動 → ピッカー表示 | 約 54〜58 ms（`main` 到達まで 12〜18 ms） | ≤ 150 ms | Phase 3。プロセス作成時刻基準、最初のフレームではなく「HWND 取得」時点。OS のプロセス起動が重い環境では Phase 0 のように 130〜280 ms 余計にかかりうる |
| exe サイズ | 13.99 MB（13,991,424 バイト） | － | Phase 8 以降（Phase 3 では 8.9 MB、設定画面で 12.0 MB、更新で +1.8 MB） |
| テスト | 171 件（bs-core 93、bs-win 21、bs-app 27、E2E 22、更新 E2E 8） | 全件成功 | 本フェーズ |

### 既知の制限・未解決
- ソフトウェアレンダラのため、半透明は不透明色への近似、ホバー拡大とぼかし影は無し。
- 未検証（手動確認が必要）: 実画面での Mica / Acrylic / MicaAlt と WindowOpacity < 1 の併用、トレイの実クリックとメニュー、ホバー、マルチモニタ / 異 DPI、ハイコントラスト、システムテーマ切替への追従、フレームなし窓のドラッグ移動、ファイル選択ダイアログ操作、Windows の「既定のアプリ」一覧への表示と既定設定後のリンク起動、実際の GitHub への更新通信（HTTPS / リダイレクト）と置換、インストーラの対話モード・Program Files への導入。
- 設定画面は WPF 版の一部機能を省略（インポート / エクスポート、言語管理、ログビューア等。`docs/MIGRATION_FROM_WPF.md` 参照）。
- `winget` の `License: MIT` は WPF 版に合わせた仮置き。コード署名なし（SmartScreen の警告）。

### リリースまでに必要な作業（ユーザー対応）
1. GitHub リポジトリ `Yosuke-Sh/BrowserSelectorRust` を作成し、初回 push（`DEFAULT_REPO` はこの名前を前提。変える場合は `bs_core::update::DEFAULT_REPO` と winget マニフェストを更新）。
2. `LICENSE` を追加（README の記載とマニフェストの `License` を合わせる）。
3. 手動確認（上記「未検証」のうち、少なくとも次）: ピッカーの見た目（Mica / ダーク）、トレイ操作、既定のブラウザとして登録 → 「既定のアプリ」で選択 → リンクを開く、インストーラの通常インストール / 上書き / アンインストール。
4. README のスクリーンショットを撮って `docs/images/` に置く。
5. バージョンを 1.0.0 に上げ（`Cargo.toml`、`CHANGELOG.md`、winget 用）、タグ `v1.0.0` を push して `release.yml` を実行し、生成物（zip、インストーラ、`SHA256SUMS.txt`）を確認。
6. 実リリースに対して更新機能を確認（0.9.0 から 1.0.0 へのアプリ内更新）。
7. `scripts/update-winget-manifest.ps1 -Version 1.0.0` でマニフェストを作り、`winget validate` → winget-pkgs へ提出。

## 1.0 に向けた計画（Phase 11〜15）

作成日: 2026-12-23。0.9.2 の調査で見つかった課題をすべて解消し、1.0.0 を公開するまでの計画です。

**方針の変更（2026-12-23）**: 次の正式な公開は 1.0.0 にします。0.9.3 などの 0.9 系は公開しません。公開の前に、RC（`1.0.0-rc.N`）だけはプレリリースとして公開できます。Phase 11 で直した不具合も、公開済みの 0.9.2 には 1.0.0 まで届きません。

### 進め方

- 実装は Sonnet のサブエージェントに 1 フェーズずつ委譲し、Opus が差分とテスト結果をレビューしてから次へ進む。`app.rs` / `picker.rs` を複数フェーズで触るため、並行実施はしない。
- フェーズごとにブランチを切り、項目ごとにコミットする。バグ修正は、先に失敗するテストを書き、修正後に通ることを確認する。
- 各フェーズ共通の完了条件: `cargo fmt --all --check`、`cargo clippy --workspace --all-targets -- -D warnings`、`cargo test --workspace`、E2E、更新 E2E がすべて成功し、「Phase N 結果」を本書に追記していること。
- テストは `Sandbox`（一時 `%APPDATA%`、`BS_INSTANCE_NAME`、`BS_REG_NAME`）で行い、実際の設定、レジストリ登録、常駐インスタンスに触れない。
- push、タグ、リリース公開、winget 提出は、そのつどユーザーの承認を得る。

| フェーズ | 内容 | リリース | 状態 |
|---|---|---|---|
| 11 | リンクの破損・消失、設定の巻き戻り | 1.0.0 | 完了（2026-12-23、レビュー済み） |
| 12 | ライセンス表示、リリース手順、文書 | 1.0.0 | 完了（2026-12-23、レビュー済み） |
| 13 | ブラウザ検出、ピッカー、ログ、バージョン表示 | 1.0.0 | 完了（2026-12-23、レビュー済み。13-3 と 13-5 は手動確認が残り） |
| 14 | 設定の入出力、CI と依存関係 | 1.0.0 | 完了（2026-12-24、レビュー済み） |
| 15 | 手動確認、試用、公開 | 1.0.0 | 確認済み、1.0.0 を公開（winget は未提出） |

**再開時の状態（2026-12-24）**
- Phase 11〜14 は PR #1 で `main` にマージ済み。`1.0.0-rc.1` を公開し、手動確認が済んだため `1.0.0` を公開する。経過は「Phase 15 結果」を参照。
- 残り: winget への提出（別途承認が必要）、README 用のスクリーンショット、Dependabot の PR。

**テスト実行時の注意（Phase 11 での教訓）**
- exe を手で起動するときも、`BS_INSTANCE_NAME`、`BS_REG_NAME`、一時フォルダの `APPDATA` / `LOCALAPPDATA` を必ず設定する。`browsers.json` が壊れていると、検出した実際のブラウザが起動する（Phase 11 では Chrome が開いた）。
- ダミーブラウザには `tests/common/recorder.rs` を使う。コンソール型の exe は使わない（ターミナルのウィンドウが大量に残る）。
- プロセスを名前で終了しない（ユーザーの常駐インスタンスも止まる）。GUI テストは直列で実行し、実行中はマウスとキーボードに触れない。

### Phase 11: データを壊す不具合の修正

**11-1. URL を変更せずに渡す**（`bs-core/src/cli.rs`、`rules.rs`）
- 現状: `normalize_url` が URL 全体を % デコードし、8191 文字を超えた分を無言で切り捨てる。`%26` や `%23` が区切り文字に変わり、リンク先が変わる。
- 対応: デコードをやめる。長さの上限は、起動コマンド全体が Windows の上限（32,767 文字）に収まる値に見直し、超えた場合は切らずにエラーを表示する。
- 互換: 日本語パスなど、デコード後の文字列を前提にした既存ルールが動かなくなるのを防ぐため、ルールの照合だけは「元の URL」と「デコードした URL」のどちらかに一致すればよいことにする。設定画面の「URL をテスト」も同じ関数を通す。
- テスト: `%2F` `%26` `%23` `%25` `%20` を含む URL が、直接起動、ピッカー、転送の 3 経路で 1 文字も変わらずに届くこと。

**11-2. 同時に開いたリンクを失わない**（`bs-app/src/app.rs`、`bs-win/src/single_instance.rs`）
- 現状: 非常駐で 4 件同時に開くと 1 件しか起動しない（16 件中 4 件）。終了コードは全件 0。
- 対応（受信側）: 受信したメッセージを自前のキューに入れ、イベントループはそこから取り出す。終了時はパイプのスレッドを止めて単一インスタンスの枠を解放した後、キューに残った URL ごとに自分の exe を起動し直す。`serve` が停止時に読み取り済みのメッセージを捨てる処理も直す。`--quit` は再起動の対象にしない。
- 対応（送信側）: 書き込み後に `FlushFileBuffers`（`File::sync_all`）で読み取り完了を待つ。失敗した場合は、上限時間つきで枠の取得からやり直し、取得できれば自分で開く。プロトコルの形式は変えず、0.9.2 の常駐プロセスとも通信できるようにする。
- テスト: 4 件同時 × 複数回で全件が 1 回ずつ開くこと。ピッカーを閉じる瞬間の転送、常駐時の同時転送、`--quit` との競合も確認する。

**11-3. 起動時に設定を巻き戻さない**（`app.rs` の `launch_browser`）
- 現状: ピッカーを開いた時点の一覧で `browsers.json` 全体を上書きし、その間に保存した変更を消す。
- 対応: 起動成功後にディスクから読み直し、ID が一致するブラウザの `UseCount` / `LastUsed` だけを更新して保存する。読めない場合や ID がない場合は保存しない。
- テスト: ピッカー表示中にブラウザを追加してから起動し、追加分が残ること。

**11-4. ローカルの HTML ファイルを開く**（`bs-core/src/url.rs`、`picker.rs`）
- 現状: `.htm` / `.html` の候補として登録しているのに、`C:\a.html` が `https://C:\a.html` になる。
- 対応: ドライブ付きの絶対パスと UNC パスを `file:` URL に変換する（空白、`#`、`%`、日本語をエスケープ）。ピッカーの検証は `file` も許可し、`javascript:` などは引き続き拒否する。
- 併せて、カスタムプロトコル `browserselector://` で受け取った URL が正しく開くかを確認する。コード上は `https://browserselector://…` になる疑いがある（未再現）。移植元の仕様を確認し、壊れていれば直す。

### Phase 12: 公開条件の整備

- **12-1. Slint のライセンス表示**: 無償ライセンス 2.0 の条件を満たすため、README に「Made with Slint」バッジを載せる。
- **12-2. 依存ライセンスの同梱**: `cargo-about` で一覧を生成し、`LICENSE` とともに zip とインストーラに入れる。更新機能は zip から `browser-selector.exe` だけを取り出すため、ファイル追加の影響はない（更新 E2E で確認）。
- **12-3. プレリリースのバージョン**: `release.yml` で、タグと `Cargo.toml` のバージョンを `-rc.1` まで含めて完全一致させる。exe、zip、インストーラの名前がそろい、RC から正式版へ更新できるようになる。`1.0.0-rc.1` → `1.0.0` の更新を単体テストで確認する。
- **12-4. 文書**: README（バージョン、MIT ライセンス）、USER_MANUAL（バージョン、GitHub 通信の記述）、MIGRATION、ARCHITECTURE、CHANGELOG を更新する。README と USER_MANUAL のバージョン番号は、古くならないよう「最新版は Releases を参照」に置き換える。
- **12-5. リリースの準備**: バージョンを 0.9.3 にして、手元で配布物を作る。公開はしない（実機での更新確認は Phase 15）。

### Phase 13: 使い勝手の改善

- **13-1. ブラウザ検出**（`bs-win/src/registry.rs`）: `HKCU` の App Paths と、`HKLM` / `HKCU` の `StartMenuInternet` も参照する。パスで重複を除き、自分自身と WPF 版は候補から外す。既存の表示順は変えない。
- **13-2. タイルのスクロール**（`picker.slint`、`picker.rs`）: 収まらないときだけ縦スクロールにする。矢印キーで選んだタイルが見える位置まで動くこと。収まる場合の見た目と、ピッカー表示中 35 MB 以下の目標は維持する。
- **13-3. カウントダウンの誤停止**: まず原因を調べる（再現試験 3 回中 2 回で不発。窓がカーソルの下に開いたときの移動イベントを疑っている）。その場合は、最初の座標を基準にし、実際に動いたときだけ停止する。原因が違えば、修正前に計画を見直す。
- **13-4. ログの URL**（`app.rs`）: 起動引数と起動先のログを、スキームとホスト名だけに短縮する。ファイルはパスを出さない。ユーザー名、パスワード、クエリがログに残らないことをテストする。
- **13-5. アプリ一覧のバージョン**（`integration.rs`）: 起動時、Inno Setup のアンインストール情報の `InstallLocation` が自分のフォルダと一致する場合だけ、`DisplayVersion` と `DisplayName` を現在の版に合わせる。ポータブル版では何もしない。

### Phase 14: 設定の入出力と CI

- **14-1. エクスポート / インポート**: 5 つの設定ファイルを 1 つの JSON にまとめる。インポートは全項目を検証してから反映し、直前の設定をバックアップする。途中で失敗したら元に戻す。取り込んだブラウザは任意の exe を起動できるため、反映前に確認を表示する。文言は 3 言語に追加する。
- **14-2. 依存関係の検査**: CI に `cargo-deny`（脆弱性、ライセンス、取得元）を追加する。初回の指摘はこのフェーズで解消する。
- **14-3. 自動更新 PR**: Dependabot を Cargo と GitHub Actions に設定する（週 1 回、まとめて 1 件）。
- **14-4. Actions の固定**: すべてコミット SHA で指定し、コメントにバージョンを残す。
- **14-5. 依存関係の更新と再計測**: 依存関係を更新し、メモリを再計測する。Phase 12 で変更した `release.yml` は、RC のタグで初めて動くので、そこで確認する。

### Phase 15: 確認と 1.0.0 の公開

手動確認（ユーザー。2026-12-23 の決定: 途中のフェーズでは行わず、Phase 14 の完了後にここでまとめて行う）:
- [x] 既定のブラウザに設定し、メールやチャットのリンクと `.html` ファイルを開く
- [x] ブラウザから `browserselector://https://example.com` を開く
- [x] トレイのクリックとメニュー
- [x] Mica / Acrylic / MicaAlt と、不透明度を下げた場合の見た目
- [x] 複数モニタ、異なる表示倍率、ハイコントラスト、テーマ切り替え
- [x] インストーラの新規、上書き、アンインストール（対話操作）
- [x] 常駐時、リンクを開いたときにピッカーが前面に出てキー入力を受け取る
- [x] マウスに触れずにリンクを開き、カウントダウンが止まらないこと（13-3。拡大率の異なるモニタでも試す。止まった場合はログを確認）
- [x] 更新後、「インストールされているアプリ」のバージョンが新しくなること（13-5）
- [x] 設定のエクスポートとインポートを実際のマウスとキーボードで行う（14-1。保存ダイアログの拡張子と上書き確認、長い一覧のマウスホイールでのスクロール、日本語と中国語の表示、ダークテーマ）
- [x] 別の PC（またはブラウザのない環境）で書き出したファイルを取り込む（14-1）
- [x] push 後、GitHub Actions の CI（`cargo deny check` を含む）が成功し、Dependabot の設定がエラーにならないこと（14-2〜14-4。`release.yml` は RC のタグで確認）

公開手順:
1. README 用のスクリーンショットを撮る（ユーザー）。
2. `1.0.0-rc.1` をプレリリースとして公開し、数日使う。見つかった不具合は RC を重ねて直す。0.9.2 から RC への更新は、「プレリリースを含める」をオンにして行う。
3. バージョンを `1.0.0` にする。CHANGELOG の `[0.9.3]` とそれ以降の項目は `[1.0.0]` にまとめる。README と USER_MANUAL の「1.0 より前の版はプレリリース」の記述を削除する。
4. `1.0.0` を公開し、直後に 0.9.2 からのアプリ内更新を確認する。0.9.2 と RC の両方から確認する。1.0.0 はプレリリースではないので、どちらも既定の設定で表示される。
5. winget のマニフェストを作成、検証し、提出する。

**1.0.0 の公開条件**: Phase 11〜14 が完了し、手動確認がすべて済み、RC の試用中にリンクの破損・消失と設定の消失が 1 件もないこと。

### 対象外

- **コード署名**: 証明書の費用と本人確認が必要なため、1.0 の条件にしない。SmartScreen の警告は README に明記する。
- 言語ファイルの管理画面、ログビューア、MSI（6 章の方針どおり）。

## Phase 11 結果

4 件の不具合を修正しました。いずれも、失敗するテストを先に書き、修正後に成功することを確認しています。

| 項目 | 修正前の結果 | 対応 |
|---|---|---|
| 11-1 URL の破損 | `%26` が `&` に変わる。長い URL は 8191 文字で切れる | デコードと切り捨てを廃止。20,000 文字（UTF-16 単位）超はエラー |
| 11-2 リンクの消失 | 4 件同時に開くと失敗する | 受信キューと起動し直し、送信側の `FlushFileBuffers` と再試行 |
| 11-3 設定の巻き戻り | 追加したブラウザが起動後に消える | 起動後に読み直し、`UseCount` / `LastUsed` だけを更新 |
| 11-4 ローカルファイル | `https://C:\…` になる | `file:` URL に変換 |

**カスタムプロトコル**: 実際に壊れていました（`browserselector://https://…` が `https://browserselector://https://…` になる）。WPF 版には接頭辞を外す `ExtractUrlFromProtocol` がありますが、起動処理からは呼ばれていません。同じ仕様で接頭辞を外すように直しました。

**計画との差分**
- プロトコル経由のローカルファイル、UNC パス、`file:` URL は開きません（Web ページから呼び出せるため）。
- `HTTPS://` のような大文字のスキームに `https://` が重ねて付く不具合も直しました。
- 閉じる要求が、差し替わった後のピッカーを閉じないようにしました（ピッカーを閉じる瞬間の転送で URL が失われるため）。
- 更新の再起動時は、新しいプロセスが枠を取得してから、残ったリンクを開きます。
- テスト用のダミーブラウザは、`rustc` で作る GUI の小さな exe にしました。コンソール型の exe では、リリース版のテストを実行するとターミナルが開いたまま残りました。

**テスト**: `cargo test --workspace` は 186 件（bs-core 96、bs-win 22、bs-app 29、E2E 31、更新 E2E 8）。0.9.2 の exe とは、旧常駐と新送信側、新常駐と旧送信側の両方向で転送できることを確認しました。

**未検証・既知の点**
- 11-2 の修正直後に、同時起動のテストで 1 件だけ URL が届かない失敗が 1 回ありました。その後は再現せず、原因は特定できていません。
- GUI テストはまれに失敗します（窓が出ない、Esc が効かないなど）。更新 E2E（release）でも 11 回中 1 回失敗し、テスト名は記録できていません。原因は未特定で、デスクトップの操作との競合や、ビルド直後の実行との関係を疑っています。
- ブラウザがカスタムプロトコルの URL を `browserselector://https//…` に書き換えた場合も、元に戻して開きます（レビューで追加）。実際のブラウザからの呼び出しは未確認です。
- エクスプローラからの `.html` の起動と、実際のカスタムプロトコルの呼び出し（手動確認が必要）。
- 終了処理中に届いた URL なしの要求（`--settings` など）は、引き継がれません。

**レビュー（Opus）**: 合格。release ビルドを対象に、次を独立して確認しました。
- 6 件同時、15 ms 間隔、CPU 負荷下の 3 条件で計 192 件のリンクを開き、消失と重複はどちらも 0 件（修正前は 16 件中 12 件が消失）。
- E2E 31 件を 3 回、更新 E2E 8 件を 8 回実行し、すべて成功。上記の「まれな失敗」は再現せず、原因は未特定のままです。再発したら、テスト名とログを記録してください。
- URL なしの要求が終了処理中に失われる点は、再操作で済むため許容します。

## Phase 12 結果

公開に必要なライセンス表示、リリース手順、文書を整え、0.9.3 を手元で作成しました。push、タグ、公開、winget への提出はしていません。

| 項目 | 対応 |
|---|---|
| 12-1 Slint のライセンス表示 | 無償ライセンス 2.0 の条件 2(b) に従い、公式の「Made with Slint」バッジを README に掲載 |
| 12-2 依存ライセンスの同梱 | `about.toml` / `about.hbs` を追加。パッケージ作成時に `THIRD-PARTY-LICENSES.txt` を生成し、`LICENSE` とともに zip とインストーラに同梱。Slint は無償ライセンス 2.0 として掲載 |
| 12-3 プレリリースのバージョン | タグと 3 クレートの `Cargo.toml` を完全一致で確認。`1.0.0-rc.1` → `1.0.0` の単体テストを追加 |
| 12-4 文書 | README、USER_MANUAL、MIGRATION、ARCHITECTURE、CHANGELOG を現状に合わせて更新 |
| 12-5 リリースの準備 | バージョンを 0.9.3 にし、`dist` に zip、インストーラ、`SHA256SUMS.txt` を生成 |

**計画との差分**
- `cargo-about` 0.9.3 には、`LicenseRef` の本文を指定すると落とす不具合があるため、`about.toml` に回避策を入れました（ファイル側の `license = "MIT"`。一覧上は MIT になりません）。版を上げて挙動が変わった場合は、パッケージ作成が失敗します。
- `cargo-about` は、本文が見つからない場合に `--fail` を付けても警告だけで終わるため、ビルドスクリプトで警告を検出して失敗させます。
- 更新 E2E は、プレリリースのバージョンでは失敗する作りでした（差し替える版の文字数が合わない）。合わせて直しました。
- 更新 E2E の偽 zip に、ライセンスのファイルを追加しました。
- 同時に開いたリンクのうち、ピッカーを出すものは後から届いたものに置き換わります。文書と CHANGELOG にそのとおり記載しました。

**テスト**: `cargo test --workspace` は 187 件（bs-core 97、bs-win 22、bs-app 29、E2E 31、更新 E2E 8）。release の E2E 31 件と更新 E2E 8 件も成功しました。`fmt` と `clippy` も成功しています。そのほかに次を確認しました。
- 一時的に 1.0.0-rc.1 にして、exe、zip、インストーラ、`SHA256SUMS.txt`、winget の名前とバージョンがそろうこと、更新 E2E が成功すること。
- `release.yml` のタグ確認のスクリプトを手元で実行し、一致するタグだけが通ること。
- ライセンスの許可の不足と、本文の欠落で、パッケージ作成が失敗すること。

**未検証・既知の点**
- **0.9.x は GitHub でプレリリースとして公開するため、0.9.2 の既定の設定では 0.9.3 がアプリ内更新に表示されません。** 「プレリリースを含める」をオンにして保存する必要があります。
- 0.9.2 から 0.9.3 へのアプリ内更新（実機。公開後に実施）。
- インストーラは実行していません。ライセンスのファイルが含まれることは、ISCC のコンパイルログで確認しました。
- GitHub Actions 上の `release.yml`（`cargo-about` の導入を含む）は未実行です。
- 更新は exe だけを置き換えるため、インストール済みの環境にライセンスのファイルは追加されません（インストーラで上書きすると追加されます）。

**レビュー（Opus）**: 合格（12-5 の公開と実機確認を除く）。次を独立して確認しました。
- zip の中身は exe、`LICENSE`、`THIRD-PARTY-LICENSES.txt` の 3 点で、zip とインストーラのハッシュは `SHA256SUMS.txt` と一致。ライセンス一覧には、`cargo tree` で得た依存 284 クレートがすべて載っている。
- ライセンス本文のチェックサムをわざと変えると、ビルドスクリプトが失敗の条件にしている警告が出る。
- `release.yml` のタグ確認は `v0.9.3` だけを通し、`v0.9.2`、`v0.9.3-rc.1` などを拒否する。
- 単体テスト 148 件、release の E2E 31 件と更新 E2E 8 件、`fmt`、`clippy` がすべて成功。
- ARCHITECTURE の誤記 2 か所を修正。
- `dist` を作り直した際に、手元にあった旧版の配布物と `dist/winget` が削除された。0.9.0〜0.9.2 は GitHub Releases に公開済み。

## Phase 13 結果

| 項目 | 対応 |
|---|---|
| 13-1 | `HKCU` の App Paths と、`HKLM` / `HKCU` の `StartMenuInternet` を追加で参照。固定の一覧の順は変えず、それ以外は後ろに並べる |
| 13-2 | 収まらないときだけ縦スクロール。フォーカスしたタイルは見える位置まで動く |
| 13-3 | 新しい窓には直前の座標がないため、winit は最初の `WM_MOUSEMOVE` を必ず移動として通知する。最初の座標を基準にし、窓内の座標が変わった場合だけ停止する。クリック、ホイール、キー、URL の編集は直ちに停止する |
| 13-4 | 起動引数と起動先のログを、スキームとホスト名だけにした。ローカルファイルは `(local file)`、不明な引数は `(hidden)` |
| 13-5 | `InstallLocation` が自分のフォルダと一致する場合だけ、`DisplayVersion` と `DisplayName` を更新 |

### 計画との差分

- 13-1: Internet Explorer も候補から外した（Edge に転送されるだけのため）。同じ名前のブラウザが 2 つある場合、2 つ目に ` (2)` を付ける（ルールが名前で参照するため）。
- 13-3: 実装時の 15 回の試行（`SetCursorPos`）は根拠にならない。レビュー時には PC がロックされ、ロック画面がピッカーを覆っていてカーソルが届かなかった。試行時も同じ状態だった可能性がある。修正はウィンドウメッセージを送る E2E（`the_first_mouse_move_does_not_cancel_the_countdown`、修正前は失敗）で確認した。
- 13-4: 更新後の再起動ログから引数を除いた。
- テストを先に書いたのは 13-2、13-3、13-4（失敗を確認してから修正）。13-1 と 13-5 は実装と同時に追加した。

### テスト

- `fmt`、`clippy -D warnings`、`cargo test --workspace`、release の E2E（33 件）は成功。
- release の更新テストは、1 回目に `picker_banner_shows_the_cached_update_and_later_hides_it` が失敗（`timed out waiting for: banner hidden`）。続けて 3 回実行し、すべて 8/8。原因は未確定。比較の基準画像を待ち時間なしで撮るため、描画前に撮った可能性がある。

### 未検証・既知の点

- 13-5 は使い捨てのレジストリキーでのテストだけ。実際のインストールと更新では未確認。
- 13-1 の新しい検出は、初回起動と「再検出」で反映される。
- 13-3 は実際のマウスでの手動確認が必要（Phase 15）。窓を開いた後に窓自体が動くと、静止したカーソルでも移動とみなす。

### レビュー（Opus）

合格。次を確認しました。

- 13-3 を一度差し戻した。winit のソースで、新しい窓の最初の `WM_MOUSEMOVE` が必ず移動として通知されることを確認し、修正後の差分も確認した。実際のマウスでの再現と修正の確認はしていない。
- ログの出力箇所をすべて確認し、URL 全体を出す箇所は残っていない。
- 同じ名前のブラウザが 3 つ以上あるとき、番号が重複する問題を修正（`(2)`、`(3)` と続く）。
- 更新テストの `banner hidden` の失敗はレビュー中にも 1 回再発した。比較の基準画像を最初の描画より前に撮ることがあるテスト側の問題とみて、待ち時間を追加した。その後、このテスト単体で 10 回、更新テスト全体で 2 回、すべて成功。
- 最終結果: 単体テスト 152 件、release の E2E 35 件と更新テスト 8 件、`fmt`、`clippy` が成功。

拡大率の異なるモニタに開くと、表示直後に窓の座標が変わり、静止したカーソルでも停止する可能性がある（Phase 15 で確認）。

## Phase 14 結果

| 項目 | 対応 |
|---|---|
| 14-1 | 設定画面の下部に「エクスポート」「インポート」を追加。形式の検証と適用は `bs-core/src/bundle.rs` |
| 14-2 | `deny.toml` を追加し、CI で `cargo deny check`（0.22.3 に固定）を実行。許可するライセンスは `about.toml` と同じ |
| 14-3 | Dependabot を Cargo と GitHub Actions に設定（週 1 回、エコシステムごとに 1 件。`spikes/` は対象外） |
| 14-4 | 4 種の Action をコミット SHA で固定。`dtolnay/rust-toolchain` には `toolchain: stable` を指定。`ci.yml` の権限を `contents: read` に限定し、Inno Setup の導入版を 6.7.1 に固定 |
| 14-5 | `cargo update` で依存を更新。`ureq` は 3.5 系に固定 |

**インポートの設計**
- 形式は `Format`、`Version`（1）と 5 つの節を持つ JSON。上限は 1 MiB、ブラウザは 100 件、ブラウザの各文字列は 2,048 文字。
- 各節は「読み込んで書き戻すと元の JSON と一致する」場合だけ受け付ける（数値の `1` と `1.0` は同じ）。不足、余分、型違い、既定値への置き換えはすべて拒否する。ほかに ID の空と重複、空の名前とパス、存在しないブラウザを指すルール、制御文字と不可視の文字、不正なプロトコル名、ログのファイル名に含まれる区切り文字を拒否する。
- 確認画面には、全ブラウザの名前、実行ファイル、引数、アイコンのパスを折り返して表示する。同意の前に、ファイルが指すパスには触れない（UNC パスへの接続を避ける）。適用するのは、表示したその内容。
- 適用前の 5 ファイルを `backup-before-import` に保存（1 世代）。書き込みに失敗したら、変わったファイルを元に戻す。
- 引き継がない値: 自動起動、プロトコルの名前と登録、更新の確認日時、スキップした版、再起動待ちの印。このため、取り込みでも、その後の起動でも、ファイル由来のレジストリ登録は起きない。
- エクスポートは保存済みの内容を書き出す（未保存の変更は含めない旨を表示）。取り込めない内容になる場合は、書き出さずに理由を表示する。

**計画との差分**
- 文字列の上限、ブラウザ数の上限、PC 固有の値を引き継がないことは、実装時に決めた。
- `ureq` 3.6 は、`rustls` の暗号実装が `ring` から `aws-lc-rs` に変わる（C のビルドが必要になる）ため、`~3.5.2` に固定した。移行するかは別途判断する。
- `release.yml` に公開の手段は追加していない。

**依存の更新で解消した指摘**: 更新前の `cargo deny check` は、`serde_json` 1.0.154 の脆弱性 3 件（RUSTSEC-2026-0649、0650、0659）で失敗し、`serde` 1.0.229 の取り下げを警告した。更新後は指摘なし。無視する指定はない。公開済みの 0.9.2 は、更新前の依存を含む可能性がある。

**テスト**: `fmt`、`clippy -D warnings`、`cargo deny check` は成功。`cargo test --workspace` は 203 件（bs-core 104、bs-win 25、bs-app 29、E2E 37、更新 E2E 8）。release の E2E 37 件と更新テスト 8 件も成功。そのほかに次を確認した。
- 1 つの設定ファイルを置き換えできない状態にして、途中の失敗で全ファイルが元に戻ること（単体テスト）。
- Slint のライセンスを許可から外すと、`cargo deny check licenses` が失敗すること。
- `scripts/package-release.ps1` が成功し、依存 296 クレートがすべてライセンス一覧に載ること。
- インポートの E2E は、実際のファイル選択ダイアログをウィンドウメッセージで操作する。

**メモリ**（release、`measure-memory.ps1`、空の一時プロファイル（ブラウザは自動検出）。README の表は実設定のコピーで測った値なので、条件が違う。README は変更していない）

| 状態（Private） | 依存の更新前 | 更新後 |
|---|---|---|
| 常駐アイドル | 2.55 MB | 2.31 MB |
| ピッカー表示中 | 7.92 MB | 7.70 MB |
| 設定画面表示中 | 10.44 MB | 10.45 MB |
| ピッカー 100 回開閉後 | 4.15 MB | 4.38 MB |

exe は 15,000,576 バイト（更新後）。

**未検証・既知の点**
- GitHub Actions の CI と `release.yml`、Dependabot の動作（push していない）。
- 実際のマウスとキーボードでの操作、ダークテーマ、日本語と中国語の確認画面の見た目（Phase 15）。
- ファイル選択ダイアログを開くと、Windows のシェル拡張が読み込まれるため、常駐中のメモリが増える可能性がある。エクスポートとインポートの後の値は測っていない。
- 取り込みの書き込み中にプロセスが強制終了した場合は、自動では戻らない（バックアップは残る）。
- バックアップは 1 世代なので、続けて 2 回取り込むと、最初の設定は残らない。
- 開いているピッカーは、取り込み前のブラウザ一覧のまま動作する。

**レビュー（Opus）**: 合格。次を確認しました。
- 取り込みは、全項目の検証と同意が済むまで何も書き込まず、ファイル内のパスにも触れない。取り込み後に「保存」しても、古い設定には戻らない。
- 確認画面を日本語（ダーク）と中国語（ライト）の画像で確認。長い引数は折り返され、12 件の一覧も末尾までスクロールできる。
- 固定した 4 つの Action の SHA は、公式リポジトリの該当する版と一致。依存 296 クレートは、すべてライセンス一覧に載っている。
- 修正 1: 日本語版の Windows で表示言語を中国語にすると、代替フォントに字形がなく、一部の文字が空白になっていた。中国語では Microsoft YaHei UI を使うようにした（メモリは、ピッカー 7.5 MB、設定画面 10.5 MB で変わらず）。
- 修正 2: 取り込みで拒否する不可視の文字に、ソフトハイフンなどを追加。
- 修正 3: 固定した `ureq` 3.5 系を、Dependabot が 3.6 へ上げないように除外。
- 最終結果: 単体テスト 158 件、release の E2E 37 件と更新テスト 8 件、`fmt`、`clippy`、`cargo deny check` が成功。
- 既知の点: 日本語表示では、ブラウザ名やパスに含まれる簡体字の一部が空白になる可能性がある（代替フォントの制約）。
- 手元の `dist` は、レビューの修正より前に作ったもの。RC の作成時に作り直す。

## Phase 15 結果

- **CI**: 初回と 2 回目は、エクスポートの E2E が失敗した。アプリは書き出しに成功していたが、保存先が指定と違った。テストの入力を `WM_SETTEXT` からキー入力のメッセージに変えると成功した。製品コードは変更していない。CI で実際に保存された場所は特定していない。
- **RC**: `1.0.0-rc.1` を 2026-12-24 にプレリリースとして公開。変更後の `release.yml` は初回で成功した。
- **実機の更新**: 0.9.2 から `1.0.0-rc.1` へアプリ内で更新。exe のハッシュは公開版と一致し、「インストールされているアプリ」は 0.9.0 から `1.0.0-rc.1` に変わった（13-5）。設定、既定のブラウザ、自動起動は維持。常駐時のメモリは 5.6 MB（Private）。
- **手動確認**: ユーザーから、一覧がすべて済んだとの報告を受けた（2026-12-24）。カウントダウンの完了、エクスポートとインポートの成功は、ログでも確認した。
- **計画との差分**: 「RC を数日使う」は、ユーザーの判断で短縮し、RC と同じ日に 1.0.0 の公開へ進んだ。
- **既知の点**: 0.9.2 までのログには URL 全体が残る（認証用のパラメータを含むことがある）。14 日より古いものは起動時に削除される。
