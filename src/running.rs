//! 起動中のアプリケーションの検出（インジケータと「起動中のアプリケーションを開く」）。
//!
//! アイテムの「対象」を、実行ファイルのパスかアプリの ID（AUMID）にしておき、
//! 画面にあるウィンドウのプロセスと突き合わせる。
//! - ショートカット（.lnk）はリンク先の実行ファイル
//! - ストアアプリ（shell:AppsFolder\AUMID、アプリ実行エイリアス）は AUMID
//! - ストアアプリのウィンドウは、プロセスのパッケージから AUMID を得る
//!   （UWP は ApplicationFrameHost の子ウィンドウのプロセスを見る）

use std::ffi::c_void;
use std::path::Path;

use windows::core::{Interface, PCWSTR, PWSTR};
use windows::Win32::Foundation::{CloseHandle, BOOL, HANDLE, HWND, LPARAM, MAX_PATH, RECT};
use windows::Win32::Graphics::Gdi::{GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONULL};
use windows::Win32::System::Diagnostics::ToolHelp::{CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Storage::Packaging::Appx::GetApplicationUserModelId;
use windows::Win32::System::Com::{CoCreateInstance, IPersistFile, CLSCTX_INPROC_SERVER, STGM_READ};
use windows::Win32::System::Threading::{OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION};
use windows::Win32::UI::Shell::{IShellLinkW, ShellLink, SLGP_RAWPATH};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GetClassNameW, GetForegroundWindow, GetWindow, GetWindowLongW, GetWindowTextLengthW, GetWindowThreadProcessId, IsIconic,
    GetWindowRect, IsWindow, IsWindowVisible, IsZoomed, SetForegroundWindow, ShowWindow, GWL_EXSTYLE, GWL_STYLE, GW_OWNER, SW_RESTORE, WS_CAPTION,
    WS_EX_TOOLWINDOW, WS_THICKFRAME,
};

use crate::config::Item;
use crate::icons::{expand_env, wide};

/// アイテムが起動中かどうかを判定するための対象
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Target {
    /// 実行ファイルのパス（小文字）
    pub exe: Option<String>,
    /// アプリの ID（小文字）
    pub aumid: Option<String>,
    /// Windows フォルダ内の exe のファイル名（小文字）。Windows 11 のメモ帳やペイントのように、
    /// System32 の exe がストアアプリ版を起動するだけのものを、ストアアプリのプロセスと突き合わせる
    pub stub: Option<String>,
}

impl Target {
    pub fn is_empty(&self) -> bool {
        self.exe.is_none() && self.aumid.is_none() && self.stub.is_none()
    }

    fn matches(&self, w: &WinInfo) -> bool {
        (self.exe.is_some() && self.exe == w.exe)
            || (self.aumid.is_some() && self.aumid == w.aumid)
            || (w.aumid.is_some()
                && match (self.stub.as_deref(), w.exe.as_deref().and_then(file_name)) {
                    (Some(s), Some(n)) => stub_names(s).contains(&n),
                    _ => false,
                })
    }
}

/// System32 の exe（スタブ）が起動するストアアプリの実行ファイル名。名前が変わるものだけ足す。
fn stub_names(stub: &str) -> Vec<&str> {
    let extra: &[&str] = match stub {
        "calc.exe" => &["calculatorapp.exe"],
        "mspaint.exe" => &["paintapp.exe"],
        "snippingtool.exe" => &["screensketch.exe"],
        _ => &[],
    };
    std::iter::once(stub).chain(extra.iter().copied()).collect()
}

/// 実行ファイルの対象（Windows フォルダの中なら、ストアアプリ版と突き合わせるスタブも付ける）。
fn exe_target(lower: String) -> Target {
    let windir = expand_env("%WINDIR%").to_ascii_lowercase();
    let in_windows = !windir.is_empty() && lower.starts_with(&format!("{}\\", windir.trim_end_matches('\\')));
    let stub = if in_windows { file_name(&lower).map(str::to_string) } else { None };
    Target { exe: Some(lower), aumid: None, stub }
}

/// アイテムの対象を求める（アイテムの読み込み時に一度だけ）。
pub fn target_of(item: &Item) -> Target {
    if item.separator || item.folder || item.path.trim().is_empty() {
        return Target::default();
    }
    let path = crate::shellitem::resolve(&item.path);
    let lower = path.to_ascii_lowercase();
    if let Some(id) = lower.strip_prefix("shell:appsfolder\\") {
        return Target { aumid: Some(id.to_string()), ..Default::default() };
    }
    if let Some(app) = crate::shellitem::alias_app(&path) {
        return Target { aumid: app.to_ascii_lowercase().strip_prefix("shell:appsfolder\\").map(str::to_string), ..Default::default() };
    }
    if lower.ends_with(".lnk") {
        return match link_parts(&path) {
            Some((t, args)) => lnk_target(&t, &args),
            None => Target::default(),
        };
    }
    if lower.ends_with(".exe") && Path::new(&path).is_file() {
        return exe_target(lower);
    }
    Target::default()
}

/// ショートカットのリンク先と引数から、対象を決める。
/// エクスプローラー経由でストアアプリを開くもの（explorer.exe shell:AppsFolder\ID）はアプリの ID にし、
/// エクスプローラーのウィンドウとは突き合わせない。
fn lnk_target(target: &str, args: &str) -> Target {
    let t = target.to_ascii_lowercase();
    if file_name(&t) == Some("explorer.exe") {
        let a = args.trim().trim_matches('"').to_ascii_lowercase();
        if let Some(id) = a.strip_prefix("shell:appsfolder\\") {
            return Target { aumid: Some(id.to_string()), ..Default::default() };
        }
        if !a.is_empty() {
            // 引数付き（フォルダを開くなど）はアプリではないので、起動中の判定はしない
            return Target::default();
        }
    }
    if t.ends_with(".exe") {
        exe_target(t)
    } else {
        Target::default()
    }
}

/// パスのファイル名の部分。
fn file_name(p: &str) -> Option<&str> {
    p.rsplit(['\\', '/']).next().filter(|s| !s.is_empty())
}

/// ショートカットのリンク先（環境変数は展開する）と引数。
pub(crate) fn link_parts(lnk: &str) -> Option<(String, String)> {
    unsafe {
        let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).ok()?;
        let pf: IPersistFile = link.cast().ok()?;
        let w = wide(lnk);
        pf.Load(PCWSTR(w.as_ptr()), STGM_READ).ok()?;
        let mut buf = vec![0u16; 1024];
        link.GetPath(&mut buf, std::ptr::null_mut(), SLGP_RAWPATH.0 as u32).ok()?;
        let n = buf.iter().position(|c| *c == 0).unwrap_or(0);
        let s = String::from_utf16_lossy(&buf[..n]);
        let mut ab = vec![0u16; 1024];
        let args = match link.GetArguments(&mut ab) {
            Ok(()) => {
                let n = ab.iter().position(|c| *c == 0).unwrap_or(0);
                String::from_utf16_lossy(&ab[..n])
            }
            Err(_) => String::new(),
        };
        (!s.is_empty()).then(|| (expand_env(&s), args))
    }
}

/// 画面にあるウィンドウ 1 つの情報
#[derive(Clone, Debug)]
pub struct WinInfo {
    pub hwnd: isize,
    pub exe: Option<String>,
    pub aumid: Option<String>,
}

fn process_info(pid: u32) -> (Option<String>, Option<String>) {
    unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return (None, None) };
        let mut buf = vec![0u16; MAX_PATH as usize * 2];
        let mut len = buf.len() as u32;
        let exe = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()
            .map(|_| String::from_utf16_lossy(&buf[..len as usize]).to_ascii_lowercase());
        let aumid = process_aumid(h);
        let _ = CloseHandle(h);
        (exe, aumid)
    }
}

/// パッケージ化されたプロセスの AUMID（パッケージでなければ None）。
unsafe fn process_aumid(h: HANDLE) -> Option<String> {
    let mut buf = vec![0u16; 512];
    let mut len = buf.len() as u32;
    let r = GetApplicationUserModelId(h, &mut len, PWSTR(buf.as_mut_ptr()));
    if r.is_err() || len == 0 {
        return None;
    }
    let n = (len as usize).saturating_sub(1).min(buf.len());
    Some(String::from_utf16_lossy(&buf[..n]).to_ascii_lowercase())
}

fn class_of(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let n = unsafe { GetClassNameW(hwnd, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn pid_of(hwnd: HWND) -> u32 {
    let mut pid = 0u32;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    pid
}

fn cloaked(hwnd: HWND) -> bool {
    let mut v = 0u32;
    unsafe { DwmGetWindowAttribute(hwnd, DWMWA_CLOAKED, &mut v as *mut u32 as *mut c_void, 4) }.is_ok() && v != 0
}

/// タスクバーに出るようなウィンドウか（見えている、持ち主がない、ツールウィンドウでない、題名がある）。
fn is_app_window(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || GetWindowTextLengthW(hwnd) == 0 {
            return false;
        }
        if GetWindow(hwnd, GW_OWNER).map(|o| !o.is_invalid()).unwrap_or(false) {
            return false;
        }
        if (GetWindowLongW(hwnd, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 {
            return false;
        }
    }
    !matches!(class_of(hwnd).as_str(), "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd") && !cloaked(hwnd)
}

/// プロセスごとの実行ファイルのパスと AUMID、覚えたときに見たウィンドウ（調べ直しを減らすために覚えておく）。
/// そのウィンドウが無くなっていたら、プロセスが入れ替わった（PID の使い回し）かもしれないので調べ直す。
pub type ProcCache = std::collections::HashMap<u32, (Option<String>, Option<String>, isize)>;

/// どのプロセスに問い合わせるか。ほかのプロセス（ゲームなど）には、なるべく触れない。
#[derive(Clone, Debug, Default)]
pub struct ScanPolicy {
    /// ドックのアイテムの実行ファイル名（小文字）。この名前のプロセスだけ、パスを問い合わせる
    pub names: std::collections::HashSet<String>,
    /// アプリの ID で探すアイテムがあるか（あれば、全画面でないウィンドウのプロセスにも問い合わせる）
    pub any_aumid: bool,
    /// 画面全体を覆うウィンドウ（全画面のゲームなど）のプロセスには問い合わせない
    pub skip_fullscreen: bool,
}

impl ScanPolicy {
    pub fn from_targets<'a>(targets: impl IntoIterator<Item = &'a Target>, skip_fullscreen: bool) -> Self {
        let mut p = ScanPolicy { skip_fullscreen, ..Default::default() };
        for t in targets {
            if let Some(n) = t.exe.as_deref().and_then(file_name) {
                p.names.insert(n.to_string());
            }
            if let Some(n) = &t.stub {
                for s in stub_names(n) {
                    p.names.insert(s.to_string());
                }
            }
            p.any_aumid |= t.aumid.is_some();
        }
        p
    }

    /// このプロセスに問い合わせてよいか。
    fn allows(&self, name: Option<&str>, fullscreen: bool) -> bool {
        if self.skip_fullscreen && fullscreen {
            return false;
        }
        name.is_some_and(|n| self.names.contains(n)) || (self.any_aumid && !fullscreen)
    }
}

/// 動いているプロセスの実行ファイル名（小文字）。プロセスを開かずに、一覧から読む。
fn process_names() -> std::collections::HashMap<u32, String> {
    let mut out = std::collections::HashMap::new();
    unsafe {
        let Ok(snap) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return out };
        let mut e = PROCESSENTRY32W { dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let n = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            out.insert(e.th32ProcessID, String::from_utf16_lossy(&e.szExeFile[..n]).to_ascii_lowercase());
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    out
}

/// 範囲 `r` のウィンドウが、モニター `m` を全画面で覆っているか。複数のモニターにまたがっていてもよい。
/// ふつうに最大化したウィンドウ（`zoomed` で枠かタイトルバーがある）は、タスクバーを自動的に隠していると画面全体を
/// 覆うが、全画面とは扱わない。枠の無いウィンドウは、最大化していても全画面のゲームなどとみなす。
fn covers(r: &RECT, m: &RECT, zoomed: bool, framed: bool) -> bool {
    !(zoomed && framed) && r.left <= m.left && r.top <= m.top && r.right >= m.right && r.bottom >= m.bottom
}

/// ウィンドウが、モニター `mons` のどれかを全画面で覆っているか（全画面・ボーダーレスのゲームなど）。
fn covers_any(hwnd: HWND, mons: &[RECT]) -> bool {
    let mut r = RECT::default();
    unsafe {
        if GetWindowRect(hwnd, &mut r).is_err() {
            return false;
        }
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        let framed = style & WS_CAPTION.0 == WS_CAPTION.0 || style & WS_THICKFRAME.0 != 0;
        let zoomed = IsZoomed(hwnd).as_bool();
        mons.iter().any(|m| covers(&r, m, zoomed, framed))
    }
}

/// 前面にあると、その下のアプリがどうなっているか分からないウィンドウ（Alt+Tab の一覧、スタートメニューなど）。
const PASSING_CLASSES: [&str; 5] = ["XamlExplorerHostIslandWindow", "MultitaskingViewFrame", "ForegroundStaging", "TaskSwitcherWnd", "Windows.UI.Core.CoreWindow"];
/// 同じく、画面全体を覆うが全画面のアプリとは扱わないもの（画面の切り取り、ロック画面）。
const PASSING_EXES: [&str; 3] = ["snippingtool.exe", "screenclippinghost.exe", "lockapp.exe"];

/// 「全画面の間隠す」の判定。前面のウィンドウの位置と名前だけを見て、プロセスは開かない。
#[derive(Default)]
pub struct FrontWatch {
    /// 名前を調べたウィンドウ・プロセスと、その実行ファイル名（同じ相手なら調べ直さない）
    name: Option<(isize, u32, String)>,
    /// 隠す理由になっているウィンドウ
    cause: Option<isize>,
}

impl FrontWatch {
    /// ドックを隠すべきか。`mon` はドックのモニター、`apps` は全画面でなくても隠す相手（; 区切り）。
    pub fn should_hide(&mut self, mon: &RECT, apps: &str) -> bool {
        let front = unsafe { GetForegroundWindow() };
        let hide = match self.judge(front, mon, apps) {
            Some(true) => Some(front.0 as isize),
            Some(false) => None,
            // 通りすがりのウィンドウなら、隠す理由だったものがまだ画面にあるかで決める
            None => self.cause.filter(|h| self.judge(HWND(*h as *mut c_void), mon, apps) == Some(true)),
        };
        self.cause = hide;
        hide.is_some()
    }

    /// 隠す相手なら Some(true)、違えば Some(false)、決められなければ None。
    fn judge(&mut self, h: HWND, mon: &RECT, apps: &str) -> Option<bool> {
        if h.is_invalid() {
            return None;
        }
        unsafe {
            if !IsWindow(h).as_bool() || !IsWindowVisible(h).as_bool() || IsIconic(h).as_bool() {
                return Some(false);
            }
        }
        let pid = pid_of(h);
        if pid == std::process::id() {
            return Some(false);
        }
        let class = class_of(h);
        if PASSING_CLASSES.contains(&class.as_str()) {
            return None;
        }
        // デスクトップも画面全体を覆っている
        if class == "Progman" || class == "WorkerW" {
            return Some(false);
        }
        // 覆っているかは、ドックのモニターで直接見る（またがるウィンドウは、大部分が別のモニターにあることもある）。
        // 名前で決める相手は、大部分がドックのモニターにあるときだけ
        let covers = covers_any(h, std::slice::from_ref(mon));
        if !covers && (apps.trim().is_empty() || !on_monitor(h, mon)) {
            return Some(false);
        }
        let name = self.name_of(h, pid);
        if PASSING_EXES.contains(&name.as_str()) {
            return None;
        }
        Some(covers || in_list(apps, &name))
    }

    fn name_of(&mut self, h: HWND, pid: u32) -> String {
        match &self.name {
            Some((w, p, n)) if (*w, *p) == (h.0 as isize, pid) => n.clone(),
            _ => {
                let n = process_names().remove(&pid).unwrap_or_default();
                self.name = Some((h.0 as isize, pid, n.clone()));
                n
            }
        }
    }
}

/// ; で区切った実行ファイル名の一覧に `name`（小文字）があるか。パスで書いてあれば、最後の名前だけを見る。
fn in_list(list: &str, name: &str) -> bool {
    !name.is_empty()
        && list.split(';').any(|x| {
            let x = x.trim().trim_matches('"').to_lowercase();
            x.rsplit(['\\', '/']).next() == Some(name)
        })
}

/// ウィンドウが、`mon` のモニターにあるか。
fn on_monitor(h: HWND, mon: &RECT) -> bool {
    unsafe {
        let m = MonitorFromWindow(h, MONITOR_DEFAULTTONULL);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        !m.is_invalid() && GetMonitorInfoW(m, &mut mi).as_bool() && mi.rcMonitor == *mon
    }
}

/// 画面にあるアプリのウィンドウを、手前にあるものから順に返す（このプロセスのものは除く）。
pub fn scan(policy: &ScanPolicy) -> Vec<WinInfo> {
    scan_with(&mut ProcCache::new(), policy)
}

/// `scan` と同じ。プロセスの情報は `cache` から使い、今は無いプロセスの分は捨てる。
/// `policy` で問い合わせないと決まったプロセスは、パスと AUMID が分からないものとして扱う
/// （名前で外れたものは覚えておき、全画面で外れたものは次に調べ直す）。
pub fn scan_with(cache: &mut ProcCache, policy: &ScanPolicy) -> Vec<WinInfo> {
    let mut names: Option<std::collections::HashMap<u32, String>> = None;
    let (mut opened, mut skipped) = (Vec::<String>::new(), Vec::<String>::new());
    let mut seen = std::collections::HashSet::new();
    let mut hwnds: Vec<HWND> = Vec::new();
    unsafe extern "system" fn cb(h: HWND, l: LPARAM) -> BOOL {
        (*(l.0 as *mut Vec<HWND>)).push(h);
        BOOL(1)
    }
    unsafe {
        let _ = EnumWindows(Some(cb), LPARAM(&mut hwnds as *mut _ as isize));
    }
    let me = std::process::id();
    let mut mons: Option<Vec<RECT>> = None;
    let mut out = Vec::new();
    for h in hwnds {
        if !is_app_window(h) {
            continue;
        }
        let mut pid = pid_of(h);
        if pid == me {
            continue;
        }
        // UWP のウィンドウは ApplicationFrameHost が持つ。中身のプロセスは子ウィンドウから探す
        if class_of(h) == "ApplicationFrameWindow" {
            let mut kids: Vec<HWND> = Vec::new();
            unsafe {
                unsafe extern "system" fn ccb(h: HWND, l: LPARAM) -> BOOL {
                    (*(l.0 as *mut Vec<HWND>)).push(h);
                    BOOL(1)
                }
                let _ = EnumChildWindows(h, Some(ccb), LPARAM(&mut kids as *mut _ as isize));
            }
            if let Some(k) = kids.into_iter().map(pid_of).find(|p| *p != pid) {
                pid = k;
            }
        }
        seen.insert(pid);
        // 覚えたときのウィンドウが無くなっていれば、別のプロセスかもしれないので調べ直す
        let cached = cache.get(&pid).filter(|x| x.2 == h.0 as isize || unsafe { IsWindow(HWND(x.2 as *mut c_void)).as_bool() && pid_of(HWND(x.2 as *mut c_void)) == pid });
        let info = match cached {
            Some(x) => (x.0.clone(), x.1.clone()),
            None => {
                let fullscreen = covers_any(h, mons.get_or_insert_with(|| crate::system::monitors().iter().map(|m| m.rect).collect()));
                let name = names.get_or_insert_with(process_names).get(&pid).cloned();
                if policy.allows(name.as_deref(), fullscreen) {
                    opened.push(name.clone().unwrap_or_default());
                    let x = process_info(pid);
                    cache.insert(pid, (x.0.clone(), x.1.clone(), h.0 as isize));
                    x
                } else {
                    skipped.push(format!("{}{}", name.unwrap_or_default(), if fullscreen { "（全画面）" } else { "" }));
                    if !fullscreen {
                        cache.insert(pid, (None, None, h.0 as isize));
                    }
                    (None, None)
                }
            }
        };
        out.push(WinInfo { hwnd: h.0 as isize, exe: info.0, aumid: info.1 });
    }
    cache.retain(|pid, _| seen.contains(pid));
    if crate::debug::flags().scan_report && (!opened.is_empty() || !skipped.is_empty()) {
        crate::log!("scan: ウィンドウ {} 個、問い合わせた {:?}、問い合わせなかった {:?}", out.len(), opened, skipped);
    }
    out
}

/// 対象に合うウィンドウ（手前のものから）。
pub fn windows_of(t: &Target, wins: &[WinInfo]) -> Vec<isize> {
    if t.is_empty() {
        return Vec::new();
    }
    wins.iter().filter(|w| t.matches(w)).map(|w| w.hwnd).collect()
}

/// ウィンドウを前面に出す（最小化されていれば元に戻す）。
pub fn activate(hwnd: isize) -> bool {
    let h = HWND(hwnd as *mut c_void);
    unsafe {
        if IsIconic(h).as_bool() {
            let _ = ShowWindow(h, SW_RESTORE);
        }
        SetForegroundWindow(h).as_bool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_screen_by_rect() {
        let rc = |l, t, r, b| RECT { left: l, top: t, right: r, bottom: b };
        let (a, b) = (rc(0, 0, 1920, 1080), rc(1920, 0, 4480, 1440));
        // (ウィンドウ, 最大化, 枠, a を覆う, b を覆う, 説明)
        for (w, zoomed, framed, on_a, on_b, what) in [
            (a, false, false, true, false, "ボーダーレス"),
            (rc(-1, -1, 1921, 1081), false, false, true, false, "1 px 大きい"),
            (a, false, true, true, false, "枠の設定が残ったままの全画面"),
            (a, true, false, true, false, "最大化したボーダーレス"),
            (rc(0, 0, 4480, 1440), false, false, true, true, "2 台にまたがる"),
            (rc(0, 0, 4480, 1080), false, false, true, false, "またがり、大部分は b にあるが、覆うのは a だけ"),
            (rc(-8, -8, 1928, 1040), true, true, false, false, "ふつうの最大化"),
            (rc(-8, -8, 1928, 1088), true, true, false, false, "タスクバーを自動的に隠したときの最大化"),
            (rc(0, 0, 1920, 1032), true, false, false, false, "枠の無い最大化（作業領域まで）"),
            (rc(100, 100, 1500, 900), false, true, false, false, "ふつうのウィンドウ"),
        ] {
            assert_eq!((covers(&w, &a, zoomed, framed), covers(&w, &b, zoomed, framed)), (on_a, on_b), "{what}");
        }
    }

    #[test]
    fn app_list_matches_by_file_name() {
        let l = r#" Game.exe ; "C:\Games\動画 Player.exe";;d:/x/a.exe"#;
        for n in ["game.exe", "動画 player.exe", "a.exe"] {
            assert!(in_list(l, n), "{n}");
        }
        assert!(!in_list(l, "me.exe"));
        assert!(!in_list(l, "") && !in_list("", "game.exe"));
    }

    #[test]
    fn policy_limits_processes() {
        let win = std::env::var("WINDIR").unwrap();
        let np = target_of(&Item::from_path(&format!("{win}\\System32\\cmd.exe")));
        let p = ScanPolicy::from_targets([&np], true);
        assert!(p.allows(Some("cmd.exe"), false));
        // ドックに無いプロセスと、全画面のウィンドウのプロセスには問い合わせない
        assert!(!p.allows(Some("game.exe"), false));
        assert!(!p.allows(Some("cmd.exe"), true));
        let off = ScanPolicy::from_targets([&np], false);
        assert!(off.allows(Some("cmd.exe"), true));
        // アプリの ID で探すアイテムがあれば、全画面でないウィンドウにだけ問い合わせる
        let app = target_of(&Item::from_path("shell:AppsFolder\\Microsoft.Paint_8wekyb3d8bbwe!App"));
        let p2 = ScanPolicy::from_targets([&app], true);
        assert!(p2.allows(Some("mspaint.exe"), false));
        assert!(!p2.allows(Some("game.exe"), true));
    }


    #[test]
    fn targets() {
        let win = std::env::var("WINDIR").unwrap();
        let np = Item::from_path(&format!("{win}\\System32\\notepad.exe"));
        assert_eq!(target_of(&np).exe.as_deref(), Some(format!("{win}\\System32\\notepad.exe").to_ascii_lowercase().as_str()));
        let app = Item::from_path("shell:AppsFolder\\Microsoft.Paint_8wekyb3d8bbwe!App");
        assert_eq!(target_of(&app).aumid.as_deref(), Some("microsoft.paint_8wekyb3d8bbwe!app"));
        assert!(target_of(&Item::from_path("shell:Downloads")).is_empty());
        assert!(target_of(&Item::separator()).is_empty());
    }

    #[test]
    fn system32_stub_matches_store_app() {
        // System32 のメモ帳は、ストアアプリ版のメモ帳のプロセスと突き合わせる
        let win = std::env::var("WINDIR").unwrap();
        let t = target_of(&Item::from_path(&format!("{win}\\System32\\notepad.exe")));
        assert_eq!(t.stub.as_deref(), Some("notepad.exe"));
        let store = WinInfo {
            hwnd: 1,
            exe: Some(r"c:\program files\windowsapps\microsoft.windowsnotepad_11.0_x64__8wekyb3d8bbwe\notepad\notepad.exe".into()),
            aumid: Some("microsoft.windowsnotepad_8wekyb3d8bbwe!app".into()),
        };
        assert!(t.matches(&store));
        // パッケージでないプロセスは、ファイル名が同じでも別のもの
        let other = WinInfo { hwnd: 2, exe: Some(r"d:\tools\notepad.exe".into()), aumid: None };
        assert!(!t.matches(&other));
        // Windows フォルダの外の exe には使わない
        assert!(target_of(&Item::from_path(r"C:\Program Files\Git\git-bash.exe")).stub.is_none());
    }

    #[test]
    fn shortcuts_and_stubs() {
        let win = std::env::var("WINDIR").unwrap().to_ascii_lowercase();
        // ショートカットのリンク先が System32 の exe でも、ストアアプリ版と突き合わせる
        let t = lnk_target(&format!("{win}\\system32\\notepad.exe"), "");
        assert_eq!(t.stub.as_deref(), Some("notepad.exe"));
        // 電卓は、ストアアプリ版の実行ファイル名が変わる
        let calc = exe_target(format!("{win}\\system32\\calc.exe"));
        let store = WinInfo {
            hwnd: 1,
            exe: Some(r"c:\program files\windowsapps\microsoft.windowscalculator_11.0_x64__8wekyb3d8bbwe\calculatorapp.exe".into()),
            aumid: Some("microsoft.windowscalculator_8wekyb3d8bbwe!app".into()),
        };
        assert!(calc.matches(&store));
        assert!(ScanPolicy::from_targets([&calc], true).allows(Some("calculatorapp.exe"), false));
        // エクスプローラー経由のストアアプリのショートカットは、アプリの ID で探し、エクスプローラーには合わない
        let app = lnk_target(&format!("{win}\\explorer.exe"), "shell:AppsFolder\\Microsoft.WindowsCalculator_8wekyb3d8bbwe!App");
        assert_eq!(app.aumid.as_deref(), Some("microsoft.windowscalculator_8wekyb3d8bbwe!app"));
        let explorer = WinInfo { hwnd: 2, exe: Some(format!("{win}\\explorer.exe")), aumid: None };
        assert!(!app.matches(&explorer));
        // フォルダを開くショートカット（引数付きの explorer.exe）は判定しない
        assert!(lnk_target(&format!("{win}\\explorer.exe"), r"D:\Projects").is_empty());
        // 引数の無いエクスプローラーのショートカットは、エクスプローラーと突き合わせる
        assert!(lnk_target(&format!("{win}\\explorer.exe"), "").matches(&explorer));
    }

    #[test]
    fn scan_runs() {
        // 中身は環境しだいなので、落ちずに動くことだけ確かめる
        let _ = scan(&ScanPolicy { skip_fullscreen: true, any_aumid: true, ..Default::default() });
        assert!(!process_names().is_empty());
    }
}
