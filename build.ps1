# RSDock のリリースビルド。
#
# 出力先（どちらもリポジトリの中）:
#   target\          ビルド出力。環境変数 CARGO_TARGET_DIR があればそれを使う
#   release\rsdock\  配布に必要なファイル（exe、licenses.html、見本テーマ、空の icons）。
#                    ビルドのたびに作り直す。ini を含まないので、ここで起動すると
#                    設定・ログ・テーマは %APPDATA%\RSDock\ に置かれ、このフォルダには何も書かない
#
# gnu ツールチェーンのリンカー（mingw の ld）は、日本語を含むパスに出力できない。
# リポジトリを日本語を含む場所に置いたときは、CARGO_TARGET_DIR で英数字だけのパスを指定する。
param([switch]$Test)

$ErrorActionPreference = 'Stop'
$root = $PSScriptRoot
$target = if ($env:CARGO_TARGET_DIR) { $env:CARGO_TARGET_DIR } else { Join-Path $root 'target' }
if ($target -match '[^\x00-\x7F]') {
    throw "ビルド出力先に日本語などが含まれています。CARGO_TARGET_DIR で英数字だけのパスを指定してください: $target"
}
$cargo = Join-Path $env:USERPROFILE '.cargo\bin\cargo.exe'
if (-not (Test-Path $cargo)) { $cargo = 'cargo' }
# exe と配布用のフォルダの名前は、Cargo.toml の name から取る
$name = [regex]::Match((Get-Content (Join-Path $root 'Cargo.toml') -Raw -Encoding utf8), '(?m)^name\s*=\s*"([A-Za-z0-9_-]+)"').Groups[1].Value
if (-not $name) { throw 'Cargo.toml から名前を読めませんでした' }
$env:CARGO_TARGET_DIR = $target

# exe に、ビルドした PC のパス（ユーザー名を含む）を残さない。cargo と rustup の場所を短い名前に置き換える
$cargoHome = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustupHome = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$cargoHome=cargo"
    "--remap-path-prefix=$rustupHome=rustup"
    "--remap-path-prefix=$root=rsdock"
) -join [char]0x1f

# ライセンスの文書が、今の依存と合っているか確かめる（合っていなければ、古い表記のまま配布しないように止まる）
& node (Join-Path $root 'tools\make-licenses.mjs') --check
if ($LASTEXITCODE -ne 0) { throw "licenses.html の確認に失敗しました（Node.js が要ります）" }

if ($Test) {
    & $cargo test --release --manifest-path (Join-Path $root 'Cargo.toml')
    if ($LASTEXITCODE -ne 0) { throw "テストに失敗しました" }
}
& $cargo build --release --manifest-path (Join-Path $root 'Cargo.toml')
if ($LASTEXITCODE -ne 0) { throw "ビルドに失敗しました" }
$exe = Join-Path $target "release\$name.exe"
if ([System.Text.Encoding]::Latin1.GetString([System.IO.File]::ReadAllBytes($exe)).Contains($env:USERPROFILE)) {
    throw "exe にこの PC のパスが残っています: $exe"
}

# 配布用のフォルダを作り直す（ビルドで作るものだけが入るフォルダ。設定やログは置かない。
# rsdock.ini を置かないこと: 置くとポータブルになり、起動したときにこのフォルダへ設定とログを書く）
$releaseRoot = [System.IO.Path]::GetFullPath((Join-Path $root 'release'))
$release = [System.IO.Path]::GetFullPath((Join-Path $releaseRoot $name))
$stage = "$release.new"
# 消す前に、消す場所が想定どおりか確かめる（リポジトリの中の release\rsdock だけを消す）
if ((Split-Path $release -Parent) -ne $releaseRoot -or (Split-Path $release -Leaf) -ne $name -or -not $releaseRoot.StartsWith([System.IO.Path]::GetFullPath($root) + '\')) {
    throw "配布用のフォルダの場所が想定と違うので、消しません: $release"
}
$runningRelease = Get-CimInstance Win32_Process -Filter "Name='$name.exe'" | Where-Object { $_.ExecutablePath -eq (Join-Path $release "$name.exe") }
if ($runningRelease) { throw "配布用のフォルダの exe が起動中です。終了してから実行してください: $release" }
# いったん別のフォルダに作り、できあがってから入れ替える（途中で失敗しても、前の配布用のフォルダは残る）
if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
try {
    New-Item -ItemType Directory -Force $stage | Out-Null
    Copy-Item $exe $stage -Force
    # RSDock と、exe に入っている部品のライセンス（配布するときに要る。「情報」ページのリンクもこのファイルを開く）
    Copy-Item (Join-Path $root 'licenses.html') $stage -Force
    Copy-Item (Join-Path $root 'themes') (Join-Path $stage 'themes') -Recurse -Force
    # アイコンの画像を置くフォルダ（プロパティの画像の一覧の既定の場所）
    New-Item -ItemType Directory -Force (Join-Path $stage 'icons') | Out-Null
} catch {
    if (Test-Path $stage) { Remove-Item $stage -Recurse -Force }
    throw
}
if (Test-Path $release) { Remove-Item $release -Recurse -Force }
Rename-Item $stage (Split-Path $release -Leaf)
Write-Host "配布用: $release"
