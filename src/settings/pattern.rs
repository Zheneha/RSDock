//! 設定ウィンドウとテーマエディタ：プレビュー欄の模様

#[allow(unused_imports)]
use super::*;

/// プレビュー欄の壁紙の代わりの模様（色の丸と細い線）。`blur` が 0 でなければ、その半径でぼかす。
/// 四隅は `radius` の角丸で抜く。
pub(super) fn wallpaper(w: u32, h: u32, sc: f32, blur: usize, radius: f32) -> IconImage {
    let (wf, hf) = (w as f32, h as f32);
    let mut px = vec![[0f32; 3]; (w * h) as usize];
    // 地：左上の紺から右下の紫へ
    for y in 0..h {
        for x in 0..w {
            let t = (x as f32 / wf + y as f32 / hf) / 2.0;
            px[(y * w + x) as usize] = [0.14 + 0.22 * t, 0.20 + 0.04 * t, 0.42 + 0.10 * t];
        }
    }
    // 色の丸（位置と半径は欄の大きさに対する割合）
    let blobs: [(f32, f32, f32, [f32; 3]); 6] = [
        (0.12, 0.30, 0.16, [0.98, 0.62, 0.20]),
        (0.30, 0.78, 0.20, [0.20, 0.80, 0.70]),
        (0.52, 0.22, 0.13, [0.95, 0.35, 0.55]),
        (0.70, 0.70, 0.18, [0.98, 0.85, 0.30]),
        (0.88, 0.28, 0.15, [0.35, 0.65, 1.00]),
        (0.95, 0.90, 0.12, [0.70, 0.40, 0.95]),
    ];
    for (cx, cy, r, c) in blobs {
        let (cx, cy, r) = (cx * wf, cy * hf, r * hf.max(wf * 0.35));
        let (x0, x1) = (((cx - r).max(0.0)) as u32, ((cx + r).min(wf - 1.0)) as u32);
        let (y0, y1) = (((cy - r).max(0.0)) as u32, ((cy + r).min(hf - 1.0)) as u32);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = ((x as f32 - cx).powi(2) + (y as f32 - cy).powi(2)).sqrt();
                let k = (r - d).clamp(0.0, 1.0);
                if k > 0.0 {
                    let p = &mut px[(y * w + x) as usize];
                    for i in 0..3 {
                        p[i] += (c[i] - p[i]) * k;
                    }
                }
            }
        }
    }
    // 細い格子の線（ぼかすと消えるので、ぼかしの効き目が分かる）
    let step = (28.0 * sc).round().max(8.0) as u32;
    let lw = sc.round().max(1.0) as u32;
    for y in 0..h {
        for x in 0..w {
            if (x + y / 2) % step < lw || y % step < lw {
                let p = &mut px[(y * w + x) as usize];
                for c in p.iter_mut() {
                    *c += (1.0 - *c) * 0.35;
                }
            }
        }
    }
    if blur > 0 {
        // 箱型のぼかしを 3 回（ガウスぼかしに近い）
        let r = (blur / 2).max(1);
        for _ in 0..3 {
            box_blur(&mut px, w as usize, h as usize, r);
        }
    }
    let mut data = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            // 角丸の外は透明にする
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let dx = (radius - fx).max(fx - (wf - radius)).max(0.0);
            let dy = (radius - fy).max(fy - (hf - radius)).max(0.0);
            let a = if dx > 0.0 && dy > 0.0 { (radius - (dx * dx + dy * dy).sqrt() + 0.5).clamp(0.0, 1.0) } else { 1.0 };
            let p = px[(y * w + x) as usize];
            let o = ((y * w + x) * 4) as usize;
            data[o] = (p[2].clamp(0.0, 1.0) * a * 255.0).round() as u8;
            data[o + 1] = (p[1].clamp(0.0, 1.0) * a * 255.0).round() as u8;
            data[o + 2] = (p[0].clamp(0.0, 1.0) * a * 255.0).round() as u8;
            data[o + 3] = (a * 255.0).round() as u8;
        }
    }
    IconImage { w, h, data }
}


/// 横と縦に、半径 `r` の箱型のぼかしをかける（端は端の色を延ばす）。
pub(super) fn box_blur(px: &mut [[f32; 3]], w: usize, h: usize, r: usize) {
    let n = (2 * r + 1) as f32;
    let mut line = vec![[0f32; 3]; w.max(h)];
    for y in 0..h {
        let row = &mut px[y * w..(y + 1) * w];
        let mut acc = [0f32; 3];
        for k in 0..=2 * r {
            let s = row[(k as isize - r as isize).clamp(0, w as isize - 1) as usize];
            for i in 0..3 {
                acc[i] += s[i];
            }
        }
        for x in 0..w {
            line[x] = [acc[0] / n, acc[1] / n, acc[2] / n];
            let add = row[(x + r + 1).min(w - 1)];
            let sub = row[(x as isize - r as isize).max(0) as usize];
            for i in 0..3 {
                acc[i] += add[i] - sub[i];
            }
        }
        row.copy_from_slice(&line[..w]);
    }
    for x in 0..w {
        let mut acc = [0f32; 3];
        for k in 0..=2 * r {
            let s = px[(k as isize - r as isize).clamp(0, h as isize - 1) as usize * w + x];
            for i in 0..3 {
                acc[i] += s[i];
            }
        }
        for y in 0..h {
            line[y] = [acc[0] / n, acc[1] / n, acc[2] / n];
            let add = px[(y + r + 1).min(h - 1) * w + x];
            let sub = px[(y as isize - r as isize).max(0) as usize * w + x];
            for i in 0..3 {
                acc[i] += add[i] - sub[i];
            }
        }
        for y in 0..h {
            px[y * w + x] = line[y];
        }
    }
}

#[cfg(test)]
mod wall_tests {
    use super::*;

    #[test]
    pub(super) fn blur_keeps_average_and_softens() {
        let (w, h) = (40usize, 10usize);
        let mut px = vec![[0f32; 3]; w * h];
        for y in 0..h {
            px[y * w + 20] = [1.0, 1.0, 1.0];
        }
        box_blur(&mut px, w, h, 3);
        let row: f32 = (0..w).map(|x| px[5 * w + x][0]).sum();
        assert!((row - 1.0).abs() < 1e-4, "{row}");
        assert!(px[5 * w + 20][0] < 0.2 && px[5 * w + 22][0] > 0.1);
        let img = wallpaper(64, 32, 1.0, 6, 7.0);
        assert_eq!(img.data.len(), 64 * 32 * 4);
        assert_eq!(img.data[3], 0, "角は透明");
        assert_eq!(img.data[(16 * 64 + 32) * 4 + 3], 255);
    }
}
