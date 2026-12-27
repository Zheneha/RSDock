# 開発者向け

## ビルドに要るもの

- Windows（64 ビット）
- Rust の `stable-x86_64-pc-windows-gnu`。Visual Studio は要りません
- `build.ps1` を使うなら、PowerShell 7、Node.js、`rustup component add rust-src`（ライセンスの文書の確認に使う）

## ビルド

試すだけなら、cargo で足ります。

```powershell
cargo build --release
cargo test
```

gnu のリンカーは、日本語を含むパスに出力できません。リポジトリを日本語を含む場所に置いたときは、環境変数 `CARGO_TARGET_DIR` で、英数字だけのパスを指定します。

配布用のフォルダは `build.ps1` で作ります。

```powershell
.\build.ps1        # release\rsdock\ を作り直す
.\build.ps1 -Test  # テストもする
```

ビルドの出力先は `target\` で、`CARGO_TARGET_DIR` があればそちらに出します。出力先のパスに日本語などが含まれるときは、ビルドせずに止まります。

cargo だけでビルドした exe には、その PC のフォルダのパスが残ります。配布するものは、パスを取り除く `build.ps1` で作ります。

配布用のフォルダには `rsdock.ini` を入れません。入れるとポータブルになり、そのフォルダに設定を書くようになるためです。

## 配布物を作る

`build.ps1` のあとに、インストーラーと zip を作ります。バージョンは `Cargo.toml` の `version` で決まります。

- **インストーラー**：[Inno Setup 7](https://jrsoftware.org/isinfo.php) で `installer.iss` をコンパイルすると、`release\RSDock-Setup-<バージョン>.exe` ができます。
- **zip**：`release\rsdock\` の中身を `release\rsdock-<バージョン>.zip` にまとめます。

```powershell
[IO.Compression.ZipFile]::CreateFromDirectory("$PWD\release\rsdock", "$PWD\release\rsdock-0.1.0.zip")
```

## ライセンスの文書

`licenses.html` は、RSDock と、exe に入っている部品のライセンスをまとめたものです。手では直しません。依存や Rust の版を変えたら、作り直します。

```powershell
node tools/make-licenses.mjs
```

今の依存と合っていないときは、`build.ps1` が止まります。

## 起動のオプション

| オプション | 動作 |
|---|---|
| `--settings` | 設定ウィンドウを開く |
| `--theme-editor` | テーマエディタを開く |

次は検証用です（`src/debug.rs`）。設定ファイルは書き換えません。

| オプション | 動作 |
|---|---|
| `--preview <番号>` | その番号のアイコンにカーソルがあるものとして表示する |
| `--open-folder <番号>` | その番号のフォルダを開く |
| `--settings-page <番号>` | 設定ウィンドウのページを開く（0 = 一般 〜 5 = 情報） |
| `--theme-part <番号>` | テーマエディタのページを開く（0 = テーマ 〜 12 = 画面全体の背景。ナビの順） |
| `--folder-view <番号>` | テーマエディタで編集する形式（0 = 縦に展開、1 = 吹き出し、2 = パネル） |
| `--props <番号>` | その番号のアイテムのプロパティを開く |
| `--menu-at <x> <y>` | 少し待ってから、その点で右クリックしたものとしてメニューを開く |
| `--drop-gap <番号>` | 外からドラッグしているときの空きを、その番号に置いたままにする |
| `--color-picker` | 色の選択だけを開く |
| `--dialog` | 確認と入力のダイアログを開く |
| `--sweep` | カーソルがドックの上を往復しているものとして動かし、コマの間隔と処理時間をログに書く |
| `--dump-layout` | 拡大していないときの、各アイコンの中心をログに書く |
| `--scan-report` | 起動中のアプリを調べるときに、問い合わせたプロセスをログに書く |
| `--mem-report` | 持っている画像の量をログに書く |

環境変数も使えます。

- `RSDOCK_DATA`：データのフォルダを指定する
- `RSDOCK_UI`：`light` か `dark` で、設定ウィンドウなどの配色を固定する

## ソースの構成

| ファイル | 役割 |
|---|---|
| `src/main.rs` | 起動、二重起動の確認 |
| `src/datadir.rs`、`src/log.rs` | データのフォルダを決める、ログ |
| `src/config.rs`、`src/theme.rs` | 設定とテーマの読み書き、既定値、範囲の補正 |
| `src/inikeep.rs` | ini の読めなかった内容を残す部品 |
| `src/layout.rs`、`src/motion.rs` | 配置と拡大の計算、アニメーションの時間計算（Win32 を呼ばない） |
| `src/dock/` | ドック。`mod.rs`（状態、設定の反映、メニュー）、`items.rs`（マウスの操作、アイテムの追加と削除）、`folders.rs`（起動中のアプリ、フォルダ）、`paint.rs`（描画、テーマエディタの見本） |
| `src/folder.rs` | 開いたフォルダ |
| `src/settings/` | 設定ウィンドウとテーマエディタ。`rows.rs`（ページの中身）、`values.rs`（値の読み書き）、`apply.rs`（操作の反映）、`draw.rs`（描画）、`editor.rs`（テーマエディタの操作）、`numeric.rs`（数値の入力）、`pattern.rs`（プレビューの模様）、`mod.rs`（ウィンドウと状態） |
| `src/props.rs`、`src/colorpick.rs`、`src/eyedrop.rs` | プロパティ、色の選択、スポイト |
| `src/menu.rs`、`src/input.rs`、`src/dialogs.rs`、`src/tray.rs` | 右クリックメニュー、確認と入力のダイアログ、ファイルを選ぶダイアログ、タスクトレイ |
| `src/ui.rs`、`src/words.rs` | 自前の画面の部品と配色、2 か所以上の画面に出る言葉 |
| `src/render.rs`、`src/frame.rs` | 描画、モニターの更新に合わせたコマの進行 |
| `src/icons.rs`、`src/shellitem.rs`、`src/launch.rs` | アイコンの取得、シェルアイテムの扱い、起動 |
| `src/running.rs`、`src/system.rs`、`src/sysint.rs` | 起動中のアプリと全画面の検出、モニターと DPI、自動起動・ホットキー・ごみ箱 |
| `src/debug.rs`、`src/fuzz.rs` | 検証用のオプション、壊れた設定を読ませるテスト |
| `themes/` | 見本テーマ。`標準` は exe にも入る |
| `assets/` | アプリのアイコンなど。`build.rs` が exe に入れる |

## 仕組み

- **描画**：レイヤードウィンドウに、Direct2D のソフトウェア描画で描きます。透明な部分のクリックは、下のウィンドウへ抜けます。
- **拡大**：アイコンだけを並べた長さの上で拡大率を積分して、各アイコンの大きさと位置を決めます。拡大の範囲が両端にかからない間は、伸びの合計が一定なので、カーソルを動かしても背景の両端は動きません。
- **アニメーション**：モニターの更新（DWM の合成）に合わせて、1 コマずつ描きます。動きが無くなると止まります。
- **メモリ**：カーソルが離れると、描画の作業領域と画像を手放します（`Dock::trim`）。

## 変更するとき

- 2 か所以上の画面に出る言葉は、`src/words.rs` に置きます。
- ini に書くコメントを変えたら、前の文を `generated_comments()`（`config.rs`、`theme.rs`）に足します。足さないと、使う人のコメントとして二重に残ります。
- `theme.ini` のキーやコメントを変えたら、`cargo test rewrite_sample_themes -- --ignored` で見本テーマを今の書き方にそろえてから、もう一度ビルドします。
