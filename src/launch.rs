//! アイテムの起動（ShellExecute）。

use std::path::Path;

use windows::core::{w, PCWSTR};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{SHOW_WINDOW_CMD, SW_SHOWMAXIMIZED, SW_SHOWMINNOACTIVE, SW_SHOWNORMAL};

use crate::config::{Item, RunMode};
use crate::icons::{expand_env, wide};

fn opt(s: &[u16]) -> PCWSTR {
    if s.len() <= 1 {
        PCWSTR::null()
    } else {
        PCWSTR(s.as_ptr())
    }
}

fn show_cmd(run: RunMode) -> SHOW_WINDOW_CMD {
    match run {
        RunMode::Normal => SW_SHOWNORMAL,
        RunMode::Maximized => SW_SHOWMAXIMIZED,
        RunMode::Minimized => SW_SHOWMINNOACTIVE,
    }
}

fn shell_execute(file: &str, args: &str, dir: &str, show: SHOW_WINDOW_CMD) -> bool {
    let f = wide(file);
    let a = wide(args);
    let d = wide(dir);
    let r = unsafe { ShellExecuteW(None, PCWSTR::null(), PCWSTR(f.as_ptr()), opt(&a), opt(&d), show) };
    let ok = r.0 as isize > 32;
    if !ok {
        crate::log!("起動に失敗（{}）: {file} {args}", r.0 as isize);
    }
    ok
}

pub fn launch(item: &Item) -> bool {
    let path = crate::shellitem::resolve(&item.path);
    let args = expand_env(item.args.trim());
    let mut dir = expand_env(item.work_dir.trim());
    // ショートカット（.lnk）は、作業フォルダを指定しなければショートカット側の設定を使う（こちらで上書きしない）
    if dir.is_empty() && !is_shortcut(&path) {
        let p = Path::new(&path);
        if p.is_file() {
            if let Some(parent) = p.parent() {
                dir = parent.to_string_lossy().into_owned();
            }
        }
    }
    let show = show_cmd(item.run);
    if shell_execute(&path, &args, &dir, show) {
        return true;
    }
    // ShellExecute で開けないもの（パスを持たないシェルアイテムなど）は、アイテム ID リストから開く
    let ok = crate::shellitem::execute_by_idlist(&path, &args, &dir, show);
    if ok {
        crate::log!("アイテム ID リストから起動: {path}");
    }
    ok
}

fn is_shortcut(path: &str) -> bool {
    Path::new(path).extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk"))
}

/// エクスプローラーで対象の場所を開いて選択する。
pub fn open_location(item: &Item) -> bool {
    let path = crate::shellitem::resolve(&item.path);
    if Path::new(&path).exists() {
        shell_execute("explorer.exe", &format!("/select,\"{path}\""), "", SW_SHOWNORMAL)
    } else {
        false
    }
}

/// 既定のブラウザーで開く。
pub fn open_url(url: &str) -> bool {
    shell_execute(url, "", "", SW_SHOWNORMAL)
}

pub fn open_file(path: &Path) -> bool {
    let p = wide(&path.to_string_lossy());
    let r = unsafe { ShellExecuteW(None, w!("open"), PCWSTR(p.as_ptr()), PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL) };
    r.0 as isize > 32
}
