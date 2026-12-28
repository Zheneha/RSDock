//! シェルのアイテム（ファイル、フォルダ、ショートカット、URL、ストアアプリ、特殊フォルダ）の扱い。
//!
//! - ドロップ: OLE の IDropTarget で受け、シェルアイテムの一覧として読む。
//!   スタートメニューのストアアプリのように、ファイルのパスを持たないものも受け取れる。
//! - パスの解決: 書かれたパスが無いときは、PATH・App Paths・アプリ実行エイリアスから探す。
//! - 起動: ShellExecute で開けないものは、アイテム ID リストから開く。

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::core::{implement, Interface, GUID, PCWSTR, PWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, POINTL, WPARAM};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, SearchPathW, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::IO::DeviceIoControl;
use windows::Win32::System::Com::{CoTaskMemFree, IDataObject};
use windows::Win32::System::Ole::{IDropTarget, IDropTarget_Impl, RegisterDragDrop, DROPEFFECT, DROPEFFECT_LINK, DROPEFFECT_NONE};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
use windows::Win32::System::SystemServices::{MODIFIERKEYS_FLAGS, SFGAO_FILESYSTEM};
use windows::Win32::UI::Shell::Common::ITEMIDLIST;
use windows::Win32::UI::Shell::{
    IShellItem, IShellItemArray, SHCreateShellItemArrayFromDataObject, SHParseDisplayName, ShellExecuteExW, SEE_MASK_IDLIST, SEE_MASK_INVOKEIDLIST,
    SHELLEXECUTEINFOW, SIGDN, SIGDN_DESKTOPABSOLUTEPARSING, SIGDN_FILESYSPATH, SIGDN_NORMALDISPLAY, SHGetKnownFolderPath, KNOWN_FOLDER_FLAG,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_MOUSEMOVE};

use crate::config::Item;
use crate::icons::{expand_env, wide};

/// アプリ フォルダ（shell:AppsFolder）の CLSID。
const APPS_FOLDER: &str = "::{4234D49B-0245-4DF3-B780-3893943456E1}\\";

/// ファイルシステムのパスではない（シェルの名前空間で解釈する）書き方か。
pub fn is_shell_name(p: &str) -> bool {
    if p.starts_with("::") {
        return true;
    }
    // shell:、https:、mailto:、ms-settings: などの「スキーム:」で始まるもの（C: のようなドライブ名は除く）
    match p.find(':') {
        Some(i) if i >= 2 => p[..i].chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')),
        _ => false,
    }
}

/// 書かれたパスを、実際に開ける形にする。見つからなければそのまま返す。
pub fn resolve(raw: &str) -> String {
    let p = expand_known_folder(&expand_env(raw.trim()));
    if p.is_empty() || is_shell_name(&p) || Path::new(&p).exists() {
        return p;
    }
    // 名前だけ（またはパスが古い）なら、ファイル名で探す
    let name = Path::new(&p).file_name().and_then(|s| s.to_str()).unwrap_or(&p).to_string();
    if let Some(found) = search_path(&name).or_else(|| app_paths(&name)) {
        return found;
    }
    // アプリ実行エイリアス（ストアアプリの exe 名）
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        let alias = Path::new(&local).join("Microsoft\\WindowsApps").join(&name);
        if std::fs::symlink_metadata(&alias).is_ok() {
            return alias.to_string_lossy().into_owned();
        }
    }
    if is_bare_aumid(&p) {
        // アプリ フォルダのアイテム名だけが書かれているもの
        // （例: velopack.osulazer、AdGuard、MSEdge）
        return format!("shell:AppsFolder\\{p}");
    }
    p
}

/// 「{GUID}\...」の形（既知フォルダの GUID で始まるパス）を、実際のパスに展開する。
/// スタートメニューからドロップした一部のアプリは、この形で返る。
fn expand_known_folder(p: &str) -> String {
    let Some(rest) = p.strip_prefix('{') else { return p.to_string() };
    let Some((guid_text, tail)) = rest.split_once('}') else { return p.to_string() };
    let parts: Vec<&str> = guid_text.split('-').collect();
    if parts.len() != 5 { return p.to_string() }
    let Ok(data1) = u32::from_str_radix(parts[0], 16) else { return p.to_string() };
    let Ok(data2) = u16::from_str_radix(parts[1], 16) else { return p.to_string() };
    let Ok(data3) = u16::from_str_radix(parts[2], 16) else { return p.to_string() };
    let mut data4 = [0u8; 8];
    let hex = format!("{}{}", parts[3], parts[4]);
    if hex.len() != 16 { return p.to_string() }
    for i in 0..8 {
        let Ok(b) = u8::from_str_radix(&hex[i * 2..i * 2 + 2], 16) else { return p.to_string() };
        data4[i] = b;
    }
    let guid = GUID { data1, data2, data3, data4 };
    unsafe {
        let Ok(path) = SHGetKnownFolderPath(&guid, KNOWN_FOLDER_FLAG(0), None) else { return p.to_string() };
        let base = path.to_string().unwrap_or_default();
        CoTaskMemFree(Some(path.0 as *const c_void));
        if base.is_empty() { return p.to_string() }
        format!("{base}{tail}")
    }
}

/// パス区切りもスキームも無い、アプリ フォルダのアイテム名らしい書き方か。
/// ファイル名（notepad.exe など）と区別するため、実行ファイルらしい拡張子は除く。
/// PATH や App Paths で見つかる名前は、ここへ来る前に解決されている。
fn is_bare_aumid(p: &str) -> bool {
    if p.is_empty() || p.contains('\\') || p.contains('/') || is_shell_name(p) {
        return false;
    }
    let lower = p.to_ascii_lowercase();
    ![ ".exe", ".lnk", ".bat", ".cmd", ".com", ".msi", ".url" ].iter().any(|e| lower.ends_with(e))
}

/// アプリ実行エイリアス（WindowsApps の exe）が指すストアアプリを、shell:AppsFolder\<AUMID> の形で返す。
/// エイリアスの再解析ポイント（IO_REPARSE_TAG_APPEXECLINK）には、パッケージ名、AUMID、実体の exe が入っている。
pub fn alias_app(path: &str) -> Option<String> {
    const FSCTL_GET_REPARSE_POINT: u32 = 0x0009_00A8;
    const IO_REPARSE_TAG_APPEXECLINK: u32 = 0x8000_001B;
    let w = wide(path);
    unsafe {
        let h = CreateFileW(
            PCWSTR(w.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
        .ok()?;
        let mut buf = vec![0u8; 16 * 1024];
        let mut got = 0u32;
        let r = DeviceIoControl(h, FSCTL_GET_REPARSE_POINT, None, 0, Some(buf.as_mut_ptr() as *mut c_void), buf.len() as u32, Some(&mut got), None);
        let _ = CloseHandle(h);
        r.ok()?;
        let got = got as usize;
        if got < 16 || u32::from_le_bytes(buf[0..4].try_into().ok()?) != IO_REPARSE_TAG_APPEXECLINK {
            return None;
        }
        // 先頭 8 バイトが見出し、次の 4 バイトが版、その後に NUL 区切りの文字列が並ぶ
        let words: Vec<u16> = buf[12..got].as_chunks::<2>().0.iter().map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
        let strings: Vec<String> = words.split(|c| *c == 0).map(String::from_utf16_lossy).collect();
        let aumid = strings.get(1).filter(|s| s.contains('!'))?;
        Some(format!("shell:AppsFolder\\{aumid}"))
    }
}

fn search_path(name: &str) -> Option<String> {
    let n = wide(name);
    let mut buf = vec![0u16; 1024];
    let len = unsafe { SearchPathW(PCWSTR::null(), PCWSTR(n.as_ptr()), PCWSTR::null(), Some(&mut buf), None) } as usize;
    (len > 0 && len < buf.len()).then(|| String::from_utf16_lossy(&buf[..len]))
}

/// レジストリの App Paths（「ファイル名を指定して実行」で使われる登録）から探す。読むだけ。
fn app_paths(name: &str) -> Option<String> {
    let key = wide(&format!("SOFTWARE\\Microsoft\\Windows\\CurrentVersion\\App Paths\\{name}"));
    for root in [HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE] {
        let mut buf = vec![0u16; 1024];
        let mut size = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(root, PCWSTR(key.as_ptr()), PCWSTR::null(), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size))
        };
        if r.is_ok() {
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let s = expand_env(String::from_utf16_lossy(&buf[..n]).trim_matches('"'));
            if Path::new(&s).exists() {
                return Some(s);
            }
        }
    }
    None
}

fn display_name(item: &IShellItem, kind: SIGDN) -> Option<String> {
    unsafe {
        let p: PWSTR = item.GetDisplayName(kind).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        s.filter(|s| !s.is_empty())
    }
}

/// シェルアイテムから、ドックのアイテムを作る。
pub fn item_from_shell_item(si: &IShellItem) -> Option<Item> {
    let fs = unsafe { si.GetAttributes(SFGAO_FILESYSTEM) }.map(|a| a.contains(SFGAO_FILESYSTEM)).unwrap_or(false);
    let path = if fs { display_name(si, SIGDN_FILESYSPATH) } else { None };
    let path = match path {
        Some(p) => p,
        None => {
            let p = display_name(si, SIGDN_DESKTOPABSOLUTEPARSING)?;
            // 文字の途中で切らないよう get で取る（日本語などで panic しない）
            let rest = p.get(..APPS_FOLDER.len()).filter(|h| h.eq_ignore_ascii_case(APPS_FOLDER)).and_then(|_| p.get(APPS_FOLDER.len()..));
            if let Some(rest) = rest.filter(|r| !r.is_empty()) {
                // ストアアプリなどは読みやすい shell:AppsFolder\ の形にする
                format!("shell:AppsFolder\\{rest}")
            } else if !p.contains('\\') && !is_shell_name(&p) {
                // アプリ フォルダの中のアイテムは、AUMID（パッケージ名!アプリ名）だけが返る
                format!("shell:AppsFolder\\{p}")
            } else {
                p
            }
        }
    };
    let mut item = Item::from_path(&path);
    if let Some(t) = display_name(si, SIGDN_NORMALDISPLAY) {
        // ショートカットなどは拡張子なしの表示名になる
        item.title = t;
    }
    // URL 形式（steam:// など）は、あとからパスでアイコンを辿れないので、ドロップしたアイテム自体のアイコンを保存しておく
    if let Some(file) = url_icon_file(&path) {
        save_url_icon(si, &file);
    }
    Some(item)
}

/// URL 形式の対象（steam:// など）のアイコンを保存しておくファイル。URL 形式でなければ None。
/// 利用者が画像を置く icons と混ざらないように、その中の auto に分ける。名前は URL だけで決まるので、
/// 設定には書かず、データのフォルダを移しても使える。
pub fn url_icon_file(path: &str) -> Option<PathBuf> {
    let path = path.trim();
    path.contains("://").then(|| crate::datadir::get().join("icons").join("auto").join(url_icon_name(path)))
}

/// URL から決めるファイル名（FNV-1a の 64 ビット）。変えると、保存済みのアイコンが使われなくなる。
fn url_icon_name(url: &str) -> String {
    let h = url.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ b as u64).wrapping_mul(0x0100_0000_01b3));
    format!("{h:016x}.png")
}

/// シェルアイテムのアイコンを `file` に保存する。
fn save_url_icon(si: &IShellItem, file: &Path) {
    let saved = crate::icons::shell_item_image(si).is_some_and(|img| file.parent().is_some_and(|d| std::fs::create_dir_all(d).is_ok()) && crate::icons::save_png(&img, file));
    if !saved {
        crate::log!("アイコンを保存できません: {}", file.display());
    }
}

/// ドロップされたデータから、アイテムの一覧を作る（ファイルのドロップも、パスを持たないシェルアイテムも）。
pub fn items_from_data(data: &IDataObject) -> Vec<Item> {
    let mut out = Vec::new();
    unsafe {
        let Ok(arr) = SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(data) else { return out };
        let n = arr.GetCount().unwrap_or(0);
        for i in 0..n {
            if let Ok(si) = arr.GetItemAt(i) {
                if let Some(it) = item_from_shell_item(&si) {
                    out.push(it);
                }
            }
        }
    }
    out
}

/// パースできる名前をアイテム ID リストにして開く（ShellExecute で開けないものの代わり）。
pub fn execute_by_idlist(name: &str, args: &str, dir: &str, show: windows::Win32::UI::WindowsAndMessaging::SHOW_WINDOW_CMD) -> bool {
    let n = wide(name);
    let a = wide(args);
    let d = wide(dir);
    unsafe {
        let mut pidl: *mut ITEMIDLIST = std::ptr::null_mut();
        if SHParseDisplayName(PCWSTR(n.as_ptr()), None, &mut pidl, 0, None).is_err() || pidl.is_null() {
            return false;
        }
        let mut info = SHELLEXECUTEINFOW {
            cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_IDLIST | SEE_MASK_INVOKEIDLIST,
            lpIDList: pidl as *mut c_void,
            lpParameters: if args.is_empty() { PCWSTR::null() } else { PCWSTR(a.as_ptr()) },
            lpDirectory: if dir.is_empty() { PCWSTR::null() } else { PCWSTR(d.as_ptr()) },
            nShow: show.0,
            ..Default::default()
        };
        let ok = ShellExecuteExW(&mut info).is_ok();
        CoTaskMemFree(Some(pidl as *const c_void));
        ok
    }
}

// ---- ドロップ ----

thread_local! {
    static DROPPED: RefCell<Vec<Item>> = const { RefCell::new(Vec::new()) };
}

/// ドロップで受け取ったアイテムを取り出す（WM_APP_DROP を受けた側が呼ぶ）。
pub fn take_dropped() -> Vec<Item> {
    DROPPED.with(|d| std::mem::take(&mut *d.borrow_mut()))
}

#[implement(IDropTarget)]
struct DropTarget {
    hwnd: isize,
    msg: u32,
    /// ドラッグ中にドックの上を動いている（WPARAM 1）／離れた（WPARAM 0）ことを知らせるメッセージ
    over_msg: u32,
    accept: std::cell::Cell<bool>,
}

impl DropTarget {
    fn post_over(&self, over: bool) {
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as *mut c_void), self.over_msg, WPARAM(over as usize), LPARAM(0));
        }
    }

    fn effect(&self, e: *mut DROPEFFECT) {
        if !e.is_null() {
            unsafe { *e = if self.accept.get() { DROPEFFECT_LINK } else { DROPEFFECT_NONE } };
        }
    }
}

impl IDropTarget_Impl for DropTarget_Impl {
    fn DragEnter(&self, data: Option<&IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let ok = data.map(|d| unsafe { SHCreateShellItemArrayFromDataObject::<_, IShellItemArray>(d).is_ok() }).unwrap_or(false);
        self.accept.set(ok);
        self.effect(effect);
        // ドラッグ中は WM_MOUSEMOVE が来ないので、カーソルが乗ったことをここで知らせる
        unsafe {
            let _ = PostMessageW(HWND(self.hwnd as *mut c_void), WM_MOUSEMOVE, WPARAM(0), LPARAM(0));
        }
        if ok {
            self.post_over(true);
        }
        Ok(())
    }

    fn DragOver(&self, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        self.effect(effect);
        // 入れる位置にアイコン 1 つ分の場所を空ける（位置はドック側でカーソルから決める）
        if self.accept.get() {
            self.post_over(true);
        }
        Ok(())
    }

    fn DragLeave(&self) -> windows::core::Result<()> {
        self.accept.set(false);
        self.post_over(false);
        Ok(())
    }

    fn Drop(&self, data: Option<&IDataObject>, _keys: MODIFIERKEYS_FLAGS, _pt: &POINTL, effect: *mut DROPEFFECT) -> windows::core::Result<()> {
        let items = data.map(items_from_data).unwrap_or_default();
        self.accept.set(!items.is_empty());
        self.effect(effect);
        if !items.is_empty() {
            DROPPED.with(|d| d.borrow_mut().extend(items));
            // ドックの処理はメッセージで後から行う（ドロップ元とのやり取りを先に終わらせる）
            unsafe {
                let _ = PostMessageW(HWND(self.hwnd as *mut c_void), self.msg, WPARAM(0), LPARAM(0));
            }
        } else {
            self.post_over(false);
        }
        self.accept.set(false);
        Ok(())
    }
}

/// ウィンドウをドロップ先にする。受け取ると `msg` を、受け取れるものをドラッグしている間は `over_msg` を送る。
pub fn register_drop(hwnd: HWND, msg: u32, over_msg: u32) -> bool {
    let target: IDropTarget = DropTarget { hwnd: hwnd.0 as isize, msg, over_msg, accept: std::cell::Cell::new(false) }.into();
    let ok = unsafe { RegisterDragDrop(hwnd, &target) }.is_ok();
    if !ok {
        crate::log!("ドロップ先の登録に失敗しました");
    }
    // RegisterDragDrop が参照を保持する
    let _ = target.as_raw();
    ok
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn url_icons_have_their_own_files() {
        let f = url_icon_file(" steam://rungameid/105600 ").unwrap();
        assert!(f.parent().unwrap().ends_with("icons\\auto"));
        assert_eq!(url_icon_file("steam://rungameid/105600"), Some(f.clone()));
        assert_ne!(url_icon_file("steam://rungameid/105601"), Some(f));
        for p in ["C:\\a.exe", "ms-settings:", "shell:Downloads", ""] {
            assert_eq!(url_icon_file(p), None, "{p}");
        }
        // 名前の決め方が変わると、保存済みのアイコンが使われなくなる
        assert_eq!(url_icon_name("a"), "af63dc4c8601ec8c.png");
    }

    #[test]
    fn shell_names() {
        assert!(is_shell_name("shell:AppsFolder\\Microsoft.Paint_8wekyb3d8bbwe!App"));
        assert!(is_shell_name("::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"));
        assert!(is_shell_name("https://example.com/"));
        assert!(is_shell_name("ms-settings:"));
        assert!(!is_shell_name("C:\\Windows\\notepad.exe"));
        assert!(!is_shell_name("notepad.exe"));
    }

    #[test]
    fn resolve_keeps_existing_and_finds_by_name() {
        let win = std::env::var("WINDIR").unwrap();
        let np = format!("{win}\\System32\\notepad.exe");
        assert_eq!(resolve(&np), np);
        // 存在しない場所に書かれた notepad.exe は、PATH から見つかる
        let r = resolve("C:\\nowhere\\notepad.exe");
        assert!(r.to_ascii_lowercase().ends_with("notepad.exe") && Path::new(&r).exists(), "{r}");
        assert_eq!(resolve("shell:Downloads"), "shell:Downloads");
    }

    /// スタートメニューやエクスプローラーと同じ形のデータ（シェルアイテムのデータオブジェクト）から、アイテムを作れる。
    #[test]
    fn items_from_drop_data() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        use windows::Win32::UI::Shell::{SHCreateItemFromParsingName, BHID_DataObject};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let win = std::env::var("WINDIR").unwrap();
            let cases = [
                ("shell:AppsFolder\\windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel".to_string(), "shell:AppsFolder\\windows.immersivecontrolpanel"),
                (format!("{win}\\System32\\notepad.exe"), "C:\\"),
            ];
            for (name, want) in cases {
                let n = wide(&name);
                let si: IShellItem = SHCreateItemFromParsingName(PCWSTR(n.as_ptr()), None).unwrap();
                let data: IDataObject = si.BindToHandler(None, &BHID_DataObject).unwrap();
                let items = items_from_data(&data);
                assert_eq!(items.len(), 1, "{name}");
                assert!(items[0].path.to_ascii_lowercase().starts_with(&want.to_ascii_lowercase()), "{name} -> {}", items[0].path);
                assert!(!items[0].title.is_empty());
            }
        }
    }

    #[test]
    fn alias_points_to_store_app() {
        let Ok(local) = std::env::var("LOCALAPPDATA") else { return };
        let alias = format!("{local}\\Microsoft\\WindowsApps\\mspaint.exe");
        if std::fs::symlink_metadata(&alias).is_err() {
            return; // ペイントが無い環境では確かめない
        }
        let app = alias_app(&alias).expect("alias");
        assert!(app.starts_with("shell:AppsFolder\\Microsoft.Paint_"), "{app}");
        assert_eq!(alias_app("C:\\Windows\\notepad.exe"), None);
    }
}
