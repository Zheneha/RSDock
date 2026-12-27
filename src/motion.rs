//! アニメーションの時間計算とイージング（Win32 を呼ばない）。

/// `cur` を `target` に向けて、`dur_ms` で 0→1 を移動する速さで進める。
pub fn approach(cur: f32, target: f32, dt_ms: f32, dur_ms: f32) -> f32 {
    if dur_ms <= 0.0 {
        return target;
    }
    let step = dt_ms / dur_ms;
    if cur < target {
        (cur + step).min(target)
    } else {
        (cur - step).max(target)
    }
}

pub fn ease_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    1.0 - (1.0 - t).powi(3)
}

pub fn ease_in_out(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// 起動時のバウンスの長さ。
pub const BOUNCE_MS: f32 = 900.0;

/// バウンスの高さ（0..1）。2 回跳ねて、だんだん低くなる。
pub fn bounce(p: f32) -> f32 {
    if !(0.0..1.0).contains(&p) {
        return 0.0;
    }
    (p * 2.0 * std::f32::consts::PI).sin().abs() * (1.0 - 0.45 * p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn approach_reaches_target() {
        let mut x = 0.0;
        for _ in 0..20 {
            x = approach(x, 1.0, 16.0, 150.0);
        }
        assert_eq!(x, 1.0);
        assert_eq!(approach(0.3, 0.0, 16.0, 0.0), 0.0);
    }

    #[test]
    fn bounce_starts_and_ends_on_ground() {
        assert_eq!(bounce(0.0), 0.0);
        assert!(bounce(0.25) > 0.85);
        assert!(bounce(0.75) < bounce(0.25));
        assert!(bounce(0.999) < 0.01);
        assert_eq!(bounce(1.0), 0.0);
    }
}
