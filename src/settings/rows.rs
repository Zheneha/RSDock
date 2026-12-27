//! 設定ウィンドウとテーマエディタ：ページの中身

#[allow(unused_imports)]
use super::*;
use crate::config::lim;
use crate::theme::lim as tl;
use crate::words;

// ---------------------------------------------------------------------------
// ページの中身

pub(super) fn build_rows(s: &S) -> Vec<Row> {
    if s.win == Win::Editor {
        let mut v = Vec::new();
        theme_rows(&s.ed, &mut v);
        return v;
    }
    let c = &s.cfg;
    let k = |key: Key| get_key(c, key, &s.themes);
    let toggle = |key: Key, label: &str| row(Id::Key(key), label, Ctl::Toggle(k(key) != 0));
    // 範囲は ini の読み込みと同じもの（config::lim）を使う
    let ks = |key: Key, label: &str, r: lim::R, unit: &'static str| slider(Id::Key(key), label, r, k(key), unit);
    let combo = |key: Key, label: &str, items: Vec<String>| row(Id::Key(key), label, Ctl::Combo { items, sel: k(key) });
    let mut v = Vec::new();
    match s.page {
        Page::General => {
            v.push(toggle(Key::Lock, words::LOCK).desc("ドラッグでの並び替えと削除をしない"));
            v.push(toggle(Key::AutoRun, "Windows の起動時に起動する"));
            v.push(toggle(Key::TrayIcon, "タスクトレイにアイコンを表示").desc("左クリックで設定、右クリックでメニューを開く"));
            let desc = match with_dock(|d| d.hotkey_status()).unwrap_or(HotkeyStatus::Ok) {
                HotkeyStatus::Off => "ドックを隠す／表示する（ボタンを押すと登録できる）",
                HotkeyStatus::Ok => "ドックを隠す／表示する",
                HotkeyStatus::InUse => "ほかのアプリが使っているため未登録。空いたら自動で登録する",
                HotkeyStatus::Invalid => "設定ファイルの書き方が正しくない。ボタンを押して登録し直す",
            };
            let hk = c.hotkey.trim();
            let (text, desc) = match (s.hk_capture, hk.is_empty()) {
                (true, _) => ("キーを押してください", "Ctrl・Alt・Shift・Win と一緒に押す。Delete で削除、Esc で取り消し"),
                (false, true) => ("なし", desc),
                (false, false) => (hk, desc),
            };
            v.push(row(Id::HotkeyCapture, "表示を切り替えるホットキー", Ctl::Hotkey { text: text.to_string(), capture: s.hk_capture }).desc(desc));
            v.push(
                combo(Key::UiTheme, "配色", UiTheme::ALL.iter().map(|x| x.label().to_string()).collect())
                    .desc("設定ウィンドウ、テーマエディタ、メニューの明るさ。ドックの色はテーマで決める"),
            );
            v.push(row(Id::OpenIni, "本体の設定ファイル", Ctl::Buttons(vec![("開く", false, true)])));
        }
        Page::Info => {
            v.push(row(Id::None, env!("APP_NAME"), Ctl::About));
        }
        Page::Icons => {
            v.push(header("大きさと間隔"));
            v.push(ks(Key::IconSize, "アイコンサイズ", lim::ICON_SIZE, "px"));
            v.push(ks(Key::Spacing, "アイコンの間隔", lim::SPACING, "px"));
            v.push(header("ラベル"));
            v.push(std_row(s, Key::Labels, words::LABELS, Std::Labels, "見た目はテーマエディタの「ラベル」で決める"));
            v.push(header("拡大"));
            v.push(std_row(s, Key::Zoom, words::ZOOM, Std::Zoom, "拡大率と動きはテーマエディタの「アイコン」で決める"));
            v.push(header("ハイライト"));
            v.push(std_row(s, Key::Highlight, words::HIGHLIGHT, Std::Highlight, "見た目はテーマエディタの「ハイライト」で決める"));
            if eff(s).highlight {
                v.push(ks(Key::HighlightMs, "ハイライトが切り替わる時間", lim::HIGHLIGHT_MS, "ms").child().desc("0 ならすぐに切り替える"));
            }
        }
        Page::Position => {
            // 設定の番号のモニターが今は無ければ、その番号も選択肢に出す（実際に使っているのはプライマリ）
            let n = s.monitors.max(c.monitor.max(0) as usize + 1);
            let mons = (0..n)
                .map(|i| match i {
                    0 => "モニター 1（プライマリ）".to_string(),
                    _ if i >= s.monitors => format!("モニター {}（未接続。モニター 1 に表示中）", i + 1),
                    _ => format!("モニター {}", i + 1),
                })
                .collect();
            v.push(combo(Key::Monitor, "モニター", mons));
            v.push(combo(Key::Side, "画面の位置", Side::ALL.iter().map(|x| x.label().to_string()).collect()));
            v.push(combo(Key::Layering, "重なり順", Layering::ALL.iter().map(|x| x.label().to_string()).collect()));
            v.push(ks(Key::Centering, "画面の端に沿った位置", lim::CENTERING, "%").desc("50% で中央"));
            let max = crate::dock::max_offset(c, &crate::system::pick_monitor(c.monitor.max(0) as usize));
            v.push(
                slider(Id::Key(Key::Offset), "端からのオフセット", (lim::EDGE_OFFSET.0, max), k(Key::Offset).min(max), "px")
                    .desc("画面の端からドックの背景までの距離。最大で画面の中央まで"),
            );
            v.push(
                combo(Key::EdgeBase, "オフセットの基準", EdgeBase::ALL.iter().map(|x| x.label().to_string()).collect())
                    .child(),
            );
        }
        Page::Behavior => {
            v.push(header("起動"));
            v.push(toggle(Key::Bounce, "起動時にアイコンを弾ませる"));
            v.push(std_row(s, Key::ShowRunning, words::INDICATOR, Std::Indicator, "アイコンの下に点を出す"));
            v.push(toggle(Key::OpenRunning, "起動中ならウィンドウを前面に出す").desc("オフなら、押すたびに新しく起動する。アイテムごとにプロパティで変えられる"));
            v.push(header("フォルダ"));
            v.push(std_row(s, Key::FolderView, words::FOLDER_VIEW, Std::FolderView, "見た目はテーマエディタの「フォルダ」で決める"));
            // パネルで、テーマが画面全体の背景を出すときだけ使う（実際に使う形式で判定する）
            let backdrop = eff(s).view == FolderView::Grid && with_dock(|d| d.theme.folder.grid.backdrop).unwrap_or(false);
            if backdrop {
                v.push(std_row(s, Key::PanelDockAbove, "画面全体の背景の上にドックを出す", Std::DockAbove, "出さないと、ドックは背景に覆われる").child());
                v.push(ks(Key::BackdropIn, "画面全体の背景が現れる時間", lim::BACKDROP_MS, "ms").child().desc("0 ならすぐに出す"));
                v.push(ks(Key::BackdropOut, "画面全体の背景が消える時間", lim::BACKDROP_MS, "ms").child().desc("0 ならすぐに消す"));
            }
            v.push(toggle(Key::FolderEject, words::FOLDER_EJECT).desc("開いている間、フォルダアイコンの中身を空にする"));
            v.push(header(words::AUTO_HIDE));
            v.push(toggle(Key::AutoHide, words::AUTO_HIDE).desc("カーソルが離れたら、画面の外へ隠す"));
            if c.auto_hide {
                v.push(ks(Key::HideDelay, "隠すまでの時間", lim::HIDE_DELAY, "ms").child());
                v.push(ks(Key::PopupDelay, "出すまでの時間", lim::POPUP_DELAY, "ms").child());
                v.push(ks(Key::SlideMs, "隠す・出す動きの時間", lim::SLIDE_MS, "ms").child());
            }
            v.push(toggle(Key::HideFullscreen, "全画面の間隠す").desc("ゲームや動画が同じモニターで全画面の間、ドックを隠して処理も止める"));
            if c.hide_fullscreen {
                let apps = c.hide_apps.trim();
                v.push(
                    row(Id::HideApps, "隠す対象のアプリ", Ctl::Buttons(vec![("編集...", false, true)]))
                        .desc(if apps.is_empty() { "登録なし。登録したアプリは、全画面でなくても前面にある間は隠す" } else { apps })
                        .child(),
                );
            }
            v.push(header("パフォーマンス"));
            let hz = crate::system::refresh_rate(&crate::system::pick_monitor(c.monitor.max(0) as usize));
            let auto = hz.map_or("モニターに合わせる".to_string(), |h| format!("モニターに合わせる（{h} Hz）"));
            let mut fl: Vec<String> = FRAME_LIMITS.iter().map(|x| if *x == 0 { auto.clone() } else { format!("{x} fps") }).collect();
            // ini に選択肢に無い値が書かれていれば、その値も選択肢に出す（実際の値と表示を合わせる）
            if !FRAME_LIMITS.contains(&c.frame_limit) {
                fl.push(format!("{} fps（設定ファイルの値）", c.frame_limit));
            }
            v.push(combo(Key::FrameLimit, "フレームレート", fl).desc("アニメーションの上限。下げると CPU と GPU の負荷が下がる"));
        }
        Page::Theme => {
            let mut names = s.themes.clone();
            // 設定のテーマが見つからなければ、その名前も選択肢に出す（実際は標準で表示している）
            if missing_theme(c, &s.themes) {
                names.push(format!("{}（見つからない。「標準」で表示中）", c.theme));
            }
            v.push(combo(Key::Theme, "テーマ", names).desc(STD_DESC));
            v.push(
                row(Id::EditTheme, "テーマを編集", Ctl::Buttons(vec![("テーマエディタを開く", true, true)]))
                    .desc("プレビューを見ながら調整する")
                    .child(),
            );
            v.push(row(Id::NewTheme, "新しいテーマ", Ctl::Buttons(vec![("新規作成", false, true)])).desc("「標準」をもとに新しいテーマを作る"));
            v.extend(theme_folder_rows());
        }
    }
    v
}

/// 配布されたテーマを入れる行（設定ウィンドウとテーマエディタの両方に出す）。
fn theme_folder_rows() -> [Row; 2] {
    [
        row(Id::ImportTheme, "テーマを読み込む", Ctl::Buttons(vec![("zip を選ぶ...", false, true)])).desc("zip で配布されたテーマを追加する"),
        row(Id::OpenThemes, "テーマのフォルダ", Ctl::Buttons(vec![("開く", false, true)])).desc("ここにテーマのフォルダを入れると、一覧に出る"),
    ]
}

pub(super) fn theme_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    let f = |x: F| get_f(t, x);
    let fs = |x: F, label: &str, r: lim::R, unit: &'static str| slider(Id::F(x), label, r, f(x), unit);
    let ft = |x: F, label: &str| row(Id::F(x), label, Ctl::Toggle(f(x) != 0));
    let fc = |x: F, label: &str| row(Id::F(x), label, Ctl::Color(f(x) as u32));

    match ed.part {
        Part::Theme => {
            let stored = theme::exists(&ed.dir, &ed.saved.name);
            let last = stored && theme::list(&ed.dir).len() <= 1;
            v.push(row(Id::EdName, &format!("名前：{}", t.name), Ctl::Buttons(vec![("名前を変更...", false, stored)])).desc("変えても、保存していない変更は残る"));
            v.push(row(Id::EdDelete, "テーマを削除", Ctl::Buttons(vec![("削除...", false, stored && !last)])).desc(if last {
                "最後の 1 つなので削除できない"
            } else {
                "フォルダごと削除する。元に戻せない"
            }));
            v.extend(theme_folder_rows());
            v.push(header("標準スタイル（本体の設定で「テーマに従う」を選んだ項目に使う）"));
            let views: Vec<String> = FolderView::ALL.iter().map(|x| x.label().to_string()).collect();
            let mut r = row(Id::F(F::StdView), words::FOLDER_VIEW, Ctl::Combo { items: views, sel: f(F::StdView) });
            if let Some(x) = with_dock(|d| d.cfg.folder_view).flatten() {
                let kind = FolderView::ALL[(f(F::StdView).max(0) as usize).min(FolderView::ALL.len() - 1)];
                r = r.desc(&format!("本体の設定が優先されている。テーマの既定：{}", kind.label()));
                r.disabled = true;
                if let Ctl::Combo { sel, .. } = &mut r.ctl {
                    *sel = FolderView::ALL.iter().position(|v| *v == x).unwrap_or(0) as i32;
                }
            }
            v.push(r);
            let own = |g: fn(&crate::config::Config) -> Option<bool>| with_dock(|d| g(&d.cfg)).flatten();
            v.push(ft(F::StdZoom, words::ZOOM).off_by(own(|c| c.zoom)));
            v.push(ft(F::StdHighlight, words::HIGHLIGHT).desc("ドックのアイコン。見た目は「ハイライト」のページ").off_by(own(|c| c.highlight)));
            v.push(ft(F::StdLabels, words::LABELS).off_by(own(|c| c.show_labels)));
            v.push(ft(F::StdIndicator, words::INDICATOR).off_by(own(|c| c.show_running)));
            let mut r = ft(F::StdDockAbove, "パネルの画面全体の背景の上にドックを出す").desc("オフだと、ドックは背景に覆われる").off_by(own(|c| c.panel_dock_above));
            if !t.folder.grid.backdrop {
                r = r.desc("「画面全体の背景」のページで背景を出すと使える");
                r.disabled = true;
            }
            v.push(r);
            return;
        }
        Part::Back => {}
        Part::Hover => return dock_hover_rows(ed, v),
        Part::Label => return label_rows(ed, v),
        Part::Icon => return icon_rows(t, v),
        Part::Tile => return tile_rows(t, v),
        Part::Indicator => return indicator_rows(t, v),
        Part::Sep => return sep_rows(t, ed.sep_each, v),
        Part::FoBack | Part::FoHover | Part::FoText | Part::FoLayout | Part::FoBackdrop => return folder_rows(ed, v),
    }
    let kind = if t.kind == Kind::Image { 1 } else { 0 };
    v.push(row(Id::EdKind, "", Ctl::Segmented { items: vec!["色と形で作成", "画像から作成"], sel: kind }));

    if t.kind == Kind::Shape {
        v.push(header("背景"));
        v.push(fc(F::Fill, "背景色"));
        v.push(fs(F::FillOp, "不透明度", tl::PCT.ui, "%").child());
        v.push(ft(F::Gradient, "グラデーション"));
        if t.shape.gradient {
            v.push(fc(F::Fill2, "グラデーションの色").child());
            v.push(fs(F::Fill2Op, "不透明度", tl::PCT.ui, "%").child());
            let dirs = GradDir::ALL.iter().map(|d| d.label().to_string()).collect();
            v.push(row(Id::F(F::GradDir), "方向", Ctl::Combo { items: dirs, sel: f(F::GradDir) }).child());
        }
        v.push(fs(F::Radius, "角丸", tl::RADIUS.ui, "px"));
        v.push(fs(F::BorderW, "縁取りの太さ", tl::BORDER_W.ui, "px").desc("0 で縁取りなし"));
        if t.shape.border_w > 0 {
            v.push(fc(F::Border, "色").child());
            v.push(fs(F::BorderOp, "不透明度", tl::PCT.ui, "%").child());
        }
        v.push(ft(F::Gloss, "光沢").desc("上側を明るくする"));
        if t.shape.gloss {
            v.push(fc(F::GlossColor, "色").child());
            v.push(fs(F::GlossOp, "不透明度", tl::PCT.ui, "%").child());
            v.push(ft(F::GlossLine, "上端の線").desc("一番上に細い明るい線を引く").child());
        }
        v.push(ft(F::Shadow, "影"));
        if t.shape.shadow {
            v.push(fc(F::ShadowColor, "色").child());
            v.push(fs(F::ShadowOp, "不透明度", tl::PCT.ui, "%").child());
            v.push(fs(F::ShadowSize, "ぼかし", tl::SHADOW_SIZE.ui, "px").child());
        }
    } else {
        v.push(header("画像"));
        let file = match t.image.file.trim() {
            "" => "（画像が選ばれていません）".to_string(),
            f if ed.img.is_none() => format!("{f}（読み込めない）"),
            f => f.to_string(),
        };
        v.push(row(Id::EdPick, "画像", image_buttons(&t.image.file, false)).desc(&file));
        if !t.image.file.trim().is_empty() {
            let (iw, ih) = ed.img.as_ref().map(|i| (i.w as i32, i.h as i32)).unwrap_or((512, 512));
            if ed.img.is_some() {
                v.push(row(Id::EdPreview, "", Ctl::Preview(300.0, Pv::Dock)).child());
            }
            // 縁の出し方と拡大率の有無を決めるので、先に置く
            v.push(ft(F::KeepShape, "画像の形を保つ").desc("画像の縦横の形を崩さず、線の間だけを伸ばす"));
            if !t.image.keep {
                v.push(fs(F::Scale, "拡大率", tl::IMG_SCALE.ui, "%").child().desc("縁と外側の太さ。元の画像に対する割合"));
            }
            let sl = t.image.slice;
            if sides_only(t) {
                let sym = ed.link(Quad::Slice).sym[0];
                v.push(row(Id::SliceSym, "縁を左右対称にする", Ctl::Toggle(sym)).desc("左右の伸ばさない部分"));
                if sym {
                    v.push(slider(Id::QuadPair(Quad::Slice, true), "左右", (0, iw), sl[0], "px").child());
                } else {
                    v.push(slider(Id::F(F::SliceL), "左", (0, iw), sl[0], "px").child());
                    v.push(slider(Id::F(F::SliceR), "右", (0, iw), sl[2], "px").child());
                }
            } else {
                quad_rows(ed, Quad::Slice, ("縁", "四隅の伸ばさない部分"), sl, (iw, ih), v);
            }
            let o = t.image.outside;
            quad_rows(ed, Quad::Out, ("外側", "背景の外へはみ出す部分（影など）"), o, (iw, ih), v);
            v.push(fs(F::ImgOp, "不透明度", tl::PCT.ui, "%"));
            v.push(ft(F::Rotate, "ドックの向きに合わせて回転する").desc("画像は下のドック用に作る。上・左・右では回して使う"));
        }
    }
    v.push(header("余白"));
    if !ed.pad_each {
        v.push(slider(Id::PadAll, "余白", tl::PAD_EDGE.ui, t.pad_edge, "px").desc("アイコンから背景の縁までの間隔"));
    }
    let each = row(Id::PadEach, "上下左右を個別に設定", Ctl::Toggle(ed.pad_each));
    v.push(if ed.pad_each { each } else { each.child() });
    if ed.pad_each {
        v.push(fs(F::PadEdge, words::NEAR, tl::PAD_EDGE.ui, "px").child().desc("画面の端に近い側"));
        v.push(fs(F::PadInner, "内側", tl::PAD_INNER.ui, "px").child().desc("マイナスにすると、アイコンが背景からはみ出す"));
        v.push(fs(F::PadEnds, "両端", tl::PAD_ENDS.ui, "px").child());
        v.push(fs(F::BgOffset, "背景の位置", tl::BG_OFFSET.ui, "px").child().desc("プラスで画面側へずらす"));
    }
}

/// 4 辺の値の行。まとめて動かすスライダーは、個別に設定している間は出さない（誤って動かすと 4 辺が上書きされるため）。
/// 「対称」にした向きは、2 辺を 1 本のスライダーで動かす。`size` は画像の大きさ。
pub(super) fn quad_rows(ed: &Ed, q: Quad, (name, desc): (&str, &str), a: [i32; 4], size: (i32, i32), v: &mut Vec<Row>) {
    let link = ed.link(q);
    let each = row(Id::QuadEach(q), &format!("{name}の上下左右を個別に設定"), Ctl::Toggle(link.each));
    if !link.each {
        v.push(slider(Id::QuadAll(q), name, (0, size.0.min(size.1)), a[0], "px").desc(desc));
        v.push(each.child());
        return;
    }
    v.push(each.desc(desc));
    v.push(row(Id::QuadSym(q), "対称にする", Ctl::Checks(vec![("上下", link.sym[1]), ("左右", link.sym[0])])).child());
    // 向かい合う辺を隣に並べる
    for (pair, [near, far], most) in [("左右", ["左", "右"], size.0), ("上下", ["上", "下"], size.1)] {
        let i = (pair == "上下") as usize;
        if link.sym[i] {
            v.push(slider(link.target(q, i), pair, (0, most), a[i], "px").child());
        } else {
            v.push(slider(link.target(q, i), near, (0, most), a[i], "px").child());
            v.push(slider(link.target(q, i + 2), far, (0, most), a[i + 2], "px").child());
        }
    }
}

pub(super) fn fslider(t: &Theme, x: F, label: &str, r: lim::R, unit: &'static str) -> Row {
    slider(Id::F(x), label, r, get_f(t, x), unit)
}

pub(super) fn ftoggle(t: &Theme, x: F, label: &str) -> Row {
    row(Id::F(x), label, Ctl::Toggle(get_f(t, x) != 0))
}

pub(super) fn fcolor(t: &Theme, x: F, label: &str) -> Row {
    row(Id::F(x), label, Ctl::Color(get_f(t, x) as u32))
}

pub(super) fn icon_rows(t: &Theme, v: &mut Vec<Row>) {
    let (own, size) = with_dock(|d| (d.cfg.zoom, d.cfg.icon_size)).unwrap_or((None, 48));
    v.push(header("拡大"));
    v.push(std_toggle(t, F::StdZoom, words::ZOOM, own));
    // 使わない間は、見た目の項目を出さない
    let zoom = own.unwrap_or(t.standard.zoom);
    if zoom {
        v.push(fslider(t, F::ZoomPercent, "拡大率", tl::ZOOM_PERCENT.ui, "%").desc(&format!("アイコンサイズに対する割合（今の設定では {}px → {}px）", size, t.icon.zoom_px(size))));
        let styles = crate::config::ZoomStyle::ALL.iter().map(|x| x.label().to_string()).collect();
        v.push(row(Id::F(F::ZoomStyle), "拡大の形", Ctl::Combo { items: styles, sel: get_f(t, F::ZoomStyle) }));
        // 「1個だけ」では広がりを使わない
        if t.icon.zoom_style != crate::config::ZoomStyle::Flat {
            v.push(fslider(t, F::ZoomWidth, "拡大の広がり", tl::ZOOM_WIDTH.ui, "個").desc("左右合わせてアイコン何個分まで拡大するか"));
        }
        v.push(fslider(t, F::ZoomMs, "拡大にかかる時間", tl::ZOOM_MS.ui, "ms"));
    }
    v.push(header("不透明度"));
    v.push(fslider(t, F::IcOpacity, "アイコンの不透明度", tl::IC_OPACITY.ui, "%").desc("カーソルが乗っていないアイコン"));
    if zoom && t.icon.opacity < 100 {
        v.push(ftoggle(t, F::ZoomOpaque, "拡大中は不透明にする").child().desc("大きくなるほど不透明にする"));
    }
    v.push(header("アイコンの影"));
    v.push(ftoggle(t, F::IcShadow, "影"));
    if t.icon.shadow {
        v.push(fcolor(t, F::IcShadowColor, "色").child());
        v.push(fslider(t, F::IcShadowOp, "不透明度", tl::PCT.ui, "%").child());
        v.push(fslider(t, F::IcShadowBlur, "ぼかし", tl::IC_SHADOW_BLUR.ui, "px").child());
        v.push(fslider(t, F::IcShadowX, "ずらす（横）", tl::IC_SHADOW_POS.ui, "px").child().desc("アイコンが並ぶ向き"));
        v.push(fslider(t, F::IcShadowY, "ずらす（縦）", tl::IC_SHADOW_POS.ui, "px").child().desc("プラスで画面側"));
    }
}

/// 画像の行のボタン: 選ぶ、再読み込み、（`off` なら）外す。順番は `act` で使う番号。
fn image_buttons(file: &str, off: bool) -> Ctl {
    let set = !file.trim().is_empty();
    let mut b = vec![("画像を選ぶ...", false, true), ("再読み込み", false, set)];
    if off {
        b.push(("外す", false, set));
    }
    Ctl::Buttons(b)
}

pub(super) fn indicator_rows(t: &Theme, v: &mut Vec<Row>) {
    v.push(header(words::INDICATOR));
    let own = with_dock(|d| d.cfg.show_running).flatten();
    v.push(std_toggle(t, F::StdIndicator, "インジケーターを表示", own));
    if !own.unwrap_or(t.standard.indicator) {
        return;
    }
    v.push(fcolor(t, F::IcIndColor, "色"));
    v.push(fslider(t, F::IcIndOp, "不透明度", tl::PCT.ui, "%").child());
    v.push(fslider(t, F::IcIndSize, "大きさ", tl::IC_IND_SIZE.ui, "px"));
    let items = theme::IndBase::ALL.iter().map(|x| x.label().to_string()).collect();
    v.push(row(Id::F(F::IcIndBase), "位置の基準", Ctl::Combo { items, sel: get_f(t, F::IcIndBase) }).desc("「ドック」にすると、点が一直線に並ぶ"));
    v.push(match t.icon.ind_base {
        theme::IndBase::Icon => fslider(t, F::IcIndGap, "アイコンからの距離", tl::IC_IND_GAP.ui, "px")
            .child()
            .desc("マイナスでアイコンに重ねる"),
        theme::IndBase::Dock => fslider(t, F::IcIndEdge, "背景の縁からの距離", tl::IC_IND_EDGE.ui, "px")
            .child()
            .desc("マイナスで背景の外に出す"),
    });
}

/// 太さの名前（DirectWrite の標準の呼び名）。
pub(super) fn weight_name(w: i32) -> &'static str {
    match w {
        ..=149 => "Thin",
        150..=249 => "ExtraLight",
        250..=324 => "Light",
        325..=374 => "SemiLight",
        375..=449 => "Regular",
        450..=549 => "Medium",
        550..=649 => "SemiBold",
        650..=749 => "Bold",
        750..=849 => "ExtraBold",
        850..=924 => "Black",
        _ => "ExtraBlack",
    }
}

/// 太さの選択肢（値と表示名）。固定のフォントはフォントにある太さ（太字が無ければ疑似太字を足す）、
/// 可変フォントは範囲内の標準の太さ。
pub(super) fn weight_choices(fw: &FontWeights) -> Vec<(i32, String)> {
    const STD: [i32; 10] = [100, 200, 300, 350, 400, 500, 600, 700, 800, 900];
    let mut ws: Vec<i32> = fw.named.clone();
    if let Some((lo, hi)) = fw.range {
        ws.extend(STD.iter().copied().filter(|w| (lo..=hi).contains(w)));
    }
    if ws.is_empty() {
        ws = vec![400];
    }
    ws.sort();
    ws.dedup();
    let mut out: Vec<(i32, String)> = ws.iter().map(|&w| (w, format!("{} ({w})", weight_name(w)))).collect();
    if fw.range.is_none() && !ws.iter().any(|&w| w >= 600) {
        out.push((700, "Bold (700、線を太らせて表示)".to_string()));
    }
    out
}

/// 太さのコンボボックスの項目と選択位置。選択肢に無い値は「カスタム」として末尾に足す。
pub(super) fn weight_items(fw: &FontWeights, cur: i32) -> (Vec<String>, i32) {
    let ch = weight_choices(fw);
    let mut items: Vec<String> = ch.iter().map(|(_, n)| n.clone()).collect();
    let sel = match ch.iter().position(|(w, _)| *w == cur) {
        Some(i) => i as i32,
        None => {
            items.push(format!("カスタム ({cur})"));
            items.len() as i32 - 1
        }
    };
    (items, sel)
}

pub(super) fn label_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    let lb = &t.label;
    v.push(header("ラベル"));
    let own = with_dock(|d| d.cfg.show_labels).flatten();
    let mut r = std_toggle(t, F::StdLabels, words::LABELS, own);
    if !own.unwrap_or(t.standard.labels) {
        let desc = format!("{}。オフでも、下の文字の設定はフォルダの中の名前に使う", r.desc);
        r = r.desc(&desc);
    }
    v.push(r);
    look_rows(ed, lb, false, v);
}

/// フォントの選択肢（今のフォントが一覧に無ければ先頭に足す）。
pub(super) fn label_fonts(all: &[String], cur: &str) -> Vec<String> {
    let mut fonts = all.to_vec();
    if !fonts.iter().any(|f| f == cur) {
        fonts.insert(0, cur.to_string());
    }
    fonts
}

/// 名前の見た目の行。`list` なら縦に展開の名前、そうでなければドックのラベル。
fn look_rows(ed: &Ed, lb: &theme::LabelStyle, list: bool, v: &mut Vec<Row>) {
    let t = &ed.theme;
    let f = |k: F| if list { LB_KEYS.iter().find(|x| x.0 == k).map_or(k, |x| x.1) } else { k };
    v.push(header("文字"));
    let fonts = label_fonts(&ed.fonts, &lb.font);
    let sel = fonts.iter().position(|f| f == &lb.font).map(|i| i as i32).unwrap_or(-1);
    v.push(row(if list { Id::ListLabelFont } else { Id::LabelFont }, "フォント", Ctl::Combo { items: fonts, sel }));
    weight_rows(v, t, &lb.font, lb.weight, if list { Id::ListLabelWeight } else { Id::LabelWeight }, f(F::LbWeight), false);
    if !list {
        v.push(fslider(t, F::LbSize, "文字サイズ", tl::LB_SIZE.ui, "px").desc("フォルダの中の名前にも使う。「フォルダ」の「文字」で別に決められる"));
    }
    v.push(fcolor(t, f(F::LbColor), "文字色"));
    v.push(fslider(t, f(F::LbOp), "不透明度", tl::PCT.ui, "%").child());
    if !list {
        v.push(fslider(t, F::LbGap, "アイコンとの間隔", tl::LB_GAP.ui, "px"));
    }
    v.push(ftoggle(t, f(F::LbOutline), "縁取り"));
    if lb.outline {
        v.push(fcolor(t, f(F::LbOutlineColor), "色").child());
        v.push(fslider(t, f(F::LbOutlineOp), "不透明度", tl::PCT.ui, "%").child());
    }
    v.push(ftoggle(t, f(F::LbShadow), "影"));
    if lb.shadow {
        v.push(fcolor(t, f(F::LbShadowColor), "色").child());
        v.push(fslider(t, f(F::LbShadowOp), "不透明度", tl::PCT.ui, "%").child());
        v.push(fslider(t, f(F::LbShadowX), "ずらす（横）", tl::LB_SHADOW_POS.ui, "px").child());
        v.push(fslider(t, f(F::LbShadowY), "ずらす（縦）", tl::LB_SHADOW_POS.ui, "px").child());
    }
    v.push(header("背景の図形"));
    v.push(ftoggle(t, f(F::LbBg), "文字の後ろに角丸の図形を置く"));
    if lb.bg {
        v.push(fcolor(t, f(F::LbBgColor), "色").child());
        v.push(fslider(t, f(F::LbBgOp), "不透明度", tl::PCT.ui, "%").child());
        v.push(fslider(t, f(F::LbBgRadius), "角丸", tl::LB_BG_RADIUS.ui, "px").child());
        v.push(fslider(t, f(F::LbBgPadX), "余白（横）", tl::LB_BG_PAD.ui, "px").child());
        v.push(fslider(t, f(F::LbBgPadY), "余白（縦）", tl::LB_BG_PAD.ui, "px").child());
        v.push(fslider(t, f(F::LbBgBorderW), "縁取りの太さ", tl::LB_BG_BORDER_W.ui, "px").child().desc("0 で縁取りなし"));
        if lb.bg_border_w > 0 {
            v.push(fcolor(t, f(F::LbBgBorder), "縁取りの色").child());
            v.push(fslider(t, f(F::LbBgBorderOp), "縁取りの不透明度", tl::PCT.ui, "%").child());
        }
    }
}

/// 太さの行（フォントにある太さから選ぶ。可変フォントはスライダーで任意の値にもできる）。
pub(super) fn weight_rows(v: &mut Vec<Row>, t: &Theme, font: &str, cur: i32, id: Id, fx: F, child: bool) {
    let fw = crate::render::font_weights(font);
    let (items, sel) = weight_items(&fw, cur);
    let desc = match fw.range {
        Some((lo, hi)) => format!("可変フォント（{lo}〜{hi}）"),
        None => String::new(),
    };
    let r = row(id, "太さ", Ctl::Combo { items, sel }).desc(&desc);
    v.push(if child { r.child() } else { r });
    if let Some((lo, hi)) = fw.range {
        v.push(fslider(t, fx, "太さ（数値）", (lo, hi), "").child());
    }
}

/// 太さのコンボボックスが対象にするフォントと、選んだ太さの反映先。
pub(super) fn weight_target(id: Id, t: &mut Theme) -> Option<(String, &mut i32)> {
    let label = t.label.font.clone();
    match id {
        Id::LabelWeight => Some((label, &mut t.label.weight)),
        Id::ListLabelWeight => t.folder.list_label.as_mut().map(|l| (l.font.clone(), &mut l.weight)),
        Id::FoTitleWeight => Some((t.folder.style_mut(ed_view()).font_or(&label).to_string(), &mut t.folder.style_mut(ed_view()).title_weight)),
        Id::FoNameWeight => Some((t.folder.style_mut(ed_view()).font_or(&label).to_string(), &mut t.folder.style_mut(ed_view()).name_weight)),
        _ => None,
    }
}

/// 本体の設定の「フォルダの表示形式」の選択肢（先頭は「テーマに従う」）。
pub(super) fn folder_view_choices() -> Vec<String> {
    let mut v = vec![words::FOLLOW.to_string()];
    v.extend(FolderView::ALL.iter().map(|x| x.label().to_string()));
    v
}

/// フレームレートの上限の選択肢（0 = モニターに合わせる）
pub(super) const FRAME_LIMITS: [u32; 5] = [0, 60, 120, 144, 240];

pub(super) const STD_DESC: &str =
    "「テーマに従う」を選んだ項目は、このテーマの標準スタイルで動く";

/// 使っているテーマの標準スタイル。
fn theme_std() -> theme::Standard {
    with_dock(|d| d.theme.standard).unwrap_or_default()
}

/// 本体の設定で実際に使う値（「テーマに従う」なら、使っているテーマの標準スタイル）。詳細の行を出すかの判定に使う。
pub(super) fn eff(s: &S) -> theme::Standard {
    let t = theme_std();
    let c = &s.cfg;
    theme::Standard {
        view: c.folder_view.unwrap_or(t.view),
        labels: c.show_labels.unwrap_or(t.labels),
        indicator: c.show_running.unwrap_or(t.indicator),
        dock_above: c.panel_dock_above.unwrap_or(t.dock_above),
        zoom: c.zoom.unwrap_or(t.zoom),
        highlight: c.highlight.unwrap_or(t.highlight),
    }
}

/// テーマの標準スタイルに従える本体の設定の行（「テーマに従う / 個別の値」から選ぶ）。説明に、このテーマの標準を添える。
pub(super) fn std_row(s: &S, key: Key, label: &str, what: Std, base: &str) -> Row {
    let t = theme_std();
    let (items, note): (Vec<&str>, &str) = match what {
        Std::Labels => (vec![words::FOLLOW, "表示する", "表示しない"], if t.labels { "表示する" } else { "表示しない" }),
        Std::Indicator => (vec![words::FOLLOW, "表示する", "表示しない"], if t.indicator { "表示する" } else { "表示しない" }),
        Std::DockAbove => (vec![words::FOLLOW, "出す", "出さない"], if t.dock_above { "出す" } else { "出さない" }),
        Std::Zoom => (vec![words::FOLLOW, "拡大する", "拡大しない"], if t.zoom { "拡大する" } else { "拡大しない" }),
        Std::Highlight => (vec![words::FOLLOW, "付ける", "付けない"], if t.highlight { "付ける" } else { "付けない" }),
        Std::FolderView => (Vec::new(), t.view.label()),
    };
    let items = if items.is_empty() { folder_view_choices() } else { items.iter().map(|x| x.to_string()).collect() };
    row(Id::Key(key), label, Ctl::Combo { items, sel: get_key(&s.cfg, key, &s.themes) }).desc(&format!("{base}。テーマの既定：{note}"))
}

#[derive(Clone, Copy)]
pub(super) enum Std {
    Labels,
    Indicator,
    FolderView,
    DockAbove,
    Zoom,
    Highlight,
}

/// フォルダのパネルのフォントの選択肢（先頭は「ラベルと同じ」）。
pub(super) fn folder_font_items(ed: &Ed) -> Vec<String> {
    let mut items = vec!["ラベルと同じ".to_string()];
    items.extend(ed.fonts.iter().cloned());
    let f = &ed.theme.folder.style(ed_view()).font;
    if !f.is_empty() && !items.iter().skip(1).any(|x| x == f) {
        items.insert(1, f.clone());
    }
    items
}

/// フォルダアイコン（ドックの上のフォルダのアイコン。中身を並べる下地。開く形式によらず共通）。
pub(super) fn tile_rows(t: &Theme, v: &mut Vec<Row>) {
    let fo = &t.folder;
    v.push(header("フォルダアイコン"));
    v.push(fcolor(t, F::FoPlate, "フォルダアイコンの色").desc("どの表示形式でも共通"));
    v.push(fslider(t, F::FoPlateOp, "不透明度", tl::PCT.ui, "%").child());
    v.push(ftoggle(t, F::FoPlateGrad, "グラデーション").desc("上から下へ"));
    if fo.plate_grad {
        v.push(fcolor(t, F::FoPlate2, "下の色").child());
        v.push(fslider(t, F::FoPlate2Op, "不透明度", tl::PCT.ui, "%").child());
    }
    v.push(fslider(t, F::FoPlateRadius, "角丸", tl::PLATE_RADIUS.ui, "%").desc("50% で丸になる"));
    v.push(fslider(t, F::FoPlateSize, "フォルダアイコンの大きさ", tl::PLATE_SIZE.ui, "%").desc("アイコンの大きさに対する割合"));
    v.push(fslider(t, F::FoPlatePad, "内側の余白", tl::PLATE_PAD.ui, "%").desc("アイコンの大きさに対する割合。小さくすると中のアイコンが大きくなる"));
    v.push(fslider(t, F::FoPlateGap, "アイコンの間隔", tl::PLATE_GAP.ui, "%"));
    v.push(fslider(t, F::FoPlateBorderW, "縁取りの太さ", tl::PLATE_BORDER_W.ui, "px").desc("0 で縁取りなし"));
    if fo.plate_border_w > 0 {
        v.push(fcolor(t, F::FoPlateBorder, "色").child());
        v.push(fslider(t, F::FoPlateBorderOp, "不透明度", tl::PCT.ui, "%").child());
    }
    v.push(ftoggle(t, F::FoPlateGloss, "光沢").desc("上半分を明るくする"));
    if fo.plate_gloss {
        v.push(fslider(t, F::FoPlateGlossOp, "強さ", tl::PCT.ui, "%").child());
    }
    v.push(header("開いている間のアイコン"));
    let marks = theme::OpenMark::ALL.iter().map(|x| x.label().to_string()).collect();
    let mut r = row(Id::F(F::FoMark), "表示するアイコン", Ctl::Combo { items: marks, sel: get_f(t, F::FoMark) }).desc("フォルダを開いている間、中身の代わりに出す");
    // 中身を消さない設定では、出す場所が無い
    if !with_dock(|d| d.cfg.folder_eject).unwrap_or(true) {
        r = r.desc(&format!("本体の設定で「{}」をオンにすると使える", words::FOLDER_EJECT));
        r.disabled = true;
        v.push(r);
        return;
    }
    v.push(r);
    match fo.mark {
        theme::OpenMark::None => return,
        theme::OpenMark::Arrow => v.push(fcolor(t, F::FoMarkColor, "色").child().desc("矢印は画面の端を向く")),
        theme::OpenMark::Image => {
            let none = fo.mark_image.trim().is_empty();
            let file = if none { "画像が選ばれていません" } else { fo.mark_image.as_str() };
            v.push(row(Id::FoPickMark, "画像", image_buttons(&fo.mark_image, false)).child().desc(file));
            if none {
                return;
            }
        }
    }
    v.push(fslider(t, F::FoMarkOp, "不透明度", tl::PCT.ui, "%").child());
    v.push(fslider(t, F::FoMarkSize, "大きさ", tl::OPEN_MARK_SIZE.ui, "%").child().desc("フォルダアイコンの幅に対する割合"));
}

/// 開いたフォルダのページ。上に表示形式の切り替えを置く。
pub(super) fn folder_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    let view = ed_view();
    // 編集する形式（見た目は形式ごとに別々。プレビューもこの形式）
    let sel = FolderView::ALL.iter().position(|x| *x == view).unwrap_or(1);
    v.push(row(Id::EdFolderView, "", Ctl::Segmented { items: FolderView::ALL.iter().map(|x| x.label()).collect(), sel }));
    match ed.part {
        Part::FoBack => fo_back_rows(ed, v),
        Part::FoHover => fo_hover_rows(ed, v),
        Part::FoText => fo_text_rows(ed, v),
        Part::FoLayout => fo_layout_rows(t, v),
        Part::FoBackdrop => fo_backdrop_rows(t, v),
        _ => {}
    }
}

/// 開いたフォルダの背景（縦に展開は使わない）。
fn fo_back_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    let view = ed_view();
    let fo = t.folder.style(view);
    let grid = view == FolderView::Grid;
    if view == FolderView::List {
        v.push(header("フォルダの背景"));
        v.push(row(Id::None, "「縦に展開」では使わない", Ctl::Value(String::new())).desc("この形式には背景がない。上で「吹き出し」か「パネル」を選ぶと設定できる"));
        return;
    }
    v.push(header("フォルダの背景"));
    let kinds: Vec<String> = PanelBg::ALL.iter().map(|x| x.label().to_string()).collect();
    v.push(row(Id::F(F::FoBg), "背景の種類", Ctl::Combo { items: kinds, sel: get_f(t, F::FoBg) }));
    let size = ed.fo_img.as_ref().map(|x| (x.1.w as i32, x.1.h as i32));
    if fo.bg != PanelBg::Shape {
        let file = if fo.image.trim().is_empty() { "画像が選ばれていません".to_string() } else { fo.image.clone() };
        let desc = match size {
            Some((w, h)) => format!("{file}（{w}×{h}）"),
            None if fo.image.trim().is_empty() => file,
            None => format!("{file}（読み込めない。図形で表示中）"),
        };
        v.push(row(Id::FoPickImage, "画像", image_buttons(&fo.image, false)).desc(&desc));
        if size.is_some() {
            let pv = if fo.bg == PanelBg::Slice { Pv::FoSlice } else { Pv::FoFixed };
            v.push(row(Id::EdPreview, "", Ctl::Preview(300.0, pv)).child());
        }
        // 画像を選ぶまでは、画像の使い方の項目を出さない
        if fo.image.trim().is_empty() {
            return;
        }
        v.push(fslider(t, F::FoImgScale, "拡大率", tl::FO_IMG_SCALE.ui, "%"));
    }
    let (iw, ih) = size.unwrap_or((512, 512));
    match fo.bg {
        PanelBg::Slice => {
            quad_rows(ed, Quad::Folder, ("伸ばさない縁", "線の内側だけを伸ばす"), fo.slice, (iw, ih), v);
            v.push(fslider(t, F::FoPad, "内側の余白", tl::FO_PAD.ui, "px").desc("画像の縁からアイテムまで"));
            if !grid {
                v.push(ftoggle(t, F::FoShowArrow, "矢印を表示する").desc("オフにすると、しっぽの画像を選んでいても出さない"));
            }
            if !grid && fo.show_arrow {
                let tail = if fo.tail.trim().is_empty() { "なし".to_string() } else { fo.tail.clone() };
                v.push(
                    row(Id::FoPickTail, "しっぽの画像", image_buttons(&fo.tail, true))
                        .child()
                        .desc(&format!("{tail}。下のドック用に作る。ほかの向きでは回して使う")),
                );
            }
        }
        PanelBg::Fixed => {
            v.push(fslider(t, F::FoAreaL, "アイテムを並べる範囲（左）", (0, iw), "px").desc("幅か高さが 0 なら画像全体"));
            v.push(fslider(t, F::FoAreaT, "範囲（上）", (0, ih), "px").child());
            v.push(fslider(t, F::FoAreaW, "範囲（幅）", (0, iw), "px").child());
            v.push(fslider(t, F::FoAreaH, "範囲（高さ）", (0, ih), "px").child());
            v.push(fslider(t, F::FoMinScale, "縮める下限", tl::FO_MIN_SCALE.ui, "%").desc("入りきらないとき、アイコンをここまで縮める"));
            v.push(fslider(t, F::FoTitleX, "フォルダ名の位置（横）", (0, iw), "px").desc("配置が中央なら文字の中心、左なら文字の左端"));
            v.push(fslider(t, F::FoTitleY, "フォルダ名の位置（縦）", (0, ih), "px").child().desc("文字の上端"));
            v.push(fslider(t, F::FoImageX, "画像の位置の調整（横）", tl::FO_IMAGE_POS.ui, "px"));
            v.push(fslider(t, F::FoImageY, "画像の位置の調整（縦）", tl::FO_IMAGE_POS.ui, "px").child());
            v.push(ftoggle(t, F::FoFlip, "左右反転").desc("範囲とフォルダ名の位置も反転する"));
        }
        PanelBg::Shape => {
            v.push(fcolor(t, F::FoPanel, "背景の色"));
            v.push(fslider(t, F::FoPanelOp, "不透明度", tl::PCT.ui, "%").child());
            v.push(ftoggle(t, F::FoGrad, "グラデーション").desc("上から下へ"));
            if fo.gradient {
                v.push(fcolor(t, F::FoPanel2, "下の色").child());
                v.push(fslider(t, F::FoPanel2Op, "不透明度", tl::PCT.ui, "%").child());
            }
            v.push(fslider(t, F::FoRadius, "角丸", tl::FO_RADIUS.ui, "px"));
            v.push(fslider(t, F::FoPad, "内側の余白", tl::FO_PAD.ui, "px"));
            if !grid {
                v.push(ftoggle(t, F::FoShowArrow, "矢印を表示する"));
                if fo.show_arrow {
                    v.push(fslider(t, F::FoArrow, "矢印の大きさ", tl::FO_ARROW.ui, "px").child());
                }
            }
            v.push(fslider(t, F::FoBorderW, "縁取りの太さ", tl::FO_BORDER_W.ui, "px").desc("0 で縁取りなし"));
            if fo.border_w > 0 {
                v.push(fcolor(t, F::FoBorder, "色").child());
                v.push(fslider(t, F::FoBorderOp, "不透明度", tl::PCT.ui, "%").child());
            }
            v.push(ftoggle(t, F::FoShadow, "影"));
            if fo.shadow {
                v.push(fcolor(t, F::FoShadowColor, "色").child());
                v.push(fslider(t, F::FoShadowOp, "不透明度", tl::PCT.ui, "%").child());
                v.push(fslider(t, F::FoShadowSize, "ぼかし", tl::FO_SHADOW_SIZE.ui, "px").child());
                v.push(fslider(t, F::FoShadowY, "ずらす（縦）", tl::FO_SHADOW_Y.ui, "px").child().desc("プラスで下へ"));
            }
        }
    }
}

fn fo_backdrop_rows(t: &Theme, v: &mut Vec<Row>) {
    let view = ed_view();
    let fo = t.folder.style(view);
    if view != FolderView::Grid {
        v.push(header("画面全体の背景"));
        v.push(row(Id::None, "「パネル」だけで使う", Ctl::Value(String::new())).desc("上で「パネル」を選ぶと設定できる"));
        return;
    }
    v.push(header("画面全体の背景"));
    v.push(ftoggle(t, F::FoBackdrop, "画面全体に背景を出す").desc("フォルダを開いている間、パネルの後ろの画面全体を覆う"));
    if fo.backdrop {
        v.push(fcolor(t, F::FoBackdropColor, "色").child());
        v.push(fslider(t, F::FoBackdropOp, "不透明度", tl::PCT.ui, "%").child());
        let blur_desc = if crate::folder::transparency_enabled() {
            "Windows の「透明効果」がオンのときだけぼける"
        } else {
            "この PC では「透明効果」がオフなので、ぼけない（Windows の設定 → 個人用設定 → 色）"
        };
        v.push(ftoggle(t, F::FoBackdropBlur, "後ろをぼかす").desc(blur_desc).child());
        // ぼかさないテーマは、「透明効果」がオンでもオフでも同じ見え方なので出さない
        if fo.backdrop_blur {
            v.push(ftoggle(t, F::FoBackdropOff, "透明効果がオフのときの不透明度を分ける").desc("プレビューの「透明効果」を外すと、見え方を確かめられる").child());
            if fo.backdrop_op_off.is_some() {
                v.push(fslider(t, F::FoBackdropOpOff, "透明効果がオフのときの不透明度", tl::PCT.ui, "%").child());
            }
        }
    }
}

/// フォルダ名とアイテムの名前（縦に展開の名前は、ふだんはドックのラベルと同じ見た目で出す）。
fn fo_text_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    let view = ed_view();
    let fo = t.folder.style(view);
    let list = view == FolderView::List;
    let font = fo.font_or(&t.label.font).to_string();
    if !list {
        v.push(header("文字"));
        let items = folder_font_items(ed);
        let fsel = if fo.font.is_empty() { 0 } else { items.iter().skip(1).position(|x| x == &fo.font).map(|i| i as i32 + 1).unwrap_or(0) };
        v.push(row(Id::FoFont, "フォント", Ctl::Combo { items, sel: fsel }).desc("フォルダ名とアイテムの名前に使う"));

        v.push(header("フォルダ名"));
        v.push(row(Id::EdPreview, "表示", Ctl::Value(String::new())).desc("フォルダの名前が空欄なら出さない。名前は右クリックメニューで変えられる"));
        v.push(fslider(t, F::FoTitleSize, "文字サイズ", tl::FO_TITLE_SIZE.ui, "px"));
        weight_rows(v, t, &font, fo.title_weight, Id::FoTitleWeight, F::FoTitleWeight, false);
        v.push(fcolor(t, F::FoTitleColor, "文字色"));
        v.push(fslider(t, F::FoTitleOp, "不透明度", tl::PCT.ui, "%").child());
        let aligns = theme::TitleAlign::ALL.iter().map(|x| x.label().to_string()).collect();
        v.push(row(Id::F(F::FoTitleAlign), "配置", Ctl::Combo { items: aligns, sel: get_f(t, F::FoTitleAlign) }));
        let line = if fo.title_line.trim().is_empty() { "なし".to_string() } else { fo.title_line.clone() };
        v.push(
            row(Id::FoPickLine, "飾り線", image_buttons(&fo.title_line, true))
                .desc(&format!("{line}。フォルダ名の下の中央に置く画像")),
        );
        if !fo.title_line.trim().is_empty() {
            v.push(fslider(t, F::FoLineScale, "拡大率", tl::FO_LINE_SCALE.ui, "%").child());
            v.push(fslider(t, F::FoLineY, "位置の調整", tl::FO_LINE_Y.ui, "px").child().desc("プラスで下へ"));
        }
    }

    v.push(header("アイテムの名前"));
    v.push(ftoggle(t, F::FoNames, "名前を表示"));
    if fo.names {
        v.push(ftoggle(t, F::FoNameAuto, "ラベルと同じ文字サイズ").child());
        if fo.name_size > 0 {
            v.push(fslider(t, F::FoNameSize, "文字サイズ", tl::FO_NAME_SIZE.ui, "px").child());
        }
        if !list {
            weight_rows(v, t, &font, fo.name_weight, Id::FoNameWeight, F::FoNameWeight, true);
            v.push(fcolor(t, F::FoText, "文字色").child());
            v.push(fslider(t, F::FoTextOp, "不透明度", tl::PCT.ui, "%").child());
        } else {
            let desc = "オフにすると、「縦に展開」だけの見た目を決められる";
            v.push(ftoggle(t, F::LlSame, "ドックのラベルと同じ見た目").desc(desc).child());
            if let Some(l) = &t.folder.list_label {
                look_rows(ed, l, true, v);
            }
        }
    }
}

fn fo_layout_rows(t: &Theme, v: &mut Vec<Row>) {
    let view = ed_view();
    let list = view == FolderView::List;
    let grid = view == FolderView::Grid;
    v.push(header("大きさと間隔"));
    v.push(fslider(t, F::FoIconScale, "アイコンの大きさ", tl::FO_ICON_SCALE.ui, "%").desc("ドックのアイコンの大きさに対する割合"));
    if list {
        v.push(fslider(t, F::FoListGap, "アイコンの間隔", tl::FO_LIST_GAP.ui, "px"));
    } else {
        v.push(fslider(t, F::FoGapX, "アイテムの間隔（横）", tl::FO_GAP.ui, "px").desc("0 で既定（アイコンの大きさから決まる間隔）。マイナスで詰める"));
        v.push(fslider(t, F::FoGapY, "アイテムの間隔（縦）", tl::FO_GAP.ui, "px").desc("0 で既定（アイコンの大きさから決まる間隔）。マイナスで詰める"));
    }
    if !grid {
        let to = if list { "フォルダアイコンから中身まで" } else { "フォルダアイコンから吹き出しまで" };
        v.push(fslider(t, F::FoOffset, "ドックからの距離", tl::FO_OFFSET.ui, "px").desc(&format!("{to}。0 で既定（6 px）")));
    }
    v.push(header("1 ページに並べる数"));
    if list {
        v.push(fslider(t, F::FoMaxRows, "最大数", tl::FO_MAX.ui, "個").desc("0 で自動（画面に入る数まで）。入りきらない分は次のページに分ける"));
    } else {
        // 画像をそのまま背景にするときは、並べる範囲に入る数が上限になる
        let (cols, rows) = if t.folder.style(view).bg == theme::PanelBg::Fixed {
            ("0 で自動（範囲に入る数まで）", "0 で自動（範囲に入る数まで）。入りきらない分は次のページに分ける")
        } else {
            ("0 で自動（最大 5 個）", "0 で自動（画面に入る数まで）。入りきらない分は次のページに分ける")
        };
        v.push(fslider(t, F::FoMaxCols, "横の最大数", tl::FO_MAX.ui, "個").desc(cols));
        v.push(fslider(t, F::FoMaxRows, "縦の最大数", tl::FO_MAX.ui, "個").desc(rows));
    }
}

fn fo_hover_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    hl_rows(t, &t.folder.style(ed_view()).highlight, |x| x.1, (false, ed.folder_hl_each[view_index()]), v);
}

/// ドックのハイライト。
fn dock_hover_rows(ed: &Ed, v: &mut Vec<Row>) {
    let t = &ed.theme;
    v.push(header("ハイライト"));
    let own = with_dock(|d| d.cfg.highlight).flatten();
    v.push(std_toggle(t, F::StdHighlight, words::HIGHLIGHT, own));
    // 実際に付けないときは、見た目の項目を出さない
    if own.unwrap_or(t.standard.highlight) {
        hl_rows(t, &t.dock_highlight, |x| x.2, (true, ed.dock_hl_each), v);
    }
}

/// 標準スタイルの切り替えを、見た目を決めるページにも出す（「テーマ」のページと同じ項目）。
/// `own` は本体の設定。
fn std_toggle(t: &Theme, x: F, label: &str, own: Option<bool>) -> Row {
    ftoggle(t, x, label).desc("「テーマ」のページの標準スタイルと同じ項目").off_by(own)
}

impl Row {
    /// 本体の設定（`own`）で決めている間は、テーマの切り替えが効かない。灰色にして、実際に使われる値を見せる。
    fn off_by(self, own: Option<bool>) -> Row {
        let Some(x) = own else { return self };
        let Ctl::Toggle(theme) = self.ctl else { return self };
        let mut r = self.desc(&format!("本体の設定が優先されている。テーマの既定：{}", if theme { "オン" } else { "オフ" }));
        r.ctl = Ctl::Toggle(x);
        r.disabled = true;
        r
    }
}

/// ハイライトの項目の行。`pick` で、どこのハイライトの項目かを選ぶ。`each` は、余白を横と縦で個別に設定するか。
fn hl_rows(t: &Theme, h: &theme::Highlight, pick: fn(&(Hl, F, F)) -> F, (dock, each): (bool, bool), v: &mut Vec<Row>) {
    let f = |k: Hl| HL_KEYS.iter().find(|x| x.0 == k).map(pick).unwrap_or(F::FoHlFill);
    v.push(header("塗り"));
    v.push(ftoggle(t, f(Hl::Fill), "塗る"));
    if h.fill {
        v.push(fcolor(t, f(Hl::Color), "色").child());
        v.push(fslider(t, f(Hl::Op), "不透明度", tl::PCT.ui, "%").child());
        v.push(ftoggle(t, f(Hl::Grad), "グラデーション").child().desc("上の色から下の色へ"));
        if h.gradient {
            v.push(fcolor(t, f(Hl::Color2), "下の色").child());
            v.push(fslider(t, f(Hl::Op2), "下の色の不透明度", tl::PCT.ui, "%").child());
        }
    }
    v.push(header("縁取り"));
    v.push(fslider(t, f(Hl::BorderW), "縁取りの太さ", tl::HL_BORDER_W.ui, "px").desc("0 で縁取りなし"));
    if h.border_w > 0 {
        v.push(fcolor(t, f(Hl::Border), "色").child());
        v.push(fslider(t, f(Hl::BorderOp), "不透明度", tl::PCT.ui, "%").child());
    }
    // 塗りも縁取りも無ければ、形や重ね方は効かない
    if !h.fill && h.border_w <= 0 {
        return;
    }
    v.push(header("形と重ね方"));
    if !dock {
        let ranges = theme::HlRange::ALL.iter().map(|x| x.label().to_string()).collect();
        v.push(row(Id::F(f(Hl::Range)), "囲む範囲", Ctl::Combo { items: ranges, sel: get_f(t, f(Hl::Range)) }).desc("「枠全体」は、クリックできる範囲と同じ"));
    }
    if !each {
        let from = if dock { "アイコン" } else { "囲む範囲" };
        v.push(slider(Id::HlPadAll(dock), "余白", tl::HL_PAD.ui, h.pad_x, "px").desc(&format!("{from}から広げる大きさ。マイナスで縮める")));
    }
    let r = row(Id::HlPadEach(dock), "余白の横と縦を個別に設定", Ctl::Toggle(each));
    v.push(if each { r } else { r.child() });
    if each {
        let (x, y) = if dock { ("アイコンが並ぶ向き。マイナスで縮める", "並びと直角の向き。マイナスで縮める") } else { ("マイナスで縮める", "マイナスで縮める") };
        v.push(fslider(t, f(Hl::PadX), "余白（横）", tl::HL_PAD.ui, "px").child().desc(x));
        v.push(fslider(t, f(Hl::PadY), "余白（縦）", tl::HL_PAD.ui, "px").child().desc(y));
    }
    v.push(fslider(t, f(Hl::Radius), "角丸", tl::HL_RADIUS.ui, "px"));
    let layers = vec!["アイコンの後ろ".to_string(), "アイコンの手前".to_string()];
    v.push(row(Id::F(f(Hl::Layer)), "重ね方", Ctl::Combo { items: layers, sel: get_f(t, f(Hl::Layer)) }));
    v.push(fslider(t, f(Hl::Press), "押している間の濃さ", tl::HL_PRESS.ui, "%").desc("ふだんの濃さに対する割合。100% で変わらない"));
}

pub(super) fn sep_rows(t: &Theme, each: bool, v: &mut Vec<Row>) {
    let sp = &t.sep;
    v.push(header("区切り"));
    let shapes = SepShape::ALL.iter().map(|x| x.label().to_string()).collect();
    v.push(
        row(Id::F(F::SpShape), "形", Ctl::Combo { items: shapes, sel: get_f(t, F::SpShape) })
            .desc("区切りは、右クリックメニューの「アイテムの追加」→「区切り」で入れる"),
    );
    if sp.shape != SepShape::Blank {
        v.push(fcolor(t, F::SpColor, "色").child());
        v.push(fslider(t, F::SpOp, "不透明度", tl::PCT.ui, "%").child());
    }
    match sp.shape {
        SepShape::Line => {
            v.push(fslider(t, F::SpWidth, "太さ", tl::SP_WIDTH.ui, "px").child());
            v.push(fslider(t, F::SpRadius, "角丸", tl::SP_RADIUS.ui, "px").child());
        }
        SepShape::Dots => {
            v.push(fslider(t, F::SpDots, "点の数", tl::SP_DOTS.ui, "個").child());
            v.push(fslider(t, F::SpDotSize, "点の大きさ", tl::SP_DOT_SIZE.ui, "px").child());
        }
        SepShape::Circle => v.push(fslider(t, F::SpCircle, "丸の大きさ", tl::SP_CIRCLE.ui, "px").child()),
        SepShape::Blank => {}
    }
    v.push(header("配置"));
    v.push(fslider(t, F::SpMargin, "前後の余白", tl::SP_MARGIN.ui, "px").desc("区切りの前後だけ、アイコンの間隔の代わりに使う"));
    if sp.shape != SepShape::Blank {
        if !each {
            v.push(slider(Id::SepAll, "上下の余白", tl::SP_ENDS.ui, t.sep.edge_margin, "px").desc("背景の縁から空ける長さ"));
        }
        let r = row(Id::SepEach, "画面側と内側を個別に設定", Ctl::Toggle(each));
        v.push(if each { r } else { r.child() });
        if each {
            v.push(fslider(t, F::SpEdge, words::NEAR, tl::SP_ENDS.ui, "px").child().desc("画面の端に近い側"));
            v.push(fslider(t, F::SpInner, "内側", tl::SP_ENDS.ui, "px").child());
        }
    }
}

