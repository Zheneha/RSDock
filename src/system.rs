//! Windows への問い合わせ（モニター、DPI、カーソル）。

use windows::Win32::Foundation::{BOOL, LPARAM, POINT, RECT, TRUE};
use windows::Win32::Graphics::Gdi::{EnumDisplayMonitors, EnumDisplaySettingsW, MonitorFromRect, DEVMODEW, ENUM_CURRENT_SETTINGS, GetMonitorInfoW, HDC, HMONITOR, MONITORINFO, MONITORINFOEXW, MONITOR_DEFAULTTONEAREST};
use windows::Win32::UI::HiDpi::{GetDpiForMonitor, MDT_EFFECTIVE_DPI};
use windows::Win32::UI::WindowsAndMessaging::{GetCursorPos, GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};

const MONITORINFOF_PRIMARY: u32 = 1;

#[derive(Clone, Copy, Debug)]
pub struct Monitor {
    pub rect: RECT,
    pub work: RECT,
    pub dpi: u32,
    pub primary: bool,
}

impl Monitor {
    pub fn scale(&self) -> f32 {
        self.dpi.max(48) as f32 / 96.0
    }
}

unsafe extern "system" fn enum_proc(h: HMONITOR, _: HDC, _: *mut RECT, lp: LPARAM) -> BOOL {
    let list = &mut *(lp.0 as *mut Vec<Monitor>);
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    if GetMonitorInfoW(h, &mut mi).as_bool() {
        let (mut dx, mut dy) = (96u32, 96u32);
        if GetDpiForMonitor(h, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).is_err() {
            dx = 96;
        }
        list.push(Monitor {
            rect: mi.rcMonitor,
            work: mi.rcWork,
            dpi: dx,
            primary: mi.dwFlags & MONITORINFOF_PRIMARY != 0,
        });
    }
    TRUE
}

/// 接続中のモニター。プライマリが先頭、残りは左上から順。
pub fn monitors() -> Vec<Monitor> {
    let mut list: Vec<Monitor> = Vec::new();
    unsafe {
        let _ = EnumDisplayMonitors(None, None, Some(enum_proc), LPARAM(&mut list as *mut _ as isize));
    }
    list.sort_by_key(|m| (!m.primary, m.rect.left, m.rect.top));
    list
}

/// モニターのリフレッシュレート（Hz）。
pub fn refresh_rate(m: &Monitor) -> Option<u32> {
    unsafe {
        let h = MonitorFromRect(&m.rect, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFOEXW::default();
        mi.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if !GetMonitorInfoW(h, &mut mi.monitorInfo).as_bool() {
            return None;
        }
        let mut dm = DEVMODEW { dmSize: std::mem::size_of::<DEVMODEW>() as u16, ..Default::default() };
        let ok = EnumDisplaySettingsW(windows::core::PCWSTR(mi.szDevice.as_ptr()), ENUM_CURRENT_SETTINGS, &mut dm).as_bool();
        // 0 と 1 は「既定の値」の意味で、数字ではない
        (ok && dm.dmDisplayFrequency > 1).then_some(dm.dmDisplayFrequency)
    }
}

/// 番号のモニター。無ければプライマリ。
pub fn pick_monitor(index: usize) -> Monitor {
    let list = monitors();
    if let Some(m) = list.get(index).or(list.first()) {
        return *m;
    }
    let (w, h) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let r = RECT { left: 0, top: 0, right: w, bottom: h };
    Monitor { rect: r, work: r, dpi: 96, primary: true }
}

/// いま処理しているメッセージが起きたときのカーソルの位置（スクリーン座標）。
/// 処理が遅れている間にカーソルが動いても、クリックした位置が変わらない。
pub fn message_pos() -> (i32, i32) {
    let p = unsafe { windows::Win32::UI::WindowsAndMessaging::GetMessagePos() };
    ((p & 0xFFFF) as i16 as i32, (p >> 16) as i16 as i32)
}

/// マウスの左右どちらかのボタンが、いま押されているか（左右の入れ替えの設定によらない）。
pub fn button_down() -> bool {
    use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_LBUTTON, VK_RBUTTON};
    [VK_LBUTTON, VK_RBUTTON].iter().any(|k| unsafe { GetAsyncKeyState(k.0 as i32) } as u16 & 0x8000 != 0)
}

pub fn cursor() -> (i32, i32) {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    (pt.x, pt.y)
}
