//! ドックの幾何計算（Win32 を呼ばない純粋な計算）。
//!
//! 座標は「辺座標」(u, v) で扱う。
//! - u: 辺に沿った位置（スクリーン座標の x または y）
//! - v: モニターの端から内側への距離（0 = 端）
//!
//! 背景（バー）は v ∈ [offset, offset + 厚さ] に置く。端からのオフセットは、
//! 「端から背景の外側まで」の距離そのもので、影やラベル用の隠れた余白は含めない。

use crate::config::{IconAdjust, Side, ZoomStyle};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct RectF {
    pub l: f32,
    pub t: f32,
    pub r: f32,
    pub b: f32,
}

/// アイコンの絵の中の長さ（フォルダのアイコンの縁取り、影のぼかし）を、画像の px に直す。`v` は通常の大きさで描いたときの
/// px（96DPI 基準）、`s` は表示倍率、`img` は画像の幅、`icon` は通常のアイコンサイズ（画面の px）。
pub fn icon_art_px(v: i32, s: f32, img: f32, icon: f32) -> f32 {
    v as f32 * s * img / icon.max(1.0)
}

impl RectF {
    pub fn new(l: f32, t: f32, r: f32, b: f32) -> Self {
        RectF { l, t, r, b }
    }
    pub fn w(&self) -> f32 {
        self.r - self.l
    }
    pub fn h(&self) -> f32 {
        self.b - self.t
    }
    pub fn is_empty(&self) -> bool {
        self.r <= self.l || self.b <= self.t
    }
    pub fn contains(&self, x: f32, y: f32) -> bool {
        x >= self.l && x < self.r && y >= self.t && y < self.b
    }
    pub fn union(&self, o: &RectF) -> RectF {
        if self.is_empty() {
            return *o;
        }
        if o.is_empty() {
            return *self;
        }
        RectF::new(self.l.min(o.l), self.t.min(o.t), self.r.max(o.r), self.b.max(o.b))
    }
    pub fn intersect(&self, o: &RectF) -> RectF {
        RectF::new(self.l.max(o.l), self.t.max(o.t), self.r.min(o.r), self.b.min(o.b))
    }
    /// アイテムごとのアイコンの調整を当てた矩形。`k` はアイコンサイズの 1 px が何 px か。
    pub fn adjusted(&self, a: &IconAdjust, k: f32) -> RectF {
        if a.is_default() {
            return *self;
        }
        let r = self.inflate(-a.margin as f32 * k);
        let f = a.scale as f32 / 100.0;
        let (cx, cy) = ((r.l + r.r) / 2.0 + a.dx as f32 * k, (r.t + r.b) / 2.0 + a.dy as f32 * k);
        let (hw, hh) = ((r.w() * f / 2.0).max(1.0), (r.h() * f / 2.0).max(1.0));
        RectF::new(cx - hw, cy - hh, cx + hw, cy + hh)
    }

    pub fn inflate(&self, d: f32) -> RectF {
        RectF::new(self.l - d, self.t - d, self.r + d, self.b + d)
    }
    pub fn offset(&self, dx: f32, dy: f32) -> RectF {
        RectF::new(self.l + dx, self.t + dy, self.r + dx, self.b + dy)
    }
    /// `outer` の内側に収まるように平行移動する（大きすぎる場合は左上を合わせる）。
    pub fn keep_inside(&self, outer: &RectF) -> RectF {
        let mut dx = 0.0;
        let mut dy = 0.0;
        if self.r > outer.r {
            dx = outer.r - self.r;
        }
        if self.l + dx < outer.l {
            dx = outer.l - self.l;
        }
        if self.b > outer.b {
            dy = outer.b - self.b;
        }
        if self.t + dy < outer.t {
            dy = outer.t - self.t;
        }
        self.offset(dx, dy)
    }
}

/// 物理ピクセルに換算済みの配置パラメーター。
#[derive(Clone, Copy, Debug)]
pub struct Geometry {
    pub side: Side,
    /// オフセットの基準になる矩形（モニター全体または作業領域）
    pub base: RectF,
    pub icon: f32,
    pub zoom: f32,
    /// ズームが及ぶ範囲（アイコン何個分か）
    pub zoom_width: f32,
    /// 拡大の形（バブル／水平／フラット）
    pub zoom_style: ZoomStyle,
    pub spacing: f32,
    /// 区切りが辺に沿って占める幅（前後の余白を含む）
    pub sep_w: f32,
    /// アイコンと背景の縁側の間隔
    pub pad_edge: f32,
    /// アイコンと背景の内側の間隔（負で背景がアイコンより薄くなる）
    pub pad_inner: f32,
    /// 両端の余白
    pub pad_ends: f32,
    /// 背景位置のオフセット（正で背景がアイコンに対して縁側へ下がる）
    pub bg_offset: f32,
    pub offset: f32,
    /// 0..1
    pub centering: f32,
}

/// アイテムの種類。
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// 区切り
    Sep,
    /// アイコン。値は、辺に沿った幅がアイコンの大きさの何倍か（切り取って細くしたアイコンは 1 より小さい）
    Icon(f32),
}

impl Kind {
    pub const FULL: Kind = Kind::Icon(1.0);
    /// 幅の割合の最小（細すぎて押せなくならないように）
    const MIN: f32 = 0.2;

    /// 絵の幅と高さから、辺に沿った幅を絵に合わせたアイコン。辺に沿って長い絵は、アイコンの大きさのまま。
    pub fn icon((w, h): (f32, f32), horizontal: bool) -> Kind {
        let (along, across) = if horizontal { (w, h) } else { (h, w) };
        Kind::Icon((along / across.max(0.001)).clamp(Self::MIN, 1.0))
    }

    pub fn is_sep(&self) -> bool {
        *self == Kind::Sep
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Slot {
    pub u0: f32,
    /// アイコンの大きさ（正方形の一辺）。区切りでは len と同じ
    pub size: f32,
    /// 辺に沿って占める幅
    pub len: f32,
    /// 区切り（厚みはバーに合わせる）
    pub sep: bool,
}

impl Slot {
    pub fn u1(&self) -> f32 {
        self.u0 + self.len
    }
    pub fn center(&self) -> f32 {
        self.u0 + self.len / 2.0
    }
    /// アイコンの画像（正方形）を描く範囲。幅を詰めたアイコンでは、画像の余白が隣に重なる。
    pub fn image_u(&self) -> (f32, f32) {
        (self.center() - self.size / 2.0, self.center() + self.size / 2.0)
    }
}

#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub slots: Vec<Slot>,
    pub bar_u0: f32,
    pub bar_u1: f32,
    pub bar_v0: f32,
    pub bar_v1: f32,
    /// アイコンの端側の v（アイコンはここから内側へ伸びる）
    pub icon_v0: f32,
}

impl Layout {
    /// ドック内容のいちばん内側の v。
    pub fn far_v(&self) -> f32 {
        self.slots.iter().filter(|s| !s.sep).map(|s| self.icon_v0 + s.size).fold(self.bar_v1, f32::max)
    }
    /// ドック内容のいちばん縁側の v。
    pub fn near_v(&self) -> f32 {
        self.bar_v0.min(self.icon_v0)
    }
    /// u の位置にあるアイコン（間隔の半分まで含める）。
    pub fn slot_at(&self, u: f32, spacing: f32) -> Option<usize> {
        let h = spacing / 2.0;
        self.slots.iter().position(|s| u >= s.u0 - h && u < s.u1() + h)
    }
    /// 中心が u より前にあるアイコンの数（`skip` は数えない）。挿入位置の計算に使う。
    pub fn insert_index(&self, u: f32, skip: Option<usize>) -> usize {
        self.slots
            .iter()
            .enumerate()
            .filter(|(i, s)| Some(*i) != skip && s.center() < u)
            .count()
    }
}

impl Geometry {
    fn along(&self) -> (f32, f32) {
        if self.side.horizontal() {
            (self.base.l, self.base.r)
        } else {
            (self.base.t, self.base.b)
        }
    }

    pub fn thickness(&self) -> f32 {
        (self.pad_edge + self.icon + self.pad_inner).max(1.0)
    }

    fn item_size(&self, kind: Kind) -> f32 {
        match kind {
            Kind::Sep => self.sep_w,
            Kind::Icon(k) => self.icon * k,
        }
    }

    /// 隣り合う 2 つのアイテムの間隔。区切りの前後は区切り自身の余白で空けるので 0。
    fn gap(&self, a: Kind, b: Kind) -> f32 {
        if a.is_sep() || b.is_sep() {
            0.0
        } else {
            self.spacing
        }
    }

    /// アイテムの相対位置（先頭のアイテムの始点 = 0）と、全体の長さ。
    fn arrange(&self, kinds: &[Kind], sizes: &[f32]) -> (Vec<f32>, f32) {
        let mut rel = Vec::with_capacity(kinds.len());
        let mut u = 0.0;
        for i in 0..kinds.len() {
            if i > 0 {
                u += self.gap(kinds[i - 1], kinds[i]);
            }
            rel.push(u);
            u += sizes[i];
        }
        (rel, if kinds.is_empty() { self.icon } else { u })
    }

    fn base_sizes(&self, kinds: &[Kind]) -> Vec<f32> {
        kinds.iter().map(|k| self.item_size(*k)).collect()
    }

    pub fn base_len(&self, kinds: &[Kind]) -> f32 {
        self.arrange(kinds, &self.base_sizes(kinds)).1 + self.pad_ends * 2.0
    }

    /// ズームしていないときの背景の始点（u）。
    pub fn base_start(&self, kinds: &[Kind]) -> f32 {
        let (a0, a1) = self.along();
        let len = a1 - a0;
        let total = self.base_len(kinds);
        let center = a0 + len * self.centering;
        let s = if total <= len { (center - total / 2.0).clamp(a0, a1 - total) } else { a0 + (len - total) / 2.0 };
        s.round()
    }

    pub fn base_center(&self, kinds: &[Kind], i: usize) -> f32 {
        let sizes = self.base_sizes(kinds);
        let (rel, _) = self.arrange(kinds, &sizes);
        self.base_start(kinds) + self.pad_ends + rel[i] + sizes[i] / 2.0
    }

    /// 拡大の形。(最大のまま保つ距離, 拡大が及ぶ距離)。距離はアイコンだけを並べた長さ（間隔と区切りを除く）。
    /// - バブル: 余弦曲線で滑らかに減衰する
    /// - 水平: 範囲の内側 4 割は最大のまま、外側だけ減衰する
    /// - フラット: カーソルの下のアイコンだけ（範囲はアイコン 1 個分）
    fn zoom_shape(&self) -> (f32, f32) {
        let r = (self.zoom_width * self.icon / 2.0).max(1.0);
        match self.zoom_style {
            ZoomStyle::Bubble => (0.0, r),
            ZoomStyle::Plateau => (r * 0.4, r),
            ZoomStyle::Flat => (0.0, self.icon.max(1.0)),
        }
    }

    /// カーソルからの距離 d に対する拡大率（0..1）。`zoom_area` はこれを積分したもの。
    #[cfg(test)]
    fn zoom_factor(&self, d: f32) -> f32 {
        let (flat, r) = self.zoom_shape();
        let t = ((d - flat) / (r - flat).max(0.001)).clamp(0.0, 1.0);
        (1.0 + (std::f32::consts::PI * t).cos()) / 2.0
    }

    /// 拡大率を 0 から x まで積分した値（x の符号付き。奇関数）。
    fn zoom_area(&self, x: f32) -> f32 {
        let (flat, r) = self.zoom_shape();
        let d = x.abs();
        let w = (r - flat).max(0.001);
        let t = ((d - flat) / w).clamp(0.0, 1.0);
        // 余弦曲線 (1 + cos πt) / 2 の 0..t の積分は (t + sin(πt)/π) / 2
        let a = d.min(flat) + w * (t + (std::f32::consts::PI * t).sin() / std::f32::consts::PI) / 2.0;
        a.copysign(x)
    }

    /// レイアウトを計算する。`kinds[i]` は i 番目のアイテムの種類。
    /// `focus`: カーソルの u（None ならズームなし）、`zoom_t`: ズームの進み具合（0..1）。
    /// 区切りは拡大しない（前後のアイコンだけが拡大する）。
    ///
    /// 拡大は、アイコンだけを隙間なく並べた長さ（アイコン空間）の上で拡大率を積分して決める。
    /// 各アイコンの伸びは、その範囲の積分。伸びの合計は拡大の範囲が両端にかからない限り一定なので、
    /// カーソルを動かしても背景の長さが変わらず、カーソルの下の点も動かない（両端が止まって見える）。
    pub fn compute(&self, kinds: &[Kind], focus: Option<f32>, zoom_t: f32) -> Layout {
        let n = kinds.len();
        let start = self.base_start(kinds);
        let base = self.base_sizes(kinds);
        let (base_rel, _) = self.arrange(kinds, &base);
        let mut sizes = base.clone();
        let first = start + self.pad_ends;
        let mut origin = first;
        let zooming = focus.is_some() && zoom_t > 0.0 && self.zoom > self.icon && n > 0;
        if let (true, Some(fu)) = (zooming, focus) {
            // カーソルの、アイコン空間での位置
            let x = fu - first;
            let fs: f32 = (0..n).filter(|i| !kinds[*i].is_sep()).map(|i| (x - base_rel[i]).clamp(0.0, base[i])).sum();
            // カーソルの真下のアイコンがちょうど拡大後の大きさになるように、伸びの強さをそろえる
            let center = 2.0 * self.zoom_area(self.icon / 2.0);
            let k = (self.zoom - self.icon) / center.max(0.001) * zoom_t;
            let mut s0 = 0.0;
            for i in (0..n).filter(|i| !kinds[*i].is_sep()) {
                let s1 = s0 + base[i];
                sizes[i] = base[i] + k * (self.zoom_area(s1 - fs) - self.zoom_area(s0 - fs));
                s0 = s1;
            }
            // カーソルの下の点が動かないように全体をずらす（その点より前の伸びの分だけ前へ）
            origin = first - k * self.zoom_area(fs);
        }
        let (rel, total) = self.arrange(kinds, &sizes);
        if zooming {
            let (a0, a1) = self.along();
            if total + self.pad_ends * 2.0 <= a1 - a0 {
                origin = origin.clamp(a0 + self.pad_ends, a1 - self.pad_ends - total);
            }
        }

        let slots: Vec<Slot> = (0..n)
            .map(|i| {
                let ratio = if let Kind::Icon(k) = kinds[i] { k } else { 1.0 };
                Slot { u0: origin + rel[i], size: sizes[i] / ratio, len: sizes[i], sep: kinds[i].is_sep() }
            })
            .collect();
        Layout {
            slots,
            bar_u0: origin - self.pad_ends,
            bar_u1: origin + total + self.pad_ends,
            bar_v0: self.offset,
            bar_v1: self.offset + self.thickness(),
            icon_v0: self.offset + self.pad_edge + self.bg_offset,
        }
    }

    /// 辺座標の箱をスクリーン座標の矩形にする。
    pub fn to_screen(self, u0: f32, u1: f32, v0: f32, v1: f32) -> RectF {
        let m = &self.base;
        match self.side {
            Side::Bottom => RectF::new(u0, m.b - v1, u1, m.b - v0),
            Side::Top => RectF::new(u0, m.t + v0, u1, m.t + v1),
            Side::Left => RectF::new(m.l + v0, u0, m.l + v1, u1),
            Side::Right => RectF::new(m.r - v1, u0, m.r - v0, u1),
        }
    }

    /// スクリーン座標（ピクセルの中心）を辺座標にする。
    pub fn to_uv(self, x: f32, y: f32) -> (f32, f32) {
        let m = &self.base;
        let (x, y) = (x + 0.5, y + 0.5);
        match self.side {
            Side::Bottom => (x, m.b - y),
            Side::Top => (x, y - m.t),
            Side::Left => (y, x - m.l),
            Side::Right => (y, m.r - x),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// アイコンの絵の中の長さは、通常の大きさで描くと、ほかの px の項目と同じ「値 × 表示倍率」になる。
    #[test]
    fn icon_art_uses_the_same_px() {
        for s in [1.0, 1.25, 2.0] {
            for img in [124.0, 256.0] {
                let icon = 62.0 * s;
                assert!((icon_art_px(4, s, img, icon) * icon / img - 4.0 * s).abs() < 1e-3);
            }
        }
    }

    #[test]
    fn zoom_styles() {
        let mut g = geo(Side::Bottom);
        // 距離はアイコンだけを並べた長さで測る
        let c = g.icon;
        g.zoom_style = ZoomStyle::Bubble;
        assert!((g.zoom_factor(0.0) - 1.0).abs() < 1e-4);
        assert!(g.zoom_factor(c * 0.5) < 1.0 && g.zoom_factor(c * 0.5) > 0.5);
        g.zoom_style = ZoomStyle::Plateau;
        assert!((g.zoom_factor(c * 0.5) - 1.0).abs() < 1e-4);
        assert!(g.zoom_factor(c * 1.5) > 0.0 && g.zoom_factor(c * 1.5) < 1.0);
        g.zoom_style = ZoomStyle::Flat;
        assert_eq!(g.zoom_factor(c), 0.0);
        assert!(g.zoom_factor(c * 0.25) > 0.8);
    }

    fn k(n: usize) -> Vec<Kind> {
        vec![Kind::FULL; n]
    }

    /// 区切りかどうかの並び
    fn ks(seps: &[bool]) -> Vec<Kind> {
        seps.iter().map(|s| if *s { Kind::Sep } else { Kind::FULL }).collect()
    }

    #[test]
    fn narrow_icons_close_the_gap() {
        assert_eq!(Kind::icon((50.0, 100.0), true), Kind::Icon(0.5));
        assert_eq!(Kind::icon((50.0, 100.0), false), Kind::FULL, "左右のドックでは、縦長は辺に沿って長い");
        assert_eq!(Kind::icon((100.0, 50.0), false), Kind::Icon(0.5));
        assert_eq!(Kind::icon((1.0, 100.0), true), Kind::Icon(Kind::MIN));
        let g = geo(Side::Bottom);
        let kinds = [Kind::FULL, Kind::Icon(0.75), Kind::FULL, Kind::Sep];
        let l = g.compute(&kinds, None, 0.0);
        // 絵の大きさは変わらず、幅だけが詰まる。両隣との間隔はほかと同じ
        assert_eq!((l.slots[1].size, l.slots[1].len), (48.0, 36.0));
        assert_eq!(l.slots[1].u0 - l.slots[0].u1(), 6.0);
        assert_eq!(l.slots[2].u0 - l.slots[1].u1(), 6.0);
        let (a, b) = l.slots[1].image_u();
        assert_eq!((b - a, (a + b) / 2.0), (48.0, l.slots[1].center()));
        assert_eq!(l.slots[0].image_u(), (l.slots[0].u0, l.slots[0].u1()));
        assert_eq!(l.bar_u1 - l.bar_u0, g.base_len(&kinds));
    }

    /// 細いアイコンがあっても、カーソルを動かす間、背景の両端は止まり、配置は飛ばない。
    #[test]
    fn narrow_icons_keep_the_zoom_steady() {
        let mut kinds = k(12);
        kinds[5] = Kind::Icon(0.6);
        kinds[7] = Kind::Icon(0.3);
        kinds[3] = Kind::Sep;
        for style in [ZoomStyle::Bubble, ZoomStyle::Plateau, ZoomStyle::Flat] {
            let mut g = geo(Side::Bottom);
            g.zoom_style = style;
            let (a, b) = (g.base_center(&kinds, 5), g.base_center(&kinds, 7));
            let first = g.compute(&kinds, Some(a), 1.0);
            let mut prev = first.clone();
            let mut u = a;
            while u <= b {
                let l = g.compute(&kinds, Some(u), 1.0);
                assert!((l.bar_u0 - first.bar_u0).abs() < 0.01 && (l.bar_u1 - first.bar_u1).abs() < 0.01, "{style:?} u={u}");
                for (p, q) in prev.slots.iter().zip(&l.slots) {
                    assert!((p.u0 - q.u0).abs() < 2.0, "{style:?} jump at u={u}");
                }
                prev = l;
                u += 0.25;
            }
            // カーソルの下の細いアイコンも、ほかとほぼ同じ大きさまで拡大する（伸びの差は 25% まで）
            let c = g.compute(&kinds, Some(a), 1.0);
            assert_eq!(c.slot_at(a, g.spacing), Some(5));
            assert!(c.slots[5].size >= g.zoom - 0.01 && c.slots[5].size <= g.zoom + (g.zoom - g.icon) * 0.25, "{style:?} {}", c.slots[5].size);
        }
    }

    fn geo(side: Side) -> Geometry {
        Geometry {
            side,
            base: RectF::new(0.0, 0.0, 1920.0, 1080.0),
            icon: 48.0,
            zoom: 96.0,
            zoom_width: 4.0,
            zoom_style: ZoomStyle::Bubble,
            spacing: 6.0,
            sep_w: 14.0,
            pad_edge: 6.0,
            pad_inner: 6.0,
            pad_ends: 6.0,
            bg_offset: 0.0,
            offset: 10.0,
            centering: 0.5,
        }
    }

    #[test]
    fn base_layout_is_centered() {
        let g = geo(Side::Bottom);
        let l = g.compute(&k(5), None, 0.0);
        let mid = (l.bar_u0 + l.bar_u1) / 2.0;
        assert!((mid - 960.0).abs() <= 1.0);
        assert_eq!(l.bar_v0, 10.0);
        assert_eq!(l.bar_v1, 10.0 + 48.0 + 12.0);
    }

    #[test]
    fn zero_zoom_equals_base() {
        let g = geo(Side::Bottom);
        let a = g.compute(&k(5), None, 0.0);
        let b = g.compute(&k(5), Some(960.0), 0.0);
        assert_eq!(a.slots, b.slots);
    }

    #[test]
    fn hovered_icon_is_largest() {
        let g = geo(Side::Bottom);
        let c = g.base_center(&k(5), 2);
        let l = g.compute(&k(5), Some(c), 1.0);
        assert!((l.slots[2].size - 96.0).abs() < 0.01);
        assert!(l.slots[0].size < l.slots[1].size);
        // カーソルはズーム後も同じアイコンの上にある
        assert_eq!(l.slot_at(c, g.spacing), Some(2));
    }

    #[test]
    fn layout_is_continuous_across_cells() {
        let g = geo(Side::Bottom);
        let n = 6;
        let mut prev: Option<Layout> = None;
        let start = g.base_start(&k(n));
        let mut u = start;
        while u < start + g.base_len(&k(n)) {
            let l = g.compute(&k(n), Some(u), 1.0);
            if let Some(p) = &prev {
                for (a, b) in p.slots.iter().zip(&l.slots) {
                    assert!((a.u0 - b.u0).abs() < 2.0, "jump at u={u}: {} -> {}", a.u0, b.u0);
                }
            }
            prev = Some(l);
            u += 0.25;
        }
    }

    #[test]
    fn bar_edges_stay_still_while_the_cursor_moves() {
        // 拡大の範囲が両端にかからない間は、背景の両端も長さも動かない（RocketDock と同じ）
        let kinds = ks(&[false, false, false, true, false, false, false, false, false, true, false, false]);
        for style in [ZoomStyle::Bubble, ZoomStyle::Plateau, ZoomStyle::Flat] {
            let mut g = geo(Side::Bottom);
            g.zoom_style = style;
            let (a, b) = (g.base_center(&kinds, 4), g.base_center(&kinds, 7));
            let first = g.compute(&kinds, Some(a), 1.0);
            let mut u = a;
            while u <= b {
                let l = g.compute(&kinds, Some(u), 1.0);
                assert!((l.bar_u0 - first.bar_u0).abs() < 0.01, "{style:?} u={u}: {} -> {}", first.bar_u0, l.bar_u0);
                assert!((l.bar_u1 - first.bar_u1).abs() < 0.01, "{style:?} u={u}: {} -> {}", first.bar_u1, l.bar_u1);
                // カーソルの下の点は動かない（拡大前と同じアイテムの上にある）
                let k = l.slots.iter().position(|s| u >= s.u0 && u < s.u1() + g.spacing).unwrap();
                assert!(k == 4 || k == 5 || k == 6 || k == 7, "u={u} k={k}");
                u += 0.25;
            }
            // 拡大しても伸びるのは、ふだんの両端より外側
            let base = g.compute(&kinds, None, 0.0);
            assert!(first.bar_u0 < base.bar_u0 && first.bar_u1 > base.bar_u1);
        }
    }

    #[test]
    fn tray_background_is_thinner_than_icons() {
        let mut g = geo(Side::Bottom);
        g.pad_edge = 4.0;
        g.pad_inner = -30.0;
        g.bg_offset = 2.0;
        let l = g.compute(&k(3), None, 0.0);
        assert_eq!(l.bar_v0, 10.0);
        assert_eq!(l.bar_v1, 10.0 + 4.0 + 48.0 - 30.0);
        assert_eq!(l.icon_v0, 10.0 + 4.0 + 2.0);
        assert_eq!(l.far_v(), 16.0 + 48.0);
    }

    #[test]
    fn centering_clamps_to_screen() {
        let mut g = geo(Side::Bottom);
        g.centering = 0.0;
        assert_eq!(g.base_start(&k(5)), 0.0);
        g.centering = 1.0;
        assert_eq!(g.base_start(&k(5)) + g.base_len(&k(5)), 1920.0);
    }

    #[test]
    fn screen_mapping_per_side() {
        let g = geo(Side::Bottom);
        let r = g.to_screen(100.0, 148.0, 10.0, 70.0);
        assert_eq!(r, RectF::new(100.0, 1010.0, 148.0, 1070.0));
        let g = geo(Side::Right);
        let r = g.to_screen(100.0, 148.0, 10.0, 70.0);
        assert_eq!(r, RectF::new(1850.0, 100.0, 1910.0, 148.0));
        let (u, v) = g.to_uv(1919.0, 120.0);
        assert_eq!((u, v), (120.5, 0.5));
    }
    #[test]
    fn separator_keeps_width_and_own_margin() {
        let g = geo(Side::Bottom);
        let kinds = ks(&[false, false, true, false]);
        let l = g.compute(&kinds, None, 0.0);
        // アイコン同士は間隔 6、区切りの前後は間隔なし（区切りの幅 14 に余白を含む）
        assert_eq!(l.slots[1].u0 - l.slots[0].u1(), 6.0);
        assert_eq!(l.slots[2].u0, l.slots[1].u1());
        assert_eq!(l.slots[3].u0, l.slots[2].u1());
        assert_eq!(l.bar_u1 - l.bar_u0, g.base_len(&kinds));
        // カーソルが隣のアイコンにあっても区切りは拡大しない
        let c = g.base_center(&kinds, 1);
        let z = g.compute(&kinds, Some(c), 1.0);
        assert_eq!(z.slots[2].size, 14.0);
        assert!(z.slots[1].size > 90.0);
        assert_eq!(z.slot_at(c, g.spacing), Some(1));
    }

    #[test]
    fn layout_with_separators_is_continuous() {
        let g = geo(Side::Bottom);
        let kinds = ks(&[false, true, false, false, true, true, false]);
        let start = g.base_start(&kinds);
        let mut prev: Option<Layout> = None;
        let mut u = start;
        while u < start + g.base_len(&kinds) {
            let l = g.compute(&kinds, Some(u), 1.0);
            if let Some(p) = &prev {
                for (a, b) in p.slots.iter().zip(&l.slots) {
                    assert!((a.u0 - b.u0).abs() < 2.0, "jump at u={u}: {} -> {}", a.u0, b.u0);
                }
            }
            prev = Some(l);
            u += 0.25;
        }
    }
}
