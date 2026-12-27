# テーマと設定ファイルの書き方

ふつうは設定ウィンドウとテーマエディタだけで足ります。ファイルを直接書きたい人と、テーマを配布したい人のための説明です。

## 共通の決まり

- 文字コードは UTF-8。長さは 96DPI（拡大率 100%）のときの px で、高 DPI では拡大率に合わせて換算します。
- 色は `#RRGGBB`、不透明度は 0〜100（%）、オンとオフは `1` と `0`。
- `;` で始まる行はコメントです。キーの意味と選べる値は、保存したファイルのコメントに書いてあります。
- 読めない値や知らないキー、自分で書いたコメントは、アプリが保存し直しても残します。
- 直接編集したら、右クリックメニューの「ドックの設定」→「設定を再読み込み」で反映します。

## テーマのフォルダ

テーマはデータのフォルダの `themes\` にある 1 つのフォルダで、フォルダの名前がテーマの名前になります。

```text
themes\
  漫画風\
    theme.ini      テーマの内容
    dock.png       使う画像（名前は自由）
    icons\         テーマのアイコン（無くてもよい）
```

画像は png、jpg、bmp、gif、tif、webp。縦横それぞれ 8192px、全体で 3200 万画素までです。

## theme.ini

一から書くより、テーマエディタの「複製...」で見本テーマを複製して直すほうが簡単です。書いていないキーは初めの値になります。

| 節 | 内容 |
|---|---|
| `[Theme]` | 種類（`Kind=Shape` は色と形、`Image` は画像）、余白 |
| `[Standard]` | 標準スタイル |
| `[Shape]` / `[Image]` | ドックの背景 |
| `[Icon]` | アイコンの影、不透明度、拡大、起動中のインジケーター |
| `[Label]` / `[Separator]` / `[DockHighlight]` | ラベル、区切り、ハイライト |
| `[Folder]` | フォルダアイコン |
| `[FolderList]` / `[FolderBalloon]` / `[FolderPanel]` | フォルダを開いたときの見た目 |
| `[FolderListLabel]` | 縦に展開の名前の見た目。無ければ `[Label]` と同じ |
| `[Icons]` | テーマのアイコン |

### 標準スタイル

テーマが想定する標準の使い方です。本体の設定で「テーマに従う」を選んだ項目に使います。

| キー | 内容 |
|---|---|
| `FolderView=` | `List`（縦に展開）、`Balloon`（吹き出し）、`Grid`（パネル） |
| `ShowLabels=` / `ShowIndicator=` | ラベル、起動中のインジケーター |
| `DockAbove=` | パネルの画面全体の背景の上にドックを出す |
| `Zoom=` / `Highlight=` | カーソルを乗せたら拡大、ハイライト |

使う人が別の形式を選ぶこともあるので、フォルダの見た目は 3 つの形式とも決めておきます。

### 画像を使う背景

- 画像は下のドック用に作ります（上が内側、下が画面側）。`Rotate=1` なら上・左・右のドックでは回して使います。
- `SliceLeft=` などは伸ばさない縁、`OutsideLeft=` などは背景の外へはみ出す部分の幅。どちらも画像の px です。
- `KeepShape=1` なら縁の太さを背景の厚みに合わせて自動で決め、`0` なら `Scale=`（%）で決めます。
- フォルダの背景は `Background=` で `Shape`（図形）、`Slice`（画像を中身に合わせて伸ばす）、`Image`（画像を伸ばさない）を選びます。`Tail=` は吹き出しのしっぽの画像です。
- `Image` のときは `AreaLeft=`・`AreaTop=`・`AreaWidth=`・`AreaHeight=` でアイテムを並べる範囲を、`TitleX=`・`TitleY=` でフォルダ名の位置を、画像の px で決めます。

## テーマのアイコン

テーマのフォルダに `icons\` を作り、`[Icons]` に書くと、アイコンを設定していないアイテムに使います。

```ini
[Icons]
explorer.exe=icons\explorer.png
Recycle=icons\trash-empty.png
RecycleFull=icons\trash-full.png
Settings=icons\gear.png
```

左側にはアイテムの対象のファイル名か対象全体を書きます（ショートカットはリンク先のファイル名でも可）。`Recycle`（空のごみ箱）、`RecycleFull`（いっぱいのごみ箱）、`Settings`（ドックの設定）は特別な名前です。プロパティでアイコンを設定したアイテムでは、そのアイコンが優先されます。

## テーマを配布する

1. テーマのフォルダをそのまま zip にします。1 つの zip に複数のテーマを入れても構いません。
2. 画像やアイコンはすべてテーマのフォルダの中に置きます。テーマエディタで保存すると、選んだ画像は自動でコピーされます。

受け取った人は、右クリックメニューの「テーマ」→「テーマを読み込む...」で zip を選びます。

## rsdock.ini

`[Dock]` に本体の設定、そのあとにアイテムを並べる順に書きます。`[FolderItem]` はすぐ前の `[Folder]` の中身になります。

```ini
[Item]
Title=メモ帳
Path=%WINDIR%\System32\notepad.exe
Args=
WorkDir=
Icon=
Run=Normal
OpenRunning=Default

[Item]
Separator=1

[Folder]
Title=道具

[FolderItem]
Title=電卓
Path=calc.exe
```

| キー | 内容 |
|---|---|
| `Title=` / `Path=` | 名前、対象 |
| `Args=` / `WorkDir=` | 引数、作業フォルダ |
| `Icon=` | 画像ファイルか `ファイル,番号`（exe や dll の中のアイコン）。空なら対象のアイコン |
| `Run=` | `Normal`（通常）、`Maximized`（最大化）、`Minimized`（最小化） |
| `OpenRunning=` | `Default`（本体の設定に従う）、`Always`（前面に出す）、`Never`（新しく起動） |
| `IconScale=` / `IconMargin=` / `IconX=` / `IconY=` | アイコンの調整：拡大率（%）、余白、位置（px） |

`Path=` には、ファイル、フォルダ、ショートカット、URL とプロトコル（`ms-settings:` など）、特殊フォルダ（`shell:Downloads`、`::{CLSID}`）、ストアアプリ（`shell:AppsFolder\` のあとにアプリの ID）を書けます。ファイル名だけを書いたときや書いた場所にファイルが無いときは、PATH や Windows に登録されたアプリから探します。

### 画面に出ない設定

`SkipFullscreenScan=1`（既定）では、全画面のアプリが起動中かどうかを調べません。`0` にすると、ドックにあるアプリなら調べて起動中のインジケーターを出します。
