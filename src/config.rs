//! 設定（ini 形式）の読み書き。データのフォルダ（`datadir`）の `rsdock.ini` に保存する。
//! 値はすべて 96DPI 基準の論理ピクセル。読み込み時に範囲外の値は補正する。

use std::fmt::Write as _;
use std::path::Path;

use crate::inikeep::{self, Kept};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Side {
    Top,
    Bottom,
    Left,
    Right,
}

impl Side {
    pub const ALL: [Side; 4] = [Side::Top, Side::Bottom, Side::Left, Side::Right];
    pub fn key(self) -> &'static str {
        match self {
            Side::Top => "Top",
            Side::Bottom => "Bottom",
            Side::Left => "Left",
            Side::Right => "Right",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Side::Top => "上",
            Side::Bottom => "下",
            Side::Left => "左",
            Side::Right => "右",
        }
    }
    pub fn horizontal(self) -> bool {
        matches!(self, Side::Top | Side::Bottom)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Layering {
    TopMost,
    Normal,
    Bottom,
}

impl Layering {
    pub const ALL: [Layering; 3] = [Layering::TopMost, Layering::Normal, Layering::Bottom];
    pub fn key(self) -> &'static str {
        match self {
            Layering::TopMost => "TopMost",
            Layering::Normal => "Normal",
            Layering::Bottom => "Bottom",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Layering::TopMost => "常に手前",
            Layering::Normal => "通常",
            Layering::Bottom => "常に奥",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EdgeBase {
    Screen,
    WorkArea,
}

impl EdgeBase {
    pub const ALL: [EdgeBase; 2] = [EdgeBase::Screen, EdgeBase::WorkArea];
    pub fn key(self) -> &'static str {
        match self {
            EdgeBase::Screen => "Screen",
            EdgeBase::WorkArea => "WorkArea",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            EdgeBase::Screen => "画面の端から",
            EdgeBase::WorkArea => "タスクバーを除いた端から",
        }
    }
}

/// フォルダを開いたときの表示形式
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum FolderView {
    /// 縦に並べて展開（mac のスタックのように、角度は付けない）
    List,
    /// 吹き出し（フォルダの上に、矢印付きのパネル）
    Balloon,
    /// Android のホーム画面のフォルダのように、画面の中央にパネル
    Grid,
}

impl FolderView {
    pub const ALL: [FolderView; 3] = [FolderView::List, FolderView::Balloon, FolderView::Grid];
    pub fn key(self) -> &'static str {
        match self {
            FolderView::List => "List",
            FolderView::Balloon => "Balloon",
            FolderView::Grid => "Grid",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            FolderView::List => "縦に展開",
            FolderView::Balloon => "吹き出し",
            FolderView::Grid => "パネル",
        }
    }
}

/// 設定ウィンドウやメニューの配色
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum UiTheme {
    /// Windows の「アプリ モード」に合わせる
    System,
    Light,
    Dark,
}

impl UiTheme {
    pub const ALL: [UiTheme; 3] = [UiTheme::System, UiTheme::Light, UiTheme::Dark];
    pub fn key(self) -> &'static str {
        match self {
            UiTheme::System => "System",
            UiTheme::Light => "Light",
            UiTheme::Dark => "Dark",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            UiTheme::System => "Windows に合わせる",
            UiTheme::Light => "ライト",
            UiTheme::Dark => "ダーク",
        }
    }
}

/// 起動するときのウィンドウの状態（本家のプロパティの「起動」）
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum RunMode {
    #[default]
    Normal,
    Maximized,
    Minimized,
}

impl RunMode {
    pub const ALL: [RunMode; 3] = [RunMode::Normal, RunMode::Maximized, RunMode::Minimized];

    pub fn key(self) -> &'static str {
        match self {
            RunMode::Normal => "Normal",
            RunMode::Maximized => "Maximized",
            RunMode::Minimized => "Minimized",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            RunMode::Normal => "通常",
            RunMode::Maximized => "最大化",
            RunMode::Minimized => "最小化",
        }
    }
}

/// マウスオーバーで拡大するときの形（本家の「ホバー効果」）
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ZoomStyle {
    /// カーソルから離れるほど滑らかに小さくなる
    Bubble,
    /// カーソル付近は同じ大きさで、端だけ小さくなる
    Plateau,
    /// カーソルの下のアイコンだけが大きくなる
    Flat,
}

impl ZoomStyle {
    pub const ALL: [ZoomStyle; 3] = [ZoomStyle::Bubble, ZoomStyle::Plateau, ZoomStyle::Flat];

    pub fn key(self) -> &'static str {
        match self {
            ZoomStyle::Bubble => "Bubble",
            ZoomStyle::Plateau => "Plateau",
            ZoomStyle::Flat => "Flat",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ZoomStyle::Bubble => "なだらか",
            ZoomStyle::Plateau => "両隣も大きく",
            ZoomStyle::Flat => "1個だけ",
        }
    }
}

/// 起動中のとき、ウィンドウを前面に出すか（アイテムごと）: None = 本体の設定に従う
pub fn open_running_key(v: Option<bool>) -> &'static str {
    match v {
        None => "Default",
        Some(true) => "Always",
        Some(false) => "Never",
    }
}

pub fn parse_open_running(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "always" | "1" => Some(true),
        "never" | "0" => Some(false),
        _ => None,
    }
}

/// ドックの設定を開くアイテムのパス
pub const DOCK_SETTINGS_PATH: &str = "rsdock:settings";

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub title: String,
    pub path: String,
    pub args: String,
    pub work_dir: String,
    pub icon: String,
    /// 区切り（パスを持たない）
    pub separator: bool,
    /// フォルダ（ドックの中だけのグループ。パスを持たず、中身は children）
    pub folder: bool,
    pub children: Vec<Item>,
    /// 起動するときのウィンドウの状態
    pub run: RunMode,
    /// 起動中のとき、ウィンドウを前面に出すか（None = 本体の設定に従う）
    pub open_running: Option<bool>,
    /// アイコンの見た目の調整（大きさ・余白・位置）
    pub adj: IconAdjust,
    /// アイコンの画像のうち、使う範囲
    pub crop: IconCrop,
    /// このバージョンが知らないキーと、利用者が書いたコメント（保存するときにそのまま残す）
    pub extra: Vec<String>,
    /// 解釈できない値などの、元の行
    pub kept: Vec<Kept>,
}

/// アイテムごとのアイコンの調整。余白と位置は、ドックのアイコンサイズのときの px（ズームなどでは同じ割合で変わる）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconAdjust {
    /// 拡大率（%）
    pub scale: i32,
    /// 余白（px）。正でアイコンを内側へ縮め、負で外へ広げる（余白の多いアイコンを大きく見せる）
    pub margin: i32,
    /// 位置（px）。正で右・下へ
    pub dx: i32,
    pub dy: i32,
}

impl Default for IconAdjust {
    fn default() -> Self {
        IconAdjust { scale: 100, margin: 0, dx: 0, dy: 0 }
    }
}

impl IconAdjust {
    pub fn is_default(&self) -> bool {
        *self == IconAdjust::default()
    }

    pub fn clamp(&mut self) {
        self.scale = lim::c(self.scale, lim::ADJ_SCALE);
        self.margin = lim::c(self.margin, lim::ADJ_MARGIN);
        self.dx = lim::c(self.dx, lim::ADJ_POS);
        self.dy = lim::c(self.dy, lim::ADJ_POS);
    }
}

/// アイコンの画像のうち使う範囲と、その外側に付ける余白（どちらも 左, 上, 右, 下）。画像を収めた正方形を 1000 とした
/// 0.1% 単位で持つ（読み込む画像の大きさが変わっても、同じ所を指すように）。
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IconCrop {
    /// 使う範囲。画像の左上からの位置
    pub area: [i32; 4],
    /// 切り取った絵の外側に付ける余白の幅
    pub pad: [i32; 4],
}

impl Default for IconCrop {
    fn default() -> Self {
        IconCrop::new([0, 0, IconCrop::FULL, IconCrop::FULL])
    }
}

impl IconCrop {
    pub const FULL: i32 = 1000;
    /// 範囲の幅と高さの最小
    pub const MIN: i32 = 20;
    /// 1 辺に付けられる余白の最大
    pub const OUT: i32 = 200;

    pub const fn new(area: [i32; 4]) -> IconCrop {
        IconCrop { area, pad: [0; 4] }
    }

    pub fn is_default(&self) -> bool {
        *self == IconCrop::default()
    }

    /// 余白を含めた幅と高さ。これがアイコンの大きさになる。
    pub fn shape(&self) -> (f32, f32) {
        let ([l, t, r, b], [pl, pt, pr, pb]) = (self.area, self.pad);
        ((r - l + pl + pr) as f32, (b - t + pt + pb) as f32)
    }

    /// 画像の辺 `k`（左・上・右・下）から、どれだけ切り取るか。
    pub fn cut(&self, k: usize) -> i32 {
        if k < 2 { self.area[k] } else { Self::FULL - self.area[k] }
    }

    /// 辺 `k` から切り取る幅を変える。余白は変えない。
    pub fn set_cut(&mut self, k: usize, v: i32) {
        let v = v.clamp(0, Self::FULL - Self::MIN - self.cut((k + 2) % 4));
        self.area[k] = if k < 2 { v } else { Self::FULL - v };
    }

    /// 辺 `k` に付ける余白を変える。`each` でなければ 4 辺とも同じにする。
    pub fn set_pad(&mut self, k: usize, v: i32, each: bool) {
        let v = v.clamp(0, Self::OUT);
        if each {
            self.pad[k] = v;
        } else {
            self.pad = [v; 4];
        }
    }

    /// 画像の幅・高さに対する割合（左, 上, 右, 下）を囲む、いちばん小さい範囲。
    pub fn around((l, t, r, b): (f32, f32, f32, f32)) -> IconCrop {
        let span = |a: f32, b: f32| {
            let full = Self::FULL as f32;
            let (a, b) = ((a * full + 0.01).floor() as i32, (b * full - 0.01).ceil() as i32);
            let a = a.clamp(0, Self::FULL - Self::MIN);
            (a, b.clamp(a + Self::MIN, Self::FULL))
        };
        let ((l, r), (t, b)) = (span(l, r), span(t, b));
        IconCrop::new([l, t, r, b])
    }

    /// 「左,上,右,下」の 4 つの数。
    fn four(v: &str) -> Option<[i32; 4]> {
        v.split(',').map(|x| x.trim().parse().ok()).collect::<Option<Vec<i32>>>()?.try_into().ok()
    }

    /// 余白を読む。数が合わない、マイナス、大きすぎるものは None。
    fn parse_pad(v: &str) -> Option<[i32; 4]> {
        Self::four(v).filter(|p| p.iter().all(|x| (0..=Self::OUT).contains(x)))
    }

    /// 使う範囲を読む。数が合わない、画像の外、狭すぎるものは None。
    fn parse_area(v: &str) -> Option<[i32; 4]> {
        let c = Self::four(v)?;
        let ok = c.iter().all(|x| (0..=Self::FULL).contains(x)) && c[2] - c[0] >= Self::MIN && c[3] - c[1] >= Self::MIN;
        ok.then_some(c)
    }
}

impl Item {
    pub fn separator() -> Item {
        Item { title: "区切り".to_string(), separator: true, ..Default::default() }
    }

    pub fn from_path(path: &str) -> Item {
        Item { title: title_from_path(path), path: path.to_string(), ..Default::default() }
    }
}

/// 数値の設定の範囲（最小, 最大）。ini を読むときの clamp と、設定ウィンドウのスライダーで同じものを使う。
pub mod lim {
    pub type R = (i32, i32);
    pub const MONITOR: R = (0, 15);
    pub const CENTERING: R = (0, 100);
    /// ini に書ける範囲。実際の最大は、モニターの中央まで（`dock::max_offset`）
    pub const EDGE_OFFSET: R = (-64, 8192);
    pub const ICON_SIZE: R = (16, 256);
    pub const SPACING: R = (0, 64);
    pub const HIDE_DELAY: R = (0, 5000);
    pub const POPUP_DELAY: R = (0, 5000);
    pub const SLIDE_MS: R = (0, 2000);
    pub const BACKDROP_MS: R = (0, 1000);
    pub const HIGHLIGHT_MS: R = (0, 500);
    /// アイテムごとのアイコンの調整（拡大率 %、余白 px、位置 px）
    pub const ADJ_SCALE: R = (10, 400);
    pub const ADJ_MARGIN: R = (-64, 64);
    pub const ADJ_POS: R = (-128, 128);

    pub fn c(v: i32, r: R) -> i32 {
        v.clamp(r.0, r.1)
    }
}

pub fn title_from_path(path: &str) -> String {
    let p = Path::new(path);
    match p.file_stem().and_then(|s| s.to_str()) {
        Some(s) if !s.is_empty() => s.to_string(),
        _ => path.trim_end_matches(['\\', '/']).to_string(),
    }
}

#[derive(Clone, Debug)]
pub struct Config {
    // 位置
    pub monitor: i32,
    pub side: Side,
    pub centering: i32,
    pub edge_offset: i32,
    pub edge_base: EdgeBase,
    pub layering: Layering,
    // アイコン
    pub icon_size: i32,
    pub spacing: i32,
    /// カーソルを合わせたアイコンのズーム（None = テーマに従う）
    pub zoom: Option<bool>,
    /// カーソルを合わせたアイコンのハイライト（None = テーマに従う）と、切り替わる時間（ms）
    pub highlight: Option<bool>,
    pub highlight_ms: i32,
    /// ラベルを表示する（None = テーマに従う）
    pub show_labels: Option<bool>,
    pub bounce: bool,
    // 動作
    pub auto_hide: bool,
    pub hide_delay_ms: i32,
    pub popup_delay_ms: i32,
    pub slide_ms: i32,
    pub lock_items: bool,
    /// フォルダを開いたとき、ドック上のフォルダからアイコンを消す（中身が飛び出して見える）
    pub folder_eject: bool,
    /// パネルの画面全体の背景が現れる・消える時間（ms）
    pub backdrop_in_ms: i32,
    pub backdrop_out_ms: i32,
    /// パネルの画面全体の背景を出している間、ドックを背景の上に出す（None = テーマに従う）
    pub panel_dock_above: Option<bool>,
    /// 設定ウィンドウやメニューの配色
    pub ui_theme: UiTheme,
    /// アニメーションの 1 秒あたりのコマ数の上限（0 = モニターの更新に合わせる）
    pub frame_limit: u32,
    /// フォルダの表示形式（None = テーマに従う）
    pub folder_view: Option<FolderView>,
    /// 起動中のアプリケーションのインジケータを表示する（None = テーマに従う）
    pub show_running: Option<bool>,
    /// 画面全体を覆うウィンドウ（全画面のゲームなど）のプロセスには、起動中かどうかを問い合わせない
    pub skip_fullscreen_scan: bool,
    /// タスクトレイにアイコンを出す
    pub tray_icon: bool,
    /// 全画面のアプリが同じモニターの前面にある間、ドックを隠して処理も止める
    pub hide_fullscreen: bool,
    /// 全画面でなくても隠す相手（実行ファイル名を ; で区切る）
    pub hide_apps: String,
    /// 色の選択で最後に使った色（新しい順、`RECENT_COLORS` 個まで）
    pub recent_colors: Vec<u32>,
    /// 起動中のアプリケーションを開く（新しく起動せず、ウィンドウを前面に出す）
    pub open_running: bool,
    /// 表示を切り替えるホットキー（空なら使わない）
    pub hotkey: String,
    /// アイコンの設定で一覧にする画像のフォルダ（空ならデータのフォルダの icons）
    pub icon_folder: String,
    /// テーマ名（空なら読んだときに「標準」にする）。themes\<名前>\theme.ini
    pub theme: String,
    pub items: Vec<Item>,
    /// [Dock] の前にある、利用者が書いたコメント
    pub extra_head: Vec<String>,
    /// [Dock] の、このバージョンが知らないキーと利用者のコメント
    pub extra_dock: Vec<String>,
    /// このバージョンが知らないセクション（見出しの行から、次の見出しの前まで）
    pub extra_sections: Vec<Vec<String>>,
    /// [Dock] の、解釈できない値などの元の行
    kept_dock: Vec<Kept>,
    /// 読んでいる途中の、以前の書き方のキー（読み終えたら移行して空にする）
    legacy: Legacy,
}

/// 以前の書き方（UseThemeRec と、ShowLabels などの個別の値）。
#[derive(Clone, Debug, Default)]
struct Legacy {
    use_rec: Option<bool>,
    labels: Option<bool>,
    running: Option<bool>,
    dock_above: Option<bool>,
    view: Option<Option<FolderView>>,
    /// Zoom=（ズームのオン／オフ）と、今の書き方の ZoomMode を読んだか
    zoom_on: Option<bool>,
    zoom_mode: bool,
    /// 今の書き方のキーを読んだか（ラベル、インジケータ、ドック、形式）
    new: [bool; 4],
}

/// テーマに従う / オン / オフ の 3 択（Theme・1・0）。
fn parse_tri(v: &str) -> Option<Option<bool>> {
    if v.trim().eq_ignore_ascii_case("theme") {
        Some(None)
    } else {
        parse_bool(v).map(Some)
    }
}

fn tri(v: Option<bool>) -> &'static str {
    match v {
        None => "Theme",
        Some(true) => "1",
        Some(false) => "0",
    }
}

impl Default for Config {
    fn default() -> Self {
        Config {
            monitor: 0,
            side: Side::Bottom,
            centering: 50,
            edge_offset: 0,
            edge_base: EdgeBase::Screen,
            layering: Layering::TopMost,
            icon_size: 48,
            spacing: 6,
            zoom: None,
            highlight: None,
            highlight_ms: 100,
            show_labels: None,
            bounce: true,
            auto_hide: false,
            hide_delay_ms: 500,
            popup_delay_ms: 150,
            slide_ms: 200,
            lock_items: false,
            folder_eject: true,
            backdrop_in_ms: 260,
            backdrop_out_ms: 180,
            panel_dock_above: None,
            ui_theme: UiTheme::System,
            frame_limit: 0,
            folder_view: None,
            show_running: None,
            skip_fullscreen_scan: true,
            tray_icon: true,
            hide_fullscreen: true,
            hide_apps: String::new(),
            recent_colors: Vec::new(),
            open_running: true,
            hotkey: "Ctrl+Alt+R".to_string(),
            icon_folder: String::new(),
            theme: crate::theme::BUILTIN.to_string(),
            items: default_items(),
            extra_head: Vec::new(),
            extra_dock: Vec::new(),
            extra_sections: Vec::new(),
            kept_dock: Vec::new(),
            legacy: Legacy::default(),
        }
    }
}

fn default_items() -> Vec<Item> {
    let mk = |t: &str, p: &str| Item { title: t.into(), path: p.into(), ..Default::default() };
    vec![
        mk("PC", "::{20D04FE0-3AEA-1069-A2D8-08002B30309D}"),
        mk("エクスプローラー", "%WINDIR%\\explorer.exe"),
        mk("ドキュメント", "shell:Personal"),
        mk("メモ帳", "%WINDIR%\\System32\\notepad.exe"),
        mk("コマンド プロンプト", "%WINDIR%\\System32\\cmd.exe"),
        mk("コントロール パネル", "shell:ControlPanelFolder"),
        mk("ごみ箱", "shell:RecycleBinFolder"),
    ]
}

pub(crate) fn parse_bool(v: &str) -> Option<bool> {
    match v.trim().to_ascii_lowercase().as_str() {
        "1" | "true" | "yes" | "on" => Some(true),
        "0" | "false" | "no" | "off" => Some(false),
        _ => None,
    }
}

/// 覚えておく最近の色の数
pub const RECENT_COLORS: usize = 5;

pub(crate) fn parse_color(v: &str) -> Option<u32> {
    let s = v.trim().trim_start_matches('#');
    if s.len() != 6 {
        return None;
    }
    u32::from_str_radix(s, 16).ok()
}

/// こちらが設定ファイルに書くコメント（読むときに、利用者のコメントと見分ける）。
fn generated_comments() -> &'static std::collections::HashSet<String> {
    static SET: std::sync::OnceLock<std::collections::HashSet<String>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        // すべての種類のコメントが出る設定を作って書き、そのコメントを集める
        let mut c = Config::default();
        c.items[0].adj.scale = 120;
        c.items[0].crop = IconCrop { area: [100, 0, 1000, 1000], pad: [100; 4] };
        c.items.push(Item { folder: true, children: vec![Item::from_path("x")], ..Default::default() });
        c.items.push(Item::separator());
        let mut set: std::collections::HashSet<String> = c.render(None).lines().filter(|l| l.starts_with(';')).map(String::from).collect();
        // 以前のバージョンが書いていたコメント。説明を変えたら、前の文をここに足す（足さないと、利用者のコメントとして二重に残る）
        for old in [
            "; rocketdock-rs の設定ファイル（UTF-8）",
            "; 端からのオフセット（画面の端から背景の外側までの距離、-64〜512 px）",
            "; 中央揃え（辺に沿った位置、0〜100 %）",
            "; 端からのオフセット（画面の端から背景の外側までの距離、-64 px 〜 モニターの中央まで）",
            "; オフセットの基準: Screen（モニターの端） / WorkArea（タスクバーを除いた作業領域の端）",
            "; 重なり順: TopMost / Normal / Bottom",
            "; カーソルを合わせたアイコンのハイライト: Theme（テーマに従う） / 1（付ける） / 0（付けない）。HighlightMs は切り替わる時間（0〜500 ms）",
            "; ズーム: Theme（テーマに従う） / 1（ズームする） / 0（ズームしない）",
            "; 起動中のアプリケーションのインジケータ: Theme（テーマに従う） / 1（表示する） / 0（表示しない）",
            "; 起動中のアプリケーションを開く（起動中ならウィンドウを前面に出す）",
            "; アイコンの設定で一覧にする画像のフォルダ（空ならデータのフォルダの icons）",
            "; フォルダを開いたとき、ドック上のフォルダからアイコンを消す",
            "; 設定ウィンドウやメニューの配色: System（Windows に合わせる） / Light / Dark",
            "; アニメーションの 1 秒あたりのコマ数の上限（0 = モニターの更新に合わせる）",
            "; テーマ（themes フォルダ内のフォルダ名。空なら標準）",
            "; 長さはすべて 96DPI 基準の px。ドックの右クリックメニュー「設定を再読み込み」で反映されます。",
            "; 起動: Normal / Maximized / Minimized",
            "; 起動中を開く: Default（グローバル設定の使用） / Always / Never",
            "; アイコンの調整: 拡大率（%）、余白（正で縮め、負で広げる px）、位置（正で右・下 px）",
        ] {
            set.insert(old.to_string());
        }
        // 選択肢の名前が「テーマの標準」だったときのコメント
        let old: Vec<String> = set.iter().filter(|l| l.contains("テーマに従う")).map(|l| l.replace("テーマに従う", "テーマの標準")).collect();
        set.extend(old);
        // 「テーマの標準」より前のコメント
        for old in [
            "; マウスが乗っていないアイコンの不透明度（10〜100 %）",
            "; ズームしたときの大きさ（アイコンサイズに対する割合、100〜300 %）",
            "; ズームが及ぶ範囲（アイコン何個分か、2〜12）",
            "; ズームにかかる時間（ms）",
            "; ズームの形: Bubble（バブル） / Plateau（水平） / Flat（フラット）",
            "; ズームしたアイコンを不透明にする",
            "; テーマのおすすめ（ShowLabels・ShowRunning・FolderView）を使う。1 なら、その 3 つはテーマに従う",
            "; フォルダの表示形式の既定値: List（縦に展開） / Balloon（吹き出し） / Grid（Android 風）",
            "; フォルダの表示形式の既定値: List（縦に展開） / Balloon（吹き出し） / Grid（パネル）",
            "; 特殊なアクションを表示する（右クリックにエクスプローラーのメニュー）",
            "; 表示形式: Default（既定） / List / Balloon / Grid",
            "; 起動中のアプリケーションのインジケータ",
            "; 全画面のウィンドウ（ゲームなど）のプロセスには、起動中かどうかを問い合わせない",
            "; テーマのおすすめ（ShowLabels・ShowRunning・FolderView・PanelDockAbove）を使う。1 なら、それらはテーマに従う",
            "; フォルダの表示形式: Theme（テーマのおすすめ） / List（縦に展開） / Balloon（吹き出し） / Grid（パネル）",
        ] {
            set.insert(old.to_string());
        }
        set
    })
}

/// 設定ファイルを読んだ結果。
#[derive(Clone, Debug, PartialEq)]
pub enum LoadState {
    /// ファイルが無い（初期値で作ってよい）
    Missing,
    Ok,
    /// 読めない・文字コードが違う・中身が設定に見えない。上書きしてはいけない（理由）
    Unreadable(String),
}

/// 設定ファイルのバイト列を文字列にする。UTF-8（BOM あり・なし）と、BOM 付きの UTF-16 を読む。
/// それ以外（Shift_JIS など）は、化けた内容で上書きしないよう Err にする。
pub fn decode_text(bytes: &[u8]) -> Result<String, String> {
    if let Some(b) = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]) {
        return String::from_utf8(b.to_vec()).map_err(|_| "UTF-8 として読めない部分があります".to_string());
    }
    let utf16 = |b: &[u8], le: bool| -> Result<String, String> {
        if !b.len().is_multiple_of(2) {
            return Err("UTF-16 の長さが合いません".into());
        }
        let (pairs, _) = b.as_chunks::<2>();
        let units: Vec<u16> = pairs.iter().map(|c| if le { u16::from_le_bytes(*c) } else { u16::from_be_bytes(*c) }).collect();
        String::from_utf16(&units).map_err(|_| "UTF-16 として読めない部分があります".to_string())
    };
    if let Some(b) = bytes.strip_prefix(&[0xFF, 0xFE]) {
        return utf16(b, true);
    }
    if let Some(b) = bytes.strip_prefix(&[0xFE, 0xFF]) {
        return utf16(b, false);
    }
    // BOM の無い UTF-16 は、ゼロのバイトが多い
    if bytes.len() >= 4 && bytes.iter().filter(|b| **b == 0).count() * 4 >= bytes.len() {
        return Err("文字コードが違う可能性があります。UTF-8 で保存し直してください".into());
    }
    String::from_utf8(bytes.to_vec()).map_err(|_| "UTF-8 ではありません（Shift_JIS などで保存された可能性があります）".to_string())
}

/// ini に書く値。前後の空白・改行を含む値と、`!"` で始まる値は `!"…"` の形でエスケープする。
pub fn ini_value(v: &str) -> String {
    let needs = v != v.trim() || v.contains(['\n', '\r', '\t']) || v.starts_with("!\"");
    if !needs {
        return v.to_string();
    }
    let mut s = String::from("!\"");
    for ch in v.chars() {
        match ch {
            '\\' => s.push_str("\\\\"),
            '"' => s.push_str("\\\""),
            '\n' => s.push_str("\\n"),
            '\r' => s.push_str("\\r"),
            '\t' => s.push_str("\\t"),
            c => s.push(c),
        }
    }
    s.push('"');
    s
}

/// `ini_value` の逆。エスケープされていない値はそのまま返す。
pub fn ini_unescape(v: &str) -> String {
    let Some(inner) = v.strip_prefix("!\"").and_then(|s| s.strip_suffix('"')) else { return v.to_string() };
    let mut out = String::new();
    let mut it = inner.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('n') => out.push('\n'),
            Some('r') => out.push('\r'),
            Some('t') => out.push('\t'),
            Some(o) => out.push(o),
            None => out.push('\\'),
        }
    }
    out
}

impl Config {
    /// 設定ファイルを読む。読めないときは初期値と `Unreadable` を返す（呼び出し側は保存してはいけない）。
    pub fn load(path: &Path) -> (Config, LoadState) {
        let bytes = match std::fs::read(path) {
            Ok(b) => b,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return (Config::default(), LoadState::Missing),
            Err(e) => return (Config::default(), LoadState::Unreadable(format!("読み込めません: {e}"))),
        };
        let text = match decode_text(&bytes) {
            Ok(t) => t,
            Err(e) => return (Config::default(), LoadState::Unreadable(e)),
        };
        let (c, recognized) = Config::parse_checked(&text);
        if !recognized && !text.trim().is_empty() {
            return (Config::default(), LoadState::Unreadable("設定の見出し（[Dock] など）が見つかりません".into()));
        }
        (c, LoadState::Ok)
    }

    #[cfg(test)]
    pub fn parse(text: &str) -> Config {
        Config::parse_checked(text).0
    }

    /// 読んで、設定の見出し（[Dock]・アイテム）が 1 つでもあったかを返す。
    pub fn parse_checked(text: &str) -> (Config, bool) {
        let (mut c, known) = Config::read(text);
        // 元の行を戻して書いたものが、同じ値に読めることを確かめる（以前の書き方と混ざっていると変わることがある）
        let any = !c.kept_dock.is_empty() || c.items.iter().any(|it| !it.kept.is_empty() || it.children.iter().any(|ch| !ch.kept.is_empty()));
        if !any {
            return (c, known);
        }
        let plain = c.render(None);
        if Config::read(&c.to_ini()).0.render(None) != plain {
            c.each_kept(|k| inikeep::write_both(k));
            if Config::read(&c.to_ini()).0.render(None) != plain {
                debug_assert!(false, "元の行を残すと値が変わる:\n{text}");
                c.each_kept(|k| k.clear());
            }
        }
        (c, known)
    }

    fn each_kept(&mut self, f: impl Fn(&mut Vec<Kept>)) {
        f(&mut self.kept_dock);
        for it in &mut self.items {
            f(&mut it.kept);
            it.children.iter_mut().for_each(|ch| f(&mut ch.kept));
        }
    }

    fn read(text: &str) -> (Config, bool) {
        let mut c = Config { items: Vec::new(), ..Config::default() };
        let mut section = String::new();
        // キーを書き込む先: 0 = なし、1 = 最後のアイテム、2 = 最後のフォルダの最後の中身
        let mut target = 0;
        let mut have_dock = false;
        let mut have_items = false;
        // 知らないセクションの中にいるとき、その行を集める
        let mut unknown: Option<Vec<String>> = None;
        for raw in text.lines() {
            let line = raw.trim().trim_start_matches('\u{feff}').trim();
            let head = inikeep::header(line);
            let is_header = head.is_some();
            if let Some(sec) = unknown.as_mut() {
                if !is_header {
                    sec.push(raw.trim_end().to_string());
                    continue;
                }
                let mut sec = unknown.take().unwrap_or_default();
                while sec.last().is_some_and(|l| l.trim().is_empty()) {
                    sec.pop();
                }
                c.extra_sections.push(sec);
            }
            if line.is_empty() {
                continue;
            }
            if inikeep::broken_header(line) {
                // 見出しの書き間違い。続くキーで直前のアイテムを書き換えないよう、知らないセクションとして残す
                section = String::from("?");
                target = 0;
                unknown = Some(vec![line.to_string()]);
                continue;
            }
            // 見出しの後ろのコメントも、そのセクションのコメントとして残す
            let mut line = line;
            if let Some((name, memo)) = head {
                section = name.to_ascii_lowercase();
                target = 0;
                match section.as_str() {
                    "dock" => have_dock = true,
                    "item" => {
                        have_items = true;
                        c.items.push(Item::default());
                        target = 1;
                    }
                    "folder" => {
                        have_items = true;
                        c.items.push(Item { folder: true, ..Default::default() });
                        target = 1;
                    }
                    "folderitem" => {
                        have_items = true;
                        match c.items.last_mut() {
                            Some(f) if f.folder => {
                                f.children.push(Item::default());
                                target = 2;
                            }
                            _ => {
                                // フォルダの外にあれば、ふつうのアイテムとして扱う
                                c.items.push(Item::default());
                                target = 1;
                            }
                        }
                    }
                    _ => {
                        unknown = Some(vec![line.to_string()]);
                        continue;
                    }
                }
                if memo.is_empty() {
                    continue;
                }
                line = memo;
            }
            // コメントと、キーの形をしていない行
            if line.starts_with(';') || line.starts_with('#') || !line.contains('=') {
                // 利用者のコメントを、いまのセクションに付けて残す（こちらが書くコメントは除く）
                if generated_comments().contains(line) {
                    continue;
                }
                let keep = line.to_string();
                match (section.as_str(), target) {
                    ("", _) => c.extra_head.push(keep),
                    ("dock", _) => c.extra_dock.push(keep),
                    (_, 1) => {
                        if let Some(it) = c.items.last_mut() {
                            it.extra.push(keep);
                        }
                    }
                    (_, 2) => {
                        if let Some(ch) = c.items.last_mut().and_then(|f| f.children.last_mut()) {
                            ch.extra.push(keep);
                        }
                    }
                    _ => {}
                }
                continue;
            }
            let Some((k, v)) = line.split_once('=') else { continue };
            let k = k.trim().to_ascii_lowercase();
            let v = &ini_unescape(v.trim());
            let v = v.as_str();
            if section == "dock" {
                match c.set_key(&k, v) {
                    None => c.extra_dock.push(line.to_string()),
                    // 文字列の項目は、どんな値も読める
                    Some(_) if matches!(k.as_str(), "hideapps" | "hotkey" | "iconfolder" | "theme") => {}
                    Some(ok) => inikeep::note(&mut c.kept_dock, &k, line, !ok),
                }
                continue;
            }
            if section.is_empty() {
                // 見出しより前にあるキー
                c.extra_head.push(line.to_string());
                continue;
            }
            let it = match target {
                1 => c.items.last_mut(),
                2 => c.items.last_mut().and_then(|f| f.children.last_mut()),
                _ => None,
            };
            if let Some(it) = it {
                let bad = match k.as_str() {
                    "run" => Some(!RunMode::ALL.iter().any(|x| x.key().eq_ignore_ascii_case(v))),
                    "openrunning" => Some(parse_open_running(v).is_none() && !v.eq_ignore_ascii_case("default")),
                    "iconscale" | "iconmargin" | "iconx" | "icony" => Some(v.trim().parse::<i32>().is_err()),
                    "iconcrop" => Some(IconCrop::parse_area(v).is_none()),
                    "iconpad" => Some(IconCrop::parse_pad(v).is_none()),
                    "separator" => Some(parse_bool(v).is_none()),
                    _ => None,
                };
                if let Some(bad) = bad {
                    inikeep::note(&mut it.kept, &k, line, bad);
                }
                match k.as_str() {
                    "title" => it.title = v.to_string(),
                    "path" => it.path = v.to_string(),
                    "args" => it.args = v.to_string(),
                    "workdir" => it.work_dir = v.to_string(),
                    "icon" => it.icon = v.to_string(),
                    "run" => it.run = RunMode::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)).copied().unwrap_or_default(),
                    "openrunning" => it.open_running = parse_open_running(v),
                    "iconscale" => it.adj.scale = v.trim().parse().unwrap_or(100),
                    "iconmargin" => it.adj.margin = v.trim().parse().unwrap_or(0),
                    "iconx" => it.adj.dx = v.trim().parse().unwrap_or(0),
                    "icony" => it.adj.dy = v.trim().parse().unwrap_or(0),
                    "iconcrop" => it.crop.area = IconCrop::parse_area(v).unwrap_or(IconCrop::default().area),
                    "iconpad" => it.crop.pad = IconCrop::parse_pad(v).unwrap_or_default(),
                    "separator" => it.separator = parse_bool(v).unwrap_or(false),
                    _ => it.extra.push(line.to_string()),
                }
            }
        }
        if let Some(mut sec) = unknown.take() {
            while sec.last().is_some_and(|l| l.trim().is_empty()) {
                sec.pop();
            }
            c.extra_sections.push(sec);
        }
        // 中身の無いアイテムは捨てる（区切りとフォルダ、空白のアイコンは残す）
        let has = |it: &Item| !it.path.trim().is_empty() || !it.title.trim().is_empty() || !it.icon.trim().is_empty();
        // （読めない内容があれば、捨てずに末尾のセクションとして残す）
        let mut lost: Vec<Vec<String>> = Vec::new();
        let mut empty = |it: &Item| {
            let keep: Vec<String> = inikeep::bad_lines(&it.kept).chain(&it.extra).cloned().collect();
            if !keep.is_empty() {
                lost.push(std::iter::once("[Item]".to_string()).chain(keep).collect());
            }
            false
        };
        for it in c.items.iter_mut().filter(|it| it.folder && !it.separator) {
            it.children.retain(|ch| ch.separator || has(ch) || empty(ch));
        }
        c.items.retain(|it| it.separator || it.folder || has(it) || empty(it));
        c.extra_sections.append(&mut lost);
        let sep = |it: &mut Item| {
            let (extra, kept) = (std::mem::take(&mut it.extra), std::mem::take(&mut it.kept));
            *it = Item { extra, kept, ..Item::separator() };
        };
        for it in &mut c.items {
            if it.separator {
                sep(it);
            } else if it.folder {
                for ch in &mut it.children {
                    if ch.separator {
                        sep(ch);
                    } else if ch.title.trim().is_empty() {
                        ch.title = title_from_path(&ch.path);
                    }
                }
                // フォルダの名前は空欄のままにできる（開いたときにフォルダ名を出さない）
            } else if it.title.trim().is_empty() {
                it.title = title_from_path(&it.path);
            }
        }
        if !have_dock && !have_items {
            c.items = default_items();
        }
        c.migrate();
        c.clamp();
        let text = c.dock_text();
        inikeep::settle(&mut c.kept_dock, &text);
        for it in &mut c.items {
            for ch in &mut it.children {
                let text = item_text("FolderItem", ch);
                inikeep::settle(&mut ch.kept, &text);
            }
            let text = item_text("Item", it);
            inikeep::settle(&mut it.kept, &text);
        }
        (c, have_dock || have_items)
    }

    /// 以前の書き方を、項目ごとの「テーマに従う / 個別の値」にする。今の書き方のキーがあればそちらを使う。
    /// UseThemeRec=1（または無し）なら 4 項目すべて「テーマに従う」、UseThemeRec=0 なら以前の個別の値。
    fn migrate(&mut self) {
        let lg = std::mem::take(&mut self.legacy);
        let own = lg.use_rec == Some(false);
        // 以前の Zoom=1 は既定の値だったので「テーマに従う」、Zoom=0 は自分で切ったものとしてオフのままにする
        if !lg.zoom_mode {
            self.zoom = lg.zoom_on.filter(|on| !on);
        }
        if !lg.new[0] {
            self.show_labels = own.then(|| lg.labels.unwrap_or(true));
        }
        if !lg.new[1] {
            self.show_running = own.then(|| lg.running.unwrap_or(true));
        }
        if !lg.new[2] {
            self.panel_dock_above = own.then(|| lg.dock_above.unwrap_or(true));
        }
        if !lg.new[3] {
            self.folder_view = if own { lg.view.flatten() } else { None };
        }
    }

    /// [Dock] のキーを読む。このバージョンが知らないキーなら None、値を解釈できたかを Some で返す。
    fn set_key(&mut self, k: &str, v: &str) -> Option<bool> {
        let int = |v: &str| v.trim().parse::<i32>().ok();
        let done = match k {
            "monitor" => int(v).map(|x| self.monitor = x),
            "side" => Side::ALL.iter().find(|s| s.key().eq_ignore_ascii_case(v)).map(|s| self.side = *s),
            "centering" => int(v).map(|x| self.centering = x),
            "edgeoffset" => int(v).map(|x| self.edge_offset = x),
            "edgebase" => EdgeBase::ALL.iter().find(|s| s.key().eq_ignore_ascii_case(v)).map(|s| self.edge_base = *s),
            "layering" => Layering::ALL.iter().find(|s| s.key().eq_ignore_ascii_case(v)).map(|s| self.layering = *s),
            "iconsize" => int(v).map(|x| self.icon_size = x),
            "spacing" => int(v).map(|x| self.spacing = x),
            // テーマへ移した項目。読まずに、次の保存で消す
            "labelsize" | "iconopacity" | "zoompercent" | "zoomsize" | "zoomwidth" | "zoomms" | "zoomstyle" | "zoomopaque" => Some(()),
            // 以前の書き方（読むだけ）
            "zoom" => parse_bool(v).map(|x| self.legacy.zoom_on = Some(x)),
            "zoommode" => parse_tri(v).map(|x| {
                self.zoom = x;
                self.legacy.zoom_mode = true;
            }),
            "highlightmode" => parse_tri(v).map(|x| self.highlight = x),
            "highlightms" => int(v).map(|x| self.highlight_ms = x),
            // 以前の書き方（読むだけ）
            "showlabels" => parse_bool(v).map(|x| self.legacy.labels = Some(x)),
            "labelmode" => parse_tri(v).map(|x| {
                self.show_labels = x;
                self.legacy.new[0] = true;
            }),
            "bounce" => parse_bool(v).map(|x| self.bounce = x),
            "autohide" => parse_bool(v).map(|x| self.auto_hide = x),
            "hidedelayms" => int(v).map(|x| self.hide_delay_ms = x),
            "popupdelayms" => int(v).map(|x| self.popup_delay_ms = x),
            "slidems" => int(v).map(|x| self.slide_ms = x),
            "lockitems" => parse_bool(v).map(|x| self.lock_items = x),
            "showrunning" => parse_bool(v).map(|x| self.legacy.running = Some(x)),
            "indicatormode" => parse_tri(v).map(|x| {
                self.show_running = x;
                self.legacy.new[1] = true;
            }),
            "skipfullscreenscan" => parse_bool(v).map(|x| self.skip_fullscreen_scan = x),
            "trayicon" => parse_bool(v).map(|x| self.tray_icon = x),
            "hidefullscreen" => parse_bool(v).map(|x| self.hide_fullscreen = x),
            "hideapps" => {
                self.hide_apps = v.to_string();
                Some(())
            }
            "recentcolors" => v.split(';').map(str::trim).filter(|x| !x.is_empty()).map(parse_color).collect::<Option<Vec<u32>>>().map(|mut x| {
                x.truncate(RECENT_COLORS);
                self.recent_colors = x;
            }),
            "openrunning" => parse_bool(v).map(|x| self.open_running = x),
            "hotkey" => {
                self.hotkey = v.to_string();
                Some(())
            }
            "iconfolder" => {
                self.icon_folder = v.to_string();
                Some(())
            }
            "backdropinms" => int(v).map(|x| self.backdrop_in_ms = x),
            "backdropoutms" => int(v).map(|x| self.backdrop_out_ms = x),
            "foldereject" => parse_bool(v).map(|x| self.folder_eject = x),
            "paneldockabove" => parse_bool(v).map(|x| self.legacy.dock_above = Some(x)),
            "usethemerec" => parse_bool(v).map(|x| self.legacy.use_rec = Some(x)),
            "dockabovemode" => parse_tri(v).map(|x| {
                self.panel_dock_above = x;
                self.legacy.new[2] = true;
            }),
            "foldermode" => {
                self.folder_view = FolderView::ALL.iter().find(|s| s.key().eq_ignore_ascii_case(v)).copied();
                self.legacy.new[3] = true;
                Some(())
            }
            "folderview" => {
                self.legacy.view = Some(FolderView::ALL.iter().find(|s| s.key().eq_ignore_ascii_case(v)).copied());
                Some(())
            }
            "framelimit" => v.trim().parse::<u32>().ok().map(|x| self.frame_limit = x.min(1000)),
            "uitheme" => UiTheme::ALL.iter().find(|s| s.key().eq_ignore_ascii_case(v)).map(|s| self.ui_theme = *s),
            "theme" => {
                self.theme = v.to_string();
                Some(())
            }
            _ => return None,
        };
        Some(done.is_some())
    }

    /// 使った色を、最近の色の先頭に入れる。
    pub fn use_color(&mut self, rgb: u32) {
        self.recent_colors.retain(|c| *c != rgb);
        self.recent_colors.insert(0, rgb);
        self.recent_colors.truncate(RECENT_COLORS);
    }

    pub fn clamp(&mut self) {
        use lim::c;
        if self.theme.trim().is_empty() {
            self.theme = crate::theme::BUILTIN.to_string();
        }
        self.monitor = c(self.monitor, lim::MONITOR);
        self.centering = c(self.centering, lim::CENTERING);
        self.edge_offset = c(self.edge_offset, lim::EDGE_OFFSET);
        self.icon_size = c(self.icon_size, lim::ICON_SIZE);
        self.spacing = c(self.spacing, lim::SPACING);
        self.highlight_ms = c(self.highlight_ms, lim::HIGHLIGHT_MS);
        self.hide_delay_ms = c(self.hide_delay_ms, lim::HIDE_DELAY);
        self.popup_delay_ms = c(self.popup_delay_ms, lim::POPUP_DELAY);
        self.slide_ms = c(self.slide_ms, lim::SLIDE_MS);
        self.backdrop_in_ms = c(self.backdrop_in_ms, lim::BACKDROP_MS);
        self.backdrop_out_ms = c(self.backdrop_out_ms, lim::BACKDROP_MS);
        self.theme = self.theme.trim().to_string();
        // アイテムごとのアイコンの調整（どこから来た値でも範囲に収める）
        for it in &mut self.items {
            it.adj.clamp();
            for ch in &mut it.children {
                ch.adj.clamp();
            }
        }
    }

    pub fn to_ini(&self) -> String {
        // まずこちらが書く形だけを作り、そのコメントを集める（利用者のコメントと重ねて書かないため）
        let base = self.render(None);
        let gen: std::collections::HashSet<&str> = base.lines().filter(|l| l.starts_with(';')).collect();
        self.render(Some(&gen))
    }

    /// こちらが書く [Dock]（知らないキーなどは含まない）。
    fn dock_text(&self) -> String {
        let b = |x: bool| if x { "1" } else { "0" };
        let mut s = String::new();
        let _ = writeln!(s, "[Dock]");
        let _ = writeln!(s, "; モニター番号（0 = プライマリ）");
        let _ = writeln!(s, "Monitor={}", self.monitor);
        let _ = writeln!(s, "; 画面の位置: Top / Bottom / Left / Right");
        let _ = writeln!(s, "Side={}", self.side.key());
        let _ = writeln!(s, "; 画面の端に沿った位置（0〜100 %。50 で中央）");
        let _ = writeln!(s, "Centering={}", self.centering);
        let _ = writeln!(s, "; 端からのオフセット（画面の端からドックの背景までの距離、-64 px 〜 画面の中央まで）");
        let _ = writeln!(s, "EdgeOffset={}", self.edge_offset);
        let _ = writeln!(s, "; オフセットの基準: Screen（画面の端から） / WorkArea（タスクバーを除いた端から）");
        let _ = writeln!(s, "EdgeBase={}", self.edge_base.key());
        let _ = writeln!(s, "; 重なり順: TopMost（常に手前） / Normal（通常） / Bottom（常に奥）");
        let _ = writeln!(s, "Layering={}", self.layering.key());
        let _ = writeln!(s, "IconSize={}", self.icon_size);
        let _ = writeln!(s, "Spacing={}", self.spacing);
        let _ = writeln!(s, "; カーソルを乗せたらハイライト: Theme（テーマに従う） / 1（付ける） / 0（付けない）。HighlightMs は切り替わる時間（0〜500 ms）");
        let _ = writeln!(s, "HighlightMode={}", tri(self.highlight));
        let _ = writeln!(s, "HighlightMs={}", self.highlight_ms);
        let _ = writeln!(s, "; カーソルを乗せたら拡大: Theme（テーマに従う） / 1（拡大する） / 0（拡大しない）");
        let _ = writeln!(s, "ZoomMode={}", tri(self.zoom));
        let _ = writeln!(s, "; ラベルの表示: Theme（テーマに従う） / 1（表示する） / 0（表示しない）");
        let _ = writeln!(s, "LabelMode={}", tri(self.show_labels));
        let _ = writeln!(s, "Bounce={}", b(self.bounce));
        let _ = writeln!(s, "AutoHide={}", b(self.auto_hide));
        let _ = writeln!(s, "HideDelayMs={}", self.hide_delay_ms);
        let _ = writeln!(s, "PopupDelayMs={}", self.popup_delay_ms);
        let _ = writeln!(s, "SlideMs={}", self.slide_ms);
        let _ = writeln!(s, "LockItems={}", b(self.lock_items));
        let _ = writeln!(s, "; 起動中のインジケーター: Theme（テーマに従う） / 1（表示する） / 0（表示しない）");
        let _ = writeln!(s, "IndicatorMode={}", tri(self.show_running));
        let _ = writeln!(s, "; 全画面のアプリ（ゲームなど）には触れない: 1（起動中かどうかを調べず、アイコンの下の点も出さない） / 0（ドックにあるアプリなら調べて点を出す）");
        let _ = writeln!(s, "SkipFullscreenScan={}", b(self.skip_fullscreen_scan));
        let _ = writeln!(s, "; タスクトレイにアイコンを表示する");
        let _ = writeln!(s, "TrayIcon={}", b(self.tray_icon));
        let _ = writeln!(s, "; 全画面のアプリが同じモニターの前面にある間、ドックを隠して処理も止める");
        let _ = writeln!(s, "HideFullscreen={}", b(self.hide_fullscreen));
        let _ = writeln!(s, "; 全画面でなくても、前面にある間は隠すアプリ（実行ファイル名を ; で区切る。例: game.exe;video.exe）");
        let _ = writeln!(s, "HideApps={}", ini_value(&self.hide_apps));
        let _ = writeln!(s, "; 起動中ならウィンドウを前面に出す: 1 / 0（押すたびに新しく起動する）");
        let _ = writeln!(s, "OpenRunning={}", b(self.open_running));
        let _ = writeln!(s, "; 表示を切り替えるホットキー（例: Ctrl+Alt+R、Win+Shift+D。空なら使わない）");
        let _ = writeln!(s, "Hotkey={}", ini_value(&self.hotkey));
        let _ = writeln!(s, "; プロパティで一覧に出す画像のフォルダ（空ならデータのフォルダの icons）");
        let _ = writeln!(s, "IconFolder={}", ini_value(&self.icon_folder));
        let _ = writeln!(s, "; フォルダを開いている間、フォルダアイコンの中身を空にする");
        let _ = writeln!(s, "FolderEject={}", b(self.folder_eject));
        let _ = writeln!(s, "; パネルの画面全体の背景が現れる・消えるのにかかる時間（0〜1000 ms、0 ならすぐ）");
        let _ = writeln!(s, "BackdropInMs={}", self.backdrop_in_ms);
        let _ = writeln!(s, "BackdropOutMs={}", self.backdrop_out_ms);
        let _ = writeln!(s, "; パネルの画面全体の背景の上にドックを出す: Theme（テーマに従う） / 1（出す） / 0（出さない）");
        let _ = writeln!(s, "DockAboveMode={}", tri(self.panel_dock_above));
        let _ = writeln!(s, "; 設定ウィンドウ、テーマエディタ、メニューの配色: System（Windows のライト／ダークに合わせる） / Light / Dark");
        let _ = writeln!(s, "UiTheme={}", self.ui_theme.key());
        let _ = writeln!(s, "; フレームレートの上限（0 = モニターに合わせる）");
        let _ = writeln!(s, "FrameLimit={}", self.frame_limit);
        let _ = writeln!(s, "; フォルダの表示形式: Theme（テーマに従う） / List（縦に展開） / Balloon（吹き出し） / Grid（パネル）");
        let _ = writeln!(s, "FolderMode={}", self.folder_view.map(|v| v.key()).unwrap_or("Theme"));
        let _ = writeln!(s, "; テーマ（themes フォルダの中のフォルダ名。空なら「標準」）");
        let _ = writeln!(s, "Theme={}", ini_value(&self.theme));
        let _ = writeln!(s, "; 色の選択で最後に使った色（新しい順、5 個まで。例: #FF0000;#00FF00）");
        let _ = writeln!(s, "RecentColors={}", self.recent_colors.iter().map(|c| format!("#{c:06X}")).collect::<Vec<_>>().join(";"));
        s
    }

    /// `keep` が Some なら、知らないキー・利用者のコメント・知らないセクションも書く（`keep` にあるコメントは除く）。
    fn render(&self, keep: Option<&std::collections::HashSet<&str>>) -> String {
        let keeping = |text: String, kept: &[Kept]| if keep.is_some() { inikeep::restore(&text, kept) } else { text };
        let extras = |s: &mut String, lines: &[String]| {
            let Some(gen) = keep else { return };
            for l in lines {
                if !(l.starts_with(';') && gen.contains(l.as_str())) {
                    let _ = writeln!(s, "{l}");
                }
            }
        };
        let mut s = String::new();
        let _ = writeln!(s, concat!("; ", env!("CARGO_PKG_NAME"), " の設定ファイル（UTF-8）"));
        let _ = writeln!(s, "; 長さはすべて 96DPI 基準の px。直接編集したら、右クリックメニューの「ドックの設定」→「設定を再読み込み」で反映する。");
        extras(&mut s, &self.extra_head);
        let _ = writeln!(s);
        s.push_str(&keeping(self.dock_text(), &self.kept_dock));
        extras(&mut s, &self.extra_dock);
        for it in &self.items {
            s.push_str(&keeping(item_text("Item", it), &it.kept));
            extras(&mut s, &it.extra);
            for ch in it.children.iter().filter(|_| it.folder) {
                s.push_str(&keeping(item_text("FolderItem", ch), &ch.kept));
                extras(&mut s, &ch.extra);
            }
        }
        if keep.is_some() {
            for sec in &self.extra_sections {
                let _ = writeln!(s);
                for l in sec {
                    let _ = writeln!(s, "{l}");
                }
            }
        }
        s
    }
}

/// こちらが書く 1 つのアイテム。`sec` は、フォルダと区切り以外の見出し。
fn item_text(sec: &str, it: &Item) -> String {
    let mut s = String::new();
    let _ = writeln!(s);
    if it.separator {
        let _ = writeln!(s, "[{sec}]");
        let _ = writeln!(s, "Separator=1");
        return s;
    }
    if it.folder {
        let _ = writeln!(s, "; フォルダ。続く [FolderItem] が中身");
        let _ = writeln!(s, "[Folder]");
        let _ = writeln!(s, "Title={}", ini_value(&it.title));
        if !it.icon.is_empty() {
            let _ = writeln!(s, "Icon={}", ini_value(&it.icon));
        }
        if !it.args.is_empty() {
            let _ = writeln!(s, "Args={}", ini_value(&it.args));
        }
    } else {
        let _ = writeln!(s, "[{sec}]");
        let _ = writeln!(s, "Title={}", ini_value(&it.title));
        let _ = writeln!(s, "Path={}", ini_value(&it.path));
        let _ = writeln!(s, "Args={}", ini_value(&it.args));
        let _ = writeln!(s, "WorkDir={}", ini_value(&it.work_dir));
        let _ = writeln!(s, "Icon={}", ini_value(&it.icon));
        let _ = writeln!(s, "; ウィンドウの大きさ: Normal（通常） / Maximized（最大化） / Minimized（最小化）");
        let _ = writeln!(s, "Run={}", it.run.key());
        let _ = writeln!(s, "; 起動中のとき: Default（本体の設定に従う） / Always（ウィンドウを前面に出す） / Never（新しく起動する）");
        let _ = writeln!(s, "OpenRunning={}", open_running_key(it.open_running));
    }
    if !it.adj.is_default() {
        let _ = writeln!(s, "; アイコンの調整: 拡大率（%）、余白（px。プラスで小さく、マイナスで大きくなる）、位置（px。プラスで右・下）");
        let _ = writeln!(s, "IconScale={}", it.adj.scale);
        let _ = writeln!(s, "IconMargin={}", it.adj.margin);
        let _ = writeln!(s, "IconX={}", it.adj.dx);
        let _ = writeln!(s, "IconY={}", it.adj.dy);
    }
    if it.crop.area != IconCrop::default().area {
        let [l, t, r, b] = it.crop.area;
        let _ = writeln!(s, "; アイコンの切り取り: 左,上,右,下（画像の左上からの位置。0.1% 単位で 0〜1000）");
        let _ = writeln!(s, "IconCrop={l},{t},{r},{b}");
    }
    if it.crop.pad != [0; 4] {
        let [l, t, r, b] = it.crop.pad;
        let _ = writeln!(s, "; アイコンの余白: 左,上,右,下（使う範囲の外側に付ける幅。0.1% 単位で 0〜200）");
        let _ = writeln!(s, "IconPad={l},{t},{r},{b}");
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 説明を変えても、前の版が書いた説明は利用者のコメントとして残さない。利用者のコメントは残す。
    #[test]
    fn old_comments_are_replaced() {
        let text = "[Dock]\n; 中央揃え（辺に沿った位置、0〜100 %）\nCentering=40\n; ズーム: Theme（テーマの標準） / 1（ズームする） / 0（ズームしない）\nZoomMode=1\n; 私のメモ\n\n[Item]\nTitle=a\nPath=a.exe\n; 起動中を開く: Default（グローバル設定の使用） / Always / Never\nOpenRunning=Always\n";
        let c = Config::parse(text);
        let out = c.to_ini();
        assert!(out.contains("; 私のメモ") && out.contains("Centering=40") && out.contains("OpenRunning=Always"));
        for old in ["辺に沿った位置、", "ズームする", "グローバル設定"] {
            assert!(!out.contains(old), "前の説明が残った: {old}");
        }
        assert_eq!(out.matches("; 起動中のとき:").count(), 1);
    }

    /// 名前が空欄のフォルダは、保存して読み直しても空欄のまま（開いたときにフォルダ名を出さない）。
    #[test]
    fn folder_without_title() {
        let mut c = Config::default();
        c.items.truncate(2);
        let kids = c.items.clone();
        c.items = vec![Item { title: String::new(), folder: true, children: kids, ..Default::default() }];
        let back = Config::parse(&c.to_ini());
        assert_eq!(back.items.len(), 1);
        assert!(back.items[0].folder);
        assert_eq!(back.items[0].title, "");
        assert_eq!(back.items[0].children.len(), 2);
    }

    #[test]
    fn roundtrip() {
        let mut c = Config::default();
        c.side = Side::Left;
        c.edge_offset = 12;
        c.items.truncate(2);
        c.items[0].args = "--x".into();
        c.items.insert(1, Item::separator());
        c.items.push(Item {
            title: "道具".into(),
            folder: true,
            children: vec![Item::from_path("C:\\a.exe"), Item::from_path("C:\\b.exe")],
            ..Default::default()
        });
        c.folder_eject = false;
        c.backdrop_in_ms = 400;
        c.backdrop_out_ms = 0;
        c.show_labels = Some(false);
        c.folder_view = Some(FolderView::List);
        c.ui_theme = UiTheme::Dark;
        c.items[0].run = RunMode::Maximized;
        c.items[0].open_running = Some(false);
        c.items[0].adj = IconAdjust { scale: 140, margin: -6, dx: 3, dy: -4 };
        c.items[0].crop = IconCrop { area: [100, 50, 900, 950], pad: [10, 0, 30, 200] };
        c.items.push(Item { title: "空白".into(), ..Default::default() });
        c.hotkey = "Win+Shift+D".into();
        c.highlight_ms = 321;
        c.lock_items = true;
        c.show_running = Some(false);
        c.icon_folder = "D:\\icons".into();
        c.hide_fullscreen = false;
        c.tray_icon = false;
        c.hide_apps = "game.exe;動画.exe".into();
        let back = Config::parse(&c.to_ini());
        assert!(!back.hide_fullscreen);
        assert!(!back.tray_icon);
        assert_eq!(back.hide_apps, "game.exe;動画.exe");
        assert_eq!(back.side, Side::Left);
        assert_eq!(back.edge_offset, 12);
        assert_eq!(back.items, c.items);
        assert!(!back.folder_eject);
        assert_eq!((back.backdrop_in_ms, back.backdrop_out_ms), (400, 0));
        assert_eq!(back.show_labels, Some(false));
        assert_eq!(back.folder_view, Some(FolderView::List));
        assert_eq!(back.panel_dock_above, None);
        assert_eq!(back.ui_theme, UiTheme::Dark);
        assert_eq!(back.hotkey, "Win+Shift+D");
        assert_eq!(back.highlight_ms, 321);
        assert!(back.lock_items);
        assert_eq!(back.show_running, Some(false));
        assert_eq!(back.icon_folder, "D:\\icons");
    }

    #[test]
    fn empty_item_list_is_kept() {
        let c = Config::parse("[Dock]\nIconSize=40\n");
        assert!(c.items.is_empty());
        assert_eq!(c.icon_size, 40);
    }

    #[test]
    fn clamps() {
        let c = Config::parse("[Dock]\nIconSize=4\nCentering=-5\nBackdropInMs=5000\nBackdropOutMs=-1\n");
        assert_eq!((c.backdrop_in_ms, c.backdrop_out_ms), (1000, 0));
        assert_eq!(c.icon_size, 16);
        assert_eq!(c.centering, 0);
    }

    /// テーマへ移した項目は、読めない値でも、説明文と一緒に次の保存で消える。
    #[test]
    fn moved_to_theme_keys_are_dropped() {
        let text = "[Dock]\nIconSize=40\n; ズームにかかる時間（ms）\nZoomMs=abc\nZoomPercent=183\nZoomSize=256\nZoomWidth=4\nZoomStyle=Bubble\nZoomOpaque=1\nIconOpacity=100\n";
        let mut c = Config::default();
        c.items = Config::parse(text).items;
        c.icon_size = 40;
        assert_eq!(Config::parse(text).to_ini(), c.to_ini());
    }
}

#[cfg(test)]
mod safety_tests {
    use super::*;

    /// 最近の色は、同じ色なら先頭へ動かし、5 個までを覚える。
    #[test]
    fn recent_colors_keep_five() {
        let mut c = Config::default();
        for x in [1, 2, 3, 4, 5, 6, 3] {
            c.use_color(x);
        }
        assert_eq!(c.recent_colors, [3, 6, 5, 4, 2]);
        assert_eq!(Config::parse(&c.to_ini()).recent_colors, [3, 6, 5, 4, 2]);
        assert!(Config::parse("[Dock]\nRecentColors=\n").recent_colors.is_empty());
        assert_eq!(Config::parse("[Dock]\nTheme=\n").theme, "標準");
    }

    /// 以前の説明文（「テーマの標準」）は、保存すると今の説明文に置き換わる。
    #[test]
    fn old_choice_name_is_not_kept_as_user_comment() {
        let now = Config::default().to_ini();
        assert!(now.contains("Theme（テーマに従う）"));
        let old = now.replace("テーマに従う", "テーマの標準");
        assert_eq!(Config::parse(&old).to_ini(), now);
    }

    /// 知らないキー・知らないセクション・利用者のコメントは、保存しても残る。
    #[test]
    fn keeps_unknown_keys_sections_and_comments() {
        let text = "; 自分のメモ\n[Dock]\nIconSize=40\nFutureKey=abc\n; dock のメモ\n\n[Item]\nTitle=A\nPath=C:\\a.exe\nFutureItemKey=1\n; item のメモ\n\n[Future]\nX=1\n; future のメモ\n";
        let c = Config::parse(text);
        let out = c.to_ini();
        for want in ["; 自分のメモ", "FutureKey=abc", "; dock のメモ", "FutureItemKey=1", "; item のメモ", "[Future]", "X=1", "; future のメモ"] {
            assert!(out.contains(want), "{want} が消えた:\n{out}");
        }
        // 読み直して書いても同じ（こちらのコメントが重ならない）
        assert_eq!(Config::parse(&out).to_ini(), out);
    }

    /// 解釈できない値・範囲の外の値は、その項目を変えない限り元の行のまま残る。変えたら新しい値になる。
    #[test]
    fn keeps_values_it_cannot_read() {
        let text = "[Dock]\nSide=Botton\nIconSize=9999\nLabelMode=Maybe\nLabelSize=大\nFolderMode=Spiral\n区切りの無い行\n\n[Item]\nTitle=A\nPath=C:\\a.exe\nRun=Tiny\nIconScale=abc\nOpenRunning=Often\n\n[Item]\nSeparator=maybe\n";
        let mut c = Config::parse(text);
        assert_eq!((c.side, c.icon_size, c.items.len()), (Side::Bottom, 256, 1));
        let out = c.to_ini();
        for want in ["Side=Botton", "IconSize=9999", "LabelMode=Maybe", "FolderMode=Spiral", "区切りの無い行", "Run=Tiny", "IconScale=abc", "OpenRunning=Often", "Separator=maybe"] {
            assert!(out.lines().any(|l| l == want), "{want} が消えた:\n{out}");
        }
        // テーマへ移した項目は、保存で消す
        assert!(!out.contains("LabelSize"));
        assert!(!out.lines().any(|l| l == "Side=Bottom"));
        let back = Config::parse(&out);
        assert_eq!(back.to_ini(), out);
        c.side = Side::Left;
        c.items[0].run = RunMode::Maximized;
        let out = c.to_ini();
        assert!(out.contains("Side=Left") && !out.contains("Botton") && out.contains("Run=Maximized") && !out.contains("Tiny"));
        assert!(out.contains("IconSize=9999"), "変えていない項目は残る");
    }

    /// 切り取りの範囲。無ければ画像全体で、全体なら書かない。読めない値は、範囲を変えない限り元の行のまま残る。
    #[test]
    fn icon_crop() {
        assert_eq!(IconCrop::around((0.125, 0.0, 0.8751, 1.0)), IconCrop::new([125, 0, 876, 1000]));
        assert!(IconCrop::around((0.0, 0.0, 1.0, 1.0)).is_default());
        assert_eq!(IconCrop::around((0.999, 0.5, 1.0, 0.501)), IconCrop::new([980, 500, 1000, 520]), "狭すぎる絵");
        assert_eq!(IconCrop::new([100, 0, 600, 1000]).shape(), (500.0, 1000.0));
        let c = Config::parse("[Item]\nTitle=A\nPath=a.exe\n");
        assert!(c.items[0].crop.is_default() && !c.to_ini().contains("IconCrop"));
        let c = Config::parse("[Item]\nTitle=A\nPath=a.exe\nIconCrop=100, 50,900,950\n");
        assert_eq!(c.items[0].crop, IconCrop::new([100, 50, 900, 950]));
        // 余白だけでも読み書きできる。余白を含めた範囲が、アイコンの大きさになる
        let c = Config::parse("[Item]\nTitle=A\nPath=a.exe\nIconPad=0,100,50,0\n");
        assert_eq!((c.items[0].crop.pad, c.items[0].crop.shape()), ([0, 100, 50, 0], (1050.0, 1100.0)));
        let out = c.to_ini();
        assert!(out.contains("IconPad=0,100,50,0") && !out.contains("IconCrop="));
        for bad in ["1,2,3", "-1,0,0,0", "0,0,0,201", "a,0,0,0"] {
            let c = Config::parse(&format!("[Item]\nTitle=A\nPath=a.exe\nIconPad={bad}\n"));
            assert!(c.items[0].crop.is_default() && c.to_ini().contains(&format!("IconPad={bad}")), "{bad}");
        }
        // 切り取りと余白は、互いに影響しない
        let mut p = IconCrop { area: [100, 100, 900, 900], pad: [10, 20, 30, 40] };
        p.set_cut(0, 300);
        p.set_cut(3, 250);
        assert_eq!(p, IconCrop { area: [300, 100, 900, 750], pad: [10, 20, 30, 40] });
        p.set_cut(2, 5000);
        assert_eq!((p.area, p.cut(2)), ([300, 100, 320, 750], 680), "狭くしすぎない");
        p.set_pad(1, 5000, true);
        assert_eq!((p.area, p.pad), ([300, 100, 320, 750], [10, 200, 30, 40]));
        p.set_pad(2, 50, false);
        assert_eq!(p.pad, [50; 4]);
        for bad in ["", "1,2,3", "0,0,1000,1000,5", "a,0,900,900", "-1,0,900,900", "0,0,1001,900", "500,0,400,900", "0,500,900,510", "0,0,99999999999,1"] {
            let line = format!("IconCrop={bad}");
            let mut c = Config::parse(&format!("[Item]\nTitle=A\nPath=a.exe\n{line}\n"));
            assert!(c.items[0].crop.is_default(), "{bad}");
            assert!(c.to_ini().lines().any(|l| l == line), "{bad} が消えた");
            c.items[0].crop = IconCrop::new([0, 0, 500, 500]);
            let out = c.to_ini();
            assert_eq!(out.matches("IconCrop=").count(), 1, "{out}");
            assert!(out.contains("IconCrop=0,0,500,500"));
        }
    }

    /// 以前の書き方と、読めない今の書き方が混ざっていても、保存で値が変わらない。
    #[test]
    fn unreadable_value_with_old_key_keeps_the_look() {
        let c = Config::parse("[Dock]\nUseThemeRec=0\nShowLabels=0\nLabelMode=abc\n");
        assert_eq!(c.show_labels, Some(false));
        let out = c.to_ini();
        assert!(out.contains("LabelMode=abc"));
        // 正しい値のあとに読めない値がある
        let c = Config::parse("[Dock]\nSide=Left\nSide=Botton\n");
        assert_eq!(c.side, Side::Left);
        assert_eq!(Config::parse(&c.to_ini()).side, Side::Left);
    }

    /// 見出しの後ろにコメントがあっても、書き間違えた見出しでも、直前のアイテムを書き換えない。
    #[test]
    fn header_mistakes_do_not_overwrite_items() {
        let c = Config::parse("[Dock] ; 本体\n[Item] ; 一つ目\nTitle=A\nPath=C:\\a.exe\n[Item] # 二つ目 [x]\nTitle=B\nPath=C:\\b.exe\n[Item\nTitle=C\nPath=C:\\c.exe\n[Item]\nTitle=D\nPath=C:\\d.exe\n");
        let names: Vec<&str> = c.items.iter().map(|i| i.title.as_str()).collect();
        assert_eq!(names, ["A", "B", "D"]);
        let out = c.to_ini();
        for want in ["; 本体", "; 一つ目", "# 二つ目 [x]", "[Item", "Title=C", "Path=C:\\c.exe"] {
            assert!(out.lines().any(|l| l == want), "{want} が消えた:\n{out}");
        }
        assert_eq!(Config::parse(&out).to_ini(), out);
    }

    /// 前後の空白・改行・`!"` で始まる値は、エスケープして元に戻る。ふつうのパスや引用符はそのまま。
    #[test]
    fn escapes_values() {
        for v in ["  前後に空白  ", "改行\nあり", "タブ\tあり", "!\"始まり", "C:\\a b\\c.exe", "\"C:\\x y\\z.txt\" --opt", "末尾の\\"] {
            let e = ini_value(v);
            assert_eq!(ini_unescape(&e), v, "{e}");
        }
        assert_eq!(ini_value("C:\\a b\\c.exe"), "C:\\a b\\c.exe");
        assert_eq!(ini_value("\"C:\\x\" --o"), "\"C:\\x\" --o");
        let mut c = Config::default();
        c.items[0].title = " 空白つき ".into();
        c.items[0].args = "1行目\n2行目".into();
        c.theme = " テーマ ".into();
        let back = Config::parse(&c.to_ini());
        assert_eq!(back.items[0].title, " 空白つき ");
        assert_eq!(back.items[0].args, "1行目\n2行目");
        // テーマ名は読むときに前後の空白を落とす（clamp）
        assert_eq!(back.theme, "テーマ");
    }

    /// フォルダの中の区切りと、フォルダ自体のアイコン・引数・アイコンの調整が、保存で落ちない。
    #[test]
    fn folder_fields_survive() {
        let mut c = Config::default();
        c.items = vec![Item {
            title: "道具".into(),
            folder: true,
            icon: "C:\\icons\\tool.png".into(),
            args: "--x".into(),
            adj: IconAdjust { scale: 120, margin: 2, dx: 1, dy: -1 },
            children: vec![Item::from_path("C:\\a.exe"), Item::separator(), Item::from_path("C:\\b.exe")],
            ..Default::default()
        }];
        let back = Config::parse(&c.to_ini());
        assert_eq!(back.items, c.items);
    }

    /// 文字コードの判定。UTF-8（BOM あり・なし）と BOM 付き UTF-16 は読み、Shift_JIS などは読まない。
    #[test]
    fn decodes_or_refuses() {
        let s = "[Dock]\nTheme=和紙\n";
        assert_eq!(decode_text(s.as_bytes()).unwrap(), s);
        let mut bom = vec![0xEF, 0xBB, 0xBF];
        bom.extend_from_slice(s.as_bytes());
        assert_eq!(decode_text(&bom).unwrap(), s);
        let mut le = vec![0xFF, 0xFE];
        for u in s.encode_utf16() {
            le.extend_from_slice(&u.to_le_bytes());
        }
        assert_eq!(decode_text(&le).unwrap(), s);
        // 「和紙」の Shift_JIS（0x98 0x61 0x8E 0x86）
        let sjis = [b"[Dock]\nTheme=".as_slice(), &[0x98, 0x61, 0x8E, 0x86], b"\n"].concat();
        assert!(decode_text(&sjis).is_err());
    }

    /// 中身が設定に見えないファイルは読めない扱い（初期値で上書きしない）。
    #[test]
    fn garbage_is_unreadable() {
        let dir = std::env::temp_dir().join(format!("rdrs-test-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let p = dir.join("x.ini");
        std::fs::write(&p, "これは設定ではない\n").unwrap();
        assert!(matches!(Config::load(&p).1, LoadState::Unreadable(_)));
        std::fs::write(&p, "").unwrap();
        assert_eq!(Config::load(&p).1, LoadState::Ok);
        let _ = std::fs::remove_file(&p);
        assert_eq!(Config::load(&p).1, LoadState::Missing);
        let _ = std::fs::remove_dir(&dir);
    }
}

#[cfg(test)]
mod standard_tests {
    use super::*;

    /// 以前の Zoom= は、1 なら「テーマに従う」、0 ならオフ。ZoomMode があればそちらを使う。
    #[test]
    fn migrates_zoom() {
        assert_eq!(Config::parse("[Dock]\nZoom=1\n").zoom, None);
        assert_eq!(Config::parse("[Dock]\nZoom=0\n").zoom, Some(false));
        assert_eq!(Config::parse("[Dock]\nZoom=0\nZoomMode=Theme\n").zoom, None);
        let c = Config::parse("[Dock]\nZoomMode=1\nHighlightMode=0\nHighlightMs=9999\n");
        assert_eq!((c.zoom, c.highlight, c.highlight_ms), (Some(true), Some(false), 500));
        let out = c.to_ini();
        assert!(!out.contains("\nZoom="));
        let back = Config::parse(&out);
        assert_eq!((back.zoom, back.highlight, back.highlight_ms), (Some(true), Some(false), 500));
    }

    /// UseThemeRec=1（または無し）なら 4 項目すべて「テーマに従う」、0 なら以前の個別の値。
    #[test]
    fn migrates_use_theme_rec() {
        for text in ["[Dock]\nUseThemeRec=1\nShowLabels=0\nShowRunning=0\nPanelDockAbove=0\nFolderView=List\n", "[Dock]\nShowLabels=0\nFolderView=Grid\n"] {
            let c = Config::parse(text);
            assert_eq!((c.show_labels, c.show_running, c.panel_dock_above, c.folder_view), (None, None, None, None), "{text}");
        }
        let c = Config::parse("[Dock]\nUseThemeRec=0\nShowLabels=0\nShowRunning=1\nPanelDockAbove=0\nFolderView=List\n");
        assert_eq!((c.show_labels, c.show_running, c.panel_dock_above, c.folder_view), (Some(false), Some(true), Some(false), Some(FolderView::List)));
        // 以前の「テーマのおすすめ」（FolderView=Theme）は、個別の値でもテーマに従う
        assert_eq!(Config::parse("[Dock]\nUseThemeRec=0\nFolderView=Theme\n").folder_view, None);
        // 移行後は項目ごとのキーで書き、旧キーは書かない。読み直しても同じ
        let out = c.to_ini();
        for old in ["UseThemeRec=", "ShowLabels=", "ShowRunning=", "PanelDockAbove=", "FolderView="] {
            assert!(!out.contains(old), "{old}");
        }
        let back = Config::parse(&out);
        assert_eq!((back.show_labels, back.show_running, back.panel_dock_above, back.folder_view), (Some(false), Some(true), Some(false), Some(FolderView::List)));
        // 今の書き方のキーは、旧キーより優先する
        let c = Config::parse("[Dock]\nUseThemeRec=0\nShowLabels=0\nLabelMode=Theme\nFolderMode=Balloon\n");
        assert_eq!((c.show_labels, c.folder_view), (None, Some(FolderView::Balloon)));
    }
}
