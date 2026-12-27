//! ini の「読めなかった内容」を残すための部品。設定ファイルとテーマで使う。
//!
//! 解釈できない値や範囲の外の値は、元の行のまま覚えておく。保存するとき、その項目の値が
//! 読んだときから変わっていなければ、元の行を書き戻す（変えていれば、新しい値だけを書く）。

/// 元の行のまま残す、1 つのキー。
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Kept {
    /// 小文字のキー
    key: String,
    /// 元の行（同じキーが何度もあれば、その順）
    raw: Vec<String>,
    /// 解釈できない値があったか
    bad: bool,
    /// 読んだときに、こちらが書くはずだった値（書かないキーなら None）
    ours: Option<String>,
    /// 元の行だけでは読み直したときの値が変わるので、こちらの行も先に書く
    both: bool,
}

/// 見出しの行なら、セクション名と、後ろに付いたコメント。
/// `[Item] ; メモ` のように、見出しの後ろにはコメントだけを許す。
pub fn header(line: &str) -> Option<(&str, &str)> {
    let rest = line.strip_prefix('[')?;
    let (name, tail) = rest.split_once(']')?;
    let tail = tail.trim();
    (tail.is_empty() || tail.starts_with([';', '#'])).then_some((name.trim(), tail))
}

/// 閉じ括弧が無いなど、見出しの書き間違いに見える行。続く内容を直前のセクションに混ぜないために使う。
pub fn broken_header(line: &str) -> bool {
    line.starts_with('[') && header(line).is_none() && !line.contains('=')
}

fn pair(line: &str) -> Option<(&str, &str)> {
    let line = line.trim();
    if line.starts_with([';', '#', '[']) {
        return None;
    }
    line.split_once('=').map(|(k, v)| (k.trim(), v.trim()))
}

fn value_of<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().filter_map(pair).find(|(k, _)| k.eq_ignore_ascii_case(key)).map(|(_, v)| v)
}

/// 読んだ行を覚える。`key` は小文字。
pub fn note(kept: &mut Vec<Kept>, key: &str, line: &str, bad: bool) {
    match kept.iter_mut().find(|k| k.key == key) {
        Some(k) => {
            k.raw.push(line.to_string());
            k.bad |= bad;
        }
        None => kept.push(Kept { key: key.to_string(), raw: vec![line.to_string()], bad, ..Kept::default() }),
    }
}

/// 読み終えたあと、こちらが書く形（`text`、1 つのセクション）と比べて、元の行を残すキーだけにする。
pub fn settle(kept: &mut Vec<Kept>, text: &str) {
    kept.retain_mut(|k| {
        k.ours = value_of(text, &k.key).map(String::from);
        match &k.ours {
            Some(o) => k.raw.last().and_then(|r| pair(r)).is_none_or(|(_, v)| v != o),
            None => k.bad,
        }
    });
}

/// `settle` と同じ。ただし、こちらが書かないキーは取り除いて、その行を返す。
pub fn settle_unknown(kept: &mut Vec<Kept>, text: &str) -> Vec<String> {
    let mut rest = Vec::new();
    kept.retain(|k| {
        let ours = value_of(text, &k.key).is_some();
        if !ours {
            rest.extend(k.raw.iter().cloned());
        }
        ours
    });
    settle(kept, text);
    rest
}

/// 元の行の前に、こちらの行も書くようにする。
pub fn write_both(kept: &mut [Kept]) {
    kept.iter_mut().for_each(|k| k.both = true);
}

/// 解釈できない値の、元の行。
pub fn bad_lines(kept: &[Kept]) -> impl Iterator<Item = &String> {
    kept.iter().filter(|k| k.bad).flat_map(|k| &k.raw)
}

/// こちらが書いた 1 つのセクションに、元の行を戻す。
pub fn restore(text: &str, kept: &[Kept]) -> String {
    let mut out = String::with_capacity(text.len());
    let mut put = |l: &str| {
        out.push_str(l);
        out.push('\n');
    };
    for line in text.lines() {
        let hit = pair(line).and_then(|(k, v)| kept.iter().find(|x| x.key.eq_ignore_ascii_case(k) && x.ours.as_deref() == Some(v)));
        match hit {
            Some(k) => {
                if k.both {
                    put(line);
                }
                k.raw.iter().for_each(|r| put(r));
            }
            None => put(line),
        }
    }
    for k in kept.iter().filter(|k| k.ours.is_none() && value_of(text, &k.key).is_none()) {
        k.raw.iter().for_each(|r| put(r));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn headers() {
        assert_eq!(header("[Item]"), Some(("Item", "")));
        assert_eq!(header("[Item] ; メモ [x]"), Some(("Item", "; メモ [x]")));
        assert_eq!(header("[Item]#x"), Some(("Item", "#x")));
        assert_eq!(header("[Item] x"), None);
        assert_eq!(header("Side=[a]"), None);
        assert!(broken_header("[Item") && broken_header("[Item] x"));
        assert!(!broken_header("[Item]") && !broken_header("[a=1") && !broken_header("x"));
    }

    #[test]
    fn raw_line_comes_back_until_the_value_changes() {
        let mut k = Vec::new();
        note(&mut k, "side", "Side=Botton", true);
        note(&mut k, "size", "Size=40", false);
        note(&mut k, "old", "Old=abc", true);
        settle(&mut k, "[Dock]\nSide=Bottom\nSize=40\n");
        assert_eq!(restore("[Dock]\nSide=Bottom\nSize=40\n", &k), "[Dock]\nSide=Botton\nSize=40\nOld=abc\n");
        assert_eq!(restore("[Dock]\nSide=Left\nSize=41\n", &k), "[Dock]\nSide=Left\nSize=41\nOld=abc\n");
        write_both(&mut k);
        assert_eq!(restore("Side=Bottom\n", &k), "Side=Bottom\nSide=Botton\nOld=abc\n");
    }
}
