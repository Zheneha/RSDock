//! タスクトレイ（通知領域）のアイコン。

use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{LoadIconMetric, LIM_SMALL};
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_SHOWTIP, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_SETVERSION, NOTIFYICONDATAW, NOTIFYICON_VERSION_4,
};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, RegisterWindowMessageW};

fn data(hwnd: HWND) -> NOTIFYICONDATAW {
    NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() }
}

/// アイコンを出す。押されたら `hwnd` に `msg` を送る。タスクバーがまだ無いとき（サインインの直後など）は false。
pub fn add(hwnd: HWND, msg: u32) -> bool {
    unsafe {
        let mut d = data(hwnd);
        d.uFlags = NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP | NIF_ICON;
        d.uCallbackMessage = msg;
        for (to, c) in d.szTip.iter_mut().zip(env!("APP_NAME").encode_utf16()) {
            *to = c;
        }
        let icon = GetModuleHandleW(None).ok().and_then(|m| LoadIconMetric(m, crate::ui::APP_ICON, LIM_SMALL).ok());
        d.hIcon = icon.unwrap_or_default();
        let ok = Shell_NotifyIconW(NIM_ADD, &d).as_bool();
        if ok {
            d.Anonymous.uVersion = NOTIFYICON_VERSION_4;
            let _ = Shell_NotifyIconW(NIM_SETVERSION, &d);
        }
        if let Some(i) = icon {
            let _ = DestroyIcon(i);
        }
        ok
    }
}

pub fn remove(hwnd: HWND) {
    unsafe {
        let _ = Shell_NotifyIconW(NIM_DELETE, &data(hwnd));
    }
}

/// タスクバーが作り直されたとき（エクスプローラーの再起動など）に届くメッセージ。アイコンを出し直す。
pub fn taskbar_created() -> u32 {
    static MSG: std::sync::OnceLock<u32> = std::sync::OnceLock::new();
    *MSG.get_or_init(|| unsafe { RegisterWindowMessageW(w!("TaskbarCreated")) })
}
