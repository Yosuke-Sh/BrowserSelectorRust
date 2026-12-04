# BrowserSelector (Rust版)

URLを開くブラウザを選ぶ Windows 用ツールの Rust 移植版です。計画と進捗は `PLAN.md` を参照してください。

## 使い方

- **通常起動**: `browser-selector.exe` を実行するとブラウザ選択ウィンドウが開きます。
- **URL を指定して起動**: `browser-selector.exe https://example.com` で、そのURLを開くブラウザを選べます。URLルールに一致すれば選択なしで直接開きます。
- **トレイ常駐で起動**: `browser-selector.exe --tray`（短縮形 `-t`）。ウィンドウは出さず、通知領域（トレイ）に常駐します。トレイアイコンをクリックすると選択ウィンドウが開きます。URL を付けた場合はそのURLでウィンドウを開きます。
- **設定画面**: `browser-selector.exe --settings`、トレイメニューの「設定」、選択ウィンドウ右下の歯車、または選択ウィンドウで `Ctrl+,`。
- **常に常駐させる**: 設定画面の「一般」で「システムトレイに常駐する」をオンにします（次回起動から有効）。
- **Windows ログイン時に起動**: 設定画面の「一般」で「Windowsログイン時に起動」をオンにして保存します（`HKCU\...\Run` に `"<exe>" --tray` を登録。状態はレジストリが正です）。
- **既定のブラウザとして登録**: 設定画面の「一般」の「既定のブラウザとして登録」（管理者権限は不要、HKCU のみ）または `browser-selector.exe --register`（解除は `--unregister` / 「登録解除」）。その後「既定のブラウザに設定」で開く Windows の「既定のアプリ」から BrowserSelectorRust を選びます。exe を移動した場合は次回起動時に登録パスを自動で更新します。
- **その他のオプション**: `-d <秒>`（自動起動までの秒数）、`-b <GUID>`（ブラウザ指定）、`--silent`、`-h`（ヘルプ）、`-v`（バージョン）。
- **設定の場所**: `%APPDATA%\BrowserSelectorRust\`（`appsettings.json`、`browsers.json`、`urlrules.json`、`visualsettings.json`、`logs\`）。
- `ShowTitleBar` が `true`（既定）なら通常のタイトルバー付き、`false` ならタイトルバーなし（背景をドラッグして移動）になります。

## インストール

- **インストーラ**: GitHub Releases の `BrowserSelectorRust-Setup-<バージョン>.exe` を実行します。管理者権限は不要で、`%LOCALAPPDATA%\Programs\BrowserSelectorRust` に入ります（アプリ内の自動更新がそのまま使えます）。タスクで「既定のブラウザ候補として登録」「Windows 起動時に自動起動」を選べます。上書きインストールで更新でき、アンインストール時に設定を削除するか確認します（サイレント時は残します）。
- **ポータブル版**: `browser-selector-<バージョン>-x64.zip` を展開して `browser-selector.exe` を実行します。
- **winget**: 公開後に `winget install YosukeSh.BrowserSelectorRust` を予定しています（マニフェストは `packaging/winget/`、`scripts/update-winget-manifest.ps1` で生成）。

配布物の作成: `scripts/package-release.ps1`（`dist/` に zip・インストーラ・`SHA256SUMS.txt`。Inno Setup 6 が必要: `winget install JRSoftware.InnoSetup`）。

## ビルド

`cargo build --release -p bs-app`（Visual Studio Build Tools の C++ が必要）。出力は `target\release\browser-selector.exe` です。

## テスト

- 単体テスト: `cargo test --workspace`
- E2E テスト（実際の exe を起動してウィンドウを Win32 で確認）: `cargo test --release -p bs-app --test e2e -- --test-threads=1`
  - 画面のあるデスクトップ上で実行してください。テスト中は一時フォルダの設定を使い、ブラウザの起動や実際のレジストリ登録は行いません（登録系のテストは使い捨ての名前を使い、終了時に必ず削除します）。
  - 実行中はキー入力やウィンドウが一時的に出ます。メモリのテストは release ビルドのときだけ実行されます。
