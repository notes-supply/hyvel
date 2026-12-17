//! Keyboard rules ported from anomalyco/hex at b8c538f81349583cc2b8ccc72a35692011a74c99,
//! ios/HEXShared/FullKeyboard (HangulComposer, GreekTyping, CzechTyping, KeyboardLanguage).
//! Copyright (c) 2026 Christopher Langton, MIT. See `licenses/hex-MIT.txt`.

use std::{iter::Peekable, str::Chars};

pub fn shifted(code: &str, text: &str) -> String {
    if !matches!(code, "tr" | "ko") {
        return text.to_uppercase();
    }
    let capacity = if code == "tr" {
        text.len() + text.matches('i').count()
    } else {
        text.len()
    };
    let mut out = String::with_capacity(capacity);
    for c in text.chars() {
        match (code, c) {
            ("tr", 'i') => out.push('İ'),
            ("ko", 'ㅂ') => out.push('ㅃ'),
            ("ko", 'ㅈ') => out.push('ㅉ'),
            ("ko", 'ㄷ') => out.push('ㄸ'),
            ("ko", 'ㄱ') => out.push('ㄲ'),
            ("ko", 'ㅅ') => out.push('ㅆ'),
            ("ko", 'ㅐ') => out.push('ㅒ'),
            ("ko", 'ㅔ') => out.push('ㅖ'),
            _ => out.extend(c.to_uppercase()),
        }
    }
    out
}

/// Extra keys that can continue a word alongside the usual letters and digits.
pub fn accepts(code: &str, key: &str) -> bool {
    matches!(
        (code, key),
        ("ja", "-" | "ー" | "゛") | ("el", "´") | ("cs" | "sk", "´" | "ˇ" | "˚")
    )
}

/// A tap on 小゛゜ cycles the last kana through its available forms.
pub fn next_kana(c: char) -> Option<char> {
    for forms in "あぁ いぃ うぅゔ えぇ おぉ かが きぎ くぐ けげ こご さざ しじ すず せぜ そぞ ただ ちぢ つっづ てで とど はばぱ ひびぴ ふぶぷ へべぺ ほぼぽ やゃ ゆゅ よょ わゎ".split_whitespace() {
        if let Some((_, rest)) = forms.split_once(c) {
            return rest.chars().next().or_else(|| forms.chars().next());
        }
    }
    None
}

/// Render a run of raw keys. Backspace removes one key from the caller's run.
pub fn compose(code: &str, raw: &str) -> String {
    if code == "ja" {
        return super::romaji::hiragana(raw);
    }
    if !matches!(code, "ko" | "el" | "cs" | "sk") {
        return raw.to_owned();
    }
    let mut out = String::with_capacity(raw.len());
    let mut keys = raw.chars().peekable();
    while let Some(c) = keys.next() {
        out.push(if code == "ko" {
            hangul(c, &mut keys)
        } else if code == "el" && matches!(c, 'σ' | 'ς') {
            if keys.peek().is_some_and(|c| c.is_alphabetic()) {
                'σ'
            } else {
                'ς'
            }
        } else if let Some(&mark) = keys.peek()
            && let Some(letter) = accent(code, c, mark)
        {
            keys.next();
            letter
        } else {
            c
        });
    }
    out
}

fn accent(code: &str, base: char, mark: char) -> Option<char> {
    let (plain, accented) = match (code, mark) {
        ("el", '´') => ("αεηιουωΑΕΗΙΟΥΩϊϋ", "άέήίόύώΆΈΉΊΌΎΏΐΰ"),
        ("cs" | "sk", '´') => ("aceilnorsuyzACEILNORSUYZ", "áćéíĺńóŕśúýźÁĆÉÍĹŃÓŔŚÚÝŹ"),
        ("sk", 'ˇ') if matches!(base, 'u' | 'U') => return None,
        ("cs" | "sk", 'ˇ') => ("cdelnrstzuCDELNRSTZU", "čďěľňřšťžůČĎĚĽŇŘŠŤŽŮ"),
        ("cs" | "sk", '˚') => ("auAU", "åůÅŮ"),
        _ => return None,
    };
    plain
        .chars()
        .zip(accented.chars())
        .find_map(|(c, a)| (base == c).then_some(a))
}

fn vowel(c: char) -> bool {
    ('ㅏ'..='ㅣ').contains(&c)
}

fn hangul(first: char, keys: &mut Peekable<Chars<'_>>) -> char {
    const INITIALS: &str = "ㄱㄲㄴㄷㄸㄹㅁㅂㅃㅅㅆㅇㅈㅉㅊㅋㅌㅍㅎ";
    const FINALS: &str = "ㄱㄲㄳㄴㄵㄶㄷㄹㄺㄻㄼㄽㄾㄿㅀㅁㅂㅄㅅㅆㅇㅈㅊㅋㅌㅍㅎ";

    let initial = INITIALS.chars().position(|c| c == first);
    let mut medial = if initial.is_some() {
        let Some(v) = keys.next_if(|&c| vowel(c)) else {
            return first;
        };
        v
    } else if vowel(first) {
        first
    } else {
        return first;
    };
    if let Some(&second) = keys.peek()
        && let Some(joined) = compound(medial, second)
    {
        medial = joined;
        keys.next();
    }
    let Some(initial) = initial else {
        return medial;
    };

    // Leave a consonant before a vowel for the next syllable. This also splits
    // compound finals: ㄷㅏㄹㄱ is 닭, but with another ㅏ it reads 달가.
    let mut tail = None;
    while let Some(&c) = keys.peek() {
        if keys.clone().nth(1).is_some_and(vowel) {
            break;
        }
        tail = match tail {
            None if INITIALS.contains(c) && FINALS.contains(c) => Some(c),
            Some(prev) if let Some(joined) = compound(prev, c) => Some(joined),
            _ => break,
        };
        keys.next();
    }
    let t = tail
        .and_then(|c| FINALS.chars().position(|f| f == c))
        .map_or(0, |i| i + 1);
    let v = medial as u32 - 'ㅏ' as u32;
    char::from_u32(0xac00 + (initial as u32 * 21 + v) * 28 + t as u32).unwrap_or(first)
}

fn compound(first: char, second: char) -> Option<char> {
    Some(match (first, second) {
        ('ㅗ', 'ㅏ') => 'ㅘ',
        ('ㅗ', 'ㅐ') => 'ㅙ',
        ('ㅗ', 'ㅣ') => 'ㅚ',
        ('ㅜ', 'ㅓ') => 'ㅝ',
        ('ㅜ', 'ㅔ') => 'ㅞ',
        ('ㅜ', 'ㅣ') => 'ㅟ',
        ('ㅡ', 'ㅣ') => 'ㅢ',
        ('ㄱ', 'ㅅ') => 'ㄳ',
        ('ㄴ', 'ㅈ') => 'ㄵ',
        ('ㄴ', 'ㅎ') => 'ㄶ',
        ('ㄹ', 'ㄱ') => 'ㄺ',
        ('ㄹ', 'ㅁ') => 'ㄻ',
        ('ㄹ', 'ㅂ') => 'ㄼ',
        ('ㄹ', 'ㅅ') => 'ㄽ',
        ('ㄹ', 'ㅌ') => 'ㄾ',
        ('ㄹ', 'ㅍ') => 'ㄿ',
        ('ㄹ', 'ㅎ') => 'ㅀ',
        ('ㅂ', 'ㅅ') => 'ㅄ',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shift_respects_the_layout() {
        assert_eq!(shifted("tr", "iı"), "İI");
        assert_eq!(shifted("ko", "ㅂㅈㄷㄱㅅㅐㅔㅎ"), "ㅃㅉㄸㄲㅆㅒㅖㅎ");
        assert_eq!(shifted("de", "weiß"), "WEISS");
        assert_eq!(shifted("el", "σς"), "ΣΣ");
    }

    #[test]
    fn marks_extend_only_their_own_layouts() {
        assert!(accepts("el", "´"));
        assert!(!accepts("el", "ˇ"));
        assert!(accepts("cs", "˚"));
        assert!(accepts("sk", "ˇ"));
        assert!(!accepts("en", "´"));
        assert!(!accepts("cs", "´´"));
        assert_eq!(compose("en", "a´σㄱㅏ"), "a´σㄱㅏ");
    }

    #[test]
    fn greek_tonos_and_final_sigma_follow_the_raw_run() {
        assert_eq!(compose("el", "κο´σμοσ"), "κόσμος");
        assert_eq!(compose("el", "ασ"), "ας");
        assert_eq!(compose("el", "ασα ςΑ σ1 Σ"), "ασα σΑ ς1 Σ");
        assert_eq!(compose("el", "´Α´ϊ´ϋ´´β´"), "´Άΐΰ´β´");
    }

    #[test]
    fn postposed_marks_preserve_case_and_unmatched_keys() {
        assert_eq!(compose("cs", "Cˇesky´ kuˇnˇ"), "Český kůň");
        assert_eq!(compose("sk", "Lˇu´bim Uˇuˇ"), "Ľúbim Uˇuˇ");
        assert_eq!(compose("cs", "A˚U˚Uˇ´a´´bˇ"), "ÅŮŮ´á´bˇ");
    }

    #[test]
    fn hangul_backspace_replays_each_key() {
        let mut raw = String::from("ㄷㅏㄹㄱㅏ");
        for shown in ["달가", "닭", "달", "다", "ㄷ", ""] {
            assert_eq!(compose("ko", &raw), shown);
            raw.pop();
        }
        assert_eq!(compose("ko", "ㅎㅏㄴㅏ ㅎㅏㄴㄱㅡㄹ"), "하나 한글");
        assert_eq!(
            compose("ko", "ㅗㅏ ㄱㅗㅏ ㄱㅗ ㅏㄴ ㄱㅏㄸㅏ"),
            "ㅘ 과 고 ㅏㄴ 가따"
        );
    }
}
