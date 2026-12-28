//! アイテムのプロパティ（本家の「プロパティ」と「アイコンの設定...」を 1 つにした画面）。
//!
//! 名前、アイコン（画像・アイコンファイル・フォルダの画像一覧・既定）、対象、作業フォルダ、引数、
//! ウィンドウの大きさ（通常／最大化／最小化）、起動中のときの動きを設定する。OK で反映して保存する。

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetCapture, GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{open_running_key, IconAdjust, IconCrop, Item, RunMode};
use crate::dialogs;
use crate::dock::with_dock;
use crate::icons::{self, wide, IconImage};
use crate::guides;
use crate::layout::RectF;
use crate::ui::{self, colorref, get_text, set_text, ui_font, Align, Gfx, Palette, Pointer, St, WM_MOUSELEAVE};

/// 編集するアイテムの場所
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Addr {
    Dock(usize),
    /// フォルダ（ドック上の番号）の中の番号
    Child(usize, usize),
}

const W: f32 = 1020.0;
const H: f32 = 758.0;
const M: f32 = 20.0;
/// 左の列（名前・アイコン・起動）の幅。右の列は「アイコンの調整」
const COL_W: f32 = 560.0;
/// 線を動かす画像の欄の一辺と、その中で線を動かせる範囲までの余白
const CROP_BOX: f32 = 368.0;
const CROP_PAD: f32 = 12.0;
const PAD: f32 = 16.0;
const THUMB: f32 = 48.0;
const THUMB_CELL: f32 = 60.0;
const THUMB_ROWS: usize = 2;
const LABEL_W: f32 = 112.0;

/// 入力欄の番号
const E_NAME: usize = 0;
const E_ICON: usize = 1;
const E_TARGET: usize = 2;
const E_DIR: usize = 3;
const E_ARGS: usize = 4;
/// 切り取りと余白の数値（左・上・右・下。`guides` の線の番号の順）
const E_LINE: usize = 5;
const EDITS: usize = E_LINE + 8;
const EDIT_ID0: usize = 101;
const TIMER_PREVIEW: usize = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    /// アイコンの選び方の一覧（次の 3 つ）を開く
    PickMenu,
    PickImage,
    PickRes,
    DefaultIcon,
    ChangeFolder,
    /// 一覧にする画像: 0 = アイコンのフォルダ、1 = テーマのアイコン
    Source(u8),
    OpenFolder,
    ResetAdjust,
    TrimIcon,
    PadEach,
    Thumb(usize),
    BrowseTarget,
    BrowseDir,
    Run,
    OpenRunning,
    Ok,
    Cancel,
    Edit(usize),
}

/// 画像と、描画用に作ったビットマップ。描き直すたびに作らず、描画先を作り直したときだけ作り直す。
struct Pic {
    img: IconImage,
    bmp: Option<(u64, ID2D1Bitmap)>,
}

impl Pic {
    fn new(img: IconImage) -> Pic {
        Pic { img, bmp: None }
    }

    /// 描画用のビットマップ。`g` で描き始めてから呼ぶ。
    fn bitmap(&mut self, g: &mut Gfx) -> Option<ID2D1Bitmap> {
        if self.bmp.as_ref().is_none_or(|b| b.0 != g.generation) {
            self.bmp = g.bitmap(&self.img).map(|b| (g.generation, b));
        }
        self.bmp.as_ref().map(|b| b.1.clone())
    }
}

struct P {
    hwnd: HWND,
    g: Gfx,
    pal: Palette,
    scale: f32,
    addr: Addr,
    item: Item,
    edits: [HWND; EDITS],
    run: RunMode,
    open_running: Option<bool>,
    wic: Option<IWICImagingFactory>,
    /// 切り取る前の画像と、切り取ったあとのプレビュー
    whole: Option<Pic>,
    preview: Option<Pic>,
    crop: IconCrop,
    /// `crop` を決めた画像（変わったら切り取りを解く）
    crop_src: String,
    /// 余白の上下左右を個別に設定するか
    pad_each: bool,
    /// ドラッグしている線と、つかんだときの値
    crop_drag: Option<(usize, IconCrop)>,
    /// テーマのアイコンが使われていて、切り取りが効かない
    themed: bool,
    folder: PathBuf,
    source: u8,
    thumbs: Vec<(String, Option<Option<Pic>>)>,
    thumb_row: usize,
    placed: Vec<(Hit, RectF)>,
    ptr: Pointer<Hit>,
    font: HFONT,
    brushes: (HBRUSH, HBRUSH),
}

thread_local! {
    static STATE: RefCell<Option<P>> = const { RefCell::new(None) };
}

fn with_p<R>(f: impl FnOnce(&mut P) -> R) -> Option<R> {
    STATE.with(|s| s.try_borrow_mut().ok().and_then(|mut g| g.as_mut().map(f)))
}

fn hwnd() -> Option<HWND> {
    with_p(|p| p.hwnd)
}

/// アイコンの設定で一覧にするフォルダ（設定が空ならデータのフォルダの icons）。
pub fn icon_folder() -> PathBuf {
    let cfg = with_dock(|d| d.cfg.icon_folder.clone()).unwrap_or_default();
    if !cfg.trim().is_empty() {
        return PathBuf::from(icons::expand_env(cfg.trim()));
    }
    crate::datadir::get().join("icons")
}

fn list_images(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .map(|e| e.path())
                .filter(|p| p.is_file() && p.extension().and_then(|x| x.to_str()).map(|x| icons::IMAGE_EXTS.contains(&x.to_ascii_lowercase().as_str())).unwrap_or(false))
                .map(|p| p.to_string_lossy().into_owned())
                .collect()
        })
        .unwrap_or_default();
    v.sort_by_key(|s| s.to_lowercase());
    v.truncate(1000);
    v
}

/// プロパティを開く（開いていれば閉じてから開き直す）。
pub fn open(addr: Addr) {
    let Some(item) = with_dock(|d| match addr {
        Addr::Dock(i) => d.cfg.items.get(i).cloned(),
        Addr::Child(f, k) => d.cfg.items.get(f).and_then(|it| it.children.get(k)).cloned(),
    })
    .flatten() else {
        return;
    };
    if item.separator || item.folder {
        return;
    }
    close();
    let Some(g) = Gfx::new() else { return };
    unsafe {
        let class = w!("RSDockProps");
        let Some(hinst) = ui::register_class(class, Some(wnd_proc), WNDCLASS_STYLES(0)) else { return };
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
        // ドックに対してモーダル（ドックの上に出し、閉じるまでドックは操作できない）
        let dock = with_dock(|d| d.hwnd).unwrap_or_default();
        let title = wide(&format!("プロパティ - {}", if item.title.is_empty() { "アイテム" } else { &item.title }));
        let Ok(hwnd) = CreateWindowExW(WINDOW_EX_STYLE(0), class, PCWSTR(title.as_ptr()), style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, dock, None, hinst, None)
        else {
            return;
        };
        let dpi = GetDpiForWindow(hwnd).max(96);
        let mon = with_dock(|d| d.cfg.monitor).unwrap_or(0);
        let wa = crate::system::pick_monitor(mon.max(0) as usize).work;
        // 作業領域に入りきらなければ、全体を縮めて描く（OK・キャンセルが画面の外に出ないように）
        let scale = ui::fit_scale(dpi, W, H, wa, style, WINDOW_EX_STYLE(0));
        let (cw, ch) = ((W * scale).round() as i32, (H * scale).round() as i32);
        let (ww, wh) = ui::frame_size(cw, ch, style, WINDOW_EX_STYLE(0), dpi);
        let x = wa.left + ((wa.right - wa.left) - ww) / 2;
        let y = (wa.top + ((wa.bottom - wa.top) - wh) / 2).max(wa.top);
        let _ = SetWindowPos(hwnd, None, x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);

        let mut edits = [HWND::default(); EDITS];
        for (k, e) in edits.iter_mut().enumerate() {
            *e = ui::create_edit(hwnd, EDIT_ID0 + k, WS_VISIBLE | WS_TABSTOP, (0, 0, 10, 10), "", None, None);
        }
        set_text(edits[E_NAME], &item.title);
        set_text(edits[E_ICON], &item.icon);
        set_text(edits[E_TARGET], &item.path);
        set_text(edits[E_DIR], &item.work_dir);
        set_text(edits[E_ARGS], &item.args);

        let pal = ui::palette();
        ui::apply_titlebar(hwnd, pal.dark);
        let wic: Option<IWICImagingFactory> = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok();
        let folder = icon_folder();
        let thumbs = list_images(&folder).into_iter().map(|p| (p, None)).collect();
        STATE.with(|s| {
            *s.borrow_mut() = Some(P {
                hwnd,
                g,
                pal,
                scale,
                addr,
                run: item.run,
                open_running: item.open_running,
                crop: item.crop,
                crop_src: crop_src(&item),
                pad_each: pad_differs(&item.crop),
                crop_drag: None,
                themed: false,
                item,
                edits,
                wic,
                whole: None,
                preview: None,
                folder,
                source: 0,
                thumbs,
                thumb_row: 0,
                placed: Vec::new(),
                ptr: Pointer::default(),
                font: HFONT::default(),
                brushes: (HBRUSH::default(), HBRUSH::default()),
            })
        });
        update_resources();
        update_preview();
        if !dock.is_invalid() {
            let _ = EnableWindow(dock, false);
        }
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
        let _ = SetFocus(edits[E_NAME]);
    }
}

pub fn close() {
    if let Some(h) = hwnd() {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
}

/// メッセージループから呼ぶ: Tab での移動、Enter（OK）、Esc（キャンセル）。処理したら true。
pub fn pre_translate(msg: &MSG) -> bool {
    let Some(h) = hwnd() else { return false };
    // 数値の欄の ↑/↓。Shift を押していれば 10 倍動かす
    if msg.message == WM_KEYDOWN && matches!(msg.wParam.0, 0x26 | 0x28) {
        if let Some(k) = (0..8).find(|k| edit_of(E_LINE + k) == msg.hwnd) {
            let step = if unsafe { GetKeyState(0x10) } < 0 { 10 } else { 1 };
            let d = if msg.wParam.0 == 0x26 { step } else { -step };
            with_p(|p| {
                p.set_line(k, p.line_value(k) + d);
                p.show_values(None);
            });
            unsafe {
                SendMessageW(msg.hwnd, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
            }
            invalidate();
            return true;
        }
    }
    unsafe { IsDialogMessageW(h, msg).as_bool() }
}

fn update_resources() {
    with_p(|p| unsafe {
        let font = ui_font(14.0, p.scale);
        for e in p.edits {
            SendMessageW(e, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        }
        if !p.font.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(p.font.0));
        }
        p.font = font;
        for b in [p.brushes.0, p.brushes.1] {
            if !b.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(b.0));
            }
        }
        p.brushes = (CreateSolidBrush(colorref(p.pal.ctl)), CreateSolidBrush(colorref(p.pal.input_bg)));
    });
}

/// 入力欄の内容から、編集中のアイテムを作る。
fn current_item(p: &P) -> Item {
    let mut it = p.item.clone();
    it.title = get_text(p.edits[E_NAME]).trim().to_string();
    it.icon = get_text(p.edits[E_ICON]).trim().to_string();
    it.path = get_text(p.edits[E_TARGET]).trim().to_string();
    it.work_dir = get_text(p.edits[E_DIR]).trim().to_string();
    it.args = get_text(p.edits[E_ARGS]).trim().to_string();
    it.run = p.run;
    it.open_running = p.open_running;
    // 別の画像に変えたら、前の画像で決めた範囲は使わない
    it.crop = if crop_src(&it) == p.crop_src { p.crop } else { IconCrop::default() };
    it
}

/// 余白が辺ごとに違うか。
fn pad_differs(c: &IconCrop) -> bool {
    c.pad.iter().any(|v| *v != c.pad[0])
}

/// 数値の欄の表示（% で、小数 1 桁まで）。
fn percent(v: i32) -> String {
    if v % 10 == 0 { (v / 10).to_string() } else { format!("{:.1}", v as f32 / 10.0) }
}

/// アイコンの元（アイコンの指定、無ければ対象）。
fn crop_src(it: &Item) -> String {
    let icon = it.icon.trim();
    if icon.is_empty() { it.path.trim() } else { icon }.to_lowercase()
}

/// 線をドラッグしたあとの値。`start` はつかんだときの値、`v` は画像の端から内側への距離（外側ならマイナス）。
/// 切り取りも余白も 0 の辺では 2 本が重なっているので、内側へ動かせば切り取り、外側へ動かせば余白にする。
fn drag_line(start: IconCrop, k: usize, v: i32, each: bool) -> IconCrop {
    let side = k % 4;
    let both = start.cut(side) == 0 && start.pad[side] == 0;
    let mut c = start;
    if if both { v >= 0 } else { k < 4 } {
        c.set_cut(side, v);
    } else {
        c.set_pad(side, -v, each);
    }
    c
}

/// 画像を出す欄。
fn crop_box() -> RectF {
    let (l, t) = (W - M - PAD - CROP_BOX, M + 28.0 + PAD);
    RectF::new(l, t, l + CROP_BOX, t + CROP_BOX)
}

/// 画像を描く場所。周りに、余白を付けるための空きを残す。
fn crop_area() -> RectF {
    let all = CROP_BOX - 2.0 * CROP_PAD;
    let gap = all * IconCrop::OUT as f32 / (IconCrop::FULL + 2 * IconCrop::OUT) as f32;
    crop_box().inflate(-CROP_PAD - gap)
}

/// テーマのアイコンのフォルダ（使っているテーマのフォルダの icons）
fn theme_icon_folder() -> PathBuf {
    with_dock(|d| d.themes_dir().join(&d.theme.name).join("icons")).unwrap_or_default()
}

fn update_preview() {
    with_p(|p| {
        let mut it = current_item(p);
        if p.crop != it.crop {
            p.crop = it.crop;
            p.pad_each = pad_differs(&p.crop);
        }
        p.crop_src = crop_src(&it);
        p.themed = with_dock(|d| d.uses_theme_icon(&it)).unwrap_or(false);
        it.crop = IconCrop::default();
        let px = (crop_area().w() * p.scale).round() as u32;
        p.whole = p.wic.as_ref().and_then(|wic| {
            if it.icon.is_empty() && crate::sysint::is_recycle_bin(&it.path) {
                let spec = crate::sysint::recycle_icon(crate::sysint::recycle_full());
                icons::load(wic, &Item { icon: spec, ..Default::default() }, px)
            } else if it.icon.is_empty() && it.path.trim().eq_ignore_ascii_case(crate::config::DOCK_SETTINGS_PATH) {
                icons::load(wic, &Item { path: "ms-settings:".into(), ..Default::default() }, px)
            } else {
                icons::load(wic, &it, px)
            }
            .map(Pic::new)
        });
        p.recrop();
    });
    invalidate();
}

/// 一覧のフォルダを読み直す（ほかのウィンドウで画像を足して戻ってきたとき）。変わっていなければ何もしない。
fn refresh_thumbs() {
    let Some(list) = with_p(|p| p.folder.clone()).map(|d| list_images(&d)) else { return };
    let changed = with_p(|p| {
        if p.thumbs.iter().map(|t| &t.0).eq(list.iter()) {
            return false;
        }
        p.thumb_row = p.thumb_row.min(list.len().div_ceil(thumb_cols()).saturating_sub(THUMB_ROWS));
        p.thumbs = list.into_iter().map(|x| (x, None)).collect();
        true
    });
    if changed == Some(true) {
        invalidate();
    }
}

fn invalidate() {
    if let Some(h) = hwnd() {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

/// 一覧の列の間隔。左右の端を、ほかの欄の端にそろえる。
fn thumb_pitch() -> f32 {
    let cell = THUMB_CELL - 6.0;
    (COL_W - 2.0 * PAD - cell) / (thumb_cols().max(2) - 1) as f32
}

fn thumb_cols() -> usize {
    (((COL_W - 2.0 * PAD) / THUMB_CELL).floor() as usize).max(1)
}

fn card(g: &Gfx, pal: &Palette, r: &RectF) {
    g.fill(r, 6.0, pal.card_border);
    g.fill(&r.inflate(-1.0), 5.0, pal.card);
}

impl P {
    fn st(&self, h: Hit) -> St {
        self.ptr.st(h)
    }

    /// 切り取ったあとのプレビューを作り直す。
    fn recrop(&mut self) {
        let px = (64.0 * self.scale).round() as u32;
        self.preview = self.whole.as_ref().map(|w| Pic::new(icons::crop_to(&w.img, &self.crop, px)));
        self.show_values(Some(unsafe { GetFocus() }));
    }

    /// 数値の欄を今の値にする。入力中の欄（`typing`）は書き換えない。
    fn show_values(&self, typing: Option<HWND>) {
        for k in 0..8 {
            let (e, s) = (self.edits[E_LINE + k], percent(self.line_value(k)));
            if Some(e) != typing && get_text(e) != s {
                set_text(e, &s);
            }
        }
    }

    /// 線 `k` の値（0..4 = 切り取り、4..8 = 余白）。
    fn line_value(&self, k: usize) -> i32 {
        if k < 4 { self.crop.cut(k) } else { self.crop.pad[k - 4] }
    }

    fn set_line(&mut self, k: usize, v: i32) {
        if k < 4 {
            self.crop.set_cut(k, v);
        } else {
            self.crop.set_pad(k - 4, v, self.pad_each);
        }
        self.recrop();
    }

    /// 線の位置。切り取りは画像の端から内側へ、余白は画像の端から外側へ測る。
    fn crop_lines(&self) -> [f32; 8] {
        let a = crop_area();
        let s = a.w() / IconCrop::FULL as f32;
        let cut = guides::lines(&a, std::array::from_fn(|k| self.crop.cut(k) as f32 * s));
        let pad = guides::lines(&a, self.crop.pad.map(|v| -v as f32 * s));
        std::array::from_fn(|k| if k < 4 { cut[k] } else { pad[k - 4] })
    }

    /// 点の近くにある線。
    fn crop_line_at(&self, x: f32, y: f32) -> Option<usize> {
        let ok = self.whole.is_some() && crop_box().contains(x, y);
        ok.then(|| guides::nearest(&self.crop_lines(), x, y, |_| true)).flatten()
    }

    /// 線を点までドラッグする。変わったら true。
    fn drag_crop(&mut self, x: f32, y: f32) -> bool {
        let Some((k, start)) = self.crop_drag else { return false };
        let (old, a) = (self.crop, crop_area());
        let v = (guides::inset(&a, k, x, y) * IconCrop::FULL as f32 / a.w()).round() as i32;
        self.crop = drag_line(start, k, v, self.pad_each);
        if self.crop != old {
            self.recrop();
        }
        self.crop != old
    }

    /// 画像と線を描く。
    fn paint_crop(&mut self) {
        let (pal, area, bx) = (self.pal, crop_area(), crop_box());
        let bmp = self.whole.as_mut().and_then(|w| w.bitmap(&mut self.g));
        let Some(bmp) = bmp else {
            self.g.fill(&bx, 0.0, pal.ctl);
            self.g.text("なし", &bx, 12.0, false, pal.text3, Align::Center);
            return;
        };
        self.g.clip(&bx);
        guides::checker(&self.g, &bx);
        self.g.draw_bitmap(&bmp, &area, false);
        // 切り取る部分を薄くする
        let at = self.crop_lines();
        let f = RectF::new(at[0], at[1], at[2], at[3]);
        for o in [
            RectF::new(area.l, area.t, area.r, f.t),
            RectF::new(area.l, f.b, area.r, area.b),
            RectF::new(area.l, f.t, f.l, f.b),
            RectF::new(f.r, f.t, area.r, f.b),
        ] {
            if !o.is_empty() {
                self.g.fill_a(&o, 0.0, 0xFFFFFF, 0.65);
            }
        }
        guides::draw(&self.g, &bx, &at, |_| true);
        self.g.unclip();
        self.g.stroke(&bx, 0.0, pal.card_border, 1.0);
    }

    fn place_edit(&mut self, k: usize, r: &RectF) {
        let s = self.scale;
        let focused = unsafe { GetFocus() } == self.edits[k];
        let st = self.st(Hit::Edit(k));
        ui::textbox(&mut self.g, &self.pal, r, focused, st);
        self.placed.push((Hit::Edit(k), *r));
        let ih = 20.0;
        let (x, y, w, h) = (r.l + 10.0, r.t + (r.h() - ih) / 2.0, r.w() - 20.0, ih);
        unsafe {
            let _ = SetWindowPos(
                self.edits[k],
                None,
                (x * s).round() as i32,
                (y * s).round() as i32,
                (w * s).round() as i32,
                (h * s).round() as i32,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
        }
    }

    fn button(&mut self, h: Hit, r: RectF, text: &str, accent: bool) {
        let st = self.st(h);
        ui::button(&mut self.g, &self.pal, &r, text, accent, st);
        self.placed.push((h, r));
    }

    fn paint(&mut self, hdc: HDC) {
        let mut rc = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut rc);
        }
        let (pw, ph) = (rc.right - rc.left, rc.bottom - rc.top);
        let pal = self.pal;
        if !self.g.begin(pw, ph, self.scale, pal.bg) {
            return;
        }
        self.placed.clear();
        let (l, r) = (M, M + COL_W);

        // 名前とプレビュー
        let c1 = RectF::new(l, M, r, M + 104.0);
        card(&self.g, &pal, &c1);
        let pv = RectF::new(l + PAD, c1.t + 16.0, l + PAD + 72.0, c1.t + 88.0);
        self.g.fill(&pv, 8.0, pal.ctl);
        if let Some(pic) = self.preview.as_mut() {
            if let Some(b) = pic.bitmap(&mut self.g) {
                let base = pv.inflate(-4.0);
                let adj = current_item(self).adj;
                let size = with_dock(|d| d.cfg.icon_size).unwrap_or(48).max(1) as f32;
                let ir = base.adjusted(&adj, base.w() / size);
                if !adj.is_default() || self.crop.pad != [0; 4] {
                    self.g.stroke(&base, 4.0, pal.text3, 1.0);
                }
                self.g.clip(&pv);
                self.g.draw_bitmap(&b, &ir, false);
                self.g.unclip();
            }
        } else {
            self.g.text("なし", &pv, 12.0, false, pal.text3, Align::Center);
        }
        let nx = pv.r + 20.0;
        self.g.text("名前", &RectF::new(nx, c1.t + 16.0, r - PAD, c1.t + 38.0), 14.0, false, pal.text2, Align::Left);
        self.place_edit(E_NAME, &RectF::new(nx, c1.t + 46.0, r - PAD, c1.t + 80.0));

        // アイコン
        let mut y = c1.b + 16.0;
        self.g.text("アイコン", &RectF::new(l, y, r, y + 22.0), 14.0, true, pal.text, Align::Left);
        y += 28.0;
        let c2 = RectF::new(l, y, r, y + 258.0);
        card(&self.g, &pal, &c2);
        let mut yy = c2.t + PAD;
        let pw2 = 104.0;
        self.place_edit(E_ICON, &RectF::new(l + PAD, yy, r - PAD - pw2 - 8.0, yy + 32.0));
        let pr = RectF::new(r - PAD - pw2, yy, r - PAD, yy + 32.0);
        let st = self.st(Hit::PickMenu);
        ui::combo(&mut self.g, &pal, &pr, "選択...", st);
        self.placed.push((Hit::PickMenu, pr));
        yy += 40.0;
        // 一覧の切り替えと、入りきらないときの件数
        let tabs = RectF::new(l + PAD - 12.0, yy, r - PAD, yy + 32.0);
        let hover = match self.ptr.hover {
            Some(Hit::Source(k)) => Some(k as usize),
            _ => None,
        };
        let rs = ui::segmented(&mut self.g, &pal, tabs.l, &tabs, &["アイコンのフォルダ", "テーマのアイコン"], self.source as usize, hover);
        for (k, t) in rs.into_iter().enumerate() {
            self.placed.push((Hit::Source(k as u8), t));
        }
        let (rows, count) = (self.thumbs.len().div_ceil(thumb_cols()), self.thumbs.len());
        if rows > THUMB_ROWS {
            let start = self.thumb_row * thumb_cols();
            let t = format!("{}〜{} / {}（ホイールで送る）", start + 1, (start + thumb_cols() * THUMB_ROWS).min(count), count);
            self.g.text(&t, &RectF::new(tabs.r - 200.0, tabs.t, tabs.r, tabs.b - 4.0), 11.0, false, pal.text3, Align::Right);
        }
        yy += 36.0;
        // 下の行。右端から、フォルダのボタンを並べる
        let low = RectF::new(l + PAD, c2.b - 44.0, r - PAD, c2.b - 12.0);
        let mut fr = low.r;
        for (h, t) in [(Hit::ChangeFolder, "フォルダの変更..."), (Hit::OpenFolder, "フォルダを開く")] {
            if h == Hit::ChangeFolder && self.source != 0 {
                continue;
            }
            let bw = ui::button_width(&mut self.g, t);
            self.button(h, RectF::new(fr - bw, low.t, fr, low.b), t, false);
            fr -= bw + 8.0;
        }
        // カーソルを乗せた画像の名前。乗せていなければフォルダの場所
        let over = match self.ptr.hover {
            Some(Hit::Thumb(k)) => self.thumbs.get(k).and_then(|t| Path::new(&t.0).file_name()),
            _ => None,
        };
        let ftxt = if let Some(n) = over {
            n.to_string_lossy().into_owned()
        } else if self.folder.is_dir() {
            self.folder.display().to_string()
        } else if self.source == 1 {
            format!("テーマのアイコンのフォルダ（icons）がありません: {}", self.folder.display())
        } else {
            format!("フォルダがありません: {}", self.folder.display())
        };
        self.g.text(&ftxt, &RectF::new(low.l, low.t, fr - 8.0, low.b), 11.0, false, pal.text3, Align::Left);
        // 画像の一覧（ホイールで行を送る）
        let cols = thumb_cols();
        let start = self.thumb_row * cols;
        let px = (THUMB * self.scale).round() as u32;
        let sel = get_text(self.edits[E_ICON]).trim().to_ascii_lowercase();
        if self.thumbs.is_empty() {
            let t = if self.folder.is_dir() { "このフォルダに画像（png・ico など）を入れると、ここに出ます" } else { "画像（png・ico など）がありません" };
            self.g.text(t, &RectF::new(l + PAD, yy, r - PAD, yy + 2.0 * THUMB_CELL), 13.0, false, pal.text3, Align::Center);
        }
        for k in start..(start + cols * THUMB_ROWS).min(self.thumbs.len()) {
            let n = k - start;
            let cx = l + PAD + (n % cols) as f32 * thumb_pitch();
            let cy = yy + (n / cols) as f32 * THUMB_CELL;
            let cell = RectF::new(cx, cy, cx + THUMB_CELL - 6.0, cy + THUMB_CELL - 6.0);
            let h = Hit::Thumb(k);
            if self.thumbs[k].0.to_ascii_lowercase() == sel {
                self.g.fill(&cell, 6.0, pal.accent);
                self.g.fill(&cell.inflate(-2.0), 5.0, pal.card);
            } else if self.ptr.hover == Some(h) {
                self.g.fill(&cell, 6.0, pal.subtle_hover);
            }
            if self.thumbs[k].1.is_none() {
                let path = self.thumbs[k].0.clone();
                let img = self.wic.as_ref().and_then(|w| icons::load(w, &Item { icon: path, ..Default::default() }, px));
                self.thumbs[k].1 = Some(img.map(Pic::new));
            }
            if let Some(Some(pic)) = self.thumbs[k].1.as_mut() {
                if let Some(b) = pic.bitmap(&mut self.g) {
                    let ir = RectF::new(cell.l + (cell.w() - THUMB) / 2.0, cell.t + (cell.h() - THUMB) / 2.0, 0.0, 0.0);
                    self.g.draw_bitmap(&b, &RectF::new(ir.l, ir.t, ir.l + THUMB, ir.t + THUMB), false);
                }
            }
            self.placed.push((h, cell));
        }

        // 起動
        y = c2.b + 16.0;
        self.g.text("起動", &RectF::new(l, y, r, y + 22.0), 14.0, true, pal.text, Align::Left);
        y += 28.0;
        let c3 = RectF::new(l, y, r, y + 224.0);
        card(&self.g, &pal, &c3);
        let fx = l + PAD + LABEL_W;
        let mut ry = c3.t + PAD;
        let label = |g: &mut Gfx, t: &str, ry: f32| g.text(t, &RectF::new(l + PAD, ry, fx - 8.0, ry + 32.0), 14.0, false, pal.text, Align::Left);
        let bb = "参照...";
        let bbw = ui::button_width(&mut self.g, bb);
        label(&mut self.g, "対象", ry);
        self.place_edit(E_TARGET, &RectF::new(fx, ry, r - PAD - bbw - 8.0, ry + 32.0));
        self.button(Hit::BrowseTarget, RectF::new(r - PAD - bbw, ry, r - PAD, ry + 32.0), bb, false);
        ry += 40.0;
        label(&mut self.g, "作業フォルダ", ry);
        self.place_edit(E_DIR, &RectF::new(fx, ry, r - PAD - bbw - 8.0, ry + 32.0));
        self.button(Hit::BrowseDir, RectF::new(r - PAD - bbw, ry, r - PAD, ry + 32.0), bb, false);
        ry += 40.0;
        label(&mut self.g, "引数", ry);
        self.place_edit(E_ARGS, &RectF::new(fx, ry, r - PAD, ry + 32.0));
        ry += 40.0;
        label(&mut self.g, "ウィンドウの大きさ", ry);
        let cr = RectF::new(fx, ry, fx + 200.0, ry + 32.0);
        let st = self.st(Hit::Run);
        ui::combo(&mut self.g, &pal, &cr, self.run.label(), st);
        self.placed.push((Hit::Run, cr));
        ry += 40.0;
        label(&mut self.g, "起動中のとき", ry);
        let cr = RectF::new(fx, ry, fx + 260.0, ry + 32.0);
        let st = self.st(Hit::OpenRunning);
        ui::combo(&mut self.g, &pal, &cr, open_running_label(self.open_running), st);
        self.placed.push((Hit::OpenRunning, cr));

        // 右の列: アイコンの調整
        let (al, ar) = (r + 20.0, W - M);
        self.g.text("アイコンの調整", &RectF::new(al, M, ar, M + 22.0), 14.0, true, pal.text, Align::Left);
        self.g.text("このアイテムだけに効く", &RectF::new(al + 120.0, M, ar, M + 22.0), 11.0, false, pal.text3, Align::Right);
        let c4 = RectF::new(al, M + 28.0, ar, c3.b);
        card(&self.g, &pal, &c4);
        self.paint_crop();
        let (tl, tr) = (al + PAD, ar - PAD);
        let mut ry = c4.t + PAD + CROP_BOX + 8.0;
        let mut bx = tr;
        for (h, t) in [(Hit::ResetAdjust, "元に戻す"), (Hit::TrimIcon, "余白を削る")] {
            let bw = ui::button_width(&mut self.g, t);
            self.button(h, RectF::new(bx - bw, ry, bx, ry + 32.0), t, false);
            bx -= bw + 8.0;
        }
        // 凡例を兼ねた数値の表
        ry += 42.0;
        let (first, gap) = (tl + 104.0, 6.0);
        let cw = (tr - first - 3.0 * gap) / 4.0;
        let col = |k: usize| first + k as f32 * (cw + gap);
        self.g.text("単位は %", &RectF::new(tl, ry, first, ry + 18.0), 12.0, false, pal.text2, Align::Left);
        for (k, t) in ["左", "上", "右", "下"].into_iter().enumerate() {
            self.g.text(t, &RectF::new(col(k), ry, col(k) + cw, ry + 18.0), 12.0, false, pal.text2, Align::Center);
        }
        ry += 22.0;
        for (first_line, text) in [(0, "切り取り"), (4, "余白")] {
            guides::legend(&mut self.g, &pal, &RectF::new(tl, ry, first, ry + 32.0), first_line, 24.0, text);
            // 余白を個別に設定しない間は、4 辺で 1 つの欄にする
            let one = first_line == 4 && !self.pad_each;
            for k in 0..4 {
                let e = E_LINE + first_line + k;
                if !one || k == 0 {
                    let last = if one { 3 } else { k };
                    self.place_edit(e, &RectF::new(col(k), ry, col(last) + cw, ry + 32.0));
                }
                unsafe {
                    let _ = ShowWindow(self.edits[e], if one && k > 0 { SW_HIDE } else { SW_SHOWNA });
                }
            }
            ry += 38.0;
        }
        let ck = RectF::new(tl, ry + 2.0, tl + 20.0, ry + 22.0);
        let st = self.st(Hit::PadEach);
        ui::checkbox(&mut self.g, &pal, &ck, self.pad_each, st);
        let text = "余白の上下左右を個別に設定";
        let tw = self.g.measure(text, 14.0, false).ceil() + 2.0;
        self.g.text(text, &RectF::new(ck.r + 8.0, ry, ck.r + 8.0 + tw, ry + 24.0), 14.0, false, pal.text, Align::Left);
        self.placed.push((Hit::PadEach, RectF::new(tl, ry, ck.r + 8.0 + tw, ry + 24.0)));
        let help = if self.themed {
            "テーマのアイコンを使っているので、この調整は効かない。"
        } else {
            "線をドラッグするか、数値で調整する。どちらの線も画像の端から測る。\n切り取って余白を付けた全体が、アイコンの大きさになる。"
        };
        self.g.text_wrap(help, &RectF::new(tl, ry + 30.0, tr, ry + 66.0), 12.0, pal.text2);
        // OK・キャンセル
        let by = c3.b + 16.0;
        let r = W - M;
        let (ok, cancel) = ("OK", "キャンセル");
        let cw = ui::button_width(&mut self.g, cancel);
        let ow = ui::button_width(&mut self.g, ok);
        self.button(Hit::Cancel, RectF::new(r - cw, by, r, by + 32.0), cancel, false);
        self.button(Hit::Ok, RectF::new(r - cw - 8.0 - ow, by, r - cw - 8.0, by + 32.0), ok, true);
        self.g.end(hdc, pw, ph);
    }

    fn hit(&self, x: f32, y: f32) -> Option<Hit> {
        self.placed.iter().rev().find(|(_, r)| r.contains(x, y)).map(|(h, _)| *h)
    }
}

fn open_running_label(v: Option<bool>) -> &'static str {
    match v {
        None => "本体の設定に従う",
        Some(true) => "ウィンドウを前面に出す",
        Some(false) => "新しく起動する",
    }
}

fn combo_anchor(r: &RectF) -> RECT {
    let (h, s) = (hwnd().unwrap_or_default(), with_p(|p| p.scale).unwrap_or(1.0));
    let mut pt = POINT { x: (r.l * s) as i32, y: (r.t * s) as i32 };
    unsafe {
        let _ = ClientToScreen(h, &mut pt);
    }
    RECT { left: pt.x, top: pt.y, right: pt.x + (r.w() * s) as i32, bottom: pt.y + (r.h() * s) as i32 }
}

fn edit_of(k: usize) -> HWND {
    with_p(|p| p.edits[k]).unwrap_or_default()
}

fn on_click(h: Hit) {
    let owner = hwnd().unwrap_or_default();
    match h {
        Hit::PickMenu => {
            let Some((r, pal)) = with_p(|p| p.placed.iter().find(|x| x.0 == Hit::PickMenu).map(|x| (x.1, p.pal))).flatten() else { return };
            // 項目の文字が入る幅にする（右端はボタンにそろえる）
            let anchor = RectF::new(r.r - 220.0, r.t, r.r, r.b);
            let acts = [(Hit::PickImage, "画像を選択..."), (Hit::PickRes, "アイコンファイルから..."), (Hit::DefaultIcon, "既定のアイコン")];
            let items = acts.iter().map(|a| a.1.to_string()).collect();
            if let Some(k) = ui::popup_list(owner, combo_anchor(&anchor), items, -1, pal) {
                on_click(acts[k].0);
            }
        }
        Hit::PickImage => {
            let cur = get_text(edit_of(E_ICON));
            if let Some(f) = dialogs::pick_files(owner, dialogs::IMAGES, false, if cur.contains(',') { "" } else { &cur }).into_iter().next() {
                set_text(edit_of(E_ICON), &f);
                update_preview();
            }
        }
        Hit::PickRes => {
            let cur = get_text(edit_of(E_ICON));
            let (file, idx) = match cur.rsplit_once(',') {
                Some((f, i)) if i.trim().parse::<i32>().is_ok() => (f.trim().to_string(), i.trim().parse().unwrap_or(0)),
                _ => {
                    let t = crate::shellitem::resolve(&get_text(edit_of(E_TARGET)));
                    let f = if t.to_ascii_lowercase().ends_with(".exe") || t.to_ascii_lowercase().ends_with(".dll") {
                        t
                    } else {
                        icons::expand_env("%SystemRoot%\\System32\\imageres.dll")
                    };
                    (f, 0)
                }
            };
            if let Some(spec) = dialogs::pick_icon(owner, &icons::expand_env(&file), idx) {
                set_text(edit_of(E_ICON), &spec);
                update_preview();
            }
        }
        Hit::DefaultIcon => {
            set_text(edit_of(E_ICON), "");
            update_preview();
        }
        Hit::ChangeFolder => {
            let cur = with_p(|p| p.folder.display().to_string()).unwrap_or_default();
            if let Some(dir) = dialogs::pick_folder(owner, &cur) {
                crate::dock::change(|c| c.icon_folder = dir.clone());
                let list = list_images(Path::new(&dir));
                with_p(|p| {
                    p.folder = PathBuf::from(&dir);
                    p.thumbs = list.into_iter().map(|x| (x, None)).collect();
                    p.thumb_row = 0;
                });
                invalidate();
            }
        }
        Hit::Source(k) => {
            let dir = if k == 0 { icon_folder() } else { theme_icon_folder() };
            let list = list_images(&dir);
            with_p(|p| {
                p.source = k;
                p.folder = dir;
                p.thumbs = list.into_iter().map(|x| (x, None)).collect();
                p.thumb_row = 0;
            });
        }
        Hit::OpenFolder => {
            let Some((dir, source)) = with_p(|p| (p.folder.clone(), p.source)) else { return };
            // 利用者が選んだフォルダは、無くなっていても作らない
            if source == 1 || with_dock(|d| d.cfg.icon_folder.trim().is_empty()).unwrap_or(false) {
                let _ = std::fs::create_dir_all(&dir);
            }
            crate::launch::open_file(&dir);
        }
        Hit::ResetAdjust => {
            with_p(|p| {
                p.crop = IconCrop::default();
                p.pad_each = false;
                // 以前のバージョンの数値の調整（画面には出さない）も戻す
                p.item.adj = IconAdjust::default();
                p.recrop();
            });
        }
        Hit::TrimIcon => {
            // 絵の見えている部分に、切り取りの線を合わせる
            with_p(|p| {
                if let Some(b) = p.whole.as_ref().and_then(|w| w.img.opaque_bounds()) {
                    p.crop.area = IconCrop::around(b).area;
                    p.recrop();
                }
            });
        }
        Hit::PadEach => {
            with_p(|p| {
                p.pad_each = !p.pad_each;
                if !p.pad_each {
                    // 欄が 1 つになるので、4 辺を左の値にそろえる
                    p.set_line(4, p.line_value(4));
                }
                p.show_values(None);
            });
        }
        Hit::Thumb(k) => {
            if let Some(path) = with_p(|p| p.thumbs.get(k).map(|t| t.0.clone())).flatten() {
                set_text(edit_of(E_ICON), &path);
                update_preview();
            }
        }
        Hit::BrowseTarget => {
            let cur = icons::expand_env(&get_text(edit_of(E_TARGET)));
            if let Some(f) = dialogs::pick_files(owner, dialogs::ALL_FILES, false, if Path::new(&cur).is_file() { &cur } else { "" }).into_iter().next() {
                let old_title = get_text(edit_of(E_NAME));
                let old_default = crate::config::title_from_path(&cur);
                set_text(edit_of(E_TARGET), &f);
                if old_title.trim().is_empty() || old_title == old_default {
                    set_text(edit_of(E_NAME), &crate::config::title_from_path(&f));
                }
                update_preview();
            }
        }
        Hit::BrowseDir => {
            let cur = icons::expand_env(&get_text(edit_of(E_DIR)));
            if let Some(d) = dialogs::pick_folder(owner, &cur) {
                set_text(edit_of(E_DIR), &d);
            }
        }
        Hit::Run => {
            let Some((r, pal, sel)) = with_p(|p| (p.placed.iter().find(|x| x.0 == Hit::Run).map(|x| x.1), p.pal, p.run)) else { return };
            let Some(r) = r else { return };
            let items = RunMode::ALL.iter().map(|m| m.label().to_string()).collect();
            let cur = RunMode::ALL.iter().position(|m| *m == sel).unwrap_or(0) as i32;
            if let Some(k) = ui::popup_list(owner, combo_anchor(&r), items, cur, pal) {
                with_p(|p| p.run = RunMode::ALL[k]);
            }
        }
        Hit::OpenRunning => {
            let Some((r, pal, sel)) = with_p(|p| (p.placed.iter().find(|x| x.0 == Hit::OpenRunning).map(|x| x.1), p.pal, p.open_running)) else {
                return;
            };
            let Some(r) = r else { return };
            let opts = [None, Some(true), Some(false)];
            let items = opts.iter().map(|o| open_running_label(*o).to_string()).collect();
            let cur = opts.iter().position(|o| *o == sel).unwrap_or(0) as i32;
            if let Some(k) = ui::popup_list(owner, combo_anchor(&r), items, cur, pal) {
                with_p(|p| p.open_running = opts[k]);
            }
        }
        Hit::Ok => apply_and_close(),
        Hit::Cancel => close(),
        Hit::Edit(k) => unsafe {
            let _ = SetFocus(edit_of(k));
        },
    }
    // 入力中だった余白の欄が隠れるなら、入力を終える
    let hidden = with_p(|p| !p.pad_each && p.edits[E_LINE + 5..].contains(&unsafe { GetFocus() }));
    if hidden == Some(true) {
        unsafe {
            let _ = SetFocus(owner);
        }
    }
    invalidate();
}

fn apply_and_close() {
    let Some((addr, item)) = with_p(|p| (p.addr, current_item(p))) else { return };
    crate::log!("プロパティを反映: {}（{} / ウィンドウの大きさ {} / 起動中のとき {}）", item.title, item.path, item.run.key(), open_running_key(item.open_running));
    with_dock(|d| d.update_item(addr, item));
    close();
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            with_p(|p| p.paint(hdc));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_ACTIVATE => {
            if wparam.0 & 0xFFFF != 0 {
                refresh_thumbs();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            let changed = with_p(|p| {
                p.ptr.track(hwnd);
                if p.crop_drag.is_some() {
                    return p.drag_crop(x / p.scale, y / p.scale);
                }
                let h = p.hit(x / p.scale, y / p.scale);
                p.ptr.move_to(h)
            })
            .unwrap_or(false);
            if changed {
                invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_p(|p| p.ptr.leave(false));
            invalidate();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            // 離すまでマウスを捕まえる
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            let pressed = with_p(|p| {
                let (cx, cy) = (x / p.scale, y / p.scale);
                if let Some(k) = p.crop_line_at(cx, cy) {
                    p.crop_drag = Some((k, p.crop));
                    return true;
                }
                let h = p.hit(x / p.scale, y / p.scale);
                p.ptr.down(h);
                h.is_some()
            })
            .unwrap_or(false);
            if pressed {
                SetCapture(hwnd);
            }
            if with_p(|p| p.crop_drag.is_some()).unwrap_or(false) {
                // 数値の入力を終える（ドラッグに合わせて欄の値を変えられるように）
                let _ = SetFocus(hwnd);
            }
            invalidate();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            let h = with_p(|p| {
                p.crop_drag = None;
                let at = p.hit(x / p.scale, y / p.scale);
                p.ptr.hover = at;
                p.ptr.up(at)
            })
            .flatten();
            if GetCapture() == hwnd {
                let _ = ReleaseCapture();
            }
            invalidate();
            if let Some(h) = h {
                on_click(h);
            }
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = ScreenToClient(hwnd, &mut pt);
                let k = with_p(|p| p.crop_drag.map(|d| d.0).or_else(|| p.crop_line_at(pt.x as f32 / p.scale, pt.y as f32 / p.scale))).flatten();
                if let Some(k) = k {
                    SetCursor(LoadCursorW(None, guides::cursor(k)).unwrap_or_default());
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CAPTURECHANGED => {
            // ほかへ捕まえられたら、押した状態を解く
            if HWND(lparam.0 as *mut _) != hwnd {
                with_p(|p| {
                    p.ptr.press = None;
                    p.crop_drag = None;
                });
                invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) & 0xFFFF) as i16;
            with_p(|p| {
                let cols = thumb_cols();
                let rows = p.thumbs.len().div_ceil(cols);
                let max = rows.saturating_sub(THUMB_ROWS);
                p.thumb_row = if delta < 0 { (p.thumb_row + 1).min(max) } else { p.thumb_row.saturating_sub(1) };
            });
            invalidate();
            LRESULT(0)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let r = with_p(|p| {
                let focused = HWND(lparam.0 as *mut _) == GetFocus();
                ui::edit_colors(hdc, &p.pal, focused);
                if focused {
                    p.brushes.1
                } else {
                    p.brushes.0
                }
            });
            match r {
                Some(b) => LRESULT(b.0 as isize),
                None => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_COMMAND => {
            let id = wparam.0 & 0xFFFF;
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            match id {
                1 => apply_and_close(), // IDOK（Enter）
                2 => close(),           // IDCANCEL（Esc）
                _ => {
                    // EN_SETFOCUS / EN_KILLFOCUS / EN_CHANGE
                    if matches!(code, 0x0100 | 0x0200) {
                        invalidate();
                    }
                    if let Some(k) = id.checked_sub(EDIT_ID0 + E_LINE).filter(|k| *k < 8) {
                        if code == 0x0200 {
                            // 範囲の外の値や読めない文字を、今の値に直す
                            with_p(|p| p.show_values(None));
                        } else if code == 0x0300 {
                            // プログラムから書き換えたときは、欄の中身が今の値と同じなので何もしない
                            let text = get_text(edit_of(E_LINE + k));
                            let changed = with_p(|p| {
                                let v = crate::settings::parse_decimal(&text).map(|v| (v * 10.0).round() as i32);
                                let v = v.filter(|_| GetFocus() == p.edits[E_LINE + k] && text != percent(p.line_value(k)));
                                v.map(|v| p.set_line(k, v)).is_some()
                            });
                            if changed == Some(true) {
                                invalidate();
                            }
                        }
                    }
                    if code == 0x0300 && (id == EDIT_ID0 + E_ICON || id == EDIT_ID0 + E_TARGET) {
                        SetTimer(hwnd, TIMER_PREVIEW, 300, None);
                    }
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_PREVIEW {
                let _ = KillTimer(hwnd, TIMER_PREVIEW);
                update_preview();
            }
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let s = ui::dpi_changed(hwnd, wparam, lparam, W, H);
            with_p(|p| p.scale = s);
            update_resources();
            update_preview();
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            let pal = ui::palette();
            if with_p(|p| std::mem::replace(&mut p.pal, pal) != pal).unwrap_or(false) {
                ui::apply_titlebar(hwnd, pal.dark);
                update_resources();
                invalidate();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            if let Some(d) = with_dock(|d| d.hwnd) {
                let _ = EnableWindow(d, true);
            }
            if let Some(p) = STATE.with(|s| s.borrow_mut().take()) {
                if !p.font.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(p.font.0));
                }
                for b in [p.brushes.0, p.brushes.1] {
                    if !b.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(b.0));
                    }
                }
            }
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_move_one_at_a_time() {
        let start = IconCrop { area: [100, 0, 900, 1000], pad: [50, 0, 0, 0] };
        // 切り取りを動かしても余白は変わらず、余白を動かしても切り取りは変わらない
        assert_eq!(drag_line(start, 0, 300, true), IconCrop { area: [300, 0, 900, 1000], ..start });
        assert_eq!(drag_line(start, 0, -30, true), IconCrop { area: [0, 0, 900, 1000], ..start });
        assert_eq!(drag_line(start, 4, -120, true), IconCrop { pad: [120, 0, 0, 0], ..start });
        assert_eq!(drag_line(start, 4, 30, true), IconCrop { pad: [0; 4], ..start });
        assert_eq!(drag_line(start, 4, -120, false), IconCrop { pad: [120; 4], ..start });
        // 重なっている辺は、動かした向きで決まる
        for k in [1, 5] {
            assert_eq!(drag_line(start, k, 40, true), IconCrop { area: [100, 40, 900, 1000], ..start });
            assert_eq!(drag_line(start, k, -40, true), IconCrop { pad: [50, 40, 0, 0], ..start });
        }
    }

    /// 自動で保存したアイコン（icons\auto）は、一覧に出さない。
    #[test]
    fn list_skips_subfolders() {
        let dir = std::env::temp_dir().join(format!("rsdock-list-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("auto")).unwrap();
        for f in ["b.png", "a.ico", "memo.txt", "auto\\x.png"] {
            std::fs::write(dir.join(f), "x").unwrap();
        }
        let names: Vec<_> = list_images(&dir).iter().map(|p| Path::new(p).file_name().unwrap().to_owned()).collect();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(names, ["a.ico", "b.png"]);
    }

    #[test]
    fn percent_text() {
        for (v, s) in [(0, "0"), (122, "12.2"), (200, "20"), (5, "0.5")] {
            assert_eq!(percent(v), s);
            assert_eq!(crate::settings::parse_decimal(s).map(|x| (x * 10.0).round() as i32), Some(v));
        }
    }
}
