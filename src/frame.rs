//! 画面の更新に合わせて、アニメーションの 1 コマごとにドックへ知らせる。
//!
//! 動いている間だけ、別スレッドで DWM の合成（モニターの更新）を待ち、そのたびに
//! メッセージを 1 つ送る。止めている間はイベントを待つだけなので CPU を使わない。

use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, Ordering::*};
use std::sync::Once;
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{HANDLE, HWND, LPARAM, WPARAM};
use windows::Win32::Graphics::Dwm::DwmFlush;
use windows::Win32::Foundation::WAIT_OBJECT_0;
use windows::Win32::System::Threading::{CreateEventW, SetEvent, WaitForSingleObject, INFINITE};
use windows::Win32::UI::WindowsAndMessaging::PostMessageW;

static RUNNING: AtomicBool = AtomicBool::new(false);
/// 送ったメッセージがまだ処理されていないか（処理が遅れても溜めない）
static PENDING: AtomicBool = AtomicBool::new(false);
static TARGET: AtomicIsize = AtomicIsize::new(0);
static EVENT: AtomicIsize = AtomicIsize::new(0);
static START: Once = Once::new();
/// コマの間隔の下限（マイクロ秒。0 = 画面の更新ごと）
static MIN_GAP_US: AtomicU32 = AtomicU32::new(0);

/// 1 秒あたりのコマ数の上限（0 = モニターの更新に合わせる）。
/// 画面の更新に合わせたまま、間隔が上限より短くなる更新は飛ばす（例：280Hz で上限 144 なら 2 回に 1 回）。
pub fn set_limit(fps: u32) {
    MIN_GAP_US.store(1_000_000u32.checked_div(fps).unwrap_or(0), Relaxed);
}

/// 前のコマから `gap_us` 経ったとき、このコマを出すか（ずれで 1 回分落ちないよう、少しだけ早めも許す）。
fn due(gap_us: u64, min_us: u32) -> bool {
    min_us == 0 || gap_us * 10 >= min_us as u64 * 9
}

/// `hwnd` へ、画面の更新のたびに `msg` を送り始める／止める。
pub fn run(hwnd: HWND, msg: u32, on: bool) {
    if !on {
        RUNNING.store(false, Relaxed);
        return;
    }
    if RUNNING.swap(true, SeqCst) {
        return;
    }
    TARGET.store(hwnd.0 as isize, SeqCst);
    START.call_once(|| {
        let ev = unsafe { CreateEventW(None, false, false, None) }.unwrap_or_else(|e| {
            crate::log!("コマの待ち合わせのイベントを作れません（待つ代わりに少しずつ眠ります）: {e}");
            HANDLE::default()
        });
        EVENT.store(ev.0 as isize, SeqCst);
        let _ = std::thread::Builder::new().name("frame".into()).stack_size(64 * 1024).spawn(move || worker(msg));
    });
    let ev = HANDLE(EVENT.load(SeqCst) as *mut _);
    if !ev.is_invalid() {
        unsafe {
            let _ = SetEvent(ev);
        }
    }
}

/// 1 コマ分の処理が終わった。次の画面の更新で、またメッセージを送る。
/// （処理の前ではなく後に呼ぶことで、処理が遅いときもほかのメッセージが待たされない）
pub fn done() {
    PENDING.store(false, SeqCst);
}

fn worker(msg: u32) {
    let ev = HANDLE(EVENT.load(SeqCst) as *mut _);
    let mut last = Instant::now();
    loop {
        if !RUNNING.load(SeqCst) {
            // イベントを作れなかったときは、待てずに回り続けないよう眠る
            if ev.is_invalid() || unsafe { WaitForSingleObject(ev, INFINITE) } != WAIT_OBJECT_0 {
                std::thread::sleep(Duration::from_millis(50));
            }
            continue;
        }
        let t = Instant::now();
        let ok = unsafe { DwmFlush() }.is_ok();
        // 画面が消えているときなど、待たずに戻る場合に回り続けない
        if !ok || t.elapsed() < Duration::from_micros(200) {
            std::thread::sleep(Duration::from_millis(if ok { 1 } else { 15 }));
        }
        if !due(last.elapsed().as_micros() as u64, MIN_GAP_US.load(Relaxed)) {
            continue;
        }
        if RUNNING.load(SeqCst) && !PENDING.swap(true, SeqCst) {
            last = Instant::now();
            let hwnd = HWND(TARGET.load(SeqCst) as *mut _);
            if unsafe { PostMessageW(hwnd, msg, WPARAM(0), LPARAM(0)) }.is_err() {
                PENDING.store(false, SeqCst);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limit_skips_refreshes() {
        // 280Hz（約 3571us ごと）で上限 144（6944us）なら、1 回目は出さず 2 回目で出す
        assert!(!due(3571, 1_000_000 / 144));
        assert!(due(7142, 1_000_000 / 144));
        // 上限なしは毎回
        assert!(due(10, 0));
        // 60Hz で上限 60 は毎回出す（ずれを許す）
        assert!(due(16_000, 1_000_000 / 60));
    }
}
