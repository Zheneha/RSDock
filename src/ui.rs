//! WinUI 風の自前描画 UI の部品。
//!
//! - 配色は Windows の「アプリ モード」（ライト／ダーク）に合わせる。強調の色はアプリのアイコンの紫に固定する
//! - Direct2D（ソフトウェア描画）でメモリ DC に描き、BitBlt でウィンドウに出す
//! - 座標はすべて 96DPI 基準の論理 px（DIP）。拡大率は `Gfx::begin` で渡す

use std::cell::Cell;
use std::collections::HashMap;
use std::ffi::c_void;

use windows::core::{w, PCWSTR};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dwm::{
    DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::GetCurrentThreadId;
use windows::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_DWORD};
use windows::Win32::UI::HiDpi::{AdjustWindowRectExForDpi, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, ReleaseCapture, SetCapture, SetFocus, TrackMouseEvent, TME_LEAVE, TRACKMOUSEEVENT, VK_DOWN, VK_ESCAPE, VK_RETURN, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::icons::IconImage;
use crate::layout::RectF;

// ---------------------------------------------------------------------------
// 配色

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Palette {
    pub dark: bool,
    /// ウィンドウの背景
    pub bg: u32,
    /// 設定カード
    pub card: u32,
    pub card_border: u32,
    pub divider: u32,
    pub text: u32,
    pub text2: u32,
    pub text3: u32,
    /// ボタンやコンボボックスの面
    pub ctl: u32,
    pub ctl_hover: u32,
    pub ctl_press: u32,
    pub ctl_border: u32,
    pub ctl_border_bottom: u32,
    /// ナビなど、背景のない部品のホバー
    pub subtle_hover: u32,
    pub subtle_press: u32,
    /// スライダーの溝、トグルの枠
    pub strong: u32,
    pub thumb: u32,
    pub input_bg: u32,
    pub popup: u32,
    pub accent: u32,
    pub accent_hover: u32,
    pub on_accent: u32,
}

fn mix(a: u32, b: u32, t: f32) -> u32 {
    let ch = |s: u32| -> u32 {
        let x = ((a >> s) & 0xFF) as f32;
        let y = ((b >> s) & 0xFF) as f32;
        ((x + (y - x) * t).round() as u32).min(255) << s
    };
    ch(16) | ch(8) | ch(0)
}

pub fn reg_dword(sub: PCWSTR, name: PCWSTR) -> Option<u32> {
    let mut v = 0u32;
    let mut size = 4u32;
    let r = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, sub, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut size))
    };
    r.is_ok().then_some(v)
}

/// ウィンドウクラスを登録する（カーソルは矢印）。同じクラスの 2 回目以降の登録は失敗するが、内容は同じなので気にしなくてよい。
/// 戻り値はこのアプリのモジュール（CreateWindowExW に渡す）。
/// exe に埋め込んだアプリのアイコン（build.rs が番号 1 で入れる）
pub const APP_ICON: PCWSTR = PCWSTR(std::ptr::without_provenance(1));

pub fn register_class(class: PCWSTR, proc_: WNDPROC, style: WNDCLASS_STYLES) -> Option<HMODULE> {
    unsafe {
        let hinst = GetModuleHandleW(None).ok()?;
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style,
            lpfnWndProc: proc_,
            hInstance: hinst.into(),
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
            hIcon: LoadIconW(hinst, APP_ICON).unwrap_or_default(),
            ..Default::default()
        };
        RegisterClassExW(&wc);
        Some(hinst)
    }
}

/// `hwnd` をモーダルで表示する。持ち主を無効にして表示し、`done` が true を返すまでメッセージを回す。
/// `key` は WM_KEYDOWN を先に見る処理（true で処理済み）、`after` はメッセージを 1 つ処理するたびに呼ぶ処理。
/// 終わったら持ち主を有効に戻して手前に出す（`hwnd` の破棄は呼び出し側で行う）。
pub fn run_modal(hwnd: HWND, owner: HWND, focus: HWND, mut done: impl FnMut() -> bool, mut key: impl FnMut(&MSG) -> bool, mut after: impl FnMut()) {
    unsafe {
        if !owner.is_invalid() {
            let _ = EnableWindow(owner, false);
        }
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(focus);
        let mut msg = MSG::default();
        while !done() {
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if msg.message == WM_KEYDOWN && key(&msg) {
                after();
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
            after();
        }
        if !owner.is_invalid() {
            let _ = EnableWindow(owner, true);
            let _ = SetForegroundWindow(owner);
        }
    }
}

/// 状態を 1 つしか持たない画面を、重ねて開かないための印。持っている間は、次の `enter` が None になる。
pub struct Once(&'static std::thread::LocalKey<Cell<bool>>);

impl Once {
    pub fn enter(open: &'static std::thread::LocalKey<Cell<bool>>) -> Option<Once> {
        // 断るときに Once を作ると、捨てたときに相手の印を消してしまう
        if open.replace(true) { None } else { Some(Once(open)) }
    }
}

impl Drop for Once {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// モニターの作業領域（タスクバーを除く範囲）。
pub fn work_area(mon: HMONITOR) -> RECT {
    let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
    let _ = unsafe { GetMonitorInfoW(mon, &mut mi) };
    mi.rcWork
}

/// 設計の大きさ（`w`×`h` DIP）が作業領域に入るように、DPI の倍率を必要なら縮める。
/// 縮めたときは、文字も部品もまとめて小さく描く（OK・キャンセルが画面の外に出ないように）。
pub fn fit_scale(dpi: u32, w: f32, h: f32, work: RECT, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE) -> f32 {
    let s = dpi.max(96) as f32 / 96.0;
    let (fw, fh) = frame_size(0, 0, style, ex, dpi);
    let aw = (work.right - work.left - fw) as f32;
    let ah = (work.bottom - work.top - fh) as f32;
    fit(s, w, h, aw, ah)
}

/// `fit_scale` の計算部分（テスト用に分けてある）。半分より小さくはしない。
fn fit(s: f32, w: f32, h: f32, aw: f32, ah: f32) -> f32 {
    s.min(aw / w).min(ah / h).max(s * 0.5)
}

/// WM_DPICHANGED で提案された位置 `sug` を、大きさ `w`×`h` のウィンドウの位置に直す。
/// ふだんは作業領域に収める。ドラッグ中に収めるとカーソルからずれるので、つかんだ所を保つだけにする。
pub fn dpi_pos(sug: &RECT, work: &RECT, w: i32, h: i32) -> (i32, i32) {
    let mut gi = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let moving = unsafe { GetGUIThreadInfo(GetCurrentThreadId(), &mut gi) }.is_ok() && gi.flags.contains(GUI_INMOVESIZE);
    let mut c = POINT::default();
    if moving && unsafe { GetCursorPos(&mut c) }.is_ok() {
        return (keep_grip(c.x, sug.left, sug.right - sug.left, w), sug.top);
    }
    (sug.left.clamp(work.left, (work.right - w).max(work.left)), sug.top.clamp(work.top, (work.bottom - h).max(work.top)))
}

/// 幅が `old_w` から `w` に変わっても、カーソルがウィンドウの幅の同じ割合の所に残る左端。
fn keep_grip(cursor: i32, left: i32, old_w: i32, w: i32) -> i32 {
    cursor - ((cursor - left) as i64 * w as i64 / old_w.max(1) as i64) as i32
}

/// WM_DPICHANGED を受けたウィンドウを、新しい DPI に合わせて大きさを変え、作業領域に収める。
/// `w`×`h` は中の設計の大きさ（DIP）。新しい倍率を返す。
pub fn dpi_changed(hwnd: HWND, wparam: WPARAM, lparam: LPARAM, w: f32, h: f32) -> f32 {
    unsafe {
        let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
        let sug = *(lparam.0 as *const RECT);
        let style = WINDOW_STYLE(GetWindowLongW(hwnd, GWL_STYLE) as u32);
        let ex = WINDOW_EX_STYLE(GetWindowLongW(hwnd, GWL_EXSTYLE) as u32);
        let work = work_area(MonitorFromRect(&sug, MONITOR_DEFAULTTONEAREST));
        let s = fit_scale(dpi, w, h, work, style, ex);
        let (ww, wh) = frame_size((w * s).round() as i32, (h * s).round() as i32, style, ex, dpi);
        let (x, y) = dpi_pos(&sug, &work, ww, wh);
        let _ = SetWindowPos(hwnd, None, x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);
        let _ = InvalidateRect(hwnd, None, false);
        s
    }
}

/// 入力欄（ネイティブの EDIT）の種類。
pub const ES_RIGHT: u32 = 0x0002;
const ES_AUTOHSCROLL: u32 = 0x0080;
const EM_LIMITTEXT: u32 = 0x00C5;

/// 入力欄の文字と地の色を決める（WM_CTLCOLOREDIT で呼ぶ）。
pub fn edit_colors(hdc: HDC, pal: &Palette, focused: bool) {
    unsafe {
        SetTextColor(hdc, colorref(pal.text));
        SetBkColor(hdc, colorref(if focused { pal.input_bg } else { pal.ctl }));
    }
}

/// 入力欄（ネイティブの EDIT。枠はこちらで描く）を作る。横にスクロールする 1 行の欄。
/// `id` は子ウィンドウの ID、`style` は足すスタイル（`WS_VISIBLE`、`WS_TABSTOP`、`ES_RIGHT` など）、
/// `rect` は親のクライアント座標（物理 px）。`font` と `limit`（文字数の上限）は指定したときだけ設定する。
pub fn create_edit(parent: HWND, id: usize, style: WINDOW_STYLE, rect: (i32, i32, i32, i32), text: &str, font: Option<HFONT>, limit: Option<usize>) -> HWND {
    unsafe {
        let hinst = HINSTANCE(GetWindowLongPtrW(parent, GWLP_HINSTANCE) as *mut c_void);
        let t: Vec<u16> = text.encode_utf16().chain(std::iter::once(0)).collect();
        let e = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            PCWSTR(t.as_ptr()),
            WS_CHILD | style | WINDOW_STYLE(ES_AUTOHSCROLL),
            rect.0,
            rect.1,
            rect.2,
            rect.3,
            parent,
            HMENU(id as *mut c_void),
            hinst,
            None,
        )
        .unwrap_or_default();
        if let Some(f) = font {
            SendMessageW(e, WM_SETFONT, WPARAM(f.0 as usize), LPARAM(1));
        }
        if let Some(n) = limit {
            SendMessageW(e, EM_LIMITTEXT, WPARAM(n), LPARAM(0));
        }
        e
    }
}

/// 入力欄などのウィンドウの文字を書き換える。
pub fn set_text(h: HWND, s: &str) {
    let w = crate::icons::wide(s);
    unsafe {
        let _ = SetWindowTextW(h, PCWSTR(w.as_ptr()));
    }
}

/// 入力欄などのウィンドウの文字を読む。
pub fn get_text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h);
        let mut buf = vec![0u16; n as usize + 1];
        let got = GetWindowTextW(h, &mut buf);
        String::from_utf16_lossy(&buf[..got.max(0) as usize])
    }
}

/// 0xRRGGBB を GDI の色にする。
pub fn colorref(rgb: u32) -> COLORREF {
    COLORREF(((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF))
}

/// UI の文字のフォント（Yu Gothic UI、`size` DIP）。使い終わったら DeleteObject する。
pub fn ui_font(size: f32, scale: f32) -> HFONT {
    unsafe {
        CreateFontW(
            -((size * scale).round() as i32),
            0,
            0,
            0,
            FW_NORMAL.0 as i32,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (DEFAULT_PITCH.0 | FF_DONTCARE.0) as u32,
            w!("Yu Gothic UI"),
        )
    }
}

/// 中の大きさ（物理 px）から、枠とタイトルバーを含むウィンドウ全体の大きさを求める。
pub fn frame_size(cw: i32, ch: i32, style: WINDOW_STYLE, ex: WINDOW_EX_STYLE, dpi: u32) -> (i32, i32) {
    let mut r = RECT { left: 0, top: 0, right: cw, bottom: ch };
    let _ = unsafe { AdjustWindowRectExForDpi(&mut r, style, false, ex, dpi) };
    (r.right - r.left, r.bottom - r.top)
}

/// 強調の色。アイコンの紫（0x6C65FF）を、文字として読める濃さに寄せたもの（ダークは明るめ、ライトは濃いめ）。
const ACCENT_DARK: u32 = 0x9A95FF;
const ACCENT_LIGHT: u32 = 0x5A52E6;

/// アプリの配色の設定（0 = Windows に合わせる、1 = ライト、2 = ダーク）。
static MODE: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

/// アプリの配色の設定を変える（設定を読み込んだとき・変えたときに呼ぶ）。
pub fn set_mode(m: crate::config::UiTheme) {
    let v = match m {
        crate::config::UiTheme::System => 0,
        crate::config::UiTheme::Light => 1,
        crate::config::UiTheme::Dark => 2,
    };
    MODE.store(v, std::sync::atomic::Ordering::Relaxed);
}

pub fn palette() -> Palette {
    // 検証用: 環境変数 RSDOCK_UI=light / dark で配色を固定できる
    let dark = match std::env::var("RSDOCK_UI").as_deref() {
        Ok("light") => false,
        Ok("dark") => true,
        _ => match MODE.load(std::sync::atomic::Ordering::Relaxed) {
            1 => false,
            2 => true,
            _ => reg_dword(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("AppsUseLightTheme")) == Some(0),
        },
    };
    let accent = if dark { ACCENT_DARK } else { ACCENT_LIGHT };
    if dark {
        Palette {
            dark,
            bg: 0x202020,
            card: 0x2B2B2B,
            card_border: 0x1D1D1D,
            divider: 0x1D1D1D,
            text: 0xFFFFFF,
            text2: 0xCFCFCF,
            text3: 0x787878,
            // Windows の設定と同じく、カード（0x2B2B2B）の上で白を 6% 重ねた面にする
            ctl: 0x373737,
            ctl_hover: 0x3D3D3D,
            ctl_press: 0x323232,
            ctl_border: 0x424242,
            ctl_border_bottom: 0x3A3A3A,
            subtle_hover: 0x2D2D2D,
            subtle_press: 0x292929,
            strong: 0x9F9F9F,
            thumb: 0x454545,
            input_bg: 0x1F1F1F,
            popup: 0x2C2C2C,
            accent,
            accent_hover: mix(accent, 0x202020, 0.1),
            on_accent: 0x000000,
        }
    } else {
        Palette {
            dark,
            bg: 0xF3F3F3,
            card: 0xFBFBFB,
            card_border: 0xE5E5E5,
            divider: 0xEAEAEA,
            text: 0x1B1B1B,
            text2: 0x5F5F5F,
            text3: 0xA0A0A0,
            ctl: 0xFDFDFD,
            ctl_hover: 0xF6F6F6,
            ctl_press: 0xF2F2F2,
            ctl_border: 0xE5E5E5,
            ctl_border_bottom: 0xCCCCCC,
            subtle_hover: 0xEAEAEA,
            subtle_press: 0xEDEDED,
            strong: 0x8A8A8A,
            thumb: 0xFFFFFF,
            input_bg: 0xFFFFFF,
            popup: 0xF9F9F9,
            accent,
            accent_hover: mix(accent, 0xF3F3F3, 0.1),
            on_accent: 0xFFFFFF,
        }
    }
}

/// タイトルバーをダーク／ライトに合わせる。
pub fn apply_titlebar(hwnd: HWND, dark: bool) {
    let v: i32 = dark as i32;
    unsafe {
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_USE_IMMERSIVE_DARK_MODE, &v as *const i32 as *const c_void, 4);
    }
}

// ---------------------------------------------------------------------------
// 描画

#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Center,
    Right,
}

pub struct Gfx {
    factory: ID2D1Factory,
    dw: IDWriteFactory,
    rt: Option<ID2D1DCRenderTarget>,
    brush: Option<ID2D1SolidColorBrush>,
    dash: Option<ID2D1StrokeStyle>,
    mem_dc: HDC,
    dib: HBITMAP,
    old: HGDIOBJ,
    cap: (i32, i32),
    fmts: HashMap<(u32, bool, bool), IDWriteTextFormat>,
    icon_family: PCWSTR,
    /// レンダーターゲットを作り直すたびに増える（ビットマップの作り直しの判定用）
    pub generation: u64,
}

fn col(rgb: u32, a: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a,
    }
}

fn d2r(r: &RectF) -> D2D_RECT_F {
    D2D_RECT_F { left: r.l, top: r.t, right: r.r, bottom: r.b }
}

impl Gfx {
    pub fn new() -> Option<Gfx> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dw: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            // アイコン用のフォント（Windows 11 は Segoe Fluent Icons、10 は Segoe MDL2 Assets）
            let mut icon_family = w!("Segoe MDL2 Assets");
            let mut coll: Option<IDWriteFontCollection> = None;
            if dw.GetSystemFontCollection(&mut coll, false).is_ok() {
                if let Some(c) = coll {
                    let mut idx = 0u32;
                    let mut exists = BOOL(0);
                    if c.FindFamilyName(w!("Segoe Fluent Icons"), &mut idx, &mut exists).is_ok() && exists.as_bool() {
                        icon_family = w!("Segoe Fluent Icons");
                    }
                }
            }
            let props = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_FLAT,
                endCap: D2D1_CAP_STYLE_FLAT,
                dashCap: D2D1_CAP_STYLE_FLAT,
                lineJoin: D2D1_LINE_JOIN_MITER,
                miterLimit: 10.0,
                dashStyle: D2D1_DASH_STYLE_DASH,
                dashOffset: 0.0,
            };
            let dash = factory.CreateStrokeStyle(&props, None).ok();
            Some(Gfx {
                factory,
                dw,
                rt: None,
                brush: None,
                dash,
                mem_dc: CreateCompatibleDC(None),
                dib: HBITMAP::default(),
                old: HGDIOBJ::default(),
                cap: (0, 0),
                fmts: HashMap::new(),
                icon_family,
                generation: 0,
            })
        }
    }

    fn ensure(&mut self, w: i32, h: i32) -> bool {
        unsafe {
            if self.rt.is_none() {
                let props = D2D1_RENDER_TARGET_PROPERTIES {
                    r#type: D2D1_RENDER_TARGET_TYPE_SOFTWARE,
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_IGNORE },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    usage: D2D1_RENDER_TARGET_USAGE_NONE,
                    minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
                };
                let Ok(rt) = self.factory.CreateDCRenderTarget(&props) else { return false };
                rt.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
                self.brush = rt.CreateSolidColorBrush(&col(0, 1.0), None).ok();
                self.rt = Some(rt);
                self.generation += 1;
            }
            if w > self.cap.0 || h > self.cap.1 || self.dib.is_invalid() {
                let cw = w.max(self.cap.0).max(1);
                let ch = h.max(self.cap.1).max(1);
                let Some((dib, _)) = crate::render::create_dib(self.mem_dc, cw, ch) else { return false };
                let prev = SelectObject(self.mem_dc, HGDIOBJ(dib.0));
                if self.dib.is_invalid() {
                    self.old = prev;
                } else {
                    let _ = DeleteObject(HGDIOBJ(self.dib.0));
                }
                self.dib = dib;
                self.cap = (cw, ch);
            }
        }
        true
    }

    /// 描画を始める。`w`・`h` は物理 px、`scale` は拡大率（1.0 = 96DPI）。
    pub fn begin(&mut self, w: i32, h: i32, scale: f32, bg: u32) -> bool {
        if !self.ensure(w, h) {
            return false;
        }
        let Some(rt) = self.rt.as_ref() else { return false };
        unsafe {
            if rt.BindDC(self.mem_dc, &RECT { left: 0, top: 0, right: w, bottom: h }).is_err() {
                return false;
            }
            rt.SetDpi(96.0 * scale, 96.0 * scale);
            rt.BeginDraw();
            rt.SetTransform(&Matrix3x2::identity());
            rt.Clear(Some(&col(bg, 1.0)));
        }
        true
    }

    /// 描画を終えて `hdc` に写す。
    pub fn end(&mut self, hdc: HDC, w: i32, h: i32) {
        let Some(rt) = self.rt.as_ref() else { return };
        unsafe {
            if rt.EndDraw(None, None).is_err() {
                self.rt = None;
                self.brush = None;
                return;
            }
            let _ = BitBlt(hdc, 0, 0, w, h, self.mem_dc, 0, 0, SRCCOPY);
        }
    }

    fn br(&self, rgb: u32, a: f32) -> Option<&ID2D1SolidColorBrush> {
        let b = self.brush.as_ref()?;
        unsafe { b.SetColor(&col(rgb, a)) };
        Some(b)
    }

    pub fn fill(&self, r: &RectF, radius: f32, rgb: u32) {
        self.fill_a(r, radius, rgb, 1.0);
    }

    pub fn fill_a(&self, r: &RectF, radius: f32, rgb: u32, a: f32) {
        let (Some(rt), Some(b)) = (self.rt.as_ref(), self.br(rgb, a)) else { return };
        unsafe {
            if radius > 0.0 {
                rt.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: d2r(r), radiusX: radius, radiusY: radius }, b);
            } else {
                rt.FillRectangle(&d2r(r), b);
            }
        }
    }

    /// 内側に `width` の線を引く。
    pub fn stroke(&self, r: &RectF, radius: f32, rgb: u32, width: f32) {
        let (Some(rt), Some(b)) = (self.rt.as_ref(), self.br(rgb, 1.0)) else { return };
        let h = width / 2.0;
        let rr = D2D1_ROUNDED_RECT {
            rect: D2D_RECT_F { left: r.l + h, top: r.t + h, right: r.r - h, bottom: r.b - h },
            radiusX: (radius - h).max(0.0),
            radiusY: (radius - h).max(0.0),
        };
        unsafe { rt.DrawRoundedRectangle(&rr, b, width, None) };
    }

    pub fn circle(&self, cx: f32, cy: f32, rad: f32, rgb: u32) {
        let (Some(rt), Some(b)) = (self.rt.as_ref(), self.br(rgb, 1.0)) else { return };
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rad, radiusY: rad };
        unsafe { rt.FillEllipse(&e, b) };
    }

    pub fn circle_stroke(&self, cx: f32, cy: f32, rad: f32, rgb: u32, width: f32) {
        let (Some(rt), Some(b)) = (self.rt.as_ref(), self.br(rgb, 1.0)) else { return };
        let e = D2D1_ELLIPSE { point: D2D_POINT_2F { x: cx, y: cy }, radiusX: rad - width / 2.0, radiusY: rad - width / 2.0 };
        unsafe { rt.DrawEllipse(&e, b, width, None) };
    }

    pub fn line(&self, p0: (f32, f32), p1: (f32, f32), rgb: u32, width: f32, dashed: bool) {
        let (Some(rt), Some(b)) = (self.rt.as_ref(), self.br(rgb, 1.0)) else { return };
        let style = if dashed { self.dash.as_ref() } else { None };
        unsafe { rt.DrawLine(D2D_POINT_2F { x: p0.0, y: p0.1 }, D2D_POINT_2F { x: p1.0, y: p1.1 }, b, width, style) };
    }

    pub fn clip(&self, r: &RectF) {
        if let Some(rt) = self.rt.as_ref() {
            unsafe { rt.PushAxisAlignedClip(&d2r(r), D2D1_ANTIALIAS_MODE_ALIASED) };
        }
    }

    pub fn unclip(&self) {
        if let Some(rt) = self.rt.as_ref() {
            unsafe { rt.PopAxisAlignedClip() };
        }
    }

    fn fmt(&mut self, size: f32, bold: bool, icon: bool) -> Option<IDWriteTextFormat> {
        let key = ((size * 10.0) as u32, bold, icon);
        if let Some(f) = self.fmts.get(&key) {
            return Some(f.clone());
        }
        let family = if icon { self.icon_family } else { w!("Segoe UI Variable Text") };
        let weight = if bold { DWRITE_FONT_WEIGHT_SEMI_BOLD } else { DWRITE_FONT_WEIGHT_NORMAL };
        let f = unsafe {
            self.dw
                .CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("ja-jp"))
                .ok()?
        };
        self.fmts.insert(key, f.clone());
        Some(f)
    }

    #[allow(clippy::too_many_arguments)]
    fn layout(&mut self, s: &str, size: f32, bold: bool, icon: bool, maxw: f32, maxh: f32, wrap: bool) -> Option<IDWriteTextLayout> {
        let f = self.fmt(size, bold, icon)?;
        let t: Vec<u16> = s.encode_utf16().collect();
        unsafe {
            let l = self.dw.CreateTextLayout(&t, &f, maxw.max(1.0), maxh.max(1.0)).ok()?;
            let _ = l.SetWordWrapping(if wrap { DWRITE_WORD_WRAPPING_WRAP } else { DWRITE_WORD_WRAPPING_NO_WRAP });
            Some(l)
        }
    }

    /// 1 行の文字を、`r` の中で縦中央に描く。
    pub fn text(&mut self, s: &str, r: &RectF, size: f32, bold: bool, rgb: u32, align: Align) {
        let Some(l) = self.layout(s, size, bold, false, r.w(), r.h(), false) else { return };
        self.draw_layout(&l, r, rgb, align, true);
    }

    /// 折り返して上から描き、使った高さを返す。
    pub fn text_wrap(&mut self, s: &str, r: &RectF, size: f32, rgb: u32) -> f32 {
        let Some(l) = self.layout(s, size, false, false, r.w(), 10000.0, true) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        let rr = RectF::new(r.l, r.t, r.r, r.t + m.height + 2.0);
        self.draw_layout(&l, &rr, rgb, Align::Left, false);
        m.height
    }

    /// 幅 `w` で折り返したときの高さ。
    pub fn measure_wrap(&mut self, s: &str, w: f32, size: f32) -> f32 {
        let Some(l) = self.layout(s, size, false, false, w, 10000.0, true) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.height
    }

    pub fn measure(&mut self, s: &str, size: f32, bold: bool) -> f32 {
        let Some(l) = self.layout(s, size, bold, false, 10000.0, 100.0, false) else { return 0.0 };
        let mut m = DWRITE_TEXT_METRICS::default();
        unsafe {
            let _ = l.GetMetrics(&mut m);
        }
        m.widthIncludingTrailingWhitespace
    }

    /// アイコンフォントの 1 文字を `r` の中央に描く。
    pub fn glyph(&mut self, ch: char, r: &RectF, size: f32, rgb: u32) {
        let Some(l) = self.layout(&ch.to_string(), size, false, true, r.w(), r.h(), false) else { return };
        self.draw_layout(&l, r, rgb, Align::Center, true);
    }

    fn draw_layout(&self, l: &IDWriteTextLayout, r: &RectF, rgb: u32, align: Align, vcenter: bool) {
        let (Some(rt), Some(b)) = (self.rt.as_ref(), self.br(rgb, 1.0)) else { return };
        unsafe {
            let a = match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Center => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            };
            let _ = l.SetTextAlignment(a);
            if vcenter {
                let _ = l.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER);
            }
            rt.DrawTextLayout(D2D_POINT_2F { x: r.l, y: r.t }, l, b, D2D1_DRAW_TEXT_OPTIONS_CLIP | D2D1_DRAW_TEXT_OPTIONS_ENABLE_COLOR_FONT);
        }
    }

    pub fn bitmap(&mut self, img: &IconImage) -> Option<ID2D1Bitmap> {
        let rt = self.rt.as_ref()?;
        let props = D2D1_BITMAP_PROPERTIES {
            pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
            dpiX: 96.0,
            dpiY: 96.0,
        };
        if !img.valid() {
            return None;
        }
        unsafe {
            rt.CreateBitmap(D2D_SIZE_U { width: img.w, height: img.h }, Some(img.data.as_ptr() as *const c_void), img.w * 4, &props)
                .ok()
        }
    }

    /// ビットマップを描く。`nearest` なら拡大しても補間しない（9 分割の境目を見やすくする）。
    pub fn draw_bitmap(&self, b: &ID2D1Bitmap, r: &RectF, nearest: bool) {
        let Some(rt) = self.rt.as_ref() else { return };
        let mode = if nearest { D2D1_BITMAP_INTERPOLATION_MODE_NEAREST_NEIGHBOR } else { D2D1_BITMAP_INTERPOLATION_MODE_LINEAR };
        unsafe { rt.DrawBitmap(b, Some(&d2r(r)), 1.0, mode, None) };
    }
}

impl Drop for Gfx {
    fn drop(&mut self) {
        unsafe {
            if !self.dib.is_invalid() {
                SelectObject(self.mem_dc, self.old);
                let _ = DeleteObject(HGDIOBJ(self.dib.0));
            }
            let _ = DeleteDC(self.mem_dc);
        }
    }
}

// ---------------------------------------------------------------------------
// 部品

/// 部品の状態
#[derive(Clone, Copy, Default)]
pub struct St {
    pub hover: bool,
    pub press: bool,
    pub disabled: bool,
}

/// Windows の WM_MOUSELEAVE（TrackMouseEvent で頼むと届く）
pub const WM_MOUSELEAVE: u32 = 0x02A3;

/// マウスを合わせた部品と、押している部品。ウィンドウごとに 1 つ持つ。
pub struct Pointer<T> {
    pub hover: Option<T>,
    pub press: Option<T>,
    /// WM_MOUSELEAVE を頼んであるか
    tracking: bool,
}

impl<T> Default for Pointer<T> {
    fn default() -> Self {
        Pointer { hover: None, press: None, tracking: false }
    }
}

impl<T: Copy + PartialEq> Pointer<T> {
    /// 部品 `hover` にマウスを合わせた状態（プレビュー用）。
    pub fn over(hover: Option<T>) -> Self {
        Pointer { hover, ..Default::default() }
    }

    /// 部品 `t` の描画に使う状態。押した見た目は、押した部品の上にいる間だけ。
    pub fn st(&self, t: T) -> St {
        St { hover: self.hover == Some(t), press: self.press == Some(t) && self.hover == Some(t), disabled: false }
    }

    /// マウスが動いた。合わせた部品が変わったら true（描き直す）。
    pub fn move_to(&mut self, at: Option<T>) -> bool {
        std::mem::replace(&mut self.hover, at) != at
    }

    /// マウスがウィンドウから出たら WM_MOUSELEAVE が届くようにする（WM_MOUSEMOVE で呼ぶ）。
    pub fn track(&mut self, hwnd: HWND) {
        if !std::mem::replace(&mut self.tracking, true) {
            let mut tme = TRACKMOUSEEVENT { cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: hwnd, dwHoverTime: 0 };
            unsafe {
                let _ = TrackMouseEvent(&mut tme);
            }
        }
    }

    /// WM_MOUSELEAVE が届いた。`keep` なら、合わせた部品をそのまま残す（ドラッグ中）。変わったら true。
    pub fn leave(&mut self, keep: bool) -> bool {
        self.tracking = false;
        !keep && self.hover.take().is_some()
    }

    /// 押した。押した位置で決める（直前にマウスが動いていなくても、正しい部品を押す）。
    pub fn down(&mut self, at: Option<T>) {
        self.hover = at;
        self.press = at;
    }

    /// 離した。押した部品の上で離したら、その部品を返す。
    /// ReleaseCapture で WM_CAPTURECHANGED が来るので、その前に呼ぶ。
    pub fn up(&mut self, at: Option<T>) -> Option<T> {
        self.press.take().filter(|p| at == Some(*p))
    }
}

pub const CHEVRON_DOWN: char = '\u{E70D}';

fn face(p: &Palette, st: St) -> u32 {
    if st.disabled {
        p.ctl
    } else if st.press {
        p.ctl_press
    } else if st.hover {
        p.ctl_hover
    } else {
        p.ctl
    }
}

/// 標準ボタンやコンボボックスの面と枠。
fn control_face(g: &Gfx, p: &Palette, r: &RectF, st: St) {
    g.fill(r, 4.0, p.ctl_border_bottom);
    let inner = RectF::new(r.l, r.t, r.r, r.b - 1.0);
    g.fill(&inner, 4.0, p.ctl_border);
    g.fill(&RectF::new(r.l + 1.0, r.t + 1.0, r.r - 1.0, r.b - 1.0), 3.0, face(p, st));
}

pub fn button(g: &mut Gfx, p: &Palette, r: &RectF, text: &str, accent: bool, st: St) {
    if accent && !st.disabled {
        let c = if st.press { mix(p.accent, p.bg, 0.2) } else if st.hover { p.accent_hover } else { p.accent };
        g.fill(r, 4.0, c);
        g.text(text, r, 14.0, false, p.on_accent, Align::Center);
    } else {
        control_face(g, p, r, st);
        let c = if st.disabled { p.text3 } else if st.press { p.text2 } else { p.text };
        g.text(text, r, 14.0, false, c, Align::Center);
    }
}

pub fn button_width(g: &mut Gfx, text: &str) -> f32 {
    (g.measure(text, 14.0, false) + 40.0).max(96.0).ceil()
}

pub fn combo(g: &mut Gfx, p: &Palette, r: &RectF, text: &str, st: St) {
    control_face(g, p, r, st);
    let c = if st.disabled { p.text3 } else { p.text };
    g.text(text, &RectF::new(r.l + 12.0, r.t, r.r - 36.0, r.b), 14.0, false, c, Align::Left);
    g.glyph(CHEVRON_DOWN, &RectF::new(r.r - 32.0, r.t, r.r - 12.0, r.b), 12.0, if st.disabled { p.text3 } else { p.text2 });
}

/// トグルスイッチ（`r` は 40x20 のつまみの溝）。
pub fn toggle(g: &mut Gfx, p: &Palette, r: &RectF, on: bool, st: St) {
    let cy = (r.t + r.b) / 2.0;
    let knob = if st.press || st.hover { 7.0 } else { 6.0 };
    if st.disabled {
        g.stroke(r, 10.0, p.text3, 1.0);
        g.circle(if on { r.r - 10.0 } else { r.l + 10.0 }, cy, 6.0, p.text3);
        return;
    }
    if on {
        g.fill(r, 10.0, if st.hover { p.accent_hover } else { p.accent });
        g.circle(r.r - 10.0, cy, knob, p.on_accent);
    } else {
        if st.hover {
            g.fill(r, 10.0, p.subtle_hover);
        }
        g.stroke(r, 10.0, p.strong, 1.0);
        g.circle(r.l + 10.0, cy, knob, p.text2);
    }
}

/// チェックボックス（`r` は 20x20 の箱）。
pub fn checkbox(g: &mut Gfx, p: &Palette, r: &RectF, on: bool, st: St) {
    if on && !st.disabled {
        g.fill(r, 4.0, if st.press { mix(p.accent, p.bg, 0.2) } else if st.hover { p.accent_hover } else { p.accent });
        g.glyph('\u{E73E}', r, 12.0, p.on_accent);
    } else {
        if st.hover && !st.disabled {
            g.fill(r, 4.0, p.subtle_hover);
        }
        g.stroke(&r.inflate(-0.5), 4.0, if st.disabled { p.text3 } else { p.strong }, 1.0);
        if on {
            g.glyph('\u{E73E}', r, 12.0, p.text3);
        }
    }
}

/// スライダー（`r` は全体の矩形。`frac` は 0..1）。
pub fn slider(g: &mut Gfx, p: &Palette, r: &RectF, frac: f32, st: St) {
    let cy = ((r.t + r.b) / 2.0).round();
    let (l, rr) = (r.l + 10.0, r.r - 10.0);
    let x = l + (rr - l) * frac.clamp(0.0, 1.0);
    let track = RectF::new(l, cy - 2.0, rr, cy + 2.0);
    g.fill(&track, 2.0, if st.disabled { p.text3 } else { p.strong });
    if !st.disabled {
        g.fill(&RectF::new(l, cy - 2.0, x.max(l + 2.0), cy + 2.0), 2.0, p.accent);
    }
    g.circle(x, cy, 10.0, p.thumb);
    g.circle_stroke(x, cy, 10.0, p.ctl_border, 1.0);
    let inner = if st.press { 5.0 } else if st.hover { 7.0 } else { 6.0 };
    g.circle(x, cy, inner, if st.disabled { p.text3 } else if st.hover { p.accent_hover } else { p.accent });
}

/// 色のボタン（色見本と 16 進の値）。
pub fn color_button(g: &mut Gfx, p: &Palette, r: &RectF, rgb: u32, st: St) {
    control_face(g, p, r, st);
    let sw = RectF::new(r.l + 8.0, r.t + 7.0, r.l + 36.0, r.b - 7.0);
    g.fill(&sw, 3.0, rgb);
    g.stroke(&sw, 3.0, p.ctl_border_bottom, 1.0);
    g.text(&format!("#{rgb:06X}"), &RectF::new(sw.r + 10.0, r.t, r.r - 8.0, r.b), 14.0, false, p.text, Align::Left);
}

/// 文字入力の枠（中身はネイティブの EDIT が描く）。
pub fn textbox(g: &mut Gfx, p: &Palette, r: &RectF, focused: bool, st: St) {
    g.fill(r, 4.0, p.ctl_border);
    let bg = if focused { p.input_bg } else { face(p, st) };
    g.fill(&RectF::new(r.l + 1.0, r.t + 1.0, r.r - 1.0, r.b - 1.0), 3.0, bg);
    if focused {
        g.fill(&RectF::new(r.l + 1.0, r.b - 2.0, r.r - 1.0, r.b), 0.0, p.accent);
    } else {
        g.fill(&RectF::new(r.l + 2.0, r.b - 1.0, r.r - 2.0, r.b), 0.0, p.strong);
    }
}

/// SelectorBar 風の切り替え。各項目の矩形を返す。
pub fn segmented(g: &mut Gfx, p: &Palette, x: f32, r: &RectF, items: &[&str], sel: usize, hover: Option<usize>) -> Vec<RectF> {
    let mut out = Vec::new();
    let mut x = x;
    for (i, s) in items.iter().enumerate() {
        let w = g.measure(s, 14.0, true) + 24.0;
        let ir = RectF::new(x, r.t, x + w, r.b);
        if hover == Some(i) && i != sel {
            g.fill(&RectF::new(ir.l, ir.t + 4.0, ir.r, ir.b - 4.0), 4.0, p.subtle_hover);
        }
        let c = if i == sel { p.text } else { p.text2 };
        g.text(s, &RectF::new(ir.l, ir.t, ir.r, ir.b - 4.0), 14.0, i == sel, c, Align::Center);
        if i == sel {
            let cx = (ir.l + ir.r) / 2.0;
            g.fill(&RectF::new(cx - 8.0, ir.b - 5.0, cx + 8.0, ir.b - 2.0), 1.5, p.accent);
        }
        out.push(ir);
        x += w + 4.0;
    }
    out
}

/// ナビゲーションの項目。
pub fn nav_item(g: &mut Gfx, p: &Palette, r: &RectF, icon: char, text: &str, selected: bool, st: St) {
    if selected || st.hover {
        let c = if st.press { p.subtle_press } else { p.subtle_hover };
        g.fill(r, 4.0, c);
    }
    if selected {
        let cy = (r.t + r.b) / 2.0;
        g.fill(&RectF::new(r.l, cy - 8.0, r.l + 3.0, cy + 8.0), 1.5, p.accent);
    }
    g.glyph(icon, &RectF::new(r.l + 12.0, r.t, r.l + 32.0, r.b), 16.0, p.text);
    g.text(text, &RectF::new(r.l + 44.0, r.t, r.r - 8.0, r.b), 14.0, false, p.text, Align::Left);
}

// ---------------------------------------------------------------------------
// コンボボックスの一覧（ポップアップ）。TrackPopupMenu と同じく、選ぶまで戻らない。

struct Popup {
    /// 角の丸み。Windows が角を丸めないときは 0
    radius: f32,
    items: Vec<String>,
    sel: i32,
    hover: i32,
    first: usize,
    visible: usize,
    pal: Palette,
    scale: f32,
    g: Gfx,
    result: Option<Option<usize>>,
}

thread_local! {
    static POPUP: std::cell::RefCell<Option<Popup>> = const { std::cell::RefCell::new(None) };
}

const POP_ITEM: f32 = 36.0;
const POP_PAD: f32 = 4.0;

fn with_popup<R>(f: impl FnOnce(&mut Popup) -> R) -> Option<R> {
    POPUP.with(|p| match p.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

/// `anchor` はコンボボックスのスクリーン座標（物理 px）。選んだ項目の番号を返す。
pub fn popup_list(owner: HWND, anchor: RECT, items: Vec<String>, sel: i32, pal: Palette) -> Option<usize> {
    if items.is_empty() {
        return None;
    }
    // 状態は 1 つだけなので、開いている間は重ねて開かない
    thread_local!(static OPEN: Cell<bool> = const { Cell::new(false) });
    let _open = Once::enter(&OPEN)?;
    let g = Gfx::new()?;
    unsafe {
        let class = w!("RSDockPopup");
        let hinst = register_class(class, Some(popup_proc), CS_DROPSHADOW)?;
        let scale = GetDpiForWindow(owner).max(96) as f32 / 96.0;
        let visible = items.len().min(10);
        let w = (anchor.right - anchor.left).max((160.0 * scale) as i32);
        let h = ((visible as f32 * POP_ITEM + POP_PAD * 2.0) * scale).round() as i32;
        // 選んでいる項目がコンボボックスに重なる位置に出す（WinUI と同じ）
        let sel_i = sel.max(0) as usize;
        let first = sel_i.saturating_sub(visible / 2).min(items.len() - visible);
        let off = ((POP_PAD + (sel_i - first) as f32 * POP_ITEM) * scale) as i32;
        let mut y = anchor.top + ((anchor.bottom - anchor.top) - (POP_ITEM * scale) as i32) / 2 - off;
        let mi = work_area(MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST));
        y = y.clamp(mi.top, (mi.bottom - h).max(mi.top));
        POPUP.with(|p| {
            *p.borrow_mut() = Some(Popup {
                radius: 0.0,
                items,
                sel,
                hover: sel,
                first,
                visible,
                pal,
                scale,
                g,
                result: None,
            })
        });
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class,
            w!(""),
            WS_POPUP,
            anchor.left,
            y,
            w,
            h,
            owner,
            None,
            hinst,
            None,
        ) else {
            POPUP.with(|p| *p.borrow_mut() = None);
            return None;
        };
        let pref = DWMWCP_ROUND;
        if DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const c_void, 4).is_ok() {
            with_popup(|p| p.radius = 8.0);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetCapture(hwnd);

        let mut msg = MSG::default();
        loop {
            if with_popup(|p| p.result.is_some()).unwrap_or(true) {
                break;
            }
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            if msg.message == WM_KEYDOWN {
                let vk = msg.wParam.0 as u16;
                let n = with_popup(|p| p.items.len()).unwrap_or(0) as i32;
                with_popup(|p| match vk {
                    k if k == VK_ESCAPE.0 => p.result = Some(None),
                    k if k == VK_RETURN.0 => p.result = Some((p.hover >= 0).then_some(p.hover as usize)),
                    k if k == VK_UP.0 => p.hover = (p.hover - 1).max(0),
                    k if k == VK_DOWN.0 => p.hover = (p.hover + 1).min(n - 1),
                    _ => {}
                });
                with_popup(|p| {
                    if p.hover >= 0 {
                        let h = p.hover as usize;
                        if h < p.first {
                            p.first = h;
                        } else if h >= p.first + p.visible {
                            p.first = h + 1 - p.visible;
                        }
                    }
                });
                let _ = InvalidateRect(hwnd, None, false);
                continue;
            }
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        let _ = ReleaseCapture();
        let _ = DestroyWindow(hwnd);
        POPUP.with(|p| p.borrow_mut().take()).and_then(|p| p.result.flatten())
    }
}

fn popup_index(hwnd: HWND, lparam: LPARAM) -> Option<usize> {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let mut rc = RECT::default();
    unsafe {
        let _ = GetClientRect(hwnd, &mut rc);
    }
    with_popup(|p| {
        let (x, y) = (x / p.scale, y / p.scale);
        let w = rc.right as f32 / p.scale;
        let h = rc.bottom as f32 / p.scale;
        if x < 0.0 || y < POP_PAD || x >= w || y >= h - POP_PAD {
            return None;
        }
        let i = p.first + ((y - POP_PAD) / POP_ITEM) as usize;
        (i < p.items.len()).then_some(i)
    })
    .flatten()
}

unsafe extern "system" fn popup_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(hwnd, &mut rc);
            with_popup(|pp| {
                let p = pp.pal;
                let s = pp.scale;
                if !pp.g.begin(rc.right, rc.bottom, s, p.popup) {
                    return;
                }
                let w = rc.right as f32 / s;
                // 下のカードと背景の色が近いので、縁取りで見分けられるようにする
                let edge = RectF::new(0.0, 0.0, w, rc.bottom as f32 / s).inflate(-0.5);
                pp.g.stroke(&edge, pp.radius, mix(p.popup, p.strong, 0.4), 1.0);
                for k in 0..pp.visible {
                    let i = pp.first + k;
                    let Some(text) = pp.items.get(i).cloned() else { break };
                    let r = RectF::new(POP_PAD, POP_PAD + k as f32 * POP_ITEM + 2.0, w - POP_PAD, POP_PAD + (k + 1) as f32 * POP_ITEM - 2.0);
                    if i as i32 == pp.hover || i as i32 == pp.sel {
                        pp.g.fill(&r, 4.0, if p.dark { 0x383838 } else { 0xEDEDED });
                    }
                    if i as i32 == pp.sel {
                        let cy = (r.t + r.b) / 2.0;
                        pp.g.fill(&RectF::new(r.l, cy - 8.0, r.l + 3.0, cy + 8.0), 1.5, p.accent);
                    }
                    pp.g.text(&text, &RectF::new(r.l + 12.0, r.t, r.r - 8.0, r.b), 14.0, false, p.text, Align::Left);
                }
                if pp.items.len() > pp.visible {
                    // スクロールできることを示す細いバー
                    let total = pp.items.len() as f32;
                    let h = rc.bottom as f32 / s - POP_PAD * 2.0;
                    let t = POP_PAD + h * pp.first as f32 / total;
                    let b = t + h * pp.visible as f32 / total;
                    pp.g.fill(&RectF::new(w - 5.0, t, w - 3.0, b), 1.0, p.strong);
                }
                pp.g.end(hdc, rc.right, rc.bottom);
            });
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_MOUSEMOVE => {
            let i = popup_index(hwnd, lparam).map(|i| i as i32).unwrap_or(-1);
            if with_popup(|p| std::mem::replace(&mut p.hover, i) != i).unwrap_or(false) {
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN | WM_RBUTTONDOWN => {
            // 一覧の外を押したら閉じる
            if popup_index(hwnd, lparam).is_none() {
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let x = (lparam.0 & 0xFFFF) as i16 as i32;
                let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as i32;
                if x < 0 || y < 0 || x >= rc.right || y >= rc.bottom {
                    with_popup(|p| p.result = Some(None));
                }
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if let Some(i) = popup_index(hwnd, lparam) {
                with_popup(|p| p.result = Some(Some(i)));
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let d = ((wparam.0 >> 16) & 0xFFFF) as i16;
            with_popup(|p| {
                let max = p.items.len() - p.visible;
                p.first = if d > 0 { p.first.saturating_sub(1) } else { (p.first + 1).min(max) };
            });
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_popup(|p| {
                if p.result.is_none() {
                    p.result = Some(None);
                }
            });
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    /// 開いている間は重ねて開けず、閉じればまた開ける。
    #[test]
    fn once_blocks_reentry() {
        thread_local!(static OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
        let first = super::Once::enter(&OPEN);
        assert!(first.is_some());
        assert!(super::Once::enter(&OPEN).is_none());
        assert!(super::Once::enter(&OPEN).is_none(), "断られた側が印を消してはいけない");
        drop(first);
        assert!(super::Once::enter(&OPEN).is_some());
    }

    use super::{fit, keep_grip};

    #[test]
    fn grip_stays_under_the_cursor() {
        // 幅が同じなら動かず、縮んでもカーソルは同じ割合の所に残る
        assert_eq!(keep_grip(500, 300, 800, 800), 300);
        assert_eq!(keep_grip(900, 100, 1000, 500), 500);
    }

    #[test]
    fn fit_shrinks_to_the_work_area() {
        // 600x900 を 125%（1.25 倍）で、1080p の作業領域（タスクバーを除いて約 1032 px）に収める
        let s = fit(1.25, 600.0, 900.0, 1920.0, 1032.0);
        assert!(900.0 * s <= 1032.0 && s < 1.25);
        // 入るなら縮めない
        assert_eq!(fit(1.0, 600.0, 900.0, 1920.0, 1032.0), 1.0);
        // 半分より小さくはしない
        assert_eq!(fit(2.0, 600.0, 900.0, 100.0, 100.0), 1.0);
    }
}

#[cfg(test)]
mod pointer_tests {
    use super::*;

    #[test]
    fn click_needs_same_part() {
        let mut p = Pointer::default();
        p.down(Some(1));
        assert!(p.st(1).press && p.st(1).hover);
        // 押したまま外へ出ると、押した見た目は消える。戻れば戻る
        assert!(p.move_to(Some(2)));
        assert!(!p.st(1).press && !p.st(2).press && p.st(2).hover);
        assert!(!p.move_to(Some(2)));
        assert_eq!(p.up(Some(2)), None);
        assert_eq!(p.press, None);
        p.down(Some(1));
        assert_eq!(p.up(Some(1)), Some(1));
        // 何もない所で押して離しても、クリックにならない
        p.down(None);
        assert_eq!(p.up(None), None);
    }

    #[test]
    fn leave_keeps_hover_while_dragging() {
        let mut p = Pointer { hover: Some(3), press: None, tracking: true };
        assert!(!p.leave(true));
        assert_eq!(p.hover, Some(3));
        assert!(p.leave(false));
        assert!(p.hover.is_none() && !p.tracking);
    }
}
