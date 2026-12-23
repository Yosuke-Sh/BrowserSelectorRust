# アーキテクチャ解説

Rust の学習用に、このアプリの作りを説明します。コードの場所はファイル名と関数名で示します。関数名で検索してください。

## 1. 設計の前提

最優先の指標は「常駐アイドル時のメモリ」です。そのため次の方針で作っています（PLAN.md の 3 章）。

- 常駐中はウィンドウを持たない（トレイとパイプの待受だけ）。
- ウィンドウは開くたびに作り、閉じるたびに丸ごと破棄する。
- 破棄のあとでワーキングセットをトリムする。
- 描画はソフトウェアレンダラのみ（GPU / OpenGL のドライバを読み込まない）。
- 非同期ランタイムは使わず、常駐スレッドを最小にする。

## 2. クレートの責務

| クレート | 役割 | Windows 依存 | `unsafe` |
|---|---|---|---|
| `bs-core` | モデル（serde）、URL のパース、URL ルールの照合、CLI の解析、設定の読み書き、多言語、見た目の算出、更新の判定 | なし | なし |
| `bs-win` | Windows API の薄い安全なラッパ（レジストリ、アイコン、起動、単一インスタンス、DWM、モニタ、メモリなど） | あり | **ここだけ** |
| `bs-app` | 実行ファイル。起動フロー、Slint の UI、トレイ、設定画面、更新の配線、E2E テスト | あり | なし（テストの補助コードを除く） |

分ける理由は、`bs-core` だけなら `cargo test -p bs-core` が数秒で終わること、`unsafe` のレビュー対象を 1 か所に絞れること、UI と配線を `bs-app` に閉じ込められることです。依存の向きは `bs-app → bs-win → bs-core`、`bs-app → bs-core` の一方向です。

主なファイルは次のとおりです。

- `bs-core`: `model/`（`url_rule.rs` など）、`rules.rs`、`cli.rs`、`url.rs`、`settings_store.rs`、`settings_edit.rs`、`bundle.rs`（設定のエクスポート / インポートの検証と適用）、`appearance.rs`、`layout.rs`、`i18n.rs`、`update.rs`
- `bs-win`: `registry.rs`（ブラウザ検出）、`icon.rs`、`launch.rs`、`single_instance.rs`、`dwm.rs`、`memory.rs`、`browser_registration.rs`、`autostart.rs`、`protocol.rs`、`window.rs`、`message_box.rs`、`uninstall.rs`
- `bs-app`: `app.rs`（起動フローと状態）、`picker.rs`、`settings/`、`tray.rs`、`update.rs`（HTTP）、`update_ui.rs`（更新の状態機械）、`integration.rs`、`ui/*.slint`

## 3. 起動フロー

入口は `crates/bs-app/src/main.rs` の `app::run()`（`crates/bs-app/src/app.rs`）です。

```
main
 └ run()
    1. 引数解析（cli::parse）
    2. --help / --version / --register など「すぐ終わる」処理   ← Slint も設定も読まない
    3. single_instance::acquire_named(name, on_message)
         ├ Secondary（2つ目）→ 引数をパイプへ送って即終了   ← 高速パス（app.rs）
         └ Primary（1つ目）→ 続行
    4. 設定の取り込み（import_legacy）→ ロガー初期化 → refresh_stale
    5. App を作って thread_local に保存、常駐ならトレイを作る
    6. app.launch(opts)  ← 判定
    7. 何か表示中、または常駐なら Slint のイベントループへ
```

ポイントは次のとおりです。

- **リンクを失わない仕組み**: パイプのスレッドは受信した内容を `INBOX`（`app.rs`）に積んでからイベントループを起こし、UI スレッドが 1 件ずつ取り出します。終了を決めた（`app::quit`）あとは取り出さず、`release` がパイプのスレッドを止めて単一インスタンスの枠を解放してから、残った URL ごとに自分の exe を起動し直します。送る側はパイプを `FlushFileBuffers` し、失敗したら（相手が終了中）枠の取得からやり直します。
- **高速パス**: 2 つ目のプロセスは、Slint や設定ファイルの読み込みより前に、コマンドラインを 1 つ目へ送って終了します。リンクをクリックするたびに起動するプロセスなので、ここを軽くしています。
- **判定は純粋関数**: `decide()`（`app.rs`）が `Help / Version / Settings / Nothing / Direct(id) / Picker{focus, delay}` を返します。I/O を持たないので単体テストできます（`app.rs` 末尾の `tests`）。
- **同じ経路を通る**: 最初の起動も、パイプで転送されてきた起動も、`App::launch`（`app.rs`）を通ります。`launch` は呼ばれるたびに全設定ファイルを読み直します（`app.rs` の `load_all`）。
- **URL は書き換えない**: 受け取った URL は、デコードも切り詰めもせずに渡します（20,000 文字を超える場合はエラー）。変えるのは、スキームのない文字列への `https://` の付加、ローカルパスの `file:` URL への変換、`browserselector://` の接頭辞の除去だけです（`bs-core/src/url.rs`）。ルールの照合だけは、デコードした URL にも行います。
- **利用回数の記録**: 起動に成功したあと `browsers.json` を読み直し、`UseCount` と `LastUsed` だけを更新します（`record_use`）。ピッカー表示中に保存した変更は消えません。
- **設定の取り込み**: 通常の読み込みは、壊れた値や不足を既定値で補います。取り込みは起動するプログラムを決めるため、`bs-core/src/bundle.rs` は、読み込んだ値を書き戻して元の JSON と一致する場合だけ受け付けます。検証がすべて通り、ユーザーが確認画面で同意してから、5 ファイルのバックアップ、書き込み、失敗時の復元を行います。
- **直接起動（`Direct`）の場合**: ウィンドウを作らず、イベントループも回さずに終了します（`app.rs` の `done`）。

## 4. ウィンドウの寿命とメモリ設計

`App`（`app.rs`）は `picker`、`settings`、`tray` を `RefCell<Option<...>>` で持ちます。**`Some` の間だけウィンドウが存在し、`None` にすると drop されて Slint とレンダラの資源が解放されます。**

```
開く:   picker::open(Config)  → ウィンドウ生成 → *app.picker = Some(ui)     picker.rs
閉じる: request_close() → invoke_from_event_loop → App::close_picker（差し替わった後のピッカーは閉じない）        app.rs
          ├ close_picker_window(): take() して hide → drop
          ├ bs_win::memory::trim()   (K32EmptyWorkingSet)                    memory.rs
          └ 常駐でなく、他に窓もなければ quit_event_loop
```

- **なぜ `invoke_from_event_loop` を挟むか**: 閉じる操作はウィンドウ自身のコールバックの中で起きます。その中でウィンドウを drop すると、実行中のコールバックを自分で壊すことになります。そこで「現在のコールバックが終わってから」閉じるよう、イベントループに依頼します。
- **アイコン**: ピッカーが開いている間だけメモリに持ちます（`picker.rs` の `load_icon`）。ウィンドウを drop すれば一緒に消えます。
- **トリム**: ワーキングセットから全ページを落とします（必要なページは後で戻ります）。タスクマネージャ上の見かけの値を下げるのが主目的で、Private の増加（リーク）とは別物です。
- **常駐側の状態**: ピッカー表示中以外は、トレイアイコンとパイプスレッドだけです。
- **計測**: `--debug-mem` で、状態遷移のたびに `bs_win::memory::current()` の値をログに出します（`app.rs` の `log_mem`）。`scripts/measure-memory.ps1` が外から 100 回開閉して確認します。

## 5. スレッド

| スレッド | 役割 | 寿命 |
|---|---|---|
| UI（メイン） | Slint のイベントループ、トレイ、すべてのウィンドウ操作 | プロセス全体 |
| パイプ | 名前付きパイプで他プロセスからの引数を受信（`bs-win/src/single_instance.rs` の `serve`） | Primary が生きている間 |
| 更新（`update-check` / apply） | HTTP とダウンロード（`update_ui.rs` の `start_check` と `apply` で都度 `spawn`） | 1 回の確認 / 適用で終了 |

- スレッド間は**メッセージで受け渡し**ます。他のスレッドは UI の状態に触れず、`slint::invoke_from_event_loop(closure)` で UI スレッドに処理を依頼します（パイプ側は `app.rs` の `on_message`、更新側は `update_ui.rs`）。
- UI スレッドの状態は `thread_local!` の `APP`（`app.rs`）に `Rc<App>` として置きます。`Rc` と `RefCell` は `Send` ではないので、他スレッドからは触れない、という型の制約が安全性を担保しています。`with_app`（`app.rs`）は「UI スレッドで、セットアップ済みなら実行する」ヘルパです。
- 更新で使う HTTP クライアント（`ureq`）は呼び出しごとに作って破棄します。常駐中に TLS の状態やスレッドを持ち続けません。

## 6. `unsafe` の置き場所

`unsafe` は `crates/bs-win/src/` に閉じ込めています。すべてのブロックに `// SAFETY:` コメントが付き、公開 API は安全な関数だけです（`crates/bs-win/src/lib.rs`）。主なものは次のとおりです。

- レジストリ: `reg.rs`（`RegGetValueW` などの薄い包み。キーハンドルを持たない設計で、閉じ忘れが起きない）
- アイコン: `icon.rs`（HICON / HBITMAP / DC は RAII の型で必ず解放）
- Mutex とパイプ: `single_instance.rs`（`File::from_raw_handle` で所有権を `File` に移す）
- DWM、ウィンドウ、モニタ、メモリ、メッセージボックス、ファイル選択ダイアログ

起動は `std::process::Command::raw_arg` なので `unsafe` はありません（`launch.rs`）。なお `bs-app/tests/common/mod.rs` はテスト専用で、Win32 を直接呼ぶ `unsafe` を含みます。

## 7. Slint の UI と Rust の結びつき

- **ビルド**: `crates/bs-app/build.rs` が `ui/app.slint` だけをコンパイルします。`app.slint` が `Picker`、`Tray`、`SettingsWindow` と各 `global` を再エクスポートし、`src/ui.rs` の `slint::include_modules!()` で Rust の型として使えます。
- **プロパティ**: Rust → UI は `ui.set_xxx(...)`、UI → Rust は `callback` です。例えば `picker.slint` の `callback launch(int, bool)` / `callback key(string, bool, bool) -> bool` に、Rust 側で `ui.on_launch(...)`、`ui.on_key(...)` を登録しています（`picker.rs`）。キー入力は `key_action()`（`picker.rs`）という純粋関数で動作に変換するので、UI なしでテストできます。
- **モデル**: タイル一覧は `VecModel`（`picker.rs` の `ui.set_browsers(Rc::new(VecModel::from(items)).into())`）。`.slint` 側は `for` で並べます。
- **`global` による分担**: `Theme`（色と寸法）、`Look`（Rust が算出した見た目の値）、各タブの `XxxData`（`GeneralData` など）。Rust は `ui.global::<...>()` で読み書きします。タブごとに自分の `global` を持たせて、設定の State と 1 対 1 に対応させています。
- **文字列**: `ui/tr.slint` の `global Tr` に `pure callback t(string) -> string` があり、Rust が `bs-core` の `I18n` につなぎます（`settings/mod.rs`）。`.slint` は `Tr.t("Key")` と書くだけです。ロケールのキーが全言語に存在するかは、テストが `.slint` を走査して確認します。
- **ソフトウェアレンダラの制約**: アルファ合成ができないので、半透明の色は `bs-core/src/appearance.rs` の `resolve` で不透明色に変換してから渡します。影も「ずらした不透明な角丸矩形」で表現します。
- **Win32 との橋渡し**: Slint のウィンドウから HWND を取り（`picker.rs` の `native_hwnd`）、`bs_win::dwm::apply` などに渡します。

## 8. テスト戦略

| 層 | 場所 | 内容 | 実行 |
|---|---|---|---|
| 単体（純粋ロジック） | `bs-core/src/**` の `#[cfg(test)]`、`bs-core/tests/fixtures/` | モデルの互換（WPF 版の実 JSON を fixture に）、URL ルール、CLI、設定の編集、更新の判定。一時ディレクトリで I/O もテスト | `cargo test -p bs-core`（数秒） |
| 単体（Win32） | `bs-win/src/**` | レジストリは使い捨ての名前と Drop ガードで後始末。注入できる関数（`detect_with`）でテスト | `cargo test -p bs-win` |
| 単体（アプリ） | `bs-app/src/**` | `decide()`、`key_action()`、`Countdown`、`ipc`、テーマ値 | `cargo test -p bs-app` |
| E2E | `bs-app/tests/e2e.rs`、`tests/common/mod.rs` | **実 exe** を一時 `%APPDATA%` と専用の単一インスタンス名で起動し、`EnumWindows`、`PostMessage`、`PrintWindow` の画素比較、`DwmGetWindowAttribute` で外から確認。メモリの上限も検査 | `cargo test --release -p bs-app --test e2e -- --test-threads=1` |
| 更新 E2E | `bs-app/tests/update.rs` | `TcpListener` の偽 GitHub サーバーで、検出 → 検証 → 置換 → 再起動までを通す | `... --test update -- --test-threads=1` |

- **E2E の安全策**: 起動するプロセスは Drop ガードで必ず kill し、環境変数（`BS_INSTANCE_NAME`、`BS_REG_NAME`、`BS_UPDATE_API`）で名前や接続先を差し替えるので、実際の常駐インスタンスや本物のレジストリ、GitHub には触れません。Win32 の状態に依存するため、画面のあるデスクトップで直列に（`--test-threads=1`）実行します。
- **テストしにくいもの**: 実際のマウス / キーボード、トレイの実クリック、マルチモニタ、実画面での Mica の見た目などです。これらは手動確認リストとして PLAN.md の「現状まとめ」にあります。
- **CI**: `.github/workflows/ci.yml` が `cargo deny check`（脆弱性、ライセンス、取得元。設定は `deny.toml`）、fmt、clippy（`-D warnings`）、`cargo test --workspace`、E2E、更新テストを回します。ライセンスの許可一覧は、`about.toml` とそろえます。GitHub Actions はコミット SHA で固定し、Dependabot が Cargo と Actions の更新を週 1 回まとめて提案します。

## 9. 読む順番の提案

1. `bs-core/src/model/url_rule.rs` と `rules.rs`（小さく、テストが読みやすい）
2. `bs-core/src/cli.rs`、`settings_store.rs`
3. `bs-app/src/app.rs` の `decide()` → `launch()` → `run()`
4. `bs-app/src/picker.rs` の `key_action()` と `open()`、対応する `ui/picker.slint`
5. `bs-win/src/single_instance.rs`（`unsafe` とスレッドの読み物として）
