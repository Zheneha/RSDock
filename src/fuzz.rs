//! 壊れた設定・テーマを読ませるテスト。乱数の種は固定なので、毎回同じものを試す。

use crate::config::{decode_text, Config};
use crate::theme::Theme;

struct Rng(u64);

impl Rng {
    fn next(&mut self, n: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % n.max(1) as u64) as usize
    }
}

const VALUES: [&str; 18] = [
    "", "-1", "0", "2147483647", "-2147483648", "99999999999999999999", "NaN", "inf", "1e39", "0x7FFFFFFF", "#GGGGGG", "true", "=", "[Dock]", "!\"", "!\"\\", "..\\..\\x", "\u{0}\u{202E}🚀が",
];

/// 元の文字列を、行と文字の単位で何か所か壊す。
fn mutate(r: &mut Rng, src: &str) -> String {
    let mut lines: Vec<String> = src.lines().map(String::from).collect();
    for _ in 0..1 + r.next(12) {
        if lines.is_empty() {
            break;
        }
        let i = r.next(lines.len());
        let j = r.next(lines.len());
        match r.next(8) {
            0 => drop(lines.remove(i)),
            1 => lines.insert(j, lines[i].clone()),
            2 => lines.swap(i, j),
            3 => lines.truncate(i),
            4 => lines[i] = "x".repeat(r.next(5000)),
            5 => lines[i] = lines[i].chars().filter(|_| r.next(5) != 0).collect(),
            _ => {
                if let Some((k, _)) = lines[i].split_once('=') {
                    lines[i] = format!("{k}={}", VALUES[r.next(VALUES.len())]);
                }
            }
        }
    }
    lines.join(if r.next(2) == 0 { "\n" } else { "\r\n" })
}

/// バイト単位で壊したものも、読めない扱いにするか、読めても落ちない。
fn mutate_bytes(r: &mut Rng, src: &str) -> Vec<u8> {
    let mut b = src.as_bytes().to_vec();
    for _ in 0..1 + r.next(6) {
        let i = r.next(b.len());
        b[i] = r.next(256) as u8;
    }
    b.truncate(1 + r.next(b.len() * 2));
    b
}

fn sample_theme_texts() -> Vec<String> {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("themes");
    crate::theme::list(&dir).iter().map(|n| std::fs::read_to_string(dir.join(n).join("theme.ini")).unwrap()).collect()
}

/// 同じ数を 4 つに分けて、同時に試す。
fn in_parallel(seed: u64, run: impl Fn(&mut Rng, usize) + Sync) {
    std::thread::scope(|s| {
        for part in 0..4usize {
            let run = &run;
            s.spawn(move || {
                let mut r = Rng(seed ^ (part as u64 + 1).wrapping_mul(0xA24B_AED4_963E_E407));
                (0..1000).for_each(|n| run(&mut r, n * 4 + part));
            });
        }
    });
}

#[test]
fn broken_config_never_panics() {
    let mut c = Config::default();
    let kids = c.items.clone();
    c.items.push(crate::config::Item::separator());
    c.items.push(crate::config::Item { title: "道具".into(), folder: true, children: kids, ..Default::default() });
    let base = c.to_ini();
    in_parallel(0x9E37_79B9_7F4A_7C15, |r, n| {
        let text = if n / 4 % 4 == 0 {
            let Ok(t) = decode_text(&mutate_bytes(r, &base)) else { return };
            t
        } else {
            mutate(r, &base)
        };
        let (cfg, _) = Config::parse_checked(&text);
        // 保存して読み直しても、同じ中身になる（起動しただけで中身が変わらない）
        let once = cfg.to_ini();
        assert_eq!(Config::parse(&once).to_ini(), once, "{n} 回目:\n{text}");
    });
}

#[test]
fn broken_theme_never_panics() {
    let bases = sample_theme_texts();
    in_parallel(0xD1B5_4A32_D192_ED03, |r, n| {
        let base = &bases[n % bases.len()];
        let text = if n / 4 % 4 == 0 { String::from_utf8_lossy(&mutate_bytes(r, base)).into_owned() } else { mutate(r, base) };
        // 形式ごとに使わない項目は書き出さないので、書き出した内容で比べる
        let once = Theme::parse(&text, "x").to_ini();
        assert_eq!(Theme::parse(&once, "x").to_ini(), once, "{n} 回目:\n{text}");
    });
}
