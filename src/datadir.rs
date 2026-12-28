//! 設定・ログ・テーマ・アイコンを置くフォルダ（データのフォルダ）を決める。
//!
//! - exe の隣に `rsdock.ini` があれば、exe のフォルダを使う（ポータブル。普段使う `app\` はこれ）
//! - 無ければ `%APPDATA%\RSDock\` を使う。初めて使うときに、exe の隣の `themes\` を複製し、空の `icons\` を作る
//!   （配布用のフォルダで起動しても、そこには何も書かない）
//! - 環境変数 `RSDOCK_DATA` があれば、そのフォルダを使う（検証用）
//! - AppData が使えなければ、exe のフォルダを使い、起動したときに知らせる

use std::path::{Path, PathBuf};

pub const INI: &str = concat!(env!("CARGO_PKG_NAME"), ".ini");
pub const LOG: &str = concat!(env!("CARGO_PKG_NAME"), ".log");
const APP_DIR: &str = env!("APP_NAME");
/// 見本テーマの複製の途中のフォルダ。全部そろってから `themes` に名前を変えるので、
/// `themes` があれば複製は終わっていて、これが残っていれば途中で止まっている
const COPYING: &str = "themes.copying";

/// ファイルを、ディスクに書き終わるまで待って書く。書いてから名前を変えて入れ替えるときに使う
/// （待たないと、直後に電源が切れたときに、入れ替えたファイルが空になることがある）。
pub fn write_through(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let mut f = std::fs::File::create(path)?;
    std::io::Write::write_all(&mut f, bytes)?;
    f.sync_all()
}

/// データのフォルダを決める（フォルダは作らない）。
fn resolve(exe_dir: &Path, appdata: Option<PathBuf>, over: Option<PathBuf>) -> PathBuf {
    if let Some(d) = over.filter(|d| !d.as_os_str().is_empty()) {
        return d;
    }
    if exe_dir.join(INI).is_file() {
        return exe_dir.to_path_buf();
    }
    match appdata.filter(|a| !a.as_os_str().is_empty()) {
        Some(a) => a.join(APP_DIR),
        None => exe_dir.to_path_buf(),
    }
}

/// データのフォルダを用意する。exe のフォルダと違うときは、無ければ作って、見本テーマを複製し、icons を作る。
/// 作れなければ exe のフォルダを返す。2 つ目は、利用者に知らせる問題（無ければ None）。
fn prepare(dir: PathBuf, exe_dir: &Path) -> (PathBuf, Option<String>) {
    let mut notes = Vec::new();
    let mut used = dir.clone();
    if dir != exe_dir {
        if let Err(e) = std::fs::create_dir_all(&dir) {
            notes.push(format!("設定を保存するフォルダを作れないので、exe のフォルダを使います（{e}）。\n{}", dir.display()));
            used = exe_dir.to_path_buf();
        }
    }
    if let Err(e) = probe(&used) {
        notes.push(format!("次のフォルダに書き込めないので、設定を変えても保存されません（{e}）。\n{}", used.display()));
    } else if used != exe_dir {
        if let Err(e) = copy_samples(exe_dir, &used) {
            notes.push(format!("見本テーマを複製できませんでした（{e}）。次に起動したときに、もう一度試します。\n{}", used.display()));
        }
        let _ = std::fs::create_dir_all(used.join("icons"));
    }
    (used, (!notes.is_empty()).then(|| notes.join("\n\n")))
}

/// フォルダに書き込めるか、空のファイルを作って確かめる（すぐ消す）。
fn probe(dir: &Path) -> std::io::Result<()> {
    let p = dir.join(format!(concat!(env!("CARGO_PKG_NAME"), ".{}.tmp"), std::process::id()));
    std::fs::OpenOptions::new().write(true).create_new(true).open(&p)?;
    std::fs::remove_file(&p)
}

/// 見本テーマを複製する。初めてのときだけで、`themes` があれば何もしない（あとで消したテーマが戻らないように）。
fn copy_samples(exe_dir: &Path, dir: &Path) -> std::io::Result<()> {
    let (bundled, themes, part) = (exe_dir.join("themes"), dir.join("themes"), dir.join(COPYING));
    if themes.exists() || !bundled.is_dir() {
        return Ok(());
    }
    // 前に途中で止まった分は、作り直す
    if part.exists() {
        std::fs::remove_dir_all(&part)?;
    }
    crate::theme::copy_dir(&bundled, &part)?;
    std::fs::rename(&part, &themes)
}

/// exe のフォルダ。
pub fn exe_dir() -> PathBuf {
    std::env::current_exe().ok().and_then(|p| p.parent().map(|d| d.to_path_buf())).unwrap_or_else(|| PathBuf::from("."))
}

/// データのフォルダ（起動時に一度だけ決めて用意する）。
pub fn get() -> &'static Path {
    &state().0
}

/// データのフォルダを用意したときに起きた、利用者に知らせる問題。
pub fn notice() -> Option<&'static str> {
    state().1.as_deref()
}

fn state() -> &'static (PathBuf, Option<String>) {
    static DIR: std::sync::OnceLock<(PathBuf, Option<String>)> = std::sync::OnceLock::new();
    DIR.get_or_init(|| {
        let exe = exe_dir();
        let dir = resolve(&exe, std::env::var_os("APPDATA").map(PathBuf::from), std::env::var_os("RSDOCK_DATA").map(PathBuf::from));
        prepare(dir, &exe)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tmp(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("rsdock-datadir-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// exe の隣に ini があれば exe のフォルダ、無ければ AppData、指定があればそれ。
    #[test]
    fn chooses_folder() {
        let exe = tmp("choose");
        let app = Some(PathBuf::from(r"C:\Users\x\AppData\Roaming"));
        assert_eq!(resolve(&exe, app.clone(), None), PathBuf::from(r"C:\Users\x\AppData\Roaming").join(APP_DIR));
        assert_eq!(resolve(&exe, None, None), exe, "AppData が無ければ exe のフォルダ");
        assert_eq!(resolve(&exe, app.clone(), Some(PathBuf::from(r"D:\data"))), PathBuf::from(r"D:\data"));
        std::fs::write(exe.join(INI), "").unwrap();
        assert_eq!(resolve(&exe, app, None), exe, "exe の隣に ini があればポータブル");
        let _ = std::fs::remove_dir_all(&exe);
    }

    /// 初めてのときだけ見本テーマを複製し、exe のフォルダには何も書かない。
    #[test]
    fn prepares_once_and_leaves_exe_folder() {
        let root = tmp("prepare");
        let exe = root.join("release");
        std::fs::create_dir_all(exe.join("themes").join("a")).unwrap();
        std::fs::write(exe.join("themes").join("a").join("theme.ini"), "x").unwrap();
        let data = root.join("data");
        assert_eq!(prepare(data.clone(), &exe), (data.clone(), None));
        assert!(data.join("themes").join("a").join("theme.ini").is_file());
        assert!(data.join("icons").is_dir());
        // 消したテーマは、次に起動しても戻さない
        std::fs::remove_dir_all(data.join("themes").join("a")).unwrap();
        prepare(data.clone(), &exe);
        assert!(!data.join("themes").join("a").exists());
        let names: Vec<_> = std::fs::read_dir(&exe).unwrap().map(|e| e.unwrap().file_name()).collect();
        assert_eq!(names, vec![std::ffi::OsString::from("themes")], "exe のフォルダには何も足さない");
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 複製が途中で止まったら知らせ、次の起動で全部そろえる。
    #[test]
    fn retries_broken_copy() {
        let root = tmp("retry");
        let (exe, data) = (root.join("release"), root.join("data"));
        for n in ["a", "b"] {
            std::fs::create_dir_all(exe.join("themes").join(n)).unwrap();
            std::fs::write(exe.join("themes").join(n).join("theme.ini"), "x").unwrap();
        }
        // 途中のフォルダと同じ名前のファイルがあって、複製できない
        std::fs::create_dir_all(&data).unwrap();
        std::fs::write(data.join(COPYING), "x").unwrap();
        let (dir, note) = prepare(data.clone(), &exe);
        assert_eq!(dir, data);
        assert!(note.unwrap().contains("見本テーマ"));
        assert!(!data.join("themes").exists(), "そろっていない themes を残さない");
        // 前の起動で、a だけ複製して止まった
        std::fs::remove_file(data.join(COPYING)).unwrap();
        std::fs::create_dir_all(data.join(COPYING).join("a")).unwrap();
        assert_eq!(prepare(data.clone(), &exe).1, None);
        for n in ["a", "b"] {
            assert!(data.join("themes").join(n).join("theme.ini").is_file(), "{n}");
        }
        assert!(!data.join(COPYING).exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    /// 使えないフォルダなら exe のフォルダに戻し、どちらも知らせる。
    #[test]
    fn tells_when_folder_is_unusable() {
        let root = tmp("unusable");
        let exe = root.join("exe");
        std::fs::create_dir_all(&exe).unwrap();
        // 途中がファイルなので、フォルダを作れない
        std::fs::write(root.join("file"), "x").unwrap();
        let (dir, note) = prepare(root.join("file").join("data"), &exe);
        assert_eq!(dir, exe);
        let note = note.unwrap();
        assert!(note.contains("作れない") && !note.contains("書き込めない"), "{note}");
        assert_eq!(std::fs::read_dir(&exe).unwrap().count(), 0, "確かめたファイルが残らない");
        // 書き込めないフォルダ
        let gone = root.join("gone");
        let (dir, note) = prepare(gone.clone(), &gone);
        assert_eq!(dir, gone);
        assert!(note.unwrap().contains("書き込めない"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
