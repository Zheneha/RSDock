//! 「ドックの設定」ウィンドウ（WinUI 風の自前描画）。
//!
//! - 左のナビでページを切り替える
//! - テーマエディタは別のウィンドウ。上部にテーマの選択と保存、大きさの変わらないプレビュー欄を置く。
//!   編集中のテーマはすぐドックに表示し、「保存」で保存する
//! - ドックの設定の変更はすぐ反映し、閉じるときに保存する

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::time::Instant;

use windows::core::{w, PCWSTR, PWSTR};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::ID2D1Bitmap;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::UI::Controls::Dialogs::{
    GetOpenFileNameW, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR,
    OFN_PATHMUSTEXIST, OPENFILENAMEW,
};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetFocus, GetKeyState, ReleaseCapture, SetCapture, SetFocus,
};
use windows::Win32::UI::WindowsAndMessaging::*;

use crate::guides;
use crate::config::{Config, EdgeBase, FolderView, Layering, Side, UiTheme};
use crate::dock::{with_dock, HotkeyStatus, Sample};
use crate::icons::{self, IconImage};
use crate::layout::RectF;
use crate::render::FontWeights;
use crate::theme::{self, GradDir, Kind, PanelBg, SepShape, Theme};
use crate::ui::{self, colorref, get_text, set_text, ui_font, Align, Gfx, Palette, Pointer, St, WM_MOUSELEAVE};
use crate::{launch, system};

mod values;
mod rows;
mod draw;
mod editor;
mod apply;
mod numeric;
mod pattern;

#[allow(unused_imports)]
pub use values::*;
#[allow(unused_imports)]
pub use rows::*;
#[allow(unused_imports)]
pub use draw::*;
#[allow(unused_imports)]
pub use editor::*;
#[allow(unused_imports)]
pub use apply::*;
#[allow(unused_imports)]
pub use numeric::*;
#[allow(unused_imports)]
pub use pattern::*;

// ---------------------------------------------------------------------------
// ページと項目

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Page {
    General,
    Icons,
    Position,
    Behavior,
    Theme,
    Info,
}

const PAGES: [(Page, &str, char); 6] = [
    (Page::General, "一般", '\u{E713}'),
    (Page::Icons, "アイコン", '\u{E8B9}'),
    (Page::Position, "位置", '\u{E707}'),
    (Page::Behavior, "動作", '\u{E945}'),
    (Page::Theme, "テーマ", '\u{E771}'),
    (Page::Info, "情報", '\u{E946}'),
];

/// テーマエディタのページ
#[derive(Clone, Copy, PartialEq, Debug)]
enum Part {
    Theme,
    // ドック
    Back,
    Hover,
    Label,
    Icon,
    Tile,
    Indicator,
    Sep,
    // 開いたフォルダ（表示形式ごとに別々の値）
    FoBack,
    FoHover,
    FoText,
    FoLayout,
    FoBackdrop,
}

impl Part {
    /// 開いたフォルダのページ（形式の切り替えを出し、プレビューも開いたフォルダにする）
    fn folder(self) -> bool {
        matches!(self, Part::FoBack | Part::FoHover | Part::FoText | Part::FoLayout | Part::FoBackdrop)
    }
}

/// テーマエディタの左のナビ。対象ごとにまとめ、よく触るページを上に置く
const ED_PARTS: [(Part, &str, char); 13] = [
    (Part::Theme, "テーマ", '\u{E771}'),
    (Part::Back, "背景", '\u{E790}'),
    (Part::Hover, "ハイライト", '\u{E7E6}'),
    (Part::Label, "ラベル", '\u{E8D2}'),
    (Part::Icon, "アイコン", '\u{E8B9}'),
    (Part::Tile, "フォルダアイコン", '\u{E8B7}'),
    (Part::Indicator, "インジケーター", '\u{E915}'),
    (Part::Sep, "区切り", '\u{E76F}'),
    (Part::FoBack, "背景", '\u{E790}'),
    (Part::FoHover, "ハイライト", '\u{E7E6}'),
    (Part::FoText, "文字", '\u{E8D2}'),
    (Part::FoLayout, "並び", '\u{E80A}'),
    (Part::FoBackdrop, "画面全体の背景", '\u{E740}'),
];
/// ナビの見出し（この番号のページの前に置く）
const ED_HEADS: [(usize, &str); 2] = [(1, "ドック"), (8, "フォルダ")];

/// ドックの設定の項目
#[derive(Clone, Copy, PartialEq, Debug)]
enum Key {
    Side,
    Monitor,
    EdgeBase,
    Layering,
    Centering,
    Offset,
    IconSize,
    Spacing,
    Theme,
    HideDelay,
    PopupDelay,
    SlideMs,
    Zoom,
    Highlight,
    HighlightMs,
    Labels,
    Bounce,
    AutoHide,
    Lock,
    FolderView,
    FolderEject,
    UiTheme,
    FrameLimit,
    AutoRun,
    ShowRunning,
    HideFullscreen,
    TrayIcon,
    PanelDockAbove,
    BackdropIn,
    BackdropOut,
    OpenRunning,
}

/// テーマの項目
#[derive(Clone, Copy, PartialEq, Debug)]
enum F {
    Fill,
    FillOp,
    Gradient,
    Fill2,
    Fill2Op,
    GradDir,
    Radius,
    Border,
    BorderW,
    BorderOp,
    Gloss,
    GlossColor,
    GlossOp,
    GlossLine,
    Shadow,
    ShadowColor,
    ShadowOp,
    ShadowSize,
    SliceL,
    SliceT,
    SliceR,
    SliceB,
    OutL,
    OutT,
    OutR,
    OutB,
    Scale,
    ImgOp,
    Rotate,
    KeepShape,
    PadEdge,
    PadInner,
    PadEnds,
    BgOffset,
    IcShadow,
    IcShadowColor,
    IcShadowOp,
    IcShadowBlur,
    IcShadowX,
    IcShadowY,
    IcIndColor,
    IcIndOp,
    IcIndSize,
    IcIndBase,
    IcIndGap,
    IcIndEdge,
    IcOpacity,
    ZoomPercent,
    ZoomWidth,
    ZoomMs,
    ZoomStyle,
    ZoomOpaque,
    /// 標準スタイル（テーマの「テーマ」のページ）
    StdIndicator,
    StdDockAbove,
    StdLabels,
    StdView,
    StdZoom,
    StdHighlight,
    LbWeight,
    LbColor,
    LbOp,
    LbOutline,
    LbOutlineColor,
    LbOutlineOp,
    LbShadow,
    LbShadowColor,
    LbShadowOp,
    LbShadowX,
    LbShadowY,
    LbBg,
    LbBgColor,
    LbBgOp,
    LbBgRadius,
    LbBgPadX,
    LbBgPadY,
    LbBgBorder,
    LbBgBorderOp,
    LbBgBorderW,
    LbGap,
    LbSize,
    /// 縦に展開の名前: ドックのラベルと同じ見た目にするか。別にするときの項目（ラベルと同じ並び）
    LlSame,
    LlWeight,
    LlColor,
    LlOp,
    LlOutline,
    LlOutlineColor,
    LlOutlineOp,
    LlShadow,
    LlShadowColor,
    LlShadowOp,
    LlShadowX,
    LlShadowY,
    LlBg,
    LlBgColor,
    LlBgOp,
    LlBgRadius,
    LlBgPadX,
    LlBgPadY,
    LlBgBorder,
    LlBgBorderOp,
    LlBgBorderW,
    SpShape,
    SpColor,
    SpOp,
    SpWidth,
    SpRadius,
    SpMargin,
    SpEdge,
    SpInner,
    SpDots,
    SpDotSize,
    SpCircle,
    FoPlate,
    FoPlateOp,
    FoPlateGrad,
    FoPlate2,
    FoPlate2Op,
    FoPlateRadius,
    FoPlateSize,
    FoPlatePad,
    FoPlateGap,
    FoPlateBorder,
    FoPlateBorderOp,
    FoPlateBorderW,
    FoPlateGloss,
    FoPlateGlossOp,
    FoMark,
    FoMarkColor,
    FoMarkOp,
    FoMarkSize,
    FoPanel,
    FoPanelOp,
    FoRadius,
    FoText,
    FoGrad,
    FoPanel2,
    FoPanel2Op,
    FoPad,
    FoArrow,
    FoShowArrow,
    FoBorder,
    FoBorderOp,
    FoBorderW,
    FoShadow,
    FoShadowColor,
    FoShadowOp,
    FoShadowSize,
    FoShadowY,
    FoTitleSize,
    FoTitleWeight,
    FoTitleColor,
    FoTitleOp,
    FoTitleAlign,
    FoIconScale,
    FoNames,
    FoNameAuto,
    FoNameSize,
    FoNameWeight,
    FoTextOp,
    // ドックのハイライト
    DkHlFill,
    DkHlColor,
    DkHlOp,
    DkHlGrad,
    DkHlColor2,
    DkHlOp2,
    DkHlBorderW,
    DkHlBorder,
    DkHlBorderOp,
    DkHlRadius,
    DkHlPadX,
    DkHlPadY,
    DkHlLayer,
    DkHlPress,
    // 開いたフォルダのハイライト
    FoHlFill,
    FoHlColor,
    FoHlOp,
    FoHlGrad,
    FoHlColor2,
    FoHlOp2,
    FoHlBorderW,
    FoHlBorder,
    FoHlBorderOp,
    FoHlRadius,
    FoHlPadX,
    FoHlPadY,
    FoHlRange,
    FoHlLayer,
    FoHlPress,
    FoGapX,
    FoGapY,
    FoListGap,
    FoMaxCols,
    FoMaxRows,
    FoOffset,
    FoBackdrop,
    FoBackdropColor,
    FoBackdropOp,
    FoBackdropBlur,
    FoBackdropOff,
    FoBackdropOpOff,
    FoBg,
    FoImgScale,
    FoSliceL,
    FoSliceT,
    FoSliceR,
    FoSliceB,
    FoAreaL,
    FoAreaT,
    FoAreaW,
    FoAreaH,
    FoTitleX,
    FoTitleY,
    FoImageX,
    FoImageY,
    FoFlip,
    FoMinScale,
    FoLineScale,
    FoLineY,
}

/// ハイライトの項目（どこのハイライトでも同じ）
#[derive(Clone, Copy, PartialEq, Debug)]
enum Hl {
    Fill,
    Color,
    Op,
    Grad,
    Color2,
    Op2,
    BorderW,
    Border,
    BorderOp,
    Radius,
    PadX,
    PadY,
    Range,
    Layer,
    Press,
}

/// ハイライトの項目と、テーマの項目の番号の対応（開いたフォルダ、ドック）
const HL_KEYS: [(Hl, F, F); 15] = [
    (Hl::Fill, F::FoHlFill, F::DkHlFill),
    (Hl::Color, F::FoHlColor, F::DkHlColor),
    (Hl::Op, F::FoHlOp, F::DkHlOp),
    (Hl::Grad, F::FoHlGrad, F::DkHlGrad),
    (Hl::Color2, F::FoHlColor2, F::DkHlColor2),
    (Hl::Op2, F::FoHlOp2, F::DkHlOp2),
    (Hl::BorderW, F::FoHlBorderW, F::DkHlBorderW),
    (Hl::Border, F::FoHlBorder, F::DkHlBorder),
    (Hl::BorderOp, F::FoHlBorderOp, F::DkHlBorderOp),
    (Hl::Radius, F::FoHlRadius, F::DkHlRadius),
    (Hl::PadX, F::FoHlPadX, F::DkHlPadX),
    (Hl::PadY, F::FoHlPadY, F::DkHlPadY),
    (Hl::Range, F::FoHlRange, F::FoHlRange), // ドックには無い（いつもアイコンだけ）
    (Hl::Layer, F::FoHlLayer, F::DkHlLayer),
    (Hl::Press, F::FoHlPress, F::DkHlPress),
];

/// 操作の対象
#[derive(Clone, Copy, PartialEq, Debug)]
enum Id {
    None,
    Key(Key),
    F(F),
    OpenIni,
    HotkeyCapture,
    EditTheme,
    EdThemes,
    EdName,
    EdActions,
    EdKind,
    EdPick,
    /// 配布されたテーマ（zip）を読み込む
    ImportTheme,
    /// テーマのフォルダを開く
    OpenThemes,
    /// 全画面でなくても隠すアプリ
    HideApps,
    /// GitHub のページ・ライセンスの文書・データのフォルダを開く
    OpenRepo,
    OpenLicense,
    /// 「情報」の隠しボタン
    Egg,
    OpenData,
    EdPreview,
    /// 画像の 4 辺: まとめて設定／個別に設定の切り替え／対称にする向き（0 = 上下、1 = 左右）／向かい合う 2 辺（true = 左右）
    QuadAll(Quad),
    QuadEach(Quad),
    QuadSym(Quad),
    /// 縁の左右だけを出しているときの「左右対称」
    SliceSym,
    QuadPair(Quad, bool),
    /// 背景の余白: 全体をそろえて設定／縁側・内側・両端を個別に設定
    PadAll,
    PadEach,
    /// 区切りの余白: 縁側と内側をそろえて設定／個別に設定
    SepAll,
    SepEach,
    /// ハイライトの余白: 横と縦をそろえて設定／個別に設定（true はドック、false は開いたフォルダの今の形式）
    HlPadAll(bool),
    HlPadEach(bool),
    /// 設定ウィンドウから、新しいテーマを作る
    NewTheme,
    EdDelete,
    LabelFont,
    ListLabelFont,
    ListLabelWeight,
    /// ラベルの太さ（名前付きの太さから選ぶ）
    LabelWeight,
    /// フォルダのパネルのフォント・フォルダ名と名前の太さ
    FoFont,
    FoTitleWeight,
    FoNameWeight,
    /// テーマエディタで編集する表示形式（テーマには保存しない）
    EdFolderView,
    /// 開いたフォルダの背景の画像・しっぽの画像を選ぶ（2 番目のボタンで読み直し、3 番目で外す）
    FoPickImage,
    FoPickMark,
    FoPickTail,
    /// フォルダ名の飾り線の画像を選ぶ（2 番目のボタンで読み直し、3 番目で外す）
    FoPickLine,
    /// フォルダのプレビューにフォルダ名を出すか（テーマには保存しない）
    EdFolderTitle,
    /// プレビューを、Windows の「透明効果」がオンのときの見え方にするか（どこにも保存しない）
    EdPreviewTrans,
}

enum Ctl {
    /// 見出し（カードなし）
    Header,
    Toggle(bool),
    Slider { min: i32, max: i32, v: i32, unit: &'static str },
    Combo { items: Vec<String>, sel: i32 },
    /// （文字, アクセント, 有効）
    /// ホットキー。押すとキーを待つ状態になる
    Hotkey { text: String, capture: bool },
    Buttons(Vec<(&'static str, bool, bool)>),
    Color(u32),
    Segmented { items: Vec<&'static str>, sel: usize },
    Value(String),
    /// 並んだチェックボックス
    Checks(Vec<(&'static str, bool)>),
    Preview(f32, Pv),
    /// 「情報」ページ全体（アイコン・名前・バージョン・リンクを中央に並べる）
    About,
}

struct Row {
    id: Id,
    label: String,
    desc: String,
    ctl: Ctl,
    /// 前のカードにつなげて、字下げして表示する
    child: bool,
    /// 今は効かない項目。灰色にして、操作できないようにする（トグルと選択肢だけ）
    disabled: bool,
}

fn row(id: Id, label: &str, ctl: Ctl) -> Row {
    Row { id, label: label.to_string(), desc: String::new(), ctl, child: false, disabled: false }
}

impl Row {
    fn desc(mut self, s: &str) -> Row {
        self.desc = s.to_string();
        self
    }
    fn child(mut self) -> Row {
        self.child = true;
        self
    }
}

fn slider(id: Id, label: &str, (min, max): crate::config::lim::R, v: i32, unit: &'static str) -> Row {
    row(id, label, Ctl::Slider { min, max, v, unit })
}

fn header(label: &str) -> Row {
    row(Id::None, label, Ctl::Header)
}

// ---------------------------------------------------------------------------
// 状態

/// テーマエディタで編集している表示形式の番号
fn view_index() -> usize {
    FolderView::ALL.iter().position(|x| *x == ed_view()).unwrap_or(0)
}

/// テーマエディタの状態
struct Ed {
    theme: Theme,
    /// 最後に保存した（または読み込んだ）状態
    saved: Theme,
    dir: PathBuf,
    img: Option<IconImage>,
    bmp: Option<(u64, ID2D1Bitmap)>,
    /// 縁・外側を上下左右で個別に設定するか
    slice_link: Link,
    out_link: Link,
    /// 余白を縁側・内側・両端で個別に設定するか
    pad_each: bool,
    sep_each: bool,
    /// ハイライトの余白を横と縦で個別に設定するか（ドックと、開いたフォルダの表示形式ごと）
    dock_hl_each: bool,
    folder_hl_each: [bool; 3],
    /// 開いたフォルダの 9 分割の画像の縁を個別に設定するか（表示形式ごと）
    folder_slice_link: [Link; 3],
    /// 切り替えで使わなくなった値（表示形式ごと）。戻したときに元の値にする
    name_keep: [Option<i32>; 3],
    off_keep: [Option<i32>; 3],
    list_keep: Option<theme::LabelStyle>,
    /// 編集しているページ
    part: Part,
    /// フォントの一覧（ラベル用）
    fonts: Vec<String>,
    /// 開いたフォルダのプレビューに、フォルダ名を出すか
    folder_title: bool,
    /// プレビューを、Windows の「透明効果」がオンのときの見え方にするか（最初は今の PC の状態）
    preview_trans: bool,
    /// 開いたフォルダの背景の画像（パス、幅、高さ）。範囲のスライダーの上限に使う
    fo_img: Option<(String, IconImage)>,
    fo_bmp: Option<(u64, ID2D1Bitmap)>,
    /// プレビューの見本
    sample: Option<Sample>,
    sample_bmp: Option<(u64, ID2D1Bitmap)>,
    /// パネルのプレビューで、画面全体の背景を見せるための壁紙（世代、幅、高さ、ぼかすか）
    wall: Option<((u64, u32, u32, bool), ID2D1Bitmap)>,
}

impl Ed {
    fn new(th: Theme, dir: PathBuf, fonts: Vec<String>) -> Ed {
        Ed {
            theme: th.clone(),
            saved: th,
            dir,
            img: None,
            bmp: None,
            slice_link: Link::default(),
            out_link: Link::default(),
            pad_each: false,
            sep_each: false,
            dock_hl_each: false,
            folder_hl_each: [false; 3],
            folder_slice_link: [Link::default(); 3],
            name_keep: [None; 3],
            off_keep: [None; 3],
            list_keep: None,
            part: Part::Back,
            fonts,
            folder_title: true,
            preview_trans: crate::folder::transparency_enabled(),
            fo_img: None,
            fo_bmp: None,
            sample: None,
            sample_bmp: None,
            wall: None,
        }
    }

    /// 保存していない変更があるか。
    fn dirty(&self) -> bool {
        self.theme != self.saved
    }

    /// 上下左右を個別に設定しているかを、テーマの値から決め直す。
    fn detect_each(&mut self) {
        let t = &self.theme;
        self.slice_link = Link::of(t.image.slice);
        self.out_link = Link::of(t.image.outside);
        self.pad_each = !all_equal([t.pad_edge, t.pad_inner, t.pad_ends, t.pad_edge]) || t.bg_offset != 0;
        self.sep_each = t.sep.edge_margin != t.sep.inner_margin;
        let differs = |h: &theme::Highlight| h.pad_x != h.pad_y;
        self.dock_hl_each = differs(&t.dock_highlight);
        self.folder_hl_each = FolderView::ALL.map(|v| differs(&t.folder.style(v).highlight));
        self.folder_slice_link = FolderView::ALL.map(|v| Link::of(t.folder.style(v).slice));
        self.name_keep = [None; 3];
        self.off_keep = [None; 3];
        self.list_keep = None;
    }

    fn link(&self, q: Quad) -> &Link {
        match q {
            Quad::Slice => &self.slice_link,
            Quad::Out => &self.out_link,
            Quad::Folder => &self.folder_slice_link[view_index()],
        }
    }

    fn link_mut(&mut self, q: Quad) -> &mut Link {
        match q {
            Quad::Slice => &mut self.slice_link,
            Quad::Out => &mut self.out_link,
            Quad::Folder => &mut self.folder_slice_link[view_index()],
        }
    }

    /// プレビューの線 `k` をドラッグしたときに変える項目。左右の縁だけを出している間は、隠れている上下を変えない。
    fn drag_target(&self, q: Quad, k: usize, sides_only: bool) -> Id {
        let link = self.link(q);
        Link { each: link.each || (q == Quad::Slice && sides_only), ..*link }.target(q, k)
    }

    /// 画像の 4 辺の値（左・上・右・下）
    fn quad_mut(&mut self, q: Quad) -> &mut [i32; 4] {
        match q {
            Quad::Slice => &mut self.theme.image.slice,
            Quad::Out => &mut self.theme.image.outside,
            Quad::Folder => &mut self.theme.folder.style_mut(ed_view()).slice,
        }
    }

    /// 「対称」のチェックを切り替える。入れると右（下）を左（上）にそろえ、動かさずに外せば元の値に戻す。
    fn flip_sym(&mut self, q: Quad, horizontal: bool) {
        let i = !horizontal as usize; // 左か上
        let mut link = *self.link(q);
        let a = self.quad_mut(q);
        link.sym[i] = !link.sym[i];
        if link.sym[i] {
            link.keep[i] = Some((a[i], a[i + 2]));
            a[i + 2] = a[i];
        } else if let Some((near, far)) = link.keep[i].take() {
            if a[i] == near && a[i + 2] == near {
                a[i + 2] = far;
            }
        }
        *self.link_mut(q) = link;
    }

    /// 「個別に設定」の切り替え。表示を変えるだけで、値はそのまま残す（そろえたスライダーを動かしたときにそろう）。
    fn set_each(&mut self, id: Id, on: bool) {
        match id {
            Id::QuadEach(q) => self.link_mut(q).each = on,
            Id::PadEach => self.pad_each = on,
            Id::SepEach => self.sep_each = on,
            Id::HlPadEach(true) => self.dock_hl_each = on,
            Id::HlPadEach(false) => self.folder_hl_each[view_index()] = on,
            _ => {}
        }
    }

    /// テーマの項目を変える。値を使わなくする切り替えでは、元の値を覚えておく。
    fn set_item(&mut self, f: F, v: i32) {
        let i = view_index();
        let st = self.theme.folder.style(ed_view());
        let (name, off) = (st.name_size, st.backdrop_op_off);
        if f == F::LlSame {
            let list = &mut self.theme.folder.list_label;
            if v != 0 {
                self.list_keep = list.take().or(self.list_keep.take());
            } else if list.is_none() {
                *list = self.list_keep.take();
            }
        }
        set_f(&mut self.theme, f, v);
        let st = self.theme.folder.style_mut(ed_view());
        match f {
            F::FoNameAuto if v != 0 && name != 0 => self.name_keep[i] = Some(name),
            F::FoNameAuto if v == 0 => st.name_size = self.name_keep[i].take().unwrap_or(st.name_size),
            F::FoBackdropOff if v == 0 && off.is_some() => self.off_keep[i] = off,
            F::FoBackdropOff if v != 0 => st.backdrop_op_off = self.off_keep[i].take().or(st.backdrop_op_off),
            _ => {}
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
enum Hit {
    Nav(usize),
    Ctl(Id, u8),
    /// スクロールしない上部（テーマの選択・保存・プレビュー欄）の部品
    Top(Id, u8),
    Scroll,
}

#[derive(Clone)]
enum Pk {
    Plain,
    Toggle(bool),
    Slider { min: i32, max: i32, v: i32, l: f32, r: f32 },
    /// スライダーの横の数値の欄（押すと文字で入力できる）
    Num { min: i32, max: i32, v: i32 },
    Combo(Vec<String>, i32),
    Color(u32),
}

/// 数値を文字で入力している欄。
#[derive(Clone, Copy)]
struct NumEdit {
    id: Id,
    min: i32,
    max: i32,
}

struct Placed {
    hit: Hit,
    r: RectF,
    kind: Pk,
}

enum Drag {
    Slider { id: Id, min: i32, max: i32, l: f32, r: f32, last: i32 },
    Guide(usize),
    Scroll { grab: f32 },
}

struct S {
    win: Win,
    hwnd: HWND,
    g: Gfx,
    pal: Palette,
    scale: f32,
    page: Page,
    scroll: f32,
    content_h: f32,
    placed: Vec<Placed>,
    ptr: Pointer<Hit>,
    drag: Option<Drag>,
    cfg: Config,
    themes: Vec<String>,
    monitors: usize,
    /// 数値を文字で入力する欄（ネイティブの EDIT。使うときだけ数値の欄の上に出す）
    num_edit: HWND,
    /// 文字で入力している数値の項目
    num: Option<NumEdit>,
    /// 描いたときの、入力中の数値の欄の矩形
    num_rect: Option<RectF>,
    /// 矢印キーで動かすスライダー（最後に触ったもの）
    focus: Option<Id>,
    edit_font: HFONT,
    edit_brush: (HBRUSH, HBRUSH),
    /// 画像プレビューの表示枠（ガイド線の当たり判定用）
    preview_box: Option<RectF>,
    preview_kind: Pv,
    app_icon: Option<(u64, ID2D1Bitmap)>,
    /// 「情報」の中身を中ボタンのドラッグでずらした量と、ドラッグ中のつかんだ点（イースターエッグ）
    about_off: (f32, f32),
    about_grab: Option<(f32, f32)>,
    /// 隠しボタンを押した時刻と、出している画像
    egg_at: Option<Instant>,
    egg: Option<(u64, ID2D1Bitmap, f32, f32)>,
    /// つまみを押した点とのずれ（画像の px）
    guide_grab: (f32, f32),
    ed: Ed,
    /// 「キーを押して設定」でキーを待っているか
    hk_capture: bool,
    /// 登録したあと、Alt を離したときのメニューの呼び出しを止める
    hk_eat_up: bool,
}

/// どちらのウィンドウか。設定ウィンドウとテーマエディタは同じ部品と描画を使い、状態を別々に持つ。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Win {
    Settings = 0,
    Editor = 1,
}

thread_local! {
    static HWNDS: [Cell<isize>; 2] = const { [Cell::new(0), Cell::new(0)] };
    static STATES: [RefCell<Option<S>>; 2] = const { [RefCell::new(None), RefCell::new(None)] };
    /// いま処理しているウィンドウ（ウィンドウプロシージャと公開関数の入口で切り替える）
    static ACTIVE: Cell<Win> = const { Cell::new(Win::Settings) };
    /// テーマエディタの「フォルダ」で編集している表示形式（プレビューもこの形式。ページを移っても保つ）
    static ED_VIEW: Cell<FolderView> = const { Cell::new(FolderView::Balloon) };
}

fn ed_view() -> FolderView {
    ED_VIEW.with(|c| c.get())
}

/// `w` のウィンドウを対象にして `f` を実行する。
fn with_win<R>(w: Win, f: impl FnOnce() -> R) -> R {
    let prev = ACTIVE.with(|a| a.replace(w));
    let r = f();
    ACTIVE.with(|a| a.set(prev));
    r
}

fn active() -> Win {
    ACTIVE.with(|a| a.get())
}

fn with_s<R>(f: impl FnOnce(&mut S) -> R) -> Option<R> {
    let i = active() as usize;
    STATES.with(|st| match st[i].try_borrow_mut() {
        Ok(mut g) => g.as_mut().map(f),
        Err(_) => None,
    })
}

fn hwnd_of(w: Win) -> Option<HWND> {
    let h = HWNDS.with(|c| c[w as usize].get());
    (h != 0).then_some(HWND(h as *mut _))
}

/// いま処理しているウィンドウ。
fn cur_hwnd() -> Option<HWND> {
    hwnd_of(active())
}

fn invalidate() {
    if let Some(h) = cur_hwnd() {
        unsafe {
            let _ = InvalidateRect(h, None, false);
        }
    }
}

/// 4 辺の値を持つ、画像の項目
#[derive(Clone, Copy, PartialEq, Debug)]
enum Quad {
    /// ドックの背景の、伸ばさない縁
    Slice,
    /// ドックの背景の、外側へはみ出す部分
    Out,
    /// 開いたフォルダの背景の、伸ばさない縁
    Folder,
}

/// 4 辺をどうまとめて動かすか
#[derive(Clone, Copy)]
struct Link {
    /// 上下左右を個別に設定する
    each: bool,
    /// 個別のときも対称にする向き（0 = 左右、1 = 上下）
    sym: [bool; 2],
    /// 対称にしたときの前の値（左か上、右か下）
    keep: [Option<(i32, i32)>; 2],
}

impl Default for Link {
    fn default() -> Self {
        Link { each: false, sym: [true; 2], keep: [None; 2] }
    }
}

impl Link {
    fn of(a: [i32; 4]) -> Self {
        Link { each: !all_equal(a), sym: [a[0] == a[2], a[1] == a[3]], keep: [None; 2] }
    }

    /// 辺 `k`（左・上・右・下）を動かすときに変える項目
    fn target(&self, q: Quad, k: usize) -> Id {
        let one = match q {
            Quad::Slice => [F::SliceL, F::SliceT, F::SliceR, F::SliceB],
            Quad::Out => [F::OutL, F::OutT, F::OutR, F::OutB],
            Quad::Folder => [F::FoSliceL, F::FoSliceT, F::FoSliceR, F::FoSliceB],
        };
        match self.each {
            false => Id::QuadAll(q),
            true if self.sym[k % 2] => Id::QuadPair(q, k.is_multiple_of(2)),
            true => Id::F(one[k % 4]),
        }
    }
}

/// ドックの背景の縁のうち、左右だけが効くか。画像の形を保つ間は高さ全体が背景の厚みに合うので、上下の縁は絵を変えない。
/// 回転しない画像を左右のドックで使うときは上下も効くので、4 辺とも出す。
fn sides_only(t: &Theme) -> bool {
    let vertical = || with_dock(|d| !d.cfg.side.horizontal()).unwrap_or(false);
    t.image.keep && (t.image.rotate || !vertical())
}

fn all_equal(a: [i32; 4]) -> bool {
    a.iter().all(|v| *v == a[0])
}

// ---------------------------------------------------------------------------
// 開く・閉じる

/// 「情報」ページから開くライセンスの文書（exe の隣にあるときだけ）。
fn license_file() -> Option<&'static std::path::Path> {
    static FILE: std::sync::OnceLock<Option<std::path::PathBuf>> = std::sync::OnceLock::new();
    FILE.get_or_init(|| Some(crate::datadir::exe_dir().join("licenses.html")).filter(|p| p.is_file())).as_deref()
}

/// 「情報」の隠しボタンを押したときの画像と、出しておく時間
const EGG_IMAGE: &[u8] = include_bytes!("../../assets/egg.jpg");
const EGG_TIMER_ID: usize = 8;
const EGG_MS: u32 = 3000;

const WIDTH: i32 = 1000;
/// 「動作」ページがスクロールせずに全部見える高さ
const HEIGHT: i32 = 832;
const NAV_W: f32 = 240.0;
const ED_WIDTH: i32 = 1120;
const ED_HEIGHT: i32 = 920;
const ED_NAV_W: f32 = 200.0;
/// テーマエディタの上部の、テーマの選択と保存の帯の高さ
const ED_BAR_H: f32 = 56.0;
/// 項目を並べる幅の上限（広いウィンドウでは中央に置く）
const CONTENT_MAX: f32 = 1000.0;

pub fn page_by_index(i: usize) -> Option<Page> {
    PAGES.get(i).map(|p| p.0)
}

/// テーマエディタのページを切り替える（ED_PARTS の番号）。
pub fn set_theme_part(n: usize) {
    with_win(Win::Editor, || go_part(n));
}

fn go_part(n: usize) {
    end_num_edit(true);
    with_s(|s| {
        s.focus = None;
        s.ed.part = ED_PARTS[n.min(ED_PARTS.len() - 1)].0;
        s.scroll = 0.0;
        s.ptr.hover = None;
    });
    // 「フォルダ」のページでは、プレビュー欄に開いたフォルダを出す
    update_sample();
    invalidate();
}

/// テーマエディタの「フォルダ」の表示形式を切り替える（0 = 縦に展開、1 = 吹き出し、2 = パネル）。
pub fn set_folder_view(n: usize) {
    with_win(Win::Editor, || act(Id::EdFolderView, n as i32));
}

pub fn open(_owner: HWND) {
    open_page(None);
}

/// 開いているウィンドウを前面に出す。開いていなければ false。
fn bring_front(w: Win) -> bool {
    let Some(h) = hwnd_of(w) else { return false };
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        let _ = SetForegroundWindow(h);
    }
    true
}

/// 設定ウィンドウを開く（開いていれば前面に出す）。`page` を指定するとそのページを表示する。
pub fn open_page(page: Option<Page>) {
    with_win(Win::Settings, || {
        if bring_front(Win::Settings) {
            if let Some(p) = page {
                go(p);
            }
            return;
        }
        create(Win::Settings, page.unwrap_or(Page::General));
    });
}

/// テーマエディタを開く（開いていれば前面に出す）。
pub fn open_editor() {
    with_win(Win::Editor, || {
        if bring_front(Win::Editor) {
            return;
        }
        // 「フォルダ」で最初に選ぶ形式は、テーマの標準スタイルの形式
        if let Some(v) = with_dock(|d| d.theme.standard.view) {
            ED_VIEW.with(|c| c.set(v));
        }
        create(Win::Editor, Page::Theme);
        update_sample();
        invalidate();
    });
}

/// ウィンドウを作る（`with_win` の中で呼ぶ）。
fn create(win: Win, page: Page) {
    let Some((cfg, dir)) = with_dock(|d| {
        d.check_theme();
        (d.cfg.clone(), d.themes_dir())
    }) else {
        return;
    };
    let Some(g) = Gfx::new() else { return };
    let th = theme::load(&dir, &cfg.theme);
    unsafe {
        let (class, title, proc_, width, height): (PCWSTR, &str, WNDPROC, i32, i32) = match win {
            Win::Settings => (w!("RSDockSettings"), concat!("ドックの設定 - ", env!("APP_NAME")), Some(settings_proc), WIDTH, HEIGHT),
            Win::Editor => (w!("RSDockThemeEditor"), concat!("テーマエディタ - ", env!("APP_NAME")), Some(editor_proc), ED_WIDTH, ED_HEIGHT),
        };
        let Some(hinst) = ui::register_class(class, proc_, WNDCLASS_STYLES(0)) else { return };
        let title = crate::icons::wide(title);
        let style = WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN;
        let Ok(hwnd) =
            CreateWindowExW(WINDOW_EX_STYLE(0), class, PCWSTR(title.as_ptr()), style, CW_USEDEFAULT, CW_USEDEFAULT, 100, 100, None, None, hinst, None)
        else {
            return;
        };
        HWNDS.with(|c| c[win as usize].set(hwnd.0 as isize));

        // DPI に合わせて大きさを決め、ドックのあるモニターの中央に置く
        let dpi = GetDpiForWindow(hwnd).max(96);
        let scale = dpi as f32 / 96.0;
        let wa = system::pick_monitor(cfg.monitor.max(0) as usize).work;
        let cw = ((width as f32 * scale) as i32).min(wa.right - wa.left - 40);
        let ch = ((height as f32 * scale) as i32).min(wa.bottom - wa.top - 80);
        let (ww, wh) = ui::frame_size(cw, ch, style, WINDOW_EX_STYLE(0), dpi);
        let x = (wa.left + ((wa.right - wa.left) - ww) / 2).max(wa.left);
        let y = (wa.top + ((wa.bottom - wa.top) - wh) / 2).max(wa.top);
        let _ = SetWindowPos(hwnd, None, x, y, ww, wh, SWP_NOZORDER | SWP_NOACTIVATE);

        // 数値の入力欄（右寄せ）
        let num_edit = ui::create_edit(hwnd, NUM_EDIT_ID, WINDOW_STYLE(ui::ES_RIGHT), (0, 0, 10, 10), "", None, None);

        let pal = ui::palette();
        ui::apply_titlebar(hwnd, pal.dark);
        let themes = theme::list(&dir);
        let fonts = if win == Win::Editor { crate::render::font_families() } else { Vec::new() };
        STATES.with(|s| {
            *s[win as usize].borrow_mut() = Some(S {
                win,
                hwnd,
                g,
                pal,
                scale,
                page,
                scroll: 0.0,
                content_h: 0.0,
                placed: Vec::new(),
                ptr: Pointer::default(),
                drag: None,
                cfg,
                themes,
                monitors: system::monitors().len().max(1),
                num_edit,
                num: None,
                num_rect: None,
                focus: None,
                edit_font: HFONT::default(),
                edit_brush: (HBRUSH::default(), HBRUSH::default()),
                preview_box: None,
                preview_kind: Pv::Dock,
                app_icon: None,
                about_off: (0.0, 0.0),
                about_grab: None,
                egg_at: None,
                egg: None,
                guide_grab: (0.0, 0.0),
                hk_capture: false,
                hk_eat_up: false,
                ed: Ed::new(th.clone(), dir, fonts),
            })
        });
        with_s(|s| s.ed.detect_each());
        update_resources();
        if win == Win::Editor {
            load_image();
        }
        let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
        let _ = SetForegroundWindow(hwnd);
    }
}

/// 拡大率・配色に合わせて、入力欄のフォントとブラシを作り直す。
fn update_resources() {
    with_s(|s| unsafe {
        let font = ui_font(14.0, s.scale);
        SendMessageW(s.num_edit, WM_SETFONT, WPARAM(font.0 as usize), LPARAM(1));
        if !s.edit_font.is_invalid() {
            let _ = DeleteObject(HGDIOBJ(s.edit_font.0));
        }
        s.edit_font = font;
        for b in [s.edit_brush.0, s.edit_brush.1] {
            if !b.is_invalid() {
                let _ = DeleteObject(HGDIOBJ(b.0));
            }
        }
        s.edit_brush = (CreateSolidBrush(colorref(s.pal.ctl)), CreateSolidBrush(colorref(s.pal.input_bg)));
    });
}

/// 終了してよいか。テーマエディタに保存していない変更があれば、保存するか確認する。
pub fn confirm_exit() -> bool {
    thread_local!(static ASKING: Cell<bool> = const { Cell::new(false) });
    let Some(h) = hwnd_of(Win::Editor) else { return true };
    if !with_win(Win::Editor, || with_s(|s| s.ed.dirty())).unwrap_or(false) {
        return true;
    }
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        // 色の選択などを開いていれば、それを前に出す（先に閉じてもらう）
        let _ = SetForegroundWindow(GetLastActivePopup(h));
        if !windows::Win32::UI::Input::KeyboardAndMouse::IsWindowEnabled(h).as_bool() {
            return false;
        }
    }
    let Some(_asking) = ui::Once::enter(&ASKING) else { return false };
    with_win(Win::Editor, confirm_discard)
}

/// ドックの終了時など、確認せずに閉じる。
pub fn close() {
    for w in [Win::Editor, Win::Settings] {
        if let Some(h) = hwnd_of(w) {
            unsafe {
                let _ = DestroyWindow(h);
            }
        }
    }
}

/// ドックの設定が外から変わったときに表示を更新する。
pub fn refresh() {
    let dir = with_dock(|d| {
        d.check_theme();
        d.themes_dir()
    });
    for w in [Win::Settings, Win::Editor] {
        with_win(w, || {
            with_s(|s| {
                if let Some(dir) = &dir {
                    s.themes = theme::list(dir);
                }
                s.monitors = system::monitors().len().max(1);
            });
            if w == Win::Editor {
                update_sample();
            }
            invalidate();
        });
    }
}

fn go(p: Page) {
    set_hotkey_capture(false);
    end_num_edit(true);
    with_s(|s| {
        s.focus = None;
        s.page = p;
        s.scroll = 0.0;
        s.about_off = (0.0, 0.0);
        (s.egg_at, s.egg) = (None, None);
        s.ptr.hover = None;
    });
    invalidate();
}

// ---------------------------------------------------------------------------
// ウィンドウプロシージャ

fn mouse_pos(lparam: LPARAM) -> (f32, f32) {
    let x = (lparam.0 & 0xFFFF) as i16 as f32;
    let y = ((lparam.0 >> 16) & 0xFFFF) as i16 as f32;
    let sc = with_s(|s| s.scale).unwrap_or(1.0);
    (x / sc, y / sc)
}

fn slider_value(min: i32, max: i32, l: f32, r: f32, x: f32) -> i32 {
    let f = ((x - l) / (r - l).max(1.0)).clamp(0.0, 1.0);
    min + (f * (max - min) as f32).round() as i32
}

fn on_mouse_move(x: f32, y: f32) {
    let drag = with_s(|s| match &s.drag {
        Some(Drag::Slider { id, min, max, l, r, last }) => Some((0u8, *id, *min, *max, *l, *r, *last, 0usize, 0.0f32)),
        Some(Drag::Guide(k)) => Some((1, Id::None, 0, 0, 0.0, 0.0, 0, *k, 0.0)),
        Some(Drag::Scroll { grab }) => Some((2, Id::None, 0, 0, 0.0, 0.0, 0, 0, *grab)),
        None => None,
    })
    .flatten();
    match drag {
        Some((0, id, min, max, l, r, last, _, _)) => {
            let v = slider_value(min, max, l, r, x);
            if v != last {
                with_s(|s| {
                    if let Some(Drag::Slider { last, .. }) = &mut s.drag {
                        *last = v;
                    }
                });
                act(id, v);
            }
        }
        Some((1, _, _, _, _, _, _, k, _)) => drag_guide_to(k, x, y),
        Some((_, _, _, _, _, _, _, _, grab)) => {
            with_s(|s| {
                let (_, ph) = s.client();
                let h = ph as f32 / s.scale;
                let (tt, track_h) = s.track(h);
                let len = (track_h * h / s.content_h).max(24.0);
                let max = (s.content_h - h).max(1.0);
                let t = (y - grab - tt) / (track_h - len).max(1.0);
                s.scroll = (t * max).clamp(0.0, max);
            });
            invalidate();
        }
        None => {
            let changed = with_s(|s| {
                let h = s.hit_test(x, y);
                s.ptr.move_to(h)
            })
            .unwrap_or(false);
            if changed {
                invalidate();
            }
        }
    }
}

fn on_button_down(hwnd: HWND, x: f32, y: f32) {
    let hit = with_s(|s| s.hit_test(x, y)).flatten();
    // 数値の欄を押したら、文字で入力する
    if let Some(Hit::Ctl(id, 1)) = hit {
        if with_s(|s| matches!(s.placed_of(Hit::Ctl(id, 1)).map(|p| &p.kind), Some(Pk::Num { .. }))).unwrap_or(false) {
            start_num_edit(id, None);
            return;
        }
    }
    unsafe {
        // ほかを押したら、入力中の数値を確定する（EN_KILLFOCUS で end_num_edit が呼ばれる）
        let _ = SetFocus(hwnd);
        SetCapture(hwnd);
    }
    end_num_edit(true);
    // 押したスライダーを、矢印キーで動かす対象にする
    with_s(|s| {
        s.focus = match hit {
            Some(h @ Hit::Ctl(id, 0)) if matches!(s.placed_of(h).map(|p| &p.kind), Some(Pk::Slider { .. })) => Some(id),
            _ => None,
        }
    });
    // ガイド線はプレビューの枠内で、線の近くを押したときだけ
    if let Some(k) = hit_handle(x, y) {
        grab_handle(k, x, y);
        return;
    }
    with_s(|s| {
        s.ptr.press = hit;
        match hit {
            Some(Hit::Scroll) => {
                let (_, ph) = s.client();
                let h = ph as f32 / s.scale;
                let (tt, track_h) = s.track(h);
                let len = (track_h * h / s.content_h).max(24.0);
                let max = (s.content_h - h).max(1.0);
                let t = tt + (track_h - len) * (s.scroll / max);
                let grab = if y >= t && y <= t + len { y - t } else { len / 2.0 };
                s.drag = Some(Drag::Scroll { grab });
            }
            Some(h) => {
                if let Some(Placed { kind: Pk::Slider { min, max, l, r, .. }, .. }) = s.placed_of(h) {
                    if let Hit::Ctl(id, _) = h {
                        s.drag = Some(Drag::Slider { id, min: *min, max: *max, l: *l, r: *r, last: i32::MIN });
                    }
                }
            }
            None => {}
        }
    });
    // スクロールとスライダーのドラッグ中は、離した位置まで追う
    if with_s(|s| matches!(s.drag, Some(Drag::Scroll { .. } | Drag::Slider { .. }))).unwrap_or(false) {
        on_mouse_move(x, y);
    }
    invalidate();
}

fn on_button_up(x: f32, y: f32) {
    let (press, dragging) = with_s(|s| (s.ptr.press.take(), s.drag.take().is_some())).unwrap_or((None, false));
    unsafe {
        let _ = ReleaseCapture();
    }
    if !dragging {
        if let Some(h) = press {
            if with_s(|s| s.hit_test(x, y)).flatten() == Some(h) {
                click(h);
            }
        }
    }
    with_s(|s| s.ptr.hover = s.hit_test(x, y));
    invalidate();
}

unsafe extern "system" fn settings_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    with_win(Win::Settings, || wnd_proc(hwnd, msg, wparam, lparam))
}

unsafe extern "system" fn editor_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    with_win(Win::Editor, || wnd_proc(hwnd, msg, wparam, lparam))
}

unsafe fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_PAINT => {
            // 待っているプレビューの更新を先に済ませて、描くのを 1 回にまとめる
            if active() == Win::Editor {
                flush_preview();
            }
            let mut ps = PAINTSTRUCT::default();
            let hdc = BeginPaint(hwnd, &mut ps);
            if let Some(cfg) = with_dock(|d| d.cfg.clone()) {
                with_s(|s| s.cfg = cfg);
            }
            with_s(|s| s.paint(hdc));
            let _ = EndPaint(hwnd, &ps);
            LRESULT(0)
        }
        WM_ERASEBKGND => LRESULT(1),
        WM_SIZE => {
            let _ = InvalidateRect(hwnd, None, false);
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            with_s(|s| s.ptr.track(hwnd));
            let (x, y) = mouse_pos(lparam);
            if !with_s(|s| s.drag_about(x, y)).unwrap_or(false) {
                on_mouse_move(x, y);
            }
            LRESULT(0)
        }
        WM_MBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            let grab = with_s(|s| {
                let on = s.win == Win::Settings && s.page == Page::Info && x >= NAV_W && s.drag.is_none() && s.ptr.press.is_none();
                if on {
                    s.about_grab = Some((x - s.about_off.0, y - s.about_off.1));
                }
                on
            });
            if grab == Some(true) {
                SetCapture(hwnd);
            }
            LRESULT(0)
        }
        WM_MBUTTONUP => {
            if with_s(|s| s.about_grab.is_some()).unwrap_or(false) {
                let _ = ReleaseCapture();
            }
            LRESULT(0)
        }
        WM_MOUSELEAVE => {
            with_s(|s| {
                let dragging = s.drag.is_some();
                s.ptr.leave(dragging);
            });
            invalidate();
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            let (x, y) = mouse_pos(lparam);
            on_button_down(hwnd, x, y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            let (x, y) = mouse_pos(lparam);
            on_button_up(x, y);
            LRESULT(0)
        }
        WM_CAPTURECHANGED => {
            with_s(|s| {
                s.drag = None;
                s.about_grab = None;
                s.ptr.press = None;
            });
            invalidate();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let d = ((wparam.0 >> 16) & 0xFFFF) as i16 as f32;
            // 入力中の数値は、欄が動く前に確定する
            end_num_edit(true);
            with_s(|s| s.scroll_by(-d / 120.0 * 64.0));
            // スクロールで位置が変わった部品のホバーを合わせる
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            let _ = ScreenToClient(hwnd, &mut pt);
            let sc = with_s(|s| s.scale).unwrap_or(1.0);
            invalidate();
            let _ = UpdateWindow(hwnd);
            with_s(|s| s.ptr.hover = s.hit_test(pt.x as f32 / sc, pt.y as f32 / sc));
            invalidate();
            LRESULT(0)
        }
        WM_SETCURSOR => {
            if (lparam.0 & 0xFFFF) as u32 == HTCLIENT {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                let _ = ScreenToClient(hwnd, &mut pt);
                let sc = with_s(|s| s.scale).unwrap_or(1.0);
                // 「情報」のリンク
                let (x, y) = (pt.x as f32 / sc, pt.y as f32 / sc);
                let link = |h: &Hit| matches!(h, Hit::Ctl(Id::OpenRepo | Id::OpenLicense | Id::OpenData, _));
                if with_s(|s| s.placed.iter().any(|q| link(&q.hit) && q.r.contains(x, y))).unwrap_or(false) {
                    SetCursor(LoadCursorW(None, IDC_HAND).unwrap_or_default());
                    return LRESULT(1);
                }
                let drag = with_s(|s| match s.drag {
                    Some(Drag::Guide(k)) => Some(k),
                    _ => None,
                })
                .flatten();
                if let Some(k) = drag.or_else(|| hit_handle(pt.x as f32 / sc, pt.y as f32 / sc)) {
                    let c = handle_cursor(k);
                    SetCursor(LoadCursorW(None, c).unwrap_or_default());
                    return LRESULT(1);
                }
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CTLCOLOREDIT => {
            let hdc = HDC(wparam.0 as *mut _);
            let r = with_s(|s| {
                let focused = GetFocus() == HWND(lparam.0 as *mut _);
                ui::edit_colors(hdc, &s.pal, focused);
                if focused {
                    s.edit_brush.1
                } else {
                    s.edit_brush.0
                }
            });
            match r {
                Some(b) => LRESULT(b.0 as isize),
                None => DefWindowProcW(hwnd, msg, wparam, lparam),
            }
        }
        WM_COMMAND => {
            // 入力欄のフォーカスや内容が変わったら枠とボタンを描き直す
            let code = ((wparam.0 >> 16) & 0xFFFF) as u32;
            // 数値の入力欄からフォーカスが外れたら確定する
            if code == 0x0200 /* EN_KILLFOCUS */ && (wparam.0 & 0xFFFF) == NUM_EDIT_ID {
                end_num_edit(true);
            }
            if matches!(code, 0x0100 | 0x0200 | 0x0300) {
                invalidate();
            }
            LRESULT(0)
        }
        WM_ACTIVATE => {
            // 画像ソフトなどから戻ってきたら、テーマの画像が上書きされていないかを見る
            if wparam.0 & 0xFFFF != 0 && active() == Win::Editor {
                SetTimer(hwnd, FILES_TIMER_ID, 0, None);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_TIMER if wparam.0 == FILES_TIMER_ID => {
            let _ = KillTimer(hwnd, FILES_TIMER_ID);
            refresh_images();
            LRESULT(0)
        }
        WM_GETMINMAXINFO => {
            let mmi = &mut *(lparam.0 as *mut MINMAXINFO);
            let sc = GetDpiForWindow(hwnd).max(96) as f32 / 96.0;
            let (mw, mh) = if active() == Win::Editor { (900.0, 640.0) } else { (720.0, 480.0) };
            mmi.ptMinTrackSize = POINT { x: (mw * sc) as i32, y: (mh * sc) as i32 };
            LRESULT(0)
        }
        WM_DPICHANGED => {
            let dpi = ((wparam.0 >> 16) & 0xFFFF) as u32;
            with_s(|s| s.scale = dpi.max(96) as f32 / 96.0);
            update_resources();
            // 拡大率の高いモニターでは提案された大きさが画面を超えることがあるので、作業領域に収める
            let r = &*(lparam.0 as *const RECT);
            let wa = ui::work_area(MonitorFromRect(r, MONITOR_DEFAULTTONEAREST));
            let (w, h) = ((r.right - r.left).min(wa.right - wa.left), (r.bottom - r.top).min(wa.bottom - wa.top));
            let (x, y) = ui::dpi_pos(r, &wa, w, h);
            let _ = SetWindowPos(hwnd, None, x, y, w, h, SWP_NOZORDER | SWP_NOACTIVATE);
            invalidate();
            LRESULT(0)
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED | WM_SYSCOLORCHANGE => {
            // ライト／ダークの変更に合わせる
            let pal = ui::palette();
            if with_s(|s| std::mem::replace(&mut s.pal, pal) != pal).unwrap_or(false) {
                ui::apply_titlebar(hwnd, pal.dark);
                update_resources();
                invalidate();
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if hotkey_key_down(wparam.0 as u32) {
                return LRESULT(0);
            }
            if msg == WM_KEYDOWN && slider_key(wparam.0 as u32) {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CHAR if !with_s(|s| s.hk_capture || s.hk_eat_up).unwrap_or(false) && slider_char(wparam.0 as u32) => LRESULT(0),
        WM_SYSKEYUP | WM_SYSCHAR | WM_CHAR | WM_KEYUP => {
            // キーを待っている間と、Alt を含む組み合わせを登録した直後は、メニューを呼び出さない
            let eat = with_s(|s| {
                let eat = s.hk_capture || s.hk_eat_up;
                if (msg == WM_SYSKEYUP || msg == WM_KEYUP) && wparam.0 == 0x12 {
                    s.hk_eat_up = false;
                }
                eat
            })
            .unwrap_or(false);
            if eat {
                return LRESULT(0);
            }
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_KILLFOCUS => {
            set_hotkey_capture(false);
            DefWindowProcW(hwnd, msg, wparam, lparam)
        }
        WM_CLOSE => {
            set_hotkey_capture(false);
            if active() == Win::Settings {
                let _ = DestroyWindow(hwnd);
            } else if confirm_discard() {
                drop_preview();
                with_dock(|d| d.set_preview_theme(None));
                let _ = DestroyWindow(hwnd);
            }
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == EGG_TIMER_ID => {
            let _ = KillTimer(hwnd, EGG_TIMER_ID);
            with_s(|s| (s.egg_at, s.egg) = (None, None));
            invalidate();
            LRESULT(0)
        }
        WM_TIMER if wparam.0 == PREVIEW_TIMER_ID => {
            flush_preview();
            LRESULT(0)
        }
        WM_DESTROY => {
            let win = active();
            if win == Win::Editor {
                drop_preview();
            }
            HWNDS.with(|c| c[win as usize].set(0));
            if let Some(s) = STATES.with(|st| st[win as usize].borrow_mut().take()) {
                if !s.edit_font.is_invalid() {
                    let _ = DeleteObject(HGDIOBJ(s.edit_font.0));
                }
                for b in [s.edit_brush.0, s.edit_brush.1] {
                    if !b.is_invalid() {
                        let _ = DeleteObject(HGDIOBJ(b.0));
                    }
                }
            }
            with_dock(|d| {
                if win == Win::Editor {
                    d.set_preview_theme(None);
                }
                d.save();
            });
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 個別に設定している間は、4 辺をまとめて動かすスライダーを出さない。
    #[test]
    fn no_common_slider_while_each() {
        for q in [Quad::Slice, Quad::Out, Quad::Folder] {
            let mut ed = Ed::new(Theme::default(), PathBuf::new(), Vec::new());
            for each in [false, true] {
                ed.link_mut(q).each = each;
                let mut v = Vec::new();
                quad_rows(&ed, q, ("縁", ""), [5; 4], (100, 50), &mut v);
                assert_eq!(v.iter().any(|r| r.id == Id::QuadAll(q)), !each);
                assert!(!v[0].child && v.iter().any(|r| r.id == Id::QuadEach(q)));
            }
        }
    }

    /// 画像の形を保つ間は、効かない上下の縁を出さず、左右を動かしても上下の値を変えない。
    #[test]
    fn keep_shape_shows_only_the_sides() {
        let mut t = Theme::default();
        t.kind = Kind::Image;
        t.image.file = "bg.png".into();
        t.image.slice = [5; 4];
        let mut ed = Ed::new(t, PathBuf::new(), Vec::new());
        ed.part = Part::Back;
        ed.detect_each();
        let ids = |ed: &Ed| {
            let mut v = Vec::new();
            theme_rows(ed, &mut v);
            v.into_iter().map(|r| r.id).collect::<Vec<_>>()
        };
        let has = |ed: &Ed, id: Id| ids(ed).contains(&id);
        assert!(has(&ed, Id::QuadAll(Quad::Slice)) && has(&ed, Id::F(F::Scale)) && !has(&ed, Id::SliceSym));
        ed.theme.image.keep = true;
        assert!(sides_only(&ed.theme));
        assert!(has(&ed, Id::SliceSym) && has(&ed, Id::QuadPair(Quad::Slice, true)) && has(&ed, Id::QuadAll(Quad::Out)));
        for id in [Id::QuadAll(Quad::Slice), Id::QuadEach(Quad::Slice), Id::QuadPair(Quad::Slice, false), Id::F(F::SliceT), Id::F(F::SliceB), Id::F(F::Scale)] {
            assert!(!has(&ed, id));
        }
        assert!(ed.drag_target(Quad::Slice, 0, true) == Id::QuadPair(Quad::Slice, true));
        assert!(ed.drag_target(Quad::Slice, 0, false) == Id::QuadAll(Quad::Slice) && ed.drag_target(Quad::Out, 0, true) == Id::QuadAll(Quad::Out));
        ed.theme.image.slice[2] = 9;
        ed.detect_each();
        assert!(has(&ed, Id::F(F::SliceL)) && has(&ed, Id::F(F::SliceR)));
    }

    /// 大きさの違う画像を選ぶと、並べる範囲とフォルダ名の位置を決め直す。同じ大きさなら残す。
    #[test]
    fn area_follows_the_new_image() {
        let a = [30, 40, 200, 100];
        assert_eq!(area_for(a, Some((640, 320)), (640, 320)), None);
        assert_eq!(area_for(a, Some((640, 320)), (300, 520)), Some(([30, 30, 240, 460], [150, 15])));
        // 初めて選んだとき
        assert_eq!(area_for([0; 4], None, (100, 100)), Some(([10, 10, 80, 80], [50, 5])));
        // 前の画像が読めないときは、収まるなら残す
        assert_eq!(area_for(a, None, (640, 320)), None);
        assert!(area_for(a, None, (100, 100)).is_some());
    }

    /// 対称にした向きの 2 辺は一緒に動き、もう一方の向きは別々に動く。チェックを外せば元の値に戻る。
    #[test]
    fn symmetric_edges() {
        let q = Quad::Slice;
        let l = Link::of([132, 20, 132, 48]);
        assert!(l.each && l.sym == [true, false]);
        assert!(l.target(q, 2) == Id::QuadPair(q, true) && l.target(q, 1) == Id::F(F::SliceT) && l.target(q, 3) == Id::F(F::SliceB));
        assert!(Link::of([5; 4]).target(q, 3) == Id::QuadAll(q));
        let mut t = Theme::default();
        t.image.slice = [1, 2, 3, 4];
        let mut ed = Ed::new(t, PathBuf::new(), Vec::new());
        ed.detect_each();
        ed.flip_sym(q, true);
        assert_eq!(ed.theme.image.slice, [1, 2, 1, 4]);
        ed.flip_sym(q, true);
        assert!(ed.theme.image.slice == [1, 2, 3, 4] && !ed.dirty());
        // 対称にしている間に動かしたら、戻さない
        ed.flip_sym(q, false);
        (ed.theme.image.slice[1], ed.theme.image.slice[3]) = (9, 9);
        ed.flip_sym(q, false);
        assert_eq!(ed.theme.image.slice, [1, 9, 3, 9]);
    }

    /// プレビュー欄の枠は画像の縦横比に合い、決めた大きさに収まる。
    #[test]
    fn preview_frame_follows_the_image() {
        assert_eq!(frame_size(144, 144, 480.0, 300.0), (300.0, 300.0));
        assert_eq!(frame_size(100, 200, 480.0, 300.0), (162.0, 300.0));
        assert_eq!(frame_size(456, 114, 480.0, 300.0), (480.0, 138.0));
        for (w, h) in [(1, 8192), (8192, 1), (1, 1), (3000, 2000)] {
            let (fw, fh) = frame_size(w, h, 480.0, 300.0);
            assert!((48.0..=480.0).contains(&fw) && (48.0..=300.0).contains(&fh), "{w}x{h} → {fw}x{fh}");
        }
    }

    /// 「個別に設定」を切ってもテーマの値は変わらず、戻せば元の値のまま。
    #[test]
    fn each_switch_keeps_values() {
        let mut t = Theme::default();
        t.image.slice = [1, 2, 3, 4];
        t.image.outside = [5, 6, 7, 8];
        (t.pad_edge, t.pad_inner, t.pad_ends, t.bg_offset) = (1, 2, 3, 4);
        (t.sep.edge_margin, t.sep.inner_margin) = (1, 2);
        (t.dock_highlight.pad_x, t.dock_highlight.pad_y) = (1, 2);
        let h = &mut t.folder.style_mut(ed_view()).highlight;
        (h.pad_x, h.pad_y) = (3, 4);
        t.folder.style_mut(ed_view()).slice = [1, 2, 3, 4];
        let mut ed = Ed::new(t, PathBuf::new(), Vec::new());
        ed.detect_each();
        for id in [Id::QuadEach(Quad::Slice), Id::QuadEach(Quad::Out), Id::PadEach, Id::SepEach, Id::HlPadEach(true), Id::HlPadEach(false), Id::QuadEach(Quad::Folder)] {
            ed.set_each(id, false);
        }
        assert!(!(ed.slice_link.each || ed.out_link.each || ed.pad_each || ed.sep_each || ed.dock_hl_each || ed.folder_hl_each[view_index()] || ed.link(Quad::Folder).each));
        assert!(!ed.dirty());
        for id in [Id::QuadEach(Quad::Slice), Id::QuadEach(Quad::Out), Id::PadEach, Id::SepEach, Id::HlPadEach(true), Id::HlPadEach(false), Id::QuadEach(Quad::Folder)] {
            ed.set_each(id, true);
        }
        assert!(ed.slice_link.each && ed.out_link.each && ed.pad_each && ed.sep_each && !ed.dirty());
        assert!(ed.dock_hl_each && ed.folder_hl_each[view_index()] && ed.link(Quad::Folder).each);
    }

    /// 値を使わなくする切り替えも、戻せば元の値になる。
    #[test]
    fn auto_switch_restores_values() {
        let mut t = Theme::default();
        let st = t.folder.style_mut(ed_view());
        (st.name_size, st.backdrop_op_off) = (17, Some(33));
        let mut ed = Ed::new(t, PathBuf::new(), Vec::new());
        ed.set_item(F::FoNameAuto, 1);
        ed.set_item(F::FoBackdropOff, 0);
        let st = ed.theme.folder.style(ed_view());
        assert_eq!((st.name_size, st.backdrop_op_off), (0, None));
        ed.set_item(F::FoNameAuto, 0);
        ed.set_item(F::FoBackdropOff, 1);
        assert!(!ed.dirty());
        // 縦に展開の名前: 初めて別にしたときは、今の見え方から始める
        let look = ed.theme.list_label();
        ed.set_item(F::LlSame, 0);
        assert_eq!(ed.theme.folder.list_label.as_ref(), Some(&look));
        ed.set_item(F::LlBg, 0);
        ed.set_item(F::LlSame, 1);
        assert!(!ed.dirty() && ed.theme.list_label() == look);
        ed.set_item(F::LlSame, 0);
        assert_eq!(get_f(&ed.theme, F::LlBg), 0);
        assert!(!ed.theme.label.bg || get_f(&ed.theme, F::LbBg) == 1);
    }

    /// ドックのハイライトがオフの間は、見た目の項目を出さない。
    #[test]
    fn highlight_items_only_when_on() {
        let mut ed = Ed::new(Theme::default(), PathBuf::new(), Vec::new());
        ed.part = Part::Hover;
        for on in [false, true] {
            set_f(&mut ed.theme, F::StdHighlight, on as i32);
            let mut v = Vec::new();
            theme_rows(&ed, &mut v);
            assert!(v.iter().any(|r| r.id == Id::F(F::StdHighlight)));
            assert_eq!(v.iter().any(|r| r.id == Id::F(F::DkHlFill)), on);
        }
    }

    /// 上の項目がオフで効かない項目は出さず、オンにすれば出す。
    #[test]
    fn unused_items_are_hidden() {
        let has = |t: &Theme, part: Part, f: F| {
            let mut ed = Ed::new(t.clone(), PathBuf::new(), Vec::new());
            ed.part = part;
            let mut v = Vec::new();
            theme_rows(&ed, &mut v);
            v.iter().any(|r| r.id == Id::F(f))
        };
        ED_VIEW.with(|c| c.set(FolderView::Grid));
        let mut t = Theme::default();
        t.kind = Kind::Image;
        t.image.file = String::new();
        t.icon.opacity = 50;
        t.dock_highlight.border_w = 0;
        t.folder.grid.highlight.border_w = 0;
        t.folder.grid.image = String::new();
        t.folder.grid.bg = PanelBg::Fixed;
        for on in [false, true] {
            (t.standard.zoom, t.standard.indicator, t.standard.highlight) = (on, on, true);
            (t.dock_highlight.fill, t.folder.grid.highlight.fill) = (on, on);
            if on {
                t.image.file = "a.png".into();
                t.folder.grid.image = "a.png".into();
            }
            for (part, f) in [
                (Part::Icon, F::ZoomPercent),
                (Part::Icon, F::ZoomMs),
                (Part::Icon, F::ZoomOpaque),
                (Part::Indicator, F::IcIndColor),
                (Part::Hover, F::DkHlRadius),
                (Part::FoHover, F::FoHlRadius),
                (Part::Back, F::Scale),
                (Part::FoBack, F::FoImgScale),
                (Part::FoBack, F::FoAreaL),
            ] {
                assert_eq!(has(&t, part, f), on, "{f:?}");
            }
            assert!(has(&t, Part::Icon, F::IcOpacity) && has(&t, Part::Back, F::PadEdge) == has(&t, Part::Back, F::PadInner));
        }
        t.icon.opacity = 100;
        assert!(!has(&t, Part::Icon, F::ZoomOpaque));
    }

    #[test]
    fn typed_numbers() {
        assert_eq!(parse_num("12"), Some(12));
        assert_eq!(parse_num(" 48 px"), Some(48));
        assert_eq!(parse_num("１２０"), Some(120));
        assert_eq!(parse_num("－３"), Some(-3));
        assert_eq!(parse_num("-128"), Some(-128));
        assert_eq!(parse_num("7.6"), Some(8));
        assert_eq!(parse_num(".5"), Some(1));
        assert_eq!(parse_num("abc"), None);
        assert_eq!(parse_num("-"), None);
        assert_eq!(parse_num(""), None);
        // 矢印 1 回は 1、PageUp などは範囲の 1 割（最低 1）
        assert_eq!(num_step(0, 3000, false), 1);
        assert_eq!(num_step(0, 3000, true), 300);
        assert_eq!(num_step(0, 5, true), 1);
    }

    /// テーマエディタの項目が、どこかのページに必ずあり、2 つ以上のページには出ない
    /// （出すかどうかの切り替えだけは、「テーマ」のページとそれぞれのページの両方に出す）。
    #[test]
    fn every_theme_item_is_on_one_page() {
        let mut found: std::collections::HashMap<usize, Part> = Default::default();
        for kind in [Kind::Shape, Kind::Image] {
            for view in FolderView::ALL {
                for bg in PanelBg::ALL {
                    let mut t = Theme::parse("", "t");
                    t.kind = kind;
                    ED_VIEW.with(|c| c.set(view));
                    let mut ed = Ed::new(t, PathBuf::new(), Vec::new());
                    set_f(&mut ed.theme, F::FoBg, PanelBg::ALL.iter().position(|x| *x == bg).unwrap() as i32);
                    // 折りたたまれる項目も出す
                    for f in [F::StdHighlight, F::StdZoom, F::StdIndicator] {
                        set_f(&mut ed.theme, f, 1);
                    }
                    ed.theme.icon.opacity = 50;
                    ed.theme.image.file = "bg.png".into();
                    ed.theme.folder.style_mut(view).image = "bg.png".into();
                    set_f(&mut ed.theme, F::LlSame, 0);
                    for f in [F::LlOutline, F::LlShadow, F::LlBg, F::LlBgBorderW] {
                        set_f(&mut ed.theme, f, 1);
                    }
                    for f in [F::Gradient, F::Gloss, F::Shadow, F::IcShadow, F::LbOutline, F::LbShadow, F::LbBg, F::FoPlateGrad, F::FoPlateGloss] {
                        set_f(&mut ed.theme, f, 1);
                    }
                    for f in [F::FoGrad, F::FoShadow, F::FoShowArrow, F::FoNames, F::FoBackdrop, F::FoBackdropBlur, F::FoBackdropOff, F::FoHlFill, F::FoHlGrad, F::DkHlFill, F::DkHlGrad] {
                        set_f(&mut ed.theme, f, 1);
                    }
                    for f in [F::BorderW, F::LbBgBorderW, F::FoPlateBorderW, F::FoBorderW, F::FoHlBorderW, F::DkHlBorderW] {
                        set_f(&mut ed.theme, f, 2);
                    }
                    set_f(&mut ed.theme, F::FoNameSize, 14);
                    ed.theme.folder.style_mut(view).title_line = "line.png".into();
                    (ed.pad_each, ed.sep_each) = (true, true);
                    let apart = Link { each: true, sym: [false; 2], keep: [None; 2] };
                    (ed.slice_link, ed.out_link) = (apart, apart);
                    (ed.dock_hl_each, ed.folder_hl_each, ed.folder_slice_link) = (true, [true; 3], [apart; 3]);
                    for shape in SepShape::ALL {
                        ed.theme.sep.shape = shape;
                        ed.theme.folder.mark = theme::OpenMark::Arrow;
                        ed.theme.icon.ind_base = if shape == SepShape::ALL[0] { theme::IndBase::Dock } else { theme::IndBase::Icon };
                        for (part, ..) in ED_PARTS {
                            ed.part = part;
                            let mut v = Vec::new();
                            theme_rows(&ed, &mut v);
                            assert!(v.iter().any(|r| r.id != Id::None || !r.desc.is_empty()), "{part:?} が空");
                            let mut here = Vec::new();
                            for id in v.iter().map(|r| r.id) {
                                if let Id::F(f) = id {
                                    assert!(!here.contains(&f), "{f:?} が {part:?} に 2 回");
                                    here.push(f);
                                    if matches!(f, F::StdLabels | F::StdHighlight | F::StdIndicator | F::StdZoom) && part != Part::Theme {
                                        assert!(matches!((f, part), (F::StdLabels, Part::Label) | (F::StdHighlight, Part::Hover) | (F::StdIndicator, Part::Indicator) | (F::StdZoom, Part::Icon)));
                                        continue;
                                    }
                                    let old = *found.entry(f as usize).or_insert(part);
                                    assert_eq!(old, part, "{f:?} が 2 つのページにある");
                                }
                            }
                        }
                    }
                }
            }
        }
        // フォントによって出る「太さ（数値）」だけは、フォントの一覧が無いテストでは出ないことがある
        let skip = [F::LbWeight, F::LlWeight, F::FoTitleWeight, F::FoNameWeight].map(|f| f as usize);
        let missing: Vec<usize> = (0..=F::FoLineY as usize).filter(|i| !found.contains_key(i) && !skip.contains(i)).collect();
        assert!(missing.is_empty(), "どのページにも無い項目（F の番号）: {missing:?}");
    }

    #[test]
    fn new_theme_names_do_not_collide() {
        let used = vec!["新しいテーマ".to_string(), "新しいテーマ 2".to_string(), "Glass".to_string()];
        assert_eq!(unique_name("新しいテーマ", &used), "新しいテーマ 3");
        assert_eq!(unique_name("glass", &used), "glass 2");
        assert_eq!(unique_name("別のテーマ", &used), "別のテーマ");
    }
}

