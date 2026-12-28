//! ドック：描画とテーマエディタの見本

#[allow(unused_imports)]
use super::*;

impl Dock {
    pub(super) fn hide_window(&mut self) {
        if self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            self.visible = false;
        }
        self.icon_rects.clear();
        self.light_rect = None;
    }

    pub(super) fn icon_bitmap(&mut self, i: usize) -> Option<ID2D1Bitmap> {
        let gen = self.renderer.generation;
        let slot = self.slots.get(i)?;
        if slot.bmp.is_some() && slot.gen == gen {
            return slot.bmp.clone();
        }
        let img = slot.img.as_ref()?;
        let bmp = self.renderer.create_bitmap(img);
        let gen = self.renderer.generation;
        let slot = &mut self.slots[i];
        slot.bmp = bmp.clone();
        slot.gen = gen;
        bmp
    }

    /// 描く大きさ `w` に合う画像。通常の大きさに近ければ縮小した画像、拡大していれば元の画像を使う
    /// （どちらも倍率が √2 倍以内に収まるので、軽い補間でもきれいに描ける）。
    pub(super) fn icon_bitmap_sized(&mut self, i: usize, w: f32) -> Option<ID2D1Bitmap> {
        let base = self.geo.icon.round().max(1.0) as u32;
        let big = self.slots.get(i)?.img.as_ref()?.w;
        if big <= base + 1 || w * w > (base * big) as f32 {
            return self.icon_bitmap(i);
        }
        let gen = self.renderer.generation;
        let slot = self.slots.get_mut(i)?;
        // 大きさを変えている途中は、前の大きさのものを伸縮して使う
        if slot.small_img.as_ref().map(|s| s.w) != Some(base) && !(self.icons_late && slot.small_img.is_some()) {
            slot.small_img = slot.img.as_ref().map(|img| icons::resized(img, base));
            slot.small_bmp = None;
        }
        if slot.small_bmp.is_none() || slot.small_gen != gen {
            let img = slot.small_img.as_ref()?;
            let bmp = self.renderer.create_bitmap(img);
            let slot = &mut self.slots[i];
            slot.small_bmp = bmp;
            slot.small_gen = gen;
        }
        self.slots[i].small_bmp.clone()
    }

    pub(super) fn skin_bitmaps(&mut self) -> Vec<Option<ID2D1Bitmap>> {
        let gen = self.renderer.generation;
        if self.skin_bmps.is_empty() || self.skin_gen != gen {
            let Some(skin) = self.skin.as_ref() else { return Vec::new() };
            self.skin_bmps = self.renderer.create_bitmaps(&skin.parts);
            self.skin_gen = self.renderer.generation;
        }
        self.skin_bmps.clone()
    }

    /// 背景を描く。`uv` は背景の箱 (u0, u1, v0, v1)。
    pub(super) fn draw_background(&mut self, uv: (f32, f32, f32, f32)) {
        let s = self.mon.scale();
        let (u0, u1, v0, v1) = uv;
        if u1 <= u0 || v1 <= v0 {
            return;
        }
        let use_image = self.theme.kind == theme::Kind::Image && self.skin.is_some();
        if !use_image {
            let shape = if self.theme.kind == theme::Kind::Shape { self.theme.shape.clone() } else { theme::Shape::default() };
            let (mut m, w, h) = local_matrix(&self.geo, u0, u1, v0, v1, true);
            let key = (w.to_bits(), h.to_bits(), s.to_bits());
            let gen = self.renderer.generation;
            let hit = self.bg_cache.as_ref().is_some_and(|c| c.key == key && c.gen == gen && c.shape == shape);
            if !hit {
                // 影の広がりの分だけ外側に余白をとって、画像に描いておく
                let pad = (if shape.shadow { shape.shadow_size as f32 * s } else { 0.0 } + 2.0).ceil();
                let size = ((w + pad * 2.0).ceil() as u32, (h + pad * 2.0).ceil() as u32);
                self.bg_cache = self
                    .renderer
                    .render_layer(size.0, size.1, |r| {
                        r.set_local(&Matrix3x2::translation(pad, pad));
                        draw_shape(r, &shape, w, h, s);
                    })
                    .map(|bmp| BgCache { shape: shape.clone(), key, gen, pad, size, bmp });
            }
            match self.bg_cache.as_ref() {
                Some(c) => {
                    // 画素の位置をそろえて、画像がぼけないようにする
                    m.M31 = m.M31.round();
                    m.M32 = m.M32.round();
                    self.renderer.set_local(&m);
                    let p = c.pad;
                    self.renderer.draw_bitmap(&c.bmp, &RectF::new(-p, -p, c.size.0 as f32 - p, c.size.1 as f32 - p), 1.0);
                }
                None => {
                    self.renderer.set_local(&m);
                    draw_shape(&self.renderer, &shape, w, h, s);
                }
            }
            self.renderer.reset_local();
            return;
        }
        let bmps = self.skin_bitmaps();
        let Some(skin) = self.skin.as_ref() else { return };
        let im = &self.theme.image;
        let (m, w, h) = local_matrix(&self.geo, u0, u1, v0, v1, im.rotate);
        let k = im.px_scale(skin.size, (w, h), !im.rotate && !self.geo.side.horizontal(), s);
        let o = im.outside;
        let dest = RectF::new(-o[0] as f32 * k, -o[1] as f32 * k, w + o[2] as f32 * k, h + o[3] as f32 * k);
        self.renderer.set_local(&m);
        self.renderer.draw_nine(&bmps, skin.edge, k, &dest, im.opacity as f32 / 100.0);
        self.renderer.reset_local();
    }

    pub fn render(&mut self) {
        if self.full_hidden {
            // 全画面が終わったときに描く
            self.hide_window();
            return;
        }
        self.dirty = false;
        self.trimmed = false;
        if self.reveal <= 0.0 || self.user_hidden {
            self.hide_window();
            return;
        }
        let g = self.geo;
        let s = self.mon.scale();
        let lay = self.layout();
        let shift = self.shift();
        let n = self.cfg.items.len();

        // 背景の箱（辺座標）。9 分割画像のつなぎ目がずれないよう整数にそろえる
        let bar_uv = (
            lay.bar_u0.round(),
            lay.bar_u1.round(),
            (lay.bar_v0 + shift).round(),
            (lay.bar_v1 + shift).round(),
        );
        let extra = self.theme_extra();
        let bar = g.to_screen(bar_uv.0 - extra, bar_uv.1 + extra, bar_uv.2 - extra, bar_uv.3 + extra);
        // アイテムの矩形（スクリーン座標）。区切りは背景の厚み全体を当たり判定にする
        let mut rects = Vec::with_capacity(n);
        // 押せる範囲。幅を詰めたアイコンは、詰めた幅だけ（画像の余白が隣に重なるため）
        let mut hits = Vec::with_capacity(n);
        for (i, sl) in lay.slots.iter().enumerate() {
            if sl.sep {
                rects.push(g.to_screen(sl.u0, sl.u1(), bar_uv.2, bar_uv.3));
                hits.push(rects[i]);
            } else {
                let v0 = lay.icon_v0 + shift + self.bounce_v(i);
                let (a, b) = sl.image_u();
                rects.push(g.to_screen(a, b, v0, v0 + sl.size));
                hits.push(g.to_screen(sl.u0, sl.u1(), v0, v0 + sl.size));
            }
        }
        let (cx, cy) = (self.cursor.0 as f32, self.cursor.1 as f32);
        let drag_rect = self.drag.and_then(|d| lay.slots.get(d)).map(|sl| {
            if sl.sep {
                let (hu, hv) = (sl.size / 2.0, g.thickness() / 2.0);
                let (hx, hy) = if g.side.horizontal() { (hu, hv) } else { (hv, hu) };
                RectF::new(cx - hx, cy - hy, cx + hx, cy + hy)
            } else {
                let h = sl.size / 2.0;
                RectF::new(cx - h, cy - h, cx + h, cy + h)
            }
        });

        let mon = rect_f(&self.mon.rect);
        let st = self.theme.label.clone();
        let mut label = None;
        if self.labels_on() && self.drag.is_none() {
            if let Some(h) = self.hover_idx.filter(|h| *h < n && !self.cfg.items[*h].separator) {
                let title = self.cfg.items[h].title.clone();
                // 名前が空欄（名前の無いフォルダなど）ならラベルを出さない
                if let Some((tl, tw, th)) = Some(&title).filter(|t| !t.trim().is_empty()).and_then(|t| self.renderer.label_layout(t)) {
                    let (px, py) = if st.bg { (st.bg_pad_x as f32 * s, st.bg_pad_y as f32 * s) } else { (2.0, 2.0) };
                    let (bw, bh) = (tw + px * 2.0, th + py * 2.0);
                    let sl = lay.slots[h];
                    let c = sl.center();
                    let near = lay.icon_v0 + shift + self.bounce_v(h) + sl.size + st.gap as f32 * s;
                    let r = if g.side.horizontal() {
                        g.to_screen(c - bw / 2.0, c + bw / 2.0, near, near + bh)
                    } else {
                        g.to_screen(c - bh / 2.0, c + bh / 2.0, near, near + bw)
                    };
                    let r = RectF::new(r.l.round(), r.t.round(), r.l.round() + bw, r.t.round() + bh).keep_inside(&mon);
                    label = Some((title, tl, r, (r.l + px, r.t + py)));
                }
            }
        }

        // 影がはみ出す量（スクリーン px）
        let ic = self.theme.icon.clone();
        let shadow_on = ic.shadow && ic.shadow_op > 0;
        let shadow_reach = if shadow_on {
            self.shadow_reach()
        } else {
            0.0
        };
        let ind_reach = if self.running_on() { self.indicator_reach() } else { 0.0 };
        let mut bounds = bar.inflate(self.indicator_out());
        let unit = self.cfg.icon_size.max(1) as f32;
        for (i, r) in rects.iter().enumerate() {
            // アイテムごとのアイコンの調整で、枠からはみ出す分も含める
            let a = r.adjusted(&self.item_adj(i), r.w() / unit);
            bounds = bounds.union(&r.union(&a).inflate(shadow_reach.max(r.w() * 0.12 + 2.0).max(ind_reach)));
        }
        if let Some(r) = &drag_rect {
            bounds = bounds.union(&r.inflate(shadow_reach));
        }
        if let Some((_, _, r, _)) = &label {
            let d = if st.shadow { st.shadow_dx.abs().max(st.shadow_dy.abs()) as f32 * s } else { 0.0 } + 2.0;
            bounds = bounds.union(&r.inflate(d));
        }
        // パネルの画面全体の背景を出している間は、ウィンドウを縮めず、中の絵だけを変える。
        // ぼかしを出した直後は Windows の画面の更新が遅れ、縮めた絵と新しい位置が別々に反映されて、
        // ドックが一瞬左上へずれて見えるため
        let mut old = RECT::default();
        if folder::covering().is_some() && unsafe { GetWindowRect(self.hwnd, &mut old) }.is_ok() {
            bounds = bounds.union(&rect_f(&old).inflate(-2.0));
        }
        // ハイライト。跳ねる動きには付いていかない
        let lights: Vec<(usize, RectF, f32)> = self
            .lights
            .iter()
            .filter_map(|(i, a)| lay.slots.get(*i).filter(|sl| !sl.sep && *a > 0.0).map(|sl| (*i, self.highlight_rect(&g, sl, lay.icon_v0 + shift), *a)))
            .collect();
        for (_, r, _) in &lights {
            bounds = bounds.union(r);
        }
        let bounds = bounds.inflate(2.0).intersect(&mon);
        let (x0, y0) = (bounds.l.floor() as i32, bounds.t.floor() as i32);
        let (w, h) = (bounds.r.ceil() as i32 - x0, bounds.b.ceil() as i32 - y0);
        if w <= 0 || h <= 0 {
            self.hide_window();
            return;
        }

        // フォルダを開いている間は、その台から中身を消す（設定でオンのとき）
        self.eject = if self.cfg.folder_eject { folder::open_index().filter(|i| *i < n) } else { None };
        if self.eject.is_some() {
            self.ensure_empty_plate(self.geo.side);
        }
        if let Err(e) = self.renderer.begin((x0, y0), w, h) {
            crate::log!("描画を開始できません: {e}");
            return;
        }
        self.draw_background(bar_uv);
        let front = self.theme.dock_highlight.front;
        if !front {
            self.draw_highlights(&lights);
        }
        // フォルダにまとめる先の強調
        if let (Some((k, _)), true) = (self.merge, self.merge_armed) {
            if let Some(r) = rects.get(k) {
                let rr = r.inflate(r.w() * 0.1);
                self.renderer.fill_round(&rr, rr.w() * 0.25, 0xFFFFFF, 0.3);
                self.renderer.stroke_round(&rr, rr.w() * 0.25, 0xFFFFFF, 0.85, (2.0 * s).max(1.0));
            }
        }
        // アイテム
        for (i, r) in rects.iter().enumerate() {
            if Some(i) == self.drag || Some(i) == self.drop_gap {
                continue;
            }
            if lay.slots[i].sep {
                let sl = lay.slots[i];
                self.draw_separator((sl.u0, sl.u1(), bar_uv.2, bar_uv.3), 1.0);
                continue;
            }
            let op = self.icon_opacity(Some(i) == self.hover_idx, lay.slots[i].size);
            self.draw_icon(i, r, op);
        }
        if front {
            self.draw_highlights(&lights);
        }
        // 起動中のアプリケーションのインジケータ（アイコンと背景の縁の間に点）
        if self.running_on() && self.running.iter().any(|r| *r) {
            let on: Vec<(usize, usize, IconAdjust)> = (0..n)
                .filter(|i| Some(*i) != self.drag && !lay.slots[*i].sep && self.running.get(*i).copied().unwrap_or(false))
                .map(|i| (i, i, self.item_adj(i)))
                .collect();
            self.draw_indicators(&lay, shift, &on);
        }
        if let (Some(d), Some(r)) = (self.drag, drag_rect) {
            if lay.slots.get(d).map(|sl| sl.sep).unwrap_or(false) {
                let (u, v) = g.to_uv(cx, cy);
                let (hu, hv) = (lay.slots[d].size / 2.0, g.thickness() / 2.0);
                self.draw_separator((u - hu, u + hu, v - hv, v + hv), 0.85);
            } else {
                self.draw_icon(d, &r, 0.85);
            }
        }
        if let Some((title, tl, r, (tx, ty))) = &label {
            self.renderer.draw_label_cached(title, tl, r, *tx, *ty, &st, s);
        }
        if !self.renderer.end() {
            self.dirty = true;
            return;
        }
        self.eject = None;
        self.renderer.present(self.hwnd, x0, y0, w, h);
        if !self.visible {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            self.visible = true;
            self.apply_zorder();
        }
        self.icon_rects = hits;
        self.light_rect = lights.iter().max_by(|a, b| a.2.total_cmp(&b.2)).map(|l| (l.0, l.1));
    }

    /// ハイライトで囲む範囲（スクリーン座標）。余白の横は並ぶ向き、縦は厚みの向き。`v0` はアイコンの縁側の位置。
    fn highlight_rect(&self, g: &Geometry, sl: &crate::layout::Slot, v0: f32) -> RectF {
        let h = &self.theme.dock_highlight;
        let s = self.mon.scale();
        let (px, py) = (h.pad_x as f32 * s, h.pad_y as f32 * s);
        g.to_screen(sl.u0 - px, sl.u1() + px, v0 - py, v0 + sl.size + py)
    }

    fn draw_highlights(&self, lights: &[(usize, RectF, f32)]) {
        let s = self.mon.scale();
        for (i, r, a) in lights {
            self.renderer.highlight(r, &self.theme.dock_highlight, self.light_press == Some(*i), *a, s);
        }
    }

    /// アイコンの不透明度。カーソルの乗ったアイコンは不透明、ほかは設定の不透明度。
    /// 不透明なズームでは、拡大した分だけ不透明に近づける。`size` は描く大きさ（px）。
    pub(super) fn icon_opacity(&self, hovered: bool, size: f32) -> f32 {
        let dim = self.theme.icon.opacity as f32 / 100.0;
        let g = &self.geo;
        if hovered {
            1.0
        } else if self.theme.icon.zoom_opaque && g.zoom > g.icon {
            let t = ((size - g.icon) / (g.zoom - g.icon)).clamp(0.0, 1.0);
            dim + (1.0 - dim) * t
        } else {
            dim
        }
    }

    /// 区切りを描く。`uv` は区切りの箱 (u0, u1, v0, v1)（厚みは背景と同じ）。
    pub(super) fn draw_separator(&self, uv: (f32, f32, f32, f32), opacity: f32) {
        let sp = &self.theme.sep;
        let a = sp.op as f32 / 100.0 * opacity;
        if sp.shape == theme::SepShape::Blank || a <= 0.0 {
            return;
        }
        let s = self.mon.scale();
        let (m, w, h) = local_matrix(&self.geo, uv.0, uv.1, uv.2, uv.3, true);
        // ローカル座標: y = 0 が内側、y = h が縁側
        let y0 = sp.inner_margin as f32 * s;
        let y1 = h - sp.edge_margin as f32 * s;
        if y1 <= y0 {
            return;
        }
        let cx = w / 2.0;
        self.renderer.set_local(&m);
        match sp.shape {
            theme::SepShape::Line => {
                let lw = (sp.width as f32 * s).max(1.0);
                let r = RectF::new(cx - lw / 2.0, y0, cx + lw / 2.0, y1);
                let radius = (sp.radius as f32 * s).min(lw / 2.0);
                self.renderer.fill_round(&r, radius, sp.color, a);
            }
            theme::SepShape::Dots => {
                let d = (sp.dot_size as f32 * s).max(1.0);
                let n = sp.dots.max(1);
                for k in 0..n {
                    let cy = y0 + (y1 - y0) * (k as f32 + 0.5) / n as f32;
                    self.renderer.fill_ellipse(cx, cy, d / 2.0, sp.color, a);
                }
            }
            theme::SepShape::Circle => {
                let d = (sp.circle as f32 * s).max(1.0);
                self.renderer.fill_ellipse(cx, (y0 + y1) / 2.0, d / 2.0, sp.color, a);
            }
            theme::SepShape::Blank => {}
        }
        self.renderer.reset_local();
    }

    /// アイコンの影がアイコンの外へはみ出す量。ぼかしは、拡大したアイコンでは同じ割合で大きくなる。
    fn shadow_reach(&self) -> f32 {
        let ic = &self.theme.icon;
        let grow = (self.geo.zoom / self.geo.icon.max(1.0)).max(1.0);
        (ic.shadow_blur as f32 * grow + ic.shadow_dx.abs().max(ic.shadow_dy.abs()) as f32) * self.mon.scale() + 2.0
    }

    /// アイコンの影のビットマップと、余白（画像の px）。
    pub(super) fn shadow_bitmap(&mut self, i: usize) -> Option<(ID2D1Bitmap, u32, u32)> {
        let ic = &self.theme.icon;
        // ぼかしは通常の大きさのときの px なので、画像の px に換算する
        let blur = crate::layout::icon_art_px(ic.shadow_blur, self.mon.scale(), self.icon_px as f32, self.geo.icon).round() as u32;
        let key = (ic.shadow_color, ic.shadow_op, blur);
        let gen = self.renderer.generation;
        let slot = self.slots.get_mut(i)?;
        // 大きさを変えている途中は、ぼかしだけの違いでは作り直さない
        let keep = self.icons_late && slot.shadow_key.is_some_and(|k| (k.0, k.1) == (key.0, key.1));
        if slot.shadow_key != Some(key) && !keep {
            slot.shadow_img = slot.img.as_ref().map(|img| icons::shadow_image(img, key.0, key.1 as f32 / 100.0, blur));
            slot.shadow_key = Some(key);
            slot.shadow_bmp = None;
        }
        if slot.shadow_bmp.is_none() || slot.shadow_gen != gen {
            let img = slot.shadow_img.as_ref()?;
            let bmp = self.renderer.create_bitmap(img);
            let slot = &mut self.slots[i];
            slot.shadow_bmp = bmp;
            slot.shadow_gen = self.renderer.generation;
        }
        let slot = &self.slots[i];
        let img = slot.shadow_img.as_ref()?;
        let src = slot.img.as_ref()?;
        Some((slot.shadow_bmp.clone()?, (img.w - src.w) / 2, src.w))
    }

    pub(super) fn sample_folder_index(&self) -> Option<usize> {
        sample_folder_index(&self.cfg.items)
    }

    pub(super) fn sample_folder_children(&self) -> Vec<usize> {
        sample_folder_children(&self.cfg.items)
    }

    pub(super) fn sample_items(&self) -> (Vec<SampleItem>, usize) {
        sample_items(&self.cfg.items)
    }

    /// 中身のあるフォルダが無いときの、見本のフォルダのアイコン（`sample_folder_children` をまとめたもの）。
    pub(super) fn sample_folder_slot(&mut self) -> IconSlot {
        let key = self.folder_key_now();
        if let Some((k, slot)) = self.sample_folder.take() {
            if k == key {
                return slot;
            }
        }
        let kids: Vec<Option<IconImage>> =
            self.sample_folder_children().into_iter().map(|i| self.slots.get(i).and_then(|s| s.img.clone())).collect();
        let img = self.compose_folder(&kids);
        IconSlot::new(img)
    }

    /// テーマエディタのプレビュー用に、ドックの見本を描く。見本は下のドックとして描く。
    /// フォルダと区切りを必ず含める。2 番目のアイコンにカーソルがあるものとして描く。拡大・ハイライト・ラベル・
    /// インジケーターを出すかは、実際のドックと同じ決め方（本体の設定、「テーマに従う」ならテーマの標準スタイル）。
    pub fn render_sample(&mut self) -> Option<Sample> {
        let s = self.mon.scale();
        let (img, at) = self.draw_sample(false)?;
        // 拡大したアイコンとラベルは上へ伸びるので、その分だけ下げて全体を中央に見せる
        let g = self.geo;
        let up = if self.zoom_on() { g.zoom - g.icon } else { 0.0 } + self.theme.label.size as f32 * 1.6 * s;
        Some(Sample { img, anchor: at.0, bias: (up / 2.0).round(), pad: 0.0 })
    }

    /// 見本のドックを描いて、画像と基準の点を返す。基準の点は、背景の中央（辺に沿った方向）で
    /// 通常の大きさのアイコンの中心の高さと、フォルダのアイコンの上端の外側（ポップアップの始まる点）。
    /// `open` ならフォルダを開いている状態（ズームとラベルなし）で描く。
    pub(super) fn draw_sample(&mut self, open: bool) -> Option<(IconImage, SampleAnchor)> {
        let s = self.mon.scale();
        let (entries, folder) = self.sample_items();
        let kinds: Vec<Kind> = entries
            .iter()
            .map(|e| match e {
                SampleItem::Sep => Kind::Sep,
                SampleItem::Slot(i) | SampleItem::Twin(i) => self.kind(*i, true),
                SampleItem::Blank => Kind::FULL,
            })
            .collect();
        let hover = if open { None } else { (0..entries.len()).filter(|i| !kinds[*i].is_sep()).nth(1) };

        let extra = self.theme_extra();
        let mut g = self.geo;
        g.side = Side::Bottom;
        g.centering = 0.5;
        g.base = RectF::new(0.0, 0.0, 4000.0, 2000.0);
        g.offset = 500.0;
        let zoom_t = if self.zoom_on() { 1.0 } else { 0.0 };
        let focus = hover.map(|h| g.base_center(&kinds, h));
        let lay = g.compute(&kinds, focus, zoom_t);

        let bar_uv = (lay.bar_u0.round(), lay.bar_u1.round(), lay.bar_v0.round(), lay.bar_v1.round());
        let bar = g.to_screen(bar_uv.0 - extra, bar_uv.1 + extra, bar_uv.2 - extra, bar_uv.3 + extra);
        let rects: Vec<RectF> = lay
            .slots
            .iter()
            .map(|sl| {
                if sl.sep {
                    g.to_screen(sl.u0, sl.u1(), bar_uv.2, bar_uv.3)
                } else {
                    let (a, b) = sl.image_u();
                    g.to_screen(a, b, lay.icon_v0, lay.icon_v0 + sl.size)
                }
            })
            .collect();

        let st = self.theme.label.clone();
        let title = match hover.map(|h| &entries[h]) {
            Some(SampleItem::Slot(i)) => self.cfg.items.get(*i).map(|it| it.title.clone()).filter(|t| !t.trim().is_empty()),
            _ => None,
        }
        .unwrap_or_else(|| "アイコン".into());
        let mut label = None;
        if let Some(h) = hover.filter(|_| self.labels_on()) {
            if let Some((tl, tw, th)) = self.renderer.label_layout(&title) {
                let (px, py) = if st.bg { (st.bg_pad_x as f32 * s, st.bg_pad_y as f32 * s) } else { (2.0, 2.0) };
                let (bw, bh) = (tw + px * 2.0, th + py * 2.0);
                let sl = lay.slots[h];
                let c = sl.center();
                let near = lay.icon_v0 + sl.size + st.gap as f32 * s;
                let r = g.to_screen(c - bw / 2.0, c + bw / 2.0, near, near + bh);
                let r = RectF::new(r.l.round(), r.t.round(), r.l.round() + bw, r.t.round() + bh);
                label = Some((tl, r, (r.l + px, r.t + py)));
            }
        }

        let ic = &self.theme.icon;
        let reach = if ic.shadow && ic.shadow_op > 0 {
            self.shadow_reach()
        } else {
            0.0
        };
        let ind_reach = if self.running_on() { self.indicator_reach() } else { 0.0 };
        let unit = self.cfg.icon_size.max(1) as f32;
        let mut bounds = bar.inflate(self.indicator_out());
        for (k, r) in rects.iter().enumerate() {
            let adj = match entries.get(k) {
                Some(SampleItem::Slot(i) | SampleItem::Twin(i)) => self.item_adj(*i),
                _ => IconAdjust::default(),
            };
            let a = r.adjusted(&adj, r.w() / unit);
            bounds = bounds.union(&r.union(&a).inflate(reach.max(ind_reach)));
        }
        if let Some((_, r, _)) = &label {
            let d = if st.shadow { st.shadow_dx.abs().max(st.shadow_dy.abs()) as f32 * s } else { 0.0 } + 2.0;
            bounds = bounds.union(&r.inflate(d));
        }
        let light = hover.filter(|_| self.highlight_on()).map(|h| self.highlight_rect(&g, &lay.slots[h], lay.icon_v0));
        if let Some(r) = &light {
            bounds = bounds.union(r);
        }
        let bounds = bounds.inflate(4.0);
        let (x0, y0) = (bounds.l.floor() as i32, bounds.t.floor() as i32);
        let (w, h) = (bounds.r.ceil() as i32 - x0, bounds.b.ceil() as i32 - y0);
        if w <= 0 || h <= 0 || w > 8192 || h > 4096 {
            return None;
        }

        // 見本のフォルダは、描く間だけスロットの末尾に置く
        let n = self.cfg.items.len();
        let extra_slot = self.slots.len() == n && entries.iter().any(|e| matches!(e, SampleItem::Slot(i) | SampleItem::Twin(i) if *i == n));
        if extra_slot {
            let slot = self.sample_folder_slot();
            self.slots.push(slot);
        }
        // 開いた状態の見本では、開いて見せるフォルダの中身を消す（設定でオンのとき）
        let eject_slot = match entries[folder] {
            SampleItem::Slot(i) if open && self.cfg.folder_eject => Some(i),
            _ => None,
        };
        if eject_slot.is_some() {
            self.ensure_empty_plate(Side::Bottom);
        }
        let saved = std::mem::replace(&mut self.geo, g);
        let mut out = None;
        if self.renderer.begin((x0, y0), w, h).is_ok() {
            self.draw_background(bar_uv);
            let front = self.theme.dock_highlight.front;
            if let Some(r) = light.filter(|_| !front) {
                self.renderer.highlight(&r, &self.theme.dock_highlight, false, 1.0, s);
            }
            for (k, r) in rects.iter().enumerate() {
                // 実際のドックと同じ不透明度（不透明なズームを含む）
                let op = self.icon_opacity(Some(k) == hover, lay.slots[k].size);
                match entries[k] {
                    SampleItem::Sep => {
                        let sl = lay.slots[k];
                        self.draw_separator((sl.u0, sl.u1(), bar_uv.2, bar_uv.3), 1.0);
                    }
                    SampleItem::Slot(i) => {
                        self.eject = eject_slot;
                        self.draw_icon(i, r, op);
                        self.eject = None;
                    }
                    SampleItem::Twin(i) => self.draw_icon(i, r, op),
                    SampleItem::Blank => self.draw_placeholder(r, op),
                }
            }
            if let Some(r) = light.filter(|_| front) {
                self.renderer.highlight(&r, &self.theme.dock_highlight, false, 1.0, s);
            }
            // インジケータの見た目も確かめられるように、先頭の 2 個を起動中として描く
            if self.running_on() {
                let show: Vec<(usize, usize, IconAdjust)> = (0..entries.len())
                    .filter(|k| !kinds[*k].is_sep())
                    .take(2)
                    .map(|k| match entries[k] {
                        SampleItem::Slot(i) | SampleItem::Twin(i) => (k, i, self.item_adj(i)),
                        _ => (k, usize::MAX, IconAdjust::default()),
                    })
                    .collect();
                self.draw_indicators(&lay, 0.0, &show);
            }
            if let Some((tl, r, (tx, ty))) = &label {
                self.renderer.draw_label(tl, r, *tx, *ty, &st, s);
            }
            if self.renderer.end() {
                out = self.renderer.pixels(w, h);
            }
        }
        self.geo = saved;
        if extra_slot {
            if let Some(slot) = self.slots.pop() {
                self.sample_folder = Some((self.folder_key_now(), slot));
            }
        }
        // ドック用の描画先を使ったので、次の描画で描き直す
        self.dirty = true;
        let (ox, oy) = (x0 as f32, y0 as f32);
        let center = ((lay.bar_u0 + lay.bar_u1) / 2.0 - ox, g.base.b - (lay.icon_v0 + g.icon / 2.0) - oy);
        let top = (lay.icon_v0 + g.icon).max(lay.bar_v1) + 6.0 * s;
        let mouth = (lay.slots[folder].center() - ox, g.base.b - top - oy);
        out.map(|img| (img, (center, mouth)))
    }

    /// アイテムごとのアイコンの調整（フォルダと区切りには無い）。
    pub(super) fn item_adj(&self, i: usize) -> IconAdjust {
        self.cfg.items.get(i).filter(|it| !it.folder && !it.separator).map(|it| it.adj).unwrap_or_default()
    }

    /// インジケータとアイコンの間がはみ出す量（スクリーン px）。描く範囲を決めるのに使う。
    pub(super) fn indicator_reach(&self) -> f32 {
        let ic = &self.theme.icon;
        (ic.ind_gap.max(0) + ic.ind_size) as f32 * self.mon.scale() + 2.0
    }

    /// ドックを基準にしたインジケーターが、背景からはみ出す量（スクリーン px）。
    fn indicator_out(&self) -> f32 {
        let ic = &self.theme.icon;
        if !self.running_on() || ic.ind_base != theme::IndBase::Dock {
            return 0.0;
        }
        let s = self.mon.scale();
        let inner = (ic.ind_edge + ic.ind_size) as f32 * s - self.geo.thickness();
        (-ic.ind_edge as f32 * s).max(inner).max(0.0) + 2.0
    }

    /// 起動中のアプリケーションのインジケータを描く。アイコン（調整を当てた、実際に描く矩形）か、
    /// ドックの背景の、画面の縁側の端から、テーマの距離だけ離して置く。跳ねる動きには付いていかない。
    /// `items` は（配置の番号, アイコンのスロットの番号, アイコンの調整）。
    pub(super) fn draw_indicators(&self, lay: &Layout, shift: f32, items: &[(usize, usize, IconAdjust)]) {
        let s = self.mon.scale();
        let ic = &self.theme.icon;
        let d = (ic.ind_size as f32 * s).max(2.0);
        let a = ic.ind_op as f32 / 100.0;
        let gap = ic.ind_gap as f32 * s + d / 2.0;
        let v0 = lay.icon_v0 + shift;
        for (i, src, adj) in items {
            let Some(sl) = lay.slots.get(*i) else { continue };
            if ic.ind_base == theme::IndBase::Dock {
                // 背景を描く位置と同じ丸め方にして、背景との間隔をそろえる
                let v = (lay.bar_v0 + shift).round() + ic.ind_edge as f32 * s;
                let r = self.geo.to_screen(sl.center() - d / 2.0, sl.center() + d / 2.0, v, v + d);
                self.renderer.fill_ellipse((r.l + r.r) / 2.0, (r.t + r.b) / 2.0, d / 2.0, ic.ind_color, a);
                continue;
            }
            let (a0, a1) = sl.image_u();
            let r = self.geo.to_screen(a0, a1, v0, v0 + sl.size);
            let r = r.adjusted(adj, r.w() / (self.cfg.icon_size.max(1) as f32));
            // 画像の透明な余白を除いた、見えている部分を基準にする
            let r = match self.slots.get(*src).and_then(|s| s.opaque) {
                Some((l, t, rr, b)) => RectF::new(r.l + r.w() * l, r.t + r.h() * t, r.l + r.w() * rr, r.t + r.h() * b),
                None => r,
            };
            let (cx, cy) = ((r.l + r.r) / 2.0, (r.t + r.b) / 2.0);
            let (x, y) = match self.geo.side {
                Side::Bottom => (cx, r.b + gap),
                Side::Top => (cx, r.t - gap),
                Side::Left => (r.l - gap, cy),
                Side::Right => (r.r + gap, cy),
            };
            self.renderer.fill_ellipse(x, y, d / 2.0, ic.ind_color, a);
        }
    }

    /// テーマエディタのプレビュー用に、開いたフォルダの見本を、ドックの見本のフォルダの上に描く。
    /// ドックの見本と同じフォルダ（`sample_folder_index`）を使い、無ければ見本のフォルダの中身で描く。
    /// `with_title` が false なら、フォルダ名が空欄のフォルダとして描く。`trans` は「透明効果」がオンの見え方か。
    pub fn render_folder_sample(&mut self, view: crate::config::FolderView, with_title: bool, trans: bool) -> Option<Sample> {
        let s = self.mon.scale();
        let (title, items) = match self.sample_folder_index() {
            Some(i) => {
                let it = &self.cfg.items[i];
                let kids = self.slots.get(i).map(|sl| sl.kids.clone()).unwrap_or_default();
                (it.title.clone(), it.children.iter().enumerate().map(|(k, c)| (c.clone(), kids.get(k).cloned().flatten())).collect())
            }
            None => {
                let items: Vec<(Item, Option<IconImage>)> = self
                    .sample_folder_children()
                    .into_iter()
                    .map(|i| (self.cfg.items[i].clone(), self.slots.get(i).and_then(|sl| sl.img.clone())))
                    .collect();
                ("フォルダ".to_string(), items)
            }
        };
        if items.is_empty() {
            return self.render_sample();
        }
        // 見本のフォルダに名前が無くても、フォルダ名ありの見本は「フォルダ」で描く
        let title = match (with_title, title.trim().is_empty()) {
            (false, _) => String::new(),
            (true, true) => "フォルダ".to_string(),
            (true, false) => title,
        };
        let (bg_img, tail_img) = self.folder_images(view);
        let args = folder::Args {
            folder: usize::MAX,
            title,
            view,
            items,
            anchor: folder::Anchor { side: Side::Bottom, u: 0.0, edge: 0.0, mon: RectF::default(), work: RectF::default() },
            theme: self.theme.clone(),
            icon: (self.cfg.icon_size as f32 * s).round(),
            label_px: self.theme.label.size as f32 * s,
            scale: s,
            dock: self.hwnd,
            bg_img,
            tail_img,
            line_img: self.title_line_image(view),
            dock_above: self.dock_above(),
            backdrop_ms: (0, 0),
        };
        let (popup, at, nominal) = folder::render_preview(args, Some(0))?;
        let (mut dock, (_, mut mouth)) = self.draw_sample(true)?;
        let mut pad = 0.0;
        // 画面全体の背景の下になる設定なら、ドックにも背景の色とぼかしをかける
        let fo = self.theme.folder.style(view);
        if view == crate::config::FolderView::Grid && fo.backdrop && !self.dock_above() {
            let blur = fo.backdrop_blur && trans;
            // ぼかしの強さは、プレビュー欄の模様と同じ
            let r = if blur { (12.0 * s).round() as usize } else { 0 };
            let (img, m) = crate::icons::under_sheet(&dock, fo.backdrop_color, fo.backdrop_opacity(blur) as f32 / 100.0, r);
            (dock, mouth, pad) = (img, (mouth.0 + m, mouth.1 + m), m);
        }
        let (img, org) = overlay(&dock, mouth, &popup, at);
        // フォルダの口を基準に、既定の見た目のポップアップとドックを合わせた高さが中央に来るようにする
        let below = self.geo.icon + 14.0 * s;
        Some(Sample { img, anchor: org, bias: ((nominal - below) / 2.0).round(), pad })
    }

    pub(super) fn draw_placeholder(&self, r: &RectF, opacity: f32) {
        let rr = r.inflate(-r.w() * 0.08);
        self.renderer.fill_round(&rr, rr.w() * 0.2, 0x6C7A96, 0.9 * opacity);
        self.renderer.stroke_round(&rr, rr.w() * 0.2, 0xFFFFFF, 0.5 * opacity, self.mon.scale().max(1.0));
        self.renderer.fill_ellipse(rr.l + rr.w() / 2.0, rr.t + rr.h() / 2.0, rr.w() * 0.15, 0xFFFFFF, 0.8 * opacity);
    }

    /// 中身を描かないフォルダの台を用意しておく（描画を始める前に呼ぶ）。
    pub(super) fn ensure_empty_plate(&mut self, side: Side) {
        let fo = &self.theme.folder;
        let key = format!("{}{:?}", self.folder_key_now(), (fo.mark, fo.mark_color, fo.mark_op, fo.mark_size, &fo.mark_image, &self.theme.name, side));
        if self.empty_plate.as_ref().map(|(k, _)| *k != key).unwrap_or(true) {
            let img = self.compose_open_folder(side);
            self.empty_plate = Some((key, IconSlot::new(img)));
        }
    }

    pub(super) fn draw_icon(&mut self, i: usize, r: &RectF, opacity: f32) {
        // 開いているフォルダは、中身の無い台で描く
        if self.eject == Some(i) && i < self.slots.len() {
            if let Some((key, plate)) = self.empty_plate.take() {
                let real = std::mem::replace(&mut self.slots[i], plate);
                self.eject = None;
                self.draw_icon(i, r, opacity);
                self.eject = Some(i);
                let plate = std::mem::replace(&mut self.slots[i], real);
                self.empty_plate = Some((key, plate));
                return;
            }
        }
        // アイテムごとのアイコンの調整
        let adj = self.cfg.items.get(i).filter(|it| !it.folder && !it.separator).map(|it| it.adj).unwrap_or_default();
        let adjusted = r.adjusted(&adj, r.w() / (self.cfg.icon_size.max(1) as f32));
        let r = &adjusted;
        let ic = self.theme.icon.clone();
        if ic.shadow && ic.shadow_op > 0 {
            if let Some((bmp, pad, src_w)) = self.shadow_bitmap(i) {
                let s = self.mon.scale();
                let (du, dv) = (ic.shadow_dx as f32 * s, ic.shadow_dy as f32 * s);
                // dv は正で画面の縁側
                let (dx, dy) = match self.geo.side {
                    Side::Bottom => (du, dv),
                    Side::Top => (du, -dv),
                    Side::Left => (-dv, du),
                    Side::Right => (dv, du),
                };
                let e = pad as f32 * r.w() / src_w.max(1) as f32;
                self.renderer.draw_bitmap(&bmp, &r.inflate(e).offset(dx, dy), opacity);
            }
        }
        match self.icon_bitmap_sized(i, r.w()) {
            Some(bmp) => self.renderer.draw_bitmap(&bmp, r, opacity),
            None => self.draw_placeholder(r, opacity), // アイコンが取れないときの代わり
        }
    }
}
