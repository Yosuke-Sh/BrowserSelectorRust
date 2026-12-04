# 変更履歴

## [0.9.0]

BrowserSelector（WPF 版）の Rust 移植版、最初の配布候補です。

- ブラウザ選択ウィンドウ（テーマ、背景効果、タイルスタイル、ホットキー、カウントダウン）、URL ルール、設定画面（日本語 / 英語 / 中国語）
- トレイ常駐、Windows ログイン時の自動起動、ユーザー単位の既定ブラウザ登録（`--register` / `--unregister`）
- 自動更新（GitHub Releases、SHA256SUMS 検証、その場での置換）
- インストーラ（Inno Setup、管理者権限不要、`%LOCALAPPDATA%\Programs\BrowserSelectorRust`）とポータブル zip
- 追加した CLI オプション: `--enable-autostart` / `--disable-autostart`（自動起動の登録・解除）、`--quit`（実行中のインスタンスを終了。インストーラが使用）
