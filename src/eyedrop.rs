//! 画面から色を取る（スポイト）。
//!
//! 始めたときの画面を写し取り、その写しを全モニターに重ねて出す。クリックが下のアプリに届かず、
//! 動いている画面でも、見えている色をそのまま取れる。
//!
//! - クリックか Enter で決める。Esc・右クリック・ほかのウィンドウへの切り替えで取り消す
//! - 矢印キーでカーソルを 1 px ずつ動かす

use std::cell::RefCell;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::ui::{self, colorref};

/// 拡大鏡に出す範囲（中央から左右上下の px 数）
const REACH: i32 = 7;
const SIDE: i32 = REACH * 2 + 1;

/// 画面の写し。
struct Snap {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    /// 全モニターを合わせた範囲（スクリーン座標）
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

impl Snap {
    fn take() -> Option<Snap> {
        unsafe {
            let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
            let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(screen);
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, HGDIOBJ(bmp.0));
            let ok = !bmp.is_invalid() && BitBlt(dc, 0, 0, w, h, screen, x, y, SRCCOPY).is_ok();
            ReleaseDC(None, screen);
            // 失敗でも Snap にして、Drop で片付ける
            let s = Snap { dc, bmp, old, x, y, w, h };
            ok.then_some(s)
        }
    }

    fn color(&self, x: i32, y: i32) -> u32 {
        let c = unsafe { GetPixel(self.dc, x.clamp(0, self.w - 1), y.clamp(0, self.h - 1)) }.0;
        (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16) & 0xFF
    }
}

impl Drop for Snap {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            let _ = DeleteObject(HGDIOBJ(self.bmp.0));
            let _ = DeleteDC(self.dc);
        }
    }
}

struct Drop1 {
    snap: Snap,
    /// カーソルの位置（写しの中の座標）
    at: (i32, i32),
    /// None: 選択中、Some(None): 取り消し
    result: Option<Option<u32>>,
}

thread_local!(static STATE: RefCell<Option<Drop1>> = const { RefCell::new(None) });

fn with<R>(f: impl FnOnce(&mut Drop1) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

/// 拡大鏡の大きさ（1 px をいくつに拡大するか、色の名前の欄の高さ）。
fn lens_size(scale: f32) -> (i32, i32) {
    ((9.0 * scale).round() as i32, (26.0 * scale).round() as i32)
}

/// 拡大鏡の場所。カーソルの右下に出し、モニター `mon` からはみ出すなら反対側に出す。
fn lens_rect(at: (i32, i32), mon: &RECT, scale: f32) -> RECT {
    let (px, bar) = lens_size(scale);
    let (w, h, gap) = (SIDE * px + 2, SIDE * px + bar + 2, (20.0 * scale).round() as i32);
    let l = if at.0 + gap + w <= mon.right { at.0 + gap } else { at.0 - gap - w };
    let t = if at.1 + gap + h <= mon.bottom { at.1 + gap } else { at.1 - gap - h };
    RECT { left: l, top: t, right: l + w, bottom: t + h }
}

/// カーソルのあるモニターの範囲（写しの中の座標）と拡大率。
fn lens_for(d: &Drop1) -> (RECT, f32) {
    let (x, y) = (d.snap.x, d.snap.y);
    unsafe {
        let mon = MonitorFromPoint(POINT { x: d.at.0 + x, y: d.at.1 + y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        let m = mi.rcMonitor;
        let (mut dx, mut dy) = (96, 96);
        let _ = windows::Win32::UI::HiDpi::GetDpiForMonitor(mon, windows::Win32::UI::HiDpi::MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let scale = dx as f32 / 96.0;
        (lens_rect(d.at, &RECT { left: m.left - x, top: m.top - y, right: m.right - x, bottom: m.bottom - y }, scale), scale)
    }
}

/// 画面の好きな所の色を選ぶ。取り消したら None。`owner` は先に隠しておく。
pub fn pick(owner: HWND) -> Option<u32> {
    unsafe {
        // 隠したウィンドウが画面から消えるのを待つ
        for _ in 0..3 {
            let _ = DwmFlush();
        }
        let snap = Snap::take()?;
        let class = w!("RSDockEyedropper");
        let hinst = ui::register_class(class, Some(proc_), WNDCLASS_STYLES(0))?;
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        let (x, y, w, h) = (snap.x, snap.y, snap.w, snap.h);
        STATE.with(|s| *s.borrow_mut() = Some(Drop1 { at: (p.x - x, p.y - y), snap, result: None }));
        let r = match CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, class, w!("スポイト"), WS_POPUP, x, y, w, h, owner, None, hinst, None) {
            Ok(hwnd) => {
                ui::run_modal(hwnd, HWND::default(), hwnd, || with(|d| d.result.is_some()).unwrap_or(true), key, || {});
                let r = with(|d| d.result).flatten().flatten();
                let _ = DestroyWindow(hwnd);
                r
            }
            Err(_) => None,
        };
        STATE.with(|s| s.borrow_mut().take());
        r
    }
}

fn finish(ok: bool) {
    with(|d| {
        if d.result.is_none() {
            d.result = Some(ok.then(|| d.snap.color(d.at.0, d.at.1)));
        }
    });
}

fn key(msg: &MSG) -> bool {
    let (dx, dy) = match msg.wParam.0 as u32 {
        0x1B => {
            finish(false);
            return true;
        }
        0x0D => {
            finish(true);
            return true;
        }
        0x25 => (-1, 0),
        0x26 => (0, -1),
        0x27 => (1, 0),
        0x28 => (0, 1),
        _ => return false,
    };
    unsafe {
        let mut p = POINT::default();
        if GetCursorPos(&mut p).is_ok() {
            let _ = SetCursorPos(p.x + dx, p.y + dy);
        }
    }
    true
}

/// カーソルが動いた: 前と今の拡大鏡の場所を描き直す。
fn moved(hwnd: HWND, at: (i32, i32)) {
    let Some((a, b)) = with(|d| {
        let a = lens_for(d).0;
        d.at = at;
        (a, lens_for(d).0)
    }) else {
        return;
    };
    unsafe {
        let _ = InvalidateRect(hwnd, Some(&a), false);
        let _ = InvalidateRect(hwnd, Some(&b), false);
    }
}

/// 写しと拡大鏡を描く。ちらつかないよう、描く範囲を裏で作ってから出す。
unsafe fn paint(hdc: HDC, rc: &RECT, d: &Drop1) {
    let (w, h) = (rc.right - rc.left, rc.bottom - rc.top);
    if w <= 0 || h <= 0 {
        return;
    }
    let dc = CreateCompatibleDC(hdc);
    let bmp = CreateCompatibleBitmap(hdc, w, h);
    let old = SelectObject(dc, HGDIOBJ(bmp.0));
    let _ = BitBlt(dc, 0, 0, w, h, d.snap.dc, rc.left, rc.top, SRCCOPY);

    let (lens, scale) = lens_for(d);
    let (px, bar) = lens_size(scale);
    let (l, t) = (lens.left - rc.left, lens.top - rc.top);
    let fill = |r: RECT, rgb: u32| {
        let b = CreateSolidBrush(colorref(rgb));
        FillRect(dc, &r, b);
        let _ = DeleteObject(HGDIOBJ(b.0));
    };
    let frame = |r: RECT, rgb: u32| {
        let b = CreateSolidBrush(colorref(rgb));
        FrameRect(dc, &r, b);
        let _ = DeleteObject(HGDIOBJ(b.0));
    };
    let (r, b) = (l + lens.right - lens.left, t + lens.bottom - lens.top);
    // 画面の外は黒
    fill(RECT { left: l, top: t, right: r, bottom: b }, 0);
    SetStretchBltMode(dc, COLORONCOLOR);
    let _ = StretchBlt(dc, l + 1, t + 1, SIDE * px, SIDE * px, d.snap.dc, d.at.0 - REACH, d.at.1 - REACH, SIDE, SIDE, SRCCOPY);
    // 中央の 1 px を囲む（どの色の上でも見えるよう白と黒）
    let c = RECT { left: l + 1 + REACH * px, top: t + 1 + REACH * px, right: l + 1 + (REACH + 1) * px, bottom: t + 1 + (REACH + 1) * px };
    frame(RECT { left: c.left - 1, top: c.top - 1, right: c.right + 1, bottom: c.bottom + 1 }, 0);
    frame(RECT { left: c.left - 2, top: c.top - 2, right: c.right + 2, bottom: c.bottom + 2 }, 0xFFFFFF);
    // 下の欄: 見本とカラーコード
    let rgb = d.snap.color(d.at.0, d.at.1);
    let top = b - 1 - bar;
    fill(RECT { left: l + 1, top, right: r - 1, bottom: b - 1 }, 0x202020);
    fill(RECT { left: l + 1, top, right: l + 1 + bar, bottom: b - 1 }, rgb);
    let font = ui::ui_font(13.0, scale);
    let of = SelectObject(dc, HGDIOBJ(font.0));
    SetBkMode(dc, TRANSPARENT);
    SetTextColor(dc, colorref(0xFFFFFF));
    let mut text: Vec<u16> = format!("#{rgb:06X}").encode_utf16().collect();
    let mut tr = RECT { left: l + 1 + bar + (8.0 * scale) as i32, top, right: r - 1, bottom: b - 1 };
    DrawTextW(dc, &mut text, &mut tr, DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX);
    SelectObject(dc, of);
    let _ = DeleteObject(HGDIOBJ(font.0));
    frame(RECT { left: l, top: t, right: r, bottom: b }, 0x808080);

    let _ = BitBlt(hdc, rc.left, rc.top, w, h, dc, 0, 0, SRCCOPY);
    SelectObject(dc, old);
    let _ = DeleteObject(HGDIOBJ(bmp.0));
    let _ = DeleteDC(dc);
}

fn point(lparam: LPARAM) -> (i32, i32) {
    ((lparam.0 & 0xFFFF) as i16 as i32, ((lparam.0 >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with(|d| paint(hdc, &ps.rcPaint, d));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SETCURSOR => {
            SetCursor(LoadCursorW(None, IDC_CROSS).unwrap_or_default());
            LRESULT(1)
        }
        WM_MOUSEMOVE => {
            moved(hwnd, point(lparam));
            LRESULT(0)
        }
        // 離したときに決める（押したときに閉じると、離した操作が下のウィンドウに届く）
        WM_LBUTTONUP => {
            moved(hwnd, point(lparam));
            finish(true);
            LRESULT(0)
        }
        WM_RBUTTONUP | WM_CLOSE | WM_DISPLAYCHANGE => {
            finish(false);
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if wparam.0 & 0xFFFF == 0 {
                finish(false);
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 拡大鏡は、モニターの四隅のどこでもモニターからはみ出さず、カーソルの px を隠さない。
    #[test]
    fn lens_stays_inside() {
        let mon = RECT { left: -1920, top: 0, right: 0, bottom: 1080 };
        for scale in [1.0, 1.5, 2.0] {
            for at in [(-1920, 0), (-1, 0), (-1920, 1079), (-1, 1079), (-960, 540)] {
                let r = lens_rect(at, &mon, scale);
                assert!(r.left >= mon.left && r.right <= mon.right && r.top >= mon.top && r.bottom <= mon.bottom, "{at:?} {r:?}");
                assert!(at.0 < r.left || at.0 >= r.right || at.1 < r.top || at.1 >= r.bottom, "{at:?} {r:?}");
            }
        }
    }
}
