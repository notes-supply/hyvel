use crate::config::Voice;
use unicode_segmentation::UnicodeSegmentation;

impl Voice {
    pub fn format_transcript(&self, raw: &str) -> String {
        let source = raw.trim();
        let mut text = if self.sentence_capitals {
            source.to_owned()
        } else {
            let mut out = String::with_capacity(source.len());
            let turkic = matches!(self.languages.as_str(), "tr" | "az");
            let mut continuation = false;
            for sentence in source.split_sentence_bounds() {
                if continuation {
                    out.push_str(sentence);
                } else {
                    lower_initial(sentence, turkic, &mut out);
                }
                continuation = continues_sentence(sentence);
            }
            out
        };
        if !self.final_period {
            let end =
                text.trim_end_matches(['"', '\'', '’', '”', '»', '」', '』', ')', '）', ']', '}']);
            if let Some(prefix) = end.strip_suffix(['.', '。', '．'])
                && !prefix.trim().is_empty()
                && !prefix.ends_with(['.', '。', '．', '…'])
                && !dotted_initials(prefix)
            {
                text.remove(prefix.len());
            }
        }
        text
    }
}

fn dotted_initials(prefix: &str) -> bool {
    prefix.rsplit_once('.').is_some_and(|(head, last)| {
        last.chars().count() == 1
            && last.ends_with(char::is_alphabetic)
            && head.ends_with(char::is_alphabetic)
    })
}

fn continues_sentence(sentence: &str) -> bool {
    let Some(prefix) = sentence
        .trim_end_matches([' ', '\t', '\u{a0}'])
        .strip_suffix('.')
    else {
        return false;
    };
    dotted_initials(prefix)
        || crate::typing::word::continues_after_period(prefix)
        || matches!(prefix.split_whitespace().next_back(), Some("St" | "Mt"))
}

fn lower_initial(sentence: &str, turkic: bool, out: &mut String) {
    let words =
        sentence.trim_start_matches(|c: char| c.is_whitespace() || "([{\"'“‘«¿¡".contains(c));
    let head = words
        .split(|c: char| !c.is_alphabetic())
        .next()
        .unwrap_or_default();
    if let Some(first) = head.chars().next()
        && first.is_uppercase()
        && (turkic || head != "I")
        && !head[first.len_utf8()..].contains(char::is_uppercase)
    {
        out.push_str(&sentence[..sentence.len() - words.len()]);
        out.push(if turkic && first == 'I' {
            'ı'
        } else {
            first.to_lowercase().next().unwrap_or(first)
        });
        out.push_str(&words[first.len_utf8()..]);
    } else {
        out.push_str(sentence);
    }
}

pub(super) fn insertion(before: Option<char>, text: &str, after: Option<char>) -> String {
    let mut result = String::with_capacity(text.len() + 2);
    if before.zip(text.chars().next()).is_some_and(needs_space) {
        result.push(' ');
    }
    result.push_str(text);
    if text.chars().next_back().zip(after).is_some_and(needs_space) {
        result.push(' ');
    }
    result
}

fn needs_space((left, right): (char, char)) -> bool {
    !left.is_whitespace()
        && !right.is_whitespace()
        && !"([{“‘«".contains(left)
        && !".,!?;:)]}”’»".contains(right)
        && !wide_mark(left)
        && !wide_mark(right)
        && !(han_or_kana(left) && han_or_kana(right))
}

fn wide_mark(c: char) -> bool {
    matches!(c as u32, 0x3000..=0x303f | 0xff01..=0xff0f | 0xff1a..=0xff20 | 0xff3b..=0xff40 | 0xff5b..=0xff65)
}

fn han_or_kana(c: char) -> bool {
    matches!(c as u32, 0x3040..=0x30ff | 0x31f0..=0x31ff | 0x3400..=0x4dbf | 0x4e00..=0x9fff
        | 0xf900..=0xfaff | 0xff66..=0xff9f | 0x20000..=0x2a6df | 0x2a700..=0x2ee5f | 0x2f800..=0x2fa1f | 0x30000..=0x3347f)
}
