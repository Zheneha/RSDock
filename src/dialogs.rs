//! ファイル・フォルダ・アイコンを選ぶダイアログ。

use windows::core::{PCWSTR, PWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NODEREFERENCELINKS, OFN_NOCHANGEDIR, OFN_PATHMUSTEXIST,
    OPENFILENAMEW,
};
use windows::Win32::UI::Shell::{FileOpenDialog, IFileOpenDialog, PickIconDlg, SHCreateItemFromParsingName, FOS_PICKFOLDERS, SIGDN_FILESYSPATH};

use crate::icons::wide;

/// ファイルを選ぶ。`multi` なら複数。ショートカットはリンク先ではなく .lnk のまま返す。
pub fn pick_files(owner: HWND, filter: &str, multi: bool, initial: &str) -> Vec<String> {
    let mut buf = vec![0u16; 32 * 1024];
    let init = wide(initial);
    for (k, c) in init.iter().take(buf.len() - 1).enumerate() {
        buf[k] = *c;
    }
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR | OFN_EXPLORER | OFN_NODEREFERENCELINKS;
    if multi {
        flags |= OFN_ALLOWMULTISELECT;
    }
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        Flags: flags,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        return Vec::new();
    }
    // 複数のときは「フォルダ\0名前1\0名前2\0\0」、1 つのときは「フルパス\0」
    let parts: Vec<String> = buf.split(|c| *c == 0).take_while(|p| !p.is_empty()).map(String::from_utf16_lossy).collect();
    match parts.len() {
        0 => Vec::new(),
        1 => parts,
        _ => parts[1..].iter().map(|n| format!("{}\\{}", parts[0].trim_end_matches('\\'), n)).collect(),
    }
}

pub const ALL_FILES: &str = "すべてのファイル (*.*)\0*.*\0\0";
pub const IMAGES: &str =
    "画像とアイコン (*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff;*.webp)\0*.png;*.ico;*.jpg;*.jpeg;*.bmp;*.gif;*.tif;*.tiff;*.webp\0すべてのファイル (*.*)\0*.*\0\0";

/// フォルダを選ぶ。
pub fn pick_folder(owner: HWND, initial: &str) -> Option<String> {
    unsafe {
        let dlg: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let opts = dlg.GetOptions().ok()?;
        dlg.SetOptions(opts | FOS_PICKFOLDERS).ok()?;
        if !initial.trim().is_empty() {
            let w = wide(initial.trim());
            if let Ok(si) = SHCreateItemFromParsingName::<_, _, windows::Win32::UI::Shell::IShellItem>(PCWSTR(w.as_ptr()), None) {
                let _ = dlg.SetFolder(&si);
            }
        }
        dlg.Show(owner).ok()?;
        let item = dlg.GetResult().ok()?;
        let p = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let s = p.to_string().ok();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    }
}

/// Windows のアイコンの選択（exe・dll・ico の中から選ぶ）。「ファイル,番号」の形で返す。
pub fn pick_icon(owner: HWND, file: &str, index: i32) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let w = wide(file);
    for (k, c) in w.iter().take(buf.len() - 1).enumerate() {
        buf[k] = *c;
    }
    let mut idx = index;
    let ok = unsafe { PickIconDlg(owner, &mut buf, Some(&mut idx)) } != 0;
    if !ok {
        return None;
    }
    let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
    Some(format!("{},{}", String::from_utf16_lossy(&buf[..n]), idx))
}
