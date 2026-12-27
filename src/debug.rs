//! 検証用のオプション（コマンドラインの `--` で始まる引数）。
//!
//! ふだんの起動では使わない。読み取りはここに集め、ふだんの処理からは `flags()` で見るだけにする。
//! 設定ファイルを書き換えるものは置かない（検証で使っている ini を壊さないように）。

use std::sync::OnceLock;

/// 起動したときの検証用のオプション。
#[derive(Debug, Default, PartialEq)]
pub struct Flags {
    /// `--preview <番号>`: その番号のアイコンにカーソルがあるものとして表示する
    pub preview: Option<usize>,
    /// `--sweep`: カーソルがドックの上を往復しているものとして動かし、コマの間隔をログに書く
    pub sweep: bool,
    /// `--mem-report`: 手元の画像の量をログに書く
    pub mem_report: bool,
    /// `--scan-report`: 起動中の判定で問い合わせたプロセスをログに書く
    pub scan_report: bool,
    /// `--settings-page <番号>`（0 = 一般 ... 5 = 情報）
    pub settings_page: Option<usize>,
    /// `--theme-part <番号>`（ナビの上からの順番。0 = テーマ、1〜7 = ドック、8〜12 = 開いたフォルダ）
    pub theme_part: Option<usize>,
    /// `--folder-view <番号>`（テーマエディタの「フォルダ」の表示形式）
    pub folder_view: Option<usize>,
    /// `--dump-layout`: 配置をログに書く
    pub dump_layout: bool,
    /// `--props <番号>`: その番号のアイテムのプロパティを開く
    pub props: Option<usize>,
    /// `--open-folder <番号>`: その番号のフォルダを開く
    pub open_folder: Option<usize>,
    /// `--drop-gap <番号>`: 外からドラッグしているときの空きの台を、その番号に置いたままにする（保存はしない）
    pub drop_gap: Option<usize>,
    /// `--menu-at <x> <y>`: 少し待ってから、その点で右クリックしたものとしてメニューを開く
    pub menu_at: Option<(i32, i32)>,
    /// `--color-picker`: 色の選択だけを開き、結果をログに書く
    pub color_picker: bool,
    /// `--dialog`: 確認と入力のダイアログを開き、結果をログに書く
    pub dialog: bool,
}

impl Flags {
    pub fn parse(args: &[String]) -> Flags {
        let has = |k: &str| args.iter().any(|a| a == k);
        let arg = |k: &str, n: usize| args.iter().position(|a| a == k).and_then(|i| args.get(i + n));
        let num = |k: &str| arg(k, 1).and_then(|s| s.parse::<usize>().ok());
        Flags {
            preview: num("--preview"),
            sweep: has("--sweep"),
            mem_report: has("--mem-report"),
            scan_report: has("--scan-report"),
            settings_page: num("--settings-page"),
            theme_part: num("--theme-part"),
            folder_view: num("--folder-view"),
            dump_layout: has("--dump-layout"),
            props: num("--props"),
            open_folder: num("--open-folder"),
            drop_gap: num("--drop-gap"),
            menu_at: arg("--menu-at", 1).and_then(|x| x.parse().ok()).zip(arg("--menu-at", 2).and_then(|y| y.parse().ok())),
            color_picker: has("--color-picker"),
            dialog: has("--dialog"),
        }
    }
}

/// 起動したときの検証用のオプション（最初に呼んだときに一度だけ読む）。
pub fn flags() -> &'static Flags {
    static F: OnceLock<Flags> = OnceLock::new();
    F.get_or_init(|| Flags::parse(&std::env::args().collect::<Vec<_>>()))
}

/// ドックを作ったあとに、検証用のオプションで指定された画面を開く。
pub fn run_startup() {
    let f = flags();
    if let Some(n) = f.settings_page {
        crate::settings::open_page(crate::settings::page_by_index(n));
    }
    if let Some(n) = f.theme_part {
        crate::settings::open_editor();
        crate::settings::set_theme_part(n);
    }
    if let Some(n) = f.folder_view {
        crate::settings::set_folder_view(n);
    }
    if f.dump_layout {
        crate::dock::with_dock(|d| d.dump_layout());
    }
    if let Some(n) = f.props {
        crate::props::open(crate::props::Addr::Dock(n));
    }
    if let Some(n) = f.open_folder {
        crate::dock::with_dock(|d| d.open_folder(n));
    }
    if let Some(n) = f.drop_gap {
        crate::dock::with_dock(|d| d.debug_drop_gap(n));
    }
    if let Some((x, y)) = f.menu_at {
        crate::dock::with_dock(|d| d.debug_menu_at(x, y));
    }
    if f.color_picker {
        crate::colorpick::debug_open();
    }
    if f.dialog {
        crate::input::debug_open();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> Vec<String> {
        std::iter::once("rsdock.exe").chain(s.split_whitespace()).map(String::from).collect()
    }

    #[test]
    fn no_flags_by_default() {
        assert_eq!(Flags::parse(&args("")), Flags::default());
        // --settings と --theme-editor は検証用ではない（ふだんの起動のオプション）
        assert_eq!(Flags::parse(&args("--settings --theme-editor")), Flags::default());
    }

    #[test]
    fn parses_values() {
        let f = Flags::parse(&args("--preview 3 --sweep --menu-at 10 -20 --open-folder x --drop-gap 2"));
        assert_eq!(f.preview, Some(3));
        assert!(f.sweep);
        assert_eq!(f.menu_at, Some((10, -20)));
        // 数でない値は無視する
        assert_eq!(f.open_folder, None);
        assert_eq!(f.drop_gap, Some(2));
        // 片方しかない座標は無視する
        assert_eq!(Flags::parse(&args("--menu-at 10")).menu_at, None);
    }
}
