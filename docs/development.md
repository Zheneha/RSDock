# 開発者向け

## ビルドに要るもの

- Windows（64 ビット）
- Rust の `stable-x86_64-pc-windows-gnu`。Visual Studio は要りません
- `build.ps1` を使うなら、PowerShell 7、Node.js、`rustup component add rust-src`（ライセンスの文書の確認に使う）

## ビルド

試すだけなら cargo で足ります。

```powershell
cargo build --release
cargo test
```

gnu のリンカーは日本語を含むパスに出力できません。リポジトリを日本語を含む場所に置いたときは、環境変数 `CARGO_TARGET_DIR` で英数字だけのパスを指定します。

配布用のフォルダは `build.ps1` で作ります。

```powershell
.\build.ps1        # release\rsdock\ を作り直す
.\build.ps1 -Test  # テストもする
```

出力先は `target\` で、`CARGO_TARGET_DIR` があればそちらに出します。出力先のパスに日本語などが含まれるときは、ビルドせずに止まります。cargo だけでビルドした exe にはその PC のフォルダのパスが残るので、配布するものはパスを取り除く `build.ps1` で作ります。配布用のフォルダには `rsdock.ini` を入れません（入れるとポータブルになり、そのフォルダに設定を書くため）。

## 配布物を作る

`build.ps1` のあとに、インストーラーと zip を作ります。バージョンは `Cargo.toml` の `version` で決まります。

- **インストーラー**：[Inno Setup 7](https://jrsoftware.org/isinfo.php) で `installer.iss` をコンパイルすると、`release\RSDock-Setup-<バージョン>.exe` ができます。
- **zip**：`release\rsdock\` の中身を `release\rsdock-<バージョン>.zip` にまとめます。
- **ハッシュ**：2 つのファイルの SHA-256 を `release\SHA256SUMS.txt` に書きます。

## ライセンスの文書

`licenses.html` は RSDock と exe に入っている部品のライセンスをまとめたものです。手では直しません。依存や Rust の版を変えたら作り直します。

```powershell
node tools/make-licenses.mjs
```

今の依存と合っていないときは `build.ps1` が止まります。

## 起動のオプション

| オプション | 動作 |
|---|---|
| `--settings` | 設定ウィンドウを開く |
| `--theme-editor` | テーマエディタを開く |

検証用のオプション（`--preview`、`--open-folder` など）は `src/debug.rs` にあります。環境変数は `RSDOCK_DATA`（データのフォルダを指定）と `RSDOCK_UI`（`light` か `dark` で配色を固定）が使えます。

## ソースの構成

| ファイル | 役割 |
|---|---|
| `src/main.rs` | 起動、二重起動の確認 |
| `src/datadir.rs`、`src/log.rs` | データのフォルダ、ログ |
| `src/config.rs`、`src/theme.rs`、`src/inikeep.rs` | 設定とテーマの読み書き、ini の読めなかった内容を残す |
| `src/layout.rs`、`src/motion.rs` | 配置と拡大の計算、アニメーションの時間計算 |
| `src/dock/` | ドック本体（状態、アイテム、フォルダ、描画） |
| `src/folder.rs` | 開いたフォルダ |
| `src/settings/` | 設定ウィンドウとテーマエディタ |
| `src/props.rs`、`src/colorpick.rs`、`src/eyedrop.rs` | プロパティ、色の選択、スポイト |
| `src/menu.rs`、`src/input.rs`、`src/dialogs.rs`、`src/tray.rs` | メニュー、ダイアログ、タスクトレイ |
| `src/ui.rs`、`src/guides.rs`、`src/words.rs` | 画面の部品と配色、画像の上の線（切り取り・余白・縁）、2 か所以上の画面に出る言葉 |
| `src/render.rs`、`src/frame.rs` | 描画、モニターの更新に合わせたコマの進行 |
| `src/icons.rs`、`src/shellitem.rs`、`src/launch.rs` | アイコンの取得、シェルアイテム、起動 |
| `src/running.rs`、`src/system.rs`、`src/sysint.rs` | 起動中のアプリと全画面の検出、モニターと DPI、自動起動・ホットキー・ごみ箱 |
| `src/debug.rs`、`src/fuzz.rs` | 検証用のオプション、壊れた設定を読ませるテスト |
| `themes/` | 見本テーマ。`標準` は exe にも入る |
| `assets/` | アプリのアイコンなど。`build.rs` が exe に入れる |

## 仕組み

- **描画**：レイヤードウィンドウに Direct2D のソフトウェア描画で描きます。透明な部分のクリックは下のウィンドウへ抜けます。
- **拡大**：アイコンだけを並べた長さの上で拡大率を積分して、各アイコンの大きさと位置を決めます。拡大の範囲が両端にかからない間は伸びの合計が一定なので、カーソルを動かしても背景の両端は動きません。
- **アニメーション**：モニターの更新（DWM の合成）に合わせて 1 コマずつ描きます。動きが無くなると止まります。
- **メモリ**：カーソルが離れると描画の作業領域と画像を手放します。

## 変更するとき

- 2 か所以上の画面に出る言葉は `src/words.rs` に置きます。
- ini に書くコメントを変えたら、前の文を `generated_comments()`（`config.rs`、`theme.rs`）に足します。足さないと、使う人のコメントとして二重に残ります。
- `theme.ini` のキーやコメントを変えたら、`cargo test rewrite_sample_themes -- --ignored` で見本テーマを今の書き方にそろえてから、もう一度ビルドします。
