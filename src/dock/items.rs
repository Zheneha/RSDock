//! ドック：マウスの操作とアイテムの追加・削除・アイコンの読み込み

#[allow(unused_imports)]
use super::*;

impl Dock {
    pub fn hit_index(&self, x: i32, y: i32) -> Option<usize> {
        let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
        // ハイライトが出ている間は、アイコンの周りの余白も、光っている範囲なら押せるようにする
        self.icon_rects.iter().position(|r| r.contains(fx, fy)).or_else(|| self.light_rect.filter(|(_, r)| r.contains(fx, fy)).map(|l| l.0))
    }

    pub fn on_lbutton_down(&mut self) {
        let (x, y) = system::message_pos();
        // フォルダが開いていれば閉じる（同じフォルダを押したなら、離しても開き直さない）
        self.suppress_open = folder::open_index();
        if self.suppress_open.is_some() {
            folder::close();
        }
        if let Some(i) = self.hit_index(x, y) {
            self.press = Some(Press { idx: i, x, y });
            // カーソルが止まっていると描画を休んでいるので、押した見た目を出すために起こす
            self.set_fast(true);
            unsafe { SetCapture(self.hwnd) };
        }
    }

    pub fn on_mouse_move(&mut self) {
        // 何もしていない間はタイマーを長くしているので、カーソルが乗ったらすぐ短くする
        if !self.fast {
            self.set_fast(true);
        }
        let (x, y) = system::cursor();
        if let (Some(p), None) = (&self.press, self.drag) {
            let moved = (x - p.x).abs() > DRAG_THRESHOLD || (y - p.y).abs() > DRAG_THRESHOLD;
            // 処理が遅れてもうボタンが離れているなら、ただのクリックなのでドラッグにしない
            if moved && !self.cfg.lock_items && system::button_down() {
                self.drag = Some(p.idx);
                self.set_fast(true);
            }
        }
        // 描くのは次の画面の更新（tick）でまとめて行う
    }

    pub(super) fn move_item(&mut self, from: usize, to: usize) {
        let it = self.cfg.items.remove(from);
        self.cfg.items.insert(to, it);
        let s = self.slots.remove(from);
        self.slots.insert(to, s);
        // 起動中の印もアイテムと一緒に動かす
        if from < self.running.len() {
            let r = self.running.remove(from);
            self.running.insert(to.min(self.running.len()), r);
        }
    }

    /// 起動中の印の並びに、`at` の位置で空きを入れる／取り除く（アイテムの番号とそろえる）。
    fn running_insert(&mut self, at: usize) {
        if at <= self.running.len() && !self.running.is_empty() {
            self.running.insert(at, false);
        }
    }

    fn running_remove(&mut self, at: usize) {
        if at < self.running.len() {
            self.running.remove(at);
        }
    }

    pub(super) fn update_drag(&mut self) {
        let Some(d) = self.drag else { return };
        let (u, v) = self.geo.to_uv(self.cursor.0 as f32, self.cursor.1 as f32);
        let v = v - self.shift();
        let lay = self.layout();
        // 別のアイコンの中央付近に止めると、離したときにフォルダにまとめる（その間は並べ替えない）
        let can_merge = !self.cfg.lock_items && self.cfg.items.get(d).map(|it| !it.separator && !it.folder).unwrap_or(false);
        let over = if can_merge && v <= lay.far_v() + 8.0 {
            lay.slots.iter().enumerate().find(|(k, s)| *k != d && !s.sep && (u - s.center()).abs() < s.len * 0.3).map(|(k, _)| k)
        } else {
            None
        };
        if let Some(k) = over {
            if self.merge.map(|(t, _)| t) != Some(k) {
                self.merge = Some((k, Instant::now()));
                self.merge_armed = false;
                self.dirty = true;
            }
            return;
        }
        if self.merge.take().is_some() {
            self.merge_armed = false;
            self.dirty = true;
        }
        let j = lay.insert_index(u, Some(d)).min(self.cfg.items.len().saturating_sub(1));
        if j != d {
            self.with_slide(|me| me.move_item(d, j));
            self.drag = Some(j);
        }
    }

    /// 左ボタンを離した。起動するアイテムの番号を返す（起動は借用の外で行う）。
    pub fn on_lbutton_up(&mut self) -> Option<usize> {
        let (x, y) = system::message_pos();
        if let Some(d) = self.drag.take() {
            self.press = None;
            let merge = self.merge.take();
            let armed = std::mem::take(&mut self.merge_armed);
            if let (Some((k, _)), true) = (merge, armed) {
                self.merge_items(d, k);
                return None;
            }
            let (u, v) = self.geo.to_uv(x as f32, y as f32);
            let lay = self.layout();
            let margin = self.geo.icon;
            let v = v - self.shift();
            let inside = u >= lay.bar_u0 - margin
                && u <= lay.bar_u1 + margin
                && v >= lay.bar_v0.min(0.0) - margin
                && v <= lay.far_v() + margin;
            if !inside && !self.cfg.lock_items && d < self.cfg.items.len() {
                // RocketDock と同じく、ドックの外へドラッグして離すと削除する
                crate::log!("アイテムを削除: {}", self.cfg.items[d].title);
                self.with_slide(|me| {
                    me.cfg.items.remove(d);
                    me.slots.remove(d);
                    me.running_remove(d);
                });
            }
            self.save();
            self.dirty = true;
            self.render();
            return None;
        }
        let p = self.press.take()?;
        self.set_fast(true);
        if self.hit_index(x, y) == Some(p.idx) {
            Some(p.idx)
        } else {
            None
        }
    }

    pub fn cancel_press(&mut self) {
        self.merge = None;
        self.merge_armed = false;
        if self.drag.take().is_some() {
            self.save();
        }
        self.press = None;
        self.dirty = true;
    }

    /// `at` の位置にアイテムを入れる。
    pub fn insert_items(&mut self, at: usize, items: Vec<Item>) {
        let at = at.min(self.cfg.items.len());
        for (k, item) in items.into_iter().enumerate() {
            let slot = self.icon_slot(&item);
            crate::log!("アイテムを追加: {} ({})", item.title, item.path);
            self.cfg.items.insert(at + k, item);
            self.slots.insert(at + k, slot);
            self.running_insert(at + k);
        }
        self.save();
        self.apply_config();
        self.dirty = true;
        self.render();
    }

    /// アイテムのアイコンを読んで、スロットにする。
    pub(super) fn icon_slot(&self, item: &Item) -> IconSlot {
        let mut s = IconSlot::new(self.load_icon(item));
        // 切り取りが効いているときだけ、絵の形に合わせて幅を詰める
        if s.img.is_some() && !item.crop.is_default() && !self.uses_theme_icon(item) {
            s.shape = item.crop.shape();
        }
        s
    }

    /// アイテムのアイコンを読む（ごみ箱は空／いっぱい、ドックの設定は歯車）。
    /// アイコンを設定していなければ、テーマのアイコン（[Icons]）を先に探す。
    pub(super) fn load_icon(&self, item: &Item) -> Option<IconImage> {
        if item.icon.trim().is_empty() {
            if let Some(p) = self.theme_icon(item) {
                if let Some(img) = icons::load(&self.wic, &Item { icon: p.to_string_lossy().into_owned(), ..Default::default() }, self.icon_px) {
                    return Some(img);
                }
            }
            if crate::sysint::is_recycle_bin(&item.path) {
                let spec = crate::sysint::recycle_icon(self.recycle_full.unwrap_or_else(crate::sysint::recycle_full));
                return icons::load(&self.wic, &Item { icon: spec, crop: item.crop, ..Default::default() }, self.icon_px);
            }
            if item.path.trim().eq_ignore_ascii_case(crate::config::DOCK_SETTINGS_PATH) {
                return icons::load(&self.wic, &Item { path: "ms-settings:".into(), crop: item.crop, ..Default::default() }, self.icon_px);
            }
        }
        icons::load(&self.wic, item, self.icon_px)
    }

    /// フォルダの中のアイテムのアイコン（テーマのアイコンも探す）。
    pub(super) fn load_icon_px(&self, item: &Item, px: u32) -> Option<IconImage> {
        if item.icon.trim().is_empty() {
            if let Some(p) = self.theme_icon(item) {
                if let Some(img) = icons::load(&self.wic, &Item { icon: p.to_string_lossy().into_owned(), ..Default::default() }, px) {
                    return Some(img);
                }
            }
        }
        icons::load(&self.wic, item, px)
    }

    /// アイテムに、テーマのアイコンが使われるか（切り取りは効かない）。
    pub fn uses_theme_icon(&self, item: &Item) -> bool {
        item.icon.trim().is_empty() && self.theme_icon(item).is_some()
    }

    /// テーマのアイコンの表から、アイテムに当てるアイコンを探す。
    pub(super) fn theme_icon(&self, item: &Item) -> Option<PathBuf> {
        if self.theme.icons.is_empty() {
            return None;
        }
        let path = item.path.trim();
        let mut keys = Vec::new();
        if crate::sysint::is_recycle_bin(path) {
            let full = self.recycle_full.unwrap_or(false);
            if full {
                keys.push("recyclefull".to_string());
            }
            keys.push("recycle".to_string());
        } else if path.eq_ignore_ascii_case(crate::config::DOCK_SETTINGS_PATH) {
            keys.push("settings".to_string());
        } else if !path.is_empty() {
            keys.push(path.to_ascii_lowercase());
            let expanded = icons::expand_env(path);
            let p = std::path::Path::new(&expanded);
            if let Some(n) = p.file_name().and_then(|n| n.to_str()) {
                keys.push(n.to_ascii_lowercase());
            }
            // ショートカットは、指している先のファイル名でも探す
            if p.extension().and_then(|e| e.to_str()).map(|e| e.eq_ignore_ascii_case("lnk")).unwrap_or(false) {
                let target = crate::shellitem::resolve(path);
                if let Some(n) = std::path::Path::new(&target).file_name().and_then(|n| n.to_str()) {
                    keys.push(n.to_ascii_lowercase());
                }
            }
        }
        self.theme.icon_for(&self.themes_dir, &keys)
    }

    /// プロパティで変えたアイテムを反映して保存する。
    pub fn update_item(&mut self, addr: crate::props::Addr, item: Item) {
        match addr {
            crate::props::Addr::Dock(i) if i < self.cfg.items.len() => {
                self.cfg.items[i] = item;
                self.slots[i] = self.icon_slot(&self.cfg.items[i]);
                self.save();
                self.apply_config();
                self.dirty = true;
            }
            crate::props::Addr::Child(f, k) => {
                if let Some(ch) = self.cfg.items.get_mut(f).and_then(|it| it.children.get_mut(k)) {
                    *ch = item;
                    self.items_changed();
                }
            }
            _ => {}
        }
        self.last_scan = None;
    }

    /// 表示を切り替える（ホットキー、タスクトレイのメニュー）
    pub fn toggle_visible(&mut self) {
        if self.full_hidden {
            // 見えないまま切り替わって、全画面が終わっても戻らなくなるのを防ぐ
            crate::log!("表示の切り替え: 全画面の間なので何もしない");
            return;
        }
        self.user_hidden = !self.user_hidden;
        crate::log!("表示の切り替え: {}", if self.user_hidden { "隠す" } else { "表示" });
        if self.user_hidden {
            folder::close();
            self.hide_window();
        } else {
            self.reveal = 1.0;
            self.apply_zorder();
            self.dirty = true;
            self.render();
        }
    }

    /// ごみ箱の空／いっぱいが変わったら、ごみ箱のアイコンを読み直す（1.5 秒おき）。
    pub(super) fn update_recycle(&mut self) {
        self.last_recycle = Some(Instant::now());
        let has = self.cfg.items.iter().any(|it| crate::sysint::is_recycle_bin(&it.path) || it.children.iter().any(|c| crate::sysint::is_recycle_bin(&c.path)));
        if !has {
            return;
        }
        let full = crate::sysint::recycle_full();
        if self.recycle_full == Some(full) {
            return;
        }
        let first = self.recycle_full.is_none();
        self.recycle_full = Some(full);
        if first {
            return; // 読み込み時に今の状態で読んでいる
        }
        crate::log!("ごみ箱: {}", if full { "いっぱい" } else { "空" });
        self.reload_icons();
        self.dirty = true;
    }

    pub fn add_items(&mut self, items: Vec<Item>) {
        // アイコンの上にしばらく止めてから落としたなら、フォルダにまとめる（ドックの中のドラッグと同じ）
        let merge = self.merge.take();
        let armed = std::mem::take(&mut self.merge_armed);
        if let (Some((k, _)), true) = (merge, armed) {
            if !self.cfg.lock_items {
                self.merge_dropped(k, items);
                return;
            }
        }
        // 空けておいた場所か、ドロップした位置（カーソル）に入れる
        self.with_slide(|me| {
            let at = match me.take_drop_gap() {
                Some(g) => g,
                None => {
                    me.cursor = system::cursor();
                    let (u, _) = me.geo.to_uv(me.cursor.0 as f32, me.cursor.1 as f32);
                    me.layout().insert_index(u, None)
                }
            };
            me.insert_items(at, items);
        });
    }

    /// 外から落としたアイテムを、`k` 番目のアイテムとまとめてフォルダにする（フォルダなら中に入れる）。
    fn merge_dropped(&mut self, k: usize, items: Vec<Item>) {
        let k = match self.take_drop_gap() {
            Some(g) if g < k => k - 1,
            _ => k,
        };
        if k >= self.cfg.items.len() || self.cfg.items[k].separator || items.is_empty() {
            self.insert_items(k.min(self.cfg.items.len()), items);
            return;
        }
        if self.cfg.items[k].folder {
            crate::log!("フォルダに入れる: {} 個 → {}", items.len(), self.cfg.items[k].title);
            self.cfg.items[k].children.extend(items);
        } else {
            let target = self.cfg.items.remove(k);
            crate::log!("フォルダを作る: {} + {} 個", target.title, items.len());
            let mut children = vec![target];
            children.extend(items);
            self.cfg.items.insert(k, Item { title: "フォルダ".into(), folder: true, children, ..Default::default() });
        }
        self.items_changed();
        self.dirty = true;
        self.render();
    }

    /// 外からドラッグしているアイテムを入れる位置に、アイコン 1 つ分の場所を空ける（RocketDock と同じ）。
    /// `over` が false（ドックから離れた、取りやめた）か、カーソルがドックの外なら閉じる。
    pub fn update_drop_gap(&mut self, over: bool) {
        let (x, y) = system::cursor();
        let (u, v) = self.geo.to_uv(x as f32, y as f32);
        let lay = self.layout();
        let inside = over && self.drag.is_none() && self.zone_contains(&lay, u, v);
        // アイコンの中央付近に止めると、落としたときにフォルダにまとめる（その間は空きを動かさない）
        let target = if inside && !self.cfg.lock_items {
            lay.slots
                .iter()
                .enumerate()
                .find(|(k, s)| Some(*k) != self.drop_gap && !s.sep && (u - s.center()).abs() < s.len * 0.3)
                .map(|(k, _)| k)
        } else {
            None
        };
        if let Some(k) = target {
            if self.merge.map(|(t, _)| t) != Some(k) {
                self.merge = Some((k, Instant::now()));
                self.merge_armed = false;
                self.dirty = true;
                self.set_fast(true);
            }
            return;
        }
        if self.merge.take().is_some() {
            self.merge_armed = false;
            self.dirty = true;
        }
        match (self.drop_gap, inside) {
            (None, true) => {
                let at = lay.insert_index(u, None).min(self.cfg.items.len());
                self.with_slide(|me| {
                    me.cfg.items.insert(at, Item::default());
                    me.slots.insert(at, IconSlot::new(None));
                    me.running_insert(at);
                    me.drop_gap = Some(at);
                });
            }
            (Some(g), true) => {
                let j = lay.insert_index(u, Some(g)).min(self.cfg.items.len().saturating_sub(1));
                if j == g {
                    return;
                }
                self.with_slide(|me| me.move_item(g, j));
                self.drop_gap = Some(j);
            }
            (Some(_), false) => {
                self.with_slide(|me| me.take_drop_gap());
            }
            (None, false) => return,
        }
        self.dirty = true;
        self.set_fast(true);
    }

    /// 検証用：外からドラッグしているときの空きの台を `at` に置く（--drop-gap）。
    pub fn debug_drop_gap(&mut self, at: usize) {
        if self.drop_gap.is_none() {
            let at = at.min(self.cfg.items.len());
            self.cfg.items.insert(at, Item::default());
            self.slots.insert(at, IconSlot::new(None));
            self.running_insert(at);
            self.drop_gap = Some(at);
            self.dirty = true;
            // 設定ファイルには書かない。保存するときの内容（空きの台を除く）を読み直して確かめるだけ
            crate::log!("drop-gap: {at}（保存する内容の項目数 {}）", crate::config::Config::parse_checked(&self.ini_text()).0.items.len());
            self.dump_layout();
        }
    }

    /// 空けておいた場所を閉じ、その番号を返す。
    fn take_drop_gap(&mut self) -> Option<usize> {
        let g = self.drop_gap.take()?;
        if g < self.cfg.items.len() {
            self.cfg.items.remove(g);
            self.slots.remove(g);
            self.running_remove(g);
        }
        self.dirty = true;
        Some(g)
    }

    pub fn remove_item(&mut self, i: usize) {
        if i < self.cfg.items.len() {
            self.with_slide(|me| {
                me.cfg.items.remove(i);
                me.slots.remove(i);
                me.running_remove(i);
                me.save();
                me.apply_config();
            });
        }
    }

    /// 区切りを `at` の位置（None なら末尾）に入れる。
    pub fn insert_separator(&mut self, at: Option<usize>) {
        let at = at.unwrap_or(self.cfg.items.len()).min(self.cfg.items.len());
        crate::log!("区切りを追加: {at}");
        self.with_slide(|me| {
            me.cfg.items.insert(at, Item::separator());
            me.slots.insert(at, IconSlot::new(None));
            me.running_insert(at);
            me.save();
            me.apply_config();
        });
    }

    /// メニューを開いた位置（スクリーン座標）に入れるときの番号。アイコンの前半なら前、後半なら後ろ。
    pub fn insert_index_at(&self, x: i32, y: i32) -> usize {
        let (u, _) = self.geo.to_uv(x as f32, y as f32);
        self.layout().insert_index(u, None).min(self.cfg.items.len())
    }
}
