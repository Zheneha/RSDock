//! ドックのウィンドウ。状態、タイマー、入力、メニュー、描画のまとめ役。
//! 計算は `layout` と `motion`、描画は `render` に任せる。

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::time::Instant;

use windows::core::w;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::*;

use windows::Foundation::Numerics::Matrix3x2;

use crate::config::{Config, FolderView, IconAdjust, Item, Layering, Side};
use crate::icons::{self, IconImage};
use crate::layout::{Geometry, Kind, Layout, RectF};
use crate::render::Renderer;
use crate::theme::{self, Theme};
use crate::{folder, frame, input, launch, motion, running, settings, system, words};

mod items;
mod folders;
mod paint;

const TIMER_ID: usize = 1;
/// ウィンドウが作られた・閉じられたあとに、起動中のアプリを調べ直すタイマー
const SCAN_TIMER_ID: usize = 3;
/// 何もしていないときのタイマーの間隔（自動で隠れている間は短くして、画面の端を見張る）
const IDLE_MS: u32 = 200;
const HIDDEN_MS: u32 = 100;
/// カーソルの監視が要らない間の間隔（30 秒ごとの確認だけを行う。端数は、秒の切り捨てで 1 回飛ばさないため）
const SLEEP_MS: u32 = 30_100;
/// 同上。ホットキーの登録をやり直している間
const SLEEP_RETRY_MS: u32 = 5_100;
/// 使わなくなってから、描画の作業領域を手放すまでの時間
const TRIM_AFTER_MS: u128 = 1_000;
/// カーソルが乗ったまま止まっている間の間隔（動いている間は、画面の更新に合わせる）
const FAST_MS: u32 = 15;
/// カーソルが止まってから、画面の更新に合わせるのをやめるまでの時間
const STILL_AFTER_MS: u128 = 150;
const DRAG_THRESHOLD: i32 = 5;

/// 設定ウィンドウなどから「設定が変わった」と知らせるメッセージ
pub const WM_APP_APPLY: u32 = WM_APP + 1;
/// ドロップでアイテムを受け取った
const WM_APP_DROP: u32 = WM_APP + 2;
/// ごみ箱の中身が変わった（シェルの変更通知）
const WM_APP_RECYCLE: u32 = WM_APP + 3;
/// 外からドラッグしているアイテムがドックの上を動いている（WPARAM 1）／離れた（WPARAM 0）
const WM_APP_DRAG_OVER: u32 = WM_APP + 6;
/// 設定ファイルについて知らせる（保存しない理由）。文言は `Dock::ini_warn`
const WM_APP_INI_WARN: u32 = WM_APP + 7;
/// 画面の更新（動いている間だけ来る）
const WM_APP_FRAME: u32 = WM_APP + 4;
/// フォルダを閉じたとき（中身を消した台を元に戻すため、描き直す）
pub const WM_APP_REDRAW: u32 = WM_APP + 5;
/// 二重に起動されたとき、あとから起動したほうが送る（起動中のドックの設定ウィンドウを開く）
pub const WM_APP_SECOND: u32 = WM_APP + 8;
/// ごみ箱の変更通知のあとに、ごみ箱を調べ直すタイマー
const RECYCLE_TIMER_ID: usize = 4;
/// 全画面のアプリが前面にあるかを確かめるタイマー。切り替わりは通知で分かるが、
/// 前面になったあとで全画面に変わるアプリもあるため、間を空けて見る
const FULL_TIMER_ID: usize = 5;
/// 変えた設定を、少し待ってから保存するタイマー
const SAVE_TIMER_ID: usize = 6;
const SAVE_MS: u32 = 1_000;
/// アイコンの大きさを変えたあと、止まってからアイコンを作り直すタイマー
const ICONS_TIMER_ID: usize = 8;
const ICONS_MS: u32 = 200;
const FULL_MS: u32 = 2_000;
/// 前面のウィンドウが替わった
const WM_APP_FRONT: u32 = WM_APP + 9;
/// タスクトレイのアイコンが押された
const WM_APP_TRAY: u32 = WM_APP + 10;
/// 同じく、キーボードで決定された
const NIN_KEYSELECT: u32 = WM_USER + 1;

thread_local! {
    static DOCK: RefCell<Option<Dock>> = const { RefCell::new(None) };
}

/// ホットキーの状態
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HotkeyStatus {
    /// 使わない設定
    Off,
    /// 登録できている
    Ok,
    /// ほかのアプリが使用中で登録できない（あとでやり直す）
    InUse,
    /// 書き方が正しくない
    Invalid,
}

/// ドックの状態を借りて処理する。処理中に再入された場合（モーダルループ中など）は何もしない。
pub fn with_dock<R>(f: impl FnOnce(&mut Dock) -> R) -> Option<R> {
    DOCK.with(|d| match d.try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(|d| {
            let r = f(d);
            if d.dirty {
                d.wake_if_asleep();
            }
            r
        }),
        Err(_) => None,
    })
}

struct IconSlot {
    img: Option<IconImage>,
    bmp: Option<ID2D1Bitmap>,
    gen: u64,
    bounce: Option<Instant>,
    /// 影の画像。キー（色、不透明度、ぼかしの px）が変わったら作り直す
    shadow_key: Option<(u32, i32, u32)>,
    shadow_img: Option<IconImage>,
    shadow_bmp: Option<ID2D1Bitmap>,
    shadow_gen: u64,
    /// フォルダの中身のアイコン
    kids: Vec<Option<IconImage>>,
    /// 通常の大きさに縮小した画像（拡大していないときに使う）
    small_img: Option<IconImage>,
    small_bmp: Option<ID2D1Bitmap>,
    small_gen: u64,
    /// 並べ替えのアニメーション：今の表示位置と、計算上の位置の差（u の px）。0 へ向かって縮む
    slide: f32,
    /// 並べ替えの直前の表示上の中心（`with_slide` の中だけで使う）
    slide_prev: Option<f32>,
    /// アイコンの見えている部分の範囲（画像に対する割合。左, 上, 右, 下）。インジケータの位置に使う
    opaque: Option<(f32, f32, f32, f32)>,
    /// 切り取ったアイコンの、絵の幅と高さの比（切り取っていなければ同じ値）。ドックの上で占める幅を決める
    shape: (f32, f32),
}

impl IconSlot {
    fn new(img: Option<IconImage>) -> Self {
        let opaque = img.as_ref().and_then(|i| i.opaque_bounds());
        IconSlot {
            img,
            opaque,
            shape: (1.0, 1.0),
            bmp: None,
            gen: 0,
            bounce: None,
            shadow_key: None,
            shadow_img: None,
            shadow_bmp: None,
            shadow_gen: 0,
            kids: Vec::new(),
            small_img: None,
            small_bmp: None,
            small_gen: 0,
            slide: 0.0,
            slide_prev: None,
        }
    }
}

/// 並べ替えのアニメーションの時定数（ms）。約 3 倍の時間で止まる
const SLIDE_TAU_MS: f32 = 45.0;


/// テーマエディタのプレビューの見本。
pub struct Sample {
    /// 描いた画像（乗算済み BGRA、物理 px）
    pub img: IconImage,
    /// プレビュー欄の中央に合わせる点（画像の px）
    pub anchor: (f32, f32),
    /// 合わせる点を中央から下へずらす量（物理 px）。テーマの設定では変わらない
    pub bias: f32,
    /// 下側の、ぼかしが広がっただけの余白（px）。大きさを合わせるときは数えない
    pub pad: f32,
}

/// `--sweep` の計測
struct Sweep {
    start: Instant,
    last: Instant,
    since: Instant,
    /// コマの間隔（ms）と、1 コマの処理にかかった時間（ms）
    gaps: Vec<f32>,
    work: Vec<f32>,
}

/// 見本に並べるもの
#[derive(Clone, Copy, PartialEq, Debug)]
enum SampleItem {
    /// ドックのアイテム（スロットの番号）
    Slot(usize),
    Sep,
    /// 見本のアイコン
    Blank,
    /// 開いて見せるフォルダと同じフォルダを、閉じた状態で描く（中身を消す設定との違いを見せる）
    Twin(usize),
}

struct Press {
    idx: usize,
    x: i32,
    y: i32,
}

pub struct Dock {
    pub hwnd: HWND,
    pub cfg: Config,
    cfg_path: PathBuf,
    mon: system::Monitor,
    geo: Geometry,
    renderer: Renderer,
    wic: IWICImagingFactory,
    slots: Vec<IconSlot>,
    icon_px: u32,
    /// 大きさを変えている途中（今ある画像を伸縮して見せ、作り直しは `ICONS_TIMER_ID` を待つ）
    icons_late: bool,
    /// アイコンを読んだときのテーマの名前と [Icons]（変わったら読み直す）
    theme_icons_key: Option<(String, Vec<(String, String)>)>,
    /// ドックにフォルダが無いときに、プレビューに出す見本のフォルダのアイコンと、その元の設定
    sample_folder: Option<(String, IconSlot)>,
    /// 中身を描かないフォルダの台（開いている間のフォルダ）
    empty_plate: Option<(String, IconSlot)>,
    /// 中身を消して描くフォルダ（開いているフォルダ）
    eject: Option<usize>,
    last_tick: Instant,
    /// 設定ファイルを上書きしない理由（読めなかった・ほかで変更された）。「設定を再読み込み」で解ける
    ini_block: RefCell<Option<String>>,
    /// 最後に読んだ・書いた設定ファイルの中身（同じなら書かない）
    ini_last: RefCell<String>,
    /// 最後に読んだ・書いたときの設定ファイルの更新日時と大きさ（変わっていたら、ほかで書き換えられた）
    ini_stamp: Cell<Option<(std::time::SystemTime, u64)>>,
    /// 知らせる文言（WM_APP_INI_WARN で出す）
    ini_warn: RefCell<Option<String>>,
    /// カーソルが最後に動いた時刻
    moved_at: Instant,
    /// アイテムごとの起動中の判定対象（フォルダは中身すべて）と、その元になったパスの並び
    targets: Vec<Vec<running::Target>>,
    targets_key: String,
    /// アイテムごとの「起動中」
    running: Vec<bool>,
    last_scan: Option<Instant>,
    /// ホットキーで隠している
    user_hidden: bool,
    /// 全画面のアプリが前面にあるので、隠して処理も止めている
    full_hidden: bool,
    front: running::FrontWatch,
    full_timer: bool,
    /// タスクトレイにアイコンを出している
    tray: bool,
    /// 登録済みのホットキー
    hotkey_applied: Option<String>,
    /// ホットキーを登録できているか。できていなければ、一定の間隔で登録をやり直す
    hotkey_ok: bool,
    hotkey_retry: Option<Instant>,
    /// 設定ウィンドウでキーを押して登録している間は、ホットキーを外しておく
    hotkey_paused: bool,
    /// ごみ箱が空でないか（まだ調べていなければ None）
    recycle_full: Option<bool>,
    last_recycle: Option<Instant>,
    zoom_t: f32,
    focus_u: f32,
    hover_idx: Option<usize>,
    /// ハイライトを出しているアイテムと、その現れ具合（0〜1）。消えかけのものも含む
    lights: Vec<(usize, f32)>,
    /// 一番はっきり出ているハイライトのアイテムと、その範囲（スクリーン座標）
    light_rect: Option<(usize, RectF)>,
    /// 押しているアイテム（ハイライトの濃さに使う）
    light_press: Option<usize>,
    shown: bool,
    reveal: f32,
    leave_at: Option<Instant>,
    edge_at: Option<Instant>,
    press: Option<Press>,
    drag: Option<usize>,
    /// 外からドラッグしているアイテムを入れる位置に置いた、空きの台の番号（保存しない）
    drop_gap: Option<usize>,
    /// 並べ替えのアニメーション：背景の両端の、計算上の位置との差（u の px）
    bar_slide: (f32, f32),
    visible: bool,
    fast: bool,
    /// 今のタイマーの間隔
    timer_ms: u32,
    /// 起動中のアプリの検出で、プロセスごとに調べた結果
    proc_cache: running::ProcCache,
    /// どのプロセスに問い合わせるか（アイテムか設定が変わったら作り直す）
    scan_policy: running::ScanPolicy,
    dirty: bool,
    /// 何もしなくなった時刻と、そのあと描画の作業領域を手放したか
    idle_since: Option<Instant>,
    trimmed: bool,
    was_hovering: bool,
    icon_rects: Vec<RectF>,
    cursor: (i32, i32),
    /// 検証用（`--preview <番号>`）
    preview: Option<usize>,
    /// 検証用（`--sweep`）: カーソルがドックの上を往復しているものとして動かし、コマの間隔をログに書く
    sweep: Option<Sweep>,
    /// 図形の背景を描いた画像（図形・大きさ・倍率・描画の世代が同じなら使い回す）
    bg_cache: Option<BgCache>,
    themes_dir: PathBuf,
    pub theme: Theme,
    /// テーマエディタで編集中のテーマ（保存前のプレビュー）
    preview_theme: Option<Theme>,
    /// `theme` を読んだ theme.ini と、そのときのファイルの状態（同じなら読み直さない）
    theme_src: Option<(PathBuf, icons::Stamp)>,
    skin_src: Option<(PathBuf, IconImage)>,
    skin: Option<theme::Slices>,
    skin_key: Option<(PathBuf, [i32; 4])>,
    /// 背景の画像を読んだときの、ファイルの状態（同じ名前で上書きされたかを見る）
    skin_stamp: icons::Stamp,
    skin_bmps: Vec<Option<ID2D1Bitmap>>,
    skin_gen: u64,
    /// 開いたフォルダの背景などに使う、テーマの画像（読んだものを覚えておく）
    file_cache: Vec<(PathBuf, icons::Stamp, IconImage)>,
    hide_extent: f32,
    /// フォルダのアイコンを作ったときの台の設定（変わったら作り直す）
    folder_key: String,
    /// 押したときにフォルダを閉じた（同じフォルダのクリックでは開き直さない）
    suppress_open: Option<usize>,
    /// ドラッグ中に重ねようとしているアイテムと、重ね始めた時刻
    merge: Option<(usize, Instant)>,
    /// 重ねて十分に止めた（離すとフォルダに入る）
    merge_armed: bool,
}

/// 端からのオフセットの最大値（論理 px）。背景の外側が、モニターの中央に届くところまで。
pub fn max_offset(cfg: &Config, mon: &system::Monitor) -> i32 {
    let (m, r) = (mon.rect, base_rect(cfg, mon));
    let d = match cfg.side {
        Side::Top => (m.top + m.bottom) / 2 - r.top,
        Side::Bottom => r.bottom - (m.top + m.bottom) / 2,
        Side::Left => (m.left + m.right) / 2 - r.left,
        Side::Right => r.right - (m.left + m.right) / 2,
    };
    ((d as f32 / mon.scale()) as i32).max(0)
}

/// オフセットの基準になる矩形。
fn base_rect(cfg: &Config, mon: &system::Monitor) -> RECT {
    match cfg.edge_base {
        crate::config::EdgeBase::Screen => mon.rect,
        crate::config::EdgeBase::WorkArea => mon.work,
    }
}

fn make_geometry(cfg: &Config, mon: &system::Monitor, th: &Theme) -> Geometry {
    let s = mon.scale();
    let r = base_rect(cfg, mon);
    let px = |v: i32| (v as f32 * s).round();
    Geometry {
        side: cfg.side,
        base: RectF::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32),
        icon: px(cfg.icon_size),
        zoom: px(th.icon.zoom_px(cfg.icon_size)),
        zoom_width: th.icon.zoom_width as f32,
        zoom_style: th.icon.zoom_style,
        spacing: px(cfg.spacing),
        sep_w: px(th.sep.slot_width()),
        pad_edge: px(th.pad_edge),
        pad_inner: px(th.pad_inner),
        pad_ends: px(th.pad_ends),
        bg_offset: px(th.bg_offset),
        offset: px(cfg.edge_offset.min(max_offset(cfg, mon))),
        centering: cfg.centering as f32 / 100.0,
    }
}

/// 背景の箱（辺座標）について、ローカル座標（幅 w、高さ h。y = 0 が内側、y = h が縁側）
/// からスクリーン座標への変換を作る。`rotate` が false なら画面の向きのまま使う。
fn local_matrix(g: &Geometry, u0: f32, u1: f32, v0: f32, v1: f32, rotate: bool) -> (Matrix3x2, f32, f32) {
    let (w, h) = (u1 - u0, v1 - v0);
    let b = &g.base;
    let m = |m11, m12, m21, m22, m31, m32| Matrix3x2 { M11: m11, M12: m12, M21: m21, M22: m22, M31: m31, M32: m32 };
    if !rotate {
        let r = g.to_screen(u0, u1, v0, v1);
        return (Matrix3x2::translation(r.l, r.t), r.w(), r.h());
    }
    let mat = match g.side {
        Side::Bottom => m(1.0, 0.0, 0.0, 1.0, u0, b.b - v1),
        Side::Top => m(1.0, 0.0, 0.0, -1.0, u0, b.t + v1),
        Side::Left => m(0.0, 1.0, -1.0, 0.0, b.l + v1, u0),
        Side::Right => m(0.0, -1.0, 1.0, 0.0, b.r - v1, u0 + w),
    };
    (mat, w, h)
}

/// テーマエディタの見本の、通常の大きさのアイコンの中心の高さとフォルダのアイコンの上端の外側（見本の画像の座標）
type SampleAnchor = ((f32, f32), (f32, f32));

/// 図形の背景の画像。ズームの間も背景の大きさは変わらないので、毎コマ影や縁を描き直さずに済む。
struct BgCache {
    shape: theme::Shape,
    /// (幅, 高さ, 倍率) のビット列
    key: (u32, u32, u32),
    gen: u64,
    pad: f32,
    size: (u32, u32),
    bmp: ID2D1Bitmap,
}

/// 色と形のテーマを、ローカル座標の (0, 0)-(w, h) に描く。
fn draw_shape(r: &Renderer, sh: &theme::Shape, w: f32, h: f32, s: f32) {
    let rect = RectF::new(0.0, 0.0, w, h);
    let radius = (sh.radius as f32 * s).min(w / 2.0).min(h / 2.0).max(0.0);
    if sh.shadow && sh.shadow_op > 0 && sh.shadow_size > 0 {
        // 少しずつ大きい角丸を薄く重ねて、ぼかした影に見せる
        let n = 10;
        let a = (sh.shadow_op as f32 / 100.0 * 1.6 / n as f32).min(1.0);
        r.round_shadow(&rect, radius, (sh.shadow_color, a), sh.shadow_size as f32 * s, n);
    }
    let a1 = sh.fill_op as f32 / 100.0;
    if sh.gradient {
        let a2 = sh.fill2_op as f32 / 100.0;
        let (p0, p1) = match sh.grad_dir {
            theme::GradDir::EdgeToInner => ((0.0, h), (0.0, 0.0)),
            theme::GradDir::EndToEnd => ((0.0, 0.0), (w, 0.0)),
        };
        r.fill_round_linear(&rect, radius, p0, sh.fill, a1, p1, sh.fill2, a2);
    } else if a1 > 0.0 {
        r.fill_round(&rect, radius, sh.fill, a1);
    }
    let bw = if sh.border_op > 0 { sh.border_w as f32 * s } else { 0.0 };
    if sh.gloss && sh.gloss_op > 0 {
        // 内側の半分に、内側の縁から消えていく光沢と、細いハイライトの線
        let ga = sh.gloss_op as f32 / 100.0;
        let band = RectF::new(bw, bw, w - bw, bw + (h - 2.0 * bw) * 0.5);
        if !band.is_empty() {
            r.fill_round_linear(&band, (radius - bw).max(0.0), (0.0, band.t), sh.gloss_color, ga * 0.6, (0.0, band.b), sh.gloss_color, 0.0);
        }
        let lw = s.max(1.0);
        // 角丸の分だけ両端を空ける（角丸が無ければ端まで引く）
        let inset = radius.max(bw);
        if sh.gloss_line && w - 2.0 * inset > 0.0 {
            r.draw_line((inset, bw + lw / 2.0), (w - inset, bw + lw / 2.0), sh.gloss_color, ga, lw);
        }
    }
    if bw > 0.0 {
        r.stroke_round(&rect, radius, sh.border, sh.border_op as f32 / 100.0, bw);
    }
}

/// `top` を `base` に重ねる。それぞれの点 `pt`・`pb` が同じ場所に来るように置き、その点の位置も返す。
fn overlay(base: &IconImage, pb: (f32, f32), top: &IconImage, pt: (f32, f32)) -> (IconImage, (f32, f32)) {
    let (dx, dy) = ((pb.0 - pt.0).round() as i32, (pb.1 - pt.1).round() as i32);
    let (x0, y0) = (dx.min(0), dy.min(0));
    let w = (base.w as i32).max(dx + top.w as i32) - x0;
    let h = (base.h as i32).max(dy + top.h as i32) - y0;
    let mut data = vec![0u8; (w * h * 4) as usize];
    for (img, ox, oy) in [(base, -x0, -y0), (top, dx - x0, dy - y0)] {
        for y in 0..img.h as usize {
            let src = &img.data[y * img.w as usize * 4..(y + 1) * img.w as usize * 4];
            let at = ((y as i32 + oy) * w + ox) as usize * 4;
            for (d, s) in data[at..at + src.len()].as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
                // 乗算済みアルファの重ね合わせ
                let k = 255 - s[3] as u32;
                for c in 0..4 {
                    d[c] = (s[c] as u32 + (d[c] as u32 * k + 127) / 255).min(255) as u8;
                }
            }
        }
    }
    (IconImage { w: w as u32, h: h as u32, data }, (pb.0 - x0 as f32, pb.1 - y0 as f32))
}

/// テーマエディタのプレビューで開いて見せるフォルダ（中身のある最初のフォルダ）。
/// ドックの見本で置く位置と、開いたフォルダの中身の両方で、これを使う。
fn sample_folder_index(items: &[Item]) -> Option<usize> {
    items.iter().position(|it| it.folder && !it.children.is_empty())
}

/// 中身のあるフォルダが無いときに、見本のフォルダの中身にするアイテム（区切りとフォルダを除く先頭の 4 個）。
fn sample_folder_children(items: &[Item]) -> Vec<usize> {
    items.iter().enumerate().filter(|(_, it)| !it.separator && !it.folder).map(|(i, _)| i).take(4).collect()
}

/// プレビューに並べるものと、開いて見せるフォルダの位置（返す並びの番号）。
/// 先頭の 4 個を使い、見せるフォルダと区切りが無ければ見本を足す。
/// 見本のフォルダは `Slot(items.len())`（描く間だけスロットの末尾に足す）。
fn sample_items(items: &[Item]) -> (Vec<SampleItem>, usize) {
    let n = items.len().min(4);
    let mut v: Vec<SampleItem> = (0..n).map(|i| if items[i].separator { SampleItem::Sep } else { SampleItem::Slot(i) }).collect();
    while v.iter().filter(|e| !matches!(e, SampleItem::Sep)).count() < 3 {
        v.push(SampleItem::Blank);
    }
    let folder = match sample_folder_index(items) {
        // 先頭の 4 個の中にあれば、その場所（v の番号はアイテムの番号と同じ）
        Some(i) if i < n => i,
        // 5 個目以降にあればそれを、無ければ見本のフォルダを出す
        other => {
            let at = v.len().min(3);
            v.insert(at, SampleItem::Slot(other.unwrap_or(items.len())));
            at
        }
    };
    if !v.iter().any(|e| matches!(e, SampleItem::Sep)) {
        v.insert(folder + 1, SampleItem::Sep);
    }
    if let SampleItem::Slot(i) = v[folder] {
        v.push(SampleItem::Twin(i));
    }
    (v, folder)
}

fn rect_f(r: &RECT) -> RectF {
    RectF::new(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)
}

impl Dock {
    fn new(hwnd: HWND, cfg: Config, cfg_path: PathBuf) -> windows::core::Result<Dock> {
        let wic: IWICImagingFactory = unsafe { CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)? };
        let mon = system::pick_monitor(cfg.monitor as usize);
        let themes_dir = cfg_path.parent().map(|p| p.join("themes")).unwrap_or_else(|| PathBuf::from("themes"));
        theme::ensure(&themes_dir, &cfg.theme);
        let theme = theme::load(&themes_dir, &cfg.theme);
        let geo = make_geometry(&cfg, &mon, &theme);
        // 自動で隠す設定でも、起動直後はいったん表示してから隠す
        let shown = true;
        Ok(Dock {
            hwnd,
            cfg,
            cfg_path,
            mon,
            geo,
            renderer: Renderer::new()?,
            wic,
            slots: Vec::new(),
            icon_px: 0,
            icons_late: false,
            theme_icons_key: None,
            sample_folder: None,
            empty_plate: None,
            eject: None,
            last_tick: Instant::now(),
            ini_block: RefCell::new(None),
            ini_last: RefCell::new(String::new()),
            ini_stamp: Cell::new(None),
            ini_warn: RefCell::new(None),
            moved_at: Instant::now(),
            targets: Vec::new(),
            targets_key: String::new(),
            running: Vec::new(),
            last_scan: None,
            user_hidden: false,
            full_hidden: false,
            front: running::FrontWatch::default(),
            full_timer: false,
            tray: false,
            hotkey_applied: None,
            hotkey_ok: false,
            hotkey_retry: None,
            hotkey_paused: false,
            recycle_full: None,
            last_recycle: None,
            zoom_t: 0.0,
            focus_u: 0.0,
            hover_idx: None,
            lights: Vec::new(),
            light_rect: None,
            light_press: None,
            shown,
            reveal: if shown { 1.0 } else { 0.0 },
            leave_at: None,
            edge_at: None,
            press: None,
            drag: None,
            drop_gap: None,
            bar_slide: (0.0, 0.0),
            visible: false,
            fast: false,
            timer_ms: 0,
            proc_cache: running::ProcCache::new(),
            scan_policy: running::ScanPolicy::default(),
            dirty: true,
            idle_since: None,
            trimmed: false,
            was_hovering: false,
            icon_rects: Vec::new(),
            cursor: (0, 0),
            preview: crate::debug::flags().preview,
            bg_cache: None,
            sweep: crate::debug::flags().sweep.then(|| {
                let t = Instant::now();
                Sweep { start: t, last: t, since: t, gaps: Vec::new(), work: Vec::new() }
            }),
            themes_dir,
            theme,
            preview_theme: None,
            theme_src: None,
            skin_src: None,
            skin: None,
            skin_key: None,
            skin_stamp: None,
            skin_bmps: Vec::new(),
            skin_gen: 0,
            file_cache: Vec::new(),
            hide_extent: 0.0,
            folder_key: String::new(),
            suppress_open: None,
            merge: None,
            merge_armed: false,
        })
    }

    /// アイテムごとの種類（区切りか、切り取って細くしたアイコンか）。
    fn kinds(&self) -> Vec<Kind> {
        (0..self.cfg.items.len()).map(|i| self.kind(i, self.geo.side.horizontal())).collect()
    }

    /// `i` 番目のアイテムの種類。`horizontal` は、ドックが横に並ぶか。
    fn kind(&self, i: usize, horizontal: bool) -> Kind {
        if self.cfg.items.get(i).is_some_and(|it| it.separator) {
            return Kind::Sep;
        }
        self.slots.get(i).map_or(Kind::FULL, |s| Kind::icon(s.shape, horizontal))
    }

    pub fn themes_dir(&self) -> PathBuf {
        self.themes_dir.clone()
    }

    /// テーマエディタで編集中のテーマを表示する（None で保存済みのテーマに戻す）。
    pub fn set_preview_theme(&mut self, t: Option<Theme>) {
        self.preview_theme = t;
        self.apply_config();
    }

    /// 読んである画像のうち、ファイルが書き換えられたものを捨てる。捨てたものがあれば true。
    fn drop_stale_images(&mut self) -> bool {
        let skin = self.skin_key.as_ref().is_some_and(|(p, _)| icons::stamp(p) != self.skin_stamp);
        if skin {
            self.skin_key = None;
            self.skin_src = None;
        }
        let n = self.file_cache.len();
        self.file_cache.retain(|(p, st, _)| icons::stamp(p) == *st);
        let files = self.file_cache.len() != n;
        if files {
            // 開いている間のアイコンの画像が変わったかもしれないので、作り直す
            self.empty_plate = None;
        }
        skin || files
    }

    /// テーマの画像が同じ名前で上書きされていれば、読み直して表示する。
    pub fn refresh_theme_images(&mut self) -> bool {
        let changed = self.drop_stale_images();
        if changed {
            self.apply_config();
        }
        changed
    }

    /// テーマの画像を、書き換えられたかどうかを見ずに読み直して表示する。
    pub fn reload_theme_images(&mut self) {
        (self.skin_key, self.skin_src, self.empty_plate) = (None, None, None);
        self.theme_src = None;
        self.file_cache.clear();
        self.apply_config();
    }

    /// 選んでいるテーマのフォルダが消された・戻されたときに、表示を合わせる。
    pub fn check_theme(&mut self) {
        let there = theme::exists(&self.themes_dir, &self.cfg.theme);
        let made = theme::ensure(&self.themes_dir, &self.cfg.theme);
        if self.preview_theme.is_none() && (made || there != (self.theme.name == self.cfg.theme)) {
            self.apply_config();
        }
    }

    /// テーマを反映する。画像テーマは、画像か分割位置が変わったときだけ読み直す。
    fn load_theme(&mut self) {
        theme::ensure(&self.themes_dir, &self.cfg.theme);
        let old = self.theme.name.clone();
        let ini = self.themes_dir.join(self.cfg.theme.trim()).join("theme.ini");
        let src = Some((ini.clone(), icons::stamp(&ini))).filter(|(_, s)| s.is_some());
        if let Some(t) = &self.preview_theme {
            self.theme = t.clone();
            self.theme_src = None;
        } else if src.is_none() || self.theme_src != src {
            self.theme = theme::load(&self.themes_dir, &self.cfg.theme);
            self.theme_src = src;
        }
        if old != self.theme.name {
            self.drop_stale_images();
        }
        if self.theme.kind != theme::Kind::Image {
            return;
        }
        let Some(path) = self.theme.image_path(&self.themes_dir) else {
            self.skin = None;
            self.skin_key = None;
            return;
        };
        let key = (path.clone(), self.theme.image.slice);
        if self.skin_key.as_ref() == Some(&key) {
            return;
        }
        // 画像が同じなら読み直さず、分割だけやり直す
        if self.skin_src.as_ref().map(|(p, _)| p != &path).unwrap_or(true) {
            self.skin_stamp = icons::stamp(&path);
            self.skin_src = icons::decode_file(&self.wic, &path.to_string_lossy()).map(|img| (path.clone(), img));
            if self.skin_src.is_none() {
                crate::log!("テーマの画像を読めません: {}", path.display());
            }
        }
        self.skin = self.skin_src.as_ref().map(|(_, img)| theme::cut(img, self.theme.image.slice));
        self.skin_key = Some(key);
        self.skin_bmps.clear();
    }

    /// 背景が箱の外へはみ出す量（影や画像の外側部分）。
    fn theme_extra(&self) -> f32 {
        let s = self.mon.scale();
        match self.theme.kind {
            theme::Kind::Shape if self.theme.shape.shadow => self.theme.shape.shadow_size as f32 * s + 1.0,
            theme::Kind::Shape => 1.0,
            theme::Kind::Image => {
                let im = &self.theme.image;
                let t = self.geo.thickness();
                let size = self.skin.as_ref().map_or((0, 0), |sl| sl.size);
                let k = im.px_scale(size, (t, t), !im.rotate && !self.geo.side.horizontal(), s);
                im.outside.iter().copied().max().unwrap_or(0) as f32 * k + 1.0
            }
        }
    }

    /// 保存する中身（ドロップを待つ間の空きの台は除く）。
    fn ini_text(&self) -> String {
        match self.drop_gap.filter(|g| *g < self.cfg.items.len()) {
            Some(g) => {
                let mut c = self.cfg.clone();
                c.items.remove(g);
                c.to_ini()
            }
            None => self.cfg.to_ini(),
        }
    }

    /// 設定を読んだ直後に呼ぶ。いまの中身とファイルの状態を覚え、上書きの止めを解く。
    fn mark_loaded(&self) {
        *self.ini_last.borrow_mut() = self.ini_text();
        self.ini_stamp.set(file_stamp(&self.cfg_path));
        *self.ini_block.borrow_mut() = None;
    }

    /// 設定ファイルを上書きしない状態にして、知らせる。
    fn block_ini(&self, reason: &str, message: String) {
        crate::log!("設定ファイルを上書きしません: {reason}");
        *self.ini_block.borrow_mut() = Some(reason.to_string());
        self.warn(message);
    }

    /// あとでダイアログを出して知らせる。まだ出していない知らせがあれば、続けて書く。
    fn warn(&self, message: String) {
        let mut w = self.ini_warn.borrow_mut();
        *w = Some(match w.take() {
            Some(old) => format!("{old}\n\n{message}"),
            None => message,
        });
        unsafe {
            let _ = PostMessageW(self.hwnd, WM_APP_INI_WARN, WPARAM(0), LPARAM(0));
        }
    }

    /// 少し待ってから保存する（スライダーを動かしている間は、止まってから 1 回だけ）。
    pub fn save_soon(&self) {
        unsafe { SetTimer(self.hwnd, SAVE_TIMER_ID, SAVE_MS, None) };
    }

    /// 設定を保存する。中身が変わっていなければ書かない。
    /// 読めなかったとき、ほかで書き換えられたときは上書きしない（「設定を再読み込み」で解ける）。
    pub fn save(&self) {
        if let Some(r) = self.ini_block.borrow().as_ref() {
            crate::log!("設定を保存しません（{r}）");
            return;
        }
        let text = self.ini_text();
        if *self.ini_last.borrow() == text {
            return;
        }
        let now = file_stamp(&self.cfg_path);
        if now.is_some() && now != self.ini_stamp.get() {
            self.block_ini(
                "設定ファイルがほかのアプリで変更されました",
                format!(
                    "設定ファイルがほかのアプリで変更されたため、保存を止めました。\n\n右クリックメニューの「ドックの設定」→「設定を再読み込み」で再開できます。まだ保存していない変更は失われます。\n\n{}",
                    self.cfg_path.display()
                ),
            );
            return;
        }
        let tmp = self.cfg_path.with_extension("ini.tmp");
        let r = crate::datadir::write_through(&tmp, text.as_bytes()).and_then(|_| std::fs::rename(&tmp, &self.cfg_path));
        match r {
            Ok(()) => {
                *self.ini_last.borrow_mut() = text;
                self.ini_stamp.set(file_stamp(&self.cfg_path));
            }
            Err(e) => crate::log!("設定を保存できません: {e}"),
        }
    }

    /// フォルダの表示形式（本体の設定。「テーマに従う」ならテーマの標準スタイル）。
    pub fn folder_view(&self) -> FolderView {
        self.cfg.folder_view.unwrap_or(self.theme.standard.view)
    }

    /// ラベルを表示するか（本体の設定。「テーマに従う」ならテーマの標準スタイル）。
    pub fn labels_on(&self) -> bool {
        self.cfg.show_labels.unwrap_or(self.theme.standard.labels)
    }

    /// カーソルを合わせたアイコンをズームするか。
    pub fn zoom_on(&self) -> bool {
        self.cfg.zoom.unwrap_or(self.theme.standard.zoom)
    }

    /// カーソルを合わせたアイコンにハイライトを付けるか。
    pub fn highlight_on(&self) -> bool {
        self.cfg.highlight.unwrap_or(self.theme.standard.highlight)
    }

    /// 起動中のアプリケーションのインジケータを表示するか。
    pub fn running_on(&self) -> bool {
        self.cfg.show_running.unwrap_or(self.theme.standard.indicator)
    }

    /// パネルの画面全体の背景の上にドックを出すか。
    pub fn dock_above(&self) -> bool {
        self.cfg.panel_dock_above.unwrap_or(self.theme.standard.dock_above)
    }

    pub fn config_path(&self) -> PathBuf {
        self.cfg_path.clone()
    }

    /// 設定を反映する（モニター、DPI、アイコンサイズ、重なり順）。
    pub fn apply_config(&mut self) {
        self.cfg.clamp();
        crate::ui::set_mode(self.cfg.ui_theme);
        frame::set_limit(self.cfg.frame_limit);
        if self.hotkey_applied.as_deref() != Some(self.cfg.hotkey.as_str()) {
            self.hotkey_applied = Some(self.cfg.hotkey.clone());
            self.register_hotkey(true);
        }
        let mon = system::pick_monitor(self.cfg.monitor as usize);
        let (size, dpi) = ((self.geo.icon, self.geo.zoom), self.mon.dpi);
        if (mon.rect, mon.dpi) != (self.mon.rect, self.mon.dpi) {
            // 開いたフォルダと背景は前の画面の位置と大きさのままなので、閉じる
            folder::close_now();
        }
        self.mon = mon;
        self.load_theme();
        self.geo = make_geometry(&self.cfg, &self.mon, &self.theme);
        let base = self.geo.compute(&self.kinds(), None, 0.0);
        self.hide_extent = base.far_v().max(0.0) + self.theme_extra() + 2.0;
        let lb = &self.theme.label;
        self.renderer.set_label_font(&lb.font, lb.weight, lb.size as f32 * self.mon.scale());
        // アイコンは最大表示サイズで持つ。小さくなりすぎたときだけ読み直す。
        let need = self.icon_need();
        let icons_key = Some((self.theme.name.clone(), self.theme.icons.clone()));
        let same = self.icon_px > 0 && self.slots.len() == self.cfg.items.len() && self.theme_icons_key == icons_key && self.mon.dpi == dpi;
        if same && (self.geo.icon, self.geo.zoom) != size {
            // 大きさだけが変わった（スライダーなど）。止まるまでは今の画像を伸縮して見せる
            self.icons_late = unsafe { SetTimer(self.hwnd, ICONS_TIMER_ID, ICONS_MS, None) } != 0;
        }
        if !same {
            self.theme_icons_key = icons_key;
            self.icon_px = 0;
        }
        if !(same && self.icons_late) {
            self.fit_icons(need);
        }
        if !self.cfg.auto_hide {
            self.shown = true;
        }
        self.apply_tray();
        self.watch_fullscreen();
        self.apply_zorder();
        self.dirty = true;
        self.render();
        self.set_fast(true);
    }

    /// アイコンの画像に要る大きさ（最大表示サイズ）。
    fn icon_need(&self) -> u32 {
        self.geo.zoom.max(self.geo.icon).ceil() as u32
    }

    /// アイコンの画像を、要る大きさ `need` に合わせて作り直す（足りていれば何もしない）。
    fn fit_icons(&mut self, need: u32) {
        self.icons_late = false;
        if need > self.icon_px || need * 2 < self.icon_px || self.icon_px == 0 {
            self.icon_px = need;
            self.reload_icons();
        }
        if self.folder_key != self.folder_key_now() {
            self.recompose_folders();
        }
    }

    fn reload_icons(&mut self) {
        let px = self.icon_px;
        let items = self.cfg.items.clone();
        let mut slots = Vec::with_capacity(items.len());
        for it in &items {
            if it.separator {
                slots.push(IconSlot::new(None));
            } else if it.folder {
                let kids: Vec<Option<IconImage>> = it.children.iter().map(|c| self.load_icon_px(c, px)).collect();
                let img = self.compose_folder(&kids);
                let mut s = IconSlot::new(img);
                s.kids = kids;
                slots.push(s);
            } else {
                slots.push(self.icon_slot(it));
            }
        }
        self.slots = slots;
        self.sample_folder = None;
        self.folder_key = self.folder_key_now();
    }

    fn apply_zorder(&self) {
        unsafe {
            let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE;
            // パネルの画面全体の背景を出している間は、背景より上（開いたフォルダのすぐ下）に置く。
            // 「ドックを背景の上に出す」がオフなら、背景のすぐ下に置く（最前面の設定でも背景より上へ出ない）
            if let Some((popup, backdrop, above)) = folder::covering() {
                if above {
                    let _ = SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags);
                    if let Some(popup) = popup {
                        let _ = SetWindowPos(popup, HWND_TOPMOST, 0, 0, 0, 0, flags);
                    }
                } else {
                    let _ = SetWindowPos(self.hwnd, backdrop, 0, 0, 0, 0, flags);
                }
                return;
            }
            let _ = match self.cfg.layering {
                Layering::TopMost => SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, flags),
                Layering::Normal => SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags),
                Layering::Bottom => {
                    let _ = SetWindowPos(self.hwnd, HWND_NOTOPMOST, 0, 0, 0, 0, flags);
                    SetWindowPos(self.hwnd, HWND_BOTTOM, 0, 0, 0, 0, flags)
                }
            };
        }
    }

    /// 「タスクトレイにアイコンを表示」の設定に合わせて、アイコンを出す／消す。
    fn apply_tray(&mut self) {
        if self.cfg.tray_icon == self.tray {
            return;
        }
        if self.cfg.tray_icon {
            // 出せなければ、タスクバーができたとき（TaskbarCreated）に出し直す
            self.tray = crate::tray::add(self.hwnd, WM_APP_TRAY);
            if !self.tray {
                crate::log!("タスクトレイにアイコンを出せません（タスクバーができたら出し直す）");
            }
        } else {
            crate::tray::remove(self.hwnd);
            self.tray = false;
        }
    }

    /// 「全画面の間隠す」の設定に合わせて、確かめるタイマーをかける／外す。
    fn watch_fullscreen(&mut self) {
        let on = self.cfg.hide_fullscreen;
        if on != self.full_timer {
            self.full_timer = on;
            unsafe {
                if on {
                    let _ = SetTimer(self.hwnd, FULL_TIMER_ID, FULL_MS, None);
                } else {
                    let _ = KillTimer(self.hwnd, FULL_TIMER_ID);
                }
            }
        }
        self.check_fullscreen();
    }

    /// 全画面のアプリが前面にあるかを確かめ、隠す／戻す。隠しているなら true。
    fn check_fullscreen(&mut self) -> bool {
        // メニューやドラッグの途中では隠さない（終わったあとの確認で隠す）
        if !self.full_hidden && (self.menu_open() || self.drag.is_some()) {
            return false;
        }
        let hide = self.cfg.hide_fullscreen && self.front.should_hide(&self.mon.rect, &self.cfg.hide_apps);
        if hide != self.full_hidden {
            crate::log!("全画面の間隠す: {}", if hide { "隠して止める" } else { "戻す" });
            if hide {
                self.sleep_fullscreen();
            } else {
                self.wake_fullscreen();
            }
        }
        hide
    }

    /// 隠して、カーソルの監視・起動中のアプリの確認・描画を止める。
    fn sleep_fullscreen(&mut self) {
        folder::close_now();
        self.cancel_press();
        self.zoom_t = 0.0;
        self.hover_idx = None;
        self.was_hovering = false;
        self.lights.clear();
        self.edge_at = None;
        self.leave_at = None;
        self.fast = false;
        self.full_hidden = true;
        frame::run(self.hwnd, WM_APP_FRAME, false);
        unsafe {
            let _ = KillTimer(self.hwnd, TIMER_ID);
        }
        self.timer_ms = 0;
        self.hide_window();
        self.trim();
    }

    /// 元に戻す。起動中のアプリは、次の `tick` で 1 回調べ直す。
    fn wake_fullscreen(&mut self) {
        self.full_hidden = false;
        SCAN_PENDING.store(false, std::sync::atomic::Ordering::Relaxed);
        self.last_scan = None;
        self.shown = !self.cfg.auto_hide;
        self.reveal = if self.shown { 1.0 } else { 0.0 };
        self.apply_zorder();
        self.dirty = true;
        self.render();
        self.set_fast(true);
    }

    /// 開いたフォルダのページを滑らせる間、画面の更新ごとのコマを始める（止めるのは tick）。
    pub fn wake_frames(&mut self) {
        self.set_fast(true);
    }

    /// 動いている間は画面の更新に合わせて進める。何もしていないときはタイマーを長くして CPU を使わない。
    fn set_fast(&mut self, fast: bool) {
        if self.full_hidden {
            return;
        }
        if fast && !self.fast {
            // 休んでいた時間の分だけアニメーションが飛ばないように、ここから数え始める
            self.last_tick = Instant::now();
            self.moved_at = self.last_tick;
        }
        self.fast = fast;
        frame::run(self.hwnd, WM_APP_FRAME, fast);
        let ms = if fast {
            IDLE_MS // 念のため。ふだんは WM_APP_FRAME で進める
        } else if self.cfg.auto_hide && !self.shown {
            HIDDEN_MS
        } else if self.can_sleep() {
            if self.hotkey_retry.is_some() { SLEEP_RETRY_MS } else { SLEEP_MS }
        } else {
            IDLE_MS
        };
        self.set_timer(ms);
    }

    /// カーソルが乗ったまま止まっている、または画面の端で表示を待っている間。
    fn set_resting(&mut self) {
        self.fast = false;
        frame::run(self.hwnd, WM_APP_FRAME, false);
        self.set_timer(FAST_MS);
    }

    /// ドックの右クリックメニュー（タスクトレイのものも）を開いているか
    fn menu_open(&self) -> bool {
        crate::menu::open_for(self.hwnd)
    }

    /// カーソルが乗ったことを WM_MOUSEMOVE だけで知ることができ、ほかに待つものも無いか。
    /// 透明な所や、ほかのウィンドウの下では WM_MOUSEMOVE が来ないので、
    /// カーソルを見る範囲と、見えている背景が一致するときだけ止める。
    fn can_sleep(&self) -> bool {
        let sh = &self.theme.shape;
        let solid = self.theme.kind == theme::Kind::Shape && sh.fill_op > 0 && (!sh.gradient || sh.fill2_op > 0);
        solid
            && self.theme.bg_offset == 0
            && self.theme.pad_inner >= 0
            && self.cfg.edge_offset <= 0
            && self.cfg.layering == Layering::TopMost
            && !self.cfg.auto_hide
            && self.trimmed
            && !self.menu_open()
            && self.preview.is_none()
            && folder::open_index().is_none()
    }

    /// 止めている間に描き直しが必要になったら、監視の間隔に戻す。
    fn wake_if_asleep(&mut self) {
        if self.timer_ms > IDLE_MS && !self.full_hidden {
            self.set_timer(IDLE_MS);
        }
    }

    /// 描画の作業領域と、そこに作ったビットマップを手放す。
    fn trim(&mut self) {
        // 1 つでも残すと、Direct2D の作業領域（数 MB）全体が解放されない
        let spare = [&mut self.empty_plate, &mut self.sample_folder].into_iter().flatten().map(|(_, s)| s);
        for s in self.slots.iter_mut().chain(spare) {
            s.bmp = None;
            s.small_bmp = None;
            s.shadow_bmp = None;
        }
        self.skin_bmps.clear();
        self.bg_cache = None;
        self.renderer.release();
        self.trimmed = true;
        if crate::debug::flags().mem_report {
            self.log_memory("待機（手放した後）");
        }
    }

    /// 検証用（`--mem-report`）: 手元に持っている画像の量をログに書く。
    /// CPU 側の画像（IconImage）と、Direct2D のビットマップ・描画先の DIB を分けて数える。
    fn log_memory(&self, tag: &str) {
        let b = |i: &Option<IconImage>| i.as_ref().map_or(0, |x| x.data.len());
        let (mut img, mut small, mut shadow, mut kids, mut n_kids) = (0, 0, 0, 0, 0);
        let mut sizes = std::collections::BTreeMap::<u32, usize>::new();
        for s in &self.slots {
            img += b(&s.img);
            small += b(&s.small_img);
            shadow += b(&s.shadow_img);
            if let Some(i) = &s.img {
                *sizes.entry(i.w).or_default() += 1;
            }
            for k in &s.kids {
                kids += b(k);
                n_kids += 1;
            }
        }
        let files: usize = self.file_cache.iter().map(|(_, _, i)| i.data.len()).sum();
        let skin = self.skin_src.as_ref().map_or(0, |(_, i)| i.data.len());
        // Direct2D のビットマップ
        let d = |b: &Option<ID2D1Bitmap>| b.as_ref().map_or(0, crate::render::bitmap_bytes);
        let (mut g_img, mut g_small, mut g_shadow) = (0, 0, 0);
        for s in &self.slots {
            g_img += d(&s.bmp);
            g_small += d(&s.small_bmp);
            g_shadow += d(&s.shadow_bmp);
        }
        let g_skin: usize = self.skin_bmps.iter().map(d).sum();
        let g_bg = self.bg_cache.as_ref().map_or(0, |c| crate::render::bitmap_bytes(&c.bmp));
        let (dib, label) = self.renderer.mem_bytes();
        let mb = |x: usize| x as f64 / 1048576.0;
        crate::log!(
            "mem[{tag}]: CPU: アイコン {} 個 {:.2}MB（大きさ {:?}）、縮小 {:.2}MB、影 {:.2}MB、フォルダの中身 {} 個 {:.2}MB、ファイルのキャッシュ {:.2}MB、背景の画像 {:.2}MB ／ D2D: アイコン {:.2}MB、縮小 {:.2}MB、影 {:.2}MB、背景の部品 {:.2}MB、背景の使い回し {:.2}MB、ラベル {:.2}MB、描画先 DIB {:.2}MB",
            self.slots.len(), mb(img), sizes, mb(small), mb(shadow), n_kids, mb(kids), mb(files), mb(skin),
            mb(g_img), mb(g_small), mb(g_shadow), mb(g_skin), mb(g_bg), mb(label), mb(dib)
        );
    }

    fn set_timer(&mut self, ms: u32) {
        if self.timer_ms != ms {
            // 失敗したら覚えない（次に呼ばれたとき、もう一度かける）
            if unsafe { SetTimer(self.hwnd, TIMER_ID, ms, None) } != 0 {
                self.timer_ms = ms;
            } else {
                crate::log!("タイマーをかけられません（{ms}ms）");
            }
        }
    }

    /// 表示上の配置（並べ替えのアニメーションの途中なら、その位置）。
    fn layout(&self) -> Layout {
        let mut lay = self.layout_raw();
        for (sl, s) in lay.slots.iter_mut().zip(&self.slots) {
            sl.u0 += s.slide;
        }
        lay.bar_u0 += self.bar_slide.0;
        lay.bar_u1 += self.bar_slide.1;
        lay
    }

    /// 計算上の配置（アニメーションを含めない）。
    fn layout_raw(&self) -> Layout {
        let focus = if self.zoom_t > 0.0 { Some(self.focus_u) } else { None };
        self.geo.compute(&self.kinds(), focus, motion::ease_in_out(self.zoom_t))
    }

    /// アイテムを入れ替える・足す・消す処理を包み、ほかのアイコンと背景の端が新しい位置へ滑って動くようにする。
    pub(super) fn with_slide<R>(&mut self, f: impl FnOnce(&mut Self) -> R) -> R {
        let before = self.layout();
        for (s, sl) in self.slots.iter_mut().zip(&before.slots) {
            s.slide_prev = Some(sl.center());
        }
        let bar = (before.bar_u0, before.bar_u1);
        let r = f(self);
        let after = self.layout_raw();
        if after.slots.len() == self.slots.len() {
            for (s, sl) in self.slots.iter_mut().zip(&after.slots) {
                s.slide = s.slide_prev.take().map(|c| c - sl.center()).unwrap_or(0.0);
            }
            self.bar_slide = (bar.0 - after.bar_u0, bar.1 - after.bar_u1);
        } else {
            for s in &mut self.slots {
                s.slide = 0.0;
                s.slide_prev = None;
            }
            self.bar_slide = (0.0, 0.0);
        }
        self.dirty = true;
        self.set_fast(true);
        r
    }

    /// 並べ替えのアニメーションを進める。動いている間は true。
    fn step_slide(&mut self, dt: f32) -> bool {
        let k = (-dt / SLIDE_TAU_MS).exp();
        let step = |x: &mut f32| {
            *x *= k;
            if x.abs() < 0.3 {
                *x = 0.0;
            }
            *x != 0.0
        };
        let mut moving = false;
        for s in &mut self.slots {
            moving |= step(&mut s.slide);
        }
        moving |= step(&mut self.bar_slide.0);
        moving |= step(&mut self.bar_slide.1);
        moving
    }

    /// 自動で隠すときの、内容のずらし量（v 方向、負で画面の外へ）。
    fn shift(&self) -> f32 {
        -(1.0 - motion::ease_out(self.reveal)) * self.hide_extent
    }

    fn bounce_v(&self, i: usize) -> f32 {
        let Some(t) = self.slots.get(i).and_then(|s| s.bounce) else { return 0.0 };
        let p = t.elapsed().as_secs_f32() * 1000.0 / motion::BOUNCE_MS;
        motion::bounce(p) * self.geo.icon * 0.5
    }

    fn any_bounce(&self) -> bool {
        self.slots
            .iter()
            .any(|s| s.bounce.map(|t| t.elapsed().as_secs_f32() * 1000.0 < motion::BOUNCE_MS).unwrap_or(false))
    }

    /// カーソル（辺座標）がドックの上にあるか。
    fn zone_contains(&self, lay: &Layout, u: f32, v: f32) -> bool {
        let v = v - self.shift();
        u >= lay.bar_u0 && u <= lay.bar_u1 && v >= lay.near_v() - 1.0 && v <= lay.far_v()
    }

    pub fn start_bounce(&mut self, i: usize) {
        if !self.cfg.bounce {
            return;
        }
        if self.cfg.items.get(i).map(|it| it.separator).unwrap_or(true) {
            return;
        }
        if let Some(s) = self.slots.get_mut(i) {
            s.bounce = Some(Instant::now());
        }
        self.set_fast(true);
    }

    /// ホットキーを登録する。ほかのアプリが使っていて登録できなければ、あとでやり直す。
    fn register_hotkey(&mut self, log: bool) {
        if self.hotkey_paused {
            return;
        }
        self.hotkey_ok = crate::sysint::register_hotkey(self.hwnd, &self.cfg.hotkey, log);
        let valid = crate::sysint::parse_hotkey(&self.cfg.hotkey).is_some();
        self.hotkey_retry = (!self.hotkey_ok && valid).then(Instant::now);
    }

    /// ホットキーの状態（設定ウィンドウの表示用）。
    pub fn hotkey_status(&self) -> HotkeyStatus {
        if self.cfg.hotkey.trim().is_empty() {
            HotkeyStatus::Off
        } else if crate::sysint::parse_hotkey(&self.cfg.hotkey).is_none() {
            HotkeyStatus::Invalid
        } else if self.hotkey_ok || self.hotkey_paused {
            HotkeyStatus::Ok
        } else {
            HotkeyStatus::InUse
        }
    }

    /// 設定ウィンドウでキーを押して登録している間、ホットキーを外す（同じキーを押せるように）。
    pub fn pause_hotkey(&mut self, pause: bool) {
        if self.hotkey_paused == pause {
            return;
        }
        if pause {
            unsafe {
                let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(self.hwnd, crate::sysint::HOTKEY_ID);
            }
            self.hotkey_ok = false;
            self.hotkey_paused = true;
        } else {
            self.hotkey_paused = false;
            self.hotkey_applied = Some(self.cfg.hotkey.clone());
            self.register_hotkey(true);
        }
    }

    pub fn tick(&mut self) {
        if self.full_hidden {
            return;
        }
        let now = Instant::now();
        if self.hotkey_retry.is_some_and(|t| t.elapsed().as_secs() >= 5) {
            // ほかのアプリ（本家 RocketDock など）が終了していれば、ここで登録できる
            self.register_hotkey(false);
            if self.hotkey_ok {
                crate::log!("ホットキーを登録しました: {}", self.cfg.hotkey);
                crate::settings::refresh();
            }
        }
        if self.last_recycle.is_none_or(|t| t.elapsed().as_secs() >= 30) {
            self.update_recycle();
            self.check_theme();
        }
        if self.running_on() && self.last_scan.is_none_or(|t| t.elapsed().as_secs() >= 30) {
            self.update_running();
        } else if !self.running_on() && self.running.iter().any(|r| *r) {
            self.running.clear();
            self.dirty = true;
        }
        // 止まっていたあとの最初の 1 回で、アニメーションが大きく飛ばないようにする
        let max_dt = if self.fast { 100.0 } else { 16.0 };
        let dt = ((now - self.last_tick).as_secs_f32() * 1000.0).clamp(0.0, max_dt);
        self.last_tick = now;

        let (x, y) = system::cursor();
        if self.cursor != (x, y) {
            self.moved_at = now;
        }
        self.cursor = (x, y);
        let (mut u, v) = self.geo.to_uv(x as f32, y as f32);
        let on_mon = rect_f(&self.mon.rect).contains(x as f32 + 0.5, y as f32 + 0.5);
        let lay = self.layout();

        let mut in_zone = on_mon && self.reveal > 0.0 && self.zone_contains(&lay, u, v);
        if let Some(i) = self.preview.filter(|i| *i < self.cfg.items.len()) {
            // 検証用: カーソルが i 番目のアイコンの中心にあるものとして扱う
            u = self.geo.base_center(&self.kinds(), i);
            in_zone = true;
        }
        if let Some(sw) = &self.sweep {
            // 2 秒で端から端まで動く
            let t = sw.start.elapsed().as_secs_f32() / 2.0;
            let k = 1.0 - (t % 2.0 - 1.0).abs();
            let kinds = self.kinds();
            u = self.geo.base_start(&kinds) + self.geo.base_len(&kinds) * k;
            in_zone = true;
            self.moved_at = now;
        }
        // 右クリックメニューを開いている間は、開いたときの拡大と位置をそのまま保つ（カーソルはメニューの上にある）
        let hovering = if self.menu_open() { self.was_hovering } else { in_zone || (self.drag.is_some() && on_mon) };
        let old_focus = self.focus_u;
        if hovering && !self.menu_open() {
            self.focus_u = u;
        }
        // 全画面に変わった直後（次の確認まで最長 2 秒）でも、ゲームの上には出さない
        if hovering && !self.was_hovering && self.check_fullscreen() {
            return;
        }
        if hovering && !self.was_hovering && self.cfg.layering == Layering::TopMost {
            // タスクバーなどに隠されないよう、ホバーのたびに最前面を取り直す
            self.apply_zorder();
        }
        self.was_hovering = hovering;

        let old = (self.zoom_t, self.reveal, self.hover_idx);
        // 縦に展開と吹き出しを開いている間はズームしない（ポップアップに重ならないように）。
        // パネルは画面の中央に出るので、ズームを保つ（止めると、開閉のたびにドックが伸び縮みする）
        let target = if hovering && self.zoom_on() && !folder::stops_zoom(x as f32, y as f32) { 1.0 } else { 0.0 };
        self.zoom_t = motion::approach(self.zoom_t, target, dt, self.theme.icon.zoom_ms as f32);
        let hover_idx = if hovering && !self.menu_open() && self.drag.is_none() && self.drop_gap.is_none() && folder::open_index().is_none() {
            // 配置が変わっていなければ、上で計算したものを使う
            if self.zoom_t == old.0 && (self.zoom_t == 0.0 || self.focus_u == old_focus) {
                lay.slot_at(u, self.geo.spacing)
            } else {
                self.layout().slot_at(u, self.geo.spacing)
            }
        } else {
            None
        };
        self.hover_idx = hover_idx;

        // ハイライト。フォルダを開いている間も、カーソルの下のアイテムに出す（ラベルと違い、開いたものに重ならない）
        let light = if !hovering || !self.highlight_on() || self.drag.is_some() || self.drop_gap.is_some() {
            None
        } else if self.menu_open() {
            self.lights.iter().max_by(|a, b| a.1.total_cmp(&b.1)).map(|l| l.0)
        } else {
            hover_idx.or_else(|| self.layout().slot_at(u, self.geo.spacing)).filter(|i| self.cfg.items.get(*i).is_some_and(|it| !it.separator))
        };
        let lighting = self.step_lights(light, dt);
        let light_press = self.press.as_ref().map(|p| p.idx).filter(|i| light == Some(*i));
        let press_changed = std::mem::replace(&mut self.light_press, light_press) != light_press && self.theme.dock_highlight.press != 100;

        // 自動で隠す
        let busy = self.drag.is_some() || self.drop_gap.is_some() || self.press.is_some() || self.menu_open() || folder::open_index().is_some();
        if !self.cfg.auto_hide {
            self.shown = true;
        } else if !busy {
            if self.shown {
                let base = self.geo.compute(&self.kinds(), None, 0.0);
                let at_edge = on_mon && v <= 1.5 && u >= base.bar_u0 && u <= base.bar_u1;
                if hovering || at_edge {
                    self.leave_at = None;
                } else {
                    let t = *self.leave_at.get_or_insert(now);
                    if (now - t).as_millis() as i32 >= self.cfg.hide_delay_ms {
                        self.shown = false;
                        self.leave_at = None;
                    }
                }
            } else {
                let base = self.geo.compute(&self.kinds(), None, 0.0);
                let at_edge = on_mon && v <= 1.5 && u >= base.bar_u0 && u <= base.bar_u1;
                if at_edge {
                    if self.edge_at.is_none() && self.check_fullscreen() {
                        return;
                    }
                    let t = *self.edge_at.get_or_insert(now);
                    if (now - t).as_millis() as i32 >= self.cfg.popup_delay_ms {
                        self.shown = true;
                        self.edge_at = None;
                        self.leave_at = None;
                    }
                } else {
                    self.edge_at = None;
                }
            }
        }
        let goal = if self.shown { 1.0 } else { 0.0 };
        self.reveal = motion::approach(self.reveal, goal, dt, self.cfg.slide_ms as f32);

        if self.drag.is_some() {
            self.update_drag();
        }
        if let (Some((_, t0)), false) = (self.merge, self.merge_armed) {
            if t0.elapsed().as_millis() >= 400 {
                self.merge_armed = true;
                self.dirty = true;
            }
        }

        let sliding = self.step_slide(dt);
        let bouncing = self.any_bounce() || sliding;
        if !bouncing {
            for s in &mut self.slots {
                s.bounce = None;
            }
        }
        let animating = self.zoom_t != target || self.reveal != goal || bouncing || lighting;
        let changed = old != (self.zoom_t, self.reveal, self.hover_idx)
            || lighting
            || press_changed
            || (self.zoom_t > 0.0 && self.focus_u != old_focus)
            || bouncing
            || self.drag.is_some();
        if changed || self.dirty {
            self.render();
        }
        // 検証用（`--mem-report`）: ズームしきって 1 秒たったら、ホバー中の量を 1 回だけ書く
        if self.zoom_t >= 1.0 && hovering && (now - self.moved_at).as_millis() >= 1000 {
            static HOVER_LOGGED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
            if crate::debug::flags().mem_report && !HOVER_LOGGED.swap(true, std::sync::atomic::Ordering::Relaxed) {
                self.log_memory("ホバー（拡大中）");
            }
        }
        let active = animating || hovering || self.drag.is_some() || self.edge_at.is_some();
        if active {
            self.idle_since = None;
        } else {
            let t = *self.idle_since.get_or_insert(now);
            if !self.trimmed && !self.dirty && (now - t).as_millis() >= TRIM_AFTER_MS {
                self.trim();
            }
        }
        let moving = active && (now - self.moved_at).as_millis() < STILL_AFTER_MS;
        if animating || moving || self.drag.is_some() || folder::animating() {
            self.set_fast(true);
        } else if active {
            self.set_resting();
        } else {
            self.set_fast(false);
        }
    }

    /// ハイライトの現れ具合を進める。`target` は現れていき、ほかは消えていく。変わったら true。
    fn step_lights(&mut self, target: Option<usize>, dt: f32) -> bool {
        if let Some(i) = target.filter(|i| !self.lights.iter().any(|l| l.0 == *i)) {
            self.lights.push((i, 0.0));
        }
        let ms = self.cfg.highlight_ms as f32;
        let mut changed = false;
        for (i, a) in &mut self.lights {
            let next = motion::approach(*a, if Some(*i) == target { 1.0 } else { 0.0 }, dt, ms);
            changed |= next != *a;
            *a = next;
        }
        self.lights.retain(|l| l.1 > 0.0 || Some(l.0) == target);
        changed
    }

    /// 検証用（`--sweep`）: 1 コマの間隔と処理時間を集めて、2 秒ごとにログに書く。
    fn record_sweep(&mut self, begin: Instant) {
        let Some(sw) = &mut self.sweep else { return };
        sw.gaps.push((begin - sw.last).as_secs_f32() * 1000.0);
        sw.work.push(begin.elapsed().as_secs_f32() * 1000.0);
        sw.last = begin;
        let secs = sw.since.elapsed().as_secs_f32();
        if secs >= 2.0 {
            let stat = |v: &mut Vec<f32>| {
                v.sort_by(f32::total_cmp);
                (v[v.len() / 2], v[v.len() * 99 / 100])
            };
            let n = sw.gaps.len() as f32;
            let ((g50, g99), (w50, w99)) = (stat(&mut sw.gaps), stat(&mut sw.work));
            crate::log!("sweep: {:.0} コマ/秒 間隔 中央 {g50:.2} 99% {g99:.2} ms、処理 中央 {w50:.2} 99% {w99:.2} ms", n / secs);
            sw.gaps.clear();
            sw.work.clear();
            sw.since = Instant::now();
        }
    }
}

// ---------------------------------------------------------------------------
// ウィンドウ

/// ファイルの更新日時と大きさ（無ければ None）。
fn file_stamp(p: &Path) -> Option<(std::time::SystemTime, u64)> {
    let m = std::fs::metadata(p).ok()?;
    Some((m.modified().ok()?, m.len()))
}

fn unreadable_message(path: &Path, reason: &str) -> String {
    format!(
        "設定ファイルを読めませんでした。\n{reason}\n\n初期の設定で表示しています。設定ファイルは上書きしません。\nファイルを UTF-8 で保存し直すなどしてから、ドックの右クリックメニュー「ドックの設定」→「設定を再読み込み」を選んでください。\n\n{}",
        path.display()
    )
}

/// ドックの状態と、持っている描画の部品を手放す（メッセージループを抜けたあと、COM を終える前に呼ぶ）。
pub fn release() {
    let dock = DOCK.with(|d| d.borrow_mut().take());
    drop(dock);
}

pub fn create(cfg_path: PathBuf) -> windows::core::Result<HWND> {
    let (cfg, state) = Config::load(&cfg_path);
    unsafe {
        let class = w!("RSDockWindow");
        let hinst = crate::ui::register_class(class, Some(wnd_proc), WNDCLASS_STYLES(0)).ok_or_else(windows::core::Error::from_win32)?;
        let ex = WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_TOPMOST;
        let hwnd = CreateWindowExW(ex, class, windows::core::PCWSTR(crate::icons::wide(env!("APP_NAME")).as_ptr()), WS_POPUP, 0, 0, 1, 1, None, None, hinst, None)?;
        crate::shellitem::register_drop(hwnd, WM_APP_DROP, WM_APP_DRAG_OVER);

        let dock = Dock::new(hwnd, cfg, cfg_path)?;
        match &state {
            crate::config::LoadState::Missing => dock.save(),
            crate::config::LoadState::Ok => dock.mark_loaded(),
            crate::config::LoadState::Unreadable(r) => dock.block_ini(r, unreadable_message(&dock.cfg_path, r)),
        }
        DOCK.with(|d| *d.borrow_mut() = Some(dock));
        with_dock(|d| {
            d.apply_config();
        });
        install_window_events(hwnd);
        // ごみ箱はふだん変更通知で調べ直す（念のため 30 秒ごとにも調べる）
        crate::sysint::watch_recycle(hwnd, WM_APP_RECYCLE);
        Ok(hwnd)
    }
}

/// 起動したときの問題を、ダイアログで知らせる。
pub fn warn(message: &str) {
    with_dock(|d| d.warn(message.to_string()));
}

const ID_OPEN: usize = 1;
const ID_REMOVE: usize = 2;
const ID_LOCATION: usize = 3;
const ID_ADD_SEP: usize = 4;
const ID_RENAME: usize = 5;
const ID_DISSOLVE: usize = 6;
const ID_PROPS: usize = 7;
const ID_EMPTY_RECYCLE: usize = 8;
const ID_ADD_FILE: usize = 70;
const ID_ADD_PATH: usize = 71;
const ID_ADD_BLANK: usize = 72;
const ID_ADD_RECYCLE: usize = 73;
const ID_ADD_SETTINGS: usize = 74;
const ID_SIDE: usize = 10;
const ID_MONITOR: usize = 20;
const ID_AUTOHIDE: usize = 40;
const ID_LOCK: usize = 41;
const ID_ZOOM: usize = 42;
const ID_LABELS: usize = 43;
const ID_SETTINGS: usize = 50;
const ID_TOGGLE: usize = 60;
const ID_ABOUT: usize = 61;
const ID_THEME_EDITOR: usize = 53;
const ID_EDIT_INI: usize = 51;
const ID_RELOAD: usize = 52;
const ID_EXIT: usize = 99;
const ID_THEME_IMPORT: usize = 54;
const ID_THEME_FOLDER: usize = 55;
/// テーマの一覧（200 から。標準を含む）
const ID_THEME_FIRST: usize = 200;
const ID_THEME_LAST: usize = 900;

thread_local! {
    /// 検証用: --menu-at で、右クリックメニューを開く点（スクリーン座標）
    static MENU_AT: std::cell::Cell<Option<(i32, i32)>> = const { std::cell::Cell::new(None) };
}
/// 検証用の右クリックメニューを開くタイマー
const MENU_AT_TIMER_ID: usize = 9;

impl Dock {
    /// 検証用: 少し待ってから、`x, y` で右クリックしたものとしてメニューを開く（--menu-at）。
    pub fn debug_menu_at(&self, x: i32, y: i32) {
        MENU_AT.with(|c| c.set(Some((x, y))));
        unsafe {
            let _ = SetTimer(self.hwnd, MENU_AT_TIMER_ID, 1500, None);
        }
    }
}

/// 終了する。テーマエディタに保存していない変更があれば、先に確認する。
fn exit(hwnd: HWND) {
    if settings::confirm_exit() {
        let _ = unsafe { DestroyWindow(hwnd) };
    }
}

/// タスクトレイのアイコンのメニュー。
fn show_tray_menu(hwnd: HWND, x: i32, y: i32) {
    use crate::menu::Item as MItem;
    let Some((hidden, full)) = with_dock(|d| {
        (d.user_hidden, d.full_hidden)
    }) else {
        return;
    };
    let items = vec![
        MItem::new(ID_TOGGLE, if hidden { "ドックを表示" } else { "ドックを隠す" }).enabled(!full),
        MItem::sep(),
        MItem::new(ID_SETTINGS, "設定を開く..."),
        MItem::new(ID_THEME_EDITOR, "テーマエディタ..."),
        MItem::new(ID_ABOUT, "情報..."),
        MItem::sep(),
        MItem::new(ID_EXIT, "終了"),
    ];
    let cmd = crate::menu::track(hwnd, x, y, items);
    match cmd {
        ID_TOGGLE => {
            with_dock(|d| d.toggle_visible());
        }
        ID_SETTINGS => settings::open(hwnd),
        ID_THEME_EDITOR => settings::open_editor(),
        ID_ABOUT => settings::open_page(Some(settings::Page::Info)),
        ID_EXIT => exit(hwnd),
        _ => {}
    }
}

fn show_menu(hwnd: HWND) {
    let (x, y) = system::cursor();
    show_menu_at(hwnd, x, y);
}

fn show_menu_at(hwnd: HWND, x: i32, y: i32) {
    // 区切りやアイテムを入れる位置は、メニューを開いた点で決める（アイコンの前半なら前、後半なら後ろ）
    let Some((hit, at, cfg, labels, zoom)) = with_dock(|d| {
        (d.hit_index(x, y).filter(|i| *i < d.cfg.items.len()), d.insert_index_at(x, y), d.cfg.clone(), d.labels_on(), d.zoom_on())
    }) else {
        return;
    };
    let monitors = system::monitors().len();
    use crate::menu::Item as MItem;

    let mut items: Vec<MItem> = Vec::new();
    let can_edit = !cfg.lock_items;
    // 押したアイテムの操作（名前のサブメニューに、開く・場所をまとめる）
    if let Some(i) = hit {
        let it = &cfg.items[i];
        let title = if it.title.trim().is_empty() { "アイテム".to_string() } else { it.title.clone() };
        if it.separator {
            items.push(MItem::new(ID_REMOVE, "区切りを削除").enabled(can_edit));
        } else if it.folder {
            items.push(MItem::sub(
                format!("「{title}」"),
                vec![MItem::new(ID_OPEN, format!("「{title}」を開く")), MItem::new(ID_RENAME, "名前を変更...").enabled(can_edit)],
            ));
            items.push(MItem::new(ID_DISSOLVE, "フォルダを解除").enabled(can_edit));
            items.push(MItem::new(ID_REMOVE, "フォルダを削除").enabled(can_edit));
        } else {
            let path = it.path.trim();
            let has_place = !path.is_empty() && !path.eq_ignore_ascii_case(crate::config::DOCK_SETTINGS_PATH);
            let mut sub = vec![MItem::new(ID_OPEN, format!("「{title}」を開く"))];
            if has_place {
                sub.push(MItem::new(ID_LOCATION, "ファイルの場所を開く"));
            }
            items.push(MItem::sub(format!("「{title}」"), sub));
            if crate::sysint::is_recycle_bin(path) {
                items.push(MItem::new(ID_EMPTY_RECYCLE, "ごみ箱を空にする").enabled(crate::sysint::recycle_full()));
            }
            items.push(MItem::new(ID_PROPS, words::PROPS).enabled(can_edit));
            items.push(MItem::new(ID_REMOVE, "アイテムを削除").enabled(can_edit));
        }
        items.push(MItem::sep());
    }
    items.push(
        MItem::sub(
            "アイテムの追加",
            vec![
                MItem::new(ID_ADD_FILE, "ファイル..."),
                MItem::new(ID_ADD_PATH, "パス..."),
                MItem::new(ID_ADD_SEP, "区切り"),
                MItem::new(ID_ADD_BLANK, "空白のアイコン"),
                MItem::new(ID_ADD_RECYCLE, "ごみ箱"),
                MItem::new(ID_ADD_SETTINGS, words::DOCK_SETTINGS),
            ],
        )
        .enabled(can_edit),
    );
    // テーマ: 使うテーマの選択と、テーマエディタ・読み込み・フォルダ
    let names = with_dock(|d| {
        d.check_theme();
        theme::list(&d.themes_dir)
    })
    .unwrap_or_default();
    let mut th: Vec<MItem> = Vec::new();
    for (k, n) in names.iter().enumerate().take(ID_THEME_LAST - ID_THEME_FIRST) {
        th.push(MItem::new(ID_THEME_FIRST + k, n.clone()).checked(cfg.theme == *n));
    }
    th.push(MItem::sep());
    th.push(MItem::new(ID_THEME_EDITOR, "テーマエディタ..."));
    th.push(MItem::new(ID_THEME_IMPORT, "テーマを読み込む..."));
    th.push(MItem::new(ID_THEME_FOLDER, "テーマのフォルダを開く"));
    items.push(MItem::sub("テーマ", th));
    // ドックの設定: 設定ウィンドウと、よく切り替える設定・設定ファイル
    let mut ds: Vec<MItem> = vec![MItem::new(ID_SETTINGS, "設定を開く..."), MItem::sep()];
    ds.push(MItem::sub("画面の位置", Side::ALL.iter().enumerate().map(|(k, s)| MItem::new(ID_SIDE + k, s.label()).checked(cfg.side == *s)).collect()));
    if monitors > 1 {
        let mons = (0..monitors)
            .map(|k| {
                let label = if k == 0 { "モニター 1（プライマリ）".to_string() } else { format!("モニター {}", k + 1) };
                MItem::new(ID_MONITOR + k, label).checked(cfg.monitor as usize == k)
            })
            .collect();
        ds.push(MItem::sub("モニター", mons));
    }
    ds.push(MItem::new(ID_AUTOHIDE, words::AUTO_HIDE).checked(cfg.auto_hide));
    ds.push(MItem::new(ID_ZOOM, words::ZOOM).checked(zoom));
    ds.push(MItem::new(ID_LABELS, words::LABELS).checked(labels));
    ds.push(MItem::new(ID_LOCK, words::LOCK).checked(cfg.lock_items));
    ds.push(MItem::sep());
    ds.push(MItem::new(ID_EDIT_INI, "本体の設定ファイルを開く"));
    ds.push(MItem::new(ID_RELOAD, "設定を再読み込み"));
    items.push(MItem::sub(words::DOCK_SETTINGS, ds));
    items.push(MItem::sep());
    items.push(MItem::new(ID_EXIT, "終了"));

    // ドックの辺から離れる向きに出す（下のドックなら、押した点より上）
    let dir = match cfg.side {
        Side::Bottom => crate::menu::Open::Up,
        Side::Top => crate::menu::Open::Down,
        Side::Left => crate::menu::Open::Right,
        Side::Right => crate::menu::Open::Left,
    };
    let cmd = crate::menu::track_dir(hwnd, x, y, items, dir);

    match cmd {
        ID_PROPS => {
            if let Some(i) = hit {
                crate::props::open(crate::props::Addr::Dock(i));
            }
        }
        ID_EMPTY_RECYCLE => crate::sysint::empty_recycle(hwnd),
        ID_ADD_FILE => {
            let files = crate::dialogs::pick_files(hwnd, crate::dialogs::ALL_FILES, true, "");
            let items: Vec<Item> = files.iter().map(|f| Item::from_path(f)).collect();
            if !items.is_empty() {
                with_dock(|d| d.insert_items(at, items));
            }
        }
        ID_ADD_PATH => {
            if let Some(p) = input::prompt(hwnd, "アイテムの追加", "パス（ファイル、フォルダ、URL、shell: など）", "") {
                let p = p.trim().trim_matches('"').to_string();
                if !p.is_empty() {
                    with_dock(|d| d.insert_items(at, vec![Item::from_path(&p)]));
                }
            }
        }
        ID_ADD_BLANK => {
            with_dock(|d| d.insert_items(at, vec![Item { title: "空白".into(), ..Default::default() }]));
            crate::props::open(crate::props::Addr::Dock(at));
        }
        ID_ADD_RECYCLE => {
            let it = Item { title: "ごみ箱".into(), path: "::{645FF040-5081-101B-9F08-00AA002F954E}".into(), ..Default::default() };
            with_dock(|d| d.insert_items(at, vec![it]));
        }
        ID_ADD_SETTINGS => {
            let it = Item { title: words::DOCK_SETTINGS.into(), path: crate::config::DOCK_SETTINGS_PATH.into(), ..Default::default() };
            with_dock(|d| d.insert_items(at, vec![it]));
        }
        ID_OPEN => {
            if let Some(i) = hit.filter(|i| cfg.items[*i].folder) {
                with_dock(|d| d.open_folder(i));
            } else if let Some(i) = hit.filter(|i| !cfg.items[*i].separator) {
                launch_item(&cfg.items[i], Some(i));
            }
        }
        ID_LOCATION => {
            if let Some(i) = hit {
                launch::open_location(&cfg.items[i]);
            }
        }
        ID_RENAME => {
            if let Some(i) = hit {
                // 空欄にすると、開いたときにフォルダ名を出さない
                if let Some(name) = input::prompt(hwnd, "フォルダの名前", "新しい名前（空欄でフォルダ名なし）", &cfg.items[i].title) {
                    with_dock(|d| d.rename_folder(i, name.trim()));
                }
            }
        }
        ID_DISSOLVE => {
            if let Some(i) = hit {
                with_dock(|d| d.dissolve_folder(i));
            }
        }
        ID_ADD_SEP => {
            with_dock(|d| d.insert_separator(Some(at)));
        }
        ID_REMOVE => {
            if let Some(i) = hit {
                with_dock(|d| d.remove_item(i));
            }
        }
        c if (ID_SIDE..ID_SIDE + 4).contains(&c) => change(|cfg| cfg.side = Side::ALL[c - ID_SIDE]),
        c if (ID_MONITOR..ID_MONITOR + 16).contains(&c) => change(|cfg| cfg.monitor = (c - ID_MONITOR) as i32),
        ID_AUTOHIDE => change(|cfg| cfg.auto_hide = !cfg.auto_hide),
        ID_ZOOM => {
            // 「テーマに従う」のときも、今の動きの逆を個別の値にする
            let on = with_dock(|d| d.zoom_on()).unwrap_or(true);
            change(|cfg| cfg.zoom = Some(!on))
        }
        ID_LABELS => {
            // 「テーマに従う」のときも、今の見え方の逆を個別の値にする
            let on = with_dock(|d| d.labels_on()).unwrap_or(true);
            change(|cfg| cfg.show_labels = Some(!on))
        }
        ID_LOCK => change(|cfg| cfg.lock_items = !cfg.lock_items),
        ID_SETTINGS => settings::open(hwnd),
        ID_THEME_EDITOR => settings::open_editor(),
        ID_THEME_IMPORT => settings::import_theme(),
        ID_THEME_FOLDER => settings::open_themes_folder(),
        c if (ID_THEME_FIRST..ID_THEME_LAST).contains(&c) => {
            if let Some(name) = names.get(c - ID_THEME_FIRST) {
                settings::use_theme(name);
            }
        }
        ID_EDIT_INI => {
            if let Some(p) = with_dock(|d| d.config_path()) {
                launch::open_file(&p);
            }
        }
        ID_RELOAD => reload(),
        ID_EXIT => exit(hwnd),
        _ => {}
    }
}

/// 設定を変えて反映・保存し、設定ウィンドウにも知らせる。
pub fn change(f: impl FnOnce(&mut Config)) {
    with_dock(|d| {
        f(&mut d.cfg);
        d.apply_config();
        d.save();
    });
    settings::refresh();
}

/// アイテムを開く。ドックの設定のアイテムは設定ウィンドウを開き、
/// 「起動中のアプリケーションを開く」が有効で起動中なら、そのウィンドウを前面に出す。
/// `dock_index` があれば、新しく起動したときにそのアイコンを弾ませる。
pub fn launch_item(item: &Item, dock_index: Option<usize>) {
    if item.path.trim().eq_ignore_ascii_case(crate::config::DOCK_SETTINGS_PATH) {
        settings::open(HWND::default());
        return;
    }
    if item.path.trim().is_empty() {
        return; // 空白のアイコン
    }
    let global = with_dock(|d| d.cfg.open_running).unwrap_or(true);
    if item.open_running.unwrap_or(global) {
        let policy = with_dock(|d| d.scan_policy()).unwrap_or_default();
        let wins = running::scan(&policy);
        if let Some(h) = running::windows_of(&running::target_of(item), &wins).first() {
            crate::log!("起動中のウィンドウを前面に出す: {}", item.title);
            running::activate(*h);
            return;
        }
    }
    if let Some(i) = dock_index {
        with_dock(|d| d.start_bounce(i));
    }
    if launch::launch(item) {
        // すぐにインジケータへ反映する
        with_dock(|d| d.last_scan = None);
    }
}

fn reload() {
    with_dock(|d| {
        let (cfg, state) = Config::load(&d.cfg_path);
        if let crate::config::LoadState::Unreadable(r) = &state {
            // 読めなければ、いまの設定のまま、上書きもしない
            d.block_ini(r, unreadable_message(&d.cfg_path, r));
            return;
        }
        d.cfg = cfg;
        d.mark_loaded();
        d.icon_px = 0; // アイコンも読み直す
        // テーマの画像も読み直す（同じ名前で上書きした画像を反映する）
        d.reload_theme_images();
    });
    settings::refresh();
}

static SCAN_PENDING: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static DOCK_HWND: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// ほかのアプリのウィンドウが作られた・表示された・閉じられたときに知らせてもらう
/// （起動中のアプリを、決まった間隔で調べ続けなくて済むように）。
fn install_window_events(hwnd: HWND) {
    use windows::Win32::UI::Accessibility::SetWinEventHook;
    DOCK_HWND.store(hwnd.0 as isize, std::sync::atomic::Ordering::Relaxed);
    let flags = WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS;
    unsafe {
        let _ = SetWinEventHook(EVENT_OBJECT_CREATE, EVENT_OBJECT_HIDE, None, Some(win_event), 0, 0, flags);
        let _ = SetWinEventHook(EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED, None, Some(win_event), 0, 0, flags);
        // 前面の切り替わりは、自分のウィンドウ（設定など）の分も受け取る
        let _ = SetWinEventHook(EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND, None, Some(front_event), 0, 0, WINEVENT_OUTOFCONTEXT);
    }
}

unsafe extern "system" fn front_event(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _id_object: i32,
    _id_child: i32,
    _thread: u32,
    _time: u32,
) {
    let dock = HWND(DOCK_HWND.load(std::sync::atomic::Ordering::Relaxed) as *mut _);
    let _ = PostMessageW(dock, WM_APP_FRONT, WPARAM(0), LPARAM(0));
}

unsafe extern "system" fn win_event(
    _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
    _event: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    // ウィンドウそのものの出来事だけ（中の部品の出来事は無視する）
    if hwnd.is_invalid() || id_object != OBJID_WINDOW.0 || id_child != CHILDID_SELF as i32 {
        return;
    }
    // 続けて来ても、0.3 秒に 1 回だけ調べ直す
    if !SCAN_PENDING.swap(true, std::sync::atomic::Ordering::Relaxed) {
        let dock = HWND(DOCK_HWND.load(std::sync::atomic::Ordering::Relaxed) as *mut _);
        let _ = SetTimer(dock, SCAN_TIMER_ID, 300, None);
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            if wparam.0 == MENU_AT_TIMER_ID {
                let _ = KillTimer(hwnd, MENU_AT_TIMER_ID);
                if let Some((x, y)) = MENU_AT.with(|c| c.take()) {
                    crate::log!("menu-at: {x},{y}");
                    show_menu_at(hwnd, x, y);
                }
                return LRESULT(0);
            }
            if wparam.0 == RECYCLE_TIMER_ID {
                let _ = KillTimer(hwnd, RECYCLE_TIMER_ID);
                with_dock(|d| {
                    d.update_recycle();
                    if d.dirty {
                        d.render();
                    }
                });
                return LRESULT(0);
            }
            if wparam.0 == ICONS_TIMER_ID {
                let _ = KillTimer(hwnd, ICONS_TIMER_ID);
                let late = with_dock(|d| {
                    let late = d.icons_late;
                    if late {
                        d.fit_icons(d.icon_need());
                        d.dirty = true;
                        d.render();
                    }
                    late
                });
                if late == Some(true) {
                    // テーマエディタのプレビューも描き直す
                    settings::refresh();
                }
                return LRESULT(0);
            }
            if wparam.0 == SAVE_TIMER_ID {
                let _ = KillTimer(hwnd, SAVE_TIMER_ID);
                with_dock(|d| d.save());
                return LRESULT(0);
            }
            if wparam.0 == FULL_TIMER_ID {
                with_dock(|d| d.check_fullscreen());
                return LRESULT(0);
            }
            if wparam.0 == SCAN_TIMER_ID {
                let _ = KillTimer(hwnd, SCAN_TIMER_ID);
                with_dock(|d| {
                    if d.full_hidden {
                        return; // SCAN_PENDING を立てたままにして、戻すまでタイマーをかけさせない
                    }
                    SCAN_PENDING.store(false, std::sync::atomic::Ordering::Relaxed);
                    if d.running_on() {
                        d.update_running();
                        if d.dirty {
                            d.render();
                        }
                    }
                });
            } else {
                with_dock(|d| d.tick());
            }
            LRESULT(0)
        }
        WM_APP_SECOND => {
            crate::log!("二重に起動された: 起動中のドックの設定ウィンドウを開く");
            settings::open(hwnd);
            LRESULT(0)
        }
        WM_APP_TRAY => {
            // 左クリック（とキーボードの決定）で設定ウィンドウ、右クリックでメニュー
            match lparam.0 as u32 & 0xFFFF {
                WM_CONTEXTMENU => show_tray_menu(hwnd, wparam.0 as i16 as i32, (wparam.0 >> 16) as i16 as i32),
                windows::Win32::UI::Shell::NIN_SELECT | NIN_KEYSELECT => settings::open(hwnd),
                _ => {}
            }
            LRESULT(0)
        }
        m if m == crate::tray::taskbar_created() => {
            with_dock(|d| {
                // 拡大率が変わったときにも届く。そのときはアイコンが残っているので、消してから出す
                crate::tray::remove(d.hwnd);
                d.tray = false;
                d.apply_tray();
            });
            LRESULT(0)
        }
        WM_APP_FRONT => {
            with_dock(|d| {
                if d.full_timer {
                    d.check_fullscreen();
                }
            });
            LRESULT(0)
        }
        WM_APP_REDRAW => {
            // wparam が 1 なら、重なり順も設定どおりに戻す（パネルの画面全体の背景の上に出していた）
            let restack = wparam.0 == 1;
            with_dock(|d| {
                d.dirty = true;
                if restack {
                    d.apply_zorder();
                }
            });
            LRESULT(0)
        }
        WM_APP_FRAME => {
            with_dock(|d| {
                let t = Instant::now();
                d.tick();
                d.record_sweep(t);
            });
            folder::on_frame();
            frame::done();
            LRESULT(0)
        }
        WM_MOUSEACTIVATE => LRESULT(MA_NOACTIVATE as isize),
        WM_MOUSEMOVE => {
            with_dock(|d| d.on_mouse_move());
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            with_dock(|d| d.on_lbutton_down());
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let r = with_dock(|d| d.on_lbutton_up()).flatten();
            let _ = ReleaseCapture();
            if let Some(i) = r {
                let is_folder = with_dock(|d| d.cfg.items.get(i).map(|it| it.folder)).flatten().unwrap_or(false);
                if is_folder {
                    with_dock(|d| d.toggle_folder(i));
                } else if let Some(item) = with_dock(|d| d.cfg.items.get(i).cloned()).flatten().filter(|it| !it.separator) {
                    launch_item(&item, Some(i));
                }
            }
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_dock(|d| d.cancel_press());
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            show_menu(hwnd);
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == crate::sysint::HOTKEY_ID {
                with_dock(|d| d.toggle_visible());
            }
            LRESULT(0)
        }
        WM_APP_INI_WARN => {
            if let Some(msg) = with_dock(|d| d.ini_warn.borrow_mut().take()).flatten() {
                let _ = crate::input::ask(HWND::default(), "設定ファイル", &msg, &["OK"], 0);
            }
            LRESULT(0)
        }
        WM_APP_RECYCLE => {
            // 続けて来るので、少し待ってから 1 回だけ調べる
            let _ = SetTimer(hwnd, RECYCLE_TIMER_ID, 500, None);
            LRESULT(0)
        }
        WM_APP_DRAG_OVER => {
            with_dock(|d| d.update_drop_gap(wparam.0 != 0));
            LRESULT(0)
        }
        WM_APP_DROP => {
            let items = crate::shellitem::take_dropped();
            if !items.is_empty() {
                with_dock(|d| d.add_items(items));
            }
            LRESULT(0)
        }
        WM_DISPLAYCHANGE | WM_DPICHANGED | WM_SETTINGCHANGE | WM_APP_APPLY => {
            with_dock(|d| d.apply_config());
            if msg == WM_DPICHANGED {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_WINDOWPOSCHANGING => {
            // 「常に奥」は、ほかのウィンドウが来ても奥に留まる（パネルの画面全体の背景を出している間は除く）
            let bottom = with_dock(|d| d.cfg.layering == Layering::Bottom).unwrap_or(false) && !folder::covering().map(|c| c.2).unwrap_or(false);
            if bottom {
                let wp = &mut *(lparam.0 as *mut WINDOWPOS);
                wp.hwndInsertAfter = HWND_BOTTOM;
                wp.flags &= !SWP_NOZORDER;
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_ENDSESSION => {
            // Windows の終了では WM_DESTROY が来ないので、まだ保存していない変更をここで保存する
            if wparam.0 != 0 {
                with_dock(|d| d.save());
                crate::log!("終了（Windows の終了）");
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            exit(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            folder::close();
            settings::close();
            crate::props::close();
            let _ = windows::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(hwnd, crate::sysint::HOTKEY_ID);
            crate::tray::remove(hwnd);
            with_dock(|d| d.save());
            let _ = KillTimer(hwnd, TIMER_ID);
            PostQuitMessage(0);
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_stops_at_the_middle_of_the_monitor() {
        let rc = |left, top, right, bottom| RECT { left, top, right, bottom };
        // 左にもう 1 台あり、下にタスクバーがある、拡大率 200% のモニター
        let mon = system::Monitor { rect: rc(1920, 0, 5760, 2160), work: rc(1920, 0, 5760, 2064), dpi: 192, primary: false };
        let mut cfg = Config::default();
        let mut max = |side, base| {
            (cfg.side, cfg.edge_base) = (side, base);
            max_offset(&cfg, &mon)
        };
        use crate::config::EdgeBase::{Screen, WorkArea};
        assert_eq!((max(Side::Bottom, Screen), max(Side::Top, Screen)), (540, 540));
        assert_eq!((max(Side::Left, Screen), max(Side::Right, Screen)), (960, 960));
        assert_eq!((max(Side::Bottom, WorkArea), max(Side::Top, WorkArea)), (492, 540));
        // 大きすぎる値は中央で止め、設定の値は変えない
        (cfg.side, cfg.edge_base, cfg.edge_offset) = (Side::Bottom, Screen, 5000);
        assert_eq!(make_geometry(&cfg, &mon, &Theme::default()).offset, 1080.0);
    }

    #[test]
    fn overlay_aligns_the_two_points() {
        let px = |w: u32, h: u32, c: [u8; 4]| IconImage { w, h, data: c.repeat((w * h) as usize) };
        let base = px(4, 2, [10, 10, 10, 255]);
        let top = px(2, 3, [200, 200, 200, 255]);
        // base の (1, 0) と top の (1, 3) を合わせる = base の真上に置く
        let (img, at) = overlay(&base, (1.0, 0.0), &top, (1.0, 3.0));
        assert_eq!((img.w, img.h, at), (4, 5, (1.0, 3.0)));
        let get = |x: u32, y: u32| img.data[((y * img.w + x) * 4) as usize..][..4].to_vec();
        assert_eq!(get(0, 0), [200, 200, 200, 255]);
        assert_eq!(get(3, 0), [0, 0, 0, 0]);
        assert_eq!(get(3, 3), [10, 10, 10, 255]);
    }

    fn app() -> Item {
        Item { title: "App".into(), path: "a.exe".into(), ..Default::default() }
    }
    fn folder(n: usize) -> Item {
        Item { title: "F".into(), folder: true, children: vec![app(); n], ..Default::default() }
    }

    #[test]
    fn preview_shows_the_same_folder_it_opens() {
        use SampleItem::*;
        // 先頭の 4 個に空のフォルダ、5 個目に中身のあるフォルダ: 中身のある方を見本に足して、そこを開く
        let items = vec![app(), folder(0), app(), app(), folder(2)];
        let (v, at) = sample_items(&items);
        assert_eq!(sample_folder_index(&items), Some(4));
        assert_eq!(v[at], Slot(4));
        // 先頭の 4 個に中身のあるフォルダ: その場所
        let items = vec![app(), folder(3), app()];
        let (v, at) = sample_items(&items);
        assert_eq!((v[at], at), (Slot(1), 1));
        assert!(v.contains(&Sep));
        // 中身のあるフォルダが無い: 見本のフォルダ（末尾のスロット）。中身は区切りとフォルダを除いた先頭 4 個
        let items = vec![app(), Item::separator(), folder(0), app(), app(), app(), app()];
        let (v, at) = sample_items(&items);
        assert_eq!(v[at], Slot(items.len()));
        assert_eq!(sample_folder_children(&items), vec![0, 3, 4, 5]);
    }
}
