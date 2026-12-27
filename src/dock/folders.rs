//! ドック：起動中のアプリケーションとフォルダ

#[allow(unused_imports)]
use super::*;

impl Dock {
    // ---- 起動中のアプリケーション ----

    /// アイテムの並びが変わっていれば、起動中の判定対象を作り直す。
    pub(super) fn ensure_targets(&mut self) {
        let mut key = String::new();
        for it in &self.cfg.items {
            key.push_str(&it.path);
            key.push('\n');
            for c in &it.children {
                key.push_str(&c.path);
                key.push('\t');
            }
        }
        key.push_str(if self.cfg.skip_fullscreen_scan { "\x01" } else { "\x00" });
        if key != self.targets_key || self.targets.len() != self.cfg.items.len() {
            self.targets = self
                .cfg
                .items
                .iter()
                .map(|it| if it.folder { it.children.iter().map(running::target_of).collect() } else { vec![running::target_of(it)] })
                .collect();
            self.targets_key = key;
            self.scan_policy = running::ScanPolicy::from_targets(self.targets.iter().flatten(), self.cfg.skip_fullscreen_scan);
            // 問い合わせる相手が変わったので、覚えているプロセスの情報は捨てる
            self.proc_cache.clear();
        }
    }

    /// 起動中のウィンドウを探すときの、問い合わせる相手の決め方。
    pub fn scan_policy(&mut self) -> running::ScanPolicy {
        self.ensure_targets();
        self.scan_policy.clone()
    }

    /// 画面のウィンドウを調べて、インジケータを更新する（1 秒おき）。
    pub(super) fn update_running(&mut self) {
        self.last_scan = Some(Instant::now());
        self.ensure_targets();
        // ふだんはウィンドウのイベント（SCAN_TIMER_ID）で調べ直す。念のため 30 秒ごとにも調べる
        let wins = running::scan_with(&mut self.proc_cache, &self.scan_policy);
        let now: Vec<bool> = self.targets.iter().map(|ts| ts.iter().any(|t| !running::windows_of(t, &wins).is_empty())).collect();
        if now != self.running {
            self.running = now;
            self.dirty = true;
        }
    }

    // ---- フォルダ ----

    /// フォルダのアイコンを作る（台の上に、中身の先頭 4 個を 2x2 で並べる）。
    pub(super) fn compose_folder(&mut self, kids: &[Option<IconImage>]) -> Option<IconImage> {
        self.compose_tile(kids, None)
    }

    /// 開いている間のフォルダのアイコンを作る（中身の代わりに、テーマで決めた矢印か画像を出す）。矢印は `side` の縁を向く。
    pub(super) fn compose_open_folder(&mut self, side: Side) -> Option<IconImage> {
        self.compose_tile(&[], Some(side))
    }

    fn compose_tile(&mut self, kids: &[Option<IconImage>], open: Option<Side>) -> Option<IconImage> {
        let px = self.icon_px.max(16) as i32;
        let f = px as f32;
        let fo = self.theme.folder.clone();
        let mark = open.filter(|_| fo.mark_op > 0).map(|side| (fo.mark, side));
        let mark_img = if matches!(mark, Some((theme::OpenMark::Image, _))) { self.theme_file(&fo.mark_image) } else { None };
        self.renderer.begin((0, 0), px, px).ok()?;
        // 台。大きさ・余白・間隔はアイコンの枠に対する %、縁取りの太さは通常の大きさのときの px（96DPI 基準）
        let border = crate::layout::icon_art_px(fo.plate_border_w, self.mon.scale(), f, self.geo.icon);
        let pct = |v: i32| v as f32 / 100.0;
        let inset = f * (1.0 - pct(fo.plate_size)) / 2.0;
        let plate = RectF::new(0.0, 0.0, f, f).inflate(-inset);
        let radius = plate.w() * pct(fo.plate_radius);
        let r = &self.renderer;
        if fo.plate_grad {
            r.fill_round_linear(&plate, radius, (0.0, plate.t), fo.plate, pct(fo.plate_op), (0.0, plate.b), fo.plate2, pct(fo.plate2_op));
        } else if fo.plate_op > 0 {
            r.fill_round(&plate, radius, fo.plate, pct(fo.plate_op));
        }
        let bw = if fo.plate_border_op > 0 { border } else { 0.0 };
        if fo.plate_gloss && fo.plate_gloss_op > 0 {
            // 上半分に、上から消えていくハイライト
            let band = RectF::new(plate.l + bw, plate.t + bw, plate.r - bw, plate.t + plate.h() * 0.5);
            if !band.is_empty() {
                let ga = pct(fo.plate_gloss_op);
                r.fill_round_linear(&band, (radius - bw).max(0.0), (0.0, band.t), 0xFFFFFF, ga, (0.0, band.b), 0xFFFFFF, 0.0);
            }
        }
        if bw > 0.0 {
            r.stroke_round(&plate, radius, fo.plate_border, pct(fo.plate_border_op), bw);
        }
        let pad = f * pct(fo.plate_pad);
        let gap = f * pct(fo.plate_gap);
        let cell = (plate.w() - pad * 2.0 - gap) / 2.0;
        for (k, img) in kids.iter().take(4).enumerate() {
            let Some(img) = img else { continue };
            // 小さく並べるので、先に高品質に縮小しておく
            let small = icons::resized(img, cell.round().max(1.0) as u32);
            let Some(bmp) = self.renderer.create_bitmap(&small) else { continue };
            let x = plate.l + pad + (k % 2) as f32 * (cell + gap);
            let y = plate.t + pad + (k / 2) as f32 * (cell + gap);
            self.renderer.draw_bitmap(&bmp, &RectF::new(x, y, x + cell, y + cell), 1.0);
        }
        let size = plate.w() * pct(fo.mark_size);
        let (cx, cy) = ((plate.l + plate.r) / 2.0, (plate.t + plate.b) / 2.0);
        match mark {
            Some((theme::OpenMark::Arrow, side)) => {
                // 底辺が size、高さがその 6 割の三角
                let (w, h) = (size / 2.0, size * 0.3);
                let pts = [(-w, -h), (w, -h), (0.0, h)].map(|(x, y)| match side {
                    Side::Bottom => (cx + x, cy + y),
                    Side::Top => (cx + x, cy - y),
                    Side::Left => (cx - y, cy + x),
                    Side::Right => (cx + y, cy + x),
                });
                self.renderer.fill_polygon(&pts, fo.mark_color, pct(fo.mark_op));
            }
            Some((theme::OpenMark::Image, _)) => {
                let small = mark_img.map(|i| icons::resized(&i, size.round().max(1.0) as u32));
                if let Some(bmp) = small.and_then(|i| self.renderer.create_bitmap(&i)) {
                    let h = size / 2.0;
                    self.renderer.draw_bitmap(&bmp, &RectF::new(cx - h, cy - h, cx + h, cy + h), pct(fo.mark_op));
                }
            }
            _ => {}
        }
        // ドック用の描画先を使ったので、次の描画で描き直す
        self.dirty = true;
        if !self.renderer.end() {
            return None;
        }
        self.renderer.pixels(px, px)
    }

    /// フォルダのアイコンの見た目を決める台の設定（前と違えば、アイコンを作り直す）。
    pub(super) fn folder_key_now(&self) -> String {
        let fo = &self.theme.folder;
        format!(
            "{:?}",
            (
                (fo.plate, fo.plate_op, fo.plate_grad, fo.plate2, fo.plate2_op),
                (fo.plate_radius, fo.plate_size, fo.plate_pad, fo.plate_gap),
                (fo.plate_border, fo.plate_border_op, fo.plate_border_w, fo.plate_gloss, fo.plate_gloss_op),
                self.geo.icon.round() as i32,
            )
        )
    }

    /// テーマ（台の色）が変わったときに、フォルダのアイコンを作り直す。
    pub(super) fn recompose_folders(&mut self) {
        for i in 0..self.slots.len() {
            if self.cfg.items.get(i).map(|it| it.folder).unwrap_or(false) {
                let kids = std::mem::take(&mut self.slots[i].kids);
                let img = self.compose_folder(&kids);
                let s = &mut self.slots[i];
                s.kids = kids;
                s.opaque = img.as_ref().and_then(|i| i.opaque_bounds());
                s.img = img;
                s.small_img = None;
                s.small_bmp = None;
                s.bmp = None;
                s.shadow_key = None;
                s.shadow_bmp = None;
            }
        }
        self.folder_key = self.folder_key_now();
    }

    /// アイテムの並びや中身を変えたあと: アイコンを読み直して保存・反映する。
    pub(super) fn items_changed(&mut self) {
        self.reload_icons();
        self.save();
        self.apply_config();
    }

    /// 検証用: ズームしていないときの各アイコンの中心（スクリーン座標）をログに書く。
    pub fn dump_layout(&self) {
        let base = self.geo.compute(&self.kinds(), None, 0.0);
        for (i, sl) in base.slots.iter().enumerate() {
            let r = self.geo.to_screen(sl.u0, sl.u0 + sl.size, base.icon_v0, base.icon_v0 + sl.size);
            crate::log!("layout {} {} {} {}", i, ((r.l + r.r) / 2.0).round(), ((r.t + r.b) / 2.0).round(), sl.size.round());
        }
    }

    /// 開いたフォルダの背景の画像と、9 分割の吹き出しのしっぽの画像（画像の背景のときだけ）。
    pub(super) fn folder_images(&mut self, view: FolderView) -> (Option<IconImage>, Option<IconImage>) {
        let st = self.theme.folder.style(view).clone();
        if view == FolderView::List || st.bg == theme::PanelBg::Shape {
            return (None, None);
        }
        let bg = self.theme_file(&st.image);
        let tail = if view == FolderView::Balloon && st.bg == theme::PanelBg::Slice { self.theme_file(&st.tail) } else { None };
        (bg, tail)
    }

    /// フォルダ名の飾り線の画像（縦に展開や、設定していないときは None）。
    pub(super) fn title_line_image(&mut self, view: FolderView) -> Option<IconImage> {
        if view == FolderView::List {
            return None;
        }
        let f = self.theme.folder.style(view).title_line.clone();
        self.theme_file(&f)
    }

    /// テーマのフォルダにある画像を読む（読んだものは覚えておく）。絶対パスならそのまま。
    pub(super) fn theme_file(&mut self, f: &str) -> Option<IconImage> {
        let f = f.trim();
        if f.is_empty() {
            return None;
        }
        let p = std::path::Path::new(f);
        let path = if p.is_absolute() { p.to_path_buf() } else { self.themes_dir.join(&self.theme.name).join(p) };
        if let Some((_, _, img)) = self.file_cache.iter().find(|(q, _, _)| *q == path) {
            return Some(img.clone());
        }
        let stamp = icons::stamp(&path);
        let Some(img) = icons::decode_file(&self.wic, &path.to_string_lossy()) else {
            crate::log!("テーマの画像を読めません: {}", path.display());
            return None;
        };
        self.file_cache.push((path, stamp, img.clone()));
        if self.file_cache.len() > 6 {
            self.file_cache.remove(0);
        }
        Some(img)
    }

    /// フォルダを開く（ポップアップを出す）。
    pub fn open_folder(&mut self, i: usize) {
        // 空のフォルダは、どの形式でも開かない
        let Some(it) = self.cfg.items.get(i).filter(|it| it.folder && !it.children.is_empty()).cloned() else { return };
        let kinds = self.kinds();
        let base = self.geo.compute(&kinds, None, 0.0);
        let Some(sl) = base.slots.get(i).copied() else { return };
        let g = self.geo;
        let s = self.mon.scale();
        // 開いている間はズームを止めるので、通常の大きさのアイコンのすぐ外から出す
        let v = (base.icon_v0 + g.icon).max(base.bar_v1) + 6.0 * s;
        let edge = match g.side {
            Side::Bottom => g.base.b - v,
            Side::Top => g.base.t + v,
            Side::Left => g.base.l + v,
            Side::Right => g.base.r - v,
        };
        let kids = self.slots.get(i).map(|sl| sl.kids.clone()).unwrap_or_default();
        let items = it.children.iter().enumerate().map(|(k, c)| (c.clone(), kids.get(k).cloned().flatten())).collect();
        let (bg_img, tail_img) = self.folder_images(self.folder_view());
        folder::open(folder::Args {
            folder: i,
            title: it.title.clone(),
            view: self.folder_view(),
            items,
            anchor: folder::Anchor { side: g.side, u: sl.center(), edge, mon: rect_f(&self.mon.rect), work: rect_f(&self.mon.work) },
            theme: self.theme.clone(),
            icon: (self.cfg.icon_size as f32 * s).round(),
            label_px: self.theme.label.size as f32 * s,
            scale: s,
            dock: self.hwnd,
            bg_img,
            tail_img,
            line_img: self.title_line_image(self.folder_view()),
            dock_above: self.dock_above(),
            backdrop_ms: (self.cfg.backdrop_in_ms, self.cfg.backdrop_out_ms),
        });
        // 開いたフォルダの台から中身を消すため、ズームやインジケータに変化がなくても描き直す
        self.dirty = true;
        self.set_fast(true);
    }

    /// フォルダのクリック。直前のクリックで同じフォルダを閉じたなら開き直さない。
    pub fn toggle_folder(&mut self, i: usize) {
        if self.suppress_open.take() == Some(i) {
            return;
        }
        self.open_folder(i);
    }

    /// フォルダの中身をドックへ出す（フォルダのすぐ後ろ）。フォルダが残れば true。
    pub fn folder_take_out(&mut self, fi: usize, ci: usize) -> bool {
        let Some(f) = self.cfg.items.get_mut(fi).filter(|f| f.folder) else { return false };
        if ci >= f.children.len() {
            return false;
        }
        let it = f.children.remove(ci);
        let empty = f.children.is_empty();
        crate::log!("フォルダから出す: {}", it.title);
        self.cfg.items.insert(fi + 1, it);
        if empty {
            self.cfg.items.remove(fi);
        }
        self.items_changed();
        !empty
    }

    /// フォルダの中身を削除する。フォルダが残れば true。
    pub fn folder_remove_child(&mut self, fi: usize, ci: usize) -> bool {
        let Some(f) = self.cfg.items.get_mut(fi).filter(|f| f.folder) else { return false };
        if ci >= f.children.len() {
            return false;
        }
        let it = f.children.remove(ci);
        let empty = f.children.is_empty();
        crate::log!("フォルダの中身を削除: {}", it.title);
        if empty {
            self.cfg.items.remove(fi);
        }
        self.items_changed();
        !empty
    }

    /// フォルダを解除して、中身をその位置に並べる。
    pub fn dissolve_folder(&mut self, fi: usize) {
        let Some(f) = self.cfg.items.get(fi).filter(|f| f.folder).cloned() else { return };
        crate::log!("フォルダを解除: {}", f.title);
        self.cfg.items.remove(fi);
        for (k, c) in f.children.into_iter().enumerate() {
            self.cfg.items.insert(fi + k, c);
        }
        self.items_changed();
    }

    pub fn rename_folder(&mut self, fi: usize, name: &str) {
        if let Some(f) = self.cfg.items.get_mut(fi).filter(|f| f.folder) {
            f.title = name.to_string();
            self.save();
            self.dirty = true;
        }
    }

    /// d 番目のアイテムを k 番目に重ねる。k がフォルダなら中に入れ、そうでなければ 2 つでフォルダを作る。
    pub(super) fn merge_items(&mut self, d: usize, k: usize) {
        let n = self.cfg.items.len();
        if d == k || d >= n || k >= n {
            return;
        }
        let it = self.cfg.items.remove(d);
        let k = if d < k { k - 1 } else { k };
        if self.cfg.items[k].folder {
            crate::log!("フォルダに入れる: {} → {}", it.title, self.cfg.items[k].title);
            self.cfg.items[k].children.push(it);
        } else {
            let target = self.cfg.items.remove(k);
            crate::log!("フォルダを作る: {} + {}", target.title, it.title);
            let f = Item { title: "フォルダ".into(), folder: true, children: vec![target, it], ..Default::default() };
            self.cfg.items.insert(k, f);
        }
        self.items_changed();
    }
}
