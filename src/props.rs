//! アイテムのプロパティ（本家の「プロパティ」と「アイコンの設定...」を 1 つにした画面）。
//!
//! 名前、アイコン（画像・アイコンファイル・フォルダの画像一覧・既定）、対象、作業フォルダ、引数、
//! ウィンドウの大きさ（通常／最大化／最小化）、起動中のときの動きを設定する。OK で反映して保存する。

use std::cell::RefCell;
use std::path::{Path, PathBuf};

use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{EnableWindow, GetCapture, GetFocus, ReleaseCapture, SetCapture, SetFocus};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::config::{open_running_key, Item, RunMode};
use crate::dialogs;
use crate::dock::with_dock;
use crate::icons::{self, wide, IconImage};
use crate::layout::RectF;
use crate::ui::{self, colorref, get_text, set_text, ui_font, Align, Gfx, Palette, Pointer, St, WM_MOUSELEAVE};

/// 編集するアイテムの場所
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Addr {
    Dock(usize),
    /// フォルダ（ドック上の番号）の中の番号
    Child(usize, usize),
}

const W: f32 = 600.0;
const H: f32 = 900.0;
const M: f32 = 20.0;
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
/// アイコンの調整（拡大率・余白・位置 横・縦）
const E_SCALE: usize = 5;
const E_MARGIN: usize = 6;
const E_DX: usize = 7;
const E_DY: usize = 8;
const EDITS: usize = 9;
const NUM_EDITS: [usize; 4] = [E_SCALE, E_MARGIN, E_DX, E_DY];
const EDIT_ID0: usize = 101;
const TIMER_PREVIEW: usize = 1;

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    PickImage,
    PickRes,
    DefaultIcon,
    ChangeFolder,
    /// 一覧にする画像: 0 = アイコンのフォルダ、1 = テーマのアイコン
    Source(u8),
    OpenThemeIcons,
    ResetAdjust,
    Thumb(usize),
    BrowseTarget,
    BrowseDir,
    Run,
    OpenRunning,
    Ok,
    Cancel,
    Edit(usize),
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
    preview: Option<IconImage>,
    folder: PathBuf,
    source: u8,
    thumbs: Vec<(String, Option<Option<IconImage>>)>,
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
        set_text(edits[E_SCALE], &item.adj.scale.to_string());
        set_text(edits[E_MARGIN], &item.adj.margin.to_string());
        set_text(edits[E_DX], &item.adj.dx.to_string());
        set_text(edits[E_DY], &item.adj.dy.to_string());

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
                item,
                edits,
                wic,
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
    if msg.message == WM_KEYDOWN && (msg.wParam.0 == 0x26 || msg.wParam.0 == 0x28) {
        if let Some(k) = NUM_EDITS.iter().copied().find(|k| edit_of(*k) == msg.hwnd) {
            let step = if unsafe { windows::Win32::UI::Input::KeyboardAndMouse::GetKeyState(0x10) } < 0 { 10 } else { 1 };
            let d = if msg.wParam.0 == 0x26 { step } else { -step };
            let def = if k == E_SCALE { 100 } else { 0 };
            let cur = crate::settings::parse_num(&get_text(msg.hwnd)).unwrap_or(def);
            set_text(msg.hwnd, &(cur + d).to_string());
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
    let num = |k: usize, d: i32| crate::settings::parse_num(&get_text(p.edits[k])).unwrap_or(d);
    it.adj.scale = num(E_SCALE, 100);
    it.adj.margin = num(E_MARGIN, 0);
    it.adj.dx = num(E_DX, 0);
    it.adj.dy = num(E_DY, 0);
    it.adj.clamp();
    it
}

/// テーマのアイコンのフォルダ（使っているテーマのフォルダの icons）
fn theme_icon_folder() -> PathBuf {
    with_dock(|d| d.themes_dir().join(&d.theme.name).join("icons")).unwrap_or_default()
}

fn update_preview() {
    with_p(|p| {
        let it = current_item(p);
        let px = (64.0 * p.scale).round() as u32;
        p.preview = p.wic.as_ref().and_then(|wic| {
            if it.icon.is_empty() && crate::sysint::is_recycle_bin(&it.path) {
                let spec = crate::sysint::recycle_icon(crate::sysint::recycle_full());
                icons::load(wic, &Item { icon: spec, ..Default::default() }, px)
            } else if it.icon.is_empty() && it.path.trim().eq_ignore_ascii_case(crate::config::DOCK_SETTINGS_PATH) {
                icons::load(wic, &Item { path: "ms-settings:".into(), ..Default::default() }, px)
            } else {
                icons::load(wic, &it, px)
            }
        });
    });
    invalidate();
}

fn invalidate() {
    if let Some(h) = hwnd() {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

fn thumb_cols() -> usize {
    (((W - 2.0 * M - 2.0 * PAD) / THUMB_CELL).floor() as usize).max(1)
}

fn card(g: &Gfx, pal: &Palette, r: &RectF) {
    g.fill(r, 6.0, pal.card_border);
    g.fill(&r.inflate(-1.0), 5.0, pal.card);
}

impl P {
    fn st(&self, h: Hit) -> St {
        self.ptr.st(h)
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
        let (l, r) = (M, W - M);

        // 名前とプレビュー
        let c1 = RectF::new(l, M, r, M + 104.0);
        card(&self.g, &pal, &c1);
        let pv = RectF::new(l + PAD, c1.t + 16.0, l + PAD + 72.0, c1.t + 88.0);
        self.g.fill(&pv, 8.0, pal.ctl);
        if let Some(img) = self.preview.clone() {
            if let Some(b) = self.g.bitmap(&img) {
                let base = pv.inflate(-4.0);
                let adj = current_item(self).adj;
                let size = with_dock(|d| d.cfg.icon_size).unwrap_or(48).max(1) as f32;
                let ir = base.adjusted(&adj, base.w() / size);
                if !adj.is_default() {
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
        let c2 = RectF::new(l, y, r, y + 272.0);
        card(&self.g, &pal, &c2);
        let mut yy = c2.t + PAD;
        self.place_edit(E_ICON, &RectF::new(l + PAD, yy, r - PAD, yy + 32.0));
        yy += 42.0;
        let mut bx = l + PAD;
        for (h, t) in [(Hit::PickImage, "画像を選択..."), (Hit::PickRes, "アイコンファイルから..."), (Hit::DefaultIcon, "既定のアイコン")] {
            let bw = ui::button_width(&mut self.g, t);
            self.button(h, RectF::new(bx, yy, bx + bw, yy + 32.0), t, false);
            bx += bw + 8.0;
        }
        yy += 44.0;
        let mut sx = l + PAD;
        for (k, t) in [(0u8, "アイコンのフォルダ"), (1, "テーマのアイコン")] {
            let bw = ui::button_width(&mut self.g, t);
            self.button(Hit::Source(k), RectF::new(sx, yy, sx + bw, yy + 32.0), t, self.source == k);
            sx += bw + 4.0;
        }
        let (fh, fb) = if self.source == 0 { (Hit::ChangeFolder, "フォルダの変更...") } else { (Hit::OpenThemeIcons, "フォルダを開く") };
        let fbw = ui::button_width(&mut self.g, fb);
        self.button(fh, RectF::new(r - PAD - fbw, yy, r - PAD, yy + 32.0), fb, false);
        let ftxt = if self.folder.is_dir() {
            self.folder.display().to_string()
        } else if self.source == 1 {
            format!("テーマのアイコンのフォルダ（icons）がありません: {}", self.folder.display())
        } else {
            format!("フォルダがありません: {}", self.folder.display())
        };
        self.g.text(&ftxt, &RectF::new(l + PAD, c2.b - 22.0, r - PAD - 200.0, c2.b - 4.0), 11.0, false, pal.text3, Align::Left);
        yy += 42.0;
        // 画像の一覧（ホイールで行を送る）
        let cols = thumb_cols();
        let start = self.thumb_row * cols;
        let px = (THUMB * self.scale).round() as u32;
        let sel = get_text(self.edits[E_ICON]).trim().to_ascii_lowercase();
        if self.thumbs.is_empty() {
            self.g.text("画像（png・ico など）がありません", &RectF::new(l + PAD, yy, r - PAD, yy + 2.0 * THUMB_CELL), 13.0, false, pal.text3, Align::Center);
        }
        for k in start..(start + cols * THUMB_ROWS).min(self.thumbs.len()) {
            let n = k - start;
            let cx = l + PAD + (n % cols) as f32 * THUMB_CELL;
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
                self.thumbs[k].1 = Some(img);
            }
            if let Some(Some(img)) = self.thumbs[k].1.clone() {
                if let Some(b) = self.g.bitmap(&img) {
                    let ir = RectF::new(cell.l + (cell.w() - THUMB) / 2.0, cell.t + (cell.h() - THUMB) / 2.0, 0.0, 0.0);
                    self.g.draw_bitmap(&b, &RectF::new(ir.l, ir.t, ir.l + THUMB, ir.t + THUMB), false);
                }
            }
            self.placed.push((h, cell));
        }
        let rows = self.thumbs.len().div_ceil(cols);
        if rows > THUMB_ROWS {
            let t = format!("{}〜{} / {}（ホイールで送る）", start + 1, (start + cols * THUMB_ROWS).min(self.thumbs.len()), self.thumbs.len());
            self.g.text(&t, &RectF::new(l + PAD, c2.b - 22.0, r - PAD, c2.b - 4.0), 11.0, false, pal.text3, Align::Right);
        }

        // アイコンの調整
        y = c2.b + 16.0;
        self.g.text("アイコンの調整", &RectF::new(l, y, r, y + 22.0), 14.0, true, pal.text, Align::Left);
        self.g.text("このアイテムだけに効く。余白はプラスで小さく、マイナスで大きくなる", &RectF::new(l + 120.0, y, r, y + 22.0), 11.0, false, pal.text3, Align::Right);
        y += 28.0;
        let c4 = RectF::new(l, y, r, y + 104.0);
        card(&self.g, &pal, &c4);
        let mut ry = c4.t + PAD;
        let cols = [(E_SCALE, "拡大率", "%"), (E_MARGIN, "余白", "px")];
        let cols2 = [(E_DX, "位置（横）", "px"), (E_DY, "位置（縦）", "px")];
        for row in [cols, cols2] {
            let mut cx = l + PAD;
            for (k, label, unit) in row {
                self.g.text(label, &RectF::new(cx, ry, cx + 84.0, ry + 32.0), 14.0, false, pal.text, Align::Left);
                self.place_edit(k, &RectF::new(cx + 88.0, ry, cx + 168.0, ry + 32.0));
                self.g.text(unit, &RectF::new(cx + 174.0, ry, cx + 200.0, ry + 32.0), 13.0, false, pal.text2, Align::Left);
                cx += 220.0;
            }
            ry += 40.0;
        }
        let rb = "元に戻す";
        let rbw = ui::button_width(&mut self.g, rb);
        self.button(Hit::ResetAdjust, RectF::new(r - PAD - rbw, c4.t + PAD, r - PAD, c4.t + PAD + 32.0), rb, false);

        // 起動
        y = c4.b + 16.0;
        self.g.text("起動", &RectF::new(l, y, r, y + 22.0), 14.0, true, pal.text, Align::Left);
        y += 28.0;
        let c3 = RectF::new(l, y, r, y + 212.0);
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

        // OK・キャンセル
        let by = c3.b + 16.0;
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
        Hit::OpenThemeIcons => {
            let dir = theme_icon_folder();
            let _ = std::fs::create_dir_all(&dir);
            crate::launch::open_file(&dir);
        }
        Hit::ResetAdjust => {
            for (k, v) in [(E_SCALE, "100"), (E_MARGIN, "0"), (E_DX, "0"), (E_DY, "0")] {
                set_text(edit_of(k), v);
            }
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
        WM_MOUSEMOVE => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            let changed = with_p(|p| {
                p.ptr.track(hwnd);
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
                let h = p.hit(x / p.scale, y / p.scale);
                p.ptr.down(h);
                h.is_some()
            })
            .unwrap_or(false);
            if pressed {
                SetCapture(hwnd);
            }
            invalidate();
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = ((lparam.0 & 0xFFFF) as i16 as f32, ((lparam.0 >> 16) & 0xFFFF) as i16 as f32);
            let h = with_p(|p| {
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
        WM_CAPTURECHANGED => {
            // ほかへ捕まえられたら、押した状態を解く
            if HWND(lparam.0 as *mut _) != hwnd {
                with_p(|p| p.ptr.press = None);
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
                    if code == 0x0300 && NUM_EDITS.iter().any(|k| id == EDIT_ID0 + k) {
                        invalidate();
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
