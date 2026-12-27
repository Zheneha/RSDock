//! 設定ウィンドウとテーマエディタ：テーマエディタの操作

#[allow(unused_imports)]
use super::*;

// ---------------------------------------------------------------------------
// テーマエディタの操作

/// 画像を読めなかったときの知らせ（大きすぎるときも同じ）。
fn bad_image() -> String {
    format!("画像を読み込めませんでした。\n\n読み込める大きさは、縦横それぞれ {} px、全体で {} 万画素までです。", icons::MAX_SIDE, icons::MAX_PIXELS / 10_000)
}

pub(super) fn decode(p: &std::path::Path) -> Option<IconImage> {
    unsafe {
        use windows::Win32::Graphics::Imaging::{CLSID_WICImagingFactory, IWICImagingFactory};
        use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_INPROC_SERVER};
        let wic: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        icons::decode_file(&wic, &p.to_string_lossy())
    }
}

/// 画像ファイルの上書きを確かめるタイマー（エディタに戻ってきたとき）
pub(super) const FILES_TIMER_ID: usize = 9;

/// テーマの画像が書き換えられていれば、線の値はそのままで、エディタとドックの画像を読み直す。
pub(super) fn refresh_images() {
    if with_dock(|d| d.refresh_theme_images()).unwrap_or(false) {
        load_image();
        push_preview();
    }
}

/// 「再読み込み」: 線の値はそのままで、テーマの画像をすべて読み直す。
pub(super) fn reload_images() {
    with_dock(|d| d.reload_theme_images());
    load_image();
    push_preview();
}

/// テーマの画像を読み直す（プレビュー用）。
pub(super) fn load_image() {
    with_dock(|d| d.refresh_theme_images());
    let Some(path) = with_s(|s| s.ed.theme.image_path(&s.ed.dir)) else { return };
    let img = path.as_ref().and_then(|p| decode(p));
    with_s(|s| {
        s.ed.img = img;
        s.ed.bmp = None;
        // 開いたフォルダの画像は、プレビューを描き直すときに読む
        s.ed.fo_img = None;
        s.ed.fo_bmp = None;
    });
}

thread_local! {
    /// ドックとプレビューの描き直しを待っている（スライダーのドラッグ中などに、まとめて 1 回にする）
    static PREVIEW_PENDING: Cell<bool> = const { Cell::new(false) };
}

/// まとめた描き直しに使うタイマー
pub(super) const PREVIEW_TIMER_ID: usize = 7;

/// 編集中のテーマをドックに表示する。
/// スライダーのドラッグなどで続けて呼ばれても、描き直しはメッセージが途切れたときの 1 回にまとめる。
pub(super) fn push_preview() {
    if active() != Win::Editor {
        return push_preview_now();
    }
    let Some(h) = hwnd_of(Win::Editor) else { return push_preview_now() };
    if !PREVIEW_PENDING.with(|p| p.replace(true)) {
        // 0 ms のタイマーは、ほかのメッセージ（マウスの移動など）を処理し終えたあとに届く
        unsafe { SetTimer(h, PREVIEW_TIMER_ID, 0, None) };
    }
}

/// 待っている描き直しを今行う（タイマーから、または保存などの前に呼ぶ）。
pub(super) fn flush_preview() {
    if let Some(h) = hwnd_of(Win::Editor) {
        unsafe {
            let _ = KillTimer(h, PREVIEW_TIMER_ID);
        }
    }
    if PREVIEW_PENDING.with(|p| p.replace(false)) {
        push_preview_now();
        invalidate();
    }
}

/// 待っている描き直しを捨てる（エディタを閉じるとき）。
pub(super) fn drop_preview() {
    PREVIEW_PENDING.with(|p| p.set(false));
}

fn push_preview_now() {
    if let Some(t) = with_s(|s| s.ed.theme.clone()) {
        with_dock(|d| d.set_preview_theme(Some(t)));
    }
    update_sample();
}

/// テーマエディタのプレビューの見本を、ドックに描き直してもらう。
pub(super) fn update_sample() {
    if active() != Win::Editor {
        return;
    }
    // 開いたフォルダの背景の画像の大きさ（範囲のスライダーの上限に使う）
    let want = with_s(|s| {
        let f = s.ed.theme.folder.style(ed_view()).image.trim().to_string();
        if f.is_empty() {
            return None;
        }
        let p = std::path::Path::new(&f);
        Some(if p.is_absolute() { p.to_path_buf() } else { s.ed.dir.join(&s.ed.theme.name).join(p) })
    })
    .flatten();
    let have = with_s(|s| s.ed.fo_img.as_ref().map(|x| x.0.clone())).flatten();
    let key = want.as_ref().map(|p| p.to_string_lossy().into_owned());
    if key != have {
        let info = want.and_then(|p| decode(&p).map(|i| (p.to_string_lossy().into_owned(), i)));
        with_s(|s| {
            s.ed.fo_img = info;
            s.ed.fo_bmp = None;
        });
    }
    // 開いている間のアイコンは、フォルダを開いた見本でないと見えない
    let eject = with_dock(|d| d.cfg.folder_eject).unwrap_or(true);
    let folder = with_s(|s| (s.ed.part.folder() || s.ed.part == Part::Tile && eject && s.ed.theme.folder.mark != theme::OpenMark::None).then_some((ed_view(), s.ed.folder_title, s.ed.preview_trans))).flatten();
    let smp = with_dock(|d| match folder {
        Some((view, title, trans)) => d.render_folder_sample(view, title, trans),
        None => d.render_sample(),
    })
    .flatten();
    with_s(|s| {
        s.ed.sample = smp;
        s.ed.sample_bmp = None;
    });
}

/// 編集中のテーマを差し替える（読み込み・保存・削除のあと）。
pub(super) fn set_editor_theme(th: Theme) {
    // 「フォルダ」で選ぶ形式は、そのテーマの標準スタイルの形式から始める
    ED_VIEW.with(|c| c.set(th.standard.view));
    with_s(|s| {
        s.ed.theme = th.clone();
        s.ed.saved = th;
        s.ed.detect_each();
    });
    load_image();
}

/// 確認のダイアログ（自前の描画、閉じるまで今のウィンドウは操作できない）。選んだボタンの番号、取り消しなら None。
pub(super) fn ask(text: &str, buttons: &[&str], default: usize) -> Option<usize> {
    let title = if active() == Win::Editor { "テーマエディタ" } else { crate::words::DOCK_SETTINGS };
    crate::input::ask(cur_hwnd().unwrap_or_default(), title, text, buttons, default)
}

/// 知らせるだけのダイアログ（OK だけ）。
pub(super) fn notice(text: &str) {
    ask(text, &["OK"], 0);
}

/// 配布されたテーマ（zip）を読み込む。読み込んだら、使うかどうかを聞く。
pub fn import_theme() {
    let Some(dir) = with_dock(|d| d.themes_dir()) else { return };
    let Some(zip) = open_file("テーマ (*.zip)\0*.zip\0すべてのファイル\0*.*\0\0", w!("テーマを読み込む")) else { return };
    let zip = std::path::PathBuf::from(zip);
    // テーマエディタから読み込むときは、保存していない変更を先に確かめてある
    let asked = active() == Win::Editor;
    let r = theme::import_zip(&zip, &dir, |name| {
        match ask(&format!("「{name}」というテーマは既にあります。"), &["上書きする", "別の名前で追加", "読み込まない"], 1) {
            Some(0) if !asked && editing(name) == Some(true) => {
                let text = format!("テーマエディタに、「{name}」の保存していない変更があります。上書きすると、その変更は失われます。");
                (ask(&text, &["上書きする", "読み込まない"], 1) == Some(0)).then_some(true)
            }
            Some(0) => Some(true),
            Some(1) => Some(false),
            _ => None,
        }
    });
    if let Ok(names) = &r {
        // 上書きしたテーマを使っているか編集しているなら、新しい内容に読み直す
        for name in names.iter().filter(|n| editing(n).is_some()) {
            with_win(Win::Editor, || set_editor_theme(theme::load(&dir, name)));
            with_dock(|d| d.set_preview_theme(None));
        }
        with_dock(|d| {
            if names.iter().any(|n| n.eq_ignore_ascii_case(&d.cfg.theme)) {
                d.reload_theme_images();
            }
        });
    }
    refresh();
    match r {
        Err(e) => notice(&e),
        Ok(names) if names.is_empty() => {}
        Ok(names) if names.len() == 1 => {
            if ask(&format!("テーマ「{}」を読み込みました。このテーマを使いますか？", names[0]), &["使う", "使わない"], 0) == Some(0) {
                use_theme(&names[0]);
            }
        }
        Ok(names) => {
            notice(&format!("テーマを読み込みました：{}", names.join("、")));
        }
    }
    crate::log!("テーマの読み込み: {}", zip.display());
}

/// テーマエディタで開いているテーマが `name` なら、保存していない変更があるか。
fn editing(name: &str) -> Option<bool> {
    hwnd_of(Win::Editor)?;
    with_win(Win::Editor, || with_s(|s| s.ed.theme.name.eq_ignore_ascii_case(name).then(|| s.ed.dirty()))).flatten()
}

/// テーマのフォルダをエクスプローラーで開く（無ければ作る）。
pub fn open_themes_folder() {
    if let Some(dir) = with_dock(|d| d.themes_dir()) {
        let _ = std::fs::create_dir_all(&dir);
        crate::launch::open_file(&dir);
    }
}

/// 使うテーマを変える。テーマエディタが開いていて編集中でなければ、エディタも選んだテーマにする。
pub fn use_theme(name: &str) {
    with_dock(|d| {
        d.cfg.theme = name.to_string();
        d.apply_config();
        d.save();
    });
    refresh();
    with_win(Win::Editor, || {
        if with_s(|s| !s.ed.dirty()).unwrap_or(false) {
            let dir = with_s(|s| s.ed.dir.clone()).unwrap_or_default();
            set_editor_theme(theme::load(&dir, name));
            update_sample();
            invalidate();
        }
    });
}

/// 保存していない変更を捨ててよいか確かめる。false なら中止。
pub(super) fn confirm_discard() -> bool {
    let dirty = with_s(|s| s.ed.dirty()).unwrap_or(false);
    if !dirty {
        return true;
    }
    match ask("テーマに保存していない変更があります。保存しますか？", &["保存する", "保存しない", "キャンセル"], 0) {
        Some(0) => {
            save_theme();
            !with_s(|s| s.ed.dirty()).unwrap_or(false)
        }
        Some(1) => true,
        _ => false,
    }
}

/// ほかのテーマと重ならない名前（重なるなら末尾に番号を付ける）。
pub(super) fn unique_name(base: &str, used: &[String]) -> String {
    let taken = |n: &str| used.iter().any(|u| u.eq_ignore_ascii_case(n));
    if !taken(base) {
        return base.to_string();
    }
    (2..).map(|i| format!("{base} {i}")).find(|n| !taken(n)).unwrap_or_default()
}

/// 新しいテーマを作る。`copy` なら今のテーマ（保存済みの内容と、テーマのフォルダの画像やアイコン）を複製し、
/// そうでなければ「標準」の初めの見た目から作る。名前を聞いてすぐに保存し、ドックで使うテーマにする。
pub(super) fn new_theme(copy: bool) {
    if !confirm_discard() {
        return;
    }
    let Some((saved, used)) = with_s(|s| (s.ed.saved.clone(), theme::list(&s.ed.dir))) else { return };
    let base = if copy { format!("{} のコピー", saved.name) } else { "新しいテーマ".to_string() };
    let init = unique_name(&base, &used);
    let title = if copy { "テーマを複製" } else { "新しいテーマ" };
    let Some((name, overwrite)) = ask_theme_name(title, &init, None) else { return };
    let (th, src) = if copy { (saved.clone(), Some(saved.name.clone())) } else { (theme::builtin(), None) };
    if store_as(th, src.as_deref(), &name, overwrite) {
        go_part(0);
    }
}

/// テーマの名前を聞く。使えない名前なら聞き直す。既にある名前なら、`rename` では聞き直し、
/// そうでなければ上書きしてよいか確かめる（はい = (名前, true)）。`keep` の名前はそのまま使える。
pub(super) fn ask_theme_name(title: &str, initial: &str, keep: Option<&str>) -> Option<(String, bool)> {
    let dir = with_s(|s| s.ed.dir.clone())?;
    let owner = cur_hwnd().unwrap_or_default();
    let mut init = initial.to_string();
    loop {
        let raw = crate::input::prompt(owner, title, "テーマの名前", &init)?;
        let name = theme::sanitize_name(&raw);
        init = raw;
        if name.is_empty() {
            notice("名前を入れてください。");
            continue;
        }
        if keep.is_some_and(|k| k.eq_ignore_ascii_case(&name)) || !dir.join(&name).exists() {
            return Some((name, false));
        }
        if keep.is_some() {
            notice(&format!("「{name}」は既にあります。別の名前にしてください。"));
            continue;
        }
        match ask(&format!("「{name}」は既にあります。上書きしますか？"), &["上書きする", "名前を変える", "キャンセル"], 1) {
            Some(0) => return Some((name, true)),
            Some(1) => {}
            _ => return None,
        }
    }
}

/// `th` を `name` のテーマとして保存し、ドックで使うテーマにする。別の名前にするときは、
/// `src` のテーマのフォルダ（画像やアイコン）を先にコピーして引き継ぐ。`overwrite` なら同じ名前のテーマを置き換える。
pub(super) fn store_as(mut th: Theme, src: Option<&str>, name: &str, overwrite: bool) -> bool {
    let Some(dir) = with_s(|s| s.ed.dir.clone()) else { return false };
    if !theme::is_safe_name(name) {
        notice(&format!("「{name}」はテーマの名前に使えません。"));
        return false;
    }
    let dest = dir.join(name);
    if dest.exists() && !overwrite && !src.is_some_and(|x| x.eq_ignore_ascii_case(name)) {
        notice(&format!("「{name}」は既にあります。"));
        return false;
    }
    th.name = name.to_string();
    if let Err(e) = write_theme_safely(&mut th, &dir, src) {
        notice(&format!("保存できませんでした（元のテーマはそのまま残っています）: {e}"));
        return false;
    }
    crate::log!("テーマを保存: {name}");
    // 保存したテーマをドックで使う
    with_dock(|d| {
        d.cfg.theme = name.to_string();
        d.save();
        d.set_preview_theme(None);
        d.apply_config();
    });
    set_editor_theme(th);
    refresh();
    true
}

/// テーマを `dir\<th.name>` に保存する。作業用のフォルダに全部書いてから入れ替えるので、
/// 途中で失敗しても、元のテーマ（同じ名前のフォルダ）は消えない。
/// `src` のテーマのフォルダ（画像やアイコン）を引き継ぐ。同じ名前への上書きなら、そのフォルダを引き継ぐ。
fn write_theme_safely(th: &mut Theme, dir: &std::path::Path, src: Option<&str>) -> std::io::Result<()> {
    let name = th.name.clone();
    theme::replace_dir(dir, &name, |work| {
        // 引き継ぐフォルダ: 別の名前なら元のテーマ、同じ名前なら今のフォルダ
        let from = src.filter(|x| theme::is_safe_name(x)).map(|x| dir.join(x)).filter(|p| p.is_dir());
        if let Some(from) = from {
            theme::copy_dir(&from, work)?;
        }
        // 相対パスの画像は、作業用のフォルダの中にあるものとして読む
        th.save_into(work)
    })
}

/// テーマのフォルダの中のファイルなら、そのフォルダからの相対パスにする（外のファイルはそのまま）。
fn rel_to_theme(path: &str) -> String {
    let base = with_s(|s| s.ed.dir.join(&s.ed.theme.name));
    if let Some(base) = base {
        if let Ok(r) = std::path::Path::new(path).strip_prefix(&base) {
            if let Some(r) = r.to_str() {
                return r.to_string();
            }
        }
    }
    path.to_string()
}

/// 今のテーマに上書きで保存する。
pub(super) fn save_theme() {
    let Some(th) = with_s(|s| s.ed.theme.clone()) else { return };
    if th.name.trim().is_empty() {
        save_as_theme();
        return;
    }
    let name = th.name.clone();
    store_as(th, Some(&name), &name, false);
}

/// 編集中の内容を、別の名前のテーマとして保存する。元のテーマは最後に保存した内容のまま残る。
pub(super) fn save_as_theme() {
    let Some((th, used)) = with_s(|s| (s.ed.theme.clone(), theme::list(&s.ed.dir))) else { return };
    let init = unique_name(&format!("{} のコピー", th.name), &used);
    let Some((name, overwrite)) = ask_theme_name("名前を付けて保存", &init, None) else { return };
    let src = th.name.clone();
    store_as(th, Some(&src), &name, overwrite);
}

/// 保存済みのテーマの名前（フォルダの名前）を変える。保存していない変更は残る。
pub(super) fn rename_theme() {
    let Some((old, dir)) = with_s(|s| (s.ed.saved.name.clone(), s.ed.dir.clone())) else { return };
    if !theme::exists(&dir, &old) {
        return;
    }
    let Some((name, _)) = ask_theme_name("名前を変更", &old, Some(&old)) else { return };
    if name == old {
        return;
    }
    if let Err(e) = std::fs::rename(dir.join(&old), dir.join(&name)) {
        notice(&format!("名前を変更できませんでした: {e}"));
        return;
    }
    crate::log!("テーマの名前を変更: {old} → {name}");
    with_dock(|d| {
        if d.cfg.theme == old {
            d.cfg.theme = name.clone();
            d.save();
        }
    });
    with_s(|s| {
        s.ed.theme.name = name.clone();
        s.ed.saved.name = name.clone();
    });
    push_preview();
    refresh();
}

/// 色を選ぶ。選んでいる間もプレビューとドックに反映し、キャンセルで元に戻す。
/// `anchor` は色のボタン（クライアント座標の論理 px）。
pub(super) fn pick_color(f: F, cur: u32, anchor: Option<RectF>) {
    let Some(hwnd) = cur_hwnd() else { return };
    let Some((pal, scale)) = with_s(|s| (s.pal, s.scale)) else { return };
    let w = active();
    let mut rc = RECT::default();
    if let Some(a) = anchor {
        let mut pts = [
            POINT { x: (a.l * scale).round() as i32, y: (a.t * scale).round() as i32 },
            POINT { x: (a.r * scale).round() as i32, y: (a.b * scale).round() as i32 },
        ];
        unsafe {
            MapWindowPoints(hwnd, None, &mut pts);
        }
        rc = RECT { left: pts[0].x, top: pts[0].y, right: pts[1].x, bottom: pts[1].y };
    } else {
        unsafe {
            let _ = GetWindowRect(hwnd, &mut rc);
        }
    }
    let recent = with_dock(|d| d.cfg.recent_colors.clone()).unwrap_or_default();
    let got = crate::colorpick::pick(hwnd, rc, cur, recent, pal, move |rgb| {
        with_win(w, || act(Id::F(f), rgb as i32));
    });
    if let Some(rgb) = got {
        with_dock(|d| {
            d.cfg.use_color(rgb);
            d.save();
        });
    }
}

pub(super) fn pick_image() {
    let Some(path) = pick_file() else { return };
    let Some(img) = decode(std::path::Path::new(&path)) else {
        notice(&bad_image());
        return;
    };
    let rel = rel_to_theme(&path);
    // 初期値: 縁は短い辺の 1/4、外側は 0
    let e = (img.w.min(img.h) / 4) as i32;
    with_s(|s| {
        s.ed.theme.kind = Kind::Image;
        s.ed.theme.image.file = rel.clone();
        s.ed.theme.image.slice = [e; 4];
        s.ed.theme.image.outside = [0; 4];
        s.ed.slice_link = Link::default();
        s.ed.out_link = Link::default();
        s.ed.img = Some(img);
        s.ed.bmp = None;
    });
    push_preview();
}

/// 画像のファイルを選ぶ。
pub(super) fn pick_file() -> Option<String> {
    open_file(crate::dialogs::IMAGES, PCWSTR::null())
}

/// 今のウィンドウの上で、ファイルを 1 つ選ぶ。`title` が空なら Windows の標準の題名。
fn open_file(filter: &str, title: PCWSTR) -> Option<String> {
    let mut buf = vec![0u16; 1024];
    let filter: Vec<u16> = filter.encode_utf16().collect();
    let mut ofn = OPENFILENAMEW {
        lStructSize: std::mem::size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: cur_hwnd().unwrap_or_default(),
        lpstrFilter: PCWSTR(filter.as_ptr()),
        lpstrFile: PWSTR(buf.as_mut_ptr()),
        nMaxFile: buf.len() as u32,
        lpstrTitle: title,
        Flags: OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR,
        ..Default::default()
    };
    if !unsafe { GetOpenFileNameW(&mut ofn).as_bool() } {
        return None;
    }
    let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
    Some(String::from_utf16_lossy(&buf[..len]))
}

/// 「画像（そのまま）」の、アイテムを並べる範囲とフォルダ名の位置の初期値。
/// 前の画像と同じ大きさ（前の画像が読めないときは、範囲が収まる）なら None（今のまま使う）。
pub(super) fn area_for(area: [i32; 4], old: Option<(i32, i32)>, (w, h): (i32, i32)) -> Option<([i32; 4], [i32; 2])> {
    let set = area[2] > 0 && area[3] > 0;
    let fits = area[0] + area[2] <= w && area[1] + area[3] <= h;
    if set && old.map_or(fits, |o| o == (w, h)) {
        return None;
    }
    let m = w.min(h) / 10;
    Some(([m, m, w - m * 2, h - m * 2], [w / 2, m / 2]))
}

/// 開いたフォルダの背景（`tail` ならしっぽ）の画像を選ぶ。`button` が 2 なら外す。
pub(super) fn pick_folder_image(tail: bool, button: i32) {
    if button == 2 {
        with_s(|s| s.ed.theme.folder.style_mut(ed_view()).tail.clear());
        push_preview();
        return;
    }
    let old = with_s(|s| s.ed.fo_img.as_ref().map(|(_, i)| (i.w as i32, i.h as i32))).flatten();
    let Some(path) = pick_file() else { return };
    let Some(img) = decode(std::path::Path::new(&path)) else {
        notice(&bad_image());
        return;
    };
    with_s(|s| {
        if !tail {
            *s.ed.link_mut(Quad::Folder) = Link::default();
        }
        let st = s.ed.theme.folder.style_mut(ed_view());
        if tail {
            st.tail = rel_to_theme(&path);
        } else {
            st.image = rel_to_theme(&path);
            // 初期値: 縁は短い辺の 1/4、範囲は画像全体の内側（前の画像と同じ大きさなら、範囲は今のまま）
            let e = (img.w.min(img.h) / 4) as i32;
            st.slice = [e; 4];
            if let Some((area, title)) = area_for(st.area, old, (img.w as i32, img.h as i32)) {
                st.area = area;
                st.title_pos = title;
            }
            if st.bg == PanelBg::Shape {
                st.bg = PanelBg::Slice;
            }
            s.ed.fo_img = Some((path.clone(), img.clone()));
            s.ed.fo_bmp = None;
        }
    });
    push_preview();
}

/// 開いている間のアイコンの画像を選ぶ。
pub(super) fn pick_open_mark() {
    let Some(path) = pick_file() else { return };
    if decode(std::path::Path::new(&path)).is_none() {
        notice(&bad_image());
        return;
    }
    with_s(|s| s.ed.theme.folder.mark_image = rel_to_theme(&path));
    push_preview();
}

/// フォルダ名の飾り線の画像を選ぶ。`button` が 2 なら外す。
pub(super) fn pick_title_line(button: i32) {
    if button == 2 {
        with_s(|s| s.ed.theme.folder.style_mut(ed_view()).title_line.clear());
        push_preview();
        return;
    }
    let Some(path) = pick_file() else { return };
    if decode(std::path::Path::new(&path)).is_none() {
        notice(&bad_image());
        return;
    }
    with_s(|s| s.ed.theme.folder.style_mut(ed_view()).title_line = rel_to_theme(&path));
    push_preview();
}

pub(super) fn delete_theme() {
    let Some((th, dir)) = with_s(|s| (s.ed.theme.clone(), s.ed.dir.clone())) else { return };
    if !theme::exists(&dir, &th.name) {
        return;
    }
    // 最後の 1 つは消さない。消したあとは、一覧の先頭（あれば「標準」）を使う
    let Some(next) = theme::list(&dir).into_iter().find(|n| *n != th.name) else { return };
    if ask(&format!("テーマ「{}」を削除しますか？\nテーマのフォルダごと削除します。元に戻せません。", th.name), &["削除する", "キャンセル"], 1) != Some(0) {
        return;
    }
    if let Err(e) = std::fs::remove_dir_all(dir.join(&th.name)) {
        notice(&format!("削除できませんでした: {e}"));
        return;
    }
    crate::log!("テーマを削除: {}", th.name);
    with_dock(|d| {
        if d.cfg.theme == th.name {
            d.cfg.theme = next.clone();
            d.save();
        }
        d.set_preview_theme(None);
        d.apply_config();
    });
    let now = with_dock(|d| d.cfg.theme.clone()).unwrap_or(next);
    set_editor_theme(theme::load(&dir, &now));
    refresh();
}


#[cfg(test)]
mod tests {
    use super::*;

    fn tmpdir(tag: &str) -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("rdrs-theme-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// 上書き保存すると、テーマのフォルダの画像を引き継いだまま theme.ini が新しくなり、作業用のフォルダは残らない。
    #[test]
    fn overwrite_keeps_assets() {
        let dir = tmpdir("ok");
        let a = dir.join("A");
        std::fs::create_dir_all(&a).unwrap();
        std::fs::write(a.join("theme.ini"), "[Theme]\nPadEdge=1\n").unwrap();
        std::fs::write(a.join("bg.png"), b"img").unwrap();
        let mut th = Theme::parse("[Theme]\nPadEdge=7\n", "A");
        write_theme_safely(&mut th, &dir, Some("A")).unwrap();
        assert!(std::fs::read_to_string(a.join("theme.ini")).unwrap().contains("PadEdge=7"));
        assert_eq!(std::fs::read(a.join("bg.png")).unwrap(), b"img");
        assert_eq!(theme::list(&dir), vec!["A".to_string()]);
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 保存が途中で失敗しても、元のテーマは消えずにそのまま残る。
    #[test]
    fn failed_save_keeps_original() {
        let dir = tmpdir("fail");
        let a = dir.join("A");
        std::fs::create_dir_all(a.join("theme.ini.tmp")).unwrap(); // theme.ini.tmp が書けないようにする
        std::fs::write(a.join("theme.ini"), "[Theme]\nPadEdge=1\n").unwrap();
        let mut th = Theme::parse("[Theme]\nPadEdge=7\n", "A");
        assert!(write_theme_safely(&mut th, &dir, Some("A")).is_err());
        assert!(std::fs::read_to_string(a.join("theme.ini")).unwrap().contains("PadEdge=1"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1, "作業用のフォルダが残った");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn names_and_paths_stay_inside() {
        assert!(theme::is_safe_name("和紙"));
        for bad in ["", "..", ".x", "a\\b", "a/b", "C:"] {
            assert!(!theme::is_safe_name(bad), "{bad}");
        }
        assert_eq!(theme::safe_rel("icons\\a.png"), "icons\\a.png");
        for bad in ["..\\x.png", "C:\\x.png", "\\x.png", "icons\\..\\..\\x.png"] {
            assert_eq!(theme::safe_rel(bad), "", "{bad}");
        }
    }
}
