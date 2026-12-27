//! 設定ウィンドウとテーマエディタ：操作の反映

#[allow(unused_imports)]
use super::*;

// ---------------------------------------------------------------------------
// 操作の反映（状態を借りたまま呼ばない）

pub(super) fn act(id: Id, v: i32) {
    match id {
        Id::EdName => rename_theme(),
        Id::None | Id::EdPreview => {}
        Id::Key(Key::Theme) => {
            let names = with_s(|s| s.themes.clone()).unwrap_or_default();
            // 最後に足した「見つからない」テーマを選んだときは、何もしない
            if let Some(name) = names.get(v.max(0) as usize) {
                use_theme(name);
            }
        }
        Id::Key(k) => {
            with_dock(|d| {
                set_key(&mut d.cfg, k, v);
                d.apply_config();
                d.save_soon();
            });
            // 見本の大きさや並びに使う本体の設定を変えたら、開いているテーマエディタのプレビューも合わせる
            let sample = matches!(k, Key::IconSize | Key::Spacing);
            if sample && hwnd_of(Win::Editor).is_some() {
                with_win(Win::Editor, update_sample);
            }
            if matches!(k, Key::Zoom | Key::Highlight | Key::Labels | Key::ShowRunning | Key::PanelDockAbove | Key::FolderEject | Key::UiTheme | Key::FolderView) {
                // 設定ウィンドウとテーマエディタの両方の表示、プレビューを合わせる
                with_dock(|d| d.save());
                refresh();
            }
            if k == Key::UiTheme {
                // 配色を変えたら、両方のウィンドウに配色の変更を知らせる
                for w in [Win::Settings, Win::Editor] {
                    if let Some(h) = hwnd_of(w) {
                        unsafe {
                            SendMessageW(h, WM_SETTINGCHANGE, WPARAM(0), LPARAM(0));
                        }
                    }
                }
            }
            // もう片方のウィンドウ（テーマエディタと設定ウィンドウ）も描き直す
            for w in [Win::Settings, Win::Editor] {
                if let Some(h) = hwnd_of(w) {
                    unsafe {
                        let _ = InvalidateRect(h, None, false);
                    }
                }
            }
        }
        Id::F(f) => {
            with_s(|s| s.ed.set_item(f, v));
            push_preview();
        }
        Id::QuadAll(q) => {
            with_s(|s| {
                *s.ed.quad_mut(q) = [v; 4];
                s.ed.theme.clamp();
            });
            push_preview();
        }
        Id::QuadEach(_) | Id::PadEach | Id::SepEach | Id::HlPadEach(_) => {
            with_s(|s| s.ed.set_each(id, v != 0));
            invalidate();
        }
        Id::QuadPair(q, horizontal) => {
            with_s(|s| {
                let i = !horizontal as usize;
                let a = s.ed.quad_mut(q);
                (a[i], a[i + 2]) = (v, v);
                s.ed.theme.clamp();
            });
            push_preview();
        }
        Id::QuadSym(q) => {
            with_s(|s| s.ed.flip_sym(q, v == 1));
            push_preview();
            invalidate();
        }
        Id::SliceSym => {
            with_s(|s| s.ed.flip_sym(Quad::Slice, true));
            push_preview();
            invalidate();
        }
        Id::HlPadAll(dock) => {
            with_s(|s| {
                let t = &mut s.ed.theme;
                let h = if dock { &mut t.dock_highlight } else { &mut t.folder.style_mut(ed_view()).highlight };
                (h.pad_x, h.pad_y) = (v, v);
            });
            push_preview();
        }
        Id::PadAll => {
            with_s(|s| {
                let t = &mut s.ed.theme;
                // 位置のずれも、個別に設定しているときだけの項目なので戻す
                (t.pad_edge, t.pad_inner, t.pad_ends, t.bg_offset) = (v, v, v, 0);
            });
            push_preview();
        }
        Id::SepAll => {
            with_s(|s| (s.ed.theme.sep.edge_margin, s.ed.theme.sep.inner_margin) = (v, v));
            push_preview();
        }
        Id::ImportTheme => {
            if active() != Win::Editor || confirm_discard() {
                import_theme();
            }
        }
        Id::OpenThemes => open_themes_folder(),
        Id::Egg => {
            with_s(|s| {
                s.egg_at = Some(std::time::Instant::now());
                unsafe { SetTimer(s.hwnd, EGG_TIMER_ID, EGG_MS, None) };
            });
            invalidate();
        }
        Id::OpenRepo => {
            launch::open_url(env!("CARGO_PKG_REPOSITORY"));
        }
        Id::OpenLicense => {
            if let Some(p) = license_file() {
                launch::open_file(p);
            }
        }
        Id::OpenData => {
            launch::open_file(crate::datadir::get());
        }
        Id::HideApps => {
            let cur = with_dock(|d| d.cfg.hide_apps.clone()).unwrap_or_default();
            let label = "前面にある間は隠すアプリの実行ファイル名（; で区切る。例: game.exe;video.exe）";
            if let Some(t) = crate::input::prompt(hwnd_of(active()).unwrap_or_default(), "隠す対象のアプリ", label, &cur) {
                with_dock(|d| {
                    d.cfg.hide_apps = t.trim().to_string();
                    d.save();
                    d.apply_config();
                });
                super::refresh();
            }
        }
        Id::NewTheme => {
            open_editor();
            with_win(Win::Editor, || new_theme(false));
        }
        Id::EdDelete => delete_theme(),
        Id::OpenIni => {
            if let Some(p) = with_dock(|d| {
                d.save();
                d.config_path()
            }) {
                launch::open_file(&p);
            }
        }
        Id::HotkeyCapture => {
            let on = !with_s(|s| s.hk_capture).unwrap_or(false);
            set_hotkey_capture(on);
        }
        Id::EditTheme => open_editor(),
        Id::EdThemes => {
            let Some(names) = with_s(|s| s.themes.clone()) else { return };
            if !confirm_discard() {
                return;
            }
            let Some(name) = names.get(v.max(0) as usize) else { return };
            let dir = with_s(|s| s.ed.dir.clone()).unwrap_or_default();
            set_editor_theme(theme::load(&dir, name));
            push_preview();
        }
        Id::EdActions => match v {
            0 => save_theme(),
            2 => save_as_theme(),
            1 => {
                if let Some(t) = with_s(|s| s.ed.saved.clone()) {
                    set_editor_theme(t);
                    with_dock(|d| d.set_preview_theme(None));
                    push_preview();
                }
            }
            3 => new_theme(false),
            4 => new_theme(true),
            5
                if confirm_discard() => {
                    import_theme();
                }
            _ => {}
        },
        Id::EdKind => {
            with_s(|s| s.ed.theme.kind = if v == 1 { Kind::Image } else { Kind::Shape });
            push_preview();
        }
        // 画像の行の 2 番目のボタンは、どれも「再読み込み」
        Id::EdPick | Id::FoPickImage | Id::FoPickMark | Id::FoPickTail | Id::FoPickLine if v == 1 => reload_images(),
        Id::EdPick => pick_image(),

        Id::LabelWeight | Id::ListLabelWeight | Id::FoTitleWeight | Id::FoNameWeight => {
            with_s(|s| {
                if let Some((font, slot)) = weight_target(id, &mut s.ed.theme) {
                    let fw = crate::render::font_weights(&font);
                    if let Some((w, _)) = weight_choices(&fw).get(v.max(0) as usize) {
                        *slot = *w;
                    }
                }
            });
            push_preview();
        }
        Id::FoFont => {
            with_s(|s| {
                let items = folder_font_items(&s.ed);
                s.ed.theme.folder.style_mut(ed_view()).font = if v <= 0 { String::new() } else { items.get(v as usize).cloned().unwrap_or_default() };
            });
            push_preview();
        }
        Id::EdFolderTitle => {
            with_s(|s| s.ed.folder_title = v != 0);
            update_sample();
        }
        Id::EdPreviewTrans => {
            with_s(|s| s.ed.preview_trans = v != 0);
            update_sample();
        }
        Id::FoPickImage => pick_folder_image(false, v),
        Id::FoPickMark => pick_open_mark(),
        Id::FoPickTail => pick_folder_image(true, v),
        Id::FoPickLine => pick_title_line(v),
        Id::EdFolderView => {
            ED_VIEW.with(|c| c.set(FolderView::ALL[(v.max(0) as usize).min(FolderView::ALL.len() - 1)]));
            with_s(|s| s.scroll = 0.0);
            update_sample();
            invalidate();
        }
        Id::LabelFont | Id::ListLabelFont => {
            with_s(|s| {
                let l = match id {
                    Id::LabelFont => Some(&mut s.ed.theme.label),
                    _ => s.ed.theme.folder.list_label.as_mut(),
                };
                if let Some(l) = l {
                    if let Some(f) = label_fonts(&s.ed.fonts, &l.font).get(v.max(0) as usize) {
                        l.font = f.clone();
                    }
                }
            });
            push_preview();
        }
    }
    invalidate();
}

/// クリックされた部品の操作。
pub(super) fn click(hit: Hit) {
    let Some((kind, r, hwnd, pal)) = with_s(|s| s.placed_of(hit).map(|p| (p.kind.clone(), p.r, s.hwnd, s.pal))).flatten() else {
        return;
    };
    match hit {
        Hit::Nav(i) if active() == Win::Editor => go_part(i),
        Hit::Nav(i) => go(PAGES[i].0),
        Hit::Scroll => {}
        Hit::Ctl(id, part) | Hit::Top(id, part) => match kind {
            Pk::Toggle(on) => act(id, (!on) as i32),
            Pk::Combo(items, sel) => {
                let sc = with_s(|s| s.scale).unwrap_or(1.0);
                let mut pt = POINT { x: (r.l * sc).round() as i32, y: (r.t * sc).round() as i32 };
                unsafe {
                    let _ = ClientToScreen(hwnd, &mut pt);
                }
                let anchor = RECT { left: pt.x, top: pt.y, right: pt.x + (r.w() * sc) as i32, bottom: pt.y + (r.h() * sc) as i32 };
                if let Some(i) = ui::popup_list(hwnd, anchor, items, sel, pal) {
                    if i as i32 != sel {
                        act(id, i as i32);
                    }
                }
                with_s(|s| s.ptr.hover = None);
                invalidate();
            }
            Pk::Color(cur) => {
                if let Id::F(f) = id {
                    pick_color(f, cur, Some(r));
                }
            }
            Pk::Slider { .. } | Pk::Num { .. } => {}
            Pk::Plain => act(id, part as i32),
        },
    }
}

/// ホットキーの登録（キーを待つ状態）を始める／やめる。待っている間はドックのホットキーを外す（同じキーも押せるように）。
pub(super) fn set_hotkey_capture(on: bool) {
    let changed = with_s(|s| std::mem::replace(&mut s.hk_capture, on) != on).unwrap_or(false);
    if !changed {
        return;
    }
    with_dock(|d| d.pause_hotkey(on));
    if on {
        if let Some(h) = cur_hwnd() {
            unsafe {
                let _ = SetFocus(h);
            }
        }
    }
    invalidate();
}

/// キーを押して設定している間のキー入力。処理したら true。
pub(super) fn hotkey_key_down(vk: u32) -> bool {
    if !with_s(|s| s.hk_capture).unwrap_or(false) {
        return false;
    }
    // 修飾キーだけのときは、ほかのキーを待つ
    if matches!(vk, 0x10 | 0x11 | 0x12 | 0x5B | 0x5C | 0xA0..=0xA5) {
        return true;
    }
    let down = |k: i32| unsafe { GetKeyState(k) } < 0;
    let mut parts: Vec<&str> = Vec::new();
    if down(0x11) {
        parts.push("Ctrl");
    }
    if down(0x12) {
        parts.push("Alt");
    }
    if down(0x10) {
        parts.push("Shift");
    }
    if down(0x5B) || down(0x5C) {
        parts.push("Win");
    }
    if parts.is_empty() {
        match vk {
            0x1B => set_hotkey_capture(false),
            // Delete だけなら、ホットキーを使わないことにする
            0x2E => set_hotkey(String::new()),
            _ => {}
        }
        // 修飾キーなしの単独キーは登録しない
        return true;
    }
    let Some(name) = crate::sysint::hotkey_key_name(vk) else {
        return true;
    };
    let spec = format!("{}+{name}", parts.join("+"));
    let alt = parts.contains(&"Alt");
    with_s(|s| {
        s.hk_eat_up = alt;
    });
    set_hotkey(spec);
    true
}

/// キーを待つ状態を終えて、ホットキーを変える（空なら使わない）。
fn set_hotkey(spec: String) {
    with_s(|s| s.hk_capture = false);
    with_dock(|d| {
        d.cfg.hotkey = spec.clone();
        d.pause_hotkey(false);
        d.apply_config();
        d.save();
    });
    crate::log!("ホットキーを変更しました: {}", if spec.is_empty() { "なし" } else { &spec });
    invalidate();
}

