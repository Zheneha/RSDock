//! 画像の上で縁や余白を決める線（テーマエディタの画像と、プロパティの「アイコンの調整」で使う）。
//!
//! 線はどれも、画像の 4 辺（左・上・右・下の順）からの距離で決まり、互いに影響しない。
//! 番号は 0..4 が実線、4..8 が破線。

use windows::core::PCWSTR;
use windows::Win32::UI::WindowsAndMessaging::{IDC_SIZENS, IDC_SIZEWE};

use crate::layout::RectF;
use crate::ui::{Align, Gfx, Palette};

const SOLID: u32 = 0xFF8C00;
const DASHED: u32 = 0x00B7EB;

/// 線 `k` の色、太さ、破線か。
fn style(k: usize) -> (u32, f32, bool) {
    if k < 4 {
        (SOLID, 2.0, false)
    } else {
        (DASHED, 1.5, true)
    }
}

/// 画像 `r` の各辺から、内側へ `inset` だけ入った線の位置（マイナスなら外側）。
pub fn lines(r: &RectF, inset: [f32; 4]) -> [f32; 4] {
    [r.l + inset[0], r.t + inset[1], r.r - inset[2], r.b - inset[3]]
}

/// 点が、画像 `r` の辺 `k` から内側へどれだけ入っているか（外側ならマイナス）。
pub fn inset(r: &RectF, k: usize, x: f32, y: f32) -> f32 {
    match k % 4 {
        0 => x - r.l,
        1 => y - r.t,
        2 => r.r - x,
        _ => r.b - y,
    }
}

/// 点の近くにある線。重なっていれば実線を選ぶ。`shown` が false を返す線は選ばない。
pub fn nearest(at: &[f32], x: f32, y: f32, shown: impl Fn(usize) -> bool) -> Option<usize> {
    let mut best: Option<(usize, f32)> = None;
    for (k, p) in at.iter().enumerate().filter(|(k, _)| shown(*k)) {
        let d = if k % 2 == 0 { (x - p).abs() } else { (y - p).abs() } + if k >= 4 { 0.5 } else { 0.0 };
        if d <= 6.0 && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((k, d));
        }
    }
    best.map(|(k, _)| k)
}

/// 線に合わせたカーソル。
pub fn cursor(k: usize) -> PCWSTR {
    if k.is_multiple_of(2) {
        IDC_SIZEWE
    } else {
        IDC_SIZENS
    }
}

/// 透明な部分が分かるように、画像の下に敷く市松模様。配色によらず明るい色（画像編集ソフトと同じ見え方にする）
pub fn checker(g: &Gfx, bx: &RectF) {
    const CELL: f32 = 10.0;
    g.fill(bx, 0.0, 0xF2F2F2);
    let (nx, ny) = ((bx.w() / CELL).ceil() as i32, (bx.h() / CELL).ceil() as i32);
    for yy in 0..ny {
        for xx in (yy % 2..nx).step_by(2) {
            let (x, y) = (bx.l + xx as f32 * CELL, bx.t + yy as f32 * CELL);
            g.fill(&RectF::new(x, y, x + CELL, y + CELL), 0.0, 0xCCCCCC);
        }
    }
}

/// 欄 `bx` の端から端まで線を引く。
pub fn draw(g: &Gfx, bx: &RectF, at: &[f32], shown: impl Fn(usize) -> bool) {
    for (k, &v) in at.iter().enumerate().filter(|(k, _)| shown(*k)) {
        let (color, width, dashed) = style(k);
        let (a, b) = if k % 2 == 0 { ((v, bx.t), (v, bx.b)) } else { ((bx.l, v), (bx.r, v)) };
        g.line(a, b, color, width, dashed);
    }
}

/// 凡例の 1 行。線の見本を `len` の長さで引き、右に説明を書く。`k` は線の番号。
pub fn legend(g: &mut Gfx, pal: &Palette, r: &RectF, k: usize, len: f32, text: &str) {
    let (color, width, dashed) = style(k);
    let cy = ((r.t + r.b) / 2.0).round();
    g.line((r.l, cy), (r.l + len, cy), color, width, dashed);
    g.text(text, &RectF::new(r.l + len + 12.0, r.t, r.r, r.b), 14.0, false, pal.text, Align::Left);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lines_are_measured_from_the_image() {
        let r = RectF::new(100.0, 100.0, 300.0, 200.0);
        let at = lines(&r, [10.0, 20.0, 30.0, -40.0]);
        assert_eq!(at, [110.0, 120.0, 270.0, 240.0]);
        for (k, want) in [10.0, 20.0, 30.0, -40.0].into_iter().enumerate() {
            let (x, y) = if k % 2 == 0 { (at[k], 0.0) } else { (0.0, at[k]) };
            assert_eq!(inset(&r, k, x, y), want);
            assert_eq!(inset(&r, k + 4, x, y), want);
        }
    }

    #[test]
    fn picks_the_nearest_line() {
        let at = [20.0, 20.0, 180.0, 180.0, 20.0, 10.0, 200.0, 190.0];
        let all = |_| true;
        assert_eq!(nearest(&at, 22.0, 100.0, all), Some(0), "重なっていれば実線");
        assert_eq!(nearest(&at, 100.0, 11.0, all), Some(5));
        assert_eq!(nearest(&at, 100.0, 19.0, all), Some(1));
        assert_eq!(nearest(&at, 198.0, 100.0, all), Some(6));
        assert_eq!(nearest(&at, 100.0, 100.0, all), None);
        assert_eq!(nearest(&at, 100.0, 19.0, |k| k != 1), None);
    }
}
