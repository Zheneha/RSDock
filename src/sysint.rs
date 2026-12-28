//! Windows との連携: スタートアップ時に起動する、表示を切り替えるホットキー、ごみ箱の状態。

use std::ffi::c_void;
use std::path::PathBuf;

use windows::core::{Interface, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER};
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CLASSES_ROOT, HKEY_CURRENT_USER, RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS, MOD_ALT, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, MOD_WIN,
};
use windows::Win32::UI::Shell::{IShellLinkW, SHEmptyRecycleBinW, SHGetKnownFolderPath, SHQueryRecycleBinW, ShellLink, FOLDERID_Startup, KF_FLAG_DEFAULT, SHQUERYRBINFO};

use crate::icons::{expand_env, wide};

// ---- スタートアップ時に起動する ----

const STARTUP_LINK: &str = concat!(env!("APP_NAME"), ".lnk");

fn startup_link() -> Option<PathBuf> {
    unsafe {
        let p = SHGetKnownFolderPath(&FOLDERID_Startup, KF_FLAG_DEFAULT, None).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const c_void));
        Some(PathBuf::from(s?).join(STARTUP_LINK))
    }
}

/// スタートアップ フォルダにこの exe のショートカットがあるか。
pub fn autorun_enabled() -> bool {
    startup_link().map(|p| p.exists()).unwrap_or(false)
}

/// スタートアップ フォルダのショートカットを作る／消す（レジストリは使わない）。
pub fn set_autorun(on: bool) -> bool {
    let Some(link) = startup_link() else { return false };
    if !on {
        return !link.exists() || std::fs::remove_file(&link).is_ok();
    }
    let Ok(exe) = std::env::current_exe() else { return false };
    let ok = create_shortcut(&link, &exe);
    crate::log!("スタートアップ時に起動する: {}（{}）", if ok { "登録" } else { "登録に失敗" }, link.display());
    ok
}

/// `link` に `target` を開くショートカットを作る。
pub fn create_shortcut(link: &std::path::Path, target: &std::path::Path) -> bool {
    unsafe {
        let Ok(sl) = CoCreateInstance::<_, IShellLinkW>(&ShellLink, None, CLSCTX_INPROC_SERVER) else { return false };
        let t = wide(&target.to_string_lossy());
        let dir = wide(&target.parent().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default());
        if sl.SetPath(PCWSTR(t.as_ptr())).is_err() {
            return false;
        }
        let _ = sl.SetWorkingDirectory(PCWSTR(dir.as_ptr()));
        let Ok(pf) = sl.cast::<IPersistFile>() else { return false };
        let l = wide(&link.to_string_lossy());
        pf.Save(PCWSTR(l.as_ptr()), true).is_ok()
    }
}

// ---- ホットキー ----

pub const HOTKEY_ID: i32 = 1;

/// 「Ctrl+Alt+R」のような書き方を、修飾キーと仮想キーにする。
pub fn parse_hotkey(s: &str) -> Option<(HOT_KEY_MODIFIERS, u32)> {
    let mut mods = HOT_KEY_MODIFIERS(0);
    let mut key = None;
    for part in s.split('+').map(|p| p.trim()).filter(|p| !p.is_empty()) {
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" => mods |= MOD_CONTROL,
            "alt" => mods |= MOD_ALT,
            "shift" => mods |= MOD_SHIFT,
            "win" | "windows" => mods |= MOD_WIN,
            k => {
                let vk = match k {
                    "space" => 0x20,
                    "tab" => 0x09,
                    "esc" | "escape" => 0x1B,
                    "home" => 0x24,
                    "end" => 0x23,
                    "pageup" | "pgup" => 0x21,
                    "pagedown" | "pgdn" => 0x22,
                    "insert" | "ins" => 0x2D,
                    "delete" | "del" => 0x2E,
                    "left" => 0x25,
                    "up" => 0x26,
                    "right" => 0x27,
                    "down" => 0x28,
                    "pause" => 0x13,
                    _ if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphanumeric()) => k.to_ascii_uppercase().as_bytes()[0] as u32,
                    _ if k.starts_with('f') => match k[1..].parse::<u32>() {
                        Ok(n) if (1..=24).contains(&n) => 0x70 + n - 1,
                        _ => return None,
                    },
                    _ => return None,
                };
                if key.replace(vk).is_some() {
                    return None;
                }
            }
        }
    }
    // 修飾キーなしの単独キーは、ほかの操作を奪うので受け付けない
    if mods.0 == 0 {
        return None;
    }
    key.map(|k| (mods, k))
}

/// 仮想キーを、ホットキーの書き方の名前にする（設定ウィンドウでキーを押して登録するとき用）。
/// 修飾キーや、ホットキーに使えないキーは None。
pub fn hotkey_key_name(vk: u32) -> Option<String> {
    let s = match vk {
        0x30..=0x39 | 0x41..=0x5A => return Some(char::from(vk as u8).to_string()),
        0x70..=0x87 => return Some(format!("F{}", vk - 0x70 + 1)),
        0x20 => "Space",
        0x09 => "Tab",
        0x1B => "Esc",
        0x24 => "Home",
        0x23 => "End",
        0x21 => "PageUp",
        0x22 => "PageDown",
        0x2D => "Insert",
        0x2E => "Delete",
        0x25 => "Left",
        0x26 => "Up",
        0x27 => "Right",
        0x28 => "Down",
        0x13 => "Pause",
        _ => return None,
    };
    Some(s.to_string())
}

/// ホットキーを登録し直す（空なら外すだけ）。登録できたら true。
/// `log` が false なら、登録できなくてもログに書かない（定期的なやり直し用）。
pub fn register_hotkey(hwnd: HWND, spec: &str, log: bool) -> bool {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
    }
    if spec.trim().is_empty() {
        return false;
    }
    let Some((mods, vk)) = parse_hotkey(spec) else {
        crate::log!("ホットキーの書き方が正しくありません: {spec}");
        return false;
    };
    let ok = unsafe { RegisterHotKey(hwnd, HOTKEY_ID, mods | MOD_NOREPEAT, vk) }.is_ok();
    if !ok && log {
        crate::log!("ホットキーを登録できません（ほかのアプリが使用中の可能性）: {spec}");
    }
    ok
}

// ---- ごみ箱 ----

const RECYCLE_CLSID: &str = "{645FF040-5081-101B-9F08-00AA002F954E}";

/// アイテムのパスがごみ箱を指しているか。
pub fn is_recycle_bin(path: &str) -> bool {
    let p = path.trim().to_ascii_lowercase();
    p == "shell:recyclebinfolder" || p.trim_start_matches("::").trim_start_matches("shell:::") == RECYCLE_CLSID.to_ascii_lowercase()
}

/// ごみ箱の中身が変わったら、`hwnd` に `msg` を送ってもらう（ごみ箱を決まった間隔で調べ続けなくて済むように）。
/// ごみ箱そのものの変化と、シェルのアイコンの更新（ごみ箱の空／いっぱいの切り替えで送られる）を見る。
pub fn watch_recycle(hwnd: HWND, msg: u32) {
    use windows::Win32::UI::Shell::{
        SHChangeNotifyRegister, SHGetSpecialFolderLocation, CSIDL_BITBUCKET, SHCNE_ALLEVENTS, SHCNE_UPDATEIMAGE, SHCNRF_InterruptLevel,
        SHCNRF_ShellLevel, SHChangeNotifyEntry,
    };
    unsafe {
        let Ok(pidl) = SHGetSpecialFolderLocation(HWND::default(), CSIDL_BITBUCKET as i32) else {
            crate::log!("ごみ箱の変更通知を登録できません");
            return;
        };
        let sources = SHCNRF_ShellLevel | SHCNRF_InterruptLevel;
        let bin = [SHChangeNotifyEntry { pidl, fRecursive: true.into() }];
        let id1 = SHChangeNotifyRegister(hwnd, sources, SHCNE_ALLEVENTS.0 as i32, msg, 1, bin.as_ptr());
        // pidl が NULL ならすべての場所。アイコンの更新だけを受け取る
        let all = [SHChangeNotifyEntry { pidl: std::ptr::null_mut(), fRecursive: true.into() }];
        let id2 = SHChangeNotifyRegister(hwnd, sources, SHCNE_UPDATEIMAGE.0 as i32, msg, 1, all.as_ptr());
        if id1 == 0 && id2 == 0 {
            crate::log!("ごみ箱の変更通知を登録できません");
        }
        // pidl は登録の間ずっと使われる可能性があるので、解放しない（1 度だけなので問題ない）
    }
}

/// ごみ箱が空でなければ true。
pub fn recycle_full() -> bool {
    let mut info = SHQUERYRBINFO { cbSize: std::mem::size_of::<SHQUERYRBINFO>() as u32, ..Default::default() };
    unsafe { SHQueryRecycleBinW(PCWSTR::null(), &mut info) }.is_ok() && info.i64NumItems > 0
}

/// すべてのドライブのごみ箱を空にする。確認・進行状況・完了音は Windows に任せる。
pub fn empty_recycle(owner: HWND) {
    if let Err(e) = unsafe { SHEmptyRecycleBinW(owner, PCWSTR::null(), 0) } {
        // 取り消したときもここに来ることがあるので、知らせずに記録だけする
        crate::log!("ごみ箱を空にしませんでした: {e}");
    }
}

/// ごみ箱の空／いっぱいのアイコン（「ファイル,番号」の形）。Windows の設定（DefaultIcon）から読む。
pub fn recycle_icon(full: bool) -> String {
    let name = wide(if full { "Full" } else { "Empty" });
    let keys = [
        (HKEY_CURRENT_USER, format!("Software\\Microsoft\\Windows\\CurrentVersion\\Explorer\\CLSID\\{RECYCLE_CLSID}\\DefaultIcon")),
        (HKEY_CLASSES_ROOT, format!("CLSID\\{RECYCLE_CLSID}\\DefaultIcon")),
    ];
    for (root, key) in keys {
        let k = wide(&key);
        let mut buf = vec![0u16; 512];
        let mut size = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(root, PCWSTR(k.as_ptr()), PCWSTR(name.as_ptr()), RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ, None, Some(buf.as_mut_ptr() as *mut c_void), Some(&mut size))
        };
        if r.is_ok() {
            // 展開された文字列の長さは size と一致しないことがあるので、NUL までを使う
            let n = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
            let s = String::from_utf16_lossy(&buf[..n]);
            if !s.trim().is_empty() {
                return expand_env(s.trim());
            }
        }
    }
    expand_env(&format!("%SystemRoot%\\System32\\imageres.dll,{}", if full { -54 } else { -55 }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hotkeys() {
        assert_eq!(parse_hotkey("Ctrl+Alt+R"), Some((MOD_CONTROL | MOD_ALT, b'R' as u32)));
        assert_eq!(parse_hotkey("win + shift + f5"), Some((MOD_WIN | MOD_SHIFT, 0x74)));
        assert_eq!(parse_hotkey("R"), None);
        assert_eq!(parse_hotkey("Ctrl+A+B"), None);
        assert_eq!(parse_hotkey("Ctrl+Space"), Some((MOD_CONTROL, 0x20)));
        // キーを押して登録したときの名前は、読み直すと同じキーになる
        for vk in (0x08..=0xFEu32).filter(|v| hotkey_key_name(*v).is_some()) {
            let name = format!("Ctrl+{}", hotkey_key_name(vk).unwrap());
            assert_eq!(parse_hotkey(&name), Some((MOD_CONTROL, vk)), "{name}");
        }
    }

    #[test]
    fn recycle() {
        assert!(is_recycle_bin("shell:RecycleBinFolder"));
        assert!(is_recycle_bin("::{645FF040-5081-101B-9F08-00AA002F954E}"));
        assert!(!is_recycle_bin("shell:Downloads"));
        let icon = recycle_icon(false);
        assert!(icon.trim_end().ends_with("-55") || !icon.contains("imageres"), "{icon}");
        assert!(icon.contains(','), "{icon}");
    }

    #[test]
    fn shortcut_in_temp() {
        use windows::Win32::System::Com::{CoInitializeEx, COINIT_APARTMENTTHREADED};
        unsafe {
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        }
        let dir = std::env::temp_dir().join(format!("rdrs_test_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let link = dir.join("test.lnk");
        let win = std::env::var("WINDIR").unwrap();
        assert!(create_shortcut(&link, std::path::Path::new(&format!("{win}\\System32\\notepad.exe"))));
        let t = crate::running::link_parts(&link.to_string_lossy()).unwrap().0;
        assert!(t.to_ascii_lowercase().ends_with("notepad.exe"), "{t}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}
