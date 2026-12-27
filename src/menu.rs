//! 右クリックメニュー（自前描画）。
//!
//! - 配色は設定ウィンドウと同じ（`ui::palette()`。アプリの「配色」の設定と Windows のライト／ダークに合わせる）
//! - TrackPopupMenu と同じく、選ぶか閉じるまで戻らない。選んだ項目の ID を返す（閉じたら 0）
//! - サブメニューは、カーソルを合わせて少し待つか、クリック・→・Enter で開く

use std::cell::RefCell;
use std::ffi::c_void;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND};
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, VK_DOWN, VK_END, VK_ESCAPE, VK_HOME, VK_LEFT, VK_MENU, VK_RETURN, VK_RIGHT, VK_SPACE, VK_UP,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::layout::RectF;
use crate::ui::{self, Align, Gfx, Palette};

/// メニューの項目
#[derive(Clone, Debug, Default)]
pub struct Item {
    /// 表示する文字（`&` の次の文字がアクセスキー。`&&` で `&` そのもの）
    pub text: String,
    pub id: usize,
    pub check: bool,
    pub enabled: bool,
    pub sep: bool,
    pub sub: Vec<Item>,
}

impl Item {
    pub fn new(id: usize, text: impl Into<String>) -> Item {
        Item { text: text.into(), id, enabled: true, ..Default::default() }
    }
    pub fn sep() -> Item {
        Item { sep: true, ..Default::default() }
    }
    pub fn sub(text: impl Into<String>, items: Vec<Item>) -> Item {
        Item { text: text.into(), enabled: true, sub: items, ..Default::default() }
    }
    pub fn checked(mut self, on: bool) -> Item {
        self.check = on;
        self
    }
    pub fn enabled(mut self, on: bool) -> Item {
        self.enabled = on;
        self
    }
    fn selectable(&self) -> bool {
        !self.sep && self.enabled
    }
}

/// 表示する文字（`&` を取り除く）と、アクセスキー。タブより後ろ（ショートカットの表記）は使わない。
fn display(text: &str) -> (String, Option<char>) {
    let text = text.split('\t').next().unwrap_or("");
    let mut out = String::new();
    let mut key = None;
    let mut it = text.chars().peekable();
    while let Some(c) = it.next() {
        if c == '&' {
            match it.next() {
                Some('&') => out.push('&'),
                Some(n) => {
                    if key.is_none() {
                        key = n.to_lowercase().next();
                    }
                    out.push(n);
                }
                None => {}
            }
        } else {
            out.push(c);
        }
    }
    // 「開く(&O)」のような書き方は、括弧ごと消す（日本語のメニューの慣習）
    if let Some(k) = key {
        let up = k.to_uppercase().next().unwrap_or(k);
        let tail = format!("({up})");
        if out.ends_with(&tail) {
            out.truncate(out.len() - tail.len());
        } else if let Some(p) = out.find(&tail) {
            out.replace_range(p..p + tail.len(), "");
        }
    }
    (out.trim().to_string(), key)
}

/// 区切りの重なりや先頭・末尾の区切り、空のサブメニューを取り除く。
fn tidy(items: Vec<Item>) -> Vec<Item> {
    let mut out: Vec<Item> = Vec::new();
    for mut it in items {
        if it.sep {
            if out.last().map(|l| !l.sep).unwrap_or(false) {
                out.push(it);
            }
            continue;
        }
        if !it.sub.is_empty() {
            it.sub = tidy(std::mem::take(&mut it.sub));
            if it.sub.is_empty() {
                continue;
            }
        } else if it.id == 0 {
            // ID もサブメニューもない項目は選べない
            continue;
        }
        if display(&it.text).0.is_empty() {
            continue;
        }
        out.push(it);
    }
    while out.last().map(|l| l.sep).unwrap_or(false) {
        out.pop();
    }
    out
}

// ---------------------------------------------------------------------------
// 表示

const ITEM_H: f32 = 28.0;
const SEP_H: f32 = 9.0;
const PAD: f32 = 4.0;
const TEXT: f32 = 12.0;
/// チェックの列と、サブメニューの矢印の列の幅
const GUTTER: f32 = 28.0;
/// サブメニューを開くまでの時間（ms）
const HOVER_MS: u32 = 300;
const TIMER: usize = 1;

struct Level {
    /// 根からの道筋（各階層で開いた項目の番号）
    path: Vec<usize>,
    hwnd: HWND,
    /// ウィンドウのスクリーン座標（物理 px）
    rect: RECT,
    hover: i32,
    /// この階層で開いているサブメニューの項目
    open: i32,
    g: Gfx,
    /// 作業領域に入りきらない長いメニューのスクロール量（論理 px）と、その最大
    scroll: f32,
    max_scroll: f32,
}

struct Menu {
    root: Vec<Item>,
    levels: Vec<Level>,
    pal: Palette,
    scale: f32,
    result: Option<usize>,
    /// メニューの中でボタンを押したか（押していない離す操作は、開いたときのクリックの続き）
    pressed: bool,
    /// サブメニューを開く予定（階層, 項目）
    pending: Option<(usize, usize)>,
    /// 最後に見たカーソルの位置（動いていないときのマウスのメッセージで、キーボードの選択を崩さない）
    last_pt: (i32, i32),
    /// いちばん上の階層を出す向き
    dir: Open,
    /// Alt を押している間に、ほかのキー（アクセスキー）を押したか。押さずに Alt を離したら閉じる
    alt: Option<bool>,
}

/// いちばん上の階層を、押した点のどちら側に出すか。
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Open {
    /// 右下に出し、入りきらなければ反対側へ（ふつうの右クリックメニュー）
    Auto,
    /// 押した点より上（下の辺のドック）
    Up,
    /// 押した点より下（上の辺のドック）
    Down,
    /// 押した点より左（右の辺のドック）
    Left,
    /// 押した点より右（左の辺のドック）
    Right,
}

thread_local! {
    static MENU: RefCell<Option<Menu>> = const { RefCell::new(None) };
}

fn with_m<R>(f: impl FnOnce(&mut Menu) -> R) -> Option<R> {
    MENU.with(|m| match m.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

fn items_at<'a>(root: &'a [Item], path: &[usize]) -> &'a [Item] {
    let mut cur = root;
    for &i in path {
        match cur.get(i) {
            Some(it) => cur = &it.sub,
            None => return &[],
        }
    }
    cur
}

fn item_h(it: &Item) -> f32 {
    if it.sep {
        SEP_H
    } else {
        ITEM_H
    }
}

/// 項目の縦の位置（論理 px。スクロールする前の、メニューの中身の上から）
fn item_top(items: &[Item], i: usize) -> f32 {
    PAD + items[..i].iter().map(item_h).sum::<f32>()
}

/// スクロールできるときの、上下の矢印の帯の高さ（論理 px）
const ARROW_H: f32 = 16.0;

/// 項目 `i` が見えるように、階層 `lv` をスクロールする。
fn scroll_into_view(lv: usize, i: usize) {
    with_m(|m| {
        let s = m.scale;
        let Some(l) = m.levels.get_mut(lv) else { return };
        if l.max_scroll <= 0.0 {
            return;
        }
        let items = items_at(&m.root, &l.path);
        let view = (l.rect.bottom - l.rect.top) as f32 / s;
        let (t, b) = (item_top(items, i), item_top(items, i) + item_h(&items[i]));
        if t - l.scroll < ARROW_H {
            l.scroll = (t - ARROW_H).max(0.0);
        } else if b - l.scroll > view - ARROW_H {
            l.scroll = (b - view + ARROW_H).min(l.max_scroll);
        }
    });
}

/// 階層 `lv` を `dy`（論理 px。下へ正）だけスクロールする。
fn scroll_by(lv: usize, dy: f32) {
    let moved = with_m(|m| {
        let Some(l) = m.levels.get_mut(lv) else { return false };
        let v = (l.scroll + dy).clamp(0.0, l.max_scroll);
        std::mem::replace(&mut l.scroll, v) != v
    })
    .unwrap_or(false);
    if moved {
        close_after(lv);
    }
}

fn level_size(g: &mut Gfx, items: &[Item]) -> (f32, f32) {
    let text_w = items.iter().filter(|it| !it.sep).map(|it| g.measure(&display(&it.text).0, TEXT, false)).fold(0.0f32, f32::max);
    let w = (text_w + GUTTER * 2.0 + PAD * 2.0 + 8.0).clamp(160.0, 480.0);
    let h = items.iter().map(item_h).sum::<f32>() + PAD * 2.0;
    (w, h)
}

fn work_area(x: i32, y: i32) -> RECT {
    unsafe {
        let mon = MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        let _ = GetMonitorInfoW(mon, &mut mi);
        mi.rcWork
    }
}

/// メニューを出し、選んだ項目の ID を返す（閉じたら 0）。`x`, `y` はスクリーン座標。
pub fn track(owner: HWND, x: i32, y: i32, items: Vec<Item>) -> usize {
    track_dir(owner, x, y, items, Open::Auto)
}

thread_local! {
    /// メニューを開いているウィンドウ（開いていなければ None）
    static OWNER: std::cell::Cell<Option<HWND>> = const { std::cell::Cell::new(None) };
}

/// `owner` がメニューを開いているか。「メニューが開いているか」は、どのウィンドウもここだけを見る。
pub fn open_for(owner: HWND) -> bool {
    OWNER.with(|o| o.get()) == Some(owner)
}

/// 開いている印。捨てると、途中で抜けても必ず消える。
struct OpenMark;

impl OpenMark {
    fn set(owner: HWND) -> OpenMark {
        OWNER.with(|o| o.set(Some(owner)));
        OpenMark
    }
}

impl Drop for OpenMark {
    fn drop(&mut self) {
        OWNER.with(|o| o.set(None));
    }
}

/// `track` と同じ。いちばん上の階層は `dir` の向きに、押した点に重ならないように出す。
pub fn track_dir(owner: HWND, x: i32, y: i32, items: Vec<Item>, dir: Open) -> usize {
    let items = tidy(items);
    if items.is_empty() {
        return 0;
    }
    // 入れ子で呼ばれたら何もしない
    if MENU.with(|m| m.borrow().is_some()) {
        return 0;
    }
    // この関数を抜けるまで「開いている」とする
    let _open = OpenMark::set(owner);
    let scale = unsafe { GetDpiForWindow(owner) }.max(96) as f32 / 96.0;
    MENU.with(|m| {
        *m.borrow_mut() = Some(Menu {
            root: items,
            levels: Vec::new(),
            pal: ui::palette(),
            scale,
            result: None,
            pressed: false,
            pending: None,
            last_pt: (x, y),
            dir,
            alt: None,
        })
    });
    // 前のメニューの「後で閉じる」を持ち越さない
    CLOSE_LATER.with(|c| c.set(None));
    unsafe {
        let _ = SetForegroundWindow(owner);
    }
    if !open_level(owner, Vec::new(), (x, y), None) {
        MENU.with(|m| *m.borrow_mut() = None);
        return 0;
    }
    let root = with_m(|m| m.levels[0].hwnd).unwrap_or_default();
    unsafe {
        SetCapture(root);
        let mut msg = MSG::default();
        loop {
            if with_m(|m| m.result.is_some()).unwrap_or(true) {
                break;
            }
            if GetCapture() != root {
                with_m(|m| {
                    m.result.get_or_insert(0);
                });
                break;
            }
            if !GetMessageW(&mut msg, None, 0, 0).as_bool() {
                PostQuitMessage(msg.wParam.0 as i32);
                break;
            }
            match msg.message {
                WM_MOUSEMOVE => on_move(),
                WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN | WM_NCLBUTTONDOWN | WM_NCRBUTTONDOWN => on_down(),
                WM_LBUTTONUP | WM_RBUTTONUP => on_up(),
                WM_TIMER if msg.wParam.0 == TIMER && msg.hwnd == root => {
                    let _ = KillTimer(root, TIMER);
                    on_timer();
                }
                WM_KEYDOWN | WM_SYSKEYDOWN => {
                    on_key(msg.wParam.0 as u16);
                    let _ = TranslateMessage(&msg);
                }
                WM_CHAR | WM_SYSCHAR => {
                    with_m(|m| {
                        if m.alt.is_some() {
                            m.alt = Some(true);
                        }
                    });
                    if let Some(c) = char::from_u32(msg.wParam.0 as u32) {
                        on_char(c);
                    }
                }
                WM_SYSKEYUP | WM_KEYUP if msg.wParam.0 as u16 == VK_MENU.0 => {
                    // Alt だけを押して離したら閉じる（Alt＋アクセスキーなら閉じない）
                    with_m(|m| {
                        if m.alt.take() == Some(false) {
                            m.result = Some(0);
                        }
                    });
                }
                WM_MOUSEWHEEL => {
                    let delta = ((msg.wParam.0 >> 16) & 0xFFFF) as i16 as f32;
                    let lv = hit(cursor()).map(|x| x.0).or_else(|| with_m(|m| m.levels.len() - 1));
                    if let Some(lv) = lv {
                        scroll_by(lv, -delta / 120.0 * ITEM_H * 3.0);
                        redraw(lv);
                    }
                }
                WM_SYSKEYUP | WM_KEYUP | WM_SYSDEADCHAR | WM_DEADCHAR => {}
                _ => {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }
        let _ = KillTimer(root, TIMER);
        let levels = with_m(|m| m.levels.iter().map(|l| l.hwnd).collect::<Vec<_>>()).unwrap_or_default();
        if GetCapture() == root {
            let _ = ReleaseCapture();
        }
        for h in levels.into_iter().rev() {
            let _ = DestroyWindow(h);
        }
    }
    MENU.with(|m| m.borrow_mut().take()).and_then(|m| m.result).unwrap_or(0)
}

/// 階層を開く。`at` は出したい位置（左上）、`beside` は親の項目のスクリーン座標（左右に収まらなければ反対側に出す）。
fn open_level(owner: HWND, path: Vec<usize>, at: (i32, i32), beside: Option<RECT>) -> bool {
    let Some(mut g) = Gfx::new() else { return false };
    let Some((w, h, scale, dir)) = with_m(|m| {
        let items = items_at(&m.root, &path);
        let (w, h) = level_size(&mut g, items);
        (w, h, m.scale, m.dir)
    }) else {
        return false;
    };
    let (pw, mut ph) = ((w * scale).round() as i32, (h * scale).round() as i32);
    let wa = work_area(at.0, at.1);
    // 作業領域より長いメニューは、作業領域の高さにしてスクロールで見せる
    let full = ph;
    ph = ph.min(wa.bottom - wa.top);
    let max_scroll = (full - ph) as f32 / scale;
    let (mut x, mut y) = at;
    match beside {
        Some(p) => {
            if x + pw > wa.right {
                x = p.left - pw + (2.0 * scale) as i32;
            }
            if y + ph > wa.bottom {
                y = (wa.bottom - ph).max(wa.top);
            }
        }
        None => {
            // 押した点から少し離して出す（カーソルの先がメニューに重ならないように）
            let gap = (2.0 * scale).round() as i32;
            match dir {
                Open::Auto => {
                    if x + pw > wa.right {
                        x -= pw;
                    }
                    if y + ph > wa.bottom {
                        y -= ph;
                    }
                }
                Open::Up | Open::Down => {
                    if x + pw > wa.right {
                        x -= pw;
                    }
                    y = if dir == Open::Up { y - ph - gap } else { y + gap };
                }
                Open::Left | Open::Right => {
                    if y + ph > wa.bottom {
                        y -= ph;
                    }
                    x = if dir == Open::Left { x - pw - gap } else { x + gap };
                }
            }
        }
    }
    x = x.clamp(wa.left, (wa.right - pw).max(wa.left));
    y = y.clamp(wa.top, (wa.bottom - ph).max(wa.top));
    let hwnd = unsafe {
        let class = w!("RSDockMenu");
        let Some(hinst) = crate::ui::register_class(class, Some(proc_), CS_DROPSHADOW) else { return false };
        let Ok(hwnd) = CreateWindowExW(
            WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class,
            w!(""),
            WS_POPUP,
            x,
            y,
            pw,
            ph,
            owner,
            None,
            hinst,
            None,
        ) else {
            return false;
        };
        let pref = DWMWCP_ROUND;
        let _ = DwmSetWindowAttribute(hwnd, DWMWA_WINDOW_CORNER_PREFERENCE, &pref as *const _ as *const c_void, 4);
        hwnd
    };
    with_m(|m| {
        m.levels.push(Level { path, hwnd, rect: RECT { left: x, top: y, right: x + pw, bottom: y + ph }, hover: -1, open: -1, g, scroll: 0.0, max_scroll })
    });
    unsafe {
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
    }
    true
}

/// `lv` より深い階層を閉じる。
fn close_after(lv: usize) {
    let hs = with_m(|m| {
        let mut hs = Vec::new();
        while m.levels.len() > lv + 1 {
            if let Some(l) = m.levels.pop() {
                hs.push(l.hwnd);
            }
        }
        if let Some(l) = m.levels.get_mut(lv) {
            l.open = -1;
        }
        hs
    })
    .unwrap_or_default();
    for h in hs {
        unsafe {
            let _ = DestroyWindow(h);
        }
    }
    redraw(lv);
}

fn redraw(lv: usize) {
    if let Some(h) = with_m(|m| m.levels.get(lv).map(|l| l.hwnd)).flatten() {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

/// 階層 `lv` の項目 `i` のサブメニューを開く。`focus` なら、開いた先の最初の項目を選ぶ。
fn open_sub(lv: usize, i: usize, focus: bool) {
    let Some((owner, path, item_rect, has_sub, already)) = with_m(|m| {
        let l = m.levels.get(lv)?;
        let items = items_at(&m.root, &l.path);
        let it = items.get(i)?;
        let top = l.rect.top + ((item_top(items, i) - l.scroll) * m.scale) as i32;
        let r = RECT { left: l.rect.left, top, right: l.rect.right, bottom: top + (ITEM_H * m.scale) as i32 };
        let mut path = l.path.clone();
        path.push(i);
        let owner = unsafe { GetWindow(m.levels[0].hwnd, GW_OWNER) }.unwrap_or_default();
        Some((owner, path, r, !it.sub.is_empty() && it.enabled, l.open == i as i32))
    })
    .flatten() else {
        return;
    };
    if !has_sub {
        return;
    }
    if !already {
        close_after(lv);
        let s = with_m(|m| m.scale).unwrap_or(1.0);
        let at = (item_rect.right - (2.0 * s) as i32, item_rect.top - (PAD * s) as i32);
        if !open_level(owner, path, at, Some(item_rect)) {
            return;
        }
        with_m(|m| m.levels[lv].open = i as i32);
    }
    if focus {
        with_m(|m| {
            let l = m.levels.last_mut().unwrap();
            let items = items_at(&m.root, &l.path);
            l.hover = items.iter().position(|x| x.selectable()).map(|x| x as i32).unwrap_or(-1);
        });
        let n = with_m(|m| m.levels.len()).unwrap_or(1);
        redraw(n - 1);
    }
    redraw(lv);
}

/// スクリーン座標の点が、どの階層のどの項目にあるか（深い階層を優先）。
fn hit(pt: POINT) -> Option<(usize, Option<usize>)> {
    with_m(|m| {
        for (lv, l) in m.levels.iter().enumerate().rev() {
            let r = l.rect;
            if pt.x < r.left || pt.x >= r.right || pt.y < r.top || pt.y >= r.bottom {
                continue;
            }
            let y0 = (pt.y - r.top) as f32 / m.scale;
            // スクロールできるときは、上下の矢印の帯は項目にしない
            if l.max_scroll > 0.0 && (y0 < ARROW_H || y0 >= (r.bottom - r.top) as f32 / m.scale - ARROW_H) {
                return Some((lv, None));
            }
            let y = y0 + l.scroll;
            let items = items_at(&m.root, &l.path);
            let mut top = PAD;
            for (i, it) in items.iter().enumerate() {
                let h = item_h(it);
                if y >= top && y < top + h {
                    return Some((lv, (!it.sep).then_some(i)));
                }
                top += h;
            }
            return Some((lv, None));
        }
        None
    })
    .flatten()
}

fn cursor() -> POINT {
    let mut pt = POINT::default();
    unsafe {
        let _ = GetCursorPos(&mut pt);
    }
    pt
}

fn root_hwnd() -> HWND {
    with_m(|m| m.levels[0].hwnd).unwrap_or_default()
}

fn on_move() {
    let pt = cursor();
    if with_m(|m| std::mem::replace(&mut m.last_pt, (pt.x, pt.y)) == (pt.x, pt.y)).unwrap_or(true) {
        return;
    }
    let Some((lv, i)) = hit(pt) else {
        // メニューの外へ出たら、開く予定のサブメニューは取りやめる
        if with_m(|m| m.pending.take()).flatten().is_some() {
            unsafe {
                let _ = KillTimer(root_hwnd(), TIMER);
            }
        }
        return;
    };
    // 深い階層にいる間は、親の階層では開いている項目を選んでいることにする
    let parents = with_m(|m| {
        let mut v = Vec::new();
        for (k, l) in m.levels.iter_mut().enumerate().take(lv) {
            if l.hover != l.open {
                l.hover = l.open;
                v.push(k);
            }
        }
        v
    })
    .unwrap_or_default();
    for k in parents {
        redraw(k);
    }
    let changed = with_m(|m| {
        let l = &mut m.levels[lv];
        let h = i.map(|x| x as i32).unwrap_or(-1);
        std::mem::replace(&mut l.hover, h) != h
    })
    .unwrap_or(false);
    if !changed {
        return;
    }
    redraw(lv);
    // カーソルを合わせた項目のサブメニューを、少し待ってから開く（別の項目なら、開いているものを閉じる）
    let root = root_hwnd();
    let plan = with_m(|m| {
        let l = &m.levels[lv];
        let items = items_at(&m.root, &l.path);
        let sub = i.filter(|x| items.get(*x).map(|it| !it.sub.is_empty() && it.enabled).unwrap_or(false));
        m.pending = sub.map(|x| (lv, x));
        (l.open, sub)
    });
    unsafe {
        let _ = KillTimer(root, TIMER);
    }
    if let Some((open, sub)) = plan {
        if sub.is_some() || open >= 0 {
            unsafe {
                SetTimer(root, TIMER, HOVER_MS, None);
            }
        }
        if sub.is_none() && open >= 0 {
            // 開いているサブメニューは、待ち時間の後で閉じる
            with_m(|m| m.pending = None);
            let lv2 = lv;
            CLOSE_LATER.with(|c| c.set(Some(lv2)));
        } else if sub.is_some() {
            // 別のサブメニューの項目（または開いている項目）に戻ったら、閉じる予定は取りやめる
            CLOSE_LATER.with(|c| c.set(None));
        }
    }
}

thread_local! {
    /// 待ち時間の後で閉じる階層
    static CLOSE_LATER: std::cell::Cell<Option<usize>> = const { std::cell::Cell::new(None) };
}

/// 待ち時間が過ぎた: 開いたままのサブメニューを閉じ（カーソルがそこへ移っていなければ）、予定のサブメニューを開く。
fn on_timer() {
    if let Some(lv) = CLOSE_LATER.with(|c| c.take()) {
        let keep = hit(cursor()).map(|(l, _)| l > lv).unwrap_or(false);
        if !keep {
            close_after(lv);
        }
    }
    if let Some((lv, i)) = with_m(|m| m.pending.take()).flatten() {
        open_sub(lv, i, false);
    }
}

/// 開く予定のサブメニューと、閉じる予定を取りやめる（クリックやキーで操作したとき）。
fn cancel_pending() {
    with_m(|m| m.pending = None);
    CLOSE_LATER.with(|c| c.set(None));
    unsafe {
        let _ = KillTimer(root_hwnd(), TIMER);
    }
}

fn on_down() {
    with_m(|m| m.pressed = true);
    cancel_pending();
    match hit(cursor()) {
        None => {
            with_m(|m| m.result = Some(0));
        }
        Some((lv, Some(i))) => {
            // サブメニューの項目は、押したときに開く
            open_sub(lv, i, false);
        }
        Some(_) => {}
    }
}

fn on_up() {
    if !with_m(|m| m.pressed).unwrap_or(false) {
        return;
    }
    if let Some((lv, Some(i))) = hit(cursor()) {
        activate(lv, i, false);
    }
}

/// 項目を選ぶ。サブメニューなら開く。
fn activate(lv: usize, i: usize, focus: bool) {
    let Some((id, sub, ok)) = with_m(|m| {
        let items = items_at(&m.root, &m.levels[lv].path);
        items.get(i).map(|it| (it.id, !it.sub.is_empty(), it.selectable()))
    })
    .flatten() else {
        return;
    };
    if !ok {
        return;
    }
    if sub {
        open_sub(lv, i, focus);
    } else if id != 0 {
        with_m(|m| m.result = Some(id));
    }
}

fn on_key(vk: u16) {
    if vk == VK_MENU.0 {
        // 閉じるかどうかは、Alt を離したときに決める
        // 押し続けたときの繰り返しでは、アクセスキーを押した記録を消さない
        with_m(|m| {
            m.alt.get_or_insert(false);
        });
        return;
    }
    cancel_pending();
    let Some((lv, hover, n)) = with_m(|m| {
        let lv = m.levels.len() - 1;
        let l = &m.levels[lv];
        (lv, l.hover, items_at(&m.root, &l.path).len())
    }) else {
        return;
    };
    let step = |dir: i32| {
        with_m(|m| {
            let l = m.levels.last_mut().unwrap();
            let items = items_at(&m.root, &l.path);
            let mut h = l.hover;
            for _ in 0..n {
                h = if h < 0 {
                    if dir > 0 {
                        0
                    } else {
                        n as i32 - 1
                    }
                } else {
                    (h + dir).rem_euclid(n as i32)
                };
                if items[h as usize].selectable() {
                    break;
                }
            }
            l.hover = h;
        });
        if let Some(h) = with_m(|m| m.levels[lv].hover).filter(|h| *h >= 0) {
            scroll_into_view(lv, h as usize);
        }
        redraw(lv);
    };
    match vk {
        k if k == VK_ESCAPE.0 => {
            if lv == 0 {
                with_m(|m| m.result = Some(0));
            } else {
                close_after(lv - 1);
            }
        }
        k if k == VK_LEFT.0 => {
            if lv > 0 {
                close_after(lv - 1);
            }
        }
        k if k == VK_UP.0 => step(-1),
        k if k == VK_DOWN.0 => step(1),
        k if k == VK_HOME.0 => {
            with_m(|m| m.levels.last_mut().unwrap().hover = -1);
            step(1);
        }
        k if k == VK_END.0 => {
            with_m(|m| m.levels.last_mut().unwrap().hover = -1);
            step(-1);
        }
        k if k == VK_RIGHT.0 => {
            if hover >= 0 {
                open_sub(lv, hover as usize, true);
            }
        }
        k if (k == VK_RETURN.0 || k == VK_SPACE.0)
            && hover >= 0 => {
                activate(lv, hover as usize, true);
            }
        _ => {}
    }
}

/// アクセスキー。1 つだけなら選び、いくつもあるなら順に移る。
fn on_char(c: char) {
    let c = c.to_lowercase().next().unwrap_or(c);
    if c.is_control() || c == ' ' {
        return;
    }
    let Some((lv, hits, hover)) = with_m(|m| {
        let lv = m.levels.len() - 1;
        let l = &m.levels[lv];
        let items = items_at(&m.root, &l.path);
        let hits: Vec<usize> = items.iter().enumerate().filter(|(_, it)| it.selectable() && display(&it.text).1 == Some(c)).map(|(i, _)| i).collect();
        (lv, hits, l.hover)
    }) else {
        return;
    };
    match hits.len() {
        0 => {}
        1 => {
            with_m(|m| m.levels[lv].hover = hits[0] as i32);
            scroll_into_view(lv, hits[0]);
            redraw(lv);
            activate(lv, hits[0], true);
        }
        _ => {
            let next = hits.iter().find(|i| **i as i32 > hover).copied().unwrap_or(hits[0]);
            with_m(|m| m.levels[lv].hover = next as i32);
            scroll_into_view(lv, next);
            redraw(lv);
        }
    }
}

fn paint(hwnd: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let hdc = BeginPaint(hwnd, &mut ps);
        let mut rc = RECT::default();
        let _ = GetClientRect(hwnd, &mut rc);
        with_m(|m| {
            let (p, s) = (m.pal, m.scale);
            let Some(lv) = m.levels.iter().position(|l| l.hwnd == hwnd) else { return };
            let items: Vec<Item> = items_at(&m.root, &m.levels[lv].path).to_vec();
            let l = &mut m.levels[lv];
            if !l.g.begin(rc.right, rc.bottom, s, p.popup) {
                return;
            }
            let w = rc.right as f32 / s;
            let mut top = PAD - l.scroll;
            for (i, it) in items.iter().enumerate() {
                let h = item_h(it);
                if it.sep {
                    let y = top + h / 2.0;
                    l.g.fill(&RectF::new(0.0, y - 0.5, w, y + 0.5), 0.0, p.divider);
                    top += h;
                    continue;
                }
                let r = RectF::new(PAD, top + 2.0, w - PAD, top + h - 2.0);
                if it.enabled && (i as i32 == l.hover || i as i32 == l.open) {
                    l.g.fill(&r, 4.0, if p.dark { 0x383838 } else { 0xEDEDED });
                }
                let col = if it.enabled { p.text } else { p.text3 };
                if it.check {
                    l.g.glyph('\u{E73E}', &RectF::new(r.l, r.t, r.l + GUTTER, r.b), 12.0, col);
                }
                let (text, _) = display(&it.text);
                l.g.text(&text, &RectF::new(r.l + GUTTER, r.t, r.r - GUTTER, r.b), TEXT, false, col, Align::Left);
                if !it.sub.is_empty() {
                    l.g.glyph('\u{E76C}', &RectF::new(r.r - GUTTER, r.t, r.r, r.b), 10.0, col);
                }
                top += h;
            }
            // 長いメニュー: 上下に矢印の帯を出す（隠れている側だけ矢印を濃く）
            if l.max_scroll > 0.0 {
                let hh = rc.bottom as f32 / s;
                for (t, up) in [(0.0, true), (hh - ARROW_H, false)] {
                    let band = RectF::new(0.0, t, w, t + ARROW_H);
                    l.g.fill(&band, 0.0, p.popup);
                    let more = if up { l.scroll > 0.0 } else { l.scroll < l.max_scroll };
                    l.g.glyph(if up { '\u{E70E}' } else { '\u{E70D}' }, &band, 8.0, if more { p.text2 } else { p.text3 });
                }
            }
            l.g.end(hdc, rc.right, rc.bottom);
        });
        let _ = EndPaint(hwnd, &ps);
    }
}

unsafe extern "system" fn proc_(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            paint(hwnd);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_CAPTURECHANGED => {
            with_m(|m| {
                if m.result.is_none() {
                    m.result = Some(0);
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
    use super::*;

    #[test]
    fn display_text() {
        assert_eq!(display("開く(&O)"), ("開く".to_string(), Some('o')));
        assert_eq!(display("&Copy\tCtrl+C"), ("Copy".to_string(), Some('c')));
        assert_eq!(display("A && B"), ("A & B".to_string(), None));
    }

    #[test]
    fn tidy_separators() {
        let v = tidy(vec![
            Item::sep(),
            Item::new(1, "a"),
            Item::sep(),
            Item::sep(),
            Item::sub("empty", vec![Item::sep()]),
            Item::new(2, "b"),
            Item::sep(),
        ]);
        let t: Vec<_> = v.iter().map(|i| if i.sep { "-".to_string() } else { i.text.clone() }).collect();
        assert_eq!(t, ["a", "-", "b"]);
    }
}
