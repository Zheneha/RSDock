//! 設定ウィンドウとテーマエディタ：描画

#[allow(unused_imports)]
use super::*;

// ---------------------------------------------------------------------------
// 描画

pub(super) const ORANGE: u32 = 0xFF8C00;
pub(super) const CYAN: u32 = 0x00B7EB;
pub(super) const BLUE: u32 = 0x3A8DFF;
pub(super) const MAGENTA: u32 = 0xE0359B;

/// 「情報」ページの中身の高さ（アイコン 128 + 20、名前 40、バージョン 26 + 16、リンク 28）
const ABOUT_H: f32 = 258.0;
/// 「情報」ページの下の端に出す著作権の表記の高さ（下の余白を含む）
const COPYRIGHT_H: f32 = 40.0;

impl S {
    pub(super) fn st(&self, hit: Hit, disabled: bool) -> St {
        let st = self.ptr.st(hit);
        // ほかの部品を押している間は、ホバーの見た目を出さない
        St { hover: st.hover && self.ptr.press.is_none_or(|p| p == hit), disabled, ..st }
    }

    /// 左のナビの幅。
    pub(super) fn nav_w(&self) -> f32 {
        if self.win == Win::Editor { ED_NAV_W } else { NAV_W }
    }

    /// 項目を並べる範囲（左右）。広いウィンドウでは中央に置く。
    pub(super) fn column(&self, w: f32) -> (f32, f32) {
        let (a, b) = (self.nav_w() + 16.0, w - 28.0);
        let cw = (b - a).clamp(200.0, CONTENT_MAX);
        let l = (a + ((b - a) - cw) / 2.0).max(a).round();
        (l, l + cw)
    }

    /// スクロールしない上部（テーマエディタの帯とプレビュー欄）の高さ。
    /// プレビューの中身では変えず、ウィンドウの高さだけで決める。
    pub(super) fn top(&self) -> f32 {
        if self.win != Win::Editor {
            return 0.0;
        }
        let h = self.client().1 as f32 / self.scale;
        ED_BAR_H + (h * 0.42).clamp(200.0, 560.0).round()
    }

    /// テーマエディタの上部の帯: テーマの選択、新規作成・複製、元に戻す・保存。
    pub(super) fn draw_bar(&mut self, w: f32) {
        let p = self.pal;
        let (l, r) = (self.nav_w() + 16.0, w - 16.0);
        self.g.fill(&RectF::new(self.nav_w(), 0.0, w, ED_BAR_H), 0.0, p.bg);
        let (t, b) = (12.0, 44.0);
        let names = self.themes.clone();
        let sel = names.iter().position(|n| *n == self.ed.theme.name).map(|i| i as i32).unwrap_or(-1);
        let text = self.ed.theme.name.clone();
        let cr = RectF::new(l, t, l + 220.0, b);
        let hit = Hit::Top(Id::EdThemes, 0);
        let st = self.st(hit, false);
        ui::combo(&mut self.g, &p, &cr, &text, st);
        self.placed.push(Placed { hit, r: cr, kind: Pk::Combo(names, sel) });

        let dirty = self.ed.dirty();
        // (番号, 文字, アクセント, 有効)
        let left = [(3u8, "新規作成...", false, true), (4, "複製...", false, true)];
        let right = [(0u8, "保存", true, dirty), (2, "名前を付けて保存...", false, true), (1, "元に戻す", false, dirty)];
        // 右（保存側）を先に置き、左のボタンは入りきるものだけ置く
        let mut x = r;
        for (k, text, accent, on) in right {
            let bw = ui::button_width(&mut self.g, text);
            self.bar_button(k, text, accent, on, RectF::new(x - bw, t, x, b));
            x -= bw + 8.0;
        }
        let x_right = x;
        let mut x = cr.r + 8.0;
        for (k, text, accent, on) in left {
            let bw = ui::button_width(&mut self.g, text);
            if x + bw > x_right {
                break;
            }
            self.bar_button(k, text, accent, on, RectF::new(x, t, x + bw, b));
            x += bw + 8.0;
        }
        let (x_left, x) = (x, x_right);
        if dirty && x - x_left > 100.0 {
            self.g.text("保存していない変更があります", &RectF::new(x_left, t, x - 4.0, b), 12.0, false, p.text2, Align::Right);
        }
    }

    pub(super) fn bar_button(&mut self, k: u8, text: &str, accent: bool, on: bool, r: RectF) {
        let p = self.pal;
        let hit = Hit::Top(Id::EdActions, k);
        let st = self.st(hit, !on);
        ui::button(&mut self.g, &p, &r, text, accent, st);
        if on {
            self.placed.push(Placed { hit, r, kind: Pk::Plain });
        }
    }

    /// スクロールバーの溝（上端、高さ）。
    pub(super) fn track(&self, h: f32) -> (f32, f32) {
        let t = self.top() + 4.0;
        (t, (h - t - 4.0).max(1.0))
    }

    /// テーマエディタのプレビュー欄（ドックの見本）を描く。
    pub(super) fn draw_stage(&mut self, w: f32) {
        let p = self.pal;
        let top = self.top();
        self.g.fill(&RectF::new(self.nav_w(), ED_BAR_H, w, top), 0.0, p.bg);
        let stage = RectF::new(self.nav_w() + 16.0, ED_BAR_H, w - 16.0, top - 8.0);
        // 壁紙の代わりの、中くらいの暗さの面（明るいテーマも暗いテーマも見えるように）
        self.g.fill(&stage, 8.0, p.card_border);
        let inner = RectF::new(stage.l + 1.0, stage.t + 1.0, stage.r - 1.0, stage.b - 1.0);
        self.g.fill(&inner, 7.0, 0x4A5263);
        self.draw_backdrop(&inner);
        self.draw_sample(&stage);
        self.g.text("プレビュー", &RectF::new(stage.l + 12.0, stage.t + 6.0, stage.r, stage.t + 26.0), 12.0, false, 0xE6E9EF, Align::Left);
        // 「フォルダ」のページの、右上のチェックボックス（右から順に置く）。見本の見せ方だけで、テーマにも本体の設定にも保存しない
        let mut checks = Vec::new();
        if self.ed.part.folder() {
            checks.push((self.ed.folder_title, Id::EdFolderTitle, "フォルダ名を表示"));
            // 後ろをぼかすパネルだけ、「透明効果」がオンの PC とオフの PC の見え方を切り替えられる
            let fo = self.ed.theme.folder.style(ed_view());
            if ed_view() == FolderView::Grid && fo.backdrop && fo.backdrop_blur {
                checks.push((self.ed.preview_trans, Id::EdPreviewTrans, "透明効果"));
            }
        }
        let mut right = stage.r - 12.0;
        for (on, id, label) in checks {
            let hit = Hit::Top(id, 0);
            let st = self.st(hit, false);
            let tw = self.g.measure(label, 12.0, false);
            let bx = RectF::new(right - tw - 8.0 - 16.0, stage.t + 8.0, right - tw - 8.0, stage.t + 24.0);
            // プレビュー欄は配色によらず暗い面なので、枠と文字は明るい色にする
            let mut sp = p;
            sp.strong = 0xE6E9EF;
            sp.subtle_hover = 0x5A6273;
            ui::checkbox(&mut self.g, &sp, &bx, on, st);
            self.g.text(label, &RectF::new(bx.r + 8.0, bx.t - 2.0, stage.r, bx.b + 2.0), 12.0, false, 0xE6E9EF, Align::Left);
            let hr = RectF::new(bx.l - 6.0, bx.t - 6.0, right + 6.0, bx.b + 6.0);
            self.placed.push(Placed { hit, r: hr, kind: Pk::Toggle(on) });
            right = bx.l - 20.0;
        }
    }

    /// パネルの形式で「画面全体に背景を出す」がオンのとき、プレビュー欄に壁紙の代わりの模様を描き、
    /// その上に画面全体の背景（色と不透明度。「後ろをぼかす」なら模様をぼかして）を重ねる。
    pub(super) fn draw_backdrop(&mut self, inner: &RectF) {
        if !self.ed.part.folder() || ed_view() != FolderView::Grid {
            return;
        }
        let fo = self.ed.theme.folder.style(FolderView::Grid);
        if !fo.backdrop {
            return;
        }
        // 「透明効果」がオフの見え方では、実際の画面と同じく、ぼかさずに見せる
        let blur = fo.backdrop_blur && self.ed.preview_trans;
        let (rgb, a) = (fo.backdrop_color, fo.backdrop_opacity(blur) as f32 / 100.0);
        let sc = self.scale;
        let (w, h) = ((inner.w() * sc).round().max(1.0) as u32, (inner.h() * sc).round().max(1.0) as u32);
        let key = (self.g.generation, w, h, blur);
        if self.ed.wall.as_ref().map(|(k, _)| *k != key).unwrap_or(true) {
            let img = wallpaper(w, h, sc, if blur { (24.0 * sc).round() as usize } else { 0 }, 7.0 * sc);
            self.ed.wall = self.g.bitmap(&img).map(|b| (key, b));
        }
        if let Some((_, b)) = self.ed.wall.as_ref() {
            self.g.draw_bitmap(b, inner, false);
        }
        self.g.fill_a(inner, 7.0, rgb, a);
    }

    /// 見本を、基準の点がプレビュー欄の決まった位置（中央）に来るように描く。
    pub(super) fn draw_sample(&mut self, stage: &RectF) {
        let gen = self.g.generation;
        if self.ed.sample_bmp.as_ref().map(|(g, _)| *g != gen).unwrap_or(true) {
            self.ed.sample_bmp = self.ed.sample.as_ref().and_then(|sm| self.g.bitmap(&sm.img)).map(|b| (gen, b));
        }
        if let (Some(sm), Some((_, bmp))) = (self.ed.sample.as_ref(), self.ed.sample_bmp.as_ref()) {
            let sc = self.scale;
            let (iw, ih) = (sm.img.w as f32 / sc, sm.img.h as f32 / sc);
            let (ax, ay, bias) = (sm.anchor.0 / sc, sm.anchor.1 / sc, sm.bias / sc);
            // ドックと同じ大きさ（物理 px）で描き、入りきらないときだけ縮める
            let (hw, hh) = (stage.w() / 2.0 - 8.0, stage.h() / 2.0 - 6.0);
            let k = (hw / ax.max(iw - ax).max(1.0)).min(hh / (ay - bias).max(1.0)).min(hh / (ih - sm.pad / sc - ay + bias).max(1.0)).min(1.0);
            // 物理 px にそろえて、にじまないようにする
            let snap = |v: f32| (v * sc).round() / sc;
            let x = snap((stage.l + stage.r) / 2.0 - ax * k);
            let y = snap((stage.t + stage.b) / 2.0 + (bias - ay) * k);
            self.g.clip(&RectF::new(stage.l + 1.0, stage.t + 1.0, stage.r - 1.0, stage.b - 1.0));
            self.g.draw_bitmap(bmp, &RectF::new(x, y, x + iw * k, y + ih * k), false);
            self.g.unclip();
            // 縮めたときは、実際のドックと大きさが違うことを示す
            if k < 0.995 {
                let pct = format!("縮小して表示（{}%）", (k * 100.0).floor() as i32);
                self.g.text(&pct, &RectF::new(stage.l + 12.0, stage.b - 26.0, stage.r, stage.b - 6.0), 12.0, false, 0xE6E9EF, Align::Left);
            }
        }
    }

    pub(super) fn client(&self) -> (i32, i32) {
        let mut r = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut r);
        }
        (r.right, r.bottom)
    }

    pub(super) fn paint(&mut self, hdc: HDC) {
        let (pw, ph) = self.client();
        if pw <= 0 || ph <= 0 {
            return;
        }
        let p = self.pal;
        let sc = self.scale;
        if !self.g.begin(pw, ph, sc, p.bg) {
            return;
        }
        let (w, h) = (pw as f32 / sc, ph as f32 / sc);
        self.placed.clear();
        self.preview_box = None;
        self.num_rect = None;

        let editor = self.win == Win::Editor;
        let nav_w = self.nav_w();
        let top = self.top();
        // ナビ
        if editor {
            self.g.text("テーマエディタ", &RectF::new(20.0, 12.0, nav_w, 40.0), 12.0, false, p.text2, Align::Left);
        }
        let items: Vec<(&str, char, bool)> = if editor {
            ED_PARTS.iter().map(|(pt, label, icon)| (*label, *icon, *pt == self.ed.part)).collect()
        } else {
            PAGES.iter().map(|(pg, label, icon)| (*label, *icon, *pg == self.page)).collect()
        };
        // テーマエディタはページが多いので、最小の高さのウィンドウでも全部が見えるように詰める
        let (mut y, step) = if editor { (41.0, 35.0) } else { (16.0, 38.0) };
        for (i, (label, icon, on)) in items.into_iter().enumerate() {
            if let Some((_, head)) = ED_HEADS.iter().find(|x| editor && x.0 == i) {
                self.g.text(head, &RectF::new(20.0, y + 6.0, nav_w, y + 28.0), 12.0, false, p.text2, Align::Left);
                y += 28.0;
            }
            let r = RectF::new(8.0, y, nav_w - 8.0, y + step - 4.0);
            y += step;
            let st = self.st(Hit::Nav(i), false);
            ui::nav_item(&mut self.g, &p, &r, icon, label, on, st);
            self.placed.push(Placed { hit: Hit::Nav(i), r, kind: Pk::Plain });
        }

        // 中身
        let rows = build_rows(self);
        let (l, r_edge) = self.column(w);
        let content = RectF::new(nav_w, top, w, h);
        self.g.clip(&content);
        if !editor && self.page != Page::Info {
            let title = PAGES.iter().find(|x| x.0 == self.page).map(|x| x.1).unwrap_or("");
            self.g.text(title, &RectF::new(l + 4.0, 13.0 - self.scroll, r_edge, 55.0 - self.scroll), 26.0, true, p.text, Align::Left);
        }

        // 1 回目: 行の位置とカードの範囲を決める
        let mut y = if editor { top + 4.0 } else { 71.0 } - self.scroll;
        let mut rects = Vec::with_capacity(rows.len());
        let mut cards: Vec<RectF> = Vec::new();
        let mut in_card = false;
        for row in &rows {
            match row.ctl {
                Ctl::Header => {
                    y += 16.0;
                    rects.push(RectF::new(l + 2.0, y, r_edge, y + 24.0));
                    y += 27.0;
                    in_card = false;
                }
                Ctl::About => {
                    // 縦も中央に置く。ウィンドウが低いときは上から並べてスクロールする
                    let t = ((h - ABOUT_H) / 2.0).round().max(24.0) - self.scroll;
                    rects.push(RectF::new(l, t, r_edge, t + ABOUT_H));
                    y = t + ABOUT_H + COPYRIGHT_H - 26.0;
                    in_card = false;
                }
                Ctl::Segmented { .. } => {
                    y += 12.0;
                    rects.push(RectF::new(l, y, r_edge, y + 40.0));
                    y += 44.0;
                    in_card = false;
                }
                _ => {
                    let base = if row.desc.is_empty() { 51.0 } else { 62.0 };
                    let rh = match row.ctl {
                        // 枠が低くても、横の説明が入る高さは空ける
                        Ctl::Preview(ph, kind) => self.preview_frame(r_edge - l, ph, kind).1.max(LEGEND_H) + 32.0,
                        _ if row.child => base - 4.0,
                        _ => base,
                    };
                    if !(row.child && in_card) {
                        if in_card {
                            y += 4.0;
                        }
                        cards.push(RectF::new(l, y, r_edge, y + rh));
                    } else if let Some(c) = cards.last_mut() {
                        c.b = y + rh;
                    }
                    rects.push(RectF::new(l, y, r_edge, y + rh));
                    y += rh;
                    in_card = true;
                }
            }
        }
        self.content_h = y + self.scroll + 26.0;
        let max_scroll = (self.content_h - h).max(0.0);
        if self.scroll > max_scroll {
            // 項目が減って余白ができたら詰める（次の描画で反映）
            self.scroll = max_scroll;
            unsafe {
                let _ = InvalidateRect(self.hwnd, None, false);
            }
        }

        // 2 回目: カードと中身を描く
        for c in &cards {
            self.g.fill(c, 6.0, p.card_border);
            self.g.fill(&RectF::new(c.l + 1.0, c.t + 1.0, c.r - 1.0, c.b - 1.0), 5.0, p.card);
        }
        for (row, rr) in rows.iter().zip(rects.iter()) {
            if (rr.b < top || rr.t > h) && !matches!(row.ctl, Ctl::About) {
                continue;
            }
            self.draw_row(row, rr);
        }
        self.g.unclip();
        if editor {
            self.draw_bar(w);
            self.draw_stage(w);
        }

        // スクロールバー
        if self.content_h > h + 0.5 {
            let active = matches!(self.drag, Some(Drag::Scroll { .. })) || self.ptr.hover == Some(Hit::Scroll);
            let (tt, th) = self.track(h);
            let track = RectF::new(w - 12.0, tt, w - 2.0, tt + th);
            let len = (track.h() * h / self.content_h).max(24.0);
            let t = track.t + (track.h() - len) * (self.scroll / max_scroll.max(1.0));
            let bar = if active { RectF::new(w - 9.0, t, w - 3.0, t + len) } else { RectF::new(w - 6.0, t, w - 4.0, t + len) };
            self.g.fill(&bar, 3.0, p.strong);
            self.placed.push(Placed { hit: Hit::Scroll, r: track, kind: Pk::Plain });
        }
        self.g.end(hdc, pw, ph);

        // 入力欄を置く
        unsafe {
            // 数値の入力欄。入力をやめるとき（end_num_edit）にフォーカスを戻すので、ここでは位置だけ合わせる
            match self.num_rect {
                Some(r) if self.num.is_some() && r.t >= top && r.b <= h => {
                    let px = |v: f32| (v * sc).round() as i32;
                    let eh = (20.0 * sc).round() as i32;
                    let cy = px((r.t + r.b) / 2.0);
                    let _ = SetWindowPos(self.num_edit, None, px(r.l), cy - eh / 2, px(r.w()), eh, SWP_NOZORDER | SWP_NOACTIVATE | SWP_SHOWWINDOW);
                }
                _ => {
                    if self.num.is_none() && IsWindowVisible(self.num_edit).as_bool() {
                        let _ = ShowWindow(self.num_edit, SW_HIDE);
                    }
                }
            }
        }
    }

    /// 1 行を描く。
    pub(super) fn draw_row(&mut self, row: &Row, rr: &RectF) {
        let p = self.pal;
        let cy = ((rr.t + rr.b) / 2.0).round();
        let lx = rr.l + if row.child { 48.0 } else { 16.0 };
        let cr = rr.r - 16.0;
        let ctl_box = |w: f32| RectF::new(cr - w, cy - 16.0, cr, cy + 16.0);
        if row.child {
            self.g.fill(&RectF::new(rr.l + 1.0, rr.t, rr.r - 1.0, rr.t + 1.0), 0.0, p.divider);
        }
        // 右側の部品の左端（ラベルを切る位置）
        let ctl_l: f32 = match &row.ctl {
            Ctl::Header => {
                self.g.text(&row.label, rr, 14.0, true, p.text, Align::Left);
                return;
            }
            Ctl::Segmented { items, sel } => {
                let hov = match self.ptr.hover {
                    Some(Hit::Ctl(id, k)) if id == row.id => Some(k as usize),
                    _ => None,
                };
                let rs = ui::segmented(&mut self.g, &p, rr.l, rr, items, *sel, hov);
                for (k, r) in rs.into_iter().enumerate() {
                    self.placed.push(Placed { hit: Hit::Ctl(row.id, k as u8), r, kind: Pk::Plain });
                }
                return;
            }
            Ctl::Toggle(on) => {
                let hit = Hit::Ctl(row.id, 0);
                let st = self.st(hit, row.disabled);
                let sw = RectF::new(cr - 40.0, cy - 10.0, cr, cy + 10.0);
                let tr = RectF::new(sw.l - 52.0, rr.t, sw.l - 12.0, rr.b);
                self.g.text(if *on { "オン" } else { "オフ" }, &tr, 14.0, false, if row.disabled { p.text3 } else { p.text }, Align::Right);
                ui::toggle(&mut self.g, &p, &sw, *on, st);
                let hr = RectF::new(tr.l, cy - 16.0, cr, cy + 16.0);
                if !row.disabled {
                    self.placed.push(Placed { hit, r: hr, kind: Pk::Toggle(*on) });
                }
                tr.l
            }
            Ctl::Slider { min, max, v, unit } => {
                let hit = Hit::Ctl(row.id, 0);
                let st = self.st(hit, false);
                let r = ctl_box(240.0);
                let frac = if max > min { (*v - *min) as f32 / (*max - *min) as f32 } else { 0.0 };
                ui::slider(&mut self.g, &p, &r, frac, st);
                // 矢印キーで動かす対象なら、フォーカスの枠を出す
                let has_focus = unsafe { GetFocus() } == self.hwnd;
                if has_focus && self.focus == Some(row.id) && self.num.is_none() {
                    self.g.stroke(&RectF::new(r.l - 2.0, r.t - 2.0, r.r + 2.0, r.b + 2.0), 6.0, p.text, 2.0);
                }
                self.placed.push(Placed { hit, r, kind: Pk::Slider { min: *min, max: *max, v: *v, l: r.l + 10.0, r: r.r - 10.0 } });
                // 数値の欄。押すと文字で入力できる
                let vr = RectF::new(r.l - 92.0, cy - 16.0, r.l - 8.0, cy + 16.0);
                let nhit = Hit::Ctl(row.id, 1);
                let editing = self.num.map(|n| n.id == row.id).unwrap_or(false);
                let nst = self.st(nhit, false);
                ui::textbox(&mut self.g, &p, &vr, editing, nst);
                let uw = if unit.is_empty() { 0.0 } else { self.g.measure(unit, 14.0, false) + 4.0 };
                let inner = RectF::new(vr.l + 8.0, vr.t, vr.r - 8.0, vr.b);
                if editing {
                    // 数字はネイティブの入力欄が描く。単位だけ右に添える
                    self.g.text(unit, &inner, 14.0, false, p.text2, Align::Right);
                    self.num_rect = Some(RectF::new(inner.l, vr.t, inner.r - uw, vr.b));
                } else {
                    let s = if unit.is_empty() { v.to_string() } else { format!("{v} {unit}") };
                    self.g.text(&s, &inner, 14.0, false, p.text, Align::Right);
                }
                self.placed.push(Placed { hit: nhit, r: vr, kind: Pk::Num { min: *min, max: *max, v: *v } });
                vr.l
            }
            Ctl::Combo { items, sel } => {
                let hit = Hit::Ctl(row.id, 0);
                let st = self.st(hit, row.disabled);
                let r = ctl_box(240.0);
                let text = items.get(*sel as usize).cloned().unwrap_or_default();
                ui::combo(&mut self.g, &p, &r, &text, st);
                if !row.disabled {
                    self.placed.push(Placed { hit, r, kind: Pk::Combo(items.clone(), *sel) });
                }
                r.l
            }
            Ctl::Buttons(bs) => {
                let mut x = cr;
                for (k, (text, accent, enabled)) in bs.iter().enumerate().rev() {
                    let bw = ui::button_width(&mut self.g, text);
                    let r = RectF::new(x - bw, cy - 16.0, x, cy + 16.0);
                    let hit = Hit::Ctl(row.id, k as u8);
                    let st = self.st(hit, !enabled);
                    ui::button(&mut self.g, &p, &r, text, *accent, st);
                    if *enabled {
                        self.placed.push(Placed { hit, r, kind: Pk::Plain });
                    }
                    x = r.l - 8.0;
                }
                x
            }
            Ctl::Checks(cs) => {
                let mut x = cr;
                for (k, (text, on)) in cs.iter().enumerate().rev() {
                    let w = self.g.measure(text, 14.0, false).ceil() + 2.0;
                    let bx = RectF::new(x - w - 28.0, cy - 10.0, x - w - 8.0, cy + 10.0);
                    let hit = Hit::Ctl(row.id, k as u8);
                    let st = self.st(hit, false);
                    ui::checkbox(&mut self.g, &p, &bx, *on, st);
                    self.g.text(text, &RectF::new(x - w, rr.t, x + 2.0, rr.b), 14.0, false, p.text, Align::Left);
                    self.placed.push(Placed { hit, r: RectF::new(bx.l - 6.0, cy - 16.0, x + 4.0, cy + 16.0), kind: Pk::Plain });
                    x = bx.l - 24.0;
                }
                x
            }
            Ctl::Hotkey { text, capture } => {
                let hit = Hit::Ctl(row.id, 0);
                let st = self.st(hit, false);
                let r = ctl_box(ui::button_width(&mut self.g, text).max(180.0));
                ui::button(&mut self.g, &p, &r, text, *capture, st);
                self.placed.push(Placed { hit, r, kind: Pk::Plain });
                r.l
            }
            Ctl::Color(rgb) => {
                let hit = Hit::Ctl(row.id, 0);
                let st = self.st(hit, false);
                let r = ctl_box(140.0);
                ui::color_button(&mut self.g, &p, &r, *rgb, st);
                self.placed.push(Placed { hit, r, kind: Pk::Color(*rgb) });
                r.l
            }
            Ctl::Value(s) => {
                let r = RectF::new(cr - 300.0, rr.t, cr, rr.b);
                self.g.text(s, &r, 14.0, false, p.text2, Align::Right);
                cr - self.g.measure(s, 14.0, false)
            }
            Ctl::About => {
                self.draw_about(row, rr);
                return;
            }
            Ctl::Preview(size, kind) => {
                self.draw_preview(row, rr, lx, *size, *kind);
                return;
            }
        };
        // ラベルと説明
        let lr = (ctl_l - 16.0).max(lx + 40.0);
        let color = if row.disabled { p.text3 } else { p.text };
        if row.desc.is_empty() {
            self.g.text(&row.label, &RectF::new(lx, rr.t, lr, rr.b), 14.0, false, color, Align::Left);
        } else {
            self.g.text(&row.label, &RectF::new(lx, cy - 20.0, lr, cy), 14.0, false, color, Align::Left);
            self.g.text(&row.desc, &RectF::new(lx, cy, lr, cy + 18.0), 12.0, false, p.text2, Align::Left);
        }
    }

    /// 中ボタンのドラッグ中なら、「情報」の中身をずらす（中央が画面の外へは出ないようにする）。
    pub(super) fn drag_about(&mut self, x: f32, y: f32) -> bool {
        let Some((gx, gy)) = self.about_grab else { return false };
        let (pw, ph) = self.client();
        let (mx, my) = ((pw as f32 / self.scale - NAV_W) / 2.0, ph as f32 / self.scale / 2.0);
        self.about_off = ((x - gx).clamp(-mx, mx), (y - gy).clamp(-my, my));
        unsafe {
            let _ = InvalidateRect(self.hwnd, None, false);
        }
        true
    }

    /// 「情報」ページ。カードを使わず、上から順に中央へ並べる。
    fn draw_about(&mut self, row: &Row, rr: &RectF) {
        let (dx, dy) = self.about_off;
        let rr = &RectF::new(rr.l + dx, rr.t + dy, rr.r + dx, rr.b + dy);
        const ICON: f32 = 128.0;
        let p = self.pal;
        let gen = self.g.generation;
        if self.app_icon.as_ref().is_none_or(|(g, _)| *g != gen) {
            let px = (ICON * self.scale).round() as i32;
            self.app_icon = crate::icons::app_icon(px).and_then(|i| self.g.bitmap(&i)).map(|b| (gen, b));
        }
        let cx = ((rr.l + rr.r) / 2.0).round();
        let mut y = rr.t;
        if let Some((_, b)) = &self.app_icon {
            self.g.draw_bitmap(b, &RectF::new(cx - ICON / 2.0, y, cx + ICON / 2.0, y + ICON), false);
        }
        y += ICON + 20.0;
        let lines = [
            (row.label.as_str(), 28.0, true, p.text, 40.0),
            (concat!("バージョン ", env!("CARGO_PKG_VERSION")), 14.0, false, p.text, 26.0),
        ];
        for (s, size, bold, color, h) in lines {
            self.g.text(s, &RectF::new(rr.l, y, rr.r, y + h), size, bold, color, Align::Center);
            y += h;
        }
        y += 16.0;
        // リンクは「・」で区切って横に並べる
        const SEP: &str = "・";
        let mut links = vec![(Id::OpenRepo, "GitHub"), (Id::OpenLicense, "ライセンス"), (Id::OpenData, "データのフォルダ")];
        links.retain(|(id, _)| *id != Id::OpenLicense || license_file().is_some());
        let ws: Vec<f32> = links.iter().map(|(_, s)| self.g.measure(s, 14.0, false).ceil()).collect();
        let sep = self.g.measure(SEP, 14.0, false).ceil() + 8.0;
        let mut x = (cx - (ws.iter().sum::<f32>() + sep * (links.len() - 1) as f32) / 2.0).round();
        for (i, ((id, s), w)) in links.into_iter().zip(ws).enumerate() {
            if i > 0 {
                self.g.text(SEP, &RectF::new(x, y, x + sep, y + 28.0), 14.0, false, p.text2, Align::Center);
                x += sep;
            }
            let hit = Hit::Ctl(id, 0);
            let r = RectF::new(x - 4.0, y, x + w + 4.0, y + 28.0);
            let color = if self.ptr.hover == Some(hit) { p.accent_hover } else { p.accent };
            self.g.text(s, &r, 14.0, false, color, Align::Center);
            self.g.line((x, y + 23.5), (x + w, y + 23.5), color, 1.0, false);
            self.placed.push(Placed { hit, r: RectF::new(r.l.max(NAV_W), r.t, r.r.max(NAV_W), r.b), kind: Pk::Plain });
            x += w;
        }
        let bottom = (self.client().1 as f32 / self.scale).max(self.content_h) - self.scroll + dy;
        self.g.text(env!("APP_COPYRIGHT"), &RectF::new(rr.l, bottom - COPYRIGHT_H, rr.r, bottom - 16.0), 12.0, false, p.text2, Align::Center);
        self.draw_egg(cx, dy);
    }

    /// 隠しボタン。はじめに見えている範囲より少し下に置く（中ボタンのドラッグで引き上げると見える）。
    /// 押すと、少しの間だけ同じ場所に画像を出す。
    fn draw_egg(&mut self, cx: f32, dy: f32) {
        const SIDE: f32 = 32.0;
        const MAX: f32 = 240.0;
        // はじめに見えている範囲の下の端からの距離
        const GAP: f32 = 120.0;
        let p = self.pal;
        let h = self.client().1 as f32 / self.scale;
        let y = h.max(self.content_h) - self.scroll + GAP + dy;
        if self.egg_at.is_some() {
            let gen = self.g.generation;
            if self.egg.as_ref().is_none_or(|e| e.0 != gen) {
                self.egg = crate::icons::decode_embedded(EGG_IMAGE).and_then(|i| {
                    let k = MAX / i.w.max(i.h).max(1) as f32;
                    self.g.bitmap(&i).map(|b| (gen, b, i.w as f32 * k, i.h as f32 * k))
                });
            }
            if let Some((_, b, w, ih)) = &self.egg {
                // 下の辺をボタンにそろえる（ボタンが見えていれば、画像も見える）
                let b0 = y + SIDE;
                self.g.draw_bitmap(b, &RectF::new(cx - w / 2.0, b0 - ih, cx + w / 2.0, b0), false);
            }
            return;
        }
        let r = RectF::new(cx - SIDE / 2.0, y, cx + SIDE / 2.0, y + SIDE);
        let hit = Hit::Ctl(Id::Egg, 0);
        let st = self.st(hit, false);
        ui::button(&mut self.g, &p, &r, "🐶", false, st);
        self.placed.push(Placed { hit, r: RectF::new(r.l.max(NAV_W), r.t, r.r.max(NAV_W), r.b), kind: Pk::Plain });
    }

    /// 画像のプレビューの枠の大きさ。`row_w` は行の幅、`size` は枠の高さの上限。
    fn preview_frame(&self, row_w: f32, size: f32, kind: Pv) -> (f32, f32) {
        // 横長の画像では、右の説明の分を残して幅を広げる
        let most_w = (row_w - LEGEND_W).max(size);
        img_size(self, kind).map(|(w, h)| frame_size(w, h, most_w, size)).unwrap_or((size, size))
    }

    /// 画像のプレビュー（市松模様の上に画像と、調整する線や枠）。
    pub(super) fn draw_preview(&mut self, row: &Row, rr: &RectF, lx: f32, size: f32, kind: Pv) {
        let p = self.pal;
        let (fw, fh) = self.preview_frame(rr.w(), size, kind);
        let bx = RectF::new(lx, rr.t + 16.0, lx + fw, rr.t + 16.0 + fh);
        let gen = self.g.generation;
        if kind == Pv::Dock {
            if self.ed.bmp.as_ref().map(|(g, _)| *g != gen).unwrap_or(true) {
                self.ed.bmp = self.ed.img.as_ref().and_then(|img| self.g.bitmap(img)).map(|b| (gen, b));
            }
        } else if self.ed.fo_bmp.as_ref().map(|(g, _)| *g != gen).unwrap_or(true) {
            self.ed.fo_bmp = self.ed.fo_img.as_ref().and_then(|(_, img)| self.g.bitmap(img)).map(|b| (gen, b));
        }
        self.g.clip(&bx);
        // 市松模様は配色によらず明るい色（画像編集ソフトと同じ見え方にする）
        let (c0, c1) = (0xCCCCCC, 0xF2F2F2);
        self.g.fill(&bx, 0.0, c1);
        let cell = 10.0;
        let (nx, ny) = ((fw / cell).ceil() as i32, (fh / cell).ceil() as i32);
        for yy in 0..ny {
            for xx in 0..nx {
                if (xx + yy) % 2 == 0 {
                    let x = bx.l + xx as f32 * cell;
                    let y = bx.t + yy as f32 * cell;
                    self.g.fill(&RectF::new(x, y, x + cell, y + cell), 0.0, c0);
                }
            }
        }
        let pair = if kind == Pv::Dock {
            self.ed.img.as_ref().map(|i| (i.w, i.h)).zip(self.ed.bmp.as_ref().map(|b| b.1.clone()))
        } else {
            self.ed.fo_img.as_ref().map(|i| (i.1.w, i.1.h)).zip(self.ed.fo_bmp.as_ref().map(|b| b.1.clone()))
        };
        if let Some(((iw, ih), bmp)) = pair {
            let fit = preview_fit(&bx, iw, ih);
            let ir = RectF::new(fit.0, fit.1, fit.0 + iw as f32 * fit.2, fit.1 + ih as f32 * fit.2);
            self.g.draw_bitmap(&bmp, &ir, true);
            match kind {
                Pv::Dock | Pv::FoSlice => {
                    let gl: Vec<f32> = if kind == Pv::Dock {
                        guides(&self.ed.theme, iw, ih, fit).to_vec()
                    } else {
                        let e = theme::fit_edges(self.ed.theme.folder.style(ed_view()).slice, iw, ih);
                        vec![fit.0 + e[0] as f32 * fit.2, fit.1 + e[1] as f32 * fit.2, fit.0 + (iw - e[2]) as f32 * fit.2, fit.1 + (ih - e[3]) as f32 * fit.2]
                    };
                    let sides = kind == Pv::Dock && sides_only(&self.ed.theme);
                    for (k, v) in gl.iter().enumerate() {
                        // 効かない上下の縁は出さない
                        if sides && (k == 1 || k == 3) {
                            continue;
                        }
                        let (c, wdt, dash) = if k < 4 { (ORANGE, 2.0, false) } else { (CYAN, 1.5, true) };
                        if k % 2 == 0 {
                            self.g.line((*v, bx.t), (*v, bx.b), c, wdt, dash);
                        } else {
                            self.g.line((bx.l, *v), (bx.r, *v), c, wdt, dash);
                        }
                    }
                }
                Pv::FoFixed => {
                    let st = self.ed.theme.folder.style(ed_view()).clone();
                    let a = fo_area(&st, iw, ih).map(|v| v * fit.2);
                    let ar = RectF::new(fit.0 + a[0], fit.1 + a[1], fit.0 + a[2], fit.1 + a[3]);
                    self.g.fill_a(&ar, 0.0, BLUE, 0.15);
                    self.g.stroke(&ar, 0.0, BLUE, 2.0);
                    for (cx, cy) in [(ar.l, ar.t), (ar.r, ar.t), (ar.r, ar.b), (ar.l, ar.b)] {
                        let h = RectF::new(cx - 4.0, cy - 4.0, cx + 4.0, cy + 4.0);
                        self.g.fill(&h, 0.0, 0xFFFFFF);
                        self.g.stroke(&h, 0.0, BLUE, 1.5);
                    }
                    let (tx, ty) = (fit.0 + st.title_pos[0] as f32 * fit.2, fit.1 + st.title_pos[1] as f32 * fit.2);
                    let m = RectF::new(tx - 6.0, ty - 6.0, tx + 6.0, ty + 6.0);
                    self.g.fill(&m, 6.0, MAGENTA);
                    self.g.stroke(&m, 6.0, 0xFFFFFF, 1.5);
                }
            }
        }
        self.g.unclip();
        self.g.stroke(&bx, 0.0, p.card_border, 1.0);
        self.preview_box = Some(bx);
        self.preview_kind = kind;
        self.placed.push(Placed { hit: Hit::Ctl(row.id, 0), r: bx, kind: Pk::Plain });

        // 凡例
        let tx = bx.r + 24.0;
        let tr = rr.r - 16.0;
        let mut y = bx.t + 4.0;
        match kind {
            Pv::Dock | Pv::FoSlice => {
                self.g.line((tx, y + 10.0), (tx + 28.0, y + 10.0), ORANGE, 2.0, false);
                let sides = kind == Pv::Dock && sides_only(&self.ed.theme);
                let edge = if sides { "縁（両端はそのまま、間を伸ばす）" } else { "縁（四隅はそのまま、間を伸ばす）" };
                self.g.text(edge, &RectF::new(tx + 40.0, y, tr, y + 20.0), 14.0, false, p.text, Align::Left);
                y += 30.0;
                if kind == Pv::Dock {
                    self.g.line((tx, y + 10.0), (tx + 28.0, y + 10.0), CYAN, 1.5, true);
                    self.g.text("外側（背景の外へはみ出す部分）", &RectF::new(tx + 40.0, y, tr, y + 20.0), 14.0, false, p.text, Align::Left);
                    y += 40.0;
                } else {
                    y += 10.0;
                }
            }
            Pv::FoFixed => {
                self.g.fill_a(&RectF::new(tx, y + 2.0, tx + 28.0, y + 18.0), 0.0, BLUE, 0.15);
                self.g.stroke(&RectF::new(tx, y + 2.0, tx + 28.0, y + 18.0), 0.0, BLUE, 2.0);
                self.g.text("アイテムを並べる範囲", &RectF::new(tx + 40.0, y, tr, y + 20.0), 14.0, false, p.text, Align::Left);
                y += 30.0;
                self.g.fill(&RectF::new(tx + 8.0, y + 4.0, tx + 20.0, y + 16.0), 6.0, MAGENTA);
                self.g.text("フォルダ名の位置", &RectF::new(tx + 40.0, y, tr, y + 20.0), 14.0, false, p.text, Align::Left);
                y += 40.0;
            }
        }
        let help = match kind {
            Pv::Dock => "線をドラッグして調整する。\n画像は下のドック用に作る（上が内側）。",
            Pv::FoSlice => "線をドラッグして調整する。\n線の内側だけを、中身に合わせて伸ばす。",
            Pv::FoFixed => "枠をドラッグして動かし、辺と角で大きさを変える。\n丸をドラッグしてフォルダ名の位置を決める。",
        };
        self.g.text_wrap(help, &RectF::new(tx, y, tr, y + 200.0), 12.0, p.text2);
    }

    pub(super) fn hit_test(&self, x: f32, y: f32) -> Option<Hit> {
        // スクロールしない上部では、帯とプレビュー欄の部品だけを押せる（下に隠れた項目は押せない）
        let fixed = y < self.top() && x >= self.nav_w();
        self.placed.iter().rev().find(|pl| pl.r.contains(x, y) && (!fixed || matches!(pl.hit, Hit::Top(..)))).map(|pl| pl.hit)
    }

    pub(super) fn placed_of(&self, hit: Hit) -> Option<&Placed> {
        self.placed.iter().find(|pl| pl.hit == hit)
    }

    pub(super) fn scroll_by(&mut self, d: f32) {
        let (_, ph) = self.client();
        let max = (self.content_h - ph as f32 / self.scale).max(0.0);
        self.scroll = (self.scroll + d).clamp(0.0, max);
    }
}

/// プレビュー欄の枠と画像の間の余白
const FRAME_PAD: f32 = 12.0;
/// 枠の右に置く説明に要る幅（左右の余白を含む）と高さ
const LEGEND_W: f32 = 380.0;
const LEGEND_H: f32 = 150.0;

/// 画像の縦横比に合わせた、プレビュー欄の枠の大きさ。`most_w` x `most_h` に収める。
pub(super) fn frame_size(iw: u32, ih: u32, most_w: f32, most_h: f32) -> (f32, f32) {
    let m = 2.0 * FRAME_PAD;
    let (iw, ih) = (iw.max(1) as f32, ih.max(1) as f32);
    let s = ((most_w - m) / iw).min((most_h - m) / ih);
    ((iw * s + m).round().max(48.0), (ih * s + m).round().max(48.0))
}

pub(super) fn preview_fit(bx: &RectF, iw: u32, ih: u32) -> (f32, f32, f32) {
    let m = FRAME_PAD;
    let s = ((bx.w() - 2.0 * m) / iw as f32).min((bx.h() - 2.0 * m) / ih as f32).max(0.01);
    let x = bx.l + (bx.w() - iw as f32 * s) / 2.0;
    let y = bx.t + (bx.h() - ih as f32 * s) / 2.0;
    (x, y, s)
}

/// ガイド線の位置。0..4 = 縁 左・上・右・下、4..8 = 外側 左・上・右・下。
pub(super) fn guides(th: &Theme, iw: u32, ih: u32, fit: (f32, f32, f32)) -> [f32; 8] {
    let (x, y, s) = fit;
    let e = theme::fit_edges(th.image.slice, iw, ih);
    let o = th.image.outside;
    [
        x + e[0] as f32 * s,
        y + e[1] as f32 * s,
        x + (iw - e[2]) as f32 * s,
        y + (ih - e[3]) as f32 * s,
        x + o[0].min(iw as i32) as f32 * s,
        y + o[1].min(ih as i32) as f32 * s,
        x + (iw as i32 - o[2]).max(0) as f32 * s,
        y + (ih as i32 - o[3]).max(0) as f32 * s,
    ]
}

/// プレビュー欄で編集する画像の種類
#[derive(Clone, Copy, PartialEq, Debug)]
pub(super) enum Pv {
    /// ドックの背景（縁と外側の線）
    Dock,
    /// 開いたフォルダの背景（9 分割の縁の線）
    FoSlice,
    /// 開いたフォルダの背景（そのまま。アイテムを並べる範囲の枠とフォルダ名の位置）
    FoFixed,
}

/// プレビュー欄の画像の大きさ（px）
pub(super) fn pv_size(s: &S) -> Option<(u32, u32)> {
    img_size(s, s.preview_kind)
}

fn img_size(s: &S, kind: Pv) -> Option<(u32, u32)> {
    match kind {
        Pv::Dock => s.ed.img.as_ref().map(|i| (i.w, i.h)),
        _ => s.ed.fo_img.as_ref().map(|i| (i.1.w, i.1.h)),
    }
}

/// そのまま使う画像の、アイテムを並べる範囲（画像の px。左・上・右・下）。未設定なら画像全体の内側
pub(super) fn fo_area(st: &theme::PopupStyle, iw: u32, ih: u32) -> [f32; 4] {
    if st.area[2] > 0 && st.area[3] > 0 {
        [st.area[0] as f32, st.area[1] as f32, (st.area[0] + st.area[2]) as f32, (st.area[1] + st.area[3]) as f32]
    } else {
        let pad = st.pad as f32 * 100.0 / st.image_scale.max(1) as f32;
        [pad, pad, (iw as f32 - pad).max(pad + 1.0), (ih as f32 - pad).max(pad + 1.0)]
    }
}

/// つまみの番号。0..4 = 線（ドックは 0..8）。そのままのとき 0..4 = 範囲の辺（左・上・右・下）、
/// 8 = 範囲を動かす、9 = フォルダ名の位置、10..14 = 範囲の角（左上・右上・右下・左下）
pub(super) fn hit_handle(x: f32, y: f32) -> Option<usize> {
    with_s(|s| {
        let bx = s.preview_box?;
        if !bx.contains(x, y) || y < s.top() {
            return None;
        }
        let (iw, ih) = pv_size(s)?;
        let fit = preview_fit(&bx, iw, ih);
        let lines: Vec<f32> = match s.preview_kind {
            Pv::Dock => guides(&s.ed.theme, iw, ih, fit).to_vec(),
            Pv::FoSlice => {
                let e = theme::fit_edges(s.ed.theme.folder.style(ed_view()).slice, iw, ih);
                vec![fit.0 + e[0] as f32 * fit.2, fit.1 + e[1] as f32 * fit.2, fit.0 + (iw - e[2]) as f32 * fit.2, fit.1 + (ih - e[3]) as f32 * fit.2]
            }
            Pv::FoFixed => {
                let st = s.ed.theme.folder.style(ed_view());
                let a = fo_area(st, iw, ih).map(|v| v * fit.2);
                let (l, t, r, b) = (fit.0 + a[0], fit.1 + a[1], fit.0 + a[2], fit.1 + a[3]);
                let (tx, ty) = (fit.0 + st.title_pos[0] as f32 * fit.2, fit.1 + st.title_pos[1] as f32 * fit.2);
                if (x - tx).hypot(y - ty) <= 9.0 {
                    return Some(9);
                }
                for (k, (cx, cy)) in [(l, t), (r, t), (r, b), (l, b)].iter().enumerate() {
                    if (x - cx).abs() <= 7.0 && (y - cy).abs() <= 7.0 {
                        return Some(10 + k);
                    }
                }
                let in_v = y >= t - 6.0 && y <= b + 6.0;
                let in_h = x >= l - 6.0 && x <= r + 6.0;
                if in_v && (x - l).abs() <= 6.0 {
                    return Some(0);
                }
                if in_v && (x - r).abs() <= 6.0 {
                    return Some(2);
                }
                if in_h && (y - t).abs() <= 6.0 {
                    return Some(1);
                }
                if in_h && (y - b).abs() <= 6.0 {
                    return Some(3);
                }
                if x > l && x < r && y > t && y < b {
                    return Some(8);
                }
                return None;
            }
        };
        let mut best: Option<(usize, f32)> = None;
        let sides = s.preview_kind == Pv::Dock && sides_only(&s.ed.theme);
        for (k, p) in lines.iter().enumerate() {
            if sides && (k == 1 || k == 3) {
                continue;
            }
            let d = if k % 2 == 0 { (x - p).abs() } else { (y - p).abs() } + if k >= 4 { 0.5 } else { 0.0 };
            if d <= 6.0 && best.map(|(_, bd)| d < bd).unwrap_or(true) {
                best = Some((k, d));
            }
        }
        best.map(|(k, _)| k)
    })
    .flatten()
}

/// つまみに合わせたカーソル
pub(super) fn handle_cursor(k: usize) -> PCWSTR {
    let fixed = with_s(|s| s.preview_kind == Pv::FoFixed).unwrap_or(false);
    if fixed {
        match k {
            0 | 2 => IDC_SIZEWE,
            1 | 3 => IDC_SIZENS,
            10 | 12 => IDC_SIZENWSE,
            11 | 13 => IDC_SIZENESW,
            _ => IDC_SIZEALL,
        }
    } else if k.is_multiple_of(2) {
        IDC_SIZEWE
    } else {
        IDC_SIZENS
    }
}

/// つまみを押したとき。動かす・フォルダ名のつまみでは、押した点とのずれを覚える
pub(super) fn grab_handle(k: usize, x: f32, y: f32) {
    with_s(|s| {
        s.drag = Some(Drag::Guide(k));
        s.guide_grab = (0.0, 0.0);
        if s.preview_kind != Pv::FoFixed {
            return;
        }
        let (Some(bx), Some((iw, ih))) = (s.preview_box, pv_size(s)) else { return };
        let (ox, oy, sc) = preview_fit(&bx, iw, ih);
        let (px, py) = ((x - ox) / sc, (y - oy) / sc);
        let st = s.ed.theme.folder.style(ed_view());
        let a = fo_area(st, iw, ih);
        s.guide_grab = match k {
            8 => (px - a[0], py - a[1]),
            9 => (px - st.title_pos[0] as f32, py - st.title_pos[1] as f32),
            _ => (0.0, 0.0),
        };
    });
}

pub(super) fn drag_guide_to(k: usize, x: f32, y: f32) {
    let Some((kind, bx, (iw, ih), grab)) = with_s(|s| Some((s.preview_kind, s.preview_box?, pv_size(s)?, s.guide_grab))).flatten() else {
        return;
    };
    let (iw, ih) = (iw as i32, ih as i32);
    let (ox, oy, sc) = preview_fit(&bx, iw as u32, ih as u32);
    let (fx, fy) = ((x - ox) / sc, (y - oy) / sc);
    let px = fx.round() as i32;
    let py = fy.round() as i32;
    match kind {
        Pv::Dock => {
            let v = match k {
                0 | 4 => px.clamp(0, iw),
                1 | 5 => py.clamp(0, ih),
                2 | 6 => (iw - px).clamp(0, iw),
                _ => (ih - py).clamp(0, ih),
            };
            // まとめ方（4 辺・対称の 2 辺・1 辺だけ）に合わせて動かす
            let q = if k < 4 { Quad::Slice } else { Quad::Out };
            if let Some(id) = with_s(|s| s.ed.drag_target(q, k % 4, sides_only(&s.ed.theme))) {
                act(id, v);
            }
        }
        Pv::FoSlice => {
            let v = match k {
                0 => px.clamp(0, iw),
                1 => py.clamp(0, ih),
                2 => (iw - px).clamp(0, iw),
                _ => (ih - py).clamp(0, ih),
            };
            if let Some(id) = with_s(|s| s.ed.link(Quad::Folder).target(Quad::Folder, k.min(3))) {
                act(id, v);
            }
        }
        Pv::FoFixed => {
            with_s(|s| {
                let st = s.ed.theme.folder.style_mut(ed_view());
                let a = fo_area(st, iw as u32, ih as u32);
                let (mut l, mut t, mut r, mut b) = (a[0].round() as i32, a[1].round() as i32, a[2].round() as i32, a[3].round() as i32);
                let (cx, cy) = (px.clamp(0, iw), py.clamp(0, ih));
                const MIN: i32 = 8;
                match k {
                    0 => l = cx.min(r - MIN),
                    1 => t = cy.min(b - MIN),
                    2 => r = cx.max(l + MIN),
                    3 => b = cy.max(t + MIN),
                    10 => (l, t) = (cx.min(r - MIN), cy.min(b - MIN)),
                    11 => (r, t) = (cx.max(l + MIN), cy.min(b - MIN)),
                    12 => (r, b) = (cx.max(l + MIN), cy.max(t + MIN)),
                    13 => (l, b) = (cx.min(r - MIN), cy.max(t + MIN)),
                    8 => {
                        let (w, h) = (r - l, b - t);
                        l = ((fx - grab.0).round() as i32).clamp(0, (iw - w).max(0));
                        t = ((fy - grab.1).round() as i32).clamp(0, (ih - h).max(0));
                        (r, b) = (l + w, t + h);
                    }
                    9 => {
                        st.title_pos = [((fx - grab.0).round() as i32).clamp(0, iw), ((fy - grab.1).round() as i32).clamp(0, ih)];
                        return;
                    }
                    _ => {}
                }
                st.area = [l, t, r - l, b - t];
            });
            push_preview();
        }
    }
}

