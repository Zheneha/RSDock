//! 確認と 1 行の入力のダイアログ（設定ウィンドウと同じ WinUI 風の自前描画）。
//!
//! - `ask`: 文と、横に並んだボタン（既定のボタンはアクセント色）。選んだボタンの番号を返す
//! - `prompt`: 文と入力欄、OK／キャンセル。入れた文字を返す
//!
//! どちらも閉じるまで戻らず、その間 `owner` は操作できない（モーダル）。
//! キーボード: Enter で既定のボタン（ボタンにフォーカスがあればそのボタン）、Esc で取り消し、
//! Tab／Shift+Tab と ←→ でフォーカスを移す。

use std::cell::RefCell;

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::{GetDpiForSystem, GetDpiForWindow};
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::icons::wide;
use crate::layout::RectF;
use crate::ui::{self, colorref, get_text, Gfx, Palette, Pointer, St};

// 配置（クライアント領域、DIP）
const W: f32 = 440.0;
const PAD: f32 = 24.0;
const TEXT: f32 = 14.0;
const EDIT_H: f32 = 32.0;
const FOOT_H: f32 = 80.0;
const BTN_H: f32 = 32.0;
const GAP: f32 = 8.0;

struct Dlg {
    hwnd: HWND,
    edit: HWND,
    font: HFONT,
    brush: HBRUSH,
    brush_focus: HBRUSH,
    g: Gfx,
    pal: Palette,
    scale: f32,
    text: String,
    text_h: f32,
    buttons: Vec<String>,
    default: usize,
    /// キーボードのフォーカスがあるボタン（None なら入力欄か、まだ選んでいない）
    focus: Option<usize>,
    /// キーボードで操作したら、フォーカスの枠を出す
    keyboard: bool,
    ptr: Pointer<usize>,
    /// None: 選択中、Some(None): 取り消し、Some(Some(i)): ボタン i
    result: Option<Option<usize>>,
}

thread_local! {
    /// 開いているダイアログ（ダイアログから別のダイアログを開いても動くように、積んでおく）
    static DLGS: RefCell<Vec<Dlg>> = const { RefCell::new(Vec::new()) };
}

/// 入力欄の位置と大きさ（物理 px）
fn edit_pos(text_h: f32, scale: f32) -> (i32, i32, i32, i32) {
    let t = PAD + text_h + 12.0;
    (
        ((PAD + 10.0) * scale).round() as i32,
        ((t + EDIT_H / 2.0 - 10.0) * scale).round() as i32,
        ((W - 2.0 * PAD - 20.0) * scale).round() as i32,
        (20.0 * scale).round() as i32,
    )
}

fn with_d<R>(hwnd: HWND, f: impl FnOnce(&mut Dlg) -> R) -> Option<R> {
    DLGS.with(|v| match v.try_borrow_mut() {
        Ok(mut v) => v.iter_mut().find(|d| d.hwnd == hwnd).map(f),
        Err(_) => None,
    })
}

impl Dlg {
    fn edit_rect(&self) -> RectF {
        let t = PAD + self.text_h + 12.0;
        RectF::new(PAD, t, W - PAD, t + EDIT_H)
    }

    fn height(&self) -> f32 {
        let body = PAD + self.text_h + if self.edit.is_invalid() { 0.0 } else { 12.0 + EDIT_H } + PAD;
        body.max(72.0) + FOOT_H
    }

    /// ボタンの矩形（右寄せ。1 つなら右半分、2 つ以上なら幅を等分）。
    fn button_rects(&self) -> Vec<RectF> {
        let n = self.buttons.len().max(1);
        let h = self.height();
        let t = h - FOOT_H + (FOOT_H - BTN_H) / 2.0;
        let avail = W - 2.0 * PAD;
        let slots = n.max(2) as f32;
        let bw = (avail - GAP * (slots - 1.0)) / slots;
        let mut x = W - PAD - bw * n as f32 - GAP * (n as f32 - 1.0);
        (0..n)
            .map(|_| {
                let r = RectF::new(x, t, x + bw, t + BTN_H);
                x += bw + GAP;
                r
            })
            .collect()
    }

    fn button_at(&self, x: f32, y: f32) -> Option<usize> {
        self.button_rects().iter().position(|r| x >= r.l && x < r.r && y >= r.t && y < r.b)
    }

    fn paint(&mut self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let p = self.pal;
        if !self.g.begin(rc.right, rc.bottom, self.scale, p.bg) {
            return;
        }
        let h = self.height();
        self.g.text_wrap(&self.text, &RectF::new(PAD, PAD, W - PAD, h - FOOT_H), TEXT, p.text);
        if !self.edit.is_invalid() {
            let focused = unsafe { GetFocus() } == self.edit;
            let r = self.edit_rect();
            ui::textbox(&mut self.g, &p, &r, focused, St::default());
        }
        // 下の帯とボタン
        self.g.fill(&RectF::new(0.0, h - FOOT_H, W, h), 0.0, p.card);
        self.g.fill(&RectF::new(0.0, h - FOOT_H, W, h - FOOT_H + 1.0), 0.0, p.divider);
        let rects = self.button_rects();
        for (i, r) in rects.iter().enumerate() {
            let st = self.ptr.st(i);
            ui::button(&mut self.g, &p, r, &self.buttons[i], i == self.default, st);
            if self.keyboard && self.focus == Some(i) {
                self.g.stroke(&RectF::new(r.l - 3.0, r.t - 3.0, r.r + 3.0, r.b + 3.0), 6.0, p.text, 2.0);
            }
        }
        self.g.end(hdc, rc.right, rc.bottom);
    }
}

/// 文とボタンを出して、選んだボタンの番号を返す（Esc や閉じるボタンなら None）。
/// `default` は Enter で選ばれ、アクセント色で描くボタン。
pub fn ask(owner: HWND, title: &str, text: &str, buttons: &[&str], default: usize) -> Option<usize> {
    run(owner, title, text, None, buttons, default).0
}

/// `title` の窓に `label` と入力欄を出し、入れた文字を返す（取り消しなら None）。
pub fn prompt(owner: HWND, title: &str, label: &str, initial: &str) -> Option<String> {
    let (r, text) = run(owner, title, label, Some(initial), &["OK", "キャンセル"], 0);
    (r == Some(0)).then(|| text.trim().to_string())
}

fn run(owner: HWND, title: &str, text: &str, initial: Option<&str>, buttons: &[&str], default: usize) -> (Option<usize>, String) {
    let Some(mut g) = Gfx::new() else { return (None, String::new()) };
    let pal = ui::palette();
    unsafe {
        let class = w!("RSDockDialog");
        let Some(hinst) = ui::register_class(class, Some(proc_), WNDCLASS_STYLES(0)) else { return (None, String::new()) };
        let owner = if !owner.is_invalid() && IsWindow(owner).as_bool() { owner } else { HWND::default() };
        let dpi = if owner.is_invalid() { GetDpiForSystem().max(96) } else { GetDpiForWindow(owner).max(96) };
        let scale = dpi as f32 / 96.0;
        let text_h = g.measure_wrap(text, W - 2.0 * PAD, TEXT).ceil().max(20.0);
        let mut d = Dlg {
            hwnd: HWND::default(),
            edit: HWND::default(),
            font: HFONT::default(),
            brush: CreateSolidBrush(colorref(pal.ctl)),
            brush_focus: CreateSolidBrush(colorref(pal.input_bg)),
            g,
            pal,
            scale,
            text: text.to_string(),
            text_h,
            buttons: buttons.iter().map(|b| b.to_string()).collect(),
            default: default.min(buttons.len().saturating_sub(1)),
            focus: None,
            keyboard: false,
            ptr: Pointer::default(),
            result: None,
        };
        if initial.is_some() {
            // 高さを決めるために、入力欄があることだけ先に示しておく
            d.edit = HWND(std::ptr::dangling_mut());
        }
        let ch = d.height();

        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let ex = if owner.is_invalid() { WS_EX_DLGMODALFRAME | WS_EX_TOPMOST } else { WS_EX_DLGMODALFRAME };
        // 持ち主の中央に出す（持ち主がなければ、カーソルのあるモニターの中央）。作業領域に収める
        let (cx, cy, work) = {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let mut orc = RECT::default();
            let has = !owner.is_invalid() && GetWindowRect(owner, &mut orc).is_ok();
            let mon = if has { MonitorFromWindow(owner, MONITOR_DEFAULTTONEAREST) } else { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) };
            let w = ui::work_area(mon);
            if has {
                ((orc.left + orc.right) / 2, (orc.top + orc.bottom) / 2, w)
            } else {
                ((w.left + w.right) / 2, (w.top + w.bottom) / 2, w)
            }
        };
        // 長い文で作業領域に入りきらなければ、全体を縮めて描く
        let scale = ui::fit_scale(dpi, W, ch, work, style, ex);
        d.scale = scale;
        let (ww, wh) = ui::frame_size((W * scale).round() as i32, (ch * scale).round() as i32, style, ex, dpi);
        let x = (cx - ww / 2).clamp(work.left, (work.right - ww).max(work.left));
        let y = (cy - wh / 2).clamp(work.top, (work.bottom - wh).max(work.top));
        let t = wide(title);
        let Ok(hwnd) = CreateWindowExW(ex, class, PCWSTR(t.as_ptr()), style, x, y, ww, wh, owner, None, hinst, None) else {
            return (None, String::new());
        };
        ui::apply_titlebar(hwnd, pal.dark);
        d.hwnd = hwnd;
        d.edit = HWND::default();
        if let Some(init) = initial {
            d.font = ui::ui_font(TEXT, scale);
            d.edit = ui::create_edit(hwnd, 0, WS_VISIBLE, edit_pos(text_h, scale), init, Some(d.font), Some(260));
        } else {
            d.focus = Some(d.default);
        }
        let edit = d.edit;
        DLGS.with(|v| v.borrow_mut().push(d));

        if !edit.is_invalid() {
            SendMessageW(edit, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
        }
        crate::log!("ダイアログ: {title}");
        ui::run_modal(
            hwnd,
            owner,
            if edit.is_invalid() { hwnd } else { edit },
            || with_d(hwnd, |d| d.result.is_some()).unwrap_or(true),
            |msg| (msg.hwnd == hwnd || msg.hwnd == edit) && key(hwnd, msg.wParam.0 as u32),
            || {},
        );
        let text = if edit.is_invalid() { String::new() } else { get_text(edit) };
        let result = with_d(hwnd, |d| d.result.flatten()).flatten();
        let _ = DestroyWindow(hwnd);
        let d = DLGS.with(|v| {
            let mut v = v.borrow_mut();
            v.iter().position(|d| d.hwnd == hwnd).map(|i| v.remove(i))
        });
        if let Some(d) = d {
            if !d.font.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(d.font.0));
            }
            let _ = DeleteObject(HGDIOBJ(d.brush.0));
            let _ = DeleteObject(HGDIOBJ(d.brush_focus.0));
        }
        (result, text)
    }
}

/// キーの処理。処理したら true。
fn key(hwnd: HWND, vk: u32) -> bool {
    let shift = unsafe { GetKeyState(0x10) } < 0;
    let done = with_d(hwnd, |d| {
        let n = d.buttons.len();
        let has_edit = !d.edit.is_invalid();
        match vk {
            0x1B => d.result = Some(None),
            0x0D => d.result = Some(Some(d.focus.unwrap_or(d.default))),
            0x09 => {
                // 入力欄 → ボタン 0 → … → 入力欄
                let order: Vec<Option<usize>> = if has_edit { std::iter::once(None).chain((0..n).map(Some)).collect() } else { (0..n).map(Some).collect() };
                let cur = order.iter().position(|x| *x == d.focus).unwrap_or(0);
                let next = if shift { (cur + order.len() - 1) % order.len() } else { (cur + 1) % order.len() };
                d.focus = order[next];
                d.keyboard = true;
            }
            0x25 | 0x27 if d.focus.is_some() => {
                let i = d.focus.unwrap_or(0);
                d.focus = Some(if vk == 0x25 { (i + n - 1) % n } else { (i + 1) % n });
                d.keyboard = true;
            }
            _ => return None,
        }
        Some((d.focus, d.edit))
    })
    .flatten();
    let Some((focus, edit)) = done else { return false };
    unsafe {
        if focus.is_none() && !edit.is_invalid() {
            let _ = SetFocus(edit);
        } else {
            let _ = SetFocus(hwnd);
        }
        let _ = InvalidateRect(hwnd, None, false);
    }
    true
}

fn mouse(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let sc = with_d(hwnd, |d| d.scale).unwrap_or(1.0);
    (x / sc, y / sc)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with_d(hwnd, |d| d.paint(hdc));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_LBUTTONDOWN => {
            let (x, y) = mouse(hwnd, lparam);
            let hit = with_d(hwnd, |d| {
                let b = d.button_at(x, y);
                d.ptr.down(b);
                b
            })
            .flatten();
            if hit.is_some() {
                SetCapture(hwnd);
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse(hwnd, lparam);
            with_d(hwnd, |d| {
                let b = d.button_at(x, y);
                if d.ptr.move_to(b) {
                    let _ = InvalidateRect(hwnd, None, false);
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse(hwnd, lparam);
            // 先に押したボタンを取り出してから離す（ReleaseCapture で WM_CAPTURECHANGED が来るため）
            with_d(hwnd, |d| {
                let at = d.button_at(x, y);
                if let Some(b) = d.ptr.up(at) {
                    d.result = Some(Some(b));
                }
            });
            let _ = ReleaseCapture();
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_d(hwnd, |d| d.ptr.press = None);
            LRESULT(0)
        }
        WM_COMMAND => {
            // 入力欄を押したら、ボタンのフォーカスを外す
            if ((wparam.0 >> 16) & 0xFFFF) as u32 == 0x0100 /* EN_SETFOCUS */ {
                with_d(hwnd, |d| d.focus = None);
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let focused = GetFocus() == HWND(lparam.0 as *mut _);
            match with_d(hwnd, |d| {
                ui::edit_colors(hdc, &d.pal, focused);
                if focused {
                    d.brush_focus
                } else {
                    d.brush
                }
            }) {
                Some(b) => LRESULT(b.0 as isize),
                None => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_SETFOCUS | WM_KILLFOCUS => {
            let _ = InvalidateRect(hwnd, None, false);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            with_d(hwnd, |d| d.result = Some(None));
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let h = with_d(hwnd, |d| d.height()).unwrap_or(120.0);
            let s = ui::dpi_changed(hwnd, wparam, lparam, W, h);
            with_d(hwnd, |d| {
                d.scale = s;
                if !d.edit.is_invalid() {
                    let old = std::mem::replace(&mut d.font, ui::ui_font(TEXT, s));
                    SendMessageW(d.edit, WM_SETFONT, WPARAM(d.font.0 as usize), LPARAM(1));
                    let (x, y, w, h) = edit_pos(d.text_h, s);
                    let _ = SetWindowPos(d.edit, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
                    let _ = DeleteObject(HGDIOBJ(old.0));
                }
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 検証用（--dialog）: 確認と入力のダイアログを順に開き、結果をログに書く。
pub fn debug_open() {
    let a = ask(
        HWND::default(),
        "テーマエディタ",
        "テーマに保存していない変更があります。保存しますか？",
        &["保存する", "保存しない", "キャンセル"],
        0,
    );
    crate::log!("ask: {a:?}");
    let p = prompt(HWND::default(), "名前を付けて保存", "テーマの名前", "額縁 のコピー");
    crate::log!("prompt: {p:?}");
}
