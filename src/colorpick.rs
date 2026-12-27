//! 色の選択（独立したウィンドウ、WinUI 風の自前描画）。
//!
//! - 上の面で彩度（横）と明るさ（縦）、その下のバーで色合いを選ぶ
//! - RGB／HSL／HSV を切り替えて、3 つの値をスライダーか数値で指定する
//! - カラーコードの欄は `#RRGGBB`・`#RGB` のほか、`rgb(…)`・`hsl(…)`・`hsv(…)` も読む
//! - 「スポイト」で画面から色を取れる（`eyedrop`）。「最近の色」は、OK で決めた色を新しい順に 5 個
//! - 選んでいる間もすぐ反映し（`on_change`）、キャンセルで元に戻す
//! - キーボード: 面とバーは矢印キー（Shift で 10 倍）、数値の欄は ↑／↓（Shift で 10）。
//!   Tab で 面 → バー → コード → 3 つの値 と移る。Enter で OK、Esc でキャンセル

use std::cell::{Cell, RefCell};

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::icons::IconImage;
use crate::layout::RectF;
use crate::ui::{self, colorref, get_text, set_text, Align, Gfx, Palette, Pointer, St};

// 配置（クライアント領域、DIP）
const W: f32 = 360.0;
const H: f32 = 584.0;
const SQ: RectF = RectF { l: 16.0, t: 16.0, r: 344.0, b: 200.0 };
const HUE: RectF = RectF { l: 16.0, t: 216.0, r: 344.0, b: 232.0 };
const SWATCH: RectF = RectF { l: 16.0, t: 250.0, r: 112.0, b: 286.0 };
const HEX: RectF = RectF { l: 124.0, t: 252.0, r: 248.0, b: 284.0 };
const DROP: RectF = RectF { l: 256.0, t: 252.0, r: 344.0, b: 284.0 };
/// 「最近の色」の行
const RECENT: RectF = RectF { l: 16.0, t: 298.0, r: 344.0, b: 326.0 };
const MODE: RectF = RectF { l: 8.0, t: 342.0, r: 344.0, b: 378.0 };
const ROW_T: f32 = 388.0;
const ROW_H: f32 = 44.0;
const LABEL_R: f32 = 44.0;
const TRACK_L: f32 = 52.0;
const TRACK_R: f32 = 260.0;
const NUM_L: f32 = 272.0;
const NUM_R: f32 = 344.0;
const OK: RectF = RectF { l: 16.0, t: 536.0, r: 176.0, b: 568.0 };
const CANCEL: RectF = RectF { l: 184.0, t: 536.0, r: 344.0, b: 568.0 };
const MODES: [&str; 3] = ["RGB", "HSL", "HSV"];

fn row(i: usize) -> (f32, f32) {
    let t = ROW_T + i as f32 * ROW_H;
    (t, t + ROW_H)
}

fn num_rect(i: usize) -> RectF {
    let (t, b) = row(i);
    let cy = (t + b) / 2.0;
    RectF::new(NUM_L, cy - 16.0, NUM_R, cy + 16.0)
}

fn track_rect(i: usize) -> RectF {
    let (t, b) = row(i);
    let cy = (t + b) / 2.0;
    RectF::new(TRACK_L, cy - 6.0, TRACK_R, cy + 6.0)
}

/// 「最近の色」の k 番目の見本。
fn recent_rect(k: usize) -> RectF {
    let l = HEX.l + k as f32 * 40.0;
    RectF::new(l, RECENT.t, l + 28.0, RECENT.b)
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Square,
    Hue,
    Chan(usize),
    Mode(usize),
    Eyedrop,
    Recent(usize),
    Ok,
    Cancel,
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Mode {
    Rgb,
    Hsl,
    Hsv,
}

impl Mode {
    fn of(i: usize) -> Mode {
        match i {
            0 => Mode::Rgb,
            1 => Mode::Hsl,
            _ => Mode::Hsv,
        }
    }
    fn index(self) -> usize {
        self as usize
    }
    fn label(self, i: usize) -> &'static str {
        match (self, i) {
            (Mode::Rgb, 0) => "R",
            (Mode::Rgb, 1) => "G",
            (Mode::Rgb, _) => "B",
            (_, 0) => "H",
            (_, 1) => "S",
            (Mode::Hsl, _) => "L",
            (Mode::Hsv, _) => "V",
        }
    }
    fn max(self, i: usize) -> f32 {
        match (self, i) {
            (Mode::Rgb, _) => 255.0,
            (_, 0) => 360.0,
            _ => 100.0,
        }
    }
}

struct Picker {
    hwnd: HWND,
    /// 0 = カラーコード、1〜3 = 3 つの値
    edits: [HWND; 4],
    font: HFONT,
    brush_focus: HBRUSH,
    brush: HBRUSH,
    g: Gfx,
    pal: Palette,
    scale: f32,
    /// 色合い（0..360）、彩度、明るさ（0..1）。灰色でも色合いを保つ
    h: f32,
    s: f32,
    v: f32,
    orig: u32,
    /// 最近の色（新しい順）
    recent: Vec<u32>,
    mode: Mode,
    /// 矢印キーで動かす部品（面かバー）
    focus: Part,
    drag: Option<Part>,
    ptr: Pointer<Part>,
    mode_rects: Vec<RectF>,
    /// 色合いが変わったら作り直す面の画像（色合い、作ったときの世代、画像）
    sq_bmp: Option<(i32, u64, ID2D1Bitmap)>,
    hue_bmp: Option<(u64, ID2D1Bitmap)>,
    /// None: 選択中、Some(true): OK、Some(false): キャンセル
    result: Option<bool>,
    /// まだ知らせていない色
    pending: Option<u32>,
}

/// 色が変わるたびに呼ぶ処理
type OnChange = Box<dyn Fn(u32)>;

thread_local! {
    static PICKER: RefCell<Option<Picker>> = const { RefCell::new(None) };
    static ON_CHANGE: RefCell<Option<OnChange>> = const { RefCell::new(None) };
    /// 欄の文字をこちらで書き換えている間（EN_CHANGE を無視する）
    static SYNCING: Cell<bool> = const { Cell::new(false) };
}

fn with_p<R>(f: impl FnOnce(&mut Picker) -> R) -> Option<R> {
    PICKER.with(|p| match p.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

/// 変わった色を知らせる（状態を借りていないところで呼ぶ）。
fn notify() {
    if let Some(rgb) = with_p(|p| p.pending.take()).flatten() {
        ON_CHANGE.with(|c| {
            if let Some(f) = c.borrow().as_ref() {
                f(rgb);
            }
        });
    }
}

// ---------------------------------------------------------------------------
// 色の計算

pub fn hsv_to_rgb(h: f32, s: f32, v: f32) -> u32 {
    let h = h.rem_euclid(360.0) / 60.0;
    let c = v * s;
    let x = c * (1.0 - (h % 2.0 - 1.0).abs());
    let (r, g, b) = match h as i32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let m = v - c;
    let q = |t: f32| ((t + m) * 255.0).round().clamp(0.0, 255.0) as u32;
    (q(r) << 16) | (q(g) << 8) | q(b)
}

pub fn rgb_to_hsv(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let d = max - min;
    let h = if d == 0.0 {
        0.0
    } else if max == r {
        60.0 * ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        60.0 * ((b - r) / d + 2.0)
    } else {
        60.0 * ((r - g) / d + 4.0)
    };
    let s = if max == 0.0 { 0.0 } else { d / max };
    (h, s, max)
}

/// HSV の彩度・明るさ → HSL の彩度・輝度（0..1）。
fn sv_to_sl(s: f32, v: f32) -> (f32, f32) {
    let l = v * (1.0 - s / 2.0);
    let m = l.min(1.0 - l);
    let sl = if m <= 0.0 { 0.0 } else { (v - l) / m };
    (sl.clamp(0.0, 1.0), l.clamp(0.0, 1.0))
}

/// HSL の彩度・輝度 → HSV の彩度・明るさ（0..1）。
fn sl_to_sv(sl: f32, l: f32) -> (f32, f32) {
    let v = l + sl * l.min(1.0 - l);
    let s = if v <= 0.0 { 0.0 } else { 2.0 * (1.0 - l / v) };
    (s.clamp(0.0, 1.0), v.clamp(0.0, 1.0))
}

fn to_rgb(mode: Mode, c: [f32; 3]) -> u32 {
    match mode {
        Mode::Rgb => {
            let q = |x: f32| x.round().clamp(0.0, 255.0) as u32;
            (q(c[0]) << 16) | (q(c[1]) << 8) | q(c[2])
        }
        Mode::Hsl => {
            let (s, v) = sl_to_sv(c[1] / 100.0, c[2] / 100.0);
            hsv_to_rgb(c[0], s, v)
        }
        Mode::Hsv => hsv_to_rgb(c[0], c[1] / 100.0, c[2] / 100.0),
    }
}

fn hex_of(rgb: u32) -> String {
    format!("#{rgb:06X}")
}

/// 全角の英数字と記号を半角にする。
fn narrow(text: &str) -> String {
    text.chars()
        .map(|c| match c {
            '\u{FF01}'..='\u{FF5E}' => char::from_u32(c as u32 - 0xFEE0).unwrap_or(c),
            '\u{3000}' => ' ',
            '−' => '-',
            c => c,
        })
        .collect()
}

/// 文字の中の数を順に取り出す（小数可）。
fn numbers(text: &str) -> Vec<f32> {
    let mut out = Vec::new();
    let mut cur = String::new();
    for c in text.chars().chain(std::iter::once(' ')) {
        if c.is_ascii_digit() || c == '.' || (c == '-' && cur.is_empty()) {
            cur.push(c);
        } else {
            if let Ok(v) = cur.parse::<f32>() {
                out.push(v);
            }
            cur.clear();
            if c == '-' {
                cur.push(c);
            }
        }
    }
    out
}

/// カラーコードを読む。`#RRGGBB`・`#RGB`（# は省略可）と、`rgb(r, g, b)`・`hsl(h, s%, l%)`・`hsv(h, s%, v%)`（hsb も可）。
pub fn parse_color(text: &str) -> Option<u32> {
    let t = narrow(text).trim().to_ascii_lowercase();
    for (name, mode) in [("rgb", Mode::Rgb), ("hsl", Mode::Hsl), ("hsv", Mode::Hsv), ("hsb", Mode::Hsv)] {
        if let Some(rest) = t.strip_prefix(name) {
            let n = numbers(rest);
            if n.len() < 3 {
                return None;
            }
            // rgb の % 指定は 0..255 に直す
            let pct = rest.contains('%');
            let c = [n[0], n[1], n[2]];
            let c = if mode == Mode::Rgb && pct { c.map(|x| x * 2.55) } else { c };
            let c = [0, 1, 2].map(|i| c[i].clamp(0.0, mode.max(i)));
            return Some(to_rgb(mode, c));
        }
    }
    let h = t.strip_prefix('#').unwrap_or(&t);
    if h.is_empty() || !h.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    match h.len() {
        6 => u32::from_str_radix(h, 16).ok(),
        3 => {
            let v = u32::from_str_radix(h, 16).ok()?;
            let (r, g, b) = ((v >> 8) & 0xF, (v >> 4) & 0xF, v & 0xF);
            Some((r * 17) << 16 | (g * 17) << 8 | (b * 17))
        }
        _ => None,
    }
}

impl Picker {
    fn rgb(&self) -> u32 {
        hsv_to_rgb(self.h, self.s, self.v)
    }

    /// 今の形式での 3 つの値。
    fn channels(&self) -> [f32; 3] {
        match self.mode {
            Mode::Rgb => {
                let c = self.rgb();
                [((c >> 16) & 0xFF) as f32, ((c >> 8) & 0xFF) as f32, (c & 0xFF) as f32]
            }
            Mode::Hsl => {
                let (sl, l) = sv_to_sl(self.s, self.v);
                [self.h, sl * 100.0, l * 100.0]
            }
            Mode::Hsv => [self.h, self.s * 100.0, self.v * 100.0],
        }
    }

    fn set_channels(&mut self, c: [f32; 3]) {
        let c = [0, 1, 2].map(|i| c[i].clamp(0.0, self.mode.max(i)));
        match self.mode {
            Mode::Rgb => self.set_rgb(to_rgb(Mode::Rgb, c)),
            Mode::Hsl => {
                let (s, v) = sl_to_sv(c[1] / 100.0, c[2] / 100.0);
                self.h = c[0];
                self.s = s;
                self.v = v;
            }
            Mode::Hsv => {
                self.h = c[0];
                self.s = c[1] / 100.0;
                self.v = c[2] / 100.0;
            }
        }
        self.pending = Some(self.rgb());
    }

    /// RGB から合わせる。灰色や黒では、色合い（と黒なら彩度）を保つ。
    fn set_rgb(&mut self, rgb: u32) {
        let (h, s, v) = rgb_to_hsv(rgb);
        if s > 0.0 {
            self.h = h;
        }
        if v > 0.0 {
            self.s = s;
        }
        self.v = v;
        self.pending = Some(self.rgb());
    }

    fn set_from_point(&mut self, part: Part, x: f32, y: f32) {
        match part {
            Part::Square => {
                self.s = ((x - SQ.l) / SQ.w()).clamp(0.0, 1.0);
                self.v = 1.0 - ((y - SQ.t) / SQ.h()).clamp(0.0, 1.0);
                self.pending = Some(self.rgb());
            }
            Part::Hue => {
                self.h = ((x - HUE.l) / HUE.w()).clamp(0.0, 1.0) * 360.0;
                self.pending = Some(self.rgb());
            }
            Part::Chan(i) => {
                let t = ((x - TRACK_L) / (TRACK_R - TRACK_L)).clamp(0.0, 1.0);
                let mut c = self.channels();
                c[i] = t * self.mode.max(i);
                self.set_channels(c);
            }
            _ => {}
        }
    }

    fn part_at(&self, x: f32, y: f32) -> Option<Part> {
        let inside = |r: &RectF, mx: f32, my: f32| x >= r.l - mx && x <= r.r + mx && y >= r.t - my && y <= r.b + my;
        if inside(&SQ, 4.0, 4.0) {
            return Some(Part::Square);
        }
        if inside(&HUE, 6.0, 8.0) {
            return Some(Part::Hue);
        }
        for i in 0..3 {
            if inside(&track_rect(i), 6.0, 10.0) {
                return Some(Part::Chan(i));
            }
        }
        for (i, r) in self.mode_rects.iter().enumerate() {
            if inside(r, 0.0, 0.0) {
                return Some(Part::Mode(i));
            }
        }
        if inside(&DROP, 0.0, 0.0) {
            return Some(Part::Eyedrop);
        }
        if let Some(k) = (0..self.recent.len()).find(|k| inside(&recent_rect(*k), 0.0, 0.0)) {
            return Some(Part::Recent(k));
        }
        if inside(&OK, 0.0, 0.0) {
            return Some(Part::Ok);
        }
        if inside(&CANCEL, 0.0, 0.0) {
            return Some(Part::Cancel);
        }
        None
    }

    /// 面とバーの矢印キー。処理したら true。
    fn key(&mut self, vk: u32) -> bool {
        let k = if unsafe { GetKeyState(0x10) } < 0 { 10.0 } else { 1.0 };
        match (self.focus, vk) {
            (Part::Square, 0x25) => self.s = (self.s - k / 100.0).max(0.0),
            (Part::Square, 0x27) => self.s = (self.s + k / 100.0).min(1.0),
            (Part::Square, 0x26) => self.v = (self.v + k / 100.0).min(1.0),
            (Part::Square, 0x28) => self.v = (self.v - k / 100.0).max(0.0),
            (Part::Hue, 0x25 | 0x28) => self.h = (self.h - k).max(0.0),
            (Part::Hue, 0x27 | 0x26) => self.h = (self.h + k).min(360.0),
            (Part::Hue, 0x24) => self.h = 0.0,
            (Part::Hue, 0x23) => self.h = 360.0,
            _ => return false,
        }
        self.pending = Some(self.rgb());
        true
    }

    /// 欄に出す文字（カラーコードと 3 つの値）。
    fn texts(&self) -> [String; 4] {
        let c = self.channels();
        [hex_of(self.rgb()), format!("{}", c[0].round() as i32), format!("{}", c[1].round() as i32), format!("{}", c[2].round() as i32)]
    }

    fn paint(&mut self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let p = self.pal;
        let sc = self.scale;
        if !self.g.begin(rc.right, rc.bottom, sc, p.bg) {
            return;
        }
        let gnr = self.g.generation;
        let hue_key = (self.h * 2.0).round() as i32;
        // 彩度・明るさの面（色合いが変わったときだけ作り直す）
        if self.sq_bmp.as_ref().map(|(h, g, _)| *h != hue_key || *g != gnr).unwrap_or(true) {
            let (w, h) = ((SQ.w() * sc).round().max(2.0) as u32, (SQ.h() * sc).round().max(2.0) as u32);
            let img = image(w, h, |x, y| hsv_to_rgb(self.h, x, 1.0 - y));
            self.sq_bmp = self.g.bitmap(&img).map(|b| (hue_key, gnr, b));
        }
        if self.hue_bmp.as_ref().map(|(g, _)| *g != gnr).unwrap_or(true) {
            let w = (HUE.w() * sc).round().max(2.0) as u32;
            let img = image(w, 1, |x, _| hsv_to_rgb(x * 360.0, 1.0, 1.0));
            self.hue_bmp = self.g.bitmap(&img).map(|b| (gnr, b));
        }
        let focused = unsafe { GetFocus() } == self.hwnd;
        let ring = |g: &Gfx, r: &RectF, radius: f32| g.stroke(&RectF::new(r.l - 4.0, r.t - 4.0, r.r + 4.0, r.b + 4.0), radius, p.text, 2.0);
        let thumb = |g: &Gfx, x: f32, y: f32, rad: f32, fill: Option<u32>| {
            if let Some(c) = fill {
                g.circle(x, y, rad, c);
            }
            g.circle_stroke(x, y, rad + 1.0, 0x000000, 1.0);
            g.circle_stroke(x, y, rad, 0xFFFFFF, 2.0);
        };

        // 面
        if let Some((_, _, b)) = &self.sq_bmp {
            self.g.draw_bitmap(b, &SQ, false);
        }
        self.g.stroke(&SQ, 0.0, p.ctl_border, 1.0);
        thumb(&self.g, SQ.l + self.s * SQ.w(), SQ.t + (1.0 - self.v) * SQ.h(), 7.0, None);
        if focused && self.focus == Part::Square {
            ring(&self.g, &SQ, 2.0);
        }
        // 色合いのバー
        if let Some((_, b)) = &self.hue_bmp {
            self.g.draw_bitmap(b, &HUE, false);
        }
        thumb(&self.g, HUE.l + self.h / 360.0 * HUE.w(), (HUE.t + HUE.b) / 2.0, 9.0, Some(hsv_to_rgb(self.h, 1.0, 1.0)));
        if focused && self.focus == Part::Hue {
            ring(&self.g, &HUE, 4.0);
        }
        // 見本（左が元の色、右が新しい色）
        let mid = ((SWATCH.l + SWATCH.r) / 2.0).round();
        self.g.fill(&SWATCH, 4.0, p.ctl_border);
        self.g.fill(&RectF::new(SWATCH.l + 1.0, SWATCH.t + 1.0, mid, SWATCH.b - 1.0), 0.0, self.orig);
        self.g.fill(&RectF::new(mid, SWATCH.t + 1.0, SWATCH.r - 1.0, SWATCH.b - 1.0), 0.0, self.rgb());
        // カラーコード
        let fe = unsafe { GetFocus() };
        ui::textbox(&mut self.g, &p, &HEX, fe == self.edits[0], St::default());
        let sd = self.ptr.st(Part::Eyedrop);
        ui::button(&mut self.g, &p, &DROP, "スポイト", false, sd);
        // 最近の色（まだ無い所は枠だけ）
        self.g.text("最近の色", &RectF::new(RECENT.l, RECENT.t, HEX.l - 8.0, RECENT.b), 14.0, false, p.text, Align::Left);
        for k in 0..crate::config::RECENT_COLORS {
            let r = recent_rect(k);
            if let Some(c) = self.recent.get(k) {
                self.g.fill(&r, 4.0, *c);
            }
            let hot = self.ptr.hover == Some(Part::Recent(k));
            self.g.stroke(&r, 4.0, if hot { p.text } else { p.ctl_border }, if hot { 2.0 } else { 1.0 });
        }
        // 形式の切り替え
        self.mode_rects = ui::segmented(&mut self.g, &p, MODE.l, &MODE, &MODES, self.mode.index(), match self.ptr.hover {
            Some(Part::Mode(i)) => Some(i),
            _ => None,
        });
        // 3 つの値
        let c = self.channels();
        for i in 0..3 {
            let (t, b) = row(i);
            self.g.text(self.mode.label(i), &RectF::new(16.0, t, LABEL_R, b), 14.0, true, p.text, Align::Left);
            let tr = track_rect(i);
            let (tw, th) = (((tr.w()) * sc).round().max(2.0) as u32, 1u32);
            let (mode, cc) = (self.mode, c);
            let img = image(tw, th, |x, _| {
                let mut k = cc;
                k[i] = x * mode.max(i);
                to_rgb(mode, k)
            });
            if let Some(bmp) = self.g.bitmap(&img) {
                self.g.draw_bitmap(&bmp, &tr, false);
            }
            self.g.stroke(&tr, 0.0, p.ctl_border, 1.0);
            let x = tr.l + c[i] / self.mode.max(i) * tr.w();
            thumb(&self.g, x, (tr.t + tr.b) / 2.0, 8.0, Some(to_rgb(self.mode, c)));
            ui::textbox(&mut self.g, &p, &num_rect(i), fe == self.edits[i + 1], St::default());
        }
        // ボタン
        let st = |part: Part| self.ptr.st(part);
        let (so, sc2) = (st(Part::Ok), st(Part::Cancel));
        ui::button(&mut self.g, &p, &OK, "OK", true, so);
        ui::button(&mut self.g, &p, &CANCEL, "キャンセル", false, sc2);
        self.g.end(hdc, rc.right, rc.bottom);
    }
}

/// `f(x, y)`（0..1）の色で塗った画像。
fn image(w: u32, h: u32, f: impl Fn(f32, f32) -> u32) -> IconImage {
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        let fy = if h > 1 { y as f32 / (h - 1) as f32 } else { 0.0 };
        for x in 0..w {
            let c = f(x as f32 / (w - 1).max(1) as f32, fy);
            let i = ((y * w + x) * 4) as usize;
            data[i] = (c & 0xFF) as u8;
            data[i + 1] = ((c >> 8) & 0xFF) as u8;
            data[i + 2] = ((c >> 16) & 0xFF) as u8;
            data[i + 3] = 255;
        }
    }
    IconImage { w, h, data }
}

/// 欄の文字を今の色に合わせる。`except` の欄は書き換えない（入力中）。
fn sync(except: Option<HWND>) {
    let Some((edits, texts, hwnd)) = with_p(|p| (p.edits, p.texts(), p.hwnd)) else { return };
    SYNCING.with(|s| s.set(true));
    for (e, t) in edits.iter().zip(texts.iter()) {
        if Some(*e) != except && get_text(*e) != *t {
            set_text(*e, t);
        }
    }
    SYNCING.with(|s| s.set(false));
    unsafe {
        let _ = InvalidateRect(hwnd, None, false);
    }
}

/// 欄に入力された文字を読んで色にする（入力中に呼ぶ）。
fn edit_changed(k: usize) {
    if SYNCING.with(|s| s.get()) {
        return;
    }
    let Some(e) = with_p(|p| p.edits[k]) else { return };
    let text = get_text(e);
    let ok = with_p(|p| {
        if k == 0 {
            match parse_color(&text) {
                Some(rgb) if rgb != p.rgb() => {
                    p.set_rgb(rgb);
                    true
                }
                _ => false,
            }
        } else {
            match numbers(&narrow(&text)).first() {
                Some(&v) => {
                    let mut c = p.channels();
                    c[k - 1] = v;
                    p.set_channels(c);
                    true
                }
                None => false,
            }
        }
    })
    .unwrap_or(false);
    if ok {
        sync(Some(e));
    }
}

/// 数値の欄で ↑／↓ を押したとき。
fn step_edit(k: usize, sign: f32) {
    let big = unsafe { GetKeyState(0x10) } < 0;
    let Some(e) = with_p(|p| {
        let mut c = p.channels();
        c[k - 1] = c[k - 1].round() + sign * if big { 10.0 } else { 1.0 };
        p.set_channels(c);
        p.edits[k]
    }) else {
        return;
    };
    sync(None);
    unsafe {
        SendMessageW(e, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
    }
}

/// フォーカスを移す。0 = 面、1 = バー、2 = コード、3〜5 = 3 つの値。
fn focus_to(i: usize) {
    let Some((hwnd, edits)) = with_p(|p| {
        if i < 2 {
            p.focus = if i == 0 { Part::Square } else { Part::Hue };
        }
        (p.hwnd, p.edits)
    }) else {
        return;
    };
    unsafe {
        if i < 2 {
            let _ = SetFocus(hwnd);
        } else {
            let e = edits[i - 2];
            let _ = SetFocus(e);
            SendMessageW(e, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
        }
        let _ = InvalidateRect(hwnd, None, false);
    }
}

/// キー入力を、ウィンドウや欄より先に処理する。処理したら true。
fn pre_key(msg: &MSG) -> bool {
    let Some((hwnd, edits, focus)) = with_p(|p| (p.hwnd, p.edits, p.focus)) else { return false };
    let in_edit = edits.iter().position(|e| *e == msg.hwnd);
    if msg.hwnd != hwnd && in_edit.is_none() {
        return false;
    }
    let vk = msg.wParam.0 as u32;
    match vk {
        0x1B => {
            with_p(|p| p.result = Some(false));
            true
        }
        0x0D => {
            sync(None);
            with_p(|p| p.result = Some(true));
            true
        }
        0x09 => {
            let back = unsafe { GetKeyState(0x10) } < 0;
            let cur = match in_edit {
                Some(k) => k + 2,
                None if focus == Part::Hue => 1,
                None => 0,
            };
            if in_edit.is_some() {
                sync(None);
            }
            focus_to(if back { (cur + 5) % 6 } else { (cur + 1) % 6 });
            true
        }
        0x26 | 0x28 if matches!(in_edit, Some(k) if k > 0) => {
            step_edit(in_edit.unwrap_or(1), if vk == 0x26 { 1.0 } else { -1.0 });
            true
        }
        _ if in_edit.is_none() => {
            let done = with_p(|p| p.key(vk)).unwrap_or(false);
            if done {
                sync(None);
            }
            done
        }
        _ => false,
    }
}

/// 色を選ぶ。選んでいる間は `on_change` で知らせ、OK なら選んだ色、キャンセルなら None を返す
/// （そのときは `on_change(cur)` で元に戻してある）。開いている間、`owner` は操作できない。
/// `anchor` は色のボタンのスクリーン座標（物理 px）。その横に出す。
/// `recent` は「最近の色」に出す色。
pub fn pick(owner: HWND, anchor: RECT, cur: u32, recent: Vec<u32>, pal: Palette, on_change: impl Fn(u32) + 'static) -> Option<u32> {
    // 状態は 1 つだけなので、開いている間は重ねて開かず、開いているほうを前に出す
    thread_local!(static OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) });
    let Some(_open) = ui::Once::enter(&OPEN) else {
        if let Some(h) = with_p(|p| p.hwnd) {
            let _ = unsafe { SetForegroundWindow(h) };
        }
        return None;
    };
    let g = Gfx::new()?;
    unsafe {
        let class = w!("RSDockColorPicker");
        let hinst = ui::register_class(class, Some(proc_), WNDCLASS_STYLES(0))?;
        let dpi = if owner.is_invalid() { 96 } else { GetDpiForWindow(owner).max(96) };
        let style = WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        let ex = WS_EX_DLGMODALFRAME;
        // 作業領域に入りきらなければ、全体を縮めて描く
        let work = ui::work_area(MonitorFromRect(&anchor, MONITOR_DEFAULTTONEAREST));
        let scale = ui::fit_scale(dpi, W, H, work, style, ex);
        let (ww, wh) = ui::frame_size((W * scale).round() as i32, (H * scale).round() as i32, style, ex, dpi);
        // ボタンの右に出す。入らなければ左、それでも入らなければ作業領域に収める
        let gap = (8.0 * scale) as i32;
        let mut x = anchor.right + gap;
        if x + ww > work.right {
            x = anchor.left - gap - ww;
        }
        let x = x.clamp(work.left, (work.right - ww).max(work.left));
        let y = (anchor.top - (60.0 * scale) as i32).clamp(work.top, (work.bottom - wh).max(work.top));

        let Ok(hwnd) = CreateWindowExW(ex, class, w!("色の選択"), style, x, y, ww, wh, owner, None, hinst, None) else {
            return None;
        };
        ui::apply_titlebar(hwnd, pal.dark);
        let font = ui::ui_font(14.0, scale);
        let edits = edit_boxes().map(|b| {
            let style = if b.l == HEX.l { WS_VISIBLE } else { WS_VISIBLE | WINDOW_STYLE(ui::ES_RIGHT) };
            let rect = (
                ((b.l + 10.0) * scale).round() as i32,
                (((b.t + b.b) / 2.0 - 10.0) * scale).round() as i32,
                ((b.w() - 20.0) * scale).round() as i32,
                (20.0 * scale).round() as i32,
            );
            ui::create_edit(hwnd, 0, style, rect, "", Some(font), Some(32))
        });
        let (hh, ss, vv) = rgb_to_hsv(cur);
        PICKER.with(|p| {
            *p.borrow_mut() = Some(Picker {
                hwnd,
                edits,
                font,
                brush_focus: CreateSolidBrush(colorref(pal.input_bg)),
                brush: CreateSolidBrush(colorref(pal.ctl)),
                g,
                pal,
                scale,
                h: hh,
                s: ss,
                v: vv,
                orig: cur,
                recent,
                mode: Mode::Rgb,
                focus: Part::Square,
                drag: None,
                ptr: Pointer::default(),
                mode_rects: Vec::new(),
                sq_bmp: None,
                hue_bmp: None,
                result: None,
                pending: None,
            })
        });
        ON_CHANGE.with(|c| *c.borrow_mut() = Some(Box::new(on_change)));
        sync(None);

        crate::log!("色の選択を開いた: #{cur:06X}");
        // 選んでいる間は元のウィンドウを操作できないようにする
        ui::run_modal(hwnd, owner, hwnd, || with_p(|p| p.result.is_some()).unwrap_or(true), pre_key, notify);
        let ok = with_p(|p| p.result == Some(true)).unwrap_or(false);
        let rgb = with_p(|p| p.rgb()).unwrap_or(cur);
        // キャンセルなら元に戻す
        with_p(|p| p.pending = Some(if ok { rgb } else { cur }));
        notify();
        let _ = DestroyWindow(hwnd);
        if let Some(p) = PICKER.with(|p| p.borrow_mut().take()) {
            let _ = DeleteObject(HGDIOBJ(p.font.0));
            let _ = DeleteObject(HGDIOBJ(p.brush.0));
            let _ = DeleteObject(HGDIOBJ(p.brush_focus.0));
        }
        ON_CHANGE.with(|c| *c.borrow_mut() = None);
        crate::log!("色の選択を閉じた: {}", if ok { hex_of(rgb) } else { "キャンセル".to_string() });
        ok.then_some(rgb)
    }
}

/// 4 つの入力欄の枠（カラーコード、3 つの値）
fn edit_boxes() -> [RectF; 4] {
    [HEX, num_rect(0), num_rect(1), num_rect(2)]
}

/// DPI が変わったとき: フォントを作り直し、入力欄を置き直す。
fn relayout(scale: f32) {
    with_p(|p| unsafe {
        p.scale = scale;
        let old = std::mem::replace(&mut p.font, ui::ui_font(14.0, scale));
        for (e, b) in p.edits.iter().zip(edit_boxes()) {
            SendMessageW(*e, WM_SETFONT, WPARAM(p.font.0 as usize), LPARAM(1));
            let _ = SetWindowPos(
                *e,
                None,
                ((b.l + 10.0) * scale).round() as i32,
                (((b.t + b.b) / 2.0 - 10.0) * scale).round() as i32,
                ((b.w() - 20.0) * scale).round() as i32,
                (20.0 * scale).round() as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
        let _ = DeleteObject(HGDIOBJ(old.0));
        p.sq_bmp = None;
        p.hue_bmp = None;
    });
}

/// 画面から色を取る。色の選択が邪魔にならないよう、その間は隠す。
fn eyedrop(hwnd: HWND) {
    unsafe {
        let _ = ShowWindow(hwnd, SW_HIDE);
        let got = crate::eyedrop::pick(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(hwnd);
        if let Some(rgb) = got {
            crate::log!("スポイト: {}", hex_of(rgb));
            with_p(|p| p.set_rgb(rgb));
            sync(None);
        }
    }
}

fn mouse(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let sc = with_p(|p| p.scale).unwrap_or(1.0);
    (x / sc, y / sc)
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with_p(|p| p.paint(hdc));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_LBUTTONDOWN => {
            let (x, y) = mouse(lparam);
            // 欄からフォーカスを外して、入力を確定する
            let _ = SetFocus(hwnd);
            sync(None);
            let part = with_p(|p| {
                let part = p.part_at(x, y);
                p.ptr.down(part);
                match part {
                    Some(k @ (Part::Square | Part::Hue | Part::Chan(_))) => {
                        if matches!(k, Part::Square | Part::Hue) {
                            p.focus = k;
                        }
                        p.drag = Some(k);
                        p.set_from_point(k, x, y);
                    }
                    Some(Part::Mode(i)) => p.mode = Mode::of(i),
                    _ => {}
                }
                part
            })
            .flatten();
            if part.is_some() {
                sync(None);
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = mouse(lparam);
            let dragging = with_p(|p| {
                if let Some(k) = p.drag {
                    p.set_from_point(k, x, y);
                    true
                } else {
                    let h = p.part_at(x, y).filter(|k| matches!(k, Part::Ok | Part::Cancel | Part::Mode(_) | Part::Eyedrop | Part::Recent(_)));
                    if p.ptr.move_to(h) {
                        let _ = InvalidateRect(hwnd, None, false);
                    }
                    false
                }
            })
            .unwrap_or(false);
            if dragging {
                sync(None);
            }
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse(lparam);
            // 先に押した部品を取り出してから離す（ReleaseCapture で WM_CAPTURECHANGED が来るため）
            let hit = with_p(|p| {
                p.drag = None;
                let at = p.part_at(x, y);
                let hit = p.ptr.up(at);
                match hit {
                    Some(Part::Ok) => p.result = Some(true),
                    Some(Part::Cancel) => p.result = Some(false),
                    Some(Part::Recent(k)) => {
                        if let Some(c) = p.recent.get(k).copied() {
                            p.set_rgb(c);
                        }
                    }
                    _ => {}
                }
                hit
            })
            .flatten();
            let _ = ReleaseCapture();
            match hit {
                Some(Part::Recent(_)) => sync(None),
                Some(Part::Eyedrop) => eyedrop(hwnd),
                _ => {}
            }
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_p(|p| p.drag = None);
            LRESULT(0)
        }
        WM_COMMAND => {
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            let from = HWND(lparam.0 as *mut _);
            if let Some(k) = with_p(|p| p.edits.iter().position(|e| *e == from)).flatten() {
                match code {
                    // 入力中も、読める値になったらすぐ反映する
                    0x0300 /* EN_CHANGE */ => edit_changed(k),
                    // 欄を離れたら、文字を整える
                    0x0200 /* EN_KILLFOCUS */ => sync(None),
                    _ => {}
                }
                let _ = InvalidateRect(hwnd, None, false);
            }
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let focused = GetFocus() == HWND(lparam.0 as *mut _);
            match with_p(|p| {
                ui::edit_colors(hdc, &p.pal, focused);
                if focused {
                    p.brush_focus
                } else {
                    p.brush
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
            with_p(|p| p.result = Some(false));
            LRESULT(0)
        }
        WM_DPICHANGED => {
            relayout(ui::dpi_changed(hwnd, wparam, lparam, W, H));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// 検証用（--color-picker）: 色の選択だけを開き、結果をログに書く。
pub fn debug_open() {
    let r = pick(HWND::default(), RECT { left: 200, top: 200, right: 300, bottom: 240 }, 0x3A7BD5, vec![0xFF8C00, 0x60CDFF], ui::palette(), |c| {
        crate::log!("色の選択: #{c:06X}");
    });
    crate::log!("色の選択の結果: {:?}", r.map(hex_of));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsv_roundtrip() {
        for rgb in [0x000000, 0xFFFFFF, 0xFF0000, 0x00FF00, 0x0000FF, 0x123456, 0xFF8C00, 0x808080, 0x0B2440] {
            let (h, s, v) = rgb_to_hsv(rgb);
            assert_eq!(hsv_to_rgb(h, s, v), rgb, "{rgb:06X}");
            // HSL を通しても同じ色に戻る
            let (sl, l) = sv_to_sl(s, v);
            let (s2, v2) = sl_to_sv(sl, l);
            assert_eq!(hsv_to_rgb(h, s2, v2), rgb, "{rgb:06X} via HSL");
        }
        assert_eq!(hsv_to_rgb(360.0, 1.0, 1.0), 0xFF0000);
        assert_eq!(hsv_to_rgb(120.0, 1.0, 1.0), 0x00FF00);
        // HSL の基準値
        assert_eq!(to_rgb(Mode::Hsl, [0.0, 100.0, 50.0]), 0xFF0000);
        assert_eq!(to_rgb(Mode::Hsl, [0.0, 0.0, 50.0]), 0x808080);
        assert_eq!(to_rgb(Mode::Hsl, [210.0, 100.0, 25.0]), 0x004080);
    }

    #[test]
    fn color_codes() {
        assert_eq!(parse_color("#FF8C00"), Some(0xFF8C00));
        assert_eq!(parse_color("ff8c00"), Some(0xFF8C00));
        assert_eq!(parse_color(" #f80 "), Some(0xFF8800));
        assert_eq!(parse_color("＃ＦＦ８Ｃ００"), Some(0xFF8C00));
        assert_eq!(parse_color("rgb(255, 140, 0)"), Some(0xFF8C00));
        assert_eq!(parse_color("RGB 255 140 0"), Some(0xFF8C00));
        assert_eq!(parse_color("rgb(100%, 0%, 0%)"), Some(0xFF0000));
        assert_eq!(parse_color("hsl(0, 100%, 50%)"), Some(0xFF0000));
        assert_eq!(parse_color("hsl(120,100%,25%)"), Some(0x008000));
        assert_eq!(parse_color("hsv(240, 100%, 100%)"), Some(0x0000FF));
        assert_eq!(parse_color("hsb(0, 0%, 100%)"), Some(0xFFFFFF));
        assert_eq!(parse_color("rgb(1, 2)"), None);
        assert_eq!(parse_color("#12345"), None);
        assert_eq!(parse_color("#GGGGGG"), None);
        assert_eq!(parse_color(""), None);
        assert_eq!(hex_of(0x0B2440), "#0B2440");
    }
}
