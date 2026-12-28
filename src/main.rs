#![windows_subsystem = "windows"]
// thread_local の初期値はすべて const { } にしてあるが、この clippy は std の展開先で警告を出す（誤検知）ので止める
#![allow(clippy::missing_const_for_thread_local)]
//! RSDock: RocketDock の挙動を再現する Windows 用の軽量ドック。

mod colorpick;
mod config;
mod datadir;
mod debug;
mod dialogs;
mod dock;
mod eyedrop;
mod folder;
mod frame;
mod guides;
#[cfg(test)]
mod fuzz;
mod icons;
mod inikeep;
mod input;
mod launch;
mod layout;
mod log;
mod menu;
mod motion;
mod props;
mod render;
mod running;
mod settings;
mod shellitem;
mod sysint;
mod system;
mod theme;
mod tray;
mod ui;
mod words;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, LPARAM, WPARAM};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Controls::{InitCommonControlsEx, ICC_STANDARD_CLASSES, INITCOMMONCONTROLSEX};
use windows::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, DispatchMessageW, FindWindowW, GetMessageW, GetWindowThreadProcessId, PostMessageW, TranslateMessage, MSG,
};

fn main() {
    unsafe {
        // マニフェストでも指定しているが、念のため
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);

        // 二重起動しない（2 つ目がデータのフォルダやログに触らないように、いちばん先に確かめる）
        let name = icons::wide(concat!("Local\\", env!("APP_ID"), ".SingleInstance"));
        let mutex = CreateMutexW(None, true, PCWSTR(name.as_ptr()));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // 何も起きないと「起動しない」ように見えるので、起動中のドックの設定ウィンドウを開いてもらう
            if let Ok(h) = FindWindowW(w!("RSDockWindow"), None) {
                let mut pid = 0u32;
                GetWindowThreadProcessId(h, Some(&mut pid));
                let _ = AllowSetForegroundWindow(pid);
                let _ = PostMessageW(h, dock::WM_APP_SECOND, WPARAM(0), LPARAM(0));
            }
            return;
        }

        // 設定・ログ・テーマ・アイコンを置くフォルダ（exe の隣に ini があれば exe のフォルダ、無ければ AppData）
        let data_dir = datadir::get();
        log::init(data_dir.join(datadir::LOG));
        // プログラムのエラーで止まるときに、場所と理由をログに残す
        std::panic::set_hook(Box::new(|e| crate::log!("異常終了: {e}")));

        // ドラッグ＆ドロップ（IDropTarget）のため OLE で初期化する（COM の初期化も含む）
        let _ = OleInitialize(None);
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_STANDARD_CLASSES,
        });

        crate::log!("起動");
        crate::log!("データのフォルダ: {}", data_dir.display());
        match dock::create(data_dir.join(datadir::INI)) {
            Ok(hwnd) => {
                if let Some(n) = datadir::notice() {
                    crate::log!("データのフォルダの問題: {n}");
                    dock::warn(n);
                }
                if std::env::args().any(|a| a == "--settings") {
                    settings::open(hwnd);
                }
                if std::env::args().any(|a| a == "--theme-editor") {
                    settings::open_editor();
                }
                // 検証用のオプション（ふだんの起動では何もしない）
                debug::run_startup();
                let mut msg = MSG::default();
                while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                    if props::pre_translate(&msg) || settings::pre_translate(&msg) {
                        continue;
                    }
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
            Err(e) => crate::log!("ドックを作成できません: {e}"),
        }
        crate::log!("終了");
        // Direct2D・WIC などの部品は、COM を終える前に手放す（thread_local に残すと、終わったあとに解放しようとして異常終了する）
        dock::release();
        icons::release();
        OleUninitialize();
        if let Ok(m) = mutex {
            let _ = CloseHandle(m);
        }
    }
}
