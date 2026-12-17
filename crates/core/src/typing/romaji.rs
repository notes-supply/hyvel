//! Incremental Japanese input. Render from the raw key sequence so that
//! deleting a final vowel naturally reopens a digraph or geminate.
pub fn hiragana(raw: &str) -> String {
    render(raw, |_, _| {})
}

/// A split inside きょ would leave a suffix that can't be replayed from
/// the original keys. Record only the syllable boundaries the renderer used.
pub fn boundaries(raw: &str) -> Vec<usize> {
    let mut breaks = Vec::new();
    let kana = render(raw, |byte, _| breaks.push(byte));
    // Direct kana can spell きょ in separate gestures. A modifier creates
    // the small kana, which should stay with its preceding syllable.
    if raw.contains('゛') {
        breaks.retain(|&byte| {
            !kana[byte..].starts_with(['ぁ', 'ぃ', 'ぅ', 'ぇ', 'ぉ', 'ゃ', 'ゅ', 'ょ', 'ゎ'])
        });
    }
    breaks
}

pub fn suffix(raw: &str, consumed: usize) -> Option<&str> {
    let mut suffix = None;
    render(raw, |byte, keys| {
        if byte == consumed {
            suffix = raw.get(keys..);
        }
    });
    suffix
}

fn render(raw: &str, mut boundary: impl FnMut(usize, usize)) -> String {
    let lower = raw.to_ascii_lowercase();
    let mut keys = lower.as_str();
    let mut out = String::with_capacity(raw.len() * 2);
    while let Some(c) = keys.chars().next() {
        let rest = &keys[c.len_utf8()..];
        if c == 'n' && !rest.starts_with(['a', 'i', 'u', 'e', 'o', 'y']) {
            out.push('ん');
            keys = match rest.strip_prefix('n') {
                Some(tail) if !tail.starts_with(['a', 'i', 'u', 'e', 'o', 'y']) => tail,
                _ => rest.strip_prefix(['\'', '’']).unwrap_or(rest),
            };
        } else if (rest.starts_with(c) && "bcdfghjklmpqrstvwxyz".contains(c))
            || keys.starts_with("tch")
        {
            out.push('っ');
            keys = rest;
        } else if let Some((kana, tail)) = syllable(keys) {
            out.push_str(kana);
            keys = tail;
        } else {
            // Unfinished syllable, punctuation, or a directly entered kana.
            out.push(if c == '-' { 'ー' } else { c });
            keys = rest;
        }
        // Keep the modifier keys with the syllable they change, so a
        // partial pick can neither strand one nor lose it on Backspace.
        while let Some(tail) = keys.strip_prefix('゛')
            && let Some(next) = out
                .chars()
                .next_back()
                .and_then(super::orthography::next_kana)
        {
            out.pop();
            out.push(next);
            keys = tail;
        }
        boundary(out.len(), raw.len() - keys.len());
    }
    out
}

pub fn katakana(kana: &str) -> String {
    kana.chars()
        .map(|c| match c {
            'ぁ'..='ゖ' | 'ゝ'..='ゞ' => char::from_u32(c as u32 + 0x60).unwrap_or(c),
            _ => c,
        })
        .collect()
}

fn syllable(keys: &str) -> Option<(&'static str, &str)> {
    if let Some(rest) = keys
        .strip_prefix("xtsu")
        .or_else(|| keys.strip_prefix("ltsu"))
    {
        return Some(("っ", rest));
    }
    let i = keys.bytes().take(3).position(|c| b"aiueo".contains(&c))?;
    let (row, rest) = keys.split_at(i);
    let col = b"aiueo".iter().position(|v| *v == rest.as_bytes()[0])?;
    let kana = match row {
        "" => ["あ", "い", "う", "え", "お"],
        "k" | "c" => ["か", "き", "く", "け", "こ"],
        "s" => ["さ", "し", "す", "せ", "そ"],
        "t" => ["た", "ち", "つ", "て", "と"],
        "n" => ["な", "に", "ぬ", "ね", "の"],
        "h" => ["は", "ひ", "ふ", "へ", "ほ"],
        "m" => ["ま", "み", "む", "め", "も"],
        "y" => ["や", "い", "ゆ", "いぇ", "よ"],
        "r" => ["ら", "り", "る", "れ", "ろ"],
        "w" => ["わ", "うぃ", "う", "うぇ", "を"],
        "g" => ["が", "ぎ", "ぐ", "げ", "ご"],
        "z" => ["ざ", "じ", "ず", "ぜ", "ぞ"],
        "d" => ["だ", "ぢ", "づ", "で", "ど"],
        "b" => ["ば", "び", "ぶ", "べ", "ぼ"],
        "p" => ["ぱ", "ぴ", "ぷ", "ぺ", "ぽ"],
        "f" => ["ふぁ", "ふぃ", "ふ", "ふぇ", "ふぉ"],
        "v" => ["ゔぁ", "ゔぃ", "ゔ", "ゔぇ", "ゔぉ"],
        "ky" => ["きゃ", "きぃ", "きゅ", "きぇ", "きょ"],
        "sh" | "sy" => ["しゃ", "し", "しゅ", "しぇ", "しょ"],
        "ch" | "cy" | "ty" => ["ちゃ", "ち", "ちゅ", "ちぇ", "ちょ"],
        "ts" => ["つぁ", "つぃ", "つ", "つぇ", "つぉ"],
        "ny" => ["にゃ", "にぃ", "にゅ", "にぇ", "にょ"],
        "hy" => ["ひゃ", "ひぃ", "ひゅ", "ひぇ", "ひょ"],
        "my" => ["みゃ", "みぃ", "みゅ", "みぇ", "みょ"],
        "ry" => ["りゃ", "りぃ", "りゅ", "りぇ", "りょ"],
        "gy" => ["ぎゃ", "ぎぃ", "ぎゅ", "ぎぇ", "ぎょ"],
        "j" | "jy" | "zy" => ["じゃ", "じ", "じゅ", "じぇ", "じょ"],
        "dy" => ["ぢゃ", "ぢぃ", "ぢゅ", "ぢぇ", "ぢょ"],
        "by" => ["びゃ", "びぃ", "びゅ", "びぇ", "びょ"],
        "py" => ["ぴゃ", "ぴぃ", "ぴゅ", "ぴぇ", "ぴょ"],
        "fy" => ["ふゃ", "ふぃ", "ふゅ", "ふぇ", "ふょ"],
        "vy" => ["ゔゃ", "ゔぃ", "ゔゅ", "ゔぇ", "ゔょ"],
        "th" => ["てゃ", "てぃ", "てゅ", "てぇ", "てょ"],
        "dh" => ["でゃ", "でぃ", "でゅ", "でぇ", "でょ"],
        "tw" => ["とぁ", "とぃ", "とぅ", "とぇ", "とぉ"],
        "dw" => ["どぁ", "どぃ", "どぅ", "どぇ", "どぉ"],
        "kw" | "q" => ["くぁ", "くぃ", "く", "くぇ", "くぉ"],
        "gw" => ["ぐぁ", "ぐぃ", "ぐぅ", "ぐぇ", "ぐぉ"],
        "wh" => ["うぁ", "うぃ", "う", "うぇ", "うぉ"],
        "x" | "l" => ["ぁ", "ぃ", "ぅ", "ぇ", "ぉ"],
        "xy" | "ly" => ["ゃ", "ぃ", "ゅ", "ぇ", "ょ"],
        "xt" | "lt" if col == 2 => return Some(("っ", &rest[1..])),
        "xw" | "lw" if col == 0 => return Some(("ゎ", &rest[1..])),
        "xk" | "lk" if col == 0 || col == 3 => {
            return Some((if col == 0 { "ゕ" } else { "ゖ" }, &rest[1..]));
        }
        _ => return None,
    };
    Some((kana[col], &rest[1..]))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn only_split_where_the_remaining_keys_replay_the_displayed_suffix() {
        assert_eq!(boundaries("kanjikyo"), [3, 6, 9, 15]);
        assert_eq!(suffix("kanjikyo", 12), None);
        assert_eq!(suffix("kanjikyo", 9), Some("kyo"));
        for raw in [
            "kan'ikyo",
            "kyougakkou",
            "konnyaha",
            "しんじゅく",
            "matcha",
            "ko-hi-",
        ] {
            for byte in boundaries(raw) {
                assert_eq!(hiragana(suffix(raw, byte).unwrap()), &hiragana(raw)[byte..]);
            }
        }
    }

    #[test]
    fn roman_input_consumes_syllables_and_keeps_unfinished_keys() {
        for (roman, kana) in [
            ("konnichiha", "こんにちは"),
            ("nihongo", "にほんご"),
            ("konn", "こん"),
            ("konnya", "こんにゃ"),
            ("kon'ya", "こんや"),
            ("kan'i", "かんい"),
            ("kyo", "きょ"),
            ("ky", "ky"),
            ("shinjuku", "しんじゅく"),
            ("konnichi", "こんにち"),
            ("gakkou", "がっこう"),
            ("matcha", "まっちゃ"),
            ("gakko", "がっこ"),
            ("gakk", "がっk"),
            ("shashin", "しゃしん"),
            ("kanji", "かんじ"),
            ("watashihagakuseidesu", "わたしはがくせいです"),
            ("xtsuxyoxyu", "っょゅ"),
            ("ryuugakusei", "りゅうがくせい"),
            ("ToukYou", "とうきょう"),
            ("taisetsu", "たいせつ"),
            ("unn", "うん"),
            ("ttatte", "ったって"),
            ("たべru", "たべる"),
        ] {
            assert_eq!(hiragana(roman), kana, "{roman}");
        }
        assert_eq!(katakana(&hiragana("ko-hi-")), "コーヒー");
        assert_eq!(katakana(&hiragana("konpyu-ta-")), "コンピューター");
        assert_eq!(katakana(&hiragana("vaio")), "ヴァイオ");
    }
}
