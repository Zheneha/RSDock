<p align="center">
  <img src="assets/icon.png" width="128" alt="RSDock">
</p>

<h1 align="center">RSDock</h1>

<p align="center">
  <strong>RocketDock の使い心地を再現する、Windows 用の軽量なアプリケーションドック</strong>
</p>

<p align="center">
  Windows 11 · 無料・オープンソース · アカウントや広告なし
</p>

<p align="center">
  <a href="https://github.com/Zheneha/RSDock/releases"><img src="https://img.shields.io/github/v/release/Zheneha/RSDock?style=for-the-badge&label=Download&labelColor=191C1F&color=6C65FF" alt="Download"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-191C1F?style=for-the-badge&labelColor=191C1F&color=6C65FF" alt="License: MIT"></a>
</p>

![RSDock。カーソルを乗せたアイコンが拡大する](docs/images/dock.png)

Rust で書いています。RocketDock とは無関係の、独立したソフトです。RocketDock のプログラムや画像は使っていません。

## できること

- **並べて起動**：アプリ、ファイル、フォルダ、URL、ストアアプリを並べて、クリックで起動する
- **起動中の印**：起動中のアプリにインジケーターを付け、クリックでそのウィンドウを前面に出す
- **フォルダ**：複数のアイコンを 1 つのフォルダにまとめ、3 つの形式（縦に展開、吹き出し、パネル）で開く
- **テーマ**：見た目をテーマで切り替え、テーマエディタで自分のテーマを作る
- **高 DPI と複数モニター**に対応する
- **全画面では自動で隠れる**：ゲームや動画が全画面の間、処理も止める

![フォルダの 3 つの表示形式](docs/images/folder.png)

## ダウンロード

[配布ページ](https://github.com/Zheneha/RSDock/releases)から、どちらかをダウンロードします。

| | ファイル | 入れ方 |
|---|---|---|
| **インストーラー版** | `RSDock-Setup-0.1.0.exe` | 実行して画面のとおりに進める。管理者の権限は要らない。スタートメニューの「RSDock」から起動する |
| **zip 版** | `rsdock-0.1.0.zip` | 好きな場所に展開して、`rsdock.exe` を起動する |

どちらも署名が無いので、初めて実行するときに Windows の警告が出ることがあります。

起動したら、使いたいアプリやファイルを、エクスプローラー、デスクトップ、スタートメニューからドックにドロップします。

設定とテーマは、どちらの版でも `%APPDATA%\RSDock\` に保存します。zip 版で、exe と同じフォルダに保存したいとき（ポータブル）は、起動する前に、exe の隣に空の `rsdock.ini` を置きます。

## 軽さ

| | |
|---|---|
| exe | 約 1.2 MB |
| 待機中の CPU | カーソルが離れている間は、ほとんど使わない |
| メモリ | 待機中に約 5〜14 MB、アイコンを拡大している間に約 12〜20 MB |

メモリはアイコンの数と大きさ、テーマで変わります。

## 動作環境

Windows 11（64 ビット）。Windows 10 は動作未確認です。

## 基本の操作

| 操作 | 動作 |
|---|---|
| クリック | 起動する。起動中なら、そのウィンドウを前面に出す |
| ドラッグ | 並び替える。ドックの外で離すと、ドックから消す |
| アイコンを別のアイコンに重ねて少し待ち、離す | 2 つをフォルダにまとめる |
| エクスプローラーなどからドロップ | アイテムを追加する |
| 右クリック | メニューを開く |
| Ctrl+Alt+R | ドックを隠す／表示する |

設定は、右クリックメニューの「ドックの設定」→「設定を開く...」で変えられます。

RocketDock から移る人へ：RocketDock の「グローバル設定の使用」は「本体の設定に従う」、「開始元」は「作業フォルダ」、「ズーム」は「拡大」と呼んでいます。

## テーマ

9 種の見本テーマが付いています。右クリックメニューの「テーマ」で切り替えます。

![見本テーマ](docs/images/themes.png)

「テーマエディタ...」では、プレビューを見ながら色、形、画像、文字を変えて、自分のテーマを作れます。

![テーマエディタ](docs/images/theme-editor.png)

## 消し方

先に、右クリックメニューの「終了」で RSDock を終了します。

- **インストーラー版**：Windows の「設定」→「アプリ」→「インストールされているアプリ」で RSDock をアンインストールします。
- **zip 版**：「Windows の起動時に起動する」（設定の「一般」）をオンにしていたら、終了する前にオフにします。そのあと、展開したフォルダを消します。

どちらの版でも、設定とテーマは残ります。要らなければ、`%APPDATA%\RSDock\` を消します。

## 詳しい説明

| | |
|---|---|
| [使い方](docs/manual.md) | 設定、フォルダ、テーマエディタ |
| [テーマと設定ファイルの書き方](docs/theme-format.md) | `theme.ini` と `rsdock.ini`、テーマの配布 |
| [RocketDock との違い](docs/rocketdock-diff.md) | 再現できているもの、意図的に違うもの |
| [開発者向け](docs/development.md) | ビルドの仕方、ソースの構成 |

## ライセンス

[MIT](LICENSE) です。exe に入っている部品のライセンスは、配布物の `licenses.html` にまとめています。
