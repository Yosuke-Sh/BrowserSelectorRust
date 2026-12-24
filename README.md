# BrowserSelector (Rust版)

URL を開くブラウザを、そのつど選べる Windows 用ツールです。WPF 版 [BrowserSelector](https://github.com/Yosuke-Sh/BrowserSelector) を、Rust の学習と「常駐時のメモリ使用量の最小化」を目的に移植しました。最新版は [Releases](https://github.com/Yosuke-Sh/BrowserSelectorRust/releases) を参照してください（1.0 より前の版は、プレリリースとして公開しています）。

[<img src="https://raw.githubusercontent.com/slint-ui/slint/master/logo/MadeWithSlint-logo-whitebg.png" alt="Made with Slint" height="48">](https://slint.dev)

画面の描画には [Slint](https://slint.dev) を、Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0 のもとで使用しています。

## 特徴

- **ブラウザ選択ウィンドウ**: インストール済みブラウザ（Chrome / Edge / Firefox / Brave など）をタイルで表示し、クリック・矢印キー・ホットキーで起動します。
- **URL ルール**: 「このドメインは必ずこのブラウザ」を優先度つきで登録でき、一致すれば選択なしで直接開きます。
- **トレイ常駐**: 通知領域に常駐し、必要なときだけウィンドウを作ります。閉じるとウィンドウを完全に破棄してメモリを返します。
- **見た目**: ライト / ダーク / システム追従、Mica / Acrylic / MicaAlt、グラデーション、タイルの立体表現など。
- **既定のブラウザ候補として登録**: 管理者権限なし（HKCU のみ）で登録でき、Windows の「既定のアプリ」から選べます。
- **自動更新**: GitHub Releases を確認し、SHA256 を検証してその場で置き換えます。
- **多言語**: 日本語 / 英語 / 中国語（簡体字）。
- **設定のエクスポート / インポート**: 設定を 1 つのファイルにまとめて移行できます。取り込む前に、起動するプログラムと引数を確認できます。
- **WPF 版の設定を引き継ぎ**: 初回起動時に WPF 版の設定をコピーして取り込みます（元ファイルは変更しません）。

## スクリーンショット

準備中です（`docs/images/` に置く予定です）。

## インストール

ダウンロードは [Releases](https://github.com/Yosuke-Sh/BrowserSelectorRust/releases) からです。

**SmartScreen の警告**: このアプリはコード署名をしていないため、ダウンロードしたインストーラや exe を実行すると「Windows によって PC が保護されました」と表示されることがあります。入手元が上記の Releases であることを確認し（同じ場所の `SHA256SUMS.txt` でハッシュも照合できます）、「詳細情報」→「実行」を選んでください。

- **インストーラ**: GitHub Releases の `BrowserSelectorRust-Setup-<バージョン>.exe` を実行します。管理者権限は不要で、`%LOCALAPPDATA%\Programs\BrowserSelectorRust` に入ります。タスクとして「既定のブラウザ候補として登録」「Windows 起動時に自動起動」を選べます。上書きインストールで更新でき、アンインストール時は設定を削除するか確認します。
- **ポータブル版**: `browser-selector-<バージョン>-x64.zip` を展開して `browser-selector.exe` を実行します。
- **winget**: 公開後に `winget install YosukeSh.BrowserSelectorRust` を予定しています（現時点では未提出）。

## 使い方

```
browser-selector.exe [オプション] [URL]
```

| オプション | 説明 |
|---|---|
| `-d, --delay <秒>` | 既定ブラウザへ自動起動するまでの秒数（0 で無効） |
| `-b, --browser <GUID>` | 起動時に選択するブラウザを GUID で指定（URL があれば直接起動） |
| `--silent` | UI を表示せず既定ブラウザへ直接遷移 |
| `--auto-launch` | 遅延 0 を設定（WPF 版と同じ挙動。即時起動ではありません） |
| `-t, --tray` | トレイ常駐で起動（URL がなければウィンドウは出さない） |
| `--settings` | 設定画面だけを開く |
| `--register` / `--unregister` | 既定のブラウザ候補として現在のユーザーに登録 / 解除 |
| `--enable-autostart` / `--disable-autostart` | Windows 起動時の自動起動（`--tray`）を登録 / 解除 |
| `--quit` | 実行中のインスタンスを終了（インストーラが使用） |
| `--test-mode` | テストモードで起動 |
| `-h, --help` | ヘルプを表示 |
| `-v, --version` | バージョンを表示 |

この表は `bs-core` の `HELP_TEXT`（`crates/bs-core/src/cli.rs`）に基づいています。ほかに診断用の `--debug-mem`（メモリ使用量をログに出力）があります。詳しい操作は [docs/USER_MANUAL.md](docs/USER_MANUAL.md) を参照してください。

## 設定の場所

`%APPDATA%\BrowserSelectorRust\` に `appsettings.json`、`browsers.json`、`urlrules.json`、`visualsettings.json`、`logsettings.json`、`logs\` が保存されます。WPF 版（`%APPDATA%\BrowserSelector\`）とは別のフォルダなので、並行して使えます。

## メモリ使用量

release ビルド、Windows 11、表示スケール 150% の1台構成での実測です。「Private」はプロセスの `PrivateUsage`（`GetProcessMemoryInfo`）、「PrivateWS」はタスクマネージャ相当の `WorkingSetPrivate`（`Win32_PerfFormattedData_PerfProc_Process`）です。`scripts/measure-memory.ps1` で、実設定のコピーを使い 100 回（設定画面は 20 回）開閉して測っています。

| 状態 | Private | PrivateWS | 参考: WPF 版（目標策定時の目安） |
|---|---|---|---|
| 常駐アイドル（トレイのみ） | 約 2.4 MB | 約 0.7 MB | 60〜100 MB |
| ピッカー表示中 | 約 4.6 MB | 約 3.5 MB | 同上 |
| 設定画面表示中 | 約 10.2 MB | 約 9.0 MB | 同上 |
| ピッカー閉鎖後（100 回開閉後） | 約 3.9 MB | 約 0.8 MB | 同上 |

WPF 版の値は PLAN.md の目標策定時の目安であり、同じ条件で再測定したものではありません。

## ソースからビルド

1. [rustup](https://rustup.rs/) をインストールします（`rust-toolchain.toml` により stable が選ばれます）。
2. Visual Studio Build Tools（またはVisual Studio）で「C++ によるデスクトップ開発」の MSVC x64 ツールを入れます。
3. 次を実行します。

```powershell
cargo build --release -p bs-app
```

出力は `target\release\browser-selector.exe` です。配布物（zip、インストーラ、`SHA256SUMS.txt`）は `scripts/package-release.ps1` で `dist/` に作ります。次の 2 つが必要です。

- Inno Setup 6: `winget install JRSoftware.InnoSetup`
- cargo-about（第三者ライセンス一覧の生成）: `cargo install cargo-about --locked --version 0.9.3 --features cli`

## テスト

```powershell
cargo test --workspace                                              # 単体テスト
cargo test --release -p bs-app --test e2e -- --test-threads=1       # E2E（実 exe を起動して Win32 で確認）
cargo test --release -p bs-app --test update -- --test-threads=1    # 更新（偽サーバーを使うE2E）
```

E2E は画面のあるデスクトップで実行してください。テストは一時フォルダの設定を使い、実際のブラウザの起動や本物のレジストリ登録は行いません（登録系は使い捨ての名前を使い、終了時に必ず削除します）。実行中はウィンドウが一時的に表示されます。CI と同じ確認は `cargo deny check`（`cargo install cargo-deny --locked`）、`cargo fmt --all --check` と `cargo clippy --workspace --all-targets -- -D warnings` です。

## プロジェクト構成

| クレート | 役割 |
|---|---|
| `crates/bs-core` | 純粋なロジック（モデル、URL ルール、CLI、設定の読み書き、多言語、更新判定）。Windows 非依存で、テストが数秒で終わります |
| `crates/bs-win` | Windows API のラッパー。`unsafe` はここだけに閉じ込めています |
| `crates/bs-app` | 実行ファイル。Slint の UI（`ui/`）と、起動フロー・トレイ・設定画面・更新の配線 |

そのほか `assets/`（アイコン・ロケール）、`installer/`（Inno Setup）、`packaging/winget/`、`scripts/`、`spikes/`（Phase 0 の技術検証）があります。設計の詳細は [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)、計画と各フェーズの記録は [PLAN.md](PLAN.md) を参照してください。

## WPF 版との違い

移植した機能、変更した機能、移植していない機能の一覧は [docs/MIGRATION_FROM_WPF.md](docs/MIGRATION_FROM_WPF.md) にまとめています。主な違いは、保存先とレジストリ名が別（共存可能）であること、URL ルールのワイルドカードを一般的な glob に直したこと、描画がソフトウェアレンダラのため半透明の表現に制約があることです。

## ライセンス

このアプリは [MIT ライセンス](LICENSE) です。

使用しているライブラリのライセンスは、zip とインストーラに含まれる `THIRD-PARTY-LICENSES.txt` にまとめています（`cargo-about` で生成。設定は `about.toml`）。Slint は Slint Royalty-free Desktop, Mobile, and Web Applications License 2.0 のもとで使用しています。
