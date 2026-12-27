//! フォルダを開いたときのポップアップ。レイヤードウィンドウに、ドックと同じ描画処理で描く。
//!
//! 表示形式は 3 つ。
//! - 縦に展開（List）: フォルダの位置から、アイコンとラベルを縦一列に並べる（角度は付けない）
//! - 吹き出し（Balloon）: フォルダを指す矢印付きのパネルに、格子状に並べる
//! - パネル（Grid）: 画面の中央に、題名付きのパネルを出して格子状に並べる
//!
//! 1 ページに入りきらない分は次のページに分け、端の丸で今のページを示す（ホイール・丸のクリック・左右の矢印キーで切り替える）。
//!
//! クリックで起動して閉じる。外をクリックするか Esc で閉じる。右クリックでアイテムのメニュー。

use std::cell::RefCell;
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::DirectWrite::IDWriteTextLayout;
use windows::Win32::UI::Input::KeyboardAndMouse::{GetAsyncKeyState, VK_ESCAPE, VK_LEFT, VK_RIGHT};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{FolderView, Item, Side};
use crate::icons::{self, IconImage};
use crate::layout::RectF;
use crate::render::Renderer;
use crate::theme::{HlRange, LabelStyle, PanelBg, PopupStyle, Theme};
use crate::ui::{Pointer, WM_MOUSELEAVE};
use windows::Foundation::Numerics::Matrix3x2;
use crate::{dock, launch, motion};

/// ポップアップの置き場所の手がかり（スクリーン座標、物理 px）。
#[derive(Clone, Copy, Debug)]
pub struct Anchor {
    pub side: Side,
    /// フォルダのアイコンの中心（辺に沿った座標）
    pub u: f32,
    /// ドックの内側の境界（ここから画面の内側へ出す。辺に垂直な座標）
    pub edge: f32,
    pub mon: RectF,
    pub work: RectF,
}

pub struct Args {
    /// ドックの何番目のアイテムか
    pub folder: usize,
    pub title: String,
    pub view: FolderView,
    pub items: Vec<(Item, Option<IconImage>)>,
    pub anchor: Anchor,
    pub theme: Theme,
    /// アイコンの大きさ（物理 px）
    pub icon: f32,
    pub label_px: f32,
    pub scale: f32,
    pub dock: HWND,
    /// 背景の画像（画像の背景のとき）と、9 分割の吹き出しのしっぽの画像
    pub bg_img: Option<IconImage>,
    pub tail_img: Option<IconImage>,
    /// フォルダ名の下の飾り線の画像
    pub line_img: Option<IconImage>,
    /// パネルの画面全体の背景を出している間、ドックを背景の上に出す
    pub dock_above: bool,
    /// 画面全体の背景が現れる時間と、消える時間（ms）
    pub backdrop_ms: (i32, i32),
}

const TIMER_ID: usize = 1;
const OPEN_MS: f32 = 160.0;
/// ページを切り替えるときに、中身が横へ滑る時間
const SLIDE_MS: f32 = 240.0;
/// 丸を置く場所の高さ（96 dpi の px）
const DOTS_H: f32 = 22.0;

struct Cell {
    /// アイコンの矩形
    icon: RectF,
    /// 当たり判定とホバー表示の矩形
    hit: RectF,
    /// ラベル（縦に展開のときの背景の矩形、それ以外は文字の位置）
    text: RectF,
}

/// 文字の並びと、その幅・高さ
type TextLine = (IDWriteTextLayout, f32, f32);

/// しっぽの中心、大きさ（回す前）、回す角度
type Tail = ((f32, f32), (f32, f32), f32);

struct Popup {
    hwnd: HWND,
    args: Args,
    renderer: Renderer,
    bmps: Vec<Option<ID2D1Bitmap>>,
    gen: u64,
    cells: Vec<Cell>,
    /// 背景の矩形（吹き出し・パネル）。縦に展開では空
    panel: RectF,
    /// 矢印（吹き出し）
    arrow: Vec<(f32, f32)>,
    title_pos: (f32, f32),
    bounds: RectF,
    ptr: Pointer<usize>,
    opened: Instant,
    /// 開くアニメーションの最後のコマ（t = 1）を画面に出したか
    finished: bool,
    /// 開いたときに押されていたボタン（離されるまで外のクリックとみなさない）
    buttons_at_open: bool,
    /// Esc を離すまで待つ（メニューを閉じた Esc で、フォルダまで閉じない）
    esc_wait: bool,
    /// パネルのとき、画面全体に出す背景のウィンドウ
    backdrop: Option<HWND>,
    /// 画像の背景
    img: ImgBg,
    /// フォルダ名の飾り線（作った世代とビットマップ）
    line_bmp: Option<(u64, ID2D1Bitmap)>,
    /// フォルダ名（先頭）と中のアイテムの名前の文字の並び。`layout` のたびに捨てる
    texts: Vec<Option<TextLine>>,
    pg: Paging,
}

/// ページ分け
#[derive(Default)]
struct Paging {
    /// 今のページ
    page: usize,
    /// 1 ページに並べる数
    per: usize,
    /// ページを示す丸の矩形（1 ページだけなら空）と、クリックを受ける 1 個分の幅
    dots: Vec<RectF>,
    dot_pitch: f32,
    /// 滑っている間、中身を出す範囲
    clip: RectF,
    /// 滑り始めた位置（ページ単位）と時刻
    slide: Option<(f32, Instant)>,
    /// ホイールの、まだ使っていない分
    wheel: i32,
}

/// 画像の背景の描画に使うもの
struct ImgBg {
    slices: Option<crate::theme::Slices>,
    bmps: Vec<Option<ID2D1Bitmap>>,
    tail_bmp: Option<ID2D1Bitmap>,
    gen: u64,
    /// しっぽ（中心、大きさ（回す前）、回す角度）
    tail: Option<Tail>,
    /// 範囲に収めるために中身を縮めた割合（1 で縮めていない）
    fit: f32,
    /// アイテムを並べる範囲（そのままのとき）と、それをプレビューで枠として見せるか
    area: Option<RectF>,
    show_area: bool,
}

impl ImgBg {
    fn new() -> ImgBg {
        ImgBg { slices: None, bmps: Vec::new(), tail_bmp: None, gen: u64::MAX, tail: None, fit: 1.0, area: None, show_area: false }
    }
}

thread_local! {
    static POPUP: RefCell<Option<Popup>> = const { RefCell::new(None) };
    /// 借用中に壊されたフォルダのウィンドウ（借用が終わってから片付ける）
    static DEAD: std::cell::Cell<Option<HWND>> = const { std::cell::Cell::new(None) };
}

fn with_p<R>(f: impl FnOnce(&mut Popup) -> R) -> Option<R> {
    let r = POPUP.with(|p| match p.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    });
    finish_dead();
    r
}

/// 壊されたフォルダの後始末: ドックにフォルダの台を戻させ、画面全体の背景を消し始める
/// （背景があれば、消え終わったときにドックの重なり順も戻させる）。
fn finish(p: Popup) {
    unsafe {
        if p.backdrop.is_some() {
            backdrop::close(p.args.dock, p.args.dock_above);
        }
        let _ = PostMessageW(p.args.dock, dock::WM_APP_REDRAW, WPARAM(0), LPARAM(0));
    }
}

/// 借用中に壊されたフォルダがあれば、借用が終わったいま片付ける（まだ借用中なら、次に回す）。
fn finish_dead() {
    let Some(dead) = DEAD.with(|d| d.take()) else { return };
    let taken = POPUP.with(|p| match p.try_borrow_mut() {
        Ok(mut g) if g.as_ref().is_some_and(|x| x.hwnd == dead) => Ok(g.take()),
        Ok(_) => Ok(None),
        Err(_) => Err(()),
    });
    match taken {
        Ok(Some(p)) => finish(p),
        Ok(None) => {}
        Err(()) => DEAD.with(|d| d.set(Some(dead))),
    }
}

/// 開いているフォルダの番号。
pub fn open_index() -> Option<usize> {
    with_p(|p| p.args.folder)
}

/// カーソルが (x, y)（スクリーン座標）にあるとき、開いたフォルダのためにドックのズームを止めるか。
/// パネルなら、パネルの上にカーソルがあるときだけ止める。
pub fn stops_zoom(x: f32, y: f32) -> bool {
    with_p(|p| p.args.view != FolderView::Grid || p.bounds.contains(x, y)).unwrap_or(false)
}

/// 開くアニメーションや、背景が現れる・消える途中か（最後のコマを出すまでは途中とみなす）。
pub fn animating() -> bool {
    with_p(|p| !p.finished || p.pg.slide.is_some()).unwrap_or(false) || backdrop::fading()
}

/// 画面の更新ごとに呼ばれる。開くアニメーションと、背景の現れ方・消え方を 1 コマ進める。
/// コマの間隔が空いても、最後のコマを必ず出してから止まる。
pub fn on_frame() {
    with_p(|p| {
        if !p.finished {
            p.present();
        }
        if p.pg.slide.is_some() {
            p.step_slide();
        }
    });
    backdrop::step();
}

/// パネルの画面全体の背景を出している間（消える途中も含む）は、開いたフォルダのウィンドウ・背景のウィンドウと、
/// ドックを背景の上に出すか（出すならドックは開いたフォルダのすぐ下、出さないなら背景のすぐ下に置く）。
/// 消える途中は、開いたフォルダのウィンドウは無い。
pub fn covering() -> Option<(Option<HWND>, HWND, bool)> {
    with_p(|p| p.backdrop.map(|b| (Some(p.hwnd), b, p.args.dock_above))).flatten().or_else(|| backdrop::closing().map(|(b, above)| (None, b, above)))
}

/// Windows の「透明効果」がオンか（オフだと画面全体の背景はぼかせない）。
pub fn transparency_enabled() -> bool {
    backdrop::transparency_enabled()
}

pub fn close() {
    let h = with_p(|p| p.hwnd);
    if let Some(h) = h {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// 開いたフォルダと画面全体の背景を、消えるアニメーションなしですぐに片付ける。
pub fn close_now() {
    close();
    backdrop::drop_now();
}

pub fn open(args: Args) {
    close();
    let Ok(renderer) = Renderer::new() else { return };
    unsafe {
        let class = w!("RSDockFolder");
        let Some(hinst) = crate::ui::register_class(class, Some(wnd_proc), WNDCLASS_STYLES(0)) else { return };
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST;
        let Ok(hwnd) = CreateWindowExW(ex, class, w!("フォルダ"), WS_POPUP, 0, 0, 1, 1, None, None, hinst, None) else { return };
        let mut p = Popup::new(hwnd, args, renderer);
        p.buttons_at_open = crate::system::button_down();
        // パネルのときは、タスクバーも含む画面全体に背景を出す。ほかの最前面のウィンドウ（ゲームなど）も覆うように
        // 背景を最前面の一番上に置き、その上にドックとパネルを重ねる。ドックの重なり順は閉じるときに戻す
        let fo = p.args.theme.folder.style(p.args.view);
        if p.args.view == FolderView::Grid && fo.backdrop {
            p.backdrop = backdrop::open(p.args.anchor.mon, fo.backdrop_color, fo.backdrop_blur, fo.backdrop_opacity(true), fo.backdrop_opacity(false), p.args.backdrop_ms);
        }
        let cover = p.backdrop.map(|b| (p.args.dock, b, p.args.dock_above));
        p.layout();
        p.render();
        POPUP.with(|s| *s.borrow_mut() = Some(p));
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        let _ = SetForegroundWindow(hwnd);
        // 前面に出てから重ねる（前面でないと、ほかのウィンドウを最前面にできないことがある）。
        // 覚えたあとなので、ドックの「常に奥」の処理も、背景を出している間だと分かる
        // ドックが一瞬隠れないよう、背景はドックを上げてから、そのすぐ下に出す
        if let Some((dock, back, above)) = cover {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            if above {
                let _ = SetWindowPos(dock, HWND_TOPMOST, 0, 0, 0, 0, flags);
            }
            // ドックを最前面にできなかったときは、背景だけでも最前面に出す
            let raised = above && GetWindowLongW(dock, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST.0 != 0;
            let _ = SetWindowPos(back, if raised { dock } else { HWND_TOPMOST }, 0, 0, 0, 0, flags | SWP_SHOWWINDOW);
            let _ = SetWindowPos(hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
        }
        // タイマーは閉じる判定に使う。かけられなければ一度だけやり直し、だめなら開いたままにならないよう閉じる
        if SetTimer(hwnd, TIMER_ID, 15, None) == 0 && SetTimer(hwnd, TIMER_ID, 15, None) == 0 {
            crate::log!("フォルダのタイマーをかけられないので閉じます");
            let _ = DestroyWindow(hwnd);
            return;
        }
        crate::log!("フォルダを開く");
    }
}

/// ハイライトで囲む範囲（物理 px）。
fn highlight_rect(fo: &PopupStyle, c: &Cell, view: FolderView, s: f32) -> RectF {
    let h = &fo.highlight;
    let (px, py) = (h.pad_x as f32 * s, h.pad_y as f32 * s);
    let grow = |r: &RectF, x: f32, y: f32| RectF::new(r.l - x, r.t - y, r.r + x, r.b + y);
    match h.range {
        HlRange::Icon => grow(&c.icon, px, py),
        // 縦に展開の名前は、背景の付いた札が離れて並ぶので、札の周りは少しだけ広げる
        HlRange::IconText if view == FolderView::List && c.text.w() > 0.0 => {
            let k = |p: i32| p.clamp(0, 6) as f32 * s * 0.5;
            grow(&c.icon, px, py).union(&grow(&c.text, k(h.pad_x), k(h.pad_y)))
        }
        HlRange::IconText => grow(&c.icon.union(&c.text), px, py),
        HlRange::Cell => grow(&c.hit, px, py),
    }
}

/// 下のドックのフォルダを開いたものとして描き、`hover` 番目のアイテムにカーソルがある状態にする。
/// 画像と、フォルダの真上でポップアップが始まる点（画像の px）、既定の見た目のときの高さを返す。
pub fn render_preview(mut args: Args, hover: Option<usize>) -> Option<(IconImage, (f32, f32), f32)> {
    let renderer = Renderer::new().ok()?;
    // 中身の多いフォルダで見本が小さくなりすぎないように、数を限る
    args.items.truncate(12);
    let s = args.scale;
    // 十分に広い仮の画面。フォルダはその下端の中央にあるものとする
    let mon = RectF::new(0.0, 0.0, 2400.0 * s, 1600.0 * s);
    args.anchor = Anchor { side: Side::Bottom, u: mon.w() / 2.0, edge: mon.b - 8.0 * s, mon, work: mon };
    let mut p = Popup::new(HWND::default(), args, renderer);
    p.ptr = Pointer::over(hover);
    p.finished = true;
    // プレビュー欄での置き場所は、編集中の値で動かないよう、既定の見た目の高さから決める
    p.img.show_area = true;
    let edited = std::mem::take(&mut p.args.theme.folder);
    p.layout();
    let nominal = p.bounds.h();
    p.args.theme.folder = edited;
    p.fill_page();
    p.layout();
    if !p.draw() {
        return None;
    }
    let b = p.bounds;
    let (w, h) = (b.r.ceil() as i32 - b.l.floor() as i32, b.b.ceil() as i32 - b.t.floor() as i32);
    // パネルは画面の中央に出るので、見本ではフォルダのすぐ上に置く
    let y = if p.args.view == FolderView::Grid { p.panel.b + 6.0 * s } else { p.args.anchor.edge };
    let at = (p.args.anchor.u - b.l.floor(), y - b.t.floor());
    Some((p.renderer.pixels(w, h)?, at, nominal))
}

/// 縦に展開の名前の見た目。背景を出さないなら、そのための余白も取らない。
fn list_label_style(t: &Theme) -> LabelStyle {
    let mut st = t.list_label();
    if !st.bg {
        (st.bg_pad_x, st.bg_pad_y) = (0, 0);
    }
    st
}

impl Popup {
    fn new(hwnd: HWND, args: Args, renderer: Renderer) -> Popup {
        Popup {
            hwnd,
            args,
            renderer,
            bmps: Vec::new(),
            gen: u64::MAX,
            cells: Vec::new(),
            panel: RectF::default(),
            arrow: Vec::new(),
            title_pos: (0.0, 0.0),
            bounds: RectF::default(),
            ptr: Pointer::default(),
            opened: Instant::now(),
            finished: false,
            buttons_at_open: false,
            esc_wait: false,
            backdrop: None,
            img: ImgBg::new(),
            line_bmp: None,
            texts: Vec::new(),
            pg: Paging::default(),
        }
    }

    /// プレビュー用: 1 ページの最大数を決めているテーマでは、その形が見えるように、アイテムを繰り返して並べる。
    fn fill_page(&mut self) {
        let fo = self.args.theme.folder.style(self.args.view);
        let list = self.args.view == FolderView::List;
        if fo.max_rows == 0 && (list || fo.max_cols == 0) {
            return;
        }
        let or = |v: i32, auto: usize| if v > 0 { v as usize } else { auto };
        let cols = if list { 1 } else { or(fo.max_cols, 5) };
        // 縦の最大数があれば、次のページができる数にする
        let want = cols * or(fo.max_rows, 3) + (fo.max_rows > 0) as usize;
        let n = self.args.items.len();
        if n > 0 {
            for k in n..want {
                let it = self.args.items[k % n].clone();
                self.args.items.push(it);
            }
        }
    }

    fn pages(&self) -> usize {
        self.cells.len().div_ceil(self.pg.per.max(1)).max(1)
    }

    /// ページ `p` に並ぶアイテムの番号。
    fn page_range(&self, p: usize) -> std::ops::Range<usize> {
        let per = self.pg.per.max(1);
        (p * per).min(self.cells.len())..((p + 1) * per).min(self.cells.len())
    }

    /// 今出している位置（ページ単位。滑っている間は途中の値）。
    fn page_pos(&self) -> f32 {
        let to = self.pg.page as f32;
        match self.pg.slide {
            Some((from, at)) => from + (to - from) * motion::ease_out((at.elapsed().as_secs_f32() * 1000.0 / SLIDE_MS).min(1.0)),
            None => to,
        }
    }

    /// ページを切り替えて描き直す。縦に展開はその場で入れ替え、ほかは横へ滑らせる。
    fn turn(&mut self, to: usize) {
        let from = self.page_pos();
        self.pg.page = to;
        self.ptr.press = None;
        if self.args.view == FolderView::List {
            self.hover_under_cursor();
        } else {
            self.pg.slide = Some((from, Instant::now()));
            self.ptr.hover = None;
        }
        self.render();
    }

    /// 滑っている間の 1 コマ。滑り終わったら、カーソルの下のアイテムを選んだ状態にする。
    fn step_slide(&mut self) {
        if self.pg.slide.is_some_and(|(_, at)| at.elapsed().as_secs_f32() * 1000.0 >= SLIDE_MS) {
            self.pg.slide = None;
            self.hover_under_cursor();
        }
        self.render();
    }

    fn hover_under_cursor(&mut self) {
        let mut pt = POINT::default();
        let over = unsafe { GetCursorPos(&mut pt).is_ok() && WindowFromPoint(pt) == self.hwnd };
        self.ptr.hover = if over { self.cell_at(pt.x as f32 + 0.5, pt.y as f32 + 0.5) } else { None };
    }

    /// 丸を `c` を中心に横に並べる。`max_w` に入りきらなければ間隔を詰める。
    fn place_dots(&mut self, pages: usize, c: (f32, f32), max_w: f32) {
        let (dots, pitch) = dots(pages, c, max_w, self.s());
        self.pg.dots = dots;
        self.pg.dot_pitch = pitch;
    }

    /// (x, y) にある丸のページ。
    fn dot_at(&self, x: f32, y: f32) -> Option<usize> {
        let (hw, hh) = (self.pg.dot_pitch / 2.0, DOTS_H * self.s() / 2.0);
        self.pg.dots.iter().position(|d| (x - (d.l + d.r) / 2.0).abs() <= hw && (y - (d.t + d.b) / 2.0).abs() <= hh)
    }

    fn s(&self) -> f32 {
        self.args.scale
    }

    /// 覚えておいた文字の並び（無ければ `make` で作る）。名前が多いと、描くたびに作るのがいちばん重い。
    fn text_line(&mut self, at: usize, make: impl FnOnce(&mut Renderer, &Args) -> Option<TextLine>) -> Option<TextLine> {
        if self.texts.len() <= at {
            self.texts.resize(at + 1, None);
        }
        if self.texts[at].is_none() {
            self.texts[at] = make(&mut self.renderer, &self.args);
        }
        self.texts[at].clone()
    }

    /// 中のアイテムの名前の文字サイズ（物理 px）。0 ならドックのラベルと同じ。
    fn names_px(&self) -> f32 {
        let px = match self.args.theme.folder.style(self.args.view).name_size {
            0 => self.args.label_px,
            n => n as f32 * self.s(),
        };
        px * self.img.fit
    }

    /// 位置と大きさを決める（スクリーン座標）。
    fn layout(&mut self) {
        let s = self.s();
        let a = self.args.anchor;
        let fo = self.args.theme.folder.style(self.args.view).clone();
        let ic = (self.args.icon * fo.icon_scale as f32 / 100.0).max(16.0 * s).round();
        let n = self.args.items.len();
        self.cells.clear();
        self.texts.clear();
        self.arrow.clear();
        self.panel = RectF::default();
        self.img.tail = None;
        self.img.fit = 1.0;
        self.img.area = None;
        self.pg = Paging { page: self.pg.page, per: n.max(1), ..Paging::default() };
        let names_px = self.names_px();
        let st = list_label_style(&self.args.theme);
        self.renderer.set_label_font(&st.font, st.weight, names_px);
        match self.args.view {
            FolderView::List => {
                let pitch = ic + fo.list_gap.max(0) as f32 * s;
                let gap = ((10 + fo.offset) as f32 * s).max(0.0);
                let (px, py) = (st.bg_pad_x as f32 * s, st.bg_pad_y as f32 * s);
                let horiz = a.side.horizontal();
                // 入りきる数
                let avail = match a.side {
                    Side::Bottom => a.edge.min(a.work.b) - a.work.t,
                    Side::Top => a.work.b - a.edge.max(a.work.t),
                    _ => a.work.h(),
                } - gap
                    - 8.0 * s;
                let most = if fo.max_rows > 0 { fo.max_rows as usize } else { usize::MAX };
                let room = |h: f32| ((h / pitch).floor().max(1.0) as usize).min(most);
                // 入りきらなければ、丸の分を空けてページに分ける
                let dots_h = DOTS_H * s;
                let paged = n > room(avail);
                let fit = if paged { room(avail - dots_h) } else { n };
                self.pg.per = fit.max(1);
                // 縦向きのドックでは、フォルダの位置を中心に並べ、タスクバーを除いた範囲に収める
                let mut y_first = a.u - (fit as f32 - 1.0) * pitch / 2.0;
                if !horiz {
                    let top = a.work.t + 8.0 * s + ic / 2.0;
                    let bottom = a.work.b - 8.0 * s - ic / 2.0 - (fit as f32 - 1.0) * pitch - if paged { dots_h } else { 0.0 };
                    y_first = y_first.clamp(top, bottom.max(top));
                }
                let slot = |k: usize| {
                    match a.side {
                        Side::Bottom => (a.u, a.edge.min(a.work.b) - gap - ic / 2.0 - k as f32 * pitch),
                        Side::Top => (a.u, a.edge.max(a.work.t) + gap + ic / 2.0 + k as f32 * pitch),
                        Side::Left => (a.edge + gap + ic / 2.0, y_first + k as f32 * pitch),
                        Side::Right => (a.edge - gap - ic / 2.0, y_first + k as f32 * pitch),
                    }
                };
                for k in 0..n {
                    let (cx, cy) = slot(k % self.pg.per);
                    let icon = RectF::new(cx - ic / 2.0, cy - ic / 2.0, cx + ic / 2.0, cy + ic / 2.0);
                    // 名前を出さない設定なら、ラベルの場所は空にする
                    let (tw, th) = if fo.names {
                        self.renderer.label_layout(&self.args.items[k].0.title).map(|(_, w, h)| (w, h)).unwrap_or((0.0, 0.0))
                    } else {
                        (0.0, 0.0)
                    };
                    let (bw, bh) = (tw + px * 2.0, th + py * 2.0);
                    // ラベルはアイコンの左（左のドックでは右）。画面からはみ出すなら反対側
                    let left_first = a.side != Side::Left;
                    let lx_left = icon.l - 8.0 * s - bw;
                    let lx_right = icon.r + 8.0 * s;
                    let lx = if left_first {
                        if lx_left >= a.mon.l + 4.0 { lx_left } else { lx_right }
                    } else if lx_right + bw <= a.mon.r - 4.0 {
                        lx_right
                    } else {
                        lx_left
                    };
                    let text = if fo.names {
                        RectF::new(lx.round(), (cy - bh / 2.0).round(), lx.round() + bw, (cy - bh / 2.0).round() + bh)
                    } else {
                        RectF::default()
                    };
                    let hit = if fo.names { icon.union(&text) } else { icon }.inflate(3.0 * s);
                    self.cells.push(Cell { icon, hit, text });
                }
                if paged {
                    // 丸は、並びの先の端に置く
                    let (cx, cy) = slot(self.pg.per - 1);
                    let away = ic / 2.0 + dots_h / 2.0 + 2.0 * s;
                    let y = if a.side == Side::Bottom { cy - away } else { cy + away };
                    let max_w = (ic * 2.0).max(120.0 * s).min((cx - a.mon.l).min(a.mon.r - cx) * 2.0 - 24.0 * s);
                    self.place_dots(self.pages(), (cx, y), max_w);
                }
            }
            FolderView::Balloon | FolderView::Grid if self.img_mode() == Some(PanelBg::Fixed) => self.layout_fixed(&fo, ic, names_px),
            FolderView::Balloon | FolderView::Grid => {
                let grid = self.args.view == FolderView::Grid;
                let cell_w = (if fo.names { (ic * 1.7).max(92.0 * s) } else { ic + 20.0 * s } + fo.gap_x as f32 * s).max(ic + 4.0 * s).round();
                let text_h = if fo.names { (names_px * 1.45).ceil() } else { 0.0 };
                let cell_h = (ic + 8.0 * s + text_h + if fo.names { 12.0 } else { 6.0 } * s + fo.gap_y as f32 * s).max(ic + 8.0 * s + text_h).round();
                // アイテムの間隔は、セルとセルの間の空き（選択中の背景や当たり判定には含めない）
                let (gxp, gyp) = (fo.gap_x.max(0) as f32 * s, fo.gap_y.max(0) as f32 * s);
                let pad = (fo.pad + if grid { 8 } else { 0 }) as f32 * s;
                let title_px = fo.title_size as f32 * s;
                // フォルダ名が空欄なら、その分を詰める
                let has_title = !self.args.title.trim().is_empty();
                let title_h = if has_title { (title_px * 1.4 + if grid { 16.0 } else { 10.0 } * s).round() } else { 0.0 };
                // 飾り線の分（線の高さと、下へずらした分）
                let title_h = title_h + if has_title { self.line_size().map(|(_, lh)| lh + (fo.title_line_y.max(0) as f32 + 4.0) * s).unwrap_or(0.0).round() } else { 0.0 };
                let m = 8.0 * s;
                let max_w = if grid { a.work.w() * 0.9 } else { a.work.w() - 2.0 * m };
                let max_h = if grid { a.work.h() * 0.8 } else { (a.mon.h() * 0.75).min(a.mon.w()).min(a.work.h() - 2.0 * m) };
                let g = grid_plan(n, (cell_w, cell_h), (gxp, gyp), pad, title_h, (max_w, max_h), (fo.max_cols.max(0) as usize, fo.max_rows.max(0) as usize), DOTS_H * s);
                let cols = g.cols;
                self.pg.per = g.per;
                let (w, h) = g.size;
                let slice_mode = self.img_mode() == Some(PanelBg::Slice);
                let k_img = fo.image_scale as f32 / 100.0 * s;
                let tail_sz = if !grid && slice_mode && fo.show_arrow { self.args.tail_img.as_ref().map(|t| (t.w as f32 * k_img, t.h as f32 * k_img)) } else { None };
                // しっぽは、吹き出しの縁の幅の半分だけ重ねる
                let ei = match a.side {
                    Side::Bottom => 3,
                    Side::Top => 1,
                    Side::Left => 0,
                    Side::Right => 2,
                };
                let overlap = if slice_mode { self.slice_edges().map(|e| e[ei] as f32 * k_img / 2.0).unwrap_or(0.0) } else { 0.0 };
                let arrow = match tail_sz {
                    Some((_, th)) => (th - overlap).max(0.0),
                    None if slice_mode || !fo.show_arrow => 0.0,
                    None => fo.arrow as f32 * s,
                };
                let gap = ((6 + fo.offset) as f32 * s).max(0.0);
                // 吹き出しはタスクバーを除いた範囲に収める
                let clamp_x = |x: f32| x.clamp(a.work.l + m, (a.work.r - m - w).max(a.work.l + m));
                let clamp_y = |y: f32| y.clamp(a.work.t + m, (a.work.b - m - h).max(a.work.t + m));
                let (x, y) = if grid {
                    (a.work.l + (a.work.w() - w) / 2.0, a.work.t + (a.work.h() - h) / 2.0)
                } else {
                    // 辺に垂直な向きも画面に収める（ドックからの距離が大きいときなど）
                    match a.side {
                        Side::Bottom => (clamp_x(a.u - w / 2.0), clamp_y(a.edge - gap - arrow - h)),
                        Side::Top => (clamp_x(a.u - w / 2.0), clamp_y(a.edge + gap + arrow)),
                        Side::Left => (clamp_x(a.edge + gap + arrow), clamp_y(a.u - h / 2.0)),
                        Side::Right => (clamp_x(a.edge - gap - arrow - w), clamp_y(a.u - h / 2.0)),
                    }
                };
                let (x, y) = (x.round(), y.round());
                self.panel = RectF::new(x, y, x + w, y + h);
                if let Some((tw, th)) = tail_sz {
                    let p = self.panel;
                    let half = tw / 2.0;
                    let along = |lo: f32, hi: f32| a.u.clamp(lo + half, (hi - half).max(lo + half));
                    let (c, rot) = match a.side {
                        Side::Bottom => ((along(p.l, p.r), p.b - overlap + th / 2.0), 0.0),
                        Side::Top => ((along(p.l, p.r), p.t + overlap - th / 2.0), 180.0),
                        Side::Left => ((p.l + overlap - th / 2.0, along(p.t, p.b)), 90.0),
                        Side::Right => ((p.r - overlap + th / 2.0, along(p.t, p.b)), 270.0),
                    };
                    self.img.tail = Some((c, (tw, th), rot));
                }
                if !grid && arrow > 0.0 && !slice_mode {
                    let p = &self.panel;
                    let r = (self.args.theme.folder.style(self.args.view).radius as f32 * s).min(w / 2.0).min(h / 2.0);
                    let lim = |v: f32, lo: f32, hi: f32| v.clamp(lo + r + 2.0 * arrow, (hi - r - 2.0 * arrow).max(lo + r + 2.0 * arrow));
                    self.arrow = match a.side {
                        Side::Bottom => {
                            let u = lim(a.u, p.l, p.r);
                            vec![(u - 2.0 * arrow, p.b - arrow), (u, p.b + arrow), (u + 2.0 * arrow, p.b - arrow)]
                        }
                        Side::Top => {
                            let u = lim(a.u, p.l, p.r);
                            vec![(u - 2.0 * arrow, p.t + arrow), (u, p.t - arrow), (u + 2.0 * arrow, p.t + arrow)]
                        }
                        Side::Left => {
                            let u = lim(a.u, p.t, p.b);
                            vec![(p.l + arrow, u - 2.0 * arrow), (p.l - arrow, u), (p.l + arrow, u + 2.0 * arrow)]
                        }
                        Side::Right => {
                            let u = lim(a.u, p.t, p.b);
                            vec![(p.r - arrow, u - 2.0 * arrow), (p.r + arrow, u), (p.r - arrow, u + 2.0 * arrow)]
                        }
                    };
                }
                self.title_pos = match fo.title_align {
                    crate::theme::TitleAlign::Center => (x + w / 2.0, y + pad - 4.0 * s),
                    crate::theme::TitleAlign::Left => (x + pad, y + pad - 4.0 * s),
                };
                let gx = x + pad;
                let gy = y + pad + title_h;
                // 滑らせるときは、並びの左右を少し広げた範囲の中だけに出す
                let cm = pad.clamp(0.0, 6.0 * s);
                self.pg.clip = RectF::new(gx - cm, y, x + w - pad + cm, y + h);
                if g.pages > 1 {
                    self.place_dots(g.pages, (x + w / 2.0, gy + g.rows as f32 * cell_h - gyp + DOTS_H * s / 2.0), w - pad * 2.0);
                }
                for k in 0..n {
                    let (row, col) = (k % g.per / cols, k % cols);
                    let off = g.row_offset(row, cell_w);
                    let (iw, ih) = (cell_w - gxp, cell_h - gyp);
                    let cx = gx + off + col as f32 * cell_w + iw / 2.0;
                    let cy = gy + row as f32 * cell_h;
                    let icon = RectF::new((cx - ic / 2.0).round(), (cy + 6.0 * s).round(), (cx - ic / 2.0).round() + ic, (cy + 6.0 * s).round() + ic);
                    let text = RectF::new(cx - iw / 2.0 + 4.0 * s, icon.b + 6.0 * s, cx + iw / 2.0 - 4.0 * s, icon.b + 6.0 * s + text_h);
                    let hit = RectF::new(cx - iw / 2.0 + 2.0 * s, cy, cx + iw / 2.0 - 2.0 * s, cy + ih - 2.0 * s);
                    self.cells.push(Cell { icon, hit, text });
                }
            }
        }
        let mut b = self.panel;
        if !self.panel.is_empty() && self.img_mode().is_none() {
            // 影と縁取りの分
            let sh = if fo.shadow { (fo.shadow_size + fo.shadow_y.abs()) as f32 * s } else { 0.0 };
            b = b.inflate(sh.max(fo.border_w as f32 * s) + 2.0 * s);
        }
        for c in &self.cells {
            b = b.union(&c.hit.inflate(4.0 * s));
            // 余白を広げたハイライトが、ウィンドウの端で切れないようにする
            if fo.highlight.visible() {
                b = b.union(&highlight_rect(&fo, c, self.args.view, s).inflate(s));
            }
        }
        for p in &self.arrow {
            b = b.union(&RectF::new(p.0 - 1.0, p.1 - 1.0, p.0 + 1.0, p.1 + 1.0));
        }
        if let Some(d) = self.dots_back() {
            b = b.union(&d.inflate(2.0 * s));
        }
        if let Some(((cx, cy), (tw, th), rot)) = self.img.tail {
            let (hw, hh) = if (rot as i32 / 90) % 2 == 1 { (th / 2.0, tw / 2.0) } else { (tw / 2.0, th / 2.0) };
            b = b.union(&RectF::new(cx - hw - 1.0, cy - hh - 1.0, cx + hw + 1.0, cy + hh + 1.0));
        }
        self.bounds = b.intersect(&a.mon);
    }

    fn render(&mut self) {
        if self.draw() {
            self.present();
        }
    }

    /// 描画先（bounds の大きさの画像）に描く。描けたら true。
    fn draw(&mut self) -> bool {
        let s = self.s();
        let b = self.bounds;
        let (x0, y0) = (b.l.floor() as i32, b.t.floor() as i32);
        let (w, h) = (b.r.ceil() as i32 - x0, b.b.ceil() as i32 - y0);
        if w <= 0 || h <= 0 || self.renderer.begin((x0, y0), w, h).is_err() {
            return false;
        }
        if self.gen != self.renderer.generation {
            self.bmps = vec![None; self.args.items.len()];
            self.gen = self.renderer.generation;
        }
        // 出すアイテムと、そのページの分だけ横へずらす量
        let pos = self.page_pos();
        let shift = self.pg.clip.w();
        let shown: Vec<(usize, f32)> =
            (pos.floor() as usize..=pos.ceil() as usize).flat_map(|p| self.page_range(p).map(move |k| (k, ((p as f32 - pos) * shift).round()))).collect();
        // アイコンは、出すページの分だけ、並べる大きさに高品質に縮小して用意する
        for &(k, _) in &shown {
            if self.bmps[k].is_some() {
                continue;
            }
            let px = self.cells[k].icon.w().round().max(1.0) as u32;
            if let Some(img) = self.args.items[k].1.as_ref() {
                self.bmps[k] = if px < img.w { self.renderer.create_bitmap(&icons::resized(img, px)) } else { self.renderer.create_bitmap(img) };
            }
        }
        let fo = self.args.theme.folder.style(self.args.view).clone();
        let font = fo.font_or(&self.args.theme.label.font).to_string();
        let mode = self.img_mode();
        if let Some(m) = mode {
            self.draw_image_bg(m);
        }
        // 縦に展開でページがあるときは、アイテムの間のすき間でもホイールを受け取れるように、見えない濃さで塗っておく
        // （完全に透明な場所のマウス操作は、後ろのウィンドウへ抜ける）
        if let (FolderView::List, Some(d)) = (self.args.view, self.dots_back()) {
            let all = self.page_range(self.pg.page).fold(d, |a, k| a.union(&self.cells[k].hit));
            self.renderer.fill_round(&all, 0.0, 0x000000, 1.0 / 255.0);
        }
        let r = &self.renderer;
        if !self.panel.is_empty() && mode.is_none() {
            let p = self.panel;
            let radius = (fo.radius as f32 * s).min(p.w() / 2.0).min(p.h() / 2.0);
            // 影（少しずつ大きい角丸を薄く重ねる）
            if fo.shadow && fo.shadow_op > 0 && fo.shadow_size > 0 {
                let n = 7;
                let a = fo.shadow_op as f32 / 100.0 / n as f32;
                r.round_shadow(&p.offset(0.0, fo.shadow_y as f32 * s), radius, (fo.shadow_color, a), fo.shadow_size as f32 * s, n);
            }
            // 矢印付きの吹き出しは、パネルと矢印を 1 つの輪郭にまとめて塗り・縁取りする（継ぎ目を出さない）
            let bw = if fo.border_op > 0 { fo.border_w as f32 * s } else { 0.0 };
            let inner = p.inflate(-bw / 2.0);
            let ir = (radius - bw / 2.0).max(0.0);
            let geo: Option<windows::Win32::Graphics::Direct2D::ID2D1Geometry> = if self.arrow.is_empty() {
                r.round_geometry(&inner, ir)
            } else {
                r.balloon_geometry(&inner, ir, &self.arrow).and_then(|g| windows::core::Interface::cast(&g).ok())
            };
            if let Some(g) = geo {
                let a = fo.panel_op as f32 / 100.0;
                if fo.gradient {
                    r.fill_geometry_linear(&g, (0.0, p.t), fo.panel, a, (0.0, p.b), fo.panel2, fo.panel2_op as f32 / 100.0);
                } else {
                    r.fill_any(&g, fo.panel, a);
                }
                if bw > 0.0 {
                    r.stroke_any(&g, fo.border, fo.border_op as f32 / 100.0, bw);
                }
            }
        }
        let view = self.args.view;
        if view != FolderView::List && !self.args.title.trim().is_empty() {
            let px = fo.title_size as f32 * s;
            let maxw = self.panel.w() - 32.0 * s;
            if let Some((tl, tw, _)) = self.text_line(0, |r, a| r.text_layout_fit(&font, &a.title, px, fo.title_weight, maxw)) {
                let x = match fo.title_align {
                    crate::theme::TitleAlign::Center => self.title_pos.0 - tw / 2.0,
                    crate::theme::TitleAlign::Left => self.title_pos.0,
                };
                self.renderer.draw_text(&tl, x.round(), self.title_pos.1.round(), fo.title_color, fo.title_op as f32 / 100.0);
                // 飾り線は、フォルダ名の下の中央に置く
                if let Some((lw, lh)) = self.line_size() {
                    if self.line_bmp.as_ref().map(|(g, _)| *g != self.renderer.generation).unwrap_or(true) {
                        self.line_bmp = self.args.line_img.as_ref().and_then(|i| self.renderer.create_bitmap(i)).map(|b| (self.renderer.generation, b));
                    }
                    if let Some((_, b)) = self.line_bmp.as_ref() {
                        let th = px * 1.3;
                        let cx = x + tw / 2.0;
                        let ly = (self.title_pos.1 + th + fo.title_line_y as f32 * s).round();
                        let lx = (cx - lw / 2.0).round();
                        self.renderer.draw_bitmap(b, &RectF::new(lx, ly, lx + lw, ly + lh), 1.0);
                    }
                }
            }
        }
        // プレビューでは、アイテムを並べる範囲を枠で示す
        if let (true, Some(a)) = (self.img.show_area, self.img.area) {
            self.renderer.stroke_round(&a.inflate(-0.5), 2.0 * s, 0x3A8DFF, 0.9, 1.5 * s);
        }
        let st = list_label_style(&self.args.theme);
        let names_px = self.names_px();
        let hovered = self.ptr.hover.filter(|k| *k < self.cells.len() && fo.highlight.visible());
        let pressed = hovered.is_some_and(|k| self.ptr.st(k).press);
        // 後ろに出すハイライトは、余白を広げても隣のアイテムを隠さないように、すべてのアイテムより先に描く
        if let Some(k) = hovered.filter(|_| !fo.highlight.front) {
            self.renderer.highlight(&highlight_rect(&fo, &self.cells[k], view, s), &fo.highlight, pressed, 1.0, s);
        }
        let sliding = self.pg.slide.is_some();
        if sliding {
            self.renderer.push_clip(&self.pg.clip);
        }
        for &(k, dx) in &shown {
            if sliding {
                self.renderer.set_local(&Matrix3x2::translation(dx, 0.0));
            }
            let c = &self.cells[k];
            let base = (self.args.icon / s).max(1.0);
            let ir = c.icon.adjusted(&self.args.items[k].0.adj, c.icon.w() / base);
            match self.bmps.get(k).cloned().flatten() {
                Some(bmp) => self.renderer.draw_bitmap(&bmp, &ir, 1.0),
                None => {
                    let rr = c.icon.inflate(-c.icon.w() * 0.08);
                    self.renderer.fill_round(&rr, rr.w() * 0.2, 0x6C7A96, 0.9);
                }
            }
            if hovered == Some(k) && fo.highlight.front {
                self.renderer.highlight(&highlight_rect(&fo, c, view, s), &fo.highlight, pressed, 1.0, s);
            }
            let text = c.text;
            if !fo.names {
                continue;
            }
            if view == FolderView::List {
                if let Some((tl, _, _)) = self.text_line(k + 1, |r, a| r.label_layout(&a.items[k].0.title)) {
                    let t = text;
                    let (tx, ty) = (t.l + st.bg_pad_x as f32 * s, t.t + st.bg_pad_y as f32 * s);
                    if !st.bg {
                        // 文字のすき間でもクリックを受け取れるように、見えない濃さで塗っておく
                        self.renderer.fill_round(&t, 0.0, 0, 1.0 / 255.0);
                    }
                    self.renderer.draw_label(&tl, &t, tx, ty, &st, s);
                }
            } else if let Some((tl, tw, _)) = self.text_line(k + 1, |r, a| r.text_layout_fit(&font, &a.items[k].0.title, names_px, fo.name_weight, text.w())) {
                let x = (text.l + (text.w() - tw) / 2.0).round();
                self.renderer.draw_text(&tl, x, text.t.round(), fo.text, fo.text_op as f32 / 100.0);
            }
        }
        if sliding {
            self.renderer.reset_local();
            self.renderer.pop_clip();
        }
        self.draw_dots(&fo, &st, pos);
        self.renderer.end()
    }

    /// 縦に展開では、丸がデスクトップの上でも見えるように下地を付ける。その範囲（ほかの形式では丸の範囲）。
    fn dots_back(&self) -> Option<RectF> {
        let (a, b) = (self.pg.dots.first()?, self.pg.dots.last()?);
        let r = a.union(b);
        Some(if self.args.view == FolderView::List { r.inflate(5.0 * self.s()) } else { r })
    }

    /// ページを示す丸。今のページは濃く、ほかは薄く出す（滑っている間は、濃さも移っていく）。
    fn draw_dots(&self, fo: &PopupStyle, st: &LabelStyle, pos: f32) {
        let Some(back) = self.dots_back() else { return };
        let (color, op) = if self.args.view == FolderView::List {
            if st.bg {
                self.renderer.fill_round(&back, back.h() / 2.0, st.bg_color, st.bg_op as f32 / 100.0);
            }
            (st.color, st.op)
        } else {
            (fo.text, fo.text_op)
        };
        for (p, d) in self.pg.dots.iter().enumerate() {
            let near = (1.0 - (p as f32 - pos).abs()).max(0.0);
            self.renderer.fill_ellipse((d.l + d.r) / 2.0, (d.t + d.b) / 2.0, d.w() / 2.0, color, op as f32 / 100.0 * (0.35 + 0.65 * near));
        }
    }

    /// 開くアニメーション（フェードと、ドックから離れる向きへの小さな移動）に合わせて反映する。
    fn present(&mut self) {
        let b = self.bounds;
        let (x0, y0) = (b.l.floor() as i32, b.t.floor() as i32);
        let (w, h) = (b.r.ceil() as i32 - x0, b.b.ceil() as i32 - y0);
        let t = (self.opened.elapsed().as_secs_f32() * 1000.0 / OPEN_MS).min(1.0);
        self.finished = t >= 1.0;
        let e = motion::ease_out(t);
        let d = ((1.0 - e) * 10.0 * self.s()).round() as i32;
        let (dx, dy) = if self.args.view == FolderView::Grid {
            (0, 0)
        } else {
            match self.args.anchor.side {
                Side::Bottom => (0, d),
                Side::Top => (0, -d),
                Side::Left => (-d, 0),
                Side::Right => (d, 0),
            }
        };
        self.renderer.present_alpha(self.hwnd, x0 + dx, y0 + dy, w, h, (e * 255.0).round() as u8);
    }

    /// 飾り線を描く大きさ（物理 px）。飾り線が無ければ None。
    fn line_size(&self) -> Option<(f32, f32)> {
        if self.args.view == FolderView::List {
            return None;
        }
        let img = self.args.line_img.as_ref()?;
        let k = self.s() * self.args.theme.folder.style(self.args.view).title_line_scale as f32 / 100.0;
        Some(((img.w as f32 * k).round().max(1.0), (img.h as f32 * k).round().max(1.0)))
    }

    /// 背景に使う画像の種類（縦に展開・図形・画像が読めないときは None）。
    fn img_mode(&self) -> Option<PanelBg> {
        if self.args.view == FolderView::List {
            return None;
        }
        match self.args.theme.folder.style(self.args.view).bg {
            PanelBg::Shape => None,
            m => self.args.bg_img.as_ref().map(|_| m),
        }
    }

    /// 9 分割の縁の幅（画像の px。左・上・右・下）。
    fn slice_edges(&self) -> Option<[u32; 4]> {
        let fo = self.args.theme.folder.style(self.args.view);
        self.args.bg_img.as_ref().map(|img| crate::theme::fit_edges(fo.slice, img.w, img.h))
    }

    /// 画像をそのまま背景にするときの配置。決めた範囲にアイテムを並べ、入りきらなければ縮める。
    fn layout_fixed(&mut self, fo: &PopupStyle, ic: f32, names_px: f32) {
        let s = self.s();
        let a = self.args.anchor;
        let grid = self.args.view == FolderView::Grid;
        let Some((img_w, img_h)) = self.args.bg_img.as_ref().map(|i| (i.w as f32, i.h as f32)) else { return };
        // 画像が画面より大きければ、画面に入る大きさまで縮める（ほかの形式の上限と同じく、画面の外に出さない）
        let lim = a.work;
        let k = (fo.image_scale as f32 / 100.0 * s).min(lim.w() / img_w.max(1.0)).min(lim.h() / img_h.max(1.0));
        let (w, h) = ((img_w * k).round(), (img_h * k).round());
        let gap = ((6 + fo.offset) as f32 * s).max(0.0);
        let (mut x, mut y) = if grid {
            (a.work.l + (a.work.w() - w) / 2.0, a.work.t + (a.work.h() - h) / 2.0)
        } else {
            match a.side {
                Side::Bottom => (a.u - w / 2.0, a.edge - gap - h),
                Side::Top => (a.u - w / 2.0, a.edge + gap),
                Side::Left => (a.edge + gap, a.u - h / 2.0),
                Side::Right => (a.edge - gap - w, a.u - h / 2.0),
            }
        };
        x += fo.image_x as f32 * s;
        y += fo.image_y as f32 * s;
        // 画面からはみ出すなら押し戻す（大きいときは左上をそろえる）。吹き出しはタスクバーも避ける
        let area = if grid { a.mon } else { a.work };
        x = x.clamp(area.l, (area.r - w).max(area.l));
        y = y.clamp(area.t, (area.b - h).max(area.t));
        let (x, y) = (x.round(), y.round());
        self.panel = RectF::new(x, y, x + w, y + h);
        // 範囲（画像の px）。幅か高さが 0 なら画像全体から内側の余白を除いた範囲
        let pad = fo.pad as f32 / k.max(0.01) * s;
        let mut ar = if fo.area[2] > 0 && fo.area[3] > 0 {
            [fo.area[0] as f32, fo.area[1] as f32, fo.area[2] as f32, fo.area[3] as f32]
        } else {
            [pad, pad, (img_w - pad * 2.0).max(1.0), (img_h - pad * 2.0).max(1.0)]
        };
        let mut tp = [fo.title_pos[0] as f32, fo.title_pos[1] as f32];
        if fo.flip {
            ar[0] = img_w - ar[0] - ar[2];
            tp[0] = img_w - tp[0];
        }
        let area = RectF::new(x + ar[0] * k, y + ar[1] * k, x + (ar[0] + ar[2]) * k, y + (ar[1] + ar[3]) * k);
        self.title_pos = (x + tp[0] * k, y + tp[1] * k);
        self.img.area = Some(area);
        // 入りきる大きさを探す（100% から下限まで 5% ずつ）
        let n = self.args.items.len().max(1);
        let most = |v: i32| if v > 0 { v as usize } else { usize::MAX };
        let (most_cols, most_rows) = (most(fo.max_cols), most(fo.max_rows));
        let dots_h = DOTS_H * s;
        let min = fo.min_scale.clamp(20, 100) as f32 / 100.0;
        let metrics = |f: f32| {
            let icf = (ic * f).round().max(8.0);
            let npx = names_px * f;
            let cw = (if fo.names { (icf * 1.7).max(92.0 * s * f) } else { icf + 20.0 * s * f } + fo.gap_x as f32 * s).max(icf + 4.0 * s).round();
            let th = if fo.names { (npx * 1.45).ceil() } else { 0.0 };
            let ch = (icf + 8.0 * s * f + th + if fo.names { 12.0 } else { 6.0 } * s * f + fo.gap_y as f32 * s).max(icf + 8.0 * s + th).round();
            (icf, cw, ch, th)
        };
        let (gxp, gyp) = (fo.gap_x.max(0) as f32 * s, fo.gap_y.max(0) as f32 * s);
        let mut f = 1.0f32;
        let (mut icf, mut cw, mut ch, mut th) = metrics(f);
        let mut cols;
        loop {
            cols = (((area.w() + gxp) / cw).floor() as usize).clamp(1, n.min(most_cols));
            // 縦の最大数でページに分けるなら、丸の分も空ける
            let need = n.div_ceil(cols);
            let (rows, dh) = if need > most_rows { (most_rows, dots_h) } else { (need, 0.0) };
            if rows as f32 * ch - gyp <= area.h() - dh + 0.5 || f <= min + 1e-3 {
                break;
            }
            f = (f - 0.05).max(min);
            (icf, cw, ch, th) = metrics(f);
        }
        self.img.fit = f;
        // 下限まで縮めても入りきらない分は、次のページに分ける（範囲の外や画面の外に当たり判定を作らない）
        let room = |h: f32| (((h + gyp + 0.5) / ch).floor() as usize).max(1).min(most_rows);
        let need = n.div_ceil(cols);
        let paged = need > room(area.h());
        let rows = if paged { room(area.h() - dots_h) } else { need };
        let body = area.h() - if paged { dots_h } else { 0.0 };
        self.pg.per = rows * cols;
        self.pg.clip = area;
        if paged {
            self.place_dots(n.div_ceil(rows * cols), ((area.l + area.r) / 2.0, area.b - dots_h / 2.0), area.w());
        }
        // 範囲の中で上下左右の中央に寄せる（1 ページだけなら最後の行も中央。ページに分けたら左から詰める）
        let gx = area.l + (area.w() - (cols as f32 * cw - gxp)).max(0.0) / 2.0;
        let gy = area.t + (body - (rows as f32 * ch - gyp)).max(0.0) / 2.0;
        let (iw, ih) = (cw - gxp, ch - gyp);
        let count = self.args.items.len();
        for k2 in 0..count {
            let (row, col) = (k2 % self.pg.per / cols, k2 % cols);
            let in_row = if !paged && row == rows - 1 { count - row * cols } else { cols };
            let off = (cols - in_row) as f32 * cw / 2.0;
            let cx = gx + off + col as f32 * cw + iw / 2.0;
            let cy = gy + row as f32 * ch;
            let icon = RectF::new((cx - icf / 2.0).round(), (cy + 6.0 * s * f).round(), (cx - icf / 2.0).round() + icf, (cy + 6.0 * s * f).round() + icf);
            let text = RectF::new(cx - iw / 2.0 + 4.0 * s, icon.b + 6.0 * s * f, cx + iw / 2.0 - 4.0 * s, icon.b + 6.0 * s * f + th);
            let hit = RectF::new(cx - iw / 2.0 + 2.0 * s, cy, cx + iw / 2.0 - 2.0 * s, cy + ih - 2.0 * s);
            self.cells.push(Cell { icon, hit, text });
        }
    }

    /// 画像の背景（9 分割・そのまま）と、しっぽを描く。
    fn draw_image_bg(&mut self, mode: PanelBg) {
        let s = self.s();
        let fo = self.args.theme.folder.style(self.args.view).clone();
        let k = fo.image_scale as f32 / 100.0 * s;
        if self.img.gen != self.renderer.generation {
            self.img.bmps.clear();
            match mode {
                PanelBg::Slice => {
                    if self.img.slices.is_none() {
                        self.img.slices = self.args.bg_img.as_ref().map(|i| crate::theme::cut(i, fo.slice));
                    }
                    if let Some(sl) = &self.img.slices {
                        self.img.bmps = self.renderer.create_bitmaps(&sl.parts);
                    }
                }
                PanelBg::Fixed => {
                    let b = self.args.bg_img.as_ref().and_then(|i| self.renderer.create_bitmap(i));
                    self.img.bmps.push(b);
                }
                PanelBg::Shape => {}
            }
            self.img.tail_bmp = self.args.tail_img.as_ref().and_then(|i| self.renderer.create_bitmap(i));
            self.img.gen = self.renderer.generation;
        }
        let p = self.panel;
        let r = &self.renderer;
        match mode {
            PanelBg::Fixed => {
                if let Some(Some(b)) = self.img.bmps.first() {
                    if fo.flip {
                        let cx = (p.l + p.r) / 2.0;
                        r.set_local(&Matrix3x2 { M11: -1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 2.0 * cx, M32: 0.0 });
                    }
                    r.draw_bitmap(b, &p, 1.0);
                    r.reset_local();
                }
            }
            PanelBg::Slice => {
                let Some(e) = self.img.slices.as_ref().map(|sl| sl.edge) else { return };
                r.draw_nine(&self.img.bmps, e, k, &p, 1.0);
            }
            PanelBg::Shape => {}
        }
        // しっぽ（下のドックに向けた画像を、ドックの向きに合わせて回す）
        if let (Some(((cx, cy), (tw, th), rot)), Some(b)) = (self.img.tail, self.img.tail_bmp.as_ref()) {
            let (sn, cs) = rot.to_radians().sin_cos();
            r.set_local(&Matrix3x2 { M11: cs, M12: sn, M21: -sn, M22: cs, M31: cx - cx * cs + cy * sn, M32: cy - cx * sn - cy * cs });
            r.draw_bitmap(b, &RectF::new(cx - tw / 2.0, cy - th / 2.0, cx + tw / 2.0, cy + th / 2.0), 1.0);
            r.reset_local();
        }
    }

    fn cell_at(&self, x: f32, y: f32) -> Option<usize> {
        // 滑っている間は、まだその場所に出ていないアイテムを選ばない
        if self.pg.slide.is_some() {
            return None;
        }
        self.page_range(self.pg.page).find(|k| self.cells[*k].hit.contains(x, y))
    }
}

/// 吹き出しとパネルの格子の並べ方。
#[derive(Debug, PartialEq)]
struct GridPlan {
    cols: usize,
    rows: usize,
    /// 並べるアイテムの数、1 ページに並べる数、ページの数
    n: usize,
    per: usize,
    pages: usize,
    /// パネルの幅と高さ
    size: (f32, f32),
}

/// `n` 個を格子に並べる。列は 4 個までならその数、12 個までは 4 列、それより多ければ 5 列。
/// 幅が `max.0` を超えるなら列を減らし（減らした分は行が増える）、高さが `max.1` に入る行数までにする。
/// `most` は横と縦の最大数（0 で上の決まり）。入りきらない分は次のページに分け、丸の分 `dots_h` だけ高くする。
/// `cell` はセルの大きさ（間隔を含む）、`gap` はセルとセルの間の空き（最後の列・行の後ろには付けない）。
#[allow(clippy::too_many_arguments)]
fn grid_plan(n: usize, cell: (f32, f32), gap: (f32, f32), pad: f32, title_h: f32, max: (f32, f32), most: (usize, usize), dots_h: f32) -> GridPlan {
    let mut cols = if most.0 > 0 { n.clamp(1, most.0) } else if n <= 4 { n.max(1) } else if n <= 12 { 4 } else { 5 };
    while cols > 1 && cols as f32 * cell.0 - gap.0 + pad * 2.0 > max.0 {
        cols -= 1;
    }
    let room = |dots: f32| {
        let r = (((max.1 - pad * 2.0 - title_h - dots + gap.1) / cell.1).floor().max(1.0)) as usize;
        if most.1 > 0 { r.min(most.1) } else { r }
    };
    let need = n.div_ceil(cols).max(1);
    let (rows, dots) = if need <= room(0.0) { (need, 0.0) } else { (room(dots_h), dots_h) };
    let per = rows * cols;
    let size = (cols as f32 * cell.0 - gap.0 + pad * 2.0, pad * 2.0 + title_h + rows as f32 * cell.1 - gap.1 + dots);
    GridPlan { cols, rows, n, per, pages: n.div_ceil(per).max(1), size }
}

impl GridPlan {
    /// 行 `row` の左端のずらし量。最後の行は、足りない分の半分だけずらして中央に寄せる。
    /// ページに分けたときは、どの行も左から詰める。
    fn row_offset(&self, row: usize, cell_w: f32) -> f32 {
        let in_row = if self.pages == 1 && row + 1 == self.rows { self.n - row * self.cols } else { self.cols };
        (self.cols - in_row) as f32 * cell_w / 2.0
    }
}

/// ページを示す丸 `pages` 個の矩形と、中心の間隔。`max_w` に入りきらなければ、間隔と丸を詰める。
fn dots(pages: usize, c: (f32, f32), max_w: f32, s: f32) -> (Vec<RectF>, f32) {
    let pitch = (18.0 * s).min(max_w.max(1.0) / pages.max(1) as f32);
    let r = (8.0 * s).min(pitch * 0.7) / 2.0;
    let x0 = c.0 - (pages.max(1) - 1) as f32 * pitch / 2.0;
    let at = |p: usize| x0 + p as f32 * pitch;
    ((0..pages).map(|p| RectF::new(at(p) - r, c.1 - r, at(p) + r, c.1 + r)).collect(), pitch)
}

/// `to`（今のページとページ数から、行き先を決める）へページを切り替える。
fn go(to: impl FnOnce(usize, usize) -> usize) {
    let moved = with_p(|p| {
        let page = to(p.pg.page, p.pages()).min(p.pages() - 1);
        if crate::menu::open_for(p.hwnd) || page == p.pg.page {
            return false;
        }
        p.turn(page);
        true
    });
    if moved == Some(true) {
        dock::with_dock(|d| d.wake_frames());
    }
}

fn screen_pos(hwnd: HWND, lparam: LPARAM) -> (f32, f32) {
    let mut pt = POINT { x: (lparam.0 & 0xFFFF) as i16 as i32, y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32 };
    unsafe {
        let _ = windows::Win32::Graphics::Gdi::ClientToScreen(hwnd, &mut pt);
    }
    (pt.x as f32 + 0.5, pt.y as f32 + 0.5)
}

/// アイテムを起動して閉じる。
fn launch_item(k: usize) {
    let Some((item, folder, hwnd)) = with_p(|p| (p.args.items.get(k).map(|e| e.0.clone()), p.args.folder, p.hwnd)) else { return };
    let Some(item) = item else { return };
    unsafe {
        let _ = DestroyWindow(hwnd);
    }
    dock::with_dock(|d| d.start_bounce(folder));
    dock::launch_item(&item, None);
}

const ID_OPEN: usize = 1;
const ID_LOCATION: usize = 2;
const ID_TAKE_OUT: usize = 3;
const ID_REMOVE: usize = 4;
const ID_PROPS: usize = 5;

fn item_menu(hwnd: HWND, k: usize) {
    let Some((title, folder)) = with_p(|p| (p.args.items.get(k).map(|e| e.0.title.clone()), p.args.folder)) else { return };
    let Some(title) = title else { return };
    let lock = dock::with_dock(|d| d.cfg.lock_items).unwrap_or(false);
    use crate::menu::Item as MItem;
    let can_edit = !lock;
    let items = vec![
        MItem::new(ID_OPEN, format!("「{title}」を開く")),
        MItem::new(ID_LOCATION, "ファイルの場所を開く"),
        MItem::new(ID_PROPS, crate::words::PROPS).enabled(can_edit),
        MItem::sep(),
        MItem::new(ID_TAKE_OUT, "フォルダから出す").enabled(can_edit),
        MItem::new(ID_REMOVE, "アイテムを削除").enabled(can_edit),
    ];
    let cmd = unsafe {
        let mut pt = POINT::default();
        let _ = GetCursorPos(&mut pt);
        let r = crate::menu::track(hwnd, pt.x, pt.y, items);
        with_p(|p| {
            p.buttons_at_open = true; // メニューを閉じたクリックは外のクリックとみなさない
            p.esc_wait = true;
        });
        r
    };
    match cmd {
        ID_OPEN => launch_item(k),
        ID_PROPS => {
            close();
            crate::props::open(crate::props::Addr::Child(folder, k));
        }
        ID_LOCATION => {
            if let Some(Some(item)) = with_p(|p| p.args.items.get(k).map(|e| e.0.clone())) {
                close();
                launch::open_location(&item);
            }
        }
        ID_TAKE_OUT | ID_REMOVE => {
            close();
            let reopen = dock::with_dock(|d| {
                if cmd == ID_TAKE_OUT {
                    d.folder_take_out(folder, k)
                } else {
                    d.folder_remove_child(folder, k)
                }
            })
            .unwrap_or(false);
            if reopen {
                dock::with_dock(|d| d.open_folder(folder));
            }
        }
        _ => {}
    }
}

/// Esc でフォルダを閉じるか。メニューを出している間と、そのメニューを閉じた Esc を離すまでは閉じない。
fn esc_closes(down: bool, menu_open: bool, wait: &mut bool) -> bool {
    if menu_open {
        return false;
    }
    *wait &= down;
    down && !*wait
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_MOUSEACTIVATE => LRESULT(MA_ACTIVATE as isize),
        WM_TIMER => {
            // 外のクリックの監視（開くアニメーションは on_frame で進める）
            let done = with_p(|p| {
                if crate::menu::open_for(hwnd) {
                    return false;
                }
                let down = crate::system::button_down();
                if !down {
                    p.buttons_at_open = false;
                    return false;
                }
                if p.buttons_at_open {
                    return false;
                }
                // ポップアップの中身とドックの上のクリックは除く（ドックは自分で開け閉めする）
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let (x, y) = (pt.x as f32 + 0.5, pt.y as f32 + 0.5);
                let inside = p.page_range(p.pg.page).any(|k| p.cells[k].hit.contains(x, y)) || p.dot_at(x, y).is_some() || p.panel.contains(x, y);
                let mut dr = RECT::default();
                let _ = GetWindowRect(p.args.dock, &mut dr);
                let on_dock = pt.x >= dr.left && pt.x < dr.right && pt.y >= dr.top && pt.y < dr.bottom;
                !inside && !on_dock
            })
            .unwrap_or(false);
            let esc = (GetAsyncKeyState(VK_ESCAPE.0 as i32) as u16 & 0x8000) != 0;
            if done || with_p(|p| esc_closes(esc, crate::menu::open_for(hwnd), &mut p.esc_wait)).unwrap_or(false) {
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            if (wparam.0 & 0xFFFF) as u32 == WA_INACTIVE && !crate::menu::open_for(hwnd) {
                let _ = PostMessageW(hwnd, WM_CLOSE, WPARAM(0), LPARAM(0));
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            match wparam.0 as u16 {
                k if k == VK_ESCAPE.0 => {
                    if !crate::menu::open_for(hwnd) && !with_p(|p| p.esc_wait).unwrap_or(false) {
                        let _ = DestroyWindow(hwnd);
                    }
                }
                k if k == VK_LEFT.0 => go(|p, _| p.saturating_sub(1)),
                k if k == VK_RIGHT.0 => go(|p, _| p + 1),
                _ => {}
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
            let raw = (wparam.0 >> 16) as i16 as i32;
            // 下と右へ回すと次のページ。細かく動くホイールでも、1 目盛り分たまってから 1 ページ動かす
            let d = if msg == WM_MOUSEWHEEL { -raw } else { raw };
            let n = with_p(|p| {
                if p.pg.wheel.signum() * d.signum() < 0 {
                    p.pg.wheel = 0;
                }
                p.pg.wheel += d;
                let n = p.pg.wheel / WHEEL_DELTA as i32;
                p.pg.wheel %= WHEEL_DELTA as i32;
                n
            })
            .unwrap_or(0);
            if n != 0 {
                go(|p, _| (p as i32 + n).max(0) as usize);
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            let (x, y) = screen_pos(hwnd, lparam);
            let changed = with_p(|p| {
                p.ptr.track(hwnd);
                // ウィンドウの外で離したときは、押した状態を残さない（0x0001 = MK_LBUTTON）
                if wparam.0 & 0x0001 == 0 {
                    p.ptr.press = None;
                }
                let h = p.cell_at(x, y);
                p.ptr.move_to(h)
            })
            .unwrap_or(false);
            if changed {
                with_p(|p| p.render());
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_p(|p| {
                if p.ptr.leave(false) {
                    p.render();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = screen_pos(hwnd, lparam);
            with_p(|p| {
                let at = p.cell_at(x, y);
                p.ptr.down(at);
                if at.is_some() && p.args.theme.folder.style(p.args.view).highlight.press != 100 {
                    p.render();
                }
            });
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = screen_pos(hwnd, lparam);
            with_p(|p| {
                if p.ptr.press.take().is_some() && p.args.theme.folder.style(p.args.view).highlight.press != 100 {
                    p.render();
                }
            });
            if let Some(Some(k)) = with_p(|p| p.cell_at(x, y)) {
                launch_item(k);
            } else if let Some(Some(page)) = with_p(|p| p.dot_at(x, y)) {
                go(|_, _| page);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            let (x, y) = screen_pos(hwnd, lparam);
            if let Some(Some(k)) = with_p(|p| p.cell_at(x, y)) {
                item_menu(hwnd, k);
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(hwnd, TIMER_ID);
            // 中身を消していたフォルダの台を元に戻す（画面全体の背景を出していたら、ドックの重なり順も戻す）。
            // 借用中（描画中など）に壊されたときは、借用が終わってから片付ける（with_p の最後）
            let taken = POPUP.with(|p| match p.try_borrow_mut() {
                Ok(mut g) if g.as_ref().is_some_and(|x| x.hwnd == hwnd) => Ok(g.take()),
                Ok(_) => Ok(None),
                Err(_) => Err(()),
            });
            match taken {
                Ok(Some(p)) => finish(p),
                Ok(None) => {}
                Err(()) => DEAD.with(|d| d.set(Some(hwnd))),
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

/// パネルのときに画面全体（タスクバーも含む）に出す背景。最前面の一番上に置く。
/// ぼかしは Windows の「透明効果」がオンのときだけ使う（オフだと Windows が不透明の色で塗ってしまうため、色だけで出す）。
/// ぼかさないときは色を半透明で重ね（レイヤードウィンドウ）、ぼかすときは DWM のぼかし（アクリル）に色を重ねる。
mod backdrop {
    use std::time::Instant;
    use std::ffi::c_void;

    use windows::core::{s, w};
    use windows::Win32::Foundation::*;
    use windows::Win32::Graphics::Gdi::*;
    use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    use windows::Win32::UI::WindowsAndMessaging::*;

    use crate::layout::RectF;

    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        /// AABBGGRR
        color: u32,
        animation: u32,
    }

    #[repr(C)]
    struct CompositionData {
        attrib: u32,
        data: *mut c_void,
        size: usize,
    }

    type SetWca = unsafe extern "system" fn(HWND, *mut CompositionData) -> BOOL;

    /// SetWindowCompositionAttribute の関数（user32.dll から一度だけ探す。見つからなければ None）。
    fn set_wca() -> Option<SetWca> {
        static F: std::sync::OnceLock<usize> = std::sync::OnceLock::new();
        let p = *F.get_or_init(|| unsafe {
            // user32.dll は読み込み済みなので、参照を増やさずに取る
            let Ok(user32) = GetModuleHandleW(w!("user32.dll")) else { return 0 };
            GetProcAddress(user32, s!("SetWindowCompositionAttribute")).map_or(0, |f| f as usize)
        });
        (p != 0).then(|| unsafe { std::mem::transmute::<usize, SetWca>(p) })
    }

    /// 公開されていない SetWindowCompositionAttribute で、ぼかしと色を設定する。使えなければ false。
    fn set_accent(hwnd: HWND, rgb: u32, alpha: f32) -> bool {
        let Some(f) = set_wca() else { return false };
        unsafe {
            let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u32;
            let bgr = ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF);
            // 4 = ACCENT_ENABLE_ACRYLICBLURBEHIND。flags は 0（色は flags 0 でも重なる）。
            // flags 2 にすると、Windows 11 10.0.26300 ではぼかしも色も出ず、真っ黒になる
            let mut policy = AccentPolicy { state: 4, flags: 0, color: (a << 24) | bgr, animation: 0 };
            // 19 = WCA_ACCENT_POLICY
            let mut data = CompositionData { attrib: 19, data: &mut policy as *mut _ as *mut c_void, size: std::mem::size_of::<AccentPolicy>() };
            f(hwnd, &mut data).as_bool()
        }
    }

    /// GWLP_USERDATA の、ぼかしで作ったことの印
    const BLUR_FLAG: isize = 1 << 24;

    /// Windows の「透明効果」がオンか（読めなければオンとみなす）。
    pub fn transparency_enabled() -> bool {
        crate::ui::reg_dword(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("EnableTransparency")).is_none_or(|v| v != 0)
    }

    /// 1 コマで進める時間の上限（ms）。ぼかしを出した直後は画面の更新が遅れるので、その分を飛ばさずに続きから進める
    const MAX_STEP_MS: f32 = 20.0;
    const TIMER_ID: usize = 1;

    /// 出している背景（同時に 1 つだけ）
    #[derive(Clone, Copy)]
    struct Shown {
        hwnd: HWND,
        /// 作ったときの範囲・色・ぼかし・不透明度（同じなら、消える途中のものを使い回す）
        key: ([i32; 4], u32, bool, i32, i32),
        /// 現れきったときのウィンドウの不透明度（0..1）
        full: f32,
        /// 現れる時間と、消える時間（ms）
        ms: (i32, i32),
        /// どこまで現れたか（0..1）
        t: f32,
        last: Instant,
        /// 消えるとき、消え終わったら知らせるドックと、ドックを背景の上に出していたか
        closing: Option<(HWND, bool)>,
    }

    thread_local! {
        static SHOWN: std::cell::Cell<Option<Shown>> = const { std::cell::Cell::new(None) };
    }

    /// 背景を用意する。まだ表示しない（ドックとの重なり順を決めてから、呼び出し側で出す）。
    /// `op` はぼかすとき、`plain` は色だけのときの、色の不透明度（%）。
    pub fn open(mon: RectF, rgb: u32, blur: bool, op: i32, plain: i32, ms: (i32, i32)) -> Option<HWND> {
        let blur = blur && transparency_enabled();
        let key = ([mon.l as i32, mon.t as i32, mon.w() as i32, mon.h() as i32], rgb, blur, op, plain);
        if let Some(s) = SHOWN.get() {
            if s.key == key {
                // 消える途中なら、その濃さから現れ直す
                SHOWN.set(Some(Shown { closing: None, last: Instant::now(), ms, ..s }));
                return Some(s.hwnd);
            }
            SHOWN.set(None);
            unsafe {
                let _ = DestroyWindow(s.hwnd);
            }
        }
        let (hwnd, blurred) = create(key.0, rgb, blur, op as f32 / 100.0)?;
        let full = if blurred { 1.0 } else { plain as f32 / 100.0 };
        SHOWN.set(Some(Shown { hwnd, key, full, ms, t: 0.0, last: Instant::now(), closing: None }));
        Some(hwnd)
    }

    /// 背景を消し始める。消え終わったら、ドックに重なり順を戻させる。
    pub fn close(dock: HWND, above: bool) {
        let Some(s) = SHOWN.get() else { return };
        SHOWN.set(Some(Shown { closing: Some((dock, above)), last: Instant::now(), ..s }));
        // ふだんは画面の更新ごとに進める。ドックが動いていなくても残らないよう、タイマーでも進める
        unsafe { SetTimer(s.hwnd, TIMER_ID, 30, None) };
    }

    /// すぐに片付ける。
    pub fn drop_now() {
        if let Some(s) = SHOWN.take() {
            unsafe {
                let _ = DestroyWindow(s.hwnd);
            }
        }
    }

    /// 現れる・消える途中か。
    pub fn fading() -> bool {
        SHOWN.get().is_some_and(|s| s.closing.is_some() || s.t < 1.0)
    }

    /// 消える途中の背景と、ドックを背景の上に出していたか。
    pub fn closing() -> Option<(HWND, bool)> {
        SHOWN.get().and_then(|s| s.closing.map(|(_, above)| (s.hwnd, above)))
    }

    /// 1 コマ進める。
    pub fn step() {
        let Some(mut s) = SHOWN.get().filter(|_| fading()) else { return };
        let dt = (s.last.elapsed().as_secs_f32() * 1000.0).min(MAX_STEP_MS);
        s.last = Instant::now();
        let (to, ms) = if s.closing.is_some() { (0.0, s.ms.1) } else { (1.0, s.ms.0) };
        s.t = crate::motion::approach(s.t, to, dt, ms as f32);
        unsafe {
            if let (Some((dock, _)), true) = (s.closing, s.t <= 0.0) {
                SHOWN.set(None);
                let _ = DestroyWindow(s.hwnd);
                let _ = PostMessageW(dock, super::dock::WM_APP_REDRAW, WPARAM(1), LPARAM(0));
                return;
            }
            SHOWN.set(Some(s));
            // ゆっくり始まり、ゆっくり終わる
            let e = s.t * s.t * (3.0 - 2.0 * s.t);
            let _ = SetLayeredWindowAttributes(s.hwnd, COLORREF(0), (e * s.full * 255.0).round() as u8, LWA_ALPHA);
        }
    }

    /// 背景のウィンドウを、見えない状態で作る。ぼかしで作れたかも返す。
    fn create(at: [i32; 4], rgb: u32, blur: bool, op: f32) -> Option<(HWND, bool)> {
        unsafe {
            let class = w!("RSDockFolderBackdrop");
            let hinst = crate::ui::register_class(class, Some(proc_), WNDCLASS_STYLES(0))?;
            // クリックは後ろのウィンドウへ通す（外のクリックで閉じるのはポップアップ側で見張る）。
            // 素通しにするには WS_EX_LAYERED も要る
            let ex = WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let [x, y, w, h] = at;
            let hwnd = CreateWindowExW(ex, class, w!(""), WS_POPUP, x, y, w, h, None, None, hinst, None).ok()?;
            // 背景色と、ぼかすかを覚えておく（下位 24 bit が色、BLUR_FLAG がぼかし）。
            // ぼかすときは地を黒で塗る（黒はぼかしの上で透明になる。背景色で塗ると、ぼかしの上に透けて指定より明るくなる）
            SetWindowLongPtrW(hwnd, GWLP_USERDATA, (rgb & 0xFFFFFF) as isize | if blur { BLUR_FLAG } else { 0 });
            // ぼかしの強さは変えられないので、ぼけた画面ごとウィンドウの不透明度を変えて、元の画面となめらかに入れ替える
            let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), 0, LWA_ALPHA);
            if blur && !set_accent(hwnd, rgb, op) {
                // ぼかしが使えなければ、色だけで出す
                let _ = DestroyWindow(hwnd);
                return create(at, rgb, false, op);
            }
            Some((hwnd, blur))
        }
    }

    unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        match msg {
            WM_ERASEBKGND => {
                let hdc = HDC(wparam.0 as *mut _);
                let data = GetWindowLongPtrW(hwnd, GWLP_USERDATA);
                let rgb = if data & BLUR_FLAG != 0 { 0 } else { (data & 0xFFFFFF) as u32 };
                let bgr = ((rgb & 0xFF) << 16) | (rgb & 0xFF00) | ((rgb >> 16) & 0xFF);
                let mut rc = RECT::default();
                let _ = GetClientRect(hwnd, &mut rc);
                let br = CreateSolidBrush(COLORREF(bgr));
                FillRect(hdc, &rc, br);
                let _ = DeleteObject(HGDIOBJ(br.0));
                LRESULT(1)
            }
            WM_TIMER => {
                step();
                LRESULT(0)
            }
            WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

#[cfg(test)]
mod layout_tests {
    use super::*;

    const CELL: (f32, f32) = (100.0, 120.0);
    const BIG: (f32, f32) = (10_000.0, 10_000.0);

    /// メニューを閉じた Esc では閉じず、離してからもう一度押すと閉じる。
    #[test]
    fn esc_of_the_menu_does_not_close_the_folder() {
        let mut wait = false;
        assert!(!esc_closes(true, true, &mut wait));
        wait = true; // メニューが閉じた
        assert!(!esc_closes(true, false, &mut wait));
        assert!(!esc_closes(false, false, &mut wait));
        assert!(esc_closes(true, false, &mut wait));
    }

    #[test]
    fn columns_by_count() {
        for (n, cols) in [(0, 1), (1, 1), (3, 3), (4, 4), (5, 4), (12, 4), (13, 5), (40, 5)] {
            assert_eq!(grid_plan(n, CELL, (0.0, 0.0), 0.0, 0.0, BIG, (0, 0), 0.0).cols, cols, "{n} 個");
        }
    }

    #[test]
    fn narrow_screen_reduces_columns() {
        // 4 列なら 400 px。幅 250 px までなら 2 列（行が増える）
        let g = grid_plan(8, CELL, (0.0, 0.0), 0.0, 0.0, (250.0, 10_000.0), (0, 0), 0.0);
        assert_eq!((g.cols, g.rows, g.per), (2, 4, 8));
        assert!(g.size.0 <= 250.0);
        // 1 列でも入らないときは 1 列のまま
        assert_eq!(grid_plan(8, CELL, (0.0, 0.0), 0.0, 0.0, (50.0, 10_000.0), (0, 0), 0.0).cols, 1);
    }

    #[test]
    fn height_limit_splits_pages() {
        // 120 px の行が 2 行まで入る高さ（余白 10、名前 20 を含む）
        let g = grid_plan(20, CELL, (0.0, 0.0), 10.0, 20.0, (10_000.0, 10.0 * 2.0 + 20.0 + 240.0), (0, 0), 0.0);
        assert_eq!((g.cols, g.rows, g.per), (5, 2, 10));
        assert_eq!(g.size.1, 10.0 * 2.0 + 20.0 + 240.0);
        // 1 行も入らない高さでも 1 行は出す
        assert_eq!(grid_plan(20, CELL, (0.0, 0.0), 0.0, 0.0, (10_000.0, 10.0), (0, 0), 0.0).rows, 1);
    }

    #[test]
    fn gaps_are_between_cells_only() {
        // 間隔 10 は、セルとセルの間にだけ入る（最後の列・行の後ろには付けない）
        let g = grid_plan(4, (110.0, 130.0), (10.0, 10.0), 0.0, 0.0, BIG, (0, 0), 0.0);
        assert_eq!(g.size, (4.0 * 110.0 - 10.0, 130.0 - 10.0));
    }

    #[test]
    fn last_row_is_centered() {
        // 6 個を 4 列: 2 行目は 2 個なので、2 セル分の半分（1 セル）ずらす
        let g = grid_plan(6, CELL, (0.0, 0.0), 0.0, 0.0, BIG, (0, 0), 0.0);
        assert_eq!((g.cols, g.rows), (4, 2));
        assert_eq!(g.row_offset(0, CELL.0), 0.0);
        assert_eq!(g.row_offset(1, CELL.0), 100.0);
        // ちょうど埋まる行はずらさない
        let g = grid_plan(8, CELL, (0.0, 0.0), 0.0, 0.0, BIG, (0, 0), 0.0);
        assert_eq!(g.row_offset(1, CELL.0), 0.0);
        // 高さで切ったとき、最後に出す行は埋まっているのでずらさない
        let g = grid_plan(20, CELL, (0.0, 0.0), 0.0, 0.0, (10_000.0, 240.0), (0, 0), 0.0);
        assert_eq!((g.rows, g.per), (2, 10));
        assert_eq!(g.row_offset(1, CELL.0), 0.0);
    }

    #[test]
    fn rest_goes_to_the_next_pages() {
        // 120 px の行が 2 行と、丸の 22 px まで入る高さ
        let g = grid_plan(23, CELL, (0.0, 0.0), 10.0, 20.0, (10_000.0, 40.0 + 240.0 + 22.0), (0, 0), 22.0);
        assert_eq!((g.cols, g.rows, g.per, g.pages), (5, 2, 10, 3));
        assert_eq!(g.size.1, 40.0 + 240.0 + 22.0);
        // ページに分けたら、どの行も左から詰める
        assert_eq!(g.row_offset(1, CELL.0), 0.0);
        // 丸の分が足りなければ、1 行減らして空ける。1 ページで足りるなら減らさない
        assert_eq!(grid_plan(23, CELL, (0.0, 0.0), 0.0, 0.0, (10_000.0, 240.0), (0, 0), 22.0).rows, 1);
        assert_eq!(grid_plan(8, CELL, (0.0, 0.0), 0.0, 0.0, (10_000.0, 240.0), (0, 0), 22.0).rows, 2);
    }

    #[test]
    fn most_columns_and_rows() {
        let plan = |n, most| {
            let g = grid_plan(n, CELL, (0.0, 0.0), 0.0, 0.0, BIG, most, 22.0);
            (g.cols, g.rows, g.pages)
        };
        assert_eq!(plan(20, (3, 0)), (3, 7, 1));
        assert_eq!(plan(20, (0, 2)), (5, 2, 2));
        assert_eq!(plan(20, (4, 3)), (4, 3, 2));
        assert_eq!(plan(12, (4, 3)), (4, 3, 1));
        // 自動の上限（5 列）より多くもできる。アイテムが少なければその数まで
        assert_eq!(plan(20, (8, 0)), (8, 3, 1));
        assert_eq!(plan(3, (8, 2)), (3, 1, 1));
        // 画面の幅に入る数が優先
        assert_eq!(grid_plan(20, CELL, (0.0, 0.0), 0.0, 0.0, (250.0, 10_000.0), (8, 0), 22.0).cols, 2);
    }

    #[test]
    fn dots_fit_in_the_width() {
        let (d, pitch) = dots(3, (100.0, 50.0), 500.0, 1.0);
        assert_eq!((d.len(), pitch), (3, 18.0));
        assert_eq!((d[1].l + d[1].r) / 2.0, 100.0);
        let (d, pitch) = dots(50, (100.0, 50.0), 120.0, 1.0);
        assert!(d[49].r - d[0].l <= 120.0 && d[0].w() < pitch);
    }

    fn popup(view: FolderView, side: Side, n: usize, edit: impl FnOnce(&mut PopupStyle)) -> Popup {
        let mon = RectF::new(0.0, 0.0, 1920.0, 1080.0);
        let work = RectF::new(0.0, 0.0, 1920.0, 1032.0);
        let (u, edge) = match side {
            Side::Bottom => (960.0, 940.0),
            Side::Top => (960.0, 90.0),
            Side::Left => (500.0, 90.0),
            Side::Right => (500.0, 1830.0),
        };
        let mut theme = Theme::default();
        edit(theme.folder.style_mut(view));
        let args = Args {
            folder: 0,
            title: "フォルダ".into(),
            view,
            items: (0..n).map(|k| (Item { title: format!("アイテム {k}"), ..Item::default() }, None)).collect(),
            anchor: Anchor { side, u, edge, mon, work },
            theme,
            icon: 64.0,
            label_px: 13.0,
            scale: 1.0,
            dock: HWND::default(),
            bg_img: Some(IconImage { w: 500, h: 400, data: vec![255; 500 * 400 * 4] }),
            tail_img: None,
            line_img: None,
            dock_above: false,
            backdrop_ms: (0, 0),
        };
        let mut p = Popup::new(HWND::default(), args, Renderer::new().unwrap());
        p.layout();
        p
    }

    #[test]
    fn every_item_is_reachable() {
        let mid = |r: &RectF| ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
        for view in FolderView::ALL {
            for side in [Side::Bottom, Side::Top, Side::Left, Side::Right] {
                for (n, most, fixed) in [(1, 0, false), (7, 0, false), (90, 0, false), (90, 3, false), (90, 0, true), (30, 2, true)] {
                    let mut p = popup(view, side, n, |f| {
                        (f.max_cols, f.max_rows) = (most, most);
                        if fixed {
                            f.bg = PanelBg::Fixed;
                        }
                    });
                    let what = format!("{view:?} {side:?} {n} 個 最大 {most} 画像 {fixed}");
                    let mut seen = vec![false; n];
                    for page in 0..p.pages() {
                        p.pg.page = page;
                        assert!(!p.page_range(page).is_empty(), "{what}");
                        for k in p.page_range(page) {
                            let c = p.cells[k].icon;
                            assert!(c.l >= 0.0 && c.t >= 0.0 && c.r <= 1920.0 && c.b <= 1032.0, "{what}: {k} が画面の外 {c:?}");
                            let (x, y) = mid(&c);
                            assert_eq!(p.cell_at(x, y), Some(k), "{what}");
                            seen[k] = true;
                        }
                    }
                    assert!(seen.iter().all(|x| *x), "{what}");
                    // 丸はページがあるときだけ、アイテムと重ならずに画面の中に出る
                    assert_eq!(p.pg.dots.len(), if p.pages() > 1 { p.pages() } else { 0 }, "{what}");
                    for (i, d) in p.pg.dots.iter().enumerate() {
                        let (x, y) = mid(d);
                        assert_eq!(p.dot_at(x, y), Some(i), "{what}");
                        assert!(p.cells.iter().all(|c| !c.icon.contains(x, y)), "{what}: 丸がアイコンと重なる");
                        assert!(d.l >= 0.0 && d.t >= 0.0 && d.r <= 1920.0 && d.b <= 1032.0, "{what}: 丸が画面の外 {d:?}");
                    }
                }
            }
        }
    }
}
