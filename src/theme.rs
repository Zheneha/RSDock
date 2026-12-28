//! テーマ（ドックの背景）。`themes\<名前>\theme.ini` に保存する。
//!
//! 種類は 2 つ。
//! - 色と形（Shape）: 色・不透明度・角丸・縁取り・グラデーション・光沢・影を指定して描く
//! - 画像（Image）: 画像を 9 分割し、四隅はそのまま、辺と中央は伸ばして描く
//!
//! 画像は「下のドック用」として扱う（画像の上 = 内側、下 = 画面の縁側）。
//! 回転を有効にすると、上のドックでは上下反転、左右のドックでは 90 度回転して使う。
//! 長さはすべて 96DPI 基準の px（画像の分割位置だけは画像の px）。

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use crate::config::{parse_bool, parse_color, FolderView, ZoomStyle};
use crate::inikeep::{self, Kept};
use crate::icons::IconImage;

/// テーマの数値の範囲（最小, 最大）。範囲はここだけに書く。
/// `load` は theme.ini を読むときと値を変えたときの clamp、`ui` はテーマエディタのスライダー。
/// 手で書いた theme.ini の広めの値も通せるように、`ui` のほうが狭い項目がある。
pub mod lim {
    pub use crate::config::lim::{c, R};

    pub struct T {
        pub load: R,
        pub ui: R,
    }

    const fn same(r: R) -> T {
        T { load: r, ui: r }
    }

    const fn wide(load: R, ui: R) -> T {
        assert!(load.0 <= ui.0 && ui.1 <= load.1); // スライダーの値が、読み込むときに削られない（コンパイル時に確かめる）
        T { load, ui }
    }

    pub const PCT: T = same((0, 100));
    // ドックの背景
    pub const PAD_EDGE: T = wide((0, 128), (0, 64));
    pub const PAD_INNER: T = wide((-256, 128), (-128, 64));
    pub const PAD_ENDS: T = wide((0, 128), (0, 64));
    pub const BG_OFFSET: T = wide((-128, 128), (-64, 64));
    pub const RADIUS: T = wide((0, 128), (0, 64));
    pub const BORDER_W: T = wide((0, 16), (0, 8));
    pub const SHADOW_SIZE: T = wide((0, 64), (0, 48));
    pub const IMG_SCALE: T = wide((10, 800), (10, 400));
    // アイコンとインジケータ
    pub const IC_SHADOW_BLUR: T = same((0, 32));
    pub const IC_SHADOW_POS: T = same((-32, 32));
    pub const IC_IND_SIZE: T = same((2, 16));
    pub const IC_IND_GAP: T = same((-16, 32));
    pub const IC_IND_EDGE: T = same((-16, 64));
    pub const IC_OPACITY: T = same((10, 100));
    pub const ZOOM_PERCENT: T = same((100, 300));
    pub const ZOOM_WIDTH: T = same((2, 12));
    pub const ZOOM_MS: T = wide((0, 2000), (0, 1000));
    // ラベル
    pub const LB_SHADOW_POS: T = same((-16, 16));
    pub const LB_BG_RADIUS: T = wide((0, 64), (0, 32));
    pub const LB_BG_PAD: T = wide((0, 64), (0, 32));
    pub const LB_BG_BORDER_W: T = same((0, 8));
    pub const LB_GAP: T = same((-32, 64));
    pub const LB_SIZE: T = same((8, 32));
    // 区切り
    pub const SP_WIDTH: T = wide((1, 32), (1, 16));
    pub const SP_RADIUS: T = wide((0, 16), (0, 8));
    pub const SP_MARGIN: T = same((0, 64));
    pub const SP_ENDS: T = wide((-64, 128), (-32, 64));
    pub const SP_DOTS: T = same((1, 9));
    pub const SP_DOT_SIZE: T = wide((1, 32), (1, 16));
    pub const SP_CIRCLE: T = wide((1, 64), (1, 32));
    // 閉じたフォルダの台
    pub const PLATE_RADIUS: T = same((0, 50));
    pub const PLATE_SIZE: T = same((50, 100));
    pub const PLATE_PAD: T = same((0, 25));
    pub const PLATE_GAP: T = same((0, 20));
    pub const OPEN_MARK_SIZE: T = same((10, 100));
    pub const PLATE_BORDER_W: T = same((0, 6));
    // 開いたフォルダ
    pub const FO_RADIUS: T = same((0, 64));
    pub const FO_PAD: T = same((0, 64));
    pub const FO_ARROW: T = wide((0, 32), (1, 32));
    pub const FO_BORDER_W: T = same((0, 8));
    pub const FO_SHADOW_SIZE: T = same((0, 48));
    pub const FO_SHADOW_Y: T = same((-24, 24));
    pub const FO_TITLE_SIZE: T = same((8, 48));
    pub const FO_ICON_SCALE: T = same((50, 200));
    pub const FO_NAME_SIZE: T = same((8, 32));
    // ハイライト（カーソルを合わせたアイテム）
    pub const HL_RADIUS: T = same((0, 64));
    pub const HL_PAD: T = same((-32, 32));
    pub const HL_BORDER_W: T = same((0, 8));
    pub const HL_PRESS: T = same((0, 200));
    pub const FO_GAP: T = same((-32, 64));
    pub const FO_LIST_GAP: T = same((0, 64));
    /// 1 ページに並べる最大数（0 = 自動）
    pub const FO_MAX: T = wide((0, 20), (0, 10));
    pub const FO_OFFSET: T = same((-32, 128));
    pub const FO_IMG_SCALE: T = same((10, 400));
    pub const FO_IMAGE_POS: T = wide((-2048, 2048), (-512, 512));
    pub const FO_MIN_SCALE: T = same((20, 100));
    pub const FO_LINE_SCALE: T = same((10, 400));
    pub const FO_LINE_Y: T = same((-64, 64));
    // スライダーの範囲が、フォントや画像の大きさで決まる項目（ここは load だけ）
    pub const WEIGHT: R = (1, 999);
    pub const IMG_SLICE: R = (0, 4096);
    pub const FO_SLICE: R = (0, 1024);
    pub const FO_AREA: R = (0, 8192);
    pub const FO_TITLE_POS: R = (-8192, 8192);
}

/// 組み込みのテーマ名（フォルダを持たない）
pub const BUILTIN: &str = "標準";
/// 「標準」の初めの内容。`themes\標準` が無くなったら、これで作り直す。
const BUILTIN_INI: &str = include_str!("../themes/標準/theme.ini");

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Shape,
    Image,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GradDir {
    /// 縁側 → 内側
    EdgeToInner,
    /// 端 → 端（辺に沿って）
    EndToEnd,
}

impl GradDir {
    pub const ALL: [GradDir; 2] = [GradDir::EdgeToInner, GradDir::EndToEnd];
    pub fn key(self) -> &'static str {
        match self {
            GradDir::EdgeToInner => "EdgeToInner",
            GradDir::EndToEnd => "EndToEnd",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            GradDir::EdgeToInner => "画面側 → 内側",
            GradDir::EndToEnd => "端から端へ",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Shape {
    pub fill: u32,
    pub fill_op: i32,
    pub gradient: bool,
    pub fill2: u32,
    pub fill2_op: i32,
    pub grad_dir: GradDir,
    pub radius: i32,
    pub border: u32,
    pub border_op: i32,
    pub border_w: i32,
    pub gloss: bool,
    pub gloss_color: u32,
    pub gloss_op: i32,
    /// 光沢の上端に、細いハイライトの線を引く
    pub gloss_line: bool,
    pub shadow: bool,
    pub shadow_color: u32,
    pub shadow_op: i32,
    pub shadow_size: i32,
}

impl Default for Shape {
    fn default() -> Self {
        Shape {
            fill: 0x1C2030,
            fill_op: 55,
            gradient: false,
            fill2: 0x3A4258,
            fill2_op: 70,
            grad_dir: GradDir::EdgeToInner,
            radius: 8,
            border: 0xFFFFFF,
            border_op: 30,
            border_w: 1,
            gloss: false,
            gloss_color: 0xFFFFFF,
            gloss_op: 35,
            gloss_line: true,
            shadow: false,
            shadow_color: 0x000000,
            shadow_op: 35,
            shadow_size: 8,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ImageSkin {
    /// 画像ファイル。テーマフォルダからの相対パス、または絶対パス（保存前のプレビュー）
    pub file: String,
    /// 9 分割の縁の幅（画像の px）: 左・上・右・下
    pub slice: [i32; 4],
    /// 背景の外側にはみ出して描く部分（影など。画像の px）: 左・上・右・下
    pub outside: [i32; 4],
    /// ドックの向きに合わせて回転する
    pub rotate: bool,
    /// 画像の形を保つ（拡大率を使わず、画像の高さが背景の厚みに合う倍率で、縁と外側を描く）
    pub keep: bool,
    /// 拡大率（%。元の画像の px に対する割合）
    pub scale: i32,
    /// 不透明度（%）
    pub opacity: i32,
}

impl Default for ImageSkin {
    fn default() -> Self {
        ImageSkin { file: String::new(), slice: [16; 4], outside: [0; 4], rotate: true, keep: false, scale: 100, opacity: 100 }
    }
}

impl ImageSkin {
    /// 画像の 1 px を、画面の何 px で描くか（縁と外側の大きさ）。`size` は画像の大きさ、`bar` は背景の幅と高さ（画像の向き）、
    /// `across` は背景の厚みが画像の横の向きか、`s` は表示倍率。
    pub fn px_scale(&self, size: (u32, u32), bar: (f32, f32), across: bool, s: f32) -> f32 {
        let o = self.outside;
        let (thick, img) = if across { (bar.0, size.0 as i32 - o[0] - o[2]) } else { (bar.1, size.1 as i32 - o[1] - o[3]) };
        if self.keep && img > 0 {
            thick / img as f32
        } else {
            s * self.scale as f32 / 100.0
        }
    }
}

/// 区切りの形
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SepShape {
    /// 棒
    Line,
    /// 並んだ点
    Dots,
    /// 1 つの丸
    Circle,
    /// 何も描かない（すき間だけ）
    Blank,
}

impl SepShape {
    pub const ALL: [SepShape; 4] = [SepShape::Line, SepShape::Dots, SepShape::Circle, SepShape::Blank];
    pub fn key(self) -> &'static str {
        match self {
            SepShape::Line => "Line",
            SepShape::Dots => "Dots",
            SepShape::Circle => "Circle",
            SepShape::Blank => "Blank",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            SepShape::Line => "線",
            SepShape::Dots => "点",
            SepShape::Circle => "丸",
            SepShape::Blank => "なし（すき間だけ）",
        }
    }
}

/// 開いている間のフォルダアイコンに出すもの（中身を消しているとき）
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpenMark {
    None,
    /// 画面の縁を向いた三角
    Arrow,
    Image,
}

impl OpenMark {
    pub const ALL: [OpenMark; 3] = [OpenMark::None, OpenMark::Arrow, OpenMark::Image];
    pub fn key(self) -> &'static str {
        match self {
            OpenMark::None => "None",
            OpenMark::Arrow => "Arrow",
            OpenMark::Image => "Image",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            OpenMark::None => "なし",
            OpenMark::Arrow => "矢印",
            OpenMark::Image => "画像",
        }
    }
}

/// 起動中のインジケーターの位置の基準
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IndBase {
    /// アイコンの画面の縁側の端から
    Icon,
    /// ドックの背景の画面の縁側の端から（アイコンの大きさや余白によらず、一直線に並ぶ）
    Dock,
}

impl IndBase {
    pub const ALL: [IndBase; 2] = [IndBase::Icon, IndBase::Dock];
    pub fn key(self) -> &'static str {
        match self {
            IndBase::Icon => "Icon",
            IndBase::Dock => "Dock",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            IndBase::Icon => "アイコン",
            IndBase::Dock => "ドック",
        }
    }
}

/// アイコンの見た目
#[derive(Clone, Debug, PartialEq)]
pub struct IconStyle {
    pub shadow: bool,
    pub shadow_color: u32,
    pub shadow_op: i32,
    /// ぼかし（px）
    pub shadow_blur: i32,
    /// ずらす距離（px）。横は辺に沿って、縦は正で画面の縁側
    pub shadow_dx: i32,
    pub shadow_dy: i32,
    /// 起動中のアプリケーションのインジケータ（点）の色・不透明度・直径（px）
    pub ind_color: u32,
    pub ind_op: i32,
    pub ind_size: i32,
    /// インジケータとアイコンの間（px）。アイコンの画面の縁側の端から、点の端まで。マイナスでアイコンに重ねる
    pub ind_gap: i32,
    pub ind_base: IndBase,
    /// ドックを基準にしたときの、背景の画面の縁側の端から点の端まで（px）。マイナスで背景の外
    pub ind_edge: i32,
    /// カーソルが乗っていないアイコンの不透明度（%）
    pub opacity: i32,
    /// ズームしたときの大きさ（アイコンサイズに対する %）
    pub zoom_percent: i32,
    /// ズームが及ぶ範囲（左右合わせてアイコン何個分か）
    pub zoom_width: i32,
    pub zoom_ms: i32,
    pub zoom_style: ZoomStyle,
    /// ズームしたアイコンは不透明にする
    pub zoom_opaque: bool,
}

impl IconStyle {
    /// ズームしたときのアイコンの大きさ（96DPI 基準の px）。`icon` はアイコンサイズ。
    pub fn zoom_px(&self, icon: i32) -> i32 {
        (icon as f32 * self.zoom_percent as f32 / 100.0).round() as i32
    }
}

impl Default for IconStyle {
    fn default() -> Self {
        IconStyle {
            shadow: false,
            shadow_color: 0x000000,
            shadow_op: 50,
            shadow_blur: 6,
            shadow_dx: 0,
            shadow_dy: 3,
            ind_color: 0xFFFFFF,
            ind_op: 85,
            ind_size: 5,
            ind_gap: 2,
            ind_base: IndBase::Icon,
            ind_edge: 4,
            opacity: 100,
            zoom_percent: 200,
            zoom_width: 4,
            zoom_ms: 150,
            zoom_style: ZoomStyle::Bubble,
            zoom_opaque: true,
        }
    }
}

/// ラベル（アイコンの名前）の見た目。文字サイズはドックの設定で決める。
#[derive(Clone, Debug, PartialEq)]
pub struct LabelStyle {
    pub font: String,
    /// 文字サイズ（px）
    pub size: i32,
    /// 文字の太さ（DirectWrite の値。400 が標準、700 が太字。可変フォントは範囲内の任意の値）
    pub weight: i32,
    pub color: u32,
    pub op: i32,
    pub outline: bool,
    pub outline_color: u32,
    pub outline_op: i32,
    pub shadow: bool,
    pub shadow_color: u32,
    pub shadow_op: i32,
    pub shadow_dx: i32,
    pub shadow_dy: i32,
    /// 背景の図形（角丸の四角）
    pub bg: bool,
    pub bg_color: u32,
    pub bg_op: i32,
    pub bg_radius: i32,
    pub bg_pad_x: i32,
    pub bg_pad_y: i32,
    pub bg_border: u32,
    pub bg_border_op: i32,
    pub bg_border_w: i32,
    /// アイコンとの間隔（px）
    pub gap: i32,
}

pub const DEFAULT_FONT: &str = "Yu Gothic UI";

impl Default for LabelStyle {
    fn default() -> Self {
        LabelStyle {
            font: DEFAULT_FONT.to_string(),
            size: 14,
            weight: 700,
            color: 0xFFFFFF,
            op: 100,
            outline: true,
            outline_color: 0x000000,
            outline_op: 85,
            shadow: true,
            shadow_color: 0x000000,
            shadow_op: 80,
            shadow_dx: 1,
            shadow_dy: 2,
            bg: false,
            bg_color: 0x000000,
            bg_op: 60,
            bg_radius: 6,
            bg_pad_x: 8,
            bg_pad_y: 3,
            bg_border: 0xFFFFFF,
            bg_border_op: 25,
            bg_border_w: 0,
            gap: 4,
        }
    }
}

impl LabelStyle {
    /// ini のキー（小文字）を読む。知らないキーなら false。
    fn set(&mut self, k: &str, v: &str) -> bool {
        let col = |v: &str, f: &mut u32| { if let Some(x) = parse_color(v) { *f = x } };
        let num = |v: &str, f: &mut i32| { if let Ok(x) = v.parse::<i32>() { *f = x } };
        let flag = |v: &str, f: &mut bool| { if let Some(x) = parse_bool(v) { *f = x } };
        match k {
            "font" => {
                if !v.is_empty() {
                    self.font = v.to_string()
                }
            }
            "size" => num(v, &mut self.size),
            "weight" => num(v, &mut self.weight),
            "color" => col(v, &mut self.color),
            "opacity" => num(v, &mut self.op),
            "outline" => flag(v, &mut self.outline),
            "outlinecolor" => col(v, &mut self.outline_color),
            "outlineopacity" => num(v, &mut self.outline_op),
            "shadow" => flag(v, &mut self.shadow),
            "shadowcolor" => col(v, &mut self.shadow_color),
            "shadowopacity" => num(v, &mut self.shadow_op),
            "shadowx" => num(v, &mut self.shadow_dx),
            "shadowy" => num(v, &mut self.shadow_dy),
            "background" => flag(v, &mut self.bg),
            "backgroundcolor" => col(v, &mut self.bg_color),
            "backgroundopacity" => num(v, &mut self.bg_op),
            "backgroundradius" => num(v, &mut self.bg_radius),
            "backgroundpadx" => num(v, &mut self.bg_pad_x),
            "backgroundpady" => num(v, &mut self.bg_pad_y),
            "backgroundborder" => col(v, &mut self.bg_border),
            "backgroundborderopacity" => num(v, &mut self.bg_border_op),
            "backgroundborderwidth" => num(v, &mut self.bg_border_w),
            "gap" => num(v, &mut self.gap),
            _ => return false,
        }
        true
    }

    /// 見た目の項目を書く（文字サイズとアイコンとの間隔は、ドックのラベルだけで使うので書かない）。
    fn write(&self, o: &mut String) {
        let b = |x: bool| if x { "1" } else { "0" };
        let _ = writeln!(o, "Font={}", self.font);
        let _ = writeln!(o, "Weight={}", self.weight);
        let _ = writeln!(o, "Color=#{:06X}", self.color);
        let _ = writeln!(o, "Opacity={}", self.op);
        let _ = writeln!(o, "Outline={}", b(self.outline));
        let _ = writeln!(o, "OutlineColor=#{:06X}", self.outline_color);
        let _ = writeln!(o, "OutlineOpacity={}", self.outline_op);
        let _ = writeln!(o, "Shadow={}", b(self.shadow));
        let _ = writeln!(o, "ShadowColor=#{:06X}", self.shadow_color);
        let _ = writeln!(o, "ShadowOpacity={}", self.shadow_op);
        let _ = writeln!(o, "ShadowX={}", self.shadow_dx);
        let _ = writeln!(o, "ShadowY={}", self.shadow_dy);
        let _ = writeln!(o, "Background={}", b(self.bg));
        let _ = writeln!(o, "BackgroundColor=#{:06X}", self.bg_color);
        let _ = writeln!(o, "BackgroundOpacity={}", self.bg_op);
        let _ = writeln!(o, "BackgroundRadius={}", self.bg_radius);
        let _ = writeln!(o, "BackgroundPadX={}", self.bg_pad_x);
        let _ = writeln!(o, "BackgroundPadY={}", self.bg_pad_y);
        let _ = writeln!(o, "BackgroundBorder=#{:06X}", self.bg_border);
        let _ = writeln!(o, "BackgroundBorderOpacity={}", self.bg_border_op);
        let _ = writeln!(o, "BackgroundBorderWidth={}", self.bg_border_w);
    }

    fn clamp(&mut self) {
        let lb = self;
        lb.size = lim::c(lb.size, lim::LB_SIZE.load);
        if lb.font.trim().is_empty() {
            lb.font = DEFAULT_FONT.to_string();
        }
        for c in [&mut lb.color, &mut lb.outline_color, &mut lb.shadow_color, &mut lb.bg_color, &mut lb.bg_border] {
            *c &= 0xFFFFFF;
        }
        for op in [&mut lb.op, &mut lb.outline_op, &mut lb.shadow_op, &mut lb.bg_op, &mut lb.bg_border_op] {
            *op = lim::c(*op, lim::PCT.load);
        }
        lb.shadow_dx = lim::c(lb.shadow_dx, lim::LB_SHADOW_POS.load);
        lb.shadow_dy = lim::c(lb.shadow_dy, lim::LB_SHADOW_POS.load);
        lb.bg_radius = lim::c(lb.bg_radius, lim::LB_BG_RADIUS.load);
        lb.bg_pad_x = lim::c(lb.bg_pad_x, lim::LB_BG_PAD.load);
        lb.bg_pad_y = lim::c(lb.bg_pad_y, lim::LB_BG_PAD.load);
        lb.bg_border_w = lim::c(lb.bg_border_w, lim::LB_BG_BORDER_W.load);
        lb.gap = lim::c(lb.gap, lim::LB_GAP.load);
        lb.weight = lim::c(lb.weight, lim::WEIGHT);
    }
}

/// 区切りの見た目
#[derive(Clone, Debug, PartialEq)]
pub struct SepStyle {
    pub shape: SepShape,
    pub color: u32,
    pub op: i32,
    /// 線の太さ（px）
    pub width: i32,
    /// 線の角丸（px）
    pub radius: i32,
    /// 区切りの前後の余白（アイコンの間隔とは別。px）
    pub margin: i32,
    /// 背景の縁側・内側から空ける長さ（px）。線と点はこの間に描く
    pub edge_margin: i32,
    pub inner_margin: i32,
    pub dots: i32,
    pub dot_size: i32,
    pub circle: i32,
}

impl Default for SepStyle {
    fn default() -> Self {
        SepStyle {
            shape: SepShape::Line,
            color: 0xFFFFFF,
            op: 45,
            width: 2,
            radius: 1,
            margin: 6,
            edge_margin: 8,
            inner_margin: 8,
            dots: 3,
            dot_size: 4,
            circle: 6,
        }
    }
}

impl SepStyle {
    /// 区切りが辺に沿って占める幅（96DPI 基準の px）。
    pub fn slot_width(&self) -> i32 {
        let body = match self.shape {
            SepShape::Line => self.width,
            SepShape::Dots => self.dot_size,
            SepShape::Circle => self.circle,
            SepShape::Blank => 0,
        };
        (body + self.margin * 2).max(1)
    }
}

/// フォルダ名の配置
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TitleAlign {
    Center,
    Left,
}

impl TitleAlign {
    pub const ALL: [TitleAlign; 2] = [TitleAlign::Center, TitleAlign::Left];
    pub fn key(self) -> &'static str {
        match self {
            TitleAlign::Center => "Center",
            TitleAlign::Left => "Left",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            TitleAlign::Center => "中央",
            TitleAlign::Left => "左",
        }
    }
}

/// 開いたフォルダ（吹き出し・パネル）の背景の種類
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PanelBg {
    /// 色・角丸・縁取り・影で描く
    Shape,
    /// 画像を 9 分割して、中身に合わせて伸ばす
    Slice,
    /// 画像をそのままの形で使い、決めた範囲にアイコンを並べる
    Fixed,
}

impl PanelBg {
    pub const ALL: [PanelBg; 3] = [PanelBg::Shape, PanelBg::Slice, PanelBg::Fixed];
    pub fn key(self) -> &'static str {
        match self {
            PanelBg::Shape => "Shape",
            PanelBg::Slice => "Slice",
            PanelBg::Fixed => "Image",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            PanelBg::Shape => "図形",
            PanelBg::Slice => "画像（中身に合わせて伸ばす）",
            PanelBg::Fixed => "画像（伸ばさない）",
        }
    }
}

/// ハイライトで囲む範囲
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HlRange {
    Icon,
    /// アイコンと名前
    IconText,
    /// アイテム 1 個分の枠全体
    Cell,
}

impl HlRange {
    pub const ALL: [HlRange; 3] = [HlRange::Icon, HlRange::IconText, HlRange::Cell];
    pub fn key(self) -> &'static str {
        match self {
            HlRange::Icon => "Icon",
            HlRange::IconText => "IconText",
            HlRange::Cell => "Cell",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            HlRange::Icon => "アイコンだけ",
            HlRange::IconText => "アイコンと名前",
            HlRange::Cell => "枠全体",
        }
    }
}

/// カーソルを合わせたアイテムのハイライト。塗りと縁取りを別々に出せる
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    pub fill: bool,
    pub color: u32,
    pub op: i32,
    /// 上（color）から下（color2）へのグラデーション
    pub gradient: bool,
    pub color2: u32,
    pub op2: i32,
    /// 縁取り（太さ 0 で無し）
    pub border_w: i32,
    pub border: u32,
    pub border_op: i32,
    pub radius: i32,
    /// 囲む範囲の外側へ広げる量（px。マイナスで内側へ縮める）
    pub pad_x: i32,
    pub pad_y: i32,
    pub range: HlRange,
    /// アイコンの手前に重ねる（オフなら後ろ）
    pub front: bool,
    /// 押している間の濃さ（ふだんの不透明度に対する %）
    pub press: i32,
}

impl Default for Highlight {
    fn default() -> Self {
        Highlight {
            fill: true,
            color: 0xFFFFFF,
            op: 12,
            gradient: false,
            color2: 0xFFFFFF,
            op2: 4,
            border_w: 0,
            border: 0xFFFFFF,
            border_op: 40,
            radius: 10,
            pad_x: 0,
            pad_y: 0,
            range: HlRange::Cell,
            front: false,
            press: 100,
        }
    }
}

impl Highlight {
    /// 縦に展開の既定（後ろにパネルが無いので、濃いめにしてアイコンの周りだけを囲む）。
    fn list() -> Self {
        Highlight { op: 24, pad_x: 5, pad_y: 5, range: HlRange::Icon, ..Default::default() }
    }

    /// ドックの既定。
    fn dock() -> Self {
        Highlight { radius: 8, pad_x: 4, pad_y: 4, range: HlRange::Icon, ..Default::default() }
    }

    /// 押している間の濃さを掛けた不透明度（0〜1）。
    pub fn alpha(&self, op: i32, pressed: bool) -> f32 {
        let k = if pressed { self.press as f32 / 100.0 } else { 1.0 };
        (op as f32 / 100.0 * k).min(1.0)
    }

    /// 描くものがあるか。
    pub fn visible(&self) -> bool {
        (self.fill && (self.op > 0 || self.gradient && self.op2 > 0)) || (self.border_w > 0 && self.border_op > 0)
    }

    /// ini の 1 行を読む（キーは小文字で、先頭の highlight を除いたもの）。
    fn set(&mut self, k: &str, v: &str) {
        let col = |f: &mut u32| if let Some(x) = parse_color(v) { *f = x };
        let num = |f: &mut i32| if let Ok(x) = v.parse::<i32>() { *f = x };
        let flag = |f: &mut bool| if let Some(x) = parse_bool(v) { *f = x };
        match k {
            "fill" => flag(&mut self.fill),
            "color" => col(&mut self.color),
            "opacity" => num(&mut self.op),
            "gradient" => flag(&mut self.gradient),
            "color2" => col(&mut self.color2),
            "opacity2" => num(&mut self.op2),
            "borderwidth" => num(&mut self.border_w),
            "border" => col(&mut self.border),
            "borderopacity" => num(&mut self.border_op),
            "radius" => num(&mut self.radius),
            "padx" => num(&mut self.pad_x),
            "pady" => num(&mut self.pad_y),
            "range" => {
                if let Some(x) = HlRange::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                    self.range = *x
                }
            }
            "layer" => self.front = v.eq_ignore_ascii_case("front"),
            "press" => num(&mut self.press),
            _ => {}
        }
    }

    /// 以前の書き方（Hover=・HoverOpacity= など）を読む。見た目は変えない。
    /// 縦に展開は、書いてある不透明度の 2 倍で描いていたので、その濃さを値にする。
    /// 余白と「名前も含める」は縦に展開だけで使い、ほかの形式は枠全体を塗っていた。
    fn set_old(&mut self, k: &str, v: &str, list: bool) {
        let n = v.parse::<i32>().ok();
        match (k, n) {
            ("hover", _) => {
                if let Some(x) = parse_color(v) {
                    self.color = x
                }
            }
            ("hoveropacity", Some(n)) => {
                let n = lim::c(n, lim::PCT.load);
                self.op = if list { (n * 2).min(100) } else { n };
            }
            ("hoverradius", Some(n)) => self.radius = lim::c(n, (0, 32)),
            ("hoverpad", Some(n)) if list => {
                self.pad_x = lim::c(n, (0, 32));
                self.pad_y = self.pad_x;
            }
            ("hovertext", _) if list => {
                if let Some(x) = parse_bool(v) {
                    self.range = if x { HlRange::IconText } else { HlRange::Icon };
                }
            }
            _ => {}
        }
    }

    fn clamp(&mut self) {
        for c in [&mut self.color, &mut self.color2, &mut self.border] {
            *c &= 0xFFFFFF;
        }
        for o in [&mut self.op, &mut self.op2, &mut self.border_op] {
            *o = lim::c(*o, lim::PCT.load);
        }
        self.border_w = lim::c(self.border_w, lim::HL_BORDER_W.load);
        self.radius = lim::c(self.radius, lim::HL_RADIUS.load);
        self.pad_x = lim::c(self.pad_x, lim::HL_PAD.load);
        self.pad_y = lim::c(self.pad_y, lim::HL_PAD.load);
        self.press = lim::c(self.press, lim::HL_PRESS.load);
    }

    fn write(&self, o: &mut String, dock: bool) {
        let b = |x: bool| if x { "1" } else { "0" };
        let _ = writeln!(o, "; カーソルを乗せたアイテムのハイライト。塗り（グラデーションは上 → 下。上が HighlightColor）");
        let _ = writeln!(o, "HighlightFill={}", b(self.fill));
        let _ = writeln!(o, "HighlightColor=#{:06X}", self.color);
        let _ = writeln!(o, "HighlightOpacity={}", self.op);
        let _ = writeln!(o, "HighlightGradient={}", b(self.gradient));
        let _ = writeln!(o, "HighlightColor2=#{:06X}", self.color2);
        let _ = writeln!(o, "HighlightOpacity2={}", self.op2);
        let _ = writeln!(o, "; 縁取り（太さ 0 で縁取りなし）");
        let _ = writeln!(o, "HighlightBorderWidth={}", self.border_w);
        let _ = writeln!(o, "HighlightBorder=#{:06X}", self.border);
        let _ = writeln!(o, "HighlightBorderOpacity={}", self.border_op);
        let _ = writeln!(o, "; 角丸と、囲む範囲から広げる余白（px。マイナスで縮める）");
        let _ = writeln!(o, "HighlightRadius={}", self.radius);
        let _ = writeln!(o, "HighlightPadX={}", self.pad_x);
        let _ = writeln!(o, "HighlightPadY={}", self.pad_y);
        if !dock {
            let _ = writeln!(o, "; 囲む範囲：Icon（アイコンだけ） / IconText（アイコンと名前） / Cell（枠全体）");
            let _ = writeln!(o, "HighlightRange={}", self.range.key());
        }
        let _ = writeln!(o, "; 重ね方：Back（アイコンの後ろ） / Front（手前）");
        let _ = writeln!(o, "HighlightLayer={}", if self.front { "Front" } else { "Back" });
        let _ = writeln!(o, "; 押している間の濃さ（ふだんの濃さに対する %）");
        let _ = writeln!(o, "HighlightPress={}", self.press);
    }
}

/// 開いたフォルダの見た目（表示形式ごとに 1 つ）
#[derive(Clone, Debug, PartialEq)]
pub struct PopupStyle {
    /// パネルの背景。グラデーションは上 → 下（上が panel）
    pub panel: u32,
    pub panel_op: i32,
    pub gradient: bool,
    pub panel2: u32,
    pub panel2_op: i32,
    pub radius: i32,
    /// パネルの内側の余白（px。「パネル」はこれに 8 を足す）
    pub pad: i32,
    /// 吹き出しの矢印（しっぽの画像も含む）を出すか
    pub show_arrow: bool,
    /// 吹き出しの矢印の大きさ（px）
    pub arrow: i32,
    pub border: u32,
    pub border_op: i32,
    pub border_w: i32,
    pub shadow: bool,
    pub shadow_color: u32,
    pub shadow_op: i32,
    pub shadow_size: i32,
    /// 影を下へずらす量（px）
    pub shadow_y: i32,
    /// パネルの文字のフォント（空ならラベルと同じ）
    pub font: String,
    /// フォルダ名（出すかどうかはフォルダごとの名前で決まる。空欄なら出さない）
    pub title_size: i32,
    pub title_weight: i32,
    pub title_color: u32,
    pub title_op: i32,
    pub title_align: TitleAlign,
    /// 中のアイコンの大きさ（ドックのアイコンに対する %）
    pub icon_scale: i32,
    /// 中のアイテムの名前
    pub names: bool,
    /// 名前の文字サイズ（px。0 でドックのラベルと同じ）
    pub name_size: i32,
    pub name_weight: i32,
    /// 名前の文字色
    pub text: u32,
    pub text_op: i32,
    pub highlight: Highlight,
    /// 吹き出し・パネルのアイテムの間隔の調整（px。0 で標準、マイナスで詰める）
    pub gap_x: i32,
    pub gap_y: i32,
    /// 縦に展開のアイコンの間隔（px）
    pub list_gap: i32,
    /// 1 ページに並べる横と縦の最大数（0 = 自動。縦に展開は縦だけ）
    pub max_cols: i32,
    pub max_rows: i32,
    /// ドックからの距離の調整（px。0 で標準。縦に展開と吹き出し）
    pub offset: i32,
    /// パネルのとき、画面全体に出す背景
    pub backdrop: bool,
    pub backdrop_color: u32,
    pub backdrop_op: i32,
    /// ぼかす設定でも、Windows の「透明効果」がオフでぼかせないときの不透明度（None = `backdrop_op` と同じ）
    pub backdrop_op_off: Option<i32>,
    /// 後ろの画面をぼかす
    pub backdrop_blur: bool,
    /// 背景の種類（吹き出しとパネル）
    pub bg: PanelBg,
    /// 背景の画像（テーマのフォルダからの相対パス）
    pub image: String,
    /// 9 分割の位置（画像の px。左・上・右・下）
    pub slice: [i32; 4],
    /// 画像の拡大率（%）
    pub image_scale: i32,
    /// 9 分割の吹き出しの矢印（しっぽ）の画像。ドックの方を向いた形で描いておく（下のドックが基準）
    pub tail: String,
    /// 「そのまま」のときにアイコンを並べる範囲（画像の px。左・上・幅・高さ）
    pub area: [i32; 4],
    /// 「そのまま」のときのフォルダ名の位置（画像の px。配置が中央なら中心、左なら左端。上端）
    pub title_pos: [i32; 2],
    /// 「そのまま」のときの位置の調整（px。横・縦）
    pub image_x: i32,
    pub image_y: i32,
    /// 「そのまま」の画像を左右反転する
    pub flip: bool,
    /// 中身が範囲に入りきらないとき、アイコンを縮める下限（%）
    pub min_scale: i32,
    /// フォルダ名の下に置く飾り線の画像（テーマのフォルダからの相対パス）と、拡大率（%）、位置の調整（px）
    pub title_line: String,
    pub title_line_scale: i32,
    pub title_line_y: i32,
}

impl Default for PopupStyle {
    fn default() -> Self {
        PopupStyle {
            panel: 0x1E2230,
            panel_op: 90,
            gradient: false,
            panel2: 0x2A3044,
            panel2_op: 90,
            radius: 18,
            pad: 16,
            show_arrow: true,
            arrow: 12,
            border: 0xFFFFFF,
            border_op: 16,
            border_w: 1,
            shadow: true,
            shadow_color: 0x000000,
            shadow_op: 25,
            shadow_size: 12,
            shadow_y: 3,
            font: String::new(),
            title_size: 16,
            title_weight: 600,
            title_color: 0xFFFFFF,
            title_op: 95,
            title_align: TitleAlign::Center,
            icon_scale: 100,
            names: true,
            name_size: 0,
            name_weight: 400,
            text: 0xFFFFFF,
            text_op: 95,
            highlight: Highlight::default(),
            gap_x: 0,
            gap_y: 0,
            list_gap: 10,
            max_cols: 0,
            max_rows: 0,
            offset: 0,
            backdrop: false,
            backdrop_color: 0x000000,
            backdrop_op: 35,
            backdrop_op_off: None,
            backdrop_blur: false,
            bg: PanelBg::Shape,
            image: String::new(),
            slice: [24; 4],
            image_scale: 100,
            tail: String::new(),
            area: [0, 0, 0, 0],
            title_pos: [0, 0],
            image_x: 0,
            image_y: 0,
            flip: false,
            min_scale: 50,
            title_line: String::new(),
            title_line_scale: 100,
            title_line_y: 0,
        }
    }
}

impl PopupStyle {
    /// 画面全体の背景の不透明度（%）。`blurred` は、実際に後ろをぼかして出しているか。
    /// ぼかす設定なのに「透明効果」がオフなどでぼかせないときは、そのための値があれば使う。
    pub fn backdrop_opacity(&self, blurred: bool) -> i32 {
        match self.backdrop_op_off {
            Some(x) if self.backdrop_blur && !blurred => x,
            _ => self.backdrop_op,
        }
    }

    /// パネルの文字のフォント（空ならラベルのフォント）。
    pub fn font_or<'a>(&'a self, label: &'a str) -> &'a str {
        if self.font.trim().is_empty() {
            label
        } else {
            &self.font
        }
    }

    /// ini の 1 行を読む。この見た目の項目でなければ false。
    fn set(&mut self, k: &str, v: &str) -> bool {
        let col = |v: &str, f: &mut u32| {
            if let Some(x) = parse_color(v) {
                *f = x
            }
        };
        let num = |v: &str, f: &mut i32| {
            if let Ok(x) = v.parse::<i32>() {
                *f = x
            }
        };
        let flag = |v: &str, f: &mut bool| {
            if let Some(x) = parse_bool(v) {
                *f = x
            }
        };
        match k {
            "panel" => col(v, &mut self.panel),
            "panelopacity" => num(v, &mut self.panel_op),
            "gradient" => flag(v, &mut self.gradient),
            "panel2" => col(v, &mut self.panel2),
            "panel2opacity" => num(v, &mut self.panel2_op),
            "radius" => num(v, &mut self.radius),
            "padding" => num(v, &mut self.pad),
            "showarrow" => flag(v, &mut self.show_arrow),
            "arrow" => num(v, &mut self.arrow),
            "border" => col(v, &mut self.border),
            "borderopacity" => num(v, &mut self.border_op),
            "borderwidth" => num(v, &mut self.border_w),
            "shadow" => flag(v, &mut self.shadow),
            "shadowcolor" => col(v, &mut self.shadow_color),
            "shadowopacity" => num(v, &mut self.shadow_op),
            "shadowsize" => num(v, &mut self.shadow_size),
            "shadowy" => num(v, &mut self.shadow_y),
            "font" => self.font = v.to_string(),
            // 旧形式の Title=（表示の有無）は読まない。フォルダ名が空欄なら出さない
            "title" => {}
            "titlesize" => num(v, &mut self.title_size),
            "titleweight" => num(v, &mut self.title_weight),
            "titlecolor" => col(v, &mut self.title_color),
            "titleopacity" => num(v, &mut self.title_op),
            "titlealign" => self.title_align = if v.eq_ignore_ascii_case("left") { TitleAlign::Left } else { TitleAlign::Center },
            "iconscale" => num(v, &mut self.icon_scale),
            "names" => flag(v, &mut self.names),
            "namesize" => num(v, &mut self.name_size),
            "nameweight" => num(v, &mut self.name_weight),
            "text" => col(v, &mut self.text),
            "textopacity" => num(v, &mut self.text_op),
            _ if k.starts_with("highlight") => self.highlight.set(&k["highlight".len()..], v),
            "gapx" => num(v, &mut self.gap_x),
            "gapy" => num(v, &mut self.gap_y),
            "listgap" => num(v, &mut self.list_gap),
            "maxcols" => num(v, &mut self.max_cols),
            "maxrows" => num(v, &mut self.max_rows),
            "offset" => num(v, &mut self.offset),
            "backdrop" => flag(v, &mut self.backdrop),
            "backdropcolor" => col(v, &mut self.backdrop_color),
            "backdropopacity" => num(v, &mut self.backdrop_op),
            "backdropopacityoff" => {
                // 数でなければ、指定なしのまま
                let mut x = i32::MIN;
                num(v, &mut x);
                if x != i32::MIN {
                    self.backdrop_op_off = Some(x);
                }
            }
            "backdropblur" => flag(v, &mut self.backdrop_blur),
            "background" => {
                if let Some(x) = PanelBg::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                    self.bg = *x
                }
            }
            "image" => self.image = safe_rel(v),
            "sliceleft" => num(v, &mut self.slice[0]),
            "slicetop" => num(v, &mut self.slice[1]),
            "sliceright" => num(v, &mut self.slice[2]),
            "slicebottom" => num(v, &mut self.slice[3]),
            "imagescale" => num(v, &mut self.image_scale),
            "tail" => self.tail = safe_rel(v),
            "arealeft" => num(v, &mut self.area[0]),
            "areatop" => num(v, &mut self.area[1]),
            "areawidth" => num(v, &mut self.area[2]),
            "areaheight" => num(v, &mut self.area[3]),
            "titlex" => num(v, &mut self.title_pos[0]),
            "titley" => num(v, &mut self.title_pos[1]),
            "imagex" => num(v, &mut self.image_x),
            "imagey" => num(v, &mut self.image_y),
            "flip" => flag(v, &mut self.flip),
            "minscale" => num(v, &mut self.min_scale),
            "titleline" => self.title_line = safe_rel(v),
            "titlelinescale" => num(v, &mut self.title_line_scale),
            "titleliney" => num(v, &mut self.title_line_y),
            _ => return false,
        }
        true
    }

    fn clamp(&mut self) {
        for c in [&mut self.panel, &mut self.panel2, &mut self.border, &mut self.shadow_color, &mut self.title_color, &mut self.text, &mut self.backdrop_color] {
            *c &= 0xFFFFFF;
        }
        for o in [&mut self.panel_op, &mut self.panel2_op, &mut self.border_op, &mut self.shadow_op, &mut self.title_op, &mut self.text_op, &mut self.backdrop_op] {
            *o = lim::c(*o, lim::PCT.load);
        }
        self.backdrop_op_off = self.backdrop_op_off.map(|o| lim::c(o, lim::PCT.load));
        self.radius = lim::c(self.radius, lim::FO_RADIUS.load);
        self.pad = lim::c(self.pad, lim::FO_PAD.load);
        self.arrow = lim::c(self.arrow, lim::FO_ARROW.load);
        // 以前の「大きさ 0 で矢印なし」は、矢印を出さない設定として読む
        if self.arrow == 0 {
            self.show_arrow = false;
            self.arrow = 12;
        }
        self.border_w = lim::c(self.border_w, lim::FO_BORDER_W.load);
        self.shadow_size = lim::c(self.shadow_size, lim::FO_SHADOW_SIZE.load);
        self.shadow_y = lim::c(self.shadow_y, lim::FO_SHADOW_Y.load);
        self.title_size = lim::c(self.title_size, lim::FO_TITLE_SIZE.load);
        self.title_weight = lim::c(self.title_weight, lim::WEIGHT);
        self.icon_scale = lim::c(self.icon_scale, lim::FO_ICON_SCALE.load);
        self.name_size = if self.name_size <= 0 { 0 } else { lim::c(self.name_size, lim::FO_NAME_SIZE.load) };
        self.name_weight = lim::c(self.name_weight, lim::WEIGHT);
        self.highlight.clamp();
        self.gap_x = lim::c(self.gap_x, lim::FO_GAP.load);
        self.gap_y = lim::c(self.gap_y, lim::FO_GAP.load);
        self.list_gap = lim::c(self.list_gap, lim::FO_LIST_GAP.load);
        self.max_cols = lim::c(self.max_cols, lim::FO_MAX.load);
        self.max_rows = lim::c(self.max_rows, lim::FO_MAX.load);
        self.offset = lim::c(self.offset, lim::FO_OFFSET.load);
        for v in self.slice.iter_mut() {
            *v = lim::c(*v, lim::FO_SLICE);
        }
        self.image_scale = lim::c(self.image_scale, lim::FO_IMG_SCALE.load);
        for v in self.area.iter_mut() {
            *v = lim::c(*v, lim::FO_AREA);
        }
        for v in self.title_pos.iter_mut() {
            *v = lim::c(*v, lim::FO_TITLE_POS);
        }
        self.image_x = lim::c(self.image_x, lim::FO_IMAGE_POS.load);
        self.image_y = lim::c(self.image_y, lim::FO_IMAGE_POS.load);
        self.min_scale = lim::c(self.min_scale, lim::FO_MIN_SCALE.load);
        self.title_line_scale = lim::c(self.title_line_scale, lim::FO_LINE_SCALE.load);
        self.title_line_y = lim::c(self.title_line_y, lim::FO_LINE_Y.load);
    }

    /// ini に書く。`view` で、その形式で使う項目だけを書く。
    fn write(&self, o: &mut String, view: FolderView) {
        let b = |x: bool| if x { "1" } else { "0" };
        let list = view == FolderView::List;
        let grid = view == FolderView::Grid;
        let balloon = view == FolderView::Balloon;
        if !list {
            let _ = writeln!(o, "; 背景の種類：Shape（図形） / Slice（画像を中身に合わせて伸ばす） / Image（画像を伸ばさない）");
            let _ = writeln!(o, "Background={}", self.bg.key());
            let _ = writeln!(o, "; 図形の背景。グラデーションは上 → 下（上が Panel）");
            let _ = writeln!(o, "Panel=#{:06X}", self.panel);
            let _ = writeln!(o, "PanelOpacity={}", self.panel_op);
            let _ = writeln!(o, "Gradient={}", b(self.gradient));
            let _ = writeln!(o, "Panel2=#{:06X}", self.panel2);
            let _ = writeln!(o, "Panel2Opacity={}", self.panel2_op);
            let _ = writeln!(o, "Radius={}", self.radius);
            if grid {
                let _ = writeln!(o, "; 内側の余白（これに 8 を足す）");
            } else {
                let _ = writeln!(o, "; 内側の余白");
            }
            let _ = writeln!(o, "Padding={}", self.pad);
            if balloon {
                let _ = writeln!(o, "; 矢印（しっぽの画像も含む）を出すか、と矢印の大きさ");
                let _ = writeln!(o, "ShowArrow={}", b(self.show_arrow));
                let _ = writeln!(o, "Arrow={}", self.arrow);
            }
            let _ = writeln!(o, "Border=#{:06X}", self.border);
            let _ = writeln!(o, "BorderOpacity={}", self.border_op);
            let _ = writeln!(o, "BorderWidth={}", self.border_w);
            let _ = writeln!(o, "Shadow={}", b(self.shadow));
            let _ = writeln!(o, "ShadowColor=#{:06X}", self.shadow_color);
            let _ = writeln!(o, "ShadowOpacity={}", self.shadow_op);
            let _ = writeln!(o, "ShadowSize={}", self.shadow_size);
            let _ = writeln!(o, "ShadowY={}", self.shadow_y);
            let _ = writeln!(o, "; 画像の背景（テーマのフォルダからの相対パス）。伸ばさない縁・範囲・位置は画像の px、拡大率は %");
            let _ = writeln!(o, "Image={}", self.image);
            let _ = writeln!(o, "ImageScale={}", self.image_scale);
            let _ = writeln!(o, "SliceLeft={}", self.slice[0]);
            let _ = writeln!(o, "SliceTop={}", self.slice[1]);
            let _ = writeln!(o, "SliceRight={}", self.slice[2]);
            let _ = writeln!(o, "SliceBottom={}", self.slice[3]);
            if balloon {
                let _ = writeln!(o, "; 画像を伸ばすときのしっぽ（矢印）の画像。下のドック用に作る");
                let _ = writeln!(o, "Tail={}", self.tail);
            }
            let _ = writeln!(o, "; 画像を伸ばさないときの、アイテムを並べる範囲（左・上・幅・高さ）とフォルダ名の位置");
            let _ = writeln!(o, "AreaLeft={}", self.area[0]);
            let _ = writeln!(o, "AreaTop={}", self.area[1]);
            let _ = writeln!(o, "AreaWidth={}", self.area[2]);
            let _ = writeln!(o, "AreaHeight={}", self.area[3]);
            let _ = writeln!(o, "TitleX={}", self.title_pos[0]);
            let _ = writeln!(o, "TitleY={}", self.title_pos[1]);
            let _ = writeln!(o, "; 画像を伸ばさないときの、位置の調整（px）と左右反転");
            let _ = writeln!(o, "ImageX={}", self.image_x);
            let _ = writeln!(o, "ImageY={}", self.image_y);
            let _ = writeln!(o, "Flip={}", b(self.flip));
            let _ = writeln!(o, "; 中身が入りきらないとき、アイコンを縮める下限（%）");
            let _ = writeln!(o, "MinScale={}", self.min_scale);
            let _ = writeln!(o, "; 文字のフォント（空ならラベルと同じ）");
            let _ = writeln!(o, "Font={}", self.font);
            let _ = writeln!(o, "; フォルダ名（フォルダの名前が空欄なら出さない）。配置：Center（中央） / Left（左）");
            let _ = writeln!(o, "TitleSize={}", self.title_size);
            let _ = writeln!(o, "TitleWeight={}", self.title_weight);
            let _ = writeln!(o, "TitleColor=#{:06X}", self.title_color);
            let _ = writeln!(o, "TitleOpacity={}", self.title_op);
            let _ = writeln!(o, "TitleAlign={}", self.title_align.key());
            let _ = writeln!(o, "; フォルダ名の下の飾り線の画像（空ならなし）、拡大率（%）、位置の調整（px。プラスで下）");
            let _ = writeln!(o, "TitleLine={}", self.title_line);
            let _ = writeln!(o, "TitleLineScale={}", self.title_line_scale);
            let _ = writeln!(o, "TitleLineY={}", self.title_line_y);
        }
        let _ = writeln!(o, "; 中のアイコンの大きさ（ドックのアイコンに対する %）");
        let _ = writeln!(o, "IconScale={}", self.icon_scale);
        let _ = writeln!(o, "; 中のアイテムの名前（NameSize=0 でドックのラベルと同じ大きさ）");
        let _ = writeln!(o, "Names={}", b(self.names));
        let _ = writeln!(o, "NameSize={}", self.name_size);
        if !list {
            let _ = writeln!(o, "NameWeight={}", self.name_weight);
            let _ = writeln!(o, "Text=#{:06X}", self.text);
            let _ = writeln!(o, "TextOpacity={}", self.text_op);
        }
        self.highlight.write(o, false);
        if list {
            let _ = writeln!(o, "; アイコンの間隔（px）");
            let _ = writeln!(o, "ListGap={}", self.list_gap);
            let _ = writeln!(o, "; 1 ページに並べる最大数（0 で自動。入りきらない分は次のページ）");
            let _ = writeln!(o, "MaxRows={}", self.max_rows);
        } else {
            let _ = writeln!(o, "; アイテムの間隔の調整（px。0 で既定、マイナスで詰める）");
            let _ = writeln!(o, "GapX={}", self.gap_x);
            let _ = writeln!(o, "GapY={}", self.gap_y);
            let _ = writeln!(o, "; 1 ページに並べる横と縦の最大数（0 で自動。入りきらない分は次のページ）");
            let _ = writeln!(o, "MaxCols={}", self.max_cols);
            let _ = writeln!(o, "MaxRows={}", self.max_rows);
        }
        if !grid {
            let _ = writeln!(o, "; ドックからの距離の調整（px。0 で既定の 6 px）");
            let _ = writeln!(o, "Offset={}", self.offset);
        }
        if grid {
            let _ = writeln!(o, "; 画面全体に出す背景（BackdropBlur=1 で後ろをぼかす）");
            let _ = writeln!(o, "Backdrop={}", b(self.backdrop));
            let _ = writeln!(o, "BackdropColor=#{:06X}", self.backdrop_color);
            let _ = writeln!(o, "BackdropOpacity={}", self.backdrop_op);
            if let Some(x) = self.backdrop_op_off {
                let _ = writeln!(o, "; Windows の「透明効果」がオフで、ぼかせないときの不透明度（無ければ BackdropOpacity と同じ）");
                let _ = writeln!(o, "BackdropOpacityOff={x}");
            }
            let _ = writeln!(o, "BackdropBlur={}", b(self.backdrop_blur));
        }
    }
}

/// フォルダの見た目
#[derive(Clone, Debug, PartialEq)]
pub struct FolderStyle {
    /// ドック上のフォルダのアイコンの台（中身を 2x2 で並べる下地）
    pub plate: u32,
    pub plate_op: i32,
    /// 台のグラデーション（上 → 下。上が plate）
    pub plate_grad: bool,
    pub plate2: u32,
    pub plate2_op: i32,
    /// 台の角丸（台の幅に対する %。50 で丸）
    pub plate_radius: i32,
    /// 台の大きさ（アイコンの枠に対する %）
    pub plate_size: i32,
    /// 台の内側の余白と、中のアイコン同士の間隔（アイコンの枠に対する %）
    pub plate_pad: i32,
    pub plate_gap: i32,
    /// 台の縁取り（太さは通常の大きさのときの px。0 で縁取りなし）
    pub plate_border: u32,
    pub plate_border_op: i32,
    pub plate_border_w: i32,
    /// 台の光沢（上半分のハイライト）
    pub plate_gloss: bool,
    pub plate_gloss_op: i32,
    /// 開いている間に、中身を消した台に出すもの（色は矢印だけ。大きさは台の幅に対する %）
    pub mark: OpenMark,
    pub mark_color: u32,
    pub mark_op: i32,
    pub mark_size: i32,
    pub mark_image: String,
    /// 開いたときの見た目（縦に展開・吹き出し・パネル）
    pub list: PopupStyle,
    /// 縦に展開の名前の見た目（None ならドックのラベルと同じ）
    pub list_label: Option<LabelStyle>,
    pub balloon: PopupStyle,
    pub grid: PopupStyle,
}

impl Default for FolderStyle {
    fn default() -> Self {
        FolderStyle {
            plate: 0xFFFFFF,
            plate_op: 28,
            plate_grad: false,
            plate2: 0xFFFFFF,
            plate2_op: 12,
            plate_radius: 25,
            plate_size: 88,
            plate_pad: 12,
            plate_gap: 6,
            plate_border: 0xFFFFFF,
            plate_border_op: 20,
            plate_border_w: 1,
            plate_gloss: false,
            plate_gloss_op: 30,
            mark: OpenMark::None,
            mark_color: 0xFFFFFF,
            mark_op: 85,
            mark_size: 40,
            mark_image: String::new(),
            list: PopupStyle { highlight: Highlight::list(), ..Default::default() },
            list_label: None,
            balloon: PopupStyle::default(),
            grid: PopupStyle::default(),
        }
    }
}

impl FolderStyle {
    /// 表示形式の見た目。
    pub fn style(&self, v: FolderView) -> &PopupStyle {
        match v {
            FolderView::List => &self.list,
            FolderView::Balloon => &self.balloon,
            FolderView::Grid => &self.grid,
        }
    }
    pub fn style_mut(&mut self, v: FolderView) -> &mut PopupStyle {
        match v {
            FolderView::List => &mut self.list,
            FolderView::Balloon => &mut self.balloon,
            FolderView::Grid => &mut self.grid,
        }
    }
}

/// 表示形式ごとの見た目の ini の節の名前
fn view_section(v: FolderView) -> &'static str {
    match v {
        FolderView::List => "FolderList",
        FolderView::Balloon => "FolderBalloon",
        FolderView::Grid => "FolderPanel",
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Theme {
    pub name: String,
    /// このテーマの標準スタイル（本体の設定で「テーマに従う」を選んだ項目に使う）
    pub standard: Standard,
    pub kind: Kind,
    /// アイコンと背景の縁側の間隔
    pub pad_edge: i32,
    /// アイコンと背景の内側の間隔（負にすると背景がアイコンより薄くなる）
    pub pad_inner: i32,
    /// 両端の余白
    pub pad_ends: i32,
    /// 背景位置のオフセット（正で背景がアイコンに対して縁側へ下がる）
    pub bg_offset: i32,
    pub shape: Shape,
    pub image: ImageSkin,
    pub icon: IconStyle,
    pub label: LabelStyle,
    pub sep: SepStyle,
    /// ドックのアイコンのハイライト（出すかどうかは標準スタイルと本体の設定）
    pub dock_highlight: Highlight,
    pub folder: FolderStyle,
    /// テーマのアイコン（[Icons]）。キーは小文字のファイル名（explorer.exe など）か特別な名前、値はテーマのフォルダからの相対パス
    pub icons: Vec<(String, String)>,
    /// 読めなかった内容（保存するときに残す）
    keep: Keep,
}

/// theme.ini の、このバージョンが読めなかった内容。
#[derive(Clone, Debug, Default, PartialEq)]
struct Keep {
    /// 1 行目の説明（作った人が書いたもの）
    title: Option<String>,
    /// 節（小文字）ごとの、知らないキーと利用者のコメント
    extra: Vec<(String, Vec<String>)>,
    /// 節ごとの、解釈できない値などの元の行
    kept: Vec<(String, Vec<Kept>)>,
    /// 知らない節（見出しの行から、次の見出しの前まで）
    sections: Vec<Vec<String>>,
}

/// 節（小文字）の中身。無ければ足す。
fn slot<'a, T>(v: &'a mut Vec<(String, Vec<T>)>, sec: &str) -> &'a mut Vec<T> {
    let i = v.iter().position(|x| x.0 == sec).unwrap_or_else(|| {
        v.push((sec.to_string(), Vec::new()));
        v.len() - 1
    });
    &mut v[i].1
}

/// このバージョンが読む節
fn known_section(sec: &str) -> bool {
    matches!(sec, "theme" | "standard" | "shape" | "image" | "icon" | "label" | "separator" | "dockhighlight" | "folder" | "folderlistlabel" | "icons") || FolderView::ALL.iter().any(|v| view_section(*v).eq_ignore_ascii_case(sec))
}

/// 今は書かないが、読む意味のあるキー（以前の書き方と、その表示形式では使わない項目）。保存すると今の書き方に置き換わる。
fn old_key(sec: &str, k: &str, v: &str) -> bool {
    match (sec, k) {
        ("icon", "showindicator") | ("label", "show" | "bold") | ("folder", "dockabove" | "view") => true,
        ("standard", "view" | "show") => true,
        ("dockhighlight", "highlightrange") => true,
        (s, _) if s.starts_with("folder") && s != "folderlistlabel" => match k {
            "backdropopacityoff" => v.parse::<i32>().is_ok(),
            _ if k.starts_with("highlight") => sec == "folder" || k == "highlightrange",
            _ => k.starts_with("hover") || PopupStyle::default().set(k, v),
        },
        _ => false,
    }
}

/// こちらが theme.ini に書くコメント（読むときに、利用者のコメントと見分ける）。
fn generated_comments() -> &'static std::collections::HashSet<String> {
    static SET: std::sync::OnceLock<std::collections::HashSet<String>> = std::sync::OnceLock::new();
    SET.get_or_init(|| {
        let mut t = Theme { icons: vec![("a".into(), "b".into())], ..Theme::default() };
        for v in FolderView::ALL {
            t.folder.style_mut(v).backdrop_op_off = Some(1);
        }
        t.folder.list_label = Some(LabelStyle::default());
        let now = t.plain_ini();
        let old = now.replace("テーマに従う", "テーマの標準");
        let mut set: std::collections::HashSet<String> = now.lines().chain(old.lines()).filter(|l| l.starts_with(';')).map(String::from).collect();
        // 以前のバージョンが書いていたコメント。説明を変えたら、前の文をここに足す（足さないと、利用者のコメントとして二重に残る）
        for old in [
            "; カーソルを合わせたアイテムのハイライト。塗り（グラデーションは上 → 下。上が HighlightColor）",
            "; 縁取り（太さ 0 で無し）",
            "; 角丸と、囲む範囲から広げる余白（px。マイナスで内側へ縮める）",
            "; 押している間の濃さ（ふだんの不透明度に対する %）",
            "; 背景の種類：Shape（図形） / Slice（画像を 9 分割で伸ばす） / Image（画像をそのまま）",
            "; 画像の背景（テーマのフォルダからの相対パス）。分割位置・範囲・位置は画像の px、拡大率は %",
            "; 9 分割のときの矢印（しっぽ）の画像。下のドックに向けた形で描く",
            "; 画像をそのまま使うときの、アイコンを並べる範囲（左・上・幅・高さ）とフォルダ名の位置",
            "; 画像をそのまま使うときの位置の調整（px）と左右反転",
            "; フォルダ名の下の飾り線の画像（空ならなし）、拡大率（%）、位置の調整（px。正で下）",
            "; アイテムの間隔の調整（px。0 で標準、マイナスで詰める）",
            "; ドックからの距離の調整（px）",
            "; 起動中のアプリケーションのインジケータ",
            "; カーソルを合わせたドックのアイコン: ズームする、ハイライトを付ける（見た目は [DockHighlight]）",
            "; 正で画面の縁側",
            "; 起動中のアプリケーションのインジケータ（点）",
            "; アイコン（画面の縁側の端）からの距離。マイナスでアイコンに重ねる",
            "; ドックの背景（画面の縁側の端）からの距離。マイナスで背景の外に出す",
            "; 区切りの前後の余白（アイコンの間隔とは別）",
            "; 背景の縁側・内側から空ける長さ",
            "; フォルダアイコン（ドックの上のフォルダ。中身を並べる下地）",
            "; 角丸（フォルダアイコンの幅に対する %。50 で丸）、大きさ・余白・間隔（アイコンの枠に対する %）",
        ] {
            set.insert(old.to_string());
        }
        // 「フォルダアイコン」が「フォルダタイル」だったときのコメント
        set.insert("; フォルダタイル（ドックの上のフォルダのアイコンで、中身を並べる下地）".into());
        let renamed: Vec<String> = set.iter().filter(|l| l.contains("フォルダアイコン")).map(|l| l.replace("フォルダアイコン", "フォルダタイル")).collect();
        set.extend(renamed);
        set
    })
}

impl Default for Theme {
    fn default() -> Self {
        Theme {
            name: BUILTIN.to_string(),
            standard: Standard::default(),
            kind: Kind::Shape,
            pad_edge: 6,
            pad_inner: 6,
            pad_ends: 6,
            bg_offset: 0,
            shape: Shape::default(),
            image: ImageSkin::default(),
            icon: IconStyle::default(),
            label: LabelStyle::default(),
            sep: SepStyle::default(),
            dock_highlight: Highlight::dock(),
            folder: FolderStyle::default(),
            icons: Vec::new(),
            keep: Keep::default(),
        }
    }
}

/// テーマの標準スタイル。そのテーマが想定する標準の使い方で、本体の設定で「テーマに従う」を選んだ項目に使う。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Standard {
    /// フォルダの表示形式
    pub view: FolderView,
    /// ラベルを表示する
    pub labels: bool,
    /// 起動中のアプリケーションのインジケータを表示する
    pub indicator: bool,
    /// パネルの画面全体の背景を出している間、ドックを背景の上に出す
    pub dock_above: bool,
    /// カーソルを合わせたアイコンをズームする
    pub zoom: bool,
    /// カーソルを合わせたアイコンにハイライトを付ける
    pub highlight: bool,
}

impl Default for Standard {
    fn default() -> Self {
        Standard { view: FolderView::Balloon, labels: true, indicator: true, dock_above: true, zoom: true, highlight: false }
    }
}

impl Standard {
    /// [Standard] のキー（旧形式の [Icon] ShowIndicator・[Label] Show・[Folder] View・[Folder] DockAbove も同じ名前で渡す）。
    fn set(&mut self, k: &str, v: &str) {
        match k {
            "folderview" | "view" => {
                if let Some(x) = FolderView::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                    self.view = *x
                }
            }
            "showlabels" | "show" => {
                if let Some(x) = parse_bool(v) {
                    self.labels = x
                }
            }
            "showindicator" => {
                if let Some(x) = parse_bool(v) {
                    self.indicator = x
                }
            }
            "dockabove" => {
                if let Some(x) = parse_bool(v) {
                    self.dock_above = x
                }
            }
            "zoom" => {
                if let Some(x) = parse_bool(v) {
                    self.zoom = x
                }
            }
            "highlight" => {
                if let Some(x) = parse_bool(v) {
                    self.highlight = x
                }
            }
            _ => {}
        }
    }
}

/// フォルダ名に使えない文字を取り除く。
pub fn sanitize_name(s: &str) -> String {
    let t: String = s
        .chars()
        .filter(|c| !matches!(c, '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|') && !c.is_control())
        .collect();
    t.trim().trim_end_matches('.').trim().to_string()
}

/// テーマの名前として安全か（1 つのフォルダ名で、`..` などでテーマのフォルダの外を指さない）。
pub fn is_safe_name(name: &str) -> bool {
    !name.is_empty() && sanitize_name(name) == name && !name.starts_with('.')
}

/// テーマのフォルダからの相対パスとして安全なら、そのまま返す。絶対パスや `..` を含むものは空にする
/// （配布されたテーマが、テーマのフォルダの外のファイルを指さないように）。
pub fn safe_rel(v: &str) -> String {
    use std::path::Component;
    let v = v.trim();
    if v.is_empty() {
        return String::new();
    }
    let ok = Path::new(v).components().all(|c| matches!(c, Component::Normal(_) | Component::CurDir));
    if ok {
        v.to_string()
    } else {
        crate::log!("テーマのフォルダの外を指すパスは使いません: {v}");
        String::new()
    }
}

/// 保存済みのテーマ名（標準があれば先頭）。
pub fn list(dir: &Path) -> Vec<String> {
    let mut v: Vec<String> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.path().join("theme.ini").is_file())
                .filter_map(|e| e.file_name().to_str().map(|s| s.to_string()))
                // 保存の途中の作業用フォルダ（. で始まる）は出さない
                .filter(|n| !n.starts_with('.'))
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| (a != BUILTIN, a).cmp(&(b != BUILTIN, b)));
    v
}

/// 初めの内容の「標準」。
pub fn builtin() -> Theme {
    Theme::parse(BUILTIN_INI, BUILTIN)
}

/// 保存済みのテーマか。
pub fn exists(dir: &Path, name: &str) -> bool {
    is_safe_name(name) && dir.join(name).join("theme.ini").is_file()
}

/// 選んでいるテーマ `name` が無くなっていたら、代わりに使う「標準」があるようにする（無ければ初めの内容で作る）。
/// 作ったら true。
pub fn ensure(dir: &Path, name: &str) -> bool {
    if exists(dir, name) || exists(dir, BUILTIN) {
        return false;
    }
    let to = dir.join(BUILTIN);
    // 画像などが残っているかもしれないので、フォルダは消さずに theme.ini だけを足す
    match std::fs::create_dir_all(&to).and_then(|_| std::fs::write(to.join("theme.ini"), BUILTIN_INI)) {
        Ok(()) => {
            crate::log!("テーマ「{BUILTIN}」を作り直しました");
            true
        }
        Err(e) => {
            crate::log!("テーマ「{BUILTIN}」を作れません: {e}");
            false
        }
    }
}

/// 配布されたテーマの zip を `themes` に入れる。zip の展開には Windows の tar.exe を使う。
/// zip の中で theme.ini のあるフォルダ（zip の直下に theme.ini があれば zip の名前）をテーマとして入れる。
/// 同じ名前があるときは `on_conflict` に聞く（Some(true) で上書き、Some(false) で別の名前、None で入れない）。
/// 入れたテーマの名前を返す。
pub fn import_zip(zip: &Path, themes: &Path, mut on_conflict: impl FnMut(&str) -> Option<bool>) -> Result<Vec<String>, String> {
    use std::os::windows::process::CommandExt;
    let tmp = std::env::temp_dir().join(format!(concat!(env!("CARGO_PKG_NAME"), "-import-{}"), unique_tag()));
    std::fs::create_dir_all(&tmp).map_err(|e| format!("作業用のフォルダを作れません: {e}"))?;
    let sys = std::env::var_os("SystemRoot").map(PathBuf::from).unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let tar = sys.join("System32").join("tar.exe");
    let out = std::process::Command::new(&tar)
        .arg("-xf")
        .arg(zip)
        .arg("-C")
        .arg(&tmp)
        .creation_flags(0x0800_0000) // CREATE_NO_WINDOW
        .output();
    let result = (|| {
        let out = out.map_err(|e| format!("zip を展開できません（{}）: {e}", tar.display()))?;
        if !out.status.success() {
            return Err(format!("zip を展開できません: {}", String::from_utf8_lossy(&out.stderr).trim()));
        }
        // theme.ini のあるフォルダを探す（3 階層まで）
        let mut found: Vec<(String, PathBuf)> = Vec::new();
        let stem = zip.file_stem().and_then(|s| s.to_str()).unwrap_or("読み込んだテーマ").to_string();
        fn walk(dir: &Path, depth: u32, found: &mut Vec<(String, PathBuf)>) {
            if dir.join("theme.ini").is_file() {
                let name = dir.file_name().and_then(|s| s.to_str()).unwrap_or("").to_string();
                found.push((name, dir.to_path_buf()));
                return;
            }
            if depth == 0 {
                return;
            }
            if let Ok(rd) = std::fs::read_dir(dir) {
                let mut subs: Vec<PathBuf> = rd.filter_map(|e| e.ok()).map(|e| e.path()).filter(|p| p.is_dir()).collect();
                subs.sort();
                for p in subs {
                    walk(&p, depth - 1, found);
                }
            }
        }
        walk(&tmp, 3, &mut found);
        if found.is_empty() {
            return Err("zip の中に theme.ini が見つかりません。".to_string());
        }
        let mut done = Vec::new();
        for (name, src) in found {
            let name = sanitize_name(if src == tmp || name.is_empty() { &stem } else { &name });
            let name = if name.is_empty() { sanitize_name(&stem) } else { name };
            let used = list(themes);
            let mut dest_name = name.clone();
            if used.iter().any(|u| u.eq_ignore_ascii_case(&name)) {
                match on_conflict(&name) {
                    None => continue,
                    // フォルダの名前の大文字と小文字は、今のものに合わせる
                    Some(true) => dest_name = used.iter().find(|u| u.eq_ignore_ascii_case(&name)).cloned().unwrap_or(name),
                    Some(false) => {
                        let mut k = 2;
                        while used.iter().any(|u| u.eq_ignore_ascii_case(&dest_name)) {
                            dest_name = format!("{name} ({k})");
                            k += 1;
                        }
                    }
                }
            }
            replace_dir(themes, &dest_name, |work| copy_dir(&src, work)).map_err(|e| format!("「{dest_name}」をコピーできません: {e}"))?;
            done.push(dest_name);
        }
        Ok(done)
    })();
    let _ = std::fs::remove_dir_all(&tmp);
    result
}

/// 作業用のフォルダの名前に付ける、毎回違う文字列。
fn unique_tag() -> String {
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    format!("{}-{ms}-{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed))
}

/// `dir\<name>` の中身を、`fill` が作業用のフォルダに作ったものに入れ替える。全部できてから入れ替えるので、
/// 途中で失敗しても元のフォルダは消えず、新旧が混ざることもない。
pub fn replace_dir(dir: &Path, name: &str, fill: impl FnOnce(&Path) -> std::io::Result<()>) -> std::io::Result<()> {
    let dest = dir.join(name);
    let tag = unique_tag();
    let work = dir.join(format!(".{name}.saving-{tag}"));
    let old = dir.join(format!(".{name}.old-{tag}"));
    let result = (|| {
        std::fs::create_dir_all(&work)?;
        fill(&work)?;
        // 元を退けてから、作業用のフォルダを本来の名前にする
        if !dest.exists() {
            return std::fs::rename(&work, &dest);
        }
        std::fs::rename(&dest, &old)?;
        if let Err(e) = std::fs::rename(&work, &dest) {
            let _ = std::fs::rename(&old, &dest);
            return Err(e);
        }
        let _ = std::fs::remove_dir_all(&old);
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&work);
    }
    result
}

pub fn copy_dir(src: &Path, dest: &Path) -> std::io::Result<()> {
    std::fs::create_dir_all(dest)?;
    for e in std::fs::read_dir(src)? {
        let e = e?;
        let p = e.path();
        let to = dest.join(e.file_name());
        if p.is_dir() {
            copy_dir(&p, &to)?;
        } else {
            std::fs::copy(&p, &to)?;
        }
    }
    Ok(())
}

impl Theme {
    /// [Icons] からアイコンを探す（`keys` は小文字で先に見るものから）。見つかればテーマのフォルダの中のパス
    pub fn icon_for(&self, themes: &Path, keys: &[String]) -> Option<PathBuf> {
        for k in keys {
            if let Some((_, v)) = self.icons.iter().find(|(x, _)| x == k) {
                let p = Path::new(v);
                let p = if p.is_absolute() { p.to_path_buf() } else { themes.join(&self.name).join(p) };
                if p.is_file() {
                    return Some(p);
                }
            }
        }
        None
    }
}

/// テーマを読む。名前が空か、見つからない場合は「標準」。「標準」のフォルダも無ければ、その初めの内容。
pub fn load(dir: &Path, name: &str) -> Theme {
    let name = name.trim();
    let name = if name.is_empty() { BUILTIN } else { name };
    if !is_safe_name(name) {
        crate::log!("テーマの名前が正しくありません: {name}");
        return load(dir, BUILTIN);
    }
    match std::fs::read(dir.join(name).join("theme.ini")) {
        // 読めない文字コードでも、読める範囲で見た目に使う（保存は `check_writable` が止める）
        Ok(b) => match readable(&b) {
            Ok(text) => Theme::parse(&text, name),
            Err(e) => {
                crate::log!("テーマを正しく読めません: {name}: {e}");
                Theme::parse(&String::from_utf8_lossy(&b), name)
            }
        },
        Err(_) => {
            crate::log!("テーマが見つかりません: {name}");
            if name == BUILTIN { builtin() } else { load(dir, BUILTIN) }
        }
    }
}

/// theme.ini の中身を文字列にする。文字コードが違うか、テーマに見えないなら Err。
fn readable(bytes: &[u8]) -> Result<String, String> {
    let text = crate::config::decode_text(bytes)?;
    let ok = text.trim().is_empty() || text.lines().any(|l| inikeep::header(l.trim().trim_start_matches('\u{feff}').trim()).is_some_and(|(n, _)| known_section(&n.to_ascii_lowercase())));
    if ok {
        Ok(text)
    } else {
        Err("テーマの見出し（[Theme] など）が見つかりません".into())
    }
}

/// `folder` の theme.ini を上書きしてよいか。正しく読めないファイルは、内容が失われるので上書きしない。
pub fn check_writable(folder: &Path) -> std::io::Result<()> {
    match std::fs::read(folder.join("theme.ini")) {
        Ok(b) => readable(&b).map(|_| ()).map_err(|e| std::io::Error::other(format!("theme.ini を正しく読めないため、上書きしません。{e}"))),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e),
    }
}

impl Theme {
    pub fn parse(text: &str, name: &str) -> Theme {
        let mut t = Theme::read(text, name);
        if t.keep.kept.iter().any(|(_, k)| !k.is_empty()) {
            // 元の行を戻して書いたものが、同じ値に読めることを確かめる（以前の書き方と混ざっていると変わることがある）
            let plain = t.plain_ini();
            if Theme::read(&t.to_ini(), name).plain_ini() != plain {
                t.keep.kept.iter_mut().for_each(|(_, k)| inikeep::write_both(k));
                if Theme::read(&t.to_ini(), name).plain_ini() != plain {
                    debug_assert!(false, "元の行を残すと値が変わる:\n{text}");
                    t.keep.kept.clear();
                }
            }
        }
        t
    }

    fn read(text: &str, name: &str) -> Theme {
        let mut t = Theme { name: name.to_string(), ..Theme::default() };
        let mut section = String::new();
        let mut legacy: Vec<(String, String)> = Vec::new();
        let mut per: Vec<(FolderView, String, String)> = Vec::new();
        // 標準スタイル: 旧形式のキー（[Icon] ShowIndicator など）と [Standard]。[Standard] を優先する
        let mut std_old: Vec<(String, String)> = Vec::new();
        let mut own_label: Vec<(String, String)> = Vec::new();
        // 旧形式の Bold=（Weight= が無いときだけ使う。書かれた順によらない）
        let mut old_bold: Option<bool> = None;
        let mut has_weight = false;
        let mut std_new: Vec<(String, String)> = Vec::new();
        let mut keep = Keep::default();
        let mut unknown = false;
        for (n, raw) in text.lines().enumerate() {
            let line = raw.trim().trim_start_matches('\u{feff}').trim();
            let head = inikeep::header(line);
            if head.is_none() && unknown {
                if let Some(s) = keep.sections.last_mut() {
                    s.push(raw.trim_end().to_string());
                }
                continue;
            }
            if line.is_empty() {
                continue;
            }
            unknown = head.map_or(inikeep::broken_header(line), |(name, _)| !known_section(&name.to_ascii_lowercase()));
            if unknown {
                keep.sections.push(vec![line.to_string()]);
                continue;
            }
            let mut line = line;
            if let Some((name, memo)) = head {
                section = name.to_ascii_lowercase();
                if memo.is_empty() {
                    continue;
                }
                line = memo;
            }
            let pair = line.split_once('=').filter(|_| !line.starts_with([';', '#']));
            let Some((k, v)) = pair else {
                // コメントと、キーの形をしていない行
                if generated_comments().contains(line) {
                    continue;
                }
                if n == 0 && line.starts_with(';') {
                    keep.title = Some(line.to_string());
                } else {
                    slot(&mut keep.extra, &section).push(line.to_string());
                }
                continue;
            };
            let k = k.trim().to_ascii_lowercase();
            let v = v.trim();
            inikeep::note(slot(&mut keep.kept, &section), &k, line, false);
            let int = |v: &str| v.parse::<i32>().ok();
            let (s, im, ic, lb, sp, fo) = (&mut t.shape, &mut t.image, &mut t.icon, &mut t.label, &mut t.sep, &mut t.folder);
            let col = |v: &str, f: &mut u32| { if let Some(x) = parse_color(v) { *f = x } };
            let num = |v: &str, f: &mut i32| { if let Ok(x) = v.parse::<i32>() { *f = x } };
            let flag = |v: &str, f: &mut bool| { if let Some(x) = parse_bool(v) { *f = x } };
            if section == "icons" {
                let v = safe_rel(v);
                if !v.is_empty() {
                    t.icons.retain(|(x, _)| *x != k);
                    t.icons.push((k.clone(), v));
                }
                continue;
            }
            match (section.as_str(), k.as_str()) {
                ("theme", "kind") => t.kind = if v.eq_ignore_ascii_case("image") { Kind::Image } else { Kind::Shape },
                ("theme", "padedge") => int(v).map(|x| t.pad_edge = x).unwrap_or(()),
                ("theme", "padinner") => int(v).map(|x| t.pad_inner = x).unwrap_or(()),
                ("theme", "padends") => int(v).map(|x| t.pad_ends = x).unwrap_or(()),
                ("theme", "bgoffset") => int(v).map(|x| t.bg_offset = x).unwrap_or(()),
                ("shape", "fill") => parse_color(v).map(|x| s.fill = x).unwrap_or(()),
                ("shape", "fillopacity") => int(v).map(|x| s.fill_op = x).unwrap_or(()),
                ("shape", "gradient") => parse_bool(v).map(|x| s.gradient = x).unwrap_or(()),
                ("shape", "fill2") => parse_color(v).map(|x| s.fill2 = x).unwrap_or(()),
                ("shape", "fill2opacity") => int(v).map(|x| s.fill2_op = x).unwrap_or(()),
                ("shape", "gradientdirection") => {
                    if let Some(d) = GradDir::ALL.iter().find(|d| d.key().eq_ignore_ascii_case(v)) {
                        s.grad_dir = *d;
                    }
                }
                ("shape", "radius") => int(v).map(|x| s.radius = x).unwrap_or(()),
                ("shape", "border") => parse_color(v).map(|x| s.border = x).unwrap_or(()),
                ("shape", "borderopacity") => int(v).map(|x| s.border_op = x).unwrap_or(()),
                ("shape", "borderwidth") => int(v).map(|x| s.border_w = x).unwrap_or(()),
                ("shape", "gloss") => parse_bool(v).map(|x| s.gloss = x).unwrap_or(()),
                ("shape", "glosscolor") => parse_color(v).map(|x| s.gloss_color = x).unwrap_or(()),
                ("shape", "glossopacity") => int(v).map(|x| s.gloss_op = x).unwrap_or(()),
                ("shape", "glossline") => parse_bool(v).map(|x| s.gloss_line = x).unwrap_or(()),
                ("shape", "shadow") => parse_bool(v).map(|x| s.shadow = x).unwrap_or(()),
                ("shape", "shadowcolor") => parse_color(v).map(|x| s.shadow_color = x).unwrap_or(()),
                ("shape", "shadowopacity") => int(v).map(|x| s.shadow_op = x).unwrap_or(()),
                ("shape", "shadowsize") => int(v).map(|x| s.shadow_size = x).unwrap_or(()),
                ("image", "file") => im.file = safe_rel(v),
                ("image", "sliceleft") => int(v).map(|x| im.slice[0] = x).unwrap_or(()),
                ("image", "slicetop") => int(v).map(|x| im.slice[1] = x).unwrap_or(()),
                ("image", "sliceright") => int(v).map(|x| im.slice[2] = x).unwrap_or(()),
                ("image", "slicebottom") => int(v).map(|x| im.slice[3] = x).unwrap_or(()),
                ("image", "outsideleft") => int(v).map(|x| im.outside[0] = x).unwrap_or(()),
                ("image", "outsidetop") => int(v).map(|x| im.outside[1] = x).unwrap_or(()),
                ("image", "outsideright") => int(v).map(|x| im.outside[2] = x).unwrap_or(()),
                ("image", "outsidebottom") => int(v).map(|x| im.outside[3] = x).unwrap_or(()),
                ("image", "rotate") => parse_bool(v).map(|x| im.rotate = x).unwrap_or(()),
                ("image", "keepshape") => parse_bool(v).map(|x| im.keep = x).unwrap_or(()),
                ("image", "scale") => int(v).map(|x| im.scale = x).unwrap_or(()),
                ("image", "opacity") => int(v).map(|x| im.opacity = x).unwrap_or(()),
                ("icon", "shadow") => flag(v, &mut ic.shadow),
                ("icon", "shadowcolor") => col(v, &mut ic.shadow_color),
                ("icon", "shadowopacity") => num(v, &mut ic.shadow_op),
                ("icon", "shadowblur") => num(v, &mut ic.shadow_blur),
                ("icon", "shadowx") => num(v, &mut ic.shadow_dx),
                ("icon", "shadowy") => num(v, &mut ic.shadow_dy),
                ("icon", "indicatorcolor") => col(v, &mut ic.ind_color),
                ("icon", "indicatoropacity") => num(v, &mut ic.ind_op),
                ("icon", "indicatorsize") => num(v, &mut ic.ind_size),
                ("icon", "indicatorgap") => num(v, &mut ic.ind_gap),
                ("icon", "indicatorbase") => {
                    if let Some(x) = IndBase::ALL.into_iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                        ic.ind_base = x
                    }
                }
                ("icon", "indicatoredge") => num(v, &mut ic.ind_edge),
                ("icon", "opacity") => num(v, &mut ic.opacity),
                ("icon", "zoompercent") => num(v, &mut ic.zoom_percent),
                ("icon", "zoomwidth") => num(v, &mut ic.zoom_width),
                ("icon", "zoomms") => num(v, &mut ic.zoom_ms),
                ("icon", "zoomopaque") => flag(v, &mut ic.zoom_opaque),
                ("icon", "zoomstyle") => {
                    if let Some(x) = ZoomStyle::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                        ic.zoom_style = *x;
                    }
                }
                ("dockhighlight", _) => {
                    if let Some(k) = k.strip_prefix("highlight") {
                        t.dock_highlight.set(k, v);
                    }
                }
                ("standard", _) => std_new.push((k.clone(), v.to_string())),
                ("icon", "showindicator") | ("label", "show") => std_old.push((k.clone(), v.to_string())),
                // 旧形式（Bold=1/0）も読む。Weight= があればそちらを使う
                ("label", "bold") => old_bold = parse_bool(v).or(old_bold),
                ("label", "weight") => {
                    has_weight |= v.trim().parse::<i32>().is_ok();
                    lb.set(&k, v);
                }
                ("label", _) => {
                    lb.set(&k, v);
                }
                ("separator", "shape") => {
                    if let Some(x) = SepShape::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                        sp.shape = *x;
                    }
                }
                ("separator", "color") => col(v, &mut sp.color),
                ("separator", "opacity") => num(v, &mut sp.op),
                ("separator", "width") => num(v, &mut sp.width),
                ("separator", "radius") => num(v, &mut sp.radius),
                ("separator", "margin") => num(v, &mut sp.margin),
                ("separator", "edgemargin") => num(v, &mut sp.edge_margin),
                ("separator", "innermargin") => num(v, &mut sp.inner_margin),
                ("separator", "dots") => num(v, &mut sp.dots),
                ("separator", "dotsize") => num(v, &mut sp.dot_size),
                ("separator", "circle") => num(v, &mut sp.circle),
                ("folder", "plate") => col(v, &mut fo.plate),
                ("folder", "plateopacity") => num(v, &mut fo.plate_op),
                ("folder", "plategradient") => flag(v, &mut fo.plate_grad),
                ("folder", "plate2") => col(v, &mut fo.plate2),
                ("folder", "plate2opacity") => num(v, &mut fo.plate2_op),
                ("folder", "plateradius") => num(v, &mut fo.plate_radius),
                ("folder", "platesize") => num(v, &mut fo.plate_size),
                ("folder", "platepadding") => num(v, &mut fo.plate_pad),
                ("folder", "plategap") => num(v, &mut fo.plate_gap),
                ("folder", "plateborder") => col(v, &mut fo.plate_border),
                ("folder", "plateborderopacity") => num(v, &mut fo.plate_border_op),
                ("folder", "plateborderwidth") => num(v, &mut fo.plate_border_w),
                ("folder", "plategloss") => flag(v, &mut fo.plate_gloss),
                ("folder", "plateglossopacity") => num(v, &mut fo.plate_gloss_op),
                ("folder", "openmark") => {
                    if let Some(x) = OpenMark::ALL.iter().find(|x| x.key().eq_ignore_ascii_case(v)) {
                        fo.mark = *x;
                    }
                }
                ("folder", "openmarkcolor") => col(v, &mut fo.mark_color),
                ("folder", "openmarkopacity") => num(v, &mut fo.mark_op),
                ("folder", "openmarksize") => num(v, &mut fo.mark_size),
                ("folder", "openmarkimage") => fo.mark_image = safe_rel(v),
                ("folder", "dockabove") | ("folder", "view") => std_old.push((k.clone(), v.to_string())),
                // 旧形式: [Folder] に書いたパネルの項目は、3 つの形式すべてに使う（形式ごとの節があればそちらが優先）
                ("folder", _) => legacy.push((k.clone(), v.to_string())),
                ("folderlistlabel", _) => own_label.push((k.clone(), v.to_string())),
                (sec, _) if sec.starts_with("folder") => {
                    if let Some(view) = FolderView::ALL.iter().find(|x| view_section(**x).eq_ignore_ascii_case(sec)) {
                        per.push((*view, k.clone(), v.to_string()));
                    }
                }
                _ => {}
            }
        }
        for (k, x) in std_old.iter().chain(&std_new) {
            t.standard.set(k, x);
        }
        if let (Some(b), false) = (old_bold, has_weight) {
            t.label.weight = if b { 700 } else { 400 };
        }
        // 縦に展開の名前だけの見た目。書いていない項目はドックのラベルと同じ
        let mut l = t.label.clone();
        if own_label.iter().filter(|(k, x)| l.set(k, x)).count() > 0 {
            (l.size, l.gap) = (t.label.size, t.label.gap);
            t.folder.list_label = Some(l);
        }
        // 旧形式で、開いたときの見た目の節が 1 つだけなら、その見た目を 3 つの形式すべてに使う
        let present: Vec<FolderView> = FolderView::ALL.into_iter().filter(|v| per.iter().any(|p| p.0 == *v)).collect();
        let shared = (present.len() == 1).then(|| present[0]);
        for v in FolderView::ALL {
            let from = shared.unwrap_or(v);
            let mine: Vec<(&String, &String)> = legacy.iter().map(|(k, x)| (k, x)).chain(per.iter().filter(|p| p.0 == from).map(|p| (&p.1, &p.2))).collect();
            let st = t.folder.style_mut(v);
            // 以前のハイライトの書き方は、新しい書き方が 1 つも無いときだけ読む
            let old_hl = !mine.iter().any(|(k, _)| k.starts_with("highlight"));
            for (k, x) in &mine {
                if k.starts_with("hover") {
                    if old_hl {
                        st.highlight.set_old(k, x, v == FolderView::List);
                    }
                } else {
                    st.set(k, x);
                }
            }
            // 旧形式（TitleColor が無い）では、Text がフォルダ名の色も兼ねていた
            if !mine.iter().any(|(k, _)| k.as_str() == "titlecolor") {
                st.title_color = st.text;
            }
        }
        t.clamp();
        for s in &mut keep.sections {
            while s.last().is_some_and(|l| l.trim().is_empty()) {
                s.pop();
            }
        }
        // こちらが書かないキーは、知らないものだけ元の行を残す
        let plain = t.plain_ini();
        let parts = chunks(&plain);
        for (sec, kept) in &mut keep.kept {
            let chunk = parts.iter().find(|(n, _)| n == sec).map_or("", |c| c.1.as_str());
            for l in inikeep::settle_unknown(kept, chunk) {
                let (k, v) = l.split_once('=').unwrap_or((&l, ""));
                if !old_key(sec, &k.trim().to_ascii_lowercase(), v.trim()) {
                    slot(&mut keep.extra, sec).push(l);
                }
            }
        }
        keep.kept.retain(|(_, k)| !k.is_empty());
        t.keep = keep;
        t
    }

    /// theme.ini の内容。読めなかった内容も、元の節に残す。
    pub fn to_ini(&self) -> String {
        let keep = &self.keep;
        let plain = self.plain_ini();
        let mut parts = chunks(&plain);
        for (sec, _) in &keep.extra {
            if !parts.iter().any(|(n, _)| n == sec) {
                parts.push((sec.clone(), format!("[{}]\n", if sec == "icons" { "Icons" } else { sec })));
            }
        }
        let mut o = String::with_capacity(plain.len());
        for (i, (sec, text)) in parts.iter().enumerate() {
            let kept = keep.kept.iter().find(|x| x.0 == *sec).map_or(&[][..], |x| &x.1);
            let text = inikeep::restore(text, kept);
            // 次の節の説明と空行の前に足す
            let at = if i == 0 { text.len() } else { body_end(&text) };
            match &keep.title {
                Some(t) if i == 0 => {
                    let _ = writeln!(o, "{t}");
                }
                _ => o.push_str(&text[..at]),
            }
            for l in keep.extra.iter().filter(|x| x.0 == *sec).flat_map(|x| &x.1) {
                let _ = writeln!(o, "{l}");
            }
            o.push_str(&text[at..]);
        }
        for s in &keep.sections {
            let _ = writeln!(o);
            for l in s {
                let _ = writeln!(o, "{l}");
            }
        }
        o
    }

    pub fn clamp(&mut self) {
        self.pad_edge = lim::c(self.pad_edge, lim::PAD_EDGE.load);
        self.pad_inner = lim::c(self.pad_inner, lim::PAD_INNER.load);
        self.pad_ends = lim::c(self.pad_ends, lim::PAD_ENDS.load);
        self.bg_offset = lim::c(self.bg_offset, lim::BG_OFFSET.load);
        let s = &mut self.shape;
        for op in [&mut s.fill_op, &mut s.fill2_op, &mut s.border_op, &mut s.gloss_op, &mut s.shadow_op] {
            *op = lim::c(*op, lim::PCT.load);
        }
        for c in [&mut s.fill, &mut s.fill2, &mut s.border, &mut s.gloss_color, &mut s.shadow_color] {
            *c &= 0xFFFFFF;
        }
        s.radius = lim::c(s.radius, lim::RADIUS.load);
        s.border_w = lim::c(s.border_w, lim::BORDER_W.load);
        s.shadow_size = lim::c(s.shadow_size, lim::SHADOW_SIZE.load);
        let im = &mut self.image;
        for v in im.slice.iter_mut().chain(im.outside.iter_mut()) {
            *v = lim::c(*v, lim::IMG_SLICE);
        }
        im.scale = lim::c(im.scale, lim::IMG_SCALE.load);
        im.opacity = lim::c(im.opacity, lim::PCT.load);
        let ic = &mut self.icon;
        ic.shadow_color &= 0xFFFFFF;
        ic.shadow_op = lim::c(ic.shadow_op, lim::PCT.load);
        ic.shadow_blur = lim::c(ic.shadow_blur, lim::IC_SHADOW_BLUR.load);
        ic.shadow_dx = lim::c(ic.shadow_dx, lim::IC_SHADOW_POS.load);
        ic.shadow_dy = lim::c(ic.shadow_dy, lim::IC_SHADOW_POS.load);
        ic.ind_color &= 0xFFFFFF;
        ic.ind_op = lim::c(ic.ind_op, lim::PCT.load);
        ic.ind_size = lim::c(ic.ind_size, lim::IC_IND_SIZE.load);
        ic.ind_gap = lim::c(ic.ind_gap, lim::IC_IND_GAP.load);
        ic.ind_edge = lim::c(ic.ind_edge, lim::IC_IND_EDGE.load);
        ic.opacity = lim::c(ic.opacity, lim::IC_OPACITY.load);
        ic.zoom_percent = lim::c(ic.zoom_percent, lim::ZOOM_PERCENT.load);
        ic.zoom_width = lim::c(ic.zoom_width, lim::ZOOM_WIDTH.load);
        ic.zoom_ms = lim::c(ic.zoom_ms, lim::ZOOM_MS.load);
        self.label.clamp();
        if let Some(l) = &mut self.folder.list_label {
            l.clamp();
        }
        let sp = &mut self.sep;
        sp.color &= 0xFFFFFF;
        sp.op = lim::c(sp.op, lim::PCT.load);
        sp.width = lim::c(sp.width, lim::SP_WIDTH.load);
        sp.radius = lim::c(sp.radius, lim::SP_RADIUS.load);
        sp.margin = lim::c(sp.margin, lim::SP_MARGIN.load);
        sp.edge_margin = lim::c(sp.edge_margin, lim::SP_ENDS.load);
        sp.inner_margin = lim::c(sp.inner_margin, lim::SP_ENDS.load);
        sp.dots = lim::c(sp.dots, lim::SP_DOTS.load);
        sp.dot_size = lim::c(sp.dot_size, lim::SP_DOT_SIZE.load);
        sp.circle = lim::c(sp.circle, lim::SP_CIRCLE.load);
        self.dock_highlight.clamp();
        self.dock_highlight.range = HlRange::Icon; // ドックではいつもアイコンだけ
        let fo = &mut self.folder;
        for c in [&mut fo.plate, &mut fo.plate2, &mut fo.plate_border, &mut fo.mark_color] {
            *c &= 0xFFFFFF;
        }
        for o in [&mut fo.plate_op, &mut fo.plate2_op, &mut fo.plate_border_op, &mut fo.plate_gloss_op, &mut fo.mark_op] {
            *o = lim::c(*o, lim::PCT.load);
        }
        fo.plate_radius = lim::c(fo.plate_radius, lim::PLATE_RADIUS.load);
        fo.plate_size = lim::c(fo.plate_size, lim::PLATE_SIZE.load);
        fo.plate_pad = lim::c(fo.plate_pad, lim::PLATE_PAD.load);
        fo.plate_gap = lim::c(fo.plate_gap, lim::PLATE_GAP.load);
        fo.mark_size = lim::c(fo.mark_size, lim::OPEN_MARK_SIZE.load);
        fo.plate_border_w = lim::c(fo.plate_border_w, lim::PLATE_BORDER_W.load);
        for v in FolderView::ALL {
            fo.style_mut(v).clamp();
        }
    }

    /// こちらが書く内容だけの theme.ini。
    fn plain_ini(&self) -> String {
        let b = |x: bool| if x { "1" } else { "0" };
        let s = &self.shape;
        let im = &self.image;
        let mut o = String::new();
        let _ = writeln!(o, concat!("; ", env!("CARGO_PKG_NAME"), " のテーマ（UTF-8）。長さは 96DPI 基準の px、画像の分割位置は画像の px"));
        let _ = writeln!(o, "[Theme]");
        let _ = writeln!(o, "; Shape（色と形） / Image（画像）");
        let _ = writeln!(o, "Kind={}", if self.kind == Kind::Image { "Image" } else { "Shape" });
        let _ = writeln!(o, "PadEdge={}", self.pad_edge);
        let _ = writeln!(o, "PadInner={}", self.pad_inner);
        let _ = writeln!(o, "PadEnds={}", self.pad_ends);
        let _ = writeln!(o, "BgOffset={}", self.bg_offset);
        let _ = writeln!(o);
        let sd = &self.standard;
        let _ = writeln!(o, "; 標準スタイル（本体の設定で「テーマに従う」を選んだ項目に使う。本体の設定は変えない）");
        let _ = writeln!(o, "[Standard]");
        let _ = writeln!(o, "; フォルダの表示形式: List（縦に展開） / Balloon（吹き出し） / Grid（パネル）");
        let _ = writeln!(o, "FolderView={}", sd.view.key());
        let _ = writeln!(o, "ShowLabels={}", b(sd.labels));
        let _ = writeln!(o, "; 起動中のインジケーター");
        let _ = writeln!(o, "ShowIndicator={}", b(sd.indicator));
        let _ = writeln!(o, "; パネルの画面全体の背景を出している間、ドックを背景の上に出す");
        let _ = writeln!(o, "DockAbove={}", b(sd.dock_above));
        let _ = writeln!(o, "; カーソルを乗せたドックのアイコン: 拡大する、ハイライトを付ける（見た目は [DockHighlight]）");
        let _ = writeln!(o, "Zoom={}", b(sd.zoom));
        let _ = writeln!(o, "Highlight={}", b(sd.highlight));
        let _ = writeln!(o);
        let _ = writeln!(o, "[Shape]");
        let _ = writeln!(o, "Fill=#{:06X}", s.fill);
        let _ = writeln!(o, "FillOpacity={}", s.fill_op);
        let _ = writeln!(o, "Gradient={}", b(s.gradient));
        let _ = writeln!(o, "Fill2=#{:06X}", s.fill2);
        let _ = writeln!(o, "Fill2Opacity={}", s.fill2_op);
        let _ = writeln!(o, "GradientDirection={}", s.grad_dir.key());
        let _ = writeln!(o, "Radius={}", s.radius);
        let _ = writeln!(o, "Border=#{:06X}", s.border);
        let _ = writeln!(o, "BorderOpacity={}", s.border_op);
        let _ = writeln!(o, "BorderWidth={}", s.border_w);
        let _ = writeln!(o, "Gloss={}", b(s.gloss));
        let _ = writeln!(o, "GlossColor=#{:06X}", s.gloss_color);
        let _ = writeln!(o, "GlossOpacity={}", s.gloss_op);
        let _ = writeln!(o, "GlossLine={}", b(s.gloss_line));
        let _ = writeln!(o, "Shadow={}", b(s.shadow));
        let _ = writeln!(o, "ShadowColor=#{:06X}", s.shadow_color);
        let _ = writeln!(o, "ShadowOpacity={}", s.shadow_op);
        let _ = writeln!(o, "ShadowSize={}", s.shadow_size);
        let _ = writeln!(o);
        let _ = writeln!(o, "[Image]");
        let _ = writeln!(o, "File={}", im.file);
        let _ = writeln!(o, "SliceLeft={}", im.slice[0]);
        let _ = writeln!(o, "SliceTop={}", im.slice[1]);
        let _ = writeln!(o, "SliceRight={}", im.slice[2]);
        let _ = writeln!(o, "SliceBottom={}", im.slice[3]);
        let _ = writeln!(o, "OutsideLeft={}", im.outside[0]);
        let _ = writeln!(o, "OutsideTop={}", im.outside[1]);
        let _ = writeln!(o, "OutsideRight={}", im.outside[2]);
        let _ = writeln!(o, "OutsideBottom={}", im.outside[3]);
        let _ = writeln!(o, "Rotate={}", b(im.rotate));
        let _ = writeln!(o, "; 画像の形を保つ（1 なら、縁の太さを背景の厚みに合わせて自動で決め、Scale は使わない）");
        let _ = writeln!(o, "KeepShape={}", b(im.keep));
        let _ = writeln!(o, "Scale={}", im.scale);
        let _ = writeln!(o, "Opacity={}", im.opacity);
        let _ = writeln!(o);
        let ic = &self.icon;
        let _ = writeln!(o, "[Icon]");
        let _ = writeln!(o, "Shadow={}", b(ic.shadow));
        let _ = writeln!(o, "ShadowColor=#{:06X}", ic.shadow_color);
        let _ = writeln!(o, "ShadowOpacity={}", ic.shadow_op);
        let _ = writeln!(o, "ShadowBlur={}", ic.shadow_blur);
        let _ = writeln!(o, "ShadowX={}", ic.shadow_dx);
        let _ = writeln!(o, "; プラスで画面側");
        let _ = writeln!(o, "ShadowY={}", ic.shadow_dy);
        let _ = writeln!(o, "; 起動中のインジケーター（点）");
        let _ = writeln!(o, "IndicatorColor=#{:06X}", ic.ind_color);
        let _ = writeln!(o, "IndicatorOpacity={}", ic.ind_op);
        let _ = writeln!(o, "IndicatorSize={}", ic.ind_size);
        let _ = writeln!(o, "; 位置の基準: Icon（アイコン。距離は IndicatorGap） / Dock（ドック。距離は IndicatorEdge）");
        let _ = writeln!(o, "IndicatorBase={}", ic.ind_base.key());
        let _ = writeln!(o, "; アイコン（画面側の端）からの距離。マイナスでアイコンに重ねる");
        let _ = writeln!(o, "IndicatorGap={}", ic.ind_gap);
        let _ = writeln!(o, "; ドックの背景（画面側の縁）からの距離。マイナスで背景の外に出す");
        let _ = writeln!(o, "IndicatorEdge={}", ic.ind_edge);
        let _ = writeln!(o, "; カーソルが乗っていないアイコンの不透明度（10〜100 %）");
        let _ = writeln!(o, "Opacity={}", ic.opacity);
        let _ = writeln!(o, "; 拡大率（アイコンサイズに対する割合、100〜300 %）");
        let _ = writeln!(o, "ZoomPercent={}", ic.zoom_percent);
        let _ = writeln!(o, "; 拡大の広がり（左右合わせてアイコン何個分か、2〜12）");
        let _ = writeln!(o, "ZoomWidth={}", ic.zoom_width);
        let _ = writeln!(o, "; 拡大の形: Bubble（なだらか） / Plateau（両隣も大きく） / Flat（1個だけ）");
        let _ = writeln!(o, "ZoomStyle={}", ic.zoom_style.key());
        let _ = writeln!(o, "; 拡大にかかる時間（ms）");
        let _ = writeln!(o, "ZoomMs={}", ic.zoom_ms);
        let _ = writeln!(o, "; 拡大中は不透明にする");
        let _ = writeln!(o, "ZoomOpaque={}", b(ic.zoom_opaque));
        let _ = writeln!(o);
        let lb = &self.label;
        let _ = writeln!(o, "[Label]");
        lb.write(&mut o);
        let _ = writeln!(o, "; 文字サイズ（px）");
        let _ = writeln!(o, "Size={}", lb.size);
        let _ = writeln!(o, "; アイコンとの間隔");
        let _ = writeln!(o, "Gap={}", lb.gap);
        let _ = writeln!(o);
        let sp = &self.sep;
        let _ = writeln!(o, "[Separator]");
        let _ = writeln!(o, "; Line（線） / Dots（点） / Circle（丸） / Blank（すき間だけ）");
        let _ = writeln!(o, "Shape={}", sp.shape.key());
        let _ = writeln!(o, "Color=#{:06X}", sp.color);
        let _ = writeln!(o, "Opacity={}", sp.op);
        let _ = writeln!(o, "Width={}", sp.width);
        let _ = writeln!(o, "Radius={}", sp.radius);
        let _ = writeln!(o, "; 区切りの前後の余白（区切りの前後だけ、アイコンの間隔の代わりに使う）");
        let _ = writeln!(o, "Margin={}", sp.margin);
        let _ = writeln!(o, "; 背景の縁から空ける長さ（Edge は画面側、Inner は内側）");
        let _ = writeln!(o, "EdgeMargin={}", sp.edge_margin);
        let _ = writeln!(o, "InnerMargin={}", sp.inner_margin);
        let _ = writeln!(o, "Dots={}", sp.dots);
        let _ = writeln!(o, "DotSize={}", sp.dot_size);
        let _ = writeln!(o, "Circle={}", sp.circle);
        let _ = writeln!(o);
        let fo = &self.folder;
        let _ = writeln!(o, "[DockHighlight]");
        self.dock_highlight.write(&mut o, true);
        let _ = writeln!(o);
        let _ = writeln!(o, "[Folder]");
        let _ = writeln!(o, "; フォルダアイコン（ドックの上のフォルダ）");
        let _ = writeln!(o, "Plate=#{:06X}", fo.plate);
        let _ = writeln!(o, "PlateOpacity={}", fo.plate_op);
        let _ = writeln!(o, "; フォルダアイコンのグラデーション（上 → 下。上が Plate）");
        let _ = writeln!(o, "PlateGradient={}", b(fo.plate_grad));
        let _ = writeln!(o, "Plate2=#{:06X}", fo.plate2);
        let _ = writeln!(o, "Plate2Opacity={}", fo.plate2_op);
        let _ = writeln!(o, "; 角丸（フォルダアイコンの幅に対する %。50 で丸）、大きさ・余白・間隔（アイコンの大きさに対する %）");
        let _ = writeln!(o, "PlateRadius={}", fo.plate_radius);
        let _ = writeln!(o, "PlateSize={}", fo.plate_size);
        let _ = writeln!(o, "PlatePadding={}", fo.plate_pad);
        let _ = writeln!(o, "PlateGap={}", fo.plate_gap);
        let _ = writeln!(o, "; 縁取り（太さは通常の大きさのときの px。0 で縁取りなし）");
        let _ = writeln!(o, "PlateBorder=#{:06X}", fo.plate_border);
        let _ = writeln!(o, "PlateBorderOpacity={}", fo.plate_border_op);
        let _ = writeln!(o, "PlateBorderWidth={}", fo.plate_border_w);
        let _ = writeln!(o, "PlateGloss={}", b(fo.plate_gloss));
        let _ = writeln!(o, "PlateGlossOpacity={}", fo.plate_gloss_op);
        let _ = writeln!(o, "; 開いている間のアイコン（中身を消しているとき）: None（なし） / Arrow（矢印） / Image（画像）。大きさはフォルダアイコンの幅に対する %");
        let _ = writeln!(o, "OpenMark={}", fo.mark.key());
        let _ = writeln!(o, "OpenMarkColor=#{:06X}", fo.mark_color);
        let _ = writeln!(o, "OpenMarkOpacity={}", fo.mark_op);
        let _ = writeln!(o, "OpenMarkSize={}", fo.mark_size);
        let _ = writeln!(o, "OpenMarkImage={}", fo.mark_image);
        for v in FolderView::ALL {
            let _ = writeln!(o);
            let _ = writeln!(o, "; 開いたときの見た目（{}）", v.label());
            let _ = writeln!(o, "[{}]", view_section(v));
            fo.style(v).write(&mut o, v);
        }
        if let Some(l) = &fo.list_label {
            let _ = writeln!(o);
            let _ = writeln!(o, "; 縦に展開の名前の見た目（この節が無ければ [Label] と同じ）");
            let _ = writeln!(o, "[FolderListLabel]");
            l.write(&mut o);
        }
        if !self.icons.is_empty() {
            let _ = writeln!(o);
            let _ = writeln!(o, "[Icons]");
            let _ = writeln!(o, "; アイコンを設定していないアイテムに使うアイコン（テーマのフォルダからの相対パス）");
            let _ = writeln!(o, "; キーはファイル名（explorer.exe など）、または Recycle（ごみ箱・空）/ RecycleFull（ごみ箱・いっぱい）/ Settings（ドックの設定）");
            for (k, v) in &self.icons {
                let _ = writeln!(o, "{k}={v}");
            }
        }
        o
    }

    /// 縦に展開の名前の見た目。別に決めていなければ、ドックのラベルとまったく同じ。
    pub fn list_label(&self) -> LabelStyle {
        self.folder.list_label.as_ref().unwrap_or(&self.label).clone()
    }

    /// 画像ファイルの実際のパス。
    pub fn image_path(&self, dir: &Path) -> Option<PathBuf> {
        let f = self.image.file.trim();
        if f.is_empty() {
            return None;
        }
        let p = Path::new(f);
        Some(if p.is_absolute() { p.to_path_buf() } else { dir.join(&self.name).join(p) })
    }

    /// `folder` に保存する（相対パスの画像は `folder` の中にあるものとして扱う）。
    /// 画像がフォルダの外にあればコピーして相対パスにする。
    pub fn save_into(&mut self, folder: &Path) -> std::io::Result<()> {
        let folder = folder.to_path_buf();
        std::fs::create_dir_all(&folder)?;
        let bg = self.image.file.trim().to_string();
        let bg = (!bg.is_empty()).then(|| {
            let p = Path::new(&bg);
            if p.is_absolute() { p.to_path_buf() } else { folder.join(p) }
        });
        if let Some(src) = bg {
            if src.parent() != Some(folder.as_path()) && src.is_file() {
                let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
                let dst_name = format!("background.{ext}");
                std::fs::copy(&src, folder.join(&dst_name))?;
                self.image.file = dst_name;
            } else if let Some(fname) = src.file_name().and_then(|f| f.to_str()) {
                self.image.file = fname.to_string();
            }
        }
        // 開いたフォルダの背景としっぽ、開いている間のアイコンの画像も、フォルダの外にあればコピーする
        let mut files = vec![(&mut self.folder.mark_image, "folder-open".to_string())];
        for (v, st) in [(FolderView::List, &mut self.folder.list), (FolderView::Balloon, &mut self.folder.balloon), (FolderView::Grid, &mut self.folder.grid)] {
            let key = view_section(v).to_ascii_lowercase();
            files.extend([(&mut st.image, key.clone()), (&mut st.tail, format!("{key}-tail")), (&mut st.title_line, format!("{key}-line"))]);
        }
        {
            for (file, stem) in files {
                let f = file.trim().to_string();
                if f.is_empty() {
                    continue;
                }
                let p = Path::new(&f);
                let src = if p.is_absolute() { p.to_path_buf() } else { folder.join(p) };
                if src.parent() != Some(folder.as_path()) && src.is_file() {
                    let ext = src.extension().and_then(|e| e.to_str()).unwrap_or("png").to_ascii_lowercase();
                    let dst = format!("{stem}.{ext}");
                    std::fs::copy(&src, folder.join(&dst))?;
                    *file = dst;
                } else if p.is_absolute() {
                    if let Some(name) = src.file_name().and_then(|n| n.to_str()) {
                        *file = name.to_string();
                    }
                }
            }
        }
        // テーマのアイコンも、フォルダの外にあれば icons にコピーする
        for (_, file) in self.icons.iter_mut() {
            let p = PathBuf::from(file.trim());
            if p.is_absolute() && p.is_file() && !p.starts_with(&folder) {
                if let Some(name) = p.file_name().and_then(|n| n.to_str()).map(|s| s.to_string()) {
                    std::fs::create_dir_all(folder.join("icons"))?;
                    std::fs::copy(&p, folder.join("icons").join(&name))?;
                    *file = format!("icons\\{name}");
                }
            }
        }
        check_writable(&folder)?;
        let tmp = folder.join("theme.ini.tmp");
        crate::datadir::write_through(&tmp, self.to_ini().as_bytes())?;
        std::fs::rename(&tmp, folder.join("theme.ini"))
    }
}

/// ini を節ごとに分ける（見出しの前は空の名前。名前は小文字）。
fn chunks(text: &str) -> Vec<(String, String)> {
    let mut v = vec![(String::new(), String::new())];
    for l in text.lines() {
        if let Some((n, _)) = inikeep::header(l) {
            v.push((n.to_ascii_lowercase(), String::new()));
        }
        if let Some((_, s)) = v.last_mut() {
            s.push_str(l);
            s.push('\n');
        }
    }
    v
}

/// 節の中身の終わり（最後のキーか見出しの行の後ろ）。
fn body_end(text: &str) -> usize {
    let mut end = 0;
    let mut at = 0;
    for l in text.split_inclusive('\n') {
        at += l.len();
        if !l.trim().is_empty() && !l.starts_with(';') {
            end = at;
        }
    }
    end
}

/// 9 分割した画像。parts は行優先（上段 左・中・右、中段…、下段…）。
pub struct Slices {
    /// 実際に使った縁の幅（画像に収まるよう補正済み）: 左・上・右・下
    pub edge: [u32; 4],
    /// 元の画像の大きさ
    pub size: (u32, u32),
    pub parts: Vec<Option<IconImage>>,
}

fn sub_image(img: &IconImage, x: u32, y: u32, w: u32, h: u32) -> Option<IconImage> {
    if w == 0 || h == 0 || !img.valid() || x.checked_add(w)? > img.w || y.checked_add(h)? > img.h {
        return None;
    }
    let (iw, x, w4) = (img.w as usize, x as usize, w as usize * 4);
    let mut data = Vec::with_capacity(w4 * h as usize);
    for row in y as usize..(y + h) as usize {
        let s = (row * iw + x) * 4;
        data.extend_from_slice(&img.data[s..s + w4]);
    }
    Some(IconImage { w, h, data })
}

/// 縁の幅を画像に収まるように補正する。中央が 0 px になると、伸ばしたときに真ん中に透明な穴が開くので、
/// 2 px 以上ある向きでは中央に 1 px 以上残す（左右の合計が幅 − 1 以下、上下の合計が高さ − 1 以下）。
pub fn fit_edges(slice: [i32; 4], w: u32, h: u32) -> [u32; 4] {
    let fit = |a: i32, b: i32, total: u32| -> (u32, u32) {
        let (a, b) = (a.max(0) as u32, b.max(0) as u32);
        let max = if total >= 2 { total - 1 } else { total };
        if a + b <= max {
            (a, b)
        } else {
            let a2 = (a as u64 * max as u64 / (a + b) as u64) as u32;
            (a2, max - a2)
        }
    };
    let (l, r) = fit(slice[0], slice[2], w);
    let (t, b) = fit(slice[1], slice[3], h);
    [l, t, r, b]
}

pub fn cut(img: &IconImage, slice: [i32; 4]) -> Slices {
    let (w, h) = (img.w, img.h);
    let e = fit_edges(slice, w, h);
    let xs = [(0, e[0]), (e[0], w - e[0] - e[2]), (w - e[2], e[2])];
    let ys = [(0, e[1]), (e[1], h - e[1] - e[3]), (h - e[3], e[3])];
    let mut parts = Vec::with_capacity(9);
    for (y, hh) in ys {
        for (x, ww) in xs {
            parts.push(sub_image(img, x, y, ww, hh));
        }
    }
    Slices { edge: e, size: (w, h), parts }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 画像の形を保つなら、縁と外側の倍率は背景の厚みで決まり、縦横が同じ割合になる。
    #[test]
    fn keep_shape_scale() {
        let mut im = ImageSkin { scale: 20, outside: [0, 6, 0, 10], ..Default::default() };
        assert_eq!(im.px_scale((512, 256), (900.0, 120.0), false, 2.0), 0.4);
        im.keep = true;
        let k = im.px_scale((512, 256), (900.0, 120.0), false, 2.0);
        assert_eq!(k, 0.5);
        // 外側を足した描く高さが、画像の高さ × 倍率と同じ（縦につぶれない）
        assert_eq!(120.0 + 16.0 * k, 256.0 * k);
        // 回転しない左右のドックでは、背景の厚みは画像の横
        assert_eq!(im.px_scale((512, 256), (128.0, 900.0), true, 2.0), 0.25);
        // 外側が画像より大きければ、拡大率を使う
        im.outside = [0, 200, 0, 200];
        assert_eq!(im.px_scale((512, 256), (900.0, 120.0), false, 2.0), 0.4);
    }

    /// 開いている間のアイコン: 書いて読み直しても同じ。範囲の外は収め、画像はテーマのフォルダへコピーする。
    #[test]
    fn indicator_base_round_trip() {
        assert_eq!(Theme::parse("", "x").icon.ind_base, IndBase::Icon);
        let t = Theme::parse("[Icon]\nIndicatorBase=dock\nIndicatorGap=7\nIndicatorEdge=999\n", "x");
        assert_eq!((t.icon.ind_base, t.icon.ind_gap, t.icon.ind_edge), (IndBase::Dock, 7, 64));
        assert_eq!(Theme::parse(&t.to_ini(), "x").icon, t.icon);
    }

    #[test]
    fn open_mark_round_trip() {
        assert_eq!(Theme::parse("", "x").folder.mark, OpenMark::None);
        let mut t = Theme::parse("[Folder]\nOpenMark=arrow\nOpenMarkColor=#102030\nOpenMarkOpacity=60\nOpenMarkSize=999\n", "x");
        let fo = &t.folder;
        assert_eq!((fo.mark, fo.mark_color, fo.mark_op, fo.mark_size), (OpenMark::Arrow, 0x102030, 60, 100));
        assert_eq!(Theme::parse(&t.to_ini(), "x").folder, t.folder);
        let dir = std::env::temp_dir().join(format!("rsdock-mark-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("a.png");
        std::fs::write(&src, b"x").unwrap();
        t.folder.mark_image = src.to_string_lossy().into_owned();
        t.save_into(&dir.join("t")).unwrap();
        assert_eq!(t.folder.mark_image, "folder-open.png");
        assert!(dir.join("t").join("folder-open.png").is_file());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 縦に展開の名前: 節が無ければラベルとまったく同じ（背景が無くても足さない）。節があれば、書いたとおりに使う。
    #[test]
    fn list_label_round_trip() {
        let same = Theme::parse("[Label]\nSize=20\nBackground=0\nOutline=1\n", "x");
        assert!(same.folder.list_label.is_none() && !same.to_ini().contains("[FolderListLabel]"));
        assert!(same.list_label() == same.label && !same.label.bg && same.label.outline && same.label.size == 20);
        let own = Theme::parse("[Label]\nColor=#112233\nBackground=1\n[FolderListLabel]\nBackground=0\nOutline=1\nNazo=5\n", "x");
        let l = own.list_label();
        assert!(!l.bg && l.outline && l.color == 0x112233);
        let text = own.to_ini();
        assert!(text.contains("Nazo=5"));
        let back = Theme::parse(&text, "x");
        assert_eq!(back.folder.list_label, own.folder.list_label);
        assert_eq!(back.to_ini(), text);
    }

    #[test]
    fn import_zip_finds_theme_folders() {
        let base = std::env::temp_dir().join(format!("rd-import-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let src = base.join("src").join("ペンギン");
        std::fs::create_dir_all(&src).unwrap();
        std::fs::write(src.join("theme.ini"), "[Theme]\n").unwrap();
        std::fs::write(src.join("a.png"), [1u8, 2, 3]).unwrap();
        let zip = base.join("pack.zip");
        let tar = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32").join("tar.exe");
        let ok = std::process::Command::new(tar).arg("-a").arg("-cf").arg(&zip).arg("-C").arg(base.join("src")).arg(".").status().unwrap();
        assert!(ok.success());
        let themes = base.join("themes");
        std::fs::create_dir_all(&themes).unwrap();
        assert_eq!(import_zip(&zip, &themes, |_| Some(true)).unwrap(), vec!["ペンギン".to_string()]);
        assert!(themes.join("ペンギン").join("a.png").is_file());
        // 同じ名前で、別の名前を選んだとき
        assert_eq!(import_zip(&zip, &themes, |_| Some(false)).unwrap(), vec!["ペンギン (2)".to_string()]);
        assert!(import_zip(&zip, &themes, |_| None).unwrap().is_empty());
        // 上書きすると、zip に無いファイルは残らない
        std::fs::write(themes.join("ペンギン").join("old.png"), [0u8]).unwrap();
        import_zip(&zip, &themes, |_| Some(true)).unwrap();
        assert!(!themes.join("ペンギン").join("old.png").exists() && themes.join("ペンギン").join("a.png").is_file());
        assert_eq!(std::fs::read_dir(&themes).unwrap().count(), 2, "作業用のフォルダが残った");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// 途中で失敗したら、元のフォルダはそのまま残る。
    #[test]
    fn replace_dir_keeps_the_original_on_failure() {
        let base = std::env::temp_dir().join(format!("rd-replace-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("A")).unwrap();
        std::fs::write(base.join("A").join("theme.ini"), "old").unwrap();
        let r = replace_dir(&base, "A", |w| {
            std::fs::write(w.join("theme.ini"), "new")?;
            Err(std::io::Error::other("途中"))
        });
        assert!(r.is_err());
        assert_eq!(std::fs::read_to_string(base.join("A").join("theme.ini")).unwrap(), "old");
        assert_eq!(std::fs::read_dir(&base).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&base);
    }

    /// zip を上書きで読み込めなかったら、元のテーマはそのまま残り、作業用のフォルダも残らない。
    #[test]
    fn import_zip_keeps_the_original_on_failure() {
        use std::os::windows::fs::OpenOptionsExt;
        let base = std::env::temp_dir().join(format!("rd-import-fail-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (src, themes) = (base.join("src").join("A"), base.join("themes"));
        std::fs::create_dir_all(&src).unwrap();
        std::fs::create_dir_all(themes.join("A")).unwrap();
        std::fs::write(src.join("theme.ini"), "[Theme]\n; new\n").unwrap();
        std::fs::write(themes.join("A").join("theme.ini"), "[Theme]\n; old\n").unwrap();
        std::fs::write(themes.join("A").join("a.png"), [1u8]).unwrap();
        let kept = || {
            std::fs::read_to_string(themes.join("A").join("theme.ini")).unwrap().contains("old")
                && themes.join("A").join("a.png").is_file()
                && std::fs::read_dir(&themes).unwrap().count() == 1
        };
        // 壊れた zip
        let bad = base.join("A.zip");
        std::fs::write(&bad, b"not a zip").unwrap();
        assert!(import_zip(&bad, &themes, |_| Some(true)).is_err());
        assert!(kept());
        // 元のファイルをほかのアプリが開いていて、入れ替えられない
        let zip = base.join("pack.zip");
        let tar = std::path::PathBuf::from(std::env::var("SystemRoot").unwrap()).join("System32").join("tar.exe");
        assert!(std::process::Command::new(tar).arg("-a").arg("-cf").arg(&zip).arg("-C").arg(base.join("src")).arg("A").status().unwrap().success());
        let lock = std::fs::OpenOptions::new().read(true).share_mode(1).open(themes.join("A").join("a.png")).unwrap();
        assert!(import_zip(&zip, &themes, |_| Some(true)).is_err());
        assert!(kept());
        // 閉じれば入れ替わる
        drop(lock);
        import_zip(&zip, &themes, |_| Some(true)).unwrap();
        assert!(std::fs::read_to_string(themes.join("A").join("theme.ini")).unwrap().contains("new") && !themes.join("A").join("a.png").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn nine_slice_keeps_a_center() {
        // 縁が画像いっぱいでも、中央に 1 px 残す（伸ばしたときに穴が開かない）
        let img = IconImage { w: 4, h: 4, data: vec![255; 4 * 4 * 4] };
        let sl = cut(&img, [2, 2, 2, 2]);
        assert!(sl.parts[4].is_some());
        assert_eq!(sl.edge[0] + sl.edge[2], 3);
        assert_eq!(sl.edge[1] + sl.edge[3], 3);
        // 収まる縁はそのまま
        assert_eq!(fit_edges([1, 1, 1, 1], 4, 4), [1, 1, 1, 1]);
        assert_eq!(fit_edges([8, 0, 8, 0], 1, 1), [0, 0, 1, 0]);
    }

    #[test]
    fn label_weight_ignores_key_order() {
        // Weight= があれば、Bold= の位置によらず Weight= を使う
        let a = Theme::parse("[Label]\nWeight=300\nBold=1\n", "x");
        let b = Theme::parse("[Label]\nBold=1\nWeight=300\n", "x");
        assert_eq!((a.label.weight, b.label.weight), (300, 300));
        // Bold= だけなら旧形式として読む
        assert_eq!(Theme::parse("[Label]\nBold=1\n", "x").label.weight, 700);
        assert_eq!(Theme::parse("[Label]\nBold=0\n", "x").label.weight, 400);
        // 範囲外は収める
        assert_eq!(Theme::parse("[Label]\nWeight=5000\n", "x").label.weight, 999);
    }

    #[test]
    fn icons_table_roundtrip() {
        let t = Theme::parse("[Icons]\nExplorer.exe=icons\\e.png\nRecycle=icons\\r.png\n", "x");
        assert_eq!(t.icons, vec![("explorer.exe".to_string(), "icons\\e.png".to_string()), ("recycle".to_string(), "icons\\r.png".to_string())]);
        assert_eq!(Theme::parse(&t.to_ini(), "x").icons, t.icons);
    }

    /// 見本テーマ（themes\）のすべてのキーが読めて、書き戻すと同じ値になること。
    /// 選んでいるテーマが無くなったら「標準」で表示し、「標準」も無ければ作り直す。ほかのテーマがあれば勝手に増やさない。
    #[test]
    fn missing_theme_falls_back_to_builtin() {
        let dir = std::env::temp_dir().join(format!("rd-builtin-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // themes ごと無い
        assert_eq!(load(&dir, "A").to_ini(), builtin().to_ini());
        assert!(ensure(&dir, "A"));
        assert_eq!(list(&dir), vec![BUILTIN.to_string()]);
        assert_eq!(load(&dir, "").to_ini(), builtin().to_ini());
        // 上書きした「標準」は、そのまま使う
        let ini = dir.join(BUILTIN).join("theme.ini");
        std::fs::write(&ini, "[Theme]\nPadEdge=31\n").unwrap();
        assert!(!ensure(&dir, "A"));
        assert_eq!((load(&dir, "A").pad_edge, load(&dir, "A").name.as_str()), (31, BUILTIN));
        // 選んでいるテーマがあれば、「標準」は無いままでよい。フォルダに残った画像は消さない
        std::fs::create_dir_all(dir.join("0")).unwrap();
        std::fs::write(dir.join("0").join("theme.ini"), "[Theme]\n").unwrap();
        assert_eq!(list(&dir), vec![BUILTIN.to_string(), "0".to_string()]);
        std::fs::remove_file(&ini).unwrap();
        std::fs::write(dir.join(BUILTIN).join("a.png"), "x").unwrap();
        assert!(!ensure(&dir, "0"));
        assert!(ensure(&dir, ""));
        assert!(dir.join(BUILTIN).join("a.png").is_file());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn sample_themes_roundtrip() {
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
        let names = list(&dir);
        assert_eq!(names.len(), 9, "見本テーマの数: {names:?}");
        let pairs = |s: &str| -> Vec<String> {
            let mut sec = String::new();
            let mut v = Vec::new();
            for l in s.lines().map(str::trim) {
                if l.is_empty() || l.starts_with(';') {
                    continue;
                }
                if l.starts_with('[') {
                    sec = l.to_string();
                } else {
                    v.push(format!("{sec}{l}"));
                }
            }
            v
        };
        for n in names {
            let text = std::fs::read_to_string(dir.join(&n).join("theme.ini")).unwrap();
            let t = Theme::parse(&text, &n);
            assert_eq!(pairs(&t.to_ini()), pairs(&text), "{n}");
            if t.kind == Kind::Image {
                assert!(dir.join(&n).join(&t.image.file).is_file(), "{n}: 画像が無い");
            }
        }
    }

    /// 見本テーマを今の書き方で書き直す（項目を足したときに手で実行する: cargo test rewrite_sample_themes -- --ignored）。
    #[test]
    #[ignore]
    fn rewrite_sample_themes() {
        let dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
        for n in list(&dir) {
            let path = dir.join(&n).join("theme.ini");
            let text = std::fs::read_to_string(&path).unwrap();
            let mut t = Theme::parse(&text, &n);
            t.clamp();
            let mut out = t.to_ini();
            // 1 行目の説明は見本ごとのものを残す
            if let (Some(first), Some(nl)) = (text.lines().next().filter(|l| l.starts_with(';')), out.find('\n')) {
                out.replace_range(..nl, first);
            }
            std::fs::write(&path, out).unwrap();
        }
    }

    #[test]
    fn roundtrip() {
        let mut t = Theme { name: "x".into(), kind: Kind::Image, pad_inner: -20, bg_offset: 5, ..Theme::default() };
        t.shape.gradient = true;
        t.shape.grad_dir = GradDir::EndToEnd;
        t.image.file = "bg.png".into();
        t.image.slice = [10, 11, 12, 13];
        t.image.outside = [1, 2, 3, 4];
        t.image.rotate = false;
        t.image.keep = true;
        t.icon.shadow = true;
        t.icon.shadow_dx = -3;
        t.label.font = "Meiryo".into();
        t.label.bg = true;
        t.label.gap = -2;
        t.sep.shape = SepShape::Dots;
        t.sep.margin = 12;
        t.sep.edge_margin = -4;
        t.folder.balloon.panel = 0x123456;
        t.folder.grid.radius = 30;
        t.folder.grid.bg = PanelBg::Fixed;
        t.folder.grid.image = "board.png".into();
        t.folder.grid.area = [10, 20, 300, 200];
        t.folder.grid.title_pos = [150, 8];
        t.folder.grid.flip = true;
        t.folder.grid.backdrop_op_off = Some(70);
        t.folder.balloon.bg = PanelBg::Slice;
        t.folder.balloon.tail = "tail.png".into();
        t.folder.list.list_gap = 4;
        t.standard.view = FolderView::Grid;
        let back = Theme::parse(&t.to_ini(), "x");
        assert_eq!(back, t);
    }

    /// 「透明効果」がオフのときの不透明度は、ぼかす設定でぼかせないときだけ使う。無い・数でないなら、共通の値のまま。
    /// 以前の版が書いた説明のコメントは、利用者のコメントとして残さない。
    #[test]
    fn renamed_comments_are_ours() {
        let old = Theme::parse("", "x").to_ini().replace("フォルダアイコン（ドックの上のフォルダ。中身を並べる下地）", "フォルダタイル（ドックの上のフォルダのアイコンで、中身を並べる下地）").replace("フォルダアイコン", "フォルダタイル");
        assert!(old.contains("フォルダタイル"));
        assert_eq!(Theme::parse(&old, "x").to_ini(), Theme::parse("", "x").to_ini());
    }

    /// 知らないキー・節・コメント・読めない値は、エディタで保存しても残る。変えた項目だけが新しくなる。
    #[test]
    fn keeps_what_it_cannot_read() {
        let text = "; 私のテーマ\n; 作者のメモ\n[Theme] ; 頭\nPadEdge=7\nPadInner=大\nKind=Glass\nFutureKey=1\n\n[Shape]\nFill=#GGGGGG\nGradient=2\n; 形のメモ\n[DockHighlight]\nHighlightGlow=5\n[FolderPanel]\nTilt=3\nRadius=abc\n[Icons]\nx.exe=..\\..\\a.png\n[Future]\nA=1\n; 節のメモ\n\n[Broken\nPadEdge=99\n";
        let mut t = Theme::parse(text, "x");
        assert_eq!(t.pad_edge, 7);
        let out = t.to_ini();
        for want in ["; 私のテーマ", "; 作者のメモ", "; 頭", "PadEdge=7", "PadInner=大", "Kind=Glass", "FutureKey=1", "Fill=#GGGGGG", "Gradient=2", "; 形のメモ", "HighlightGlow=5", "Tilt=3", "Radius=abc", "[Future]", "A=1", "; 節のメモ", "[Broken", "PadEdge=99"] {
            assert_eq!(out.lines().filter(|l| *l == want).count(), 1, "{want}:\n{out}");
        }
        assert_eq!(Theme::parse(&out, "x").to_ini(), out);
        t.shape.fill = 0x123456;
        t.pad_inner = 3;
        let out = t.to_ini();
        assert!(out.contains("Fill=#123456") && !out.contains("#GGGGGG") && out.contains("PadInner=3") && !out.contains("PadInner=大"));
        assert!(out.contains("Kind=Glass") && out.contains("Tilt=3"));
    }

    /// 拡大の項目は、範囲に収めて読み、書いて読み直しても変わらない。拡大率はアイコンサイズに対する割合。
    #[test]
    fn zoom_items_roundtrip() {
        let t = Theme::parse("[Icon]\nOpacity=5\nZoomPercent=999\nZoomWidth=6\nZoomMs=-1\nZoomStyle=plateau\nZoomOpaque=0\n", "x");
        let ic = &t.icon;
        assert_eq!((ic.opacity, ic.zoom_percent, ic.zoom_width, ic.zoom_ms), (10, 300, 6, 0));
        assert_eq!((ic.zoom_style, ic.zoom_opaque, ic.zoom_px(256)), (ZoomStyle::Plateau, false, 768));
        assert_eq!(Theme::parse(&t.to_ini(), "x").icon, t.icon);
    }

    /// 以前の書き方が下地になっていても、保存で見た目が変わらない。
    #[test]
    fn unreadable_value_over_old_keys() {
        let t = Theme::parse("[Folder]\nRadius=5\n[FolderPanel]\nRadius=abc\nPadding=9\n", "x");
        assert_eq!(t.folder.grid.radius, 5);
        assert_eq!(Theme::parse(&t.to_ini(), "x").folder.grid.radius, 5);
    }

    /// 文字コードが違う・テーマに見えないファイルは上書きしない。UTF-16（BOM 付き）は読める。
    #[test]
    fn refuses_to_overwrite_unreadable_files() {
        let dir = std::env::temp_dir().join(format!("rdrs-locked-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let ini = dir.join("theme.ini");
        assert!(check_writable(&dir).is_ok());
        let sjis = [b"[Theme]\nPadEdge=3\n; ".as_slice(), &[0x98, 0x61, 0x8E, 0x86], b"\n"].concat();
        let zero = [0u8; 64];
        for bad in [&sjis[..], &zero[..], "ただの文章\n".as_bytes()] {
            std::fs::write(&ini, bad).unwrap();
            assert!(check_writable(&dir).is_err());
            assert!(Theme::default().save_into(&dir).is_err());
            assert_eq!(std::fs::read(&ini).unwrap(), bad);
        }
        let mut le = vec![0xFF, 0xFE];
        "[Theme]\nPadEdge=3\n".encode_utf16().for_each(|u| le.extend_from_slice(&u.to_le_bytes()));
        std::fs::write(&ini, &le).unwrap();
        assert!(check_writable(&dir).is_ok());
        assert_eq!(Theme::parse(&readable(&le).unwrap(), "x").pad_edge, 3);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn backdrop_opacity_off() {
        let grid = |s: &str| Theme::parse(&format!("[FolderPanel]\nBackdropOpacity=20\n{s}"), "x").folder.grid;
        let g = grid("BackdropBlur=1\nBackdropOpacityOff=70\n");
        assert_eq!((g.backdrop_opacity(true), g.backdrop_opacity(false)), (20, 70));
        let g = grid("BackdropBlur=0\nBackdropOpacityOff=70\n");
        assert_eq!(g.backdrop_opacity(false), 20);
        for s in ["BackdropBlur=1\n", "BackdropBlur=1\nBackdropOpacityOff=abc\n"] {
            let g = grid(s);
            assert_eq!((g.backdrop_op_off, g.backdrop_opacity(false)), (None, 20));
            assert!(!Theme::default().to_ini().contains("BackdropOpacityOff="));
        }
        assert_eq!(grid("BackdropOpacityOff=900\n").backdrop_op_off, Some(100));
    }

    #[test]
    fn edges_fit_image() {
        assert_eq!(fit_edges([10, 10, 10, 10], 64, 64), [10, 10, 10, 10]);
        // 中央に 1 px 残す
        assert_eq!(fit_edges([40, 0, 40, 0], 64, 64), [31, 0, 32, 0]);
    }

    #[test]
    fn cut_makes_nine_parts() {
        let img = IconImage { w: 8, h: 6, data: (0..8 * 6 * 4).map(|i| i as u8).collect() };
        let s = cut(&img, [2, 1, 3, 2]);
        let size = |i: usize| s.parts[i].as_ref().map(|p| (p.w, p.h));
        assert_eq!(size(0), Some((2, 1)));
        assert_eq!(size(4), Some((3, 3)));
        assert_eq!(size(8), Some((3, 2)));
        // 右下の左上のピクセル = 元画像 (5, 4)
        assert_eq!(s.parts[8].as_ref().unwrap().data[0], ((4 * 8 + 5) * 4) as u8);
    }

    #[test]
    fn sanitize() {
        assert_eq!(sanitize_name(" a/b:c? "), "abc");
    }
}

#[cfg(test)]
mod standard_tests {
    use super::*;

    /// 範囲外の値と、数でない値。範囲外は丸め、数でないものは既定のまま。保存して読み直しても変わらない。
    #[test]
    fn bad_values_are_clamped() {
        let t = Theme::parse(
            "[Shape]\nRadius=9999\nFillOpacity=-5\nFill=#ZZZZZZ\n[Icon]\nIndicatorSize=0\nShadowBlur=500\n[Label]\nWeight=5000\nOpacity=abc\n[FolderPanel]\nIconScale=10\nGapX=-999\nArrow=0\nImageScale=100000\n",
            "x",
        );
        let d = Theme::default();
        assert_eq!(t.shape.radius, 128);
        assert_eq!(t.shape.fill_op, 0);
        assert_eq!(t.shape.fill, d.shape.fill, "読めない色は既定のまま");
        assert_eq!(t.icon.ind_size, 2);
        assert_eq!(t.icon.shadow_blur, 32);
        assert_eq!(t.label.weight, 999);
        assert_eq!(t.label.op, d.label.op, "数でない値は既定のまま");
        let g = &t.folder.grid;
        assert_eq!((g.icon_scale, g.gap_x, g.image_scale), (50, -32, 400));
        // 矢印の大きさ 0 は「矢印を出さない」として読む
        assert!(!g.show_arrow);
        let again = Theme::parse(&t.to_ini(), "x");
        assert_eq!(again.to_ini(), t.to_ini());
    }

    /// 標準スタイルは [Standard] を優先し、旧形式のキー（[Folder] View など）も読む。
    #[test]
    fn reads_standard_and_old_keys() {
        let old = Theme::parse("[Icon]\nShowIndicator=0\n[Label]\nShow=0\n[Folder]\nView=Grid\nDockAbove=0\n", "x");
        assert_eq!(old.standard, Standard { view: FolderView::Grid, labels: false, indicator: false, dock_above: false, ..Default::default() });
        let both = Theme::parse("[Standard]\nFolderView=List\nShowLabels=1\n[Folder]\nView=Grid\n", "x");
        assert_eq!((both.standard.view, both.standard.labels), (FolderView::List, true));
        assert_eq!(Theme::parse(&old.to_ini(), "x").standard, old.standard);
    }

    /// 以前のハイライトの書き方は、見た目が変わらない値で読む。書き直しても同じ値になる。
    #[test]
    fn old_highlight_keeps_its_look() {
        let keys = "Hover=#102030\nHoverOpacity=30\nHoverRadius=7\nHoverPad=9\nHoverText=1\n";
        let t = Theme::parse(&format!("[FolderList]\n{keys}[FolderBalloon]\n{keys}[FolderPanel]\nHoverOpacity=70\n"), "t");
        let (l, b, g) = (&t.folder.list.highlight, &t.folder.balloon.highlight, &t.folder.grid.highlight);
        assert_eq!((l.color, l.op, l.radius, l.pad_x, l.pad_y, l.range), (0x102030, 60, 7, 9, 9, HlRange::IconText));
        assert_eq!((b.color, b.op, b.radius, b.pad_x, b.pad_y, b.range), (0x102030, 30, 7, 0, 0, HlRange::Cell));
        assert_eq!((g.op, g.border_w, g.press, g.front, g.fill), (70, 0, 100, false, true));
        // 2 倍は 100% まで。書いていなければ、以前の既定（12% の 2 倍、余白 5）
        assert_eq!(Theme::parse("[FolderList]\nHoverOpacity=80\n", "t").folder.list.highlight.op, 100);
        let d = Theme::parse("", "t").folder.list.highlight;
        assert_eq!((d.op, d.pad_x, d.radius, d.range), (24, 5, 10, HlRange::Icon));
        assert_eq!(Theme::parse(&t.to_ini(), "t"), t);
        // 新しい書き方が 1 つでもあれば、以前の書き方は読まない
        let n = Theme::parse("[FolderList]\nHoverOpacity=80\nHighlightOpacity=10\nHighlightPadX=-99\nHighlightRange=cell\nHighlightLayer=Front\n", "t").folder.list.highlight;
        assert_eq!((n.op, n.pad_x, n.range, n.front), (10, -32, HlRange::Cell, true));
    }

    /// ドックのハイライトと、標準スタイルのズーム・ハイライトを読み書きする。
    #[test]
    fn reads_dock_highlight() {
        let d = Theme::parse("", "t");
        assert_eq!((d.standard.zoom, d.standard.highlight, d.dock_highlight.range), (true, false, HlRange::Icon));
        let t = Theme::parse("[Standard]\nZoom=0\nHighlight=1\n[DockHighlight]\nHighlightOpacity=9\nHighlightPadY=6\nHighlightRange=IconText\n", "t");
        assert_eq!((t.standard.zoom, t.standard.highlight), (false, true));
        assert_eq!((t.dock_highlight.op, t.dock_highlight.pad_y, t.dock_highlight.range), (9, 6, HlRange::Icon));
        assert_eq!(Theme::parse(&t.to_ini(), "t"), t);
    }

    /// 旧テーマで、開いたときの見た目の節が 1 つだけなら、3 つの形式すべてに使う。
    #[test]
    fn single_popup_section_is_shared() {
        let t = Theme::parse("[FolderBalloon]\nPanel=#123456\nRadius=3\n", "x");
        for v in FolderView::ALL {
            assert_eq!((t.folder.style(v).panel, t.folder.style(v).radius), (0x123456, 3), "{v:?}");
        }
        // 2 つ以上あれば、それぞれの節だけを使う
        let t = Theme::parse("[FolderBalloon]\nRadius=3\n[FolderPanel]\nRadius=9\n", "x");
        assert_eq!(t.folder.style(FolderView::Balloon).radius, 3);
        assert_eq!(t.folder.style(FolderView::Grid).radius, 9);
        assert_eq!(t.folder.style(FolderView::List).radius, PopupStyle::default().radius);
    }
}
