//! 設定ウィンドウとテーマエディタ：数値の文字入力と矢印キー

#[allow(unused_imports)]
use super::*;

// ---------------------------------------------------------------------------
// 数値の文字入力と矢印キー

/// 数値の入力欄の、コントロールの番号（WM_COMMAND で見分ける）。
pub(super) const NUM_EDIT_ID: usize = 2;

/// 文字で入力された数値を読む。全角の数字と負号、単位などの文字も受け付け、最初の数を使う（小数は四捨五入）。
pub fn parse_num(text: &str) -> Option<i32> {
    parse_decimal(text).map(|v| v.round().clamp(i32::MIN as f64, i32::MAX as f64) as i32)
}

/// `parse_num` と同じ読み方で、小数のまま返す。
pub fn parse_decimal(text: &str) -> Option<f64> {
    let s: Vec<char> = text
        .chars()
        .map(|c| match c {
            '０'..='９' => char::from_u32(c as u32 - '０' as u32 + '0' as u32).unwrap_or(c),
            '－' | '−' => '-',
            '．' => '.',
            c => c,
        })
        .collect();
    let start = (0..s.len()).find(|&i| s[i].is_ascii_digit() || (matches!(s[i], '-' | '.') && s.get(i + 1).map(|c| c.is_ascii_digit()).unwrap_or(false)))?;
    let mut out = String::new();
    let mut dot = false;
    for (k, &c) in s[start..].iter().enumerate() {
        match c {
            '-' if k == 0 => out.push(c),
            '.' if !dot => {
                dot = true;
                out.push(c);
            }
            c if c.is_ascii_digit() => out.push(c),
            _ => break,
        }
    }
    out.parse().ok()
}

/// 矢印キー 1 回で動かす量。`big` は PageUp/PageDown と Shift 付きの矢印（範囲の 1 割）。
pub(super) fn num_step(min: i32, max: i32, big: bool) -> i32 {
    if big {
        (max.saturating_sub(min) / 10).max(1)
    } else {
        1
    }
}

/// 項目の今の値（描いたときの値）。
pub(super) fn num_value(id: Id) -> Option<i32> {
    with_s(|s| match s.placed_of(Hit::Ctl(id, 1)).map(|p| &p.kind) {
        Some(Pk::Num { v, .. }) => Some(*v),
        _ => None,
    })
    .flatten()
}

/// 値を変えて、次に描くまでの間も新しい値で数える（キーの連打で前の値に戻らないように）。
pub(super) fn set_num(id: Id, v: i32) {
    if num_value(id) == Some(v) {
        return;
    }
    act(id, v);
    with_s(|s| {
        for pl in s.placed.iter_mut() {
            match (&mut pl.kind, pl.hit) {
                (Pk::Slider { v: x, .. } | Pk::Num { v: x, .. }, Hit::Ctl(i, _)) if i == id => *x = v,
                _ => {}
            }
        }
    });
    invalidate();
}

/// 数値の欄で文字の入力を始める。`first` はキーで打ち始めた文字（その文字から入力する）。
pub(super) fn start_num_edit(id: Id, first: Option<char>) {
    let Some((min, max, v)) = with_s(|s| match s.placed_of(Hit::Ctl(id, 1)).map(|p| p.kind.clone()) {
        Some(Pk::Num { min, max, v }) => Some((min, max, v)),
        _ => None,
    })
    .flatten() else {
        return;
    };
    if with_s(|s| s.num.map(|n| n.id != id)).flatten().unwrap_or(false) {
        end_num_edit(true);
    }
    let Some((ne, hwnd)) = with_s(|s| {
        s.num = Some(NumEdit { id, min, max });
        s.focus = Some(id);
        (s.num_edit, s.hwnd)
    }) else {
        return;
    };
    let text = first.map(|c| c.to_string()).unwrap_or_else(|| v.to_string());
    set_text(ne, &text);
    invalidate();
    unsafe {
        // 描いて入力欄の位置を決めてから出す
        let _ = UpdateWindow(hwnd);
        let _ = SetFocus(ne);
        let n = text.encode_utf16().count() as isize;
        let (a, b) = if first.is_some() { (n, n) } else { (0, -1) };
        SendMessageW(ne, 0x00B1 /* EM_SETSEL */, WPARAM(a as usize), LPARAM(b));
    }
}

/// 文字の入力をやめる。`apply` なら入力した値を範囲に収めて反映する（読めない文字なら元のまま）。
pub(super) fn end_num_edit(apply: bool) {
    let Some((n, ne, hwnd)) = with_s(|s| s.num.take().map(|n| (n, s.num_edit, s.hwnd))).flatten() else {
        return;
    };
    let text = get_text(ne);
    unsafe {
        // ここでフォーカスを移すと EN_KILLFOCUS が来るが、num は空にしてあるので何もしない
        if GetFocus() == ne {
            let _ = SetFocus(hwnd);
        }
        let _ = ShowWindow(ne, SW_HIDE);
    }
    if apply {
        if let Some(v) = parse_num(&text) {
            set_num(n.id, v.clamp(n.min, n.max));
        }
    }
    invalidate();
}

/// 入力中の欄で ↑/↓ を押したとき。入力中の値から増減して、すぐ反映する。
pub(super) fn step_num_edit(sign: i32, big: bool) {
    let Some((n, ne)) = with_s(|s| s.num.map(|n| (n, s.num_edit))).flatten() else { return };
    let cur = parse_num(&get_text(ne)).or_else(|| num_value(n.id)).unwrap_or(n.min);
    let v = cur.saturating_add(sign.saturating_mul(num_step(n.min, n.max, big))).clamp(n.min, n.max);
    set_text(ne, &v.to_string());
    unsafe {
        SendMessageW(ne, 0x00B1 /* EM_SETSEL */, WPARAM(0), LPARAM(-1));
    }
    set_num(n.id, v);
}

/// 矢印キーなどで、フォーカスのあるスライダーを動かす。処理したら true。
pub(super) fn slider_key(vk: u32) -> bool {
    let Some((id, min, max, v)) = with_s(|s| {
        let id = s.focus?;
        match s.placed_of(Hit::Ctl(id, 0)).map(|p| &p.kind) {
            Some(Pk::Slider { min, max, v, .. }) => Some((id, *min, *max, *v)),
            _ => None,
        }
    })
    .flatten() else {
        return false;
    };
    let shift = unsafe { GetKeyState(0x10) } < 0;
    let nv = match vk {
        0x25 | 0x28 => v.saturating_sub(num_step(min, max, shift)), // ← ↓
        0x27 | 0x26 => v.saturating_add(num_step(min, max, shift)), // → ↑
        0x21 => v.saturating_add(num_step(min, max, true)),         // PageUp
        0x22 => v.saturating_sub(num_step(min, max, true)),         // PageDown
        0x24 => min,                                  // Home
        0x23 => max,                                  // End
        0x0D | 0x71 => {
            // Enter / F2 で文字の入力
            start_num_edit(id, None);
            return true;
        }
        0x1B => {
            with_s(|s| s.focus = None);
            invalidate();
            return true;
        }
        _ => return false,
    };
    set_num(id, nv.clamp(min, max));
    true
}

/// スライダーにフォーカスがあるときに数字を打ったら、その文字から入力を始める。処理したら true。
pub(super) fn slider_char(c: u32) -> bool {
    let Some(ch) = char::from_u32(c) else { return false };
    if !(ch.is_ascii_digit() || ch == '-' || ('０'..='９').contains(&ch)) {
        return false;
    }
    let Some(id) = with_s(|s| s.focus).flatten() else { return false };
    start_num_edit(id, Some(ch));
    true
}

/// メッセージループから呼ぶ。数値の入力欄での Enter・Esc・↑・↓・Tab を、EDIT より先に処理する。
pub fn pre_translate(msg: &MSG) -> bool {
    if msg.message != WM_KEYDOWN || msg.hwnd.is_invalid() {
        return false;
    }
    for w in [Win::Settings, Win::Editor] {
        let ours = with_win(w, || with_s(|s| s.num.is_some() && s.num_edit == msg.hwnd).unwrap_or(false));
        if !ours {
            continue;
        }
        let shift = unsafe { GetKeyState(0x10) } < 0;
        return with_win(w, || match msg.wParam.0 as u32 {
            0x0D | 0x09 => {
                end_num_edit(true);
                true
            }
            0x1B => {
                end_num_edit(false);
                true
            }
            0x26 => {
                step_num_edit(1, shift);
                true
            }
            0x28 => {
                step_num_edit(-1, shift);
                true
            }
            0x21 => {
                step_num_edit(1, true);
                true
            }
            0x22 => {
                step_num_edit(-1, true);
                true
            }
            _ => false,
        });
    }
    false
}

