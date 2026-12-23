# 変更履歴

## [未リリース]

- MIT の `LICENSE` と第三者ライセンス一覧（`THIRD-PARTY-LICENSES.txt`）を、zip とインストーラに同梱。README に「Made with Slint」バッジを追加
- リリースのタグと `Cargo.toml` のバージョンを、`-rc.1` などを含めて完全一致させるように変更
- 文書を現状に合わせて更新（GitHub との通信内容、SmartScreen の警告、ライセンス）
- ドキュメントを整備: README の全面更新、`docs/USER_MANUAL.md`（使い方・設定・URL ルール・トラブルシューティング）、`docs/MIGRATION_FROM_WPF.md`（WPF 版との機能差分・設定の引き継ぎ・共存）、`docs/ARCHITECTURE.md`（構成解説）を追加
- `--help` の使用法の表記を実際の実行ファイル名（`browser-selector.exe`）に修正
- URL を一切変えずにブラウザへ渡すように修正（`%XX` のデコードと 8191 文字での切り捨てをやめた）。20,000 文字（UTF-16 単位）を超える URL は、切らずにエラーを表示。URL ルールは、元の URL とデコードした URL のどちらかに一致すれば適用
- 複数のリンクを同時に開くと一部が無言で失われる問題を修正（ピッカーを出すリンクは、後から届いたものが表示されます）
- ピッカー表示中に変更したブラウザ設定が、起動時に巻き戻る問題を修正
- `.html` / `.htm` のローカルファイルと UNC パスが `https://C:\…` になって開けない問題を修正（`file:` URL に変換）
- カスタムプロトコル `browserselector://<URL>` が `https://browserselector://…` になる問題を修正（プロトコル経由ではローカルファイルは開かない）
- `HTTPS://` のように大文字で始まる URL に `https://` が重ねて付く問題を修正

## [0.9.2]

- 設定の「更新」タブの「今すぐ確認」で、保存前の「プレリリースを含める」の状態が反映されず、プレリリースが見つからなかった問題を修正
- E2E テスト（バージョン表示のメッセージボックス、自動起動の保存）を安定化

## [0.9.1]

- Windows の「既定のアプリ」に「bs-app」と表示される問題を修正（exe の FileDescription / ProductName を設定し、ProgID に `Application\ApplicationName` を登録）
- `SHA256SUMS.txt` の改行を LF に統一
- タグが `0.x.y`（メジャーバージョン 0）の場合も自動でプレリリース扱いに
- 設定保存時、ファイルが一時的にロックされていて置換に失敗した場合は再試行
- ログのローテーション: 起動時に 14 日より古いログファイルを削除
- E2E テスト（ピッカーのバナー）を安定化

## [0.9.0]

BrowserSelector（WPF 版）の Rust 移植版、最初の配布候補です。

- ブラウザ選択ウィンドウ（テーマ、背景効果、タイルスタイル、ホットキー、カウントダウン）、URL ルール、設定画面（日本語 / 英語 / 中国語）
- トレイ常駐、Windows ログイン時の自動起動、ユーザー単位の既定ブラウザ登録（`--register` / `--unregister`）
- 自動更新（GitHub Releases、SHA256SUMS 検証、その場での置換）
- インストーラ（Inno Setup、管理者権限不要、`%LOCALAPPDATA%\Programs\BrowserSelectorRust`）とポータブル zip
- 追加した CLI オプション: `--enable-autostart` / `--disable-autostart`（自動起動の登録・解除）、`--quit`（実行中のインスタンスを終了。インストーラが使用）
