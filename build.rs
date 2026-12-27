//! アプリケーションマニフェスト（Per-Monitor V2 DPI 対応、Common Controls v6。`assets/app.manifest`）と、アイコン・
//! バージョン情報を、外部ツールなしで exe に埋め込む。アプリの名前は Cargo.toml の [package.metadata] から読む。gnu ツールチェーンでも動く。
use std::path::Path;

const ICON: &str = "assets/icon.ico";
const MANIFEST: &str = "assets/app.manifest";

fn main() {
    let (name, id) = (metadata("display-name"), metadata("id"));
    println!("cargo:rustc-env=APP_NAME={name}");
    println!("cargo:rustc-env=APP_ID={id}");
    println!("cargo:rustc-env=APP_COPYRIGHT={}", copyright());
    if std::env::var_os("CARGO_CFG_WINDOWS").is_some() {
        let ico = std::fs::read(ICON).expect("アイコンを読めませんでした");
        let obj = Path::new(&std::env::var("OUT_DIR").unwrap()).join("resource.o");
        std::fs::write(&obj, resource_object(&ico, version_info(&name), manifest(&id))).expect("リソースを書けませんでした");
        println!("cargo:rustc-link-arg-bins={}", obj.display());
    }
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed={ICON}");
    println!("cargo:rerun-if-changed={MANIFEST}");
    println!("cargo:rerun-if-changed=Cargo.toml");
    println!("cargo:rerun-if-changed=LICENSE");
}

/// Cargo.toml の [package.metadata] にある `key = "値"` の値。
fn metadata(key: &str) -> String {
    let t = std::fs::read_to_string("Cargo.toml").expect("Cargo.toml を読めませんでした");
    t.lines()
        .skip_while(|l| l.trim() != "[package.metadata]")
        .skip(1)
        .take_while(|l| !l.trim_start().starts_with('['))
        .find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().trim_matches('"').to_string()))
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| panic!("Cargo.toml の [package.metadata] に {key} がありません"))
}

/// アプリケーションマニフェスト。`{id}` と `{version}` を埋め、XML の宣言のあとは 1 行に詰める（BOM 付きの UTF-8）。
fn manifest(id: &str) -> Vec<u8> {
    let t = std::fs::read_to_string(MANIFEST).expect("マニフェストを読めませんでした");
    let (decl, body) = t.split_once('\n').expect("マニフェストが 1 行しかありません");
    let body: String = body.lines().map(str::trim).collect();
    let version = format!("{}.0", std::env::var("CARGO_PKG_VERSION").unwrap());
    format!("\u{feff}{}\r\n{}", decl.trim_end(), body.replace("{id}", id).replace("{version}", &version)).into_bytes()
}

/// バージョン情報（VS_VERSIONINFO）。エクスプローラーの「詳細」やタスク マネージャーに出る。
/// 版は Cargo.toml の version。FileDescription は、タスク マネージャーでアプリの名前として出る。
fn version_info(name: &str) -> Vec<u8> {
    let env = |k: &str| std::env::var(k).unwrap();
    let num = |k: &str| env(k).parse::<u16>().expect("版の番号が大きすぎます") as u32;
    let (ms, ls) = (num("CARGO_PKG_VERSION_MAJOR") << 16 | num("CARGO_PKG_VERSION_MINOR"), num("CARGO_PKG_VERSION_PATCH") << 16);
    let version = env("CARGO_PKG_VERSION");
    let file = env("CARGO_PKG_NAME");
    let strings: Vec<Vec<u8>> = [
        ("FileDescription", name.to_string()),
        ("FileVersion", version.clone()),
        ("InternalName", file.clone()),
        ("LegalCopyright", copyright()),
        ("OriginalFilename", format!("{file}.exe")),
        ("ProductName", name.to_string()),
        ("ProductVersion", version),
    ]
    .iter()
    .map(|(k, v)| {
        let v = utf16(v);
        node(k, &v, v.len() / 2, true, &[])
    })
    .collect();
    // 日本語（0x0411）・Unicode（0x04B0）
    let table = node("041104B0", &[], 0, true, &strings);
    let lang: Vec<u8> = [0x0411u16, 0x04B0].iter().flat_map(|v| v.to_le_bytes()).collect();
    // VS_FIXEDFILEINFO: 署名、構造の版、ファイルの版、製品の版、フラグ、OS（NT）、種類（アプリ）、日付
    let fixed: Vec<u8> = [0xFEEF_04BDu32, 0x0001_0000, ms, ls, ms, ls, 0x3F, 0, 0x0004_0004, 1, 0, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
    node(
        "VS_VERSION_INFO",
        &fixed,
        fixed.len(),
        false,
        &[node("StringFileInfo", &[], 0, true, &[table]), node("VarFileInfo", &[], 0, true, &[node("Translation", &lang, lang.len(), false, &[])])],
    )
}

/// LICENSE の著作権の行（`Copyright (c) 年 名前`）。
fn copyright() -> String {
    let t = std::fs::read_to_string("LICENSE").expect("LICENSE を読めませんでした");
    t.lines().find(|l| l.starts_with("Copyright ")).expect("LICENSE に著作権の行がありません").trim_end().to_string()
}

/// 終わりの 0 を付けた UTF-16。
fn utf16(s: &str) -> Vec<u8> {
    s.encode_utf16().chain([0]).flat_map(|c| c.to_le_bytes()).collect()
}

/// バージョン情報の 1 項目（長さ、値の長さ、種類、名前、値、子）。値と子は 4 バイト境界に置く。
fn node(key: &str, value: &[u8], value_len: usize, text: bool, children: &[Vec<u8>]) -> Vec<u8> {
    let mut o = vec![0u8; 2];
    o.extend((value_len as u16).to_le_bytes());
    o.extend((text as u16).to_le_bytes());
    o.extend(utf16(key));
    for part in std::iter::once(value).chain(children.iter().map(|c| c.as_slice())).filter(|p| !p.is_empty()) {
        o.resize(o.len().next_multiple_of(4), 0);
        o.extend(part);
    }
    let len = (o.len() as u16).to_le_bytes();
    o[..2].copy_from_slice(&len);
    o
}

/// .ico（番号 1 のアイコン）、バージョン情報、マニフェストをリソースに持つ、COFF オブジェクト（x64）を作る。
/// リソースのコンパイラ（windres）が無くても埋め込めるようにするため。
fn resource_object(ico: &[u8], version: Vec<u8>, manifest: Vec<u8>) -> Vec<u8> {
    let u16_at = |i: usize| u16::from_le_bytes([ico[i], ico[i + 1]]) as usize;
    let u32_at = |i: usize| u32::from_le_bytes([ico[i], ico[i + 1], ico[i + 2], ico[i + 3]]) as usize;
    let n = u16_at(4);
    // データ: 画像 n 個と、その目次（GRPICONDIR。.ico の目次の「場所」を、画像の番号に替えたもの）
    let mut group = ico[..6].to_vec();
    let mut data: Vec<Vec<u8>> = Vec::new();
    for k in 0..n {
        let e = 6 + 16 * k;
        group.extend(&ico[e..e + 12]);
        group.extend((k as u16 + 1).to_le_bytes());
        data.push(ico[u32_at(e + 12)..][..u32_at(e + 8)].to_vec());
    }
    data.push(group);
    data.push(version);
    data.push(manifest);
    let count = data.len();

    // 目次は 3 段（種類 → 番号 → 言語）。どの表も 16 バイトの見出し + 8 バイト × 項目数
    const SUB: u32 = 0x8000_0000;
    let table = |items: &[(u32, u32)]| {
        let mut t = vec![0u8; 14];
        t.extend((items.len() as u16).to_le_bytes());
        for (id, at) in items {
            t.extend(id.to_le_bytes());
            t.extend(at.to_le_bytes());
        }
        t
    };
    let icons_at = 16 + 8 * 4;
    let group_at = icons_at + 16 + 8 * n;
    let version_at = group_at + 16 + 8;
    let manifest_at = version_at + 16 + 8;
    let langs_at = manifest_at + 16 + 8;
    let entries_at = langs_at + 24 * count;
    let data_at = entries_at + 16 * count;
    let lang = |k: usize| SUB | (langs_at + 24 * k) as u32;
    let mut rsrc = table(&[(3, SUB | icons_at as u32), (14, SUB | group_at as u32), (16, SUB | version_at as u32), (24, SUB | manifest_at as u32)]);
    rsrc.extend(table(&(0..n).map(|k| (k as u32 + 1, lang(k))).collect::<Vec<_>>()));
    rsrc.extend(table(&[(1, lang(n))]));
    rsrc.extend(table(&[(1, lang(n + 1))]));
    rsrc.extend(table(&[(1, lang(n + 2))]));
    for k in 0..count {
        // マニフェストだけ英語（1033）。ほかは言語なし
        let id = if k == n + 2 { 1033 } else { 0 };
        rsrc.extend(table(&[(id, (entries_at + 16 * k) as u32)]));
    }
    let mut at = data_at;
    for d in &data {
        for v in [at as u32, d.len() as u32, 0, 0] {
            rsrc.extend(v.to_le_bytes());
        }
        at += d.len().next_multiple_of(8);
    }
    for d in &data {
        rsrc.extend(d);
        rsrc.resize(rsrc.len().next_multiple_of(8), 0);
    }

    // COFF: 見出し、セクション 1 つ、中身、再配置（各データの場所を RVA にする）、記号 1 つ
    let raw_at = 20 + 40;
    let reloc_at = raw_at + rsrc.len();
    let sym_at = reloc_at + 10 * count;
    let mut o: Vec<u8> = Vec::new();
    o.extend(0x8664u16.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(0u32.to_le_bytes());
    o.extend((sym_at as u32).to_le_bytes());
    o.extend(1u32.to_le_bytes());
    o.extend([0u8; 4]);
    o.extend(b".rsrc\0\0\0");
    for v in [0, 0, rsrc.len() as u32, raw_at as u32, reloc_at as u32, 0] {
        o.extend(v.to_le_bytes());
    }
    o.extend((count as u16).to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o.extend(0x4030_0040u32.to_le_bytes()); // 初期化済み・4 バイト境界・読み取り
    o.extend(&rsrc);
    for k in 0..count {
        o.extend(((entries_at + 16 * k) as u32).to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(3u16.to_le_bytes()); // IMAGE_REL_AMD64_ADDR32NB
    }
    o.extend(b".rsrc\0\0\0");
    o.extend(0u32.to_le_bytes());
    o.extend(1u16.to_le_bytes());
    o.extend(0u16.to_le_bytes());
    o.extend([3u8, 0]); // このセクションだけの記号
    o.extend(4u32.to_le_bytes()); // 文字列表（空）
    o
}
